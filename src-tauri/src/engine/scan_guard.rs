//! Last checks on a background scan's tip before it interrupts the user. The scan prompt asks
//! for the same thing; these catch the tips that still only restate what the window already
//! shows, or repeat one given a moment ago.

use std::collections::{HashMap, HashSet, VecDeque};

/// Share of a hook's words that, all found in the window, make it a restatement.
const RESTATE_COVERAGE: f32 = 0.75;
/// Jaccard similarity at which a new hook says the same as an earlier one.
const REPEAT_SIMILARITY: f32 = 0.6;
/// How long a shown tip holds back ones like it.
const REPEAT_WINDOW_SECS: i64 = 45 * 60;
const RECENT_TIPS: usize = 12;

fn is_cjk(c: char) -> bool {
    matches!(c,
        '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}')
}

/// Words of `text` for overlap checks: Latin words of three or more letters, and pairs of CJK
/// characters, since Chinese has no spaces to split on. Short Latin words such as "AI" or "OK"
/// say too little to tell two lines apart.
fn words(text: &str) -> HashSet<String> {
    fn flush(latin: &mut String, cjk: &mut Vec<char>, out: &mut HashSet<String>) {
        if latin.chars().count() >= 3 {
            out.insert(latin.clone());
        }
        latin.clear();
        for pair in cjk.windows(2) {
            out.insert(pair.iter().collect());
        }
        cjk.clear();
    }
    let mut out = HashSet::new();
    let (mut latin, mut cjk) = (String::new(), Vec::new());
    for c in text.to_lowercase().chars() {
        if is_cjk(c) {
            if !latin.is_empty() {
                flush(&mut latin, &mut Vec::new(), &mut out);
            }
            cjk.push(c);
        } else if c.is_alphanumeric() {
            if !cjk.is_empty() {
                flush(&mut String::new(), &mut cjk, &mut out);
            }
            latin.push(c);
        } else {
            flush(&mut latin, &mut cjk, &mut out);
        }
    }
    flush(&mut latin, &mut cjk, &mut out);
    out
}

/// The hook only repeats what the window already says (its title and text): nearly all of its
/// words are there. A one-word hook is too short to judge.
pub fn restates_screen(hook: &str, screen_text: &str) -> bool {
    let hook_words = words(hook);
    if hook_words.len() < 2 {
        return false;
    }
    let screen = words(screen_text);
    let found = hook_words.iter().filter(|w| screen.contains(*w)).count();
    found as f32 >= hook_words.len() as f32 * RESTATE_COVERAGE
}

/// Lowercased with whitespace removed, so text quoted from the window matches it however the
/// model spaced it.
fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect()
}

/// Code spans and fenced blocks of a reply, without their backticks.
fn code_spans(reply: &str) -> Vec<&str> {
    let mut spans = Vec::new();
    let mut rest = reply;
    while let Some(start) = rest.find('`') {
        let fence = if rest[start..].starts_with("```") { "```" } else { "`" };
        let body_start = start + fence.len();
        let Some(len) = rest[body_start..].find(fence) else { break };
        let body = &rest[body_start..body_start + len];
        // A fence's first line names the language.
        let body = if fence == "```" { body.split_once('\n').map_or(body, |(_, code)| code) } else { body };
        spans.push(body);
        rest = &rest[body_start + len + fence.len()..];
    }
    spans
}

/// The tip hands the user something to act on that the window does not already show: a
/// command or code of its own, a copy or link button, a reminder, or an issue for the agent.
/// Such a tip is worth showing even when its hook names something already on screen.
pub fn has_concrete_help(reply: &str, screen_text: &str) -> bool {
    let screen = squeeze(screen_text);
    let novel = |s: &str| {
        let s = squeeze(s);
        s.chars().count() >= 3 && !screen.contains(&s)
    };
    let mut lines = reply.lines().map(str::trim_start);
    if lines.any(|l| l.starts_with("REMIND:") || l.starts_with("ISSUE:")) {
        return true;
    }
    let action_adds = reply.lines().filter_map(|l| l.trim_start().strip_prefix("ACTION:")).any(|a| {
        let mut parts = a.splitn(3, '|');
        let kind = parts.next().unwrap_or_default().trim();
        let payload = parts.nth(1).unwrap_or_default();
        matches!(kind, "copy" | "open_url") && novel(payload)
    });
    action_adds || code_spans(reply).into_iter().any(novel)
}

