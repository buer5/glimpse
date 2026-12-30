#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod engine;
mod events;
mod llm;
mod state;
mod storage;
mod win;

use crate::state::{
    apply_docked_position, apply_stealth, close_panel_window, derive_visual_state, emit_state,
    open_panel_window, AppState,
};
use crate::storage::config::{save_config_to_disk, AppMode};
use crate::win::overlay::{
    apply_capsule_region, configure_capsule_window, configure_panel_window,
    position_capsule_bottom_left, position_panel_above_capsule, set_exclude_from_capture,
    show_window_no_activate, spawn_hit_test_loop,
};
use tauri::{
    menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, WindowEvent,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Normalizes user-typed shortcut combos (`"ctrl + shift + h"` -> `"Ctrl+Shift+H"`) for global-shortcut parsing.
pub fn canonical_shortcut(raw: &str) -> String {
    let parts: Vec<String> = raw
        .split('+')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "Ctrl".to_string(),
            "alt" | "option" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "super" | "cmd" | "meta" | "win" => "Super".to_string(),
            "space" | " " => "Space".to_string(),
            "enter" | "return" => "Enter".to_string(),
            "esc" | "escape" => "Escape".to_string(),
            "tab" => "Tab".to_string(),
            "backspace" => "Backspace".to_string(),
            other if other.len() == 1 => other.to_ascii_uppercase(),
            other => {
                let mut chars = other.chars();
                match chars.next() {
                    Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            }
        })
        .collect();
    parts.join("+")
}

/// Registers every configured global + voice shortcut, returning the first parse/OS conflict error.
pub fn register_all_shortcuts_checked(app: &tauri::AppHandle) -> Result<(), String> {
    let (summon, stealth, control_hk, ptt_enabled, ptt_hk, rewrite_hk, duplex_hk, transcript_hk) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        (
            rt.config.hotkey_summon.clone(),
            rt.config.hotkey_stealth.clone(),
            rt.config.hotkey_control.clone(),
            rt.config.voice.ptt_enabled,
            rt.config.voice.ptt_hotkey.clone(),
            rt.config.voice.hotkey_rewrite.clone(),
            rt.config.voice.hotkey_duplex.clone(),
            rt.config.voice.hotkey_transcript.clone(),
        )
    };
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut reg_errors: Vec<String> = Vec::new();
    let mut try_reg = |label: &str, hk: &str| {
        let clean = canonical_shortcut(hk);
        if clean.is_empty() {
            return;
        }
        // Single-key PTT triggers like Mouse4 / RightAlt are handled by the low-level input hook.
        if !clean.contains('+') {
            if matches!(clean.to_ascii_lowercase().as_str(), "mouse4" | "rightalt") {
                return;
            }
            reg_errors.push(format!("{label} 快捷键「{clean}」需要包含修饰键（如 Alt+X / Ctrl+Shift+X）"));
            return;
        }
        if let Err(e) = gs.register(clean.as_str()) {
            reg_errors.push(format!("{label} 快捷键「{clean}」注册失败：{e}"));
        }
    };
    try_reg("唤出面板", &summon);
    try_reg("应急隐身", &stealth);
    if ptt_enabled {
        try_reg("按住说话", &ptt_hk);
    }
    try_reg("划词改写", &rewrite_hk);
    try_reg("自由语音对讲", &duplex_hk);
    try_reg("实时会议转录", &transcript_hk);
    try_reg("操控模式", &control_hk);
    let _ = gs.register(WORKSPACE_HOTKEY);
    let _ = gs.register(SCAN_HOTKEY);
    if !reg_errors.is_empty() {
        engine::voice::log_voice(&format!("shortcut register warnings: {}", reg_errors.join("; ")));
    }
    Ok(())
}

pub fn register_all_shortcuts(app: &tauri::AppHandle) {
    if let Err(err) = register_all_shortcuts_checked(app) {
        engine::voice::log_voice(&format!("shortcut register skipped: {err}"));
    }
}

