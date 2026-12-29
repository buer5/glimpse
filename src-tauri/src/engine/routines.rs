//! Routines: prompts the user scheduled, run on their own when they fall due. A run is one chat
//! turn in a conversation of its own with nobody watching: lookups and additions happen, changes
//! wait there as cards, and the orb says what came of it. A run with nothing to tell leaves no
//! conversation behind. A `watch` routine has no time: it runs when new documents land in its
//! folder, with their text attached. A long report is also kept in Make as a finished piece.

use crate::commands::resolve_model_and_key;
use crate::engine::agent::ToolCard;
use crate::engine::agent_tools::attach_linked_pages;
use crate::engine::assistant::Surface;
use crate::engine::chat_turn::{self, Turn};
use crate::engine::connectors::{is_connected, Toolset};
use crate::engine::notify::Topic;
use crate::engine::reminders::{announce, parse_when};
use crate::llm::prompts::{build_chat_prompt, now_line, strip_silent_lines, ROUTINE_RULE, SILENT_SENTINEL};
use crate::llm::provider::ChatMessageInput;
use crate::llm::quota::{is_quota_exceeded, record_usage};
use crate::state::{set_unread_session, AppState, VisualState};
use crate::storage::db::get_today_usage;
use crate::storage::history::{append_message, create_session_with_message, delete_session, get_session_messages, ORIGIN_AUTO};
use crate::storage::memory::list_memories;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike, Weekday};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;
use tauri::{AppHandle, Manager};
use uuid::Uuid;

const CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(20);
const RUN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15 * 60);
/// Seconds to wait before starting over when a run failed before it did anything, as happens
/// right after waking up, when there is no network yet.
const RETRY_AFTER: [u64; 3] = [60, 300, 900];
/// An hourly routine pauses once nobody has touched the computer for this long.
const AWAY_MS: u64 = 30 * 60 * 1000;
/// What of the last result the next run gets to see.
const LAST_RESULT_CHARS: usize = 2000;
const HEADLINE_CHARS: usize = 24;
const NAME_CHARS: usize = 20;
const MINUTE: &str = "%Y-%m-%d %H:%M";
/// `next_at` of a `watch` routine that is switched on: it has no time of its own.
pub const WATCHING: i64 = 253_402_300_799;
/// A file this new may still be downloading or copying.
const SETTLE_SECS: i64 = 10;
const FILES_PER_RUN: usize = 5;
const FILE_CHARS: usize = 6000;
/// A report at least this long is also kept in Make.
const MAKE_MIN_CHARS: usize = 600;

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS routines (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            prompt TEXT NOT NULL,
            start TEXT NOT NULL,
            repeat TEXT,
            next_at INTEGER,
            last_run_at INTEGER,
            last_note TEXT,
            last_failed INTEGER NOT NULL DEFAULT 0,
            last_session_id TEXT,
            last_result TEXT,
            last_result_at INTEGER,
            created_at INTEGER NOT NULL,
            folder TEXT,
            folder_seen INTEGER,
            bot_id TEXT,
            watch_url TEXT,
            watch_hash TEXT
        );",
    )
    .map_err(|e| format!("Failed to create routines table: {e}"))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Routine {
    pub id: String,
    pub name: String,
    /// What to do, in the user's words.
    pub prompt: String,
    /// The first run in local time, `YYYY-MM-DD HH:MM`; repeats keep its time, weekday or day.
    pub start: String,
    /// `hourly`, `daily`, `workdays`, `weekly`, `monthly`; `None` runs once.
    pub repeat: Option<String>,
    /// The schedule in words.
    pub when: String,
    /// Unix time of the next run; `None` while switched off.
    pub next_at: Option<i64>,
    pub running: bool,
    pub last_run_at: Option<i64>,
    /// What came of the last run, in a few words.
    pub last_note: Option<String>,
    pub last_failed: bool,
    /// The conversation that holds the last result.
    pub last_session_id: Option<String>,
    /// The folder a `watch` routine keeps an eye on.
    pub folder: Option<String>,
    /// The colleague that runs it, in its own role.
    pub bot_id: Option<String>,
    /// Optional webpage URL to monitor for content changes before invoking the model.
    pub watch_url: Option<String>,
}

/// What an edit sets; `None` leaves a field as it is.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RoutineFields {
    pub name: Option<String>,
    pub prompt: Option<String>,
    /// The first run, in any form `reminders::parse_when` reads.
    pub at: Option<String>,
    /// `none` runs once.
    pub repeat: Option<String>,
    /// The folder a `watch` routine keeps an eye on.
    pub folder: Option<String>,
    /// The colleague that runs it; empty hands it back to Glimpse.
    #[serde(default)]
    pub bot_id: Option<String>,
    /// Webpage URL to monitor; empty clears it.
    #[serde(default)]
    pub watch_url: Option<String>,
}

