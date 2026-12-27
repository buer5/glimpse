//! The local token ledger: every model call by kind of token, summed into 15-minute buckets that
//! start at the user's local midnight. Calls stay for 31 days and buckets for 31 days; older
//! buckets are folded into one row per month. Nothing leaves the machine.
//!
//! Five kinds: new input, cache writes, cache reads, reasoning and the rest of the output. Costs
//! are whole micro-dollars, from prices the user sets per model, else the built-in list.

use crate::llm::provider::StreamUsage;
use chrono::{Local, NaiveDate, TimeZone};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub const BUCKET_SECS: i64 = 15 * 60;
const HOT_DAYS: i64 = 31;

/// What a call was made for.
pub mod source {
    pub const CHAT: &str = "chat";
    pub const AGENT: &str = "agent";
    pub const SCAN: &str = "scan";
    pub const VOICE: &str = "voice";
    pub const ROUTINE: &str = "routine";
    /// Computer-use / control mode runs isolated on the dedicated `UseAPI` channel.
    pub const COMPUTER_USE: &str = "computer_use";
    /// Global mouse text-selection menu AI translation and explanation.
    pub const SELECTION: &str = "selection";
    /// Titles, summaries, memory and other bookkeeping.
    pub const UPKEEP: &str = "upkeep";
}

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS usage_turns (
            id INTEGER PRIMARY KEY,
            ts INTEGER NOT NULL,
            session_id TEXT,
            source TEXT NOT NULL,
            provider TEXT NOT NULL,
            model TEXT NOT NULL,
            input INTEGER NOT NULL,
            cache_write INTEGER NOT NULL,
            cache_read INTEGER NOT NULL,
            reasoning INTEGER NOT NULL,
            output INTEGER NOT NULL,
            cost_micros INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_usage_turns_ts ON usage_turns(ts);
        CREATE INDEX IF NOT EXISTS idx_usage_turns_session ON usage_turns(session_id);
        CREATE TABLE IF NOT EXISTS usage_buckets_15m (
            bucket INTEGER NOT NULL,
            source TEXT NOT NULL,
            provider TEXT NOT NULL,
            model TEXT NOT NULL,
            calls INTEGER NOT NULL,
            input INTEGER NOT NULL,
            cache_write INTEGER NOT NULL,
            cache_read INTEGER NOT NULL,
            reasoning INTEGER NOT NULL,
            output INTEGER NOT NULL,
            cost_micros INTEGER NOT NULL,
            PRIMARY KEY (bucket, source, provider, model)
        );
        CREATE TABLE IF NOT EXISTS usage_months (
            month TEXT NOT NULL,
            source TEXT NOT NULL,
            provider TEXT NOT NULL,
            model TEXT NOT NULL,
            calls INTEGER NOT NULL,
            input INTEGER NOT NULL,
            cache_write INTEGER NOT NULL,
            cache_read INTEGER NOT NULL,
            reasoning INTEGER NOT NULL,
            output INTEGER NOT NULL,
            cost_micros INTEGER NOT NULL,
            PRIMARY KEY (month, source, provider, model)
        );
        CREATE TABLE IF NOT EXISTS model_pricing (
            model TEXT PRIMARY KEY,
            input_micros INTEGER NOT NULL,
            cache_write_micros INTEGER NOT NULL,
            cache_read_micros INTEGER NOT NULL,
            output_micros INTEGER NOT NULL
        );",
    )
    .map_err(|e| format!("Failed to create the token ledger: {e}"))
}

/// Token counts of one call or a sum of calls, by kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kinds {
    /// Prompt tokens neither read from nor written to the cache.
    pub input: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    pub reasoning: u64,
    /// Output tokens other than reasoning.
    pub output: u64,
}

impl Kinds {
    /// Splits what a provider reported. Its input count includes cache reads and writes, and its
    /// output count includes reasoning.
    pub fn of(usage: &StreamUsage) -> Kinds {
        let cache_read = usage.cached_tokens.min(usage.input_tokens);
        let cache_write = usage.cache_write_tokens.min(usage.input_tokens - cache_read);
        let reasoning = usage.reasoning_tokens.min(usage.output_tokens);
        Kinds {
            input: usage.input_tokens - cache_read - cache_write,
            cache_write,
            cache_read,
            reasoning,
            output: usage.output_tokens - reasoning,
        }
    }

    pub fn total(&self) -> u64 {
        self.input + self.cache_write + self.cache_read + self.reasoning + self.output
    }

    fn add(&mut self, other: &Kinds) {
        self.input += other.input;
        self.cache_write += other.cache_write;
        self.cache_read += other.cache_read;
        self.reasoning += other.reasoning;
        self.output += other.output;
    }
}

/// What a model costs, in micro-dollars per million tokens. Reasoning is billed as output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pricing {
    /// A model name, or a prefix ending in `*` (`claude-sonnet-*`).
    pub model: String,
    pub input_micros: u64,
    pub cache_write_micros: u64,
    pub cache_read_micros: u64,
    pub output_micros: u64,
}

