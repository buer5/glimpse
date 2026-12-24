//! OAuth 2.0 PKCE + local loopback callback (`http://127.0.0.1:<port>/callback`) and token refresh
//! for Google Calendar/Tasks and Microsoft Outlook/To Do.

use crate::engine::agent_tools::proxied_client;
use crate::engine::model_manager::sha256_bytes;
use crate::state::AppState;
use crate::storage::sync_accounts::{
    get_account, update_credentials, upsert_account, SyncAccountRecord, SyncAccountView,
    SyncCredentials, SyncProvider,
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::Utc;
use reqwest::Url;
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// Only what is used: the events, the names of the calendars, the task lists and whose account it is.
const GOOGLE_SCOPES: &str = "https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/calendar.calendarlist.readonly https://www.googleapis.com/auth/tasks https://www.googleapis.com/auth/userinfo.email";

const OUTLOOK_AUTH_URL: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/authorize";
const OUTLOOK_TOKEN_URL: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/token";
const OUTLOOK_SCOPES: &str = "offline_access User.Read Calendars.ReadWrite Tasks.ReadWrite";

pub fn pkce_pair() -> (String, String) {
    let raw = format!(
        "{}{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let verifier: String = raw.chars().take(64).collect();
    let digest = sha256_bytes(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

pub fn build_authorize_url(
    provider: SyncProvider,
    client_id: &str,
    redirect_uri: &str,
    code_challenge: &str,
    state: &str,
) -> Result<String, String> {
    let (base, scopes) = match provider {
        SyncProvider::Google => (GOOGLE_AUTH_URL, GOOGLE_SCOPES),
        SyncProvider::Outlook => (OUTLOOK_AUTH_URL, OUTLOOK_SCOPES),
        SyncProvider::Icloud => return Err("iCloud 使用 Apple ID 与 App 专用密码，不走 OAuth".into()),
    };
    let mut url = Url::parse(base).map_err(|e| e.to_string())?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("client_id", client_id.trim())
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", scopes)
            .append_pair("code_challenge", code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", state);
        if provider == SyncProvider::Google {
            pairs
                .append_pair("access_type", "offline")
                .append_pair("prompt", "consent");
        } else {
            pairs.append_pair("response_mode", "query");
        }
    }
    Ok(url.to_string())
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
}

#[derive(Deserialize)]
struct TokenErrorResponse {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

fn open_system_browser(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("仅允许打开 HTTPS 授权链接".into());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map_err(|e| format!("打开系统浏览器失败：{e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err("当前平台暂不支持自动拉起系统浏览器".into())
    }
}

fn parse_callback_request(req_text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(first_line) = req_text.lines().next() else {
        return out;
    };
    let Some(target) = first_line.split_whitespace().nth(1) else {
        return out;
    };
    if let Ok(url) = Url::parse(&format!("http://127.0.0.1{target}")) {
        for (k, v) in url.query_pairs() {
            out.insert(k.to_string(), v.to_string());
        }
    }
    out
}

fn wait_for_loopback_code(
    listener: TcpListener,
    expected_state: &str,
    timeout: Duration,
) -> Result<String, String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + timeout;
    loop {
        if Instant::now() >= deadline {
            return Err("浏览器授权超时，请重新发起连接".into());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let params = parse_callback_request(&req);

                let (title, msg, result) = if let Some(err) = params.get("error") {
                    let desc = params.get("error_description").map(String::as_str).unwrap_or(err);
                    ("授权未完成", format!("授权失败：{desc}"), Err(format!("OAuth 授权失败：{desc}")))
                } else if params.get("state").map(String::as_str) != Some(expected_state) {
                    ("授权校验失败", "State 校验不匹配，请重试。".to_string(), Err("OAuth state 校验失败".into()))
                } else if let Some(code) = params.get("code") {
                    ("授权已收到", "可以关闭此标签页并回到 Glimpse。".to_string(), Ok(code.clone()))
                } else {
                    // Ignore favicon/preflight hits without code
                    let resp = "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(resp.as_bytes());
                    continue;
                };

                let body = format!(
                    "<!doctype html><html><meta charset='utf-8'><title>{title}</title><body style='font-family:sans-serif;background:#111214;color:#f3f4f6;display:flex;align-items:center;justify-content:center;height:100vh;margin:0'><div style='padding:24px 28px;border:1px solid #2a2c31;border-radius:10px;background:#181a1f'><h3 style='margin:0 0 8px'>{title}</h3><p style='margin:0;color:#9ca3af;font-size:14px'>{msg}</p></div></body></html>"
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
                return result;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(e) => return Err(format!("本地回调监听失败：{e}")),
        }
    }
}

async fn exchange_code(
    provider: SyncProvider,
    client_id: &str,
    client_secret: Option<&str>,
    code: &str,
    redirect_uri: &str,
    verifier: &str,
) -> Result<TokenResponse, String> {
    let token_url = match provider {
        SyncProvider::Google => GOOGLE_TOKEN_URL,
        SyncProvider::Outlook => OUTLOOK_TOKEN_URL,
        SyncProvider::Icloud => return Err("iCloud 不使用 OAuth".into()),
    };
    let mut form = vec![
        ("grant_type", "authorization_code".to_string()),
        ("client_id", client_id.trim().to_string()),
        ("code", code.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("code_verifier", verifier.to_string()),
    ];
    if let Some(secret) = client_secret.map(str::trim).filter(|s| !s.is_empty()) {
        form.push(("client_secret", secret.to_string()));
    }
    let client = proxied_client(Duration::from_secs(30));
    let res = client.post(token_url).form(&form).send().await.map_err(|e| format!("网络请求失败：{e}"))?;
    let status = res.status();
    let text = res.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        let parsed: TokenErrorResponse = serde_json::from_str(&text).unwrap_or(TokenErrorResponse {
            error: None,
            error_description: None,
        });
        let detail = parsed.error_description.or(parsed.error).unwrap_or(text);
        return Err(format!("换取授权令牌失败 ({status})：{detail}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("解析令牌响应失败：{e}"))
}

async fn fetch_account_email(provider: SyncProvider, access_token: &str) -> Option<String> {
    let client = proxied_client(Duration::from_secs(15));
    match provider {
        SyncProvider::Google => {
            let res = client
                .get("https://www.googleapis.com/oauth2/v2/userinfo")
                .bearer_auth(access_token)
                .send()
                .await
                .ok()?;
            let v: serde_json::Value = res.json().await.ok()?;
            v.get("email").and_then(|s| s.as_str()).map(str::to_string)
        }
        SyncProvider::Outlook => {
            let res = client
                .get("https://graph.microsoft.com/v1.0/me?$select=mail,userPrincipalName")
                .bearer_auth(access_token)
                .send()
                .await
                .ok()?;
            let v: serde_json::Value = res.json().await.ok()?;
            v.get("mail")
                .and_then(|s| s.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| v.get("userPrincipalName").and_then(|s| s.as_str()))
                .map(str::to_string)
        }
        SyncProvider::Icloud => None,
    }
}

/// Runs OAuth 2.0 PKCE + `http://127.0.0.1:<port>` loopback callback, stores DPAPI-encrypted
/// credentials, and triggers initial collection discovery & sync.
pub async fn connect_oauth_pkce(
    app: &AppHandle,
    provider: SyncProvider,
    client_id: String,
    client_secret: Option<String>,
    label: Option<String>,
) -> Result<SyncAccountView, String> {
    let cid = client_id.trim().to_string();
    if cid.is_empty() {
        return Err("请先填写 OAuth Client ID（桌面应用客户端 ID）".into());
    }
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("无法绑定本机回环回调端口：{e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let state_token = uuid::Uuid::new_v4().simple().to_string();
    let (verifier, challenge) = pkce_pair();
    let auth_url = build_authorize_url(provider, &cid, &redirect_uri, &challenge, &state_token)?;

    open_system_browser(&auth_url)?;
    let code = tokio::task::spawn_blocking(move || {
        wait_for_loopback_code(listener, &state_token, Duration::from_secs(180))
    })
    .await
    .map_err(|e| e.to_string())??;

    let tok = exchange_code(
        provider,
        &cid,
        client_secret.as_deref(),
        &code,
        &redirect_uri,
        &verifier,
    )
    .await?;

    let email = fetch_account_email(provider, &tok.access_token).await;
    let chosen_label = label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(email)
        .unwrap_or_else(|| provider.display_name().to_string());

    let expires_at = tok
        .expires_in
        .map(|s| Utc::now().timestamp() + s.max(60));
    let creds = SyncCredentials {
        client_id: Some(cid),
        client_secret: client_secret.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        access_token: Some(tok.access_token),
        refresh_token: tok.refresh_token,
        expires_at,
        ..Default::default()
    };

    let account = {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        upsert_account(&conn, None, provider, &chosen_label, &creds)?
    };

    crate::engine::sync_connectors::sync_account(app, &account.id).await
}

/// Ensures the OAuth access token is valid, automatically refreshing via DPAPI-stored
/// `refresh_token` when expired or within 90 seconds of expiry.
pub async fn ensure_valid_access_token(
    app: &AppHandle,
    account: &SyncAccountRecord,
) -> Result<String, String> {
    let now = Utc::now().timestamp();
    if let (Some(tok), Some(exp)) = (
        account.credentials.access_token.as_deref(),
        account.credentials.expires_at,
    ) {
        if !tok.is_empty() && exp > now + 90 {
            return Ok(tok.to_string());
        }
    }
    let refresh = account
        .credentials
        .refresh_token
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or("缺少 Refresh Token，请重新连接该账号")?;
    let client_id = account
        .credentials
        .client_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or("缺少 Client ID，请重新连接该账号")?;

    let token_url = match account.provider {
        SyncProvider::Google => GOOGLE_TOKEN_URL,
        SyncProvider::Outlook => OUTLOOK_TOKEN_URL,
        SyncProvider::Icloud => return Err("iCloud 不使用 OAuth 令牌".into()),
    };

    let mut form = vec![
        ("grant_type", "refresh_token".to_string()),
        ("client_id", client_id.to_string()),
        ("refresh_token", refresh.to_string()),
    ];
    if let Some(secret) = account
        .credentials
        .client_secret
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        form.push(("client_secret", secret.to_string()));
    }

    let client = proxied_client(Duration::from_secs(25));
    let res = client
        .post(token_url)
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("刷新授权令牌失败：{e}"))?;
    let status = res.status();
    let text = res.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("刷新令牌失败 ({status})：{text}"));
    }
    let tok: TokenResponse = serde_json::from_str(&text).map_err(|e| e.to_string())?;

    let mut next_creds = account.credentials.clone();
    next_creds.access_token = Some(tok.access_token.clone());
    if let Some(new_ref) = tok.refresh_token.filter(|s| !s.is_empty()) {
        next_creds.refresh_token = Some(new_ref);
    }
    next_creds.expires_at = Some(now + tok.expires_in.unwrap_or(3600).max(60));

    let st = app.state::<AppState>();
    let conn = st.db.lock().unwrap();
    if let Some(latest) = get_account(&conn, &account.id)? {
        let mut merged = latest.credentials;
        merged.access_token = next_creds.access_token.clone();
        merged.refresh_token = next_creds.refresh_token;
        merged.expires_at = next_creds.expires_at;
        update_credentials(&conn, &account.id, &merged)?;
    }

    Ok(tok.access_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_is_url_safe_base64() {
        let (verifier, challenge) = pkce_pair();
        assert!(verifier.len() >= 43);
        assert!(!challenge.contains('='));
        assert!(!challenge.contains('+'));
        assert!(!challenge.contains('/'));

        let auth = build_authorize_url(
            SyncProvider::Google,
            "my-client-id",
            "http://127.0.0.1:43210/callback",
            &challenge,
            "state-xyz",
        )
        .unwrap();
        assert!(auth.contains("code_challenge_method=S256"));
        assert!(auth.contains("127.0.0.1%3A43210%2Fcallback"));
    }

    #[test]
    fn parses_loopback_query_parameters() {
        let req = "GET /callback?code=4%2Fabc123&state=s1 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
        let params = parse_callback_request(req);
        assert_eq!(params.get("code").map(String::as_str), Some("4/abc123"));
        assert_eq!(params.get("state").map(String::as_str), Some("s1"));
    }
}
