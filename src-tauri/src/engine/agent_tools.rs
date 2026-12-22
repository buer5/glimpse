//! Tools the agent can call, the permission matrix of the agent modes, and the parser for the
//! ```` ```tool ```` blocks the model writes. A text protocol is used instead of native function
//! calling so the same loop works behind OpenAI-compatible gateways, Gemini and Claude alike.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Command as Proc, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum AgentMode {
    /// Investigate, then present a plan; edits and commands each need approval.
    Plan,
    /// Reads only; edits and commands are refused without asking.
    ReadOnly,
    /// Edits and commands need approval.
    Default,
    /// Anything inside the workspace runs freely; edits and commands outside it need approval.
    Auto,
    /// Everything runs without asking.
    Turbo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ToolClass {
    Read,
    Edit,
    Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

/// Reads always pass; the mode only governs edits and commands.
pub fn decide(mode: AgentMode, class: ToolClass, in_workspace: bool) -> Decision {
    if class == ToolClass::Read {
        return Decision::Allow;
    }
    match mode {
        AgentMode::ReadOnly => Decision::Deny,
        AgentMode::Plan | AgentMode::Default => Decision::Ask,
        AgentMode::Auto if in_workspace => Decision::Allow,
        AgentMode::Auto => Decision::Ask,
        AgentMode::Turbo => Decision::Allow,
    }
}

/// `decide` for a connected tool: the user's rule for it counts, and read-only mode still refuses
/// whatever changes something.
pub fn decide_connected(mode: AgentMode, call: &crate::engine::connectors::ConnectedCall) -> Decision {
    match mode {
        AgentMode::ReadOnly if !call.read_only => Decision::Deny,
        AgentMode::Turbo => Decision::Allow,
        _ if call.asks => Decision::Ask,
        _ => Decision::Allow,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolCall {
    Read { path: String, offset: usize, limit: usize },
    List { path: String },
    /// `glob` limits the search to matching files, e.g. `*.rs` or `src/**/*.{ts,tsx}`.
    Search { path: String, pattern: String, glob: Option<String> },
    Write { path: String, content: String },
    /// `all` replaces every occurrence instead of requiring exactly one.
    Edit { path: String, old: String, new: String, all: bool },
    /// `timeout` in seconds, for builds and test suites that outlast the default.
    Command { command: String, cwd: Option<String>, timeout: Option<u64> },
    Glob { path: String, pattern: String },
    /// The agent's own steps for this task (the user's todos are the `Todo` assistant tool).
    Checklist { items: Vec<TodoItem> },
    /// Ends the run: everything is done and `summary` is the report to the user. With a goal
    /// set (`/goal`), `goal_met` says whether it was reached.
    Finish { summary: String, goal_met: Option<bool> },
    /// Hands a self-contained research job to a read-only subagent with its own context; only
    /// its summary comes back.
    Task { description: String, prompt: String },
    /// Ephemeral non-resident desktop GUI automation via unified `openSkydive` kernel.
    ComputerUse { goal: String, dry_run: Option<bool>, max_steps: Option<u32> },
    /// One of the personal-assistant tools (`engine::assistant`): the user's schedule and
    /// memory, live info, the web.
    Assistant(crate::engine::assistant::Call),
    /// A tool of a service the user connected (`engine::connectors`).
    Connected(crate::engine::connectors::ConnectedCall),
}

/// One row of the agent's step list (`Checklist`); the whole list is resent on every update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    pub content: String,
    /// pending · in_progress · done
    pub status: String,
}

impl ToolCall {
    pub fn name(&self) -> &str {
        match self {
            ToolCall::Read { .. } => "Read",
            ToolCall::List { .. } => "List",
            ToolCall::Search { .. } => "Search",
            ToolCall::Write { .. } => "Write",
            ToolCall::Edit { .. } => "Edit",
            ToolCall::Command { .. } => "Command",
            ToolCall::Glob { .. } => "Glob",
            ToolCall::Checklist { .. } => "Checklist",
            ToolCall::Finish { .. } => "Finish",
            ToolCall::Task { .. } => "Task",
            ToolCall::ComputerUse { .. } => "ComputerUse",
            ToolCall::Assistant(call) => call.tool,
            ToolCall::Connected(call) => &call.exposed,
        }
    }

    /// Changes to the user's own data (todos, reminders, memory …) are gated like edits.
    pub fn class(&self) -> ToolClass {
        match self {
            ToolCall::Read { .. }
            | ToolCall::List { .. }
            | ToolCall::Search { .. }
            | ToolCall::Glob { .. }
            | ToolCall::Checklist { .. }
            | ToolCall::Finish { .. }
            | ToolCall::Task { .. } => ToolClass::Read,
            ToolCall::Assistant(call) => match crate::engine::assistant::effect(call) {
                crate::engine::assistant::Effect::Change => ToolClass::Edit,
                _ => ToolClass::Read,
            },
            ToolCall::ComputerUse { dry_run: Some(true), .. } => ToolClass::Read,
            ToolCall::ComputerUse { .. } => ToolClass::Command,
            // Lookups the user lets run on their own go along with the other reads.
            ToolCall::Connected(call) if call.read_only && !call.asks => ToolClass::Read,
            ToolCall::Connected(_) => ToolClass::Edit,
            ToolCall::Write { .. } | ToolCall::Edit { .. } => ToolClass::Edit,
            ToolCall::Command { .. } => ToolClass::Command,
        }
    }

    /// One-line summary shown on the tool card and the approval prompt.
    pub fn summary(&self) -> String {
        match self {
            ToolCall::Read { path, .. } | ToolCall::List { path } => path.clone(),
            ToolCall::Search { path, pattern, glob } => match glob {
                Some(g) => format!("“{pattern}” · {path} · {g}"),
                None => format!("“{pattern}” · {path}"),
            },
            ToolCall::Write { path, content } => format!("{path} · {} 行", content.lines().count()),
            ToolCall::Edit { path, .. } => path.clone(),
            ToolCall::Command { command, .. } => command.clone(),
            ToolCall::Glob { path, pattern } => format!("{pattern} · {path}"),
            ToolCall::Checklist { items } => {
                format!("{}/{} 已完成", items.iter().filter(|i| i.status == "done").count(), items.len())
            }
            ToolCall::Finish { .. } => "结束本轮".to_string(),
            ToolCall::Task { description, .. } => description.clone(),
            ToolCall::ComputerUse { goal, dry_run, .. } => {
                let preview: String = goal.chars().take(42).collect();
                if *dry_run == Some(true) {
                    format!("桌面操控演练 · {preview}")
                } else {
                    format!("桌面操控 · {preview}")
                }
            }
            ToolCall::Assistant(call) => crate::engine::assistant::summary(call),
            ToolCall::Connected(call) => call.summary(),
        }
    }

    /// Full detail for the approval card: the diff or the script the user is agreeing to.
    pub fn detail(&self) -> Option<String> {
        match self {
            ToolCall::Write { content, .. } => Some(clip(content, 4000)),
            ToolCall::Edit { old, new, .. } => Some(format!(
                "{}\n{}",
                old.lines().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n"),
                new.lines().map(|l| format!("+ {l}")).collect::<Vec<_>>().join("\n")
            )),
            ToolCall::Command { cwd, .. } => cwd.as_ref().map(|c| format!("工作目录：{c}")),
            // The panel renders the checklist from this JSON.
            ToolCall::Checklist { items } => serde_json::to_string(items).ok(),
            ToolCall::Connected(call) => call.detail(),
            ToolCall::ComputerUse { goal, dry_run, max_steps } => Some(format!(
                "目标：{goal}\n模式：{}\n步数上限：{}",
                if *dry_run == Some(true) { "Dry-Run 观察预览（不注入键鼠）" } else { "实操执行（Esc+Esc 硬急停与隐私黑名单生效）" },
                max_steps.unwrap_or(12)
            )),
            _ => None,
        }
    }
}

/// The tools as OpenAI function definitions, declared on agent requests so models that call tools
/// natively get a proper channel for it. The same on every request of a run: it sits in the
/// cached prefix.
pub fn native_tool_schema(connected: &crate::engine::connectors::Toolset) -> Value {
    fn f(name: &str, desc: &str, props: Value, required: &[&str]) -> Value {
        serde_json::json!({
            "type": "function",
            "function": {
                "name": name,
                "description": desc,
                "parameters": { "type": "object", "properties": props, "required": required }
            }
        })
    }
    let s = |d: &str| serde_json::json!({ "type": "string", "description": d });
    let n = |d: &str| serde_json::json!({ "type": "integer", "description": d });
    let mut tools = vec![
        f("Read", "读取文本文件，带行号；PDF、Word、Excel、PPT 读出文字", serde_json::json!({ "path": s("文件路径"), "offset": n("起始行，从 1 开始"), "limit": n("行数，默认 250") }), &["path"]),
        f("List", "列出目录内容", serde_json::json!({ "path": s("目录，默认工作区") }), &[]),
        f("Glob", "按文件名模式找文件", serde_json::json!({ "pattern": s("如 **/*.log"), "path": s("起始目录") }), &["pattern"]),
        f("Search", "按正则（忽略大小写）查找文件内容", serde_json::json!({ "pattern": s("正则，如 foo|bar"), "path": s("目录或文件"), "glob": s("只搜匹配的文件，如 *.rs") }), &["pattern"]),
    ];
    tools.extend(crate::engine::assistant::schema(crate::engine::assistant::Surface::Agent));
    tools.extend([
        f("Checklist", "更新你这次任务的步骤清单，每次传完整清单", serde_json::json!({ "items": { "type": "array", "items": { "type": "object", "properties": { "content": s("步骤"), "status": s("pending / in_progress / done") }, "required": ["content", "status"] } } }), &["items"]),
        f("Task", "把独立调研交给只读子代理", serde_json::json!({ "description": s("简短标题"), "prompt": s("完整的调研要求") }), &["prompt"]),
        f(
            "ComputerUse",
            "临时调用桌面 GUI 操控内核操作内置浏览器以外的桌面软件/系统窗口（用完立即释放，不常驻）；只读模式下仅允许 dry_run=true 预览",
            serde_json::json!({
                "goal": s("需要完成的桌面操作子目标，清晰描述目标应用与动作"),
                "dry_run": { "type": "boolean", "description": "true 仅描框预演不注入键鼠；false 实际操控" },
                "max_steps": n("单次调用最多执行步数，默认 12，最多 25")
            }),
            &["goal"],
        ),
        f("Write", "新建文件或整体重写", serde_json::json!({ "path": s("文件路径"), "content": s("完整内容") }), &["path", "content"]),
        f("Edit", "把文件里的 old 原文替换成 new", serde_json::json!({ "path": s("文件路径"), "old": s("原文"), "new": s("新内容"), "replace_all": { "type": "boolean" } }), &["path", "old", "new"]),
        f("Command", "运行 PowerShell 命令", serde_json::json!({ "command": s("命令"), "cwd": s("工作目录"), "timeout": n("超时秒数，最多 600") }), &["command"]),
        f("Finish", "结束本轮并给用户最终汇报", serde_json::json!({ "summary": s("最终汇报"), "goal_met": { "type": "boolean" } }), &["summary"]),
    ]);
    tools.extend(connected.schema());
    Value::Array(tools)
}

/// Splits a reply into its prose (tool blocks removed) and the parsed calls of the built-in
/// tools. A block that is not valid JSON or names an unknown tool comes back as an error string
/// for the model.
pub fn parse_tool_blocks(text: &str) -> (String, Vec<Result<ToolCall, String>>) {
    parse_calls(text, &crate::engine::connectors::Toolset::default())
}

/// `parse_tool_blocks` for a run that also has the `connected` tools.
pub fn parse_calls(text: &str, connected: &crate::engine::connectors::Toolset) -> (String, Vec<Result<ToolCall, String>>) {
    let known: Vec<&str> = AGENT_TOOL_NAMES
        .iter()
        .chain(crate::engine::assistant::TOOL_NAMES.iter())
        .copied()
        .chain(connected.names())
        .collect();
    let (prose, calls) = split_tool_calls(text, &known);
    (prose, calls.into_iter().map(|c| c.and_then(|v| parse_call_value(&v, connected))).collect())
}

/// Converts a structured native function call directly into the normalized `{"tool": ...}` JSON
/// object without ever round-tripping through markdown ```tool text blocks.
pub fn native_call_to_value(call: &crate::llm::provider::NativeToolCall, known: &[&str]) -> Result<Value, String> {
    let raw = if call.arguments.trim().is_empty() { "{}" } else { call.arguments.trim() };
    let parsed: Value = serde_json::from_str(raw)
        .map_err(|e| format!("工具 {} 的原生参数不是合法 JSON（参数过长时可能被截断，请拆小再调用）：{e}", call.name))?;
    let map = parsed
        .as_object()
        .cloned()
        .ok_or_else(|| format!("工具 {} 的原生参数需要是 JSON 对象", call.name))?;
    let obj = call_object(&call.name, map);
    Ok(normalize_call(&obj, Some(known)).or_else(|| normalize_call(&obj, None)).unwrap_or(obj))
}

/// Parses structured native tool calls directly into `ToolCall`s, bypassing text-block parsing.
pub fn parse_native_calls(
    calls: &[crate::llm::provider::NativeToolCall],
    connected: &crate::engine::connectors::Toolset,
) -> Vec<Result<ToolCall, String>> {
    let known: Vec<&str> = AGENT_TOOL_NAMES
        .iter()
        .chain(crate::engine::assistant::TOOL_NAMES.iter())
        .copied()
        .chain(connected.names())
        .collect();
    calls
        .iter()
        .map(|c| native_call_to_value(c, &known).and_then(|v| parse_call_value(&v, connected)))
        .collect()
}

/// A call in the `{"tool": …, …args}` shape the parsers read. A connected tool keeps its
/// arguments apart, under `arguments`: one of them may itself be called `tool`.
pub fn call_object(name: &str, mut args: serde_json::Map<String, Value>) -> Value {
    if crate::engine::connectors::is_connected(name) {
        return serde_json::json!({ "tool": name, "arguments": args });
    }
    args.insert("tool".into(), Value::String(name.to_string()));
    Value::Object(args)
}

/// Splits a reply into its prose and the JSON object of each call, in the `{"tool": …, …args}`
/// shape. Every object inside a ```tool block is a call; outside the blocks only an object that
/// names one of `known` is (see `loose_calls`).
pub fn split_tool_calls(text: &str, known: &[&str]) -> (String, Vec<Result<Value, String>>) {
    let mut prose = String::new();
    let mut calls = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("```tool") {
        prose.push_str(&rest[..start]);
        let after = &rest[start + "```tool".len()..];
        let Some(end) = find_tool_fence_end(after) else {
            calls.push(Err("tool 代码块没有闭合".to_string()));
            rest = "";
            break;
        };
        let body = after[..end].trim();
        // Several calls packed into one block run one after another.
        match split_objects(body) {
            Some(objs) if objs.len() > 1 => calls.extend(objs.into_iter().map(|o| block_object(o, known))),
            _ => calls.push(block_object(body, known)),
        }
        rest = &after[end + 3..];
    }
    prose.push_str(rest);
    if calls.is_empty() {
        if let Some((lead, loose)) = loose_calls(text, known) {
            return (lead, loose);
        }
    }
    (prose.trim().to_string(), calls)
}

/// One object of a ```tool block in the `{"tool": …}` shape, its name spelled as in `known`.
fn block_object(json: &str, known: &[&str]) -> Result<Value, String> {
    let v: Value = serde_json::from_str(json)
        .map_err(|e| format!("tool 代码块不是合法 JSON（参数太长时会被截断，把内容拆成几次写）：{e}"))?;
    Ok(normalize_call(&v, Some(known)).or_else(|| normalize_call(&v, None)).unwrap_or(v))
}

/// Finds the closing ``` of a ```tool block without stopping on ``` inside JSON string literals.
fn find_tool_fence_end(after: &str) -> Option<usize> {
    let mut i = 0;
    let bytes = after.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if let Some(close) = matching_brace(after, i) {
                i = close + 1;
                continue;
            }
        }
        if after[i..].starts_with("```") {
            return Some(i);
        }
        i += after[i..].chars().next()?.len_utf8();
    }
    None
}

