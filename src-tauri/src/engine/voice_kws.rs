//! Turns the user's wake phrases into the token sequences the keyword-spotting model expects:
//! pinyin syllables for Chinese (split into initial + final the way the model's tokens are),
//! phonemes or BPE pieces for English words.
use crate::engine::voice::find_file_recursive;
use pinyin::ToPinyinMulti;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

pub struct CompiledKeywords {
    /// One `tokens @label` line per variant, the keywords file sherpa-onnx reads.
    pub text: String,
    pub labels: Vec<String>,
    /// Phrases left out because one syllable is too easy to say by accident.
    pub skipped: Vec<String>,
}

/// Syllables in a phrase: each Chinese character and each English word counts once.
fn syllables(phrase: &str) -> usize {
    let cjk = phrase.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).count();
    let words = phrase.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).count();
    cjk + words
}

fn load_tokens_set(tokens_path: &Path) -> Result<HashSet<String>, String> {
    let raw = fs::read_to_string(tokens_path).map_err(|e| format!("读取 tokens.txt 失败：{e}"))?;
    let mut set = HashSet::new();
    for line in raw.lines() {
        if let Some(tok) = line.split_whitespace().next() {
            set.insert(tok.to_string());
        }
    }
    Ok(set)
}

fn load_en_phone(en_phone_path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(raw) = fs::read_to_string(en_phone_path) else {
        return map;
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(";;;") {
            continue;
        }
        if let Some((word, phones)) = trimmed.split_once(' ') {
            let clean_word = word.split('(').next().unwrap_or(word).trim().to_ascii_uppercase();
            if !clean_word.is_empty() {
                map.entry(clean_word).or_insert_with(|| phones.trim().to_string());
            }
        }
    }
    map
}

fn split_ppinyin_syllable(syllable: &str, tokens: &HashSet<String>) -> Vec<String> {
    let s = syllable.trim().to_lowercase();
    if s.is_empty() {
        return Vec::new();
    }
    if tokens.contains(&s) {
        return vec![s];
    }
    for initial in ["zh", "ch", "sh"] {
        if let Some(rest) = s.strip_prefix(initial) {
            if tokens.contains(initial) && tokens.contains(rest) {
                return vec![initial.to_string(), rest.to_string()];
            }
        }
    }
    let mut chars = s.chars();
    if let Some(first) = chars.next() {
        let initial = first.to_string();
        let rest: String = chars.collect();
        if !rest.is_empty() && tokens.contains(&initial) && tokens.contains(&rest) {
            return vec![initial, rest];
        }
    }
    Vec::new()
}

fn bpe_encode_word(word: &str, tokens: &HashSet<String>) -> Vec<String> {
    let upper = word.to_ascii_uppercase();
    let prefixed = format!("▁{upper}");
    let chars: Vec<char> = prefixed.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let mut matched: Option<(usize, String)> = None;
        for end in (i + 1..=chars.len()).rev() {
            let cand: String = chars[i..end].iter().collect();
            if tokens.contains(&cand) {
                matched = Some((end, cand));
                break;
            }
        }
        if let Some((next_i, tok)) = matched {
            out.push(tok);
            i = next_i;
        } else {
            return Vec::new();
        }
    }
    out
}

fn third_tone_sandhi_variants(tone: &str) -> Vec<String> {
    const MAP: &[(char, char)] = &[
        ('ǎ', 'á'),
        ('ě', 'é'),
        ('ǐ', 'í'),
        ('ǒ', 'ó'),
        ('ǔ', 'ú'),
        ('ǚ', 'ǘ'),
    ];
    let mut out = Vec::new();
    for &(from, second) in MAP {
        if tone.contains(from) {
            out.push(tone.replace(from, &second.to_string()));
            break;
        }
    }
    out
}

