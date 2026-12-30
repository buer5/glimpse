//! Agent Team: the lead splits a goal into task cards, idle colleagues claim them and work in
//! parallel (each in its own conversation, inheriting the bound Project when set), message each
//! other through the `Team` tool, accept mid-flight user steering and task retries, and the lead
//! writes the delivery report once the board is through. A team can also be a group that keeps
//! talking: see `group`.

use crate::engine::agent_tools::AgentMode;
use crate::llm::provider::{stream_completion_thinking, ChatMessageInput, StreamUsage, ThinkingLevel};
use crate::state::AppState;
use crate::storage::bots::{self, At, Bot};
use crate::storage::history::get_session_messages;
use crate::storage::projects;
use crate::storage::team::{self, Planned, Task};
use chrono::Utc;
use serde_json::Value;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Event carrying a team's id whenever its board changes.
const TEAM_UPDATED: &str = "glimpse://team";
const MAX_TASKS: usize = 8;
const TICK: Duration = Duration::from_millis(1500);
const RESULT_CHARS: usize = 4000;
const CUT: &str = "\n…（后面还有，完整的在这张卡的对话里）";
/// How much of a result a teammate at work gets to read.
const TOLD_CHARS: usize = 600;

#[path = "team_group.rs"]
pub mod group;

fn now() -> i64 {
    Utc::now().timestamp()
}

fn changed(app: &AppHandle, team_id: &str) {
    let _ = app.emit(TEAM_UPDATED, team_id.to_string());
}

/// Starts a team on `goal` with the colleagues `member_ids` (optionally bound to `project_id`);
/// returns the team's id. The work goes on in the background.
pub fn start(app: &AppHandle, goal: &str, member_ids: &[String], project_id: Option<&str>) -> Result<String, String> {
    let goal = goal.trim();
    if goal.is_empty() {
        return Err("先写下团队要完成的目标".into());
    }
    let st = app.state::<AppState>();
    let team = {
        let conn = st.db.lock().unwrap();
        let all = bots::list(&conn)?;
        let lead = all.iter().find(|b| b.handle.eq_ignore_ascii_case("Lead")).or_else(|| all.first()).ok_or("还没有任何 Bot")?;
        let members: Vec<String> = member_ids.iter().filter(|id| all.iter().any(|b| &b.id == *id)).cloned().collect();
        if members.is_empty() {
            return Err("至少选一个 Bot 来干活".into());
        }
        let project_id = match project_id.map(str::trim).filter(|p| !p.is_empty()) {
            Some(pid) => {
                if !projects::list(&conn)?.iter().any(|p| p.id == pid) {
                    return Err("绑定的项目不存在".into());
                }
                Some(pid)
            }
            None => None,
        };
        team::create(&conn, goal, &lead.id, &members, project_id, now())?
    };
    changed(app, &team.id);
    let app = app.clone();
    let id = team.id.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run(&app, &id).await {
            failed(&app, &id, &e);
        }
        changed(&app, &id);
    });
    Ok(team.id)
}

/// Stops a team: the board stays as it is and the colleagues' runs end.
pub fn stop(app: &AppHandle, team_id: &str) -> Result<(), String> {
    let sessions: Vec<String> = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        let t = team::get(&conn, team_id)?;
        if matches!(t.status.as_str(), "done" | "stopped" | "failed" | "open") {
            return Ok(());
        }
        if t.kind == "chat" {
            drop(conn);
            return group::hush(app, team_id);
        }
        team::set_status(&conn, team_id, "stopped", "你停下了这个团队", now())?;
        let mut sessions: Vec<String> = team::tasks(&conn, team_id)?
            .into_iter()
            .filter(|t| t.status == "in_progress")
            .filter_map(|t| t.session_id)
            .collect();
        sessions.extend(t.summary_session);
        sessions
    };
    for sid in sessions {
        crate::engine::agent::stop_run(app, &sid);
    }
    changed(app, team_id);
    Ok(())
}

