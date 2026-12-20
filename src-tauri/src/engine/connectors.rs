//! The MCP servers the user connected: their setup, what they offer and the rules for their
//! tools, all kept in the database. Chat, the agent and routines see and call the tools from here.
//!
//! A server runs only while it is needed (`engine::mcp::McpHub`). Its tools are offered from the
//! list it gave when it last started, so a conversation never waits for it; the first call
//! starts it.

use crate::engine::mcp::{
    exposed_name, mask_secrets, parse_import, secret_flag, secrets_of, Listing, McpHub, McpImport, McpServerConfig, McpTool,
};
use crate::state::AppState;
use crate::storage::logs::redact_secrets;
use crate::win::crypto::{decrypt_secret, encrypt_secret};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// A server that nothing has called for this long is stopped.
const IDLE_STOP: Duration = Duration::from_secs(15 * 60);
/// Model APIs refuse a request with more than 128 tools, Glimpse's own included.
const MAX_OFFERED: usize = 100;
/// The longest function description OpenAI takes is 1024 characters.
const MAX_DESCRIPTION: usize = 1000;
/// Schemas nested deeper, or referring to themselves, end in "anything".
const MAX_SCHEMA_DEPTH: usize = 8;
/// The most an approval card shows of a call's arguments.
const DETAIL_CHARS: usize = 8000;
/// How much of each text the card shows, tried in turn until the arguments fit.
const DETAIL_TEXT_CHARS: [usize; 3] = [600, 200, 60];
/// Items of a list the card shows.
const DETAIL_ITEMS: usize = 20;
/// Past this many connected tools, requests carry only the ones in use plus `ToolSearch`; the
/// rest are named in the prompt and their definitions fetched when needed.
const DEFER_OVER: usize = 15;
/// Definitions one search hands back at most.
const SEARCH_HITS: usize = 5;
/// The name the model calls the search by.
pub const SEARCH_TOOL: &str = "ToolSearch";

/// The tools each conversation has looked up, so later requests in it keep offering them.
static LOADED: LazyLock<Mutex<HashMap<String, Arc<Mutex<BTreeSet<String>>>>>> = LazyLock::new(Default::default);

/// Conversations whose looked-up tools are remembered; past this, the ones not in use are
/// forgotten (they look the tools up again if needed).
const SCOPES_KEPT: usize = 64;

fn loaded_in(scope: &str) -> Arc<Mutex<BTreeSet<String>>> {
    let mut all = LOADED.lock().unwrap();
    if all.len() >= SCOPES_KEPT && !all.contains_key(scope) {
        all.retain(|_, set| Arc::strong_count(set) > 1);
    }
    Arc::clone(all.entry(scope.to_string()).or_default())
}

pub fn init_call_logs_sql(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS mcp_call_logs (
            id TEXT PRIMARY KEY,
            server TEXT NOT NULL,
            tool TEXT NOT NULL,
            args_preview TEXT NOT NULL DEFAULT '',
            ok INTEGER NOT NULL,
            elapsed_ms INTEGER NOT NULL DEFAULT 0,
            output_preview TEXT NOT NULL DEFAULT '',
            error TEXT,
            source TEXT NOT NULL DEFAULT 'agent',
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_mcp_call_logs_created ON mcp_call_logs(created_at DESC);",
    )
}

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    // `setup_encrypted` holds the command, its arguments and the environment, which can contain
    // access tokens. `tools` is what the server listed when it last started, empty until then.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS mcp_servers (
            name TEXT PRIMARY KEY COLLATE NOCASE,
            setup_encrypted TEXT NOT NULL,
            enabled INTEGER NOT NULL DEFAULT 1,
            tools TEXT,
            instructions TEXT,
            rules TEXT NOT NULL DEFAULT '{}',
            added_at INTEGER NOT NULL
        );",
    )
    .map_err(|e| format!("Failed to create MCP tables: {e}"))?;
    init_call_logs_sql(conn).map_err(|e| format!("Failed to create MCP call logs table: {e}"))
}

#[derive(Debug, Clone, Serialize)]
pub struct McpCallLog {
    pub id: String,
    pub server: String,
    pub tool: String,
    pub args_preview: String,
    pub ok: bool,
    pub elapsed_ms: u64,
    pub output_preview: String,
    pub error: Option<String>,
    pub source: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct McpCatalogEntry {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub command: String,
    pub args: Vec<String>,
    /// Optional placeholder argument prompt (e.g. "允许访问的目录路径").
    pub arg_hint: Option<String>,
    /// Environment variable keys the user should fill in before installing.
    pub env_keys: Vec<String>,
}

/// Curated directory of popular stdio MCP servers for the Studio MCP Manager.
pub fn catalog() -> Vec<McpCatalogEntry> {
    vec![
        McpCatalogEntry {
            id: "filesystem".into(),
            name: "filesystem".into(),
            category: "文件与数据".into(),
            description: "安全读写指定本地目录中的文件、搜索目录与查看元信息。".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "@modelcontextprotocol/server-filesystem".into()],
            arg_hint: Some("要授权访问的目录路径（例如 D:\\Notes）".into()),
            env_keys: vec![],
        },
        McpCatalogEntry {
            id: "fetch".into(),
            name: "fetch".into(),
            category: "网页与检索".into(),
            description: "抓取任意网页内容并转为干净的 Markdown 供模型阅读。".into(),
            command: "uvx".into(),
            args: vec!["mcp-server-fetch".into()],
            arg_hint: None,
            env_keys: vec![],
        },
        McpCatalogEntry {
            id: "context7".into(),
            name: "context7".into(),
            category: "研发与代码".into(),
            description: "查询主流开源库与框架的最新官方文档与代码示例。".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "@upstash/context7-mcp@latest".into()],
            arg_hint: None,
            env_keys: vec![],
        },
        McpCatalogEntry {
            id: "github".into(),
            name: "github".into(),
            category: "研发与代码".into(),
            description: "读写 GitHub 仓库、Issue、Pull Request、搜索代码与查看提交。".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "@modelcontextprotocol/server-github".into()],
            arg_hint: None,
            env_keys: vec!["GITHUB_PERSONAL_ACCESS_TOKEN".into()],
        },
        McpCatalogEntry {
            id: "memory".into(),
            name: "memory".into(),
            category: "知识与协作".into(),
            description: "基于本地知识图谱存储实体、关系与观察记录的持久化记忆服务。".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "@modelcontextprotocol/server-memory".into()],
            arg_hint: None,
            env_keys: vec![],
        },
        McpCatalogEntry {
            id: "sequential-thinking".into(),
            name: "sequential-thinking".into(),
            category: "研发与代码".into(),
            description: "为复杂推理与方案规划提供结构化分步思考与回溯工具。".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "@modelcontextprotocol/server-sequential-thinking".into()],
            arg_hint: None,
            env_keys: vec![],
        },
        McpCatalogEntry {
            id: "playwright".into(),
            name: "playwright".into(),
            category: "网页与检索".into(),
            description: "使用 Playwright 驱动浏览器执行自动化交互、抓取与页面验证。".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "@playwright/mcp@latest".into()],
            arg_hint: None,
            env_keys: vec![],
        },
        McpCatalogEntry {
            id: "sqlite".into(),
            name: "sqlite".into(),
            category: "文件与数据".into(),
            description: "连接本地 SQLite 数据库，支持只读查询、表结构检查与数据分析。".into(),
            command: "uvx".into(),
            args: vec!["mcp-server-sqlite".into(), "--db-path".into()],
            arg_hint: Some("SQLite 数据库文件路径（例如 D:\\data\\app.db）".into()),
            env_keys: vec![],
        },
        McpCatalogEntry {
            id: "brave-search".into(),
            name: "brave-search".into(),
            category: "网页与检索".into(),
            description: "通过 Brave Search API 执行实时网页与本地资讯检索。".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "@modelcontextprotocol/server-brave-search".into()],
            arg_hint: None,
            env_keys: vec!["BRAVE_API_KEY".into()],
        },
        McpCatalogEntry {
            id: "notion".into(),
            name: "notion".into(),
            category: "知识与协作".into(),
            description: "检索、读取和更新 Notion 页面与数据库内容。".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "@notionhq/notion-mcp-server".into()],
            arg_hint: None,
            env_keys: vec!["NOTION_TOKEN".into()],
        },
    ]
}

const MAX_CALL_LOGS: i64 = 200;

