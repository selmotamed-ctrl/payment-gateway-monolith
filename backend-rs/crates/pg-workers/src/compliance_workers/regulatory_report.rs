//! Scheduled regulatory returns (AUTO-16, decision D3): draft automatically, never file.
//!
//! Port of `engine/workers/RegulatoryReportWorker.ts` and `engine/workers/regulatory/periods.ts`
//! (periods are re-exported by `pg-compliance::periods`).
//!
//! The catalogue is DATA: every `reporting_rules` row whose `conditions` carries a `returnCode` is
//! a scheduled return.
//!
//! - `period` `MONTHLY` / `QUARTERLY` / `ANNUAL`: one `DRAFT` per CLOSED period (boundaries are
//!   local midnights in `Africa/Tripoli`), idempotent per `(report_code, period_key)` through the
//!   partial unique index and `ON CONFLICT DO NOTHING`, with `due_at = period end + dueDays`.
//!   Only the most recent `max_periods` closed periods are considered and a period that starts
//!   before the rule's effective LOCAL date is skipped.
//! - `batch: "BUSINESS_DAY"` (`LTR`): one `DRAFT` per complete business-day batch (a Thursday batch
//!   also holds the weekend), with every successful attempt at or above the rule's threshold, due
//!   the end of the next business day. A batch without a transaction produces no report.
//!
//! Nothing here files anything. The report is `DRAFT`, confidential, the payload is encrypted with
//! its SHA-256, the MLRO/COMPLIANCE queue is told with a stable `report-drafted:<id>:<user>` event
//! id, and the audit row `REGULATORY_REPORT_DRAFTED` is written in the same transaction. The
//! `DeadlineWorker` `reports` rule watches the due date. The XML/XLSX generation is an injected
//! [`ReportOutputGenerator`]; without one the draft is complete but must be exported by a person.
//!
//! The worker is a cluster singleton and runs hourly.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use pg_compliance::periods::{
    business_day_batches, closed_periods, due_after_batch, due_after_period, local_date,
    BusinessCalendar, ReportPeriod, ReturnPeriod, DEFAULT_BUSINESS_TIME_ZONE,
};
use pg_types::generated::enums::NotificationLang;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::cases::{write_system_audit, SystemAudit};
use crate::notices::{queue_notice, NoticeAddressCipher, QueueNoticeInput};
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

use super::common::sanitize_error_message;
use super::notify::regulatory_report_drafted_notice;
use super::regulatory_payloads::{
    build_annual_aml_return, build_large_transaction_batch, build_monthly_payment_return,
    build_quarterly_aml_return, PeriodRange, ReportPayloadBody,
};

/// The TypeScript worker name.
pub const WORKER_NAME: &str = "RegulatoryReportWorker";

/// The staff queue told about a new draft.
pub const REPORT_DRAFT_ROLES: [&str; 2] = ["MLRO", "COMPLIANCE"];

/// Default interval (`WORKER_REGULATORY_REPORT_INTERVAL_MS`): one hour.
pub const DEFAULT_INTERVAL_MS: u64 = 60 * 60 * 1_000;
/// `REGULATORY_REPORT_MAX_PERIODS` default.
pub const DEFAULT_MAX_PERIODS: usize = 2;
/// `REGULATORY_REPORT_MAX_BATCHES` default (not exposed by the TS env schema; the worker uses 3).
pub const DEFAULT_MAX_BATCHES: usize = 3;
/// `REGULATORY_REPORT_MAX_BATCH_LINES` default.
pub const DEFAULT_MAX_BATCH_LINES: usize = 5_000;

/// Encrypts the plaintext payload for `regulatory_reports.payload_ciphertext`.
pub trait ReportPayloadCipher: Send + Sync {
    fn encrypt(&self, plaintext: &str) -> Result<String, WorkerError>;
}

