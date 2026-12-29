use crate::llm::prompts::{build_system_prompt, chat_memory_prompt, desktop_memory_digest_prompt, PRIVACY_SENTINEL};
use crate::llm::provider::{stream_completion, ChatMessageInput, ImageInput};
use crate::llm::quota::record_usage;
use crate::llm::vision_fallback::screen_completion;
use crate::state::{derive_visual_state, emit_state, set_unread_session, AppState, VisualState};
use crate::storage::history::{create_session_with_message, get_session_messages, ORIGIN_USER};
use crate::storage::memory::{list_memories, upsert_memory, UpsertMemoryInput};
use crate::win::capture::{capture_on_demand, CaptureOutcome};
use crate::win::crypto::decrypt_secret;
use chrono::Utc;
use tauri::{AppHandle, Manager};

/// Waits as many minutes as the setting says by then, so that a shorter one counts at once; 0 waits until there is one.
pub async fn wait_minutes(app: &AppHandle, setting: fn(&crate::storage::config::AppConfig) -> u32) {
    let started = std::time::Instant::now();
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
        let minutes = setting(&app.state::<AppState>().runtime.lock().unwrap().config);
        if minutes > 0 && started.elapsed().as_secs() >= u64::from(minutes) * 60 {
            return;
        }
    }
}

const MEMORY_CATEGORIES: [&str; 3] = ["习惯", "进行中项目", "偏好"];

pub fn parse_auto_memory_lines(text: &str) -> Vec<(String, String, String)> {
    let trimmed = text.trim();
    if trimmed.contains("[[NONE]]") {
        return Vec::new();
    }
    let mut out = Vec::new();
    for line in trimmed.lines() {
        if let Some(rest) = line.trim().strip_prefix("MEMORY:") {
            let parts: Vec<&str> = rest.splitn(3, '|').collect();
            if parts.len() == 3 {
                let cat = parts[0].trim().to_string();
                let scene = parts[1].trim().to_string();
                let content = parts[2].trim().to_string();
                // Model output: only the notebook's own categories get in.
                if MEMORY_CATEGORIES.contains(&cat.as_str()) && !content.is_empty() {
                    out.push((cat, if scene.is_empty() { "通用".into() } else { scene }, content));
                }
            }
        }
    }
    out
}

fn memory_tokens(text: &str) -> std::collections::HashSet<String> {
    let mut tokens = std::collections::HashSet::new();
    let lower = text.trim().to_lowercase();
    let mut ascii_buf = String::new();
    let mut cjk_buf: Vec<char> = Vec::new();

    let flush_ascii = |buf: &mut String, out: &mut std::collections::HashSet<String>| {
        if buf.len() >= 2 {
            out.insert(std::mem::take(buf));
        } else {
            buf.clear();
        }
    };
    let flush_cjk = |buf: &mut Vec<char>, out: &mut std::collections::HashSet<String>| {
        if buf.len() == 1 {
            out.insert(buf[0].to_string());
        } else {
            for pair in buf.windows(2) {
                out.insert(pair.iter().collect());
            }
        }
        buf.clear();
    };

    for ch in lower.chars() {
        if ch.is_ascii_alphanumeric() {
            flush_cjk(&mut cjk_buf, &mut tokens);
            ascii_buf.push(ch);
        } else if !ch.is_ascii() && !ch.is_whitespace() && !ch.is_ascii_punctuation() {
            flush_ascii(&mut ascii_buf, &mut tokens);
            cjk_buf.push(ch);
        } else {
            flush_ascii(&mut ascii_buf, &mut tokens);
            flush_cjk(&mut cjk_buf, &mut tokens);
        }
    }
    flush_ascii(&mut ascii_buf, &mut tokens);
    flush_cjk(&mut cjk_buf, &mut tokens);
    tokens
}

