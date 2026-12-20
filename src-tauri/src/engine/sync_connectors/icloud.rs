//! Apple iCloud / Standard CalDAV bidirectional sync connector.
//! Uses Apple ID + App-specific password (Basic Auth, DPAPI-encrypted at rest),
//! standard `PROPFIND` / `REPORT` / `PUT` (`If-Match` ETag optimistic lock) / `DELETE`,
//! plus explicit `VTODO` capability detection and protocol downgrade warning.

use crate::engine::agent_tools::proxied_client;
use crate::engine::ics::{self, IcsTime};
use crate::storage::sync_accounts::{
    RemoteCollection, SyncAccountRecord, SyncCredentials, SyncProvider, SyncedItem,
};
use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use regex::Regex;
use reqwest::{Method, StatusCode, Url};
use std::time::Duration;

pub const DEFAULT_ICLOUD_CALDAV_URL: &str = "https://caldav.icloud.com";

pub const ICLOUD_VTODO_LIMITATION_NOTE: &str =
    "Apple 新版 iCloud 提醒事项已限制第三方 CalDAV 写入 VTODO；当前日历（VEVENT）双向同步正常，提醒事项已安全降级为仅同步可用集合。若使用 Nextcloud / Fastmail 等标准 CalDAV 服务仍可完整读写 VTODO。";

fn auth_pair(creds: &SyncCredentials) -> Result<(&str, &str), String> {
    let user = creds
        .username
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("缺少 Apple ID / CalDAV 用户名")?;
    let pass = creds
        .app_password
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or("缺少 App 专用密码")?;
    Ok((user, pass))
}

fn base_url(creds: &SyncCredentials) -> String {
    creds
        .caldav_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_ICLOUD_CALDAV_URL)
        .trim_end_matches('/')
        .to_string()
}

fn resolve_href(base: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_string();
    }
    if let Ok(b) = Url::parse(base) {
        if let Ok(joined) = b.join(href) {
            return joined.to_string();
        }
    }
    format!("{base}/{href}", base = base.trim_end_matches('/'), href = href.trim_start_matches('/'))
}

fn extract_tag_text(xml: &str, tag_name: &str) -> Option<String> {
    let pat = format!(r"(?is)<(?:[a-z0-9_-]+:)?{tag_name}\b[^>]*>(.*?)</(?:[a-z0-9_-]+:)?{tag_name}>");
    let re = Regex::new(&pat).ok()?;
    let cap = re.captures(xml)?;
    let inner = cap.get(1)?.as_str().trim();
    if let Some(href_cap) = Regex::new(r"(?is)<(?:[a-z0-9_-]+:)?href\b[^>]*>(.*?)</(?:[a-z0-9_-]+:)?href>")
        .ok()
        .and_then(|r| r.captures(inner))
    {
        return Some(html_unescape(href_cap.get(1)?.as_str().trim()));
    }
    Some(html_unescape(inner))
}

fn split_responses(xml: &str) -> Vec<&str> {
    let Ok(re) = Regex::new(r"(?is)<(?:[a-z0-9_-]+:)?response\b[^>]*>.*?</(?:[a-z0-9_-]+:)?response>") else {
        return Vec::new();
    };
    re.find_iter(xml).map(|m| m.as_str()).collect()
}

fn html_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

async fn dav_request(
    creds: &SyncCredentials,
    method: &str,
    url: &str,
    depth: Option<&str>,
    body: Option<&str>,
    content_type: &str,
    if_match: Option<&str>,
    if_none_match: bool,
) -> Result<(StatusCode, Option<String>, String), String> {
    let (user, pass) = auth_pair(creds)?;
    let m = Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
    let client = proxied_client(Duration::from_secs(30));
    let mut req = client.request(m, url).basic_auth(user, Some(pass));
    if let Some(d) = depth {
        req = req.header("Depth", d);
    }
    if let Some(etag) = if_match.filter(|s| !s.trim().is_empty()) {
        req = req.header("If-Match", etag.trim());
    }
    if if_none_match {
        req = req.header("If-None-Match", "*");
    }
    if let Some(b) = body {
        req = req
            .header("Content-Type", content_type)
            .body(b.to_string());
    }
    let res = req.send().await.map_err(|e| format!("CalDAV 请求失败：{e}"))?;
    let status = res.status();
    let etag = res
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let text = res.text().await.unwrap_or_default();
    Ok((status, etag, text))
}