impl Pricing {
    pub fn cost_micros(&self, k: &Kinds) -> u64 {
        let part = |tokens: u64, per_million: u64| (tokens as u128 * per_million as u128 / 1_000_000) as u64;
        part(k.input, self.input_micros)
            + part(k.cache_write, self.cache_write_micros)
            + part(k.cache_read, self.cache_read_micros)
            + part(k.reasoning + k.output, self.output_micros)
    }
}

/// List prices from the vendors' own pages (December 2026), as (model, input, cache write,
/// cache read, output) in dollars per million tokens. DeepSeek bills half of these off-peak.
const BUILTIN_PRICES: &[(&str, f64, f64, f64, f64)] = &[
    ("deepseek-flash", 0.30, 0.0, 0.006, 1.20),
    ("deepseek-v4-flash*", 0.30, 0.0, 0.006, 1.20),
    ("deepseek-v4-pro", 1.32, 0.0, 0.044, 3.96),
    ("swe-2-flash*", 0.10, 0.125, 0.01, 0.50),
    ("swe-2.1*", 2.00, 0.0, 0.20, 10.00),
    ("claude-fable-5-2*", 8.00, 10.00, 0.20, 40.00),
];

pub fn builtin_pricing() -> Vec<Pricing> {
    let micros = |dollars: f64| (dollars * 1e6).round() as u64;
    BUILTIN_PRICES
        .iter()
        .map(|&(model, input, write, read, output)| Pricing {
            model: model.into(),
            input_micros: micros(input),
            cache_write_micros: micros(write),
            cache_read_micros: micros(read),
            output_micros: micros(output),
        })
        .collect()
}

/// The user's prices, then each built-in one the user has not set for the same name.
fn effective_pricing(conn: &Connection) -> Result<Vec<Pricing>, String> {
    let mut prices = list_pricing(conn)?;
    let own: std::collections::HashSet<String> = prices.iter().map(|p| p.model.to_lowercase()).collect();
    prices.extend(builtin_pricing().into_iter().filter(|p| !own.contains(&p.model)));
    Ok(prices)
}

