//! Update check against the project's GitHub Releases. Only the public release list is read;
//! nothing about the user is sent.
use crate::state::show_hook_phrase;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

const RELEASES_API: &str = "https://api.github.com/repos/buer5/glimpse/releases/latest";
const RELEASES_LIST_API: &str = "https://api.github.com/repos/buer5/glimpse/releases?per_page=20";
/// Installers are only taken from this repository's release downloads.
const ASSET_PREFIX: &str = "https://github.com/buer5/glimpse/releases/download/";

#[derive(Debug, Clone, Serialize)]
pub struct ReleaseItem {
    pub version: String,
    pub title: String,
    pub notes: String,
    pub page_url: String,
    pub installer_url: Option<String>,
    pub is_prerelease: bool,
    pub published_at: String,
    pub is_current: bool,
    pub newer: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub newer: bool,
    /// Release page, for reading the notes.
    pub page_url: String,
    pub notes: String,
    /// The `*-setup.exe` asset, when the release has one.
    pub installer_url: Option<String>,
    /// Active update channel: `"stable"` or `"beta"`.
    pub channel: String,
    pub is_prerelease: bool,
}

/// `v0.2.0` / `0.2.0` / `3.12.2-beta.1` ordered by SemVer: stable beats prerelease for the same
/// core triple, and prereleases compare numeric identifiers (`beta.2` > `beta.1`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ParsedVersion {
    major: u64,
    minor: u64,
    patch: u64,
    /// `true` for stable releases so `(3, 12, 2, true, ...)` > `(3, 12, 2, false, ...)`.
    stable: bool,
    pre: Vec<(u8, u64, String)>,
}

fn parse_version(v: &str) -> ParsedVersion {
    let clean = v.trim().trim_start_matches(['v', 'V']);
    let without_build = clean.split('+').next().unwrap_or(clean);
    let (core, pre_raw) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_build, None),
    };
    let mut parts = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    let (stable, pre) = match pre_raw {
        None => (true, Vec::new()),
        Some(p) => (
            false,
            p.split('.')
                .map(|ident| match ident.parse::<u64>() {
                    Ok(num) => (0u8, num, String::new()),
                    Err(_) => (1u8, 0u64, ident.to_ascii_lowercase()),
                })
                .collect(),
        ),
    };
    ParsedVersion { major, minor, patch, stable, pre }
}

fn client(timeout_secs: u64) -> reqwest::Client {
    crate::engine::agent_tools::proxied_client(std::time::Duration::from_secs(timeout_secs))
}

pub(crate) fn pick_release<'a>(releases: &'a [Value], channel: &str) -> Option<&'a Value> {
    let allow_pre = crate::storage::config::normalize_update_channel(channel) == "beta";
    releases
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter(|r| allow_pre || !r["prerelease"].as_bool().unwrap_or(false))
        .filter(|r| !r["tag_name"].as_str().unwrap_or_default().trim().is_empty())
        .max_by_key(|r| parse_version(r["tag_name"].as_str().unwrap_or_default()))
}

pub(crate) fn parse_release_items(releases: &[Value], channel: &str, current: &str) -> Vec<ReleaseItem> {
    let allow_pre = crate::storage::config::normalize_update_channel(channel) == "beta";
    let cur = parse_version(current);
    let mut items: Vec<(ParsedVersion, ReleaseItem)> = releases
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter(|r| allow_pre || !r["prerelease"].as_bool().unwrap_or(false))
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?.trim();
            if tag.is_empty() {
                return None;
            }
            let version = tag.trim_start_matches(['v', 'V']).to_string();
            let parsed = parse_version(&version);
            let title = r["name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&version)
                .to_string();
            let installer_url = r["assets"].as_array().and_then(|assets| {
                assets.iter().find_map(|a| {
                    let name = a["name"].as_str()?;
                    let url = a["browser_download_url"].as_str()?;
                    (name.ends_with("-setup.exe") && url.starts_with(ASSET_PREFIX)).then(|| url.to_string())
                })
            });
            Some((
                parsed.clone(),
                ReleaseItem {
                    is_current: parsed == cur,
                    newer: parsed > cur,
                    version,
                    title,
                    notes: r["body"].as_str().unwrap_or_default().chars().take(6000).collect(),
                    page_url: r["html_url"].as_str().unwrap_or_default().to_string(),
                    installer_url,
                    is_prerelease: r["prerelease"].as_bool().unwrap_or(false),
                    published_at: r["published_at"].as_str().unwrap_or_default().to_string(),
                },
            ))
        })
        .collect();
    items.sort_by(|a, b| b.0.cmp(&a.0));
    items.into_iter().map(|(_, item)| item).collect()
}

