//! Thin C ABI wrapping the Rust `agent-core` `SessionManager` as a `staticlib`.
//!
//! Safety contract (see ADR-0001):
//! - No panics may cross `extern "C"`; every exported entry uses `catch_unwind`.
//! - `AgentEventCb` pointers are valid ONLY for the duration of the synchronous call.
//!   Native callers (C++ N-API / JNI) must copy bytes before queueing onto UI threads.
//! - `agent_destroy` clears the callback sink under a write lock, cancels active turns,
//!   and shuts down the Tokio runtime before returning, preventing post-destroy callbacks.

use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::slice;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use agent_core::{BoxFuture, EventSink, HostBridge, SessionManager};
use agent_proto::{
    AgentEvent, Command, DeviceAction, InitConfig, PROTOCOL_VERSION, Query, QueryResponse,
};
use serde_json::Value;
use tokio::runtime::{Builder as RuntimeBuilder, Runtime};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub const AGENT_OK: i32 = 0;
pub const AGENT_ERR_NULL_PTR: i32 = 1;
pub const AGENT_ERR_INVALID_UTF8: i32 = 2;
pub const AGENT_ERR_INVALID_PAYLOAD: i32 = 3;
pub const AGENT_ERR_CLOSED: i32 = 4;
pub const AGENT_ERR_PANIC: i32 = -1;

/// Callback invoked from Rust worker threads to push UTF-8 JSON events to the host.
///
/// The `ptr` buffer is valid only during the synchronous invocation.
pub type AgentEventCb =
    Option<unsafe extern "C" fn(user_data: *mut c_void, ptr: *const u8, len: usize)>;

/// Owned byte buffer returned by `agent_query`. Must be released with `agent_bytes_free`.
#[repr(C)]
pub struct AgentBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl AgentBytes {
    fn from_vec(mut data: Vec<u8>) -> Self {
        let out = Self {
            ptr: data.as_mut_ptr(),
            len: data.len(),
            cap: data.capacity(),
        };
        std::mem::forget(data);
        out
    }

    #[cfg(test)]
    fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

struct CallbackTarget {
    cb: unsafe extern "C" fn(user_data: *mut c_void, ptr: *const u8, len: usize),
    user_data: usize,
}

struct CallbackSink {
    target: RwLock<Option<CallbackTarget>>,
}

impl CallbackSink {
    fn new(cb: AgentEventCb, user_data: *mut c_void) -> Self {
        let target = cb.map(|f| CallbackTarget {
            cb: f,
            user_data: user_data as usize,
        });
        Self {
            target: RwLock::new(target),
        }
    }

    fn close(&self) {
        if let Ok(mut guard) = self.target.write() {
            *guard = None;
        }
    }
}

impl EventSink for CallbackSink {
    fn emit(&self, event: AgentEvent) {
        let Ok(bytes) = serde_json::to_vec(&event) else {
            return;
        };
        let Ok(guard) = self.target.read() else {
            return;
        };
        if let Some(target) = guard.as_ref() {
            // SAFETY: host guarantees `user_data` stays valid until `agent_destroy` returns,
            // and the read lock ensures `close()` waits for any active callback to return.
            unsafe {
                (target.cb)(target.user_data as *mut c_void, bytes.as_ptr(), bytes.len());
            }
        }
    }
}

struct FfiHostBridge {
    sink: Arc<CallbackSink>,
    pending_tools: Mutex<HashMap<String, oneshot::Sender<Result<Value, String>>>>,
    pending_approvals: Mutex<HashMap<String, oneshot::Sender<Result<bool, String>>>>,
}

impl FfiHostBridge {
    fn new(sink: Arc<CallbackSink>) -> Self {
        Self {
            sink,
            pending_tools: Mutex::new(HashMap::new()),
            pending_approvals: Mutex::new(HashMap::new()),
        }
    }

    fn resolve_tool(&self, call_id: &str, ok: bool, payload: Value) {
        if let Ok(mut map) = self.pending_tools.lock()
            && let Some(tx) = map.remove(call_id)
        {
            let res = if ok {
                Ok(payload)
            } else {
                Err(payload.to_string())
            };
            let _ = tx.send(res);
        }
    }