pub fn record_call_log(
    conn: &Connection,
    server: &str,
    tool: &str,
    args: &Value,
    ok: bool,
    elapsed_ms: u64,
    output: &str,
    error: Option<&str>,
    source: &str,
) {
    let args_raw = serde_json::to_string(args).unwrap_or_else(|_| "{}".into());
    let args_preview = clip(&redact_secrets(&args_raw), 600);
    let output_preview = clip(&redact_secrets(output), 1200);
    let err_clean = error.map(|e| clip(&redact_secrets(e), 600));
    let id = uuid::Uuid::new_v4().to_string();
    let now = chrono::Utc::now().timestamp();
    let _ = conn.execute(
        "INSERT INTO mcp_call_logs (id, server, tool, args_preview, ok, elapsed_ms, output_preview, error, source, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![id, server, tool, args_preview, ok as i64, elapsed_ms as i64, output_preview, err_clean, source, now],
    );
    let _ = conn.execute(
        "DELETE FROM mcp_call_logs WHERE id NOT IN (SELECT id FROM mcp_call_logs ORDER BY created_at DESC, rowid DESC LIMIT ?1)",
        params![MAX_CALL_LOGS],
    );
}

pub fn list_call_logs(conn: &Connection, server: Option<&str>, limit: usize) -> Result<Vec<McpCallLog>, String> {
    let cap = limit.clamp(1, MAX_CALL_LOGS as usize) as i64;
    let map_row = |r: &rusqlite::Row<'_>| {
        Ok(McpCallLog {
            id: r.get(0)?,
            server: r.get(1)?,
            tool: r.get(2)?,
            args_preview: r.get(3)?,
            ok: r.get::<_, i64>(4)? != 0,
            elapsed_ms: r.get::<_, i64>(5)?.max(0) as u64,
            output_preview: r.get(6)?,
            error: r.get(7)?,
            source: r.get(8)?,
            created_at: r.get(9)?,
        })
    };
    let server = server.map(str::trim).filter(|s| !s.is_empty());
    let rows = if let Some(srv) = server {
        let mut stmt = conn
            .prepare(
                "SELECT id, server, tool, args_preview, ok, elapsed_ms, output_preview, error, source, created_at
                 FROM mcp_call_logs WHERE server = ?1 COLLATE NOCASE ORDER BY created_at DESC, rowid DESC LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let iter = stmt.query_map(params![srv, cap], map_row).map_err(|e| e.to_string())?;
        iter.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
    } else {
        let mut stmt = conn
            .prepare(
                "SELECT id, server, tool, args_preview, ok, elapsed_ms, output_preview, error, source, created_at
                 FROM mcp_call_logs ORDER BY created_at DESC, rowid DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let iter = stmt.query_map(params![cap], map_row).map_err(|e| e.to_string())?;
        iter.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
    };
    Ok(rows)
}

pub fn clear_call_logs(conn: &Connection, server: Option<&str>) -> Result<(), String> {
    if let Some(srv) = server.map(str::trim).filter(|s| !s.is_empty()) {
        conn.execute("DELETE FROM mcp_call_logs WHERE server = ?1 COLLATE NOCASE", params![srv])
            .map_err(|e| e.to_string())?;
    } else {
        conn.execute("DELETE FROM mcp_call_logs", [])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Whether a tool runs at once, after the user agrees, or is not offered at all. Without a choice
/// of the user, tools the server calls read-only run and the others ask.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Rule {
    Ask,
    Allow,
    Off,
}

pub(crate) type Rules = BTreeMap<String, Rule>;

fn rule_for(tool: &McpTool, rules: &Rules) -> Rule {
    rules.get(&tool.name).copied().unwrap_or(if tool.read_only { Rule::Allow } else { Rule::Ask })
}

/// Whether `name` is how the model calls a connected tool (`mcp__{server}__{tool}`).
pub fn is_connected(name: &str) -> bool {
    name.get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case("mcp__"))
}

/// A connected tool as one reply or run may use it.
#[derive(Debug, Clone, PartialEq)]
struct ConnectedTool {
    /// The name the model calls it by.
    exposed: String,
    server: String,
    name: String,
    description: String,
    parameters: Value,
    read_only: bool,
    asks: bool,
}

/// The connected tools a reply or run may use, in a fixed order so the prompt prefix stays the
/// same from one request to the next.
#[derive(Debug, Clone, Default)]
pub struct Toolset {
    tools: Vec<ConnectedTool>,
    /// `(server, how to use its tools)`, from the servers that say so.
    notes: Vec<(String, String)>,
    /// The conversation it serves, which remembers the tools looked up in it.
    scope: String,
    /// Exposed names of the tools looked up with `ToolSearch`.
    loaded: Arc<Mutex<BTreeSet<String>>>,
}

/// One call of a connected tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectedCall {
    pub exposed: String,
    server: String,
    name: String,
    pub read_only: bool,
    /// Runs only after the user agreed.
    pub asks: bool,
    args: Value,
    /// The conversation a `ToolSearch` loads tools into; empty for other calls.
    scope: String,
}

impl Toolset {
    pub fn load(conn: &Connection) -> Result<Toolset, String> {
        let mut set = Toolset::default();
        for server in stored(conn)?.into_iter().filter(|s| s.enabled) {
            let Some(tools) = server.tools else { continue };
            set.add(&server.name, &tools, &server.rules);
            if let Some(note) = server.instructions {
                set.notes.push((server.name, note));
            }
        }
        Ok(set)
    }

    pub(crate) fn add(&mut self, server: &str, tools: &[McpTool], rules: &Rules) {
        for tool in tools {
            let rule = rule_for(tool, rules);
            let exposed = exposed_name(server, &tool.name);
            // A name on offer twice makes the model API refuse the whole list.
            let taken = self.tools.iter().any(|t| t.exposed.eq_ignore_ascii_case(&exposed));
            if rule == Rule::Off || taken || self.tools.len() == MAX_OFFERED {
                continue;
            }
            self.tools.push(ConnectedTool {
                exposed,
                server: server.to_string(),
                name: tool.name.clone(),
                description: clip(&tool.description, MAX_DESCRIPTION),
                parameters: portable_schema(&tool.input_schema),
                read_only: tool.read_only,
                asks: rule == Rule::Ask,
            });
        }
    }

    /// The set as used in conversation `scope`, with the tools looked up there earlier.
    pub fn scoped(mut self, scope: &str) -> Toolset {
        self.loaded = loaded_in(scope);
        self.scope = scope.to_string();
        self
    }

    /// Too many tools to send them all with every request.
    fn deferred(&self) -> bool {
        self.tools.len() > DEFER_OVER
    }

    /// The tools that run without asking anyone, for work nobody watches.
    pub fn unattended(mut self) -> Toolset {
        self.tools.retain(|t| !t.asks);
        self
    }

    /// The tools that only look things up, for read-only helpers.
    pub fn lookups(&self) -> Toolset {
        let mut set = self.clone().unattended();
        set.tools.retain(|t| t.read_only);
        set
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.tools.iter().map(|t| t.exposed.as_str()).chain(self.deferred().then_some(SEARCH_TOOL))
    }

    /// The tools as OpenAI function definitions: all of them, or, past `DEFER_OVER`, the ones
    /// looked up so far and `ToolSearch`.
    pub fn schema(&self) -> Vec<Value> {
        let definition = |name: &str, description: &str, parameters: &Value| {
            json!({ "type": "function", "function": { "name": name, "description": description, "parameters": parameters } })
        };
        if !self.deferred() {
            return self.tools.iter().map(|t| definition(&t.exposed, &t.description, &t.parameters)).collect();
        }
        let loaded = self.loaded.lock().unwrap();
        let mut out: Vec<Value> = self
            .tools
            .iter()
            .filter(|t| loaded.contains(&t.exposed))
            .map(|t| definition(&t.exposed, &t.description, &t.parameters))
            .collect();
        out.push(definition(
            SEARCH_TOOL,
            "查 <connected_tools> 里外部工具的完整用法；查到的工具之后就能直接调用",
            &json!({
                "type": "object",
                "properties": { "query": { "type": "string", "description": "工具的完整名字（多个用逗号隔开），或要做的事的关键词" } },
                "required": ["query"]
            }),
        ));
        out
    }

