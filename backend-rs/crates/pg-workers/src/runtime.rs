//! Worker runtime: interval loop, jitter, singleton leadership and health.
//!
//! Port of `core-back/engine/workers/workerRuntime.ts` (loop shape) and the boot/stop rules of
//! `productionRuntime.ts`. The advisory-lock SQL lives in `pg-db::leader`; this crate depends only
//! on the [`LeaderLock`] trait so it stays testable without PostgreSQL.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use sqlx::{PgPool, Row};
use thiserror::Error;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tracing::{error, info, warn};

use crate::health::{WorkerSnapshot, WorkerState};

#[derive(Debug, Error)]
pub enum WorkerError {
    #[error("{0}")]
    Failed(String),
    #[error("leader election failed: {0}")]
    Leader(String),
    #[error("worker {0} is disabled")]
    Disabled(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerOutcome {
    Processed(u64),
    Skipped,
    Deferred,
}

#[async_trait]
pub trait Worker: Send + Sync {
    fn name(&self) -> &'static str;
    fn interval(&self) -> Duration;
    /// Singleton workers run on one node through the shared advisory lock.
    fn singleton(&self) -> bool {
        false
    }
    /// The TypeScript `BaseWorker.leaderKey` name (`worker:<ClassName>`).
    ///
    /// The advisory lock is `pgw:worker:<this>`; the TS `PgAdvisoryLeaderElection` uses the worker's
    /// TypeScript class name, so this MUST be that class name (not the shorter Rust health key) for
    /// TS and Rust to contend on the same lock while both run (cutover / worker hand-off).
    /// It defaults to [`Worker::name`], which is already the class name for most workers.
    fn leader_key(&self) -> &'static str {
        self.name()
    }
    /// Cadence for the next tick. `None` uses a jittered [`Worker::interval`].
    ///
    /// The fixed interval is jittered by ±10 % on every tick, exactly like `BaseWorker`'s
    /// `jitter(this.intervalMs, this.random)` (`workerRuntime.ts:261-264,425`), so a fleet that
    /// started together does not keep ticking in lock-step. The outbox relay (and any other worker
    /// that returns a delay here) owns its own cadence and is NOT jittered again.
    fn next_delay(&self) -> Option<Duration> {
        None
    }
    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError>;
}

/// `jitter` (`core-back/engine/workers/workerRuntime.ts:261-264`): `0.9..=1.1` of `base_ms`, at
/// least 1 ms. Deterministic for a `(worker, tick)` seed so the sequence is reproducible in a test.
#[must_use]
pub fn jitter_delay_ms(base_ms: u64, seed: u64) -> u64 {
    if base_ms == 0 {
        return 0;
    }
    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    state ^= state >> 12;
    state ^= state << 25;
    state ^= state >> 27;
    let unit = state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
    // 900..=1100 permille.
    let permille = 900 + (unit % 201);
    let scaled = base_ms.saturating_mul(permille);
    // Round to nearest millisecond (never up to a second step for a 1 ms base) and keep >= 1.
    (scaled.saturating_add(500) / 1_000).max(1)
}

/// FNV-1a of the worker name: a stable per-worker phase for [`jitter_delay_ms`].
#[must_use]
pub fn worker_seed(name: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

/// The delay before the next tick: the worker's own cadence, or its jittered interval.
#[must_use]
pub fn next_tick_delay(worker: &dyn Worker, tick: u64) -> Duration {
    match worker.next_delay() {
        Some(delay) => delay,
        None => {
            let base = u64::try_from(worker.interval().as_millis()).unwrap_or(u64::MAX);
            Duration::from_millis(jitter_delay_ms(base, worker_seed(worker.name()) ^ tick))
        }
    }
}

#[async_trait]
pub trait LeaderLock: Send + Sync {
    async fn try_acquire(&self, worker: &str) -> Result<bool, WorkerError>;
    async fn verify(&self, worker: &str) -> Result<bool, WorkerError>;
    async fn release(&self, worker: &str) -> Result<(), WorkerError>;
}

/// A lock that always succeeds. Development and tests only.
#[derive(Debug, Default)]
pub struct LocalLeaderLock;

#[async_trait]
impl LeaderLock for LocalLeaderLock {
    async fn try_acquire(&self, _worker: &str) -> Result<bool, WorkerError> {
        Ok(true)
    }
    async fn verify(&self, _worker: &str) -> Result<bool, WorkerError> {
        Ok(true)
    }
    async fn release(&self, _worker: &str) -> Result<(), WorkerError> {
        Ok(())
    }
}

pub struct WorkerContext {
    pub snapshot: WorkerSnapshot,
    pub leader: Arc<dyn LeaderLock>,
    pub tick: u64,
    pub shutdown: watch::Receiver<bool>,
    /// The `worker_controls` row of this tick, when the runtime has a control pool and the row
    /// matches the worker. Workers that own a `batch_size`/`concurrency`/`dry_run` knob read it
    /// here instead of querying the table themselves (`F2.3`).
    pub control: Option<WorkerControlSnapshot>,
}

impl WorkerContext {
    #[must_use]
    pub fn shutting_down(&self) -> bool {
        *self.shutdown.borrow()
    }

    /// The configured `batch_size`, clamped to `1..=max`.
    #[must_use]
    pub fn batch_size(&self, fallback: i64, max: i64) -> i64 {
        self.control
            .as_ref()
            .and_then(|control| control.batch_size)
            .unwrap_or(fallback)
            .clamp(1, max.max(1))
    }

    /// The configured `concurrency`, clamped to `1..=max`.
    #[must_use]
    pub fn concurrency(&self, fallback: usize, max: usize) -> usize {
        self.control
            .as_ref()
            .and_then(|control| control.concurrency)
            .unwrap_or(fallback)
            .clamp(1, max.max(1))
    }

    /// Whether the admin asked for a dry run of this worker.
    #[must_use]
    pub fn dry_run(&self) -> bool {
        self.control.as_ref().is_some_and(|control| control.dry_run)
    }
}

#[derive(Debug, Clone)]
pub struct WorkerRuntimeConfig {
    /// Maximum random-ish startup delay (0 disables). Prevents thundering herds after a deploy.
    pub jitter_ms: u64,
    /// A tick that runs longer than this logs a warning (it is not cancelled; parity with TS).
    pub slow_tick_warning: Duration,
    /// `WORKER_DISABLED` (comma list), P0-T03 on both implementations.
    pub disabled: Vec<String>,
    /// Optional DB pool for `worker_controls` dynamic hot-reload (`E-F03`).
    pub control_pool: Option<PgPool>,
}

impl Default for WorkerRuntimeConfig {
    fn default() -> Self {
        Self {
            jitter_ms: 1_000,
            slow_tick_warning: Duration::from_secs(30),
            disabled: Vec::new(),
            control_pool: None,
        }
    }
}

#[derive(Debug, Clone)]
struct WorkerControlOverride {
    stored_name: String,
    enabled: bool,
    interval_ms: Option<u64>,
    paused_until: Option<DateTime<Utc>>,
    batch_size: Option<i64>,
    concurrency: Option<usize>,
    dry_run: bool,
    version: i32,
}

/// The `worker_controls` row a worker sees on its tick (`F2.3`).
///
/// `name` is the stored name (normally `Worker::name()`, or a legacy slug that
/// [`worker_control_names`] mapped to this worker).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerControlSnapshot {
    pub name: String,
    pub enabled: bool,
    pub interval_ms: Option<u64>,
    pub batch_size: Option<i64>,
    pub concurrency: Option<usize>,
    pub dry_run: bool,
    pub paused: bool,
    pub version: i32,
}

/// The pre-rename `worker_controls` slugs and the runtime worker each one means.
///
/// The admin seed writes the runtime names; an older deployment can still hold these slugs, and the
/// runtime keeps honouring them so a control never becomes silently inert. `pg-config` carries the
/// same table for the money-critical approval guard (the two crates cannot share a constant).
pub const WORKER_CONTROL_ALIASES: [(&str, &str); 9] = [
    ("outbox-relay", "OutboxRelayWorker"),
    ("ledger-checkpoint", "LedgerCheckpoint"),
    ("ledger-invariants", "LedgerInvariant"),
    ("expiry-sweeper", "ExpirySweeper"),
    ("poll-worker", "Poll"),
    ("merchant-webhook", "MerchantWebhookWorker"),
    ("reconciliation-worker", "BackgroundJobWorker"),
    ("notification-worker", "OutboxNotificationWorker"),
    ("retention-worker", "RetentionWorker"),
];

/// Every stored name that identifies `worker` (its runtime name, its TS class name and any legacy
/// slug).
#[must_use]
pub fn worker_control_names(name: &str, leader_key: &str) -> Vec<String> {
    let mut names = vec![name.to_owned(), leader_key.to_owned()];
    for (slug, worker) in WORKER_CONTROL_ALIASES {
        if worker == name || worker == leader_key {
            names.push(slug.to_owned());
        }
    }
    names.sort_unstable();
    names.dedup();
    names
}

/// The runtime worker a legacy slug means.
#[must_use]
pub fn canonical_control_name(name: &str) -> Option<&'static str> {
    WORKER_CONTROL_ALIASES
        .iter()
        .find(|(slug, _)| slug.eq_ignore_ascii_case(name.trim()))
        .map(|(_, worker)| *worker)
}