fn is_near_duplicate_memory(a: &str, b: &str) -> bool {
    let na = a.trim().to_lowercase();
    let nb = b.trim().to_lowercase();
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if na == nb {
        return true;
    }

    let (shorter, longer) = if na.chars().count() <= nb.chars().count() {
        (&na, &nb)
    } else {
        (&nb, &na)
    };
    let short_len = shorter.chars().count();
    let long_len = longer.chars().count();
    if short_len >= 8 && longer.contains(shorter) && (short_len as f64 / long_len as f64) >= 0.70 {
        return true;
    }

    let ta = memory_tokens(&na);
    let tb = memory_tokens(&nb);
    if ta.is_empty() || tb.is_empty() {
        return false;
    }
    let inter = ta.intersection(&tb).count();
    let union = ta.len() + tb.len() - inter;
    union > 0 && (inter as f64 / union as f64) >= 0.72
}

/// Stores model-distilled memories as `source = "auto"`, skipping facts already in the notebook,
/// and records a matching item in `life_auto_care` so the user can review or undo it.
fn save_auto_memories(conn: &rusqlite::Connection, lines: Vec<(String, String, String)>) -> usize {
    let mut seen: Vec<String> = list_memories(conn, None)
        .unwrap_or_default()
        .into_iter()
        .map(|m| m.content)
        .collect();
    let mut added = 0;
    for (category, scene, content) in lines {
        if seen.iter().any(|old| is_near_duplicate_memory(old, &content)) {
            continue;
        }
        if let Ok(item) = upsert_memory(
            conn,
            UpsertMemoryInput {
                id: None,
                category: category.clone(),
                scene,
                content: content.clone(),
            },
        ) {
            seen.push(content.clone());
            let _ = conn.execute(
                "UPDATE memories SET source = 'auto' WHERE id = ?1",
                rusqlite::params![item.id],
            );
            let title = format!("记下了你的{category}");
            let _ = crate::storage::life::add_auto_care(
                conn,
                crate::storage::life::NewAutoCare {
                    kind: "memory",
                    title: &title,
                    detail: Some(&content),
                    workspace_path: None,
                    source_path: None,
                    preview: None,
                    apply_task: None,
                    ref_id: Some(&item.id),
                },
            );
            added += 1;
        }
    }
    added
}

/// The notebook as a bullet list, so the distiller can skip facts it already holds.
fn existing_memories_text(conn: &rusqlite::Connection) -> String {
    let lines: Vec<String> = list_memories(conn, None)
        .unwrap_or_default()
        .iter()
        .take(60)
        .map(|m| format!("- [{} / {}] {}", m.category, m.scene, m.content))
        .collect();
    if lines.is_empty() { "（暂无）".to_string() } else { lines.join("\n") }
}

/// Distills durable facts (ongoing projects, tools, recurring topics) from a text-only
/// window trail. No screenshot is sent; blacklisted windows never reach the trail.
pub fn spawn_desktop_memory_digest(app: AppHandle, trail: String) {
    let st = app.state::<AppState>();
    // The runtime lock is released before the db lock is taken: other paths hold db and then
    // take runtime, so holding both in the opposite order can deadlock the app.
    let cfg = st.runtime.lock().unwrap().config.clone();
    let model = cfg.light_model.clone();
    let Some(enc) = cfg.api_key_encrypted.as_deref().filter(|s| !s.is_empty()) else {
        return;
    };
    let Ok(api_key) = decrypt_secret(enc) else {
        return;
    };
    let existing = existing_memories_text(&st.db.lock().unwrap());

    let content = format!("记忆本里已有的条目：\n{existing}\n\n最近的桌面窗口轨迹：\n{trail}");
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        let st = app_clone.state::<AppState>();
        let msg = ChatMessageInput {
            role: "user".to_string(),
            content,
            image: None,
        };
        let Ok((res, usage)) = stream_completion(
            &st.http_client,
            cfg.provider,
            &cfg.base_url,
            &api_key,
            &model,
            &desktop_memory_digest_prompt(),
            &[msg],
            |_| {},
        )
        .await
        else {
            return;
        };
        let added = {
            let conn = st.db.lock().unwrap();
            let _ = record_usage(&conn, &usage, false, crate::storage::ledger::Origin { source: crate::storage::ledger::source::UPKEEP, session_id: None });
            save_auto_memories(&conn, parse_auto_memory_lines(&res))
        };
        if added > 0 {
            let _ = crate::events::life_updated(&app_clone);
        }
    });
}

