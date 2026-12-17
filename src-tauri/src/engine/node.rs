//! Always-on 24/7 Linux Node client (LAN / Tailscale only):
//! - Checks node status and enforces private LAN / Tailscale URLs (no public internet endpoints).
//! - Dispatches Bot / Agent tasks to the node and syncs finished results back into local sessions
//!   and Artifacts.
//! - Syncs enabled scheduled routines & webpage watches to the node so they keep running while
//!   this Windows machine sleeps or is powered off.
//! - Automatically pushes local database backups (gzip-packed) to the node.

use crate::state::AppState;
use crate::storage::config::{save_config_to_disk, NodeConfig};
use crate::storage::history::{append_message, create_session_with_message, ORIGIN_AUTO};
use crate::win::crypto::{decrypt_secret, encrypt_secret, mask_secret};
use chrono::Local;
use flate2::write::GzEncoder;
use flate2::Compression;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;
use tauri::{AppHandle, Manager};

const SYNC_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteNodeStatus {
    pub version: String,
    pub hostname: String,
    pub platform: String,
    pub uptime_secs: u64,
    pub running_tasks: usize,
    pub pending_sync_tasks: usize,
    pub total_tasks: usize,
    pub active_routines: usize,
    pub active_watches: usize,
    pub backup_count: usize,
    pub backup_total_bytes: u64,
    pub last_backup_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteNodeTask {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub prompt: String,
    pub bot_handle: Option<String>,
    pub status: String,
    pub output: Option<String>,
    pub error: Option<String>,
    pub synced: bool,
    pub created_at: i64,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteNodeBackup {
    pub name: String,
    pub bytes: u64,
    pub uploaded_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeView {
    pub enabled: bool,
    pub url: String,
    pub has_token: bool,
    pub token_masked: Option<String>,
    pub auto_sync_backup: bool,
    pub auto_sync_routines: bool,
    pub last_backup_synced: Option<String>,
    pub last_sync_at: Option<i64>,
    pub online: bool,
    pub error: Option<String>,
    pub status: Option<RemoteNodeStatus>,
    pub tasks: Vec<RemoteNodeTask>,
    pub backups: Vec<RemoteNodeBackup>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveNodeConfigInput {
    pub enabled: bool,
    pub url: String,
    /// When `Some(non_empty)`, encrypts and replaces stored token; empty keeps existing.
    pub token: Option<String>,
    #[serde(default)]
    pub clear_token: bool,
    pub auto_sync_backup: bool,
    pub auto_sync_routines: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeSyncReport {
    pub results_imported: usize,
    pub routines_synced: Option<usize>,
    pub backup_synced: Option<String>,
}

fn is_private_v4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    if ip.is_unspecified() || ip.is_broadcast() || ip.is_multicast() {
        return false;
    }
    ip.is_loopback()
        || a == 10
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
}

fn is_private_v6(ip: Ipv6Addr) -> bool {
    if ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_private_v4(v4);
    }
    let seg0 = ip.segments()[0];
    ip.is_loopback() || (seg0 & 0xfe00) == 0xfc00 || (seg0 & 0xffc0) == 0xfe80
}

fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => is_private_v6(v6),
    }
}

/// Validates that a node URL targets only loopback, private LAN (RFC1918 / `.local` / `.lan` /
/// single-label LAN host), or Tailscale (`100.64.0.0/10`, `fd7a:...`, `*.ts.net`).
/// Public internet hosts and `0.0.0.0` are rejected by design.
pub fn validate_private_node_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("请填写常开节点的局域网或 Tailscale 地址".into());
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|_| format!("节点地址格式不对：{trimmed}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("节点地址只支持 http:// 或 https://".into());
    }
    let host_raw = parsed.host_str().ok_or("节点地址缺少主机名或 IP")?;
    let host = host_raw.trim_matches(['[', ']']).to_ascii_lowercase();
    if host.is_empty() {
        return Err("节点地址缺少主机名或 IP".into());
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if !is_private_ip(ip) {
            return Err(format!(
                "安全限制：常开节点只允许局域网私有 IP 或 Tailscale 地址（100.64.x.x / 192.168.x.x / 10.x.x.x / 127.0.0.1），禁止连接公网或 0.0.0.0（{host}）"
            ));
        }
        return Ok(trimmed.to_string());
    }
    let allowed_host = host == "localhost"
        || host.ends_with(".ts.net")
        || host.ends_with(".local")
        || host.ends_with(".lan")
        || host.ends_with(".home")
        || host.ends_with(".internal")
        || !host.contains('.');
    if !allowed_host {
        return Err(format!(
            "安全限制：常开节点只走局域网或 Tailscale（*.ts.net / *.local / *.lan / 私网 IP），禁止公网域名（{host}）"
        ));
    }
    Ok(trimmed.to_string())
}

