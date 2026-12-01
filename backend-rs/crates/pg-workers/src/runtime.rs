//! Worker runtime: interval loop, jitter, singleton leadership and health.
//!
//! Port of `core-back/engine/workers/workerRuntime.ts` (loop shape) and the boot/stop rules of
//! `productionRuntime.ts`. The advisory-lock SQL lives in `pg-db::leader`; this crate depends only
//! on the [`LeaderLock`] trait so it stays testable without PostgreSQL.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use futures_util::FutureExt;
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
}

impl WorkerContext {
    #[must_use]
    pub fn shutting_down(&self) -> bool {
        *self.shutdown.borrow()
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
}

impl Default for WorkerRuntimeConfig {
    fn default() -> Self {
        Self {
            jitter_ms: 1_000,
            slow_tick_warning: Duration::from_secs(30),
            disabled: Vec::new(),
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
        let mut tasks = JoinSet::new();
        for (index, worker) in workers.into_iter().enumerate() {
            let snapshot = snapshot.clone();
            let leader = leader.clone();
            let config = config.clone();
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
                let mut tick = 0_u64;
                loop {
                    if *shutdown.borrow() {
                        break;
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
                    // Re-prove ownership every tick; fail closed without running.
                    if worker.singleton() {
                        match leader.verify(leader_key).await {
                            Ok(true) => {}
                            Ok(false) | Err(_) => {
                                snapshot.set_leader(worker.name(), false);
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
                    let delay = next_tick_delay(worker.as_ref(), tick);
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
        released: std::sync::Mutex<Vec<String>>,
    }

    #[async_trait]
    impl LeaderLock for RecordingLeader {
        async fn try_acquire(&self, worker: &str) -> Result<bool, WorkerError> {
            self.acquired.lock().expect("lock").push(worker.to_owned());
            Ok(true)
        }
        async fn verify(&self, _worker: &str) -> Result<bool, WorkerError> {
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
        let released = leader.released.lock().expect("lock").clone();
        assert!(released.contains(&"LedgerInvariantWorker".to_owned()));
    }
}
