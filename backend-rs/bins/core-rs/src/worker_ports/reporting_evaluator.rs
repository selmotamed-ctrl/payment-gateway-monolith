//! Production [`ReportingEvaluator`] for the hot money path.
//!
//! Port of `core-back/engine/compliance/ReportingRuleEvaluator.ts` (`ReportingRuleEvaluator` +
//! `PrismaReportingRuleSource`) and its call site
//! `core-back/engine/flow/DynamicRailEngine.ts:evaluateReporting`:
//!
//! - runs after a **committed** settlement only (`after_finalize`, `Committed` branch); a held
//!   capture, a suspense settlement, a duplicate finalize and a refund do not evaluate, exactly like
//!   TypeScript;
//! - for every effective `reporting_rules` row in the attempt's currency, at or above the rule
//!   threshold and matching the rule's `conditions`, creates one confidential `DRAFT`
//!   `regulatory_reports` row (`STR` for `SUSPICIOUS_ACTIVITY`, `LTR` for `LARGE_TRANSACTION`,
//!   `subject_type = 'PAYMENT_ATTEMPT'`, `period_key = 'attempt:<id>:<ruleId>'`), sealed with the
//!   `reporting-payload` Vault key and its SHA-256;
//! - skips a rule that already fired for the attempt (decoded from the stored payload) and uses the
//!   `(report_code, period_key)` partial unique index plus an advisory lock, so a repeated event,
//!   a retry or two concurrent finalizers never draft twice;
//! - renders the rule's required XML/XLSX/DOCX outputs through the existing
//!   [`BaselineReportOutputGenerator`] with the attempt/merchant/wallet context
//!   (`buildCanonicalReportContext`), after the draft commits; a renderer failure leaves the draft
//!   in place for the API/worker to retry;
//! - writes `REGULATORY_REPORT_DRAFTED` as the canonical system actor in the same transaction as the
//!   draft (the action the TypeScript regulatory worker audits; the evaluator has no audit row of
//!   its own, so this is the only deliberate extension and it is written only on a real insert);
//! - never touches `payment_attempts`, the ledger or the slot. The port is fire-and-forget: the
//!   engine already committed the money, and a reporting failure is logged and dropped exactly like
//!   the TypeScript `try { await evaluate() } catch { return }`.
//!
//! The work runs in a spawned Tokio task behind a bounded permit pool, so a slow XML renderer or an
//! unavailable reporting schema never delays or fails the confirm/inbound response.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use sqlx::{PgPool, Postgres, Row, Transaction};
use tokio::sync::Semaphore;
use tracing::{info, warn};
use uuid::Uuid;

use pg_flow_engine::ports::ReportingEvaluator;
use pg_workers::cases::{write_system_audit, SystemAudit};
use pg_workers::compliance_workers::{ReportGenerationInput, ReportPayloadCipher};
use pg_workers::runtime::WorkerError;

use super::reporting::{BaselineReportOutputGenerator, ReportContextSources};

/// Upper bound on the rule catalogue one evaluation reads (the seed has one row).
const MAX_RULES: usize = 4_096;
/// Upper bound on the stored reports decoded to find the rules that already fired.
const MAX_ATTEMPT_REPORTS: usize = 4_096;
/// Concurrent evaluations per process. A full queue drops the evaluation (fail-open) instead of
/// growing without bound.
const MAX_CONCURRENT_EVALUATIONS: usize = 8;
/// Default process-local TTL for the `reporting_rules` catalogue cache.
const DEFAULT_RULES_CACHE_MS: u64 = 15_000;
/// The six `goaml.*` settings `buildCanonicalReportContext` reads.
const GOAML_SETTING_KEYS: [&str; 6] = [
    "goaml.rentity_id",
    "goaml.rentity_branch",
    "goaml.submission_code",
    "goaml.local_currency_code",
    "goaml.reporting_person_name",
    "goaml.reporting_person_email",
];

/// One `reporting_rules` row the evaluator matches (`ReportingRuleRecord`).
#[derive(Debug, Clone, PartialEq)]
struct ReportingRule {
    id: Uuid,
    authority: String,
    report_type: String,
    threshold_amount: Option<Decimal>,
    window_seconds: Option<i32>,
    currency: String,
    conditions: Value,
    source_reference: Option<String>,
    status: String,
    effective_from: NaiveDateTime,
    effective_to: Option<NaiveDateTime>,
    required_output_formats: Vec<String>,
}

/// One drafted report that still needs its outputs.
#[derive(Debug, Clone)]
struct CreatedReport {
    id: Uuid,
    attempt_id: String,
    merchant_id: Option<String>,
    currency: String,
    rule: ReportingRule,
    report_code: Option<String>,
    period_start: NaiveDateTime,
    period_end: NaiveDateTime,
    period_key: String,
    formats: Vec<String>,
    payload: Value,
}

/// The result of one evaluation (`ReportingEvaluationResult`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReportingEvaluation {
    /// Ids of the `regulatory_reports` rows this evaluation inserted.
    pub created: Vec<Uuid>,
    /// Rule ids that already fired for the attempt (or lost the insert race).
    pub skipped: Vec<Uuid>,
}

/// The production [`ReportingEvaluator`].
///
/// The outer value is cheap to clone: the process-wide `ReportingInner` is shared through an
/// `Arc`, and [`ReportingEvaluator::evaluate`] clones it into the task.
pub struct PgReportingEvaluator {
    inner: Arc<ReportingInner>,
}

struct ReportingInner {
    pool: PgPool,
    generator: Arc<BaselineReportOutputGenerator>,
    permits: Arc<Semaphore>,
    /// `PrismaReportingRuleSource.baselineReady`: the baseline schemas are ensured once.
    baseline_ready: AtomicBool,
}

