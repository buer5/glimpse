//! Tells the user what is through or waits for them: with a notification of Windows, at the orb, or not at all, the way
//! the settings say for each part of Glimpse.

use crate::state::{show_hook_for, AppState};
use crate::storage::config::{NotifyRule, NotifyWay, NotifyWhen};
use rusqlite::{Connection, OptionalExtension};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::LazyLock;
use std::time::Duration;
use tauri::{AppHandle, Manager};

const ORB_SECS: u64 = 30;
const ORB_CHARS: usize = 36;
const TITLE_CHARS: usize = 60;
const BODY_CHARS: usize = 160;

/// The part of Glimpse something comes from; each has its own rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    Chat,
    Agent,
    Bots,
    Team,
    Group,
    Routine,
    Reminder,
    /// Something waits for the user's answer.
    Ask,
}

impl Topic {
    fn name(self) -> &'static str {
        match self {
            Topic::Chat => "对话",
            Topic::Agent => "Agent",
            Topic::Bots => "Bots",
            Topic::Team => "Team",
            Topic::Group => "群聊",
            Topic::Routine => "例行任务",
            Topic::Reminder => "提醒",
            Topic::Ask => "等你",
        }
    }
}

/// What a click on a notification opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A conversation in the small window.
    Small(String),
    /// A conversation in the big window.
    Session(String),
    Bot(String),
    Team(String),
}

impl Place {
    /// Where the user follows the conversation `session_id`.
    pub fn of(conn: &Connection, session_id: &str) -> Self {
        let one = |sql: &str| conn.query_row(sql, [session_id], |r| r.get::<_, String>(0)).optional().ok().flatten();
        if let Some(team) = one(
            "SELECT team_id FROM team_tasks WHERE session_id = ?1 UNION SELECT team_id FROM team_seats WHERE session_id = ?1
             UNION SELECT id FROM teams WHERE summary_session = ?1 LIMIT 1",
        ) {
            return Place::Team(team);
        }
        // A bot's page shows its latest conversation; the earlier ones are read among the others.
        let latest = "SELECT bot_id FROM sessions s WHERE id = ?1 AND bot_id IS NOT NULL
             AND NOT EXISTS (SELECT 1 FROM sessions o WHERE o.bot_id = s.bot_id AND o.updated_at > s.updated_at)";
        one(latest).map_or_else(|| Place::Session(session_id.into()), Place::Bot)
    }

    /// The way it is handed to a window: `team:…`, `bot:…`, or the id of a conversation.
    fn key(&self) -> String {
        match self {
            Place::Small(id) | Place::Session(id) => id.clone(),
            Place::Bot(id) => format!("bot:{id}"),
            Place::Team(id) => format!("team:{id}"),
        }
    }
}

/// Opens the big window on what `key` stands for. Off the main thread, which building a window needs.
pub fn open_big(app: &AppHandle, key: Option<String>) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = crate::win::window_coordinator::open_workspace_on(&app, key) {
            crate::storage::logs::append("app", &format!("notification: {e}"));
        }
    });
}

fn open(app: &AppHandle, place: Option<&Place>) {
    match place {
        Some(Place::Small(sid)) => {
            app.state::<AppState>().runtime.lock().unwrap().active_session_id = Some(sid.clone());
            crate::state::open_panel_window(app, Some("chat"));
        }
        other => open_big(app, other.map(Place::key)),
    }
}

struct News {
    topic: Topic,
    title: String,
    body: String,
    place: Option<Place>,
    /// How long it took, for what was worked on.
    took: Option<Duration>,
}

/// An answer or a run in `session_id` is through, or ended with the error `failed`. `small`: it was asked for in the
/// small window.
pub fn answered(app: &AppHandle, topic: Topic, session_id: &str, small: bool, failed: Option<String>, took: Duration) {
    let (app, sid) = (app.clone(), session_id.to_string());
    std::thread::spawn(move || {
        let news = {
            let conn = app.state::<AppState>().inner().db.lock().unwrap();
            let place = if small { Place::Small(sid.clone()) } else { Place::of(&conn, &sid) };
            let title = title_of(&conn, &sid);
            let said = conn
                .query_row(
                    "SELECT content FROM messages WHERE session_id = ?1 AND role = 'assistant' ORDER BY created_at DESC, rowid DESC LIMIT 1",
                    [&sid],
                    |r| r.get::<_, String>(0),
                )
                .unwrap_or_default();
            News {
                topic: if topic == Topic::Agent && matches!(place, Place::Bot(_)) { Topic::Bots } else { topic },
                title: if failed.is_some() { format!("没做完 · {title}") } else { title },
                body: gist(&failed.unwrap_or(said)),
                place: Some(place),
                took: Some(took),
            }
        };
        deliver(&app, news);
    });
}

