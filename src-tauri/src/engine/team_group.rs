//! A group: the user and some colleagues talking, for as long as anyone likes. Each colleague follows it in a
//! conversation of its own, where it can also use its tools; only what it says ends up in the group. Some of them can
//! also talk in private there: the others never get to read that. A colleague can begin either by itself.

use super::{changed, now, running, spoken};
use crate::llm::provider::{stream_completion_thinking, ChatMessageInput, ThinkingLevel};
use crate::state::AppState;
use crate::storage::bots::{self, At, Bot};
use crate::storage::team::{self, Message, Seat, Team};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::sync::oneshot;

/// How often the colleagues may answer each other before the user speaks again.
const ANSWERS: usize = 8;
/// What someone who comes in late gets to read.
const CATCH_UP: usize = 40;
const SAID_CHARS: usize = 4000;
const NAME_CHARS: usize = 20;
const TICK: Duration = Duration::from_millis(250);
/// Who else has something to say is decided this fast, or else nobody does.
const PICK_TIMEOUT: Duration = Duration::from_secs(8);
/// So long they let the one who answers finish, to go on from there.
const AFTER_YOU: Duration = Duration::from_secs(12);
/// What the one who decides that gets to read.
const PICK_LINES: usize = 10;
const PICK_CHARS: usize = 400;
/// How often a colleague may begin to talk by itself in an hour.
const OPENINGS: usize = 6;
/// What a colleague replies with when it has nothing to add.
const PASS: &str = "略过";

/// The talk going on in each group. One that was ended may still be on its way out while the next has begun.
static TALKS: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Default::default);
/// The conversations someone is speaking in right now: the private talk it is for, and where in the conversation it began.
static SPEAKING: LazyLock<Mutex<HashMap<String, (Option<String>, usize)>>> = LazyLock::new(Default::default);

/// Tells for each seat whether what is being said there is private.
pub fn tell_private(seats: &mut [Seat]) {
    let speaking = SPEAKING.lock().unwrap();
    for s in seats {
        s.to = speaking.get(&s.session_id).and_then(|(to, _)| to.clone());
    }
}

/// Whether nobody is talking in any group.
pub fn all_quiet(conn: &rusqlite::Connection) -> Result<bool, String> {
    Ok(!team::list(conn, 200)?.iter().any(|t| t.status == "talking"))
}

/// Whether talk `n` is still the one going on in the group.
fn goes_on(id: &str, n: u64) -> bool {
    TALKS.lock().unwrap().get(id) == Some(&n)
}

/// Opens a group with the first thing said in it, and returns its id.
pub fn open(app: &AppHandle, text: &str, member_ids: &[String], project_id: Option<&str>) -> Result<String, String> {
    let name = name_from(text).ok_or("先说点什么")?;
    let id = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        team::create_group(&conn, &name, &present(&conn, member_ids)?, project_id, now())?.id
    };
    say(app, &id, text, &[])?;
    Ok(id)
}

/// The beginning of the first thing said.
fn name_from(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut name: String = line.chars().take(NAME_CHARS).collect();
    if name.len() < line.len() {
        name.push('…');
    }
    Some(name)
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

/// Says `text` in the group, or to the members `to` alone. Those it calls with `@` answer, or else those it concerns.
pub fn say(app: &AppHandle, id: &str, text: &str, to: &[String]) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("先说点什么".into());
    }
    let quiet = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        let group = team::get(&conn, id)?;
        if to.iter().any(|to| !group.members.contains(to)) {
            return Err("里面有人已经不在群里了".into());
        }
        let to = (!to.is_empty()).then(|| team::room_of(to.iter().map(String::as_str)));
        team::post(&conn, id, "user", to.as_deref(), text, true, now())?;
        begins(&conn, &group)?
    };
    keep_going(app, id, quiet, true);
    Ok(())
}

/// The colleague `me` begins to talk by itself, in the group `name` it is in or with those named in `to`: in the group
/// just they are in, or a new one. The user can read it wherever it is.
pub fn reach(app: &AppHandle, me: &Bot, to: &str, name: Option<&str>, text: &str) -> Result<String, String> {
    const HOUR: i64 = 60 * 60;
    let text: String = text.trim().chars().take(SAID_CHARS).collect();
    let first = name_from(&text).ok_or("先写要说什么")?;
    let (group, quiet) = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        if team::openings_since(&conn, &me.id, now() - HOUR)? >= OPENINGS {
            return Err("这一小时里已经主动找过好几次人了，先做手上的事".into());
        }
        let groups: Vec<Team> = team::list(&conn, 200)?.into_iter().filter(|t| t.kind == "chat").collect();
        let group = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(name) => {
                let mine: Vec<Team> = groups.into_iter().filter(|g| g.members.contains(&me.id)).collect();
                let names = mine.iter().map(|g| format!("「{}」", g.goal)).collect::<Vec<_>>().join("、");
                let known = if names.is_empty() { "你还不在任何群聊里，用 to 写要找谁".to_string() } else { format!("你在的群聊有：{names}") };
                let found = mine.into_iter().find(|g| g.goal.eq_ignore_ascii_case(name.trim_matches(['「', '」'])));
                found.ok_or(format!("没有叫「{name}」的群聊。{known}"))?
            }
            None => {
                let all = bots::list(&conn)?;
                let mut with = named(to, &me.id, &all)?;
                with.retain(|id| id != "user");
                with.push(me.id.clone());
                let members: Vec<String> = all.iter().filter(|b| with.contains(&b.id)).map(|b| b.id.clone()).collect();
                let same = |g: &Team| g.members.len() == members.len() && members.iter().all(|m| g.members.contains(m));
                match groups.into_iter().find(same) {
                    Some(g) => g,
                    None if members.len() == 1 => team::create_group(&conn, &format!("{} 找你", me.handle), &members, None, now())?,
                    None => team::create_group(&conn, &first, &members, None, now())?,
                }
            }
        };
        team::post_opening(&conn, &group.id, &me.id, None, &text, now())?;
        let quiet = begins(&conn, &group)?;
        (group, quiet)
    };
    keep_going(app, &group.id, quiet, false);
    Ok(format!("已经在群聊「{}」里说了，对方会在那里回答。", group.goal))
}

