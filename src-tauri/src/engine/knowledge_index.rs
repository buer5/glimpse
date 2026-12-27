//! Keeps the knowledge base in step with the folders the user added. A background thread reads the
//! files that are new or changed: shortly after startup, every quarter of an hour, and whenever
//! the settings page asks. The page follows along through `glimpse://knowledge`.

use crate::storage::knowledge::{self, Source, MAX_FILES_PER_SOURCE, MAX_FILE_BYTES};
use crate::storage::logs;
use rusqlite::Connection;
use serde::Serialize;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// Startup belongs to the windows and the voice models.
const FIRST_PASS_AFTER: Duration = Duration::from_secs(20);
const PASS_EVERY: Duration = Duration::from_secs(15 * 60);
const REPORT_EVERY: Duration = Duration::from_millis(400);
/// Documents of a removed source dropped per transaction.
const PURGE_BATCH: usize = 20;

static WAKE: OnceLock<Sender<()>> = OnceLock::new();
static PROGRESS: Mutex<Option<Progress>> = Mutex::new(None);

/// The source being read and how many of its new or changed files are done.
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub source_id: String,
    pub done: usize,
    pub total: usize,
}

/// What the settings page shows.
#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub sources: Vec<Source>,
    pub progress: Option<Progress>,
}

pub fn view(conn: &Connection) -> Result<View, String> {
    Ok(View { sources: knowledge::list_sources(conn)?, progress: PROGRESS.lock().unwrap().clone() })
}

/// Starts a pass now, or right after the one under way.
pub fn wake() {
    if let Some(wake) = WAKE.get() {
        let _ = wake.send(());
    }
}

pub fn spawn(app: AppHandle) {
    let (wake, woken) = mpsc::channel();
    WAKE.set(wake).expect("the indexer starts once");
    std::thread::Builder::new()
        .name("knowledge-index".into())
        .spawn(move || {
            let mut wait = FIRST_PASS_AFTER;
            while woken.recv_timeout(wait) != Err(RecvTimeoutError::Disconnected) {
                // Requests that piled up during a pass are answered by one.
                while woken.try_recv().is_ok() {}
                if let Err(e) = pass(&app) {
                    logs::append("knowledge", &e);
                }
                wait = PASS_EVERY;
            }
        })
        .expect("starting the indexer thread");
}

fn pass(app: &AppHandle) -> Result<(), String> {
    if crate::storage::room::is_low() {
        return Err(format!("{}，这次不更新知识库", crate::storage::room::describe()));
    }
    let conn = knowledge::open()?;
    let report = |progress: Option<Progress>| {
        *PROGRESS.lock().unwrap() = progress;
        if let Ok(view) = view(&conn) {
            let _ = app.emit("glimpse://knowledge", view);
        }
    };
    while knowledge::purge_orphans(&conn, PURGE_BATCH)? > 0 {}
    for source in knowledge::list_sources(&conn)? {
        let mut reported: Option<Instant> = None;
        let result = index_source(&conn, &source, |done, total| {
            if reported.is_none_or(|at| at.elapsed() >= REPORT_EVERY) {
                reported = Some(Instant::now());
                report(Some(Progress { source_id: source.id.clone(), done, total }));
            }
        });
        knowledge::finish_pass(&conn, &source.id, &result)?;
        report(None);
    }
    Ok(())
}

/// Brings one source up to date and returns what was left out of it. On an error what is indexed
/// stays, so a drive that is not plugged in keeps its documents searchable.
fn index_source(conn: &Connection, source: &Source, mut report: impl FnMut(usize, usize)) -> Result<Option<String>, String> {
    let scan = at_low_priority(|| knowledge::scan_files(&source.path))?;
    let plan = knowledge::plan_changes(conn, &source.id, &scan.files)?;
    for path in &plan.removed {
        knowledge::remove_doc(conn, path)?;
    }
    let total = plan.added.len() + plan.updated.len();
    for (done, file) in plan.added.iter().chain(&plan.updated).enumerate() {
        report(done, total);
        let path = Path::new(&file.path);
        // A file another program holds open is tried again on the next pass.
        let Some(text) = at_low_priority(|| read(path)) else { continue };
        if !knowledge::upsert_doc(conn, &source.id, file, &knowledge::doc_title(path, &text), &text)? {
            break;
        }
    }
    let mut left_out = Vec::new();
    if scan.truncated {
        left_out.push(format!("文件太多，只收录了前 {MAX_FILES_PER_SOURCE} 个"));
    }
    if scan.skipped_large > 0 {
        left_out.push(format!("跳过 {} 个超过 {} MB 的文件", scan.skipped_large, MAX_FILE_BYTES / 1024 / 1024));
    }
    if plan.cloud_only > 0 {
        left_out.push(format!("{} 个文件只在云端，没有下载", plan.cloud_only));
    }
    Ok((!left_out.is_empty()).then(|| left_out.join(" · ")))
}

/// The text of a file, empty when none can be got out of it; `None` when it cannot be opened.
fn read(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    // Documents come from anywhere; one the readers trip over must not end the indexing.
    let text = std::panic::catch_unwind(|| knowledge::text_of(path, &bytes));
    Some(text.ok().and_then(Result::ok).flatten().unwrap_or_default())
}

/// Runs `work` with background CPU and disk priority, so indexing stays out of the user's way.
/// Writing to the database stays at normal priority: searches wait for it.
fn at_low_priority<T>(work: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
        };
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
        let out = work();
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
        out
    }
    #[cfg(not(windows))]
    work()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pass_reads_new_files_and_survives_bad_ones() {
        let dir = std::env::temp_dir().join(format!("glimpse-index-{}", uuid::Uuid::new_v4()));
        let docs = dir.join("docs");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::write(docs.join("note.md"), "# 网关排查\n先看超时设置").unwrap();
        std::fs::write(docs.join("broken.pdf"), "not really a pdf").unwrap();
        let big = std::fs::File::create(docs.join("huge.log")).unwrap();
        big.set_len(MAX_FILE_BYTES + 1).unwrap();
        let conn = knowledge::open_at(&dir.join("knowledge.db")).unwrap();
        let source = knowledge::add_source(&conn, docs.to_str().unwrap()).unwrap();

        let mut seen = Vec::new();
        let note = index_source(&conn, &source, |done, total| seen.push((done, total))).unwrap();
        assert_eq!(seen, [(0, 2), (1, 2)]);
        assert_eq!(note.as_deref(), Some("跳过 1 个超过 20 MB 的文件"));
        let now = view(&conn).unwrap().sources.remove(0);
        assert_eq!((now.docs, now.without_text), (2, 1));
        assert_eq!(knowledge::search(&conn, "超时", 3).unwrap()[0].title, "网关排查");

        // Nothing changed: nothing is read again, the damaged file included.
        seen.clear();
        index_source(&conn, &source, |done, total| seen.push((done, total))).unwrap();
        assert!(seen.is_empty());

        std::fs::remove_dir_all(&docs).unwrap();
        assert!(index_source(&conn, &source, |_, _| {}).is_err());
        assert_eq!(knowledge::search(&conn, "超时", 3).unwrap().len(), 1);
        drop(conn);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
