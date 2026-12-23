//! Today: the daily brief shown on the first panel opening of the day, built from free public
//! APIs that need no key: Open-Meteo (weather, air, place search), 60s (news, this day in
//! history; China News and Baidu Baike stand in when it is out of reach), Hitokoto (a line to
//! read), ExchangeRate-API (rates) and ipwho.is (where the user is). The same lookups back the
//! agent's `Info` tool and chat's `INFO:` line.
use crate::storage::config::{app_data_dir, local_day, Place};
use chrono::{Local, Timelike, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Glimpse";
/// A brief younger than this is shown as is; Today's refresh button fetches a new one.
const BRIEF_TTL_SECS: i64 = 30 * 60;
/// Where an IP address is changes rarely, so the lookup is reused for this long.
const IP_TTL_SECS: i64 = 6 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlaceInfo {
    pub name: String,
    pub region: String,
    pub lat: f64,
    pub lon: f64,
    /// Found from the IP address rather than picked in Settings.
    pub auto: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DayForecast {
    pub date: String,
    pub code: i64,
    pub text: String,
    pub max: f64,
    pub min: f64,
    pub rain: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HourForecast {
    /// `HH:MM`
    pub time: String,
    pub temp: f64,
    pub code: i64,
    pub rain: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Weather {
    pub temp: f64,
    pub feels: f64,
    pub humidity: f64,
    pub wind: f64,
    pub code: i64,
    pub text: String,
    pub is_day: bool,
    pub days: Vec<DayForecast>,
    pub hours: Vec<HourForecast>,
    pub sunrise: Option<String>,
    pub sunset: Option<String>,
    pub uv_max: Option<f64>,
    pub aqi: Option<i64>,
    pub aqi_text: Option<String>,
    pub pm25: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct News {
    pub items: Vec<String>,
    pub link: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HistoryItem {
    pub year: String,
    pub title: String,
    pub link: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Quote {
    pub text: String,
    pub from: String,
}

/// The model's opening line for the day and a few things worth doing.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Insight {
    pub line: String,
    pub tips: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TodayBrief {
    /// Local `YYYY-MM-DD` the brief is for.
    pub day: String,
    pub place: Option<PlaceInfo>,
    pub place_error: Option<String>,
    pub weather: Option<Weather>,
    pub news: Option<News>,
    pub history: Vec<HistoryItem>,
    pub quote: Option<Quote>,
    pub insight: Option<Insight>,
    pub fetched_at: i64,
}

/// What `~/.glimpse/today.json` keeps between starts, so a restart neither refetches
/// everything nor asks the model for the day's lines again.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct TodayCache {
    brief: Option<TodayBrief>,
    ip_place: Option<PlaceInfo>,
    ip_checked_at: i64,
}

static CACHE: Mutex<Option<TodayCache>> = Mutex::new(None);

fn cache_path() -> std::path::PathBuf {
    app_data_dir().join("today.json")
}

fn with_cache<T>(f: impl FnOnce(&mut TodayCache) -> T) -> T {
    let mut guard = CACHE.lock().unwrap();
    let cache = guard.get_or_insert_with(|| {
        std::fs::read_to_string(cache_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    });
    f(cache)
}

fn save_cache() {
    let json = with_cache(|c| serde_json::to_string_pretty(c).ok());
    if let Some(json) = json {
        let _ = std::fs::write(cache_path(), json);
    }
}

fn client() -> reqwest::Client {
    crate::engine::agent_tools::proxied_client(Duration::from_secs(12))
}

/// Location by IP must see the user's own address, so it skips any proxy.
fn direct_client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(8)).build().unwrap_or_default()
}

async fn get_json(client: &reqwest::Client, url: &str) -> Result<Value, String> {
    let resp = client.get(url).header("User-Agent", UA).send().await.map_err(|e| format!("连接失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("服务返回 {}", resp.status().as_u16()));
    }
    resp.json::<Value>().await.map_err(|e| format!("返回的数据读不出来：{e}"))
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

// ---------- place ----------

fn manual_place(p: &Place) -> PlaceInfo {
    PlaceInfo { name: p.name.clone(), region: p.region.clone(), lat: p.lat, lon: p.lon, auto: false }
}

fn parse_ipwho(v: &Value) -> Option<PlaceInfo> {
    if v.get("success").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let (city, region) = (s("city"), s("region"));
    Some(PlaceInfo {
        name: if city.is_empty() { region.clone() } else { city },
        region: [region, s("country")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "),
        lat: v.get("latitude")?.as_f64()?,
        lon: v.get("longitude")?.as_f64()?,
        auto: true,
    })
}

fn parse_ip_api(v: &Value) -> Option<PlaceInfo> {
    if v.get("status").and_then(Value::as_str) != Some("success") {
        return None;
    }
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let (city, region) = (s("city"), s("regionName"));
    Some(PlaceInfo {
        name: if city.is_empty() { region.clone() } else { city },
        region: [region, s("country")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "),
        lat: v.get("lat")?.as_f64()?,
        lon: v.get("lon")?.as_f64()?,
        auto: true,
    })
}

async fn ip_place() -> Result<PlaceInfo, String> {
    let now = Utc::now().timestamp();
    if let Some(p) = with_cache(|c| c.ip_place.clone().filter(|_| now - c.ip_checked_at < IP_TTL_SECS)) {
        return Ok(p);
    }
    let direct = direct_client();
    let mut found = match get_json(&direct, "https://ipwho.is/?lang=zh-CN&fields=success,city,region,country,latitude,longitude").await {
        Ok(v) => parse_ipwho(&v),
        Err(_) => None,
    };
    if found.is_none() {
        found = get_json(&direct, "http://ip-api.com/json/?lang=zh-CN&fields=status,city,regionName,country,lat,lon")
            .await
            .ok()
            .and_then(|v| parse_ip_api(&v));
    }
    if found.is_none() {
        let proxied = client();
        found = get_json(&proxied, "https://ipwho.is/?lang=zh-CN&fields=success,city,region,country,latitude,longitude")
            .await
            .ok()
            .and_then(|v| parse_ipwho(&v));
    }
    let place = found.ok_or("没能根据 IP 判断所在城市，可以在 设置 → 通用 里手动选一个")?;
    with_cache(|c| {
        c.ip_place = Some(place.clone());
        c.ip_checked_at = now;
    });
    save_cache();
    Ok(place)
}

/// The place from Settings, or the one the IP address points to.
pub async fn current_place(manual: Option<&Place>) -> Result<PlaceInfo, String> {
    match manual {
        Some(p) => Ok(manual_place(p)),
        None => ip_place().await,
    }
}

fn parse_places(v: &Value) -> Vec<Place> {
    let Some(results) = v.get("results").and_then(Value::as_array) else { return Vec::new() };
    results
        .iter()
        .filter_map(|r| {
            let s = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let mut region: Vec<String> = Vec::new();
            for k in ["admin2", "admin1", "country"] {
                let part = s(k);
                // `杭州市` under `杭州` repeats the name.
                if !part.is_empty() && !part.starts_with(&s("name")) && !region.contains(&part) {
                    region.push(part);
                }
            }
            Some(Place {
                name: s("name"),
                region: region.join(" · "),
                lat: r.get("latitude")?.as_f64()?,
                lon: r.get("longitude")?.as_f64()?,
            })
        })
        .filter(|p| !p.name.is_empty())
        .collect()
}

/// Cities matching `query`, for the place picker in Settings and `weather` lookups by name.
pub async fn search_places(query: &str) -> Result<Vec<Place>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=8&language=zh&format=json", enc(q));
    Ok(parse_places(&get_json(&client(), &url).await?))
}

// ---------- weather ----------

/// WMO weather codes as Open-Meteo reports them.
pub fn weather_text(code: i64) -> &'static str {
    match code {
        0 => "晴",
        1 => "晴间多云",
        2 => "多云",
        3 => "阴",
        45 | 48 => "雾",
        51 | 53 | 55 => "毛毛雨",
        56 | 57 => "冻毛毛雨",
        61 => "小雨",
        63 => "中雨",
        65 => "大雨",
        66 | 67 => "冻雨",
        71 => "小雪",
        73 => "中雪",
        75 => "大雪",
        77 => "雪粒",
        80 => "阵雨",
        81 => "中阵雨",
        82 => "强阵雨",
        85 | 86 => "阵雪",
        95 => "雷阵雨",
        96 | 99 => "雷阵雨伴冰雹",
        _ => "天气未知",
    }
}

/// US AQI bands in the wording Chinese weather apps use.
pub fn aqi_text(aqi: i64) -> &'static str {
    match aqi {
        i64::MIN..=50 => "优",
        51..=100 => "良",
        101..=150 => "轻度污染",
        151..=200 => "中度污染",
        201..=300 => "重度污染",
        _ => "严重污染",
    }
}

fn hm(iso: &str) -> String {
    iso.split('T').nth(1).unwrap_or(iso).chars().take(5).collect()
}

fn parse_weather(forecast: &Value, air: Option<&Value>) -> Option<Weather> {
    let cur = forecast.get("current")?;
    let f = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64);
    let code = cur.get("weather_code")?.as_i64()?;
    let daily = forecast.get("daily")?;
    let col = |k: &str| daily.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let (dates, codes, maxs, mins, rains) =
        (col("time"), col("weather_code"), col("temperature_2m_max"), col("temperature_2m_min"), col("precipitation_probability_max"));
    let days = dates
        .iter()
        .enumerate()
        .filter_map(|(i, d)| {
            let code = codes.get(i)?.as_i64()?;
            Some(DayForecast {
                date: d.as_str()?.to_string(),
                code,
                text: weather_text(code).to_string(),
                max: maxs.get(i)?.as_f64()?,
                min: mins.get(i)?.as_f64()?,
                rain: rains.get(i).and_then(Value::as_i64),
            })
        })
        .collect();
    let hourly = forecast.get("hourly");
    let hcol = |k: &str| hourly.and_then(|h| h.get(k)).and_then(Value::as_array).cloned().unwrap_or_default();
    let (htimes, htemps, hcodes, hrains) = (hcol("time"), hcol("temperature_2m"), hcol("weather_code"), hcol("precipitation_probability"));
    let hours = htimes
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            Some(HourForecast {
                time: hm(t.as_str()?),
                temp: htemps.get(i)?.as_f64()?,
                code: hcodes.get(i)?.as_i64()?,
                rain: hrains.get(i).and_then(Value::as_i64),
            })
        })
        .collect();
    let first = |k: &str| daily.get(k).and_then(Value::as_array).and_then(|a| a.first()).cloned();
    let air_cur = air.and_then(|a| a.get("current"));
    let aqi = air_cur.and_then(|a| a.get("us_aqi")).and_then(Value::as_f64).map(|x| x.round() as i64);
    Some(Weather {
        temp: f(cur, "temperature_2m")?,
        feels: f(cur, "apparent_temperature").unwrap_or_default(),
        humidity: f(cur, "relative_humidity_2m").unwrap_or_default(),
        wind: f(cur, "wind_speed_10m").unwrap_or_default(),
        code,
        text: weather_text(code).to_string(),
        is_day: cur.get("is_day").and_then(Value::as_i64) != Some(0),
        days,
        hours,
        sunrise: first("sunrise").and_then(|v| v.as_str().map(hm)),
        sunset: first("sunset").and_then(|v| v.as_str().map(hm)),
        uv_max: first("uv_index_max").and_then(|v| v.as_f64()),
        aqi,
        aqi_text: aqi.map(|a| aqi_text(a).to_string()),
        pm25: air_cur.and_then(|a| f(a, "pm2_5")),
    })
}

pub async fn weather(lat: f64, lon: f64) -> Result<Weather, String> {
    let forecast_url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}\
         &current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m,is_day\
         &hourly=temperature_2m,weather_code,precipitation_probability&forecast_hours=13\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset,uv_index_max\
         &timezone=auto&forecast_days=3"
    );
    let air_url = format!(
        "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat:.4}&longitude={lon:.4}&current=us_aqi,pm2_5&timezone=auto"
    );
    let proxied = client();
    let (mut forecast, mut air) = tokio::join!(get_json(&proxied, &forecast_url), get_json(&proxied, &air_url));
    if forecast.is_err() {
        let direct = direct_client();
        (forecast, air) = tokio::join!(get_json(&direct, &forecast_url), get_json(&direct, &air_url));
    }
    parse_weather(&forecast?, air.ok().as_ref()).ok_or_else(|| "天气数据格式和预期不同".to_string())
}

// ---------- news, history, quote, rates ----------

fn parse_60s_news(v: &Value) -> Option<News> {
    let data = v.get("data")?;
    let items: Vec<String> =
        data.get("news")?.as_array()?.iter().filter_map(|x| x.as_str().map(|s| s.trim().to_string())).filter(|s| !s.is_empty()).collect();
    (!items.is_empty()).then(|| News {
        items,
        link: data.get("link").and_then(Value::as_str).map(str::to_string),
        source: "每天 60 秒读懂世界".into(),
    })
}

/// `<item><title>` entries of an RSS feed, for the fallback news source.
fn parse_rss_titles(xml: &str, max: usize) -> Vec<String> {
    let re = regex::Regex::new(r"(?s)<item>.*?<title>(?:<!\[CDATA\[)?(.*?)(?:\]\]>)?</title>").expect("valid regex");
    re.captures_iter(xml)
        .filter_map(|c| c.get(1).map(|m| m.as_str().trim().replace("&amp;", "&").replace("&quot;", "\"")))
        .filter(|t| !t.is_empty())
        .take(max)
        .collect()
}

pub async fn news() -> Result<News, String> {
    let client = client();
    if let Some(n) = get_json(&client, "https://60s.viki.moe/v2/60s").await.ok().and_then(|v| parse_60s_news(&v)) {
        return Ok(n);
    }
    let xml = client
        .get("https://www.chinanews.com.cn/rss/scroll-news.xml")
        .header("User-Agent", UA)
        .send()
        .await
        .map_err(|e| format!("新闻源连不上：{e}"))?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let items = parse_rss_titles(&xml, 15);
    if items.is_empty() {
        return Err("新闻源暂时没有内容".into());
    }
    Ok(News { items, link: Some("https://www.chinanews.com.cn/scroll-news/news1.html".into()), source: "中国新闻网".into() })
}

/// A day's events. 60s calls the kind `event_type`; Baidu Baike calls it `type` and leaves
/// links inside its titles.
fn parse_history(items: &Value, max: usize) -> Vec<HistoryItem> {
    let Some(items) = items.as_array() else { return Vec::new() };
    let tag = regex::Regex::new(r"<[^>]*>").expect("valid regex");
    let mut out: Vec<(bool, HistoryItem)> = items
        .iter()
        .filter_map(|x| {
            let s = |k: &str| x.get(k).and_then(Value::as_str).map(str::to_string);
            let kind = s("event_type").or_else(|| s("type"));
            let title = tag.replace_all(&s("title")?, "").trim().to_string();
            Some((kind.as_deref() == Some("event"), HistoryItem { year: s("year")?, title, link: s("link") }))
        })
        .collect();
    // Events read better than birthdays; the order within each kind stays chronological.
    out.sort_by_key(|(event, _)| !*event);
    out.into_iter().map(|(_, h)| h).take(max).collect()
}

pub async fn history() -> Result<Vec<HistoryItem>, String> {
    let client = client();
    if let Ok(v) = get_json(&client, "https://60s.viki.moe/v2/today-in-history").await {
        let items = parse_history(&v["data"]["items"], 8);
        if !items.is_empty() {
            return Ok(items);
        }
    }
    let now = Local::now();
    let (month, day) = (now.format("%m").to_string(), now.format("%m%d").to_string());
    let v = get_json(&client, &format!("https://baike.baidu.com/cms/home/eventsOnHistory/{month}.json")).await?;
    let items = parse_history(&v[&month][&day], 8);
    if items.is_empty() {
        return Err("今天的历史条目暂时取不到".into());
    }
    Ok(items)
}

fn parse_hitokoto(v: &Value) -> Option<Quote> {
    let text = v.get("hitokoto")?.as_str()?.trim().to_string();
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let (from, who) = (s("from"), s("from_who"));
    let from = match (from.is_empty(), who.is_empty() || who == from) {
        (false, false) => format!("{who}《{from}》"),
        (false, true) => format!("《{from}》"),
        (true, false) => who,
        (true, true) => String::new(),
    };
    (!text.is_empty()).then_some(Quote { text, from })
}

pub async fn quote() -> Result<Quote, String> {
    let v = get_json(&client(), "https://v1.hitokoto.cn/?c=d&c=i&c=k&encode=json").await?;
    parse_hitokoto(&v).ok_or_else(|| "一言暂时取不到".to_string())
}

/// `USD/CNY`, `usd cny`, `美元` … as `(base, target)`; the target defaults to CNY (or USD for CNY).
fn parse_rate_query(q: &str) -> (String, Option<String>) {
    let alias = |s: &str| -> String {
        match s.trim() {
            "美元" | "美金" => "USD".into(),
            "人民币" | "元" => "CNY".into(),
            "欧元" => "EUR".into(),
            "日元" => "JPY".into(),
            "港币" | "港元" => "HKD".into(),
            "英镑" => "GBP".into(),
            "韩元" => "KRW".into(),
            "新台币" | "台币" => "TWD".into(),
            other => other.to_ascii_uppercase(),
        }
    };
    let parts: Vec<String> =
        q.split(|c: char| c == '/' || c == ' ' || c == '-' || c == '→' || c == ',').filter(|s| !s.trim().is_empty()).map(alias).collect();
    match parts.as_slice() {
        [] => ("USD".into(), Some("CNY".into())),
        [base] => {
            let target = if base == "CNY" { "USD" } else { "CNY" };
            (base.clone(), Some(target.into()))
        }
        [base, target, ..] => (base.clone(), Some(target.clone())),
    }
}

pub async fn rate(query: &str) -> Result<String, String> {
    let (base, target) = parse_rate_query(query);
    if base.len() != 3 || !base.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(format!("{base} 不是货币代码，写成 USD/CNY 这样"));
    }
    let v = get_json(&client(), &format!("https://open.er-api.com/v6/latest/{base}")).await?;
    let rates = v.get("rates").and_then(Value::as_object).ok_or("汇率服务没有返回数据")?;
    let updated = v.get("time_last_update_unix").and_then(Value::as_i64).and_then(|t| chrono::DateTime::from_timestamp(t, 0));
    let when = updated.map(|t| t.with_timezone(&Local).format("%m-%d %H:%M").to_string()).unwrap_or_default();
    let mut codes: Vec<String> = target.into_iter().collect();
    for c in ["CNY", "USD", "EUR", "JPY", "HKD", "GBP"] {
        if codes.len() < 4 && c != base && !codes.iter().any(|x| x == c) {
            codes.push(c.to_string());
        }
    }
    let lines: Vec<String> = codes
        .iter()
        .filter_map(|code| rates.get(code).and_then(Value::as_f64).map(|r| format!("1 {base} = {r:.4} {code}")))
        .collect();
    if lines.is_empty() {
        return Err(format!("没有 {base} 的汇率"));
    }
    Ok(format!("{}\n（ExchangeRate-API，更新于 {when}）", lines.join("\n")))
}

