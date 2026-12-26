//! The durable background job queue and its handlers.
//!
//! Ports `core-back/engine/workers/BackgroundJobWorker.ts`,
//! `core-back/engine/workers/BackgroundJobHandlers.ts` and the CSV/JSON subset of
//! `core-back/engine/reconciliation/StatementIngestor.ts`.
//!
//! The queue is drained by stateless nodes: every node claims the due jobs with
//! `SELECT … FOR UPDATE SKIP LOCKED` inside one transaction and marks them `RUNNING` in the same
//! transaction, so two nodes never work on one job. A job left `RUNNING` by a crashed node is
//! re-queued once its lease expires.
//!
//! Failure semantics (`OUTBOX_MAX_ATTEMPTS` and `backoffDelayMs` of `workerRuntime.ts`): a handler
//! that throws re-queues the job with `30 s * 2^(attempt-1)` (cap 30 min) until the row's
//! `max_attempts` (default 5), then `FAILED`. A handler must therefore be idempotent.
//!
//! Handlers registered here: `RECONCILIATION_RUN`, `REFUND_INQUIRY` and (through a governance port)
//! `ADJUSTMENT_EXECUTION`. The reconciliation ingestion is idempotent on `reconciliation_runs
//! .ingested_at`; the mark is a conditional update, so a retried job rolls its own work back instead
//! of matching the statement twice.
//!
//! Deviation (reported with the task): the ledger posting of the fee variance / settlement sweep and
//! the governance execution are ports. `pg-ledger`'s raw-SQL poster belongs to the ledger owner and
//! `executeApprovalSubject` to the governance crate; this worker owns the queue, the parsing, the
//! matching and the follow-up.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, PgPool, Row};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::cases::{
    raise_keyed_case, write_system_audit, CaseKind, KeyedCaseInput, MonitorPriority, SystemAudit,
};
use crate::db::now_utc;
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

/// The TS class name (health key).
pub const WORKER_NAME: &str = "BackgroundJobWorker";

const MINUTE_MS: i64 = 60_000;

/// Result values of `reconciliation_items.result`.
pub const RECON_MATCHED: &str = "MATCHED";
pub const RECON_AMOUNT_MISMATCH: &str = "AMOUNT_MISMATCH";
pub const RECON_MISSING_AT_GATEWAY: &str = "MISSING_AT_GATEWAY";
pub const RECON_MISSING_LOCALLY: &str = "MISSING_LOCALLY";
pub const RECON_DUPLICATE: &str = "DUPLICATE";

/// Row types of a statement line.
pub const ROW_SETTLEMENT: &str = "SETTLEMENT";
pub const ROW_CHARGEBACK: &str = "CHARGEBACK";
pub const ROW_FEE: &str = "FEE";
pub const ROW_REVERSAL: &str = "REVERSAL";
pub const ROW_UNKNOWN: &str = "UNKNOWN";

/// The error code of an upload in a format no parser is registered for.
pub const XLSX_PARSER_UNAVAILABLE: &str = "XLSX_PARSER_UNAVAILABLE";

/// `DEFAULT_REFUND_INQUIRY_BACKOFF_SECONDS`.
pub const DEFAULT_REFUND_INQUIRY_BACKOFF_SECONDS: [i64; 5] = [60, 300, 900, 1800, 3600];
/// `DEFAULT_REFUND_INQUIRY_WINDOW_SECONDS`.
pub const DEFAULT_REFUND_INQUIRY_WINDOW_SECONDS: i64 = 24 * 60 * 60;
/// `DEFAULT_REFUND_INQUIRY_CASE_SLA_HOURS`.
pub const DEFAULT_REFUND_INQUIRY_CASE_SLA_HOURS: i64 = 24;
/// `DEFAULT_REFUND_INQUIRY_JOB_MAX_ATTEMPTS`.
pub const DEFAULT_REFUND_INQUIRY_JOB_MAX_ATTEMPTS: i32 = 5;
/// `REFUND_INQUIRY_REFERENCE_TYPE`.
pub const REFUND_INQUIRY_REFERENCE_TYPE: &str = "ADJUSTMENT";

/// One `background_jobs` row.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundJobRow {
    pub id: Uuid,
    pub job_type: String,
    pub reference_type: String,
    pub reference_id: String,
    pub payload_json: Value,
    pub attempts: i32,
    pub max_attempts: i32,
}

/// The handler of one kind of job.
#[async_trait]
pub trait BackgroundJobHandler: Send + Sync {
    async fn handle(&self, job: &BackgroundJobRow) -> Result<(), WorkerError>;
}

/// Job-type → handler.
#[derive(Clone, Default)]
pub struct BackgroundJobHandlers {
    handlers: BTreeMap<String, Arc<dyn BackgroundJobHandler>>,
}

impl BackgroundJobHandlers {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with_handler(
        mut self,
        job_type: impl Into<String>,
        handler: Arc<dyn BackgroundJobHandler>,
    ) -> Self {
        self.handlers.insert(job_type.into(), handler);
        self
    }

    #[must_use]
    pub fn get(&self, job_type: &str) -> Option<Arc<dyn BackgroundJobHandler>> {
        self.handlers.get(job_type).cloned()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.handlers.is_empty()
    }

    #[must_use]
    pub fn job_types(&self) -> Vec<&str> {
        self.handlers.keys().map(String::as_str).collect()
    }
}

impl std::fmt::Debug for BackgroundJobHandlers {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BackgroundJobHandlers")
            .field("job_types", &self.job_types())
            .finish()
    }
}

/// The three production handlers of `productionRuntime.ts`: the reconciliation run, the refund
/// inquiry and (when the governance port is wired) the adjustment execution.
#[must_use]
pub fn default_background_job_handlers(
    reconciliation: ReconciliationHandlerConfig,
    refund_inquiry: RefundInquiryHandlerConfig,
    adjustment: Option<Arc<dyn AdjustmentExecutor>>,
) -> BackgroundJobHandlers {
    let mut handlers = BackgroundJobHandlers::new()
        .with_handler(
            "RECONCILIATION_RUN",
            Arc::new(ReconciliationJobHandler::new(reconciliation)),
        )
        .with_handler(
            "REFUND_INQUIRY",
            Arc::new(RefundInquiryJobHandler::new(refund_inquiry)),
        );
    if let Some(executor) = adjustment {
        handlers = handlers.with_handler(
            "ADJUSTMENT_EXECUTION",
            Arc::new(AdjustmentJobHandler::new(executor)),
        );
    }
    handlers
}

/// `BackgroundJobWorkerDeps` as an explicit configuration.
#[derive(Clone)]
pub struct BackgroundJobConfig {
    pub pool: PgPool,
    pub interval_ms: i64,
    pub batch_size: i64,
    pub lease_seconds: i64,
    pub base_backoff_ms: i64,
    pub max_backoff_ms: i64,
    pub default_max_attempts: i32,
}

impl BackgroundJobConfig {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            interval_ms: 2_000,
            batch_size: 10,
            lease_seconds: 300,
            base_backoff_ms: 30_000,
            max_backoff_ms: 30 * MINUTE_MS,
            default_max_attempts: 5,
        }
    }

    #[must_use]
    pub fn with_batch_size(mut self, batch_size: i64) -> Self {
        self.batch_size = batch_size;
        self
    }
}

/// A job row together with the exact `locked_at`/`attempts` fence its claim holds.
///
/// The existing `background_jobs` columns carry the lease token: `locked_at` is the claim instant
/// and `attempts` is incremented when an expired lease is recovered, so a stale worker's
/// `succeed`/`fail` can never overwrite a row that was reclaimed (even when the recovery and the
/// new claim happen in the same millisecond).
#[derive(Debug, Clone)]
struct ClaimedJob {
    job: BackgroundJobRow,
    lease_at: NaiveDateTime,
}

/// The durable job queue.
pub struct BackgroundJobWorker {
    config: BackgroundJobConfig,
    handlers: BackgroundJobHandlers,
}

impl BackgroundJobWorker {
    #[must_use]
    pub fn new(config: BackgroundJobConfig, handlers: BackgroundJobHandlers) -> Self {
        Self { config, handlers }
    }

    /// One tick: recover expired leases, claim, run.
    pub async fn run_once(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let recovered = self.recover_expired_leases(now).await?;
        if recovered > 0 {
            warn!(
                recovered = recovered,
                "recovered the jobs of a crashed node"
            );
        }
        let jobs = self.claim_due_jobs(now).await?;
        let count = jobs.len() as u64;
        for claimed in jobs {
            self.run_job(claimed, now).await;
        }
        Ok(count)
    }

    async fn claim_due_jobs(&self, now: NaiveDateTime) -> Result<Vec<ClaimedJob>, WorkerError> {
        let mut tx = self.config.pool.begin().await.map_err(db_error)?;
        let rows = sqlx::query(
            "SELECT id, job_type::text AS job_type, reference_type, reference_id, payload_json,
                    attempts, max_attempts
               FROM background_jobs
              WHERE state = 'QUEUED' AND available_at <= $1::timestamp(3)
              ORDER BY available_at ASC, created_at ASC
              LIMIT $2
              FOR UPDATE SKIP LOCKED",
        )
        .bind(now)
        .bind(self.config.batch_size.max(1))
        .fetch_all(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("background job claim: {error}")))?;
        let mut jobs = Vec::with_capacity(rows.len());
        for row in rows {
            jobs.push(BackgroundJobRow {
                id: row.try_get("id").map_err(row_error)?,
                job_type: row.try_get("job_type").map_err(row_error)?,
                reference_type: row.try_get("reference_type").map_err(row_error)?,
                reference_id: row.try_get("reference_id").map_err(row_error)?,
                payload_json: row.try_get("payload_json").map_err(row_error)?,
                attempts: row.try_get("attempts").map_err(row_error)?,
                max_attempts: row.try_get("max_attempts").map_err(row_error)?,
            });
        }
        if !jobs.is_empty() {
            let ids: Vec<Uuid> = jobs.iter().map(|job| job.id).collect();
            let claimed = sqlx::query(
                "UPDATE background_jobs
                    SET state = 'RUNNING', locked_at = $1, updated_at = $2
                  WHERE id = ANY($3::uuid[]) AND state = 'QUEUED'",
            )
            .bind(now)
            .bind(now)
            .bind(&ids)
            .execute(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("background job claim: {error}")))?
            .rows_affected();
            if claimed != ids.len() as u64 {
                tx.rollback().await.map_err(db_error)?;
                return Err(WorkerError::Failed(format!(
                    "background job claim: expected {} claimed rows, updated {claimed}",
                    ids.len()
                )));
            }
        }
        tx.commit().await.map_err(db_error)?;
        Ok(jobs
            .into_iter()
            .map(|job| ClaimedJob { job, lease_at: now })
            .collect())
    }

    /// Re-queues RUNNING jobs whose lease elapsed. The recovery increments `attempts`, so a stale
    /// worker holding the old `(locked_at, attempts)` fence cannot later record a result.
    async fn recover_expired_leases(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let lease_expired_at = now - chrono::Duration::seconds(self.config.lease_seconds.max(1));
        let default_max_attempts = self.config.default_max_attempts.max(1);
        let affected = sqlx::query(
            "UPDATE background_jobs
                SET attempts = attempts + 1,
                    state = CASE
                        WHEN attempts + 1 >= GREATEST(COALESCE(NULLIF(max_attempts, 0), $4), 1)
                            THEN 'FAILED'::\"BackgroundJobState\"
                        ELSE 'QUEUED'::\"BackgroundJobState\"
                    END,
                    last_error = $5,
                    completed_at = CASE
                        WHEN attempts + 1 >= GREATEST(COALESCE(NULLIF(max_attempts, 0), $4), 1)
                            THEN $2
                        ELSE completed_at
                    END,
                    locked_at = NULL,
                    available_at = $1,
                    updated_at = $2
              WHERE state = 'RUNNING' AND locked_at IS NOT NULL AND locked_at <= $3::timestamp(3)",
        )
        .bind(now)
        .bind(now)
        .bind(lease_expired_at)
        .bind(default_max_attempts)
        .bind("LEASE_EXPIRED: the worker lease expired before the job finished")
        .execute(&self.config.pool)
        .await
        .map_err(db_error)?
        .rows_affected();
        Ok(affected)
    }

    /// Whether this worker still owns the claim (state, lease instant and attempt epoch all match).
    async fn lease_still_owned(&self, claimed: &ClaimedJob) -> Result<bool, WorkerError> {
        let found: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM background_jobs
              WHERE id = $1::uuid AND state = 'RUNNING' AND locked_at = $2::timestamp(3) AND attempts = $3",
        )
        .bind(claimed.job.id)
        .bind(claimed.lease_at)
        .bind(claimed.job.attempts)
        .fetch_optional(&self.config.pool)
        .await
        .map_err(db_error)?;
        Ok(found.is_some())
    }

    async fn run_job(&self, claimed: ClaimedJob, now: NaiveDateTime) {
        let job = &claimed.job;
        match self.lease_still_owned(&claimed).await {
            Ok(true) => {}
            Ok(false) => {
                warn!(
                    job_id = %job.id,
                    job_type = %job.job_type,
                    "background job lease was lost before the handler started; skipping"
                );
                return;
            }
            Err(error) => {
                error!(job_id = %job.id, %error, "background job lease check failed");
                return;
            }
        }
        let Some(handler) = self.handlers.get(&job.job_type) else {
            self.fail(
                &claimed,
                &format!(
                    "No handler is registered for the job type '{}'",
                    job.job_type
                ),
                now,
            )
            .await;
            return;
        };
        match handler.handle(job).await {
            Ok(()) => self.succeed(&claimed, now).await,
            Err(error) => {
                self.fail(&claimed, &error.to_string(), now).await;
            }
        }
    }

    async fn succeed(&self, claimed: &ClaimedJob, now: NaiveDateTime) {
        let job = &claimed.job;
        let updated = match sqlx::query(
            "UPDATE background_jobs
                SET state = 'SUCCEEDED', completed_at = $1, locked_at = NULL, updated_at = $2
              WHERE id = $3::uuid AND state = 'RUNNING' AND locked_at = $4::timestamp(3) AND attempts = $5",
        )
        .bind(now)
        .bind(now)
        .bind(job.id)
        .bind(claimed.lease_at)
        .bind(job.attempts)
        .execute(&self.config.pool)
        .await
        {
            Ok(result) => result.rows_affected(),
            Err(error) => {
                error!(job_id = %job.id, %error, "background job success could not be recorded");
                return;
            }
        };
        if updated == 0 {
            warn!(
                job_id = %job.id,
                job_type = %job.job_type,
                "background job lease was lost; success result discarded"
            );
            return;
        }
        info!(
            job_id = %job.id,
            job_type = %job.job_type,
            reference_id = %job.reference_id,
            "background job finished"
        );
    }

    async fn fail(&self, claimed: &ClaimedJob, reason: &str, now: NaiveDateTime) {
        let job = &claimed.job;
        let attempts = job.attempts.saturating_add(1);
        let max_attempts = if job.max_attempts > 0 {
            job.max_attempts
        } else {
            self.config.default_max_attempts.max(1)
        };
        let message: String = reason.chars().take(2_000).collect();
        if attempts >= max_attempts {
            let updated = match sqlx::query(
                "UPDATE background_jobs
                    SET state = 'FAILED', attempts = $1, last_error = $2, completed_at = $3,
                        locked_at = NULL, updated_at = $4
                  WHERE id = $5::uuid AND state = 'RUNNING' AND locked_at = $6::timestamp(3)
                    AND attempts = $7",
            )
            .bind(attempts)
            .bind(&message)
            .bind(now)
            .bind(now)
            .bind(job.id)
            .bind(claimed.lease_at)
            .bind(job.attempts)
            .execute(&self.config.pool)
            .await
            {
                Ok(result) => result.rows_affected(),
                Err(error) => {
                    error!(job_id = %job.id, %error, "background job failure could not be recorded");
                    return;
                }
            };
            if updated == 0 {
                warn!(
                    job_id = %job.id,
                    job_type = %job.job_type,
                    "background job lease was lost; failure result discarded"
                );
                return;
            }
            error!(
                job_id = %job.id,
                job_type = %job.job_type,
                attempts,
                reason = %message,
                "background job permanently failed"
            );
            return;
        }
        let delay = backoff_delay_ms(
            attempts,
            self.config.base_backoff_ms,
            self.config.max_backoff_ms,
        );
        let available_at = now + chrono::Duration::milliseconds(delay);
        let updated = match sqlx::query(
            "UPDATE background_jobs
                SET state = 'QUEUED', attempts = $1, last_error = $2, available_at = $3,
                    locked_at = NULL, updated_at = $4
              WHERE id = $5::uuid AND state = 'RUNNING' AND locked_at = $6::timestamp(3)
                AND attempts = $7",
        )
        .bind(attempts)
        .bind(&message)
        .bind(available_at)
        .bind(now)
        .bind(job.id)
        .bind(claimed.lease_at)
        .bind(job.attempts)
        .execute(&self.config.pool)
        .await
        {
            Ok(result) => result.rows_affected(),
            Err(error) => {
                error!(job_id = %job.id, %error, "background job retry could not be recorded");
                return;
            }
        };
        if updated == 0 {
            warn!(
                job_id = %job.id,
                job_type = %job.job_type,
                "background job lease was lost; retry result discarded"
            );
            return;
        }
        warn!(
            job_id = %job.id,
            job_type = %job.job_type,
            attempts,
            retry_in_ms = delay,
            reason = %message,
            "background job failed, will retry"
        );
    }
}

/// `backoffDelayMs` (`workerRuntime.ts:266`).
#[must_use]
pub fn backoff_delay_ms(attempt: i32, base_ms: i64, max_ms: i64) -> i64 {
    let exponent = u32::try_from(attempt.max(1) - 1).unwrap_or(0).min(20);
    let factor = 2_i64.pow(exponent);
    base_ms.saturating_mul(factor).min(max_ms)
}

#[async_trait]
impl Worker for BackgroundJobWorker {
    fn name(&self) -> &'static str {
        WORKER_NAME
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(u64::try_from(self.config.interval_ms.max(1)).unwrap_or(2_000))
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() {
            return Ok(WorkerOutcome::Skipped);
        }
        let processed = self.run_once(now_utc()).await?;
        if processed == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(processed))
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Ports
// ------------------------------------------------------------------------------------------------

/// The posting context of a reconciliation sweep or a fee variance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostingContext {
    pub gateway_id: String,
    pub env: Option<String>,
    pub credential_set_id: Option<String>,
    pub currency: String,
}

/// `LedgerPoster.postScenario` (the ledger crate owns the templates and the posting).
#[async_trait]
pub trait ScenarioPoster: Send + Sync {
    /// Posts the scenario on the caller's transaction (so a reconciliation run and its journal
    /// entry commit or roll back together). Returns the journal entry id when a posting exists.
    async fn post_scenario(
        &self,
        conn: &mut PgConnection,
        scenario: &str,
        reference_id: &str,
        values: &Value,
        context: &PostingContext,
    ) -> Result<Option<Uuid>, WorkerError>;
}

/// No ledger is wired: the sweep and the variance are skipped (TS behaves this way without a
/// `feeVariancePoster`, and the caller is expected to inject the real poster).
#[derive(Debug, Default)]
pub struct NoopScenarioPoster;

#[async_trait]
impl ScenarioPoster for NoopScenarioPoster {
    async fn post_scenario(
        &self,
        _conn: &mut PgConnection,
        _scenario: &str,
        _reference_id: &str,
        _values: &Value,
        _context: &PostingContext,
    ) -> Result<Option<Uuid>, WorkerError> {
        Ok(None)
    }
}

