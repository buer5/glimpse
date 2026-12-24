//! A group: the user and some colleagues talking, for as long as anyone likes. Each colleague follows it in a
//! conversation of its own, where it can also use its tools; only what it says ends up in the group.

use super::{changed, last_reply, now, running};
use crate::state::AppState;
use crate::storage::bots::{self, Bot};
use crate::storage::team::{self, Message, Seat};
use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// How often the colleagues may answer each other before the user speaks again.
const ANSWERS: usize = 6;
/// What someone who comes in late gets to read.
const CATCH_UP: usize = 40;
const SAID_CHARS: usize = 4000;
const NAME_CHARS: usize = 20;
const TICK: Duration = Duration::from_millis(250);
/// What a colleague replies with when it has nothing to add.
const PASS: &str = "略过";

/// The talk going on in each group. One that was ended may still be on its way out while the next has begun.
static TALKS: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Default::default);

/// Whether talk `n` is still the one going on in the group.
fn goes_on(id: &str, n: u64) -> bool {
    TALKS.lock().unwrap().get(id) == Some(&n)
}

/// Opens a group with the first thing said in it, and returns its id.
pub fn open(app: &AppHandle, text: &str, member_ids: &[String], project_id: Option<&str>) -> Result<String, String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).ok_or("先说点什么")?;
    let mut name: String = line.chars().take(NAME_CHARS).collect();
    if name.len() < line.len() {
        name.push('…');
    }
    let id = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        team::create_group(&conn, &name, &present(&conn, member_ids)?, project_id, now())?.id
    };
    say(app, &id, text)?;
    Ok(id)
}

/// Renames a group and sets who is in it.
pub fn change(app: &AppHandle, id: &str, name: &str, member_ids: &[String]) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("群聊要有个名字".into());
    }
    {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        team::change_group(&conn, id, name, &present(&conn, member_ids)?)?;
    }
    changed(app, id);
    Ok(())
}

fn present(conn: &rusqlite::Connection, ids: &[String]) -> Result<Vec<String>, String> {
    let members: Vec<String> = bots::list(conn)?.into_iter().map(|b| b.id).filter(|id| ids.contains(id)).collect();
    if members.is_empty() {
        return Err("群里至少要有一个 Bot".into());
    }
    Ok(members)
}

/// Says `text` in the group. Those it calls with `@` answer, or else everyone in turn.
pub fn say(app: &AppHandle, id: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("先说点什么".into());
    }
    let quiet = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        let group = team::get(&conn, id)?;
        team::post(&conn, id, "user", None, text, true, now())?;
        team::set_status(&conn, id, "talking", "", now())?;
        (group.status != "talking").then(|| team::messages(&conn, id).map(|m| m.len() - 1)).transpose()?
    };
    changed(app, id);
    if let Some(heard) = quiet {
        let (app, id) = (app.clone(), id.to_string());
        let n = {
            static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            TALKS.lock().unwrap().insert(id.clone(), n);
            n
        };
        tauri::async_runtime::spawn(async move {
            if let Err(e) = talk(&app, &id, n, heard).await {
                if goes_on(&id, n) {
                    let _ = team::set_status(&app.state::<AppState>().inner().db.lock().unwrap(), &id, "open", &e, now());
                }
            }
            changed(&app, &id);
        });
    }
    Ok(())
}

/// Ends the round: whoever is speaking stops.
pub fn hush(app: &AppHandle, id: &str) -> Result<(), String> {
    TALKS.lock().unwrap().remove(id);
    let seats = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        team::set_status(&conn, id, "open", "", now())?;
        team::seats(&conn, id)?
    };
    for seat in seats {
        crate::engine::agent::stop_run(app, &seat.session_id);
    }
    changed(app, id);
    Ok(())
}

/// Who speaks next.
#[derive(Default)]
struct Round {
    /// The colleagues still to speak, and whether each was asked for an answer.
    queue: VecDeque<(String, bool)>,
    /// How often they may still answer each other.
    answers: usize,
}

impl Round {
    fn hear(&mut self, m: &Message, members: &[Bot]) {
        let called = called(&m.content, members);
        if m.sender == "user" {
            self.answers = ANSWERS;
            self.queue = if called.is_empty() {
                // Someone has to answer; the others add to it if they have something.
                members.iter().enumerate().map(|(i, b)| (b.id.clone(), i == 0)).collect()
            } else {
                called.into_iter().map(|id| (id, true)).collect()
            };
            return;
        }
        for id in called {
            if id != m.sender && self.answers > 0 && !self.queue.iter().any(|(q, _)| *q == id) {
                self.answers -= 1;
                self.queue.push_back((id, false));
            }
        }
    }
}

/// The members a message calls, in the order it does.
fn called(text: &str, members: &[Bot]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (at, _) in text.match_indices(['@', '＠']) {
        let rest = text[at..].trim_start_matches(['@', '＠']).to_lowercase();
        let hit = members
            .iter()
            .filter(|b| {
                let after = rest.strip_prefix(&b.handle.to_lowercase());
                after.is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
            })
            .max_by_key(|b| b.handle.len());
        if let Some(b) = hit.filter(|b| !out.contains(&b.id)) {
            out.push(b.id.clone());
        }
    }
    out
}

