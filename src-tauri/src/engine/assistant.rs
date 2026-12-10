//! The personal-assistant tools: the schedule (todos, reminders, important days), the memory
//! book, the user's own documents, habits, live info and the web. Chat, voice, the agent and
//! routines call this one set, so a capability added here reaches every surface.
//!
//! Every call has an [`Effect`]. Lookups run at once; additions run at once and leave an undo on
//! their card; changes and deletions wait for the user (a confirmation card in chat, the approval
//! flow in the agent; unattended routines cannot make them).

use crate::engine::reminders;
use crate::state::AppState;
use crate::storage::history::search_conversations;
use crate::storage::knowledge;
use crate::storage::life::{self, LifeNote, TodoFields};
use crate::storage::memory::{self, MemoryItem, UpsertMemoryInput};
use crate::storage::search::Query;
use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
use rusqlite::Connection;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Looks something up.
    Read,
    /// Adds something new; undone from its card.
    Create,
    /// Changes or removes existing data; runs once the user agrees.
    Change,
}

/// Who is calling, which decides the tools on offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Chat,
    Agent,
}

/// One validated call: the tool and its JSON arguments, `action` normalised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub tool: &'static str,
    pub args: Value,
}

impl Call {
    fn action(&self) -> &str {
        self.args["action"].as_str().unwrap_or("")
    }

    fn str(&self, key: &str) -> Option<&str> {
        str_arg(&self.args, key)
    }

    /// The call in the `{"tool": …, …args}` shape `parse` reads back, as stored on a pending card.
    pub fn to_json(&self) -> Value {
        let mut v = self.args.clone();
        v["tool"] = Value::String(self.tool.to_string());
        v
    }
}

/// What a finished call produced: text for the model and, for an addition, how to take it back.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub output: String,
    pub undo: Option<Value>,
}

impl Outcome {
    fn text(output: impl Into<String>) -> Self {
        Self { output: output.into(), undo: None }
    }

    fn undoable(output: impl Into<String>, kind: &str, id: &str) -> Self {
        Self { output: output.into(), undo: Some(json!({ "kind": kind, "id": id })) }
    }
}

pub const TOOL_NAMES: [&str; 10] =
    ["Agenda", "Todo", "Remind", "Memory", "Knowledge", "Life", "Info", "WebSearch", "WebFetch", "Agent"];

/// The actions of the tools that have them, with their effect; the first read and first create
/// action are the defaults when a call leaves `action` out.
fn actions(tool: &str) -> &'static [(&'static str, Effect)] {
    use Effect::*;
    match tool {
        "Todo" => &[("list", Read), ("add", Create), ("update", Change), ("done", Change), ("reopen", Change), ("delete", Change)],
        "Remind" => &[("list", Read), ("add", Create), ("cancel", Change)],
        "Memory" => &[("search", Read), ("save", Create), ("forget", Change)],
        "Knowledge" => &[("search", Read), ("read", Read)],
        "Life" => &[
            ("overview", Read),
            ("add_habit", Create),
            ("checkin", Create),
            ("add_countdown", Create),
            ("delete_habit", Change),
            ("delete_countdown", Change),
        ],
        _ => &[],
    }
}

/// Names models reach for instead of the listed actions.
fn action_alias(tool: &str, action: &str) -> String {
    let a = action.trim().to_ascii_lowercase();
    let mapped = match (tool, a.as_str()) {
        (_, "create" | "new" | "set") if tool != "Memory" && tool != "Life" => "add",
        ("Todo", "complete" | "finish" | "check" | "close") => "done",
        ("Todo", "undone" | "uncheck" | "open") => "reopen",
        ("Todo", "edit" | "change" | "modify") => "update",
        ("Todo", "remove") => "delete",
        ("Todo" | "Remind", "show" | "all" | "query" | "get") => "list",
        ("Remind", "delete" | "remove") => "cancel",
        ("Memory", "add" | "remember" | "create" | "new") => "save",
        ("Memory", "list" | "find" | "query" | "get") => "search",
        ("Memory", "delete" | "remove") => "forget",
        ("Knowledge", "find" | "query" | "list") => "search",
        ("Knowledge", "open" | "get" | "fetch") => "read",
        ("Life", "list" | "show") => "overview",
        ("Life", "habit") => "add_habit",
        ("Life", "countdown") => "add_countdown",
        ("Life", "toggle_habit" | "check_in" | "done") => "checkin",
        _ => return a,
    };
    mapped.to_string()
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

/// `Some` when `obj` names one of these tools: the validated call, or what is wrong with it.
pub fn parse(obj: &Value) -> Option<Result<Call, String>> {
    let name = obj.get("tool").and_then(Value::as_str)?.trim();
    let tool = TOOL_NAMES.iter().find(|t| t.eq_ignore_ascii_case(name)).copied()?;
    Some(validate(tool, obj))
}

fn validate(tool: &'static str, obj: &Value) -> Result<Call, String> {
    let mut args = obj.as_object().cloned().unwrap_or_default();
    args.remove("tool");
    // Each tool has one text field; models use the names interchangeably.
    let text_key = match tool {
        "Todo" | "Memory" => Some("content"),
        "Remind" => Some("text"),
        "Life" => Some("title"),
        _ => None,
    };
    if let Some(key) = text_key {
        if str_arg(&Value::Object(args.clone()), key).is_none() {
            if let Some(v) = ["content", "text", "title"].iter().find_map(|k| args.get(*k).filter(|v| v.is_string()).cloned()) {
                args.insert(key.to_string(), v);
            }
        }
    }
    let mut args = Value::Object(args);
    let table = actions(tool);
    if !table.is_empty() {
        let action = match str_arg(&args, "action") {
            Some(a) => action_alias(tool, a),
            // Leaving the action out means adding when there is something to add.
            None if text_key.is_some_and(|k| str_arg(&args, k).is_some()) => {
                table.iter().find(|(_, e)| *e == Effect::Create).map(|(a, _)| a.to_string()).unwrap_or_default()
            }
            None if tool == "Knowledge" && str_arg(&args, "path").is_some() => "read".into(),
            None => table[0].0.to_string(),
        };
        if !table.iter().any(|(a, _)| *a == action) {
            let names: Vec<&str> = table.iter().map(|(a, _)| *a).collect();
            return Err(format!("{tool} 没有 {action} 这个操作，可用：{}", names.join(" / ")));
        }
        args["action"] = Value::String(action);
    }
    if tool == "Info" {
        let raw = str_arg(&args, "kind").ok_or("Info 缺少参数 kind")?;
        let kind = crate::engine::today::normalize_kind(raw)
            .ok_or_else(|| format!("Info 没有 {raw} 这种资料，可用：{}", crate::engine::today::LOOKUP_KINDS))?;
        args["kind"] = Value::String(kind.into());
    }
    let args = args;
    let has = |k: &str| str_arg(&args, k).is_some();
    let need = |k: &str, what: &str| -> Result<(), String> {
        if str_arg(&args, k).is_some() {
            Ok(())
        } else {
            Err(format!("{tool} 缺少参数 {k}（{what}）"))
        }
    };
    match tool {
        "Agenda" => {}
        "Info" => {}
        "WebSearch" => need("query", "搜索关键词")?,
        "WebFetch" => {
            need("url", "http(s) 地址")?;
            let url = str_arg(&args, "url").unwrap_or_default();
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err("WebFetch 只支持 http:// 或 https:// 地址".into());
            }
        }
        "Agent" => need("task", "交给 Agent 的完整任务")?,
        _ => {
            let action = args["action"].as_str().unwrap_or("").to_string();
            let target = || {
                if has("id") || has("match") {
                    Ok(())
                } else {
                    Err(format!("{tool} {action} 要指明是哪一条：传 id，或用 match 写内容里的关键词"))
                }
            };
            match (tool, action.as_str()) {
                ("Todo", "add") => need("content", "待办内容")?,
                ("Todo", "update") => {
                    target()?;
                    if !["content", "due", "list"].iter().any(|k| args.get(*k).is_some_and(Value::is_string))
                        && args.get("priority").is_none()
                    {
                        return Err("Todo update 至少要改一项：content / due / priority / list".into());
                    }
                }
                ("Todo", "done" | "reopen" | "delete") | ("Remind", "cancel") | ("Memory", "forget") => target()?,
                ("Remind", "add") => {
                    need("at", "提醒时间")?;
                    need("text", "提醒内容")?;
                }
                ("Memory", "save") => need("content", "要记住的事实")?,
                ("Knowledge", "search") => need("query", "空格分开的关键词")?,
                ("Knowledge", "read") => need("path", "search 结果里的文件路径")?,
                ("Life", "add_habit") => need("title", "习惯名称")?,
                ("Life", "add_countdown") => {
                    need("title", "日子名称")?;
                    need("date", "日期 YYYY-MM-DD")?;
                }
                ("Life", "checkin") => {
                    if !has("id") && !has("match") && !has("title") {
                        return Err("Life checkin 要指明是哪个习惯：传 id、match 或 title".into());
                    }
                }
                ("Life", "delete_habit" | "delete_countdown") => target()?,
                _ => {}
            }
        }
    }
    Ok(Call { tool, args })
}

