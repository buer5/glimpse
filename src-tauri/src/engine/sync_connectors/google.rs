//! Google Calendar API v3 & Google Tasks API v1 bidirectional sync connector.

use crate::engine::agent_tools::proxied_client;
use crate::engine::sync_connectors::oauth::ensure_valid_access_token;
use crate::storage::sync_accounts::{
    RemoteCollection, SyncAccountRecord, SyncProvider, SyncedItem,
};
use chrono::{DateTime, NaiveDate, NaiveTime, TimeZone, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use tauri::AppHandle;

const GCAL_BASE: &str = "https://www.googleapis.com/calendar/v3";
const GTASKS_BASE: &str = "https://tasks.googleapis.com/tasks/v1";

#[derive(Deserialize)]
struct GCalListResp {
    #[serde(default)]
    items: Vec<GCalEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GCalEntry {
    id: String,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    access_role: Option<String>,
    #[serde(default)]
    primary: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GEventsResp {
    #[serde(default)]
    items: Vec<GEvent>,
    #[serde(default)]
    next_sync_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GEvent {
    id: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    etag: Option<String>,
    #[serde(default)]
    start: Option<GEventTime>,
    #[serde(default)]
    end: Option<GEventTime>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GEventTime {
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    date_time: Option<String>,
}

#[derive(Deserialize)]
struct GTaskListsResp {
    #[serde(default)]
    items: Vec<GTaskList>,
}

#[derive(Deserialize)]
struct GTaskList {
    id: String,
    #[serde(default)]
    title: Option<String>,
}

#[derive(Deserialize)]
struct GTasksResp {
    #[serde(default)]
    items: Vec<GTask>,
}

#[derive(Deserialize)]
struct GTask {
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    due: Option<String>,
    #[serde(default)]
    etag: Option<String>,
    #[serde(default)]
    deleted: Option<bool>,
}

fn parse_google_time(t: Option<&GEventTime>) -> (Option<i64>, bool) {
    let Some(t) = t else {
        return (None, false);
    };
    if let Some(dt) = t.date_time.as_deref() {
        if let Ok(parsed) = DateTime::parse_from_rfc3339(dt) {
            return (Some(parsed.timestamp()), false);
        }
    }
    if let Some(d) = t.date.as_deref() {
        if let Ok(date) = NaiveDate::parse_from_str(d, "%Y-%m-%d") {
            let local_dt = chrono::Local
                .from_local_datetime(&date.and_time(NaiveTime::MIN))
                .single();
            if let Some(dt) = local_dt {
                return (Some(dt.timestamp()), true);
            }
        }
    }
    (None, false)
}

pub async fn discover_collections(
    app: &AppHandle,
    account: &SyncAccountRecord,
) -> Result<Vec<RemoteCollection>, String> {
    let token = ensure_valid_access_token(app, account).await?;
    let client = proxied_client(Duration::from_secs(25));
    let mut cols = Vec::new();

    let cal_res = client
        .get(format!("{GCAL_BASE}/users/me/calendarList"))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("读取 Google 日历列表失败：{e}"))?;
    if !cal_res.status().is_success() {
        let code = cal_res.status();
        let body = cal_res.text().await.unwrap_or_default();
        return Err(format!("Google Calendar API 返回 {code}：{body}"));
    }
    let cal_list: GCalListResp = cal_res.json().await.map_err(|e| e.to_string())?;
    for c in cal_list.items {
        let ro = matches!(c.access_role.as_deref(), Some("reader" | "freeBusyReader"));
        let title = c.summary.unwrap_or_else(|| c.id.clone());
        cols.push(RemoteCollection {
            id: if c.primary.unwrap_or(false) { "primary".into() } else { c.id },
            name: title,
            kind: "calendar".into(),
            read_only: ro,
            supports_vtodo: false,
        });
    }

    let task_res = client
        .get(format!("{GTASKS_BASE}/users/@me/lists"))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("读取 Google Tasks 列表失败：{e}"))?;
    if task_res.status().is_success() {
        let task_lists: GTaskListsResp = task_res.json().await.map_err(|e| e.to_string())?;
        for tl in task_lists.items {
            cols.push(RemoteCollection {
                id: tl.id.clone(),
                name: tl.title.unwrap_or(tl.id),
                kind: "tasks".into(),
                read_only: false,
                supports_vtodo: true,
            });
        }
    }

    Ok(cols)
}

pub async fn sync_all(
    app: &AppHandle,
    account: &SyncAccountRecord,
    collections: &[RemoteCollection],
) -> Result<(Vec<SyncedItem>, Vec<SyncedItem>, Option<String>), String> {
    let token = ensure_valid_access_token(app, account).await?;
    let client = proxied_client(Duration::from_secs(30));
    let now = Utc::now().timestamp();

    let cal_ids: Vec<String> = if account.selected_calendar_ids.is_empty() {
        collections
            .iter()
            .filter(|c| c.kind == "calendar")
            .take(1)
            .map(|c| c.id.clone())
            .collect()
    } else {
        account.selected_calendar_ids.clone()
    };

    let task_ids: Vec<String> = if account.selected_task_list_ids.is_empty() {
        collections
            .iter()
            .filter(|c| c.kind == "tasks")
            .take(1)
            .map(|c| c.id.clone())
            .collect()
    } else {
        account.selected_task_list_ids.clone()
    };

    let time_min = (Utc::now() - chrono::Duration::days(30)).to_rfc3339();
    let time_max = (Utc::now() + chrono::Duration::days(180)).to_rfc3339();
    let mut events = Vec::new();
    let mut latest_sync_token = None;

    for cal_id in cal_ids {
        let url = format!("{GCAL_BASE}/calendars/{}/events", urlencoding(&cal_id));
        let res = client
            .get(&url)
            .query(&[
                ("singleEvents", "true"),
                ("maxResults", "250"),
                ("timeMin", time_min.as_str()),
                ("timeMax", time_max.as_str()),
            ])
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| format!("同步 Google 日历失败：{e}"))?;
        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(format!("Google Calendar 同步错误 ({status})：{body}"));
        }
        let body: GEventsResp = res.json().await.map_err(|e| e.to_string())?;
        if latest_sync_token.is_none() {
            latest_sync_token = body.next_sync_token;
        }
        for ev in body.items {
            if ev.status.as_deref() == Some("cancelled") {
                continue;
            }
            let (start_ts, all_day) = parse_google_time(ev.start.as_ref());
            let (end_ts, _) = parse_google_time(ev.end.as_ref());
            events.push(SyncedItem {
                id: format!("{}:event:{}", account.id, ev.id),
                account_id: account.id.clone(),
                provider: SyncProvider::Google,
                item_kind: "event".into(),
                list_id: cal_id.clone(),
                remote_id: ev.id,
                title: ev.summary.unwrap_or_else(|| "未命名日程".into()),
                notes: ev.description,
                start_ts,
                end_ts,
                all_day,
                due_date: None,
                done: false,
                etag: ev.etag,
                raw_url: None,
                updated_at: now,
            });
        }
    }

    let mut tasks = Vec::new();
    for list_id in task_ids {
        let url = format!("{GTASKS_BASE}/lists/{}/tasks", urlencoding(&list_id));
        let res = client
            .get(&url)
            .query(&[("showCompleted", "true"), ("maxResults", "200")])
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| format!("同步 Google Tasks 失败：{e}"))?;
        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(format!("Google Tasks 同步错误 ({status})：{body}"));
        }
        let body: GTasksResp = res.json().await.map_err(|e| e.to_string())?;
        for t in body.items {
            if t.deleted.unwrap_or(false) {
                continue;
            }
            let due_date = t.due.as_deref().and_then(|s| s.get(..10)).map(str::to_string);
            tasks.push(SyncedItem {
                id: format!("{}:task:{}", account.id, t.id),
                account_id: account.id.clone(),
                provider: SyncProvider::Google,
                item_kind: "task".into(),
                list_id: list_id.clone(),
                remote_id: t.id,
                title: t.title.unwrap_or_else(|| "未命名任务".into()),
                notes: t.notes,
                start_ts: None,
                end_ts: None,
                all_day: true,
                due_date,
                done: t.status.as_deref() == Some("completed"),
                etag: t.etag,
                raw_url: None,
                updated_at: now,
            });
        }
    }

    Ok((events, tasks, latest_sync_token))
}