fn given(text: &Option<String>) -> Option<&str> {
    text.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn normalize_repeat(raw: &str) -> Result<Option<String>, String> {
    let repeat = match raw.trim().to_ascii_lowercase().as_str() {
        "" | "none" | "once" | "不重复" | "一次" => return Ok(None),
        "hourly" | "每小时" => "hourly",
        "daily" | "每天" | "每日" => "daily",
        "workdays" | "workday" | "weekdays" | "工作日" => "workdays",
        "weekends" | "weekend" | "周末" => "weekends",
        "watch" | "有新文件时" | "新文件" => "watch",
        "weekly" | "每周" => "weekly",
        "monthly" | "每月" => "monthly",
        other => {
            return Err(format!("例行任务不能按「{other}」重复，可用：none / hourly / daily / workdays / weekends / weekly / monthly / watch"))
        }
    };
    Ok(Some(repeat.into()))
}

fn is_weekend(day: NaiveDate) -> bool {
    matches!(day.weekday(), Weekday::Sat | Weekday::Sun)
}

/// The first time after `after` the schedule comes up; `None` when it was to run once and did.
fn next_after(start: NaiveDateTime, repeat: Option<&str>, after: NaiveDateTime) -> Option<NaiveDateTime> {
    let starts_off_day = match repeat {
        Some("workdays") => is_weekend(start.date()),
        Some("weekends") => !is_weekend(start.date()),
        _ => false,
    };
    if start > after && !starts_off_day {
        return Some(start);
    }
    let repeat = repeat?;
    if repeat == "hourly" {
        return Some(start + Duration::hours((after - start).num_hours() + 1));
    }
    let from = after.date().max(start.date());
    from.iter_days()
        .filter(|day| match repeat {
            "daily" => true,
            "workdays" => !is_weekend(*day),
            "weekends" => is_weekend(*day),
            "weekly" => (*day - start.date()).num_days() % 7 == 0,
            // The 31st is the last day of a shorter month.
            _ => day.day() == start.day() || (day.day() < start.day() && (*day + Duration::days(1)).day() == 1),
        })
        .map(|day| day.and_time(start.time()))
        .find(|t| *t > after)
}

/// Unix time of a local time; one that a clock change skips counts as an hour later.
fn unix(t: NaiveDateTime) -> i64 {
    let zoned = |t: NaiveDateTime| Local.from_local_datetime(&t).earliest();
    zoned(t).or_else(|| zoned(t + Duration::hours(1))).map_or_else(|| t.and_utc().timestamp(), |t| t.timestamp())
}

fn local(unix: i64) -> NaiveDateTime {
    DateTime::from_timestamp(unix, 0).unwrap_or_default().with_timezone(&Local).naive_local()
}

fn read_start(text: &str) -> Result<NaiveDateTime, String> {
    NaiveDateTime::parse_from_str(text, MINUTE).map_err(|_| format!("读不懂例行任务的时间：{text}"))
}

/// `工作日 08:30`, `每周五 17:00`, `每月 15 号 09:00`.
fn describe(start: NaiveDateTime, repeat: Option<&str>) -> String {
    const WEEKDAYS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];
    let time = start.format("%H:%M");
    match repeat {
        None => start.format("%m-%d %H:%M").to_string(),
        Some("hourly") if start.minute() == 0 => "每小时整点".into(),
        Some("hourly") => format!("每小时第 {} 分", start.minute()),
        Some("daily") => format!("每天 {time}"),
        Some("workdays") => format!("工作日 {time}"),
        Some("weekends") => format!("周末 {time}"),
        Some("watch") => "有新文件时".into(),
        Some("weekly") => format!("每周{} {time}", WEEKDAYS[start.weekday().num_days_from_monday() as usize]),
        Some(_) => format!("每月 {} 号 {time}", start.day()),
    }
}

const COLUMNS: &str =
    "id, name, prompt, start, repeat, next_at, last_run_at, last_note, last_failed, last_session_id, folder, bot_id, watch_url";

/// The schedule in words; a `watch` routine names its folder, a webpage watch names its host.
fn when_of(start: NaiveDateTime, repeat: Option<&str>, folder: Option<&str>, watch_url: Option<&str>) -> String {
    if let (Some("watch"), Some(folder)) = (repeat, folder) {
        return format!("{} 有新文件时", folder_name(folder));
    }
    let base = describe(start, repeat);
    match watch_url {
        Some(url) => format!("{base} · 盯梢 {}", watch_host(url)),
        None => base,
    }
}

fn watch_host(url: &str) -> String {
    let trimmed = url.trim_start_matches("https://").trim_start_matches("http://");
    let host = trimmed.split('/').next().unwrap_or(url).trim_start_matches("www.");
    if host.is_empty() { url.to_string() } else { host.to_string() }
}

fn watched_url(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.starts_with("http://") || s.starts_with("https://") {
        if s.len() <= 10 || s.contains(char::is_whitespace) {
            return Err(format!("盯梢网址格式不对：{s}"));
        }
        return Ok(s.to_string());
    }
    if !s.contains(char::is_whitespace) && s.contains('.') {
        return Ok(format!("https://{s}"));
    }
    Err(format!("盯梢网址需要是有效的 http:// 或 https:// 链接：{s}"))
}

/// Stable FNV-1a 64-bit digest over whitespace-normalized text so layout spacing jitter does not
/// trigger false change alerts.
fn web_watch_hash(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for word in text.split_whitespace() {
        for &b in word.as_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= b' ' as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn folder_name(folder: &str) -> &str {
    Path::new(folder).file_name().and_then(|n| n.to_str()).unwrap_or(folder)
}

fn watched_folder(path: &str) -> Result<String, String> {
    let path = path.trim();
    if !Path::new(path).is_dir() {
        return Err(format!("找不到这个文件夹：{path}"));
    }
    Ok(path.to_string())
}

fn read(r: &Row<'_>) -> rusqlite::Result<Routine> {
    let id: String = r.get(0)?;
    let start: String = r.get(3)?;
    let repeat: Option<String> = r.get(4)?;
    let folder: Option<String> = r.get(10)?;
    let watch_url: Option<String> = r.get(12)?;
    Ok(Routine {
        when: read_start(&start).map(|s| when_of(s, repeat.as_deref(), folder.as_deref(), watch_url.as_deref())).unwrap_or_default(),
        running: RUNNING.lock().unwrap().contains(&id),
        id,
        name: r.get(1)?,
        prompt: r.get(2)?,
        start,
        repeat,
        next_at: r.get(5)?,
        last_run_at: r.get(6)?,
        last_note: r.get(7)?,
        last_failed: r.get(8)?,
        last_session_id: r.get(9)?,
        folder,
        bot_id: r.get(11)?,
        watch_url,
    })
}

/// The routines, next to run first and the switched-off ones last.
pub fn list(conn: &Connection) -> Result<Vec<Routine>, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT {COLUMNS} FROM routines ORDER BY next_at IS NULL, next_at, created_at"))
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], read).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取例行任务失败：{e}"))
}

fn find(conn: &Connection, id: &str) -> Result<Option<Routine>, String> {
    conn.query_row(&format!("SELECT {COLUMNS} FROM routines WHERE id = ?1"), [id], read)
        .optional()
        .map_err(|e| format!("读取例行任务失败：{e}"))
}

pub fn get(conn: &Connection, id: &str) -> Result<Routine, String> {
    find(conn, id)?.ok_or_else(|| "这个例行任务已经不在了".to_string())
}

/// When a schedule next runs, for one that is being set or switched on.
fn upcoming(start: NaiveDateTime, repeat: Option<&str>, now: DateTime<Local>) -> Result<i64, String> {
    if repeat == Some("watch") {
        return Ok(WATCHING);
    }
    next_after(start, repeat, now.naive_local())
        .map(unix)
        .ok_or_else(|| format!("{} 已经过去了，换一个之后的时间", start.format("%m-%d %H:%M")))
}

