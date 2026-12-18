//! Inbound webhook inbox (`core-back/engine/workers/InboundInboxWorker.ts`).
//!
//! `FOR UPDATE SKIP LOCKED` alone is not enough: the row locks end when the claim transaction
//! commits while the handler runs outside it. The durable `claimed_at`/`claimed_by` lease keeps two
//! nodes (even if leadership briefly overlaps) from processing the same webhook, and every result
//! write is conditional on still owning the claim.
//!
//! The handler is injected through [`InboundEventHandler`]. A handler that raises
//! `RetryableInboundError` in TS maps to [`InboundError::retryable`]; the classifier that decides
//! between a retry and a terminal failure is pure and unit-tested without a database.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, Utc};
use serde_json::Value;
use sqlx::{PgPool, Row};
use tracing::{error, warn};
use uuid::Uuid;

use crate::cases::{raise_unkeyed_attempt_case, CaseKind, MonitorPriority};
use crate::db::{is_transient_sqlstate, now_tz, now_utc};
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

/// The TS `ATTEMPT_PATTERN` (`InboundInboxWorker.ts:50`): only `RETRY(n)` counts, not `FAILED(n)`.
pub const ATTEMPT_PATTERN_PREFIX: &str = "RETRY(";

pub const DEFAULT_MAX_ATTEMPTS: i32 = 5;
pub const DEFAULT_CLAIM_LEASE_SECONDS: i64 = 120;
pub const INBOUND_CASE_SLA_HOURS: i64 = 4;

/// One row of `inbound_events`.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct InboundEventRow {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub gateway_id: Uuid,
    pub env: String,
    pub raw_body_bytes: Vec<u8>,
    pub redacted_headers_json: Value,
    pub source_ip: Option<String>,
    pub verified: bool,
    pub verification_error: Option<String>,
    pub dedupe_key: String,
    pub attempt_id: Option<Uuid>,
    pub received_at: NaiveDateTime,
    pub processed_at: Option<NaiveDateTime>,
    pub processing_result: Option<String>,
    pub claimed_at: Option<DateTime<Utc>>,
    pub claimed_by: Option<String>,
}

/// One row of partitioned `inbound_events_v2` (`E-F09`).
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct InboundEventV2Row {
    pub id: i64,
    pub gateway_code: String,
    pub dedupe_key: String,
    pub headers_json: Value,
    pub raw_body: Vec<u8>,
    pub signature_verified: bool,
    pub status: String,
    pub processed_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    /// The durable lease (`20261203090000_system_finalization_runtime`).
    pub claimed_at: Option<DateTime<Utc>>,
    pub claimed_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboundOutcome {
    pub processed: bool,
    pub result: Option<String>,
    /// Whether the handler verified the callback signature. `None` = the v1 handler does not report
    /// it (the row keeps its stored `verified` flag); the v2 queue only stores what the handler
    /// proves, never an unconditional `true`.
    pub signature_verified: Option<bool>,
    /// The channel/attempt the v2 row belongs to (persisted in the v2 row evidence metadata).
    pub channel_id: Option<Uuid>,
    pub attempt_id: Option<Uuid>,
}

impl InboundOutcome {
    #[must_use]
    pub fn processed() -> Self {
        Self {
            processed: true,
            result: None,
            signature_verified: None,
            channel_id: None,
            attempt_id: None,
        }
    }

    #[must_use]
    pub fn skipped() -> Self {
        Self {
            processed: false,
            result: None,
            signature_verified: None,
            channel_id: None,
            attempt_id: None,
        }
    }

    /// A processed callback whose signature was verified.
    #[must_use]
    pub fn processed_verified(result: Option<String>) -> Self {
        Self {
            processed: true,
            result,
            signature_verified: Some(true),
            channel_id: None,
            attempt_id: None,
        }
    }

    /// A callback that did not verify: the queue records `signature_verified = false`.
    #[must_use]
    pub fn rejected_verification(result: Option<String>) -> Self {
        Self {
            processed: false,
            result,
            signature_verified: Some(false),
            channel_id: None,
            attempt_id: None,
        }
    }

    #[must_use]
    pub fn with_channel_id(mut self, channel_id: Uuid) -> Self {
        self.channel_id = Some(channel_id);
        self
    }

    #[must_use]
    pub fn with_attempt_id(mut self, attempt_id: Option<Uuid>) -> Self {
        self.attempt_id = attempt_id;
        self
    }

    /// What `markProcessed` records: `PROCESSED`/`SKIPPED`, or the handler's own result.
    #[must_use]
    pub fn recorded_result(&self) -> &str {
        match (&self.result, self.processed) {
            (Some(result), _) => result.as_str(),
            (None, true) => "PROCESSED",
            (None, false) => "SKIPPED",
        }
    }
}

/// A handler failure. `retryable` mirrors `RetryableInboundError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboundError {
    pub message: String,
    pub retryable: bool,
    /// Whether the handler knows the signature was verified before a post-verification failure.
    /// `None` preserves the value already stored on the v2 row (never overwritten with false).
    pub signature_verified: Option<bool>,
}

impl InboundError {
    #[must_use]
    pub fn retryable(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retryable: true,
            signature_verified: None,
        }
    }

    #[must_use]
    pub fn terminal(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retryable: false,
            signature_verified: None,
        }
    }

    /// Records the verification fact the handler established before failing.
    #[must_use]
    pub fn with_signature_verified(mut self, verified: bool) -> Self {
        self.signature_verified = Some(verified);
        self
    }

    /// Builds the failure of a database error: transient SQLSTATEs are retryable, the rest are not.
    #[must_use]
    pub fn from_sqlx(error: sqlx::Error) -> Self {
        let retryable = crate::db::sqlstate(&error)
            .as_deref()
            .is_some_and(is_transient_sqlstate);
        Self {
            message: error.to_string(),
            retryable,
            signature_verified: None,
        }
    }
}

#[async_trait]
pub trait InboundEventHandler: Send + Sync {
    async fn handle(&self, event: &InboundEventRow) -> Result<InboundOutcome, InboundError>;

    /// Async partitioned v2 queue handler (`inbound_events_v2`). Default returns skipped.
    async fn handle_v2(&self, _event: &InboundEventV2Row) -> Result<InboundOutcome, InboundError> {
        Ok(InboundOutcome::skipped())
    }
}

/// Evaluates whether the partitioned `inbound_events_v2` queue is drained on this tick.
///
/// The binary injects an adapter over `feature_flags`; evaluating per tick (instead of freezing
/// the startup value) lets an operator disable or enable the async queue without a restart.
#[async_trait]
pub trait V2DrainPolicy: Send + Sync {
    async fn v2_enabled(&self, pool: &PgPool) -> bool;
}