const WORKER_CONTROL_CACHE_TTL: Duration = Duration::from_secs(5);

struct CachedControlTable {
    fetched_at: Instant,
    rows: HashMap<String, WorkerControlOverride>,
}

/// Shared 5-second cache of `worker_controls` rows across all workers in a runtime.
pub struct WorkerControlCache {
    pool: PgPool,
    ttl: Duration,
    state: tokio::sync::RwLock<Option<CachedControlTable>>,
    refresh_lock: tokio::sync::Mutex<()>,
}

impl WorkerControlCache {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self::with_ttl(pool, WORKER_CONTROL_CACHE_TTL)
    }

    #[must_use]
    pub fn with_ttl(pool: PgPool, ttl: Duration) -> Self {
        Self {
            pool,
            ttl,
            state: tokio::sync::RwLock::new(None),
            refresh_lock: tokio::sync::Mutex::new(()),
        }
    }

    async fn get(
        &self,
        name: &str,
        candidate_names_lower: &[String],
    ) -> Option<WorkerControlOverride> {
        {
            let guard = self.state.read().await;
            if let Some(table) = guard.as_ref() {
                if table.fetched_at.elapsed() < self.ttl {
                    return lookup_control(&table.rows, name, candidate_names_lower);
                }
            }
        }
        let _refresh = self.refresh_lock.lock().await;
        {
            let guard = self.state.read().await;
            if let Some(table) = guard.as_ref() {
                if table.fetched_at.elapsed() < self.ttl {
                    return lookup_control(&table.rows, name, candidate_names_lower);
                }
            }
        }
        let rows = fetch_all_worker_controls(&self.pool).await?;
        let found = lookup_control(&rows, name, candidate_names_lower);
        let mut guard = self.state.write().await;
        *guard = Some(CachedControlTable {
            fetched_at: Instant::now(),
            rows,
        });
        found
    }
}