/// Opens or brings forward the big window.
const WORKSPACE_HOTKEY: &str = "Alt+Shift+Space";
/// Takes a look at the screen now (扫一眼).
const SCAN_HOTKEY: &str = "Alt+Shift+G";
/// A tray click waits this long for a second one: one click toggles the small window, two open
/// the big one.
const TRAY_DOUBLE_CLICK: Duration = Duration::from_millis(250);
static TRAY_CLICKS: AtomicU64 = AtomicU64::new(0);
static TRAY_LAST_DOUBLE: Mutex<Option<Instant>> = Mutex::new(None);
/// When the small window last hid itself on losing focus. A click on the tray takes the focus
/// first, so a click meant to close the window finds it already hidden.
static PANEL_BLUR_CLOSED: Mutex<Option<Instant>> = Mutex::new(None);

/// Opens the big window from a tray, menu or hotkey handler. Those run on the main thread, and
/// building a window there waits on the very event loop it blocks, so the work moves off it.
fn open_workspace_logged(app: &tauri::AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = win::window_coordinator::open_workspace(&app) {
            eprintln!("{e}");
        }
    });
}

fn toggle_panel(app: &tauri::AppHandle) {
    let state_open = { app.state::<AppState>().runtime.lock().unwrap().panel_open };
    let win_visible = app
        .get_webview_window("panel")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    let is_open = state_open || win_visible;
    let just_hidden = PANEL_BLUR_CLOSED.lock().unwrap().is_some_and(|t| t.elapsed() < TRAY_DOUBLE_CLICK * 3);
    if is_open {
        close_panel_window(app);
    } else if !just_hidden {
        open_panel_window(app, None);
    }
}