#[derive(Clone)]
pub struct InboxConfig {
    pub interval_ms: u64,
    pub batch_size: i64,
    pub claim_lease_seconds: i64,
    pub max_attempts: i32,
    pub worker_id: String,
    /// The `retry_policies`/`sla_policies` registry (`F2.3`). `None` keeps the lease-based retry.
    pub policy: Option<Arc<crate::policy_registry::PolicyRegistry>>,
    /// Fallback drain decision for the partitioned `inbound_events_v2` queue when no dynamic
    /// [`V2DrainPolicy`] is injected (tests and embedders).
    pub v2_enabled: bool,
    /// Dynamic flag evaluator: checked on every tick so a flag change takes effect without a
    /// process restart (the ingress route uses the same flag per request).
    pub v2_drain_policy: Option<Arc<dyn V2DrainPolicy>>,
}

impl std::fmt::Debug for InboxConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InboxConfig")
            .field("interval_ms", &self.interval_ms)
            .field("batch_size", &self.batch_size)
            .field("claim_lease_seconds", &self.claim_lease_seconds)
            .field("max_attempts", &self.max_attempts)
            .field("worker_id", &self.worker_id)
            .field("policy", &self.policy.is_some())
            .field("v2_enabled", &self.v2_enabled)
            .field("v2_drain_policy", &self.v2_drain_policy.is_some())
            .finish()
    }
}

impl InboxConfig {
    #[must_use]
    pub fn with_worker_id(mut self, worker_id: impl Into<String>) -> Self {
        self.worker_id = worker_id.into();
        self
    }

    /// Attaches the policy registry.
    #[must_use]
    pub fn with_policy(
        mut self,
        policy: Option<Arc<crate::policy_registry::PolicyRegistry>>,
    ) -> Self {
        self.policy = policy;
        self
    }

    /// Enables/disables the `inbound_events_v2` drain (`async_inbound_v2`).
    #[must_use]
    pub fn with_v2_enabled(mut self, enabled: bool) -> Self {
        self.v2_enabled = enabled;
        self
    }

    /// Installs the per-tick flag evaluator for the `inbound_events_v2` drain.
    #[must_use]
    pub fn with_v2_drain_policy(mut self, policy: Arc<dyn V2DrainPolicy>) -> Self {
        self.v2_drain_policy = Some(policy);
        self
    }
}

impl Default for InboxConfig {
    fn default() -> Self {
        Self {
            interval_ms: 5_000,
            batch_size: 50,
            claim_lease_seconds: DEFAULT_CLAIM_LEASE_SECONDS,
            max_attempts: DEFAULT_MAX_ATTEMPTS,
            worker_id: default_worker_id(),
            policy: None,
            v2_enabled: true,
            v2_drain_policy: None,
        }
    }
}

/// `NODE_ID`, then the host name, then `core-back` (`InboundInboxWorker.ts:65`).
#[must_use]
pub fn default_worker_id() -> String {
    if let Ok(node_id) = std::env::var("NODE_ID") {
        if !node_id.trim().is_empty() {
            return node_id;
        }
    }
    std::env::var("HOSTNAME")
        .ok()
        .filter(|host| !host.trim().is_empty())
        .unwrap_or_else(|| "core-back".to_owned())
}

/// The claim: a durable lease, not just a row lock (`InboundInboxWorker.ts:91-104`).
pub const INBOUND_CLAIM_SQL: &str = "WITH candidate AS (
    SELECT id FROM inbound_events
     WHERE processed_at IS NULL
       AND (claimed_at IS NULL OR claimed_at < $2)
     ORDER BY received_at ASC
     LIMIT $1
     FOR UPDATE SKIP LOCKED
)
UPDATE inbound_events e
   SET claimed_at = $3::timestamptz, claimed_by = $4,
       updated_at = ($3::timestamptz AT TIME ZONE 'UTC')
  FROM candidate
 WHERE e.id = candidate.id
 RETURNING e.*";

pub const INBOUND_MARK_PROCESSED_SQL: &str = "UPDATE inbound_events \
     SET processed_at = $1, processing_result = $2, claimed_at = NULL, claimed_by = NULL, updated_at = $1 \
     WHERE id = $3::uuid AND claimed_by = $4 AND processed_at IS NULL";

pub const INBOUND_MARK_RETRY_SQL: &str = "UPDATE inbound_events \
     SET processing_result = $1, claimed_at = NULL, claimed_by = NULL, updated_at = $2 \
     WHERE id = $3::uuid AND claimed_by = $4 AND processed_at IS NULL";

pub const INBOUND_MARK_FAILED_SQL: &str = "UPDATE inbound_events \
     SET processed_at = $1, processing_result = $2, claimed_at = NULL, claimed_by = NULL, updated_at = $1 \
     WHERE id = $3::uuid AND claimed_by = $4 AND processed_at IS NULL";

/// The durable v2 claim: `QUEUED` rows whose backoff gate (`claimed_at`) has passed, plus
/// `PROCESSING` rows whose lease expired (a crashed node leaves the row reclaimable).
///
/// `claimed_at` doubles as the retry gate: a retry sets it to `now + backoff` while the row stays
/// `QUEUED`, so the next attempt waits the policy delay without a `next_attempt_at` column.
pub const INBOUND_V2_CLAIM_SQL: &str = "WITH candidate AS (
    SELECT id, created_at FROM inbound_events_v2
     WHERE (status = 'QUEUED' AND (claimed_at IS NULL OR claimed_at <= $3::timestamptz))
        OR (status = 'PROCESSING' AND (claimed_at IS NULL OR claimed_at < $2::timestamptz))
     ORDER BY created_at ASC
     LIMIT $1
     FOR UPDATE SKIP LOCKED
)
UPDATE inbound_events_v2 e
   SET status = 'PROCESSING', claimed_at = $3::timestamptz, claimed_by = $4
  FROM candidate
 WHERE e.id = candidate.id AND e.created_at = candidate.created_at
 RETURNING e.id, e.gateway_code, e.dedupe_key, e.headers_json, e.raw_body,
           e.signature_verified, e.status, e.processed_at, e.last_error, e.created_at,
           e.claimed_at, e.claimed_by";

