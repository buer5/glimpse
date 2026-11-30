use chrono::{Datelike, Local, NaiveDate, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LifeNote {
    pub id: String,
    pub content: String,
    pub done: bool,
    pub reminder_label: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HabitItem {
    pub id: String,
    pub title: String,
    pub streak: i64,
    pub done_today: bool,
    pub last_done_day: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CountdownItem {
    pub id: String,
    pub title: String,
    pub target_date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EveningSummary {
    pub day: String,
    pub line: String,
    pub highlights: Vec<String>,
    pub generated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoCareItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: Option<String>,
    pub workspace_path: Option<String>,
    pub source_path: Option<String>,
    pub preview: Option<String>,
    pub apply_task: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LifeOverview {
    pub notes: Vec<LifeNote>,
    pub habits: Vec<HabitItem>,
    pub countdowns: Vec<CountdownItem>,
    pub evening_summary: Option<EveningSummary>,
    pub auto_care: Vec<AutoCareItem>,
}

fn local_day_str() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

fn yesterday_day_str() -> String {
    (Local::now().date_naive() - chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string()
}

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS life_notes (
            id TEXT PRIMARY KEY,
            content TEXT NOT NULL,
            done INTEGER NOT NULL DEFAULT 0,
            reminder_label TEXT,
            created_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS life_habits (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            streak INTEGER NOT NULL DEFAULT 0,
            last_done_day TEXT,
            created_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS life_countdowns (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            target_date TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS life_summaries (
            day TEXT PRIMARY KEY,
            line TEXT NOT NULL,
            highlights_json TEXT NOT NULL,
            generated_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS life_auto_care (
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            title TEXT NOT NULL,
            detail TEXT,
            workspace_path TEXT,
            source_path TEXT,
            preview TEXT,
            apply_task TEXT,
            ref_id TEXT,
            dismissed INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL
        );
        ",
    )
    .map_err(|e| format!("Failed to initialize life schema: {e}"))
}

pub fn list_notes(conn: &Connection) -> Result<Vec<LifeNote>, String> {
    let mut stmt = conn
        .prepare("SELECT id, content, done, reminder_label, created_at FROM life_notes ORDER BY done ASC, created_at DESC")
        .map_err(|e| format!("Failed to prepare life_notes query: {e}"))?;
    let rows = stmt
        .query_map([], |r| {
            Ok(LifeNote {
                id: r.get(0)?,
                content: r.get(1)?,
                done: r.get::<_, i64>(2)? != 0,
                reminder_label: r.get(3)?,
                created_at: r.get(4)?,
            })
        })
        .map_err(|e| format!("Failed to query life_notes: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Failed to read life_notes: {e}"))
}

pub fn add_note(conn: &Connection, content: &str) -> Result<LifeNote, String> {
    let clean = content.trim();
    if clean.is_empty() {
        return Err("随手记内容不能为空".to_string());
    }
    let item = LifeNote {
        id: Uuid::new_v4().to_string(),
        content: clean.to_string(),
        done: false,
        reminder_label: None,
        created_at: Utc::now().timestamp(),
    };
    conn.execute(
        "INSERT INTO life_notes(id, content, done, reminder_label, created_at) VALUES (?1, ?2, 0, NULL, ?3)",
        params![item.id, item.content, item.created_at],
    )
    .map_err(|e| format!("Failed to add note: {e}"))?;
    Ok(item)
}

pub fn toggle_note(conn: &Connection, id: &str) -> Result<Vec<LifeNote>, String> {
    let current: i64 = conn
        .query_row("SELECT done FROM life_notes WHERE id = ?1", params![id], |r| r.get(0))
        .map_err(|e| format!("Note not found: {e}"))?;
    let next = if current == 0 { 1 } else { 0 };
    conn.execute("UPDATE life_notes SET done = ?1 WHERE id = ?2", params![next, id])
        .map_err(|e| format!("Failed to toggle note: {e}"))?;
    list_notes(conn)
}

pub fn clear_done_notes(conn: &Connection) -> Result<(), String> {
    conn.execute("DELETE FROM life_notes WHERE done = 1", [])
        .map_err(|e| format!("Failed to clear done notes: {e}"))?;
    Ok(())
}

pub fn delete_note(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM life_notes WHERE id = ?1", params![id])
        .map_err(|e| format!("Failed to delete note: {e}"))?;
    Ok(())
}

pub fn update_note(conn: &Connection, id: &str, content: &str) -> Result<Vec<LifeNote>, String> {
    let clean = content.trim();
    if clean.is_empty() {
        return Err("随手记内容不能为空".to_string());
    }
    conn.execute("UPDATE life_notes SET content = ?1 WHERE id = ?2", params![clean, id])
        .map_err(|e| format!("Failed to update note: {e}"))?;
    list_notes(conn)
}

pub fn mark_note_reminder(conn: &Connection, id: &str, label: &str) -> Result<(), String> {
    conn.execute("UPDATE life_notes SET reminder_label = ?1 WHERE id = ?2", params![label, id])
        .map_err(|e| format!("Failed to update note reminder: {e}"))?;
    Ok(())
}

pub fn list_habits(conn: &Connection) -> Result<Vec<HabitItem>, String> {
    let today = local_day_str();
    let yesterday = yesterday_day_str();
    let mut stmt = conn
        .prepare("SELECT id, title, streak, last_done_day FROM life_habits ORDER BY created_at ASC")
        .map_err(|e| format!("Failed to prepare life_habits query: {e}"))?;
    let rows = stmt
        .query_map([], |r| {
            let last_done: Option<String> = r.get(3)?;
            let raw_streak: i64 = r.get(2)?;
            let done_today = last_done.as_deref() == Some(today.as_str());
            let active_streak = match last_done.as_deref() {
                Some(d) if d == today || d == yesterday => raw_streak,
                _ => 0,
            };
            Ok(HabitItem {
                id: r.get(0)?,
                title: r.get(1)?,
                streak: active_streak,
                done_today,
                last_done_day: last_done,
            })
        })
        .map_err(|e| format!("Failed to query life_habits: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Failed to read life_habits: {e}"))
}

pub fn add_habit(conn: &Connection, title: &str) -> Result<HabitItem, String> {
    let clean = title.trim();
    if clean.is_empty() {
        return Err("习惯名称不能为空".to_string());
    }
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().timestamp();
    conn.execute(
        "INSERT INTO life_habits(id, title, streak, last_done_day, created_at) VALUES (?1, ?2, 0, NULL, ?3)",
        params![id, clean, now],
    )
    .map_err(|e| format!("Failed to add habit: {e}"))?;
    Ok(HabitItem {
        id,
        title: clean.to_string(),
        streak: 0,
        done_today: false,
        last_done_day: None,
    })
}

pub fn toggle_habit(conn: &Connection, id: &str) -> Result<Vec<HabitItem>, String> {
    let today = local_day_str();
    let yesterday = yesterday_day_str();
    let (streak, last_done): (i64, Option<String>) = conn
        .query_row("SELECT streak, last_done_day FROM life_habits WHERE id = ?1", params![id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(|e| format!("Habit not found: {e}"))?;

    if last_done.as_deref() == Some(today.as_str()) {
        let prev_streak = (streak - 1).max(0);
        let prev_day = if prev_streak > 0 { Some(yesterday) } else { None };
        conn.execute(
            "UPDATE life_habits SET streak = ?1, last_done_day = ?2 WHERE id = ?3",
            params![prev_streak, prev_day, id],
        )
        .map_err(|e| format!("Failed to untoggle habit: {e}"))?;
    } else {
        let next_streak = if last_done.as_deref() == Some(yesterday.as_str()) {
            streak + 1
        } else {
            1
        };
        conn.execute(
            "UPDATE life_habits SET streak = ?1, last_done_day = ?2 WHERE id = ?3",
            params![next_streak, today, id],
        )
        .map_err(|e| format!("Failed to toggle habit: {e}"))?;
    }
    list_habits(conn)
}

pub fn delete_habit(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM life_habits WHERE id = ?1", params![id])
        .map_err(|e| format!("Failed to delete habit: {e}"))?;
    Ok(())
}

pub fn update_habit(conn: &Connection, id: &str, title: &str) -> Result<Vec<HabitItem>, String> {
    let clean = title.trim();
    if clean.is_empty() {
        return Err("习惯名称不能为空".to_string());
    }
    conn.execute("UPDATE life_habits SET title = ?1 WHERE id = ?2", params![clean, id])
        .map_err(|e| format!("Failed to update habit: {e}"))?;
    list_habits(conn)
}

pub fn list_countdowns(conn: &Connection) -> Result<Vec<CountdownItem>, String> {
    let mut stmt = conn
        .prepare("SELECT id, title, target_date FROM life_countdowns ORDER BY target_date ASC, created_at ASC")
        .map_err(|e| format!("Failed to prepare life_countdowns query: {e}"))?;
    let rows = stmt
        .query_map([], |r| {
            Ok(CountdownItem {
                id: r.get(0)?,
                title: r.get(1)?,
                target_date: r.get(2)?,
            })
        })
        .map_err(|e| format!("Failed to query life_countdowns: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Failed to read life_countdowns: {e}"))
}

pub fn add_countdown(conn: &Connection, title: &str, target_date: &str) -> Result<CountdownItem, String> {
    let clean = title.trim();
    if clean.is_empty() {
        return Err("日子名称不能为空".to_string());
    }
    NaiveDate::parse_from_str(target_date.trim(), "%Y-%m-%d")
        .map_err(|_| "日期格式需要 YYYY-MM-DD".to_string())?;
    let item = CountdownItem {
        id: Uuid::new_v4().to_string(),
        title: clean.to_string(),
        target_date: target_date.trim().to_string(),
    };
    conn.execute(
        "INSERT INTO life_countdowns(id, title, target_date, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![item.id, item.title, item.target_date, Utc::now().timestamp()],
    )
    .map_err(|e| format!("Failed to add countdown: {e}"))?;
    Ok(item)
}

pub fn delete_countdown(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM life_countdowns WHERE id = ?1", params![id])
        .map_err(|e| format!("Failed to delete countdown: {e}"))?;
    Ok(())
}

pub fn update_countdown(conn: &Connection, id: &str, title: &str, target_date: &str) -> Result<Vec<CountdownItem>, String> {
    let clean = title.trim();
    if clean.is_empty() {
        return Err("日子名称不能为空".to_string());
    }
    let date_clean = target_date.trim();
    NaiveDate::parse_from_str(date_clean, "%Y-%m-%d").map_err(|_| "日期格式需要 YYYY-MM-DD".to_string())?;
    conn.execute(
        "UPDATE life_countdowns SET title = ?1, target_date = ?2 WHERE id = ?3",
        params![clean, date_clean, id],
    )
    .map_err(|e| format!("Failed to update countdown: {e}"))?;
    list_countdowns(conn)
}

fn advance_one_month(d: NaiveDate) -> NaiveDate {
    let (y, m) = if d.month() == 12 { (d.year() + 1, 1) } else { (d.year(), d.month() + 1) };
    let mut day = d.day();
    while day > 28 {
        if let Some(next) = NaiveDate::from_ymd_opt(y, m, day) {
            return next;
        }
        day -= 1;
    }
    NaiveDate::from_ymd_opt(y, m, day).expect("valid day <= 28")
}

pub fn roll_countdown_next_month(conn: &Connection, id: &str) -> Result<Vec<CountdownItem>, String> {
    let raw: String = conn
        .query_row("SELECT target_date FROM life_countdowns WHERE id = ?1", params![id], |r| r.get(0))
        .map_err(|e| format!("找不到该倒数日：{e}"))?;
    let parsed = NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").map_err(|_| "日期格式无效".to_string())?;
    let next = advance_one_month(parsed).format("%Y-%m-%d").to_string();
    conn.execute("UPDATE life_countdowns SET target_date = ?1 WHERE id = ?2", params![next, id])
        .map_err(|e| format!("Failed to roll countdown: {e}"))?;
    list_countdowns(conn)
}

pub fn get_today_summary(conn: &Connection) -> Result<Option<EveningSummary>, String> {
    let today = local_day_str();
    let row = conn.query_row(
        "SELECT day, line, highlights_json, generated_at FROM life_summaries WHERE day = ?1",
        params![today],
        |r| {
            let hj: String = r.get(2)?;
            let highlights = serde_json::from_str::<Vec<String>>(&hj).unwrap_or_default();
            Ok(EveningSummary {
                day: r.get(0)?,
                line: r.get(1)?,
                highlights,
                generated_at: r.get(3)?,
            })
        },
    );
    match row {
        Ok(s) => Ok(Some(s)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(format!("Failed to read summary: {e}")),
    }
}

pub fn save_evening_summary(conn: &Connection, line: &str, highlights: Vec<String>) -> Result<EveningSummary, String> {
    let summary = EveningSummary {
        day: local_day_str(),
        line: line.trim().to_string(),
        highlights,
        generated_at: Utc::now().timestamp(),
    };
    let hj = serde_json::to_string(&summary.highlights).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO life_summaries(day, line, highlights_json, generated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(day) DO UPDATE SET line = excluded.line, highlights_json = excluded.highlights_json, generated_at = excluded.generated_at",
        params![summary.day, summary.line, hj, summary.generated_at],
    )
    .map_err(|e| format!("Failed to save summary: {e}"))?;
    Ok(summary)
}

pub struct NewAutoCare<'a> {
    pub kind: &'a str,
    pub title: &'a str,
    pub detail: Option<&'a str>,
    pub workspace_path: Option<&'a str>,
    pub source_path: Option<&'a str>,
    pub preview: Option<&'a str>,
    pub apply_task: Option<&'a str>,
    pub ref_id: Option<&'a str>,
}

pub fn add_auto_care(conn: &Connection, input: NewAutoCare<'_>) -> Result<AutoCareItem, String> {
    let item = AutoCareItem {
        id: Uuid::new_v4().to_string(),
        kind: input.kind.to_string(),
        title: input.title.to_string(),
        detail: input.detail.map(str::to_string),
        workspace_path: input.workspace_path.map(str::to_string),
        source_path: input.source_path.map(str::to_string),
        preview: input.preview.map(str::to_string),
        apply_task: input.apply_task.map(str::to_string),
        created_at: Utc::now().timestamp(),
    };
    conn.execute(
        "INSERT INTO life_auto_care(id, kind, title, detail, workspace_path, source_path, preview, apply_task, ref_id, dismissed, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10)",
        params![
            item.id,
            item.kind,
            item.title,
            item.detail,
            item.workspace_path,
            item.source_path,
            item.preview,
            item.apply_task,
            input.ref_id,
            item.created_at
        ],
    )
    .map_err(|e| format!("Failed to insert auto_care: {e}"))?;
    Ok(item)
}

pub fn list_auto_care(conn: &Connection) -> Result<Vec<AutoCareItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, kind, title, detail, workspace_path, source_path, preview, apply_task, created_at
             FROM life_auto_care WHERE dismissed = 0 ORDER BY created_at DESC LIMIT 20",
        )
        .map_err(|e| format!("Failed to prepare life_auto_care query: {e}"))?;
    let rows = stmt
        .query_map([], |r| {
            Ok(AutoCareItem {
                id: r.get(0)?,
                kind: r.get(1)?,
                title: r.get(2)?,
                detail: r.get(3)?,
                workspace_path: r.get(4)?,
                source_path: r.get(5)?,
                preview: r.get(6)?,
                apply_task: r.get(7)?,
                created_at: r.get(8)?,
            })
        })
        .map_err(|e| format!("Failed to query life_auto_care: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Failed to read life_auto_care: {e}"))
}

/// Dismisses an auto-care item; if it was an automatically created `memory` or `reminder`
/// carrying a `ref_id`, also reverts that record so clicking "撤销" truly undoes it.
pub fn dismiss_auto_care(conn: &Connection, id: &str) -> Result<(), String> {
    let row: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT kind, ref_id FROM life_auto_care WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    conn.execute("UPDATE life_auto_care SET dismissed = 1 WHERE id = ?1", params![id])
        .map_err(|e| format!("Failed to dismiss auto_care: {e}"))?;
    if let Some((kind, Some(ref_id))) = row {
        match kind.as_str() {
            "memory" => {
                let _ = crate::storage::memory::delete_memory(conn, &ref_id);
            }
            "reminder" => {
                let _ = crate::engine::reminders::cancel(conn, Some(&ref_id));
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn get_life_overview(conn: &Connection) -> Result<LifeOverview, String> {
    Ok(LifeOverview {
        notes: list_notes(conn)?,
        habits: list_habits(conn)?,
        countdowns: list_countdowns(conn)?,
        evening_summary: get_today_summary(conn)?,
        auto_care: list_auto_care(conn)?,
    })
}

/// Compact 1-4 line context injected into normal Chat turns so replies naturally know today's
/// pending habits, nearby countdowns and note count without cluttering tokens.
pub fn today_context_summary(conn: &Connection) -> String {
    let today = Local::now().date_naive();
    let mut parts = Vec::new();
    if let Ok(habits) = list_habits(conn) {
        let pending: Vec<String> = habits.into_iter().filter(|h| !h.done_today).map(|h| h.title).take(4).collect();
        if !pending.is_empty() {
            parts.push(format!("今日未打卡习惯：{}", pending.join("、")));
        }
    }
    if let Ok(cds) = list_countdowns(conn) {
        let near: Vec<String> = cds
            .into_iter()
            .filter_map(|c| {
                let d = NaiveDate::parse_from_str(&c.target_date, "%Y-%m-%d").ok()?;
                let diff = (d - today).num_days();
                (0..=7).contains(&diff).then(|| format!("{}（{}）", c.title, if diff == 0 { "今天".into() } else { format!("{diff}天后") }))
            })
            .take(3)
            .collect();
        if !near.is_empty() {
            parts.push(format!("近期日子：{}", near.join("、")));
        }
    }
    if let Ok(notes) = list_notes(conn) {
        let open_count = notes.iter().filter(|n| !n.done).count();
        if open_count > 0 {
            parts.push(format!("未完成随手记：{open_count} 条"));
        }
    }
    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::db::init_schema as init_all;

    #[test]
    fn life_crud_and_habit_streak_roundtrip() {
        let conn = Connection::open_in_memory().unwrap();
        init_all(&conn).unwrap();

        let n1 = add_note(&conn, "买乌龙茶").unwrap();
        let n2 = add_note(&conn, "调暖台灯").unwrap();
        assert_eq!(list_notes(&conn).unwrap().len(), 2);

        let after_toggle = toggle_note(&conn, &n1.id).unwrap();
        assert!(after_toggle.iter().find(|n| n.id == n1.id).unwrap().done);
        clear_done_notes(&conn).unwrap();
        assert_eq!(list_notes(&conn).unwrap().len(), 1);
        delete_note(&conn, &n2.id).unwrap();
        assert!(list_notes(&conn).unwrap().is_empty());

        let h = add_habit(&conn, "喝水").unwrap();
        let list = toggle_habit(&conn, &h.id).unwrap();
        assert!(list[0].done_today);
        assert_eq!(list[0].streak, 1);
        let list2 = toggle_habit(&conn, &h.id).unwrap();
        assert!(!list2[0].done_today);
        assert_eq!(list2[0].streak, 0);

        let cd = add_countdown(&conn, "交房租", "2026-12-05").unwrap();
        assert_eq!(list_countdowns(&conn).unwrap().len(), 1);
        delete_countdown(&conn, &cd.id).unwrap();
        assert!(list_countdowns(&conn).unwrap().is_empty());

        let sum = save_evening_summary(&conn, "今天收尾顺利", vec!["完成 1 项".into()]).unwrap();
        assert_eq!(get_today_summary(&conn).unwrap().unwrap().line, sum.line);

        let mem = crate::storage::memory::upsert_memory(
            &conn,
            crate::storage::memory::UpsertMemoryInput {
                id: None,
                category: "偏好".into(),
                scene: "开发".into(),
                content: "测试自动记忆".into(),
            },
        )
        .unwrap();
        let care = add_auto_care(
            &conn,
            NewAutoCare {
                kind: "memory",
                title: "记下了你的偏好",
                detail: Some("测试自动记忆"),
                workspace_path: None,
                source_path: None,
                preview: None,
                apply_task: None,
                ref_id: Some(&mem.id),
            },
        )
        .unwrap();
        assert_eq!(list_auto_care(&conn).unwrap().len(), 1);
        dismiss_auto_care(&conn, &care.id).unwrap();
        assert!(list_auto_care(&conn).unwrap().is_empty());
        assert!(crate::storage::memory::list_memories(&conn, None).unwrap().is_empty());
    }

    #[test]
    fn inline_updates_and_monthly_roll_work() {
        let conn = Connection::open_in_memory().unwrap();
        init_all(&conn).unwrap();

        let n = add_note(&conn, "旧随手记").unwrap();
        let notes = update_note(&conn, &n.id, "新随手记").unwrap();
        assert_eq!(notes[0].content, "新随手记");

        let h = add_habit(&conn, "旧习惯").unwrap();
        let habits = update_habit(&conn, &h.id, "早睡").unwrap();
        assert_eq!(habits[0].title, "早睡");

        let c = add_countdown(&conn, "交房租", "2026-01-31").unwrap();
        let rolled = roll_countdown_next_month(&conn, &c.id).unwrap();
        assert_eq!(rolled[0].target_date, "2026-02-28");
        let updated = update_countdown(&conn, &c.id, "水电费", "2026-03-15").unwrap();
        assert_eq!(updated[0].title, "水电费");
        assert_eq!(updated[0].target_date, "2026-03-15");
    }
}
