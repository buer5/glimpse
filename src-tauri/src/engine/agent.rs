//! Agent loop, modelled on the gather → act → verify loop of coding agents: the model replies,
//! any ```` ```tool ```` blocks are checked against the mode's permission matrix (asking the
//! user when needed), executed, and their results fed back until the model answers without
//! calling a tool.

use crate::engine::agent_tools::{
    decide, decide_connected, execute, parse_calls, parse_tool_blocks, resolve_path, spill, walk_files, AgentMode,
    Decision, ToolCall, ToolClass,
};
use crate::engine::connectors::Toolset;
use crate::llm::prompts::{
    agent_session_update, build_agent_prompt, build_subagent_prompt, AgentContext, SkillInfo, COMPACT_PROMPT,
};
use crate::llm::provider::{estimate_tokens, stream_completion, ChatMessageInput};
use crate::llm::quota::record_usage;
use crate::state::{emit_state, AppState, Answer, Approval, WAITING_HINT};
use crate::storage::history::{
    append_message, create_session_with_message, get_session_messages, MessageItem, ORIGIN_USER,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;
use uuid::Uuid;

/// Guards against a model that never stops calling tools.
const MAX_STEPS: usize = 150;
/// The same for a subagent, which only looks things up.
const SUBAGENT_MAX_STEPS: usize = 30;
const SUBAGENT_WRAP_UP: &str = "[系统提示] 查找的步数用完了，这次直接依据上面的结果写汇报，不要再调用工具。";
/// Past this many estimated tokens of prompt the conversation is summarised before the next
/// call, well under the context window of the models people configure here.
pub(crate) const COMPACT_AT_TOKENS: usize = 48_000;
/// How often in a row one run may push a model that said what it would do but called no tool;
/// past that, what it said is taken as its answer.
const MAX_NUDGES: usize = 3;
const NUDGE: &str = "[系统提示] 上一条回复里没有 tool 代码块，所以什么都没有执行。说要做的事，要在同一条回复里写出 tool 代码块才会执行，例如：\n```tool\n{\"tool\": \"List\", \"path\": \".\"}\n```\n现在直接输出下一步的 tool 代码块；全部做完了，就调用 Finish 结束本轮，summary 写给用户的最终汇报。";
const FINISH_WITH_OTHERS: &str = "Finish 和其他工具写在了同一条回复里。上面的工具已经执行，请先看结果；确认全部完成后，再单独调用 Finish。";
/// Files above this size mentioned with `@` are left for the agent to open in parts.
const MENTION_MAX_BYTES: u64 = 5 * 1024 * 1024;
/// Project instructions read from the workspace root.
const PROJECT_DOCS: &[&str] = &["AGENTS.md", "CLAUDE.md"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AgentStatus {
    Off,
    Running,
    WaitingApproval,
}

/// One tool call as shown in the chat and stored in history (`role = "tool"`, JSON content).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCard {
    pub id: String,
    pub tool: String,
    pub summary: String,
    pub detail: Option<String>,
    /// running · pending · done · error · denied
    pub status: String,
    pub output: Option<String>,
    /// Why it ran or stopped without asking, e.g. "工作区内自动通过".
    pub note: Option<String>,
    /// How to take back what this card added (`engine::assistant::undo`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<serde_json::Value>,
    /// A chat change waiting for the user: the call to run once they confirm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentEvent {
    Delta { session_id: String, step_id: String, text: String },
    Tool { session_id: String, card: ToolCard },
    Done { session_id: String, error: Option<String> },
    /// Earlier turns were replaced by this summary (stored as a `role = "summary"` message).
    Compacted { session_id: String, summary: String },
    /// The step's final display text (repeats removed), replacing what was streamed.
    StepText { session_id: String, step_id: String, text: String },
}

fn emit(app: &AppHandle, ev: AgentEvent) {
    let _ = app.emit("glimpse://agent", ev);
}

/// Sets the agent status from the runs going on: off without any, waiting while one of them
/// waits on the user, running otherwise. `phrase` is what the orb says while waiting.
fn refresh_status(app: &AppHandle, phrase: Option<String>) {
    {
        let st = app.state::<AppState>();
        let mut rt = st.runtime.lock().unwrap();
        let status = status_of(!rt.agent_runs.is_empty(), !rt.agent_approvals.is_empty());
        rt.agent_status = status;
        // Waiting on the user while the panel is closed: say so on the orb.
        if status == AgentStatus::WaitingApproval && !rt.panel_open {
            rt.hook_phrase = phrase;
        } else if status != AgentStatus::WaitingApproval
            && rt.agent_approvals.is_empty()
            && rt.hook_phrase.as_deref().is_some_and(|p| p.starts_with("待审批"))
        {
            rt.hook_phrase = None;
        }
    }
    emit_state(app);
}

fn status_of(running: bool, waiting: bool) -> AgentStatus {
    match (running, waiting) {
        (false, _) => AgentStatus::Off,
        (true, true) => AgentStatus::WaitingApproval,
        (true, false) => AgentStatus::Running,
    }
}

/// History in provider shape: tool cards become user turns carrying their results, and
/// consecutive same-role turns are merged (Claude rejects two user turns in a row).
pub fn to_llm_messages(items: &[MessageItem]) -> Vec<ChatMessageInput> {
    // Everything before the latest summary is already folded into it.
    let start = items.iter().rposition(|m| m.role == "summary").unwrap_or(0);
    let items = &items[start..];
    // Long tool output from earlier runs keeps its head and tail. The cut depends only on the card
    // itself, so the reloaded history is identical on every request and stays in the prompt cache.
    let mut out: Vec<ChatMessageInput> = Vec::new();
    for m in items {
        let (role, content) = match m.role.as_str() {
            "summary" => ("user", summary_turn(&m.content)),
            "tool" => match serde_json::from_str::<ToolCard>(&m.content) {
                Ok(mut card) => {
                    if let Some(out) = card.output.as_mut() {
                        *out = head_tail(out, HISTORY_RESULT_HEAD, HISTORY_RESULT_TAIL);
                    }
                    ("user", tool_result_text(&card))
                }
                Err(_) => continue,
            },
            "assistant" => ("assistant", collapse_repeats(&crate::storage::history::strip_voice_brief_meta(&m.content))),
            _ => ("user", m.content.clone()),
        };
        match out.last_mut() {
            Some(last) if last.role == role => {
                last.content.push_str("\n\n");
                last.content.push_str(&content);
                if role == "assistant" {
                    last.content = collapse_repeats(&last.content);
                }
            }
            _ => out.push(ChatMessageInput { role: role.to_string(), content, image: None }),
        }
    }
    out
}

/// Drops a line that repeats the previous non-blank line (6+ characters, outside code fences),
/// so a reply like "我来读文件。\n\n我来读文件。\n\n我来读文件。" keeps one copy. Repeated text in
/// the history teaches the model to repeat itself.
pub fn collapse_repeats(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut last_kept: Option<&str> = None;
    let mut in_code = false;
    for line in text.split('\n') {
        let t = line.trim();
        if t.starts_with("```") {
            in_code = !in_code;
            last_kept = None;
            out.push(line);
            continue;
        }
        if t.is_empty() {
            if out.last().is_some_and(|l| l.trim().is_empty()) {
                continue;
            }
            out.push(line);
            continue;
        }
        if !in_code && t.chars().count() >= 6 && last_kept == Some(t) {
            // Also drop the blank line that separated the copies.
            if out.last().is_some_and(|l| l.trim().is_empty()) {
                out.pop();
            }
            continue;
        }
        last_kept = Some(t);
        out.push(line);
    }
    out.join("\n").trim_end().to_string()
}

pub(crate) fn summary_turn(summary: &str) -> String {
    format!("[前文摘要]\n{summary}\n\n（以上是之前对话的摘要，原文已压缩。请据此接着进行。）")
}

/// `AGENTS.md` / `CLAUDE.md` at the workspace root: the project's standing instructions.
fn project_instructions(workspace: &Path) -> Option<String> {
    read_docs(workspace, PROJECT_DOCS)
}

/// `~/.agents/AGENTS.md`: the user's own rules for every task.
fn global_instructions() -> Option<String> {
    read_docs(&dirs::home_dir()?.join(".agents"), &["AGENTS.md"])
}

fn read_docs(dir: &Path, names: &[&str]) -> Option<String> {
    let parts: Vec<String> = names
        .iter()
        .filter_map(|name| {
            let text = std::fs::read_to_string(dir.join(name)).ok()?;
            let text = text.trim();
            (!text.is_empty()).then(|| format!("### {name}\n{}", text.chars().take(8000).collect::<String>()))
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// `@path` and `@"path with spaces"` tokens in the user's message.
pub fn mentioned_paths(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        let before_ok = rest[..at].chars().last().is_none_or(char::is_whitespace);
        let tail = &rest[at + 1..];
        let (token, used) = match tail.strip_prefix('"') {
            Some(q) => match q.find('"') {
                Some(end) => (&q[..end], end + 2),
                None => ("", 0),
            },
            None => {
                let end = tail.find(char::is_whitespace).unwrap_or(tail.len());
                (tail[..end].trim_end_matches(['，', '。', ',', ')', '）']), end)
            }
        };
        if before_ok && !token.is_empty() && !out.iter().any(|t| t == token) {
            out.push(token.to_string());
        }
        rest = &tail[used..];
    }
    out
}

/// Candidates for the composer's `@` picker. An absolute or `~` query browses that folder
/// (folders end in '/', so picking one keeps browsing); anything else searches the workspace.
pub fn mention_candidates(workspace: &Path, query: &str) -> Vec<String> {
    let q = query.replace('\\', "/");
    let bytes = q.as_bytes();
    let browsing = q.starts_with('~') || q.starts_with('/') || (bytes.len() >= 2 && bytes[1] == b':');
    if !browsing {
        return workspace_files(workspace, &q);
    }
    let q = if q == "~" || (q.len() == 2 && q.ends_with(':')) { format!("{q}/") } else { q };
    let (dir, prefix) = q.rsplit_once('/').map_or((q.as_str(), ""), |(d, p)| (d, p));
    let dir = format!("{dir}/");
    let Ok(rd) = std::fs::read_dir(resolve_path(workspace, &dir)) else { return Vec::new() };
    let prefix = prefix.to_lowercase();
    let mut hits: Vec<(bool, String)> = rd
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let is_dir = e.file_type().ok()?.is_dir();
            name.to_lowercase().starts_with(&prefix).then(|| (!is_dir, format!("{dir}{name}{}", if is_dir { "/" } else { "" })))
        })
        .collect();
    hits.sort_by_key(|(is_file, p)| (*is_file, p.to_lowercase()));
    hits.into_iter().take(30).map(|(_, p)| p).collect()
}

fn workspace_files(workspace: &Path, query: &str) -> Vec<String> {
    let q = query.to_lowercase();
    let mut hits: Vec<String> = walk_files(workspace, 20_000)
        .into_iter()
        .map(|(rel, _)| rel)
        .filter(|r| r.to_lowercase().contains(&q))
        .collect();
    hits.sort_by_key(|r| (r.len(), r.clone()));
    hits.truncate(30);
    hits
}

/// Agent Skills from `~/.agents/skills/*/SKILL.md` and `<workspace>/.agents/skills/*/SKILL.md`.
/// Only the name and description go into the prompt; the model reads the file when it needs it.
fn discover_skills(workspace: &Path) -> Vec<SkillInfo> {
    let home = dirs::home_dir();
    let roots = [home.as_ref().map(|h| h.join(".agents").join("skills")), Some(workspace.join(".agents").join("skills"))];
    let mut skills: Vec<SkillInfo> = Vec::new();
    for root in roots.into_iter().flatten() {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        let mut dirs: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for dir in dirs {
            let file = dir.join("SKILL.md");
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            let (name, description) = skill_front_matter(&text);
            let name = name.unwrap_or_else(|| dir.file_name().unwrap_or_default().to_string_lossy().to_string());
            if skills.iter().any(|s| s.name == name) {
                continue; // The user-level copy wins over a workspace one with the same name.
            }
            skills.push(SkillInfo {
                name,
                description: description.unwrap_or_default().chars().take(300).collect(),
                path: display_path(&file, home.as_deref()),
            });
        }
    }
    skills.truncate(40);
    skills
}

/// `name` / `description` from the `---` front matter; single-line or folded (`>` / `|`) values.
fn skill_front_matter(text: &str) -> (Option<String>, Option<String>) {
    let Some(body) = text.trim_start_matches('\u{feff}').strip_prefix("---") else { return (None, None) };
    let block = body.split("\n---").next().unwrap_or("");
    let lines: Vec<&str> = block.lines().collect();
    let field = |key: &str| -> Option<String> {
        let i = lines.iter().position(|l| l.starts_with(&format!("{key}:")))?;
        let first = lines[i][key.len() + 1..].trim();
        let value = if first.is_empty() || first == ">" || first == "|" || first == ">-" || first == "|-" {
            lines[i + 1..].iter().take_while(|l| l.starts_with(' ') || l.is_empty()).map(|l| l.trim()).collect::<Vec<_>>().join(" ")
        } else {
            first.to_string()
        };
        let value = value.trim().trim_matches('"').trim_matches('\'').trim().to_string();
        (!value.is_empty()).then_some(value)
    };
    (field("name"), field("description"))
}

/// `C:\Users\me\.agents\x` → `~/.agents/x`, so prompts stay short and portable.
fn display_path(p: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| p.strip_prefix(h).ok()) {
        Some(rel) => format!("~/{}", rel.to_string_lossy().replace('\\', "/")),
        None => p.to_string_lossy().to_string(),
    }
}

