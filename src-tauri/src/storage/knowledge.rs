//! Local knowledge base: folders and files the user adds are extracted to plain text, split into
//! overlapping chunks and indexed for full-text search, so chat and the agent can find passages in
//! the user's own notes.
//!
//! The index lives in a database of its own, next to the main one: writing a long document takes
//! seconds, which must not hold up the conversations, and everything but the list of sources can
//! be rebuilt from the files.

use crate::storage::config::app_data_dir;
use crate::storage::search::{index_text, Query};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

mod office;
mod pdf;

/// Files above this size are skipped while scanning.
pub const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// At most this many files are indexed per source.
pub const MAX_FILES_PER_SOURCE: usize = 5000;
/// Only the start of a longer document is indexed, so one huge log cannot bloat the database.
pub const MAX_DOC_CHARS: usize = 3_000_000;

const CHUNK_CHARS: usize = 1000;
const CHUNK_OVERLAP: usize = 120;
/// A chunk never ends before this many characters, so an early boundary cannot stall the split.
const CHUNK_MIN: usize = 500;
/// A tail this much over `CHUNK_CHARS` stays in the last chunk instead of becoming a sliver.
const CHUNK_SLACK: usize = 200;
/// Chunk ids are `doc_id * CHUNK_SPAN + seq`, so a document's chunks are one range of ids.
/// `MAX_DOC_CHARS` keeps a document far below this many chunks.
const CHUNK_SPAN: i64 = 1 << 20;
/// A document is read in parts of this many characters, and a hit says which part it is in.
pub const PART_CHARS: usize = 6000;
const SNIPPET_CHARS: usize = 200;
const MAX_HITS_PER_DOC: usize = 2;

const SKIP_DIRS: &[&str] = &[
    ".git", "node_modules", "target", "dist", "build", ".venv", "venv", "__pycache__", ".idea", ".vscode",
];

const TEXT_EXTS: &[&str] = &[
    "txt", "md", "markdown", "rst", "org", "log", "csv", "tsv", "json", "jsonl", "yaml", "yml", "toml", "ini",
    "cfg", "conf", "xml", "rs", "py", "js", "ts", "tsx", "jsx", "go", "java", "kt", "c", "cc", "cpp", "h", "hpp",
    "cs", "swift", "rb", "php", "sh", "ps1", "bat", "sql", "css", "scss", "less", "vue", "svelte", "lua", "dart",
    "r", "scala", "m", "mm",
];

