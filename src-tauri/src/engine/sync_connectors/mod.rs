//! Unified orchestration layer for external two-way Calendar & Todo sync connectors
//! (Google Calendar/Tasks, Microsoft Outlook/To Do, and Apple iCloud / CalDAV).

pub mod google;
pub mod icloud;
pub mod oauth;
pub mod outlook;

use crate::state::AppState;
use crate::storage::sync_accounts::{
    delete_cached_item, delete_mapping, find_cached_item, get_account, list_account_views,
    list_accounts, replace_cached_items_for_account, update_collections, update_sync_state,
    upsert_account, upsert_cached_item, upsert_mapping, SyncAccountRecord, SyncAccountView,
    SyncCredentials, SyncMapping, SyncProvider, SyncedItem,
};
use chrono::Utc;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use uuid::Uuid;

fn classify_error_status(err: &str) -> &'static str {
    let low = err.to_ascii_lowercase();
    if low.contains("dns")
        || low.contains("connect")
        || low.contains("timeout")
        || low.contains("network")
        || low.contains("hyper")
        || low.contains("网络")
    {
        "offline"
    } else {
        "error"
    }
}

pub async fn connect_icloud(
    app: &AppHandle,
    apple_id: String,
    app_password: String,
    caldav_url: Option<String>,
    label: Option<String>,
) -> Result<SyncAccountView, String> {
    let user = apple_id.trim().to_string();
    let pass = app_password.trim().to_string();
    if user.is_empty() || pass.is_empty() {
        return Err("请填写 Apple ID（或用户名）和 App 专用密码".into());
    }
    let clean_url = caldav_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(icloud::DEFAULT_ICLOUD_CALDAV_URL)
        .to_string();
    let chosen_label = label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&user)
        .to_string();

    let creds = SyncCredentials {
        caldav_url: Some(clean_url),
        username: Some(user),
        app_password: Some(pass),
        ..Default::default()
    };

    let acc = {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        upsert_account(&conn, None, SyncProvider::Icloud, &chosen_label, &creds)?
    };
    sync_account(app, &acc.id).await
}

pub async fn sync_account(app: &AppHandle, account_id: &str) -> Result<SyncAccountView, String> {
    let account = {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        let acc = get_account(&conn, account_id)?
            .ok_or_else(|| format!("找不到同步账户 {account_id}"))?;
        let _ = update_sync_state(&conn, account_id, "syncing", None, None, None, None, None);
        acc
    };

    let outcome: Result<(Vec<SyncedItem>, Vec<SyncedItem>, Option<String>, bool, Option<String>), String> =
        match account.provider {
            SyncProvider::Google => {
                let cols = google::discover_collections(app, &account).await?;
                {
                    let st = app.state::<AppState>();
                    let conn = st.db.lock().unwrap();
                    update_collections(&conn, &account.id, &cols)?;
                }
                let latest = {
                    let st = app.state::<AppState>();
                    let conn = st.db.lock().unwrap();
                    get_account(&conn, &account.id)?.unwrap_or(account.clone())
                };
                let (events, tasks, token) = google::sync_all(app, &latest, &cols).await?;
                Ok((events, tasks, token, true, None))
            }
            SyncProvider::Outlook => {
                let cols = outlook::discover_collections(app, &account).await?;
                {
                    let st = app.state::<AppState>();
                    let conn = st.db.lock().unwrap();
                    update_collections(&conn, &account.id, &cols)?;
                }
                let latest = {
                    let st = app.state::<AppState>();
                    let conn = st.db.lock().unwrap();
                    get_account(&conn, &account.id)?.unwrap_or(account.clone())
                };
                let (events, tasks) = outlook::sync_all(app, &latest, &cols).await?;
                Ok((events, tasks, None, true, None))
            }
            SyncProvider::Icloud => {
                let (cols, vtodo_ok, vtodo_note) = icloud::discover_collections(&account).await?;
                {
                    let st = app.state::<AppState>();
                    let conn = st.db.lock().unwrap();
                    update_collections(&conn, &account.id, &cols)?;
                }
                let latest = {
                    let st = app.state::<AppState>();
                    let conn = st.db.lock().unwrap();
                    get_account(&conn, &account.id)?.unwrap_or(account.clone())
                };
                let (events, tasks, rt_vtodo_ok, rt_note) =
                    icloud::sync_all(&latest, &cols).await?;
                Ok((
                    events,
                    tasks,
                    None,
                    vtodo_ok && rt_vtodo_ok,
                    rt_note.or(vtodo_note),
                ))
            }
        };

    match outcome {
        Ok((events, tasks, cal_sync_token, vtodo_ok, vtodo_note)) => {
            let now = Utc::now().timestamp();
            let st = app.state::<AppState>();
            let conn = st.db.lock().unwrap();
            replace_cached_items_for_account(&conn, &account.id, "event", &events)?;
            replace_cached_items_for_account(&conn, &account.id, "task", &tasks)?;
            for item in events.iter().chain(tasks.iter()) {
                upsert_mapping(
                    &conn,
                    &SyncMapping {
                        id: format!("{}:{}:{}", account.id, item.item_kind, item.remote_id),
                        account_id: account.id.clone(),
                        provider: item.provider.as_str().to_string(),
                        item_kind: item.item_kind.clone(),
                        list_id: item.list_id.clone(),
                        local_id: item.id.clone(),
                        remote_id: item.remote_id.clone(),
                        etag: item.etag.clone(),
                        sync_token: cal_sync_token.clone(),
                        last_synced_at: now,
                        sync_status: "synced".into(),
                    },
                )?;
            }
            update_sync_state(
                &conn,
                &account.id,
                "ok",
                None,
                cal_sync_token.as_deref(),
                None,
                Some(vtodo_ok),
                vtodo_note.as_deref(),
            )?;
            let updated = get_account(&conn, &account.id)?
                .map(|r| SyncAccountView::from(&r))
                .ok_or_else(|| "Account missing after sync".to_string())?;
            let _ = crate::events::calendar_updated(app);
            let _ = crate::events::life_updated(app);
            Ok(updated)
        }
        Err(err) => {
            let st_code = classify_error_status(&err);
            let st = app.state::<AppState>();
            let conn = st.db.lock().unwrap();
            let _ = update_sync_state(
                &conn,
                &account.id,
                st_code,
                Some(&err),
                None,
                None,
                None,
                None,
            );
            Err(err)
        }
    }
}