/// A card as the model reads it, in this run and whenever the conversation is reloaded.
pub(crate) fn tool_result_text(card: &ToolCard) -> String {
    let status = match card.status.as_str() {
        "done" => "成功",
        "error" => "失败",
        "denied" => "被拒绝，未执行",
        "pending" => "等待用户确认，还没执行",
        "undone" => "已被用户撤销",
        other => other,
    };
    format!(
        "[工具结果] {} {} · {status}{}\n{}",
        card.tool,
        card.summary,
        card.note.as_deref().map(|n| format!("（{n}）")).unwrap_or_default(),
        card.output.as_deref().unwrap_or("")
    )
}

pub fn start_agent(
    app: AppHandle,
    session_id: Option<String>,
    text: String,
    mode: AgentMode,
    goal: Option<String>,
) -> Result<String, String> {
    launch_agent(app, session_id, text, mode, goal, false, Relay::default(), None)
}

/// Runs a task Glimpse started on its own (a problem the scan saw twice) in a new session. The
/// user's conversation and the Agents switch stay as they are; the caller parks the session as
/// the unread result.
pub fn start_background_agent(app: AppHandle, text: String, mode: AgentMode) -> Result<String, String> {
    launch_agent(app, None, text, mode, None, true, Relay::default(), None)
}

/// Hand-offs between colleagues in one conversation stop after this many in a row.
const MAX_HOPS: u8 = 6;
/// The reviewer may send the work back this many times before the user decides.
const MAX_SENDBACKS: u8 = 2;
/// The colleague whose hand-offs count as sending the work back.
const REVIEWER: &str = "Critic";

/// Where a run stands in a chain of hand-offs that started with the user's message.
#[derive(Clone, Copy, Default)]
struct Relay {
    hops: u8,
    sendbacks: u8,
    /// A team task: the task board passes work on, not `@Name` at the end of a reply.
    team: bool,
}

/// Runs a team task (or the lead's report) as the colleague the text calls, in a new conversation.
pub(crate) fn start_team_run(
    app: AppHandle,
    text: String,
    mode: AgentMode,
    project_id: Option<&str>,
) -> Result<String, String> {
    launch_agent(app, None, text, mode, None, true, Relay { team: true, ..Relay::default() }, project_id)
}

fn launch_agent(
    app: AppHandle,
    session_id: Option<String>,
    text: String,
    mode: AgentMode,
    goal: Option<String>,
    background: bool,
    relay: Relay,
    project_id: Option<&str>,
) -> Result<String, String> {
    let st = app.state::<AppState>();
    let (cfg, model, api_key) = crate::commands::resolve_model_and_key(&st)?;
    // A conversation in a project with its own folder works there.
    let project_folder = match session_id.as_deref() {
        Some(sid) => crate::storage::projects::workspace_of(&st.db.lock().unwrap(), sid)?,
        None => match project_id {
            Some(pid) => crate::storage::projects::list(&st.db.lock().unwrap())?
                .into_iter()
                .find(|p| p.id == pid)
                .and_then(|p| p.workspace),
            None => None,
        },
    };
    let workspace = PathBuf::from(project_folder.as_deref().unwrap_or(&cfg.agent_workspace).trim());
    std::fs::create_dir_all(&workspace)
        .map_err(|e| format!("工作区 {} 无法创建（{e}），可以在 设置 → Agents 里换一个文件夹。", workspace.display()))?;

    let mentions: Vec<ToolCard> = mentioned_paths(&text)
        .into_iter()
        .filter(|p| std::fs::metadata(resolve_path(&workspace, p)).is_ok_and(|m| m.is_file() && m.len() <= MENTION_MAX_BYTES))
        // Files with text are read in up front; images and other binaries stay as paths in the
        // message for the agent to handle.
        .filter_map(|p| {
            let call = ToolCall::Read { path: p, offset: 1, limit: 2000 };
            let output = execute(&call, &workspace).ok()?;
            Some(ToolCard {
                undo: None,
                confirm: None,
                id: Uuid::new_v4().to_string(),
                tool: call.name().into(),
                summary: call.summary(),
                detail: None,
                status: "done".into(),
                output: Some(output),
                note: None,
            })
        })
        .collect();

    let (session_id, history, memories, connected, bot, run_mode) = {
        let conn = st.db.lock().unwrap();
        // A message that calls a colleague runs as that colleague: its tier, and at most its mode.
        let bot = crate::storage::bots::addressed(&conn, &text)?.map(|(bot, _)| bot);
        let run_mode = bot.as_ref().map_or(mode, |b| crate::storage::bots::stricter(mode, b.mode));
        let sid = match session_id.filter(|s| !s.trim().is_empty()) {
            Some(existing) => {
                append_message(&conn, &existing, "user", &text)?;
                crate::storage::history::sync_session_on_user_turn(&conn, &existing, &text, true)?;
                existing
            }
            None => {
                let created = create_session_with_message(
                    &conn,
                    &format!("Agent · {}", text.chars().take(22).collect::<String>()),
                    "开发",
                    "Glimpse Agent",
                    ORIGIN_USER,
                    "user",
                    &text,
                    Utc::now().timestamp(),
                )?;
                if let Some(pid) = project_id {
                    let _ = crate::storage::projects::assign(&conn, &created, Some(pid));
                }
                created
            }
        };
        // Date, mode and goal travel as a stored `context` message, written only when they change,
        // so the system prompt and earlier turns stay identical (cacheable) across runs.
        let mut update = agent_session_update(run_mode, goal.as_deref());
        if let Some(bot) = &bot {
            update = format!("{update}\n{}", crate::storage::bots::role_text(bot, &crate::storage::bots::list(&conn)?));
        }
        let last_update = get_session_messages(&conn, &sid)?.into_iter().rev().find(|m| m.role == "context");
        if last_update.is_none_or(|m| m.content != update) {
            append_message(&conn, &sid, "context", &update)?;
        }
        crate::storage::history::set_session_agent(&conn, &sid, true)?;
        // Stored right after the message so later turns and reopened sessions still see them.
        for card in &mentions {
            append_message(&conn, &sid, "tool", &serde_json::to_string(card).map_err(|e| e.to_string())?)?;
        }
        let history = get_session_messages(&conn, &sid)?;
        let connected = Toolset::load(&conn)?.scoped(&sid);
        let memories = crate::storage::projects::memories_for_session(&conn, Some(&sid))?;
        (sid, history, memories, connected, bot, run_mode)
    };
    let model = match bot.as_ref().map(|b| b.tier.as_str()) {
        Some("light") => cfg.light_model.clone(),
        Some(_) => cfg.deep_model.clone(),
        None => model,
    };

    let run_id = Uuid::new_v4().to_string();
    {
        let mut rt = st.runtime.lock().unwrap();
        // A new run in the same conversation replaces the one there; runs elsewhere go on.
        if let Some(prev) = rt.agent_runs.remove(&session_id) {
            prev.stop();
        }
        rt.agent_steer.retain(|(sid, _)| *sid != session_id);
        rt.agent_runs.insert(session_id.clone(), crate::state::AgentRun { run_id: run_id.clone(), handle: None });
        if !background {
            // Approving a model's request to enter agent mode also switches the mode on.
            rt.agent_enabled = true;
            rt.active_session_id = Some(session_id.clone());
        }
    }
    refresh_status(&app, None);
    for card in mentions {
        emit(&app, AgentEvent::Tool { session_id: session_id.clone(), card });
    }

    let app_clone = app.clone();
    let sid = session_id.clone();
    let run_id_clone = run_id.clone();
    let from = bot.map(|b| b.handle);
    let handle = tauri::async_runtime::spawn(async move {
        let ctx = RunCtx {
            app: &app_clone,
            session_id: &sid,
            cfg: &cfg,
            model: &model,
            api_key: &api_key,
            mode: run_mode,
            workspace: &workspace,
            run_id: run_id_clone.clone(),
            connected: &connected,
        };
        let goal_clone = goal.clone();
        let error = run_loop(&ctx, history, &memories, goal.as_deref()).await.err();
        crate::storage::logs::agent_log(&sid, &format!("run end: {}", error.as_deref().unwrap_or("finished")));
        {
            let st = app_clone.state::<AppState>();
            let mut rt = st.runtime.lock().unwrap();
            if rt.agent_runs.get(&sid).is_some_and(|r| r.run_id == run_id_clone) {
                rt.agent_runs.remove(&sid);
            }
        }
        refresh_status(&app_clone, None);
        crate::engine::async_tasks::spawn_auto_memory_extract(app_clone.clone(), sid.clone());
        let finished = error.is_none();
        emit(&app_clone, AgentEvent::Done { session_id: sid.clone(), error });
        if let (true, false, Some(from)) = (finished, relay.team, from) {
            relay_on(&app_clone, &sid, &from, mode, goal_clone, relay);
        }
    });
    let mut rt = st.runtime.lock().unwrap();
    match rt.agent_runs.get_mut(&session_id).filter(|r| r.run_id == run_id) {
        Some(run) => run.handle = Some(handle),
        // Stopped or replaced before it could be held; one that already finished is unaffected.
        None => handle.abort(),
    }
    drop(rt);
    Ok(session_id)
}