/// Reads the encrypted statement file from the shared object-storage vault.
#[async_trait]
pub trait ObjectReader: Send + Sync {
    async fn read_internal(&self, object_id: Uuid, consumer: &str) -> Result<Vec<u8>, WorkerError>;
}

/// The governance execution of a dispute intake / approved adjustment.
#[async_trait]
pub trait AdjustmentExecutor: Send + Sync {
    async fn execute(&self, job: &BackgroundJobRow) -> Result<AdjustmentOutcome, WorkerError>;
}

/// The outcome of one governance execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdjustmentOutcome {
    pub status: String,
    pub journal_entry_id: Option<Uuid>,
    pub idempotent: bool,
}

/// One gateway inquiry of a stuck refund (`RefundInquiryPort`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefundInquiryInput {
    pub adjustment_id: Uuid,
    pub attempt_id: Uuid,
    pub amount: String,
    pub check: i64,
}

/// The gateway answer (`RefundInquiryOutcome`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefundInquiryOutcome {
    /// `SUCCEEDED`, `FAILED` or `UNKNOWN`.
    pub status: String,
    pub definitive: bool,
    /// `false` when the rail offers no way to ask; the case opens at once.
    pub supported: Option<bool>,
    pub ownership_mode: Option<String>,
    pub detail: Option<String>,
}

#[async_trait]
pub trait RefundInquiryPort: Send + Sync {
    async fn inquire(
        &self,
        input: &RefundInquiryInput,
    ) -> Result<RefundInquiryOutcome, WorkerError>;
}

/// Finalises or fails the adjustment after a definitive gateway answer.
#[async_trait]
pub trait RefundResolutionPort: Send + Sync {
    async fn finalize(
        &self,
        adjustment_id: Uuid,
        ownership_mode: Option<&str>,
    ) -> Result<String, WorkerError>;
    async fn fail(&self, adjustment_id: Uuid, reason: &str) -> Result<String, WorkerError>;
}

// ------------------------------------------------------------------------------------------------
// Statement ingestion (CSV / JSON subset of `StatementIngestor.ts`)
// ------------------------------------------------------------------------------------------------

/// `StatementFormat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementFormat {
    Csv,
    Xlsx,
    Json,
    Mt940,
    Camt053,
}

impl StatementFormat {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_uppercase().as_str() {
            "JSON" => Self::Json,
            "XLSX" => Self::Xlsx,
            "MT940" | "STA" => Self::Mt940,
            "CAMT053" | "CAMT.053" | "XML" => Self::Camt053,
            _ => Self::Csv,
        }
    }
}

/// `StatementColumnMap` (snake_case aliases are accepted by [`normalize_column_map`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatementColumnMap {
    pub our_reference: Option<String>,
    pub provider_reference: Option<String>,
    pub batch_reference: Option<String>,
    pub amount: Option<String>,
    pub fee: Option<String>,
    pub currency: Option<String>,
    pub occurred_at: Option<String>,
    pub row_type: Option<String>,
}

/// `StatementParserConfig`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementParserConfig {
    pub format: StatementFormat,
    pub delimiter: char,
    pub header_row: bool,
    pub columns_map: StatementColumnMap,
    pub date_format: Option<String>,
    pub supports_batch_net: bool,
    pub currency: Option<String>,
    /// `format = XLSX` and no adapter registered: the job fails with [`XLSX_PARSER_UNAVAILABLE`].
    pub xlsx_parser_available: bool,
}

impl Default for StatementParserConfig {
    fn default() -> Self {
        Self {
            format: StatementFormat::Csv,
            delimiter: ',',
            header_row: true,
            columns_map: StatementColumnMap::default(),
            date_format: None,
            supports_batch_net: false,
            currency: None,
            xlsx_parser_available: false,
        }
    }
}

/// One parsed statement row (`StatementRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementRow {
    pub our_reference: Option<String>,
    pub provider_reference: Option<String>,
    pub batch_reference: Option<String>,
    pub amount: Decimal,
    pub fee: Decimal,
    pub currency: Option<String>,
    pub occurred_at: Option<NaiveDateTime>,
    pub row_type: String,
}

/// `parseCsvRows`: RFC 4180 quoting, `\r` ignored, empty rows dropped, leading UTF-8 BOM stripped.
#[must_use]
pub fn parse_csv_rows(input: &str, delimiter: char) -> Vec<Vec<String>> {
    pg_domain_recon::parse_csv_rows(input, delimiter)
}

/// `normalizeColumnMap`: the camelCase name first, then the snake_case alias.
#[must_use]
pub fn normalize_column_map(raw: &Map<String, Value>) -> StatementColumnMap {
    let text = |names: &[&str]| -> Option<String> {
        for name in names {
            if let Some(Value::String(value)) = raw.get(*name) {
                if !value.is_empty() {
                    return Some(value.clone());
                }
            }
        }
        None
    };
    StatementColumnMap {
        our_reference: text(&["ourReference", "our_reference"]),
        provider_reference: text(&["providerReference", "provider_reference"]),
        batch_reference: text(&["batchReference", "batch_reference"]),
        amount: text(&["amount"]),
        fee: text(&["fee"]),
        currency: text(&["currency"]),
        occurred_at: text(&["occurredAt", "occurred_at"]),
        row_type: text(&["type"]),
    }
}

/// `parseStatementDateChecked`: the format when given, else the common ISO and day-first shapes.
///
/// A non-empty value that cannot be parsed is an error; only an empty/blank cell returns `Ok(None)`
/// (a statement row without an occurrence timestamp). The legacy `Option` helper is kept for
/// display helpers and wraps this same parser.
pub fn parse_statement_date_checked(
    value: &str,
    date_format: Option<&str>,
) -> Result<Option<NaiveDateTime>, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if let Some(format) = date_format {
        let chrono_format = format
            .replace("YYYY", "%Y")
            .replace("MM", "%m")
            .replace("DD", "%d")
            .replace("HH", "%H")
            .replace("mm", "%M")
            .replace("ss", "%S");
        if let Ok(parsed) = NaiveDateTime::parse_from_str(trimmed, &chrono_format) {
            return Ok(Some(parsed));
        }
        if let Ok(parsed) = NaiveDate::parse_from_str(trimmed, &chrono_format) {
            return Ok(parsed.and_hms_opt(0, 0, 0));
        }
        return Err(format!("invalid date '{trimmed}' for format '{format}'"));
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(Some(parsed.naive_utc()));
    }
    for format in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d",
        "%d/%m/%Y %H:%M:%S",
        "%d/%m/%Y",
    ] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(trimmed, format) {
            return Ok(Some(parsed));
        }
        if let Ok(parsed) = NaiveDate::parse_from_str(trimmed, format) {
            if let Some(midnight) = parsed.and_hms_opt(0, 0, 0) {
                return Ok(Some(midnight));
            }
        }
    }
    Err(format!("invalid date '{trimmed}'"))
}

/// `parseStatementDate` (legacy `Option` shape): invalid non-empty values are `None` only for
/// callers that display a raw cell; statement ingestion uses
/// [`parse_statement_date_checked`] and fails the run with the row/column detail instead.
#[must_use]
pub fn parse_statement_date(value: &str, date_format: Option<&str>) -> Option<NaiveDateTime> {
    parse_statement_date_checked(value, date_format)
        .ok()
        .flatten()
}

/// `detectRowType`.
#[must_use]
pub fn detect_row_type(raw: Option<&str>) -> &'static str {
    let value = raw.unwrap_or("").trim().to_uppercase();
    if value.contains("CHARGEBACK") || value.contains("CHARGE_BACK") || value.contains("DEBIT") {
        return ROW_CHARGEBACK;
    }
    if value.contains("REVERSAL") || value.contains("REFUND") {
        return ROW_REVERSAL;
    }
    if value.contains("FEE") {
        return ROW_FEE;
    }
    if value.contains("SETTLE") || value.contains("PAYMENT") || value.contains("CREDIT") {
        return ROW_SETTLEMENT;
    }
    ROW_UNKNOWN
}

/// Returns `true` when `raw` represents a `SETTLEMENT` row type (case-insensitive, zero-alloc).
#[must_use]
fn is_settlement_row_type(raw: &str) -> bool {
    raw.trim().eq_ignore_ascii_case(ROW_SETTLEMENT)
}

/// Validates strict 3-digit thousands grouping (e.g. `1,234,567` or `1.234.567`).
fn is_valid_grouped_int(int_part: &str, sep: char) -> bool {
    let mut groups = int_part.split(sep);
    let Some(first) = groups.next() else {
        return false;
    };
    if first.is_empty() || first.len() > 3 || !first.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    groups.all(|group| group.len() == 3 && group.bytes().all(|b| b.is_ascii_digit()))
}

/// Parses one monetary cell to four decimals, half away from zero.
///
/// A blank cell is `Ok(None)` (optional fee). Any non-blank value containing anything except
/// digits, a leading sign, `.` and `,` is a typed error; malformed or ambiguous values (such as
/// comma-only `1,250` where thousands vs. decimal separator cannot be distinguished) are rejected
/// instead of silently shifting magnitude by 1,000x.
fn parse_money_field(raw: &str) -> Result<Option<Decimal>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let allowed = trimmed
        .chars()
        .all(|character| character.is_ascii_digit() || matches!(character, '-' | '+' | '.' | ','));
    if !allowed {
        return Err(format!("invalid monetary amount '{trimmed}'"));
    }
    let (negative, unsigned) = if let Some(rest) = trimmed.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = trimmed.strip_prefix('+') {
        (false, rest)
    } else {
        (false, trimmed)
    };
    if unsigned.is_empty() || unsigned.contains('-') || unsigned.contains('+') {
        return Err(format!("invalid monetary amount '{trimmed}'"));
    }

    let last_dot = unsigned.rfind('.');
    let last_comma = unsigned.rfind(',');
    let normalised: std::borrow::Cow<'_, str> = match (last_dot, last_comma) {
        (None, None) => std::borrow::Cow::Borrowed(unsigned),
        (Some(_), None) => {
            if unsigned.matches('.').count() > 1
                || unsigned.starts_with('.')
                || unsigned.ends_with('.')
            {
                return Err(format!("invalid monetary amount '{trimmed}'"));
            }
            std::borrow::Cow::Borrowed(unsigned)
        }
        (Some(dot_pos), Some(comma_pos)) => {
            let (thousands_sep, decimal_pos) = if dot_pos > comma_pos {
                (',', dot_pos)
            } else {
                ('.', comma_pos)
            };
            let int_part = &unsigned[..decimal_pos];
            let frac_part = &unsigned[decimal_pos + 1..];
            if frac_part.is_empty()
                || !frac_part.bytes().all(|b| b.is_ascii_digit())
                || !is_valid_grouped_int(int_part, thousands_sep)
            {
                return Err(format!("invalid monetary amount '{trimmed}'"));
            }
            let mut buf = String::with_capacity(unsigned.len());
            for ch in int_part.chars() {
                if ch != thousands_sep {
                    buf.push(ch);
                }
            }
            buf.push('.');
            buf.push_str(frac_part);
            std::borrow::Cow::Owned(buf)
        }
        (None, Some(_)) => {
            let comma_count = unsigned.matches(',').count();
            if comma_count > 1 {
                if !is_valid_grouped_int(unsigned, ',') {
                    return Err(format!("invalid monetary amount '{trimmed}'"));
                }
                std::borrow::Cow::Owned(unsigned.replace(',', ""))
            } else {
                let Some((int_part, frac_part)) = unsigned.split_once(',') else {
                    return Err(format!("invalid monetary amount '{trimmed}'"));
                };
                if int_part.is_empty() || frac_part.is_empty() {
                    return Err(format!("invalid monetary amount '{trimmed}'"));
                }
                // `^[1-9]\d{0,2},\d{3}$` is ambiguous between thousands grouping (e.g. `1,250`)
                // and a three-decimal comma value (e.g. `1.250` LYD). Refuse rather than guess.
                if !int_part.starts_with('0')
                    && frac_part.len() == 3
                    && (1..=3).contains(&int_part.len())
                {
                    return Err(format!(
                        "ambiguous monetary amount '{trimmed}': omit thousands separators or include an explicit decimal separator"
                    ));
                }
                std::borrow::Cow::Owned(unsigned.replace(',', "."))
            }
        }
    };

    let mut parsed = Decimal::from_str_exact(normalised.as_ref())
        .map_err(|_| format!("invalid monetary amount '{trimmed}'"))?;
    if negative && !parsed.is_zero() {
        parsed = -parsed;
    }
    Ok(Some(parsed.round_dp_with_strategy(
        4,
        RoundingStrategy::MidpointAwayFromZero,
    )))
}

#[cfg(test)]
fn parse_money(raw: &str) -> Result<Decimal, String> {
    Ok(parse_money_field(raw)?.unwrap_or(Decimal::ZERO))
}

