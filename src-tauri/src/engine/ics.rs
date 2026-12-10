//! Read-only iCalendar subscriptions (.ics feeds exported by Google, Outlook or iCloud): parses a
//! feed into events and expands recurring ones inside a time window for the agenda and reminders.
use chrono::{
    DateTime, Datelike, Duration, MappedLocalTime, NaiveDate, NaiveDateTime, NaiveTime, Offset, TimeZone, Timelike, Utc,
    Weekday,
};
use serde::Serialize;
use std::collections::HashMap;

/// Work budget for expanding one recurring event (recurrence periods plus candidate starts), so a
/// rule that never matches or has a huge COUNT can't stall the agenda.
const MAX_STEPS: u32 = 10_000;
/// Longest instance honoured. Longer DTEND/DURATION spans in a feed are clamped, which also keeps
/// the date arithmetic well inside chrono's range.
const MAX_SPAN_DAYS: i64 = 3660;
/// Slack when bounding wall-clock times by the UTC window: more than any UTC offset.
const WALL_MARGIN_DAYS: i64 = 2;

/// Zones without daylight saving, by IANA and Windows name, for TZIDs a feed uses without a
/// VTIMEZONE. Offsets in seconds east of UTC.
const FIXED_ZONES: &[(i32, &[&str])] = &[
    (0, &["UTC", "GMT", "Etc/UTC", "Etc/GMT", "Etc/UCT", "Etc/Universal", "Etc/Zulu", "Universal", "Zulu", "Greenwich Standard Time"]),
    (4 * 3600, &["Asia/Dubai", "Arabian Standard Time"]),
    (5 * 3600 + 1800, &["Asia/Kolkata", "Asia/Calcutta", "India Standard Time"]),
    (7 * 3600, &["Asia/Bangkok", "Asia/Ho_Chi_Minh", "Asia/Saigon", "Asia/Jakarta", "SE Asia Standard Time"]),
    (
        8 * 3600,
        &[
            "Asia/Shanghai",
            "Asia/Chongqing",
            "Asia/Chungking",
            "Asia/Harbin",
            "PRC",
            "Asia/Hong_Kong",
            "Hongkong",
            "Asia/Macau",
            "Asia/Taipei",
            "ROC",
            "Asia/Singapore",
            "Singapore",
            "Asia/Kuala_Lumpur",
            "Asia/Manila",
            "Australia/Perth",
            "China Standard Time",
            "Taipei Standard Time",
            "Singapore Standard Time",
            "W. Australia Standard Time",
        ],
    ),
    (9 * 3600, &["Asia/Tokyo", "Japan", "Asia/Seoul", "ROK", "Tokyo Standard Time", "Korea Standard Time"]),
];

/// A subscribed feed.
#[derive(Debug, Clone)]
pub struct Calendar {
    /// X-WR-CALNAME.
    pub name: Option<String>,
    /// X-WR-TIMEZONE, the feed's display zone. Floating times are still read in the viewer's zone.
    pub timezone: Option<String>,
    pub events: Vec<Event>,
    /// VTIMEZONE definitions by TZID.
    zones: HashMap<String, VTimezone>,
}

/// A VEVENT. A changed or cancelled instance of a series is a separate event with the series' UID
/// and a RECURRENCE-ID.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub uid: String,
    /// Empty when the feed gives no title.
    pub summary: String,
    pub location: Option<String>,
    pub description: Option<String>,
    pub start: IcsTime,
    pub end: Option<IcsTime>,
    pub duration: Option<Duration>,
    pub rrule: Option<RRule>,
    pub rdates: Vec<IcsTime>,
    pub exdates: Vec<IcsTime>,
    /// Set when this event replaces one instance of the series with the same UID.
    pub recurrence_id: Option<IcsTime>,
    /// STATUS:CANCELLED.
    pub cancelled: bool,
}

/// A DATE or DATE-TIME value as written in the feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IcsTime {
    /// An all-day date (`VALUE=DATE`).
    Date(NaiveDate),
    /// A time ending in `Z`.
    Utc(DateTime<Utc>),
    /// Wall-clock time in the TZID zone, or floating (the viewer's zone) when `tzid` is None.
    Wall { time: NaiveDateTime, tzid: Option<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freq {
    Secondly,
    Minutely,
    Hourly,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// An RRULE. Rules that can't be expanded here (BYWEEKNO, BYYEARDAY, a non-Gregorian RSCALE such
/// as iCloud's lunar birthdays) are not kept, so their events show only the first instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RRule {
    pub freq: Freq,
    pub interval: u32,
    pub count: Option<u32>,
    /// Inclusive.
    pub until: Option<IcsTime>,
    /// (ordinal, weekday): `-1FR` is (-1, Fri); 0 means every such weekday of the period.
    pub by_day: Vec<(i32, Weekday)>,
    /// Negative days count back from the end of the month.
    pub by_month_day: Vec<i32>,
    pub by_month: Vec<u32>,
    pub by_hour: Vec<u32>,
    pub by_minute: Vec<u32>,
    pub by_second: Vec<u32>,
    pub by_set_pos: Vec<i32>,
    pub week_start: Weekday,
}

/// One instance of an event inside the requested window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Occurrence {
    pub uid: String,
    pub summary: String,
    pub location: Option<String>,
    pub description: Option<String>,
    pub when: When,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum When {
    /// `end` is exclusive: a one-day event on the 8th ends on the 9th.
    AllDay { start: NaiveDate, end: NaiveDate },
    Timed { start: DateTime<Utc>, end: DateTime<Utc> },
}

impl Calendar {
    /// A calendar of events made here, in the viewer's zone.
    pub fn of(events: Vec<Event>) -> Self {
        Self { name: None, timezone: None, events, zones: HashMap::new() }
    }
}

/// Parses an .ics feed. Events without a readable DTSTART are skipped; text that isn't an
/// iCalendar at all is an error.
pub fn parse(text: &str) -> Result<Calendar, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let roots = components(&unfold(text));
    let feeds: Vec<&Component> = roots.iter().filter(|c| c.name == "VCALENDAR").collect();
    if feeds.is_empty() {
        return Err(if text.trim_start().starts_with('<') {
            "链接返回的是网页，不是 iCal 日历；请使用日历设置里的 iCal（.ics）订阅地址".to_string()
        } else {
            "不是 iCal 日历：内容里没有 BEGIN:VCALENDAR".to_string()
        });
    }
    let mut cal = Calendar { name: None, timezone: None, events: Vec::new(), zones: HashMap::new() };
    for feed in feeds {
        cal.name = cal.name.or_else(|| feed.text("X-WR-CALNAME"));
        cal.timezone = cal.timezone.or_else(|| feed.text("X-WR-TIMEZONE"));
        for child in &feed.children {
            match child.name.as_str() {
                "VTIMEZONE" => cal.zones.extend(parse_vtimezone(child)),
                "VEVENT" => cal.events.extend(parse_event(child)),
                _ => {}
            }
        }
    }
    Ok(cal)
}

/// Parses a downloaded feed body. Folded lines are joined before UTF-8 decoding because some
/// producers fold in the middle of a multi-byte character (RFC 5545 §3.1).
pub fn parse_bytes(bytes: &[u8]) -> Result<Calendar, String> {
    let mut joined = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    loop {
        rest = match rest {
            [b'\r', b'\n', b' ' | b'\t', tail @ ..] | [b'\n', b' ' | b'\t', tail @ ..] => tail,
            [b, tail @ ..] => {
                joined.push(*b);
                tail
            }
            [] => break,
        };
    }
    parse(&String::from_utf8_lossy(&joined))
}

/// Every instance overlapping [from, to), sorted by start (all-day entries first on a tie).
/// `local` is the viewer's zone: it places all-day dates, floating times, and TZIDs that are
/// neither defined in the feed nor a known fixed-offset zone.
pub fn occurrences<Tz: TimeZone>(cal: &Calendar, from: DateTime<Utc>, to: DateTime<Utc>, local: &Tz) -> Vec<Occurrence> {
    let zones = Zones { defined: &cal.zones, local };
    let mut replaced: HashMap<&str, Vec<&IcsTime>> = HashMap::new();
    for event in &cal.events {
        if let Some(id) = &event.recurrence_id {
            replaced.entry(event.uid.as_str()).or_default().push(id);
        }
    }
    let mut found: Vec<(DateTime<Utc>, Occurrence)> = Vec::new();
    for event in cal.events.iter().filter(|e| !e.cancelled) {
        let series = match event.recurrence_id {
            Some(_) => None,
            None => Some(replaced.get(event.uid.as_str()).map_or(&[][..], Vec::as_slice)),
        };
        for (at, when) in instances(event, series, &zones, from, to) {
            let occurrence = Occurrence {
                uid: event.uid.clone(),
                summary: event.summary.clone(),
                location: event.location.clone(),
                description: event.description.clone(),
                when,
            };
            found.push((at, occurrence));
        }
    }
    let timed = |o: &Occurrence| matches!(o.when, When::Timed { .. });
    found.sort_by(|(a, x), (b, y)| a.cmp(b).then(timed(x).cmp(&timed(y))).then_with(|| x.summary.cmp(&y.summary)));
    found.into_iter().map(|(_, o)| o).collect()
}

/// A content line `NAME;PARAM=VALUE:value`, with the name and parameter names upper-cased.
struct Prop {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Prop {
    fn param(&self, key: &str) -> Option<&str> {
        self.params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    fn time(&self) -> Option<IcsTime> {
        parse_time(&self.value, self.param("TZID"))
    }

    /// RDATE / EXDATE values: comma-separated, and a PERIOD (`start/end`) counts by its start.
    fn times(&self) -> impl Iterator<Item = IcsTime> + '_ {
        let tzid = self.param("TZID");
        self.value.split(',').filter_map(move |v| parse_time(v.split('/').next()?, tzid))
    }
}

/// A BEGIN/END block.
struct Component {
    name: String,
    props: Vec<Prop>,
    children: Vec<Component>,
}

impl Component {
    fn prop(&self, name: &str) -> Option<&Prop> {
        self.props.iter().find(|p| p.name == name)
    }

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Prop> + 'a {
        self.props.iter().filter(move |p| p.name == name)
    }

    /// A TEXT property, unescaped and trimmed; None when missing or blank.
    fn text(&self, name: &str) -> Option<String> {
        let text = unescape(&self.prop(name)?.value);
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_string())
    }
}

/// Splits the text into content lines, joining folded ones (a line break followed by a space or
/// tab continues the previous line).
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => lines.push(line.to_string()),
        }
    }
    lines
}

/// Builds the BEGIN/END tree. An END closes back to its matching BEGIN, dropping blocks left open
/// inside it; a feed cut off before its final END keeps the blocks that were complete.
fn components(lines: &[String]) -> Vec<Component> {
    let mut roots = Vec::new();
    let mut open: Vec<Component> = Vec::new();
    for prop in lines.iter().filter_map(|line| parse_prop(line)) {
        match prop.name.as_str() {
            "BEGIN" => open.push(Component {
                name: prop.value.trim().to_ascii_uppercase(),
                props: Vec::new(),
                children: Vec::new(),
            }),
            "END" => {
                let name = prop.value.trim().to_ascii_uppercase();
                let Some(pos) = open.iter().rposition(|c| c.name == name) else { continue };
                let closed = open.drain(pos..).next();
                if let Some(done) = closed {
                    match open.last_mut() {
                        Some(parent) => parent.children.push(done),
                        None => roots.push(done),
                    }
                }
            }
            _ => {
                if let Some(current) = open.last_mut() {
                    current.props.push(prop);
                }
            }
        }
    }
    roots.extend(open.into_iter().next());
    roots
}

