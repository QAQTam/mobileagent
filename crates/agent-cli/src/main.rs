//! Desktop debugging shell, deterministic demo, and PC-side HarmonyOS hdc driver.

mod hdc_bridge;
mod hdc_driver;

use std::collections::VecDeque;
use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use agent_core::{BoxFuture, EventSink, HostBridge, LlmBackend, SessionManager};
use agent_llm_anthropic::{
    AnthropicClient, ContentBlock, LlmError, MessagesRequest, MessagesResponse, StreamDelta,
};
use agent_proto::{AgentEvent, AuthMode, Bounds, DeviceAction, ProviderConfig, TokenUsage};
use agent_store::AgentStore;
use agent_tools::media::{DEFAULT_JPEG_QUALITY, DEFAULT_MAX_LONG_EDGE, process_screenshot};
use agent_tools::ui_tree::{
    RawUiNode, coerce_host_ui_tree, normalize_ui_tree, render_compact_tree,
};
use hdc_driver::{HdcDriver, default_hdc_bin};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct StdoutSink;
impl EventSink for StdoutSink {
    fn emit(&self, event: AgentEvent) {
        match event {
            AgentEvent::SessionCreated { session, .. } => {
                println!(
                    "[session] created {} ({})",
                    session.title, session.session_id
                );
            }
            AgentEvent::AssistantThinkingDelta { delta, .. } => {
                print!("[thinking] {delta}");
            }
            AgentEvent::AssistantTextDelta { delta, .. } => {
                print!("{delta}");
            }
            AgentEvent::UsageUpdated { usage, .. } => {
                println!(
                    "\n[usage] in={} out={} cache_create={} cache_read={}",
                    usage.input_tokens,
                    usage.output_tokens,
                    usage.cache_creation_input_tokens,
                    usage.cache_read_input_tokens
                );
            }
            AgentEvent::SessionStateChanged { state, .. } => {
                println!("[state] {state:?}");
            }
            AgentEvent::Error { code, message, .. } => {
                eprintln!("[error] {code}: {message}");
            }
            _ => {}
        }
    }
}

struct FakeDeviceDriver;
impl HostBridge for FakeDeviceDriver {
    fn execute_device_action<'a>(
        &'a self,
        _session_id: Uuid,
        call_id: String,
        action: DeviceAction,
        _cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            println!("[device:{call_id}] {action:?}");
            match action {
                DeviceAction::DumpUiTree => Ok(serde_json::to_value(RawUiNode {
                    role: "Column".to_owned(),
                    text: None,
                    content_desc: None,
                    bounds: Bounds {
                        left: 0,
                        top: 0,
                        right: 1080,
                        bottom: 2400,
                    },
                    visible: true,
                    enabled: true,
                    clickable: false,
                    scrollable: false,
                    editable: false,
                    children: vec![RawUiNode {
                        role: "Button".to_owned(),
                        text: Some("Open Settings".to_owned()),
                        content_desc: None,
                        bounds: Bounds {
                            left: 80,
                            top: 880,
                            right: 1000,
                            bottom: 1020,
                        },
                        visible: true,
                        enabled: true,
                        clickable: true,
                        scrollable: false,
                        editable: false,
                        children: vec![],
                    }],
                })
                .unwrap()),
                other => Ok(json!({"executed": format!("{other:?}")})),
            }
        })
    }

    fn request_approval<'a>(
        &'a self,
        _session_id: Uuid,
        _approval_id: String,
        summary: String,
        risk_level: String,
        _cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            println!("[hitl:{risk_level}] auto-approved in demo: {summary}");
            Ok(true)
        })
    }
}

struct DemoLlm {
    steps: Mutex<VecDeque<MessagesResponse>>,
}