pub async fn discover_collections(
    account: &SyncAccountRecord,
) -> Result<(Vec<RemoteCollection>, bool, Option<String>), String> {
    let root = base_url(&account.credentials);
    let principal_propfind = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:">
  <d:prop><d:current-user-principal/></d:prop>
</d:propfind>"#;
    let (status, _, xml1) = dav_request(
        &account.credentials,
        "PROPFIND",
        &root,
        Some("0"),
        Some(principal_propfind),
        "application/xml; charset=utf-8",
        None,
        false,
    )
    .await?;
    if !status.is_success() && status.as_u16() != 207 {
        return Err(format!("iCloud / CalDAV 登录或发现失败 ({status})，请检查 Apple ID 与 App 专用密码"));
    }

    let principal_url = extract_tag_text(&xml1, "current-user-principal")
        .map(|h| resolve_href(&root, &h))
        .unwrap_or_else(|| root.clone());

    let home_propfind = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><c:calendar-home-set/></d:prop>
</d:propfind>"#;
    let (status2, _, xml2) = dav_request(
        &account.credentials,
        "PROPFIND",
        &principal_url,
        Some("0"),
        Some(home_propfind),
        "application/xml; charset=utf-8",
        None,
        false,
    )
    .await?;
    if !status2.is_success() && status2.as_u16() != 207 {
        return Err(format!("获取 CalDAV 日历主目录失败 ({status2})"));
    }

    let home_url = extract_tag_text(&xml2, "calendar-home-set")
        .map(|h| resolve_href(&principal_url, &h))
        .unwrap_or(principal_url);

    let list_propfind = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:displayname/>
    <d:resourcetype/>
    <c:supported-calendar-component-set/>
  </d:prop>
</d:propfind>"#;
    let (status3, _, xml3) = dav_request(
        &account.credentials,
        "PROPFIND",
        &home_url,
        Some("1"),
        Some(list_propfind),
        "application/xml; charset=utf-8",
        None,
        false,
    )
    .await?;
    if !status3.is_success() && status3.as_u16() != 207 {
        return Err(format!("枚举 CalDAV 日历集合失败 ({status3})"));
    }

    let mut collections = Vec::new();
    let mut any_vtodo = false;
    for block in split_responses(&xml3) {
        if !block.to_ascii_lowercase().contains("calendar") {
            continue;
        }
        let Some(href) = extract_tag_text(block, "href") else {
            continue;
        };
        let full_url = resolve_href(&home_url, &href);
        if full_url.trim_end_matches('/') == home_url.trim_end_matches('/') {
            continue;
        }
        let lower = block.to_ascii_uppercase();
        let has_vevent = lower.contains("VEVENT");
        let has_vtodo = lower.contains("VTODO");
        if !has_vevent && !has_vtodo {
            continue;
        }
        let display_name = extract_tag_text(block, "displayname")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                full_url
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or("Calendar")
                    .to_string()
            });
        if has_vevent {
            collections.push(RemoteCollection {
                id: full_url.clone(),
                name: display_name.clone(),
                kind: "calendar".into(),
                read_only: false,
                supports_vtodo: has_vtodo,
            });
        }
        if has_vtodo {
            any_vtodo = true;
            collections.push(RemoteCollection {
                id: format!("vtodo::{full_url}"),
                name: format!("{display_name} (提醒事项)"),
                kind: "tasks".into(),
                read_only: false,
                supports_vtodo: true,
            });
        }
    }

    let (vtodo_supported, vtodo_note) = classify_vtodo_support(&root, any_vtodo);
    Ok((collections, vtodo_supported, vtodo_note))
}

pub fn classify_vtodo_support(caldav_root: &str, found_vtodo_collection: bool) -> (bool, Option<String>) {
    if found_vtodo_collection {
        (true, None)
    } else if caldav_root.to_ascii_lowercase().contains("icloud.com") {
        (false, Some(ICLOUD_VTODO_LIMITATION_NOTE.to_string()))
    } else {
        (
            false,
            Some("该 CalDAV 服务器未声明 VTODO 提醒事项集合，已仅启用日历（VEVENT）同步。".to_string()),
        )
    }
}

