//! Platform-agnostic multi-session Agent Loop, tool dispatcher, HITL gate,
//! and append-only Anthropic Messages context reconstruction (ADR-0003/0004/0005).

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use agent_llm_anthropic::{
    AnthropicClient, ContentBlock, ImageSource, LlmError, Message, MessagesRequest,
    MessagesResponse, Role, StreamDelta, SystemBlock, ThinkingConfig, ToolDefinition,
    ToolResultContent,
};
use agent_proto::{
    AgentEvent, ArtifactRef, DeviceAction, InitConfig, SessionEventRecord, SessionState,
    SessionSummary,
};
use agent_store::{AgentStore, EventKind, StoreError, StoredEvent};
use agent_tools::media::{DEFAULT_JPEG_QUALITY, DEFAULT_MAX_LONG_EDGE, process_screenshot};
use agent_tools::sandbox::SandboxFs;
use agent_tools::shell::exec_line;
use agent_tools::ui_tree::{
    UiLabelMap, coerce_host_ui_tree, normalize_ui_tree, render_compact_tree,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use serde_json::{Value, json};
use thiserror::Error;
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

const DEFAULT_MAX_TOKENS: u32 = 4096;
const DEFAULT_THINKING_BUDGET: u32 = 1024;
const DEFAULT_MAX_AGENT_STEPS: usize = 16;
const DEFAULT_LIST_EVENTS_LIMIT: usize = 200;
const MAX_LIST_EVENTS_LIMIT: usize = 500;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("llm error: {0}")]
    Llm(#[from] LlmError),
    #[error("provider is not configured")]
    MissingProvider,
    #[error("session is already running: {0}")]
    SessionBusy(Uuid),
    #[error("turn cancelled")]
    Cancelled,
}

/// Abstract LLM backend so desktop tests and CLI replay work identically to live Anthropic API.
pub trait LlmBackend: Send + Sync {
    fn stream_message<'a>(
        &'a self,
        request: &'a MessagesRequest,
        cancel: &'a CancellationToken,
        on_delta: &'a mut (dyn FnMut(StreamDelta) + Send),
    ) -> BoxFuture<'a, Result<MessagesResponse, LlmError>>;

    fn enable_prompt_caching(&self) -> bool;
    fn enable_thinking(&self) -> bool;
    fn model(&self) -> &str;
}

impl LlmBackend for AnthropicClient {
    fn stream_message<'a>(
        &'a self,
        request: &'a MessagesRequest,
        cancel: &'a CancellationToken,
        on_delta: &'a mut (dyn FnMut(StreamDelta) + Send),
    ) -> BoxFuture<'a, Result<MessagesResponse, LlmError>> {
        Box::pin(async move { self.stream_message(request, cancel, |d| on_delta(d)).await })
    }

    fn enable_prompt_caching(&self) -> bool {
        self.config().enable_prompt_caching
    }

    fn enable_thinking(&self) -> bool {
        self.config().enable_thinking
    }

    fn model(&self) -> &str {
        &self.config().model
    }
}

/// Event output sink wired to FFI callback (mobile) or stdout/channel (CLI/tests).
pub trait EventSink: Send + Sync {
    fn emit(&self, event: AgentEvent);
}

/// Platform host bridge executing OS-level `DeviceDriver` actions and HITL approval prompts.
pub trait HostBridge: Send + Sync {
    fn execute_device_action<'a>(
        &'a self,
        session_id: Uuid,
        call_id: String,
        action: DeviceAction,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<Value, String>>;

    fn request_approval<'a>(
        &'a self,
        session_id: Uuid,
        approval_id: String,
        summary: String,
        risk_level: String,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<bool, String>>;
}

/// A provider can run when it has an API key, or when the base URL is an explicit
/// non-default endpoint (loopback, LAN, or another Anthropic-compatible proxy).
/// The stock `api.anthropic.com` host still requires a key.
fn provider_is_usable(provider: &agent_proto::ProviderConfig) -> bool {
    if !provider.api_key.trim().is_empty() {
        return true;
    }
    let base = provider
        .base_url
        .trim()
        .trim_end_matches('/')
        .to_ascii_lowercase();
    !base.is_empty() && base != "https://api.anthropic.com" && base != "http://api.anthropic.com"
}

/// Returns the fixed, deterministically ordered system prompt prefix (ADR-0005).
pub fn default_system_blocks() -> Vec<SystemBlock> {
    vec![SystemBlock::text(
        "You are MobileAgent, a native mobile-use AI assistant running inside a sandboxed \
         mobile device engine. Prefer semantic accessibility labels (@e1, @e2, ...) from \
         mobile_observe before falling back to raw coordinates. Keep file edits strictly \
         inside the current session sandbox using fs_* tools. Never modify or assume access \
         to paths outside the sandbox.",
    )]
}

