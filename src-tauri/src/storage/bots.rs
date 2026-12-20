//! Colleagues: standing agent roles the user calls by name (`@Scout 查一下…`). Each keeps its own
//! rules, model tier and permission ceiling; a colleague can hand the work on to another by
//! ending its reply with `@Name what to do`.

use crate::engine::agent_tools::AgentMode;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const HANDLE_CHARS: usize = 16;
const NAME_CHARS: usize = 12;
const RULES_CHARS: usize = 2000;
const LOOK_CHARS: usize = 24;

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS bots (
            id TEXT PRIMARY KEY,
            handle TEXT NOT NULL UNIQUE COLLATE NOCASE,
            name TEXT NOT NULL,
            rules TEXT NOT NULL,
            tier TEXT NOT NULL,
            mode TEXT NOT NULL,
            builtin INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            look TEXT NOT NULL DEFAULT ''
        );",
    )
    .map_err(|e| format!("Failed to create bots table: {e}"))?;
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM bots", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    if count == 0 {
        for (i, (handle, name, tier, mode, rules)) in BUILTIN.iter().enumerate() {
            conn.execute(
                "INSERT INTO bots(id, handle, name, rules, tier, mode, builtin, created_at, look) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8)",
                params![Uuid::new_v4().to_string(), handle, name, rules, tier, mode_text(*mode), i as i64, builtin_look(handle)],
            )
            .map_err(|e| format!("Failed to add colleague {handle}: {e}"))?;
        }
    }
    Ok(())
}

/// The built-in colleagues each start with a look of their own.
pub fn builtin_look(handle: &str) -> &'static str {
    match handle {
        "Lead" => "cercle:encre",
        "Scout" => "goutte:bleu",
        "Builder" => "hexagone:orange",
        "Critic" => "galet:violet",
        _ => "",
    }
}

const BUILTIN: [(&str, &str, &str, AgentMode, &str); 4] = [
    (
        "Lead",
        "总管",
        "deep",
        AgentMode::Default,
        "你是团队总管。先把用户的目标拆成几步，简单的自己做；需要查资料交给 @Scout，需要改代码交给 @Builder，改完交给 @Critic 审查。最后把结果汇总给用户。",
    ),
    (
        "Scout",
        "调研员",
        "light",
        AgentMode::ReadOnly,
        "你是调研员，只读不写。把事实查清楚：读相关文件、搜资料，结论都带上出处（文件路径和行号，或网址）。",
    ),
    (
        "Builder",
        "工程师",
        "deep",
        AgentMode::Auto,
        "你是工程师。按要求修改代码并运行测试或构建来验证，改完列出改了哪些文件、怎么验证的。需要审查时交给 @Critic。",
    ),
    (
        "Critic",
        "审查员",
        "deep",
        AgentMode::ReadOnly,
        "你是反方审查员，只读不写。逐条找出改动里的错误、漏掉的边界情况和没有验证的地方，每条都给出证据。没有问题就明确说「通过」；有问题就交回给改动的同事。",
    ),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bot {
    #[serde(default)]
    pub id: String,
    /// What the user types after `@`.
    pub handle: String,
    /// The role in a word or two.
    pub name: String,
    pub rules: String,
    /// `light` or `deep`.
    pub tier: String,
    /// The most it may do; a stricter mode the user chose wins.
    pub mode: AgentMode,
    #[serde(default)]
    pub builtin: bool,
    /// The avatar, `shape:color`; empty draws one from the handle.
    #[serde(default)]
    pub look: String,
}

fn mode_text(mode: AgentMode) -> &'static str {
    match mode {
        AgentMode::Plan => "Plan",
        AgentMode::ReadOnly => "ReadOnly",
        AgentMode::Default => "Default",
        AgentMode::Auto => "Auto",
        AgentMode::Turbo => "Turbo",
    }
}

fn read_mode(text: &str) -> AgentMode {
    match text {
        "Plan" => AgentMode::Plan,
        "ReadOnly" => AgentMode::ReadOnly,
        "Auto" => AgentMode::Auto,
        "Turbo" => AgentMode::Turbo,
        _ => AgentMode::Default,
    }
}

fn read(r: &rusqlite::Row<'_>) -> rusqlite::Result<Bot> {
    let mode: String = r.get(5)?;
    Ok(Bot {
        id: r.get(0)?,
        handle: r.get(1)?,
        name: r.get(2)?,
        rules: r.get(3)?,
        tier: r.get(4)?,
        mode: read_mode(&mode),
        builtin: r.get(6)?,
        look: r.get(7)?,
    })
}

