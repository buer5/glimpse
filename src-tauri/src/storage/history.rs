use crate::storage::search::Query;
use chrono::Utc;
use rusqlite::{params, Connection};
use serde::Serialize;
use uuid::Uuid;

/// Session started by the user: a chat, a double-click scan or a dispatched deep task.
pub const ORIGIN_USER: &str = "user";
/// Session started by the background scanner: a proactive tip or a small-talk line.
pub const ORIGIN_AUTO: &str = "auto";

pub const VOICE_BRIEF_START: &str = "<!--voice-brief-->";
pub const VOICE_BRIEF_END: &str = "<!--/voice-brief-->";
pub const VOICE_PENDING_TAG: &str = "<!--voice-pending-->";

pub fn format_voice_reply(brief: &str, full_body: Option<&str>) -> String {
    let b = brief.trim();
    match full_body.map(str::trim).filter(|s| !s.is_empty()) {
        Some(body) => format!("{VOICE_BRIEF_START}\n{b}\n{VOICE_BRIEF_END}\n\n{body}"),
        None => format!("{VOICE_BRIEF_START}\n{b}\n{VOICE_BRIEF_END}\n{VOICE_PENDING_TAG}"),
    }
}

pub fn strip_voice_brief_meta(content: &str) -> String {
    let Some(start) = content.find(VOICE_BRIEF_START) else {
        return content.to_string();
    };
    let after_start = &content[start + VOICE_BRIEF_START.len()..];
    let Some(end_rel) = after_start.find(VOICE_BRIEF_END) else {
        return content.to_string();
    };
    let brief = after_start[..end_rel].trim();
    let rest = after_start[end_rel + VOICE_BRIEF_END.len()..]
        .replace(VOICE_PENDING_TAG, "");
    let body = rest.trim();
    if body.is_empty() {
        brief.to_string()
    } else {
        body.to_string()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionItem {
    pub id: String,
    pub title: String,
    pub scene_tag: String,
    pub source_app: String,
    pub origin: String,
    /// The project the conversation is in.
    pub project: Option<String>,
    pub pinned: bool,
    /// An agent's task in it is not done: at work, stopped halfway, or out of budget.
    pub unfinished: bool,
    pub preview: String,
    pub matched_snippet: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MessageItem {
    pub id: String,
    pub session_id: String,
    pub role: String,
    pub content: String,
    pub created_at: i64,
}

pub fn create_session_with_message(
    conn: &Connection,
    title: &str,
    scene_tag: &str,
    source_app: &str,
    origin: &str,
    role: &str,
    content: &str,
    ts: i64,
) -> Result<String, String> {
    let session_id = Uuid::new_v4().to_string();
    let msg_id = Uuid::new_v4().to_string();

    conn.execute(
        "INSERT INTO sessions(id, title, scene_tag, source_app, origin, pinned, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?6)",
        params![session_id, title, scene_tag, source_app, origin, ts],
    )
    .map_err(|e| format!("Failed to insert session: {e}"))?;

    conn.execute(
        "INSERT INTO messages(id, session_id, role, content, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![msg_id, session_id, role, content, ts],
    )
    .map_err(|e| format!("Failed to insert message: {e}"))?;

    Ok(session_id)
}

pub fn append_message(
    conn: &Connection,
    session_id: &str,
    role: &str,
    content: &str,
) -> Result<MessageItem, String> {
    let now = Utc::now().timestamp();
    let id = Uuid::new_v4().to_string();

    conn.execute(
        "INSERT INTO messages(id, session_id, role, content, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, session_id, role, content, now],
    )
    .map_err(|e| format!("Failed to append message: {e}"))?;

    conn.execute(
        "UPDATE sessions SET updated_at = ?1 WHERE id = ?2",
        params![now, session_id],
    )
    .map_err(|e| format!("Failed to update session timestamp: {e}"))?;

    Ok(MessageItem {
        id,
        session_id: session_id.to_string(),
        role: role.to_string(),
        content: content.to_string(),
        created_at: now,
    })
}

/// Moves a message after everything else in its session, keeping its id and content.
pub fn move_message_to_end(conn: &Connection, id: &str) -> Result<(), String> {
    let tx = conn.unchecked_transaction().map_err(|e| format!("Failed to start transaction: {e}"))?;
    let (session_id, role, content): (String, String, String) = tx
        .query_row("SELECT session_id, role, content FROM messages WHERE id = ?1", params![id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .map_err(|e| format!("Message not found: {e}"))?;
    tx.execute("DELETE FROM messages WHERE id = ?1", params![id]).map_err(|e| format!("Failed to move message: {e}"))?;
    tx.execute(
        "INSERT INTO messages(id, session_id, role, content, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, session_id, role, content, Utc::now().timestamp()],
    )
    .map_err(|e| format!("Failed to move message: {e}"))?;
    tx.commit().map_err(|e| format!("Failed to move message: {e}"))
}

pub fn update_message_content(
    conn: &Connection,
    id: &str,
    session_id: &str,
    content: &str,
) -> Result<(), String> {
    let now = Utc::now().timestamp();
    conn.execute(
        "UPDATE messages SET content = ?1 WHERE id = ?2",
        params![content, id],
    )
    .map_err(|e| format!("Failed to update message content: {e}"))?;
    conn.execute(
        "UPDATE sessions SET updated_at = ?1 WHERE id = ?2",
        params![now, session_id],
    )
    .map_err(|e| format!("Failed to update session timestamp: {e}"))?;
    Ok(())
}

pub fn get_session_messages(conn: &Connection, session_id: &str) -> Result<Vec<MessageItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, session_id, role, content, created_at
             FROM messages WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
        )
        .map_err(|e| format!("Failed to prepare messages query: {e}"))?;

    let rows = stmt
        .query_map(params![session_id], |r| {
            Ok(MessageItem {
                id: r.get(0)?,
                session_id: r.get(1)?,
                role: r.get(2)?,
                content: r.get(3)?,
                created_at: r.get(4)?,
            })
        })
        .map_err(|e| format!("Failed to query messages: {e}"))?;

    let mut items = Vec::new();
    for row in rows {
        items.push(row.map_err(|e| format!("Failed to read message row: {e}"))?);
    }
    Ok(items)
}

fn build_matched_snippet(content: &str, kw: &str) -> Option<String> {
    let lower_c = content.to_lowercase();
    let lower_kw = kw.trim().to_lowercase();
    if lower_kw.is_empty() {
        return None;
    }
    let byte_idx = lower_c.find(&lower_kw)?;
    let char_idx = lower_c[..byte_idx].chars().count();
    let kw_chars = lower_kw.chars().count();
    let chars: Vec<char> = content.chars().collect();
    let start = char_idx.saturating_sub(12);
    let end = (char_idx + kw_chars + 28).min(chars.len());
    let prefix = if start > 0 { "…" } else { "" };
    let suffix = if end < chars.len() { "…" } else { "" };
    let body: String = chars[start..end].iter().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    Some(format!("{prefix}{body}{suffix}"))
}

pub fn list_sessions(
    conn: &Connection,
    scene_tag: Option<&str>,
    query: Option<&str>,
    origin: Option<&str>,
) -> Result<Vec<SessionItem>, String> {
    let q = query.map(str::trim).filter(|s| !s.is_empty());
    let scene = scene_tag.map(str::trim).filter(|s| !s.is_empty() && *s != "全部");

    let mut sql = String::from(
        "SELECT s.id, s.title, s.scene_tag, s.source_app, s.pinned,
                COALESCE((SELECT m.content FROM messages m WHERE m.session_id = s.id AND m.role NOT IN ('tool', 'context') ORDER BY m.created_at DESC, m.rowid DESC LIMIT 1), '') AS preview,
                s.created_at, s.updated_at, s.origin,
                (SELECT p.name FROM projects p WHERE p.id = s.project_id) AS project,
                EXISTS (SELECT 1 FROM agent_checkpoints c WHERE c.session_id = s.id) AS unfinished
         FROM sessions s
         WHERE s.id NOT IN (SELECT session_id FROM team_seats)",
    );

    let mut owned_params: Vec<String> = Vec::new();
    if let Some(o) = origin {
        sql.push_str(" AND s.origin = ?");
        owned_params.push(o.to_string());
    }
    if let Some(sc) = scene {
        sql.push_str(" AND s.scene_tag = ?");
        owned_params.push(sc.to_string());
    }
    if let Some(kw) = q {
        sql.push_str(
            " AND (s.title LIKE ? OR s.source_app LIKE ? OR s.id IN (SELECT session_id FROM messages_fts WHERE messages_fts MATCH ?) OR EXISTS (SELECT 1 FROM messages m2 WHERE m2.session_id = s.id AND m2.role NOT IN ('tool', 'context') AND m2.content LIKE ?))",
        );
        let like = format!("%{kw}%");
        let fts = format!("\"{}\"*", kw.replace('"', ""));
        owned_params.push(like.clone());
        owned_params.push(like.clone());
        owned_params.push(fts);
        owned_params.push(like);
    }

    sql.push_str(" ORDER BY s.pinned DESC, s.updated_at DESC LIMIT 100");

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Failed to prepare session query: {e}"))?;

    let rows = stmt
        .query_map(rusqlite::params_from_iter(owned_params.iter()), |r| {
            let pinned_int: i64 = r.get(4)?;
            Ok(SessionItem {
                id: r.get(0)?,
                title: r.get(1)?,
                scene_tag: r.get(2)?,
                source_app: r.get(3)?,
                origin: r.get(8)?,
                project: r.get(9)?,
                pinned: pinned_int != 0,
                unfinished: r.get(10)?,
                preview: r.get(5)?,
                matched_snippet: None,
                created_at: r.get(6)?,
                updated_at: r.get(7)?,
            })
        })
        .map_err(|e| format!("Failed to query sessions: {e}"))?;

    let mut items = Vec::new();
    for row in rows {
        let mut item = row.map_err(|e| format!("Failed to read session row: {e}"))?;
        if let Some(kw) = q {
            if let Ok(msgs) = get_session_messages(conn, &item.id) {
                item.matched_snippet = msgs
                    .iter()
                    .rev()
                    .filter(|m| m.role != "tool" && m.role != "context")
                    .find_map(|m| build_matched_snippet(&m.content, kw))
                    .or_else(|| build_matched_snippet(&item.preview, kw));
            }
        }
        items.push(item);
    }
    Ok(items)
}

/// A past conversation that answers a search, by its best message.
#[derive(Debug, Clone)]
pub struct ConversationHit {
    pub title: String,
    pub said_at: i64,
    pub by_user: bool,
    pub snippet: String,
}

/// Searches what was said in conversations other than `except`, newest first among equals. What a colleague heard in a
/// group stays out: some of it was said to that one alone.
pub fn search_conversations(
    conn: &Connection,
    query: &Query,
    except: Option<&str>,
    limit: usize,
) -> Result<Vec<ConversationHit>, String> {
    const SNIPPET_CHARS: usize = 160;
    let err = |e: rusqlite::Error| format!("搜索历史对话失败：{e}");
    let mut stmt = conn
        .prepare(
            "SELECT s.id, s.title, m.role, m.content, m.created_at FROM messages m JOIN sessions s ON s.id = m.session_id
             WHERE m.role IN ('user', 'assistant') AND s.id IS NOT ?1
               AND s.id NOT IN (SELECT session_id FROM team_seats) ORDER BY m.created_at DESC, m.rowid DESC",
        )
        .map_err(err)?;
    let mut rows = stmt.query(params![except]).map_err(err)?;
    let mut best: Vec<(f64, String, ConversationHit)> = Vec::new();
    while let Some(row) = rows.next().map_err(err)? {
        let content = strip_voice_brief_meta(row.get_ref(3).map_err(err)?.as_str().unwrap_or_default());
        let score = query.score("", &content);
        if score == 0.0 {
            continue;
        }
        let session: String = row.get(0).map_err(err)?;
        let known = best.iter().position(|(_, id, _)| *id == session);
        if known.is_some_and(|i| best[i].0 >= score) {
            continue;
        }
        let hit = ConversationHit {
            title: row.get(1).map_err(err)?,
            said_at: row.get(4).map_err(err)?,
            by_user: row.get_ref(2).map_err(err)?.as_str() == Ok("user"),
            snippet: query.snippet(&content, SNIPPET_CHARS),
        };
        match known {
            Some(i) => best[i] = (score, session, hit),
            None => best.push((score, session, hit)),
        }
    }
    best.sort_by(|(a, _, x), (b, _, y)| b.total_cmp(a).then(y.said_at.cmp(&x.said_at)));
    best.truncate(limit);
    Ok(best.into_iter().map(|(_, _, hit)| hit).collect())
}

pub fn toggle_session_pin(conn: &Connection, id: &str) -> Result<bool, String> {
    let current: i64 = conn
        .query_row(
            "SELECT pinned FROM sessions WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .map_err(|e| format!("Session not found: {e}"))?;

    let next = if current == 0 { 1 } else { 0 };
    conn.execute(
        "UPDATE sessions SET pinned = ?1 WHERE id = ?2",
        params![next, id],
    )
    .map_err(|e| format!("Failed to toggle session pin: {e}"))?;

    Ok(next != 0)
}

/// The conversation to go on in: `id`, unless it was deleted since. A routine or a team's task can
/// still point at one that is gone.
pub fn still_there(conn: &Connection, id: Option<String>) -> Result<Option<String>, String> {
    let Some(id) = id.filter(|s| !s.trim().is_empty()) else { return Ok(None) };
    let there: bool = conn
        .query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id = ?1)", params![id], |r| r.get(0))
        .map_err(|e| format!("Failed to read session: {e}"))?;
    Ok(there.then_some(id))
}

pub fn delete_session(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM sessions WHERE id = ?1", params![id])
        .map_err(|e| format!("Failed to delete session: {e}"))?;
    Ok(())
}

pub fn rename_session(conn: &Connection, session_id: &str, title: &str) -> Result<(), String> {
    let clean = title.trim();
    if clean.is_empty() {
        return Err("会话标题不能为空".to_string());
    }
    let now = Utc::now().timestamp();
    conn.execute(
        "UPDATE sessions SET title = ?1, updated_at = ?2 WHERE id = ?3",
        params![clean, now, session_id],
    )
    .map_err(|e| format!("重命名会话失败：{e}"))?;
    Ok(())
}

pub fn truncate_session_messages(conn: &Connection, session_id: &str, keep_count: usize) -> Result<(), String> {
    let mut stmt = conn
        .prepare(
            "SELECT id FROM messages
             WHERE session_id = ?1 AND role != 'context'
             ORDER BY created_at ASC, rowid ASC",
        )
        .map_err(|e| format!("Failed to query messages for truncation: {e}"))?;
    let ids: Vec<String> = stmt
        .query_map(params![session_id], |r| r.get(0))
        .map_err(|e| format!("Failed to read message ids: {e}"))?
        .collect::<Result<_, _>>()
        .map_err(|e| format!("Failed to collect message ids: {e}"))?;
    for id in ids.into_iter().skip(keep_count) {
        conn.execute("DELETE FROM messages WHERE id = ?1", params![id])
            .map_err(|e| format!("Failed to delete truncated message: {e}"))?;
    }
    Ok(())
}

/// Whether the session is an Agents conversation; it reopens in the mode it was last used in.
pub fn session_agent(conn: &Connection, session_id: &str) -> Result<bool, String> {
    conn.query_row("SELECT agent FROM sessions WHERE id = ?1", [session_id], |r| r.get::<_, i64>(0))
        .map(|v| v != 0)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(false),
            e => Err(format!("Failed to read session mode: {e}")),
        })
}

/// Whether `session_id` is a chat (not Agents) conversation with a message at or after `since`.
pub fn is_recent_chat_session(conn: &Connection, session_id: &str, since: i64) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE id = ?1 AND agent = 0 AND updated_at >= ?2)",
        params![session_id, since],
        |r| r.get::<_, bool>(0),
    )
    .map_err(|e| format!("Failed to read session: {e}"))
}