pub fn add(conn: &Connection, fields: &RoutineFields, now: DateTime<Local>) -> Result<Routine, String> {
    let prompt = given(&fields.prompt).ok_or("要写清每次做什么")?;
    let repeat = normalize_repeat(fields.repeat.as_deref().unwrap_or("daily"))?;
    let start = match given(&fields.at) {
        Some(at) => parse_when(at, now)?.naive_local(),
        None if repeat.as_deref() == Some("hourly") => now.date_naive().and_hms_opt(now.hour(), 0, 0).expect("a full hour"),
        None if repeat.as_deref() == Some("watch") => now.naive_local(),
        None => return Err("要写明几点运行".into()),
    };
    let folder = given(&fields.folder).map(watched_folder).transpose()?;
    if repeat.as_deref() == Some("watch") && folder.is_none() {
        return Err("要选一个盯着的文件夹".into());
    }
    let watch_url = given(&fields.watch_url).map(watched_url).transpose()?;
    let next_at = upcoming(start, repeat.as_deref(), now)?;
    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO routines(id, name, prompt, start, repeat, next_at, created_at, folder, bot_id, watch_url) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![id, short_name(given(&fields.name).unwrap_or(prompt)), prompt, start.format(MINUTE).to_string(), repeat, next_at, now.timestamp(), folder, given(&fields.bot_id), watch_url],
    )
    .map_err(|e| format!("保存例行任务失败：{e}"))?;
    get(conn, &id)
}

fn short_name(text: &str) -> String {
    text.lines().next().unwrap_or_default().trim().chars().take(NAME_CHARS).collect()
}

/// `routine` with the edit applied. A schedule that changed is switched on.
pub fn changed(routine: &Routine, fields: &RoutineFields, now: DateTime<Local>) -> Result<Routine, String> {
    let mut next = routine.clone();
    if let Some(name) = given(&fields.name) {
        next.name = short_name(name);
    }
    if let Some(prompt) = given(&fields.prompt) {
        next.prompt = prompt.to_string();
    }
    if let Some(at) = given(&fields.at) {
        next.start = parse_when(at, now)?.naive_local().format(MINUTE).to_string();
    }
    if let Some(repeat) = &fields.repeat {
        next.repeat = normalize_repeat(repeat)?;
    }
    if let Some(folder) = given(&fields.folder) {
        next.folder = Some(watched_folder(folder)?);
    }
    if let Some(bot) = &fields.bot_id {
        next.bot_id = given(&Some(bot.clone())).map(str::to_string);
    }
    if let Some(url) = &fields.watch_url {
        next.watch_url = given(&Some(url.clone())).map(watched_url).transpose()?;
    }
    if next.repeat.as_deref() == Some("watch") && next.folder.is_none() {
        return Err("要选一个盯着的文件夹".into());
    }
    let start = read_start(&next.start)?;
    if (&next.start, &next.repeat) != (&routine.start, &routine.repeat) {
        next.next_at = Some(upcoming(start, next.repeat.as_deref(), now)?);
    }
    next.when = when_of(start, next.repeat.as_deref(), next.folder.as_deref(), next.watch_url.as_deref());
    Ok(next)
}

pub fn update(conn: &Connection, id: &str, fields: &RoutineFields, now: DateTime<Local>) -> Result<Routine, String> {
    let next = changed(&get(conn, id)?, fields, now)?;
    // Another folder or watched webpage starts fresh from what is there now.
    conn.execute(
        "UPDATE routines SET name = ?2, prompt = ?3, start = ?4, repeat = ?5, next_at = ?6,
            folder_seen = CASE WHEN folder IS ?7 THEN folder_seen END, folder = ?7, bot_id = ?8,
            watch_hash = CASE WHEN watch_url IS ?9 THEN watch_hash END, watch_url = ?9
         WHERE id = ?1",
        params![id, next.name, next.prompt, next.start, next.repeat, next.next_at, next.folder, next.bot_id, next.watch_url],
    )
    .map_err(|e| format!("保存例行任务失败：{e}"))?;
    get(conn, id)
}

pub fn set_enabled(conn: &Connection, id: &str, on: bool, now: DateTime<Local>) -> Result<Routine, String> {
    let routine = get(conn, id)?;
    let next_at = match on {
        true => Some(upcoming(read_start(&routine.start)?, routine.repeat.as_deref(), now)?),
        false => None,
    };
    // Files that arrived while it was off are left alone.
    conn.execute(
        "UPDATE routines SET next_at = ?2, folder_seen = CASE WHEN ?3 THEN NULL ELSE folder_seen END WHERE id = ?1",
        params![id, next_at, on],
    )
    .map_err(|e| format!("保存例行任务失败：{e}"))?;
    get(conn, id)
}

pub fn delete(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM routines WHERE id = ?1", [id])
        .map(|_| ())
        .map_err(|e| format!("删除例行任务失败：{e}"))
}

/// Takes the routines to run now, each moved on to its next time first. A run missed while the
/// computer was off is made up for as long as it is closer to its own time than to the next one.
fn take_due(conn: &Connection, now: DateTime<Local>, away: bool) -> Result<Vec<String>, String> {
    let mut due = Vec::new();
    for r in list(conn)? {
        let Some(at) = r.next_at.filter(|at| *at <= now.timestamp()) else { continue };
        let start = read_start(&r.start)?;
        let next_from = |t: NaiveDateTime| next_after(start, r.repeat.as_deref(), t);
        let here = now.naive_local();
        let mut missed = local(at);
        let mut next = next_from(missed);
        while let Some(t) = next.filter(|t| *t <= here) {
            missed = t;
            next = next_from(t);
        }
        conn.execute("UPDATE routines SET next_at = ?2 WHERE id = ?1", params![r.id, next.map(unix)])
            .map_err(|e| format!("保存例行任务失败：{e}"))?;
        let timely = next.is_none_or(|next| here - missed <= next - here);
        let nobody_there = away && r.repeat.as_deref() == Some("hourly");
        if timely && !nobody_there {
            due.push(r.id);
        }
    }
    Ok(due)
}

