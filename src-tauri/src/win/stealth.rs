#[cfg(windows)]
use windows::Win32::{
    Foundation::{BOOL, CloseHandle, HWND, LPARAM, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
    UI::{
        Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN},
        WindowsAndMessaging::{
            EnumWindows, GetForegroundWindow, GetWindowRect, GetWindowTextLengthW,
            GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, IsZoomed,
        },
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvironmentStatus {
    Normal,
    ScreenSharingOrRecording(String),
    FullscreenGame,
    FullscreenVideo,
}

pub fn is_share_indicator_title(title: &str) -> bool {
    let t = title.to_lowercase();
    let indicators = [
        "正在共享屏幕",
        "正在共享您的屏幕",
        "屏幕共享中",
        "屏幕录制",
        "正在录制",
        "you are screen sharing",
        "is sharing your screen",
        "is sharing a window",
        "screen sharing",
    ];
    indicators.iter().any(|k| t.contains(k))
}

pub fn is_active_recorder_process(proc_name: &str) -> bool {
    let p = proc_name.to_lowercase();
    matches!(p.as_str(), "bdcam.exe" | "camrecorder.exe")
}

pub fn is_floating_indicator_size(rect: (i32, i32, i32, i32)) -> bool {
    let w = rect.2 - rect.0;
    let h = rect.3 - rect.1;
    w > 40 && w <= 760 && h > 16 && h <= 160
}

pub fn is_video_or_browser_app(proc_name: &str) -> bool {
    let p = proc_name.to_lowercase();
    matches!(
        p.as_str(),
        "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "brave.exe"
            | "arc.exe"
            | "potplayermini64.exe"
            | "potplayermini.exe"
            | "vlc.exe"
            | "mpv.exe"
            | "bilibili.exe"
            | "wmplayer.exe"
            | "iexplore.exe"
    )
}

pub fn is_desktop_work_app(proc_name: &str) -> bool {
    let p = proc_name.to_lowercase();
    matches!(
        p.as_str(),
        "code.exe"
            | "cursor.exe"
            | "antigravity.exe"
            | "idea64.exe"
            | "pycharm64.exe"
            | "clion64.exe"
            | "goland64.exe"
            | "rustrover64.exe"
            | "devenv.exe"
            | "windowsterminal.exe"
            | "wezterm-gui.exe"
            | "alacritty.exe"
            | "obsidian.exe"
            | "notion.exe"
            | "wechat.exe"
            | "weixin.exe"
            | "qq.exe"
            | "dingtalk.exe"
            | "feishu.exe"
            | "lark.exe"
            | "slack.exe"
            | "discord.exe"
            | "telegram.exe"
            | "wps.exe"
            | "winword.exe"
            | "excel.exe"
            | "powerpnt.exe"
    )
}

pub fn is_fullscreen_rect(win_rect: (i32, i32, i32, i32), mon_rect: (i32, i32, i32, i32)) -> bool {
    let ww = (win_rect.2 - win_rect.0).max(0);
    let wh = (win_rect.3 - win_rect.1).max(0);
    let mw = (mon_rect.2 - mon_rect.0).max(1);
    let mh = (mon_rect.3 - mon_rect.1).max(1);
    (ww as f64) >= (mw as f64) * 0.98 && (wh as f64) >= (mh as f64) * 0.98
}

#[cfg(windows)]
fn get_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 2];
        let copied = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

#[cfg(windows)]
fn get_proc_name(hwnd: HWND) -> String {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return String::new();
        }
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = vec![0u16; 512];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(handle);
        if ok.is_err() || size == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        std::path::Path::new(&full)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or(full)
    }
}

#[cfg(windows)]
struct ShareEnumState {
    reason: Option<String>,
}

