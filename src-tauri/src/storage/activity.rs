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
const SUMMARIES_KEPT: i64 = 50;
const SUMMARIES_TTL_SECS: i64 = 24 * 3600;
const SUMMARY_CHARS: usize = 160;
const TITLE_CHARS: usize = 80;
const NOTE_CHARS: usize = 120;

pub fn init_summaries_sql(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS screen_scan_summaries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts INTEGER NOT NULL,
            app_name TEXT NOT NULL,
            window_title TEXT NOT NULL,
            scene TEXT NOT NULL DEFAULT '',
            summary TEXT NOT NULL,
            did_speak INTEGER NOT NULL DEFAULT 0,
            dhash INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_screen_scan_summaries_ts ON screen_scan_summaries(ts);",
    )
}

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
    .map_err(|e| format!("Failed to create activity tables: {e}"))?;
    init_summaries_sql(conn).map_err(|e| format!("Failed to create screen scan summary table: {e}"))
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

/// How long the user has been at the computer without a real break, up to `now`.
pub fn stretch_secs(conn: &Connection, now: i64) -> Result<i64, String> {
    const BREAK_SECS: i64 = 5 * 60;
    let mut stmt = conn
        .prepare("SELECT start, end FROM activity_segments ORDER BY id DESC LIMIT 2000")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).map_err(|e| e.to_string())?;
    let mut began = now;
    for row in rows {
        let (start, end) = row.map_err(|e| e.to_string())?;
        if began - end >= BREAK_SECS {
            break;
        }
        began = began.min(start);
    }
    Ok(now - began)
}

/// What a background scan concluded.
pub mod decision {
    pub const TIP: &str = "tip";
    /// Put aside for when the user has a moment.
    pub const ASIDE: &str = "aside";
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

/// Concise background screen scan summary stored in the local 50-row / 24h ring buffer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScreenScanSummary {
    pub id: i64,
    pub timestamp: i64,
    pub app_name: String,
    pub window_title: String,
    pub scene: String,
    pub summary: String,
    pub did_speak: bool,
}