fn parse_vtodo_items(
    account_id: &str,
    list_id: &str,
    object_url: &str,
    etag: Option<String>,
    ics_body: &str,
) -> Vec<SyncedItem> {
    let unfolded = ics_body.replace("\r\n ", "").replace("\r\n\t", "").replace("\n ", "");
    let mut out = Vec::new();
    let mut in_vtodo = false;
    let mut uid = String::new();
    let mut summary = String::new();
    let mut desc = None;
    let mut due_date = None;
    let mut done = false;

    for raw_line in unfolded.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.eq_ignore_ascii_case("BEGIN:VTODO") {
            in_vtodo = true;
            uid.clear();
            summary.clear();
            desc = None;
            due_date = None;
            done = false;
            continue;
        }
        if line.eq_ignore_ascii_case("END:VTODO") && in_vtodo {
            in_vtodo = false;
            if !summary.is_empty() {
                let remote_id = if uid.is_empty() { object_url.to_string() } else { uid.clone() };
                out.push(SyncedItem {
                    id: format!("{account_id}:task:{remote_id}"),
                    account_id: account_id.to_string(),
                    provider: SyncProvider::Icloud,
                    item_kind: "task".into(),
                    list_id: list_id.to_string(),
                    remote_id,
                    title: summary.clone(),
                    notes: desc.take(),
                    start_ts: None,
                    end_ts: None,
                    all_day: true,
                    due_date: due_date.take(),
                    done,
                    etag: etag.clone(),
                    raw_url: Some(object_url.to_string()),
                    updated_at: Utc::now().timestamp(),
                });
            }
            continue;
        }
        if !in_vtodo {
            continue;
        }
        let Some((k_part, val)) = line.split_once(':') else { continue };
        let key = k_part.split(';').next().unwrap_or("").to_ascii_uppercase();
        match key.as_str() {
            "UID" => uid = val.trim().to_string(),
            "SUMMARY" => summary = val.replace("\\n", "\n").replace("\\,", ","),
            "DESCRIPTION" => desc = Some(val.replace("\\n", "\n").replace("\\,", ",")),
            "STATUS" => done = val.trim().eq_ignore_ascii_case("COMPLETED"),
            "COMPLETED" => {
                if !val.trim().is_empty() {
                    done = true;
                }
            }
            "DUE" => {
                let digits: String = val.chars().filter(|c| c.is_ascii_digit()).collect();
                if digits.len() >= 8 {
                    due_date = Some(format!("{}-{}-{}", &digits[..4], &digits[4..6], &digits[6..8]));
                }
            }
            _ => {}
        }
    }
    out
}

fn ics_time_to_ts(t: &IcsTime) -> Option<(i64, bool)> {
    match t {
        IcsTime::Date(d) => Local
            .from_local_datetime(&d.and_hms_opt(0, 0, 0)?)
            .single()
            .map(|dt| (dt.timestamp(), true)),
        IcsTime::Utc(dt) => Some((dt.timestamp(), false)),
        IcsTime::Wall { time, .. } => Local
            .from_local_datetime(time)
            .single()
            .map(|d| (d.timestamp(), false)),
    }
}