pub fn set_session_agent(conn: &Connection, session_id: &str, agent: bool) -> Result<(), String> {
    let mode = if agent { "deep" } else { "fast" };
    conn.execute(
        "UPDATE sessions SET agent = ?1, interaction_mode = ?2 WHERE id = ?3",
        rusqlite::params![agent as i64, mode, session_id],
    )
        .map(|_| ())
        .map_err(|e| format!("Failed to save session mode: {e}"))
}

fn infer_scene_from_text(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    if [
        "代码", "报错", "编译", "构建", "文件", "命令", "git", "rust", "cargo", "npm", "pnpm",
        "python", "ts", "tsx", "bug", "debug", "api", "sql", "脚本", "终端",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some("开发");
    }
    if ["文章", "论文", "文档", "翻译", "总结", "读", "readme", "pdf", "笔记"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Some("阅读");
    }
    if ["网页", "价格", "买", "商品", "视频", "新闻", "攻略", "链接", "http"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Some("冲浪");
    }
    None
}

/// Promotes a system-triggered (`auto`) session to `user` when the user continues chatting in it,
/// and adjusts `scene_tag` / `title` based on the latest user input.
pub fn sync_session_on_user_turn(
    conn: &Connection,
    session_id: &str,
    user_text: &str,
    is_agent: bool,
) -> Result<(), String> {
    let row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT origin, title, scene_tag FROM sessions WHERE id = ?1",
            params![session_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    let Some((origin, title, current_scene)) = row else {
        return Ok(());
    };

    let clean: String = user_text.split_whitespace().collect::<Vec<_>>().join(" ");
    let next_scene = infer_scene_from_text(&clean).unwrap_or_else(|| {
        if origin == ORIGIN_AUTO && is_agent {
            "开发"
        } else {
            current_scene.as_str()
        }
    });

    let next_title = if origin == ORIGIN_AUTO && !clean.is_empty() {
        let snippet: String = clean.chars().take(22).collect();
        if is_agent {
            format!("Agent · {snippet}")
        } else {
            snippet
        }
    } else {
        title
    };

    if is_agent {
        conn.execute(
            "UPDATE sessions SET origin = ?1, title = ?2, scene_tag = ?3, agent = 1 WHERE id = ?4",
            params![ORIGIN_USER, next_title, next_scene, session_id],
        )
        .map_err(|e| format!("Failed to update session: {e}"))?;
    } else {
        conn.execute(
            "UPDATE sessions SET origin = ?1, title = ?2, scene_tag = ?3 WHERE id = ?4",
            params![ORIGIN_USER, next_title, next_scene, session_id],
        )
        .map_err(|e| format!("Failed to update session: {e}"))?;
    }
    Ok(())
}

/// Tool messages that may hold a card still waiting for the user, written since `since`, newest
/// first: session id, session title, card JSON and when it was written.
pub fn pending_card_messages(conn: &Connection, since: i64) -> Result<Vec<(String, String, String, i64)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT m.session_id, s.title, m.content, m.created_at FROM messages m JOIN sessions s ON s.id = m.session_id
             WHERE m.role = 'tool' AND m.created_at >= ?1 AND m.content LIKE '%\"status\":\"pending\"%'
             ORDER BY m.created_at DESC LIMIT 50",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取待确认的卡片失败：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_strips_voice_brief_metadata() {
        let pending = format_voice_reply("简短回答", None);
        assert!(pending.contains(VOICE_BRIEF_START));
        assert!(pending.contains(VOICE_PENDING_TAG));
        assert_eq!(strip_voice_brief_meta(&pending), "简短回答");

        let full = format_voice_reply("简短回答", Some("这是完整回答内容。"));
        assert!(!full.contains(VOICE_PENDING_TAG));
        assert_eq!(strip_voice_brief_meta(&full), "这是完整回答内容。");
        assert_eq!(strip_voice_brief_meta("普通文本"), "普通文本");
    }

    #[test]
    fn conversations_are_found_by_what_was_said() {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        let start = |title: &str, text: &str, ts: i64| {
            create_session_with_message(&conn, title, "通用", "", ORIGIN_USER, "user", text, ts).unwrap()
        };
        let gateway = start("网关", "网关超时怎么排查？", 100);
        append_message(&conn, &gateway, "assistant", "先看 nginx 的 proxy_read_timeout，再看上游日志。").unwrap();
        append_message(&conn, &gateway, "tool", "网关 超时 的工具输出").unwrap();
        start("晚饭", "今晚吃什么", 200);
        let now = start("新对话", "上次网关超时你让我看什么来着", 300);

        let query = Query::parse("网关 超时").unwrap();
        let hits = search_conversations(&conn, &query, Some(&now), 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].title.as_str(), hits[0].by_user, hits[0].said_at), ("网关", true, 100));
        assert!(hits[0].snippet.contains("【网关超时】"));
        let hits = search_conversations(&conn, &Query::parse("proxy_read_timeout").unwrap(), None, 5).unwrap();
        assert_eq!((hits.len(), hits[0].by_user), (1, false));
    }

    #[test]
    fn update_message_content_updates_row_and_fts() {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        let sid = create_session_with_message(&conn, "t", "杂活", "Glimpse", ORIGIN_USER, "user", "问题", 1).unwrap();
        let msg = append_message(&conn, &sid, "assistant", &format_voice_reply("短答", None)).unwrap();
        let full = format_voice_reply("短答", Some("完整详细回答关键词"));
        update_message_content(&conn, &msg.id, &sid, &full).unwrap();

        let msgs = get_session_messages(&conn, &sid).unwrap();
        assert_eq!(msgs.last().unwrap().content, full);
        let found = list_sessions(&conn, None, Some("详细回答"), None).unwrap();
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn moved_message_follows_everything_else_and_stays_searchable() {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        let sid = create_session_with_message(&conn, "t", "杂活", "Glimpse", ORIGIN_USER, "user", "早先的问题", 1).unwrap();
        let brief = append_message(&conn, &sid, "assistant", "语音简答占位").unwrap();
        append_message(&conn, &sid, "tool", "{}").unwrap();
        append_message(&conn, &sid, "summary", "前文摘要").unwrap();
        move_message_to_end(&conn, &brief.id).unwrap();

        let roles: Vec<String> = get_session_messages(&conn, &sid).unwrap().into_iter().map(|m| m.role).collect();
        assert_eq!(roles, ["user", "tool", "summary", "assistant"]);
        assert_eq!(get_session_messages(&conn, &sid).unwrap().last().unwrap().id, brief.id);
        assert_eq!(list_sessions(&conn, None, Some("语音简答占位"), None).unwrap().len(), 1);
        assert!(move_message_to_end(&conn, "missing").is_err());
    }
}