impl PgReportingEvaluator {
    /// Builds the evaluator from the main pool and a shared output generator.
    #[must_use]
    pub fn new(pool: PgPool, generator: Arc<BaselineReportOutputGenerator>) -> Self {
        Self {
            inner: Arc::new(ReportingInner {
                pool,
                generator,
                permits: Arc::new(Semaphore::new(MAX_CONCURRENT_EVALUATIONS)),
                baseline_ready: AtomicBool::new(false),
            }),
        }
    }

    /// Builds the evaluator from the process Vault (`createPlatformRuntime`).
    #[must_use]
    pub fn from_process_env(pool: PgPool) -> Self {
        let generator = Arc::new(BaselineReportOutputGenerator::from_process_env(
            pool.clone(),
        ));
        Self::new(pool, generator)
    }

    /// The inline evaluation used by tests and by the spawned task.
    ///
    /// Mirrors `ReportingRuleEvaluator.evaluate` exactly, including its per-rule idempotency and its
    /// `DRAFT` status. A database or renderer failure is returned to the caller; the port swallows
    /// it after logging.
    pub async fn evaluate_attempt(
        &self,
        attempt_id: &str,
        merchant_id: Option<&str>,
        amount: Decimal,
        currency: &str,
    ) -> Result<ReportingEvaluation, WorkerError> {
        self.inner
            .evaluate_attempt(attempt_id, merchant_id, amount, currency)
            .await
    }
}

impl std::fmt::Debug for PgReportingEvaluator {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PgReportingEvaluator")
            .finish_non_exhaustive()
    }
}

impl ReportingEvaluator for PgReportingEvaluator {
    fn evaluate(
        &self,
        attempt_id: &str,
        merchant_id: Option<&str>,
        amount: Decimal,
        currency: &str,
    ) {
        let handle = match tokio::runtime::Handle::try_current() {
            Ok(handle) => handle,
            Err(_) => {
                // The engine always runs inside the ntex/Tokio runtime. A caller outside it (a
                // plain unit test) must not panic or fail the finalize.
                warn!(
                    attempt = %attempt_id,
                    "reporting evaluation skipped: no async runtime is active"
                );
                return;
            }
        };
        let permit = match self.inner.permits.clone().try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                warn!(
                    attempt = %attempt_id,
                    "reporting evaluation skipped: the concurrency limit is reached"
                );
                return;
            }
        };
        let inner = self.inner.clone();
        let attempt_id = attempt_id.to_owned();
        let merchant_id = merchant_id.map(str::to_owned);
        let currency = currency.to_owned();
        let task = async move {
            let _permit = permit;
            if let Err(error) = inner
                .evaluate_attempt(&attempt_id, merchant_id.as_deref(), amount, &currency)
                .await
            {
                warn!(
                    attempt = %attempt_id,
                    error = %error,
                    "reporting evaluation failed; the settled attempt is unchanged"
                );
            }
        };
        // A runtime that is shutting down must not turn a settled payment into a panic: the spawn
        // itself is the only fallible step and it is deliberately swallowed.
        let spawned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(handle.spawn(task));
        }));
        if spawned.is_err() {
            warn!("reporting evaluation skipped: the runtime is shutting down");
        }
    }
}

