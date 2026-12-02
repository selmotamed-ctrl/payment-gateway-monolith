//! Runtime worker controls and health visibility (`E-F02`).
//!
//! The control names are the **runtime** names ([`MONEY_CRITICAL_WORKERS`]): `worker_controls.name`
//! is matched by [`pg_workers::runtime::WorkerRuntime`] against `Worker::name()`/`leader_key()`, so
//! a row seeded under a friendly slug (`outbox-relay`) would never pause anything. The historical
//! slugs are still accepted by [`WorkerControl::is_money_critical`] and are migrated to the runtime
//! names on the next admin read (`admin_evolution::ensure_evolution_seeded`).

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The workers whose disable/pause/dry-run requires maker-checker approval.
///
/// These are the real `Worker::name()` values of the money-path singletons. The legacy slugs the
/// first Evolution seed used are accepted too (see [`LEGACY_MONEY_CRITICAL_ALIASES`]) so an
/// existing `worker_controls` row keeps its protection.
pub const MONEY_CRITICAL_WORKERS: [&str; 6] = [
    "OutboxRelayWorker",
    "LedgerCheckpoint",
    "LedgerInvariant",
    "ExpirySweeper",
    "Poll",
    "MerchantWebhookWorker",
];

/// The pre-rename `worker_controls` slugs and the runtime worker each one means.
pub const LEGACY_MONEY_CRITICAL_ALIASES: [(&str, &str); 6] = [
    ("outbox-relay", "OutboxRelayWorker"),
    ("ledger-checkpoint", "LedgerCheckpoint"),
    ("ledger-invariants", "LedgerInvariant"),
    ("expiry-sweeper", "ExpirySweeper"),
    ("poll-worker", "Poll"),
    ("merchant-webhook", "MerchantWebhookWorker"),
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
        let name = self.name.trim();
        MONEY_CRITICAL_WORKERS
            .iter()
            .any(|worker| worker.eq_ignore_ascii_case(name))
            || LEGACY_MONEY_CRITICAL_ALIASES.iter().any(|(slug, worker)| {
                slug.eq_ignore_ascii_case(name) || worker.eq_ignore_ascii_case(name)
            })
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

/// The runtime worker name a stored/admin name means (legacy slugs included).
#[must_use]
pub fn canonical_worker_control_name(name: &str) -> Option<&'static str> {
    let name = name.trim();
    LEGACY_MONEY_CRITICAL_ALIASES
        .iter()
        .find(|(slug, _)| slug.eq_ignore_ascii_case(name))
        .map(|(_, worker)| *worker)
        .or_else(|| {
            MONEY_CRITICAL_WORKERS
                .iter()
                .find(|worker| worker.eq_ignore_ascii_case(name))
                .copied()
        })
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
            name: "OutboxRelayWorker".to_owned(),
            enabled: true,
            interval_ms: 500,
            batch_size: 100,
            concurrency: 2,
            dry_run: false,
            paused_until: None,
            version: 1,
        };
        assert!(base.is_money_critical());
        let mut paused = base.clone();
        paused.enabled = false;
        assert!(base.requires_approval_for(&paused));
        // Enabling again is not a protected change.
        assert!(!paused.requires_approval_for(&base));
    }

    #[test]
    fn the_legacy_slugs_stay_money_critical() {
        let mut legacy = WorkerControl {
            name: "outbox-relay".to_owned(),
            enabled: true,
            interval_ms: 500,
            batch_size: 100,
            concurrency: 2,
            dry_run: false,
            paused_until: None,
            version: 1,
        };
        assert!(legacy.is_money_critical());
        legacy.name = "poll-worker".to_owned();
        assert!(legacy.is_money_critical());
        legacy.name = "ReconciliationWorker".to_owned();
        assert!(!legacy.is_money_critical());
    }

    #[test]
    fn the_canonical_name_resolves_slugs_and_runtime_names() {
        assert_eq!(
            canonical_worker_control_name("outbox-relay"),
            Some("OutboxRelayWorker")
        );
        assert_eq!(
            canonical_worker_control_name("MerchantWebhookWorker"),
            Some("MerchantWebhookWorker")
        );
        assert_eq!(canonical_worker_control_name("unknown"), None);
        for worker in MONEY_CRITICAL_WORKERS {
            assert_eq!(canonical_worker_control_name(worker), Some(worker));
        }
        for (slug, worker) in LEGACY_MONEY_CRITICAL_ALIASES {
            assert_eq!(canonical_worker_control_name(slug), Some(worker));
        }
    }
}