    fn resolve_approval(&self, approval_id: &str, approved: bool) {
        if let Ok(mut map) = self.pending_approvals.lock()
            && let Some(tx) = map.remove(approval_id)
        {
            let _ = tx.send(Ok(approved));
        }
    }
}

impl HostBridge for FfiHostBridge {
    fn execute_device_action<'a>(
        &'a self,
        session_id: Uuid,
        call_id: String,
        action: DeviceAction,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            {
                let mut map = self
                    .pending_tools
                    .lock()
                    .map_err(|_| "pending_tools lock poisoned".to_owned())?;
                map.insert(call_id.clone(), tx);
            }
            self.sink.emit(AgentEvent::HostToolRequested {
                session_id,
                seq: 0,
                call_id: call_id.clone(),
                action,
            });
            let result = tokio::select! {
                _ = cancel.cancelled() => Err("cancelled".to_owned()),
                res = rx => res.unwrap_or_else(|_| Err("host tool channel closed".to_owned())),
            };
            if let Ok(mut map) = self.pending_tools.lock() {
                map.remove(&call_id);
            }
            result
        })
    }

    fn request_approval<'a>(
        &'a self,
        session_id: Uuid,
        approval_id: String,
        summary: String,
        risk_level: String,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            {
                let mut map = self
                    .pending_approvals
                    .lock()
                    .map_err(|_| "pending_approvals lock poisoned".to_owned())?;
                map.insert(approval_id.clone(), tx);
            }
            self.sink.emit(AgentEvent::HitlRequested {
                session_id,
                seq: 0,
                approval_id: approval_id.clone(),
                summary,
                risk_level,
            });
            let result = tokio::select! {
                _ = cancel.cancelled() => Err("cancelled".to_owned()),
                res = rx => res.unwrap_or_else(|_| Err("approval channel closed".to_owned())),
            };
            if let Ok(mut map) = self.pending_approvals.lock() {
                map.remove(&approval_id);
            }
            result
        })
    }
}

/// Opaque handle representing a single isolated agent engine instance.
pub struct AgentEngine {
    manager: Arc<SessionManager>,
    host: Arc<FfiHostBridge>,
    sink: Arc<CallbackSink>,
    runtime: Option<Runtime>,
}

impl AgentEngine {
    fn create(config: InitConfig, cb: AgentEventCb, user_data: *mut c_void) -> Result<Self, ()> {
        let runtime = RuntimeBuilder::new_multi_thread()
            .worker_threads(2)
            .thread_name("mobileagent-rt")
            .enable_all()
            .build()
            .map_err(|_| ())?;

        let sink = Arc::new(CallbackSink::new(cb, user_data));
        let host = Arc::new(FfiHostBridge::new(Arc::clone(&sink)));
        let manager = Arc::new(
            SessionManager::from_init_config(&config, host.clone(), sink.clone())
                .map_err(|_| ())?,
        );

        Ok(Self {
            manager,
            host,
            sink,
            runtime: Some(runtime),
        })
    }

    fn dispatch(&self, cmd: Command) -> i32 {
        let Some(rt) = self.runtime.as_ref() else {
            return AGENT_ERR_CLOSED;
        };
        let manager = Arc::clone(&self.manager);
        let sink = Arc::clone(&self.sink);

        match cmd {
            Command::CreateSession { request_id, title } => {
                rt.spawn(async move {
                    if let Err(err) = manager.create_session(request_id, title.as_deref()) {
                        sink.emit(AgentEvent::Error {
                            session_id: None,
                            code: "create_session_failed".to_owned(),
                            message: err.to_string(),
                        });
                    }
                });
                AGENT_OK
            }
            Command::SendMessage {
                session_id,
                text,
                attachments,
            } => {
                let _guard = rt.enter();
                if let Err(err) = manager.start_turn(session_id, text, attachments) {
                    sink.emit(AgentEvent::Error {
                        session_id: Some(session_id),
                        code: "send_message_failed".to_owned(),
                        message: err.to_string(),
                    });
                }
                AGENT_OK
            }
            Command::CancelTurn { session_id } => {
                manager.cancel_turn(session_id);
                AGENT_OK
            }
            Command::HostToolResult {
                call_id,
                ok,
                payload,
                ..
            } => {
                self.host.resolve_tool(&call_id, ok, payload);
                AGENT_OK
            }
            Command::HitlDecision {
                approval_id,
                approved,
                ..
            } => {
                self.host.resolve_approval(&approval_id, approved);
                AGENT_OK
            }
        }
    }