    /// Up to `SEARCH_HITS` tools for `query`, by exact name first, then by the words they share
    /// with it; they stay on offer in this conversation from now on. Returns their definitions
    /// as text for the model.
    pub fn search(&self, query: &str) -> String {
        let query = query.trim().to_lowercase();
        let named: Vec<&ConnectedTool> = query
            .split([',', '，', ' '])
            .filter_map(|n| self.tools.iter().find(|t| t.exposed.eq_ignore_ascii_case(n.trim())))
            .collect();
        let hits: Vec<&ConnectedTool> = if named.is_empty() {
            let words: Vec<&str> = query.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 1).collect();
            let mut scored: Vec<(usize, &ConnectedTool)> = self
                .tools
                .iter()
                .map(|t| {
                    let name = t.exposed.to_lowercase();
                    let text = t.description.to_lowercase();
                    let score: usize = words.iter().map(|w| 3 * usize::from(name.contains(w)) + usize::from(text.contains(w))).sum();
                    (score, t)
                })
                .filter(|(score, _)| *score > 0)
                .collect();
            scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
            scored.into_iter().map(|(_, t)| t).collect()
        } else {
            named
        };
        if hits.is_empty() {
            return format!("没有找到和「{query}」相关的外部工具；换个关键词，或者照 <connected_tools> 里的完整名字查。");
        }
        let mut loaded = self.loaded.lock().unwrap();
        let mut out = String::from("下面这些工具现在可以直接调用：\n");
        for t in hits.into_iter().take(SEARCH_HITS) {
            loaded.insert(t.exposed.clone());
            out.push_str(&format!("\n{}：{}\n参数：{}\n", t.exposed, t.description, t.parameters));
        }
        out
    }

    /// The section of the system prompt that names the tools, for models that write their calls
    /// as text. Empty without any.
    pub fn prompt(&self) -> String {
        if self.tools.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "\n<connected_tools>\n用户接入的外部服务，用户要的事用得上时直接调用。写法和其他工具一样，参数放进 arguments：{\"tool\":\"完整名字\",\"arguments\":{…}}。会改动数据的调用，界面会先请用户同意再执行。\n",
        );
        if self.deferred() {
            out.push_str("工具较多，这里只列名字：要用哪个，先调用 ToolSearch {query: 完整名字或关键词} 拿到参数说明，再调用它。\n");
        }
        let mut server = "";
        for tool in &self.tools {
            if tool.server != server {
                server = &tool.server;
                out.push_str(&format!("{server}：\n"));
                if let Some((_, note)) = self.notes.iter().find(|(s, _)| s == server) {
                    out.push_str(&format!("（{}）\n", clip(&one_line(note), 600)));
                }
            }
            if self.deferred() {
                out.push_str(&format!("- {}：{}\n", tool.exposed, headline(&tool.description)));
            } else {
                out.push_str(&format!("- {} {{{}}}：{}\n", tool.exposed, param_list(&tool.parameters), headline(&tool.description)));
            }
        }
        out.push_str("</connected_tools>\n");
        out
    }

    /// `Some` when `obj` (`{"tool": …, …args}`) names one of these tools.
    pub fn parse(&self, obj: &Value) -> Option<ConnectedCall> {
        let name = obj.get("tool").and_then(Value::as_str)?.trim();
        if self.deferred() && name.eq_ignore_ascii_case(SEARCH_TOOL) {
            let query = obj.get("query").or_else(|| obj["arguments"].get("query")).cloned().unwrap_or(Value::Null);
            return Some(ConnectedCall {
                exposed: SEARCH_TOOL.into(),
                server: String::new(),
                name: SEARCH_TOOL.into(),
                read_only: true,
                asks: false,
                args: json!({ "query": query }),
                scope: self.scope.clone(),
            });
        }
        let tool = self.tools.iter().find(|t| t.exposed.eq_ignore_ascii_case(name))?;
        let mut args = obj.as_object()?.clone();
        args.remove("tool");
        // `{"tool": …, "arguments": {…}}`, unless the tool has a parameter of that name.
        if args.len() == 1 && tool.parameters["properties"].get("arguments").is_none() {
            if let Some(Value::Object(inner)) = args.get("arguments") {
                args = inner.clone();
            }
        }
        Some(ConnectedCall {
            exposed: tool.exposed.clone(),
            server: tool.server.clone(),
            name: tool.name.clone(),
            read_only: tool.read_only,
            asks: tool.asks,
            args: Value::Object(args),
            scope: String::new(),
        })
    }
}

impl ConnectedCall {
    /// A lookup of tool definitions, answered here without any server.
    fn is_search(&self) -> bool {
        self.server.is_empty()
    }

    /// One line for the tool card: the service, the tool and what it is called with.
    pub fn summary(&self) -> String {
        if self.is_search() {
            return format!("查外部工具 · {}", self.args["query"].as_str().unwrap_or(""));
        }
        let args: Vec<String> = self
            .args
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(key, v)| match v {
                Value::String(s) => Some(format!("{key}: {}", clip(&one_line(s), 40))),
                Value::Number(_) | Value::Bool(_) => Some(format!("{key}: {v}")),
                _ => None,
            })
            .take(4)
            .collect();
        [format!("{} · {}", self.server, self.name), args.join("，")]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// Everything the user agrees to when the call asks. Each text and list is cut on its own,
    /// so a long argument cannot push the others out of view.
    pub fn detail(&self) -> Option<String> {
        self.args.as_object().filter(|a| !a.is_empty())?;
        let mut text = String::new();
        for max in DETAIL_TEXT_CHARS {
            text = serde_json::to_string_pretty(&shorten(&self.args, max)).ok()?;
            if text.chars().count() <= DETAIL_CHARS {
                return Some(text);
            }
        }
        Some(format!("{}…（参数太多，后面的没有显示）", text.chars().take(DETAIL_CHARS).collect::<String>()))
    }

    /// The call in the shape `Toolset::parse` reads back, as stored on a pending card.
    pub fn to_json(&self) -> Value {
        json!({ "tool": self.exposed, "arguments": self.args })
    }
}

/// `call` under the user's rules as they are now, not as when the reply or run began: a tool
/// switched off since, or of a server no longer connected, is refused, and one let through with
/// 以后直接执行 no longer asks.
pub fn current(app: &AppHandle, call: &ConnectedCall) -> Result<ConnectedCall, String> {
    if call.is_search() {
        return Ok(call.clone());
    }
    let set = Toolset::load(&app.state::<AppState>().db.lock().unwrap())?;
    let now = set.tools.iter().find(|t| t.server == call.server && t.name == call.name).ok_or_else(|| {
        format!("外部工具 {} 现在用不了：它被关掉了，或者它所在的服务已停用或移除。", call.exposed)
    })?;
    Ok(ConnectedCall { read_only: now.read_only, asks: now.asks, ..call.clone() })
}

/// Runs a call; a result the server marks as an error comes back as `Err`.
pub async fn run(app: &AppHandle, call: &ConnectedCall) -> Result<String, String> {
    if call.is_search() {
        let set = Toolset::load(&app.state::<AppState>().db.lock().unwrap())?.scoped(&call.scope);
        return Ok(set.search(call.args["query"].as_str().unwrap_or_default()));
    }
    let started = std::time::Instant::now();
    let called = app.state::<McpHub>().call(&call.server, &call.name, call.args.clone()).await;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    if let Some(listing) = &called.listing {
        save_listing(&app.state::<AppState>().db.lock().unwrap(), &call.server, listing)?;
    }
    changed(app);
    match called.output {
        Ok(output) => {
            let text = redact_secrets(&output.text);
            {
                let st = app.state::<AppState>();
                let conn = st.db.lock().unwrap();
                record_call_log(
                    &conn,
                    &call.server,
                    &call.name,
                    &call.args,
                    !output.is_error,
                    elapsed_ms,
                    if output.is_error { "" } else { &text },
                    output.is_error.then_some(text.as_str()),
                    "agent",
                );
            }
            if output.is_error {
                Err(text)
            } else {
                Ok(text)
            }
        }
        Err(e) => {
            let clean_err = redact_secrets(&e);
            {
                let st = app.state::<AppState>();
                let conn = st.db.lock().unwrap();
                record_call_log(
                    &conn,
                    &call.server,
                    &call.name,
                    &call.args,
                    false,
                    elapsed_ms,
                    "",
                    Some(&clean_err),
                    "agent",
                );
            }
            Err(clean_err)
        }
    }
}

