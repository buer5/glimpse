//! Projects: conversations grouped under a name, with the project's own folder for agents, its
//! standing instructions and its own memory. What is learned in a project stays in it; a project
//! can also leave the personal memory out altogether.

use crate::storage::memory::{list_memories, MemoryItem};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const NAME_CHARS: usize = 24;
const INSTRUCTIONS_CHARS: usize = 4000;
const MEMORY_CHARS: usize = 500;
/// Project memories handed to a run, newest first.
const MEMORIES_GIVEN: usize = 60;

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS projects (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL UNIQUE COLLATE NOCASE,
            workspace TEXT,
            instructions TEXT NOT NULL DEFAULT '',
            inherit_memory INTEGER NOT NULL DEFAULT 1,
            archived INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS project_memories (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            content TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_project_memories ON project_memories(project_id);",
    )
    .map_err(|e| format!("Failed to create project tables: {e}"))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    /// The folder agents work in for this project, instead of the default workspace.
    pub workspace: Option<String>,
    pub instructions: String,
    /// Runs in the project also see the personal memory.
    pub inherit_memory: bool,
    pub archived: bool,
    pub created_at: i64,
    pub sessions: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProjectFields {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub instructions: String,
    pub inherit_memory: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProjectMemory {
    pub id: String,
    pub project_id: String,
    pub content: String,
    pub created_at: i64,
}

const COLUMNS: &str = "p.id, p.name, p.workspace, p.instructions, p.inherit_memory, p.archived, p.created_at,
    (SELECT COUNT(*) FROM sessions s WHERE s.project_id = p.id)";

fn read(r: &rusqlite::Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: r.get(0)?,
        name: r.get(1)?,
        workspace: r.get(2)?,
        instructions: r.get(3)?,
        inherit_memory: r.get(4)?,
        archived: r.get(5)?,
        created_at: r.get(6)?,
        sessions: r.get(7)?,
    })
}

/// The projects, open ones first, then by name.
pub fn list(conn: &Connection) -> Result<Vec<Project>, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT {COLUMNS} FROM projects p ORDER BY p.archived, p.name COLLATE NOCASE"))
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], read).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取项目失败：{e}"))
}

fn get(conn: &Connection, id: &str) -> Result<Option<Project>, String> {
    conn.query_row(&format!("SELECT {COLUMNS} FROM projects p WHERE p.id = ?1"), [id], read)
        .optional()
        .map_err(|e| format!("读取项目失败：{e}"))
}

pub fn find_by_name(conn: &Connection, name: &str) -> Result<Option<Project>, String> {
    conn.query_row(&format!("SELECT {COLUMNS} FROM projects p WHERE p.name = ?1"), [name.trim()], read)
        .optional()
        .map_err(|e| format!("读取项目失败：{e}"))
}

/// Creates a project (no `id`) or edits one.
pub fn save(conn: &Connection, fields: &ProjectFields, now: i64) -> Result<Project, String> {
    let name: String = fields.name.trim().chars().take(NAME_CHARS).collect();
    if name.is_empty() {
        return Err("项目要有名字".into());
    }
    let workspace = fields.workspace.as_deref().map(str::trim).filter(|w| !w.is_empty());
    if let Some(w) = workspace {
        if !std::path::Path::new(w).is_dir() {
            return Err(format!("找不到这个文件夹：{w}"));
        }
    }
    let instructions: String = fields.instructions.trim().chars().take(INSTRUCTIONS_CHARS).collect();
    let id = fields.id.clone().filter(|i| !i.is_empty()).unwrap_or_else(|| Uuid::new_v4().to_string());
    if find_by_name(conn, &name)?.is_some_and(|other| other.id != id) {
        return Err(format!("已经有一个叫「{name}」的项目了"));
    }
    conn.execute(
        "INSERT INTO projects(id, name, workspace, instructions, inherit_memory, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET name = ?2, workspace = ?3, instructions = ?4, inherit_memory = ?5",
        params![id, name, workspace, instructions, fields.inherit_memory, now],
    )
    .map_err(|e| format!("保存项目失败：{e}"))?;
    get(conn, &id)?.ok_or_else(|| "保存项目失败".to_string())
}

