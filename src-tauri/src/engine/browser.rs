//! The built-in browser: multi-tab web pages (isolated user & agent tabs) shown beside the
//! conversation in the big window, with a dedicated persistent profile (`~/.glimpse/browser-profile`),
//! project-folder downloads recorded as Artifacts, page/selection clipping to Knowledge Base or
//! Life Notes, and the agent's `Browser` tool (open, read, click, type, scroll, back, find, wait,
//! screenshot, tabs).

use base64::Engine as _;
use chrono::{Local, Utc};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Rect, Url, Webview, WebviewUrl};

const EVENT: &str = "glimpse://browser";
/// The user opened an address: the big window turns to the browser, whichever page it is on.
const SHOW: &str = "glimpse://browser-show";
const LOAD_WAIT: Duration = Duration::from_secs(15);
const EVAL_WAIT: Duration = Duration::from_secs(10);
const PAGE_TEXT_CHARS: usize = 12_000;
const CLIP_TEXT_CHARS: usize = 60_000;
const MAX_TABS: usize = 12;

/// One tab in the built-in browser.
#[derive(Debug, Clone, Serialize)]
pub struct BrowserTab {
    pub id: String,
    pub url: String,
    pub title: String,
    pub loading: bool,
    /// `"user"` or `"agent"` — keeps user browsing and agent browsing in separate tabs.
    pub owner: String,
}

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
    /// Currently visible tab id.
    pub active_tab: Option<String>,
    /// The tab currently owned/used by the agent, if any.
    pub agent_tab: Option<String>,
    /// Latest completed download notice (filename · destination), for UI feedback.
    pub last_download: Option<String>,
    /// All open tabs in display order.
    pub tabs: Vec<BrowserTab>,
}

impl BrowserState {
    /// Title and address of the page the agent works on: its own tab, else the one in view.
    pub fn agent_page(&self) -> (&str, &str) {
        let tab = self.agent_tab.as_deref().and_then(|id| self.tabs.iter().find(|t| t.id == id));
        tab.map(|t| (t.title.as_str(), t.url.as_str())).unwrap_or((&self.title, &self.url))
    }
}

/// Extracted text from the active browser tab, used to send to chat or clip.
#[derive(Debug, Clone, Serialize)]
pub struct BrowserPageClip {
    pub url: String,
    pub title: String,
    pub text: String,
    pub selection: String,
}

#[derive(Debug, Default)]
struct InnerState {
    open: bool,
    agent: bool,
    active_tab: Option<String>,
    agent_tab: Option<String>,
    last_download: Option<String>,
    tabs: Vec<BrowserTab>,
}

impl InnerState {
    fn snapshot(&self) -> BrowserState {
        let active = self
            .active_tab
            .as_deref()
            .and_then(|id| self.tabs.iter().find(|t| t.id == id))
            .or_else(|| self.tabs.first());
        BrowserState {
            url: active.map(|t| t.url.clone()).unwrap_or_default(),
            title: active.map(|t| t.title.clone()).unwrap_or_default(),
            loading: active.is_some_and(|t| t.loading),
            open: self.open,
            agent: self.agent,
            paused: PAUSED.load(Ordering::SeqCst),
            active_tab: active.map(|t| t.id.clone()),
            agent_tab: self.agent_tab.clone().filter(|id| self.tabs.iter().any(|t| &t.id == id)),
            last_download: self.last_download.clone(),
            tabs: self.tabs.clone(),
        }
    }
}

static STATE: Mutex<Option<InnerState>> = Mutex::new(None);
/// Where the panel's page area is in the big window, in logical pixels, and whether it shows.
static BOUNDS: Mutex<Option<(f64, f64, f64, f64, bool)>> = Mutex::new(None);
/// Active conversation in the big window, used to direct browser downloads to its Project folder.
static ACTIVE_SESSION: Mutex<Option<String>> = Mutex::new(None);
/// What the numbered elements of the last `read` were, for the approval card of a click.
static LABELS: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);
static PAUSED: AtomicBool = AtomicBool::new(false);
/// Counts the agent's uses of the page; the agent counts as at work until a while after the last.
static AGENT_USES: AtomicU64 = AtomicU64::new(0);
static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(1);
const AGENT_LINGER: Duration = Duration::from_secs(45);

fn webview_label(tab_id: &str) -> String {
    format!("browser-{tab_id}")
}

