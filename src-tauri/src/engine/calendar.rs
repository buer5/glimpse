//! The user's calendar: events kept in Glimpse, and read-only subscriptions to calendars kept
//! elsewhere (Google, Outlook, iCloud, Feishu) by their iCal address. The corner orb announces
//! events shortly before they start.

use crate::engine::ics::{self, Freq, IcsTime, RRule, When};
use crate::state::AppState;
use crate::storage::logs;
use crate::storage::search::Query;
use crate::win::crypto::{decrypt_secret, encrypt_secret};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc, Weekday};
use futures_util::StreamExt;
use reqwest::{header, StatusCode};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize, Serializer};
use std::fmt;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

const ALERT_CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(20);
const FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const MAX_FEED_BYTES: usize = 20 * 1024 * 1024;
/// An event without an end lasts this long.
const DEFAULT_LENGTH_MINUTES: i64 = 60;

const DAY: &str = "%Y-%m-%d";
const MINUTE: &str = "%Y-%m-%d %H:%M";

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS calendar_events (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            start TEXT NOT NULL,
            end TEXT NOT NULL,
            repeat TEXT,
            until TEXT,
            skipped TEXT NOT NULL DEFAULT '',
            location TEXT,
            notes TEXT,
            created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS calendar_feeds (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            host TEXT NOT NULL,
            url_encrypted TEXT NOT NULL,
            body BLOB NOT NULL,
            revision INTEGER NOT NULL DEFAULT 0,
            etag TEXT,
            last_modified TEXT,
            checked_at INTEGER NOT NULL,
            error TEXT,
            added_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS calendar_alerts (
            key TEXT PRIMARY KEY,
            start_at INTEGER NOT NULL
        );",
    )
    .map_err(|e| format!("Failed to create calendar tables: {e}"))
}

/// When an event starts or ends: a local time, written `2026-12-08 15:00`, or a whole day, written
/// `2026-12-08`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    Day(NaiveDate),
    At(NaiveDateTime),
}

impl Moment {
    pub fn read(text: &str) -> Result<Self, String> {
        let text = text.trim().replace('T', " ");
        NaiveDate::parse_from_str(&text, DAY)
            .map(Moment::Day)
            .or_else(|_| NaiveDateTime::parse_from_str(&text, MINUTE).map(Moment::At))
            .map_err(|_| format!("看不懂时间「{text}」：写成 2026-12-08 15:00，全天的事只写 2026-12-08"))
    }

    pub fn date(self) -> NaiveDate {
        match self {
            Moment::Day(d) => d,
            Moment::At(t) => t.date(),
        }
    }

    pub fn plus(self, by: Duration) -> Self {
        match self {
            Moment::Day(d) => Moment::Day(d + by),
            Moment::At(t) => Moment::At(t + by),
        }
    }

    /// The instant it stands for here; a whole day starts at midnight.
    fn instant(self) -> DateTime<Utc> {
        let wall = match self {
            Moment::Day(d) => d.and_time(NaiveTime::MIN),
            Moment::At(t) => t,
        };
        // A time the clocks skip over counts as the one an hour later.
        Local
            .from_local_datetime(&wall)
            .earliest()
            .or_else(|| Local.from_local_datetime(&(wall + Duration::hours(1))).earliest())
            .map_or_else(|| wall.and_utc(), |t| t.to_utc())
    }

    fn ics(self) -> IcsTime {
        match self {
            Moment::Day(d) => IcsTime::Date(d),
            Moment::At(time) => IcsTime::Wall { time, tzid: None },
        }
    }
}

impl fmt::Display for Moment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Moment::Day(d) => write!(f, "{}", d.format(DAY)),
            Moment::At(t) => write!(f, "{}", t.format(MINUTE)),
        }
    }
}

impl Serialize for Moment {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// An event kept in Glimpse.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OwnEvent {
    pub id: String,
    pub title: String,
    pub start: Moment,
    /// The last day, included, for an all-day event.
    pub end: Moment,
    /// daily · workdays · weekly · biweekly · monthly · yearly
    pub repeat: Option<String>,
    /// Last day the event may repeat on.
    pub until: Option<NaiveDate>,
    /// Days on which a repeating event was called off.
    #[serde(skip)]
    skipped: Vec<NaiveDate>,
    pub location: Option<String>,
    pub notes: Option<String>,
}

/// What an event is made from: the form in the panel, or a tool call.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EventFields {
    pub title: String,
    pub start: String,
    #[serde(default)]
    pub end: Option<String>,
    #[serde(default)]
    pub repeat: Option<String>,
    #[serde(default)]
    pub until: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

fn given(text: &Option<String>) -> Option<String> {
    text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}

pub fn normalize_repeat(raw: &str) -> Result<Option<String>, String> {
    let known = match raw.trim().to_ascii_lowercase().as_str() {
        "" | "none" | "no" | "不重复" | "单次" => return Ok(None),
        "daily" | "每天" | "每日" => "daily",
        "workdays" | "workday" | "weekdays" | "工作日" | "每个工作日" => "workdays",
        "weekly" | "每周" => "weekly",
        "biweekly" | "每两周" | "隔周" | "双周" => "biweekly",
        "monthly" | "每月" => "monthly",
        "yearly" | "annually" | "每年" => "yearly",
        other => return Err(format!("不支持「{other}」这种重复，可用：daily / workdays / weekly / biweekly / monthly / yearly / none")),
    };
    Ok(Some(known.to_string()))
}

