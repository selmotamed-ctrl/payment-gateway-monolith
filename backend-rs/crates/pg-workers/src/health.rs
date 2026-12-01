//! Worker health snapshots (`/health.workers`).
//!
//! Extended for the platform monitor (`worker_stale` check) with the interval, the start time, the
//! consecutive-failure count and the processed counter. The fields are additive to the TS view
//! (`core-back/engine/workers/workerRuntime.ts` `WorkerHealthView`), which serialises them through
//! serde without renaming anything that existed before.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkerState {
    pub name: String,
    pub running: bool,
    pub leader: bool,
    /// Singleton workers use the shared advisory lock.
    pub singleton: bool,
    pub ticks: u64,
    pub failures: u64,
    /// Consecutive failed ticks (reset by a success). Used by the `worker_stale` monitor check.
    pub consecutive_failures: u64,
    /// The worker's configured cadence in milliseconds (0 until the runtime registers it).
    pub interval_ms: u64,
    pub started_at: Option<String>,
    pub last_run_at: Option<String>,
    pub last_success_at: Option<String>,
    pub last_error_at: Option<String>,
    pub last_error: Option<String>,
    pub last_duration_ms: Option<u64>,
    /// Rows the last tick reported as processed.
    pub last_processed: Option<u64>,
    /// Rows processed since the process started.
    pub processed_total: u64,
    /// Rows the worker reported as still queued (TS `backlog`), when it reports one.
    pub backlog: Option<u64>,
}

impl WorkerState {
    #[must_use]
    pub fn new(name: &str, singleton: bool) -> Self {
        Self {
            name: name.to_owned(),
            running: false,
            leader: !singleton,
            singleton,
            ticks: 0,
            failures: 0,
            consecutive_failures: 0,
            interval_ms: 0,
            started_at: None,
            last_run_at: None,
            last_success_at: None,
            last_error_at: None,
            last_error: None,
            last_duration_ms: None,
            last_processed: None,
            processed_total: 0,
            backlog: None,
        }
    }
}

fn iso(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Thread-safe collection of worker snapshots for the health endpoint.
#[derive(Debug, Clone, Default)]
pub struct WorkerSnapshot {
    states: Arc<RwLock<BTreeMap<String, WorkerState>>>,
}

impl WorkerSnapshot {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, state: WorkerState) {
        self.states.write().insert(state.name.clone(), state);
    }

    pub fn set_interval(&self, name: &str, interval_ms: u64) {
        if let Some(state) = self.states.write().get_mut(name) {
            state.interval_ms = interval_ms;
        }
    }

    pub fn set_running(&self, name: &str, running: bool) {
        if let Some(state) = self.states.write().get_mut(name) {
            state.running = running;
        }
    }

    pub fn set_leader(&self, name: &str, leader: bool) {
        if let Some(state) = self.states.write().get_mut(name) {
            state.leader = leader;
        }
    }

    pub fn record_start(&self, name: &str, at: DateTime<Utc>) {
        if let Some(state) = self.states.write().get_mut(name) {
            if state.started_at.is_none() {
                state.started_at = Some(iso(at));
            }
            state.last_run_at = Some(iso(at));
            // The TS registry counts every attempted tick (`recordTickStart`), a failed one included.
            state.ticks = state.ticks.saturating_add(1);
        }
    }

    pub fn record_success(&self, name: &str, at: DateTime<Utc>, duration: Duration) {
        self.record_success_with(name, at, duration, None);
    }

    pub fn record_success_with(
        &self,
        name: &str,
        at: DateTime<Utc>,
        duration: Duration,
        processed: Option<u64>,
    ) {
        if let Some(state) = self.states.write().get_mut(name) {
            state.consecutive_failures = 0;
            state.last_success_at = Some(iso(at));
            state.last_error = None;
            state.last_duration_ms = Some(duration.as_millis() as u64);
            if let Some(processed) = processed {
                state.last_processed = Some(processed);
                state.processed_total = state.processed_total.saturating_add(processed);
            }
        }
    }

    /// Set the worker's current backlog (`None` when it does not report one).
    pub fn set_backlog(&self, name: &str, backlog: Option<u64>) {
        if let Some(state) = self.states.write().get_mut(name) {
            state.backlog = backlog;
        }
    }

    pub fn record_failure(&self, name: &str, error: &str) {
        self.record_failure_at(name, error, Utc::now());
    }

    pub fn record_failure_at(&self, name: &str, error: &str, at: DateTime<Utc>) {
        if let Some(state) = self.states.write().get_mut(name) {
            state.failures = state.failures.saturating_add(1);
            state.consecutive_failures = state.consecutive_failures.saturating_add(1);
            state.last_error_at = Some(iso(at));
            state.last_error = Some(error.to_owned());
        }
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<WorkerState> {
        self.states.read().get(name).cloned()
    }

    #[must_use]
    pub fn all(&self) -> Vec<WorkerState> {
        self.states.read().values().cloned().collect()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.states.read().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// PostgreSQL replication lag entry for the Operations Panel (`E-F18`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicaLagStatus {
    pub replica_name: String,
    pub lag_bytes: u64,
    pub lag_ms: u64,
    pub healthy: bool,
}

/// TLS/PKI certificate expiry status for the Operations Panel (`E-F18`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertExpiryWarning {
    pub cert_name: String,
    pub expires_in_days: i64,
    pub critical: bool,
}

/// Aggregated operational health metrics summary (`E-F18`: backlog, stale workers,
/// replica lag, cert expiry).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpsMetricsSummary {
    pub total_workers: usize,
    pub running_workers: usize,
    pub failing_workers: usize,
    pub total_backlog: u64,
    pub replica_lags: Vec<ReplicaLagStatus>,
    pub expiring_certs: Vec<CertExpiryWarning>,
    pub degraded: bool,
}

