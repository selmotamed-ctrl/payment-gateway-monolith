//! Read-replica routing and LSN consistency (P3-T02 / chapter 2 §18).
//!
//! `readStoreAdapter.ts` monitors each replica every 150 ms (`pg_last_wal_replay_lsn()`, replay
//! lag), marks a replica unhealthy after two consecutive failures, round-robins healthy replicas
//! and falls back to the primary when the requested consistency cannot be met.
//!
//! [`ReplicaRouter::refresh_if_stale`] keeps the same 150 ms cadence from the request path (at most
//! one refresh at a time, no background task) and `AppState::connect` primes it once in the
//! background. A router built without replicas is a transparent primary passthrough.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

use sqlx::PgPool;

/// `maxAcceptableLagMs` default of `PostgresReplicaReadStore` (`readStoreAdapter.ts:28`).
pub const DEFAULT_MAX_ACCEPTABLE_LAG_MS: i64 = 2_000;
/// `startLsnMonitor` interval (`readStoreAdapter.ts:31`); also the lazy refresh floor.
pub const DEFAULT_MONITOR_INTERVAL_MS: i64 = 150;
/// `consistencyFor`'s `maxWaitMs` (`storageEngine/index.ts:267`).
pub const DEFAULT_LSN_WAIT_MS: u64 = 250;
/// The longest an `AtLeastLsn` read waits for a replica before it uses the primary. `consistencyFor`
/// always asks for 250 ms; the cap keeps a caller-supplied budget from stalling a request.
pub const MAX_LSN_WAIT_MS: u64 = 1_000;

/// The consistency a caller asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadConsistency {
    Primary,
    /// A replica whose replay lag is at most `max_lag_ms`.
    Replica {
        max_lag_ms: i64,
    },
    /// A replica that replayed at least `lsn`.
    AtLeastLsn {
        lsn: PgLsn,
        max_wait_ms: u64,
    },
}

/// A PostgreSQL LSN (`HEX/HEX`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PgLsn(pub u64);

impl PgLsn {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let (high, low) = raw.split_once('/')?;
        let high = u64::from_str_radix(high, 16).ok()?;
        let low = u64::from_str_radix(low, 16).ok()?;
        Some(Self((high << 32) | low))
    }
}

impl std::fmt::Display for PgLsn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:X}/{:X}", self.0 >> 32, self.0 & 0xFFFF_FFFF)
    }
}

/// The mutable health of one replica.
#[derive(Debug)]
pub struct ReplicaState {
    pub lag_ms: AtomicI64,
    pub lsn: AtomicU64,
    pub failures: AtomicU32,
    pub healthy: AtomicUsize,
}

impl Default for ReplicaState {
    fn default() -> Self {
        Self {
            lag_ms: AtomicI64::new(i64::MAX),
            lsn: AtomicU64::new(0),
            failures: AtomicU32::new(0),
            healthy: AtomicUsize::new(0),
        }
    }
}

impl ReplicaState {
    #[must_use]
    pub fn snapshot(&self) -> ReplicaSnapshot {
        ReplicaSnapshot {
            lag_ms: self.lag_ms.load(Ordering::Relaxed),
            lsn: PgLsn(self.lsn.load(Ordering::Relaxed)),
            healthy: self.healthy.load(Ordering::Relaxed) == 1,
        }
    }

    /// Two consecutive monitor failures mark the replica unhealthy (TS threshold).
    pub fn record_failure(&self) {
        let failures = self.failures.fetch_add(1, Ordering::Relaxed) + 1;
        if failures >= 2 {
            self.healthy.store(0, Ordering::Relaxed);
        }
    }

    pub fn record_success(&self, lag_ms: i64, lsn: PgLsn) {
        self.failures.store(0, Ordering::Relaxed);
        self.lag_ms.store(lag_ms, Ordering::Relaxed);
        self.lsn.store(lsn.0, Ordering::Relaxed);
        self.healthy.store(1, Ordering::Relaxed);
    }