/// The finalize: only the owner of the claim may move the row, and `signature_verified` is the
/// handler's own answer (`COALESCE($5, signature_verified)`), never an unconditional `true`.
/// Verification result, channel and attempt are persisted as `_pg_evidence` in `headers_json`
/// (reserved metadata keys are filtered by the handlers), so no result is discarded.
pub const INBOUND_V2_MARK_PROCESSED_SQL: &str = "UPDATE inbound_events_v2 \
     SET status = 'PROCESSED', signature_verified = COALESCE($5, signature_verified), \
         processed_at = $3::timestamptz, last_error = NULL, claimed_at = NULL, claimed_by = NULL, \
         headers_json = headers_json || jsonb_build_object('_pg_evidence', jsonb_build_object( \
             'result', $6::text, \
             'signatureVerified', COALESCE($5, signature_verified), \
             'attemptId', $7::text, \
             'channelId', $8::text, \
             'recordedAt', to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') \
         )) \
     WHERE id = $1 AND created_at = $2 AND claimed_by = $4 AND status = 'PROCESSING'";

/// The retry: back to `QUEUED` with the next-attempt gate in `claimed_at`.
pub const INBOUND_V2_MARK_RETRY_SQL: &str = "UPDATE inbound_events_v2 \
     SET status = 'QUEUED', claimed_at = $5::timestamptz, claimed_by = NULL, last_error = $3 \
     WHERE id = $1 AND created_at = $2 AND claimed_by = $4 AND status = 'PROCESSING'";

/// The terminal failure: `processed_at` is set and the row is never claimed again. The
/// `signature_verified` value is the handler's answer (`COALESCE($6, signature_verified)`), so a
/// post-verification failure keeps `true` and a rejection records `false`; it is never wiped.
pub const INBOUND_V2_MARK_FAILED_SQL: &str = "UPDATE inbound_events_v2 \
     SET status = 'FAILED', processed_at = $3::timestamptz, \
         signature_verified = COALESCE($6, signature_verified), \
         last_error = $5, claimed_at = NULL, claimed_by = NULL, \
         headers_json = headers_json || jsonb_build_object('_pg_evidence', jsonb_build_object( \
             'result', 'FAILED', \
             'signatureVerified', COALESCE($6, signature_verified), \
             'attemptId', $7::text, \
             'channelId', $8::text, \
             'error', substring($5::text for 1000), \
             'recordedAt', to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') \
         )) \
     WHERE id = $1 AND created_at = $2 AND claimed_by = $4 AND status = 'PROCESSING'";

/// Claim/steal a dedupe key row atomically (`SELECT ... FOR UPDATE` inside the caller's tx).
pub const INBOUND_V2_DEDUPE_SELECT_SQL: &str = "SELECT event_id, claimed_by, \
            (created_at > now() - ($3::bigint * interval '1 second')) AS lease_active \
       FROM inbound_event_dedupe \
      WHERE gateway_code = $1 AND dedupe_key = $2 \
      FOR UPDATE";

/// Insert a fresh dedupe claim; `ON CONFLICT DO NOTHING RETURNING 1` tells the caller it won.
pub const INBOUND_V2_DEDUPE_CLAIM_SQL: &str = "INSERT INTO inbound_event_dedupe \
        (gateway_code, dedupe_key, event_id, claimed_by, created_at) \
     VALUES ($1, $2, $3, $4, now()) \
     ON CONFLICT (gateway_code, dedupe_key) DO NOTHING \
     RETURNING 1";

/// Take over an expired claim (or a retry of the same event after its lease elapsed).
pub const INBOUND_V2_DEDUPE_TAKEOVER_SQL: &str = "UPDATE inbound_event_dedupe \
        SET event_id = $3, claimed_by = $4, created_at = now() \
      WHERE gateway_code = $1 AND dedupe_key = $2";

/// Mark the key completed (`claimed_by IS NULL`) in the same transaction as the v2 finalize.
pub const INBOUND_V2_DEDUPE_COMPLETE_SQL: &str = "UPDATE inbound_event_dedupe \
        SET claimed_by = NULL, event_id = $3, created_at = now() \
      WHERE gateway_code = $1 AND dedupe_key = $2 AND event_id = $3 AND claimed_by = $4";

/// Release a dedupe claim on a retryable failure so the next attempt is processed, not duplicate.
pub const INBOUND_V2_DEDUPE_RELEASE_SQL: &str = "DELETE FROM inbound_event_dedupe \
      WHERE gateway_code = $1 AND dedupe_key = $2 AND event_id = $3 AND claimed_by = $4";

/// The non-partitioned dedupe registry: `(gateway_code, dedupe_key)` primary key.
pub const INBOUND_V2_DEDUPE_TABLE: &str = "inbound_event_dedupe";

/// `readAttemptCount` (`InboundInboxWorker.ts:130`): `RETRY(n):…` → n, anything else → 0.
#[must_use]
pub fn attempt_count(processing_result: Option<&str>) -> i32 {
    let Some(result) = processing_result else {
        return 0;
    };
    let start = result.find(ATTEMPT_PATTERN_PREFIX);
    let Some(start) = start else {
        return 0;
    };
    let digits: String = result[start + ATTEMPT_PATTERN_PREFIX.len()..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse::<i32>().unwrap_or(0)
}

/// The retry-versus-fail decision (`InboundInboxWorker.ts:117-126`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboundDecision {
    /// Record `RETRY(attempt)`, release the claim, try again later.
    Retry,
    /// Record `FAILED(attempt)`, mark processed and open the operator case.
    Fail,
}

#[must_use]
pub fn classify_failure(retryable: bool, attempt: i32, max_attempts: i32) -> InboundDecision {
    if retryable && attempt.saturating_add(1) < max_attempts.max(1) {
        InboundDecision::Retry
    } else {
        InboundDecision::Fail
    }
}

#[must_use]
pub fn retry_result(attempt: i32, message: &str) -> String {
    bounded(&format!("RETRY({attempt}):{message}"))
}

#[must_use]
pub fn failed_result(attempt: i32, message: &str) -> String {
    bounded(&format!("FAILED({attempt}):{message}"))
}

fn bounded(value: &str) -> String {
    value.chars().take(500).collect()
}

/// The result of claiming the v2 dedupe registry key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DedupeClaim {
    Claimed,
    Duplicate,
    InFlight,
}

/// The worker. Singleton: the advisory-lock leader drains the inbox.
pub struct InboundInboxWorker {
    pool: PgPool,
    config: InboxConfig,
    handler: Arc<dyn InboundEventHandler>,
}

impl InboundInboxWorker {
    #[must_use]
    pub fn new(pool: PgPool, config: InboxConfig, handler: Arc<dyn InboundEventHandler>) -> Self {
        Self {
            pool,
            config,
            handler,
        }
    }

