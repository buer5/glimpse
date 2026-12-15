//! Agent Team: the lead splits a goal into task cards, idle colleagues claim them and work in
//! parallel (each in its own conversation), message each other through the `Team` tool, and the
//! lead writes the report once the board is through.

use crate::engine::agent_tools::AgentMode;
use crate::llm::provider::{stream_completion, ChatMessageInput};
use crate::state::AppState;
use crate::storage::bots::{self, Bot};
use crate::storage::history::get_session_messages;
use crate::storage::team::{self, Planned, Task};
use chrono::Utc;
use serde_json::Value;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Event carrying a team's id whenever its board changes.
const TEAM_UPDATED: &str = "glimpse://team";
const MAX_TASKS: usize = 8;
const TICK: Duration = Duration::from_millis(1500);
const RESULT_CHARS: usize = 1500;

fn now() -> i64 {
    Utc::now().timestamp()
}

fn changed(app: &AppHandle, team_id: &str) {
    let _ = app.emit(TEAM_UPDATED, team_id.to_string());
}

/// Starts a team on `goal` with the colleagues `member_ids`; returns the team's id. The work goes
/// on in the background.
pub fn start(app: &AppHandle, goal: &str, member_ids: &[String]) -> Result<String, String> {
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
        team::create(&conn, goal, &lead.id, &members, now())?
    };
    changed(app, &team.id);
    let app = app.clone();
    let id = team.id.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run(&app, &id).await {
            let _ = team::set_status(&app.state::<AppState>().inner().db.lock().unwrap(), &id, "failed", &e, now());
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
        if matches!(t.status.as_str(), "done" | "stopped" | "failed") {
            return Ok(());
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

fn status(app: &AppHandle, team_id: &str) -> Result<String, String> {
    Ok(team::get(&app.state::<AppState>().inner().db.lock().unwrap(), team_id)?.status)
}

async fn run(app: &AppHandle, team_id: &str) -> Result<(), String> {
    let (goal, lead, members) = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        let t = team::get(&conn, team_id)?;
        let all = bots::list(&conn)?;
        let lead = all.iter().find(|b| b.id == t.lead_id).cloned().ok_or("总管不在了")?;
        let members: Vec<Bot> = all.into_iter().filter(|b| t.members.contains(&b.id)).collect();
        (t.goal, lead, members)
    };
    let plan = plan(app, &goal, &lead, &members).await?;
    if status(app, team_id)? == "stopped" {
        return Ok(());
    }
    {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        team::add_tasks(&conn, team_id, &plan, now())?;
        team::set_status(&conn, team_id, "running", "", now())?;
    }
    changed(app, team_id);

    loop {
        if status(app, team_id)? == "stopped" {
            return Ok(());
        }
        let mut moved = settle_finished(app, team_id)?;
        let tasks = team::tasks(&app.state::<AppState>().inner().db.lock().unwrap(), team_id)?;
        for bot in &members {
            if tasks.iter().any(|t| t.status == "in_progress" && t.owner.as_deref() == Some(&bot.id)) {
                continue;
            }
            let claimed = team::claim_next(&app.state::<AppState>().inner().db.lock().unwrap(), team_id, &bot.id, now())?;
            if let Some(task) = claimed {
                begin(app, team_id, &goal, bot, &members, &task)?;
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
    summarize(app, team_id, &goal, &lead, &members).await
}

/// The lead's plan for `goal`, asked for as JSON.
async fn plan(app: &AppHandle, goal: &str, lead: &Bot, members: &[Bot]) -> Result<Vec<Planned>, String> {
    let st = app.state::<AppState>();
    let (cfg, _, api_key) = crate::commands::resolve_model_and_key(&st)?;
    let model = if lead.tier == "light" { cfg.light_model.clone() } else { cfg.deep_model.clone() };
    let roster = members
        .iter()
        .map(|b| format!("- {}（{}，{}）：{}", b.handle, b.name, mode_label(b.mode), b.rules.chars().take(160).collect::<String>()))
        .collect::<Vec<_>>()
        .join("\n");
    let system = format!(
        "你是团队总管 @{}。把用户的目标拆成 2 到 {MAX_TASKS} 张任务卡，交给下面的队员并行去做。\n\
         要求：每张卡是一个能独立完成、能交出结果的工作；能并行的不要串起来，必须等前面结果的才写 blocked_by；\
         不同的卡尽量不改同一个文件；调研、实现、审查分开；只读的队员不要派写文件的活。\n\
         队员：\n{roster}\n\n\
         只输出 JSON，不要别的文字：{{\"tasks\":[{{\"subject\":\"简短标题\",\"description\":\"要做什么、交付什么、做完的标准\",\"blocked_by\":[前置任务的序号，从 1 开始],\"assignee\":\"指定的队员称呼，可省略\"}}]}}",
        lead.handle
    );
    let msg = ChatMessageInput { role: "user".into(), content: format!("目标：{goal}"), image: None };
    let (reply, _) = stream_completion(&st.http_client, cfg.provider, &cfg.base_url, &api_key, &model, &system, &[msg], |_| {}).await?;
    let mut tasks = parse_plan(&reply)?;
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

/// Hands `task` to `bot` in a conversation of its own.
fn begin(app: &AppHandle, team_id: &str, goal: &str, bot: &Bot, members: &[Bot], task: &Task) -> Result<(), String> {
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
    let handle_of = |id: &str| members.iter().find(|b| b.id == id).map_or("总管".to_string(), |b| format!("@{}", b.handle));
    let mates: Vec<String> = members.iter().filter(|b| b.id != bot.id).map(|b| format!("@{}", b.handle)).collect();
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
    text.push_str(&format!(
        "\n\n这是团队任务：只做这张卡，做完在回复里写清结果（做了什么、产出在哪、还有什么问题）。\
         需要队友（{}）配合或要告诉他们什么，用 Team 工具留言；不要在回复最后写「@称呼」转交。",
        if mates.is_empty() { "暂无".to_string() } else { mates.join("、") }
    ));
    let session = crate::engine::agent::start_team_run(app.clone(), text, bot.mode)?;
    let conn = st.db.lock().unwrap();
    team::set_task_session(&conn, &task.id, &session)?;
    bots::set_thread(&conn, &session, &bot.id)?;
    crate::storage::history::rename_session(&conn, &session, &format!("#{} {}", task.seq, task.subject))?;
    Ok(())
}

fn running(app: &AppHandle, session_id: &str) -> bool {
    app.state::<AppState>().inner().runtime.lock().unwrap().agent_runs.contains_key(session_id)
}

/// The reply that ended a run: the last assistant message after the last user message.
fn last_reply(app: &AppHandle, session_id: &str) -> Result<Option<String>, String> {
    let list = get_session_messages(&app.state::<AppState>().inner().db.lock().unwrap(), session_id)?;
    let reply = list
        .iter()
        .rev()
        .take_while(|m| m.role != "user")
        .find(|m| m.role == "assistant")
        .map(|m| crate::engine::agent_tools::parse_tool_blocks(&m.content).0.trim().to_string())
        .filter(|r| !r.is_empty());
    Ok(reply)
}

/// Records the tasks whose runs have ended; true when any did.
fn settle_finished(app: &AppHandle, team_id: &str) -> Result<bool, String> {
    let tasks = team::tasks(&app.state::<AppState>().inner().db.lock().unwrap(), team_id)?;
    let mut any = false;
    for t in tasks.iter().filter(|t| t.status == "in_progress") {
        let Some(sid) = t.session_id.as_deref() else { continue };
        if running(app, sid) {
            continue;
        }
        let (status, result) = match last_reply(app, sid)? {
            Some(reply) => ("completed", reply.chars().take(RESULT_CHARS).collect::<String>()),
            None => ("failed", "没有交出结果就结束了".to_string()),
        };
        team::finish_task(&app.state::<AppState>().inner().db.lock().unwrap(), &t.id, status, &result, now())?;
        any = true;
    }
    Ok(any)
}

/// The lead's report on the whole board, written in a conversation of its own.
async fn summarize(app: &AppHandle, team_id: &str, goal: &str, lead: &Bot, members: &[Bot]) -> Result<(), String> {
    let (tasks, to_lead) = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        team::set_status(&conn, team_id, "summarizing", "", now())?;
        (team::tasks(&conn, team_id)?, team::take_inbox(&conn, team_id, &lead.id)?)
    };
    changed(app, team_id);
    let handle_of = |id: &str| members.iter().find(|b| b.id == id).map_or(String::new(), |b| format!("@{}", b.handle));
    let mut text = format!("@{} 【团队汇总】团队目标：{goal}\n\n各任务结果：", lead.handle);
    for t in &tasks {
        let who = t.owner.as_deref().map(handle_of).unwrap_or_default();
        let state = if t.status == "completed" { "完成" } else { "没完成" };
        text.push_str(&format!("\n\n#{} {}（{who} · {state}）\n{}", t.seq, t.subject, t.result));
    }
    if !to_lead.is_empty() {
        text.push_str("\n\n队员给你的留言：");
        for m in &to_lead {
            text.push_str(&format!("\n- {}：{}", handle_of(&m.sender), m.content));
        }
    }
    text.push_str("\n\n请核对这些结果，给用户写一份交付说明：目标完成到什么程度、产出在哪、还有什么没做或有风险。不要再派活。");
    let session = crate::engine::agent::start_team_run(app.clone(), text, bots::stricter(lead.mode, AgentMode::ReadOnly))?;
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
    Ok(())
}

/// The `Team` tool, for a colleague working on a team task: `board` shows the task board and its
/// messages, `message` writes to a teammate (`to`: a handle, or `all`).
pub fn tool(app: &AppHandle, session_id: Option<&str>, call: &crate::engine::assistant::Call) -> Result<String, String> {
    let st = app.state::<AppState>();
    let conn = st.db.lock().unwrap();
    let task = session_id
        .map(|sid| team::task_of_session(&conn, sid))
        .transpose()?
        .flatten()
        .ok_or("Team 只能在团队任务里用")?;
    let t = team::get(&conn, &task.team_id)?;
    let all = bots::list(&conn)?;
    let me = task.owner.clone().unwrap_or_default();
    let handle_of = |id: &str| all.iter().find(|b| b.id == id).map_or("?".to_string(), |b| format!("@{}", b.handle));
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
    fn the_plan_is_read_from_the_leads_reply() {
        let reply = "好的：\n```json\n{\"tasks\":[{\"subject\":\"调研\",\"description\":\"查资料\"},{\"subject\":\"实现\",\"blocked_by\":[1],\"assignee\":\"@Builder\"},{\"subject\":\" \"}]}\n```";
        let plan = parse_plan(reply).unwrap();
        assert_eq!(plan.len(), 2);
        assert_eq!((plan[1].blocked_by.clone(), plan[1].assignee.as_deref()), (vec![1], Some("@Builder")));
        assert!(parse_plan("没法拆").is_err());
        assert!(parse_plan("{\"tasks\":[]}").is_err());
    }
}
