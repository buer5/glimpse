//! Reminders: set from chat (`REMIND:` line), the agent's Remind tool or `/remind`, delivered
//! by the corner orb when they fall due.
use crate::state::{emit_state, show_hook_phrase, AppState};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Weekday};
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
    pub repeat: Option<String>,
    pub session_id: Option<String>,
}

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS reminders (
            id TEXT PRIMARY KEY,
            due_at INTEGER NOT NULL,
            text TEXT NOT NULL,
            repeat TEXT,
            session_id TEXT,
            done INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_reminders_due ON reminders(done, due_at);",
    )
    .map_err(|e| format!("Failed to create reminders table: {e}"))?;

    let has_repeat = conn
        .prepare("SELECT 1 FROM pragma_table_info('reminders') WHERE name = 'repeat'")
        .and_then(|mut s| s.exists([]))
        .map_err(|e| format!("Failed to inspect reminders schema: {e}"))?;
    if !has_repeat {
        conn.execute_batch("ALTER TABLE reminders ADD COLUMN repeat TEXT;")
            .map_err(|e| format!("Failed to add reminders.repeat: {e}"))?;
    }
    Ok(())
}

fn normalize_cn_time(raw: &str, now: DateTime<Local>) -> Option<String> {
    let s = raw.trim().replace('：', ":");
    if s == "半小时后" || s == "半小时" {
        return Some("30m".into());
    }
    if matches!(s.as_str(), "一个半小时后" | "1个半小时后" | "1.5小时后") {
        return Some("90m".into());
    }
    if matches!(s.as_str(), "明早" | "明天早上" | "明日早") {
        return Some("明天 09:00".into());
    }
    let parse_clock = |clock_raw: &str, period: &str| -> Option<String> {
        let c = clock_raw.trim();
        let (h_str, m_str) = if let Some((h, m)) = c.split_once(':') {
            (h, m)
        } else if let Some((h, m)) = c.split_once('点') {
            (h, m.trim_end_matches('分'))
        } else {
            return None;
        };
        let mut h: u32 = h_str.trim().parse().ok()?;
        let m: u32 = if m_str.trim().is_empty() {
            0
        } else if m_str.trim() == "半" {
            30
        } else {
            m_str.trim().parse().ok()?
        };
        if (period == "下午" || period == "晚上" || period == "今晚" || period == "明晚") && h < 12 {
            h += 12;
        }
        if period == "中午" && h < 11 {
            h += 12;
        }
        if h > 23 || m > 59 {
            return None;
        }
        Some(format!("{h:02}:{m:02}"))
    };

    for (prefix, days_offset) in [("今晚", 0), ("今天", 0), ("明早", 1), ("明晚", 1), ("明天", 1), ("明日", 1), ("后天", 2)] {
        if let Some(rest) = s.strip_prefix(prefix) {
            let rest = rest.trim();
            if let Some(hm) = parse_clock(rest, prefix) {
                let d = now.date_naive() + Duration::days(days_offset);
                return Some(format!("{} {hm}", d.format("%Y-%m-%d")));
            }
        }
    }

    for (wd_prefix, next_week) in [("下周", true), ("本周", false), ("星期", false), ("周", false)] {
        if let Some(rest) = s.strip_prefix(wd_prefix) {
            let mut chars = rest.chars();
            let wd_char = chars.next()?;
            let target = match wd_char {
                '一' => Weekday::Mon,
                '二' => Weekday::Tue,
                '三' => Weekday::Wed,
                '四' => Weekday::Thu,
                '五' => Weekday::Fri,
                '六' => Weekday::Sat,
                '日' | '天' => Weekday::Sun,
                _ => return None,
            };
            let tail = chars.as_str().trim();
            let (period, clock) = ["上午", "早上", "中午", "下午", "晚上"]
                .iter()
                .find_map(|p| tail.strip_prefix(p).map(|r| (*p, r.trim())))
                .unwrap_or(("", tail));
            let hm = parse_clock(clock, period).unwrap_or_else(|| "09:00".into());
            let cur_num = now.date_naive().weekday().num_days_from_monday() as i64;
            let tgt_num = target.num_days_from_monday() as i64;
            let mut diff = (tgt_num - cur_num + 7) % 7;
            if next_week {
                diff = if diff == 0 { 7 } else if tgt_num <= cur_num { diff } else { diff + 7 };
            } else if diff == 0 && NaiveTime::parse_from_str(&hm, "%H:%M").is_ok_and(|t| t <= now.time()) {
                // Said on that weekday: today while the time is still ahead, else a week on.
                diff = 7;
            }
            let d = now.date_naive() + Duration::days(diff);
            return Some(format!("{} {hm}", d.format("%Y-%m-%d")));
        }
    }

    None
}

