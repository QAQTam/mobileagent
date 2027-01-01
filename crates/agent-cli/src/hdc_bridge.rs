//! Local HTTP bridge exposing the PC-side hdc `DeviceDriver` to the HarmonyOS app.
//!
//! A third-party HAP cannot run `uitest` or `snapshot_display` on-device (ADR-0004),
//! so the tablet forwards `host_tool_requested` events here over the LAN. Requests
//! require a per-launch random token printed by the CLI.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agent_core::{BoxFuture, HostBridge};
use agent_proto::{DeviceAction, PROTOCOL_VERSION};
use agent_tools::media::{DEFAULT_JPEG_QUALITY, DEFAULT_MAX_LONG_EDGE, process_screenshot};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::hdc_driver::HdcDriver;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const TOKEN_HEADER: &str = "x-mobileagent-token";

pub type ActionRunner =
    dyn Fn(DeviceAction) -> BoxFuture<'static, Result<Value, String>> + Send + Sync;

#[derive(Debug, Clone, PartialEq, Eq)]
struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    content_length: usize,
}

#[derive(Deserialize)]
struct ToolRequest {
    #[allow(dead_code)]
    call_id: String,
    action: DeviceAction,
}

pub fn random_token() -> String {
    Uuid::new_v4().simple().to_string()
}

pub async fn serve(driver: Arc<HdcDriver>, bind: SocketAddr, token: String) -> Result<(), String> {
    let listener = TcpListener::bind(bind)
        .await
        .map_err(|err| format!("bind {bind}: {err}"))?;
    println!(
        "[hdc-bridge] listening on http://{bind} (target {})",
        driver.target()
    );
    println!("[hdc-bridge] token: {token}");

    let runner: Arc<ActionRunner> = Arc::new(move |action| {
        let driver = Arc::clone(&driver);
        Box::pin(async move {
            tokio::task::spawn_blocking(move || run_device_action(driver, action))
                .await
                .map_err(|err| format!("bridge worker failed: {err}"))?
        })
    });

    loop {
        let (mut stream, _) = listener
            .accept()
            .await
            .map_err(|err| format!("accept: {err}"))?;
        let runner = Arc::clone(&runner);
        let token = token.clone();
        tokio::spawn(async move {
            if let Err(err) = handle_connection(&mut stream, &runner, &token).await {
                eprintln!("[hdc-bridge] connection error: {err}");
            }
        });
    }
}

fn run_device_action(driver: Arc<HdcDriver>, action: DeviceAction) -> Result<Value, String> {
    // Screenshots are returned as base64 JPEG so the tablet can write them to its
    // own sandbox; Rust core's `ingest_screenshot` reads a local path, not a PC path.
    if matches!(action, DeviceAction::CaptureScreen) {
        let shot = driver.capture_screen()?;
        let path = shot
            .get("path")
            .and_then(Value::as_str)
            .ok_or("capture_screen returned no path")?;
        let bytes = std::fs::read(path).map_err(|err| format!("read screenshot: {err}"))?;
        let processed = process_screenshot(&bytes, DEFAULT_MAX_LONG_EDGE, DEFAULT_JPEG_QUALITY)
            .map_err(|err| format!("process screenshot: {err}"))?;
        return Ok(json!({
            "mime": processed.mime,
            "width": processed.width,
            "height": processed.height,
            "screenshot_base64": BASE64_STANDARD.encode(processed.bytes),
        }));
    }

    let cancel = CancellationToken::new();
    tokio::runtime::Handle::current().block_on(driver.execute_device_action(
        Uuid::nil(),
        "bridge".to_owned(),
        action,
        &cancel,
    ))
}

async fn handle_connection(
    stream: &mut TcpStream,
    runner: &Arc<ActionRunner>,
    token: &str,
) -> Result<(), String> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find_header_end(&raw) {
            break pos;
        }
        if raw.len() > MAX_HEADER_BYTES {
            return write_response(stream, "400 Bad Request", br#"{"ok":false,"error":"headers too large"}"#).await;
        }
        let n = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buf))
            .await
            .map_err(|_| "request header timeout".to_owned())?
            .map_err(|err| err.to_string())?;
        if n == 0 {
            return Ok(());
        }
        raw.extend_from_slice(&buf[..n]);
    };

    let header_text = String::from_utf8_lossy(&raw[..header_end]).into_owned();
    let req = parse_request(&header_text)?;
    let mut body = raw[header_end..].to_vec();
    while body.len() < req.content_length {
        if body.len() > MAX_BODY_BYTES {
            return write_response(stream, "413 Payload Too Large", br#"{"ok":false,"error":"body too large"}"#).await;
        }
        let n = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buf))
            .await
            .map_err(|_| "request body timeout".to_owned())?
            .map_err(|err| err.to_string())?;
        if n == 0 {
            return Err("incomplete request body".to_owned());
        }
        body.extend_from_slice(&buf[..n]);
    }
    body.truncate(req.content_length);

    let (status, response) = dispatch(runner, token, &req, &body).await;
    write_response(stream, status, response.as_bytes()).await
}

