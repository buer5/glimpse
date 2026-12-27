//! Samples which app is in front for the activity pulse (`storage::activity`). Nothing is noted
//! while the user is away, the screen is locked, Glimpse is told to look away, or the window is
//! on the privacy list.

use crate::state::AppState;
use crate::storage::config::AppMode;
use crate::win::capture::{check_privacy_blacklist, get_foreground_context, is_lock_screen};
use crate::win::input_monitor::get_system_idle_ms;
use crate::storage::room;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const SAMPLE_EVERY: Duration = Duration::from_secs(15);
/// While the drive stays full.
const TELL_AGAIN: Duration = Duration::from_secs(3 * 3600);

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut told: Option<Instant> = None;
        loop {
            tokio::time::sleep(SAMPLE_EVERY).await;
            if room::is_low() {
                if told.is_none_or(|t| t.elapsed() >= TELL_AGAIN) {
                    told = Some(Instant::now());
                    let line = format!("{}，先不记扫屏和知识库了，腾点空间吧", room::describe());
                    crate::storage::logs::append("app", &line);
                    crate::state::show_hook_phrase(&app, line, 20);
                }
                continue;
            }
            told = None;
            if get_system_idle_ms() >= crate::engine::state_machine::AFK_THRESHOLD_MS {
                continue;
            }
            let st = app.state::<AppState>();
            let (procs, keywords) = {
                let rt = st.runtime.lock().unwrap();
                if rt.config.mode != AppMode::NormalScan || rt.stealth_hidden || rt.temp_privacy_until.is_some() {
                    continue;
                }
                (rt.config.blacklist_processes.clone(), rt.config.blacklist_keywords.clone())
            };
            let Ok(fg) = get_foreground_context() else { continue };
            if fg.app_name == "unknown" || is_lock_screen(&fg.app_name) {
                continue;
            }
            if check_privacy_blacklist(&fg.app_name, &fg.window_title, &procs, &keywords).is_some() {
                continue;
            }
            let now = chrono::Utc::now().timestamp();
            let noted = crate::storage::activity::note_activity(&st.db.lock().unwrap(), &fg.app_name, now);
            if let Err(e) = noted {
                crate::storage::logs::append("app", &format!("activity: {e}"));
            }
        }
    });
}