pub async fn sync_all(
    account: &SyncAccountRecord,
    collections: &[RemoteCollection],
) -> Result<(Vec<SyncedItem>, Vec<SyncedItem>, bool, Option<String>), String> {
    let cal_urls: Vec<String> = if account.selected_calendar_ids.is_empty() {
        collections
            .iter()
            .filter(|c| c.kind == "calendar")
            .take(1)
            .map(|c| c.id.clone())
            .collect()
    } else {
        account.selected_calendar_ids.clone()
    };

    let task_urls: Vec<String> = if account.selected_task_list_ids.is_empty() {
        collections
            .iter()
            .filter(|c| c.kind == "tasks")
            .take(1)
            .map(|c| c.id.clone())
            .collect()
    } else {
        account.selected_task_list_ids.clone()
    };

    let report_body = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><d:getetag/><c:calendar-data/></d:prop>
  <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"/></c:comp-filter></c:filter>
</c:calendar-query>"#;

    let mut events = Vec::new();
    let now = Utc::now().timestamp();
    for col_url in cal_urls {
        let (status, _, xml) = dav_request(
            &account.credentials,
            "REPORT",
            &col_url,
            Some("1"),
            Some(report_body),
            "application/xml; charset=utf-8",
            None,
            false,
        )
        .await?;
        if !status.is_success() && status.as_u16() != 207 {
            return Err(format!("读取 CalDAV 日历失败 ({status})"));
        }
        for resp in split_responses(&xml) {
            let Some(href) = extract_tag_text(resp, "href") else { continue };
            let obj_url = resolve_href(&col_url, &href);
            let etag = extract_tag_text(resp, "getetag");
            let Some(cal_data) = extract_tag_text(resp, "calendar-data") else { continue };
            if let Ok(parsed) = ics::parse(&cal_data) {
                for ev in parsed.events {
                    let Some((start_ts, all_day)) = ics_time_to_ts(&ev.start) else { continue };
                    let end_ts = ev.end.as_ref().and_then(ics_time_to_ts).map(|x| x.0);
                    events.push(SyncedItem {
                        id: format!("{}:event:{}", account.id, ev.uid),
                        account_id: account.id.clone(),
                        provider: SyncProvider::Icloud,
                        item_kind: "event".into(),
                        list_id: col_url.clone(),
                        remote_id: ev.uid,
                        title: ev.summary,
                        notes: ev.description,
                        start_ts: Some(start_ts),
                        end_ts,
                        all_day,
                        due_date: None,
                        done: false,
                        etag: etag.clone(),
                        raw_url: Some(obj_url.clone()),
                        updated_at: now,
                    });
                }
            }
        }
    }

    let mut tasks = Vec::new();
    let mut vtodo_supported = !collections.iter().any(|c| c.kind == "tasks") || account.vtodo_supported;
    let mut vtodo_note = account.vtodo_note.clone();

    let vtodo_report = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><d:getetag/><c:calendar-data/></d:prop>
  <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VTODO"/></c:comp-filter></c:filter>
</c:calendar-query>"#;
    for raw_list_id in task_urls {
        let col_url = raw_list_id.strip_prefix("vtodo::").unwrap_or(&raw_list_id);
        let (status, _, xml) = dav_request(
            &account.credentials,
            "REPORT",
            col_url,
            Some("1"),
            Some(vtodo_report),
            "application/xml; charset=utf-8",
            None,
            false,
        )
        .await?;
        if matches!(status, StatusCode::FORBIDDEN | StatusCode::METHOD_NOT_ALLOWED | StatusCode::PRECONDITION_FAILED) {
            vtodo_supported = false;
            vtodo_note = Some(ICLOUD_VTODO_LIMITATION_NOTE.to_string());
            continue;
        }
        if !status.is_success() && status.as_u16() != 207 {
            continue;
        }
        for resp in split_responses(&xml) {
            let Some(href) = extract_tag_text(resp, "href") else { continue };
            let obj_url = resolve_href(col_url, &href);
            let etag = extract_tag_text(resp, "getetag");
            let Some(cal_data) = extract_tag_text(resp, "calendar-data") else { continue };
            tasks.extend(parse_vtodo_items(
                &account.id,
                &raw_list_id,
                &obj_url,
                etag,
                &cal_data,
            ));
        }
    }

    Ok((events, tasks, vtodo_supported, vtodo_note))
}

pub fn build_vevent_ics(
    uid: &str,
    title: &str,
    notes: Option<&str>,
    start_ts: i64,
    end_ts: i64,
    all_day: bool,
) -> String {
    let dtstamp = Utc::now().format("%Y%m%dT%H%M%SZ");
    let (dtstart, dtend) = if all_day {
        let s = Local
            .timestamp_opt(start_ts, 0)
            .single()
            .map(|d| d.format("%Y%m%d").to_string())
            .unwrap_or_default();
        let e = Local
            .timestamp_opt(end_ts.max(start_ts + 86400), 0)
            .single()
            .map(|d| d.format("%Y%m%d").to_string())
            .unwrap_or_default();
        (format!("DTSTART;VALUE=DATE:{s}"), format!("DTEND;VALUE=DATE:{e}"))
    } else {
        let s = DateTime::<Utc>::from_timestamp(start_ts, 0)
            .map(|d| d.format("%Y%m%dT%H%M%SZ").to_string())
            .unwrap_or_default();
        let e = DateTime::<Utc>::from_timestamp(end_ts, 0)
            .map(|d| d.format("%Y%m%dT%H%M%SZ").to_string())
            .unwrap_or_default();
        (format!("DTSTART:{s}"), format!("DTEND:{e}"))
    };
    let esc = |s: &str| s.replace('\\', "\\\\").replace(',', "\\,").replace('\n', "\\n");
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//Glimpse//CalDAV Sync//EN".to_string(),
        "BEGIN:VEVENT".to_string(),
        format!("UID:{uid}"),
        format!("DTSTAMP:{dtstamp}"),
        dtstart,
        dtend,
        format!("SUMMARY:{}", esc(title)),
    ];
    if let Some(n) = notes.filter(|s| !s.trim().is_empty()) {
        lines.push(format!("DESCRIPTION:{}", esc(n)));
    }
    lines.push("END:VEVENT".to_string());
    lines.push("END:VCALENDAR".to_string());
    lines.join("\r\n") + "\r\n"
}

