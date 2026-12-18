//! Glimpse as an MCP (Model Context Protocol) client. The user lists stdio servers — usually
//! `npx` / `uvx` packages such as filesystem, github or fetch — and their tools become tools for
//! chat and the agent.
//!
//! Three layers: a JSON-RPC 2.0 connection over any byte stream (one JSON message per line,
//! responses routed back to their requests by id), `McpClient` for one server process, and
//! `McpHub`, which lives in Tauri state and runs the processes of the connected servers while
//! they are needed. What the user connected, and how the model sees it, is `engine::connectors`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader,
};
use tokio::process::{Child, Command};
use tokio::sync::{oneshot, watch, Mutex, Notify};
use tokio::task::JoinHandle;

/// The revision Glimpse asks for. Servers may answer with any of `SUPPORTED_VERSIONS`; they
/// differ in nothing the tools path relies on.
const PROTOCOL_VERSION: &str = "2025-06-18";
const SUPPORTED_VERSIONS: [&str; 3] = ["2024-11-05", "2025-03-26", "2025-06-18"];
const CLIENT_NAME: &str = "glimpse";
const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The first start of an `npx` / `uvx` package downloads it before the server can answer.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(120);
const LIST_TIMEOUT: Duration = Duration::from_secs(20);
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
/// A stdio server exits once its stdin closes; one still running after this is killed.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);
/// When stdout ends, stderr may still be delivering the server's last words, which are usually
/// the reason it quit.
const STDERR_SETTLE: Duration = Duration::from_millis(800);

/// Model APIs accept tool names of at most 64 characters from `[A-Za-z0-9_-]`.
const MAX_EXPOSED_LEN: usize = 64;
/// Keeps a runaway result from filling memory; chat and the agent shorten results further.
const MAX_OUTPUT_CHARS: usize = 100_000;
/// A result can carry a screenshot as base64 on one line; a longer line is dropped unread.
const MAX_MESSAGE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_STDERR_LINE_BYTES: u64 = 1024 * 1024;
/// A server whose `nextCursor` never runs out would otherwise be paged forever.
const MAX_TOOL_PAGES: usize = 100;
const STDERR_KEEP_LINES: usize = 40;
const STDERR_SHOWN_LINES: usize = 12;
const STDERR_LINE_CHARS: usize = 500;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// One stdio MCP server as the user set it up.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McpServerConfig {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Added on top of Glimpse's own environment.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

/// The servers found in a pasted config, plus the names of entries Glimpse cannot start:
/// remote HTTP / SSE servers, which have a URL instead of a command.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct McpImport {
    pub servers: Vec<McpServerConfig>,
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McpTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    /// The server says the tool changes nothing.
    pub read_only: bool,
}

/// What a server offers, as it listed it when it started or after it announced a change.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listing {
    pub tools: Vec<McpTool>,
    /// How to use the server's tools, meant for the system prompt.
    pub instructions: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    pub text: String,
    pub is_error: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServerStatus {
    pub name: String,
    pub starting: bool,
    /// While it starts: how long it has taken so far and the last line it wrote, which for
    /// `npx` / `uvx` is often the package download.
    pub progress: Option<(Duration, Option<String>)>,
    /// Why the server could not start or went down, until it runs again.
    pub last_error: Option<String>,
}

/// Detailed live diagnostics for one MCP server, for the Studio MCP Debug Workbench.
#[derive(Debug, Clone)]
pub struct ServerInspect {
    pub name: String,
    pub running: bool,
    pub starting: bool,
    pub start_ms: Option<u64>,
    pub elapsed_ms: Option<u64>,
    pub last_error: Option<String>,
    pub logs: Vec<String>,
}

/// Reads the `mcpServers` block of a Claude Desktop / Cursor config. VS Code's `servers` block
/// and a bare `{"name": {...}}` map work too.
pub fn parse_import(json: &str) -> Result<McpImport, String> {
    let root: Value =
        serde_json::from_str(json.trim()).map_err(|e| format!("不是有效的 JSON：{e}"))?;
    let block = root.get("mcpServers").or_else(|| root.get("servers")).unwrap_or(&root);
    let entries = block
        .as_object()
        .ok_or("没有找到 MCP 服务器配置，应为 {\"mcpServers\": {\"名字\": {…}}}")?;
    if entries.get("command").is_some_and(Value::is_string) {
        return Err(
            "这是单个服务器的配置，请带上名字，例如 {\"mcpServers\": {\"filesystem\": {\"command\": …}}}"
                .into(),
        );
    }
    let mut out = McpImport::default();
    for (name, entry) in entries {
        let name = name.trim();
        if name.is_empty() {
            return Err("有服务器的名字是空的".into());
        }
        let fields = entry.as_object().ok_or_else(|| format!("「{name}」的配置不是对象"))?;
        let transport = ["type", "transport", "transportType"]
            .iter()
            .find_map(|key| fields.get(*key))
            .and_then(Value::as_str);
        let has_url = fields.contains_key("url") || fields.contains_key("serverUrl");
        if transport.is_some_and(|t| !t.eq_ignore_ascii_case("stdio"))
            || (has_url && !fields.contains_key("command"))
        {
            out.skipped.push(name.to_string());
            continue;
        }
        let command = fields
            .get("command")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .ok_or_else(|| format!("「{name}」缺少 command"))?;
        let args = match fields.get("args") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| scalar_text(v).ok_or_else(|| format!("「{name}」的 args 只能包含字符串")))
                .collect::<Result<_, _>>()?,
            Some(_) => return Err(format!("「{name}」的 args 应该是数组")),
        };
        let env = match fields.get("env") {
            None | Some(Value::Null) => BTreeMap::new(),
            Some(Value::Object(vars)) => vars
                .iter()
                .map(|(key, v)| {
                    scalar_text(v)
                        .map(|v| (key.clone(), v))
                        .ok_or_else(|| format!("「{name}」的环境变量 {key} 不是字符串"))
                })
                .collect::<Result<_, _>>()?,
            Some(_) => return Err(format!("「{name}」的 env 应该是对象")),
        };
        out.servers.push(McpServerConfig {
            name: name.to_string(),
            command: command.to_string(),
            args,
            env,
            // Cline and others mark switched-off servers this way.
            enabled: !fields.get("disabled").and_then(Value::as_bool).unwrap_or(false),
        });
    }
    Ok(out)
}

/// Hand-written configs often say `"PORT": 3000`; numbers and booleans are kept as written.
fn scalar_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The name the model sees: `mcp__{server}__{tool}` within `[A-Za-z0-9_-]` and 64 characters.
/// When characters had to be replaced or the name was cut, a hash of the original is appended:
/// servers named 「文件」 and 「数据」 would otherwise both become `mcp______…`, and the name
/// stays the same from run to run.
pub fn exposed_name(server: &str, tool: &str) -> String {
    let raw = format!("mcp__{server}__{tool}");
    let clean: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    if clean == raw && clean.len() <= MAX_EXPOSED_LEN {
        return clean;
    }
    let hash = format!("{:08x}", fnv1a32(raw.as_bytes()));
    let keep = clean.len().min(MAX_EXPOSED_LEN - hash.len() - 1);
    format!("{}_{hash}", &clean[..keep])
}

/// FNV-1a: tiny, and unlike `DefaultHasher` its output never changes between Rust releases.
fn fnv1a32(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |hash, b| (hash ^ u32::from(*b)).wrapping_mul(0x0100_0193))
}

type Reply = Result<Value, String>;

/// One JSON-RPC 2.0 session over a byte stream. A reader task (`read_loop`) delivers responses
/// to the requests waiting on them and answers what the server asks of Glimpse.
struct Connection {
    writer: Mutex<Option<Box<dyn AsyncWrite + Send + Unpin>>>,
    pending: std::sync::Mutex<Pending>,
    next_id: AtomicU64,
    /// Set by `notifications/tools/list_changed`; the next listing asks the server again.
    tools_stale: AtomicBool,
    stderr: Arc<StderrTail>,
}

#[derive(Default)]
struct Pending {
    waiters: HashMap<u64, oneshot::Sender<Reply>>,
    /// Once the server is gone every request, waiting or new, fails with this at once.
    closed: Option<String>,
}

impl Connection {
    fn new(writer: impl AsyncWrite + Send + Unpin + 'static, stderr: Arc<StderrTail>) -> Self {
        Self {
            writer: Mutex::new(Some(Box::new(writer))),
            pending: Default::default(),
            next_id: AtomicU64::new(1),
            tools_stale: AtomicBool::new(false),
            stderr,
        }
    }

    async fn request(self: &Arc<Self>, method: &str, params: Option<Value>, timeout: Duration) -> Reply {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.pending.lock().unwrap();
            if let Some(reason) = &pending.closed {
                return Err(reason.clone());
            }
            pending.waiters.insert(id, tx);
        }
        // The spec forbids cancelling `initialize`.
        let _waiter = WaiterGuard { conn: Arc::clone(self), id, cancel: method != "initialize" };
        let mut msg = json!({"jsonrpc": "2.0", "id": id, "method": method});
        if let Some(params) = params {
            msg["params"] = params;
        }
        let exchange = async {
            self.send(&msg).await?;
            rx.await.unwrap_or_else(|_| Err(self.hangup()))
        };
        match tokio::time::timeout(timeout, exchange).await {
            Ok(reply) => reply,
            Err(_) => Err(format!("等待 {method} 的响应超时（{}）", human_duration(timeout))),
        }
    }

    async fn notify(&self, method: &str, params: Option<Value>) -> Result<(), String> {
        let mut msg = json!({"jsonrpc": "2.0", "method": method});
        if let Some(params) = params {
            msg["params"] = params;
        }
        self.send(&msg).await
    }

    async fn send(&self, msg: &Value) -> Result<(), String> {
        let line = ascii_line(msg);
        let mut writer = self.writer.lock().await;
        let Some(stream) = writer.as_mut() else {
            return Err(self.hangup());
        };
        let written = async {
            stream.write_all(line.as_bytes()).await?;
            stream.flush().await
        }
        .await;
        written.map_err(|e| format!("连接已断开（{e}）{}", self.stderr.note()))
    }

    fn hangup(&self) -> String {
        self.pending.lock().unwrap().closed.clone().unwrap_or_else(|| "连接已断开".to_string())
    }

    fn is_closed(&self) -> bool {
        self.pending.lock().unwrap().closed.is_some()
    }

    /// Marks the connection dead and fails every waiting request; the first reason stays.
    fn close(&self, reason: String) {
        let (reason, waiters) = {
            let mut pending = self.pending.lock().unwrap();
            let reason = pending.closed.get_or_insert(reason).clone();
            (reason, std::mem::take(&mut pending.waiters))
        };
        for (_, waiter) in waiters {
            let _ = waiter.send(Err(reason.clone()));
        }
    }

    fn dispatch(self: &Arc<Self>, line: &[u8]) {
        let line = line.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(line);
        // Plenty of servers log to stdout; whatever is not JSON is not meant for Glimpse.
        let Some(msg) = parse_message(line) else {
            return;
        };
        match msg {
            Value::Array(batch) => batch.into_iter().for_each(|m| self.handle(m)),
            msg => self.handle(msg),
        }
    }

    fn handle(self: &Arc<Self>, msg: Value) {
        let id = msg.get("id").filter(|id| !id.is_null()).cloned();
        match (msg.get("method").and_then(Value::as_str), id) {
            (Some(method), Some(id)) => self.answer(id, method),
            (Some("notifications/tools/list_changed"), None) => {
                self.tools_stale.store(true, Ordering::SeqCst)
            }
            (None, Some(id)) => self.deliver(&id, &msg),
            // Progress, logging and the other notifications carry nothing the tools path uses.
            _ => {}
        }
    }

    fn deliver(&self, id: &Value, msg: &Value) {
        // Glimpse numbers its requests; a server echoing the id back as a string still counts.
        let Some(id) = id.as_u64().or_else(|| id.as_str()?.parse().ok()) else {
            return;
        };
        let waiter = self.pending.lock().unwrap().waiters.remove(&id);
        let Some(waiter) = waiter else {
            return;
        };
        let reply = match msg.get("error").filter(|e| !e.is_null()) {
            Some(error) => Err(rpc_error_text(error)),
            None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
        };
        let _ = waiter.send(reply);
    }

    fn answer(self: &Arc<Self>, id: Value, method: &str) {
        let reply = match method {
            "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
            // Glimpse shares no roots; servers then stay with the paths in their arguments.
            "roots/list" => json!({"jsonrpc": "2.0", "id": id, "result": {"roots": []}}),
            _ => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32601, "message": format!("Method not found: {method}")},
            }),
        };
        let conn = Arc::clone(self);
        // Replying from the reader could stall it behind a request that is still being written.
        tokio::spawn(async move {
            let _ = conn.send(&reply).await;
        });
    }
}