impl ReportingInner {
    async fn evaluate_attempt(
        &self,
        attempt_id: &str,
        merchant_id: Option<&str>,
        amount: Decimal,
        currency: &str,
    ) -> Result<ReportingEvaluation, WorkerError> {
        let now = Utc::now();
        let now_naive = now.naive_utc();
        let rules = load_rules_cached(&self.pool).await?;
        let matching_rules: Vec<&ReportingRule> = rules
            .iter()
            .filter(|rule| rule_matches(rule, now, merchant_id, currency, amount))
            .collect();
        if matching_rules.is_empty() {
            return Ok(ReportingEvaluation::default());
        }

        let mut tx = self.pool.begin().await.map_err(db_error)?;
        // Serialise concurrent evaluations of one attempt (confirm and a verified callback can
        // both reach the tail after a lost claim). The partial unique index is the second guard.
        sqlx::query("SELECT 1 FROM (SELECT pg_advisory_xact_lock(hashtextextended($1, 0))) AS l")
            .bind(format!("reporting-eval:{attempt_id}"))
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
        let fired = self.fired_rule_ids(&mut tx, attempt_id).await?;
        let mut created: Vec<CreatedReport> = Vec::new();
        let mut skipped: Vec<Uuid> = Vec::new();
        for rule in matching_rules {
            if fired.contains(&rule.id) {
                skipped.push(rule.id);
                continue;
            }
            let report_code = report_code_for(&rule.report_type).map(str::to_owned);
            let period_key = format!("attempt:{attempt_id}:{}", rule.id);
            if report_exists(&mut tx, attempt_id, &period_key).await? {
                skipped.push(rule.id);
                continue;
            }
            let period_end = now_naive;
            let period_start = match rule.window_seconds {
                Some(seconds) if seconds > 0 => {
                    period_end - chrono::Duration::seconds(i64::from(seconds))
                }
                _ => period_end,
            };
            let formats = normalise_formats(&rule.required_output_formats);
            let payload = build_payload(rule, attempt_id, merchant_id, amount, currency, now);
            let plaintext = serde_json::to_string(&payload).map_err(|_| {
                WorkerError::Failed("reporting payload serialisation failed".to_owned())
            })?;
            let payload_sha256 = pg_crypto::sha256_hex(plaintext.as_bytes());
            let payload_ciphertext = self.generator.payload_cipher().encrypt(&plaintext)?;
            let formats_csv = formats.join(",");
            let id = Uuid::now_v7();
            let inserted: Option<Uuid> = sqlx::query_scalar(
                "INSERT INTO regulatory_reports (
                   id, created_at, updated_at, report_type, authority, subject_type, subject_id,
                   period_start, period_end, status, payload_ciphertext, payload_sha256,
                   confidential, due_at, report_code, period_key, required_output_formats
                 ) VALUES (
                   $1::uuid, $2, $2, $3::\"ReportingType\", $4, 'PAYMENT_ATTEMPT', $5,
                   $6, $7, 'DRAFT'::\"RegulatoryReportStatus\", $8, $9, true, NULL, $10, $11,
                   CASE WHEN $12 = '' THEN ARRAY[]::\"ReportOutputFormat\"[]
                        ELSE string_to_array($12, ',')::\"ReportOutputFormat\"[] END
                 )
                 ON CONFLICT (report_code, period_key)
                   WHERE report_code IS NOT NULL AND period_key IS NOT NULL
                   DO NOTHING
                 RETURNING id",
            )
            .bind(id)
            .bind(now_naive)
            .bind(&rule.report_type)
            .bind(&rule.authority)
            .bind(attempt_id)
            .bind(period_start)
            .bind(period_end)
            .bind(&payload_ciphertext)
            .bind(&payload_sha256)
            .bind(report_code.as_deref())
            .bind(&period_key)
            .bind(&formats_csv)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
            let Some(id) = inserted else {
                skipped.push(rule.id);
                continue;
            };
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "REGULATORY_REPORT_DRAFTED",
                    "REGULATORY_REPORT",
                    &id.to_string(),
                    json!({}),
                    json!({
                        "returnCode": report_code.clone(),
                        "periodKey": period_key.clone(),
                        "dueAt": Value::Null,
                        "payloadSha256": payload_sha256.clone(),
                        "requiredOutputFormats": formats.clone(),
                        "provisionalRule": rule.status != "CONFIRMED",
                        "attemptId": attempt_id,
                        "ruleId": rule.id.to_string(),
                    }),
                ),
            )
            .await?;
            info!(
                report = %id,
                attempt = %attempt_id,
                rule = %rule.id,
                report_code = report_code.as_deref().unwrap_or(""),
                "rule-triggered regulatory report drafted"
            );
            created.push(CreatedReport {
                id,
                attempt_id: attempt_id.to_owned(),
                merchant_id: merchant_id.map(str::to_owned),
                currency: currency.to_owned(),
                rule: rule.clone(),
                report_code,
                period_start,
                period_end,
                period_key,
                formats,
                payload,
            });
        }
        tx.commit().await.map_err(db_error)?;
        for report in &created {
            self.generate_outputs(report).await;
        }
        Ok(ReportingEvaluation {
            created: created.iter().map(|report| report.id).collect(),
            skipped,
        })
    }

    async fn fired_rule_ids(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        attempt_id: &str,
    ) -> Result<HashSet<Uuid>, WorkerError> {
        let rows = sqlx::query(
            "SELECT payload_ciphertext FROM regulatory_reports
              WHERE subject_type = 'PAYMENT_ATTEMPT' AND subject_id = $1
              ORDER BY created_at ASC
              LIMIT $2",
        )
        .bind(attempt_id)
        .bind(MAX_ATTEMPT_REPORTS as i64)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_error)?;
        let mut fired = HashSet::new();
        for row in rows {
            let ciphertext: String = row.try_get("payload_ciphertext").map_err(row_error)?;
            let Ok(plaintext) = self.generator.payload_cipher().decrypt(&ciphertext) else {
                // An unreadable payload is skipped, exactly like the TypeScript `catch { continue }`.
                continue;
            };
            let Ok(payload) = serde_json::from_str::<Value>(&plaintext) else {
                continue;
            };
            if let Some(rule_id) = payload
                .get("ruleId")
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
            {
                fired.insert(rule_id);
            }
        }
        Ok(fired)
    }

    /// `PrismaReportingRuleSource.generateOutputs`: render the required formats after the draft
    /// commits. A failure leaves the draft for the Studio/API retry and never propagates.
    async fn generate_outputs(&self, report: &CreatedReport) {
        if report.formats.is_empty() {
            return;
        }
        if !self.baseline_ready.load(Ordering::Acquire) {
            let ensured =
                crate::routes::admin_writes::aml::ensure_baseline_reporting_schemas(&self.pool)
                    .await;
            match ensured {
                Ok(()) => self.baseline_ready.store(true, Ordering::Release),
                Err(error) => {
                    // The generator stores `NOT_GENERATED` with the explicit missing-schema error.
                    warn!(
                        code = %error.code,
                        "report baseline schemas are not ready; the draft remains exportable later"
                    );
                }
            }
        }
        let sources = match load_context_sources(
            &self.pool,
            &report.attempt_id,
            report.merchant_id.as_deref(),
            &report.currency,
        )
        .await
        {
            Ok(sources) => sources,
            Err(error) => {
                warn!(
                    report = %report.id,
                    error = %error,
                    "report output context could not be loaded; the draft is unchanged"
                );
                return;
            }
        };
        let input = ReportGenerationInput {
            report_id: report.id,
            report_type: &report.rule.report_type,
            report_code: report.report_code.as_deref().unwrap_or(""),
            authority: &report.rule.authority,
            subject_type: "PAYMENT_ATTEMPT",
            subject_id: &report.attempt_id,
            period_start: report.period_start.and_utc(),
            period_end: report.period_end.and_utc(),
            period_key: &report.period_key,
            // A rule-triggered draft has `due_at = NULL`; `generate_attempt_report` renders null.
            due_at: report.period_end.and_utc(),
            required_output_formats: &report.formats,
            payload: &report.payload,
            rule_id: report.rule.id,
        };
        if let Err(error) = self
            .generator
            .generate_attempt_report(&input, &sources)
            .await
        {
            warn!(
                report = %report.id,
                error = %error,
                "report outputs could not be generated; the draft remains"
            );
        }
    }
}

