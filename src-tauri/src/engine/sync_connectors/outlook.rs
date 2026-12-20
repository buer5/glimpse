//! Microsoft Graph API bidirectional sync connector (Outlook / M365 Calendar + To Do).

use crate::engine::agent_tools::proxied_client;
use crate::engine::sync_connectors::google::urlencoding;
use crate::engine::sync_connectors::oauth::ensure_valid_access_token;
use crate::storage::sync_accounts::{
    RemoteCollection, SyncAccountRecord, SyncProvider, SyncedItem,
};
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use tauri::AppHandle;

const GRAPH_BASE: &str = "https://graph.microsoft.com/v1.0";

#[derive(Deserialize)]
struct GraphListResp<T> {
    #[serde(default = "Vec::new")]
    value: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphCalendar {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    can_edit: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphEvent {
    id: String,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    body_preview: Option<String>,
    #[serde(default)]
    is_all_day: Option<bool>,
    #[serde(default, rename = "@odata.etag")]
    etag: Option<String>,
    #[serde(default)]
    start: Option<GraphDateTime>,
    #[serde(default)]
    end: Option<GraphDateTime>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphDateTime {
    #[serde(default)]
    date_time: Option<String>,
    #[serde(default)]
    time_zone: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphTodoList {
    id: String,
    #[serde(default)]
    display_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphTodoTask {
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    body: Option<GraphTaskBody>,
    #[serde(default)]
    due_date_time: Option<GraphDateTime>,
    #[serde(default, rename = "@odata.etag")]
    etag: Option<String>,
}

#[derive(Deserialize)]
struct GraphTaskBody {
    #[serde(default)]
    content: Option<String>,
}

fn parse_graph_dt(dt: Option<&GraphDateTime>) -> Option<i64> {
    let dt = dt?;
    let raw = dt.date_time.as_deref()?;
    if let Ok(parsed) = DateTime::parse_from_rfc3339(raw) {
        return Some(parsed.timestamp());
    }
    // Graph often emits fractional naive UTC like "2026-12-20T09:00:00.0000000"
    let clean = raw.split('.').next().unwrap_or(raw);
    if let Ok(naive) = NaiveDateTime::parse_from_str(clean, "%Y-%m-%dT%H:%M:%S") {
        let is_utc = dt
            .time_zone
            .as_deref()
            .is_some_and(|tz| tz.eq_ignore_ascii_case("UTC"));
        if is_utc {
            return Some(Utc.from_utc_datetime(&naive).timestamp());
        }
        return chrono::Local
            .from_local_datetime(&naive)
            .single()
            .map(|d| d.timestamp());
    }
    None
}

pub async fn discover_collections(
    app: &AppHandle,
    account: &SyncAccountRecord,
) -> Result<Vec<RemoteCollection>, String> {
    let token = ensure_valid_access_token(app, account).await?;
    let client = proxied_client(Duration::from_secs(25));
    let mut cols = Vec::new();

    let cal_res = client
        .get(format!("{GRAPH_BASE}/me/calendars"))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("读取 Outlook 日历失败：{e}"))?;
    if !cal_res.status().is_success() {
        let code = cal_res.status();
        let body = cal_res.text().await.unwrap_or_default();
        return Err(format!("Microsoft Graph 日历接口返回 {code}：{body}"));
    }
    let cal_resp: GraphListResp<GraphCalendar> = cal_res.json().await.map_err(|e| e.to_string())?;
    for c in cal_resp.value {
        cols.push(RemoteCollection {
            id: c.id.clone(),
            name: c.name.unwrap_or(c.id),
            kind: "calendar".into(),
            read_only: !c.can_edit.unwrap_or(true),
            supports_vtodo: false,
        });
    }

    let todo_res = client
        .get(format!("{GRAPH_BASE}/me/todo/lists"))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("读取 Outlook To Do 列表失败：{e}"))?;
    if todo_res.status().is_success() {
        let todo_resp: GraphListResp<GraphTodoList> =
            todo_res.json().await.map_err(|e| e.to_string())?;
        for tl in todo_resp.value {
            cols.push(RemoteCollection {
                id: tl.id.clone(),
                name: tl.display_name.unwrap_or(tl.id),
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
) -> Result<(Vec<SyncedItem>, Vec<SyncedItem>), String> {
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

    let mut events = Vec::new();
    for cal_id in cal_ids {
        let url = format!("{GRAPH_BASE}/me/calendars/{}/events", urlencoding(&cal_id));
        let res = client
            .get(&url)
            .query(&[
                ("$top", "200"),
                ("$select", "id,subject,bodyPreview,isAllDay,start,end"),
            ])
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| format!("同步 Outlook 日历失败：{e}"))?;
        if !res.status().is_success() {
            let code = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(format!("Outlook 日历同步错误 ({code})：{body}"));
        }
        let body: GraphListResp<GraphEvent> = res.json().await.map_err(|e| e.to_string())?;
        for ev in body.value {
            events.push(SyncedItem {
                id: format!("{}:event:{}", account.id, ev.id),
                account_id: account.id.clone(),
                provider: SyncProvider::Outlook,
                item_kind: "event".into(),
                list_id: cal_id.clone(),
                remote_id: ev.id,
                title: ev.subject.unwrap_or_else(|| "未命名日程".into()),
                notes: ev.body_preview.filter(|s| !s.trim().is_empty()),
                start_ts: parse_graph_dt(ev.start.as_ref()),
                end_ts: parse_graph_dt(ev.end.as_ref()),
                all_day: ev.is_all_day.unwrap_or(false),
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
        let url = format!(
            "{GRAPH_BASE}/me/todo/lists/{}/tasks",
            urlencoding(&list_id)
        );
        let res = client
            .get(&url)
            .query(&[("$top", "200")])
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| format!("同步 Outlook To Do 失败：{e}"))?;
        if !res.status().is_success() {
            let code = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(format!("Outlook To Do 同步错误 ({code})：{body}"));
        }
        let body: GraphListResp<GraphTodoTask> = res.json().await.map_err(|e| e.to_string())?;
        for t in body.value {
            let due_date = t
                .due_date_time
                .as_ref()
                .and_then(|d| d.date_time.as_deref())
                .and_then(|s| s.get(..10))
                .map(str::to_string);
            tasks.push(SyncedItem {
                id: format!("{}:task:{}", account.id, t.id),
                account_id: account.id.clone(),
                provider: SyncProvider::Outlook,
                item_kind: "task".into(),
                list_id: list_id.clone(),
                remote_id: t.id,
                title: t.title.unwrap_or_else(|| "未命名任务".into()),
                notes: t
                    .body
                    .and_then(|b| b.content)
                    .filter(|s| !s.trim().is_empty()),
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

    Ok((events, tasks))
}

fn graph_utc_obj(ts: i64) -> Value {
    let dt = DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|d| d.format("%Y-%m-%dT%H:%M:%S").to_string())
        .unwrap_or_default();
    json!({ "dateTime": dt, "timeZone": "UTC" })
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
    let url = format!("{GRAPH_BASE}/me/calendars/{}/events", urlencoding(calendar_id));
    let payload = json!({
        "subject": title,
        "body": { "contentType": "text", "content": notes.unwrap_or("") },
        "isAllDay": all_day,
        "start": graph_utc_obj(start_ts),
        "end": graph_utc_obj(end_ts),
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
        return Err(format!("创建 Outlook 日程失败 ({status})：{text}"));
    }
    let created: GraphEvent = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(SyncedItem {
        id: format!("{}:event:{}", account.id, created.id),
        account_id: account.id.clone(),
        provider: SyncProvider::Outlook,
        item_kind: "event".into(),
        list_id: calendar_id.to_string(),
        remote_id: created.id,
        title: created.subject.unwrap_or_else(|| title.to_string()),
        notes: created.body_preview,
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
    event_id: &str,
    list_id: &str,
    title: Option<&str>,
    notes: Option<&str>,
    start_ts: Option<i64>,
    end_ts: Option<i64>,
    all_day: Option<bool>,
) -> Result<SyncedItem, String> {
    let token = ensure_valid_access_token(app, account).await?;
    let client = proxied_client(Duration::from_secs(20));
    let url = format!("{GRAPH_BASE}/me/events/{}", urlencoding(event_id));
    let mut patch = serde_json::Map::new();
    if let Some(t) = title {
        patch.insert("subject".into(), json!(t));
    }
    if let Some(n) = notes {
        patch.insert(
            "body".into(),
            json!({ "contentType": "text", "content": n }),
        );
    }
    if let Some(ad) = all_day {
        patch.insert("isAllDay".into(), json!(ad));
    }
    if let Some(s) = start_ts {
        patch.insert("start".into(), graph_utc_obj(s));
    }
    if let Some(e) = end_ts {
        patch.insert("end".into(), graph_utc_obj(e));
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
        return Err(format!("更新 Outlook 日程失败 ({status})：{text}"));
    }
    let updated: GraphEvent = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(SyncedItem {
        id: format!("{}:event:{}", account.id, updated.id),
        account_id: account.id.clone(),
        provider: SyncProvider::Outlook,
        item_kind: "event".into(),
        list_id: list_id.to_string(),
        remote_id: updated.id,
        title: updated.subject.unwrap_or_default(),
        notes: updated.body_preview,
        start_ts: parse_graph_dt(updated.start.as_ref()),
        end_ts: parse_graph_dt(updated.end.as_ref()),
        all_day: updated.is_all_day.unwrap_or(false),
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
    event_id: &str,
) -> Result<(), String> {
    let token = ensure_valid_access_token(app, account).await?;
    let client = proxied_client(Duration::from_secs(20));
    let url = format!("{GRAPH_BASE}/me/events/{}", urlencoding(event_id));
    let res = client
        .delete(&url)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        let code = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(format!("删除 Outlook 日程失败 ({code})：{body}"));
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
    let url = format!("{GRAPH_BASE}/me/todo/lists/{}/tasks", urlencoding(list_id));
    let mut obj = serde_json::Map::new();
    obj.insert("title".into(), json!(title));
    if let Some(n) = notes {
        obj.insert("body".into(), json!({ "contentType": "text", "content": n }));
    }
    if let Some(d) = due_date {
        obj.insert(
            "dueDateTime".into(),
            json!({ "dateTime": format!("{d}T00:00:00"), "timeZone": "UTC" }),
        );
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
        return Err(format!("创建 Outlook 待办失败 ({status})：{text}"));
    }
    let t: GraphTodoTask = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(SyncedItem {
        id: format!("{}:task:{}", account.id, t.id),
        account_id: account.id.clone(),
        provider: SyncProvider::Outlook,
        item_kind: "task".into(),
        list_id: list_id.to_string(),
        remote_id: t.id,
        title: t.title.unwrap_or_else(|| title.to_string()),
        notes: t.body.and_then(|b| b.content),
        start_ts: None,
        end_ts: None,
        all_day: true,
        due_date: t
            .due_date_time
            .and_then(|d| d.date_time)
            .and_then(|s| s.get(..10).map(str::to_string)),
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
        "{GRAPH_BASE}/me/todo/lists/{}/tasks/{}",
        urlencoding(list_id),
        urlencoding(task_id)
    );
    let mut patch = serde_json::Map::new();
    if let Some(t) = title {
        patch.insert("title".into(), json!(t));
    }
    if let Some(n) = notes {
        patch.insert("body".into(), json!({ "contentType": "text", "content": n }));
    }
    if let Some(d) = due_date {
        patch.insert(
            "dueDateTime".into(),
            json!({ "dateTime": format!("{d}T00:00:00"), "timeZone": "UTC" }),
        );
    }
    if let Some(is_done) = done {
        patch.insert(
            "status".into(),
            json!(if is_done { "completed" } else { "notStarted" }),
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
        return Err(format!("更新 Outlook 待办失败 ({status})：{text}"));
    }
    let t: GraphTodoTask = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(SyncedItem {
        id: format!("{}:task:{}", account.id, t.id),
        account_id: account.id.clone(),
        provider: SyncProvider::Outlook,
        item_kind: "task".into(),
        list_id: list_id.to_string(),
        remote_id: t.id,
        title: t.title.unwrap_or_default(),
        notes: t.body.and_then(|b| b.content),
        start_ts: None,
        end_ts: None,
        all_day: true,
        due_date: t
            .due_date_time
            .and_then(|d| d.date_time)
            .and_then(|s| s.get(..10).map(str::to_string)),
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
        "{GRAPH_BASE}/me/todo/lists/{}/tasks/{}",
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
        let code = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(format!("删除 Outlook 待办失败 ({code})：{body}"));
    }
    Ok(())
}
