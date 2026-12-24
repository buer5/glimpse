//! Selection translation & Fast/Light-tier AI explanation engine.
//! Supports Google Translate (with proxy/direct automatic fallback & short timeout) and
//! seamless Microsoft Edge Translator fallback, plus streaming `light_model` AI translation &
//! explanation recorded into `storage::ledger::source::SELECTION`.

use crate::engine::agent_tools::proxied_client;
use crate::engine::sync_connectors::google::urlencoding;
use crate::llm::provider::{stream_completion, ChatMessageInput};
use crate::state::AppState;
use crate::storage::config::SelectionTranslatePriority;
use crate::storage::ledger::{self, Origin};
use crate::win::crypto::decrypt_secret;
use chrono::Utc;
use reqwest::Client;
use serde::Serialize;
use serde_json::{json, Value};
use std::future::Future;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

const TRANSLATE_TIMEOUT: Duration = Duration::from_millis(3800);
/// Both engines turn away what does not look like a browser.
const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";

#[derive(Debug, Clone, Serialize)]
pub struct TranslateResult {
    pub translated_text: String,
    pub detected_lang: String,
    pub target_lang: String,
    /// `"Google"` | `"Microsoft"` | `"AI 轻量"`
    pub provider: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SelectionAiDelta {
    pub request_id: String,
    pub delta: String,
    pub done: bool,
    pub error: Option<String>,
    pub provider: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TranslateEngineCheck {
    pub google_ok: bool,
    pub google_detail: String,
    pub microsoft_ok: bool,
    pub microsoft_detail: String,
}

fn direct_client(timeout: Duration) -> Client {
    Client::builder()
        .no_proxy()
        .timeout(timeout)
        .user_agent(BROWSER)
        .build()
        .unwrap_or_else(|_| proxied_client(timeout))
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '\u{F900}'..='\u{FAFF}')
}

/// Detects whether input is primarily Chinese and resolves target language cleanly.
/// Pure/majority Chinese -> `"en"`; non-Chinese -> `"zh-CN"`, unless caller explicitly chooses one.
pub fn resolve_target_language(text: &str, requested_target: &str) -> (&'static str, String) {
    let trimmed_req = requested_target.trim();
    let mut cjk_count = 0usize;
    let mut latin_count = 0usize;
    for ch in text.chars() {
        if is_cjk(ch) {
            cjk_count += 1;
        } else if ch.is_ascii_alphabetic() {
            latin_count += 1;
        }
    }
    let predominantly_chinese = cjk_count > 0 && (latin_count == 0 || cjk_count * 2 >= latin_count);
    let source = if predominantly_chinese { "zh-CN" } else { "auto" };
    if !trimmed_req.is_empty() && !trimmed_req.eq_ignore_ascii_case("auto") {
        return (source, trimmed_req.to_string());
    }
    let target = if predominantly_chinese {
        "en".to_string()
    } else {
        "zh-CN".to_string()
    };
    (source, target)
}

pub(crate) fn map_ms_lang(lang: &str) -> &str {
    match lang.trim() {
        "zh-CN" | "zh-cn" | "zh" => "zh-Hans",
        "zh-TW" | "zh-tw" => "zh-Hant",
        other => other,
    }
}

/// `[["译文","en"]]`, or `[[["译","text"],…],null,"en"]` with a part for each sentence.
pub(crate) fn parse_google_response(val: &Value) -> Result<(String, String), String> {
    let outer = val[0].as_array().ok_or_else(|| "Google 翻译返回格式异常".to_string())?;
    let (text, detected) = match outer.first().and_then(Value::as_str) {
        Some(whole) => (whole.to_string(), outer.get(1).unwrap_or(&Value::Null)),
        None => (outer.iter().filter_map(|part| part[0].as_str()).collect(), &val[2]),
    };
    if text.trim().is_empty() {
        return Err("Google 翻译未返回有效译文".to_string());
    }
    Ok((text, detected.as_str().unwrap_or("auto").to_string()))
}

pub(crate) fn parse_microsoft_response(val: &Value) -> Result<(String, String), String> {
    let first = val
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(|| "Microsoft 翻译返回为空".to_string())?;
    let text = first
        .get("translations")
        .and_then(Value::as_array)
        .and_then(|t| t.first())
        .and_then(|o| o.get("text"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Microsoft 翻译未返回有效译文".to_string())?
        .to_string();
    let detected = first
        .get("detectedLanguage")
        .and_then(|d| d.get("language"))
        .and_then(Value::as_str)
        .unwrap_or("auto")
        .to_string();
    Ok((text, detected))
}

async fn send_with_direct_fallback<F, Fut>(mut make_req: F) -> Result<reqwest::Response, String>
where
    F: FnMut(Client) -> Fut,
    Fut: Future<Output = Result<reqwest::Response, reqwest::Error>>,
{
    let proxied = proxied_client(TRANSLATE_TIMEOUT);
    match make_req(proxied).await {
        Ok(resp) if resp.status().is_success() => Ok(resp),
        Ok(resp) => {
            let status = resp.status();
            let direct = direct_client(TRANSLATE_TIMEOUT);
            match make_req(direct).await {
                Ok(r2) if r2.status().is_success() => Ok(r2),
                Ok(r2) => Err(format!("HTTP {}", r2.status())),
                Err(_) => Err(format!("HTTP {status}")),
            }
        }
        Err(first_err) => {
            let direct = direct_client(TRANSLATE_TIMEOUT);
            make_req(direct)
                .await
                .map_err(|_| format!("请求超时或连接失败：{first_err}"))
                .and_then(|r| if r.status().is_success() { Ok(r) } else { Err(format!("HTTP {}", r.status())) })
        }
    }
}

pub async fn translate_google(text: &str, target_lang: &str) -> Result<TranslateResult, String> {
    let (_, resolved_tl) = resolve_target_language(text, target_lang);
    let query = format!("sl=auto&tl={}&q={}", urlencoding(&resolved_tl), urlencoding(text));
    let ask = |url: String| async move {
        let resp = send_with_direct_fallback(|client| {
            let u = url.clone();
            async move { client.get(u).header(reqwest::header::USER_AGENT, BROWSER).send().await }
        })
        .await?;
        let val: Value = resp.json().await.map_err(|e| format!("解析 Google 翻译响应失败：{e}"))?;
        parse_google_response(&val)
    };
    // The second one limits how often an address may ask much earlier.
    let (translated, detected) = match ask(format!("https://clients5.google.com/translate_a/t?client=dict-chrome-ex&{query}")).await {
        Ok(found) => found,
        Err(first) => ask(format!("https://translate.googleapis.com/translate_a/single?client=gtx&dt=t&{query}"))
            .await
            .map_err(|second| format!("{first}；{second}"))?,
    };
    Ok(TranslateResult {
        translated_text: translated,
        detected_lang: detected,
        target_lang: resolved_tl,
        provider: "Google".to_string(),
    })
}

pub async fn translate_microsoft(text: &str, target_lang: &str) -> Result<TranslateResult, String> {
    let (_, resolved_tl) = resolve_target_language(text, target_lang);
    let ms_tl = map_ms_lang(&resolved_tl).to_string();
    let url = format!("https://edge.microsoft.com/translate/translatetext?from=&to={}&isEnterpriseClient=false", urlencoding(&ms_tl));
    let body = json!([text]);
    let resp = send_with_direct_fallback(|client| {
        let u = url.clone();
        let b = body.clone();
        async move { client.post(u).header(reqwest::header::USER_AGENT, BROWSER).json(&b).send().await }
    })
    .await?;
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("解析 Microsoft 翻译响应失败：{e}"))?;
    let (translated, detected) = parse_microsoft_response(&val)?;
    Ok(TranslateResult {
        translated_text: translated,
        detected_lang: detected,
        target_lang: resolved_tl,
        provider: "Microsoft".to_string(),
    })
}

/// Core fallback runner shared between production and offline unit tests.
pub(crate) async fn run_with_fallback<F1, Fut1, F2, Fut2>(
    primary: F1,
    secondary: F2,
) -> Result<TranslateResult, String>
where
    F1: FnOnce() -> Fut1,
    Fut1: Future<Output = Result<TranslateResult, String>>,
    F2: FnOnce() -> Fut2,
    Fut2: Future<Output = Result<TranslateResult, String>>,
{
    match primary().await {
        Ok(res) => Ok(res),
        Err(err1) => match secondary().await {
            Ok(res2) => Ok(res2),
            Err(err2) => Err(format!("翻译引擎均不可用（主引擎：{err1}；备用：{err2}）")),
        },
    }
}

/// Asks both at the same time and takes the first translation there is.
pub(crate) async fn first_to_answer(
    a: impl Future<Output = Result<TranslateResult, String>>,
    b: impl Future<Output = Result<TranslateResult, String>>,
) -> Result<TranslateResult, String> {
    tokio::pin!(a, b);
    let (failed, other) = tokio::select! {
        r = &mut a => match r { Ok(res) => return Ok(res), Err(e) => (e, b.await) },
        r = &mut b => match r { Ok(res) => return Ok(res), Err(e) => (e, a.await) },
    };
    other.map_err(|e| format!("翻译引擎均不可用（{failed}；{e}）"))
}

pub async fn translate_text(
    text: &str,
    target_lang: &str,
    priority: SelectionTranslatePriority,
) -> Result<TranslateResult, String> {
    let clean = text.trim();
    if clean.is_empty() {
        return Err("没有可翻译的文本".into());
    }
    match priority {
        SelectionTranslatePriority::Stable => {
            first_to_answer(translate_google(clean, target_lang), translate_microsoft(clean, target_lang)).await
        }
        SelectionTranslatePriority::GoogleFirst => {
            run_with_fallback(
                || translate_google(clean, target_lang),
                || translate_microsoft(clean, target_lang),
            )
            .await
        }
        SelectionTranslatePriority::MicrosoftFirst => {
            run_with_fallback(
                || translate_microsoft(clean, target_lang),
                || translate_google(clean, target_lang),
            )
            .await
        }
    }
}

pub async fn test_translate_engines() -> TranslateEngineCheck {
    let sample = "Hello, world";
    let (g_res, m_res) = tokio::join!(
        translate_google(sample, "zh-CN"),
        translate_microsoft(sample, "zh-CN")
    );
    TranslateEngineCheck {
        google_ok: g_res.is_ok(),
        google_detail: match g_res {
            Ok(r) => format!("可用 · {}", r.translated_text),
            Err(e) => e,
        },
        microsoft_ok: m_res.is_ok(),
        microsoft_detail: match m_res {
            Ok(r) => format!("可用 · {}", r.translated_text),
            Err(e) => e,
        },
    }
}

fn lang_display_name(code: &str) -> &str {
    match code.trim() {
        "zh-CN" | "zh-Hans" => "简体中文",
        "zh-TW" | "zh-Hant" => "繁体中文",
        "en" => "英文",
        "ja" => "日文",
        "ko" => "韩文",
        "fr" => "法文",
        "de" => "德文",
        other => other,
    }
}

fn translate_prompt(target: &str) -> String {
    format!(
        "你是专业翻译助手。将用户选中的内容准确、自然、流畅地翻译为{}。\
        保持专有名词、代码标识符与原始语境；只输出最终译文，不要加任何前言、解释或引号。",
        lang_display_name(target)
    )
}

/// Translates with the light model, for when neither engine can be reached.
pub async fn translate_light(app: &AppHandle, text: &str, target_lang: &str) -> Result<TranslateResult, String> {
    let st = app.state::<AppState>();
    let (cfg, _, api_key) = crate::commands::resolve_model_and_key(&st)?;
    let (_, target) = resolve_target_language(text, target_lang);
    let message = ChatMessageInput { role: "user".into(), content: text.trim().to_string(), image: None };
    let (translated, usage) = stream_completion(
        &proxied_client(Duration::from_secs(30)),
        cfg.provider,
        &cfg.base_url,
        &api_key,
        &cfg.light_model,
        &translate_prompt(&target),
        &[message],
        |_| {},
    )
    .await?;
    let origin = Origin { source: ledger::source::SELECTION, session_id: None };
    let _ = crate::llm::quota::record_usage(&st.db.lock().unwrap(), &usage, false, origin);
    let translated = translated.trim();
    if translated.is_empty() {
        return Err("模型没有给出译文".into());
    }
    Ok(TranslateResult { translated_text: translated.to_string(), detected_lang: "auto".into(), target_lang: target, provider: "AI 轻量".into() })
}

/// Streams Fast / Light-tier AI translation or explanation back to the `"selection"` popup window
/// and records token & cost usage into `storage::ledger::source::SELECTION`.
pub async fn run_selection_light_ai(
    app: &AppHandle,
    request_id: String,
    mode: &str,
    text: String,
    target_lang: Option<String>,
) -> Result<(), String> {
    let (cfg, client, api_key) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        let cfg = rt.config.clone();
        let key_enc = cfg
            .api_key_encrypted
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "尚未配置模型 API Key，请先在「设置 → 模型与计费」里填写".to_string())?;
        let api_key = decrypt_secret(key_enc)
            .map_err(|e| format!("解密 API Key 失败：{e}"))?;
        let client = proxied_client(Duration::from_secs(60));
        (cfg, client, api_key)
    };