fn logical_cell(row: &Map<String, Value>, config: &StatementParserConfig, logical: &str) -> String {
    let mapped = match logical {
        "ourReference" => config.columns_map.our_reference.as_deref(),
        "providerReference" => config.columns_map.provider_reference.as_deref(),
        "batchReference" => config.columns_map.batch_reference.as_deref(),
        "amount" => config.columns_map.amount.as_deref(),
        "fee" => config.columns_map.fee.as_deref(),
        "currency" => config.columns_map.currency.as_deref(),
        "occurredAt" => config.columns_map.occurred_at.as_deref(),
        "type" => config.columns_map.row_type.as_deref(),
        _ => None,
    };
    let key = match mapped {
        Some(mapped) if row.contains_key(mapped) => mapped,
        _ => logical,
    };
    match row.get(key) {
        Some(Value::String(value)) => value.trim().to_owned(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// `normalizeRow`, with typed row errors for malformed amounts, fees, currencies and dates.
pub fn normalize_row(
    row: &Map<String, Value>,
    config: &StatementParserConfig,
) -> Result<StatementRow, String> {
    let amount = parse_money_field(&logical_cell(row, config, "amount"))?
        .ok_or_else(|| "amount is required".to_owned())?;
    let fee = parse_money_field(&logical_cell(row, config, "fee"))?.unwrap_or(Decimal::ZERO);
    let currency = {
        let value = logical_cell(row, config, "currency")
            .trim()
            .to_ascii_uppercase();
        if value.is_empty() {
            config.currency.clone()
        } else if value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase()) {
            Some(value)
        } else {
            return Err(format!("invalid currency '{value}'"));
        }
    };
    let occurred_at = {
        let value = logical_cell(row, config, "occurredAt");
        parse_statement_date_checked(&value, config.date_format.as_deref())
            .map_err(|reason| format!("occurredAt: {reason}"))?
    };
    let our_reference = {
        let value = logical_cell(row, config, "ourReference");
        if value.is_empty() {
            None
        } else {
            Some(value)
        }
    };
    let provider_reference = {
        let value = logical_cell(row, config, "providerReference");
        if value.is_empty() {
            None
        } else {
            Some(value)
        }
    };
    let batch_reference = {
        let value = logical_cell(row, config, "batchReference");
        if value.is_empty() {
            None
        } else {
            Some(value)
        }
    };
    let row_type = detect_row_type(Some(&logical_cell(row, config, "type")));
    Ok(StatementRow {
        our_reference,
        provider_reference,
        batch_reference,
        amount,
        fee,
        currency,
        occurred_at,
        row_type: row_type.to_owned(),
    })
}

/// `parseRows`: CSV (with or without a header) or JSON (`array`, `{records}`, `{rows}`).
pub fn parse_statement_rows(
    config: &StatementParserConfig,
    content: &[u8],
) -> Result<Vec<Map<String, Value>>, String> {
    let text = String::from_utf8_lossy(content);
    match config.format {
        StatementFormat::Csv => {
            let rows = parse_csv_rows(&text, config.delimiter);
            if rows.is_empty() {
                return Ok(Vec::new());
            }
            if !config.header_row {
                // `Object.keys(columnsMap)`: only the mapped columns, in map order.
                let headers: Vec<String> = [
                    config.columns_map.our_reference.clone(),
                    config.columns_map.provider_reference.clone(),
                    config.columns_map.batch_reference.clone(),
                    config.columns_map.amount.clone(),
                    config.columns_map.fee.clone(),
                    config.columns_map.currency.clone(),
                    config.columns_map.occurred_at.clone(),
                    config.columns_map.row_type.clone(),
                ]
                .into_iter()
                .flatten()
                .collect();
                return Ok(rows
                    .into_iter()
                    .map(|row| {
                        let mut record = Map::new();
                        for (index, header) in headers.iter().enumerate() {
                            record.insert(
                                header.clone(),
                                Value::String(
                                    row.get(index).cloned().unwrap_or_default().trim().to_owned(),
                                ),
                            );
                        }
                        record
                    })
                    .collect());
            }
            let header = rows.first().cloned().unwrap_or_default();
            Ok(rows
                .into_iter()
                .skip(1)
                .map(|row| {
                    let mut record = Map::new();
                    for (index, column) in header.iter().enumerate() {
                        record.insert(
                            column.clone(),
                            Value::String(
                                row.get(index).cloned().unwrap_or_default().trim().to_owned(),
                            ),
                        );
                    }
                    record
                })
                .collect())
        }
        StatementFormat::Json => {
            let parsed: Value = serde_json::from_str(&text).map_err(|error| {
                format!("STATEMENT_PARSE_FAILED: Statement file is not valid JSON ({error})")
            })?;
            let list = match parsed {
                Value::Array(items) => items,
                Value::Object(mut object) => match object.remove("records") {
                    Some(Value::Array(items)) => items,
                    _ => match object.remove("rows") {
                        Some(Value::Array(items)) => items,
                        _ => {
                            return Err(
                                "STATEMENT_PARSE_FAILED: JSON statement must contain a records or rows array"
                                    .to_owned(),
                            )
                        }
                    },
                },
                _ => {
                    return Err(
                        "STATEMENT_PARSE_FAILED: JSON statement must contain a records or rows array"
                            .to_owned(),
                    )
                }
            };
            Ok(list
                .into_iter()
                .filter_map(|item| match item {
                    Value::Object(object) => Some(object),
                    _ => None,
                })
                .collect())
        }
        StatementFormat::Mt940 => {
            let stmt = pg_domain_recon::parse_mt940(&text)
                .map_err(|error| format!("STATEMENT_PARSE_FAILED: MT940 parse failed ({error})"))?;
            Ok(recon_lines_to_maps(&stmt.lines))
        }
        StatementFormat::Camt053 => {
            let lines = pg_domain_recon::parse_camt053(&text).map_err(|error| {
                format!("STATEMENT_PARSE_FAILED: camt.053 parse failed ({error})")
            })?;
            Ok(recon_lines_to_maps(&lines))
        }
        StatementFormat::Xlsx => Err(format!(
            "{XLSX_PARSER_UNAVAILABLE}: XLSX statement parsing requires a registered XLSX parser adapter"
        )),
    }
}

fn recon_lines_to_maps(lines: &[pg_domain_recon::StatementLine]) -> Vec<Map<String, Value>> {
    lines
        .iter()
        .map(|line| {
            let mut map = Map::new();
            if let Some(our_ref) = &line.our_reference {
                map.insert("ourReference".to_owned(), Value::String(our_ref.clone()));
            }
            if let Some(prov_ref) = &line.provider_reference {
                map.insert(
                    "providerReference".to_owned(),
                    Value::String(prov_ref.clone()),
                );
            }
            if let Some(batch_ref) = &line.batch_reference {
                map.insert(
                    "batchReference".to_owned(),
                    Value::String(batch_ref.clone()),
                );
            }
            map.insert("amount".to_owned(), Value::String(line.amount.to_string()));
            map.insert("fee".to_owned(), Value::String(line.fee.to_string()));
            if let Some(ccy) = &line.currency {
                map.insert("currency".to_owned(), Value::String(ccy.clone()));
            }
            if let Some(dt) = line.occurred_on {
                map.insert("occurredAt".to_owned(), Value::String(dt.to_string()));
            }
            map.insert(
                "type".to_owned(),
                Value::String(line.row_type.as_str().to_owned()),
            );
            map
        })
        .collect()
}

/// Parses `parser_config` of a `statement_sources` row.
#[must_use]
pub fn statement_parser_config(raw: &Value, xlsx_parser_available: bool) -> StatementParserConfig {
    let object = match raw {
        Value::Object(object) => object.clone(),
        _ => Map::new(),
    };
    let format = match object.get("format") {
        Some(Value::String(value)) => StatementFormat::parse(value),
        _ => StatementFormat::Csv,
    };
    let columns = match object
        .get("columnsMap")
        .or_else(|| object.get("columns_map"))
    {
        Some(Value::Object(map)) => normalize_column_map(map),
        _ => StatementColumnMap::default(),
    };
    let delimiter = match object.get("delimiter") {
        Some(Value::String(value)) => value.chars().next().unwrap_or(','),
        _ => ',',
    };
    let header_row = match object.get("headerRow").or_else(|| object.get("header_row")) {
        Some(Value::Bool(value)) => *value,
        _ => true,
    };
    let date_format = object
        .get("dateFormat")
        .or_else(|| object.get("date_format"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let supports_batch_net = match object
        .get("supportsBatchNet")
        .or_else(|| object.get("supports_batch_net"))
    {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(value)) => value == "true",
        _ => false,
    };
    let currency = object
        .get("currency")
        .and_then(Value::as_str)
        .map(|value| value.trim().to_uppercase())
        .filter(|value| {
            value.len() == 3
                && value
                    .chars()
                    .all(|character| character.is_ascii_uppercase())
        });
    StatementParserConfig {
        format,
        delimiter,
        header_row,
        columns_map: columns,
        date_format,
        supports_batch_net,
        currency,
        xlsx_parser_available,
    }
}

/// The ingestion result (`IngestResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestResult {
    pub run_id: Uuid,
    pub file_hash: String,
    pub idempotent: bool,
    pub total_rows: i64,
    pub matched: i64,
    pub amount_mismatch: i64,
    pub missing_at_gateway: i64,
    pub missing_locally: i64,
    pub duplicates: i64,
    pub fee_variances: i64,
    /// Statement lines that matched more than one scoped local attempt (operator case opened).
    pub ambiguous: i64,
}

/// The handler of a `RECONCILIATION_RUN` job.
pub struct ReconciliationJobHandler {
    config: ReconciliationHandlerConfig,
}

/// The reconciliation handler configuration.
#[derive(Clone)]
pub struct ReconciliationHandlerConfig {
    pub pool: PgPool,
    /// `false` turns the AUTO-23 follow-up off.
    pub follow_up: bool,
    pub max_cases: i64,
    pub xlsx_parser_available: bool,
    pub fee_variance_poster: Arc<dyn ScenarioPoster>,
    pub object_reader: Option<Arc<dyn ObjectReader>>,
}

impl ReconciliationHandlerConfig {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            follow_up: true,
            max_cases: 500,
            xlsx_parser_available: false,
            fee_variance_poster: Arc::new(NoopScenarioPoster),
            object_reader: None,
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Reconciliation posting state (H4): durable per-attempt / per-batch settlement and fee-variance
// state, derived from the append-only ledger on first use and serialised with transaction-scoped
// advisory locks so overlapping or revised statements cannot post the same economic event twice.
// ------------------------------------------------------------------------------------------------

fn round_money(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero)
}

fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn stable_state_hash(parts: &[&str]) -> String {
    fnv1a_hex(&serde_json::to_string(parts).unwrap_or_default())
}

fn fee_state_key(attempt_id: Uuid) -> String {
    format!("recon:fee:{attempt_id}")
}

fn attempt_lock_key(attempt_id: Uuid) -> String {
    format!("recon:lock:attempt:{attempt_id}")
}

fn attempt_item_state_key(attempt_id: Uuid) -> String {
    format!("recon:settle:item:a:{attempt_id}")
}

fn reference_item_state_key(hash: &str) -> String {
    format!("recon:settle:item:r:{hash}")
}

fn batch_state_key(hash: &str) -> String {
    format!("recon:settle:batch:{hash}")
}

fn batch_lock_key(hash: &str) -> String {
    format!("recon:lock:batch:{hash}")
}

fn revision_reference(base_ref: &str, next_sequence: u32) -> String {
    format!("{base_ref}:rev:{next_sequence}")
}

fn state_decimal(value: &Value, key: &str) -> Result<Decimal, WorkerError> {
    let raw = value.get(key).and_then(Value::as_str).unwrap_or("0").trim();
    raw.parse::<Decimal>().map_err(|_| {
        WorkerError::Failed(format!(
            "RECON_POSTING_STATE_INVALID: {key} is not a decimal"
        ))
    })
}

fn state_u32(value: &Value, key: &str) -> Result<u32, WorkerError> {
    let Some(raw) = value.get(key) else {
        return Ok(0);
    };
    if raw.is_null() {
        return Ok(0);
    }
    if let Some(number) = raw.as_u64() {
        return u32::try_from(number).map_err(|_| {
            WorkerError::Failed(format!(
                "RECON_POSTING_STATE_INVALID: {key} is out of range"
            ))
        });
    }
    if let Some(text) = raw.as_str() {
        return text.trim().parse::<u32>().map_err(|_| {
            WorkerError::Failed(format!(
                "RECON_POSTING_STATE_INVALID: {key} is not an unsigned integer"
            ))
        });
    }
    Err(WorkerError::Failed(format!(
        "RECON_POSTING_STATE_INVALID: {key} has an unsupported type"
    )))
}

fn state_optional_string(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

#[derive(Debug, Clone, Default)]
struct FeeVarianceState {
    cumulative_true_up: Decimal,
    postings: u32,
    last_run_id: Option<String>,
}

impl FeeVarianceState {
    fn from_value(value: Option<&Value>) -> Result<Option<Self>, WorkerError> {
        let Some(value) = value else {
            return Ok(None);
        };
        if value.is_null() {
            return Ok(None);
        }
        Ok(Some(Self {
            cumulative_true_up: state_decimal(value, "cumulativeTrueUp")?,
            postings: state_u32(value, "postings")?,
            last_run_id: state_optional_string(value, "lastRunId"),
        }))
    }

    fn to_value(&self) -> Value {
        json!({
            "cumulativeTrueUp": money_text(self.cumulative_true_up),
            "postings": self.postings,
            "lastRunId": self.last_run_id,
        })
    }
}

#[derive(Debug, Clone, Default)]
struct SettlementItemState {
    gross: Decimal,
    fee: Decimal,
    postings: u32,
    last_run_id: Option<String>,
    last_ref: Option<String>,
    last_skipped_run: Option<String>,
    last_skipped_reason: Option<String>,
}

impl SettlementItemState {
    fn from_value(value: Option<&Value>) -> Result<Option<Self>, WorkerError> {
        let Some(value) = value else {
            return Ok(None);
        };
        if value.is_null() {
            return Ok(None);
        }
        Ok(Some(Self {
            gross: state_decimal(value, "gross")?,
            fee: state_decimal(value, "fee")?,
            postings: state_u32(value, "postings")?,
            last_run_id: state_optional_string(value, "lastRunId"),
            last_ref: state_optional_string(value, "lastRef"),
            last_skipped_run: state_optional_string(value, "lastSkippedRun"),
            last_skipped_reason: state_optional_string(value, "lastSkippedReason"),
        }))
    }

    fn to_value(&self) -> Value {
        json!({
            "gross": money_text(self.gross),
            "fee": money_text(self.fee),
            "postings": self.postings,
            "lastRunId": self.last_run_id,
            "lastRef": self.last_ref,
            "lastSkippedRun": self.last_skipped_run,
            "lastSkippedReason": self.last_skipped_reason,
        })
    }
}

#[derive(Debug, Clone, Default)]
struct SettlementGroupState {
    gross: Decimal,
    fee: Decimal,
    postings: u32,
    last_run_id: Option<String>,
    last_ref: Option<String>,
    last_skipped_run: Option<String>,
    last_skipped_reason: Option<String>,
}

impl SettlementGroupState {
    fn from_value(value: Option<&Value>) -> Result<Option<Self>, WorkerError> {
        let Some(value) = value else {
            return Ok(None);
        };
        if value.is_null() {
            return Ok(None);
        }
        Ok(Some(Self {
            gross: state_decimal(value, "gross")?,
            fee: state_decimal(value, "fee")?,
            postings: state_u32(value, "postings")?,
            last_run_id: state_optional_string(value, "lastRunId"),
            last_ref: state_optional_string(value, "lastRef"),
            last_skipped_run: state_optional_string(value, "lastSkippedRun"),
            last_skipped_reason: state_optional_string(value, "lastSkippedReason"),
        }))
    }

    fn to_value(&self) -> Value {
        json!({
            "gross": money_text(self.gross),
            "fee": money_text(self.fee),
            "postings": self.postings,
            "lastRunId": self.last_run_id,
            "lastRef": self.last_ref,
            "lastSkippedRun": self.last_skipped_run,
            "lastSkippedReason": self.last_skipped_reason,
        })
    }
}

async fn read_recon_cursor(
    conn: &mut PgConnection,
    key: &str,
) -> Result<Option<Value>, WorkerError> {
    let row = sqlx::query("SELECT cursor_value FROM worker_cursors WHERE name = $1")
        .bind(key)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let raw: Option<String> = row.try_get("cursor_value").map_err(row_error)?;
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    serde_json::from_str::<Value>(trimmed)
        .map(Some)
        .map_err(|error| {
            WorkerError::Failed(format!(
                "RECON_POSTING_STATE_INVALID: cursor '{key}' is not valid JSON: {error}"
            ))
        })
}

async fn write_recon_cursor(
    conn: &mut PgConnection,
    key: &str,
    value: &Value,
) -> Result<(), WorkerError> {
    let encoded = serde_json::to_string(value).map_err(|error| {
        WorkerError::Failed(format!(
            "RECON_POSTING_STATE_INVALID: could not encode cursor '{key}': {error}"
        ))
    })?;
    sqlx::query(
        "INSERT INTO worker_cursors (name, cursor_value, updated_at)
         VALUES ($1, $2, now())
         ON CONFLICT (name) DO UPDATE
           SET cursor_value = EXCLUDED.cursor_value, updated_at = now()",
    )
    .bind(key)
    .bind(encoded)
    .execute(&mut *conn)
    .await
    .map_err(db_error)?;
    Ok(())
}

async fn lock_reconciliation(conn: &mut PgConnection, key: &str) -> Result<(), WorkerError> {
    sqlx::query(
        "SELECT 1 FROM (SELECT pg_advisory_xact_lock(hashtextextended($1, 0))) AS lock_row",
    )
    .bind(key)
    .fetch_optional(&mut *conn)
    .await
    .map_err(db_error)?;
    Ok(())
}

fn cost_model_accrues_fee(cost_model: Option<&Value>) -> bool {
    let Some(model) = cost_model.and_then(Value::as_object) else {
        return false;
    };
    match model
        .get("accrue_fee_at_confirm")
        .or_else(|| model.get("accrueFeeAtConfirm"))
    {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(value)) => value == "true",
        Some(Value::Number(value)) => value.as_i64() == Some(1),
        _ => false,
    }
}

fn attempt_status_is_settled(status: &str) -> bool {
    matches!(
        status,
        "SUCCEEDED" | "PARTIALLY_REFUNDED" | "REFUNDED" | "DISPUTED"
    )
}

fn attempt_settlement_sweepable(
    status: Option<&str>,
    settlement_target: Option<&str>,
    fee_bearer: Option<&str>,
    gateway_kind: Option<&str>,
    cost_model: Option<&Value>,
) -> bool {
    if !attempt_status_is_settled(status.unwrap_or_default()) {
        return false;
    }
    if gateway_kind == Some("INTERNAL") || settlement_target == Some("MERCHANT_DIRECT") {
        return false;
    }
    if matches!(fee_bearer, Some("PAYER_SURCHARGE") | Some("SPLIT")) {
        return true;
    }
    cost_model_accrues_fee(cost_model)
}

async fn derive_fee_state_from_ledger(
    conn: &mut PgConnection,
    attempt_id: Uuid,
) -> Result<FeeVarianceState, WorkerError> {
    let prefix = format!("fee-variance:{attempt_id}");
    let prefix_with_separator = format!("{prefix}:");
    let row = sqlx::query(
        "SELECT COALESCE(SUM(CASE
                    WHEN ga.account_type = 'GATEWAY_FEE_ACCRUAL' AND jl.direction = 'CREDIT' THEN jl.amount
                    WHEN ga.account_type = 'GATEWAY_FEE_ACCRUAL' AND jl.direction = 'DEBIT' THEN -jl.amount
                    ELSE 0 END), 0) AS cumulative,
                COUNT(DISTINCT je.id)::bigint AS entries
           FROM journal_entries je
           JOIN journal_lines jl ON jl.entry_id = je.id
           LEFT JOIN gl_accounts ga ON ga.id = jl.gl_account_id
          WHERE je.ref_type = 'FEE_VARIANCE'
            AND (je.ref_id = $1::text OR left(je.ref_id, length($2::text)) = $2::text)",
    )
    .bind(&prefix)
    .bind(&prefix_with_separator)
    .fetch_one(&mut *conn)
    .await
    .map_err(db_error)?;
    let cumulative: Decimal = row.try_get("cumulative").unwrap_or(Decimal::ZERO);
    let entries: i64 = row.try_get("entries").unwrap_or(0);
    Ok(FeeVarianceState {
        cumulative_true_up: round_money(cumulative),
        postings: u32::try_from(entries.max(0)).unwrap_or(u32::MAX),
        last_run_id: None,
    })
}

async fn load_fee_state(
    conn: &mut PgConnection,
    attempt_id: Uuid,
) -> Result<(FeeVarianceState, String, bool), WorkerError> {
    let key = fee_state_key(attempt_id);
    let stored: Option<Value> = read_recon_cursor(conn, &key).await?;
    if let Some(state) = FeeVarianceState::from_value(stored.as_ref())? {
        return Ok((state, key, true));
    }
    let state = derive_fee_state_from_ledger(conn, attempt_id).await?;
    Ok((state, key, false))
}

#[derive(Debug, Clone)]
struct SettlementItemPlan {
    attempt_id: Option<Uuid>,
    item_state_key: String,
    item_lock_key: String,
    reference: Option<String>,
    alt_reference: Option<String>,
    identity_hash: Option<String>,
    target_gross: Decimal,
    target_fee: Decimal,
    gateway_id: Uuid,
    currency: String,
}

#[derive(Debug, Clone)]
struct SettlementGroupPlan {
    batch_state_key: Option<String>,
    batch_lock_key: Option<String>,
    group_base_ref: String,
    context: PostingContext,
    items: Vec<SettlementItemPlan>,
}

#[derive(Debug)]
struct SettlementPostPlan {
    reference: String,
    gross: Decimal,
    fee: Decimal,
    item_updates: Vec<(String, SettlementItemState)>,
    group_update: Option<SettlementGroupState>,
}

#[derive(Debug)]
enum SettlementExecutionPlan {
    Skip,
    Replay {
        reference: String,
        gross: Decimal,
        fee: Decimal,
    },
    Post(SettlementPostPlan),
}

async fn derive_item_settlement_state_from_ledger(
    conn: &mut PgConnection,
    item: &SettlementItemPlan,
) -> Result<SettlementItemState, WorkerError> {
    let row = if let Some(attempt_id) = item.attempt_id {
        let prefix = format!("settlement:attempt:{attempt_id}:");
        sqlx::query(
            "SELECT COALESCE(SUM(CASE
                        WHEN ga.account_type = 'GATEWAY_CLEARING' AND jl.direction = 'CREDIT' THEN jl.amount
                        WHEN ga.account_type = 'GATEWAY_CLEARING' AND jl.direction = 'DEBIT' THEN -jl.amount
                        ELSE 0 END), 0) AS gross,
                    COALESCE(SUM(CASE
                        WHEN ga.account_type = 'GATEWAY_FEE_ACCRUAL' AND jl.direction = 'DEBIT' THEN jl.amount
                        WHEN ga.account_type = 'GATEWAY_FEE_ACCRUAL' AND jl.direction = 'CREDIT' THEN -jl.amount
                        ELSE 0 END), 0) AS fee,
                    COUNT(DISTINCT je.id)::bigint AS entries
               FROM journal_entries je
               JOIN journal_lines jl ON jl.entry_id = je.id
               LEFT JOIN gl_accounts ga ON ga.id = jl.gl_account_id
              WHERE je.ref_type = 'SETTLEMENT_SWEEP'
                AND (left(je.ref_id, length($1::text)) = $1::text
                     OR je.ref_id IN (
                        SELECT 'settlement:' || ri.id::text
                          FROM reconciliation_items ri
                         WHERE ri.attempt_id = $2::uuid
                     ))",
        )
        .bind(&prefix)
        .bind(attempt_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(db_error)?
    } else if let Some(reference) = item.reference.as_deref() {
        let prefix = format!(
            "settlement:ref:{}:",
            item.identity_hash.as_deref().unwrap_or_default()
        );
        let alt_reference = item.alt_reference.clone().unwrap_or_default();
        sqlx::query(
            "SELECT COALESCE(SUM(CASE
                        WHEN ga.account_type = 'GATEWAY_CLEARING' AND jl.direction = 'CREDIT' THEN jl.amount
                        WHEN ga.account_type = 'GATEWAY_CLEARING' AND jl.direction = 'DEBIT' THEN -jl.amount
                        ELSE 0 END), 0) AS gross,
                    COALESCE(SUM(CASE
                        WHEN ga.account_type = 'GATEWAY_FEE_ACCRUAL' AND jl.direction = 'DEBIT' THEN jl.amount
                        WHEN ga.account_type = 'GATEWAY_FEE_ACCRUAL' AND jl.direction = 'CREDIT' THEN -jl.amount
                        ELSE 0 END), 0) AS fee,
                    COUNT(DISTINCT je.id)::bigint AS entries
               FROM journal_entries je
               JOIN journal_lines jl ON jl.entry_id = je.id
               LEFT JOIN gl_accounts ga ON ga.id = jl.gl_account_id
              WHERE je.ref_type = 'SETTLEMENT_SWEEP'
                AND (left(je.ref_id, length($1::text)) = $1::text
                     OR je.ref_id IN (
                        SELECT 'settlement:' || ri.id::text
                          FROM reconciliation_items ri
                         WHERE ri.gateway_id = $2::uuid
                           AND trim(ri.currency) = $3::text
                           AND (ri.our_reference = $4::text
                                OR ri.provider_reference = $4::text
                                OR ($5::text <> ''
                                    AND (ri.our_reference = $5::text
                                         OR ri.provider_reference = $5::text)))
                     ))",
        )
        .bind(&prefix)
        .bind(item.gateway_id)
        .bind(&item.currency)
        .bind(reference)
        .bind(&alt_reference)
        .fetch_one(&mut *conn)
        .await
        .map_err(db_error)?
    } else {
        return Ok(SettlementItemState::default());
    };
    let gross: Decimal = row.try_get("gross").unwrap_or(Decimal::ZERO);
    let fee: Decimal = row.try_get("fee").unwrap_or(Decimal::ZERO);
    let entries: i64 = row.try_get("entries").unwrap_or(0);
    Ok(SettlementItemState {
        gross: round_money(gross),
        fee: round_money(fee),
        postings: u32::try_from(entries.max(0)).unwrap_or(u32::MAX),
        ..SettlementItemState::default()
    })
}