fn find_header_end(raw: &[u8]) -> Option<usize> {
    raw.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4)
}

fn parse_request(head: &str) -> Result<HttpRequest, String> {
    let mut lines = head.split("\r\n");
    let request_line = lines.next().ok_or("empty request")?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or("missing method")?.to_owned();
    let path = parts.next().ok_or("missing path")?.to_owned();
    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| format!("invalid header: {line}"))?;
        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
    }
    let content_length = match headers.get("content-length") {
        Some(raw) => {
            let len: usize = raw.parse().map_err(|_| "invalid content-length".to_owned())?;
            if len > MAX_BODY_BYTES {
                return Err("body too large".to_owned());
            }
            len
        }
        None => 0,
    };
    Ok(HttpRequest {
        method,
        path,
        headers,
        content_length,
    })
}

async fn dispatch(
    runner: &Arc<ActionRunner>,
    token: &str,
    req: &HttpRequest,
    body: &[u8],
) -> (&'static str, String) {
    if req.path == "/health" && req.method == "GET" {
        return (
            "200 OK",
            json!({"ok": true, "protocol_version": PROTOCOL_VERSION}).to_string(),
        );
    }
    if req.path != "/tool" {
        return ("404 Not Found", json!({"ok": false, "error": "not found"}).to_string());
    }
    if req.method != "POST" {
        return (
            "405 Method Not Allowed",
            json!({"ok": false, "error": "use POST"}).to_string(),
        );
    }
    if req.headers.get(TOKEN_HEADER).map(String::as_str) != Some(token) {
        return (
            "401 Unauthorized",
            json!({"ok": false, "error": "invalid bridge token"}).to_string(),
        );
    }
    let parsed: ToolRequest = match serde_json::from_slice(body) {
        Ok(parsed) => parsed,
        Err(err) => {
            return (
                "400 Bad Request",
                json!({"ok": false, "error": format!("invalid tool payload: {err}")}).to_string(),
            );
        }
    };
    match runner(parsed.action).await {
        Ok(payload) => ("200 OK", json!({"ok": true, "payload": payload}).to_string()),
        Err(err) => ("200 OK", json!({"ok": false, "error": err}).to_string()),
    }
}

async fn write_response(
    stream: &mut TcpStream,
    status: &'static str,
    body: &[u8],
) -> Result<(), String> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .await
        .map_err(|err| err.to_string())?;
    stream.write_all(body).await.map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runner(result: Result<Value, String>) -> Arc<ActionRunner> {
        Arc::new(move |_| {
            let result = result.clone();
            Box::pin(async move { result })
        })
    }

    #[test]
    fn parse_request_reads_method_path_and_length() {
        let head = "POST /tool HTTP/1.1\r\nHost: 127.0.0.1\r\nX-MobileAgent-Token: abc\r\nContent-Length: 12\r\n\r\n";
        let req = parse_request(head).expect("parse");
        assert_eq!(req.method, "POST");
        assert_eq!(req.path, "/tool");
        assert_eq!(req.content_length, 12);
        assert_eq!(req.headers.get(TOKEN_HEADER).map(String::as_str), Some("abc"));
    }

    #[tokio::test]
    async fn dispatch_requires_token_and_executes_action() {
        let exec = runner(Ok(json!({"tapped": [10, 20]})));
        let body = br#"{"call_id":"c1","action":{"action":"tap","x":10,"y":20}}"#;
        let mut req = parse_request("POST /tool HTTP/1.1\r\nContent-Length: 0\r\n\r\n").unwrap();
        req.content_length = body.len();
        req.headers
            .insert(TOKEN_HEADER.to_owned(), "secret".to_owned());

        let (status, out) = dispatch(&exec, "secret", &req, body).await;
        assert_eq!(status, "200 OK");
        let parsed: Value = serde_json::from_str(&out).expect("json");
        assert_eq!(parsed, json!({"ok": true, "payload": {"tapped": [10, 20]}}));

        let (status, out) = dispatch(&exec, "other", &req, body).await;
        assert_eq!(status, "401 Unauthorized");
        assert!(out.contains("invalid bridge token"));
    }

    #[tokio::test]
    async fn dispatch_returns_action_error_as_ok_false() {
        let exec = runner(Err("uitest failed".to_owned()));
        let body = br#"{"call_id":"c1","action":{"action":"dump_ui_tree"}}"#;
        let mut req = parse_request("POST /tool HTTP/1.1\r\nContent-Length: 0\r\n\r\n").unwrap();
        req.content_length = body.len();
        req.headers
            .insert(TOKEN_HEADER.to_owned(), "secret".to_owned());

        let (status, out) = dispatch(&exec, "secret", &req, body).await;
        assert_eq!(status, "200 OK");
        let parsed: Value = serde_json::from_str(&out).expect("json");
        assert_eq!(parsed, json!({"ok": false, "error": "uitest failed"}));
    }
}
