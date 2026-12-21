//! High-risk confirmation & privacy-window blacklist gate for desktop control.

use super::protocol::{ActionPrimitive, PlannerDecision};
use crate::engine::command_guard;
use crate::win::ui_text::UiElementNode;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RiskVerdict {
    Allow,
    RequireApproval(String),
    BlockPrivacy(String),
}

const SENSITIVE_PROCESSES: &[&str] = &[
    "keepass",
    "1password",
    "bitwarden",
    "lastpass",
    "enpass",
    "dashlane",
];

const SENSITIVE_TITLE_KEYWORDS: &[&str] = &[
    "密码",
    "password",
    "passcode",
    "支付",
    "付款",
    "收银台",
    "确认转账",
    "网银",
    "checkout",
    "credit card",
    "authenticator",
    "私密",
];

const TERMINAL_PROCESSES: &[&str] = &[
    "powershell.exe",
    "pwsh.exe",
    "cmd.exe",
    "windowsterminal.exe",
    "wt.exe",
    "bash.exe",
];

const HIGH_RISK_UI_KEYWORDS: &[&str] = &[
    "删除",
    "永久删除",
    "卸载",
    "清空",
    "发送",
    "立即发送",
    "确认付款",
    "付款",
    "转账",
    "格式化",
    "delete",
    "remove",
    "send",
    "pay now",
];

pub fn inspect_action_risk(
    decision: &PlannerDecision,
    process_name: &str,
    window_title: &str,
    blacklist_processes: &[String],
    blacklist_keywords: &[String],
    elements: &[UiElementNode],
    workspace: &Path,
) -> RiskVerdict {
    let proc_lower = process_name.trim().to_ascii_lowercase();
    let title_lower = window_title.trim().to_lowercase();

    for bp in blacklist_processes {
        let bpl = bp.trim().to_ascii_lowercase();
        if !bpl.is_empty() && proc_lower.contains(&bpl) {
            return RiskVerdict::BlockPrivacy(format!("隐私黑名单进程「{process_name}」禁止操控"));
        }
    }
    for bk in blacklist_keywords {
        let bkl = bk.trim().to_lowercase();
        if !bkl.is_empty() && title_lower.contains(&bkl) {
            return RiskVerdict::BlockPrivacy(format!("命中隐私标题关键词「{bk}」，已拒绝操控"));
        }
    }
    if SENSITIVE_PROCESSES.iter().any(|p| proc_lower.contains(p)) {
        return RiskVerdict::BlockPrivacy(format!("检测到密码管理器「{process_name}」，禁止自动操控"));
    }
    if SENSITIVE_TITLE_KEYWORDS.iter().any(|kw| title_lower.contains(kw)) {
        return RiskVerdict::BlockPrivacy(format!("检测到敏感窗口「{window_title}」，已拒绝自动操控"));
    }

    let in_terminal = TERMINAL_PROCESSES.iter().any(|p| proc_lower == *p)
        || title_lower.contains("powershell")
        || title_lower.contains("command prompt")
        || title_lower.contains("管理员:");

    match &decision.primitive {
        ActionPrimitive::Type { text } => {
            if in_terminal {
                if let Some(reason) = command_guard::review(text, workspace, workspace) {
                    return RiskVerdict::RequireApproval(format!("高危终端命令：{reason}"));
                }
                return RiskVerdict::RequireApproval("向终端输入指令前需要你确认".to_string());
            }
            let tl = text.to_lowercase();
            if ["rm ", "del ", "remove-item", "format "].iter().any(|w| tl.contains(w)) {
                return RiskVerdict::RequireApproval("文本包含删除或破坏性命令，需要确认".to_string());
            }
        }
        ActionPrimitive::KeyCombo { keys } => {
            let joined = keys.iter().map(|k| k.to_ascii_lowercase()).collect::<Vec<_>>().join("+");
            if joined.contains("delete") || joined.contains("del") {
                return RiskVerdict::RequireApproval("涉及删除快捷键操作，需要确认".to_string());
            }
            if (joined == "ctrl+enter" || joined == "enter") && looks_like_messaging_window(&title_lower) {
                return RiskVerdict::RequireApproval("在聊天/邮件窗口发送外部消息前需要确认".to_string());
            }
        }
        ActionPrimitive::Click { x, y, .. } | ActionPrimitive::DoubleClick { x, y } => {
            if in_terminal {
                return RiskVerdict::RequireApproval("点击终端窗口需要你确认".to_string());
            }
            if let Some(label) = &decision.target_label {
                let ll = label.to_lowercase();
                if HIGH_RISK_UI_KEYWORDS.iter().any(|k| ll.contains(k)) {
                    return RiskVerdict::RequireApproval(format!("高风险按钮「{label}」需要你确认"));
                }
            }
            for node in elements {
                let [nx, ny, nw, nh] = node.bounding_box;
                if *x >= nx && *x <= nx + nw && *y >= ny && *y <= ny + nh {
                    let nl = node.name.to_lowercase();
                    if HIGH_RISK_UI_KEYWORDS.iter().any(|k| nl.contains(k)) {
                        return RiskVerdict::RequireApproval(format!(
                            "目标控件「{}」涉及高危操作，需要你确认",
                            node.name
                        ));
                    }
                }
            }
        }
        _ => {}
    }

    RiskVerdict::Allow
}