impl LlmBackend for DemoLlm {
    fn stream_message<'a>(
        &'a self,
        _request: &'a MessagesRequest,
        _cancel: &'a CancellationToken,
        on_delta: &'a mut (dyn FnMut(StreamDelta) + Send),
    ) -> BoxFuture<'a, Result<MessagesResponse, LlmError>> {
        Box::pin(async move {
            let resp = self
                .steps
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(MessagesResponse {
                    id: "demo-end".to_owned(),
                    model: "demo".to_owned(),
                    content: vec![ContentBlock::text("Demo finished.")],
                    stop_reason: Some("end_turn".to_owned()),
                    usage: TokenUsage::default(),
                });
            for b in &resp.content {
                match b {
                    ContentBlock::Thinking { thinking, .. } => {
                        on_delta(StreamDelta::Thinking(thinking.clone()))
                    }
                    ContentBlock::Text { text, .. } => on_delta(StreamDelta::Text(text.clone())),
                    _ => {}
                }
            }
            Ok(resp)
        })
    }

    fn enable_prompt_caching(&self) -> bool {
        true
    }
    fn enable_thinking(&self) -> bool {
        true
    }
    fn model(&self) -> &str {
        "demo-claude-sonnet"
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();
    let data_dir = arg_value(&args, "--data-dir").unwrap_or_else(|| ".mobileagent-dev".to_owned());
    let demo_mode = args.iter().any(|a| a == "--demo");
    let hdc_mode = args.iter().any(|a| a == "--hdc" || a == "--hdc-probe");
    let bridge_mode = args.iter().any(|a| a == "--hdc-bridge");

    let hdc_driver = if hdc_mode || bridge_mode {
        let bin = arg_value(&args, "--hdc-bin")
            .map(PathBuf::from)
            .unwrap_or_else(default_hdc_bin);
        let scratch = PathBuf::from(&data_dir).join("hdc");
        Some(
            HdcDriver::connect(bin, arg_value(&args, "--hdc-target").as_deref(), scratch)
                .expect("connect hdc"),
        )
    } else {
        None
    };
    if bridge_mode {
        let driver = Arc::new(hdc_driver.expect("hdc bridge driver"));
        let bind: SocketAddr = arg_value(&args, "--hdc-bridge-bind")
            .unwrap_or_else(|| "0.0.0.0:37842".to_owned())
            .parse()
            .expect("invalid --hdc-bridge-bind");
        let token =
            arg_value(&args, "--hdc-bridge-token").unwrap_or_else(hdc_bridge::random_token);
        hdc_bridge::serve(driver, bind, token)
            .await
            .expect("serve hdc bridge");
        return;
    }
    if args.iter().any(|a| a == "--hdc-probe") {
        let driver = hdc_driver.expect("hdc probe driver");
        run_hdc_probe(&driver);
        return;
    }

    let store = AgentStore::open(&data_dir).expect("open AgentStore");
    let host: Arc<dyn HostBridge> = match hdc_driver {
        Some(driver) => {
            println!("[hdc] target {}", driver.target());
            Arc::new(driver)
        }
        None => Arc::new(FakeDeviceDriver),
    };
    let sink = Arc::new(StdoutSink);

    let llm: Arc<dyn LlmBackend> = if demo_mode {
        Arc::new(DemoLlm {
            steps: Mutex::new(VecDeque::from([
                MessagesResponse {
                    id: "m1".to_owned(),
                    model: "demo".to_owned(),
                    content: vec![
                        ContentBlock::Thinking {
                            thinking: "Inspect UI tree and save a note.\n".to_owned(),
                            signature: "demo_sig".to_owned(),
                        },
                        ContentBlock::ToolUse {
                            id: "u1".to_owned(),
                            name: "mobile_observe".to_owned(),
                            input: json!({"include_screenshot": false, "include_ui_tree": true}),
                        },
                        ContentBlock::ToolUse {
                            id: "u2".to_owned(),
                            name: "fs_write".to_owned(),
                            input: json!({"path": "plan.md", "content": "- click @e1\n"}),
                        },
                    ],
                    stop_reason: Some("tool_use".to_owned()),
                    usage: TokenUsage {
                        input_tokens: 900,
                        output_tokens: 60,
                        cache_creation_input_tokens: 750,
                        cache_read_input_tokens: 0,
                    },
                },
                MessagesResponse {
                    id: "m2".to_owned(),
                    model: "demo".to_owned(),
                    content: vec![
                        ContentBlock::ToolUse {
                            id: "u3".to_owned(),
                            name: "mobile_action".to_owned(),
                            input: json!({"action": "click_node", "node_id": "@e1"}),
                        },
                        ContentBlock::text("Clicked Open Settings via semantic label @e1.\n"),
                    ],
                    stop_reason: Some("tool_use".to_owned()),
                    usage: TokenUsage {
                        input_tokens: 1020,
                        output_tokens: 35,
                        cache_creation_input_tokens: 0,
                        cache_read_input_tokens: 820,
                    },
                },
                MessagesResponse {
                    id: "m3".to_owned(),
                    model: "demo".to_owned(),
                    content: vec![ContentBlock::text("All done!\n")],
                    stop_reason: Some("end_turn".to_owned()),
                    usage: TokenUsage {
                        input_tokens: 1060,
                        output_tokens: 12,
                        cache_creation_input_tokens: 0,
                        cache_read_input_tokens: 950,
                    },
                },
            ])),
        })
    } else {
        let base_url = env::var("ANTHROPIC_BASE_URL")
            .unwrap_or_else(|_| "https://api.anthropic.com".to_owned());
        let api_key = env::var("ANTHROPIC_API_KEY").expect("set ANTHROPIC_API_KEY or pass --demo");
        let model = env::var("ANTHROPIC_MODEL").unwrap_or_else(|_| "claude-sonnet-4-5".to_owned());
        let auth_mode = match env::var("ANTHROPIC_AUTH_MODE").as_deref() {
            Ok("bearer") => AuthMode::Bearer,
            _ => AuthMode::XApiKey,
        };
        let cfg = ProviderConfig {
            base_url,
            api_key,
            auth_mode,
            model,
            anthropic_version: "2023-06-01".to_owned(),
            anthropic_beta: vec![],
            enable_prompt_caching: true,
            enable_thinking: true,
        };
        Arc::new(AnthropicClient::new(cfg).expect("init AnthropicClient"))
    };

    let manager = Arc::new(SessionManager::new(store, Some(llm), host, sink, hdc_mode));
    let session = manager
        .create_session(Some("cli-1".to_owned()), Some("CLI Session"))
        .expect("create session");
    let prompt = if demo_mode {
        "Open Settings and record the plan.".to_owned()
    } else {
        positional_args(&args).join(" ")
    };
    let handle = manager
        .start_turn(session.session_id, prompt, vec![])
        .expect("start turn");
    handle.await.expect("join turn");
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].clone())
}