    fn query(&self, req: Query) -> QueryResponse {
        match req {
            Query::Ping => QueryResponse::Pong {
                protocol_version: PROTOCOL_VERSION,
                engine_version: env!("CARGO_PKG_VERSION").to_owned(),
            },
            Query::ListSessions => match self.manager.list_sessions() {
                Ok(sessions) => QueryResponse::Sessions { sessions },
                Err(err) => QueryResponse::Error {
                    code: "list_sessions_failed".to_owned(),
                    message: err.to_string(),
                },
            },
            Query::ListEvents {
                session_id,
                after_seq,
                limit,
            } => match self.manager.list_events(session_id, after_seq, limit) {
                Ok(events) => QueryResponse::Events { session_id, events },
                Err(err) => QueryResponse::Error {
                    code: "list_events_failed".to_owned(),
                    message: err.to_string(),
                },
            },
        }
    }

    fn shutdown(&mut self) {
        self.manager.cancel_all();
        self.sink.close();
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_timeout(Duration::from_secs(5));
        }
    }
}

impl Drop for AgentEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn error_response_bytes(code: &str, message: &str) -> AgentBytes {
    let resp = QueryResponse::Error {
        code: code.to_owned(),
        message: message.to_owned(),
    };
    let data = serde_json::to_vec(&resp).unwrap_or_default();
    AgentBytes::from_vec(data)
}

/// Creates a new `AgentEngine` instance from a null-terminated UTF-8 JSON `InitConfig`.
/// Returns `NULL` on invalid input, runtime failure, or panic.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn agent_create(
    init_config_json: *const c_char,
    cb: AgentEventCb,
    user_data: *mut c_void,
) -> *mut AgentEngine {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if init_config_json.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: caller guarantees `init_config_json` points to a valid C string.
        let Ok(cfg_str) = (unsafe { CStr::from_ptr(init_config_json) }).to_str() else {
            return ptr::null_mut();
        };
        let Ok(cfg) = serde_json::from_str::<InitConfig>(cfg_str) else {
            return ptr::null_mut();
        };
        match AgentEngine::create(cfg, cb, user_data) {
            Ok(engine) => Box::into_raw(Box::new(engine)),
            Err(()) => ptr::null_mut(),
        }
    }));

    result.unwrap_or(ptr::null_mut())
}

/// Stops callbacks, shuts down the Tokio runtime, and frees `engine`.
/// Passing `NULL` is a safe no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn agent_destroy(engine: *mut AgentEngine) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if engine.is_null() {
            return;
        }
        // SAFETY: caller transfers unique ownership back to Rust once.
        let mut boxed = unsafe { Box::from_raw(engine) };
        boxed.shutdown();
    }));
}

/// Dispatches an asynchronous UTF-8 JSON `Command` to `engine`.
/// Returns `0` (`AGENT_OK`) if accepted; non-zero on error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn agent_dispatch(
    engine: *mut AgentEngine,
    cmd_ptr: *const u8,
    cmd_len: usize,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if engine.is_null() || cmd_ptr.is_null() {
            return AGENT_ERR_NULL_PTR;
        }
        // SAFETY: `engine` is valid while not destroyed; `cmd_ptr` covers `cmd_len` bytes.
        let engine_ref = unsafe { &*engine };
        let bytes = unsafe { slice::from_raw_parts(cmd_ptr, cmd_len) };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return AGENT_ERR_INVALID_UTF8;
        };
        let Ok(cmd) = serde_json::from_str::<Command>(text) else {
            return AGENT_ERR_INVALID_PAYLOAD;
        };
        engine_ref.dispatch(cmd)
    }));

    result.unwrap_or(AGENT_ERR_PANIC)
}

/// Executes a lightweight synchronous UTF-8 JSON `Query` and returns owned JSON bytes.
/// Caller must release the returned buffer with `agent_bytes_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn agent_query(
    engine: *mut AgentEngine,
    req_ptr: *const u8,
    req_len: usize,
) -> AgentBytes {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if engine.is_null() || req_ptr.is_null() {
            return error_response_bytes("null_ptr", "engine or req_ptr is null");
        }
        // SAFETY: `engine` is valid while not destroyed; `req_ptr` covers `req_len` bytes.
        let engine_ref = unsafe { &*engine };
        let bytes = unsafe { slice::from_raw_parts(req_ptr, req_len) };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return error_response_bytes("invalid_utf8", "query payload is not valid UTF-8");
        };
        let Ok(req) = serde_json::from_str::<Query>(text) else {
            return error_response_bytes("invalid_payload", "failed to decode Query JSON");
        };
        let resp = engine_ref.query(req);
        let data = serde_json::to_vec(&resp).unwrap_or_default();
        AgentBytes::from_vec(data)
    }));

    result.unwrap_or_else(|_| error_response_bytes("panic", "rust panic trapped at FFI boundary"))
}

