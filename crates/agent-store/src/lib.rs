//! SQLite (WAL) append-only session event store and content-addressed artifact storage.
//!
//! Constitutional invariant (ADR-0005):
//! `session_events` is strictly append-only, enforced by SQLite `BEFORE UPDATE` and
//! `BEFORE DELETE` triggers that abort any mutation or deletion attempt.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use agent_proto::{ArtifactRef, SessionState, SessionSummary};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("session not found: {0}")]
    SessionNotFound(Uuid),
    #[error("invalid uuid stored in database: {0}")]
    InvalidUuid(String),
    #[error("invalid state stored in database: {0}")]
    InvalidState(String),
    #[error("store mutex poisoned")]
    LockPoisoned,
}

/// Event kinds recorded in the immutable `session_events` log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    UserMessage,
    AssistantMessage,
    ToolUse,
    ToolResult,
    StateChange,
    Usage,
    CompactionEpoch,
}

impl EventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UserMessage => "user_message",
            Self::AssistantMessage => "assistant_message",
            Self::ToolUse => "tool_use",
            Self::ToolResult => "tool_result",
            Self::StateChange => "state_change",
            Self::Usage => "usage",
            Self::CompactionEpoch => "compaction_epoch",
        }
    }

    fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw {
            "user_message" => Ok(Self::UserMessage),
            "assistant_message" => Ok(Self::AssistantMessage),
            "tool_use" => Ok(Self::ToolUse),
            "tool_result" => Ok(Self::ToolResult),
            "state_change" => Ok(Self::StateChange),
            "usage" => Ok(Self::Usage),
            "compaction_epoch" => Ok(Self::CompactionEpoch),
            other => Err(StoreError::InvalidState(format!(
                "unknown event_kind: {other}"
            ))),
        }
    }
}

/// Immutable event row returned from `session_events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredEvent {
    pub session_id: Uuid,
    pub seq: u64,
    pub kind: EventKind,
    pub payload: serde_json::Value,
    pub created_at_ms: i64,
}

/// Thread-safe handle to the local SQLite store and sandbox directories.
#[derive(Clone)]
pub struct AgentStore {
    app_data_dir: PathBuf,
    workspaces_root: PathBuf,
    artifacts_root: PathBuf,
    conn: Arc<Mutex<Connection>>,
}