pub async fn sync_all_accounts(app: &AppHandle) -> Vec<SyncAccountView> {
    let ids: Vec<String> = {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        list_accounts(&conn)
            .unwrap_or_default()
            .into_iter()
            .map(|a| a.id)
            .collect()
    };
    for id in ids {
        let _ = sync_account(app, &id).await;
    }
    let st = app.state::<AppState>();
    let conn = st.db.lock().unwrap();
    list_account_views(&conn).unwrap_or_default()
}

pub fn spawn_background_sync(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Delay first tick so startup remains fast and non-blocking.
        tokio::time::sleep(Duration::from_secs(45)).await;
        let _ = sync_all_accounts(&app).await;
        let mut ticker = tokio::time::interval(Duration::from_secs(15 * 60));
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let _ = sync_all_accounts(&app).await;
        }
    });
}

fn pick_account(
    app: &AppHandle,
    provider: SyncProvider,
) -> Result<SyncAccountRecord, String> {
    let st = app.state::<AppState>();
    let conn = st.db.lock().unwrap();
    list_accounts(&conn)?
        .into_iter()
        .find(|a| a.provider == provider)
        .ok_or_else(|| format!("还没有在「设置 → 日历与同步」绑定 {} 账号", provider.display_name()))
}

fn default_list_id(acc: &SyncAccountRecord, kind: &str, requested: Option<&str>) -> Result<String, String> {
    if let Some(id) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(id.to_string());
    }
    let selected = if kind == "calendar" {
        acc.selected_calendar_ids.first()
    } else {
        acc.selected_task_list_ids.first()
    };
    if let Some(id) = selected {
        return Ok(id.clone());
    }
    acc.collections
        .iter()
        .find(|c| c.kind == kind && !c.read_only)
        .or_else(|| acc.collections.iter().find(|c| c.kind == kind))
        .map(|c| c.id.clone())
        .ok_or_else(|| format!("{} 账号还没有可用集合，请先同步", acc.provider.display_name()))
}