/// Hooks of the tips shown lately, to keep the same point from coming up again and again.
#[derive(Debug, Default)]
pub struct RecentTips {
    tips: VecDeque<(i64, HashSet<String>)>,
}

impl RecentTips {
    /// A tip shown in the last 45 minutes made nearly the same point.
    pub fn repeats(&self, hook: &str, now: i64) -> bool {
        let new = words(hook);
        if new.len() < 2 {
            return false;
        }
        self.tips.iter().filter(|(at, _)| now - at < REPEAT_WINDOW_SECS).any(|(_, old)| {
            let shared = new.intersection(old).count() as f32;
            shared >= (new.union(old).count() as f32) * REPEAT_SIMILARITY
        })
    }

    pub fn record(&mut self, hook: &str, now: i64) {
        if self.tips.len() == RECENT_TIPS {
            self.tips.pop_front();
        }
        self.tips.push_back((now, words(hook)));
    }
}

/// Windows the model had nothing to say about. They are asked about less and less often, and one that is read as text
/// only once something new stands in it.
#[derive(Debug, Default)]
pub struct QuietWindows {
    seen: HashMap<(String, String), Quiet>,
}

#[derive(Debug)]
struct Quiet {
    times: u32,
    asked: i64,
    /// Its words then, and how often they spoke of trouble. Empty when it was looked at as a picture.
    words: HashSet<String>,
    trouble: usize,
}

const TROUBLE: &[&str] = &[
    "error", "failed", "failure", "exception", "panic", "denied", "timeout", "timed out", "fatal", "错误", "失败", "报错", "异常", "超时", "拒绝", "中断",
];

fn trouble_in(text: &str) -> usize {
    let text = text.to_lowercase();
    TROUBLE.iter().map(|w| text.matches(w).count()).sum()
}

/// Counters, times and spinners in a title do not make it another window.
fn window_key(app: &str, title: &str) -> (String, String) {
    (app.to_lowercase(), title.chars().filter(|c| c.is_alphabetic()).flat_map(char::to_lowercase).collect())
}

impl QuietWindows {
    /// It was quiet the last times, so it can wait a little longer.
    pub fn rests(&self, app: &str, title: &str, now: i64) -> bool {
        const FIRST_REST_SECS: i64 = 5 * 60;
        const LONGEST_REST_SECS: i64 = 30 * 60;
        self.seen.get(&window_key(app, title)).is_some_and(|q| {
            q.times >= 2 && now - q.asked < (FIRST_REST_SECS << (q.times - 2).min(8)).min(LONGEST_REST_SECS)
        })
    }

    /// Hardly a word in it is new since it was quiet, and there is no new trouble.
    pub fn says_nothing_new(&self, app: &str, title: &str, text: &str) -> bool {
        const NEW_SHARE: f32 = 0.1;
        let Some(q) = self.seen.get(&window_key(app, title)).filter(|q| !q.words.is_empty()) else { return false };
        let words = words(text);
        let new = words.difference(&q.words).count();
        trouble_in(text) <= q.trouble && (new as f32) < words.len() as f32 * NEW_SHARE
    }

    pub fn was_quiet(&mut self, app: &str, title: &str, text: Option<&str>, now: i64) {
        const FORGET_AFTER_SECS: i64 = 2 * 3600;
        self.seen.retain(|_, q| now - q.asked < FORGET_AFTER_SECS);
        let q = self.seen.entry(window_key(app, title)).or_insert(Quiet { times: 0, asked: now, words: HashSet::new(), trouble: 0 });
        q.times += 1;
        q.asked = now;
        q.words = text.map(words).unwrap_or_default();
        q.trouble = text.map_or(0, trouble_in);
    }