pub fn effect(call: &Call) -> Effect {
    actions(call.tool).iter().find(|(a, _)| *a == call.action()).map_or(Effect::Read, |(_, e)| *e)
}

/// One line for the call's card.
pub fn summary(call: &Call) -> String {
    let target = || call.str("match").or_else(|| call.str("id")).unwrap_or("").to_string();
    let text = |k: &str| call.str(k).unwrap_or("").to_string();
    match (call.tool, call.action()) {
        ("Agenda", _) => {
            let days = call.args["days"].as_u64().unwrap_or(1);
            match (call.str("from"), days) {
                (None, 1) => "今天".into(),
                (None, d) => format!("今天起 {d} 天"),
                (Some(f), 1) => f.to_string(),
                (Some(f), d) => format!("{f} 起 {d} 天"),
            }
        }
        ("Todo", "list") => "查看待办".into(),
        ("Todo", "add") => match call.str("due") {
            Some(due) => format!("{} · {due}", text("content")),
            None => text("content"),
        },
        ("Todo", "update") => format!("修改 · {}", target()),
        ("Todo", "done") => format!("完成 · {}", target()),
        ("Todo", "reopen") => format!("改回未完成 · {}", target()),
        ("Todo", "delete") => format!("删除 · {}", target()),
        ("Remind", "list") => "查看提醒".into(),
        ("Remind", "add") => format!("{} · {}", text("at"), text("text")),
        ("Remind", "cancel") => format!("取消 · {}", target()),
        ("Memory", "search") => call.str("query").map_or("最近的记忆".into(), |q| format!("查找 · {q}")),
        ("Memory", "save") => text("content"),
        ("Memory", "forget") => format!("忘掉 · {}", target()),
        ("Knowledge", "search") => text("query"),
        ("Knowledge", "read") => {
            let path = text("path");
            let name = path.rsplit(['\\', '/']).next().unwrap_or(&path).to_string();
            match call.args["part"].as_u64() {
                Some(part @ 2..) => format!("{name} · 第 {part} 部分"),
                _ => name,
            }
        }
        ("Life", "overview") => "习惯和重要日子".into(),
        ("Life", "add_habit") => format!("新习惯 · {}", text("title")),
        ("Life", "checkin") => format!("打卡 · {}", call.str("title").map(str::to_string).unwrap_or_else(target)),
        ("Life", "add_countdown") => format!("{} · {}", text("date"), text("title")),
        ("Life", "delete_habit") => format!("删除习惯 · {}", target()),
        ("Life", "delete_countdown") => format!("删除日子 · {}", target()),
        ("Info", _) => match call.str("query") {
            Some(q) => format!("{} · {q}", text("kind")),
            None => text("kind"),
        },
        ("WebSearch", _) => text("query"),
        ("WebFetch", _) => text("url"),
        ("Agent", _) => text("task"),
        _ => String::new(),
    }
}

/// Runs `call`. Database work happens under the lock and never across an await.
pub async fn run(app: &AppHandle, session_id: Option<&str>, call: &Call) -> Result<Outcome, String> {
    match call.tool {
        "Info" => {
            let manual = app.state::<AppState>().runtime.lock().unwrap().config.location.clone();
            let out = crate::engine::today::lookup(call.str("kind").unwrap_or(""), call.str("query").unwrap_or(""), manual).await?;
            Ok(Outcome::text(out))
        }
        "WebSearch" => {
            let query = call.str("query").unwrap_or("");
            let hits = crate::engine::agent_tools::web_search(&crate::engine::agent_tools::fetch_client(), query).await?;
            Ok(Outcome::text(crate::engine::agent_tools::format_search_hits(query, &hits)))
        }
        "WebFetch" => {
            let page = crate::engine::agent_tools::web_fetch(&crate::engine::agent_tools::fetch_client(), call.str("url").unwrap_or("")).await?;
            Ok(Outcome::text(page))
        }
        "Agent" => Err("Agent 只能在对话里申请".into()),
        "Knowledge" => {
            let call = call.clone();
            tokio::task::spawn_blocking(move || read_knowledge(&knowledge::open()?, &call))
                .await
                .map_err(|e| format!("查知识库时出错：{e}"))?
        }
        _ => {
            let st = app.state::<AppState>();
            let out = {
                let conn = st.db.lock().unwrap();
                run_data(&conn, session_id, call)
            };
            if out.is_ok() && effect(call) != Effect::Read {
                let _ = app.emit("glimpse://life-updated", ());
            }
            out
        }
    }
}