/// Records one privacy-cleared scan summary into the SQLite ring buffer (max 50 rows / 24 hours).
/// Skips duplicate frames with identical non-zero `dhash` within 5 minutes so silent repeats stay quiet.
pub fn record_scan_summary(
    conn: &Connection,
    ts: i64,
    app_name: &str,
    window_title: &str,
    scene: &str,
    summary: &str,
    did_speak: bool,
    dhash: u64,
) -> Result<bool, String> {
    let title: String = window_title.trim().chars().take(TITLE_CHARS).collect();
    let cleaned: String = summary
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let summary: String = cleaned.chars().take(SUMMARY_CHARS).collect();
    if summary.is_empty() && title.is_empty() {
        return Ok(false);
    }
    let summary = if summary.is_empty() { format!("停留在 {app_name} · {title}") } else { summary };
    let dhash_i = dhash as i64;
    if dhash != 0 && !did_speak {
        let prev: Option<(i64, i64)> = conn
            .query_row("SELECT ts, dhash FROM screen_scan_summaries ORDER BY id DESC LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
            .map_err(|e| format!("读取扫屏摘要失败：{e}"))?;
        if let Some((prev_ts, prev_hash)) = prev {
            if prev_hash == dhash_i && (ts - prev_ts).abs() < 300 {
                return Ok(false);
            }
        }
    }
    conn.execute(
        "INSERT INTO screen_scan_summaries(ts, app_name, window_title, scene, summary, did_speak, dhash)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![ts, app_name.trim(), title, scene.trim(), summary, if did_speak { 1i64 } else { 0i64 }, dhash_i],
    )
    .map_err(|e| format!("保存扫屏摘要失败：{e}"))?;
    conn.execute("DELETE FROM screen_scan_summaries WHERE ts < ?1", [ts - SUMMARIES_TTL_SECS])
        .map_err(|e| format!("清理过期扫屏摘要失败：{e}"))?;
    conn.execute(
        "DELETE FROM screen_scan_summaries WHERE id <= (SELECT MAX(id) FROM screen_scan_summaries) - ?1",
        [SUMMARIES_KEPT],
    )
    .map_err(|e| format!("裁剪扫屏摘要数量失败：{e}"))?;
    Ok(true)
}

/// Lists recent screen scan summaries, newest first.
pub fn list_recent_summaries(
    conn: &Connection,
    limit: u32,
    since_ts: Option<i64>,
    app_filter: Option<&str>,
) -> Result<Vec<ScreenScanSummary>, String> {
    let limit = limit.clamp(1, SUMMARIES_KEPT as u32);
    let app_like = app_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_lowercase()));
    let mut stmt = conn
        .prepare(
            "SELECT id, ts, app_name, window_title, scene, summary, did_speak
             FROM screen_scan_summaries
             WHERE (?1 IS NULL OR ts >= ?1)
               AND (?2 IS NULL OR LOWER(app_name) LIKE ?2 OR LOWER(window_title) LIKE ?2)
             ORDER BY ts DESC, id DESC
             LIMIT ?3",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![since_ts, app_like, limit], |r| {
            Ok(ScreenScanSummary {
                id: r.get(0)?,
                timestamp: r.get(1)?,
                app_name: r.get(2)?,
                window_title: r.get(3)?,
                scene: r.get(4)?,
                summary: r.get(5)?,
                did_speak: r.get::<_, i64>(6)? != 0,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取扫屏摘要失败：{e}"))
}

/// Formats summaries cleanly for Layer-4 session context injection or read-only tool return.
pub fn format_scan_summaries(items: &[ScreenScanSummary]) -> String {
    use chrono::{Local, TimeZone};
    if items.is_empty() {
        return "最近没有后台扫屏摘要记录。".to_string();
    }
    let lines: Vec<String> = items
        .iter()
        .map(|s| {
            let time = Local
                .timestamp_opt(s.timestamp, 0)
                .single()
                .map_or_else(|| s.timestamp.to_string(), |t| t.format("%H:%M").to_string());
            let flag = if s.did_speak { "已提醒" } else { "静默" };
            let scene = if s.scene.is_empty() { String::new() } else { format!(" · {}", s.scene) };
            format!("- [{time} · {flag}{scene}] {}（{}）：{}", s.app_name, s.window_title, s.summary)
        })
        .collect();
    lines.join("\n")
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
    fn a_stretch_at_the_computer_ends_with_a_real_break() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        assert_eq!(stretch_secs(&conn, 5_000).unwrap(), 0);
        for (app, at) in [("a", 1_000), ("a", 1_050), ("b", 2_000), ("b", 2_050), ("c", 2_300)] {
            note_activity(&conn, app, at).unwrap();
        }
        // Fifteen minutes away before `b`, four before `c`.
        assert_eq!(stretch_secs(&conn, 2_310).unwrap(), 310);
        assert_eq!(stretch_secs(&conn, 2_600).unwrap(), 0);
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

    #[test]
    fn summaries_dedup_dhash_filter_and_ring_buffer() {
        let conn = db();
        let now = 1_760_000_000i64;
        assert!(record_scan_summary(&conn, now, "Code.exe", "ledger.rs", "开发", "正在重构 Token 统计", false, 0xABCD).unwrap());
        // Same dhash within 5 min while silent is skipped.
        assert!(!record_scan_summary(&conn, now + 60, "Code.exe", "ledger.rs", "开发", "无变化", false, 0xABCD).unwrap());
        // Spoken event always records.
        assert!(record_scan_summary(&conn, now + 65, "Code.exe", "ledger.rs", "开发", "提示：缺少分号", true, 0xABCD).unwrap());
        // Expired row (>24h old) gets evicted on insert.
        conn.execute(
            "INSERT INTO screen_scan_summaries(ts, app_name, window_title, scene, summary, did_speak, dhash)
             VALUES (?1, 'OldApp', 'old', '', 'expired', 0, 1)",
            [now - SUMMARIES_TTL_SECS - 10],
        )
        .unwrap();
        assert!(record_scan_summary(&conn, now + 120, "msedge.exe", "GitHub PR", "阅读", "查看 PR 改动", false, 0x1234).unwrap());

        let all = list_recent_summaries(&conn, 10, None, None).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].app_name, "msedge.exe");
        assert!(format_scan_summaries(&all).contains("已提醒"));

        let code_only = list_recent_summaries(&conn, 10, Some(now + 60), Some("code")).unwrap();
        assert_eq!(code_only.len(), 1);
        assert!(code_only[0].did_speak);

        for i in 0..(SUMMARIES_KEPT + 10) {
            record_scan_summary(&conn, now + 200 + i, "App", "Win", "", &format!("item {i}"), false, (i + 10) as u64).unwrap();
        }
        let kept: i64 = conn.query_row("SELECT COUNT(*) FROM screen_scan_summaries", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, SUMMARIES_KEPT);
    }
}