pub async fn list_releases(app: &AppHandle) -> Result<Vec<ReleaseItem>, String> {
    use tauri::Manager;
    let current = app.package_info().version.to_string();
    let channel = {
        let st = app.state::<crate::state::AppState>();
        let raw = st.runtime.lock().unwrap().config.update_channel.clone();
        crate::storage::config::normalize_update_channel(&raw).to_string()
    };
    let resp = client(20)
        .get("https://api.github.com/repos/buer5/glimpse/releases?per_page=30")
        .header("User-Agent", "Glimpse-updater")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("连不上 GitHub：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub 返回 {}", resp.status()));
    }
    let payload: Value = resp.json().await.map_err(|e| format!("读取版本列表失败：{e}"))?;
    let list = payload.as_array().ok_or_else(|| "版本列表格式不正确".to_string())?;
    Ok(parse_release_items(list, &channel, &current))
}

pub async fn check(app: &AppHandle) -> Result<UpdateInfo, String> {
    use tauri::Manager;
    let current = app.package_info().version.to_string();
    let channel = {
        let st = app.state::<crate::state::AppState>();
        let raw = st.runtime.lock().unwrap().config.update_channel.clone();
        crate::storage::config::normalize_update_channel(&raw).to_string()
    };
    let url = if channel == "beta" { RELEASES_LIST_API } else { RELEASES_API };
    let resp = client(20)
        .get(url)
        .header("User-Agent", "Glimpse-updater")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("连不上 GitHub：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub 返回 {}", resp.status()));
    }
    let payload: Value = resp.json().await.map_err(|e| format!("读取版本信息失败：{e}"))?;
    let release = if channel == "beta" {
        let list = payload.as_array().ok_or_else(|| "版本列表格式不正确".to_string())?;
        pick_release(list, "beta").cloned().ok_or_else(|| "暂未找到可用预览版本".to_string())?
    } else {
        payload
    };
    let latest = release["tag_name"].as_str().unwrap_or_default().trim_start_matches(['v', 'V']).to_string();
    let is_prerelease = release["prerelease"].as_bool().unwrap_or(false);
    let installer_url = release["assets"].as_array().and_then(|assets| {
        assets.iter().find_map(|a| {
            let name = a["name"].as_str()?;
            let url = a["browser_download_url"].as_str()?;
            (name.ends_with("-setup.exe") && url.starts_with(ASSET_PREFIX)).then(|| url.to_string())
        })
    });
    Ok(UpdateInfo {
        newer: parse_version(&latest) > parse_version(&current),
        current,
        latest,
        page_url: release["html_url"].as_str().unwrap_or_default().to_string(),
        notes: release["body"].as_str().unwrap_or_default().chars().take(4000).collect(),
        installer_url,
        channel,
        is_prerelease,
    })
}

/// The SHA-256 GitHub worked out for an installer when it was uploaded.
async fn published_sha256(url: &str) -> Result<String, String> {
    let releases: Value = client(20)
        .get(RELEASES_LIST_API)
        .header("User-Agent", "Glimpse-updater")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("连不上 GitHub：{e}"))?
        .json()
        .await
        .map_err(|e| format!("读取版本列表失败：{e}"))?;
    sha256_of(&releases, url).ok_or_else(|| "发布页上没有这个安装包的校验值，没有安装".to_string())
}

fn sha256_of(releases: &Value, url: &str) -> Option<String> {
    let mut assets = releases.as_array()?.iter().filter_map(|r| r["assets"].as_array()).flatten();
    let digest = assets.find(|a| a["browser_download_url"] == url)?["digest"].as_str()?;
    Some(digest.strip_prefix("sha256:")?.to_lowercase())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads the installer into `~/.glimpse/updates`, starts it and quits, so the installer can
/// replace the running program.
pub async fn install(app: &AppHandle, url: &str) -> Result<(), String> {
    if !url.starts_with(ASSET_PREFIX) || !url.ends_with("-setup.exe") {
        return Err("安装包地址不在 Glimpse 的发布页里".into());
    }
    let name = url.rsplit('/').next().unwrap_or("Glimpse-setup.exe").to_string();
    let wanted = published_sha256(url).await?;
    let bytes = client(600)
        .get(url)
        .header("User-Agent", "Glimpse-updater")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("下载安装包失败：{e}"))?
        .bytes()
        .await
        .map_err(|e| format!("下载安装包失败：{e}"))?;
    if hex(&Sha256::digest(&bytes)) != wanted {
        return Err("下载到的安装包和发布页上的不一样，没有安装。稍后再试".into());
    }
    let dir = crate::storage::config::app_data_dir().join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建下载目录失败：{e}"))?;
    let path = dir.join(&name);
    std::fs::write(&path, &bytes).map_err(|e| format!("保存安装包失败：{e}"))?;
    std::process::Command::new(&path).spawn().map_err(|e| format!("启动安装程序失败：{e}"))?;
    app.exit(0);
    Ok(())
}

