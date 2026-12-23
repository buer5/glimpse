//! Reusable Skill Packs: bundle a workflow prompt, recommended tools, and an output/task template
//! into a single portable unit that can be installed on the global Agent and/or individual Bots.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const SLUG_CHARS: usize = 40;
const NAME_CHARS: usize = 48;
const DESC_CHARS: usize = 240;
const PROMPT_CHARS: usize = 8000;
const TEMPLATE_CHARS: usize = 8000;
const MAX_TOOLS: usize = 24;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillPack {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub prompt: String,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub template: String,
    #[serde(default = "default_true")]
    pub installed_agent: bool,
    #[serde(default)]
    pub bot_ids: Vec<String>,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SkillPackInput {
    #[serde(default)]
    pub id: Option<String>,
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub prompt: String,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub template: String,
    #[serde(default = "default_true")]
    pub installed_agent: bool,
}

fn default_true() -> bool {
    true
}

pub fn init_schema_sql(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS skills (
            id TEXT PRIMARY KEY,
            slug TEXT NOT NULL UNIQUE COLLATE NOCASE,
            name TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            prompt TEXT NOT NULL,
            tools_json TEXT NOT NULL DEFAULT '[]',
            template TEXT NOT NULL DEFAULT '',
            installed_agent INTEGER NOT NULL DEFAULT 1,
            builtin INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS bot_skills (
            bot_id TEXT NOT NULL,
            skill_id TEXT NOT NULL,
            PRIMARY KEY (bot_id, skill_id)
        );
        CREATE INDEX IF NOT EXISTS idx_bot_skills_skill ON bot_skills(skill_id);",
    )
}

pub fn init_schema(conn: &Connection) -> Result<(), String> {
    init_schema_sql(conn).map_err(|e| format!("Failed to create skills tables: {e}"))?;
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if count == 0 {
        for (i, &(slug, name, desc, prompt, tools, template)) in BUILTIN.iter().enumerate() {
            let tools_json = serde_json::to_string(tools).unwrap_or_else(|_| "[]".into());
            conn.execute(
                "INSERT OR IGNORE INTO skills
                 (id, slug, name, description, prompt, tools_json, template, installed_agent, builtin, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, 1, ?8, ?8)",
                params![Uuid::new_v4().to_string(), slug, name, desc, prompt, tools_json, template, i as i64 + 1],
            )
            .map_err(|e| format!("Failed to seed skill {slug}: {e}"))?;
        }
    }
    Ok(())
}

const BUILTIN: [(&str, &str, &str, &str, &[&str], &str); 4] = [
    (
        "code-review",
        "代码审查流程",
        "核对改动 diff、边界条件、并发风险与验证覆盖，输出分级审查报告。",
        "收到代码审查任务时：\n1. 先读取实际修改的文件与 git diff，不凭猜测评价。\n2. 按严重级别逐条核查正确性、边界条件、错误处理、性能与安全隐患，每条给出精确文件路径和行号。\n3. 核对改动是否附带了对应测试与验证输出；若没有问题，明确给出「通过」结论。",
        &["Read", "Search", "Glob", "Command"],
        "## 审查结论\n- 状态：通过 / 需修改\n\n## 阻塞问题\n- [文件路径:行号] 问题描述与修复建议\n\n## 建议优化\n- ...\n\n## 验证核对\n- 已确认的测试与构建结果",
    ),
    (
        "weekly-report",
        "周报汇总",
        "汇总本周完成事项、关键进展、风险阻塞与下周计划，适合直接发送团队同步。",
        "整理周报时：\n1. 先收集本周代码提交、已完成待办或项目进展。\n2. 按「核心产出」「进行中与风险」「下周重点」三部分提炼，每条控制在 1-2 行并给出可量化结果。\n3. 避免流水账，把最关键的业务/工程里程碑放在最前面。",
        &["Read", "Search", "Command"],
        "## 本周核心产出\n- **事项一**：结果与影响\n\n## 进行中与风险\n- **事项二**：当前进度 / 卡点\n\n## 下周计划\n1. ...\n2. ...",
    ),
    (
        "bug-triage",
        "根因排查与修复",
        "先复现并定位根因，做最小手术式修复并补齐回归测试，防止反复微调。",
        "排查与修复缺陷时：\n1. 先复现问题并读取完整错误栈与相关调用链，锁定真正根因后再改代码。\n2. 同一思路连续失败两次立即停下来重新审视假设。\n3. 仅做与根因直接相关的最小改动，补齐针对该边界的单元测试并实跑验证通过。",
        &["Read", "Search", "Edit", "Command"],
        "## 故障现象\n- 复现步骤与报错原文\n\n## 根因分析\n- 定位到的文件、函数与触发条件\n\n## 修复方案与验证\n- 修改清单与回归测试输出",
    ),
    (
        "research-brief",
        "深度调研简报",
        "对比多个方案或开源项目，附上可靠来源、优缺点矩阵与推荐落地方案。",
        "执行技术或产品调研时：\n1. 优先核对官方一手文档、仓库源码或最新网页事实，关键数据必须附来源链接。\n2. 用统一维度（能力、维护度、集成成本、限制）横向对比至少 2-3 个候选方案。\n3. 结尾给出明确的首选推荐与第一步落地动作。",
        &["WebSearch", "WebFetch", "Browser"],
        "## 调研结论（一句话）\n- 推荐方案：...\n\n## 方案对比\n| 维度 | 方案 A | 方案 B |\n| --- | --- | --- |\n| 优势 | | |\n| 局限 | | |\n\n## 参考来源\n- [标题](URL)",
    ),
];

fn clean_slug(raw: &str) -> Result<String, String> {
    let mut out = String::new();
    for c in raw.trim().to_ascii_lowercase().chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else if c.is_whitespace() && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_matches(['-', '_']).chars().take(SLUG_CHARS).collect::<String>();
    if out.is_empty() {
        return Err("技能标识（slug）只能包含英文字母、数字、短横线或下划线".into());
    }
    Ok(out)
}

fn clean_tools(tools: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for t in tools {
        let trimmed = t.trim();
        if trimmed.is_empty() || out.len() >= MAX_TOOLS {
            continue;
        }
        if !out.iter().any(|existing: &String| existing.eq_ignore_ascii_case(trimmed)) {
            out.push(trimmed.chars().take(64).collect());
        }
    }
    out
}

const COLUMNS: &str = "id, slug, name, description, prompt, tools_json, template, installed_agent, builtin, created_at, updated_at";

fn read_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SkillPack> {
    let tools_json: String = r.get(5)?;
    let tools: Vec<String> = serde_json::from_str(&tools_json).unwrap_or_default();
    Ok(SkillPack {
        id: r.get(0)?,
        slug: r.get(1)?,
        name: r.get(2)?,
        description: r.get(3)?,
        prompt: r.get(4)?,
        tools,
        template: r.get(6)?,
        installed_agent: r.get::<_, i64>(7)? != 0,
        bot_ids: Vec::new(),
        builtin: r.get::<_, i64>(8)? != 0,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
    })
}

fn attach_bot_ids(conn: &Connection, skills: &mut [SkillPack]) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT bot_id, skill_id FROM bot_skills ORDER BY bot_id")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?;
    let mut map: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for row in rows {
        let (bot_id, skill_id) = row.map_err(|e| e.to_string())?;
        map.entry(skill_id).or_default().push(bot_id);
    }
    for s in skills.iter_mut() {
        if let Some(ids) = map.remove(&s.id) {
            s.bot_ids = ids;
        }
    }
    Ok(())
}