    let model = cfg.light_model.clone();
    let provider_str = format!("{:?}", cfg.provider);

    let (system_prompt, user_prompt) = if mode == "ai_translate" {
        let (_, resolved_tl) = resolve_target_language(&text, target_lang.as_deref().unwrap_or("auto"));
        (translate_prompt(&resolved_tl), text)
    } else {
        (
            "你是桌面划词解释助手。针对用户选中的内容（可能是专业术语、代码片段、报错信息或外语长难句），\
            用简洁清晰的简体中文在 3–6 句话或紧凑要点内讲明含义、关键点与典型用法，避免空话。"
                .to_string(),
            format!("请解释下面选中的内容：\n\n{text}"),
        )
    };

    let messages = vec![ChatMessageInput {
        role: "user".into(),
        content: user_prompt,
        image: None,
    }];

    let app_stream = app.clone();
    let req_stream = request_id.clone();
    let result = stream_completion(
        &client,
        cfg.provider,
        &cfg.base_url,
        &api_key,
        &model,
        &system_prompt,
        &messages,
        |delta| {
            let _ = app_stream.emit(
                "glimpse://selection-ai-delta",
                SelectionAiDelta {
                    request_id: req_stream.clone(),
                    delta: delta.to_string(),
                    done: false,
                    error: None,
                    provider: "AI 轻量".into(),
                },
            );
        },
    )
    .await;