fn run_data(conn: &Connection, session_id: Option<&str>, call: &Call) -> Result<Outcome, String> {
    let now = Local::now();
    let today = now.date_naive();
    match (call.tool, call.action()) {
        ("Agenda", _) => agenda(conn, call, today),
        ("Todo", "list") => {
            let status = call.str("status").unwrap_or("open");
            let list = call.str("list");
            let items: Vec<LifeNote> = life::list_notes(conn)?
                .into_iter()
                .filter(|n| match status {
                    "done" => n.done,
                    "all" => true,
                    _ => !n.done,
                })
                .filter(|n| list.is_none_or(|l| n.list_name.as_deref() == Some(l)))
                .collect();
            if items.is_empty() {
                return Ok(Outcome::text(if status == "done" { "没有已完成的待办。" } else { "没有待办。" }));
            }
            let shown: Vec<String> = items.iter().take(40).map(|n| format!("- {}", todo_line(n, today))).collect();
            let more = items.len().saturating_sub(40);
            Ok(Outcome::text(format!(
                "待办（{}）：\n{}{}",
                items.len(),
                shown.join("\n"),
                if more > 0 { format!("\n…另有 {more} 条") } else { String::new() }
            )))
        }
        ("Todo", "add") => {
            let (due_date, due_time) = match call.str("due") {
                Some(raw) => parse_due(raw, today).map(|(d, t)| (Some(d), t))?,
                None => (None, None),
            };
            let item = life::add_todo(
                conn,
                &TodoFields {
                    content: call.str("content").map(str::to_string),
                    due_date,
                    due_time,
                    priority: priority_arg(&call.args)?,
                    list_name: call.str("list").map(str::to_string),
                },
            )?;
            Ok(Outcome::undoable(format!("已加入待办：{}", todo_line(&item, today)), "todo", &item.id))
        }
        ("Todo", "update") => {
            let target = pick_todo(conn, call)?;
            let (due_date, due_time) = match call.args.get("due").and_then(Value::as_str).map(str::trim) {
                Some("") => (Some(String::new()), Some(String::new())),
                Some(raw) => {
                    let (d, t) = parse_due(raw, today)?;
                    (Some(d), Some(t.unwrap_or_default()))
                }
                None => (None, None),
            };
            let item = life::update_todo(
                conn,
                &target.id,
                &TodoFields {
                    content: call.str("content").map(str::to_string),
                    due_date,
                    due_time,
                    priority: priority_arg(&call.args)?,
                    list_name: call.args.get("list").and_then(Value::as_str).map(str::to_string),
                },
            )?;
            Ok(Outcome::text(format!("已更新待办：{}", todo_line(&item, today))))
        }
        ("Todo", "done" | "reopen") => {
            let target = pick_todo(conn, call)?;
            let item = life::set_note_done(conn, &target.id, call.action() == "done")?;
            Ok(Outcome::text(format!(
                "{}：{}",
                if item.done { "已完成待办" } else { "已改回未完成" },
                item.content
            )))
        }
        ("Todo", "delete") => {
            let target = pick_todo(conn, call)?;
            life::delete_note(conn, &target.id)?;
            Ok(Outcome::text(format!("已删除待办：{}", target.content)))
        }
        ("Remind", "list") => {
            let list = reminders::pending(conn)?;
            if list.is_empty() {
                return Ok(Outcome::text("没有待提醒的事项。"));
            }
            let lines: Vec<String> = list.iter().map(|r| format!("- {}", reminder_line(r, now))).collect();
            Ok(Outcome::text(format!("待提醒（{}）：\n{}", lines.len(), lines.join("\n"))))
        }
        ("Remind", "add") => {
            let (id, msg) = reminders::add_with_repeat(
                conn,
                call.str("at").unwrap_or(""),
                call.str("text").unwrap_or(""),
                session_id,
                call.str("repeat"),
            )?;
            Ok(Outcome::undoable(format!("{msg}（id: {id}）"), "reminder", &id))
        }
        ("Remind", "cancel") => {
            let list = reminders::pending(conn)?;
            let target = pick(&list, call, "提醒", |r| &r.id, |r| &r.text)?;
            reminders::cancel(conn, Some(&target.id))?;
            Ok(Outcome::text(format!("已取消提醒：{}", target.text)))
        }
        ("Memory", "search") => {
            let all = memory::list_memories(conn, None)?;
            let query = call.str("query").and_then(Query::parse);
            let (hits, said) = match &query {
                Some(q) => {
                    let mut scored: Vec<(f64, &MemoryItem)> =
                        all.iter().map(|m| (q.score(&m.scene, &m.content), m)).filter(|(s, _)| *s > 0.0).collect();
                    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
                    (scored.into_iter().map(|(_, m)| m).collect::<Vec<_>>(), search_conversations(conn, q, session_id, 6)?)
                }
                None => (all.iter().collect(), Vec::new()),
            };
            let mut out = Vec::new();
            if !hits.is_empty() {
                out.push(format!("记忆本（{}）：", hits.len()));
                out.extend(hits.iter().take(15).map(|m| format!("- [{}] {}（id: {}）", m.category, m.content, m.id)));
            }
            if !said.is_empty() {
                out.push("过去的对话：".into());
                out.extend(said.iter().map(|h| {
                    let day = local_time(h.said_at).map(|t| day_label(t.date_naive(), today)).unwrap_or_default();
                    format!("- {day}「{}」里{}说：{}", h.title, if h.by_user { "用户" } else { "你" }, h.snippet)
                }));
            }
            if out.is_empty() {
                out.push("记忆本和过去的对话里都没有相关内容。".into());
            }
            Ok(Outcome::text(out.join("\n")))
        }
        ("Memory", "save") => {
            let category = match call.str("category") {
                Some(c @ ("偏好" | "习惯" | "进行中项目")) => c,
                _ => "偏好",
            };
            let item = memory::upsert_memory(
                conn,
                UpsertMemoryInput {
                    id: None,
                    category: category.into(),
                    scene: "通用".into(),
                    content: call.str("content").unwrap_or("").to_string(),
                },
            )?;
            Ok(Outcome::undoable(format!("已记住：[{}] {}", item.category, item.content), "memory", &item.id))
        }
        ("Memory", "forget") => {
            let all = memory::list_memories(conn, None)?;
            let target = pick(&all, call, "记忆", |m| &m.id, |m| &m.content)?;
            memory::delete_memory(conn, &target.id)?;
            Ok(Outcome::text(format!("已从记忆本删掉：{}", target.content)))
        }
        ("Life", "overview") => {
            let habits = life::list_habits(conn)?;
            let days = life::list_countdowns(conn)?;
            let habit_lines: Vec<String> = habits
                .iter()
                .map(|h| {
                    format!(
                        "- {}（{}，连续 {} 天，id: {}）",
                        h.title,
                        if h.done_today { "今天已打卡" } else { "今天未打卡" },
                        h.streak,
                        h.id
                    )
                })
                .collect();
            let day_lines: Vec<String> = days.iter().map(|c| format!("- {}（{}，id: {}）", c.title, countdown_when(&c.target_date, today), c.id)).collect();
            Ok(Outcome::text(format!(
                "习惯（{}）：\n{}\n\n重要日子（{}）：\n{}",
                habits.len(),
                if habit_lines.is_empty() { "无".into() } else { habit_lines.join("\n") },
                days.len(),
                if day_lines.is_empty() { "无".into() } else { day_lines.join("\n") }
            )))
        }
        ("Life", "add_habit") => {
            let item = life::add_habit(conn, call.str("title").unwrap_or(""))?;
            Ok(Outcome::undoable(format!("已加入习惯：{}", item.title), "habit", &item.id))
        }
        ("Life", "checkin") => {
            let habits = life::list_habits(conn)?;
            let mut by = call.clone();
            if !by.args.get("match").is_some_and(Value::is_string) && by.str("id").is_none() {
                by.args["match"] = by.args["title"].clone();
            }
            let target = pick(&habits, &by, "习惯", |h| &h.id, |h| &h.title)?;
            if target.done_today {
                return Ok(Outcome::text(format!("「{}」今天已经打过卡了（连续 {} 天）。", target.title, target.streak)));
            }
            let updated = life::toggle_habit(conn, &target.id)?;
            let streak = updated.iter().find(|h| h.id == target.id).map_or(0, |h| h.streak);
            Ok(Outcome::undoable(format!("「{}」今天已打卡，连续 {streak} 天。", target.title), "checkin", &target.id))
        }
        ("Life", "add_countdown") => {
            let date = parse_day(call.str("date").unwrap_or(""), today)?;
            let item = life::add_countdown(conn, call.str("title").unwrap_or(""), &date.format("%Y-%m-%d").to_string())?;
            Ok(Outcome::undoable(
                format!("已加入重要日子：{}（{}）", item.title, countdown_when(&item.target_date, today)),
                "countdown",
                &item.id,
            ))
        }
        ("Life", "delete_habit") => {
            let habits = life::list_habits(conn)?;
            let target = pick(&habits, call, "习惯", |h| &h.id, |h| &h.title)?;
            life::delete_habit(conn, &target.id)?;
            Ok(Outcome::text(format!("已删除习惯：{}", target.title)))
        }
        ("Life", "delete_countdown") => {
            let days = life::list_countdowns(conn)?;
            let target = pick(&days, call, "重要日子", |c| &c.id, |c| &c.title)?;
            life::delete_countdown(conn, &target.id)?;
            Ok(Outcome::text(format!("已删除重要日子：{}", target.title)))
        }
        (tool, action) => Err(format!("{tool} {action} 不在这里执行")),
    }
}

