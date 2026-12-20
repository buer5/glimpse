//! Copies of the database and config in `~/.glimpse/backups`: made before an upgrade changes the
//! database, once a week, and on request. Restoring one is done at the next start, before the
//! database is opened, after the data in use is itself put aside as a backup.

use chrono::{DateTime, Local};
use rusqlite::Connection;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

/// Backups kept; older ones are removed when a new one is made.
const KEPT: usize = 8;
const WEEK_SECS: i64 = 7 * 86_400;
const DB_FILE: &str = "glimpse.db";
const CONFIG_FILE: &str = "config.json";
const PENDING: &str = "restore-pending";

/// Why a backup was made; the last part of its folder name.
pub mod reason {
    pub const UPGRADE: &str = "before-upgrade";
    pub const WEEKLY: &str = "weekly";
    pub const MANUAL: &str = "manual";
    pub const RESTORE: &str = "before-restore";
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Backup {
    pub name: String,
    pub reason: String,
    pub created_at: i64,
    pub bytes: u64,
}

pub fn root() -> PathBuf {
    crate::storage::config::app_data_dir().join("backups")
}

fn stamp(now: DateTime<Local>, why: &str) -> String {
    format!("{}-{why}", now.format("%Y%m%d-%H%M%S"))
}

/// Writes a consistent copy of the open database, and the config next to it, into a new backup.
pub fn create_in(conn: &Connection, root: &Path, config: &Path, why: &str, now: DateTime<Local>) -> Result<String, String> {
    let name = stamp(now, why);
    let folder = root.join(&name);
    fs::create_dir_all(&folder).map_err(|e| format!("创建备份文件夹失败：{e}"))?;
    let target = folder.join(DB_FILE);
    conn.execute("VACUUM INTO ?1", [target.to_string_lossy()]).map_err(|e| format!("备份数据库失败：{e}"))?;
    if config.exists() {
        fs::copy(config, folder.join(CONFIG_FILE)).map_err(|e| format!("备份设置失败：{e}"))?;
    }
    prune(root)?;
    Ok(name)
}

pub fn create(conn: &Connection, why: &str) -> Result<String, String> {
    create_in(conn, &root(), &crate::storage::config::config_path(), why, Local::now())
}

fn prune(root: &Path) -> Result<(), String> {
    let all = list_in(root)?;
    for old in all.iter().skip(KEPT) {
        fs::remove_dir_all(root.join(&old.name)).map_err(|e| format!("清理旧备份失败：{e}"))?;
    }
    Ok(())
}

/// The backups, newest first.
pub fn list_in(root: &Path) -> Result<Vec<Backup>, String> {
    let Ok(entries) = fs::read_dir(root) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let db = entry.path().join(DB_FILE);
        let Ok(meta) = fs::metadata(&db) else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(created) = name
            .get(..15)
            .and_then(|s| chrono::NaiveDateTime::parse_from_str(s, "%Y%m%d-%H%M%S").ok())
            .and_then(|t| t.and_local_timezone(Local).earliest())
        else {
            continue;
        };
        out.push(Backup { reason: name.get(16..).unwrap_or("").to_string(), name, created_at: created.timestamp(), bytes: meta.len() });
    }
    out.sort_by(|a, b| b.name.cmp(&a.name));
    Ok(out)
}

pub fn list() -> Result<Vec<Backup>, String> {
    list_in(&root())
}

/// Whether the newest backup is more than a week old, or there is none.
pub fn weekly_due(root: &Path, now: DateTime<Local>) -> bool {
    list_in(root).ok().and_then(|l| l.first().map(|b| b.created_at)).is_none_or(|at| now.timestamp() - at >= WEEK_SECS)
}

/// Marks a backup to be put back at the next start.
pub fn schedule_restore_in(root: &Path, name: &str) -> Result<(), String> {
    if name.contains(['/', '\\']) || name.contains("..") || !root.join(name).join(DB_FILE).is_file() {
        return Err("找不到这份备份".into());
    }
    fs::write(root.join(PENDING), name).map_err(|e| format!("准备恢复失败：{e}"))
}

pub fn schedule_restore(name: &str) -> Result<(), String> {
    schedule_restore_in(&root(), name)
}

/// Deletes a single backup directory after validating against path traversal.
pub fn delete_in(root: &Path, name: &str) -> Result<(), String> {
    if name.is_empty() || name.contains(['/', '\\']) || name.contains("..") {
        return Err("备份名称无效".into());
    }
    let dir = root.join(name);
    if !dir.is_dir() {
        return Err("找不到这份备份".into());
    }
    fs::remove_dir_all(&dir).map_err(|e| format!("删除备份失败：{e}"))
}

pub fn delete(name: &str) -> Result<(), String> {
    delete_in(&root(), name)
}

