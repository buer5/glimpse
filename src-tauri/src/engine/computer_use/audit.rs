//! Desensitized local audit trail for both resident Skydive control mode and ephemeral `ComputerUse`
//! Agent tool invocations. Automatically masks passwords, secrets, and token strings before persistence.

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlAuditEntry {
    pub id: i64,
    pub run_id: String,
    /// `"control_mode"` or `"agent_tool"`
    pub source: String,
    pub session_id: Option<String>,
    pub step: u32,
    pub goal: String,
    pub action_kind: String,
    pub target_window: String,
    pub target_label: Option<String>,
    pub coordinates: Option<String>,
    pub redacted_input: Option<String>,
    /// `"local_rule"` | `"local_model"` | `"cloud_model"`
    pub router_tier: String,
    pub duration_ms: u64,
    pub outcome: String,
    pub created_at: i64,
}

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS control_audit_logs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            run_id TEXT NOT NULL,
            source TEXT NOT NULL,
            session_id TEXT,
            step INTEGER NOT NULL,
            goal TEXT NOT NULL,
            action_kind TEXT NOT NULL,
            target_window TEXT NOT NULL,
            target_label TEXT,
            coordinates TEXT,
            redacted_input TEXT,
            router_tier TEXT NOT NULL,
            duration_ms INTEGER NOT NULL,
            outcome TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_control_audit_run ON control_audit_logs(run_id, step);
        CREATE INDEX IF NOT EXISTS idx_control_audit_session ON control_audit_logs(session_id, id DESC);",
    )
    .map_err(|e| format!("Failed to initialize control_audit_logs: {e}"))
}

/// Redacts potentially sensitive typed inputs or parameters before storing audit logs.
pub fn redact_sensitive_input(
    raw: &str,
    process_name: &str,
    window_title: &str,
    is_password_focus: bool,
) -> String {
    if is_password_focus {
        return "[已脱敏密码框输入]".to_string();
    }
    let title_low = window_title.to_lowercase();
    let proc_low = process_name.to_lowercase();
    let sensitive_ctx = [
        "password",
        "passcode",
        "密码",
        "支付",
        "付款",
        "1password",
        "bitwarden",
        "keepass",
        "login",
        "登录",
    ]
    .iter()
    .any(|kw| title_low.contains(kw) || proc_low.contains(kw));
    if sensitive_ctx {
        return "[已脱敏敏感窗口输入]".to_string();
    }

    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("sk-")
        || low.starts_with("ghp_")
        || low.starts_with("github_pat_")
        || low.starts_with("bearer ")
        || low.starts_with("aiza")
    {
        return "[已脱敏密钥/令牌]".to_string();
    }
    // Redact long numeric sequences (e.g. bank card / 2FA recovery codes >= 10 digits)
    let digit_run = trimmed
        .chars()
        .filter(|c| c.is_ascii_digit())
        .count();
    if digit_run >= 12 && digit_run == trimmed.chars().filter(|c| !c.is_whitespace() && *c != '-').count() {
        return "[已脱敏长数字凭据]".to_string();
    }
    trimmed.chars().take(120).collect()
}

#[allow(clippy::too_many_arguments)]
pub fn record_entry(
    conn: &Connection,
    run_id: &str,
    source: &str,
    session_id: Option<&str>,
    step: u32,
    goal: &str,
    action_kind: &str,
    target_window: &str,
    target_label: Option<&str>,
    coordinates: Option<&str>,
    redacted_input: Option<&str>,
    router_tier: &str,
    duration_ms: u64,
    outcome: &str,
) -> Result<(), String> {
    let now = chrono::Utc::now().timestamp();
    conn.execute(
        "INSERT INTO control_audit_logs (
            run_id, source, session_id, step, goal, action_kind, target_window,
            target_label, coordinates, redacted_input, router_tier, duration_ms, outcome, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            run_id,
            source,
            session_id,
            step as i64,
            goal,
            action_kind,
            target_window,
            target_label,
            coordinates,
            redacted_input,
            router_tier,
            duration_ms as i64,
            outcome,
            now
        ],
    )
    .map_err(|e| format!("Failed to write control audit log: {e}"))?;
    Ok(())
}