fn looks_like_messaging_window(title_lower: &str) -> bool {
    ["微信", "wechat", "qq", "slack", "discord", "teams", "邮件", "mail", "outlook", "telegram"]
        .iter()
        .any(|k| title_lower.contains(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(label: &str) -> PlannerDecision {
        PlannerDecision {
            thought: String::new(),
            primitive: ActionPrimitive::Click {
                x: 50,
                y: 50,
                button: "left".to_string(),
            },
            target_label: Some(label.to_string()),
            target_rect: Some([30, 30, 60, 40]),
            sequence: Vec::new(),
            normalized_coords: false,
        }
    }

    #[test]
    fn blocks_password_manager_and_payment_windows() {
        let ws = Path::new("D:\\Work");
        assert!(matches!(
            inspect_action_risk(&click("复制"), "KeePass.exe", "KeePass 密码库", &[], &[], &[], ws),
            RiskVerdict::BlockPrivacy(_)
        ));
        assert!(matches!(
            inspect_action_risk(&click("确认"), "chrome.exe", "支付宝收银台", &[], &[], &[], ws),
            RiskVerdict::BlockPrivacy(_)
        ));
    }

    #[test]
    fn requires_approval_for_delete_terminal_and_external_send() {
        let ws = Path::new("D:\\Work");
        assert!(matches!(
            inspect_action_risk(&click("永久删除"), "explorer.exe", "Documents", &[], &[], &[], ws),
            RiskVerdict::RequireApproval(_)
        ));
        let type_cmd = PlannerDecision {
            thought: String::new(),
            primitive: ActionPrimitive::Type {
                text: "Remove-Item -Recurse build".to_string(),
            },
            target_label: None,
            target_rect: None,
            sequence: Vec::new(),
            normalized_coords: false,
        };
        assert!(matches!(
            inspect_action_risk(&type_cmd, "pwsh.exe", "PowerShell", &[], &[], &[], ws),
            RiskVerdict::RequireApproval(_)
        ));
        let send_msg = PlannerDecision {
            thought: String::new(),
            primitive: ActionPrimitive::KeyCombo {
                keys: vec!["Ctrl".into(), "Enter".into()],
            },
            target_label: None,
            target_rect: None,
            sequence: Vec::new(),
            normalized_coords: false,
        };
        assert!(matches!(
            inspect_action_risk(&send_msg, "WeChat.exe", "微信", &[], &[], &[], ws),
            RiskVerdict::RequireApproval(_)
        ));
    }
}
