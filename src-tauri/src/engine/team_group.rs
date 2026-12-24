//! A group: the user and some colleagues talking, for as long as anyone likes. Each colleague follows it in a
//! conversation of its own, where it can also use its tools; only what it says ends up in the group.

use super::{changed, last_reply, now, running};
use crate::state::AppState;
use crate::storage::bots::{self, Bot};
use crate::storage::team::{self, Message, Seat};
use std::collections::{HashMap, HashSet};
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

/// Says `text` in the group. Those it calls with `@` answer, or else everyone.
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
            let began = std::time::Instant::now();
            let ended = talk(&app, &id, n, heard).await;
            if goes_on(&id, n) {
                if let Err(e) = ended {
                    let _ = team::set_status(&app.state::<AppState>().inner().db.lock().unwrap(), &id, "open", &e, now());
                }
                crate::engine::notify::team_done(&app, &id, Some(began.elapsed()));
            }
            changed(&app, &id);
        });
    }
    Ok(())
}

/// Ends the round: everyone who is speaking stops.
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

/// Who has something to say.
#[derive(Default)]
struct Round {
    /// The colleagues to speak next, and whether each was asked for an answer.
    due: Vec<(String, bool)>,
    /// How often they may still call on each other.
    answers: usize,
    /// Those who already came back to what they missed while they were speaking.
    again: HashSet<String>,
}

impl Round {
    fn hear(&mut self, m: &Message, members: &[Bot]) {
        let called = called(&m.content, members);
        if m.sender == "user" {
            self.answers = ANSWERS;
            self.again.clear();
            self.due = if called.is_empty() {
                // Someone has to answer; the others add to it if they have something.
                members.iter().enumerate().map(|(i, b)| (b.id.clone(), i == 0)).collect()
            } else {
                called.into_iter().map(|id| (id, true)).collect()
            };
            return;
        }
        for id in called {
            if id != m.sender && self.answers > 0 && !self.due.iter().any(|(d, _)| *d == id) {
                self.answers -= 1;
                self.due.push((id, false));
            }
        }
    }

