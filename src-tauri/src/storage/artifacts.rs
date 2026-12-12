//! Make: finished pieces of work a routine turned out (a weekly report draft, a summary of new
//! documents, a comparison), kept apart from the conversations so they can be read, touched up
//! and exported.

use rusqlite::{params, Connection};
use serde::Serialize;
use uuid::Uuid;

/// The newest pieces kept; older ones go when a new one arrives.
const KEPT: usize = 200;
const TITLE_CHARS: usize = 60;

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS artifacts (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            body TEXT NOT NULL,
            routine_id TEXT,
            session_id TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );",
    )
    .map_err(|e| format!("Failed to create artifacts table: {e}"))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Artifact {
    pub id: String,
    pub title: String,
    /// Markdown.
    pub body: String,
    /// The routine that made it.
    pub routine_id: Option<String>,
    /// The conversation of the run that made it.
    pub session_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

fn short_title(title: &str) -> Result<String, String> {
    let title: String = title.trim().chars().take(TITLE_CHARS).collect();
    if title.is_empty() {
        return Err("成品要有标题".into());
    }
    Ok(title)
}

pub fn add(conn: &Connection, title: &str, body: &str, routine_id: Option<&str>, session_id: Option<&str>, now: i64) -> Result<String, String> {
    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO artifacts(id, title, body, routine_id, session_id, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![id, short_title(title)?, body, routine_id, session_id, now],
    )
    .map_err(|e| format!("保存成品失败：{e}"))?;
    conn.execute(
        "DELETE FROM artifacts WHERE id NOT IN (SELECT id FROM artifacts ORDER BY created_at DESC, rowid DESC LIMIT ?1)",
        [KEPT as i64],
    )
    .map_err(|e| format!("清理旧成品失败：{e}"))?;
    Ok(id)
}

/// The pieces, last touched first.
pub fn list(conn: &Connection) -> Result<Vec<Artifact>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, body, routine_id, session_id, created_at, updated_at FROM artifacts
             ORDER BY updated_at DESC, rowid DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Artifact {
                id: r.get(0)?,
                title: r.get(1)?,
                body: r.get(2)?,
                routine_id: r.get(3)?,
                session_id: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取成品失败：{e}"))
}

pub fn update(conn: &Connection, id: &str, title: &str, body: &str, now: i64) -> Result<(), String> {
    let changed = conn
        .execute("UPDATE artifacts SET title = ?2, body = ?3, updated_at = ?4 WHERE id = ?1", params![id, short_title(title)?, body, now])
        .map_err(|e| format!("保存成品失败：{e}"))?;
    if changed == 0 {
        return Err("这份成品已经不在了".into());
    }
    Ok(())
}

pub fn delete(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM artifacts WHERE id = ?1", [id]).map(|_| ()).map_err(|e| format!("删除成品失败：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_are_kept_edited_and_the_oldest_go() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        let first = add(&conn, "  周报初稿  ", "# 本周", Some("rt"), Some("s"), 100).unwrap();
        let second = add(&conn, "新合同要点", "- 押金", None, None, 200).unwrap();
        assert_eq!(list(&conn).unwrap().iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), [second.as_str(), first.as_str()]);
        assert_eq!(list(&conn).unwrap()[1].title, "周报初稿");

        update(&conn, &first, "周报", "# 本周\n改过", 300).unwrap();
        let top = &list(&conn).unwrap()[0];
        assert_eq!((top.id.as_str(), top.body.as_str(), top.created_at), (first.as_str(), "# 本周\n改过", 100));
        assert!(update(&conn, &first, " ", "x", 400).is_err());
        assert!(update(&conn, "gone", "t", "x", 400).is_err());

        for i in 0..KEPT {
            add(&conn, "t", "b", None, None, 1000 + i as i64).unwrap();
        }
        let ids: Vec<String> = list(&conn).unwrap().into_iter().map(|a| a.id).collect();
        assert_eq!(ids.len(), KEPT);
        assert!(!ids.contains(&first) && !ids.contains(&second));
        delete(&conn, &ids[0]).unwrap();
        assert_eq!(list(&conn).unwrap().len(), KEPT - 1);
    }
}