fn node_client() -> Client {
    Client::builder()
        .no_proxy() // LAN & Tailscale traffic must bypass system HTTP proxies.
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap_or_default()
}

fn read_node_cfg(app: &AppHandle) -> NodeConfig {
    app.state::<AppState>().runtime.lock().unwrap().config.node.clone()
}

fn resolve_endpoint(app: &AppHandle) -> Result<(String, String), String> {
    let cfg = read_node_cfg(app);
    let url = validate_private_node_url(&cfg.url)?;
    let token = cfg
        .token_encrypted
        .as_deref()
        .filter(|s| !s.is_empty())
        .and_then(|enc| decrypt_secret(enc).ok())
        .filter(|t| !t.trim().is_empty())
        .ok_or_else(|| "请先填入常开节点的 Token".to_string())?;
    Ok((url, token))
}

fn build_llm_payload(app: &AppHandle) -> Option<serde_json::Value> {
    let st = app.state::<AppState>();
    let (cfg, model, api_key) = crate::commands::resolve_model_and_key(&st).ok()?;
    Some(json!({
        "provider": format!("{:?}", cfg.provider),
        "base_url": cfg.base_url,
        "model": model,
        "api_key": api_key,
    }))
}

pub fn save_config(app: &AppHandle, input: SaveNodeConfigInput) -> Result<NodeConfig, String> {
    let clean_url = if input.url.trim().is_empty() {
        if input.enabled {
            return Err("启用常开节点前请先填写局域网或 Tailscale 地址".into());
        }
        String::new()
    } else {
        validate_private_node_url(&input.url)?
    };

    let st = app.state::<AppState>();
    let mut rt = st.runtime.lock().unwrap();
    rt.config.node.enabled = input.enabled;
    rt.config.node.url = clean_url;
    rt.config.node.auto_sync_backup = input.auto_sync_backup;
    rt.config.node.auto_sync_routines = input.auto_sync_routines;
    if input.clear_token {
        rt.config.node.token_encrypted = None;
    } else if let Some(raw) = input.token.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        rt.config.node.token_encrypted = Some(encrypt_secret(raw)?);
    }
    save_config_to_disk(&rt.config)?;
    Ok(rt.config.node.clone())
}

/// Fetches the current node configuration along with live status, tasks, and backups if reachable.
pub async fn view(app: &AppHandle) -> NodeView {
    let cfg = read_node_cfg(app);
    let plain_token = cfg
        .token_encrypted
        .as_deref()
        .filter(|s| !s.is_empty())
        .and_then(|enc| decrypt_secret(enc).ok());
    let token_masked = plain_token.as_deref().map(mask_secret);
    let mut out = NodeView {
        enabled: cfg.enabled,
        url: cfg.url.clone(),
        has_token: plain_token.is_some(),
        token_masked,
        auto_sync_backup: cfg.auto_sync_backup,
        auto_sync_routines: cfg.auto_sync_routines,
        last_backup_synced: cfg.last_backup_synced.clone(),
        last_sync_at: cfg.last_sync_at,
        online: false,
        error: None,
        status: None,
        tasks: Vec::new(),
        backups: Vec::new(),
    };

    if cfg.url.trim().is_empty() {
        return out;
    }
    let url = match validate_private_node_url(&cfg.url) {
        Ok(u) => u,
        Err(e) => {
            out.error = Some(e);
            return out;
        }
    };
    let Some(token) = plain_token.filter(|t| !t.trim().is_empty()) else {
        out.error = Some("尚未填写节点 Token".into());
        return out;
    };

    let client = node_client();
    let st_resp = client.get(format!("{url}/api/status")).bearer_auth(&token).send().await;
    match st_resp {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(status) = resp.json::<RemoteNodeStatus>().await {
                out.online = true;
                out.status = Some(status);
            }
        }
        Ok(resp) => {
            out.error = Some(format!("节点返回状态码 {}（请检查 Token 是否一致）", resp.status().as_u16()));
            return out;
        }
        Err(e) => {
            out.error = Some(format!("连不上常开节点：{e}"));
            return out;
        }
    }

    if let Ok(resp) = client.get(format!("{url}/api/tasks")).bearer_auth(&token).send().await {
        if let Ok(val) = resp.json::<serde_json::Value>().await {
            if let Ok(tasks) = serde_json::from_value::<Vec<RemoteNodeTask>>(val["tasks"].clone()) {
                out.tasks = tasks;
            }
        }
    }
    if let Ok(resp) = client.get(format!("{url}/api/backups")).bearer_auth(&token).send().await {
        if let Ok(val) = resp.json::<serde_json::Value>().await {
            if let Ok(backups) = serde_json::from_value::<Vec<RemoteNodeBackup>>(val["backups"].clone()) {
                out.backups = backups;
            }
        }
    }
    out
}

