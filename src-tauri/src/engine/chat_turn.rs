//! One chat reply with tools. The model answers; the calls it makes run (lookups and additions
//! at once, changes as confirmation cards) and their results go back to it, until it answers
//! without calling one. Each round and its cards are saved to the session as they happen, so the
//! history the next message reloads is the conversation the model actually had.

use crate::engine::agent::{tool_result_text, ToolCard};
use crate::engine::assistant::{self, Call, Effect, Surface};
use crate::llm::prompts::{CHAT_COMPACT_PROMPT, PRIVACY_SENTINEL};
use crate::llm::provider::{stream_completion_tools, ChatMessageInput, StreamUsage};
use crate::llm::vision_fallback::screen_completion;
use crate::state::AppState;
use crate::storage::config::AppConfig;
use crate::storage::history::{append_message, move_message_to_end};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

/// Rounds of tool calls before the model has to answer with what it has.
const MAX_TOOL_ROUNDS: usize = 5;
/// Page text a chat round gets from WebFetch; chat has no Read to page through the rest.
const CHAT_PAGE_CHARS: usize = 6000;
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
    /// Offer the assistant tools; an entry request answers in one plain round.
    pub tools: bool,
    /// WebSearch / WebFetch may go out to the web.
    pub web: bool,
    /// Show the cards in the panel as they run; a reply spoken in the background has no panel.
    pub announce: bool,
    /// Stored rows that stay after a summary when a long conversation is folded: the new user
    /// message, and the spoken brief of a voice turn.
    pub keep_last: Vec<String>,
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
    let mut messages = compact_if_long(&turn, messages).await?;
    let schema = Value::Array(
        assistant::schema(Surface::Chat)
            .into_iter()
            .filter(|t| turn.web || !matches!(t["function"]["name"].as_str(), Some("WebSearch" | "WebFetch")))
            .collect(),
    );
    let mut usage = StreamUsage::default();
    let mut agent_task = None;
    let mut saved_rounds = false;
    for round in 0.. {
        let offer = turn.tools && round < MAX_TOOL_ROUNDS;
        let tools = offer.then_some(&schema);
        let mut filter = FenceFilter::default();
        let mut emit = |d: &str| {
            let shown = filter.feed(d);
            if !shown.is_empty() {
                on_delta(&shown);
            }
        };
        let has_screen = messages.iter().any(|m| m.image.is_some());
        let (reply, spent) = match turn.screen_hwnd {
            Some(hwnd) if has_screen => {
                screen_completion(&st, turn.cfg, turn.api_key, turn.model, turn.system, messages.clone(), hwnd, round == 0, tools, &mut emit)
                    .await?
            }
            _ => {
                stream_completion_tools(
                    &st.http_client,
                    turn.cfg.provider,
                    &turn.cfg.base_url,
                    turn.api_key,
                    turn.model,
                    turn.system,
                    &messages,
                    turn.cfg.thinking_level,
                    tools,
                    &mut emit,
                )
                .await?
            }
        };
        usage.input_tokens += spent.input_tokens;
        usage.output_tokens += spent.output_tokens;
        usage.cached_tokens += spent.cached_tokens;
        usage.finish_reason = spent.finish_reason;
        if reply.contains(PRIVACY_SENTINEL) {
            return Ok(TurnReply { text: String::new(), usage, agent_task: None, saved_rounds, privacy_blocked: true });
        }
        let tail = filter.flush();
        if !tail.is_empty() {
            on_delta(&tail);
        }

        let (prose, calls) = assistant_calls(&reply);
        if calls.is_empty() || !offer {
            return Ok(TurnReply { text: prose, usage, agent_task, saved_rounds, privacy_blocked: false });
        }
        // The reply is kept as written, tool blocks included (the panel hides them), so a reload
        // shows the model its own calls next to their results.
        append_message(&st.db.lock().unwrap(), turn.session_id, "assistant", reply.trim())?;
        saved_rounds = true;
        messages.push(ChatMessageInput { role: "assistant".into(), content: reply.trim().to_string(), image: None });
        let (cards, task) = run_calls(&turn, calls).await?;
        if task.is_some() {
            agent_task = task;
        }
        let mut results: Vec<String> = cards.iter().map(tool_result_text).collect();
        if round + 1 >= MAX_TOOL_ROUNDS {
            results.push(ANSWER_NOW.into());
        }
        messages.push(ChatMessageInput { role: "user".into(), content: results.join("\n\n"), image: None });
    }
    unreachable!("the chat loop only exits by returning")
}

