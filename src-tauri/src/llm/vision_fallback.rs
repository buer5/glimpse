//! Screen requests go out with the screenshot first. When the model (or the gateway in front
//! of it) turns out not to take images — an API error about image content, or a reply that
//! just says it cannot see pictures — the same request is retried with the window's text,
//! read through UI Automation, in place of the image.

use crate::llm::provider::{stream_completion_tools, ChatMessageInput, StreamUsage};
use crate::state::AppState;
use crate::storage::config::{AppConfig, ProviderKind};
use crate::win::ui_text::read_window_text;
use reqwest::Client;
use std::time::Duration;

const WINDOW_TEXT_MAX_CHARS: usize = 6000;
const WINDOW_TEXT_TIMEOUT: Duration = Duration::from_secs(4);
/// Refusals are short; once this much reply has arrived without one, it streams through.
const REFUSAL_PROBE_CHARS: usize = 160;

pub struct ScreenReply {
    pub text: String,
    pub usage: StreamUsage,
    /// The image was not used; the answer is based on the window text instead.
    pub used_window_text: bool,
}

pub struct ScreenRequest<'a> {
    pub client: &'a Client,
    pub provider: ProviderKind,
    pub base_url: &'a str,
    pub api_key: &'a str,
    pub model: &'a str,
    pub system_prompt: &'a str,
    /// The last user message carries the screenshot.
    pub messages: Vec<ChatMessageInput>,
    /// Window the screenshot belongs to.
    pub hwnd: isize,
    /// Model already known not to take images this run: go straight to window text.
    pub skip_vision: bool,
    /// Prepend a one-line note to the answer when it fell back (chat only; scan replies must
    /// keep `HOOK:` on their first line).
    pub note_on_fallback: bool,
    /// Tools to declare (OpenAI function schema), as in `stream_completion_tools`.
    pub tools: Option<&'a serde_json::Value>,
}

pub fn is_vision_unsupported_error(err: &str) -> bool {
    let e = err.to_lowercase();
    let mentions_image = [
        "image", "vision", "multimodal", "multi-modal", "图片", "图像", "视觉", "多模态",
    ]
    .iter()
    .any(|k| e.contains(k));
    let says_unsupported = [
        "not support", "unsupported", "doesn't support", "does not support", "not supported",
        "not allowed", "only text", "text-only", "text only", "invalid content", "不支持",
        "无法处理", "不允许",
    ]
    .iter()
    .any(|k| e.contains(k));
    // Text-only schemas reject the content array itself without ever saying "image".
    let rejects_content_array = e.contains("content")
        && (e.contains("expected a string") || e.contains("must be a string") || e.contains("expected string"));
    (mentions_image && says_unsupported) || rejects_content_array
}

pub fn looks_like_vision_refusal(text: &str) -> bool {
    let t = text.trim();
    if t.chars().count() > 600 {
        return false;
    }
    let lower = t.to_lowercase();
    const PHRASES: &[&str] = &[
        "无法查看图片", "无法看到图片", "无法查看图像", "无法识别图片", "无法查看截图", "无法看图",
        "无法识图", "没有识图", "不支持识图", "没有视觉能力", "纯文本模型", "无法查看屏幕", "无法读取屏幕",
        "看不到图片", "看不到截图", "看不到图像", "看不到屏幕", "不能查看图片", "不能看图", "不支持图片",
        "不支持图像", "不支持查看图片", "没有看到图片", "没有看到截图", "没有看到屏幕", "没有收到图片", "未收到图片",
        "没有提供图片", "未提供图片", "没有附带图片", "无法处理图片", "无法读取图片", "无法读取截图",
        "无法直接识别", "无法解析图片", "无法理解图片",
        "can't see images", "cannot see images", "can't view images", "cannot view images",
        "unable to view images", "unable to see images", "can't see the image", "cannot see the image",
        "can't see the screen", "cannot see the screen", "cannot view the screen", "unable to see the screen",
        "can't read images", "cannot read images", "cannot analyze images", "unable to analyze images",
        "don't see any image", "do not see any image", "no image was", "no image attached",
        "not able to view images", "can't process images", "cannot process images",
        "unable to process images", "doesn't support images", "don't have the ability to see",
        "no vision", "text-only model", "don't have vision", "do not have vision",
        "can't view the screenshot", "cannot view the screenshot", "unable to view the screenshot",
    ];
    PHRASES.iter().any(|p| lower.contains(p))
}

