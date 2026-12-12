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
        for job in jobs {
            self.run_job(job, now).await;
        }
        Ok(count)
    }

    async fn claim_due_jobs(
        &self,
        now: NaiveDateTime,
    ) -> Result<Vec<BackgroundJobRow>, WorkerError> {
        let mut tx = self.config.pool.begin().await.map_err(db_error)?;
        let rows = sqlx::query(
            "SELECT id, job_type::text AS job_type, reference_type, reference_id, payload_json,
                    attempts, max_attempts
               FROM background_jobs
              WHERE state = 'QUEUED' AND available_at <= $1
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
            sqlx::query(
                "UPDATE background_jobs
                    SET state = 'RUNNING', locked_at = $1, updated_at = $2
                  WHERE id = ANY($3::uuid[]) AND state = 'QUEUED'",
            )
            .bind(now)
            .bind(now)
            .bind(&ids)
            .execute(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("background job claim: {error}")))?;
        }
        tx.commit().await.map_err(db_error)?;
        Ok(jobs)
    }

    async fn recover_expired_leases(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let lease_expired_at = now - chrono::Duration::seconds(self.config.lease_seconds.max(1));
        let affected = sqlx::query(
            "UPDATE background_jobs
                SET state = 'QUEUED', locked_at = NULL, available_at = $1, updated_at = $2
              WHERE state = 'RUNNING' AND locked_at IS NOT NULL AND locked_at <= $3",
        )
        .bind(now)
        .bind(now)
        .bind(lease_expired_at)
        .execute(&self.config.pool)
        .await
        .map_err(db_error)?
        .rows_affected();
        Ok(affected)
    }

    async fn run_job(&self, job: BackgroundJobRow, now: NaiveDateTime) {
        let Some(handler) = self.handlers.get(&job.job_type) else {
            self.fail(
                &job,
                &format!(
                    "No handler is registered for the job type '{}'",
                    job.job_type
                ),
                now,
            )
            .await;
            return;
        };
        match handler.handle(&job).await {
            Ok(()) => self.succeed(&job, now).await,
            Err(error) => {
                self.fail(&job, &error.to_string(), now).await;
            }
        }
    }

    async fn succeed(&self, job: &BackgroundJobRow, now: NaiveDateTime) {
        let _ = sqlx::query(
            "UPDATE background_jobs
                SET state = 'SUCCEEDED', completed_at = $1, locked_at = NULL, updated_at = $2
              WHERE id = $3::uuid",
        )
        .bind(now)
        .bind(now)
        .bind(job.id)
        .execute(&self.config.pool)
        .await;
        info!(
            job_id = %job.id,
            job_type = %job.job_type,
            reference_id = %job.reference_id,
            "background job finished"
        );
    }

    async fn fail(&self, job: &BackgroundJobRow, reason: &str, now: NaiveDateTime) {
        let attempts = job.attempts.saturating_add(1);
        let max_attempts = if job.max_attempts > 0 {
            job.max_attempts
        } else {
            self.config.default_max_attempts.max(1)
        };
        let message: String = reason.chars().take(2_000).collect();
        if attempts >= max_attempts {
            let _ = sqlx::query(
                "UPDATE background_jobs
                    SET state = 'FAILED', attempts = $1, last_error = $2, completed_at = $3,
                        locked_at = NULL, updated_at = $4
                  WHERE id = $5::uuid",
            )
            .bind(attempts)
            .bind(&message)
            .bind(now)
            .bind(now)
            .bind(job.id)
            .execute(&self.config.pool)
            .await;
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
        let _ = sqlx::query(
            "UPDATE background_jobs
                SET state = 'QUEUED', attempts = $1, last_error = $2, available_at = $3,
                    locked_at = NULL, updated_at = $4
              WHERE id = $5::uuid",
        )
        .bind(attempts)
        .bind(&message)
        .bind(available_at)
        .bind(now)
        .bind(job.id)
        .execute(&self.config.pool)
        .await;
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
    async fn post_scenario(
        &self,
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

/// `parseCsvRows`: RFC 4180 quoting, `\r` ignored, empty rows dropped.
#[must_use]
pub fn parse_csv_rows(input: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut characters = input.chars().peekable();
    while let Some(character) = characters.next() {
        if in_quotes {
            if character == '"' {
                if characters.peek() == Some(&'"') {
                    field.push('"');
                    characters.next();
                    continue;
                }
                in_quotes = false;
                continue;
            }
            field.push(character);
            continue;
        }
        match character {
            '"' => in_quotes = true,
            character if character == delimiter => {
                current.push(std::mem::take(&mut field));
            }
            '\r' => {}
            '\n' => {
                current.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut current));
            }
            other => field.push(other),
        }
    }
    if !field.is_empty() || !current.is_empty() {
        current.push(field);
        rows.push(current);
    }
    rows.retain(|row| row.iter().any(|cell| !cell.trim().is_empty()));
    rows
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

/// `parseStatementDate`: the format when given, else the common ISO and day-first shapes.
#[must_use]
pub fn parse_statement_date(value: &str, date_format: Option<&str>) -> Option<NaiveDateTime> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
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
            return Some(parsed);
        }
        if let Ok(parsed) = NaiveDate::parse_from_str(trimmed, &chrono_format) {
            return parsed.and_hms_opt(0, 0, 0);
        }
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(parsed.naive_utc());
    }
    for format in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d",
        "%d/%m/%Y %H:%M:%S",
        "%d/%m/%Y",
    ] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(trimmed, format) {
            return Some(parsed);
        }
        if let Ok(parsed) = NaiveDate::parse_from_str(trimmed, format) {
            return parsed.and_hms_opt(0, 0, 0);
        }
    }
    None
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

