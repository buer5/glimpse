//! One chat reply with tools. The model answers; the calls it makes run (lookups and additions
//! at once, changes as confirmation cards) and their results go back to it, until it answers
//! without calling one. Each round and its cards are saved to the session as they happen, so the
//! history the next message reloads is the conversation the model actually had.

use crate::engine::agent::{tool_result_text, Question, ToolCard};
use crate::engine::assistant::{self, Call, Effect, Surface};
use crate::engine::connectors::{self, ConnectedCall, Toolset};
use crate::llm::prompts::{LayeredPrompt, CHAT_COMPACT_PROMPT, PRIVACY_SENTINEL};
use crate::llm::provider::{
    native_calls_as_blocks_vec, stream_completion_native, ChatMessageInput, NativeMessage, NativeToolCall,
    NativeToolResult, StreamUsage,
};
use crate::llm::vision_fallback::screen_completion;
use crate::state::AppState;
use crate::storage::config::AppConfig;
use crate::storage::history::{append_message, move_message_to_end, update_message_content};
use rusqlite::OptionalExtension;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

/// Rounds of tool calls before the model has to answer with what it has.
const MAX_TOOL_ROUNDS: usize = 8;
/// Page text a chat round gets from WebFetch; chat has no Read to page through the rest.
const CHAT_PAGE_CHARS: usize = 6000;
/// The same for what a connected tool returns.
const CHAT_RESULT_CHARS: usize = 8000;
const ANSWER_NOW: &str = "[系统提示] 工具已经调用了好几轮，这次请依据上面的结果直接回答，不要再调用工具。";

pub struct Turn<'a> {
    pub app: &'a AppHandle,
    pub cfg: &'a AppConfig,
    pub api_key: &'a str,
    pub model: &'a str,
    pub system: &'a str,
    pub session_id: &'a str,
    pub request_id: &'a str,
    /// The window a screenshot on the last user message belongs to.
    pub screen_hwnd: Option<isize>,
    /// WebSearch / WebFetch may go out to the web.
    pub web: bool,
    /// Who the reply is for, which decides the tools on offer.
    pub surface: Surface,
    /// Show the cards in the panel as they run; a reply spoken in the background has no panel.
    pub announce: bool,
    /// Stored rows that stay after a summary when a long conversation is folded: the new user
    /// message, and the spoken brief of a voice turn.
    pub keep_last: Vec<String>,
    /// The tools of the services the user connected.
    pub connected: Toolset,
}

pub struct TurnReply {
    /// The answer: the prose of the last round.
    pub text: String,
    pub usage: StreamUsage,
    /// The task the model asked Agents mode to take on.
    pub agent_task: Option<String>,
    /// Rounds with tool calls were saved to the session ahead of the answer.
    pub saved_rounds: bool,
    pub privacy_blocked: bool,
}