/// Dedicated profile directory for the built-in browser so website logins persist across restarts
/// without touching any system browser profile.
pub fn profile_dir() -> PathBuf {
    let dir = crate::storage::config::app_data_dir().join("browser-profile");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn set_context(session_id: Option<String>) {
    *ACTIVE_SESSION.lock().unwrap() = session_id.filter(|s| !s.trim().is_empty());
}

pub fn state() -> BrowserState {
    let guard = STATE.lock().unwrap();
    match guard.as_ref() {
        Some(inner) => inner.snapshot(),
        None => BrowserState { paused: PAUSED.load(Ordering::SeqCst), ..Default::default() },
    }
}

fn update(app: &AppHandle, f: impl FnOnce(&mut InnerState)) {
    let snap = {
        let mut guard = STATE.lock().unwrap();
        let inner = guard.get_or_insert_with(InnerState::default);
        f(inner);
        inner.snapshot()
    };
    let _ = app.emit(EVENT, snap);
}

/// The big window was destroyed, and every page with it: nothing is open, nobody holds a page, and
/// the next window has yet to say where its page area is.
pub fn forget_pages() {
    *STATE.lock().unwrap() = None;
    *BOUNDS.lock().unwrap() = None;
    PAUSED.store(false, Ordering::SeqCst);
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

/// Hides every child browser webview immediately (used when hiding the workspace window or closing
/// the panel so no native WebView2 ghost frame remains).
pub fn hide_all(app: &AppHandle) {
    let ids: Vec<String> = {
        let guard = STATE.lock().unwrap();
        guard.as_ref().map(|s| s.tabs.iter().map(|t| t.id.clone()).collect()).unwrap_or_default()
    };
    for id in ids {
        if let Some(wv) = app.get_webview(&webview_label(&id)) {
            let _ = wv.hide();
        }
    }
}

/// Re-applies bounds clamped to the workspace window's current logical inner size (guards against
/// multi-monitor DPI scale shifts and resize overshoot).
pub fn sync_bounds(app: &AppHandle) {
    sync_visibility(app);
}

/// Applies current bounds so ONLY the active tab's webview is visible (when `open && visible`
/// and the active tab has a loaded URL), clamped to window logical bounds; hides all other tabs.
fn sync_visibility(app: &AppHandle) {
    let (panel_open, active_id, active_has_url, all_ids) = {
        let guard = STATE.lock().unwrap();
        match guard.as_ref() {
            Some(inner) => {
                let active_has_url = inner
                    .active_tab
                    .as_deref()
                    .and_then(|id| inner.tabs.iter().find(|t| t.id == id))
                    .is_some_and(|t| !t.url.is_empty());
                (
                    inner.open,
                    inner.active_tab.clone(),
                    active_has_url,
                    inner.tabs.iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
                )
            }
            None => (false, None, false, Vec::new()),
        }
    };
    let bounds = *BOUNDS.lock().unwrap();
    let win_logical = app.get_window(crate::win::window_coordinator::LABEL).and_then(|w| {
        if !w.is_visible().unwrap_or(false) {
            return None;
        }
        let scale = w.scale_factor().unwrap_or(1.0);
        w.inner_size().ok().map(|s| (s.to_logical::<f64>(scale), scale))
    });

    for id in all_ids {
        let Some(wv) = app.get_webview(&webview_label(&id)) else { continue };
        let is_active = active_id.as_deref() == Some(id.as_str());
        if panel_open && is_active && active_has_url {
            if let (Some((x, y, w, h, visible)), Some((ws, scale))) = (bounds, win_logical) {
                if visible && w > 0.0 && h > 0.0 {
                    let cx = x.clamp(0.0, (ws.width - 1.0).max(0.0));
                    let cy = y.clamp(0.0, (ws.height - 1.0).max(0.0));
                    let cw = w.min((ws.width - cx).max(0.0));
                    let ch = h.min((ws.height - cy).max(0.0));
                    if cw >= 16.0 && ch >= 16.0 {
                        let _ = wv.set_bounds(Rect {
                            position: LogicalPosition::new(cx, cy).into(),
                            size: LogicalSize::new(cw, ch).into(),
                        });
                        #[cfg(windows)]
                        round_corners(&wv, cw, ch, scale);
                        let _ = wv.show();
                        continue;
                    }
                }
            }
        }
        let _ = wv.hide();
    }
}

/// Corner radius of the page: the panel's 20px less the 8px between the two.
#[cfg(windows)]
const PAGE_CORNER: f64 = 12.0;

/// The page is a child window lying over the panel, so its corners have to be cut from the window itself.
#[cfg(windows)]
fn round_corners(wv: &Webview, width: f64, height: f64, scale: f64) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    let px = |v: f64| (v * scale).round() as i32;
    let (w, h, d) = (px(width), px(height), px(PAGE_CORNER * 2.0));
    let _ = wv.with_webview(move |page| unsafe {
        let mut host = Default::default();
        if page.controller().ParentWindow(&mut host).is_ok() {
            // The window owns the region from here on.
            SetWindowRgn(HWND(host.0), CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d), true);
        }
    });
}

/// Resolves where a browser download should land: active conversation's Project folder, falling
/// back to `<agent_workspace>/downloads`.
fn download_target_dir(app: &AppHandle) -> PathBuf {
    let st = app.state::<crate::state::AppState>();
    let active_sid = ACTIVE_SESSION.lock().unwrap().clone();
    if let Some(sid) = active_sid {
        if let Ok(Some(ws)) = crate::storage::projects::workspace_of(&st.db.lock().unwrap(), &sid) {
            let p = PathBuf::from(ws.trim());
            if !p.as_os_str().is_empty() && std::fs::create_dir_all(&p).is_ok() {
                return p;
            }
        }
    }
    let ws = st.runtime.lock().unwrap().config.agent_workspace.trim().to_string();
    let fallback = if ws.is_empty() {
        crate::storage::config::app_data_dir().join("downloads")
    } else {
        PathBuf::from(ws).join("downloads")
    };
    let _ = std::fs::create_dir_all(&fallback);
    fallback
}