fn lookup_control(
    rows: &HashMap<String, WorkerControlOverride>,
    name: &str,
    candidate_names_lower: &[String],
) -> Option<WorkerControlOverride> {
    let exact_lower = name.to_ascii_lowercase();
    if let Some(entry) = rows.get(&exact_lower) {
        if entry.stored_name == name {
            return Some(entry.clone());
        }
    }
    for candidate in candidate_names_lower {
        if let Some(entry) = rows.get(candidate) {
            return Some(entry.clone());
        }
    }
    None
}

fn parse_worker_control_row(row: &sqlx::postgres::PgRow) -> Option<WorkerControlOverride> {
    let enabled: bool = row.try_get("enabled").ok()?;
    let stored_name: String = row.try_get("name").ok()?;
    let interval_ms: Option<i32> = row.try_get("interval_ms").ok();
    let batch_size: Option<i32> = row.try_get("batch_size").ok();
    let concurrency: Option<i32> = row.try_get("concurrency").ok();
    let paused_until: Option<DateTime<Utc>> = row.try_get("paused_until").ok().flatten();
    Some(WorkerControlOverride {
        stored_name,
        enabled,
        interval_ms: interval_ms
            .and_then(|v| u64::try_from(v).ok())
            .filter(|v| *v >= 100),
        paused_until,
        batch_size: batch_size.map(i64::from).filter(|v| *v > 0),
        concurrency: concurrency
            .and_then(|v| usize::try_from(v).ok())
            .filter(|v| *v > 0),
        dry_run: row.try_get("dry_run").unwrap_or(false),
        version: row.try_get("version").unwrap_or(1),
    })
}

async fn fetch_all_worker_controls(
    pool: &PgPool,
) -> Option<HashMap<String, WorkerControlOverride>> {
    let rows = sqlx::query(
        "SELECT name, enabled, interval_ms, batch_size, concurrency, dry_run, paused_until, version
           FROM worker_controls",
    )
    .fetch_all(pool)
    .await
    .ok()?;
    let mut map = HashMap::with_capacity(rows.len());
    for row in &rows {
        if let Some(entry) = parse_worker_control_row(row) {
            map.insert(entry.stored_name.to_ascii_lowercase(), entry);
        }
    }
    Some(map)
}