pub fn set_archived(conn: &Connection, id: &str, archived: bool) -> Result<(), String> {
    conn.execute("UPDATE projects SET archived = ?2 WHERE id = ?1", params![id, archived])
        .map(|_| ())
        .map_err(|e| format!("保存项目失败：{e}"))
}

/// Removes a project and its memory; its conversations stay, outside any project.
pub fn delete(conn: &Connection, id: &str) -> Result<(), String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute("UPDATE sessions SET project_id = NULL WHERE project_id = ?1", [id]).map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM project_memories WHERE project_id = ?1", [id]).map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM projects WHERE id = ?1", [id]).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| format!("删除项目失败：{e}"))
}

/// Puts a conversation in a project, or takes it out with `None`.
pub fn assign(conn: &Connection, session_id: &str, project_id: Option<&str>) -> Result<(), String> {
    let changed = conn
        .execute("UPDATE sessions SET project_id = ?2 WHERE id = ?1", params![session_id, project_id])
        .map_err(|e| format!("保存失败：{e}"))?;
    if changed == 0 {
        return Err("找不到这段对话".into());
    }
    Ok(())
}

pub fn of_session(conn: &Connection, session_id: &str) -> Result<Option<Project>, String> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM projects p JOIN sessions s0 ON s0.project_id = p.id WHERE s0.id = ?1"),
        [session_id],
        read,
    )
    .optional()
    .map_err(|e| format!("读取项目失败：{e}"))
}

pub fn memories(conn: &Connection, project_id: &str) -> Result<Vec<ProjectMemory>, String> {
    let mut stmt = conn
        .prepare("SELECT id, project_id, content, created_at FROM project_memories WHERE project_id = ?1 ORDER BY created_at DESC, rowid DESC")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([project_id], |r| Ok(ProjectMemory { id: r.get(0)?, project_id: r.get(1)?, content: r.get(2)?, created_at: r.get(3)? }))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取项目记忆失败：{e}"))
}

/// Adds a fact to the project's memory; one it already holds is left as it is. `None` then.
pub fn remember(conn: &Connection, project_id: &str, content: &str, now: i64) -> Result<Option<String>, String> {
    let content: String = content.trim().chars().take(MEMORY_CHARS).collect();
    if content.is_empty() {
        return Err("要记住的内容是空的".into());
    }
    let known: bool = conn
        .prepare("SELECT 1 FROM project_memories WHERE project_id = ?1 AND content = ?2")
        .and_then(|mut s| s.exists(params![project_id, content]))
        .map_err(|e| e.to_string())?;
    if known {
        return Ok(None);
    }
    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO project_memories(id, project_id, content, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, project_id, content, now],
    )
    .map_err(|e| format!("保存项目记忆失败：{e}"))?;
    Ok(Some(id))
}

pub fn forget(conn: &Connection, memory_id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM project_memories WHERE id = ?1", [memory_id]).map(|_| ()).map_err(|e| format!("删除项目记忆失败：{e}"))
}

fn as_memory(id: String, category: &str, scene: &str, content: String, at: i64) -> MemoryItem {
    MemoryItem { id, category: category.into(), scene: scene.into(), content, source: "project".into(), created_at: at, updated_at: at }
}

/// What a run in `session_id` remembers: the project's instructions and memory when the
/// conversation is in one, and the personal memory unless the project leaves it out.
pub fn memories_for_session(conn: &Connection, session_id: Option<&str>) -> Result<Vec<MemoryItem>, String> {
    let project = match session_id {
        Some(sid) => of_session(conn, sid)?,
        None => None,
    };
    let mut out = Vec::new();
    if let Some(p) = &project {
        if !p.instructions.is_empty() {
            out.push(as_memory(format!("project:{}", p.id), "项目说明", &p.name, p.instructions.clone(), p.created_at));
        }
        out.extend(
            memories(conn, &p.id)?
                .into_iter()
                .take(MEMORIES_GIVEN)
                .map(|m| as_memory(m.id, "项目记忆", &p.name, m.content, m.created_at)),
        );
    }
    if project.as_ref().is_none_or(|p| p.inherit_memory) {
        out.extend(list_memories(conn, None)?);
    }
    Ok(out)
}