fn unique_download_path(dir: &std::path::Path, original: &std::path::Path) -> PathBuf {
    let raw_name = original.file_name().and_then(|n| n.to_str()).unwrap_or("download.bin");
    let candidate = dir.join(raw_name);
    if !candidate.exists() {
        return candidate;
    }
    let stem = original.file_stem().and_then(|s| s.to_str()).unwrap_or("download");
    let ext = original.extension().and_then(|e| e.to_str());
    for i in 1..=999 {
        let name = match ext {
            Some(ext) => format!("{stem} ({i}).{ext}"),
            None => format!("{stem} ({i})"),
        };
        let next = dir.join(name);
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{stem}-{}", Local::now().format("%H%M%S")))
}

/// Ensures a child webview exists for `tab_id` inside the big window. Never on the main thread.
fn ensure_tab_webview<'a>(
    app: &'a AppHandle,
    tab_id: &'a str,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Webview, String>> + Send + 'a>> {
    Box::pin(async move {
        update(app, |s| s.open = true);
        crate::win::window_coordinator::open_workspace(app)?;
        let label = webview_label(tab_id);
        if let Some(wv) = app.get_webview(&label) {
            return Ok(wv);
        }
        let window = app.get_window(crate::win::window_coordinator::LABEL).ok_or("大窗口没有打开")?;
        // Let go of the lock before asking for the window's size: that waits for the main thread,
        // which takes the same lock when the window it is just showing changes size.
        let bounds = *BOUNDS.lock().unwrap();
        let (w, h) = match bounds {
            Some((_, _, w, h, _)) if w > 0.0 && h > 0.0 => (w, h),
            _ => {
                let size = window.inner_size().map_err(|e| e.to_string())?.to_logical::<f64>(window.scale_factor().unwrap_or(1.0));
                (size.width * 0.45, (size.height - 88.0).max(100.0))
            }
        };
        let tid_load = tab_id.to_string();
        let tid_title = tab_id.to_string();
        let tid_new = tab_id.to_string();
        let events = app.clone();
        let titles = app.clone();
        let follower = app.clone();
        let downloader = app.clone();
        let builder = WebviewBuilder::new(&label, WebviewUrl::External(Url::parse("about:blank").map_err(|e| e.to_string())?))
            .data_directory(profile_dir())
            .on_page_load(move |_, payload| {
                let url = payload.url().to_string();
                if url == "about:blank" {
                    return;
                }
                let loading = matches!(payload.event(), PageLoadEvent::Started);
                update(&events, |s| {
                    if let Some(tab) = s.tabs.iter_mut().find(|t| t.id == tid_load) {
                        tab.url = url;
                        tab.loading = loading;
                    }
                });
            })
            .on_document_title_changed(move |_, title| {
                update(&titles, |s| {
                    if let Some(tab) = s.tabs.iter_mut().find(|t| t.id == tid_title) {
                        tab.title = title;
                    }
                });
            })
            // Links that would open a new window open in a new tab with the same owner.
            .on_new_window(move |url, _| {
                let app = follower.clone();
                if matches!(url.scheme(), "http" | "https") {
                    let target = url.to_string();
                    let owner = {
                        let guard = STATE.lock().unwrap();
                        guard
                            .as_ref()
                            .and_then(|s| s.tabs.iter().find(|t| t.id == tid_new))
                            .map(|t| t.owner.clone())
                            .unwrap_or_else(|| "user".into())
                    };
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = new_tab_with_owner(&app, Some(&target), &owner, owner == "user").await {
                            crate::storage::logs::agent_log("browser", &format!("new_window: {e}"));
                        }
                    });
                }
                NewWindowResponse::Deny
            })
            .on_download(move |_, event| match event {
                DownloadEvent::Requested { destination, .. } => {
                    let dir = download_target_dir(&downloader);
                    *destination = unique_download_path(&dir, destination);
                    true
                }
                DownloadEvent::Finished { url, path, success } => {
                    if success {
                        if let Some(saved) = path {
                            let file_name = saved.file_name().and_then(|n| n.to_str()).unwrap_or("文件").to_string();
                            let body = format!(
                                "# 下载文件：{file_name}\n\n- 保存位置：`{}`\n- 来源网址：{}\n- 下载时间：{}\n",
                                saved.display(),
                                url,
                                Local::now().format("%Y-%m-%d %H:%M")
                            );
                            let sid = ACTIVE_SESSION.lock().unwrap().clone();
                            let st = downloader.state::<crate::state::AppState>();
                            {
                                let conn = st.db.lock().unwrap();
                                let _ = crate::storage::artifacts::add(
                                    &conn,
                                    &format!("下载 · {file_name}"),
                                    &body,
                                    None,
                                    sid.as_deref(),
                                    Utc::now().timestamp(),
                                );
                            }
                            let _ = crate::events::life_updated(&downloader);
                            let note = format!("已下载 {file_name} 到 {} 并记为成品", saved.parent().map(|p| p.display().to_string()).unwrap_or_default());
                            update(&downloader, |s| s.last_download = Some(note));
                        }
                    }
                    true
                }
                _ => true,
            })
            .on_navigation(|url| matches!(url.scheme(), "http" | "https" | "about" | "data" | "blob"));
        // Built out of sight at the window's left: until its engine is up the page is a black square.
        let wv = tauri::async_runtime::spawn_blocking(move || window.add_child(builder, LogicalPosition::new(-w, 0.0), LogicalSize::new(w, h)))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("打开内置浏览器失败：{e}"))?;
        sync_visibility(app);
        Ok(wv)
    })
}

fn alloc_tab_id() -> String {
    format!("t{}", NEXT_TAB_ID.fetch_add(1, Ordering::SeqCst))
}

/// Ensures there is an active user tab (never hijacking an agent-only tab when opening user links).
fn ensure_user_tab_id(app: &AppHandle) -> String {
    let mut out = String::new();
    update(app, |s| {
        // Keep active tab if it belongs to the user.
        if let Some(id) = s.active_tab.clone() {
            if s.tabs.iter().any(|t| t.id == id && t.owner == "user") {
                out = id;
                return;
            }
        }
        // Otherwise pick an existing user tab, or create a fresh one.
        if let Some(user_tab) = s.tabs.iter().find(|t| t.owner == "user") {
            s.active_tab = Some(user_tab.id.clone());
            out = user_tab.id.clone();
            return;
        }
        let id = alloc_tab_id();
        s.tabs.push(BrowserTab {
            id: id.clone(),
            url: String::new(),
            title: "新标签页".into(),
            loading: false,
            owner: "user".into(),
        });
        s.active_tab = Some(id.clone());
        out = id;
    });
    out
}