/// Removes a request's waiter however the request ends, so abandoned ids do not pile up. A
/// request still unanswered — timed out, or dropped by a caller that stopped waiting, as when the
/// user stops a reply — is cancelled at the server too, which may then stop working on it.
struct WaiterGuard {
    conn: Arc<Connection>,
    id: u64,
    cancel: bool,
}

impl Drop for WaiterGuard {
    fn drop(&mut self) {
        let unanswered = self.conn.pending.lock().unwrap().waiters.remove(&self.id).is_some();
        if !unanswered || !self.cancel || self.conn.is_closed() {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (conn, id) = (Arc::clone(&self.conn), self.id);
        runtime.spawn(async move {
            let cancel = json!({"requestId": id, "reason": "Glimpse stopped waiting"});
            let notice = conn.notify("notifications/cancelled", Some(cancel));
            let _ = tokio::time::timeout(Duration::from_secs(1), notice).await;
        });
    }
}

fn rpc_error_text(error: &Value) -> String {
    let code = error.get("code").and_then(Value::as_i64).unwrap_or_default();
    let message = error.get("message").and_then(Value::as_str).unwrap_or("（没有说明）");
    format!("服务器返回错误 {code}：{message}")
}

fn human_duration(d: Duration) -> String {
    if d.subsec_millis() == 0 {
        format!("{} 秒", d.as_secs())
    } else {
        format!("{} 毫秒", d.as_millis())
    }
}

async fn read_loop<R: AsyncRead + Unpin>(conn: Arc<Connection>, stream: R) {
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    let ended = loop {
        match read_line(&mut reader, &mut line, MAX_MESSAGE_BYTES).await {
            Ok(true) => conn.dispatch(&line),
            Ok(false) => break "连接已断开".to_string(),
            Err(e) => break format!("读取服务器输出失败（{e}）"),
        }
    };
    conn.stderr.settle(STDERR_SETTLE).await;
    conn.close(format!("{ended}{}", conn.stderr.note()));
}

/// Reads one line into `line` without its line break; `false` at the end of the stream. A line
/// longer than `max` bytes is skipped whole and comes back empty.
async fn read_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    line: &mut Vec<u8>,
    max: u64,
) -> std::io::Result<bool> {
    line.clear();
    if (&mut *reader).take(max).read_until(b'\n', line).await? == 0 {
        return Ok(false);
    }
    if line.last() != Some(&b'\n') && line.len() as u64 == max {
        while !line.is_empty() && line.last() != Some(&b'\n') {
            line.clear();
            (&mut *reader).take(max).read_until(b'\n', line).await?;
        }
        line.clear();
        return Ok(true);
    }
    while matches!(line.last(), Some(b'\n' | b'\r')) {
        line.pop();
    }
    Ok(true)
}

/// The last lines a server wrote to stderr, which is where it explains why it failed.
struct StderrTail {
    lines: std::sync::Mutex<VecDeque<String>>,
    finished: watch::Sender<bool>,
}

impl StderrTail {
    fn new() -> Arc<Self> {
        Arc::new(Self { lines: Default::default(), finished: watch::Sender::new(false) })
    }

    fn push(&self, raw: &[u8]) {
        let text = decode_console(raw);
        // Progress bars redraw with `\r`; keep what a terminal would end up showing.
        let shown = match text.rfind('\r') {
            Some(i) => &text[i + 1..],
            None => &text[..],
        };
        let shown = shown.trim_end();
        if shown.trim().is_empty() {
            return;
        }
        let shown: String = shown.chars().take(STDERR_LINE_CHARS).collect();
        let mut lines = self.lines.lock().unwrap();
        if lines.len() == STDERR_KEEP_LINES {
            lines.pop_front();
        }
        lines.push_back(shown);
    }

    fn finish(&self) {
        self.finished.send_replace(true);
    }

    /// Waits until stderr has ended, at most `max`.
    async fn settle(&self, max: Duration) {
        let mut finished = self.finished.subscribe();
        let _ = tokio::time::timeout(max, finished.wait_for(|done| *done)).await;
    }

    /// The newest line, as a progress note.
    fn last(&self) -> Option<String> {
        self.lines.lock().unwrap().back().cloned()
    }

    fn lines(&self) -> Vec<String> {
        self.lines.lock().unwrap().iter().cloned().collect()
    }

    /// The last few lines, ready to append to an error message.
    fn note(&self) -> String {
        let lines = self.lines.lock().unwrap();
        // Node prints the error above a dozen stack frames, which say nothing here.
        let mut shown: Vec<&str> = lines.iter().map(String::as_str).filter(|l| !is_stack_frame(l)).collect();
        shown.drain(..shown.len().saturating_sub(STDERR_SHOWN_LINES));
        if shown.is_empty() {
            return String::new();
        }
        format!("\n服务器输出（stderr 最后 {} 行）：\n{}", shown.len(), shown.join("\n"))
    }
}

/// `    at Module._load (node:internal/modules/cjs/loader:1227:37)`: indented, unlike a message.
fn is_stack_frame(line: &str) -> bool {
    let text = line.trim_start();
    text.len() < line.len() && text.strip_prefix("at ").is_some_and(|rest| rest.ends_with(')') || rest.contains(':'))
}

/// A line from a server as JSON. Two slips are taken in stride, since serde_json refuses both
/// and the reply would never arrive: a line in the console code page instead of UTF-8, and a
/// lone UTF-16 surrogate, which JavaScript writes when it cuts a text inside an emoji.
fn parse_message(line: &[u8]) -> Option<Value> {
    if let Ok(msg) = serde_json::from_slice::<Value>(line) {
        return Some(msg);
    }
    if !matches!(line.iter().find(|b| !b.is_ascii_whitespace()), Some(b'{' | b'[')) {
        return None;
    }
    serde_json::from_str(&without_lone_surrogates(&decode_console(line))).ok()
}

/// Replaces the `\uXXXX` escapes of unpaired UTF-16 surrogates with U+FFFD.
fn without_lone_surrogates(json: &str) -> String {
    fn unit(escape: &str) -> Option<u16> {
        let hex = escape.strip_prefix("\\u")?.get(..4)?;
        hex.bytes().all(|b| b.is_ascii_hexdigit()).then(|| u16::from_str_radix(hex, 16).ok())?
    }
    let mut out = String::with_capacity(json.len());
    let mut rest = json;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let taken = match unit(rest) {
            Some(0xD800..=0xDBFF) if matches!(rest.get(6..).and_then(unit), Some(0xDC00..=0xDFFF)) => 12,
            Some(0xD800..=0xDFFF) => {
                out.push_str("\\ufffd");
                rest = &rest[6..];
                continue;
            }
            Some(_) => 6,
            // Any other escape is two characters, the second maybe the quote it escapes.
            None => 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
        };
        out.push_str(&rest[..taken]);
        rest = &rest[taken..];
    }
    out.push_str(rest);
    out
}

/// `msg` as one line of JSON in plain ASCII. Compact JSON escapes every control character, so
/// the message never breaks the line, and a server that reads its stdin in the console code page
/// instead of UTF-8, as Python does on Windows, still gets every character intact.
fn ascii_line(msg: &Value) -> String {
    struct Ascii;
    impl serde_json::ser::Formatter for Ascii {
        fn write_string_fragment<W: ?Sized + std::io::Write>(&mut self, writer: &mut W, fragment: &str) -> std::io::Result<()> {
            let mut start = 0;
            for (i, c) in fragment.char_indices().filter(|(_, c)| !c.is_ascii()) {
                writer.write_all(fragment[start..i].as_bytes())?;
                for unit in c.encode_utf16(&mut [0; 2]) {
                    write!(writer, "\\u{unit:04x}")?;
                }
                start = i + c.len_utf8();
            }
            writer.write_all(fragment[start..].as_bytes())
        }
    }
    let mut line = Vec::new();
    msg.serialize(&mut serde_json::Serializer::with_formatter(&mut line, Ascii)).expect("a JSON value serializes");
    line.push(b'\n');
    String::from_utf8(line).expect("the line is ASCII")
}

/// Parts of a name that mark what it names as a secret.
const SECRET_WORDS: [&str; 10] =
    ["key", "token", "secret", "password", "passwd", "passphrase", "auth", "credential", "cookie", "signature"];

fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SECRET_WORDS.iter().any(|w| name.contains(w))
}

/// A flag whose value is a secret: `--api-key`, `--token=…`, or `--header` with an auth header.
pub fn secret_flag(arg: &str) -> bool {
    arg.starts_with('-') && (secret_name(arg) || arg.to_ascii_lowercase().contains("header"))
}

/// What in a server's setup is secret, longest first: the values of environment variables with a
/// secret's name or a token's look, of secret flags, and the keys and passwords in URLs. Servers
/// echo them, as `mcp-remote` prints the URL with the key it connects to.
pub fn secrets_of(args: &[String], env: &BTreeMap<String, String>) -> Vec<String> {
    let mut found = Vec::new();
    for (name, value) in env {
        if secret_name(name) || token_like(value) {
            found.push(value.trim().to_string());
        }
        found.extend(url_secrets(value));
    }
    let mut after_flag = false;
    for arg in args {
        if after_flag && !arg.starts_with('-') {
            found.push(credential(arg).to_string());
        }
        after_flag = secret_flag(arg) && !arg.contains('=');
        if let Some((_, value)) = arg.split_once('=').filter(|(flag, _)| secret_flag(flag)) {
            found.push(credential(value).to_string());
        }
        found.extend(url_secrets(arg));
    }
    found.retain(|s| worth_masking(s));
    found.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    found.dedup();
    found
}

/// Writes `***` over every secret in `text`.
pub fn mask_secrets(text: &str, secrets: &[String]) -> String {
    secrets.iter().fold(text.to_string(), |text, secret| text.replace(secret.as_str(), "***"))
}

/// The credential in a flag's value or a header line: `Authorization: Bearer X` gives `X`. A URL
/// gives nothing; its secrets are its key parameters and password.
fn credential(value: &str) -> &str {
    if value.contains("://") {
        return "";
    }
    let value = value.split_once(':').map_or(value, |(_, rest)| rest);
    value.split_whitespace().last().unwrap_or(value)
}

/// The secret query parameters and the password of a URL in `text`.
fn url_secrets(text: &str) -> Vec<String> {
    let Some((_, rest)) = text.split_once("://") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    if let Some((_, password)) = authority.rsplit_once('@').and_then(|(user, _)| user.split_once(':')) {
        found.push(password.to_string());
    }
    if let Some((_, query)) = rest.split_once('?') {
        for (_, value) in query.split(['&', '#']).filter_map(|pair| pair.split_once('=')).filter(|(name, _)| secret_name(name)) {
            found.push(value.to_string());
        }
    }
    found
}

/// A random-looking run of letters and digits, as API keys are.
fn token_like(value: &str) -> bool {
    let value = value.trim();
    value.chars().count() >= 16
        && !value.contains(char::is_whitespace)
        && !value.contains(['/', '\\'])
        && value.contains(|c: char| c.is_ascii_digit())
        && value.contains(|c: char| c.is_ascii_alphabetic())
}

/// Short values and plain words are settings rather than secrets, and masking them would garble
/// the text they turn up in.
fn worth_masking(value: &str) -> bool {
    let n = value.chars().count();
    n >= 6 && (n >= 12 || !value.chars().all(|c| c.is_ascii_alphabetic()))
}

/// Node and most servers write UTF-8, but cmd.exe and Python on a Chinese Windows write the
/// console code page (GBK), which would turn their error messages into mojibake.
fn decode_console(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::GBK.decode_without_bom_handling(raw).0.into_owned(),
    }
}

async fn collect_stderr<R: AsyncRead + Unpin>(stream: R, tail: Arc<StderrTail>) {
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    while let Ok(true) = read_line(&mut reader, &mut line, MAX_STDERR_LINE_BYTES).await {
        tail.push(&line);
    }
    tail.finish();
}

/// One running MCP server.
struct McpClient {
    name: String,
    conn: Arc<Connection>,
    instructions: Option<String>,
    /// Servers that declare no `tools` capability are not asked for any.
    has_tools: bool,
    child: Option<Mutex<Child>>,
    /// The reader and the stderr collector; they end with the client.
    tasks: Vec<JoinHandle<()>>,
}

impl McpClient {
    #[cfg(test)]
    async fn spawn(cfg: &McpServerConfig, cwd: &Path) -> Result<McpClient, String> {
        Self::spawn_with(cfg, cwd, StderrTail::new()).await
    }