    /// There was something to say, so it is worth looking again soon.
    pub fn spoke(&mut self, app: &str, title: &str) {
        self.seen.remove(&window_key(app, title));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_stays_quiet_is_asked_about_less_often() {
        let mut quiet = QuietWindows::default();
        let (app, title) = ("WindowsTerminal.exe", "build (3)");
        quiet.was_quiet(app, title, None, 0);
        assert!(!quiet.rests(app, title, 10));
        quiet.was_quiet(app, title, None, 140);
        // The number in the title goes up, and it is still the same window.
        assert!(quiet.rests(app, "build (4)", 400) && !quiet.rests(app, title, 441));
        assert!(!quiet.rests(app, "other project", 400));
        for i in 1..20 {
            quiet.was_quiet(app, title, None, 140 + i);
        }
        assert!(quiet.rests(app, title, 1900) && !quiet.rests(app, title, 159 + 1800));
        quiet.spoke(app, title);
        assert!(!quiet.rests(app, title, 200));
    }

    #[test]
    fn text_is_asked_about_again_once_something_new_stands_in_it() {
        let mut quiet = QuietWindows::default();
        let before: String = (0..60).map(|i| format!("compiling crate{i:03} ")).collect();
        assert!(!quiet.says_nothing_new("t", "b", &before));
        quiet.was_quiet("t", "b", Some(&before), 0);
        assert!(quiet.says_nothing_new("t", "b", &format!("{before} compiling crate061")));
        assert!(!quiet.says_nothing_new("t", "b", &format!("{before} error: mismatched types")));
        let more: String = (100..120).map(|i| format!("linking part{i} ")).collect();
        assert!(!quiet.says_nothing_new("t", "b", &format!("{before} {more}")));
        // Trouble that was there already is not news.
        quiet.was_quiet("t", "b", Some(&format!("{before} error: mismatched types")), 9);
        assert!(quiet.says_nothing_new("t", "b", &format!("{before} error: mismatched types")));
        assert!(!quiet.says_nothing_new("t", "b", &format!("{before} error: mismatched types error: again")));
    }

    const QUOTA_PAGE: &str = "某 AI 助手 - 对话\n额度不足，请升级套餐以继续使用\n升级套餐\n新对话\n[输入框·发消息] ";

    #[test]
    fn a_hook_echoing_a_banner_is_a_restatement() {
        assert!(restates_screen("AI额度不足", QUOTA_PAGE));
        assert!(restates_screen("额度不足 请升级", QUOTA_PAGE));
        // The model's own point is not on screen.
        assert!(!restates_screen("换用备用模型", QUOTA_PAGE));
        assert!(!restates_screen("额度今晚重置", QUOTA_PAGE));
        // A single word is too little to judge either way.
        assert!(!restates_screen("额度", QUOTA_PAGE));
        assert!(restates_screen("Build failed", "error: Build failed with 2 errors"));
        assert!(!restates_screen("Missing semicolon", "error: Build failed with 2 errors"));
    }

    #[test]
    fn quoting_the_window_is_not_help_but_new_code_is() {
        let echo = "HOOK:AI额度不足\n页面顶部提示 `额度不足，请升级套餐`。\n- 点右上角「升级套餐」购买更多额度\n- 或等额度重置后再用";
        assert!(!has_concrete_help(echo, QUOTA_PAGE));
        let fix = "HOOK:缺少 derive 特性\n把依赖改成 `serde = { version = \"1\", features = [\"derive\"] }`";
        assert!(has_concrete_help(fix, "error: cannot find derive macro `Serialize`"));
        let fenced = "HOOK:端口被占用\n```powershell\nGet-NetTCPConnection -LocalPort 3000\n```";
        assert!(has_concrete_help(fenced, "Error: listen EADDRINUSE: address already in use :::3000"));
        let copy_on_screen = "HOOK:额度不足\n去升级\nACTION:copy|复制|额度不足，请升级套餐";
        assert!(!has_concrete_help(copy_on_screen, QUOTA_PAGE));
        let link = "HOOK:额度不足\n看看用量\nACTION:open_url|打开用量页|https://example.com/usage";
        assert!(has_concrete_help(link, QUOTA_PAGE));
        assert!(has_concrete_help("HOOK:周报 18:30 截止\n记得提交\nREMIND:18:30|提交周报", "周报 18:30 截止"));
        assert!(has_concrete_help("HOOK:启动报错\n…\nISSUE:Antigravity 启动报错|排查", "启动报错"));
    }

    #[test]
    fn similar_hooks_are_held_back_for_a_while() {
        let mut tips = RecentTips::default();
        tips.record("Cargo 构建失败", 1_000);
        assert!(tips.repeats("构建失败", 1_100));
        assert!(tips.repeats("Cargo 构建失败", 1_100));
        assert!(!tips.repeats("测试全部通过", 1_100));
        // Sharing one word is not the same point.
        tips.record("Rust 报错", 1_000);
        assert!(!tips.repeats("TypeScript 报错", 1_100));
        // After the window the point may come up again.
        assert!(!tips.repeats("构建失败", 1_000 + REPEAT_WINDOW_SECS));
        // Only the latest few are kept.
        for i in 0..RECENT_TIPS {
            tips.record(&format!("第{i}条提示 {i}{i}{i}"), 2_000);
        }
        assert!(!tips.repeats("Cargo 构建失败", 2_000));
    }
}