pub fn repeat_label(repeat: &str) -> &'static str {
    match repeat {
        "daily" => "每天",
        "workdays" => "工作日",
        "weekly" => "每周",
        "biweekly" => "每两周",
        "monthly" => "每月",
        _ => "每年",
    }
}

fn is_weekend(day: NaiveDate) -> bool {
    matches!(day.weekday(), Weekday::Sat | Weekday::Sun)
}

impl OwnEvent {
    fn from_fields(id: String, fields: &EventFields) -> Result<Self, String> {
        let title = fields.title.trim();
        if title.is_empty() {
            return Err("日程要有标题".into());
        }
        let mut start = Moment::read(&fields.start)?;
        let mut end = match given(&fields.end) {
            Some(end) => Moment::read(&end)?,
            None => match start {
                Moment::Day(_) => start,
                Moment::At(_) => start.plus(Duration::minutes(DEFAULT_LENGTH_MINUTES)),
            },
        };
        let ordered = match (start, end) {
            (Moment::Day(a), Moment::Day(b)) => a <= b,
            (Moment::At(a), Moment::At(b)) => a < b,
            _ => return Err("开始和结束要么都写时间，要么都只写日期".into()),
        };
        if !ordered {
            return Err("结束时间要晚于开始时间".into());
        }
        let repeat = normalize_repeat(fields.repeat.as_deref().unwrap_or(""))?;
        // The first occurrence of a workday event is on a workday.
        while repeat.as_deref() == Some("workdays") && is_weekend(start.date()) {
            (start, end) = (start.plus(Duration::days(1)), end.plus(Duration::days(1)));
        }
        let until = match given(&fields.until).filter(|_| repeat.is_some()) {
            Some(text) => Some(Moment::read(&text)?.date()),
            None => None,
        };
        if until.is_some_and(|day| day < start.date()) {
            return Err("重复的截止日期要晚于第一次的日期".into());
        }
        Ok(Self {
            id,
            title: title.to_string(),
            start,
            end,
            repeat,
            until,
            skipped: Vec::new(),
            location: given(&fields.location),
            notes: given(&fields.notes),
        })
    }

    /// This event with other fields, for every occurrence when it repeats. Days that were called
    /// off stay off unless it moves to other days.
    pub fn changed(&self, fields: &EventFields) -> Result<Self, String> {
        let mut event = Self::from_fields(self.id.clone(), fields)?;
        if (event.start.date(), &event.repeat) == (self.start.date(), &self.repeat) {
            event.skipped = self.skipped.clone();
        }
        Ok(event)
    }

    /// Whether its last occurrence was before `today`.
    pub fn is_over(&self, today: NaiveDate) -> bool {
        match self.repeat {
            Some(_) => self.until.is_some_and(|day| day < today),
            None => self.end.date() < today,
        }
    }

    /// Its first occurrence.
    pub fn item(&self) -> EventItem {
        EventItem {
            id: self.id.clone(),
            title: self.title.clone(),
            start: self.start,
            end: self.end,
            start_at: self.start.instant().timestamp(),
            repeat: self.repeat.clone(),
            location: self.location.clone(),
            notes: self.notes.clone(),
            calendar: None,
        }
    }

    /// The fields this event would be made from, to change some of them.
    pub fn fields(&self) -> EventFields {
        EventFields {
            title: self.title.clone(),
            start: self.start.to_string(),
            end: Some(self.end.to_string()),
            repeat: self.repeat.clone(),
            until: self.until.map(|d| d.format(DAY).to_string()),
            location: self.location.clone(),
            notes: self.notes.clone(),
        }
    }

    fn rule(&self) -> Option<RRule> {
        let (freq, interval) = match self.repeat.as_deref()? {
            "daily" => (Freq::Daily, 1),
            "workdays" | "weekly" => (Freq::Weekly, 1),
            "biweekly" => (Freq::Weekly, 2),
            "monthly" => (Freq::Monthly, 1),
            _ => (Freq::Yearly, 1),
        };
        let by_day = match self.repeat.as_deref() {
            Some("workdays") => {
                [Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri].map(|d| (0, d)).to_vec()
            }
            _ => Vec::new(),
        };
        Some(RRule {
            freq,
            interval,
            count: None,
            until: self.until.map(IcsTime::Date),
            by_day,
            by_month_day: Vec::new(),
            by_month: Vec::new(),
            by_hour: Vec::new(),
            by_minute: Vec::new(),
            by_second: Vec::new(),
            by_set_pos: Vec::new(),
            week_start: Weekday::Mon,
        })
    }

    fn ics(&self) -> ics::Event {
        // iCalendar ends all-day events on the day after the last one.
        let end = match self.end {
            Moment::Day(last) => Moment::Day(last + Duration::days(1)),
            at => at,
        };
        ics::Event {
            uid: self.id.clone(),
            summary: self.title.clone(),
            location: self.location.clone(),
            description: self.notes.clone(),
            start: self.start.ics(),
            end: Some(end.ics()),
            duration: None,
            rrule: self.rule(),
            rdates: Vec::new(),
            exdates: self.skipped.iter().copied().map(IcsTime::Date).collect(),
            recurrence_id: None,
            cancelled: false,
        }
    }
}

const EVENT_COLUMNS: &str = "id, title, start, end, repeat, until, skipped, location, notes";