async fn derive_group_settlement_state_from_ledger(
    conn: &mut PgConnection,
    base_ref: &str,
) -> Result<SettlementGroupState, WorkerError> {
    let prefix = format!("{base_ref}:");
    let row = sqlx::query(
        "SELECT COALESCE(SUM(CASE
                    WHEN ga.account_type = 'GATEWAY_CLEARING' AND jl.direction = 'CREDIT' THEN jl.amount
                    WHEN ga.account_type = 'GATEWAY_CLEARING' AND jl.direction = 'DEBIT' THEN -jl.amount
                    ELSE 0 END), 0) AS gross,
                COALESCE(SUM(CASE
                    WHEN ga.account_type = 'GATEWAY_FEE_ACCRUAL' AND jl.direction = 'DEBIT' THEN jl.amount
                    WHEN ga.account_type = 'GATEWAY_FEE_ACCRUAL' AND jl.direction = 'CREDIT' THEN -jl.amount
                    ELSE 0 END), 0) AS fee,
                COUNT(DISTINCT je.id)::bigint AS entries
           FROM journal_entries je
           JOIN journal_lines jl ON jl.entry_id = je.id
           LEFT JOIN gl_accounts ga ON ga.id = jl.gl_account_id
          WHERE je.ref_type = 'SETTLEMENT_SWEEP'
            AND (je.ref_id = $1::text OR left(je.ref_id, length($2::text)) = $2::text)",
    )
    .bind(base_ref)
    .bind(&prefix)
    .fetch_one(&mut *conn)
    .await
    .map_err(db_error)?;
    let gross: Decimal = row.try_get("gross").unwrap_or(Decimal::ZERO);
    let fee: Decimal = row.try_get("fee").unwrap_or(Decimal::ZERO);
    let entries: i64 = row.try_get("entries").unwrap_or(0);
    Ok(SettlementGroupState {
        gross: round_money(gross),
        fee: round_money(fee),
        postings: u32::try_from(entries.max(0)).unwrap_or(u32::MAX),
        ..SettlementGroupState::default()
    })
}

async fn load_item_settlement_state(
    conn: &mut PgConnection,
    item: &SettlementItemPlan,
) -> Result<(SettlementItemState, bool), WorkerError> {
    let stored: Option<Value> = read_recon_cursor(conn, &item.item_state_key).await?;
    if let Some(state) = SettlementItemState::from_value(stored.as_ref())? {
        return Ok((state, true));
    }
    let state = derive_item_settlement_state_from_ledger(conn, item).await?;
    Ok((state, false))
}

async fn load_group_settlement_state(
    conn: &mut PgConnection,
    key: &str,
    base_ref: &str,
) -> Result<(SettlementGroupState, bool), WorkerError> {
    let stored: Option<Value> = read_recon_cursor(conn, key).await?;
    if let Some(state) = SettlementGroupState::from_value(stored.as_ref())? {
        return Ok((state, true));
    }
    let state = derive_group_settlement_state_from_ledger(conn, base_ref).await?;
    Ok((state, false))
}

/// Namespaced per-row deduplication key for statement ingestion.
///
/// Includes `row_type` and key source so a `CHARGEBACK` and `SETTLEMENT` referencing the same
/// payment do not collide, and never keys on `batch_reference` alone (combining it with amount
/// and occurrence timestamp so distinct lines inside one batch are all preserved).
fn statement_row_dedupe_key(row: &StatementRow) -> String {
    let row_type = row.row_type.trim().to_ascii_uppercase();
    let occurred = || {
        row.occurred_at
            .map(|value| {
                DateTime::<Utc>::from_naive_utc_and_offset(value, Utc)
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            })
            .unwrap_or_default()
    };
    if let Some(reference) = row.our_reference.as_deref().filter(|v| !v.is_empty()) {
        return format!("{row_type}:our:{reference}");
    }
    if let Some(reference) = row.provider_reference.as_deref().filter(|v| !v.is_empty()) {
        return format!("{row_type}:prov:{reference}");
    }
    if let Some(reference) = row.batch_reference.as_deref().filter(|v| !v.is_empty()) {
        return format!(
            "{row_type}:batch:{reference}|{}|{}",
            money_text(row.amount),
            occurred()
        );
    }
    format!("{row_type}:amt:{}|{}", money_text(row.amount), occurred())
}

impl ReconciliationJobHandler {
    #[must_use]
    pub fn new(config: ReconciliationHandlerConfig) -> Self {
        Self { config }
    }
}

#[async_trait]
impl BackgroundJobHandler for ReconciliationJobHandler {
    async fn handle(&self, job: &BackgroundJobRow) -> Result<(), WorkerError> {
        let run_id = Uuid::parse_str(&job.reference_id)
            .map_err(|_| WorkerError::Failed("RECONCILIATION_RUN_NOT_FOUND: bad id".to_owned()))?;
        let run = sqlx::query(
            "SELECT id, statement_source_id, file_hash, stats_json, file_name, window_start,
                    window_end, storage_object_id, ingested_at, currency, auto_post
               FROM reconciliation_runs WHERE id = $1",
        )
        .bind(run_id)
        .fetch_optional(&self.config.pool)
        .await
        .map_err(db_error)?;
        let Some(run) = run else {
            return Err(WorkerError::Failed(
                "RECONCILIATION_RUN_NOT_FOUND: The reconciliation run does not exist".to_owned(),
            ));
        };
        let statement_source_id: Uuid = run.try_get("statement_source_id").map_err(row_error)?;
        let file_hash: String = run.try_get("file_hash").map_err(row_error)?;
        let file_name: Option<String> = run.try_get("file_name").unwrap_or(None);
        let window_start: Option<NaiveDateTime> = run.try_get("window_start").ok();
        let window_end: Option<NaiveDateTime> = run.try_get("window_end").ok();
        let storage_object_id: Option<Uuid> = run.try_get("storage_object_id").unwrap_or(None);
        let ingested_at: Option<NaiveDateTime> = run.try_get("ingested_at").unwrap_or(None);
        let auto_post: Option<bool> = run.try_get("auto_post").unwrap_or(None);

        if ingested_at.is_some() {
            // The run is committed: a retried job still re-attempts the settlement sweep (the ledger
            // dedupes) and the idempotent follow-up.
            self.post_settlement_sweeps(run_id, statement_source_id, auto_post)
                .await?;
            self.follow_up(run_id).await?;
            info!(run_id = %run_id, "reconciliation run was already ingested");
            return Ok(());
        }
        let Some(storage_object_id) = storage_object_id else {
            return Err(WorkerError::Failed(
                "RECONCILIATION_FILE_MISSING: The reconciliation run carries no statement file"
                    .to_owned(),
            ));
        };
        let Some(reader) = &self.config.object_reader else {
            return Err(WorkerError::Failed(
                "OBJECT_STORAGE_UNAVAILABLE: no object reader is registered".to_owned(),
            ));
        };
        let bytes = reader
            .read_internal(storage_object_id, "recon-parse-worker")
            .await?;
        let result = self
            .ingest(
                run_id,
                statement_source_id,
                &file_hash,
                &bytes,
                file_name.as_deref(),
                window_start,
                window_end,
            )
            .await?;
        let sweeps = self
            .post_settlement_sweeps(run_id, statement_source_id, auto_post)
            .await?;
        self.follow_up(run_id).await?;
        info!(
            run_id = %result.run_id,
            total_rows = result.total_rows,
            matched = result.matched,
            amount_mismatch = result.amount_mismatch,
            missing_at_gateway = result.missing_at_gateway,
            missing_locally = result.missing_locally,
            fee_variances = result.fee_variances,
            settlement_sweeps = sweeps,
            idempotent = result.idempotent,
            "reconciliation run finished"
        );
        Ok(())
    }
}