    /// `id` has spoken. What it read meanwhile is answered with that; what it `missed` it may come back to, once.
    fn spoke(&mut self, id: &str, missed: bool) {
        if !missed {
            self.due.retain(|(d, _)| d != id);
        } else if !self.due.iter().any(|(d, _)| d == id) && self.again.insert(id.to_string()) {
            self.due.push((id.to_string(), false));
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

/// A colleague that is speaking.
struct Speaker {
    bot: Bot,
    session: String,
    /// How much of the group it knew when it began.
    began: usize,
    /// The places of what was said since and passed on to it.
    told: Vec<usize>,
    /// The first thing that came too late to pass on.
    late: Option<usize>,
}

impl Speaker {
    /// The first thing it has not read, when `unread` of what it was told are still waiting for it.
    fn missed(&self, unread: usize) -> Option<usize> {
        self.told.get(self.told.len().saturating_sub(unread)).copied().or(self.late)
    }

    /// How much of the group it knows by now.
    fn knows(&self, missed: Option<usize>) -> usize {
        missed.unwrap_or_else(|| self.told.last().map_or(self.began, |at| at + 1))
    }
}

/// Lets everyone who has something to say speak at the same time, and passes on what one says to the others at once,
/// until nobody has anything left to say. `heard` messages were there before.
async fn talk(app: &AppHandle, id: &str, n: u64, mut heard: usize) -> Result<(), String> {
    let mut round = Round::default();
    let mut speaking: Vec<Speaker> = Vec::new();
    loop {
        let (through, rest): (Vec<Speaker>, Vec<Speaker>) = speaking.into_iter().partition(|s| !running(app, &s.session));
        speaking = rest;
        for s in through {
            let missed = s.missed(crate::engine::agent::drop_steering(app, &s.session));
            round.spoke(&s.bot.id, missed.is_some());
            let reply = last_reply(app, &s.session)?;
            {
                let conn = app.state::<AppState>().inner().db.lock().unwrap();
                if !goes_on(id, n) {
                    return Ok(());
                }
                team::set_seat(&conn, id, &Seat { bot_id: s.bot.id.clone(), session_id: s.session.clone(), heard: s.knows(missed) })?;
                match reply {
                    Some(r) if r.trim_matches(|c: char| !c.is_alphanumeric()) == PASS => {}
                    Some(r) => team::post(&conn, id, &s.bot.id, None, &r, true, now())?,
                    None => team::set_status(&conn, id, "talking", &format!("{} 没说成：没有收到回答", s.bot.handle), now())?,
                }
            }
            changed(app, id);
        }
        let turns = {
            let conn = app.state::<AppState>().inner().db.lock().unwrap();
            if !goes_on(id, n) {
                return Ok(());
            }
            let group = team::get(&conn, id)?;
            let members: Vec<Bot> = bots::list(&conn)?.into_iter().filter(|b| group.members.contains(&b.id)).collect();
            let said = team::messages(&conn, id)?;
            for (at, m) in said.iter().enumerate().skip(heard) {
                round.hear(m, &members);
                for s in speaking.iter_mut().filter(|s| s.bot.id != m.sender) {
                    match crate::engine::agent::steer_agent(app, &s.session, &aside(m, &members)) {
                        Ok(()) => s.told.push(at),
                        Err(_) => s.late = s.late.or(Some(at)),
                    }
                }
            }
            heard = said.len();
            let (wait, next): (Vec<_>, Vec<_>) = std::mem::take(&mut round.due).into_iter().partition(|(b, _)| speaking.iter().any(|s| s.bot.id == *b));
            round.due = wait;
            let seats = team::seats(&conn, id)?;
            let turns: Vec<_> = next
                .into_iter()
                .filter_map(|(b, asked)| members.iter().find(|m| m.id == b).map(|bot| (bot, asked)))
                .map(|(bot, asked)| {
                    let seat = seats.iter().find(|s| s.bot_id == bot.id);
                    let from = seat.map_or(said.len().saturating_sub(CATCH_UP), |s| s.heard);
                    let text = brief(&group.goal, bot, asked, &members, &said[from..]);
                    (bot.clone(), seat.map(|s| s.session_id.clone()), text)
                })
                .collect();
            if turns.is_empty() && speaking.is_empty() {
                // Under the same lock as the look at the messages, so nothing said meanwhile is missed.
                return team::set_status(&conn, id, "open", &group.note, now());
            }
            turns.into_iter().map(|(bot, seat, text)| (bot, seat, text, group.project_id.clone(), group.goal.clone())).collect::<Vec<_>>()
        };
        for (bot, seat, text, project_id, name) in turns {
            let handle = bot.handle.clone();
            match begin(app, id, bot, seat, text, project_id.as_deref(), &name, heard) {
                Ok(s) if !goes_on(id, n) => {
                    // It started just as the talk was ended.
                    crate::engine::agent::stop_run(app, &s.session);
                    return Ok(());
                }
                Ok(s) => speaking.push(s),
                Err(e) => team::set_status(&app.state::<AppState>().inner().db.lock().unwrap(), id, "talking", &format!("{handle} 没说成：{e}"), now())?,
            }
            changed(app, id);
        }
        tokio::time::sleep(TICK).await;
    }
}

/// Gives `bot` the word with `text`, in its `seat` or a new one.
#[allow(clippy::too_many_arguments)]
fn begin(app: &AppHandle, id: &str, bot: Bot, seat: Option<String>, text: String, project_id: Option<&str>, name: &str, knows: usize) -> Result<Speaker, String> {
    let new = seat.is_none();
    let session = crate::engine::agent::start_team_run(app.clone(), seat, text, bot.mode, project_id)?;
    let conn = app.state::<AppState>().inner().db.lock().unwrap();
    team::set_seat(&conn, id, &Seat { bot_id: bot.id.clone(), session_id: session.clone(), heard: knows })?;
    if new {
        crate::storage::history::rename_session(&conn, &session, &format!("{name} · {}", bot.handle))?;
    }
    Ok(Speaker { bot, session, began: knows, told: Vec::new(), late: None })
}

/// `m` the way a member reads it.
fn line(m: &Message, members: &[Bot]) -> String {
    let who = match m.sender.as_str() {
        "user" => "用户",
        sender => members.iter().find(|b| b.id == sender).map_or("已经不在群里的 Bot", |b| &b.handle),
    };
    format!("{who}：{}", m.content.chars().take(SAID_CHARS).collect::<String>())
}

/// What someone who is speaking is told when `m` is said.
fn aside(m: &Message, members: &[Bot]) -> String {
    format!("（群里刚有人说话）{}\n\n你这次要说的还没发到群里：顺着刚说的接着做完，别重复，最后说一段完整的。", line(m, members))
}

/// What `bot` is told before it speaks.
fn brief(name: &str, bot: &Bot, asked: bool, members: &[Bot], said: &[Message]) -> String {
    let lines: Vec<String> = said.iter().filter(|m| m.sender != bot.id).map(|m| line(m, members)).collect();
    let mut text = format!("@{} 【群聊】{name}\n群里有用户", bot.handle);
    for b in members.iter().filter(|b| b.id != bot.id) {
        text.push_str(&format!("、@{}（{}）", b.handle, b.name));
    }
    text.push_str(&format!(
        "。\n\n刚说的话：\n{}\n\n轮到你说，别人可能也同时在说，他们一说完你就会看到。像在群里聊天那样直接说，短一点，说你这一行最该说的，\
         别重复别人说过的，也别加自己的名字开头；要查证或动手就先用工具。想听谁接着说，就在话里写「@称呼」。",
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
        assert_eq!(round.due, [("1".to_string(), true), ("2".to_string(), false), ("3".to_string(), false)]);
        round.hear(&message("user", "@Scout 你来"), &members);
        assert_eq!(round.due, [("2".to_string(), true)]);
        round.due.clear();
        round.hear(&message("2", "@Scout 我自己，@Lead 你定"), &members);
        assert_eq!(round.due, [("1".to_string(), false)]);
        for _ in 0..20 {
            round.due.clear();
            round.hear(&message("2", "@Lead 你定"), &members);
        }
        assert!(round.due.is_empty());
    }

    #[test]
    fn what_was_missed_while_speaking_is_come_back_to_once() {
        let mut round = Round::default();
        round.due = vec![("1".into(), false)];
        round.spoke("1", false);
        assert!(round.due.is_empty());
        round.spoke("1", true);
        assert_eq!(round.due, [("1".to_string(), false)]);
        round.due.clear();
        round.spoke("1", true);
        assert!(round.due.is_empty());
        round.hear(&message("user", "再想想"), &[]);
        round.spoke("1", true);
        assert_eq!(round.due.len(), 1);
    }

    #[test]
    fn a_speaker_knows_what_it_read_up_to_the_first_thing_it_missed() {
        let mut s = Speaker { bot: bot("1", "Lead"), session: String::new(), began: 3, told: vec![], late: None };
        assert_eq!((s.missed(0), s.knows(None)), (None, 3));
        s.told = vec![3, 5, 6];
        assert_eq!((s.missed(0), s.knows(s.missed(0))), (None, 7));
        assert_eq!((s.missed(2), s.knows(s.missed(2))), (Some(5), 5));
        s.late = Some(8);
        assert_eq!((s.missed(0), s.missed(1)), (Some(8), Some(6)));
    }
}
