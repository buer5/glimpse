use chrono::Utc;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
pub struct MemoryItem {
    pub id: String,
    pub category: String,
    pub scene: String,
    pub content: String,
    pub source: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertMemoryInput {
    pub id: Option<String>,
    pub category: String,
    pub scene: String,
    pub content: String,
}

pub fn list_memories(
    conn: &Connection,
    category: Option<&str>,
) -> Result<Vec<MemoryItem>, String> {
    let cat = category.map(str::trim).filter(|s| !s.is_empty() && *s != "全部");
    let mut sql = String::from(
        "SELECT id, category, scene, content, source, created_at, updated_at FROM memories",
    );
    let mut params_vec: Vec<String> = Vec::new();
    if let Some(c) = cat {
        sql.push_str(" WHERE category = ?");
        params_vec.push(c.to_string());
    }
    sql.push_str(" ORDER BY updated_at DESC LIMIT 200");

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Failed to prepare memory query: {e}"))?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(params_vec.iter()), |r| {
            Ok(MemoryItem {
                id: r.get(0)?,
                category: r.get(1)?,
                scene: r.get(2)?,
                content: r.get(3)?,
                source: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
            })
        })
        .map_err(|e| format!("Failed to query memories: {e}"))?;

    let mut items = Vec::new();
    for row in rows {
        items.push(row.map_err(|e| format!("Failed to read memory row: {e}"))?);
    }
    Ok(items)
}

pub fn upsert_memory(conn: &Connection, input: UpsertMemoryInput) -> Result<MemoryItem, String> {
    let now = Utc::now().timestamp();
    let content = input.content.trim().to_string();
    if content.is_empty() {
        return Err("Memory content cannot be empty".to_string());
    }
    let category = if input.category.trim().is_empty() {
        "习惯".to_string()
    } else {
        input.category.trim().to_string()
    };
    let scene = if input.scene.trim().is_empty() {
        "通用".to_string()
    } else {
        input.scene.trim().to_string()
    };

    if let Some(id) = input.id.filter(|s| !s.trim().is_empty()) {
        conn.execute(
            "UPDATE memories SET category = ?1, scene = ?2, content = ?3, updated_at = ?4 WHERE id = ?5",
            params![category, scene, content, now, id],
        )
        .map_err(|e| format!("Failed to update memory: {e}"))?;

        return conn
            .query_row(
                "SELECT id, category, scene, content, source, created_at, updated_at FROM memories WHERE id = ?1",
                params![id],
                |r| {
                    Ok(MemoryItem {
                        id: r.get(0)?,
                        category: r.get(1)?,
                        scene: r.get(2)?,
                        content: r.get(3)?,
                        source: r.get(4)?,
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                    })
                },
            )
            .map_err(|e| format!("Failed to fetch updated memory: {e}"));
    }

    let id = Uuid::new_v4().to_string();
    let source = "manual".to_string();
    conn.execute(
        "INSERT INTO memories(id, category, scene, content, source, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![id, category, scene, content, source, now],
    )
    .map_err(|e| format!("Failed to insert memory: {e}"))?;

    Ok(MemoryItem {
        id,
        category,
        scene,
        content,
        source,
        created_at: now,
        updated_at: now,
    })
}

pub fn delete_memory(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM memories WHERE id = ?1", params![id])
        .map_err(|e| format!("Failed to delete memory: {e}"))?;
    Ok(())
}
