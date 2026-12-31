//! Platform-agnostic protocol contracts shared between Rust agent core,
//! the C ABI boundary (`agent-ffi`), HarmonyOS (ArkTS), and Android (Kotlin).
//!
//! Keep this crate free of IO, async runtimes, and platform-specific types.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Wire protocol version incremented on breaking JSON contract changes.
pub const PROTOCOL_VERSION: u32 = 1;

/// Authentication header strategy for Anthropic Messages compatible endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    #[default]
    XApiKey,
    Bearer,
}

/// Provider configuration matching Anthropic Messages compatible endpoints only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub auth_mode: AuthMode,
    pub model: String,
    #[serde(default = "default_anthropic_version")]
    pub anthropic_version: String,
    #[serde(default)]
    pub anthropic_beta: Vec<String>,
    #[serde(default = "default_true")]
    pub enable_prompt_caching: bool,
    #[serde(default)]
    pub enable_thinking: bool,
}

fn default_anthropic_version() -> String {
    "2023-06-01".to_owned()
}

fn default_true() -> bool {
    true
}

/// Initial configuration passed to `agent_create`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitConfig {
    /// Absolute app sandbox root directory (e.g. HarmonyOS `context.filesDir`).
    pub app_data_dir: String,
    /// Optional default provider config (may be configured later per session/settings).
    #[serde(default)]
    pub default_provider: Option<ProviderConfig>,
    /// Whether high-privilege wireless debugging tools are allowed when invoked.
    #[serde(default)]
    pub enable_wireless_debug: bool,
}

/// Externalized binary artifact metadata; raw bytes never travel inside JSON events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactRef {
    pub path: String,
    pub sha256: String,
    pub mime: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub byte_len: u64,
}

/// Normalized bounding box in physical display pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Cross-platform normalized accessibility node assigned a short label (`@e1`, `@e2`, ...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiNode {
    pub id: String,
    pub role: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub content_desc: Option<String>,
    pub bounds: Bounds,
    #[serde(default)]
    pub clickable: bool,
    #[serde(default)]
    pub scrollable: bool,
    #[serde(default)]
    pub editable: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub children: Vec<UiNode>,
}

/// Global hardware/system navigation keys across HarmonyOS and Android.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemKey {
    Back,
    Home,
    Recents,
}

/// Scroll direction for semantic node scrolling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollDirection {
    Up,
    Down,
    Left,
    Right,
}

/// Unified mobile device actions executed by platform `DeviceDriver` backends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum DeviceAction {
    CaptureScreen,
    DumpUiTree,
    ClickNode {
        node_id: String,
    },
    SetText {
        node_id: String,
        text: String,
    },
    ScrollNode {
        node_id: String,
        direction: ScrollDirection,
    },
    Tap {
        x: i32,
        y: i32,
    },
    LongPress {
        x: i32,
        y: i32,
        duration_ms: u32,
    },
    Swipe {
        from_x: i32,
        from_y: i32,
        to_x: i32,
        to_y: i32,
        duration_ms: u32,
    },
    InputText {
        text: String,
    },
    PressKey {
        key: SystemKey,
    },
    ExecDebugShell {
        command: String,
    },
}

/// Session lifecycle state reported to the native UI layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Idle,
    Running,
    WaitingForHostTool,
    WaitingForApproval,
    Cancelled,
    Error,
}

/// Compact session record returned by `Query::ListSessions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub session_id: Uuid,
    pub title: String,
    pub state: SessionState,
    pub next_seq: u64,
}

/// Commands dispatched asynchronously from ArkTS/Kotlin into Rust via `agent_dispatch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    CreateSession {
        #[serde(default)]
        request_id: Option<String>,
        #[serde(default)]
        title: Option<String>,
    },
    SendMessage {
        session_id: Uuid,
        text: String,
        #[serde(default)]
        attachments: Vec<ArtifactRef>,
    },
    CancelTurn {
        session_id: Uuid,
    },
    HostToolResult {
        session_id: Uuid,
        call_id: String,
        ok: bool,
        payload: serde_json::Value,
    },
    HitlDecision {
        session_id: Uuid,
        approval_id: String,
        approved: bool,
        #[serde(default)]
        note: Option<String>,
    },
}