/// Lets them speak one after another until nobody has anything left to say. `heard` messages were there before.
async fn talk(app: &AppHandle, id: &str, n: u64, mut heard: usize) -> Result<(), String> {
    let mut round = Round::default();
    loop {
        let (bot, asked, members) = {
            let conn = app.state::<AppState>().inner().db.lock().unwrap();
            let group = team::get(&conn, id)?;
            if !goes_on(id, n) {
                return Ok(());
            }
            let members: Vec<Bot> = bots::list(&conn)?.into_iter().filter(|b| group.members.contains(&b.id)).collect();
            let said = team::messages(&conn, id)?;
            for m in &said[heard..] {
                round.hear(m, &members);
            }
            heard = said.len();
            let Some((next, asked)) = round.queue.pop_front() else {
                // Under the same lock as the look at the messages, so nothing said meanwhile is missed.
                return team::set_status(&conn, id, "open", &group.note, now());
            };
            let Some(bot) = members.iter().find(|b| b.id == next).cloned() else { continue };
            (bot, asked, members)
        };
        if let Err(e) = speak(app, id, n, &bot, asked, &members).await {
            let conn = app.state::<AppState>().inner().db.lock().unwrap();
            if goes_on(id, n) {
                team::set_status(&conn, id, "talking", &format!("{} 没说成：{e}", bot.handle), now())?;
            }
        }
        changed(app, id);
    }
}

/// Lets `bot` read what is new to it and say something. When it was not `asked` it may also let it pass.
async fn speak(app: &AppHandle, id: &str, n: u64, bot: &Bot, asked: bool, members: &[Bot]) -> Result<(), String> {
    let (text, project_id, seat, name, count) = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        let group = team::get(&conn, id)?;
        let seat = team::seats(&conn, id)?.into_iter().find(|s| s.bot_id == bot.id);
        let said = team::messages(&conn, id)?;
        let from = seat.as_ref().map_or(said.len().saturating_sub(CATCH_UP), |s| s.heard);
        let text = brief(&group.goal, bot, asked, members, &said[from..]);
        (text, group.project_id, seat.map(|s| s.session_id), group.goal, said.len())
    };
    let new = seat.is_none();
    let session = crate::engine::agent::start_team_run(app.clone(), seat, text, bot.mode, project_id.as_deref())?;
    {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        team::set_seat(&conn, id, &Seat { bot_id: bot.id.clone(), session_id: session.clone(), heard: count })?;
        if new {
            crate::storage::history::rename_session(&conn, &session, &format!("{name} · {}", bot.handle))?;
        }
    }
    changed(app, id);
    while running(app, &session) {
        if !goes_on(id, n) {
            // It started just as the talk was ended.
            crate::engine::agent::stop_run(app, &session);
            return Ok(());
        }
        tokio::time::sleep(TICK).await;
    }
    let reply = last_reply(app, &session)?;
    let conn = app.state::<AppState>().inner().db.lock().unwrap();
    if !goes_on(id, n) {
        return Ok(());
    }
    let reply = reply.ok_or("没有收到回答")?;
    if reply.trim_matches(|c: char| !c.is_alphanumeric()) != PASS {
        team::post(&conn, id, &bot.id, None, &reply, true, now())?;
    }
    Ok(())
}

/// What `bot` is told before it speaks.
fn brief(name: &str, bot: &Bot, asked: bool, members: &[Bot], said: &[Message]) -> String {
    let mates: Vec<String> = members.iter().filter(|b| b.id != bot.id).map(|b| format!("@{}（{}）", b.handle, b.name)).collect();
    let who = |id: &str| match id {
        "user" => "用户".to_string(),
        _ => members.iter().find(|b| b.id == id).map_or("已经不在群里的 Bot".into(), |b| b.handle.clone()),
    };
    let lines: Vec<String> = said
        .iter()
        .filter(|m| m.sender != bot.id)
        .map(|m| format!("{}：{}", who(&m.sender), m.content.chars().take(SAID_CHARS).collect::<String>()))
        .collect();
    let mut text = format!("@{} 【群聊】{name}\n群里有用户", bot.handle);
    for m in &mates {
        text.push_str(&format!("、{m}"));
    }
    text.push_str(&format!(
        "。\n\n刚说的话：\n{}\n\n轮到你说。像在群里聊天那样直接说，短一点，别重复别人说过的，也别加自己的名字开头；\
         要查证或动手就先用工具。想听谁接着说，就在话里写「@称呼」。",
        lines.join("\n\n")
    ));
    if !asked {
        text.push_str(&format!("没有新的要补充，就只回「{PASS}」。"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::agent_tools::AgentMode;

    fn bot(id: &str, handle: &str) -> Bot {
        Bot {
            id: id.into(),
            handle: handle.into(),
            name: handle.into(),
            rules: String::new(),
            tier: "light".into(),
            mode: AgentMode::ReadOnly,
            builtin: false,
            look: String::new(),
        }
    }

    fn message(sender: &str, content: &str) -> Message {
        Message { id: String::new(), team_id: String::new(), sender: sender.into(), recipient: None, content: content.into(), created_at: 0 }
    }

    #[test]
    fn those_who_are_called_speak_or_else_everyone() {
        let members = [bot("1", "Lead"), bot("2", "Scout"), bot("3", "Scout2")];
        assert_eq!(called("@scout你查一下，＠Lead 看看，@Scouting 不算", &members), ["2", "1"]);
        assert_eq!(called("@Scout2 你说", &members), ["3"]);
        let mut round = Round::default();
        round.hear(&message("user", "大家怎么看"), &members);
        assert_eq!(round.queue, [("1".to_string(), true), ("2".to_string(), false), ("3".to_string(), false)]);
        round.hear(&message("user", "@Scout 你来"), &members);
        assert_eq!(round.queue, [("2".to_string(), true)]);
        round.queue.clear();
        round.hear(&message("2", "@Scout 我自己，@Lead 你定"), &members);
        assert_eq!(round.queue, [("1".to_string(), false)]);
        for _ in 0..20 {
            round.queue.clear();
            round.hear(&message("2", "@Lead 你定"), &members);
        }
        assert!(round.queue.is_empty());
    }
}