pub fn list(conn: &Connection) -> Result<Vec<SkillPack>, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT {COLUMNS} FROM skills ORDER BY builtin DESC, updated_at DESC, name ASC"))
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], read_row).map_err(|e| e.to_string())?;
    let mut skills: Vec<SkillPack> = rows
        .collect::<Result<_, _>>()
        .map_err(|e| format!("读取技能包失败：{e}"))?;
    attach_bot_ids(conn, &mut skills)?;
    Ok(skills)
}

pub fn get(conn: &Connection, id: &str) -> Result<SkillPack, String> {
    let mut skill = conn
        .query_row(&format!("SELECT {COLUMNS} FROM skills WHERE id = ?1"), [id], read_row)
        .optional()
        .map_err(|e| format!("读取技能包失败：{e}"))?
        .ok_or_else(|| "这个技能包不存在".to_string())?;
    attach_bot_ids(conn, std::slice::from_mut(&mut skill))?;
    Ok(skill)
}

pub fn find_by_slug(conn: &Connection, slug: &str) -> Result<Option<SkillPack>, String> {
    let Some(mut skill) = conn
        .query_row(&format!("SELECT {COLUMNS} FROM skills WHERE slug = ?1"), [slug.trim()], read_row)
        .optional()
        .map_err(|e| format!("读取技能包失败：{e}"))?
    else {
        return Ok(None);
    };
    attach_bot_ids(conn, std::slice::from_mut(&mut skill))?;
    Ok(Some(skill))
}