fn cjk_char_options(ch: char, is_last_char: bool, tokens: &HashSet<String>) -> Vec<Vec<String>> {
    let mut candidates: Vec<String> = Vec::new();
    match ch {
        '嗨' => candidates.extend(["hāi", "hài", "hēi"].into_iter().map(str::to_string)),
        '嘿' => candidates.extend(["hēi", "hèi"].into_iter().map(str::to_string)),
        _ => {}
    }
    if let Some(multi) = ch.to_pinyin_multi() {
        if let Some(primary) = multi.into_iter().next() {
            let tone = primary.with_tone().to_string();
            if !is_last_char {
                for alt in third_tone_sandhi_variants(&tone) {
                    if !candidates.contains(&alt) {
                        candidates.push(alt);
                    }
                }
            }
            if !candidates.contains(&tone) {
                candidates.insert(0, tone);
            }
        }
    }
    let mut char_options: Vec<Vec<String>> = Vec::new();
    for cand in candidates {
        let split = split_ppinyin_syllable(&cand, tokens);
        if !split.is_empty() && !char_options.contains(&split) {
            char_options.push(split);
        }
    }
    char_options
}

fn compile_single_phrase(
    phrase: &str,
    tokens: &HashSet<String>,
    en_phone: &HashMap<String, String>,
) -> Vec<(String, String)> {
    let label = phrase.trim().replace(' ', "_");
    if label.is_empty() {
        return Vec::new();
    }

    let mut variants: Vec<Vec<String>> = vec![Vec::new()];
    let mut ascii_word = String::new();

    let flush_ascii = |buf: &mut String, vars: &mut Vec<Vec<String>>| {
        if buf.is_empty() {
            return;
        }
        let w = std::mem::take(buf);
        let upper = w.to_ascii_uppercase();
        let pieces: Vec<String> = if let Some(phones) = en_phone.get(&upper) {
            phones
                .split_whitespace()
                .filter(|t| tokens.contains(*t))
                .map(str::to_string)
                .collect()
        } else {
            bpe_encode_word(&w, tokens)
        };
        if !pieces.is_empty() {
            let mut word_vars = vec![pieces.clone()];
            // Spoken English frequently elides /p/ in consonant clusters like "Glimpse" (/mps/ -> /ms/).
            if let Some(pos) = pieces.windows(3).position(|w| w == ["M", "P", "S"]) {
                let mut elided = pieces.clone();
                elided.remove(pos + 1);
                if elided.iter().all(|t| tokens.contains(t)) {
                    word_vars.push(elided);
                }
            }
            let mut next_vars = Vec::new();
            for existing in vars.iter() {
                for wv in &word_vars {
                    if next_vars.len() >= 4 {
                        break;
                    }
                    let mut combined = existing.clone();
                    combined.extend(wv.clone());
                    if !next_vars.contains(&combined) {
                        next_vars.push(combined);
                    }
                }
            }
            if !next_vars.is_empty() {
                *vars = next_vars;
            }
        }
    };

    let chars: Vec<char> = phrase.trim().chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        if ch.is_ascii_alphanumeric() || ch == '\'' {
            ascii_word.push(ch);
            continue;
        }
        flush_ascii(&mut ascii_word, &mut variants);
        if ch.is_whitespace() {
            continue;
        }
        let is_last = chars[idx + 1..].iter().all(|c| c.is_whitespace());
        let char_options = cjk_char_options(ch, is_last, tokens);
        if !char_options.is_empty() {
            let mut next_vars = Vec::new();
            for existing in &variants {
                for opt in &char_options {
                    if next_vars.len() >= 4 {
                        break;
                    }
                    let mut combined = existing.clone();
                    combined.extend(opt.clone());
                    if !next_vars.contains(&combined) {
                        next_vars.push(combined);
                    }
                }
            }
            variants = next_vars;
        } else if ch.to_pinyin_multi().is_none() {
            let s = ch.to_string();
            if tokens.contains(&s) {
                for v in variants.iter_mut() {
                    v.push(s.clone());
                }
            }
        }
    }
    flush_ascii(&mut ascii_word, &mut variants);

    let mut seen = HashSet::new();
    variants
        .into_iter()
        .filter(|v| !v.is_empty() && seen.insert(v.clone()))
        .map(|v| (v.join(" "), label.clone()))
        .collect()
}