/// Returns the fixed, deterministically ordered tool catalog (ADR-0005).
/// Never reorder or drop entries mid-session; disabled capabilities fail gracefully at runtime.
pub fn default_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "fs_read".to_owned(),
            description: "Read a UTF-8 text file inside the session sandbox.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }),
            cache_control: None,
        },
        ToolDefinition {
            name: "fs_write".to_owned(),
            description: "Write a UTF-8 text file inside the session sandbox.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["path", "content"]
            }),
            cache_control: None,
        },
        ToolDefinition {
            name: "fs_edit".to_owned(),
            description: "Replace one exact unique snippet in a sandbox file.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "target": { "type": "string" },
                    "replacement": { "type": "string" }
                },
                "required": ["path", "target", "replacement"]
            }),
            cache_control: None,
        },
        ToolDefinition {
            name: "fs_list".to_owned(),
            description: "List entries in a directory inside the session sandbox.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "max_entries": { "type": "integer" }
                }
            }),
            cache_control: None,
        },
        ToolDefinition {
            name: "fs_search".to_owned(),
            description: "Case-insensitive literal search across files in the session sandbox."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "max_hits": { "type": "integer" },
                    "max_depth": { "type": "integer" }
                },
                "required": ["query"]
            }),
            cache_control: None,
        },
        ToolDefinition {
            name: "mobile_observe".to_owned(),
            description:
                "Capture current screen and accessibility tree normalized into @eN labels."
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "include_screenshot": { "type": "boolean" },
                    "include_ui_tree": { "type": "boolean" }
                }
            }),
            cache_control: None,
        },
        ToolDefinition {
            name: "mobile_action".to_owned(),
            description: "Execute a mobile UI action (semantic click_node/set_text/scroll_node, \
                          coordinate tap/swipe/long_press, press_key, or exec_debug_shell)."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "node_id": { "type": "string" },
                    "text": { "type": "string" },
                    "direction": { "type": "string" },
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "from_x": { "type": "integer" },
                    "from_y": { "type": "integer" },
                    "to_x": { "type": "integer" },
                    "to_y": { "type": "integer" },
                    "duration_ms": { "type": "integer" },
                    "key": { "type": "string" },
                    "command": { "type": "string" }
                },
                "required": ["action"]
            }),
            cache_control: None,
        },
        ToolDefinition {
            name: "sandbox_sh".to_owned(),
            description: "Run one in-process sandbox command: pwd, echo, ls, or cat. \
                          No pipes, redirects, or paths outside the session sandbox."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string" }
                },
                "required": ["command"]
            }),
            cache_control: None,
        },
    ]
}

/// Multi-session coordinator managing concurrent turns, cancellation, and a shared device lease.
pub struct SessionManager {
    store: AgentStore,
    llm: Option<Arc<dyn LlmBackend>>,
    host: Arc<dyn HostBridge>,
    sink: Arc<dyn EventSink>,
    enable_wireless_debug: bool,
    max_steps: usize,
    // Serializes physical device UI actions across concurrent sessions (ADR-0003).
    device_lease: Arc<AsyncMutex<()>>,
    active_turns: Arc<Mutex<HashMap<Uuid, CancellationToken>>>,
    ui_labels: Arc<Mutex<HashMap<Uuid, UiLabelMap>>>,
}

impl SessionManager {
    pub fn from_init_config(
        config: &InitConfig,
        host: Arc<dyn HostBridge>,
        sink: Arc<dyn EventSink>,
    ) -> Result<Self, CoreError> {
        let store = AgentStore::open(&config.app_data_dir)?;
        let llm = match &config.default_provider {
            Some(p) if provider_is_usable(p) => {
                Some(Arc::new(AnthropicClient::new(p.clone())?) as Arc<dyn LlmBackend>)
            }
            _ => None,
        };
        Ok(Self::new(
            store,
            llm,
            host,
            sink,
            config.enable_wireless_debug,
        ))
    }