pub fn build_vtodo_ics(
    uid: &str,
    title: &str,
    notes: Option<&str>,
    due_date: Option<&str>,
    done: bool,
) -> String {
    let dtstamp = Utc::now().format("%Y%m%dT%H%M%SZ");
    let esc = |s: &str| s.replace('\\', "\\\\").replace(',', "\\,").replace('\n', "\\n");
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//Glimpse//CalDAV Sync//EN".to_string(),
        "BEGIN:VTODO".to_string(),
        format!("UID:{uid}"),
        format!("DTSTAMP:{dtstamp}"),
        format!("SUMMARY:{}", esc(title)),
        format!("STATUS:{}", if done { "COMPLETED" } else { "NEEDS-ACTION" }),
    ];
    if let Some(d) = due_date.and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()) {
        lines.push(format!("DUE;VALUE=DATE:{}", d.format("%Y%m%d")));
    }
    if let Some(n) = notes.filter(|s| !s.trim().is_empty()) {
        lines.push(format!("DESCRIPTION:{}", esc(n)));
    }
    lines.push("END:VTODO".to_string());
    lines.push("END:VCALENDAR".to_string());
    lines.join("\r\n") + "\r\n"
}

pub async fn put_event(
    account: &SyncAccountRecord,
    calendar_url: &str,
    uid: &str,
    existing_url: Option<&str>,
    if_match_etag: Option<&str>,
    title: &str,
    notes: Option<&str>,
    start_ts: i64,
    end_ts: i64,
    all_day: bool,
) -> Result<SyncedItem, String> {
    let target_url = existing_url
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}/{}.ics", calendar_url.trim_end_matches('/'), uid));
    let ics_body = build_vevent_ics(uid, title, notes, start_ts, end_ts, all_day);
    let is_create = existing_url.is_none();
    let (status, resp_etag, body) = dav_request(
        &account.credentials,
        "PUT",
        &target_url,
        None,
        Some(&ics_body),
        "text/calendar; charset=utf-8",
        if is_create { None } else { if_match_etag },
        is_create,
    )
    .await?;
    if status == StatusCode::PRECONDITION_FAILED {
        return Err("远端 iCloud / CalDAV 日程已被其他设备修改（ETag 冲突），请先点击「立即同步」刷新后再试。".into());
    }
    if !status.is_success() {
        return Err(format!("写入 CalDAV 日程失败 ({status})：{body}"));
    }
    Ok(SyncedItem {
        id: format!("{}:event:{uid}", account.id),
        account_id: account.id.clone(),
        provider: SyncProvider::Icloud,
        item_kind: "event".into(),
        list_id: calendar_url.to_string(),
        remote_id: uid.to_string(),
        title: title.to_string(),
        notes: notes.map(str::to_string),
        start_ts: Some(start_ts),
        end_ts: Some(end_ts),
        all_day,
        due_date: None,
        done: false,
        etag: resp_etag.or_else(|| if_match_etag.map(str::to_string)),
        raw_url: Some(target_url),
        updated_at: Utc::now().timestamp(),
    })
}