pub fn list_pricing(conn: &Connection) -> Result<Vec<Pricing>, String> {
    let mut stmt = conn
        .prepare("SELECT model, input_micros, cache_write_micros, cache_read_micros, output_micros FROM model_pricing ORDER BY model")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Pricing {
                model: r.get(0)?,
                input_micros: r.get::<_, i64>(1)?.max(0) as u64,
                cache_write_micros: r.get::<_, i64>(2)?.max(0) as u64,
                cache_read_micros: r.get::<_, i64>(3)?.max(0) as u64,
                output_micros: r.get::<_, i64>(4)?.max(0) as u64,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn upsert_pricing(conn: &Connection, p: &Pricing) -> Result<(), String> {
    let model = p.model.trim();
    if model.is_empty() || model == "*" {
        return Err("填写模型名，或以 * 结尾的前缀".into());
    }
    conn.execute(
        "INSERT INTO model_pricing(model, input_micros, cache_write_micros, cache_read_micros, output_micros) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(model) DO UPDATE SET input_micros = ?2, cache_write_micros = ?3, cache_read_micros = ?4, output_micros = ?5",
        params![model, p.input_micros as i64, p.cache_write_micros as i64, p.cache_read_micros as i64, p.output_micros as i64],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

pub fn delete_pricing(conn: &Connection, model: &str) -> Result<(), String> {
    conn.execute("DELETE FROM model_pricing WHERE model = ?1", [model]).map(|_| ()).map_err(|e| e.to_string())
}

/// The price for `model`: its own, else the longest matching `prefix*`.
fn price_for(prices: &[Pricing], model: &str) -> Option<Pricing> {
    let model = model.to_lowercase();
    prices.iter().find(|p| p.model.to_lowercase() == model).cloned().or_else(|| {
        prices
            .iter()
            .filter_map(|p| p.model.strip_suffix('*').map(|prefix| (prefix.to_lowercase(), p)))
            .filter(|(prefix, _)| model.starts_with(prefix.as_str()))
            .max_by_key(|(prefix, _)| prefix.len())
            .map(|(_, p)| p.clone())
    })
}

/// Start of the local 15-minute bucket holding `ts`. Buckets are counted from local midnight, so
/// a day always holds 96 of them (or 92 / 100 on a clock change).
pub fn bucket_of(ts: i64) -> i64 {
    let local = Local.timestamp_opt(ts, 0).single().unwrap_or_else(Local::now);
    let midnight = local
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|m| Local.from_local_datetime(&m).earliest())
        .map_or(ts - ts.rem_euclid(BUCKET_SECS), |m| m.timestamp());
    midnight + (ts - midnight).div_euclid(BUCKET_SECS) * BUCKET_SECS
}

/// Who made a call: what for and in which conversation.
#[derive(Debug, Clone, Copy)]
pub struct Origin<'a> {
    pub source: &'a str,
    pub session_id: Option<&'a str>,
}

/// Estimates the cost in micro-dollars of one model call using the user's or built-in pricing table.
/// Returns `0` when the model has no configured price.
pub fn estimate_cost_micros(conn: &Connection, usage: &StreamUsage) -> u64 {
    let kinds = Kinds::of(usage);
    if kinds.total() == 0 {
        return 0;
    }
    let model = if usage.model.is_empty() { "unknown" } else { usage.model.as_str() };
    effective_pricing(conn)
        .ok()
        .and_then(|table| price_for(&table, model).map(|p| p.cost_micros(&kinds)))
        .unwrap_or(0)
}

/// What a call counts against a limit in dollars. A model without a price counts as a dear one, or the limit would
/// never be reached; the ledger itself keeps showing such a call as unpriced.
pub fn cost_for_limit(conn: &Connection, usage: &StreamUsage) -> u64 {
    let kinds = Kinds::of(usage);
    let known = effective_pricing(conn).ok().and_then(|table| price_for(&table, &usage.model));
    let guess = || Pricing {
        model: String::new(),
        input_micros: 3_000_000,
        cache_write_micros: 3_000_000,
        cache_read_micros: 300_000,
        output_micros: 15_000_000,
    };
    known.unwrap_or_else(guess).cost_micros(&kinds)
}

/// Writes one call into the ledger.
pub fn record(conn: &Connection, ts: i64, origin: Origin<'_>, usage: &StreamUsage) -> Result<(), String> {
    let kinds = Kinds::of(usage);
    if kinds.total() == 0 {
        return Ok(());
    }
    let model = if usage.model.is_empty() { "unknown" } else { usage.model.as_str() };
    let provider = usage.provider.as_str();
    let cost = price_for(&effective_pricing(conn)?, model).map(|p| p.cost_micros(&kinds));
    let err = |e: rusqlite::Error| format!("Failed to record usage: {e}");
    conn.execute(
        "INSERT INTO usage_turns(ts, session_id, source, provider, model, input, cache_write, cache_read, reasoning, output, cost_micros)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            ts,
            origin.session_id,
            origin.source,
            provider,
            model,
            kinds.input as i64,
            kinds.cache_write as i64,
            kinds.cache_read as i64,
            kinds.reasoning as i64,
            kinds.output as i64,
            cost.map(|c| c as i64)
        ],
    )
    .map_err(err)?;
    conn.execute(
        "INSERT INTO usage_buckets_15m(bucket, source, provider, model, calls, input, cache_write, cache_read, reasoning, output, cost_micros)
         VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(bucket, source, provider, model) DO UPDATE SET
           calls = calls + 1, input = input + ?5, cache_write = cache_write + ?6, cache_read = cache_read + ?7,
           reasoning = reasoning + ?8, output = output + ?9, cost_micros = cost_micros + ?10",
        params![
            bucket_of(ts),
            origin.source,
            provider,
            model,
            kinds.input as i64,
            kinds.cache_write as i64,
            kinds.cache_read as i64,
            kinds.reasoning as i64,
            kinds.output as i64,
            cost.unwrap_or(0) as i64
        ],
    )
    .map_err(err)?;
    archive(conn, ts)
}

/// Folds buckets older than the hot window into months and drops old calls. Runs at most once
/// per local day.
fn archive(conn: &Connection, now: i64) -> Result<(), String> {
    static LAST_DAY: std::sync::Mutex<Option<NaiveDate>> = std::sync::Mutex::new(None);
    let today = Local.timestamp_opt(now, 0).single().map_or_else(|| Local::now().date_naive(), |t| t.date_naive());
    {
        let mut last = LAST_DAY.lock().unwrap();
        if *last == Some(today) {
            return Ok(());
        }
        *last = Some(today);
    }
    let cutoff = bucket_of(now - HOT_DAYS * 86_400);
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let old: Vec<(i64, String, String, String, [i64; 7])> = {
        let mut stmt = tx
            .prepare(
                "SELECT bucket, source, provider, model, calls, input, cache_write, cache_read, reasoning, output, cost_micros
                 FROM usage_buckets_15m WHERE bucket < ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([cutoff], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, [r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?]))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
    };
    for (bucket, source, provider, model, n) in old {
        let month = Local.timestamp_opt(bucket, 0).single().map_or_else(String::new, |t| t.format("%Y-%m").to_string());
        tx.execute(
            "INSERT INTO usage_months(month, source, provider, model, calls, input, cache_write, cache_read, reasoning, output, cost_micros)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(month, source, provider, model) DO UPDATE SET
               calls = calls + ?5, input = input + ?6, cache_write = cache_write + ?7, cache_read = cache_read + ?8,
               reasoning = reasoning + ?9, output = output + ?10, cost_micros = cost_micros + ?11",
            params![month, source, provider, model, n[0], n[1], n[2], n[3], n[4], n[5], n[6]],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.execute("DELETE FROM usage_buckets_15m WHERE bucket < ?1", [cutoff]).map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM usage_turns WHERE ts < ?1", [cutoff]).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}

/// Calls, tokens and cost over a span of buckets.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Tally {
    pub calls: u64,
    pub kinds: Kinds,
    pub cost_micros: u64,
    /// Calls of models without a price: their cost is missing from `cost_micros`.
    pub unpriced_calls: u64,
}

impl Tally {
    fn add_row(&mut self, calls: u64, kinds: &Kinds, cost: u64) {
        self.calls += calls;
        self.kinds.add(kinds);
        self.cost_micros += cost;
    }
}

/// One step of a chart: the tally of the buckets from `start` to `start + step`.
#[derive(Debug, Clone, Serialize)]
pub struct Point {
    pub start: i64,
    #[serde(flatten)]
    pub tally: Tally,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LedgerQuery {
    pub from: i64,
    pub to: i64,
    /// Chart step in seconds: 900, 1800, 3600 or 86400.
    pub step: i64,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Statistics {
    pub total: Tally,
    pub points: Vec<Point>,
    /// `(model, tally)`, the largest first.
    pub by_model: Vec<(String, Tally)>,
    /// `(source, tally)`, the largest first.
    pub by_source: Vec<(String, Tally)>,
    /// The first bucket with data in the hot window: older spans show nothing per bucket.
    pub covered_from: Option<i64>,
}

fn kinds_row(r: &rusqlite::Row<'_>, at: usize) -> rusqlite::Result<Kinds> {
    let n = |i: usize| r.get::<_, i64>(at + i).map(|v| v.max(0) as u64);
    Ok(Kinds { input: n(0)?, cache_write: n(1)?, cache_read: n(2)?, reasoning: n(3)?, output: n(4)? })
}

pub fn statistics(conn: &Connection, q: &LedgerQuery) -> Result<Statistics, String> {
    let step = match q.step {
        900 | 1800 | 3600 | 86_400 => q.step,
        _ => return Err("粒度只能是 15 分钟、30 分钟、1 小时或 1 天".into()),
    };
    let err = |e: rusqlite::Error| e.to_string();
    let mut stmt = conn
        .prepare(
            "SELECT bucket, source, model, calls, input, cache_write, cache_read, reasoning, output, cost_micros
             FROM usage_buckets_15m
             WHERE bucket >= ?1 AND bucket < ?2 AND (?3 IS NULL OR source = ?3) AND (?4 IS NULL OR model = ?4)
             ORDER BY bucket",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map(params![q.from, q.to, q.source, q.model], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?.max(0) as u64,
                kinds_row(r, 4)?,
                r.get::<_, i64>(9)?.max(0) as u64,
            ))
        })
        .map_err(err)?;
    let prices = effective_pricing(conn)?;
    let mut total = Tally::default();
    let mut points: Vec<Point> = Vec::new();
    let mut by_model: std::collections::BTreeMap<String, Tally> = Default::default();
    let mut by_source: std::collections::BTreeMap<String, Tally> = Default::default();
    for row in rows {
        let (bucket, source, model, calls, kinds, cost) = row.map_err(err)?;
        // Day steps follow local days; shorter ones divide a day evenly.
        let start = if step == 86_400 { bucket_day_start(bucket) } else { bucket - (bucket - bucket_day_start(bucket)).rem_euclid(step) };
        match points.last_mut() {
            Some(p) if p.start == start => p.tally.add_row(calls, &kinds, cost),
            _ => {
                let mut tally = Tally::default();
                tally.add_row(calls, &kinds, cost);
                points.push(Point { start, tally });
            }
        }
        let unpriced = if price_for(&prices, &model).is_none() { calls } else { 0 };
        for t in [&mut total, by_model.entry(model).or_default(), by_source.entry(source).or_default()] {
            t.add_row(calls, &kinds, cost);
            t.unpriced_calls += unpriced;
        }
    }
    let ranked = |m: std::collections::BTreeMap<String, Tally>| {
        let mut v: Vec<(String, Tally)> = m.into_iter().collect();
        v.sort_by_key(|(_, t)| std::cmp::Reverse(t.kinds.total()));
        v
    };
    let covered_from = conn
        .query_row("SELECT MIN(bucket) FROM usage_buckets_15m", [], |r| r.get::<_, Option<i64>>(0))
        .optional()
        .map_err(err)?
        .flatten();
    Ok(Statistics { total, points, by_model: ranked(by_model), by_source: ranked(by_source), covered_from })
}

fn bucket_day_start(bucket: i64) -> i64 {
    let local = Local.timestamp_opt(bucket, 0).single().unwrap_or_else(Local::now);
    local
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|m| Local.from_local_datetime(&m).earliest())
        .map_or(bucket, |m| m.timestamp())
}

/// Tokens per local day and hour over the last `days` days, for the activity heatmap:
/// `cells[d][h]`, oldest day first.
#[derive(Debug, Clone, Serialize)]
pub struct Heatmap {
    pub first_day: String,
    pub cells: Vec<[u64; 24]>,
}

pub fn heatmap(conn: &Connection, now: i64, days: usize) -> Result<Heatmap, String> {
    let today = Local.timestamp_opt(now, 0).single().map_or_else(|| Local::now().date_naive(), |t| t.date_naive());
    let first = today - chrono::Duration::days(days as i64 - 1);
    let from = first
        .and_hms_opt(0, 0, 0)
        .and_then(|m| Local.from_local_datetime(&m).earliest())
        .map_or(now - days as i64 * 86_400, |m| m.timestamp());
    let mut cells = vec![[0u64; 24]; days];
    let mut stmt = conn
        .prepare("SELECT bucket, input + cache_write + cache_read + reasoning + output FROM usage_buckets_15m WHERE bucket >= ?1")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([from], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).map_err(|e| e.to_string())?;
    for row in rows {
        let (bucket, tokens) = row.map_err(|e| e.to_string())?;
        let Some(t) = Local.timestamp_opt(bucket, 0).single() else { continue };
        let day = (t.date_naive() - first).num_days();
        if (0..days as i64).contains(&day) {
            use chrono::Timelike;
            cells[day as usize][t.hour() as usize] += tokens.max(0) as u64;
        }
    }
    Ok(Heatmap { first_day: first.format("%Y-%m-%d").to_string(), cells })
}

/// Tokens per local weekday (`0` = Monday .. `6` = Sunday) and hour over `[from, to)`.
#[derive(Debug, Clone, Serialize)]
pub struct WeekdayHeatmap {
    pub tokens: [[u64; 24]; 7],
    pub calls: [[u64; 24]; 7],
    pub max: u64,
    /// `(weekday, hour, model, tokens)` for the top model breakdown on hover.
    pub cell_models: Vec<WeekdayCellModel>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WeekdayCellModel {
    pub weekday: usize,
    pub hour: usize,
    pub model: String,
    pub tokens: u64,
}

pub fn weekday_heatmap(conn: &Connection, from: i64, to: i64, source: Option<&str>) -> Result<WeekdayHeatmap, String> {
    use chrono::{Datelike, Timelike};
    let mut tokens = [[0u64; 24]; 7];
    let mut calls = [[0u64; 24]; 7];
    let mut by_cell: std::collections::HashMap<(usize, usize, String), u64> = Default::default();
    let mut stmt = conn
        .prepare(
            "SELECT bucket, model, calls, input + cache_write + cache_read + reasoning + output
             FROM usage_buckets_15m
             WHERE bucket >= ?1 AND bucket < ?2 AND (?3 IS NULL OR source = ?3)",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![from, to, source], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (bucket, model, c, t) = row.map_err(|e| e.to_string())?;
        let Some(local) = Local.timestamp_opt(bucket, 0).single() else { continue };
        let w = local.weekday().num_days_from_monday() as usize;
        let h = local.hour() as usize;
        let tv = t.max(0) as u64;
        tokens[w][h] += tv;
        calls[w][h] += c.max(0) as u64;
        *by_cell.entry((w, h, model)).or_default() += tv;
    }
    let mut max = 0u64;
    for row in &tokens {
        for &v in row {
            if v > max {
                max = v;
            }
        }
    }
    let mut cell_models: Vec<WeekdayCellModel> = by_cell
        .into_iter()
        .filter(|(_, t)| *t > 0)
        .map(|((weekday, hour, model), tokens)| WeekdayCellModel { weekday, hour, model, tokens })
        .collect();
    cell_models.sort_by(|a, b| (a.weekday, a.hour, std::cmp::Reverse(a.tokens)).cmp(&(b.weekday, b.hour, std::cmp::Reverse(b.tokens))));
    Ok(WeekdayHeatmap { tokens, calls, max, cell_models })
}

/// Summary row for the Sessions drill-down list.
#[derive(Debug, Clone, Serialize)]
pub struct SessionSummary {
    pub session_id: String,
    pub title: String,
    pub source: String,
    pub updated_at: i64,
    pub calls: u64,
    pub turns: u64,
    pub kinds: Kinds,
    pub cost_micros: u64,
    pub unpriced_calls: u64,
    pub models: Vec<String>,
    pub context_peak: u64,
    /// Per-call token totals (oldest first, capped to last 24) for mini spark bars.
    pub turn_bars: Vec<u64>,
}

/// One recorded model call inside a session drill-down.
#[derive(Debug, Clone, Serialize)]
pub struct SessionTurnDetail {
    pub id: i64,
    pub ts: i64,
    pub source: String,
    pub provider: String,
    pub model: String,
    pub kinds: Kinds,
    pub cost_micros: Option<u64>,
    /// Newly added tokens in this turn (`input + cache_write + reasoning + output`).
    pub new_tokens: u64,
    /// Total prompt context (`input + cache_write + cache_read`).
    pub context: u64,
    /// True when context dropped >40% versus the previous call or a summary message intervened.
    pub compacted: bool,
    /// True when cache went cold (`cache_read == 0 && input > 2000`) after prior cached turns or a >5 min gap.
    pub cache_expired: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionDetail {
    pub session_id: String,
    pub title: String,
    pub updated_at: i64,
    pub total: Tally,
    pub by_model: Vec<(String, Tally)>,
    pub turns: Vec<SessionTurnDetail>,
    pub context_limit: u64,
}

/// Default context window ceiling when no model-specific limit is stored.
fn context_limit_for_models(models: &[String]) -> u64 {
    let m = models.first().map(|s| s.to_lowercase()).unwrap_or_default();
    if m.contains("claude") || m.contains("fable") {
        200_000
    } else if m.contains("gemini") {
        1_000_000
    } else {
        128_000
    }
}

pub fn session_summaries(conn: &Connection, limit: usize, search: Option<&str>, source: Option<&str>) -> Result<Vec<SessionSummary>, String> {
    let err = |e: rusqlite::Error| e.to_string();
    let needle = search.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
    let mut stmt = conn
        .prepare(
            "SELECT u.session_id,
                    COALESCE(s.title, u.session_id),
                    u.source,
                    u.ts,
                    u.model,
                    u.input, u.cache_write, u.cache_read, u.reasoning, u.output,
                    u.cost_micros
             FROM usage_turns u
             LEFT JOIN sessions s ON s.id = u.session_id
             WHERE u.session_id IS NOT NULL AND u.session_id <> ''
               AND (?1 IS NULL OR u.source = ?1)
             ORDER BY u.ts ASC, u.id ASC",
        )
        .map_err(err)?;
    struct Acc {
        title: String,
        source: String,
        updated_at: i64,
        calls: u64,
        kinds: Kinds,
        cost_micros: u64,
        unpriced_calls: u64,
        models: Vec<String>,
        context_peak: u64,
        turn_bars: Vec<u64>,
    }
    let mut map: std::collections::HashMap<String, Acc> = Default::default();
    let rows = stmt
        .query_map(params![source], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                kinds_row(r, 5)?,
                r.get::<_, Option<i64>>(10)?,
            ))
        })
        .map_err(err)?;
    for row in rows {
        let (sid, title, src, ts, model, kinds, cost) = row.map_err(err)?;
        let entry = map.entry(sid).or_insert_with(|| Acc {
            title,
            source: src.clone(),
            updated_at: ts,
            calls: 0,
            kinds: Kinds::default(),
            cost_micros: 0,
            unpriced_calls: 0,
            models: Vec::new(),
            context_peak: 0,
            turn_bars: Vec::new(),
        });
        entry.updated_at = entry.updated_at.max(ts);
        entry.source = src;
        entry.calls += 1;
        entry.kinds.add(&kinds);
        match cost {
            Some(c) => entry.cost_micros += c.max(0) as u64,
            None => entry.unpriced_calls += 1,
        }
        if !entry.models.contains(&model) {
            entry.models.push(model);
        }
        let ctx = kinds.input + kinds.cache_write + kinds.cache_read;
        if ctx > entry.context_peak {
            entry.context_peak = ctx;
        }
        entry.turn_bars.push(kinds.total());
    }
    let mut out: Vec<SessionSummary> = map
        .into_iter()
        .filter(|(sid, acc)| match &needle {
            None => true,
            Some(q) => {
                acc.title.to_lowercase().contains(q)
                    || sid.to_lowercase().contains(q)
                    || acc.models.iter().any(|m| m.to_lowercase().contains(q))
            }
        })
        .map(|(session_id, mut acc)| {
            if acc.turn_bars.len() > 24 {
                acc.turn_bars = acc.turn_bars.split_off(acc.turn_bars.len() - 24);
            }
            SessionSummary {
                session_id,
                title: acc.title,
                source: acc.source,
                updated_at: acc.updated_at,
                calls: acc.calls,
                turns: acc.calls,
                kinds: acc.kinds,
                cost_micros: acc.cost_micros,
                unpriced_calls: acc.unpriced_calls,
                models: acc.models,
                context_peak: acc.context_peak,
                turn_bars: acc.turn_bars,
            }
        })
        .collect();
    out.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
    out.truncate(limit.max(1));
    Ok(out)
}

