//! Pure text post-processing, local command routing, approval intent detection,
//! and sentence boundary splitting for Glimpse 1.8.0 voice pipeline.

use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalVoiceCmd {
    PrivacyClosed,
    ResumeScan,
    PauseWake,
    Focus(u32),
    ClearFocus,
    OpenPanel,
    ClosePanel,
    NewChat,
    StopTts,
    ManualScan,
    SwitchTier(crate::storage::config::ModelTier),
    ToggleDuplex(bool),
    OpenTranscript,
    ReadBrief,
    AddNote(String),
    AddReminder { when: String, text: String },
}

impl LocalVoiceCmd {
    pub fn receipt(&self) -> String {
        match self {
            Self::PrivacyClosed => "已切换为彻底闭眼隐私模式".to_string(),
            Self::ResumeScan => "已恢复正常屏幕扫描模式".to_string(),
            Self::PauseWake => "已暂停语音唤醒监听".to_string(),
            Self::Focus(m) => format!("已开启 {m} 分钟专注计时"),
            Self::ClearFocus => "已结束当前专注计时".to_string(),
            Self::OpenPanel => "已展开 Glimpse 主面板".to_string(),
            Self::ClosePanel => "已收起主面板".to_string(),
            Self::NewChat => "已新建空白对话".to_string(),
            Self::StopTts => "已停止朗读".to_string(),
            Self::ManualScan => "已触发单次屏幕扫描".to_string(),
            Self::SwitchTier(crate::storage::config::ModelTier::Deep) => "已切换到深度档模型".to_string(),
            Self::SwitchTier(crate::storage::config::ModelTier::Light) => "已切换到轻量档模型".to_string(),
            Self::ToggleDuplex(true) => "已进入自由语音对讲".to_string(),
            Self::ToggleDuplex(false) => "已结束自由语音对讲".to_string(),
            Self::OpenTranscript => "已打开实时转录".to_string(),
            Self::ReadBrief => "正在准备今天的晨报".to_string(),
            Self::AddNote(content) => format!("已记入随手记：{content}"),
            Self::AddReminder { when, text } => format!("已设好提醒（{when}）：{text}"),
        }
    }
}

