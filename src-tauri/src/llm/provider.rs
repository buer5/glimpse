use crate::storage::config::ProviderKind;
use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct ImageInput {
    pub mime_type: String,
    pub base64_data: String,
}

#[derive(Debug, Clone)]
pub struct ChatMessageInput {
    pub role: String,
    pub content: String,
    pub image: Option<ImageInput>,
}

/// One structured tool call returned directly by a provider's native function-calling API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeToolCall {
    pub id: String,
    pub name: String,
    /// Raw JSON object string of arguments.
    pub arguments: String,
}

/// Result of one native tool call, fed back directly in the provider's native tool-result shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeToolResult {
    pub call_id: String,
    pub name: String,
    pub content: String,
    pub is_error: bool,
}

/// Conversation turn for native-tool-aware loops (`agent`, `chat_turn`).
#[derive(Debug, Clone)]
pub enum NativeMessage {
    Plain(ChatMessageInput),
    AssistantToolCalls {
        text: String,
        calls: Vec<NativeToolCall>,
    },
    ToolResults(Vec<NativeToolResult>),
}

impl NativeMessage {
    pub fn plain(role: impl Into<String>, content: impl Into<String>) -> Self {
        Self::Plain(ChatMessageInput { role: role.into(), content: content.into(), image: None })
    }

    pub fn estimated_chars(&self) -> usize {
        match self {
            Self::Plain(m) => m.content.chars().count(),
            Self::AssistantToolCalls { text, calls } => {
                text.chars().count() + calls.iter().map(|c| c.name.len() + c.arguments.chars().count()).sum::<usize>()
            }
            Self::ToolResults(results) => results.iter().map(|r| r.content.chars().count() + r.name.len()).sum(),
        }
    }

    pub fn estimated_tokens(&self) -> usize {
        match self {
            Self::Plain(m) => estimate_tokens(&m.content),
            Self::AssistantToolCalls { text, calls } => {
                estimate_tokens(text) + calls.iter().map(|c| estimate_tokens(&c.name) + estimate_tokens(&c.arguments)).sum::<usize>()
            }
            Self::ToolResults(results) => results.iter().map(|r| estimate_tokens(&r.content)).sum(),
        }
    }
}

/// Output of `stream_completion_native`: streamed answer text plus any structured native tool calls.
#[derive(Debug, Clone)]
pub struct StreamResponse {
    pub text: String,
    pub tool_calls: Vec<NativeToolCall>,
    pub usage: StreamUsage,
    /// True when the provider accepted the native `tools` declaration without 400/422 fallback.
    pub native_tools_used: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Prompt tokens served from the provider's prompt cache (part of `input_tokens`).
    #[serde(default)]
    pub cached_tokens: u64,
    /// Prompt tokens written to the provider's cache (part of `input_tokens`; Claude reports them).
    #[serde(default)]
    pub cache_write_tokens: u64,
    /// Thinking tokens (part of `output_tokens`), when the provider reports them.
    #[serde(default)]
    pub reasoning_tokens: u64,
    /// The model and provider that answered, for the ledger.
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub provider: String,
    /// Why the reply ended (`stop`, `length`, `tool_calls` …), when the provider says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
}