const COLUMNS: &str = "id, handle, name, rules, tier, mode, builtin, look";

pub fn list(conn: &Connection) -> Result<Vec<Bot>, String> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM bots ORDER BY created_at, handle")).map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], read).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取同事失败：{e}"))
}

pub fn find(conn: &Connection, handle: &str) -> Result<Option<Bot>, String> {
    conn.query_row(&format!("SELECT {COLUMNS} FROM bots WHERE handle = ?1"), [handle], read)
        .optional()
        .map_err(|e| format!("读取同事失败：{e}"))
}

pub fn get(conn: &Connection, id: &str) -> Result<Bot, String> {
    conn.query_row(&format!("SELECT {COLUMNS} FROM bots WHERE id = ?1"), [id], read)
        .optional()
        .map_err(|e| format!("读取同事失败：{e}"))?
        .ok_or_else(|| "这位同事已经不在了".to_string())
}

fn clean_handle(handle: &str) -> Result<String, String> {
    let handle = handle.trim().trim_start_matches('@');
    if handle.is_empty() || handle.chars().count() > HANDLE_CHARS || !handle.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return Err(format!("称呼只能是 1–{HANDLE_CHARS} 个字母、数字、汉字或下划线"));
    }
    Ok(handle.to_string())
}

/// Adds a colleague (empty `id`) or edits one.
pub fn save(conn: &Connection, bot: &Bot, now: i64) -> Result<Bot, String> {
    let handle = clean_handle(&bot.handle)?;
    let name: String = bot.name.trim().chars().take(NAME_CHARS).collect();
    let rules: String = bot.rules.trim().chars().take(RULES_CHARS).collect();
    if rules.is_empty() {
        return Err("要写清这位同事负责什么".into());
    }
    let tier = if bot.tier == "light" { "light" } else { "deep" };
    let look: String = bot.look.trim().chars().take(LOOK_CHARS).collect();
    if find(conn, &handle)?.is_some_and(|other| other.id != bot.id) {
        return Err(format!("已经有一位 @{handle} 了"));
    }
    let id = if bot.id.is_empty() { Uuid::new_v4().to_string() } else { bot.id.clone() };
    conn.execute(
        "INSERT INTO bots(id, handle, name, rules, tier, mode, builtin, created_at, look) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8)
         ON CONFLICT(id) DO UPDATE SET handle = ?2, name = ?3, rules = ?4, tier = ?5, mode = ?6, look = ?8",
        params![id, handle, name, rules, tier, mode_text(bot.mode), now, look],
    )
    .map_err(|e| format!("保存同事失败：{e}"))?;
    find(conn, &handle)?.ok_or_else(|| "保存同事失败".to_string())
}

/// Removes a colleague; its conversations and routines stay, no longer tied to anyone.
pub fn delete(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute_batch("BEGIN").map_err(|e| e.to_string())?;
    let result = (|| {
        conn.execute("UPDATE sessions SET bot_id = NULL WHERE bot_id = ?1", [id])?;
        conn.execute("UPDATE routines SET bot_id = NULL WHERE bot_id = ?1", [id])?;
        let _ = conn.execute("DELETE FROM bot_skills WHERE bot_id = ?1", [id]);
        conn.execute("DELETE FROM bots WHERE id = ?1", [id])
    })();
    match result {
        Ok(_) => conn.execute_batch("COMMIT").map_err(|e| e.to_string()),
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(format!("删除同事失败：{e}"))
        }
    }
}

/// A colleague's own conversation: the latest one opened from its page, and its last word.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Thread {
    pub bot_id: String,
    pub session_id: String,
    pub updated_at: i64,
    /// `user` or `assistant`.
    pub last_role: Option<String>,
    pub last_text: Option<String>,
}

const LAST_TEXT_CHARS: usize = 80;

/// Strips fenced ```` ```tool ... ``` ```` protocol blocks and collapses whitespace for roster previews.
pub(crate) fn clean_preview_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("```") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 3..];
        let header_end = after_open.find('\n').unwrap_or(after_open.len());
        let lang = after_open[..header_end].trim().to_ascii_lowercase();
        let body = &after_open[header_end..];
        if let Some(close) = body.find("```") {
            if lang == "tool" || lang == "json" {
                rest = &body[close + 3..];
            } else {
                out.push_str(&rest[start..start + 3 + header_end + close + 3]);
                rest = &body[close + 3..];
            }
        } else {
            if lang != "tool" {
                out.push_str(&rest[start..]);
            }
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(LAST_TEXT_CHARS)
        .collect()
}