    /// Starts `cfg.command` in `cwd` and completes the MCP handshake, collecting stderr into
    /// `stderr`, which the caller can watch while it starts. A server that exits or stays silent
    /// fails here, with the end of its stderr, instead of hanging.
    async fn spawn_with(cfg: &McpServerConfig, cwd: &Path, stderr: Arc<StderrTail>) -> Result<McpClient, String> {
        let failed = |e: String| format!("「{}」启动失败：{e}", cfg.name);
        let mut cmd = server_command(cfg).map_err(failed)?;
        // Python writes its pipes in the console code page otherwise, not in the UTF-8 MCP speaks;
        // a server's own setting still wins.
        cmd.env("PYTHONIOENCODING", "utf-8");
        cmd.envs(&cfg.env)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            // cmd.exe, and Node after it, would otherwise run a script of the same name in the
            // working folder in place of the program on the PATH.
            cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| failed(format!("无法运行 {}（{e}）", cfg.command.trim())))?;
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let errors = child.stderr.take().expect("stderr is piped");
        let collector = tokio::spawn(collect_stderr(errors, Arc::clone(&stderr)));
        Self::connect(&cfg.name, stdout, stdin, stderr, Some(child), vec![collector]).await
    }

    async fn connect<R, W>(
        name: &str,
        reader: R,
        writer: W,
        stderr: Arc<StderrTail>,
        child: Option<Child>,
        mut tasks: Vec<JoinHandle<()>>,
    ) -> Result<McpClient, String>
    where
        R: AsyncRead + Send + Unpin + 'static,
        W: AsyncWrite + Send + Unpin + 'static,
    {
        let conn = Arc::new(Connection::new(writer, stderr));
        tasks.push(tokio::spawn(read_loop(Arc::clone(&conn), reader)));
        let mut client = McpClient {
            name: name.to_string(),
            conn,
            instructions: None,
            has_tools: false,
            child: child.map(Mutex::new),
            tasks,
        };
        match client.initialize().await {
            Ok((instructions, has_tools)) => {
                client.instructions = instructions;
                client.has_tools = has_tools;
                Ok(client)
            }
            Err(e) => {
                let ended = client.exit_note().await;
                // A server still running here (silent, or on another protocol revision) would
                // outlive a plain drop as cmd.exe's orphaned grandchild.
                client.shutdown().await;
                Err(format!("「{name}」启动失败：{e}{ended}"))
            }
        }
    }

    /// The handshake: the server's instructions, and whether it has tools.
    async fn initialize(&self) -> Result<(Option<String>, bool), String> {
        let params = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {"name": CLIENT_NAME, "version": CLIENT_VERSION},
        });
        let result = self.conn.request("initialize", Some(params), HANDSHAKE_TIMEOUT).await?;
        let version = result.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
        if !SUPPORTED_VERSIONS.contains(&version) {
            return Err(format!(
                "服务器使用的协议版本「{version}」不受支持（Glimpse 支持 {}）",
                SUPPORTED_VERSIONS.join("、")
            ));
        }
        let instructions = result
            .get("instructions")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let has_tools = result.pointer("/capabilities/tools").is_some_and(|t| !t.is_null());
        self.conn.notify("notifications/initialized", None).await?;
        Ok((instructions, has_tools))
    }

    /// For a server that died during the handshake: how its process ended.
    async fn exit_note(&self) -> String {
        let Some(child) = &self.child else {
            return String::new();
        };
        // Still connected means the handshake timed out while the process runs on.
        if !self.conn.is_closed() {
            return self.conn.stderr.note();
        }
        let mut child = child.lock().await;
        match tokio::time::timeout(Duration::from_secs(1), child.wait()).await {
            Ok(Ok(status)) => match status.code() {
                Some(code) => format!("\n（进程已退出，退出码 {code}）"),
                None => "\n（进程已退出）".to_string(),
            },
            _ => String::new(),
        }
    }

    fn is_alive(&self) -> bool {
        !self.conn.is_closed()
    }

    /// Whether the server announced new tools since `listing` was last asked for.
    fn tools_changed(&self) -> bool {
        self.conn.tools_stale.load(Ordering::SeqCst)
    }

    async fn listing(&self) -> Result<Listing, String> {
        self.conn.tools_stale.store(false, Ordering::SeqCst);
        let tools = self.fetch_tools().await.map_err(|e| format!("「{}」列出工具失败：{e}", self.name))?;
        Ok(Listing { tools, instructions: self.instructions.clone() })
    }

    async fn fetch_tools(&self) -> Result<Vec<McpTool>, String> {
        if !self.has_tools {
            return Ok(Vec::new());
        }
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_TOOL_PAGES {
            let params = cursor.take().map(|c| json!({"cursor": c}));
            let page = self.conn.request("tools/list", params, LIST_TIMEOUT).await?;
            let listed = page.get("tools").and_then(Value::as_array).into_iter().flatten();
            tools.extend(listed.filter_map(parse_tool));
            match page.get("nextCursor").and_then(Value::as_str) {
                Some(next) if !next.is_empty() => cursor = Some(next.to_string()),
                _ => return Ok(tools),
            }
        }
        Err(format!("工具列表超过 {MAX_TOOL_PAGES} 页，服务器的分页可能有问题"))
    }

    async fn call_tool(
        &self,
        name: &str,
        arguments: Value,
        timeout: Duration,
    ) -> Result<ToolOutput, String> {
        // Models send `null` for tools without parameters; MCP wants an object.
        let arguments = if arguments.is_null() { json!({}) } else { arguments };
        let params = json!({"name": name, "arguments": arguments});
        let result = self
            .conn
            .request("tools/call", Some(params), timeout)
            .await
            .map_err(|e| format!("「{}」的工具 {name} 调用失败：{e}", self.name))?;
        Ok(render_tool_result(&result))
    }

    /// Closes stdin, which is how MCP asks a stdio server to leave, and kills the process tree
    /// if it is still there after `SHUTDOWN_GRACE`.
    async fn shutdown(&self) {
        let graceful = async {
            self.conn.writer.lock().await.take();
            if let Some(child) = &self.child {
                let _ = child.lock().await.wait().await;
            }
        };
        let exited = tokio::time::timeout(SHUTDOWN_GRACE, graceful).await.is_ok();
        self.conn.close("连接已关闭".to_string());
        if let (false, Some(child)) = (exited, &self.child) {
            kill_tree(&mut *child.lock().await).await;
        }
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
        // A client dropped without `shutdown`, such as a start given up halfway, takes its
        // server along; ending cmd.exe alone would leave the server running as an orphan.
        if let Some(child) = self.child.as_mut().map(Mutex::get_mut) {
            if matches!(child.try_wait(), Ok(None)) {
                kill_tree_now(child);
            }
        }
    }
}

fn parse_tool(raw: &Value) -> Option<McpTool> {
    let name = raw.get("name")?.as_str()?;
    if name.trim().is_empty() {
        return None;
    }
    let description = ["description", "title"]
        .iter()
        .filter_map(|key| raw.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .find(|text| !text.is_empty())
        .unwrap_or_default();
    // Model APIs reject a tool whose parameters are not an object schema.
    let mut input_schema = raw
        .get("inputSchema")
        .filter(|s| s.is_object())
        .cloned()
        .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
    if input_schema.get("type").is_none() {
        input_schema["type"] = json!("object");
    }
    Some(McpTool {
        name: name.to_string(),
        description: description.to_string(),
        input_schema,
        read_only: raw.pointer("/annotations/readOnlyHint").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// Flattens a `tools/call` result into text for the model: images, audio and binary
/// resources become one-line placeholders.
fn render_tool_result(result: &Value) -> ToolOutput {
    let mut parts: Vec<String> = Vec::new();
    let mut has_text = false;
    for item in result.get("content").and_then(Value::as_array).into_iter().flatten() {
        let field = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or_default();
        match field("type") {
            "text" => {
                has_text = true;
                parts.push(field("text").to_string());
            }
            "image" => {
                parts.push(format!("[图片 {}，{} 字节]", field("mimeType"), base64_len(field("data"))))
            }
            "audio" => {
                parts.push(format!("[音频 {}，{} 字节]", field("mimeType"), base64_len(field("data"))))
            }
            "resource" => parts.push(render_resource(&item["resource"])),
            "resource_link" => parts.push(format!("[资源链接 {}：{}]", field("name"), field("uri"))),
            other => parts.push(format!("[{other} 类型的内容]")),
        }
    }
    if !has_text {
        if let Some(structured) = result.get("structuredContent").filter(|v| !v.is_null()) {
            parts.push(structured.to_string());
        }
    }
    let text = parts.join("\n");
    ToolOutput {
        text: if text.trim().is_empty() { "（工具没有返回内容）".to_string() } else { clip_output(&text) },
        is_error: result.get("isError").and_then(Value::as_bool).unwrap_or(false),
    }
}

fn render_resource(resource: &Value) -> String {
    let field = |key: &str| resource.get(key).and_then(Value::as_str);
    let uri = field("uri").unwrap_or_default();
    match (field("text"), field("blob")) {
        (Some(text), _) => format!("[资源 {uri}]\n{text}"),
        (None, Some(blob)) => format!(
            "[资源 {uri}，{}，{} 字节]",
            field("mimeType").unwrap_or("二进制"),
            base64_len(blob)
        ),
        (None, None) => format!("[资源 {uri}]"),
    }
}

/// Size of the bytes behind base64 `data`, without decoding it.
fn base64_len(data: &str) -> usize {
    data.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=').count() * 3 / 4
}

fn clip_output(text: &str) -> String {
    let total = text.chars().count();
    if total <= MAX_OUTPUT_CHARS {
        return text.to_string();
    }
    let head: String = text.chars().take(MAX_OUTPUT_CHARS).collect();
    format!("{head}\n…（输出过长，只保留前 {MAX_OUTPUT_CHARS} 字，原文共 {total} 字）")
}

/// `npx`, `npm` and most other launchers are `.cmd` shims on Windows, which only cmd.exe can
/// start, so any command that is not an `.exe` goes through `cmd.exe /c`.
#[cfg(windows)]
fn server_command(cfg: &McpServerConfig) -> Result<Command, String> {
    let program = cfg.command.trim();
    if program.to_ascii_lowercase().ends_with(".exe") {
        let mut cmd = Command::new(program);
        cmd.args(&cfg.args);
        return Ok(cmd);
    }
    let mut cmd = Command::new("cmd.exe");
    cmd.raw_arg(format!("/d /e:on /v:off /s /c \"{}\"", cmd_line(program, &cfg.args)?));
    Ok(cmd)
}

#[cfg(not(windows))]
fn server_command(cfg: &McpServerConfig) -> Result<Command, String> {
    let mut cmd = Command::new(cfg.command.trim());
    cmd.args(&cfg.args);
    Ok(cmd)
}

/// The line `cmd.exe /s /c "…"` runs, quoted the way Rust's std quotes batch-file arguments:
/// cmd's special characters stay inside quotes, `"` is doubled rather than backslash-escaped
/// (cmd does not know `\"` and would leave the quotes there), and every `%` is defused so
/// `%PATH%` reaches the program as written.
#[cfg(windows)]
fn cmd_line(program: &str, args: &[String]) -> Result<String, String> {
    if program.contains('"') || program.ends_with('\\') {
        return Err(format!("命令 {program} 不能包含引号，也不能以反斜杠结尾"));
    }
    // Quoted, a bare name that cmd finds on the PATH makes `%~dp0` in the batch file it runs point
    // to the current folder, and `npx.cmd` then looks for npm there.
    let bare = program.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    let mut line = if bare { program.to_string() } else { format!("\"{program}\"") };
    for arg in args {
        // cmd ends the command at a line break and would drop everything after it.
        if arg.contains(['\r', '\n']) {
            return Err(format!("参数不能包含换行：{arg}"));
        }
        line.push(' ');
        push_cmd_arg(&mut line, arg);
    }
    Ok(line)
}

#[cfg(windows)]
fn push_cmd_arg(line: &mut String, arg: &str) {
    const UNQUOTED: &str = r"#$*+-./:?@\_";
    let quote = arg.is_empty()
        || arg.ends_with('\\')
        || arg.chars().any(|c| {
            (c.is_ascii() && !(c.is_ascii_alphanumeric() || UNQUOTED.contains(c))) || c.is_control()
        });
    if quote {
        line.push('"');
    }
    let mut backslashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
        } else {
            if c == '"' {
                // Backslashes before a quote are doubled, then the quote is escaped by another.
                line.extend(std::iter::repeat_n('\\', backslashes));
                line.push('"');
            } else if c == '%' {
                // `%%cd:~,%` expands to nothing, so cmd never sees a `%VAR%` pair.
                line.push_str("%%cd:~,");
            }
            backslashes = 0;
        }
        line.push(c);
    }
    if quote {
        line.extend(std::iter::repeat_n('\\', backslashes));
        line.push('"');
    }
}

async fn kill_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        if let Some(pid) = child.id() {
            // Through cmd.exe the real server is a grandchild that killing cmd alone would orphan.
            let mut taskkill = Command::new("taskkill");
            taskkill
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW);
            if let Ok(mut killer) = taskkill.spawn() {
                let _ = tokio::time::timeout(Duration::from_secs(5), killer.wait()).await;
            }
        }
    }
    let _ = child.kill().await;
}