pub fn save(conn: &Connection, input: &SkillPackInput, now: i64) -> Result<SkillPack, String> {
    let slug = clean_slug(&input.slug)?;
    let name: String = input.name.trim().chars().take(NAME_CHARS).collect();
    if name.is_empty() {
        return Err("请填写技能名称".into());
    }
    let description: String = input.description.trim().chars().take(DESC_CHARS).collect();
    let prompt: String = input.prompt.trim().chars().take(PROMPT_CHARS).collect();
    if prompt.is_empty() {
        return Err("请填写技能流程提示词".into());
    }
    let tools = clean_tools(&input.tools);
    let tools_json = serde_json::to_string(&tools).map_err(|e| e.to_string())?;
    let template: String = input.template.trim().chars().take(TEMPLATE_CHARS).collect();

    let id = input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    if let Some(other) = find_by_slug(conn, &slug)? {
        if other.id != id {
            return Err(format!("已存在相同标识的技能包：{slug}"));
        }
    }

    conn.execute(
        "INSERT INTO skills
         (id, slug, name, description, prompt, tools_json, template, installed_agent, builtin, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?9)
         ON CONFLICT(id) DO UPDATE SET
            slug = excluded.slug,
            name = excluded.name,
            description = excluded.description,
            prompt = excluded.prompt,
            tools_json = excluded.tools_json,
            template = excluded.template,
            installed_agent = excluded.installed_agent,
            updated_at = excluded.updated_at",
        params![id, slug, name, description, prompt, tools_json, template, input.installed_agent as i64, now],
    )
    .map_err(|e| format!("保存技能包失败：{e}"))?;

    get(conn, &id)
}

pub fn delete(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM bot_skills WHERE skill_id = ?1", [id])
        .map_err(|e| format!("清理技能绑定失败：{e}"))?;
    conn.execute("DELETE FROM skills WHERE id = ?1", [id])
        .map_err(|e| format!("删除技能包失败：{e}"))?;
    Ok(())
}

pub fn set_agent_installed(conn: &Connection, id: &str, installed: bool, now: i64) -> Result<SkillPack, String> {
    let changed = conn
        .execute(
            "UPDATE skills SET installed_agent = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, installed as i64, now],
        )
        .map_err(|e| format!("更新技能安装状态失败：{e}"))?;
    if changed == 0 {
        return Err("这个技能包不存在".into());
    }
    get(conn, id)
}

pub fn set_bot_installed(conn: &Connection, bot_id: &str, skill_id: &str, installed: bool) -> Result<(), String> {
    if installed {
        conn.execute(
            "INSERT OR IGNORE INTO bot_skills(bot_id, skill_id) VALUES (?1, ?2)",
            params![bot_id, skill_id],
        )
        .map_err(|e| format!("为 Bot 安装技能失败：{e}"))?;
    } else {
        conn.execute(
            "DELETE FROM bot_skills WHERE bot_id = ?1 AND skill_id = ?2",
            params![bot_id, skill_id],
        )
        .map_err(|e| format!("从 Bot 卸载技能失败：{e}"))?;
    }
    Ok(())
}

pub fn set_bot_skills(conn: &Connection, bot_id: &str, skill_ids: &[String]) -> Result<(), String> {
    conn.execute("DELETE FROM bot_skills WHERE bot_id = ?1", [bot_id])
        .map_err(|e| format!("更新 Bot 技能失败：{e}"))?;
    for sid in skill_ids {
        let trimmed = sid.trim();
        if !trimmed.is_empty() {
            conn.execute(
                "INSERT OR IGNORE INTO bot_skills(bot_id, skill_id) VALUES (?1, ?2)",
                params![bot_id, trimmed],
            )
            .map_err(|e| format!("绑定 Bot 技能失败：{e}"))?;
        }
    }
    Ok(())
}

pub fn cleanup_for_bot(conn: &Connection, bot_id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM bot_skills WHERE bot_id = ?1", [bot_id])
        .map_err(|e| format!("清理 Bot 技能绑定失败：{e}"))?;
    Ok(())
}