pub fn parse_local_voice_command(text: &str) -> Option<LocalVoiceCmd> {
    let t = text.trim().trim_end_matches(|c: char| "。！？.!?".contains(c)).trim();
    if t.is_empty() {
        return None;
    }

    static RE_PRIVACY: OnceLock<Regex> = OnceLock::new();
    static RE_PAUSE: OnceLock<Regex> = OnceLock::new();
    static RE_FOCUS: OnceLock<Regex> = OnceLock::new();
    static RE_OPEN_PANEL: OnceLock<Regex> = OnceLock::new();
    static RE_NEW_CHAT: OnceLock<Regex> = OnceLock::new();
    static RE_STOP_TTS: OnceLock<Regex> = OnceLock::new();
    static RE_SCAN: OnceLock<Regex> = OnceLock::new();
    static RE_DUPLEX_ON: OnceLock<Regex> = OnceLock::new();
    static RE_DUPLEX_OFF: OnceLock<Regex> = OnceLock::new();
    static RE_TRANSCRIPT: OnceLock<Regex> = OnceLock::new();

    let re_privacy = RE_PRIVACY.get_or_init(|| Regex::new(r"^(?:彻底)?闭眼|隐私模式|进入隐私").unwrap());
    if re_privacy.is_match(t) && t.chars().count() <= 14 {
        return Some(LocalVoiceCmd::PrivacyClosed);
    }

    static RE_RESUME_SCAN: OnceLock<Regex> = OnceLock::new();
    let re_resume_scan = RE_RESUME_SCAN
        .get_or_init(|| Regex::new(r"^(?:睁眼|恢复扫描|退出隐私|正常模式|开启扫描)$").unwrap());
    if re_resume_scan.is_match(t) {
        return Some(LocalVoiceCmd::ResumeScan);
    }

    static RE_TIER_DEEP: OnceLock<Regex> = OnceLock::new();
    let re_tier_deep = RE_TIER_DEEP
        .get_or_init(|| Regex::new(r"^(?:切到?|切换(?:到|为)?)?深度(?:档|模式)$").unwrap());
    if re_tier_deep.is_match(t) {
        return Some(LocalVoiceCmd::SwitchTier(crate::storage::config::ModelTier::Deep));
    }

    static RE_TIER_LIGHT: OnceLock<Regex> = OnceLock::new();
    let re_tier_light = RE_TIER_LIGHT
        .get_or_init(|| Regex::new(r"^(?:切到?|切换(?:到|为)?)?轻[量度](?:档|模式)$").unwrap());
    if re_tier_light.is_match(t) {
        return Some(LocalVoiceCmd::SwitchTier(crate::storage::config::ModelTier::Light));
    }

    let re_pause = RE_PAUSE.get_or_init(|| Regex::new(r"^(?:暂停唤醒|别听我|闭嘴|安静一下)$").unwrap());
    if re_pause.is_match(t) {
        return Some(LocalVoiceCmd::PauseWake);
    }

    static RE_CLEAR_FOCUS: OnceLock<Regex> = OnceLock::new();
    let re_clear_focus = RE_CLEAR_FOCUS
        .get_or_init(|| Regex::new(r"^(?:结束|取消|停止)专注(?:计时)?$").unwrap());
    if re_clear_focus.is_match(t) {
        return Some(LocalVoiceCmd::ClearFocus);
    }

    let re_focus = RE_FOCUS.get_or_init(|| Regex::new(r"^(?:开启?|开始)?专注\s*(\d+)?\s*(?:分钟|min)?$").unwrap());
    if let Some(caps) = re_focus.captures(t) {
        if t.chars().count() <= 16 {
            let mins = caps
                .get(1)
                .and_then(|m| m.as_str().parse::<u32>().ok())
                .unwrap_or(25)
                .clamp(1, 180);
            return Some(LocalVoiceCmd::Focus(mins));
        }
    }

    let re_open_panel = RE_OPEN_PANEL.get_or_init(|| Regex::new(r"^(?:打开|展开)主?面板|回到对话$").unwrap());
    if re_open_panel.is_match(t) {
        return Some(LocalVoiceCmd::OpenPanel);
    }

    static RE_CLOSE_PANEL: OnceLock<Regex> = OnceLock::new();
    let re_close_panel = RE_CLOSE_PANEL
        .get_or_init(|| Regex::new(r"^(?:关闭|收起|隐藏)主?面板$").unwrap());
    if re_close_panel.is_match(t) {
        return Some(LocalVoiceCmd::ClosePanel);
    }

    let re_new_chat = RE_NEW_CHAT.get_or_init(|| Regex::new(r"^(?:新建|开始)新?对话$").unwrap());
    if re_new_chat.is_match(t) {
        return Some(LocalVoiceCmd::NewChat);
    }

    let re_stop_tts = RE_STOP_TTS.get_or_init(|| Regex::new(r"^(?:别念了|停止朗读|闭麦|停)$").unwrap());
    if re_stop_tts.is_match(t) {
        return Some(LocalVoiceCmd::StopTts);
    }

    let re_scan = RE_SCAN.get_or_init(|| Regex::new(r"^(?:扫屏|截屏扫描|扫描屏幕)$").unwrap());
    if re_scan.is_match(t) {
        return Some(LocalVoiceCmd::ManualScan);
    }

    let re_duplex_on = RE_DUPLEX_ON.get_or_init(|| Regex::new(r"^(?:进入|开启)?(?:自由对讲|连续通话)$").unwrap());
    if re_duplex_on.is_match(t) {
        return Some(LocalVoiceCmd::ToggleDuplex(true));
    }

    let re_duplex_off = RE_DUPLEX_OFF.get_or_init(|| Regex::new(r"^(?:挂断|结束对讲|退出对讲|结束通话)$").unwrap());
    if re_duplex_off.is_match(t) {
        return Some(LocalVoiceCmd::ToggleDuplex(false));
    }

    let re_transcript = RE_TRANSCRIPT.get_or_init(|| Regex::new(r"^(?:开启|打开)?(?:实时转录|开始录音纪要)$").unwrap());
    if re_transcript.is_match(t) {
        return Some(LocalVoiceCmd::OpenTranscript);
    }

    static RE_BRIEF: OnceLock<Regex> = OnceLock::new();
    let re_brief = RE_BRIEF.get_or_init(|| {
        Regex::new(r"^(?:(?:念|读|播|说)(?:一下|一遍)?|听)?(?:今天的?)?(?:晨报|简报)$").unwrap()
    });
    if re_brief.is_match(t) {
        return Some(LocalVoiceCmd::ReadBrief);
    }

    static RE_NOTE: OnceLock<Regex> = OnceLock::new();
    let re_note = RE_NOTE.get_or_init(|| Regex::new(r"^(?:记一下|随手记|帮我记|备忘)[:：，,\s]*(.+)$").unwrap());
    if let Some(caps) = re_note.captures(t) {
        let body = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        if !body.is_empty() {
            return Some(LocalVoiceCmd::AddNote(body.to_string()));
        }
    }

    static RE_REMIND_A: OnceLock<Regex> = OnceLock::new();
    let re_remind_a = RE_REMIND_A.get_or_init(|| {
        Regex::new(r"^((?:\d+\s*(?:分钟|分|小时|秒钟|秒)后?)|(?:明天|后天|今天|今晚)\s*\d{0,2}(?:[:：点]\d{0,2}|点半?)?|(?:\d{1,2}[:：点]\d{0,2}|点半?))\s*(?:提醒我|帮我提醒)[:：，,\s]*(.+)$").unwrap()
    });
    if let Some(caps) = re_remind_a.captures(t) {
        let when_raw = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        let body = caps.get(2).map(|m| m.as_str().trim()).unwrap_or("");
        if !when_raw.is_empty() && !body.is_empty() {
            let when = normalize_voice_when(when_raw);
            return Some(LocalVoiceCmd::AddReminder {
                when,
                text: body.to_string(),
            });
        }
    }

    static RE_REMIND_B: OnceLock<Regex> = OnceLock::new();
    let re_remind_b = RE_REMIND_B.get_or_init(|| {
        Regex::new(r"^(?:提醒我|帮我提醒)[:：，,\s]*((?:\d+\s*(?:分钟|分|小时|秒钟|秒)后)|(?:明天|后天|今天|今晚)\s*\d{1,2}(?:[:：点]\d{0,2}|点半?)|(?:\d{1,2}[:：点]\d{1,2}))[:：，,\s]*(.+)$").unwrap()
    });
    if let Some(caps) = re_remind_b.captures(t) {
        let when_raw = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        let body = caps.get(2).map(|m| m.as_str().trim()).unwrap_or("");
        if !when_raw.is_empty() && !body.is_empty() {
            let when = normalize_voice_when(when_raw);
            return Some(LocalVoiceCmd::AddReminder {
                when,
                text: body.to_string(),
            });
        }
    }

    None
}