/// Deletes a team, stopping it first. What its tasks left in the history and among the artifacts stays; the
/// conversations a group was followed in go with it.
pub fn delete(app: &AppHandle, team_id: &str) -> Result<(), String> {
    stop(app, team_id)?;
    let seats = team::seats(&app.state::<AppState>().inner().db.lock().unwrap(), team_id)?;
    let sessions: Vec<String> = seats.into_iter().map(|s| s.session_id).collect();
    for sid in &sessions {
        crate::engine::agent::dismiss_checkpoint(app, sid)?;
    }
    {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        team::delete(&conn, team_id)?;
        for sid in &sessions {
            crate::storage::history::delete_session(&conn, sid)?;
        }
    }
    crate::state::sessions_deleted(app, &sessions);
    changed(app, team_id);
    Ok(())
}

/// Sends a mid-flight instruction from the user to the whole team (`recipient: None`) or a
/// specific colleague (`recipient: Some(bot_id)`), steering active runs immediately and queuing
/// it on the team board for pending tasks.
pub fn steer(app: &AppHandle, team_id: &str, content: &str, recipient: Option<&str>) -> Result<String, String> {
    let content = content.trim();
    if content.is_empty() {
        return Err("先输入要补充给团队的说明".into());
    }
    let recipient = recipient.map(str::trim).filter(|r| !r.is_empty());
    let (live_sessions, target_label) = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        let t = team::get(&conn, team_id)?;
        let all = bots::list(&conn)?;
        let target_label = match recipient {
            None => "全体成员".to_string(),
            Some(bid) => {
                let bot = all.iter().find(|b| b.id == bid).ok_or("团队里找不到这位 Bot")?;
                format!("@{}", bot.handle)
            }
        };
        let mut live: Vec<String> = team::tasks(&conn, team_id)?
            .into_iter()
            .filter(|o| o.status == "in_progress")
            .filter(|o| recipient.is_none_or(|r| o.owner.as_deref() == Some(r)))
            .filter_map(|o| o.session_id)
            .collect();
        if t.status == "summarizing" && recipient.is_none_or(|r| r == t.lead_id) {
            if let Some(sid) = t.summary_session {
                live.push(sid);
            }
        }
        let note = format!("（用户的中途补充指示）{content}");
        let mut steered = 0usize;
        for sid in &live {
            if crate::engine::agent::steer_agent(app, sid, &note).is_ok() {
                steered += 1;
            }
        }
        let delivered = recipient.is_some() && steered > 0;
        team::post(&conn, team_id, "user", recipient, content, delivered, now())?;
        (steered, target_label)
    };
    changed(app, team_id);
    if live_sessions > 0 {
        Ok(format!("已传达给正在工作的 {target_label}"))
    } else {
        Ok(format!("已留言给 {target_label}，将在后续任务中生效"))
    }
}

/// Retries a failed task card (optionally reassigning to `assignee`: `None` keeps existing,
/// `Some("")` opens to any free colleague, `Some(bot_id)` assigns to that Bot). If the team was
/// already finished/stopped/failed, resumes the board coordinator loop.
pub fn retry_task(app: &AppHandle, team_id: &str, task_id: &str, assignee: Option<String>) -> Result<(), String> {
    let should_spawn = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        let t = team::get(&conn, team_id)?;
        let next_assignee: Option<Option<&str>> = assignee.as_deref().map(|a| {
            let trimmed = a.trim();
            if trimmed.is_empty() { None } else { Some(trimmed) }
        });
        if let Some(Some(bot_id)) = next_assignee {
            if !t.members.iter().any(|m| m == bot_id) {
                return Err("指定的 Bot 不在这个团队里".into());
            }
        }
        team::reset_task_for_retry(&conn, team_id, task_id, next_assignee, now())?;
        let idle = matches!(t.status.as_str(), "done" | "stopped" | "failed");
        if idle {
            team::set_status(&conn, team_id, "running", "", now())?;
        }
        idle
    };
    changed(app, team_id);
    if should_spawn {
        let app = app.clone();
        let id = team_id.to_string();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = run_board(&app, &id).await {
                failed(&app, &id, &e);
            }
            changed(&app, &id);
        });
    }
    Ok(())
}