impl WorkerControlOverride {
    fn snapshot(&self, stored_name: &str, now: DateTime<Utc>) -> WorkerControlSnapshot {
        WorkerControlSnapshot {
            name: stored_name.to_owned(),
            enabled: self.enabled,
            interval_ms: self.interval_ms,
            batch_size: self.batch_size,
            concurrency: self.concurrency,
            dry_run: self.dry_run,
            paused: self.paused_until.is_some_and(|until| until > now),
            version: self.version,
        }
    }
}

/// Owns the worker tasks and their health registry.
pub struct WorkerRuntime {
    workers: Vec<Arc<dyn Worker>>,
    snapshot: WorkerSnapshot,
    leader: Arc<dyn LeaderLock>,
    config: WorkerRuntimeConfig,
    shutdown_tx: watch::Sender<bool>,
    shutdown_rx: watch::Receiver<bool>,
}

impl WorkerRuntime {
    #[must_use]
    pub fn new(
        workers: Vec<Arc<dyn Worker>>,
        leader: Arc<dyn LeaderLock>,
        config: WorkerRuntimeConfig,
    ) -> Self {
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let snapshot = WorkerSnapshot::new();
        for worker in &workers {
            let mut state = WorkerState::new(worker.name(), worker.singleton());
            state.interval_ms = worker.interval().as_millis() as u64;
            if config.disabled.iter().any(|name| name == worker.name()) {
                state.running = false;
            }
            snapshot.register(state);
        }
        Self {
            workers,
            snapshot,
            leader,
            config,
            shutdown_tx,
            shutdown_rx,
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> WorkerSnapshot {
        self.snapshot.clone()
    }

    pub fn spawn(self) -> WorkerHandle {
        let WorkerRuntime {
            workers,
            snapshot,
            leader,
            config,
            shutdown_tx,
            shutdown_rx,
        } = self;
        let control_cache = config
            .control_pool
            .clone()
            .map(|pool| Arc::new(WorkerControlCache::new(pool)));
        let mut tasks = JoinSet::new();
        for (index, worker) in workers.into_iter().enumerate() {
            let snapshot = snapshot.clone();
            let leader = leader.clone();
            let config = config.clone();
            let control_cache = control_cache.clone();
            let mut shutdown = shutdown_rx.clone();
            tasks.spawn(async move {
                let jitter = if config.jitter_ms == 0 {
                    0
                } else {
                    (index as u64 * 2_654_435_761 + worker.name().len() as u64) % config.jitter_ms
                };
                if jitter > 0 {
                    tokio::time::sleep(Duration::from_millis(jitter)).await;
                }
                let disabled = config.disabled.iter().any(|name| name == worker.name());
                snapshot.set_running(worker.name(), !disabled);
                if disabled {
                    info!(worker = worker.name(), "worker disabled by WORKER_DISABLED");
                    return;
                }
                let control_names_lower: Vec<String> =
                    worker_control_names(worker.name(), worker.leader_key())
                        .into_iter()
                        .map(|n| n.to_ascii_lowercase())
                        .collect();
                let mut tick = 0_u64;
                loop {
                    if *shutdown.borrow() {
                        break;
                    }
                    let control = match &control_cache {
                        Some(cache) => cache.get(worker.name(), &control_names_lower).await,
                        None => None,
                    };
                    let override_interval = control
                        .as_ref()
                        .and_then(|c| c.interval_ms)
                        .map(Duration::from_millis);
                    // The health/staleness registry must see the EFFECTIVE cadence (the
                    // `worker_controls` override when present, otherwise the worker default), not
                    // the interval it was constructed with. Otherwise `worker_stale` uses the
                    // initial interval after an admin changes it.
                    let effective_interval = override_interval.unwrap_or_else(|| worker.interval());
                    snapshot.set_interval(
                        worker.name(),
                        u64::try_from(effective_interval.as_millis()).unwrap_or(u64::MAX),
                    );
                    let mut snapshot_control = None;
                    if let Some(ref ctrl) = control {
                        let now = Utc::now();
                        let paused = ctrl.paused_until.is_some_and(|until| until > now);
                        snapshot_control = Some(ctrl.snapshot(&ctrl.stored_name, now));
                        if !ctrl.enabled || paused {
                            snapshot.set_running(worker.name(), false);
                            // Re-read a paused/disabled control promptly even when the row carries a
                            // long interval: a 24 h worker must resume within seconds of an admin
                            // re-enable, not after its next scheduled run.
                            let sleep_for = override_interval
                                .unwrap_or_else(|| worker.interval())
                                .min(Duration::from_secs(1));
                            if sleep_or_shutdown(&mut shutdown, sleep_for).await {
                                break;
                            }
                            continue;
                        }
                        snapshot.set_running(worker.name(), true);
                    }
                    tick += 1;
                    let leader_key = worker.leader_key();
                    if worker.singleton() {
                        match leader.try_acquire(leader_key).await {
                            Ok(true) => snapshot.set_leader(worker.name(), true),
                            Ok(false) => {
                                snapshot.set_leader(worker.name(), false);
                                if sleep_or_shutdown(&mut shutdown, worker.interval()).await {
                                    break;
                                }
                                continue;
                            }
                            Err(error) => {
                                snapshot.record_failure(worker.name(), &error.to_string());
                                warn!(worker = worker.name(), %error, "leader election failed");
                                if sleep_or_shutdown(&mut shutdown, worker.interval()).await {
                                    break;
                                }
                                continue;
                            }
                        }
                    }
                    snapshot.record_start(worker.name(), Utc::now());
                    let started = std::time::Instant::now();
                    let ctx = WorkerContext {
                        snapshot: snapshot.clone(),
                        leader: leader.clone(),
                        tick,
                        shutdown: shutdown.clone(),
                        control: snapshot_control.clone(),
                    };
                    let result = std::panic::AssertUnwindSafe(worker.tick(&ctx))
                        .catch_unwind()
                        .await;
                    let duration = started.elapsed();
                    match result {
                        Ok(Ok(outcome)) => {
                            let processed = match outcome {
                                WorkerOutcome::Processed(count) => Some(count),
                                WorkerOutcome::Skipped | WorkerOutcome::Deferred => None,
                            };
                            snapshot.record_success_with(
                                worker.name(),
                                Utc::now(),
                                duration,
                                processed,
                            );
                            if duration > config.slow_tick_warning {
                                warn!(
                                    worker = worker.name(),
                                    duration_ms = duration.as_millis() as u64,
                                    ?outcome,
                                    "slow worker tick"
                                );
                            }
                        }
                        Ok(Err(error)) => {
                            snapshot.record_failure_at(
                                worker.name(),
                                &error.to_string(),
                                Utc::now(),
                            );
                            error!(worker = worker.name(), %error, "worker tick failed");
                        }
                        Err(_) => {
                            snapshot.record_failure_at(
                                worker.name(),
                                "worker tick panicked",
                                Utc::now(),
                            );
                            error!(worker = worker.name(), "worker tick panicked");
                        }
                    }
                    let delay = match worker.next_delay() {
                        Some(delay) => delay,
                        None => match override_interval {
                            Some(base) => Duration::from_millis(jitter_delay_ms(
                                base.as_millis() as u64,
                                worker_seed(worker.name()) ^ tick,
                            )),
                            None => next_tick_delay(worker.as_ref(), tick),
                        },
                    };
                    if sleep_or_shutdown(&mut shutdown, delay).await {
                        break;
                    }
                }
                if worker.singleton() {
                    let _ = leader.release(worker.leader_key()).await;
                }
                snapshot.set_running(worker.name(), false);
            });
        }
        WorkerHandle {
            tasks,
            shutdown_tx,
            snapshot,
        }
    }
}

async fn sleep_or_shutdown(shutdown: &mut watch::Receiver<bool>, duration: Duration) -> bool {
    tokio::select! {
        () = tokio::time::sleep(duration) => *shutdown.borrow(),
        result = shutdown.changed() => result.is_err() || *shutdown.borrow(),
    }
}

/// Handle used by `main` to stop workers before closing pools.
pub struct WorkerHandle {
    tasks: JoinSet<()>,
    shutdown_tx: watch::Sender<bool>,
    snapshot: WorkerSnapshot,
}

impl WorkerHandle {
    #[must_use]
    pub fn snapshot(&self) -> WorkerSnapshot {
        self.snapshot.clone()
    }

    /// Signal shutdown and wait for every worker's current tick.
    pub async fn shutdown(mut self) {
        let _ = self.shutdown_tx.send(true);
        while self.tasks.join_next().await.is_some() {}
    }

    /// Signal shutdown without waiting (graceful shutdown timeout path).
    pub fn request_shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
    }

    pub async fn join(mut self) {
        while self.tasks.join_next().await.is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct CountingWorker {
        name: &'static str,
        ticks: Arc<AtomicU64>,
    }

    #[async_trait]
    impl Worker for CountingWorker {
        fn name(&self) -> &'static str {
            self.name
        }
        fn interval(&self) -> Duration {
            Duration::from_millis(10)
        }
        async fn tick(&self, _ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
            self.ticks.fetch_add(1, Ordering::SeqCst);
            Ok(WorkerOutcome::Processed(1))
        }
    }

    #[tokio::test]
    async fn runs_and_stops() {
        let ticks = Arc::new(AtomicU64::new(0));
        let runtime = WorkerRuntime::new(
            vec![Arc::new(CountingWorker {
                name: "TestWorker",
                ticks: ticks.clone(),
            })],
            Arc::new(LocalLeaderLock),
            WorkerRuntimeConfig {
                jitter_ms: 0,
                ..WorkerRuntimeConfig::default()
            },
        );
        let snapshot = runtime.snapshot();
        let handle = runtime.spawn();
        tokio::time::sleep(Duration::from_millis(50)).await;
        handle.shutdown().await;
        assert!(ticks.load(Ordering::SeqCst) >= 1);
        assert!(!snapshot.get("TestWorker").expect("state").running);
    }

    #[tokio::test]
    async fn disabled_workers_do_not_tick() {
        let ticks = Arc::new(AtomicU64::new(0));
        let runtime = WorkerRuntime::new(
            vec![Arc::new(CountingWorker {
                name: "DisabledWorker",
                ticks: ticks.clone(),
            })],
            Arc::new(LocalLeaderLock),
            WorkerRuntimeConfig {
                jitter_ms: 0,
                disabled: vec!["DisabledWorker".to_owned()],
                ..WorkerRuntimeConfig::default()
            },
        );
        let handle = runtime.spawn();
        tokio::time::sleep(Duration::from_millis(30)).await;
        handle.shutdown().await;
        assert_eq!(ticks.load(Ordering::SeqCst), 0);
    }

    struct FixedIntervalWorker {
        name: &'static str,
        interval: Duration,
        custom: Option<Duration>,
    }

    #[async_trait]
    impl Worker for FixedIntervalWorker {
        fn name(&self) -> &'static str {
            self.name
        }
        fn interval(&self) -> Duration {
            self.interval
        }
        fn next_delay(&self) -> Option<Duration> {
            self.custom
        }
        async fn tick(&self, _ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
            Ok(WorkerOutcome::Skipped)
        }
    }