/// Dispatches a task (optionally assigned to a specific Bot) to the always-on node.
pub async fn dispatch_task(app: &AppHandle, prompt: String, bot_id: Option<String>) -> Result<String, String> {
    let prompt = prompt.trim().to_string();
    if prompt.is_empty() {
        return Err("任务内容不能为空".into());
    }
    let (url, token) = resolve_endpoint(app)?;
    let (bot_handle, bot_rules) = match bot_id.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(bid) => {
            let st = app.state::<AppState>();
            let conn = st.db.lock().unwrap();
            match crate::storage::bots::get(&conn, bid) {
                Ok(b) => (Some(b.handle), Some(b.rules)),
                Err(_) => (None, None),
            }
        }
        None => (None, None),
    };
    let llm = build_llm_payload(app);
    let title: String = match &bot_handle {
        Some(h) => format!("@{h} · {}", prompt.chars().take(18).collect::<String>()),
        None => prompt.chars().take(24).collect(),
    };

    let client = node_client();
    let resp = client
        .post(format!("{url}/api/tasks"))
        .bearer_auth(&token)
        .json(&json!({
            "title": title,
            "prompt": prompt,
            "bot_handle": bot_handle,
            "bot_rules": bot_rules,
            "llm": llm,
        }))
        .send()
        .await
        .map_err(|e| format!("派发给节点失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("节点拒绝了任务（HTTP {}）", resp.status().as_u16()));
    }
    let val: serde_json::Value = resp.json().await.map_err(|e| format!("解析节点回复失败：{e}"))?;
    Ok(val["id"].as_str().unwrap_or("").to_string())
}

/// Syncs finished remote tasks & 24/7 routine/webpage-watch outputs back into local sessions and Artifacts.
pub async fn sync_results(app: &AppHandle) -> Result<usize, String> {
    let (url, token) = resolve_endpoint(app)?;
    let client = node_client();
    let resp = client
        .get(format!("{url}/api/tasks"))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("拉取节点任务失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("拉取节点任务失败（HTTP {}）", resp.status().as_u16()));
    }
    let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let tasks: Vec<RemoteNodeTask> = serde_json::from_value(val["tasks"].clone()).unwrap_or_default();

    let mut imported = 0usize;
    for task in tasks.into_iter().filter(|t| !t.synced && matches!(t.status.as_str(), "done" | "failed")) {
        let now = Local::now().timestamp();
        let reply = if task.status == "done" {
            task.output.clone().unwrap_or_else(|| "（节点已完成，无文本输出）".into())
        } else {
            format!("常开节点执行失败：{}", task.error.as_deref().unwrap_or("未知错误"))
        };
        let session_title = format!("节点 · {}", task.title);
        let sid = {
            let st = app.state::<AppState>();
            let conn = st.db.lock().unwrap();
            let sid = create_session_with_message(
                &conn,
                &session_title,
                if task.kind == "routine" { "例行" } else { "节点" },
                "Glimpse Node",
                ORIGIN_AUTO,
                "user",
                &task.prompt,
                task.created_at.max(1),
            )?;
            append_message(&conn, &sid, "assistant", &reply)?;
            if task.status == "done" && reply.chars().count() >= 600 {
                let _ = crate::storage::artifacts::add(&conn, &session_title, &reply, None, Some(&sid), now);
            }
            sid
        };
        let _ = client
            .post(format!("{url}/api/tasks/{}/ack", task.id))
            .bearer_auth(&token)
            .send()
            .await;
        let _ = crate::events::session_updated(app, sid);
        imported += 1;
    }

    if imported > 0 {
        let _ = crate::events::life_updated(app);
    }
    {
        let st = app.state::<AppState>();
        let mut rt = st.runtime.lock().unwrap();
        rt.config.node.last_sync_at = Some(Local::now().timestamp());
        let _ = save_config_to_disk(&rt.config);
    }
    Ok(imported)
}

