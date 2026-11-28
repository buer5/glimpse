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

#[cfg(test)]
mod tests {
    #[test]
    fn redacts_key_like_runs() {
        let line = "401: Incorrect API key provided: sk-proj-abcdefghijklmnopqrstuvwx. step 3";
        assert_eq!(super::redact(line), "401: Incorrect API key provided: sk-p***. step 3");
    }
}
