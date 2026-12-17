//! Glimpse Node — Lightweight 24/7 Always-On Linux Node (LAN / Tailscale only).
//!
//! Runs Bots, scheduled routines, and webpage watches while the user's Windows PC sleeps or is
//! powered off, and stores synced local database backups. Enforces private-network-only binding
//! and peer checks (RFC1918 LAN, Tailscale CGNAT 100.64.0.0/10, IPv6 ULA/link-local, loopback)
//! with Bearer token authentication.

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, TimeZone, Weekday};
use reqwest::Client;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

const NODE_VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_BODY_BYTES: usize = 64 * 1024 * 1024; // 64 MiB cap for synced DB backups
const MAX_BACKUPS: usize = 10;

/// Strict private network check: only loopback, RFC1918 LAN, Tailscale CGNAT (100.64.0.0/10),
/// IPv6 ULA (`fc00::/7`, including Tailscale `fd7a:...`) and link-local (`fe80::/10`) are allowed.
/// Unspecified (`0.0.0.0`, `::`) and public internet IPs are explicitly rejected.
pub fn is_private_or_tailscale_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => is_private_v6(v6),
    }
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
        // Tailscale CGNAT range: 100.64.0.0/10
        || (a == 100 && (64..=127).contains(&b))
        // Link-local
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
    ip.is_loopback()
        // Unique Local Addresses (fc00::/7, covers Tailscale fd7a:115c:a1e0::/48)
        || (seg0 & 0xfe00) == 0xfc00
        // Link-local (fe80::/10)
        || (seg0 & 0xffc0) == 0xfe80
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NodeDiskConfig {
    token: String,
    #[serde(default)]
    hostname: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LlmCredentials {
    provider: String, // "OpenAiCompatible" | "Gemini" | "Claude"
    base_url: String,
    model: String,
    api_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NodeTask {
    id: String,
    /// `"dispatch"` (user/bot task) or `"routine"` (24/7 routine / webpage watch result)
    kind: String,
    title: String,
    prompt: String,
    bot_handle: Option<String>,
    bot_rules: Option<String>,
    /// `"queued"` | `"running"` | `"done"` | `"failed"`
    status: String,
    output: Option<String>,
    error: Option<String>,
    synced: bool,
    created_at: i64,
    finished_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SyncedRoutine {
    id: String,
    name: String,
    prompt: String,
    start: String,
    repeat: Option<String>,
    watch_url: Option<String>,
    bot_handle: Option<String>,
    bot_rules: Option<String>,
    next_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NodeBackupEntry {
    name: String,
    bytes: u64,
    uploaded_at: i64,
}

#[derive(Debug, Clone, Serialize)]
struct NodeStatusPayload {
    version: String,
    hostname: String,
    platform: String,
    uptime_secs: u64,
    running_tasks: usize,
    pending_sync_tasks: usize,
    total_tasks: usize,
    active_routines: usize,
    active_watches: usize,
    backup_count: usize,
    backup_total_bytes: u64,
    last_backup_at: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct DispatchRequest {
    title: Option<String>,
    prompt: String,
    bot_handle: Option<String>,
    bot_rules: Option<String>,
    llm: Option<LlmCredentials>,
}

#[derive(Debug, Deserialize)]
struct RoutineSyncRequest {
    routines: Vec<SyncedRoutine>,
    llm: Option<LlmCredentials>,
}

struct NodeApp {
    data_dir: PathBuf,
    token: String,
    hostname: String,
    started_at: Instant,
    db: Mutex<Connection>,
    http: Client,
}

fn data_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("GLIMPSE_NODE_HOME") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom.trim());
        }
    }
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".glimpse-node")
}

