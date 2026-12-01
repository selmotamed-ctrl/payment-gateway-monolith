//! Runtime worker controls and health visibility (`E-F02`).

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const MONEY_CRITICAL_WORKERS: [&str; 6] = [
    "outbox-relay",
    "ledger-checkpoint",
    "ledger-invariants",
    "expiry-sweeper",
    "poll-worker",
    "merchant-webhook",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerControl {
    pub name: String,
    pub enabled: bool,
    pub interval_ms: i32,
    pub batch_size: i32,
    pub concurrency: i32,
    pub dry_run: bool,
    pub paused_until: Option<DateTime<Utc>>,
    pub version: i32,
}

impl WorkerControl {
    #[must_use]
    pub fn is_money_critical(&self) -> bool {
        MONEY_CRITICAL_WORKERS.contains(&self.name.as_str())
    }

    #[must_use]
    pub fn is_paused_at(&self, now: DateTime<Utc>) -> bool {
        !self.enabled || self.paused_until.is_some_and(|until| now < until)
    }

    #[must_use]
    pub fn requires_approval_for(&self, next: &Self) -> bool {
        self.is_money_critical() && (!next.enabled || next.paused_until.is_some() || next.dry_run)
    }

    #[must_use]
    pub fn invalidation_topic(name: &str) -> String {
        format!("configuration:worker:{name}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerHealthSnapshot {
    pub name: String,
    pub leader_node: Option<String>,
    pub enabled: bool,
    pub last_tick_at: Option<DateTime<Utc>>,
    pub duration_p50_ms: u64,
    pub duration_p95_ms: u64,
    pub last_error: Option<String>,
    pub backlog: u64,
    pub next_run_at: Option<DateTime<Utc>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_critical_disable_requires_approval() {
        let base = WorkerControl {
            name: "outbox-relay".to_owned(),
            enabled: true,
            interval_ms: 500,
            batch_size: 100,
            concurrency: 2,
            dry_run: false,
            paused_until: None,
            version: 1,
        };
        let mut paused = base.clone();
        paused.enabled = false;
        assert!(base.requires_approval_for(&paused));
    }
}