/// The agent's own tools; the assistant tools (`engine::assistant::TOOL_NAMES`) come on top.
const AGENT_TOOL_NAMES: [&str; 11] = [
    "Read", "List", "Search", "Glob", "Checklist", "Task", "ComputerUse", "Write", "Edit",
    "Command", "Finish",
];

/// Some models behind OpenAI-compatible gateways skip the ```tool convention and write their
/// native call format instead (`<|…|>Glob<|…|>{"name":"Glob","args":{…}}<|end…|>`, a ```json
/// block, or OpenAI-style `arguments` strings). Any JSON object that names a known tool is
/// taken as a call; the prose is what came before the first call.
fn loose_calls(text: &str, known: &[&str]) -> Option<(String, Vec<Result<Value, String>>)> {
    let mut calls = Vec::new();
    let mut first_start: Option<usize> = None;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'{' {
            i += 1;
            continue;
        }
        let Some(end) = matching_brace(text, i) else { break };
        let call = serde_json::from_str::<Value>(&text[i..=end]).ok().and_then(|v| normalize_call(&v, Some(known)));
        if let Some(call) = call {
            first_start.get_or_insert(i);
            calls.push(Ok(call));
            i = end + 1;
        } else {
            i += 1;
        }
    }
    let start = first_start?;
    // Cut the prose at the call or at the special token that introduces it, whichever is first.
    let cut = text[..start].find("<|").unwrap_or(start).min(text[..start].rfind("```").unwrap_or(start));
    Some((text[..cut].trim().to_string(), calls))
}

/// `{…}{…}` or one object per line: the top-level objects, when that is all the text holds.
fn split_objects(body: &str) -> Option<Vec<&str>> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(off) = body[i..].find(|c: char| !c.is_whitespace() && c != ',') {
        let start = i + off;
        if !body[start..].starts_with('{') {
            return None;
        }
        let end = matching_brace(body, start)?;
        out.push(&body[start..=end]);
        i = end + 1;
    }
    Some(out)
}

/// Index of the `}` closing the object that opens at `open`, skipping braces inside strings.
fn matching_brace(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    for (off, c) in text[open..].char_indices() {
        if in_str {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + off);
                }
            }
            _ => {}
        }
    }
    None
}

/// Where models put the arguments when they do not write them next to the name.
const ARGUMENT_KEYS: [&str; 4] = ["args", "arguments", "input", "parameters"];