/// A round of talk in the group `team_id` is over. `since` is when it began; `took` is left out when a colleague began
/// it by itself, which is worth a word however short it was. Says nothing when nobody told the user anything.
pub fn talked(app: &AppHandle, team_id: &str, since: i64, took: Option<Duration>) {
    let (app, id) = (app.clone(), team_id.to_string());
    std::thread::spawn(move || {
        let news = {
            let conn = app.state::<AppState>().inner().db.lock().unwrap();
            let Ok(board) = crate::storage::team::board(&conn, &id) else { return };
            let last = board.messages.iter().rev().find(|m| m.sender != "user" && m.created_at >= since && m.seen_by("user"));
            let Some(m) = last else { return };
            let who = crate::storage::bots::get(&conn, &m.sender).map(|b| format!("{}：", b.handle)).unwrap_or_default();
            News { topic: Topic::Group, title: board.team.goal, body: format!("{who}{}", gist(&m.content)), place: Some(Place::Team(id)), took }
        };
        deliver(&app, news);
    });
}

/// The team `team_id` is through.
pub fn team_done(app: &AppHandle, team_id: &str) {
    let (app, id) = (app.clone(), team_id.to_string());
    std::thread::spawn(move || {
        let news = {
            let conn = app.state::<AppState>().inner().db.lock().unwrap();
            let Ok(team) = crate::storage::team::get(&conn, &id) else { return };
            let failed = team.status == "failed";
            News {
                topic: Topic::Team,
                body: gist(if failed { &team.note } else { &team.summary }),
                title: if failed { format!("没做完 · {}", team.goal) } else { team.goal },
                place: Some(Place::Team(id)),
                took: None,
            }
        };
        deliver(&app, news);
    });
}

/// Something in `session_id` waits for the user: `what` is to be allowed, or answered when it is a `question`.
pub fn asks(app: &AppHandle, session_id: &str, question: bool, what: &str) {
    let (app, sid, what) = (app.clone(), session_id.to_string(), what.to_string());
    std::thread::spawn(move || {
        let news = {
            let conn = app.state::<AppState>().inner().db.lock().unwrap();
            let head = if question { "等你回答" } else { "等你同意" };
            News { topic: Topic::Ask, title: format!("{head} · {}", title_of(&conn, &sid)), body: gist(&what), place: Some(Place::of(&conn, &sid)), took: None }
        };
        deliver(&app, news);
    });
}

/// Something that comes due by itself.
pub fn due(app: &AppHandle, topic: Topic, title: &str, body: &str, session_id: Option<&str>) {
    let place = session_id.map(|id| Place::Small(id.into()));
    let (app, news) = (app.clone(), News { topic, title: title.into(), body: body.into(), place, took: None });
    std::thread::spawn(move || deliver(&app, news));
}

fn title_of(conn: &Connection, session_id: &str) -> String {
    conn.query_row("SELECT title FROM sessions WHERE id = ?1", [session_id], |r| r.get(0)).unwrap_or_else(|_| "Glimpse".into())
}

fn deliver(app: &AppHandle, news: News) {
    let (rule, min_secs, sound, quiet) = {
        let st = app.state::<AppState>();
        let rt = st.runtime.lock().unwrap();
        let notify = &rt.config.notify;
        let quiet = rt.stealth_hidden || rt.auto_stealth_reason.is_some() || rt.game_suppressed;
        (notify.rule(news.topic), notify.min_secs, rt.config.sound_enabled && !quiet, quiet)
    };
    if news.took.is_some_and(|t| t.as_secs() < min_secs) {
        return;
    }
    let (toast, orb) = ways(rule, crate::win::computer_input::we_are_in_front());
    if orb && news.topic != Topic::Ask {
        // What waits for an answer is said at the orb in any case, for as long as it waits.
        let phrase: String = format!("{} · {}", news.title, news.body).chars().take(ORB_CHARS).collect();
        show_hook_for(app, phrase, ORB_SECS, news.place.as_ref().map(Place::key));
    }
    if toast && !quiet {
        if let Err(e) = show(app, &news, sound) {
            crate::storage::logs::append("app", &format!("notification: {e}"));
        }
    } else if orb && sound {
        crate::win::sound::play_soft_chime();
    }
}

/// Whether to say it with a notification, and whether at the orb.
fn ways(rule: NotifyRule, in_front: bool) -> (bool, bool) {
    if rule.when == NotifyWhen::Away && in_front {
        return (false, false);
    }
    (matches!(rule.way, NotifyWay::System | NotifyWay::Both), matches!(rule.way, NotifyWay::Orb | NotifyWay::Both))
}