/// `pgos1` payload envelope (`pg-objstore`), with the metadata needed to decrypt it later.
///
/// The TypeScript worker seals the payload with the `reporting-payload` Vault key. The Rust port
/// defaults to the shared `pgos1` object envelope (the coordinator's instruction); the
/// [`VaultReportPayloadCipher`] below keeps byte-compatible `Vault` ciphertext for a mixed
/// deployment. This is DEV-081.
pub struct Pgos1ReportPayloadCipher {
    keyring: pg_objstore::KekKeyring,
    chunk_size: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Pgos1Envelope {
    v: u32,
    object_id: Uuid,
    metadata: pg_objstore::ObjectCryptoMetadata,
    /// Standard base64 of the `pgos1` stream.
    stream: String,
}

impl Pgos1ReportPayloadCipher {
    #[must_use]
    pub fn new(keyring: pg_objstore::KekKeyring, chunk_size: Option<usize>) -> Self {
        Self {
            keyring,
            chunk_size,
        }
    }

    #[must_use]
    pub fn envelope_prefix() -> &'static str {
        "pgos1:"
    }

    pub fn decrypt(&self, ciphertext: &str) -> Result<String, WorkerError> {
        let encoded = ciphertext
            .strip_prefix(Self::envelope_prefix())
            .ok_or_else(|| {
                WorkerError::Failed("report payload is not a pgos1 envelope".to_owned())
            })?;
        let envelope: Pgos1Envelope = serde_json::from_str(encoded)
            .map_err(|_| WorkerError::Failed("report payload envelope is malformed".to_owned()))?;
        let stream = pg_crypto::decode_base64_strict(&envelope.stream)
            .map_err(|_| WorkerError::Failed("report payload stream is not base64".to_owned()))?;
        let plaintext = pg_objstore::decrypt_pgos1(
            envelope.object_id,
            &stream,
            &self.keyring,
            &envelope.metadata,
        )
        .map_err(|_| WorkerError::Failed("report payload could not be decrypted".to_owned()))?;
        String::from_utf8(plaintext)
            .map_err(|_| WorkerError::Failed("report payload is not UTF-8".to_owned()))
    }
}

impl ReportPayloadCipher for Pgos1ReportPayloadCipher {
    fn encrypt(&self, plaintext: &str) -> Result<String, WorkerError> {
        let object_id = Uuid::now_v7();
        let (stream, metadata) = pg_objstore::seal_pgos1(
            object_id,
            plaintext.as_bytes(),
            &self.keyring,
            self.chunk_size,
        )
        .map_err(|_| WorkerError::Failed("report payload could not be encrypted".to_owned()))?;
        let envelope = Pgos1Envelope {
            v: 1,
            object_id,
            metadata,
            stream: pg_crypto::encode_output(&stream, pg_crypto::OutputEncoding::Base64),
        };
        let encoded = serde_json::to_string(&envelope)
            .map_err(|_| WorkerError::Failed("report payload envelope failed".to_owned()))?;
        Ok(format!("{}{}", Self::envelope_prefix(), encoded))
    }
}

/// `VaultContextCipher(vault, "reporting-payload")` parity option.
pub struct VaultReportPayloadCipher {
    vault: pg_crypto::Vault<pg_crypto::vault::EnvironmentKeyResolver>,
    key_id: String,
}

impl VaultReportPayloadCipher {
    /// Builds the `reporting-payload` cipher from a caller-supplied key resolver.
    #[must_use]
    pub fn new(resolver: pg_crypto::vault::EnvironmentKeyResolver) -> Self {
        Self {
            vault: pg_crypto::Vault::new(resolver),
            key_id: "reporting-payload".to_owned(),
        }
    }

    #[must_use]
    pub fn with_key_id(mut self, key_id: impl Into<String>) -> Self {
        self.key_id = key_id.into();
        self
    }

    /// Opens a payload this cipher sealed (the worker's `open` side; the trait only seals).
    pub fn decrypt(&self, ciphertext: &str) -> Result<String, WorkerError> {
        self.vault
            .decrypt_secret(ciphertext)
            .map_err(|_| WorkerError::Failed("report payload could not be decrypted".to_owned()))
    }
}