struct RulesCacheEntry {
    rules: Arc<Vec<ReportingRule>>,
    fetched_at: Instant,
}

static RULES_CACHE: OnceLock<RwLock<Option<RulesCacheEntry>>> = OnceLock::new();

fn rules_cache() -> &'static RwLock<Option<RulesCacheEntry>> {
    RULES_CACHE.get_or_init(|| RwLock::new(None))
}

fn rules_cache_ttl() -> Duration {
    static TTL_MS: OnceLock<u64> = OnceLock::new();
    let millis = *TTL_MS.get_or_init(|| {
        std::env::var("REPORTING_RULES_CACHE_MS")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(DEFAULT_RULES_CACHE_MS)
    });
    Duration::from_millis(millis)
}

#[cfg(test)]
fn clear_rules_cache() {
    let mut guard = rules_cache()
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    *guard = None;
}

async fn load_rules_cached(pool: &PgPool) -> Result<Arc<Vec<ReportingRule>>, WorkerError> {
    let ttl = rules_cache_ttl();
    if !ttl.is_zero() {
        let guard = rules_cache().read().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = guard.as_ref() {
            if entry.fetched_at.elapsed() < ttl {
                return Ok(Arc::clone(&entry.rules));
            }
        }
    }
    let rules = Arc::new(load_rules(pool).await?);
    if !ttl.is_zero() {
        let mut guard = rules_cache()
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *guard = Some(RulesCacheEntry {
            rules: Arc::clone(&rules),
            fetched_at: Instant::now(),
        });
    }
    Ok(rules)
}

async fn load_rules(pool: &PgPool) -> Result<Vec<ReportingRule>, WorkerError> {
    let rows = sqlx::query(
        "SELECT id, authority, report_type::text AS report_type, threshold_amount,
                window_seconds, currency, conditions, source_reference, status::text AS status,
                effective_from, effective_to,
                required_output_formats::text[] AS required_output_formats
           FROM reporting_rules
          ORDER BY created_at ASC, id ASC
          LIMIT $1",
    )
    .bind(MAX_RULES as i64)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    if rows.len() == MAX_RULES {
        warn!(
            limit = MAX_RULES,
            "reporting rule catalogue reached the evaluation bound; later rules are not evaluated"
        );
    }
    let mut rules = Vec::with_capacity(rows.len());
    for row in rows {
        rules.push(ReportingRule {
            id: row.try_get("id").map_err(row_error)?,
            authority: row.try_get("authority").map_err(row_error)?,
            report_type: row.try_get("report_type").map_err(row_error)?,
            threshold_amount: row.try_get("threshold_amount").map_err(row_error)?,
            window_seconds: row.try_get("window_seconds").map_err(row_error)?,
            currency: row.try_get("currency").map_err(row_error)?,
            conditions: row.try_get("conditions").map_err(row_error)?,
            source_reference: row.try_get("source_reference").map_err(row_error)?,
            status: row.try_get("status").map_err(row_error)?,
            effective_from: row.try_get("effective_from").map_err(row_error)?,
            effective_to: row.try_get("effective_to").map_err(row_error)?,
            required_output_formats: row.try_get("required_output_formats").map_err(row_error)?,
        });
    }
    Ok(rules)
}

async fn report_exists(
    tx: &mut Transaction<'_, Postgres>,
    attempt_id: &str,
    period_key: &str,
) -> Result<bool, WorkerError> {
    sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM regulatory_reports
             WHERE subject_type = 'PAYMENT_ATTEMPT' AND subject_id = $1 AND period_key = $2
         )",
    )
    .bind(attempt_id)
    .bind(period_key)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)
}