fn event_time_payload(ts: i64, all_day: bool) -> Value {
    if all_day {
        let date = chrono::Local
            .timestamp_opt(ts, 0)
            .single()
            .map(|dt| dt.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string());
        json!({ "date": date })
    } else {
        let dt = chrono::DateTime::<Utc>::from_timestamp(ts, 0)
            .map(|d| d.to_rfc3339())
            .unwrap_or_default();
        json!({ "dateTime": dt })
    }
}

pub async fn create_event(
    app: &AppHandle,
    account: &SyncAccountRecord,
    calendar_id: &str,
    title: &str,
    notes: Option<&str>,
    start_ts: i64,
    end_ts: i64,
    all_day: bool,
) -> Result<SyncedItem, String> {
    let token = ensure_valid_access_token(app, account).await?;
    let client = proxied_client(Duration::from_secs(20));
    let url = format!("{GCAL_BASE}/calendars/{}/events", urlencoding(calendar_id));
    let payload = json!({
        "summary": title,
        "description": notes.unwrap_or(""),
        "start": event_time_payload(start_ts, all_day),
        "end": event_time_payload(end_ts, all_day),
    });
    let res = client
        .post(&url)
        .bearer_auth(&token)
        .json(&payload)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = res.status();
    let text = res.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("创建 Google 日历日程失败 ({status})：{text}"));
    }
    let created: GEvent = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(SyncedItem {
        id: format!("{}:event:{}", account.id, created.id),
        account_id: account.id.clone(),
        provider: SyncProvider::Google,
        item_kind: "event".into(),
        list_id: calendar_id.to_string(),
        remote_id: created.id,
        title: created.summary.unwrap_or_else(|| title.to_string()),
        notes: created.description,
        start_ts: Some(start_ts),
        end_ts: Some(end_ts),
        all_day,
        due_date: None,
        done: false,
        etag: created.etag,
        raw_url: None,
        updated_at: Utc::now().timestamp(),
    })
}