/// Marks the group as talking, right after something was said there. How much was said before, when nobody was talking.
fn begins(conn: &rusqlite::Connection, group: &Team) -> Result<Option<usize>, String> {
    team::set_status(conn, &group.id, "talking", "", now())?;
    (group.status != "talking").then(|| team::messages(conn, &group.id).map(|m| m.len() - 1)).transpose()
}

/// Shows what was said, and lets the others answer it unless a talk is going on that will.
fn keep_going(app: &AppHandle, id: &str, quiet: Option<usize>, by_user: bool) {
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
            let (since, began) = (now(), Instant::now());
            let ended = talk(&app, &id, n, heard).await;
            if goes_on(&id, n) {
                if let Err(e) = ended {
                    let _ = team::set_status(&app.state::<AppState>().inner().db.lock().unwrap(), &id, "open", &e, now());
                }
                crate::engine::notify::talked(&app, &id, since - 1, by_user.then(|| began.elapsed()));
            }
            changed(&app, &id);
        });
    }
}

/// Ends the round: everyone who is speaking stops, and what they said so far stays.
pub fn hush(app: &AppHandle, id: &str) -> Result<(), String> {
    TALKS.lock().unwrap().remove(id);
    let (seats, all) = {
        let conn = app.state::<AppState>().inner().db.lock().unwrap();
        team::set_status(&conn, id, "open", "", now())?;
        (team::seats(&conn, id)?, bots::list(&conn)?)
    };
    for seat in seats {
        crate::engine::agent::stop_run(app, &seat.session_id);
        let speaking = SPEAKING.lock().unwrap().remove(&seat.session_id);
        if let (Some((to, from)), Some(bot)) = (speaking, all.iter().find(|b| b.id == seat.bot_id)) {
            post_words(app, id, bot, to.as_deref(), &spoken(app, &seat.session_id, from)?)?;
        }
    }
    changed(app, id);
    Ok(())
}

/// Posts what `bot` said in its turn, all of it: it could be read as it came in. False when it let the turn pass.
fn post_words(app: &AppHandle, id: &str, bot: &Bot, to: Option<&str>, (parts, did): &(Vec<String>, usize)) -> Result<bool, String> {
    let Some(said) = worth_saying(parts, bot) else { return Ok(false) };
    let conn = app.state::<AppState>().inner().db.lock().unwrap();
    let to = to.map(|room| team::others_in(room, &bot.id));
    team::post_said(&conn, id, &bot.id, to.as_deref(), &said, *did, now())?;
    Ok(true)
}

/// A turn someone is to take.
#[derive(Debug, Clone, PartialEq)]
struct Due {
    bot: String,
    /// It was asked, so it does not let this pass.
    asked: bool,
    /// The private talk it is for; `None` is the group.
    to: Option<String>,
}

/// Who has something to say.
struct Round {
    /// The turns to come.
    due: Vec<Due>,
    /// How often the colleagues may still call on each other.
    answers: usize,
    /// Those who already came back to what they missed while they were speaking.
    again: HashSet<String>,
}

impl Default for Round {
    fn default() -> Self {
        Self { due: Vec::new(), answers: ANSWERS, again: HashSet::new() }
    }
}

impl Round {
    fn add(&mut self, bot: &str, asked: bool, to: Option<&str>) {
        match self.due.iter_mut().find(|d| d.bot == bot && d.to.as_deref() == to) {
            Some(d) => d.asked |= asked,
            None => self.due.push(Due { bot: bot.into(), asked, to: to.map(str::to_string) }),
        }
    }

    /// Takes in what was said. True when it was said to everyone and calls nobody: whom it concerns is still open.
    fn hear(&mut self, m: &Message, members: &[Bot]) -> bool {
        let by_user = m.sender == "user";
        if by_user {
            self.answers = ANSWERS;
            self.again.clear();
        }
        let called = named_in(&m.content, by_user, members);
        if let Some(room) = m.room() {
            let inside: Vec<String> = members.iter().map(|b| b.id.clone()).filter(|id| *id != m.sender && m.seen_by(id)).collect();
            let two = room.matches(',').count() == 1;
            let mut those: Vec<String> = called.into_iter().filter(|id| inside.contains(id)).collect();
            let by_name = !those.is_empty();
            // Among several, an answer is for the one it calls; otherwise everyone may take it up.
            if !by_name && (by_user || m.opens || two) {
                those = inside;
            }
            for (i, id) in those.iter().enumerate() {
                if by_user {
                    self.add(id, by_name || i == 0, Some(&room));
                } else if self.answers > 0 && !self.due.iter().any(|d| d.bot == *id && d.to.as_ref() == Some(&room)) {
                    self.answers -= 1;
                    self.add(id, false, Some(&room));
                }
            }
            return false;
        }
        if by_user {
            self.due.retain(|d| d.to.is_some());
            for id in &called {
                self.add(id, true, None);
            }
            if called.is_empty() && for_all(&m.content) {
                for (i, b) in members.iter().enumerate() {
                    self.add(&b.id, i == 0, None);
                }
                return false;
            }
            return called.is_empty();
        }
        let open = m.opens && called.is_empty();
        for id in called {
            if id != m.sender && self.answers > 0 && !self.due.iter().any(|d| d.bot == id && d.to.is_none()) {
                self.answers -= 1;
                self.add(&id, false, None);
            }
        }
        open
    }

    /// `id` has spoken, to the group or in a private talk. What it read meanwhile is answered with that; what it `missed` it
    /// may come back to, once.
    fn spoke(&mut self, id: &str, to: Option<&str>, missed: bool) {
        if !missed {
            self.due.retain(|d| d.bot != id || d.to.as_deref() != to);
        } else if !self.due.iter().any(|d| d.bot == id && d.to.as_deref() == to) && self.again.insert(id.to_string()) {
            self.add(id, false, to);
        }
    }

