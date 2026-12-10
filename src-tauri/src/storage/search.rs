//! Word matching for searches over the user's own texts: the knowledge base, the memory book and
//! past conversations. Chinese has no spaces between words, so a run of CJK characters is matched
//! by its overlapping pairs; text in other scripts is matched by word, from the word's start.

use std::collections::HashSet;

const MAX_TERMS: usize = 8;
const MAX_PIECES: usize = 12;
/// A word the text holds only in pieces counts less than one it holds whole.
const PIECES_WEIGHT: f64 = 0.8;
/// Below this share of the query, pieces alone are a coincidence.
const MIN_COVERAGE: f64 = 0.3;

/// Characters that join words instead of carrying meaning, and pairs that any question holds.
const FILLER_CHARS: &str = "的了和与是在吗呢吧啊么把被就也都很";
const FILLER_PAIRS: &[&str] = &[
    "如何", "多少", "哪些", "哪个", "哪里", "这个", "那个", "一下", "可以", "没有", "请问", "关于", "帮我", "我们", "你们",
];

/// One-to-one lower case with fullwidth letters and digits as their usual forms, so positions in
/// folded text match positions in the original.
fn fold(c: char) -> char {
    let c = match c as u32 {
        wide @ 0xFF01..=0xFF5E => char::from_u32(wide - 0xFEE0).unwrap_or(c),
        _ => c,
    };
    c.to_lowercase().next().unwrap_or(c)
}

/// Han, kana and Hangul letters.
fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x3005..=0x3007
            | 0x3040..=0x30FF
            | 0x3100..=0x312F
            | 0x31A0..=0x31FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0x20000..=0x3FFFF
    ) && c.is_alphanumeric()
}

/// The runs of letters and digits in folded text, each all CJK or all other scripts.
fn runs(chars: &[char]) -> impl Iterator<Item = (bool, &[char])> {
    let kind = |c: &char| c.is_alphanumeric().then(|| is_cjk(*c));
    chars
        .chunk_by(move |a, b| kind(a) == kind(b))
        .filter_map(move |run| kind(&run[0]).map(|cjk| (cjk, run)))
}

/// Tokens of a CJK run: its overlapping pairs, then the last character alone, so every character
/// starts a token and a one-character word is found as a prefix.
fn pairs(run: &[char]) -> impl Iterator<Item = &[char]> {
    (0..run.len()).map(|i| &run[i..(i + 2).min(run.len())])
}

/// `text` as it goes into an FTS5 index with the `unicode61` tokenizer, for the expressions
/// [`Query`] builds.
pub fn index_text(text: &str) -> String {
    let chars: Vec<char> = text.chars().map(fold).collect();
    let mut out = String::with_capacity(text.len() * 2);
    for (cjk, run) in runs(&chars) {
        if cjk {
            for pair in pairs(run) {
                out.extend(pair);
                out.push(' ');
            }
        } else {
            out.extend(run);
            out.push(' ');
        }
    }
    out
}

struct Term {
    /// The word's letters and digits, folded.
    text: Vec<char>,
    tokens: Vec<String>,
    /// Tokens that mean something on their own, for texts that hold the word only in pieces.
    pieces: Vec<Vec<char>>,
}

impl Term {
    fn new(word: &str) -> Option<Self> {
        let chars: Vec<char> = word.chars().map(fold).collect();
        let found: Vec<(bool, &[char])> = runs(&chars).collect();
        let mut tokens: Vec<&[char]> = Vec::new();
        for (i, (cjk, run)) in found.iter().enumerate() {
            match cjk {
                // Text may go on after the word, so its last character is not expected alone.
                true if i + 1 == found.len() && run.len() > 1 => tokens.extend(run.windows(2)),
                true => tokens.extend(pairs(run)),
                false => tokens.push(run),
            }
        }
        if tokens.is_empty() {
            return None;
        }
        let mut seen = HashSet::new();
        let pieces: Vec<Vec<char>> = if tokens.len() > 1 {
            tokens
                .iter()
                .filter(|t| t.len() > 1 && !t.iter().any(|c| FILLER_CHARS.contains(*c)))
                .filter(|t| !FILLER_PAIRS.contains(&t.iter().collect::<String>().as_str()))
                .map(|t| t.to_vec())
                .filter(|t| seen.insert(t.clone()))
                .take(MAX_PIECES)
                .collect()
        } else {
            Vec::new()
        };
        Some(Self {
            text: found.iter().flat_map(|(_, run)| run.iter().copied()).collect(),
            tokens: tokens.iter().map(|t| t.iter().collect()).collect(),
            pieces,
        })
    }
}