fn persist_item_and_mapping(app: &AppHandle, item: &SyncedItem) -> Result<(), String> {
    let st = app.state::<AppState>();
    let conn = st.db.lock().unwrap();
    upsert_cached_item(&conn, item)?;
    upsert_mapping(
        &conn,
        &SyncMapping {
            id: format!("{}:{}:{}", item.account_id, item.item_kind, item.remote_id),
            account_id: item.account_id.clone(),
            provider: item.provider.as_str().to_string(),
            item_kind: item.item_kind.clone(),
            list_id: item.list_id.clone(),
            local_id: item.id.clone(),
            remote_id: item.remote_id.clone(),
            etag: item.etag.clone(),
            sync_token: None,
            last_synced_at: Utc::now().timestamp(),
            sync_status: "synced".into(),
        },
    )?;
    let _ = crate::events::calendar_updated(app);
    let _ = crate::events::life_updated(app);
    Ok(())
}

pub async fn remote_create_event(
    app: &AppHandle,
    provider: SyncProvider,
    list_id: Option<&str>,
    title: &str,
    notes: Option<&str>,
    start_ts: i64,
    end_ts: i64,
    all_day: bool,
) -> Result<SyncedItem, String> {
    let acc = pick_account(app, provider)?;
    let cal_id = default_list_id(&acc, "calendar", list_id)?;
    let item = match provider {
        SyncProvider::Google => {
            google::create_event(app, &acc, &cal_id, title, notes, start_ts, end_ts, all_day)
                .await?
        }
        SyncProvider::Outlook => {
            outlook::create_event(app, &acc, &cal_id, title, notes, start_ts, end_ts, all_day)
                .await?
        }
        SyncProvider::Icloud => {
            let uid = Uuid::new_v4().to_string();
            icloud::put_event(
                &acc,
                &cal_id,
                &uid,
                None,
                None,
                title,
                notes,
                start_ts,
                end_ts,
                all_day,
            )
            .await?
        }
    };
    persist_item_and_mapping(app, &item)?;
    Ok(item)
}

pub async fn remote_update_event(
    app: &AppHandle,
    provider: SyncProvider,
    id_or_query: &str,
    title: Option<&str>,
    notes: Option<&str>,
    start_ts: Option<i64>,
    end_ts: Option<i64>,
    all_day: Option<bool>,
) -> Result<SyncedItem, String> {
    let acc = pick_account(app, provider)?;
    let existing = {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        find_cached_item(&conn, Some(provider), "event", id_or_query)?
    }
    .ok_or_else(|| format!("在 {} 同步缓存中找不到匹配「{id_or_query}」的日程", provider.display_name()))?;

    let item = match provider {
        SyncProvider::Google => {
            google::update_event(
                app,
                &acc,
                &existing.list_id,
                &existing.remote_id,
                title,
                notes,
                start_ts,
                end_ts,
                all_day,
            )
            .await?
        }
        SyncProvider::Outlook => {
            outlook::update_event(
                app,
                &acc,
                &existing.remote_id,
                &existing.list_id,
                title,
                notes,
                start_ts,
                end_ts,
                all_day,
            )
            .await?
        }
        SyncProvider::Icloud => {
            let new_title = title.unwrap_or(&existing.title);
            let new_notes = notes.or(existing.notes.as_deref());
            let new_start = start_ts.or(existing.start_ts).unwrap_or_else(|| Utc::now().timestamp());
            let new_end = end_ts.or(existing.end_ts).unwrap_or(new_start + 3600);
            let new_all_day = all_day.unwrap_or(existing.all_day);
            icloud::put_event(
                &acc,
                &existing.list_id,
                &existing.remote_id,
                existing.raw_url.as_deref(),
                existing.etag.as_deref(),
                new_title,
                new_notes,
                new_start,
                new_end,
                new_all_day,
            )
            .await?
        }
    };
    persist_item_and_mapping(app, &item)?;
    Ok(item)
}

pub async fn remote_delete_event(
    app: &AppHandle,
    provider: SyncProvider,
    id_or_query: &str,
) -> Result<SyncedItem, String> {
    let acc = pick_account(app, provider)?;
    let existing = {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        find_cached_item(&conn, Some(provider), "event", id_or_query)?
    }
    .ok_or_else(|| format!("在 {} 中找不到匹配的日程「{id_or_query}」", provider.display_name()))?;

    match provider {
        SyncProvider::Google => {
            google::delete_event(app, &acc, &existing.list_id, &existing.remote_id).await?
        }
        SyncProvider::Outlook => outlook::delete_event(app, &acc, &existing.remote_id).await?,
        SyncProvider::Icloud => {
            let obj_url = existing
                .raw_url
                .as_deref()
                .ok_or("缺少 CalDAV 日程对象 URL")?;
            icloud::delete_object(&acc, obj_url, existing.etag.as_deref()).await?
        }
    }
    {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        delete_cached_item(&conn, &acc.id, "event", &existing.remote_id)?;
        delete_mapping(&conn, &acc.id, "event", &existing.remote_id)?;
    }
    let _ = crate::events::calendar_updated(app);
    Ok(existing)
}