/// When a reminder falls due: `+30m` / `30分钟` / `半小时后` / `2h` / `1d`, `18:30` (today, or
/// tomorrow once passed), `明天 9:00`, `今晚8点`, `周五 17:00`, or `2026-12-01 09:00`.
pub fn parse_when(raw: &str, now: DateTime<Local>) -> Result<DateTime<Local>, String> {
    let normalized = normalize_cn_time(raw, now);
    let source = normalized.as_deref().unwrap_or(raw);
    let s = source.trim().trim_start_matches('+').replace('：', ":");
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

pub fn normalize_repeat(raw: Option<&str>) -> Option<String> {
    match raw?.trim().to_ascii_lowercase().as_str() {
        "daily" | "每天" | "每日" => Some("daily".into()),
        "workdays" | "workday" | "工作日" => Some("workdays".into()),
        "weekly" | "每周" => Some("weekly".into()),
        "monthly" | "每月" => Some("monthly".into()),
        _ => None,
    }
}

/// Saves a reminder and returns `(id, confirmation_line)`.
pub fn add_with_id(conn: &Connection, when: &str, text: &str, session_id: Option<&str>) -> Result<(String, String), String> {
    add_with_repeat(conn, when, text, session_id, None)
}

pub fn add_with_repeat(
    conn: &Connection,
    when: &str,
    text: &str,
    session_id: Option<&str>,
    repeat: Option<&str>,
) -> Result<(String, String), String> {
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
    let rep = normalize_repeat(repeat);
    conn.execute(
        "INSERT INTO reminders(id, due_at, text, repeat, session_id, done, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
        params![id, due.timestamp(), text, rep, session_id, now.timestamp()],
    )
    .map_err(|e| format!("保存提醒失败：{e}"))?;
    let rep_label = match rep.as_deref() {
        Some("daily") => "每天 · ",
        Some("workdays") => "工作日 · ",
        Some("weekly") => "每周 · ",
        Some("monthly") => "每月 · ",
        _ => "",
    };
    Ok((id, format!("已设提醒 · {rep_label}{} · {text}", describe(due, now))))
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
        .prepare("SELECT id, due_at, text, repeat, session_id FROM reminders WHERE done = 0 ORDER BY due_at")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Reminder {
                id: r.get(0)?,
                due_at: r.get(1)?,
                text: r.get(2)?,
                repeat: r.get(3)?,
                session_id: r.get(4)?,
            })
        })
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

pub fn set_repeat(conn: &Connection, id: &str, repeat: Option<&str>) -> Result<(), String> {
    let rep = normalize_repeat(repeat);
    conn.execute("UPDATE reminders SET repeat = ?1 WHERE id = ?2 AND done = 0", params![rep, id])
        .map_err(|e| format!("更新循环周期失败：{e}"))?;
    Ok(())
}

fn next_repeat_due(due_at: i64, repeat: &str) -> i64 {
    let dt = Local.timestamp_opt(due_at, 0).single().unwrap_or_else(Local::now);
    let time = dt.time();
    let mut d = dt.date_naive();
    match repeat {
        "daily" => d += Duration::days(1),
        "workdays" => loop {
            d += Duration::days(1);
            if !matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
                break;
            }
        },
        "weekly" => d += Duration::days(7),
        "monthly" => {
            let (mut y, mut m) = (d.year(), d.month() + 1);
            if m > 12 {
                y += 1;
                m = 1;
            }
            let day = d.day().min(days_in_month(y, m));
            d = NaiveDate::from_ymd_opt(y, m, day).unwrap_or(d + Duration::days(30));
        }
        _ => d += Duration::days(1),
    }
    Local
        .from_local_datetime(&d.and_time(time))
        .earliest()
        .map(|x| x.timestamp())
        .unwrap_or(due_at + 86400)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|d| d.pred_opt())
        .map(|d| d.day())
        .unwrap_or(28)
}