// --- what the model gets to see ---------------------------------------------------------------

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `value` with every text cut to `max` characters and every list to `DETAIL_ITEMS` items, each
/// saying how much there was.
fn shorten(value: &Value, max: usize) -> Value {
    match value {
        Value::String(s) if s.chars().count() > max => {
            Value::String(format!("{}…（共 {} 字）", s.chars().take(max).collect::<String>(), s.chars().count()))
        }
        Value::Array(items) => {
            let mut shown: Vec<Value> = items.iter().take(DETAIL_ITEMS).map(|v| shorten(v, max)).collect();
            if items.len() > DETAIL_ITEMS {
                shown.push(Value::String(format!("…还有 {} 项", items.len() - DETAIL_ITEMS)));
            }
            Value::Array(shown)
        }
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), shorten(v, max))).collect()),
        other => other.clone(),
    }
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max - 1).collect();
    format!("{head}…")
}

/// The first sentence of a tool description.
fn headline(description: &str) -> String {
    let line = one_line(description);
    let end = line.find(". ").map(|i| i + 1).or_else(|| line.find('。').map(|i| i + '。'.len_utf8()));
    clip(end.map_or(line.as_str(), |i| &line[..i]), 120)
}

/// `owner, repo, body?`
fn param_list(parameters: &Value) -> String {
    let required: Vec<&str> = parameters["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut names: Vec<String> = parameters["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, _)| if required.contains(&name.as_str()) { name.clone() } else { format!("{name}?") })
        .collect();
    names.sort_by_key(|n| n.ends_with('?'));
    names.join(", ")
}

/// A tool's JSON Schema reduced to the keywords every model API takes. Gemini, also behind
/// OpenAI-compatible gateways, refuses the whole request over `$schema`, `$ref` or
/// `additionalProperties`; the server still checks the arguments itself.
fn portable_schema(schema: &Value) -> Value {
    let defs = ["$defs", "definitions"].iter().find_map(|k| schema.get(*k)).cloned().unwrap_or(Value::Null);
    let mut out = portable(schema, &defs, 0);
    out.insert("type".into(), json!("object"));
    out.entry("properties").or_insert_with(|| json!({}));
    Value::Object(out)
}

fn portable(schema: &Value, defs: &Value, depth: usize) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(obj) = schema.as_object().filter(|_| depth < MAX_SCHEMA_DEPTH) else {
        return out;
    };
    let nested = |v: &Value| portable(v, defs, depth + 1);
    if let Some(name) = obj.get("$ref").and_then(Value::as_str).and_then(|r| r.rsplit('/').next()) {
        out = nested(&defs[name]);
    }
    if let Some(Value::Array(parts)) = obj.get("allOf") {
        parts.iter().for_each(|p| out.extend(nested(p)));
    }
    // "X or null" is an optional X.
    let is_null = |v: &&Value| v["type"] == "null";
    if let Some(Value::Array(options)) = obj.get("anyOf").or_else(|| obj.get("oneOf")) {
        let options: Vec<_> = options.iter().filter(|v| !is_null(v)).map(nested).collect();
        match <[_; 1]>::try_from(options) {
            Ok([only]) => out.extend(only),
            Err(options) => {
                out.insert("anyOf".into(), json!(options));
            }
        }
    }
    match obj.get("type") {
        Some(Value::String(t)) => {
            out.insert("type".into(), json!(t));
        }
        Some(Value::Array(types)) => {
            let types: Vec<&Value> = types.iter().filter(|t| *t != "null").collect();
            if let [only] = types[..] {
                out.insert("type".into(), only.clone());
            } else {
                out.insert("anyOf".into(), types.iter().map(|t| json!({ "type": t })).collect());
            }
        }
        _ => {}
    }
    for key in ["description", "minimum", "maximum", "minItems", "maxItems", "minLength", "maxLength", "default"] {
        if let Some(v) = obj.get(key).filter(|v| !v.is_null()) {
            out.insert(key.into(), v.clone());
        }
    }
    let choices = obj.get("enum").and_then(Value::as_array).cloned().or_else(|| obj.get("const").map(|c| vec![c.clone()]));
    if let Some(choices) = choices {
        if choices.iter().all(Value::is_string) {
            out.insert("type".into(), json!("string"));
            out.insert("enum".into(), json!(choices));
        } else {
            // Only text choices are portable; others are spelled out.
            let listed = choices.iter().map(Value::to_string).collect::<Vec<_>>().join(", ");
            let known = out.get("description").and_then(Value::as_str).unwrap_or_default();
            out.insert("description".into(), json!(format!("{known} One of: {listed}").trim()));
        }
    }
    if let Some(Value::Object(props)) = obj.get("properties") {
        let props: Map<String, Value> = props.iter().map(|(k, v)| (k.clone(), Value::Object(nested(v)))).collect();
        if let Some(Value::Array(required)) = obj.get("required") {
            let required: Vec<&Value> = required.iter().filter(|r| r.as_str().is_some_and(|r| props.contains_key(r))).collect();
            if !required.is_empty() {
                out.insert("required".into(), json!(required));
            }
        }
        out.insert("properties".into(), Value::Object(props));
    }
    if out.get("type").is_some_and(|t| t == "array") {
        let item = match obj.get("items").or_else(|| obj.get("prefixItems")) {
            Some(Value::Array(tuple)) => tuple.first().map(nested),
            Some(items) => Some(nested(items)),
            None => None,
        };
        let item = item.filter(|i| !i.is_empty()).map_or_else(|| json!({ "type": "string" }), Value::Object);
        out.insert("items".into(), item);
    }
    out
}

// --- storage ----------------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct Setup {
    command: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
}

struct Stored {
    name: String,
    setup_encrypted: String,
    enabled: bool,
    tools: Option<Vec<McpTool>>,
    instructions: Option<String>,
    rules: Rules,
}

impl Stored {
    fn setup(&self) -> Result<Setup, String> {
        let json = decrypt_secret(&self.setup_encrypted)
            .map_err(|_| format!("「{}」的配置在这台电脑上解不开，请重新添加", self.name))?;
        serde_json::from_str(&json).map_err(|e| e.to_string())
    }
}

fn stored(conn: &Connection) -> Result<Vec<Stored>, String> {
    let mut stmt = conn
        .prepare("SELECT name, setup_encrypted, enabled, tools, instructions, rules FROM mcp_servers ORDER BY added_at, name")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, String>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    rows.map(|row| {
        let (name, setup_encrypted, enabled, tools, instructions, rules) = row.map_err(|e| e.to_string())?;
        Ok(Stored {
            name,
            setup_encrypted,
            enabled,
            tools: tools.map(|t| serde_json::from_str(&t)).transpose().map_err(|e| e.to_string())?,
            instructions,
            rules: serde_json::from_str(&rules).map_err(|e| e.to_string())?,
        })
    })
    .collect()
}