impl ReportPayloadCipher for VaultReportPayloadCipher {
    fn encrypt(&self, plaintext: &str) -> Result<String, WorkerError> {
        self.vault
            .encrypt_secret(plaintext, &self.key_id)
            .map_err(|_| WorkerError::Failed("report payload could not be encrypted".to_owned()))
    }
}

/// The data one generation call receives.
pub struct ReportGenerationInput<'a> {
    pub report_id: Uuid,
    pub report_type: &'a str,
    pub report_code: &'a str,
    pub authority: &'a str,
    pub subject_type: &'a str,
    pub subject_id: &'a str,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub period_key: &'a str,
    pub due_at: DateTime<Utc>,
    pub required_output_formats: &'a [String],
    pub payload: &'a Value,
    pub rule_id: Uuid,
}

/// Generates the XML/XLSX outputs of a draft (`ReportGenerationService`).
#[async_trait]
pub trait ReportOutputGenerator: Send + Sync {
    async fn generate(&self, input: &ReportGenerationInput<'_>) -> Result<(), WorkerError>;
}

/// `RegulatoryReportWorkerDeps` (configuration half).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegulatoryReportConfig {
    pub interval_ms: u64,
    pub max_periods: usize,
    pub max_batches: usize,
    pub max_batch_lines: usize,
    /// Restricts the worker to these rules (tests that share a database).
    pub rule_ids: Option<Vec<Uuid>>,
    /// `Africa/Tripoli` only: the compliance period helpers use the fixed UTC+2 Libya offset.
    pub time_zone: String,
}

impl Default for RegulatoryReportConfig {
    fn default() -> Self {
        Self {
            interval_ms: DEFAULT_INTERVAL_MS,
            max_periods: DEFAULT_MAX_PERIODS,
            max_batches: DEFAULT_MAX_BATCHES,
            max_batch_lines: DEFAULT_MAX_BATCH_LINES,
            rule_ids: None,
            time_zone: DEFAULT_BUSINESS_TIME_ZONE.to_owned(),
        }
    }
}

/// What one tick did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegulatoryReportSummary {
    pub created: u64,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone)]
struct ScheduledRule {
    id: Uuid,
    authority: String,
    report_type: String,
    threshold_amount: Option<String>,
    currency: String,
    conditions: Value,
    source_reference: Option<String>,
    status: String,
    effective_from: NaiveDateTime,
    required_output_formats: Vec<String>,
}

impl ScheduledRule {
    fn return_code(&self) -> Option<&str> {
        self.conditions.get("returnCode").and_then(Value::as_str)
    }

    fn batch(&self) -> Option<&str> {
        self.conditions.get("batch").and_then(Value::as_str)
    }

    fn period(&self) -> Option<&str> {
        self.conditions.get("period").and_then(Value::as_str)
    }

    fn due_days(&self) -> i64 {
        match self.conditions.get("dueDays") {
            Some(Value::Number(number)) => number.as_i64().unwrap_or(0),
            Some(Value::String(text)) => text.trim().parse::<i64>().unwrap_or(0),
            _ => 0,
        }
    }
}

/// AUTO-16: drafts the scheduled CBL returns; nothing is filed.
pub struct RegulatoryReportWorker {
    pool: PgPool,
    config: RegulatoryReportConfig,
    cipher: Option<Arc<dyn ReportPayloadCipher>>,
    generator: Option<Arc<dyn ReportOutputGenerator>>,
    notice_cipher: Option<Arc<dyn NoticeAddressCipher>>,
    /// The `jurisdictions`/`business_calendar` registry (`F2.3`): its holidays and business
    /// weekdays are merged with the `calendar.holidays` platform setting.
    policy: Option<Arc<crate::policy_registry::PolicyRegistry>>,
    /// Staff recipients by role list for one tick (one lookup per drafted report otherwise).
    staff_cache: crate::lifecycle_workers::TickStaffCache,
}