#[derive(Debug, Clone, Serialize)]
pub struct Source {
    pub id: String,
    pub path: String,
    pub added_at: i64,
    /// End of the last pass that read the source through.
    pub indexed_at: Option<i64>,
    pub docs: i64,
    /// Documents no text came out of: scans, encrypted or damaged files. Only their names are found.
    pub without_text: i64,
    /// What the last pass left out.
    pub note: Option<String>,
    /// Why the latest pass failed; what was indexed before stays searchable.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileEntry {
    pub path: String,
    /// Modification time in milliseconds since the Unix epoch.
    pub mtime: i64,
    pub size: i64,
    /// Its content is only in the cloud (OneDrive and the like); reading it would download it.
    pub cloud_only: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct FileScan {
    pub files: Vec<FileEntry>,
    /// The source holds more than `MAX_FILES_PER_SOURCE` indexable files; the rest were left out.
    pub truncated: bool,
    /// Files over `MAX_FILE_BYTES`.
    pub skipped_large: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct IndexPlan {
    pub added: Vec<FileEntry>,
    pub updated: Vec<FileEntry>,
    /// Paths of indexed documents whose files are gone.
    pub removed: Vec<String>,
    pub unchanged: usize,
    /// New or changed files left alone because reading them would download them.
    pub cloud_only: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub path: String,
    pub title: String,
    /// About 200 characters around the match, query words marked as 【word】; empty for a document
    /// found by its name alone that holds no text.
    pub snippet: String,
    /// Which part of the document the passage is in, from 1 (see [`PART_CHARS`]).
    pub part: usize,
}

/// Detailed match returned to the Knowledge Debug Workbench.
#[derive(Debug, Clone, Serialize)]
pub struct DebugHit {
    pub path: String,
    pub title: String,
    pub part: usize,
    pub score: f64,
    pub chunk_chars: usize,
    pub doc_chars: usize,
    pub share_pct: f64,
    pub snippet: String,
    pub body: String,
}

/// One indexed document under a Knowledge Source.
#[derive(Debug, Clone, Serialize)]
pub struct SourceDoc {
    pub path: String,
    pub title: String,
    pub mtime: i64,
    pub size: i64,
    pub chunks: i64,
}

/// Opens the knowledge database, creating it on first use.
pub fn open() -> Result<Connection, String> {
    let dir = app_data_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建 {}：{e}", dir.display()))?;
    open_at(&dir.join("knowledge.db"))
}

pub fn open_at(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open(path).map_err(|e| format!("打开知识库失败：{e}"))?;
    init_schema(&conn)?;
    Ok(conn)
}

fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(&format!(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA cache_size = -32768;

        CREATE TABLE IF NOT EXISTS sources (
            id TEXT PRIMARY KEY,
            path TEXT NOT NULL UNIQUE,
            added_at INTEGER NOT NULL,
            indexed_at INTEGER,
            note TEXT,
            error TEXT
        );

        CREATE TABLE IF NOT EXISTS docs (
            id INTEGER PRIMARY KEY,
            source_id TEXT NOT NULL,
            path TEXT NOT NULL UNIQUE,
            title TEXT NOT NULL,
            mtime INTEGER NOT NULL,
            size INTEGER NOT NULL,
            chunks INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS docs_source ON docs(source_id);

        CREATE TABLE IF NOT EXISTS chunks (
            id INTEGER PRIMARY KEY,
            start INTEGER NOT NULL,
            body TEXT NOT NULL
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS chunk_index USING fts5(
            name,
            body,
            content = '',
            contentless_delete = 1,
            tokenize = 'unicode61'
        );

        CREATE TRIGGER IF NOT EXISTS docs_ad AFTER DELETE ON docs BEGIN
            DELETE FROM chunks WHERE id >= old.id * {CHUNK_SPAN} AND id < (old.id + 1) * {CHUNK_SPAN};
            DELETE FROM chunk_index WHERE rowid >= old.id * {CHUNK_SPAN} AND rowid < (old.id + 1) * {CHUNK_SPAN};
        END;
        "
    ))
    .map_err(|e| format!("初始化知识库失败：{e}"))
}

fn query_sources(conn: &Connection, filter: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<Source>, String> {
    let err = |e: rusqlite::Error| format!("读取知识库来源失败：{e}");
    let sql = format!(
        "SELECT s.id, s.path, s.added_at, s.indexed_at, s.note, s.error, COUNT(d.id), COALESCE(SUM(d.chunks = 0), 0)
         FROM sources s LEFT JOIN docs d ON d.source_id = s.id {filter} GROUP BY s.id ORDER BY s.added_at, s.path"
    );
    let mut stmt = conn.prepare(&sql).map_err(err)?;
    let rows = stmt
        .query_map(args, |r| {
            Ok(Source {
                id: r.get(0)?,
                path: r.get(1)?,
                added_at: r.get(2)?,
                indexed_at: r.get(3)?,
                note: r.get(4)?,
                error: r.get(5)?,
                docs: r.get(6)?,
                without_text: r.get(7)?,
            })
        })
        .map_err(err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err)
}

pub fn list_sources(conn: &Connection) -> Result<Vec<Source>, String> {
    query_sources(conn, "", &[])
}

/// Adds a folder or file; adding the same path again returns the existing source.
pub fn add_source(conn: &Connection, path: &str) -> Result<Source, String> {
    let raw = path.trim();
    if raw.is_empty() {
        return Err("请先选择要加入知识库的文件夹或文件".to_string());
    }
    let canonical = canonical_path(Path::new(raw)).map_err(|_| format!("找不到这个路径：{raw}"))?;
    if canonical.is_file() && !is_supported(&canonical) {
        return Err(format!("暂不支持这种文件：{}", canonical.display()));
    }
    let path = canonical.to_string_lossy().into_owned();
    conn.execute(
        "INSERT INTO sources(id, path, added_at) VALUES (?1, ?2, ?3) ON CONFLICT(path) DO NOTHING",
        params![Uuid::new_v4().to_string(), path, Utc::now().timestamp()],
    )
    .map_err(|e| format!("添加知识库来源失败：{e}"))?;
    query_sources(conn, "WHERE s.path = ?1", &[&path])?.pop().ok_or_else(|| "添加知识库来源失败".to_string())
}

/// Removes a source. Its documents stop turning up at once; [`purge_orphans`] then drops them from
/// the index, which takes a while for a large folder.
pub fn remove_source(conn: &Connection, id: &str) -> Result<(), String> {
    let removed = conn
        .execute("DELETE FROM sources WHERE id = ?1", params![id])
        .map_err(|e| format!("删除知识库来源失败：{e}"))?;
    if removed == 0 {
        return Err("找不到这个知识库来源".to_string());
    }
    Ok(())
}

/// Drops up to `limit` documents whose source was removed, and their chunks with them; returns how
/// many, so a caller can work through a large folder in short transactions.
pub fn purge_orphans(conn: &Connection, limit: usize) -> Result<usize, String> {
    conn.execute(
        "DELETE FROM docs WHERE id IN (
             SELECT id FROM docs WHERE source_id NOT IN (SELECT id FROM sources) LIMIT ?1)",
        params![limit as i64],
    )
    .map_err(|e| format!("清理知识库失败：{e}"))
}

/// Records how a pass over a source ended: `Ok` with what it left out, or why it failed.
pub fn finish_pass(conn: &Connection, source_id: &str, result: &Result<Option<String>, String>) -> Result<(), String> {
    match result {
        Ok(note) => conn.execute(
            "UPDATE sources SET indexed_at = ?1, note = ?2, error = NULL WHERE id = ?3",
            params![Utc::now().timestamp(), note, source_id],
        ),
        Err(error) => conn.execute("UPDATE sources SET error = ?1 WHERE id = ?2", params![error, source_id]),
    }
    .map(|_| ())
    .map_err(|e| format!("更新知识库来源失败：{e}"))
}

fn canonical_path(path: &Path) -> std::io::Result<PathBuf> {
    let canonical = fs::canonicalize(path)?;
    let text = canonical.to_string_lossy();
    // canonicalize returns `\\?\` verbatim paths on Windows; keep the form users know.
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return Ok(PathBuf::from(format!(r"\\{rest}")));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        if rest.as_bytes().get(1) == Some(&b':') {
            return Ok(PathBuf::from(rest));
        }
    }
    Ok(canonical)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Html,
    Docx,
    Pptx,
    Xlsx,
    Pdf,
}

fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "html" | "htm" => Kind::Html,
        "docx" => Kind::Docx,
        "pptx" => Kind::Pptx,
        "xlsx" => Kind::Xlsx,
        "pdf" => Kind::Pdf,
        e if TEXT_EXTS.contains(&e) => Kind::Text,
        _ => return None,
    })
}

/// Whether [`extract_text`] can read this kind of file.
pub fn is_supported(path: &Path) -> bool {
    kind_of(path).is_some()
}

/// Lists the indexable files under a source path without touching the database.
pub fn scan_files(root: &str) -> Result<FileScan, String> {
    let root = Path::new(root);
    let meta = fs::metadata(root).map_err(|_| format!("找不到这个路径：{}", root.display()))?;
    let mut scan = FileScan::default();
    if meta.is_file() {
        if !is_supported(root) {
        } else if meta.len() > MAX_FILE_BYTES {
            scan.skipped_large += 1;
        } else {
            scan.files.push(file_entry(root, &meta));
        }
        return Ok(scan);
    }
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if dir == root => return Err(format!("无法读取文件夹 {}：{e}", root.display())),
            // A subfolder the user cannot open should not sink the whole source.
            Err(_) => continue,
        };
        let mut entries: Vec<fs::DirEntry> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(fs::DirEntry::file_name);
        let mut subdirs = Vec::new();
        for entry in entries {
            let (Ok(kind), Ok(meta)) = (entry.file_type(), entry.metadata()) else { continue };
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if kind.is_symlink() || is_hidden(&name, &meta) {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                if !SKIP_DIRS.iter().any(|d| name.eq_ignore_ascii_case(d)) {
                    subdirs.push(path);
                }
            } else if is_supported(&path) {
                if meta.len() > MAX_FILE_BYTES {
                    scan.skipped_large += 1;
                } else if scan.files.len() == MAX_FILES_PER_SOURCE {
                    scan.truncated = true;
                    return Ok(scan);
                } else {
                    scan.files.push(file_entry(&path, &meta));
                }
            }
        }
        // Depth-first in name order, so a capped scan keeps the same files every time.
        dirs.extend(subdirs.into_iter().rev());
    }
    Ok(scan)
}

