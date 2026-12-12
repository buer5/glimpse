//! The activity pulse and the scan decisions, kept on this computer only. The pulse is which app
//! was in front and for how long, read from the foreground window, never from a screenshot. The
//! decisions are what each background scan concluded, so the user can see why Glimpse spoke up
//! or kept quiet.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

/// Two samples of the same app this close together are one stretch of use.
pub const JOIN_GAP_SECS: i64 = 60;
const PULSE_DAYS: i64 = 31;
const DECISIONS_KEPT: i64 = 500;
const TITLE_CHARS: usize = 80;
const NOTE_CHARS: usize = 120;

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS activity_segments (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            app TEXT NOT NULL,
            start INTEGER NOT NULL,
            end INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_activity_end ON activity_segments(end);
        CREATE TABLE IF NOT EXISTS scan_decisions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts INTEGER NOT NULL,
            app TEXT NOT NULL,
            title TEXT NOT NULL,
            decision TEXT NOT NULL,
            note TEXT
        );",
    )
    .map_err(|e| format!("Failed to create activity tables: {e}"))
}

/// Notes that `app` is in front at `now`: the last stretch goes on when it is the same app and
/// was seen moments ago, otherwise a new one starts.
pub fn note_activity(conn: &Connection, app: &str, now: i64) -> Result<(), String> {
    let last: Option<(i64, String, i64)> = conn
        .query_row("SELECT id, app, end FROM activity_segments ORDER BY id DESC LIMIT 1", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()
        .map_err(|e| format!("读取活动记录失败：{e}"))?;
    match last {
        Some((id, last_app, end)) if last_app == app && now - end <= JOIN_GAP_SECS => {
            conn.execute("UPDATE activity_segments SET end = ?2 WHERE id = ?1", params![id, now])
        }
        _ => {
            conn.execute("DELETE FROM activity_segments WHERE end < ?1", [now - PULSE_DAYS * 86_400])
                .map_err(|e| format!("清理活动记录失败：{e}"))?;
            conn.execute("INSERT INTO activity_segments(app, start, end) VALUES (?1, ?2, ?2)", params![app, now])
        }
    }
    .map(|_| ())
    .map_err(|e| format!("保存活动记录失败：{e}"))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PulseApp {
    pub app: String,
    pub secs: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pulse {
    /// Time some app was in use, overall.
    pub active_secs: i64,
    /// Apps by time in front, longest first.
    pub apps: Vec<PulseApp>,
    /// The first and last moment of use in the span.
    pub first: Option<i64>,
    pub last: Option<i64>,
}

/// The pulse between `from` and `to` (Unix seconds).
pub fn pulse(conn: &Connection, from: i64, to: i64) -> Result<Pulse, String> {
    let mut stmt = conn
        .prepare(
            "SELECT app, SUM(MIN(end, ?2) - MAX(start, ?1)) AS secs FROM activity_segments
             WHERE end > ?1 AND start < ?2 GROUP BY app ORDER BY secs DESC, app",
        )
        .map_err(|e| e.to_string())?;
    let apps: Vec<PulseApp> = stmt
        .query_map(params![from, to], |r| Ok(PulseApp { app: r.get(0)?, secs: r.get(1)? }))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| format!("读取活动记录失败：{e}"))?;
    let (first, last): (Option<i64>, Option<i64>) = conn
        .query_row(
            "SELECT MAX(MIN(start), ?1), MIN(MAX(end), ?2) FROM activity_segments WHERE end > ?1 AND start < ?2",
            params![from, to],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| format!("读取活动记录失败：{e}"))?;
    let apps: Vec<PulseApp> = apps.into_iter().filter(|a| a.secs > 0).collect();
    Ok(Pulse { active_secs: apps.iter().map(|a| a.secs).sum(), apps, first, last })
}

/// What a background scan concluded.
pub mod decision {
    pub const TIP: &str = "tip";
    pub const CHAT: &str = "chat";
    pub const SILENT: &str = "silent";
    /// It had something, but it only restated the screen or repeated a recent tip.
    pub const HELD: &str = "held";
    pub const PRIVACY: &str = "privacy";
    pub const ERROR: &str = "error";
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScanDecision {
    pub ts: i64,
    pub app: String,
    pub title: String,
    pub decision: String,
    pub note: Option<String>,
}

pub fn log_decision(conn: &Connection, ts: i64, app: &str, title: &str, decision: &str, note: Option<&str>) -> Result<(), String> {
    let title: String = title.chars().take(TITLE_CHARS).collect();
    let note = note.map(|n| n.lines().next().unwrap_or_default().chars().take(NOTE_CHARS).collect::<String>());
    conn.execute(
        "INSERT INTO scan_decisions(ts, app, title, decision, note) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![ts, app, title, decision, note],
    )
    .map_err(|e| format!("保存扫屏记录失败：{e}"))?;
    conn.execute("DELETE FROM scan_decisions WHERE id <= (SELECT MAX(id) FROM scan_decisions) - ?1", [DECISIONS_KEPT])
        .map(|_| ())
        .map_err(|e| format!("清理扫屏记录失败：{e}"))
}

/// The latest decisions, newest first.
pub fn recent_decisions(conn: &Connection, limit: u32) -> Result<Vec<ScanDecision>, String> {
    let mut stmt = conn
        .prepare("SELECT ts, app, title, decision, note FROM scan_decisions ORDER BY id DESC LIMIT ?1")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([limit], |r| {
            Ok(ScanDecision { ts: r.get(0)?, app: r.get(1)?, title: r.get(2)?, decision: r.get(3)?, note: r.get(4)? })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取扫屏记录失败：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn
    }

    #[test]
    fn samples_join_into_stretches_and_sum_by_app() {
        let conn = db();
        for t in (1000..=1300).step_by(15) {
            note_activity(&conn, "Code.exe", t).unwrap();
        }
        note_activity(&conn, "chrome.exe", 1315).unwrap();
        note_activity(&conn, "chrome.exe", 1375).unwrap();
        // Away for a while: Code starts a new stretch.
        note_activity(&conn, "Code.exe", 2000).unwrap();
        note_activity(&conn, "Code.exe", 2050).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM activity_segments", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 3);

        let p = pulse(&conn, 0, 5000).unwrap();
        assert_eq!(p.apps, [PulseApp { app: "Code.exe".into(), secs: 350 }, PulseApp { app: "chrome.exe".into(), secs: 60 }]);
        assert_eq!((p.active_secs, p.first, p.last), (410, Some(1000), Some(2050)));
        // A span cuts the stretches at its edges.
        let p = pulse(&conn, 1200, 1345).unwrap();
        assert_eq!(p.active_secs, 130);
        assert_eq!((p.first, p.last), (Some(1200), Some(1345)));
        assert_eq!(pulse(&conn, 3000, 4000).unwrap(), Pulse { active_secs: 0, apps: vec![], first: None, last: None });

        // A month later the old stretches go.
        note_activity(&conn, "Code.exe", 2050 + PULSE_DAYS * 86_400 + 1).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM activity_segments", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn decisions_keep_the_latest() {
        let conn = db();
        log_decision(&conn, 1, "Code.exe", "main.rs", decision::TIP, Some("编译报错：缺少分号\n第二行")).unwrap();
        log_decision(&conn, 2, "chrome.exe", "新闻", decision::SILENT, None).unwrap();
        let recent = recent_decisions(&conn, 10).unwrap();
        assert_eq!(recent.iter().map(|d| d.ts).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(recent[1].note.as_deref(), Some("编译报错：缺少分号"));
        for i in 0..DECISIONS_KEPT {
            log_decision(&conn, 10 + i, "a", "t", decision::SILENT, None).unwrap();
        }
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM scan_decisions", [], |r| r.get(0)).unwrap();
        assert_eq!(n, DECISIONS_KEPT);
    }
}