/// Looks into the documents the user put in the knowledge base. Reading is limited to those: chat
/// has no other way to the user's files.
fn read_knowledge(conn: &Connection, call: &Call) -> Result<Outcome, String> {
    if call.action() == "search" {
        let hits = knowledge::search(conn, call.str("query").unwrap_or(""), 8)?;
        if hits.is_empty() {
            return Ok(Outcome::text(if knowledge::list_sources(conn)?.is_empty() {
                "知识库还是空的。用户可以在 设置 → 连接 里添加文件夹，之后就能搜到里面的文档。"
            } else {
                "知识库里没有找到。换成文档里可能出现的词再试一次；还是没有，就告诉用户没有找到。"
            }));
        }
        let lines: Vec<String> = hits
            .iter()
            .enumerate()
            .map(|(i, h)| {
                let passage = if h.snippet.is_empty() { "（文件名匹配，读不出文字，可能是扫描件）" } else { &h.snippet };
                format!("{}. {}\n   {}（第 {} 部分）\n   {passage}", i + 1, h.title, h.path, h.part)
            })
            .collect();
        return Ok(Outcome::text(format!("{}\n\n要看上下文，用 read 加 path 和 part。", lines.join("\n"))));
    }
    let asked = call.str("path").unwrap_or("");
    let path = knowledge::indexed_path(conn, asked)?
        .ok_or_else(|| format!("知识库里没有 {asked}。path 要照抄 search 结果里的完整路径。"))?;
    let text = knowledge::extract_text(std::path::Path::new(&path))?.unwrap_or_default();
    if text.is_empty() {
        return Err(format!("{path} 里读不出文字，可能是扫描件或加密文件。"));
    }
    let chars: Vec<char> = text.chars().collect();
    let parts = chars.len().div_ceil(knowledge::PART_CHARS);
    let part = call.args["part"].as_u64().unwrap_or(1).clamp(1, parts as u64) as usize;
    let body: String = chars.iter().skip((part - 1) * knowledge::PART_CHARS).take(knowledge::PART_CHARS).collect();
    Ok(Outcome::text(format!("{path}（第 {part} 部分，共 {parts} 部分）\n{body}")))
}