/// `{"tool": …, …args}`, also with the arguments wrapped as `{"tool": …, "arguments": {…}}`, or
/// `{"name": <tool>, "args"|"arguments"|"input"|"parameters": {…}}`, rewritten to the shape
/// `call_object` makes. With `known`, only a call naming one of those tools counts, and its name
/// is spelled as listed.
fn normalize_call(v: &Value, known: Option<&[&str]>) -> Option<Value> {
    let obj = v.as_object()?;
    let canonical = |n: &str| -> Option<String> {
        match known {
            Some(list) => list.iter().find(|t| t.eq_ignore_ascii_case(n.trim())).map(|t| t.to_string()),
            None => Some(n.trim().to_string()),
        }
    };
    if let Some(name) = obj.get("tool").and_then(Value::as_str) {
        let name = canonical(name)?;
        let mut call = obj.clone();
        call.insert("tool".into(), Value::String(name.clone()));
        // A connected tool reads its own arguments, wrapped or not (`Toolset::parse`).
        if call.len() == 2 && !crate::engine::connectors::is_connected(&name) {
            if let Some(Value::Object(args)) = ARGUMENT_KEYS.iter().find_map(|k| call.get(*k)) {
                return Some(call_object(&name, args.clone()));
            }
        }
        return Some(Value::Object(call));
    }
    let name = canonical(obj.get("name").and_then(Value::as_str)?)?;
    let args = ARGUMENT_KEYS.iter().find_map(|k| obj.get(*k))?;
    let args = match args {
        Value::String(s) => serde_json::from_str::<Value>(s).ok()?,
        other => other.clone(),
    };
    Some(call_object(&name, args.as_object()?.clone()))
}

fn parse_call_value(v: &Value, connected: &crate::engine::connectors::Toolset) -> Result<ToolCall, String> {
    if let Some(call) = connected.parse(v) {
        return Ok(ToolCall::Connected(call));
    }
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let need = |k: &str| s(k).ok_or_else(|| format!("缺少参数 {k}"));
    let n = |k: &str, d: usize| v.get(k).and_then(Value::as_u64).map(|x| x as usize).unwrap_or(d);
    let name = s("tool");
    // The step list used to be called Todo; a Todo carrying `items` is still the step list.
    let checklist = name.as_deref() == Some("Checklist")
        || (name.as_deref().is_some_and(|t| t.eq_ignore_ascii_case("Todo")) && v.get("items").is_some_and(Value::is_array));
    if checklist {
        return parse_checklist(v);
    }
    if let Some(call) = crate::engine::assistant::parse(v) {
        let call = call?;
        if call.tool == "Agent" {
            return Err("你已经在 Agents 模式里了，直接用工具动手。".into());
        }
        return Ok(ToolCall::Assistant(call));
    }
    match name.as_deref() {
        Some("Read") => Ok(ToolCall::Read { path: need("path")?, offset: n("offset", 1).max(1), limit: n("limit", 250).min(2000) }),
        Some("List") => Ok(ToolCall::List { path: s("path").unwrap_or_else(|| ".".into()) }),
        Some("Search") => Ok(ToolCall::Search {
            path: s("path").unwrap_or_else(|| ".".into()),
            pattern: need("pattern")?,
            glob: s("glob").filter(|g| !g.trim().is_empty()),
        }),
        Some("Write") => Ok(ToolCall::Write { path: need("path")?, content: need("content")? }),
        Some("Edit") => Ok(ToolCall::Edit {
            path: need("path")?,
            old: need("old")?,
            new: need("new")?,
            all: v.get("replace_all").and_then(Value::as_bool).unwrap_or(false),
        }),
        Some("Command") => Ok(ToolCall::Command {
            command: need("command")?,
            cwd: s("cwd"),
            timeout: v.get("timeout").and_then(Value::as_u64).map(|t| t.clamp(1, MAX_COMMAND_TIMEOUT_SECS)),
        }),
        Some("Glob") => Ok(ToolCall::Glob { path: s("path").unwrap_or_else(|| ".".into()), pattern: need("pattern")? }),
        Some("Finish") => Ok(ToolCall::Finish {
            summary: s("summary").unwrap_or_default(),
            goal_met: v.get("goal_met").and_then(Value::as_bool),
        }),
        Some("Task") => Ok(ToolCall::Task {
            description: s("description").unwrap_or_else(|| "子代理调研".into()),
            prompt: need("prompt")?,
        }),
        Some("ComputerUse") => Ok(ToolCall::ComputerUse {
            goal: need("goal")?,
            dry_run: v.get("dry_run").and_then(Value::as_bool),
            max_steps: v.get("max_steps").and_then(Value::as_u64).map(|x| x as u32),
        }),
        Some(other) if crate::engine::connectors::is_connected(other) => Err(format!(
            "外部工具 {other} 现在用不了：它所在的服务没有接入或已停用，或者这个工具被关掉了。"
        )),
        Some(other) => Err(format!(
            "未知工具 {other}，可用：Read / List / Search / Glob / Agenda / Calendar / Todo / Remind / Memory / Knowledge / Life / Info / WebSearch / WebFetch / Checklist / Task / Write / Edit / Command / Finish"
        )),
        None => Err("缺少 tool 字段".to_string()),
    }
}

fn parse_checklist(v: &Value) -> Result<ToolCall, String> {
    let raw = v.get("items").and_then(Value::as_array).ok_or("缺少参数 items（数组）")?;
    let mut items = Vec::new();
    for it in raw {
        let content = it.get("content").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let status = match it.get("status").and_then(Value::as_str).unwrap_or("pending") {
            "in_progress" => "in_progress",
            "done" | "completed" => "done",
            "pending" => "pending",
            other => return Err(format!("未知状态 {other}，可用：pending / in_progress / done")),
        };
        if !content.is_empty() {
            items.push(TodoItem { content, status: status.into() });
        }
    }
    Ok(ToolCall::Checklist { items })
}