/// Saves a team's delivery report as an Artifact so it can be edited and exported later.
pub fn save_as_artifact(app: &AppHandle, team_id: &str) -> Result<String, String> {
    let id = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        let b = team::board(&conn, team_id)?;
        let body = if !b.team.summary.trim().is_empty() {
            b.team.summary.clone()
        } else {
            let mut lines = vec![format!("# 团队任务：{}", b.team.goal)];
            for t in &b.tasks {
                lines.push(format!("\n## #{} {}（{}）\n{}", t.seq, t.subject, t.status, t.result));
            }
            lines.join("\n")
        };
        let title = format!("团队交付 · {}", b.team.goal.chars().take(48).collect::<String>());
        crate::storage::artifacts::add(&conn, &title, &body, None, b.team.summary_session.as_deref(), now())?
    };
    let _ = crate::events::life_updated(app);
    Ok(id)
}

fn failed(app: &AppHandle, team_id: &str, why: &str) {
    let _ = team::set_status(&app.state::<AppState>().inner().db.lock().unwrap(), team_id, "failed", why, now());
    crate::engine::notify::team_done(app, team_id);
}

fn status(app: &AppHandle, team_id: &str) -> Result<String, String> {
    Ok(team::get(&app.state::<AppState>().inner().db.lock().unwrap(), team_id)?.status)
}

fn load_team_context(app: &AppHandle, team_id: &str) -> Result<(String, Bot, Vec<Bot>, Option<String>, Option<String>), String> {
    let conn = app.state::<AppState>().inner().db.lock().unwrap();
    let t = team::get(&conn, team_id)?;
    let all = bots::list(&conn)?;
    let lead = all.iter().find(|b| b.id == t.lead_id).cloned().ok_or("总管不在了")?;
    let members: Vec<Bot> = all.into_iter().filter(|b| t.members.contains(&b.id)).collect();
    let project_brief = if let Some(pid) = t.project_id.as_deref() {
        projects::list(&conn)?.into_iter().find(|p| p.id == pid).map(|p| {
            let mems = projects::memories(&conn, &p.id).unwrap_or_default();
            let mut s = format!("所属项目：{}", p.name);
            if let Some(ws) = p.workspace.as_deref().filter(|w| !w.is_empty()) {
                s.push_str(&format!("\n项目目录：{ws}"));
            }
            if !p.instructions.trim().is_empty() {
                s.push_str(&format!("\n项目说明：{}", p.instructions.trim()));
            }
            if !mems.is_empty() {
                let items: Vec<String> = mems.iter().take(8).map(|m| format!("- {}", m.content)).collect();
                s.push_str(&format!("\n项目记忆：\n{}", items.join("\n")));
            }
            s
        })
    } else {
        None
    };
    Ok((t.goal, lead, members, t.project_id, project_brief))
}

async fn run(app: &AppHandle, team_id: &str) -> Result<(), String> {
    let (goal, lead, members, _project_id, project_brief) = load_team_context(app, team_id)?;
    let plan = plan(app, &goal, &lead, &members, project_brief.as_deref()).await?;
    if status(app, team_id)? == "stopped" {
        return Ok(());
    }
    {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        team::add_tasks(&conn, team_id, &plan, now())?;
        team::set_status(&conn, team_id, "running", "", now())?;
    }
    changed(app, team_id);
    run_board(app, team_id).await
}

async fn run_board(app: &AppHandle, team_id: &str) -> Result<(), String> {
    let (goal, lead, members, project_id, _project_brief) = load_team_context(app, team_id)?;
    loop {
        if status(app, team_id)? == "stopped" {
            return Ok(());
        }
        let mut moved = settle_finished(app, team_id, &members)?;
        let tasks = team::tasks(&app.state::<AppState>().inner().db.lock().unwrap(), team_id)?;
        for bot in &members {
            if tasks.iter().any(|t| t.status == "in_progress" && t.owner.as_deref() == Some(&bot.id)) {
                continue;
            }
            let claimed = team::claim_next(&app.state::<AppState>().inner().db.lock().unwrap(), team_id, &bot.id, now())?;
            if let Some(task) = claimed {
                begin(app, team_id, &goal, bot, &members, &task, project_id.as_deref())?;
                moved = true;
            }
        }
        let tasks = team::tasks(&app.state::<AppState>().inner().db.lock().unwrap(), team_id)?;
        if !tasks.iter().any(|t| t.status == "in_progress") {
            let stranded = team::fail_stranded(&app.state::<AppState>().inner().db.lock().unwrap(), team_id, now())?;
            let pending = tasks.iter().filter(|t| t.status == "pending").count();
            if pending == stranded {
                break;
            }
            // Tasks meant for a colleague who is not on the team: anyone may take them.
            if !moved && stranded == 0 {
                let conn = app.state::<AppState>().inner().db.lock().unwrap();
                conn.execute("UPDATE team_tasks SET assignee = NULL WHERE team_id = ?1 AND status = 'pending'", [team_id])
                    .map_err(|e| e.to_string())?;
            }
        }
        if moved {
            changed(app, team_id);
        }
        tokio::time::sleep(TICK).await;
    }
    changed(app, team_id);
    summarize(app, team_id, &goal, &lead, &members, project_id.as_deref()).await
}