fn read_event(r: &Row<'_>) -> rusqlite::Result<OwnEvent> {
    let moment = |i: usize| -> rusqlite::Result<Moment> {
        let text: String = r.get(i)?;
        Moment::read(&text).map_err(|e| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into()))
    };
    let day = |text: &str| NaiveDate::parse_from_str(text, DAY).ok();
    Ok(OwnEvent {
        id: r.get(0)?,
        title: r.get(1)?,
        start: moment(2)?,
        end: moment(3)?,
        repeat: r.get(4)?,
        until: r.get::<_, Option<String>>(5)?.as_deref().and_then(day),
        skipped: r.get::<_, String>(6)?.split(',').filter_map(day).collect(),
        location: r.get(7)?,
        notes: r.get(8)?,
    })
}

pub fn own_events(conn: &Connection) -> Result<Vec<OwnEvent>, String> {
    let err = |e: rusqlite::Error| format!("读取日程失败：{e}");
    let mut stmt = conn.prepare(&format!("SELECT {EVENT_COLUMNS} FROM calendar_events ORDER BY start")).map_err(err)?;
    let rows = stmt.query_map([], read_event).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

pub fn own_event(conn: &Connection, id: &str) -> Result<OwnEvent, String> {
    conn.query_row(&format!("SELECT {EVENT_COLUMNS} FROM calendar_events WHERE id = ?1"), [id], read_event)
        .optional()
        .map_err(|e| format!("读取日程失败：{e}"))?
        .ok_or_else(|| "找不到这个日程，它可能已经删掉了".to_string())
}

pub fn add_event(conn: &Connection, fields: &EventFields) -> Result<OwnEvent, String> {
    let event = OwnEvent::from_fields(Uuid::new_v4().to_string(), fields)?;
    conn.execute(
        "INSERT INTO calendar_events(id, title, start, end, repeat, until, location, notes, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            event.id,
            event.title,
            event.start.to_string(),
            event.end.to_string(),
            event.repeat,
            event.until.map(|d| d.format(DAY).to_string()),
            event.location,
            event.notes,
            Utc::now().timestamp()
        ],
    )
    .map_err(|e| format!("保存日程失败：{e}"))?;
    Ok(event)
}

pub fn update_event(conn: &Connection, id: &str, fields: &EventFields) -> Result<OwnEvent, String> {
    let event = own_event(conn, id)?.changed(fields)?;
    conn.execute(
        "UPDATE calendar_events SET title = ?2, start = ?3, end = ?4, repeat = ?5, until = ?6, skipped = ?7,
             location = ?8, notes = ?9 WHERE id = ?1",
        params![
            event.id,
            event.title,
            event.start.to_string(),
            event.end.to_string(),
            event.repeat,
            event.until.map(|d| d.format(DAY).to_string()),
            days_text(&event.skipped),
            event.location,
            event.notes
        ],
    )
    .map_err(|e| format!("修改日程失败：{e}"))?;
    Ok(event)
}

fn days_text(days: &[NaiveDate]) -> String {
    days.iter().map(|d| d.format(DAY).to_string()).collect::<Vec<_>>().join(",")
}

/// Deletes an event with all its occurrences.
pub fn delete_event(conn: &Connection, id: &str) -> Result<OwnEvent, String> {
    let event = own_event(conn, id)?;
    conn.execute("DELETE FROM calendar_events WHERE id = ?1", [id]).map_err(|e| format!("删除日程失败：{e}"))?;
    Ok(event)
}

/// Calls off the occurrence of a repeating event that starts on `day`.
pub fn skip_day(conn: &Connection, id: &str, day: NaiveDate) -> Result<OwnEvent, String> {
    let mut event = own_event(conn, id)?;
    if !occurs_on(&event, day) {
        return Err(format!("「{}」在 {} 没有安排", event.title, day.format(DAY)));
    }
    event.skipped.push(day);
    conn.execute("UPDATE calendar_events SET skipped = ?2 WHERE id = ?1", params![id, days_text(&event.skipped)])
        .map_err(|e| format!("修改日程失败：{e}"))?;
    Ok(event)
}

/// Whether an occurrence of `event` starts on `day`.
pub fn occurs_on(event: &OwnEvent, day: NaiveDate) -> bool {
    let calendar = ics::Calendar::of(vec![event.ics()]);
    ics::occurrences(&calendar, day_start(day), day_start(day + Duration::days(1)), &Local)
        .iter()
        .any(|o| moment(o.when).0.date() == day)
}

/// One occurrence of an event, the user's own or from a subscribed calendar.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EventItem {
    /// Shared by the occurrences of a repeating event.
    pub id: String,
    pub title: String,
    pub start: Moment,
    /// The last day, included, for an all-day event.
    pub end: Moment,
    /// Start as a Unix time; midnight for all-day events.
    pub start_at: i64,
    pub repeat: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
    /// The subscribed calendar it comes from, where it is read-only; `None` for the user's own.
    pub calendar: Option<String>,
}

impl EventItem {
    pub fn touches(&self, day: NaiveDate) -> bool {
        let last = match self.end {
            // Ending at midnight is not yet on the next day.
            Moment::At(t) if t.time() == NaiveTime::MIN && self.start != self.end => t.date() - Duration::days(1),
            end => end.date(),
        };
        (self.start.date()..=last).contains(&day)
    }

    /// `15:00–16:00`, `全天`, or with dates when it starts or ends on another day than `day`.
    pub fn hours(&self, day: NaiveDate) -> String {
        match (self.start, self.end) {
            (Moment::At(a), Moment::At(b)) => {
                let at = |t: NaiveDateTime| t.format(if t.date() == day { "%H:%M" } else { "%m-%d %H:%M" }).to_string();
                if a == b {
                    at(a)
                } else {
                    format!("{}–{}", at(a), at(b))
                }
            }
            (a, b) if a == b => "全天".into(),
            (a, b) => format!("全天（{}–{}）", a.date().format("%m-%d"), b.date().format("%m-%d")),
        }
    }
}

