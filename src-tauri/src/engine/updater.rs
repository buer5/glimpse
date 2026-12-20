//! Update check against the project's GitHub Releases. Only the public release list is read;
//! nothing about the user is sent.
use crate::state::show_hook_phrase;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};

const RELEASES_API: &str = "https://api.github.com/repos/buer5/glimpse/releases/latest";
/// Installers are only taken from this repository's release downloads.
const ASSET_PREFIX: &str = "https://github.com/buer5/glimpse/releases/download/";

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

pub async fn check(app: &AppHandle) -> Result<UpdateInfo, String> {
    let current = app.package_info().version.to_string();
    let resp = client(20)
        .get(RELEASES_API)
        .header("User-Agent", "Glimpse-updater")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("连不上 GitHub：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub 返回 {}", resp.status()));
    }
    let release: Value = resp.json().await.map_err(|e| format!("读取版本信息失败：{e}"))?;
    let latest = release["tag_name"].as_str().unwrap_or_default().trim_start_matches(['v', 'V']).to_string();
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
    })
}

/// Downloads the installer into `~/.glimpse/updates`, starts it and quits, so the installer can
/// replace the running program.
pub async fn install(app: &AppHandle, url: &str) -> Result<(), String> {
    if !url.starts_with(ASSET_PREFIX) || !url.ends_with("-setup.exe") {
        return Err("安装包地址不在 Glimpse 的发布页里".into());
    }
    let name = url.rsplit('/').next().unwrap_or("Glimpse-setup.exe").to_string();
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
    // An NSIS installer starts with the PE header "MZ"; anything else is an error page.
    if bytes.len() < 1_000_000 || !bytes.starts_with(b"MZ") {
        return Err("下载到的文件不是完整的安装包，稍后再试".into());
    }
    let dir = crate::storage::config::app_data_dir().join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建下载目录失败：{e}"))?;
    let path = dir.join(&name);
    std::fs::write(&path, &bytes).map_err(|e| format!("保存安装包失败：{e}"))?;
    std::process::Command::new(&path).spawn().map_err(|e| format!("启动安装程序失败：{e}"))?;
    app.exit(0);
    Ok(())
}

/// Startup + hourly background update check: pushes `glimpse://update-available` to the panel
/// and announces each newer version on the orb once.
pub fn spawn_startup_check(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
        let mut last_notified: Option<String> = None;
        loop {
            if let Ok(info) = check(&app).await {
                if info.newer {
                    let _ = app.emit("glimpse://update-available", &info);
                    if last_notified.as_deref() != Some(info.latest.as_str()) {
                        show_hook_phrase(&app, format!("Glimpse {} 可以更新了 · 设置里一键安装", info.latest), 20);
                        last_notified = Some(info.latest);
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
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
    use super::parse_version;

    #[test]
    fn versions_compare_numerically() {
        assert!(parse_version("v0.10.0") > parse_version("0.9.3"));
        assert!(parse_version("0.2.1") > parse_version("0.2.0"));
        assert!(parse_version("v3.12.2-beta.2") > parse_version("3.12.2-beta.1"));
        assert!(parse_version("v3.12.2") > parse_version("v3.12.2-beta.9"));
        assert!(parse_version("v3.12.2-beta.1") > parse_version("v3.12.2-alpha.9"));
        assert_eq!(parse_version("v1.2"), parse_version("1.2.0"));
    }
}
