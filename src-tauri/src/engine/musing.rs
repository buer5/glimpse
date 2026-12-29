//! What the bots do while nothing goes on: now and then they look at what happened lately, and one of them begins to talk
//! when there is something worth saying. Most of the time there is not.

use crate::llm::provider::{stream_completion_thinking, ChatMessageInput, ThinkingLevel};
use crate::state::AppState;
use crate::storage::bots::{self, Bot};
use crate::storage::config::BotsTalkConfig;
use crate::storage::team;
use chrono::{DateTime, Local};
use rusqlite::{params, Connection};
use serde::Deserialize;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;
use tauri::{AppHandle, Manager};

const CHECK_EVERY: Duration = Duration::from_secs(60);
/// Glimpse is left to start in peace.
const FIRST_AFTER: Duration = Duration::from_secs(5 * 60);
/// Nobody is there to read it after that long without a key or the mouse.
const AWAY_MS: u64 = 10 * 60 * 1000;
const DAY: i64 = 24 * 60 * 60;
/// What was said by itself is remembered this long, so it is not said again.
const REMEMBER: i64 = 3 * DAY;
const GROUPS: usize = 4;
const LINES: usize = 4;
const LINE_CHARS: usize = 160;

const PROMPT: &str = "你替几个 Bot 同事想一想：此刻有没有哪一个值得主动开口。用户没有问，所以门槛要高，多数时候答案是没有。\n\
    值得开口：说好的事到了时间没人提；做完的活留了尾巴或没验证；聊到一半、还差一个决定；两件事会互相影响，却没人发现；今天要紧的安排有漏掉的准备。\n\
    不值得：问候、闲聊、鼓励、汇报进度、泛泛的提醒，以及最近已经主动说过的事。\n\
    只能根据下面给出的内容，不编造。话要具体：点明是哪件事、差什么、建议怎么做，一到三句。\n\
    说给谁：要用户决定的，to 写「用户」；要几个同事商量的，写他们的称呼；和某个群聊正在谈的事有关，用 group 写那个群聊的名字，而且 who 必须在那个群里。\n\
    只输出 JSON，不要别的文字。没有值得说的：{\"who\":\"\"}。有：{\"who\":\"开口的称呼\",\"to\":[\"用户\"],\"group\":\"\",\"say\":\"要说的话\"}";