fn positional_args(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip_value = false;
    for arg in args.iter().skip(1) {
        if skip_value {
            skip_value = false;
            continue;
        }
        if arg == "--data-dir"
            || arg == "--hdc-bin"
            || arg == "--hdc-target"
            || arg == "--hdc-bridge-bind"
            || arg == "--hdc-bridge-token"
        {
            skip_value = true;
            continue;
        }
        if arg.starts_with("--") {
            continue;
        }
        out.push(arg.clone());
    }
    out
}

fn run_hdc_probe(driver: &HdcDriver) {
    println!("[hdc] target {}", driver.target());
    let tree = driver.dump_ui_tree().expect("dump ui tree");
    let raw = coerce_host_ui_tree(&tree).expect("parse uitest tree");
    let (nodes, labels) = normalize_ui_tree(&raw);
    let compact = render_compact_tree(&nodes);
    let lines: Vec<&str> = compact.lines().collect();
    println!("[hdc] labels={} lines={}", labels.len(), lines.len());
    for line in lines.iter().take(12) {
        println!("{line}");
    }
    let shot = driver.capture_screen().expect("capture screen");
    let path = shot
        .get("path")
        .and_then(|v| v.as_str())
        .expect("screenshot path");
    let bytes = std::fs::read(path).expect("read screenshot");
    let processed =
        process_screenshot(&bytes, DEFAULT_MAX_LONG_EDGE, DEFAULT_JPEG_QUALITY).expect("scale");
    println!(
        "[hdc] screenshot {} bytes -> {}x{} jpeg {} bytes ({path})",
        bytes.len(),
        processed.width,
        processed.height,
        processed.bytes.len()
    );
}

#[cfg(test)]
mod tests {
    use super::positional_args;

    #[test]
    fn positional_args_skip_flag_values() {
        let args = [
            "agent-cli",
            "--data-dir",
            "C:/tmp/data",
            "--hdc",
            "--hdc-target",
            "SERIAL",
            "open",
            "settings",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
        assert_eq!(positional_args(&args), vec!["open", "settings"]);
    }
}