impl OpsMetricsSummary {
    #[must_use]
    pub fn build(
        workers: &[WorkerState],
        replica_lags: Vec<ReplicaLagStatus>,
        expiring_certs: Vec<CertExpiryWarning>,
    ) -> Self {
        let total_workers = workers.len();
        let running_workers = workers.iter().filter(|w| w.running).count();
        let failing_workers = workers
            .iter()
            .filter(|w| w.consecutive_failures > 0)
            .count();
        let total_backlog = workers.iter().filter_map(|w| w.backlog).sum();
        let replica_degraded = replica_lags.iter().any(|r| !r.healthy);
        let cert_degraded = expiring_certs.iter().any(|c| c.critical);
        let degraded = failing_workers > 0 || replica_degraded || cert_degraded;
        Self {
            total_workers,
            running_workers,
            failing_workers,
            total_backlog,
            replica_lags,
            expiring_certs,
            degraded,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_success_and_failure() {
        let snapshot = WorkerSnapshot::new();
        snapshot.register(WorkerState::new("PollWorker", true));
        snapshot.set_running("PollWorker", true);
        snapshot.record_start("PollWorker", Utc::now());
        snapshot.record_success("PollWorker", Utc::now(), Duration::from_millis(5));
        let state = snapshot.get("PollWorker").expect("registered");
        assert_eq!(state.ticks, 1);
        assert_eq!(state.last_duration_ms, Some(5));
        assert!(state.started_at.is_some());
        snapshot.record_failure("PollWorker", "boom");
        let state = snapshot.get("PollWorker").expect("registered");
        assert_eq!(state.failures, 1);
        assert_eq!(state.consecutive_failures, 1);
        assert_eq!(state.ticks, 1, "a failed tick was not started again");
        assert!(state.last_error_at.is_some());
        snapshot.record_start("PollWorker", Utc::now());
        snapshot.record_success_with("PollWorker", Utc::now(), Duration::from_millis(2), Some(7));
        let state = snapshot.get("PollWorker").expect("registered");
        assert_eq!(state.consecutive_failures, 0);
        assert_eq!(state.last_processed, Some(7));
        assert_eq!(state.processed_total, 7);
        assert_eq!(
            state.ticks, 2,
            "ticks count attempted ticks, exactly like the TS registry"
        );
    }

    #[test]
    fn a_tick_is_counted_even_when_it_fails() {
        let snapshot = WorkerSnapshot::new();
        snapshot.register(WorkerState::new("A", false));
        snapshot.record_start("A", Utc::now());
        snapshot.record_failure("A", "boom");
        let state = snapshot.get("A").expect("registered");
        assert_eq!(state.ticks, 1);
        assert_eq!(state.failures, 1);
        assert!(state.last_success_at.is_none());
    }

    #[test]
    fn start_time_is_kept_once() {
        let snapshot = WorkerSnapshot::new();
        snapshot.register(WorkerState::new("A", false));
        let first = Utc::now();
        snapshot.record_start("A", first);
        snapshot.record_start("A", first + chrono::Duration::seconds(30));
        let state = snapshot.get("A").expect("registered");
        assert_eq!(state.started_at, Some(iso(first)));
        assert_ne!(state.last_run_at, state.started_at);
    }

    #[test]
    fn builds_ops_metrics_summary_with_lag_and_cert_warnings() {
        let mut w1 = WorkerState::new("PollWorker", true);
        w1.running = true;
        w1.backlog = Some(42);
        let mut w2 = WorkerState::new("OutboxWorker", true);
        w2.consecutive_failures = 2;
        w2.backlog = Some(8);
        let summary = OpsMetricsSummary::build(
            &[w1, w2],
            vec![ReplicaLagStatus {
                replica_name: "db-2".to_owned(),
                lag_bytes: 0,
                lag_ms: 12,
                healthy: true,
            }],
            vec![CertExpiryWarning {
                cert_name: "core-rs-server".to_owned(),
                expires_in_days: 5,
                critical: true,
            }],
        );
        assert_eq!(summary.total_workers, 2);
        assert_eq!(summary.running_workers, 1);
        assert_eq!(summary.failing_workers, 1);
        assert_eq!(summary.total_backlog, 50);
        assert!(summary.degraded);
    }
}
