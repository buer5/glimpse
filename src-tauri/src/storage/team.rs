//! Agent Team: a goal the lead splits into task cards on a shared board, worked through by the
//! colleagues in parallel, with a mailbox between them.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS teams (
            id TEXT PRIMARY KEY,
            goal TEXT NOT NULL,
            lead_id TEXT NOT NULL,
            members TEXT NOT NULL,
            project_id TEXT,
            status TEXT NOT NULL,
            note TEXT NOT NULL DEFAULT '',
            summary TEXT NOT NULL DEFAULT '',
            summary_session TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS team_tasks (
            id TEXT PRIMARY KEY,
            team_id TEXT NOT NULL,
            seq INTEGER NOT NULL,
            subject TEXT NOT NULL,
            description TEXT NOT NULL,
            blocked_by TEXT NOT NULL DEFAULT '[]',
            assignee TEXT,
            status TEXT NOT NULL,
            owner TEXT,
            session_id TEXT,
            result TEXT NOT NULL DEFAULT '',
            updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_team_tasks_team ON team_tasks(team_id, seq);
        CREATE TABLE IF NOT EXISTS team_messages (
            id TEXT PRIMARY KEY,
            team_id TEXT NOT NULL,
            sender TEXT NOT NULL,
            recipient TEXT,
            content TEXT NOT NULL,
            delivered INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_team_messages_team ON team_messages(team_id, created_at);
        CREATE TABLE IF NOT EXISTS team_seats (
            team_id TEXT NOT NULL,
            bot_id TEXT NOT NULL,
            session_id TEXT NOT NULL,
            heard INTEGER NOT NULL,
            PRIMARY KEY (team_id, bot_id)
        );",
    )
    .map_err(|e| format!("Failed to create team tables: {e}"))?;
    // Runs do not survive a restart: what was under way when the app closed stopped there.
    conn.execute(
        "UPDATE team_tasks SET status = 'failed', result = '应用关闭时中断' WHERE status = 'in_progress'",
        [],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE teams SET status = 'stopped', note = '应用关闭时中断' WHERE status IN ('planning', 'running', 'summarizing')",
        [],
    )
    .map_err(|e| e.to_string())?;
    conn.execute("UPDATE teams SET status = 'open' WHERE status = 'talking'", []).map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Team {
    pub id: String,
    /// `work`: a goal split into tasks. `chat`: a group that keeps talking.
    pub kind: String,
    /// What it is to get done; the name of a group.
    pub goal: String,
    pub lead_id: String,
    /// The colleagues taking tasks or in the group, by id.
    pub members: Vec<String>,
    /// Optional project whose folder, instructions and memory this team works in.
    pub project_id: Option<String>,
    /// `planning` · `running` · `summarizing` · `done` · `stopped` · `failed`; a group is `open` or `talking`.
    pub status: String,
    /// Why it stopped or failed.
    pub note: String,
    /// The lead's report once every task is through.
    pub summary: String,
    pub summary_session: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Task {
    pub id: String,
    pub team_id: String,
    /// 1-based position on the board; `blocked_by` refers to these.
    pub seq: i64,
    pub subject: String,
    pub description: String,
    pub blocked_by: Vec<i64>,
    /// The colleague the lead meant it for; anyone free takes it when empty.
    pub assignee: Option<String>,
    /// `pending` · `in_progress` · `completed` · `failed`.
    pub status: String,
    /// The colleague working or done with it.
    pub owner: Option<String>,
    pub session_id: Option<String>,
    pub result: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Message {
    pub id: String,
    pub team_id: String,
    /// A colleague's id, or `user`.
    pub sender: String,
    /// A colleague's id, or `user`; `None` is everyone. In a group it is said in private, and can be for several: their
    /// ids with commas between them.
    pub recipient: Option<String>,
    pub content: String,
    pub created_at: i64,
    /// A colleague began to talk here by itself, rather than answering.
    pub opens: bool,
    /// How many tools it used to say this.
    pub did: usize,
}

/// What a private talk goes by: the ids of everyone in it.
pub fn room_of<'a>(ids: impl IntoIterator<Item = &'a str>) -> String {
    let mut ids: Vec<&str> = ids.into_iter().filter(|id| !id.is_empty()).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.join(",")
}

/// Who else is in the private talk `room`, the way a message there names its recipients.
pub fn others_in(room: &str, me: &str) -> String {
    room.split(',').filter(|id| *id != me).collect::<Vec<_>>().join(",")
}

impl Message {
    /// Whether `who` gets to see this: what everyone does, and what it wrote or was sent.
    pub fn seen_by(&self, who: &str) -> bool {
        self.recipient.as_deref().is_none_or(|r| self.sender == who || r.split(',').any(|id| id == who))
    }

    /// The private talk this belongs to; `None` for what everyone sees.
    pub fn room(&self) -> Option<String> {
        let to = self.recipient.as_deref()?;
        Some(room_of(to.split(',').chain([self.sender.as_str()])))
    }
}

/// Where a colleague follows a group: a conversation of its own, and how many of the group's messages it has heard.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Seat {
    pub bot_id: String,
    pub session_id: String,
    pub heard: usize,
    /// The private talk it is speaking in right now; not stored.
    pub to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Board {
    pub team: Team,
    pub tasks: Vec<Task>,
    pub messages: Vec<Message>,
    pub seats: Vec<Seat>,
}

/// A task as the lead planned it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Planned {
    pub subject: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub blocked_by: Vec<i64>,
    #[serde(default)]
    pub assignee: Option<String>,
}

const TEAM_COLUMNS: &str = "id, goal, lead_id, members, project_id, status, note, summary, summary_session, created_at, updated_at, kind";
const TASK_COLUMNS: &str = "id, team_id, seq, subject, description, blocked_by, assignee, status, owner, session_id, result, updated_at";

fn read_team(r: &rusqlite::Row) -> rusqlite::Result<Team> {
    let members: String = r.get(3)?;
    Ok(Team {
        id: r.get(0)?,
        goal: r.get(1)?,
        lead_id: r.get(2)?,
        members: serde_json::from_str(&members).unwrap_or_default(),
        project_id: r.get(4)?,
        status: r.get(5)?,
        note: r.get(6)?,
        summary: r.get(7)?,
        summary_session: r.get(8)?,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
        kind: r.get(11)?,
    })
}

fn read_task(r: &rusqlite::Row) -> rusqlite::Result<Task> {
    let blocked: String = r.get(5)?;
    Ok(Task {
        id: r.get(0)?,
        team_id: r.get(1)?,
        seq: r.get(2)?,
        subject: r.get(3)?,
        description: r.get(4)?,
        blocked_by: serde_json::from_str(&blocked).unwrap_or_default(),
        assignee: r.get(6)?,
        status: r.get(7)?,
        owner: r.get(8)?,
        session_id: r.get(9)?,
        result: r.get(10)?,
        updated_at: r.get(11)?,
    })
}

pub fn create(
    conn: &Connection,
    goal: &str,
    lead_id: &str,
    members: &[String],
    project_id: Option<&str>,
    now: i64,
) -> Result<Team, String> {
    let id = Uuid::new_v4().to_string();
    let members_json = serde_json::to_string(members).map_err(|e| e.to_string())?;
    let project_id = project_id.map(str::trim).filter(|p| !p.is_empty());
    conn.execute(
        "INSERT INTO teams(id, goal, lead_id, members, project_id, status, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, 'planning', ?6, ?6)",
        params![id, goal.trim(), lead_id, members_json, project_id, now],
    )
    .map_err(|e| format!("建立团队失败：{e}"))?;
    get(conn, &id)
}

/// Opens a group of the colleagues `members`.
pub fn create_group(conn: &Connection, name: &str, members: &[String], project_id: Option<&str>, now: i64) -> Result<Team, String> {
    let lead = members.first().ok_or("至少选一个 Bot")?;
    let team = create(conn, name, lead, members, project_id, now)?;
    conn.execute("UPDATE teams SET kind = 'chat', status = 'open' WHERE id = ?1", [&team.id]).map_err(|e| e.to_string())?;
    get(conn, &team.id)
}

/// Gives a group another name or other members.
pub fn change_group(conn: &Connection, id: &str, name: &str, members: &[String]) -> Result<(), String> {
    let members_json = serde_json::to_string(members).map_err(|e| e.to_string())?;
    conn.execute("UPDATE teams SET goal = ?2, members = ?3 WHERE id = ?1 AND kind = 'chat'", params![id, name.trim(), members_json])
        .map(|_| ())
        .map_err(|e| format!("改群聊失败：{e}"))
}

/// The seats of a group whose conversations are still there.
pub fn seats(conn: &Connection, team_id: &str) -> Result<Vec<Seat>, String> {
    let mut stmt = conn
        .prepare("SELECT bot_id, session_id, heard FROM team_seats WHERE team_id = ?1 AND session_id IN (SELECT id FROM sessions)")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([team_id], |r| Ok(Seat { bot_id: r.get(0)?, session_id: r.get(1)?, heard: r.get(2)?, to: None }))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取群聊失败：{e}"))
}

pub fn set_seat(conn: &Connection, team_id: &str, seat: &Seat) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO team_seats(team_id, bot_id, session_id, heard) VALUES (?1, ?2, ?3, ?4)",
        params![team_id, seat.bot_id, seat.session_id, seat.heard],
    )
    .map(|_| ())
    .map_err(|e| format!("记录群聊失败：{e}"))
}

