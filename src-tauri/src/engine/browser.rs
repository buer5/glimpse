//! The built-in browser: a web page shown beside the conversation in the big window, opened for
//! links and worked by the agent's `Browser` tool (open, read, click, type), with the user able to
//! take over at any moment.

use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Rect, Url, Webview, WebviewUrl};

pub const LABEL: &str = "browser";
const EVENT: &str = "glimpse://browser";
const LOAD_WAIT: Duration = Duration::from_secs(15);
const EVAL_WAIT: Duration = Duration::from_secs(10);
const PAGE_TEXT_CHARS: usize = 12_000;

/// What the browser panel shows.
#[derive(Debug, Clone, Default, Serialize)]
pub struct BrowserState {
    pub url: String,
    pub title: String,
    pub loading: bool,
    /// The panel should be open: something was opened in it since the user last closed it.
    pub open: bool,
    /// An agent has been working the page lately.
    pub agent: bool,
    /// The user has taken over; the agent waits.
    pub paused: bool,
}

static STATE: Mutex<Option<BrowserState>> = Mutex::new(None);
/// Where the panel's page area is in the big window, in logical pixels, and whether it shows.
static BOUNDS: Mutex<Option<(f64, f64, f64, f64, bool)>> = Mutex::new(None);
/// What the numbered elements of the last `read` were, for the approval card of a click.
static LABELS: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);
static PAUSED: AtomicBool = AtomicBool::new(false);
/// Counts the agent's uses of the page; the agent counts as at work until a while after the last.
static AGENT_USES: AtomicU64 = AtomicU64::new(0);
const AGENT_LINGER: Duration = Duration::from_secs(45);

pub fn state() -> BrowserState {
    let mut s = STATE.lock().unwrap().clone().unwrap_or_default();
    s.paused = PAUSED.load(Ordering::SeqCst);
    s
}

/// The state for a big window that is just starting: a page that went with an earlier window
/// is gone.
pub fn current(app: &AppHandle) -> BrowserState {
    if app.get_webview(LABEL).is_none() {
        *STATE.lock().unwrap() = None;
    }
    state()
}

fn update(app: &AppHandle, f: impl FnOnce(&mut BrowserState)) {
    {
        let mut guard = STATE.lock().unwrap();
        f(guard.get_or_insert_with(BrowserState::default));
    }
    let _ = app.emit(EVENT, state());
}

/// What a numbered element of the last read page is, as shown on an approval card.
pub fn label_of(r: u32) -> Option<String> {
    LABELS.lock().unwrap().as_ref()?.get(&r).cloned()
}

/// `https://` is added to a bare address; anything but http(s) is refused.
pub fn parse_url(raw: &str) -> Result<Url, String> {
    let raw = raw.trim();
    let full = if raw.contains("://") { raw.to_string() } else { format!("https://{raw}") };
    let url = Url::parse(&full).map_err(|_| format!("不是有效的网址：{raw}"))?;
    match url.scheme() {
        "http" | "https" => Ok(url),
        other => Err(format!("内置浏览器只打开 http / https 网址，不打开 {other}:")),
    }
}