/// Lexically resolves `p` against the workspace (no filesystem access, so not-yet-created
/// files resolve too) and drops `.`/`..` so `D:\Work\Agent\..\Windows` is not "inside".
pub fn resolve_path(workspace: &Path, p: &str) -> PathBuf {
    let p = p.trim();
    // `~` / `~/x` is the user's home folder, as people (and models) write it.
    let home_rel = p.strip_prefix('~').filter(|r| r.is_empty() || r.starts_with(['/', '\\']));
    let joined = match home_rel {
        Some(rest) => dirs::home_dir().unwrap_or_default().join(rest.trim_start_matches(['/', '\\'])),
        None if Path::new(p).is_absolute() => PathBuf::from(p),
        None => workspace.join(p),
    };
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn is_inside(workspace: &Path, path: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let ws = norm(workspace);
    let target = norm(path);
    target == ws || target.starts_with(&format!("{ws}\\"))
}

impl ToolCall {
    pub fn in_workspace(&self, workspace: &Path) -> bool {
        match self {
            ToolCall::Command { cwd, .. } => {
                cwd.as_deref().map_or(true, |c| is_inside(workspace, &resolve_path(workspace, c)))
            }
            ToolCall::Read { path, .. }
            | ToolCall::List { path }
            | ToolCall::Search { path, .. }
            | ToolCall::Write { path, .. }
            | ToolCall::Edit { path, .. }
            | ToolCall::Glob { path, .. } => is_inside(workspace, &resolve_path(workspace, path)),
            ToolCall::Checklist { .. } | ToolCall::Finish { .. } | ToolCall::Task { .. } | ToolCall::ComputerUse { .. } => true,
            // The user's own data and outside services are outside any workspace, so Auto asks
            // before changing them.
            // The built-in browser is the agent's own workplace: Auto clicks there on its own.
            ToolCall::Assistant(c) if c.tool == "Browser" => true,
            ToolCall::Assistant(_) | ToolCall::Connected(_) => false,
        }
    }
}

/// Tool output kept per call. Every later step resends it, so it is kept modest; the model can
/// page through files with `offset` / `limit` when it needs more.
pub const MAX_OUTPUT_CHARS: usize = 10_000;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_COMMAND_TIMEOUT_SECS: u64 = 600;
const SKIP_DIRS: &[&str] = &["node_modules", "target", ".git", "dist", ".venv", "__pycache__"];

/// Full copies of oversized command and web output, so nothing is lost when the inline result is
/// shortened; the model reads or searches the file when it needs more.
fn spill_dir() -> Option<std::path::PathBuf> {
    Some(crate::storage::config::app_data_dir().join("spill"))
}
const SPILL_HEAD: usize = 6000;
const SPILL_TAIL: usize = 2000;
const SPILL_KEEP_DAYS: u64 = 3;

/// Keeps output within `MAX_OUTPUT_CHARS`: the head and the tail inline (errors and totals sit at
/// the end), the whole text in a spill file the model can `Read` / `Search`.
pub(crate) fn spill(s: &str) -> String {
    let n = s.chars().count();
    if n <= MAX_OUTPUT_CHARS {
        return s.to_string();
    }
    let saved = spill_dir().and_then(|dir| {
        std::fs::create_dir_all(&dir).ok()?;
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
        let path = dir.join(format!("output-{nanos}.txt"));
        std::fs::write(&path, s).ok()?;
        Some(path)
    });
    let Some(path) = saved else { return clip(s, MAX_OUTPUT_CHARS) };
    let head: String = s.chars().take(SPILL_HEAD).collect();
    let tail: String = s.chars().skip(n - SPILL_TAIL).collect();
    format!(
        "{head}\n…（中间省略 {} 字）…\n{tail}\n[完整输出共 {n} 字，已保存到 {}；需要时用 Read（offset/limit）或 Search 查看]",
        n - SPILL_HEAD - SPILL_TAIL,
        path.display()
    )
}

/// Startup sweep of the files Glimpse itself wrote: spilled output after a few days, pasted
/// screenshots after a week.
pub fn cleanup_spill_files() {
    let data = crate::storage::config::app_data_dir();
    for (dir, days) in [(data.join("spill"), SPILL_KEEP_DAYS), (data.join("pasted"), 7)] {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let max_age = Duration::from_secs(days * 24 * 3600);
        for e in entries.flatten() {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > max_age);
            let ours = e.file_name().to_string_lossy().starts_with("output-") || e.path().parent().is_some_and(|p| p.ends_with("pasted"));
            if old && ours {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max).collect();
    format!("{head}\n…（已截断，共 {} 字）", s.chars().count())
}

/// Typographic look-alikes models often swap in or out; each maps to one char, so positions in the
/// normalized text are positions in the original.
fn normalize_char(c: char) -> char {
    match c {
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => '\'',
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' => '"',
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
        '\u{00A0}' | '\u{2002}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => ' ',
        c => c,
    }
}

/// Char ranges (start, end) of non-overlapping occurrences of `needle` in `hay`.
fn find_chars(hay: &[char], needle: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if needle.is_empty() || needle.len() > hay.len() {
        return out;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if hay[i..i + needle.len()] == *needle {
            out.push((i, i + needle.len()));
            i += needle.len();
        } else {
            i += 1;
        }
    }
    out
}

/// Line-by-line match ignoring trailing whitespace and look-alike characters.
fn find_lines(view: &[char], old: &str) -> Vec<(usize, usize)> {
    let key = |s: &str| s.trim_end().chars().map(normalize_char).collect::<String>();
    let trailing_nl = old.ends_with('\n');
    let mut want: Vec<String> = old.split('\n').map(key).collect();
    if trailing_nl {
        want.pop();
    }
    // (start, end-of-content, end-including-newline) per line, in chars.
    let mut lines = Vec::new();
    let mut start = 0;
    for (i, c) in view.iter().enumerate() {
        if *c == '\n' {
            lines.push((start, i, i + 1));
            start = i + 1;
        }
    }
    if start < view.len() {
        lines.push((start, view.len(), view.len()));
    }
    let text = |a: usize, b: usize| view[a..b].iter().collect::<String>();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for i in 0..lines.len() {
        if i + want.len() > lines.len() || want.is_empty() {
            break;
        }
        let ok = (0..want.len()).all(|k| key(&text(lines[i + k].0, lines[i + k].1)) == want[k]);
        if ok && !out.last().is_some_and(|&(_, e)| e > lines[i].0) {
            let last = lines[i + want.len() - 1];
            out.push((lines[i].0, if trailing_nl { last.2 } else { last.1 }));
        }
    }
    out
}

fn strip_read_line_numbers(s: &str) -> Option<String> {
    let mut saw = false;
    let mut out = Vec::new();
    for line in s.split('\n') {
        if line.is_empty() {
            out.push("");
            continue;
        }
        let trimmed = line.trim_start_matches(' ');
        let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 || trimmed.as_bytes().get(digits) != Some(&b'\t') {
            return None;
        }
        saw = true;
        out.push(&trimmed[digits + 1..]);
    }
    saw.then(|| out.join("\n"))
}

/// Replaces the one occurrence of `old`. Tries an exact match, then one that ignores look-alike
/// quotes, dashes and spaces, then a line match that ignores trailing whitespace; line endings
/// (`\r\n` or `\n`) follow the file. A miss reports the closest lines so the next attempt can
/// succeed without reading the file again.
pub fn apply_edit(text: &str, old: &str, new: &str, all: bool) -> Result<String, String> {
    let crlf = text.contains("\r\n");
    let view: Vec<char> = text.replace("\r\n", "\n").chars().collect();
    let old = old.replace("\r\n", "\n");
    let new = new.replace("\r\n", "\n");
    let match_hits = |target: &str| {
        let chars: Vec<char> = target.chars().collect();
        let mut h = find_chars(&view, &chars);
        if h.is_empty() {
            let norm = |v: &[char]| v.iter().map(|&c| normalize_char(c)).collect::<Vec<_>>();
            h = find_chars(&norm(&view), &norm(&chars));
        }
        if h.is_empty() {
            h = find_lines(&view, target);
        }
        if h.is_empty() {
            h = find_lines_trimmed(&view, target);
        }
        h
    };
    let mut hits = match_hits(&old);
    let mut effective_new = new.clone();
    if hits.is_empty() {
        if let Some(stripped_old) = strip_read_line_numbers(&old) {
            let stripped_hits = match_hits(&stripped_old);
            if !stripped_hits.is_empty() {
                hits = stripped_hits;
                if let Some(stripped_new) = strip_read_line_numbers(&new) {
                    effective_new = stripped_new;
                }
            }
        }
    }
    match hits.len() {
        0 => Err(edit_miss_hint(&view.iter().collect::<String>(), &old, &new)),
        n if n > 1 && !all => {
            let line_of = |at: usize| view[..at].iter().filter(|&&c| c == '\n').count() + 1;
            let lines: Vec<String> = hits.iter().take(10).map(|&(a, _)| line_of(a).to_string()).collect();
            Err(format!(
                "old 内容出现了 {n} 次（第 {} 行）。带上更多上下文让它唯一；要全部替换就加 \"replace_all\": true。",
                lines.join("、")
            ))
        }
        _ => {
            let mut out = String::with_capacity(view.len() + effective_new.len());
            let mut at = 0;
            for &(a, b) in &hits {
                out.extend(&view[at..a]);
                out.push_str(&effective_new);
                at = b;
            }
            out.extend(&view[at..]);
            Ok(if crlf { out.replace('\n', "\r\n") } else { out })
        }
    }
}

/// Indentation-tolerant line match: matches when each line's trimmed text matches `target`
/// (with at least one non-empty line), returning the exact character span in `view`.
fn find_lines_trimmed(view: &[char], target: &str) -> Vec<(usize, usize)> {
    let want: Vec<&str> = target.split('\n').map(str::trim).collect();
    if want.is_empty() || want.iter().all(|l| l.is_empty()) {
        return Vec::new();
    }
    let text: String = view.iter().collect();
    let mut line_spans: Vec<(usize, usize, String)> = Vec::new();
    let mut char_pos = 0usize;
    for raw_line in text.split('\n') {
        let len = raw_line.chars().count();
        line_spans.push((char_pos, char_pos + len, raw_line.trim().to_string()));
        char_pos += len + 1;
    }
    let mut hits = Vec::new();
    let mut i = 0;
    while i + want.len() <= line_spans.len() {
        if (0..want.len()).all(|k| line_spans[i + k].2 == want[k]) {
            hits.push((line_spans[i].0, line_spans[i + want.len() - 1].1));
            i += want.len();
        } else {
            i += 1;
        }
    }
    hits
}

/// Explains a miss: the edit may already be applied, or these are the lines closest to `old`
/// (numbered like Read output).
fn edit_miss_hint(view: &str, old: &str, new: &str) -> String {
    const BASE: &str = "old 内容在文件里找不到";
    let squash = |s: &str| s.chars().map(normalize_char).filter(|c| !c.is_whitespace()).collect::<String>();
    if new.trim().chars().count() >= 20 && squash(view).contains(&squash(new)) {
        return format!("{BASE}，但 new 的内容已经在文件里了，这次修改可能已经生效；需要的话 Read 确认。");
    }
    let lines: Vec<&str> = view.split('\n').collect();
    let wanted: Vec<(usize, String)> = old
        .split('\n')
        .enumerate()
        .map(|(i, l)| (i, squash(l)))
        .filter(|(_, k)| k.chars().any(|c| c.is_alphanumeric()))
        .collect();
    // Each matching line votes for where `old` would start; at least half must agree.
    let mut votes: std::collections::HashMap<isize, usize> = std::collections::HashMap::new();
    for (idx, line) in lines.iter().enumerate() {
        let k = squash(line);
        for (off, w) in &wanted {
            if !k.is_empty() && &k == w {
                *votes.entry(idx as isize - *off as isize).or_default() += 1;
            }
        }
    }
    let Some((&start, &count)) = votes.iter().max_by_key(|(s, c)| (**c, -**s)) else {
        return format!("{BASE}，请先 Read 确认原文（含缩进）。");
    };
    if count * 2 < wanted.len().max(1) {
        return format!("{BASE}，请先 Read 确认原文（含缩进）。");
    }
    let from = start.max(0) as usize;
    let to = (from + old.split('\n').count()).min(lines.len()).min(from + 12);
    let shown: Vec<String> = (from..to).map(|i| format!("{:>6}\t{}", i + 1, lines[i].chars().take(200).collect::<String>())).collect();
    format!("{BASE}。文件里最接近的是这几行，按它们改写 old 再试：\n{}", shown.join("\n"))
}

fn read_text(path: &Path) -> Result<String, String> {
    crate::storage::knowledge::read_text(path)
        .and_then(|text| text.ok_or_else(|| "这是二进制文件，不是文本".into()))
        .map_err(|e| format!("读取 {} 失败：{e}", path.display()))
}

/// Runs the call. `Err` is a tool failure reported back to the model, not an app error.
pub fn execute(call: &ToolCall, workspace: &Path) -> Result<String, String> {
    match call {
        ToolCall::Read { path, offset, limit } => {
            let p = resolve_path(workspace, path);
            let text = read_text(&p)?;
            let total = text.lines().count();
            let body = text
                .lines()
                .enumerate()
                .skip(offset - 1)
                .take(*limit)
                .map(|(i, l)| format!("{:>5}\t{l}", i + 1))
                .collect::<Vec<_>>()
                .join("\n");
            let shown_end = (offset - 1 + limit).min(total);
            Ok(clip(&format!("{}（第 {offset}–{shown_end} 行，共 {total} 行）\n{body}", p.display()), MAX_OUTPUT_CHARS))
        }
        ToolCall::List { path } => {
            let p = resolve_path(workspace, path);
            let mut entries: Vec<String> = std::fs::read_dir(&p)
                .map_err(|e| format!("列出 {} 失败：{e}", p.display()))?
                .filter_map(Result::ok)
                .map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    match e.metadata() {
                        Ok(m) if m.is_dir() => format!("{name}\\"),
                        Ok(m) => format!("{name}  ({} B)", m.len()),
                        Err(_) => name,
                    }
                })
                .collect();
            entries.sort();
            let total = entries.len();
            entries.truncate(300);
            Ok(format!("{}（{total} 项）\n{}", p.display(), entries.join("\n")))
        }
        ToolCall::Search { path, pattern, glob } => {
            const MAX_HITS: usize = 100;
            let re = search_regex(pattern);
            let root = resolve_path(workspace, path);
            if root.is_file() {
                let text = read_text(&root)?;
                let lines = search_text(&text, &re, MAX_HITS);
                return Ok(if lines.is_empty() {
                    format!("{} 里没有找到“{pattern}”", root.display())
                } else {
                    format!("{}（{} 处匹配）\n{}", root.display(), lines.len(), lines.join("\n"))
                });
            }
            let pats = glob.as_deref().map(|g| expand_braces(&g.replace('\\', "/")));
            // A bare `*.rs` matches the file name in any folder, as with ripgrep's --glob.
            let wanted = |rel: &str| {
                pats.as_ref().is_none_or(|ps| {
                    let name = rel.rsplit('/').next().unwrap_or(rel);
                    ps.iter().any(|p| if p.contains('/') { glob_match(p, rel) } else { glob_match(p, name) })
                })
            };
            let mut out = Vec::new();
            let (mut hits, mut files) = (0usize, 0usize);
            for (rel, _) in walk_files(&root, 20_000).into_iter().filter(|(rel, _)| wanted(rel)) {
                if hits >= MAX_HITS || files >= 5000 {
                    break;
                }
                let p = root.join(&rel);
                if std::fs::metadata(&p).map_or(true, |m| m.len() > 1_000_000) {
                    continue;
                }
                files += 1;
                let Ok(text) = std::fs::read_to_string(&p) else { continue };
                let lines = search_text(&text, &re, MAX_HITS - hits);
                if !lines.is_empty() {
                    hits += lines.len();
                    out.push(rel);
                    out.extend(lines);
                }
            }
            if hits == 0 {
                Ok(format!("在 {} 下没有找到“{pattern}”", root.display()))
            } else {
                Ok(format!(
                    "{}（{hits} 处匹配{}，路径相对于此目录）\n{}",
                    root.display(),
                    if hits >= MAX_HITS { "，已达上限" } else { "" },
                    out.join("\n")
                ))
            }
        }
        ToolCall::Write { path, content } => {
            let p = resolve_path(workspace, path);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
            }
            let existed = p.exists();
            std::fs::write(&p, content).map_err(|e| format!("写入 {} 失败：{e}", p.display()))?;
            Ok(format!("{}{}（{} 行）", if existed { "已覆盖 " } else { "已创建 " }, p.display(), content.lines().count()))
        }
        ToolCall::Edit { path, old, new, all } => {
            let p = resolve_path(workspace, path);
            let text = std::fs::read_to_string(&p).map_err(|e| format!("读取 {} 失败：{e}", p.display()))?;
            let updated = apply_edit(&text, old, new, *all)?;
            std::fs::write(&p, updated).map_err(|e| format!("写入失败：{e}"))?;
            Ok(format!("已修改 {}", p.display()))
        }
        ToolCall::Command { command, cwd, timeout } => run_command(
            command,
            &cwd.as_deref().map_or_else(|| workspace.to_path_buf(), |c| resolve_path(workspace, c)),
            timeout.map_or(COMMAND_TIMEOUT, Duration::from_secs),
        ),
        ToolCall::Glob { path, pattern } => {
            let root = resolve_path(workspace, path);
            let pats = expand_braces(&pattern.replace('\\', "/"));
            let mut hits: Vec<(std::time::SystemTime, String)> = walk_files(&root, 20_000)
                .into_iter()
                .filter(|(rel, _)| pats.iter().any(|p| glob_match(p, rel)))
                .map(|(rel, m)| (m, rel))
                .collect();
            if hits.is_empty() {
                return Ok(format!("在 {} 下没有匹配 {pattern} 的文件", root.display()));
            }
            // Newest first: recently touched files are usually the relevant ones.
            hits.sort_by(|a, b| b.0.cmp(&a.0));
            let total = hits.len();
            let list: Vec<String> = hits.into_iter().take(200).map(|(_, r)| r).collect();
            Ok(format!(
                "{}（{total} 个文件{}，按修改时间从新到旧）\n{}",
                root.display(),
                if total > 200 { "，只列前 200 个" } else { "" },
                list.join("\n")
            ))
        }
        ToolCall::Checklist { items } => Ok(format!(
            "步骤清单已更新：{}",
            items
                .iter()
                .map(|i| format!(
                    "{}{}",
                    match i.status.as_str() {
                        "done" => "[x] ",
                        "in_progress" => "[>] ",
                        _ => "[ ] ",
                    },
                    i.content
                ))
                .collect::<Vec<_>>()
                .join("；")
        )),
        ToolCall::Finish { .. } => unreachable!("Finish ends the loop in agent::run_loop and never executes"),
        ToolCall::ComputerUse { .. } => Err("ComputerUse 需通过异步代理运行时执行".into()),
        ToolCall::Task { .. } => unreachable!("Task runs a subagent in agent::run_subagent"),
        ToolCall::Assistant(_) | ToolCall::Connected(_) => {
            unreachable!("assistant and connected tools run on the async path in agent::run_tool")
        }
    }
}