/// When a file came into the folder: the later of when it was made there and last written, as a
/// copied file keeps an old write time.
fn arrived_at(meta: &std::fs::Metadata) -> i64 {
    let secs = |t: std::io::Result<SystemTime>| {
        t.ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
    };
    secs(meta.created()).max(secs(meta.modified()))
}

/// The readable documents directly in `folder` that arrived after `after` and settled by `until`,
/// oldest first.
fn arrivals(folder: &Path, after: i64, until: i64) -> Vec<(i64, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<(i64, PathBuf)> = entries
        .flatten()
        .filter(|e| crate::storage::knowledge::is_supported(&e.path()))
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(|m| m.is_file())?;
            Some((arrived_at(&meta), e.path()))
        })
        .filter(|(at, _)| *at > after && *at <= until)
        .collect();
    found.sort();
    found
}

/// The `watch` routines with new documents in their folder, and the documents. A folder seen for
/// the first time only marks what is there now.
fn take_arrivals(conn: &Connection, now: i64) -> Result<Vec<(String, Vec<PathBuf>)>, String> {
    let mut due = Vec::new();
    for r in list(conn)? {
        let Some(folder) = r.folder.as_deref() else { continue };
        if r.repeat.as_deref() != Some("watch") || r.next_at.is_none() || r.running {
            continue;
        }
        let seen: Option<i64> = conn
            .query_row("SELECT folder_seen FROM routines WHERE id = ?1", [&r.id], |row| row.get(0))
            .map_err(|e| format!("读取例行任务失败：{e}"))?;
        let mark = |at: i64| {
            conn.execute("UPDATE routines SET folder_seen = ?2 WHERE id = ?1", params![r.id, at])
                .map_err(|e| format!("保存例行任务失败：{e}"))
        };
        let Some(seen) = seen else {
            mark(now)?;
            continue;
        };
        let files = arrivals(Path::new(folder), seen, now - SETTLE_SECS);
        let Some((newest, _)) = files.last() else { continue };
        mark(*newest)?;
        due.push((r.id, files.into_iter().map(|(_, p)| p).collect()));
    }
    Ok(due)
}

/// Documents waiting for their routine's next run.
static ARRIVED: Mutex<Vec<(String, Vec<PathBuf>)>> = Mutex::new(Vec::new());

fn take_arrived(id: &str) -> Vec<PathBuf> {
    let mut arrived = ARRIVED.lock().unwrap();
    let (mine, rest): (Vec<_>, Vec<_>) = arrived.drain(..).partition(|(r, _)| r == id);
    *arrived = rest;
    mine.into_iter().flat_map(|(_, files)| files).collect()
}

/// The documents' text for the request.
fn files_text(files: &[PathBuf]) -> String {
    if files.is_empty() {
        return String::new();
    }
    let mut text = String::from("文件夹里新来了这些文件：\n<new_files>\n");
    for path in files.iter().take(FILES_PER_RUN) {
        let content = match crate::storage::knowledge::extract_text(path) {
            Ok(Some(t)) if !t.trim().is_empty() => t.chars().take(FILE_CHARS).collect(),
            Ok(_) => "（读不出文字，可能是扫描件）".to_string(),
            Err(e) => format!("（读不出来：{e}）"),
        };
        text.push_str(&format!("<file path=\"{}\">\n{}\n</file>\n", path.display(), content.trim()));
    }
    if files.len() > FILES_PER_RUN {
        text.push_str(&format!("另有 {} 个文件没有附上。\n", files.len() - FILES_PER_RUN));
    }
    text + "</new_files>"
}

static RUNNING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Marks a routine as running for as long as it is held.
struct Claim(String);

impl Claim {
    fn new(id: &str) -> Option<Self> {
        let mut running = RUNNING.lock().unwrap();
        if running.iter().any(|r| r == id) {
            return None;
        }
        running.push(id.to_string());
        Some(Self(id.to_string()))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        RUNNING.lock().unwrap().retain(|r| *r != self.0);
    }
}

/// Runs the routines as they fall due.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(CHECK_EVERY).await;
            let away = crate::win::input_monitor::get_system_idle_ms() >= AWAY_MS;
            let st = app.state::<AppState>();
            let (due, arrived) = {
                let conn = st.db.lock().unwrap();
                (take_due(&conn, Local::now(), away), take_arrivals(&conn, Local::now().timestamp()))
            };
            match arrived {
                Ok(arrived) => {
                    for (id, files) in arrived {
                        ARRIVED.lock().unwrap().push((id.clone(), files));
                        let _ = start(&app, &id, false);
                    }
                }
                Err(e) => crate::storage::logs::append("app", &format!("routines: {e}")),
            }
            match due {
                Ok(due) => {
                    for id in due {
                        // One still busy with its last run skips this one.
                        let _ = start(&app, &id, false);
                    }
                }
                Err(e) => crate::storage::logs::append("app", &format!("routines: {e}")),
            }
        }
    });
}

/// Starts a run in the background. `asked`: the user wants it now, and hears at once when it fails.
pub fn start(app: &AppHandle, id: &str, asked: bool) -> Result<(), String> {
    let claim = Claim::new(id).ok_or("这个例行任务正在运行")?;
    let app = app.clone();
    show_changes(&app);
    tauri::async_runtime::spawn(async move {
        run(&app, &claim.0, asked).await;
        drop(claim);
        show_changes(&app);
    });
    Ok(())
}

fn show_changes(app: &AppHandle) {
    let _ = crate::events::life_updated(&app);
}

enum Outcome {
    Report { session: String, headline: String, body: String },
    /// Nothing to tell this time.
    Quiet,
    Failed {
        why: String,
        /// Holds what was done before it failed.
        session: Option<String>,
    },
}

async fn run(app: &AppHandle, id: &str, asked: bool) {
    let mut waits = RETRY_AFTER.iter();
    let mut files = take_arrived(id);
    loop {
        let found = find(&app.state::<AppState>().db.lock().unwrap(), id);
        // Deleted while it waited for its turn.
        let Ok(Some(routine)) = found else { return };
        // A watch routine run by hand tries itself on the newest documents already there.
        if let (true, true, Some(folder)) = (files.is_empty() && asked, routine.repeat.as_deref() == Some("watch"), &routine.folder) {
            let all = arrivals(Path::new(folder), 0, Local::now().timestamp());
            files = all.into_iter().rev().take(3).map(|(_, p)| p).collect();
        }
        let outcome = match attempt(app, &routine, asked, &files).await {
            Ok(outcome) => outcome,
            Err(why) => match waits.next().filter(|_| !asked) {
                Some(secs) => {
                    tokio::time::sleep(std::time::Duration::from_secs(*secs)).await;
                    continue;
                }
                None => Outcome::Failed { why, session: None },
            },
        };
        return finish(app, &routine, outcome);
    }
}

