pub use crate::storage::ledger::Origin;
use crate::llm::provider::StreamUsage;
use crate::storage::config::local_day;
use crate::storage::db::{get_today_usage, UsageSummary};
use rusqlite::{params, Connection};

/// Counts a call against today's limits and writes it into the token ledger.
pub fn record_usage(conn: &Connection, usage: &StreamUsage, vision_call: bool, origin: Origin<'_>) -> Result<UsageSummary, String> {
    crate::storage::ledger::record(conn, chrono::Utc::now().timestamp(), origin, usage)?;
    // The daily limit resets at local midnight, the day the user sees.
    let today = local_day();
    let v_inc: i64 = if vision_call { 1 } else { 0 };
    conn.execute(
        "INSERT INTO usage_daily(date, input_tokens, output_tokens, vision_calls, cached_tokens)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(date) DO UPDATE SET
           input_tokens = input_tokens + excluded.input_tokens,
           output_tokens = output_tokens + excluded.output_tokens,
           vision_calls = vision_calls + excluded.vision_calls,
           cached_tokens = cached_tokens + excluded.cached_tokens",
        params![today, usage.input_tokens as i64, usage.output_tokens as i64, v_inc, usage.cached_tokens as i64],
    )
    .map_err(|e| format!("Failed to record usage: {e}"))?;

    get_today_usage(conn)
}

pub fn is_quota_exceeded(usage: &UsageSummary, token_limit: u64, call_limit: u32) -> bool {
    (token_limit > 0 && usage.total_tokens >= token_limit)
        || (call_limit > 0 && usage.vision_calls >= call_limit)
}

/// Checks per-task safety caps for Computer Use (`control`) mode, preventing runaway vision loops.
pub fn check_computer_use_budget(
    steps_taken: u32,
    max_steps: u32,
    cost_micros: u64,
    max_cost_usd: f64,
) -> Option<String> {
    if max_steps > 0 && steps_taken >= max_steps {
        return Some(format!("操控任务已达步数上限（{steps_taken}/{max_steps} 步）"));
    }
    if max_cost_usd.is_finite() && max_cost_usd > 0.0 {
        let cap_micros = (max_cost_usd * 1_000_000.0).round() as u64;
        if cost_micros >= cap_micros {
            return Some(format!(
                "操控任务已达费用上限（约 ${:.4}/${max_cost_usd:.2}）",
                cost_micros as f64 / 1_000_000.0
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::db::init_schema;
    const SCAN: Origin<'static> = Origin { source: crate::storage::ledger::source::SCAN, session_id: None };

    #[test]
    fn quota_accumulates_and_detects_limit() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();

        let u1 = record_usage(&conn, &StreamUsage { input_tokens: 1000, output_tokens: 500, cached_tokens: 300, ..Default::default() }, true, SCAN).unwrap();
        assert_eq!(u1.total_tokens, 1500);
        assert_eq!(u1.vision_calls, 1);
        assert!(!is_quota_exceeded(&u1, 2000, 5));

        let u2 = record_usage(&conn, &StreamUsage { input_tokens: 600, output_tokens: 200, ..Default::default() }, true, SCAN).unwrap();
        assert_eq!(u2.total_tokens, 2300);
        assert_eq!(u2.vision_calls, 2);
        assert!(is_quota_exceeded(&u2, 2000, 5));
    }

    #[test]
    fn computer_use_budget_stops_on_steps_or_cost() {
        assert!(check_computer_use_budget(5, 30, 200_000, 1.0).is_none());
        assert!(check_computer_use_budget(30, 30, 100_000, 1.0).unwrap().contains("步数上限"));
        assert!(check_computer_use_budget(5, 30, 1_000_000, 1.0).unwrap().contains("费用上限"));
        assert!(check_computer_use_budget(999, 0, 99_000_000, 0.0).is_none());
    }
}