fn load_or_init_config(dir: &Path) -> Result<NodeDiskConfig, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("create node dir failed: {e}"))?;
    let path = dir.join("node.json");
    let env_token = std::env::var("GLIMPSE_NODE_TOKEN").ok().filter(|s| !s.trim().is_empty());
    let host = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "glimpse-node".to_string());

    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(mut cfg) = serde_json::from_str::<NodeDiskConfig>(&raw) {
            if let Some(t) = env_token {
                cfg.token = t;
            }
            if cfg.hostname.trim().is_empty() {
                cfg.hostname = host;
            }
            return Ok(cfg);
        }
    }

    let token = env_token.unwrap_or_else(|| format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()));
    let cfg = NodeDiskConfig { token, hostname: host };
    let json = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| format!("write node.json failed: {e}"))?;
    Ok(cfg)
}

fn init_db(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open(path).map_err(|e| format!("open sqlite failed: {e}"))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS node_tasks (
             id TEXT PRIMARY KEY,
             kind TEXT NOT NULL,
             title TEXT NOT NULL,
             prompt TEXT NOT NULL,
             bot_handle TEXT,
             bot_rules TEXT,
             status TEXT NOT NULL,
             output TEXT,
             error TEXT,
             synced INTEGER NOT NULL DEFAULT 0,
             created_at INTEGER NOT NULL,
             finished_at INTEGER
         );
         CREATE TABLE IF NOT EXISTS node_routines (
             id TEXT PRIMARY KEY,
             name TEXT NOT NULL,
             prompt TEXT NOT NULL,
             start TEXT NOT NULL,
             repeat TEXT,
             watch_url TEXT,
             watch_hash TEXT,
             bot_handle TEXT,
             bot_rules TEXT,
             next_at INTEGER,
             last_run_at INTEGER
         );
         CREATE TABLE IF NOT EXISTS node_kv (
             key TEXT PRIMARY KEY,
             value TEXT NOT NULL
         );",
    )
    .map_err(|e| format!("init schema failed: {e}"))?;
    Ok(conn)
}

fn save_llm(conn: &Connection, llm: &LlmCredentials) -> Result<(), String> {
    let raw = serde_json::to_string(llm).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO node_kv(key, value) VALUES ('llm', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [raw],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

fn load_llm(conn: &Connection) -> Option<LlmCredentials> {
    let raw: String = conn
        .query_row("SELECT value FROM node_kv WHERE key = 'llm'", [], |r| r.get(0))
        .optional()
        .ok()??;
    serde_json::from_str(&raw).ok()
}

fn list_tasks(conn: &Connection) -> Result<Vec<NodeTask>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, kind, title, prompt, bot_handle, bot_rules, status, output, error, synced, created_at, finished_at
             FROM node_tasks ORDER BY created_at DESC LIMIT 100",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(NodeTask {
                id: r.get(0)?,
                kind: r.get(1)?,
                title: r.get(2)?,
                prompt: r.get(3)?,
                bot_handle: r.get(4)?,
                bot_rules: r.get(5)?,
                status: r.get(6)?,
                output: r.get(7)?,
                error: r.get(8)?,
                synced: r.get::<_, i64>(9)? != 0,
                created_at: r.get(10)?,
                finished_at: r.get(11)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

fn list_backups(data_dir: &Path) -> Vec<NodeBackupEntry> {
    let dir = data_dir.join("backups");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let uploaded_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        out.push(NodeBackupEntry { name, bytes: meta.len(), uploaded_at });
    }
    out.sort_by(|a, b| b.uploaded_at.cmp(&a.uploaded_at).then_with(|| b.name.cmp(&a.name)));
    out
}

fn safe_backup_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 120
        || trimmed.contains("..")
        || trimmed.contains(['/', '\\', '\0'])
        || !trimmed.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err("invalid backup name".into());
    }
    Ok(trimmed.to_string())
}