#[cfg(windows)]
unsafe extern "system" fn enum_share_windows(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    let title = get_title(hwnd);
    if title.is_empty() || title.starts_with("Glimpse") {
        return BOOL(1);
    }
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return BOOL(1);
    }
    // Only treat compact floating toolbars as screen-sharing indicators (avoid false positives on browsers/editors)
    if is_floating_indicator_size((rect.left, rect.top, rect.right, rect.bottom))
        && is_share_indicator_title(&title)
    {
        let st = &mut *(lparam.0 as *mut ShareEnumState);
        st.reason = Some(format!("检测到共享/录制提示：{title}"));
        return BOOL(0);
    }
    let proc_lower = get_proc_name(hwnd).to_lowercase();
    if (proc_lower == "obs64.exe" || proc_lower == "obs32.exe")
        && (title.to_lowercase().contains("recording") || title.contains("录制"))
    {
        let st = &mut *(lparam.0 as *mut ShareEnumState);
        st.reason = Some("检测到 OBS 正在录制".to_string());
        return BOOL(0);
    }
    BOOL(1)
}

#[cfg(windows)]
fn detect_recorder_process() -> Option<String> {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return None;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = None;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                if is_active_recorder_process(&name) {
                    found = Some(format!("检测到录屏进程：{name}"));
                    break;
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

pub fn detect_environment_status() -> EnvironmentStatus {
    #[cfg(windows)]
    unsafe {
        let mut share_state = ShareEnumState { reason: None };
        let _ = EnumWindows(
            Some(enum_share_windows),
            LPARAM(&mut share_state as *mut _ as isize),
        );
        if let Some(reason) = share_state.reason {
            return EnvironmentStatus::ScreenSharingOrRecording(reason);
        }
        if let Some(proc_reason) = detect_recorder_process() {
            return EnvironmentStatus::ScreenSharingOrRecording(proc_reason);
        }

        if let Ok(quns) = SHQueryUserNotificationState() {
            if quns == QUNS_RUNNING_D3D_FULL_SCREEN {
                return EnvironmentStatus::FullscreenGame;
            }
        }

        let fg = GetForegroundWindow();
        if !fg.0.is_null() {
            let proc_name = get_proc_name(fg);
            let proc_lower = proc_name.to_lowercase();
            let title = get_title(fg);
            let is_shell = matches!(proc_lower.as_str(), "explorer.exe" | "shellexperiencehost.exe")
                || title.starts_with("Glimpse");

            if !is_shell && !proc_lower.is_empty() && !IsZoomed(fg).as_bool() {
                let mut wrect = RECT::default();
                if GetWindowRect(fg, &mut wrect).is_ok() {
                    let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
                    let mut mi = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if GetMonitorInfoW(monitor, &mut mi).as_bool() {
                        let m = mi.rcMonitor;
                        if is_fullscreen_rect(
                            (wrect.left, wrect.top, wrect.right, wrect.bottom),
                            (m.left, m.top, m.right, m.bottom),
                        ) {
                            if is_video_or_browser_app(&proc_name) {
                                return EnvironmentStatus::FullscreenVideo;
                            } else if !is_desktop_work_app(&proc_name) {
                                return EnvironmentStatus::FullscreenGame;
                            }
                        }
                    }
                }
            }
        }
    }

    EnvironmentStatus::Normal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_share_indicators_and_recorders() {
        assert!(is_share_indicator_title("腾讯会议 - 正在共享屏幕"));
        assert!(is_share_indicator_title("Zoom - You are screen sharing"));
        assert!(!is_share_indicator_title("Visual Studio Code"));
        assert!(is_floating_indicator_size((400, 10, 720, 56)));
        assert!(!is_floating_indicator_size((0, 0, 1920, 1080)));
        assert!(is_active_recorder_process("bdcam.exe"));
        assert!(!is_active_recorder_process("Code.exe"));
    }

    #[test]
    fn distinguishes_fullscreen_video_vs_game_apps() {
        assert!(is_fullscreen_rect((0, 0, 1920, 1080), (0, 0, 1920, 1080)));
        assert!(!is_fullscreen_rect((100, 100, 1200, 800), (0, 0, 1920, 1080)));
        assert!(is_video_or_browser_app("chrome.exe"));
        assert!(is_video_or_browser_app("PotPlayerMini64.exe"));
        assert!(!is_video_or_browser_app("eldenring.exe"));
    }

    #[test]
    fn desktop_work_apps_are_not_treated_as_fullscreen_games() {
        assert!(is_desktop_work_app("Code.exe"));
        assert!(is_desktop_work_app("WindowsTerminal.exe"));
        assert!(is_desktop_work_app("WeChat.exe"));
        assert!(!is_desktop_work_app("eldenring.exe"));
    }
}