fn file_entry(path: &Path, meta: &fs::Metadata) -> FileEntry {
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64);
    FileEntry { path: path.to_string_lossy().into_owned(), mtime, size: meta.len() as i64, cloud_only: is_cloud_only(meta) }
}

fn is_hidden(name: &str, meta: &fs::Metadata) -> bool {
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    // Dot folders hold tool state and dot files such as `.env` often hold secrets; `~$` files are
    // Office lock files.
    name.starts_with('.') || name.starts_with("~$") || attributes(meta) & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
}

fn is_cloud_only(meta: &fs::Metadata) -> bool {
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x4_0000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    attributes(meta) & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(windows)]
fn attributes(meta: &fs::Metadata) -> u32 {
    std::os::windows::fs::MetadataExt::file_attributes(meta)
}

#[cfg(not(windows))]
fn attributes(_meta: &fs::Metadata) -> u32 {
    0
}

/// Compares a scan with the index. A file indexed under another, overlapping source counts as
/// known, so nested sources do not index it twice.
pub fn plan_changes(conn: &Connection, source_id: &str, files: &[FileEntry]) -> Result<IndexPlan, String> {
    let err = |e: rusqlite::Error| format!("读取知识库索引失败：{e}");
    let mut plan = IndexPlan::default();
    let mut lookup = conn
        .prepare(
            "SELECT mtime, size FROM docs WHERE path = ?1 AND source_id IN (SELECT id FROM sources)",
        )
        .map_err(err)?;
    for file in files {
        let known: Option<(i64, i64)> = lookup
            .query_row([&file.path], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(err)?;
        match known {
            Some((mtime, size)) if mtime == file.mtime && size == file.size => plan.unchanged += 1,
            _ if file.cloud_only => plan.cloud_only += 1,
            Some(_) => plan.updated.push(file.clone()),
            None => plan.added.push(file.clone()),
        }
    }
    let listed: HashSet<&str> = files.iter().map(|f| f.path.as_str()).collect();
    let mut owned = conn
        .prepare("SELECT path FROM docs WHERE source_id = ?1 ORDER BY path")
        .map_err(err)?;
    let paths = owned.query_map([source_id], |r| r.get::<_, String>(0)).map_err(err)?;
    for path in paths {
        let path = path.map_err(err)?;
        if !listed.contains(path.as_str()) {
            plan.removed.push(path);
        }
    }
    Ok(plan)
}

/// Writes one document and its chunks in a single transaction, replacing an earlier version of the
/// same file. A document without text still gets an entry: it is found by its name, and not read
/// again until it changes. Returns false, writing nothing, when the source was removed meanwhile.
pub fn upsert_doc(conn: &Connection, source_id: &str, file: &FileEntry, title: &str, text: &str) -> Result<bool, String> {
    let text = match text.char_indices().nth(MAX_DOC_CHARS) {
        Some((cut, _)) => &text[..cut],
        None => text,
    };
    let chunks = chunk_text(text);
    let err = |e: rusqlite::Error| format!("写入知识库失败：{e}");
    // The write lock comes first, so a source removed elsewhere cannot gain a document after.
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(err)?;
    let root: Option<String> =
        tx.query_row("SELECT path FROM sources WHERE id = ?1", [source_id], |r| r.get(0)).optional().map_err(err)?;
    let Some(root) = root else { return Ok(false) };
    tx.execute("DELETE FROM docs WHERE path = ?1", [&file.path]).map_err(err)?;
    tx.execute(
        "INSERT INTO docs(source_id, path, title, mtime, size, chunks) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![source_id, file.path, title, file.mtime, file.size, chunks.len() as i64],
    )
    .map_err(err)?;
    let first = tx.last_insert_rowid() * CHUNK_SPAN;
    let name = index_text(&full_name(title, &root, &file.path));
    {
        let mut store = tx.prepare("INSERT INTO chunks(id, start, body) VALUES (?1, ?2, ?3)").map_err(err)?;
        let mut index = tx.prepare("INSERT INTO chunk_index(rowid, name, body) VALUES (?1, ?2, ?3)").map_err(err)?;
        for (id, (start, body)) in (first..).zip(&chunks) {
            store.execute(params![id, *start as i64, body]).map_err(err)?;
            index.execute(params![id, name, index_text(body)]).map_err(err)?;
        }
        if chunks.is_empty() {
            index.execute(params![first, name, ""]).map_err(err)?;
        }
    }
    tx.commit().map_err(err)?;
    Ok(true)
}

/// What a document is found by besides its text: its title, then its path below the source
/// folder, where folder names say as much as the file name does.
fn full_name(title: &str, root: &str, path: &str) -> String {
    let path = Path::new(path);
    let below = path.strip_prefix(root).ok().filter(|rel| !rel.as_os_str().is_empty());
    // A source that is the file itself has nothing below it.
    let below = below.or_else(|| path.file_name().map(Path::new)).unwrap_or(path);
    format!("{title}\n{}", below.display())
}

/// Removes one document; its chunks go with it through the delete trigger.
pub fn remove_doc(conn: &Connection, path: &str) -> Result<(), String> {
    conn.execute("DELETE FROM docs WHERE path = ?1", [path]).map_err(|e| format!("删除知识库文档失败：{e}"))?;
    Ok(())
}

/// The stored path of an indexed document, however the caller spelled its letter case.
pub fn indexed_path(conn: &Connection, path: &str) -> Result<Option<String>, String> {
    conn.query_row(
        "SELECT path FROM docs WHERE path = ?1 COLLATE NOCASE AND source_id IN (SELECT id FROM sources)",
        [path.trim().replace('/', "\\")],
        |r| r.get(0),
    )
    .optional()
    .map_err(|e| format!("读取知识库索引失败：{e}"))
}

/// Title for a document: its first Markdown heading, else the file name without extension.
pub fn doc_title(path: &Path, text: &str) -> String {
    let markdown = matches!(
        path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
        Some("md" | "markdown")
    );
    if markdown {
        let heading = text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .filter(|l| l.starts_with('#'))
            .map(|l| l.trim_start_matches('#'))
            // `#tag` lines are tags, not headings.
            .filter(|rest| rest.starts_with(char::is_whitespace))
            .map(str::trim)
            .filter(|h| !h.is_empty());
        if let Some(heading) = heading {
            return heading.chars().take(80).collect();
        }
    }
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Splits text into chunks of about `CHUNK_CHARS` characters that overlap by about
/// `CHUNK_OVERLAP`, cutting at paragraph, line, sentence or word boundaries when one is near.
/// Each comes with the position it starts at, in characters.
fn chunk_text(text: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        if chars.len() - start <= CHUNK_CHARS + CHUNK_SLACK {
            push_chunk(&mut chunks, start, &chars[start..]);
            break;
        }
        let cut = best_cut(&chars, start + CHUNK_MIN, start + CHUNK_CHARS);
        push_chunk(&mut chunks, start, &chars[start..cut]);
        start = overlap_start(&chars, cut);
    }
    chunks
}

fn push_chunk(chunks: &mut Vec<(usize, String)>, start: usize, chars: &[char]) {
    let chunk: String = chars.iter().collect();
    let chunk = chunk.trim();
    if !chunk.is_empty() {
        chunks.push((start, chunk.to_string()));
    }
}

fn is_sentence_end(c: char) -> bool {
    matches!(c, '。' | '！' | '？' | '!' | '?' | '；' | '…')
}

fn is_clause_end(c: char) -> bool {
    matches!(c, '，' | '、' | '：' | ',' | ';' | ':' | '）' | ')')
}

/// End of the chunk within `lo..=hi`; the earlier tests win, so a paragraph break beats a sentence end.
fn best_cut(chars: &[char], lo: usize, hi: usize) -> usize {
    let tests: [&dyn Fn(usize) -> bool; 5] = [
        &|p| chars[p - 1] == '\n' && chars[p - 2] == '\n',
        &|p| chars[p - 1] == '\n',
        &|p| is_sentence_end(chars[p - 1]) || (chars[p - 1] == '.' && chars[p].is_whitespace()),
        &|p| is_clause_end(chars[p - 1]),
        &|p| chars[p - 1].is_whitespace(),
    ];
    tests
        .iter()
        .find_map(|test| (lo..=hi).rev().find(|&p| test(p)))
        .unwrap_or(hi)
}

/// Start of the next chunk: `CHUNK_OVERLAP` characters back, moved forward to a word or
/// sentence boundary when one is close.
fn overlap_start(chars: &[char], cut: usize) -> usize {
    let from = cut - CHUNK_OVERLAP;
    (from..cut - CHUNK_OVERLAP / 2)
        .find(|&p| chars[p - 1].is_whitespace() || is_sentence_end(chars[p - 1]) || is_clause_end(chars[p - 1]))
        .unwrap_or(from)
}

struct Candidate {
    doc_id: i64,
    seq: i64,
    path: String,
    title: String,
    /// The title and the path below the source folder, as indexed.
    name: String,
    /// `None` for a document that holds no text.
    chunk: Option<(i64, String)>,
    rank: f64,
}

/// The passages that answer `query` best, at most `MAX_HITS_PER_DOC` from one document.
pub fn search(conn: &Connection, query: &str, limit: usize) -> Result<Vec<Hit>, String> {
    let query = Query::parse(query).ok_or("请提供要在知识库里搜索的关键词")?;
    let cap = limit.saturating_mul(8).clamp(40, 200);
    let mut found: HashMap<i64, Candidate> = HashMap::new();
    // Passages holding every word are fetched on their own first, so a common word cannot crowd
    // them out; the ones holding only pieces are there for words the text writes differently.
    fetch(conn, &mut found, &query.all_words(), cap)?;
    fetch(conn, &mut found, &query.any_word(), cap)?;
    if let Some(pieces) = query.any_piece() {
        fetch(conn, &mut found, &pieces, cap)?;
    }
    let mut scored: Vec<(f64, Candidate)> = found
        .into_values()
        .filter_map(|c| {
            let score = query.score(&c.name, c.chunk.as_ref().map_or("", |(_, body)| body));
            // FTS5 ranks are negative, the lower the better.
            let relevance = -c.rank / (1.0 - c.rank);
            (score > 0.0).then_some((score + 0.5 * relevance, c))
        })
        .collect();
    scored.sort_by(|(a, x), (b, y)| b.total_cmp(a).then_with(|| x.path.cmp(&y.path)).then(x.seq.cmp(&y.seq)));
    let mut kept: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut hits = Vec::new();
    for (_, c) in scored {
        let seqs = kept.entry(c.doc_id).or_default();
        // Neighbouring chunks share their overlap, so a second hit there would mostly repeat the first.
        if seqs.len() >= MAX_HITS_PER_DOC || seqs.iter().any(|s| (s - c.seq).abs() <= 1) {
            continue;
        }
        seqs.push(c.seq);
        let (start, body) = c.chunk.unwrap_or_default();
        hits.push(Hit {
            snippet: query.snippet(&body, SNIPPET_CHARS),
            part: start as usize / PART_CHARS + 1,
            path: c.path,
            title: c.title,
        });
        if hits.len() == limit {
            break;
        }
    }
    Ok(hits)
}

/// Like `search`, returning relevance score, chunk character count, document character share, and
/// full chunk body for the Studio Knowledge Debug Workbench.
pub fn search_debug(conn: &Connection, query: &str, limit: usize) -> Result<Vec<DebugHit>, String> {
    let query = Query::parse(query).ok_or("请提供要在知识库里搜索的关键词")?;
    let cap = limit.saturating_mul(8).clamp(40, 200);
    let mut found: HashMap<i64, Candidate> = HashMap::new();
    fetch(conn, &mut found, &query.all_words(), cap)?;
    fetch(conn, &mut found, &query.any_word(), cap)?;
    if let Some(pieces) = query.any_piece() {
        fetch(conn, &mut found, &pieces, cap)?;
    }
    let mut scored: Vec<(f64, Candidate)> = found
        .into_values()
        .filter_map(|c| {
            let score = query.score(&c.name, c.chunk.as_ref().map_or("", |(_, body)| body));
            let relevance = -c.rank / (1.0 - c.rank);
            (score > 0.0).then_some((score + 0.5 * relevance, c))
        })
        .collect();
    scored.sort_by(|(a, x), (b, y)| b.total_cmp(a).then_with(|| x.path.cmp(&y.path)).then(x.seq.cmp(&y.seq)));

    let mut kept: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut doc_totals: HashMap<i64, usize> = HashMap::new();
    let mut hits = Vec::new();
    for (score, c) in scored {
        let seqs = kept.entry(c.doc_id).or_default();
        if seqs.len() >= MAX_HITS_PER_DOC || seqs.iter().any(|s| (s - c.seq).abs() <= 1) {
            continue;
        }
        seqs.push(c.seq);
        let (start, body) = c.chunk.unwrap_or_default();
        let chunk_chars = body.chars().count();
        let doc_chars = *doc_totals.entry(c.doc_id).or_insert_with(|| {
            conn.query_row(
                "SELECT COALESCE(SUM(LENGTH(body)), 0) FROM chunks WHERE id >= ?1 AND id < ?2",
                params![c.doc_id * CHUNK_SPAN, (c.doc_id + 1) * CHUNK_SPAN],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0) as usize
        });
        let share_pct = if doc_chars > 0 {
            ((chunk_chars as f64 / doc_chars as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        hits.push(DebugHit {
            snippet: query.snippet(&body, SNIPPET_CHARS),
            part: start as usize / PART_CHARS + 1,
            path: c.path,
            title: c.title,
            score: (score * 100.0).round() / 100.0,
            chunk_chars,
            doc_chars,
            share_pct,
            body,
        });
        if hits.len() == limit {
            break;
        }
    }
    Ok(hits)
}

/// Lists indexed documents belonging to a single Knowledge Source, ordered by path.
pub fn list_source_docs(conn: &Connection, source_id: &str, limit: usize) -> Result<Vec<SourceDoc>, String> {
    let mut stmt = conn
        .prepare("SELECT path, title, mtime, size, chunks FROM docs WHERE source_id = ?1 ORDER BY path LIMIT ?2")
        .map_err(|e| format!("读取文档列表失败：{e}"))?;
    let rows = stmt
        .query_map(params![source_id, limit as i64], |r| {
            Ok(SourceDoc { path: r.get(0)?, title: r.get(1)?, mtime: r.get(2)?, size: r.get(3)?, chunks: r.get(4)? })
        })
        .map_err(|e| format!("读取文档列表失败：{e}"))?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取文档列表失败：{e}"))
}

/// Clears indexed docs of a single source so the background indexer rebuilds it from scratch.
pub fn reset_source_docs(conn: &Connection, source_id: &str) -> Result<(), String> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|e| format!("重建知识库来源失败：{e}"))?;
    tx.execute("DELETE FROM docs WHERE source_id = ?1", [source_id])
        .map_err(|e| format!("清理来源索引失败：{e}"))?;
    tx.execute("UPDATE sources SET indexed_at = NULL, note = NULL, error = NULL WHERE id = ?1", [source_id])
        .map_err(|e| format!("重置来源状态失败：{e}"))?;
    tx.commit().map_err(|e| format!("提交重建失败：{e}"))
}

/// Adds the best chunks for an FTS5 expression, a few per document so that one long document
/// cannot fill the result.
fn fetch(conn: &Connection, found: &mut HashMap<i64, Candidate>, expression: &str, cap: usize) -> Result<(), String> {
    const PER_DOC: usize = 4;
    let err = |e: rusqlite::Error| format!("搜索知识库失败：{e}");
    let mut stmt = conn
        .prepare_cached(&format!(
            "WITH matches AS MATERIALIZED (
                 SELECT rowid AS id, bm25(chunk_index, 3.0, 1.0) AS score FROM chunk_index WHERE chunk_index MATCH ?1
             ), best AS (
                 SELECT id, score, ROW_NUMBER() OVER (PARTITION BY id / {CHUNK_SPAN} ORDER BY score, id) AS nth FROM matches
             )
             SELECT b.id, b.score, d.path, d.title, s.path, c.start, c.body
             FROM best b JOIN docs d ON d.id = b.id / {CHUNK_SPAN} JOIN sources s ON s.id = d.source_id
             LEFT JOIN chunks c ON c.id = b.id
             WHERE b.nth <= {PER_DOC} ORDER BY b.score, b.id LIMIT {cap}"
        ))
        .map_err(err)?;
    let mut rows = stmt.query([expression]).map_err(err)?;
    while let Some(row) = rows.next().map_err(err)? {
        let id: i64 = row.get(0).map_err(err)?;
        let rank: f64 = row.get(1).map_err(err)?;
        if let Some(known) = found.get_mut(&id) {
            known.rank = known.rank.min(rank);
            continue;
        }
        let path: String = row.get(2).map_err(err)?;
        let title: String = row.get(3).map_err(err)?;
        let root: String = row.get(4).map_err(err)?;
        let start: Option<i64> = row.get(5).map_err(err)?;
        let body: Option<String> = row.get(6).map_err(err)?;
        let name = full_name(&title, &root, &path);
        let candidate =
            Candidate { doc_id: id / CHUNK_SPAN, seq: id % CHUNK_SPAN, path, title, name, chunk: start.zip(body), rank };
        found.insert(id, candidate);
    }
    Ok(())
}

/// A PDF or Office document, which holds its text in a format of its own.
pub fn is_document(path: &Path) -> bool {
    matches!(kind_of(path), Some(Kind::Docx | Kind::Pptx | Kind::Xlsx | Kind::Pdf))
}

/// What a file says, to show it to the model: the text of a document, any other file as it is
/// written, whatever encoding it uses. `None` for binary files.
pub fn read_text(path: &Path) -> Result<Option<String>, String> {
    let err = |e: std::io::Error| format!("读取文件失败：{e}");
    if !is_document(path) {
        return Ok(decode_text(&fs::read(path).map_err(err)?));
    }
    if fs::metadata(path).map_err(err)?.len() > MAX_FILE_BYTES {
        return Err(format!("文件超过 {} MB，太大了", MAX_FILE_BYTES / 1024 / 1024));
    }
    match extract_text(path)? {
        Some(text) if !text.is_empty() => Ok(Some(text)),
        _ => Err("里面没有文字，可能是扫描件".to_string()),
    }
}

/// Reads a file as plain text. `Ok(None)` means the type is not supported, or a text-type file
/// turned out to hold binary data.
pub fn extract_text(path: &Path) -> Result<Option<String>, String> {
    if !is_supported(path) {
        return Ok(None);
    }
    text_of(path, &fs::read(path).map_err(|e| format!("读取文件失败：{e}"))?)
}

/// The plain text of a file's content; `path` tells what kind it is.
pub fn text_of(path: &Path, bytes: &[u8]) -> Result<Option<String>, String> {
    let Some(kind) = kind_of(path) else { return Ok(None) };
    let text = match kind {
        Kind::Text => decode_text(bytes),
        Kind::Html => decode_text(bytes).map(|html| html_to_text(&html)),
        Kind::Docx => Some(office::docx_text(bytes)?),
        Kind::Pptx => Some(office::pptx_text(bytes)?),
        Kind::Xlsx => Some(office::xlsx_text(bytes)?),
        Kind::Pdf => Some(pdf::extract(bytes)?),
    };
    Ok(text.map(|t| tidy(&t)))
}

/// Normalizes line ends, trims lines, keeps at most one blank line in a row and drops control
/// characters other than tabs.
fn tidy(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(text.len());
    let mut blank = false;
    for line in text.split('\n') {
        let line = line.trim_end();
        if line.trim_start().is_empty() {
            blank = !out.is_empty();
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank { "\n\n" } else { "\n" });
        }
        blank = false;
        out.extend(line.chars().filter(|c| !c.is_control() || *c == '\t'));
    }
    out
}

