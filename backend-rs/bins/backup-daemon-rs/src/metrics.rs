//! S-OPS-02: Prometheus text on a loopback-only `/metrics` listener for `backup-daemon-rs`
//! (additive, Rust only; metric contract defined in `pg-deploy-plan/src/observability.rs`).
//!
//! The listener is the shared [`pg_http::metrics::LoopbackMetricsServer`] (one background thread,
//! `GET`/`HEAD /metrics`, 404/405/400 for everything else), configured by the same `METRICS_BIND`
//! variable as every other Rust service and read through [`crate::config::Config`] so `.env` and
//! systemd credentials work. It is disabled unless the variable is set and a non-loopback address is
//! refused before a socket is opened:
//!
//! ```text
//! METRICS_BIND_NOT_LOOPBACK: 0.0.0.0:9102 is not a loopback address
//! ```
//!
//! The exposition registry is this crate's own [`Metrics`]: service HTTP counters (fed by
//! [`record_request`] from [`crate::server`]) plus backup/WAL gauges refreshed from the
//! [`CatalogStore`] and [`BackupEngine::wal_status`] on every scrape. All values are lock-free
//! (`AtomicU64`) and a refresh never blocks on disk or a subprocess.
//!
//! Wiring lives in [`crate::server::serve_with_options`] (start after the service and readiness
//! listeners, shut down with the server) and in `server::dispatch` (one [`record_request`] per HTTP
//! answer, including the 403 and 413 paths). The socket and thread are independent of the mTLS
//! listener; because the setting is explicit, an invalid or already-bound address fails the daemon
//! at boot instead of silently serving without metrics.

#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use chrono::{DateTime, Utc};
use pg_http::metrics::LoopbackMetricsServer;
use serde_json::Value;

use crate::catalog::{BackupRun, CatalogStore};
use crate::engine::{BackupEngine, WalHealth};
use crate::wal_archive::{WalArchive, WalTrackerState};
use crate::wal_streamer::{WalStreamer, WalStreamerStatus};

/// Why the metrics listener could not start and the environment key that configures it (shared with
/// every other Rust service).
pub use pg_http::metrics::{MetricsBindError, METRICS_BIND_ENV};

/// Sentinel stored in atomic gauges that have not been observed yet.
const UNSET_GAUGE: u64 = u64::MAX;

/// Parse and enforce the loopback-only rule with the shared implementation.
///
/// # Errors
/// [`MetricsBindError::Invalid`] for a non-socket address (including `localhost`) and
/// [`MetricsBindError::NotLoopback`] for a non-loopback IP literal.
pub fn ensure_loopback(bind: &str) -> Result<SocketAddr, MetricsBindError> {
    pg_http::metrics::validate_loopback_bind(bind)
}