pub fn list_entries(
    conn: &Connection,
    run_id: Option<&str>,
    session_id: Option<&str>,
    limit: usize,
) -> Result<Vec<ControlAuditEntry>, String> {
    let lim = limit.clamp(1, 200) as i64;
    let (sql, arg): (&str, Option<&str>) = if let Some(rid) = run_id.filter(|s| !s.trim().is_empty()) {
        (
            "SELECT id, run_id, source, session_id, step, goal, action_kind, target_window,
                    target_label, coordinates, redacted_input, router_tier, duration_ms, outcome, created_at
             FROM control_audit_logs WHERE run_id = ?1 ORDER BY step ASC, id ASC LIMIT ?2",
            Some(rid),
        )
    } else if let Some(sid) = session_id.filter(|s| !s.trim().is_empty()) {
        (
            "SELECT id, run_id, source, session_id, step, goal, action_kind, target_window,
                    target_label, coordinates, redacted_input, router_tier, duration_ms, outcome, created_at
             FROM control_audit_logs WHERE session_id = ?1 ORDER BY id DESC LIMIT ?2",
            Some(sid),
        )
    } else {
        (
            "SELECT id, run_id, source, session_id, step, goal, action_kind, target_window,
                    target_label, coordinates, redacted_input, router_tier, duration_ms, outcome, created_at
             FROM control_audit_logs ORDER BY id DESC LIMIT ?1",
            None,
        )
    };

    let row_mapper = |r: &rusqlite::Row<'_>| {
        Ok(ControlAuditEntry {
            id: r.get(0)?,
            run_id: r.get(1)?,
            source: r.get(2)?,
            session_id: r.get(3)?,
            step: r.get::<_, i64>(4)? as u32,
            goal: r.get(5)?,
            action_kind: r.get(6)?,
            target_window: r.get(7)?,
            target_label: r.get(8)?,
            coordinates: r.get(9)?,
            redacted_input: r.get(10)?,
            router_tier: r.get(11)?,
            duration_ms: r.get::<_, i64>(12)? as u64,
            outcome: r.get(13)?,
            created_at: r.get(14)?,
        })
    };

    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    if let Some(val) = arg {
        let rows = stmt
            .query_map(params![val, lim], row_mapper)
            .map_err(|e| e.to_string())?;
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
    } else {
        let rows = stmt.query_map(params![lim], row_mapper).map_err(|e| e.to_string())?;
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_password_tokens_and_cards() {
        assert_eq!(
            redact_sensitive_input("my-secret", "chrome.exe", "Github", true),
            "[已脱敏密码框输入]"
        );
        assert_eq!(
            redact_sensitive_input("hunter2", "1Password.exe", "Vault", false),
            "[已脱敏敏感窗口输入]"
        );
        assert_eq!(
            redact_sensitive_input("sk-proj-abc1234567890", "notepad.exe", "Notes", false),
            "[已脱敏密钥/令牌]"
        );
        assert_eq!(
            redact_sensitive_input("6222021234567890", "notepad.exe", "Notes", false),
            "[已脱敏长数字凭据]"
        );
        assert_eq!(
            redact_sensitive_input("搜索 Rust 文档", "msedge.exe", "Bing", false),
            "搜索 Rust 文档"
        );
    }

    #[test]
    fn audit_roundtrip_records_and_queries() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        record_entry(
            &conn,
            "run-1",
            "agent_tool",
            Some("sess-9"),
            1,
            "打开设置",
            "click",
            "Settings",
            Some("保存"),
            Some("120,240"),
            None,
            "local_rule",
            45,
            "成功",
        )
        .unwrap();
        let rows = list_entries(&conn, Some("run-1"), None, 20).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].router_tier, "local_rule");
        assert_eq!(rows[0].target_label.as_deref(), Some("保存"));
    }
}