/// Books what a call outside any conversation used.
pub(super) fn count(app: &AppHandle, usage: &StreamUsage) {
    use crate::storage::ledger::{source, Origin};
    let _ = crate::llm::quota::record_usage(&app.state::<AppState>().inner().db.lock().unwrap(), usage, false, Origin { source: source::AGENT, session_id: None });
}

/// The lead's plan for `goal`, asked for as JSON.
async fn plan(app: &AppHandle, goal: &str, lead: &Bot, members: &[Bot], project_brief: Option<&str>) -> Result<Vec<Planned>, String> {
    let st = app.state::<AppState>();
    let (cfg, _, api_key) = crate::commands::resolve_model_and_key(&st)?;
    let model = if lead.tier == "light" { cfg.light_model.clone() } else { cfg.deep_model.clone() };
    let roster = members
        .iter()
        .map(|b| format!("- {}（{}，{}）：{}", b.handle, b.name, mode_label(b.mode), b.rules.chars().take(160).collect::<String>()))
        .collect::<Vec<_>>()
        .join("\n");
    let system = format!(
        "你是团队总管 @{}。把用户的目标拆成 1 到 {MAX_TASKS} 张任务卡，交给下面的队员并行去做。\n\
         先在心里想清楚，不写出来：用户最后要拿到什么、怎么算做成；哪些事情还不知道、要先查；哪些可以同时做；最容易出错的是哪一步、谁来把关。\n\
         要求：\n\
         - 卡的数量由目标决定：一个人一次能做完的就一张，不为了凑人数拆开。\n\
         - 每张卡能独立完成、能交出结果。队员只看得到自己这张卡、团队目标和前置任务的结果，所以 description 要写全：背景和已知的事实、要做什么、交出什么、做到什么算完。\n\
         - 能并行的不要串起来，必须等前面结果的才写 blocked_by；不同的卡不改同一个文件。\n\
         - 按各人负责的事指定 assignee；只读的队员不派写文件的活；改了东西的，后面要有一张卡来验证或审查。\n\
         队员：\n{roster}\n\n\
         只输出 JSON，不要别的文字：{{\"tasks\":[{{\"subject\":\"简短标题\",\"description\":\"要做什么、交付什么、做完的标准\",\"blocked_by\":[前置任务的序号，从 1 开始],\"assignee\":\"指定的队员称呼，可省略\"}}]}}",
        lead.handle
    );
    let user_content = match project_brief {
        Some(pb) => format!("{pb}\n\n目标：{goal}"),
        None => format!("目标：{goal}"),
    };
    let say = |role: &str, content: String| ChatMessageInput { role: role.into(), content, image: None };
    let mut talk = vec![say("user", user_content)];
    let mut again = true;
    let mut tasks = loop {
        let (reply, usage) =
            stream_completion_thinking(&st.http_client, cfg.provider, &cfg.base_url, &api_key, &model, &system, &talk, Some(ThinkingLevel::Medium), |_| {}).await?;
        count(app, &usage);
        match parse_plan(&reply) {
            Ok(tasks) => break tasks,
            // Told what was wrong with it, it gets one more try.
            Err(e) if std::mem::take(&mut again) && !reply.trim().is_empty() => {
                talk.push(say("assistant", reply));
                talk.push(say("user", format!("{e}。按要求的格式重新输出一遍，只要 JSON。")));
            }
            Err(e) => return Err(e),
        }
    };
    for t in &mut tasks {
        t.assignee = t
            .assignee
            .as_deref()
            .and_then(|h| members.iter().find(|b| b.handle.eq_ignore_ascii_case(h.trim_start_matches('@'))))
            .map(|b| b.id.clone());
    }
    Ok(tasks)
}