pub async fn remote_create_task(
    app: &AppHandle,
    provider: SyncProvider,
    list_id: Option<&str>,
    title: &str,
    notes: Option<&str>,
    due_date: Option<&str>,
) -> Result<SyncedItem, String> {
    let acc = pick_account(app, provider)?;
    let target_list = default_list_id(&acc, "tasks", list_id)?;
    let item = match provider {
        SyncProvider::Google => {
            google::create_task(app, &acc, &target_list, title, notes, due_date).await?
        }
        SyncProvider::Outlook => {
            outlook::create_task(app, &acc, &target_list, title, notes, due_date).await?
        }
        SyncProvider::Icloud => {
            let uid = Uuid::new_v4().to_string();
            icloud::put_vtodo(
                &acc,
                &target_list,
                &uid,
                None,
                None,
                title,
                notes,
                due_date,
                false,
            )
            .await?
        }
    };
    persist_item_and_mapping(app, &item)?;
    Ok(item)
}

pub async fn remote_update_task(
    app: &AppHandle,
    provider: SyncProvider,
    id_or_query: &str,
    title: Option<&str>,
    notes: Option<&str>,
    due_date: Option<&str>,
    done: Option<bool>,
) -> Result<SyncedItem, String> {
    let acc = pick_account(app, provider)?;
    let existing = {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        find_cached_item(&conn, Some(provider), "task", id_or_query)?
    }
    .ok_or_else(|| format!("在 {} 中找不到匹配「{id_or_query}」的待办", provider.display_name()))?;

    let item = match provider {
        SyncProvider::Google => {
            google::update_task(
                app,
                &acc,
                &existing.list_id,
                &existing.remote_id,
                title,
                notes,
                due_date,
                done,
            )
            .await?
        }
        SyncProvider::Outlook => {
            outlook::update_task(
                app,
                &acc,
                &existing.list_id,
                &existing.remote_id,
                title,
                notes,
                due_date,
                done,
            )
            .await?
        }
        SyncProvider::Icloud => {
            icloud::put_vtodo(
                &acc,
                &existing.list_id,
                &existing.remote_id,
                existing.raw_url.as_deref(),
                existing.etag.as_deref(),
                title.unwrap_or(&existing.title),
                notes.or(existing.notes.as_deref()),
                due_date.or(existing.due_date.as_deref()),
                done.unwrap_or(existing.done),
            )
            .await?
        }
    };
    persist_item_and_mapping(app, &item)?;
    Ok(item)
}

pub async fn remote_delete_task(
    app: &AppHandle,
    provider: SyncProvider,
    id_or_query: &str,
) -> Result<SyncedItem, String> {
    let acc = pick_account(app, provider)?;
    let existing = {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        find_cached_item(&conn, Some(provider), "task", id_or_query)?
    }
    .ok_or_else(|| format!("在 {} 中找不到匹配的待办「{id_or_query}」", provider.display_name()))?;

    match provider {
        SyncProvider::Google => {
            google::delete_task(app, &acc, &existing.list_id, &existing.remote_id).await?
        }
        SyncProvider::Outlook => {
            outlook::delete_task(app, &acc, &existing.list_id, &existing.remote_id).await?
        }
        SyncProvider::Icloud => {
            let obj_url = existing
                .raw_url
                .as_deref()
                .ok_or("缺少 CalDAV VTODO 对象 URL")?;
            icloud::delete_object(&acc, obj_url, existing.etag.as_deref()).await?
        }
    }
    {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        delete_cached_item(&conn, &acc.id, "task", &existing.remote_id)?;
        delete_mapping(&conn, &acc.id, "task", &existing.remote_id)?;
    }
    let _ = crate::events::life_updated(app);
    Ok(existing)
}