/// Loads the attempt/merchant/wallet/settings rows `buildCanonicalReportContext` reads.
async fn load_context_sources(
    pool: &PgPool,
    attempt_id: &str,
    fallback_merchant_id: Option<&str>,
    currency: &str,
) -> Result<ReportContextSources, WorkerError> {
    let mut sources = ReportContextSources {
        subject_report: true,
        settings: load_settings(pool).await?,
        ..ReportContextSources::default()
    };
    let mut merchant_id = fallback_merchant_id.and_then(|value| Uuid::parse_str(value).ok());
    let mut effective_currency = currency.to_owned();
    if let Ok(attempt_uuid) = Uuid::parse_str(attempt_id) {
        let attempt = sqlx::query(
            "SELECT a.id, a.reference, a.created_at, a.status::text AS status, a.substatus,
                    a.requested_amount, a.total_charged_amount, a.settled_amount, a.currency,
                    a.provider_reference, a.gateway_reference, a.network_reference,
                    a.merchant_id, a.rail_id, a.route_id, a.gateway_version_id,
                    m.legal_name, m.trade_name, m.registration_no, m.tax_id, m.business_category,
                    m.country, m.status::text AS merchant_status, m.kyb_status::text AS kyb_status,
                    m.risk_tier::text AS risk_tier, m.contact_phone, m.contact_email,
                    r.code AS rail_code, r.name_en AS rail_name,
                    r.collection_mode::text AS collection_mode,
                    g.code AS gateway_code, g.name AS gateway_name
               FROM payment_attempts a
               JOIN merchants m ON m.id = a.merchant_id
               JOIN rails r ON r.id = a.rail_id
               JOIN rail_routes rr ON rr.id = a.route_id
               JOIN gateways g ON g.id = rr.gateway_id
              WHERE a.id = $1::uuid",
        )
        .bind(attempt_uuid)
        .fetch_optional(pool)
        .await
        .map_err(db_error)?;
        if let Some(row) = attempt {
            sources.attempt = Some(attempt_context_value(&row)?);
            if let Ok(id) = row.try_get::<Uuid, _>("merchant_id") {
                merchant_id = Some(id);
            }
            if let Ok(value) = row.try_get::<String, _>("currency") {
                effective_currency = value;
            }
        }
    }
    if let Some(merchant_id) = merchant_id {
        let merchant = sqlx::query(
            "SELECT id, legal_name, trade_name, registration_no, tax_id, business_category,
                    country, status::text AS status, kyb_status::text AS kyb_status,
                    risk_tier::text AS risk_tier, contact_phone, contact_email,
                    payout_bank_details_json
               FROM merchants WHERE id = $1::uuid",
        )
        .bind(merchant_id)
        .fetch_optional(pool)
        .await
        .map_err(db_error)?;
        if let Some(row) = merchant {
            sources.merchant = Some(merchant_context_value(&row)?);
        }
        let wallet = sqlx::query(
            "SELECT id, currency, status::text AS status
               FROM wallets
              WHERE merchant_id = $1::uuid AND currency = $2
              ORDER BY created_at ASC LIMIT 1",
        )
        .bind(merchant_id)
        .bind(&effective_currency)
        .fetch_optional(pool)
        .await
        .map_err(db_error)?;
        if let Some(row) = wallet {
            sources.wallet = Some(json!({
                "id": row.try_get::<Uuid, _>("id").map_err(row_error)?.to_string(),
                "currency": row.try_get::<String, _>("currency").map_err(row_error)?,
                "status": row.try_get::<Option<String>, _>("status").map_err(row_error)?,
            }));
        }
    }
    Ok(sources)
}

async fn load_settings(pool: &PgPool) -> Result<Map<String, Value>, WorkerError> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (key) key, value_json
           FROM platform_settings
          WHERE key = ANY($1::text[])
            AND effective_from <= now()
            AND (effective_to IS NULL OR effective_to > now())
          ORDER BY key, effective_from DESC, version DESC",
    )
    .bind(GOAML_SETTING_KEYS.map(str::to_owned).to_vec())
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut settings = Map::new();
    for row in rows {
        let key: String = row.try_get("key").map_err(row_error)?;
        let value: Value = row.try_get("value_json").map_err(row_error)?;
        settings.insert(key, value);
    }
    Ok(settings)
}

fn attempt_context_value(row: &sqlx::postgres::PgRow) -> Result<Value, WorkerError> {
    Ok(json!({
        "id": row.try_get::<Uuid, _>("id").map_err(row_error)?.to_string(),
        "reference": row.try_get::<Option<String>, _>("reference").map_err(row_error)?,
        "provider_reference": row.try_get::<Option<String>, _>("provider_reference").map_err(row_error)?,
        "gateway_reference": row.try_get::<Option<String>, _>("gateway_reference").map_err(row_error)?,
        "network_reference": row.try_get::<Option<String>, _>("network_reference").map_err(row_error)?,
        "created_at": iso_naive(row.try_get::<NaiveDateTime, _>("created_at").map_err(row_error)?),
        "status": row.try_get::<String, _>("status").map_err(row_error)?,
        "substatus": row.try_get::<Option<String>, _>("substatus").map_err(row_error)?,
        "requested_amount": money(row.try_get::<Option<Decimal>, _>("requested_amount").map_err(row_error)?),
        "total_charged_amount": money(row.try_get::<Option<Decimal>, _>("total_charged_amount").map_err(row_error)?),
        "settled_amount": money(row.try_get::<Option<Decimal>, _>("settled_amount").map_err(row_error)?),
        "currency": row.try_get::<String, _>("currency").map_err(row_error)?,
        "rail_code": row.try_get::<Option<String>, _>("rail_code").map_err(row_error)?,
        "rail_name": row.try_get::<Option<String>, _>("rail_name").map_err(row_error)?,
        "gateway_code": row.try_get::<Option<String>, _>("gateway_code").map_err(row_error)?,
        "gateway_name": row.try_get::<Option<String>, _>("gateway_name").map_err(row_error)?,
        "collection_mode": row.try_get::<Option<String>, _>("collection_mode").map_err(row_error)?,
        "merchant_id": row.try_get::<Uuid, _>("merchant_id").map_err(row_error)?.to_string(),
        "rail_id": row.try_get::<Option<Uuid>, _>("rail_id").map_err(row_error)?.map(|value| value.to_string()),
        "route_id": row.try_get::<Option<Uuid>, _>("route_id").map_err(row_error)?.map(|value| value.to_string()),
        "gateway_version_id": row.try_get::<Option<Uuid>, _>("gateway_version_id").map_err(row_error)?.map(|value| value.to_string()),
    }))
}