fn store_backup(data_dir: &Path, name: &str, bytes: &[u8]) -> Result<NodeBackupEntry, String> {
    let safe = safe_backup_name(name)?;
    let dir = data_dir.join("backups");
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir backups: {e}"))?;
    let path = dir.join(&safe);
    std::fs::write(&path, bytes).map_err(|e| format!("write backup: {e}"))?;
    let mut all = list_backups(data_dir);
    for old in all.iter().skip(MAX_BACKUPS) {
        let _ = std::fs::remove_file(dir.join(&old.name));
    }
    all.truncate(MAX_BACKUPS);
    let now = Local::now().timestamp();
    Ok(NodeBackupEntry { name: safe, bytes: bytes.len() as u64, uploaded_at: now })
}

fn build_status(app: &NodeApp) -> NodeStatusPayload {
    let conn = app.db.lock().unwrap();
    let tasks = list_tasks(&conn).unwrap_or_default();
    let running_tasks = tasks.iter().filter(|t| t.status == "running" || t.status == "queued").count();
    let pending_sync_tasks = tasks.iter().filter(|t| !t.synced && (t.status == "done" || t.status == "failed")).count();
    let active_routines: usize = conn
        .query_row("SELECT COUNT(*) FROM node_routines WHERE next_at IS NOT NULL", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0) as usize;
    let active_watches: usize = conn
        .query_row(
            "SELECT COUNT(*) FROM node_routines WHERE next_at IS NOT NULL AND watch_url IS NOT NULL AND watch_url <> ''",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0) as usize;
    let backups = list_backups(&app.data_dir);
    let backup_total_bytes: u64 = backups.iter().map(|b| b.bytes).sum();
    let last_backup_at = backups.first().map(|b| b.uploaded_at);

    NodeStatusPayload {
        version: NODE_VERSION.to_string(),
        hostname: app.hostname.clone(),
        platform: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        uptime_secs: app.started_at.elapsed().as_secs(),
        running_tasks,
        pending_sync_tasks,
        total_tasks: tasks.len(),
        active_routines,
        active_watches,
        backup_count: backups.len(),
        backup_total_bytes,
        last_backup_at,
    }
}

/// Calls the configured LLM provider (OpenAI-compatible / Claude / Gemini) cleanly for a 24/7 node run.
async fn run_llm(client: &Client, llm: &LlmCredentials, system: &str, user_msg: &str) -> Result<String, String> {
    if llm.api_key.trim().is_empty() || llm.model.trim().is_empty() {
        return Err("节点未配置有效的模型或 API Key".into());
    }
    match llm.provider.as_str() {
        "Claude" => {
            let base = if llm.base_url.trim().is_empty() { "https://api.anthropic.com" } else { llm.base_url.trim_end_matches('/') };
            let url = if base.ends_with("/v1/messages") { base.to_string() } else { format!("{base}/v1/messages") };
            let body = json!({
                "model": llm.model,
                "max_tokens": 2048,
                "system": system,
                "messages": [{ "role": "user", "content": user_msg }]
            });
            let resp = client
                .post(&url)
                .header("x-api-key", &llm.api_key)
                .header("anthropic-version", "2023-06-01")
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Claude 请求失败：{e}"))?;
            let status = resp.status();
            let val: Value = resp.json().await.map_err(|e| format!("解析 Claude 响应失败：{e}"))?;
            if !status.is_success() {
                return Err(format!("Claude 返回 {status}: {val}"));
            }
            let text = val["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            Ok(text.trim().to_string())
        }
        "Gemini" => {
            let base = if llm.base_url.trim().is_empty() {
                "https://generativelanguage.googleapis.com"
            } else {
                llm.base_url.trim_end_matches('/')
            };
            let url = format!("{base}/v1beta/models/{}:generateContent?key={}", llm.model, llm.api_key);
            let body = json!({
                "system_instruction": { "parts": [{ "text": system }] },
                "contents": [{ "role": "user", "parts": [{ "text": user_msg }] }]
            });
            let resp = client
                .post(&url)
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Gemini 请求失败：{e}"))?;
            let status = resp.status();
            let val: Value = resp.json().await.map_err(|e| format!("解析 Gemini 响应失败：{e}"))?;
            if !status.is_success() {
                return Err(format!("Gemini 返回 {status}: {val}"));
            }
            let text = val["candidates"][0]["content"]["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("");
            Ok(text.trim().to_string())
        }
        _ => {
            let base = llm.base_url.trim_end_matches('/');
            let url = if base.ends_with("/chat/completions") { base.to_string() } else { format!("{base}/chat/completions") };
            let body = json!({
                "model": llm.model,
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": user_msg }
                ],
                "temperature": 0.4
            });
            let resp = client
                .post(&url)
                .bearer_auth(&llm.api_key)
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("LLM 请求失败：{e}"))?;
            let status = resp.status();
            let val: Value = resp.json().await.map_err(|e| format!("解析 LLM 响应失败：{e}"))?;
            if !status.is_success() {
                return Err(format!("LLM 返回 {status}: {val}"));
            }
            Ok(val["choices"][0]["message"]["content"].as_str().unwrap_or("").trim().to_string())
        }
    }
}