/// Parses `NAME;PARAM=VALUE;PARAM="QUOTED":value`. Quoted parameter values may contain `:` `;` `,`.
fn parse_prop(line: &str) -> Option<Prop> {
    let name_end = line.find([';', ':'])?;
    let name = line[..name_end].trim().to_ascii_uppercase();
    if name.is_empty() {
        return None;
    }
    let mut rest = &line[name_end..];
    let mut params = Vec::new();
    while let Some(after) = rest.strip_prefix(';') {
        let (key, mut tail) = after.split_once('=')?;
        let mut value = String::new();
        loop {
            if let Some(quoted) = tail.strip_prefix('"') {
                let (inner, after_quote) = quoted.split_once('"')?;
                value.push_str(inner);
                tail = after_quote;
            } else {
                let end = tail.find([',', ';', ':'])?;
                value.push_str(&tail[..end]);
                tail = &tail[end..];
            }
            match tail.strip_prefix(',') {
                Some(next) => {
                    value.push(',');
                    tail = next;
                }
                None => break,
            }
        }
        params.push((key.trim().to_ascii_uppercase(), value));
        rest = tail;
    }
    Some(Prop { name, params, value: rest.strip_prefix(':')?.to_string() })
}

/// Undoes TEXT escaping: `\\`, `\;`, `\,` and `\n` / `\N`.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(c @ ('\\' | ';' | ',')) => out.push(c),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn parse_event(c: &Component) -> Option<Event> {
    let dtstart = c.prop("DTSTART")?;
    let start = dtstart.time()?;
    let summary = c.text("SUMMARY").unwrap_or_default();
    // Agenda entries and reminders are keyed by UID, so a feed without one still gets a stable id.
    let uid = c.text("UID").unwrap_or_else(|| format!("{}#{summary}", dtstart.value.trim()));
    Some(Event {
        uid,
        summary,
        location: c.text("LOCATION"),
        description: c.text("DESCRIPTION"),
        start,
        end: c.prop("DTEND").and_then(Prop::time),
        duration: c.prop("DURATION").and_then(|p| parse_duration(&p.value)),
        rrule: c.prop("RRULE").and_then(|p| parse_rrule(&p.value)),
        rdates: c.all("RDATE").flat_map(|p| p.times()).collect(),
        exdates: c.all("EXDATE").flat_map(|p| p.times()).collect(),
        recurrence_id: c.prop("RECURRENCE-ID").and_then(Prop::time),
        cancelled: c.prop("STATUS").is_some_and(|p| p.value.trim().eq_ignore_ascii_case("CANCELLED")),
    })
}

fn parse_vtimezone(c: &Component) -> Option<(String, VTimezone)> {
    let tzid = c.prop("TZID")?.value.trim().to_string();
    let observances: Vec<Observance> = c
        .children
        .iter()
        .filter(|o| o.name == "STANDARD" || o.name == "DAYLIGHT")
        .filter_map(parse_observance)
        .collect();
    let initial = observances.iter().min_by_key(|o| o.onset)?.from;
    (!tzid.is_empty()).then_some((tzid, VTimezone { observances, initial }))
}

fn parse_observance(c: &Component) -> Option<Observance> {
    Some(Observance {
        onset: wall_time(&c.prop("DTSTART")?.time()?),
        from: parse_offset(&c.prop("TZOFFSETFROM")?.value)?,
        to: parse_offset(&c.prop("TZOFFSETTO")?.value)?,
        rrule: c.prop("RRULE").and_then(|p| parse_rrule(&p.value)),
        rdates: c.all("RDATE").flat_map(|p| p.times()).map(|t| wall_time(&t)).collect(),
    })
}

/// Reads a DATE (`20261208`) or DATE-TIME (`20261208T090000`, `Z` suffix for UTC). A `Z` wins over
/// any TZID.
fn parse_time(value: &str, tzid: Option<&str>) -> Option<IcsTime> {
    let value = value.trim();
    let Some((date, time)) = value.split_once(['T', 't']) else {
        return parse_date(value).map(IcsTime::Date);
    };
    let date = parse_date(date)?;
    let (time, utc) = match time.strip_suffix(['Z', 'z']) {
        Some(t) => (t, true),
        None => (time, false),
    };
    if !matches!(time.len(), 4 | 6) || !time.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let part = |i: usize| time[i..i + 2].parse::<u32>().ok();
    let second = if time.len() == 6 { part(4)? } else { 0 };
    let at = date.and_time(NaiveTime::from_hms_opt(part(0)?, part(2)?, second)?);
    Some(if utc {
        IcsTime::Utc(at.and_utc())
    } else {
        let tzid = tzid.map(str::trim).filter(|id| !id.is_empty()).map(str::to_string);
        IcsTime::Wall { time: at, tzid }
    })
}

fn parse_date(value: &str) -> Option<NaiveDate> {
    if value.len() != 8 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    NaiveDate::from_ymd_opt(value[..4].parse().ok()?, value[4..6].parse().ok()?, value[6..].parse().ok()?)
}

/// The clock reading of a value, ignoring its zone.
fn wall_time(t: &IcsTime) -> NaiveDateTime {
    match t {
        IcsTime::Date(d) => d.and_time(NaiveTime::MIN),
        IcsTime::Utc(u) => u.naive_utc(),
        IcsTime::Wall { time, .. } => *time,
    }
}

/// Reads a DURATION such as `P1D`, `PT1H30M`, `P1W` or `-PT15M`.
fn parse_duration(value: &str) -> Option<Duration> {
    let value = value.trim().to_ascii_uppercase();
    let (sign, rest) = match value.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, value.strip_prefix('+').unwrap_or(&value)),
    };
    let mut total: i64 = 0;
    let mut number: Option<i64> = None;
    let mut in_time = false;
    let mut units = 0;
    for c in rest.strip_prefix('P')?.chars() {
        if let Some(digit) = c.to_digit(10) {
            number = Some(number.unwrap_or(0).checked_mul(10)?.checked_add(digit.into())?);
            continue;
        }
        let seconds = match (c, in_time) {
            ('T', false) if number.is_none() => {
                in_time = true;
                continue;
            }
            ('W', false) => 604_800,
            ('D', false) => 86_400,
            ('H', true) => 3_600,
            ('M', true) => 60,
            ('S', true) => 1,
            _ => return None,
        };
        total = total.checked_add(number.take()?.checked_mul(seconds)?)?;
        units += 1;
    }
    if number.is_some() || units == 0 {
        return None;
    }
    Duration::try_seconds(sign * total)
}

/// Reads a UTC offset (`+0800`, `-0500`, `+053000`) in seconds east of UTC.
fn parse_offset(value: &str) -> Option<i32> {
    let value = value.trim();
    let (sign, digits) = match value.as_bytes().first()? {
        b'+' => (1, &value[1..]),
        b'-' => (-1, &value[1..]),
        _ => return None,
    };
    if !matches!(digits.len(), 4 | 6) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let part = |i: usize| digits[i..i + 2].parse::<i32>().ok();
    let (hours, minutes) = (part(0)?, part(2)?);
    let seconds = if digits.len() == 6 { part(4)? } else { 0 };
    (hours < 24 && minutes < 60 && seconds < 60).then_some(sign * (hours * 3600 + minutes * 60 + seconds))
}

/// Reads an RRULE value; None when it is invalid or uses parts that can't be expanded here.
fn parse_rrule(value: &str) -> Option<RRule> {
    let parts: Vec<(String, &str)> = value
        .split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| p.split_once('=').map(|(k, v)| (k.trim().to_ascii_uppercase(), v.trim())))
        .collect::<Option<_>>()?;
    let freq = match parts.iter().find(|(k, _)| k == "FREQ")?.1.to_ascii_uppercase().as_str() {
        "SECONDLY" => Freq::Secondly,
        "MINUTELY" => Freq::Minutely,
        "HOURLY" => Freq::Hourly,
        "DAILY" => Freq::Daily,
        "WEEKLY" => Freq::Weekly,
        "MONTHLY" => Freq::Monthly,
        "YEARLY" => Freq::Yearly,
        _ => return None,
    };
    let mut rule = RRule {
        freq,
        interval: 1,
        count: None,
        until: None,
        by_day: Vec::new(),
        by_month_day: Vec::new(),
        by_month: Vec::new(),
        by_hour: Vec::new(),
        by_minute: Vec::new(),
        by_second: Vec::new(),
        by_set_pos: Vec::new(),
        week_start: Weekday::Mon,
    };
    for (key, value) in &parts {
        let value = *value;
        match key.as_str() {
            "INTERVAL" => rule.interval = value.parse().ok().filter(|n| *n > 0)?,
            "COUNT" => rule.count = Some(value.parse().ok().filter(|n| *n > 0)?),
            "UNTIL" => rule.until = Some(parse_time(value, None)?),
            "BYDAY" => rule.by_day = list(value, parse_by_day)?,
            "BYMONTHDAY" => rule.by_month_day = list(value, |s| s.parse().ok().filter(|d: &i32| (1..=31).contains(&d.abs())))?,
            "BYMONTH" => rule.by_month = list(value, |s| s.parse().ok().filter(|m| (1..=12).contains(m)))?,
            "BYHOUR" => rule.by_hour = list(value, |s| s.parse().ok().filter(|h| *h < 24))?,
            "BYMINUTE" => rule.by_minute = list(value, |s| s.parse().ok().filter(|m| *m < 60))?,
            "BYSECOND" => rule.by_second = list(value, |s| s.parse().ok().filter(|s| *s < 60))?,
            "BYSETPOS" => rule.by_set_pos = list(value, |s| s.parse().ok().filter(|p: &i32| (1..=366).contains(&p.abs())))?,
            "WKST" => rule.week_start = parse_weekday(value)?,
            "BYWEEKNO" | "BYYEARDAY" => return None,
            "RSCALE" if !value.eq_ignore_ascii_case("GREGORIAN") => return None,
            _ => {}
        }
    }
    Some(rule)
}