/// The page under the panel's area, made the first time it is needed in a big window that is
/// shown (built if needed). Never on the main thread: making a webview waits for it.
async fn ensure(app: &AppHandle) -> Result<Webview, String> {
    update(app, |s| s.open = true);
    crate::win::window_coordinator::open_workspace(app)?;
    if let Some(wv) = app.get_webview(LABEL) {
        return Ok(wv);
    }
    let window = app.get_window(crate::win::window_coordinator::LABEL).ok_or("大窗口没有打开")?;
    let (x, y, w, h) = match *BOUNDS.lock().unwrap() {
        Some((x, y, w, h, _)) if w > 0.0 && h > 0.0 => (x, y, w, h),
        // Until the panel says where it is: the right part of the window.
        _ => {
            let size = window.inner_size().map_err(|e| e.to_string())?.to_logical::<f64>(window.scale_factor().unwrap_or(1.0));
            (size.width * 0.55, 56.0, size.width * 0.45, (size.height - 56.0).max(100.0))
        }
    };
    let events = app.clone();
    let titles = app.clone();
    let follower = app.clone();
    let builder = WebviewBuilder::new(LABEL, WebviewUrl::External(Url::parse("about:blank").map_err(|e| e.to_string())?))
        .on_page_load(move |_, payload| {
            let url = payload.url().to_string();
            let loading = matches!(payload.event(), PageLoadEvent::Started);
            update(&events, |s| {
                s.url = url;
                s.loading = loading;
            });
        })
        .on_document_title_changed(move |_, title| update(&titles, |s| s.title = title))
        // Links that would open a window open in this page instead, once the handler has returned.
        .on_new_window(move |url, _| {
            let app = follower.clone();
            tauri::async_runtime::spawn(async move {
                if let (Some(wv), "http" | "https") = (app.get_webview(LABEL), url.scheme()) {
                    let _ = wv.navigate(url);
                }
            });
            NewWindowResponse::Deny
        })
        .on_navigation(|url| matches!(url.scheme(), "http" | "https" | "about" | "data" | "blob"));
    let wv = tauri::async_runtime::spawn_blocking(move || window.add_child(builder, LogicalPosition::new(x, y), LogicalSize::new(w, h)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("打开内置浏览器失败：{e}"))?;
    if BOUNDS.lock().unwrap().is_some_and(|b| !b.4) {
        let _ = wv.hide();
    }
    Ok(wv)
}

/// Opens `url` in the panel, bringing up the big window.
pub async fn open(app: &AppHandle, url: &str) -> Result<(), String> {
    let url = parse_url(url)?;
    let wv = ensure(app).await?;
    update(app, |s| {
        s.url = url.to_string();
        s.loading = true;
    });
    wv.navigate(url).map_err(|e| e.to_string())
}

/// `open` for a caller that cannot wait (a sync command).
pub fn open_later(app: &AppHandle, url: &str) -> Result<(), String> {
    parse_url(url)?;
    let (app, url) = (app.clone(), url.to_string());
    tauri::async_runtime::spawn(async move {
        if let Err(e) = open(&app, &url).await {
            crate::storage::logs::agent_log("browser", &format!("open: {e}"));
        }
    });
    Ok(())
}

/// Where the panel's page area is; `visible: false` hides the page (panel closed, another module,
/// a dialog over it).
pub fn set_bounds(app: &AppHandle, x: f64, y: f64, width: f64, height: f64, visible: bool) -> Result<(), String> {
    *BOUNDS.lock().unwrap() = Some((x, y, width, height, visible));
    let Some(wv) = app.get_webview(LABEL) else { return Ok(()) };
    if visible && width > 0.0 && height > 0.0 {
        wv.set_bounds(Rect { position: LogicalPosition::new(x, y).into(), size: LogicalSize::new(width, height).into() })
            .map_err(|e| e.to_string())?;
        wv.show().map_err(|e| e.to_string())
    } else {
        wv.hide().map_err(|e| e.to_string())
    }
}

/// The user closed the panel: it stays closed until something is opened in it again.
pub fn close_panel(app: &AppHandle) {
    update(app, |s| s.open = false);
}

pub fn navigate(app: &AppHandle, action: &str) -> Result<(), String> {
    let wv = app.get_webview(LABEL).ok_or("浏览器还没有打开")?;
    match action {
        "back" => wv.eval("history.back()"),
        "forward" => wv.eval("history.forward()"),
        "reload" => wv.reload(),
        other => return Err(format!("不认识的操作：{other}")),
    }
    .map_err(|e| e.to_string())
}

/// The user takes the page over (`true`) or hands it back.
pub fn set_paused(app: &AppHandle, paused: bool) {
    PAUSED.store(paused, Ordering::SeqCst);
    update(app, |_| {});
}

/// Runs `body` (a function body that returns a JSON-able value) in the page.
async fn eval(wv: &Webview, body: &str) -> Result<Value, String> {
    let js = format!("(() => {{ try {{ {body} }} catch (e) {{ return {{ error: String(e) }}; }} }})()");
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let tx = Mutex::new(Some(tx));
    wv.eval_with_callback(js, move |out| {
        if let Some(tx) = tx.lock().unwrap().take() {
            let _ = tx.send(out);
        }
    })
    .map_err(|e| e.to_string())?;
    let out = tokio::time::timeout(EVAL_WAIT, rx).await.map_err(|_| "页面没有响应".to_string())?.map_err(|_| "页面没有响应".to_string())?;
    let value: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
    match value["error"].as_str() {
        Some(e) => Err(format!("页面脚本出错：{e}")),
        None => Ok(value),
    }
}

async fn wait_loaded() {
    let start = std::time::Instant::now();
    tokio::time::sleep(Duration::from_millis(400)).await;
    while state().loading && start.elapsed() < LOAD_WAIT {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Numbers the elements one can click or type into, outlines them briefly for the user, and
/// returns the page's text with that list.
const READ_JS: &str = r#"
const visible = (el) => { const r = el.getBoundingClientRect(); const s = getComputedStyle(el); return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none'; };
document.querySelectorAll('[data-glimpse-ref]').forEach((e) => e.removeAttribute('data-glimpse-ref'));
const pick = 'a[href],button,input:not([type=hidden]),textarea,select,summary,[role=button],[role=link],[role=tab],[role=menuitem],[role=checkbox],[role=option],[contenteditable=true],[onclick]';
const items = [];
let n = 0;
for (const el of document.querySelectorAll(pick)) {
  if (n >= 200 || !visible(el)) continue;
  n += 1;
  el.setAttribute('data-glimpse-ref', String(n));
  const tag = el.tagName.toLowerCase();
  const type = (el.getAttribute('type') || '').toLowerCase();
  const role = el.getAttribute('role') || '';
  const kind = tag === 'a' || role === 'link' ? '链接'
    : tag === 'select' ? '下拉框'
    : tag === 'textarea' || el.isContentEditable ? '文本框'
    : tag === 'input' && ['checkbox', 'radio'].includes(type) ? '勾选框'
    : tag === 'input' && !['submit', 'button', 'reset', 'image'].includes(type) ? '输入框'
    : '按钮';
  const text = (el.innerText || el.value || el.getAttribute('aria-label') || el.getAttribute('placeholder') || el.getAttribute('title') || el.getAttribute('name') || el.getAttribute('alt') || '').replace(/\s+/g, ' ').trim().slice(0, 80);
  const item = { ref: n, kind, text };
  if (tag === 'a' && el.href) item.href = el.href.slice(0, 160);
  if (kind === '输入框' || kind === '文本框') {
    item.value = type === 'password' ? (el.value ? '已填' : '') : String(el.value || '').slice(0, 60);
    if (el.getAttribute('placeholder')) item.hint = el.getAttribute('placeholder').slice(0, 40);
  }
  if (kind === '勾选框') item.checked = el.checked;
  if (kind === '下拉框') item.value = el.options[el.selectedIndex] ? el.options[el.selectedIndex].text : '';
  items.push(item);
}
const body = document.body ? document.body.innerText : '';
return {
  url: location.href,
  title: document.title,
  text: body.replace(/\n{3,}/g, '\n\n'),
  items,
  scrolled: Math.round(scrollY),
  height: Math.round(document.documentElement.scrollHeight),
  viewport: Math.round(innerHeight),
};
"#;

/// Brings element `ref` into view with a short outline, so the user sees what the agent touches.
fn find_js(r: u32) -> String {
    format!(
        r#"const el = document.querySelector('[data-glimpse-ref="{r}"]');
if (!el) return {{ error: '页面上没有编号 {r} 的元素了，先重新 read' }};
el.scrollIntoView({{ block: 'center', inline: 'nearest' }});
const old = el.style.outline;
el.style.outline = '2px solid #2563EB';
setTimeout(() => {{ el.style.outline = old; }}, 900);"#
    )
}

fn click_js(r: u32) -> String {
    format!("{}\nel.focus(); el.click(); return {{ ok: true }};", find_js(r))
}

fn type_js(r: u32, text: &str, submit: bool) -> String {
    let text = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"{find}
const text = {text};
const tag = el.tagName.toLowerCase();
el.focus();
if (tag === 'select') {{
  const opt = [...el.options].find((o) => o.text.trim() === text.trim() || o.value === text) || [...el.options].find((o) => o.text.includes(text));
  if (!opt) return {{ error: '下拉框里没有「' + text + '」，可选：' + [...el.options].map((o) => o.text.trim()).join(' / ') }};
  el.value = opt.value;
}} else if (el.isContentEditable) {{
  document.execCommand('selectAll', false);
  document.execCommand('insertText', false, text);
}} else {{
  const proto = tag === 'textarea' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, text);
}}
el.dispatchEvent(new Event('input', {{ bubbles: true }}));
el.dispatchEvent(new Event('change', {{ bubbles: true }}));
if ({submit}) {{
  for (const type of ['keydown', 'keypress', 'keyup']) el.dispatchEvent(new KeyboardEvent(type, {{ key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }}));
  if (el.form) el.form.requestSubmit ? el.form.requestSubmit() : el.form.submit();
}}
return {{ ok: true }};"#,
        find = find_js(r)
    )
}

fn page_list(v: &Value) -> (String, HashMap<u32, String>) {
    let mut labels = HashMap::new();
    let mut lines = Vec::new();
    for item in v["items"].as_array().into_iter().flatten() {
        let r = item["ref"].as_u64().unwrap_or(0) as u32;
        let kind = item["kind"].as_str().unwrap_or("");
        let text = item["text"].as_str().unwrap_or("");
        let mut line = format!("[{r}] {kind}「{text}」");
        if let Some(hint) = item["hint"].as_str().filter(|h| *h != text) {
            line.push_str(&format!(" 提示：{hint}"));
        }
        if let Some(value) = item["value"].as_str().filter(|v| !v.is_empty()) {
            line.push_str(&format!(" 当前：{value}"));
        }
        if let Some(checked) = item["checked"].as_bool() {
            line.push_str(if checked { " 已勾选" } else { " 未勾选" });
        }
        if let Some(href) = item["href"].as_str() {
            line.push_str(&format!(" → {href}"));
        }
        labels.insert(r, format!("{kind}「{text}」"));
        lines.push(line);
    }
    (lines.join("\n"), labels)
}

/// The page as the agent sees it: where it is, its text, and the numbered elements.
async fn read(wv: &Webview) -> Result<String, String> {
    let v = eval(wv, READ_JS).await?;
    let (list, labels) = page_list(&v);
    *LABELS.lock().unwrap() = Some(labels);
    let text: String = v["text"].as_str().unwrap_or("").chars().take(PAGE_TEXT_CHARS).collect();
    let (scrolled, height, viewport) = (v["scrolled"].as_i64().unwrap_or(0), v["height"].as_i64().unwrap_or(0), v["viewport"].as_i64().unwrap_or(0));
    let more = if scrolled + viewport + 8 < height { "，下面还有内容（scroll 往下看）" } else { "" };
    Ok(format!(
        "{}\n{}\n位置：{scrolled}/{height}{more}\n\n正文：\n{text}\n\n可操作的元素（click / type 用编号）：\n{}",
        v["title"].as_str().unwrap_or(""),
        v["url"].as_str().unwrap_or(""),
        if list.is_empty() { "（没有）".to_string() } else { list }
    ))
}

fn after(action: &str) -> String {
    let s = state();
    format!("{action}。现在的页面：{} {}（需要的话 read 看看结果）", s.title, s.url)
}

/// The agent's `Browser` tool.
pub async fn tool(app: &AppHandle, call: &crate::engine::assistant::Call) -> Result<String, String> {
    if PAUSED.load(Ordering::SeqCst) {
        return Err("用户正在操作浏览器，先别动页面：等用户交还，或者在回复里问用户要做什么".into());
    }
    let action = call.action().to_string();
    let wv = match action.as_str() {
        "open" => {
            open(app, call.str("url").unwrap_or("")).await?;
            app.get_webview(LABEL).ok_or("浏览器没有打开")?
        }
        _ => app.get_webview(LABEL).ok_or("浏览器还没有打开网页，先用 open")?,
    };
    let use_no = AGENT_USES.fetch_add(1, Ordering::SeqCst) + 1;
    update(app, |s| s.agent = true);
    let out = run_action(&wv, &action, call).await;
    // Between steps the agent is still at it, so the take-over bar stays until it has been idle.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(AGENT_LINGER).await;
        if AGENT_USES.load(Ordering::SeqCst) == use_no {
            update(&app, |s| s.agent = false);
        }
    });
    out
}

