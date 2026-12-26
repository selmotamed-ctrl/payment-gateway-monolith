//! Money-path Prometheus gauges exported by `core-rs` (S-OPS-02 / OBS).
//!
//! The baseline alert rules in `pg-deploy-plan/src/observability.rs` expect four database-backed
//! series on every core `/metrics` scrape. They are refreshed off the scrape path on a bounded
//! interval into lock-free atomics so a slow query or database outage can never block the loopback
//! metrics listener. A series that has not been observed yet is omitted rather than reported as a
//! false zero.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use pg_http::metrics::{GaugeSample, MetricValue};
use sqlx::Row;
use tracing::warn;

use crate::state::AppState;

/// Refresh cadence for the database-backed gauges (well below the 60 s alert window).
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(15);

/// Latest observed values; `-1` means "not observed yet".
#[derive(Debug)]
pub struct FoundationGauges {
    ledger_checkpoint_age_seconds: AtomicI64,
    outbox_pending_total: AtomicI64,
    routes_open_breaker: AtomicI64,
    ledger_shard_parity_mismatch: AtomicI64,
}

impl Default for FoundationGauges {
    fn default() -> Self {
        Self {
            ledger_checkpoint_age_seconds: AtomicI64::new(-1),
            outbox_pending_total: AtomicI64::new(-1),
            routes_open_breaker: AtomicI64::new(-1),
            ledger_shard_parity_mismatch: AtomicI64::new(-1),
        }
    }
}

/// A snapshot of the four database-backed values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FoundationSnapshot {
    pub ledger_checkpoint_age_seconds: Option<i64>,
    pub outbox_pending_total: Option<i64>,
    pub routes_open_breaker: Option<i64>,
    pub ledger_shard_parity_mismatch: Option<i64>,
}

impl FoundationSnapshot {
    /// Converts a snapshot into Prometheus gauge samples (unobserved series are omitted).
    #[must_use]
    pub fn samples(self) -> Vec<GaugeSample> {
        let mut samples = Vec::with_capacity(4);
        for (name, help, value) in [
            (
                "pg_ledger_checkpoint_age_seconds",
                "Age in seconds of the newest per-shard ledger checkpoint.",
                self.ledger_checkpoint_age_seconds,
            ),
            (
                "pg_outbox_pending_total",
                "Outbox events waiting for relay.",
                self.outbox_pending_total,
            ),
            (
                "pg_routes_open_breaker",
                "Routes whose effective health is OPEN_BREAKER.",
                self.routes_open_breaker,
            ),
            (
                "pg_ledger_shard_parity_mismatch",
                "Shards whose balance disagrees with the journal.",
                self.ledger_shard_parity_mismatch,
            ),
        ] {
            if let Some(value) = value {
                samples.push(GaugeSample {
                    name: name.to_owned(),
                    help: help.to_owned(),
                    labels: Vec::new(),
                    value: MetricValue::Int(value),
                });
            }
        }
        samples
    }
}

impl FoundationGauges {
    /// Record a fresh snapshot.
    pub fn store(&self, snapshot: FoundationSnapshot) {
        fn store(atomic: &AtomicI64, value: Option<i64>) {
            if let Some(value) = value {
                atomic.store(value, Ordering::Relaxed);
            }
        }
        store(
            &self.ledger_checkpoint_age_seconds,
            snapshot.ledger_checkpoint_age_seconds,
        );
        store(&self.outbox_pending_total, snapshot.outbox_pending_total);
        store(&self.routes_open_breaker, snapshot.routes_open_breaker);
        store(
            &self.ledger_shard_parity_mismatch,
            snapshot.ledger_shard_parity_mismatch,
        );
    }

    /// Read the current values for the metrics collector (lock-free).
    #[must_use]
    pub fn snapshot(&self) -> FoundationSnapshot {
        let read = |atomic: &AtomicI64| {
            let value = atomic.load(Ordering::Relaxed);
            (value >= 0).then_some(value)
        };
        FoundationSnapshot {
            ledger_checkpoint_age_seconds: read(&self.ledger_checkpoint_age_seconds),
            outbox_pending_total: read(&self.outbox_pending_total),
            routes_open_breaker: read(&self.routes_open_breaker),
            ledger_shard_parity_mismatch: read(&self.ledger_shard_parity_mismatch),
        }
    }