impl StreamUsage {
    /// Adds a further call of the same turn.
    pub fn add(&mut self, call: StreamUsage) {
        self.input_tokens += call.input_tokens;
        self.output_tokens += call.output_tokens;
        self.cached_tokens += call.cached_tokens;
        self.cache_write_tokens += call.cache_write_tokens;
        self.reasoning_tokens += call.reasoning_tokens;
        self.model = call.model;
        self.provider = call.provider;
        self.finish_reason = call.finish_reason;
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StreamEventPayload {
    pub request_id: String,
    pub session_id: String,
    pub delta: String,
    pub done: bool,
    pub error: Option<String>,
    pub privacy_blocked: bool,
    pub hook_phrase: Option<String>,
    pub usage: Option<StreamUsage>,
    #[serde(default)]
    pub reset: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_notice: Option<String>,
    /// The window that asked, when not the small one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
}

/// The message of an error event sent inside the stream (`{"error": …}` or Claude's
/// `{"type": "error", …}`), which would otherwise end the reply silently.
fn sse_error(line: &str) -> Option<String> {
    let data = line.trim().strip_prefix("data:")?.trim();
    let val: Value = serde_json::from_str(data).ok()?;
    let err = val.get("error").filter(|e| !e.is_null())?;
    let msg = err.get("message").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| err.to_string());
    Some(msg.chars().take(240).collect())
}

/// Native tool calls (`delta.tool_calls`) and the finish reason of one OpenAI-style chunk.
/// Returns `(index, optional_id, optional_name, optional_args_delta)` plus optional `finish_reason`.
fn openai_extras(line: &str) -> Option<(Vec<(u64, Option<String>, Option<String>, Option<String>)>, Option<String>)> {
    let data = line.trim().strip_prefix("data:")?.trim();
    let val: Value = serde_json::from_str(data).ok()?;
    let choice = &val["choices"][0];
    let calls = choice["delta"]["tool_calls"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|c| {
                    (
                        c["index"].as_u64().unwrap_or(0),
                        c["id"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
                        c["function"]["name"].as_str().map(str::to_string),
                        c["function"]["arguments"].as_str().map(str::to_string),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Some((calls, choice["finish_reason"].as_str().map(str::to_string)))
}

/// One Claude stream event that concerns native tool use or the stop reason.
#[derive(Debug, PartialEq)]
enum ClaudeExtra {
    ToolStart { index: u64, id: String, name: String },
    ToolArgs { index: u64, partial_json: String },
    Stop(String),
}

fn claude_extras(line: &str) -> Option<ClaudeExtra> {
    let data = line.trim().strip_prefix("data:")?.trim();
    let val: Value = serde_json::from_str(data).ok()?;
    let index = val["index"].as_u64().unwrap_or(0);
    match val["type"].as_str()? {
        "content_block_start" if val["content_block"]["type"] == "tool_use" => Some(ClaudeExtra::ToolStart {
            index,
            id: val["content_block"]["id"].as_str().unwrap_or("").to_string(),
            name: val["content_block"]["name"].as_str()?.to_string(),
        }),
        "content_block_delta" if val["delta"]["type"] == "input_json_delta" => {
            Some(ClaudeExtra::ToolArgs { index, partial_json: val["delta"]["partial_json"].as_str()?.to_string() })
        }
        "message_delta" => val["delta"]["stop_reason"].as_str().map(|r| ClaudeExtra::Stop(r.to_string())),
        _ => None,
    }
}

/// Gemini's answer text (thought parts skipped), its function calls as `(name, args JSON)` and
/// its finish reason, from one stream chunk.
fn gemini_chunk(line: &str) -> Option<(String, Vec<(String, String)>, Option<String>)> {
    let data = line.trim().strip_prefix("data:")?.trim();
    let val: Value = serde_json::from_str(data).ok()?;
    let candidate = &val["candidates"][0];
    let mut text = String::new();
    let mut calls = Vec::new();
    for part in candidate["content"]["parts"].as_array().into_iter().flatten() {
        if part["thought"].as_bool() == Some(true) {
            continue;
        }
        if let Some(t) = part["text"].as_str() {
            text.push_str(t);
        }
        if let Some(name) = part["functionCall"]["name"].as_str() {
            calls.push((name.to_string(), part["functionCall"]["args"].to_string()));
        }
    }
    Some((text, calls, candidate["finishReason"].as_str().map(str::to_string)))
}

/// The OpenAI function list in Claude's `tools` shape.
fn claude_tools(tools: &Value) -> Value {
    let list = tools.as_array().into_iter().flatten().filter_map(|t| {
        let f = &t["function"];
        Some(json!({ "name": f["name"].as_str()?, "description": f["description"], "input_schema": f["parameters"] }))
    });
    Value::Array(list.collect())
}

/// The OpenAI function list as Gemini `functionDeclarations`; Gemini wants no empty
/// `required` list and no `parameters` for a function without any.
fn gemini_tools(tools: &Value) -> Value {
    let decls = tools.as_array().into_iter().flatten().filter_map(|t| {
        let f = &t["function"];
        let mut decl = json!({ "name": f["name"].as_str()?, "description": f["description"] });
        let mut params = f["parameters"].clone();
        if params["required"].as_array().is_some_and(Vec::is_empty) {
            params.as_object_mut().map(|p| p.remove("required"));
        }
        if params["properties"].as_object().is_some_and(|p| !p.is_empty()) {
            decl["parameters"] = params;
        }
        Some(decl)
    });
    json!([{ "functionDeclarations": decls.collect::<Vec<_>>() }])
}

/// Roughly how many tokens `text` takes: a CJK character is about one, while English and
/// code run three to four characters a token.
pub fn estimate_tokens(text: &str) -> usize {
    let (ascii, other) = text.chars().fold((0usize, 0usize), |(a, o), c| if c.is_ascii() { (a + 1, o) } else { (a, o + 1) });
    other + (ascii * 3).div_ceil(10)
}

/// Whether a request failed because the conversation is longer than the model takes, as the
/// providers word it.
pub fn context_overflow(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    [
        "context_length_exceeded",
        "maximum context length",
        "context window",
        "prompt is too long",
        "input is too long",
        "too many tokens",
        "exceeds the maximum number of tokens",
        "上下文长度",
        "上下文过长",
    ]
    .iter()
    .any(|k| e.contains(k))
}

/// Native calls rewritten as ```tool blocks for legacy text-only callers or 400/422 fallback.
pub(crate) fn native_calls_as_blocks_vec(calls: &[NativeToolCall]) -> String {
    calls
        .iter()
        .filter(|c| !c.name.is_empty())
        .map(|c| {
            let args = c.arguments.as_str();
            let body = match serde_json::from_str::<Value>(if args.trim().is_empty() { "{}" } else { args }) {
                Ok(Value::Object(map)) => crate::engine::agent_tools::call_object(&c.name, map).to_string(),
                _ => format!("{{\"tool\": {}, \"arguments\": {args}", Value::String(c.name.clone())),
            };
            format!("\n```tool\n{body}\n```")
        })
        .collect()
}

#[cfg(test)]
fn native_calls_as_blocks(calls: &std::collections::BTreeMap<u64, (String, String)>) -> String {
    let vec: Vec<NativeToolCall> = calls
        .iter()
        .map(|(idx, (name, arguments))| NativeToolCall {
            id: format!("call_{idx}"),
            name: name.clone(),
            arguments: arguments.clone(),
        })
        .collect();
    native_calls_as_blocks_vec(&vec)
}

/// Serializes layered system prompt blocks for Anthropic Claude, attaching explicit ephemeral cache
/// breakpoints to the static `system` layer and the last `cacheable` layer (`skills`/`project`).
fn claude_system_blocks(layers: &[crate::llm::prompts::PromptLayer]) -> Value {
    let non_empty: Vec<&crate::llm::prompts::PromptLayer> = layers.iter().filter(|l| !l.content.trim().is_empty()).collect();
    let last_cacheable = non_empty.iter().rposition(|l| l.cacheable);
    let blocks: Vec<Value> = non_empty
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let mut block = json!({ "type": "text", "text": l.content });
            if (l.kind == "system" && l.cacheable) || last_cacheable == Some(i) {
                block["cache_control"] = json!({ "type": "ephemeral" });
            }
            block
        })
        .collect();
    Value::Array(blocks)
}

fn serialize_openai_messages(system_prompt: &str, messages: &[NativeMessage], native_tools: bool) -> Vec<Value> {
    let mut msg_list = vec![json!({ "role": "system", "content": system_prompt })];
    for m in messages {
        match m {
            NativeMessage::Plain(p) => {
                if let Some(img) = &p.image {
                    msg_list.push(json!({
                        "role": p.role,
                        "content": [
                            { "type": "text", "text": p.content },
                            {
                                "type": "image_url",
                                "image_url": {
                                    "url": format!("data:{};base64,{}", img.mime_type, img.base64_data),
                                    "detail": "auto"
                                }
                            }
                        ]
                    }));
                } else {
                    msg_list.push(json!({ "role": p.role, "content": p.content }));
                }
            }
            NativeMessage::AssistantToolCalls { text, calls } if native_tools && !calls.is_empty() => {
                let tc: Vec<Value> = calls
                    .iter()
                    .map(|c| {
                        json!({
                            "id": c.id,
                            "type": "function",
                            "function": {
                                "name": c.name,
                                "arguments": if c.arguments.trim().is_empty() { "{}" } else { c.arguments.as_str() }
                            }
                        })
                    })
                    .collect();
                let content = if text.trim().is_empty() { Value::Null } else { Value::String(text.clone()) };
                msg_list.push(json!({ "role": "assistant", "content": content, "tool_calls": tc }));
            }
            NativeMessage::AssistantToolCalls { text, calls } => {
                let combined = format!("{}{}", text.trim(), native_calls_as_blocks_vec(calls));
                msg_list.push(json!({ "role": "assistant", "content": combined.trim() }));
            }
            NativeMessage::ToolResults(results) if native_tools => {
                for r in results {
                    msg_list.push(json!({
                        "role": "tool",
                        "tool_call_id": r.call_id,
                        "content": r.content
                    }));
                }
            }
            NativeMessage::ToolResults(results) => {
                let joined = results.iter().map(|r| r.content.as_str()).collect::<Vec<_>>().join("\n\n");
                msg_list.push(json!({ "role": "user", "content": joined }));
            }
        }
    }
    msg_list
}

fn serialize_claude_messages(messages: &[NativeMessage], native_tools: bool) -> Vec<Value> {
    let mut out = Vec::new();
    for m in messages {
        match m {
            NativeMessage::Plain(p) => {
                if let Some(img) = &p.image {
                    out.push(json!({
                        "role": p.role,
                        "content": [
                            {
                                "type": "image",
                                "source": {
                                    "type": "base64",
                                    "media_type": img.mime_type,
                                    "data": img.base64_data
                                }
                            },
                            { "type": "text", "text": p.content }
                        ]
                    }));
                } else {
                    out.push(json!({ "role": p.role, "content": p.content }));
                }
            }
            NativeMessage::AssistantToolCalls { text, calls } if native_tools && !calls.is_empty() => {
                let mut blocks = Vec::new();
                if !text.trim().is_empty() {
                    blocks.push(json!({ "type": "text", "text": text }));
                }
                for c in calls {
                    let input = serde_json::from_str::<Value>(if c.arguments.trim().is_empty() { "{}" } else { &c.arguments })
                        .ok()
                        .filter(|v| v.is_object())
                        .unwrap_or_else(|| json!({}));
                    blocks.push(json!({ "type": "tool_use", "id": c.id, "name": c.name, "input": input }));
                }
                out.push(json!({ "role": "assistant", "content": blocks }));
            }
            NativeMessage::AssistantToolCalls { text, calls } => {
                let combined = format!("{}{}", text.trim(), native_calls_as_blocks_vec(calls));
                out.push(json!({ "role": "assistant", "content": combined.trim() }));
            }
            NativeMessage::ToolResults(results) if native_tools => {
                let blocks: Vec<Value> = results
                    .iter()
                    .map(|r| {
                        let mut b = json!({
                            "type": "tool_result",
                            "tool_use_id": r.call_id,
                            "content": r.content
                        });
                        if r.is_error {
                            b["is_error"] = json!(true);
                        }
                        b
                    })
                    .collect();
                out.push(json!({ "role": "user", "content": blocks }));
            }
            NativeMessage::ToolResults(results) => {
                let joined = results.iter().map(|r| r.content.as_str()).collect::<Vec<_>>().join("\n\n");
                out.push(json!({ "role": "user", "content": joined }));
            }
        }
    }
    out
}

fn serialize_gemini_messages(messages: &[NativeMessage], native_tools: bool) -> Vec<Value> {
    let mut out = Vec::new();
    for m in messages {
        match m {
            NativeMessage::Plain(p) => {
                let role = if p.role == "assistant" { "model" } else { "user" };
                let mut parts = vec![json!({ "text": p.content })];
                if let Some(img) = &p.image {
                    parts.push(json!({
                        "inline_data": {
                            "mime_type": img.mime_type,
                            "data": img.base64_data
                        }
                    }));
                }
                out.push(json!({ "role": role, "parts": parts }));
            }
            NativeMessage::AssistantToolCalls { text, calls } if native_tools && !calls.is_empty() => {
                let mut parts = Vec::new();
                if !text.trim().is_empty() {
                    parts.push(json!({ "text": text }));
                }
                for c in calls {
                    let args = serde_json::from_str::<Value>(if c.arguments.trim().is_empty() { "{}" } else { &c.arguments })
                        .ok()
                        .filter(|v| v.is_object())
                        .unwrap_or_else(|| json!({}));
                    parts.push(json!({ "functionCall": { "name": c.name, "args": args } }));
                }
                out.push(json!({ "role": "model", "parts": parts }));
            }
            NativeMessage::AssistantToolCalls { text, calls } => {
                let combined = format!("{}{}", text.trim(), native_calls_as_blocks_vec(calls));
                out.push(json!({ "role": "model", "parts": [{ "text": combined.trim() }] }));
            }
            NativeMessage::ToolResults(results) if native_tools => {
                let parts: Vec<Value> = results
                    .iter()
                    .map(|r| {
                        json!({
                            "functionResponse": {
                                "name": r.name,
                                "response": { "output": r.content, "is_error": r.is_error }
                            }
                        })
                    })
                    .collect();
                out.push(json!({ "role": "user", "parts": parts }));
            }
            NativeMessage::ToolResults(results) => {
                let joined = results.iter().map(|r| r.content.as_str()).collect::<Vec<_>>().join("\n\n");
                out.push(json!({ "role": "user", "parts": [{ "text": joined }] }));
            }
        }
    }
    out
}

pub fn parse_openai_sse_line(line: &str) -> Option<(Option<String>, Option<StreamUsage>, bool)> {
    let data = line.trim().strip_prefix("data:")?.trim();
    if data == "[DONE]" {
        return Some((None, None, true));
    }
    let val: Value = serde_json::from_str(data).ok()?;
    let delta = val["choices"][0]["delta"]["content"]
        .as_str()
        .map(str::to_string)
        .filter(|s| !s.is_empty());

    let usage = val.get("usage").and_then(|u| {
        if u.is_null() {
            return None;
        }
        Some(StreamUsage {
            input_tokens: u["prompt_tokens"].as_u64().unwrap_or(0),
            output_tokens: u["completion_tokens"].as_u64().unwrap_or(0),
            // OpenAI reports prompt_tokens_details.cached_tokens; DeepSeek prompt_cache_hit_tokens.
            cached_tokens: u["prompt_tokens_details"]["cached_tokens"]
                .as_u64()
                .or_else(|| u["prompt_cache_hit_tokens"].as_u64())
                .unwrap_or(0),
            reasoning_tokens: u["completion_tokens_details"]["reasoning_tokens"].as_u64().unwrap_or(0),
            ..Default::default()
        })
    });

    Some((delta, usage, false))
}

/// A stream that sends nothing for this long is treated as dead.
const STREAM_STALL: std::time::Duration = std::time::Duration::from_secs(240);

pub fn parse_gemini_sse_line(line: &str) -> Option<(Option<String>, Option<StreamUsage>)> {
    let data = line.trim().strip_prefix("data:")?.trim();
    if data == "[DONE]" {
        return None;
    }
    let val: Value = serde_json::from_str(data).ok()?;
    let delta = val["candidates"][0]["content"]["parts"][0]["text"]
        .as_str()
        .map(str::to_string)
        .filter(|s| !s.is_empty());

    let usage = val.get("usageMetadata").and_then(|u| {
        if u.is_null() {
            return None;
        }
        // Gemini counts thinking apart from the answer; both are billed as output.
        let thoughts = u["thoughtsTokenCount"].as_u64().unwrap_or(0);
        Some(StreamUsage {
            input_tokens: u["promptTokenCount"].as_u64().unwrap_or(0),
            output_tokens: u["candidatesTokenCount"].as_u64().unwrap_or(0) + thoughts,
            cached_tokens: u["cachedContentTokenCount"].as_u64().unwrap_or(0),
            reasoning_tokens: thoughts,
            ..Default::default()
        })
    });

    Some((delta, usage))
}

pub fn parse_claude_sse_line(line: &str) -> Option<(Option<String>, Option<StreamUsage>, bool)> {
    let data = line.trim().strip_prefix("data:")?.trim();
    let val: Value = serde_json::from_str(data).ok()?;
    let kind = val["type"].as_str().unwrap_or("");
    match kind {
        "content_block_delta" => {
            let delta = val["delta"]["text"]
                .as_str()
                .map(str::to_string)
                .filter(|s| !s.is_empty());
            Some((delta, None, false))
        }
        "message_start" => {
            // Claude's input_tokens excludes cached reads and cache writes; count all three.
            let u = &val["message"]["usage"];
            let cached = u["cache_read_input_tokens"].as_u64().unwrap_or(0);
            let written = u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
            let input_tokens = u["input_tokens"].as_u64().unwrap_or(0) + cached + written;
            if input_tokens > 0 {
                Some((
                    None,
                    Some(StreamUsage { input_tokens, cached_tokens: cached, cache_write_tokens: written, ..Default::default() }),
                    false,
                ))
            } else {
                None
            }
        }
        "message_delta" => {
            let output_tokens = val["usage"]["output_tokens"].as_u64().unwrap_or(0);
            if output_tokens > 0 {
                Some((
                    None,
                    Some(StreamUsage { output_tokens, ..Default::default() }),
                    false,
                ))
            } else {
                None
            }
        }
        "message_stop" => Some((None, None, true)),
        _ => None,
    }
}

/// How hard the model should think. `None` sends nothing, leaving the model's own default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThinkingLevel {
    /// As little as the model can do with, for short decisions. Not every model takes it.
    Minimal,
    Low,
    Medium,
    High,
}

impl ThinkingLevel {
    pub fn effort(self) -> &'static str {
        match self {
            ThinkingLevel::Minimal => "minimal",
            ThinkingLevel::Low => "low",
            ThinkingLevel::Medium => "medium",
            ThinkingLevel::High => "high",
        }
    }

    /// Gemini takes a token budget instead of a level.
    fn gemini_budget(self) -> u32 {
        match self {
            ThinkingLevel::Minimal => 0,
            ThinkingLevel::Low => 1024,
            ThinkingLevel::Medium => 8192,
            ThinkingLevel::High => 24576,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn stream_completion<F>(
    client: &Client,
    provider: ProviderKind,
    base_url: &str,
    api_key: &str,
    model: &str,
    system_prompt: &str,
    messages: &[ChatMessageInput],
    on_delta: F,
) -> Result<(String, StreamUsage), String>
where
    F: FnMut(&str),
{
    stream_completion_thinking(client, provider, base_url, api_key, model, system_prompt, messages, None, on_delta).await
}

/// Like `stream_completion`, with an optional thinking level mapped to each provider's knob:
/// OpenAI-compatible `reasoning_effort`, Claude `output_config.effort`, Gemini `thinkingBudget`.
/// Thinking text itself is never streamed to `on_delta`; the parsers only read answer text.
#[allow(clippy::too_many_arguments)]
pub async fn stream_completion_thinking<F>(
    client: &Client,
    provider: ProviderKind,
    base_url: &str,
    api_key: &str,
    model: &str,
    system_prompt: &str,
    messages: &[ChatMessageInput],
    thinking: Option<ThinkingLevel>,
    on_delta: F,
) -> Result<(String, StreamUsage), String>
where
    F: FnMut(&str),
{
    stream_completion_tools(client, provider, base_url, api_key, model, system_prompt, messages, thinking, None, on_delta).await
}

/// Like `stream_completion_thinking`, declaring `tools` (OpenAI function schema, converted for
/// Claude and Gemini). Legacy wrapper: returns native calls appended as ```tool blocks for callers
/// that only read a plain string. Tool-using loops should prefer `stream_completion_native`.
#[allow(clippy::too_many_arguments)]
pub async fn stream_completion_tools<F>(
    client: &Client,
    provider: ProviderKind,
    base_url: &str,
    api_key: &str,
    model: &str,
    system_prompt: &str,
    messages: &[ChatMessageInput],
    thinking: Option<ThinkingLevel>,
    tools: Option<&Value>,
    on_delta: F,
) -> Result<(String, StreamUsage), String>
where
    F: FnMut(&str),
{
    let layered = crate::llm::prompts::LayeredPrompt::single(system_prompt.to_string());
    let native_msgs: Vec<NativeMessage> = messages.iter().cloned().map(NativeMessage::Plain).collect();
    let mut resp = stream_completion_native(
        client,
        provider,
        base_url,
        api_key,
        model,
        &layered,
        &native_msgs,
        thinking,
        tools,
        on_delta,
    )
    .await?;
    if !resp.tool_calls.is_empty() {
        resp.text.push_str(&native_calls_as_blocks_vec(&resp.tool_calls));
    }
    Ok((resp.text, resp.usage))
}

/// First-class native tool calling + layered prompt streaming:
/// - Passes `LayeredPrompt` with explicit cache breakpoints on Claude and stable layer order on OpenAI/Gemini.
/// - Sends `NativeMessage::AssistantToolCalls` and `NativeMessage::ToolResults` in each provider's native format.
/// - Returns structured `StreamResponse.tool_calls` directly without converting to ```tool text blocks.
/// - Automatically falls back to text mode if a third-party gateway returns 400/422 on `tools`.
#[allow(clippy::too_many_arguments)]
pub async fn stream_completion_native<F>(
    client: &Client,
    provider: ProviderKind,
    base_url: &str,
    api_key: &str,
    model: &str,
    system_prompt: &crate::llm::prompts::LayeredPrompt,
    messages: &[NativeMessage],
    thinking: Option<ThinkingLevel>,
    tools: Option<&Value>,
    mut on_delta: F,
) -> Result<StreamResponse, String>
where
    F: FnMut(&str),
{
    use crate::llm::backup;
    let Some(spare) = backup::instead_of(base_url, model) else {
        return request(client, provider, base_url, api_key, model, system_prompt, messages, thinking, tools, 2, on_delta).await.map_err(|f| f.why);
    };
    let heard = std::sync::atomic::AtomicBool::new(false);
    let mut on_delta = |text: &str| {
        heard.store(true, std::sync::atomic::Ordering::Relaxed);
        on_delta(text);
    };
    let mut why = String::new();
    if !backup::main_rests() {
        match request(client, provider, base_url, api_key, model, system_prompt, messages, thinking, tools, 1, &mut on_delta).await {
            Ok(resp) => return Ok(resp),
            // Half an answer cannot be taken back.
            Err(f) if !f.passing || heard.load(std::sync::atomic::Ordering::Relaxed) => return Err(f.why),
            Err(f) => {
                backup::took_over(&spare, &f.why);
                why = f.why;
            }
        }
    }
    request(client, spare.provider, &spare.base_url, &spare.api_key, &spare.model, system_prompt, messages, thinking, tools, 1, &mut on_delta)
        .await
        .map_err(|f| match why.is_empty() {
            true => format!("备用「{}」：{}", spare.name, f.why),
            false => format!("{why}；备用「{}」也没有成功：{}", spare.name, f.why),
        })
}

/// Why a request came to nothing.
struct Failure {
    why: String,
    /// It says nothing about the request itself: the same one may work elsewhere.
    passing: bool,
}

impl Failure {
    fn passing(why: String) -> Self {
        Self { why, passing: true }
    }
}

/// One connection is asked, and asked again up to `retries` times while it is limited or not there.
#[allow(clippy::too_many_arguments)]
async fn request<F>(
    client: &Client,
    provider: ProviderKind,
    base_url: &str,
    api_key: &str,
    model: &str,
    system_prompt: &crate::llm::prompts::LayeredPrompt,
    messages: &[NativeMessage],
    thinking: Option<ThinkingLevel>,
    tools: Option<&Value>,
    retries: u8,
    mut on_delta: F,
) -> Result<StreamResponse, Failure>
where
    F: FnMut(&str),
{
    let mut tools = tools.filter(|t| t.as_array().is_some_and(|a| !a.is_empty()));
    let rendered_system = system_prompt.render();
    let mut attempt: u8 = 0;
    let resp = loop {
        let native_tools = tools.is_some();
        let send_res: Result<reqwest::Response, String> = match provider {
            ProviderKind::OpenAiCompatible => {
                let base = base_url.trim_end_matches('/');
                let url = if base.ends_with("/chat/completions") {
                    base.to_string()
                } else {
                    format!("{base}/chat/completions")
                };

                let msg_list = serialize_openai_messages(&rendered_system, messages, native_tools);
                let mut body = json!({
                    "model": model,
                    "messages": msg_list,
                    "stream": true,
                    "stream_options": { "include_usage": true }
                });
                match thinking {
                    Some(level) => body["reasoning_effort"] = json!(level.effort()),
                    None => body["temperature"] = json!(0.4),
                }
                if let Some(t) = tools {
                    body["tools"] = t.clone();
                }

                client
                    .post(&url)
                    .bearer_auth(api_key)
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("请求失败: {e}"))
            }
            ProviderKind::Gemini => {
                let base = if base_url.trim().is_empty() || base_url.contains("api.openai.com") {
                    "https://generativelanguage.googleapis.com"
                } else {
                    base_url.trim_end_matches('/')
                };
                let url = format!("{base}/v1beta/models/{model}:streamGenerateContent?alt=sse&key={api_key}");

                let contents = serialize_gemini_messages(messages, native_tools);
                let sys_parts: Vec<Value> = system_prompt
                    .layers
                    .iter()
                    .filter(|l| !l.content.trim().is_empty())
                    .map(|l| json!({ "text": l.content }))
                    .collect();
                let mut body = json!({
                    "system_instruction": { "parts": if sys_parts.is_empty() { vec![json!({ "text": rendered_system })] } else { sys_parts } },
                    "contents": contents,
                    "generationConfig": { "temperature": 0.4 }
                });
                if let Some(level) = thinking {
                    body["generationConfig"]["thinkingConfig"] = json!({ "thinkingBudget": level.gemini_budget() });
                }
                if let Some(t) = tools {
                    body["tools"] = gemini_tools(t);
                }

                client
                    .post(&url)
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Gemini 请求失败: {e}"))
            }
            ProviderKind::Claude => {
                let base = if base_url.trim().is_empty() || base_url.contains("api.openai.com") {
                    "https://api.anthropic.com"
                } else {
                    base_url.trim_end_matches('/')
                };
                let url = if base.ends_with("/v1/messages") {
                    base.to_string()
                } else {
                    format!("{base}/v1/messages")
                };

                let msg_list = serialize_claude_messages(messages, native_tools);
                let sys_blocks = claude_system_blocks(&system_prompt.layers);
                let mut body = json!({
                    "model": model,
                    "max_tokens": 4096,
                    "system": sys_blocks,
                    "messages": msg_list,
                    "stream": true,
                    "cache_control": { "type": "ephemeral" }
                });
                if let Some(level) = thinking {
                    body["max_tokens"] = json!(16000);
                    // Claude's levels begin at low.
                    let level = if level == ThinkingLevel::Minimal { ThinkingLevel::Low } else { level };
                    body["output_config"] = json!({ "effort": level.effort() });
                }
                if let Some(t) = tools {
                    body["tools"] = claude_tools(t);
                }

                client
                    .post(&url)
                    .header("x-api-key", api_key)
                    .header("anthropic-version", "2023-06-01")
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Claude 请求失败: {e}"))
            }
        };

        match send_res {
            Ok(resp) => {
                if tools.is_some() && matches!(resp.status().as_u16(), 400 | 422) {
                    tools = None;
                    continue;
                }
                if matches!(resp.status().as_u16(), 429 | 502 | 503 | 504 | 529) && attempt < retries {
                    attempt += 1;
                    let wait_ms = if attempt == 1 { 800 } else { 2000 };
                    tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
                    continue;
                }
                break resp;
            }
            Err(e) => {
                if attempt < retries {
                    attempt += 1;
                    let wait_ms = if attempt == 1 { 800 } else { 2000 };
                    tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
                    continue;
                }
                return Err(Failure::passing(e));
            }
        }
    };

    if !resp.status().is_success() {
        let status = resp.status();
        let err_body = resp.text().await.unwrap_or_default();
        let snippet: String = err_body.chars().take(240).collect();
        return Err(Failure { why: format!("模型接口返回 {status}: {snippet}"), passing: crate::llm::backup::is_passing(status.as_u16()) });
    }

    let mut full_text = String::new();
    let mut total_usage = StreamUsage::default();
    let mut buffer: Vec<u8> = Vec::new();
    let mut byte_stream = resp.bytes_stream();
    // index -> (id, name, arguments)
    let mut native_calls: std::collections::BTreeMap<u64, (String, String, String)> = std::collections::BTreeMap::new();

    loop {
        let next = tokio::time::timeout(STREAM_STALL, byte_stream.next())
            .await
            .map_err(|_| Failure::passing(format!("模型 {} 秒没有任何输出，这次请求先停下", STREAM_STALL.as_secs())))?;
        let Some(chunk_res) = next else { break };
        let chunk = chunk_res.map_err(|e| Failure::passing(format!("流式读取中断: {e}")))?;
        buffer.extend_from_slice(&chunk);

        while let Some(pos) = buffer.iter().position(|&b| b == b'\n') {
            let line = String::from_utf8_lossy(&buffer[..pos]).into_owned();
            buffer.drain(..=pos);
            if line.trim().is_empty() {
                continue;
            }
            if let Some(err) = sse_error(&line) {
                return Err(Failure::passing(format!("模型接口在输出途中报错：{err}")));
            }

            match provider {
                ProviderKind::OpenAiCompatible => {
                    if let Some((calls, finish)) = openai_extras(&line) {
                        for (idx, id, name, args) in calls {
                            let entry = native_calls.entry(idx).or_default();
                            if let Some(cid) = id {
                                if entry.0.is_empty() {
                                    entry.0 = cid;
                                }
                            }
                            if let Some(n) = name {
                                entry.1.push_str(&n);
                            }
                            if let Some(a) = args {
                                entry.2.push_str(&a);
                            }
                        }
                        if finish.is_some() {
                            total_usage.finish_reason = finish;
                        }
                    }
                    if let Some((delta, usage, done)) = parse_openai_sse_line(&line) {
                        if let Some(d) = delta {
                            full_text.push_str(&d);
                            on_delta(&d);
                        }
                        if let Some(u) = usage {
                            total_usage.input_tokens = u.input_tokens.max(total_usage.input_tokens);
                            total_usage.output_tokens = u.output_tokens.max(total_usage.output_tokens);
                            total_usage.cached_tokens = u.cached_tokens.max(total_usage.cached_tokens);
                            total_usage.reasoning_tokens = u.reasoning_tokens.max(total_usage.reasoning_tokens);
                        }
                        if done {
                            break;
                        }
                    }
                }
                ProviderKind::Gemini => {
                    if let Some((text, calls, finish)) = gemini_chunk(&line) {
                        if !text.is_empty() {
                            full_text.push_str(&text);
                            on_delta(&text);
                        }
                        for (name, args) in calls {
                            let idx = native_calls.len() as u64;
                            native_calls.insert(idx, (format!("gemini_call_{idx}"), name, args));
                        }
                        if finish.is_some() {
                            total_usage.finish_reason = finish;
                        }
                    }
                    if let Some((_, usage)) = parse_gemini_sse_line(&line) {
                        if let Some(u) = usage {
                            total_usage.input_tokens = u.input_tokens.max(total_usage.input_tokens);
                            total_usage.output_tokens = u.output_tokens.max(total_usage.output_tokens);
                            total_usage.cached_tokens = u.cached_tokens.max(total_usage.cached_tokens);
                            total_usage.reasoning_tokens = u.reasoning_tokens.max(total_usage.reasoning_tokens);
                        }
                    }
                }
                ProviderKind::Claude => {
                    match claude_extras(&line) {
                        Some(ClaudeExtra::ToolStart { index, id, name }) => {
                            native_calls.insert(index, (id, name, String::new()));
                        }
                        Some(ClaudeExtra::ToolArgs { index, partial_json }) => {
                            native_calls.entry(index).or_default().2.push_str(&partial_json);
                        }
                        Some(ClaudeExtra::Stop(reason)) => total_usage.finish_reason = Some(reason),
                        None => {}
                    }
                    if let Some((delta, usage, done)) = parse_claude_sse_line(&line) {
                        if let Some(d) = delta {
                            full_text.push_str(&d);
                            on_delta(&d);
                        }
                        if let Some(u) = usage {
                            if u.input_tokens > 0 {
                                total_usage.input_tokens = u.input_tokens;
                                total_usage.cached_tokens = u.cached_tokens;
                                total_usage.cache_write_tokens = u.cache_write_tokens;
                            }
                            if u.output_tokens > 0 {
                                total_usage.output_tokens = u.output_tokens;
                            }
                        }
                        if done {
                            break;
                        }
                    }
                }
            }
        }
    }

    let tool_calls: Vec<NativeToolCall> = native_calls
        .into_iter()
        .filter(|(_, (_, name, _))| !name.is_empty())
        .map(|(idx, (id, name, arguments))| NativeToolCall {
            id: if id.is_empty() { format!("call_{idx}") } else { id },
            name,
            arguments,
        })
        .collect();
    total_usage.model = model.to_string();
    total_usage.provider = format!("{provider:?}");
    Ok(StreamResponse {
        text: full_text,
        tool_calls,
        usage: total_usage,
        native_tools_used: tools.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_of_several_calls_is_booked_whole_under_its_model() {
        let call = |input_tokens, finish: &str| StreamUsage {
            input_tokens,
            output_tokens: 10,
            cached_tokens: 5,
            cache_write_tokens: 3,
            reasoning_tokens: 2,
            model: "local-light".into(),
            provider: "OpenAiCompatible".into(),
            finish_reason: Some(finish.into()),
        };
        let mut turn = StreamUsage::default();
        turn.add(call(100, "tool_calls"));
        turn.add(call(200, "stop"));
        assert_eq!(
            turn,
            StreamUsage { output_tokens: 20, cached_tokens: 10, cache_write_tokens: 6, reasoning_tokens: 4, ..call(300, "stop") }
        );
    }

    #[test]
    fn parses_openai_sse_delta_and_usage() {
        let line = r#"data: {"choices":[{"delta":{"content":"你好"}}],"usage":{"prompt_tokens":120,"completion_tokens":15}}"#;
        let (delta, usage, done) = parse_openai_sse_line(line).unwrap();
        assert_eq!(delta.as_deref(), Some("你好"));
        assert!(!done);
        let u = usage.unwrap();
        assert_eq!(u.input_tokens, 120);
        assert_eq!(u.output_tokens, 15);
        assert_eq!(parse_openai_sse_line("data: [DONE]"), Some((None, None, true)));
    }

    #[test]
    fn parses_gemini_sse_delta_and_usage() {
        let line = r#"data: {"candidates":[{"content":{"parts":[{"text":"测试"}]}}],"usageMetadata":{"promptTokenCount":50,"candidatesTokenCount":10}}"#;
        let (delta, usage) = parse_gemini_sse_line(line).unwrap();
        assert_eq!(delta.as_deref(), Some("测试"));
        let u = usage.unwrap();
        assert_eq!(u.input_tokens, 50);
        assert_eq!(u.output_tokens, 10);
    }

    #[test]
    fn claude_tool_use_streams_into_a_call() {
        let start = r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"Agenda","input":{}}}"#;
        let args = r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"days\": 2}"}}"#;
        let stop = r#"data: {"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":9}}"#;
        assert_eq!(claude_extras(start), Some(ClaudeExtra::ToolStart { index: 1, id: "toolu_1".into(), name: "Agenda".into() }));
        assert_eq!(claude_extras(args), Some(ClaudeExtra::ToolArgs { index: 1, partial_json: "{\"days\": 2}".into() }));
        assert_eq!(claude_extras(stop), Some(ClaudeExtra::Stop("tool_use".into())));
        let text = r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hi"}}"#;
        assert_eq!(claude_extras(text), None);
        let mut calls = std::collections::BTreeMap::new();
        calls.insert(1, ("Agenda".to_string(), "{\"days\": 2}".to_string()));
        assert_eq!(native_calls_as_blocks(&calls), "\n```tool\n{\"days\":2,\"tool\":\"Agenda\"}\n```");
        let mut calls = std::collections::BTreeMap::new();
        calls.insert(0, ("mcp__shop__order".to_string(), "{\"tool\": \"drill\"}".to_string()));
        assert_eq!(
            native_calls_as_blocks(&calls),
            "\n```tool\n{\"arguments\":{\"tool\":\"drill\"},\"tool\":\"mcp__shop__order\"}\n```"
        );
        let mut calls = std::collections::BTreeMap::new();
        calls.insert(0, ("Write".to_string(), "{\"path\": \"a.md\", \"content\": \"# 标".to_string()));
        let (_, parsed) = crate::engine::agent_tools::split_tool_calls(&native_calls_as_blocks(&calls), &["Write"]);
        assert!(parsed[0].as_ref().unwrap_err().contains("截断"), "{parsed:?}");
    }

    #[test]
    fn estimates_chinese_and_english_tokens_apart() {
        assert_eq!(estimate_tokens("你好，世界"), 5);
        assert_eq!(estimate_tokens("fn main() {}"), 4);
        assert_eq!(estimate_tokens(""), 0);
    }

    #[test]
    fn tells_a_too_long_conversation_from_other_failures() {
        assert!(context_overflow("模型接口返回 400 Bad Request: {\"error\":{\"code\":\"context_length_exceeded\"}}"));
        assert!(context_overflow("模型接口返回 400: prompt is too long: 210000 tokens > 200000 maximum"));
        assert!(!context_overflow("模型接口返回 401 Unauthorized: invalid api key"));
    }

    #[test]
    fn gemini_chunk_reads_every_text_part_and_function_calls() {
        let line = r#"data: {"candidates":[{"content":{"parts":[{"text":"想","thought":true},{"text":"我查"},{"text":"一下。"},{"functionCall":{"name":"Info","args":{"kind":"weather"}}}]},"finishReason":"STOP"}]}"#;
        let (text, calls, finish) = gemini_chunk(line).unwrap();
        assert_eq!(text, "我查一下。");
        assert_eq!(calls, vec![("Info".to_string(), r#"{"kind":"weather"}"#.to_string())]);
        assert_eq!(finish.as_deref(), Some("STOP"));
    }

    #[test]
    fn tool_schema_converts_for_claude_and_gemini() {
        let tools = json!([
            { "type": "function", "function": { "name": "List", "description": "列目录", "parameters": { "type": "object", "properties": { "path": { "type": "string" } }, "required": [] } } },
            { "type": "function", "function": { "name": "Now", "description": "时间", "parameters": { "type": "object", "properties": {}, "required": [] } } }
        ]);
        let claude = claude_tools(&tools);
        assert_eq!(claude[0]["name"], "List");
        assert_eq!(claude[0]["input_schema"]["properties"]["path"]["type"], "string");
        let gemini = gemini_tools(&tools);
        let decls = &gemini[0]["functionDeclarations"];
        assert_eq!(decls[0]["parameters"]["properties"]["path"]["type"], "string");
        assert!(decls[0]["parameters"].get("required").is_none());
        assert!(decls[1].get("parameters").is_none());
    }

    #[test]
    fn parses_claude_sse_events() {
        let start = r#"data: {"type":"message_start","message":{"usage":{"input_tokens":88}}}"#;
        let delta = r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"hi"}}"#;
        let stop = r#"data: {"type":"message_stop"}"#;
        assert_eq!(parse_claude_sse_line(start).unwrap().1.unwrap().input_tokens, 88);
        assert_eq!(parse_claude_sse_line(delta).unwrap().0.as_deref(), Some("hi"));
        assert!(parse_claude_sse_line(stop).unwrap().2);
    }

    #[test]
    fn native_tool_messages_and_layered_cache_control_serialize_cleanly() {
        let call = NativeToolCall { id: "call_abc".into(), name: "Read".into(), arguments: r#"{"path":"src/main.rs"}"#.into() };
        let res = NativeToolResult { call_id: "call_abc".into(), name: "Read".into(), content: "fn main() {}".into(), is_error: false };
        let msgs = vec![
            NativeMessage::plain("user", "读一下 main.rs"),
            NativeMessage::AssistantToolCalls { text: "".into(), calls: vec![call.clone()] },
            NativeMessage::ToolResults(vec![res.clone()]),
        ];

        let oa = serialize_openai_messages("sys", &msgs, true);
        assert_eq!(oa[2]["role"], "assistant");
        assert_eq!(oa[2]["tool_calls"][0]["id"], "call_abc");
        assert_eq!(oa[2]["tool_calls"][0]["function"]["name"], "Read");
        assert_eq!(oa[3]["role"], "tool");
        assert_eq!(oa[3]["tool_call_id"], "call_abc");

        let cl = serialize_claude_messages(&msgs, true);
        assert_eq!(cl[1]["content"][0]["type"], "tool_use");
        assert_eq!(cl[1]["content"][0]["id"], "call_abc");
        assert_eq!(cl[2]["content"][0]["type"], "tool_result");
        assert_eq!(cl[2]["content"][0]["tool_use_id"], "call_abc");

        let gm = serialize_gemini_messages(&msgs, true);
        assert_eq!(gm[1]["parts"][0]["functionCall"]["name"], "Read");
        assert_eq!(gm[2]["parts"][0]["functionResponse"]["name"], "Read");

        let layers = vec![
            crate::llm::prompts::PromptLayer { kind: "system", content: "S".into(), cacheable: true },
            crate::llm::prompts::PromptLayer { kind: "project", content: "P".into(), cacheable: true },
            crate::llm::prompts::PromptLayer { kind: "skills", content: "K".into(), cacheable: true },
            crate::llm::prompts::PromptLayer { kind: "session", content: "M".into(), cacheable: false },
        ];
        let sys = claude_system_blocks(&layers);
        assert_eq!(sys.as_array().unwrap().len(), 4);
        assert!(sys[0]["cache_control"].is_object());
        assert!(sys[1].get("cache_control").is_none());
        assert!(sys[2]["cache_control"].is_object());
        assert!(sys[3].get("cache_control").is_none());
    }
}