impl RegulatoryReportWorker {
    pub fn new(
        pool: PgPool,
        config: RegulatoryReportConfig,
        cipher: Option<Arc<dyn ReportPayloadCipher>>,
        generator: Option<Arc<dyn ReportOutputGenerator>>,
        notice_cipher: Option<Arc<dyn NoticeAddressCipher>>,
    ) -> Self {
        Self {
            pool,
            config,
            cipher,
            generator,
            notice_cipher,
            policy: None,
            staff_cache: crate::lifecycle_workers::TickStaffCache::new(),
        }
    }

    /// Attaches the runtime policy registry.
    #[must_use]
    pub fn with_policy(
        mut self,
        policy: Option<Arc<crate::policy_registry::PolicyRegistry>>,
    ) -> Self {
        self.policy = policy;
        self
    }

    pub async fn tick_once(&self) -> Result<RegulatoryReportSummary, WorkerError> {
        self.staff_cache.clear();
        let Some(cipher) = self.cipher.as_ref() else {
            return Err(WorkerError::Failed(
                "RegulatoryReportWorker: report payload cipher is not configured".to_owned(),
            ));
        };
        if self.config.time_zone != DEFAULT_BUSINESS_TIME_ZONE {
            return Err(WorkerError::Failed(format!(
                "RegulatoryReportWorker: time zone {} is not supported; only {DEFAULT_BUSINESS_TIME_ZONE} is",
                self.config.time_zone
            )));
        }
        let now = Utc::now();
        let rules = self.load_rules(now).await?;
        let needs_holidays = rules
            .iter()
            .any(|rule| rule.batch() == Some("BUSINESS_DAY"));
        let holidays = if needs_holidays {
            self.load_holidays().await?
        } else {
            BTreeSet::new()
        };
        let mut calendar = BusinessCalendar::new().with_holidays(holidays);
        if let Some(policy) = self.policy.as_deref() {
            // The jurisdictions table wins over the fixed Libyan default: a deployment that moved
            // its business week sees it here without a redeploy.
            let jurisdiction = policy.default_jurisdiction().code.clone();
            calendar.business_weekdays = policy.business_weekday_mask(&jurisdiction);
            calendar
                .holidays
                .extend(policy.holiday_texts(&jurisdiction));
        }
        let mut summary = RegulatoryReportSummary::default();
        for rule in &rules {
            let periods = self.periods_of(rule, now, &calendar);
            for period in periods {
                if local_date(period.start) < local_date(rule.effective_from.and_utc()) {
                    continue;
                }
                match self
                    .draft(rule, &period, now, &calendar, cipher.as_ref())
                    .await
                {
                    Ok(created) => summary.created += created,
                    Err(error) => {
                        let code = rule.return_code().unwrap_or("UNKNOWN");
                        let message = sanitize_error_message(&error.to_string());
                        summary.errors.push(format!("{code}: {message}"));
                        error!(%code, error = %message, "RegulatoryReportWorker: rule failed");
                    }
                }
            }
        }
        if summary.created > 0 {
            info!(
                created = summary.created,
                "RegulatoryReportWorker: drafts created"
            );
        }
        if let Some(first) = summary.errors.first() {
            return Err(WorkerError::Failed(format!(
                "regulatory rules failed ({first}; {} rule error(s))",
                summary.errors.len()
            )));
        }
        Ok(summary)
    }