/// Process-global lock-free metrics registry for `backup-daemon-rs`.
#[derive(Debug)]
pub struct Metrics {
    started: Instant,
    requests_total: AtomicU64,
    responses_2xx: AtomicU64,
    responses_3xx: AtomicU64,
    responses_4xx: AtomicU64,
    responses_5xx: AtomicU64,
    last_success_age_all: AtomicU64,
    last_success_age_postgres_core: AtomicU64,
    last_success_age_audit_db: AtomicU64,
    last_success_age_redis: AtomicU64,
    wal_archive_lag_seconds: AtomicU64,
    wal_streamers_running: AtomicU64,
    wal_streamer_restarts: AtomicU64,
    wal_streamer_swept: AtomicU64,
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

impl Metrics {
    /// Create a fresh zeroed registry with unset backup/WAL age gauges.
    #[must_use]
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
            requests_total: AtomicU64::new(0),
            responses_2xx: AtomicU64::new(0),
            responses_3xx: AtomicU64::new(0),
            responses_4xx: AtomicU64::new(0),
            responses_5xx: AtomicU64::new(0),
            last_success_age_all: AtomicU64::new(UNSET_GAUGE),
            last_success_age_postgres_core: AtomicU64::new(UNSET_GAUGE),
            last_success_age_audit_db: AtomicU64::new(UNSET_GAUGE),
            last_success_age_redis: AtomicU64::new(UNSET_GAUGE),
            wal_archive_lag_seconds: AtomicU64::new(UNSET_GAUGE),
            wal_streamers_running: AtomicU64::new(0),
            wal_streamer_restarts: AtomicU64::new(0),
            wal_streamer_swept: AtomicU64::new(0),
        }
    }

    fn target_age_slot(&self, target: &str) -> Option<&AtomicU64> {
        match target {
            "all" => Some(&self.last_success_age_all),
            "postgres_core" => Some(&self.last_success_age_postgres_core),
            "audit_db" => Some(&self.last_success_age_audit_db),
            "redis" => Some(&self.last_success_age_redis),
            _ => None,
        }
    }

    /// Record one finished HTTP response by status code.
    pub fn observe(&self, status: u16) {
        self.requests_total.fetch_add(1, Ordering::Relaxed);
        match status {
            200..=299 => &self.responses_2xx,
            300..=399 => &self.responses_3xx,
            400..=499 => &self.responses_4xx,
            _ => &self.responses_5xx,
        }
        .fetch_add(1, Ordering::Relaxed);
    }

    /// Set `pg_backup_last_success_age_seconds{target}` for a known backup target.
    ///
    /// Returns `false` and ignores unknown target names so metric cardinality stays bounded.
    pub fn set_backup_last_success_age_seconds(&self, target: &str, age_seconds: u64) -> bool {
        let Some(slot) = self.target_age_slot(target) else {
            return false;
        };
        slot.store(age_seconds.min(UNSET_GAUGE - 1), Ordering::Relaxed);
        true
    }

    /// Clear `pg_backup_last_success_age_seconds{target}` back to unset.
    pub fn clear_backup_last_success_age_seconds(&self, target: &str) -> bool {
        let Some(slot) = self.target_age_slot(target) else {
            return false;
        };
        slot.store(UNSET_GAUGE, Ordering::Relaxed);
        true
    }

    /// Read the currently recorded `pg_backup_last_success_age_seconds{target}` value.
    #[must_use]
    pub fn backup_last_success_age_seconds(&self, target: &str) -> Option<u64> {
        let value = self.target_age_slot(target)?.load(Ordering::Relaxed);
        (value != UNSET_GAUGE).then_some(value)
    }

    /// Set `pg_wal_archive_lag_seconds`.
    pub fn set_wal_archive_lag_seconds(&self, lag_seconds: u64) {
        self.wal_archive_lag_seconds
            .store(lag_seconds.min(UNSET_GAUGE - 1), Ordering::Relaxed);
    }

    /// Clear `pg_wal_archive_lag_seconds` back to unset.
    pub fn clear_wal_archive_lag_seconds(&self) {
        self.wal_archive_lag_seconds
            .store(UNSET_GAUGE, Ordering::Relaxed);
    }

    /// Read the currently recorded `pg_wal_archive_lag_seconds` value.
    #[must_use]
    pub fn wal_archive_lag_seconds(&self) -> Option<u64> {
        let value = self.wal_archive_lag_seconds.load(Ordering::Relaxed);
        (value != UNSET_GAUGE).then_some(value)
    }

    /// Set aggregate WAL streamer supervisor gauges atomically.
    pub fn set_wal_streamer_metrics(&self, running: u64, restarts: u64, swept: u64) {
        self.wal_streamers_running.store(running, Ordering::Relaxed);
        self.wal_streamer_restarts
            .store(restarts, Ordering::Relaxed);
        self.wal_streamer_swept.store(swept, Ordering::Relaxed);
    }

    /// Refresh `pg_backup_last_success_age_seconds` from a slice of catalog runs without blocking.
    ///
    /// For each known target (`all`, `postgres_core`, `audit_db`, `redis`), selects the newest
    /// `PASSED` run (using `completed_at`, falling back to `started_at`). Targets with no passing
    /// run are cleared to unset so Prometheus rules do not receive a misleading zero.
    pub fn refresh_from_runs(&self, runs: &[BackupRun], now: DateTime<Utc>) {
        let mut newest: [Option<DateTime<Utc>>; 4] = [None; 4];
        for run in runs {
            if run.status != "PASSED" {
                continue;
            }
            let Some(index) = target_index(&run.target) else {
                continue;
            };
            let timestamp = run
                .completed_at
                .as_deref()
                .and_then(parse_rfc3339_utc)
                .or_else(|| parse_rfc3339_utc(&run.started_at));
            let Some(timestamp) = timestamp else {
                continue;
            };
            let is_newer = newest[index].is_none_or(|existing| timestamp > existing);
            if is_newer {
                newest[index] = Some(timestamp);
            }
        }
        for (target, slot_time) in [
            ("all", newest[0]),
            ("postgres_core", newest[1]),
            ("audit_db", newest[2]),
            ("redis", newest[3]),
        ] {
            match slot_time {
                Some(timestamp) => {
                    let age = elapsed_seconds(now, timestamp);
                    let _ = self.set_backup_last_success_age_seconds(target, age);
                }
                None => {
                    let _ = self.clear_backup_last_success_age_seconds(target);
                }
            }
        }
    }

    /// Non-blocking refresh of `pg_backup_last_success_age_seconds` from the in-memory
    /// [`CatalogStore`] snapshot.
    pub fn refresh_from_catalog(&self, catalog: &CatalogStore, now: DateTime<Utc>) {
        let snapshot = catalog.snapshot();
        self.refresh_from_runs(&snapshot.runs, now);
    }

    /// Refresh `pg_wal_archive_lag_seconds` from a [`WalTrackerState`] snapshot.
    ///
    /// Leaves the gauge unchanged if `last_archived_at` is absent or unparseable.
    pub fn refresh_from_wal_tracker(&self, state: &WalTrackerState, now: DateTime<Utc>) {
        if let Some(timestamp) = state
            .last_archived_at
            .as_deref()
            .and_then(parse_rfc3339_utc)
        {
            self.set_wal_archive_lag_seconds(elapsed_seconds(now, timestamp));
        }
    }

    /// Non-blocking refresh of `pg_wal_archive_lag_seconds` from [`WalArchive`]'s in-memory tracker.
    pub fn refresh_from_wal_archive(&self, archive: &WalArchive, now: DateTime<Utc>) {
        let state = archive.state();
        self.refresh_from_wal_tracker(&state, now);
    }

    /// Refresh `pg_wal_archive_lag_seconds` from PostgreSQL [`WalHealth`] reported by
    /// `overview_health()`.
    pub fn refresh_from_wal_health(&self, wal: &WalHealth) {
        self.set_wal_archive_lag_seconds(wal.archive_lag_seconds);
    }

    /// Refresh WAL streamer supervisor gauges from pre-read [`WalStreamerStatus`] values.
    pub fn refresh_from_wal_streamer_statuses(&self, statuses: &[WalStreamerStatus]) {
        let mut running = 0_u64;
        let mut restarts = 0_u64;
        let mut swept = 0_u64;
        for status in statuses {
            if status.running {
                running = running.saturating_add(1);
            }
            restarts = restarts.saturating_add(status.restarts);
            swept = swept.saturating_add(status.swept);
        }
        self.set_wal_streamer_metrics(running, restarts, swept);
    }

    /// Non-blocking refresh from live [`WalStreamer`] handles (reads each in-memory status mutex).
    pub fn refresh_from_wal_streamers(&self, streamers: &[Arc<WalStreamer>]) {
        let statuses: Vec<WalStreamerStatus> =
            streamers.iter().map(|streamer| streamer.status()).collect();
        self.refresh_from_wal_streamer_statuses(&statuses);
    }

    /// Non-blocking refresh from the JSON payload returned by [`BackupEngine::wal_status`].
    ///
    /// Reads `lastArchivedAt` to update `pg_wal_archive_lag_seconds` and `streams[]` to update
    /// streamer gauges. Missing fields leave existing gauges untouched.
    pub fn refresh_from_wal_status_json(&self, status: &Value, now: DateTime<Utc>) {
        if let Some(timestamp) = status
            .get("lastArchivedAt")
            .and_then(Value::as_str)
            .and_then(parse_rfc3339_utc)
        {
            self.set_wal_archive_lag_seconds(elapsed_seconds(now, timestamp));
        }
        if let Some(streams) = status.get("streams").and_then(Value::as_array) {
            let mut running = 0_u64;
            let mut restarts = 0_u64;
            let mut swept = 0_u64;
            for stream in streams {
                if stream
                    .get("running")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    running = running.saturating_add(1);
                }
                restarts = restarts
                    .saturating_add(stream.get("restarts").and_then(Value::as_u64).unwrap_or(0));
                swept =
                    swept.saturating_add(stream.get("swept").and_then(Value::as_u64).unwrap_or(0));
            }
            self.set_wal_streamer_metrics(running, restarts, swept);
        }
    }

    /// Prometheus text exposition (`text/plain; version=0.0.4`).
    #[must_use]
    pub fn render(&self) -> String {
        let requests = self.requests_total.load(Ordering::Relaxed);
        let uptime = self.started.elapsed().as_secs();
        let mut output = String::with_capacity(1024);

        output.push_str(
            "# HELP pg_backup_daemon_http_requests_total Responses served by this backup daemon process.\n\
             # TYPE pg_backup_daemon_http_requests_total counter\n",
        );
        let _ = writeln!(output, "pg_backup_daemon_http_requests_total {requests}");

        output.push_str(
            "# HELP pg_backup_daemon_http_responses_total Responses by status class.\n\
             # TYPE pg_backup_daemon_http_responses_total counter\n",
        );
        for (class, counter) in [
            ("2xx", &self.responses_2xx),
            ("3xx", &self.responses_3xx),
            ("4xx", &self.responses_4xx),
            ("5xx", &self.responses_5xx),
        ] {
            let value = counter.load(Ordering::Relaxed);
            let _ = writeln!(
                output,
                "pg_backup_daemon_http_responses_total{{class=\"{class}\"}} {value}"
            );
        }

        output.push_str(
            "# HELP pg_backup_last_success_age_seconds Seconds since the newest successful backup.\n\
             # TYPE pg_backup_last_success_age_seconds gauge\n",
        );
        for (target, slot) in [
            ("all", &self.last_success_age_all),
            ("postgres_core", &self.last_success_age_postgres_core),
            ("audit_db", &self.last_success_age_audit_db),
            ("redis", &self.last_success_age_redis),
        ] {
            let value = slot.load(Ordering::Relaxed);
            if value != UNSET_GAUGE {
                let _ = writeln!(
                    output,
                    "pg_backup_last_success_age_seconds{{target=\"{target}\"}} {value}"
                );
            }
        }

        output.push_str(
            "# HELP pg_wal_archive_lag_seconds WAL archive lag in seconds.\n\
             # TYPE pg_wal_archive_lag_seconds gauge\n",
        );
        let wal_lag = self.wal_archive_lag_seconds.load(Ordering::Relaxed);
        if wal_lag != UNSET_GAUGE {
            let _ = writeln!(output, "pg_wal_archive_lag_seconds {wal_lag}");
        }

        output.push_str(
            "# HELP pg_backup_wal_streamers_running Number of currently running continuous WAL streamers.\n\
             # TYPE pg_backup_wal_streamers_running gauge\n",
        );
        let _ = writeln!(
            output,
            "pg_backup_wal_streamers_running {}",
            self.wal_streamers_running.load(Ordering::Relaxed)
        );

        output.push_str(
            "# HELP pg_backup_wal_streamer_restarts Cumulative restarts across continuous WAL streamers.\n\
             # TYPE pg_backup_wal_streamer_restarts gauge\n",
        );
        let _ = writeln!(
            output,
            "pg_backup_wal_streamer_restarts {}",
            self.wal_streamer_restarts.load(Ordering::Relaxed)
        );

        output.push_str(
            "# HELP pg_backup_wal_streamer_swept Cumulative WAL segments swept by continuous WAL streamers.\n\
             # TYPE pg_backup_wal_streamer_swept gauge\n",
        );
        let _ = writeln!(
            output,
            "pg_backup_wal_streamer_swept {}",
            self.wal_streamer_swept.load(Ordering::Relaxed)
        );

        output.push_str(
            "# HELP pg_backup_daemon_uptime_seconds Process uptime in seconds.\n\
             # TYPE pg_backup_daemon_uptime_seconds gauge\n",
        );
        let _ = writeln!(output, "pg_backup_daemon_uptime_seconds {uptime}");

        output
    }
}