fn mode_label(mode: AgentMode) -> &'static str {
    match mode {
        AgentMode::ReadOnly | AgentMode::Plan => "只读",
        _ => "能改文件",
    }
}

fn parse_plan(reply: &str) -> Result<Vec<Planned>, String> {
    let start = reply.find('{').ok_or("总管没有给出任务清单")?;
    let end = reply.rfind('}').ok_or("总管没有给出任务清单")?;
    let value: Value = serde_json::from_str(&reply[start..=end]).map_err(|e| format!("总管的任务清单看不懂：{e}"))?;
    let tasks: Vec<Planned> = serde_json::from_value(value["tasks"].clone()).map_err(|e| format!("总管的任务清单看不懂：{e}"))?;
    let tasks: Vec<Planned> = tasks.into_iter().filter(|t| !t.subject.trim().is_empty()).take(MAX_TASKS).collect();
    if tasks.is_empty() {
        return Err("总管没有拆出任务".into());
    }
    Ok(tasks)
}

/// Hands `task` to `bot` in a conversation of its own (bound to `project_id` when set).
fn begin(
    app: &AppHandle,
    team_id: &str,
    goal: &str,
    bot: &Bot,
    members: &[Bot],
    task: &Task,
    project_id: Option<&str>,
) -> Result<(), String> {
    let st = app.state::<AppState>();
    let (inputs, inbox) = {
        let conn = st.db.lock().unwrap();
        let all = team::tasks(&conn, team_id)?;
        let inputs: Vec<String> = all
            .iter()
            .filter(|t| task.blocked_by.contains(&t.seq))
            .map(|t| format!("#{} {}：\n{}", t.seq, t.subject, t.result))
            .collect();
        (inputs, team::take_inbox(&conn, team_id, &bot.id)?)
    };
    let handle_of = |id: &str| {
        if id == "user" {
            return "用户".to_string();
        }
        members.iter().find(|b| b.id == id).map_or("总管".to_string(), |b| format!("@{}", b.handle))
    };
    let mates: Vec<String> = members.iter().filter(|b| b.id != bot.id).map(|b| format!("@{}（{}）", b.handle, b.name)).collect();
    let mut text = format!(
        "@{} 【团队任务 #{}】{}\n{}\n\n团队目标：{goal}",
        bot.handle, task.seq, task.subject, task.description
    );
    if !inputs.is_empty() {
        text.push_str(&format!("\n\n前置任务的结果：\n{}", inputs.join("\n\n")));
    }
    if !inbox.is_empty() {
        text.push_str("\n\n给你的留言：");
        for m in &inbox {
            text.push_str(&format!("\n- {}：{}", handle_of(&m.sender), m.content));
        }
    }
    if !mates.is_empty() {
        text.push_str(&format!("\n\n同时在做别的卡的队友：{}", mates.join("、")));
    }
    let session = crate::engine::agent::start_team_run(app.clone(), None, text, bot.mode, project_id, At::Board)?;
    let conn = st.db.lock().unwrap();
    team::set_task_session(&conn, &task.id, &session)?;
    bots::set_thread(&conn, &session, &bot.id)?;
    crate::storage::history::rename_session(&conn, &session, &format!("#{} {}", task.seq, task.subject))?;
    Ok(())
}

fn running(app: &AppHandle, session_id: &str) -> bool {
    app.state::<AppState>().inner().runtime.lock().unwrap().agent_runs.contains_key(session_id)
}

/// What a run said from message `from` of its conversation on, step by step, and how many tools it used for that.
fn spoken(app: &AppHandle, session_id: &str, from: usize) -> Result<(Vec<String>, usize), String> {
    let list = get_session_messages(&app.state::<AppState>().inner().db.lock().unwrap(), session_id)?;
    let run = &list[from.min(list.len())..];
    let said = run.iter().filter(|m| m.role == "assistant").map(|m| crate::engine::agent_tools::parse_tool_blocks(&m.content).0.trim().to_string());
    Ok((said.filter(|s| !s.is_empty()).collect(), run.iter().filter(|m| m.role == "tool").count()))
}

/// The reply that ended a run: what it said after its last tool call, or else the last thing it said.
fn last_reply(app: &AppHandle, session_id: &str) -> Result<Option<String>, String> {
    let list = get_session_messages(&app.state::<AppState>().inner().db.lock().unwrap(), session_id)?;
    Ok(closing_words(&list))
}