fn day_start(day: NaiveDate) -> DateTime<Utc> {
    Moment::Day(day).instant()
}

/// Start and end in local terms, the last day of an all-day event included.
fn moment(when: When) -> (Moment, Moment) {
    match when {
        When::AllDay { start, end } => (Moment::Day(start), Moment::Day((end - Duration::days(1)).max(start))),
        When::Timed { start, end } => {
            let local = |t: DateTime<Utc>| Moment::At(t.with_timezone(&Local).naive_local());
            (local(start), local(end))
        }
    }
}

fn occurrences(conn: &Connection, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Vec<EventItem>, String> {
    let own = own_events(conn)?;
    let mine = ics::Calendar::of(own.iter().map(OwnEvent::ics).collect());
    let mut items: Vec<EventItem> = Vec::new();
    let mut collect = |calendar: &ics::Calendar, name: Option<&str>| {
        for o in ics::occurrences(calendar, from, to, &Local) {
            let (start, end) = moment(o.when);
            let repeat = own.iter().find(|e| name.is_none() && e.id == o.uid).and_then(|e| e.repeat.clone());
            items.push(EventItem {
                id: o.uid,
                title: if o.summary.trim().is_empty() { "（无标题）".into() } else { o.summary },
                start,
                end,
                start_at: match o.when {
                    When::AllDay { start, .. } => day_start(start).timestamp(),
                    When::Timed { start, .. } => start.timestamp(),
                },
                repeat,
                location: o.location,
                notes: o.description,
                calendar: name.map(str::to_string),
            });
        }
    };
    collect(&mine, None);
    for (name, calendar) in subscribed(conn)? {
        collect(&calendar, Some(&name));
    }
    if let Ok(synced) = crate::storage::sync_accounts::list_cached_items(conn, Some("event"), None) {
        let from_ts = from.timestamp();
        let to_ts = to.timestamp();
        for ev in synced {
            let Some(start_ts) = ev.start_ts else { continue };
            let end_ts = ev.end_ts.unwrap_or(start_ts + 3600);
            if end_ts < from_ts || start_ts >= to_ts {
                continue;
            }
            let s_local = Local.timestamp_opt(start_ts, 0).single();
            let e_local = Local.timestamp_opt(end_ts, 0).single();
            let (start, end) = match (ev.all_day, s_local, e_local) {
                (true, Some(s), e_opt) => {
                    let sd = s.date_naive();
                    let ed = e_opt.map(|e| e.date_naive()).unwrap_or(sd).max(sd);
                    (Moment::Day(sd), Moment::Day(ed))
                }
                (false, Some(s), e_opt) => {
                    let start_m = Moment::At(s.naive_local());
                    let end_m = e_opt
                        .map(|e| Moment::At(e.naive_local()))
                        .unwrap_or_else(|| start_m.plus(Duration::hours(1)));
                    (start_m, end_m)
                }
                _ => continue,
            };
            items.push(EventItem {
                id: ev.remote_id,
                title: ev.title,
                start,
                end,
                start_at: start_ts,
                repeat: None,
                location: None,
                notes: ev.notes,
                calendar: Some(ev.provider.display_name().to_string()),
            });
        }
    }
    items.sort_by_key(|e| (e.start_at, matches!(e.start, Moment::At(_))));
    Ok(items)
}

/// Every occurrence that touches the `days` days from `from`, in order of time.
pub fn between(conn: &Connection, from: NaiveDate, days: i64) -> Result<Vec<EventItem>, String> {
    occurrences(conn, day_start(from), day_start(from + Duration::days(days)))
}

/// Events in the `days` days from `from` that answer `query` (all of them without one), each with
/// its next occurrence only.
pub fn search(conn: &Connection, query: Option<&str>, from: NaiveDate, days: i64) -> Result<Vec<EventItem>, String> {
    let query = query.and_then(Query::parse);
    let mut seen = std::collections::HashSet::new();
    let mut found = between(conn, from, days)?;
    found.retain(|e| {
        let more = [e.location.as_deref(), e.notes.as_deref(), e.calendar.as_deref()].into_iter().flatten().collect::<Vec<_>>();
        query.as_ref().is_none_or(|q| q.score(&e.title, &more.join("\n")) > 0.0) && seen.insert(e.id.clone())
    });
    Ok(found)
}

/// Timed events at the same time as `event`, other than itself.
pub fn clashes(conn: &Connection, event: &OwnEvent) -> Result<Vec<EventItem>, String> {
    let (Moment::At(start), Moment::At(end)) = (event.start, event.end) else { return Ok(Vec::new()) };
    let span = end.date() - start.date() + Duration::days(1);
    let mut found = between(conn, start.date(), span.num_days())?;
    found.retain(|e| match (e.start, e.end) {
        (Moment::At(a), Moment::At(b)) => e.id != event.id && a < end && start < b,
        _ => false,
    });
    Ok(found)
}

/// A subscribed calendar, as the settings page lists it.
#[derive(Debug, Clone, Serialize)]
pub struct Feed {
    pub id: String,
    pub name: String,
    /// Where it comes from. The full address may hold an access token and stays encrypted.
    pub host: String,
    pub checked_at: i64,
    /// Why the last refresh failed; the events from before it stay.
    pub error: Option<String>,
}

pub fn list_feeds(conn: &Connection) -> Result<Vec<Feed>, String> {
    let err = |e: rusqlite::Error| format!("读取日历订阅失败：{e}");
    let mut stmt =
        conn.prepare("SELECT id, name, host, checked_at, error FROM calendar_feeds ORDER BY added_at").map_err(err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Feed { id: r.get(0)?, name: r.get(1)?, host: r.get(2)?, checked_at: r.get(3)?, error: r.get(4)? })
        })
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

