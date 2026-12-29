//! What the user showed once on the desktop and can have done again: step by step, each with the window and the control it
//! was done to (`win::recorder` takes them down, `engine::computer_use::lesson` does them again).

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Act {
    Click { button: String },
    DoubleClick,
    /// To another place of the window, in parts of its width and height.
    Drag { to: [f64; 2] },
    /// Notches, down and right positive.
    Scroll { right: i32, down: i32 },
    /// `replace` when it took the place of what was there; with nothing to type that empties the box. Nothing to type
    /// without it means that it could not be read, or was left out: the user fills it in then.
    Type { text: String, replace: bool },
    Keys { keys: Vec<String> },
    /// A password or a private window. Nothing of it was taken down, and the user does it each time.
    Yours,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Target {
    pub name: String,
    /// As `win::ui_text` calls it; empty for something that is no control.
    pub role: String,
    /// Where in the window it was clicked, in parts of its width and height.
    pub at: [f64; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LessonStep {
    pub app: String,
    /// The program's file, to start it when it is not running.
    pub path: String,
    pub title: String,
    /// On the taskbar.
    pub shell: bool,
    pub target: Option<Target>,
    /// How long after the step before, at most a few seconds.
    pub after_ms: u64,
    #[serde(flatten)]
    pub act: Act,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lesson {
    pub id: String,
    pub name: String,
    pub steps: Vec<LessonStep>,
    pub created_at: i64,
    pub ran_at: Option<i64>,
}

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS desk_lessons (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL UNIQUE COLLATE NOCASE,
            steps_json TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            ran_at INTEGER
        );",
    )
    .map_err(|e| format!("Failed to create desk_lessons: {e}"))
}

/// The latest first.
pub fn list(conn: &Connection) -> Result<Vec<Lesson>, String> {
    let mut stmt = conn
        .prepare("SELECT id, name, steps_json, created_at, ran_at FROM desk_lessons ORDER BY created_at DESC, rowid DESC")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, Option<i64>>(4)?)))
        .map_err(|e| e.to_string())?;
    rows.map(|row| {
        let (id, name, steps, created_at, ran_at) = row.map_err(|e| e.to_string())?;
        let steps = serde_json::from_str(&steps).map_err(|e| format!("「{name}」读不出来：{e}"))?;
        Ok(Lesson { id, name, steps, created_at, ran_at })
    })
    .collect()
}

pub fn add(conn: &Connection, name: &str, steps: Vec<LessonStep>) -> Result<Lesson, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let lesson = Lesson { name: free_name(conn, name, &id)?, id, steps, created_at: chrono::Utc::now().timestamp(), ran_at: None };
    conn.execute(
        "INSERT INTO desk_lessons (id, name, steps_json, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![lesson.id, lesson.name, json(&lesson.steps), lesson.created_at],
    )
    .map_err(|e| e.to_string())?;
    Ok(lesson)
}

/// Saves a changed name and changed steps.
pub fn change(conn: &Connection, id: &str, name: &str, steps: &[LessonStep]) -> Result<(), String> {
    if steps.is_empty() {
        return Err("至少留一步".into());
    }
    let name = free_name(conn, name, id)?;
    let changed = conn
        .execute("UPDATE desk_lessons SET name = ?2, steps_json = ?3 WHERE id = ?1", params![id, name, json(steps)])
        .map_err(|e| e.to_string())?;
    if changed == 0 { Err("这个录制已经不在了".into()) } else { Ok(()) }
}

pub fn delete(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM desk_lessons WHERE id = ?1", [id]).map(|_| ()).map_err(|e| e.to_string())
}

pub fn ran(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("UPDATE desk_lessons SET ran_at = ?2 WHERE id = ?1", params![id, chrono::Utc::now().timestamp()])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn json(steps: &[LessonStep]) -> String {
    serde_json::to_string(steps).expect("steps are plain data")
}

/// `name`, with a number behind it when another one is called that: a recording is asked for by its name.
fn free_name(conn: &Connection, name: &str, id: &str) -> Result<String, String> {
    let name: String = name.trim().chars().take(40).collect();
    if name.is_empty() {
        return Err("给它起个名字".into());
    }
    for n in 1.. {
        let wanted = if n == 1 { name.clone() } else { format!("{name} {n}") };
        let taken = conn
            .query_row("SELECT 1 FROM desk_lessons WHERE name = ?1 AND id <> ?2", [&wanted, id], |_| Ok(()))
            .optional()
            .map_err(|e| e.to_string())?;
        if taken.is_none() {
            return Ok(wanted);
        }
    }
    unreachable!("there is always a free number")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_is_kept_as_it_was_and_has_a_name_of_its_own() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        let step = |act| LessonStep {
            app: "notepad.exe".into(),
            path: r"C:\Windows\notepad.exe".into(),
            title: "无标题".into(),
            shell: false,
            target: Some(Target { name: "保存".into(), role: "button".into(), at: [0.5, 0.25] }),
            after_ms: 300,
            act,
        };
        let steps = vec![
            step(Act::Click { button: "left".into() }),
            step(Act::DoubleClick),
            step(Act::Drag { to: [0.1, 0.9] }),
            step(Act::Scroll { right: 0, down: 3 }),
            step(Act::Type { text: "你好".into(), replace: true }),
            step(Act::Keys { keys: vec!["ctrl".into(), "s".into()] }),
            step(Act::Yours),
        ];
        let first = add(&conn, " 周报 ", steps.clone()).unwrap();
        assert_eq!(list(&conn).unwrap(), [first.clone()]);
        assert_eq!(first.steps, steps);

        let second = add(&conn, "周报", steps.clone()).unwrap();
        assert_eq!(second.name, "周报 2");
        change(&conn, &second.id, "日报", &steps[..1]).unwrap();
        change(&conn, &first.id, "周报", &steps).unwrap();
        assert!(change(&conn, &first.id, "周报", &[]).is_err());
        ran(&conn, &second.id).unwrap();
        let all = list(&conn).unwrap();
        assert_eq!((all[0].name.as_str(), all[0].steps.len(), all[0].ran_at.is_some()), ("日报", 1, true));
        delete(&conn, &second.id).unwrap();
        assert_eq!(list(&conn).unwrap().len(), 1);
    }
}