fn normalize_voice_when(raw: &str) -> String {
    let s = raw.trim().trim_end_matches('后').trim();
    s.replace("点半", ":30")
        .replace('点', ":00")
        .replace('：', ":")
}

/// Whether the words so far trail off mid-thought ("嗯……让我想想那个"), so the speaker is
/// pausing to think rather than done.
pub fn sounds_unfinished(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    if t.ends_with(['…', '，', ',', '、']) || t.ends_with("...") {
        return true;
    }
    const TRAILING: [&str; 14] =
        ["嗯", "呃", "额", "那个", "就是", "然后", "还有", "以及", "而且", "和", "跟", "想想", "等一下", "比如说"];
    TRAILING.iter().any(|w| t.ends_with(w))
}

pub fn parse_approval_voice(text: &str) -> Option<bool> {
    let t = text.trim().trim_end_matches(|c: char| "。！？.!?".contains(c)).trim();
    if t.chars().count() > 10 {
        return None;
    }
    match t {
        "同意" | "同意执行" | "批准" | "允许" | "确认" | "通过" | "好的执行" | "可以执行" => Some(true),
        "拒绝" | "取消" | "不同意" | "别执行" | "算了" | "不批准" => Some(false),
        _ => None,
    }
}

/// Only words that point at the screen itself: "帮我看下这个方案" is about the conversation, and
/// attaching a screenshot to it would pull the answer toward whatever happens to be on screen.
pub fn detect_screen_vision_intent(text: &str) -> bool {
    static RE_VISION: OnceLock<Regex> = OnceLock::new();
    let re = RE_VISION.get_or_init(|| {
        Regex::new(r"看下屏幕|看看屏幕|看屏幕|屏幕上|当前页面|这个页面|这个界面|这个窗口|这个弹窗|这个报错|这行报错").unwrap()
    });
    re.is_match(text)
}