async fn run_action(wv: &Webview, action: &str, call: &crate::engine::assistant::Call) -> Result<String, String> {
    let r = call.args["ref"].as_u64().unwrap_or(0) as u32;
    match action {
        "open" => {
            wait_loaded().await;
            read(wv).await
        }
        "read" => read(wv).await,
        "click" => {
            let what = label_of(r).unwrap_or_else(|| format!("[{r}]"));
            eval(wv, &click_js(r)).await?;
            wait_loaded().await;
            Ok(after(&format!("已点击{what}")))
        }
        "type" => {
            let what = label_of(r).unwrap_or_else(|| format!("[{r}]"));
            let submit = call.args["submit"].as_bool().unwrap_or(false);
            eval(wv, &type_js(r, call.str("text").unwrap_or(""), submit)).await?;
            if submit {
                wait_loaded().await;
            }
            Ok(after(&format!("已在{what}里填好{}", if submit { "并提交" } else { "" })))
        }
        "scroll" => {
            let up = call.str("direction") == Some("up");
            eval(wv, &format!("window.scrollBy(0, {}innerHeight * 0.8); return {{ ok: true }};", if up { "-" } else { "" })).await?;
            tokio::time::sleep(Duration::from_millis(300)).await;
            read(wv).await
        }
        "back" => {
            eval(wv, "history.back(); return { ok: true };").await?;
            wait_loaded().await;
            read(wv).await
        }
        other => Err(format!("Browser 没有 {other} 这个操作")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn addresses_get_a_scheme_and_only_the_web_opens() {
        assert_eq!(parse_url("example.com/a").unwrap().as_str(), "https://example.com/a");
        assert_eq!(parse_url("http://x.cn").unwrap().scheme(), "http");
        assert!(parse_url("file:///c:/x").is_err());
        assert!(parse_url("javascript:alert(1)").is_err());
    }

    #[test]
    fn the_page_list_numbers_what_can_be_used() {
        let v = json!({ "items": [
            { "ref": 1, "kind": "输入框", "text": "", "hint": "搜索", "value": "" },
            { "ref": 2, "kind": "按钮", "text": "搜索" },
            { "ref": 3, "kind": "勾选框", "text": "记住我", "checked": true },
            { "ref": 4, "kind": "链接", "text": "帮助", "href": "https://x.cn/help" }
        ]});
        let (list, labels) = page_list(&v);
        assert_eq!(
            list,
            "[1] 输入框「」 提示：搜索\n[2] 按钮「搜索」\n[3] 勾选框「记住我」 已勾选\n[4] 链接「帮助」 → https://x.cn/help"
        );
        assert_eq!(labels[&2], "按钮「搜索」");
    }

    #[test]
    fn typed_text_is_quoted_for_the_page() {
        let js = type_js(3, "a\"b'</script>", true);
        assert!(js.contains(r#"const text = "a\"b'</script>";"#));
        assert!(js.contains("if (true)"));
    }
}