impl AgentStore {
    /// Opens (or initializes) `<app_data_dir>/store/mobileagent.db` in WAL mode.
    pub fn open(app_data_dir: impl AsRef<Path>) -> Result<Self, StoreError> {
        let app_data_dir = app_data_dir.as_ref().to_path_buf();
        let store_dir = app_data_dir.join("store");
        let workspaces_root = app_data_dir.join("workspaces");
        let artifacts_root = app_data_dir.join("artifacts");

        fs::create_dir_all(&store_dir)?;
        fs::create_dir_all(&workspaces_root)?;
        fs::create_dir_all(&artifacts_root)?;

        let db_path = store_dir.join("mobileagent.db");
        let conn = Connection::open(db_path)?;
        init_schema(&conn)?;

        Ok(Self {
            app_data_dir,
            workspaces_root,
            artifacts_root,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn app_data_dir(&self) -> &Path {
        &self.app_data_dir
    }

    pub fn workspace_dir(&self, session_id: Uuid) -> PathBuf {
        self.workspaces_root.join(session_id.to_string())
    }

    pub fn artifact_dir(&self, session_id: Uuid) -> PathBuf {
        self.artifacts_root.join(session_id.to_string())
    }

    pub fn create_session(&self, title: Option<&str>) -> Result<SessionSummary, StoreError> {
        let session_id = Uuid::new_v4();
        let title = title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("New Session")
            .to_owned();
        let now = now_epoch_ms();

        fs::create_dir_all(self.workspace_dir(session_id))?;
        fs::create_dir_all(self.artifact_dir(session_id))?;

        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        conn.execute(
            "INSERT INTO sessions (session_id, title, state, next_seq, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, 1, ?4, ?4)",
            params![session_id.to_string(), title, state_to_str(SessionState::Idle), now],
        )?;

        Ok(SessionSummary {
            session_id,
            title,
            state: SessionState::Idle,
            next_seq: 1,
        })
    }

    pub fn get_session(&self, session_id: Uuid) -> Result<SessionSummary, StoreError> {
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        conn.query_row(
            "SELECT session_id, title, state, next_seq FROM sessions WHERE session_id = ?1",
            params![session_id.to_string()],
            row_to_summary,
        )
        .optional()?
        .ok_or(StoreError::SessionNotFound(session_id))
    }

    pub fn list_sessions(&self) -> Result<Vec<SessionSummary>, StoreError> {
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT session_id, title, state, next_seq
             FROM sessions
             ORDER BY updated_at_ms DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], row_to_summary)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn set_session_state(
        &self,
        session_id: Uuid,
        state: SessionState,
    ) -> Result<(), StoreError> {
        let now = now_epoch_ms();
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let updated = conn.execute(
            "UPDATE sessions SET state = ?2, updated_at_ms = ?3 WHERE session_id = ?1",
            params![session_id.to_string(), state_to_str(state), now],
        )?;
        if updated == 0 {
            return Err(StoreError::SessionNotFound(session_id));
        }
        Ok(())
    }

    /// Appends a single immutable event to `session_events`, assigning the next monotonic `seq`.
    pub fn append_event(
        &self,
        session_id: Uuid,
        kind: EventKind,
        payload: &serde_json::Value,
    ) -> Result<StoredEvent, StoreError> {
        let now = now_epoch_ms();
        let payload_json = serde_json::to_string(payload)?;
        let mut conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let tx = conn.transaction()?;

        let seq: i64 = tx
            .query_row(
                "SELECT next_seq FROM sessions WHERE session_id = ?1",
                params![session_id.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(StoreError::SessionNotFound(session_id))?;

        tx.execute(
            "INSERT INTO session_events (session_id, seq, event_kind, payload_json, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                session_id.to_string(),
                seq,
                kind.as_str(),
                payload_json,
                now
            ],
        )?;
        tx.execute(
            "UPDATE sessions SET next_seq = ?2, updated_at_ms = ?3 WHERE session_id = ?1",
            params![session_id.to_string(), seq + 1, now],
        )?;
        tx.commit()?;

        Ok(StoredEvent {
            session_id,
            seq: seq as u64,
            kind,
            payload: payload.clone(),
            created_at_ms: now,
        })
    }

    pub fn list_events(
        &self,
        session_id: Uuid,
        after_seq: u64,
        limit: usize,
    ) -> Result<Vec<StoredEvent>, StoreError> {
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            "SELECT session_id, seq, event_kind, payload_json, created_at_ms
             FROM session_events
             WHERE session_id = ?1 AND seq > ?2
             ORDER BY seq ASC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(
            params![session_id.to_string(), after_seq as i64, limit as i64],
            row_to_event,
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_all_events(&self, session_id: Uuid) -> Result<Vec<StoredEvent>, StoreError> {
        self.list_events(session_id, 0, i64::MAX as usize)
    }

    /// Saves a content-addressed binary artifact under `<app_data>/artifacts/<session_id>/`.
    /// Duplicate bytes within the same session reuse the existing file.
    pub fn save_artifact(
        &self,
        session_id: Uuid,
        bytes: &[u8],
        ext: &str,
        mime: &str,
        width: Option<u32>,
        height: Option<u32>,
    ) -> Result<ArtifactRef, StoreError> {
        // Ensure session exists first.
        let _ = self.get_session(session_id)?;

        let digest = Sha256::digest(bytes);
        let sha_hex = encode_hex(&digest);
        let clean_ext = ext.trim_start_matches('.');
        let dir = self.artifact_dir(session_id);
        fs::create_dir_all(&dir)?;

        let file_name = if clean_ext.is_empty() {
            sha_hex.clone()
        } else {
            format!("{sha_hex}.{clean_ext}")
        };
        let path = dir.join(file_name);
        if !path.exists() {
            fs::write(&path, bytes)?;
        }

        let path_str = path.to_string_lossy().into_owned();
        let byte_len = bytes.len() as u64;
        let now = now_epoch_ms();

        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        conn.execute(
            "INSERT OR IGNORE INTO artifacts
                (session_id, sha256, path, mime, width, height, byte_len, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                session_id.to_string(),
                sha_hex,
                path_str,
                mime,
                width.map(i64::from),
                height.map(i64::from),
                byte_len as i64,
                now
            ],
        )?;

        Ok(ArtifactRef {
            path: path_str,
            sha256: sha_hex,
            mime: mime.to_owned(),
            width,
            height,
            byte_len,
        })
    }

    #[cfg(test)]
    fn execute_raw_for_test(&self, sql: &str) -> rusqlite::Result<usize> {
        let conn = self.conn.lock().unwrap();
        conn.execute(sql, [])
    }
}

fn init_schema(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA foreign_keys = ON;
        PRAGMA busy_timeout = 5000;

        CREATE TABLE IF NOT EXISTS sessions (
            session_id    TEXT PRIMARY KEY,
            title         TEXT NOT NULL,
            state         TEXT NOT NULL,
            next_seq      INTEGER NOT NULL DEFAULT 1,
            created_at_ms INTEGER NOT NULL,
            updated_at_ms INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS session_events (
            session_id    TEXT NOT NULL REFERENCES sessions(session_id),
            seq           INTEGER NOT NULL,
            event_kind    TEXT NOT NULL,
            payload_json  TEXT NOT NULL,
            created_at_ms INTEGER NOT NULL,
            PRIMARY KEY (session_id, seq)
        );

        CREATE INDEX IF NOT EXISTS idx_session_events_seq
            ON session_events(session_id, seq);

        CREATE TRIGGER IF NOT EXISTS session_events_no_update
        BEFORE UPDATE ON session_events
        BEGIN
            SELECT RAISE(ABORT, 'session_events is strictly append-only');
        END;

        CREATE TRIGGER IF NOT EXISTS session_events_no_delete
        BEFORE DELETE ON session_events
        BEGIN
            SELECT RAISE(ABORT, 'session_events is strictly append-only');
        END;

        CREATE TABLE IF NOT EXISTS artifacts (
            session_id    TEXT NOT NULL REFERENCES sessions(session_id),
            sha256        TEXT NOT NULL,
            path          TEXT NOT NULL,
            mime          TEXT NOT NULL,
            width         INTEGER,
            height        INTEGER,
            byte_len      INTEGER NOT NULL,
            created_at_ms INTEGER NOT NULL,
            PRIMARY KEY (session_id, sha256)
        );
        ",
    )?;
    Ok(())
}

fn row_to_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionSummary> {
    let id_str: String = row.get(0)?;
    let title: String = row.get(1)?;
    let state_str: String = row.get(2)?;
    let next_seq: i64 = row.get(3)?;

    let session_id = Uuid::parse_str(&id_str).map_err(|_| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(StoreError::InvalidUuid(id_str)),
        )
    })?;
    let state = state_from_str(&state_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;

    Ok(SessionSummary {
        session_id,
        title,
        state,
        next_seq: next_seq as u64,
    })
}

fn row_to_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredEvent> {
    let id_str: String = row.get(0)?;
    let seq: i64 = row.get(1)?;
    let kind_str: String = row.get(2)?;
    let payload_str: String = row.get(3)?;
    let created_at_ms: i64 = row.get(4)?;

    let session_id = Uuid::parse_str(&id_str).map_err(|_| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(StoreError::InvalidUuid(id_str)),
        )
    })?;
    let kind = EventKind::parse(&kind_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let payload: serde_json::Value = serde_json::from_str(&payload_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
    })?;

    Ok(StoredEvent {
        session_id,
        seq: seq as u64,
        kind,
        payload,
        created_at_ms,
    })
}

fn state_to_str(state: SessionState) -> &'static str {
    match state {
        SessionState::Idle => "idle",
        SessionState::Running => "running",
        SessionState::WaitingForHostTool => "waiting_for_host_tool",
        SessionState::WaitingForApproval => "waiting_for_approval",
        SessionState::Cancelled => "cancelled",
        SessionState::Error => "error",
    }
}

fn state_from_str(raw: &str) -> Result<SessionState, StoreError> {
    match raw {
        "idle" => Ok(SessionState::Idle),
        "running" => Ok(SessionState::Running),
        "waiting_for_host_tool" => Ok(SessionState::WaitingForHostTool),
        "waiting_for_approval" => Ok(SessionState::WaitingForApproval),
        "cancelled" => Ok(SessionState::Cancelled),
        "error" => Ok(SessionState::Error),
        other => Err(StoreError::InvalidState(other.to_owned())),
    }
}

fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn append_only_triggers_block_mutation_and_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let store = AgentStore::open(dir.path()).unwrap();
        let session = store.create_session(Some("Immutable")).unwrap();