pub async fn run(
    turn: Turn<'_>,
    messages: Vec<ChatMessageInput>,
    mut on_delta: impl FnMut(&str),
) -> Result<TurnReply, String> {
    let st = turn.app.state::<AppState>();
    let messages = compact_if_long(&turn, messages).await?;
    let mut native_messages: Vec<NativeMessage> = messages.into_iter().map(NativeMessage::Plain).collect();
    let layered_system = LayeredPrompt::single(turn.system.to_string());
    let own: Vec<Value> = assistant::schema(turn.surface)
        .into_iter()
        .filter(|t| turn.web || !matches!(t["function"]["name"].as_str(), Some("WebSearch" | "WebFetch")))
        .collect();
    let mut usage = StreamUsage::default();
    let mut agent_task = None;
    let mut saved_rounds = false;
    for round in 0.. {
        let offer = round < MAX_TOOL_ROUNDS;
        // Rebuilt each round: tools looked up with ToolSearch join the offer.
        let schema = Value::Array(own.iter().cloned().chain(turn.connected.schema()).collect());
        let tools = offer.then_some(&schema);
        let mut filter = FenceFilter::default();
        let mut emit = |d: &str| {
            let shown = filter.feed(d);
            if !shown.is_empty() {
                on_delta(&shown);
            }
        };
        let has_screen = native_messages.iter().any(|m| matches!(m, NativeMessage::Plain(p) if p.image.is_some()));
        let (reply_text, native_calls, spent) = match turn.screen_hwnd {
            Some(hwnd) if has_screen => {
                let plain: Vec<ChatMessageInput> = native_messages
                    .iter()
                    .filter_map(|m| match m {
                        NativeMessage::Plain(p) => Some(p.clone()),
                        _ => None,
                    })
                    .collect();
                let (reply, spent) =
                    screen_completion(&st, turn.cfg, turn.api_key, turn.model, turn.system, plain, hwnd, round == 0, tools, &mut emit)
                        .await?;
                (reply, Vec::new(), spent)
            }
            _ => {
                let resp = stream_completion_native(
                    &st.http_client,
                    turn.cfg.provider,
                    &turn.cfg.base_url,
                    turn.api_key,
                    turn.model,
                    &layered_system,
                    &native_messages,
                    turn.cfg.thinking_level,
                    tools,
                    &mut emit,
                )
                .await?;
                (resp.text, resp.tool_calls, resp.usage)
            }
        };
        usage.input_tokens += spent.input_tokens;
        usage.output_tokens += spent.output_tokens;
        usage.cached_tokens += spent.cached_tokens;
        usage.finish_reason = spent.finish_reason;
        if reply_text.contains(PRIVACY_SENTINEL) {
            return Ok(TurnReply { text: String::new(), usage, agent_task: None, saved_rounds, privacy_blocked: true });
        }
        let tail = filter.flush();
        if !tail.is_empty() {
            on_delta(&tail);
        }

        let used_native = !native_calls.is_empty();
        let (prose, calls) = if used_native {
            (reply_text.trim().to_string(), native_chat_calls(&native_calls, &turn.connected))
        } else {
            chat_calls(&reply_text, &turn.connected)
        };
        if calls.is_empty() || !offer {
            return Ok(TurnReply { text: prose, usage, agent_task, saved_rounds, privacy_blocked: false });
        }
        // Store history cleanly so reloaded sessions preserve what tools ran.
        let stored_reply = if used_native {
            format!("{}{}", reply_text.trim(), native_calls_as_blocks_vec(&native_calls))
        } else {
            reply_text.trim().to_string()
        };
        append_message(&st.db.lock().unwrap(), turn.session_id, "assistant", stored_reply.trim())?;
        saved_rounds = true;
        if used_native {
            native_messages.push(NativeMessage::AssistantToolCalls {
                text: reply_text.trim().to_string(),
                calls: native_calls.clone(),
            });
        } else {
            native_messages.push(NativeMessage::plain("assistant", reply_text.trim()));
        }
        let (cards, task) = run_calls(&turn, calls).await?;
        if task.is_some() {
            agent_task = task;
        }
        if used_native {
            let mut results: Vec<NativeToolResult> = cards
                .iter()
                .enumerate()
                .map(|(i, card)| {
                    let call = native_calls.get(i);
                    NativeToolResult {
                        call_id: call.map(|c| c.id.clone()).unwrap_or_else(|| format!("call_{i}")),
                        name: call.map(|c| c.name.clone()).unwrap_or_else(|| card.tool.clone()),
                        content: tool_result_text(card),
                        is_error: card.status == "error" || card.status == "denied",
                    }
                })
                .collect();
            if round + 1 >= MAX_TOOL_ROUNDS {
                if let Some(last) = results.last_mut() {
                    last.content.push_str("\n\n");
                    last.content.push_str(ANSWER_NOW);
                }
            }
            native_messages.push(NativeMessage::ToolResults(results));
        } else {
            let mut results: Vec<String> = cards.iter().map(tool_result_text).collect();
            if round + 1 >= MAX_TOOL_ROUNDS {
                results.push(ANSWER_NOW.into());
            }
            native_messages.push(NativeMessage::plain("user", results.join("\n\n")));
        }
    }
    unreachable!("the chat loop only exits by returning")
}

