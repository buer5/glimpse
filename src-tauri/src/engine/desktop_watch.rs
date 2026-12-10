//! Picks the window on another virtual desktop, if any, that is worth a look right now. A
//! window earns one when something happened there while the user was away: its title changed
//! and has since settled (a build, a download or an agent finished), or it appeared there (a
//! dialog waiting for an answer). Each window is looked at once per title, and chat apps,
//! music players and video or shopping pages are left alone: their titles change all the time.

use std::collections::HashMap;

/// A title still changing (a spinner, a progress count) is work in progress; it is looked at
/// once it has stayed the same this long.
const SETTLE_SECS: i64 = 20;
/// A change older than this is stale news.
const EVENT_TTL_SECS: i64 = 30 * 60;
/// At most one look at another desktop this often.
const MIN_GAP_SECS: i64 = 120;
/// At most one look at the same window this often: a page whose title follows what it plays
/// would otherwise cost a model call on every change.
const WINDOW_COOLDOWN_SECS: i64 = 10 * 60;

/// Where a window on another desktop is.
#[derive(Debug, Clone, PartialEq)]
pub struct Elsewhere {
    /// Position in Task View, from 1; 0 when Explorer does not list the desktop.
    pub number: usize,
    /// The name the user gave the desktop.
    pub name: Option<String>,
}

impl Elsewhere {
    /// "桌面 2", short enough for the orb's bubble.
    pub fn short(&self) -> String {
        if self.number == 0 {
            "另一个桌面".to_string()
        } else {
            format!("桌面 {}", self.number)
        }
    }

