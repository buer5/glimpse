//! High-risk confirmation & privacy-window blacklist gate for desktop control.

use super::protocol::ActionPrimitive;
use crate::engine::command_guard;
use std::path::Path;

const SENSITIVE_PROCESSES: &[&str] = &[
    "keepass",
    "1password",
    "bitwarden",
    "lastpass",
    "enpass",
    "dashlane",
];

/// The lock screen and the prompt for administrator rights.
const LOCK_PROCESSES: &[&str] = &["lockapp.exe", "logonui.exe", "consent.exe"];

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
    "支付",
    "购买",
    "下单",
    "提交订单",
    "转账",
    "格式化",
    "delete",
    "remove",
    "send",
    "pay now",
    "buy now",
    "place order",
    "submit order",
];

/// Windows that come up for a moment and are dealt with by the user: a password manager, the lock screen, Windows asking
/// for rights.
pub fn is_their_turn(process: &str) -> bool {
    let process = process.trim().to_ascii_lowercase();
    SENSITIVE_PROCESSES.iter().any(|p| process.contains(p)) || LOCK_PROCESSES.contains(&process.as_str())
}

/// Why a window is left alone altogether, its picture included: the user's own list, password managers, payment pages.
pub fn private_window(process: &str, title: &str, blocked_processes: &[String], blocked_keywords: &[String]) -> Option<String> {
    let proc_lower = process.trim().to_ascii_lowercase();
    let title_lower = title.trim().to_lowercase();
    let on_list = |list: &[String], text: &str| {
        list.iter().map(|w| w.trim().to_lowercase()).any(|w| !w.is_empty() && text.contains(&w))
    };
    if on_list(blocked_processes, &proc_lower) || on_list(blocked_keywords, &title_lower) {
        return Some(format!("「{title}」在你的隐私名单里，没有操作"));
    }
    if is_their_turn(process) {
        return Some(format!("前面是密码或系统验证窗口（{process}），要你自己来"));
    }
    SENSITIVE_TITLE_KEYWORDS
        .iter()
        .any(|kw| title_lower.contains(kw))
        .then(|| format!("「{title}」涉及密码或付款，要你自己来"))
}

/// Whether an action in this window needs the user's yes first, and why.
pub fn needs_consent(action: &ActionPrimitive, label: Option<&str>, process: &str, title: &str, workspace: &Path) -> Option<String> {
    let proc_lower = process.trim().to_ascii_lowercase();
    let title_lower = title.trim().to_lowercase();
    let in_terminal = TERMINAL_PROCESSES.iter().any(|p| proc_lower == *p)
        || ["powershell", "command prompt", "管理员:"].iter().any(|w| title_lower.contains(w));
    match action {
        ActionPrimitive::Type { text } if in_terminal => Some(match command_guard::review(text, workspace, workspace) {
            Some(reason) => format!("高危终端命令：{reason}"),
            None => "要在终端里输入命令".to_string(),
        }),
        ActionPrimitive::Type { text } => {
            let tl = text.to_lowercase();
            ["rm ", "del ", "remove-item", "format "].iter().any(|w| tl.contains(w)).then(|| "文字里有删除命令".to_string())
        }
        ActionPrimitive::KeyCombo { keys } => {
            let has = |k: &str| keys.iter().any(|x| x.eq_ignore_ascii_case(k));
            if has("delete") || has("del") {
                return Some("会删除选中的内容".to_string());
            }
            if in_terminal && (has("v") || has("insert")) {
                return Some("要在终端里粘贴".to_string());
            }
            ((has("enter") || has("return")) && looks_like_messaging_window(&title_lower)).then(|| "会把消息发出去".to_string())
        }
        ActionPrimitive::Click { .. } | ActionPrimitive::DoubleClick { .. } => {
            let label = label?.to_lowercase();
            // The name of a button is short; the words inside a longer one, such as a mail in a list, are not what it does.
            let named = label.chars().count() <= 16 && HIGH_RISK_UI_KEYWORDS.iter().any(|k| label.contains(k));
            named.then(|| "点下去可能收不回来".to_string())
        }
        _ => None,
    }
}

fn looks_like_messaging_window(title_lower: &str) -> bool {
    ["微信", "wechat", "qq", "slack", "discord", "teams", "邮件", "mail", "outlook", "telegram"]
        .iter()
        .any(|k| title_lower.contains(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_payment_and_listed_windows_are_left_alone() {
        let private = |process: &str, title: &str| private_window(process, title, &["wechat".into()], &["体检".into()]).is_some();
        assert!(private("KeePass.exe", "KeePass"));
        assert!(private("chrome.exe", "支付宝收银台"));
        assert!(private("LockApp.exe", "Windows 默认锁屏界面"));
        assert!(private("WeChat.exe", "微信"));
        assert!(private("notepad.exe", "体检报告.txt"));
        assert!(!private("notepad.exe", "周报.txt"));
        assert!(is_their_turn("consent.exe") && is_their_turn("Bitwarden.exe") && !is_their_turn("WeChat.exe"));
    }

    #[test]
    fn deleting_sending_and_terminals_need_a_yes() {
        let asks = |action: &ActionPrimitive, label: Option<&str>, process: &str, title: &str| {
            needs_consent(action, label, process, title, Path::new("D:\\Work")).is_some()
        };
        let click = ActionPrimitive::Click { x: 50, y: 50, button: "left".into() };
        assert!(asks(&click, Some("永久删除"), "explorer.exe", "Documents"));
        assert!(asks(&click, Some("提交订单"), "chrome.exe", "购物车"));
        assert!(!asks(&click, Some("保存"), "notepad.exe", "周报.txt"));
        assert!(!asks(&click, Some("小王 昨天 你把那个文件发送给我看看，不急的，下周也行"), "chrome.exe", "收件箱"));
        let words = |s: &str| ActionPrimitive::Type { text: s.into() };
        assert!(asks(&words("dir"), None, "pwsh.exe", "PowerShell"));
        assert!(!asks(&words("周报"), None, "notepad.exe", "周报.txt"));
        let key = |keys: &[&str]| ActionPrimitive::KeyCombo { keys: keys.iter().map(|k| k.to_string()).collect() };
        assert!(asks(&key(&["Ctrl", "Enter"]), None, "WeChat.exe", "微信"));
        assert!(asks(&key(&["shift", "delete"]), None, "explorer.exe", "Documents"));
        assert!(!asks(&key(&["enter"]), None, "chrome.exe", "搜索"));
    }
}