/// Matching lines of `text` as `  12: line`.
fn search_text(text: &str, re: &regex::Regex, max: usize) -> Vec<String> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| re.is_match(l))
        .take(max)
        .map(|(i, l)| format!("  {}: {}", i + 1, l.trim().chars().take(200).collect::<String>()))
        .collect()
}

/// The pattern as a case-insensitive regex (`foo|bar`, `fn\s+main`), as in ripgrep; text that
/// is not a valid regex is matched literally.
pub fn search_regex(pattern: &str) -> regex::Regex {
    regex::RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .or_else(|_| regex::RegexBuilder::new(&regex::escape(pattern)).case_insensitive(true).build())
        .expect("an escaped pattern is always a valid regex")
}

/// Files under `root` as `(relative path with '/', mtime)`, skipping build and VCS folders.
pub fn walk_files(root: &Path, cap: usize) -> Vec<(String, std::time::SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.filter_map(Result::ok) {
            let Ok(meta) = e.metadata() else { continue };
            let p = e.path();
            if meta.is_dir() {
                if !SKIP_DIRS.contains(&e.file_name().to_string_lossy().as_ref()) {
                    stack.push(p);
                }
                continue;
            }
            let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            out.push((rel, meta.modified().unwrap_or(std::time::UNIX_EPOCH)));
            if out.len() >= cap {
                return out;
            }
        }
    }
    out
}

/// `src/{a,b}/*.ts` → `src/a/*.ts`, `src/b/*.ts` (groups expanded recursively).
fn expand_braces(p: &str) -> Vec<String> {
    let (Some(open), Some(close)) = (p.find('{'), p.find('}')) else { return vec![p.to_string()] };
    if close < open {
        return vec![p.to_string()];
    }
    p[open + 1..close]
        .split(',')
        .flat_map(|alt| expand_braces(&format!("{}{alt}{}", &p[..open], &p[close + 1..])))
        .collect()
}

/// Case-insensitive glob over '/'-separated paths: `**` spans folders, `*` and `?` stay within one.
pub fn glob_match(pattern: &str, path: &str) -> bool {
    let pat: Vec<String> =
        pattern.trim_start_matches("./").split('/').filter(|s| !s.is_empty()).map(str::to_lowercase).collect();
    let segs: Vec<String> = path.split('/').map(str::to_lowercase).collect();
    match_segs(&pat, &segs)
}

fn match_segs(pat: &[String], segs: &[String]) -> bool {
    match pat.first() {
        None => segs.is_empty(),
        Some(p) if p == "**" => (0..=segs.len()).any(|i| match_segs(&pat[1..], &segs[i..])),
        Some(p) => {
            !segs.is_empty() && wildcard(p.as_bytes(), segs[0].as_bytes()) && match_segs(&pat[1..], &segs[1..])
        }
    }
}

fn wildcard(p: &[u8], s: &[u8]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some(b'*') => (0..=s.len()).any(|i| wildcard(&p[1..], &s[i..])),
        // `?` matches one whole UTF-8 character, not one byte.
        Some(b'?') => {
            let Some(&c) = s.first() else { return false };
            let w = if c < 0x80 { 1 } else if c >= 0xF0 { 4 } else if c >= 0xE0 { 3 } else { 2 };
            s.len() >= w && wildcard(&p[1..], &s[w..])
        }
        Some(&c) => s.first() == Some(&c) && wildcard(&p[1..], &s[1..]),
    }
}

const FETCH_MAX_BYTES: usize = 3_000_000;

/// HTTP client for web pages. Glimpse usually starts from Explorer or at login, where the
/// `HTTPS_PROXY` variables a terminal might set are absent, so the Windows system proxy
/// (Settings → Network → Proxy, what Clash and similar tools switch on) is applied too.
pub fn fetch_client() -> reqwest::Client {
    proxied_client(std::time::Duration::from_secs(20))
}