pub fn threads(conn: &Connection) -> Result<Vec<Thread>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT s.bot_id, s.id, s.updated_at,
                (SELECT m.role FROM messages m WHERE m.session_id = s.id AND m.role IN ('user', 'assistant') ORDER BY m.created_at DESC, m.rowid DESC LIMIT 1),
                (SELECT m.content FROM messages m WHERE m.session_id = s.id AND m.role IN ('user', 'assistant') ORDER BY m.created_at DESC, m.rowid DESC LIMIT 1)
             FROM sessions s
             WHERE s.bot_id IS NOT NULL
               AND s.updated_at = (SELECT MAX(o.updated_at) FROM sessions o WHERE o.bot_id = s.bot_id)
             GROUP BY s.bot_id",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            let text: Option<String> = r.get(4)?;
            Ok(Thread {
                bot_id: r.get(0)?,
                session_id: r.get(1)?,
                updated_at: r.get(2)?,
                last_role: r.get(3)?,
                last_text: text.map(|t| clean_preview_text(&t)).filter(|s| !s.is_empty()),
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取同事的对话失败：{e}"))
}

pub fn thread_of(conn: &Connection, bot_id: &str) -> Result<Option<String>, String> {
    conn.query_row(
        "SELECT id FROM sessions WHERE bot_id = ?1 ORDER BY updated_at DESC LIMIT 1",
        [bot_id],
        |r| r.get(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

pub fn set_thread(conn: &Connection, session_id: &str, bot_id: &str) -> Result<(), String> {
    conn.execute("UPDATE sessions SET bot_id = ?2 WHERE id = ?1", params![session_id, bot_id])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// What the user types to a colleague on its page, sent as a call to it.
pub fn addressed_to(bot: &Bot, text: &str) -> String {
    let text = text.trim();
    if text.starts_with(['@', '＠']) {
        text.to_string()
    } else {
        format!("@{} {text}", bot.handle)
    }
}

/// The colleague a message starts by calling, and the rest of the message.
pub fn addressed<'a>(conn: &Connection, text: &'a str) -> Result<Option<(Bot, &'a str)>, String> {
    let Some(rest) = text.trim_start().strip_prefix(['@', '＠']) else { return Ok(None) };
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
    let Some(bot) = find(conn, &rest[..end])? else { return Ok(None) };
    Ok(Some((bot, rest[end..].trim_start_matches([' ', ',', '，', ':', '：']).trim())))
}

/// A hand-off at the end of a reply: its last line, `@Name what to do`.
pub fn handoff<'a>(conn: &Connection, reply: &'a str) -> Result<Option<(Bot, &'a str)>, String> {
    let Some(last) = reply.lines().map(str::trim).filter(|l| !l.is_empty()).last() else { return Ok(None) };
    let last = last.trim_matches(['*', '`', '「', '」']);
    match addressed(conn, last)? {
        Some((bot, task)) if !task.is_empty() => Ok(Some((bot, task))),
        _ => Ok(None),
    }
}

/// The stricter of two permission modes.
pub fn stricter(a: AgentMode, b: AgentMode) -> AgentMode {
    let rank = |m: AgentMode| match m {
        AgentMode::ReadOnly => 0,
        AgentMode::Plan => 1,
        AgentMode::Default => 2,
        AgentMode::Auto => 3,
        AgentMode::Turbo => 4,
    };
    if rank(a) <= rank(b) { a } else { b }
}

/// What a colleague is told for its run, after the session's other rules.
pub fn role_text(bot: &Bot, team: &[Bot]) -> String {
    let others: Vec<String> = team.iter().filter(|b| b.id != bot.id).map(|b| format!("@{}（{}）", b.handle, b.name)).collect();
    format!(
        "<colleague>\n你现在是团队里的 @{}（{}）。{}\n需要别的同事接手时，在回复最后单独一行写「@称呼 要他做的事」，可以找：{}。不需要接手就不要写这一行。\n</colleague>",
        bot.handle,
        bot.name,
        bot.rules,
        others.join("、")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        conn
    }

    #[test]
    fn the_team_starts_with_four_and_takes_new_colleagues() {
        let conn = db();
        init_schema(&conn).unwrap();
        let team = list(&conn).unwrap();
        assert_eq!(team.iter().map(|b| b.handle.as_str()).collect::<Vec<_>>(), ["Lead", "Scout", "Builder", "Critic"]);
        assert!(team.iter().all(|b| b.builtin));

        let writer = Bot {
            id: String::new(),
            handle: "@Writer".into(),
            name: "文案".into(),
            rules: "把结论改写成通顺的中文".into(),
            tier: "light".into(),
            mode: AgentMode::ReadOnly,
            builtin: false,
            look: "hex:3".into(),
        };
        let saved = save(&conn, &writer, 10).unwrap();
        assert_eq!(saved.look, "hex:3");
        assert_eq!((saved.handle.as_str(), saved.builtin), ("Writer", false));
        assert!(save(&conn, &Bot { handle: "scout".into(), ..writer.clone() }, 11).unwrap_err().contains("已经有"));
        assert!(save(&conn, &Bot { handle: "a b".into(), ..writer.clone() }, 11).is_err());
        let renamed = save(&conn, &Bot { name: "写手".into(), ..saved.clone() }, 12).unwrap();
        assert_eq!((renamed.id.as_str(), renamed.name.as_str()), (saved.id.as_str(), "写手"));
        delete(&conn, &saved.id).unwrap();
        assert_eq!(list(&conn).unwrap().len(), 4);
    }

    #[test]
    fn each_colleague_keeps_its_latest_conversation() {
        let conn = db();
        let lead = find(&conn, "Lead").unwrap().unwrap();
        let older = crate::storage::history::create_session_with_message(&conn, "a", "开发", "Glimpse Agent", "user", "user", "@Lead 早", 100).unwrap();
        let newer = crate::storage::history::create_session_with_message(&conn, "b", "开发", "Glimpse Agent", "user", "user", "@Lead 晚上好", 200).unwrap();
        set_thread(&conn, &older, &lead.id).unwrap();
        set_thread(&conn, &newer, &lead.id).unwrap();
        assert_eq!(thread_of(&conn, &lead.id).unwrap().as_deref(), Some(newer.as_str()));
        let all = threads(&conn).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].session_id.as_str(), all[0].last_text.as_deref()), (newer.as_str(), Some("@Lead 晚上好")));
        assert_eq!(addressed_to(&lead, " 看下日志 "), "@Lead 看下日志");
        assert_eq!(addressed_to(&lead, "@Scout 查一下"), "@Scout 查一下");

        delete(&conn, &lead.id).unwrap();
        assert!(threads(&conn).unwrap().is_empty());
    }

    #[test]
    fn messages_call_colleagues_and_replies_hand_off() {
        let conn = db();
        let (bot, rest) = addressed(&conn, "  @scout，查一下 tauri 2 的托盘写法").unwrap().unwrap();
        assert_eq!((bot.handle.as_str(), rest), ("Scout", "查一下 tauri 2 的托盘写法"));
        assert!(addressed(&conn, "@Nobody 在吗").unwrap().is_none());
        assert!(addressed(&conn, "邮件发给 a@Scout.com").unwrap().is_none());

        let reply = "改好了 state.rs 和 agent.rs，测试通过。\n\n**@Critic 审一下 agent.rs 的停止逻辑**\n";
        let (bot, task) = handoff(&conn, reply).unwrap().unwrap();
        assert_eq!((bot.handle.as_str(), task), ("Critic", "审一下 agent.rs 的停止逻辑"));
        assert!(handoff(&conn, "我问了 @Scout，他说没问题。").unwrap().is_none());
        assert!(handoff(&conn, "结论如上。\n@Scout").unwrap().is_none());
    }

    #[test]
    fn the_stricter_mode_wins() {
        assert_eq!(stricter(AgentMode::Turbo, AgentMode::ReadOnly), AgentMode::ReadOnly);
        assert_eq!(stricter(AgentMode::Default, AgentMode::Auto), AgentMode::Default);
        assert_eq!(stricter(AgentMode::Plan, AgentMode::Auto), AgentMode::Plan);
    }

    #[test]
    fn a_role_names_the_others() {
        let conn = db();
        let team = list(&conn).unwrap();
        let text = role_text(&team[1], &team);
        assert!(text.contains("@Scout（调研员）") && text.contains("@Critic（审查员）") && !text.contains("找：@Scout"), "{text}");
    }

    #[test]
    fn clean_preview_strips_tool_protocol_blocks() {
        let raw = "好的，我先查一下。\n```tool\n{\"tool\":\"Read\",\"path\":\"a.rs\"}\n```\n已经查完了。";
        assert_eq!(clean_preview_text(raw), "好的，我先查一下。 已经查完了。");
        let only_tool = "```tool\n{\"tool\":\"Routine\",\"action\":\"add\"}\n```";
        assert_eq!(clean_preview_text(only_tool), "");
    }
}
