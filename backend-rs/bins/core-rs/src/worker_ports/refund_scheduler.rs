//! Production [`ReconciliationScheduler`] for refund outcomes (`createRefundInquiryScheduler`).
//!
//! Port of `core-back/engine/workers/RefundInquiry.ts:createRefundInquiryScheduler` and
//! `createDbRefundInquiryJobStore.enqueueInitial`:
//!
//! - `DynamicRailEngine.refund` calls `schedule(attemptId, adjustmentId)` when the gateway answer
//!   is `UNKNOWN` or an ambiguous `FAILED` (the refund stays `EXECUTING`, never booked or rejected);
//! - the first `REFUND_INQUIRY` background job becomes available after 60 s and carries
//!   `{kind, adjustmentId, attemptId, check: 0, windowStartedAt}`, the exact payload the existing
//!   `RefundInquiryJobHandler` (AUTO-20) parses;
//! - a per-adjustment advisory lock plus a live-job lookup make a repeated call idempotent (a
//!   duplicate confirm/refund path never doubles the chain);
//! - the enqueue runs in a spawned task behind a bounded permit pool. A database failure is logged
//!   and dropped; the platform monitor (`findExecutingRefundsWithoutInquiry`) is the safety net.
//!
//! The scheduler only writes `background_jobs`; it does not call the gateway, book a journal or
//! move money.

#![forbid(unsafe_code)]

use std::sync::Arc;

use chrono::{SecondsFormat, Utc};
use serde_json::json;
use sqlx::PgPool;
use tokio::sync::Semaphore;
use tracing::{info, warn};
use uuid::Uuid;

use pg_flow_engine::ports::ReconciliationScheduler;
use pg_workers::runtime::WorkerError;

/// `DEFAULT_REFUND_INQUIRY_FIRST_CHECK_SECONDS`.
const FIRST_CHECK_AFTER_SECONDS: i64 = 60;
/// `DEFAULT_REFUND_INQUIRY_JOB_MAX_ATTEMPTS`.
const JOB_MAX_ATTEMPTS: i32 = 5;
/// `REFUND_INQUIRY_REFERENCE_TYPE`.
const REFUND_INQUIRY_REFERENCE_TYPE: &str = "ADJUSTMENT";
/// Concurrent enqueues per process; a full queue drops the schedule (the monitor finds the refund).
const MAX_CONCURRENT_SCHEDULES: usize = 16;

/// The production `ReconciliationScheduler` of the checkout engine.
pub struct PgRefundInquiryScheduler {
    inner: Arc<RefundInquiryInner>,
}

struct RefundInquiryInner {
    pool: PgPool,
    permits: Arc<Semaphore>,
}

impl PgRefundInquiryScheduler {
    /// Builds the scheduler from the main pool (`createPlatformRuntime` passes the process client).
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            inner: Arc::new(RefundInquiryInner {
                pool,
                permits: Arc::new(Semaphore::new(MAX_CONCURRENT_SCHEDULES)),
            }),
        }
    }

    /// The inline enqueue used by tests and by the spawned task.
    ///
    /// Returns `true` when it inserted the first check and `false` when a live inquiry already
    /// exists (or another caller won the race).
    pub async fn enqueue_initial(
        &self,
        attempt_id: &str,
        adjustment_id: &str,
    ) -> Result<bool, WorkerError> {
        self.inner.enqueue_initial(attempt_id, adjustment_id).await
    }
}

impl std::fmt::Debug for PgRefundInquiryScheduler {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PgRefundInquiryScheduler")
            .finish_non_exhaustive()
    }
}

impl ReconciliationScheduler for PgRefundInquiryScheduler {
    fn schedule(&self, attempt_id: &str, adjustment_id: Option<&str>) {
        let Some(adjustment_id) = adjustment_id else {
            // The TypeScript logs and returns; a refund without an adjustment cannot be inquired.
            warn!(
                attempt = %attempt_id,
                "refund inquiry not scheduled: the engine supplied no adjustment id"
            );
            return;
        };
        if Uuid::parse_str(attempt_id).is_err() || Uuid::parse_str(adjustment_id).is_err() {
            warn!(
                attempt = %attempt_id,
                "refund inquiry not scheduled: the attempt/adjustment id is not a UUID"
            );
            return;
        }
        let handle = match tokio::runtime::Handle::try_current() {
            Ok(handle) => handle,
            Err(_) => {
                warn!(
                    attempt = %attempt_id,
                    "refund inquiry not scheduled: no async runtime is active"
                );
                return;
            }
        };
        let permit = match self.inner.permits.clone().try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                warn!(
                    attempt = %attempt_id,
                    "refund inquiry not scheduled: the concurrency limit is reached"
                );
                return;
            }
        };
        let inner = self.inner.clone();
        let attempt_id = attempt_id.to_owned();
        let adjustment_id = adjustment_id.to_owned();
        let task = async move {
            let _permit = permit;
            match inner.enqueue_initial(&attempt_id, &adjustment_id).await {
                Ok(true) => info!(
                    attempt = %attempt_id,
                    adjustment = %adjustment_id,
                    "refund inquiry scheduled"
                ),
                Ok(false) => {}
                Err(error) => warn!(
                    attempt = %attempt_id,
                    adjustment = %adjustment_id,
                    error = %error,
                    "refund inquiry could not be scheduled; the platform monitor will find it"
                ),
            }
        };
        // A runtime that is shutting down must not panic inside the refund path.
        let spawned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(handle.spawn(task));
        }));
        if spawned.is_err() {
            warn!("refund inquiry not scheduled: the runtime is shutting down");
        }
    }
}