/// Syncs enabled scheduled routines & webpage watches (plus their Bot role and model credentials)
/// to the 24/7 node so they continue running when this PC sleeps or shuts down.
pub async fn sync_routines(app: &AppHandle) -> Result<usize, String> {
    let (url, token) = resolve_endpoint(app)?;
    let routines_payload: Vec<serde_json::Value> = {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        let bots = crate::storage::bots::list(&conn).unwrap_or_default();
        crate::engine::routines::list(&conn)?
            .into_iter()
            // Folder-watch routines require local Windows directories; scheduled & web-watch routines run 24/7 on Linux.
            .filter(|r| r.next_at.is_some() && r.repeat.as_deref() != Some("watch"))
            .map(|r| {
                let bot = r.bot_id.as_deref().and_then(|id| bots.iter().find(|b| b.id == id));
                json!({
                    "id": r.id,
                    "name": r.name,
                    "prompt": r.prompt,
                    "start": r.start,
                    "repeat": r.repeat,
                    "watch_url": r.watch_url,
                    "bot_handle": bot.map(|b| b.handle.as_str()),
                    "bot_rules": bot.map(|b| b.rules.as_str()),
                    "next_at": r.next_at,
                })
            })
            .collect()
    };
    let llm = build_llm_payload(app);
    let client = node_client();
    let resp = client
        .post(format!("{url}/api/routines/sync"))
        .bearer_auth(&token)
        .json(&json!({ "routines": routines_payload, "llm": llm }))
        .send()
        .await
        .map_err(|e| format!("同步例行任务到节点失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("节点拒绝了例行任务同步（HTTP {}）", resp.status().as_u16()));
    }
    let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    Ok(val["synced"].as_u64().unwrap_or(routines_payload.len() as u64) as usize)
}

/// Packs a local backup directory (`glimpse.db` + optional `config.json`) into a gzip archive.
pub fn pack_backup_gz(folder: &Path) -> Result<Vec<u8>, String> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    let mut entries: Vec<(&str, Vec<u8>)> = Vec::new();
    for file in ["glimpse.db", "config.json"] {
        let p = folder.join(file);
        if p.is_file() {
            let data = std::fs::read(&p).map_err(|e| format!("读取备份文件 {file} 失败：{e}"))?;
            entries.push((file, data));
        }
    }
    if entries.is_empty() {
        return Err("备份文件夹里没有可同步的文件".into());
    }
    enc.write_all(b"GLBK").map_err(|e| e.to_string())?;
    enc.write_all(&(entries.len() as u32).to_le_bytes()).map_err(|e| e.to_string())?;
    for (name, data) in entries {
        let nb = name.as_bytes();
        enc.write_all(&(nb.len() as u32).to_le_bytes()).map_err(|e| e.to_string())?;
        enc.write_all(nb).map_err(|e| e.to_string())?;
        enc.write_all(&(data.len() as u64).to_le_bytes()).map_err(|e| e.to_string())?;
        enc.write_all(&data).map_err(|e| e.to_string())?;
    }
    enc.finish().map_err(|e| format!("压缩备份失败：{e}"))
}

/// Uploads the newest local backup (creating one first if none exists) to the always-on node.
pub async fn sync_latest_backup(app: &AppHandle, force_new_if_empty: bool) -> Result<String, String> {
    let (url, token) = resolve_endpoint(app)?;
    let backup_name = match crate::storage::backup::list()?.into_iter().next() {
        Some(b) => b.name,
        None if force_new_if_empty => {
            let st = app.state::<AppState>();
            let conn = st.db.lock().unwrap();
            crate::storage::backup::create(&conn, crate::storage::backup::reason::MANUAL)?
        }
        None => return Err("本机还没有备份".into()),
    };
    let folder = crate::storage::backup::root().join(&backup_name);
    let payload = tokio::task::spawn_blocking(move || pack_backup_gz(&folder))
        .await
        .map_err(|e| format!("打包备份线程异常：{e}"))??;
    let remote_name = format!("{backup_name}.glimpse-bak.gz");
    let client = Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap_or_default();
    let resp = client
        .post(format!("{url}/api/backups/{remote_name}"))
        .bearer_auth(&token)
        .body(payload)
        .send()
        .await
        .map_err(|e| format!("上传备份到节点失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("节点拒收备份（HTTP {}）", resp.status().as_u16()));
    }
    {
        let st = app.state::<AppState>();
        let mut rt = st.runtime.lock().unwrap();
        rt.config.node.last_backup_synced = Some(backup_name.clone());
        rt.config.node.last_sync_at = Some(Local::now().timestamp());
        let _ = save_config_to_disk(&rt.config);
    }
    Ok(remote_name)
}

/// Triggers an asynchronous backup sync right after a new local backup is created.
pub fn spawn_backup_sync_if_enabled(app: AppHandle) {
    let cfg = read_node_cfg(&app);
    if !cfg.enabled || !cfg.auto_sync_backup || cfg.url.trim().is_empty() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        if let Err(e) = sync_latest_backup(&app, false).await {
            crate::storage::logs::append("app", &format!("node auto backup sync: {e}"));
        }
    });
}