fn closing_words(list: &[crate::storage::history::MessageItem]) -> Option<String> {
    let mut said: Vec<String> = Vec::new();
    for m in list.iter().rev().take_while(|m| m.role != "user") {
        if m.role == "tool" && !said.is_empty() {
            break;
        }
        if m.role == "assistant" {
            let text = crate::engine::agent_tools::parse_tool_blocks(&m.content).0.trim().to_string();
            // Said again in other words around it, once is enough.
            if !text.is_empty() && !said.iter().any(|s| s.contains(&text)) {
                said.insert(0, text);
            }
        }
    }
    (!said.is_empty()).then(|| said.join("\n\n"))
}

/// `text` in at most `most` characters, saying so when some of it is missing.
fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}{CUT}", &text[..end]),
        None => text.to_string(),
    }
}

/// Records the tasks whose runs have ended and tells the colleagues still at work; true when any did.
fn settle_finished(app: &AppHandle, team_id: &str, members: &[Bot]) -> Result<bool, String> {
    let tasks = team::tasks(&app.state::<AppState>().inner().db.lock().unwrap(), team_id)?;
    let mut any = false;
    for t in tasks.iter().filter(|t| t.status == "in_progress") {
        let Some(sid) = t.session_id.as_deref() else { continue };
        if running(app, sid) {
            continue;
        }
        let broke_off = crate::engine::agent::get_checkpoint(&app.state::<AppState>().inner().db.lock().unwrap(), sid)?.is_some_and(|c| c.status == "interrupted");
        let (status, result) = match last_reply(app, sid)? {
            Some(reply) if broke_off => ("failed", cut(&format!("中途断了，只写到这里：{reply}"), RESULT_CHARS)),
            Some(reply) => ("completed", cut(&reply, RESULT_CHARS)),
            None => ("failed", "没有交出结果就结束了".to_string()),
        };
        team::finish_task(&app.state::<AppState>().inner().db.lock().unwrap(), &t.id, status, &result, now())?;
        if status == "completed" {
            let who = t.owner.as_deref().and_then(|id| members.iter().find(|b| b.id == id)).map_or(String::new(), |b| format!("@{} ", b.handle));
            let note = format!(
                "（队友 {who}刚做完 #{} {}，供你参考，不是用户说的）{}\n\n接着做你自己的这张卡，最后照样写清它的完整结果。",
                t.seq,
                t.subject,
                result.chars().take(TOLD_CHARS).collect::<String>()
            );
            // Those still at work hear of it at once; one that is just through no longer needs to.
            for mate in tasks.iter().filter(|o| o.status == "in_progress" && o.id != t.id) {
                if let Some(sid) = &mate.session_id {
                    let _ = crate::engine::agent::steer_agent(app, sid, &note);
                }
            }
        }
        any = true;
    }
    Ok(any)
}