/// Looks now and then, as the settings say.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_AFTER).await;
        let mut before = 0;
        loop {
            if let Err(e) = look(&app, &mut before).await {
                crate::storage::logs::append("app", &format!("bots by themselves: {e}"));
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

/// `before` stands for what there was to see the last time: the same is not looked at twice.
async fn look(app: &AppHandle, before: &mut u64) -> Result<(), String> {
    let st = app.state::<AppState>();
    let (talk, limits) = {
        let rt = st.runtime.lock().unwrap();
        let busy = !rt.agent_runs.is_empty() || rt.stealth_hidden || rt.auto_stealth_reason.is_some() || rt.game_suppressed;
        if !rt.config.bots_talk.on || busy {
            return Ok(());
        }
        (rt.config.bots_talk.clone(), (rt.config.daily_token_limit, rt.config.daily_call_limit))
    };
    if crate::win::input_monitor::get_system_idle_ms() >= AWAY_MS {
        return Ok(());
    }
    let now = Local::now();
    let (members, seen) = {
        let conn = st.db.lock().unwrap();
        let spent = crate::llm::quota::is_quota_exceeded(&crate::storage::db::get_today_usage(&conn)?, limits.0, limits.1);
        if spent || !due(&conn, &talk, now)? || !super::team::group::all_quiet(&conn)? {
            return Ok(());
        }
        // Counted whether anything comes of it or not.
        remember(&conn, now.timestamp(), None, "")?;
        (bots::list(&conn)?, lately(&conn, now)?)
    };
    let mark = {
        let mut h = DefaultHasher::new();
        seen.hash(&mut h);
        h.finish()
    };
    if seen.is_empty() || std::mem::replace(before, mark) == mark {
        return Ok(());
    }
    let (cfg, _, key) = crate::commands::resolve_model_and_key(&st)?;
    let who: Vec<String> = members.iter().map(|b| format!("- {}（{}）：{}", b.handle, b.name, clip(&b.rules, 80))).collect();
    let content = format!("现在是 {}\n\n同事：\n{}\n\n{seen}", now.format("%Y-%m-%d %H:%M"), who.join("\n"));
    let msg = ChatMessageInput { role: "user".into(), content, image: None };
    let low = Some(ThinkingLevel::Low);
    let (reply, usage) =
        stream_completion_thinking(&st.http_client, cfg.provider, &cfg.base_url, &key, &cfg.light_model, PROMPT, &[msg], low, |_| {}).await?;
    super::team::count(app, &usage);
    let Some((bot, thought)) = worth_it(&reply, &members) else { return Ok(()) };
    let group = Some(thought.group.as_str()).filter(|g| !g.trim().is_empty());
    super::team::group::reach(app, bot, &thought.to.join("、"), group, &thought.say)?;
    let conn = st.db.lock().unwrap();
    remember(&conn, now.timestamp(), Some(&bot.id), &thought.say)
}

#[derive(Debug, Deserialize)]
struct Thought {
    who: String,
    #[serde(default)]
    to: Vec<String>,
    #[serde(default)]
    group: String,
    #[serde(default)]
    say: String,
}

/// Who wants to say what; `None` when nobody does.
fn worth_it<'a>(reply: &str, members: &'a [Bot]) -> Option<(&'a Bot, Thought)> {
    let json = reply.get(reply.find('{')?..=reply.rfind('}')?)?;
    let thought: Thought = serde_json::from_str(json).ok()?;
    let name = thought.who.trim().trim_start_matches(['@', '＠']);
    let bot = members.iter().find(|b| b.handle.eq_ignore_ascii_case(name))?;
    (!thought.say.trim().is_empty()).then_some((bot, thought))
}

/// Whether it is time for another look. The first one starts the clock.
fn due(conn: &Connection, talk: &BotsTalkConfig, now: DateTime<Local>) -> Result<bool, String> {
    let last: Option<i64> = conn.query_row("SELECT MAX(at) FROM bot_thoughts", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let Some(last) = last else {
        remember(conn, now.timestamp(), None, "")?;
        return Ok(false);
    };
    let midnight = now.timestamp() - i64::from(chrono::Timelike::num_seconds_from_midnight(&now));
    let said: u32 = conn
        .query_row("SELECT COUNT(*) FROM bot_thoughts WHERE said != '' AND at >= ?1", [midnight], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    Ok(now.timestamp() - last >= i64::from(talk.every_minutes) * 60 && said < talk.per_day)
}

fn remember(conn: &Connection, at: i64, bot_id: Option<&str>, said: &str) -> Result<(), String> {
    conn.execute("DELETE FROM bot_thoughts WHERE at < ?1", [at - REMEMBER])
        .and_then(|_| conn.execute("INSERT INTO bot_thoughts(at, bot_id, said) VALUES (?1, ?2, ?3)", params![at, bot_id, said]))
        .map(|_| ())
        .map_err(|e| format!("记录失败：{e}"))
}

fn clip(text: &str, most: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

/// What happened in the last days and what is due today. Private talks are left out. Empty when there is nothing.
fn lately(conn: &Connection, now: DateTime<Local>) -> Result<String, String> {
    let since = now.timestamp() - REMEMBER;
    let at = |t: i64| DateTime::from_timestamp(t, 0).unwrap_or_default().with_timezone(&Local).format("%m-%d %H:%M").to_string();
    let all = bots::list(conn)?;
    let name = |id: &str| if id == "user" { "用户".to_string() } else { all.iter().find(|b| b.id == id).map_or("?".into(), |b| b.handle.clone()) };
    let mut parts: Vec<String> = Vec::new();
    let teams: Vec<team::Team> = team::list(conn, 40)?.into_iter().filter(|t| t.updated_at >= since).collect();
    for g in teams.iter().filter(|t| t.kind == "chat").take(GROUPS) {
        let said: Vec<team::Message> = team::messages(conn, &g.id)?.into_iter().filter(|m| m.recipient.is_none()).collect();
        let lines: Vec<String> =
            said[said.len().saturating_sub(LINES)..].iter().map(|m| format!("  {} {}：{}", at(m.created_at), name(&m.sender), clip(&m.content, LINE_CHARS))).collect();
        let who = g.members.iter().map(|m| name(m)).collect::<Vec<_>>().join("、");
        parts.push(format!("群聊「{}」（{who}）：\n{}", g.goal, lines.join("\n")));
    }
    for t in teams.iter().filter(|t| t.kind != "chat").take(GROUPS) {
        let open = team::tasks(conn, &t.id)?.iter().filter(|c| c.status == "failed").map(|c| c.subject.clone()).collect::<Vec<_>>().join("、");
        let left = if open.is_empty() { String::new() } else { format!("；没做成的：{open}") };
        parts.push(format!("团队任务「{}」{}：{}{left}", clip(&t.goal, 60), t.status, clip(if t.summary.is_empty() { &t.note } else { &t.summary }, LINE_CHARS)));
    }
    for t in bots::threads(conn)?.into_iter().filter(|t| t.updated_at >= since) {
        let who = if t.last_role.as_deref() == Some("user") { "用户" } else { "它" };
        parts.push(format!("用户和 {} 的对话，{} {who}最后说：{}", name(&t.bot_id), at(t.updated_at), t.last_text.unwrap_or_default()));
    }
    let today = now.date_naive();
    let day = today.format("%Y-%m-%d").to_string();
    let mut todos = crate::storage::life::overdue_todos(conn, &day)?;
    todos.extend(crate::storage::life::todos_due_between(conn, &day, &day)?);
    for t in todos.iter().take(8) {
        parts.push(format!("待办（{} {}到期）：{}", t.due_date.as_deref().unwrap_or(""), t.due_time.as_deref().unwrap_or(""), clip(&t.content, LINE_CHARS)));
    }
    if parts.is_empty() {
        return Ok(String::new());
    }
    let mut stmt = conn.prepare("SELECT at, bot_id, said FROM bot_thoughts WHERE said != '' ORDER BY at DESC LIMIT 8").map_err(|e| e.to_string())?;
    let said: Vec<String> = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(|e| e.to_string())?
        .iter()
        .map(|(t, bot, text)| format!("  {} {}：{}", at(*t), name(bot), clip(text, LINE_CHARS)))
        .collect();
    if !said.is_empty() {
        parts.push(format!("最近主动说过的，不要再说：\n{}", said.join("\n")));
    }
    Ok(parts.join("\n\n"))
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
    fn a_look_comes_round_and_ends_for_the_day() {
        let conn = db();
        let talk = BotsTalkConfig { on: true, every_minutes: 60, per_day: 1 };
        let noon = Local::now().date_naive().and_hms_opt(12, 0, 0).unwrap().and_local_timezone(Local).unwrap();
        let later = |m: i64| noon + chrono::Duration::minutes(m);
        assert!(!due(&conn, &talk, noon).unwrap());
        assert!(!due(&conn, &talk, later(59)).unwrap() && due(&conn, &talk, later(60)).unwrap());
        remember(&conn, later(60).timestamp(), Some("b"), "说了一句").unwrap();
        assert!(!due(&conn, &talk, later(200)).unwrap());
        assert!(due(&conn, &talk, later(24 * 60)).unwrap());
    }

    #[test]
    fn what_there_is_to_see_leaves_out_what_is_private() {
        let conn = db();
        let now = Local::now();
        assert!(lately(&conn, now).unwrap().is_empty());
        let ids: Vec<String> = bots::list(&conn).unwrap().into_iter().map(|b| b.id).collect();
        let g = team::create_group(&conn, "周末计划", &ids[..2], None, now.timestamp()).unwrap();
        team::post(&conn, &g.id, "user", None, "周六去爬山", true, now.timestamp()).unwrap();
        team::post(&conn, &g.id, "user", Some(&ids[0]), "其实想在家", true, now.timestamp()).unwrap();
        remember(&conn, now.timestamp(), Some(&ids[1]), "还没订车").unwrap();
        let seen = lately(&conn, now).unwrap();
        assert!(seen.contains("群聊「周末计划」（Lead、Scout）") && seen.contains("用户：周六去爬山") && !seen.contains("想在家"), "{seen}");
        assert!(seen.contains("不要再说") && seen.contains("Scout：还没订车"), "{seen}");
    }

    #[test]
    fn only_a_colleague_with_something_to_say_speaks() {
        let all = bots::list(&db()).unwrap();
        let reply = "```json\n{\"who\":\"@scout\",\"to\":[\"用户\"],\"say\":\"还没订车\"}\n```";
        let (bot, thought) = worth_it(reply, &all).unwrap();
        assert_eq!((bot.handle.as_str(), thought.to, thought.group.as_str()), ("Scout", vec!["用户".to_string()], ""));
        for none in ["{\"who\":\"\"}", "{\"who\":\"Scout\",\"say\":\" \"}", "{\"who\":\"Nobody\",\"say\":\"x\"}", "没有"] {
            assert!(worth_it(none, &all).is_none(), "{none}");
        }
    }
}