/// Looks for updates after the start and as often as the settings say: pushes `glimpse://update-available` to the panel
/// and announces each newer version on the orb once.
pub fn spawn_startup_check(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
        let mut last_notified: Option<String> = None;
        loop {
            let wanted = tauri::Manager::state::<crate::state::AppState>(&app).runtime.lock().unwrap().config.update_check_minutes > 0;
            if let (true, Ok(info)) = (wanted, check(&app).await) {
                // One without an installer cannot be updated to yet.
                if info.newer && info.installer_url.is_some() {
                    let _ = app.emit("glimpse://update-available", &info);
                    if last_notified.as_deref() != Some(info.latest.as_str()) {
                        show_hook_phrase(&app, format!("Glimpse {} 可以更新了 · 设置里一键安装", info.latest), 20);
                        last_notified = Some(info.latest);
                    }
                }
            }
            crate::engine::async_tasks::wait_minutes(&app, |c| c.update_check_minutes).await;
        }
    });
}

/// Installers of earlier updates left in `~/.glimpse/updates`.
pub fn cleanup_downloads() {
    let dir = crate::storage::config::app_data_dir().join("updates");
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installer_is_checked_against_what_was_published() {
        let url = "https://github.com/buer5/glimpse/releases/download/v1/Glimpse_1_x64-setup.exe";
        let releases = serde_json::json!([
            { "assets": [] },
            { "assets": [{ "browser_download_url": "https://other", "digest": "sha256:00" }, { "browser_download_url": url, "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD" }] },
        ]);
        assert_eq!(sha256_of(&releases, url).unwrap(), hex(&Sha256::digest(b"abc")));
        assert!(sha256_of(&releases, "https://nowhere").is_none());
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(parse_version("v0.10.0") > parse_version("0.9.3"));
        assert!(parse_version("0.2.1") > parse_version("0.2.0"));
        assert!(parse_version("v3.12.2-beta.2") > parse_version("3.12.2-beta.1"));
        assert!(parse_version("v3.12.2") > parse_version("v3.12.2-beta.9"));
        assert!(parse_version("v3.12.2-beta.1") > parse_version("v3.12.2-alpha.9"));
        assert_eq!(parse_version("v1.2"), parse_version("1.2.0"));
    }

    #[test]
    fn pick_release_respects_channel_and_skips_drafts() {
        let releases = vec![
            serde_json::json!({ "tag_name": "v3.12.3-beta.1", "draft": true, "prerelease": true }),
            serde_json::json!({ "tag_name": "v3.12.2-beta.3", "draft": false, "prerelease": true }),
            serde_json::json!({ "tag_name": "v3.12.2-beta.1", "draft": false, "prerelease": true }),
            serde_json::json!({ "tag_name": "v3.12.1", "draft": false, "prerelease": false }),
        ];
        assert_eq!(super::pick_release(&releases, "stable").unwrap()["tag_name"], "v3.12.1");
        assert_eq!(super::pick_release(&releases, "beta").unwrap()["tag_name"], "v3.12.2-beta.3");
    }

    #[test]
    fn parse_release_items_sorts_and_labels_prereleases() {
        let releases = vec![
            serde_json::json!({ "tag_name": "v3.13.0-beta.2", "name": "Glimpse 3.13.0-beta.2", "draft": false, "prerelease": true, "body": "fix" }),
            serde_json::json!({ "tag_name": "v3.13.0-beta.9", "draft": true, "prerelease": true }),
            serde_json::json!({ "tag_name": "v3.12.1", "name": "3.12.1", "draft": false, "prerelease": false, "body": "stable" }),
        ];
        let beta = super::parse_release_items(&releases, "beta", "3.13.0-beta.1");
        assert_eq!(beta.len(), 2);
        assert_eq!(beta[0].version, "3.13.0-beta.2");
        assert!(beta[0].is_prerelease && beta[0].newer);
        assert!(!beta[1].is_prerelease && !beta[1].newer);

        let stable = super::parse_release_items(&releases, "stable", "3.12.1");
        assert_eq!(stable.len(), 1);
        assert!(stable[0].is_current);
    }
}