/// The group a colleague follows in this conversation, and which colleague that is.
pub fn seat_of_session(conn: &Connection, session_id: &str) -> Result<Option<(String, String)>, String> {
    conn.query_row("SELECT team_id, bot_id FROM team_seats WHERE session_id = ?1", [session_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(|e| e.to_string())
}

/// Whether the colleague who follows a group in this conversation has talked to someone there in private.
pub fn knows_private(conn: &Connection, session_id: &str) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM team_seats s JOIN team_messages m ON m.team_id = s.team_id
                       WHERE s.session_id = ?1 AND m.recipient IS NOT NULL
                         AND (m.sender = s.bot_id OR instr(',' || m.recipient || ',', ',' || s.bot_id || ',') > 0))",
        [session_id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

/// Removes a team with its board, its messages and its seats.
pub fn delete(conn: &Connection, id: &str) -> Result<(), String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for (table, column) in [("team_seats", "team_id"), ("team_messages", "team_id"), ("team_tasks", "team_id"), ("teams", "id")] {
        tx.execute(&format!("DELETE FROM {table} WHERE {column} = ?1"), [id]).map_err(|e| format!("删除 Team 失败：{e}"))?;
    }
    tx.commit().map_err(|e| e.to_string())
}

pub fn get(conn: &Connection, id: &str) -> Result<Team, String> {
    conn.query_row(&format!("SELECT {TEAM_COLUMNS} FROM teams WHERE id = ?1"), [id], read_team)
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "找不到这个团队任务".to_string())
}