fn merchant_context_value(row: &sqlx::postgres::PgRow) -> Result<Value, WorkerError> {
    Ok(json!({
        "id": row.try_get::<Uuid, _>("id").map_err(row_error)?.to_string(),
        "legal_name": row.try_get::<Option<String>, _>("legal_name").map_err(row_error)?,
        "trade_name": row.try_get::<Option<String>, _>("trade_name").map_err(row_error)?,
        "registration_no": row.try_get::<Option<String>, _>("registration_no").map_err(row_error)?,
        "tax_id": row.try_get::<Option<String>, _>("tax_id").map_err(row_error)?,
        "business_category": row.try_get::<Option<String>, _>("business_category").map_err(row_error)?,
        "country": row.try_get::<Option<String>, _>("country").map_err(row_error)?,
        "status": row.try_get::<Option<String>, _>("status").map_err(row_error)?,
        "kyb_status": row.try_get::<Option<String>, _>("kyb_status").map_err(row_error)?,
        "risk_tier": row.try_get::<Option<String>, _>("risk_tier").map_err(row_error)?,
        "contact_phone": row.try_get::<Option<String>, _>("contact_phone").map_err(row_error)?,
        "contact_email": row.try_get::<Option<String>, _>("contact_email").map_err(row_error)?,
        "payout_bank_details_json": row.try_get::<Option<Value>, _>("payout_bank_details_json").map_err(row_error)?,
    }))
}

fn money(value: Option<Decimal>) -> String {
    value.map_or_else(|| "0.0000".to_owned(), |value| format!("{value:.4}"))
}

/// Pure in-memory predicate check for a single `reporting_rules` row.
fn rule_matches(
    rule: &ReportingRule,
    now: DateTime<Utc>,
    merchant_id: Option<&str>,
    currency: &str,
    amount: Decimal,
) -> bool {
    if !is_effective(rule, now) || !rule.currency.trim().eq_ignore_ascii_case(currency.trim()) {
        return false;
    }
    if is_scheduled_return_rule(&rule.conditions) {
        return false;
    }
    if let Some(threshold) = rule.threshold_amount {
        if amount < threshold {
            return false;
        }
    }
    conditions_match(&rule.conditions, merchant_id, currency, amount)
}

/// `isEffective`: `effectiveFrom <= now <= effectiveTo`.
fn is_effective(rule: &ReportingRule, now: DateTime<Utc>) -> bool {
    let now = now.naive_utc();
    if rule.effective_from > now {
        return false;
    }
    rule.effective_to.is_none_or(|end| end >= now)
}

/// `isScheduledReturnRule`: the worker drafts a `returnCode` rule per period/business day.
fn is_scheduled_return_rule(conditions: &Value) -> bool {
    conditions
        .get("returnCode")
        .and_then(Value::as_str)
        .is_some_and(|code| !code.is_empty())
}

/// `conditionsMatch`.
fn conditions_match(
    conditions: &Value,
    merchant_id: Option<&str>,
    currency: &str,
    amount: Decimal,
) -> bool {
    let Some(record) = conditions.as_object() else {
        return true;
    };
    if let Some(merchant_ids) = record.get("merchantIds").and_then(Value::as_array) {
        let Some(merchant_id) = merchant_id else {
            return false;
        };
        if !merchant_ids
            .iter()
            .filter_map(value_string)
            .any(|value| value == merchant_id)
        {
            return false;
        }
    }
    if let Some(expected) = record.get("merchantId").and_then(Value::as_str) {
        if merchant_id != Some(expected) {
            return false;
        }
    }
    if let Some(currencies) = record.get("currencies").and_then(Value::as_array) {
        let expected = currency.trim();
        if !currencies
            .iter()
            .filter_map(value_string)
            .any(|value| value.trim().eq_ignore_ascii_case(expected))
        {
            return false;
        }
    }
    if let Some(value) = record.get("minAmount") {
        let Some(minimum) = json_decimal(value) else {
            return false;
        };
        if amount < minimum {
            return false;
        }
    }
    if let Some(value) = record.get("maxAmount") {
        let Some(maximum) = json_decimal(value) else {
            return false;
        };
        if amount > maximum {
            return false;
        }
    }
    true
}

fn value_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

fn json_decimal(value: &Value) -> Option<Decimal> {
    match value {
        Value::String(text) => Decimal::from_str(text.trim()).ok(),
        Value::Number(number) => Decimal::from_str(&number.to_string()).ok(),
        _ => None,
    }
}

/// `reportType === "SUSPICIOUS_ACTIVITY" ? "STR" : "LARGE_TRANSACTION" ? "LTR" : null`.
fn report_code_for(report_type: &str) -> Option<&'static str> {
    match report_type {
        "SUSPICIOUS_ACTIVITY" => Some("STR"),
        "LARGE_TRANSACTION" => Some("LTR"),
        _ => None,
    }
}

/// The rule's declared formats, filtered to the enum values (order preserved).
fn normalise_formats(formats: &[String]) -> Vec<String> {
    formats
        .iter()
        .filter_map(|format| {
            let upper = format.to_ascii_uppercase();
            matches!(upper.as_str(), "XML" | "XLSX" | "DOCX").then_some(upper)
        })
        .collect()
}

/// The exact `ReportingRuleEvaluator.evaluate` payload shape (insertion order is stable because
/// `serde_json` is built with `preserve_order`).
fn build_payload(
    rule: &ReportingRule,
    attempt_id: &str,
    merchant_id: Option<&str>,
    amount: Decimal,
    currency: &str,
    now: DateTime<Utc>,
) -> Value {
    json!({
        "ruleId": rule.id.to_string(),
        "sourceReference": rule.source_reference.clone(),
        "reportType": rule.report_type.clone(),
        "authority": rule.authority.clone(),
        "internalOnly": rule.status != "CONFIRMED",
        "attemptId": attempt_id,
        "merchantId": merchant_id,
        "amount": format!("{amount:.4}"),
        "currency": currency,
        "attemptStatus": "SUCCEEDED",
        "windowSeconds": rule.window_seconds,
        "conditions": rule.conditions.clone(),
        "generatedAt": iso(now),
    })
}

fn iso(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn iso_naive(value: NaiveDateTime) -> String {
    value.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn db_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("reporting evaluation: {error}"))
}