pub async fn delete_object(
    account: &SyncAccountRecord,
    object_url: &str,
    if_match_etag: Option<&str>,
) -> Result<(), String> {
    let (status, _, body) = dav_request(
        &account.credentials,
        "DELETE",
        object_url,
        None,
        None,
        "text/calendar; charset=utf-8",
        if_match_etag,
        false,
    )
    .await?;
    if status == StatusCode::PRECONDITION_FAILED {
        return Err("远端对象 ETag 已变化，请先同步后再删除。".into());
    }
    if !status.is_success() && status != StatusCode::NOT_FOUND {
        return Err(format!("删除 CalDAV 对象失败 ({status})：{body}"));
    }
    Ok(())
}

pub async fn put_vtodo(
    account: &SyncAccountRecord,
    raw_list_id: &str,
    uid: &str,
    existing_url: Option<&str>,
    if_match_etag: Option<&str>,
    title: &str,
    notes: Option<&str>,
    due_date: Option<&str>,
    done: bool,
) -> Result<SyncedItem, String> {
    if !account.vtodo_supported {
        return Err(account
            .vtodo_note
            .clone()
            .unwrap_or_else(|| ICLOUD_VTODO_LIMITATION_NOTE.to_string()));
    }
    let col_url = raw_list_id.strip_prefix("vtodo::").unwrap_or(raw_list_id);
    let target_url = existing_url
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}/{}.ics", col_url.trim_end_matches('/'), uid));
    let ics_body = build_vtodo_ics(uid, title, notes, due_date, done);
    let is_create = existing_url.is_none();
    let (status, resp_etag, body) = dav_request(
        &account.credentials,
        "PUT",
        &target_url,
        None,
        Some(&ics_body),
        "text/calendar; charset=utf-8",
        if is_create { None } else { if_match_etag },
        is_create,
    )
    .await?;
    if matches!(
        status,
        StatusCode::FORBIDDEN | StatusCode::METHOD_NOT_ALLOWED
    ) {
        return Err(ICLOUD_VTODO_LIMITATION_NOTE.to_string());
    }
    if status == StatusCode::PRECONDITION_FAILED {
        return Err("远端提醒事项 ETag 冲突，请先同步后再试。".into());
    }
    if !status.is_success() {
        return Err(format!("写入 CalDAV VTODO 失败 ({status})：{body}"));
    }
    Ok(SyncedItem {
        id: format!("{}:task:{uid}", account.id),
        account_id: account.id.clone(),
        provider: SyncProvider::Icloud,
        item_kind: "task".into(),
        list_id: raw_list_id.to_string(),
        remote_id: uid.to_string(),
        title: title.to_string(),
        notes: notes.map(str::to_string),
        start_ts: None,
        end_ts: None,
        all_day: true,
        due_date: due_date.map(str::to_string),
        done,
        etag: resp_etag.or_else(|| if_match_etag.map(str::to_string)),
        raw_url: Some(target_url),
        updated_at: Utc::now().timestamp(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_and_parses_vevent_and_vtodo_ics() {
        let vevent = build_vevent_ics(
            "uid-ev-1",
            "Team Review",
            Some("Bring slides"),
            1_750_000_000,
            1_750_003_600,
            false,
        );
        let cal = ics::parse(&vevent).unwrap();
        assert_eq!(cal.events.len(), 1);
        assert_eq!(cal.events[0].uid, "uid-ev-1");
        assert_eq!(cal.events[0].summary, "Team Review");

        let vtodo = build_vtodo_ics(
            "uid-td-1",
            "Renew Domain",
            Some("Cloudflare"),
            Some("2026-12-31"),
            true,
        );
        let tasks = parse_vtodo_items(
            "acc-1",
            "vtodo::https://caldav.example.com/tasks/",
            "https://caldav.example.com/tasks/uid-td-1.ics",
            Some("\"etag-9\"".into()),
            &vtodo,
        );
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "Renew Domain");
        assert_eq!(tasks[0].due_date.as_deref(), Some("2026-12-31"));
        assert!(tasks[0].done);
        assert_eq!(tasks[0].etag.as_deref(), Some("\"etag-9\""));
    }

    #[test]
    fn detects_apple_icloud_vtodo_protocol_limitation() {
        let (ok, note) = classify_vtodo_support("https://caldav.icloud.com", false);
        assert!(!ok);
        assert!(note.unwrap().contains("iCloud"));

        let (ok2, note2) = classify_vtodo_support("https://nextcloud.local/remote.php/dav", true);
        assert!(ok2);
        assert!(note2.is_none());
    }
}