pub fn session_detail(conn: &Connection, session_id: &str) -> Result<SessionDetail, String> {
    let err = |e: rusqlite::Error| e.to_string();
    let title: String = conn
        .query_row("SELECT title FROM sessions WHERE id = ?1", [session_id], |r| r.get(0))
        .optional()
        .map_err(err)?
        .unwrap_or_else(|| session_id.to_string());
    let summary_timestamps: Vec<i64> = conn
        .prepare("SELECT created_at FROM messages WHERE session_id = ?1 AND role = 'summary' ORDER BY created_at ASC")
        .map_err(err)?
        .query_map([session_id], |r| r.get(0))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;

    let mut stmt = conn
        .prepare(
            "SELECT id, ts, source, provider, model, input, cache_write, cache_read, reasoning, output, cost_micros
             FROM usage_turns
             WHERE session_id = ?1
             ORDER BY ts ASC, id ASC",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map([session_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                kinds_row(r, 5)?,
                r.get::<_, Option<i64>>(10)?,
            ))
        })
        .map_err(err)?;

    let mut total = Tally::default();
    let mut by_model: std::collections::BTreeMap<String, Tally> = Default::default();
    let mut turns = Vec::new();
    let mut prev_ts: Option<i64> = None;
    let mut prev_ctx: u64 = 0;
    let mut saw_cache_hit = false;
    let mut updated_at = 0i64;
    let mut model_names = Vec::new();

    for row in rows {
        let (id, ts, source, provider, model, kinds, cost) = row.map_err(err)?;
        updated_at = updated_at.max(ts);
        let unpriced = if cost.is_none() { 1 } else { 0 };
        let cost_u = cost.map(|c| c.max(0) as u64);
        total.add_row(1, &kinds, cost_u.unwrap_or(0));
        total.unpriced_calls += unpriced;
        let mt = by_model.entry(model.clone()).or_default();
        mt.add_row(1, &kinds, cost_u.unwrap_or(0));
        mt.unpriced_calls += unpriced;
        if !model_names.contains(&model) {
            model_names.push(model.clone());
        }

        let context = kinds.input + kinds.cache_write + kinds.cache_read;
        let new_tokens = kinds.input + kinds.cache_write + kinds.reasoning + kinds.output;
        let summary_between = prev_ts.is_some_and(|p| summary_timestamps.iter().any(|&st| st > p && st <= ts));
        let compacted = summary_between || (prev_ctx >= 4000 && context * 10 < prev_ctx * 6);
        let gap_over_5m = prev_ts.is_some_and(|p| ts - p > 300);
        let cache_expired = kinds.cache_read == 0 && kinds.input > 2000 && (saw_cache_hit || gap_over_5m);
        if kinds.cache_read > 0 {
            saw_cache_hit = true;
        }
        prev_ts = Some(ts);
        prev_ctx = context;

        turns.push(SessionTurnDetail {
            id,
            ts,
            source,
            provider,
            model,
            kinds,
            cost_micros: cost_u,
            new_tokens,
            context,
            compacted,
            cache_expired,
        });
    }

    let mut ranked: Vec<(String, Tally)> = by_model.into_iter().collect();
    ranked.sort_by_key(|(_, t)| std::cmp::Reverse(t.kinds.total()));
    let context_limit = context_limit_for_models(&model_names);
    Ok(SessionDetail { session_id: session_id.to_string(), title, updated_at, total, by_model: ranked, turns, context_limit })
}