fn row_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("reporting evaluation row: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_flow_engine::ports::ReportingEvaluator;
    use sqlx::postgres::PgPoolOptions;
    use std::str::FromStr;
    use std::sync::Arc;
    use std::time::Duration;

    fn rule(conditions: Value) -> ReportingRule {
        ReportingRule {
            id: Uuid::nil(),
            authority: "CBL".to_owned(),
            report_type: "SUSPICIOUS_ACTIVITY".to_owned(),
            threshold_amount: Some(Decimal::from_str("50000.0000").expect("decimal")),
            window_seconds: Some(86_400),
            currency: "LYD".to_owned(),
            conditions,
            source_reference: Some("CBL-SUSPICIOUS-ACTIVITY-PROVISIONAL-001".to_owned()),
            status: "PROVISIONAL".to_owned(),
            effective_from: chrono::NaiveDate::from_ymd_opt(2026, 1, 1)
                .and_then(|date| date.and_hms_opt(0, 0, 0))
                .expect("date"),
            effective_to: None,
            required_output_formats: vec!["XML".to_owned()],
        }
    }

    fn amount(value: &str) -> Decimal {
        Decimal::from_str(value).expect("decimal")
    }

    #[test]
    fn conditions_match_the_typescript_rule_language() {
        assert!(conditions_match(
            &json!({}),
            Some("m1"),
            "LYD",
            amount("10")
        ));
        assert!(conditions_match(
            &json!({ "merchantIds": ["m1", "m2"], "currencies": ["lyd"] }),
            Some("m1"),
            "LYD",
            amount("10")
        ));
        assert!(!conditions_match(
            &json!({ "merchantIds": ["m1"] }),
            Some("m2"),
            "LYD",
            amount("10")
        ));
        assert!(!conditions_match(
            &json!({ "merchantIds": ["m1"] }),
            None,
            "LYD",
            amount("10")
        ));
        assert!(!conditions_match(
            &json!({ "merchantId": "m1" }),
            Some("m2"),
            "LYD",
            amount("10")
        ));
        assert!(!conditions_match(
            &json!({ "currencies": ["USD"] }),
            Some("m1"),
            "LYD",
            amount("10")
        ));
        assert!(conditions_match(
            &json!({ "minAmount": "5.0000", "maxAmount": "20.0000" }),
            Some("m1"),
            "LYD",
            amount("10")
        ));
        assert!(!conditions_match(
            &json!({ "minAmount": 11 }),
            Some("m1"),
            "LYD",
            amount("10")
        ));
        assert!(!conditions_match(
            &json!({ "maxAmount": 9 }),
            Some("m1"),
            "LYD",
            amount("10")
        ));
        // A malformed bound makes the rule inapplicable (`conditionsMatch` catches the throw).
        assert!(!conditions_match(
            &json!({ "minAmount": "not-a-number" }),
            Some("m1"),
            "LYD",
            amount("10")
        ));
        // A non-object `conditions` matches everything (`asRecord` returns null).
        assert!(conditions_match(&json!(["x"]), None, "LYD", amount("10")));
    }

    #[test]
    fn rule_matches_checks_all_in_memory_predicates() {
        let now = DateTime::parse_from_rfc3339("2026-06-01T12:00:00Z")
            .expect("date")
            .with_timezone(&Utc);
        let base = rule(json!({ "merchantIds": ["m1"] }));
        assert!(rule_matches(&base, now, Some("m1"), "lyd", amount("50000")));
        assert!(!rule_matches(
            &base,
            now,
            Some("m1"),
            "USD",
            amount("50000")
        ));
        assert!(!rule_matches(
            &base,
            now,
            Some("m1"),
            "LYD",
            amount("49999.9999")
        ));
        assert!(!rule_matches(
            &base,
            now,
            Some("m2"),
            "LYD",
            amount("50000")
        ));
        let scheduled = rule(json!({ "returnCode": "LTR" }));
        assert!(!rule_matches(
            &scheduled,
            now,
            Some("m1"),
            "LYD",
            amount("50000")
        ));
        let future = DateTime::parse_from_rfc3339("2025-12-31T23:59:59Z")
            .expect("date")
            .with_timezone(&Utc);
        assert!(!rule_matches(
            &base,
            future,
            Some("m1"),
            "LYD",
            amount("50000")
        ));
    }

    #[test]
    fn scheduled_returns_are_never_drafted_per_attempt() {
        assert!(is_scheduled_return_rule(&json!({ "returnCode": "LTR" })));
        assert!(!is_scheduled_return_rule(&json!({ "returnCode": "" })));
        assert!(!is_scheduled_return_rule(&json!({})));
    }

    #[test]
    fn the_report_code_follows_the_report_type() {
        assert_eq!(report_code_for("SUSPICIOUS_ACTIVITY"), Some("STR"));
        assert_eq!(report_code_for("LARGE_TRANSACTION"), Some("LTR"));
        assert_eq!(report_code_for("PERIODIC_RETURN"), None);
    }

    #[test]
    fn the_payload_has_the_typescript_shape_and_four_place_amount() {
        let payload = build_payload(
            &rule(json!({ "currencies": ["LYD"] })),
            "attempt-1",
            Some("merchant-1"),
            amount("50000"),
            "LYD",
            DateTime::parse_from_rfc3339("2026-11-30T10:00:00.123Z")
                .expect("date")
                .with_timezone(&Utc),
        );
        assert_eq!(payload["ruleId"], json!(Uuid::nil().to_string()));
        assert_eq!(payload["reportType"], json!("SUSPICIOUS_ACTIVITY"));
        assert_eq!(payload["attemptId"], json!("attempt-1"));
        assert_eq!(payload["merchantId"], json!("merchant-1"));
        assert_eq!(payload["amount"], json!("50000.0000"));
        assert_eq!(payload["attemptStatus"], json!("SUCCEEDED"));
        assert_eq!(payload["internalOnly"], json!(true));
        assert_eq!(payload["generatedAt"], json!("2026-11-30T10:00:00.123Z"));
    }

    #[test]
    fn formats_are_filtered_to_the_output_enum() {
        assert_eq!(
            normalise_formats(&["xml".to_owned(), "PDF".to_owned(), "XLSX".to_owned()]),
            vec!["XML".to_owned(), "XLSX".to_owned()]
        );
    }

    #[test]
    fn an_evaluation_outside_a_runtime_logs_and_returns() {
        // `try_current` fails in a plain test; the port must neither panic nor block the caller.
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
        let evaluator = PgReportingEvaluator::from_process_env(pool);
        evaluator.evaluate(
            "00000000-0000-0000-0000-000000000000",
            None,
            amount("1"),
            "LYD",
        );
    }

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

    fn test_generator(pool: PgPool) -> Arc<BaselineReportOutputGenerator> {
        let mut keys = std::collections::BTreeMap::new();
        keys.insert(
            "KMS_MASTER_KEY".to_owned(),
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_owned(),
        );
        Arc::new(BaselineReportOutputGenerator::new(
            pool,
            pg_crypto::vault::EnvironmentKeyResolver::from_map(keys),
        ))
    }

    #[tokio::test]
    async fn a_terminal_settlement_drafts_once_and_a_repeat_does_not_duplicate() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let rule_id = Uuid::now_v7();
        let attempt_id = Uuid::now_v7().to_string();
        let source_reference = format!("test-reporting-evaluator-{rule_id}");
        sqlx::query(
            "INSERT INTO reporting_rules (
                id, created_at, updated_at, authority, report_type, threshold_amount,
                window_seconds, currency, conditions, source_reference, status, effective_from,
                required_output_formats
             ) VALUES (
                $1::uuid, now(), now(), 'CBL', 'LARGE_TRANSACTION'::\"ReportingType\", 1.0000,
                NULL, 'TST', '{}'::jsonb, $2, 'PROVISIONAL'::\"ReportingRuleStatus\",
                '2020-01-01 00:00:00', ARRAY[]::\"ReportOutputFormat\"[]
             )",
        )
        .bind(rule_id)
        .bind(&source_reference)
        .execute(&pool)
        .await
        .expect("insert test rule");
        clear_rules_cache();
        let generator = test_generator(pool.clone());
        let evaluator = PgReportingEvaluator::new(pool.clone(), generator.clone());
        let first = evaluator
            .evaluate_attempt(&attempt_id, Some("test-merchant"), amount("100"), "TST")
            .await
            .expect("first evaluation");
        assert!(first.created.iter().any(|id| *id != Uuid::nil()));
        let period_key = format!("attempt:{attempt_id}:{rule_id}");
        let report_id: Uuid =
            sqlx::query_scalar("SELECT id FROM regulatory_reports WHERE period_key = $1 LIMIT 1")
                .bind(&period_key)
                .fetch_one(&pool)
                .await
                .expect("the draft exists");
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM regulatory_reports WHERE period_key = $1")
                .bind(&period_key)
                .fetch_one(&pool)
                .await
                .expect("count drafts");
        assert_eq!(count, 1, "the first evaluation creates exactly one draft");
        let second = evaluator
            .evaluate_attempt(&attempt_id, Some("test-merchant"), amount("100"), "TST")
            .await
            .expect("second evaluation");
        assert!(second.skipped.contains(&rule_id));
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM regulatory_reports WHERE period_key = $1")
                .bind(&period_key)
                .fetch_one(&pool)
                .await
                .expect("count drafts");
        assert_eq!(count, 1, "a duplicate event does not duplicate the draft");
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_log
              WHERE action = 'REGULATORY_REPORT_DRAFTED' AND entity_id = $1",
        )
        .bind(report_id.to_string())
        .fetch_one(&pool)
        .await
        .expect("count audits");
        assert_eq!(audit_count, 1, "the draft is audited once");
        let ciphertext: String =
            sqlx::query_scalar("SELECT payload_ciphertext FROM regulatory_reports WHERE id = $1")
                .bind(report_id)
                .fetch_one(&pool)
                .await
                .expect("payload");
        let plaintext = generator
            .payload_cipher()
            .decrypt(&ciphertext)
            .expect("payload decrypts");
        let payload: Value = serde_json::from_str(&plaintext).expect("payload json");
        assert_eq!(payload["ruleId"], json!(rule_id.to_string()));
        assert_eq!(payload["attemptId"], json!(attempt_id));
        assert_eq!(payload["amount"], json!("100.0000"));
        assert_eq!(payload["attemptStatus"], json!("SUCCEEDED"));
        let _ = sqlx::query("DELETE FROM reporting_rules WHERE id = $1")
            .bind(rule_id)
            .execute(&pool)
            .await;
    }

    #[tokio::test]
    async fn a_database_failure_is_returned_and_never_writes_money_state() {
        clear_rules_cache();
        let pool = PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(300))
            .connect_lazy("postgresql://pgw_app:unused@127.0.0.1:1/unused?connect_timeout=1")
            .expect("lazy pool");
        let evaluator = PgReportingEvaluator::new(pool.clone(), test_generator(pool));
        let result = evaluator
            .evaluate_attempt(
                "00000000-0000-0000-0000-000000000000",
                None,
                amount("100"),
                "LYD",
            )
            .await;
        assert!(
            result.is_err(),
            "a reporting failure is surfaced to the task"
        );
    }
}
