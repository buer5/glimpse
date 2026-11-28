use crate::storage::memory::{upsert_memory, UpsertMemoryInput};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

#[cfg(windows)]
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{HANDLE, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
        },
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ActionKind {
    CopyToClipboard,
    OpenUrl,
    SaveMemory,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionProposal {
    pub id: String,
    pub kind: ActionKind,
    pub label: String,
    pub payload: String,
    pub expires_at: i64,
}

pub fn validate_http_url(url: &str) -> Result<&str, String> {
    let trimmed = url.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        Ok(trimmed)
    } else {
        Err("仅允许打开 http:// 或 https:// 链接".to_string())
    }
}

/// Parses an optional `ACTION:<kind>|<label>|<payload>` line from model output and strips it from the body.
pub fn parse_action_line(text: &str) -> (Option<(ActionKind, String, String)>, String) {
    let mut kept_lines = Vec::new();
    let mut parsed: Option<(ActionKind, String, String)> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if parsed.is_none() {
            if let Some(rest) = trimmed.strip_prefix("ACTION:") {
                let parts: Vec<&str> = rest.splitn(3, '|').collect();
                if parts.len() == 3 {
                    let kind = match parts[0].trim() {
                        "copy" => Some(ActionKind::CopyToClipboard),
                        "open_url" => Some(ActionKind::OpenUrl),
                        "save_memory" => Some(ActionKind::SaveMemory),
                        _ => None,
                    };
                    if let Some(k) = kind {
                        let label = parts[1].trim().chars().take(16).collect::<String>();
                        let payload = parts[2].trim().to_string();
                        if !label.is_empty() && !payload.is_empty() {
                            parsed = Some((k, label, payload));
                            continue;
                        }
                    }
                }
            }
        }
        kept_lines.push(line);
    }

    (parsed, kept_lines.join("\n").trim().to_string())
}

pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    #[cfg(windows)]
    unsafe {
        let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let byte_len = utf16.len() * std::mem::size_of::<u16>();

        if OpenClipboard(HWND::default()).is_err() {
            return Err("无法打开系统剪贴板".to_string());
        }
        let _ = EmptyClipboard();

        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return Err("剪贴板内存分配失败".to_string());
        };

        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return Err("剪贴板内存锁定失败".to_string());
        }
        std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
        let _ = GlobalUnlock(hmem);

        const CF_UNICODETEXT_U32: u32 = 13;
        let res = SetClipboardData(CF_UNICODETEXT_U32, HANDLE(hmem.0));
        let _ = CloseClipboard();
        if res.is_err() {
            return Err("写入剪贴板失败".to_string());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        Ok(())
    }
}

pub fn open_url_safe(url: &str) -> Result<(), String> {
    let valid = validate_http_url(url)?;
    #[cfg(windows)]
    unsafe {
        let wide_url: Vec<u16> = valid.encode_utf16().chain(std::iter::once(0)).collect();
        let wide_open: Vec<u16> = "open\0".encode_utf16().collect();
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(wide_open.as_ptr()),
            PCWSTR(wide_url.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        if (res.0 as isize) <= 32 {
            return Err("打开浏览器链接失败".to_string());
        }
    }
    Ok(())
}

pub fn execute_proposal(conn: &Connection, proposal: &ActionProposal) -> Result<String, String> {
    match proposal.kind {
        ActionKind::CopyToClipboard => {
            copy_text_to_clipboard(&proposal.payload)?;
            Ok("已写入剪贴板".to_string())
        }
        ActionKind::OpenUrl => {
            open_url_safe(&proposal.payload)?;
            Ok("已打开链接".to_string())
        }
        ActionKind::SaveMemory => {
            upsert_memory(
                conn,
                UpsertMemoryInput {
                    id: None,
                    category: "偏好".to_string(),
                    scene: "主动提议".to_string(),
                    content: proposal.payload.clone(),
                },
            )?;
            Ok("已存入记忆本".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_strips_action_line() {
        let raw = "建议检查 Cargo.toml 依赖版本。\nACTION:copy|复制命令|cargo update -p serde";
        let (act, body) = parse_action_line(raw);
        assert_eq!(body, "建议检查 Cargo.toml 依赖版本。");
        let (kind, label, payload) = act.unwrap();
        assert_eq!(kind, ActionKind::CopyToClipboard);
        assert_eq!(label, "复制命令");
        assert_eq!(payload, "cargo update -p serde");
    }

    #[test]
    fn validates_only_http_urls() {
        assert!(validate_http_url("https://docs.rs/tauri").is_ok());
        assert!(validate_http_url("http://localhost:1420").is_ok());
        assert!(validate_http_url("file:///C:/Windows/System32/cmd.exe").is_err());
        assert!(validate_http_url("javascript:alert(1)").is_err());
    }
}