/// Frees a byte buffer previously returned by `agent_query`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn agent_bytes_free(bytes: AgentBytes) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if bytes.ptr.is_null() || bytes.cap == 0 {
            return;
        }
        // SAFETY: `bytes` originated from `AgentBytes::from_vec`.
        let _ = unsafe { Vec::from_raw_parts(bytes.ptr, bytes.len, bytes.cap) };
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::sync::mpsc;

    unsafe extern "C" fn capture_cb(user_data: *mut c_void, ptr: *const u8, len: usize) {
        let tx = unsafe { &*(user_data as *const mpsc::Sender<String>) };
        let bytes = unsafe { slice::from_raw_parts(ptr, len) };
        let s = String::from_utf8_lossy(bytes).into_owned();
        let _ = tx.send(s);
    }

    #[test]
    fn ffi_create_query_dispatch_destroy_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = mpsc::channel::<String>();
        let tx_ptr = Box::into_raw(Box::new(tx));

        let cfg_json = serde_json::json!({
            "app_data_dir": dir.path().to_string_lossy(),
        })
        .to_string();
        let cfg = CString::new(cfg_json).unwrap();
        let engine = unsafe { agent_create(cfg.as_ptr(), Some(capture_cb), tx_ptr.cast()) };
        assert!(!engine.is_null());

        let ping = br#"{"type":"ping"}"#;
        let ping_out = unsafe { agent_query(engine, ping.as_ptr(), ping.len()) };
        let ping_json = unsafe {
            std::str::from_utf8(slice::from_raw_parts(ping_out.ptr, ping_out.len))
                .unwrap()
                .to_owned()
        };
        unsafe { agent_bytes_free(ping_out) };
        assert!(ping_json.contains(r#""type":"pong""#));

        let create_cmd = br#"{"type":"create_session","request_id":"r1","title":"Smoke"}"#;
        let rc = unsafe { agent_dispatch(engine, create_cmd.as_ptr(), create_cmd.len()) };
        assert_eq!(rc, AGENT_OK);

        let evt_json = rx
            .recv_timeout(Duration::from_secs(3))
            .expect("event received");
        let evt: AgentEvent = serde_json::from_str(&evt_json).unwrap();
        let session_id = match &evt {
            AgentEvent::SessionCreated {
                request_id,
                session,
            } => {
                assert_eq!(request_id.as_deref(), Some("r1"));
                assert_eq!(session.title, "Smoke");
                session.session_id
            }
            other => panic!("unexpected event: {other:?}"),
        };

        let list = br#"{"type":"list_sessions"}"#;
        let list_out = unsafe { agent_query(engine, list.as_ptr(), list.len()) };
        let list_json = unsafe {
            std::str::from_utf8(slice::from_raw_parts(list_out.ptr, list_out.len))
                .unwrap()
                .to_owned()
        };
        unsafe { agent_bytes_free(list_out) };
        assert!(list_json.contains("Smoke"));

        let events_query = serde_json::json!({
            "type": "list_events",
            "session_id": session_id,
            "after_seq": 0
        })
        .to_string();
        let events_out = unsafe { agent_query(engine, events_query.as_ptr(), events_query.len()) };
        let events_json = unsafe {
            std::str::from_utf8(slice::from_raw_parts(events_out.ptr, events_out.len))
                .unwrap()
                .to_owned()
        };
        unsafe { agent_bytes_free(events_out) };
        assert!(events_json.contains(r#""type":"events""#));
        assert!(events_json.contains(r#""events":[]"#));

        unsafe { agent_destroy(engine) };
        unsafe { drop(Box::from_raw(tx_ptr)) };
    }

    #[test]
    fn null_inputs_fail_safely() {
        assert!(unsafe { agent_create(ptr::null(), None, ptr::null_mut()) }.is_null());
        unsafe { agent_destroy(ptr::null_mut()) };
        assert_eq!(
            unsafe { agent_dispatch(ptr::null_mut(), ptr::null(), 0) },
            AGENT_ERR_NULL_PTR
        );
        unsafe { agent_bytes_free(AgentBytes::empty()) };
    }
}
