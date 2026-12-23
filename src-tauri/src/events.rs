//! Events that keep every window in step. Each carries a sequence number, so a window can drop
//! one older than what it already applied, and the window it came from, so the window that made
//! a change can skip its own echo.

use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Emitter};

pub const LIFE_UPDATED: &str = "glimpse://life-updated";
pub const SESSION_UPDATED: &str = "glimpse://session-updated";
pub const SESSION_DELETED: &str = "glimpse://session-deleted";

static SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize)]
pub struct EventEnvelope<T> {
    /// Increases with every event sent, across all kinds.
    pub seq: u64,
    /// Unix milliseconds.
    pub ts: i64,
    /// The window whose action caused it; `None` for the app itself.
    pub source_window: Option<String>,
    pub payload: T,
}

pub fn envelope<T>(source_window: Option<&str>, payload: T) -> EventEnvelope<T> {
    EventEnvelope {
        seq: SEQ.fetch_add(1, Ordering::Relaxed) + 1,
        ts: chrono::Utc::now().timestamp_millis(),
        source_window: source_window.map(str::to_string),
        payload,
    }
}

/// To-dos, reminders, calendar, routines or other personal data changed.
pub fn life_updated(app: &AppHandle) -> tauri::Result<()> {
    app.emit(LIFE_UPDATED, envelope(None, ()))
}

/// Calendar events or external sync caches changed.
pub fn calendar_updated(app: &AppHandle) -> tauri::Result<()> {
    app.emit("glimpse://calendar-updated", envelope(None, ()))
}

/// A conversation's messages or details changed.
pub fn session_updated(app: &AppHandle, session_id: impl Serialize + Clone) -> tauri::Result<()> {
    app.emit(SESSION_UPDATED, envelope(None, session_id))
}

/// Conversations were deleted: a window that has one of them open lets go of it, and lists refresh.
pub fn sessions_deleted(app: &AppHandle, ids: &[String]) -> tauri::Result<()> {
    let Some(last) = ids.last() else { return Ok(()) };
    app.emit(SESSION_DELETED, envelope(None, ids))?;
    session_updated(app, last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelopes_are_numbered_in_order() {
        let a = envelope(Some("panel"), "s1");
        let b = envelope(None, ());
        assert!(b.seq > a.seq);
        let json = serde_json::to_value(&a).unwrap();
        assert_eq!((json["source_window"].as_str(), json["payload"].as_str()), (Some("panel"), Some("s1")));
    }
}