pub fn strip_wake_prefix(raw: &str, wake_phrases: &str) -> String {
    let mut phrases: Vec<&str> = wake_phrases
        .split(|c: char| ",，;；、\n".contains(c))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    phrases.sort_by(|a, b| b.len().cmp(&a.len()));

    let trimmed = raw.trim();
    let lower = trimmed.to_lowercase();
    for p in &phrases {
        let p_lower = p.to_lowercase();
        let p_chars = p.chars().count();
        if trimmed.chars().take(p_chars).collect::<String>().to_lowercase() == p_lower {
            if let Some((byte_idx, _)) = trimmed.char_indices().nth(p_chars) {
                let rest = trimmed[byte_idx..]
                    .trim_start_matches(|c: char| c.is_whitespace() || ",，。、：:；;!！?？".contains(c))
                    .trim();
                if !rest.is_empty() {
                    return rest.to_string();
                }
            }
        }
    }
    let _ = lower;
    for p in &phrases {
        let chars: Vec<char> = p.chars().collect();
        for start in 1..chars.len() {
            let suf_chars = chars.len() - start;
            if suf_chars < 2 {
                continue;
            }
            let suf_lower: String = chars[start..].iter().collect::<String>().to_lowercase();
            let head_lower: String = trimmed.chars().take(suf_chars).collect::<String>().to_lowercase();
            if head_lower == suf_lower {
                if let Some((byte_idx, _)) = trimmed.char_indices().nth(suf_chars) {
                    let after = &trimmed[byte_idx..];
                    if after.chars().next().is_some_and(|c| c.is_whitespace() || ",，。、：:；;!！?？".contains(c)) {
                        let rest = after
                            .trim_start_matches(|c: char| c.is_whitespace() || ",，。、：:；;!！?？".contains(c))
                            .trim();
                        if !rest.is_empty() {
                            return rest.to_string();
                        }
                    }
                }
            }
        }
    }
    trimmed.to_string()
}

pub fn apply_personal_lexicon(text: &str, rules: &str) -> String {
    let mut out = text.to_string();
    for line in rules.lines() {
        let clean = line.trim();
        if clean.is_empty() {
            continue;
        }
        let split = clean.split_once("=>").or_else(|| clean.split_once('='));
        let Some((raw_from, raw_to)) = split else {
            continue;
        };
        let from = raw_from.trim();
        let to = raw_to.trim();
        if !from.is_empty() && !to.is_empty() && from != to && out.contains(from) {
            out = out.replace(from, to);
        }
    }
    out
}

pub fn clean_filler_words(text: &str) -> String {
    static RE_FILLERS: OnceLock<Regex> = OnceLock::new();
    static RE_MULTI_COMMA: OnceLock<Regex> = OnceLock::new();
    static RE_MULTI_SPACE: OnceLock<Regex> = OnceLock::new();

    let re_fillers = RE_FILLERS.get_or_init(|| {
        Regex::new(r"(^|[\s，,、])(?:就是说|然后呢|那个|呃|嗯)(?:[\s，,、]+|$)").unwrap()
    });
    let re_comma = RE_MULTI_COMMA.get_or_init(|| Regex::new(r"[，,、]{2,}").unwrap());
    let re_space = RE_MULTI_SPACE.get_or_init(|| Regex::new(r"\s{2,}").unwrap());

    let mut out = text.trim().to_string();
    for _ in 0..3 {
        let next = re_fillers.replace_all(&out, "$1").to_string();
        if next == out {
            break;
        }
        out = next;
    }
    out = re_comma.replace_all(&out, "，").to_string();
    out = re_space.replace_all(&out, " ").to_string();
    out = out
        .trim_start_matches(|c: char| c.is_whitespace() || "，,、".contains(c))
        .trim()
        .to_string();
    out
}