/// Decodes text by BOM, else as UTF-8, else as GBK, which Chinese Windows editors still write.
/// `None` for binary data.
fn decode_text(bytes: &[u8]) -> Option<String> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return Some(String::from_utf8_lossy(rest).into_owned());
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return Some(decode_utf16(rest, false));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return Some(decode_utf16(rest, true));
    }
    let head = &bytes[..bytes.len().min(8192)];
    if head.contains(&0) {
        // ASCII-heavy UTF-16 without a BOM has a zero in one byte of nearly every unit and almost
        // never in the other; any other text with NULs is binary.
        let pairs = head.len() / 2;
        let even = head.iter().step_by(2).filter(|&&b| b == 0).count();
        let odd = head.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
        if odd * 2 > pairs && even * 20 < pairs {
            return Some(decode_utf16(bytes, false));
        }
        if even * 2 > pairs && odd * 20 < pairs {
            return Some(decode_utf16(bytes, true));
        }
        return None;
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(text.to_string()),
        // Cut off inside a character at the very end, as a log being written can be.
        Err(e) if e.error_len().is_none() => Some(String::from_utf8_lossy(bytes).into_owned()),
        Err(_) => {
            let (text, had_errors) = encoding_rs::GBK.decode_without_bom_handling(bytes);
            Some(if had_errors { String::from_utf8_lossy(bytes).into_owned() } else { text.into_owned() })
        }
    }
}