/// A client with the same proxy handling as `fetch_client` and the given total timeout.
pub fn proxied_client(timeout: std::time::Duration) -> reqwest::Client {
    let mut builder = reqwest::Client::builder().timeout(timeout);
    let env_proxy = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY"]
        .iter()
        .any(|k| std::env::var(k).is_ok_and(|v| !v.trim().is_empty()));
    if !env_proxy {
        if let Some(server) = windows_system_proxy() {
            let url = if server.contains("://") { server } else { format!("http://{server}") };
            if let Ok(proxy) = reqwest::Proxy::all(&url) {
                builder = builder.proxy(proxy.no_proxy(reqwest::NoProxy::from_string("localhost,127.0.0.1,::1")));
            }
        }
    }
    builder.build().unwrap_or_default()
}

/// `ProxyServer` from the current user's Internet Settings when `ProxyEnable` is on.
/// Per-protocol lists (`http=a:1;https=b:2`) resolve to the https entry.
fn windows_system_proxy() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::core::w;
        use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
        let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
        let mut enabled: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let ok = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, key, w!("ProxyEnable"), RRF_RT_REG_DWORD, None, Some(&mut enabled as *mut u32 as *mut _), Some(&mut size))
        };
        if ok.is_err() || enabled == 0 {
            return None;
        }
        let mut buf = [0u16; 512];
        let mut size = (buf.len() * 2) as u32;
        let ok = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, key, w!("ProxyServer"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size))
        };
        if ok.is_err() {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let raw = String::from_utf16_lossy(&buf[..len]);
        let server = match raw.split(';').find_map(|p| p.trim().strip_prefix("https=")) {
            Some(s) => s.to_string(),
            None => raw.split(';').next().unwrap_or("").trim().trim_start_matches("http=").to_string(),
        };
        (!server.is_empty()).then_some(server)
    }
    #[cfg(not(windows))]
    None
}

/// http(s) links in a message, in order, without trailing punctuation.
pub fn extract_urls(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || "<>「」『』（）()\"'，。".contains(c)) {
        let Some(start) = word.find("http://").or_else(|| word.find("https://")) else { continue };
        let url = word[start..].trim_end_matches(['.', ',', ';', ':', '!', '?', '、', '；', '：', '！', '？', ')', ']']);
        if url.len() > 10 && !out.iter().any(|u| u == url) {
            out.push(url.to_string());
        }
    }
    out
}

/// Normal chat reads the links the user pastes: their text is appended to the user's latest
/// turn so the model answers from the page instead of guessing.
pub async fn attach_linked_pages(messages: &mut [crate::llm::provider::ChatMessageInput]) {
    let Some(last) = messages.iter_mut().rev().find(|m| m.role == "user") else { return };
    let urls: Vec<String> = extract_urls(&last.content).into_iter().take(2).collect();
    if urls.is_empty() {
        return;
    }
    let client = fetch_client();
    for url in urls {
        let block = match web_fetch(&client, &url).await {
            Ok(text) => format!("\n\n[已读取链接 {url} 的内容]\n{}", clip(&text, 8000)),
            Err(e) => format!("\n\n[链接 {url} 读取失败：{}]", clip(&e, 300)),
        };
        last.content.push_str(&block);
    }
}