/// The lead's report on the whole board, written in a conversation of its own.
async fn summarize(
    app: &AppHandle,
    team_id: &str,
    goal: &str,
    lead: &Bot,
    members: &[Bot],
    project_id: Option<&str>,
) -> Result<(), String> {
    let (tasks, to_lead) = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        team::set_status(&conn, team_id, "summarizing", "", now())?;
        (team::tasks(&conn, team_id)?, team::take_inbox(&conn, team_id, &lead.id)?)
    };
    changed(app, team_id);
    let handle_of = |id: &str| {
        if id == "user" {
            return "用户".to_string();
        }
        members.iter().find(|b| b.id == id).map_or(String::new(), |b| format!("@{}", b.handle))
    };
    let mut text = format!("@{} 【团队汇总】团队目标：{goal}\n\n各任务结果：", lead.handle);
    for t in &tasks {
        let who = t.owner.as_deref().map(handle_of).unwrap_or_default();
        let state = if t.status == "completed" { "完成" } else { "没完成" };
        text.push_str(&format!("\n\n#{} {}（{who} · {state}）\n{}", t.seq, t.subject, t.result));
    }
    if !to_lead.is_empty() {
        text.push_str("\n\n给总管的留言与补充：");
        for m in &to_lead {
            text.push_str(&format!("\n- {}：{}", handle_of(&m.sender), m.content));
        }
    }
    text.push_str(
        "\n\n任务都结束了，现在由你给用户写交付说明，不再派活，也不用留言。先核对：几张卡的说法有没有对不上的，要紧的产出（文件、数字、结论）自己打开看一眼，不照抄队员的说法。\
         再写：第一句说目标做到了什么程度；然后是产出在哪；最后是没做完的、没验证的和有风险的，没有就不写。按用户的目标来组织，不按卡片逐张汇报。",
    );
    let session = crate::engine::agent::start_team_run(app.clone(), None, text, bots::stricter(lead.mode, AgentMode::ReadOnly), project_id, At::Board)?;
    {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        bots::set_thread(&conn, &session, &lead.id)?;
        crate::storage::history::rename_session(&conn, &session, &format!("团队汇总 · {}", goal.chars().take(20).collect::<String>()))?;
        team::set_summary(&conn, team_id, "", Some(&session), now())?;
    }
    changed(app, team_id);
    while running(app, &session) {
        if status(app, team_id)? == "stopped" {
            return Ok(());
        }
        tokio::time::sleep(TICK).await;
    }
    let summary = last_reply(app, &session)?.unwrap_or_else(|| "总管没有写出汇总".into());
    let conn = app.state::<AppState>().inner().db.lock().unwrap();
    team::set_summary(&conn, team_id, &summary, None, now())?;
    team::set_status(&conn, team_id, "done", "", now())?;
    drop(conn);
    crate::engine::notify::team_done(app, team_id);
    Ok(())
}

/// The colleague at work in a conversation nobody called it in, such as a routine of its own.
static SPEAKING_AS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, String>>> = std::sync::LazyLock::new(Default::default);

/// While this is held, what is done in the conversation is done by that colleague.
pub struct SpeaksAs(String);

pub fn speak_as(session_id: &str, bot_id: &str) -> SpeaksAs {
    SPEAKING_AS.lock().unwrap().insert(session_id.into(), bot_id.into());
    SpeaksAs(session_id.into())
}

impl Drop for SpeaksAs {
    fn drop(&mut self) {
        SPEAKING_AS.lock().unwrap().remove(&self.0);
    }
}