impl RefundInquiryInner {
    async fn enqueue_initial(
        &self,
        attempt_id: &str,
        adjustment_id: &str,
    ) -> Result<bool, WorkerError> {
        let now = Utc::now();
        let window_started_at = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        let available_at = (now + chrono::Duration::seconds(FIRST_CHECK_AFTER_SECONDS)).naive_utc();
        let payload = json!({
            "kind": "REFUND_INQUIRY",
            "adjustmentId": adjustment_id,
            "attemptId": attempt_id,
            "check": 0,
            "windowStartedAt": window_started_at,
        });
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        // `lockAdjustmentChain`: serialise the chain of one adjustment.
        sqlx::query("SELECT 1 FROM (SELECT pg_advisory_xact_lock(hashtextextended($1, 0))) AS l")
            .bind(format!("refund-inquiry:{adjustment_id}"))
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
        let live: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM background_jobs
              WHERE job_type::text = 'REFUND_INQUIRY' AND reference_type = $1
                AND reference_id = $2 AND state IN ('QUEUED', 'RUNNING')
              LIMIT 1",
        )
        .bind(REFUND_INQUIRY_REFERENCE_TYPE)
        .bind(adjustment_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        if live.is_some() {
            tx.commit().await.map_err(db_error)?;
            return Ok(false);
        }
        sqlx::query(
            "INSERT INTO background_jobs (
                id, created_at, updated_at, job_type, reference_type, reference_id, payload_json,
                state, attempts, max_attempts, available_at
             ) VALUES ($1, now(), now(), 'REFUND_INQUIRY'::\"BackgroundJobType\", $2, $3,
                       $4::jsonb, 'QUEUED', 0, $5, $6)",
        )
        .bind(Uuid::now_v7())
        .bind(REFUND_INQUIRY_REFERENCE_TYPE)
        .bind(adjustment_id)
        .bind(&payload)
        .bind(JOB_MAX_ATTEMPTS)
        .bind(available_at)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(true)
    }
}

fn db_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("refund inquiry scheduler: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_flow_engine::ports::ReconciliationScheduler;
    use sqlx::postgres::PgPoolOptions;
    use std::time::Duration;

    async fn test_pool() -> Option<PgPool> {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .ok()?;
        let attempt = async {
            PgPoolOptions::new()
                .acquire_timeout(Duration::from_secs(2))
                .connect(&url)
                .await
                .map_err(|error| error.to_string())
        };
        match tokio::time::timeout(Duration::from_secs(2), attempt).await {
            Ok(Ok(pool)) => Some(pool),
            _ => {
                eprintln!("skip: PostgreSQL not reachable");
                None
            }
        }
    }

    #[test]
    fn a_schedule_without_an_adjustment_or_runtime_does_not_panic() {
        let pool = {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("test runtime");
            runtime.block_on(async {
                PgPoolOptions::new()
                    .connect_lazy(
                        "postgresql://pgw_app:unused@127.0.0.1:1/unused?connect_timeout=1",
                    )
                    .expect("lazy pool")
            })
        };
        let scheduler = PgRefundInquiryScheduler::new(pool);
        scheduler.schedule("00000000-0000-0000-0000-000000000000", None);
        scheduler.schedule("not-a-uuid", Some("also-not-a-uuid"));
        scheduler.schedule(
            "00000000-0000-0000-0000-000000000001",
            Some("00000000-0000-0000-0000-000000000002"),
        );
    }

    #[tokio::test]
    async fn a_repeated_schedule_enqueues_one_live_inquiry() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let scheduler = PgRefundInquiryScheduler::new(pool.clone());
        let attempt_id = Uuid::now_v7().to_string();
        let adjustment_id = Uuid::now_v7().to_string();
        assert!(scheduler
            .enqueue_initial(&attempt_id, &adjustment_id)
            .await
            .expect("first enqueue"));
        assert!(!scheduler
            .enqueue_initial(&attempt_id, &adjustment_id)
            .await
            .expect("second enqueue"));
        let jobs: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM background_jobs
              WHERE job_type::text = 'REFUND_INQUIRY' AND reference_type = 'ADJUSTMENT'
                AND reference_id = $1 AND state = 'QUEUED'",
        )
        .bind(&adjustment_id)
        .fetch_one(&pool)
        .await
        .expect("count jobs");
        assert_eq!(jobs, 1, "one live inquiry per adjustment");
        let payload: serde_json::Value = sqlx::query_scalar(
            "SELECT payload_json FROM background_jobs WHERE reference_id = $1 LIMIT 1",
        )
        .bind(&adjustment_id)
        .fetch_one(&pool)
        .await
        .expect("payload");
        assert_eq!(payload["kind"], serde_json::json!("REFUND_INQUIRY"));
        assert_eq!(payload["attemptId"], serde_json::json!(attempt_id));
        assert_eq!(payload["adjustmentId"], serde_json::json!(adjustment_id));
        assert_eq!(payload["check"], serde_json::json!(0));
        let _ = sqlx::query("DELETE FROM background_jobs WHERE reference_id = $1")
            .bind(&adjustment_id)
            .execute(&pool)
            .await;
    }
}
