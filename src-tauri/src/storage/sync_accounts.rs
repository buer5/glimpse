//! Encrypted storage and sync mapping tables for bidirectional external connectors
//! (Google Calendar + Tasks, Microsoft Outlook / M365 Calendar + To Do, and iCloud CalDAV).

use crate::win::crypto::{decrypt_secret, encrypt_secret};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncProvider {
    Google,
    Outlook,
    Icloud,
}

impl SyncProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Outlook => "outlook",
            Self::Icloud => "icloud",
        }
    }

    pub fn from_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "google" => Some(Self::Google),
            "outlook" | "microsoft" | "m365" => Some(Self::Outlook),
            "icloud" | "apple" | "caldav" => Some(Self::Icloud),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Outlook => "Outlook / Microsoft 365",
            Self::Icloud => "iCloud / CalDAV",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteCollection {
    pub id: String,
    pub name: String,
    /// `"calendar"` or `"tasks"`
    pub kind: String,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub supports_vtodo: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncCredentials {
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at: Option<i64>,
    #[serde(default)]
    pub caldav_url: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub app_password: Option<String>,
    #[serde(default)]
    pub principal_url: Option<String>,
    #[serde(default)]
    pub calendar_home_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncAccountRecord {
    pub id: String,
    pub provider: SyncProvider,
    pub label: String,
    pub credentials: SyncCredentials,
    pub collections: Vec<RemoteCollection>,
    pub selected_calendar_ids: Vec<String>,
    pub selected_task_list_ids: Vec<String>,
    pub calendar_sync_token: Option<String>,
    pub task_sync_token: Option<String>,
    pub vtodo_supported: bool,
    pub vtodo_note: Option<String>,
    pub last_synced_at: Option<i64>,
    pub sync_status: String,
    pub last_error: Option<String>,
    pub created_at: i64,
}

/// Public frontend representation (zero plaintext secrets).
#[derive(Debug, Clone, Serialize)]
pub struct SyncAccountView {
    pub id: String,
    pub provider: SyncProvider,
    pub label: String,
    pub collections: Vec<RemoteCollection>,
    pub selected_calendar_ids: Vec<String>,
    pub selected_task_list_ids: Vec<String>,
    pub vtodo_supported: bool,
    pub vtodo_note: Option<String>,
    pub last_synced_at: Option<i64>,
    pub sync_status: String,
    pub last_error: Option<String>,
    pub created_at: i64,
}

impl From<&SyncAccountRecord> for SyncAccountView {
    fn from(r: &SyncAccountRecord) -> Self {
        Self {
            id: r.id.clone(),
            provider: r.provider,
            label: r.label.clone(),
            collections: r.collections.clone(),
            selected_calendar_ids: r.selected_calendar_ids.clone(),
            selected_task_list_ids: r.selected_task_list_ids.clone(),
            vtodo_supported: r.vtodo_supported,
            vtodo_note: r.vtodo_note.clone(),
            last_synced_at: r.last_synced_at,
            sync_status: r.sync_status.clone(),
            last_error: r.last_error.clone(),
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncMapping {
    pub id: String,
    pub account_id: String,
    pub provider: String,
    pub item_kind: String,
    pub list_id: String,
    pub local_id: String,
    pub remote_id: String,
    pub etag: Option<String>,
    pub sync_token: Option<String>,
    pub last_synced_at: i64,
    pub sync_status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedItem {
    pub id: String,
    pub account_id: String,
    pub provider: SyncProvider,
    /// `"event"` or `"task"`
    pub item_kind: String,
    pub list_id: String,
    pub remote_id: String,
    pub title: String,
    pub notes: Option<String>,
    pub start_ts: Option<i64>,
    pub end_ts: Option<i64>,
    pub all_day: bool,
    pub due_date: Option<String>,
    pub done: bool,
    pub etag: Option<String>,
    pub raw_url: Option<String>,
    pub updated_at: i64,
}

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS sync_accounts (
            id TEXT PRIMARY KEY,
            provider TEXT NOT NULL,
            label TEXT NOT NULL,
            credentials_encrypted TEXT NOT NULL,
            collections_json TEXT NOT NULL DEFAULT '[]',
            selected_calendar_ids TEXT NOT NULL DEFAULT '[]',
            selected_task_list_ids TEXT NOT NULL DEFAULT '[]',
            calendar_sync_token TEXT,
            task_sync_token TEXT,
            vtodo_supported INTEGER NOT NULL DEFAULT 1,
            vtodo_note TEXT,
            last_synced_at INTEGER,
            sync_status TEXT NOT NULL DEFAULT 'idle',
            last_error TEXT,
            created_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS sync_mappings (
            id TEXT PRIMARY KEY,
            account_id TEXT NOT NULL,
            provider TEXT NOT NULL,
            item_kind TEXT NOT NULL,
            list_id TEXT NOT NULL DEFAULT '',
            local_id TEXT NOT NULL,
            remote_id TEXT NOT NULL,
            etag TEXT,
            sync_token TEXT,
            last_synced_at INTEGER NOT NULL,
            sync_status TEXT NOT NULL DEFAULT 'synced',
            UNIQUE(account_id, item_kind, remote_id)
        );
        CREATE INDEX IF NOT EXISTS idx_sync_mappings_account ON sync_mappings(account_id, item_kind);

        CREATE TABLE IF NOT EXISTS sync_cached_items (
            id TEXT PRIMARY KEY,
            account_id TEXT NOT NULL,
            provider TEXT NOT NULL,
            item_kind TEXT NOT NULL,
            list_id TEXT NOT NULL,
            remote_id TEXT NOT NULL,
            title TEXT NOT NULL,
            notes TEXT,
            start_ts INTEGER,
            end_ts INTEGER,
            all_day INTEGER NOT NULL DEFAULT 0,
            due_date TEXT,
            done INTEGER NOT NULL DEFAULT 0,
            etag TEXT,
            raw_url TEXT,
            updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_sync_cached_items_kind ON sync_cached_items(item_kind, start_ts);",
    )
    .map_err(|e| format!("Failed to create sync account schema: {e}"))
}

pub fn encrypt_credentials(creds: &SyncCredentials) -> Result<String, String> {
    let raw = serde_json::to_string(creds).map_err(|e| e.to_string())?;
    encrypt_secret(&raw)
}

pub fn decrypt_credentials(blob: &str) -> Result<SyncCredentials, String> {
    let raw = decrypt_secret(blob)?;
    serde_json::from_str(&raw).map_err(|e| format!("Failed to decode credentials: {e}"))
}

pub fn upsert_account(
    conn: &Connection,
    existing_id: Option<&str>,
    provider: SyncProvider,
    label: &str,
    creds: &SyncCredentials,
) -> Result<SyncAccountRecord, String> {
    let enc = encrypt_credentials(creds)?;
    let now = Utc::now().timestamp();
    let id = existing_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let clean_label = if label.trim().is_empty() {
        provider.display_name().to_string()
    } else {
        label.trim().to_string()
    };

    conn.execute(
        "INSERT INTO sync_accounts(id, provider, label, credentials_encrypted, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET
             provider = excluded.provider,
             label = excluded.label,
             credentials_encrypted = excluded.credentials_encrypted",
        params![id, provider.as_str(), clean_label, enc, now],
    )
    .map_err(|e| format!("Failed to save sync account: {e}"))?;

    get_account(conn, &id)?
        .ok_or_else(|| "Sync account missing immediately after save".to_string())
}

pub fn get_account(conn: &Connection, account_id: &str) -> Result<Option<SyncAccountRecord>, String> {
    conn.query_row(
        "SELECT id, provider, label, credentials_encrypted, collections_json,
                selected_calendar_ids, selected_task_list_ids, calendar_sync_token,
                task_sync_token, vtodo_supported, vtodo_note, last_synced_at,
                sync_status, last_error, created_at
         FROM sync_accounts WHERE id = ?1",
        [account_id],
        read_account_row,
    )
    .optional()
    .map_err(|e| format!("Failed to read sync account: {e}"))
}

pub fn list_accounts(conn: &Connection) -> Result<Vec<SyncAccountRecord>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, provider, label, credentials_encrypted, collections_json,
                    selected_calendar_ids, selected_task_list_ids, calendar_sync_token,
                    task_sync_token, vtodo_supported, vtodo_note, last_synced_at,
                    sync_status, last_error, created_at
             FROM sync_accounts ORDER BY created_at ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], read_account_row).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn list_account_views(conn: &Connection) -> Result<Vec<SyncAccountView>, String> {
    Ok(list_accounts(conn)?.iter().map(SyncAccountView::from).collect())
}

fn read_account_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SyncAccountRecord> {
    let prov_str: String = r.get(1)?;
    let enc: String = r.get(3)?;
    let creds = decrypt_credentials(&enc).unwrap_or_default();
    let collections_json: String = r.get(4)?;
    let cal_ids_json: String = r.get(5)?;
    let task_ids_json: String = r.get(6)?;
    Ok(SyncAccountRecord {
        id: r.get(0)?,
        provider: SyncProvider::from_str(&prov_str).unwrap_or(SyncProvider::Google),
        label: r.get(2)?,
        credentials: creds,
        collections: serde_json::from_str(&collections_json).unwrap_or_default(),
        selected_calendar_ids: serde_json::from_str(&cal_ids_json).unwrap_or_default(),
        selected_task_list_ids: serde_json::from_str(&task_ids_json).unwrap_or_default(),
        calendar_sync_token: r.get(7)?,
        task_sync_token: r.get(8)?,
        vtodo_supported: r.get::<_, i64>(9)? != 0,
        vtodo_note: r.get(10)?,
        last_synced_at: r.get(11)?,
        sync_status: r.get(12)?,
        last_error: r.get(13)?,
        created_at: r.get(14)?,
    })
}

pub fn update_credentials(
    conn: &Connection,
    account_id: &str,
    creds: &SyncCredentials,
) -> Result<(), String> {
    let enc = encrypt_credentials(creds)?;
    conn.execute(
        "UPDATE sync_accounts SET credentials_encrypted = ?2 WHERE id = ?1",
        params![account_id, enc],
    )
    .map_err(|e| format!("Failed to update sync credentials: {e}"))?;
    Ok(())
}

pub fn update_collections(
    conn: &Connection,
    account_id: &str,
    collections: &[RemoteCollection],
) -> Result<(), String> {
    let json = serde_json::to_string(collections).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE sync_accounts SET collections_json = ?2 WHERE id = ?1",
        params![account_id, json],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn update_selections(
    conn: &Connection,
    account_id: &str,
    selected_calendar_ids: &[String],
    selected_task_list_ids: &[String],
) -> Result<(), String> {
    let cals = serde_json::to_string(selected_calendar_ids).map_err(|e| e.to_string())?;
    let tasks = serde_json::to_string(selected_task_list_ids).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE sync_accounts SET selected_calendar_ids = ?2, selected_task_list_ids = ?3 WHERE id = ?1",
        params![account_id, cals, tasks],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn update_sync_state(
    conn: &Connection,
    account_id: &str,
    status: &str,
    last_error: Option<&str>,
    cal_sync_token: Option<&str>,
    task_sync_token: Option<&str>,
    vtodo_supported: Option<bool>,
    vtodo_note: Option<&str>,
) -> Result<(), String> {
    let now = Utc::now().timestamp();
    let synced_at = (status == "ok").then_some(now);
    conn.execute(
        "UPDATE sync_accounts SET
            sync_status = ?2,
            last_error = ?3,
            calendar_sync_token = COALESCE(?4, calendar_sync_token),
            task_sync_token = COALESCE(?5, task_sync_token),
            vtodo_supported = COALESCE(?6, vtodo_supported),
            vtodo_note = COALESCE(?7, vtodo_note),
            last_synced_at = COALESCE(?8, last_synced_at)
         WHERE id = ?1",
        params![
            account_id,
            status,
            last_error,
            cal_sync_token,
            task_sync_token,
            vtodo_supported.map(|b| if b { 1i64 } else { 0i64 }),
            vtodo_note,
            synced_at,
        ],
    )
    .map_err(|e| format!("Failed to update sync status: {e}"))?;
    Ok(())
}

pub fn delete_account(conn: &Connection, account_id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM sync_cached_items WHERE account_id = ?1", [account_id])
        .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM sync_mappings WHERE account_id = ?1", [account_id])
        .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM sync_accounts WHERE id = ?1", [account_id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn upsert_mapping(conn: &Connection, m: &SyncMapping) -> Result<(), String> {
    conn.execute(
        "INSERT INTO sync_mappings(id, account_id, provider, item_kind, list_id, local_id, remote_id, etag, sync_token, last_synced_at, sync_status)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(account_id, item_kind, remote_id) DO UPDATE SET
             list_id = excluded.list_id,
             local_id = excluded.local_id,
             etag = excluded.etag,
             sync_token = excluded.sync_token,
             last_synced_at = excluded.last_synced_at,
             sync_status = excluded.sync_status",
        params![
            m.id,
            m.account_id,
            m.provider,
            m.item_kind,
            m.list_id,
            m.local_id,
            m.remote_id,
            m.etag,
            m.sync_token,
            m.last_synced_at,
            m.sync_status,
        ],
    )
    .map_err(|e| format!("Failed to upsert sync mapping: {e}"))?;
    Ok(())
}

pub fn get_mapping(
    conn: &Connection,
    account_id: &str,
    item_kind: &str,
    remote_id: &str,
) -> Result<Option<SyncMapping>, String> {
    conn.query_row(
        "SELECT id, account_id, provider, item_kind, list_id, local_id, remote_id, etag, sync_token, last_synced_at, sync_status
         FROM sync_mappings WHERE account_id = ?1 AND item_kind = ?2 AND remote_id = ?3",
        params![account_id, item_kind, remote_id],
        |r| {
            Ok(SyncMapping {
                id: r.get(0)?,
                account_id: r.get(1)?,
                provider: r.get(2)?,
                item_kind: r.get(3)?,
                list_id: r.get(4)?,
                local_id: r.get(5)?,
                remote_id: r.get(6)?,
                etag: r.get(7)?,
                sync_token: r.get(8)?,
                last_synced_at: r.get(9)?,
                sync_status: r.get(10)?,
            })
        },
    )
    .optional()
    .map_err(|e| e.to_string())
}

pub fn delete_mapping(
    conn: &Connection,
    account_id: &str,
    item_kind: &str,
    remote_id: &str,
) -> Result<(), String> {
    conn.execute(
        "DELETE FROM sync_mappings WHERE account_id = ?1 AND item_kind = ?2 AND remote_id = ?3",
        params![account_id, item_kind, remote_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn replace_cached_items_for_account(
    conn: &Connection,
    account_id: &str,
    item_kind: &str,
    items: &[SyncedItem],
) -> Result<(), String> {
    conn.execute(
        "DELETE FROM sync_cached_items WHERE account_id = ?1 AND item_kind = ?2",
        params![account_id, item_kind],
    )
    .map_err(|e| e.to_string())?;
    for item in items {
        upsert_cached_item(conn, item)?;
    }
    Ok(())
}

pub fn upsert_cached_item(conn: &Connection, item: &SyncedItem) -> Result<(), String> {
    conn.execute(
        "INSERT INTO sync_cached_items(
             id, account_id, provider, item_kind, list_id, remote_id, title, notes,
             start_ts, end_ts, all_day, due_date, done, etag, raw_url, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
         ON CONFLICT(id) DO UPDATE SET
             list_id = excluded.list_id,
             title = excluded.title,
             notes = excluded.notes,
             start_ts = excluded.start_ts,
             end_ts = excluded.end_ts,
             all_day = excluded.all_day,
             due_date = excluded.due_date,
             done = excluded.done,
             etag = excluded.etag,
             raw_url = excluded.raw_url,
             updated_at = excluded.updated_at",
        params![
            item.id,
            item.account_id,
            item.provider.as_str(),
            item.item_kind,
            item.list_id,
            item.remote_id,
            item.title,
            item.notes,
            item.start_ts,
            item.end_ts,
            if item.all_day { 1i64 } else { 0i64 },
            item.due_date,
            if item.done { 1i64 } else { 0i64 },
            item.etag,
            item.raw_url,
            item.updated_at,
        ],
    )
    .map_err(|e| format!("Failed to upsert cached sync item: {e}"))?;
    Ok(())
}

pub fn delete_cached_item(
    conn: &Connection,
    account_id: &str,
    item_kind: &str,
    remote_id: &str,
) -> Result<(), String> {
    conn.execute(
        "DELETE FROM sync_cached_items WHERE account_id = ?1 AND item_kind = ?2 AND remote_id = ?3",
        params![account_id, item_kind, remote_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn list_cached_items(
    conn: &Connection,
    item_kind: Option<&str>,
    provider: Option<SyncProvider>,
) -> Result<Vec<SyncedItem>, String> {
    let mut sql = String::from(
        "SELECT id, account_id, provider, item_kind, list_id, remote_id, title, notes,
                start_ts, end_ts, all_day, due_date, done, etag, raw_url, updated_at
         FROM sync_cached_items WHERE 1=1",
    );
    let mut args: Vec<String> = Vec::new();
    if let Some(k) = item_kind {
        sql.push_str(&format!(" AND item_kind = ?{}", args.len() + 1));
        args.push(k.to_string());
    }
    if let Some(p) = provider {
        sql.push_str(&format!(" AND provider = ?{}", args.len() + 1));
        args.push(p.as_str().to_string());
    }
    sql.push_str(" ORDER BY COALESCE(start_ts, updated_at) ASC");

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let params_refs: Vec<&dyn rusqlite::ToSql> = args.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
    let rows = stmt
        .query_map(params_refs.as_slice(), |r| {
            let prov_s: String = r.get(2)?;
            Ok(SyncedItem {
                id: r.get(0)?,
                account_id: r.get(1)?,
                provider: SyncProvider::from_str(&prov_s).unwrap_or(SyncProvider::Google),
                item_kind: r.get(3)?,
                list_id: r.get(4)?,
                remote_id: r.get(5)?,
                title: r.get(6)?,
                notes: r.get(7)?,
                start_ts: r.get(8)?,
                end_ts: r.get(9)?,
                all_day: r.get::<_, i64>(10)? != 0,
                due_date: r.get(11)?,
                done: r.get::<_, i64>(12)? != 0,
                etag: r.get(13)?,
                raw_url: r.get(14)?,
                updated_at: r.get(15)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn find_cached_item(
    conn: &Connection,
    provider: Option<SyncProvider>,
    item_kind: &str,
    id_or_query: &str,
) -> Result<Option<SyncedItem>, String> {
    let items = list_cached_items(conn, Some(item_kind), provider)?;
    let needle = id_or_query.trim();
    if let Some(exact) = items
        .iter()
        .find(|i| i.remote_id == needle || i.id == needle)
        .cloned()
    {
        return Ok(Some(exact));
    }
    let low = needle.to_ascii_lowercase();
    Ok(items
        .into_iter()
        .find(|i| i.title.to_ascii_lowercase().contains(&low)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_account_and_mapping_roundtrip() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();

        let creds = SyncCredentials {
            client_id: Some("client-123".into()),
            access_token: Some("ya29.supersecret".into()),
            refresh_token: Some("1//refresh-secret".into()),
            expires_at: Some(1_900_000_000),
            ..Default::default()
        };
        let acc = upsert_account(&conn, None, SyncProvider::Google, "me@gmail.com", &creds).unwrap();
        assert_eq!(acc.provider, SyncProvider::Google);
        assert_eq!(acc.credentials.refresh_token.as_deref(), Some("1//refresh-secret"));

        // Ensure view omits secrets cleanly and raw ciphertext is encrypted in SQLite
        let raw_blob: String = conn
            .query_row("SELECT credentials_encrypted FROM sync_accounts WHERE id = ?1", [&acc.id], |r| r.get(0))
            .unwrap();
        assert!(!raw_blob.contains("1//refresh-secret"));
        let views = list_account_views(&conn).unwrap();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].label, "me@gmail.com");

        let map = SyncMapping {
            id: Uuid::new_v4().to_string(),
            account_id: acc.id.clone(),
            provider: "google".into(),
            item_kind: "event".into(),
            list_id: "primary".into(),
            local_id: format!("ext:{}:ev1", acc.id),
            remote_id: "ev1".into(),
            etag: Some("\"etag-v1\"".into()),
            sync_token: Some("tok-1".into()),
            last_synced_at: 1_750_000_000,
            sync_status: "synced".into(),
        };
        upsert_mapping(&conn, &map).unwrap();
        let fetched = get_mapping(&conn, &acc.id, "event", "ev1").unwrap().unwrap();
        assert_eq!(fetched.etag.as_deref(), Some("\"etag-v1\""));
        assert_eq!(fetched.sync_token.as_deref(), Some("tok-1"));

        let cached = SyncedItem {
            id: format!("{}:event:ev1", acc.id),
            account_id: acc.id.clone(),
            provider: SyncProvider::Google,
            item_kind: "event".into(),
            list_id: "primary".into(),
            remote_id: "ev1".into(),
            title: "Design Sync".into(),
            notes: Some("Agenda notes".into()),
            start_ts: Some(1_750_000_000),
            end_ts: Some(1_750_003_600),
            all_day: false,
            due_date: None,
            done: false,
            etag: Some("\"etag-v1\"".into()),
            raw_url: None,
            updated_at: 1_750_000_000,
        };
        upsert_cached_item(&conn, &cached).unwrap();
        assert!(find_cached_item(&conn, Some(SyncProvider::Google), "event", "Design")
            .unwrap()
            .is_some());

        delete_account(&conn, &acc.id).unwrap();
        assert!(list_accounts(&conn).unwrap().is_empty());
        assert!(list_cached_items(&conn, None, None).unwrap().is_empty());
    }
}