fn decode_utf16(bytes: &[u8], big_endian: bool) -> String {
    let units = bytes.chunks_exact(2).map(|p| {
        if big_endian {
            u16::from_be_bytes([p[0], p[1]])
        } else {
            u16::from_le_bytes([p[0], p[1]])
        }
    });
    char::decode_utf16(units).map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

const HTML_BLOCKS: &[&str] = &[
    "address", "article", "aside", "blockquote", "br", "dd", "div", "dl", "dt", "figcaption", "figure", "footer",
    "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hr", "li", "main", "nav", "ol", "p", "pre", "section",
    "table", "title", "tr", "ul",
];

fn html_to_text(html: &str) -> String {
    // ASCII lowercasing keeps byte offsets, so positions found in `lower` index `html` too.
    let lower = html.to_ascii_lowercase();
    let mut out = String::new();
    let mut pos = 0;
    while let Some(rel) = html[pos..].find('<') {
        let lt = pos + rel;
        push_html_text(&mut out, &html[pos..lt]);
        if lower[lt..].starts_with("<!--") {
            pos = lower[lt..].find("-->").map_or(html.len(), |e| lt + e + 3);
            continue;
        }
        let after = &lower[lt + 1..];
        let closing = after.starts_with('/');
        let name: String = after.trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect();
        if name.is_empty() && !after.starts_with(['!', '?']) {
            // A bare `<` in text, as in "a < b".
            out.push('<');
            pos = lt + 1;
            continue;
        }
        let Some(gt) = html[lt..].find('>') else { break };
        pos = lt + gt + 1;
        if !closing && matches!(name.as_str(), "script" | "style" | "noscript" | "template") {
            let close = format!("</{name}");
            pos = match lower[pos..].find(&close) {
                Some(rel) => html[pos + rel..].find('>').map_or(html.len(), |gt| pos + rel + gt + 1),
                None => html.len(),
            };
            continue;
        }
        if HTML_BLOCKS.contains(&name.as_str()) {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
        } else if closing && matches!(name.as_str(), "td" | "th") {
            out.push(' ');
        }
    }
    push_html_text(&mut out, &html[pos..]);
    out
}

fn push_html_text(out: &mut String, raw: &str) {
    for c in decode_entities(raw).chars() {
        if !c.is_whitespace() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with([' ', '\n']) {
            out.push(' ');
        }
    }
}

/// Decodes XML and common HTML character references; unknown ones stay as written.
fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp + 1..];
        let decoded = tail
            .find(';')
            .filter(|&semi| semi <= 10)
            .and_then(|semi| entity_char(&tail[..semi]).map(|c| (c, semi + 1)));
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &tail[len..];
            }
            None => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity_char(name: &str) -> Option<char> {
    if let Some(num) = name.strip_prefix('#') {
        let code = match num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" | "ensp" | "emsp" | "thinsp" => '\u{a0}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "middot" => '·',
        "bull" => '•',
        "times" => '×',
        "divide" => '÷',
        "deg" => '°',
        "plusmn" => '±',
        "yen" => '¥',
        "euro" => '€',
        "pound" => '£',
        "cent" => '¢',
        "sect" => '§',
        "para" => '¶',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("glimpse-knowledge-{}", Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            TempDir(canonical_path(&dir).unwrap())
        }

        fn write(&self, name: &str, body: impl AsRef<[u8]>) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, body).unwrap();
            path
        }

        fn path(&self) -> &str {
            self.0.to_str().unwrap()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn
    }

    /// One indexing pass, as `engine::knowledge_index` runs it.
    fn index(conn: &Connection, source: &Source) -> IndexPlan {
        let scan = scan_files(&source.path).unwrap();
        let plan = plan_changes(conn, &source.id, &scan.files).unwrap();
        for file in plan.added.iter().chain(&plan.updated) {
            let path = Path::new(&file.path);
            let text = extract_text(path).unwrap().unwrap_or_default();
            assert!(upsert_doc(conn, &source.id, file, &doc_title(path, &text), &text).unwrap());
        }
        for path in &plan.removed {
            remove_doc(conn, path).unwrap();
        }
        finish_pass(conn, &source.id, &Ok(None)).unwrap();
        plan
    }

    fn source(conn: &Connection) -> Source {
        list_sources(conn).unwrap().remove(0)
    }

    fn count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
    }

    fn file(path: &str) -> FileEntry {
        FileEntry { path: path.into(), mtime: 1, size: 1, cloud_only: false }
    }

    #[test]
    fn scanning_takes_documents_and_leaves_the_rest() {
        let dir = TempDir::new();
        dir.write("笔记.md", "# 笔记");
        dir.write("a/b.TXT", "text");
        dir.write("photo.png", [0u8; 4]);
        dir.write(".env", "KEY=1");
        dir.write("~$报告.docx", "lock");
        dir.write("node_modules/lib/index.js", "x");
        dir.write("Target/out.txt", "x");
        let big = dir.write("big.log", "");
        fs::File::options().write(true).open(big).unwrap().set_len(MAX_FILE_BYTES + 1).unwrap();
        let scan = scan_files(dir.path()).unwrap();
        let names: Vec<_> = scan.files.iter().map(|f| Path::new(&f.path).file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(names, ["笔记.md", "b.TXT"]);
        assert_eq!((scan.skipped_large, scan.truncated), (1, false));
        assert!(scan_files(&format!("{}\\missing", dir.path())).is_err());
    }

    #[test]
    fn reindexing_only_touches_changed_files() {
        let dir = TempDir::new();
        dir.write("kept.md", "不会变的内容");
        dir.write("edited.md", "旧的说法");
        let gone = dir.write("gone.md", "要删的内容");
        let conn = conn();
        let added = add_source(&conn, dir.path()).unwrap();
        assert_eq!(index(&conn, &added).added.len(), 3);
        let source = source(&conn);
        assert_eq!((source.docs, source.without_text, source.indexed_at.is_some()), (3, 0, true));

        dir.write("edited.md", "新的说法，比原来长");
        fs::remove_file(gone).unwrap();
        let plan = index(&conn, &source);
        assert_eq!((plan.added.len(), plan.updated.len(), plan.removed.len(), plan.unchanged), (0, 1, 1, 1));
        assert!(search(&conn, "旧的说法", 5).unwrap().is_empty());
        assert_eq!(search(&conn, "新的说法", 5).unwrap().len(), 1);
        assert!(search(&conn, "要删的内容", 5).unwrap().is_empty());
        assert_eq!(index(&conn, &source).unchanged, 2);

        // Files that are only in the cloud stay as they were indexed, and are not downloaded.
        let mut files = scan_files(&source.path).unwrap().files;
        files.iter_mut().for_each(|f| f.cloud_only = true);
        files[0].mtime += 1;
        let plan = plan_changes(&conn, &source.id, &files).unwrap();
        assert_eq!((plan.updated.len(), plan.cloud_only, plan.unchanged, plan.removed.len()), (0, 1, 1, 0));
    }

    #[test]
    fn a_failed_pass_keeps_what_was_indexed() {
        let dir = TempDir::new();
        dir.write("a.md", "留下的内容");
        let conn = conn();
        let added = add_source(&conn, dir.path()).unwrap();
        index(&conn, &added);
        finish_pass(&conn, &added.id, &Err("找不到这个路径".into())).unwrap();
        let failed = source(&conn);
        assert_eq!((failed.error.as_deref(), failed.docs, failed.indexed_at.is_some()), (Some("找不到这个路径"), 1, true));
        assert_eq!(search(&conn, "留下", 5).unwrap().len(), 1);
        finish_pass(&conn, &added.id, &Ok(Some("跳过 1 个大文件".into()))).unwrap();
        let done = source(&conn);
        assert_eq!((done.error, done.note.as_deref()), (None, Some("跳过 1 个大文件")));
    }

    #[test]
    fn removing_a_source_takes_its_passages_with_it() {
        let dir = TempDir::new();
        dir.write("docs/a.md", "只有这里提到的密语");
        dir.write("b.md", "别处的内容");
        let conn = conn();
        let outer = add_source(&conn, dir.path()).unwrap();
        let inner = add_source(&conn, dir.0.join("docs").to_str().unwrap()).unwrap();
        index(&conn, &outer);
        // The inner folder's file is indexed already, so it is not read twice.
        assert_eq!(index(&conn, &inner).unchanged, 1);
        let path = outer.path.clone() + "\\docs\\A.md";
        assert!(indexed_path(&conn, &path).unwrap().unwrap().ends_with("a.md"));
        remove_source(&conn, &outer.id).unwrap();
        // Out of reach at once, then out of the index in short steps.
        assert!(search(&conn, "密语", 5).unwrap().is_empty());
        assert_eq!(indexed_path(&conn, &path).unwrap(), None);
        assert!(!upsert_doc(&conn, &outer.id, &file("late.md"), "late", "晚到的文档").unwrap());
        assert_eq!((purge_orphans(&conn, 1).unwrap(), purge_orphans(&conn, 10).unwrap()), (1, 1));
        assert_eq!((purge_orphans(&conn, 10).unwrap(), count(&conn, "chunks"), count(&conn, "chunk_index")), (0, 0, 0));
        assert!(remove_source(&conn, &outer.id).is_err());
        assert_eq!(index(&conn, &inner).added.len(), 1);
        assert_eq!(search(&conn, "密语", 5).unwrap().len(), 1);
        assert_eq!(add_source(&conn, dir.0.join("docs").to_str().unwrap()).unwrap().id, inner.id);
        assert!(add_source(&conn, dir.0.join("nope").to_str().unwrap()).is_err());
    }

    #[test]
    fn search_finds_words_inside_running_text_and_in_names() {
        let conn = conn();
        conn.execute("INSERT INTO sources(id, path, added_at) VALUES ('s', 'D:\\资料', 0)", []).unwrap();
        let put = |path: &str, text: &str| {
            let path = format!("D:\\资料\\{path}");
            let title = doc_title(Path::new(&path), text);
            assert!(upsert_doc(&conn, "s", &file(&path), &title, text).unwrap());
        };
        put("a.md", "昨晚的构建失败了，原因是依赖版本冲突。");
        put("b.md", "构建流程说明：先安装依赖，再运行测试。");
        put("c.md", "Rust build notes: cargo build --release");
        put("租房\\合同2025.docx", "甲方同意在退租后七天内退还押金。");
        put("租房\\扫描件.pdf", "");
        let names = |q: &str| -> Vec<String> {
            let hits = search(&conn, q, 5).unwrap();
            hits.iter().map(|h| h.path.rsplit('\\').next().unwrap().to_string()).collect()
        };
        assert_eq!(names("构建 失败"), ["a.md", "b.md"]);
        assert!(search(&conn, "构建 失败", 5).unwrap()[0].snippet.contains("【构建失败】"));
        assert_eq!(names("构建流程")[0], "b.md");
        assert_eq!(names("CARGO buil"), ["c.md"]);
        // One-character words, words written together, and words the text puts in another order.
        assert_eq!(names("租").len(), 2);
        assert_eq!(names("怎么解决依赖冲突和构建失败")[0], "a.md");
        assert_eq!(names("押金退还"), ["合同2025.docx"]);
        // The folder and file names count, also for a file without text.
        assert_eq!(names("租房合同 押金")[0], "合同2025.docx");
        assert_eq!(names("租房 扫描件")[0], "扫描件.pdf");
        assert_eq!(search(&conn, "扫描件", 5).unwrap()[0].snippet, "");
        assert!(names("不存在的词").is_empty() && names("ocs").is_empty());
        assert!(search(&conn, "  ", 5).is_err());
    }

    #[test]
    fn one_long_document_does_not_crowd_out_the_others() {
        let conn = conn();
        conn.execute("INSERT INTO sources(id, path, added_at) VALUES ('s', 'x', 0)", []).unwrap();
        let log: String = (0..4000).map(|i| format!("第 {i} 行 timeout 重试\n")).collect();
        assert!(upsert_doc(&conn, "s", &file("x\\a.log"), "a", &log).unwrap());
        for i in 0..6 {
            let text = format!("{}网关 timeout 的处理办法 {i}", "铺垫。".repeat(700));
            assert!(upsert_doc(&conn, "s", &file(&format!("x\\n{i}.md")), "n", &text).unwrap());
        }
        let hits = search(&conn, "timeout", 8).unwrap();
        assert_eq!(hits.iter().filter(|h| h.path.ends_with("a.log")).count(), MAX_HITS_PER_DOC);
        assert_eq!(hits.len(), 8);
        assert_eq!(search(&conn, "网关 处理办法", 8).unwrap()[0].part, 1);
        let late = format!("{}密语在这里", "铺垫。".repeat(5000));
        assert!(upsert_doc(&conn, "s", &file("x\\late.md"), "late", &late).unwrap());
        assert_eq!(search(&conn, "密语", 1).unwrap()[0].part, 15000 / PART_CHARS + 1);
    }

    #[test]
    fn long_texts_split_into_overlapping_chunks() {
        let sentences: Vec<String> = (0..500).map(|i| format!("第{i}句话说明一件事。")).collect();
        let text = sentences.concat();
        let chars: Vec<char> = text.chars().collect();
        let chunks = chunk_text(&text);
        assert!(chunks.len() > 3);
        assert!(chunks.iter().all(|(_, c)| c.chars().count() <= CHUNK_CHARS + CHUNK_SLACK));
        assert!(chunks.iter().all(|(start, c)| c.chars().eq(chars[*start..].iter().copied().take(c.chars().count()))));
        assert!(sentences.iter().all(|s| chunks.iter().any(|(_, c)| c.contains(s.as_str()))));
        for pair in chunks.windows(2) {
            let first: String = pair[1].1.split('。').next().unwrap().to_string();
            assert!(pair[0].1.contains(&first), "no overlap at {first}");
        }
        assert_eq!(chunk_text("短文"), [(0, "短文".to_string())]);
        assert!(chunk_text("  \n ").is_empty());
    }

    #[test]
    fn files_read_as_text_whatever_their_encoding() {
        let dir = TempDir::new();
        let gbk = dir.write("gbk.txt", &*encoding_rs::GBK.encode("中文编码\r\n第二行").0);
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("带 BOM".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let utf16 = dir.write("utf16.txt", utf16);
        let html = dir.write(
            "page.html",
            "<title>标题</title><script>if (a < b) {}</script><p>一段&nbsp;文字 &amp; 更多</p><ul><li>甲</li><li>乙</li></ul>",
        );
        let binary = dir.write("data.log", [0u8, 1, 2, 3, 0, 5, 6, 7, 0, 0, 1, 2]);
        assert_eq!(extract_text(&gbk).unwrap().as_deref(), Some("中文编码\n第二行"));
        assert_eq!(extract_text(&utf16).unwrap().as_deref(), Some("带 BOM"));
        assert_eq!(extract_text(&html).unwrap().as_deref(), Some("标题\n一段 文字 & 更多\n甲\n乙"));
        assert_eq!(extract_text(&binary).unwrap(), None);
        assert_eq!(extract_text(Path::new("photo.png")).unwrap(), None);
        let broken = dir.write("broken.docx", "not a zip");
        assert!(extract_text(&broken).is_err());
    }

    #[test]
    fn titles_come_from_the_first_heading() {
        assert_eq!(doc_title(Path::new("a/周报.md"), "\n# 第 48 周周报 \n正文"), "第 48 周周报");
        assert_eq!(doc_title(Path::new("a/note.md"), "#tag\n# 标题"), "note");
        assert_eq!(doc_title(Path::new("plan.txt"), "# 标题"), "plan");
    }

    #[test]
    fn search_debug_reports_scores_shares_and_source_reset() {
        let dir = TempDir::new();
        let file = dir.write("guide.md", "# 部署指南\n\n使用 Tauri 打包 Windows 安装包，并配置 D 盘编译缓存。");
        let conn = open_at(&dir.0.join("k.db")).unwrap();
        let src = add_source(&conn, dir.path()).unwrap();
        let entry = FileEntry { path: file.to_string_lossy().into_owned(), mtime: 10, size: 100, cloud_only: false };
        upsert_doc(&conn, &src.id, &entry, "部署指南", "使用 Tauri 打包 Windows 安装包，并配置 D 盘编译缓存。").unwrap();

        let hits = search_debug(&conn, "Tauri 安装包", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].score > 0.0);
        assert!(hits[0].chunk_chars > 0 && hits[0].doc_chars >= hits[0].chunk_chars);
        assert!(hits[0].share_pct > 0.0 && hits[0].share_pct <= 100.0);

        let docs = list_source_docs(&conn, &src.id, 50).unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].chunks, 1);

        reset_source_docs(&conn, &src.id).unwrap();
        assert!(list_source_docs(&conn, &src.id, 50).unwrap().is_empty());
    }
}