pub async fn update_event(
    app: &AppHandle,
    account: &SyncAccountRecord,
    calendar_id: &str,
    event_id: &str,
    title: Option<&str>,
    notes: Option<&str>,
    start_ts: Option<i64>,
    end_ts: Option<i64>,
    all_day: Option<bool>,
) -> Result<SyncedItem, String> {
    let token = ensure_valid_access_token(app, account).await?;
    let client = proxied_client(Duration::from_secs(20));
    let url = format!(
        "{GCAL_BASE}/calendars/{}/events/{}",
        urlencoding(calendar_id),
        urlencoding(event_id)
    );
    let mut patch = serde_json::Map::new();
    if let Some(t) = title {
        patch.insert("summary".into(), json!(t));
    }
    if let Some(n) = notes {
        patch.insert("description".into(), json!(n));
    }
    let day_flag = all_day.unwrap_or(false);
    if let Some(s) = start_ts {
        patch.insert("start".into(), event_time_payload(s, day_flag));
    }
    if let Some(e) = end_ts {
        patch.insert("end".into(), event_time_payload(e, day_flag));
    }
    let res = client
        .patch(&url)
        .bearer_auth(&token)
        .json(&Value::Object(patch))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = res.status();
    let text = res.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("更新 Google 日程失败 ({status})：{text}"));
    }
    let updated: GEvent = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let (s_ts, ad) = parse_google_time(updated.start.as_ref());
    let (e_ts, _) = parse_google_time(updated.end.as_ref());
    Ok(SyncedItem {
        id: format!("{}:event:{}", account.id, updated.id),
        account_id: account.id.clone(),
        provider: SyncProvider::Google,
        item_kind: "event".into(),
        list_id: calendar_id.to_string(),
        remote_id: updated.id,
        title: updated.summary.unwrap_or_default(),
        notes: updated.description,
        start_ts: s_ts,
        end_ts: e_ts,
        all_day: ad,
        due_date: None,
        done: false,
        etag: updated.etag,
        raw_url: None,
        updated_at: Utc::now().timestamp(),
    })
}

pub async fn delete_event(
    app: &AppHandle,
    account: &SyncAccountRecord,
    calendar_id: &str,
    event_id: &str,
) -> Result<(), String> {
    let token = ensure_valid_access_token(app, account).await?;
    let client = proxied_client(Duration::from_secs(20));
    let url = format!(
        "{GCAL_BASE}/calendars/{}/events/{}",
        urlencoding(calendar_id),
        urlencoding(event_id)
    );
    let res = client
        .delete(&url)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() && res.status().as_u16() != 410 {
        let code = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(format!("删除 Google 日程失败 ({code})：{body}"));
    }
    Ok(())
}