    #[test]
    fn the_interval_jitter_stays_inside_ten_percent() {
        let base = 5_000_u64;
        for tick in 0..500_u64 {
            let delay = jitter_delay_ms(base, worker_seed("Poll") ^ tick);
            assert!(
                (4_500..=5_500).contains(&delay),
                "tick {tick} produced {delay} ms"
            );
        }
        assert_eq!(jitter_delay_ms(0, 1), 0);
        assert_eq!(jitter_delay_ms(1, 1).max(1), 1);
        // The same seed always gives the same delay (reproducible ticks).
        assert_eq!(jitter_delay_ms(1_234, 42), jitter_delay_ms(1_234, 42));
    }

    #[test]
    fn a_worker_with_its_own_cadence_is_not_jittered_twice() {
        let custom = FixedIntervalWorker {
            name: "OutboxRelayWorker",
            interval: Duration::from_millis(250),
            custom: Some(Duration::from_millis(2_000)),
        };
        assert_eq!(
            next_tick_delay(&custom, 9),
            Duration::from_millis(2_000),
            "the adaptive relay delay is used as is"
        );
        let fixed = FixedIntervalWorker {
            name: "Poll",
            interval: Duration::from_millis(5_000),
            custom: None,
        };
        let delay = next_tick_delay(&fixed, 3).as_millis() as u64;
        assert!((4_500..=5_500).contains(&delay), "{delay}");
    }

