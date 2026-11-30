//! Plain-text diagnostics under `~/.glimpse/logs`. Lines carry sizes, counts and errors only:
//! never message text, file contents or keys.
use crate::storage::config::app_data_dir;
use std::io::Write as _;
use std::path::PathBuf;

const MAX_LOG_BYTES: u64 = 2_000_000;

pub fn logs_dir() -> PathBuf {
    app_data_dir().join("logs")
}

/// One line in `agent.log`; the file rolls over to `agent.old.log` past 2 MB.
pub fn agent_log(session_id: &str, msg: &str) {
    append("agent", &format!("[{}] {msg}", session_id.chars().take(8).collect::<String>()));
}

pub fn append(name: &str, line: &str) {
    let dir = logs_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join(format!("{name}.log"));
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        let _ = std::fs::rename(&path, dir.join(format!("{name}.old.log")));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), redact(line));
    }
}

/// Masks key-like runs (24+ letters, digits, `-` or `_`), such as an API key an error echoes back.
fn redact(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        if run.chars().count() >= 24 {
            out.extend(run.chars().take(4));
            out.push_str("***");
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for c in line.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// Masks known secret token formats (`Bearer ...`, `sk-...`, `ghp_...`, etc.) in tool output
/// without disturbing ordinary identifiers, paths, or git SHAs.
pub fn redact_secrets(text: &str) -> String {
    static BEARER_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static TOKEN_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();

    let bearer_re = BEARER_RE
        .get_or_init(|| regex::Regex::new(r"(?i)\bBearer\s+[A-Za-z0-9._-]{16,}").expect("valid bearer regex"));
    let token_re = TOKEN_RE.get_or_init(|| {
        regex::Regex::new(
            r"\b(sk-[A-Za-z0-9_-]{16,}|gh[pousr]_[A-Za-z0-9_]{16,}|github_pat_[A-Za-z0-9_]{20,}|AIza[0-9A-Za-z_-]{20,}|xox[baprs]-[0-9A-Za-z-]{16,})\b",
        )
        .expect("valid token regex")
    });

    let step1 = bearer_re.replace_all(text, "Bearer ***");
    token_re
        .replace_all(&step1, |caps: &regex::Captures| {
            let tok = &caps[1];
            let prefix: String = tok.chars().take(6).collect();
            format!("{prefix}***")
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn redacts_key_like_runs() {
        let line = "401: Incorrect API key provided: sk-proj-abcdefghijklmnopqrstuvwx. step 3";
        assert_eq!(super::redact(line), "401: Incorrect API key provided: sk-p***. step 3");
    }

    #[test]
    fn redacts_known_secret_tokens() {
        let sample = "Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9\n\
                      OPENAI_API_KEY=sk-proj-1234567890abcdef1234567890\n\
                      GH_TOKEN=ghp_1234567890abcdef1234567890\n\
                      commit=b918d60a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e";
        let out = super::redact_secrets(sample);
        assert!(out.contains("Authorization: Bearer ***"));
        assert!(out.contains("OPENAI_API_KEY=sk-pro***"));
        assert!(out.contains("GH_TOKEN=ghp_12***"));
        assert!(out.contains("commit=b918d60a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e"));
    }
}