    /// The turns that can begin now: one for each who is not `busy`. The others wait.
    fn begin(&mut self, mut busy: HashSet<String>) -> Vec<Due> {
        let (next, wait) = std::mem::take(&mut self.due).into_iter().partition(|d| busy.insert(d.bot.clone()));
        self.due = wait;
        next
    }
}

/// Who goes on with the user when nobody was called: whoever spoke to everyone last, or else the lead.
fn next_to(before: &[Message], members: &[Bot]) -> Option<String> {
    let last = before.iter().rev().filter(|m| m.recipient.is_none()).find_map(|m| members.iter().find(|b| b.id == m.sender));
    last.or_else(|| members.iter().find(|b| b.handle.eq_ignore_ascii_case("Lead"))).or(members.first()).map(|b| b.id.clone())
}

/// The last thing the user said from `since` on, with its place and who owes the answer, when nobody has answered it.
fn owed(said: &[Message], since: usize, members: &[Bot]) -> Option<(usize, Due)> {
    let at = said.iter().rposition(|m| m.sender == "user").filter(|at| *at >= since)?;
    let room = said[at].room();
    if said[at + 1..].iter().any(|m| m.sender != "user" && m.room() == room) {
        return None;
    }
    let inside: Vec<Bot> = members.iter().filter(|b| said[at].seen_by(&b.id)).cloned().collect();
    let called = named_in(&said[at].content, true, &inside).into_iter().next();
    let bot = called.or_else(|| if room.is_some() { inside.first().map(|b| b.id.clone()) } else { next_to(&said[..at], members) })?;
    Some((at, Due { bot, asked: true, to: room }))
}

const PICK_PROMPT: &str = "你在一个群聊里看最后那句话还需要谁来说。看成员各自负责什么：\n\
    - 已经有人在回答的，只挑确实能补上别的东西的人：另一个专业的判断，或者他手里才有的事实。不需要就给空列表，多数时候是空的。\n\
    - 最后那句是成员自己开口说的：挑它要找的、或者能补上关键信息的人；只是说给用户听的就给空列表。\n\
    只输出 JSON，不要别的文字：{\"speak\":[\"称呼\"]}";

/// Who else the last thing in `talk` concerns, as the light model sees it, while `answering` answers it already.
async fn pick(app: &AppHandle, members: Vec<Bot>, talk: String, answering: Option<String>) -> Vec<Due> {
    let st = app.state::<AppState>();
    let ask = async {
        let (cfg, _, key) = crate::commands::resolve_model_and_key(&st)?;
        let who: Vec<String> = members.iter().map(|b| format!("- {}（{}）：{}", b.handle, b.name, b.rules.chars().take(80).collect::<String>())).collect();
        let already = answering.map(|a| format!("\n\n已经在回答的：{a}")).unwrap_or_default();
        let content = format!("能说话的成员：\n{}{already}\n\n群里的话：\n{talk}", who.join("\n"));
        let msg = ChatMessageInput { role: "user".into(), content, image: None };
        let low = Some(ThinkingLevel::Low);
        let (reply, usage) =
            stream_completion_thinking(&st.http_client, cfg.provider, &cfg.base_url, &key, &cfg.light_model, PICK_PROMPT, &[msg], low, |_| {}).await?;
        super::count(app, &usage);
        Ok::<_, String>(reply)
    };
    match tokio::time::timeout(PICK_TIMEOUT, ask).await {
        Ok(Ok(reply)) => picked(&reply, &members),
        Ok(Err(e)) => {
            crate::storage::logs::agent_log("group", &format!("who else is to speak: {e}"));
            Vec::new()
        }
        Err(_) => Vec::new(),
    }
}

/// The members named in the reply.
fn picked(reply: &str, members: &[Bot]) -> Vec<Due> {
    #[derive(serde::Deserialize)]
    struct Speak {
        speak: Vec<String>,
    }
    let json = reply.find('{').zip(reply.rfind('}')).and_then(|(from, to)| reply.get(from..=to));
    let names = json.and_then(|j| serde_json::from_str::<Speak>(j).ok()).map_or(Vec::new(), |s| s.speak);
    let mut out: Vec<Due> = Vec::new();
    for name in names {
        let name = name.trim().trim_start_matches(['@', '＠']);
        let Some(b) = members.iter().find(|b| b.handle.eq_ignore_ascii_case(name)) else { continue };
        if !out.iter().any(|d| d.bot == b.id) {
            out.push(Due { bot: b.id.clone(), asked: false, to: None });
        }
    }
    out
}

/// Whether the user means everyone: says so, or just says hello.
fn for_all(text: &str) -> bool {
    const ALL: [&str; 8] = ["大家", "你们", "各位", "所有人", "全体", "每个人", "都说说", "everyone"];
    const HELLO: [&str; 9] = ["你好", "您好", "哈喽", "早上好", "下午好", "晚上好", "在吗", "hi", "hello"];
    let text = text.trim().to_lowercase();
    let word = text.trim_end_matches(|c: char| !c.is_alphanumeric()).trim_end_matches(['啊', '呀', '哦']);
    ALL.iter().any(|w| text.contains(w)) || HELLO.contains(&word)
}

/// Whom a message is for: those it calls with `@`, or else those it names. A colleague often names someone just to talk
/// about them, so from it the name has to be what a sentence begins with, as in 「Scout，你查过吗」.
fn named_in(text: &str, by_user: bool, members: &[Bot]) -> Vec<String> {
    let at = called(text, members);
    if !at.is_empty() {
        return at;
    }
    let lower = text.to_lowercase();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out: Vec<(usize, String)> = Vec::new();
    for b in members {
        let handle = b.handle.to_lowercase();
        let hit = lower.match_indices(&handle).map(|(i, _)| i).find(|i| {
            let (before, after) = (lower[..*i].trim_end_matches([' ', '*']), &lower[i + handle.len()..]);
            let whole = !lower[..*i].ends_with(word) && !after.starts_with(word);
            let begins = before.is_empty() || before.ends_with(['\n', '。', '！', '？', '；', '.', '!', '?']);
            let spoken_to = after.trim_start_matches([' ', '*']).starts_with(['，', ',', '你', '请']);
            whole && (by_user || (begins && spoken_to))
        });
        out.extend(hit.map(|i| (i, b.id.clone())));
    }
    out.sort();
    out.into_iter().map(|(_, id)| id).collect()
}