/// Tokens of the last two hours, for how soon a daily limit is reached at this pace.
pub fn recent_tokens(conn: &Connection, now: i64) -> Result<u64, String> {
    conn.query_row(
        "SELECT COALESCE(SUM(input + cache_write + cache_read + reasoning + output), 0) FROM usage_turns WHERE ts >= ?1",
        [now - 2 * 3600],
        |r| r.get::<_, i64>(0),
    )
    .map(|v| v.max(0) as u64)
    .map_err(|e| e.to_string())
}

/// Every call in the hot window as CSV, for the user's own spreadsheets.
pub fn export_csv(conn: &Connection) -> Result<String, String> {
    let mut stmt = conn
        .prepare(
            "SELECT ts, COALESCE(session_id, ''), source, provider, model, input, cache_write, cache_read, reasoning, output, cost_micros
             FROM usage_turns ORDER BY ts",
        )
        .map_err(|e| e.to_string())?;
    let mut out = String::from("time,session,source,provider,model,input,cache_write,cache_read,reasoning,output,cost_usd\n");
    let quote = |s: &str| if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
    let rows = stmt
        .query_map([], |r| {
            let ts: i64 = r.get(0)?;
            let time = Local.timestamp_opt(ts, 0).single().map_or_else(String::new, |t| t.format("%Y-%m-%d %H:%M:%S").to_string());
            let cost = r.get::<_, Option<i64>>(10)?.map_or_else(String::new, |c| format!("{:.6}", c as f64 / 1e6));
            Ok(format!(
                "{time},{},{},{},{},{},{},{},{},{},{cost}\n",
                quote(&r.get::<_, String>(1)?),
                r.get::<_, String>(2)?,
                quote(&r.get::<_, String>(3)?),
                quote(&r.get::<_, String>(4)?),
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?
            ))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        out.push_str(&row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        conn
    }

    fn usage(model: &str, input: u64, cached: u64, written: u64, output: u64, reasoning: u64) -> StreamUsage {
        StreamUsage {
            input_tokens: input,
            output_tokens: output,
            cached_tokens: cached,
            cache_write_tokens: written,
            reasoning_tokens: reasoning,
            model: model.into(),
            provider: "OpenAI".into(),
            finish_reason: None,
        }
    }

    fn at(h: u32, m: u32) -> i64 {
        Local.from_local_datetime(&NaiveDate::from_ymd_opt(2026, 12, 10).unwrap().and_hms_opt(h, m, 0).unwrap()).earliest().unwrap().timestamp()
    }

    #[test]
    fn splits_a_call_into_five_kinds() {
        let k = Kinds::of(&usage("m", 1000, 600, 100, 500, 200));
        assert_eq!(k, Kinds { input: 300, cache_write: 100, cache_read: 600, reasoning: 200, output: 300 });
        assert_eq!(k.total(), 1500);
        // A provider reporting more cached than sent cannot make counts negative.
        assert_eq!(Kinds::of(&usage("m", 10, 50, 0, 0, 0)).input, 0);
    }

    #[test]
    fn buckets_start_at_local_quarter_hours() {
        assert_eq!(bucket_of(at(9, 14)), at(9, 0));
        assert_eq!(bucket_of(at(9, 15)), at(9, 15));
        assert_eq!(bucket_of(at(0, 7)), at(0, 0));
    }

    #[test]
    fn prices_match_by_name_then_longest_prefix() {
        let conn = data();
        let price = |model: &str, input: u64| Pricing { model: model.into(), input_micros: input, cache_write_micros: 0, cache_read_micros: 0, output_micros: 0 };
        upsert_pricing(&conn, &price("claude-*", 1)).unwrap();
        upsert_pricing(&conn, &price("claude-sonnet-*", 2)).unwrap();
        upsert_pricing(&conn, &price("gpt-4o", 3)).unwrap();
        let prices = list_pricing(&conn).unwrap();
        assert_eq!(price_for(&prices, "Claude-Sonnet-4").unwrap().input_micros, 2);
        assert_eq!(price_for(&prices, "claude-haiku").unwrap().input_micros, 1);
        assert_eq!(price_for(&prices, "gpt-4o").unwrap().input_micros, 3);
        assert!(price_for(&prices, "gpt-4o-mini").is_none());
        assert!(upsert_pricing(&conn, &price(" * ", 1)).is_err());

        let effective = effective_pricing(&conn).unwrap();
        assert_eq!(price_for(&effective, "deepseek-flash").unwrap().output_micros, 1_200_000);
        assert_eq!(price_for(&effective, "SWE-2-Flash-0101").unwrap().input_micros, 100_000);
        upsert_pricing(&conn, &price("deepseek-flash", 7)).unwrap();
        assert_eq!(price_for(&effective_pricing(&conn).unwrap(), "deepseek-flash").unwrap().input_micros, 7);
    }

    #[test]
    fn records_calls_into_buckets_and_charts_them() {
        let conn = data();
        upsert_pricing(
            &conn,
            &Pricing { model: "gpt-x".into(), input_micros: 2_000_000, cache_write_micros: 0, cache_read_micros: 500_000, output_micros: 8_000_000 },
        )
        .unwrap();
        let chat = Origin { source: source::CHAT, session_id: Some("s1") };
        record(&conn, at(9, 1), chat, &usage("gpt-x", 1_000_000, 500_000, 0, 100_000, 0)).unwrap();
        record(&conn, at(9, 14), chat, &usage("gpt-x", 1000, 0, 0, 10, 0)).unwrap();
        record(&conn, at(10, 40), Origin { source: source::SCAN, session_id: None }, &usage("other", 100, 0, 0, 10, 0)).unwrap();
        let q = |step| LedgerQuery { from: at(0, 0), to: at(23, 59), step, source: None, model: None };
        let hourly = statistics(&conn, &q(3600)).unwrap();
        assert_eq!(hourly.points.iter().map(|p| (p.start, p.tally.calls)).collect::<Vec<_>>(), [(at(9, 0), 2), (at(10, 0), 1)]);
        // 500k new input at $2/M, 500k cached at $0.5/M, 100k output at $8/M, then 1000 + 10 more.
        assert_eq!(hourly.total.cost_micros, 1_000_000 + 250_000 + 800_000 + 2000 + 80);
        assert_eq!((hourly.total.unpriced_calls, hourly.by_model[0].0.as_str(), hourly.by_source[0].0.as_str()), (1, "gpt-x", "chat"));
        let scans = statistics(&conn, &LedgerQuery { source: Some("scan".into()), ..q(900) }).unwrap();
        assert_eq!((scans.total.calls, scans.points[0].start), (1, at(10, 30)));
        assert!(statistics(&conn, &q(60)).is_err());
        let heat = heatmap(&conn, at(12, 0), 7).unwrap();
        assert_eq!(heat.cells.len(), 7);
        assert_eq!((heat.cells[6][9], heat.cells[6][10]), (1_101_010, 110));
        assert!(export_csv(&conn).unwrap().lines().count() == 4);
    }

    #[test]
    fn weekday_heatmap_and_session_drilldown_detect_compaction_and_cold_cache() {
        let conn = data();
        conn.execute(
            "INSERT INTO sessions(id, title, scene_tag, source_app, origin, pinned, created_at, updated_at)
             VALUES ('s1', '优化 Token 统计页', '开发', 'Code.exe', 'user', 0, ?1, ?1)",
            [at(9, 0)],
        )
        .unwrap();
        let chat = Origin { source: source::CHAT, session_id: Some("s1") };
        record(&conn, at(9, 0), chat, &usage("claude-fable-5-2", 10_000, 8_000, 0, 500, 100)).unwrap();
        // After 10 min gap with cold cache (>2000 uncached input, 0 cache_read) and huge context drop.
        record(&conn, at(9, 10), chat, &usage("claude-fable-5-2", 3_000, 0, 0, 200, 0)).unwrap();

        use chrono::Datelike;
        let wh = weekday_heatmap(&conn, at(0, 0), at(23, 59), None).unwrap();
        let day_idx = Local.timestamp_opt(at(9, 0), 0).single().unwrap().weekday().num_days_from_monday() as usize;
        assert_eq!(wh.calls[day_idx][9], 2);
        assert_eq!(wh.max, wh.tokens[day_idx][9]);
        assert_eq!(wh.cell_models.len(), 1);

        let list = session_summaries(&conn, 20, Some("token"), None).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "优化 Token 统计页");
        assert_eq!(list[0].turn_bars.len(), 2);
        assert_eq!(list[0].context_peak, 10_000);

        let detail = session_detail(&conn, "s1").unwrap();
        assert_eq!(detail.turns.len(), 2);
        assert!(!detail.turns[0].cache_expired);
        assert!(!detail.turns[0].compacted);
        assert!(detail.turns[1].cache_expired);
        assert!(detail.turns[1].compacted);
        assert_eq!(detail.context_limit, 200_000);
    }
}