    /// Producer samples for the Prometheus registry.
    #[must_use]
    pub fn samples(&self) -> Vec<GaugeSample> {
        self.snapshot().samples()
    }

    /// Query PostgreSQL on the main pool and store every successful value. Individual query
    /// failures are logged and leave the last good value in place.
    pub async fn refresh(&self, state: &AppState) {
        let pool = &state.pools.main;
        let mut snapshot = FoundationSnapshot {
            ledger_checkpoint_age_seconds: None,
            outbox_pending_total: None,
            routes_open_breaker: None,
            ledger_shard_parity_mismatch: None,
        };

        match sqlx::query(
            "SELECT COALESCE(MAX(EXTRACT(EPOCH FROM (NOW() - checkpoint_at)))::bigint, -1) AS age \
             FROM gl_shard_checkpoints WHERE checkpoint_at IS NOT NULL",
        )
        .fetch_one(pool)
        .await
        {
            Ok(row) => {
                let age: i64 = row.try_get("age").unwrap_or(-1);
                if age >= 0 {
                    snapshot.ledger_checkpoint_age_seconds = Some(age);
                }
            }
            Err(error) => warn!(%error, "metrics: ledger checkpoint age query failed"),
        }

        match sqlx::query(
            "SELECT \
                (SELECT COUNT(*) FROM outbox_events \
                  WHERE processed_at IS NULL AND parked_at IS NULL) \
              + (SELECT COUNT(*) FROM outbox_events_v2 \
                  WHERE published_at IS NULL AND parked_at IS NULL) AS pending",
        )
        .fetch_one(pool)
        .await
        {
            Ok(row) => match row.try_get::<i64, _>("pending") {
                Ok(value) if value >= 0 => snapshot.outbox_pending_total = Some(value),
                Ok(_) => {}
                Err(error) => warn!(%error, "metrics: outbox pending count decode failed"),
            },
            Err(error) => warn!(%error, "metrics: outbox pending query failed"),
        }

        let now = Utc::now().naive_utc();
        match sqlx::query(
            "SELECT COUNT(*)::bigint AS count FROM (\
                SELECT CASE \
                    WHEN COALESCE(g.status::text, 'LIVE') <> 'LIVE' THEN 'OPEN_BREAKER' \
                    WHEN gw.effective = 'OPEN_BREAKER' OR r.effective = 'OPEN_BREAKER' THEN 'OPEN_BREAKER' \
                    WHEN gw.effective = 'DEGRADED' OR r.effective = 'DEGRADED' THEN 'DEGRADED' \
                    ELSE 'HEALTHY' \
                END AS effective \
                FROM rail_routes rr \
                LEFT JOIN gateways g ON g.id = rr.gateway_id \
                CROSS JOIN LATERAL ( \
                    SELECT CASE \
                        WHEN g.health_override_state IS NOT NULL \
                             AND (g.health_override_expires_at IS NULL OR g.health_override_expires_at > $1) \
                            THEN g.health_override_state::text \
                        ELSE COALESCE(g.health_computed_state, g.health_state)::text \
                    END AS effective \
                ) gw \
                CROSS JOIN LATERAL ( \
                    SELECT CASE \
                        WHEN rr.health_override_state IS NOT NULL \
                             AND (rr.health_override_expires_at IS NULL OR rr.health_override_expires_at > $1) \
                            THEN rr.health_override_state::text \
                        ELSE COALESCE(rr.health_computed_state, rr.health_state)::text \
                    END AS effective \
                ) r \
            ) rows WHERE effective = 'OPEN_BREAKER'",
        )
        .bind(now)
        .fetch_one(pool)
        .await
        {
            Ok(row) => match row.try_get::<i64, _>("count") {
                Ok(value) if value >= 0 => snapshot.routes_open_breaker = Some(value),
                Ok(_) => {}
                Err(error) => warn!(%error, "metrics: route breaker count decode failed"),
            },
            Err(error) => warn!(%error, "metrics: route breaker query failed"),
        }

        // Incremental parity against the shard checkpoint: idle shards (`line_seq == checkpoint_seq`)
        // are checked directly against their checkpoint without touching `journal_lines`; only
        // shards with new lines (`line_seq > checkpoint_seq`) scan the tail after `checkpoint_seq`.
        // The full-history proof remains in the restore drill (`backup-daemon-rs/src/drill.rs`).
        match sqlx::query(
            "WITH shards AS ( \
                SELECT s.gl_account_id, s.shard_id, s.current_balance, s.line_seq, \
                       COALESCE(c.checkpoint_balance, 0) AS cp_balance, \
                       COALESCE(c.checkpoint_seq, 0) AS cp_seq, \
                       COALESCE(c.status, 'OK') AS cp_status \
                FROM gl_account_shards s \
                LEFT JOIN gl_shard_checkpoints c \
                  ON c.gl_account_id = s.gl_account_id AND c.shard_id = s.shard_id \
             ), \
             idle_mismatch AS ( \
                SELECT COUNT(*)::bigint AS count \
                FROM shards s \
                WHERE s.cp_status <> 'OK' \
                   OR (s.line_seq <= s.cp_seq \
                       AND (s.line_seq < s.cp_seq OR s.current_balance <> s.cp_balance)) \
             ), \
             dirty_mismatch AS ( \
                SELECT COUNT(*)::bigint AS count \
                FROM shards s \
                CROSS JOIN LATERAL ( \
                    SELECT COALESCE(SUM(CASE WHEN l.direction = 'DEBIT' THEN l.amount ELSE -l.amount END), 0) AS delta, \
                           COUNT(*)::bigint AS sequenced \
                    FROM journal_lines l \
                    WHERE l.gl_account_id = s.gl_account_id \
                      AND l.shard_id = s.shard_id \
                      AND l.shard_seq > s.cp_seq \
                ) j \
                WHERE s.cp_status = 'OK' \
                  AND s.line_seq > s.cp_seq \
                  AND (s.current_balance <> s.cp_balance + j.delta \
                       OR j.sequenced <> s.line_seq - s.cp_seq) \
             ) \
             SELECT (SELECT count FROM idle_mismatch) + (SELECT count FROM dirty_mismatch) AS count",
        )
        .fetch_one(pool)
        .await
        {
            Ok(row) => match row.try_get::<i64, _>("count") {
                Ok(value) if value >= 0 => {
                    snapshot.ledger_shard_parity_mismatch = Some(value)
                }
                Ok(_) => {}
                Err(error) => warn!(%error, "metrics: shard parity decode failed"),
            },
            Err(error) => warn!(%error, "metrics: shard parity query failed"),
        }

        self.store(snapshot);
    }
}

/// Spawn the periodic gauge refresh task.
#[must_use]
pub fn spawn_refresh_task(
    state: Arc<AppState>,
    gauges: Arc<FoundationGauges>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(REFRESH_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        interval.tick().await;
        loop {
            interval.tick().await;
            gauges.refresh(&state).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unobserved_gauges_are_omitted_until_first_snapshot() {
        let gauges = FoundationGauges::default();
        assert!(gauges.samples().is_empty());

        gauges.store(FoundationSnapshot {
            ledger_checkpoint_age_seconds: Some(42),
            outbox_pending_total: Some(3),
            routes_open_breaker: Some(1),
            ledger_shard_parity_mismatch: Some(0),
        });
        let samples = gauges.samples();
        assert_eq!(samples.len(), 4);
        assert_eq!(samples[0].name, "pg_ledger_checkpoint_age_seconds");
        assert_eq!(samples[0].value, MetricValue::Int(42));
        assert_eq!(samples[1].value, MetricValue::Int(3));
        assert_eq!(samples[2].value, MetricValue::Int(1));
        assert_eq!(samples[3].value, MetricValue::Int(0));
    }
}