fn target_index(target: &str) -> Option<usize> {
    match target {
        "all" => Some(0),
        "postgres_core" => Some(1),
        "audit_db" => Some(2),
        "redis" => Some(3),
        _ => None,
    }
}

fn parse_rfc3339_utc(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value.trim())
        .ok()
        .map(|timestamp| timestamp.with_timezone(&Utc))
}

fn elapsed_seconds(now: DateTime<Utc>, then: DateTime<Utc>) -> u64 {
    let delta = now.signed_duration_since(then).num_seconds();
    u64::try_from(delta).unwrap_or(0)
}

/// The process-wide registry.
pub static GLOBAL: LazyLock<Metrics> = LazyLock::new(Metrics::new);

/// Record a finished HTTP response in the global registry.
pub fn record_request(status: u16) {
    GLOBAL.observe(status);
}

/// Set `pg_backup_last_success_age_seconds{target}` in the global registry.
pub fn set_backup_last_success_age_seconds(target: &str, age_seconds: u64) -> bool {
    GLOBAL.set_backup_last_success_age_seconds(target, age_seconds)
}

/// Set `pg_wal_archive_lag_seconds` in the global registry.
pub fn set_wal_archive_lag_seconds(lag_seconds: u64) {
    GLOBAL.set_wal_archive_lag_seconds(lag_seconds);
}