pub fn complete(conn: &Connection, id: &str) -> Result<(bool, Option<i64>), String> {
    let (due_at, repeat): (i64, Option<String>) = conn
        .query_row(
            "SELECT due_at, repeat FROM reminders WHERE id = ?1 AND done = 0",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| format!("找不到待办提醒：{e}"))?;
    if let Some(ref rep) = repeat {
        let base = due_at.max(Local::now().timestamp());
        let next_due = next_repeat_due(base, rep);
        conn.execute(
            "UPDATE reminders SET due_at = ?1 WHERE id = ?2 AND done = 0",
            params![next_due, id],
        )
        .map_err(|e| format!("顺延循环提醒失败：{e}"))?;
        return Ok((true, Some(next_due)));
    }
    conn.execute("UPDATE reminders SET done = 1 WHERE id = ?1", params![id])
        .map_err(|e| format!("完成提醒失败：{e}"))?;
    Ok((false, None))
}

/// Takes the reminders that are due (marking non-recurring done and rotating recurring ones)
/// and drops the long-missed ones.
fn take_due(conn: &Connection, now: i64) -> Result<Vec<Reminder>, String> {
    let due: Vec<Reminder> = pending(conn)?.into_iter().filter(|r| r.due_at <= now).collect();
    for r in &due {
        if let Some(ref rep) = r.repeat {
            let mut next_due = next_repeat_due(r.due_at, rep);
            while next_due <= now {
                next_due = next_repeat_due(next_due, rep);
            }
            conn.execute("UPDATE reminders SET due_at = ?1 WHERE id = ?2", params![next_due, r.id])
                .map_err(|e| e.to_string())?;
        } else {
            conn.execute("UPDATE reminders SET done = 1 WHERE id = ?1", [&r.id])
                .map_err(|e| e.to_string())?;
        }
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
    announce(app, &phrase, r.session_id.as_deref());
}

/// Says `phrase` at the corner orb, with a chime unless sounds are off or the orb is hidden.
pub fn announce(app: &AppHandle, phrase: &str, session_id: Option<&str>) {
    let chime = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        rt.config.sound_enabled && !rt.stealth_hidden && rt.auto_stealth_reason.is_none() && !rt.game_suppressed
    };
    show_hook_phrase(app, phrase.to_string(), 30);
    if chime {
        crate::win::sound::play_soft_chime();
    }
    let _ = app.emit("glimpse://reminder", serde_json::json!({ "text": phrase, "session_id": session_id }));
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
        assert_eq!(parse_when("半小时后", now).unwrap(), at("2026-11-27 15:30"));
        assert_eq!(parse_when("今晚8点半", now).unwrap(), at("2026-11-27 20:30"));
        assert_eq!(parse_when("明早", now).unwrap(), at("2026-11-28 09:00"));
        assert!(parse_when("下周", now).is_err());
        assert_eq!(describe(at("2026-11-28 09:05"), now), "明天 09:05");
    }

    #[test]
    fn a_weekday_said_on_that_day_is_today_until_its_time_passes() {
        // 2026-11-27 is a Friday.
        let now = at("2026-11-27 15:00");
        assert_eq!(parse_when("周五 17:00", now).unwrap(), at("2026-11-27 17:00"));
        assert_eq!(parse_when("星期五下午5点", now).unwrap(), at("2026-11-27 17:00"));
        assert_eq!(parse_when("周五 9:00", now).unwrap(), at("2026-12-04 09:00"));
        assert_eq!(parse_when("下周五 17:00", now).unwrap(), at("2026-12-04 17:00"));
        assert_eq!(parse_when("周一 09:30", now).unwrap(), at("2026-11-30 09:30"));
    }

    #[test]
    fn recurring_reminder_rotates_on_complete() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        let (id, _) = add_with_repeat(&conn, "+1h", "站会", None, Some("daily")).unwrap();
        let first_due = pending(&conn).unwrap()[0].due_at;
        let (rotated, next_due) = complete(&conn, &id).unwrap();
        assert!(rotated);
        assert!(next_due.unwrap() > first_due);
        assert_eq!(pending(&conn).unwrap().len(), 1);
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