    /// Claims one batch with the durable lease.
    pub async fn claim_events(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<InboundEventRow>, WorkerError> {
        self.claim_events_with(now, self.config.batch_size).await
    }

    /// [`InboundInboxWorker::claim_events`] with an explicit batch size (`worker_controls`).
    pub async fn claim_events_with(
        &self,
        now: DateTime<Utc>,
        batch_size: i64,
    ) -> Result<Vec<InboundEventRow>, WorkerError> {
        let stale_before = now - chrono::Duration::seconds(self.config.claim_lease_seconds.max(1));
        let mut tx = self.pool.begin().await.map_err(inbox_error)?;
        let rows = sqlx::query_as::<_, InboundEventRow>(INBOUND_CLAIM_SQL)
            .bind(batch_size.max(1))
            .bind(stale_before)
            .bind(now)
            .bind(&self.config.worker_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(inbox_error)?;
        tx.commit().await.map_err(inbox_error)?;
        Ok(rows)
    }

    /// One tick: claim and process v1 `inbound_events` and partitioned v2 `inbound_events_v2`.
    pub async fn tick_once(&self) -> Result<u64, WorkerError> {
        self.tick_once_with(None).await
    }

    /// [`InboundInboxWorker::tick_once`] honouring the `worker_controls` batch size.
    pub async fn tick_once_with(
        &self,
        control: Option<&crate::runtime::WorkerControlSnapshot>,
    ) -> Result<u64, WorkerError> {
        let batch_size = control
            .and_then(|control| control.batch_size)
            .unwrap_or(self.config.batch_size)
            .clamp(1, 1_000);
        let events = self.claim_events_with(now_tz(), batch_size).await?;
        let mut count = events.len() as u64;
        for event in events {
            self.process_event(&event).await;
        }
        if self.v2_drain_enabled().await {
            count = count.saturating_add(self.drain_v2_events_with(batch_size).await?);
        }
        Ok(count)
    }

    /// Whether `inbound_events_v2` should be drained on this tick. The injected policy is
    /// evaluated per tick; without one the static configuration is used.
    pub async fn v2_drain_enabled(&self) -> bool {
        match &self.config.v2_drain_policy {
            Some(policy) => policy.v2_enabled(&self.pool).await,
            None => self.config.v2_enabled,
        }
    }

    /// The v2 drain: claim with the durable lease, dedupe, process, then finalize only while this
    /// node still owns the claim.
    async fn drain_v2_events_with(&self, batch_size: i64) -> Result<u64, WorkerError> {
        let claimed = self.claim_v2_events_with(now_tz(), batch_size).await?;
        let count = claimed.len() as u64;
        let mut first_error: Option<WorkerError> = None;
        for event in claimed {
            if let Err(error) = self.process_v2_event(&event).await {
                error!(
                    event_id = event.id,
                    %error,
                    "inbound inbox v2: could not finalize the event"
                );
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(count),
        }
    }

    /// Claims v2 rows: `QUEUED` whose backoff gate passed and `PROCESSING` whose lease expired.
    pub async fn claim_v2_events(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<InboundEventV2Row>, WorkerError> {
        self.claim_v2_events_with(now, self.config.batch_size).await
    }

    /// [`InboundInboxWorker::claim_v2_events`] with an explicit batch size.
    pub async fn claim_v2_events_with(
        &self,
        now: DateTime<Utc>,
        batch_size: i64,
    ) -> Result<Vec<InboundEventV2Row>, WorkerError> {
        let stale_before = now - chrono::Duration::seconds(self.config.claim_lease_seconds.max(1));
        let claimed = sqlx::query_as::<_, InboundEventV2Row>(INBOUND_V2_CLAIM_SQL)
            .bind(batch_size.max(1))
            .bind(stale_before)
            .bind(now)
            .bind(&self.config.worker_id)
            .fetch_all(&self.pool)
            .await;
        match claimed {
            Ok(rows) => Ok(rows),
            Err(error) if crate::db::sqlstate(&error).as_deref() == Some("42P01") => Ok(Vec::new()),
            Err(error) => Err(inbox_error(error)),
        }
    }

    /// Dedupe claim + handler + finalize for one claimed v2 row.
    ///
    /// The dedupe registry row is claimed with a lease (`claimed_by` + `created_at`) BEFORE the
    /// handler runs; a retryable failure releases that claim so the retry is processed instead of
    /// being mistaken for a duplicate, and a crash is recoverable once the lease elapses. A
    /// completed row has `claimed_by IS NULL` and makes later deliveries `DUPLICATE`.
    ///
    /// Public so an operator/test harness can drive one already-claimed row directly; the normal
    /// path is [`InboundInboxWorker::tick_once`].
    pub async fn process_v2_event(&self, event: &InboundEventV2Row) -> Result<(), WorkerError> {
        match self.claim_v2_dedupe(event).await? {
            DedupeClaim::Duplicate => {
                self.mark_v2_processed(event, "DUPLICATE", None, None, None, false)
                    .await?;
                return Ok(());
            }
            DedupeClaim::InFlight => {
                let attempt = attempt_count(event.last_error.as_deref()).max(1);
                let retry_at = now_tz() + chrono::Duration::seconds(5);
                self.mark_v2_retry(event, attempt, "DUPLICATE_IN_PROGRESS", retry_at)
                    .await?;
                return Ok(());
            }
            DedupeClaim::Claimed => {}
        }
        match self.handler.handle_v2(event).await {
            Ok(outcome) => {
                self.mark_v2_processed(
                    event,
                    outcome.recorded_result(),
                    outcome.signature_verified,
                    outcome.channel_id,
                    outcome.attempt_id,
                    true,
                )
                .await?;
                Ok(())
            }
            Err(err) => {
                let attempt = attempt_count(event.last_error.as_deref()).saturating_add(1);
                match classify_failure(err.retryable, attempt - 1, self.config.max_attempts) {
                    InboundDecision::Retry => {
                        let retry_at = self.v2_retry_at(event, attempt, now_tz());
                        self.mark_v2_retry(event, attempt, &err.message, retry_at)
                            .await?;
                        Ok(())
                    }
                    InboundDecision::Fail => {
                        let finalized = self
                            .mark_v2_failed(event, attempt, &err.message, err.signature_verified)
                            .await?;
                        if finalized {
                            self.open_v2_failure_case(event, &err.message).await;
                        }
                        Ok(())
                    }
                }
            }
        }
    }

    /// Atomically claims the `(gateway_code, dedupe_key)` registry row.
    async fn claim_v2_dedupe(&self, event: &InboundEventV2Row) -> Result<DedupeClaim, WorkerError> {
        let lease_seconds = self.config.claim_lease_seconds.max(1);
        for attempt in 0..2 {
            let mut tx = self.pool.begin().await.map_err(inbox_error)?;
            let existing = sqlx::query(INBOUND_V2_DEDUPE_SELECT_SQL)
                .bind(&event.gateway_code)
                .bind(&event.dedupe_key)
                .bind(lease_seconds)
                .fetch_optional(&mut *tx)
                .await
                .map_err(inbox_error)?;
            if let Some(row) = existing {
                let event_id: i64 = row.try_get("event_id").map_err(inbox_error)?;
                let claimed_by: Option<String> = row.try_get("claimed_by").map_err(inbox_error)?;
                let lease_active: bool = row.try_get("lease_active").map_err(inbox_error)?;
                if claimed_by.is_none() {
                    // Completed: another delivery of this callback already succeeded.
                    tx.rollback().await.map_err(inbox_error)?;
                    return Ok(DedupeClaim::Duplicate);
                }
                if lease_active {
                    tx.rollback().await.map_err(inbox_error)?;
                    return Ok(DedupeClaim::InFlight);
                }
                // Expired lease: steal the claim for this event (also covers a retry of the same
                // row after a crashed node left the lease behind).
                sqlx::query(INBOUND_V2_DEDUPE_TAKEOVER_SQL)
                    .bind(&event.gateway_code)
                    .bind(&event.dedupe_key)
                    .bind(event.id)
                    .bind(&self.config.worker_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(inbox_error)?;
                tx.commit().await.map_err(inbox_error)?;
                let _ = event_id;
                return Ok(DedupeClaim::Claimed);
            }
            let inserted = sqlx::query(INBOUND_V2_DEDUPE_CLAIM_SQL)
                .bind(&event.gateway_code)
                .bind(&event.dedupe_key)
                .bind(event.id)
                .bind(&self.config.worker_id)
                .execute(&mut *tx)
                .await
                .map_err(inbox_error)?
                .rows_affected();
            if inserted == 1 {
                tx.commit().await.map_err(inbox_error)?;
                return Ok(DedupeClaim::Claimed);
            }
            tx.rollback().await.map_err(inbox_error)?;
            if attempt == 1 {
                return Err(WorkerError::Failed(
                    "inbound inbox v2: concurrent dedupe claim could not be resolved".to_owned(),
                ));
            }
        }
        Err(WorkerError::Failed(
            "inbound inbox v2: dedupe claim loop exhausted".to_owned(),
        ))
    }

    /// The next attempt instant of a retry: the `gateway-inquiry` retry policy when loaded, the
    /// claim lease otherwise.
    fn v2_retry_at(
        &self,
        event: &InboundEventV2Row,
        attempt: i32,
        now: DateTime<Utc>,
    ) -> DateTime<Utc> {
        let fallback_ms = u64::try_from(self.config.claim_lease_seconds.max(1))
            .unwrap_or(120)
            .saturating_mul(1_000);
        let sample =
            crate::lifecycle_workers::notification::jitter_sample(&event.dedupe_key, attempt);
        let delay_ms = self
            .config
            .policy
            .as_deref()
            .and_then(|policy| {
                policy.retry_delay_ms(
                    crate::policy_registry::RETRY_INBOUND_INBOX,
                    u32::try_from(attempt.max(1)).unwrap_or(1),
                    sample,
                )
            })
            .unwrap_or(fallback_ms);
        now + chrono::Duration::milliseconds(i64::try_from(delay_ms).unwrap_or(120_000))
    }

    fn v2_evidence_ids(
        event: &InboundEventV2Row,
        channel_id: Option<Uuid>,
        attempt_id: Option<Uuid>,
    ) -> (Option<String>, Option<String>) {
        // The handler's own attribution wins; on a duplicate/retry row or a handler that does
        // not repeat the metadata, fall back to the v2 envelope headers so the evidence row keeps
        // the channel/attempt it was queued for.
        let header_uuid = |key: &str| {
            event
                .headers_json
                .get(key)
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value.trim()).ok())
        };
        let attempt = attempt_id.or_else(|| header_uuid("_pg_attempt_id"));
        let channel = channel_id.or_else(|| header_uuid("_pg_channel_id"));
        (
            channel.map(|id| id.to_string()),
            attempt.map(|id| id.to_string()),
        )
    }

    #[allow(clippy::too_many_arguments)]
    async fn mark_v2_processed(
        &self,
        event: &InboundEventV2Row,
        result: &str,
        signature_verified: Option<bool>,
        channel_id: Option<Uuid>,
        attempt_id: Option<Uuid>,
        complete_dedupe: bool,
    ) -> Result<bool, WorkerError> {
        let mut tx = self.pool.begin().await.map_err(inbox_error)?;
        let result_text: String = result.chars().take(500).collect();
        let (channel_text, attempt_text) = Self::v2_evidence_ids(event, channel_id, attempt_id);
        let updated = sqlx::query(INBOUND_V2_MARK_PROCESSED_SQL)
            .bind(event.id)
            .bind(event.created_at)
            .bind(now_tz())
            .bind(&self.config.worker_id)
            .bind(signature_verified)
            .bind(&result_text)
            .bind(&attempt_text)
            .bind(&channel_text)
            .execute(&mut *tx)
            .await
            .map_err(inbox_error)?
            .rows_affected();
        if updated == 0 {
            let _ = tx.rollback().await;
            warn!(
                event_id = event.id,
                "inbound inbox v2: claim was lost before the result was recorded"
            );
            return Ok(false);
        }
        if complete_dedupe {
            let completed = sqlx::query(INBOUND_V2_DEDUPE_COMPLETE_SQL)
                .bind(&event.gateway_code)
                .bind(&event.dedupe_key)
                .bind(event.id)
                .bind(&self.config.worker_id)
                .execute(&mut *tx)
                .await
                .map_err(inbox_error)?
                .rows_affected();
            if completed == 0 {
                let _ = tx.rollback().await;
                warn!(
                    event_id = event.id,
                    "inbound inbox v2: dedupe claim was lost before the result was recorded"
                );
                return Ok(false);
            }
        }
        tx.commit().await.map_err(inbox_error)?;
        Ok(true)
    }

    async fn mark_v2_retry(
        &self,
        event: &InboundEventV2Row,
        attempt: i32,
        message: &str,
        retry_at: DateTime<Utc>,
    ) -> Result<bool, WorkerError> {
        let mut tx = self.pool.begin().await.map_err(inbox_error)?;
        let updated = sqlx::query(INBOUND_V2_MARK_RETRY_SQL)
            .bind(event.id)
            .bind(event.created_at)
            .bind(retry_result(attempt, message))
            .bind(&self.config.worker_id)
            .bind(retry_at)
            .execute(&mut *tx)
            .await
            .map_err(inbox_error)?
            .rows_affected();
        if updated == 0 {
            let _ = tx.rollback().await;
            warn!(
                event_id = event.id,
                "inbound inbox v2: claim was lost before the retry was recorded"
            );
            return Ok(false);
        }
        // Release the dedupe claim so the next attempt processes instead of being DUPLICATE.
        sqlx::query(INBOUND_V2_DEDUPE_RELEASE_SQL)
            .bind(&event.gateway_code)
            .bind(&event.dedupe_key)
            .bind(event.id)
            .bind(&self.config.worker_id)
            .execute(&mut *tx)
            .await
            .map_err(inbox_error)?;
        tx.commit().await.map_err(inbox_error)?;
        Ok(true)
    }

    async fn mark_v2_failed(
        &self,
        event: &InboundEventV2Row,
        attempt: i32,
        message: &str,
        signature_verified: Option<bool>,
    ) -> Result<bool, WorkerError> {
        let mut tx = self.pool.begin().await.map_err(inbox_error)?;
        let (channel_text, attempt_text) = Self::v2_evidence_ids(event, None, None);
        let updated = sqlx::query(INBOUND_V2_MARK_FAILED_SQL)
            .bind(event.id)
            .bind(event.created_at)
            .bind(now_tz())
            .bind(&self.config.worker_id)
            .bind(failed_result(attempt, message))
            .bind(signature_verified)
            .bind(&attempt_text)
            .bind(&channel_text)
            .execute(&mut *tx)
            .await
            .map_err(inbox_error)?
            .rows_affected();
        if updated == 0 {
            let _ = tx.rollback().await;
            return Ok(false);
        }
        // Keep the key complete so a later duplicate delivery is acknowledged as DUPLICATE rather
        // than opening a second failure case for the same callback.
        sqlx::query(INBOUND_V2_DEDUPE_COMPLETE_SQL)
            .bind(&event.gateway_code)
            .bind(&event.dedupe_key)
            .bind(event.id)
            .bind(&self.config.worker_id)
            .execute(&mut *tx)
            .await
            .map_err(inbox_error)?;
        tx.commit().await.map_err(inbox_error)?;
        Ok(true)
    }

    /// A terminal v2 failure opens one P2 case, like the v1 path.
    async fn open_v2_failure_case(&self, event: &InboundEventV2Row, message: &str) {
        let notes = format!(
            "Queued inbound event {} ({} / {}) failed processing: {message}",
            event.id, event.gateway_code, event.dedupe_key
        );
        let notes: String = notes.chars().take(1000).collect();
        let mut tx = match self.pool.begin().await {
            Ok(tx) => tx,
            Err(error) => {
                error!(event_id = event.id, %error, "inbound inbox v2: cannot open the operator case");
                return;
            }
        };
        let result = raise_unkeyed_attempt_case(
            &mut tx,
            None,
            CaseKind::Unknown,
            MonitorPriority::P2,
            INBOUND_CASE_SLA_HOURS,
            &notes,
            now_utc(),
        )
        .await;
        match result {
            Ok(_) => {
                if let Err(error) = tx.commit().await {
                    error!(event_id = event.id, %error, "inbound inbox v2: cannot commit the operator case");
                }
            }
            Err(error) => {
                error!(event_id = event.id, %error, "inbound inbox v2: unable to open operator case");
            }
        }
    }

    async fn process_event(&self, event: &InboundEventRow) {
        let attempt = attempt_count(event.processing_result.as_deref());
        match self.handler.handle(event).await {
            Ok(outcome) => {
                if let Err(error) = self.mark_processed(event, outcome.recorded_result()).await {
                    warn!(event_id = %event.id, %error, "inbound inbox: cannot record the result");
                }
            }
            Err(error) => {
                match classify_failure(error.retryable, attempt, self.config.max_attempts) {
                    InboundDecision::Retry => {
                        if let Err(write_error) =
                            self.mark_retry(event, attempt + 1, &error.message).await
                        {
                            warn!(event_id = %event.id, %write_error, "inbound inbox: cannot record the retry");
                        }
                    }
                    InboundDecision::Fail => {
                        let failed = self.mark_failed(event, attempt + 1, &error.message).await;
                        match failed {
                            Ok(true) => self.open_operator_case(event, &error.message).await,
                            Ok(false) => {
                                warn!(event_id = %event.id, "inbound inbox: claim was lost before the failure was recorded");
                            }
                            Err(write_error) => {
                                warn!(event_id = %event.id, %write_error, "inbound inbox: cannot record the failure");
                            }
                        }
                    }
                }
            }
        }
    }

    /// Records the result only while this node still owns the claim.
    pub async fn mark_processed(
        &self,
        event: &InboundEventRow,
        result: &str,
    ) -> Result<bool, WorkerError> {
        let now = now_utc();
        let updated = sqlx::query(INBOUND_MARK_PROCESSED_SQL)
            .bind(now)
            .bind(result.chars().take(500).collect::<String>())
            .bind(event.id)
            .bind(&self.config.worker_id)
            .execute(&self.pool)
            .await
            .map_err(inbox_error)?
            .rows_affected();
        if updated == 0 {
            warn!(event_id = %event.id, "inbound inbox: claim was lost before the result was recorded");
        }
        Ok(updated > 0)
    }

    pub async fn mark_retry(
        &self,
        event: &InboundEventRow,
        attempt: i32,
        message: &str,
    ) -> Result<bool, WorkerError> {
        let updated = sqlx::query(INBOUND_MARK_RETRY_SQL)
            .bind(retry_result(attempt, message))
            .bind(now_utc())
            .bind(event.id)
            .bind(&self.config.worker_id)
            .execute(&self.pool)
            .await
            .map_err(inbox_error)?
            .rows_affected();
        Ok(updated > 0)
    }

    pub async fn mark_failed(
        &self,
        event: &InboundEventRow,
        attempt: i32,
        message: &str,
    ) -> Result<bool, WorkerError> {
        let updated = sqlx::query(INBOUND_MARK_FAILED_SQL)
            .bind(now_utc())
            .bind(failed_result(attempt, message))
            .bind(event.id)
            .bind(&self.config.worker_id)
            .execute(&self.pool)
            .await
            .map_err(inbox_error)?
            .rows_affected();
        Ok(updated > 0)
    }

    /// One P2 `UNKNOWN` case with a 4 h SLA (`InboundInboxWorker.ts:195`).
    async fn open_operator_case(&self, event: &InboundEventRow, message: &str) {
        let notes = format!("Inbound event {} failed processing: {message}", event.id);
        let notes: String = notes.chars().take(1000).collect();
        let mut tx = match self.pool.begin().await {
            Ok(tx) => tx,
            Err(error) => {
                error!(event_id = %event.id, %error, "inbound inbox: cannot open the operator case");
                return;
            }
        };
        let result = raise_unkeyed_attempt_case(
            &mut tx,
            event.attempt_id,
            CaseKind::Unknown,
            MonitorPriority::P2,
            INBOUND_CASE_SLA_HOURS,
            &notes,
            now_utc(),
        )
        .await;
        match result {
            Ok(_) => {
                if let Err(error) = tx.commit().await {
                    error!(event_id = %event.id, %error, "inbound inbox: cannot commit the operator case");
                }
            }
            Err(error) => {
                error!(event_id = %event.id, %error, "inbound inbox: unable to open operator case");
            }
        }
    }

    /// `persistInboundEvent` (`InboundInboxWorker.ts:213`): the callback route's idempotent insert.
    pub async fn persist_inbound_event(
        &self,
        input: PersistInboundEvent<'_>,
    ) -> Result<PersistInboundEventResult, WorkerError> {
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM inbound_events WHERE channel_id = $1::uuid AND dedupe_key = $2 LIMIT 1",
        )
        .bind(input.channel_id)
        .bind(input.dedupe_key)
        .fetch_optional(&self.pool)
        .await
        .map_err(inbox_error)?;
        if let Some(id) = existing {
            return Ok(PersistInboundEventResult {
                id,
                duplicate: true,
            });
        }
        let now = now_utc();
        let body = input.raw_body.to_vec();
        sqlx::query(
            "INSERT INTO inbound_events (id, created_at, updated_at, channel_id, gateway_id, env,
                    raw_body_bytes, redacted_headers_json, source_ip, verified, verification_error,
                    dedupe_key, attempt_id, received_at)
             VALUES ($1, $2, $2, $3::uuid, $4::uuid, $5, $6, $7::jsonb, $8, $9, $10, $11, $12::uuid, $2)",
        )
        .bind(Uuid::new_v4())
        .bind(now)
        .bind(input.channel_id)
        .bind(input.gateway_id)
        .bind(input.env)
        .bind(body)
        .bind(input.headers)
        .bind(input.source_ip)
        .bind(input.verified)
        .bind(input.verification_error)
        .bind(input.dedupe_key)
        .bind(input.attempt_id)
        .execute(&self.pool)
        .await
        .map_err(inbox_error)?;
        let id: Uuid = sqlx::query_scalar(
            "SELECT id FROM inbound_events WHERE channel_id = $1::uuid AND dedupe_key = $2 LIMIT 1",
        )
        .bind(input.channel_id)
        .bind(input.dedupe_key)
        .fetch_one(&self.pool)
        .await
        .map_err(inbox_error)?;
        Ok(PersistInboundEventResult {
            id,
            duplicate: false,
        })
    }
}

#[derive(Debug, Clone)]
pub struct PersistInboundEvent<'a> {
    pub channel_id: Uuid,
    pub gateway_id: Uuid,
    pub env: &'a str,
    pub raw_body: &'a [u8],
    pub headers: Value,
    pub source_ip: Option<&'a str>,
    pub verified: bool,
    pub verification_error: Option<&'a str>,
    pub dedupe_key: &'a str,
    pub attempt_id: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PersistInboundEventResult {
    pub id: Uuid,
    pub duplicate: bool,
}

#[async_trait]
impl Worker for InboundInboxWorker {
    fn name(&self) -> &'static str {
        "InboundInbox"
    }

