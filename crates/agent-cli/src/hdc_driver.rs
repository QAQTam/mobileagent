//! PC-side HarmonyOS driver. A third-party HAP cannot execute `uitest` or read
//! `/data/local/tmp`, so L4 runs here over `hdc` (USB now, `hdc tconn` later).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use agent_core::{BoxFuture, HostBridge};
use agent_proto::{DeviceAction, SystemKey};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const REMOTE_LAYOUT: &str = "/data/local/tmp/mobileagent-layout.json";
const REMOTE_SHOT: &str = "/data/local/tmp/mobileagent-shot.jpeg";

pub struct HdcDriver {
    bin: PathBuf,
    target: String,
    scratch: PathBuf,
}

impl HdcDriver {
    pub fn connect(bin: PathBuf, target: Option<&str>, scratch: PathBuf) -> Result<Self, String> {
        if !bin.is_file() {
            return Err(format!("hdc not found: {}", bin.display()));
        }
        fs::create_dir_all(&scratch).map_err(|err| err.to_string())?;
        let target = resolve_target(&bin, target)?;
        Ok(Self {
            bin,
            target,
            scratch,
        })
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn dump_ui_tree(&self) -> Result<Value, String> {
        self.shell(&["uitest", "dumpLayout", "-p", REMOTE_LAYOUT])?;
        let local = self.scratch.join(format!("layout-{}.json", stamp()));
        self.recv(REMOTE_LAYOUT, &local)?;
        let text = fs::read_to_string(&local).map_err(|err| err.to_string())?;
        serde_json::from_str(&text).map_err(|err| format!("uitest json: {err}"))
    }

    pub fn capture_screen(&self) -> Result<Value, String> {
        self.shell(&["snapshot_display", "-f", REMOTE_SHOT])?;
        let local = self.scratch.join(format!("shot-{}.jpeg", stamp()));
        self.recv(REMOTE_SHOT, &local)?;
        Ok(json!({
            "path": local.to_string_lossy(),
            "mime": "image/jpeg"
        }))
    }

    fn tap(&self, x: i32, y: i32) -> Result<Value, String> {
        let xs = x.to_string();
        let ys = y.to_string();
        let output = self.shell(&["uitest", "uiInput", "click", &xs, &ys])?;
        Ok(json!({"tapped": [x, y], "output": output.trim()}))
    }

    fn long_press(&self, x: i32, y: i32) -> Result<Value, String> {
        let xs = x.to_string();
        let ys = y.to_string();
        let output = self.shell(&["uitest", "uiInput", "longClick", &xs, &ys])?;
        Ok(json!({"long_pressed": [x, y], "output": output.trim()}))
    }

    fn swipe(&self, from_x: i32, from_y: i32, to_x: i32, to_y: i32) -> Result<Value, String> {
        let args = [
            from_x.to_string(),
            from_y.to_string(),
            to_x.to_string(),
            to_y.to_string(),
        ];
        let output = self.shell(&[
            "uitest", "uiInput", "swipe", &args[0], &args[1], &args[2], &args[3],
        ])?;
        Ok(json!({
            "swiped": [from_x, from_y, to_x, to_y],
            "output": output.trim()
        }))
    }

    fn input_text(&self, text: &str) -> Result<Value, String> {
        let output = self.shell(&["uitest", "uiInput", "text", text])?;
        Ok(json!({"input_text": text, "output": output.trim()}))
    }

    fn press_key(&self, key: SystemKey) -> Result<Value, String> {
        let name = match key {
            SystemKey::Back => "Back",
            SystemKey::Home => "Home",
            SystemKey::Recents => {
                return Err(
                    "uitest uiInput keyEvent has no Recents alias on this device".to_owned(),
                );
            }
        };
        let output = self.shell(&["uitest", "uiInput", "keyEvent", name])?;
        Ok(json!({"key": name, "output": output.trim()}))
    }

    fn exec_shell(&self, command: &str) -> Result<Value, String> {
        let output = self.shell(&["sh", "-c", command])?;
        Ok(json!({"output": output}))
    }

    fn shell(&self, remote_args: &[&str]) -> Result<String, String> {
        let mut args = vec!["-t", self.target.as_str(), "shell"];
        args.extend_from_slice(remote_args);
        self.run(&args)
    }

    fn recv(&self, remote: &str, local: &Path) -> Result<(), String> {
        if local.exists() {
            fs::remove_file(local).map_err(|err| err.to_string())?;
        }
        let local_str = local.to_string_lossy();
        self.run(&[
            "-t",
            self.target.as_str(),
            "file",
            "recv",
            remote,
            local_str.as_ref(),
        ])?;
        let meta = fs::metadata(local)
            .map_err(|err| format!("recv missing {}: {err}", local.display()))?;
        if meta.len() == 0 {
            return Err(format!("received empty file {}", local.display()));
        }
        Ok(())
    }

    fn run(&self, args: &[&str]) -> Result<String, String> {
        let output = Command::new(&self.bin)
            .args(args)
            .output()
            .map_err(|err| format!("failed to spawn {}: {err}", self.bin.display()))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            return Err(format!(
                "hdc {args:?} exited {:?}\n{stdout}{stderr}",
                output.status.code()
            ));
        }
        Ok(format!("{stdout}{stderr}"))
    }
}

