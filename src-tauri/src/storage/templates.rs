//! Portable template packs for sharing or migrating Bot colleagues, Project setups (without local
//! paths), and Routine definitions (without local watched folder paths or secrets).

use crate::engine::agent_tools::AgentMode;
use crate::engine::routines::{self, RoutineFields};
use crate::storage::bots::{self, Bot};
use crate::storage::logs::redact_secrets;
use crate::storage::projects::{self, ProjectFields};
use chrono::Local;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

pub const PACK_KIND: &str = "glimpse-template-pack";
pub const PACK_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotTemplate {
    pub handle: String,
    pub name: String,
    pub rules: String,
    pub tier: String,
    pub mode: AgentMode,
    #[serde(default)]
    pub look: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectTemplate {
    pub name: String,
    #[serde(default)]
    pub instructions: String,
    #[serde(default = "default_true")]
    pub inherit_memory: bool,
    #[serde(default)]
    pub memories: Vec<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutineTemplate {
    pub name: String,
    pub prompt: String,
    /// Local time string (`HH:MM` or `YYYY-MM-DD HH:MM`).
    pub at: String,
    pub repeat: Option<String>,
    #[serde(default)]
    pub bot_handle: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplatePack {
    pub kind: String,
    pub version: u32,
    pub exported_at: String,
    #[serde(default)]
    pub bots: Vec<BotTemplate>,
    #[serde(default)]
    pub projects: Vec<ProjectTemplate>,
    #[serde(default)]
    pub routines: Vec<RoutineTemplate>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ImportReport {
    pub bots_imported: usize,
    pub bots_skipped: usize,
    pub projects_imported: usize,
    pub projects_skipped: usize,
    pub routines_imported: usize,
    pub routines_skipped: usize,
}

/// Exports selected Bots, Projects (with memories, omitting local workspace paths), and Routines
/// (omitting local watched folder paths) as a clean portable pack. Secret-like tokens are redacted.
pub fn export_pack(
    conn: &Connection,
    include_bots: bool,
    include_projects: bool,
    include_routines: bool,
) -> Result<TemplatePack, String> {
    let all_bots = bots::list(conn)?;
    let bots_out = if include_bots {
        all_bots
            .iter()
            .map(|b| BotTemplate {
                handle: b.handle.clone(),
                name: b.name.clone(),
                rules: redact_secrets(&b.rules),
                tier: b.tier.clone(),
                mode: b.mode,
                look: b.look.clone(),
            })
            .collect()
    } else {
        Vec::new()
    };

    let projects_out = if include_projects {
        let mut out = Vec::new();
        for p in projects::list(conn)?.into_iter().filter(|p| !p.archived) {
            let mems = projects::memories(conn, &p.id)?
                .into_iter()
                .map(|m| redact_secrets(&m.content))
                .collect();
            out.push(ProjectTemplate {
                name: p.name,
                instructions: redact_secrets(&p.instructions),
                inherit_memory: p.inherit_memory,
                memories: mems,
            });
        }
        out
    } else {
        Vec::new()
    };

    let routines_out = if include_routines {
        routines::list(conn)?
            .into_iter()
            .filter(|r| r.repeat.as_deref() != Some("watch"))
            .map(|r| {
                let bot_handle = r
                    .bot_id
                    .as_deref()
                    .and_then(|id| all_bots.iter().find(|b| b.id == id))
                    .map(|b| b.handle.clone());
                let at = r.start.split_whitespace().last().unwrap_or("09:00").to_string();
                RoutineTemplate {
                    name: r.name,
                    prompt: redact_secrets(&r.prompt),
                    at,
                    repeat: r.repeat,
                    bot_handle,
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    Ok(TemplatePack {
        kind: PACK_KIND.into(),
        version: PACK_VERSION,
        exported_at: Local::now().format("%Y-%m-%d %H:%M").to_string(),
        bots: bots_out,
        projects: projects_out,
        routines: routines_out,
    })
}

/// Imports a `TemplatePack` JSON string. Existing items with the same handle/name are skipped so
/// nothing is overwritten; local paths are never imported and secret-like strings are redacted.
pub fn import_pack(conn: &Connection, raw_json: &str, now_ts: i64) -> Result<ImportReport, String> {
    let pack: TemplatePack = serde_json::from_str(raw_json).map_err(|e| format!("模板包格式不正确：{e}"))?;
    if pack.kind != PACK_KIND || pack.version != PACK_VERSION {
        return Err(format!("不支持的模板包类型或版本：{} v{}", pack.kind, pack.version));
    }
    let mut report = ImportReport::default();

    // 1. Bots
    let existing_bots = bots::list(conn)?;
    for b in &pack.bots {
        let handle = b.handle.trim().trim_start_matches(['@', '＠']);
        if handle.is_empty() || existing_bots.iter().any(|e| e.handle.eq_ignore_ascii_case(handle)) {
            report.bots_skipped += 1;
            continue;
        }
        let tier = if b.tier == "light" { "light" } else { "deep" }.to_string();
        let candidate = Bot {
            id: String::new(),
            handle: handle.to_string(),
            name: b.name.clone(),
            rules: redact_secrets(&b.rules),
            tier,
            mode: b.mode,
            look: b.look.clone(),
            builtin: false,
        };
        if bots::save(conn, &candidate, now_ts).is_ok() {
            report.bots_imported += 1;
        } else {
            report.bots_skipped += 1;
        }
    }

    // Refresh bot list so imported routines can link by handle.
    let all_bots = bots::list(conn)?;

    // 2. Projects (never set local workspace path from external template)
    let existing_projects = projects::list(conn)?;
    for p in &pack.projects {
        let name = p.name.trim();
        if name.is_empty() || existing_projects.iter().any(|e| e.name.eq_ignore_ascii_case(name)) {
            report.projects_skipped += 1;
            continue;
        }
        let fields = ProjectFields {
            id: None,
            name: name.to_string(),
            workspace: None,
            instructions: redact_secrets(&p.instructions),
            inherit_memory: p.inherit_memory,
        };
        if let Ok(saved) = projects::save(conn, &fields, now_ts) {
            for mem in &p.memories {
                let clean = redact_secrets(mem);
                if !clean.trim().is_empty() {
                    let _ = projects::remember(conn, &saved.id, &clean, now_ts);
                }
            }
            report.projects_imported += 1;
        } else {
            report.projects_skipped += 1;
        }
    }

    // 3. Routines (skip watch folder paths, re-link bot by handle)
    let existing_routines = routines::list(conn)?;
    let now_local = Local::now();
    for r in &pack.routines {
        let name = r.name.trim();
        let prompt = redact_secrets(&r.prompt);
        if name.is_empty()
            || prompt.trim().is_empty()
            || r.repeat.as_deref() == Some("watch")
            || existing_routines.iter().any(|e| e.name.eq_ignore_ascii_case(name))
        {
            report.routines_skipped += 1;
            continue;
        }
        let bot_id = r
            .bot_handle
            .as_deref()
            .and_then(|h| all_bots.iter().find(|b| b.handle.eq_ignore_ascii_case(h)))
            .map(|b| b.id.clone());
        let fields = RoutineFields {
            name: Some(name.to_string()),
            prompt: Some(prompt),
            at: Some(if r.at.trim().is_empty() { "09:00".into() } else { r.at.trim().to_string() }),
            repeat: r.repeat.clone().or_else(|| Some("daily".into())),
            folder: None,
            bot_id,
            ..Default::default()
        };
        if routines::add(conn, &fields, now_local).is_ok() {
            report.routines_imported += 1;
        } else {
            report.routines_skipped += 1;
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        conn
    }

    #[test]
    fn template_pack_round_trips_and_skips_duplicates_and_secrets() {
        let src = db();
        bots::save(
            &src,
            &Bot {
                id: String::new(),
                handle: "Writer".into(),
                name: "文案".into(),
                rules: "写清晰短文，密钥 sk-1234567890abcdefghij 不要泄露".into(),
                tier: "deep".into(),
                mode: AgentMode::Default,
                look: "galet:vert".into(),
                builtin: false,
            },
            10,
        )
        .unwrap();
        let local_ws = std::env::temp_dir().to_string_lossy().into_owned();
        let proj = projects::save(
            &src,
            &ProjectFields {
                id: None,
                name: "产品博客".into(),
                workspace: Some(local_ws.clone()),
                instructions: "保持克制专业".into(),
                inherit_memory: false,
            },
            10,
        )
        .unwrap();
        projects::remember(&src, &proj.id, "读者主要是开发者", 10).unwrap();
        routines::add(
            &src,
            &RoutineFields {
                name: Some("每日选题".into()),
                prompt: Some("整理三条技术选题".into()),
                at: Some("09:30".into()),
                repeat: Some("workdays".into()),
                folder: None,
                bot_id: bots::find(&src, "Writer").unwrap().map(|b| b.id),
                ..Default::default()
            },
            Local::now(),
        )
        .unwrap();

        let pack = export_pack(&src, true, true, true).unwrap();
        let json = serde_json::to_string_pretty(&pack).unwrap();
        assert!(!json.contains("sk-1234567890abcdefghij"));
        assert!(!json.contains(&local_ws));

        // Import into a fresh database: builtin bots are skipped, custom bot/project/routine imported.
        let dst = db();
        let report = import_pack(&dst, &json, 20).unwrap();
        assert_eq!(report.bots_imported, 1);
        assert!(report.bots_skipped >= 4);
        assert_eq!(report.projects_imported, 1);
        assert_eq!(report.routines_imported, 1);

        let imported_proj = projects::find_by_name(&dst, "产品博客").unwrap().unwrap();
        assert_eq!(imported_proj.workspace, None);
        assert_eq!(projects::memories(&dst, &imported_proj.id).unwrap().len(), 1);
        let imported_routine = routines::list(&dst).unwrap().into_iter().find(|r| r.name == "每日选题").unwrap();
        let writer = bots::find(&dst, "Writer").unwrap().unwrap();
        assert_eq!(imported_routine.bot_id.as_deref(), Some(writer.id.as_str()));

        // Re-importing the same pack skips everything cleanly.
        let second = import_pack(&dst, &json, 30).unwrap();
        assert_eq!((second.bots_imported, second.projects_imported, second.routines_imported), (0, 0, 0));
    }
}