    /// A successful probe that carried no replay LSN: clear the failures and keep the last
    /// watermark, exactly like the TS monitor (it only assigns `lagMs` when `replay_lsn` is set).
    pub fn record_healthy(&self) {
        self.failures.store(0, Ordering::Relaxed);
        self.healthy.store(1, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplicaSnapshot {
    pub lag_ms: i64,
    pub lsn: PgLsn,
    pub healthy: bool,
}

/// Pure selection used by [`ReplicaRouter`] and by tests.
#[must_use]
pub fn choose_replica(
    replicas: &[ReplicaSnapshot],
    consistency: ReadConsistency,
    round_robin: usize,
) -> Option<usize> {
    match consistency {
        ReadConsistency::Primary => None,
        ReadConsistency::Replica { max_lag_ms } => {
            let eligible: Vec<usize> = replicas
                .iter()
                .enumerate()
                .filter(|(_, replica)| replica.healthy && replica.lag_ms <= max_lag_ms)
                .map(|(index, _)| index)
                .collect();
            if eligible.is_empty() {
                None
            } else {
                Some(eligible[round_robin % eligible.len()])
            }
        }
        ReadConsistency::AtLeastLsn { lsn, .. } => {
            let mut best: Option<(usize, i64)> = None;
            for (index, replica) in replicas.iter().enumerate() {
                if !replica.healthy || replica.lsn < lsn {
                    continue;
                }
                if best.is_none_or(|(_, lag)| replica.lag_ms < lag) {
                    best = Some((index, replica.lag_ms));
                }
            }
            best.map(|(index, _)| index)
        }
    }
}

/// A monitored replica pool.
#[derive(Debug)]
pub struct ReplicaNode {
    pub pool: PgPool,
    pub state: Arc<ReplicaState>,
}

const REPLICA_PROBE_SQL: &str =
    "SELECT (EXTRACT(EPOCH FROM (now() - pg_last_xact_replay_timestamp())) * 1000)::double precision,
            pg_last_wal_replay_lsn()::text";

/// Primary plus replicas. A missing replica always falls back to the primary.
#[derive(Debug)]
pub struct ReplicaRouter {
    pub primary: PgPool,
    pub replicas: Vec<ReplicaNode>,
    round_robin: AtomicUsize,
    /// Epoch milliseconds of the last completed watermark refresh (`0` = never).
    last_refresh_ms: AtomicI64,
    /// One refresh at a time: a concurrent reader reuses the current watermarks.
    refreshing: AtomicBool,
    monitor_interval_ms: i64,
}

/// Resets [`ReplicaRouter::refreshing`] even if the refresh future is dropped.
struct RefreshGuard<'a>(&'a AtomicBool);

impl Drop for RefreshGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

impl ReplicaRouter {
    #[must_use]
    pub fn new(primary: PgPool, replicas: Vec<ReplicaNode>) -> Self {
        Self::with_monitor_interval(primary, replicas, DEFAULT_MONITOR_INTERVAL_MS)
    }

    #[must_use]
    pub fn with_monitor_interval(
        primary: PgPool,
        replicas: Vec<ReplicaNode>,
        monitor_interval_ms: i64,
    ) -> Self {
        Self {
            primary,
            replicas,
            round_robin: AtomicUsize::new(0),
            last_refresh_ms: AtomicI64::new(0),
            refreshing: AtomicBool::new(false),
            monitor_interval_ms: monitor_interval_ms.max(0),
        }
    }

    /// A router without replicas is a transparent primary passthrough.
    #[must_use]
    pub fn has_replicas(&self) -> bool {
        !self.replicas.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.replicas.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.replicas.is_empty()
    }

    /// Epoch milliseconds of the last completed refresh (`0` when never refreshed).
    #[must_use]
    pub fn last_refresh_ms(&self) -> i64 {
        self.last_refresh_ms.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn snapshots(&self) -> Vec<ReplicaSnapshot> {
        self.replicas
            .iter()
            .map(|node| node.state.snapshot())
            .collect()
    }

    /// Select the pool for one read. `AtLeastLsn` falls back when no replica has caught up (the
    /// caller may retry within its `max_wait_ms` budget).
    pub fn pick(&self, consistency: ReadConsistency) -> &PgPool {
        let round_robin = self.round_robin.fetch_add(1, Ordering::Relaxed);
        match choose_replica(&self.snapshots(), consistency, round_robin) {
            Some(index) => &self.replicas[index].pool,
            None => &self.primary,
        }
    }

    /// Refresh the watermarks when the last refresh is older than the monitor interval.
    ///
    /// The TS adapter runs a 150 ms `setInterval`; a request-driven refresh keeps the same cadence
    /// without a background task, and never runs two refreshes at once. A router without replicas
    /// does nothing, so a single-database deployment pays no extra query.
    pub async fn refresh_if_stale(&self) {
        if self.replicas.is_empty() || !self.claim_refresh() {
            return;
        }
        let _guard = RefreshGuard(&self.refreshing);
        self.refresh().await;
        self.last_refresh_ms.store(now_millis(), Ordering::Relaxed);
    }

    /// Claim the single refresh slot when the watermarks are stale.
    fn claim_refresh(&self) -> bool {
        if now_millis().saturating_sub(self.last_refresh_ms.load(Ordering::Relaxed))
            < self.monitor_interval_ms
        {
            return false;
        }
        if self.refreshing.swap(true, Ordering::AcqRel) {
            // Another reader is refreshing; its watermarks are good enough for this read.
            return false;
        }
        // A refresh may have completed between the staleness check and the claim.
        if now_millis().saturating_sub(self.last_refresh_ms.load(Ordering::Relaxed))
            < self.monitor_interval_ms
        {
            self.refreshing.store(false, Ordering::Release);
            return false;
        }
        true
    }

    /// Refresh the lag/LSN of every replica. A failed query counts as one monitor failure.
    ///
    /// Mirrors `refreshReplicaWatermarks`: a probe that returns no `pg_last_wal_replay_lsn()` only
    /// clears the failure counter, and a null replay timestamp is a zero lag (a standby that has
    /// not replayed a transaction yet).
    pub async fn refresh(&self) {
        for node in &self.replicas {
            match sqlx::query_as::<_, (Option<f64>, Option<String>)>(REPLICA_PROBE_SQL)
                .fetch_one(&node.pool)
                .await
            {
                Ok((lag, lsn)) => match lsn.as_deref().and_then(PgLsn::parse) {
                    Some(lsn) => {
                        let lag_ms = lag.map_or(0, |value| {
                            if value.is_finite() {
                                value.round().max(0.0) as i64
                            } else {
                                0
                            }
                        });
                        node.state.record_success(lag_ms, lsn);
                    }
                    None => node.state.record_healthy(),
                },
                Err(_) => node.state.record_failure(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sqlx::postgres::PgPoolOptions;

    use super::*;

    fn snapshot(lag_ms: i64, lsn: u64, healthy: bool) -> ReplicaSnapshot {
        ReplicaSnapshot {
            lag_ms,
            lsn: PgLsn(lsn),
            healthy,
        }
    }

    /// A pool that never connects: selection tests only compare identities.
    fn lazy_pool() -> PgPool {
        PgPoolOptions::new()
            .connect_lazy("postgresql://reader@127.0.0.1:5432/app")
            .expect("lazy pool")
    }

    fn node(lag_ms: i64, lsn: u64, healthy: bool) -> ReplicaNode {
        let state = ReplicaState::default();
        state.record_success(lag_ms, PgLsn(lsn));
        if !healthy {
            state.record_failure();
            state.record_failure();
        }
        ReplicaNode {
            pool: lazy_pool(),
            state: Arc::new(state),
        }
    }

    #[test]
    fn probe_sql_casts_lag_ms_to_double_precision() {
        assert!(REPLICA_PROBE_SQL.contains("::double precision"));
    }

    #[test]
    fn parses_lsn_and_orders() {
        let a = PgLsn::parse("0/16B6C50").expect("lsn");
        let b = PgLsn::parse("0/16B6C51").expect("lsn");
        assert!(a < b);
        assert_eq!(a.to_string(), "0/16B6C50");
    }

    #[test]
    fn falls_back_to_primary_when_no_replica_is_eligible() {
        let replicas = [snapshot(5_000, 10, true), snapshot(100, 5, false)];
        assert_eq!(
            choose_replica(&replicas, ReadConsistency::Replica { max_lag_ms: 2_000 }, 0),
            None
        );
        assert_eq!(choose_replica(&[], ReadConsistency::Primary, 0), None);
    }

    #[test]
    fn round_robins_eligible_replicas() {
        let replicas = [snapshot(10, 10, true), snapshot(20, 20, true)];
        assert_eq!(
            choose_replica(&replicas, ReadConsistency::Replica { max_lag_ms: 100 }, 0),
            Some(0)
        );
        assert_eq!(
            choose_replica(&replicas, ReadConsistency::Replica { max_lag_ms: 100 }, 1),
            Some(1)
        );
        assert_eq!(
            choose_replica(&replicas, ReadConsistency::Replica { max_lag_ms: 100 }, 2),
            Some(0)
        );
    }

    #[test]
    fn at_least_lsn_picks_the_lowest_lag_caught_up_replica() {
        let replicas = [
            snapshot(10, 100, true),
            snapshot(5, 200, true),
            snapshot(1, 50, true),
        ];
        assert_eq!(
            choose_replica(
                &replicas,
                ReadConsistency::AtLeastLsn {
                    lsn: PgLsn(150),
                    max_wait_ms: 500,
                },
                0
            ),
            Some(1)
        );
    }

    #[test]
    fn two_failures_mark_unhealthy_and_success_recovers() {
        let state = ReplicaState::default();
        state.record_success(5, PgLsn(1));
        assert!(state.snapshot().healthy);
        state.record_failure();
        assert!(state.snapshot().healthy);
        state.record_failure();
        assert!(!state.snapshot().healthy);
        state.record_success(5, PgLsn(2));
        assert!(state.snapshot().healthy);
    }

    #[test]
    fn a_probe_without_a_replay_lsn_keeps_the_last_watermark() {
        let state = ReplicaState::default();
        state.record_success(5, PgLsn(7));
        state.record_failure();
        state.record_healthy();
        let snapshot = state.snapshot();
        assert!(snapshot.healthy);
        assert_eq!(snapshot.lag_ms, 5);
        assert_eq!(snapshot.lsn, PgLsn(7));
    }

    #[tokio::test]
    async fn a_router_without_replicas_is_a_primary_passthrough() {
        let router = ReplicaRouter::new(lazy_pool(), Vec::new());
        assert!(!router.has_replicas());
        assert!(router.is_empty());
        assert_eq!(router.len(), 0);
        assert!(std::ptr::eq(
            router.pick(ReadConsistency::Replica { max_lag_ms: 2_000 }),
            &router.primary
        ));
        assert!(std::ptr::eq(
            router.pick(ReadConsistency::Primary),
            &router.primary
        ));
        assert!(std::ptr::eq(
            router.pick(ReadConsistency::AtLeastLsn {
                lsn: PgLsn(10),
                max_wait_ms: 250,
            }),
            &router.primary
        ));
        // No replica means no probe at all.
        router.refresh_if_stale().await;
        assert_eq!(router.last_refresh_ms(), 0);
    }

    #[tokio::test]
    async fn unhealthy_or_lagging_replicas_fall_back_to_the_primary() {
        let router = ReplicaRouter::new(lazy_pool(), vec![node(50, 10, true), node(10, 20, false)]);
        assert_eq!(router.len(), 2);
        assert!(std::ptr::eq(
            router.pick(ReadConsistency::Replica { max_lag_ms: 2_000 }),
            &router.replicas[0].pool
        ));
        assert!(std::ptr::eq(
            router.pick(ReadConsistency::Replica { max_lag_ms: 20 }),
            &router.primary
        ));
        assert!(std::ptr::eq(
            router.pick(ReadConsistency::AtLeastLsn {
                lsn: PgLsn(100),
                max_wait_ms: 250,
            }),
            &router.primary
        ));
        assert!(std::ptr::eq(
            router.pick(ReadConsistency::AtLeastLsn {
                lsn: PgLsn(5),
                max_wait_ms: 250,
            }),
            &router.replicas[0].pool
        ));
    }
}