impl HostBridge for HdcDriver {
    fn execute_device_action<'a>(
        &'a self,
        _session_id: Uuid,
        _call_id: String,
        action: DeviceAction,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err("cancelled".to_owned());
            }
            match action {
                DeviceAction::DumpUiTree => self.dump_ui_tree(),
                DeviceAction::CaptureScreen => self.capture_screen(),
                DeviceAction::Tap { x, y } => self.tap(x, y),
                DeviceAction::LongPress { x, y, .. } => self.long_press(x, y),
                DeviceAction::Swipe {
                    from_x,
                    from_y,
                    to_x,
                    to_y,
                    ..
                } => self.swipe(from_x, from_y, to_x, to_y),
                DeviceAction::InputText { text } => self.input_text(&text),
                DeviceAction::PressKey { key } => self.press_key(key),
                DeviceAction::ExecDebugShell { command } => self.exec_shell(&command),
                DeviceAction::ClickNode { .. } => {
                    Err("semantic click unsupported on hdc driver".to_owned())
                }
                DeviceAction::SetText { .. } => {
                    Err("set_text is not mapped; tap the field, then input_text".to_owned())
                }
                DeviceAction::ScrollNode { .. } => {
                    Err("scroll_node is not mapped; use swipe".to_owned())
                }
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
            println!("[hitl:{risk_level}] auto-approved for hdc debug: {summary}");
            Ok(true)
        })
    }
}

pub fn default_hdc_bin() -> PathBuf {
    if let Ok(path) = std::env::var("MOBILEAGENT_HDC") {
        let path = path.trim();
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    PathBuf::from(
        r"C:\Users\QAQTam\Downloads\command-line-tools\sdk\default\openharmony\toolchains\hdc.exe",
    )
}

fn resolve_target(bin: &Path, explicit: Option<&str>) -> Result<String, String> {
    if let Some(target) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(target.to_owned());
    }
    if let Ok(target) = std::env::var("MOBILEAGENT_HDC_TARGET") {
        let target = target.trim();
        if !target.is_empty() {
            return Ok(target.to_owned());
        }
    }
    let output = Command::new(bin)
        .args(["list", "targets"])
        .output()
        .map_err(|err| format!("hdc list targets: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "hdc list targets failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let targets: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.eq_ignore_ascii_case("[Empty]"))
        .collect();
    match targets.as_slice() {
        [only] => Ok((*only).to_owned()),
        [] => Err("no hdc targets connected".to_owned()),
        many => Err(format!(
            "multiple hdc targets, pass --hdc-target: {}",
            many.join(", ")
        )),
    }
}

fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}
