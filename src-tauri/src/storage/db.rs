use crate::storage::config::app_data_dir;
use chrono::{Duration, Utc};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::fs;
use std::path::PathBuf;

pub fn db_path() -> PathBuf {
    app_data_dir().join("glimpse.db")
}

pub fn init_db() -> Result<Connection, String> {
    let path = db_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create db dir: {e}"))?;
    }
    let conn = Connection::open(&path).map_err(|e| format!("Failed to open sqlite: {e}"))?;
    init_schema(&conn)?;
    Ok(conn)
}

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS sessions (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            scene_tag TEXT NOT NULL,
            source_app TEXT NOT NULL,
            origin TEXT NOT NULL DEFAULT 'user',
            pinned INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS messages (
            id TEXT PRIMARY KEY,
            session_id TEXT NOT NULL,
            role TEXT NOT NULL,
            content TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
            session_id UNINDEXED,
            content
        );

        CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
            INSERT INTO messages_fts(session_id, content) VALUES (new.session_id, new.content);
        END;

        CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
            DELETE FROM messages_fts WHERE session_id = old.session_id AND content = old.content;
        END;

        CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE OF content ON messages BEGIN
            DELETE FROM messages_fts WHERE session_id = old.session_id AND content = old.content;
            INSERT INTO messages_fts(session_id, content) VALUES (new.session_id, new.content);
        END;

        CREATE TABLE IF NOT EXISTS memories (
            id TEXT PRIMARY KEY,
            category TEXT NOT NULL,
            scene TEXT NOT NULL,
            content TEXT NOT NULL,
            source TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS feedback (
            id TEXT PRIMARY KEY,
            scene TEXT NOT NULL,
            source_app TEXT NOT NULL,
            summary TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS usage_daily (
            date TEXT PRIMARY KEY,
            input_tokens INTEGER NOT NULL DEFAULT 0,
            output_tokens INTEGER NOT NULL DEFAULT 0,
            vision_calls INTEGER NOT NULL DEFAULT 0,
            cached_tokens INTEGER NOT NULL DEFAULT 0
        );
        ",
    )
    .map_err(|e| format!("Failed to initialize schema: {e}"))?;

    // Databases created before sessions tracked who started them; their rows count as user.
    let has_origin = conn
        .prepare("SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'origin'")
        .and_then(|mut s| s.exists([]))
        .map_err(|e| format!("Failed to inspect sessions schema: {e}"))?;
    if !has_origin {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN origin TEXT NOT NULL DEFAULT 'user';")
            .map_err(|e| format!("Failed to add sessions.origin: {e}"))?;
    }
    // Databases from before sessions remembered their mode; any session the agent worked in
    // reopens in Agents.
    let has_agent = conn
        .prepare("SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'agent'")
        .and_then(|mut s| s.exists([]))
        .map_err(|e| format!("Failed to inspect sessions schema: {e}"))?;
    if !has_agent {
        conn.execute_batch(
            "ALTER TABLE sessions ADD COLUMN agent INTEGER NOT NULL DEFAULT 0;
             UPDATE sessions SET agent = 1 WHERE id IN (SELECT session_id FROM messages WHERE role IN ('tool', 'context'));",
        )
        .map_err(|e| format!("Failed to add sessions.agent: {e}"))?;
    }
    // Databases from before prompt-cache tracking.
    let has_cached = conn
        .prepare("SELECT 1 FROM pragma_table_info('usage_daily') WHERE name = 'cached_tokens'")
        .and_then(|mut s| s.exists([]))
        .map_err(|e| format!("Failed to inspect usage schema: {e}"))?;
    if !has_cached {
        conn.execute_batch("ALTER TABLE usage_daily ADD COLUMN cached_tokens INTEGER NOT NULL DEFAULT 0;")
            .map_err(|e| format!("Failed to add usage_daily.cached_tokens: {e}"))?;
    }
    crate::engine::reminders::init_schema(conn)?;
    crate::engine::calendar::init_schema(conn)?;
    crate::engine::connectors::init_schema(conn)?;
    crate::engine::routines::init_schema(conn)?;
    crate::storage::life::init_schema(conn)?;
    Ok(())
}

/// Applies the history retention setting (`AppConfig::history_retention_days`); 0 keeps all.
pub fn apply_history_retention(conn: &Connection, retention_days: u32) -> Result<usize, String> {
    if retention_days == 0 {
        return Ok(0);
    }
    cleanup_expired_sessions(conn, i64::from(retention_days))
}

/// Deletes unpinned sessions untouched for more than `retention_days`.
pub fn cleanup_expired_sessions(conn: &Connection, retention_days: i64) -> Result<usize, String> {
    let cutoff = (Utc::now() - Duration::days(retention_days)).timestamp();
    conn.execute(
        "DELETE FROM sessions WHERE pinned = 0 AND updated_at < ?1",
        params![cutoff],
    )
    .map_err(|e| format!("Failed to clean up expired sessions: {e}"))
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageSummary {
    pub date: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub vision_calls: u32,
    /// Prompt tokens served from the provider's cache (counted inside `input_tokens`).
    pub cached_tokens: u64,
}

pub fn get_today_usage(conn: &Connection) -> Result<UsageSummary, String> {
    let today = crate::storage::config::local_day();
    let row = conn.query_row(
        "SELECT input_tokens, output_tokens, vision_calls, cached_tokens FROM usage_daily WHERE date = ?1",
        params![today],
        |r| {
            let input: i64 = r.get(0)?;
            let output: i64 = r.get(1)?;
            let calls: i64 = r.get(2)?;
            let cached: i64 = r.get(3)?;
            Ok((input.max(0) as u64, output.max(0) as u64, calls.max(0) as u32, cached.max(0) as u64))
        },
    );

    match row {
        Ok((input_tokens, output_tokens, vision_calls, cached_tokens)) => Ok(UsageSummary {
            date: today,
            input_tokens,
            output_tokens,
            total_tokens: input_tokens + output_tokens,
            vision_calls,
            cached_tokens,
        }),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(UsageSummary {
            date: today,
            input_tokens: 0,
            output_tokens: 0,
            total_tokens: 0,
            vision_calls: 0,
            cached_tokens: 0,
        }),
        Err(e) => Err(format!("Failed to query usage: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::history::{
        create_session_with_message, list_sessions, ORIGIN_AUTO, ORIGIN_USER,
    };
    use crate::storage::memory::{delete_memory, list_memories, upsert_memory, UpsertMemoryInput};

    #[test]
    fn three_day_cleanup_preserves_pinned_and_deletes_expired() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();

        let old_ts = (Utc::now() - Duration::days(4)).timestamp();
        let fresh_ts = Utc::now().timestamp();

        conn.execute(
            "INSERT INTO sessions(id, title, scene_tag, source_app, pinned, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?5)",
            params!["old-unpinned", "Expired", "开发", "Code.exe", old_ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sessions(id, title, scene_tag, source_app, pinned, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5)",
            params!["old-pinned", "Kept", "开发", "Code.exe", old_ts],
        )
        .unwrap();
        create_session_with_message(
            &conn,
            "Recent Rust Error",
            "开发",
            "Code.exe",
            ORIGIN_AUTO,
            "assistant",
            "Check borrow checker lifetime",
            fresh_ts,
        )
        .unwrap();

        let deleted = cleanup_expired_sessions(&conn, 3).unwrap();
        assert_eq!(deleted, 1);

        let all = list_sessions(&conn, None, None, None).unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|s| s.id == "old-pinned"));
        assert!(all.iter().any(|s| s.title == "Recent Rust Error"));

        let fts_hits = list_sessions(&conn, None, Some("borrow"), None).unwrap();
        assert_eq!(fts_hits.len(), 1);
        assert_eq!(fts_hits[0].title, "Recent Rust Error");

        let auto = list_sessions(&conn, None, None, Some(ORIGIN_AUTO)).unwrap();
        assert_eq!(auto.len(), 1);
        let user = list_sessions(&conn, None, None, Some(ORIGIN_USER)).unwrap();
        assert_eq!(user.len(), 1);
        assert_eq!(user[0].id, "old-pinned");
    }

    #[test]
    fn migrates_legacy_sessions_table_with_user_origin() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT NOT NULL, scene_tag TEXT NOT NULL,
                source_app TEXT NOT NULL, pinned INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
             INSERT INTO sessions VALUES ('legacy', 'Old', '开发', 'Code.exe', 0, 1, 1);",
        )
        .unwrap();
        init_schema(&conn).unwrap();
        init_schema(&conn).unwrap();
        let rows = list_sessions(&conn, None, None, Some(ORIGIN_USER)).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].origin, "user");
    }

    #[test]
    fn memory_crud_roundtrip() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();

        let created = upsert_memory(
            &conn,
            UpsertMemoryInput {
                id: None,
                category: "习惯".to_string(),
                scene: "编程".to_string(),
                content: "偏好 Rust + Tauri 2 方案".to_string(),
            },
        )
        .unwrap();

        let list = list_memories(&conn, Some("习惯")).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].content, "偏好 Rust + Tauri 2 方案");

        let updated = upsert_memory(
            &conn,
            UpsertMemoryInput {
                id: Some(created.id.clone()),
                category: "习惯".to_string(),
                scene: "编程".to_string(),
                content: "偏好 Rust + Tauri 2 + SQLite".to_string(),
            },
        )
        .unwrap();
        assert_eq!(updated.content, "偏好 Rust + Tauri 2 + SQLite");

        delete_memory(&conn, &created.id).unwrap();
        assert!(list_memories(&conn, None).unwrap().is_empty());
    }
}