pub async fn stream_screen_request<F>(req: ScreenRequest<'_>, mut on_delta: F) -> Result<ScreenReply, String>
where
    F: FnMut(&str),
{
    let mut spent = StreamUsage::default();
    if !req.skip_vision {
        // Hold the opening of the reply back until it is clearly not a refusal, so a "can't see
        // images" line never flashes up in the chat before the fallback answer replaces it.
        let mut held = String::new();
        let mut flushed = false;
        let res = stream_completion_tools(
            req.client,
            req.provider,
            req.base_url,
            req.api_key,
            req.model,
            req.system_prompt,
            &req.messages,
            None,
            req.tools,
            |d| {
                if flushed {
                    on_delta(d);
                    return;
                }
                held.push_str(d);
                if held.chars().count() >= REFUSAL_PROBE_CHARS && !looks_like_vision_refusal(&held) {
                    on_delta(&held);
                    flushed = true;
                }
            },
        )
        .await;
        match res {
            Ok((text, usage)) => {
                if !looks_like_vision_refusal(&text) {
                    if !flushed && !held.is_empty() {
                        on_delta(&held);
                    }
                    return Ok(ScreenReply { text, usage, used_window_text: false });
                }
                if flushed {
                    on_delta("\n\n---\n\n");
                }
                spent = usage;
            }
            Err(e) if is_vision_unsupported_error(&e) => {}
            Err(e) => return Err(e),
        }
    }

    let hwnd = req.hwnd;
    let window_text = tokio::task::spawn_blocking(move || {
        read_window_text(hwnd, WINDOW_TEXT_MAX_CHARS, WINDOW_TEXT_TIMEOUT)
    })
    .await
    .ok()
    .flatten();

    let mut messages = req.messages;
    for m in messages.iter_mut() {
        m.image = None;
    }
    if let Some(last) = messages.iter_mut().rev().find(|m| m.role == "user") {
        let extra = match &window_text {
            Some(t) => format!(
                "\n\n[当前模型看不了截图，下面是通过系统无障碍接口读取的该窗口文字内容（界面文本、输入框、文档），请把它当作画面来分析]\n{t}"
            ),
            None => "\n\n[当前模型看不了截图，也没能读到该窗口的文字，只能依据应用名和窗口标题判断；信息不足时按格式保持安静]".to_string(),
        };
        last.content.push_str(&extra);
    }

    if req.note_on_fallback {
        on_delta(FALLBACK_NOTE);
    }
    let (text, usage) = stream_completion_tools(
        req.client,
        req.provider,
        req.base_url,
        req.api_key,
        req.model,
        req.system_prompt,
        &messages,
        None,
        req.tools,
        &mut on_delta,
    )
    .await?;
    let text = if req.note_on_fallback { format!("{FALLBACK_NOTE}{text}") } else { text };
    Ok(ScreenReply {
        text,
        usage: StreamUsage {
            input_tokens: spent.input_tokens + usage.input_tokens,
            output_tokens: spent.output_tokens + usage.output_tokens,
            cached_tokens: spent.cached_tokens + usage.cached_tokens,
            cache_write_tokens: spent.cache_write_tokens + usage.cache_write_tokens,
            reasoning_tokens: spent.reasoning_tokens + usage.reasoning_tokens,
            model: usage.model.clone(),
            provider: usage.provider.clone(),
            finish_reason: None,
        },
        used_window_text: true,
    })
}

/// Screen request for the app's configured provider: skips the image for models already
/// known to be text-only and remembers newly discovered ones.
pub async fn screen_completion<F>(
    st: &AppState,
    cfg: &AppConfig,
    api_key: &str,
    model: &str,
    system_prompt: &str,
    messages: Vec<ChatMessageInput>,
    hwnd: isize,
    note_on_fallback: bool,
    tools: Option<&serde_json::Value>,
    on_delta: F,
) -> Result<(String, StreamUsage), String>
where
    F: FnMut(&str),
{
    let reply = stream_screen_request(
        ScreenRequest {
            client: &st.http_client,
            provider: cfg.provider,
            base_url: &cfg.base_url,
            api_key,
            model,
            system_prompt,
            messages,
            hwnd,
            skip_vision: st.is_text_only_model(model),
            note_on_fallback,
            tools,
        },
        on_delta,
    )
    .await?;
    // An answer of the backup tells nothing about this model.
    if reply.used_window_text && reply.usage.model == model {
        st.mark_text_only_model(model);
    }
    Ok((reply.text, reply.usage))
}

const FALLBACK_NOTE: &str = "> 这次读取的是窗口文字\n\n";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_image_unsupported_api_errors() {
        assert!(is_vision_unsupported_error(
            r#"模型接口返回 400 Bad Request: {"error":{"message":"This model does not support image input"}}"#
        ));
        assert!(is_vision_unsupported_error(
            "模型接口返回 422: messages[1].content: invalid type: sequence, expected a string"
        ));
        assert!(is_vision_unsupported_error("模型接口返回 400: 该模型不支持图片输入"));
        assert!(!is_vision_unsupported_error("模型接口返回 401 Unauthorized: invalid api key"));
        assert!(!is_vision_unsupported_error("请求失败: connection refused"));
    }

    #[test]
    fn detects_short_vision_refusals_only() {
        assert!(looks_like_vision_refusal("抱歉，我无法查看图片，请用文字描述一下。"));
        assert!(looks_like_vision_refusal("I'm sorry, but I can't see images in this conversation."));
        assert!(looks_like_vision_refusal("您好像没有提供图片，能再发一次吗？"));
        assert!(!looks_like_vision_refusal("HOOK:发现类型报错\n第 42 行的变量未声明。"));
        let long = format!("{}无法查看图片", "正文".repeat(300));
        assert!(!looks_like_vision_refusal(&long));
    }
}