fn parse_money(raw: &str) -> Decimal {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|character| character.is_ascii_digit() || "-.,".contains(*character))
        .collect();
    let normalised = if cleaned.contains(',') && !cleaned.contains('.') {
        cleaned.replace(',', ".")
    } else {
        cleaned.replace(',', "")
    };
    normalised
        .parse::<Decimal>()
        .map(|value| value.round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero))
        .unwrap_or(Decimal::ZERO)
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

/// `normalizeRow`.
#[must_use]
pub fn normalize_row(row: &Map<String, Value>, config: &StatementParserConfig) -> StatementRow {
    let amount = parse_money(&logical_cell(row, config, "amount"));
    let fee = parse_money(&logical_cell(row, config, "fee"));
    let currency = {
        let value = logical_cell(row, config, "currency").to_uppercase();
        if value.is_empty() {
            config.currency.clone()
        } else {
            Some(value)
        }
    };
    let occurred_at = {
        let value = logical_cell(row, config, "occurredAt");
        parse_statement_date(&value, config.date_format.as_deref())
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
    StatementRow {
        our_reference,
        provider_reference,
        batch_reference,
        amount,
        fee,
        currency,
        occurred_at,
        row_type: row_type.to_owned(),
    }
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
            .map(|row| normalize_row(row, &config))
            .collect();
        let now = now_utc();
        let window_start = window_start.unwrap_or(now - chrono::Duration::days(31));
        let window_end = window_end.unwrap_or(now);

        let mut tx = self.config.pool.begin().await.map_err(db_error)?;
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut matched = 0_i64;
        let mut amount_mismatch = 0_i64;
        let mut missing_at_gateway = 0_i64;
        let mut missing_locally = 0_i64;
        let mut duplicates = 0_i64;
        let mut fee_variances = 0_i64;

        for row in &normalized {
            let dedupe_key = row
                .our_reference
                .clone()
                .or_else(|| row.provider_reference.clone())
                .or_else(|| row.batch_reference.clone())
                .unwrap_or_else(|| {
                    format!(
                        "{}|{}",
                        money_text(row.amount),
                        row.occurred_at
                            .map(|value| {
                                DateTime::<Utc>::from_naive_utc_and_offset(value, Utc)
                                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                            })
                            .unwrap_or_default()
                    )
                });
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
            seen.insert(dedupe_key);

            let attempt = resolve_attempt(&mut tx, row).await?;
            let Some(attempt) = attempt else {
                missing_at_gateway += 1;
                insert_item(
                    &mut tx,
                    run_id,
                    None,
                    row,
                    RECON_MISSING_AT_GATEWAY,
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

            let accrued_fee = attempt.gateway_fee_amount.unwrap_or(Decimal::ZERO);
            let variance = row
                .fee
                .round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
                - accrued_fee.round_dp_with_strategy(
                    4,
                    rust_decimal::RoundingStrategy::MidpointAwayFromZero,
                );
            if variance != Decimal::ZERO {
                let Some(currency) = context.currency.clone() else {
                    warn!(run_id = %run_id, attempt_id = %attempt.id, "fee variance without currency context");
                    continue;
                };
                let posting = json!({
                    "amount": "0.0001",
                    "varianceAmount": money_text(variance),
                });
                self.config
                    .fee_variance_poster
                    .post_scenario(
                        "FEE_VARIANCE_TRUE_UP",
                        &format!("fee-variance:{}:{run_id}", attempt.id),
                        &posting,
                        &PostingContext {
                            gateway_id: gateway_id.to_string(),
                            env: context.env.clone(),
                            credential_set_id: context.credential_set_id.map(|id| id.to_string()),
                            currency,
                        },
                    )
                    .await?;
                fee_variances += 1;
            }
        }

        // Local attempts the statement does not list.
        let unmatched = sqlx::query(
            "SELECT pa.id, pa.reference, pa.provider_reference, pa.currency, pa.env::text AS env,
                    pa.credential_set_id
               FROM payment_attempts pa
               INNER JOIN rail_routes rr ON rr.id = pa.route_id
              WHERE rr.gateway_id = $1 AND pa.created_at >= $2 AND pa.created_at <= $3
                AND pa.status::text = ANY($4::text[])",
        )
        .bind(gateway_id)
        .bind(window_start)
        .bind(window_end)
        .bind(
            ["SUCCEEDED", "DISPUTED", "PARTIALLY_REFUNDED"]
                .map(str::to_owned)
                .to_vec(),
        )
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
            if seen.contains(&key) || seen.contains(&reference) {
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
        })
    }

    /// The T+N settlement sweep (`postSettlementSweeps`), grouped per full posting context.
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
            "SELECT id, attempt_id, result::text AS result, statement_amount, statement_fee, batch_reference,
                    currency, gateway_id, env::text AS env, credential_set_id
               FROM reconciliation_items WHERE run_id = $1 ORDER BY created_at ASC",
        )
        .bind(run_id)
        .fetch_all(&self.config.pool)
        .await
        .map_err(db_error)?;
        let mut candidate_items = Vec::new();
        for item in items {
            let result: String = item.try_get("result").map_err(row_error)?;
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
                "SELECT pa.id, pa.fee_bearer::text AS fee_bearer, pa.settlement_target::text AS settlement_target,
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
                let gateway_kind: Option<String> = row.try_get("gateway_kind").unwrap_or(None);
                let settlement_target: Option<String> =
                    row.try_get("settlement_target").unwrap_or(None);
                let fee_bearer: Option<String> = row.try_get("fee_bearer").unwrap_or(None);
                let cost_model: Option<Value> = row.try_get("cost_model").unwrap_or(None);
                if gateway_kind.as_deref() == Some("INTERNAL")
                    || settlement_target.as_deref() == Some("MERCHANT_DIRECT")
                {
                    sweepable.insert(id, false);
                    continue;
                }
                if matches!(
                    fee_bearer.as_deref(),
                    Some("PAYER_SURCHARGE") | Some("SPLIT")
                ) {
                    sweepable.insert(id, true);
                    continue;
                }
                let accrues = cost_model
                    .as_ref()
                    .map(|model| {
                        matches!(model.get("accrue_fee_at_confirm"), Some(Value::Bool(true)))
                            || matches!(model.get("accrueFeeAtConfirm"), Some(Value::Bool(true)))
                    })
                    .unwrap_or(false);
                sweepable.insert(id, accrues);
            }
        }
        let mut groups: BTreeMap<String, SettlementGroup> = BTreeMap::new();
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
            let batch_reference = item.batch_reference.clone();
            let context_key = format!(
                "{}|{}|{}|{}|{}",
                batch_reference
                    .clone()
                    .unwrap_or_else(|| item.id.to_string()),
                gateway,
                env.clone().unwrap_or_default(),
                credential_set_id
                    .map(|id| id.to_string())
                    .unwrap_or_default(),
                currency
            );
            groups
                .entry(context_key)
                .and_modify(|group| {
                    group.gross += item.statement_amount;
                    group.fee += item.statement_fee;
                })
                .or_insert(SettlementGroup {
                    ref_id: match &batch_reference {
                        Some(batch) => format!(
                            "settlement:{batch}:{gateway}:{}:{}:{currency}",
                            env.clone().unwrap_or_else(|| "-".to_owned()),
                            credential_set_id
                                .map(|id| id.to_string())
                                .unwrap_or_else(|| "-".to_owned())
                        ),
                        None => format!("settlement:{}", item.id),
                    },
                    gross: item.statement_amount,
                    fee: item.statement_fee,
                    context: PostingContext {
                        gateway_id: gateway.to_string(),
                        env,
                        credential_set_id: credential_set_id.map(|id| id.to_string()),
                        currency,
                    },
                });
        }
        let mut posted = 0_u64;
        for group in groups.values() {
            let settled = (group.gross - group.fee)
                .round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
            if settled <= Decimal::ZERO {
                continue;
            }
            let values = json!({
                "amount": money_text(group.gross),
                "gatewayFeeAmount": money_text(group.fee),
                "settledAmount": money_text(settled),
            });
            if self
                .config
                .fee_variance_poster
                .post_scenario("SETTLEMENT_SWEEP", &group.ref_id, &values, &group.context)
                .await?
                .is_some()
            {
                posted += 1;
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
                    row_type, currency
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
                let live = sqlx::query(
                    "SELECT id FROM background_jobs
                      WHERE job_type::text = 'ADJUSTMENT_EXECUTION' AND reference_type = 'DISPUTE'
                        AND reference_id = $1 AND state IN ('QUEUED', 'RUNNING') LIMIT 1",
                )
                .bind(&reference_id)
                .fetch_optional(&self.config.pool)
                .await
                .map_err(db_error)?;
                let existing = sqlx::query(
                    "SELECT id FROM disputes WHERE gateway_id = $1 AND external_dispute_ref = $2 LIMIT 1",
                )
                .bind(gateway_id)
                .bind(&external_dispute_ref)
                .fetch_optional(&self.config.pool)
                .await
                .map_err(db_error)?;
                if live.is_some() || existing.is_some() {
                    continue;
                }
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
                .execute(&self.config.pool)
                .await
                .map_err(db_error)?;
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
}

async fn resolve_attempt(
    conn: &mut PgConnection,
    row: &StatementRow,
) -> Result<Option<AttemptSnapshot>, WorkerError> {
    let mut found = None;
    if let Some(reference) = row.our_reference.as_deref() {
        found = fetch_attempt(conn, "reference = $1", reference).await?;
    }
    if found.is_none() {
        if let Some(reference) = row.provider_reference.as_deref() {
            found = fetch_attempt(conn, "provider_reference = $1", reference).await?;
        }
    }
    Ok(found)
}

async fn fetch_attempt(
    conn: &mut PgConnection,
    predicate: &str,
    value: &str,
) -> Result<Option<AttemptSnapshot>, WorkerError> {
    // audited: static fragments only (`predicate` is one of the two literals passed by
    // `resolve_attempt`; no caller input reaches the SQL text).
    let sql = format!(
        "SELECT id, reference, provider_reference, settled_amount, total_charged_amount,
                requested_amount, gateway_fee_amount, currency, env::text AS env, credential_set_id
           FROM payment_attempts WHERE {predicate} LIMIT 1"
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(value)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?;
    let Some(row) = row else { return Ok(None) };
    Ok(Some(AttemptSnapshot {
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
    }))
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
) -> Result<(), WorkerError> {
    sqlx::query(
        "INSERT INTO reconciliation_items (
            id, created_at, updated_at, run_id, attempt_id, our_reference, provider_reference,
            batch_reference, statement_amount, statement_fee, result, row_type, currency,
            gateway_id, env, credential_set_id
         ) VALUES ($1, now(), now(), $2, $3, $4, $5, $6, $7, $8, $9::\"ReconciliationResult\",
                   $10, $11, $12, $13, $14)",
    )
    .bind(Uuid::now_v7())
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
    Ok(())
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
}

#[derive(Debug, Clone)]
struct SettlementGroup {
    ref_id: String,
    gross: Decimal,
    fee: Decimal,
    context: PostingContext,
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
        assert_eq!(parse_money("10.12345"), Decimal::new(101235, 4));
        assert_eq!(parse_money("1,234.5"), Decimal::new(12345000, 4));
        assert_eq!(parse_money("1.234,56"), Decimal::new(12346, 4));
        assert_eq!(parse_money(""), Decimal::ZERO);
        assert_eq!(money_text(Decimal::new(1234, 4)), "0.1234");
        assert_eq!(money_text(Decimal::new(-12345, 4)), "-1.2345");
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
        let normalized = normalize_row(&row, &config);
        assert_eq!(normalized.our_reference.as_deref(), Some("PL-1"));
        assert_eq!(normalized.amount, Decimal::new(1005000, 4));
        assert_eq!(normalized.fee, Decimal::new(12500, 4));
        assert_eq!(normalized.currency.as_deref(), Some("LYD"));
        assert_eq!(normalized.row_type, ROW_CHARGEBACK);
        assert!(normalized.occurred_at.is_none());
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
