//! The personal-assistant tools: the schedule (calendar, todos, reminders, important days), the
//! memory book, the user's own documents, habits, live info and the web. Chat, voice, the agent
//! and routines call this one set, so a capability added here reaches every surface.
//!
//! Every call has an [`Effect`]. Lookups run at once; additions run at once and leave an undo on
//! their card; changes and deletions wait for the user: a confirmation card in chat, which is
//! also where an unattended routine leaves its changes, and the approval flow in the agent.

use crate::engine::calendar::{self, EventFields, EventItem, Moment, OwnEvent};
use crate::engine::reminders;
use crate::engine::routines::{self, Routine, RoutineFields};
use crate::state::AppState;
use crate::storage::history::search_conversations;
use crate::storage::knowledge;
use crate::storage::life::{self, LifeNote, TodoFields};
use crate::storage::memory::{self, MemoryItem, UpsertMemoryInput};
use crate::storage::search::Query;
use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
use rusqlite::Connection;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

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
    /// A routine running on its own.
    Routine,
}

/// One validated call: the tool and its JSON arguments, `action` normalised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub tool: &'static str,
    pub args: Value,
}

impl Call {
    pub(crate) fn action(&self) -> &str {
        self.args["action"].as_str().unwrap_or("")
    }

    pub(crate) fn str(&self, key: &str) -> Option<&str> {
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

pub const TOOL_NAMES: [&str; 18] = [
    "Agenda", "Calendar", "Todo", "Remind", "Routine", "Memory", "Knowledge", "Life", "ScreenScans", "Info", "WebSearch", "WebFetch", "Browser", "Project", "Team",
    "Ask", "Agent", "ComputerUse",
];

/// Whether `surface` offers `tool`: Agents mode is asked for from a chat, and a routine does not
/// set up routines of its own.
pub fn offers(surface: Surface, tool: &str) -> bool {
    match tool {
        "Agent" => surface == Surface::Chat,
        "Browser" => surface == Surface::Agent,
        // A bot can talk to the others wherever it works.
        "Team" => surface != Surface::Chat,
        // An agent has its own `ToolCall::ComputerUse`, gated like a command.
        "ComputerUse" => surface != Surface::Agent,
        // A routine runs with nobody there to answer.
        "Routine" | "Ask" => surface != Surface::Routine,
        _ => true,
    }
}

/// The actions of the tools that have them, with their effect; the first read and first create
/// action are the defaults when a call leaves `action` out.
fn actions(tool: &str) -> &'static [(&'static str, Effect)] {
    use Effect::*;
    match tool {
        "Calendar" => &[("list", Read), ("add", Create), ("update", Change), ("delete", Change)],
        "Todo" => &[("list", Read), ("add", Create), ("update", Change), ("done", Change), ("reopen", Change), ("delete", Change)],
        "Remind" => &[("list", Read), ("add", Create), ("cancel", Change)],
        "Routine" => &[("list", Read), ("add", Create), ("update", Change), ("pause", Change), ("resume", Change), ("delete", Change)],
        "Memory" => &[("search", Read), ("save", Create), ("forget", Change)],
        "Project" => &[("list", Read), ("add", Create)],
        "Team" => &[("board", Read), ("message", Read), ("chat", Read)],
        "Browser" => &[
            ("open", Read),
            ("read", Read),
            ("scroll", Read),
            ("back", Read),
            ("find", Read),
            ("wait", Read),
            ("screenshot", Read),
            ("tabs", Read),
            ("click", Change),
            ("type", Change),
        ],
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
        ("Calendar", "search" | "find" | "query" | "show" | "get") => "list",
        ("Calendar", "edit" | "change" | "modify" | "move" | "reschedule") => "update",
        ("Calendar", "remove" | "cancel") => "delete",
        ("Todo", "complete" | "finish" | "check" | "close") => "done",
        ("Todo", "undone" | "uncheck" | "open") => "reopen",
        ("Todo", "edit" | "change" | "modify") => "update",
        ("Todo", "remove") => "delete",
        ("Todo" | "Remind", "show" | "all" | "query" | "get") => "list",
        ("Remind", "delete" | "remove") => "cancel",
        ("Routine", "show" | "all" | "query" | "get" | "find" | "search") => "list",
        ("Routine", "edit" | "change" | "modify" | "reschedule") => "update",
        ("Routine", "stop" | "disable" | "off" | "suspend") => "pause",
        ("Routine", "start" | "enable" | "on" | "continue") => "resume",
        ("Routine", "remove" | "cancel") => "delete",
        ("Memory", "add" | "remember" | "create" | "new") => "save",
        ("Memory", "list" | "find" | "query" | "get") => "search",
        ("Memory", "delete" | "remove") => "forget",
        ("Knowledge", "find" | "query" | "list") => "search",
        ("Knowledge", "open" | "get" | "fetch") => "read",
        ("Project", "show" | "all" | "query" | "get" | "find" | "search") => "list",
        ("Browser", "navigate" | "goto" | "go" | "visit" | "load") => "open",
        ("Browser", "get" | "view" | "look" | "snapshot" | "page") => "read",
        ("Browser", "press" | "tap") => "click",
        ("Browser", "fill" | "input" | "enter" | "select") => "type",
        ("Browser", "search" | "locate") => "find",
        ("Browser", "sleep" | "wait_for") => "wait",
        ("Browser", "capture" | "snap" | "shot") => "screenshot",
        ("Browser", "tab" | "list_tabs" | "switch_tab") => "tabs",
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
        "Routine" => Some("prompt"),
        "Calendar" | "Life" => Some("title"),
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
        "Ask" => {
            need("question", "要问用户的问题")?;
            let options = ask_options(&args);
            if options.len() == 1 || options.len() > 6 {
                return Err("Ask 的 options 写 2 到 6 个选项，或者不给选项让用户自己写".into());
            }
        }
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
                ("Calendar", "add") => {
                    need("title", "日程标题")?;
                    need("start", "开始时间")?;
                }
                ("Calendar", "update") => {
                    target()?;
                    if !EVENT_FIELDS.iter().any(|k| args.get(*k).is_some_and(Value::is_string)) {
                        return Err(format!("Calendar update 至少要改一项：{}", EVENT_FIELDS.join(" / ")));
                    }
                }
                ("Todo", "add") => need("content", "待办内容")?,
                ("Todo", "update") => {
                    target()?;
                    if !["content", "due", "list"].iter().any(|k| args.get(*k).is_some_and(Value::is_string))
                        && args.get("priority").is_none()
                    {
                        return Err("Todo update 至少要改一项：content / due / priority / list".into());
                    }
                }
                ("Calendar", "delete")
                | ("Todo", "done" | "reopen" | "delete")
                | ("Remind", "cancel")
                | ("Routine", "pause" | "resume" | "delete")
                | ("Memory", "forget") => target()?,
                ("Remind", "add") => {
                    need("at", "提醒时间")?;
                    need("text", "提醒内容")?;
                }
                ("Routine", "add") => need("prompt", "每次到点要做的事")?,
                ("Routine", "update") => {
                    target()?;
                    if !ROUTINE_FIELDS.iter().any(|k| args.get(*k).is_some_and(Value::is_string)) {
                        return Err(format!("Routine update 至少要改一项：{}", ROUTINE_FIELDS.join(" / ")));
                    }
                }
                ("Memory", "save") => need("content", "要记住的事实")?,
                ("Browser", "open") => {
                    need("url", "网址")?;
                    crate::engine::browser::parse_url(str_arg(&args, "url").unwrap_or_default())?;
                }
                ("Browser", "find") => {
                    if !has("query") && !has("text") {
                        return Err("Browser find 缺少参数 query（要查找的关键词）".into());
                    }
                }
                ("Browser", "tabs") => {
                    let op = str_arg(&args, "op").unwrap_or("list");
                    if !matches!(op, "list" | "new" | "switch" | "close") {
                        return Err(format!("Browser tabs 的 op 只能是 list / new / switch / close，收到 {op}"));
                    }
                    if op == "new" {
                        if let Some(u) = str_arg(&args, "url").filter(|u| !u.is_empty()) {
                            crate::engine::browser::parse_url(u)?;
                        }
                    }
                    if op == "switch" {
                        need("id", "要切换的标签页 id")?;
                    }
                }
                ("Browser", "click" | "type") => {
                    if !args["ref"].as_u64().is_some_and(|r| r > 0) {
                        return Err("Browser 的 click / type 要给 ref：read 结果里元素的编号".into());
                    }
                    if action == "type" && args.get("text").and_then(Value::as_str).is_none() {
                        return Err("Browser type 缺少参数 text（要填的内容）".into());
                    }
                }
                ("Team", "message") => {
                    need("to", "对方的称呼")?;
                    need("content", "留言内容")?;
                }
                ("Team", "chat") => {
                    if str_arg(&args, "group").is_none() {
                        need("to", "找谁聊，或者用 group 写群聊的名字")?;
                    }
                    need("content", "要说的第一句话")?;
                }
                ("ComputerUse", _) => need("goal", "要在桌面上做什么")?,
                ("Project", "add") => {
                    need("name", "项目名称")?;
                    if str_arg(&args, "folder").is_some_and(|f| !std::path::Path::new(f).is_absolute()) {
                        return Err("Project 的 folder 要写完整路径，比如 D:\\Projects\\博客".into());
                    }
                }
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

fn ask_options(args: &Value) -> Vec<String> {
    args["options"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim).filter(|o| !o.is_empty()).map(str::to_string).collect()
}

/// What an `Ask` card shows besides its question: the options, one per line, and whether
/// several may be picked.
pub fn ask_card(call: &Call) -> (Option<String>, Option<String>) {
    let options = ask_options(&call.args);
    let detail = (!options.is_empty()).then(|| options.join("\n"));
    (detail, call.args["multi"].as_bool().unwrap_or(false).then(|| "可多选".to_string()))
}

pub fn effect(call: &Call) -> Effect {
    actions(call.tool).iter().find(|(a, _)| *a == call.action()).map_or(Effect::Read, |(_, e)| *e)
}

/// One line for the call's card.
/// The instruction an approved `Agent` request starts the agent with: the task, then what the
/// conversation already found and where, so the agent starts from there instead of looking again.
pub fn agent_handoff(args: &Value) -> String {
    let mut out = args["task"].as_str().unwrap_or_default().trim().to_string();
    if let Some(facts) = args["facts"].as_str().map(str::trim).filter(|f| !f.is_empty()) {
        out.push_str(&format!("\n已查明（不用再查）：{facts}"));
    }
    let paths: Vec<&str> = args["paths"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).collect();
    if !paths.is_empty() {
        out.push_str(&format!("\n相关路径：{}", paths.join("、")));
    }
    out
}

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
        ("Calendar", "list") => call.str("query").map_or("查看日程".into(), |q| format!("查找 · {q}")),
        ("Calendar", "add") => format!("{} · {}", text("start"), text("title")),
        ("Calendar", "update") => format!("修改 · {}", target()),
        ("Calendar", "delete") => format!("删除 · {}", target()),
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
        ("Routine", "list") => "查看例行任务".into(),
        ("Routine", "add") => {
            let repeat = match call.str("repeat").unwrap_or("daily") {
                "hourly" => "每小时",
                "daily" => "每天",
                "workdays" => "工作日",
                "weekly" => "每周",
                "monthly" => "每月",
                "none" => "一次",
                other => other,
            };
            let name = call.str("name").map_or_else(|| one_line(&text("prompt"), 20), str::to_string);
            format!("{} · {name}", [repeat, call.str("at").unwrap_or("")].join(" ").trim())
        }
        ("Routine", "update") => format!("修改 · {}", target()),
        ("Routine", "pause") => format!("暂停 · {}", target()),
        ("Routine", "resume") => format!("恢复 · {}", target()),
        ("Routine", "delete") => format!("删除 · {}", target()),
        ("Memory", "search") => call.str("query").map_or("最近的记忆".into(), |q| format!("查找 · {q}")),
        ("Memory", "save") => text("content"),
        ("Project", "list") => "查看项目".into(),
        ("Team", "board") => "看任务板".into(),
        ("Browser", "open") => text("url"),
        ("Browser", "read") => "读取页面".into(),
        ("Browser", "scroll") => if call.str("direction") == Some("up") { "往上翻".into() } else { "往下翻".into() },
        ("Browser", "back") => "后退".into(),
        ("Browser", "find") => format!("页内查找 · {}", call.str("query").or_else(|| call.str("text")).unwrap_or("")),
        ("Browser", "wait") => match call.str("text") {
            Some(t) => format!("等待出现「{}」", one_line(t, 24)),
            None => "等待页面稳定".into(),
        },
        ("Browser", "screenshot") => "截取当前视口".into(),
        ("Browser", "tabs") => match call.str("op").unwrap_or("list") {
            "new" => "新建标签页".into(),
            "switch" => format!("切换标签 {}", text("id")),
            "close" => "关闭标签页".into(),
            _ => "查看标签页".into(),
        },
        ("Browser", action) => {
            let r = call.args["ref"].as_u64().unwrap_or(0) as u32;
            let what = crate::engine::browser::label_of(r).unwrap_or_else(|| format!("[{r}]"));
            match action {
                "click" => format!("点击{what}"),
                _ => format!("在{what}里填入「{}」", one_line(call.args["text"].as_str().unwrap_or(""), 30)),
            }
        }
        ("Team", "chat") => format!("去找 {} 聊 · {}", call.str("group").or(call.str("to")).unwrap_or(""), one_line(&text("content"), 30)),
        ("Team", _) => format!("留言给 {} · {}", text("to"), one_line(&text("content"), 30)),
        ("ComputerUse", _) => one_line(&text("goal"), 42),
        ("Project", "add") => match call.str("folder") {
            Some(folder) => format!("新项目 · {} · {folder}", text("name")),
            None => format!("新项目 · {}", text("name")),
        },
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
        ("ScreenScans", _) => match call.str("app") {
            Some(app) => format!("最近扫屏 · {app}"),
            None => "最近扫屏摘要".into(),
        },
        ("Agent", _) => text("task"),
        ("Ask", _) => text("question"),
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
        "Ask" => Err("Ask 只能在对话或 Agent 里向用户提问".into()),
        "Team" => crate::engine::team::tool(app, session_id, call).map(Outcome::text),
        "Browser" => crate::engine::browser::tool(app, call).await.map(Outcome::text),
        "ComputerUse" => {
            let goal = call.str("goal").unwrap_or("");
            let max_steps = call.args["max_steps"].as_u64().map(|x| x as u32);
            let out = crate::engine::computer_use::run_for_session(app, session_id.unwrap_or("routine"), goal, max_steps).await?;
            Ok(Outcome::text(out))
        }
        "Knowledge" => {
            let call = call.clone();
            tokio::task::spawn_blocking(move || read_knowledge(&knowledge::open()?, &call))
                .await
                .map_err(|e| format!("查知识库时出错：{e}"))?
        }
        _ => {
            let st = app.state::<AppState>();
            let (alert, def_cal_src, def_todo_src) = {
                let rt = st.runtime.lock().unwrap();
                (
                    rt.config.calendar_alert_minutes,
                    rt.config.default_calendar_source.clone(),
                    rt.config.default_todo_source.clone(),
                )
            };
            if call.tool == "Calendar" {
                let src = call.str("source").unwrap_or(&def_cal_src);
                if let Some(prov) = crate::storage::sync_accounts::SyncProvider::from_str(src) {
                    return run_remote_calendar(app, prov, call).await;
                }
            } else if call.tool == "Todo" {
                let src = call.str("source").unwrap_or(&def_todo_src);
                if let Some(prov) = crate::storage::sync_accounts::SyncProvider::from_str(src) {
                    return run_remote_todo(app, prov, call).await;
                }
            }
            let mut out = {
                let conn = st.db.lock().unwrap();
                run_data(&conn, session_id, call)
            };
            // All-day events are not announced.
            let timed = call.str("start").is_some_and(|s| s.contains([':', '：']));
            if let (("Calendar", "add"), Ok(added), 0.., true) = ((call.tool, call.action()), &mut out, alert, timed) {
                added.output.push_str(&match alert {
                    0 => "\n开始时会在屏幕角落提醒用户。".to_string(),
                    minutes => format!("\n开始前 {minutes} 分钟会在屏幕角落提醒用户。"),
                });
            }
            if out.is_ok() && effect(call) != Effect::Read {
                let _ = crate::events::life_updated(&app);
            }
            out
        }
    }
}