/// The folder an agent works in for this conversation, when its project has one.
pub fn workspace_of(conn: &Connection, session_id: &str) -> Result<Option<String>, String> {
    Ok(of_session(conn, session_id)?.and_then(|p| p.workspace))
}

/// The project's standing instructions for this conversation, placed in the cacheable `project` prompt layer.
pub fn instructions_of(conn: &Connection, session_id: &str) -> Result<Option<String>, String> {
    Ok(of_session(conn, session_id)?
        .map(|p| p.instructions)
        .filter(|s| !s.trim().is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        conn
    }

    fn session(conn: &Connection, id: &str) {
        conn.execute(
            "INSERT INTO sessions(id, title, scene_tag, source_app, created_at, updated_at) VALUES (?1, 't', '杂活', 'x', 0, 0)",
            [id],
        )
        .unwrap();
    }

    fn fields(name: &str, inherit: bool) -> ProjectFields {
        ProjectFields { name: name.into(), instructions: "用 TypeScript，提交信息写英文".into(), inherit_memory: inherit, ..Default::default() }
    }

    #[test]
    fn projects_are_saved_named_once_and_removed_without_their_conversations() {
        let conn = db();
        let p = save(&conn, &fields("  Glimpse 3.0 ", true), 1).unwrap();
        assert_eq!((p.name.as_str(), p.sessions, p.workspace.as_deref()), ("Glimpse 3.0", 0, None));
        assert!(save(&conn, &fields("glimpse 3.0", true), 2).unwrap_err().contains("已经有"));
        assert!(save(&conn, &ProjectFields { workspace: Some("Z:\\no\\such\\dir".into()), ..fields("别的", true) }, 2).is_err());

        session(&conn, "s1");
        assign(&conn, "s1", Some(&p.id)).unwrap();
        assert!(assign(&conn, "gone", Some(&p.id)).is_err());
        assert_eq!(list(&conn).unwrap()[0].sessions, 1);
        assert_eq!(of_session(&conn, "s1").unwrap().map(|p| p.name), Some("Glimpse 3.0".into()));

        set_archived(&conn, &p.id, true).unwrap();
        save(&conn, &fields("Alpha", true), 3).unwrap();
        assert_eq!(list(&conn).unwrap().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Alpha", "Glimpse 3.0"]);

        delete(&conn, &p.id).unwrap();
        assert!(of_session(&conn, "s1").unwrap().is_none());
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 1);
    }

    #[test]
    fn a_project_keeps_its_own_memory() {
        let conn = db();
        crate::storage::memory::upsert_memory(
            &conn,
            crate::storage::memory::UpsertMemoryInput { id: None, category: "偏好".into(), scene: "通用".into(), content: "喜欢深色主题".into() },
        )
        .unwrap();
        let open = save(&conn, &fields("开放", true), 1).unwrap();
        let sealed = save(&conn, &fields("保密", false), 1).unwrap();
        session(&conn, "a");
        session(&conn, "b");
        session(&conn, "c");
        assign(&conn, "a", Some(&open.id)).unwrap();
        assign(&conn, "b", Some(&sealed.id)).unwrap();
        assert!(remember(&conn, &open.id, "接口统一走 ipc.ts", 5).unwrap().is_some());
        assert!(remember(&conn, &open.id, "接口统一走 ipc.ts", 6).unwrap().is_none());
        remember(&conn, &sealed.id, "客户代号 K", 5).unwrap();

        let contents = |sid: Option<&str>| -> Vec<String> {
            memories_for_session(&conn, sid).unwrap().into_iter().map(|m| m.content).collect()
        };
        assert_eq!(contents(Some("a")), ["用 TypeScript，提交信息写英文", "接口统一走 ipc.ts", "喜欢深色主题"]);
        assert_eq!(contents(Some("b")), ["用 TypeScript，提交信息写英文", "客户代号 K"]);
        assert_eq!(contents(Some("c")), ["喜欢深色主题"]);
        assert_eq!(contents(None), ["喜欢深色主题"]);

        let id = memories(&conn, &open.id).unwrap()[0].id.clone();
        forget(&conn, &id).unwrap();
        assert!(memories(&conn, &open.id).unwrap().is_empty());
    }
}