/// Dispatches a deep-tier background analysis task. The finished result is parked as the unread
/// session: the conversation the user is in stays put, the panel shows a banner, and a closed
/// panel gets the subtle `UnreadResult` pulse + soft chime (no intrusive popup).
pub fn spawn_async_deep_task(
    app: AppHandle,
    prompt: String,
    attach_screen: bool,
) -> Result<String, String> {
    let st = app.state::<AppState>();
    let (cfg, model, api_key) = {
        let rt = st.runtime.lock().unwrap();
        let cfg = rt.config.clone();
        let model = cfg.deep_model.clone();
        let enc = cfg
            .api_key_encrypted
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "尚未配置 API Key，请先在「设置」中填写".to_string())?;
        let key = decrypt_secret(enc)?;
        (cfg, model, key)
    };

    let mut attached_frame = if attach_screen {
        match capture_on_demand(&cfg.blacklist_processes, &cfg.blacklist_keywords)? {
            CaptureOutcome::PrivacyBlocked(reason) => return Err(reason),
            CaptureOutcome::Captured(f) => Some(f),
        }
    } else {
        None
    };

    let memories = {
        let conn = st.db.lock().unwrap();
        list_memories(&conn, None).unwrap_or_default()
    };

    let scene_tag = attached_frame
        .as_ref()
        .map(|f| f.scene_tag.clone())
        .unwrap_or_else(|| "杂活".to_string());
    let source_app = attached_frame
        .as_ref()
        .map(|f| f.app_name.clone())
        .unwrap_or_else(|| "Glimpse".to_string());

    let msg = ChatMessageInput {
        role: "user".to_string(),
        content: prompt.clone(),
        image: attached_frame.as_ref().map(|f| ImageInput {
            mime_type: "image/jpeg".to_string(),
            base64_data: f.jpeg_base64.clone(),
        }),
    };
    let has_vision = attached_frame.is_some();
    let screen_hwnd = attached_frame.as_ref().map(|f| f.hwnd);
    if let Some(ref mut f) = attached_frame {
        f.burn();
    }

    let asked_at = std::time::Instant::now();
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        let st = app_clone.state::<AppState>();
        let sys_prompt = build_system_prompt(&scene_tag, &memories, false);
        let res = match screen_hwnd {
            Some(hwnd) => {
                screen_completion(&st, &cfg, &api_key, &model, &sys_prompt, vec![msg], hwnd, true, None, |_| {})
                    .await
            }
            None => {
                stream_completion(
                    &st.http_client,
                    cfg.provider,
                    &cfg.base_url,
                    &api_key,
                    &model,
                    &sys_prompt,
                    &[msg],
                    |_| {},
                )
                .await
            }
        };
        let Ok((full_text, usage)) = res else {
            return;
        };

        if full_text.contains(PRIVACY_SENTINEL) {
            return;
        }

        let title: String = prompt.chars().take(26).collect();
        let session_id = {
            let conn = st.db.lock().unwrap();
            let sid = create_session_with_message(
                &conn,
                if title.is_empty() { "后台深度分析" } else { &title },
                &scene_tag,
                &source_app,
                ORIGIN_USER,
                "assistant",
                full_text.trim(),
                Utc::now().timestamp(),
            )
            .ok();
            let _ = record_usage(&conn, &usage, has_vision, crate::storage::ledger::Origin { source: crate::storage::ledger::source::CHAT, session_id: None });
            sid
        };

        {
            let mut rt = st.runtime.lock().unwrap();
            if let Some(sid) = session_id.clone() {
                set_unread_session(&mut rt, sid, if title.is_empty() { "后台深度分析" } else { &title });
            }
            if rt.panel_open {
                rt.visual_state = derive_visual_state(rt.config.mode, rt.temp_privacy_until);
            } else {
                rt.visual_state = VisualState::UnreadResult;
                rt.unread_async_count += 1;
            }
        }
        if let Some(sid) = &session_id {
            crate::engine::notify::answered(&app_clone, crate::engine::notify::Topic::Agent, sid, true, None, asked_at.elapsed());
        }
        emit_state(&app_clone);
    });

    Ok("后台深度任务已派发".to_string())
}