    #[derive(Default)]
    struct RecordingLeader {
        acquired: std::sync::Mutex<Vec<String>>,
        verified: std::sync::Mutex<Vec<String>>,
        released: std::sync::Mutex<Vec<String>>,
    }

    #[async_trait]
    impl LeaderLock for RecordingLeader {
        async fn try_acquire(&self, worker: &str) -> Result<bool, WorkerError> {
            self.acquired.lock().expect("lock").push(worker.to_owned());
            Ok(true)
        }
        async fn verify(&self, worker: &str) -> Result<bool, WorkerError> {
            self.verified.lock().expect("lock").push(worker.to_owned());
            Ok(true)
        }
        async fn release(&self, worker: &str) -> Result<(), WorkerError> {
            self.released.lock().expect("lock").push(worker.to_owned());
            Ok(())
        }
    }

    struct RenamedWorker;

    #[async_trait]
    impl Worker for RenamedWorker {
        fn name(&self) -> &'static str {
            "LedgerInvariant"
        }
        fn leader_key(&self) -> &'static str {
            "LedgerInvariantWorker"
        }
        fn interval(&self) -> Duration {
            Duration::from_millis(10)
        }
        fn singleton(&self) -> bool {
            true
        }
        async fn tick(&self, _ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
            Ok(WorkerOutcome::Skipped)
        }
    }

    #[test]
    fn the_control_alias_table_maps_every_legacy_slug_to_a_runtime_worker() {
        for (slug, worker) in WORKER_CONTROL_ALIASES {
            assert_eq!(canonical_control_name(slug), Some(worker));
            let names = worker_control_names(worker, worker);
            assert!(names.iter().any(|name| name == slug), "{worker} -> {slug}");
            assert!(names.iter().any(|name| name == worker));
        }
        assert_eq!(canonical_control_name("OutboxRelayWorker"), None);
        // A worker without a legacy slug still matches its own name once.
        let names = worker_control_names("AmlMonitoringWorker", "AmlMonitoringWorker");
        assert_eq!(names, vec!["AmlMonitoringWorker".to_owned()]);
    }

    #[test]
    fn the_control_snapshot_exposes_the_admin_knobs() {
        let override_row = WorkerControlOverride {
            stored_name: "MerchantWebhookWorker".to_owned(),
            enabled: true,
            interval_ms: Some(5_000),
            paused_until: None,
            batch_size: Some(250),
            concurrency: Some(16),
            dry_run: true,
            version: 7,
        };
        let snapshot = override_row.snapshot(&override_row.stored_name, Utc::now());
        assert_eq!(snapshot.name, "MerchantWebhookWorker");
        assert_eq!(snapshot.interval_ms, Some(5_000));
        assert_eq!(snapshot.batch_size, Some(250));
        assert_eq!(snapshot.concurrency, Some(16));
        assert!(snapshot.dry_run);
        assert!(!snapshot.paused);
        assert_eq!(snapshot.version, 7);
    }

    #[test]
    fn the_context_clamps_the_control_knobs() {
        let (_shutdown_tx, shutdown) = watch::channel(false);
        let ctx = WorkerContext {
            snapshot: WorkerSnapshot::new(),
            leader: Arc::new(LocalLeaderLock),
            tick: 1,
            shutdown,
            control: Some(WorkerControlSnapshot {
                name: "TestWorker".to_owned(),
                enabled: true,
                interval_ms: None,
                batch_size: Some(0),
                concurrency: Some(0),
                dry_run: false,
                paused: false,
                version: 1,
            }),
        };
        // A zero is not a usable batch size: the fallback is used and the max is enforced.
        assert_eq!(ctx.batch_size(50, 1_000), 1, "clamped to the minimum");
        assert_eq!(ctx.concurrency(8, 64), 1);
        assert!(!ctx.dry_run());
        let bare = WorkerContext {
            snapshot: WorkerSnapshot::new(),
            leader: Arc::new(LocalLeaderLock),
            tick: 1,
            shutdown: watch::channel(false).1,
            control: None,
        };
        assert_eq!(bare.batch_size(50, 1_000), 50);
        assert_eq!(bare.concurrency(8, 64), 8);
        assert!(!bare.dry_run());
    }

    /// The control hot-reload contract: a row seeded under a runtime/legacy name pauses the worker
    /// and its `interval_ms` is honoured.
    ///
    /// Skipped without a database; `REQUIRE_DB_TESTS=1` turns the skip into a failure.
    #[tokio::test]
    async fn a_worker_control_row_pauses_the_worker_and_changes_its_interval() {
        let Some(pool) = control_test_pool().await else {
            return;
        };
        let control_name = "TestControlWorker".to_owned();
        let _ = sqlx::query("DELETE FROM worker_controls WHERE name = $1")
            .bind(&control_name)
            .execute(&pool)
            .await;
        let inserted = sqlx::query(
            "INSERT INTO worker_controls (name, enabled, interval_ms, batch_size, concurrency, dry_run, version)
             VALUES ($1, false, 1000000, 10, 1, false, 1)",
        )
        .bind(&control_name)
        .execute(&pool)
        .await;
        if inserted.is_err() {
            // The shared test database may predate the Evolution migration.
            eprintln!("skip: worker_controls is not available");
            return;
        }

        let ticks = Arc::new(AtomicU64::new(0));
        let runtime = WorkerRuntime::new(
            vec![Arc::new(CountingWorker {
                name: "TestControlWorker",
                ticks: ticks.clone(),
            })],
            Arc::new(LocalLeaderLock),
            WorkerRuntimeConfig {
                jitter_ms: 0,
                control_pool: Some(pool.clone()),
                ..WorkerRuntimeConfig::default()
            },
        );
        let handle = runtime.spawn();
        tokio::time::sleep(Duration::from_millis(90)).await;
        assert_eq!(
            ticks.load(Ordering::SeqCst),
            0,
            "a disabled control row must pause the worker"
        );

        // Enabled with a short interval: the admin interval overrides the worker's 10 ms default
        // on the next control read.
        let _ = sqlx::query(
            "UPDATE worker_controls SET enabled = true, interval_ms = 100 WHERE name = $1",
        )
        .bind(&control_name)
        .execute(&pool)
        .await;
        // The control cache refreshes every 5 seconds, so allow one cache window plus tick interval.
        tokio::time::sleep(Duration::from_millis(5_300)).await;
        let after_enable = ticks.load(Ordering::SeqCst);
        assert!(
            after_enable >= 1,
            "the worker must resume when its control row is enabled (observed {after_enable})"
        );

        // Disabled again: the tick count must freeze once the cache refreshes.
        let _ = sqlx::query("UPDATE worker_controls SET enabled = false WHERE name = $1")
            .bind(&control_name)
            .execute(&pool)
            .await;
        tokio::time::sleep(Duration::from_millis(5_200)).await;
        let frozen = ticks.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(
            ticks.load(Ordering::SeqCst),
            frozen,
            "a disabled control row must pause the worker again"
        );
        handle.shutdown().await;
        let _ = sqlx::query("DELETE FROM worker_controls WHERE name = $1")
            .bind(&control_name)
            .execute(&pool)
            .await;
    }

    async fn control_test_pool() -> Option<PgPool> {
        let url = std::env::var("DATABASE_URL").ok();
        let Some(url) = url else {
            eprintln!("skip: DATABASE_URL is not set");
            assert_ne!(
                std::env::var("REQUIRE_DB_TESTS").as_deref(),
                Ok("1"),
                "REQUIRE_DB_TESTS=1 but DATABASE_URL is unset"
            );
            return None;
        };
        match PgPool::connect(&url).await {
            Ok(pool) => Some(pool),
            Err(error) => {
                eprintln!("skip: cannot connect to the test database: {error}");
                assert_ne!(
                    std::env::var("REQUIRE_DB_TESTS").as_deref(),
                    Ok("1"),
                    "REQUIRE_DB_TESTS=1 but the database is unreachable"
                );
                None
            }
        }
    }

    #[tokio::test]
    async fn singleton_locks_use_the_typescript_leader_key() {
        let leader = Arc::new(RecordingLeader::default());
        let runtime = WorkerRuntime::new(
            vec![Arc::new(RenamedWorker)],
            leader.clone(),
            WorkerRuntimeConfig {
                jitter_ms: 0,
                ..WorkerRuntimeConfig::default()
            },
        );
        let handle = runtime.spawn();
        tokio::time::sleep(Duration::from_millis(25)).await;
        handle.shutdown().await;
        let acquired = leader.acquired.lock().expect("lock").clone();
        assert!(
            acquired.iter().all(|key| key == "LedgerInvariantWorker"),
            "TS and Rust must contend on `worker:<ClassName>`: {acquired:?}"
        );
        assert!(!acquired.is_empty());
        let verified = leader.verified.lock().expect("lock").clone();
        assert!(
            verified.is_empty(),
            "try_acquire returning Ok(true) should skip immediate verify: {verified:?}"
        );
        let released = leader.released.lock().expect("lock").clone();
        assert!(released.contains(&"LedgerInvariantWorker".to_owned()));
    }

    #[test]
    fn lookup_control_prefers_exact_name_over_alias() {
        let mut rows = HashMap::new();
        rows.insert(
            "outbox-relay".to_owned(),
            WorkerControlOverride {
                stored_name: "outbox-relay".to_owned(),
                enabled: false,
                interval_ms: Some(1_000),
                paused_until: None,
                batch_size: None,
                concurrency: None,
                dry_run: false,
                version: 1,
            },
        );
        rows.insert(
            "outboxrelayworker".to_owned(),
            WorkerControlOverride {
                stored_name: "OutboxRelayWorker".to_owned(),
                enabled: true,
                interval_ms: Some(250),
                paused_until: None,
                batch_size: Some(50),
                concurrency: None,
                dry_run: false,
                version: 2,
            },
        );
        let candidates: Vec<String> =
            worker_control_names("OutboxRelayWorker", "OutboxRelayWorker")
                .into_iter()
                .map(|n| n.to_ascii_lowercase())
                .collect();
        let found = lookup_control(&rows, "OutboxRelayWorker", &candidates).expect("found");
        assert_eq!(found.stored_name, "OutboxRelayWorker");
        assert!(found.enabled);
    }
}