pub fn remove_feed(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM calendar_feeds WHERE id = ?1", [id]).map_err(|e| format!("删除日历订阅失败：{e}"))?;
    Ok(())
}

struct Parsed {
    feed_id: String,
    revision: i64,
    calendar: Arc<ics::Calendar>,
}

/// Feeds as last parsed, so a look at the agenda does not parse megabytes again.
static PARSED: Mutex<Vec<Parsed>> = Mutex::new(Vec::new());

/// Every subscription's name and events.
fn subscribed(conn: &Connection) -> Result<Vec<(String, Arc<ics::Calendar>)>, String> {
    let err = |e: rusqlite::Error| format!("读取日历订阅失败：{e}");
    let mut stmt = conn.prepare("SELECT id, name, revision FROM calendar_feeds ORDER BY added_at").map_err(err)?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
    let feeds: Vec<(String, String, i64)> = rows.collect::<Result<_, _>>().map_err(err)?;
    let mut parsed = PARSED.lock().unwrap();
    parsed.retain(|p| feeds.iter().any(|(id, _, revision)| *id == p.feed_id && *revision == p.revision));
    let mut out = Vec::new();
    for (feed_id, name, revision) in feeds {
        let known = parsed.iter().find(|p| p.feed_id == feed_id).map(|p| p.calendar.clone());
        let calendar = match known {
            Some(calendar) => calendar,
            None => {
                let body: Vec<u8> = conn
                    .query_row("SELECT body FROM calendar_feeds WHERE id = ?1", [&feed_id], |r| r.get(0))
                    .map_err(err)?;
                let calendar = Arc::new(ics::parse_bytes(&body)?);
                parsed.push(Parsed { feed_id, revision, calendar: calendar.clone() });
                calendar
            }
        };
        out.push((name, calendar));
    }
    Ok(out)
}

/// The address to fetch: calendar apps hand out `webcal://` links for HTTPS ones.
fn feed_url(raw: &str) -> Result<reqwest::Url, String> {
    let raw = raw.trim();
    let raw = match raw.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("webcal") || scheme.eq_ignore_ascii_case("webcals") => {
            format!("https://{rest}")
        }
        _ => raw.to_string(),
    };
    reqwest::Url::parse(&raw)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
        .ok_or_else(|| "请粘贴日历的 iCal 订阅地址，以 https:// 或 webcal:// 开头".to_string())
}

enum Fetched {
    Unchanged,
    Body { bytes: Vec<u8>, etag: Option<String>, last_modified: Option<String> },
}

async fn fetch(client: &reqwest::Client, url: reqwest::Url, etag: Option<&str>, last_modified: Option<&str>) -> Result<Fetched, String> {
    // The address is a secret: errors are told without it.
    let failed = |e: reqwest::Error| {
        let why = if e.is_timeout() { "连接超时".to_string() } else { e.without_url().to_string() };
        format!("读取日历失败：{why}")
    };
    let mut request = client.get(url).timeout(FETCH_TIMEOUT).header(header::ACCEPT, "text/calendar, */*;q=0.5");
    if let Some(etag) = etag {
        request = request.header(header::IF_NONE_MATCH, etag);
    }
    if let Some(last_modified) = last_modified {
        request = request.header(header::IF_MODIFIED_SINCE, last_modified);
    }
    let response = request.send().await.map_err(failed)?;
    match response.status() {
        StatusCode::NOT_MODIFIED => return Ok(Fetched::Unchanged),
        s if s.is_success() => {}
        s @ (StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) => {
            return Err(format!("没有权限读取这个日历（HTTP {}），请确认用的是 iCal 私密地址或公开地址", s.as_u16()))
        }
        s @ (StatusCode::NOT_FOUND | StatusCode::GONE) => return Err(format!("日历地址已经失效（HTTP {}）", s.as_u16())),
        s => return Err(format!("日历服务器返回 HTTP {}", s.as_u16())),
    }
    let text = |name: header::HeaderName| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    let (etag, last_modified) = (text(header::ETAG), text(header::LAST_MODIFIED));
    let mut bytes = Vec::new();
    let mut body = response.bytes_stream();
    while let Some(chunk) = body.next().await {
        bytes.extend_from_slice(&chunk.map_err(failed)?);
        if bytes.len() > MAX_FEED_BYTES {
            return Err(format!("日历超过 {} MB，太大了", MAX_FEED_BYTES / 1024 / 1024));
        }
    }
    Ok(Fetched::Body { bytes, etag, last_modified })
}

