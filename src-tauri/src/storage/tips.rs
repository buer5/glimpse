//! What Glimpse said on its own after a look at the screen, and what came of it: opened, passed over, or waved away.
//! How soon it speaks again (`engine::tact`) and what it leaves unsaid both rest on this. Kept on this computer only.

use rusqlite::{params, Connection};

pub const TIP: &str = "tip";
pub const CHAT: &str = "chat";

pub mod answer {
    pub const OPENED: &str = "opened";
    /// It was at the orb while the user was there, and went unopened.
    pub const PASSED: &str = "passed";
    /// The user asked for less of the like.
    pub const LESS: &str = "less";
}

const KEPT_SECS: i64 = 30 * 86_400;
/// Tips put aside longer ago than this are no longer brought up.
const STALE_SECS: i64 = 12 * 3600;

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS scan_tips (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            at INTEGER NOT NULL,
            session_id TEXT NOT NULL,
            kind TEXT NOT NULL,
            scene TEXT NOT NULL,
            app TEXT NOT NULL,
            hook TEXT NOT NULL,
            shown_at INTEGER,
            answer TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_scan_tips_session ON scan_tips(session_id);",
    )
    .map_err(|e| format!("Failed to create scan_tips table: {e}"))
}

pub struct NewTip<'a> {
    pub session_id: &'a str,
    pub kind: &'a str,
    pub scene: &'a str,
    pub app: &'a str,
    pub hook: &'a str,
    /// It showed at the orb; otherwise it was put aside.
    pub aloud: bool,
}

pub fn add(conn: &Connection, now: i64, tip: NewTip) -> Result<(), String> {
    conn.execute("DELETE FROM scan_tips WHERE at < ?1", [now - KEPT_SECS]).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO scan_tips(at, session_id, kind, scene, app, hook, shown_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![now, tip.session_id, tip.kind, tip.scene, tip.app, tip.hook, tip.aloud.then_some(now)],
    )
    .map(|_| ())
    .map_err(|e| format!("保存提醒记录失败：{e}"))
}