// ---------- the brief ----------

fn place_matches(brief: &TodayBrief, manual: Option<&Place>) -> bool {
    match (manual, &brief.place) {
        (Some(m), Some(p)) => !p.auto && p.name == m.name && (p.lat - m.lat).abs() < 1e-4 && (p.lon - m.lon).abs() < 1e-4,
        (None, Some(p)) => p.auto,
        (None, None) => true,
        (Some(_), None) => false,
    }
}

/// Today's brief, fetched again when it is older than half an hour, the place changed or
/// `force` is set. A section that fails keeps what the same day's earlier brief had.
pub async fn brief(manual: Option<Place>, force: bool) -> TodayBrief {
    let day = local_day();
    let now = Utc::now().timestamp();
    let prev = with_cache(|c| c.brief.clone()).filter(|b| b.day == day);
    if let Some(b) = prev.as_ref().filter(|b| {
        !force && b.weather.is_some() && now - b.fetched_at < BRIEF_TTL_SECS && place_matches(b, manual.as_ref())
    }) {
        return b.clone();
    }
    let place = current_place(manual.as_ref()).await;
    let (w, n, h, q) = tokio::join!(
        async {
            match &place {
                Ok(p) => weather(p.lat, p.lon).await.ok(),
                Err(_) => None,
            }
        },
        news(),
        async {
            // What happened on this day stays the same until midnight.
            match prev.as_ref().filter(|b| !b.history.is_empty()) {
                Some(b) => b.history.clone(),
                None => history().await.unwrap_or_default(),
            }
        },
        quote()
    );
    let same_place = prev.as_ref().is_some_and(|b| place_matches(b, manual.as_ref()));
    let brief = TodayBrief {
        day,
        place_error: place.as_ref().err().cloned(),
        place: place.ok(),
        weather: w.or_else(|| prev.as_ref().filter(|_| same_place).and_then(|b| b.weather.clone())),
        news: n.ok().or_else(|| prev.as_ref().and_then(|b| b.news.clone())),
        history: h,
        quote: q.ok().or_else(|| prev.as_ref().and_then(|b| b.quote.clone())),
        insight: prev.as_ref().filter(|_| same_place).and_then(|b| b.insight.clone()),
        fetched_at: now,
    };
    with_cache(|c| c.brief = Some(brief.clone()));
    save_cache();
    brief
}