/// One run from the start. `Err` when the model could not be reached before anything was done,
/// so that the run can start over later.
async fn attempt(app: &AppHandle, routine: &Routine, asked: bool, files: &[PathBuf]) -> Result<Outcome, String> {
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turn = ONE_AT_A_TIME.lock().await;
    let st = app.state::<AppState>();
    let mut watched_block = String::new();
    if let Some(url) = routine.watch_url.as_deref() {
        let fetched = crate::engine::agent_tools::web_fetch(&crate::engine::agent_tools::fetch_client(), url).await?;
        let hash = web_watch_hash(&fetched);
        let prev_hash: Option<String> = {
            let conn = st.db.lock().unwrap();
            let prev: Option<String> = conn
                .query_row("SELECT watch_hash FROM routines WHERE id = ?1", [&routine.id], |row| row.get(0))
                .optional()
                .map_err(|e| format!("读取例行任务失败：{e}"))?
                .flatten();
            if prev.as_deref() != Some(hash.as_str()) {
                let _ = conn.execute("UPDATE routines SET watch_hash = ?2 WHERE id = ?1", params![routine.id, hash]);
            }
            prev
        };
        if !asked && (prev_hash.is_none() || prev_hash.as_deref() == Some(hash.as_str())) {
            // Baseline snapshot or unchanged page: stay silent without spending LLM tokens.
            return Ok(Outcome::Quiet);
        }
        let clipped: String = fetched.chars().take(8000).collect();
        let state_label = if prev_hash.is_some() { "网页内容已发生变化" } else { "首次手动检查" };
        watched_block = format!(
            "盯梢网页状态：{state_label}\n<watched_page url=\"{url}\">\n{}\n</watched_page>",
            clipped.trim()
        );
    }
    let (cfg, model, api_key) = match resolve_model_and_key(&st) {
        Ok(resolved) => resolved,
        Err(why) => return Ok(Outcome::Failed { why, session: None }),
    };
    let (session, system, connected, request) = {
        let conn = st.db.lock().unwrap();
        let spent = is_quota_exceeded(&get_today_usage(&conn)?, cfg.daily_token_limit, cfg.daily_call_limit);
        if spent && cfg.auto_downgrade_on_limit && !asked {
            return Ok(Outcome::Failed { why: "今天的额度用完了".into(), session: None });
        }
        let connected = Toolset::load(&conn)?.scoped(&format!("routine:{}", routine.id));
        let memories = list_memories(&conn, None)?;
        let mut system = build_chat_prompt(&memories, &routine.prompt, &connected.prompt()) + ROUTINE_RULE;
        // A routine a colleague owns runs in that colleague's role.
        if let Some(bot_id) = &routine.bot_id {
            if let Ok(bot) = crate::storage::bots::get(&conn, bot_id) {
                system = format!("{system}\n{}", crate::storage::bots::role_text(&bot, &[], &crate::storage::bots::At::Routine));
            }
        }
        let mut attachments = files_text(files);
        if !watched_block.is_empty() {
            if !attachments.is_empty() {
                attachments.push_str("\n\n");
            }
            attachments.push_str(&watched_block);
        }
        let request = request_text(routine, last_result(&conn, &routine.id)?, &attachments);
        let now = Local::now().timestamp();
        let session =
            create_session_with_message(&conn, &routine.name, "杂活", "Glimpse", ORIGIN_AUTO, "user", &routine.prompt, now)?;
        (session, system, connected, request)
    };
    let _speaks = routine.bot_id.as_deref().map(|bot| crate::engine::team::speak_as(&session, bot));
    let mut messages = vec![ChatMessageInput { role: "user".into(), content: request, image: None }];
    attach_linked_pages(&mut messages).await;
    let turn = Turn {
        app,
        cfg: &cfg,
        api_key: &api_key,
        model: &model,
        system: &system,
        session_id: &session,
        request_id: &session,
        screen_hwnd: None,
        web: true,
        surface: Surface::Routine,
        announce: false,
        keep_last: Vec::new(),
        connected,
    };
    let reply = match tokio::time::timeout(RUN_TIMEOUT, chat_turn::run(turn, messages, |_| {})).await {
        Ok(reply) => reply,
        Err(_) => Err(format!("{} 分钟没有做完，已停止", RUN_TIMEOUT.as_secs() / 60)),
    };
    let conn = st.db.lock().unwrap();
    let text = match reply {
        Ok(reply) => {
            let _ = record_usage(&conn, &reply.usage, false, crate::storage::ledger::Origin { source: crate::storage::ledger::source::ROUTINE, session_id: Some(&session) });
            reply.text
        }
        Err(why) => {
            if get_session_messages(&conn, &session)?.len() <= 1 {
                delete_session(&conn, &session)?;
                return Err(why);
            }
            append_message(&conn, &session, "assistant", &format!("这次没有做完：{why}"))?;
            return Ok(Outcome::Failed { why, session: Some(session) });
        }
    };
    match read_report(&text) {
        Some((headline, body)) => {
            append_message(&conn, &session, "assistant", &body)?;
            if body.chars().count() >= MAKE_MIN_CHARS {
                let title = format!("{} · {headline}", routine.name);
                let now = Local::now().timestamp();
                crate::storage::artifacts::add(&conn, &title, &body, Some(&routine.id), Some(&session), now)?;
            }
            Ok(Outcome::Report { session, headline, body })
        }
        None => {
            if !left_traces(&conn, &session)? {
                delete_session(&conn, &session)?;
            }
            Ok(Outcome::Quiet)
        }
    }
}