fn spawn_task_execution(app: Arc<NodeApp>, task_id: String, llm_override: Option<LlmCredentials>) {
    tokio::spawn(async move {
        let (prompt, bot_handle, bot_rules, llm) = {
            let conn = app.db.lock().unwrap();
            let _ = conn.execute("UPDATE node_tasks SET status = 'running' WHERE id = ?1", [&task_id]);
            let row: Option<(String, Option<String>, Option<String>)> = conn
                .query_row("SELECT prompt, bot_handle, bot_rules FROM node_tasks WHERE id = ?1", [&task_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .optional()
                .ok()
                .flatten();
            let Some((p, bh, br)) = row else { return };
            let llm = llm_override.or_else(|| load_llm(&conn));
            (p, bh, br, llm)
        };

        let result = match llm {
            Some(creds) => {
                let mut system = String::from(
                    "你是运行在用户 24/7 常开节点上的 Glimpse 助手。全程使用简体中文，直接、清晰地完成任务并给出结论。",
                );
                if let Some(handle) = bot_handle.as_deref().filter(|s| !s.is_empty()) {
                    system.push_str(&format!("\n你的角色是 @{handle}。"));
                }
                if let Some(rules) = bot_rules.as_deref().filter(|s| !s.trim().is_empty()) {
                    system.push_str(&format!("\n<bot_rules>\n{rules}\n</bot_rules>"));
                }
                run_llm(&app.http, &creds, &system, &prompt).await
            }
            None => Err("节点尚未同步模型配置，请先在桌面端保存节点连接或附带模型配置".into()),
        };

        let now = Local::now().timestamp();
        let conn = app.db.lock().unwrap();
        match result {
            Ok(out) => {
                let _ = conn.execute(
                    "UPDATE node_tasks SET status = 'done', output = ?2, error = NULL, finished_at = ?3 WHERE id = ?1",
                    params![task_id, out, now],
                );
            }
            Err(err) => {
                let _ = conn.execute(
                    "UPDATE node_tasks SET status = 'failed', error = ?2, finished_at = ?3 WHERE id = ?1",
                    params![task_id, err, now],
                );
            }
        }
    });
}

/// FNV-1a 64-bit hash over whitespace-normalized text for zero-token unchanged webpage watch checks.
fn web_watch_hash(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for word in text.split_whitespace() {
        for &b in word.as_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= b' ' as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn strip_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(32_768));
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn next_schedule_after(start_str: &str, repeat: Option<&str>, now: NaiveDateTime) -> Option<i64> {
    let start = NaiveDateTime::parse_from_str(start_str, "%Y-%m-%d %H:%M").ok()?;
    let repeat = repeat?;
    let next = if repeat == "hourly" {
        let hrs = ((now - start).num_hours()).max(0) + 1;
        start + Duration::hours(hrs)
    } else {
        let is_weekend = |d: NaiveDate| matches!(d.weekday(), Weekday::Sat | Weekday::Sun);
        let from = now.date().max(start.date());
        from.iter_days()
            .filter(|day| match repeat {
                "daily" => true,
                "workdays" => !is_weekend(*day),
                "weekends" => is_weekend(*day),
                "weekly" => (*day - start.date()).num_days() % 7 == 0,
                "monthly" => day.day() == start.day() || (day.day() < start.day() && (*day + Duration::days(1)).day() == 1),
                _ => false,
            })
            .map(|d| d.and_time(start.time()))
            .find(|t| *t > now)?
    };
    Local.from_local_datetime(&next).earliest().map(|t| t.timestamp()).or_else(|| Some(next.and_utc().timestamp()))
}

fn spawn_routine_scheduler(app: Arc<NodeApp>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let now = Local::now();
            let now_ts = now.timestamp();
            let due: Vec<(SyncedRoutine, Option<String>)> = {
                let conn = app.db.lock().unwrap();
                let mut stmt = match conn.prepare(
                    "SELECT id, name, prompt, start, repeat, watch_url, bot_handle, bot_rules, next_at, watch_hash
                     FROM node_routines WHERE next_at IS NOT NULL AND next_at <= ?1",
                ) {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let list: Vec<(SyncedRoutine, Option<String>)> = stmt
                    .query_map([now_ts], |r| {
                        Ok((
                            SyncedRoutine {
                                id: r.get(0)?,
                                name: r.get(1)?,
                                prompt: r.get(2)?,
                                start: r.get(3)?,
                                repeat: r.get(4)?,
                                watch_url: r.get(5)?,
                                bot_handle: r.get(6)?,
                                bot_rules: r.get(7)?,
                                next_at: r.get(8)?,
                            },
                            r.get::<_, Option<String>>(9)?,
                        ))
                    })
                    .ok()
                    .into_iter()
                    .flatten()
                    .flatten()
                    .collect();
                for (r, _) in &list {
                    let next = next_schedule_after(&r.start, r.repeat.as_deref(), now.naive_local());
                    let _ = conn.execute(
                        "UPDATE node_routines SET next_at = ?2, last_run_at = ?3 WHERE id = ?1",
                        params![r.id, next, now_ts],
                    );
                }
                list
            };

            for (routine, prev_hash) in due {
                let app_ref = app.clone();
                tokio::spawn(async move {
                    let mut prompt = routine.prompt.clone();
                    if let Some(url) = routine.watch_url.as_deref().filter(|s| !s.trim().is_empty()) {
                        let fetched = match app_ref.http.get(url).timeout(std::time::Duration::from_secs(20)).send().await {
                            Ok(resp) => resp.text().await.unwrap_or_default(),
                            Err(_) => return,
                        };
                        let plain = strip_html(&fetched);
                        let hash = web_watch_hash(&plain);
                        {
                            let conn = app_ref.db.lock().unwrap();
                            let _ = conn.execute("UPDATE node_routines SET watch_hash = ?2 WHERE id = ?1", params![routine.id, hash]);
                        }
                        if prev_hash.is_none() || prev_hash.as_deref() == Some(hash.as_str()) {
                            return; // Baseline capture or unchanged webpage: zero-token silent skip.
                        }
                        let clipped: String = plain.chars().take(6000).collect();
                        prompt = format!(
                            "{prompt}\n\n盯梢网页状态：网页内容已发生变化\n<watched_page url=\"{url}\">\n{}\n</watched_page>",
                            clipped.trim()
                        );
                    }

                    let task_id = Uuid::new_v4().to_string();
                    {
                        let conn = app_ref.db.lock().unwrap();
                        let _ = conn.execute(
                            "INSERT INTO node_tasks(id, kind, title, prompt, bot_handle, bot_rules, status, synced, created_at)
                             VALUES (?1, 'routine', ?2, ?3, ?4, ?5, 'queued', 0, ?6)",
                            params![task_id, routine.name, prompt, routine.bot_handle, routine.bot_rules, Local::now().timestamp()],
                        );
                    }
                    spawn_task_execution(app_ref, task_id, None);
                });
            }
        }
    });
}

struct HttpRequest {
    method: String,
    path: String,
    auth: Option<String>,
    body: Vec<u8>,
}

async fn read_http_request(stream: &mut TcpStream) -> Result<HttpRequest, String> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).await.map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("EOF".into());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 64 * 1024 {
            return Err("headers too large".into());
        }
    };

    let head = String::from_utf8_lossy(&buf[..header_end - 4]);
    let mut lines = head.lines();
    let req_line = lines.next().ok_or("empty request")?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next().ok_or("missing method")?.to_string();
    let raw_path = parts.next().ok_or("missing path")?;
    let path = raw_path.split('?').next().unwrap_or(raw_path).to_string();

    let mut content_length = 0usize;
    let mut auth = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().unwrap_or(0);
            } else if k.eq_ignore_ascii_case("authorization") {
                auth = Some(v.trim().to_string());
            }
        }
    }
    if content_length > MAX_BODY_BYTES {
        return Err("payload too large".into());
    }

    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut chunk).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let need = (content_length - body.len()).min(n);
        body.extend_from_slice(&chunk[..need]);
    }
    body.truncate(content_length);

    Ok(HttpRequest { method, path, auth, body })
}