/// One immutable `session_events` row returned by `Query::ListEvents`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEventRecord {
    pub session_id: Uuid,
    pub seq: u64,
    pub kind: String,
    pub payload: serde_json::Value,
    pub created_at_ms: i64,
}

/// Lightweight synchronous read queries executed via `agent_query`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Query {
    Ping,
    ListSessions,
    /// Read-only page of append-only session events. `after_seq` is exclusive.
    ListEvents {
        session_id: Uuid,
        #[serde(default)]
        after_seq: u64,
        /// `None` or `0` selects the default page size. The core caps the value.
        #[serde(default)]
        limit: Option<u32>,
    },
}

/// Response returned by `agent_query`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum QueryResponse {
    Pong {
        protocol_version: u32,
        engine_version: String,
    },
    Sessions {
        sessions: Vec<SessionSummary>,
    },
    Events {
        session_id: Uuid,
        events: Vec<SessionEventRecord>,
    },
    Error {
        code: String,
        message: String,
    },
}

/// Anthropic-compatible token usage metrics including prompt caching counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
}

/// Events emitted from Rust to ArkTS/Kotlin via `AgentEventCb`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    SessionCreated {
        #[serde(default)]
        request_id: Option<String>,
        session: SessionSummary,
    },
    SessionStateChanged {
        session_id: Uuid,
        seq: u64,
        state: SessionState,
    },
    AssistantTextDelta {
        session_id: Uuid,
        seq: u64,
        delta: String,
    },
    AssistantThinkingDelta {
        session_id: Uuid,
        seq: u64,
        delta: String,
    },
    HostToolRequested {
        session_id: Uuid,
        seq: u64,
        call_id: String,
        action: DeviceAction,
    },
    HitlRequested {
        session_id: Uuid,
        seq: u64,
        approval_id: String,
        summary: String,
        risk_level: String,
    },
    UsageUpdated {
        session_id: Uuid,
        seq: u64,
        usage: TokenUsage,
    },
    CompactionBoundary {
        session_id: Uuid,
        seq: u64,
        epoch: u64,
        summarized_up_to_seq: u64,
    },
    Error {
        #[serde(default)]
        session_id: Option<Uuid>,
        code: String,
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_and_event_roundtrip_json() {
        let cmd = Command::CreateSession {
            request_id: Some("req-1".to_owned()),
            title: Some("Demo".to_owned()),
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), cmd);

        let evt = AgentEvent::HostToolRequested {
            session_id: Uuid::nil(),
            seq: 1,
            call_id: "call-1".to_owned(),
            action: DeviceAction::ClickNode {
                node_id: "@e3".to_owned(),
            },
        };
        let evt_json = serde_json::to_string(&evt).unwrap();
        assert_eq!(serde_json::from_str::<AgentEvent>(&evt_json).unwrap(), evt);
    }

    #[test]
    fn fixture_smoke_deserializes() {
        let raw = include_str!("../../../fixtures/protocol-smoke.json");
        let parsed: serde_json::Value = serde_json::from_str(raw).unwrap();
        let _: InitConfig = serde_json::from_value(parsed["init_config"].clone()).unwrap();
        let _: Command = serde_json::from_value(parsed["create_session_command"].clone()).unwrap();
        let _: Query = serde_json::from_value(parsed["ping_query"].clone()).unwrap();
        let list_events: Query =
            serde_json::from_value(parsed["list_events_query"].clone()).unwrap();
        assert!(matches!(
            list_events,
            Query::ListEvents {
                after_seq: 0,
                limit: Some(50),
                ..
            }
        ));
        let _: AgentEvent = serde_json::from_value(parsed["host_tool_event"].clone()).unwrap();
    }
}