/// Non-blocking refresh of backup age gauges in the global registry from [`CatalogStore`].
pub fn refresh_from_catalog(catalog: &CatalogStore, now: DateTime<Utc>) {
    GLOBAL.refresh_from_catalog(catalog, now);
}

/// Non-blocking refresh of WAL archive lag in the global registry from [`WalArchive`].
pub fn refresh_from_wal_archive(archive: &WalArchive, now: DateTime<Utc>) {
    GLOBAL.refresh_from_wal_archive(archive, now);
}

/// Update `pg_wal_archive_lag_seconds` in the global registry from [`WalHealth`].
pub fn refresh_from_wal_health(wal: &WalHealth) {
    GLOBAL.refresh_from_wal_health(wal);
}

/// Non-blocking refresh of WAL streamer gauges in the global registry from [`WalStreamer`] handles.
pub fn refresh_from_wal_streamers(streamers: &[Arc<WalStreamer>]) {
    GLOBAL.refresh_from_wal_streamers(streamers);
}

/// Non-blocking refresh in the global registry from [`BackupEngine::wal_status`].
pub fn refresh_from_wal_status_json(status: &Value, now: DateTime<Utc>) {
    GLOBAL.refresh_from_wal_status_json(status, now);
}

/// Bind the shared loopback `/metrics` listener for this process registry.
///
/// The listener is independent of the mTLS/readiness listeners and runs on its own thread; drop or
/// [`LoopbackMetricsServer::shutdown`] it with the process.
///
/// # Errors
/// [`MetricsBindError::NotLoopback`], [`MetricsBindError::Invalid`] or [`MetricsBindError::Io`].
pub fn spawn_listener(bind: &str) -> Result<LoopbackMetricsServer, MetricsBindError> {
    LoopbackMetricsServer::spawn_with_renderer(bind, Arc::new(|| GLOBAL.render()))
}