async fn write_json(stream: &mut TcpStream, status: u16, reason: &str, payload: &Value) {
    let body = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(&body).await;
}

async fn handle_connection(app: Arc<NodeApp>, mut stream: TcpStream, peer: SocketAddr) {
    if !is_private_or_tailscale_ip(peer.ip()) {
        write_json(&mut stream, 403, "Forbidden", &json!({ "error": "LAN/Tailscale peers only" })).await;
        return;
    }
    let req = match tokio::time::timeout(std::time::Duration::from_secs(30), read_http_request(&mut stream)).await {
        Ok(Ok(r)) => r,
        _ => return,
    };

    let provided = req.auth.as_deref().and_then(|a| a.strip_prefix("Bearer ")).unwrap_or("");
    if !constant_time_eq(provided.as_bytes(), app.token.as_bytes()) {
        write_json(&mut stream, 401, "Unauthorized", &json!({ "error": "invalid bearer token" })).await;
        return;
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/status") => {
            let status = build_status(&app);
            write_json(&mut stream, 200, "OK", &json!(status)).await;
        }
        ("GET", "/api/tasks") => {
            let tasks = list_tasks(&app.db.lock().unwrap()).unwrap_or_default();
            write_json(&mut stream, 200, "OK", &json!({ "tasks": tasks })).await;
        }
        ("POST", "/api/tasks") => match serde_json::from_slice::<DispatchRequest>(&req.body) {
            Ok(payload) if !payload.prompt.trim().is_empty() => {
                let id = Uuid::new_v4().to_string();
                let title = payload
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| payload.prompt.trim().chars().take(24).collect());
                let now = Local::now().timestamp();
                {
                    let conn = app.db.lock().unwrap();
                    if let Some(ref llm) = payload.llm {
                        let _ = save_llm(&conn, llm);
                    }
                    let _ = conn.execute(
                        "INSERT INTO node_tasks(id, kind, title, prompt, bot_handle, bot_rules, status, synced, created_at)
                         VALUES (?1, 'dispatch', ?2, ?3, ?4, ?5, 'queued', 0, ?6)",
                        params![id, title, payload.prompt.trim(), payload.bot_handle, payload.bot_rules, now],
                    );
                }
                spawn_task_execution(app.clone(), id.clone(), payload.llm);
                write_json(&mut stream, 200, "OK", &json!({ "id": id, "status": "queued" })).await;
            }
            _ => write_json(&mut stream, 400, "Bad Request", &json!({ "error": "prompt is required" })).await,
        },
        ("POST", p) if p.starts_with("/api/tasks/") && p.ends_with("/ack") => {
            let id = &p["/api/tasks/".len()..p.len() - "/ack".len()];
            let _ = app.db.lock().unwrap().execute("UPDATE node_tasks SET synced = 1 WHERE id = ?1", [id]);
            write_json(&mut stream, 200, "OK", &json!({ "ok": true })).await;
        }
        ("POST", "/api/routines/sync") => match serde_json::from_slice::<RoutineSyncRequest>(&req.body) {
            Ok(sync_req) => {
                let count = sync_req.routines.len();
                {
                    let conn = app.db.lock().unwrap();
                    if let Some(ref llm) = sync_req.llm {
                        let _ = save_llm(&conn, llm);
                    }
                    let _ = conn.execute("DELETE FROM node_routines", []);
                    for r in sync_req.routines {
                        let _ = conn.execute(
                            "INSERT INTO node_routines(id, name, prompt, start, repeat, watch_url, bot_handle, bot_rules, next_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                            params![r.id, r.name, r.prompt, r.start, r.repeat, r.watch_url, r.bot_handle, r.bot_rules, r.next_at],
                        );
                    }
                }
                write_json(&mut stream, 200, "OK", &json!({ "synced": count })).await;
            }
            Err(e) => write_json(&mut stream, 400, "Bad Request", &json!({ "error": format!("{e}") })).await,
        },
        ("GET", "/api/backups") => {
            let backups = list_backups(&app.data_dir);
            write_json(&mut stream, 200, "OK", &json!({ "backups": backups })).await;
        }
        ("POST", p) if p.starts_with("/api/backups/") => {
            let name = &p["/api/backups/".len()..];
            match store_backup(&app.data_dir, name, &req.body) {
                Ok(entry) => write_json(&mut stream, 200, "OK", &json!(entry)).await,
                Err(e) => write_json(&mut stream, 400, "Bad Request", &json!({ "error": e })).await,
            }
        }
        _ => write_json(&mut stream, 404, "Not Found", &json!({ "error": "not found" })).await,
    }
}