    async fn load_rules(&self, now: DateTime<Utc>) -> Result<Vec<ScheduledRule>, WorkerError> {
        let scoped = self
            .config
            .rule_ids
            .as_ref()
            .is_some_and(|ids| !ids.is_empty());
        let sql = if scoped {
            "SELECT id::text AS id, authority, report_type::text AS report_type,
                    threshold_amount::text AS threshold_amount, currency, conditions,
                    source_reference, status::text AS status, effective_from,
                    required_output_formats::text[] AS required_output_formats
               FROM reporting_rules
              WHERE conditions ? 'returnCode' AND effective_from <= $1
                AND (effective_to IS NULL OR effective_to >= $1)
                AND id::text = ANY($2::text[])
              ORDER BY effective_from ASC, id ASC"
        } else {
            "SELECT id::text AS id, authority, report_type::text AS report_type,
                    threshold_amount::text AS threshold_amount, currency, conditions,
                    source_reference, status::text AS status, effective_from,
                    required_output_formats::text[] AS required_output_formats
               FROM reporting_rules
              WHERE conditions ? 'returnCode' AND effective_from <= $1
                AND (effective_to IS NULL OR effective_to >= $1)
              ORDER BY effective_from ASC, id ASC"
        };
        let mut query = sqlx::query(sql).bind(now.naive_utc());
        if scoped {
            let ids: Vec<String> = self
                .config
                .rule_ids
                .as_ref()
                .map(|ids| ids.iter().map(Uuid::to_string).collect())
                .unwrap_or_default();
            query = query.bind(ids);
        }
        let rows = query
            .fetch_all(&self.pool)
            .await
            .map_err(|error| WorkerError::Failed(format!("regulatory rules: {error}")))?;
        let mut rules = Vec::with_capacity(rows.len());
        for row in &rows {
            let id: String = row
                .try_get("id")
                .map_err(|error| WorkerError::Failed(format!("regulatory rules: {error}")))?;
            let required: Option<Vec<String>> = row
                .try_get("required_output_formats")
                .map_err(|error| WorkerError::Failed(format!("regulatory rules: {error}")))?;
            rules.push(ScheduledRule {
                id: Uuid::parse_str(&id).map_err(|_| {
                    WorkerError::Failed("regulatory rule id is not a UUID".to_owned())
                })?,
                authority: row
                    .try_get("authority")
                    .map_err(|error| WorkerError::Failed(format!("regulatory rules: {error}")))?,
                report_type: row
                    .try_get("report_type")
                    .map_err(|error| WorkerError::Failed(format!("regulatory rules: {error}")))?,
                threshold_amount: row
                    .try_get("threshold_amount")
                    .map_err(|error| WorkerError::Failed(format!("regulatory rules: {error}")))?,
                currency: row
                    .try_get::<String, _>("currency")
                    .map_err(|error| WorkerError::Failed(format!("regulatory rules: {error}")))?
                    .trim()
                    .to_owned(),
                conditions: row
                    .try_get("conditions")
                    .map_err(|error| WorkerError::Failed(format!("regulatory rules: {error}")))?,
                source_reference: row
                    .try_get("source_reference")
                    .map_err(|error| WorkerError::Failed(format!("regulatory rules: {error}")))?,
                status: row
                    .try_get("status")
                    .map_err(|error| WorkerError::Failed(format!("regulatory rules: {error}")))?,
                effective_from: row
                    .try_get("effective_from")
                    .map_err(|error| WorkerError::Failed(format!("regulatory rules: {error}")))?,
                required_output_formats: required.unwrap_or_default(),
            });
        }
        Ok(rules)
    }