impl ReconciliationJobHandler {
    #[allow(clippy::too_many_arguments)]
    async fn ingest(
        &self,
        run_id: Uuid,
        statement_source_id: Uuid,
        file_hash: &str,
        content: &[u8],
        file_name: Option<&str>,
        window_start: Option<NaiveDateTime>,
        window_end: Option<NaiveDateTime>,
    ) -> Result<IngestResult, WorkerError> {
        let source = sqlx::query(
            "SELECT id, gateway_id, parser_config, currency, env::text AS env, credential_set_id
               FROM statement_sources WHERE id = $1",
        )
        .bind(statement_source_id)
        .fetch_optional(&self.config.pool)
        .await
        .map_err(db_error)?;
        let Some(source) = source else {
            return Err(WorkerError::Failed(
                "STATEMENT_SOURCE_NOT_FOUND: Statement source not found".to_owned(),
            ));
        };
        let gateway_id: Uuid = source.try_get("gateway_id").map_err(row_error)?;
        let parser_config: Value = source.try_get("parser_config").map_err(row_error)?;
        let source_currency: Option<String> = source.try_get("currency").unwrap_or(None);
        let source_env: Option<String> = source.try_get("env").unwrap_or(None);
        let source_credential_set: Option<Uuid> =
            source.try_get("credential_set_id").unwrap_or(None);
        let mut config = statement_parser_config(&parser_config, self.config.xlsx_parser_available);
        if config.format == StatementFormat::Csv {
            let lower_name = file_name.unwrap_or_default().to_ascii_lowercase();
            let prefix = String::from_utf8_lossy(&content[..content.len().min(512)]);
            let trimmed = prefix.trim_start();
            if lower_name.ends_with(".mt940")
                || lower_name.ends_with(".sta")
                || trimmed.starts_with(":20:")
                || trimmed.starts_with("{1:")
            {
                config.format = StatementFormat::Mt940;
            } else if lower_name.ends_with(".xml")
                || trimmed.starts_with("<?xml")
                || trimmed.starts_with("<Document")
                || trimmed.starts_with("<BkToCstmrStmt")
            {
                config.format = StatementFormat::Camt053;
            }
        }
        let raw_rows = parse_statement_rows(&config, content).map_err(WorkerError::Failed)?;
        let normalized: Vec<StatementRow> = raw_rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                normalize_row(row, &config).map_err(|reason| {
                    let line = match config.format {
                        StatementFormat::Csv if config.header_row => index + 2,
                        _ => index + 1,
                    };
                    WorkerError::Failed(format!("STATEMENT_PARSE_FAILED: row {line}: {reason}"))
                })
            })
            .collect::<Result<_, _>>()?;
        let now = now_utc();
        let window_start = window_start.unwrap_or(now - chrono::Duration::days(31));
        let window_end = window_end.unwrap_or(now);

        let mut tx = self.config.pool.begin().await.map_err(db_error)?;
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut seen_refs: BTreeSet<String> = BTreeSet::new();
        let mut matched = 0_i64;
        let mut amount_mismatch = 0_i64;
        let mut missing_at_gateway = 0_i64;
        let mut missing_locally = 0_i64;
        let mut duplicates = 0_i64;
        let mut fee_variances = 0_i64;
        let mut ambiguous = 0_i64;

        for row in &normalized {
            let dedupe_key = statement_row_dedupe_key(row);
            if seen.contains(&dedupe_key) {
                duplicates += 1;
                insert_item(
                    &mut tx,
                    run_id,
                    None,
                    row,
                    RECON_DUPLICATE,
                    ItemContext {
                        currency: row.currency.clone().or_else(|| source_currency.clone()),
                        gateway_id: Some(gateway_id),
                        env: source_env.clone(),
                        credential_set_id: source_credential_set,
                    },
                    row.our_reference.clone().unwrap_or_default(),
                    row.provider_reference.clone().unwrap_or_default(),
                )
                .await?;
                continue;
            }
            seen.insert(dedupe_key.clone());
            if let Some(r) = row.our_reference.as_deref().filter(|v| !v.is_empty()) {
                seen_refs.insert(r.to_owned());
            }
            if let Some(r) = row.provider_reference.as_deref().filter(|v| !v.is_empty()) {
                seen_refs.insert(r.to_owned());
            }

            let row_currency = row.currency.clone().or_else(|| source_currency.clone());
            let scope = MatchScope {
                gateway_id,
                env: source_env.as_deref(),
                currency: row_currency.as_deref(),
            };
            let attempt = match resolve_attempt(&mut tx, row, &scope).await? {
                AttemptMatch::None => {
                    missing_at_gateway += 1;
                    insert_item(
                        &mut tx,
                        run_id,
                        None,
                        row,
                        RECON_MISSING_AT_GATEWAY,
                        ItemContext {
                            currency: row_currency.clone(),
                            gateway_id: Some(gateway_id),
                            env: source_env.clone(),
                            credential_set_id: source_credential_set,
                        },
                        row.our_reference.clone().unwrap_or_default(),
                        row.provider_reference.clone().unwrap_or_default(),
                    )
                    .await?;
                    continue;
                }
                AttemptMatch::Ambiguous(matches) => {
                    ambiguous += 1;
                    let item_id = insert_item(
                        &mut tx,
                        run_id,
                        None,
                        row,
                        RECON_MISSING_AT_GATEWAY,
                        ItemContext {
                            currency: row_currency.clone(),
                            gateway_id: Some(gateway_id),
                            env: source_env.clone(),
                            credential_set_id: source_credential_set,
                        },
                        row.our_reference.clone().unwrap_or_default(),
                        row.provider_reference.clone().unwrap_or_default(),
                    )
                    .await?;
                    let reference = row
                        .our_reference
                        .as_deref()
                        .or(row.provider_reference.as_deref())
                        .unwrap_or("(no reference)");
                    let notes = format!(
                        "Reconciliation run {run_id}: statement reference '{reference}' matches at least {matches} local attempts for gateway {gateway_id} (env {}, currency {}). The line was not attached to a guessed attempt; narrow the reference or resolve it manually.",
                        source_env.as_deref().unwrap_or("(any)"),
                        row_currency.as_deref().unwrap_or("(any)")
                    );
                    let opened = raise_keyed_case(
                        &mut tx,
                        &KeyedCaseInput {
                            kind: CaseKind::Conflict,
                            priority: MonitorPriority::P2,
                            subject_key: &format!("recon.ambiguous:{run_id}:{dedupe_key}"),
                            attempt_id: None,
                            reconciliation_item_id: Some(item_id),
                            notes: &notes,
                            sla_hours: 24,
                            now,
                            dedupe_on_attempt: false,
                            title: Some("Ambiguous statement match"),
                        },
                    )
                    .await?;
                    if opened.created {
                        if let Some(case_id) = opened.id {
                            sqlx::query(
                                "UPDATE reconciliation_items SET operator_case_id = $1
                                  WHERE id = $2 AND operator_case_id IS NULL",
                            )
                            .bind(case_id.to_string())
                            .bind(item_id)
                            .execute(&mut *tx)
                            .await
                            .map_err(db_error)?;
                        }
                    }
                    continue;
                }
                AttemptMatch::One(attempt) => {
                    seen_refs.insert(attempt.reference.clone());
                    if let Some(r) = attempt
                        .provider_reference
                        .as_deref()
                        .filter(|v| !v.is_empty())
                    {
                        seen_refs.insert(r.to_owned());
                    }
                    *attempt
                }
            };
            let expected = attempt
                .settled_amount
                .or(attempt.total_charged_amount)
                .unwrap_or(attempt.requested_amount);
            let amount_matches = expected
                .round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
                == row.amount.round_dp_with_strategy(
                    4,
                    rust_decimal::RoundingStrategy::MidpointAwayFromZero,
                );
            let result = if amount_matches {
                matched += 1;
                RECON_MATCHED
            } else {
                amount_mismatch += 1;
                RECON_AMOUNT_MISMATCH
            };
            let context = ItemContext {
                currency: row
                    .currency
                    .clone()
                    .or_else(|| attempt.currency.clone())
                    .or_else(|| source_currency.clone()),
                gateway_id: Some(gateway_id),
                env: attempt.env.clone().or_else(|| source_env.clone()),
                credential_set_id: attempt.credential_set_id.or(source_credential_set),
            };
            insert_item(
                &mut tx,
                run_id,
                Some(attempt.id),
                row,
                result,
                context.clone(),
                row.our_reference
                    .clone()
                    .unwrap_or_else(|| attempt.reference.clone()),
                row.provider_reference
                    .clone()
                    .or_else(|| attempt.provider_reference.clone())
                    .unwrap_or_default(),
            )
            .await?;

            if !is_settlement_row_type(&row.row_type) {
                info!(
                    run_id = %run_id,
                    attempt_id = %attempt.id,
                    row_type = %row.row_type,
                    "fee variance skipped for non-settlement statement row"
                );
            } else if attempt.settlement_sweepable() {
                let accrued_fee = round_money(attempt.gateway_fee_amount.unwrap_or(Decimal::ZERO));
                let statement_fee = round_money(row.fee);
                let Some(currency) = context.currency.clone() else {
                    warn!(run_id = %run_id, attempt_id = %attempt.id, "fee variance without currency context");
                    continue;
                };
                // Serialise fee true-ups for this attempt with every other overlapping statement
                // run. The advisory lock is transaction-scoped and released on commit/rollback.
                lock_reconciliation(&mut tx, &attempt_lock_key(attempt.id)).await?;
                let (prior_state, state_key, had_cursor) =
                    load_fee_state(&mut tx, attempt.id).await?;
                let target_true_up = round_money(statement_fee - accrued_fee);
                let delta = round_money(target_true_up - prior_state.cumulative_true_up);
                if delta == Decimal::ZERO {
                    // The statement's fee target is already reflected in the ledger (including
                    // the accrued base fee). Persist derived state/marker only when the cursor
                    // row was absent so later runs skip directly.
                    if !had_cursor {
                        let mut marker = prior_state.clone();
                        marker.last_run_id = Some(run_id.to_string());
                        write_recon_cursor(&mut tx, &state_key, &marker.to_value()).await?;
                    }
                    info!(
                        run_id = %run_id,
                        attempt_id = %attempt.id,
                        target_fee = money_text(statement_fee),
                        "fee variance already true-upped; skipping duplicate delta"
                    );
                } else {
                    let sequence = prior_state.postings.saturating_add(1);
                    let reference = format!(
                        "fee-variance:{}:target:{}:seq:{sequence}",
                        attempt.id,
                        money_text(statement_fee)
                    );
                    let posting = json!({
                        "amount": "0.0001",
                        "varianceAmount": money_text(delta),
                    });
                    let posted = self
                        .config
                        .fee_variance_poster
                        .post_scenario(
                            &mut tx,
                            "FEE_VARIANCE_TRUE_UP",
                            &reference,
                            &posting,
                            &PostingContext {
                                gateway_id: gateway_id.to_string(),
                                env: context.env.clone(),
                                credential_set_id: context
                                    .credential_set_id
                                    .map(|id| id.to_string()),
                                currency,
                            },
                        )
                        .await?;
                    fee_variances += 1;
                    if posted.is_some() {
                        let updated = FeeVarianceState {
                            cumulative_true_up: target_true_up,
                            postings: sequence,
                            last_run_id: Some(run_id.to_string()),
                        };
                        write_recon_cursor(&mut tx, &state_key, &updated.to_value()).await?;
                    }
                }
            } else {
                info!(
                    run_id = %run_id,
                    attempt_id = %attempt.id,
                    settlement_target = attempt.settlement_target.as_deref().unwrap_or(""),
                    gateway_kind = attempt.gateway_kind.as_deref().unwrap_or(""),
                    fee_bearer = attempt.fee_bearer.as_deref().unwrap_or(""),
                    "fee variance skipped for non-sweepable or non-accrued settlement attempt"
                );
            }
        }

        // Local attempts the statement does not list.
        let unmatched = sqlx::query(
            "SELECT pa.id, pa.reference, pa.provider_reference, pa.currency, pa.env::text AS env,
                    pa.credential_set_id
               FROM payment_attempts pa
               INNER JOIN rail_routes rr ON rr.id = pa.route_id
              WHERE rr.gateway_id = $1 AND pa.created_at >= $2 AND pa.created_at <= $3
                AND pa.status::text = ANY($4::text[])
                AND ($5::text IS NULL OR pa.env::text = $5)
                AND ($6::text IS NULL OR trim(pa.currency) = $6)",
        )
        .bind(gateway_id)
        .bind(window_start)
        .bind(window_end)
        .bind(
            ["SUCCEEDED", "DISPUTED", "PARTIALLY_REFUNDED"]
                .map(str::to_owned)
                .to_vec(),
        )
        .bind(source_env.as_deref())
        .bind(source_currency.as_deref())
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        for row in unmatched {
            let reference: String = row.try_get("reference").map_err(row_error)?;
            let provider_reference: Option<String> =
                row.try_get("provider_reference").unwrap_or(None);
            let key = match &provider_reference {
                Some(value) => value.clone(),
                None => reference.clone(),
            };
            if seen_refs.contains(&key) || seen_refs.contains(&reference) {
                continue;
            }
            missing_locally += 1;
            let attempt_id: Uuid = row.try_get("id").map_err(row_error)?;
            let attempt_currency: Option<String> = row.try_get("currency").unwrap_or(None);
            let attempt_env: Option<String> = row.try_get("env").unwrap_or(None);
            let attempt_credential_set: Option<Uuid> =
                row.try_get("credential_set_id").unwrap_or(None);
            sqlx::query(
                "INSERT INTO reconciliation_items (
                    id, created_at, updated_at, run_id, attempt_id, our_reference, provider_reference,
                    batch_reference, statement_amount, statement_fee, result, row_type, currency,
                    gateway_id, env, credential_set_id
                 ) VALUES ($1, now(), now(), $2, $3, $4, $5, NULL, 0, 0, 'MISSING_LOCALLY', NULL, $6, $7, $8, $9)",
            )
            .bind(Uuid::now_v7())
            .bind(run_id)
            .bind(attempt_id)
            .bind(&reference)
            .bind(provider_reference.unwrap_or_default())
            .bind(attempt_currency.or_else(|| source_currency.clone()))
            .bind(gateway_id)
            .bind(attempt_env.or_else(|| source_env.clone()))
            .bind(attempt_credential_set.or(source_credential_set))
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        }

        let stats = json!({
            "totalRows": normalized.len(),
            "matched": matched,
            "amountMismatch": amount_mismatch,
            "missingAtGateway": missing_at_gateway,
            "missingLocally": missing_locally,
            "duplicates": duplicates,
            "feeVariances": fee_variances,
            "ambiguous": ambiguous,
        });
        let ingested = sqlx::query(
            "UPDATE reconciliation_runs
                SET ingested_at = $2, stats_json = $3::jsonb, updated_at = now()
              WHERE id = $1 AND ingested_at IS NULL",
        )
        .bind(run_id)
        .bind(now)
        .bind(&stats)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?
        .rows_affected();
        if ingested == 0 {
            // Another worker ingested the very same run: roll this work back and report the
            // committed statistics of that run.
            tx.rollback().await.map_err(db_error)?;
            return self.existing_result(run_id, file_hash).await;
        }
        tx.commit().await.map_err(db_error)?;
        Ok(IngestResult {
            run_id,
            file_hash: file_hash.to_owned(),
            idempotent: false,
            total_rows: normalized.len() as i64,
            matched,
            amount_mismatch,
            missing_at_gateway,
            missing_locally,
            duplicates,
            fee_variances,
            ambiguous,
        })
    }

    /// `resultFromExistingRun`: the committed statistics of an already ingested run.
    async fn existing_result(
        &self,
        run_id: Uuid,
        file_hash: &str,
    ) -> Result<IngestResult, WorkerError> {
        let row = sqlx::query("SELECT stats_json FROM reconciliation_runs WHERE id = $1")
            .bind(run_id)
            .fetch_optional(&self.config.pool)
            .await
            .map_err(db_error)?;
        let stats = row
            .and_then(|row| row.try_get::<Value, _>("stats_json").ok())
            .unwrap_or(Value::Null);
        let count = |key: &str| stats.get(key).and_then(Value::as_i64).unwrap_or(0);
        Ok(IngestResult {
            run_id,
            file_hash: file_hash.to_owned(),
            idempotent: true,
            total_rows: count("totalRows"),
            matched: count("matched"),
            amount_mismatch: count("amountMismatch"),
            missing_at_gateway: count("missingAtGateway"),
            missing_locally: count("missingLocally"),
            duplicates: count("duplicates"),
            fee_variances: count("feeVariances"),
            ambiguous: count("ambiguous"),
        })
    }

    /// The T+N settlement sweep (`postSettlementSweeps`), grouped per full posting context.
    ///
    /// Each attempt/reference/batch carries durable posting state (in `worker_cursors` and derived
    /// from the append-only ledger on first use). Overlapping or re-uploaded statements skip
    /// already-swept economic events, revised statements post only a positive incremental sweep
    /// with a distinct revision reference, and unsupported negative/fee-only revisions are skipped
    /// cleanly. The state row is written in the same transaction as the journal posting.
    async fn post_settlement_sweeps(
        &self,
        run_id: Uuid,
        statement_source_id: Uuid,
        auto_post: Option<bool>,
    ) -> Result<u64, WorkerError> {
        if auto_post == Some(false) {
            info!(run_id = %run_id, "settlement sweep suppressed by autoPost=false");
            return Ok(0);
        }
        let source = sqlx::query(
            "SELECT id, gateway_id, parser_config, settlement_lag_days, currency, env::text AS env,
                    credential_set_id
               FROM statement_sources WHERE id = $1",
        )
        .bind(statement_source_id)
        .fetch_optional(&self.config.pool)
        .await
        .map_err(db_error)?;
        let Some(source) = source else {
            return Ok(0);
        };
        let gateway_id: Uuid = source.try_get("gateway_id").map_err(row_error)?;
        let parser_config: Value = source.try_get("parser_config").unwrap_or(Value::Null);
        let settlement_lag_days: i32 = source.try_get("settlement_lag_days").unwrap_or(0);
        let source_currency: Option<String> = source.try_get("currency").unwrap_or(None);
        let source_env: Option<String> = source.try_get("env").unwrap_or(None);
        let source_credential_set: Option<Uuid> =
            source.try_get("credential_set_id").unwrap_or(None);
        let batch_source = statement_parser_config(&parser_config, false).supports_batch_net
            || settlement_lag_days > 0;
        let items = sqlx::query(
            "SELECT id, attempt_id, result::text AS result, row_type, statement_amount, statement_fee,
                    batch_reference, currency, gateway_id, env::text AS env, credential_set_id,
                    operator_case_id, our_reference, provider_reference
               FROM reconciliation_items WHERE run_id = $1 ORDER BY created_at ASC",
        )
        .bind(run_id)
        .fetch_all(&self.config.pool)
        .await
        .map_err(db_error)?;
        let mut candidate_items = Vec::new();
        for item in items {
            let result: String = item.try_get("result").map_err(row_error)?;
            let row_type: Option<String> = item.try_get("row_type").unwrap_or(None);
            if !row_type.as_deref().is_some_and(is_settlement_row_type) {
                // Only explicit SETTLEMENT rows may feed positive SETTLEMENT_SWEEP credits;
                // debits, chargebacks, reversals, fees and unclassified rows are excluded.
                continue;
            }
            let operator_case_id: Option<String> = item.try_get("operator_case_id").unwrap_or(None);
            if operator_case_id.is_some() {
                // An ambiguous match (or another pre-cased exception) must not be swept.
                continue;
            }
            let batch_reference: Option<String> = item.try_get("batch_reference").unwrap_or(None);
            if !batch_source && batch_reference.is_none() {
                continue;
            }
            candidate_items.push(SettlementCandidate {
                id: item.try_get("id").map_err(row_error)?,
                attempt_id: item.try_get("attempt_id").unwrap_or(None),
                result,
                statement_amount: item.try_get("statement_amount").map_err(row_error)?,
                statement_fee: item.try_get("statement_fee").map_err(row_error)?,
                batch_reference,
                currency: item.try_get("currency").unwrap_or(None),
                gateway_id: item.try_get("gateway_id").unwrap_or(None),
                env: item.try_get("env").unwrap_or(None),
                credential_set_id: item.try_get("credential_set_id").unwrap_or(None),
                our_reference: item.try_get("our_reference").unwrap_or_default(),
                provider_reference: item.try_get("provider_reference").unwrap_or_default(),
            });
        }
        if candidate_items.is_empty() {
            return Ok(0);
        }
        let mut sweepable: BTreeMap<Uuid, bool> = BTreeMap::new();
        let attempt_ids: Vec<Uuid> = candidate_items
            .iter()
            .filter_map(|item| item.attempt_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if !attempt_ids.is_empty() {
            let rows = sqlx::query(
                "SELECT pa.id, pa.status::text AS status, pa.fee_bearer::text AS fee_bearer,
                        pa.settlement_target::text AS settlement_target,
                        rr.cost_model, g.kind::text AS gateway_kind
                   FROM payment_attempts pa
                   LEFT JOIN rail_routes rr ON rr.id = pa.route_id
                   LEFT JOIN gateway_versions gv ON gv.id = pa.gateway_version_id
                   LEFT JOIN gateways g ON g.id = gv.gateway_id
                  WHERE pa.id = ANY($1::uuid[])",
            )
            .bind(&attempt_ids)
            .fetch_all(&self.config.pool)
            .await
            .map_err(db_error)?;
            for row in rows {
                let id: Uuid = row.try_get("id").map_err(row_error)?;
                let status: Option<String> = row.try_get("status").unwrap_or(None);
                let gateway_kind: Option<String> = row.try_get("gateway_kind").unwrap_or(None);
                let settlement_target: Option<String> =
                    row.try_get("settlement_target").unwrap_or(None);
                let fee_bearer: Option<String> = row.try_get("fee_bearer").unwrap_or(None);
                let cost_model: Option<Value> = row.try_get("cost_model").unwrap_or(None);
                sweepable.insert(
                    id,
                    attempt_settlement_sweepable(
                        status.as_deref(),
                        settlement_target.as_deref(),
                        fee_bearer.as_deref(),
                        gateway_kind.as_deref(),
                        cost_model.as_ref(),
                    ),
                );
            }
        }
        let run_text = run_id.to_string();
        let mut groups: BTreeMap<String, SettlementGroupPlan> = BTreeMap::new();
        for item in candidate_items {
            if item.result == RECON_DUPLICATE {
                continue;
            }
            let item_sweepable = match item.attempt_id {
                Some(attempt_id) => sweepable.get(&attempt_id).copied().unwrap_or(false),
                None => batch_source,
            };
            if !item_sweepable {
                continue;
            }
            if item.statement_amount <= Decimal::ZERO {
                continue;
            }
            let Some(currency) = item.currency.clone().or_else(|| source_currency.clone()) else {
                continue;
            };
            let gateway = item.gateway_id.unwrap_or(gateway_id);
            let env = item.env.clone().or_else(|| source_env.clone());
            let credential_set_id = item.credential_set_id.or(source_credential_set);
            let env_key = env.clone().unwrap_or_else(|| "-".to_owned());
            let credential_key = credential_set_id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "-".to_owned());
            let context = PostingContext {
                gateway_id: gateway.to_string(),
                env,
                credential_set_id: credential_set_id.map(|id| id.to_string()),
                currency: currency.clone(),
            };
            let target_gross = round_money(item.statement_amount);
            let target_fee = round_money(item.statement_fee);
            let our_ref = item.our_reference.trim().to_owned();
            let provider_ref = item.provider_reference.trim().to_owned();
            let batch_reference = item.batch_reference.clone();
            let (
                item_state_key,
                item_lock_key,
                base_ref,
                reference,
                alt_reference,
                identity_hash,
            ) = match item.attempt_id {
                Some(attempt_id) => (
                    attempt_item_state_key(attempt_id),
                    attempt_lock_key(attempt_id),
                    format!(
                        "settlement:attempt:{attempt_id}:{gateway}:{env_key}:{credential_key}:{currency}"
                    ),
                    None,
                    None,
                    None,
                ),
                None => {
                    let (chosen, alternate) = if !our_ref.is_empty() {
                        (our_ref.clone(), provider_ref.clone())
                    } else if !provider_ref.is_empty() {
                        (provider_ref.clone(), String::new())
                    } else {
                        (format!("item:{}", item.id), String::new())
                    };
                    let hash = stable_state_hash(&[
                        "settlement-item",
                        &chosen,
                        &gateway.to_string(),
                        &env_key,
                        &credential_key,
                        &currency,
                    ]);
                    (
                        reference_item_state_key(&hash),
                        format!("recon:lock:item:{hash}"),
                        format!(
                            "settlement:ref:{hash}:{gateway}:{env_key}:{credential_key}:{currency}"
                        ),
                        Some(chosen),
                        Some(alternate),
                        Some(hash),
                    )
                }
            };
            let item_plan = SettlementItemPlan {
                attempt_id: item.attempt_id,
                item_state_key,
                item_lock_key,
                reference,
                alt_reference,
                identity_hash,
                target_gross,
                target_fee,
                gateway_id: gateway,
                currency: currency.clone(),
            };
            if let Some(batch) = batch_reference {
                let group_hash = stable_state_hash(&[
                    "settlement-batch",
                    &batch,
                    &gateway.to_string(),
                    &env_key,
                    &credential_key,
                    &currency,
                ]);
                let group_base_ref =
                    format!("settlement:{batch}:{gateway}:{env_key}:{credential_key}:{currency}");
                let group_key =
                    format!("batch|{batch}|{gateway}|{env_key}|{credential_key}|{currency}");
                let entry = groups
                    .entry(group_key)
                    .or_insert_with(|| SettlementGroupPlan {
                        batch_state_key: Some(batch_state_key(&group_hash)),
                        batch_lock_key: Some(batch_lock_key(&group_hash)),
                        group_base_ref,
                        context: context.clone(),
                        items: Vec::new(),
                    });
                entry.items.push(item_plan);
            } else {
                let group_key = format!("item|{}", item.id);
                groups.insert(
                    group_key,
                    SettlementGroupPlan {
                        batch_state_key: None,
                        batch_lock_key: None,
                        group_base_ref: base_ref,
                        context,
                        items: vec![item_plan],
                    },
                );
            }
        }
        let mut posted = 0_u64;
        for group in groups.values() {
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            let mut lock_keys: BTreeSet<String> = BTreeSet::new();
            if let Some(lock) = &group.batch_lock_key {
                lock_keys.insert(lock.clone());
            }
            for item in &group.items {
                lock_keys.insert(item.item_lock_key.clone());
            }
            for key in &lock_keys {
                lock_reconciliation(&mut tx, key).await?;
            }
            let (mut group_state, group_had_row) = if let Some(key) = &group.batch_state_key {
                load_group_settlement_state(&mut tx, key, &group.group_base_ref).await?
            } else {
                (SettlementGroupState::default(), true)
            };
            let mut item_states: BTreeMap<String, (SettlementItemState, bool)> = BTreeMap::new();
            for item in &group.items {
                if !item_states.contains_key(&item.item_state_key) {
                    let loaded = load_item_settlement_state(&mut tx, item).await?;
                    item_states.insert(item.item_state_key.clone(), loaded);
                }
            }
            let all_items_unposted = item_states.values().all(|(state, _)| {
                state.gross.is_zero() && state.fee.is_zero() && state.postings == 0
            });
            let legacy_group_only =
                group.batch_state_key.is_some() && group_state.postings > 0 && all_items_unposted;
            let mut marker_states: BTreeMap<String, SettlementItemState> = BTreeMap::new();
            let mut marker_group = false;
            let mut action = SettlementExecutionPlan::Skip;
            if legacy_group_only {
                let target_gross = round_money(
                    group
                        .items
                        .iter()
                        .map(|item| item.target_gross)
                        .sum::<Decimal>(),
                );
                let target_fee = round_money(
                    group
                        .items
                        .iter()
                        .map(|item| item.target_fee)
                        .sum::<Decimal>(),
                );
                let delta_gross = round_money(target_gross - group_state.gross);
                let delta_fee = round_money(target_fee - group_state.fee);
                if delta_gross.is_zero() && delta_fee.is_zero() {
                    let same_run = group_state.last_run_id.as_deref() == Some(run_text.as_str());
                    if same_run
                        && group_state.postings == 1
                        && group_state.last_ref.as_deref() == Some(group.group_base_ref.as_str())
                    {
                        action = SettlementExecutionPlan::Replay {
                            reference: group.group_base_ref.clone(),
                            gross: target_gross,
                            fee: target_fee,
                        };
                    } else {
                        if !group_had_row {
                            marker_group = true;
                        }
                        info!(
                            run_id = %run_id,
                            "batch settlement sweep duplicate skipped"
                        );
                    }
                } else if delta_gross > Decimal::ZERO
                    && delta_fee >= Decimal::ZERO
                    && round_money(delta_gross - delta_fee) > Decimal::ZERO
                {
                    let next_sequence = group_state.postings.saturating_add(1);
                    let reference = if group_state.postings == 0 {
                        group.group_base_ref.clone()
                    } else {
                        revision_reference(&group.group_base_ref, next_sequence)
                    };
                    let mut updates = Vec::new();
                    for item in &group.items {
                        let (old_state, _) = item_states
                            .get(&item.item_state_key)
                            .expect("item state loaded above");
                        let mut new_state = old_state.clone();
                        new_state.gross = item.target_gross;
                        new_state.fee = item.target_fee;
                        new_state.postings = old_state.postings.saturating_add(1);
                        new_state.last_run_id = Some(run_text.clone());
                        new_state.last_ref = Some(reference.clone());
                        new_state.last_skipped_run = None;
                        new_state.last_skipped_reason = None;
                        updates.push((item.item_state_key.clone(), new_state));
                    }
                    let mut new_group = group_state.clone();
                    new_group.gross = round_money(group_state.gross + delta_gross);
                    new_group.fee = round_money(group_state.fee + delta_fee);
                    new_group.postings = next_sequence;
                    new_group.last_run_id = Some(run_text.clone());
                    new_group.last_ref = Some(reference.clone());
                    new_group.last_skipped_run = None;
                    new_group.last_skipped_reason = None;
                    action = SettlementExecutionPlan::Post(SettlementPostPlan {
                        reference,
                        gross: delta_gross,
                        fee: delta_fee,
                        item_updates: updates,
                        group_update: Some(new_group),
                    });
                } else {
                    warn!(
                        run_id = %run_id,
                        "batch settlement revision skipped: unsupported non-positive/fee-only delta"
                    );
                    group_state.last_skipped_run = Some(run_text.clone());
                    group_state.last_skipped_reason = Some(format!(
                        "non-positive or fee-only batch revision: gross delta {}, fee delta {}",
                        money_text(delta_gross),
                        money_text(delta_fee)
                    ));
                    marker_group = true;
                }
            } else {
                let mut prepared: Vec<SettlementItemPlan> = Vec::new();
                let mut total_delta_gross = Decimal::ZERO;
                let mut total_delta_fee = Decimal::ZERO;
                let mut all_zero_same_run = true;
                let mut skipped_revision = false;
                for item in &group.items {
                    let (state, had_row) = item_states
                        .get(&item.item_state_key)
                        .expect("item state loaded above");
                    let delta_gross = round_money(item.target_gross - state.gross);
                    let delta_fee = round_money(item.target_fee - state.fee);
                    if delta_gross.is_zero() && delta_fee.is_zero() {
                        let same_run = state.last_run_id.as_deref() == Some(run_text.as_str());
                        if !same_run {
                            all_zero_same_run = false;
                        }
                        if !*had_row {
                            marker_states.insert(item.item_state_key.clone(), state.clone());
                        }
                        continue;
                    }
                    all_zero_same_run = false;
                    if delta_gross > Decimal::ZERO
                        && delta_fee >= Decimal::ZERO
                        && round_money(delta_gross - delta_fee) > Decimal::ZERO
                    {
                        total_delta_gross += delta_gross;
                        total_delta_fee += delta_fee;
                        prepared.push(item.clone());
                    } else {
                        skipped_revision = true;
                        warn!(
                            run_id = %run_id,
                            attempt_id = ?item.attempt_id,
                            gross_delta = %money_text(delta_gross),
                            fee_delta = %money_text(delta_fee),
                            "settlement revision skipped: unsupported non-positive/fee-only delta"
                        );
                        let mut marked = state.clone();
                        marked.last_skipped_run = Some(run_text.clone());
                        marked.last_skipped_reason = Some(format!(
                            "non-positive or fee-only settlement revision: gross delta {}, fee delta {}",
                            money_text(delta_gross),
                            money_text(delta_fee)
                        ));
                        marker_states.insert(item.item_state_key.clone(), marked);
                    }
                }
                if !prepared.is_empty() {
                    let total_delta_gross = round_money(total_delta_gross);
                    let total_delta_fee = round_money(total_delta_fee);
                    let (reference, batch_next) = if group.batch_state_key.is_some() {
                        let next = group_state.postings.saturating_add(1);
                        let reference = if group_state.postings == 0 {
                            group.group_base_ref.clone()
                        } else {
                            revision_reference(&group.group_base_ref, next)
                        };
                        (reference, Some(next))
                    } else {
                        let old_state = prepared
                            .first()
                            .and_then(|item| item_states.get(&item.item_state_key))
                            .map(|(state, _)| state)
                            .expect("prepared item state exists");
                        let next = old_state.postings.saturating_add(1);
                        let reference = if old_state.postings == 0 {
                            group.group_base_ref.clone()
                        } else {
                            revision_reference(&group.group_base_ref, next)
                        };
                        (reference, None)
                    };
                    let mut updates = Vec::new();
                    for item in &prepared {
                        let old_state = item_states
                            .get(&item.item_state_key)
                            .map(|(state, _)| state)
                            .expect("prepared item state exists");
                        let mut new_state = old_state.clone();
                        new_state.gross = item.target_gross;
                        new_state.fee = item.target_fee;
                        new_state.postings = old_state.postings.saturating_add(1);
                        new_state.last_run_id = Some(run_text.clone());
                        new_state.last_ref = Some(reference.clone());
                        new_state.last_skipped_run = None;
                        new_state.last_skipped_reason = None;
                        updates.push((item.item_state_key.clone(), new_state));
                    }
                    let group_update = if let Some(next) = batch_next {
                        let mut updated_group = group_state.clone();
                        updated_group.gross = round_money(group_state.gross + total_delta_gross);
                        updated_group.fee = round_money(group_state.fee + total_delta_fee);
                        updated_group.postings = next;
                        updated_group.last_run_id = Some(run_text.clone());
                        updated_group.last_ref = Some(reference.clone());
                        updated_group.last_skipped_run = None;
                        updated_group.last_skipped_reason = None;
                        Some(updated_group)
                    } else {
                        None
                    };
                    action = SettlementExecutionPlan::Post(SettlementPostPlan {
                        reference,
                        gross: total_delta_gross,
                        fee: total_delta_fee,
                        item_updates: updates,
                        group_update,
                    });
                } else if !skipped_revision && all_zero_same_run {
                    let all_simple_first_post = group.items.iter().all(|item| {
                        item_states
                            .get(&item.item_state_key)
                            .is_some_and(|(state, _)| {
                                state.last_run_id.as_deref() == Some(run_text.as_str())
                                    && state.postings == 1
                                    && state.last_ref.as_deref()
                                        == Some(group.group_base_ref.as_str())
                            })
                    });
                    let batch_ok = if group.batch_state_key.is_some() {
                        group_state.postings == 1
                            && group_state.last_ref.as_deref()
                                == Some(group.group_base_ref.as_str())
                    } else {
                        true
                    };
                    if all_simple_first_post && batch_ok {
                        let gross = round_money(
                            group
                                .items
                                .iter()
                                .map(|item| item.target_gross)
                                .sum::<Decimal>(),
                        );
                        let fee = round_money(
                            group
                                .items
                                .iter()
                                .map(|item| item.target_fee)
                                .sum::<Decimal>(),
                        );
                        action = SettlementExecutionPlan::Replay {
                            reference: group.group_base_ref.clone(),
                            gross,
                            fee,
                        };
                    } else {
                        if group.batch_state_key.is_some() && !group_had_row {
                            marker_group = true;
                        }
                        info!(run_id = %run_id, "settlement sweep duplicate skipped");
                    }
                } else {
                    if group.batch_state_key.is_some() && !group_had_row {
                        marker_group = true;
                    }
                    info!(
                        run_id = %run_id,
                        "settlement sweep skipped without incremental posting"
                    );
                }
            }
            match action {
                SettlementExecutionPlan::Skip => {
                    for (key, state) in &marker_states {
                        write_recon_cursor(&mut tx, key, &state.to_value()).await?;
                    }
                    if marker_group {
                        if let Some(key) = &group.batch_state_key {
                            write_recon_cursor(&mut tx, key, &group_state.to_value()).await?;
                        }
                    }
                    tx.commit().await.map_err(db_error)?;
                }
                SettlementExecutionPlan::Replay {
                    reference,
                    gross,
                    fee,
                } => {
                    let settled = round_money(gross - fee);
                    if settled <= Decimal::ZERO {
                        tx.rollback().await.map_err(db_error)?;
                        continue;
                    }
                    let values = json!({
                        "amount": money_text(gross),
                        "gatewayFeeAmount": money_text(fee),
                        "settledAmount": money_text(settled),
                    });
                    let journal_entry_id = self
                        .config
                        .fee_variance_poster
                        .post_scenario(
                            &mut tx,
                            "SETTLEMENT_SWEEP",
                            &reference,
                            &values,
                            &group.context,
                        )
                        .await?;
                    if journal_entry_id.is_some() {
                        for (key, state) in &marker_states {
                            write_recon_cursor(&mut tx, key, &state.to_value()).await?;
                        }
                        if marker_group {
                            if let Some(key) = &group.batch_state_key {
                                write_recon_cursor(&mut tx, key, &group_state.to_value()).await?;
                            }
                        }
                        tx.commit().await.map_err(db_error)?;
                        posted += 1;
                    } else {
                        tx.rollback().await.map_err(db_error)?;
                    }
                }
                SettlementExecutionPlan::Post(plan) => {
                    let settled = round_money(plan.gross - plan.fee);
                    if settled <= Decimal::ZERO {
                        tx.rollback().await.map_err(db_error)?;
                        continue;
                    }
                    let values = json!({
                        "amount": money_text(plan.gross),
                        "gatewayFeeAmount": money_text(plan.fee),
                        "settledAmount": money_text(settled),
                    });
                    let journal_entry_id = self
                        .config
                        .fee_variance_poster
                        .post_scenario(
                            &mut tx,
                            "SETTLEMENT_SWEEP",
                            &plan.reference,
                            &values,
                            &group.context,
                        )
                        .await?;
                    if journal_entry_id.is_some() {
                        for (key, state) in &marker_states {
                            write_recon_cursor(&mut tx, key, &state.to_value()).await?;
                        }
                        for (key, state) in &plan.item_updates {
                            write_recon_cursor(&mut tx, key, &state.to_value()).await?;
                        }
                        if let Some(updated_group) = &plan.group_update {
                            if let Some(key) = &group.batch_state_key {
                                write_recon_cursor(&mut tx, key, &updated_group.to_value()).await?;
                            }
                        } else if marker_group {
                            if let Some(key) = &group.batch_state_key {
                                write_recon_cursor(&mut tx, key, &group_state.to_value()).await?;
                            }
                        }
                        tx.commit().await.map_err(db_error)?;
                        posted += 1;
                    } else {
                        tx.rollback().await.map_err(db_error)?;
                    }
                }
            }
        }
        Ok(posted)
    }

    /// The AUTO-23 follow-up: keyed exception cases, statement chargeback intake, UNKNOWN evidence.
    async fn follow_up(&self, run_id: Uuid) -> Result<(), WorkerError> {
        if !self.config.follow_up {
            return Ok(());
        }
        let run = sqlx::query("SELECT statement_source_id FROM reconciliation_runs WHERE id = $1")
            .bind(run_id)
            .fetch_optional(&self.config.pool)
            .await
            .map_err(db_error)?;
        let Some(run) = run else { return Ok(()) };
        let statement_source_id: Uuid = run.try_get("statement_source_id").map_err(row_error)?;
        let source =
            sqlx::query("SELECT gateway_id, currency FROM statement_sources WHERE id = $1")
                .bind(statement_source_id)
                .fetch_optional(&self.config.pool)
                .await
                .map_err(db_error)?;
        let now = now_utc();
        let items = sqlx::query(
            "SELECT id, attempt_id, result::text AS result, statement_amount, our_reference, provider_reference,
                    row_type, currency, operator_case_id
               FROM reconciliation_items WHERE run_id = $1 ORDER BY created_at ASC",
        )
        .bind(run_id)
        .fetch_all(&self.config.pool)
        .await
        .map_err(db_error)?;
        let max_cases = self.config.max_cases.max(1);
        let mut cases = 0_i64;
        let mut overflow = 0_i64;
        let mut disputes_queued = 0_i64;
        let mut unknown_evidence = 0_i64;
        let mut exception_count = 0_i64;
        for item in &items {
            let result: String = item.try_get("result").map_err(row_error)?;
            if !matches!(
                result.as_str(),
                RECON_AMOUNT_MISMATCH | RECON_MISSING_AT_GATEWAY | RECON_MISSING_LOCALLY
            ) {
                continue;
            }
            if item
                .try_get::<Option<String>, _>("operator_case_id")
                .unwrap_or(None)
                .is_some()
            {
                // Ambiguous matches already opened their own keyed case atomically with the item.
                continue;
            }
            exception_count += 1;
            if exception_count > max_cases {
                continue;
            }
            let item_id: Uuid = item.try_get("id").map_err(row_error)?;
            let attempt_id: Option<Uuid> = item.try_get("attempt_id").unwrap_or(None);
            let amount: Decimal = item.try_get("statement_amount").map_err(row_error)?;
            let our_reference: String = item.try_get("our_reference").unwrap_or_default();
            let provider_reference: String = item.try_get("provider_reference").unwrap_or_default();
            let refs = format!(
                "our reference '{our_reference}', provider reference '{provider_reference}'"
            );
            let (kind, priority, sla_hours, notes) = match result.as_str() {
                RECON_AMOUNT_MISMATCH => (
                    CaseKind::Mismatch,
                    MonitorPriority::P2,
                    24,
                    format!(
                        "Reconciliation run {run_id}: the statement amount {} differs from what we expected for the attempt ({refs}). Find out which side is wrong.",
                        money_text(amount)
                    ),
                ),
                RECON_MISSING_AT_GATEWAY => (
                    CaseKind::UnmatchedStatement,
                    MonitorPriority::P2,
                    24,
                    format!(
                        "Reconciliation run {run_id}: the statement lists a payment of {} that matches none of our attempts ({refs}). Identify it or raise it with the provider.",
                        money_text(amount)
                    ),
                ),
                _ => (
                    CaseKind::Mismatch,
                    MonitorPriority::P3,
                    72,
                    format!(
                        "Reconciliation run {run_id}: our attempt ({refs}) is not on the statement of the period. Check whether the provider settled it."
                    ),
                ),
            };
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            let opened = raise_keyed_case(
                &mut tx,
                &KeyedCaseInput {
                    kind,
                    priority,
                    subject_key: &format!("recon.item:{item_id}"),
                    attempt_id,
                    reconciliation_item_id: Some(item_id),
                    notes: &notes,
                    sla_hours,
                    now,
                    dedupe_on_attempt: false,
                    title: None,
                },
            )
            .await?;
            if opened.created {
                if let Some(case_id) = opened.id {
                    cases += 1;
                    sqlx::query(
                        "UPDATE reconciliation_items SET operator_case_id = $1
                          WHERE id = $2 AND operator_case_id IS NULL",
                    )
                    .bind(case_id.to_string())
                    .bind(item_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_error)?;
                }
            }
            tx.commit().await.map_err(db_error)?;
        }
        if exception_count > max_cases {
            overflow = exception_count - max_cases;
            let notes = format!(
                "Reconciliation run {run_id} has {exception_count} exceptions; cases were opened for the first {max_cases}. Review the remaining {overflow} in the run's report."
            );
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            raise_keyed_case(
                &mut tx,
                &KeyedCaseInput {
                    kind: CaseKind::Mismatch,
                    priority: MonitorPriority::P2,
                    subject_key: &format!("recon.overflow:{run_id}"),
                    attempt_id: None,
                    reconciliation_item_id: None,
                    notes: &notes,
                    sla_hours: 24,
                    now,
                    dedupe_on_attempt: false,
                    title: None,
                },
            )
            .await?;
            tx.commit().await.map_err(db_error)?;
        }

        // Statement CHARGEBACK rows queue the existing dispute intake job.
        if let Some(source) = source {
            let gateway_id: Uuid = source.try_get("gateway_id").map_err(row_error)?;
            let source_currency: Option<String> = source.try_get("currency").unwrap_or(None);
            for item in &items {
                let result: String = item.try_get("result").map_err(row_error)?;
                let row_type: Option<String> = item.try_get("row_type").unwrap_or(None);
                let attempt_id: Option<Uuid> = item.try_get("attempt_id").unwrap_or(None);
                if result == RECON_DUPLICATE
                    || row_type
                        .map(|value| value.to_uppercase() != ROW_CHARGEBACK)
                        .unwrap_or(true)
                {
                    continue;
                }
                let Some(attempt_id) = attempt_id else {
                    continue;
                };
                let provider_reference: String =
                    item.try_get("provider_reference").unwrap_or_default();
                let our_reference: String = item.try_get("our_reference").unwrap_or_default();
                let external_dispute_ref = if provider_reference.trim().is_empty() {
                    our_reference.trim().to_owned()
                } else {
                    provider_reference.trim().to_owned()
                };
                if external_dispute_ref.is_empty() {
                    continue;
                }
                let attempt =
                    sqlx::query("SELECT rail_id, currency FROM payment_attempts WHERE id = $1")
                        .bind(attempt_id)
                        .fetch_optional(&self.config.pool)
                        .await
                        .map_err(db_error)?;
                let Some(attempt) = attempt else { continue };
                let rail_id: Uuid = attempt.try_get("rail_id").map_err(row_error)?;
                let attempt_currency: Option<String> = attempt.try_get("currency").unwrap_or(None);
                let amount: Decimal = item.try_get("statement_amount").map_err(row_error)?;
                let amount = amount.abs().round_dp_with_strategy(
                    4,
                    rust_decimal::RoundingStrategy::MidpointAwayFromZero,
                );
                if amount <= Decimal::ZERO {
                    continue;
                }
                let currency = item
                    .try_get::<Option<String>, _>("currency")
                    .unwrap_or(None)
                    .or(attempt_currency)
                    .or_else(|| source_currency.clone());
                let Some(currency) = currency else { continue };
                let reference_id = format!("{gateway_id}:{external_dispute_ref}");
                let payload = json!({
                    "kind": "DISPUTE_INTAKE",
                    "attemptId": attempt_id,
                    "gatewayId": gateway_id,
                    "railId": rail_id,
                    "externalDisputeRef": external_dispute_ref,
                    "source": "STATEMENT",
                    "reasonCode": "STATEMENT_CHARGEBACK",
                    "amount": money_text(amount),
                    "currency": currency,
                    "actorUserId": null,
                    "actorRole": null,
                });
                // A concurrent follow-up (a retried job, a second node or the statement event)
                // must not enqueue two intake jobs for the same external dispute reference.
                let mut tx = self.config.pool.begin().await.map_err(db_error)?;
                sqlx::query(
                    "SELECT 1 FROM (SELECT pg_advisory_xact_lock(hashtextextended($1, 0))) AS l",
                )
                .bind(format!("recon-dispute:{reference_id}"))
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
                let live = sqlx::query(
                    "SELECT id FROM background_jobs
                      WHERE job_type::text = 'ADJUSTMENT_EXECUTION' AND reference_type = 'DISPUTE'
                        AND reference_id = $1 AND state IN ('QUEUED', 'RUNNING') LIMIT 1",
                )
                .bind(&reference_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
                let existing = sqlx::query(
                    "SELECT id FROM disputes WHERE gateway_id = $1 AND external_dispute_ref = $2 LIMIT 1",
                )
                .bind(gateway_id)
                .bind(&external_dispute_ref)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
                if live.is_some() || existing.is_some() {
                    tx.rollback().await.map_err(db_error)?;
                    continue;
                }
                sqlx::query(
                    "INSERT INTO background_jobs (
                        id, created_at, updated_at, job_type, reference_type, reference_id,
                        payload_json, state, attempts, max_attempts, available_at
                     ) VALUES ($1, now(), now(), 'ADJUSTMENT_EXECUTION'::\"BackgroundJobType\",
                               'DISPUTE', $2, $3::jsonb, 'QUEUED', 0, 5, now())",
                )
                .bind(Uuid::now_v7())
                .bind(&reference_id)
                .bind(&payload)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
                tx.commit().await.map_err(db_error)?;
                disputes_queued += 1;
            }
        }

        // A statement line that proves an UNKNOWN attempt was settled is attached as evidence.
        for item in &items {
            let result: String = item.try_get("result").map_err(row_error)?;
            if result != RECON_MATCHED && result != RECON_AMOUNT_MISMATCH {
                continue;
            }
            let row_type: Option<String> = item.try_get("row_type").unwrap_or(None);
            if row_type
                .map(|value| value.to_uppercase() != ROW_SETTLEMENT)
                .unwrap_or(true)
            {
                continue;
            }
            let attempt_id: Option<Uuid> = item.try_get("attempt_id").unwrap_or(None);
            let Some(attempt_id) = attempt_id else {
                continue;
            };
            let status: Option<String> =
                sqlx::query_scalar("SELECT status::text FROM payment_attempts WHERE id = $1")
                    .bind(attempt_id)
                    .fetch_optional(&self.config.pool)
                    .await
                    .map_err(db_error)?;
            if status.as_deref() != Some("UNKNOWN") {
                continue;
            }
            let amount: Decimal = item.try_get("statement_amount").map_err(row_error)?;
            let provider_reference: String = item.try_get("provider_reference").unwrap_or_default();
            let note = if result == RECON_AMOUNT_MISMATCH {
                ", amount differs from ours"
            } else {
                ""
            };
            let evidence = format!(
                "[STATEMENT EVIDENCE run {run_id}] the statement lists this payment ({} , provider reference '{provider_reference}'{note}). It was settled at the provider: finalise the attempt.",
                money_text(amount)
            );
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            let opened = raise_keyed_case(
                &mut tx,
                &KeyedCaseInput {
                    kind: CaseKind::Unknown,
                    priority: MonitorPriority::P1,
                    subject_key: &format!("attempt.unknown:{attempt_id}"),
                    attempt_id: Some(attempt_id),
                    reconciliation_item_id: None,
                    notes: &evidence,
                    sla_hours: 24,
                    now,
                    dedupe_on_attempt: true,
                    title: None,
                },
            )
            .await?;
            if !opened.created {
                if let Some(case_id) = opened.id {
                    let current: Option<String> = sqlx::query_scalar(
                        "SELECT resolution_notes FROM operator_cases WHERE id = $1",
                    )
                    .bind(case_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(db_error)?;
                    let notes = current.unwrap_or_default();
                    if !notes.contains(&format!("[STATEMENT EVIDENCE run {run_id}]")) {
                        let merged: String = format!("{notes}\n{evidence}")
                            .trim()
                            .chars()
                            .take(8000)
                            .collect();
                        sqlx::query(
                            "UPDATE operator_cases SET resolution_notes = $2, updated_at = $3 WHERE id = $1",
                        )
                        .bind(case_id)
                        .bind(&merged)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(db_error)?;
                    }
                }
            }
            tx.commit().await.map_err(db_error)?;
            unknown_evidence += 1;
        }

        if cases + disputes_queued + unknown_evidence + overflow > 0 {
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "RECONCILIATION_FOLLOW_UP",
                    "RECONCILIATION_RUN",
                    &run_id.to_string(),
                    json!({}),
                    json!({
                        "cases": cases,
                        "overflow": overflow,
                        "disputesQueued": disputes_queued,
                        "unknownEvidence": unknown_evidence,
                        "exceptions": exception_count,
                    }),
                ),
            )
            .await?;
            tx.commit().await.map_err(db_error)?;
            info!(
                run_id = %run_id,
                cases,
                overflow,
                disputes_queued,
                unknown_evidence,
                "reconciliation follow-up"
            );
        }
        Ok(())
    }
}