    fn leader_key(&self) -> &'static str {
        "InboundInboxWorker"
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(self.config.interval_ms.max(1))
    }

    fn singleton(&self) -> bool {
        true
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() {
            return Ok(WorkerOutcome::Deferred);
        }
        if ctx.dry_run() {
            warn!("inbound inbox: worker_controls dry_run is on; the queues are not drained");
            return Ok(WorkerOutcome::Skipped);
        }
        let processed = self.tick_once_with(ctx.control.as_ref()).await?;
        if processed == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(processed))
        }
    }
}

fn inbox_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("inbound inbox: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(result: Option<&str>, verified: bool) -> InboundEventRow {
        InboundEventRow {
            id: Uuid::now_v7(),
            channel_id: Uuid::now_v7(),
            gateway_id: Uuid::now_v7(),
            env: "LIVE".to_owned(),
            raw_body_bytes: Vec::new(),
            redacted_headers_json: serde_json::json!({}),
            source_ip: None,
            verified,
            verification_error: None,
            dedupe_key: "dedupe".to_owned(),
            attempt_id: None,
            received_at: now_utc(),
            processed_at: None,
            processing_result: result.map(str::to_owned),
            claimed_at: None,
            claimed_by: None,
        }
    }

    #[test]
    fn attempt_count_reads_only_the_retry_marker() {
        assert_eq!(attempt_count(None), 0);
        assert_eq!(attempt_count(Some("PROCESSED")), 0);
        assert_eq!(attempt_count(Some("SKIPPED")), 0);
        assert_eq!(attempt_count(Some("RETRY(2):timeout")), 2);
        assert_eq!(attempt_count(Some("RETRY(0):x")), 0);
        // A terminal failure does not carry the retry count (TS parity).
        assert_eq!(attempt_count(Some("FAILED(4):nope")), 0);
        assert_eq!(attempt_count(Some("prefix RETRY(7):x")), 7);
    }

    #[test]
    fn retry_below_the_attempt_limit_and_fail_at_it() {
        assert_eq!(classify_failure(true, 0, 5), InboundDecision::Retry);
        assert_eq!(classify_failure(true, 3, 5), InboundDecision::Retry);
        assert_eq!(classify_failure(true, 4, 5), InboundDecision::Fail);
        assert_eq!(classify_failure(true, 5, 5), InboundDecision::Fail);
        assert_eq!(classify_failure(false, 0, 5), InboundDecision::Fail);
        // A zero/negative limit still fails instead of retrying forever.
        assert_eq!(classify_failure(true, 0, 0), InboundDecision::Fail);
    }

    #[test]
    fn result_markers_are_bounded_and_shaped_like_typescript() {
        assert_eq!(retry_result(1, "timeout"), "RETRY(1):timeout");
        assert_eq!(failed_result(5, "boom"), "FAILED(5):boom");
        let long = retry_result(2, &"x".repeat(2_000));
        assert_eq!(long.chars().count(), 500);
        assert!(long.starts_with("RETRY(2):"));
    }

    #[test]
    fn outcome_defaults_match_mark_processed() {
        assert_eq!(InboundOutcome::processed().recorded_result(), "PROCESSED");
        assert_eq!(InboundOutcome::skipped().recorded_result(), "SKIPPED");
        let custom = InboundOutcome {
            processed: true,
            result: Some("DUPLICATE".to_owned()),
            signature_verified: Some(true),
            channel_id: None,
            attempt_id: None,
        };
        assert_eq!(custom.recorded_result(), "DUPLICATE");
        // The v1 handler does not report the signature; the v2 queue only stores a real answer.
        assert_eq!(InboundOutcome::processed().signature_verified, None);
        assert_eq!(
            InboundOutcome::processed_verified(Some("SUCCEEDED".to_owned())).signature_verified,
            Some(true)
        );
        assert_eq!(
            InboundOutcome::rejected_verification(None).signature_verified,
            Some(false)
        );
    }

    #[test]
    fn the_v2_claim_uses_the_lease_and_reclaims_expired_processing() {
        assert!(INBOUND_V2_CLAIM_SQL.contains("FOR UPDATE SKIP LOCKED"));
        assert!(
            INBOUND_V2_CLAIM_SQL
                .contains("status = 'QUEUED' AND (claimed_at IS NULL OR claimed_at <= $3"),
            "a retried row waits for its backoff gate"
        );
        assert!(
            INBOUND_V2_CLAIM_SQL
                .contains("status = 'PROCESSING' AND (claimed_at IS NULL OR claimed_at < $2"),
            "a crashed node's lease must be reclaimable"
        );
        assert!(INBOUND_V2_CLAIM_SQL.contains("claimed_by = $4"));
        assert!(INBOUND_V2_CLAIM_SQL.contains("ORDER BY created_at ASC"));
        // The partition key must stay in the WHERE clause of the UPDATE.
        assert!(INBOUND_V2_CLAIM_SQL.contains("e.created_at = candidate.created_at"));
    }

    #[test]
    fn the_v2_finalizers_only_touch_the_owner_of_the_claim() {
        for sql in [
            INBOUND_V2_MARK_PROCESSED_SQL,
            INBOUND_V2_MARK_RETRY_SQL,
            INBOUND_V2_MARK_FAILED_SQL,
        ] {
            assert!(sql.contains("claimed_by = $4"), "{sql}");
            assert!(sql.contains("status = 'PROCESSING'"), "{sql}");
        }
        // `signature_verified` comes from the handler, never an unconditional true.
        assert!(INBOUND_V2_MARK_PROCESSED_SQL.contains("COALESCE($5, signature_verified)"));
        assert!(!INBOUND_V2_MARK_PROCESSED_SQL.contains("signature_verified = true"));
        // The retry gate is the next-attempt instant, not a column that does not exist.
        assert!(INBOUND_V2_MARK_RETRY_SQL.contains("claimed_at = $5"));
        assert!(!INBOUND_V2_MARK_RETRY_SQL.contains("next_attempt_at"));
        // The failure is terminal and preserves an already-verified signature.
        assert!(INBOUND_V2_MARK_FAILED_SQL.contains("status = 'FAILED'"));
        assert!(INBOUND_V2_MARK_FAILED_SQL.contains("processed_at = $3"));
        assert!(INBOUND_V2_MARK_FAILED_SQL.contains("COALESCE($6, signature_verified)"));
        // Evidence is persisted on the v2 row instead of being discarded/sent to a v1 table.
        assert!(INBOUND_V2_MARK_PROCESSED_SQL.contains("'_pg_evidence'"));
        assert!(INBOUND_V2_MARK_PROCESSED_SQL.contains("attemptId"));
        assert!(INBOUND_V2_MARK_PROCESSED_SQL.contains("channelId"));
    }

    #[test]
    fn the_v2_dedupe_claim_is_leased_and_released_on_retry() {
        assert!(INBOUND_V2_DEDUPE_SELECT_SQL.contains("FOR UPDATE"));
        assert!(INBOUND_V2_DEDUPE_SELECT_SQL.contains("lease_active"));
        assert!(INBOUND_V2_DEDUPE_CLAIM_SQL
            .contains("ON CONFLICT (gateway_code, dedupe_key) DO NOTHING"));
        assert!(INBOUND_V2_DEDUPE_TAKEOVER_SQL.contains("created_at = now()"));
        assert!(INBOUND_V2_DEDUPE_COMPLETE_SQL.contains("claimed_by = NULL"));
        assert!(INBOUND_V2_DEDUPE_RELEASE_SQL.starts_with("DELETE FROM inbound_event_dedupe"));
        assert_eq!(INBOUND_V2_DEDUPE_TABLE, "inbound_event_dedupe");
    }

    #[test]
    fn claim_and_finalize_sql_keep_the_lease_and_the_owner() {
        assert!(INBOUND_CLAIM_SQL.contains("FOR UPDATE SKIP LOCKED"));
        assert!(INBOUND_CLAIM_SQL.contains("claimed_at IS NULL OR claimed_at < $2"));
        assert!(INBOUND_CLAIM_SQL.contains("claimed_by = $4"));
        assert!(INBOUND_CLAIM_SQL.contains("ORDER BY received_at ASC"));
        for sql in [
            INBOUND_MARK_PROCESSED_SQL,
            INBOUND_MARK_RETRY_SQL,
            INBOUND_MARK_FAILED_SQL,
        ] {
            assert!(sql.contains("claimed_by = $4"));
            assert!(sql.contains("processed_at IS NULL"));
            assert!(sql.contains("claimed_at = NULL"));
        }
    }

    #[test]
    fn default_worker_id_prefers_node_id() {
        // The environment is process-wide; only assert that a value is always produced.
        assert!(!default_worker_id().trim().is_empty());
    }

    #[test]
    fn transient_errors_are_retryable() {
        // sqlx errors cannot be constructed with a SQLSTATE without a database, so the mapping is
        // covered through the pure classifier above and the db helper test.
        let error = InboundError::retryable("deadlock");
        assert!(error.retryable);
        let error = InboundError::terminal("bad signature");
        assert!(!error.retryable);
    }

    #[test]
    fn row_shape_is_stable() {
        let event = row(Some("RETRY(1):x"), true);
        assert_eq!(attempt_count(event.processing_result.as_deref()), 1);
        assert!(event.verified);
    }
}