/// Subscribes to a calendar, reading it once so that a wrong address is noticed right away.
pub async fn add_feed(app: &AppHandle, address: &str, name: &str) -> Result<(), String> {
    let url = feed_url(address)?;
    let st = app.state::<AppState>();
    for stored in stored_feeds(&st.db.lock().unwrap())? {
        if decrypt_secret(&stored.url_encrypted).is_ok_and(|known| known == url.as_str()) {
            return Err(format!("这个日历已经订阅过了：{}", stored.name));
        }
    }
    let host = url.host_str().unwrap_or_default().to_string();
    let url_encrypted = encrypt_secret(url.as_str())?;
    let Fetched::Body { bytes, etag, last_modified } = fetch(&st.http_client, url, None, None).await? else {
        return Err("日历服务器没有返回内容".into());
    };
    let calendar = ics::parse_bytes(&bytes)?;
    let name = match name.trim() {
        "" => calendar.name.unwrap_or_else(|| host.clone()),
        name => name.to_string(),
    };
    let now = Utc::now().timestamp();
    st.db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO calendar_feeds(id, name, host, url_encrypted, body, etag, last_modified, checked_at, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![Uuid::new_v4().to_string(), name, host, url_encrypted, bytes, etag, last_modified, now],
        )
        .map_err(|e| format!("保存日历订阅失败：{e}"))?;
    let _ = crate::events::life_updated(&app);
    Ok(())
}

struct StoredFeed {
    id: String,
    name: String,
    url_encrypted: String,
    etag: Option<String>,
    last_modified: Option<String>,
}

fn stored_feeds(conn: &Connection) -> Result<Vec<StoredFeed>, String> {
    let err = |e: rusqlite::Error| format!("读取日历订阅失败：{e}");
    let mut stmt = conn.prepare("SELECT id, name, url_encrypted, etag, last_modified FROM calendar_feeds").map_err(err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(StoredFeed { id: r.get(0)?, name: r.get(1)?, url_encrypted: r.get(2)?, etag: r.get(3)?, last_modified: r.get(4)? })
        })
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// Reads every subscription again. One that fails keeps the events it had.
pub async fn refresh_feeds(app: &AppHandle) -> Result<(), String> {
    static REFRESHING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one_at_a_time = REFRESHING.lock().await;
    let st = app.state::<AppState>();
    let feeds = stored_feeds(&st.db.lock().unwrap())?;
    if feeds.is_empty() {
        return Ok(());
    }
    for feed in feeds {
        let fetched = match decrypt_secret(&feed.url_encrypted).map(|url| feed_url(&url)) {
            Ok(Ok(url)) => fetch(&st.http_client, url, feed.etag.as_deref(), feed.last_modified.as_deref()).await,
            _ => Err("订阅地址在这台电脑上解不开了，请删掉重新添加".into()),
        };
        // A body that is no calendar (a login page, an error page) must not replace the events.
        let fetched = fetched.and_then(|f| match f {
            Fetched::Body { ref bytes, .. } => ics::parse_bytes(bytes).map(|_| f),
            Fetched::Unchanged => Ok(f),
        });
        store_refresh(&st.db.lock().unwrap(), &feed.id, fetched, Utc::now().timestamp())?;
    }
    let _ = crate::events::life_updated(&app);
    Ok(())
}

fn store_refresh(conn: &Connection, id: &str, fetched: Result<Fetched, String>, now: i64) -> Result<(), String> {
    match fetched {
        Ok(Fetched::Body { bytes, etag, last_modified }) => conn.execute(
            "UPDATE calendar_feeds SET body = ?2, revision = revision + 1, etag = ?3, last_modified = ?4, checked_at = ?5,
                 error = NULL WHERE id = ?1",
            params![id, bytes, etag, last_modified, now],
        ),
        Ok(Fetched::Unchanged) => {
            conn.execute("UPDATE calendar_feeds SET checked_at = ?2, error = NULL WHERE id = ?1", params![id, now])
        }
        Err(e) => conn.execute("UPDATE calendar_feeds SET error = ?2 WHERE id = ?1", params![id, e]),
    }
    .map(|_| ())
    .map_err(|e| format!("保存日历订阅失败：{e}"))
}

/// How long until the next pass: a subscription that just failed (a dropped connection, a
/// laptop waking up) is tried again after 1, 2, 4, 8 and 16 minutes; `None` for the usual round.
fn retry_wait(failed_passes: u32) -> Option<std::time::Duration> {
    (1..=5).contains(&failed_passes).then(|| std::time::Duration::from_secs(60 << (failed_passes - 1)))
}

/// Keeps the subscriptions fresh and announces events `calendar_alert_minutes` before they start.
pub fn spawn(app: AppHandle) {
    let feeds = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut failed_passes = 0;
        loop {
            if let Err(e) = refresh_feeds(&feeds).await {
                logs::append("app", &format!("calendar refresh: {e}"));
            }
            let failing = list_feeds(&feeds.state::<AppState>().db.lock().unwrap()).is_ok_and(|f| f.iter().any(|f| f.error.is_some()));
            failed_passes = if failing { failed_passes + 1 } else { 0 };
            match retry_wait(failed_passes) {
                Some(soon) => tokio::time::sleep(soon).await,
                None => crate::engine::async_tasks::wait_minutes(&feeds, |c| c.calendar_sync_minutes).await,
            }
        }
    });
    tauri::async_runtime::spawn(async move {
        loop {
            let lead = app.state::<AppState>().runtime.lock().unwrap().config.calendar_alert_minutes;
            if lead >= 0 {
                let due = take_alerts(&app.state::<AppState>().db.lock().unwrap(), Local::now(), Duration::minutes(lead));
                match due {
                    Ok(due) => due.iter().for_each(|(when, what)| crate::engine::reminders::announce(&app, crate::engine::notify::Topic::Reminder, when, what, None)),
                    Err(e) => logs::append("app", &format!("calendar alerts: {e}")),
                }
            }
            tokio::time::sleep(ALERT_CHECK_EVERY).await;
        }
    });
}