// ------------------------------------------------------------------------------------------------
// REFUND_INQUIRY (AUTO-20)
// ------------------------------------------------------------------------------------------------

/// The handler of a `REFUND_INQUIRY` job: one gateway inquiry per job.
pub struct RefundInquiryJobHandler {
    config: RefundInquiryHandlerConfig,
}

/// The refund inquiry configuration.
#[derive(Clone)]
pub struct RefundInquiryHandlerConfig {
    pub pool: PgPool,
    pub inquiry: Option<Arc<dyn RefundInquiryPort>>,
    pub resolution: Option<Arc<dyn RefundResolutionPort>>,
    pub backoff_seconds: Vec<i64>,
    pub window_seconds: i64,
    pub case_sla_hours: i64,
    pub job_max_attempts: i32,
    /// Dry run: a definitive answer is audited and handed to an operator case instead.
    pub dry_run: bool,
}

impl RefundInquiryHandlerConfig {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            inquiry: None,
            resolution: None,
            backoff_seconds: DEFAULT_REFUND_INQUIRY_BACKOFF_SECONDS.to_vec(),
            window_seconds: DEFAULT_REFUND_INQUIRY_WINDOW_SECONDS,
            case_sla_hours: DEFAULT_REFUND_INQUIRY_CASE_SLA_HOURS,
            job_max_attempts: DEFAULT_REFUND_INQUIRY_JOB_MAX_ATTEMPTS,
            dry_run: true,
        }
    }
}

