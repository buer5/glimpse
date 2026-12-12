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
}