/// Folds a long conversation into a summary before answering, as the agent does, so the
/// request stays within the model's context; the new message is kept as written.
async fn compact_if_long(turn: &Turn<'_>, mut messages: Vec<ChatMessageInput>) -> Result<Vec<ChatMessageInput>, String> {
    let size = turn.system.len() + messages.iter().map(|m| m.content.len()).sum::<usize>();
    if size <= crate::engine::agent::COMPACT_AT_CHARS || messages.len() < 3 {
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

/// A reply's prose and the assistant-tool calls it makes.
pub fn assistant_calls(reply: &str) -> (String, Vec<Result<Call, String>>) {
    let (prose, objects) = crate::engine::agent_tools::split_tool_calls(reply, &assistant::TOOL_NAMES);
    let calls = objects
        .into_iter()
        .map(|o| {
            o.and_then(|v| {
                assistant::parse(&v).unwrap_or_else(|| {
                    Err(format!(
                        "这里没有 {} 这个工具，可用：{}",
                        v["tool"].as_str().unwrap_or("?"),
                        assistant::TOOL_NAMES.join(" / ")
                    ))
                })
            })
        })
        .collect();
    (prose, calls)
}

/// Runs a round's calls: lookups together, then additions and changes in order. Returns the
/// cards in call order and the Agents-mode task if one was requested.
async fn run_calls(turn: &Turn<'_>, calls: Vec<Result<Call, String>>) -> Result<(Vec<ToolCard>, Option<String>), String> {
    let (reads, others): (Vec<_>, Vec<_>) = calls
        .into_iter()
        .enumerate()
        .partition(|(_, c)| matches!(c, Ok(call) if call.tool != "Agent" && assistant::effect(call) == Effect::Read));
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

async fn run_call(turn: &Turn<'_>, call: Result<Call, String>) -> Result<(ToolCard, Option<String>), String> {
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
        Ok(c) => c,
        Err(e) => {
            card.output = Some(e);
            return Ok((save(turn, card)?, None));
        }
    };
    card.tool = call.tool.to_string();
    card.summary = assistant::summary(&call);
    if !turn.web && matches!(call.tool, "WebSearch" | "WebFetch") {
        card.output = Some("这次对话没有开启联网，不能搜索或读取网页。".into());
        return Ok((save(turn, card)?, None));
    }
    if call.tool == "Agent" {
        card.status = "done".into();
        card.output = Some("已向用户申请进入 Agents 模式，他点同意后 Agent 才会开始。".into());
        let task = call.args["task"].as_str().map(str::to_string);
        return Ok((save(turn, card)?, task));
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

    #[test]
    fn reads_assistant_calls_from_blocks_and_native_shapes() {
        let (prose, calls) = assistant_calls("我记一下。\n```tool\n{\"tool\":\"Todo\",\"content\":\"买牛奶\"}\n```");
        assert_eq!(prose, "我记一下。");
        let call = calls[0].as_ref().unwrap();
        assert_eq!((call.tool, call.args["action"].as_str()), ("Todo", Some("add")));
        let (_, calls) = assistant_calls("{\"name\":\"Info\",\"arguments\":\"{\\\"kind\\\":\\\"weather\\\"}\"}");
        assert_eq!(calls[0].as_ref().unwrap().tool, "Info");
        let (_, calls) = assistant_calls("```tool\n{\"tool\":\"Read\",\"path\":\"a\"}\n```");
        assert!(calls[0].as_ref().unwrap_err().contains("没有 Read"));
        assert!(assistant_calls("普通回答，{\"a\":1}").1.is_empty());
    }
}