/// A change resolved against the current data, before the user is asked: what it will do, and
/// the call with its target pinned by id so the confirmed call hits the same item.
pub fn prepare(app: &AppHandle, call: &Call) -> Result<(String, Call), String> {
    let st = app.state::<AppState>();
    let conn = st.db.lock().unwrap();
    let today = Local::now().date_naive();
    let (what, id) = match (call.tool, call.action()) {
        ("Todo", action) => {
            let t = pick_todo(&conn, call)?;
            let what = match action {
                "update" => {
                    let mut changes = Vec::new();
                    if let Some(c) = call.str("content") {
                        changes.push(format!("内容改为「{c}」"));
                    }
                    match call.args.get("due").and_then(Value::as_str).map(str::trim) {
                        Some("") => changes.push("去掉截止时间".into()),
                        Some(raw) => {
                            let (d, tm) = parse_due(raw, today)?;
                            changes.push(format!("截止改为 {d}{}", tm.map(|t| format!(" {t}")).unwrap_or_default()));
                        }
                        None => {}
                    }
                    if let Some(p) = priority_arg(&call.args)? {
                        changes.push(format!("优先级改为{}", priority_label(p).unwrap_or("普通")));
                    }
                    match call.args.get("list").and_then(Value::as_str).map(str::trim) {
                        Some("") => changes.push("移出清单".into()),
                        Some(l) => changes.push(format!("放进清单「{l}」")),
                        None => {}
                    }
                    format!("修改待办「{}」：{}", t.content, changes.join("，"))
                }
                "done" => format!("把待办「{}」标记为完成", t.content),
                "reopen" => format!("把待办「{}」改回未完成", t.content),
                _ => format!("删除待办「{}」", t.content),
            };
            (what, t.id)
        }
        ("Remind", _) => {
            let list = reminders::pending(&conn)?;
            let r = pick(&list, call, "提醒", |r| &r.id, |r| &r.text)?;
            (format!("取消提醒「{}」（{}）", r.text, reminder_when(r, Local::now())), r.id.clone())
        }
        ("Memory", _) => {
            let all = memory::list_memories(&conn, None)?;
            let m = pick(&all, call, "记忆", |m| &m.id, |m| &m.content)?;
            (format!("从记忆本删掉「{}」", m.content), m.id.clone())
        }
        ("Life", "delete_habit") => {
            let habits = life::list_habits(&conn)?;
            let h = pick(&habits, call, "习惯", |h| &h.id, |h| &h.title)?;
            (format!("删除习惯「{}」（连续 {} 天的记录一起删除）", h.title, h.streak), h.id.clone())
        }
        ("Life", "delete_countdown") => {
            let days = life::list_countdowns(&conn)?;
            let c = pick(&days, call, "重要日子", |c| &c.id, |c| &c.title)?;
            (format!("删除重要日子「{}」（{}）", c.title, c.target_date), c.id.clone())
        }
        (tool, action) => return Err(format!("{tool} {action} 不需要确认")),
    };
    let mut pinned = call.clone();
    if let Some(o) = pinned.args.as_object_mut() {
        o.remove("match");
        o.insert("id".into(), Value::String(id));
    }
    Ok((what, pinned))
}

/// Takes back an addition, from the `undo` its card carries.
pub fn undo(app: &AppHandle, undo: &Value) -> Result<String, String> {
    let id = undo["id"].as_str().ok_or("这张卡片没有可撤销的内容")?;
    let st = app.state::<AppState>();
    let msg = {
        let conn = st.db.lock().unwrap();
        match undo["kind"].as_str() {
            Some("todo") => life::delete_note(&conn, id).map(|_| "已撤销，这条待办删掉了")?,
            Some("reminder") => reminders::cancel(&conn, Some(id)).map(|_| "已撤销，这个提醒取消了")?,
            Some("memory") => memory::delete_memory(&conn, id).map(|_| "已撤销，记忆本里删掉了")?,
            Some("habit") => life::delete_habit(&conn, id).map(|_| "已撤销，这个习惯删掉了")?,
            Some("countdown") => life::delete_countdown(&conn, id).map(|_| "已撤销，这个日子删掉了")?,
            Some("checkin") => {
                if life::list_habits(&conn)?.iter().any(|h| h.id == id && h.done_today) {
                    life::toggle_habit(&conn, id)?;
                }
                "已撤销今天的打卡"
            }
            other => return Err(format!("不认识的撤销类型：{}", other.unwrap_or("?"))),
        }
    };
    let _ = app.emit("glimpse://life-updated", ());
    Ok(msg.to_string())
}

fn pick_todo(conn: &Connection, call: &Call) -> Result<LifeNote, String> {
    let all = life::list_notes(conn)?;
    // Completing looks among open todos, reopening among finished ones.
    let pool: Vec<LifeNote> = match call.action() {
        "done" => all.into_iter().filter(|n| !n.done).collect(),
        "reopen" => all.into_iter().filter(|n| n.done).collect(),
        _ => all,
    };
    pick(&pool, call, "待办", |n| &n.id, |n| &n.content).cloned()
}

/// The item `call` points at by `id`, or by a `match` keyword that hits exactly one (or one
/// exactly); several hits come back as a list to choose from by id.
fn pick<'a, T>(
    items: &'a [T],
    call: &Call,
    what: &str,
    id_of: impl Fn(&T) -> &String,
    text_of: impl Fn(&T) -> &String,
) -> Result<&'a T, String> {
    if let Some(id) = call.str("id") {
        return items.iter().find(|t| id_of(t) == id).ok_or_else(|| format!("找不到 id 为 {id} 的{what}"));
    }
    let key = call.str("match").ok_or_else(|| format!("要指明是哪一条{what}：传 id，或用 match 写内容里的关键词"))?;
    let lower = key.to_lowercase();
    let hits: Vec<&T> = items.iter().filter(|t| text_of(t).to_lowercase().contains(&lower)).collect();
    if let Some(exact) = hits.iter().find(|t| text_of(t).trim().eq_ignore_ascii_case(key)) {
        return Ok(exact);
    }
    match hits.as_slice() {
        [] => Err(format!("没有找到包含「{key}」的{what}")),
        [one] => Ok(one),
        many => Err(format!(
            "有 {} 条{what}都包含「{key}」，用 id 指定是哪一条：\n{}",
            many.len(),
            many.iter().take(6).map(|t| format!("- {}（id: {}）", text_of(t), id_of(t))).collect::<Vec<_>>().join("\n")
        )),
    }
}

fn priority_arg(args: &Value) -> Result<Option<i64>, String> {
    match args.get("priority") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())) {
            Some(p @ 0..=2) => Ok(Some(p)),
            _ => Err("priority 写 0（普通）、1（重要）或 2（紧急）".into()),
        },
    }
}

fn priority_label(p: i64) -> Option<&'static str> {
    match p {
        1 => Some("重要"),
        2 => Some("紧急"),
        _ => None,
    }
}

const WEEKDAYS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

fn weekday(day: NaiveDate) -> &'static str {
    WEEKDAYS[day.weekday().num_days_from_monday() as usize]
}

/// `12-08 周二（明天）`.
fn day_label(day: NaiveDate, today: NaiveDate) -> String {
    let rel = match (day - today).num_days() {
        0 => "（今天）",
        1 => "（明天）",
        2 => "（后天）",
        -1 => "（昨天）",
        _ => "",
    };
    format!("{} 周{}{rel}", day.format("%m-%d"), weekday(day))
}