/// What the routine last reported, and when.
fn last_result(conn: &Connection, id: &str) -> Result<Option<(i64, String)>, String> {
    conn.query_row(
        "SELECT last_result_at, last_result FROM routines WHERE id = ?1 AND last_result IS NOT NULL",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(|e| format!("读取例行任务失败：{e}"))
}

/// What the model is asked: the routine, what it said last time, the documents that came in and
/// the time now.
fn request_text(routine: &Routine, last_result: Option<(i64, String)>, files: &str) -> String {
    let mut text = routine.prompt.clone();
    if !files.is_empty() {
        text.push_str(&format!("\n\n{files}"));
    }
    if let Some((at, result)) = last_result {
        text.push_str(&format!("\n\n<last_result at=\"{}\">\n{result}\n</last_result>", local(at).format(MINUTE)));
    }
    format!("{text}\n\n{}", now_line())
}

/// The headline and text of a run's reply; `None` when it has nothing to tell.
fn read_report(reply: &str) -> Option<(String, String)> {
    let text = strip_silent_lines(reply);
    // A model that adds why it stays silent still means silence; one that wrote a report does not.
    if text.contains(SILENT_SENTINEL) && text.replace(SILENT_SENTINEL, "").trim().chars().count() < 80 {
        return None;
    }
    let text = text.replace(SILENT_SENTINEL, "");
    let text = text.trim();
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let headline = first.trim().trim_matches(['`', '*']).strip_prefix("HOOK").and_then(|h| h.strip_prefix([':', '：']));
    let (headline, body) = match headline {
        Some(h) if !rest.trim().is_empty() => (h, rest.trim()),
        Some(h) => (h, h.trim()),
        None => ("", text),
    };
    let headline: String = headline.trim().trim_matches(['`', '*']).chars().take(HEADLINE_CHARS).collect();
    Some((if headline.is_empty() { "有结果了".into() } else { headline }, body.to_string()))
}

/// Whether the run added something, left a change to confirm or used a connected service, which
/// the user should be able to look up.
fn left_traces(conn: &Connection, session: &str) -> Result<bool, String> {
    Ok(get_session_messages(conn, session)?
        .iter()
        .filter(|m| m.role == "tool")
        .filter_map(|m| serde_json::from_str::<ToolCard>(&m.content).ok())
        .any(|card| card.undo.is_some() || card.confirm.is_some() || is_connected(&card.tool)))
}

/// Notes how the run went and tells the user, unless it has nothing to tell.
fn finish(app: &AppHandle, routine: &Routine, outcome: Outcome) {
    let st = app.state::<AppState>();
    let saved = {
        let conn = st.db.lock().unwrap();
        record(&conn, &routine.id, &outcome, Local::now().timestamp())
    };
    if let Err(e) = saved {
        crate::storage::logs::append("app", &format!("routines: {e}"));
    }
    let (session, title, body) = match outcome {
        Outcome::Quiet => return,
        Outcome::Report { session, headline, .. } => (Some(session), routine.name.clone(), headline),
        Outcome::Failed { why, session } => {
            let why: String = why.lines().next().unwrap_or_default().chars().take(HEADLINE_CHARS).collect();
            (session, format!("{} 没有完成", routine.name), why)
        }
    };
    if let Some(session) = &session {
        let mut rt = st.runtime.lock().unwrap();
        set_unread_session(&mut rt, session.clone(), &routine.name);
        if !rt.panel_open {
            rt.visual_state = VisualState::UnreadResult;
        }
    }
    announce(app, Topic::Routine, &title, &body, session.as_deref());
}

fn record(conn: &Connection, id: &str, outcome: &Outcome, now: i64) -> Result<(), String> {
    let (note, failed, session, result) = match outcome {
        Outcome::Report { session, headline, body } => {
            let result: String = body.chars().take(LAST_RESULT_CHARS).collect();
            (headline.as_str(), false, Some(session), Some(result))
        }
        Outcome::Quiet => ("没有新情况", false, None, None),
        Outcome::Failed { why, session } => (why.as_str(), true, session.as_ref(), None),
    };
    conn.execute(
        "UPDATE routines SET last_run_at = ?2, last_note = ?3, last_failed = ?4,
            last_session_id = COALESCE(?5, last_session_id), last_result = COALESCE(?6, last_result),
            last_result_at = CASE WHEN ?6 IS NULL THEN last_result_at ELSE ?2 END
         WHERE id = ?1",
        params![id, now, note, failed, session, result],
    )
    .map(|_| ())
    .map_err(|e| format!("保存例行任务的结果失败：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, MINUTE).unwrap()
    }

    fn zoned(s: &str) -> DateTime<Local> {
        Local.from_local_datetime(&at(s)).unwrap()
    }

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn
    }

    fn fields(prompt: &str, at: &str, repeat: &str) -> RoutineFields {
        RoutineFields { prompt: Some(prompt.into()), at: Some(at.into()), repeat: Some(repeat.into()), ..Default::default() }
    }

    #[test]
    fn schedules_come_up_at_their_time() {
        let next = |start: &str, repeat: &str, after: &str| {
            next_after(at(start), normalize_repeat(repeat).unwrap().as_deref(), at(after)).map(|t| t.format(MINUTE).to_string())
        };
        // 2026-12-11 is a Friday.
        assert_eq!(next("2026-12-11 08:30", "daily", "2026-12-11 08:29").as_deref(), Some("2026-12-11 08:30"));
        assert_eq!(next("2026-12-11 08:30", "daily", "2026-12-11 08:30").as_deref(), Some("2026-12-12 08:30"));
        assert_eq!(next("2026-12-11 08:30", "workdays", "2026-12-11 09:00").as_deref(), Some("2026-12-14 08:30"));
        assert_eq!(next("2026-12-11 10:00", "weekends", "2026-12-11 09:00").as_deref(), Some("2026-12-12 10:00"));
        assert_eq!(next("2026-12-11 10:00", "weekends", "2026-12-13 10:00").as_deref(), Some("2026-12-19 10:00"));
        // A first run on a Saturday waits for Monday.
        assert_eq!(next("2026-12-12 08:30", "workdays", "2026-12-11 09:00").as_deref(), Some("2026-12-14 08:30"));
        assert_eq!(next("2026-12-11 17:00", "weekly", "2026-12-20 00:00").as_deref(), Some("2026-12-25 17:00"));
        assert_eq!(next("2026-12-11 09:15", "hourly", "2026-12-12 23:15").as_deref(), Some("2026-12-13 00:15"));
        assert_eq!(next("2026-12-11 09:15", "hourly", "2026-12-12 23:14").as_deref(), Some("2026-12-12 23:15"));
        assert_eq!(next("2026-12-11 09:15", "none", "2026-12-11 09:00").as_deref(), Some("2026-12-11 09:15"));
        assert_eq!(next("2026-12-11 09:15", "none", "2026-12-11 09:15"), None);
        assert!(normalize_repeat("每季度").is_err());
    }

    #[test]
    fn a_monthly_routine_keeps_its_day_after_a_short_month() {
        let start = at("2027-01-31 09:00");
        let mut runs = vec![start];
        for _ in 0..3 {
            runs.push(next_after(start, Some("monthly"), *runs.last().unwrap()).unwrap());
        }
        let days: Vec<String> = runs.iter().map(|t| t.format("%m-%d").to_string()).collect();
        assert_eq!(days, ["01-31", "02-28", "03-31", "04-30"]);
    }

    #[test]
    fn schedules_read_as_people_say_them() {
        let say = |start: &str, repeat: Option<&str>| describe(at(start), repeat);
        assert_eq!(say("2026-12-11 08:30", Some("workdays")), "工作日 08:30");
        assert_eq!(say("2026-12-11 17:00", Some("weekly")), "每周五 17:00");
        assert_eq!(say("2026-12-15 09:00", Some("monthly")), "每月 15 号 09:00");
        assert_eq!(say("2026-12-11 08:00", Some("hourly")), "每小时整点");
        assert_eq!(say("2026-12-11 08:20", Some("hourly")), "每小时第 20 分");
        assert_eq!(say("2026-12-11 08:20", None), "12-11 08:20");
    }

    #[test]
    fn routines_are_added_edited_and_switched() {
        let conn = db();
        let now = zoned("2026-12-11 07:00");
        assert!(add(&conn, &RoutineFields { prompt: Some("看邮件".into()), ..Default::default() }, now).is_err());
        assert!(add(&conn, &fields("看邮件", "2026-12-01 09:00", "none"), now).unwrap_err().contains("已经过去"));
        let r = add(&conn, &fields("查天气、日程和新闻，写成早间简报\n分三段", "08:30", "workdays"), now).unwrap();
        assert_eq!((r.name.as_str(), r.when.as_str()), ("查天气、日程和新闻，写成早间简报", "工作日 08:30"));
        assert_eq!(r.next_at, Some(zoned("2026-12-11 08:30").timestamp()));
        assert!(!r.running);

        // Renaming keeps the schedule and whether it is on.
        let off = set_enabled(&conn, &r.id, false, now).unwrap();
        assert_eq!(off.next_at, None);
        let renamed = update(&conn, &r.id, &RoutineFields { name: Some("早报".into()), ..Default::default() }, now).unwrap();
        assert_eq!((renamed.name.as_str(), renamed.next_at), ("早报", None));
        // A new schedule switches it on.
        let moved = RoutineFields { at: Some("2026-12-18 17:00".into()), repeat: Some("weekly".into()), ..Default::default() };
        let moved = update(&conn, &r.id, &moved, now).unwrap();
        assert_eq!((moved.when.as_str(), moved.next_at), ("每周五 17:00", Some(zoned("2026-12-18 17:00").timestamp())));

        let hourly = RoutineFields { prompt: Some("看看有没有新 PR".into()), repeat: Some("hourly".into()), ..Default::default() };
        let hourly = add(&conn, &hourly, zoned("2026-12-11 07:20")).unwrap();
        assert_eq!(hourly.next_at, Some(zoned("2026-12-11 08:00").timestamp()));
        assert_eq!(list(&conn).unwrap().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["看看有没有新 PR", "早报"]);
        delete(&conn, &hourly.id).unwrap();
        assert!(get(&conn, &hourly.id).is_err());
    }

    #[test]
    fn due_routines_run_once_and_move_on() {
        let conn = db();
        let now = zoned("2026-12-11 07:00");
        let daily = add(&conn, &fields("早报", "08:30", "daily"), now).unwrap();
        let once = add(&conn, &fields("查票", "20:00", "none"), now).unwrap();
        assert!(take_due(&conn, zoned("2026-12-11 08:29"), false).unwrap().is_empty());
        assert_eq!(take_due(&conn, zoned("2026-12-11 08:30"), false).unwrap(), [daily.id.clone()]);
        assert!(take_due(&conn, zoned("2026-12-11 08:31"), false).unwrap().is_empty());
        // Once is made up for however late, then it is off.
        assert_eq!(take_due(&conn, zoned("2026-12-12 07:00"), false).unwrap(), [once.id.clone()]);
        assert_eq!(get(&conn, &once.id).unwrap().next_at, None);
    }

    #[test]
    fn a_missed_run_is_made_up_for_while_it_is_the_nearest() {
        let due = |repeat: &str, at: &str, woke: &str, away: bool| {
            let conn = db();
            let r = add(&conn, &fields("x", at, repeat), zoned("2026-12-11 07:00")).unwrap();
            let due = take_due(&conn, zoned(woke), away).unwrap();
            let next = local(get(&conn, &r.id).unwrap().next_at.unwrap());
            (!due.is_empty(), next.format("%m-%d %H:%M").to_string())
        };
        // Off for three days: one run for this morning, none for the days before.
        assert_eq!(due("daily", "08:30", "2026-12-14 09:10", false), (true, "12-15 08:30".into()));
        assert_eq!(due("daily", "08:30", "2026-12-14 22:00", false), (false, "12-15 08:30".into()));
        // Friday's weekly review on Monday morning.
        assert_eq!(due("weekly", "2026-12-11 17:00", "2026-12-14 09:00", false), (true, "12-18 17:00".into()));
        assert_eq!(due("hourly", "08:00", "2026-12-11 10:20", false), (true, "12-11 11:00".into()));
        assert_eq!(due("hourly", "08:00", "2026-12-11 10:40", false), (false, "12-11 11:00".into()));
        // Nobody at the computer: the hourly check waits, the morning report is ready when they come.
        assert_eq!(due("hourly", "08:00", "2026-12-11 10:00", true), (false, "12-11 11:00".into()));
        assert!(due("daily", "08:30", "2026-12-11 08:30", true).0);
    }

    #[test]
    fn reads_the_headline_and_silence_of_a_reply() {
        let (headline, body) = read_report("HOOK:上午两个会，十点有雨\n## 今天\n- 10:00 评审").unwrap();
        assert_eq!((headline.as_str(), body.as_str()), ("上午两个会，十点有雨", "## 今天\n- 10:00 评审"));
        assert_eq!(read_report("**HOOK：有新版本**\n\n发布了 2.0\nFOLLOWUP: 怎么升级").unwrap(), ("有新版本".into(), "发布了 2.0".into()));
        assert_eq!(read_report("HOOK:都做完了").unwrap(), ("都做完了".into(), "都做完了".into()));
        assert_eq!(read_report("今天没有安排。").unwrap(), ("有结果了".into(), "今天没有安排。".into()));
        assert!(read_report("[[SILENT]]").is_none());
        assert!(read_report("没有新的 PR。\n[[SILENT]]").is_none());
        let report = format!("HOOK:三个新 PR\n{}\n[[SILENT]]", "- 修复登录页的样式问题\n".repeat(10));
        assert!(!read_report(&report).unwrap().1.contains("SILENT"));
    }

    #[test]
    fn the_next_run_sees_the_last_result() {
        let conn = db();
        let r = add(&conn, &fields("看看有没有新版本", "08:30", "daily"), zoned("2026-12-11 07:00")).unwrap();
        assert_eq!(last_result(&conn, &r.id).unwrap(), None);
        assert!(!request_text(&r, None, "").contains("last_result"));
        let ran = zoned("2026-12-11 08:31").timestamp();
        record(&conn, &r.id, &Outcome::Report { session: "s1".into(), headline: "出了 2.0".into(), body: "2.0 已发布".into() }, ran).unwrap();
        let after = get(&conn, &r.id).unwrap();
        assert_eq!((after.last_note.as_deref(), after.last_session_id.as_deref()), (Some("出了 2.0"), Some("s1")));
        // A quiet or failed run keeps what was last reported.
        record(&conn, &r.id, &Outcome::Quiet, ran + 60).unwrap();
        record(&conn, &r.id, &Outcome::Failed { why: "连接超时".into(), session: None }, ran + 120).unwrap();
        let after = get(&conn, &r.id).unwrap();
        assert_eq!((after.last_note.as_deref(), after.last_failed, after.last_session_id.as_deref()), (Some("连接超时"), true, Some("s1")));
        let text = request_text(&after, last_result(&conn, &r.id).unwrap(), "");
        assert!(text.contains("<last_result at=\"2026-12-11 08:31\">\n2.0 已发布\n</last_result>"), "{text}");
    }

    #[test]
    fn a_watch_routine_runs_on_new_documents_in_its_folder() {
        let dir = std::env::temp_dir().join(format!("glimpse-watch-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let folder = dir.to_string_lossy().to_string();
        let conn = db();
        let now = Local::now();
        let watch = RoutineFields { prompt: Some("提三条要点".into()), repeat: Some("watch".into()), ..Default::default() };
        assert!(add(&conn, &watch, now).unwrap_err().contains("文件夹"));
        let missing = RoutineFields { folder: Some(dir.join("nope").to_string_lossy().to_string()), ..watch.clone() };
        assert!(add(&conn, &missing, now).unwrap_err().contains("找不到"));
        let r = add(&conn, &RoutineFields { folder: Some(folder.clone()), ..watch }, now).unwrap();
        assert_eq!(r.next_at, Some(WATCHING));
        assert!(r.when.ends_with("有新文件时"), "{}", r.when);
        assert!(take_due(&conn, now, false).unwrap().is_empty());

        // The first look only marks what is there.
        std::fs::write(dir.join("old.txt"), "旧的").unwrap();
        let later = now.timestamp() + 60;
        assert!(take_arrivals(&conn, later).unwrap().is_empty());
        std::fs::write(dir.join("合同.md"), "押金三个月").unwrap();
        std::fs::write(dir.join("photo.png"), [0u8; 4]).unwrap();
        conn.execute("UPDATE routines SET folder_seen = ?1", [now.timestamp() - 5]).unwrap();
        let found = take_arrivals(&conn, later).unwrap();
        assert_eq!(found.len(), 1);
        let names: Vec<_> = found[0].1.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(names, ["old.txt", "合同.md"]);
        assert!(take_arrivals(&conn, later).unwrap().is_empty());
        let text = files_text(&found[0].1);
        assert!(text.contains("押金三个月") && text.contains("<new_files>"), "{text}");
        assert!(request_text(&r, None, &text).contains("押金三个月"));

        // Paused, it looks at nothing; switched back on, it starts over from what is there.
        set_enabled(&conn, &r.id, false, now).unwrap();
        assert!(take_arrivals(&conn, later).unwrap().is_empty());
        assert_eq!(set_enabled(&conn, &r.id, true, now).unwrap().next_at, Some(WATCHING));
        assert!(take_arrivals(&conn, later).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_routine_runs_one_at_a_time() {
        let claim = Claim::new("r1").unwrap();
        assert!(Claim::new("r1").is_none());
        assert!(Claim::new("r2").is_some());
        drop(claim);
        assert!(Claim::new("r1").is_some());
    }

    #[test]
    fn web_watch_validates_url_and_hashes_content() {
        let conn = db();
        let now = zoned("2026-12-11 07:00");
        assert!(add(
            &conn,
            &RoutineFields { prompt: Some("看更新".into()), repeat: Some("hourly".into()), watch_url: Some("not a url".into()), ..Default::default() },
            now,
        )
        .is_err());

        let r = add(
            &conn,
            &RoutineFields {
                name: Some("版本盯梢".into()),
                prompt: Some("网页有更新就总结给我".into()),
                repeat: Some("hourly".into()),
                watch_url: Some("github.com/tauri-apps/tauri/releases".into()),
                ..Default::default()
            },
            now,
        )
        .unwrap();
        assert_eq!(r.watch_url.as_deref(), Some("https://github.com/tauri-apps/tauri/releases"));
        assert!(r.when.contains("盯梢 github.com"), "{}", r.when);

        assert_eq!(web_watch_hash("hello   world\n\t2.0"), web_watch_hash("hello world 2.0"));
        assert_ne!(web_watch_hash("hello world 2.0"), web_watch_hash("hello world 2.1"));

        // Clearing watch_url removes it cleanly.
        let cleared = update(&conn, &r.id, &RoutineFields { watch_url: Some(String::new()), ..Default::default() }, now).unwrap();
        assert_eq!(cleared.watch_url, None);
        assert!(!cleared.when.contains("盯梢"));
    }
}