/// The `Team` tool, for a colleague working on a team task: `board` shows the task board and its
/// messages, `message` writes to a teammate (`to`: a handle, or `all`). In a group it is `group::tool`; `chat` begins to
/// talk in one.
pub fn tool(app: &AppHandle, session_id: Option<&str>, call: &crate::engine::assistant::Call) -> Result<String, String> {
    let st = app.state::<AppState>();
    let conn = st.db.lock().unwrap();
    if let Some((id, me)) = session_id.map(|sid| team::seat_of_session(&conn, sid)).transpose()?.flatten() {
        drop(conn);
        return group::tool(app, &id, &me, call);
    }
    let task = session_id.map(|sid| team::task_of_session(&conn, sid)).transpose()?.flatten();
    if call.action() == "chat" {
        let own = session_id.and_then(|sid| SPEAKING_AS.lock().unwrap().get(sid).cloned()).or_else(|| task.as_ref()?.owner.clone());
        let me = match own {
            Some(id) => Some(bots::get(&conn, &id)?),
            None => session_id.map(|sid| bots::speaker(&conn, sid)).transpose()?.flatten(),
        };
        drop(conn);
        let me = me.ok_or("只有 Bot 能自己去找人聊")?;
        return group::reach(app, &me, call.str("to").unwrap_or(""), call.str("group"), call.str("content").unwrap_or(""));
    }
    let task = task.ok_or("board 和 message 只能在团队任务和群聊里用；要找人聊用 chat")?;
    let t = team::get(&conn, &task.team_id)?;
    let all = bots::list(&conn)?;
    let me = task.owner.clone().unwrap_or_default();
    let handle_of = |id: &str| {
        if id == "user" {
            return "用户".to_string();
        }
        all.iter().find(|b| b.id == id).map_or("?".to_string(), |b| format!("@{}", b.handle))
    };
    match call.action() {
        "message" => {
            let content = call.str("content").unwrap_or("");
            let to = call.str("to").unwrap_or("all").trim_start_matches(['@', '＠']);
            let recipient = if to.eq_ignore_ascii_case("all") {
                None
            } else {
                let bot = all
                    .iter()
                    .find(|b| b.handle.eq_ignore_ascii_case(to) && (t.members.contains(&b.id) || b.id == t.lead_id))
                    .ok_or_else(|| format!("团队里没有 @{to}"))?;
                Some(bot.id.clone())
            };
            // A teammate at work reads it right away; the others find it with their next task.
            let live: Vec<String> = team::tasks(&conn, &t.id)?
                .into_iter()
                .filter(|o| o.status == "in_progress" && o.owner.as_deref() != Some(&me))
                .filter(|o| recipient.as_deref().is_none_or(|r| o.owner.as_deref() == Some(r)))
                .filter_map(|o| o.session_id)
                .collect();
            let note = format!("（队友 {} 的留言，不是用户说的）{content}", handle_of(&me));
            let delivered = recipient.is_some() && live.iter().any(|sid| crate::engine::agent::steer_agent(app, sid, &note).is_ok());
            if recipient.is_none() {
                for sid in &live {
                    let _ = crate::engine::agent::steer_agent(app, sid, &note);
                }
            }
            team::post(&conn, &t.id, &me, recipient.as_deref(), content, delivered, now())?;
            drop(conn);
            changed(app, &t.id);
            let to = recipient.as_deref().map_or("所有队友".to_string(), handle_of);
            Ok(if delivered || (recipient.is_none() && !live.is_empty()) {
                format!("已留言给 {to}，对方正在干活，马上能看到")
            } else {
                format!("已留言给 {to}，对方下次领任务时会看到")
            })
        }
        _ => {
            let mut out = vec![format!("团队目标：{}", t.goal), "任务板：".to_string()];
            for o in team::tasks(&conn, &t.id)? {
                let who = o.owner.as_deref().map(handle_of).unwrap_or_else(|| "待领取".into());
                let state = match o.status.as_str() {
                    "pending" => "待领取",
                    "in_progress" => "进行中",
                    "completed" => "完成",
                    _ => "没完成",
                };
                let mut line = format!("- #{} {}（{who} · {state}）", o.seq, o.subject);
                if o.status == "completed" {
                    line.push_str(&format!("：{}", o.result.chars().take(200).collect::<String>()));
                }
                out.push(line);
            }
            let inbox = team::take_inbox(&conn, &t.id, &me)?;
            if !inbox.is_empty() {
                out.push("给你的留言：".into());
                out.extend(inbox.iter().map(|m| format!("- {}：{}", handle_of(&m.sender), m.content)));
            }
            Ok(out.join("\n"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_is_all_that_was_said_after_the_last_tool() {
        let list = |rows: &[(&str, &str)]| -> Vec<crate::storage::history::MessageItem> {
            rows.iter().map(|(role, content)| crate::storage::history::MessageItem { id: String::new(), session_id: String::new(), role: role.to_string(), content: content.to_string(), created_at: 0 }).collect()
        };
        let long = [("user", "做"), ("assistant", "我先看看"), ("tool", "{}"), ("assistant", "改好了三个文件：a、b、c"), ("assistant", "测试也过了")];
        assert_eq!(closing_words(&list(&long)).unwrap(), "改好了三个文件：a、b、c\n\n测试也过了");
        // Ended on a tool, the last thing said counts.
        assert_eq!(closing_words(&list(&long[..3])).unwrap(), "我先看看");
        assert_eq!(closing_words(&list(&[("assistant", "上一轮"), ("user", "再来")])), None);
    }

    #[test]
    fn the_plan_is_read_from_the_leads_reply() {
        let reply = "好的：\n```json\n{\"tasks\":[{\"subject\":\"调研\",\"description\":\"查资料\"},{\"subject\":\"实现\",\"blocked_by\":[1],\"assignee\":\"@Builder\"},{\"subject\":\" \"}]}\n```";
        let plan = parse_plan(reply).unwrap();
        assert_eq!(plan.len(), 2);
        assert_eq!((plan[1].blocked_by.clone(), plan[1].assignee.as_deref()), (vec![1], Some("@Builder")));
        assert_eq!((cut("交付", 2), cut("交付物", 2)), ("交付".to_string(), format!("交付{CUT}")));
        assert!(parse_plan("没法拆").is_err());
        assert!(parse_plan("{\"tasks\":[]}").is_err());
    }
}