/// Drains completed sentences ending with `。！？!?\n` from a streaming buffer,
/// keeping any incomplete trailing fragment in `buf`.
pub fn drain_complete_sentences(buf: &mut String, min_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    loop {
        let mut split_byte: Option<usize> = None;
        let mut char_count = 0usize;
        for (idx, ch) in buf.char_indices() {
            char_count += 1;
            if "。！？!?\n".contains(ch) && char_count >= min_chars {
                split_byte = Some(idx + ch.len_utf8());
                break;
            }
        }
        let Some(end) = split_byte else {
            break;
        };
        let sentence = buf[..end].trim().to_string();
        buf.drain(..end);
        if !sentence.is_empty() {
            out.push(sentence);
        }
    }
    out
}

/// Extracts a concise action item from a live transcript line when action cues appear.
pub fn extract_transcript_action_item(text: &str) -> Option<String> {
    static RE_ACTION: OnceLock<Regex> = OnceLock::new();
    let re = RE_ACTION.get_or_init(|| {
        Regex::new(r"需要|待办|记得|下周|明天|负责|安排|确认|修改|发布").unwrap()
    });
    let t = text.trim();
    if t.chars().count() >= 5 && re.is_match(t) {
        Some(t.to_string())
    } else {
        None
    }
}

/// Detects short single-syllable cough/sigh ASR hallucinations on low-energy short clips.
pub fn is_noise_hallucination(text: &str, audio_secs: f32, peak_rms: f32) -> bool {
    let trimmed = text
        .trim()
        .trim_matches(|c: char| c.is_whitespace() || "。！？，、,.!?".contains(c));
    if trimmed.is_empty() {
        return true;
    }
    if audio_secs >= 1.2 || peak_rms >= 0.08 {
        return false;
    }
    matches!(
        trimmed.to_lowercase().as_str(),
        "嗯" | "啊" | "呃" | "哦" | "唉" | "哈" | "呢" | "吧" | "吗" | "呵" | "uh" | "um" | "ah" | "oh" | "hmm" | "the" | "a"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_local_voice_commands() {
        assert_eq!(parse_local_voice_command("念一下今天的晨报"), Some(LocalVoiceCmd::ReadBrief));
        assert_eq!(parse_local_voice_command("听晨报"), Some(LocalVoiceCmd::ReadBrief));
        assert_eq!(parse_local_voice_command("晨报"), Some(LocalVoiceCmd::ReadBrief));
        assert_eq!(parse_local_voice_command("晨报里第二条是什么意思"), None);
        assert_eq!(parse_local_voice_command("闭眼。"), Some(LocalVoiceCmd::PrivacyClosed));
        assert_eq!(parse_local_voice_command("专注 25 分钟"), Some(LocalVoiceCmd::Focus(25)));
        assert_eq!(parse_local_voice_command("开始专注"), Some(LocalVoiceCmd::Focus(25)));
        assert_eq!(parse_local_voice_command("打开主面板"), Some(LocalVoiceCmd::OpenPanel));
        assert_eq!(parse_local_voice_command("新建对话"), Some(LocalVoiceCmd::NewChat));
        assert_eq!(parse_local_voice_command("停止朗读"), Some(LocalVoiceCmd::StopTts));
        assert_eq!(parse_local_voice_command("扫屏"), Some(LocalVoiceCmd::ManualScan));
        assert_eq!(parse_local_voice_command("进入自由对讲"), Some(LocalVoiceCmd::ToggleDuplex(true)));
        assert_eq!(parse_local_voice_command("挂断"), Some(LocalVoiceCmd::ToggleDuplex(false)));
        assert_eq!(parse_local_voice_command("打开实时转录"), Some(LocalVoiceCmd::OpenTranscript));
        assert_eq!(
            parse_local_voice_command("记一下买牛奶和咖啡"),
            Some(LocalVoiceCmd::AddNote("买牛奶和咖啡".to_string()))
        );
        assert_eq!(
            parse_local_voice_command("10分钟后提醒我开会"),
            Some(LocalVoiceCmd::AddReminder {
                when: "10分钟".to_string(),
                text: "开会".to_string()
            })
        );
        assert_eq!(
            parse_local_voice_command("提醒我明天9点提交周报"),
            Some(LocalVoiceCmd::AddReminder {
                when: "明天9:00".to_string(),
                text: "提交周报".to_string()
            })
        );
        assert_eq!(parse_local_voice_command("帮我写一段 Rust 代码"), None);
    }

    #[test]
    fn hears_a_thinking_pause() {
        assert!(sounds_unfinished("嗯……让我想想那个"));
        assert!(sounds_unfinished("帮我把文件发给小王，"));
        assert!(sounds_unfinished("我想要买牛奶和"));
        assert!(!sounds_unfinished("半小时后提醒我喝水"));
        assert!(!sounds_unfinished("帮我查一下今天的工作安排"));
        assert!(!sounds_unfinished(""));
    }

    #[test]
    fn parses_approval_voice_phrases() {
        assert_eq!(parse_approval_voice("同意执行。"), Some(true));
        assert_eq!(parse_approval_voice("批准"), Some(true));
        assert_eq!(parse_approval_voice("取消"), Some(false));
        assert_eq!(parse_approval_voice("请解释一下这行报错的原因"), None);
    }

    #[test]
    fn detects_screen_vision_intent() {
        assert!(detect_screen_vision_intent("帮我看下屏幕这个报错怎么修"));
        assert!(!detect_screen_vision_intent("今天上海天气怎么样"));
        assert!(!detect_screen_vision_intent("帮我看下这个方案还有什么问题"));
    }

    #[test]
    fn strips_wake_prefix_cleanly() {
        assert_eq!(
            strip_wake_prefix("嗨闪念，今天天气怎么样", "嗨闪念, Hey Glimpse"),
            "今天天气怎么样"
        );
        assert_eq!(
            strip_wake_prefix("hey glimpse, summarize this", "嗨闪念, Hey Glimpse"),
            "summarize this"
        );
        assert_eq!(strip_wake_prefix("嗨闪念", "嗨闪念"), "嗨闪念");
        assert_eq!(strip_wake_prefix("闪念，打开面板", "嘿闪念"), "打开面板");
        assert_eq!(strip_wake_prefix("念一下这段", "嘿闪念"), "念一下这段");
    }

    #[test]
    fn applies_personal_lexicon_and_cleans_fillers() {
        let lex = "闪念 => Glimpse\n克劳德 = Claude";
        let replaced = apply_personal_lexicon("呃 那个 闪念 和 克劳德 怎么配合", lex);
        assert_eq!(clean_filler_words(&replaced), "Glimpse 和 Claude 怎么配合");
    }

    #[test]
    fn drains_complete_sentences_streaming() {
        let mut buf = "好的，我马上处理。接下来我会".to_string();
        let sentences = drain_complete_sentences(&mut buf, 4);
        assert_eq!(sentences, vec!["好的，我马上处理。"]);
        assert_eq!(buf, "接下来我会");
    }

    #[test]
    fn parses_v183_local_commands() {
        assert_eq!(parse_local_voice_command("睁眼"), Some(LocalVoiceCmd::ResumeScan));
        assert_eq!(parse_local_voice_command("恢复扫描"), Some(LocalVoiceCmd::ResumeScan));
        assert_eq!(
            parse_local_voice_command("切到深度档"),
            Some(LocalVoiceCmd::SwitchTier(crate::storage::config::ModelTier::Deep))
        );
        assert_eq!(
            parse_local_voice_command("切换轻量档"),
            Some(LocalVoiceCmd::SwitchTier(crate::storage::config::ModelTier::Light))
        );
        assert_eq!(parse_local_voice_command("收起面板"), Some(LocalVoiceCmd::ClosePanel));
        assert_eq!(parse_local_voice_command("取消专注"), Some(LocalVoiceCmd::ClearFocus));
    }

    #[test]
    fn filters_short_noise_hallucinations_only() {
        assert!(is_noise_hallucination("嗯。", 0.5, 0.02));
        assert!(is_noise_hallucination("um", 0.4, 0.015));
        assert!(!is_noise_hallucination("停", 0.5, 0.02));
        assert!(!is_noise_hallucination("嗯，好的帮我查一下", 1.5, 0.03));
        assert!(!is_noise_hallucination("嗯", 0.5, 0.12));
    }
}