/// A day as people and models write it: `2026-12-08`, `12-08`, 今天 / 明天 / 后天, 周五, 下周一.
pub fn parse_day(raw: &str, today: NaiveDate) -> Result<NaiveDate, String> {
    let s = raw.trim();
    let offset = match s {
        "今天" | "今日" | "today" => Some(0),
        "明天" | "明日" | "tomorrow" => Some(1),
        "后天" => Some(2),
        "大后天" => Some(3),
        "昨天" => Some(-1),
        _ => None,
    };
    if let Some(d) = offset {
        return Ok(today + Duration::days(d));
    }
    for fmt in ["%Y-%m-%d", "%Y/%m/%d", "%Y.%m.%d"] {
        if let Ok(d) = NaiveDate::parse_from_str(s, fmt) {
            return Ok(d);
        }
    }
    for fmt in ["%Y-%m-%d", "%Y/%m/%d"] {
        if let Ok(d) = NaiveDate::parse_from_str(&format!("{}-{s}", today.year()).replace('/', "-"), fmt) {
            return Ok(d);
        }
    }
    let (next_week, rest) = match s.strip_prefix('下') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix("这").or_else(|| s.strip_prefix("本")).unwrap_or(s)),
    };
    let name = ["星期", "礼拜", "周"].iter().find_map(|p| rest.strip_prefix(p));
    if let Some(idx) = name.and_then(|n| match n {
        "天" | "日" => Some(6),
        n => WEEKDAYS.iter().position(|w| *w == n),
    }) {
        let monday = today - Duration::days(today.weekday().num_days_from_monday() as i64);
        let this_week = monday + Duration::days(idx as i64);
        return Ok(if next_week {
            this_week + Duration::days(7)
        } else if this_week < today {
            this_week + Duration::days(7)
        } else {
            this_week
        });
    }
    Err(format!("看不懂日期「{s}」：写成 YYYY-MM-DD，或 今天 / 明天 / 后天 / 周五 / 下周一"))
}

/// A due date with an optional time: `2026-12-08 18:00`, `明天 18:00`, `周五`.
pub fn parse_due(raw: &str, today: NaiveDate) -> Result<(String, Option<String>), String> {
    let s = raw.trim().replace('：', ":");
    // Where a trailing `HH:MM` starts: just past the last character that is not part of it.
    let split = s.char_indices().rev().find(|(_, c)| !(c.is_ascii_digit() || *c == ':')).map(|(i, c)| i + c.len_utf8());
    let (day_part, time) = match split {
        Some(end) if s[end..].contains(':') => {
            let head = s[..end].trim_end().trim_end_matches('T');
            (head.to_string(), Some(s[end..].to_string()))
        }
        None if s.contains(':') => ("今天".to_string(), Some(s.clone())),
        _ => (s.clone(), None),
    };
    let time = match time {
        Some(t) => Some(
            chrono::NaiveTime::parse_from_str(&t, "%H:%M")
                .map_err(|_| format!("看不懂时间「{t}」：写成 HH:MM，如 18:30"))?
                .format("%H:%M")
                .to_string(),
        ),
        None => None,
    };
    let day = parse_day(if day_part.trim().is_empty() { "今天" } else { &day_part }, today)?;
    Ok((day.format("%Y-%m-%d").to_string(), time))
}

fn todo_line(n: &LifeNote, today: NaiveDate) -> String {
    let mut parts = vec![n.content.clone()];
    if let Some(d) = n.due_date.as_deref() {
        let label = NaiveDate::parse_from_str(d, "%Y-%m-%d").map_or_else(|_| d.to_string(), |day| day_label(day, today));
        let overdue = !n.done && d < today.format("%Y-%m-%d").to_string().as_str();
        parts.push(format!(
            "{}截止 {label}{}",
            if overdue { "已过期 · " } else { "" },
            n.due_time.as_deref().map(|t| format!(" {t}")).unwrap_or_default()
        ));
    }
    if let Some(p) = priority_label(n.priority) {
        parts.push(p.into());
    }
    if let Some(l) = n.list_name.as_deref() {
        parts.push(format!("清单 {l}"));
    }
    if n.done {
        parts.push("已完成".into());
    }
    format!("{}（id: {}）", parts.join(" · "), n.id)
}

fn local_time(ts: i64) -> Option<chrono::DateTime<Local>> {
    Local.timestamp_opt(ts, 0).single()
}

fn reminder_when(r: &reminders::Reminder, now: chrono::DateTime<Local>) -> String {
    let when = local_time(r.due_at).map(|due| reminders::describe(due, now)).unwrap_or_default();
    match r.repeat.as_deref() {
        Some("daily") => format!("每天 · {when}"),
        Some("workdays") => format!("工作日 · {when}"),
        Some("weekly") => format!("每周 · {when}"),
        Some("monthly") => format!("每月 · {when}"),
        _ => when,
    }
}

fn reminder_line(r: &reminders::Reminder, now: chrono::DateTime<Local>) -> String {
    format!("{} · {}（id: {}）", reminder_when(r, now), r.text, r.id)
}

fn countdown_when(date: &str, today: NaiveDate) -> String {
    match NaiveDate::parse_from_str(date, "%Y-%m-%d") {
        Ok(d) => match (d - today).num_days() {
            0 => format!("{date}，就是今天"),
            n if n > 0 => format!("{date}，还有 {n} 天"),
            n => format!("{date}，已过去 {} 天", -n),
        },
        Err(_) => date.to_string(),
    }
}

/// The schedule for `days` days from `from`: reminders, todos due and important days per day,
/// then overdue todos, today's open habits and how many todos have no date.
fn agenda(conn: &Connection, call: &Call, today: NaiveDate) -> Result<Outcome, String> {
    let from = match call.str("from") {
        Some(raw) => parse_day(raw, today)?,
        None => today,
    };
    let days = call.args["days"].as_u64().unwrap_or(1).clamp(1, 31) as i64;
    let to = from + Duration::days(days - 1);
    let key = |d: NaiveDate| d.format("%Y-%m-%d").to_string();
    let todos = life::todos_due_between(conn, &key(from), &key(to))?;
    let pending = reminders::pending(conn)?;
    let countdowns = life::list_countdowns(conn)?;
    let now = Local::now();

    let mut out = Vec::new();
    for offset in 0..days {
        let day = from + Duration::days(offset);
        let day_key = key(day);
        // (sort key, line): timed entries by time, untimed ones after them.
        let mut lines: Vec<(String, String)> = Vec::new();
        for r in &pending {
            if let Some(due) = local_time(r.due_at).filter(|d| d.date_naive() == day) {
                let rep = if r.repeat.is_some() { "（重复）" } else { "" };
                lines.push((due.format("%H:%M").to_string(), format!("- {} 提醒：{}{rep}（id: {}）", due.format("%H:%M"), r.text, r.id)));
            }
        }
        for t in todos.iter().filter(|t| t.due_date.as_deref() == Some(day_key.as_str())) {
            let time = t.due_time.clone().unwrap_or_else(|| "~".into());
            let at = t.due_time.as_deref().map(|tm| format!("{tm} ")).unwrap_or_default();
            let pri = priority_label(t.priority).map(|p| format!(" · {p}")).unwrap_or_default();
            lines.push((time, format!("- {at}待办：{}{pri}（id: {}）", t.content, t.id)));
        }
        for c in countdowns.iter().filter(|c| c.target_date == day_key) {
            lines.push(("~".into(), format!("- 重要日子：{}（id: {}）", c.title, c.id)));
        }
        lines.sort_by(|a, b| a.0.cmp(&b.0));
        out.push(day_label(day, today));
        if lines.is_empty() {
            out.push("- 没有安排".into());
        }
        out.extend(lines.into_iter().map(|(_, l)| l));
    }
    if from <= today {
        let overdue = life::overdue_todos(conn, &key(today))?;
        if !overdue.is_empty() {
            out.push(format!("已过期的待办（{}）：", overdue.len()));
            out.extend(overdue.iter().take(10).map(|t| format!("- {}", todo_line(t, today))));
        }
    }
    if from <= today && today <= to {
        let open: Vec<String> = life::list_habits(conn)?.into_iter().filter(|h| !h.done_today).map(|h| h.title).collect();
        if !open.is_empty() {
            out.push(format!("今天还没打卡的习惯：{}", open.join("、")));
        }
    }
    let undated = life::list_notes(conn)?.iter().filter(|n| !n.done && n.due_date.is_none()).count();
    if undated > 0 {
        out.push(format!("另有 {undated} 条没定日期的待办（Todo list 查看）。"));
    }
    let _ = now;
    Ok(Outcome::text(out.join("\n")))
}