#[derive(Debug, Clone)]
pub struct WebSearchHit {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

fn url_encode_query(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

fn url_decode(s: &str) -> String {
    let mut bytes = Vec::with_capacity(s.len());
    let raw = s.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            if let Ok(hex) = std::str::from_utf8(&raw[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    bytes.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        bytes.push(if raw[i] == b'+' { b' ' } else { raw[i] });
        i += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn strip_inline_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode_entities(&out).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn unwrap_ddg_url(raw: &str) -> String {
    let clean = decode_entities(raw);
    if let Some(pos) = clean.find("uddg=") {
        let rest = &clean[pos + 5..];
        let end = rest.find('&').unwrap_or(rest.len());
        return url_decode(&rest[..end]);
    }
    if clean.starts_with("//") {
        return format!("https:{clean}");
    }
    clean
}

pub fn parse_ddg_hits(html: &str, max: usize) -> Vec<WebSearchHit> {
    let Ok(anchor_re) = regex::Regex::new(r#"(?is)<a[^>]*class="[^"]*result__a[^"]*"[^>]*href="([^"]+)"[^>]*>([\s\S]*?)</a>"#) else {
        return Vec::new();
    };
    let Ok(snip_re) = regex::Regex::new(r#"(?is)class="[^"]*result__snippet[^"]*"[^>]*>([\s\S]*?)</(?:a|div|span)>"#) else {
        return Vec::new();
    };
    // Split by DDG result blocks so snippets always stay paired with their own anchor and ads are filtered.
    let blocks: Vec<&str> = html.split("result__body").skip(1).collect();
    let mut hits = Vec::new();
    if !blocks.is_empty() {
        for block in blocks {
            let Some(cap) = anchor_re.captures(block) else { continue };
            let url = unwrap_ddg_url(&cap[1]);
            let title = strip_inline_html(&cap[2]);
            if !url.starts_with("http") || title.is_empty() || url.contains("duckduckgo.com/y.js") || url.contains("ad_provider") {
                continue;
            }
            let snippet = snip_re
                .captures(block)
                .map(|c| strip_inline_html(&c[1]))
                .unwrap_or_default();
            hits.push(WebSearchHit { title, url, snippet });
            if hits.len() >= max {
                break;
            }
        }
        return hits;
    }
    let snippets: Vec<String> = snip_re.captures_iter(html).map(|c| strip_inline_html(&c[1])).collect();
    for (idx, cap) in anchor_re.captures_iter(html).enumerate() {
        let url = unwrap_ddg_url(&cap[1]);
        let title = strip_inline_html(&cap[2]);
        if !url.starts_with("http") || title.is_empty() || url.contains("duckduckgo.com/y.js") {
            continue;
        }
        hits.push(WebSearchHit {
            title,
            url,
            snippet: snippets.get(idx).cloned().unwrap_or_default(),
        });
        if hits.len() >= max {
            break;
        }
    }
    hits
}

pub fn parse_bing_rss_hits(xml: &str, max: usize) -> Vec<WebSearchHit> {
    let Ok(item_re) = regex::Regex::new(r#"(?is)<item>([\s\S]*?)</item>"#) else {
        return Vec::new();
    };
    let tag_val = |block: &str, tag: &str| -> String {
        let pat = format!(r#"(?is)<{tag}>(?:<!\[CDATA\[([\s\S]*?)\]\]>|([\s\S]*?))</{tag}>"#);
        let Ok(re) = regex::Regex::new(&pat) else { return String::new() };
        re.captures(block)
            .and_then(|c| c.get(1).or_else(|| c.get(2)).map(|m| strip_inline_html(m.as_str())))
            .unwrap_or_default()
    };
    let mut hits = Vec::new();
    for cap in item_re.captures_iter(xml) {
        let block = &cap[1];
        let title = tag_val(block, "title");
        let url = tag_val(block, "link");
        let snippet = tag_val(block, "description");
        if url.starts_with("http") && !title.is_empty() {
            hits.push(WebSearchHit { title, url, snippet });
            if hits.len() >= max {
                break;
            }
        }
    }
    hits
}

pub async fn web_search(client: &reqwest::Client, query: &str) -> Result<Vec<WebSearchHit>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("搜索关键词不能为空".into());
    }
    let encoded = url_encode_query(q);
    // Prefer Bing RSS first for cleaner, region-accurate results and zero CAPTCHA/ad noise.
    if let Ok(rss_resp) = client
        .get(format!("https://www.bing.com/search?format=rss&q={encoded}"))
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36")
        .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
        .send()
        .await
    {
        if rss_resp.status().is_success() {
            if let Ok(rss) = rss_resp.text().await {
                let hits = parse_bing_rss_hits(&rss, 6);
                if !hits.is_empty() {
                    return Ok(hits);
                }
            }
        }
    }
    let resp = client
        .get(format!("https://html.duckduckgo.com/html/?q={encoded}"))
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36")
        .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
        .send()
        .await
        .map_err(|e| format!("联网搜索请求失败：{e}"))?;
    let body = resp.text().await.map_err(|e| format!("读取搜索结果失败：{e}"))?;
    let hits = parse_ddg_hits(&body, 6);
    if hits.is_empty() {
        return Err(format!("没有找到与「{q}」相关的网页结果"));
    }
    Ok(hits)
}

pub fn format_search_hits(query: &str, hits: &[WebSearchHit]) -> String {
    let mut out = format!("联网搜索「{query}」结果（共 {} 条）：", hits.len());
    for (i, h) in hits.iter().enumerate() {
        out.push_str(&format!("\n{}. {}\n   URL: {}", i + 1, h.title, h.url));
        if !h.snippet.is_empty() {
            out.push_str(&format!("\n   摘要: {}", h.snippet));
        }
    }
    out
}

/// Downloads a page and returns its readable text; HTML is stripped to plain text.
pub async fn web_fetch(client: &reqwest::Client, url: &str) -> Result<String, String> {
    use futures_util::StreamExt;
    let resp = client
        .get(url)
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Glimpse")
        .header("Accept", "text/html,text/plain,application/json;q=0.9,*/*;q=0.5")
        .send()
        .await
        .map_err(|e| format!("请求失败：{e}"))?;
    let status = resp.status();
    let final_url = resp.url().to_string();
    let ctype = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    if !(ctype.is_empty() || ctype.contains("text") || ctype.contains("json") || ctype.contains("xml")) {
        return Err(format!("{final_url} 返回的是 {ctype}，不是文本内容"));
    }
    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        body.extend_from_slice(&chunk.map_err(|e| format!("读取失败：{e}"))?);
        if body.len() > FETCH_MAX_BYTES {
            break;
        }
    }
    let raw = String::from_utf8_lossy(&body);
    let text =
        if ctype.contains("html") || raw.trim_start().starts_with('<') { html_to_text(&raw) } else { raw.to_string() };
    let head = format!("{final_url} · HTTP {}", status.as_u16());
    if !status.is_success() {
        return Err(format!("{head}\n{}", clip(&text, 2000)));
    }
    Ok(spill(&format!("{head}\n\n{}", text.trim())))
}

/// Minimal readable-text extraction: drops scripts/styles/comments, keeps block breaks and
/// decodes common entities. Not a full HTML parser; good enough for docs and articles.
pub fn html_to_text(html: &str) -> String {
    // ASCII lowercasing keeps byte offsets identical to `html`.
    let lower = html.to_ascii_lowercase();
    let mut out = String::new();
    let mut title = None;
    let mut i = 0;
    while i < html.len() {
        if html.as_bytes()[i] != b'<' {
            let next = lower[i..].find('<').map_or(html.len(), |n| i + n);
            out.push_str(&html[i..next]);
            i = next;
            continue;
        }
        if lower[i..].starts_with("<!--") {
            i = lower[i..].find("-->").map_or(html.len(), |n| i + n + 3);
            continue;
        }
        let end = lower[i..].find('>').map_or(html.len(), |n| i + n + 1);
        let tag = &lower[i + 1..(end - 1).max(i + 1)];
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        if !closing && matches!(name.as_str(), "script" | "style" | "noscript" | "svg" | "template" | "title" | "textarea" | "iframe") {
            let stop = lower[end..].find(&format!("</{name}")).map_or(html.len(), |n| end + n);
            if name == "title" {
                title = Some(html[end..stop].trim().to_string());
            }
            i = lower[stop..].find('>').map_or(html.len(), |n| stop + n + 1);
            continue;
        }
        match name.as_str() {
            "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "section" | "article"
            | "pre" | "table" | "ul" | "ol" | "header" | "footer" => out.push('\n'),
            "td" | "th" => out.push('\t'),
            _ => {}
        }
        if name == "li" && !closing {
            out.push_str("- ");
        }
        i = end;
    }
    let decoded = decode_entities(&out);
    let mut lines: Vec<String> = Vec::new();
    for l in decoded.lines() {
        let l = l.split_whitespace().collect::<Vec<_>>().join(" ");
        if l.is_empty() && lines.last().is_none_or(|p| p.is_empty()) {
            continue;
        }
        lines.push(l);
    }
    let body = lines.join("\n");
    match title.filter(|t| !t.is_empty()) {
        Some(t) => format!("# {}\n\n{body}", decode_entities(&t)),
        None => body,
    }
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let window = tail.char_indices().take_while(|(i, _)| *i < 12).last().map_or(0, |(i, c)| i + c.len_utf8());
        let decoded = tail[..window].find(';').and_then(|n| {
            let ent = &tail[1..n];
            let ch = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            ch.map(|c| (c, n + 1))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &tail[len..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn run_command(command: &str, cwd: &Path, timeout: Duration) -> Result<String, String> {
    if !cwd.is_dir() {
        return Err(format!("工作目录 {} 不存在，换一个已有的目录作为 cwd", cwd.display()));
    }
    // Windows PowerShell ships with Windows; PowerShell 7 covers systems where it was removed.
    let mut last_err = None;
    for program in ["powershell.exe", "pwsh.exe"] {
        match spawn_shell(program, command, cwd) {
            Ok(child) => return wait_command(child, timeout),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => last_err = Some(e),
            Err(e) => return Err(format!("启动 PowerShell 失败：{e}")),
        }
    }
    Err(format!("没有找到 PowerShell（powershell.exe 或 pwsh.exe）：{}", last_err.map(|e| e.to_string()).unwrap_or_default()))
}

fn spawn_shell(program: &str, command: &str, cwd: &Path) -> std::io::Result<std::process::Child> {
    use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
    // Without these, Windows PowerShell 5.1 prints in the console code page and reads
    // BOM-less UTF-8 files (what Write produces) as GBK, so Chinese turns to mojibake.
    // Pass via -EncodedCommand (UTF-16LE Base64) so quotes, `$`, newlines and backslashes
    // in the command never collide with Windows command-line escaping.
    let script = format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $PSDefaultParameterValues['*:Encoding']='utf8'; $ErrorActionPreference='Continue'; {command}"
    );
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let encoded = B64.encode(utf16);
    let mut proc = Proc::new(program);
    proc.args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        proc.creation_flags(CREATE_NO_WINDOW);
    }
    proc.spawn()
}

fn wait_command(mut child: std::process::Child, timeout: Duration) -> Result<String, String> {
    let mut out_pipe = child.stdout.take().expect("stdout piped");
    let mut err_pipe = child.stderr.take().expect("stderr piped");
    let out_t = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out_pipe.read_to_end(&mut b);
        b
    });
    let err_t = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = err_pipe.read_to_end(&mut b);
        b
    });

    let started = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break Some(s);
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    let stdout = String::from_utf8_lossy(&out_t.join().unwrap_or_default()).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&err_t.join().unwrap_or_default()).replace("\r\n", "\n");
    let mut report = String::new();
    if !stdout.trim().is_empty() {
        report.push_str(stdout.trim_end());
    }
    if !stderr.trim().is_empty() {
        report.push_str(&format!("\n[stderr]\n{}", stderr.trim_end()));
    }
    let report = spill(report.trim());
    match status {
        None => Err(format!(
            "命令超过 {} 秒被终止（需要更久可以设置 timeout，最多 {MAX_COMMAND_TIMEOUT_SECS} 秒）\n{report}",
            timeout.as_secs()
        )),
        Some(s) if s.success() => Ok(if report.is_empty() { "（命令执行成功，无输出）".to_string() } else { report }),
        Some(s) => Err(format!("退出码 {}\n{report}", s.code().unwrap_or(-1))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_matrix_matches_modes() {
        use AgentMode::*;
        use Decision::*;
        use ToolClass::*;
        for m in [Plan, ReadOnly, Default, Auto, Turbo] {
            assert_eq!(decide(m, Read, false), Allow);
        }
        assert_eq!(decide(Plan, Edit, true), Ask);
        assert_eq!(decide(ReadOnly, Command, true), Deny);
        assert_eq!(decide(Default, Edit, true), Ask);
        assert_eq!(decide(Auto, Edit, true), Allow);
        assert_eq!(decide(Auto, Command, false), Ask);
        assert_eq!(decide(Turbo, Command, false), Allow);
    }

    #[test]
    fn workspace_check_resists_parent_escape() {
        let ws = Path::new(r"D:\Work\Agent");
        assert!(is_inside(ws, &resolve_path(ws, "notes\\a.md")));
        assert!(is_inside(ws, &resolve_path(ws, r"d:\work\agent\x.txt")));
        assert!(!is_inside(ws, &resolve_path(ws, r"..\Windows\x")));
        assert!(!is_inside(ws, &resolve_path(ws, r"D:\Work\Agent2\x")));
        let home = dirs::home_dir().unwrap();
        assert_eq!(resolve_path(ws, "~/a.txt"), home.join("a.txt"));
        assert_eq!(resolve_path(ws, "~"), home);
        assert!(is_inside(ws, &resolve_path(ws, "~x")), "only a bare ~ or ~/ means home");
        let cmd = ToolCall::Command { command: "dir".into(), cwd: Some(r"C:\".into()), timeout: None };
        assert!(!cmd.in_workspace(ws));
        assert!(ToolCall::Command { command: "dir".into(), cwd: None, timeout: None }.in_workspace(ws));
    }

    #[test]
    fn parses_tool_blocks_and_keeps_prose() {
        let reply = "先看看文件。\n```tool\n{\"tool\":\"Read\",\"path\":\"a.txt\"}\n```\n然后改。\n```tool\n{\"tool\":\"Nope\"}\n```";
        let (prose, calls) = parse_tool_blocks(reply);
        assert_eq!(prose, "先看看文件。\n\n然后改。");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].as_ref().unwrap().name(), "Read");
        assert!(calls[1].is_err());
        assert!(parse_tool_blocks("没有工具").1.is_empty());
    }

    #[test]
    fn finish_carries_the_final_report() {
        let (prose, calls) = parse_tool_blocks("都改好了。
```tool
{\"tool\":\"Finish\",\"summary\":\"已修复配置并验证启动正常\"}
```");
        assert_eq!(prose, "都改好了。");
        assert_eq!(calls[0].as_ref().unwrap(), &ToolCall::Finish { summary: "已修复配置并验证启动正常".into(), goal_met: None });
        let (_, task) = parse_tool_blocks("```tool\n{\"tool\":\"Task\",\"description\":\"查日志\",\"prompt\":\"找出报错原因\"}\n```");
        assert_eq!(task[0].as_ref().unwrap().summary(), "查日志");
        assert_eq!(calls[0].as_ref().unwrap().class(), ToolClass::Read);
    }

    #[test]
    fn accepts_native_call_formats() {
        let native = "我先看看工作区里有哪些 md 文件。\n\n<|message_model|>Glob<|content_invoke_tool_json|>{\"name\":\"Glob\",\"args\":{\"pattern\":\"**/*.md\"}}<|end_message|>";
        let (prose, calls) = parse_tool_blocks(native);
        assert_eq!(prose, "我先看看工作区里有哪些 md 文件。");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].as_ref().unwrap(), &ToolCall::Glob { path: ".".into(), pattern: "**/*.md".into() });

        let openai = "{\"name\":\"read\",\"arguments\":\"{\\\"path\\\":\\\"a.txt\\\"}\"}";
        assert_eq!(parse_tool_blocks(openai).1[0].as_ref().unwrap().name(), "Read");

        let json_block = "好的\n```json\n{\"tool\":\"List\",\"path\":\"src\"}\n```";
        let (prose, calls) = parse_tool_blocks(json_block);
        assert_eq!((prose.as_str(), calls.len()), ("好的", 1));

        // Ordinary JSON in an answer is left alone.
        assert!(parse_tool_blocks("配置示例：{\"name\":\"glimpse\",\"version\":1}").1.is_empty());
    }

    #[test]
    fn glob_matches_like_shell() {
        assert!(glob_match("**/*.ts", "src/a/b.ts"));
        assert!(glob_match("**/*.ts", "b.ts"));
        assert!(!glob_match("*.ts", "src/b.ts"));
        assert!(glob_match("src/*.TS", "src/b.ts"));
        assert!(glob_match("笔记?.md", "笔记1.md"));
        assert_eq!(expand_braces("src/{a,b}/*.{ts,tsx}").len(), 4);
        assert!(expand_braces("**/*.{md,txt}").iter().any(|p| glob_match(p, "x/y.txt")));
    }

    #[test]
    fn html_to_text_keeps_readable_parts() {
        let html = "<html><head><title>Doc &amp; Co</title><style>p{color:red}</style></head><body><script>x()</script><h1>标题</h1><p>第一段&nbsp;文字 &lt;b&gt; &#20013;</p><!-- c --><ul><li>一</li><li>二</li></ul>&乱码</body></html>";
        let t = html_to_text(html);
        assert!(t.starts_with("# Doc & Co"), "{t}");
        assert!(t.contains("标题") && t.contains("第一段 文字 <b> 中") && t.contains("- 一") && t.contains("&乱码"), "{t}");
        assert!(!t.contains("x()") && !t.contains("color"), "{t}");
        // Pages park CSS and templates in hidden textareas (Baidu does).
        let hidden = "<title>百度</title><textarea style=\"display:none\"><style data-for=\"x\">a{b:c}</style></textarea><p>正文</p>";
        assert_eq!(html_to_text(hidden), "# 百度

正文");
    }

    #[test]
    fn parses_todo_and_rejects_bad_url() {
        let (_, calls) = parse_tool_blocks(
            "```tool\n{\"tool\":\"Todo\",\"items\":[{\"content\":\"读代码\",\"status\":\"completed\"},{\"content\":\"改\",\"status\":\"in_progress\"}]}\n```",
        );
        let call = calls[0].as_ref().unwrap();
        assert_eq!(call.summary(), "1/2 已完成");
        assert_eq!(call.class(), ToolClass::Read);
        let (_, bad) = parse_tool_blocks("```tool\n{\"tool\":\"WebFetch\",\"url\":\"file:///C:/x\"}\n```");
        assert!(bad[0].is_err());
    }

    #[test]
    fn edit_requires_unique_match_and_command_runs() {
        let dir = std::env::temp_dir().join(format!("glimpse-agent-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let w = ToolCall::Write { path: "f.txt".into(), content: "a\nb\na\n".into() };
        execute(&w, &dir).unwrap();
        let dup = ToolCall::Edit { path: "f.txt".into(), old: "a".into(), new: "z".into(), all: false };
        assert!(execute(&dup, &dir).unwrap_err().contains("2 次"));
        let ok = ToolCall::Edit { path: "f.txt".into(), old: "b".into(), new: "B".into(), all: false };
        execute(&ok, &dir).unwrap();
        let read = execute(&ToolCall::Read { path: "f.txt".into(), offset: 1, limit: 10 }, &dir).unwrap();
        assert!(read.contains("\tB"));
        let out = execute(&ToolCall::Command { command: "Write-Output 你好".into(), cwd: None, timeout: None }, &dir).unwrap();
        assert!(out.contains("你好"));
        let cn = ToolCall::Write { path: "cn.md".into(), content: "状态：已更新\n".into() };
        execute(&cn, &dir).unwrap();
        let back = execute(&ToolCall::Command { command: "Get-Content cn.md".into(), cwd: None, timeout: None }, &dir).unwrap();
        assert!(back.contains("状态：已更新"), "{back}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn several_calls_in_one_block_all_run() {
        let reply = "看两个文件。\n```tool\n{\"tool\":\"Read\",\"path\":\"a.txt\"}\n{\"tool\":\"Read\",\"path\":\"b.txt\"}\n```";
        let (prose, calls) = parse_tool_blocks(reply);
        assert_eq!(prose, "看两个文件。");
        assert_eq!(calls.len(), 2);
        assert!(calls.iter().all(|c| matches!(c, Ok(ToolCall::Read { .. }))));
    }

    #[test]
    fn edit_tolerates_line_endings_and_lookalikes() {
        // CRLF file, LF old/new: endings follow the file.
        let out = apply_edit("a\r\nb\r\nc\r\n", "a\nb\n", "x\ny\n", false).unwrap();
        assert_eq!(out, "x\r\ny\r\nc\r\n");
        // Curly quotes in the file, straight ones from the model.
        let out = apply_edit("say(\u{201C}hi\u{201D})\n", "say(\"hi\")", "say(\"yo\")", false).unwrap();
        assert_eq!(out, "say(\"yo\")\n");
        // Trailing spaces in the file.
        let out = apply_edit("fn a() {   \n    1\n}\n", "fn a() {\n    1\n}", "fn a() {\n    2\n}", false).unwrap();
        assert_eq!(out, "fn a() {\n    2\n}\n");
        let dup = apply_edit("x\nx\n", "x", "y", false).unwrap_err();
        assert!(dup.contains("2 次") && dup.contains("第 1、2 行") && dup.contains("replace_all"), "{dup}");
        assert_eq!(apply_edit("x\r\nx\r\n", "x", "y", true).unwrap(), "y\r\ny\r\n");
    }

    #[test]
    fn search_filters_by_glob_and_groups_by_file() {
        let dir = std::env::temp_dir().join(format!("glimpse-search-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "fn alpha() {}\nlet x = alpha();\n").unwrap();
        std::fs::write(dir.join("notes.md"), "alpha notes\n").unwrap();
        let search = |glob: Option<&str>, path: &str| {
            execute(&ToolCall::Search { path: path.into(), pattern: "ALPHA".into(), glob: glob.map(Into::into) }, &dir).unwrap()
        };
        let all = search(None, ".");
        assert!(all.contains("3 处匹配") && all.contains("src/a.rs\n  1: fn alpha() {}\n  2: let x = alpha();"), "{all}");
        let rs = search(Some("*.rs"), ".");
        assert!(rs.contains("2 处匹配") && !rs.contains("notes.md"), "{rs}");
        let alt = execute(&ToolCall::Search { path: ".".into(), pattern: "beta|NOTES".into(), glob: None }, &dir).unwrap();
        assert!(alt.contains("1 处匹配") && alt.contains("notes.md"), "{alt}");
        let literal = execute(&ToolCall::Search { path: ".".into(), pattern: "alpha(".into(), glob: None }, &dir).unwrap();
        assert!(literal.contains("2 处匹配"), "{literal}");
        let one = search(None, "notes.md");
        assert!(one.contains("1 处匹配") && one.contains("  1: alpha notes"), "{one}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn edit_miss_points_at_the_closest_lines() {
        let file = "fn main() {\n    let total = 1;\n    println!(\"{total}\");\n}\n";
        let err = apply_edit(file, "    let  totl = 1;\n    println!(\"{total}\");", "x", false).unwrap_err();
        assert!(err.contains("最接近") && err.contains("     3\t    println!"), "{err}");
        let err = apply_edit(file, "nothing like it", "let total = 1; // already the new long text", false).unwrap_err();
        assert!(err.contains("Read"), "{err}");
        let done = apply_edit(file, "let total = 2;", "    let total = 1;\n    println!(\"{total}\");", false).unwrap_err();
        assert!(done.contains("已经生效"), "{done}");
    }

    #[test]
    fn edit_strips_read_line_number_prefixes() {
        let file = "fn demo() {\n    let timeout_ms = 500;\n    println!(\"{timeout_ms}\");\n}\n";
        let old = "   2\t    let timeout_ms = 500;\n   3\t    println!(\"{timeout_ms}\");";
        let out = apply_edit(file, old, "    let timeout_ms = 5000;\n    println!(\"{timeout_ms}\");", false).unwrap();
        assert!(out.contains("timeout_ms = 5000") && !out.contains("2\t"));
    }
}

#[cfg(test)]
mod live_fetch {
    #[tokio::test]
    #[ignore = "hits the network"]
    async fn fetches_real_pages() {
        let client = super::fetch_client();
        for url in ["https://www.baidu.com", "https://github.com", "https://docs.rs/reqwest"] {
            match super::web_fetch(&client, url).await {
                Ok(t) => println!("OK  {url}: {}", t.chars().take(80).collect::<String>().replace('\n', " ")),
                Err(e) => println!("ERR {url}: {}", e.chars().take(200).collect::<String>()),
            }
        }
    }
}