/// Passes the work on when a colleague's reply ends with `@Name what to do`, within the limits
/// on hand-offs and send-backs; past them, the user is asked to decide.
fn relay_on(app: &AppHandle, session_id: &str, from: &str, mode: AgentMode, goal: Option<String>, relay: Relay) {
    let st = app.state::<AppState>();
    let next = {
        let conn = st.db.lock().unwrap();
        let reply = get_session_messages(&conn, session_id)
            .map(|list| list.into_iter().rev().find(|m| m.role == "assistant").map(|m| m.content));
        reply.and_then(|reply| reply.map_or(Ok(None), |r| crate::storage::bots::handoff(&conn, &r).map(|h| h.map(|(b, t)| (b, t.to_string())))))
    };
    let (bot, task) = match next {
        Ok(Some(next)) if !next.0.handle.eq_ignore_ascii_case(from) => next,
        Ok(_) => return,
        Err(e) => return crate::storage::logs::agent_log(session_id, &format!("hand-off: {e}")),
    };
    let relay = Relay { hops: relay.hops + 1, sendbacks: relay.sendbacks + u8::from(from.eq_ignore_ascii_case(REVIEWER)), team: false };
    if relay.hops > MAX_HOPS || relay.sendbacks > MAX_SENDBACKS {
        let why = if relay.sendbacks > MAX_SENDBACKS { format!("@{REVIEWER} 已经打回 {MAX_SENDBACKS} 次") } else { format!("已经接力 {MAX_HOPS} 次") };
        let note = format!("{why}，先停在这里：请看看上面各位的意见，再决定下一步。");
        let saved = append_message(&st.db.lock().unwrap(), session_id, "assistant", &note);
        if let Err(e) = saved {
            crate::storage::logs::agent_log(session_id, &format!("hand-off: {e}"));
        }
        let _ = crate::events::session_updated(app, session_id.to_string());
        return;
    }
    let text = format!("@{} {task}\n（@{from} 转交）", bot.handle);
    match launch_agent(app.clone(), Some(session_id.to_string()), text, mode, goal, true, relay, None) {
        Ok(_) => {
            let _ = crate::events::session_updated(app, session_id.to_string());
        }
        Err(e) => crate::storage::logs::agent_log(session_id, &format!("hand-off: {e}")),
    }
}

/// Everything one agent run needs, passed down to tools and subagents.
struct RunCtx<'a> {
    app: &'a AppHandle,
    session_id: &'a str,
    cfg: &'a crate::storage::config::AppConfig,
    model: &'a str,
    api_key: &'a str,
    mode: AgentMode,
    workspace: &'a Path,
    /// Groups this run's file snapshots for `/rewind`.
    run_id: String,
    /// The tools of the services the user connected.
    connected: &'a Toolset,
}

/// Every step resends the whole conversation, so old tool output is where most tokens go. Pruning
/// rewrites earlier messages, which also invalidates the provider's prompt cache from that point
/// on, so it waits until the conversation passes `PRUNE_AT_CHARS` and then trims every older
/// result in one pass; between passes the prefix stays byte-identical and keeps hitting the cache.
const PRUNE_AT_CHARS: usize = 30_000;
/// Tool-result turns that always stay whole.
const KEEP_FULL_RESULT_TURNS: usize = 2;
/// What a pruned result keeps: the opening (what was run) and the end (errors, totals).
const OLD_RESULT_HEAD: usize = 300;
const OLD_RESULT_TAIL: usize = 200;
/// Tool output from earlier runs, when a conversation is reloaded.
const HISTORY_RESULT_HEAD: usize = 1500;
const HISTORY_RESULT_TAIL: usize = 500;
const RESULT_TRIMMED_NOTE: &str = "\n…（中间的工具输出已省略以节省上下文；需要时重新读取）…\n";

/// Keeps the first `head` and last `tail` characters of `s`, marking the cut. Already-cut text
/// is left alone.
fn head_tail(s: &str, head: usize, tail: usize) -> String {
    let n = s.chars().count();
    if n <= head + tail + RESULT_TRIMMED_NOTE.chars().count() || s.contains(RESULT_TRIMMED_NOTE) {
        return s.to_string();
    }
    let start: String = s.chars().take(head).collect();
    let end: String = s.chars().skip(n - tail).collect();
    format!("{start}{RESULT_TRIMMED_NOTE}{end}")
}

/// Under context pressure, shrinks all but the latest tool-result turns in place. `true` when it
/// pruned, so earlier full results can no longer be pointed at.
fn clear_old_tool_results(convo: &mut [ChatMessageInput], system_chars: usize) -> bool {
    let size = system_chars + convo.iter().map(|m| m.content.chars().count()).sum::<usize>();
    if size < PRUNE_AT_CHARS {
        return false;
    }
    let result_turns: Vec<usize> = convo
        .iter()
        .enumerate()
        .filter(|(_, m)| m.role == "user" && m.content.starts_with("[工具结果]"))
        .map(|(i, _)| i)
        .collect();
    let keep_from = result_turns.len().saturating_sub(KEEP_FULL_RESULT_TURNS);
    for &i in &result_turns[..keep_from] {
        let m = &mut convo[i];
        m.content = head_tail(&m.content, OLD_RESULT_HEAD, OLD_RESULT_TAIL);
    }
    true
}

/// Same call, same arguments, nothing changed in between: the third time is a loop.
const REPEAT_LIMIT: u32 = 2;
/// Outside services change on their own, so asking one the same thing again can bring news.
const CONNECTED_REPEAT_LIMIT: u32 = 10;
const CHANGED_SINCE_READ: &str = "在你上次读取后被改动过（不是这次 Agent 改的，可能是用户正在编辑），所以这次没有写入。先 Read 看最新内容，再在它的基础上修改。";
const WRITE_UNREAD: &str = "已经存在，这一轮还没读过，所以这次没有覆盖。先 Read 确认里面的内容；局部修改用 Edit，确实要整体重写再 Write。";
const REPEATED_CALL: &str = "这个调用和前面完全相同（同样的参数已经执行过 2 次，期间没有改动文件），结果不会变，所以这次没有执行。换一个思路，或者调用 Finish 说明卡在哪里。";
const SAME_CAUSE_STOP: &str = "[系统提示] 这个工具已经因为同一个原因连续失败 2 次。不要再微调参数重试：先核对前提（路径、原文、环境、权限），换一个思路；确实走不通，就调用 Finish 向用户说明卡在哪里、需要用户做什么。";

/// What a failure was about, without the numbers and details that change from try to try:
/// the first line up to its first Chinese clause (the tools' own messages), and for a command
/// the first line it printed instead of its exit code.
fn failure_cause(output: &str) -> String {
    let mut lines = output.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next().unwrap_or_default();
    let line = if first.starts_with("退出码") { lines.next().unwrap_or(first) } else { first };
    let clause = line.split(['，', '：', '。']).next().unwrap_or(line);
    clause.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).take(60).collect()
}

const REPEATED_CONNECTED_CALL: &str = "这个外部工具已经用同样的参数调用了 10 次，这次没有执行。换一个思路，或者调用 Finish 说明卡在哪里。";

/// Per-run bookkeeping that saves round trips: repeated reads of unchanged files and calls
/// stuck in a loop are answered without running them.
#[derive(Default)]
struct LoopGuard {
    /// Read calls whose full result is still in the conversation, with the file's mtime and size.
    reads: std::collections::HashMap<String, (std::time::SystemTime, u64)>,
    repeats: std::collections::HashMap<String, u32>,
    consecutive_errors: std::collections::HashMap<String, u32>,
    /// Per tool: the reason it last failed and how many times in a row, whatever the arguments.
    causes: std::collections::HashMap<String, (String, u32)>,
    /// Files the agent has read or written this run, stamped as it last saw them.
    seen: std::collections::HashMap<String, (std::time::SystemTime, u64)>,
}

impl LoopGuard {
    fn file_stamp(ctx: &RunCtx<'_>, path: &str) -> Option<(std::time::SystemTime, u64)> {
        let m = std::fs::metadata(resolve_path(ctx.workspace, path)).ok()?;
        Some((m.modified().ok()?, m.len()))
    }

    /// An answer for `call` without running it, when running it would only repeat itself.
    /// `Ok` stands in for a successful result, `Err` explains why the call was not run.
    fn shortcut(&mut self, ctx: &RunCtx<'_>, call: &ToolCall) -> Option<Result<String, String>> {
        let err_key = Self::error_key(call);
        if self.consecutive_errors.get(&err_key).copied().unwrap_or(0) >= 2 {
            return Some(Err("该操作已连续失败 2 次，请先核对前提或换方案，不要原样重试。".into()));
        }
        if let ToolCall::Write { path, .. } | ToolCall::Edit { path, .. } = call {
            if let Some(now) = Self::file_stamp(ctx, path) {
                match self.seen.get(&Self::key(ctx, path)) {
                    Some(seen) if *seen != now => return Some(Err(format!("{path} {CHANGED_SINCE_READ}"))),
                    None if matches!(call, ToolCall::Write { .. }) => return Some(Err(format!("{path} {WRITE_UNREAD}"))),
                    _ => {}
                }
            }
        }
        if let ToolCall::Read { path, .. } = call {
            if self.reads.get(&format!("{call:?}")).is_some_and(|s| Some(*s) == Self::file_stamp(ctx, path)) {
                return Some(Ok(format!("{path} 自上次读取后没有变化，内容就是前面同一次 Read 的结果。")));
            }
        }
        if matches!(call, ToolCall::Checklist { .. } | ToolCall::Task { .. }) {
            return None;
        }
        let (limit, why) = match call {
            ToolCall::Connected(_) => (CONNECTED_REPEAT_LIMIT, REPEATED_CONNECTED_CALL),
            _ => (REPEAT_LIMIT, REPEATED_CALL),
        };
        let n = self.repeats.entry(format!("{call:?}")).or_default();
        *n += 1;
        (*n > limit).then(|| Err(why.to_string()))
    }

    /// Failures of the same operation are counted together. A connected call's summary shows
    /// only some of its arguments, so all of them make its key.
    fn error_key(call: &ToolCall) -> String {
        match call {
            ToolCall::Connected(_) => format!("{call:?}"),
            _ => format!("{}:{}", call.name(), call.summary()),
        }
    }