    /// "桌面 2「写作」" when the desktop has a name.
    pub fn full(&self) -> String {
        match &self.name {
            Some(name) => format!("{}「{name}」", self.short()),
            None => self.short(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DesktopWindow {
    pub hwnd: isize,
    pub app_name: String,
    pub title: String,
    /// `None` when the window is on the current desktop.
    pub elsewhere: Option<Elsewhere>,
}

#[derive(Debug)]
struct Watched {
    title: String,
    /// Since when the window has been off the current desktop.
    away_since: Option<i64>,
    /// When its title last changed, or it appeared, while it was away.
    changed_at: Option<i64>,
    /// The title it had when it was last looked at, and when that was.
    looked_at: Option<(String, i64)>,
}

#[derive(Debug, Default)]
pub struct DesktopWatch {
    windows: HashMap<isize, Watched>,
    /// The first listing only sets the baseline: what was already there is no news.
    primed: bool,
    last_look_at: i64,
}

const NOISY_APPS: &[&str] = &[
    "wechat.exe", "weixin.exe", "wxwork.exe", "qq.exe", "tim.exe", "telegram.exe", "whatsapp.exe",
    "discord.exe", "slack.exe", "teams.exe", "ms-teams.exe", "dingtalk.exe", "feishu.exe", "lark.exe",
    "line.exe", "signal.exe", "spotify.exe", "cloudmusic.exe", "qqmusic.exe", "kugou.exe",
    "potplayermini64.exe", "vlc.exe", "mpv.exe",
];

const WORK_APPS: &[&str] = &[
    "windowsterminal.exe", "powershell.exe", "pwsh.exe", "cmd.exe", "conhost.exe", "wezterm-gui.exe",
    "alacritty.exe", "code.exe", "cursor.exe", "windsurf.exe", "antigravity.exe", "idea64.exe",
    "pycharm64.exe", "clion64.exe", "rustrover64.exe", "devenv.exe", "obs64.exe", "blender.exe",
    "handbrake.exe", "resolve.exe", "adobe premiere pro.exe", "afterfx.exe", "docker desktop.exe",
    "steam.exe", "idman.exe", "qbittorrent.exe", "thunder.exe",
];

const BROWSERS: &[&str] = &["chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "arc.exe", "opera.exe", "vivaldi.exe"];

/// Words in a title that read like a result or a wait for the user.
const STATUS_WORDS: &[&str] = &[
    "完成", "成功", "失败", "错误", "出错", "异常", "中断", "停止", "等待", "确认", "需要", "error", "fail",
    "done", "finish", "complete", "success", "waiting", "stopped", "crash", "exception", "✓", "✔", "✅", "✗",
    "✘", "❌", "⚠",
];

fn is_noisy(app_name: &str, title: &str) -> bool {
    let app = app_name.to_lowercase();
    NOISY_APPS.contains(&app.as_str()) || crate::win::capture::classify_scene(app_name, title) == "冲浪"
}

fn kind_weight(app_name: &str) -> i32 {
    let app = app_name.to_lowercase();
    if WORK_APPS.contains(&app.as_str()) {
        30
    } else if BROWSERS.contains(&app.as_str()) {
        15
    } else {
        10
    }
}

fn has_status_words(title: &str) -> bool {
    let lower = title.to_lowercase();
    STATUS_WORDS.iter().any(|w| lower.contains(w))
}

impl DesktopWatch {
    /// Takes in the current listing of top-level windows across all desktops.
    pub fn observe(&mut self, windows: &[DesktopWindow], now: i64) {
        self.windows.retain(|hwnd, _| windows.iter().any(|w| w.hwnd == *hwnd));
        for w in windows {
            let primed = self.primed;
            let seen = self.windows.entry(w.hwnd).or_insert_with(|| Watched {
                title: w.title.clone(),
                away_since: w.elsewhere.as_ref().map(|_| now),
                changed_at: (primed && w.elsewhere.is_some()).then_some(now),
                looked_at: None,
            });
            match (&w.elsewhere, seen.away_since) {
                // In front of the user again: whatever changed there, they can see it.
                (None, _) => {
                    seen.away_since = None;
                    seen.changed_at = None;
                }
                (Some(_), None) => seen.away_since = Some(now),
                (Some(_), Some(_)) => {}
            }
            if seen.title != w.title {
                // A change seen in the same listing that found the window gone is from before
                // the user left it.
                if seen.away_since.is_some_and(|since| since < now) {
                    seen.changed_at = Some(now);
                }
                seen.title = w.title.clone();
            }
        }
        self.primed = true;
    }

    /// The window to look at now, if any: one with settled news, preferring work apps, titles
    /// that read like a result, and apps the user was in lately.
    pub fn pick<'a>(&self, windows: &'a [DesktopWindow], recent_apps: &[String], now: i64) -> Option<&'a DesktopWindow> {
        if now - self.last_look_at < MIN_GAP_SECS {
            return None;
        }
        windows
            .iter()
            .filter(|w| w.elsewhere.is_some() && !is_noisy(&w.app_name, &w.title))
            .filter_map(|w| {
                let seen = self.windows.get(&w.hwnd)?;
                let changed_at = seen.changed_at?;
                let age = now - changed_at;
                let looked_lately = seen
                    .looked_at
                    .as_ref()
                    .is_some_and(|(title, at)| *title == w.title || now - at < WINDOW_COOLDOWN_SECS);
                if age < SETTLE_SECS || age > EVENT_TTL_SECS || looked_lately {
                    return None;
                }
                let mut score = kind_weight(&w.app_name);
                if has_status_words(&w.title) {
                    score += 30;
                }
                if recent_apps.iter().any(|a| a.eq_ignore_ascii_case(&w.app_name)) {
                    score += 10;
                }
                Some((w, (score, changed_at)))
            })
            .max_by_key(|(_, rank)| *rank)
            .map(|(w, _)| w)
    }

    /// Records a look at `hwnd` with the title it had then.
    pub fn mark_looked(&mut self, hwnd: isize, title: &str, now: i64) {
        self.last_look_at = now;
        if let Some(seen) = self.windows.get_mut(&hwnd) {
            seen.looked_at = Some((title.to_string(), now));
            seen.changed_at = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(hwnd: isize, app: &str, title: &str) -> DesktopWindow {
        DesktopWindow { hwnd, app_name: app.into(), title: title.into(), elsewhere: None }
    }

    fn away(hwnd: isize, app: &str, title: &str) -> DesktopWindow {
        DesktopWindow {
            hwnd,
            app_name: app.into(),
            title: title.into(),
            elsewhere: Some(Elsewhere { number: 2, name: None }),
        }
    }

    #[test]
    fn labels_desktops_by_number_and_name() {
        assert_eq!(Elsewhere { number: 2, name: None }.full(), "桌面 2");
        let named = Elsewhere { number: 3, name: Some("写作".into()) };
        assert_eq!(named.short(), "桌面 3");
        assert_eq!(named.full(), "桌面 3「写作」");
        assert_eq!(Elsewhere { number: 0, name: None }.short(), "另一个桌面");
    }

    #[test]
    fn a_settled_change_while_away_is_picked_once() {
        let mut watch = DesktopWatch::default();
        // The user starts a build on this desktop, then moves to another one.
        watch.observe(&[here(1, "WindowsTerminal.exe", "npm run build")], 1_000);
        watch.observe(&[away(1, "WindowsTerminal.exe", "npm run build")], 1_010);
        assert!(watch.pick(&[away(1, "WindowsTerminal.exe", "npm run build")], &[], 1_200).is_none());

        // The build ends; the title is still settling at first.
        let done = [away(1, "WindowsTerminal.exe", "Build failed · PowerShell")];
        watch.observe(&done, 1_300);
        assert!(watch.pick(&done, &[], 1_310).is_none());
        assert_eq!(watch.pick(&done, &[], 1_330).map(|w| w.hwnd), Some(1));

        watch.mark_looked(1, "Build failed · PowerShell", 1_330);
        assert!(watch.pick(&done, &[], 1_600).is_none());
    }

    #[test]
    fn changes_the_user_saw_and_stale_ones_are_skipped() {
        let mut watch = DesktopWatch::default();
        watch.observe(&[here(1, "Code.exe", "main.rs")], 1_000);
        // Changed while still in front of the user, then the user left.
        watch.observe(&[here(1, "Code.exe", "lib.rs")], 1_010);
        watch.observe(&[away(1, "Code.exe", "lib.rs")], 1_020);
        assert!(watch.pick(&[away(1, "Code.exe", "lib.rs")], &[], 1_500).is_none());

        // A change long ago is no longer news.
        watch.observe(&[away(1, "Code.exe", "lib.rs ✓")], 1_600);
        assert!(watch.pick(&[away(1, "Code.exe", "lib.rs ✓")], &[], 1_600 + EVENT_TTL_SECS + 1).is_none());

        // Coming back to it clears the news.
        watch.observe(&[away(1, "Code.exe", "lib.rs ✗")], 4_000);
        watch.observe(&[here(1, "Code.exe", "lib.rs ✗")], 4_010);
        assert!(watch.pick(&[here(1, "Code.exe", "lib.rs ✗")], &[], 4_100).is_none());
    }

    #[test]
    fn a_window_that_appears_elsewhere_is_news_but_the_first_listing_is_not() {
        let mut watch = DesktopWatch::default();
        let first = [away(1, "WindowsTerminal.exe", "Build failed")];
        watch.observe(&first, 1_000);
        assert!(watch.pick(&first, &[], 1_100).is_none());

        let later = [away(1, "WindowsTerminal.exe", "Build failed"), away(2, "setup.exe", "安装完成")];
        watch.observe(&later, 1_200);
        assert_eq!(watch.pick(&later, &[], 1_230).map(|w| w.hwnd), Some(2));
    }

    #[test]
    fn prefers_work_apps_results_and_recent_apps_and_skips_noisy_ones() {
        let mut watch = DesktopWatch::default();
        let before = [
            away(1, "msedge.exe", "文档 - 草稿"),
            away(2, "WindowsTerminal.exe", "cargo test"),
            away(3, "WeChat.exe", "微信"),
            away(4, "chrome.exe", "某视频 - bilibili"),
            away(5, "notepad.exe", "笔记.txt"),
        ];
        watch.observe(&before, 1_000);
        let after = [
            away(1, "msedge.exe", "文档 - 已保存"),
            away(2, "WindowsTerminal.exe", "cargo test ✓ done"),
            away(3, "WeChat.exe", "微信(3)"),
            away(4, "chrome.exe", "下一个视频 - bilibili"),
            away(5, "notepad.exe", "*笔记.txt"),
        ];
        watch.observe(&after, 1_100);
        assert_eq!(watch.pick(&after, &[], 1_200).map(|w| w.hwnd), Some(2));
        watch.mark_looked(2, "cargo test ✓ done", 1_200);

        // Next look waits for the gap; then the browser the user was in lately beats Notepad.
        assert!(watch.pick(&after, &["msedge.exe".into()], 1_250).is_none());
        let next = watch.pick(&after, &["msedge.exe".into()], 1_200 + MIN_GAP_SECS);
        assert_eq!(next.map(|w| w.hwnd), Some(1));
        watch.mark_looked(1, "文档 - 已保存", 1_200 + MIN_GAP_SECS);
        let last = watch.pick(&after, &[], 1_200 + 2 * MIN_GAP_SECS);
        assert_eq!(last.map(|w| w.hwnd), Some(5));
    }

    #[test]
    fn a_window_is_looked_at_again_only_after_its_cooldown() {
        let mut watch = DesktopWatch::default();
        watch.observe(&[away(1, "msedge.exe", "第 1 首")], 1_000);
        watch.observe(&[away(1, "msedge.exe", "第 2 首")], 1_100);
        assert!(watch.pick(&[away(1, "msedge.exe", "第 2 首")], &[], 1_200).is_some());
        watch.mark_looked(1, "第 2 首", 1_200);

        let next = [away(1, "msedge.exe", "第 3 首")];
        watch.observe(&next, 1_400);
        assert!(watch.pick(&next, &[], 1_500).is_none());
        // A change after the cooldown is news again.
        let later = [away(1, "msedge.exe", "第 4 首")];
        watch.observe(&later, 1_200 + WINDOW_COOLDOWN_SECS);
        assert!(watch.pick(&later, &[], 1_200 + WINDOW_COOLDOWN_SECS + SETTLE_SECS).is_some());
    }

    #[test]
    fn closed_windows_are_forgotten() {
        let mut watch = DesktopWatch::default();
        watch.observe(&[away(1, "cmd.exe", "a"), away(2, "cmd.exe", "b")], 1_000);
        watch.observe(&[away(2, "cmd.exe", "b")], 1_010);
        assert_eq!(watch.windows.len(), 1);
    }
}