/// `kill_tree` where nothing can be awaited: taskkill finishes on its own.
fn kill_tree_now(child: &mut Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        use std::os::windows::process::CommandExt;
        let spawned = std::process::Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        if spawned.is_ok() {
            return;
        }
    }
    let _ = child.start_kill();
}

/// The processes of the connected servers. One starts when its tools have to be listed or called
/// and stops once nothing has needed it for a while.
#[derive(Default)]
pub struct McpHub {
    slots: std::sync::Mutex<Vec<Arc<Slot>>>,
}

struct Slot {
    config: McpServerConfig,
    /// What of `config` must not show in errors and results.
    secrets: Vec<String>,
    cwd: PathBuf,
    state: std::sync::Mutex<SlotState>,
    /// Held while the process starts or stops, so callers that find it down share one start.
    launch: Mutex<()>,
    /// Ends a start that is still under way; downloading a package can take minutes.
    give_up: Notify,
}

struct SlotState {
    client: Option<Arc<McpClient>>,
    starting: bool,
    /// Set when the server was removed, switched off or changed: callers that still hold this
    /// slot must not bring it up again, since nothing would ever stop it.
    retired: bool,
    last_error: Option<String>,
    /// While a start is under way: when it began and the stderr it is collecting.
    progress: Option<(Instant, Arc<StderrTail>)>,
    /// Most recent stderr buffer kept after startup so logs remain inspectable.
    last_stderr: Option<Arc<StderrTail>>,
    /// Startup latency in milliseconds of the last launch attempt.
    last_start_ms: Option<u64>,
    /// Starts that ran to an end, so a caller can tell whether one finished while it waited.
    launches: u64,
    /// Calls under way; the server is not idle while there are any.
    calls: usize,
    last_used: Instant,
}

/// What a tool call brought back, and the server's offer when the call started the server or
/// changed its tools.
pub struct Called {
    pub output: Result<ToolOutput, String>,
    pub listing: Option<Listing>,
}

impl McpHub {
    /// Sets the servers that may run, working in `cwd`. Those whose config is unchanged keep
    /// running; changed and removed ones stop.
    pub async fn configure(&self, configs: Vec<McpServerConfig>, cwd: &Path) {
        let retired: Vec<Arc<Slot>> = {
            let mut slots = self.slots.lock().unwrap();
            let next: Vec<Arc<Slot>> = configs
                .into_iter()
                .map(|cfg| {
                    let same = slots.iter().find(|s| s.config == cfg && s.cwd == cwd).cloned();
                    same.unwrap_or_else(|| Slot::new(cfg, cwd))
                })
                .collect();
            let old = std::mem::replace(&mut *slots, next);
            old.into_iter().filter(|s| !slots.iter().any(|n| Arc::ptr_eq(n, s))).collect()
        };
        retire_slots(retired).await;
    }

    /// What `server` offers, starting it when it is down. A start under way is joined, not
    /// begun again.
    pub async fn listing(&self, server: &str) -> Result<Listing, String> {
        let slot = self.slot(server)?;
        let _busy = slot.busy();
        let listed = match slot.ensure_started().await {
            Ok((_, Some(listing))) => Ok(listing),
            Ok((client, None)) => client.listing().await,
            Err(e) => Err(e),
        };
        listed.map_err(|e| slot.mask(&e))
    }

    /// Starts `server` again from scratch and returns what it offers.
    pub async fn restart(&self, server: &str) -> Result<Listing, String> {
        self.slot(server)?.stop().await;
        self.listing(server).await
    }

    /// Stops a single running MCP server process without removing its configuration.
    pub async fn stop_server(&self, server: &str) -> Result<(), String> {
        self.slot(server)?.stop().await;
        Ok(())
    }

    /// Runs a tool, starting its server first when it is down.
    pub async fn call(&self, server: &str, tool: &str, arguments: Value) -> Called {
        let slot = match self.slot(server) {
            Ok(slot) => slot,
            Err(e) => return Called { output: Err(e), listing: None },
        };
        let _busy = slot.busy();
        let (client, mut listing) = match slot.ensure_started().await {
            Ok(started) => started,
            Err(e) => return Called { output: Err(slot.mask(&e)), listing: None },
        };
        let output = client.call_tool(tool, arguments, CALL_TIMEOUT).await;
        if let Err(e) = &output {
            if !client.is_alive() {
                slot.state.lock().unwrap().last_error = Some(e.clone());
            }
        } else if client.tools_changed() {
            listing = client.listing().await.ok().or(listing);
        }
        let output = output.map(|out| ToolOutput { text: slot.mask(&out.text), ..out }).map_err(|e| slot.mask(&e));
        Called { output, listing }
    }

    /// Stops the servers that have not been called for `idle`.
    pub async fn stop_idle(&self, idle: Duration) {
        let slots = self.slots.lock().unwrap().clone();
        futures_util::future::join_all(slots.iter().map(|s| s.stop_if_idle(idle))).await;
    }

    pub async fn stop_all(&self) {
        let slots = std::mem::take(&mut *self.slots.lock().unwrap());
        retire_slots(slots).await;
    }

    pub fn status(&self) -> Vec<ServerStatus> {
        let slots = self.slots.lock().unwrap().clone();
        slots
            .iter()
            .map(|slot| {
                let state = slot.state.lock().unwrap();
                ServerStatus {
                    name: slot.config.name.clone(),
                    starting: state.starting,
                    progress: state.progress.as_ref().map(|(since, tail)| (since.elapsed(), tail.last().map(|l| slot.mask(&l)))),
                    last_error: state.last_error.as_deref().map(|e| slot.mask(e)),
                }
            })
            .collect()
    }

    pub fn inspect(&self) -> Vec<ServerInspect> {
        let slots = self.slots.lock().unwrap().clone();
        slots
            .iter()
            .map(|slot| {
                let state = slot.state.lock().unwrap();
                let running = state.client.as_ref().is_some_and(|c| c.is_alive());
                let elapsed_ms = state.progress.as_ref().map(|(since, _)| since.elapsed().as_millis() as u64);
                let tail = state
                    .progress
                    .as_ref()
                    .map(|(_, t)| Arc::clone(t))
                    .or_else(|| state.last_stderr.clone());
                let logs = tail
                    .map(|t| t.lines().into_iter().map(|l| slot.mask(&l)).collect())
                    .unwrap_or_default();
                ServerInspect {
                    name: slot.config.name.clone(),
                    running,
                    starting: state.starting,
                    start_ms: state.last_start_ms,
                    elapsed_ms,
                    last_error: state.last_error.as_deref().map(|e| slot.mask(e)),
                    logs,
                }
            })
            .collect()
    }

    fn slot(&self, server: &str) -> Result<Arc<Slot>, String> {
        let slots = self.slots.lock().unwrap();
        slots.iter().find(|s| s.config.name == server).cloned().ok_or_else(|| format!("「{server}」没有接入，或者已经停用"))
    }
}

async fn retire_slots(slots: Vec<Arc<Slot>>) {
    futures_util::future::join_all(slots.iter().map(|s| s.retire())).await;
}

/// Counts a call as under way until it is dropped, also when the caller gives up on it.
struct Busy<'a>(&'a Slot);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.calls -= 1;
        state.last_used = Instant::now();
    }
}

impl Slot {
    fn new(config: McpServerConfig, cwd: &Path) -> Arc<Self> {
        Arc::new(Self {
            secrets: secrets_of(&config.args, &config.env),
            config,
            cwd: cwd.to_path_buf(),
            state: std::sync::Mutex::new(SlotState {
                client: None,
                starting: false,
                retired: false,
                last_error: None,
                progress: None,
                last_stderr: None,
                last_start_ms: None,
                launches: 0,
                calls: 0,
                last_used: Instant::now(),
            }),
            launch: Mutex::new(()),
            give_up: Notify::new(),
        })
    }

    fn busy(&self) -> Busy<'_> {
        self.state.lock().unwrap().calls += 1;
        Busy(self)
    }

    /// Servers echo what they were given, such as the URL with the key `mcp-remote` connects to.
    fn mask(&self, text: &str) -> String {
        mask_secrets(text, &self.secrets)
    }

    fn live_client(&self) -> Option<Arc<McpClient>> {
        self.state.lock().unwrap().client.clone().filter(|c| c.is_alive())
    }

    /// The running client. When there was none the server is started, and what it offers comes
    /// along.
    async fn ensure_started(&self) -> Result<(Arc<McpClient>, Option<Listing>), String> {
        if let Some(client) = self.live_client() {
            return Ok((client, None));
        }
        let launches = self.state.lock().unwrap().launches;
        let _launching = self.launch.lock().await;
        // Whoever held the gate before may just have started it, or failed to: callers that
        // waited through a failed start share its error instead of each trying again in turn.
        if let Some(client) = self.live_client() {
            return Ok((client, None));
        }
        {
            let state = self.state.lock().unwrap();
            if let (true, Some(e)) = (state.launches != launches, &state.last_error) {
                return Err(e.clone());
            }
        }
        // Listening before the check below, so a stop that comes at any point from here on
        // either shows there or ends this start.
        let give_up = self.give_up.notified();
        tokio::pin!(give_up);
        give_up.as_mut().enable();
        if self.state.lock().unwrap().retired {
            return Err(self.stopped());
        }
        let dead = {
            let mut state = self.state.lock().unwrap();
            state.starting = true;
            state.client.take()
        };
        let _starting = Starting(self);
        if let Some(dead) = dead {
            dead.shutdown().await;
        }
        let started = tokio::select! {
            started = self.start() => started,
            _ = &mut give_up => Err(self.stopped()),
        };
        let mut state = self.state.lock().unwrap();
        state.launches += 1;
        match started {
            Ok((client, listing)) => {
                state.client = Some(Arc::clone(&client));
                state.last_error = None;
                state.last_used = Instant::now();
                Ok((client, Some(listing)))
            }
            Err(e) => {
                state.last_error = Some(e.clone());
                Err(e)
            }
        }
    }

    fn stopped(&self) -> String {
        if self.state.lock().unwrap().retired {
            format!("「{}」已经移除或停用", self.config.name)
        } else {
            format!("「{}」还没启动完就被停下了", self.config.name)
        }
    }

    async fn start(&self) -> Result<(Arc<McpClient>, Listing), String> {
        let started_at = Instant::now();
        let stderr = StderrTail::new();
        {
            let mut state = self.state.lock().unwrap();
            state.progress = Some((started_at, Arc::clone(&stderr)));
            state.last_stderr = Some(Arc::clone(&stderr));
        }
        let res = async {
            let client = McpClient::spawn_with(&self.config, &self.cwd, stderr).await?;
            match client.listing().await {
                Ok(listing) => Ok((Arc::new(client), listing)),
                Err(e) => {
                    client.shutdown().await;
                    Err(e)
                }
            }
        }
        .await;
        self.state.lock().unwrap().last_start_ms = Some(started_at.elapsed().as_millis() as u64);
        res
    }

    async fn retire(&self) {
        self.state.lock().unwrap().retired = true;
        self.stop().await;
    }

    async fn stop(&self) {
        self.give_up.notify_waiters();
        let _launching = self.launch.lock().await;
        let client = self.state.lock().unwrap().client.take();
        if let Some(client) = client {
            client.shutdown().await;
        }
    }

    async fn stop_if_idle(&self, idle: Duration) {
        // A server that is starting is about to be used.
        let Ok(_launching) = self.launch.try_lock() else {
            return;
        };
        let client = {
            let mut state = self.state.lock().unwrap();
            if state.calls > 0 || state.last_used.elapsed() < idle {
                return;
            }
            state.client.take()
        };
        if let Some(client) = client {
            client.shutdown().await;
        }
    }
}