    /// Counts a failure of `tool` by its reason; the second in a row for the same reason
    /// returns the note that tells the model to stop retrying it.
    fn note_failure(&mut self, tool: &str, output: &str) -> Option<&'static str> {
        let cause = failure_cause(output);
        let entry = self.causes.entry(tool.to_string()).or_insert_with(|| (cause.clone(), 0));
        if entry.0 != cause {
            *entry = (cause, 0);
        }
        entry.1 += 1;
        (entry.1 >= 2).then_some(SAME_CAUSE_STOP)
    }

    fn record(&mut self, ctx: &RunCtx<'_>, call: &ToolCall, card: &mut ToolCard) {
        let err_key = Self::error_key(call);
        if card.status == "error" {
            *self.consecutive_errors.entry(err_key).or_default() += 1;
            if let Some(stop) = self.note_failure(call.name(), card.output.as_deref().unwrap_or("")) {
                card.output = Some(format!("{}\n\n{stop}", card.output.as_deref().unwrap_or("")));
            }
            return;
        }
        if card.status != "done" {
            return;
        }
        self.consecutive_errors.remove(&err_key);
        self.causes.remove(call.name());
        match call {
            ToolCall::Read { path, .. } => {
                if let Some(stamp) = Self::file_stamp(ctx, path) {
                    self.reads.insert(format!("{call:?}"), stamp);
                    self.seen.insert(Self::key(ctx, path), stamp);
                }
            }
            // A change in the workspace makes earlier calls worth repeating.
            ToolCall::Write { path, .. } | ToolCall::Edit { path, .. } => {
                self.repeats.clear();
                self.consecutive_errors.clear();
                if let Some(stamp) = Self::file_stamp(ctx, path) {
                    self.seen.insert(Self::key(ctx, path), stamp);
                }
            }
            // Formatters, generators and git commands change files on the agent's behalf.
            ToolCall::Command { .. } => {
                for (key, stamp) in self.seen.iter_mut() {
                    if let Some(now) = Self::file_stamp(ctx, key) {
                        *stamp = now;
                    }
                }
            }
            _ => {}
        }
    }

    fn key(ctx: &RunCtx<'_>, path: &str) -> String {
        resolve_path(ctx.workspace, path).to_string_lossy().to_lowercase()
    }

    /// Earlier full results were trimmed or summarized away.
    fn forget_reads(&mut self) {
        self.reads.clear();
    }
}

/// The session's agent system prompt: reused while its inputs (workspace, AGENTS.md, skills) are
/// unchanged, so memories learned mid-session do not rewrite the cached prefix. A changed input
/// or an app restart builds it afresh.
fn session_head(ctx: &RunCtx<'_>, memories: &[crate::storage::memory::MemoryItem]) -> String {
    use std::hash::{Hash, Hasher};
    let workspace_str = ctx.workspace.to_string_lossy();
    let home = dirs::home_dir().map(|h| h.to_string_lossy().to_string()).unwrap_or_default();
    let (global_docs, project_docs, skills) =
        (global_instructions(), project_instructions(ctx.workspace), discover_skills(ctx.workspace));
    let connected = ctx.connected.prompt();
    let build = |memories| {
        build_agent_prompt(&AgentContext {
            workspace: &workspace_str,
            home: &home,
            memories,
            global_docs: global_docs.as_deref(),
            project_docs: project_docs.as_deref(),
            skills: &skills,
            connected: &connected,
        })
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    build(&[]).hash(&mut h);
    let fingerprint = h.finish();
    let st = ctx.app.state::<AppState>();
    let mut rt = st.runtime.lock().unwrap();
    match rt.agent_heads.get(ctx.session_id) {
        Some((fp, head)) if *fp == fingerprint => head.clone(),
        _ => {
            let head = build(memories);
            rt.remember_head(ctx.session_id.to_string(), fingerprint, head.clone());
            head
        }
    }
}

/// Appends user text to the conversation, joining a trailing user turn (Claude rejects two user
/// turns in a row).
fn push_user(convo: &mut Vec<ChatMessageInput>, text: &str) {
    match convo.last_mut() {
        Some(m) if m.role == "user" => {
            m.content.push_str("\n\n");
            m.content.push_str(text);
        }
        _ => convo.push(ChatMessageInput { role: "user".into(), content: text.to_string(), image: None }),
    }
}

/// Takes the messages the user sent while this run was working; they are stored as user turns.
fn take_steering(ctx: &RunCtx<'_>) -> Vec<String> {
    let st = ctx.app.state::<AppState>();
    let mut rt = st.runtime.lock().unwrap();
    let (mine, rest): (Vec<_>, Vec<_>) = rt.agent_steer.drain(..).partition(|(sid, _)| sid == ctx.session_id);
    rt.agent_steer = rest;
    mine.into_iter().map(|(_, t)| t).collect()
}

fn steering_pending(ctx: &RunCtx<'_>) -> bool {
    ctx.app.state::<AppState>().runtime.lock().unwrap().agent_steer.iter().any(|(sid, _)| sid == ctx.session_id)
}

/// Queues a message for the running agent of `session_id`.
pub fn steer_agent(app: &AppHandle, session_id: &str, text: &str) -> Result<(), String> {
    let st = app.state::<AppState>();
    let mut rt = st.runtime.lock().unwrap();
    if !rt.agent_runs.contains_key(session_id) {
        return Err("Agent 已经结束了这一轮，直接发送新消息即可。".into());
    }
    rt.agent_steer.push((session_id.to_string(), text.to_string()));
    Ok(())
}

async fn run_loop(
    ctx: &RunCtx<'_>,
    history: Vec<MessageItem>,
    memories: &[crate::storage::memory::MemoryItem],
    goal: Option<&str>,
) -> Result<(), String> {
    let (app, session_id) = (ctx.app, ctx.session_id);
    let st = app.state::<AppState>();
    let system = session_head(ctx, memories);
    let mut convo = to_llm_messages(&history);
    let mut guard = LoopGuard::default();
    let mut nudges = 0;
    // Whether the latest Checklist still has steps to do.
    let mut open_steps = false;
    // Set when the model API refused the conversation as too long.
    let mut overflowed = false;
    for step in 0usize.. {
        if step == MAX_STEPS {
            return Err(format!("这一轮已经走了 {MAX_STEPS} 步还没做完，先停在这里免得白白消耗额度；回复「继续」可以接着做。"));
        }
        // What the user added while the agent was working steers the current task.
        for text in take_steering(ctx) {
            append_message(&st.db.lock().unwrap(), session_id, "user", &text)?;
            push_user(&mut convo, &text);
        }
        if clear_old_tool_results(&mut convo, system.chars().count()) {
            guard.forget_reads();
        }
        let size = estimate_tokens(&system) + convo.iter().map(|m| estimate_tokens(&m.content)).sum::<usize>();
        let compacting = (size > COMPACT_AT_TOKENS || std::mem::take(&mut overflowed)) && convo.len() > 1;
        if compacting {
            let summary = compact(app, ctx.cfg, ctx.model, ctx.api_key, &convo, COMPACT_PROMPT).await?;
            append_message(&st.db.lock().unwrap(), session_id, "summary", &summary)?;
            emit(app, AgentEvent::Compacted { session_id: session_id.to_string(), summary: summary.clone() });
            convo = vec![ChatMessageInput { role: "user".into(), content: summary_turn(&summary), image: None }];
            guard.forget_reads();
        }
        let step_id = format!("{}-{step}", ctx.run_id);
        // Rebuilt each step: tools looked up with ToolSearch join the offer.
        let tools = crate::engine::agent_tools::native_tool_schema(ctx.connected);
        let asked_at = std::time::Instant::now();
        // Milliseconds to the first streamed text, plus one (0 = none yet).
        let first_token = std::sync::atomic::AtomicU64::new(0);
        let mut attempt = 0;
        let sent = loop {
            let sent = crate::llm::provider::stream_completion_tools(
                &st.http_client,
                ctx.cfg.provider,
                &ctx.cfg.base_url,
                ctx.api_key,
                ctx.model,
                &system,
                &convo,
                Some(crate::llm::provider::ThinkingLevel::Low),
                Some(&tools),
                |d| {
                    if first_token.load(std::sync::atomic::Ordering::Relaxed) == 0 {
                        first_token.store(asked_at.elapsed().as_millis() as u64 + 1, std::sync::atomic::Ordering::Relaxed);
                    }
                    emit(
                        app,
                        AgentEvent::Delta { session_id: session_id.to_string(), step_id: step_id.clone(), text: d.to_string() },
                    )
                },
            )
            .await
            .inspect_err(|e| crate::storage::logs::agent_log(session_id, &format!("step {step}: request failed: {e}")));
            let (reply, usage) = match sent {
                // Folded into a summary, the conversation fits again; once per step.
                Err(e) if !compacting && convo.len() > 1 && crate::llm::provider::context_overflow(&e) => break None,
                sent => sent?,
            };
            // An empty reply is a gateway or model hiccup; asking again usually gets a real one.
            if !reply.trim().is_empty() || attempt >= EMPTY_REPLY_RETRIES {
                break Some((reply, usage));
            }
            attempt += 1;
            crate::storage::logs::agent_log(session_id, &format!("step {step}: empty reply, retry {attempt}"));
            tokio::time::sleep(std::time::Duration::from_millis(1500 * attempt as u64)).await;
        };
        let Some((reply, usage)) = sent else {
            overflowed = true;
            continue;
        };
        if reply.trim().is_empty() {
            return Err(EMPTY_REPLIES.into());
        }

        let raw_chars = reply.chars().count();
        let reply = collapse_repeats(&reply);
        let (prose, calls) = parse_calls(&reply, ctx.connected);
        if reply.chars().count() != raw_chars {
            crate::storage::logs::agent_log(session_id, &format!("step {step}: repeated lines collapsed ({raw_chars} -> {} chars)", reply.chars().count()));
        }
        // The panel streamed the raw text; show the cleaned prose in its place.
        emit(app, AgentEvent::StepText { session_id: session_id.to_string(), step_id: step_id.clone(), text: prose.clone() });
        crate::storage::logs::agent_log(
            session_id,
            &format!(
                "step {step}: reply {} chars, {} calls, finish {}, first token {:.1}s, total {:.1}s, convo ~{} tokens",
                reply.chars().count(),
                calls.len(),
                usage.finish_reason.as_deref().unwrap_or("-"),
                (first_token.load(std::sync::atomic::Ordering::Relaxed) as f64 - 1.0) / 1000.0,
                asked_at.elapsed().as_secs_f64(),
                size
            ),
        );
        {
            let conn = st.db.lock().unwrap();
            let _ = record_usage(&conn, &usage, false, crate::storage::ledger::Origin { source: crate::storage::ledger::source::AGENT, session_id: Some(session_id) });
            // The reply is stored whole, tool blocks included (the panel hides them), so a later run
            // sees its own calls next to their results and the reloaded history matches what the
            // model was sent, which keeps the cached prefix.
            // A reply without a call is answered with a reminder and retried; only the retry,
            // which carries the call, is kept.
            if !reply.trim().is_empty() && !calls.is_empty() {
                append_message(&conn, session_id, "assistant", reply.trim())?;
            }
        }
        // A run ends through Finish, so a reply that just talks ("我继续……") does not end it;
        // the prompt sets the rule and this reminder points back to it. A reply that reads as the
        // final answer, with no steps left and no goal to report on, ends it as Finish would.
        let answered = goal.is_none()
            && !open_steps
            && usage.finish_reason.as_deref() != Some("length")
            && reads_as_final(&prose);
        if calls.is_empty() && (nudges == MAX_NUDGES || answered) {
            let prose = prose.trim();
            if !prose.is_empty() {
                append_message(&st.db.lock().unwrap(), session_id, "assistant", prose)?;
            }
            let why = if answered { "reply reads as the final answer".to_string() } else { format!("no tool call after {MAX_NUDGES} reminders") };
            crate::storage::logs::agent_log(session_id, &format!("step {step}: {why}, ending"));
            return Ok(());
        }
        if calls.is_empty() {
            nudges += 1;
            // The text-only reply stays out of the context: a model that sees itself announce the
            // same step again and again starts repeating it. One reminder at the end is enough.
            match convo.last_mut() {
                Some(last) if last.role == "user" => {
                    if !last.content.ends_with(NUDGE) {
                        last.content.push_str("\n\n");
                        last.content.push_str(NUDGE);
                    }
                }
                _ => convo.push(ChatMessageInput { role: "user".into(), content: NUDGE.into(), image: None }),
            }
            continue;
        }
        nudges = 0;
        if let Some(items) = calls.iter().rev().find_map(|c| match c {
            Ok(ToolCall::Checklist { items }) => Some(items),
            _ => None,
        }) {
            open_steps = items.iter().any(|i| i.status != "done");
        }
        let finish = calls.iter().find_map(|c| match c {
            Ok(ToolCall::Finish { summary, goal_met }) => Some((summary.clone(), *goal_met)),
            _ => None,
        });
        let others = calls.iter().filter(|c| !matches!(c, Ok(ToolCall::Finish { .. }))).count();
        if let (Some(_), 0) = (&finish, others) {
            // The user added something while this reply was being written: keep going.
            if steering_pending(ctx) {
                convo.push(ChatMessageInput { role: "assistant".into(), content: reply, image: None });
                continue;
            }
        }
        if let (Some((summary, goal_met)), 0) = (&finish, others) {
            // With a goal set, Finish has to say whether it was reached; otherwise keep going.
            if goal.is_some() && goal_met.is_none() {
                convo.push(ChatMessageInput { role: "assistant".into(), content: reply, image: None });
                convo.push(ChatMessageInput { role: "user".into(), content: GOAL_UNANSWERED.into(), image: None });
                continue;
            }
            let summary = summary.trim();
            if !summary.is_empty() && summary != prose {
                append_message(&st.db.lock().unwrap(), session_id, "assistant", summary)?;
                emit(
                    app,
                    AgentEvent::Delta { session_id: session_id.to_string(), step_id: format!("{step_id}-finish"), text: summary.to_string() },
                );
            }
            return Ok(());
        }
        let calls: Vec<_> = calls.into_iter().filter(|c| !matches!(c, Ok(ToolCall::Finish { .. }))).collect();

        convo.push(ChatMessageInput { role: "assistant".into(), content: reply, image: None });
        // Pure read-only batches (Read/List/Glob/Search/WebSearch/WebFetch/Info/Task/Life) run
        // concurrently (with concurrency capped via Semaphore for heavy subagent/web calls).
        let all_reads = calls.len() > 1 && calls.iter().all(|c| matches!(c, Ok(call) if call.class() == ToolClass::Read));
        let cards: Vec<ToolCard> = if all_reads {
            let mut out: Vec<Option<ToolCard>> = vec![None; calls.len()];
            let mut pending: Vec<(usize, ToolCall)> = Vec::new();
            for (idx, item) in calls.into_iter().enumerate() {
                let call = item.expect("all_reads verified Ok");
                if let Some(answer) = guard.shortcut(ctx, &call) {
                    let card = ToolCard {
                        undo: None,
                        confirm: None,
                        id: Uuid::new_v4().to_string(),
                        tool: call.name().into(),
                        summary: call.summary(),
                        detail: call.detail(),
                        status: if answer.is_ok() { "done" } else { "error" }.into(),
                        note: Some(if answer.is_ok() { "沿用上次读取" } else { "已拦下" }.into()),
                        output: Some(answer.unwrap_or_else(|e| e)),
                    };
                    emit(app, AgentEvent::Tool { session_id: session_id.to_string(), card: card.clone() });
                    out[idx] = Some(card);
                } else {
                    pending.push((idx, call));
                }
            }
            let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(3));
            let ran = futures_util::future::join_all(pending.into_iter().map(|(idx, call)| {
                let sem = sem.clone();
                async move {
                    let needs_permit = match &call {
                        ToolCall::Task { .. } | ToolCall::Connected(_) => true,
                        ToolCall::Assistant(c) => matches!(c.tool, "WebSearch" | "WebFetch"),
                        _ => false,
                    };
                    let _permit = if needs_permit { sem.acquire_owned().await.ok() } else { None };
                    let card = run_tool(ctx, call.clone()).await;
                    (idx, call, card)
                }
            }))
            .await;
            for (idx, call, mut card) in ran {
                guard.record(ctx, &call, &mut card);
                out[idx] = Some(card);
            }
            out.into_iter().flatten().collect()
        } else {
            let mut cards = Vec::new();
            for call in calls {
                cards.push(match call {
                    Ok(call) => match guard.shortcut(ctx, &call) {
                        Some(answer) => {
                            let card = ToolCard {
                                undo: None,
                                confirm: None,
                                id: Uuid::new_v4().to_string(),
                                tool: call.name().into(),
                                summary: call.summary(),
                                detail: call.detail(),
                                status: if answer.is_ok() { "done" } else { "error" }.into(),
                                note: Some(if answer.is_ok() { "沿用上次读取" } else { "已拦下" }.into()),
                                output: Some(answer.unwrap_or_else(|e| e)),
                            };
                            emit(app, AgentEvent::Tool { session_id: session_id.to_string(), card: card.clone() });
                            card
                        }
                        None => {
                            let mut card = run_tool(ctx, call.clone()).await;
                            guard.record(ctx, &call, &mut card);
                            card
                        }
                    },
                    Err(msg) => ToolCard {
                        undo: None,
                        confirm: None,
                        id: Uuid::new_v4().to_string(),
                        tool: "?".into(),
                        summary: "无法解析的工具调用".into(),
                        detail: None,
                        status: "error".into(),
                        output: Some(msg),
                        note: None,
                    },
                });
            }
            cards
        };
        let mut results = Vec::new();
        for card in &cards {
            append_message(&st.db.lock().unwrap(), session_id, "tool", &serde_json::to_string(card).map_err(|e| e.to_string())?)?;
            results.push(tool_result_text(card));
        }
        if finish.is_some() {
            results.push(FINISH_WITH_OTHERS.to_string());
        }
        convo.push(ChatMessageInput { role: "user".into(), content: results.join("\n\n"), image: None });
    }
    unreachable!("the agent loop only exits by returning")
}