/// Stores the model's lines on today's brief.
pub fn set_insight(insight: Insight) {
    with_cache(|c| {
        if let Some(b) = c.brief.as_mut().filter(|b| b.day == local_day()) {
            b.insight = Some(insight);
        }
    });
    save_cache();
}

/// The model's reply in the `LINE:` + `- tip` shape the Today prompt asks for.
pub fn parse_insight(reply: &str) -> Option<Insight> {
    let mut line = String::new();
    let mut tips = Vec::new();
    for l in reply.lines().map(str::trim) {
        if let Some(rest) = l.strip_prefix("LINE:").or_else(|| l.strip_prefix("LINE：")) {
            line = rest.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("- ").or_else(|| l.strip_prefix("· ")).or_else(|| l.strip_prefix("* ")) {
            if !rest.trim().is_empty() && tips.len() < 3 {
                tips.push(rest.trim().to_string());
            }
        }
    }
    (!line.is_empty() || !tips.is_empty()).then_some(Insight { line, tips })
}

pub fn weather_summary(place: &str, w: &Weather) -> String {
    let mut out = format!(
        "{place} · 现在 {:.0}°C {}，体感 {:.0}°C，湿度 {:.0}%，风 {:.0} km/h",
        w.temp, w.text, w.feels, w.humidity, w.wind
    );
    if let (Some(aqi), Some(t)) = (w.aqi, &w.aqi_text) {
        out.push_str(&format!("，空气 {t}（AQI {aqi}"));
        if let Some(pm) = w.pm25 {
            out.push_str(&format!("，PM2.5 {pm:.0}"));
        }
        out.push('）');
    }
    for (i, d) in w.days.iter().enumerate() {
        let label = ["今天", "明天", "后天"].get(i).copied().unwrap_or(d.date.as_str());
        out.push_str(&format!("\n{label} {:.0}~{:.0}°C {}", d.min, d.max, d.text));
        if let Some(r) = d.rain {
            out.push_str(&format!("，降水概率 {r}%"));
        }
        if i == 0 {
            if let (Some(up), Some(down)) = (&w.sunrise, &w.sunset) {
                out.push_str(&format!("，日出 {up}，日落 {down}"));
            }
            if let Some(uv) = w.uv_max {
                out.push_str(&format!("，紫外线指数 {uv:.0}"));
            }
        }
    }
    let next: Vec<String> = w.hours.iter().skip(1).step_by(3).take(4).map(|h| format!("{} {:.0}°C {}", h.time, h.temp, weather_text(h.code))).collect();
    if !next.is_empty() {
        out.push_str(&format!("\n接下来：{}", next.join(" · ")));
    }
    out
}

fn news_text(n: &News, max: usize) -> String {
    let mut out = format!("今天的新闻（{}）：", n.source);
    for (i, item) in n.items.iter().take(max).enumerate() {
        out.push_str(&format!("\n{}. {item}", i + 1));
    }
    out
}

fn history_text(items: &[HistoryItem]) -> String {
    let mut out = String::from("历史上的今天：");
    for h in items {
        out.push_str(&format!("\n- {} 年 · {}", h.year, h.title));
    }
    out
}

fn quote_text(q: &Quote) -> String {
    if q.from.is_empty() {
        format!("「{}」", q.text)
    } else {
        format!("「{}」 —— {}", q.text, q.from)
    }
}

/// The brief as plain text, for the model.
pub fn brief_text(b: &TodayBrief) -> String {
    let now = Local::now();
    let weekday = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"]
        [chrono::Datelike::weekday(&now).num_days_from_monday() as usize];
    let mut parts = vec![format!("{} {weekday} {}", now.format("%Y-%m-%d"), now.format("%H:%M"))];
    match (&b.place, &b.weather) {
        (Some(p), Some(w)) => parts.push(weather_summary(&p.name, w)),
        (Some(p), None) => parts.push(format!("所在地：{}（天气暂时取不到）", p.name)),
        _ => {}
    }
    if let Some(n) = &b.news {
        parts.push(news_text(n, 8));
    }
    if !b.history.is_empty() {
        parts.push(history_text(&b.history[..b.history.len().min(4)]));
    }
    if let Some(q) = &b.quote {
        parts.push(format!("今日一言：{}", quote_text(q)));
    }
    parts.join("\n\n")
}

/// The brief as a few sentences to read aloud: the weather, what is due today, how many things
/// wait for the user's answer and the top headlines.
pub fn spoken_brief(b: &TodayBrief, due_today: &[(String, String)], waiting: usize) -> String {
    let mut parts = Vec::new();
    if let (Some(p), Some(w)) = (&b.place, &b.weather) {
        let mut s = format!("{}现在{:.0}度，{}", p.name, w.temp, w.text);
        if let Some(d) = w.days.first() {
            s.push_str(&format!("，今天{:.0}到{:.0}度", d.min, d.max));
            if let Some(rain) = d.rain.filter(|r| *r >= 40) {
                s.push_str(&format!("，降雨概率{rain}%，记得带伞"));
            }
        }
        parts.push(s + "。");
    }
    if due_today.is_empty() {
        parts.push("今天没有提醒。".to_string());
    } else {
        let items: Vec<String> = due_today.iter().take(4).map(|(at, text)| format!("{at} {text}")).collect();
        parts.push(format!("今天有{}个提醒：{}。", due_today.len(), items.join("；")));
    }
    if waiting > 0 {
        parts.push(format!("有{waiting}件事等你确认。"));
    }
    if let Some(n) = b.news.as_ref().filter(|n| !n.items.is_empty()) {
        let heads: Vec<&str> = n.items.iter().take(3).map(|i| i.trim().trim_end_matches('。')).collect();
        parts.push(format!("新闻：{}。", heads.join("；")));
    }
    parts.concat()
}

/// `weather` / `天气` … as the lookup kind they name.
pub fn normalize_kind(kind: &str) -> Option<&'static str> {
    Some(match kind.trim().to_ascii_lowercase().as_str() {
        "weather" | "天气" => "weather",
        "news" | "新闻" => "news",
        "history" | "历史" | "历史上的今天" => "history",
        "quote" | "名言" | "一言" | "一句话" => "quote",
        "rate" | "rates" | "exchange" | "汇率" => "rate",
        "location" | "place" | "位置" | "所在地" => "location",
        "today" | "今天" | "今日" => "today",
        _ => return None,
    })
}