/// Bind the shared loopback `/metrics` listener, refreshing the catalog and WAL gauges without
/// blocking on disk or subprocess I/O each time the page is scraped.
///
/// # Errors
/// [`MetricsBindError::NotLoopback`], [`MetricsBindError::Invalid`] or [`MetricsBindError::Io`].
pub fn spawn_listener_with_sources(
    bind: &str,
    catalog: Arc<CatalogStore>,
    engine: Arc<dyn BackupEngine>,
) -> Result<LoopbackMetricsServer, MetricsBindError> {
    LoopbackMetricsServer::spawn_with_renderer(
        bind,
        Arc::new(move || {
            let now = Utc::now();
            GLOBAL.refresh_from_catalog(&catalog, now);
            if let Some(status) = engine.wal_status() {
                GLOBAL.refresh_from_wal_status_json(&status, now);
            }
            GLOBAL.render()
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifacts::{ArtifactRepository, ArtifactStore, MemoryArtifactStore, StoreKind};
    use crate::catalog::{create_default_policy, CatalogStoreOptions, MemoryCatalogFileSystem};
    use chrono::Duration;
    use serde_json::json;
    use std::path::PathBuf;

    fn sample_run(
        id: &str,
        target: &str,
        status: &str,
        started_at: &str,
        completed_at: Option<&str>,
    ) -> BackupRun {
        BackupRun {
            id: id.to_owned(),
            target: target.to_owned(),
            kind: "full".to_owned(),
            engine: "pg-native".to_owned(),
            status: status.to_owned(),
            started_at: started_at.to_owned(),
            completed_at: completed_at.map(str::to_owned),
            duration_ms: Some(1_000),
            size_bytes: Some(4_096),
            start_lsn: None,
            end_lsn: None,
            storage_targets: vec!["local".to_owned()],
            error_message: None,
        }
    }

    #[test]
    fn only_loopback_addresses_are_accepted() {
        for bind in [
            "127.0.0.1:9102",
            "[::1]:9102",
            "127.0.0.1:0",
            "  127.0.0.1:9102  ",
        ] {
            assert!(ensure_loopback(bind).is_ok(), "{bind} must be accepted");
        }
        for bind in [
            "0.0.0.0:9102",
            "[::]:9102",
            "10.1.2.3:9102",
            "192.168.1.5:9102",
            "localhost:9102",
            "not-a-socket",
        ] {
            let error = ensure_loopback(bind).expect_err(bind);
            assert!(
                matches!(
                    error,
                    MetricsBindError::NotLoopback(_) | MetricsBindError::Invalid(_)
                ),
                "{bind}: {error}"
            );
            assert!(error.to_string().starts_with("METRICS_BIND_"));
        }
    }

    #[test]
    fn non_loopback_refusal_names_the_reason() {
        let error = ensure_loopback("0.0.0.0:9102").expect_err("public bind");
        assert_eq!(
            error.to_string(),
            "METRICS_BIND_NOT_LOOPBACK: 0.0.0.0:9102 is not a loopback address"
        );
    }

    #[test]
    fn rendering_is_prometheus_text_with_required_series() {
        let metrics = Metrics::new();
        metrics.observe(200);
        metrics.observe(202);
        metrics.observe(304);
        metrics.observe(403);
        metrics.observe(500);
        metrics.observe(503);

        assert!(metrics.set_backup_last_success_age_seconds("all", 120));
        assert!(metrics.set_backup_last_success_age_seconds("postgres_core", 45));
        assert!(!metrics.set_backup_last_success_age_seconds("unbounded_label", 99));
        metrics.set_wal_archive_lag_seconds(18);
        metrics.set_wal_streamer_metrics(2, 1, 14);

        let text = metrics.render();
        assert!(text.contains("# TYPE pg_backup_daemon_http_requests_total counter"));
        assert!(text.contains("pg_backup_daemon_http_requests_total 6\n"));
        assert!(text.contains("# TYPE pg_backup_daemon_http_responses_total counter"));
        assert!(text.contains("pg_backup_daemon_http_responses_total{class=\"2xx\"} 2\n"));
        assert!(text.contains("pg_backup_daemon_http_responses_total{class=\"3xx\"} 1\n"));
        assert!(text.contains("pg_backup_daemon_http_responses_total{class=\"4xx\"} 1\n"));
        assert!(text.contains("pg_backup_daemon_http_responses_total{class=\"5xx\"} 2\n"));
        assert!(text.contains("# TYPE pg_backup_last_success_age_seconds gauge"));
        assert!(text.contains("pg_backup_last_success_age_seconds{target=\"all\"} 120\n"));
        assert!(text.contains("pg_backup_last_success_age_seconds{target=\"postgres_core\"} 45\n"));
        assert!(!text.contains("unbounded_label"));
        assert!(!text.contains("target=\"audit_db\""));
        assert!(text.contains("# TYPE pg_wal_archive_lag_seconds gauge"));
        assert!(text.contains("pg_wal_archive_lag_seconds 18\n"));
        assert!(text.contains("pg_backup_wal_streamers_running 2\n"));
        assert!(text.contains("pg_backup_wal_streamer_restarts 1\n"));
        assert!(text.contains("pg_backup_wal_streamer_swept 14\n"));
        assert!(text.contains("# TYPE pg_backup_daemon_uptime_seconds gauge"));
        assert!(text.contains("pg_backup_daemon_uptime_seconds "));
    }

    #[test]
    fn unset_gauges_emit_headers_without_bogus_zero_samples() {
        let metrics = Metrics::new();
        assert_eq!(metrics.backup_last_success_age_seconds("all"), None);
        assert_eq!(metrics.wal_archive_lag_seconds(), None);

        let text = metrics.render();
        assert!(text.contains("# TYPE pg_backup_last_success_age_seconds gauge\n"));
        assert!(!text.contains("pg_backup_last_success_age_seconds{"));
        assert!(text.contains("# TYPE pg_wal_archive_lag_seconds gauge\n"));
        assert!(!text.contains("pg_wal_archive_lag_seconds 0\n"));
    }

    #[tokio::test]
    async fn refresh_from_catalog_tracks_newest_passed_run_per_target() {
        let fs = Arc::new(MemoryCatalogFileSystem::default());
        let mut options =
            CatalogStoreOptions::new(PathBuf::from("/mem/catalog.json"), create_default_policy());
        options.file_system = Some(fs);
        let catalog = CatalogStore::load(options).await;

        let now = DateTime::parse_from_rfc3339("2026-11-30T12:00:00Z")
            .expect("now")
            .with_timezone(&Utc);
        let iso = |dt: DateTime<Utc>| dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);

        catalog
            .add_run(sample_run(
                "old-all",
                "all",
                "PASSED",
                &iso(now - Duration::hours(4)),
                Some(&iso(now - Duration::hours(3))),
            ))
            .await;
        catalog
            .add_run(sample_run(
                "new-all",
                "all",
                "PASSED",
                &iso(now - Duration::seconds(400)),
                Some(&iso(now - Duration::seconds(300))),
            ))
            .await;
        // Newer FAILED run must not reset the last-success age.
        catalog
            .add_run(sample_run(
                "failed-all",
                "all",
                "FAILED",
                &iso(now - Duration::seconds(20)),
                Some(&iso(now - Duration::seconds(10))),
            ))
            .await;
        // PASSED run with no completed_at falls back to started_at.
        catalog
            .add_run(sample_run(
                "core-pass",
                "postgres_core",
                "PASSED",
                &iso(now - Duration::seconds(90)),
                None,
            ))
            .await;
        // RUNNING run must be ignored.
        catalog
            .add_run(sample_run(
                "core-running",
                "postgres_core",
                "RUNNING",
                &iso(now - Duration::seconds(5)),
                None,
            ))
            .await;
        // Slightly future timestamp clamps cleanly to 0 (no underflow).
        catalog
            .add_run(sample_run(
                "redis-future",
                "redis",
                "PASSED",
                &iso(now + Duration::seconds(15)),
                Some(&iso(now + Duration::seconds(30))),
            ))
            .await;

        let metrics = Metrics::new();
        // Pre-populate audit_db to confirm refresh clears targets without a PASSED run.
        assert!(metrics.set_backup_last_success_age_seconds("audit_db", 777));
        metrics.refresh_from_catalog(&catalog, now);

        assert_eq!(metrics.backup_last_success_age_seconds("all"), Some(300));
        assert_eq!(
            metrics.backup_last_success_age_seconds("postgres_core"),
            Some(90)
        );
        assert_eq!(metrics.backup_last_success_age_seconds("redis"), Some(0));
        assert_eq!(metrics.backup_last_success_age_seconds("audit_db"), None);

        let text = metrics.render();
        assert!(text.contains("pg_backup_last_success_age_seconds{target=\"all\"} 300\n"));
        assert!(text.contains("pg_backup_last_success_age_seconds{target=\"postgres_core\"} 90\n"));
        assert!(text.contains("pg_backup_last_success_age_seconds{target=\"redis\"} 0\n"));
        assert!(!text.contains("target=\"audit_db\""));
    }

    #[test]
    fn refresh_from_wal_sources_updates_lag_and_streamer_gauges() {
        let now = DateTime::parse_from_rfc3339("2026-11-30T12:00:00Z")
            .expect("now")
            .with_timezone(&Utc);
        let metrics = Metrics::new();

        // Tracker with a timestamp updates lag.
        metrics.refresh_from_wal_tracker(
            &WalTrackerState {
                last_archived_wal: "00000001000000000000000A".to_owned(),
                last_archived_at: Some("2026-11-30T11:58:30.000Z".to_owned()),
                received: 4,
                duplicates: 0,
                conflicts: 0,
                last_error: None,
            },
            now,
        );
        assert_eq!(metrics.wal_archive_lag_seconds(), Some(90));

        // Empty WalArchive does not clobber a previously observed lag.
        let store: Arc<dyn ArtifactStore> =
            Arc::new(MemoryArtifactStore::new("local", "Local", StoreKind::Local));
        let repo = Arc::new(ArtifactRepository::new(vec![store]));
        let archive = WalArchive::new(
            repo,
            vec![0x11; 32],
            PathBuf::from("/tmp/wal-metrics-test"),
            16 * 1024 * 1024,
            Box::new(move || now),
        );
        metrics.refresh_from_wal_archive(&archive, now);
        assert_eq!(metrics.wal_archive_lag_seconds(), Some(90));

        // WalHealth overrides lag with the primary archiver figure.
        metrics.refresh_from_wal_health(&WalHealth {
            archive_lag_seconds: 12,
            current_lsn: "0/5000000".to_owned(),
            last_archived_lsn: "0/4000000".to_owned(),
            lag_bytes: 16_777_216,
        });
        assert_eq!(metrics.wal_archive_lag_seconds(), Some(12));

        // WalStreamerStatus refresh aggregates running, restarts, and swept segments.
        metrics.refresh_from_wal_streamer_statuses(&[
            WalStreamerStatus {
                target: "postgres_core".to_owned(),
                running: true,
                restarts: 2,
                started_at: Some("2026-11-30T11:00:00.000Z".to_owned()),
                last_exit_code: None,
                last_error: None,
                swept: 11,
            },
            WalStreamerStatus {
                target: "audit_db".to_owned(),
                running: false,
                restarts: 3,
                started_at: None,
                last_exit_code: Some(1),
                last_error: Some("connection reset".to_owned()),
                swept: 4,
            },
        ]);
        let text = metrics.render();
        assert!(text.contains("pg_backup_wal_streamers_running 1\n"));
        assert!(text.contains("pg_backup_wal_streamer_restarts 5\n"));
        assert!(text.contains("pg_backup_wal_streamer_swept 15\n"));

        // JSON status (from BackupEngine::wal_status()) updates both lag and streams.
        metrics.refresh_from_wal_status_json(
            &json!({
                "lastArchivedAt": "2026-11-30T11:59:15.000Z",
                "streams": [
                    { "target": "postgres_core", "running": true, "restarts": 1, "swept": 20 },
                    { "target": "audit_db", "running": true, "restarts": 0, "swept": 8 }
                ]
            }),
            now,
        );
        assert_eq!(metrics.wal_archive_lag_seconds(), Some(45));
        let text = metrics.render();
        assert!(text.contains("pg_wal_archive_lag_seconds 45\n"));
        assert!(text.contains("pg_backup_wal_streamers_running 2\n"));
        assert!(text.contains("pg_backup_wal_streamer_restarts 1\n"));
        assert!(text.contains("pg_backup_wal_streamer_swept 28\n"));
    }

    #[test]
    fn a_public_bind_is_refused_before_any_listener_exists() {
        let error = spawn_listener("0.0.0.0:19102").expect_err("public bind must be refused");
        assert!(error.to_string().contains("METRICS_BIND_NOT_LOOPBACK"));
    }

    #[test]
    fn the_loopback_listener_serves_the_daemon_registry() {
        use std::io::{Read, Write};

        // A concrete observation keeps this test independent of other tests sharing GLOBAL.
        GLOBAL.observe(204);
        let server = spawn_listener("127.0.0.1:0").expect("loopback listener");
        let address = server.local_addr();
        assert!(address.ip().is_loopback(), "{address}");

        let mut stream = std::net::TcpStream::connect(address).expect("connect");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .expect("timeout");
        stream
            .write_all(b"GET /metrics HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n")
            .expect("request");
        let mut response = String::new();
        stream.read_to_string(&mut response).expect("response");
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        assert!(
            response.contains("text/plain; version=0.0.4; charset=utf-8"),
            "{response}"
        );
        assert!(
            response.contains("# TYPE pg_backup_daemon_http_requests_total counter"),
            "{response}"
        );
        assert!(
            response.contains("# TYPE pg_wal_archive_lag_seconds gauge"),
            "{response}"
        );
        assert!(
            response.contains("# TYPE pg_backup_wal_streamers_running gauge"),
            "{response}"
        );
        server.shutdown();
    }
}