/// Whether a reply without tool calls is a finished answer rather than an announcement of
/// the next step: long enough to say something and not ending on what it is about to do.
fn reads_as_final(prose: &str) -> bool {
    const NEXT_STEP: &[&str] = &[
        "我来", "让我", "接下来", "下一步", "我将", "我会", "我先", "马上", "稍等", "现在开始", "我去", "我继续", "继续执行",
        "let me", "i'll", "i will", "next,",
    ];
    let prose = prose.trim();
    if prose.chars().count() < 40 || prose.ends_with(['：', ':', '…']) {
        return false;
    }
    let tail: String = prose.chars().rev().take(80).collect::<Vec<_>>().into_iter().rev().collect::<String>().to_lowercase();
    !NEXT_STEP.iter().any(|w| tail.contains(w))
}

const EMPTY_REPLY_RETRIES: usize = 2;
const EMPTY_REPLIES: &str = "模型连续 3 次返回了空回复，通常是网关或模型临时不稳定。这一轮先停在这里，发送「继续」就能接着做。";

const GOAL_UNANSWERED: &str = "[系统提示] 这次任务设定了目标，Finish 需要带上 goal_met：目标已达成写 true 并在 summary 里给出证据；确实无法达成写 false 并说明原因。目标还没达成就继续工作。";

/// `/compact`: folds the whole conversation into a summary now, like the automatic compaction
/// does when context grows long. Later turns start from the summary.
pub async fn compact_session(app: AppHandle, session_id: String) -> Result<String, String> {
    let st = app.state::<AppState>();
    let (cfg, model, api_key) = crate::commands::resolve_model_and_key(&st)?;
    let history = get_session_messages(&st.db.lock().unwrap(), &session_id)?;
    let convo = to_llm_messages(&history);
    if convo.len() < 2 {
        return Err("这段对话还很短，用不着压缩".to_string());
    }
    let summary = compact(&app, &cfg, &model, &api_key, &convo, COMPACT_PROMPT).await?;
    append_message(&st.db.lock().unwrap(), &session_id, "summary", &summary)?;
    Ok(summary)
}

