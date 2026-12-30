//! Ordered schema changes for databases made by earlier versions. `PRAGMA user_version` records
//! the last change applied; each later one runs in its own transaction together with the bump,
//! so an interrupted upgrade resumes at the change it stopped on.
//!
//! Tables are created in their latest shape (`CREATE TABLE IF NOT EXISTS`) before this runs, so
//! a change that adds columns checks first: a new database already has them.

use rusqlite::Connection;

type Step = fn(&Connection) -> rusqlite::Result<()>;

/// Append only: a step's position is its version number.
const STEPS: &[(&str, Step)] = &[
    ("sessions.origin", |c| add_columns(c, "sessions", &[("origin", "TEXT NOT NULL DEFAULT 'user'")])),
    ("sessions.agent", |c| {
        if has_column(c, "sessions", "agent")? {
            return Ok(());
        }
        // Any session the agent worked in reopens in Agents.
        c.execute_batch(
            "ALTER TABLE sessions ADD COLUMN agent INTEGER NOT NULL DEFAULT 0;
             UPDATE sessions SET agent = 1 WHERE id IN (SELECT session_id FROM messages WHERE role IN ('tool', 'context'));",
        )
    }),
    ("usage_daily.cached_tokens", |c| add_columns(c, "usage_daily", &[("cached_tokens", "INTEGER NOT NULL DEFAULT 0")])),
    ("reminders.repeat", |c| add_columns(c, "reminders", &[("repeat", "TEXT")])),
    ("life_notes todo fields", |c| {
        add_columns(
            c,
            "life_notes",
            &[
                ("due_date", "TEXT"),
                ("due_time", "TEXT"),
                ("priority", "INTEGER NOT NULL DEFAULT 0"),
                ("list_name", "TEXT"),
                ("done_at", "INTEGER"),
            ],
        )
    }),
    ("routines.folder", |c| add_columns(c, "routines", &[("folder", "TEXT"), ("folder_seen", "INTEGER")])),
    ("sessions.project_id", |c| add_columns(c, "sessions", &[("project_id", "TEXT")])),
    ("bots: look, own threads and routines", |c| {
        add_columns(c, "bots", &[("look", "TEXT NOT NULL DEFAULT ''")])?;
        add_columns(c, "sessions", &[("bot_id", "TEXT")])?;
        add_columns(c, "routines", &[("bot_id", "TEXT")])?;
        for handle in ["Lead", "Scout", "Builder", "Critic"] {
            c.execute(
                "UPDATE bots SET look = ?2 WHERE builtin = 1 AND handle = ?1 AND look = ''",
                [handle, crate::storage::bots::builtin_look(handle)],
            )?;
        }
        Ok(())
    }),
    ("bots: looks from the avatar catalogue", |c| {
        // 3.1.0 stored "shape:colour index"; the catalogue names both.
        const SHAPES: [(&str, &str); 5] =
            [("circle", "cercle"), ("squircle", "squircle"), ("hex", "hexagone"), ("drop", "goutte"), ("pebble", "galet")];
        const COLOURS: [&str; 8] = ["bleu", "turquoise", "ambre", "rose", "violet", "vert", "orange", "gris"];
        for (handle, first) in [("Lead", "squircle:0"), ("Scout", "drop:1"), ("Builder", "hex:2"), ("Critic", "pebble:4")] {
            c.execute(
                "UPDATE bots SET look = ?3 WHERE builtin = 1 AND handle = ?1 AND look = ?2",
                [handle, first, crate::storage::bots::builtin_look(handle)],
            )?;
        }
        let looks: Vec<(String, String)> = c
            .prepare("SELECT id, look FROM bots WHERE look <> ''")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, look) in looks {
            let Some((shape, colour)) = look.split_once(':') else { continue };
            let Some((_, shape)) = SHAPES.iter().find(|(old, _)| *old == shape) else { continue };
            let Some(colour) = colour.parse::<usize>().ok().and_then(|i| COLOURS.get(i)) else { continue };
            c.execute("UPDATE bots SET look = ?2 WHERE id = ?1", [id, format!("{shape}:{colour}")])?;
        }
        Ok(())
    }),
    ("teams.project_id", |c| add_columns(c, "teams", &[("project_id", "TEXT")])),
    ("routines.watch_url", |c| add_columns(c, "routines", &[("watch_url", "TEXT"), ("watch_hash", "TEXT")])),
    ("agent_checkpoints", |c| crate::engine::agent::init_checkpoint_schema_sql(c)),
    ("skills and mcp_call_logs", |c| {
        crate::storage::skills::init_schema_sql(c)?;
        crate::engine::connectors::init_call_logs_sql(c)
    }),
    ("screen_scan_summaries", |c| crate::storage::activity::init_summaries_sql(c)),
    ("sessions.interaction_mode", |c| {
        if has_column(c, "sessions", "interaction_mode")? {
            return Ok(());
        }
        c.execute_batch(
            "ALTER TABLE sessions ADD COLUMN interaction_mode TEXT NOT NULL DEFAULT 'fast';
             UPDATE sessions SET interaction_mode = 'deep' WHERE agent = 1;",
        )
    }),
    ("skills: tools the agent has", |c| {
        // The packs seeded before 4.0.0-beta.11 recommended tools under names the agent does not know.
        for (old, name) in [("Grep", "Search"), ("Run", "Command"), ("BrowserOpen", "Browser")] {
            c.execute(
                "UPDATE skills SET tools_json = replace(tools_json, ?1, ?2) WHERE builtin = 1",
                [format!("\"{old}\""), format!("\"{name}\"")],
            )?;
        }
        Ok(())
    }),
    ("teams.kind", |c| add_columns(c, "teams", &[("kind", "TEXT NOT NULL DEFAULT 'work'")])),
    ("bots: what the built-in ones are there for", |c| {
        // Only where the words from before are still there: what the user wrote stays.
        const BEFORE: [(&str, &str); 4] = [
            ("Lead", "你是团队总管。先把用户的目标拆成几步，简单的自己做；需要查资料交给 @Scout，需要改代码交给 @Builder，改完交给 @Critic 审查。最后把结果汇总给用户。"),
            ("Scout", "你是调研员，只读不写。把事实查清楚：读相关文件、搜资料，结论都带上出处（文件路径和行号，或网址）。"),
            ("Builder", "你是工程师。按要求修改代码并运行测试或构建来验证，改完列出改了哪些文件、怎么验证的。需要审查时交给 @Critic。"),
            ("Critic", "你是反方审查员，只读不写。逐条找出改动里的错误、漏掉的边界情况和没有验证的地方，每条都给出证据。没有问题就明确说「通过」；有问题就交回给改动的同事。"),
        ];
        for (handle, before) in BEFORE {
            c.execute(
                "UPDATE bots SET rules = ?3 WHERE builtin = 1 AND handle = ?1 AND rules = ?2",
                [handle, before, crate::storage::bots::builtin_rules(handle).expect("a built-in colleague")],
            )?;
        }
        Ok(())
    }),
    ("bots that talk by themselves", |c| {
        add_columns(c, "team_messages", &[("opens", "INTEGER NOT NULL DEFAULT 0")])?;
        c.execute_batch("CREATE TABLE IF NOT EXISTS bot_thoughts (at INTEGER NOT NULL, bot_id TEXT, said TEXT NOT NULL DEFAULT '');")
    }),
    ("how much a bot did before it spoke", |c| add_columns(c, "team_messages", &[("did", "INTEGER NOT NULL DEFAULT 0")])),
];