    match result {
        Ok((_full, mut usage)) => {
            if usage.model.is_empty() {
                usage.model = model;
            }
            if usage.provider.is_empty() {
                usage.provider = provider_str;
            }
            {
                let st = app.state::<AppState>();
                let conn = st.db.lock().unwrap();
                let _ = ledger::record(
                    &conn,
                    Utc::now().timestamp(),
                    Origin {
                        source: ledger::source::SELECTION,
                        session_id: None,
                    },
                    &usage,
                );
            }
            let _ = app.emit(
                "glimpse://selection-ai-delta",
                SelectionAiDelta {
                    request_id,
                    delta: String::new(),
                    done: true,
                    error: None,
                    provider: "AI 轻量".into(),
                },
            );
            Ok(())
        }
        Err(err) => {
            let _ = app.emit(
                "glimpse://selection-ai-delta",
                SelectionAiDelta {
                    request_id,
                    delta: String::new(),
                    done: true,
                    error: Some(err.clone()),
                    provider: "AI 轻量".into(),
                },
            );
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_zh_and_en_targets_automatically() {
        assert_eq!(resolve_target_language("异步状态机与事件总线", "auto"), ("zh-CN", "en".into()));
        assert_eq!(resolve_target_language("zero-copy buffer allocation", "auto"), ("auto", "zh-CN".into()));
        assert_eq!(resolve_target_language("hello", "ja"), ("auto", "ja".into()));
    }

    #[test]
    fn parses_google_and_microsoft_payloads() {
        let g = json!([[["你好，", "Hello, ", null, null], ["世界", "world", null, null]], null, "en"]);
        let (gt, gl) = parse_google_response(&g).unwrap();
        assert_eq!(gt, "你好，世界");
        assert_eq!(gl, "en");
        let whole = json!([["你好世界。\n第二行", "en"]]);
        assert_eq!(parse_google_response(&whole).unwrap(), ("你好世界。\n第二行".into(), "en".into()));
        assert!(parse_google_response(&json!({"error": 429})).is_err());

        let m = json!([{
            "detectedLanguage": { "language": "en", "score": 1.0 },
            "translations": [{ "text": "你好世界", "to": "zh-Hans" }]
        }]);
        let (mt, ml) = parse_microsoft_response(&m).unwrap();
        assert_eq!(mt, "你好世界");
        assert_eq!(ml, "en");
    }

    #[tokio::test]
    #[ignore = "asks Google and Microsoft"]
    async fn both_engines_answer() {
        let check = test_translate_engines().await;
        assert!(check.google_ok && check.microsoft_ok, "{check:?}");
        let lines = translate_microsoft("你好\n世界", "auto").await.unwrap().translated_text;
        assert_eq!(lines.lines().count(), 2, "{lines}");
    }

    #[tokio::test]
    async fn the_first_translation_wins_and_a_failure_waits_for_the_other() {
        let answer = |provider: &str, ms: u64| {
            let provider = provider.to_string();
            async move {
                tokio::time::sleep(Duration::from_millis(ms)).await;
                Ok::<_, String>(TranslateResult { translated_text: "好".into(), detected_lang: "en".into(), target_lang: "zh-CN".into(), provider })
            }
        };
        assert_eq!(first_to_answer(answer("Google", 300), answer("Microsoft", 5)).await.unwrap().provider, "Microsoft");
        assert_eq!(first_to_answer(async { Err("超时".into()) }, answer("Microsoft", 20)).await.unwrap().provider, "Microsoft");
        let none = first_to_answer(async { Err("甲".into()) }, async { Err("乙".into()) }).await.unwrap_err();
        assert!(none.contains('甲') && none.contains('乙'));
    }

    #[tokio::test]
    async fn falls_back_from_google_failure_to_microsoft() {
        let res = run_with_fallback(
            || async { Err("Google 请求超时".to_string()) },
            || async {
                Ok(TranslateResult {
                    translated_text: "全局划词菜单".into(),
                    detected_lang: "en".into(),
                    target_lang: "zh-CN".into(),
                    provider: "Microsoft".into(),
                })
            },
        )
        .await
        .unwrap();
        assert_eq!(res.provider, "Microsoft");
        assert_eq!(res.translated_text, "全局划词菜单");
    }
}