/// `/export`: the conversation as Markdown in `<workspace>/exports/`, returning the file path.
pub fn export_session(app: &AppHandle, session_id: &str) -> Result<String, String> {
    let st = app.state::<AppState>();
    let workspace = PathBuf::from(st.runtime.lock().unwrap().config.agent_workspace.trim());
    let history = get_session_messages(&st.db.lock().unwrap(), session_id)?;
    let mut md = format!("# Glimpse 对话导出\n\n导出时间：{}\n\n", chrono::Local::now().format("%Y-%m-%d %H:%M"));
    for m in &history {
        match m.role.as_str() {
            "user" => md.push_str(&format!("## 你\n\n{}\n\n", m.content.trim())),
            "assistant" => {
                let (prose, _) = parse_tool_blocks(&m.content);
                if !prose.is_empty() {
                    md.push_str(&format!("## Glimpse\n\n{prose}\n\n"));
                }
            }
            "summary" => md.push_str(&format!("> 前文摘要\n>\n> {}\n\n", m.content.trim().replace('\n', "\n> "))),
            "tool" => {
                if let Ok(card) = serde_json::from_str::<ToolCard>(&m.content) {
                    md.push_str(&format!("- `{}` {} · {}\n\n", card.tool, card.summary, card.status));
                }
            }
            _ => {}
        }
    }
    let dir = workspace.join("exports");
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建 {}：{e}", dir.display()))?;
    let path = dir.join(format!("对话-{}.md", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    std::fs::write(&path, md).map_err(|e| format!("写入 {} 失败：{e}", path.display()))?;
    Ok(path.to_string_lossy().to_string())
}

/// Summarises the conversation so far so it can continue in a fresh, short context.
pub(crate) async fn compact(
    app: &AppHandle,
    cfg: &crate::storage::config::AppConfig,
    model: &str,
    api_key: &str,
    convo: &[ChatMessageInput],
    prompt: &str,
) -> Result<String, String> {
    let st = app.state::<AppState>();
    // Long tool outputs are trimmed: the summary needs what was learned, not every byte.
    let transcript = convo
        .iter()
        .map(|m| {
            let who = if m.role == "assistant" { "助手" } else { "用户 / 工具结果" };
            format!("【{who}】\n{}", m.content.chars().take(4000).collect::<String>())
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let input = [ChatMessageInput { role: "user".into(), content: transcript, image: None }];
    // Summing up is upkeep: the light model does it, the chosen one when no light model is set.
    let model = Some(cfg.light_model.trim()).filter(|m| !m.is_empty()).unwrap_or(model);
    let (summary, usage) =
        stream_completion(&st.http_client, cfg.provider, &cfg.base_url, api_key, model, prompt, &input, |_| {})
            .await
            .map_err(|e| format!("压缩上下文失败：{e}"))?;
    let _ = record_usage(&st.db.lock().unwrap(), &usage, false, crate::storage::ledger::Origin { source: crate::storage::ledger::source::UPKEEP, session_id: None });
    Ok(summary.trim().to_string())
}

/// What the next request of a conversation would carry, for `/context`.
#[derive(Debug, Clone, Serialize)]
/// In estimated tokens.
pub struct ContextUsage {
    pub system_tokens: usize,
    pub conversation_tokens: usize,
    pub tool_tokens: usize,
    pub messages: usize,
    /// Prompt size at which a conversation is folded into a summary on its own.
    pub compact_at_tokens: usize,
}

pub fn context_usage(app: &AppHandle, session_id: Option<&str>, agent: bool) -> Result<ContextUsage, String> {
    let st = app.state::<AppState>();
    let workspace = PathBuf::from(st.runtime.lock().unwrap().config.agent_workspace.trim());
    let (history, memories, connected) = {
        let conn = st.db.lock().unwrap();
        let history = match session_id {
            Some(sid) => get_session_messages(&conn, sid)?,
            None => Vec::new(),
        };
        (history, crate::storage::projects::memories_for_session(&conn, session_id)?, Toolset::load(&conn)?.prompt())
    };
    let system = if agent {
        let home = dirs::home_dir().map(|h| h.to_string_lossy().to_string()).unwrap_or_default();
        let (global_docs, project_docs, skills) =
            (global_instructions(), project_instructions(&workspace), discover_skills(&workspace));
        build_agent_prompt(
            &AgentContext {
                workspace: &workspace.to_string_lossy(),
                home: &home,
                memories: &memories,
                global_docs: global_docs.as_deref(),
                project_docs: project_docs.as_deref(),
                skills: &skills,
                connected: &connected,
            },
        )
    } else {
        crate::llm::prompts::build_chat_prompt(&memories, "", &connected)
    };
    let convo = to_llm_messages(&history);
    let tool_tokens: usize = convo
        .iter()
        .filter(|m| m.role == "user" && m.content.starts_with("[工具结果]"))
        .map(|m| estimate_tokens(&m.content))
        .sum();
    let total: usize = convo.iter().map(|m| estimate_tokens(&m.content)).sum();
    Ok(ContextUsage {
        system_tokens: estimate_tokens(&system),
        conversation_tokens: total - tool_tokens,
        tool_tokens,
        messages: history.len(),
        compact_at_tokens: COMPACT_AT_TOKENS,
    })
}

/// Runs a read-only subagent on `prompt` in a fresh context and returns its summary. Its tool
/// calls never enter the main conversation, which is the point: exploration that would fill
/// the main context with file contents comes back as a short report.
async fn run_subagent(ctx: &RunCtx<'_>, prompt: &str) -> Result<String, String> {
    let st = ctx.app.state::<AppState>();
    let home = dirs::home_dir().map(|h| h.to_string_lossy().to_string()).unwrap_or_default();
    // Only the connected tools that look things up without asking anyone.
    let lookups = ctx.connected.lookups();
    let system = build_subagent_prompt(&ctx.workspace.to_string_lossy(), &home, &lookups.prompt());
    let mut convo = vec![ChatMessageInput { role: "user".into(), content: prompt.to_string(), image: None }];
    for step in 0..=SUBAGENT_MAX_STEPS {
        let last = step == SUBAGENT_MAX_STEPS;
        let tools = crate::engine::agent_tools::native_tool_schema(&lookups);
        clear_old_tool_results(&mut convo, system.chars().count());
        let (reply, usage) = crate::llm::provider::stream_completion_tools(
            &st.http_client,
            ctx.cfg.provider,
            &ctx.cfg.base_url,
            ctx.api_key,
            ctx.model,
            &system,
            &convo,
            None,
            (!last).then_some(&tools),
            |_| {},
        )
        .await?;
        let _ = record_usage(&st.db.lock().unwrap(), &usage, false, crate::storage::ledger::Origin { source: crate::storage::ledger::source::AGENT, session_id: Some(ctx.session_id) });
        let (prose, calls) = parse_calls(&reply, &lookups);
        if let Some(summary) = calls.iter().find_map(|c| match c {
            Ok(ToolCall::Finish { summary, .. }) => Some(summary.clone()),
            _ => None,
        }) {
            return Ok(if summary.trim().is_empty() { prose } else { summary });
        }
        if calls.is_empty() || last {
            return Ok(prose);
        }
        convo.push(ChatMessageInput { role: "assistant".into(), content: reply, image: None });
        let mut results = Vec::new();
        for call in calls {
            let text = match call {
                Ok(ToolCall::Assistant(call)) if crate::engine::assistant::effect(&call) == crate::engine::assistant::Effect::Read => {
                    let summary = crate::engine::assistant::summary(&call);
                    match crate::engine::assistant::run(ctx.app, None, &call).await {
                        Ok(out) => format!("[工具结果] {} {summary} · 成功\n{}", call.tool, out.output),
                        Err(e) => format!("[工具结果] {} {summary} · 失败\n{e}", call.tool),
                    }
                }
                Ok(ToolCall::Connected(call)) => {
                    let (name, summary) = (call.exposed.clone(), call.summary());
                    // Still a lookup that runs without asking, as when the subagent got it.
                    let allowed = crate::engine::connectors::current(ctx.app, &call).and_then(|c| {
                        if c.read_only && !c.asks {
                            Ok(c)
                        } else {
                            Err(format!("外部工具 {name} 现在要先问过用户，子代理不能用。"))
                        }
                    });
                    match allowed {
                        Ok(call) => match crate::engine::connectors::run(ctx.app, &call).await {
                            Ok(out) => format!("[工具结果] {name} {summary} · 成功\n{}", spill(&out)),
                            Err(e) => format!("[工具结果] {name} {summary} · 失败\n{}", spill(&e)),
                        },
                        Err(e) => format!("[工具结果] {name} {summary} · 失败\n{e}"),
                    }
                }
                Ok(call @ (ToolCall::Read { .. } | ToolCall::List { .. } | ToolCall::Glob { .. } | ToolCall::Search { .. })) => {
                    let (name, summary) = (call.name().to_string(), call.summary());
                    let ws = ctx.workspace.to_path_buf();
                    match tokio::task::spawn_blocking(move || execute(&call, &ws)).await {
                        Ok(Ok(out)) => format!("[工具结果] {name} {summary} · 成功\n{out}"),
                        Ok(Err(e)) => format!("[工具结果] {name} {summary} · 失败\n{e}"),
                        Err(e) => format!("[工具结果] {name} · 失败\n工具线程异常：{e}"),
                    }
                }
                Ok(other) => format!("[工具结果] {} · 失败\n子代理只能读取和查找（Read / List / Glob / Search / WebSearch / WebFetch / Info 和各种查看），把需要改动的地方写进汇报里。", other.name()),
                Err(e) => format!("[工具结果] ? · 失败\n{e}"),
            };
            results.push(text);
        }
        if step + 1 == SUBAGENT_MAX_STEPS {
            results.push(SUBAGENT_WRAP_UP.into());
        }
        convo.push(ChatMessageInput { role: "user".into(), content: results.join("\n\n"), image: None });
    }
    unreachable!("the last step always returns")
}

/// One file's state before this run first changed it: its bytes, or `None` if it did not exist.
#[derive(Debug, Clone)]
pub struct FileSnapshot {
    pub path: PathBuf,
    pub before: Option<Vec<u8>>,
}

/// The files one agent run changed, in the order it first touched them.
#[derive(Debug, Clone)]
pub struct RunCheckpoint {
    pub run_id: String,
    pub started: std::time::Instant,
    pub files: Vec<FileSnapshot>,
}

/// Runs per conversation that `/rewind` can still undo, newest first.
const RUNS_KEPT: usize = 20;
/// Conversations whose runs can be undone; the one with the oldest latest run goes first.
const SESSIONS_KEPT: usize = 10;

/// Opens a checkpoint for a new run of `session_id`, dropping the oldest ones past the limits.
fn open_checkpoint(checkpoints: &mut std::collections::HashMap<String, Vec<RunCheckpoint>>, session_id: &str, run_id: &str) {
    if !checkpoints.contains_key(session_id) && checkpoints.len() >= SESSIONS_KEPT {
        let stalest = checkpoints
            .iter()
            .min_by_key(|(_, runs)| runs.last().map(|r| r.started))
            .map(|(sid, _)| sid.clone());
        if let Some(sid) = stalest {
            checkpoints.remove(&sid);
        }
    }
    let runs = checkpoints.entry(session_id.to_string()).or_default();
    runs.push(RunCheckpoint { run_id: run_id.to_string(), started: std::time::Instant::now(), files: Vec::new() });
    if runs.len() > RUNS_KEPT {
        runs.drain(..runs.len() - RUNS_KEPT);
    }
}

/// Records a file's current state the first time this run is about to change it.
fn snapshot_before_write(ctx: &RunCtx<'_>, path: &Path) {
    let st = ctx.app.state::<AppState>();
    let mut rt = st.runtime.lock().unwrap();
    let fresh = rt.agent_checkpoints.get(ctx.session_id).and_then(|runs| runs.last()).is_none_or(|c| c.run_id != ctx.run_id);
    if fresh {
        open_checkpoint(&mut rt.agent_checkpoints, ctx.session_id, &ctx.run_id);
    }
    let runs = rt.agent_checkpoints.get_mut(ctx.session_id).expect("opened above");
    let run = runs.last_mut().expect("pushed above");
    if run.files.iter().any(|f| f.path == path) {
        return;
    }
    run.files.push(FileSnapshot { path: path.to_path_buf(), before: std::fs::read(path).ok() });
}

/// `/rewind`: puts back every file the latest run of this session changed with Write / Edit,
/// deleting the ones it created. Command side effects cannot be undone and are not attempted.
pub fn rewind_last_run(app: &AppHandle, session_id: &str) -> Result<Vec<String>, String> {
    let checkpoint = {
        let st = app.state::<AppState>();
        let mut rt = st.runtime.lock().unwrap();
        rt.agent_checkpoints.get_mut(session_id).and_then(Vec::pop)
    };
    let Some(checkpoint) = checkpoint else {
        return Err("Agent 在这段对话里用 Write / Edit 改过文件后就能撤销（记录最近 10 段对话、每段最近 20 轮的改动，保存到 Glimpse 退出为止）".into());
    };
    let mut restored = Vec::new();
    for f in checkpoint.files.iter().rev() {
        let shown = f.path.display().to_string();
        let result = match &f.before {
            Some(bytes) => std::fs::write(&f.path, bytes).map(|_| format!("已还原 {shown}")),
            None => std::fs::remove_file(&f.path).map(|_| format!("已删除新建的 {shown}")),
        };
        restored.push(result.unwrap_or_else(|e| format!("{shown} 没能恢复：{e}")));
    }
    Ok(restored)
}

/// `/diff`: every file the agent changed with Write / Edit in this session (since the app
/// started), compared with how it was before the agent first touched it.
pub fn session_changes(app: &AppHandle, session_id: &str) -> Vec<String> {
    let firsts: Vec<FileSnapshot> = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        let mut firsts: Vec<FileSnapshot> = Vec::new();
        for f in rt.agent_checkpoints.get(session_id).into_iter().flatten().flat_map(|run| &run.files) {
            if !firsts.iter().any(|x| x.path == f.path) {
                firsts.push(FileSnapshot { path: f.path.clone(), before: f.before.clone() });
            }
        }
        firsts
    };
    describe_changes(firsts)
        .into_iter()
        .map(|c| match c.kind {
            "新建" => format!("新建 {} · {} 行", c.path, c.added),
            "删除" => format!("删除 {}", c.path),
            _ => format!("修改 {} · +{} -{}", c.path, c.added, c.removed),
        })
        .collect()
}

/// One file the agent changed, compared with how it was before.
#[derive(Debug, Clone, Serialize)]
pub struct FileChange {
    /// 新建 · 修改 · 删除
    pub kind: &'static str,
    pub path: String,
    pub added: usize,
    pub removed: usize,
}

/// The files the session's latest run changed, shown under its answer with an undo button.
pub fn last_run_changes(app: &AppHandle, session_id: &str) -> Vec<FileChange> {
    let files: Vec<FileSnapshot> = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        rt.agent_checkpoints
            .get(session_id)
            .and_then(|runs| runs.last())
            .map(|run| run.files.iter().map(|f| FileSnapshot { path: f.path.clone(), before: f.before.clone() }).collect())
            .unwrap_or_default()
    };
    describe_changes(files)
}

fn describe_changes(files: Vec<FileSnapshot>) -> Vec<FileChange> {
    let mut out = Vec::new();
    for f in files {
        let path = f.path.display().to_string();
        let now = std::fs::read(&f.path).ok();
        let change = match (&f.before, &now) {
            (None, None) => continue,
            (Some(a), Some(b)) if a == b => continue,
            (None, Some(b)) => FileChange { kind: "新建", path, added: String::from_utf8_lossy(b).lines().count(), removed: 0 },
            (Some(a), None) => FileChange { kind: "删除", path, added: 0, removed: String::from_utf8_lossy(a).lines().count() },
            (Some(a), Some(b)) => {
                let (added, removed) = line_delta(&String::from_utf8_lossy(a), &String::from_utf8_lossy(b));
                FileChange { kind: "修改", path, added, removed }
            }
        };
        out.push(change);
    }
    out
}

/// Lines added and removed between two texts, counted as multisets (moved lines count as kept).
fn line_delta(before: &str, after: &str) -> (usize, usize) {
    let mut count: std::collections::HashMap<&str, i64> = std::collections::HashMap::new();
    for l in before.lines() {
        *count.entry(l.trim_end()).or_default() -= 1;
    }
    for l in after.lines() {
        *count.entry(l.trim_end()).or_default() += 1;
    }
    let added = count.values().filter(|&&n| n > 0).map(|&n| n as usize).sum();
    let removed = count.values().filter(|&&n| n < 0).map(|&n| (-n) as usize).sum();
    (added, removed)
}

async fn run_tool(ctx: &RunCtx<'_>, call: ToolCall) -> ToolCard {
    let (app, session_id, mode, workspace) = (ctx.app, ctx.session_id, ctx.mode, ctx.workspace);
    let in_ws = call.in_workspace(workspace);
    let mut card = ToolCard {
        undo: None,
        confirm: None,
        id: Uuid::new_v4().to_string(),
        tool: call.name().to_string(),
        summary: call.summary(),
        detail: call.detail(),
        status: "running".into(),
        output: None,
        note: None,
    };
    let show = |card: &ToolCard| emit(app, AgentEvent::Tool { session_id: session_id.to_string(), card: card.clone() });

    if let ToolCall::Assistant(c) = &call {
        if c.tool == "Ask" {
            (card.detail, card.note) = crate::engine::assistant::ask_card(c);
            card.status = "pending".into();
            let question = Question::ask_reply(app, &card.id, session_id);
            show(&card);
            refresh_status(app, Some("待审批 · 有个问题要问你".into()));
            let answer = question.answer().await;
            refresh_status(app, None);
            ask_outcome(&mut card, answer);
            show(&card);
            return card;
        }
    }

    // A change to the user's data is pinned to its target first, so the approval card says
    // exactly what will change and the approved call hits that item.
    let call = match call {
        ToolCall::Assistant(c) if crate::engine::assistant::effect(&c) == crate::engine::assistant::Effect::Change => {
            match crate::engine::assistant::prepare(app, &c) {
                Ok((what, pinned)) => {
                    card.summary = what;
                    ToolCall::Assistant(pinned)
                }
                Err(e) => {
                    card.status = "error".into();
                    card.output = Some(e);
                    show(&card);
                    return card;
                }
            }
        }
        // Under the user's rules as they are now, not as when the run started.
        ToolCall::Connected(c) => match crate::engine::connectors::current(app, &c) {
            Ok(c) => ToolCall::Connected(c),
            Err(e) => {
                card.status = "error".into();
                card.output = Some(e);
                show(&card);
                return card;
            }
        },
        other => other,
    };

    // Commands get a second look: in Auto a risky one is asked about even inside the
    // workspace, and in every asking mode the reason is shown on the approval bar.
    let risk = match &call {
        ToolCall::Command { command, cwd, .. } if mode != AgentMode::Turbo => {
            let dir = cwd.as_deref().map_or_else(|| workspace.to_path_buf(), |c| resolve_path(workspace, c));
            crate::engine::command_guard::review(command, &dir, workspace)
        }
        _ => None,
    };
    let decision = match &call {
        ToolCall::Connected(c) => decide_connected(mode, c),
        _ => match decide(mode, call.class(), in_ws) {
            Decision::Allow if risk.is_some() => Decision::Ask,
            d => d,
        },
    };
    match decision {
        Decision::Deny => {
            card.status = "denied".into();
            card.note = Some("只读模式自动拒绝".into());
            show(&card);
            return card;
        }
        Decision::Allow => {
            card.note = match (&call, mode, call.class()) {
                (_, _, ToolClass::Read) => None,
                (ToolCall::Connected(c), AgentMode::Turbo, _) if c.asks => Some("Turbo 自动通过".into()),
                (ToolCall::Connected(_), _, _) => Some("已设为直接执行".into()),
                (_, AgentMode::Auto, _) => Some("工作区内自动通过".into()),
                _ => Some("Turbo 自动通过".into()),
            };
        }
        Decision::Ask => {
            card.status = "pending".into();
            card.note = match &call {
                ToolCall::Connected(_) => None,
                _ => risk.clone().or_else(|| (mode == AgentMode::Auto).then(|| "工作区外".to_string())),
            };
            let question = Question::ask(app, &card.id, session_id);
            show(&card);
            refresh_status(app, Some(format!("待审批 · {}", card.tool)));
            let approved = question.answer().await.unwrap_or(false);
            refresh_status(app, None);
            if !approved {
                card.status = "denied".into();
                card.note = Some("你拒绝了".into());
                show(&card);
                return card;
            }
            card.note = Some("你批准了".into());
            card.status = "running".into();
        }
    }

    show(&card);
    if let ToolCall::Write { path, .. } | ToolCall::Edit { path, .. } = &call {
        snapshot_before_write(ctx, &resolve_path(workspace, path));
    }
    let result = match &call {
        ToolCall::Task { prompt, .. } => run_subagent(ctx, prompt).await,
        ToolCall::Assistant(c) => match crate::engine::assistant::run(app, Some(session_id), c).await {
            Ok(out) => {
                card.undo = out.undo;
                Ok(out.output)
            }
            Err(e) => Err(e),
        },
        ToolCall::Connected(c) => crate::engine::connectors::run(app, c).await.map(|out| spill(&out)).map_err(|e| spill(&e)),
        _ => {
            let ws = workspace.to_path_buf();
            tokio::task::spawn_blocking(move || execute(&call, &ws))
                .await
                .unwrap_or_else(|e| Err(format!("工具线程异常：{e}")))
        }
    };
    match result {
        Ok(out) => {
            card.status = "done".into();
            card.output = Some(crate::storage::logs::redact_secrets(&out));
        }
        Err(out) => {
            card.status = "error".into();
            card.output = Some(crate::storage::logs::redact_secrets(&out));
        }
    }
    show(&card);
    card
}

/// A question to the user about a pending card of the agent or of a chat reply: agree or refuse
/// (`respond`), or a reply to an `Ask` (`reply`). It is withdrawn when dropped, also when the
/// reply that asked is stopped meanwhile.
pub(crate) struct Question<'a, T = bool> {
    app: &'a AppHandle,
    card_id: String,
    answer: oneshot::Receiver<T>,
}

impl<'a> Question<'a, bool> {
    /// Asks about the card `card_id` in the conversation `session_id`. With the panel closed the
    /// orb says so, and a click on it opens that conversation.
    pub(crate) fn ask(app: &'a AppHandle, card_id: &str, session_id: &str) -> Self {
        let (tx, answer) = oneshot::channel();
        wait_on_user(app, card_id, session_id, Answer::Approve(tx));
        Question { app, card_id: card_id.to_string(), answer }
    }
}

impl<'a> Question<'a, String> {
    /// Puts the `Ask` on card `card_id` to the user and waits for what they pick or write.
    pub(crate) fn ask_reply(app: &'a AppHandle, card_id: &str, session_id: &str) -> Self {
        let (tx, answer) = oneshot::channel();
        wait_on_user(app, card_id, session_id, Answer::Reply(tx));
        Question { app, card_id: card_id.to_string(), answer }
    }
}

impl<T> Question<'_, T> {
    /// `None` when the question was dropped: a new agent run started, or the run was stopped.
    pub(crate) async fn answer(mut self) -> Option<T> {
        (&mut self.answer).await.ok()
    }
}