fn run_data(conn: &Connection, session_id: Option<&str>, call: &Call) -> Result<Outcome, String> {
    let now = Local::now();
    let today = now.date_naive();
    match (call.tool, call.action()) {
        ("ScreenScans", _) => {
            let limit = call.args["limit"].as_u64().unwrap_or(12).clamp(1, 50) as u32;
            let since_ts = call.args["since_minutes"].as_i64().filter(|m| *m > 0).map(|m| chrono::Utc::now().timestamp() - m * 60);
            let app_filter = call.str("app");
            let items = crate::storage::activity::list_recent_summaries(conn, limit, since_ts, app_filter)?;
            Ok(Outcome::text(crate::storage::activity::format_scan_summaries(&items)))
        }
        ("Agenda", _) => {
            let from = match call.str("from") {
                Some(raw) => parse_day(raw, today)?,
                None => today,
            };
            let days = call.args["days"].as_u64().unwrap_or(1).clamp(1, 31) as i64;
            Ok(Outcome::text(agenda(conn, from, days, today, true)?))
        }
        ("Calendar", "list") => {
            let from = match call.str("from") {
                Some(raw) => parse_day(raw, today)?,
                None => today,
            };
            let days = call.args["days"].as_u64().unwrap_or(30).clamp(1, 366) as i64;
            let query = call.str("query");
            let found = calendar::search(conn, query, from, days)?;
            let span = format!("{} 起 {days} 天内", day_label(from, today));
            if found.is_empty() {
                return Ok(Outcome::text(match query {
                    Some(q) => format!("{span}没有和「{q}」有关的日程。"),
                    None => format!("{span}没有日程。"),
                }));
            }
            let mut lines = vec![format!("{span}的日程（{}，重复的只列最近一次）：", found.len())];
            for e in found.iter().take(40) {
                lines.push(format!("- {}", event_line(e, today)));
                if let Some(notes) = e.notes.as_deref().filter(|_| query.is_some()) {
                    lines.push(format!("  备注：{}", one_line(notes, 300)));
                }
            }
            if found.len() > 40 {
                lines.push(format!("…另有 {} 个", found.len() - 40));
            }
            Ok(Outcome::text(lines.join("\n")))
        }
        ("Calendar", "add") => {
            let event = calendar::add_event(conn, &event_fields(None, call, today)?)?;
            let mut out = format!("已加入日程：{}", event_line(&event.item(), today));
            if event.is_over(today) {
                out.push_str("\n注意：这个时间已经过去了。");
            }
            let clashes = calendar::clashes(conn, &event)?;
            if !clashes.is_empty() {
                let lines: Vec<String> =
                    clashes.iter().take(3).map(|e| format!("{} {}", e.hours(event.start.date()), e.title)).collect();
                out.push_str(&format!("\n同一时间还有：{}", lines.join("；")));
            }
            Ok(Outcome::undoable(out, "event", &event.id))
        }
        ("Calendar", "update") => {
            let target = pick_event(conn, call, today)?;
            let event = calendar::update_event(conn, &target.id, &event_fields(Some(&target), call, today)?)?;
            Ok(Outcome::text(format!("已更新日程：{}", event_line(&event.item(), today))))
        }
        ("Calendar", "delete") => {
            let target = pick_event(conn, call, today)?;
            match call.str("date").filter(|_| target.repeat.is_some()) {
                Some(raw) => {
                    let day = parse_day(raw, today)?;
                    calendar::skip_day(conn, &target.id, day)?;
                    Ok(Outcome::text(format!("已取消 {} 的「{}」，其他日子照旧", day_label(day, today), target.title)))
                }
                None => {
                    calendar::delete_event(conn, &target.id)?;
                    Ok(Outcome::text(format!("已删除日程：{}", target.title)))
                }
            }
        }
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
        ("Routine", "list") => {
            let all = routines::list(conn)?;
            if all.is_empty() {
                return Ok(Outcome::text("还没有例行任务。"));
            }
            let mut lines = vec![format!("例行任务（{}）：", all.len())];
            lines.extend(all.iter().map(|r| format!("- {}", routine_line(r, now))));
            Ok(Outcome::text(lines.join("\n")))
        }
        ("Routine", "add") => {
            let mut fields = routine_fields(call);
            if fields.bot_id.is_none() {
                if let Some(sid) = session_id {
                    fields.bot_id = conn
                        .query_row("SELECT bot_id FROM sessions WHERE id = ?1", [sid], |r| r.get::<_, Option<String>>(0))
                        .ok()
                        .flatten();
                }
            }
            let r = routines::add(conn, &fields, now)?;
            Ok(Outcome::undoable(format!("已加入例行任务：{}", routine_line(&r, now)), "routine", &r.id))
        }
        ("Routine", action) => {
            let r = pick(&routines::list(conn)?, call, "例行任务", |r| &r.id, |r| &r.name)?.clone();
            let (done, r) = match action {
                "update" => ("修改", routines::update(conn, &r.id, &routine_fields(call), now)?),
                "delete" => {
                    routines::delete(conn, &r.id)?;
                    return Ok(Outcome::text(format!("已删除例行任务「{}」", r.name)));
                }
                "pause" => ("暂停", routines::set_enabled(conn, &r.id, false, now)?),
                _ => ("恢复", routines::set_enabled(conn, &r.id, true, now)?),
            };
            Ok(Outcome::text(format!("已{done}例行任务：{}", routine_line(&r, now))))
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
        ("Project", "list") => {
            let all = crate::storage::projects::list(conn)?;
            if all.is_empty() {
                return Ok(Outcome::text("还没有项目。"));
            }
            Ok(Outcome::text(
                all.iter()
                    .map(|p| {
                        let folder = p.workspace.as_deref().unwrap_or("没有绑定文件夹");
                        format!("- {}（{} 段对话 · {folder}{}）", p.name, p.sessions, if p.archived { " · 已归档" } else { "" })
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            ))
        }
        ("Project", "add") => create_project(conn, session_id, call),
        ("Memory", "save") => {
            // What is learned in a project stays in it.
            if let Some(project) = session_id.map(|sid| crate::storage::projects::of_session(conn, sid)).transpose()?.flatten() {
                let content = call.str("content").unwrap_or("");
                crate::storage::projects::remember(conn, &project.id, content, chrono::Utc::now().timestamp())?;
                return Ok(Outcome::text(format!("已记进项目「{}」：{content}", project.name)));
            }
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
                "知识库还是空的。用户可以在大窗口的 生态 → 知识库 里添加文件夹，之后就能搜到里面的文档。"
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
/// the call with its target and days pinned, so that confirming it later, even on another day,
/// does what the card says.
pub fn prepare(app: &AppHandle, call: &Call) -> Result<(String, Call), String> {
    // A click or typing names the element from the page the agent last read.
    if call.tool == "Browser" {
        let r = call.args["ref"].as_u64().unwrap_or(0) as u32;
        crate::engine::browser::label_of(r).ok_or("先用 Browser read 看清页面，再按编号操作")?;
        let browser = crate::engine::browser::state();
        let (title, url) = browser.agent_page();
        return Ok((format!("{} · {}", summary(call), if title.is_empty() { url } else { title }), call.clone()));
    }
    let st = app.state::<AppState>();
    let (def_cal_src, def_todo_src) = {
        let rt = st.runtime.lock().unwrap();
        (
            rt.config.default_calendar_source.clone(),
            rt.config.default_todo_source.clone(),
        )
    };
    let conn = st.db.lock().unwrap();
    if call.tool == "Calendar" {
        let src = call.str("source").unwrap_or(&def_cal_src);
        if let Some(prov) = crate::storage::sync_accounts::SyncProvider::from_str(src) {
            return prepare_remote_calendar(&conn, prov, call);
        }
    } else if call.tool == "Todo" {
        let src = call.str("source").unwrap_or(&def_todo_src);
        if let Some(prov) = crate::storage::sync_accounts::SyncProvider::from_str(src) {
            return prepare_remote_todo(&conn, prov, call);
        }
    }
    prepare_data(&conn, call, Local::now().date_naive())
}

fn prepare_remote_calendar(
    conn: &Connection,
    provider: crate::storage::sync_accounts::SyncProvider,
    call: &Call,
) -> Result<(String, Call), String> {
    let mut pinned = call.clone();
    pinned.args["source"] = json!(provider.as_str());
    let pname = provider.display_name();
    match call.action() {
        "list" => Ok((format!("查看 {pname} 日历日程"), pinned)),
        "add" => {
            let title = call.str("title").unwrap_or("新日程");
            Ok((format!("添加到 {pname} 日历「{title}」"), pinned))
        }
        action => {
            let key = call
                .str("id")
                .or_else(|| call.str("match"))
                .ok_or("请传 id 或 match 指定要操作的云端日程")?;
            let item = crate::storage::sync_accounts::find_cached_item(conn, Some(provider), "event", key)?
                .ok_or_else(|| format!("在 {pname} 日历缓存中找不到「{key}」，请先同步"))?;
            pinned.args["id"] = json!(item.remote_id);
            let label = match action {
                "update" => format!("修改 {pname} 日程「{}」", item.title),
                _ => format!("删除 {pname} 日程「{}」", item.title),
            };
            Ok((label, pinned))
        }
    }
}

fn prepare_remote_todo(
    conn: &Connection,
    provider: crate::storage::sync_accounts::SyncProvider,
    call: &Call,
) -> Result<(String, Call), String> {
    let mut pinned = call.clone();
    pinned.args["source"] = json!(provider.as_str());
    let pname = provider.display_name();
    match call.action() {
        "list" => Ok((format!("查看 {pname} 待办任务"), pinned)),
        "add" => {
            let title = call.str("content").unwrap_or("新待办");
            Ok((format!("添加到 {pname} 待办「{title}」"), pinned))
        }
        action => {
            let key = call
                .str("id")
                .or_else(|| call.str("match"))
                .ok_or("请传 id 或 match 指定要操作的云端待办")?;
            let item = crate::storage::sync_accounts::find_cached_item(conn, Some(provider), "task", key)?
                .ok_or_else(|| format!("在 {pname} 待办缓存中找不到「{key}」，请先同步"))?;
            pinned.args["id"] = json!(item.remote_id);
            let label = match action {
                "done" => format!("完成 {pname} 待办「{}」", item.title),
                "reopen" => format!("重新打开 {pname} 待办「{}」", item.title),
                "update" => format!("修改 {pname} 待办「{}」", item.title),
                _ => format!("删除 {pname} 待办「{}」", item.title),
            };
            Ok((label, pinned))
        }
    }
}

async fn run_remote_calendar(
    app: &AppHandle,
    provider: crate::storage::sync_accounts::SyncProvider,
    call: &Call,
) -> Result<Outcome, String> {
    use chrono::TimeZone;
    let today = Local::now().date_naive();
    let pname = provider.display_name();
    match call.action() {
        "list" => {
            let from = match call.str("from") {
                Some(raw) => parse_day(raw, today)?,
                None => today,
            };
            let days = call.args["days"].as_u64().unwrap_or(30).clamp(1, 366) as i64;
            let from_ts = Local
                .from_local_datetime(&from.and_hms_opt(0, 0, 0).unwrap())
                .single()
                .map(|d| d.timestamp())
                .unwrap_or(0);
            let to_ts = from_ts + days * 86_400;
            let query = call.str("query").map(|q| q.to_ascii_lowercase());
            let items = {
                let st = app.state::<AppState>();
                let conn = st.db.lock().unwrap();
                crate::storage::sync_accounts::list_cached_items(&conn, Some("event"), Some(provider))?
            };
            let matched: Vec<_> = items
                .into_iter()
                .filter(|e| e.start_ts.is_some_and(|ts| ts >= from_ts && ts < to_ts))
                .filter(|e| {
                    query
                        .as_deref()
                        .is_none_or(|q| e.title.to_ascii_lowercase().contains(q))
                })
                .collect();
            if matched.is_empty() {
                return Ok(Outcome::text(format!("{pname} 日历在 {days} 天内没有匹配的日程。")));
            }
            let lines: Vec<String> = matched
                .iter()
                .take(40)
                .map(|e| {
                    let when = e
                        .start_ts
                        .and_then(|ts| Local.timestamp_opt(ts, 0).single())
                        .map(|d| {
                            if e.all_day {
                                d.format("%Y-%m-%d 全天").to_string()
                            } else {
                                d.format("%Y-%m-%d %H:%M").to_string()
                            }
                        })
                        .unwrap_or_default();
                    format!("- {when} {}（id: {}）", e.title, e.remote_id)
                })
                .collect();
            Ok(Outcome::text(format!(
                "{pname} 日历日程（{}）：\n{}",
                matched.len(),
                lines.join("\n")
            )))
        }
        "add" => {
            let fields = event_fields(None, call, today)?;
            let start_m = calendar::Moment::read(&fields.start)?;
            let end_m = match fields.end.as_deref() {
                Some(raw) => calendar::Moment::read(raw)?,
                None => match start_m {
                    calendar::Moment::Day(d) => calendar::Moment::Day(d),
                    calendar::Moment::At(dt) => calendar::Moment::At(dt + chrono::Duration::hours(1)),
                },
            };
            let all_day = matches!(start_m, calendar::Moment::Day(_));
            let moment_ts = |m: calendar::Moment| -> i64 {
                match m {
                    calendar::Moment::Day(d) => Local
                        .from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
                        .single()
                        .map(|dt| dt.timestamp())
                        .unwrap_or(0),
                    calendar::Moment::At(dt) => Local
                        .from_local_datetime(&dt)
                        .single()
                        .map(|d| d.timestamp())
                        .unwrap_or(0),
                }
            };
            let start_ts = moment_ts(start_m);
            let mut end_ts = moment_ts(end_m);
            if all_day && end_ts <= start_ts {
                end_ts = start_ts + 86_400;
            }
            let created = crate::engine::sync_connectors::remote_create_event(
                app,
                provider,
                call.str("list_id"),
                &fields.title,
                fields.notes.as_deref(),
                start_ts,
                end_ts,
                all_day,
            )
            .await?;
            Ok(Outcome::text(format!(
                "已添加到 {pname} 日历：{}（id: {}）",
                created.title, created.remote_id
            )))
        }
        "update" => {
            let key = call
                .str("id")
                .or_else(|| call.str("match"))
                .ok_or("update 需要传 id 或 match")?;
            let start_ts = call.str("start").and_then(|s| {
                calendar::Moment::read(s).ok().and_then(|m| match m {
                    calendar::Moment::Day(d) => Local
                        .from_local_datetime(&d.and_hms_opt(0, 0, 0)?)
                        .single()
                        .map(|dt| dt.timestamp()),
                    calendar::Moment::At(dt) => Local
                        .from_local_datetime(&dt)
                        .single()
                        .map(|d| d.timestamp()),
                })
            });
            let end_ts = call.str("end").and_then(|s| {
                calendar::Moment::read(s).ok().and_then(|m| match m {
                    calendar::Moment::Day(d) => Local
                        .from_local_datetime(&d.and_hms_opt(0, 0, 0)?)
                        .single()
                        .map(|dt| dt.timestamp()),
                    calendar::Moment::At(dt) => Local
                        .from_local_datetime(&dt)
                        .single()
                        .map(|d| d.timestamp()),
                })
            });
            let updated = crate::engine::sync_connectors::remote_update_event(
                app,
                provider,
                key,
                call.str("title"),
                call.str("notes"),
                start_ts,
                end_ts,
                None,
            )
            .await?;
            Ok(Outcome::text(format!(
                "已更新 {pname} 日程：{}（id: {}）",
                updated.title, updated.remote_id
            )))
        }
        "delete" => {
            let key = call
                .str("id")
                .or_else(|| call.str("match"))
                .ok_or("delete 需要传 id 或 match")?;
            let removed =
                crate::engine::sync_connectors::remote_delete_event(app, provider, key).await?;
            Ok(Outcome::text(format!("已从 {pname} 日历删除：{}", removed.title)))
        }
        other => Err(format!("Calendar 不支持 {other}")),
    }
}

async fn run_remote_todo(
    app: &AppHandle,
    provider: crate::storage::sync_accounts::SyncProvider,
    call: &Call,
) -> Result<Outcome, String> {
    let today = Local::now().date_naive();
    let pname = provider.display_name();
    match call.action() {
        "list" => {
            let status = call.str("status").unwrap_or("open");
            let list_filter = call.str("list_id").or_else(|| call.str("list"));
            let items = {
                let st = app.state::<AppState>();
                let conn = st.db.lock().unwrap();
                crate::storage::sync_accounts::list_cached_items(&conn, Some("task"), Some(provider))?
            };
            let matched: Vec<_> = items
                .into_iter()
                .filter(|t| match status {
                    "done" => t.done,
                    "all" => true,
                    _ => !t.done,
                })
                .filter(|t| list_filter.is_none_or(|f| t.list_id == f))
                .collect();
            if matched.is_empty() {
                return Ok(Outcome::text(format!("{pname} 没有符合条件的待办。")));
            }
            let lines: Vec<String> = matched
                .iter()
                .take(40)
                .map(|t| {
                    let due = t
                        .due_date
                        .as_deref()
                        .map(|d| format!(" · 截止 {d}"))
                        .unwrap_or_default();
                    let mark = if t.done { "[已完成]" } else { "[待办]" };
                    format!("- {mark} {}{due}（id: {}）", t.title, t.remote_id)
                })
                .collect();
            Ok(Outcome::text(format!(
                "{pname} 待办（{}）：\n{}",
                matched.len(),
                lines.join("\n")
            )))
        }
        "add" => {
            let title = call.str("content").ok_or("Todo add 需要传 content")?;
            let due_date = match call.str("due") {
                Some(raw) => Some(parse_due(raw, today)?.0),
                None => None,
            };
            let created = crate::engine::sync_connectors::remote_create_task(
                app,
                provider,
                call.str("list_id").or_else(|| call.str("list")),
                title,
                None,
                due_date.as_deref(),
            )
            .await?;
            Ok(Outcome::text(format!(
                "已同步添加到 {pname} 待办：{}（id: {}）",
                created.title, created.remote_id
            )))
        }
        "update" | "done" | "reopen" => {
            let key = call
                .str("id")
                .or_else(|| call.str("match"))
                .ok_or("需要传 id 或 match 指定待办")?;
            let due_date = match call.str("due") {
                Some("") => None,
                Some(raw) => Some(parse_due(raw, today)?.0),
                None => None,
            };
            let done_flag = match call.action() {
                "done" => Some(true),
                "reopen" => Some(false),
                _ => None,
            };
            let updated = crate::engine::sync_connectors::remote_update_task(
                app,
                provider,
                key,
                call.str("content"),
                None,
                due_date.as_deref(),
                done_flag,
            )
            .await?;
            Ok(Outcome::text(format!(
                "已更新 {pname} 待办：{}（状态：{}，id: {}）",
                updated.title,
                if updated.done { "已完成" } else { "未完成" },
                updated.remote_id
            )))
        }
        "delete" => {
            let key = call
                .str("id")
                .or_else(|| call.str("match"))
                .ok_or("delete 需要传 id 或 match")?;
            let removed =
                crate::engine::sync_connectors::remote_delete_task(app, provider, key).await?;
            Ok(Outcome::text(format!("已从 {pname} 删除待办：{}", removed.title)))
        }
        other => Err(format!("Todo 不支持 {other}")),
    }
}

fn prepare_data(conn: &Connection, call: &Call, today: NaiveDate) -> Result<(String, Call), String> {
    let mut pinned = call.clone();
    let (what, id) = match (call.tool, call.action()) {
        ("Calendar", "update") => {
            let e = pick_event(conn, call, today)?;
            let fields = event_fields(Some(&e), call, today)?;
            let next = e.changed(&fields)?;
            for (key, value) in [("start", Some(fields.start)), ("end", fields.end), ("until", fields.until)] {
                if call.args.get(key).is_some_and(Value::is_string) {
                    pinned.args[key] = json!(value.unwrap_or_default());
                }
            }
            (format!("修改日程「{}」：{}", e.title, event_changes(&e, &next, today)), e.id)
        }
        ("Calendar", _) => {
            let e = pick_event(conn, call, today)?;
            let what = match call.str("date").filter(|_| e.repeat.is_some()) {
                Some(raw) => {
                    let day = parse_day(raw, today)?;
                    if !calendar::occurs_on(&e, day) {
                        return Err(format!("「{}」在 {} 没有安排", e.title, day_label(day, today)));
                    }
                    pinned.args["date"] = json!(day.format("%Y-%m-%d").to_string());
                    format!("取消 {} 的「{}」，其他日子照旧", day_label(day, today), e.title)
                }
                None => match e.repeat.as_deref() {
                    Some(r) => format!("删除日程「{}」（{}，以后的每一次都会取消）", e.title, calendar::repeat_label(r)),
                    None => {
                        let day = e.start.date();
                        format!("删除日程「{}」（{} {}）", e.title, day_label(day, today), e.item().hours(day))
                    }
                },
            };
            (what, e.id)
        }
        ("Todo", action) => {
            let t = pick_todo(conn, call)?;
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
                            let due = format!("{d}{}", tm.map(|t| format!(" {t}")).unwrap_or_default());
                            changes.push(format!("截止改为 {due}"));
                            pinned.args["due"] = json!(due);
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
            let list = reminders::pending(conn)?;
            let r = pick(&list, call, "提醒", |r| &r.id, |r| &r.text)?;
            (format!("取消提醒「{}」（{}）", r.text, reminder_when(r, Local::now())), r.id.clone())
        }
        ("Routine", action) => {
            let all = routines::list(conn)?;
            let r = pick(&all, call, "例行任务", |r| &r.id, |r| &r.name)?;
            let what = match action {
                "update" => {
                    let next = routines::changed(r, &routine_fields(call), Local::now())?;
                    // A time like 明天 09:00 means the day the user said it.
                    if call.str("at").is_some() {
                        pinned.args["at"] = json!(next.start);
                    }
                    format!("修改例行任务「{}」：{}", r.name, routine_changes(r, &next))
                }
                "pause" => format!("暂停例行任务「{}」（{}）", r.name, r.when),
                "resume" => format!("恢复例行任务「{}」（{}）", r.name, r.when),
                _ => format!("删除例行任务「{}」（{}）", r.name, r.when),
            };
            (what, r.id.clone())
        }
        ("Memory", _) => {
            let all = memory::list_memories(conn, None)?;
            let m = pick(&all, call, "记忆", |m| &m.id, |m| &m.content)?;
            (format!("从记忆本删掉「{}」", m.content), m.id.clone())
        }
        ("Life", "delete_habit") => {
            let habits = life::list_habits(conn)?;
            let h = pick(&habits, call, "习惯", |h| &h.id, |h| &h.title)?;
            (format!("删除习惯「{}」（连续 {} 天的记录一起删除）", h.title, h.streak), h.id.clone())
        }
        ("Life", "delete_countdown") => {
            let days = life::list_countdowns(conn)?;
            let c = pick(&days, call, "重要日子", |c| &c.id, |c| &c.title)?;
            (format!("删除重要日子「{}」（{}）", c.title, c.target_date), c.id.clone())
        }
        (tool, action) => return Err(format!("{tool} {action} 不需要确认")),
    };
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
            Some("event") => calendar::delete_event(&conn, id).map(|_| "已撤销，这个日程删掉了")?,
            Some("todo") => life::delete_note(&conn, id).map(|_| "已撤销，这条待办删掉了")?,
            Some("reminder") => reminders::cancel(&conn, Some(id)).map(|_| "已撤销，这个提醒取消了")?,
            Some("memory") => memory::delete_memory(&conn, id).map(|_| "已撤销，记忆本里删掉了")?,
            Some("habit") => life::delete_habit(&conn, id).map(|_| "已撤销，这个习惯删掉了")?,
            Some("countdown") => life::delete_countdown(&conn, id).map(|_| "已撤销，这个日子删掉了")?,
            Some("routine") => routines::delete(&conn, id).map(|_| "已撤销，这个例行任务删掉了")?,
            Some("project") => crate::storage::projects::delete(&conn, id).map(|_| "已撤销，这个项目删掉了，文件夹留着")?,
            Some("checkin") => {
                if life::list_habits(&conn)?.iter().any(|h| h.id == id && h.done_today) {
                    life::toggle_habit(&conn, id)?;
                }
                "已撤销今天的打卡"
            }
            other => return Err(format!("不认识的撤销类型：{}", other.unwrap_or("?"))),
        }
    };
    let _ = crate::events::life_updated(&app);
    Ok(msg.to_string())
}

/// A project with its folder (made when missing), rules and first memories; the conversation that
/// set it up moves into it.
fn create_project(conn: &Connection, session_id: Option<&str>, call: &Call) -> Result<Outcome, String> {
    use crate::storage::projects;
    let name = call.str("name").unwrap_or("");
    if projects::find_by_name(conn, name)?.is_some() {
        return Err(format!("已经有一个叫「{name}」的项目了，换个名字或者直接用它"));
    }
    let folder = call.str("folder");
    let mut made_folder = false;
    if let Some(dir) = folder.map(std::path::Path::new) {
        if !dir.is_dir() {
            std::fs::create_dir_all(dir).map_err(|e| format!("建文件夹 {} 失败：{e}", dir.display()))?;
            made_folder = true;
        }
    }
    let now = chrono::Utc::now().timestamp();
    let project = projects::save(
        conn,
        &projects::ProjectFields {
            id: None,
            name: name.to_string(),
            workspace: folder.map(str::to_string),
            instructions: call.str("instructions").unwrap_or("").to_string(),
            inherit_memory: call.args["inherit_memory"].as_bool().unwrap_or(true),
        },
        now,
    )?;
    let mut remembered = 0;
    for fact in call.args["memories"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !fact.trim().is_empty() && projects::remember(conn, &project.id, fact, now)?.is_some() {
            remembered += 1;
        }
    }
    let moved = session_id.is_some_and(|sid| projects::assign(conn, sid, Some(&project.id)).is_ok());
    let mut out = vec![format!("已建好项目「{}」", project.name)];
    if let Some(dir) = folder {
        out.push(format!("文件夹：{dir}{}", if made_folder { "（新建）" } else { "" }));
    }
    if remembered > 0 {
        out.push(format!("记下 {remembered} 条项目记忆"));
    }
    if moved {
        out.push("这段对话已归进这个项目".into());
    }
    Ok(Outcome::undoable(out.join("；"), "project", &project.id))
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
    let mut hits: Vec<&T> = items.iter().filter(|t| text_of(t).to_lowercase().contains(&lower)).collect();
    if hits.iter().any(|t| text_of(t).trim().to_lowercase() == lower) {
        hits.retain(|t| text_of(t).trim().to_lowercase() == lower);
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

/// `12-08 周二（明天）`, with the year when it is not this one.
fn day_label(day: NaiveDate, today: NaiveDate) -> String {
    let rel = match (day - today).num_days() {
        0 => "（今天）",
        1 => "（明天）",
        2 => "（后天）",
        -1 => "（昨天）",
        _ => "",
    };
    let date = day.format(if day.year() == today.year() { "%m-%d" } else { "%Y-%m-%d" });
    format!("{date} 周{}{rel}", weekday(day))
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

const ROUTINE_FIELDS: [&str; 6] = ["name", "prompt", "at", "repeat", "folder", "watch_url"];

fn routine_fields(call: &Call) -> RoutineFields {
    let text = |k: &str| call.str(k).map(str::to_string);
    RoutineFields {
        name: text("name"),
        prompt: text("prompt"),
        at: text("at"),
        repeat: text("repeat"),
        folder: text("folder"),
        bot_id: None,
        watch_url: text("watch_url"),
    }
}

/// `早报 · 工作日 08:30 · 下次 明天 08:30 · 上次：两个会（id: …）`, then what it does.
fn routine_line(r: &Routine, now: chrono::DateTime<Local>) -> String {
    let state = if r.running {
        "正在运行".to_string()
    } else {
        match r.next_at {
            Some(routines::WATCHING) => "等新文件".into(),
            next => match next.and_then(local_time) {
                Some(next) => format!("下次 {}", reminders::describe(next, now)),
                None => "已暂停".into(),
            },
        }
    };
    let mut line = format!("{} · {} · {state}", r.name, r.when);
    if let Some(note) = &r.last_note {
        line.push_str(&format!(" · 上次{}：{note}", if r.last_failed { "没做完" } else { "" }));
    }
    format!("{line}（id: {}）\n  内容：{}", r.id, one_line(&r.prompt, 200))
}

/// What an edit changes, for its confirmation card.
fn routine_changes(old: &Routine, new: &Routine) -> String {
    let mut changes = Vec::new();
    if new.name != old.name {
        changes.push(format!("改名为「{}」", new.name));
    }
    if new.prompt != old.prompt {
        changes.push(format!("要做的事改为「{}」", one_line(&new.prompt, 60)));
    }
    if (&new.start, &new.repeat) != (&old.start, &old.repeat) {
        changes.push(format!("时间改为{}", new.when));
        if old.next_at.is_none() {
            changes.push("恢复运行".into());
        }
    }
    if new.watch_url != old.watch_url {
        match &new.watch_url {
            Some(url) => changes.push(format!("盯梢网页改为 {url}")),
            None => changes.push("取消网页盯梢".into()),
        }
    }
    if changes.is_empty() {
        "内容不变".into()
    } else {
        changes.join("，")
    }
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

/// The text in one line, cut to `max` characters.
fn one_line(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

/// `设计评审 · 三号会议室 · 每周（id: …）`. Events from a subscribed calendar name it instead of an
/// id, as they cannot be changed here.
fn event_text(e: &EventItem, with_id: bool) -> String {
    let mut parts = vec![e.title.clone()];
    parts.extend(e.location.as_deref().map(|l| one_line(l, 200)));
    parts.extend(e.repeat.as_deref().map(|r| calendar::repeat_label(r).to_string()));
    let origin = match &e.calendar {
        Some(name) => format!("（「{name}」日历，只读）"),
        None if with_id => format!("（id: {}）", e.id),
        None => String::new(),
    };
    format!("{}{origin}", parts.join(" · "))
}

/// `12-08 周二（明天） 15:00–16:00 设计评审 · …`.
fn event_line(e: &EventItem, today: NaiveDate) -> String {
    let day = e.start.date();
    format!("{} {} {}", day_label(day, today), e.hours(day), event_text(e, true))
}

/// What an `add` or `update` of the calendar may set.
const EVENT_FIELDS: [&str; 7] = ["title", "start", "end", "repeat", "until", "location", "notes"];

/// The event a call describes: a new one, or `old` with the given fields changed; an empty string
/// clears a field.
fn event_fields(old: Option<&OwnEvent>, call: &Call, today: NaiveDate) -> Result<EventFields, String> {
    let mut fields = old.map(OwnEvent::fields).unwrap_or_default();
    let given = |key: &str| call.args.get(key).and_then(Value::as_str).map(str::trim);
    // A time without a day is on the day of the event.
    let moment = |raw: &str, day: NaiveDate| -> Result<Moment, String> {
        let bare_time = !raw.contains(|c: char| !c.is_ascii_digit() && !matches!(c, ':' | '：'));
        let (date, time) = parse_due(raw, if bare_time { day } else { today })?;
        Moment::read(&format!("{date} {}", time.unwrap_or_default()))
    };
    if let Some(title) = call.str("title") {
        fields.title = title.to_string();
    }
    if let Some(raw) = call.str("start") {
        let mut start = moment(raw, old.map_or(today, |e| e.start.date()))?;
        // `周五` for an event at 15:00 means Friday at 15:00.
        if let (Moment::Day(day), Some(Moment::At(was)), None) = (start, old.map(|e| e.start), call.str("end")) {
            start = Moment::At(day.and_time(was.time()));
        }
        // Moving an event keeps its length.
        fields.end = old.and_then(|e| match (e.start, e.end, start) {
            (Moment::At(a), Moment::At(b), Moment::At(_)) => Some(start.plus(b - a).to_string()),
            (Moment::Day(a), Moment::Day(b), Moment::Day(_)) => Some(start.plus(b - a).to_string()),
            _ => None,
        });
        fields.start = start.to_string();
    }
    if let Some(raw) = call.str("end") {
        let start = Moment::read(&fields.start)?;
        let mut end = moment(raw, start.date())?;
        // `23:00` to `01:00` ends on the next day.
        if let (Moment::At(a), Moment::At(b)) = (start, end) {
            if b <= a && b.date() == a.date() {
                end = end.plus(Duration::days(1));
            }
        }
        fields.end = Some(end.to_string());
    }
    if let Some(raw) = given("until") {
        fields.until = if raw.is_empty() { None } else { Some(parse_day(raw, today)?.format("%Y-%m-%d").to_string()) };
    }
    for (key, field) in [("repeat", &mut fields.repeat), ("location", &mut fields.location), ("notes", &mut fields.notes)] {
        if let Some(value) = given(key) {
            *field = Some(value.to_string());
        }
    }
    Ok(fields)
}

/// `时间改为 12-09 周三 16:00–17:00，地点改为「线上」`.
fn event_changes(old: &OwnEvent, new: &OwnEvent, today: NaiveDate) -> String {
    let mut changes = Vec::new();
    if new.title != old.title {
        changes.push(format!("标题改为「{}」", new.title));
    }
    if (new.start, new.end) != (old.start, old.end) {
        let day = new.start.date();
        changes.push(format!("时间改为 {} {}", day_label(day, today), new.item().hours(day)));
    }
    if (&new.repeat, new.until) != (&old.repeat, old.until) {
        changes.push(match (new.repeat.as_deref(), new.until) {
            (None, _) => "改为不重复".into(),
            (Some(r), None) => format!("改为{}重复", calendar::repeat_label(r)),
            (Some(r), Some(until)) => format!("改为{}重复，到 {} 为止", calendar::repeat_label(r), day_label(until, today)),
        });
    }
    for (what, before, after) in [("地点", &old.location, &new.location), ("备注", &old.notes, &new.notes)] {
        if before != after {
            changes.push(match after {
                Some(text) => format!("{what}改为「{}」", one_line(text, 80)),
                None => format!("去掉{what}"),
            });
        }
    }
    if changes.is_empty() {
        return "和现在一样".into();
    }
    if old.repeat.is_some() {
        changes.push("每一次都会改".into());
    }
    changes.join("，")
}

/// The event a change is about, among those that are not over when there are any.
fn pick_event(conn: &Connection, call: &Call, today: NaiveDate) -> Result<OwnEvent, String> {
    if let Some(id) = call.str("id") {
        return calendar::own_event(conn, id);
    }
    let key = call.str("match").ok_or("要指明是哪个日程：传 id，或用 match 写标题里的关键词")?;
    let lower = key.to_lowercase();
    let mut hits = calendar::own_events(conn)?;
    hits.retain(|e| e.title.to_lowercase().contains(&lower));
    if hits.iter().any(|e| !e.is_over(today)) {
        hits.retain(|e| !e.is_over(today));
    }
    if hits.iter().any(|e| e.title.to_lowercase() == lower) {
        hits.retain(|e| e.title.to_lowercase() == lower);
    }
    if hits.len() == 1 {
        return Ok(hits.remove(0));
    }
    if hits.is_empty() {
        let subscribed = calendar::between(conn, today, 90)?
            .into_iter()
            .find(|e| e.calendar.is_some() && e.title.to_lowercase().contains(&lower));
        return Err(match subscribed {
            Some(e) => format!(
                "「{}」在订阅的日历「{}」里，Glimpse 只能看，要到原来的日历应用里改",
                e.title,
                e.calendar.unwrap_or_default()
            ),
            None => format!("没有找到标题包含「{key}」的日程"),
        });
    }
    let lines: Vec<String> = hits.iter().take(6).map(|e| format!("- {}", event_line(&e.item(), today))).collect();
    Err(format!("有 {} 个日程的标题都包含「{key}」，用 id 指定是哪一个：\n{}", hits.len(), lines.join("\n")))
}

/// The schedule for `days` days from `from`: events, reminders, todos due and important days per
/// day, then overdue todos, today's open habits and how many todos have no date. `with_ids` is for
/// a model that may go on to change something.
pub fn agenda(conn: &Connection, from: NaiveDate, days: i64, today: NaiveDate, with_ids: bool) -> Result<String, String> {
    let to = from + Duration::days(days - 1);
    let key = |d: NaiveDate| d.format("%Y-%m-%d").to_string();
    let id = |id: &str| if with_ids { format!("（id: {id}）") } else { String::new() };
    let events = calendar::between(conn, from, days)?;
    let todos = life::todos_due_between(conn, &key(from), &key(to))?;
    let pending = reminders::pending(conn)?;
    let countdowns = life::list_countdowns(conn)?;

    let mut out = Vec::new();
    for offset in 0..days {
        let day = from + Duration::days(offset);
        let day_key = key(day);
        // (sort key, line): whole-day events, timed entries by time, then untimed ones.
        let mut lines: Vec<(String, String)> = Vec::new();
        for e in events.iter().filter(|e| e.touches(day)) {
            let at = match e.start {
                Moment::Day(_) => String::new(),
                Moment::At(t) if t.date() == day => t.format("%H:%M").to_string(),
                Moment::At(_) => "00:00".into(),
            };
            lines.push((at, format!("- {} 日程：{}", e.hours(day), event_text(e, with_ids))));
        }
        for r in &pending {
            if let Some(due) = local_time(r.due_at).filter(|d| d.date_naive() == day) {
                let rep = if r.repeat.is_some() { "（重复）" } else { "" };
                lines.push((due.format("%H:%M").to_string(), format!("- {} 提醒：{}{rep}{}", due.format("%H:%M"), r.text, id(&r.id))));
            }
        }
        for t in todos.iter().filter(|t| t.due_date.as_deref() == Some(day_key.as_str())) {
            let time = t.due_time.clone().unwrap_or_else(|| "~".into());
            let at = t.due_time.as_deref().map(|tm| format!("{tm} ")).unwrap_or_default();
            let pri = priority_label(t.priority).map(|p| format!(" · {p}")).unwrap_or_default();
            lines.push((time, format!("- {at}待办：{}{pri}{}", t.content, id(&t.id))));
        }
        for c in countdowns.iter().filter(|c| c.target_date == day_key) {
            lines.push(("~".into(), format!("- 重要日子：{}{}", c.title, id(&c.id))));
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
    Ok(out.join("\n"))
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
            "查看日程：从某天起若干天的日历安排、提醒、待办和重要日子（带 id），以及过期待办和今天没打卡的习惯",
            json!({
                "from": s("开始日期：YYYY-MM-DD，或 今天 / 明天 / 周五；默认今天"),
                "days": { "type": "integer", "description": "天数，默认 1，最多 31" }
            }),
            &[],
        ),
        f(
            "Calendar",
            "用户的日历，放会议、约会、出行这类占用时段的事，开始前会自动提醒：list 按关键词找 · add 新建 · update 修改 · delete 删除。订阅的外部日历也能查到，只能看",
            json!({
                "action": e("操作", &["list", "add", "update", "delete"]),
                "source": e("目标来源，不写则按用户在设置里的默认目标（local / google / outlook / icloud）", &["local", "google", "outlook", "icloud"]),
                "list_id": s("指定云端日历集合 ID，不写用已选中的第一个日历"),
                "title": s("标题，简短，如 设计评审"),
                "start": s("开始：YYYY-MM-DD HH:MM；全天的事只写 YYYY-MM-DD（也认 明天 15:00 / 周五 10:00）"),
                "end": s("结束，写法同 start，也可以只写 HH:MM；默认一小时，全天的事默认当天。全天跨几天时写最后一天"),
                "repeat": e("重复", &["none", "daily", "workdays", "weekly", "biweekly", "monthly", "yearly"]),
                "until": s("重复到哪天为止 YYYY-MM-DD；不写就一直重复"),
                "location": s("地点或会议链接"),
                "notes": s("备注"),
                "query": s("list 的关键词；留空列出全部"),
                "from": s("list 从哪天开始，默认今天"),
                "days": { "type": "integer", "description": "list 查多少天，默认 30，最多 366" },
                "date": s("delete 重复日程时，只取消这一天的那次；不写就整个删除"),
                "id": id,
                "match": s("没有 id 时，用标题里的关键词指定日程")
            }),
            &["action"],
        ),
        f(
            "Todo",
            "用户的待办：list 查看 · add 新建 · update 修改 · done 完成 · reopen 改回未完成 · delete 删除",
            json!({
                "action": e("操作", &["list", "add", "update", "done", "reopen", "delete"]),
                "source": e("目标来源，不写则按用户在设置里的默认目标（local / google / outlook / icloud）", &["local", "google", "outlook", "icloud"]),
                "list_id": s("指定云端任务清单 ID，不写用已选中的第一个清单"),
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
            "Routine",
            "例行任务：到点自动替用户做一件事（汇总日程、查资料、看有没有更新），有结果才在屏幕角落告诉用户，没有新情况不打扰：list 查看 · add 新建 · update 修改 · pause 暂停 · resume 恢复 · delete 删除",
            json!({
                "action": e("操作", &["list", "add", "update", "pause", "resume", "delete"]),
                "prompt": s("每次到点要做的事：写清查什么、怎么汇报、什么情况才值得告诉用户"),
                "at": s("第一次运行的时间：08:30、明天 09:00、周五 17:00、2026-12-01 09:00；之后按 repeat 在同一时刻重复"),
                "repeat": e("重复，默认 daily；watch 不按时间，在 folder 里来了新文档时运行", &["none", "hourly", "daily", "workdays", "weekends", "weekly", "monthly", "watch"]),
                "folder": s("repeat 为 watch 时盯着的文件夹完整路径；新来的 PDF、Office、文本文件的内容会附在每次运行的请求里"),
                "name": s("简短的名称，如 早报；不写就取 prompt 的开头"),
                "id": id,
                "match": s("没有 id 时，用名称里的关键词指定例行任务")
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
            "ScreenScans",
            "读取后台静默扫屏记录的近期画面摘要（只读，最多保留最近 50 条或 24 小时），便于早间晨报、跟进上下文或拆解待办",
            json!({
                "limit": { "type": "integer", "description": "最多返回条数，默认 12，上限 50" },
                "since_minutes": { "type": "integer", "description": "可选：只看最近 N 分钟内的记录" },
                "app": s("可选：按应用名或窗口标题关键词过滤")
            }),
            &[],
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
        f(
            "Browser",
            "大窗口里的内置浏览器（支持多标签），用户能看着你操作、随时接管：open 打开网址（new_tab=true 在新标签打开）· read 读正文并列出可操作元素编号 · click 点击 · type 填写（submit=true 回车提交）· scroll 翻页 · back 后退 · find 页内查找关键词 · wait 等待加载或某段文字出现 · screenshot 截取当前视口看画面 · tabs 管理标签页（op=list/new/switch/close）。只查资料用 WebSearch / WebFetch 更快；要交互、看渲染画面或跨多页操作时用它",
            json!({
                "action": e("操作", &["open", "read", "click", "type", "scroll", "back", "find", "wait", "screenshot", "tabs"]),
                "url": s("open 或 tabs(op=new) 的网址"),
                "new_tab": { "type": "boolean", "description": "open 时在新标签打开" },
                "ref": { "type": "integer", "description": "click / type 的元素编号，来自最近一次 read" },
                "text": s("type 要填的内容（下拉框写选项文字），或 wait 等待出现的文字"),
                "query": s("find 要在页面内查找的关键词"),
                "question": s("screenshot 时希望重点观察的问题"),
                "ms": { "type": "integer", "description": "wait 最长等待毫秒数（500-15000）" },
                "op": e("tabs 子操作", &["list", "new", "switch", "close"]),
                "id": s("tabs switch / close 的标签页 id"),
                "submit": { "type": "boolean", "description": "type 填完后回车提交" },
                "direction": e("scroll 的方向", &["down", "up"])
            }),
            &["action"],
        ),
        f(
            "Project",
            "用户的项目（每个项目有自己的文件夹、规矩和项目记忆，对话可以归进项目）：list 列出项目 · add 新建项目。新建前先用 Ask 问清楚要做什么、放在哪，再一次建好",
            json!({
                "action": e("操作", &["list", "add"]),
                "name": s("项目名称，简短"),
                "folder": s("项目文件夹的完整路径；不存在会新建。用户没给位置就先问"),
                "instructions": s("这个项目里要守的规矩和背景：目标、技术栈、风格、约定等，写成给助手看的说明"),
                "memories": { "type": "array", "items": { "type": "string" }, "description": "问答中得到的、以后有用的事实，每条一句" },
                "inherit_memory": { "type": "boolean", "description": "项目里是否也用用户的个人记忆本，默认 true" }
            }),
            &["action"],
        ),
        f(
            "Team",
            "只给 Bot 用。任何时候：chat 主动找人聊，会开一个群聊或接着已有的说（to 写称呼，几个人用逗号分开，找用户写「用户」；或用 group 写已有群聊的名字）。团队任务：board 看任务板（各任务的进度和结果）和给你的留言 · message 给队友留言（to 写队友称呼或 all）。群聊：message 私聊群里的一个人或几个人，别的 Bot 看不到（to 写称呼，几个人用逗号分开，找用户写「用户」）· board 看群里有谁和你看得到的最近几句",
            json!({
                "action": e("操作", &["board", "message", "chat"]),
                "to": s("对方的称呼，如 Builder；几个人用逗号分开，如「Builder,用户」；团队任务里可以写 all，表示所有队友"),
                "group": s("chat 时：你所在的已有群聊的名字"),
                "content": s("要说的话：要对方做什么、想知道什么，或你这边的变化（改了哪个接口、哪个文件）")
            }),
            &["action"],
        ),
        f(
            "Ask",
            "向用户提一个问题，等用户选好或写好答案再继续。只在缺少关键信息、而且猜错代价大时用（比如要建什么、用哪个方案）；能自己查到或合理假设的就别问。一次只问一个问题",
            json!({
                "question": s("问题本身，一句话说清要用户决定什么"),
                "options": { "type": "array", "items": { "type": "string" }, "description": "2 到 6 个选项，每项写清选它意味着什么；把你推荐的放第一个。用户也可以不选、自己写" },
                "multi": { "type": "boolean", "description": "可以多选时为 true" }
            }),
            &["question"],
        ),
        f(
            "Agent",
            "申请进入 Agents 模式，在用户电脑上动手：读写文件、运行命令、排查本机软件。用户点同意后才开始",
            json!({
                "task": s("交给 Agent 的完整任务：动词开头，写清目标、已知线索和完成标准，80 字以内"),
                "facts": s("对话里已经查明、Agent 不用再查的结论（报错原因、查到的资料要点），没有就不传"),
                "paths": { "type": "array", "items": { "type": "string" }, "description": "已经知道的相关文件或目录" }
            }),
            &["task"],
        ),
        f(
            "ComputerUse",
            crate::engine::computer_use::TOOL_DESCRIPTION,
            json!({ "goal": s(crate::engine::computer_use::GOAL_DESCRIPTION) }),
            &["goal"],
        ),
    ];
    out.retain(|t| offers(surface, t["function"]["name"].as_str().unwrap_or_default()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_request_carries_what_chat_found() {
        let args = json!({"task": "修好 agy 启动报错", "facts": "日志显示端口 8080 被占用", "paths": ["C:\\agy\\config.json", " "]});
        assert_eq!(agent_handoff(&args), "修好 agy 启动报错\n已查明（不用再查）：日志显示端口 8080 被占用\n相关路径：C:\\agy\\config.json");
        assert_eq!(agent_handoff(&json!({"task": "整理下载文件夹"})), "整理下载文件夹");
    }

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

    fn data() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        conn
    }

    #[test]
    fn calendar_events_are_added_moved_and_called_off() {
        let conn = data();
        let today = Local::now().date_naive();
        let call = |v: Value| parse(&v).unwrap().unwrap();
        let run = |v: Value| run_data(&conn, None, &call(v));
        let added = run(json!({ "tool": "Calendar", "title": "设计评审", "start": "明天 23:30", "end": "01:00" })).unwrap();
        assert_eq!(added.undo.as_ref().unwrap()["kind"], "event");
        assert!(added.output.contains("（明天） 23:30–") && added.output.contains("01:00 设计评审"), "{}", added.output);
        let clash = run(json!({ "tool": "Calendar", "action": "create", "title": "电话", "start": "明天 23:00" })).unwrap();
        assert!(clash.output.contains("同一时间还有：23:30"), "{}", clash.output);
        assert!(parse(&json!({ "tool": "Calendar", "title": "没写时间" })).unwrap().is_err());
        assert!(parse(&json!({ "tool": "Calendar", "action": "update", "match": "评审" })).unwrap().is_err());

        // Moving it keeps its length, and the confirmed call does what the card said on a later day.
        let moved = call(json!({ "tool": "Calendar", "action": "reschedule", "match": "评审", "start": "后天 10:00" }));
        assert_eq!(effect(&moved), Effect::Change);
        let (what, pinned) = prepare_data(&conn, &moved, today).unwrap();
        let day = today + Duration::days(2);
        assert!(what.contains("时间改为") && what.contains("（后天） 10:00–11:30"), "{what}");
        assert_eq!(pinned.str("start"), Some(day.format("%Y-%m-%d 10:00").to_string().as_str()));
        let done = run_data(&conn, None, &pinned).unwrap().output;
        assert!(done.contains("10:00–11:30 设计评审"), "{done}");
        // A day alone keeps the time, and a time alone the day.
        let to_tomorrow = json!({ "tool": "Calendar", "action": "update", "match": "评审", "start": "明天" });
        let (what, _) = prepare_data(&conn, &call(to_tomorrow), today).unwrap();
        assert!(what.contains("（明天） 10:00–11:30"), "{what}");
        let to_afternoon = json!({ "tool": "Calendar", "action": "update", "match": "评审", "start": "14:00", "location": "线上" });
        let (what, _) = prepare_data(&conn, &call(to_afternoon), today).unwrap();
        assert!(what.contains("（后天） 14:00–15:30") && what.contains("地点改为「线上」"), "{what}");

        run(json!({ "tool": "Calendar", "title": "周会", "start": "明天 09:00", "end": "09:30", "repeat": "每周" })).unwrap();
        let off = call(json!({ "tool": "Calendar", "action": "cancel", "match": "周会", "date": "明天" }));
        let (what, pinned) = prepare_data(&conn, &off, today).unwrap();
        assert!(what.contains("（明天） 的「周会」"), "{what}");
        run_data(&conn, None, &pinned).unwrap();
        assert!(prepare_data(&conn, &off, today).is_err());
        let agenda = run(json!({ "tool": "Agenda", "days": 9 })).unwrap().output;
        assert_eq!(agenda.matches("日程：周会 · 每周（id: ").count(), 1, "{agenda}");
        assert!(agenda.contains("- 10:00–11:30 日程：设计评审"), "{agenda}");
        let all = call(json!({ "tool": "Calendar", "action": "delete", "match": "周会" }));
        let (what, pinned) = prepare_data(&conn, &all, today).unwrap();
        assert!(what.contains("以后的每一次都会取消"), "{what}");
        run_data(&conn, None, &pinned).unwrap();
        assert!(run(json!({ "tool": "Calendar", "query": "周会" })).unwrap().output.contains("没有和「周会」有关的日程"));
    }

    #[test]
    fn events_with_the_same_title_are_told_apart() {
        let conn = data();
        let today = Local::now().date_naive();
        let call = |v: Value| parse(&v).unwrap().unwrap();
        let run = |v: Value| run_data(&conn, None, &call(v));
        run(json!({ "tool": "Calendar", "title": "体检", "start": "昨天" })).unwrap();
        run(json!({ "tool": "Calendar", "title": "体检", "start": "后天" })).unwrap();
        let delete = call(json!({ "tool": "Calendar", "action": "delete", "match": "体检" }));
        // The one that is over is not meant.
        assert!(prepare_data(&conn, &delete, today).unwrap().0.contains("（后天） 全天"));
        run(json!({ "tool": "Calendar", "title": "体检复查", "start": "明天" })).unwrap();
        assert!(prepare_data(&conn, &delete, today).unwrap().0.contains("（后天） 全天"));
        run(json!({ "tool": "Calendar", "title": "体检", "start": "明天" })).unwrap();
        let several = prepare_data(&conn, &delete, today).unwrap_err();
        assert!(several.contains("有 2 个日程") && several.contains("（明天）"), "{several}");
        let unknown = call(json!({ "tool": "Calendar", "action": "delete", "match": "牙医" }));
        assert!(prepare_data(&conn, &unknown, today).is_err());
    }

    #[test]
    fn todo_storage_round_trip_and_agenda() {
        let conn = data();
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
        // What a relative day meant when the user was asked is kept for when they confirm.
        let later = parse(&json!({ "tool": "Todo", "action": "update", "match": "咖啡豆", "due": "明天 9:00" })).unwrap().unwrap();
        let (_, pinned) = prepare_data(&conn, &later, today).unwrap();
        assert_eq!(pinned.str("due"), Some((today + Duration::days(1)).format("%Y-%m-%d 09:00").to_string().as_str()));
        let ambiguous = parse(&json!({ "tool": "Todo", "action": "delete", "match": "a" })).unwrap().unwrap();
        run_data(&conn, None, &parse(&json!({ "tool": "Todo", "content": "a1" })).unwrap().unwrap()).unwrap();
        run_data(&conn, None, &parse(&json!({ "tool": "Todo", "content": "a2" })).unwrap().unwrap()).unwrap();
        assert!(run_data(&conn, None, &ambiguous).unwrap_err().contains("用 id 指定"));
    }

    #[test]
    fn routines_are_set_up_paused_and_moved_through_the_tool() {
        let conn = data();
        let today = Local::now().date_naive();
        let call = |v: Value| parse(&v).unwrap().unwrap();
        let add = call(json!({ "tool": "Routine", "prompt": "汇总今天的日程和天气，写成早间简报", "at": "08:30", "repeat": "workdays", "name": "早报" }));
        assert_eq!((add.action(), effect(&add)), ("add", Effect::Create));
        assert_eq!(summary(&add), "工作日 08:30 · 早报");
        let added = run_data(&conn, None, &add).unwrap();
        assert_eq!(added.undo.as_ref().unwrap()["kind"], "routine");
        assert!(added.output.contains("早报 · 工作日 08:30 · 下次"), "{}", added.output);
        assert!(parse(&json!({ "tool": "Routine", "action": "update", "match": "早报" })).unwrap().is_err());

        let stop = call(json!({ "tool": "Routine", "action": "stop", "match": "早报" }));
        assert_eq!((stop.action(), effect(&stop)), ("pause", Effect::Change));
        let (what, pinned) = prepare_data(&conn, &stop, today).unwrap();
        assert!(what.starts_with("暂停例行任务「早报」"), "{what}");
        assert!(run_data(&conn, None, &pinned).unwrap().output.contains("已暂停"));
        // A new time switches it back on, and confirming later keeps the day the user meant.
        let moved = call(json!({ "tool": "Routine", "action": "update", "match": "早报", "at": "明天 09:00", "repeat": "daily" }));
        let (what, pinned) = prepare_data(&conn, &moved, today).unwrap();
        assert!(what.contains("时间改为每天 09:00") && what.contains("恢复运行"), "{what}");
        assert_eq!(pinned.str("at"), Some((today + Duration::days(1)).format("%Y-%m-%d 09:00").to_string().as_str()));
        run_data(&conn, None, &pinned).unwrap();
        let listed = run_data(&conn, None, &call(json!({ "tool": "Routine" }))).unwrap().output;
        assert!(listed.contains("早报 · 每天 09:00 · 下次") && listed.contains("内容：汇总今天的日程和天气"), "{listed}");

        let gone = call(json!({ "tool": "Routine", "action": "remove", "match": "早报" }));
        let (_, pinned) = prepare_data(&conn, &gone, today).unwrap();
        run_data(&conn, None, &pinned).unwrap();
        assert!(run_data(&conn, None, &call(json!({ "tool": "Routine", "action": "list" }))).unwrap().output.contains("还没有例行任务"));
    }

    #[test]
    fn each_surface_offers_its_own_tools() {
        let names = |surface: Surface| -> Vec<String> {
            schema(surface).iter().map(|t| t["function"]["name"].as_str().unwrap().to_string()).collect()
        };
        assert_eq!(
            names(Surface::Chat),
            TOOL_NAMES.iter().filter(|t| !matches!(**t, "Team" | "Browser")).map(|t| t.to_string()).collect::<Vec<_>>()
        );
        assert!(names(Surface::Agent).contains(&"Browser".to_string()));
        assert!(names(Surface::Agent).contains(&"Team".to_string()));
        assert!(!names(Surface::Agent).contains(&"Agent".to_string()));
        assert!(names(Surface::Chat).contains(&"ComputerUse".to_string()) && !names(Surface::Agent).contains(&"ComputerUse".to_string()));
        assert!(names(Surface::Agent).contains(&"Routine".to_string()));
        let routine = names(Surface::Routine);
        assert!(!routine.contains(&"Agent".to_string()) && !routine.contains(&"Routine".to_string()));
        assert!(routine.contains(&"Team".to_string()));
        assert!(routine.contains(&"WebSearch".to_string()));
        assert!(names(Surface::Agent).contains(&"Ask".to_string()) && !routine.contains(&"Ask".to_string()));
        assert!(names(Surface::Chat).contains(&"ScreenScans".to_string()));
        assert!(names(Surface::Agent).contains(&"ScreenScans".to_string()));
        assert!(routine.contains(&"ScreenScans".to_string()));
    }

    #[test]
    fn a_project_is_set_up_with_its_folder_and_memories() {
        let conn = data();
        let dir = std::env::temp_dir().join(format!("glimpse-project-{}", uuid::Uuid::new_v4()));
        let call = parse(&json!({
            "tool": "Project", "action": "add", "name": "博客", "folder": dir.to_str().unwrap(),
            "instructions": "用 Astro 写", "memories": ["每周更新一篇", "每周更新一篇", " "]
        }))
        .unwrap()
        .unwrap();
        assert_eq!(effect(&call), Effect::Create);
        let out = run_data(&conn, None, &call).unwrap();
        assert!(dir.is_dir() && out.output.contains("新建") && out.output.contains("1 条"));
        let project = crate::storage::projects::find_by_name(&conn, "博客").unwrap().unwrap();
        assert_eq!((project.instructions.as_str(), project.inherit_memory), ("用 Astro 写", true));
        assert!(run_data(&conn, None, &call).unwrap_err().contains("已经有"));
        assert!(parse(&json!({ "tool": "Project", "action": "add", "name": "x", "folder": "相对/路径" })).unwrap().is_err());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn browser_calls_are_checked_and_clicks_wait_for_approval() {
        let open = parse(&json!({ "tool": "Browser", "action": "goto", "url": "example.com" })).unwrap().unwrap();
        assert_eq!((open.action(), effect(&open)), ("open", Effect::Read));
        assert!(parse(&json!({ "tool": "Browser", "action": "open", "url": "file:///c:/x" })).unwrap().is_err());
        let click = parse(&json!({ "tool": "Browser", "action": "click", "ref": 3 })).unwrap().unwrap();
        assert_eq!(effect(&click), Effect::Change);
        assert!(parse(&json!({ "tool": "Browser", "action": "click" })).unwrap().is_err());
        assert!(parse(&json!({ "tool": "Browser", "action": "type", "ref": 2 })).unwrap().is_err());
        let fill = parse(&json!({ "tool": "Browser", "action": "fill", "ref": 2, "text": "" })).unwrap().unwrap();
        assert_eq!(fill.action(), "type");
        let find = parse(&json!({ "tool": "Browser", "action": "find", "query": "pricing" })).unwrap().unwrap();
        assert_eq!((find.action(), effect(&find)), ("find", Effect::Read));
        assert!(parse(&json!({ "tool": "Browser", "action": "find" })).unwrap().is_err());
        let wait = parse(&json!({ "tool": "Browser", "action": "wait", "text": "完成", "ms": 3000 })).unwrap().unwrap();
        assert_eq!((wait.action(), effect(&wait)), ("wait", Effect::Read));
        let shot = parse(&json!({ "tool": "Browser", "action": "capture" })).unwrap().unwrap();
        assert_eq!((shot.action(), effect(&shot)), ("screenshot", Effect::Read));
        let tabs = parse(&json!({ "tool": "Browser", "action": "tabs", "op": "list" })).unwrap().unwrap();
        assert_eq!((tabs.action(), effect(&tabs)), ("tabs", Effect::Read));
        assert!(parse(&json!({ "tool": "Browser", "action": "tabs", "op": "switch" })).unwrap().is_err());
    }

    #[test]
    fn a_question_carries_its_options() {
        let call = parse(&json!({ "tool": "Ask", "question": "做成什么？", "options": ["网页", " 桌面应用 ", ""], "multi": true })).unwrap().unwrap();
        assert_eq!((effect(&call), summary(&call)), (Effect::Read, "做成什么？".to_string()));
        assert_eq!(ask_card(&call), (Some("网页\n桌面应用".to_string()), Some("可多选".to_string())));
        let open = parse(&json!({ "tool": "Ask", "question": "项目叫什么？" })).unwrap().unwrap();
        assert_eq!(ask_card(&open), (None, None));
        assert!(parse(&json!({ "tool": "Ask", "question": "选哪个？", "options": ["唯一"] })).unwrap().is_err());
        assert!(parse(&json!({ "tool": "Ask", "options": ["a", "b"] })).unwrap().is_err());
    }
}