fn normalize_shortcut(s: &str) -> String {
    let mut parts: Vec<String> = s
        .split('+')
        .map(|raw| {
            let t = raw.trim().to_lowercase();
            match t.as_str() {
                "ctrl" | "control" => "control".to_string(),
                "cmd" | "super" | "meta" | "win" => "super".to_string(),
                "alt" | "option" => "alt".to_string(),
                "shift" => "shift".to_string(),
                other => other
                    .strip_prefix("key")
                    .or_else(|| other.strip_prefix("digit"))
                    .unwrap_or(other)
                    .to_string(),
            }
        })
        .filter(|p| !p.is_empty())
        .collect();
    parts.sort();
    parts.join("+")
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let open_item = MenuItemBuilder::with_id("open_panel", "打开主面板").build(app)?;
    let workspace_item = MenuItemBuilder::with_id("open_workspace", "打开大窗口").build(app)?;
    let mode_normal = MenuItemBuilder::with_id("mode_normal", "模式：正常扫描").build(app)?;
    let mode_manual = MenuItemBuilder::with_id("mode_manual", "模式：仅手动召唤").build(app)?;
    let mode_privacy = MenuItemBuilder::with_id("mode_privacy", "模式：彻底闭眼").build(app)?;
    let dock_item = MenuItemBuilder::with_id("toggle_dock", "切换藏边").build(app)?;
    let restore_orb_item = MenuItemBuilder::with_id("restore_orb", "恢复小球置顶").build(app)?;
    let stealth_item = MenuItemBuilder::with_id("toggle_stealth", "应急隐身 (Ctrl+Shift+H)").build(app)?;
    let settings_item = MenuItemBuilder::with_id("open_settings", "设置").build(app)?;
    let quit_item = MenuItemBuilder::with_id("quit", "退出 Glimpse").build(app)?;

    let menu = MenuBuilder::new(app)
        .item(&open_item)
        .item(&workspace_item)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&mode_normal)
        .item(&mode_manual)
        .item(&mode_privacy)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&dock_item)
        .item(&restore_orb_item)
        .item(&stealth_item)
        .item(&settings_item)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&quit_item)
        .build()?;

    let mut tray_builder = TrayIconBuilder::with_id("glimpse-tray")
        .menu(&menu)
        .tooltip("Glimpse · 视觉桌面伴侣")
        .show_menu_on_left_click(false);

    if let Some(icon) = app.default_window_icon() {
        tray_builder = tray_builder.icon(icon.clone());
    }

    tray_builder
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open_panel" => open_panel_window(app, None),
            "open_workspace" => open_workspace_logged(app),
            "open_settings" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = win::window_coordinator::open_workspace_settings(&app, Some("model".into())) {
                        eprintln!("{e}");
                    }
                });
            }
            "mode_normal" | "mode_manual" | "mode_privacy" => {
                let mode = match event.id().as_ref() {
                    "mode_normal" => AppMode::NormalScan,
                    "mode_manual" => AppMode::ManualOnly,
                    _ => AppMode::PrivacyClosed,
                };
                let state = app.state::<AppState>();
                {
                    let mut rt = state.runtime.lock().unwrap();
                    rt.config.mode = mode;
                    rt.temp_privacy_until = None;
                    rt.visual_state = derive_visual_state(mode, None);
                    let _ = save_config_to_disk(&rt.config);
                }
                emit_state(app);
            }
            "toggle_dock" => {
                let docked = { app.state::<AppState>().runtime.lock().unwrap().docked };
                apply_docked_position(app, !docked);
            }
            "restore_orb" => {
                state::restore_capsule_front(app);
            }
            "toggle_stealth" => {
                let hidden = { app.state::<AppState>().runtime.lock().unwrap().stealth_hidden };
                apply_stealth(app, !hidden);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => {
                // The release that ends a double click is not a click of its own.
                let after_double = TRAY_LAST_DOUBLE.lock().unwrap().is_some_and(|t| t.elapsed() < TRAY_DOUBLE_CLICK * 2);
                if after_double {
                    return;
                }
                let click = TRAY_CLICKS.fetch_add(1, Ordering::SeqCst) + 1;
                let app = tray.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(TRAY_DOUBLE_CLICK).await;
                    if TRAY_CLICKS.load(Ordering::SeqCst) == click {
                        toggle_panel(&app);
                    }
                });
            }
            TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => {
                TRAY_CLICKS.fetch_add(1, Ordering::SeqCst);
                *TRAY_LAST_DOUBLE.lock().unwrap() = Some(Instant::now());
                open_workspace_logged(tray.app_handle());
            }
            _ => {}
        })
        .build(app)?;

    Ok(())
}

/// Appends every panic (time, thread, message, backtrace) to `~/.glimpse/logs/crash.log`, so a
/// window that vanishes leaves something to go on. The default hook still runs afterwards.
fn install_crash_log() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        {
            let dir = storage::logs::logs_dir();
            let _ = std::fs::create_dir_all(&dir);
            let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
            let entry = format!(
                "{} [{thread}] {info}\n{}\n\n",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                std::backtrace::Backtrace::force_capture()
            );
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")) {
                use std::io::Write as _;
                let _ = f.write_all(entry.as_bytes());
            }
        }
        default_hook(info);
    }));
}

/// Removes conversations past the history retention setting at startup and once a day after,
/// so a Glimpse left running for weeks keeps to the setting too.
fn spawn_history_retention_loop(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            {
                let st = app.state::<AppState>();
                let days = st.runtime.lock().unwrap().config.history_retention_days;
                let result = storage::db::apply_history_retention(&st.db.lock().unwrap(), days);
                match result {
                    Ok(expired) => state::sessions_deleted(&app, &expired),
                    Err(e) => storage::logs::append("app", &format!("history retention: {e}")),
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(24 * 3600)).await;
        }
    });
}

