//! Counts the turns of a task. A plan belongs to the turn it was asked for in: once the user talks into it, or the
//! screen has become another one, the count goes up and what is left of the plan is not carried out.

use crate::win::input_monitor::control_interrupt_notify;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static EPOCH: AtomicU64 = AtomicU64::new(1);

pub fn now() -> u64 {
    EPOCH.load(Ordering::Acquire)
}

/// Ends the turn, and with it everything that was planned in it.
pub fn next() {
    EPOCH.fetch_add(1, Ordering::AcqRel);
    control_interrupt_notify().notify_waiters();
}

/// Comes back when the turn `epoch` is over.
pub async fn over(epoch: u64) {
    while now() == epoch {
        let _ = tokio::time::timeout(Duration::from_millis(100), control_interrupt_notify().notified()).await;
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn a_turn_that_is_over_stays_over() {
        let turn = super::now();
        assert!(tokio::time::timeout(std::time::Duration::from_millis(5), super::over(turn)).await.is_err());
        super::next();
        super::next();
        super::over(turn).await;
        assert!(super::now() > turn + 1);
    }
}