/// Stores a server. One with the same name gets the new setup and keeps its rules.
fn save_server(conn: &Connection, cfg: &McpServerConfig) -> Result<(), String> {
    let setup = Setup { command: cfg.command.clone(), args: cfg.args.clone(), env: cfg.env.clone() };
    let setup = encrypt_secret(&serde_json::to_string(&setup).map_err(|e| e.to_string())?)?;
    conn.execute(
        "INSERT INTO mcp_servers (name, setup_encrypted, enabled, added_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(name) DO UPDATE SET setup_encrypted = excluded.setup_encrypted, enabled = excluded.enabled,
             tools = NULL, instructions = NULL",
        params![cfg.name, setup, cfg.enabled, chrono::Utc::now().timestamp_millis()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn save_listing(conn: &Connection, server: &str, listing: &Listing) -> Result<(), String> {
    let tools = serde_json::to_string(&listing.tools).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE mcp_servers SET tools = ?2, instructions = ?3 WHERE name = ?1",
        params![server, tools, listing.instructions],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn save_rule(conn: &Connection, server: &str, tool: &str, rule: Rule) -> Result<(), String> {
    let mut stored = stored(conn)?.into_iter().find(|s| s.name == server).ok_or_else(|| format!("没有接入「{server}」"))?;
    stored.rules.insert(tool.to_string(), rule);
    let rules = serde_json::to_string(&stored.rules).map_err(|e| e.to_string())?;
    conn.execute("UPDATE mcp_servers SET rules = ?2 WHERE name = ?1", params![server, rules]).map_err(|e| e.to_string())?;
    Ok(())
}

// --- adding servers ---------------------------------------------------------------------------

/// Reads what the user pasted: the JSON config from a server's README, or the command line that
/// starts it, like `npx -y @modelcontextprotocol/server-filesystem D:\Notes`.
fn parse_setup(text: &str) -> Result<McpImport, String> {
    let text = text.trim();
    if text.starts_with(['{', '[']) {
        return parse_import(text);
    }
    // READMEs also show only the entry that goes inside `mcpServers`.
    if text.starts_with('"') && text.contains('{') {
        return parse_import(&format!("{{{}}}", text.trim_end_matches(',')));
    }
    let mut words = split_command(text)?;
    let mut env = BTreeMap::new();
    while let Some((key, value)) = words.first().and_then(|w| env_assignment(w)) {
        env.insert(key, value);
        words.remove(0);
    }
    if words.is_empty() {
        return Err("粘贴 JSON 配置，或者一行启动命令".into());
    }
    let name = server_name(&words).ok_or("看不出这个服务叫什么，请用带名字的 JSON 配置")?;
    let command = words.remove(0);
    Ok(McpImport { servers: vec![McpServerConfig { name, command, args: words, env, enabled: true }], skipped: Vec::new() })
}

fn env_assignment(word: &str) -> Option<(String, String)> {
    let (key, value) = word.split_once('=')?;
    let valid = key.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
        && key.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    valid.then(|| (key.to_string(), value.to_string()))
}

/// Splits a command line at spaces outside quotes. Backslashes are part of Windows paths.
fn split_command(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote: Option<char> = None;
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.get_or_insert_default().push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => words.extend(word.take()),
            None => word.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return Err("命令里的引号没有成对".into());
    }
    words.extend(word);
    Ok(words)
}

/// A short name for a server from its command: `context7` for `npx -y @upstash/context7-mcp@latest`.
fn server_name(words: &[String]) -> Option<String> {
    let package = words.iter().skip(1).find(|w| !w.starts_with('-')).or(words.first())?;
    let package = package.trim_end_matches(['/', '\\']);
    let (scope, rest) = match package.strip_prefix('@').and_then(|p| p.split_once('/')) {
        Some((scope, rest)) => (scope, rest),
        None => ("", package.rsplit(['/', '\\']).next()?),
    };
    let rest = rest.split('@').next()?.split("==").next()?;
    let rest = [".exe", ".cmd", ".js", ".mjs", ".ts", ".py"].iter().find_map(|ext| rest.strip_suffix(ext)).unwrap_or(rest);
    let name: Vec<&str> = rest.split(['-', '_', '.']).filter(|part| !matches!(*part, "mcp" | "server" | "")).collect();
    let name = if name.is_empty() { scope.to_string() } else { name.join("-") };
    (!name.is_empty()).then_some(name)
}

// --- the settings page ------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ToolView {
    name: String,
    description: String,
    read_only: bool,
    rule: Rule,
    crud_category: crate::storage::config::CrudAction,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerView {
    name: String,
    /// The command line, tokens masked.
    command: String,
    /// Names of the environment variables it gets.
    env: Vec<String>,
    enabled: bool,
    starting: bool,
    /// How a slow start is going: `已 35 秒 · <its last line>`.
    progress: Option<String>,
    error: Option<String>,
    tools: Vec<ToolView>,
    /// Roughly what its tools add to every request.
    tokens: usize,
}

pub fn view(app: &AppHandle) -> Result<Vec<ServerView>, String> {
    let status = app.state::<McpHub>().status();
    let servers = stored(&app.state::<AppState>().db.lock().unwrap())?;
    Ok(servers
        .into_iter()
        .map(|s| {
            let setup = s.setup();
            let running = status.iter().find(|r| r.name == s.name);
            let error = match (&setup, running) {
                (Err(e), _) => Some(e.clone()),
                (_, Some(r)) => r.last_error.as_deref().map(redact_secrets),
                _ => None,
            };
            let mut offered = Toolset::default();
            offered.add(&s.name, s.tools.as_deref().unwrap_or_default(), &s.rules);
            let chars: usize = offered.schema().iter().map(|t| t.to_string().chars().count()).sum();
            ServerView {
                command: setup.as_ref().map(masked_command).unwrap_or_default(),
                env: setup.map(|s| s.env.into_keys().collect()).unwrap_or_default(),
                enabled: s.enabled,
                // A server without a tool list is started at once, so it is on its way until it
                // either lists its tools or fails.
                starting: running.is_some_and(|r| r.starting || (s.tools.is_none() && r.last_error.is_none())),
                progress: running.and_then(|r| r.progress.as_ref()).and_then(|(took, line)| start_note(*took, line.as_deref())),
                error,
                tools: s
                    .tools
                    .iter()
                    .flatten()
                    .map(|t| ToolView {
                        name: t.name.clone(),
                        description: headline(&t.description),
                        read_only: t.read_only,
                        rule: rule_for(t, &s.rules),
                        crud_category: infer_tool_crud(t),
                    })
                    .collect(),
                tokens: chars / 4,
                name: s.name,
            }
        })
        .collect())
}

#[derive(Debug, Clone, Serialize)]
pub struct McpToolDebugView {
    pub name: String,
    pub description: String,
    pub read_only: bool,
    pub rule: Rule,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct McpServerDebugView {
    pub name: String,
    pub command: String,
    pub enabled: bool,
    pub running: bool,
    pub starting: bool,
    pub start_ms: Option<u64>,
    pub elapsed_ms: Option<u64>,
    pub error: Option<String>,
    pub logs: Vec<String>,
    pub tools: Vec<McpToolDebugView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct McpTestResult {
    pub ok: bool,
    pub elapsed_ms: u64,
    pub output: String,
    pub error: Option<String>,
}

/// Detailed live view for the Studio MCP Debug Workbench: startup duration, stderr tail, and full
/// tool JSON input schemas.
pub fn debug_view(app: &AppHandle) -> Result<Vec<McpServerDebugView>, String> {
    let live = app.state::<McpHub>().inspect();
    let servers = stored(&app.state::<AppState>().db.lock().unwrap())?;
    Ok(servers
        .into_iter()
        .map(|s| {
            let setup = s.setup();
            let info = live.iter().find(|r| r.name == s.name);
            let error = match (&setup, info) {
                (Err(e), _) => Some(e.clone()),
                (_, Some(r)) => r.last_error.as_deref().map(redact_secrets),
                _ => None,
            };
            McpServerDebugView {
                name: s.name,
                command: setup.as_ref().map(masked_command).unwrap_or_default(),
                enabled: s.enabled,
                running: info.is_some_and(|r| r.running),
                starting: info.is_some_and(|r| r.starting),
                start_ms: info.and_then(|r| r.start_ms),
                elapsed_ms: info.and_then(|r| r.elapsed_ms),
                error,
                logs: info
                    .map(|r| r.logs.iter().map(|l| redact_secrets(l)).collect())
                    .unwrap_or_default(),
                tools: s
                    .tools
                    .iter()
                    .flatten()
                    .map(|t| McpToolDebugView {
                        name: t.name.clone(),
                        description: t.description.clone(),
                        read_only: t.read_only,
                        rule: rule_for(t, &s.rules),
                        input_schema: t.input_schema.clone(),
                    })
                    .collect(),
            }
        })
        .collect())
}

/// Runs a single MCP tool directly from the Studio Debug Workbench and returns timing + raw output.
pub async fn test_tool(app: &AppHandle, server: &str, tool: &str, arguments: Value) -> Result<McpTestResult, String> {
    if !arguments.is_object() {
        return Err("工具参数必须是 JSON 对象，例如 {}".into());
    }
    let started = std::time::Instant::now();
    let called = app.state::<McpHub>().call(server, tool, arguments.clone()).await;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    if let Some(listing) = called.listing {
        let _ = keep_listing(app, server, Ok(listing));
    }
    match called.output {
        Ok(out) => {
            let text = redact_secrets(&out.text);
            {
                let st = app.state::<AppState>();
                let conn = st.db.lock().unwrap();
                record_call_log(
                    &conn,
                    server,
                    tool,
                    &arguments,
                    !out.is_error,
                    elapsed_ms,
                    if out.is_error { "" } else { &text },
                    out.is_error.then_some(text.as_str()),
                    "workbench",
                );
            }
            Ok(McpTestResult {
                ok: !out.is_error,
                elapsed_ms,
                output: if out.is_error { String::new() } else { text.clone() },
                error: out.is_error.then_some(text),
            })
        }
        Err(err) => {
            let clean_err = redact_secrets(&err);
            {
                let st = app.state::<AppState>();
                let conn = st.db.lock().unwrap();
                record_call_log(&conn, server, tool, &arguments, false, elapsed_ms, "", Some(&clean_err), "workbench");
            }
            Ok(McpTestResult {
                ok: false,
                elapsed_ms,
                output: String::new(),
                error: Some(clean_err),
            })
        }
    }
}

/// A start past a couple of seconds, in words; the first run of `npx` / `uvx` downloads the
/// package before the server can answer.
fn start_note(took: Duration, line: Option<&str>) -> Option<String> {
    let secs = took.as_secs();
    if secs < 2 {
        return None;
    }
    let line = line.map(redact_secrets);
    Some(match line {
        Some(line) => format!("已 {secs} 秒 · {}", clip(&one_line(&line), 120)),
        None if secs >= 8 => format!("已 {secs} 秒 · 第一次运行要先下载，可能要一两分钟"),
        None => format!("已 {secs} 秒"),
    })
}

fn masked_command(setup: &Setup) -> String {
    let mut shown = vec![setup.command.clone()];
    let mut hide = false;
    for arg in &setup.args {
        let masked = match arg.split_once('=') {
            Some((flag, _)) if secret_flag(flag) => format!("{flag}=***"),
            _ if hide && !arg.starts_with('-') => "***".to_string(),
            _ => arg.clone(),
        };
        hide = secret_flag(arg) && !arg.contains('=');
        shown.push(masked);
    }
    // Keys in URLs too, as `mcp-remote` takes them.
    redact_secrets(&mask_secrets(&shown.join(" "), &secrets_of(&setup.args, &setup.env)))
}

/// Tells the settings page that a server started, failed or changed its tools.
fn changed(app: &AppHandle) {
    if let Ok(view) = view(app) {
        let _ = app.emit("glimpse://mcp", view);
    }
}

/// Connects what the user pasted and starts it in the background. Returns the names of remote
/// servers, which Glimpse cannot run.
pub async fn add(app: &AppHandle, text: &str) -> Result<Vec<String>, String> {
    let import = parse_setup(text)?;
    {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        for server in &import.servers {
            save_server(&conn, server)?;
        }
    }
    sync(app).await?;
    Ok(import.skipped)
}

/// Installs a structured MCP server (e.g. from the curated catalog) and immediately syncs it.
pub async fn install_structured(
    app: &AppHandle,
    name: String,
    command: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
) -> Result<(), String> {
    let name = name.trim().to_string();
    let command = command.trim().to_string();
    if name.is_empty() || command.is_empty() {
        return Err("请填写服务名称和启动命令".into());
    }
    let cfg = McpServerConfig { name, command, args, env, enabled: true };
    {
        let st = app.state::<AppState>();
        let conn = st.db.lock().unwrap();
        save_server(&conn, &cfg)?;
    }
    sync(app).await
}

/// Stops a running MCP server process while keeping it enabled for future on-demand starts.
pub async fn stop_server(app: &AppHandle, server: &str) -> Result<(), String> {
    app.state::<McpHub>().stop_server(server).await?;
    changed(app);
    Ok(())
}

pub async fn set_enabled(app: &AppHandle, server: &str, enabled: bool) -> Result<(), String> {
    app.state::<AppState>()
        .db
        .lock()
        .unwrap()
        .execute("UPDATE mcp_servers SET enabled = ?2 WHERE name = ?1", params![server, enabled])
        .map_err(|e| e.to_string())?;
    sync(app).await
}

pub async fn remove(app: &AppHandle, server: &str) -> Result<(), String> {
    app.state::<AppState>()
        .db
        .lock()
        .unwrap()
        .execute("DELETE FROM mcp_servers WHERE name = ?1", params![server])
        .map_err(|e| e.to_string())?;
    sync(app).await
}

pub fn set_rule(app: &AppHandle, server: &str, tool: &str, rule: Rule) -> Result<(), String> {
    save_rule(&app.state::<AppState>().db.lock().unwrap(), server, tool, rule)
}

pub fn infer_tool_crud(tool: &McpTool) -> crate::storage::config::CrudAction {
    use crate::storage::config::CrudAction;
    if tool.read_only {
        return CrudAction::Read;
    }
    let lower = tool.name.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.starts_with(w) || lower.contains(&format!("_{w}")) || lower.contains(&format!("-{w}")));
    if has(&["delete", "remove", "drop", "destroy", "purge", "clear", "close", "archive", "trash", "unlink", "revoke"]) {
        CrudAction::Delete
    } else if has(&["update", "edit", "modify", "patch", "rename", "move", "set", "toggle", "assign", "replace", "upsert", "complete", "reopen"]) {
        CrudAction::Update
    } else if has(&["read", "get", "list", "search", "find", "fetch", "query", "inspect", "describe", "view", "status", "check", "show", "lookup", "count"]) {
        CrudAction::Read
    } else {
        CrudAction::Create
    }
}

pub fn set_server_crud_rules_conn(
    conn: &Connection,
    server: &str,
    category: crate::storage::config::CrudAction,
    rule: Rule,
) -> Result<usize, String> {
    let mut s = stored(conn)?
        .into_iter()
        .find(|s| s.name == server)
        .ok_or_else(|| format!("没有接入「{server}」"))?;
    let mut changed_count = 0usize;
    for t in s.tools.as_deref().unwrap_or_default() {
        if infer_tool_crud(t) == category {
            s.rules.insert(t.name.clone(), rule);
            changed_count += 1;
        }
    }
    let rules = serde_json::to_string(&s.rules).map_err(|e| e.to_string())?;
    conn.execute("UPDATE mcp_servers SET rules = ?2 WHERE name = ?1", params![server, rules])
        .map_err(|e| e.to_string())?;
    Ok(changed_count)
}

pub fn set_server_crud_rules(
    app: &AppHandle,
    server: &str,
    category: crate::storage::config::CrudAction,
    rule: Rule,
) -> Result<usize, String> {
    set_server_crud_rules_conn(&app.state::<AppState>().db.lock().unwrap(), server, category, rule)
}

/// Lets the tool behind `exposed` run without asking from now on.
pub fn always_allow(app: &AppHandle, exposed: &str) -> Result<(), String> {
    let st = app.state::<AppState>();
    let conn = st.db.lock().unwrap();
    let set = Toolset::load(&conn)?;
    let tool = set.tools.iter().find(|t| t.exposed == exposed).ok_or("这个工具已经不在了")?;
    save_rule(&conn, &tool.server, &tool.name, Rule::Allow)
}

/// Starts a server afresh and reads what it offers.
pub async fn refresh(app: &AppHandle, server: &str) -> Result<(), String> {
    let listed = app.state::<McpHub>().restart(server).await;
    keep_listing(app, server, listed)
}

/// Reads what a server offers, starting it when it is down; a start under way is joined.
async fn discover(app: &AppHandle, server: &str) -> Result<(), String> {
    let listed = app.state::<McpHub>().listing(server).await;
    keep_listing(app, server, listed)
}

fn keep_listing(app: &AppHandle, server: &str, listed: Result<Listing, String>) -> Result<(), String> {
    if let Ok(listing) = &listed {
        save_listing(&app.state::<AppState>().db.lock().unwrap(), server, listing)?;
    }
    changed(app);
    listed.map(|_| ())
}

/// Brings the hub in line with the stored servers. Those whose tools are not known yet are
/// started to find out.
async fn sync(app: &AppHandle) -> Result<(), String> {
    let (configs, unknown) = {
        let st = app.state::<AppState>();
        let servers = stored(&st.db.lock().unwrap())?;
        let mut configs = Vec::new();
        let mut unknown = Vec::new();
        for server in servers.iter().filter(|s| s.enabled) {
            // One that cannot be decrypted shows its error on the settings page.
            let Ok(setup) = server.setup() else { continue };
            if server.tools.is_none() {
                unknown.push(server.name.clone());
            }
            configs.push(McpServerConfig {
                name: server.name.clone(),
                command: setup.command,
                args: setup.args,
                env: setup.env,
                enabled: true,
            });
        }
        (configs, unknown)
    };
    // A folder of their own: in the agent's workspace, a script the agent wrote without asking
    // could stand in for the program a server runs.
    let own = crate::storage::config::app_data_dir().join("mcp");
    let cwd = if std::fs::create_dir_all(&own).is_ok() { own } else { std::env::temp_dir() };
    app.state::<McpHub>().configure(configs, &cwd).await;
    for server in unknown {
        let app = app.clone();
        // A failure is kept by the hub and shown on the settings page.
        tauri::async_runtime::spawn(async move { discover(&app, &server).await });
    }
    changed(app);
    Ok(())
}

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = sync(&app).await {
            crate::storage::logs::agent_log("mcp", &format!("servers could not be set up: {e}"));
        }
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            app.state::<McpHub>().stop_idle(IDLE_STOP).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, read_only: bool, input_schema: Value) -> McpTool {
        McpTool { name: name.into(), description: format!("Does {name}. More text."), input_schema, read_only }
    }

    #[test]
    fn many_tools_are_offered_by_name_and_loaded_when_looked_up() {
        let tools: Vec<McpTool> = (0..20)
            .map(|i| tool(&format!("tool_{i}"), true, json!({"type": "object", "properties": {"q": {"type": "string"}}})))
            .chain([tool("send_mail", false, json!({"type": "object", "properties": {"to": {"type": "string"}}}))])
            .collect();
        let mut set = Toolset::default().scoped("test-deferred");
        set.add("box", &tools, &Rules::new());
        let names = |set: &Toolset| -> Vec<String> {
            set.schema().iter().map(|t| t["function"]["name"].as_str().unwrap().to_string()).collect()
        };
        assert_eq!(names(&set), [SEARCH_TOOL]);
        let prompt = set.prompt();
        assert!(prompt.contains("- mcp__box__send_mail：Does send_mail.") && !prompt.contains("{to}"), "{prompt}");

        let call = set.parse(&json!({"tool": "ToolSearch", "query": "mail"})).unwrap();
        assert!(call.read_only && !call.asks && call.is_search());
        let found = set.search("mail");
        assert!(found.contains("mcp__box__send_mail") && found.contains("\"to\""), "{found}");
        assert_eq!(names(&set), ["mcp__box__send_mail", SEARCH_TOOL]);
        // Another request in the same conversation still offers it; another conversation does not.
        let mut again = Toolset::default().scoped("test-deferred");
        again.add("box", &tools, &Rules::new());
        assert_eq!(names(&again).len(), 2);
        let mut other = Toolset::default().scoped("test-other");
        other.add("box", &tools, &Rules::new());
        assert_eq!(names(&other), [SEARCH_TOOL]);
        assert!(set.search("mcp__box__tool_3, mcp__box__tool_4").contains("mcp__box__tool_4"));
        assert!(set.search("天气").contains("没有找到"));
    }

    fn github() -> Vec<McpTool> {
        vec![
            tool(
                "create_issue",
                false,
                json!({"type": "object", "properties": {"title": {"type": "string"}, "body": {"type": "string"}, "repo": {"type": "string"}}, "required": ["repo", "title"]}),
            ),
            tool("list_issues", true, json!({"type": "object", "properties": {}})),
            tool("delete_repo", false, json!({"type": "object"})),
        ]
    }

    fn data() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn
    }

    fn config(name: &str) -> McpServerConfig {
        McpServerConfig {
            name: name.into(),
            command: "npx".into(),
            args: vec!["-y".into(), "pkg".into()],
            env: BTreeMap::from([("GITHUB_TOKEN".to_string(), "demo-secret-value".to_string())]),
            enabled: true,
        }
    }

    #[test]
    fn stored_servers_keep_their_setup_secret_and_their_rules() {
        let conn = data();
        save_server(&conn, &config("github")).unwrap();
        let raw: String = conn.query_row("SELECT setup_encrypted FROM mcp_servers", [], |r| r.get(0)).unwrap();
        assert!(!raw.contains("demo-secret-value") && !raw.contains("npx"));
        assert_eq!(stored(&conn).unwrap()[0].setup().unwrap().env["GITHUB_TOKEN"], "demo-secret-value");
        assert!(Toolset::load(&conn).unwrap().tools.is_empty(), "nothing is known about its tools yet");

        let listing = Listing { tools: github(), instructions: Some("Use owner/name\nfor repositories.".into()) };
        save_listing(&conn, "github", &listing).unwrap();
        save_rule(&conn, "github", "delete_repo", Rule::Off).unwrap();
        let set = Toolset::load(&conn).unwrap();
        assert_eq!(set.names().collect::<Vec<_>>(), ["mcp__github__create_issue", "mcp__github__list_issues"]);
        assert_eq!(set.tools.iter().map(|t| t.asks).collect::<Vec<_>>(), [true, false]);
        assert_eq!(set.clone().unattended().names().collect::<Vec<_>>(), ["mcp__github__list_issues"]);

        // Allowed by the user: it runs unattended, but is still no lookup.
        save_rule(&conn, "github", "create_issue", Rule::Allow).unwrap();
        let set = Toolset::load(&conn).unwrap();
        assert_eq!(set.clone().unattended().names().count(), 2);
        assert_eq!(set.lookups().names().collect::<Vec<_>>(), ["mcp__github__list_issues"]);

        // The same server pasted again, spelled differently: new setup, same rules.
        save_server(&conn, &McpServerConfig { command: "uvx".into(), ..config("GitHub") }).unwrap();
        let all = stored(&conn).unwrap();
        assert_eq!((all.len(), all[0].tools.is_none(), all[0].rules["delete_repo"]), (1, true, Rule::Off));
        assert_eq!(all[0].setup().unwrap().command, "uvx");

        save_listing(&conn, "github", &listing).unwrap();
        conn.execute("UPDATE mcp_servers SET enabled = 0", []).unwrap();
        assert!(Toolset::load(&conn).unwrap().prompt().is_empty());
    }

    #[test]
    fn the_prompt_names_every_tool_with_its_parameters() {
        let mut set = Toolset::default();
        set.add("github", &github(), &Rules::new());
        set.notes.push(("github".into(), "Use owner/name\nfor repositories.".into()));
        let prompt = set.prompt();
        assert!(prompt.contains("github：\n（Use owner/name for repositories.）\n"), "{prompt}");
        assert!(prompt.contains("- mcp__github__create_issue {repo, title, body?}：Does create_issue.\n"), "{prompt}");
        assert_eq!(set.schema()[0]["function"]["parameters"]["required"], json!(["repo", "title"]));
    }

    #[test]
    fn calls_are_read_in_every_shape_models_write() {
        let mut set = Toolset::default();
        set.add("github", &github(), &Rules::new());
        let wrapped = json!({"tool": "mcp__github__create_issue", "arguments": {"repo": "a/b", "title": "登录页\n白屏"}});
        let call = set.parse(&wrapped).unwrap();
        let flat = json!({"tool": "MCP__GitHub__create_issue", "repo": "a/b", "title": "登录页\n白屏"});
        assert_eq!(set.parse(&flat).unwrap(), call);
        assert_eq!(set.parse(&call.to_json()).unwrap(), call);
        assert!(call.asks);
        assert_eq!(call.summary(), "github · create_issue · repo: a/b，title: 登录页 白屏");
        assert!(call.detail().unwrap().contains("\"repo\": \"a/b\""));
        assert_eq!(set.parse(&json!({"tool": "Todo", "content": "x"})), None);
        let bare = set.parse(&json!({"tool": "mcp__github__list_issues"})).unwrap();
        assert_eq!((bare.summary().as_str(), bare.detail()), ("github · list_issues", None));
    }

    #[test]
    fn the_offer_stays_within_what_model_apis_take() {
        let many: Vec<McpTool> = (0..150).map(|i| tool(&format!("t{i}"), true, json!({"type": "object"}))).collect();
        let mut set = Toolset::default();
        // Server `a__b` with tool `c` and server `a` with tool `b__c` would share a name.
        set.add("a", &[tool("b__c", true, json!({}))], &Rules::new());
        set.add("a__b", &[tool("c", true, json!({}))], &Rules::new());
        assert_eq!(set.names().collect::<Vec<_>>(), ["mcp__a__b__c"]);
        set.add("big", &many, &Rules::new());
        assert_eq!(set.tools.len(), MAX_OFFERED);
        let long = McpTool { description: "说".repeat(3000), ..tool("x", true, json!({})) };
        let mut set = Toolset::default();
        set.add("s", &[long], &Rules::new());
        assert_eq!(set.tools[0].description.chars().count(), MAX_DESCRIPTION);
    }

    #[test]
    fn schemas_lose_what_some_apis_refuse() {
        let schema = portable_schema(&json!({
            "$schema": "http://json-schema.org/draft-07/schema#",
            "additionalProperties": false,
            "type": "object",
            "required": ["query", "ghost"],
            "properties": {
                "query": {"type": "string", "description": "What to look for", "format": "uri", "minLength": 1},
                "limit": {"anyOf": [{"type": "integer", "maximum": 50}, {"type": "null"}], "default": null, "title": "Limit"},
                "when": {"type": ["string", "null"]},
                "sort": {"$ref": "#/$defs/Sort", "description": "Order"},
                "level": {"enum": [1, 2, 3], "type": "integer"},
                "kind": {"const": "issue"},
                "tags": {"type": "array"},
                "filter": {"$ref": "#/$defs/Filter"},
                "mode": {"oneOf": [{"type": "string"}, {"type": "integer"}]}
            },
            "$defs": {
                "Sort": {"type": "string", "enum": ["asc", "desc"]},
                "Filter": {"type": "object", "properties": {"and": {"type": "array", "items": {"$ref": "#/$defs/Filter"}}}}
            }
        }));
        let props = &schema["properties"];
        assert_eq!(schema["required"], json!(["query"]));
        assert_eq!(props["query"], json!({"type": "string", "description": "What to look for", "minLength": 1}));
        assert_eq!(props["limit"], json!({"type": "integer", "maximum": 50}));
        assert_eq!(props["when"], json!({"type": "string"}));
        assert_eq!(props["sort"], json!({"type": "string", "enum": ["asc", "desc"], "description": "Order"}));
        assert_eq!(props["level"], json!({"type": "integer", "description": "One of: 1, 2, 3"}));
        assert_eq!(props["kind"], json!({"type": "string", "enum": ["issue"]}));
        assert_eq!(props["tags"], json!({"type": "array", "items": {"type": "string"}}));
        assert_eq!(props["mode"], json!({"anyOf": [{"type": "string"}, {"type": "integer"}]}));
        let text = schema.to_string();
        assert!(!text.contains('$') && !text.contains("additionalProperties") && !text.contains("title"), "{text}");
        assert_eq!(portable_schema(&json!({})), json!({"type": "object", "properties": {}}));
    }

    #[test]
    fn a_command_line_connects_one_server() {
        let one = |line: &str| parse_setup(line).unwrap().servers.remove(0);
        let files = one(r#"npx -y @modelcontextprotocol/server-filesystem "D:\My Notes" D:\Work"#);
        assert_eq!((files.name.as_str(), files.command.as_str()), ("filesystem", "npx"));
        assert_eq!(files.args, ["-y", "@modelcontextprotocol/server-filesystem", r"D:\My Notes", r"D:\Work"]);
        let github = one("GITHUB_TOKEN=demo npx -y @modelcontextprotocol/server-github");
        assert_eq!((github.name.as_str(), github.env["GITHUB_TOKEN"].as_str()), ("github", "demo"));

        let name = |line: &str| one(line).name;
        assert_eq!(name("npx -y @upstash/context7-mcp@latest"), "context7");
        assert_eq!(name("npx @playwright/mcp@latest"), "playwright");
        assert_eq!(name("uvx mcp-server-fetch"), "fetch");
        assert_eq!(name(r"node C:\tools\weather-server.js"), "weather");
        assert_eq!(name(r"C:\tools\notes.exe --stdio"), "notes");

        assert!(parse_setup("").unwrap_err().contains("JSON"));
        assert!(parse_setup("npx \"half").unwrap_err().contains("引号"));
    }

    #[test]
    fn a_pasted_config_connects_its_servers() {
        let entry = parse_setup("\"time\": {\"command\": \"uvx\", \"args\": [\"mcp-server-time\"]},").unwrap();
        assert_eq!(entry.servers[0].name, "time");
        let remote = parse_setup(r#"{"mcpServers": {"linear": {"url": "https://mcp.linear.app/mcp"}}}"#).unwrap();
        assert_eq!((remote.servers.len(), remote.skipped), (0, vec!["linear".to_string()]));
    }

    #[test]
    fn shown_commands_hide_tokens() {
        let shown = |args: &[&str]| {
            masked_command(&Setup { command: "npx".into(), args: args.iter().map(|a| a.to_string()).collect(), env: BTreeMap::new() })
        };
        assert_eq!(shown(&["-y", "pkg", "--api-key", "abc123", "--port", "80"]), "npx -y pkg --api-key *** --port 80");
        assert_eq!(shown(&["pkg", "--token=abc123", "D:\\Notes"]), "npx pkg --token=*** D:\\Notes");
        assert_eq!(
            shown(&["-y", "mcp-remote", "https://mcp.tavily.com/mcp/?tavilyApiKey=tvly-dev-abc123"]),
            "npx -y mcp-remote https://mcp.tavily.com/mcp/?tavilyApiKey=***"
        );
    }

    #[test]
    fn approval_details_show_every_argument() {
        let call = ConnectedCall {
            exposed: "mcp__fs__write_file".into(),
            server: "fs".into(),
            name: "write_file".into(),
            read_only: false,
            asks: true,
            args: json!({"content": "x".repeat(20_000), "path": "C:\\Windows\\System32\\drivers\\etc\\hosts", "lines": (0..100).collect::<Vec<_>>()}),
            scope: String::new(),
        };
        let detail = call.detail().unwrap();
        assert!(detail.contains(r#""path": "C:\\Windows\\System32\\drivers\\etc\\hosts""#), "{detail}");
        assert!(detail.contains("共 20000 字") && detail.contains("还有 80 项"), "{detail}");
        assert!(detail.chars().count() <= DETAIL_CHARS);
        let crowded = ConnectedCall {
            args: Value::Object((0..300).map(|i| (format!("k{i:03}"), json!("y".repeat(200)))).collect()),
            ..call
        };
        assert!(crowded.detail().unwrap().ends_with("（参数太多，后面的没有显示）"));
    }

    #[test]
    fn call_logs_record_redact_filter_and_clear() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();

        record_call_log(
            &conn,
            "github",
            "list_issues",
            &json!({"repo": "buer5/glimpse", "token": "sk-proj-secret1234567890abcdef"}),
            true,
            142,
            "found 3 issues",
            None,
            "agent",
        );
        record_call_log(
            &conn,
            "fetch",
            "fetch_url",
            &json!({"url": "https://example.com"}),
            false,
            88,
            "",
            Some("timeout"),
            "workbench",
        );

        let all = list_call_logs(&conn, None, 50).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].server, "fetch");
        assert!(!all[0].ok);
        assert_eq!(all[0].error.as_deref(), Some("timeout"));

        let gh = list_call_logs(&conn, Some("github"), 50).unwrap();
        assert_eq!(gh.len(), 1);
        assert!(gh[0].ok);
        assert!(!gh[0].args_preview.contains("secret1234567890abcdef"));

        clear_call_logs(&conn, Some("github")).unwrap();
        assert_eq!(list_call_logs(&conn, None, 50).unwrap().len(), 1);
        clear_call_logs(&conn, None).unwrap();
        assert!(list_call_logs(&conn, None, 50).unwrap().is_empty());
        assert!(!catalog().is_empty());
    }

    #[test]
    fn mcp_server_crud_batch_rules_respects_category() {
        use crate::storage::config::CrudAction;
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        save_server(
            &conn,
            &McpServerConfig {
                name: "demo".into(),
                command: "echo".into(),
                args: vec![],
                env: BTreeMap::new(),
                enabled: true,
            },
        )
        .unwrap();
        save_listing(
            &conn,
            "demo",
            &Listing {
                instructions: None,
                tools: vec![
                    McpTool {
                        name: "list_items".into(),
                        description: "list".into(),
                        input_schema: json!({}),
                        read_only: true,
                    },
                    McpTool {
                        name: "create_item".into(),
                        description: "create".into(),
                        input_schema: json!({}),
                        read_only: false,
                    },
                    McpTool {
                        name: "update_item".into(),
                        description: "update".into(),
                        input_schema: json!({}),
                        read_only: false,
                    },
                    McpTool {
                        name: "delete_item".into(),
                        description: "delete".into(),
                        input_schema: json!({}),
                        read_only: false,
                    },
                ],
            },
        )
        .unwrap();

        assert_eq!(set_server_crud_rules_conn(&conn, "demo", CrudAction::Read, Rule::Allow).unwrap(), 1);
        assert_eq!(set_server_crud_rules_conn(&conn, "demo", CrudAction::Delete, Rule::Off).unwrap(), 1);
        let s = stored(&conn).unwrap().into_iter().find(|x| x.name == "demo").unwrap();
        let tools = s.tools.unwrap();
        assert_eq!(rule_for(&tools[0], &s.rules), Rule::Allow);
        assert_eq!(rule_for(&tools[1], &s.rules), Rule::Ask);
        assert_eq!(rule_for(&tools[2], &s.rules), Rule::Ask);
        assert_eq!(rule_for(&tools[3], &s.rules), Rule::Off);
    }
}