        let e1 = store
            .append_event(
                session.session_id,
                EventKind::UserMessage,
                &json!({"text": "hi"}),
            )
            .unwrap();
        let e2 = store
            .append_event(
                session.session_id,
                EventKind::AssistantMessage,
                &json!({"text": "hello"}),
            )
            .unwrap();
        assert_eq!(e1.seq, 1);
        assert_eq!(e2.seq, 2);

        let upd = store
            .execute_raw_for_test("UPDATE session_events SET payload_json = '{}' WHERE seq = 1");
        assert!(upd.is_err(), "UPDATE on session_events must fail");

        let del = store.execute_raw_for_test("DELETE FROM session_events WHERE seq = 1");
        assert!(del.is_err(), "DELETE on session_events must fail");

        let events = store.list_all_events(session.session_id).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].payload, json!({"text": "hi"}));
    }

    #[test]
    fn sessions_and_events_persist_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let sid = {
            let store = AgentStore::open(dir.path()).unwrap();
            let s = store.create_session(Some("Persist")).unwrap();
            assert!(store.workspace_dir(s.session_id).is_dir());
            store
                .append_event(
                    s.session_id,
                    EventKind::UserMessage,
                    &json!({"text": "one"}),
                )
                .unwrap();
            store
                .set_session_state(s.session_id, SessionState::Running)
                .unwrap();
            s.session_id
        };

        let reopened = AgentStore::open(dir.path()).unwrap();
        let s = reopened.get_session(sid).unwrap();
        assert_eq!(s.title, "Persist");
        assert_eq!(s.state, SessionState::Running);
        assert_eq!(s.next_seq, 2);
        assert_eq!(reopened.list_events(sid, 0, 10).unwrap().len(), 1);
    }

    #[test]
    fn artifact_storage_deduplicates_by_sha256() {
        let dir = tempfile::tempdir().unwrap();
        let store = AgentStore::open(dir.path()).unwrap();
        let s = store.create_session(Some("Artifacts")).unwrap();

        let a1 = store
            .save_artifact(
                s.session_id,
                b"png-bytes",
                "png",
                "image/png",
                Some(100),
                Some(200),
            )
            .unwrap();
        let a2 = store
            .save_artifact(
                s.session_id,
                b"png-bytes",
                "png",
                "image/png",
                Some(100),
                Some(200),
            )
            .unwrap();
        assert_eq!(a1.sha256, a2.sha256);
        assert_eq!(a1.path, a2.path);
        assert_eq!(fs::read(&a1.path).unwrap(), b"png-bytes");
    }
}