impl RefundInquiryJobHandler {
    #[must_use]
    pub fn new(config: RefundInquiryHandlerConfig) -> Self {
        Self { config }
    }
}

/// The parsed payload of a `REFUND_INQUIRY` job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefundInquiryJobPayload {
    pub adjustment_id: Uuid,
    pub attempt_id: Uuid,
    pub check: i64,
    pub window_started_at: DateTime<Utc>,
}

/// `parseRefundInquiryPayload`.
pub fn parse_refund_inquiry_payload(
    job: &BackgroundJobRow,
) -> Result<RefundInquiryJobPayload, WorkerError> {
    let payload = match &job.payload_json {
        Value::Object(object) => object.clone(),
        _ => Map::new(),
    };
    let text = |key: &str| -> Option<String> {
        payload
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|value| !value.is_empty())
    };
    let adjustment_id = text("adjustmentId")
        .or_else(|| Some(job.reference_id.clone()))
        .and_then(|value| Uuid::parse_str(&value).ok())
        .ok_or_else(invalid_payload)?;
    let attempt_id = text("attemptId")
        .and_then(|value| Uuid::parse_str(&value).ok())
        .ok_or_else(invalid_payload)?;
    let check = payload
        .get("check")
        .and_then(Value::as_i64)
        .filter(|check| *check >= 0)
        .ok_or_else(invalid_payload)?;
    let window_started_at = text("windowStartedAt")
        .and_then(|value| DateTime::parse_from_rfc3339(&value).ok())
        .map(|value| value.with_timezone(&Utc))
        .ok_or_else(invalid_payload)?;
    Ok(RefundInquiryJobPayload {
        adjustment_id,
        attempt_id,
        check,
        window_started_at,
    })
}

fn invalid_payload() -> WorkerError {
    WorkerError::Failed(
        "BACKGROUND_JOB_PAYLOAD_INVALID: The refund inquiry job payload is invalid".to_owned(),
    )
}

#[async_trait]
impl BackgroundJobHandler for RefundInquiryJobHandler {
    async fn handle(&self, job: &BackgroundJobRow) -> Result<(), WorkerError> {
        let payload = parse_refund_inquiry_payload(job)?;
        let adjustment = sqlx::query(
            "SELECT id, type::text AS type, state::text AS state, source_attempt_id, amount::text AS amount
               FROM adjustments WHERE id = $1",
        )
        .bind(payload.adjustment_id)
        .fetch_optional(&self.config.pool)
        .await
        .map_err(db_error)?;
        let Some(adjustment) = adjustment else {
            return Ok(());
        };
        let adjustment_type: String = adjustment.try_get("type").map_err(row_error)?;
        let state: String = adjustment.try_get("state").map_err(row_error)?;
        if adjustment_type != "REFUND" || state != "EXECUTING" {
            // Settled elsewhere or never a refund.
            info!(adjustment_id = %payload.adjustment_id, state = %state, "nothing to inquire");
            return Ok(());
        }
        let source_attempt_id: Option<Uuid> =
            adjustment.try_get("source_attempt_id").unwrap_or(None);
        let attempt_id = source_attempt_id.unwrap_or(payload.attempt_id);
        let amount: String = adjustment.try_get("amount").map_err(row_error)?;
        let now = now_utc();
        let window_ends_at = payload.window_started_at
            + chrono::Duration::seconds(self.config.window_seconds.max(1));
        if as_utc(now) >= window_ends_at {
            self.open_case(
                payload.adjustment_id,
                attempt_id,
                now,
                &format!(
                    "the gateway gave no definitive answer within the {} h inquiry window ({} checks)",
                    self.config.window_seconds / 3_600,
                    payload.check
                ),
            )
            .await?;
            return Ok(());
        }
        let Some(inquiry) = &self.config.inquiry else {
            return Err(WorkerError::Failed(
                "REFUND_INQUIRY_NOT_CONFIGURED: no refund inquiry port is registered".to_owned(),
            ));
        };
        let outcome = inquiry
            .inquire(&RefundInquiryInput {
                adjustment_id: payload.adjustment_id,
                attempt_id,
                amount,
                check: payload.check,
            })
            .await
            .unwrap_or_else(|error| RefundInquiryOutcome {
                status: "UNKNOWN".to_owned(),
                definitive: false,
                supported: None,
                ownership_mode: None,
                detail: Some(error.to_string()),
            });
        if outcome.supported == Some(false) {
            self.open_case(
                payload.adjustment_id,
                attempt_id,
                now,
                outcome
                    .detail
                    .as_deref()
                    .unwrap_or("the rail offers no refund inquiry"),
            )
            .await?;
            return Ok(());
        }
        if self.config.dry_run && outcome.definitive {
            let would_do = match outcome.status.as_str() {
                "SUCCEEDED" => "FINALIZE",
                "FAILED" => "FAIL",
                _ => "",
            };
            if !would_do.is_empty() {
                let mut tx = self.config.pool.begin().await.map_err(db_error)?;
                write_system_audit(
                    &mut tx,
                    &SystemAudit::new(
                        "REFUND_INQUIRY_DRY_RUN",
                        "ADJUSTMENT",
                        &payload.adjustment_id.to_string(),
                        json!({ "state": "EXECUTING" }),
                        json!({
                            "state": "EXECUTING",
                            "wouldDo": would_do,
                            "gatewayStatus": outcome.status,
                            "detail": outcome.detail,
                            "check": payload.check,
                        }),
                    ),
                )
                .await?;
                tx.commit().await.map_err(db_error)?;
                self.open_case(
                    payload.adjustment_id,
                    attempt_id,
                    now,
                    &format!(
                        "dry run: the gateway answered {}; the automation would {} the refund",
                        outcome.status,
                        if would_do == "FINALIZE" {
                            "book"
                        } else {
                            "reject"
                        }
                    ),
                )
                .await?;
                return Ok(());
            }
        }
        if outcome.definitive && outcome.status == "SUCCEEDED" {
            let Some(resolution) = &self.config.resolution else {
                return Err(WorkerError::Failed(
                    "REFUND_INQUIRY_NOT_CONFIGURED: no refund resolution port is registered"
                        .to_owned(),
                ));
            };
            let status = resolution
                .finalize(payload.adjustment_id, outcome.ownership_mode.as_deref())
                .await?;
            info!(adjustment_id = %payload.adjustment_id, status = %status, "refund confirmed and booked");
            return Ok(());
        }
        if outcome.definitive && outcome.status == "FAILED" {
            let Some(resolution) = &self.config.resolution else {
                return Err(WorkerError::Failed(
                    "REFUND_INQUIRY_NOT_CONFIGURED: no refund resolution port is registered"
                        .to_owned(),
                ));
            };
            let reason = outcome
                .detail
                .as_deref()
                .unwrap_or("The gateway confirmed that the refund was not performed");
            let status = resolution.fail(payload.adjustment_id, reason).await?;
            info!(adjustment_id = %payload.adjustment_id, status = %status, "refund confirmed as not performed");
            return Ok(());
        }
        let backoff = if self.config.backoff_seconds.is_empty() {
            DEFAULT_REFUND_INQUIRY_BACKOFF_SECONDS.to_vec()
        } else {
            self.config.backoff_seconds.clone()
        };
        let index = usize::try_from(payload.check)
            .unwrap_or(0)
            .min(backoff.len().saturating_sub(1));
        let delay_seconds = backoff.get(index).copied().unwrap_or(60).max(1);
        let next_at = (as_utc(now) + chrono::Duration::seconds(delay_seconds)).min(window_ends_at);
        self.enqueue_follow_up(&payload, next_at).await?;
        info!(
            adjustment_id = %payload.adjustment_id,
            check = payload.check + 1,
            next_at = %next_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "refund still unresolved, next check scheduled"
        );
        Ok(())
    }
}

impl RefundInquiryJobHandler {
    async fn enqueue_follow_up(
        &self,
        payload: &RefundInquiryJobPayload,
        available_at: DateTime<Utc>,
    ) -> Result<(), WorkerError> {
        let mut tx = self.config.pool.begin().await.map_err(db_error)?;
        // Serialise the chain of one adjustment.
        sqlx::query("SELECT 1 FROM (SELECT pg_advisory_xact_lock(hashtextextended($1, 0))) AS l")
            .bind(format!("refund-inquiry:{}", payload.adjustment_id))
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
        let existing = sqlx::query(
            "SELECT id FROM background_jobs
              WHERE job_type::text = 'REFUND_INQUIRY' AND reference_type = $1 AND reference_id = $2
                AND payload_json->>'windowStartedAt' = $3
                AND (payload_json->>'check')::int >= $4 LIMIT 1",
        )
        .bind(REFUND_INQUIRY_REFERENCE_TYPE)
        .bind(payload.adjustment_id.to_string())
        .bind(
            payload
                .window_started_at
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        )
        .bind(i32::try_from(payload.check + 1).unwrap_or(i32::MAX))
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        if existing.is_some() {
            tx.commit().await.map_err(db_error)?;
            return Ok(());
        }
        let payload_json = json!({
            "kind": "REFUND_INQUIRY",
            "adjustmentId": payload.adjustment_id,
            "attemptId": payload.attempt_id,
            "check": payload.check + 1,
            "windowStartedAt": payload.window_started_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        });
        sqlx::query(
            "INSERT INTO background_jobs (
                id, created_at, updated_at, job_type, reference_type, reference_id, payload_json,
                state, attempts, max_attempts, available_at
             ) VALUES ($1, now(), now(), 'REFUND_INQUIRY'::\"BackgroundJobType\", $2, $3, $4::jsonb,
                       'QUEUED', 0, $5, $6)",
        )
        .bind(Uuid::now_v7())
        .bind(REFUND_INQUIRY_REFERENCE_TYPE)
        .bind(payload.adjustment_id.to_string())
        .bind(&payload_json)
        .bind(self.config.job_max_attempts.max(1))
        .bind(available_at.naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(())
    }

    /// One keyed P1 case per adjustment, with its audit row in the same transaction.
    async fn open_case(
        &self,
        adjustment_id: Uuid,
        attempt_id: Uuid,
        now: NaiveDateTime,
        reason: &str,
    ) -> Result<(), WorkerError> {
        let mut tx = self.config.pool.begin().await.map_err(db_error)?;
        let notes = format!(
            "Refund adjustment {adjustment_id} is stuck in EXECUTING: {reason}. Confirm with the gateway or the statement whether the refund was paid, then book or reject it. It still counts against the refundable amount until then."
        );
        let opened = raise_keyed_case(
            &mut tx,
            &KeyedCaseInput {
                kind: CaseKind::ManualReview,
                priority: MonitorPriority::P1,
                subject_key: &format!("refund.inquiry:{adjustment_id}"),
                attempt_id: Some(attempt_id),
                reconciliation_item_id: None,
                notes: &notes,
                sla_hours: self.config.case_sla_hours.max(1),
                now,
                dedupe_on_attempt: false,
                title: None,
            },
        )
        .await?;
        if opened.created {
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "REFUND_INQUIRY_ESCALATED",
                    "ADJUSTMENT",
                    &adjustment_id.to_string(),
                    json!({ "state": "EXECUTING" }),
                    json!({
                        "state": "EXECUTING",
                        "operatorCaseId": opened.id,
                        "priority": "P1",
                        "slaHours": self.config.case_sla_hours,
                        "reason": reason,
                    }),
                ),
            )
            .await?;
        }
        tx.commit().await.map_err(db_error)?;
        Ok(())
    }
}

// ------------------------------------------------------------------------------------------------
// ADJUSTMENT_EXECUTION
// ------------------------------------------------------------------------------------------------

/// The handler of an `ADJUSTMENT_EXECUTION` job: delegates to the governance execution port.
#[derive(Clone)]
pub struct AdjustmentJobHandler {
    executor: Arc<dyn AdjustmentExecutor>,
}

impl AdjustmentJobHandler {
    #[must_use]
    pub fn new(executor: Arc<dyn AdjustmentExecutor>) -> Self {
        Self { executor }
    }
}

#[async_trait]
impl BackgroundJobHandler for AdjustmentJobHandler {
    async fn handle(&self, job: &BackgroundJobRow) -> Result<(), WorkerError> {
        let outcome = self.executor.execute(job).await?;
        info!(
            job_id = %job.id,
            status = %outcome.status,
            journal_entry_id = ?outcome.journal_entry_id,
            idempotent = outcome.idempotent,
            "adjustment execution finished"
        );
        Ok(())
    }
}

// ------------------------------------------------------------------------------------------------
// Row helpers
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct ItemContext {
    currency: Option<String>,
    gateway_id: Option<Uuid>,
    env: Option<String>,
    credential_set_id: Option<Uuid>,
}

#[derive(Debug, Clone)]
struct AttemptSnapshot {
    id: Uuid,
    reference: String,
    provider_reference: Option<String>,
    settled_amount: Option<Decimal>,
    total_charged_amount: Option<Decimal>,
    requested_amount: Decimal,
    gateway_fee_amount: Option<Decimal>,
    currency: Option<String>,
    env: Option<String>,
    credential_set_id: Option<Uuid>,
    status: String,
    settlement_target: Option<String>,
    fee_bearer: Option<String>,
    gateway_kind: Option<String>,
    cost_model: Option<Value>,
}

impl AttemptSnapshot {
    fn settlement_sweepable(&self) -> bool {
        attempt_settlement_sweepable(
            Some(self.status.as_str()),
            self.settlement_target.as_deref(),
            self.fee_bearer.as_deref(),
            self.gateway_kind.as_deref(),
            self.cost_model.as_ref(),
        )
    }
}

/// The statement's matching scope: the source gateway, environment and currency.
#[derive(Debug, Clone, Copy)]
struct MatchScope<'a> {
    gateway_id: Uuid,
    env: Option<&'a str>,
    currency: Option<&'a str>,
}

#[derive(Debug, Clone)]
enum AttemptMatch {
    None,
    One(Box<AttemptSnapshot>),
    /// More than one local attempt matched under the gateway/env/currency scope.
    Ambiguous(usize),
}

async fn resolve_attempt(
    conn: &mut PgConnection,
    row: &StatementRow,
    scope: &MatchScope<'_>,
) -> Result<AttemptMatch, WorkerError> {
    if let Some(reference) = row.our_reference.as_deref() {
        match fetch_attempt(conn, scope, "pa.reference = $4", reference).await? {
            AttemptMatch::None => {}
            found => return Ok(found),
        }
    }
    if let Some(reference) = row.provider_reference.as_deref() {
        return fetch_attempt(conn, scope, "pa.provider_reference = $4", reference).await;
    }
    Ok(AttemptMatch::None)
}

/// Fetches at most two attempts inside the full posting context. A second row is reported as
/// ambiguous instead of silently picking one; the match is ordered deterministically.
async fn fetch_attempt(
    conn: &mut PgConnection,
    scope: &MatchScope<'_>,
    predicate: &str,
    value: &str,
) -> Result<AttemptMatch, WorkerError> {
    // audited: static fragments only (`predicate` is one of the two literals passed by
    // `resolve_attempt`; no caller input reaches the SQL text).
    let sql = format!(
        "SELECT pa.id, pa.reference, pa.provider_reference, pa.settled_amount,
                pa.total_charged_amount, pa.requested_amount, pa.gateway_fee_amount,
                pa.currency, pa.env::text AS env, pa.credential_set_id,
                pa.status::text AS status,
                pa.settlement_target::text AS settlement_target,
                pa.fee_bearer::text AS fee_bearer,
                g.kind::text AS gateway_kind,
                rr.cost_model
           FROM payment_attempts pa
           JOIN rail_routes rr ON rr.id = pa.route_id
           LEFT JOIN gateway_versions gv ON gv.id = pa.gateway_version_id
           LEFT JOIN gateways g ON g.id = gv.gateway_id
          WHERE rr.gateway_id = $1
            AND ($2::text IS NULL OR pa.env::text = $2)
            AND ($3::text IS NULL OR trim(pa.currency) = $3)
            AND {predicate}
          ORDER BY pa.created_at ASC, pa.id ASC
          LIMIT 2"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(scope.gateway_id)
        .bind(scope.env)
        .bind(scope.currency)
        .bind(value)
        .fetch_all(&mut *conn)
        .await
        .map_err(db_error)?;
    if rows.len() > 1 {
        return Ok(AttemptMatch::Ambiguous(rows.len()));
    }
    let Some(row) = rows.into_iter().next() else {
        return Ok(AttemptMatch::None);
    };
    Ok(AttemptMatch::One(Box::new(AttemptSnapshot {
        id: row.try_get("id").map_err(row_error)?,
        reference: row.try_get("reference").map_err(row_error)?,
        provider_reference: row.try_get("provider_reference").unwrap_or(None),
        settled_amount: row.try_get("settled_amount").unwrap_or(None),
        total_charged_amount: row.try_get("total_charged_amount").unwrap_or(None),
        requested_amount: row.try_get("requested_amount").map_err(row_error)?,
        gateway_fee_amount: row.try_get("gateway_fee_amount").unwrap_or(None),
        currency: row.try_get("currency").unwrap_or(None),
        env: row.try_get("env").unwrap_or(None),
        credential_set_id: row.try_get("credential_set_id").unwrap_or(None),
        status: row.try_get("status").unwrap_or_default(),
        settlement_target: row.try_get("settlement_target").unwrap_or(None),
        fee_bearer: row.try_get("fee_bearer").unwrap_or(None),
        gateway_kind: row.try_get("gateway_kind").unwrap_or(None),
        cost_model: row.try_get("cost_model").unwrap_or(None),
    })))
}

#[allow(clippy::too_many_arguments)]
async fn insert_item(
    conn: &mut PgConnection,
    run_id: Uuid,
    attempt_id: Option<Uuid>,
    row: &StatementRow,
    result: &str,
    context: ItemContext,
    our_reference: String,
    provider_reference: String,
) -> Result<Uuid, WorkerError> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO reconciliation_items (
            id, created_at, updated_at, run_id, attempt_id, our_reference, provider_reference,
            batch_reference, statement_amount, statement_fee, result, row_type, currency,
            gateway_id, env, credential_set_id
         ) VALUES ($1, now(), now(), $2, $3, $4, $5, $6, $7, $8, $9::\"ReconciliationResult\",
                   $10, $11, $12, $13, $14)",
    )
    .bind(id)
    .bind(run_id)
    .bind(attempt_id)
    .bind(our_reference)
    .bind(provider_reference)
    .bind(row.batch_reference.as_deref())
    .bind(
        row.amount
            .round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero),
    )
    .bind(
        row.fee
            .round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero),
    )
    .bind(result)
    .bind(&row.row_type)
    .bind(context.currency.as_deref())
    .bind(context.gateway_id)
    .bind(context.env.as_deref())
    .bind(context.credential_set_id)
    .execute(&mut *conn)
    .await
    .map_err(db_error)?;
    Ok(id)
}