    async fn load_holidays(&self) -> Result<BTreeSet<String>, WorkerError> {
        let value: Option<Value> = sqlx::query_scalar(
            "SELECT value_json FROM platform_settings
              WHERE key = 'calendar.holidays' AND scope = 'PLATFORM' AND effective_from <= now()
              ORDER BY version DESC LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("regulatory holidays: {error}")))?;
        Ok(parse_holidays(value.as_ref()))
    }

    fn periods_of(
        &self,
        rule: &ScheduledRule,
        now: DateTime<Utc>,
        calendar: &BusinessCalendar,
    ) -> Vec<ReportPeriod> {
        if rule.batch() == Some("BUSINESS_DAY") {
            return business_day_batches(now, self.config.max_batches.max(1), calendar);
        }
        let period = match rule.period() {
            Some("MONTHLY") => ReturnPeriod::Monthly,
            Some("QUARTERLY") => ReturnPeriod::Quarterly,
            Some("ANNUAL") => ReturnPeriod::Annual,
            _ => return Vec::new(),
        };
        closed_periods(period, now, self.config.max_periods.max(1))
    }

    async fn draft(
        &self,
        rule: &ScheduledRule,
        period: &ReportPeriod,
        now: DateTime<Utc>,
        calendar: &BusinessCalendar,
        cipher: &dyn ReportPayloadCipher,
    ) -> Result<u64, WorkerError> {
        let Some(code) = rule.return_code().map(str::to_owned) else {
            return Ok(0);
        };
        let exists: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM regulatory_reports WHERE report_code = $1 AND period_key = $2 LIMIT 1",
        )
        .bind(&code)
        .bind(&period.key)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("regulatory draft: {error}")))?;
        if exists.is_some() {
            return Ok(0);
        }
        let range = PeriodRange {
            start: period.start,
            end: period.end,
        };
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|error| WorkerError::Failed(format!("regulatory draft: {error}")))?;
        let body: ReportPayloadBody;
        let due_at: DateTime<Utc>;
        if rule.batch() == Some("BUSINESS_DAY") {
            let built = build_large_transaction_batch(
                &mut conn,
                range,
                rule.threshold_amount.as_deref().unwrap_or("0"),
                &rule.currency,
                self.config.max_batch_lines.max(1),
            )
            .await?;
            let transaction_count = built
                .sections
                .get("transactionCount")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if transaction_count == 0 {
                return Ok(0);
            }
            body = built;
            due_at = due_after_batch(period.end, calendar).unwrap_or(period.end);
        } else {
            body = match rule.period() {
                Some("MONTHLY") => build_monthly_payment_return(&mut conn, range).await?,
                Some("QUARTERLY") => build_quarterly_aml_return(&mut conn, range).await?,
                Some("ANNUAL") => build_annual_aml_return(&mut conn, range).await?,
                _ => return Ok(0),
            };
            due_at = due_after_period(period.end, rule.due_days()).unwrap_or(period.end);
        }
        drop(conn);
        let payload = json!({
            "schemaVersion": 1,
            "returnCode": code.clone(),
            "ruleId": rule.id,
            "sourceReference": rule.source_reference.clone(),
            "provisional": rule.status != "CONFIRMED",
            "period": {
                "key": period.key.clone(),
                "start": iso(period.start),
                "end": iso(period.end),
                "timeZone": self.config.time_zone.clone(),
            },
            "dueAt": iso(due_at),
            "generatedAt": iso(now),
            "sections": body.sections,
            "pending": body.pending,
        });
        let plaintext = serde_json::to_string(&payload).map_err(|_| {
            WorkerError::Failed("regulatory payload serialisation failed".to_owned())
        })?;
        let payload_sha256 = pg_crypto::sha256_hex(plaintext.as_bytes());
        let payload_ciphertext = cipher.encrypt(&plaintext)?;
        let fallback: Vec<String> = match code.as_str() {
            "STR" => vec!["XML".to_owned()],
            "LTR" => vec!["XML".to_owned(), "XLSX".to_owned()],
            "INC" => vec!["DOCX".to_owned()],
            "PSP-M" | "AML-Q" | "AML-A" => vec!["XLSX".to_owned()],
            _ => Vec::new(),
        };
        let formats = if rule.required_output_formats.is_empty() {
            fallback
        } else {
            rule.required_output_formats.clone()
        };
        let formats_csv = formats.join(",");
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("regulatory draft: {error}")))?;
        let inserted: Option<String> = sqlx::query_scalar(
            "INSERT INTO regulatory_reports (
                id, created_at, updated_at, report_type, authority, subject_type, subject_id,
                period_start, period_end, status, payload_ciphertext, payload_sha256, confidential,
                due_at, report_code, period_key, required_output_formats
             ) VALUES (gen_random_uuid(), $1, $1, $2::\"ReportingType\", $3, 'REPORTING_RULE', $4,
                       $5, $6, 'DRAFT'::\"RegulatoryReportStatus\", $7, $8, true, $9, $10, $11,
                       CASE WHEN $12 = '' THEN ARRAY[]::\"ReportOutputFormat\"[]
                            ELSE string_to_array($12, ',')::\"ReportOutputFormat\"[] END)
             ON CONFLICT (report_code, period_key)
               WHERE report_code IS NOT NULL AND period_key IS NOT NULL
               DO NOTHING
             RETURNING id::text",
        )
        .bind(now.naive_utc())
        .bind(&rule.report_type)
        .bind(&rule.authority)
        .bind(rule.id.to_string())
        .bind(period.start.naive_utc())
        .bind(period.end.naive_utc())
        .bind(&payload_ciphertext)
        .bind(&payload_sha256)
        .bind(due_at.naive_utc())
        .bind(&code)
        .bind(&period.key)
        .bind(&formats_csv)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("regulatory draft: {error}")))?;
        let Some(report_id) = inserted else {
            tx.commit()
                .await
                .map_err(|error| WorkerError::Failed(format!("regulatory draft: {error}")))?;
            return Ok(0);
        };
        let report_uuid = Uuid::parse_str(&report_id)
            .map_err(|_| WorkerError::Failed("regulatory report id is not a UUID".to_owned()))?;
        write_system_audit(
            &mut tx,
            &SystemAudit::new(
                "REGULATORY_REPORT_DRAFTED",
                "REGULATORY_REPORT",
                &report_id,
                json!({}),
                json!({
                    "returnCode": code,
                    "periodKey": period.key,
                    "dueAt": iso(due_at),
                    "payloadSha256": payload_sha256,
                    "requiredOutputFormats": formats,
                    "provisionalRule": rule.status != "CONFIRMED",
                }),
            ),
        )
        .await?;
        let recipients = self
            .staff_cache
            .get(&mut tx, &REPORT_DRAFT_ROLES, &[])
            .await?;
        let definition = regulatory_report_drafted_notice();
        for user_id in recipients {
            let event_key = format!("report-drafted:{report_id}:{user_id}");
            queue_notice(
                &mut tx,
                &QueueNoticeInput {
                    definition: &definition,
                    event_key: &event_key,
                    payload: json!({
                        "returnCode": code,
                        "periodKey": period.key,
                        "dueAt": due_at.format("%Y-%m-%d").to_string(),
                    }),
                    user_id: Some(user_id),
                    merchant_id: None,
                    channels: None,
                    lang: NotificationLang::En,
                    cipher: self.notice_cipher.as_deref(),
                    merchant_cache: None,
                },
            )
            .await?;
        }
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("regulatory draft: {error}")))?;
        if let Some(generator) = self.generator.as_ref() {
            let subject_id = rule.id.to_string();
            let input = ReportGenerationInput {
                report_id: report_uuid,
                report_type: &rule.report_type,
                report_code: &code,
                authority: &rule.authority,
                subject_type: "REPORTING_RULE",
                subject_id: &subject_id,
                period_start: period.start,
                period_end: period.end,
                period_key: &period.key,
                due_at,
                required_output_formats: &formats,
                payload: &payload,
                rule_id: rule.id,
            };
            if let Err(error) = generator.generate(&input).await {
                error!(
                    report = %report_id,
                    error = %sanitize_error_message(&error.to_string()),
                    "RegulatoryReportWorker: output generation failed"
                );
                self.audit_generation_failed(&report_id, &code, &error)
                    .await;
            }
        } else {
            warn!(
                report = %report_id,
                "RegulatoryReportWorker: no output generator configured; the draft needs a manual export"
            );
        }
        Ok(1)
    }

    async fn audit_generation_failed(&self, report_id: &str, code: &str, error: &WorkerError) {
        let mut tx = match self.pool.begin().await {
            Ok(tx) => tx,
            Err(_) => return,
        };
        let _ = write_system_audit(
            &mut tx,
            &SystemAudit::new(
                "REGULATORY_REPORT_OUTPUT_GENERATION_FAILED",
                "REGULATORY_REPORT",
                report_id,
                json!({}),
                json!({ "returnCode": code, "error": sanitize_error_message(&error.to_string()) }),
            ),
        )
        .await;
        let _ = tx.commit().await;
    }
}