pub fn list_for_agent(conn: &Connection) -> Result<Vec<SkillPack>, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT {COLUMNS} FROM skills WHERE installed_agent = 1 ORDER BY builtin DESC, name ASC"))
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], read_row).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取 Agent 技能失败：{e}"))
}

pub fn list_for_bot(conn: &Connection, bot_id: &str) -> Result<Vec<SkillPack>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT s.id, s.slug, s.name, s.description, s.prompt, s.tools_json, s.template, s.installed_agent, s.builtin, s.created_at, s.updated_at
             FROM skills s
             INNER JOIN bot_skills bs ON bs.skill_id = s.id
             WHERE bs.bot_id = ?1
             ORDER BY s.name ASC"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([bot_id], read_row).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| format!("读取 Bot 技能失败：{e}"))
}

pub fn slugs_for_bot(conn: &Connection, bot_id: &str) -> Result<Vec<String>, String> {
    Ok(list_for_bot(conn, bot_id)?.into_iter().map(|s| s.slug).collect())
}

/// Formats installed skill packs into a clean, cache-friendly prompt block.
pub fn format_prompt_block(skills: &[SkillPack], scope_note: &str) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let mut out = format!("<skill_packs scope=\"{scope_note}\">\n");
    out.push_str("以下是已安装的技能包；任务与某个技能包相符时，直接按其流程、推荐工具和输出模板执行：\n");
    for s in skills {
        out.push_str(&format!("\n### {} (`{}`)", s.name, s.slug));
        if !s.description.is_empty() {
            out.push_str(&format!(" — {}", s.description));
        }
        out.push('\n');
        if !s.tools.is_empty() {
            out.push_str(&format!("- 推荐工具：{}\n", s.tools.join(", ")));
        }
        out.push_str(&format!("- 流程提示词：\n{}\n", s.prompt.trim()));
        if !s.template.trim().is_empty() {
            out.push_str(&format!("- 输出模板：\n```markdown\n{}\n```\n", s.template.trim()));
        }
    }
    out.push_str("</skill_packs>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        conn
    }

    #[test]
    fn seeds_builtins_and_roundtrips_agent_and_bot_bindings() {
        let conn = mem_db();
        let initial = list(&conn).unwrap();
        assert_eq!(initial.len(), 4);
        assert!(initial.iter().all(|s| s.installed_agent));

        let created = save(
            &conn,
            &SkillPackInput {
                id: None,
                slug: "Release Check".into(),
                name: "发版前核对".into(),
                description: "核对版本号、测试与安装包".into(),
                prompt: "1. 跑测试 2. 检查 CHANGELOG".into(),
                tools: vec!["Read".into(), "Run".into(), "read".into()],
                template: "- [ ] 测试通过".into(),
                installed_agent: false,
            },
            100,
        )
        .unwrap();
        assert_eq!(created.slug, "release-check");
        assert_eq!(created.tools, vec!["Read", "Run"]);
        assert!(!created.installed_agent);

        set_bot_installed(&conn, "bot-1", &created.id, true).unwrap();
        let bot_skills = list_for_bot(&conn, "bot-1").unwrap();
        assert_eq!(bot_skills.len(), 1);
        assert_eq!(bot_skills[0].slug, "release-check");

        let agent_skills = list_for_agent(&conn).unwrap();
        assert!(!agent_skills.iter().any(|s| s.id == created.id));

        set_agent_installed(&conn, &created.id, true, 101).unwrap();
        let updated = get(&conn, &created.id).unwrap();
        assert!(updated.installed_agent);
        assert_eq!(updated.bot_ids, vec!["bot-1"]);

        cleanup_for_bot(&conn, "bot-1").unwrap();
        assert!(list_for_bot(&conn, "bot-1").unwrap().is_empty());

        delete(&conn, &created.id).unwrap();
        assert!(find_by_slug(&conn, "release-check").unwrap().is_none());
    }

    #[test]
    fn formats_prompt_block_with_tools_and_template() {
        let conn = mem_db();
        let skills = list_for_agent(&conn).unwrap();
        let block = format_prompt_block(&skills[..1], "agent");
        assert!(block.contains("<skill_packs scope=\"agent\">"));
        assert!(block.contains("推荐工具："));
        assert!(block.contains("输出模板："));
    }
}