/// Ensures there is a dedicated agent tab so the agent never overwrites the user's own tabs.
fn ensure_agent_tab_id(app: &AppHandle) -> String {
    let mut out = String::new();
    update(app, |s| {
        if let Some(id) = s.agent_tab.clone().filter(|id| s.tabs.iter().any(|t| &t.id == id)) {
            out = id;
            return;
        }
        if let Some(existing) = s.tabs.iter().find(|t| t.owner == "agent") {
            s.agent_tab = Some(existing.id.clone());
            out = existing.id.clone();
            return;
        }
        let id = alloc_tab_id();
        s.tabs.push(BrowserTab {
            id: id.clone(),
            url: String::new(),
            title: "Agent 标签".into(),
            loading: false,
            owner: "agent".into(),
        });
        s.agent_tab = Some(id.clone());
        // If the user isn't viewing another page yet, show the agent tab automatically.
        let user_viewing_page = s
            .active_tab
            .as_deref()
            .and_then(|aid| s.tabs.iter().find(|t| t.id == aid))
            .is_some_and(|t| t.owner == "user" && !t.url.is_empty());
        if !user_viewing_page {
            s.active_tab = Some(id.clone());
        }
        out = id;
    });
    out
}

fn active_webview(app: &AppHandle) -> Option<Webview> {
    let id = state().active_tab?;
    app.get_webview(&webview_label(&id))
}

fn agent_webview(app: &AppHandle) -> Option<Webview> {
    let s = state();
    let id = s.agent_tab.or(s.active_tab)?;
    app.get_webview(&webview_label(&id))
}

/// Opens `url` in the user's active tab (never hijacking the agent's tab), bringing up the big window.
pub async fn open(app: &AppHandle, url: &str) -> Result<(), String> {
    let url = parse_url(url)?;
    let tab_id = ensure_user_tab_id(app);
    update(app, |s| {
        s.open = true;
        s.active_tab = Some(tab_id.clone());
        if let Some(t) = s.tabs.iter_mut().find(|t| t.id == tab_id) {
            t.url = url.to_string();
            t.loading = true;
        }
    });
    let _ = app.emit_to(crate::win::window_coordinator::LABEL, SHOW, ());
    let wv = ensure_tab_webview(app, &tab_id).await?;
    sync_visibility(app);
    wv.navigate(url).map_err(|e| e.to_string())
}

/// Opens a new user tab (optionally navigating to `url`) and makes it active.
pub async fn new_tab(app: &AppHandle, url: Option<&str>) -> Result<String, String> {
    new_tab_with_owner(app, url, "user", true).await
}

async fn new_tab_with_owner(app: &AppHandle, url: Option<&str>, owner: &str, activate: bool) -> Result<String, String> {
    let parsed = match url.map(str::trim).filter(|u| !u.is_empty()) {
        Some(raw) => Some(parse_url(raw)?),
        None => None,
    };
    let tab_id = {
        let mut guard = STATE.lock().unwrap();
        let inner = guard.get_or_insert_with(InnerState::default);
        if inner.tabs.len() >= MAX_TABS {
            return Err(format!("最多同时打开 {MAX_TABS} 个标签页，先关掉不需要的标签"));
        }
        let id = alloc_tab_id();
        inner.tabs.push(BrowserTab {
            id: id.clone(),
            url: parsed.as_ref().map(|u| u.to_string()).unwrap_or_default(),
            title: if owner == "agent" { "Agent 标签".into() } else { "新标签页".into() },
            loading: parsed.is_some(),
            owner: owner.to_string(),
        });
        if owner == "agent" {
            inner.agent_tab = Some(id.clone());
        }
        if activate || inner.active_tab.is_none() {
            inner.active_tab = Some(id.clone());
        }
        inner.open = true;
        id
    };
    let _ = app.emit(EVENT, state());
    if let Some(u) = parsed {
        let wv = ensure_tab_webview(app, &tab_id).await?;
        sync_visibility(app);
        wv.navigate(u).map_err(|e| e.to_string())?;
    } else {
        sync_visibility(app);
    }
    Ok(tab_id)
}

/// Switches the active tab to `tab_id`.
pub fn switch_tab(app: &AppHandle, tab_id: &str) -> Result<(), String> {
    let found = {
        let mut guard = STATE.lock().unwrap();
        let Some(inner) = guard.as_mut() else { return Err("还没有打开的标签页".into()) };
        if !inner.tabs.iter().any(|t| t.id == tab_id) {
            return Err(format!("找不到标签页 {tab_id}"));
        }
        inner.active_tab = Some(tab_id.to_string());
        true
    };
    if found {
        let _ = app.emit(EVENT, state());
        sync_visibility(app);
    }
    Ok(())
}