fn wait_on_user(app: &AppHandle, card_id: &str, session_id: &str, answer: Answer) {
    let hinted = {
        let st = app.state::<AppState>();
        let mut rt = st.runtime.lock().unwrap();
        rt.agent_approvals.insert(card_id.to_string(), Approval { session_id: session_id.to_string(), answer });
        if !rt.panel_open {
            rt.hook_phrase = Some(WAITING_HINT.to_string());
        }
        !rt.panel_open
    };
    if hinted {
        emit_state(app);
    }
}

impl<T> Drop for Question<'_, T> {
    fn drop(&mut self) {
        let cleared = {
            let st = self.app.state::<AppState>();
            let mut rt = st.runtime.lock().unwrap();
            rt.agent_approvals.remove(&self.card_id);
            // The orb stops asking once nothing waits on the user any more.
            let settled = rt.agent_approvals.is_empty() && rt.agent_status != AgentStatus::WaitingApproval;
            let asking = rt.hook_phrase.as_deref().is_some_and(|p| p.starts_with("待审批"));
            if settled && asking {
                rt.hook_phrase = None;
            }
            settled && asking
        };
        if cleared {
            emit_state(self.app);
        }
    }
}

/// Resolves a pending approval; `false` when it already expired (run stopped or answered).
pub fn respond(app: &AppHandle, card_id: &str, approve: bool) -> bool {
    let st = app.state::<AppState>();
    let mut rt = st.runtime.lock().unwrap();
    if !matches!(rt.agent_approvals.get(card_id), Some(Approval { answer: Answer::Approve(_), .. })) {
        return false;
    }
    match rt.agent_approvals.remove(card_id) {
        Some(Approval { answer: Answer::Approve(tx), .. }) => tx.send(approve).is_ok(),
        _ => false,
    }
}