#[derive(Debug, Clone)]
struct SettlementCandidate {
    id: Uuid,
    attempt_id: Option<Uuid>,
    result: String,
    statement_amount: Decimal,
    statement_fee: Decimal,
    batch_reference: Option<String>,
    currency: Option<String>,
    gateway_id: Option<Uuid>,
    env: Option<String>,
    credential_set_id: Option<Uuid>,
    our_reference: String,
    provider_reference: String,
}

/// `Decimal#toFixed(4)`.
#[must_use]
pub fn money_text(value: Decimal) -> String {
    format!(
        "{:.4}",
        value.round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero)
    )
}

fn as_utc(value: NaiveDateTime) -> DateTime<Utc> {
    DateTime::<Utc>::from_naive_utc_and_offset(value, Utc)
}

fn db_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("background job: {error}"))
}

fn row_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("background job row: {error}"))
}

/// The UTC timestamp of a millisecond epoch (helper for callers that keep instants as integers).
#[must_use]
pub fn from_epoch_millis(millis: i64) -> Option<DateTime<Utc>> {
    Utc.timestamp_millis_opt(millis).single()
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;

    #[test]
    fn the_backoff_doubles_and_caps() {
        assert_eq!(backoff_delay_ms(1, 30_000, 1_800_000), 30_000);
        assert_eq!(backoff_delay_ms(2, 30_000, 1_800_000), 60_000);
        assert_eq!(backoff_delay_ms(5, 30_000, 1_800_000), 480_000);
        assert_eq!(backoff_delay_ms(10, 30_000, 1_800_000), 1_800_000);
        assert_eq!(backoff_delay_ms(0, 30_000, 1_800_000), 30_000);
    }

    #[tokio::test]
    async fn the_job_worker_defaults_match_the_class() {
        let pool = sqlx::PgPool::connect_lazy("postgres://user@127.0.0.1/db").expect("lazy pool");
        let config = BackgroundJobConfig::new(pool);
        assert_eq!(config.interval_ms, 2_000);
        assert_eq!(config.batch_size, 10);
        assert_eq!(config.lease_seconds, 300);
        assert_eq!(config.base_backoff_ms, 30_000);
        assert_eq!(config.max_backoff_ms, 1_800_000);
        assert_eq!(config.default_max_attempts, 5);
    }

    #[test]
    fn csv_rows_follow_rfc_4180() {
        let rows = parse_csv_rows("a,b\n1,\"x,y\"\n\"q\"\"q\",2\n\n", ',');
        assert_eq!(
            rows,
            vec![
                vec!["a".to_owned(), "b".to_owned()],
                vec!["1".to_owned(), "x,y".to_owned()],
                vec!["q\"q".to_owned(), "2".to_owned()],
            ]
        );
        assert!(parse_csv_rows("\n\r\n", ',').is_empty());
        assert_eq!(
            parse_csv_rows("a;b", ';'),
            vec![vec!["a".to_owned(), "b".to_owned()]]
        );
    }

    #[test]
    fn csv_parsing_handles_a_header_and_a_headerless_file() {
        let config = StatementParserConfig {
            columns_map: StatementColumnMap {
                our_reference: Some("ref".to_owned()),
                amount: Some("amount".to_owned()),
                ..StatementColumnMap::default()
            },
            ..StatementParserConfig::default()
        };
        let rows = parse_statement_rows(&config, b"ref,amount\nPL-1,10.0000\n").expect("csv");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("ref").and_then(Value::as_str), Some("PL-1"));

        let headerless = StatementParserConfig {
            header_row: false,
            columns_map: StatementColumnMap {
                our_reference: Some("ref".to_owned()),
                amount: Some("amount".to_owned()),
                ..StatementColumnMap::default()
            },
            ..StatementParserConfig::default()
        };
        let rows = parse_statement_rows(&headerless, b"PL-2,20\n").expect("csv");
        assert_eq!(rows[0].get("amount").and_then(Value::as_str), Some("20"));
    }

    #[test]
    fn json_rows_accept_an_array_and_a_wrapper() {
        let config = StatementParserConfig {
            format: StatementFormat::Json,
            ..StatementParserConfig::default()
        };
        let rows = parse_statement_rows(&config, br#"[{"a":1},{"b":2},3]"#).expect("json");
        assert_eq!(rows.len(), 2);
        let wrapped = parse_statement_rows(&config, br#"{"records":[{"a":1}]}"#).expect("json");
        assert_eq!(wrapped.len(), 1);
        let wrapped = parse_statement_rows(&config, br#"{"rows":[{"a":1}]}"#).expect("json");
        assert_eq!(wrapped.len(), 1);
        assert!(parse_statement_rows(&config, b"not-json")
            .expect_err("invalid")
            .starts_with("STATEMENT_PARSE_FAILED"));
        assert!(parse_statement_rows(&config, br#"{"other":1}"#)
            .expect_err("no list")
            .starts_with("STATEMENT_PARSE_FAILED"));
    }

    #[test]
    fn xlsx_without_a_parser_is_the_documented_400() {
        let config = StatementParserConfig {
            format: StatementFormat::Xlsx,
            ..StatementParserConfig::default()
        };
        let error = parse_statement_rows(&config, b"PK").expect_err("xlsx");
        assert!(error.starts_with(XLSX_PARSER_UNAVAILABLE), "{error}");
    }

    #[test]
    fn the_row_type_detection_matches_the_typescript() {
        assert_eq!(detect_row_type(Some("CHargeback")), ROW_CHARGEBACK);
        assert_eq!(detect_row_type(Some("DEBIT")), ROW_CHARGEBACK);
        assert_eq!(detect_row_type(Some("refund")), ROW_REVERSAL);
        assert_eq!(detect_row_type(Some("fees")), ROW_FEE);
        assert_eq!(detect_row_type(Some("credit settlement")), ROW_SETTLEMENT);
        assert_eq!(detect_row_type(Some("payment")), ROW_SETTLEMENT);
        assert_eq!(detect_row_type(None), ROW_UNKNOWN);
    }

    #[test]
    fn dates_follow_the_format_and_the_iso_default() {
        assert_eq!(
            parse_statement_date("2026-11-28", None),
            NaiveDate::from_ymd_opt(2026, 11, 28).and_then(|date| date.and_hms_opt(0, 0, 0))
        );
        assert_eq!(
            parse_statement_date("28/11/2026", None),
            NaiveDate::from_ymd_opt(2026, 11, 28).and_then(|date| date.and_hms_opt(0, 0, 0))
        );
        assert_eq!(
            parse_statement_date("2026-11-28T10:30:00Z", None),
            NaiveDate::from_ymd_opt(2026, 11, 28).and_then(|date| date.and_hms_opt(10, 30, 0))
        );
        assert_eq!(
            parse_statement_date("28/11/2026 10:30:00", Some("DD/MM/YYYY HH:mm:ss")),
            NaiveDate::from_ymd_opt(2026, 11, 28).and_then(|date| date.and_hms_opt(10, 30, 0))
        );
        assert_eq!(
            parse_statement_date("28/11/2026", Some("DD/MM/YYYY")),
            NaiveDate::from_ymd_opt(2026, 11, 28).and_then(|date| date.and_hms_opt(0, 0, 0))
        );
        assert_eq!(parse_statement_date("", None), None);
        assert_eq!(parse_statement_date("nope", None), None);
        assert_eq!(
            parse_statement_date("2026-11-28", Some("YYYY-MM-DD")),
            NaiveDate::from_ymd_opt(2026, 11, 28).and_then(|date| date.and_hms_opt(0, 0, 0))
        );
    }

    #[test]
    fn money_is_four_decimal_places_and_never_a_float() {
        assert_eq!(
            parse_money("10.12345").expect("money"),
            Decimal::new(101235, 4)
        );
        assert_eq!(
            parse_money("1,234.5").expect("money"),
            Decimal::new(12345000, 4)
        );
        assert_eq!(
            parse_money("1.234,56").expect("money"),
            Decimal::new(12345600, 4)
        );
        assert_eq!(
            parse_money("1.234.567,89").expect("money"),
            Decimal::new(12345678900, 4)
        );
        assert_eq!(
            parse_money("1,000,000").expect("money"),
            Decimal::new(10000000000, 4)
        );
        assert_eq!(
            parse_money("1234,50").expect("money"),
            Decimal::new(12345000, 4)
        );
        assert_eq!(
            parse_money("0,125").expect("zero-leading decimal comma"),
            Decimal::new(1250, 4)
        );
        assert_eq!(
            parse_money("-1.234,56").expect("money"),
            Decimal::new(-12345600, 4)
        );
        assert_eq!(
            parse_money("-1,234.50").expect("money"),
            Decimal::new(-12345000, 4)
        );
        assert_eq!(parse_money("-0.00").expect("zero"), Decimal::ZERO);
        assert_eq!(parse_money("").expect("empty fee"), Decimal::ZERO);
        assert_eq!(money_text(Decimal::new(1234, 4)), "0.1234");
        assert_eq!(money_text(Decimal::new(-12345, 4)), "-1.2345");
        for bad in [
            "12abc", "1.2.3", "abc", "1,", "-", ",5", "1,250", "12,345", "-1,250", "1,00,000",
            "1.2.3,45", "1,2,3.45",
        ] {
            assert!(parse_money(bad).is_err(), "{bad:?} must be a parse error");
        }
    }

    #[test]
    fn dedupe_key_namespaces_row_type_and_batch_rows() {
        let occurred =
            NaiveDate::from_ymd_opt(2026, 12, 1).and_then(|date| date.and_hms_opt(10, 0, 0));
        let settlement = StatementRow {
            our_reference: Some("PAY-1001".to_owned()),
            provider_reference: None,
            batch_reference: None,
            amount: Decimal::new(1000000, 4),
            fee: Decimal::ZERO,
            currency: Some("LYD".to_owned()),
            occurred_at: occurred,
            row_type: ROW_SETTLEMENT.to_owned(),
        };
        let chargeback = StatementRow {
            row_type: ROW_CHARGEBACK.to_owned(),
            ..settlement.clone()
        };
        assert_ne!(
            statement_row_dedupe_key(&settlement),
            statement_row_dedupe_key(&chargeback)
        );

        let batch_a = StatementRow {
            our_reference: None,
            provider_reference: None,
            batch_reference: Some("BATCH-1".to_owned()),
            amount: Decimal::new(100000, 4),
            ..settlement.clone()
        };
        let batch_b = StatementRow {
            amount: Decimal::new(200000, 4),
            ..batch_a.clone()
        };
        assert_ne!(
            statement_row_dedupe_key(&batch_a),
            statement_row_dedupe_key(&batch_b)
        );
        assert_eq!(
            statement_row_dedupe_key(&batch_a),
            statement_row_dedupe_key(&batch_a.clone())
        );
        assert!(is_settlement_row_type("SETTLEMENT"));
        assert!(is_settlement_row_type(" settlement "));
        assert!(!is_settlement_row_type("REVERSAL"));
        assert!(!is_settlement_row_type("CHARGEBACK"));
        assert!(!is_settlement_row_type("FEE"));
        assert!(!is_settlement_row_type("UNKNOWN"));
    }

    #[test]
    fn the_parser_config_reads_both_key_styles() {
        let raw = json!({
            "format": "json",
            "columnsMap": { "ourReference": "ref", "occurredAt": "when" },
            "headerRow": false,
            "supportsBatchNet": true,
            "currency": "lyd",
        });
        let config = statement_parser_config(&raw, true);
        assert_eq!(config.format, StatementFormat::Json);
        assert_eq!(config.columns_map.our_reference.as_deref(), Some("ref"));
        assert_eq!(config.columns_map.occurred_at.as_deref(), Some("when"));
        assert!(!config.header_row);
        assert!(config.supports_batch_net);
        assert_eq!(config.currency.as_deref(), Some("LYD"));
        assert!(config.xlsx_parser_available);

        let snake = json!({
            "format": "CSV",
            "columns_map": { "our_reference": "r" },
            "header_row": false,
            "supports_batch_net": true,
            "delimiter": ";"
        });
        let config = statement_parser_config(&snake, false);
        assert_eq!(config.columns_map.our_reference.as_deref(), Some("r"));
        assert_eq!(config.delimiter, ';');
        assert!(!config.header_row);
        assert!(config.supports_batch_net);
        assert_eq!(
            statement_parser_config(&Value::Null, false),
            StatementParserConfig {
                xlsx_parser_available: false,
                ..StatementParserConfig::default()
            }
        );
    }

    #[test]
    fn a_normalized_row_reads_the_logical_columns() {
        let config = StatementParserConfig {
            columns_map: StatementColumnMap {
                our_reference: Some("ref".to_owned()),
                amount: Some("amt".to_owned()),
                fee: Some("fee".to_owned()),
                row_type: Some("kind".to_owned()),
                ..StatementColumnMap::default()
            },
            currency: Some("LYD".to_owned()),
            ..StatementParserConfig::default()
        };
        let mut row = Map::new();
        row.insert("ref".to_owned(), Value::String("PL-1".to_owned()));
        row.insert("amt".to_owned(), Value::String("100.5000".to_owned()));
        row.insert("fee".to_owned(), Value::String("1.25".to_owned()));
        row.insert("kind".to_owned(), Value::String("chargeback".to_owned()));
        let normalized = normalize_row(&row, &config).expect("normalized");
        assert_eq!(normalized.our_reference.as_deref(), Some("PL-1"));
        assert_eq!(normalized.amount, Decimal::new(1005000, 4));
        assert_eq!(normalized.fee, Decimal::new(12500, 4));
        assert_eq!(normalized.currency.as_deref(), Some("LYD"));
        assert_eq!(normalized.row_type, ROW_CHARGEBACK);
        assert!(normalized.occurred_at.is_none());

        // Malformed amounts, fees, currencies and dates are typed row errors, never zero/None.
        let mut bad = row.clone();
        bad.insert("amt".to_owned(), Value::String("12abc".to_owned()));
        assert!(normalize_row(&bad, &config)
            .unwrap_err()
            .contains("invalid monetary amount"));
        let mut bad = row.clone();
        bad.insert("fee".to_owned(), Value::String("1.2.3".to_owned()));
        assert!(normalize_row(&bad, &config).is_err());
        let mut bad = row.clone();
        bad.insert("ref".to_owned(), Value::String("PL-1".to_owned()));
        bad.insert("when".to_owned(), Value::String("not-a-date".to_owned()));
        let mut config_with_date = config.clone();
        config_with_date.columns_map.occurred_at = Some("when".to_owned());
        let error = normalize_row(&bad, &config_with_date).unwrap_err();
        assert!(error.contains("occurredAt"), "{error}");
        let mut bad = row.clone();
        bad.insert("amount".to_owned(), Value::String("".to_owned()));
        let mut config_missing = config.clone();
        config_missing.columns_map.amount = Some("missing".to_owned());
        assert!(normalize_row(&bad, &config_missing)
            .unwrap_err()
            .contains("amount is required"));
    }

    #[test]
    fn handlers_register_by_job_type() {
        struct Noop;
        #[async_trait]
        impl BackgroundJobHandler for Noop {
            async fn handle(&self, _job: &BackgroundJobRow) -> Result<(), WorkerError> {
                Ok(())
            }
        }
        let handlers = BackgroundJobHandlers::new()
            .with_handler("RECONCILIATION_RUN", Arc::new(Noop))
            .with_handler("REFUND_INQUIRY", Arc::new(Noop));
        assert_eq!(
            handlers.job_types(),
            vec!["RECONCILIATION_RUN", "REFUND_INQUIRY"]
        );
        assert!(handlers.get("RECONCILIATION_RUN").is_some());
        assert!(handlers.get("ADJUSTMENT_EXECUTION").is_none());
        assert!(!handlers.is_empty());
    }

    #[test]
    fn a_refund_inquiry_payload_is_validated() {
        let job = BackgroundJobRow {
            id: Uuid::nil(),
            job_type: "REFUND_INQUIRY".to_owned(),
            reference_type: "ADJUSTMENT".to_owned(),
            reference_id: "018f0000-0000-7000-8000-000000000001".to_owned(),
            payload_json: json!({
                "kind": "REFUND_INQUIRY",
                "adjustmentId": "018f0000-0000-7000-8000-000000000001",
                "attemptId": "018f0000-0000-7000-8000-000000000002",
                "check": 2,
                "windowStartedAt": "2026-11-28T10:00:00.000Z",
            }),
            attempts: 0,
            max_attempts: 5,
        };
        let payload = parse_refund_inquiry_payload(&job).expect("payload");
        assert_eq!(payload.check, 2);
        assert_eq!(
            payload
                .window_started_at
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "2026-11-28T10:00:00.000Z"
        );

        let mut invalid = job.clone();
        invalid.payload_json = json!({ "check": -1 });
        assert!(parse_refund_inquiry_payload(&invalid).is_err());
    }

    #[tokio::test]
    async fn the_refund_inquiry_defaults_match_the_typescript() {
        let pool = sqlx::PgPool::connect_lazy("postgres://user@127.0.0.1/db").expect("lazy pool");
        let config = RefundInquiryHandlerConfig::new(pool);
        assert_eq!(config.backoff_seconds, vec![60, 300, 900, 1800, 3600]);
        assert_eq!(config.window_seconds, 86_400);
        assert_eq!(config.case_sla_hours, 24);
        assert_eq!(config.job_max_attempts, 5);
        assert!(config.dry_run);
    }

    #[test]
    fn epoch_helpers_are_total() {
        assert_eq!(from_epoch_millis(0).map(|value| value.timestamp()), Some(0));
        assert!(from_epoch_millis(i64::MAX).is_none());
    }
}
