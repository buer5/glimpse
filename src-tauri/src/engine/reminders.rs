//! Reminders: set from chat (`REMIND:` line), the agent's Remind tool or `/remind`, delivered
//! by the corner orb when they fall due.
use crate::state::{emit_state, show_hook_phrase, AppState};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use rusqlite::{params, Connection};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

/// Overdue reminders found at startup are still shown when they are at most this old.
const LATE_GRACE_SECS: i64 = 12 * 3600;

#[derive(Debug, Clone, Serialize)]
pub struct Reminder {
    pub id: String,
    pub due_at: i64,
    pub text: String,
    pub session_id: Option<String>,
}

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS reminders (
            id TEXT PRIMARY KEY,
            due_at INTEGER NOT NULL,
            text TEXT NOT NULL,
            session_id TEXT,
            done INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_reminders_due ON reminders(done, due_at);",
    )
    .map_err(|e| format!("Failed to create reminders table: {e}"))
}

/// When a reminder falls due: `+30m` / `30分钟` / `2h` / `1d`, `18:30` (today, or tomorrow once
/// passed), `明天 9:00`, `后天 9:00`, or `2026-12-01 09:00`.
pub fn parse_when(raw: &str, now: DateTime<Local>) -> Result<DateTime<Local>, String> {
    let s = raw.trim().trim_start_matches('+').replace('：', ":");
    let usage = "时间写成 30m、2h、18:30、明天 9:00 或 2026-12-01 09:00 这样的格式";
    if s.is_empty() {
        return Err(usage.into());
    }
    let split = s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len());
    if split > 0 {
        if let (Ok(n), unit) = (s[..split].parse::<f64>(), s[split..].trim()) {
            let secs = match unit {
                "s" | "秒" | "秒钟" => Some(1.0),
                "m" | "min" | "分" | "分钟" => Some(60.0),
                "h" | "小时" | "个小时" => Some(3600.0),
                "d" | "天" => Some(86400.0),
                _ => None,
            };
            if let Some(mult) = secs {
                return Ok(now + Duration::seconds((n * mult).round() as i64));
            }
        }
    }
    let local = |dt: NaiveDateTime| Local.from_local_datetime(&dt).earliest().ok_or_else(|| usage.to_string());
    let time = |t: &str| NaiveTime::parse_from_str(t.trim(), "%H:%M").map_err(|_| usage.to_string());
    for (prefix, days) in [("明天", 1), ("后天", 2), ("今天", 0)] {
        if let Some(rest) = s.strip_prefix(prefix) {
            let day = now.date_naive() + Duration::days(days);
            return local(day.and_time(time(rest)?));
        }
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(&s, "%Y-%m-%d %H:%M") {
        return local(dt);
    }
    if let Ok(d) = NaiveDate::parse_from_str(&s, "%Y-%m-%d") {
        return local(d.and_time(NaiveTime::from_hms_opt(9, 0, 0).expect("valid time")));
    }
    let t = time(&s)?;
    let today = local(now.date_naive().and_time(t))?;
    Ok(if today > now { today } else { local((now.date_naive() + Duration::days(1)).and_time(t))? })
}

/// Saves a reminder and returns `(id, confirmation_line)`.
pub fn add_with_id(conn: &Connection, when: &str, text: &str, session_id: Option<&str>) -> Result<(String, String), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("提醒内容是空的".into());
    }
    let now = Local::now();
    let due = parse_when(when, now)?;
    if due <= now {
        return Err(format!("{} 已经过去了，换一个之后的时间", due.format("%m-%d %H:%M")));
    }
    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO reminders(id, due_at, text, session_id, done, created_at) VALUES (?1, ?2, ?3, ?4, 0, ?5)",
        params![id, due.timestamp(), text, session_id, now.timestamp()],
    )
    .map_err(|e| format!("保存提醒失败：{e}"))?;
    Ok((id, format!("已设提醒 · {} · {text}", describe(due, now))))
}

/// Saves a reminder and returns the confirmation shown to the user.
pub fn add(conn: &Connection, when: &str, text: &str, session_id: Option<&str>) -> Result<String, String> {
    add_with_id(conn, when, text, session_id).map(|(_, msg)| msg)
}

/// `今天 18:30`, `明天 09:00` or `12-01 09:00`.
pub fn describe(due: DateTime<Local>, now: DateTime<Local>) -> String {
    match (due.date_naive() - now.date_naive()).num_days() {
        0 => format!("今天 {}", due.format("%H:%M")),
        1 => format!("明天 {}", due.format("%H:%M")),
        _ => due.format("%m-%d %H:%M").to_string(),
    }
}