/// What to announce now: when it begins, and what. Each occurrence is announced once, also across restarts; one that moves
/// to another time is announced again.
fn take_alerts(conn: &Connection, now: DateTime<Local>, lead: Duration) -> Result<Vec<(String, String)>, String> {
    let err = |e: rusqlite::Error| format!("记录日程提醒失败：{e}");
    let just_started = now - Duration::minutes(1);
    let mut phrases = Vec::new();
    for e in occurrences(conn, just_started.to_utc(), (now + lead).to_utc() + Duration::seconds(1))? {
        if matches!(e.start, Moment::Day(_)) || e.start_at < just_started.timestamp() {
            continue;
        }
        let fresh = conn
            .execute(
                "INSERT OR IGNORE INTO calendar_alerts(key, start_at) VALUES (?1, ?2)",
                params![format!("{}@{}", e.id, e.start_at), e.start_at],
            )
            .map_err(err)?;
        if fresh == 1 {
            let minutes = (e.start_at - now.timestamp() + 59) / 60;
            let when = if minutes > 0 { format!("{minutes} 分钟后") } else { "现在开始".into() };
            let place = e.location.as_deref().and_then(short_place).map(|p| format!(" · {p}")).unwrap_or_default();
            phrases.push((when, format!("{}{place}", e.title)));
        }
    }
    conn.execute("DELETE FROM calendar_alerts WHERE start_at < ?1", [(now - Duration::days(2)).timestamp()]).map_err(err)?;
    Ok(phrases)
}