/// Folds a long conversation into a summary before answering, as the agent does, so the
/// request stays within the model's context; the new message is kept as written.
async fn compact_if_long(turn: &Turn<'_>, mut messages: Vec<ChatMessageInput>) -> Result<Vec<ChatMessageInput>, String> {
    use crate::llm::provider::estimate_tokens;
    let size = estimate_tokens(turn.system) + messages.iter().map(|m| estimate_tokens(&m.content)).sum::<usize>();
    if size <= crate::engine::agent::COMPACT_AT_TOKENS || messages.len() < 3 {
        return Ok(messages);
    }
    let mut latest = messages.pop().expect("at least three messages");
    let summary =
        crate::engine::agent::compact(turn.app, turn.cfg, turn.model, turn.api_key, &messages, CHAT_COMPACT_PROMPT).await?;
    {
        let st = turn.app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        append_message(&conn, turn.session_id, "summary", &summary)?;
        for id in &turn.keep_last {
            move_message_to_end(&conn, id)?;
        }
    }
    let _ = turn.app.emit(
        "glimpse://chat-compacted",
        serde_json::json!({ "session_id": turn.session_id, "summary": summary }),
    );
    latest.content = format!("{}\n\n{}", crate::engine::agent::summary_turn(&summary), latest.content);
    Ok(vec![latest])
}

/// One call in a chat reply.
pub enum ChatCall {
    Assistant(Call),
    Connected(ConnectedCall),
}

impl ChatCall {
    /// Lookups that run without asking, side by side with the other lookups of the round.
    fn runs_alongside(&self) -> bool {
        match self {
            ChatCall::Assistant(call) => !matches!(call.tool, "Agent" | "Ask") && assistant::effect(call) == Effect::Read,
            ChatCall::Connected(call) => call.read_only && !call.asks,
        }
    }
}

/// Parses structured native tool calls for chat turns without markdown block round-tripping.
pub fn native_chat_calls(calls: &[NativeToolCall], connected: &Toolset) -> Vec<Result<ChatCall, String>> {
    let known: Vec<&str> = assistant::TOOL_NAMES.iter().copied().chain(connected.names()).collect();
    calls
        .iter()
        .map(|c| {
            crate::engine::agent_tools::native_call_to_value(c, &known).and_then(|v| {
                if let Some(call) = connected.parse(&v) {
                    return Ok(ChatCall::Connected(call));
                }
                let name = v["tool"].as_str().unwrap_or("?");
                match assistant::parse(&v) {
                    Some(call) => call.map(ChatCall::Assistant),
                    None if connectors::is_connected(name) => Err(format!(
                        "外部工具 {name} 现在用不了：它所在的服务没有接入或已停用，或者这个工具被关掉了。"
                    )),
                    None => Err(format!(
                        "这里没有 {name} 这个工具，可用：{}{}",
                        assistant::TOOL_NAMES.join(" / "),
                        if connected.is_empty() { "" } else { "，以及 <connected_tools> 里的外部工具" }
                    )),
                }
            })
        })
        .collect()
}