/// The teams something last happened in, latest first.
pub fn list(conn: &Connection, limit: u32) -> Result<Vec<Team>, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT {TEAM_COLUMNS} FROM teams ORDER BY updated_at DESC, created_at DESC LIMIT ?1"))
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([limit], read_team).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取团队失败：{e}"))
}

pub fn board(conn: &Connection, id: &str) -> Result<Board, String> {
    let team = get(conn, id)?;
    Ok(Board { team, tasks: tasks(conn, id)?, messages: messages(conn, id)?, seats: seats(conn, id)? })
}

fn read_message(r: &rusqlite::Row) -> rusqlite::Result<Message> {
    Ok(Message {
        id: r.get(0)?,
        team_id: r.get(1)?,
        sender: r.get(2)?,
        recipient: r.get(3)?,
        content: r.get(4)?,
        created_at: r.get(5)?,
        opens: r.get(6)?,
        did: r.get(7)?,
    })
}

/// Everything said in a team, in order.
pub fn messages(conn: &Connection, team_id: &str) -> Result<Vec<Message>, String> {
    let mut stmt = conn
        .prepare("SELECT id, team_id, sender, recipient, content, created_at, opens, did FROM team_messages WHERE team_id = ?1 ORDER BY created_at, rowid")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([team_id], read_message)
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取留言失败：{e}"))
}