/// Answers a pending `Ask`; `false` when it already expired (run stopped or answered).
pub fn reply(app: &AppHandle, card_id: &str, text: &str) -> bool {
    let st = app.state::<AppState>();
    let mut rt = st.runtime.lock().unwrap();
    if !matches!(rt.agent_approvals.get(card_id), Some(Approval { answer: Answer::Reply(_), .. })) {
        return false;
    }
    match rt.agent_approvals.remove(card_id) {
        Some(Approval { answer: Answer::Reply(tx), .. }) => tx.send(text.to_string()).is_ok(),
        _ => false,
    }
}

/// What the model is told once the user answered its `Ask`, or why there is no answer.
pub(crate) fn ask_outcome(card: &mut ToolCard, answer: Option<String>) {
    match answer {
        Some(text) => {
            card.status = "done".into();
            card.output = Some(format!("用户的回答：{text}"));
        }
        None => {
            card.status = "denied".into();
            card.note = Some("没有等到回答".into());
            card.output = Some("用户没有回答这个问题。".into());
        }
    }
}

/// Stops the agent working in `session_id`. Its pending approvals end with it: each question is
/// withdrawn as the stopped run lets go of it. `false` when no agent was working there.
pub fn stop_run(app: &AppHandle, session_id: &str) -> bool {
    let run = app.state::<AppState>().runtime.lock().unwrap().agent_runs.remove(session_id);
    let Some(run) = run else { return false };
    run.stop();
    refresh_status(app, None);
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_status_follows_the_runs() {
        use super::{status_of, AgentStatus};
        assert_eq!(status_of(false, true), AgentStatus::Off);
        assert_eq!(status_of(true, false), AgentStatus::Running);
        assert_eq!(status_of(true, true), AgentStatus::WaitingApproval);
    }

    use super::*;

    #[test]
    fn undo_history_keeps_recent_runs_of_recent_conversations() {
        let mut checkpoints = std::collections::HashMap::new();
        for run in 0..25 {
            open_checkpoint(&mut checkpoints, "busy", &format!("r{run}"));
        }
        let busy = &checkpoints["busy"];
        assert_eq!((busy.len(), busy[0].run_id.as_str(), busy[RUNS_KEPT - 1].run_id.as_str()), (RUNS_KEPT, "r5", "r24"));
        for s in 0..SESSIONS_KEPT {
            open_checkpoint(&mut checkpoints, &format!("s{s}"), "r");
        }
        assert_eq!(checkpoints.len(), SESSIONS_KEPT);
        assert!(!checkpoints.contains_key("busy"), "the conversation touched longest ago goes first");
    }

    #[test]
    fn tells_a_final_answer_from_an_announced_step() {
        assert!(reads_as_final("构建失败的原因是 Cargo.toml 里 tokio 少了 macros 特性。已经补上并重新构建通过，现在 `cargo run` 可以正常启动了。"));
        assert!(!reads_as_final("我已经看过了目录结构，入口在 src/main.rs，配置在 config.toml。接下来我读一下 main.rs 看看启动流程。"));
        assert!(!reads_as_final("找到了三个相关文件，分别处理登录、注册和找回密码的逻辑，下面是它们的关系："));
        assert!(!reads_as_final("好的，完成了。"));
    }

    #[test]
    fn a_second_failure_for_the_same_reason_says_stop() {
        let mut guard = LoopGuard::default();
        let miss = |line: u32| format!("old 内容在文件里找不到，最接近的是第 {line} 行：\n…");
        assert_eq!(guard.note_failure("Edit", &miss(12)), None);
        assert_eq!(guard.note_failure("Edit", &miss(40)), Some(SAME_CAUSE_STOP));
        assert_eq!(guard.note_failure("Edit", "old 内容出现了 3 次（第 1、5、9 行）。"), None);
        assert_eq!(guard.note_failure("Command", "退出码 1\nerror[E0425]: cannot find value `x`"), None);
        assert_eq!(guard.note_failure("Command", "退出码 1\nerror[E0308]: mismatched types"), None);
        assert_eq!(guard.note_failure("Command", "退出码 101\nerror[E0308]: mismatched types"), Some(SAME_CAUSE_STOP));
    }

    fn msg(role: &str, content: &str) -> MessageItem {
        MessageItem { id: "x".into(), session_id: "s".into(), role: role.into(), content: content.into(), created_at: 0 }
    }

    #[test]
    fn history_maps_tool_cards_to_user_turns_and_merges() {
        let card = ToolCard {
            undo: None,
            confirm: None,
            id: "1".into(),
            tool: "Read".into(),
            summary: "a.txt".into(),
            detail: None,
            status: "done".into(),
            output: Some("hello".into()),
            note: None,
        };
        let items = vec![
            msg("user", "看下 a.txt"),
            msg("tool", &serde_json::to_string(&card).unwrap()),
            msg("tool", &serde_json::to_string(&card).unwrap()),
            msg("assistant", "内容是 hello"),
        ];
        let out = to_llm_messages(&items);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].role, "user");
        assert!(out[0].content.contains("[工具结果] Read a.txt · 成功"));
        assert_eq!(out[1].role, "assistant");
    }

    #[test]
    fn history_starts_from_latest_summary() {
        let items = vec![msg("user", "很早的问题"), msg("summary", "做到了第三步"), msg("user", "继续")];
        let out = to_llm_messages(&items);
        assert_eq!(out.len(), 1);
        assert!(out[0].content.contains("做到了第三步") && out[0].content.contains("继续"));
        assert!(!out[0].content.contains("很早的问题"));
    }


    #[test]
    fn mention_candidates_browse_folders() {
        let dir = std::env::temp_dir().join(format!("glimpse-mention-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Sub")).unwrap();
        std::fs::write(dir.join("notes.md"), "x").unwrap();
        let base = dir.to_string_lossy().replace('\\', "/");
        let all = mention_candidates(&dir, &format!("{base}/"));
        assert_eq!(all, vec![format!("{base}/Sub/"), format!("{base}/notes.md")]);
        assert_eq!(mention_candidates(&dir, &format!("{base}/no")), vec![format!("{base}/notes.md")]);
        assert_eq!(mention_candidates(&dir, "notes"), vec!["notes.md".to_string()]);
        assert!(!mention_candidates(&dir, "~/").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_skill_front_matter() {
        let (n, d) = skill_front_matter("---\nname: better-ui\ndescription: Build UIs. Use when asked.\n---\n# body");
        assert_eq!((n.as_deref(), d.as_deref()), (Some("better-ui"), Some("Build UIs. Use when asked.")));
        let (n, d) = skill_front_matter("---\nname: \"x\"\ndescription: >\n  first line\n  second line\nlicense: MIT\n---\n");
        assert_eq!((n.as_deref(), d.as_deref()), (Some("x"), Some("first line second line")));
        assert_eq!(skill_front_matter("# no front matter"), (None, None));
    }

    #[test]
    fn repeated_lines_collapse_but_code_stays() {
        let s = "我来备份并优化 profile 文件。\n\n我来备份并优化 profile 文件。\n\n我来备份并优化 profile 文件。";
        assert_eq!(collapse_repeats(s), "我来备份并优化 profile 文件。");
        let code = "看这里：\n```\n    }\n    }\nreturn value;\nreturn value;\n```";
        assert_eq!(collapse_repeats(code), code);
        assert_eq!(collapse_repeats("第一段\n\n第二段内容"), "第一段\n\n第二段内容");
    }

    #[test]
    fn line_delta_counts_changed_lines() {
        assert_eq!(line_delta("a
b
c
", "a
B
c
d
"), (2, 1));
        assert_eq!(line_delta("a
b
", "b
a
"), (0, 0));
    }

    #[test]
    fn old_tool_results_shrink_and_recent_ones_stay() {
        let big = format!("[工具结果] Read a.txt · 成功
{}", "x".repeat(5000));
        let mut convo: Vec<ChatMessageInput> = (0..4)
            .flat_map(|_| {
                [
                    ChatMessageInput { role: "assistant".into(), content: "读一下".into(), image: None },
                    ChatMessageInput { role: "user".into(), content: big.clone(), image: None },
                ]
            })
            .collect();
        // Below the pressure line nothing changes, so the cached prefix stays valid.
        let before = convo.clone();
        let _ = clear_old_tool_results(&mut convo, 1000);
        assert!(convo.iter().zip(&before).all(|(a, b)| a.content == b.content));

        let mut convo: Vec<ChatMessageInput> = convo.into_iter().chain(before.clone()).collect();
        let _ = clear_old_tool_results(&mut convo, 1000);
        let sizes: Vec<usize> = convo.iter().filter(|m| m.role == "user").map(|m| m.content.chars().count()).collect();
        assert!(sizes[..6].iter().all(|&n| n < 600), "{sizes:?}");
        assert!(sizes[6] > 5000 && sizes[7] > 5000, "{sizes:?}");
        assert!(convo[1].content.starts_with("[工具结果] Read a.txt") && convo[1].content.ends_with("xxx"));
        let once = convo.clone();
        let _ = clear_old_tool_results(&mut convo, 1000);
        assert!(convo.iter().zip(&once).all(|(a, b)| a.content == b.content), "pruning twice changes nothing");
    }

    #[test]
    fn finds_mentions() {
        assert_eq!(
            mentioned_paths("看下 @src/a.ts 和 @\"my notes/b.md\"，邮箱 x@y.com 不算，@src/a.ts 重复"),
            vec!["src/a.ts".to_string(), "my notes/b.md".to_string()]
        );
    }
}