/// A text reduced to what words are matched on, with the way back to its characters.
struct Letters {
    chars: Vec<char>,
    /// Position of each letter in the original text.
    at: Vec<usize>,
    /// Whether a word can start at each letter.
    starts: Vec<bool>,
}

impl Letters {
    fn new(text: &str) -> Self {
        let mut out = Self { chars: Vec::new(), at: Vec::new(), starts: Vec::new() };
        let mut in_word = false;
        for (i, c) in text.chars().map(fold).enumerate() {
            let cjk = is_cjk(c);
            if c.is_alphanumeric() {
                out.chars.push(c);
                out.at.push(i);
                out.starts.push(cjk || !in_word);
            }
            in_word = c.is_alphanumeric() && !cjk;
        }
        out
    }

    fn find<'a>(&'a self, word: &'a [char]) -> impl Iterator<Item = usize> + 'a {
        self.chars.windows(word.len()).enumerate().filter(move |(i, w)| self.starts[*i] && *w == word).map(|(i, _)| i)
    }

    fn has(&self, word: &[char]) -> bool {
        self.find(word).next().is_some()
    }
}

/// A search typed by the user or written by the model: words separated by spaces or punctuation.
pub struct Query {
    terms: Vec<Term>,
}

impl Query {
    /// `None` when nothing in `raw` can be searched for.
    pub fn parse(raw: &str) -> Option<Self> {
        let mut terms: Vec<Term> = Vec::new();
        for word in raw.split(|c: char| c.is_whitespace() || "，。、；：？！“”‘’「」《》（）【】,;?!\"'()[]".contains(c)) {
            if let Some(term) = Term::new(word) {
                if !terms.iter().any(|t| t.text == term.text) {
                    terms.push(term);
                }
            }
        }
        terms.truncate(MAX_TERMS);
        (!terms.is_empty()).then_some(Self { terms })
    }

    fn expression(&self, joiner: &str) -> String {
        self.terms.iter().map(|t| format!("\"{}\" *", t.tokens.join(" "))).collect::<Vec<_>>().join(joiner)
    }

    /// FTS5 expression for texts holding every word.
    pub fn all_words(&self) -> String {
        self.expression(" AND ")
    }

    /// FTS5 expression for texts holding any of the words.
    pub fn any_word(&self) -> String {
        self.expression(" OR ")
    }

    /// FTS5 expression for texts holding any piece of the words; `None` when no word has pieces.
    pub fn any_piece(&self) -> Option<String> {
        let pieces: Vec<String> = self
            .terms
            .iter()
            .flat_map(|t| &t.pieces)
            .map(|p| format!("\"{}\" *", p.iter().collect::<String>()))
            .collect();
        (!pieces.is_empty()).then(|| pieces.join(" OR "))
    }

    /// How well a text answers the query: a point for each word it holds, a little more for one in
    /// its `name`, part of a point for a word it holds in pieces. Zero when that is too little for
    /// the text to be about the query.
    pub fn score(&self, name: &str, body: &str) -> f64 {
        let (name, body) = (Letters::new(name), Letters::new(body));
        let (mut score, mut pieces) = (0.0, 0);
        for term in &self.terms {
            if name.has(&term.text) {
                score += 1.1;
            } else if body.has(&term.text) {
                score += 1.0;
            } else if !term.pieces.is_empty() {
                let found = term.pieces.iter().filter(|p| name.has(p) || body.has(p)).count();
                score += PIECES_WEIGHT * found as f64 / term.pieces.len() as f64;
                pieces += found;
            }
        }
        let enough = score >= 1.0 || (pieces >= 2 && score >= MIN_COVERAGE * self.terms.len() as f64);
        if enough {
            score
        } else {
            0.0
        }
    }