/// A reply's prose and the calls it makes.
pub fn chat_calls(reply: &str, connected: &Toolset) -> (String, Vec<Result<ChatCall, String>>) {
    let known: Vec<&str> = assistant::TOOL_NAMES.iter().copied().chain(connected.names()).collect();
    let (prose, objects) = crate::engine::agent_tools::split_tool_calls(reply, &known);
    let calls = objects
        .into_iter()
        .map(|o| {
            o.and_then(|v| {
                if let Some(call) = connected.parse(&v) {
                    return Ok(ChatCall::Connected(call));
                }
                let name = v["tool"].as_str().unwrap_or("?");
                match assistant::parse(&v) {
                    Some(call) => call.map(ChatCall::Assistant),
                    None if connectors::is_connected(name) => Err(format!(
                        "外部工具 {name} 现在用不了：它所在的服务没有接入或已停用，或者这个工具被关掉了。"
                    )),
                    None => Err(format!(
                        "这里没有 {name} 这个工具，可用：{}{}",
                        assistant::TOOL_NAMES.join(" / "),
                        if connected.is_empty() { "" } else { "，以及 <connected_tools> 里的外部工具" }
                    )),
                }
            })
        })
        .collect();
    (prose, calls)
}

/// Runs a round's calls: lookups together, then additions and changes in order. Returns the
/// cards in call order and the Agents-mode task if one was requested.
async fn run_calls(turn: &Turn<'_>, calls: Vec<Result<ChatCall, String>>) -> Result<(Vec<ToolCard>, Option<String>), String> {
    let (reads, others): (Vec<_>, Vec<_>) = calls
        .into_iter()
        .enumerate()
        .partition(|(_, c)| matches!(c, Ok(call) if call.runs_alongside()));
    let mut done: Vec<(usize, ToolCard)> = Vec::new();
    for (i, result) in futures_util::future::join_all(reads.into_iter().map(|(i, c)| async move { (i, run_call(turn, c).await) })).await {
        done.push((i, result?.0));
    }
    let mut task = None;
    for (i, c) in others {
        let (card, t) = run_call(turn, c).await?;
        task = t.or(task);
        done.push((i, card));
    }
    done.sort_by_key(|(i, _)| *i);
    Ok((done.into_iter().map(|(_, c)| c).collect(), task))
}

