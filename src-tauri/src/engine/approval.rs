use crate::storage::memory::{upsert_memory, UpsertMemoryInput};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

#[cfg(windows)]
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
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

pub fn execute_proposal(app: &tauri::AppHandle, conn: &Connection, proposal: &ActionProposal) -> Result<String, String> {
    match proposal.kind {
        ActionKind::CopyToClipboard => {
            copy_text_to_clipboard(&proposal.payload)?;
            Ok("已写入剪贴板".to_string())
        }
        ActionKind::OpenUrl => {
            crate::engine::browser::open_later(app, validate_http_url(&proposal.payload)?)?;
            Ok("已在内置浏览器打开".to_string())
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

use crate::engine::agent_tools::AgentMode;
use crate::engine::assistant::Call;
use crate::storage::config::{CrudAction, DomainPermissionsMatrix, PermDecision, PermissionDomain};
use tauri::Manager;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DomainCheck {
    pub domain: PermissionDomain,
    pub action: CrudAction,
    pub decision: PermDecision,
    /// Refused by the Bot's own ceiling, not by the settings.
    pub bot_limit: bool,
}

impl DomainCheck {
    /// Why it was refused, for the tool card and the model.
    pub fn deny_message(&self) -> String {
        let action = match self.action {
            CrudAction::Read => "读取",
            CrudAction::Create => "添加",
            CrudAction::Update => "编辑",
            CrudAction::Delete => "删除",
        };
        let domain = self.domain.display_name();
        if self.bot_limit {
            format!("这个 Bot 的权限上限不允许「{domain}」的{action}操作，要放开得改它的设定。")
        } else {
            format!("用户已在设置中禁止「{domain}」的{action}操作，无法继续执行。")
        }
    }
}

fn calendar_domain_for_source(source: &str) -> PermissionDomain {
    match source.trim().to_ascii_lowercase().as_str() {
        "google" => PermissionDomain::CalendarGoogle,
        "outlook" => PermissionDomain::CalendarOutlook,
        "icloud" => PermissionDomain::CalendarIcloud,
        _ => PermissionDomain::CalendarLocal,
    }
}

fn todo_domain_for_source(source: &str) -> PermissionDomain {
    match source.trim().to_ascii_lowercase().as_str() {
        "google" => PermissionDomain::TodoGoogle,
        "outlook" => PermissionDomain::TodoOutlook,
        "icloud" => PermissionDomain::TodoIcloud,
        _ => PermissionDomain::TodoLocal,
    }
}

/// Maps non-file/non-command assistant calls into `(PermissionDomain, CrudAction)`.
/// Returns `None` for filesystem/command tools (which stay exclusively on `AgentMode`)
/// or general utility tools not in the domain CRUD matrix.
pub fn classify_assistant_call(
    call: &Call,
    default_cal_source: &str,
    default_todo_source: &str,
) -> Option<(PermissionDomain, CrudAction)> {
    match (call.tool, call.action()) {
        ("Agenda", _) => {
            let src = call.str("source").unwrap_or("local");
            Some((calendar_domain_for_source(src), CrudAction::Read))
        }
        ("Calendar", action) => {
            let src = call.str("source").unwrap_or(default_cal_source);
            let dom = calendar_domain_for_source(src);
            let act = match action {
                "list" => CrudAction::Read,
                "add" => CrudAction::Create,
                "update" => CrudAction::Update,
                "delete" => CrudAction::Delete,
                _ => return None,
            };
            Some((dom, act))
        }
        ("Todo", action) => {
            let src = call.str("source").unwrap_or(default_todo_source);
            let dom = todo_domain_for_source(src);
            let act = match action {
                "list" => CrudAction::Read,
                "add" => CrudAction::Create,
                "update" | "done" | "reopen" => CrudAction::Update,
                "delete" => CrudAction::Delete,
                _ => return None,
            };
            Some((dom, act))
        }
        ("Remind", action) => {
            let act = match action {
                "list" => CrudAction::Read,
                "add" => CrudAction::Create,
                "cancel" => CrudAction::Delete,
                _ => return None,
            };
            Some((PermissionDomain::TodoLocal, act))
        }
        ("Life", action) => {
            let act = match action {
                "overview" => CrudAction::Read,
                "add_habit" | "checkin" | "add_countdown" => CrudAction::Create,
                "delete_habit" | "delete_countdown" => CrudAction::Delete,
                _ => return None,
            };
            Some((PermissionDomain::Life, act))
        }
        ("Memory", action) => {
            let act = match action {
                "search" => CrudAction::Read,
                "save" => CrudAction::Create,
                "forget" => CrudAction::Delete,
                _ => return None,
            };
            Some((PermissionDomain::Memory, act))
        }
        ("Knowledge", action) => {
            let act = match action {
                "search" | "read" => CrudAction::Read,
                "clip" | "add" => CrudAction::Create,
                "update" => CrudAction::Update,
                "delete" => CrudAction::Delete,
                _ => return None,
            };
            Some((PermissionDomain::Knowledge, act))
        }
        ("Routine", action) => {
            let act = match action {
                "list" => CrudAction::Read,
                "add" => CrudAction::Create,
                "update" | "pause" | "resume" => CrudAction::Update,
                "delete" => CrudAction::Delete,
                _ => return None,
            };
            Some((PermissionDomain::Routines, act))
        }
        ("Browser", action) => {
            let act = match action {
                "open" | "read" | "scroll" | "back" | "find" | "wait" | "screenshot" => CrudAction::Read,
                "tabs" => match call.str("op").unwrap_or("list") {
                    "close" => CrudAction::Delete,
                    "new" => CrudAction::Create,
                    _ => CrudAction::Read,
                },
                "click" | "type" => CrudAction::Create,
                "download" | "clip" => CrudAction::Update,
                _ => return None,
            };
            Some((PermissionDomain::Browser, act))
        }
        _ => None,
    }
}

/// Upper bound imposed by a Bot's configured `AgentMode` on domain CRUD actions.
pub fn bot_ceiling(mode: AgentMode, action: CrudAction) -> PermDecision {
    match mode {
        AgentMode::Plan | AgentMode::ReadOnly => match action {
            CrudAction::Read => PermDecision::Allow,
            CrudAction::Create | CrudAction::Update | CrudAction::Delete => PermDecision::Deny,
        },
        AgentMode::Default => match action {
            CrudAction::Read => PermDecision::Allow,
            CrudAction::Create | CrudAction::Update | CrudAction::Delete => PermDecision::Ask,
        },
        AgentMode::Auto | AgentMode::Turbo => PermDecision::Allow,
    }
}

/// Computes the effective permission by intersecting the global matrix rule with an optional
/// Bot ceiling (`Deny` > `Ask` > `Allow`).
pub fn resolve_domain_permission(
    matrix: &DomainPermissionsMatrix,
    domain: PermissionDomain,
    action: CrudAction,
    bot_mode: Option<AgentMode>,
) -> PermDecision {
    let global = matrix.get(domain, action);
    match bot_mode {
        Some(mode) => PermDecision::stricter(global, bot_ceiling(mode, action)),
        None => global,
    }
}

/// Resolves the Bot `AgentMode` attached to `session_id`, if any.
pub fn session_bot_mode(conn: &Connection, session_id: Option<&str>) -> Option<AgentMode> {
    let sid = session_id?.trim();
    if sid.is_empty() {
        return None;
    }
    let bot_id: Option<String> = conn
        .query_row("SELECT bot_id FROM sessions WHERE id = ?1", [sid], |r| r.get(0))
        .ok()
        .flatten();
    let bot_id = bot_id?;
    crate::storage::bots::get(conn, &bot_id).ok().map(|b| b.mode)
}

/// Enforces the domain tri-state permission matrix (with optional Bot intersection)
/// for an assistant tool call.
pub fn check_domain_permission(
    app: &tauri::AppHandle,
    session_id: Option<&str>,
    call: &Call,
) -> Option<DomainCheck> {
    let st = app.state::<crate::state::AppState>();
    let (matrix, default_cal, default_todo) = {
        let rt = st.runtime.lock().unwrap();
        (
            rt.config.domain_permissions.clone(),
            rt.config.default_calendar_source.clone(),
            rt.config.default_todo_source.clone(),
        )
    };
    let (domain, action) = classify_assistant_call(call, &default_cal, &default_todo)?;
    let bot_mode = {
        let conn = st.db.lock().unwrap();
        session_bot_mode(&conn, session_id)
    };
    let decision = resolve_domain_permission(&matrix, domain, action, bot_mode);
    Some(DomainCheck {
        domain,
        action,
        decision,
        bot_limit: decision == PermDecision::Deny && matrix.get(domain, action) != PermDecision::Deny,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

    #[test]
    fn a_refusal_names_who_set_the_limit() {
        let refused = |bot_limit| {
            DomainCheck { domain: PermissionDomain::Browser, action: CrudAction::Create, decision: PermDecision::Deny, bot_limit }.deny_message()
        };
        assert!(refused(true).starts_with("这个 Bot 的权限上限"));
        assert!(refused(false).starts_with("用户已在设置中禁止"));
    }

    #[test]
    fn domain_permission_matrix_and_bot_intersection() {
        let mut matrix = DomainPermissionsMatrix::default_policy();
        matrix.set(PermissionDomain::CalendarGoogle, CrudAction::Read, PermDecision::Allow);
        matrix.set(PermissionDomain::CalendarGoogle, CrudAction::Create, PermDecision::Allow);
        matrix.set(PermissionDomain::CalendarGoogle, CrudAction::Update, PermDecision::Ask);
        matrix.set(PermissionDomain::CalendarGoogle, CrudAction::Delete, PermDecision::Deny);

        // User / non-bot session follows global rules strictly
        assert_eq!(
            resolve_domain_permission(&matrix, PermissionDomain::CalendarGoogle, CrudAction::Read, None),
            PermDecision::Allow
        );
        assert_eq!(
            resolve_domain_permission(&matrix, PermissionDomain::CalendarGoogle, CrudAction::Create, None),
            PermDecision::Allow
        );
        assert_eq!(
            resolve_domain_permission(&matrix, PermissionDomain::CalendarGoogle, CrudAction::Update, None),
            PermDecision::Ask
        );
        assert_eq!(
            resolve_domain_permission(&matrix, PermissionDomain::CalendarGoogle, CrudAction::Delete, None),
            PermDecision::Deny
        );

        // ReadOnly bot blocks Create/Update/Delete even if global says Allow
        assert_eq!(
            resolve_domain_permission(
                &matrix,
                PermissionDomain::CalendarGoogle,
                CrudAction::Read,
                Some(AgentMode::ReadOnly)
            ),
            PermDecision::Allow
        );
        assert_eq!(
            resolve_domain_permission(
                &matrix,
                PermissionDomain::CalendarGoogle,
                CrudAction::Create,
                Some(AgentMode::ReadOnly)
            ),
            PermDecision::Deny
        );

        // Default bot narrows Create=Allow down to Ask, keeps Delete=Deny as Deny
        assert_eq!(
            resolve_domain_permission(
                &matrix,
                PermissionDomain::CalendarGoogle,
                CrudAction::Create,
                Some(AgentMode::Default)
            ),
            PermDecision::Ask
        );
        assert_eq!(
            resolve_domain_permission(
                &matrix,
                PermissionDomain::CalendarGoogle,
                CrudAction::Delete,
                Some(AgentMode::Default)
            ),
            PermDecision::Deny
        );

        // Global Read=Deny cannot be relaxed by Auto/Turbo bot
        matrix.set(PermissionDomain::TodoLocal, CrudAction::Read, PermDecision::Deny);
        assert_eq!(
            resolve_domain_permission(
                &matrix,
                PermissionDomain::TodoLocal,
                CrudAction::Read,
                Some(AgentMode::Turbo)
            ),
            PermDecision::Deny
        );
    }

    #[test]
    fn classifies_calendar_and_todo_by_source_or_default() {
        let call = Call {
            tool: "Calendar",
            args: json!({"action": "delete", "source": "icloud", "id": "1"}),
        };
        assert_eq!(
            classify_assistant_call(&call, "local", "local"),
            Some((PermissionDomain::CalendarIcloud, CrudAction::Delete))
        );

        let todo_default = Call {
            tool: "Todo",
            args: json!({"action": "add", "title": "sync test"}),
        };
        assert_eq!(
            classify_assistant_call(&todo_default, "local", "outlook"),
            Some((PermissionDomain::TodoOutlook, CrudAction::Create))
        );
    }
}
