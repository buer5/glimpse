use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct ContextEntry {
    pub timestamp: i64,
    pub app_name: String,
    pub window_title: String,
    pub scene_tag: String,
}

pub struct ContextWindow {
    entries: VecDeque<ContextEntry>,
    max_entries: usize,
    ttl_secs: i64,
}

impl ContextWindow {
    pub fn new(max_entries: usize, ttl_secs: i64) -> Self {
        Self {
            entries: VecDeque::with_capacity(max_entries),
            max_entries,
            ttl_secs,
        }
    }

    pub fn record(&mut self, app_name: String, window_title: String, scene_tag: String, now_ts: i64) {
        self.evict_expired(now_ts);
        if let Some(last) = self.entries.back() {
            if last.app_name == app_name && last.window_title == window_title {
                return;
            }
        }
        if self.entries.len() >= self.max_entries {
            self.entries.pop_front();
        }
        self.entries.push_back(ContextEntry {
            timestamp: now_ts,
            app_name,
            window_title,
            scene_tag,
        });
    }

    pub fn evict_expired(&mut self, now_ts: i64) {
        let cutoff = now_ts - self.ttl_secs;
        while let Some(front) = self.entries.front() {
            if front.timestamp < cutoff {
                self.entries.pop_front();
            } else {
                break;
            }
        }
    }

    /// Apps the user had in front of them within the trail's time span.
    pub fn recent_apps(&mut self, now_ts: i64) -> Vec<String> {
        self.evict_expired(now_ts);
        self.entries.iter().map(|e| e.app_name.clone()).collect()
    }

    pub fn format_timeline(&mut self, now_ts: i64) -> String {
        self.evict_expired(now_ts);
        if self.entries.is_empty() {
            return String::new();
        }
        let mut lines = Vec::with_capacity(self.entries.len());
        for e in &self.entries {
            let ago = (now_ts - e.timestamp).max(0);
            let title: String = e.window_title.chars().take(48).collect();
            lines.push(format!("- {ago}s前 [{} · {}] {title}", e.scene_tag, e.app_name));
        }
        lines.join("\n")
    }
}

/// Longer-lived foreground trail used to distill desktop memories. Unlike `ContextWindow`
/// it keeps how long each window stayed in front, so a 20-minute editor session outweighs
/// a two-second glance.
#[derive(Default)]
pub struct ActivityTrail {
    started_at: Option<i64>,
    current: Option<ContextEntry>,
    dwell: Vec<(ContextEntry, i64)>,
}

/// A single stretch longer than this is most likely the user being away, not working.
const MAX_DWELL_SECS: i64 = 15 * 60;

impl ActivityTrail {
    pub fn record(&mut self, app_name: String, window_title: String, scene_tag: String, now_ts: i64) {
        self.started_at.get_or_insert(now_ts);
        if let Some(cur) = &self.current {
            if cur.app_name == app_name && cur.window_title == window_title {
                return;
            }
        }
        self.close_current(now_ts);
        self.current = Some(ContextEntry {
            timestamp: now_ts,
            app_name,
            window_title,
            scene_tag,
        });
    }

    fn close_current(&mut self, now_ts: i64) {
        let Some(cur) = self.current.take() else {
            return;
        };
        let secs = (now_ts - cur.timestamp).clamp(0, MAX_DWELL_SECS);
        if let Some(slot) = self
            .dwell
            .iter_mut()
            .find(|(e, _)| e.app_name == cur.app_name && e.window_title == cur.window_title)
        {
            slot.1 += secs;
        } else {
            self.dwell.push((cur, secs));
        }
    }

    /// Returns the formatted trail once at least `min_span_secs` have been observed and
    /// resets for the next round; `None` while still collecting or when too sparse.
    pub fn take_digest(&mut self, now_ts: i64, min_span_secs: i64) -> Option<String> {
        let started = self.started_at?;
        if now_ts - started < min_span_secs {
            return None;
        }
        let resume = self.current.clone();
        self.close_current(now_ts);
        let mut dwell = std::mem::take(&mut self.dwell);
        self.started_at = Some(now_ts);
        if let Some(mut cur) = resume {
            cur.timestamp = now_ts;
            self.current = Some(cur);
        }

        dwell.retain(|(_, secs)| *secs >= 30);
        if dwell.len() < 2 {
            return None;
        }
        dwell.sort_by(|a, b| b.1.cmp(&a.1));
        let lines = dwell
            .iter()
            .take(15)
            .map(|(e, secs)| {
                let title: String = e.window_title.chars().take(60).collect();
                format!("- [{} · {}] {title} · {} 分钟", e.scene_tag, e.app_name, (secs + 59) / 60)
            })
            .collect::<Vec<_>>();
        Some(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_trail_aggregates_dwell_and_resets() {
        let mut t = ActivityTrail::default();
        t.record("Code.exe".into(), "main.rs".into(), "开发".into(), 0);
        t.record("msedge.exe".into(), "Rust Docs".into(), "阅读".into(), 600);
        t.record("Code.exe".into(), "main.rs".into(), "开发".into(), 900);
        t.record("explorer.exe".into(), "下载".into(), "杂活".into(), 1700);
        assert!(t.take_digest(1000, 1800).is_none());

        let text = t.take_digest(1800, 1800).unwrap();
        let first = text.lines().next().unwrap();
        assert!(first.contains("main.rs") && first.contains("24 分钟"));
        assert!(text.contains("Rust Docs"));
        assert!(t.take_digest(1900, 1800).is_none());
    }

    #[test]
    fn context_window_dedups_and_evicts_ttl() {
        let mut cw = ContextWindow::new(5, 300);
        cw.record("Code.exe".into(), "main.rs".into(), "开发".into(), 100);
        cw.record("Code.exe".into(), "main.rs".into(), "开发".into(), 110);
        cw.record("msedge.exe".into(), "Rust Docs".into(), "阅读".into(), 200);
        assert_eq!(cw.entries.len(), 2);

        let text = cw.format_timeline(450); // 100 is >300s old at 450
        assert!(!text.contains("main.rs"));
        assert!(text.contains("Rust Docs"));
    }
}