pub async fn create_task(
    app: &AppHandle,
    account: &SyncAccountRecord,
    list_id: &str,
    title: &str,
    notes: Option<&str>,
    due_date: Option<&str>,
) -> Result<SyncedItem, String> {
    let token = ensure_valid_access_token(app, account).await?;
    let client = proxied_client(Duration::from_secs(20));
    let url = format!("{GTASKS_BASE}/lists/{}/tasks", urlencoding(list_id));
    let mut obj = serde_json::Map::new();
    obj.insert("title".into(), json!(title));
    if let Some(n) = notes {
        obj.insert("notes".into(), json!(n));
    }
    if let Some(d) = due_date {
        obj.insert("due".into(), json!(format!("{d}T00:00:00.000Z")));
    }
    let res = client
        .post(&url)
        .bearer_auth(&token)
        .json(&Value::Object(obj))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = res.status();
    let text = res.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("创建 Google Task 失败 ({status})：{text}"));
    }
    let t: GTask = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(SyncedItem {
        id: format!("{}:task:{}", account.id, t.id),
        account_id: account.id.clone(),
        provider: SyncProvider::Google,
        item_kind: "task".into(),
        list_id: list_id.to_string(),
        remote_id: t.id,
        title: t.title.unwrap_or_else(|| title.to_string()),
        notes: t.notes,
        start_ts: None,
        end_ts: None,
        all_day: true,
        due_date: t.due.as_deref().and_then(|s| s.get(..10)).map(str::to_string),
        done: t.status.as_deref() == Some("completed"),
        etag: t.etag,
        raw_url: None,
        updated_at: Utc::now().timestamp(),
    })
}

pub async fn update_task(
    app: &AppHandle,
    account: &SyncAccountRecord,
    list_id: &str,
    task_id: &str,
    title: Option<&str>,
    notes: Option<&str>,
    due_date: Option<&str>,
    done: Option<bool>,
) -> Result<SyncedItem, String> {
    let token = ensure_valid_access_token(app, account).await?;
    let client = proxied_client(Duration::from_secs(20));
    let url = format!(
        "{GTASKS_BASE}/lists/{}/tasks/{}",
        urlencoding(list_id),
        urlencoding(task_id)
    );
    let mut patch = serde_json::Map::new();
    if let Some(t) = title {
        patch.insert("title".into(), json!(t));
    }
    if let Some(n) = notes {
        patch.insert("notes".into(), json!(n));
    }
    if let Some(d) = due_date {
        patch.insert("due".into(), json!(format!("{d}T00:00:00.000Z")));
    }
    if let Some(is_done) = done {
        patch.insert(
            "status".into(),
            json!(if is_done { "completed" } else { "needsAction" }),
        );
    }
    let res = client
        .patch(&url)
        .bearer_auth(&token)
        .json(&Value::Object(patch))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = res.status();
    let text = res.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("更新 Google Task 失败 ({status})：{text}"));
    }
    let t: GTask = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(SyncedItem {
        id: format!("{}:task:{}", account.id, t.id),
        account_id: account.id.clone(),
        provider: SyncProvider::Google,
        item_kind: "task".into(),
        list_id: list_id.to_string(),
        remote_id: t.id,
        title: t.title.unwrap_or_default(),
        notes: t.notes,
        start_ts: None,
        end_ts: None,
        all_day: true,
        due_date: t.due.as_deref().and_then(|s| s.get(..10)).map(str::to_string),
        done: t.status.as_deref() == Some("completed"),
        etag: t.etag,
        raw_url: None,
        updated_at: Utc::now().timestamp(),
    })
}

pub async fn delete_task(
    app: &AppHandle,
    account: &SyncAccountRecord,
    list_id: &str,
    task_id: &str,
) -> Result<(), String> {
    let token = ensure_valid_access_token(app, account).await?;
    let client = proxied_client(Duration::from_secs(20));
    let url = format!(
        "{GTASKS_BASE}/lists/{}/tasks/{}",
        urlencoding(list_id),
        urlencoding(task_id)
    );
    let res = client
        .delete(&url)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(format!("删除 Google Task 失败 ({status})：{body}"));
    }
    Ok(())
}

pub(crate) fn urlencoding(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}