/// The first line of a location, unless it is a meeting link.
fn short_place(location: &str) -> Option<String> {
    let line = location.lines().next()?.trim();
    (!line.is_empty() && !line.contains("://")).then(|| line.chars().take(24).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failing_subscription_backs_off_up_to_the_usual_round() {
        let mins: Vec<u64> = (0..8).map(|n| retry_wait(n).map_or(0, |d| d.as_secs() / 60)).collect();
        assert_eq!(mins, [0, 1, 2, 4, 8, 16, 0, 0]);
    }

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn
    }

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, DAY).unwrap()
    }

    fn fields(title: &str, start: &str, end: &str, repeat: &str) -> EventFields {
        EventFields {
            title: title.into(),
            start: start.into(),
            end: (!end.is_empty()).then(|| end.into()),
            repeat: (!repeat.is_empty()).then(|| repeat.into()),
            ..Default::default()
        }
    }

    fn starts(conn: &Connection, from: &str, days: i64) -> Vec<String> {
        between(conn, day(from), days).unwrap().iter().map(|e| format!("{} {}", e.start, e.title)).collect()
    }

    #[test]
    fn events_get_an_end_and_are_checked() {
        let conn = conn();
        let e = add_event(&conn, &fields("评审", "2026-12-08 15:00", "", "")).unwrap();
        assert_eq!((e.start.to_string(), e.end.to_string()), ("2026-12-08 15:00".into(), "2026-12-08 16:00".into()));
        assert_eq!(own_event(&conn, &e.id).unwrap(), e);
        let trip = add_event(&conn, &fields("出差", "2026-12-10", "2026-12-12", "")).unwrap();
        assert_eq!(trip.end.to_string(), "2026-12-12");
        for (start, end) in [("2026-12-08 15:00", "2026-12-08 14:00"), ("2026-12-08", "2026-12-08 14:00"), ("明天", "")] {
            assert!(add_event(&conn, &fields("x", start, end, "")).is_err(), "{start} {end}");
        }
        assert!(add_event(&conn, &fields(" ", "2026-12-08", "", "")).is_err());
        assert!(add_event(&conn, &fields("x", "2026-12-08", "", "hourly")).is_err());

        let items = between(&conn, day("2026-12-11"), 1).unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].touches(day("2026-12-12")) && !items[0].touches(day("2026-12-13")));
        assert_eq!(items[0].hours(day("2026-12-11")), "全天（12-10–12-12）");
    }

    #[test]
    fn repeating_events_can_be_called_off_for_a_day() {
        let conn = conn();
        // 2026-12-12 is a Saturday: a workday event starts on the Monday after.
        let standup = add_event(&conn, &fields("站会", "2026-12-12 09:30", "2026-12-12 09:45", "workdays")).unwrap();
        assert_eq!(standup.start.to_string(), "2026-12-14 09:30");
        assert_eq!(starts(&conn, "2026-12-12", 9).len(), 5);
        let mut weekly = fields("周会", "2026-12-08 10:00", "", "weekly");
        weekly.until = Some("2026-12-22".into());
        let weekly = add_event(&conn, &weekly).unwrap();
        delete_event(&conn, &standup.id).unwrap();
        assert_eq!(
            starts(&conn, "2026-12-01", 60),
            ["2026-12-08 10:00 周会", "2026-12-15 10:00 周会", "2026-12-22 10:00 周会"]
        );

        assert!(skip_day(&conn, &weekly.id, day("2026-12-16")).is_err());
        skip_day(&conn, &weekly.id, day("2026-12-15")).unwrap();
        assert!(skip_day(&conn, &weekly.id, day("2026-12-15")).is_err());
        assert_eq!(starts(&conn, "2026-12-01", 60), ["2026-12-08 10:00 周会", "2026-12-22 10:00 周会"]);

        // Another time on the same days keeps the day off; other days start over.
        let mut later = own_event(&conn, &weekly.id).unwrap().fields();
        (later.start, later.end) = ("2026-12-08 11:00".into(), None);
        update_event(&conn, &weekly.id, &later).unwrap();
        assert_eq!(starts(&conn, "2026-12-01", 60), ["2026-12-08 11:00 周会", "2026-12-22 11:00 周会"]);
        later.start = "2026-12-09 11:00".into();
        update_event(&conn, &weekly.id, &later).unwrap();
        assert_eq!(starts(&conn, "2026-12-01", 60).len(), 2);
    }

    #[test]
    fn search_shows_the_next_occurrence_and_clashes_are_found() {
        let conn = conn();
        add_event(&conn, &fields("和牙医复诊", "2026-12-20 10:00", "", "monthly")).unwrap();
        let mut review = fields("设计评审", "2026-12-08 15:00", "2026-12-08 16:30", "");
        review.location = Some("三号会议室".into());
        add_event(&conn, &review).unwrap();
        let found = search(&conn, Some("牙医"), day("2026-12-01"), 90).unwrap();
        assert_eq!((found.len(), found[0].start.to_string()), (1, "2026-12-20 10:00".into()));
        assert_eq!(search(&conn, Some("会议室"), day("2026-12-01"), 30).unwrap()[0].title, "设计评审");
        assert_eq!(search(&conn, None, day("2026-12-01"), 90).unwrap().len(), 2);

        let call = add_event(&conn, &fields("电话", "2026-12-08 16:00", "2026-12-08 17:00", "")).unwrap();
        let clash = clashes(&conn, &call).unwrap();
        assert_eq!((clash.len(), clash[0].hours(day("2026-12-08"))), (1, "15:00–16:30".into()));
        let after = add_event(&conn, &fields("散步", "2026-12-08 17:00", "", "")).unwrap();
        assert!(clashes(&conn, &after).unwrap().is_empty());
    }

    const FEED: &str = "BEGIN:VCALENDAR\r\nX-WR-CALNAME:工作\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:季度会\r\n\
        LOCATION:https://meet.example.com/x\r\nDTSTART:20261208T020000Z\r\nDTEND:20261208T030000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn subscribe(conn: &Connection, id: &str, body: &str) {
        conn.execute(
            "INSERT INTO calendar_feeds(id, name, host, url_encrypted, body, checked_at, added_at)
             VALUES (?1, '工作', 'example.com', '', ?2, 0, 0)",
            params![id, body.as_bytes()],
        )
        .unwrap();
    }

    #[test]
    fn a_subscription_is_read_only_and_survives_failed_refreshes() {
        let conn = conn();
        let id = Uuid::new_v4().to_string();
        subscribe(&conn, &id, FEED);
        let items = between(&conn, day("2026-12-07"), 3).unwrap();
        assert_eq!((items.len(), items[0].calendar.as_deref(), items[0].title.as_str()), (1, Some("工作"), "季度会"));
        assert!(own_event(&conn, &items[0].id).is_err());

        store_refresh(&conn, &id, Err("连接超时".into()), 5).unwrap();
        assert_eq!(list_feeds(&conn).unwrap()[0].error.as_deref(), Some("连接超时"));
        assert_eq!(between(&conn, day("2026-12-07"), 3).unwrap().len(), 1);
        let moved = FEED.replace("季度会", "年度会");
        store_refresh(&conn, &id, Ok(Fetched::Body { bytes: moved.into_bytes(), etag: None, last_modified: None }), 9).unwrap();
        assert_eq!(between(&conn, day("2026-12-07"), 3).unwrap()[0].title, "年度会");
        let feed = list_feeds(&conn).unwrap().remove(0);
        assert_eq!((feed.error, feed.checked_at), (None, 9));
        remove_feed(&conn, &id).unwrap();
        assert!(between(&conn, day("2026-12-07"), 3).unwrap().is_empty());
    }

    #[test]
    fn feed_addresses_are_normalised() {
        assert_eq!(feed_url(" webcal://p1.icloud.com/x?t=1 ").unwrap().as_str(), "https://p1.icloud.com/x?t=1");
        assert_eq!(feed_url("http://nas.local/cal.ics").unwrap().scheme(), "http");
        for bad in ["", "calendar.google.com/x.ics", "file:///c:/x.ics", "https://"] {
            assert!(feed_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn events_are_announced_once_before_they_start() {
        let conn = conn();
        let now = Local::now();
        let at = |minutes: i64| (now + Duration::minutes(minutes)).format(MINUTE).to_string();
        let mut soon = fields("评审", &at(9), &at(30), "");
        soon.location = Some("三号会议室\n带电脑".into());
        let soon = add_event(&conn, &soon).unwrap();
        add_event(&conn, &fields("之后", &at(40), &at(50), "")).unwrap();
        add_event(&conn, &fields("今天的事", &now.format(DAY).to_string(), "", "")).unwrap();
        add_event(&conn, &fields("早就开始了", &at(-20), &at(20), "")).unwrap();
        let lead = Duration::minutes(10);
        let first = take_alerts(&conn, now, lead).unwrap();
        assert_eq!(first.len(), 1, "{first:?}");
        assert!(first[0].0.ends_with("分钟后") && first[0].1 == "评审 · 三号会议室", "{first:?}");
        assert!(take_alerts(&conn, now, lead).unwrap().is_empty());
        let mut moved = soon.fields();
        (moved.start, moved.end) = (at(5), Some(at(30)));
        update_event(&conn, &soon.id, &moved).unwrap();
        assert_eq!(take_alerts(&conn, now, lead).unwrap().len(), 1);
    }
}