/// The user opened the conversation, now or after passing over it before.
pub fn opened(conn: &Connection, session_id: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE scan_tips SET answer = ?2 WHERE session_id = ?1 AND answer IS NOT ?3",
        params![session_id, answer::OPENED, answer::LESS],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

pub fn passed(conn: &Connection, session_id: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE scan_tips SET answer = ?2 WHERE session_id = ?1 AND answer IS NULL",
        params![session_id, answer::PASSED],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// The user wants less of the like. Returns what it was about: `(scene, app, hook)`.
pub fn less(conn: &Connection, session_id: &str) -> Result<Vec<(String, String, String)>, String> {
    conn.execute("UPDATE scan_tips SET answer = ?2 WHERE session_id = ?1", params![session_id, answer::LESS])
        .map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare("SELECT scene, app, hook FROM scan_tips WHERE session_id = ?1").map_err(|e| e.to_string())?;
    let rows = stmt.query_map([session_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub at: i64,
    pub kind: String,
    pub hook: String,
    pub answer: Option<String>,
}

/// Everything said or put aside since `since`, newest first.
pub fn said_since(conn: &Connection, since: i64) -> Result<Vec<Said>, String> {
    let mut stmt = conn
        .prepare("SELECT at, kind, hook, answer FROM scan_tips WHERE at >= ?1 ORDER BY id DESC")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([since], |r| Ok(Said { at: r.get(0)?, kind: r.get(1)?, hook: r.get(2)?, answer: r.get(3)? }))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// When one of `kind` last showed at the orb.
pub fn last_shown(conn: &Connection, kind: &str) -> Result<Option<i64>, String> {
    conn.query_row("SELECT MAX(shown_at) FROM scan_tips WHERE kind = ?1", [kind], |r| r.get(0)).map_err(|e| e.to_string())
}

/// How many of `kind` in a row went unopened, up to now. One waved away counts for two.
pub fn passed_in_a_row(conn: &Connection, kind: &str) -> Result<u32, String> {
    let mut stmt = conn
        .prepare(
            "SELECT answer FROM scan_tips WHERE kind = ?1 AND shown_at IS NOT NULL AND answer IS NOT NULL
             GROUP BY session_id ORDER BY MAX(id) DESC LIMIT 20",
        )
        .map_err(|e| e.to_string())?;
    let answers = stmt.query_map([kind], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
    let mut count = 0;
    for a in answers {
        match a.map_err(|e| e.to_string())?.as_str() {
            answer::OPENED => break,
            answer::LESS => count += 2,
            _ => count += 1,
        }
    }
    Ok(count)
}

/// The conversation the tips put aside gather in, and their hooks, oldest first.
pub fn put_aside(conn: &Connection, now: i64) -> Result<Option<(String, Vec<String>)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT session_id, hook FROM scan_tips
             WHERE at > ?1 AND shown_at IS NULL AND answer IS NULL AND session_id IN (SELECT id FROM sessions) ORDER BY id",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([now - STALE_SECS], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let Some(session) = rows.last().map(|(s, _)| s.clone()) else { return Ok(None) };
    let hooks = rows.into_iter().filter(|(s, _)| *s == session).map(|(_, h)| h).collect();
    Ok(Some((session, hooks)))
}

/// The tips put aside in `session_id` were brought up at the orb.
pub fn brought_up(conn: &Connection, session_id: &str, now: i64) -> Result<(), String> {
    conn.execute("UPDATE scan_tips SET shown_at = ?2 WHERE session_id = ?1 AND shown_at IS NULL", params![session_id, now])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE sessions (id TEXT PRIMARY KEY); INSERT INTO sessions VALUES ('a'), ('b'), ('c'), ('d');").unwrap();
        init_schema(&conn).unwrap();
        conn
    }

    fn tip(conn: &Connection, at: i64, session_id: &str, hook: &str, aloud: bool) {
        add(conn, at, NewTip { session_id, kind: TIP, scene: "开发", app: "Code.exe", hook, aloud }).unwrap();
    }

    #[test]
    fn unopened_tips_count_until_one_is_opened() {
        let conn = db();
        for (i, s) in ["a", "b", "c"].iter().enumerate() {
            tip(&conn, 100 + i as i64, s, "提示", true);
        }
        // Nobody knows yet what came of them.
        assert_eq!(passed_in_a_row(&conn, TIP).unwrap(), 0);
        passed(&conn, "a").unwrap();
        passed(&conn, "b").unwrap();
        less(&conn, "c").unwrap();
        assert_eq!(passed_in_a_row(&conn, TIP).unwrap(), 4);
        // Opened later from the panel after all.
        opened(&conn, "b").unwrap();
        assert_eq!(passed_in_a_row(&conn, TIP).unwrap(), 2);
        // Waved away stays waved away.
        opened(&conn, "c").unwrap();
        assert_eq!(passed_in_a_row(&conn, TIP).unwrap(), 2);
        assert_eq!((last_shown(&conn, TIP).unwrap(), last_shown(&conn, CHAT).unwrap()), (Some(102), None));
    }

    #[test]
    fn tips_put_aside_gather_until_they_are_brought_up() {
        let conn = db();
        assert_eq!(put_aside(&conn, 1_000).unwrap(), None);
        tip(&conn, 1_000, "a", "第一条", false);
        tip(&conn, 1_100, "a", "第二条", false);
        tip(&conn, 1_200, "b", "弹出来的", true);
        assert_eq!(put_aside(&conn, 1_300).unwrap(), Some(("a".into(), vec!["第一条".into(), "第二条".into()])));
        assert_eq!(put_aside(&conn, 1_300 + STALE_SECS).unwrap(), None);
        assert_eq!(last_shown(&conn, TIP).unwrap(), Some(1_200));
        brought_up(&conn, "a", 1_400).unwrap();
        assert_eq!((put_aside(&conn, 1_500).unwrap(), last_shown(&conn, TIP).unwrap()), (None, Some(1_400)));
        // Several in one conversation went unopened once, not twice.
        passed(&conn, "a").unwrap();
        assert_eq!(passed_in_a_row(&conn, TIP).unwrap(), 1);
        // Read in the panel, or its conversation deleted: nothing left to bring up.
        tip(&conn, 2_000, "c", "第三条", false);
        opened(&conn, "c").unwrap();
        tip(&conn, 2_100, "gone", "第四条", false);
        assert_eq!(put_aside(&conn, 2_200).unwrap(), None);
        assert_eq!(said_since(&conn, 1_100).unwrap().len(), 4);
    }
}