/// Quietly distills a durable user habit or ongoing project into `memories` (`source = "auto"`).
pub fn spawn_auto_memory_extract(app: AppHandle, session_id: String) {
    let st = app.state::<AppState>();
    // Runtime is released before db is taken (see spawn_desktop_memory_digest).
    let cfg = st.runtime.lock().unwrap().config.clone();
    if !cfg.auto_memory_extract {
        return;
    }
    let model = cfg.light_model.clone();
    let Some(enc) = cfg.api_key_encrypted.as_deref().filter(|s| !s.is_empty()) else {
        return;
    };
    let Ok(api_key) = decrypt_secret(enc) else {
        return;
    };
    let content = {
        let conn = st.db.lock().unwrap();
        // The memory book is read by everyone.
        if crate::storage::team::knows_private(&conn, &session_id).unwrap_or(true) {
            return;
        }
        let Ok(msgs) = get_session_messages(&conn, &session_id) else {
            return;
        };
        // Every fourth user turn: often enough to catch what people say about themselves while
        // adding little to the cost of chatting. Tool output and summaries are noise here.
        let turns: Vec<_> = msgs.iter().filter(|m| m.role == "user" || m.role == "assistant").collect();
        let user_turns = turns.iter().filter(|m| m.role == "user").count();
        if user_turns < 4 || user_turns % 4 != 0 {
            return;
        }
        let transcript = turns[turns.len().saturating_sub(8)..]
            .iter()
            .map(|m| {
                let who = if m.role == "user" { "用户" } else { "Glimpse" };
                let text = crate::engine::agent_tools::parse_tool_blocks(&m.content).0;
                format!("{who}：{}", text.chars().take(500).collect::<String>())
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!("记忆本里已有的条目：\n{}\n\n最近的对话：\n{transcript}", existing_memories_text(&conn))
    };

    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        let st = app_clone.state::<AppState>();
        let sys = chat_memory_prompt();
        let msg = ChatMessageInput {
            role: "user".to_string(),
            content,
            image: None,
        };
        let Ok((res, usage)) = stream_completion(
            &st.http_client,
            cfg.provider,
            &cfg.base_url,
            &api_key,
            &model,
            &sys,
            &[msg],
            |_| {},
        )
        .await
        else {
            return;
        };

        let added = {
            let conn = st.db.lock().unwrap();
            let _ = record_usage(&conn, &usage, false, crate::storage::ledger::Origin { source: crate::storage::ledger::source::UPKEEP, session_id: Some(&session_id) });
            let lines = parse_auto_memory_lines(&res);
            // A conversation in a project adds to the project's memory, not the personal one.
            match crate::storage::projects::of_session(&conn, &session_id) {
                Ok(Some(project)) => {
                    let now = chrono::Utc::now().timestamp();
                    lines.iter().filter(|(_, _, content)| matches!(crate::storage::projects::remember(&conn, &project.id, content, now), Ok(Some(_)))).count()
                }
                _ => save_auto_memories(&conn, lines),
            }
        };
        if added > 0 {
            let _ = crate::events::life_updated(&app_clone);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_auto_memory_line_and_ignores_none() {
        assert!(parse_auto_memory_lines("[[NONE]]").is_empty());
        let parsed = parse_auto_memory_lines(
            "MEMORY:进行中项目|开发|正在构建 Glimpse Windows AI 伴侣\nMEMORY:习惯||常用 VS Code 写 Rust",
        );
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].0, "进行中项目");
        assert_eq!(parsed[0].1, "开发");
        assert!(parsed[0].2.contains("Glimpse"));
        assert_eq!(parsed[1].1, "通用");
        assert!(parse_auto_memory_lines("MEMORY:性格|杂活|比较急躁").is_empty());
    }

    #[test]
    fn dedups_near_duplicate_memories() {
        assert!(is_near_duplicate_memory(
            "正在使用 Rust 和 Tauri 开发 Glimpse 桌面伴侣",
            "正在使用 Rust 和 Tauri 开发 Glimpse 桌面伴侣项目",
        ));
        assert!(is_near_duplicate_memory(
            "习惯用 pnpm 进行前端构建",
            "习惯用 pnpm 进行前端构建和检查",
        ));
        assert!(!is_near_duplicate_memory(
            "正在使用 Rust 和 Tauri 开发 Glimpse 桌面伴侣",
            "偏好深色主题与低打扰通知",
        ));
    }
}