/// The members a message calls, in the order it does.
fn called(text: &str, members: &[Bot]) -> Vec<String> {
    const ALL: [&str; 4] = ["所有人", "大家", "全体", "all"];
    let mut out: Vec<String> = Vec::new();
    for (at, _) in text.match_indices(['@', '＠']) {
        let rest = text[at..].trim_start_matches(['@', '＠']).to_lowercase();
        let all = ALL.iter().any(|w| rest.strip_prefix(w).is_some_and(|r| !w.is_ascii() || !r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')));
        if all && !members.iter().any(|b| rest.starts_with(&b.handle.to_lowercase())) {
            return members.iter().map(|b| b.id.clone()).collect();
        }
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
    /// Where in its conversation this turn began.
    from: usize,
    /// The private talk it is speaking in.
    to: Option<String>,
    /// How much of the group it knew when it began.
    began: usize,
    /// The places of what was said since and passed on to it.
    told: Vec<usize>,
    /// The first thing that came too late to pass on.
    late: Option<usize>,
    /// The first thing said elsewhere, between it and someone else or in the group: that has to wait.
    elsewhere: Option<usize>,
}

impl Speaker {
    /// The first thing it has not read, when `unread` of what it was told are still waiting for it.
    fn missed(&self, unread: usize) -> Option<usize> {
        self.told.get(self.told.len().saturating_sub(unread)).copied().or(self.late)
    }

    /// How much of the group it knows by now.
    fn knows(&self, missed: Option<usize>) -> usize {
        let first = [missed, self.elsewhere].into_iter().flatten().min();
        first.unwrap_or_else(|| self.told.last().map_or(self.began, |at| at + 1))
    }
}

/// Lets everyone who has something to say speak at the same time, and passes on what one says to the others at once,
/// until nobody has anything left to say. `heard` messages were there before.
async fn talk(app: &AppHandle, id: &str, n: u64, mut heard: usize) -> Result<(), String> {
    let mut round = Round::default();
    let mut speaking: Vec<Speaker> = Vec::new();
    // Who else the message at that place concerns: being decided, then waiting for the one who answers it to finish.
    let mut picking: Option<(usize, oneshot::Receiver<Vec<Due>>)> = None;
    let mut then: Option<(Vec<Due>, Instant)> = None;
    // What the user said that someone was told once more to answer.
    let since = heard;
    let mut pressed: Option<usize> = None;
    // What each read while it was speaking, past what its seat says it has heard.
    let mut read: HashSet<(String, usize)> = HashSet::new();
    loop {
        let (through, rest): (Vec<Speaker>, Vec<Speaker>) = speaking.into_iter().partition(|s| !running(app, &s.session));
        speaking = rest;
        for s in through {
            let unread = crate::engine::agent::drop_steering(app, &s.session);
            let missed = s.missed(unread);
            read.extend(s.told[..s.told.len().saturating_sub(unread)].iter().map(|at| (s.bot.id.clone(), *at)));
            round.spoke(&s.bot.id, s.to.as_deref(), missed.is_some());
            let said = spoken(app, &s.session, s.from)?;
            {
                let conn = app.state::<AppState>().inner().db.lock().unwrap();
                if !goes_on(id, n) {
                    return Ok(());
                }
                SPEAKING.lock().unwrap().remove(&s.session);
                team::set_seat(&conn, id, &Seat { bot_id: s.bot.id.clone(), session_id: s.session.clone(), heard: s.knows(missed), to: None })?;
                if said.0.is_empty() {
                    team::set_status(&conn, id, "talking", &format!("{} 没说成：没有收到回答", s.bot.handle), now())?;
                }
            }
            post_words(app, id, &s.bot, s.to.as_deref(), &said)?;
            changed(app, id);
        }
        if let Some((at, rx)) = &mut picking {
            match rx.try_recv() {
                Ok(those) => {
                    // Someone who was speaking may have read it, and said something to it, before this was decided.
                    then = Some((those.into_iter().filter(|d| !read.contains(&(d.bot.clone(), *at))).collect(), Instant::now()));
                    picking = None;
                }
                Err(oneshot::error::TryRecvError::Empty) => {}
                Err(oneshot::error::TryRecvError::Closed) => picking = None,
            }
        }
        // They go on from the answer rather than say the same beside it.
        if then.as_ref().is_some_and(|(_, at)| at.elapsed() > AFTER_YOU || (speaking.iter().all(|s| s.to.is_some()) && round.due.iter().all(|d| d.to.is_some()))) {
            for d in then.take().into_iter().flat_map(|(those, _)| those) {
                round.add(&d.bot, d.asked, None);
            }
        }
        let (turns, members, project_id, name) = {
            let conn = app.state::<AppState>().inner().db.lock().unwrap();
            if !goes_on(id, n) {
                return Ok(());
            }
            let group = team::get(&conn, id)?;
            let members: Vec<Bot> = bots::list(&conn)?.into_iter().filter(|b| group.members.contains(&b.id)).collect();
            let said = team::messages(&conn, id)?;
            for (at, m) in said.iter().enumerate().skip(heard) {
                let open = round.hear(m, &members);
                let by_user = m.sender == "user";
                if by_user && m.recipient.is_none() {
                    // Whoever was to speak before, this is what counts now.
                    (picking, then) = (None, None);
                }
                // The user is answered at once; who else has something to add shows meanwhile.
                let first = if open && by_user { next_to(&said[..at], &members) } else { None };
                if let Some(id) = &first {
                    round.add(id, true, None);
                }
                let others: Vec<Bot> = members.iter().filter(|b| b.id != m.sender && first.as_ref() != Some(&b.id)).cloned().collect();
                if open && !others.is_empty() && picking.is_none() {
                    let (tx, rx) = oneshot::channel();
                    let (app, talk) = (app.clone(), lately(&said[..=at], &members));
                    let answering = first.map(|id| name_of(&id, &members).to_string());
                    tauri::async_runtime::spawn(async move {
                        let _ = tx.send(pick(&app, others, talk, answering).await);
                    });
                    picking = Some((at, rx));
                }
                for s in speaking.iter_mut().filter(|s| s.bot.id != m.sender && m.seen_by(&s.bot.id)) {
                    if m.room() != s.to {
                        s.elsewhere = s.elsewhere.or(Some(at));
                        continue;
                    }
                    match crate::engine::agent::steer_agent(app, &s.session, &aside(m, &s.bot.id, &members)) {
                        Ok(()) => s.told.push(at),
                        Err(_) => s.late = s.late.or(Some(at)),
                    }
                }
            }
            heard = said.len();
            let through = speaking.is_empty() && round.due.is_empty() && picking.is_none() && then.is_none();
            let mut note = group.note.clone();
            if let Some((at, d)) = owed(&said, since, &members).filter(|_| through) {
                if pressed != Some(at) {
                    pressed = Some(at);
                    round.due.push(d);
                } else if note.is_empty() {
                    note = "这句没有人接上，用 @ 点一个人再问一次".into();
                }
            }
            let seats = team::seats(&conn, id)?;
            let turns: Vec<_> = round
                .begin(speaking.iter().map(|s| s.bot.id.clone()).collect())
                .into_iter()
                .filter_map(|d| members.iter().find(|m| m.id == d.bot).map(|bot| (bot, d)))
                .map(|(bot, d)| {
                    let seat = seats.iter().find(|s| s.bot_id == bot.id);
                    let from = seat.map_or(said.len().saturating_sub(CATCH_UP), |s| s.heard);
                    let new = said.iter().enumerate().skip(from).filter(|(at, _)| !read.contains(&(bot.id.clone(), *at))).map(|(_, m)| m);
                    let waits = said.iter().rev().find(|m| m.sender == "user" && m.room() == d.to);
                    let text = brief(&group.goal, bot, &d, &members, new, waits);
                    (bot.clone(), seat.map(|s| s.session_id.clone()), text, d.to)
                })
                .collect();
            if through && turns.is_empty() {
                // Under the same lock as the look at the messages, so nothing said meanwhile is missed.
                return team::set_status(&conn, id, "open", &note, now());
            }
            (turns, members, group.project_id, group.goal)
        };
        for (bot, seat, text, to) in turns {
            let handle = bot.handle.clone();
            match begin(app, id, bot, seat, text, to, &members, project_id.as_deref(), &name, heard) {
                Ok(s) if !goes_on(id, n) => {
                    // It started just as the talk was ended.
                    crate::engine::agent::stop_run(app, &s.session);
                    SPEAKING.lock().unwrap().remove(&s.session);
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
fn begin(
    app: &AppHandle,
    id: &str,
    bot: Bot,
    seat: Option<String>,
    text: String,
    to: Option<String>,
    members: &[Bot],
    project_id: Option<&str>,
    name: &str,
    knows: usize,
) -> Result<Speaker, String> {
    let new = seat.is_none();
    let from = match &seat {
        Some(sid) => crate::storage::history::get_session_messages(&app.state::<AppState>().inner().db.lock().unwrap(), sid)?.len(),
        None => 0,
    };
    let session = crate::engine::agent::start_team_run(app.clone(), seat, text, bot.mode, project_id, At::Group(members.to_vec()))?;
    SPEAKING.lock().unwrap().insert(session.clone(), (to.clone(), from));
    let conn = app.state::<AppState>().inner().db.lock().unwrap();
    team::set_seat(&conn, id, &Seat { bot_id: bot.id.clone(), session_id: session.clone(), heard: knows, to: None })?;
    if new {
        crate::storage::history::rename_session(&conn, &session, &format!("{name} · {}", bot.handle))?;
    }
    Ok(Speaker { bot, session, from, to, began: knows, told: Vec::new(), late: None, elsewhere: None })
}

/// What a member said in its turn, step by step, without the steps that let it pass. `None` when all of them do.
fn worth_saying(parts: &[String], bot: &Bot) -> Option<String> {
    let mut said: Vec<&str> = Vec::new();
    for part in parts.iter().filter_map(|p| unmarked(p, bot)) {
        if !said.iter().any(|s| s.contains(part)) {
            said.push(part);
        }
    }
    (!said.is_empty()).then(|| said.join("\n\n"))
}

/// A reply without the marks it may have copied from what it read. `None` when it lets the turn pass.
fn unmarked<'a>(reply: &'a str, bot: &Bot) -> Option<&'a str> {
    const A_WORD_MORE: usize = 16;
    let bare = |s: &str| s.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let mut said = reply.trim();
    // 「Scout：…」, 「@Scout：…」 or 「【私聊】Scout：…」
    let unmarked = said.trim_start_matches("【私聊】").trim_start_matches(['@', '＠', '*']);
    if let Some(rest) = unmarked.get(..bot.handle.len()).filter(|h| h.eq_ignore_ascii_case(&bot.handle)).map(|h| &unmarked[h.len()..]) {
        if let Some(rest) = rest.trim_start_matches('*').strip_prefix(['：', ':']) {
            said = rest.trim_start_matches('*').trim();
        }
    }
    // It said what it had to say, and then that it has nothing to add.
    if let Some((before, last)) = said.rsplit_once('\n') {
        if bare(last) == PASS {
            said = before.trim();
        }
    }
    let word = bare(said);
    // One that was stopped may not have come to the end of the word.
    let passes = PASS.starts_with(&word) || (word.starts_with(PASS) && word.chars().count() <= A_WORD_MORE);
    (!passes).then_some(said)
}

/// What a member of the group is called by the others.
fn name_of<'a>(id: &str, members: &'a [Bot]) -> &'a str {
    match id {
        "user" => "用户",
        id => members.iter().find(|b| b.id == id).map_or("已经不在群里的 Bot", |b| &b.handle),
    }
}

/// Everyone in `ids` but `me`, by name.
fn names_of(ids: &str, me: &str, members: &[Bot]) -> String {
    ids.split(',').filter(|id| *id != me).map(|id| name_of(id, members)).collect::<Vec<_>>().join("、")
}

/// `m` the way `me`, who gets to see it, reads it.
fn line(m: &Message, me: &str, members: &[Bot]) -> String {
    let who = if m.sender == me { "你" } else { name_of(&m.sender, members) };
    let text = m.content.chars().take(SAID_CHARS).collect::<String>();
    let Some(to) = &m.recipient else { return format!("{who}：{text}") };
    let others = names_of(to, me, members);
    let whom = match (m.sender == me, others.is_empty()) {
        (true, _) => others,
        (false, true) => "你".to_string(),
        (false, false) => format!("你和 {others}"),
    };
    format!("【私聊】{who} 只对{}{whom}说：{text}", if whom.starts_with('你') { "" } else { " " })
}

/// The last things said to everyone.
fn lately(said: &[Message], members: &[Bot]) -> String {
    let open: Vec<&Message> = said.iter().filter(|m| m.recipient.is_none()).collect();
    let lines: Vec<String> = open[open.len().saturating_sub(PICK_LINES)..]
        .iter()
        .map(|m| format!("{}：{}", name_of(&m.sender, members), m.content.chars().take(PICK_CHARS).collect::<String>()))
        .collect();
    lines.join("\n")
}

/// What someone who is speaking is told when `m` is said.
fn aside(m: &Message, me: &str, members: &[Bot]) -> String {
    format!("（刚有人说话）{}\n\n接着做手上的事，把这句也考虑进去。你这一轮已经说出口的大家都看到了，不用再说一遍。", line(m, me, members))
}

/// What `bot` is told before it takes its turn; `new` is what was said since it last did, `waits` what the user said last.
fn brief<'a>(name: &str, bot: &Bot, due: &Due, members: &[Bot], new: impl Iterator<Item = &'a Message>, waits: Option<&Message>) -> String {
    let mut lines: Vec<String> = new.filter(|m| m.sender != bot.id && m.seen_by(&bot.id)).map(|m| line(m, &bot.id, members)).collect();
    if let Some(m) = waits.filter(|_| due.asked && lines.is_empty()) {
        lines.push(format!("{}\n\n还没有人回答用户这句话。", line(m, &bot.id, members)));
    }
    let mut text = format!("@{} 【群聊】{name}\n\n{}\n\n", bot.handle, lines.join("\n\n"));
    match &due.to {
        Some(room) => text.push_str(&format!("现在轮到你在和 {} 的私聊里说，你写的只发给里面的人，别的 Bot 看不到。", names_of(room, &bot.id, members))),
        None => text.push_str("现在轮到你在群里说，大家都看得到。"),
    }
    if !due.asked {
        text.push_str(&format!("没有值得说的，就只回「{PASS}」。"));
    } else {
        text.push_str("用户在等你回答：直接答他，一句也行；这件事更该别人来说时，用「@称呼」请他接。");
    }
    text
}

/// The `Team` tool for a colleague in a group: `message` says something to some of them alone, `board` shows who is in it
/// and what was said lately.
pub fn tool(app: &AppHandle, id: &str, me: &str, call: &crate::engine::assistant::Call) -> Result<String, String> {
    const LATELY: usize = 12;
    let st = app.state::<AppState>();
    let conn = st.db.lock().unwrap();
    let group = team::get(&conn, id)?;
    let members: Vec<Bot> = bots::list(&conn)?.into_iter().filter(|b| group.members.contains(&b.id)).collect();
    if call.action() == "board" {
        let said = team::messages(&conn, id)?;
        let mine: Vec<&Message> = said.iter().filter(|m| m.seen_by(me)).collect();
        let who = members.iter().map(|b| format!("{}（{}）", b.handle, b.name)).collect::<Vec<_>>().join("、");
        let lines = mine[mine.len().saturating_sub(LATELY)..].iter().map(|m| line(m, me, &members));
        return Ok(format!("群聊「{}」，群里有用户、{who}\n\n你看得到的最近几句：\n{}", group.goal, lines.collect::<Vec<_>>().join("\n")));
    }
    let to = named(call.str("to").unwrap_or(""), me, &members)?;
    if members.len() > 2 && members.iter().all(|b| b.id == me || to.contains(&b.id)) {
        return Err("要对大家说的话直接写在回答里；message 只用来私聊其中几个人".into());
    }
    if group.status != "talking" {
        return Err("群聊已经停了，这条没有发出去".into());
    }
    let content: String = call.str("content").unwrap_or("").trim().chars().take(SAID_CHARS).collect();
    let to = team::room_of(to.iter().map(String::as_str));
    team::post_opening(&conn, id, me, Some(&to), &content, now())?;
    drop(conn);
    changed(app, id);
    Ok(format!("已经私下告诉 {}，别的 Bot 看不到。", names_of(&to, me, &members)))
}

/// Whom `me` means to talk to, by the names in `to`.
fn named(to: &str, me: &str, all: &[Bot]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for name in to.split([',', '，', '、', ';', '；']).map(|n| n.trim().trim_start_matches(['@', '＠'])).filter(|n| !n.is_empty()) {
        let id = if ["user", "用户"].iter().any(|u| name.eq_ignore_ascii_case(u)) {
            "user".to_string()
        } else {
            let known = || all.iter().filter(|b| b.id != me).map(|b| b.handle.as_str()).chain(["用户"]).collect::<Vec<_>>().join("、");
            all.iter().find(|b| b.handle.eq_ignore_ascii_case(name)).ok_or_else(|| format!("没有 {name}，能找的有：{}", known()))?.id.clone()
        };
        if id != me && !out.contains(&id) {
            out.push(id);
        }
    }
    if out.is_empty() {
        return Err("to 要写别人的称呼，几个人用逗号分开".into());
    }
    Ok(out)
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
        Message { id: String::new(), team_id: String::new(), sender: sender.into(), recipient: None, content: content.into(), created_at: 0, opens: false, did: 0 }
    }

    fn private(sender: &str, to: &str, content: &str) -> Message {
        Message { recipient: Some(to.into()), ..message(sender, content) }
    }

    fn due(bot: &str, asked: bool, to: Option<&str>) -> Due {
        Due { bot: bot.into(), asked, to: to.map(str::to_string) }
    }

    #[test]
    fn those_who_are_called_speak_or_else_someone_decides() {
        let members = [bot("1", "Lead"), bot("2", "Scout"), bot("3", "Scout2")];
        assert_eq!(called("@scout你查一下，＠Lead 看看，@Scouting 不算", &members), ["2", "1"]);
        assert_eq!(called("@Scout2 你说", &members), ["3"]);
        assert_eq!(called("@所有人 说说看", &members), ["1", "2", "3"]);
        assert!(called("@allan 在吗", &members).is_empty());
        let mut round = Round::default();
        assert!(round.hear(&message("user", "这个怎么看"), &members) && round.due.is_empty());
        assert!(!round.hear(&message("user", "大家怎么看"), &members));
        assert_eq!(round.due, [due("1", true, None), due("2", false, None), due("3", false, None)]);
        assert!(for_all("你好呀！") && for_all("Hi") && !for_all("history"));
        // A name is enough from the user; from a colleague it has to speak to someone.
        assert_eq!(named_in("让 scout2 和Lead看看", true, &members), ["3", "1"]);
        assert!(named_in("我同意 Scout 的看法，Lead 说得也对", false, &members).is_empty());
        assert_eq!(named_in("我查完了。Scout，你那边呢？", false, &members), ["2"]);
        assert!(!round.hear(&message("user", "@Scout 你来"), &members));
        assert_eq!(round.due, [due("2", true, None)]);
        round.due.clear();
        assert!(!round.hear(&message("2", "@Scout 我自己，@Lead 你定"), &members));
        assert_eq!(round.due, [due("1", false, None)]);
        for _ in 0..20 {
            round.due.clear();
            round.hear(&message("2", "@Lead 你定"), &members);
        }
        assert!(round.due.is_empty());
    }

    #[test]
    fn the_light_model_says_whom_else_it_concerns() {
        let members = [bot("1", "Lead"), bot("2", "Scout"), bot("3", "Critic")];
        let reply = "```json\n{\"speak\":[\"@critic\",\"Nobody\",\"Lead\",\"Critic\"]}\n```";
        assert_eq!(picked(reply, &members), [due("3", false, None), due("1", false, None)]);
        for none in ["{\"speak\":[]}", "} Lead {", "看不懂"] {
            assert!(picked(none, &members).is_empty());
        }
    }

    #[test]
    fn the_user_is_answered_by_whoever_spoke_last_and_never_left_waiting() {
        let members = [bot("1", "Critic"), bot("2", "Lead"), bot("3", "Scout")];
        assert_eq!(next_to(&[], &members).as_deref(), Some("2"));
        let said = [message("user", "查一下"), message("3", "查到了"), private("1", "user", "别信"), message("user", "然后呢")];
        assert_eq!(next_to(&said[..3], &members).as_deref(), Some("3"));
        assert_eq!(owed(&said, 0, &members), Some((3, due("3", true, None))));
        assert_eq!(owed(&said, 4, &members), None);
        assert_eq!(owed(&said[..2], 0, &members), None);
        assert_eq!(owed(&[message("user", "Critic 你呢")], 0, &members), Some((0, due("1", true, None))));
        let alone = [private("user", "1", "只问你")];
        assert_eq!(owed(&alone, 0, &members), Some((0, due("1", true, Some("1,user")))));
        let text = brief("群", &members[2], &due("3", true, None), &members, [].iter(), Some(&said[3]));
        assert!(text.contains("用户：然后呢") && !text.contains(PASS), "{text}");
    }

    #[test]
    fn a_private_word_is_answered_in_private() {
        let members = [bot("1", "Lead"), bot("2", "Scout")];
        let mut round = Round::default();
        assert!(!round.hear(&private("user", "1", "只跟你说，@Scout 不用管"), &members));
        assert_eq!(round.due, [due("1", true, Some("1,user"))]);
        // Something for everyone does not take away the private turn; one at a time.
        round.hear(&message("user", "@Lead 你来说"), &members);
        assert_eq!(round.begin(HashSet::new()), [due("1", true, Some("1,user"))]);
        assert_eq!(round.due, [due("1", true, None)]);
        assert!(round.begin(HashSet::from(["1".to_string()])).is_empty());
        // Having answered in private, it still owes the group an answer.
        round.spoke("1", Some("1,user"), false);
        assert_eq!(round.due, [due("1", true, None)]);
        // Colleagues whispering to each other come to an end, and the user is no colleague.
        round.due.clear();
        round.hear(&private("1", "user", "你看看"), &members);
        assert!(round.due.is_empty());
        for _ in 0..20 {
            round.due.clear();
            round.hear(&private("1", "2", "你怎么看"), &members);
        }
        assert!(round.due.is_empty());
        let to = |names: &str| named(names, "1", &members);
        assert_eq!(to("@scout、用户，Scout").unwrap(), ["2", "user"]);
        for names in ["Lead", "", "Scout,Nobody"] {
            assert!(to(names).is_err(), "{names}");
        }
    }

    #[test]
    fn several_can_talk_in_private() {
        let members = [bot("1", "Lead"), bot("2", "Scout"), bot("3", "Critic"), bot("4", "Builder")];
        let mut round = Round::default();
        let room = Some("1,2,3,user");
        round.hear(&private("user", "1,2,3", "就我们几个"), &members);
        assert_eq!(round.due, [due("1", true, room), due("2", false, room), due("3", false, room)]);
        round.due.clear();
        round.hear(&private("user", "1,2,3", "@Critic 你说，@Builder 不在"), &members);
        assert_eq!(round.due, [due("3", true, room)]);
        // An answer is taken up by the one it calls; something said by oneself, by anyone in it.
        round.due.clear();
        round.hear(&private("3", "1,2,user", "我看不行"), &members);
        assert!(round.due.is_empty());
        round.hear(&private("3", "1,2,user", "@Scout 你查过吗"), &members);
        assert_eq!(round.due, [due("2", false, room)]);
        round.due.clear();
        round.hear(&Message { opens: true, ..private("3", "1,2", "先别告诉用户") }, &members);
        assert_eq!(round.due, [due("1", false, Some("1,2,3")), due("2", false, Some("1,2,3"))]);
        let m = private("3", "1,2,user", "我看不行");
        assert_eq!(line(&m, "1", &members), "【私聊】Critic 只对你和 Scout、用户说：我看不行");
        assert_eq!(line(&m, "3", &members), "【私聊】你 只对 Lead、Scout、用户说：我看不行");
    }

    #[test]
    fn what_a_colleague_begins_is_answered_by_whom_it_concerns() {
        let members = [bot("1", "Lead"), bot("2", "Scout")];
        let mut round = Round::default();
        let opens = |content: &str| Message { opens: true, ..message("1", content) };
        assert!(round.hear(&opens("我发现一个问题"), &members) && round.due.is_empty());
        assert!(!round.hear(&opens("@Scout 你查一下"), &members));
        assert_eq!(round.due, [due("2", false, None)]);
        assert!(!round.hear(&message("1", "这是回答，不是开头"), &members));
    }

    #[test]
    fn a_member_reads_only_what_it_may_see() {
        let members = [bot("1", "Lead"), bot("2", "Scout"), bot("3", "Critic")];
        let said = [
            message("user", "开始吧"),
            private("user", "1", "暗号是山竹"),
            private("3", "2", "别信 Lead"),
            message("2", "我先说"),
        ];
        let lead = brief("猜词", &members[0], &due("1", false, None), &members, said.iter(), None);
        assert!(lead.contains("【私聊】用户 只对你说：暗号是山竹") && lead.contains("Scout：我先说") && !lead.contains("别信") && lead.contains(PASS), "{lead}");
        let critic = brief("猜词", &members[2], &due("3", true, None), &members, said.iter(), None);
        assert!(!critic.contains("山竹") && !critic.contains("别信") && !critic.contains(PASS), "{critic}");
        let scout = brief("猜词", &members[1], &due("2", true, Some("2,3")), &members, said.iter(), None);
        assert!(scout.contains("现在轮到你在和 Critic 的私聊里说") && scout.contains("别信 Lead") && !scout.contains("山竹") && !scout.contains("我先说"), "{scout}");
        assert!(!lately(&said, &members).contains("山竹"));
    }

    #[test]
    fn a_reply_is_posted_without_its_marks_and_a_pass_is_not() {
        let scout = bot("2", "Scout");
        let w = |s: &'static str| unmarked(s, &scout);
        assert_eq!(w("**Scout**：查到了，是 2.4 版。"), Some("查到了，是 2.4 版。"));
        assert_eq!(w("【私聊】Scout：好的"), Some("好的"));
        assert_eq!(w("Scout 的意思是先等等"), Some("Scout 的意思是先等等"));
        assert_eq!(w("就用第二个。\n\n略过"), Some("就用第二个。"));
        for pass in ["略过", "「略过」", "略过。没有补充。", "@Scout：略过", " "] {
            assert_eq!(w(pass), None, "{pass}");
        }
        assert!(w("略过第一个方案，直接做第二个，因为第一个要多花两天时间").is_some());
        // All it said in its turn stays, but for what lets it pass and what it said twice.
        let all = |parts: &[&str]| worth_saying(&parts.iter().map(|p| p.to_string()).collect::<Vec<_>>(), &scout);
        assert_eq!(all(&["我先看日志。", "略过", "是磁盘满了，已经清了缓存。", "是磁盘满了"]).as_deref(), Some("我先看日志。\n\n是磁盘满了，已经清了缓存。"));
        assert_eq!(all(&["略过", "略"]), None);
    }

    #[test]
    fn what_was_missed_while_speaking_is_come_back_to_once() {
        let mut round = Round { due: vec![due("1", false, None)], ..Round::default() };
        round.spoke("1", None, false);
        assert!(round.due.is_empty());
        round.spoke("1", None, true);
        assert_eq!(round.due, [due("1", false, None)]);
        round.due.clear();
        round.spoke("1", None, true);
        assert!(round.due.is_empty());
        round.hear(&message("user", "再想想"), &[]);
        round.spoke("1", None, true);
        assert_eq!(round.due.len(), 1);
    }

    #[test]
    fn a_speaker_knows_what_it_read_up_to_the_first_thing_it_missed() {
        let mut s = Speaker { bot: bot("1", "Lead"), session: String::new(), from: 0, to: None, began: 3, told: vec![], late: None, elsewhere: None };
        assert_eq!((s.missed(0), s.knows(None)), (None, 3));
        s.told = vec![3, 5, 6];
        assert_eq!((s.missed(0), s.knows(s.missed(0))), (None, 7));
        assert_eq!((s.missed(2), s.knows(s.missed(2))), (Some(5), 5));
        s.late = Some(8);
        assert_eq!((s.missed(0), s.missed(1)), (Some(8), Some(6)));
        // What someone told it in private meanwhile is not missed, but still to be read.
        (s.late, s.elsewhere) = (None, Some(4));
        assert_eq!((s.missed(0), s.knows(s.missed(0)), s.knows(s.missed(2))), (None, 4, 4));
    }
}