pub const LATEST: u32 = STEPS.len() as u32;

fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    conn.prepare("SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2")?.exists([table, column])
}

fn add_columns(conn: &Connection, table: &str, columns: &[(&str, &str)]) -> rusqlite::Result<()> {
    for (name, decl) in columns {
        if !has_column(conn, table, name)? {
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {name} {decl};"))?;
        }
    }
    Ok(())
}

/// Brings the database up to `LATEST`. A database from a newer version is left as it is.
pub fn run(conn: &Connection) -> Result<(), String> {
    let current: u32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| format!("Failed to read schema version: {e}"))?;
    if current >= LATEST {
        return Ok(());
    }
    // Everything written so far goes into the main file first, so the upgrade starts from a
    // complete database rather than one spread over the WAL.
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .map_err(|e| format!("Failed to checkpoint before upgrading: {e}"))?;
    for (version, (name, step)) in STEPS.iter().enumerate().skip(current as usize) {
        let version = version as u32 + 1;
        let tx = conn.unchecked_transaction().map_err(|e| format!("Failed to start upgrade {version}: {e}"))?;
        step(&tx).map_err(|e| format!("Failed to upgrade the database ({name}): {e}"))?;
        tx.pragma_update(None, "user_version", version).map_err(|e| format!("Failed to record upgrade {version}: {e}"))?;
        tx.commit().map_err(|e| format!("Failed to finish upgrade {version}: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(conn: &Connection) -> u32 {
        conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_new_database_starts_at_the_latest_version() {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        assert_eq!(version(&conn), LATEST);
        assert!(has_column(&conn, "life_notes", "due_date").unwrap() && has_column(&conn, "sessions", "agent").unwrap());
    }

    #[test]
    fn an_old_database_is_upgraded_once_and_keeps_its_rows() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT NOT NULL, scene_tag TEXT NOT NULL, source_app TEXT NOT NULL,
                 pinned INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
             CREATE TABLE messages (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, role TEXT NOT NULL, content TEXT NOT NULL, created_at INTEGER NOT NULL);
             CREATE TABLE usage_daily (date TEXT PRIMARY KEY, input_tokens INTEGER NOT NULL DEFAULT 0, output_tokens INTEGER NOT NULL DEFAULT 0, vision_calls INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE life_notes (id TEXT PRIMARY KEY, content TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0, reminder_label TEXT, created_at INTEGER NOT NULL);
             INSERT INTO sessions VALUES ('s1', '修构建', '开发', 'Code.exe', 0, 1, 1);
             INSERT INTO messages VALUES ('m1', 's1', 'tool', '{}', 1);
             INSERT INTO life_notes VALUES ('n1', '交房租', 0, NULL, 1);",
        )
        .unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        assert_eq!(version(&conn), LATEST);
        let agent: i64 = conn.query_row("SELECT agent FROM sessions WHERE id = 's1'", [], |r| r.get(0)).unwrap();
        let priority: i64 = conn.query_row("SELECT priority FROM life_notes WHERE id = 'n1'", [], |r| r.get(0)).unwrap();
        assert_eq!((agent, priority), (1, 0));
        // Opening it again changes nothing.
        crate::storage::db::init_schema(&conn).unwrap();
        assert_eq!(version(&conn), LATEST);
    }

    #[test]
    fn looks_from_3_1_0_move_to_the_catalogue() {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        conn.execute_batch(
            "DELETE FROM bots;
             INSERT INTO bots(id, handle, name, rules, tier, mode, builtin, created_at, look) VALUES
                 ('a', 'Lead', '', '', 'deep', 'Default', 1, 0, 'squircle:0'),
                 ('b', 'Writer', '', '', 'light', 'Default', 0, 1, 'drop:6'),
                 ('c', 'Fresh', '', '', 'light', 'Default', 0, 2, 'capsule:rose'),
                 ('d', 'Plain', '', '', 'light', 'Default', 0, 3, '');",
        )
        .unwrap();
        let before_looks = STEPS.iter().position(|(n, _)| *n == "bots: looks from the avatar catalogue").unwrap() as u32;
        conn.pragma_update(None, "user_version", before_looks).unwrap();
        run(&conn).unwrap();
        let looks: Vec<String> =
            conn.prepare("SELECT look FROM bots ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(looks, ["cercle:encre", "goutte:orange", "capsule:rose", ""]);
    }

    #[test]
    fn built_in_bots_get_their_new_rules_unless_they_were_rewritten() {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        conn.execute_batch(
            "UPDATE bots SET rules = '你是调研员，只读不写。把事实查清楚：读相关文件、搜资料，结论都带上出处（文件路径和行号，或网址）。' WHERE handle = 'Scout';
             UPDATE bots SET rules = '只写测试' WHERE handle = 'Builder';",
        )
        .unwrap();
        let before = STEPS.iter().position(|(n, _)| *n == "bots: what the built-in ones are there for").unwrap() as u32;
        conn.pragma_update(None, "user_version", before).unwrap();
        run(&conn).unwrap();
        let rules = |handle: &str| crate::storage::bots::find(&conn, handle).unwrap().unwrap().rules;
        assert_eq!(rules("Scout"), crate::storage::bots::builtin_rules("Scout").unwrap());
        assert_eq!(rules("Builder"), "只写测试");
    }

    #[test]
    fn seeded_skill_packs_name_tools_the_agent_has() {
        let conn = Connection::open_in_memory().unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        conn.execute_batch(
            r#"UPDATE skills SET tools_json = '["Read","Grep","Edit","Run"]' WHERE slug = 'bug-triage';
               INSERT INTO skills(id, slug, name, prompt, tools_json, builtin, created_at, updated_at)
                   VALUES ('own', 'own', '自己写的', '…', '["Run"]', 0, 0, 0);"#,
        )
        .unwrap();
        let before = STEPS.iter().position(|(n, _)| *n == "skills: tools the agent has").unwrap() as u32;
        conn.pragma_update(None, "user_version", before).unwrap();
        run(&conn).unwrap();
        let tools = |slug: &str| -> String {
            conn.query_row("SELECT tools_json FROM skills WHERE slug = ?1", [slug], |r| r.get(0)).unwrap()
        };
        assert_eq!(tools("bug-triage"), r#"["Read","Search","Edit","Command"]"#);
        assert_eq!(tools("own"), r#"["Run"]"#);
    }

    #[test]
    fn a_database_from_a_newer_version_is_left_alone() {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", LATEST + 3).unwrap();
        run(&conn).unwrap();
        assert_eq!(version(&conn), LATEST + 3);
    }

    #[test]
    fn multi_step_upgrade_preserves_legacy_rows_and_adds_all_tables() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT NOT NULL, scene_tag TEXT NOT NULL, source_app TEXT NOT NULL,
                 pinned INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
             CREATE TABLE messages (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, role TEXT NOT NULL, content TEXT NOT NULL, created_at INTEGER NOT NULL);
             CREATE TABLE usage_daily (date TEXT PRIMARY KEY, input_tokens INTEGER NOT NULL DEFAULT 0, output_tokens INTEGER NOT NULL DEFAULT 0, vision_calls INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE reminders (id TEXT PRIMARY KEY, text TEXT NOT NULL, due_at INTEGER NOT NULL, done INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL);
             CREATE TABLE life_notes (id TEXT PRIMARY KEY, content TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0, reminder_label TEXT, created_at INTEGER NOT NULL);
             CREATE TABLE routines (id TEXT PRIMARY KEY, name TEXT NOT NULL, prompt TEXT NOT NULL, start TEXT NOT NULL, repeat TEXT, next_at INTEGER, last_run_at INTEGER,
                 last_result TEXT, last_session TEXT, enabled INTEGER NOT NULL DEFAULT 1, created_at INTEGER NOT NULL);
             CREATE TABLE bots (id TEXT PRIMARY KEY, handle TEXT NOT NULL, name TEXT NOT NULL, rules TEXT NOT NULL, tier TEXT NOT NULL,
                 mode TEXT NOT NULL, builtin INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL);
             CREATE TABLE teams (id TEXT PRIMARY KEY, goal TEXT NOT NULL, lead_id TEXT NOT NULL, members TEXT NOT NULL, status TEXT NOT NULL,
                 note TEXT NOT NULL DEFAULT '', summary TEXT NOT NULL DEFAULT '', summary_session TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
             INSERT INTO sessions VALUES ('s0', '旧对话', '开发', 'Code.exe', 1, 10, 20);
             INSERT INTO usage_daily VALUES ('2026-01-01', 1200, 300, 2);
             INSERT INTO routines(id, name, prompt, start, enabled, created_at) VALUES ('r1', '晨报', '总结', '09:00', 1, 10);
             INSERT INTO bots(id, handle, name, rules, tier, mode, builtin, created_at) VALUES ('b1', 'Lead', 'Lead', '', 'deep', 'Default', 1, 10);
             INSERT INTO teams(id, goal, lead_id, members, status, created_at, updated_at) VALUES ('t1', '核心目标', 'b1', '[]', 'stopped', 10, 10);",
        )
        .unwrap();
        crate::storage::db::init_schema(&conn).unwrap();
        assert_eq!(version(&conn), LATEST);
        assert!(has_column(&conn, "usage_daily", "cached_tokens").unwrap());
        assert!(has_column(&conn, "routines", "watch_url").unwrap());
        assert!(has_column(&conn, "routines", "bot_id").unwrap());
        assert!(has_column(&conn, "teams", "project_id").unwrap());
        let saved_tokens: i64 = conn.query_row("SELECT input_tokens FROM usage_daily WHERE date = '2026-01-01'", [], |r| r.get(0)).unwrap();
        assert_eq!(saved_tokens, 1200);
        let routine_name: String = conn.query_row("SELECT name FROM routines WHERE id = 'r1'", [], |r| r.get(0)).unwrap();
        assert_eq!(routine_name, "晨报");
        for table in ["skills", "mcp_call_logs", "agent_checkpoints", "screen_scan_summaries"] {
            let exists: i64 = conn
                .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [table], |r| r.get(0))
                .unwrap();
            assert_eq!(exists, 1, "missing table {table}");
        }
        // Re-running is idempotent.
        crate::storage::db::init_schema(&conn).unwrap();
        assert_eq!(version(&conn), LATEST);
    }
}