async fn run_call(turn: &Turn<'_>, call: Result<ChatCall, String>) -> Result<(ToolCard, Option<String>), String> {
    let mut card = ToolCard {
        id: Uuid::new_v4().to_string(),
        tool: "?".into(),
        summary: "无法解析的工具调用".into(),
        detail: None,
        status: "error".into(),
        output: None,
        note: None,
        undo: None,
        confirm: None,
    };
    let call = match call {
        Ok(ChatCall::Assistant(c)) => c,
        Ok(ChatCall::Connected(c)) => return Ok((run_connected(turn, card, c).await?, None)),
        Err(e) => {
            card.output = Some(e);
            return Ok((save(turn, card)?, None));
        }
    };
    card.tool = call.tool.to_string();
    card.summary = assistant::summary(&call);
    if !assistant::offers(turn.surface, call.tool) {
        card.output = Some(format!("{} 在这里用不了。", call.tool));
        return Ok((save(turn, card)?, None));
    }
    if !turn.web && matches!(call.tool, "WebSearch" | "WebFetch") {
        card.output = Some("这次对话没有开启联网，不能搜索或读取网页。".into());
        return Ok((save(turn, card)?, None));
    }
    if call.tool == "Ask" {
        (card.detail, card.note) = assistant::ask_card(&call);
        if !turn.announce {
            card.status = "denied".into();
            card.output = Some("这次回复没有界面可以提问：按最合理的理解继续，并在回答里说明你的假设。".into());
            return Ok((save(turn, card)?, None));
        }
        card.status = "pending".into();
        let mut kept = Kept::new(turn, &card)?;
        let mut unanswered = card.clone();
        crate::engine::agent::ask_outcome(&mut unanswered, None);
        kept.unanswered = Some(unanswered);
        let question = Question::ask_reply(turn.app, &card.id, turn.session_id);
        announce(turn, &card);
        let answer = question.answer().await;
        crate::engine::agent::ask_outcome(&mut card, answer);
        return Ok((kept.finish(card)?, None));
    }
    if call.tool == "Agent" {
        card.status = "done".into();
        card.output = Some("已向用户申请进入 Agents 模式，他点同意后 Agent 才会开始。".into());
        let task = call.args["task"].as_str().map(|_| assistant::agent_handoff(&call.args));
        return Ok((save(turn, card)?, task));
    }
    if let Some(dc) = crate::engine::approval::check_domain_permission(turn.app, Some(turn.session_id), &call) {
        use crate::storage::config::PermDecision;
        match dc.decision {
            PermDecision::Deny => {
                card.status = "denied".into();
                card.note = Some("权限设置已禁止".into());
                card.output = Some(crate::engine::approval::domain_deny_message(dc.domain, dc.action));
                return Ok((save(turn, card)?, None));
            }
            PermDecision::Allow => {
                card.status = "running".into();
                announce(turn, &card);
                match assistant::run(turn.app, Some(turn.session_id), &call).await {
                    Ok(out) => {
                        card.status = "done".into();
                        card.output = Some(out.output);
                        card.undo = out.undo;
                    }
                    Err(e) => {
                        card.status = "error".into();
                        card.output = Some(e);
                    }
                }
                return Ok((save(turn, card)?, None));
            }
            PermDecision::Ask => {
                let prepared = if assistant::effect(&call) == Effect::Change {
                    assistant::prepare(turn.app, &call)
                } else {
                    Ok((assistant::summary(&call), call.clone()))
                };
                let (what, pinned) = match prepared {
                    Ok(pair) => pair,
                    Err(e) => {
                        card.output = Some(e);
                        return Ok((save(turn, card)?, None));
                    }
                };
                card.summary = what;
                card.status = "pending".into();
                card.confirm = Some(pinned.to_json());
                if !turn.announce {
                    return Ok((save(turn, card)?, None));
                }
                let mut kept = Kept::new(turn, &card)?;
                let question = Question::ask(turn.app, &card.id, turn.session_id);
                announce(turn, &ToolCard { confirm: None, ..card.clone() });
                let answer = question.answer().await;
                card.confirm = None;
                if answer == Some(true) {
                    card.status = "running".into();
                    card.note = Some("你批准了".into());
                } else {
                    card.status = "denied".into();
                    card.note = Some(if answer.is_some() { "你拒绝了" } else { "没有等到你的答复" }.into());
                }
                if !kept.claim(&card)? {
                    card.status = "done".into();
                    card.output = Some("用户在卡片上确认后，这个操作已经单独执行，结果显示在卡片上。".into());
                    return Ok((card, None));
                }
                if card.status == "denied" {
                    return Ok((kept.finish(card)?, None));
                }
                announce(turn, &card);
                match assistant::run(turn.app, Some(turn.session_id), &pinned).await {
                    Ok(out) => {
                        card.status = "done".into();
                        card.output = Some(out.output);
                        card.undo = out.undo;
                    }
                    Err(e) => {
                        card.status = "error".into();
                        card.output = Some(e);
                    }
                }
                return Ok((kept.finish(card)?, None));
            }
        }
    }
    match assistant::effect(&call) {
        // Pinned to its target now, so the card says exactly what will change.
        Effect::Change => match assistant::prepare(turn.app, &call) {
            Ok((what, pinned)) => {
                card.status = "pending".into();
                card.summary = what;
                card.confirm = Some(pinned.to_json());
            }
            Err(e) => card.output = Some(e),
        },
        Effect::Read | Effect::Create => {
            card.status = "running".into();
            announce(turn, &card);
            match assistant::run(turn.app, Some(turn.session_id), &call).await {
                Ok(out) => {
                    card.status = "done".into();
                    card.output = Some(match call.tool {
                        "WebFetch" => out.output.chars().take(CHAT_PAGE_CHARS).collect(),
                        _ => out.output,
                    });
                    card.undo = out.undo;
                }
                Err(e) => {
                    card.status = "error".into();
                    card.output = Some(e);
                }
            }
        }
    }
    Ok((save(turn, card)?, None))
}