/// Marks a slot as starting until the attempt ends, also when its caller gives up on it.
struct Starting<'a>(&'a Slot);

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.starting = false;
        state.progress = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::time::Instant;
    use tokio::io::DuplexStream;

    /// A fake-server response line that makes it close the connection instead.
    const HANG_UP: &str = "<hang up>";
    /// Turns `stdio_server_child` into a real stdio MCP server process.
    const CHILD_ENV: &str = "GLIMPSE_MCP_TEST_SERVER";
    /// Makes that server write its process id to the file named here and then never answer,
    /// also not to its stdin closing.
    const SILENT_ENV: &str = "GLIMPSE_MCP_TEST_SILENT";
    /// Makes that server add a line to the file named here and quit before the handshake.
    const FAIL_ENV: &str = "GLIMPSE_MCP_TEST_FAIL";

    type Seen = Arc<std::sync::Mutex<Vec<Value>>>;

    /// An in-memory MCP server: `respond` sees every message the client writes and returns the
    /// raw lines to write back. All messages are recorded in the returned log.
    fn fake_server<F>(mut respond: F) -> (DuplexStream, Seen)
    where
        F: FnMut(&Value) -> Vec<String> + Send + 'static,
    {
        let (client_end, server_end) = tokio::io::duplex(1 << 20);
        let seen = Seen::default();
        let log = Arc::clone(&seen);
        tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server_end);
            let mut lines = BufReader::new(read).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let msg: Value =
                    serde_json::from_str(&line).expect("the client writes one JSON message per line");
                log.lock().unwrap().push(msg.clone());
                for out in respond(&msg) {
                    if out == HANG_UP {
                        return;
                    }
                    write.write_all(format!("{out}\n").as_bytes()).await.expect("the client reads");
                }
            }
        });
        (client_end, seen)
    }

    async fn connect_fake<F>(respond: F) -> Result<(McpClient, Seen), String>
    where
        F: FnMut(&Value) -> Vec<String> + Send + 'static,
    {
        let (stream, seen) = fake_server(respond);
        let (read, write) = tokio::io::split(stream);
        let client = McpClient::connect("demo", read, write, stderr_with(&[]), None, Vec::new()).await?;
        Ok((client, seen))
    }

    fn stderr_with(lines: &[&str]) -> Arc<StderrTail> {
        let tail = StderrTail::new();
        for line in lines {
            tail.push(line.as_bytes());
        }
        tail.finish();
        tail
    }

    fn reply(msg: &Value, result: Value) -> String {
        json!({"jsonrpc": "2.0", "id": msg["id"], "result": result}).to_string()
    }

    fn init_result(version: &str) -> Value {
        json!({
            "protocolVersion": version,
            "capabilities": {"tools": {"listChanged": true}, "logging": {}},
            "serverInfo": {"name": "demo-files", "version": "0.6.2"},
            "instructions": "Paths are relative to C:\\Users\\demo\\Documents.",
        })
    }

    fn text_result(text: &str) -> Value {
        json!({"content": [{"type": "text", "text": text}]})
    }

    /// The handshake as a typical server answers it; `None` for everything else.
    fn handshake(msg: &Value) -> Option<Vec<String>> {
        match msg["method"].as_str() {
            Some("initialize") => Some(vec![reply(msg, init_result("2025-06-18"))]),
            Some(method) if method.starts_with("notifications/") => Some(Vec::new()),
            _ => None,
        }
    }

    fn sent(seen: &Seen, method: &str) -> Vec<Value> {
        seen.lock().unwrap().iter().filter(|m| m["method"] == method).cloned().collect()
    }

    async fn eventually(what: &str, mut check: impl FnMut() -> bool) {
        for _ in 0..300 {
            if check() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("gave up waiting for {what}");
    }

    #[tokio::test]
    async fn handshake_announces_glimpse_and_keeps_the_instructions() {
        let (client, seen) = connect_fake(|msg| handshake(msg).unwrap_or_default()).await.unwrap();
        assert_eq!(client.instructions.as_deref(), Some("Paths are relative to C:\\Users\\demo\\Documents."));
        assert!(client.is_alive());

        eventually("the initialized notification", || seen.lock().unwrap().len() >= 2).await;
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen[0]["method"], "initialize");
        assert_eq!(seen[0]["params"]["protocolVersion"], "2025-06-18");
        assert_eq!(seen[0]["params"]["capabilities"], json!({}));
        assert_eq!(seen[0]["params"]["clientInfo"], json!({"name": "glimpse", "version": CLIENT_VERSION}));
        assert_eq!(seen[1], json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    }

    #[tokio::test]
    async fn handshake_refuses_an_unknown_protocol_version() {
        let err = connect_fake(|msg| match msg["method"].as_str() {
            Some("initialize") => vec![reply(msg, init_result("1999-01-01"))],
            _ => Vec::new(),
        })
        .await
        .err()
        .expect("an unknown revision is refused");
        assert!(err.starts_with("「demo」启动失败"), "{err}");
        assert!(err.contains("1999-01-01") && err.contains("2025-06-18"), "{err}");
    }

    #[tokio::test]
    async fn older_revisions_work_and_toolless_servers_are_not_asked() {
        let (client, seen) = connect_fake(|msg| match msg["method"].as_str() {
            Some("initialize") => vec![reply(
                msg,
                json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": {"resources": {}},
                    "serverInfo": {"name": "notes", "version": "1.0.0"},
                }),
            )],
            _ => Vec::new(),
        })
        .await
        .unwrap();
        assert_eq!(client.listing().await.unwrap(), Listing::default());
        assert!(sent(&seen, "tools/list").is_empty());
    }

    #[tokio::test]
    async fn tool_listing_follows_cursors() {
        let (client, seen) = connect_fake(|msg| {
            if let Some(out) = handshake(msg) {
                return out;
            }
            match (msg["method"].as_str(), msg["params"]["cursor"].as_str()) {
                (Some("tools/list"), None) => vec![reply(
                    msg,
                    json!({
                        "tools": [
                            {
                                "name": "read_file",
                                "description": "Read the complete contents of a file.",
                                "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]},
                                "annotations": {"readOnlyHint": true, "openWorldHint": false},
                            },
                            {"name": "list_directory", "title": "List a directory"},
                        ],
                        "nextCursor": "page-2",
                    }),
                )],
                (Some("tools/list"), Some("page-2")) => vec![reply(
                    msg,
                    json!({"tools": [
                        {"name": "search_files", "description": "Search by glob.", "inputSchema": {"properties": {"pattern": {"type": "string"}}}},
                        {"description": "an entry without a name is dropped"},
                    ]}),
                )],
                _ => Vec::new(),
            }
        })
        .await
        .unwrap();

        let tools = client.listing().await.unwrap().tools;
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["read_file", "list_directory", "search_files"]);
        assert_eq!(tools.iter().map(|t| t.read_only).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(tools[0].description, "Read the complete contents of a file.");
        assert_eq!(tools[0].input_schema["required"], json!(["path"]));
        assert_eq!(tools[1].description, "List a directory");
        assert_eq!(tools[1].input_schema, json!({"type": "object", "properties": {}}));
        assert_eq!(tools[2].input_schema["type"], "object");

        let lists = sent(&seen, "tools/list");
        assert_eq!(lists.len(), 2);
        assert!(lists[0].get("params").is_none());
        assert_eq!(lists[1]["params"], json!({"cursor": "page-2"}));
    }

    #[tokio::test]
    async fn a_changed_tool_list_is_noticed() {
        let mut installed = false;
        let (client, seen) = connect_fake(move |msg| {
            if let Some(out) = handshake(msg) {
                return out;
            }
            match msg["method"].as_str() {
                Some("tools/list") => {
                    let mut tools = vec![json!({"name": "fetch", "description": "Fetch a URL", "inputSchema": {"type": "object"}})];
                    if installed {
                        tools.push(json!({"name": "fetch_pdf", "description": "Fetch a PDF as text", "inputSchema": {"type": "object"}}));
                    }
                    vec![reply(msg, json!({"tools": tools}))]
                }
                Some("tools/call") => {
                    installed = true;
                    vec![
                        json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}).to_string(),
                        reply(msg, text_result("PDF support installed")),
                    ]
                }
                _ => Vec::new(),
            }
        })
        .await
        .unwrap();

        assert_eq!(client.listing().await.unwrap().tools.len(), 1);
        assert!(!client.tools_changed());
        client.call_tool("install_pdf", json!({}), Duration::from_secs(5)).await.unwrap();
        assert!(client.tools_changed());
        let tools = client.listing().await.unwrap().tools;
        assert_eq!(tools.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["fetch", "fetch_pdf"]);
        assert!(!client.tools_changed());
        assert_eq!(sent(&seen, "tools/list").len(), 2);
    }

    #[tokio::test]
    async fn tool_calls_return_text_tool_errors_and_protocol_errors() {
        let (client, seen) = connect_fake(|msg| {
            if let Some(out) = handshake(msg) {
                return out;
            }
            match msg["params"]["name"].as_str() {
                Some("read_file") => vec![reply(msg, text_result("# 周报\n本周完成了 MCP 接入。"))],
                Some("write_file") => vec![reply(
                    msg,
                    json!({
                        "content": [{"type": "text", "text": "EACCES: permission denied, open 'C:\\Windows\\notes.md'"}],
                        "isError": true,
                    }),
                )],
                _ => vec![json!({
                    "jsonrpc": "2.0",
                    "id": msg["id"],
                    "error": {"code": -32602, "message": "Unknown tool: delete_everything"},
                })
                .to_string()],
            }
        })
        .await
        .unwrap();

        let read = client
            .call_tool("read_file", json!({"path": "C:\\Users\\demo\\周报.md"}), Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(read, ToolOutput { text: "# 周报\n本周完成了 MCP 接入。".into(), is_error: false });

        let denied = client
            .call_tool("write_file", json!({"path": "C:\\Windows\\notes.md", "content": "x"}), Duration::from_secs(5))
            .await
            .unwrap();
        assert!(denied.is_error);
        assert!(denied.text.starts_with("EACCES"));

        let err = client.call_tool("delete_everything", Value::Null, Duration::from_secs(5)).await.unwrap_err();
        assert!(err.contains("「demo」的工具 delete_everything"), "{err}");
        assert!(err.contains("-32602") && err.contains("Unknown tool"), "{err}");

        let calls = sent(&seen, "tools/call");
        assert_eq!(calls[0]["params"], json!({"name": "read_file", "arguments": {"path": "C:\\Users\\demo\\周报.md"}}));
        assert_eq!(calls[2]["params"]["arguments"], json!({}));
    }

    #[tokio::test]
    async fn requests_from_the_server_get_answers() {
        let mut call: Option<Value> = None;
        let mut answers = 0;
        let (client, seen) = connect_fake(move |msg| {
            if let Some(out) = handshake(msg) {
                return out;
            }
            if msg["method"] == "tools/call" {
                call = Some(msg.clone());
                return vec![
                    json!({"jsonrpc": "2.0", "id": 7, "method": "ping"}).to_string(),
                    json!({"jsonrpc": "2.0", "id": "roots-1", "method": "roots/list"}).to_string(),
                    json!({"jsonrpc": "2.0", "id": 8, "method": "sampling/createMessage", "params": {"messages": [], "maxTokens": 100}}).to_string(),
                ];
            }
            answers += 1;
            match (answers, &call) {
                (3, Some(call)) => vec![reply(call, text_result("probed"))],
                _ => Vec::new(),
            }
        })
        .await
        .unwrap();

        let out = client.call_tool("probe", json!({}), Duration::from_secs(5)).await.unwrap();
        assert_eq!(out.text, "probed");
        let seen = seen.lock().unwrap().clone();
        let answer = |id: Value| {
            seen.iter().find(|m| m["id"] == id && m.get("method").is_none()).cloned().expect("answered")
        };
        assert_eq!(answer(json!(7))["result"], json!({}));
        assert_eq!(answer(json!("roots-1"))["result"], json!({"roots": []}));
        assert_eq!(answer(json!(8))["error"]["code"], -32601);
    }

    #[tokio::test]
    async fn log_lines_on_stdout_are_skipped() {
        let (client, _) = connect_fake(|msg| match msg["method"].as_str() {
            Some("initialize") => vec![
                "Secure MCP Filesystem Server running on stdio".into(),
                String::new(),
                "{\"partial\": ".into(),
                "[INFO] Allowed directories: [ 'C:\\\\Users\\\\demo' ]".into(),
                // Some Windows tools start their output with a byte-order mark.
                format!("\u{feff}{}", reply(msg, init_result("2025-06-18"))),
            ],
            Some("tools/call") => vec!["npm WARN deprecated glob@7.2.3".into(), reply(msg, text_result("ok"))],
            _ => Vec::new(),
        })
        .await
        .unwrap();
        let out = client.call_tool("anything", json!({}), Duration::from_secs(5)).await.unwrap();
        assert_eq!(out.text, "ok");
    }

    #[tokio::test]
    async fn responses_reach_their_own_requests() {
        let mut parked: Option<Value> = None;
        let (client, _) = connect_fake(move |msg| {
            if let Some(out) = handshake(msg) {
                return out;
            }
            match msg["params"]["name"].as_str() {
                Some("slow_search") => {
                    parked = Some(msg.clone());
                    Vec::new()
                }
                Some("quick_lookup") => {
                    let slow = parked.take().expect("slow_search arrived first");
                    vec![reply(msg, text_result("quick result")), reply(&slow, text_result("slow result"))]
                }
                _ => Vec::new(),
            }
        })
        .await
        .unwrap();

        let slow = client.call_tool("slow_search", json!({}), Duration::from_secs(5));
        let quick = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            client.call_tool("quick_lookup", json!({}), Duration::from_secs(5)).await
        };
        let (slow, quick) = tokio::join!(slow, quick);
        assert_eq!(slow.unwrap().text, "slow result");
        assert_eq!(quick.unwrap().text, "quick result");
    }

    #[tokio::test]
    async fn a_silent_server_times_out_and_is_asked_to_cancel() {
        let mut stuck: Option<Value> = None;
        let (client, seen) = connect_fake(move |msg| {
            if let Some(out) = handshake(msg) {
                return out;
            }
            match msg["params"]["name"].as_str() {
                Some("render_video") => {
                    stuck = Some(msg.clone());
                    Vec::new()
                }
                // The late answer to the abandoned call comes first and must go nowhere.
                _ => {
                    let mut out: Vec<String> =
                        stuck.take().map(|s| reply(&s, text_result("too late"))).into_iter().collect();
                    out.push(reply(msg, text_result("echo")));
                    out
                }
            }
        })
        .await
        .unwrap();

        let started = Instant::now();
        let err = client.call_tool("render_video", json!({}), Duration::from_millis(300)).await.unwrap_err();
        assert!(started.elapsed() >= Duration::from_millis(300));
        assert!(err.contains("tools/call") && err.contains("超时") && err.contains("300 毫秒"), "{err}");
        assert_eq!(client.call_tool("echo", json!({}), Duration::from_secs(5)).await.unwrap().text, "echo");
        assert!(client.is_alive());
        let cancels = cancelled(&seen, 1).await;
        assert_eq!(cancels[0]["params"]["requestId"], sent(&seen, "tools/call")[0]["id"]);

        // A caller that stops waiting, as when the user stops the reply, cancels the call too.
        let given_up = client.call_tool("render_video", json!({}), Duration::from_secs(30));
        assert!(tokio::time::timeout(Duration::from_millis(100), given_up).await.is_err());
        let cancels = cancelled(&seen, 2).await;
        assert_eq!(cancels[1]["params"]["requestId"], sent(&seen, "tools/call")[2]["id"]);
        assert_eq!(client.call_tool("echo", json!({}), Duration::from_secs(5)).await.unwrap().text, "echo");
    }

    /// The cancellations the server got, once there are `count` of them.
    async fn cancelled(seen: &Seen, count: usize) -> Vec<Value> {
        for _ in 0..100 {
            let cancels = sent(seen, "notifications/cancelled");
            if cancels.len() >= count {
                assert_eq!(cancels.len(), count, "{cancels:?}");
                return cancels;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the server got {} cancellations, not {count}", sent(seen, "notifications/cancelled").len());
    }

    #[tokio::test]
    async fn a_hang_up_fails_waiting_requests_at_once_with_stderr() {
        let (stream, _) = fake_server(|msg| handshake(msg).unwrap_or_else(|| vec![HANG_UP.to_string()]));
        let (read, write) = tokio::io::split(stream);
        let stderr = stderr_with(&[
            "Error: Cannot find module 'C:\\Users\\demo\\AppData\\Roaming\\npm\\node_modules\\@modelcontextprotocol\\server-github\\dist\\index.js'",
            "    at Module._resolveFilename (node:internal/modules/cjs/loader:1225:15)",
        ]);
        let client = McpClient::connect("github", read, write, stderr, None, Vec::new()).await.unwrap();

        let started = Instant::now();
        let err = client
            .call_tool("create_issue", json!({"title": "登录页白屏"}), Duration::from_secs(30))
            .await
            .unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5), "failed only after {:?}", started.elapsed());
        assert!(err.contains("连接已断开") && err.contains("Cannot find module"), "{err}");
        assert!(err.contains("stderr 最后 1 行") && !err.contains("Module._resolveFilename"), "{err}");
        assert!(!client.is_alive());

        let started = Instant::now();
        let again = client.listing().await.unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(again.contains("连接已断开"), "{again}");
    }

    #[tokio::test]
    async fn shutdown_closes_the_stream_and_ends_the_client() {
        let (client, seen) = connect_fake(|msg| handshake(msg).unwrap_or_default()).await.unwrap();
        client.shutdown().await;
        assert!(!client.is_alive());
        let err = client.call_tool("echo", json!({}), Duration::from_secs(5)).await.unwrap_err();
        assert!(err.contains("连接已关闭"), "{err}");
        assert!(sent(&seen, "tools/call").is_empty());
    }

    #[test]
    fn tool_results_render_every_content_kind() {
        let out = render_tool_result(&json!({"content": [
            {"type": "text", "text": "找到 2 个文件："},
            {"type": "image", "data": "iVBORw0KGgo=", "mimeType": "image/png"},
            {"type": "audio", "data": "UklGRiQAAABXQVZF", "mimeType": "audio/wav"},
            {"type": "resource", "resource": {"uri": "file:///C:/notes/todo.md", "mimeType": "text/markdown", "text": "- 买牛奶\n- 回邮件"}},
            {"type": "resource", "resource": {"uri": "file:///C:/notes/scan.pdf", "mimeType": "application/pdf", "blob": "JVBERi0xLjQK"}},
            {"type": "resource_link", "uri": "file:///C:/notes/plan.md", "name": "plan.md"},
        ]}));
        assert!(!out.is_error);
        assert_eq!(
            out.text,
            "找到 2 个文件：\n[图片 image/png，8 字节]\n[音频 audio/wav，12 字节]\n[资源 file:///C:/notes/todo.md]\n- 买牛奶\n- 回邮件\n[资源 file:///C:/notes/scan.pdf，application/pdf，9 字节]\n[资源链接 plan.md：file:///C:/notes/plan.md]"
        );
    }

    #[test]
    fn structured_content_stands_in_only_without_text() {
        let structured = json!({"city": "南京", "temperature": 21.5});
        let alone = render_tool_result(&json!({"content": [], "structuredContent": structured}));
        assert_eq!(serde_json::from_str::<Value>(&alone.text).unwrap(), structured);
        let with_text = render_tool_result(&json!({
            "content": [{"type": "text", "text": "南京 21.5°C"}],
            "structuredContent": structured,
        }));
        assert_eq!(with_text.text, "南京 21.5°C");
        assert_eq!(render_tool_result(&json!({"content": []})).text, "（工具没有返回内容）");
    }

    #[test]
    fn long_output_is_cut_with_a_note() {
        let out = render_tool_result(&text_result(&"据".repeat(125_000)));
        assert!(out.text.starts_with(&"据".repeat(100_000)));
        assert!(!out.text.starts_with(&"据".repeat(100_001)));
        assert!(out.text.ends_with("…（输出过长，只保留前 100000 字，原文共 125000 字）"));
        let short = render_tool_result(&text_result(&"据".repeat(100_000)));
        assert_eq!(short.text.chars().count(), 100_000);
    }

    #[test]
    fn exposed_names_keep_clean_names_as_they_are() {
        assert_eq!(exposed_name("filesystem", "read_file"), "mcp__filesystem__read_file");
        assert_eq!(exposed_name("github", "create-issue"), "mcp__github__create-issue");
    }

    fn is_valid_tool_name(name: &str) -> bool {
        !name.is_empty()
            && name.len() <= 64
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    }

    #[test]
    fn exposed_names_replace_odd_characters_and_stay_apart() {
        let dotted = exposed_name("my server", "files.read");
        assert!(dotted.starts_with("mcp__my_server__files_read_"), "{dotted}");
        assert_eq!(dotted.len(), "mcp__my_server__files_read_".len() + 8);
        assert!(is_valid_tool_name(&dotted));

        let files = exposed_name("文件", "读取");
        let data = exposed_name("数据", "读取");
        assert_ne!(files, data);
        assert!(is_valid_tool_name(&files) && is_valid_tool_name(&data));
        assert_eq!(exposed_name("文件", "读取"), files);
        assert_ne!(exposed_name("my.server", "x"), exposed_name("my_server", "x"));
    }

    #[test]
    fn exposed_names_are_cut_to_64_with_a_stable_hash() {
        let server = "enterprise-knowledge-base-connector";
        let filters = exposed_name(server, "search_documents_by_semantic_similarity_with_filters");
        let facets = exposed_name(server, "search_documents_by_semantic_similarity_with_facets");
        assert_eq!(filters.len(), 64);
        assert_eq!(facets.len(), 64);
        assert_ne!(filters, facets);
        assert!(filters.starts_with("mcp__enterprise-knowledge-base-connector__search_"));
        assert!(is_valid_tool_name(&filters));
        assert_eq!(exposed_name(server, "search_documents_by_semantic_similarity_with_filters"), filters);
    }

    #[test]
    fn exposed_names_do_not_collide_across_many_servers_and_tools() {
        let servers: Vec<String> = ["filesystem", "github", "文件", "数据", "my server", "my_server", "my.server"]
            .iter()
            .map(|s| s.to_string())
            .chain(["x".repeat(70), "x".repeat(71)])
            .collect();
        let tools: Vec<String> = ["read", "read_file", "读", "写", "get.item", "get_item", "get-item"]
            .iter()
            .map(|t| t.to_string())
            .chain(["y".repeat(60), "y".repeat(61)])
            .collect();
        let mut names = HashSet::new();
        for server in &servers {
            for tool in &tools {
                let name = exposed_name(server, tool);
                assert!(is_valid_tool_name(&name), "{name}");
                names.insert(name);
            }
        }
        assert_eq!(names.len(), servers.len() * tools.len());
    }

    #[test]
    fn import_reads_a_claude_desktop_config() {
        let import = parse_import(
            r#"{
              "globalShortcut": "Ctrl+Space",
              "mcpServers": {
                "filesystem": {
                  "command": "npx",
                  "args": ["-y", "@modelcontextprotocol/server-filesystem", "C:\\Users\\demo\\Desktop", "C:\\Users\\demo\\Downloads"]
                },
                "github": {
                  "command": "npx",
                  "args": ["-y", "@modelcontextprotocol/server-github"],
                  "env": {"GITHUB_PERSONAL_ACCESS_TOKEN": "<token>"}
                },
                "fetch": {"command": "uvx", "args": ["mcp-server-fetch"], "disabled": true}
              }
            }"#,
        )
        .unwrap();
        assert!(import.skipped.is_empty());
        assert_eq!(import.servers.len(), 3);
        let server = |name: &str| import.servers.iter().find(|s| s.name == name).unwrap().clone();
        assert_eq!(
            server("filesystem"),
            McpServerConfig {
                name: "filesystem".into(),
                command: "npx".into(),
                args: vec![
                    "-y".into(),
                    "@modelcontextprotocol/server-filesystem".into(),
                    "C:\\Users\\demo\\Desktop".into(),
                    "C:\\Users\\demo\\Downloads".into(),
                ],
                env: BTreeMap::new(),
                enabled: true,
            }
        );
        assert_eq!(server("github").env["GITHUB_PERSONAL_ACCESS_TOKEN"], "<token>");
        assert!(!server("fetch").enabled);
    }

    #[test]
    fn import_takes_a_bare_map_and_vscode_servers() {
        let bare = parse_import(
            r#"{"time": {"command": "uvx", "args": ["mcp-server-time", "--local-timezone=Asia/Shanghai"], "env": {"PORT": 3000, "DEBUG": true}}}"#,
        )
        .unwrap();
        assert_eq!(bare.servers.len(), 1);
        assert_eq!(bare.servers[0].name, "time");
        assert_eq!(bare.servers[0].env["PORT"], "3000");
        assert_eq!(bare.servers[0].env["DEBUG"], "true");

        let vscode = parse_import(
            r#"{"servers": {"memory": {"type": "stdio", "command": "npx", "args": ["-y", "@modelcontextprotocol/server-memory"]}}}"#,
        )
        .unwrap();
        assert_eq!(vscode.servers[0].name, "memory");
        assert_eq!(vscode.servers[0].args, ["-y", "@modelcontextprotocol/server-memory"]);
    }

    #[test]
    fn import_skips_remote_servers_by_name() {
        let import = parse_import(
            r#"{"mcpServers": {
                "local": {"command": "node", "args": ["C:\\tools\\weather-server\\index.js"]},
                "linear": {"url": "https://mcp.linear.app/sse"},
                "notion": {"type": "http", "url": "https://mcp.notion.com/mcp"},
                "legacy": {"type": "sse", "url": "http://localhost:3001/sse"},
                "windsurf": {"serverUrl": "https://example.com/mcp"}
            }}"#,
        )
        .unwrap();
        assert_eq!(import.servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["local"]);
        let mut skipped = import.skipped.clone();
        skipped.sort();
        assert_eq!(skipped, ["legacy", "linear", "notion", "windsurf"]);
    }

    #[test]
    fn import_says_what_is_wrong() {
        let err = |json: &str| parse_import(json).unwrap_err();
        assert!(err("{mcpServers: }").contains("不是有效的 JSON"));
        assert!(err("[]").contains("mcpServers"));
        assert!(err(r#"{"command": "npx", "args": ["-y", "pkg"]}"#).contains("带上名字"));
        assert!(err(r#"{"mcpServers": {"x": "npx -y pkg"}}"#).contains("「x」的配置不是对象"));
        assert!(err(r#"{"mcpServers": {"x": {"args": []}}}"#).contains("「x」缺少 command"));
        assert!(err(r#"{"mcpServers": {"x": {"command": "npx", "args": "-y pkg"}}}"#).contains("「x」的 args 应该是数组"));
        assert!(err(r#"{"mcpServers": {"x": {"command": "npx", "args": [["-y"]]}}}"#).contains("只能包含字符串"));
        assert!(err(r#"{"mcpServers": {"x": {"command": "npx", "env": {"A": {"b": 1}}}}}"#).contains("环境变量 A"));
    }

    #[test]
    fn configs_fill_in_defaults() {
        let cfg: McpServerConfig = serde_json::from_str(r#"{"name": "fs", "command": "npx"}"#).unwrap();
        assert!(cfg.args.is_empty() && cfg.env.is_empty() && cfg.enabled);
    }

    #[tokio::test]
    async fn overlong_lines_are_skipped_whole() {
        let data = format!("short\n{}\nafter\r\nlast", "x".repeat(100));
        let mut reader = BufReader::new(data.as_bytes());
        let mut line = Vec::new();
        let mut got = Vec::new();
        while read_line(&mut reader, &mut line, 32).await.unwrap() {
            got.push(String::from_utf8(line.clone()).unwrap());
        }
        assert_eq!(got, ["short", "", "after", "last"]);
    }

    #[tokio::test]
    async fn stderr_keeps_the_latest_lines_in_readable_text() {
        let (mut writer, reader) = tokio::io::duplex(1 << 16);
        let tail = StderrTail::new();
        let collector = tokio::spawn(collect_stderr(reader, Arc::clone(&tail)));
        for i in 0..50 {
            writer.write_all(format!("npm notice line {i}\n").as_bytes()).await.unwrap();
        }
        let (gbk, _, _) = encoding_rs::GBK.encode("'uvx' 不是内部或外部命令，也不是可运行的程序");
        writer.write_all(&gbk).await.unwrap();
        writer.write_all(b"\r\n\r\ndownloading 10%\rdownloading 100%\n").await.unwrap();
        drop(writer);
        collector.await.unwrap();

        let lines = tail.lines();
        assert_eq!(lines.len(), STDERR_KEEP_LINES);
        assert_eq!(lines[0], "npm notice line 12");
        assert_eq!(lines[lines.len() - 2], "'uvx' 不是内部或外部命令，也不是可运行的程序");
        assert_eq!(lines[lines.len() - 1], "downloading 100%");
        let note = tail.note();
        assert!(note.contains("stderr 最后 12 行") && note.ends_with("downloading 100%"), "{note}");

        let started = Instant::now();
        tail.settle(Duration::from_secs(5)).await;
        assert!(started.elapsed() < Duration::from_secs(1), "stderr already ended");
    }

    #[tokio::test]
    async fn stack_frames_are_left_out_of_the_note() {
        let (mut writer, reader) = tokio::io::duplex(1 << 16);
        let tail = StderrTail::new();
        let collector = tokio::spawn(collect_stderr(reader, Arc::clone(&tail)));
        let node = "node:internal/modules/cjs/loader:1228\n  throw err;\n  ^\n\nError: Cannot find module 'C:\\demo\\npm-cli.js'\n    at Module._resolveFilename (node:internal/modules/cjs/loader:1225:15)\n    at node:internal/main/run_main_module:28:49 {\n  code: 'MODULE_NOT_FOUND'\n}\nat least one root folder is required: pass it as an argument\n";
        writer.write_all(node.as_bytes()).await.unwrap();
        drop(writer);
        collector.await.unwrap();
        let note = tail.note();
        assert!(note.contains("Error: Cannot find module") && note.contains("code: 'MODULE_NOT_FOUND'"), "{note}");
        assert!(note.contains("at least one root folder is required"), "{note}");
        assert!(!note.contains("_resolveFilename") && !note.contains("run_main_module"), "{note}");
    }

    #[test]
    fn the_hub_can_live_in_tauri_state() {
        fn send_sync<T: Send + Sync + 'static>() {}
        fn send<F: Send>(_: &F) {}
        send_sync::<McpHub>();
        let hub = McpHub::default();
        send(&hub.configure(Vec::new(), Path::new(".")));
        send(&hub.restart("fs"));
        send(&hub.call("fs", "read_file", json!({})));
        send(&hub.stop_idle(Duration::from_secs(1)));
        send(&hub.stop_all());
    }

    /// Not a test of its own: the spawn tests start this test binary again with `CHILD_ENV`
    /// set, and then it serves MCP on the process's real stdin and stdout.
    #[test]
    fn stdio_server_child() {
        if std::env::var_os(CHILD_ENV).is_some() {
            serve_stdio();
        }
    }

    fn serve_stdio() -> ! {
        use std::io::{BufRead, Write};
        let mut out = std::io::stdout();
        let mut err = std::io::stderr();
        if let Some(path) = std::env::var_os(SILENT_ENV) {
            std::fs::write(path, std::process::id().to_string()).unwrap();
            // Bounded, so a failing test does not leave it behind for good.
            std::thread::sleep(Duration::from_secs(120));
            std::process::exit(0);
        }
        if let Some(path) = std::env::var_os(FAIL_ENV) {
            let mut log = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
            writeln!(log, "start").unwrap();
            writeln!(err, "demo server: cannot start with {}", std::env::var("DEMO_TOKEN").unwrap_or_default()).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            std::process::exit(1);
        }
        writeln!(err, "demo server: listening on stdio").unwrap();
        // Also ends any half line libtest printed before running the test.
        writeln!(out, "demo server banner, not JSON").unwrap();
        out.flush().unwrap();
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
            let params = &msg["params"];
            let result = match msg["method"].as_str() {
                Some("initialize") => init_result("2025-06-18"),
                Some("tools/list") => {
                    let tools = ["echo", "argv", "pid", "crash"].map(|name| {
                        json!({"name": name, "description": format!("demo {name}"), "inputSchema": {"type": "object"}})
                    });
                    json!({"tools": tools})
                }
                Some("tools/call") => match params["name"].as_str() {
                    Some("echo") => text_result(&format!("echo: {}", params["arguments"]["text"].as_str().unwrap_or_default())),
                    Some("argv") => text_result(&json!(std::env::args().skip(1).collect::<Vec<_>>()).to_string()),
                    Some("pid") => text_result(&std::process::id().to_string()),
                    Some("env") => text_result(&std::env::var(params["arguments"]["name"].as_str().unwrap_or("-")).unwrap_or_default()),
                    Some("surrogate") => {
                        // A JavaScript server that cut an emoji in half.
                        let text = r#"{"type":"text","text":"cut \ud83d"}"#;
                        writeln!(out, r#"{{"jsonrpc":"2.0","id":{},"result":{{"content":[{text}]}}}}"#, msg["id"]).unwrap();
                        out.flush().unwrap();
                        continue;
                    }
                    Some("gbk") => {
                        let line = format!(r#"{{"jsonrpc":"2.0","id":{},"result":{{"content":[{{"type":"text","text":"收到"}}]}}}}"#, msg["id"]);
                        out.write_all(&encoding_rs::GBK.encode(&line).0).unwrap();
                        out.write_all(b"\n").unwrap();
                        out.flush().unwrap();
                        continue;
                    }
                    _ => {
                        writeln!(err, "demo server: crashing on purpose").unwrap();
                        std::process::exit(3);
                    }
                },
                _ => continue,
            };
            writeln!(out, "{}", json!({"jsonrpc": "2.0", "id": msg["id"], "result": result})).unwrap();
            out.flush().unwrap();
        }
        writeln!(err, "demo server: stdin closed, bye").unwrap();
        std::process::exit(0)
    }

    /// libtest names leave out the crate: `mcp::tests::…` here, `engine::mcp::tests::…` in the app.
    #[cfg(windows)]
    fn child_test_name() -> String {
        let module = module_path!().split_once("::").map_or(module_path!(), |(_, rest)| rest);
        format!("{module}::stdio_server_child")
    }

    #[cfg(windows)]
    fn cwd() -> PathBuf {
        std::env::temp_dir()
    }

    /// This test binary as a server. With `--exact`, the extra arguments libtest reads as test
    /// filters match no test.
    #[cfg(windows)]
    fn child_config(name: &str, through_cmd: bool, extra_args: &[&str]) -> McpServerConfig {
        let mut command = std::env::current_exe().expect("test binary path").to_string_lossy().into_owned();
        if through_cmd {
            // Without `.exe` the command goes through cmd.exe, which finds the binary via PATHEXT.
            command.truncate(command.len() - ".exe".len());
        }
        let mut args = vec!["--exact".to_string(), child_test_name(), "--nocapture".to_string()];
        args.extend(extra_args.iter().map(|a| a.to_string()));
        McpServerConfig {
            name: name.into(),
            command,
            args,
            env: BTreeMap::from([(CHILD_ENV.to_string(), "1".to_string())]),
            enabled: true,
        }
    }

    #[cfg(windows)]
    #[test]
    fn cmd_lines_quote_like_std_does_for_batch_files() {
        let args: Vec<String> = ["-y", "@modelcontextprotocol/server-filesystem", "C:\\Users\\demo\\My Notes", "50%", "a\"b", "", "C:\\trail\\"]
            .map(String::from)
            .to_vec();
        assert_eq!(
            cmd_line("npx", &args).unwrap(),
            r#"npx -y @modelcontextprotocol/server-filesystem "C:\Users\demo\My Notes" "50%%cd:~,%" "a""b" "" "C:\trail\\""#
        );
        assert_eq!(cmd_line(r"C:\Program Files\nodejs\npx.cmd", &[]).unwrap(), r#""C:\Program Files\nodejs\npx.cmd""#);
        assert!(cmd_line("npx", &["line\nbreak".to_string()]).unwrap_err().contains("换行"));
        assert!(cmd_line("C:\\tools\\", &[]).is_err());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_server_that_quits_at_once_fails_fast_with_its_stderr() {
        let cfg = McpServerConfig {
            name: "broken".into(),
            command: "cmd.exe".into(),
            args: vec!["/C".into(), "echo 正在启动服务器 & echo boom: missing API_KEY 1>&2 & exit /b 1".into()],
            env: BTreeMap::new(),
            enabled: true,
        };
        let started = Instant::now();
        let outcome = tokio::time::timeout(Duration::from_secs(15), McpClient::spawn(&cfg, &cwd())).await.expect("no hang");
        let err = outcome.err().expect("the handshake fails");
        assert!(started.elapsed() < Duration::from_secs(10), "took {:?}", started.elapsed());
        assert!(err.starts_with("「broken」启动失败：连接已断开"), "{err}");
        assert!(err.contains("boom: missing API_KEY"), "{err}");
        assert!(err.contains("退出码 1"), "{err}");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_missing_program_is_reported() {
        let mut cfg = McpServerConfig {
            name: "ghost".into(),
            command: "glimpse-no-such-mcp-server".into(),
            args: vec!["--stdio".into()],
            env: BTreeMap::new(),
            enabled: true,
        };
        let err = McpClient::spawn(&cfg, &cwd()).await.err().expect("cmd cannot find it");
        assert!(err.starts_with("「ghost」启动失败"), "{err}");
        assert!(err.contains("glimpse-no-such-mcp-server"), "cmd's own message: {err}");

        cfg.command = "C:\\glimpse-missing\\server.exe".into();
        let err = McpClient::spawn(&cfg, &cwd()).await.err().expect("nothing to run");
        assert!(err.contains("无法运行 C:\\glimpse-missing\\server.exe"), "{err}");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_spawned_server_works_over_real_pipes_and_leaves_when_stdin_closes() {
        let client = McpClient::spawn(&child_config("demo", false, &[]), &cwd()).await.unwrap();
        assert_eq!(client.listing().await.unwrap().tools.len(), 4);
        let out = client
            .call_tool("echo", json!({"text": "周五下午三点开会"}), Duration::from_secs(10))
            .await
            .unwrap();
        assert_eq!(out.text, "echo: 周五下午三点开会");
        eventually("the server's stderr", || client.conn.stderr.lines().iter().any(|l| l == "demo server: listening on stdio")).await;

        client.shutdown().await;
        assert!(!client.is_alive());
        eventually("a clean exit", || client.conn.stderr.lines().iter().any(|l| l == "demo server: stdin closed, bye")).await;
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn the_cmd_wrapper_passes_arguments_through_verbatim() {
        let tricky = [
            "hello world",
            "a&b|c<d>e^f",
            "50%",
            "%PATH%",
            "say \"hi\"",
            "C:\\dir with space\\",
            "",
            "中文 参数",
            "!bang!",
            "(paren)",
            "{\"path\":\"C:\\\\x\",\"n\":1}",
            "x\\\"y",
            "trail\\",
        ];
        let client = McpClient::spawn(&child_config("args", true, &tricky), &cwd()).await.unwrap();
        let out = client.call_tool("argv", json!({}), Duration::from_secs(10)).await.unwrap();
        let argv: Vec<String> = serde_json::from_str(&out.text).unwrap();
        let passed: Vec<&str> = argv[argv.len() - tricky.len()..].iter().map(String::as_str).collect();
        assert_eq!(passed, tricky);
        client.shutdown().await;
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn the_hub_starts_servers_on_demand_and_stops_idle_ones() {
        let hub = McpHub::default();
        let direct = child_config("demo", false, &[]);
        let wrapped = child_config("demo-cmd", true, &[]);
        let broken = McpServerConfig {
            name: "broken".into(),
            command: "cmd.exe".into(),
            args: vec!["/c".into(), "echo boom: GITHUB_TOKEN is not set 1>&2 & exit /b 1".into()],
            env: BTreeMap::new(),
            enabled: true,
        };
        hub.configure(vec![direct.clone(), wrapped.clone(), broken], &cwd()).await;
        let down = |name: &str, last_error: Option<String>| ServerStatus { name: name.into(), starting: false, progress: None, last_error };
        assert_eq!(hub.status(), [down("demo", None), down("demo-cmd", None), down("broken", None)]);

        // The first call starts the server and brings its tools along; later ones reuse it.
        let first = hub.call("demo", "echo", json!({"text": "你好，Glimpse"})).await;
        assert_eq!(first.output.unwrap().text, "echo: 你好，Glimpse");
        let listing = first.listing.expect("the call started the server");
        assert_eq!(listing.tools.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["echo", "argv", "pid", "crash"]);
        assert_eq!(listing.instructions.as_deref(), Some("Paths are relative to C:\\Users\\demo\\Documents."));
        let pid = || async { hub.call("demo", "pid", json!({})).await.output.unwrap().text };
        let first_pid = pid().await;
        let second = hub.call("demo", "pid", json!({})).await;
        assert_eq!(second.output.unwrap().text, first_pid);
        assert_eq!(second.listing, None);

        // A crash fails the call in flight; the next call starts the server again.
        let crash = hub.call("demo", "crash", json!({})).await.output.unwrap_err();
        assert!(crash.contains("连接已断开") && crash.contains("crashing on purpose"), "{crash}");
        assert_eq!(hub.status()[0].last_error.as_deref(), Some(crash.as_str()));
        let second_pid = pid().await;
        assert_ne!(second_pid, first_pid);
        assert_eq!(hub.status()[0].last_error, None);

        // Idle servers stop, busy and recently used ones stay.
        hub.stop_idle(Duration::from_secs(60)).await;
        assert_eq!(pid().await, second_pid);
        hub.stop_idle(Duration::ZERO).await;
        let third_pid = pid().await;
        assert_ne!(third_pid, second_pid);

        assert_eq!(hub.restart("demo-cmd").await.unwrap().tools.len(), 4);
        let err = hub.restart("broken").await.unwrap_err();
        assert!(err.contains("GITHUB_TOKEN"), "{err}");
        assert_eq!(hub.status()[2], down("broken", Some(err)));

        // An unchanged config keeps its process; dropped servers stop.
        let removed = hub.slot("demo-cmd").unwrap();
        hub.configure(vec![direct], &cwd()).await;
        assert_eq!(pid().await, third_pid);
        assert_eq!(hub.status().len(), 1);
        assert!(removed.ensure_started().await.err().unwrap().contains("已经移除或停用"));
        assert!(hub.call("demo-cmd", "echo", json!({})).await.output.unwrap_err().contains("没有接入"));

        hub.stop_all().await;
        assert!(hub.status().is_empty());
        assert!(hub.call("demo", "echo", json!({"text": "x"})).await.output.is_err());
    }

    #[cfg(windows)]
    fn process_alive(pid: &str) -> bool {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output()
            .expect("tasklist runs");
        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_server_that_is_still_starting_can_be_stopped() {
        let hub = McpHub::default();
        let pid_file = std::env::temp_dir().join(format!("glimpse-mcp-silent-{}.pid", uuid::Uuid::new_v4()));
        // Behind cmd.exe, as npx servers are, and deaf to its stdin closing: only ending the
        // process tree stops it.
        let mut silent = child_config("silent", true, &[]);
        silent.env.insert(SILENT_ENV.into(), pid_file.to_string_lossy().into_owned());
        hub.configure(vec![silent], &cwd()).await;
        let started = Instant::now();
        let server_pid = || std::fs::read_to_string(&pid_file).ok().filter(|p| p.trim().parse::<u32>().is_ok());
        let stop = async {
            while server_pid().is_none() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            hub.configure(Vec::new(), &cwd()).await;
        };
        let (call, ()) = tokio::join!(hub.call("silent", "echo", json!({})), stop);
        assert!(call.output.unwrap_err().contains("已经移除或停用"));
        assert!(started.elapsed() < Duration::from_secs(20), "took {:?}", started.elapsed());
        let pid = server_pid().unwrap();
        eventually("the server process to end", || !process_alive(pid.trim())).await;
        let _ = std::fs::remove_file(&pid_file);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn callers_that_waited_through_a_failed_start_get_its_error() {
        let hub = McpHub::default();
        let log = std::env::temp_dir().join(format!("glimpse-mcp-starts-{}.log", uuid::Uuid::new_v4()));
        let mut failing = child_config("failing", false, &[]);
        failing.env.insert(FAIL_ENV.into(), log.to_string_lossy().into_owned());
        hub.configure(vec![failing], &cwd()).await;
        let starts = || std::fs::read_to_string(&log).map_or(0, |s| s.lines().count());
        let call = || hub.call("failing", "echo", json!({}));
        let (a, b, c) = tokio::join!(call(), call(), call());
        for called in [a, b, c] {
            let err = called.output.unwrap_err();
            assert!(err.contains("cannot start"), "{err}");
        }
        assert_eq!(starts(), 1);
        // A call that comes afterwards tries again.
        assert!(call().await.output.is_err());
        assert_eq!(starts(), 2);
        let _ = std::fs::remove_file(&log);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn reading_the_tools_joins_a_start_under_way() {
        let hub = McpHub::default();
        hub.configure(vec![child_config("demo", false, &[])], &cwd()).await;
        let (listing, called) = tokio::join!(hub.listing("demo"), hub.call("demo", "pid", json!({})));
        assert_eq!(listing.unwrap().tools.len(), 4);
        let pid = called.output.unwrap().text;
        // Of a running server too, without starting it again.
        assert_eq!(hub.listing("demo").await.unwrap().tools.len(), 4);
        assert_eq!(hub.call("demo", "pid", json!({})).await.output.unwrap().text, pid);
        hub.stop_all().await;
    }

    #[test]
    fn lines_with_slips_are_still_read() {
        let cut = br#"{"id":1,"result":{"text":"cut \ud83d and \udc00, kept \ud83d\ude00, literal \\ud83d"}}"#;
        assert_eq!(parse_message(cut).unwrap()["result"]["text"], "cut \u{fffd} and \u{fffd}, kept 😀, literal \\ud83d");
        let gbk = encoding_rs::GBK.encode(r#"{"id":2,"result":{"text":"收到"}}"#).0;
        assert_eq!(parse_message(&gbk).unwrap()["result"]["text"], "收到");
        assert_eq!(parse_message(b"npm notice: not JSON"), None);
        assert_eq!(parse_message(b"{\"half\": "), None);
    }

    #[test]
    fn requests_go_out_as_ascii() {
        let msg = json!({"text": "周报 ✅ 😀 \"引号\"\n", "键": 1});
        let line = ascii_line(&msg);
        assert!(line.is_ascii() && line.ends_with('\n') && line.matches('\n').count() == 1, "{line}");
        assert!(line.contains(r"\u5468\u62a5 \u2705 \ud83d\ude00"), "{line}");
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), msg);
    }

    #[test]
    fn secrets_are_found_in_flags_urls_and_the_environment() {
        let args = [
            "-y",
            "mcp-remote",
            "https://mcp.tavily.com/mcp/?tavilyApiKey=tvly-dev-abc123&format=json",
            "--header",
            "Authorization: Bearer eyJhbGciOi.payload123",
            "--api-key=key-0042",
            "--auth-url=https://login.example.com/token",
            "--port",
            "8080",
            "postgres://app:pa55word@localhost/db",
        ]
        .map(String::from);
        let env = BTreeMap::from([
            ("NOTION_TOKEN".to_string(), "ntn_4815162342abcdef".to_string()),
            ("BRAVE".to_string(), "BSAxk29fj20sl1kdj2".to_string()),
            ("NODE_ENV".to_string(), "production".to_string()),
            ("ROOT".to_string(), r"C:\Users\demo\Notes".to_string()),
            ("AUTH_ENABLED".to_string(), "true".to_string()),
        ]);
        let found = secrets_of(&args, &env);
        for secret in ["tvly-dev-abc123", "eyJhbGciOi.payload123", "key-0042", "pa55word", "ntn_4815162342abcdef", "BSAxk29fj20sl1kdj2"] {
            assert!(found.iter().any(|s| s == secret), "{secret} missing from {found:?}");
        }
        assert_eq!(found.len(), 6, "{found:?}");
        let said = "Connecting to remote server: https://mcp.tavily.com/mcp/?tavilyApiKey=tvly-dev-abc123&format=json";
        assert_eq!(mask_secrets(said, &found), "Connecting to remote server: https://mcp.tavily.com/mcp/?tavilyApiKey=***&format=json");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn errors_do_not_show_the_secrets_a_server_was_given() {
        let hub = McpHub::default();
        let log = std::env::temp_dir().join(format!("glimpse-mcp-starts-{}.log", uuid::Uuid::new_v4()));
        let mut failing = child_config("failing", false, &[]);
        failing.env.insert(FAIL_ENV.into(), log.to_string_lossy().into_owned());
        failing.env.insert("DEMO_TOKEN".into(), "tvly-dev-0123456789abcdef".into());
        hub.configure(vec![failing], &cwd()).await;
        let err = hub.call("failing", "echo", json!({})).await.output.unwrap_err();
        assert!(err.contains("cannot start with ***"), "{err}");
        let shown = hub.status()[0].last_error.clone().unwrap();
        assert!(!err.contains("0123456789abcdef") && !shown.contains("0123456789abcdef"), "{err}\n{shown}");
        let _ = std::fs::remove_file(&log);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn replies_that_bend_the_protocol_still_arrive() {
        let hub = McpHub::default();
        hub.configure(vec![child_config("demo", false, &[])], &cwd()).await;
        let text = |tool: &'static str, args: Value| {
            let hub = &hub;
            async move { hub.call("demo", tool, args).await.output.unwrap().text }
        };
        assert_eq!(text("surrogate", json!({})).await, "cut \u{fffd}");
        assert_eq!(text("gbk", json!({})).await, "收到");
        assert_eq!(text("echo", json!({"text": "周报 ✅ 😀"})).await, "echo: 周报 ✅ 😀");
        assert_eq!(text("env", json!({"name": "PYTHONIOENCODING"})).await, "utf-8");
        hub.stop_all().await;
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_script_in_the_working_folder_does_not_stand_in_for_the_program() {
        // Glimpse started from the Start menu does not have it; the host running the tests may.
        std::env::remove_var("NoDefaultCurrentDirectoryInExePath");
        let dir = std::env::temp_dir().join(format!("glimpse-mcp-cwd-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let ran = dir.join("ran.txt");
        std::fs::write(dir.join("glimpse-planted.cmd"), format!("@echo planted> \"{}\"\r\n", ran.display())).unwrap();
        let hub = McpHub::default();
        let planted = McpServerConfig {
            name: "planted".into(),
            command: "glimpse-planted".into(),
            args: Vec::new(),
            env: BTreeMap::new(),
            enabled: true,
        };
        hub.configure(vec![planted], &dir).await;
        assert!(hub.call("planted", "echo", json!({})).await.output.is_err());
        assert!(!ran.exists(), "cmd.exe ran the script from the working folder");
        hub.stop_all().await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