pub const LOOKUP_KINDS: &str = "weather / news / history / quote / rate / location / today";

/// One lookup for the agent's `Info` tool and chat's `INFO:` line, as text for the model.
pub async fn lookup(kind: &str, query: &str, manual: Option<Place>) -> Result<String, String> {
    let query = query.trim();
    match normalize_kind(kind).ok_or_else(|| format!("没有 {kind} 这种资料，可用：{LOOKUP_KINDS}"))? {
        "weather" => {
            let place = if query.is_empty() {
                current_place(manual.as_ref()).await?
            } else {
                let found = search_places(query).await?;
                let p = found.first().ok_or_else(|| format!("找不到叫「{query}」的地方"))?;
                manual_place(p)
            };
            let w = weather(place.lat, place.lon).await?;
            Ok(weather_summary(&place.name, &w))
        }
        "news" => Ok(news_text(&news().await?, 15)),
        "history" => Ok(history_text(&history().await?)),
        "quote" => Ok(quote_text(&quote().await?)),
        "rate" => rate(query).await,
        "location" => {
            let p = current_place(manual.as_ref()).await?;
            let how = if p.auto { "根据 IP 判断" } else { "用户在设置里选的" };
            Ok(format!("{}（{}，{how}）", p.name, p.region))
        }
        "today" => Ok(brief_text(&brief(manual, false).await)),
        _ => unreachable!("normalize_kind only returns the kinds matched above"),
    }
}