/// `parseHolidays`: a `YYYY-MM-DD` array or `{ holidays: [...] }`; malformed dates are ignored.
#[must_use]
pub fn parse_holidays(value: Option<&Value>) -> BTreeSet<String> {
    let entries = match value {
        Some(Value::Array(entries)) => entries.as_slice(),
        Some(Value::Object(object)) => match object.get("holidays") {
            Some(Value::Array(entries)) => entries.as_slice(),
            _ => &[],
        },
        _ => &[],
    };
    entries
        .iter()
        .filter_map(Value::as_str)
        .filter(|entry| NaiveDate::parse_from_str(entry, "%Y-%m-%d").is_ok())
        .map(str::to_owned)
        .collect()
}

fn iso(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[async_trait]
impl Worker for RegulatoryReportWorker {
    fn name(&self) -> &'static str {
        WORKER_NAME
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
        let summary = self.tick_once().await?;
        if summary.created == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(summary.created))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_pool() -> Option<PgPool> {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .ok()?;
        let attempt = async {
            PgPool::connect(&url)
                .await
                .map_err(|error| error.to_string())
        };
        match tokio::time::timeout(std::time::Duration::from_secs(2), attempt).await {
            Ok(Ok(pool)) => Some(pool),
            _ => {
                eprintln!("skip: PostgreSQL not reachable");
                None
            }
        }
    }

    #[tokio::test]
    async fn reporting_rules_load_when_a_database_is_available() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let worker =
            RegulatoryReportWorker::new(pool, RegulatoryReportConfig::default(), None, None, None);
        let rules = worker.load_rules(Utc::now()).await.expect("rules load");
        for rule in rules {
            assert!(rule.return_code().is_some());
        }
    }

    #[test]
    fn holidays_accept_both_shapes_and_ignore_garbage() {
        let array = json!(["2026-01-01", "not-a-date", 4]);
        assert_eq!(
            parse_holidays(Some(&array)),
            BTreeSet::from(["2026-01-01".to_owned()])
        );
        let object = json!({"holidays": ["2026-12-24"]});
        assert_eq!(
            parse_holidays(Some(&object)),
            BTreeSet::from(["2026-12-24".to_owned()])
        );
        assert!(parse_holidays(None).is_empty());
    }

    #[test]
    fn the_defaults_match_the_typescript_worker() {
        let config = RegulatoryReportConfig::default();
        assert_eq!(config.interval_ms, 60 * 60 * 1_000);
        assert_eq!(config.max_periods, 2);
        assert_eq!(config.max_batches, 3);
        assert_eq!(config.max_batch_lines, 5_000);
        assert_eq!(config.time_zone, DEFAULT_BUSINESS_TIME_ZONE);
        assert!(config.rule_ids.is_none());
    }

    #[test]
    fn the_staff_queue_is_mlro_and_compliance() {
        assert_eq!(REPORT_DRAFT_ROLES, ["MLRO", "COMPLIANCE"]);
    }

    #[test]
    fn the_pgos1_envelope_prefix_is_stable() {
        assert_eq!(Pgos1ReportPayloadCipher::envelope_prefix(), "pgos1:");
    }

    #[test]
    fn the_vault_cipher_seals_and_opens_the_reporting_payload_key() {
        let key = pg_crypto::encode_output(&[7_u8; 32], pg_crypto::OutputEncoding::Base64);
        let mut env = std::collections::BTreeMap::new();
        env.insert(
            "KMS_KEYS_JSON".to_owned(),
            format!(r#"{{"reporting-payload":"{key}"}}"#),
        );
        let cipher =
            VaultReportPayloadCipher::new(pg_crypto::vault::EnvironmentKeyResolver::from_map(env));
        let sealed = cipher.encrypt("{\"sections\":{}}").expect("seal");
        assert!(sealed.starts_with("reporting-payload:"));
        assert_eq!(sealed.split(':').count(), 4);
        assert_eq!(cipher.decrypt(&sealed).expect("open"), "{\"sections\":{}}");
        assert!(cipher.decrypt("not-a-vault-payload").is_err());
    }
}