pub fn tasks(conn: &Connection, team_id: &str) -> Result<Vec<Task>, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT {TASK_COLUMNS} FROM team_tasks WHERE team_id = ?1 ORDER BY seq"))
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([team_id], read_task).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取任务板失败：{e}"))
}

pub fn set_status(conn: &Connection, id: &str, status: &str, note: &str, now: i64) -> Result<(), String> {
    conn.execute("UPDATE teams SET status = ?2, note = ?3, updated_at = ?4 WHERE id = ?1", params![id, status, note, now])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn set_summary(conn: &Connection, id: &str, summary: &str, session_id: Option<&str>, now: i64) -> Result<(), String> {
    conn.execute(
        "UPDATE teams SET summary = ?2, summary_session = COALESCE(?3, summary_session), updated_at = ?4 WHERE id = ?1",
        params![id, summary, session_id, now],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Puts the lead's plan on the board. A task may only wait on tasks before it, which keeps the
/// board free of cycles.
pub fn add_tasks(conn: &Connection, team_id: &str, plan: &[Planned], now: i64) -> Result<(), String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for (i, t) in plan.iter().enumerate() {
        let seq = i as i64 + 1;
        let mut blocked: Vec<i64> = t.blocked_by.iter().copied().filter(|b| (1..seq).contains(b)).collect();
        blocked.sort_unstable();
        blocked.dedup();
        tx.execute(
            "INSERT INTO team_tasks(id, team_id, seq, subject, description, blocked_by, assignee, status, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8)",
            params![
                Uuid::new_v4().to_string(),
                team_id,
                seq,
                t.subject.trim(),
                t.description.trim(),
                serde_json::to_string(&blocked).map_err(|e| e.to_string())?,
                t.assignee.as_deref().filter(|a| !a.is_empty()),
                now
            ],
        )
        .map_err(|e| format!("写入任务板失败：{e}"))?;
    }
    tx.commit().map_err(|e| e.to_string())
}

/// The task `bot_id` takes next: the lowest one still pending whose blockers are all done, meant
/// for this colleague or for anyone. Marked in progress under its name.
pub fn claim_next(conn: &Connection, team_id: &str, bot_id: &str, now: i64) -> Result<Option<Task>, String> {
    let all = tasks(conn, team_id)?;
    let done = |seq: i64| all.iter().any(|t| t.seq == seq && t.status == "completed");
    let Some(next) = all
        .iter()
        .find(|t| t.status == "pending" && t.assignee.as_deref().is_none_or(|a| a == bot_id) && t.blocked_by.iter().all(|b| done(*b)))
    else {
        return Ok(None);
    };
    conn.execute(
        "UPDATE team_tasks SET status = 'in_progress', owner = ?2, updated_at = ?3 WHERE id = ?1 AND status = 'pending'",
        params![next.id, bot_id, now],
    )
    .map_err(|e| e.to_string())?;
    Ok(Some(Task { status: "in_progress".into(), owner: Some(bot_id.to_string()), updated_at: now, ..next.clone() }))
}

pub fn set_task_session(conn: &Connection, task_id: &str, session_id: &str) -> Result<(), String> {
    conn.execute("UPDATE team_tasks SET session_id = ?2 WHERE id = ?1", params![task_id, session_id])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn finish_task(conn: &Connection, task_id: &str, status: &str, result: &str, now: i64) -> Result<(), String> {
    conn.execute(
        "UPDATE team_tasks SET status = ?2, result = ?3, updated_at = ?4 WHERE id = ?1",
        params![task_id, status, result, now],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Pending tasks that can never start because a task they wait on failed.
pub fn fail_stranded(conn: &Connection, team_id: &str, now: i64) -> Result<usize, String> {
    let all = tasks(conn, team_id)?;
    let mut count = 0;
    for t in all.iter().filter(|t| t.status == "pending") {
        if t.blocked_by.iter().any(|b| all.iter().any(|o| o.seq == *b && o.status == "failed")) {
            finish_task(conn, &t.id, "failed", "前置任务没有完成", now)?;
            count += 1;
        }
    }
    Ok(count)
}

/// Resets a failed task (and any downstream tasks that failed only because their prerequisite
/// failed) back to `pending`. `assignee`: `None` keeps existing assignee, `Some(None)` opens it
/// to any free teammate, `Some(Some(bot_id))` assigns to `bot_id`.
pub fn reset_task_for_retry(
    conn: &Connection,
    team_id: &str,
    task_id: &str,
    assignee: Option<Option<&str>>,
    now: i64,
) -> Result<Task, String> {
    let all = tasks(conn, team_id)?;
    let target = all.iter().find(|t| t.id == task_id).ok_or("找不到这张任务卡")?;
    if target.status != "failed" {
        return Err("只能重试未完成的任务卡".into());
    }
    let next_assignee = match assignee {
        Some(a) => a,
        None => target.assignee.as_deref(),
    };
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute(
        "UPDATE team_tasks SET status = 'pending', owner = NULL, session_id = NULL, result = '', assignee = ?2, updated_at = ?3 WHERE id = ?1",
        params![task_id, next_assignee, now],
    )
    .map_err(|e| e.to_string())?;
    // Unblock downstream tasks that were marked failed only because of a failed prerequisite.
    let mut revived = vec![target.seq];
    let mut changed = true;
    while changed {
        changed = false;
        for t in &all {
            if t.id == task_id || t.status != "failed" || t.result != "前置任务没有完成" || revived.contains(&t.seq) {
                continue;
            }
            if t.blocked_by.iter().any(|b| revived.contains(b)) {
                tx.execute(
                    "UPDATE team_tasks SET status = 'pending', owner = NULL, session_id = NULL, result = '', updated_at = ?2 WHERE id = ?1",
                    params![t.id, now],
                )
                .map_err(|e| e.to_string())?;
                revived.push(t.seq);
                changed = true;
            }
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    tasks(conn, team_id)?
        .into_iter()
        .find(|t| t.id == task_id)
        .ok_or_else(|| "找不到这张任务卡".to_string())
}

/// The team task a session works on.
pub fn task_of_session(conn: &Connection, session_id: &str) -> Result<Option<Task>, String> {
    conn.query_row(&format!("SELECT {TASK_COLUMNS} FROM team_tasks WHERE session_id = ?1"), [session_id], read_task)
        .optional()
        .map_err(|e| e.to_string())
}

pub fn post(conn: &Connection, team_id: &str, sender: &str, recipient: Option<&str>, content: &str, delivered: bool, now: i64) -> Result<(), String> {
    conn.execute(
        "INSERT INTO team_messages(id, team_id, sender, recipient, content, delivered, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![Uuid::new_v4().to_string(), team_id, sender, recipient, content.trim(), delivered, now],
    )
    .map(|_| ())
    .map_err(|e| format!("留言失败：{e}"))
}

/// What the colleague `sender` says in a group in its turn, after using `did` tools.
pub fn post_said(conn: &Connection, team_id: &str, sender: &str, recipient: Option<&str>, content: &str, did: usize, now: i64) -> Result<(), String> {
    post(conn, team_id, sender, recipient, content, true, now)?;
    conn.execute("UPDATE team_messages SET did = ?1 WHERE rowid = last_insert_rowid()", [did]).map(|_| ()).map_err(|e| e.to_string())
}

/// Something the colleague `sender` says in a group without having been asked: to `recipient` alone, or to everyone.
pub fn post_opening(conn: &Connection, team_id: &str, sender: &str, recipient: Option<&str>, content: &str, now: i64) -> Result<(), String> {
    post(conn, team_id, sender, recipient, content, true, now)?;
    conn.execute("UPDATE team_messages SET opens = 1 WHERE rowid = last_insert_rowid()", [])
        .map(|_| ())
        .map_err(|e| format!("留言失败：{e}"))
}

/// How often the colleague `sender` began to talk since `since`.
pub fn openings_since(conn: &Connection, sender: &str, since: i64) -> Result<usize, String> {
    conn.query_row("SELECT COUNT(*) FROM team_messages WHERE sender = ?1 AND opens = 1 AND created_at >= ?2", params![sender, since], |r| r.get(0))
        .map_err(|e| e.to_string())
}

/// Messages for `bot_id` that it has not seen yet, marked as seen.
pub fn take_inbox(conn: &Connection, team_id: &str, bot_id: &str) -> Result<Vec<Message>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, team_id, sender, recipient, content, created_at, opens, did FROM team_messages
             WHERE team_id = ?1 AND delivered = 0 AND sender != ?2 AND (recipient = ?2 OR recipient IS NULL)
             ORDER BY created_at, rowid",
        )
        .map_err(|e| e.to_string())?;
    let list: Vec<Message> = stmt
        .query_map(params![team_id, bot_id], read_message)
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    // A broadcast stays for the others; only direct messages are used up.
    for m in list.iter().filter(|m| m.recipient.is_some()) {
        conn.execute("UPDATE team_messages SET delivered = 1 WHERE id = ?1", [&m.id]).map_err(|e| e.to_string())?;
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        conn
    }

    fn plan(subject: &str, blocked_by: &[i64], assignee: Option<&str>) -> Planned {
        Planned { subject: subject.into(), description: String::new(), blocked_by: blocked_by.to_vec(), assignee: assignee.map(str::to_string) }
    }

    #[test]
    fn tasks_are_claimed_in_order_once_unblocked() {
        let conn = db();
        let team = create(&conn, "做个网站", "lead", &["a".into(), "b".into()], None, 1).unwrap();
        add_tasks(&conn, &team.id, &[plan("调研", &[], None), plan("实现", &[1, 2, 9], None), plan("审查", &[2], Some("b"))], 1).unwrap();
        // A task cannot wait on itself or on one after it.
        assert_eq!(tasks(&conn, &team.id).unwrap()[1].blocked_by, vec![1]);

        let first = claim_next(&conn, &team.id, "a", 2).unwrap().unwrap();
        assert_eq!(first.subject, "调研");
        assert!(claim_next(&conn, &team.id, "b", 2).unwrap().is_none());
        finish_task(&conn, &first.id, "completed", "查好了", 3).unwrap();
        let second = claim_next(&conn, &team.id, "b", 4).unwrap().unwrap();
        assert_eq!(second.subject, "实现");
        // "审查" is meant for b and waits on "实现".
        assert_eq!(claim_next(&conn, &team.id, "a", 4).unwrap(), None);
        finish_task(&conn, &second.id, "failed", "", 5).unwrap();
        assert_eq!(fail_stranded(&conn, &team.id, 6).unwrap(), 1);
        assert!(tasks(&conn, &team.id).unwrap().iter().all(|t| t.status != "pending"));

        // Retrying the failed task also reopens the downstream stranded task.
        let retried = reset_task_for_retry(&conn, &team.id, &second.id, Some(Some("a")), 7).unwrap();
        assert_eq!((retried.status.as_str(), retried.assignee.as_deref()), ("pending", Some("a")));
        assert_eq!(tasks(&conn, &team.id).unwrap()[2].status, "pending");
    }

    #[test]
    fn direct_messages_are_read_once_and_broadcasts_reach_everyone() {
        let conn = db();
        let team = create(&conn, "目标", "lead", &["a".into(), "b".into()], Some("proj-1"), 1).unwrap();
        assert_eq!(team.project_id.as_deref(), Some("proj-1"));
        post(&conn, &team.id, "a", Some("b"), "接口改了", false, 1).unwrap();
        post(&conn, &team.id, "a", None, "我先做前端", false, 2).unwrap();
        assert_eq!(take_inbox(&conn, &team.id, "b").unwrap().len(), 2);
        assert_eq!(take_inbox(&conn, &team.id, "b").unwrap().len(), 1);
        assert!(take_inbox(&conn, &team.id, "a").unwrap().is_empty());
        assert_eq!(board(&conn, &team.id).unwrap().messages.len(), 2);
    }

    #[test]
    fn a_private_word_is_seen_by_those_in_it() {
        let m = |sender: &str, recipient: Option<&str>| Message {
            id: String::new(),
            team_id: String::new(),
            sender: sender.into(),
            recipient: recipient.map(str::to_string),
            content: String::new(),
            created_at: 0,
            opens: false,
            did: 0,
        };
        let private = m("user", Some("a"));
        assert!(private.seen_by("a") && private.seen_by("user") && !private.seen_by("b"));
        assert_eq!((private.room(), m("a", Some("user")).room()), (Some("a,user".to_string()), Some("a,user".to_string())));
        assert!(m("a", None).seen_by("b") && m("a", None).room().is_none());
        // Several can be in it, and it is the same talk whoever of them speaks.
        let three = m("user", Some("b,a"));
        assert!(three.seen_by("a") && three.seen_by("b") && !three.seen_by("c") && !three.seen_by("a,b"));
        assert_eq!((three.room().unwrap(), others_in("a,b,user", "b")), ("a,b,user".to_string(), "a,user".to_string()));
    }

    #[test]
    fn a_group_keeps_its_seats_until_it_is_deleted() {
        let conn = db();
        let group = create_group(&conn, "周末计划", &["a".into(), "b".into()], None, 1).unwrap();
        assert_eq!((group.kind.as_str(), group.status.as_str(), group.lead_id.as_str()), ("chat", "open", "a"));
        let sid = crate::storage::history::create_session_with_message(&conn, "t", "开发", "Glimpse Agent", "user", "user", "hi", 1).unwrap();
        set_seat(&conn, &group.id, &Seat { bot_id: "a".into(), session_id: sid.clone(), heard: 1, to: None }).unwrap();
        assert_eq!(seat_of_session(&conn, &sid).unwrap(), Some((group.id.clone(), "a".to_string())));
        post(&conn, &group.id, "user", Some("b"), "只跟你说", true, 2).unwrap();
        assert!(!knows_private(&conn, &sid).unwrap());
        post_opening(&conn, &group.id, "b", Some("user,a"), "悄悄话", 2).unwrap();
        assert!(knows_private(&conn, &sid).unwrap());
        assert_eq!(messages(&conn, &group.id).unwrap().iter().map(|m| m.opens).collect::<Vec<_>>(), [false, true]);
        assert_eq!((openings_since(&conn, "b", 2).unwrap(), openings_since(&conn, "b", 3).unwrap(), openings_since(&conn, "a", 0).unwrap()), (1, 0, 0));
        set_seat(&conn, &group.id, &Seat { bot_id: "b".into(), session_id: "gone".into(), heard: 4, to: None }).unwrap();
        assert_eq!(seats(&conn, &group.id).unwrap().iter().map(|s| s.bot_id.as_str()).collect::<Vec<_>>(), ["a"]);
        change_group(&conn, &group.id, "旅行", &["b".into()]).unwrap();
        assert_eq!(get(&conn, &group.id).unwrap().goal, "旅行");
        post(&conn, &group.id, "user", None, "去哪", true, 2).unwrap();
        delete(&conn, &group.id).unwrap();
        assert!(get(&conn, &group.id).is_err());
        assert!(messages(&conn, &group.id).unwrap().is_empty());
    }

    #[test]
    fn runs_cut_off_by_a_restart_are_marked_stopped() {
        let conn = db();
        let team = create(&conn, "目标", "lead", &["a".into()], None, 1).unwrap();
        add_tasks(&conn, &team.id, &[plan("一", &[], None)], 1).unwrap();
        claim_next(&conn, &team.id, "a", 2).unwrap();
        init_schema(&conn).unwrap();
        assert_eq!(get(&conn, &team.id).unwrap().status, "stopped");
        assert_eq!(tasks(&conn, &team.id).unwrap()[0].status, "failed");
    }
}