/// The tools as OpenAI function definitions for `surface`. Fixed text: it sits in the cached
/// prefix of every request.
pub fn schema(surface: Surface) -> Vec<Value> {
    fn f(name: &str, desc: &str, props: Value, required: &[&str]) -> Value {
        json!({
            "type": "function",
            "function": {
                "name": name,
                "description": desc,
                "parameters": { "type": "object", "properties": props, "required": required }
            }
        })
    }
    let s = |d: &str| json!({ "type": "string", "description": d });
    let e = |d: &str, values: &[&str]| json!({ "type": "string", "description": d, "enum": values });
    let id = s("目标的 id（来自 list / Agenda 的结果）");
    let matcher = s("没有 id 时，用内容里的关键词指定目标");
    let mut out = vec![
        f(
            "Agenda",
            "查看日程：从某天起若干天的提醒、待办和重要日子（带 id），以及过期待办和今天没打卡的习惯",
            json!({
                "from": s("开始日期：YYYY-MM-DD，或 今天 / 明天 / 周五；默认今天"),
                "days": { "type": "integer", "description": "天数，默认 1，最多 31" }
            }),
            &[],
        ),
        f(
            "Todo",
            "用户的待办：list 查看 · add 新建 · update 修改 · done 完成 · reopen 改回未完成 · delete 删除",
            json!({
                "action": e("操作", &["list", "add", "update", "done", "reopen", "delete"]),
                "content": s("待办内容（add 必填；update 时是新内容）"),
                "due": s("截止：YYYY-MM-DD 或 YYYY-MM-DD HH:MM（也认 明天 / 周五 18:00）；update 时传空字符串表示去掉截止"),
                "priority": { "type": "integer", "description": "0 普通 · 1 重要 · 2 紧急" },
                "list": s("所属清单，如 工作 / 生活"),
                "status": e("list 时的筛选，默认 open", &["open", "done", "all"]),
                "id": id,
                "match": matcher
            }),
            &["action"],
        ),
        f(
            "Remind",
            "到点在屏幕角落提醒用户：list 查看 · add 新建 · cancel 取消",
            json!({
                "action": e("操作", &["list", "add", "cancel"]),
                "at": s("提醒时间：30m、2h、18:30、明天 09:00、2026-12-01 09:00"),
                "text": s("到点时对用户说的话，简短具体"),
                "repeat": e("重复", &["daily", "workdays", "weekly", "monthly"]),
                "id": id,
                "match": matcher
            }),
            &["action"],
        ),
        f(
            "Memory",
            "用户的记忆本，存长期有用的偏好、习惯和进行中的项目：search 查找记忆本和过去的对话 · save 记住 · forget 删除",
            json!({
                "action": e("操作", &["search", "save", "forget"]),
                "content": s("要记住的事实，一句话"),
                "category": e("类别", &["偏好", "习惯", "进行中项目"]),
                "query": s("search 的关键词，用空格分开；留空列出记忆本全部条目"),
                "id": id,
                "match": matcher
            }),
            &["action"],
        ),
        f(
            "Knowledge",
            "用户放进知识库的本地文档（笔记、合同、论文、表格等，含 PDF 和 Office 文件）：search 按关键词找段落 · read 读其中一个文档",
            json!({
                "action": e("操作", &["search", "read"]),
                "query": s("search 的关键词，用空格分开，写文档里可能出现的词，2 到 5 个"),
                "path": s("read 的文件路径，照抄 search 结果"),
                "part": { "type": "integer", "description": "read 第几部分，默认 1；search 结果里写了段落在第几部分" }
            }),
            &["action"],
        ),
        f(
            "Life",
            "习惯打卡和重要日子（生日、纪念日、截止日）：overview 查看 · add_habit 新习惯 · checkin 今天打卡 · add_countdown 新的重要日子 · delete_habit · delete_countdown",
            json!({
                "action": e("操作", &["overview", "add_habit", "checkin", "add_countdown", "delete_habit", "delete_countdown"]),
                "title": s("习惯或日子的名称"),
                "date": s("重要日子的日期 YYYY-MM-DD"),
                "id": id,
                "match": matcher
            }),
            &["action"],
        ),
        f(
            "Info",
            "查实时资料：天气、新闻、历史上的今天、名言、汇率、所在地",
            json!({
                "kind": e("种类", &["weather", "news", "history", "quote", "rate", "location", "today"]),
                "query": s("weather 写城市（留空为用户所在地），rate 写 USD/CNY")
            }),
            &["kind"],
        ),
        f("WebSearch", "联网搜索最新资料、文档或新闻，返回标题、链接和摘要", json!({ "query": s("搜索关键词") }), &["query"]),
        f("WebFetch", "读取一个网页的正文", json!({ "url": s("http(s) 地址") }), &["url"]),
    ];
    if surface == Surface::Chat {
        out.push(f(
            "Agent",
            "申请进入 Agents 模式，在用户电脑上动手：读写文件、运行命令、排查本机软件。用户点同意后才开始",
            json!({ "task": s("交给 Agent 的完整任务：动词开头，写清目标、已知线索和完成标准，80 字以内") }),
            &["task"],
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn parses_days_people_write() {
        // 2026-12-07 is a Monday.
        let today = day("2026-12-07");
        assert_eq!(parse_day("明天", today).unwrap(), day("2026-12-08"));
        assert_eq!(parse_day("2026-12-25", today).unwrap(), day("2026-12-25"));
        assert_eq!(parse_day("12-25", today).unwrap(), day("2026-12-25"));
        assert_eq!(parse_day("周五", today).unwrap(), day("2026-12-11"));
        assert_eq!(parse_day("周一", today).unwrap(), day("2026-12-07"));
        assert_eq!(parse_day("下周一", today).unwrap(), day("2026-12-14"));
        assert_eq!(parse_day("星期日", today).unwrap(), day("2026-12-13"));
        assert!(parse_day("改天", today).is_err());
    }

    #[test]
    fn parses_due_with_optional_time() {
        let today = day("2026-12-07");
        assert_eq!(parse_due("2026-12-08 15:00", today).unwrap(), ("2026-12-08".into(), Some("15:00".into())));
        assert_eq!(parse_due("明天 9:30", today).unwrap(), ("2026-12-08".into(), Some("09:30".into())));
        assert_eq!(parse_due("周五", today).unwrap(), ("2026-12-11".into(), None));
        assert_eq!(parse_due("18：00", today).unwrap(), ("2026-12-07".into(), Some("18:00".into())));
        assert!(parse_due("明天 25:00", today).is_err());
    }

    #[test]
    fn validates_and_normalises_calls() {
        let call = parse(&json!({ "tool": "todo", "action": "complete", "match": "牛奶" })).unwrap().unwrap();
        assert_eq!((call.tool, call.action()), ("Todo", "done"));
        assert_eq!(effect(&call), Effect::Change);

        // No action but something to add: an addition.
        let call = parse(&json!({ "tool": "Todo", "title": "买牛奶" })).unwrap().unwrap();
        assert_eq!((call.action(), call.str("content")), ("add", Some("买牛奶")));
        assert_eq!(effect(&call), Effect::Create);

        let call = parse(&json!({ "tool": "Memory", "action": "delete", "id": "m1" })).unwrap().unwrap();
        assert_eq!(call.action(), "forget");
        assert!(parse(&json!({ "tool": "Todo", "action": "delete" })).unwrap().is_err());
        assert!(parse(&json!({ "tool": "Remind", "action": "add", "text": "开会" })).unwrap().is_err());
        assert!(parse(&json!({ "tool": "WebFetch", "url": "file:///c:/x" })).unwrap().is_err());
        assert_eq!(parse(&json!({ "tool": "Info", "kind": "天气" })).unwrap().unwrap().args["kind"], "weather");
        assert!(parse(&json!({ "tool": "Read", "path": "a" })).is_none());

        let read = parse(&json!({ "tool": "Agenda", "days": 3 })).unwrap().unwrap();
        assert_eq!((effect(&read), summary(&read)), (Effect::Read, "今天起 3 天".to_string()));
        let pending = parse(&json!({ "tool": "Remind", "action": "cancel", "match": "开会" })).unwrap().unwrap();
        assert_eq!(parse(&pending.to_json()).unwrap().unwrap(), pending);
    }

    #[test]
    fn knowledge_is_searched_and_read_by_path() {
        let call = |v: Value| parse(&v).unwrap().unwrap();
        let read = call(json!({ "tool": "Knowledge", "path": "D:\\notes\\租房合同.docx", "part": 2 }));
        assert_eq!((read.action(), effect(&read), summary(&read)), ("read", Effect::Read, "租房合同.docx · 第 2 部分".into()));
        assert!(parse(&json!({ "tool": "Knowledge", "action": "search" })).unwrap().is_err());

        let dir = std::env::temp_dir().join(format!("glimpse-assistant-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = knowledge::open_at(&dir.join("knowledge.db")).unwrap();
        let search = call(json!({ "tool": "Knowledge", "action": "search", "query": "押金 退还" }));
        assert!(read_knowledge(&conn, &search).unwrap().output.contains("还是空的"));
        let note = dir.join("租房.md");
        std::fs::write(&note, format!("{}\n退租后七天内退还押金。", "铺垫。".repeat(2500))).unwrap();
        let source = knowledge::add_source(&conn, note.to_str().unwrap()).unwrap();
        let file = knowledge::scan_files(&source.path).unwrap().files.remove(0);
        let text = knowledge::extract_text(std::path::Path::new(&file.path)).unwrap().unwrap();
        knowledge::upsert_doc(&conn, &source.id, &file, "租房", &text).unwrap();

        let found = read_knowledge(&conn, &search).unwrap().output;
        assert!(found.contains(&file.path) && found.contains("第 2 部分") && found.contains("【退还押金】"), "{found}");
        let part = read_knowledge(&conn, &call(json!({ "tool": "Knowledge", "path": file.path, "part": 2 }))).unwrap().output;
        assert!(part.contains("共 2 部分") && part.contains("七天内退还押金"));
        // Only indexed documents can be read.
        let other = dir.join("knowledge.db").to_string_lossy().into_owned();
        assert!(read_knowledge(&conn, &call(json!({ "tool": "Knowledge", "path": other }))).is_err());
        drop(conn);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn todo_storage_round_trip_and_agenda() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::reminders::init_schema(&conn).unwrap();
        crate::storage::life::init_schema(&conn).unwrap();
        let today = Local::now().date_naive();
        let add = parse(&json!({ "tool": "Todo", "action": "add", "content": "交周报", "due": "明天 18:00", "priority": 1 })).unwrap().unwrap();
        let out = run_data(&conn, None, &add).unwrap();
        assert_eq!(out.undo.as_ref().unwrap()["kind"], "todo");
        assert!(out.output.contains("交周报") && out.output.contains("18:00") && out.output.contains("重要"));
        run_data(&conn, None, &parse(&json!({ "tool": "Todo", "content": "买咖啡豆" })).unwrap().unwrap()).unwrap();

        let agenda = run_data(&conn, None, &parse(&json!({ "tool": "Agenda", "days": 2 })).unwrap().unwrap()).unwrap().output;
        assert!(agenda.contains(&day_label(today, today)) && agenda.contains("18:00 待办：交周报 · 重要"));
        assert!(agenda.contains("另有 1 条没定日期的待办"));

        let done = parse(&json!({ "tool": "Todo", "action": "done", "match": "周报" })).unwrap().unwrap();
        assert!(run_data(&conn, None, &done).unwrap().output.contains("已完成待办"));
        // Finished todos no longer match an open-todo completion.
        assert!(run_data(&conn, None, &done).is_err());
        let ambiguous = parse(&json!({ "tool": "Todo", "action": "delete", "match": "a" })).unwrap().unwrap();
        run_data(&conn, None, &parse(&json!({ "tool": "Todo", "content": "a1" })).unwrap().unwrap()).unwrap();
        run_data(&conn, None, &parse(&json!({ "tool": "Todo", "content": "a2" })).unwrap().unwrap()).unwrap();
        assert!(run_data(&conn, None, &ambiguous).unwrap_err().contains("用 id 指定"));
    }
}