/// Puts back the backup marked by `schedule_restore`, if any, before the database is opened.
/// The data in use is kept as a backup first. Returns the backup put back.
pub fn apply_pending_in(root: &Path, data_dir: &Path, now: DateTime<Local>) -> Result<Option<String>, String> {
    let marker = root.join(PENDING);
    let Ok(name) = fs::read_to_string(&marker) else {
        return Ok(None);
    };
    let name = name.trim().to_string();
    let source = root.join(&name);
    if !source.join(DB_FILE).is_file() {
        let _ = fs::remove_file(&marker);
        return Err(format!("要恢复的备份不见了：{name}"));
    }
    let aside = root.join(stamp(now, reason::RESTORE));
    fs::create_dir_all(&aside).map_err(|e| format!("恢复前备份失败：{e}"))?;
    for file in [DB_FILE, "glimpse.db-wal", "glimpse.db-shm", CONFIG_FILE] {
        let current = data_dir.join(file);
        if current.exists() {
            fs::copy(&current, aside.join(file)).map_err(|e| format!("恢复前备份失败：{e}"))?;
        }
    }
    for stale in ["glimpse.db-wal", "glimpse.db-shm"] {
        let _ = fs::remove_file(data_dir.join(stale));
    }
    fs::copy(source.join(DB_FILE), data_dir.join(DB_FILE)).map_err(|e| format!("恢复数据库失败：{e}"))?;
    if source.join(CONFIG_FILE).is_file() {
        fs::copy(source.join(CONFIG_FILE), data_dir.join(CONFIG_FILE)).map_err(|e| format!("恢复设置失败：{e}"))?;
    }
    fs::remove_file(&marker).map_err(|e| format!("恢复收尾失败：{e}"))?;
    Ok(Some(name))
}

pub fn apply_pending() -> Result<Option<String>, String> {
    apply_pending_in(&root(), &crate::storage::config::app_data_dir(), Local::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glimpse-backup-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn at(day: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, day, 9, 30, 0).unwrap()
    }

    fn db_with(path: &Path, note: &str) -> Connection {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch("CREATE TABLE IF NOT EXISTS t(v TEXT); DELETE FROM t;").unwrap();
        conn.execute("INSERT INTO t(v) VALUES (?1)", [note]).unwrap();
        conn
    }

    fn value(path: &Path) -> String {
        Connection::open(path).unwrap().query_row("SELECT v FROM t", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn backups_are_listed_newest_first_and_only_the_last_few_kept() {
        let data = scratch();
        let root = data.join("backups");
        let conn = db_with(&data.join(DB_FILE), "a");
        assert!(weekly_due(&root, at(1)));
        for day in 1..=10 {
            create_in(&conn, &root, &data.join(CONFIG_FILE), reason::MANUAL, at(day)).unwrap();
        }
        let list = list_in(&root).unwrap();
        assert_eq!(list.len(), KEPT);
        assert_eq!(list[0].name, "20261210-093000-manual");
        assert_eq!((list[0].reason.as_str(), list[0].created_at), (reason::MANUAL, at(10).timestamp()));
        assert!(!weekly_due(&root, at(16)));
        assert!(weekly_due(&root, at(17)));
        drop(conn);
        fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn a_restore_puts_the_backup_back_and_keeps_what_was_there() {
        let data = scratch();
        let root = data.join("backups");
        fs::write(data.join(CONFIG_FILE), "{\"old\":true}").unwrap();
        let name = {
            let conn = db_with(&data.join(DB_FILE), "before");
            create_in(&conn, &root, &data.join(CONFIG_FILE), reason::MANUAL, at(1)).unwrap()
        };
        drop(db_with(&data.join(DB_FILE), "after"));
        fs::write(data.join(CONFIG_FILE), "{\"new\":true}").unwrap();

        assert!(schedule_restore_in(&root, "..\\elsewhere").is_err());
        assert!(schedule_restore_in(&root, "missing").is_err());
        schedule_restore_in(&root, &name).unwrap();
        assert_eq!(apply_pending_in(&root, &data, at(2)).unwrap(), Some(name));
        assert_eq!(value(&data.join(DB_FILE)), "before");
        assert_eq!(fs::read_to_string(data.join(CONFIG_FILE)).unwrap(), "{\"old\":true}");
        let aside = root.join("20261202-093000-before-restore");
        assert_eq!(value(&aside.join(DB_FILE)), "after");
        assert_eq!(apply_pending_in(&root, &data, at(3)).unwrap(), None);
        assert!(delete_in(&root, "..\\elsewhere").is_err());
        let aside_name = "20261202-093000-before-restore";
        delete_in(&root, aside_name).unwrap();
        assert!(!root.join(aside_name).exists());
        fs::remove_dir_all(&data).unwrap();
    }
}