fn show(app: &AppHandle, news: &News, sound: bool) -> Result<(), String> {
    let tag = {
        let mut h = DefaultHasher::new();
        (news.topic.name(), news.place.as_ref().map_or_else(|| news.title.clone(), Place::key)).hash(&mut h);
        format!("{:016x}", h.finish())
    };
    let (app, place) = (app.clone(), news.place.clone());
    crate::win::toast::show(&toast_xml(news, sound), &tag, move || open(&app, place.as_ref()))
}

/// One to see what they look like, whatever the rules say.
pub fn try_out(app: &AppHandle) -> Result<(), String> {
    if let Some(why) = crate::win::toast::blocked() {
        return Err(why);
    }
    let sound = app.state::<AppState>().runtime.lock().unwrap().config.sound_enabled;
    let news = News { topic: Topic::Chat, title: "通知会是这样".into(), body: "点一下就打开对应的对话、Bot 或 Team。".into(), place: None, took: None };
    show(app, &news, sound)
}

fn toast_xml(news: &News, sound: bool) -> String {
    // What waits for the user stays on the screen a little longer.
    let long = matches!(news.topic, Topic::Ask | Topic::Reminder);
    let foot = match news.took.map(|t| t.as_secs()) {
        Some(s) if s >= 60 => format!("{} · 用了 {} 分钟", news.topic.name(), (s + 30) / 60),
        Some(s) if s >= 10 => format!("{} · 用了 {s} 秒", news.topic.name()),
        _ => news.topic.name().to_string(),
    };
    format!(
        "<toast{}><visual><binding template=\"ToastGeneric\"><text hint-maxLines=\"1\">{}</text><text>{}</text>\
         <text placement=\"attribution\">{}</text></binding></visual>{}</toast>",
        if long { " duration=\"long\"" } else { "" },
        escape(&clip(&news.title, TITLE_CHARS)),
        escape(&news.body),
        escape(&foot),
        if sound { "" } else { "<audio silent=\"true\"/>" }
    )
}

fn clip(text: &str, chars: usize) -> String {
    let mut out: String = text.chars().take(chars).collect();
    if out.len() < text.len() {
        out.push('…');
    }
    out
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML has no way to write the others.
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// The beginning of `text` as plain words.
fn gist(text: &str) -> String {
    static LINK: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").unwrap());
    let text = crate::engine::agent_tools::parse_tool_blocks(text).0;
    let text = crate::llm::prompts::strip_silent_lines(&text);
    let text = LINK.replace_all(&text, "$1");
    let mut out = String::new();
    let mut code = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with("```") {
            code = !code;
            continue;
        }
        let line = line.trim_start_matches(['#', '>', '-', '*', '+', '|', ' ']).replace("**", "").replace('`', "");
        if code || line.is_empty() || line.chars().all(|c| "-|: ".contains(c)) {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&line);
        if out.chars().count() > BODY_CHARS {
            break;
        }
    }
    clip(&out, BODY_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_rule_says_how_and_when() {
        let rule = |way, when| NotifyRule { way, when };
        assert_eq!(ways(rule(NotifyWay::System, NotifyWhen::Away), false), (true, false));
        assert_eq!(ways(rule(NotifyWay::Both, NotifyWhen::Away), true), (false, false));
        assert_eq!(ways(rule(NotifyWay::Both, NotifyWhen::Always), true), (true, true));
        assert_eq!(ways(rule(NotifyWay::Orb, NotifyWhen::Always), true), (false, true));
        assert_eq!(ways(rule(NotifyWay::Off, NotifyWhen::Always), false), (false, false));
    }

    #[test]
    fn the_body_is_plain_words() {
        assert_eq!(gist("## 结论\n\n**可以**升级，看[说明](https://a.b)。\n```rust\nfn x() {}\n```\n- 先备份\nFOLLOWUP: 怎么备份"), "结论 可以升级，看说明。 先备份");
        assert_eq!(gist(&"字".repeat(500)).chars().count(), BODY_CHARS + 1);
    }

    #[test]
    fn what_was_said_cannot_break_the_notification() {
        let news = News { topic: Topic::Agent, title: "<b> & \"c\"".into(), body: "a\u{1}b".into(), place: None, took: Some(Duration::from_secs(95)) };
        let xml = toast_xml(&news, false);
        assert!(xml.contains("&lt;b&gt; &amp; &quot;c&quot;") && xml.contains("a b") && xml.contains("Agent · 用了 2 分钟") && xml.contains("silent"));
    }
}