fn list<T>(value: &str, item: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> {
    value.split(',').map(|s| item(s.trim())).collect()
}

/// One BYDAY entry: `MO`, `2MO`, `-1FR`, `+3TU`.
fn parse_by_day(item: &str) -> Option<(i32, Weekday)> {
    let split = item.len().checked_sub(2)?;
    let ordinal = item.get(..split)?;
    let ordinal = if ordinal.is_empty() { 0 } else { ordinal.parse().ok().filter(|n: &i32| *n != 0 && n.abs() <= 53)? };
    Some((ordinal, parse_weekday(item.get(split..)?)?))
}

fn parse_weekday(code: &str) -> Option<Weekday> {
    Some(match code.to_ascii_uppercase().as_str() {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

/// A VTIMEZONE: the offsets its STANDARD and DAYLIGHT observances switch between.
#[derive(Debug, Clone)]
struct VTimezone {
    observances: Vec<Observance>,
    /// The offset before the earliest onset.
    initial: i32,
}

#[derive(Debug, Clone)]
struct Observance {
    /// DTSTART: the first onset, as a local time in the `from` offset.
    onset: NaiveDateTime,
    /// TZOFFSETFROM / TZOFFSETTO in seconds east of UTC.
    from: i32,
    to: i32,
    rrule: Option<RRule>,
    rdates: Vec<NaiveDateTime>,
}

/// One offset change, as an instant and as the wall-clock time from which local times take the
/// new offset.
struct Transition {
    utc: NaiveDateTime,
    wall: NaiveDateTime,
    to: i32,
}

impl VTimezone {
    /// The offset in force at a wall-clock time. A time skipped by a spring-forward gap takes the
    /// offset from before the gap and a repeated fall-back time its first pass (RFC 5545), which is
    /// why a change takes effect at the later of the onset's old and new readings.
    fn offset_at_wall(&self, wall: NaiveDateTime) -> i32 {
        let latest = self.transitions(wall).into_iter().filter(|t| t.wall <= wall).max_by_key(|t| t.wall);
        latest.map_or(self.initial, |t| t.to)
    }

    fn offset_at_utc(&self, utc: NaiveDateTime) -> i32 {
        let latest = self.transitions(utc).into_iter().filter(|t| t.utc <= utc).max_by_key(|t| t.utc);
        latest.map_or(self.initial, |t| t.to)
    }

    /// Changes that can decide the offset at `around`: every listed onset plus the rule-generated
    /// ones of the year or so before it.
    fn transitions(&self, around: NaiveDateTime) -> Vec<Transition> {
        let (lo, hi) = (around - Duration::days(400), around + Duration::days(1));
        let mut out = Vec::new();
        for ob in &self.observances {
            let from = Duration::seconds(ob.from.into());
            let mut onsets = vec![ob.onset];
            onsets.extend(&ob.rdates);
            if let Some(rule) = &ob.rrule {
                // A rule that ended long ago still sets the offset after its last onset.
                let lo = rule.until.as_ref().map_or(lo, |until| lo.min(wall_time(until) - Duration::days(800)));
                onsets.extend(rule_starts(ob.onset, rule, lo, hi, &|t| (t - from).and_utc()));
            }
            let gap = Duration::seconds((ob.to - ob.from).max(0).into());
            out.extend(onsets.into_iter().map(|t| Transition { utc: t - from, wall: t + gap, to: ob.to }));
        }
        out
    }
}

#[derive(Clone, Copy)]
enum Zone<'a> {
    Utc,
    /// Seconds east of UTC.
    Fixed(i32),
    Defined(&'a VTimezone),
    /// The viewer's zone passed to [`occurrences`].
    Local,
}

/// Resolves TZIDs and converts times for one [`occurrences`] call.
struct Zones<'a, Tz> {
    defined: &'a HashMap<String, VTimezone>,
    local: &'a Tz,
}

impl<'a, Tz: TimeZone> Zones<'a, Tz> {
    /// A VTIMEZONE from the feed, then a built-in fixed-offset zone, then the viewer's zone.
    fn zone(&self, tzid: Option<&str>) -> Zone<'a> {
        let Some(id) = tzid else { return Zone::Local };
        let defined: &'a HashMap<String, VTimezone> = self.defined;
        match defined.get(id) {
            Some(tz) => Zone::Defined(tz),
            None => fixed_offset(id).map_or(Zone::Local, Zone::Fixed),
        }
    }

    fn to_utc(&self, zone: Zone<'_>, wall: NaiveDateTime) -> DateTime<Utc> {
        let shifted = |offset: i32| (wall - Duration::seconds(offset.into())).and_utc();
        match zone {
            Zone::Utc => wall.and_utc(),
            Zone::Fixed(offset) => shifted(offset),
            Zone::Defined(tz) => shifted(tz.offset_at_wall(wall)),
            Zone::Local => match self.local.from_local_datetime(&wall) {
                MappedLocalTime::Single(t) | MappedLocalTime::Ambiguous(t, _) => t.with_timezone(&Utc),
                // Skipped by a spring-forward gap: read with the offset from before the gap (RFC 5545).
                MappedLocalTime::None => {
                    shifted(self.local.offset_from_utc_datetime(&(wall - Duration::days(1))).fix().local_minus_utc())
                }
            },
        }
    }

    fn to_wall(&self, zone: Zone<'_>, at: DateTime<Utc>) -> NaiveDateTime {
        let utc = at.naive_utc();
        match zone {
            Zone::Utc => utc,
            Zone::Fixed(offset) => utc + Duration::seconds(offset.into()),
            Zone::Defined(tz) => utc + Duration::seconds(tz.offset_at_utc(utc).into()),
            Zone::Local => at.with_timezone(self.local).naive_local(),
        }
    }

    /// The instant a value names; zone-less wall times are read in `default`.
    fn instant(&self, t: &IcsTime, default: Zone<'_>) -> DateTime<Utc> {
        match t {
            IcsTime::Date(d) => self.to_utc(default, d.and_time(NaiveTime::MIN)),
            IcsTime::Utc(u) => *u,
            IcsTime::Wall { time, tzid: None } => self.to_utc(default, *time),
            IcsTime::Wall { time, tzid } => self.to_utc(self.zone(tzid.as_deref()), *time),
        }
    }
}

/// A built-in zone without daylight saving. Prefixed ids such as
/// `/mozilla.org/20050126_1/Asia/Shanghai` match by their tail.
fn fixed_offset(tzid: &str) -> Option<i32> {
    let mut id = tzid.trim();
    loop {
        let named = FIXED_ZONES.iter().find(|(_, names)| names.iter().any(|n| n.eq_ignore_ascii_case(id)));
        if let Some(offset) = named.map(|(offset, _)| *offset).or_else(|| etc_gmt(id)) {
            return Some(offset);
        }
        id = id.split_once('/')?.1;
    }
}

/// `Etc/GMT-8` is UTC+8: these POSIX-style names flip the sign.
fn etc_gmt(id: &str) -> Option<i32> {
    let rest = id.get(..7).filter(|p| p.eq_ignore_ascii_case("Etc/GMT")).and(id.get(7..))?;
    let (sign, hours) = match rest.as_bytes().first()? {
        b'+' => (-1, &rest[1..]),
        b'-' => (1, &rest[1..]),
        _ => return None,
    };
    let hours: i32 = hours.parse().ok().filter(|h| (0..=14).contains(h))?;
    Some(sign * hours * 3600)
}

/// An EXDATE or an overridden RECURRENCE-ID: a whole day, or one instant.
enum Skip {
    Day(NaiveDate),
    At(DateTime<Utc>),
}

/// Instances of `event` overlapping [from, to), with their start instants. `series` holds the
/// RECURRENCE-IDs overridden elsewhere when `event` is a series; None marks an override, which is a
/// single instance.
fn instances<Tz: TimeZone>(
    event: &Event,
    series: Option<&[&IcsTime]>,
    zones: &Zones<'_, Tz>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Vec<(DateTime<Utc>, When)> {
    let all_day = matches!(event.start, IcsTime::Date(_));
    let (zone, start) = match &event.start {
        // All-day dates are days in the viewer's own zone.
        IcsTime::Date(d) => (Zone::Local, d.and_time(NaiveTime::MIN)),
        IcsTime::Utc(u) => (Zone::Utc, u.naive_utc()),
        IcsTime::Wall { time, tzid } => (zones.zone(tzid.as_deref()), *time),
    };
    let to_utc = |t: NaiveDateTime| zones.to_utc(zone, t);
    let max_span = Duration::days(MAX_SPAN_DAYS);
    // Measured on the wall clock: exact for all-day events, and for timed ones close enough to
    // bound the search before any zone conversion.
    let wall_span = match (&event.end, event.duration) {
        (Some(end), _) => wall_time(end) - start,
        (None, Some(duration)) => duration,
        (None, None) => Duration::zero(),
    };
    let wall_span = if all_day {
        Duration::days(wall_span.num_days().clamp(1, MAX_SPAN_DAYS))
    } else {
        wall_span.clamp(Duration::zero(), max_span)
    };
    let margin = Duration::days(WALL_MARGIN_DAYS);
    let (lo, hi) = (from.naive_utc() - wall_span - margin, to.naive_utc() + margin);

    // An all-day series reads a date-time RDATE / EXDATE / RECURRENCE-ID by the date written, or a
    // UTC one by the viewer's date.
    let day_of = |t: &IcsTime| match t {
        IcsTime::Date(d) => *d,
        IcsTime::Wall { time, .. } => time.date(),
        IcsTime::Utc(u) => zones.to_wall(Zone::Local, *u).date(),
    };

    let mut starts = match (&event.rrule, series) {
        (Some(rule), Some(_)) => rule_starts(start, rule, lo, hi, &to_utc),
        _ => vec![start],
    };
    if series.is_some() {
        starts.extend(event.rdates.iter().map(|rdate| match rdate {
            _ if all_day => day_of(rdate).and_time(NaiveTime::MIN),
            IcsTime::Date(d) => d.and_time(start.time()),
            IcsTime::Wall { time, tzid: None } => *time,
            other => zones.to_wall(zone, zones.instant(other, zone)),
        }));
    }
    starts.retain(|t| (lo..=hi).contains(t));
    if starts.is_empty() {
        return Vec::new();
    }
    starts.sort_unstable();
    starts.dedup();

    let span = match &event.end {
        Some(end) if !all_day => (zones.instant(end, zone) - to_utc(start)).clamp(Duration::zero(), max_span),
        _ => wall_span,
    };
    let skip: Vec<Skip> = match series {
        Some(replaced) => event
            .exdates
            .iter()
            .chain(replaced.iter().copied())
            .map(|x| match x {
                _ if all_day => Skip::Day(day_of(x)),
                IcsTime::Date(d) => Skip::Day(*d),
                other => Skip::At(zones.instant(other, zone)),
            })
            .collect(),
        None => Vec::new(),
    };
    starts
        .into_iter()
        .filter_map(|wall| {
            let at = to_utc(wall);
            let skipped = skip.iter().any(|s| match s {
                Skip::Day(d) => wall.date() == *d,
                Skip::At(u) => at == *u,
            });
            let (when, end) = if all_day {
                let end = wall + span;
                (When::AllDay { start: wall.date(), end: end.date() }, to_utc(end))
            } else {
                (When::Timed { start: at, end: at + span }, at + span)
            };
            // A zero-length entry counts when it starts inside the window.
            (!skipped && at < to && (end > from || at >= from)).then_some((at, when))
        })
        .collect()
}

/// Wall-clock starts of `rule` anchored at `dtstart`, in order and limited to [lo, hi]. DTSTART is
/// always the first instance (RFC 5545) and counts toward COUNT even when the rule wouldn't
/// produce it; sub-daily rules yield DTSTART only.
fn rule_starts(
    dtstart: NaiveDateTime,
    rule: &RRule,
    lo: NaiveDateTime,
    hi: NaiveDateTime,
    to_utc: &dyn Fn(NaiveDateTime) -> DateTime<Utc>,
) -> Vec<NaiveDateTime> {
    let mut out = Vec::new();
    if (lo..=hi).contains(&dtstart) {
        out.push(dtstart);
    }
    if matches!(rule.freq, Freq::Hourly | Freq::Minutely | Freq::Secondly) || rule.count == Some(1) {
        return out;
    }
    let times = day_times(rule, dtstart.time());
    let mut seen = 1;
    let mut steps = 0;
    // COUNT is counted from DTSTART, so only open-ended rules may jump ahead to the window.
    let mut k = if rule.count.is_some() { 0 } else { periods_before(rule, dtstart.date(), lo.date()) };
    while steps < MAX_STEPS {
        let Some((first_day, dates)) = period_dates(rule, dtstart.date(), k) else { break };
        if first_day > hi.date() {
            break;
        }
        let candidates = dates.iter().flat_map(|d| times.iter().map(move |t| d.and_time(*t))).collect();
        for t in select_positions(candidates, &rule.by_set_pos) {
            steps += 1;
            if t <= dtstart {
                continue;
            }
            if t > hi || !until_allows(rule.until.as_ref(), t, to_utc) {
                return out;
            }
            if t >= lo {
                out.push(t);
            }
            seen += 1;
            if rule.count.is_some_and(|c| seen >= c) {
                return out;
            }
        }
        steps += 1;
        k += 1;
    }
    out
}

/// Index of the last recurrence period starting on or before `day` (0 when `day` precedes DTSTART).
fn periods_before(rule: &RRule, start: NaiveDate, day: NaiveDate) -> i64 {
    let units = match rule.freq {
        Freq::Daily => (day - start).num_days(),
        Freq::Weekly => (week_start(day, rule.week_start) - week_start(start, rule.week_start)).num_days() / 7,
        Freq::Monthly => month_index(day) - month_index(start),
        _ => i64::from(day.year() - start.year()),
    };
    (units / i64::from(rule.interval)).max(0)
}

/// The first day of recurrence period `k` (counted in INTERVAL steps from DTSTART's period) and
/// the dates the rule picks in it, sorted. None once the period leaves chrono's range.
fn period_dates(rule: &RRule, start: NaiveDate, k: i64) -> Option<(NaiveDate, Vec<NaiveDate>)> {
    let step = k.checked_mul(rule.interval.into())?;
    let (first, mut dates) = match rule.freq {
        Freq::Daily => {
            let day = start.checked_add_signed(Duration::try_days(step)?)?;
            let picked = (rule.by_month_day.is_empty() || month_day_in(day, &rule.by_month_day))
                && (rule.by_day.is_empty() || rule.by_day.iter().any(|&(_, wd)| wd == day.weekday()));
            (day, if picked { vec![day] } else { Vec::new() })
        }
        Freq::Weekly => {
            let first = week_start(start, rule.week_start).checked_add_signed(Duration::try_weeks(step)?)?;
            let days = first.iter_days().take(7).filter(|d| {
                if rule.by_day.is_empty() {
                    d.weekday() == start.weekday()
                } else {
                    rule.by_day.iter().any(|&(_, wd)| wd == d.weekday())
                }
            });
            (first, days.collect())
        }
        Freq::Monthly => {
            let index = month_index(start).checked_add(step)?;
            let year = i32::try_from(index.div_euclid(12)).ok()?;
            let first = NaiveDate::from_ymd_opt(year, index.rem_euclid(12) as u32 + 1, 1)?;
            (first, month_dates(rule, first, start.day()))
        }
        Freq::Yearly => {
            let year = i32::try_from(i64::from(start.year()).checked_add(step)?).ok()?;
            let first = NaiveDate::from_ymd_opt(year, 1, 1)?;
            (first, year_dates(rule, first, start))
        }
        Freq::Hourly | Freq::Minutely | Freq::Secondly => return None,
    };
    if rule.freq != Freq::Yearly && !rule.by_month.is_empty() {
        dates.retain(|d| rule.by_month.contains(&d.month()));
    }
    dates.sort_unstable();
    dates.dedup();
    Some((first, dates))
}

/// Dates picked in the month starting at `first` (MONTHLY, or YEARLY with BYMONTH). `own_day` is
/// DTSTART's day, used when neither BYMONTHDAY nor BYDAY is given.
fn month_dates(rule: &RRule, first: NaiveDate, own_day: u32) -> Vec<NaiveDate> {
    let len = i64::from(first.num_days_in_month());
    let last = first + Duration::days(len - 1);
    if !rule.by_month_day.is_empty() {
        rule.by_month_day
            .iter()
            .filter_map(|&md| {
                let day = if md > 0 { i64::from(md) } else { len + 1 + i64::from(md) };
                u32::try_from(day).ok().and_then(|day| first.with_day(day))
            })
            .filter(|d| rule.by_day.is_empty() || by_day_matches(*d, &rule.by_day, first, last))
            .collect()
    } else if !rule.by_day.is_empty() {
        first.iter_days().take(len as usize).filter(|d| by_day_matches(*d, &rule.by_day, first, last)).collect()
    } else {
        first.with_day(own_day).into_iter().collect()
    }
}

/// Dates a YEARLY rule picks in the year starting at `first`.
fn year_dates(rule: &RRule, first: NaiveDate, start: NaiveDate) -> Vec<NaiveDate> {
    let in_months = |months: &[u32]| -> Vec<NaiveDate> {
        months.iter().filter_map(|&m| first.with_month(m)).flat_map(|month| month_dates(rule, month, start.day())).collect()
    };
    if !rule.by_month.is_empty() {
        in_months(&rule.by_month)
    } else if !rule.by_month_day.is_empty() {
        in_months(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])
    } else if !rule.by_day.is_empty() {
        let len = if first.leap_year() { 366 } else { 365 };
        let last = first + Duration::days(len - 1);
        first.iter_days().take(len as usize).filter(|d| by_day_matches(*d, &rule.by_day, first, last)).collect()
    } else {
        first.with_month(start.month()).and_then(|m| m.with_day(start.day())).into_iter().collect()
    }
}

/// Whether `d` matches a BYDAY entry, counting ordinals (`2MO`, `-1FR`) within [first, last].
fn by_day_matches(d: NaiveDate, by_day: &[(i32, Weekday)], first: NaiveDate, last: NaiveDate) -> bool {
    by_day.iter().any(|&(n, wd)| {
        d.weekday() == wd
            && match n {
                0 => true,
                n if n > 0 => (d - first).num_days() / 7 + 1 == i64::from(n),
                n => (last - d).num_days() / 7 + 1 == -i64::from(n),
            }
    })
}

/// Whether `d` is one of the BYMONTHDAY days.
fn month_day_in(d: NaiveDate, month_days: &[i32]) -> bool {
    let len = i32::from(d.num_days_in_month());
    month_days.iter().any(|&md| (if md > 0 { md } else { len + 1 + md }) == d.day() as i32)
}

/// Times of day each picked date expands to: BYHOUR × BYMINUTE × BYSECOND, each defaulting to
/// DTSTART's own.
fn day_times(rule: &RRule, base: NaiveTime) -> Vec<NaiveTime> {
    let or_own = |list: &[u32], own: u32| if list.is_empty() { vec![own] } else { list.to_vec() };
    let mut times = Vec::new();
    for h in or_own(&rule.by_hour, base.hour()) {
        for m in or_own(&rule.by_minute, base.minute()) {
            for s in or_own(&rule.by_second, base.second()) {
                times.extend(NaiveTime::from_hms_opt(h, m, s));
            }
        }
    }
    times.sort_unstable();
    times.dedup();
    times
}

/// BYSETPOS: picks positions (1-based, negative from the end) of one period's sorted set.
fn select_positions(set: Vec<NaiveDateTime>, positions: &[i32]) -> Vec<NaiveDateTime> {
    if positions.is_empty() {
        return set;
    }
    let len = set.len() as i64;
    let mut picked: Vec<NaiveDateTime> = positions
        .iter()
        .filter_map(|&p| {
            let index = if p > 0 { i64::from(p) - 1 } else { len + i64::from(p) };
            usize::try_from(index).ok().and_then(|i| set.get(i)).copied()
        })
        .collect();
    picked.sort_unstable();
    picked.dedup();
    picked
}

fn until_allows(until: Option<&IcsTime>, t: NaiveDateTime, to_utc: &dyn Fn(NaiveDateTime) -> DateTime<Utc>) -> bool {
    match until {
        None => true,
        Some(IcsTime::Date(d)) => t.date() <= *d,
        Some(IcsTime::Utc(u)) => to_utc(t) <= *u,
        Some(IcsTime::Wall { time, .. }) => t <= *time,
    }
}

fn week_start(d: NaiveDate, week_start: Weekday) -> NaiveDate {
    let back = (d.weekday().num_days_from_monday() + 7 - week_start.num_days_from_monday()) % 7;
    d - Duration::days(back.into())
}

fn month_index(d: NaiveDate) -> i64 {
    i64::from(d.year()) * 12 + i64::from(d.month0())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn cst() -> FixedOffset {
        FixedOffset::east_opt(8 * 3600).unwrap()
    }

    fn at(rfc3339: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(rfc3339).unwrap().with_timezone(&Utc)
    }

    fn date(ymd: &str) -> NaiveDate {
        NaiveDate::parse_from_str(ymd, "%Y-%m-%d").unwrap()
    }

    /// Wraps VTIMEZONE / VEVENT blocks in a VCALENDAR.
    fn feed(body: &str) -> Calendar {
        parse(&format!("BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Glimpse//Test//EN\n{body}\nEND:VCALENDAR\n")).unwrap()
    }

    /// Instances over whole UTC+8 days, `first` to `last` inclusive, viewed from UTC+8.
    fn days(cal: &Calendar, first: &str, last: &str) -> Vec<Occurrence> {
        let midnight = |d: NaiveDate| cst().from_local_datetime(&d.and_time(NaiveTime::MIN)).unwrap().with_timezone(&Utc);
        occurrences(cal, midnight(date(first)), midnight(date(last) + Duration::days(1)), &cst())
    }

    /// `2026-12-08T02:00Z` for timed instances, `2026-12-25` for all-day ones.
    fn starts(list: &[Occurrence]) -> Vec<String> {
        list.iter()
            .map(|o| match o.when {
                When::Timed { start, .. } => start.format("%Y-%m-%dT%H:%MZ").to_string(),
                When::AllDay { start, .. } => start.to_string(),
            })
            .collect()
    }

    fn of(list: &[Occurrence], uid: &str) -> Vec<Occurrence> {
        list.iter().filter(|o| o.uid == uid).cloned().collect()
    }

    const NEW_YORK: &str = "BEGIN:VTIMEZONE
TZID:America/New_York
X-LIC-LOCATION:America/New_York
BEGIN:DAYLIGHT
TZOFFSETFROM:-0500
TZOFFSETTO:-0400
TZNAME:EDT
DTSTART:19700308T020000
RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU
END:DAYLIGHT
BEGIN:STANDARD
TZOFFSETFROM:-0400
TZOFFSETTO:-0500
TZNAME:EST
DTSTART:19701101T020000
RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU
END:STANDARD
END:VTIMEZONE";

    #[test]
    fn google_feed_with_utc_times() {
        let cal = parse(
            r"BEGIN:VCALENDAR
PRODID:-//Google Inc//Google Calendar 70.9054//EN
VERSION:2.0
CALSCALE:GREGORIAN
METHOD:PUBLISH
X-WR-CALNAME:工作
X-WR-TIMEZONE:Asia/Shanghai
BEGIN:VEVENT
DTSTART:20261208T020000Z
DTEND:20261208T030000Z
DTSTAMP:20261201T000000Z
UID:6p1k0c9g6oq3cb9l6dh3ib9k@google.com
CREATED:20261130T081500Z
DESCRIPTION:讨论明年 Q1 计划\n会议链接：https://meet.google.com/abc-defg-hij
LAST-MODIFIED:20261130T081500Z
LOCATION:3 号会议室\, 北楼
SEQUENCE:0
STATUS:CONFIRMED
SUMMARY:季度规划会
TRANSP:OPAQUE
BEGIN:VALARM
ACTION:DISPLAY
DESCRIPTION:This is an event reminder
TRIGGER:-P0DT0H10M0S
END:VALARM
END:VEVENT
BEGIN:VEVENT
DTSTART:20261201T013000Z
DTEND:20261201T020000Z
RRULE:FREQ=WEEKLY;UNTIL=20261222T013000Z;BYDAY=TU
EXDATE:20261215T013000Z
DTSTAMP:20261201T000000Z
UID:1on1-weekly@google.com
SUMMARY:1:1
END:VEVENT
BEGIN:VTODO
UID:todo-1@google.com
SUMMARY:不是日程
DTSTART:20261208T020000Z
END:VTODO
END:VCALENDAR
",
        )
        .unwrap();
        assert_eq!(cal.name.as_deref(), Some("工作"));
        assert_eq!(cal.timezone.as_deref(), Some("Asia/Shanghai"));
        assert_eq!(cal.events.len(), 2);
        let planning = &cal.events[0];
        assert_eq!(planning.location.as_deref(), Some("3 号会议室, 北楼"));
        assert_eq!(planning.description.as_deref(), Some("讨论明年 Q1 计划\n会议链接：https://meet.google.com/abc-defg-hij"));

        let december = days(&cal, "2026-12-01", "2026-12-31");
        assert_eq!(starts(&december), ["2026-12-01T01:30Z", "2026-12-08T01:30Z", "2026-12-08T02:00Z", "2026-12-22T01:30Z"]);
        assert_eq!(december[1].summary, "1:1");
        assert_eq!(december[2].summary, "季度规划会");
        assert_eq!(december[2].when, When::Timed { start: at("2026-12-08T02:00:00Z"), end: at("2026-12-08T03:00:00Z") });
        assert!(days(&cal, "2026-12-09", "2026-12-14").is_empty());
    }

    #[test]
    fn outlook_weekly_series_in_windows_zone_with_exdate() {
        let cal = parse(
            r"BEGIN:VCALENDAR
METHOD:PUBLISH
PRODID:Microsoft Exchange Server 2010
VERSION:2.0
X-WR-CALNAME:日历
BEGIN:VTIMEZONE
TZID:China Standard Time
BEGIN:STANDARD
DTSTART:16010101T000000
TZOFFSETFROM:+0800
TZOFFSETTO:+0800
END:STANDARD
BEGIN:DAYLIGHT
DTSTART:16010101T000000
TZOFFSETFROM:+0800
TZOFFSETTO:+0800
END:DAYLIGHT
END:VTIMEZONE
BEGIN:VEVENT
DESCRIPTION:每周一三五的组内同步\n
RRULE:FREQ=WEEKLY;UNTIL=20261231T013000Z;INTERVAL=1;BYDAY=MO,WE,FR;WKST=SU
EXDATE;TZID=China Standard Time:20261209T093000
UID:040000008200E00074C5B7101A82E0080000000050B5E2C1E86BDB010000000000000000100000
 00A1B2C3D4E5F60718293A4B5C6D7E8F90
SUMMARY;LANGUAGE=zh-CN:组内站会
DTSTART;TZID=China Standard Time:20261116T093000
DTEND;TZID=China Standard Time:20261116T094500
CLASS:PUBLIC
PRIORITY:5
DTSTAMP:20261201T020000Z
TRANSP:OPAQUE
STATUS:CONFIRMED
SEQUENCE:0
LOCATION;LANGUAGE=zh-CN:Microsoft Teams 会议
X-MICROSOFT-CDO-APPT-SEQUENCE:0
X-MICROSOFT-CDO-BUSYSTATUS:BUSY
BEGIN:VALARM
DESCRIPTION:REMINDER
TRIGGER;RELATED=START:-PT15M
ACTION:DISPLAY
END:VALARM
END:VEVENT
END:VCALENDAR
",
        )
        .unwrap();
        let event = &cal.events[0];
        assert_eq!(event.uid, "040000008200E00074C5B7101A82E0080000000050B5E2C1E86BDB01000000000000000010000000A1B2C3D4E5F60718293A4B5C6D7E8F90");
        let rule = event.rrule.as_ref().unwrap();
        assert_eq!(rule.by_day, [(0, Weekday::Mon), (0, Weekday::Wed), (0, Weekday::Fri)]);
        assert_eq!(rule.week_start, Weekday::Sun);
        assert_eq!(event.description.as_deref(), Some("每周一三五的组内同步"));

        // The feed's VTIMEZONE decides, whatever the viewer's zone.
        let week = occurrences(&cal, at("2026-12-06T16:00:00Z"), at("2026-12-13T16:00:00Z"), &Utc);
        assert_eq!(starts(&week), ["2026-12-07T01:30Z", "2026-12-11T01:30Z"]);
        assert_eq!(week[0].when, When::Timed { start: at("2026-12-07T01:30:00Z"), end: at("2026-12-07T01:45:00Z") });
        assert_eq!(week[0].location.as_deref(), Some("Microsoft Teams 会议"));

        let year_end = occurrences(&cal, at("2026-12-27T16:00:00Z"), at("2027-01-10T16:00:00Z"), &Utc);
        assert_eq!(starts(&year_end), ["2026-12-28T01:30Z", "2026-12-30T01:30Z"]);
    }

    #[test]
    fn all_day_and_multi_day_events() {
        let cal = feed(
            "BEGIN:VEVENT
UID:national-day-2026@holiday.example.cn
DTSTART;VALUE=DATE:20261001
DTEND;VALUE=DATE:20261009
SUMMARY:国庆节假期
END:VEVENT
BEGIN:VEVENT
UID:xmas@example.com
DTSTART;VALUE=DATE:20261225
SUMMARY:圣诞节
END:VEVENT
BEGIN:VEVENT
UID:party@example.com
DTSTART;TZID=Asia/Shanghai:20261225T000000
DTEND;TZID=Asia/Shanghai:20261225T010000
SUMMARY:午夜派对
END:VEVENT
BEGIN:VEVENT
UID:trip@example.com
DTSTART;VALUE=DATE:20261228
DURATION:P1W
SUMMARY:出差
END:VEVENT",
        );
        let holiday = days(&cal, "2026-10-05", "2026-10-05");
        assert_eq!(holiday.len(), 1);
        assert_eq!(holiday[0].when, When::AllDay { start: date("2026-10-01"), end: date("2026-10-09") });
        assert!(days(&cal, "2026-10-09", "2026-10-09").is_empty());
        assert!(days(&cal, "2026-09-30", "2026-09-30").is_empty());

        // No DTEND: one day. Same start as a timed entry: the all-day one comes first.
        let christmas = days(&cal, "2026-12-25", "2026-12-25");
        assert_eq!(christmas.iter().map(|o| o.summary.as_str()).collect::<Vec<_>>(), ["圣诞节", "午夜派对"]);
        assert_eq!(christmas[0].when, When::AllDay { start: date("2026-12-25"), end: date("2026-12-26") });
        assert!(of(&days(&cal, "2026-12-24", "2026-12-24"), "xmas@example.com").is_empty());

        // All-day dates follow the viewer's zone.
        let utc_view = occurrences(&cal, at("2026-12-25T00:00:00Z"), at("2026-12-26T00:00:00Z"), &Utc);
        assert_eq!(of(&utc_view, "xmas@example.com").len(), 1);

        let trip = of(&days(&cal, "2027-01-03", "2027-01-03"), "trip@example.com");
        assert_eq!(trip[0].when, When::AllDay { start: date("2026-12-28"), end: date("2027-01-04") });
        assert!(of(&days(&cal, "2027-01-04", "2027-01-04"), "trip@example.com").is_empty());
    }

    #[test]
    fn count_counts_from_dtstart_and_until_is_inclusive() {
        let cal = feed(
            "BEGIN:VEVENT
UID:swim@example.com
SUMMARY:游泳课
DTSTART;TZID=Asia/Shanghai:20261101T190000
DTEND;TZID=Asia/Shanghai:20261101T200000
RRULE:FREQ=DAILY;INTERVAL=3;COUNT=12
END:VEVENT
BEGIN:VEVENT
UID:book-club@example.com
SUMMARY:读书会
DTSTART:20261103T120000Z
DTEND:20261103T130000Z
RRULE:FREQ=WEEKLY;UNTIL=20261124T120000Z
END:VEVENT
BEGIN:VEVENT
UID:camp@example.com
SUMMARY:训练营
DTSTART;VALUE=DATE:20261201
RRULE:FREQ=DAILY;UNTIL=20261203
END:VEVENT",
        );
        // Twelve instances every three days from Nov 1: only the last two fall in December.
        let december = days(&cal, "2026-12-01", "2026-12-31");
        assert_eq!(starts(&of(&december, "swim@example.com")), ["2026-12-01T11:00Z", "2026-12-04T11:00Z"]);
        assert_eq!(starts(&of(&december, "camp@example.com")), ["2026-12-01", "2026-12-02", "2026-12-03"]);
        assert!(of(&december, "book-club@example.com").is_empty());

        let november = days(&cal, "2026-11-01", "2026-11-30");
        assert_eq!(of(&november, "swim@example.com").len(), 10);
        assert_eq!(
            starts(&of(&november, "book-club@example.com")),
            ["2026-11-03T12:00Z", "2026-11-10T12:00Z", "2026-11-17T12:00Z", "2026-11-24T12:00Z"]
        );
    }

    #[test]
    fn last_friday_of_the_month_both_ways() {
        let cal = feed(
            "BEGIN:VEVENT
UID:review-a@example.com
SUMMARY:月度复盘
DTSTART;TZID=Asia/Shanghai:20260130T160000
DTEND;TZID=Asia/Shanghai:20260130T170000
RRULE:FREQ=MONTHLY;BYDAY=-1FR
END:VEVENT
BEGIN:VEVENT
UID:review-b@example.com
SUMMARY:月度复盘
DTSTART;TZID=Asia/Shanghai:20260130T160000
DTEND;TZID=Asia/Shanghai:20260130T170000
RRULE:FREQ=MONTHLY;BYDAY=FR;BYSETPOS=-1
END:VEVENT
BEGIN:VEVENT
UID:payday@example.com
SUMMARY:最后一个工作日
DTSTART;VALUE=DATE:20260130
RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=4
END:VEVENT",
        );
        let year = days(&cal, "2026-01-01", "2026-12-31");
        let expected = [
            "2026-01-30", "2026-02-27", "2026-03-27", "2026-04-24", "2026-05-29", "2026-06-26", "2026-07-31", "2026-08-28",
            "2026-09-25", "2026-10-30", "2026-11-27", "2026-12-25",
        ];
        for uid in ["review-a@example.com", "review-b@example.com"] {
            let found = of(&year, uid);
            let local_days: Vec<String> = found
                .iter()
                .map(|o| match o.when {
                    When::Timed { start, .. } => start.with_timezone(&cst()).format("%Y-%m-%d %H:%M").to_string(),
                    When::AllDay { .. } => unreachable!(),
                })
                .collect();
            assert_eq!(local_days, expected.map(|d| format!("{d} 16:00")), "{uid}");
        }
        assert_eq!(starts(&of(&year, "payday@example.com")), ["2026-01-30", "2026-02-27", "2026-03-31", "2026-04-30"]);
    }

    #[test]
    fn yearly_birthdays_and_leap_days() {
        let cal = feed(
            "BEGIN:VEVENT
UID:leap-birthday@example.com
SUMMARY:小林生日
DTSTART;VALUE=DATE:20240229
RRULE:FREQ=YEARLY
END:VEVENT
BEGIN:VEVENT
UID:mom-birthday@example.com
SUMMARY:妈妈生日
DTSTART;VALUE=DATE:19650815
DTEND;VALUE=DATE:19650816
RRULE:FREQ=YEARLY
END:VEVENT
BEGIN:VEVENT
UID:thanksgiving@example.com
SUMMARY:感恩节
DTSTART;VALUE=DATE:20241128
RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=4TH
END:VEVENT",
        );
        let decade = days(&cal, "2024-01-01", "2033-12-31");
        assert_eq!(starts(&of(&decade, "leap-birthday@example.com")), ["2024-02-29", "2028-02-29", "2032-02-29"]);
        assert_eq!(of(&decade, "mom-birthday@example.com").len(), 10);
        assert_eq!(starts(&of(&days(&cal, "2026-08-01", "2026-08-31"), "mom-birthday@example.com")), ["2026-08-15"]);
        assert_eq!(starts(&of(&days(&cal, "2026-11-01", "2027-11-30"), "thanksgiving@example.com")), ["2026-11-26", "2027-11-25"]);
    }

    #[test]
    fn negative_month_day_is_the_last_day() {
        let cal = feed(
            "BEGIN:VEVENT
UID:rent@example.com
SUMMARY:交房租
DTSTART;VALUE=DATE:20260131
RRULE:FREQ=MONTHLY;BYMONTHDAY=-1
EXDATE;VALUE=DATE:20260331
END:VEVENT",
        );
        assert_eq!(
            starts(&days(&cal, "2026-01-01", "2026-06-30")),
            ["2026-01-31", "2026-02-28", "2026-04-30", "2026-05-31", "2026-06-30"]
        );
        assert_eq!(starts(&days(&cal, "2028-02-01", "2028-02-29")), ["2028-02-29"]);
    }

    #[test]
    fn recurrence_id_moves_and_cancels_instances() {
        let cal = feed(
            "BEGIN:VEVENT
UID:standup@example.com
SUMMARY:每日站会
LOCATION:A 区
DTSTART;TZID=Asia/Shanghai:20261207T100000
DTEND;TZID=Asia/Shanghai:20261207T101500
RRULE:FREQ=DAILY;COUNT=5
END:VEVENT
BEGIN:VEVENT
UID:standup@example.com
RECURRENCE-ID;TZID=Asia/Shanghai:20261208T100000
SUMMARY:每日站会（改到下午）
LOCATION:B 区
DTSTART;TZID=Asia/Shanghai:20261208T150000
DTEND;TZID=Asia/Shanghai:20261208T151500
SEQUENCE:1
END:VEVENT
BEGIN:VEVENT
UID:standup@example.com
RECURRENCE-ID:20261210T020000Z
SUMMARY:每日站会
DTSTART;TZID=Asia/Shanghai:20261210T100000
DTEND;TZID=Asia/Shanghai:20261210T101500
STATUS:CANCELLED
END:VEVENT
BEGIN:VEVENT
UID:standup@example.com
RECURRENCE-ID;TZID=Asia/Shanghai:20261211T100000
SUMMARY:每日站会（提前到周日）
DTSTART;TZID=Asia/Shanghai:20261206T100000
DTEND;TZID=Asia/Shanghai:20261206T101500
END:VEVENT",
        );
        let week = days(&cal, "2026-12-07", "2026-12-13");
        assert_eq!(starts(&week), ["2026-12-07T02:00Z", "2026-12-08T07:00Z", "2026-12-09T02:00Z"]);
        assert_eq!(week[1].summary, "每日站会（改到下午）");
        assert_eq!(week[1].location.as_deref(), Some("B 区"));
        assert_eq!(week[1].when, When::Timed { start: at("2026-12-08T07:00:00Z"), end: at("2026-12-08T07:15:00Z") });

        // The instance moved out of the window is gone; the one moved into another day shows there.
        let sunday = days(&cal, "2026-12-06", "2026-12-06");
        assert_eq!(starts(&sunday), ["2026-12-06T02:00Z"]);
        assert_eq!(sunday[0].summary, "每日站会（提前到周日）");
    }

    #[test]
    fn new_york_series_keeps_local_nine_across_dst() {
        let cal = feed(&format!(
            "{NEW_YORK}
BEGIN:VEVENT
UID:ny-sync@example.com
SUMMARY:纽约同步会
DTSTART;TZID=America/New_York:20260223T090000
DTEND;TZID=America/New_York:20260223T093000
RRULE:FREQ=WEEKLY;BYDAY=MO
END:VEVENT"
        ));
        let spring = occurrences(&cal, at("2026-03-01T00:00:00Z"), at("2026-03-17T00:00:00Z"), &cst());
        assert_eq!(starts(&spring), ["2026-03-02T14:00Z", "2026-03-09T13:00Z", "2026-03-16T13:00Z"]);
        let autumn = occurrences(&cal, at("2026-10-25T00:00:00Z"), at("2026-11-10T00:00:00Z"), &cst());
        assert_eq!(starts(&autumn), ["2026-10-26T13:00Z", "2026-11-02T14:00Z", "2026-11-09T14:00Z"]);
        assert_eq!(autumn[1].when, When::Timed { start: at("2026-11-02T14:00:00Z"), end: at("2026-11-02T14:30:00Z") });

        // A time in the spring-forward gap reads with the old offset; a repeated one as its first pass.
        let zones = Zones { defined: &cal.zones, local: &Utc };
        let ny = zones.zone(Some("America/New_York"));
        let wall = |s: &str| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap();
        assert_eq!(zones.to_utc(ny, wall("2026-03-08 01:59")), at("2026-03-08T06:59:00Z"));
        assert_eq!(zones.to_utc(ny, wall("2026-03-08 02:30")), at("2026-03-08T07:30:00Z"));
        assert_eq!(zones.to_utc(ny, wall("2026-03-08 03:00")), at("2026-03-08T07:00:00Z"));
        assert_eq!(zones.to_utc(ny, wall("2026-11-01 01:30")), at("2026-11-01T05:30:00Z"));
        assert_eq!(zones.to_utc(ny, wall("2026-11-01 02:00")), at("2026-11-01T07:00:00Z"));
        assert_eq!(zones.to_wall(ny, at("2026-11-01T06:30:00Z")), wall("2026-11-01 01:30"));
        assert_eq!(zones.to_wall(ny, at("2026-03-08T07:00:00Z")), wall("2026-03-08 03:00"));
    }

    #[test]
    fn historical_vtimezone_rules_end_at_until() {
        // iCloud style: the pre-2007 US rules end with UNTIL, the current ones start in 2007.
        let cal = feed(
            "BEGIN:VTIMEZONE
TZID:America/New_York
BEGIN:DAYLIGHT
TZOFFSETFROM:-0500
RRULE:FREQ=YEARLY;UNTIL=20060402T070000Z;BYMONTH=4;BYDAY=1SU
DTSTART:19870405T020000
TZNAME:EDT
TZOFFSETTO:-0400
END:DAYLIGHT
BEGIN:STANDARD
TZOFFSETFROM:-0400
RRULE:FREQ=YEARLY;UNTIL=20061029T060000Z;BYMONTH=10;BYDAY=-1SU
DTSTART:19671029T020000
TZNAME:EST
TZOFFSETTO:-0500
END:STANDARD
BEGIN:DAYLIGHT
TZOFFSETFROM:-0500
RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU
DTSTART:20070311T020000
TZNAME:EDT
TZOFFSETTO:-0400
END:DAYLIGHT
BEGIN:STANDARD
TZOFFSETFROM:-0400
RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU
DTSTART:20071104T020000
TZNAME:EST
TZOFFSETTO:-0500
END:STANDARD
END:VTIMEZONE",
        );
        let zones = Zones { defined: &cal.zones, local: &Utc };
        let ny = zones.zone(Some("America/New_York"));
        let nine = |d: &str| zones.to_utc(ny, date(d).and_hms_opt(9, 0, 0).unwrap());
        assert_eq!(nine("2005-03-28"), at("2005-03-28T14:00:00Z"));
        assert_eq!(nine("2005-04-04"), at("2005-04-04T13:00:00Z"));
        assert_eq!(nine("2005-10-31"), at("2005-10-31T14:00:00Z"));
        assert_eq!(nine("2026-03-09"), at("2026-03-09T13:00:00Z"));
        assert_eq!(nine("2026-12-01"), at("2026-12-01T14:00:00Z"));
    }

    #[test]
    fn rfc_5545_week_start_example() {
        let series = |wkst: &str| {
            feed(&format!(
                "{NEW_YORK}
BEGIN:VEVENT
UID:wkst@example.com
SUMMARY:WKST
DTSTART;TZID=America/New_York:19970805T090000
RRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST={wkst}
END:VEVENT"
            ))
        };
        let august = |cal: &Calendar| starts(&occurrences(cal, at("1997-08-01T00:00:00Z"), at("1997-10-01T00:00:00Z"), &Utc));
        assert_eq!(august(&series("MO")), ["1997-08-05T13:00Z", "1997-08-10T13:00Z", "1997-08-19T13:00Z", "1997-08-24T13:00Z"]);
        assert_eq!(august(&series("SU")), ["1997-08-05T13:00Z", "1997-08-17T13:00Z", "1997-08-19T13:00Z", "1997-08-31T13:00Z"]);
    }

    #[test]
    fn rfc_5545_recurrence_examples() {
        // (DTSTART in New York, RRULE and friends, expected local dates, whether the list is complete)
        let cases: &[(&str, &str, &[&str], bool)] = &[
            ("19970902T090000", "RRULE:FREQ=DAILY;COUNT=10", &["1997-09-02", "1997-09-03", "1997-09-04", "1997-09-05", "1997-09-06", "1997-09-07", "1997-09-08", "1997-09-09", "1997-09-10", "1997-09-11"], true),
            ("19970902T090000", "RRULE:FREQ=DAILY;INTERVAL=2", &["1997-09-02", "1997-09-04", "1997-09-06", "1997-09-08"], false),
            ("19970902T090000", "RRULE:FREQ=DAILY;INTERVAL=10;COUNT=5", &["1997-09-02", "1997-09-12", "1997-09-22", "1997-10-02", "1997-10-12"], true),
            ("19970902T090000", "RRULE:FREQ=WEEKLY;COUNT=10", &["1997-09-02", "1997-09-09", "1997-09-16", "1997-09-23", "1997-09-30", "1997-10-07", "1997-10-14", "1997-10-21", "1997-10-28", "1997-11-04"], true),
            (
                "19970901T090000",
                "RRULE:FREQ=WEEKLY;INTERVAL=2;UNTIL=19971224T000000Z;WKST=SU;BYDAY=MO,WE,FR",
                &[
                    "1997-09-01", "1997-09-03", "1997-09-05", "1997-09-15", "1997-09-17", "1997-09-19", "1997-09-29", "1997-10-01", "1997-10-03",
                    "1997-10-13", "1997-10-15", "1997-10-17", "1997-10-27", "1997-10-29", "1997-10-31", "1997-11-10", "1997-11-12", "1997-11-14",
                    "1997-11-24", "1997-11-26", "1997-11-28", "1997-12-08", "1997-12-10", "1997-12-12", "1997-12-22",
                ],
                true,
            ),
            ("19970905T090000", "RRULE:FREQ=MONTHLY;COUNT=10;BYDAY=1FR", &["1997-09-05", "1997-10-03", "1997-11-07", "1997-12-05", "1998-01-02", "1998-02-06", "1998-03-06", "1998-04-03", "1998-05-01", "1998-06-05"], true),
            ("19970907T090000", "RRULE:FREQ=MONTHLY;INTERVAL=2;COUNT=10;BYDAY=1SU,-1SU", &["1997-09-07", "1997-09-28", "1997-11-02", "1997-11-30", "1998-01-04", "1998-01-25", "1998-03-01", "1998-03-29", "1998-05-03", "1998-05-31"], true),
            ("19970922T090000", "RRULE:FREQ=MONTHLY;COUNT=6;BYDAY=-2MO", &["1997-09-22", "1997-10-20", "1997-11-17", "1997-12-22", "1998-01-19", "1998-02-16"], true),
            ("19970928T090000", "RRULE:FREQ=MONTHLY;BYMONTHDAY=-3", &["1997-09-28", "1997-10-29", "1997-11-28", "1997-12-29", "1998-01-29", "1998-02-26"], false),
            ("19970902T090000", "RRULE:FREQ=MONTHLY;COUNT=10;BYMONTHDAY=2,15", &["1997-09-02", "1997-09-15", "1997-10-02", "1997-10-15", "1997-11-02", "1997-11-15", "1997-12-02", "1997-12-15", "1998-01-02", "1998-01-15"], true),
            ("19970930T090000", "RRULE:FREQ=MONTHLY;COUNT=10;BYMONTHDAY=1,-1", &["1997-09-30", "1997-10-01", "1997-10-31", "1997-11-01", "1997-11-30", "1997-12-01", "1997-12-31", "1998-01-01", "1998-01-31", "1998-02-01"], true),
            ("19970910T090000", "RRULE:FREQ=MONTHLY;INTERVAL=18;COUNT=10;BYMONTHDAY=10,11,12,13,14,15", &["1997-09-10", "1997-09-11", "1997-09-12", "1997-09-13", "1997-09-14", "1997-09-15", "1999-03-10", "1999-03-11", "1999-03-12", "1999-03-13"], true),
            ("19970902T090000", "RRULE:FREQ=MONTHLY;INTERVAL=2;BYDAY=TU", &["1997-09-02", "1997-09-09", "1997-09-16", "1997-09-23", "1997-09-30", "1997-11-04", "1997-11-11", "1997-11-18", "1997-11-25", "1998-01-06", "1998-01-13", "1998-01-20", "1998-01-27", "1998-03-03"], false),
            ("19970610T090000", "RRULE:FREQ=YEARLY;COUNT=10;BYMONTH=6,7", &["1997-06-10", "1997-07-10", "1998-06-10", "1998-07-10", "1999-06-10", "1999-07-10", "2000-06-10", "2000-07-10", "2001-06-10", "2001-07-10"], true),
            ("19970310T090000", "RRULE:FREQ=YEARLY;INTERVAL=2;COUNT=10;BYMONTH=1,2,3", &["1997-03-10", "1999-01-10", "1999-02-10", "1999-03-10", "2001-01-10", "2001-02-10", "2001-03-10", "2003-01-10", "2003-02-10", "2003-03-10"], true),
            ("19970519T090000", "RRULE:FREQ=YEARLY;BYDAY=20MO", &["1997-05-19", "1998-05-18", "1999-05-17"], false),
            ("19970313T090000", "RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=TH", &["1997-03-13", "1997-03-20", "1997-03-27", "1998-03-05", "1998-03-12", "1998-03-19", "1998-03-26", "1999-03-04"], false),
            (
                "19970605T090000",
                "RRULE:FREQ=YEARLY;BYDAY=TH;BYMONTH=6,7,8",
                &[
                    "1997-06-05", "1997-06-12", "1997-06-19", "1997-06-26", "1997-07-03", "1997-07-10", "1997-07-17", "1997-07-24", "1997-07-31",
                    "1997-08-07", "1997-08-14", "1997-08-21", "1997-08-28", "1998-06-04",
                ],
                false,
            ),
            ("19970902T090000", "RRULE:FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13\nEXDATE;TZID=America/New_York:19970902T090000", &["1998-02-13", "1998-03-13", "1998-11-13", "1999-08-13", "2000-10-13"], false),
            ("19970913T090000", "RRULE:FREQ=MONTHLY;BYDAY=SA;BYMONTHDAY=7,8,9,10,11,12,13", &["1997-09-13", "1997-10-11", "1997-11-08", "1997-12-13", "1998-01-10", "1998-02-07", "1998-03-07", "1998-04-11", "1998-05-09", "1998-06-13"], false),
            ("19961105T090000", "RRULE:FREQ=YEARLY;INTERVAL=4;BYMONTH=11;BYDAY=TU;BYMONTHDAY=2,3,4,5,6,7,8", &["1996-11-05", "2000-11-07", "2004-11-02"], false),
            ("19970904T090000", "RRULE:FREQ=MONTHLY;COUNT=3;BYDAY=TU,WE,TH;BYSETPOS=3", &["1997-09-04", "1997-10-07", "1997-11-06"], true),
            ("19970929T090000", "RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-2", &["1997-09-29", "1997-10-30", "1997-11-27", "1997-12-30", "1998-01-29", "1998-02-26", "1998-03-30"], false),
            ("20070115T090000", "RRULE:FREQ=MONTHLY;BYMONTHDAY=15,30;COUNT=5", &["2007-01-15", "2007-01-30", "2007-02-15", "2007-03-15", "2007-03-30"], true),
        ];
        for (dtstart, rule, expected, complete) in cases {
            let cal = feed(&format!(
                "{NEW_YORK}\nBEGIN:VEVENT\nUID:rfc@example.com\nSUMMARY:RFC\nDTSTART;TZID=America/New_York:{dtstart}\n{rule}\nEND:VEVENT"
            ));
            let found = occurrences(&cal, at("1996-01-01T00:00:00Z"), at("2008-01-01T00:00:00Z"), &Utc);
            let shown = if *complete { found.len() } else { expected.len() };
            let local_dates: Vec<String> = found
                .iter()
                .take(shown)
                .map(|o| match o.when {
                    // 09:00 in New York is 13:00 or 14:00 UTC on the same date.
                    When::Timed { start, .. } if matches!(start.hour(), 13 | 14) => start.format("%Y-%m-%d").to_string(),
                    other => panic!("{rule}: unexpected {other:?}"),
                })
                .collect();
            assert_eq!(local_dates, *expected, "{rule}");
        }

        // Every day in January for three years, as a YEARLY and as a DAILY rule.
        for rule in ["FREQ=YEARLY;UNTIL=20000131T140000Z;BYMONTH=1;BYDAY=SU,MO,TU,WE,TH,FR,SA", "FREQ=DAILY;UNTIL=20000131T140000Z;BYMONTH=1"] {
            let cal = feed(&format!(
                "{NEW_YORK}\nBEGIN:VEVENT\nUID:january@example.com\nDTSTART;TZID=America/New_York:19980101T090000\nRRULE:{rule}\nEND:VEVENT"
            ));
            let found = starts(&occurrences(&cal, at("1997-01-01T00:00:00Z"), at("2001-01-01T00:00:00Z"), &Utc));
            assert_eq!(found.len(), 93, "{rule}");
            assert_eq!((found[0].as_str(), found[92].as_str()), ("1998-01-01T14:00Z", "2000-01-31T14:00Z"), "{rule}");
            assert!(found.iter().all(|s| s[5..7] == *"01"), "{rule}");
        }
    }

    #[test]
    fn all_day_series_reads_date_time_exceptions_by_day() {
        // Outlook writes these as local midnights; other tools as UTC instants.
        let cal = feed(
            "BEGIN:VEVENT
UID:gym@example.com
SUMMARY:健身打卡
DTSTART;VALUE=DATE:20261207
RRULE:FREQ=DAILY;COUNT=7
EXDATE;TZID=China Standard Time:20261208T000000
EXDATE:20261209T160000Z
RDATE:20261220T150000Z
END:VEVENT",
        );
        assert_eq!(
            starts(&days(&cal, "2026-12-01", "2026-12-31")),
            ["2026-12-07", "2026-12-09", "2026-12-11", "2026-12-12", "2026-12-13", "2026-12-20"]
        );
    }

    #[test]
    fn folding_escapes_bom_and_crlf() {
        let text = "\u{feff}BEGIN:VCALENDAR
VERSION:2.0
X-WR-CALNAME:家庭\\, 朋友
BEGIN:VEVENT
uid:fold@example.com
dtstart;tzid=\"Asia/Shanghai\":20261212T190000
dtend;TZID=\"Asia/Shanghai\";X-NOTE=\"a:b;c\":20261212T210000
SUMMARY:周末聚餐：带上
  蛋糕\\; 别迟到
DESCRIPTION:第一行\\n第二行\\N第三行 C:\\\\Users
\t续行
LOCATION;LANGUAGE=zh-CN:海底捞（万象城店）
END:VEVENT
END:VCALENDAR
"
        .replace('\n', "\r\n");
        let cal = parse(&text).unwrap();
        assert_eq!(cal.name.as_deref(), Some("家庭, 朋友"));
        let event = &cal.events[0];
        assert_eq!(event.uid, "fold@example.com");
        assert_eq!(event.summary, "周末聚餐：带上 蛋糕; 别迟到");
        assert_eq!(event.description.as_deref(), Some("第一行\n第二行\n第三行 C:\\Users续行"));
        assert_eq!(event.location.as_deref(), Some("海底捞（万象城店）"));
        assert_eq!(event.start, IcsTime::Wall { time: date("2026-12-12").and_hms_opt(19, 0, 0).unwrap(), tzid: Some("Asia/Shanghai".into()) });
        let found = days(&cal, "2026-12-12", "2026-12-12");
        assert_eq!(found[0].when, When::Timed { start: at("2026-12-12T11:00:00Z"), end: at("2026-12-12T13:00:00Z") });
    }

    #[test]
    fn parse_bytes_rejoins_characters_split_by_folding() {
        let summary_line = "SUMMARY:会议纪要整理".as_bytes();
        // Fold inside the three bytes of "议".
        let split = "SUMMARY:会".len() + 1;
        let mut body = b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:bytes@example.com\r\nDTSTART:20261208T020000Z\r\n".to_vec();
        body.extend_from_slice(&summary_line[..split]);
        body.extend_from_slice(b"\r\n ");
        body.extend_from_slice(&summary_line[split..]);
        body.extend_from_slice(b"\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
        assert_eq!(parse_bytes(&body).unwrap().events[0].summary, "会议纪要整理");
        assert_ne!(parse(&String::from_utf8_lossy(&body)).unwrap().events[0].summary, "会议纪要整理");
    }

    #[test]
    fn bad_input_is_rejected_and_bad_events_skipped() {
        assert!(parse("").unwrap_err().contains("BEGIN:VCALENDAR"));
        assert!(parse("<!DOCTYPE html><html><body>Sign in</body></html>").unwrap_err().contains("网页"));
        assert!(parse("BEGIN:VCARD\nFN:张三\nEND:VCARD\n").is_err());
        assert!(parse("{\"error\":\"not found\"}").is_err());

        let cal = feed(
            "BEGIN:VEVENT
UID:no-start@example.com
SUMMARY:没有开始时间
END:VEVENT
BEGIN:VEVENT
UID:bad-start@example.com
DTSTART:2026-12-08 10:00
SUMMARY:格式错误
END:VEVENT
BEGIN:VEVENT
UID:bad-hour@example.com
DTSTART:20261208T250000Z
SUMMARY:不存在的时刻
END:VEVENT
BEGIN:VEVENT
UID:bad-rule@example.com
DTSTART:20261208T020000Z
RRULE:FREQ=FORTNIGHTLY
DTEND:garbage
SUMMARY:规则坏了也保留首个实例
END:VEVENT
BEGIN:VEVENT
UID:good@example.com
DTSTART:20261208T030000Z
SUMMARY:正常事件
END:VEVENT
END:VEVENT
BEGIN:VEVENT
UID:truncated@example.com
DTSTART:20261208T040000Z",
        );
        let uids: Vec<&str> = cal.events.iter().map(|e| e.uid.as_str()).collect();
        assert_eq!(uids, ["bad-rule@example.com", "good@example.com"]);
        assert_eq!(cal.events[0].rrule, None);
        assert_eq!(starts(&days(&cal, "2026-12-01", "2026-12-31")), ["2026-12-08T02:00Z", "2026-12-08T03:00Z"]);

        // A feed cut off before END:VCALENDAR keeps its complete events.
        let cut = parse("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nDTSTART:20261208T020000Z\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\n").unwrap();
        assert_eq!(cut.events.len(), 1);
    }

    #[test]
    fn zone_fallbacks() {
        let cal = feed(
            "BEGIN:VEVENT
UID:windows@example.com
SUMMARY:Windows 时区名
DTSTART;TZID=China Standard Time:20261208T090000
END:VEVENT
BEGIN:VEVENT
UID:mozilla@example.com
SUMMARY:带前缀的时区
DTSTART;TZID=/mozilla.org/20050126_1/Asia/Tokyo:20261208T090000
END:VEVENT
BEGIN:VEVENT
UID:etc@example.com
SUMMARY:Etc 时区
DTSTART;TZID=Etc/GMT-8:20261208T090000
END:VEVENT
BEGIN:VEVENT
UID:kolkata@example.com
SUMMARY:半小时偏移
DTSTART;TZID=Asia/Kolkata:20261208T090000
END:VEVENT
BEGIN:VEVENT
UID:unknown@example.com
SUMMARY:未知时区
DTSTART;TZID=Mars/Olympus_Mons:20261208T090000
END:VEVENT
BEGIN:VEVENT
UID:floating@example.com
SUMMARY:浮动时间
DTSTART:20261208T090000
END:VEVENT",
        );
        let when = |local: &dyn Fn(&Calendar) -> Vec<Occurrence>, uid: &str| starts(&of(&local(&cal), uid));
        let viewed_from_utc = |c: &Calendar| occurrences(c, at("2026-12-07T00:00:00Z"), at("2026-12-10T00:00:00Z"), &Utc);
        let viewed_from_cst = |c: &Calendar| occurrences(c, at("2026-12-07T00:00:00Z"), at("2026-12-10T00:00:00Z"), &cst());
        assert_eq!(when(&viewed_from_utc, "windows@example.com"), ["2026-12-08T01:00Z"]);
        assert_eq!(when(&viewed_from_utc, "mozilla@example.com"), ["2026-12-08T00:00Z"]);
        assert_eq!(when(&viewed_from_utc, "etc@example.com"), ["2026-12-08T01:00Z"]);
        assert_eq!(when(&viewed_from_utc, "kolkata@example.com"), ["2026-12-08T03:30Z"]);
        assert_eq!(when(&viewed_from_utc, "unknown@example.com"), ["2026-12-08T09:00Z"]);
        assert_eq!(when(&viewed_from_cst, "unknown@example.com"), ["2026-12-08T01:00Z"]);
        assert_eq!(when(&viewed_from_utc, "floating@example.com"), ["2026-12-08T09:00Z"]);
        assert_eq!(when(&viewed_from_cst, "floating@example.com"), ["2026-12-08T01:00Z"]);
        assert_eq!(fixed_offset("Etc/GMT+5"), Some(-5 * 3600));
        assert_eq!(fixed_offset("GMT Standard Time"), None);
        assert_eq!(fixed_offset("America/New_York"), None);
    }

    #[test]
    fn durations_spans_and_window_edges() {
        let cal = feed(
            "BEGIN:VEVENT
UID:focus@example.com
SUMMARY:专注时间
DTSTART;TZID=Asia/Shanghai:20261208T140000
DURATION:PT1H30M
END:VEVENT
BEGIN:VEVENT
UID:night@example.com
SUMMARY:夜班
DTSTART;TZID=Asia/Shanghai:20261207T230000
DTEND;TZID=Asia/Shanghai:20261208T070000
END:VEVENT
BEGIN:VEVENT
UID:deadline@example.com
SUMMARY:截止
DTSTART;TZID=Asia/Shanghai:20261208T000000
END:VEVENT
BEGIN:VEVENT
UID:next-midnight@example.com
SUMMARY:次日零点
DTSTART;TZID=Asia/Shanghai:20261209T000000
END:VEVENT
BEGIN:VEVENT
UID:backwards@example.com
SUMMARY:结束早于开始
DTSTART;TZID=Asia/Shanghai:20261208T100000
DTEND;TZID=Asia/Shanghai:20261208T090000
END:VEVENT",
        );
        let day = days(&cal, "2026-12-08", "2026-12-08");
        assert_eq!(
            day.iter().map(|o| o.uid.as_str()).collect::<Vec<_>>(),
            ["night@example.com", "deadline@example.com", "backwards@example.com", "focus@example.com"]
        );
        assert_eq!(of(&day, "focus@example.com")[0].when, When::Timed { start: at("2026-12-08T06:00:00Z"), end: at("2026-12-08T07:30:00Z") });
        assert_eq!(of(&day, "deadline@example.com")[0].when, When::Timed { start: at("2026-12-07T16:00:00Z"), end: at("2026-12-07T16:00:00Z") });
        assert_eq!(of(&day, "backwards@example.com")[0].when, When::Timed { start: at("2026-12-08T02:00:00Z"), end: at("2026-12-08T02:00:00Z") });

        assert_eq!(parse_duration("P1D"), Some(Duration::days(1)));
        assert_eq!(parse_duration("PT1H30M"), Some(Duration::minutes(90)));
        assert_eq!(parse_duration("P1W"), Some(Duration::weeks(1)));
        assert_eq!(parse_duration("-PT15M"), Some(Duration::minutes(-15)));
        assert_eq!(parse_duration("P1DT2H"), Some(Duration::hours(26)));
        assert_eq!(parse_duration("P0DT0H10M0S"), Some(Duration::minutes(10)));
        for bad in ["P", "PT", "1H", "P1H", "PT1D", "P1", "PT1H2", "P99999999999999999999D"] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
        assert_eq!(parse_offset("+0800"), Some(8 * 3600));
        assert_eq!(parse_offset("-0500"), Some(-5 * 3600));
        assert_eq!(parse_offset("+053000"), Some(5 * 3600 + 1800));
        assert_eq!(parse_offset("0800"), None);
        assert_eq!(parse_offset("+08"), None);
    }

    #[test]
    fn rdates_and_rules_kept_to_their_first_instance() {
        let cal = feed(
            "BEGIN:VEVENT
UID:extra@example.com
SUMMARY:加课
DTSTART;TZID=Asia/Shanghai:20261207T190000
DTEND;TZID=Asia/Shanghai:20261207T200000
RRULE:FREQ=WEEKLY;COUNT=2
RDATE;TZID=Asia/Shanghai:20261209T190000,20261210T190000
RDATE;VALUE=PERIOD:20261211T110000Z/20261211T120000Z
EXDATE;TZID=Asia/Shanghai:20261210T190000
END:VEVENT
BEGIN:VEVENT
UID:hourly@example.com
SUMMARY:每小时
DTSTART:20261208T010000Z
RRULE:FREQ=HOURLY;COUNT=5
END:VEVENT
BEGIN:VEVENT
UID:weekno@example.com
SUMMARY:按周数
DTSTART:20261208T010000Z
RRULE:FREQ=YEARLY;BYWEEKNO=50
END:VEVENT
BEGIN:VEVENT
UID:lunar@example.com
SUMMARY:农历生日
DTSTART;VALUE=DATE:20261208
RRULE:RSCALE=CHINESE;FREQ=YEARLY
END:VEVENT
BEGIN:VEVENT
UID:twice-a-day@example.com
SUMMARY:吃药
DTSTART;TZID=Asia/Shanghai:20261208T080000
RRULE:FREQ=DAILY;BYHOUR=8,20;COUNT=3
END:VEVENT",
        );
        let week = days(&cal, "2026-12-07", "2026-12-20");
        assert_eq!(
            starts(&of(&week, "extra@example.com")),
            ["2026-12-07T11:00Z", "2026-12-09T11:00Z", "2026-12-11T11:00Z", "2026-12-14T11:00Z"]
        );
        assert_eq!(starts(&of(&week, "hourly@example.com")), ["2026-12-08T01:00Z"]);
        assert_eq!(starts(&of(&week, "weekno@example.com")), ["2026-12-08T01:00Z"]);
        assert_eq!(starts(&of(&week, "lunar@example.com")), ["2026-12-08"]);
        assert!(of(&days(&cal, "2027-01-01", "2027-12-31"), "lunar@example.com").is_empty());
        assert_eq!(starts(&of(&week, "twice-a-day@example.com")), ["2026-12-08T00:00Z", "2026-12-08T12:00Z", "2026-12-09T00:00Z"]);
    }

    #[test]
    fn pathological_rules_stop_and_old_series_still_reach_today() {
        let cal = feed(
            "BEGIN:VEVENT
UID:never@example.com
SUMMARY:二月三十日
DTSTART;VALUE=DATE:20200130
RRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30
END:VEVENT
BEGIN:VEVENT
UID:never-counted@example.com
SUMMARY:二月三十日（有 COUNT）
DTSTART;VALUE=DATE:19000130
RRULE:FREQ=DAILY;BYMONTH=2;BYMONTHDAY=30;COUNT=10
END:VEVENT
BEGIN:VEVENT
UID:huge-interval@example.com
SUMMARY:巨大间隔
DTSTART:20261208T010000Z
RRULE:FREQ=DAILY;INTERVAL=4294967295
END:VEVENT
BEGIN:VEVENT
UID:since-2000@example.com
SUMMARY:每日记账
DTSTART;TZID=Asia/Shanghai:20000101T213000
DTEND;TZID=Asia/Shanghai:20000101T214500
RRULE:FREQ=DAILY
END:VEVENT
BEGIN:VEVENT
UID:huge-span@example.com
SUMMARY:超长
DTSTART:20261208T010000Z
DURATION:P9999999W
END:VEVENT",
        );
        let found = days(&cal, "2026-12-01", "2026-12-31");
        assert!(of(&found, "never@example.com").is_empty());
        assert!(of(&found, "never-counted@example.com").is_empty());
        assert_eq!(starts(&of(&found, "huge-interval@example.com")), ["2026-12-08T01:00Z"]);
        let daily = of(&found, "since-2000@example.com");
        assert_eq!(daily.len(), 31);
        assert_eq!(daily[0].when, When::Timed { start: at("2026-12-01T13:30:00Z"), end: at("2026-12-01T13:45:00Z") });
        let huge = of(&found, "huge-span@example.com");
        assert_eq!(huge[0].when, When::Timed { start: at("2026-12-08T01:00:00Z"), end: at("2026-12-08T01:00:00Z") + Duration::days(MAX_SPAN_DAYS) });
    }

    #[test]
    fn occurrences_serialize_with_a_kind_tag() {
        let cal = feed("BEGIN:VEVENT\nUID:xmas@example.com\nDTSTART;VALUE=DATE:20261225\nSUMMARY:圣诞节\nEND:VEVENT");
        let value = serde_json::to_value(&days(&cal, "2026-12-25", "2026-12-25")[0]).unwrap();
        assert_eq!(value["when"], serde_json::json!({ "kind": "all_day", "start": "2026-12-25", "end": "2026-12-26" }));
        assert_eq!(value["summary"], "圣诞节");
    }
}