/// Runs a full bidirectional sync: pull finished results, push routines/watches (if enabled), and
/// push the newest unsynced local backup (if enabled).
pub async fn sync_all(app: &AppHandle) -> Result<NodeSyncReport, String> {
    let cfg = read_node_cfg(app);
    let results_imported = sync_results(app).await?;
    let routines_synced = if cfg.auto_sync_routines {
        Some(sync_routines(app).await?)
    } else {
        None
    };
    let backup_synced = if cfg.auto_sync_backup {
        let newest = crate::storage::backup::list().ok().and_then(|l| l.into_iter().next()).map(|b| b.name);
        if newest.is_some() && newest != cfg.last_backup_synced {
            Some(sync_latest_backup(app, false).await?)
        } else {
            None
        }
    } else {
        None
    };
    Ok(NodeSyncReport { results_imported, routines_synced, backup_synced })
}

/// Periodic background sync loop while Glimpse is running: keeps results, routines/watches, and
/// local backups synchronized with the always-on node over LAN/Tailscale.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Initial quick sync shortly after startup to pull anything finished while PC was off.
        tokio::time::sleep(std::time::Duration::from_secs(12)).await;
        loop {
            let cfg = read_node_cfg(&app);
            if cfg.enabled && !cfg.url.trim().is_empty() {
                if let Err(e) = sync_all(&app).await {
                    crate::storage::logs::append("app", &format!("node sync: {e}"));
                }
            }
            tokio::time::sleep(SYNC_INTERVAL).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_url_allows_only_lan_tailscale_and_loopback() {
        assert_eq!(validate_private_node_url("http://127.0.0.1:7427/").unwrap(), "http://127.0.0.1:7427");
        assert!(validate_private_node_url("http://192.168.1.50:7427").is_ok());
        assert!(validate_private_node_url("http://10.0.0.12:7427").is_ok());
        assert!(validate_private_node_url("http://172.16.4.2:7427").is_ok());
        assert!(validate_private_node_url("http://100.64.20.8:7427").is_ok());
        assert!(validate_private_node_url("https://my-linux.tail1234.ts.net:7427").is_ok());
        assert!(validate_private_node_url("http://nas.local:7427").is_ok());
        assert!(validate_private_node_url("http://homelab:7427").is_ok());

        // Public IPs, 0.0.0.0, and public internet domains must be rejected.
        assert!(validate_private_node_url("http://0.0.0.0:7427").is_err());
        assert!(validate_private_node_url("http://8.8.8.8:7427").is_err());
        assert!(validate_private_node_url("https://example.com:7427").is_err());
        assert!(validate_private_node_url("https://node.myvps.io").is_err());
        assert!(validate_private_node_url("ftp://192.168.1.50:7427").is_err());
    }

    #[test]
    fn backup_pack_gz_roundtrips_magic_header() {
        use flate2::read::GzDecoder;
        use std::io::Read;
        let dir = std::env::temp_dir().join(format!("glimpse-node-bak-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("glimpse.db"), b"sqlite-bytes").unwrap();
        std::fs::write(dir.join("config.json"), b"{\"ok\":true}").unwrap();
        let gz = pack_backup_gz(&dir).unwrap();
        let mut dec = GzDecoder::new(&gz[..]);
        let mut raw = Vec::new();
        dec.read_to_end(&mut raw).unwrap();
        assert_eq!(&raw[..4], b"GLBK");
        assert_eq!(u32::from_le_bytes(raw[4..8].try_into().unwrap()), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