async fn serve(listener: TcpListener, app: Arc<NodeApp>) {
    loop {
        let Ok((stream, peer)) = listener.accept().await else { continue };
        let app = app.clone();
        tokio::spawn(async move {
            handle_connection(app, stream, peer).await;
        });
    }
}

#[tokio::main]
async fn main() {
    let bind_raw = std::env::var("GLIMPSE_NODE_BIND").unwrap_or_else(|_| "127.0.0.1:7427".to_string());
    let addr: SocketAddr = match bind_raw.parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("GLIMPSE_NODE_BIND ({bind_raw}) 无效：{e}");
            std::process::exit(1);
        }
    };
    if !is_private_or_tailscale_ip(addr.ip()) {
        eprintln!(
            "安全拒绝：Glimpse 常开节点只允许绑定局域网私有 IP（RFC1918）、Tailscale IP（100.64.0.0/10 或 fd7a:...）或 127.0.0.1，禁止绑定公网或 0.0.0.0（当前：{addr}）。"
        );
        std::process::exit(2);
    }

    let dir = data_dir();
    let cfg = load_or_init_config(&dir).expect("init glimpse-node config");
    let db = init_db(&dir.join("node.db")).expect("init glimpse-node db");
    let app = Arc::new(NodeApp {
        data_dir: dir.clone(),
        token: cfg.token.clone(),
        hostname: cfg.hostname.clone(),
        started_at: Instant::now(),
        db: Mutex::new(db),
        http: Client::builder().timeout(std::time::Duration::from_secs(90)).build().unwrap_or_default(),
    });

    spawn_routine_scheduler(app.clone());
    let listener = TcpListener::bind(addr).await.expect("bind glimpse-node listener");
    println!("Glimpse Node v{NODE_VERSION} listening on http://{addr} (LAN/Tailscale only)");
    println!("Data dir: {}", dir.display());
    println!("Token: {}", cfg.token);
    serve(listener, app).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_private_and_tailscale_ips_only() {
        assert!(is_private_or_tailscale_ip("127.0.0.1".parse().unwrap()));
        assert!(is_private_or_tailscale_ip("192.168.1.42".parse().unwrap()));
        assert!(is_private_or_tailscale_ip("10.0.0.5".parse().unwrap()));
        assert!(is_private_or_tailscale_ip("172.16.8.1".parse().unwrap()));
        assert!(is_private_or_tailscale_ip("100.64.12.34".parse().unwrap()));
        assert!(is_private_or_tailscale_ip("100.127.255.1".parse().unwrap()));
        assert!(is_private_or_tailscale_ip("::1".parse().unwrap()));
        assert!(is_private_or_tailscale_ip("fd7a:115c:a1e0::1".parse().unwrap()));

        // Wildcard and public internet IPs must be rejected.
        assert!(!is_private_or_tailscale_ip("0.0.0.0".parse().unwrap()));
        assert!(!is_private_or_tailscale_ip("::".parse().unwrap()));
        assert!(!is_private_or_tailscale_ip("8.8.8.8".parse().unwrap()));
        assert!(!is_private_or_tailscale_ip("1.1.1.1".parse().unwrap()));
        assert!(!is_private_or_tailscale_ip("100.128.0.1".parse().unwrap()));
    }

    #[tokio::test]
    async fn node_http_api_auth_status_sync_and_backup_roundtrip() {
        let dir = std::env::temp_dir().join(format!("glimpse-node-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = init_db(&dir.join("node.db")).unwrap();
        let app = Arc::new(NodeApp {
            data_dir: dir.clone(),
            token: "secret-node-token".into(),
            hostname: "test-linux-box".into(),
            started_at: Instant::now(),
            db: Mutex::new(db),
            http: Client::new(),
        });

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(serve(listener, app.clone()));

        let client = Client::new();
        let base = format!("http://{addr}");

        // Unauthorized rejected
        let r = client.get(format!("{base}/api/status")).send().await.unwrap();
        assert_eq!(r.status().as_u16(), 401);

        // Authorized status works
        let r = client
            .get(format!("{base}/api/status"))
            .bearer_auth("secret-node-token")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 200);
        let st: Value = r.json().await.unwrap();
        assert_eq!(st["hostname"], "test-linux-box");

        // Sync routines & watches
        let sync = client
            .post(format!("{base}/api/routines/sync"))
            .bearer_auth("secret-node-token")
            .json(&json!({
                "routines": [{
                    "id": "r1",
                    "name": "盯梢",
                    "prompt": "看更新",
                    "start": "2026-12-17 09:00",
                    "repeat": "hourly",
                    "watch_url": "https://example.com",
                    "bot_handle": null,
                    "bot_rules": null,
                    "next_at": 2000000000
                }]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(sync.status().as_u16(), 200);

        // Upload backup and verify listing
        let up = client
            .post(format!("{base}/api/backups/20261217-manual.glimpse-bak.gz"))
            .bearer_auth("secret-node-token")
            .body(b"mock-gzip-backup-bytes".to_vec())
            .send()
            .await
            .unwrap();
        assert_eq!(up.status().as_u16(), 200);

        let list: Value = client
            .get(format!("{base}/api/backups"))
            .bearer_auth("secret-node-token")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(list["backups"][0]["name"], "20261217-manual.glimpse-bak.gz");
        assert_eq!(list["backups"][0]["bytes"], 22);

        // Path traversal rejected
        let bad = client
            .post(format!("{base}/api/backups/..%2Fevil"))
            .bearer_auth("secret-node-token")
            .body(b"x".to_vec())
            .send()
            .await
            .unwrap();
        assert_eq!(bad.status().as_u16(), 400);

        srv.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