pub fn compile_wake_keywords(phrases: &str, kws_dir: &Path) -> Result<CompiledKeywords, String> {
    let tokens_path =
        find_file_recursive(kws_dir, |n| n == "tokens.txt").ok_or_else(|| "唤醒词模型目录缺少 tokens.txt".to_string())?;
    let tokens = load_tokens_set(&tokens_path)?;
    let en_phone = find_file_recursive(kws_dir, |n| n == "en.phone").map(|p| load_en_phone(&p)).unwrap_or_default();

    let mut compiled_phrases: Vec<Vec<(String, String)>> = Vec::new();
    let mut labels = Vec::new();
    let mut skipped = Vec::new();
    for raw in phrases.split([',', '，', ';', '；', '、', '\n']) {
        let clean = raw.trim();
        if clean.is_empty() {
            continue;
        }
        if syllables(clean) < 2 {
            skipped.push(clean.to_string());
            continue;
        }
        let compiled = compile_single_phrase(clean, &tokens, &en_phone);
        if !compiled.is_empty() {
            labels.push(clean.to_string());
            compiled_phrases.push(compiled);
        }
    }

    // Two-pass global deduplication: primary token sequence for every phrase first, then extra
    // pronunciation variants only if not already claimed by another phrase.
    let mut global_seen = HashSet::new();
    let mut lines = Vec::new();
    for phrase_vars in &compiled_phrases {
        if let Some((seq, label)) = phrase_vars.first() {
            if global_seen.insert(seq.clone()) {
                lines.push(format!("{seq} @{label}"));
            }
        }
    }
    for phrase_vars in &compiled_phrases {
        for (seq, label) in phrase_vars.iter().skip(1) {
            if global_seen.insert(seq.clone()) {
                lines.push(format!("{seq} @{label}"));
            }
        }
    }

    if lines.is_empty() {
        return Err("唤醒词至少要两个音节，例如「嗨闪念」或「Hey Glimpse」".into());
    }
    Ok(CompiledKeywords { text: lines.join("\n"), labels, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_chinese_and_english_wake_phrases() {
        let dir = std::env::temp_dir().join(format!("glimpse-kws-compile-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("tokens.txt"),
            "<blk> 0\nh 1\nāi 2\nài 3\nēi 4\nèi 5\nm 6\nò 7\nsh 8\nǎn 9\nán 10\nān 11\nn 12\niàn 13\nHH 14\nEY1 15\nG 16\nL 17\nIH1 18\nM 19\nP 20\nS 21\n",
        )
        .unwrap();
        fs::write(dir.join("en.phone"), "HEY HH EY1\nGLIMPSE G L IH1 M P S\n").unwrap();

        let compiled = compile_wake_keywords("嗨闪念, 嘿闪念, Hey Glimpse, 嘿, Hey", &dir).unwrap();
        let text = compiled.text;
        assert_eq!(compiled.labels.len(), 3);
        assert_eq!(compiled.skipped, vec!["嘿", "Hey"]);
        assert!(text.contains("h āi sh ǎn n iàn @嗨闪念"));
        assert!(text.contains("h āi sh án n iàn @嗨闪念"));
        assert!(text.contains("h ài sh ǎn n iàn @嗨闪念"));
        assert!(!text.contains("h āi sh ān n iàn"));
        assert!(text.contains("h ēi sh ǎn n iàn @嘿闪念"));
        assert!(!text.contains("h ēi sh ǎn n iàn @嗨闪念"));
        assert!(!text.contains("m ò @嘿闪念"));
        assert!(text.contains("HH EY1 G L IH1 M P S @Hey_Glimpse"));
        assert!(text.contains("HH EY1 G L IH1 M S @Hey_Glimpse"));

        // Global uniqueness: no token sequence appears twice across any labels.
        let mut seqs = HashSet::new();
        for line in text.lines() {
            let seq = line.split(" @").next().unwrap().to_string();
            assert!(seqs.insert(seq.clone()), "duplicate token sequence: {seq}");
        }

        let _ = fs::remove_dir_all(&dir);
    }

}