fn main() {
    install_crash_log();
    storage::config::migrate_legacy_data_dir();
    std::thread::spawn(|| {
        engine::agent_tools::cleanup_spill_files();
        engine::updater::cleanup_downloads();
    });
    let silent_startup = std::env::args().any(|a| a == "--silent");
    let app_state = AppState::new(silent_startup).unwrap_or_else(|e| {
        storage::logs::append("app", &format!("启动失败：{e}"));
        win::say_and_quit(&format!("Glimpse 打不开自己的数据，没有启动。{}。\n\n{e}", storage::room::describe()))
    });
    // Mark any Agent runs that were mid-flight when Glimpse last exited as resumable checkpoints.
    if let Err(e) = engine::agent::mark_interrupted_checkpoints(&app_state.db.lock().unwrap()) {
        storage::logs::append("app", &format!("agent checkpoints: {e}"));
    }

    tauri::Builder::default()
        .manage(app_state)
        .manage(engine::mcp::McpHub::default())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            open_panel_window(app, None);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    let (summon, stealth, control_hk, ptt_enabled, ptt_hk, rewrite_hk, duplex_hk, transcript_hk) = {
                        let st = app.state::<AppState>();
                        let rt = st.runtime.lock().unwrap();
                        (
                            rt.config.hotkey_summon.to_lowercase(),
                            rt.config.hotkey_stealth.to_lowercase(),
                            rt.config.hotkey_control.to_lowercase(),
                            rt.config.voice.ptt_enabled,
                            rt.config.voice.ptt_hotkey.to_lowercase(),
                            rt.config.voice.hotkey_rewrite.to_lowercase(),
                            rt.config.voice.hotkey_duplex.to_lowercase(),
                            rt.config.voice.hotkey_transcript.to_lowercase(),
                        )
                    };
                    let pressed = normalize_shortcut(&shortcut.to_string());
                    if ptt_enabled && ptt_hk.contains('+') && pressed == normalize_shortcut(&ptt_hk) {
                        match event.state {
                            ShortcutState::Pressed => engine::voice_live::hotkey_down(app),
                            ShortcutState::Released => engine::voice_live::hotkey_up(app),
                        }
                        return;
                    }
                    if rewrite_hk.contains('+') && pressed == normalize_shortcut(&rewrite_hk) {
                        match event.state {
                            ShortcutState::Pressed => engine::voice_live::hotkey_rewrite_down(app),
                            ShortcutState::Released => engine::voice_live::hotkey_up(app),
                        }
                        return;
                    }
                    if event.state != ShortcutState::Pressed {
                        return;
                    }
                    if !stealth.is_empty() && pressed == normalize_shortcut(&stealth) {
                        let hidden = { app.state::<AppState>().runtime.lock().unwrap().stealth_hidden };
                        apply_stealth(app, !hidden);
                    } else if !summon.is_empty() && pressed == normalize_shortcut(&summon) {
                        let is_open = app.state::<AppState>().runtime.lock().unwrap().panel_open
                            || app
                                .get_webview_window("panel")
                                .and_then(|w| w.is_visible().ok())
                                .unwrap_or(false);
                        if is_open {
                            close_panel_window(app);
                        } else {
                            open_panel_window(app, None);
                        }
                    } else if duplex_hk.contains('+') && pressed == normalize_shortcut(&duplex_hk) {
                        engine::voice_live::toggle_duplex(app);
                    } else if transcript_hk.contains('+') && pressed == normalize_shortcut(&transcript_hk) {
                        open_panel_window(app, Some("chat"));
                        let _ = app.emit("glimpse://open-transcript", ());
                    } else if !control_hk.is_empty() && pressed == normalize_shortcut(&control_hk) {
                        if win::skydive_bar::is_visible() {
                            let _ = commands::close_skydive_mode(app.clone(), app.state::<AppState>());
                        } else {
                            let app = app.clone();
                            std::thread::spawn(move || {
                                let _ = commands::switch_interaction_mode(app, storage::config::InteractionMode::Control);
                            });
                        }
                    } else if pressed == normalize_shortcut(WORKSPACE_HOTKEY) {
                        open_workspace_logged(app);
                    } else if pressed == normalize_shortcut(SCAN_HOTKEY) {
                        commands::trigger_manual_scan(app.clone(), app.state::<AppState>());
                    }
                })
                .build(),
        )
        .setup(|app| {
            setup_tray(app)?;

            let app_handle = app.handle().clone();
            llm::backup::attach(app_handle.clone());
            llm::backup::follow(&app.state::<AppState>().runtime.lock().unwrap().config);
            let (exclude, autostart, orb_anchor, orb_edge_pos, hit_rects, alt_passthrough) = {
                let st = app.state::<AppState>();
                let rt = st.runtime.lock().unwrap();
                (
                    rt.config.exclude_from_capture,
                    rt.config.autostart_silent,
                    rt.config.voice.orb_anchor.clone(),
                    rt.config.voice.orb_edge_pos,
                    st.hit_rects.clone(),
                    st.alt_passthrough.clone(),
                )
            };
            win::overlay::set_orb_anchor_mode(&orb_anchor);
            win::overlay::set_orb_edge_pos(orb_edge_pos);

            if let Some(capsule) = app.get_webview_window("capsule") {
                configure_capsule_window(&app_handle, &capsule);
                set_exclude_from_capture(&capsule, exclude);
                position_capsule_bottom_left(&capsule, false);
                apply_capsule_region(&capsule, &[], false);
                show_window_no_activate(&capsule);
            }

            if let Some(panel) = app.get_webview_window("panel") {
                configure_panel_window(&panel);
                set_exclude_from_capture(&panel, exclude);
                position_panel_above_capsule(&panel);
                let panel_app = app_handle.clone();
                let panel_win = panel.clone();
                panel.on_window_event(move |event| match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        close_panel_window(&panel_app);
                    }
                    WindowEvent::Focused(false) => {
                        let app_delayed = panel_app.clone();
                        let win_delayed = panel_win.clone();
                        tauri::async_runtime::spawn(async move {
                            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                            let visible = win_delayed.is_visible().unwrap_or(false);
                            let focused = win_delayed.is_focused().unwrap_or(false);
                            let owned_modal = win::overlay::is_owned_modal_foreground(&win_delayed);
                            let pinned = {
                                app_delayed
                                    .state::<AppState>()
                                    .runtime
                                    .lock()
                                    .unwrap()
                                    .panel_pinned
                            };
                            if visible && !focused && !owned_modal && !pinned {
                                *PANEL_BLUR_CLOSED.lock().unwrap() = Some(Instant::now());
                                close_panel_window(&app_delayed);
                            }
                        });
                    }
                    _ => {}
                });
            }

            // Re-register on every launch so the Run entry follows the exe if the install moves.
            if let Err(e) = commands::sync_autostart(autostart) {
                eprintln!("[glimpse] {e}");
            }

            spawn_hit_test_loop(app_handle.clone(), hit_rects, alt_passthrough);
            crate::win::drop_target::spawn(app_handle.clone());
            engine::state_machine::spawn_proactive_engine(app_handle.clone());
            win::selection_menu::spawn(app_handle.clone());
            engine::reminders::spawn_reminder_loop(app_handle.clone());
            engine::calendar::spawn(app_handle.clone());
            engine::sync_connectors::spawn_background_sync(app_handle.clone());
            engine::connectors::spawn(app_handle.clone());
            engine::routines::spawn(app_handle.clone());
            engine::musing::spawn(app_handle.clone());
            engine::node::spawn(app_handle.clone());
            engine::activity::spawn(app_handle.clone());
            engine::today::spawn_today_loop(app_handle.clone());
            engine::knowledge_index::spawn(app_handle.clone());
            spawn_history_retention_loop(app_handle.clone());
            engine::updater::spawn_startup_check(app_handle.clone());
            engine::voice_live::sync(&app_handle);
            {
                let handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    let (speak_ready, dir, tts_id) = {
                        let st = handle.state::<AppState>();
                        let rt = st.runtime.lock().unwrap();
                        (
                            rt.config.voice.speak_replies
                                && !rt.config.voice.silent_subtitle
                                && !rt.config.voice.model_dir.trim().is_empty(),
                            rt.config.voice.model_dir.clone(),
                            rt.config.voice.active_tts_id.clone(),
                        )
                    };
                    if speak_ready {
                        crate::win::tts::preload_local(&dir, &tts_id);
                    }
                });
            }
            {
                // Installs made before in-process recognition lack the speech-end detector.
                let handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    let (dir, client) = {
                        let st = handle.state::<AppState>();
                        let rt = st.runtime.lock().unwrap();
                        (std::path::PathBuf::from(&rt.config.voice.model_dir), st.http_client.clone())
                    };
                    if engine::voice_sherpa::runtime_dll(&dir).is_some()
                        && !engine::voice_live::silero_path(&dir).is_file()
                        && engine::voice::ensure_vad_model(&client, &dir).await.is_ok()
                    {
                        engine::voice_live::sync(&handle);
                    }
                });
            }

            register_all_shortcuts(&app_handle);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::set_mode,
            commands::set_model_tier,
            commands::set_docked,
            commands::toggle_panel,
            commands::close_panel,
            commands::set_active_session,
            commands::open_unread_session,
            commands::dismiss_unread_session,
            commands::hold_hook,
            commands::wave_tip_away,
            commands::set_panel_pinned,
            commands::set_temp_privacy,
            commands::clear_temp_privacy,
            commands::toggle_stealth,
            commands::trigger_manual_scan,
            commands::send_chat_message,
            commands::stop_chat_stream,
            commands::send_agent_message,
            commands::list_workspace_files,
            commands::set_thinking_level,
            commands::stage_dropped_paths,
            commands::knowledge_view,
            commands::knowledge_search_debug,
            commands::knowledge_list_docs,
            commands::knowledge_rebuild_source,
            commands::add_knowledge_sources,
            commands::remove_knowledge_source,
            commands::refresh_knowledge,
            commands::calendar_settings,
            commands::mcp_servers,
            commands::mcp_debug_view,
            commands::mcp_test_tool,
            commands::add_mcp_servers,
            commands::set_mcp_server_enabled,
            commands::remove_mcp_server,
            commands::restart_mcp_server,
            commands::set_mcp_tool_rule,
            commands::always_allow_tool,
            commands::set_calendar_alert,
            commands::set_calendar_sync,
            commands::add_calendar_feed,
            commands::remove_calendar_feed,
            commands::refresh_calendar_feeds,
            commands::calendar_events,
            commands::calendar_event,
            commands::save_calendar_event,
            commands::delete_calendar_event,
            commands::clipboard_file_paths,
            commands::save_pasted_image,
            commands::compact_session,
            commands::export_session,
            commands::rewind_session,
            commands::session_changes,
            commands::last_run_changes,
            commands::session_agent,
            commands::detail_answer,
            commands::check_update,
            commands::list_update_releases,
            commands::install_update,
            commands::add_reminder,
            commands::list_reminders,
            commands::set_reminder_repeat,
            commands::complete_reminder,
            commands::today_brief,
            commands::today_insight,
            commands::today_should_open,
            commands::today_settings,
            commands::set_today_location,
            commands::set_today_on_open,
            commands::search_places,
            commands::detect_place,
            commands::cancel_reminders,
            commands::snooze_reminder,
            commands::update_reminder,
            commands::list_routines,
            commands::save_routine,
            commands::set_routine_enabled,
            commands::delete_routine,
            commands::run_routine,
            commands::list_artifacts,
            commands::save_artifact,
            commands::delete_artifact,
            commands::list_pending_cards,
            commands::activity_pulse,
            commands::scan_decisions,
            commands::list_bots,
            commands::save_bot,
            commands::delete_bot,
            commands::save_meeting_minutes,
            commands::open_workspace,
            commands::take_workspace_session,
            commands::open_panel_settings,
            commands::open_workspace_settings,
            commands::take_workspace_settings,
            commands::open_session_in_panel,
            commands::stop_side_stream,
            commands::list_backups,
            commands::delete_backup,
            commands::detect_hardware,
            commands::list_local_models,
            commands::probe_local_model_endpoints,
            commands::read_ui_elements_cmd,
            commands::create_backup,
            commands::restore_backup,
            commands::node_view,
            commands::node_save_config,
            commands::node_dispatch_task,
            commands::node_sync_results,
            commands::node_sync_routines,
            commands::node_sync_backup,
            commands::list_projects,
            commands::save_project,
            commands::set_project_archived,
            commands::delete_project,
            commands::assign_session_project,
            commands::list_project_memories,
            commands::add_project_memory,
            commands::forget_project_memory,
            commands::ledger_query_statistics,
            commands::ledger_query_heatmap,
            commands::ledger_weekday_heatmap,
            commands::ledger_session_list,
            commands::ledger_session_detail,
            commands::get_recent_screen_scans,
            commands::ledger_recent_tokens,
            commands::ledger_export,
            commands::pricing_list,
            commands::pricing_builtin,
            commands::list_bot_threads,
            commands::send_to_bot,
            commands::pricing_upsert,
            commands::pricing_delete,
            commands::list_model_profiles,
            commands::save_model_profile,
            commands::switch_model_profile,
            commands::delete_model_profile,
            commands::set_backup_profile,
            commands::start_recording,
            commands::stop_recording,
            commands::recording_state,
            commands::list_lessons,
            commands::save_lesson,
            commands::delete_lesson,
            commands::run_lesson,
            commands::steer_agent,
            commands::list_agent_checkpoints,
            commands::resume_agent_checkpoint,
            commands::dismiss_agent_checkpoint,
            commands::side_question,
            commands::context_usage,
            commands::respond_agent_tool,
            commands::reply_agent_question,
            commands::browser_open,
            commands::browser_bounds,
            commands::browser_navigate,
            commands::browser_state,
            commands::browser_panel,
            commands::browser_takeover,
            commands::browser_new_tab,
            commands::browser_switch_tab,
            commands::browser_close_tab,
            commands::browser_extract,
            commands::browser_clip_knowledge,
            commands::browser_clip_note,
            commands::browser_set_context,
            commands::browser_open_external,
            commands::start_team,
            commands::stop_team,
            commands::steer_team,
            commands::delete_team,
            commands::open_group,
            commands::say_in_group,
            commands::change_group,
            commands::retry_team_task,
            commands::save_team_artifact,
            commands::export_template_pack,
            commands::export_skill_pack,
            commands::import_template_pack,
            commands::list_skills,
            commands::save_skill,
            commands::delete_skill,
            commands::set_skill_agent_installed,
            commands::set_bot_skill_installed,
            commands::set_bot_skills,
            commands::mcp_catalog,
            commands::install_mcp_catalog_server,
            commands::stop_mcp_server,
            commands::mcp_call_logs,
            commands::clear_mcp_call_logs,
            commands::list_teams,
            commands::team_board,
            commands::resolve_tool_card,
            commands::set_agent_enabled,
            commands::get_session_messages_cmd,
            commands::dismiss_hook,
            commands::preview_capsule_state,
            commands::update_capsule_hit_rects,
            commands::set_capsule_window_size,
            commands::consume_dropped_input,
            commands::get_config,
            commands::save_config,
            commands::list_sessions_cmd,
            commands::toggle_session_pin_cmd,
            commands::delete_session_cmd,
            commands::rename_session_cmd,
            commands::truncate_session_messages_cmd,
            commands::set_focus_timer,
            commands::save_markdown_export,
            commands::list_memories_cmd,
            commands::upsert_memory_cmd,
            commands::delete_memory_cmd,
            commands::get_today_usage_cmd,
            commands::respond_approval,
            commands::preview_approval_proposal,
            commands::dispatch_async_deep_task,
            commands::submit_negative_feedback,
            commands::get_life_overview,
            commands::add_life_note,
            commands::toggle_life_note,
            commands::clear_done_life_notes,
            commands::delete_life_note,
            commands::update_life_note,
            commands::update_life_todo,
            commands::convert_note_to_reminder,
            commands::add_habit,
            commands::toggle_habit,
            commands::delete_habit,
            commands::update_habit,
            commands::add_countdown,
            commands::delete_countdown,
            commands::update_countdown,
            commands::roll_countdown_next_month,
            commands::dismiss_auto_care,
            commands::generate_evening_summary,
            commands::get_voice_status,
            commands::save_voice_config,
            commands::download_voice_model,
            commands::uninstall_voice_model,
            commands::migrate_voice_models,
            commands::open_voice_model_dir,
            commands::voice_start,
            commands::voice_finish,
            commands::voice_cancel,
            commands::voice_speak,
            commands::voice_preview_tts,
            commands::voice_stop_speaking,
            commands::voice_is_speaking,
            commands::voice_end_visual,
            commands::list_mic_devices,
            commands::calibrate_microphone,
            commands::voice_retranscribe,
            commands::set_voice_duplex,
            commands::voice_continue_duplex,
            commands::start_live_transcript,
            commands::stop_live_transcript,
            commands::read_clipboard_text,
            commands::set_orb_anchor,
            commands::move_capsule_free,
            commands::snap_capsule_corner,
            commands::set_interaction_mode,
            commands::get_use_api_config,
            commands::save_use_api_config,
            commands::test_use_api_connection,
            commands::pause_computer_use_task,
            commands::resume_computer_use_task,
            commands::abort_computer_use_task,
            commands::respond_computer_use_approval,
            commands::live_peer_wanted,
            commands::live_peer_answer,
            commands::live_peer_up,
            commands::live_peer_heard,
            commands::live_peer_down,
            commands::get_computer_use_status,
            commands::list_annotations,
            commands::voice_rewrite_apply,
            commands::list_sync_accounts,
            commands::start_oauth_connect,
            commands::one_click_sign_ins,
            commands::cancel_oauth_connect,
            commands::connect_icloud_account,
            commands::disconnect_sync_account,
            commands::update_sync_selections,
            commands::get_default_sync_targets,
            commands::set_default_sync_targets,
            commands::sync_external_account,
            commands::sync_all_external_accounts,
            commands::list_synced_tasks,
            commands::get_domain_permissions,
            commands::save_domain_permissions,
            commands::set_mcp_server_crud_rules,
            commands::get_selection_menu_config,
            commands::save_selection_menu_config,
            commands::get_bots_talk,
            commands::save_bots_talk,
            commands::get_notify_config,
            commands::save_notify_config,
            commands::notifications_blocked,
            commands::try_notification,
            commands::open_notification_settings,
            commands::test_selection_translate_engines,
            commands::selection_latest_payload,
            commands::selection_translate,
            commands::selection_ai_stream,
            commands::selection_resize,
            commands::selection_set_pinned,
            commands::selection_hide,
            commands::selection_copy_text,
            commands::selection_open_followup,
            commands::start_computer_use_task_with_tier,
            commands::set_control_safety_tier,
            commands::toggle_control_voice,
            commands::resize_skydive_bar,
            commands::close_skydive_mode,
            commands::list_control_audit_logs,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Glimpse")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                engine::computer_use::abort_run(app);
                win::window_coordinator::shutdown_cleanup(app);
                // A server that ignores its closed stdin would outlive Glimpse.
                let hub = app.state::<engine::mcp::McpHub>();
                tauri::async_runtime::block_on(async {
                    let _ = tokio::time::timeout(std::time::Duration::from_millis(1200), hub.stop_all()).await;
                });
            }
        });
}