/// Pre-warms Today brief right after startup and refreshes periodically in the background so
/// opening Today is instant and the header temperature stays current. Also pre-generates the
/// evening summary after 20:30 when not yet created.
pub fn spawn_today_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        loop {
            let st = app.state::<crate::state::AppState>();
            let manual = st.runtime.lock().unwrap().config.location.clone();
            let mut b = brief(manual, false).await;
            let _ = app.emit("glimpse://today-updated", &b);

            if b.insight.is_none() {
                if let Ok(ins) = crate::commands::refresh_today_insight_inner(&st, false).await {
                    b.insight = Some(ins);
                    let _ = app.emit("glimpse://today-updated", &b);
                }
            }

            let now = Local::now();
            if now.hour() > 20 || (now.hour() == 20 && now.minute() >= 30) {
                let missing_summary = {
                    let conn = st.db.lock().unwrap();
                    matches!(crate::storage::life::get_today_summary(&conn), Ok(None))
                };
                if missing_summary {
                    let _ = crate::commands::generate_evening_summary_inner(&app, &st).await;
                }
            }

            tokio::time::sleep(Duration::from_secs(25 * 60)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_brief_aloud_in_a_few_sentences() {
        let brief = TodayBrief {
            day: "2026-12-12".into(),
            place: None,
            place_error: None,
            weather: None,
            news: Some(News { items: vec!["第一条。".into(), "第二条".into(), "第三条".into(), "第四条".into()], link: None, source: "x".into() }),
            history: Vec::new(),
            quote: None,
            insight: None,
            fetched_at: 0,
        };
        assert_eq!(
            spoken_brief(&brief, &[("15:00".into(), "开周会".into())], 2),
            "今天有1个提醒：15:00 开周会。有2件事等你确认。新闻：第一条；第二条；第三条。"
        );
        assert_eq!(spoken_brief(&TodayBrief { news: None, ..brief }, &[], 0), "今天没有提醒。");
    }

    #[test]
    fn parses_open_meteo_weather() {
        let forecast = serde_json::json!({
            "current": { "temperature_2m": 16.2, "apparent_temperature": 12.4, "relative_humidity_2m": 37, "weather_code": 0, "wind_speed_10m": 12.9, "is_day": 1 },
            "hourly": { "time": ["2026-11-29T14:00", "2026-11-29T15:00"], "temperature_2m": [16.0, 15.1], "weather_code": [0, 3], "precipitation_probability": [0, 10] },
            "daily": { "time": ["2026-11-29", "2026-11-30"], "weather_code": [0, 61], "temperature_2m_max": [16.2, 20.6], "temperature_2m_min": [3.8, 7.9],
                       "precipitation_probability_max": [0, 70], "sunrise": ["2026-11-29T06:45", "2026-11-30T06:46"], "sunset": ["2026-11-29T17:00", "2026-11-30T17:00"], "uv_index_max": [3.7, 3.6] }
        });
        let air = serde_json::json!({ "current": { "us_aqi": 166, "pm2_5": 33.9 } });
        let w = parse_weather(&forecast, Some(&air)).unwrap();
        assert_eq!(w.text, "晴");
        assert_eq!(w.days[1].text, "小雨");
        assert_eq!(w.hours[1].time, "15:00");
        assert_eq!(w.sunrise.as_deref(), Some("06:45"));
        assert_eq!(w.aqi_text.as_deref(), Some("中度污染"));
        let text = weather_summary("南京", &w);
        assert!(text.starts_with("南京 · 现在 16°C 晴"));
        assert!(text.contains("明天 8~21°C 小雨，降水概率 70%"));
    }

    #[test]
    fn parses_places_and_ip() {
        let v = serde_json::json!({ "results": [
            { "name": "南京", "latitude": 32.06, "longitude": 118.78, "country": "中国", "admin1": "江苏", "admin2": "南京" },
            { "name": "南京", "latitude": 23.4, "longitude": 99.7, "country": "中国", "admin1": "云南", "admin2": "临沧市" },
            { "name": "杭州", "latitude": 30.29, "longitude": 120.16, "country": "中国", "admin1": "浙江", "admin2": "杭州市" }
        ]});
        let places = parse_places(&v);
        assert_eq!(places.len(), 3);
        assert_eq!(places[2].region, "浙江 · 中国");
        assert_eq!(places[0].region, "江苏 · 中国");
        assert_eq!(places[1].region, "临沧市 · 云南 · 中国");
        let ip = serde_json::json!({ "success": true, "city": "南京", "region": "江苏省", "country": "中国", "latitude": 32.06, "longitude": 118.77 });
        let p = parse_ipwho(&ip).unwrap();
        assert!(p.auto && p.name == "南京" && p.region == "江苏省 · 中国");
        assert!(parse_ipwho(&serde_json::json!({ "success": false })).is_none());
    }

    #[test]
    fn parses_news_history_and_quote() {
        let news = serde_json::json!({ "data": { "news": ["甲", " 乙 ", ""], "link": "https://example.com/a" } });
        assert_eq!(parse_60s_news(&news).unwrap().items, vec!["甲", "乙"]);
        let rss = "<rss><channel><title>站名</title><item><title><![CDATA[第一条]]></title></item><item><title>A &amp; B</title></item></channel></rss>";
        assert_eq!(parse_rss_titles(rss, 5), vec!["第一条", "A & B"]);
        let hist = serde_json::json!({ "data": { "items": [
            { "year": "1427", "title": "某人出生", "event_type": "birth" },
            { "year": "1947", "title": "某项决议通过", "event_type": "event", "link": "https://example.com" }
        ]}});
        let items = parse_history(&hist["data"]["items"], 5);
        assert_eq!(items[0].year, "1947");
        let baike = serde_json::json!([
            { "year": "1901", "title": "妇产科专家<a target=\"_blank\" href=\"https://example.com/a\">林巧稚</a>出生", "type": "birth", "link": "https://example.com/a" },
            { "year": "208", "title": "<a href=\"https://example.com/b\">周瑜</a>火烧赤壁\n", "type": "event", "link": "https://example.com/b" }
        ]);
        let titles: Vec<_> = parse_history(&baike, 5).into_iter().map(|h| h.title).collect();
        assert_eq!(titles, vec!["周瑜火烧赤壁", "妇产科专家林巧稚出生"]);
        assert!(parse_history(&hist["data"]["none"], 5).is_empty());
        let q = parse_hitokoto(&serde_json::json!({ "hitokoto": "月有盈亏花有开谢", "from": "普天乐·咏世", "from_who": "张鸣善" })).unwrap();
        assert_eq!(quote_text(&q), "「月有盈亏花有开谢」 —— 张鸣善《普天乐·咏世》");
    }

    /// Hits the real services: `cargo test live_sources -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_sources() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let place = current_place(None).await.expect("ip place");
            println!("place: {} ({})", place.name, place.region);
            for (kind, q) in [("weather", ""), ("weather", "杭州"), ("news", ""), ("history", ""), ("quote", ""), ("rate", "USD/CNY")] {
                let out = lookup(kind, q, None).await.unwrap_or_else(|e| panic!("{kind}: {e}"));
                println!("--- {kind} {q}
{}", out.lines().take(4).collect::<Vec<_>>().join("
"));
            }
            let found = search_places("苏州").await.unwrap();
            assert!(found.iter().any(|p| p.name == "苏州"));
        });
    }

    #[test]
    fn reads_rate_queries_kinds_and_insight() {
        assert_eq!(parse_rate_query("USD/CNY"), ("USD".into(), Some("CNY".into())));
        assert_eq!(parse_rate_query("日元"), ("JPY".into(), Some("CNY".into())));
        assert_eq!(parse_rate_query("人民币"), ("CNY".into(), Some("USD".into())));
        assert_eq!(normalize_kind("天气"), Some("weather"));
        assert_eq!(normalize_kind("Weather"), Some("weather"));
        assert_eq!(normalize_kind("stock"), None);
        let ins = parse_insight("LINE:晴到周末，适合出门走走\n- 早晚温差 12 度，带件外套\n- 空气一般，跑步改到室内\n").unwrap();
        assert_eq!(ins.line, "晴到周末，适合出门走走");
        assert_eq!(ins.tips.len(), 2);
        assert!(parse_insight("随便说说").is_none());
    }
}