/// Runs a connected tool under the user's rules as they are now. One that asks first waits here
/// for the user, so its result still reaches this reply; with no panel to ask in, the card is
/// left for the user to confirm there. The card is stored before anything happens, so the
/// conversation keeps it when the user looks elsewhere meanwhile or the reply is stopped.
async fn run_connected(turn: &Turn<'_>, mut card: ToolCard, call: ConnectedCall) -> Result<ToolCard, String> {
    card.tool = call.exposed.clone();
    card.summary = call.summary();
    card.detail = call.detail();
    let call = match connectors::current(turn.app, &call) {
        Ok(call) => call,
        Err(e) => {
            card.output = Some(e);
            return save(turn, card);
        }
    };
    card.status = if call.asks { "pending" } else { "running" }.into();
    card.confirm = call.asks.then(|| call.to_json());
    if call.asks && !turn.announce {
        return save(turn, card);
    }
    let mut kept = Kept::new(turn, &card)?;
    if call.asks {
        let question = Question::ask(turn.app, &card.id, turn.session_id);
        // The panel answers the question. Confirmed on the stored card instead, after switching
        // conversations, the answer reaches it through `resolve_tool_card`.
        announce(turn, &ToolCard { confirm: None, ..card.clone() });
        let answer = question.answer().await;
        card.confirm = None;
        if answer == Some(true) {
            card.status = "running".into();
            card.note = Some("你批准了".into());
        } else {
            card.status = "denied".into();
            card.note = Some(if answer.is_some() { "你拒绝了" } else { "没有等到你的答复" }.into());
        }
        if !kept.claim(&card)? {
            card.status = "done".into();
            card.output = Some("用户在卡片上确认后，这个操作已经单独执行，结果显示在卡片上。".into());
            return Ok(card);
        }
        if card.status == "denied" {
            return kept.finish(card);
        }
    }
    announce(turn, &card);
    let (status, output) = match connectors::run(turn.app, &call).await {
        Ok(out) => ("done", out),
        Err(e) => ("error", e),
    };
    card.status = status.into();
    card.output = Some(clip_result(&output));
    kept.finish(card)
}

/// A connected tool's card, stored when it is first shown and updated as the call goes on.
/// Dropped while the call runs, as when the reply is stopped, it notes that the call may have
/// gone through, so neither the user nor the next reply takes it for one that never ran.
struct Kept<'t, 'a> {
    turn: &'t Turn<'a>,
    msg_id: String,
    running: Option<ToolCard>,
    /// How an `Ask` is stored when the reply stops before the user answers.
    unanswered: Option<ToolCard>,
}

impl<'t, 'a> Kept<'t, 'a> {
    fn new(turn: &'t Turn<'a>, card: &ToolCard) -> Result<Self, String> {
        let json = serde_json::to_string(card).map_err(|e| e.to_string())?;
        let stored = append_message(&turn.app.state::<AppState>().db.lock().unwrap(), turn.session_id, "tool", &json)?;
        Ok(Self { turn, msg_id: stored.id, running: (card.status == "running").then(|| card.clone()), unanswered: None })
    }

