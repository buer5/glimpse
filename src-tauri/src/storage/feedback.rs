use chrono::{Duration, Utc};
use rusqlite::{params, Connection};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
pub struct FeedbackItem {
    pub id: String,
    pub scene: String,
    pub source_app: String,
    pub summary: String,
    pub created_at: i64,
}

pub fn record_feedback(
    conn: &Connection,
    scene: &str,
    source_app: &str,
    summary: &str,
) -> Result<FeedbackItem, String> {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().timestamp();
    let clean_summary: String = summary.trim().chars().take(120).collect();

    conn.execute(
        "INSERT INTO feedback(id, scene, source_app, summary, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, scene, source_app, clean_summary, now],
    )
    .map_err(|e| format!("Failed to record feedback: {e}"))?;

    Ok(FeedbackItem {
        id,
        scene: scene.to_string(),
        source_app: source_app.to_string(),
        summary: clean_summary,
        created_at: now,
    })
}

pub fn list_recent_feedback(conn: &Connection, limit: usize) -> Result<Vec<FeedbackItem>, String> {
    let cutoff = (Utc::now() - Duration::days(7)).timestamp();
    let mut stmt = conn
        .prepare(
            "SELECT id, scene, source_app, summary, created_at
             FROM feedback WHERE created_at >= ?1 ORDER BY created_at DESC LIMIT ?2",
        )
        .map_err(|e| format!("Failed to prepare feedback query: {e}"))?;

    let rows = stmt
        .query_map(params![cutoff, limit as i64], |r| {
            Ok(FeedbackItem {
                id: r.get(0)?,
                scene: r.get(1)?,
                source_app: r.get(2)?,
                summary: r.get(3)?,
                created_at: r.get(4)?,
            })
        })
        .map_err(|e| format!("Failed to query feedback: {e}"))?;

    let mut items = Vec::new();
    for row in rows {
        items.push(row.map_err(|e| format!("Failed to read feedback row: {e}"))?);
    }
    Ok(items)
}

/// Returns extra cooldown seconds (+15s per recent 24h downvote for this app, capped at +120s).
pub fn app_cooldown_penalty_secs(conn: &Connection, source_app: &str) -> i64 {
    let cutoff = (Utc::now() - Duration::hours(24)).timestamp();
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM feedback WHERE source_app = ?1 AND created_at >= ?2",
            params![source_app, cutoff],
            |r| r.get(0),
        )
        .unwrap_or(0);
    (count.max(0) * 15).min(120)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::db::init_schema;

    #[test]
    fn feedback_records_and_caps_cooldown_penalty() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();

        for i in 0..10 {
            record_feedback(&conn, "开发", "Code.exe", &format!("low value tip {i}")).unwrap();
        }
        let recent = list_recent_feedback(&conn, 5).unwrap();
        assert_eq!(recent.len(), 5);
        assert_eq!(app_cooldown_penalty_secs(&conn, "Code.exe"), 120);
        assert_eq!(app_cooldown_penalty_secs(&conn, "chrome.exe"), 0);
    }
}