/// Closes `tab_id` and switches to a neighboring tab if any remain.
pub fn close_tab(app: &AppHandle, tab_id: &str) -> Result<(), String> {
    if let Some(wv) = app.get_webview(&webview_label(tab_id)) {
        let _ = wv.hide();
        let _ = wv.close();
    }
    update(app, |s| {
        if let Some(idx) = s.tabs.iter().position(|t| t.id == tab_id) {
            s.tabs.remove(idx);
            if s.active_tab.as_deref() == Some(tab_id) {
                let next_idx = idx.min(s.tabs.len().saturating_sub(1));
                s.active_tab = s.tabs.get(next_idx).map(|t| t.id.clone());
            }
            if s.agent_tab.as_deref() == Some(tab_id) {
                s.agent_tab = s.tabs.iter().find(|t| t.owner == "agent").map(|t| t.id.clone());
            }
        }
    });
    sync_visibility(app);
    Ok(())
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

/// Where the panel's page area is; `visible: false` hides all pages (panel closed, another module,
/// a dialog over it, or while dragging the resize splitter).
pub fn set_bounds(app: &AppHandle, x: f64, y: f64, width: f64, height: f64, visible: bool) -> Result<(), String> {
    *BOUNDS.lock().unwrap() = Some((x, y, width, height, visible));
    sync_visibility(app);
    Ok(())
}

/// The user opened or closed the panel. Pages show only while it is open, so none lingers after it.
pub fn set_panel(app: &AppHandle, open: bool) {
    update(app, |s| s.open = open);
    sync_visibility(app);
}

pub fn navigate(app: &AppHandle, action: &str) -> Result<(), String> {
    let wv = active_webview(app).ok_or("当前标签页还没有打开网页")?;
    match action {
        "back" => wv.eval("history.back()"),
        "forward" => wv.eval("history.forward()"),
        "reload" => wv.reload(),
        other => return Err(format!("不认识的操作：{other}")),
    }
    .map_err(|e| e.to_string())
}

/// The last run is over, so no agent is at the page any more.
pub fn agent_left(app: &AppHandle) {
    if state().agent {
        update(app, |s| s.agent = false);
    }
}

/// The user takes the page over (`true`) or hands it back.
pub fn set_paused(app: &AppHandle, paused: bool) {
    PAUSED.store(paused, Ordering::SeqCst);
    update(app, |_| {});
}

/// Opens `url` in the operating system's default browser (http/https only).
pub fn open_external(raw: &str) -> Result<(), String> {
    let url = parse_url(raw)?;
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = url.as_str().encode_utf16().chain(std::iter::once(0)).collect();
        let res = unsafe { ShellExecuteW(None, PCWSTR(op.as_ptr()), PCWSTR(target.as_ptr()), None, None, SW_SHOWNORMAL) };
        if (res.0 as isize) <= 32 {
            return Err("无法调用系统浏览器打开该网址".into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Ok(())
    }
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
    let out = tokio::time::timeout(EVAL_WAIT, rx)
        .await
        .map_err(|_| "页面没有响应".to_string())?
        .map_err(|_| "页面没有响应".to_string())?;
    let value: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
    match value["error"].as_str() {
        Some(e) => Err(format!("页面脚本出错：{e}")),
        None => Ok(value),
    }
}

async fn wait_tab_loaded(tab_id: &str) {
    let start = std::time::Instant::now();
    tokio::time::sleep(Duration::from_millis(400)).await;
    while start.elapsed() < LOAD_WAIT {
        let loading = {
            let guard = STATE.lock().unwrap();
            guard
                .as_ref()
                .and_then(|s| s.tabs.iter().find(|t| t.id == tab_id))
                .is_some_and(|t| t.loading)
        };
        if !loading {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Extracts title, URL, visible text, and any highlighted selection from the active tab.
pub async fn extract_page(app: &AppHandle) -> Result<BrowserPageClip, String> {
    let wv = active_webview(app).ok_or("当前标签页还没有打开网页")?;
    let v = eval(
        &wv,
        r#"
const sel = window.getSelection ? String(window.getSelection().toString() || '').trim() : '';
const root = document.querySelector('article, main, [role="main"]') || document.body;
const raw = root ? root.innerText : '';
return {
  url: location.href,
  title: document.title || location.hostname,
  text: raw.replace(/\n{3,}/g, '\n\n').trim(),
  selection: sel,
};
"#,
    )
    .await?;
    Ok(BrowserPageClip {
        url: v["url"].as_str().unwrap_or_default().to_string(),
        title: v["title"].as_str().unwrap_or("网页").to_string(),
        text: v["text"].as_str().unwrap_or_default().chars().take(CLIP_TEXT_CHARS).collect(),
        selection: v["selection"].as_str().unwrap_or_default().chars().take(4000).collect(),
    })
}

fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed: String = collapsed.trim_matches(['.', '-', ' ']).chars().take(48).collect();
    if trimmed.is_empty() { "web-clip".into() } else { trimmed }
}

fn format_clip_markdown(title: &str, url: &str, body: &str, captured_at: &str) -> String {
    format!("# {}\n\n- 来源：{}\n- 收藏时间：{}\n\n---\n\n{}\n", title.trim(), url.trim(), captured_at, body.trim())
}

/// Clips either the active tab's full page or highlighted selection into `~/.glimpse/clips/` and
/// indexes it into `knowledge.db`. Returns the saved file name.
pub async fn clip_to_knowledge(app: &AppHandle, selection_only: bool) -> Result<String, String> {
    let clip = extract_page(app).await?;
    let body = if selection_only {
        if clip.selection.trim().is_empty() {
            return Err("当前网页没有选中文字，请先拖选内容或选择「整页存知识库」".into());
        }
        clip.selection.as_str()
    } else {
        if clip.text.trim().is_empty() {
            return Err("当前网页没有可提取的正文内容".into());
        }
        clip.text.as_str()
    };
    let dir = crate::storage::config::app_data_dir().join("clips");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建网页收藏目录失败：{e}"))?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let captured_at = Local::now().format("%Y-%m-%d %H:%M").to_string();
    let suffix = if selection_only { "-摘录" } else { "" };
    let file_name = format!("{}-{}{suffix}.md", &stamp[..8], sanitize_filename(&clip.title));
    let mut path = dir.join(&file_name);
    if path.exists() {
        path = dir.join(format!("{stamp}-{}{suffix}.md", sanitize_filename(&clip.title)));
    }
    let md = format_clip_markdown(&clip.title, &clip.url, body, &captured_at);
    std::fs::write(&path, md).map_err(|e| format!("写入网页剪藏失败：{e}"))?;

    let conn = crate::storage::knowledge::open()?;
    let _ = crate::storage::knowledge::add_source(&conn, &dir.to_string_lossy())?;
    crate::engine::knowledge_index::wake();
    Ok(path.file_name().and_then(|n| n.to_str()).unwrap_or(&file_name).to_string())
}

/// Clips the active tab's highlighted selection or page summary into Life Notes (随手记).
pub async fn clip_to_note(app: &AppHandle, selection_only: bool) -> Result<String, String> {
    let clip = extract_page(app).await?;
    let excerpt: String = if selection_only {
        if clip.selection.trim().is_empty() {
            return Err("当前网页没有选中文字，请先拖选内容或选择「整页存随手记」".into());
        }
        clip.selection.trim().chars().take(400).collect()
    } else {
        let base = if !clip.selection.trim().is_empty() { clip.selection.trim() } else { clip.text.trim() };
        base.chars().take(240).collect()
    };
    let content = if excerpt.is_empty() {
        format!("{} ({})", clip.title.trim(), clip.url.trim())
    } else {
        format!("{}：{excerpt} ({})", clip.title.trim(), clip.url.trim())
    };
    let st = app.state::<crate::state::AppState>();
    {
        let conn = st.db.lock().unwrap();
        crate::storage::life::add_note(&conn, &content)?;
    }
    let _ = crate::events::life_updated(app);
    Ok(clip.title)
}

/// Numbers the elements one can click or type into and returns the page's text, elements, and
/// visual-canvas detection hint.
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
let visualCount = 0;
for (const el of document.querySelectorAll('canvas,svg,img')) {
  const r = el.getBoundingClientRect();
  if (r.width >= 160 && r.height >= 120) visualCount += 1;
}
return {
  url: location.href,
  title: document.title,
  text: body.replace(/\n{3,}/g, '\n\n'),
  items,
  visual_count: visualCount,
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

fn search_in_page_js(query: &str) -> String {
    let q = serde_json::to_string(query).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"
const q = ({q}).trim().toLowerCase();
if (!q) return {{ error: '要查找的关键词不能为空' }};
const body = document.body ? document.body.innerText : '';
const lower = body.toLowerCase();
const snippets = [];
let idx = 0;
let total = 0;
while ((idx = lower.indexOf(q, idx)) !== -1) {{
  total += 1;
  if (snippets.length < 8) {{
    const s = Math.max(0, idx - 60);
    const e = Math.min(body.length, idx + q.length + 80);
    snippets.push(body.slice(s, e).replace(/\s+/g, ' ').trim());
  }}
  idx += q.length;
}}
const refs = [];
let firstEl = null;
for (const el of document.querySelectorAll('[data-glimpse-ref]')) {{
  const t = (el.innerText || el.value || el.getAttribute('aria-label') || el.getAttribute('placeholder') || '').replace(/\s+/g, ' ').trim();
  if (t.toLowerCase().includes(q)) {{
    if (!firstEl) firstEl = el;
    if (refs.length < 15) refs.push({{ ref: Number(el.getAttribute('data-glimpse-ref')), text: t.slice(0, 80) }});
  }}
}}
if (!firstEl && total > 0) {{
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  let node;
  while ((node = walker.nextNode())) {{
    if ((node.nodeValue || '').toLowerCase().includes(q) && node.parentElement) {{
      firstEl = node.parentElement;
      break;
    }}
  }}
}}
if (firstEl) {{
  firstEl.scrollIntoView({{ block: 'center', inline: 'nearest' }});
  const old = firstEl.style.outline;
  firstEl.style.outline = '2px solid #2563EB';
  setTimeout(() => {{ firstEl.style.outline = old; }}, 1200);
}}
return {{ total, snippets, refs }};
"#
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
    let visual_count = v["visual_count"].as_u64().unwrap_or(0);
    let visual_hint = if visual_count > 0 && text.trim().chars().count() < 160 {
        "\n（提示：该页面文字较少但包含图表/画布/大图，可用 screenshot 截图看图读页）"
    } else {
        ""
    };
    let (scrolled, height, viewport) = (v["scrolled"].as_i64().unwrap_or(0), v["height"].as_i64().unwrap_or(0), v["viewport"].as_i64().unwrap_or(0));
    let more = if scrolled + viewport + 8 < height { "，下面还有内容（scroll 往下看）" } else { "" };
    Ok(format!(
        "{}\n{}\n位置：{scrolled}/{height}{more}{visual_hint}\n\n正文：\n{text}\n\n可操作的元素（click / type 用编号）：\n{}",
        v["title"].as_str().unwrap_or(""),
        v["url"].as_str().unwrap_or(""),
        if list.is_empty() { "（没有）".to_string() } else { list }
    ))
}

fn format_tabs_list(s: &BrowserState) -> String {
    if s.tabs.is_empty() {
        return "当前没有打开的标签页。".into();
    }
    s.tabs
        .iter()
        .map(|t| {
            let mark = if s.active_tab.as_deref() == Some(t.id.as_str()) { "*" } else { " " };
            let tag = if t.owner == "agent" { "Agent" } else { "用户" };
            let url = if t.url.is_empty() { "（空白页）" } else { t.url.as_str() };
            format!("{mark} [{} · {tag}] {} — {}", t.id, t.title, url)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

async fn capture_screenshot(app: &AppHandle, question: Option<&str>) -> Result<String, String> {
    let s = state();
    // Ensure the agent's tab is active & visible before capturing its viewport.
    if let Some(ref aid) = s.agent_tab {
        if s.active_tab.as_deref() != Some(aid.as_str()) {
            let _ = switch_tab(app, aid);
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
    let s = state();
    let window = app.get_window(crate::win::window_coordinator::LABEL).ok_or("大窗口没有打开")?;
    let (x, y, w, h, visible) = BOUNDS.lock().unwrap().ok_or("浏览器面板还没有显示")?;
    if !visible || w <= 0.0 || h <= 0.0 {
        return Err("浏览器面板当前不可见，无法截图".into());
    }
    let scale = window.scale_factor().unwrap_or(1.0);
    let origin = window.inner_position().map_err(|e| e.to_string())?;
    let rect = (
        origin.x + (x * scale).round() as i32,
        origin.y + (y * scale).round() as i32,
        origin.x + ((x + w) * scale).round() as i32,
        origin.y + ((y + h) * scale).round() as i32,
    );
    #[cfg(windows)]
    let (jpeg_b64, _dhash, img_w, img_h) = crate::win::capture::capture_rect_jpeg_b64(rect)?;
    #[cfg(not(windows))]
    let (jpeg_b64, _dhash, img_w, img_h): (String, u64, u32, u32) = {
        let _ = rect;
        return Err("当前平台不支持浏览器视口截图".into());
    };

    let dir = crate::storage::config::app_data_dir().join("pasted");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建截图目录失败：{e}"))?;
    let file_path = dir.join(format!("browser-{}.jpg", Local::now().format("%Y%m%d-%H%M%S")));
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&jpeg_b64)
        .map_err(|e| format!("截图解码失败：{e}"))?;
    std::fs::write(&file_path, &bytes).map_err(|e| format!("保存浏览器截图失败：{e}"))?;

    let mut report = format!(
        "已截取当前浏览器视口（{img_w}×{img_h}）：{}\n页面：{} {}",
        file_path.display(),
        s.title,
        s.url
    );

    let st = app.state::<crate::state::AppState>();
    if let Ok((cfg, _, api_key)) = crate::commands::resolve_model_and_key(&st) {
        let shrunk = crate::win::capture::shrink_jpeg_b64(&jpeg_b64, 1280);
        let prompt = question
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .unwrap_or("请简洁描述这张网页视口截图里可见的页面布局、主要视觉内容、图表/画布数值或报错信息。");
        let msg = crate::llm::provider::ChatMessageInput {
            role: "user".into(),
            content: prompt.into(),
            image: Some(crate::llm::provider::ImageInput {
                mime_type: "image/jpeg".into(),
                base64_data: shrunk,
            }),
        };
        if let Ok((desc, _)) = crate::llm::provider::stream_completion(
            &st.http_client,
            cfg.provider,
            &cfg.base_url,
            &api_key,
            &cfg.light_model,
            "你是网页视觉观察助手。只陈述截图里确实看得到的内容，简明客观，不超过 8 行。",
            &[msg],
            |_| {},
        )
        .await
        {
            if !desc.trim().is_empty() {
                report.push_str("\n\n画面内容：\n");
                report.push_str(desc.trim());
            }
        }
    }
    Ok(report)
}

fn after(action: &str) -> String {
    let s = state();
    let (title, url) = s.agent_page();
    format!("{action}。现在的页面：{title} {url}（需要的话 read 看看结果）")
}

/// The agent's `Browser` tool — works in its own dedicated Agent tab so it never steals the user's tabs.
pub async fn tool(app: &AppHandle, call: &crate::engine::assistant::Call) -> Result<String, String> {
    if PAUSED.load(Ordering::SeqCst) {
        return Err("用户正在操作浏览器，先别动页面：等用户交还，或者在回复里问用户要做什么".into());
    }
    let action = call.action().to_string();
    let use_no = AGENT_USES.fetch_add(1, Ordering::SeqCst) + 1;
    update(app, |s| s.agent = true);

    let out = match action.as_str() {
        "tabs" => run_tabs(app, call).await,
        "screenshot" => capture_screenshot(app, call.str("question").or_else(|| call.str("text"))).await,
        "open" => {
            let raw_url = call.str("url").unwrap_or("");
            let parsed = parse_url(raw_url)?;
            let tab_id = if call.args["new_tab"].as_bool().unwrap_or(false) {
                new_tab_with_owner(app, Some(parsed.as_str()), "agent", false).await?
            } else {
                let id = ensure_agent_tab_id(app);
                let wv = ensure_tab_webview(app, &id).await?;
                update(app, |s| {
                    s.open = true;
                    s.agent_tab = Some(id.clone());
                    if let Some(t) = s.tabs.iter_mut().find(|t| t.id == id) {
                        t.url = parsed.to_string();
                        t.loading = true;
                    }
                });
                sync_visibility(app);
                wv.navigate(parsed).map_err(|e| e.to_string())?;
                id
            };
            wait_tab_loaded(&tab_id).await;
            let wv = app.get_webview(&webview_label(&tab_id)).ok_or("浏览器没有打开")?;
            read(&wv).await
        }
        _ => {
            let tab_id = state().agent_tab.or_else(|| state().active_tab).ok_or("浏览器还没有打开网页，先用 open")?;
            let wv = app.get_webview(&webview_label(&tab_id)).ok_or("浏览器还没有打开网页，先用 open")?;
            run_action(&wv, &tab_id, &action, call).await
        }
    };

    // Between steps the agent is still at it, so the take-over bar stays until it has been idle
    // or its run is over.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(AGENT_LINGER).await;
        if AGENT_USES.load(Ordering::SeqCst) == use_no {
            update(&app, |s| s.agent = false);
        }
    });
    out
}

async fn run_tabs(app: &AppHandle, call: &crate::engine::assistant::Call) -> Result<String, String> {
    let op = call.str("op").unwrap_or("list");
    match op {
        "list" => Ok(format_tabs_list(&state())),
        "new" => {
            let url = call.str("url");
            let id = new_tab_with_owner(app, url, "agent", false).await?;
            if url.is_some() {
                wait_tab_loaded(&id).await;
                if let Some(wv) = app.get_webview(&webview_label(&id)) {
                    return Ok(format!("已在 Agent 标签 [{id}] 打开：\n\n{}", read(&wv).await?));
                }
            }
            Ok(format!("已新建 Agent 标签 [{id}]。\n{}", format_tabs_list(&state())))
        }
        "switch" => {
            let id = call.str("id").ok_or("tabs switch 需要传 id（从 tabs list 获取）")?;
            update(app, |s| {
                if s.tabs.iter().any(|t| t.id == id) {
                    s.agent_tab = Some(id.to_string());
                }
            });
            switch_tab(app, id)?;
            if let Some(wv) = agent_webview(app) {
                return Ok(format!("已切换到标签 [{id}]：\n\n{}", read(&wv).await?));
            }
            Ok(format!("已切换到空白标签 [{id}]。"))
        }
        "close" => {
            let id = call
                .str("id")
                .map(str::to_string)
                .or_else(|| state().agent_tab)
                .ok_or("没有可关闭的标签页")?;
            close_tab(app, &id)?;
            Ok(format!("已关闭标签 [{id}]。\n{}", format_tabs_list(&state())))
        }
        other => Err(format!("tabs 不支持 {other}，可用 list / new / switch / close")),
    }
}

async fn run_action(wv: &Webview, tab_id: &str, action: &str, call: &crate::engine::assistant::Call) -> Result<String, String> {
    let r = call.args["ref"].as_u64().unwrap_or(0) as u32;
    match action {
        "read" => read(wv).await,
        "click" => {
            let what = label_of(r).unwrap_or_else(|| format!("[{r}]"));
            eval(wv, &click_js(r)).await?;
            wait_tab_loaded(tab_id).await;
            Ok(after(&format!("已点击{what}")))
        }
        "type" => {
            let what = label_of(r).unwrap_or_else(|| format!("[{r}]"));
            let submit = call.args["submit"].as_bool().unwrap_or(false);
            eval(wv, &type_js(r, call.str("text").unwrap_or(""), submit)).await?;
            if submit {
                wait_tab_loaded(tab_id).await;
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
            wait_tab_loaded(tab_id).await;
            read(wv).await
        }
        "find" => {
            let query = call.str("query").or_else(|| call.str("text")).unwrap_or("");
            let v = eval(wv, &search_in_page_js(query)).await?;
            let total = v["total"].as_u64().unwrap_or(0);
            if total == 0 {
                return Ok(format!("当前页面里没有找到「{query}」。"));
            }
            let snippets: Vec<String> = v["snippets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str())
                .enumerate()
                .map(|(i, s)| format!("{}. …{s}…", i + 1))
                .collect();
            let refs: Vec<String> = v["refs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| Some(format!("[{}] {}", x["ref"].as_u64()?, x["text"].as_str()?)))
                .collect();
            let mut out = format!("在页面里找到 {total} 处「{query}」（已滚到第 1 处）：\n{}", snippets.join("\n"));
            if !refs.is_empty() {
                out.push_str("\n\n命中的可操作元素：\n");
                out.push_str(&refs.join("\n"));
            }
            Ok(out)
        }
        "wait" => {
            let max_ms = call.args["ms"].as_u64().unwrap_or(5000).clamp(500, 15_000);
            let needle = call.str("text").map(str::trim).filter(|s| !s.is_empty());
            let start = std::time::Instant::now();
            wait_tab_loaded(tab_id).await;
            if let Some(target) = needle {
                let target_js = serde_json::to_string(target).unwrap_or_else(|_| "\"\"".into());
                let probe = format!("return {{ found: (document.body ? document.body.innerText : '').includes({target_js}) }};");
                let mut found = false;
                while start.elapsed() < Duration::from_millis(max_ms) {
                    if let Ok(v) = eval(wv, &probe).await {
                        if v["found"].as_bool().unwrap_or(false) {
                            found = true;
                            break;
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(350)).await;
                }
                let page = read(wv).await?;
                if found {
                    Ok(format!("页面已出现「{target}」：\n\n{page}"))
                } else {
                    Ok(format!("等待 {max_ms}ms 后仍未出现「{target}」，当前页面：\n\n{page}"))
                }
            } else {
                let remaining = Duration::from_millis(max_ms).saturating_sub(start.elapsed());
                if !remaining.is_zero() {
                    tokio::time::sleep(remaining.min(Duration::from_millis(2000))).await;
                }
                read(wv).await
            }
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

    #[test]
    fn clip_markdown_and_filename_are_clean() {
        assert_eq!(sanitize_filename("Rust: Guide / v2?*"), "Rust- Guide - v2");
        assert_eq!(sanitize_filename("   ...  "), "web-clip");
        let md = format_clip_markdown("示例文档", "https://example.com/doc", "正文内容", "2026-12-16 09:00");
        assert!(md.contains("# 示例文档"));
        assert!(md.contains("https://example.com/doc"));
        assert!(md.contains("正文内容"));
    }

    #[test]
    fn tab_list_marks_active_and_owner() {
        let s = BrowserState {
            active_tab: Some("t2".into()),
            agent_tab: Some("t2".into()),
            tabs: vec![
                BrowserTab { id: "t1".into(), url: "https://a.com".into(), title: "A".into(), loading: false, owner: "user".into() },
                BrowserTab { id: "t2".into(), url: "https://b.com".into(), title: "B".into(), loading: false, owner: "agent".into() },
            ],
            ..Default::default()
        };
        let list = format_tabs_list(&s);
        assert!(list.contains("  [t1 · 用户] A — https://a.com"));
        assert!(list.contains("* [t2 · Agent] B — https://b.com"));
    }

    #[test]
    fn the_agents_page_is_its_own_tab_not_the_one_in_view() {
        let tab = |id: &str, title: &str| BrowserTab {
            id: id.into(),
            url: format!("https://{id}.com"),
            title: title.into(),
            loading: false,
            owner: String::new(),
        };
        let mut s = BrowserState {
            title: "用户在看的".into(),
            url: "https://t1.com".into(),
            active_tab: Some("t1".into()),
            agent_tab: Some("t2".into()),
            tabs: vec![tab("t1", "用户在看的"), tab("t2", "Agent 打开的")],
            ..Default::default()
        };
        assert_eq!(s.agent_page(), ("Agent 打开的", "https://t2.com"));
        s.agent_tab = None;
        assert_eq!(s.agent_page(), ("用户在看的", "https://t1.com"));
    }

    #[test]
    fn find_js_escapes_query_safely() {
        let js = search_in_page_js("hello \"world\"");
        assert!(js.contains(r#"const q = ("hello \"world\"").trim().toLowerCase();"#));
    }
}