    /// Stores the answer to a card that waited for the user. `false` when the card was confirmed
    /// in the conversation at the same moment and runs from there.
    fn claim(&mut self, card: &ToolCard) -> Result<bool, String> {
        let st = self.turn.app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        let stored: Option<String> = conn
            .query_row("SELECT content FROM messages WHERE id = ?1", [&self.msg_id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        let waiting = stored.and_then(|s| serde_json::from_str::<ToolCard>(&s).ok()).is_some_and(|c| c.status == "pending");
        if waiting {
            let json = serde_json::to_string(card).map_err(|e| e.to_string())?;
            update_message_content(&conn, &self.msg_id, self.turn.session_id, &json)?;
            self.running = (card.status == "running").then(|| card.clone());
        }
        Ok(waiting)
    }

    fn store(&self, card: &ToolCard) -> Result<(), String> {
        let json = serde_json::to_string(card).map_err(|e| e.to_string())?;
        update_message_content(&self.turn.app.state::<AppState>().db.lock().unwrap(), &self.msg_id, self.turn.session_id, &json)
    }

    fn finish(mut self, card: ToolCard) -> Result<ToolCard, String> {
        self.running = None;
        self.unanswered = None;
        self.store(&card)?;
        announce(self.turn, &card);
        Ok(card)
    }
}

impl Drop for Kept<'_, '_> {
    fn drop(&mut self) {
        if let Some(card) = self.unanswered.take() {
            let _ = self.store(&card);
        }
        if let Some(mut card) = self.running.take() {
            card.status = "error".into();
            card.output = Some("回复在这一步停下了：这个操作可能已经执行，结果没有拿到。".into());
            let _ = self.store(&card);
        }
    }
}

fn clip_result(text: &str) -> String {
    let total = text.chars().count();
    if total <= CHAT_RESULT_CHARS {
        return text.to_string();
    }
    let head: String = text.chars().take(CHAT_RESULT_CHARS).collect();
    format!("{head}\n…（结果太长，只保留前 {CHAT_RESULT_CHARS} 字，共 {total} 字）")
}

fn save(turn: &Turn<'_>, card: ToolCard) -> Result<ToolCard, String> {
    let json = serde_json::to_string(&card).map_err(|e| e.to_string())?;
    append_message(&turn.app.state::<AppState>().db.lock().unwrap(), turn.session_id, "tool", &json)?;
    announce(turn, &card);
    Ok(card)
}

fn announce(turn: &Turn<'_>, card: &ToolCard) {
    if turn.announce {
        let _ = turn.app.emit(
            "glimpse://chat-tool",
            serde_json::json!({ "request_id": turn.request_id, "session_id": turn.session_id, "card": card }),
        );
    }
}

/// Holds back ```tool blocks from the streamed text: the panel shows calls as cards.
#[derive(Default)]
struct FenceFilter {
    held: String,
    in_block: bool,
}

impl FenceFilter {
    const OPEN: &'static str = "```tool";

    /// The part of `delta` that can be shown now.
    fn feed(&mut self, delta: &str) -> String {
        self.held.push_str(delta);
        let mut shown = String::new();
        loop {
            if self.in_block {
                match self.held.find("```") {
                    Some(i) => {
                        self.held.drain(..i + 3);
                        self.in_block = false;
                    }
                    None => {
                        // Keep only what could be the start of the closing fence.
                        let keep = self.held.len() - self.held.trim_end_matches('`').len();
                        let cut = self.held.len() - keep.min(2);
                        self.held.drain(..cut);
                        return shown;
                    }
                }
            } else {
                match self.held.find(Self::OPEN) {
                    Some(i) => {
                        shown.push_str(&self.held[..i]);
                        self.held.drain(..i + Self::OPEN.len());
                        self.in_block = true;
                    }
                    None => {
                        // Hold back a tail that could still grow into the opening fence.
                        let keep = (1..Self::OPEN.len()).rev().find(|&k| self.held.ends_with(&Self::OPEN[..k])).unwrap_or(0);
                        let cut = self.held.len() - keep;
                        shown.push_str(&self.held[..cut]);
                        self.held.drain(..cut);
                        return shown;
                    }
                }
            }
        }
    }

    /// What is still held when the reply ends (nothing from inside an unclosed block).
    fn flush(&mut self) -> String {
        let rest = if self.in_block { String::new() } else { std::mem::take(&mut self.held) };
        self.held.clear();
        self.in_block = false;
        rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(chunks: &[&str]) -> String {
        let mut f = FenceFilter::default();
        let mut out: String = chunks.iter().map(|c| f.feed(c)).collect();
        out.push_str(&f.flush());
        out
    }

    #[test]
    fn fence_filter_hides_tool_blocks_across_chunks() {
        let text = "我查一下。\n```tool\n{\"tool\":\"Agenda\"}\n```\n好的。";
        assert_eq!(stream(&[text]), "我查一下。\n\n好的。");
        let chunks: Vec<String> = text.chars().map(|c| c.to_string()).collect();
        let refs: Vec<&str> = chunks.iter().map(String::as_str).collect();
        assert_eq!(stream(&refs), "我查一下。\n\n好的。");
        assert_eq!(stream(&["代码 `x` 和 ``y`` 照常显示"]), "代码 `x` 和 ``y`` 照常显示");
        assert_eq!(stream(&["```rust\nfn a() {}\n```"]), "```rust\nfn a() {}\n```");
        assert_eq!(stream(&["没写完 ```tool\n{\"tool\""]), "没写完 ");
    }

    fn assistant_call(call: &Result<ChatCall, String>) -> &Call {
        match call {
            Ok(ChatCall::Assistant(call)) => call,
            _ => panic!("not an assistant call"),
        }
    }

    #[test]
    fn reads_assistant_calls_from_blocks_and_native_shapes() {
        let none = Toolset::default();
        let (prose, calls) = chat_calls("我记一下。\n```tool\n{\"tool\":\"Todo\",\"content\":\"买牛奶\"}\n```", &none);
        assert_eq!(prose, "我记一下。");
        let call = assistant_call(&calls[0]);
        assert_eq!((call.tool, call.args["action"].as_str()), ("Todo", Some("add")));
        let (_, calls) = chat_calls("{\"name\":\"Info\",\"arguments\":\"{\\\"kind\\\":\\\"weather\\\"}\"}", &none);
        assert_eq!(assistant_call(&calls[0]).tool, "Info");
        // The arguments wrapped the way connected tools write them.
        let (_, calls) = chat_calls("```tool\n{\"tool\":\"Todo\",\"arguments\":{\"content\":\"交房租\"}}\n```", &none);
        assert_eq!(assistant_call(&calls[0]).args["content"], "交房租");
        let (_, calls) = chat_calls("```tool\n{\"tool\":\"Read\",\"path\":\"a\"}\n```", &none);
        assert!(calls[0].as_ref().err().unwrap().contains("没有 Read"));
        let (_, calls) = chat_calls("```tool\n{\"tool\":\"mcp__github__create_issue\"}\n```", &none);
        assert!(calls[0].as_ref().err().unwrap().contains("现在用不了"));
        assert!(chat_calls("普通回答，{\"a\":1}", &none).1.is_empty());
    }

    #[test]
    fn connected_tools_are_called_like_the_others() {
        use crate::engine::mcp::McpTool;
        let mut connected = Toolset::default();
        let tool = |name: &str, read_only: bool| McpTool {
            name: name.into(),
            description: String::new(),
            input_schema: serde_json::json!({"type": "object", "properties": {"tool": {"type": "string"}}}),
            read_only,
        };
        connected.add("shop", &[tool("order", false), tool("stock", true)], &Default::default());
        let order = "```tool\n{\"tool\":\"mcp__shop__order\",\"arguments\":{\"tool\":\"drill\"}}\n```";
        let (_, calls) = chat_calls(order, &connected);
        match &calls[0] {
            Ok(call @ ChatCall::Connected(order)) => {
                assert!(order.asks && !call.runs_alongside());
                assert_eq!(order.summary(), "shop · order · tool: drill");
            }
            _ => panic!("{:?}", calls[0].as_ref().err()),
        }
        // A native call some gateways write as plain JSON.
        let (_, calls) = chat_calls("{\"name\":\"mcp__shop__stock\",\"arguments\":{}}", &connected);
        assert!(matches!(&calls[0], Ok(call @ ChatCall::Connected(_)) if call.runs_alongside()));
    }
}