    /// About `width` characters of `text` around the spot holding the most of the query, on one
    /// line, with what was found marked as 【word】.
    pub fn snippet(&self, text: &str, width: usize) -> String {
        let chars: Vec<char> = text.chars().collect();
        let letters = Letters::new(text);
        let mut spans: Vec<(usize, usize, usize)> = Vec::new();
        let mut kinds = 0;
        for term in &self.terms {
            let whole = letters.has(&term.text);
            let words = if whole { std::slice::from_ref(&term.text) } else { term.pieces.as_slice() };
            for word in words {
                spans.extend(letters.find(word).map(|i| (letters.at[i], letters.at[i + word.len() - 1] + 1, kinds)));
                kinds += 1;
            }
        }
        spans.sort_unstable();
        let lead = width / 5;
        let (mut start, mut best) = (0, 0);
        for &(s, _, _) in &spans {
            let from = s.saturating_sub(lead);
            let mut seen: Vec<usize> =
                spans.iter().filter(|(a, b, _)| *a >= from && *b <= from + width).map(|(_, _, kind)| *kind).collect();
            seen.sort_unstable();
            seen.dedup();
            if seen.len() > best {
                (start, best) = (from, seen.len());
            }
        }
        let end = (start + width).min(chars.len());
        let start = start.min(end.saturating_sub(width));
        let mut marks: Vec<(usize, usize)> = Vec::new();
        for &(s, e, _) in spans.iter().filter(|(s, _, _)| (start..end).contains(s)) {
            let e = e.min(end);
            match marks.last_mut() {
                Some(last) if s <= last.1 => last.1 = last.1.max(e),
                _ => marks.push((s, e)),
            }
        }
        let mut out = String::new();
        if start > 0 {
            out.push('…');
        }
        let mut at = start;
        for (s, e) in marks {
            out.extend(&chars[at..s]);
            out.push('【');
            out.extend(&chars[s..e]);
            out.push('】');
            at = e;
        }
        out.extend(&chars[at..end]);
        if end < chars.len() {
            out.push('…');
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(raw: &str) -> Query {
        Query::parse(raw).unwrap()
    }

    #[test]
    fn text_is_indexed_by_pairs_and_words() {
        assert_eq!(index_text("合同编号：ABC-12 甲"), "合同 同编 编号 号 abc 12 甲 ");
        assert_eq!(index_text("ＧＰＴ模型"), "gpt 模型 型 ");
        assert_eq!(index_text("，。 —"), "");
    }

    #[test]
    fn expressions_match_phrases_inside_running_text() {
        assert_eq!(query("合同 付款方式").all_words(), "\"合同\" * AND \"付款 款方 方式\" *");
        assert_eq!(query("模型GPT").any_word(), "\"模型 型 gpt\" *");
        assert_eq!(query("税").any_word(), "\"税\" *");
        assert_eq!(query("合同").any_piece(), None);
        assert_eq!(query("怎么退押金").any_piece().unwrap(), "\"退押\" * OR \"押金\" *");
        assert!(Query::parse(" ，？").is_none());
    }

    #[test]
    fn fuller_matches_score_higher() {
        let q = query("租房 押金");
        let both = q.score("", "租房时交了两个月押金");
        let named = q.score("租房合同.docx", "押金在退租后七天内退还");
        let one = q.score("", "押金");
        assert!(named > both && both > one && one >= 1.0, "{named} {both} {one}");
        assert_eq!(q.score("", "明天开会"), 0.0);
        // Words written together are found by their pieces, unless only a stray one is there.
        assert!(query("怎么解决依赖冲突和构建失败").score("", "昨晚的构建失败了，原因是依赖版本冲突。") > 0.3);
        assert_eq!(query("租房合同依赖押金条款").score("", "先安装依赖，再运行测试"), 0.0);
        // Words in other scripts match from their start only.
        assert!(query("ai").score("", "she said so") == 0.0 && query("rele").score("", "Release notes") > 0.0);
    }

    #[test]
    fn snippets_mark_what_was_found() {
        let long = format!("{}昨晚的构建失败了，GPT 模型给出的原因是依赖冲突。{}", "前文。".repeat(80), "后文。".repeat(80));
        let s = query("构建 gpt模型").snippet(&long, 60);
        assert!(s.contains("【构建】") && s.contains("【GPT 模型】"), "{s}");
        assert!(s.starts_with('…') && s.ends_with('…'));
        assert_eq!(query("安装流程").snippet("流程：先安装", 100), "【流程】：先【安装】");
        assert_eq!(query("没有").snippet("短文", 100), "短文");
    }
}