pub fn pending(conn: &Connection) -> Result<Vec<Reminder>, String> {
    let mut stmt = conn
        .prepare("SELECT id, due_at, text, session_id FROM reminders WHERE done = 0 ORDER BY due_at")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok(Reminder { id: r.get(0)?, due_at: r.get(1)?, text: r.get(2)?, session_id: r.get(3)? }))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// Cancels one reminder, or every pending one when `id` is `None`. Returns how many.
pub fn cancel(conn: &Connection, id: Option<&str>) -> Result<usize, String> {
    match id {
        Some(id) => conn.execute("UPDATE reminders SET done = 1 WHERE id = ?1 AND done = 0", [id]),
        None => conn.execute("UPDATE reminders SET done = 1 WHERE done = 0", []),
    }
    .map_err(|e| e.to_string())
}

pub fn snooze(conn: &Connection, id: &str, minutes: i64) -> Result<(), String> {
    let now = Local::now().timestamp();
    let due_at: i64 = conn
        .query_row("SELECT due_at FROM reminders WHERE id = ?1 AND done = 0", params![id], |r| r.get(0))
        .map_err(|e| format!("找不到待办提醒：{e}"))?;
    let next_due = due_at.max(now) + minutes.max(1) * 60;
    conn.execute("UPDATE reminders SET due_at = ?1 WHERE id = ?2 AND done = 0", params![next_due, id])
        .map_err(|e| format!("推迟提醒失败：{e}"))?;
    Ok(())
}

pub fn update_text(conn: &Connection, id: &str, text: &str) -> Result<(), String> {
    let clean = text.trim();
    if clean.is_empty() {
        return Err("提醒内容不能为空".to_string());
    }
    conn.execute("UPDATE reminders SET text = ?1 WHERE id = ?2 AND done = 0", params![clean, id])
        .map_err(|e| format!("更新提醒失败：{e}"))?;
    Ok(())
}

/// Takes the reminders that are due (marking them done) and drops the long-missed ones.
fn take_due(conn: &Connection, now: i64) -> Result<Vec<Reminder>, String> {
    let due: Vec<Reminder> = pending(conn)?.into_iter().filter(|r| r.due_at <= now).collect();
    for r in &due {
        conn.execute("UPDATE reminders SET done = 1 WHERE id = ?1", [&r.id]).map_err(|e| e.to_string())?;
    }
    Ok(due.into_iter().filter(|r| now - r.due_at <= LATE_GRACE_SECS).collect())
}

/// Checks every 15 seconds and delivers due reminders through the orb, a chime and the panel.
pub fn spawn_reminder_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let due = {
                let st = app.state::<AppState>();
                let conn = st.db.lock().unwrap();
                take_due(&conn, Local::now().timestamp()).unwrap_or_default()
            };
            for r in due {
                deliver(&app, &r);
            }
            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
        }
    });
}

fn deliver(app: &AppHandle, r: &Reminder) {
    let late = Local::now().timestamp() - r.due_at > 120;
    let when = Local.timestamp_opt(r.due_at, 0).single().map(|t| t.format("%H:%M").to_string()).unwrap_or_default();
    let phrase = if late { format!("{when} 的提醒 · {}", r.text) } else { format!("提醒 · {}", r.text) };
    let chime = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        rt.config.sound_enabled && !rt.stealth_hidden && rt.auto_stealth_reason.is_none() && !rt.game_suppressed
    };
    show_hook_phrase(app, phrase.clone(), 30);
    if chime {
        crate::win::sound::play_soft_chime();
    }
    let _ = app.emit("glimpse://reminder", serde_json::json!({ "text": phrase, "session_id": r.session_id }));
    emit_state(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Local> {
        Local.from_local_datetime(&NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()).unwrap()
    }

    #[test]
    fn parses_relative_and_clock_times() {
        let now = at("2026-11-27 15:00");
        assert_eq!(parse_when("+30m", now).unwrap(), at("2026-11-27 15:30"));
        assert_eq!(parse_when("2小时", now).unwrap(), at("2026-11-27 17:00"));
        assert_eq!(parse_when("18:30", now).unwrap(), at("2026-11-27 18:30"));
        assert_eq!(parse_when("09:00", now).unwrap(), at("2026-11-28 09:00"));
        assert_eq!(parse_when("明天 9:05", now).unwrap(), at("2026-11-28 09:05"));
        assert_eq!(parse_when("2026-12-01 08:00", now).unwrap(), at("2026-12-01 08:00"));
        assert!(parse_when("下周", now).is_err());
        assert_eq!(describe(at("2026-11-28 09:05"), now), "明天 09:05");
    }

    #[test]
    fn due_reminders_fire_once() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        add(&conn, "+1m", "喝水", None).unwrap();
        let later = Local::now().timestamp() + 120;
        assert_eq!(take_due(&conn, later).unwrap().len(), 1);
        assert!(take_due(&conn, later).unwrap().is_empty());
        assert!(add(&conn, "+1m", "  ", None).is_err());
    }
}