    pub fn new(
        store: AgentStore,
        llm: Option<Arc<dyn LlmBackend>>,
        host: Arc<dyn HostBridge>,
        sink: Arc<dyn EventSink>,
        enable_wireless_debug: bool,
    ) -> Self {
        Self {
            store,
            llm,
            host,
            sink,
            enable_wireless_debug,
            max_steps: DEFAULT_MAX_AGENT_STEPS,
            device_lease: Arc::new(AsyncMutex::new(())),
            active_turns: Arc::new(Mutex::new(HashMap::new())),
            ui_labels: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn store(&self) -> &AgentStore {
        &self.store
    }

    pub fn create_session(
        &self,
        request_id: Option<String>,
        title: Option<&str>,
    ) -> Result<SessionSummary, CoreError> {
        let summary = self.store.create_session(title)?;
        self.sink.emit(AgentEvent::SessionCreated {
            request_id,
            session: summary.clone(),
        });
        Ok(summary)
    }

    pub fn list_sessions(&self) -> Result<Vec<SessionSummary>, CoreError> {
        Ok(self.store.list_sessions()?)
    }

    /// Returns a page of immutable session events. `after_seq` is exclusive.
    pub fn list_events(
        &self,
        session_id: Uuid,
        after_seq: u64,
        limit: Option<u32>,
    ) -> Result<Vec<SessionEventRecord>, CoreError> {
        let _ = self.store.get_session(session_id)?;
        let requested = limit.unwrap_or(0) as usize;
        let limit = if requested == 0 {
            DEFAULT_LIST_EVENTS_LIMIT
        } else {
            requested.min(MAX_LIST_EVENTS_LIMIT)
        };
        let rows = self.store.list_events(session_id, after_seq, limit)?;
        Ok(rows
            .into_iter()
            .map(|event| SessionEventRecord {
                session_id: event.session_id,
                seq: event.seq,
                kind: event.kind.as_str().to_owned(),
                payload: event.payload,
                created_at_ms: event.created_at_ms,
            })
            .collect())
    }

    pub fn cancel_turn(&self, session_id: Uuid) {
        if let Ok(map) = self.active_turns.lock()
            && let Some(token) = map.get(&session_id)
        {
            token.cancel();
        }
    }

    pub fn cancel_all(&self) {
        if let Ok(map) = self.active_turns.lock() {
            for token in map.values() {
                token.cancel();
            }
        }
    }

    /// Starts an asynchronous multi-step agent turn for `session_id` on the current Tokio runtime.
    pub fn start_turn(
        self: &Arc<Self>,
        session_id: Uuid,
        text: String,
        attachments: Vec<ArtifactRef>,
    ) -> Result<tokio::task::JoinHandle<()>, CoreError> {
        let _ = self.store.get_session(session_id)?;
        let Some(llm) = self.llm.clone() else {
            return Err(CoreError::MissingProvider);
        };

        let cancel = CancellationToken::new();
        {
            let mut active = self.active_turns.lock().expect("active_turns mutex");
            if active.contains_key(&session_id) {
                return Err(CoreError::SessionBusy(session_id));
            }
            active.insert(session_id, cancel.clone());
        }

        let manager = Arc::clone(self);
        let handle = tokio::spawn(async move {
            let result = manager
                .run_turn_inner(session_id, llm, text, attachments, &cancel)
                .await;
            {
                let mut active = manager.active_turns.lock().expect("active_turns mutex");
                active.remove(&session_id);
            }
            match result {
                Ok(()) => manager.emit_state(session_id, SessionState::Idle),
                Err(CoreError::Cancelled) | Err(CoreError::Llm(LlmError::Cancelled)) => {
                    manager.emit_state(session_id, SessionState::Cancelled);
                }
                Err(err) => {
                    manager.emit_state(session_id, SessionState::Error);
                    manager.sink.emit(AgentEvent::Error {
                        session_id: Some(session_id),
                        code: "turn_failed".to_owned(),
                        message: err.to_string(),
                    });
                }
            }
        });
        Ok(handle)
    }

    async fn run_turn_inner(
        &self,
        session_id: Uuid,
        llm: Arc<dyn LlmBackend>,
        user_text: String,
        attachments: Vec<ArtifactRef>,
        cancel: &CancellationToken,
    ) -> Result<(), CoreError> {
        self.emit_state(session_id, SessionState::Running);

        let user_payload = json!({
            "text": user_text,
            "attachments": attachments,
        });
        self.store
            .append_event(session_id, EventKind::UserMessage, &user_payload)?;

        for _step in 0..self.max_steps {
            if cancel.is_cancelled() {
                return Err(CoreError::Cancelled);
            }

            let events = self.store.list_all_events(session_id)?;
            let messages = build_messages_from_events(&events);
            let mut request = MessagesRequest {
                model: llm.model().to_owned(),
                max_tokens: DEFAULT_MAX_TOKENS,
                tools: default_tool_definitions(),
                system: default_system_blocks(),
                messages,
                thinking: llm.enable_thinking().then(|| ThinkingConfig {
                    kind: "enabled".to_owned(),
                    budget_tokens: DEFAULT_THINKING_BUDGET,
                }),
                stream: true,
            };
            if llm.enable_prompt_caching() {
                request.apply_cache_breakpoints(true);
            }

            let sink = Arc::clone(&self.sink);
            let seq_hint = self.store.get_session(session_id)?.next_seq;
            let mut on_delta = move |delta: StreamDelta| match delta {
                StreamDelta::Text(t) => sink.emit(AgentEvent::AssistantTextDelta {
                    session_id,
                    seq: seq_hint,
                    delta: t,
                }),
                StreamDelta::Thinking(t) => sink.emit(AgentEvent::AssistantThinkingDelta {
                    session_id,
                    seq: seq_hint,
                    delta: t,
                }),
                StreamDelta::Usage(usage) => sink.emit(AgentEvent::UsageUpdated {
                    session_id,
                    seq: seq_hint,
                    usage,
                }),
            };

            let resp = llm.stream_message(&request, cancel, &mut on_delta).await?;

            // Persist exact assistant blocks (including thinking + signature + tool_use).
            let assistant_payload = json!({
                "id": resp.id,
                "model": resp.model,
                "content": resp.content,
                "stop_reason": resp.stop_reason,
                "usage": resp.usage,
            });
            let stored = self.store.append_event(
                session_id,
                EventKind::AssistantMessage,
                &assistant_payload,
            )?;
            self.sink.emit(AgentEvent::UsageUpdated {
                session_id,
                seq: stored.seq,
                usage: resp.usage,
            });

            let tool_calls: Vec<(String, String, Value)> = resp
                .content
                .iter()
                .filter_map(|b| match b {
                    ContentBlock::ToolUse { id, name, input } => {
                        Some((id.clone(), name.clone(), input.clone()))
                    }
                    _ => None,
                })
                .collect();

            if tool_calls.is_empty() {
                return Ok(());
            }

            for (call_id, name, input) in tool_calls {
                if cancel.is_cancelled() {
                    return Err(CoreError::Cancelled);
                }
                let (content, is_error) = self
                    .execute_tool(session_id, &call_id, &name, &input, cancel)
                    .await;
                let result_payload = json!({
                    "tool_use_id": call_id,
                    "tool_name": name,
                    "is_error": is_error,
                    "content": content,
                });
                self.store
                    .append_event(session_id, EventKind::ToolResult, &result_payload)?;
            }
        }

        Ok(())
    }

    async fn execute_tool(
        &self,
        session_id: Uuid,
        call_id: &str,
        name: &str,
        input: &Value,
        cancel: &CancellationToken,
    ) -> (Vec<Value>, bool) {
        let workspace = self.store.workspace_dir(session_id);
        match name {
            "fs_read" | "fs_write" | "fs_edit" | "fs_list" | "fs_search" | "sandbox_sh" => {
                let res = run_sandbox_tool(&workspace, name, input);
                match res {
                    Ok(text) => (vec![json!({"type": "text", "text": text})], false),
                    Err(err) => (vec![json!({"type": "text", "text": err})], true),
                }
            }
            "mobile_observe" => {
                self.run_mobile_observe(session_id, call_id, input, cancel)
                    .await
            }
            "mobile_action" => {
                self.run_mobile_action(session_id, call_id, input, cancel)
                    .await
            }
            other => (
                vec![json!({"type": "text", "text": format!("unknown tool: {other}")})],
                true,
            ),
        }
    }

    async fn run_mobile_observe(
        &self,
        session_id: Uuid,
        call_id: &str,
        input: &Value,
        cancel: &CancellationToken,
    ) -> (Vec<Value>, bool) {
        let include_screenshot = input
            .get("include_screenshot")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let include_ui_tree = input
            .get("include_ui_tree")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        let _lease = self.device_lease.lock().await;
        self.emit_state(session_id, SessionState::WaitingForHostTool);
        let mut blocks = Vec::new();
        let mut had_error = false;

        if include_ui_tree {
            let tree_call = format!("{call_id}:tree");
            match self
                .host
                .execute_device_action(session_id, tree_call, DeviceAction::DumpUiTree, cancel)
                .await
            {
                Ok(val) => {
                    match coerce_host_ui_tree(&val) {
                        Ok(raw_node) => {
                            let (normalized, label_map) = normalize_ui_tree(&raw_node);
                            let compact = render_compact_tree(&normalized);
                            if let Ok(mut cache) = self.ui_labels.lock() {
                                cache.insert(session_id, label_map);
                            }
                            blocks.push(json!({"type": "text", "text": compact}));
                        }
                        Err(err) => {
                            had_error = true;
                            blocks.push(json!({"type": "text", "text": format!("ui_tree parse error: {err}")}));
                        }
                    }
                }
                Err(err) => {
                    had_error = true;
                    blocks.push(json!({"type": "text", "text": format!("ui_tree error: {err}")}));
                }
            }
        }

        if include_screenshot {
            let shot_call = format!("{call_id}:shot");
            match self
                .host
                .execute_device_action(session_id, shot_call, DeviceAction::CaptureScreen, cancel)
                .await
            {
                Ok(val) => {
                    if let Some(artifact) = self.ingest_screenshot(session_id, &val) {
                        blocks.push(json!({"type": "artifact_image", "artifact": artifact}));
                    } else {
                        blocks.push(json!({"type": "text", "text": format!("screenshot: {val}")}));
                    }
                }
                Err(err) => {
                    had_error = true;
                    blocks
                        .push(json!({"type": "text", "text": format!("screenshot error: {err}")}));
                }
            }
        }

        self.emit_state(session_id, SessionState::Running);
        if blocks.is_empty() {
            blocks.push(json!({"type": "text", "text": "no observation requested"}));
        }
        (blocks, had_error)
    }

    fn ingest_screenshot(&self, session_id: Uuid, payload: &Value) -> Option<ArtifactRef> {
        let path_str = payload.get("path").and_then(Value::as_str)?;
        let raw = std::fs::read(path_str).ok()?;
        let processed =
            process_screenshot(&raw, DEFAULT_MAX_LONG_EDGE, DEFAULT_JPEG_QUALITY).ok()?;
        self.store
            .save_artifact(
                session_id,
                &processed.bytes,
                processed.ext,
                processed.mime,
                Some(processed.width),
                Some(processed.height),
            )
            .ok()
    }

    async fn run_mobile_action(
        &self,
        session_id: Uuid,
        call_id: &str,
        input: &Value,
        cancel: &CancellationToken,
    ) -> (Vec<Value>, bool) {
        let action: DeviceAction = match serde_json::from_value(input.clone()) {
            Ok(a) => a,
            Err(err) => {
                return (
                    vec![json!({"type": "text", "text": format!("invalid mobile_action: {err}")})],
                    true,
                );
            }
        };

        if let DeviceAction::ExecDebugShell { command } = &action {
            if !self.enable_wireless_debug {
                return (
                    vec![json!({
                        "type": "text",
                        "text": "wireless debug shell is disabled in config"
                    })],
                    true,
                );
            }
            self.emit_state(session_id, SessionState::WaitingForApproval);
            let approval_id = format!("{call_id}:approve");
            let approved = self
                .host
                .request_approval(
                    session_id,
                    approval_id,
                    format!("Execute wireless debug command: {command}"),
                    "high".to_owned(),
                    cancel,
                )
                .await;
            self.emit_state(session_id, SessionState::Running);
            match approved {
                Ok(true) => {}
                Ok(false) => {
                    return (
                        vec![json!({"type": "text", "text": "user rejected debug shell command"})],
                        true,
                    );
                }
                Err(err) => {
                    return (
                        vec![json!({"type": "text", "text": format!("approval error: {err}")})],
                        true,
                    );
                }
            }
        }

        let _lease = self.device_lease.lock().await;
        self.emit_state(session_id, SessionState::WaitingForHostTool);
        let primary = self
            .host
            .execute_device_action(session_id, call_id.to_owned(), action.clone(), cancel)
            .await;

        let final_res = match (primary, &action) {
            (Err(err), DeviceAction::ClickNode { node_id }) => {
                let fallback_pt =
                    self.ui_labels.lock().ok().and_then(|cache| {
                        cache.get(&session_id).and_then(|m| m.center_point(node_id))
                    });
                if let Some((x, y)) = fallback_pt {
                    let tap_call = format!("{call_id}:tap_fallback");
                    self.host
                        .execute_device_action(
                            session_id,
                            tap_call,
                            DeviceAction::Tap { x, y },
                            cancel,
                        )
                        .await
                        .map(|v| json!({"fallback": "coordinate_tap", "x": x, "y": y, "result": v}))
                } else {
                    Err(err)
                }
            }
            (res, _) => res,
        };
        self.emit_state(session_id, SessionState::Running);

        match final_res {
            Ok(val) => (
                vec![json!({"type": "text", "text": val.to_string()})],
                false,
            ),
            Err(err) => (vec![json!({"type": "text", "text": err})], true),
        }
    }

    fn emit_state(&self, session_id: Uuid, state: SessionState) {
        let _ = self.store.set_session_state(session_id, state);
        let seq = self
            .store
            .get_session(session_id)
            .map(|s| s.next_seq)
            .unwrap_or(0);
        self.sink.emit(AgentEvent::SessionStateChanged {
            session_id,
            seq,
            state,
        });
    }
}

fn run_sandbox_tool(workspace: &Path, name: &str, input: &Value) -> Result<String, String> {
    let fs_tool = SandboxFs::new(workspace).map_err(|e| e.to_string())?;
    match name {
        "fs_read" => {
            let path = input
                .get("path")
                .and_then(Value::as_str)
                .ok_or("missing path")?;
            fs_tool.read_text(path).map_err(|e| e.to_string())
        }
        "fs_write" => {
            let path = input
                .get("path")
                .and_then(Value::as_str)
                .ok_or("missing path")?;
            let content = input
                .get("content")
                .and_then(Value::as_str)
                .ok_or("missing content")?;
            let written = fs_tool
                .write_text(path, content)
                .map_err(|e| e.to_string())?;
            Ok(format!("wrote {written} bytes to {path}"))
        }
        "fs_edit" => {
            let path = input
                .get("path")
                .and_then(Value::as_str)
                .ok_or("missing path")?;
            let target = input
                .get("target")
                .and_then(Value::as_str)
                .ok_or("missing target")?;
            let replacement = input
                .get("replacement")
                .and_then(Value::as_str)
                .ok_or("missing replacement")?;
            let count = fs_tool
                .edit_text(path, target, replacement)
                .map_err(|e| e.to_string())?;
            Ok(format!("updated {count} occurrence in {path}"))
        }
        "fs_list" => {
            let path = input.get("path").and_then(Value::as_str).unwrap_or(".");
            let max_entries = input
                .get("max_entries")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let entries = fs_tool
                .list_dir(path, max_entries)
                .map_err(|e| e.to_string())?;
            serde_json::to_string_pretty(&entries).map_err(|e| e.to_string())
        }
        "sandbox_sh" => {
            let command = input
                .get("command")
                .and_then(Value::as_str)
                .ok_or("missing command")?;
            exec_line(&fs_tool, command).map_err(|e| e.to_string())
        }
        "fs_search" => {
            let query = input
                .get("query")
                .and_then(Value::as_str)
                .ok_or("missing query")?;
            let max_hits = input.get("max_hits").and_then(Value::as_u64).unwrap_or(0) as usize;
            let max_depth = input.get("max_depth").and_then(Value::as_u64).unwrap_or(0) as usize;
            let hits = fs_tool
                .search_text(query, max_hits, max_depth)
                .map_err(|e| e.to_string())?;
            serde_json::to_string_pretty(&hits).map_err(|e| e.to_string())
        }
        other => Err(format!("unknown sandbox tool: {other}")),
    }
}

/// Rebuilds Anthropic `Messages` strictly from the append-only event log, starting at the
/// most recent `CompactionEpoch` (if present) without mutating historical database rows.
pub fn build_messages_from_events(events: &[StoredEvent]) -> Vec<Message> {
    let start_idx = events
        .iter()
        .rposition(|e| e.kind == EventKind::CompactionEpoch)
        .unwrap_or(0);

    let mut messages: Vec<Message> = Vec::new();
    for event in &events[start_idx..] {
        match event.kind {
            EventKind::CompactionEpoch => {
                if let Some(summary) = event.payload.get("summary").and_then(Value::as_str) {
                    push_message(
                        &mut messages,
                        Role::User,
                        vec![ContentBlock::text(format!(
                            "[Compaction Summary]\n{summary}"
                        ))],
                    );
                }
            }
            EventKind::UserMessage => {
                let mut blocks = Vec::new();
                if let Some(text) = event.payload.get("text").and_then(Value::as_str) {
                    blocks.push(ContentBlock::text(text.to_owned()));
                }
                if let Some(atts) = event.payload.get("attachments").and_then(Value::as_array) {
                    for att in atts {
                        if let Ok(a) = serde_json::from_value::<ArtifactRef>(att.clone())
                            && let Some(img) = load_artifact_image_block(&a)
                        {
                            blocks.push(img);
                        }
                    }
                }
                if !blocks.is_empty() {
                    push_message(&mut messages, Role::User, blocks);
                }
            }
            EventKind::AssistantMessage => {
                if let Some(raw_blocks) = event.payload.get("content")
                    && let Ok(blocks) =
                        serde_json::from_value::<Vec<ContentBlock>>(raw_blocks.clone())
                    && !blocks.is_empty()
                {
                    push_message(&mut messages, Role::Assistant, blocks);
                }
            }
            EventKind::ToolResult => {
                let Some(tool_use_id) = event.payload.get("tool_use_id").and_then(Value::as_str)
                else {
                    continue;
                };
                let is_error = event
                    .payload
                    .get("is_error")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let mut tool_contents = Vec::new();
                if let Some(items) = event.payload.get("content").and_then(Value::as_array) {
                    for item in items {
                        let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
                        if kind == "text" {
                            if let Some(t) = item.get("text").and_then(Value::as_str) {
                                tool_contents.push(ToolResultContent::Text { text: t.to_owned() });
                            }
                        } else if kind == "artifact_image"
                            && let Some(att_val) = item.get("artifact")
                            && let Ok(att) = serde_json::from_value::<ArtifactRef>(att_val.clone())
                            && let Some(source) = load_artifact_image_source(&att)
                        {
                            tool_contents.push(ToolResultContent::Image { source });
                        }
                    }
                }
                push_message(
                    &mut messages,
                    Role::User,
                    vec![ContentBlock::ToolResult {
                        tool_use_id: tool_use_id.to_owned(),
                        content: tool_contents,
                        is_error: is_error.then_some(true),
                        cache_control: None,
                    }],
                );
            }
            EventKind::ToolUse | EventKind::StateChange | EventKind::Usage => {}
        }
    }

    messages
}

fn push_message(messages: &mut Vec<Message>, role: Role, mut content: Vec<ContentBlock>) {
    if let Some(last) = messages.last_mut()
        && last.role == role
    {
        last.content.append(&mut content);
        return;
    }
    messages.push(Message { role, content });
}

fn load_artifact_image_source(artifact: &ArtifactRef) -> Option<ImageSource> {
    if !artifact.mime.starts_with("image/") {
        return None;
    }
    let bytes = std::fs::read(&artifact.path).ok()?;
    Some(ImageSource::base64(
        artifact.mime.clone(),
        BASE64_STANDARD.encode(bytes),
    ))
}

fn load_artifact_image_block(artifact: &ArtifactRef) -> Option<ContentBlock> {
    load_artifact_image_source(artifact).map(|source| ContentBlock::Image {
        source,
        cache_control: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_proto::{Bounds, TokenUsage};
    use agent_tools::ui_tree::RawUiNode;
    use std::collections::VecDeque;

    struct ScriptedLlm {
        steps: Mutex<VecDeque<MessagesResponse>>,
    }

    impl LlmBackend for ScriptedLlm {
        fn stream_message<'a>(
            &'a self,
            _request: &'a MessagesRequest,
            _cancel: &'a CancellationToken,
            on_delta: &'a mut (dyn FnMut(StreamDelta) + Send),
        ) -> BoxFuture<'a, Result<MessagesResponse, LlmError>> {
            Box::pin(async move {
                let next = self
                    .steps
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("scripted LLM step");
                for block in &next.content {
                    if let ContentBlock::Text { text, .. } = block {
                        on_delta(StreamDelta::Text(text.clone()));
                    }
                }
                Ok(next)
            })
        }

        fn enable_prompt_caching(&self) -> bool {
            true
        }

        fn enable_thinking(&self) -> bool {
            true
        }

        fn model(&self) -> &str {
            "scripted-test"
        }
    }

    struct RecordingHost {
        actions: Mutex<Vec<DeviceAction>>,
        fail_semantic_click: bool,
    }

    impl HostBridge for RecordingHost {
        fn execute_device_action<'a>(
            &'a self,
            _session_id: Uuid,
            _call_id: String,
            action: DeviceAction,
            _cancel: &'a CancellationToken,
        ) -> BoxFuture<'a, Result<Value, String>> {
            Box::pin(async move {
                self.actions.lock().unwrap().push(action.clone());
                match action {
                    DeviceAction::DumpUiTree => Ok(serde_json::to_value(RawUiNode {
                        role: "Button".to_owned(),
                        text: Some("OK".to_owned()),
                        content_desc: None,
                        bounds: Bounds {
                            left: 100,
                            top: 200,
                            right: 300,
                            bottom: 400,
                        },
                        visible: true,
                        enabled: true,
                        clickable: true,
                        scrollable: false,
                        editable: false,
                        children: vec![],
                    })
                    .unwrap()),
                    DeviceAction::ClickNode { .. } if self.fail_semantic_click => {
                        Err("semantic click unsupported".to_owned())
                    }
                    DeviceAction::Tap { x, y } => Ok(json!({"tapped": [x, y]})),
                    other => Ok(json!({"ok": format!("{other:?}")})),
                }
            })
        }

        fn request_approval<'a>(
            &'a self,
            _session_id: Uuid,
            _approval_id: String,
            _summary: String,
            _risk_level: String,
            _cancel: &'a CancellationToken,
        ) -> BoxFuture<'a, Result<bool, String>> {
            Box::pin(async { Ok(true) })
        }
    }

    struct CollectSink(Mutex<Vec<AgentEvent>>);
    impl EventSink for CollectSink {
        fn emit(&self, event: AgentEvent) {
            self.0.lock().unwrap().push(event);
        }
    }

    #[tokio::test]
    async fn loop_executes_sandbox_fs_observe_and_coordinate_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let store = AgentStore::open(dir.path()).unwrap();
        let llm = Arc::new(ScriptedLlm {
            steps: Mutex::new(VecDeque::from([
                MessagesResponse {
                    id: "m1".to_owned(),
                    model: "scripted".to_owned(),
                    content: vec![
                        ContentBlock::Thinking {
                            thinking: "Write note and observe UI.".to_owned(),
                            signature: "sig1".to_owned(),
                        },
                        ContentBlock::ToolUse {
                            id: "t1".to_owned(),
                            name: "fs_write".to_owned(),
                            input: json!({"path": "memo.txt", "content": "hello mobile"}),
                        },
                        ContentBlock::ToolUse {
                            id: "t2".to_owned(),
                            name: "mobile_observe".to_owned(),
                            input: json!({"include_screenshot": false, "include_ui_tree": true}),
                        },
                    ],
                    stop_reason: Some("tool_use".to_owned()),
                    usage: TokenUsage {
                        input_tokens: 100,
                        output_tokens: 20,
                        cache_creation_input_tokens: 80,
                        cache_read_input_tokens: 0,
                    },
                },
                MessagesResponse {
                    id: "m2".to_owned(),
                    model: "scripted".to_owned(),
                    content: vec![ContentBlock::ToolUse {
                        id: "t3".to_owned(),
                        name: "mobile_action".to_owned(),
                        input: json!({"action": "click_node", "node_id": "@e1"}),
                    }],
                    stop_reason: Some("tool_use".to_owned()),
                    usage: TokenUsage {
                        input_tokens: 150,
                        output_tokens: 15,
                        cache_creation_input_tokens: 0,
                        cache_read_input_tokens: 120,
                    },
                },
                MessagesResponse {
                    id: "m3".to_owned(),
                    model: "scripted".to_owned(),
                    content: vec![ContentBlock::text("Done!")],
                    stop_reason: Some("end_turn".to_owned()),
                    usage: TokenUsage::default(),
                },
            ])),
        });
        let host = Arc::new(RecordingHost {
            actions: Mutex::new(Vec::new()),
            fail_semantic_click: true,
        });
        let sink = Arc::new(CollectSink(Mutex::new(Vec::new())));
        let manager = Arc::new(SessionManager::new(
            store,
            Some(llm),
            host.clone(),
            sink.clone(),
            false,
        ));

        let s = manager.create_session(None, Some("LoopTest")).unwrap();
        let handle = manager
            .start_turn(s.session_id, "Do demo".to_owned(), vec![])
            .unwrap();
        handle.await.unwrap();

        let memo =
            std::fs::read_to_string(manager.store().workspace_dir(s.session_id).join("memo.txt"))
                .unwrap();
        assert_eq!(memo, "hello mobile");

        let actions = host.actions.lock().unwrap();
        assert_eq!(actions.len(), 3);
        assert!(matches!(actions[0], DeviceAction::DumpUiTree));
        assert!(matches!(actions[1], DeviceAction::ClickNode { .. }));
        assert!(matches!(actions[2], DeviceAction::Tap { x: 200, y: 300 }));

        let events = manager.store().list_all_events(s.session_id).unwrap();
        assert!(events.len() >= 6);
        let rebuilt = build_messages_from_events(&events);
        assert!(rebuilt.iter().any(|m| {
            m.role == Role::Assistant
                && m.content.iter().any(|b| matches!(b, ContentBlock::Thinking { signature, .. } if signature == "sig1"))
        }));
    }

    fn provider(base_url: &str, api_key: &str) -> agent_proto::ProviderConfig {
        agent_proto::ProviderConfig {
            base_url: base_url.to_owned(),
            api_key: api_key.to_owned(),
            auth_mode: agent_proto::AuthMode::XApiKey,
            model: "workbuddy/hy4.1-flash".to_owned(),
            anthropic_version: "2023-06-01".to_owned(),
            anthropic_beta: Vec::new(),
            enable_prompt_caching: false,
            enable_thinking: false,
        }
    }

    #[test]
    fn lan_proxy_without_api_key_is_a_configured_provider() {
        assert!(
            provider_is_usable(&provider("http://192.168.31.102:3425", "")),
            "a saved LAN Anthropic-compatible endpoint must configure the engine"
        );
    }

    #[test]
    fn default_anthropic_host_without_api_key_stays_unconfigured() {
        assert!(!provider_is_usable(&provider(
            "https://api.anthropic.com",
            ""
        )));
        assert!(provider_is_usable(&provider(
            "https://api.anthropic.com/",
            "sk-test"
        )));
    }
}
