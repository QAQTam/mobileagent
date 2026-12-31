//! Thin C ABI wrapping the Rust agent runtime as a `staticlib`.
//!
//! Safety contract (see ADR-0001):
//! - No panics may cross `extern "C"`; every exported entry uses `catch_unwind`.
//! - `AgentEventCb` pointers are valid ONLY for the duration of the synchronous call.
//!   Native callers (C++ N-API / JNI) must copy bytes before queueing onto UI threads.
//! - `agent_destroy` clears the callback sink under a write lock and shuts down the
//!   Tokio runtime before returning, preventing post-destroy callbacks.

use std::ffi::{CStr, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::slice;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use agent_proto::{
    AgentEvent, Command, InitConfig, PROTOCOL_VERSION, Query, QueryResponse, SessionState,
    SessionSummary,
};
use tokio::runtime::{Builder as RuntimeBuilder, Runtime};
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
pub type AgentEventCb = Option<unsafe extern "C" fn(user_data: *mut c_void, ptr: *const u8, len: usize)>;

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

// Guarded by RwLock: clearing on destroy guarantees no callbacks execute after `agent_destroy`.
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

    fn emit_json(&self, event: &AgentEvent) {
        let Ok(bytes) = serde_json::to_vec(event) else {
            return;
        };
        let Ok(guard) = self.target.read() else {
            return;
        };
        if let Some(target) = guard.as_ref() {
            // SAFETY: host guarantees `user_data` stays valid until `agent_destroy` returns,
            // and we hold the read lock across the call so `close()` waits for completion.
            unsafe {
                (target.cb)(
                    target.user_data as *mut c_void,
                    bytes.as_ptr(),
                    bytes.len(),
                );
            }
        }
    }

    fn close(&self) {
        if let Ok(mut guard) = self.target.write() {
            *guard = None;
        }
    }
}

#[derive(Default)]
struct InMemorySessions {
    items: Vec<SessionSummary>,
}

/// Opaque handle representing a single isolated agent engine instance.
pub struct AgentEngine {
    _config: InitConfig,
    sessions: Arc<Mutex<InMemorySessions>>,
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

        Ok(Self {
            _config: config,
            sessions: Arc::new(Mutex::new(InMemorySessions::default())),
            sink: Arc::new(CallbackSink::new(cb, user_data)),
            runtime: Some(runtime),
        })
    }

    fn dispatch(&self, cmd: Command) -> i32 {
        let Some(rt) = self.runtime.as_ref() else {
            return AGENT_ERR_CLOSED;
        };
        let sessions = Arc::clone(&self.sessions);
        let sink = Arc::clone(&self.sink);

        match cmd {
            Command::CreateSession { request_id, title } => {
                rt.spawn(async move {
                    let summary = SessionSummary {
                        session_id: Uuid::new_v4(),
                        title: title.unwrap_or_else(|| "New Session".to_owned()),
                        state: SessionState::Idle,
                        next_seq: 1,
                    };
                    if let Ok(mut store) = sessions.lock() {
                        store.items.push(summary.clone());
                    }
                    sink.emit_json(&AgentEvent::SessionCreated {
                        request_id,
                        session: summary,
                    });
                });
                AGENT_OK
            }
            Command::SendMessage { session_id, .. }
            | Command::CancelTurn { session_id }
            | Command::HostToolResult { session_id, .. }
            | Command::HitlDecision { session_id, .. } => {
                rt.spawn(async move {
                    sink.emit_json(&AgentEvent::Error {
                        session_id: Some(session_id),
                        code: "not_implemented_m0".to_owned(),
                        message: "agent loop lands in M1 (agent-core)".to_owned(),
                    });
                });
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
            Query::ListSessions => match self.sessions.lock() {
                Ok(store) => QueryResponse::Sessions {
                    sessions: store.items.clone(),
                },
                Err(_) => QueryResponse::Error {
                    code: "lock_poisoned".to_owned(),
                    message: "session store mutex poisoned".to_owned(),
                },
            },
        }
    }

    fn shutdown(&mut self) {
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
        let (tx, rx) = mpsc::channel::<String>();
        let tx_box = Box::new(tx);
        let tx_ptr = Box::into_raw(tx_box);

        let cfg = CString::new(r#"{"app_data_dir":"/tmp/mobileagent-test"}"#).unwrap();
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

        let evt_json = rx.recv_timeout(Duration::from_secs(3)).expect("event received");
        let evt: AgentEvent = serde_json::from_str(&evt_json).unwrap();
        match evt {
            AgentEvent::SessionCreated {
                request_id,
                session,
            } => {
                assert_eq!(request_id.as_deref(), Some("r1"));
                assert_eq!(session.title, "Smoke");
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let list = br#"{"type":"list_sessions"}"#;
        let list_out = unsafe { agent_query(engine, list.as_ptr(), list.len()) };
        let list_json = unsafe {
            std::str::from_utf8(slice::from_raw_parts(list_out.ptr, list_out.len))
                .unwrap()
                .to_owned()
        };
        unsafe { agent_bytes_free(list_out) };
        assert!(list_json.contains("Smoke"));

        unsafe { agent_destroy(engine) };
        // Reclaim sender only after `agent_destroy` guarantees no further callbacks.
        unsafe { drop(Box::from_raw(tx_ptr)) };
    }

    #[test]
    fn null_inputs_fail_safely() {
        assert!(unsafe { agent_create(ptr::null(), None, ptr::null_mut()) }.is_null());
        unsafe { agent_destroy(ptr::null_mut()) };
        assert_eq!(unsafe { agent_dispatch(ptr::null_mut(), ptr::null(), 0) }, AGENT_ERR_NULL_PTR);
        unsafe { agent_bytes_free(AgentBytes::empty()) };
    }
}
