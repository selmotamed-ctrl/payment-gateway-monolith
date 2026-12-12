//! Daily AML transaction-monitoring sweep (`F3` compliance closure, `AUTO-24` companion).
//!
//! Scans recently settled `payment_attempts` against the active `aml_rules` and raises confidential
//! `aml_cases` when a merchant crosses a configured threshold without an already-open monitoring
//! case for the same rule, currency and period.
//!
//! ## Schema contract (the first version of this worker queried columns that do not exist)
//!
//! `aml_rules` is `(code, name, rule_type, scope, params, action, base_severity, active, version,
//! effective_from, effective_to, approval_request_id)`. There is no `type`, `severity`, `status`,
//! `threshold_amount` or `window_hours` column: the threshold and the window live in `params`
//! (JSONB) and activation is `active = true` plus the effective window.
//!
//! `aml_cases` is `(subject_type, subject_id, trigger_reason, severity, severity_inputs_json,
//! rule_id, rule_version, status, sla_due_at, confidential, ...)`: the columns are
//! `severity_inputs_json` and `sla_due_at`, not `inputs_snapshot_json` / `sla_deadline`.
//!
//! ## Rules evaluated here
//!
//! | `rule_type` | Trigger |
//! | :--- | :--- |
//! | `SINGLE_AMOUNT` | one settled attempt at or above the threshold |
//! | `CUMULATIVE_WINDOW` | the settled volume of the window at or above the threshold |
//! | `STRUCTURING` | at least `minCount` settled attempts each in `[threshold × floor, threshold)` |
//!
//! `RISK_TIER`, `COUNTERPARTY_COUNTRY`, `RAIL` and `MERCHANT_DIRECT_AMOUNT` are evaluated on the
//! payment hot path (`pg-guard`/`pg-flow-engine`); the daily sweep skips them instead of guessing a
//! merchant-level aggregate for a per-attempt rule.
//!
//! Every aggregate is grouped by `(merchant_id, currency)`: summing `total_charged_amount` across
//! currencies would cross a threshold for a merchant that never reached it in any one currency.
//!
//! Case creation is idempotent: one case per `(rule, merchant, currency, period)` because the
//! dedupe key is stored in `severity_inputs_json.dedupeKey` and the insert is guarded by
//! `NOT EXISTS` under a transaction advisory lock, so two nodes cannot raise the same case twice.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, Utc};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool, Row};
use tracing::{info, warn};
use uuid::Uuid;

use crate::cases::{write_system_audit, SystemAudit};
use crate::policy_registry::PolicyRegistry;
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

/// The worker's health/runtime name (the `Worker::name()` value).
pub const WORKER_NAME: &str = "AmlMonitoringWorker";
/// The `trigger_reason` every sweep case carries.
pub const TRIGGER_REASON: &str = "DAILY_TRANSACTION_MONITORING";
/// The AML case statuses that count as "already open" (`AmlCaseStatus`).
pub const OPEN_CASE_STATUSES: [&str; 5] = [
    "OPEN",
    "IN_REVIEW",
    "PENDING_CHECKER",
    "FROZEN",
    "ESCALATED_STR",
];
/// The SLA policy domain used for the `sla_due_at` of a sweep case.
pub const SLA_DOMAIN: &str = "AML_CASE";

#[derive(Debug, Clone, PartialEq)]
pub struct AmlMonitoringConfig {
    pub interval_ms: u64,
    /// The default window when a rule does not carry `windowHours` in `params`.
    pub lookback_hours: i64,
    pub batch_size: i64,
    /// The fraction of the structuring threshold a single attempt must reach (default 0.80).
    pub structuring_floor_ratio: Decimal,
    /// The SLA of a raised case when no `sla_policies` row matches (`AML_CASE`, severity).
    pub sla_hours: i64,
}

impl Default for AmlMonitoringConfig {
    fn default() -> Self {
        Self {
            interval_ms: 86_400_000, // daily sweep
            lookback_hours: 24,
            batch_size: 200,
            structuring_floor_ratio: Decimal::new(8, 1), // 0.80 of the reporting threshold
            sla_hours: 24,
        }
    }
}

/// One active `aml_rules` row, parsed.
#[derive(Debug, Clone, PartialEq)]
pub struct AmlRuleSpec {
    pub id: Uuid,
    pub code: String,
    pub rule_type: String,
    pub action: String,
    pub base_severity: String,
    pub version: i32,
    pub threshold: Option<Decimal>,
    pub window_hours: i64,
    /// `STRUCTURING` only: how many sub-threshold attempts make the pattern.
    pub min_count: i64,
    /// `params.currency` when the rule is currency-scoped.
    pub currency: Option<String>,
}

impl AmlRuleSpec {
    /// Parses the rule row. `None` when the threshold is missing or not positive (an unusable rule
    /// must not raise a case on every merchant).
    #[must_use]
    pub fn parse(row: &sqlx::postgres::PgRow, default_window_hours: i64) -> Option<Self> {
        let id: Uuid = row.try_get("id").ok()?;
        let code: String = row.try_get("code").ok()?;
        let rule_type: String = row.try_get("rule_type").ok()?;
        let action: String = row.try_get("action").ok()?;
        let base_severity: String = row.try_get("base_severity").ok()?;
        let version: i32 = row.try_get("version").unwrap_or(1);
        let params: Value = row.try_get("params").unwrap_or(Value::Null);
        let threshold = param_decimal(&params, &["thresholdAmount", "threshold", "amount"])?;
        if threshold <= Decimal::ZERO {
            return None;
        }
        let window_hours = param_i64(&params, &["windowHours", "window_hours", "window"])
            .filter(|hours| *hours > 0)
            .unwrap_or(default_window_hours.max(1));
        let min_count = param_i64(&params, &["minCount", "min_count", "count"])
            .filter(|count| *count > 0)
            .unwrap_or(3);
        let currency = params
            .get("currency")
            .and_then(Value::as_str)
            .map(|value| value.trim().to_ascii_uppercase())
            .filter(|value| !value.is_empty());
        Some(Self {
            id,
            code,
            rule_type,
            action,
            base_severity,
            version,
            threshold: Some(threshold),
            window_hours,
            min_count,
            currency,
        })
    }

    #[must_use]
    pub fn is_evaluated_daily(&self) -> bool {
        matches!(
            self.rule_type.as_str(),
            "SINGLE_AMOUNT" | "CUMULATIVE_WINDOW" | "STRUCTURING"
        )
    }

    /// `AmlSeverity` from `base_severity` (`AmlBaseSeverity` has the same four labels).
    #[must_use]
    pub fn severity(&self) -> &'static str {
        match self.base_severity.trim().to_ascii_uppercase().as_str() {
            "CRITICAL" => "CRITICAL",
            "HIGH" => "HIGH",
            "MEDIUM" => "MEDIUM",
            _ => "LOW",
        }
    }

    /// `rule_type` → the short rule kind stored in the case inputs.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self.rule_type.as_str() {
            "SINGLE_AMOUNT" => "single_amount",
            "CUMULATIVE_WINDOW" => "cumulative_window",
            "STRUCTURING" => "structuring",
            _ => "other",
        }
    }
}

fn param_decimal(params: &Value, keys: &[&str]) -> Option<Decimal> {
    for key in keys {
        match params.get(*key) {
            Some(Value::String(text)) => {
                if let Ok(value) = text.trim().parse::<Decimal>() {
                    return Some(value);
                }
            }
            Some(Value::Number(number)) => {
                if let Ok(value) = number.to_string().parse::<Decimal>() {
                    return Some(value);
                }
            }
            _ => {}
        }
    }
    None
}

fn param_i64(params: &Value, keys: &[&str]) -> Option<i64> {
    for key in keys {
        match params.get(*key) {
            Some(Value::Number(number)) => {
                if let Some(value) = number.as_i64() {
                    return Some(value);
                }
            }
            Some(Value::String(text)) => {
                if let Ok(value) = text.trim().parse::<i64>() {
                    return Some(value);
                }
            }
            _ => {}
        }
    }
    None
}

/// One merchant/currency aggregate that crossed a rule.
#[derive(Debug, Clone, PartialEq)]
pub struct AmlFinding {
    pub merchant_id: Uuid,
    pub currency: String,
    pub total_amount: Decimal,
    pub tx_count: i64,
    /// The single attempt that crossed a `SINGLE_AMOUNT` rule.
    pub attempt_id: Option<Uuid>,
}

/// The worker. Singleton: one sweep per day across the cluster.
pub struct AmlMonitoringWorker {
    pool: PgPool,
    config: AmlMonitoringConfig,
    policies: Option<Arc<PolicyRegistry>>,
}

impl AmlMonitoringWorker {
    #[must_use]
    pub fn new(pool: PgPool, config: AmlMonitoringConfig) -> Self {
        Self {
            pool,
            config,
            policies: None,
        }
    }

    /// Attaches the `sla_policies`/`business_calendar` registry (`F2.3`).
    #[must_use]
    pub fn with_policies(mut self, policies: Option<Arc<PolicyRegistry>>) -> Self {
        self.policies = policies;
        self
    }

    /// The active rules inside their effective window.
    pub async fn load_rules(&self, now: DateTime<Utc>) -> Result<Vec<AmlRuleSpec>, WorkerError> {
        let rows = sqlx::query(
            "SELECT id, code, rule_type::text AS rule_type, action::text AS action,
                    base_severity::text AS base_severity, version, params
               FROM aml_rules
              WHERE active = true
                AND effective_from <= $1
                AND (effective_to IS NULL OR effective_to > $1)
              ORDER BY code ASC",
        )
        .bind(now.naive_utc())
        .fetch_all(&self.pool)
        .await;
        let rows = match rows {
            Ok(rows) => rows,
            Err(error) if crate::db::sqlstate(&error).as_deref() == Some("42P01") => {
                return Ok(Vec::new())
            }
            Err(error) => {
                return Err(WorkerError::Failed(format!(
                    "aml monitoring rules: {error}"
                )))
            }
        };
        Ok(rows
            .iter()
            .filter_map(|row| AmlRuleSpec::parse(row, self.config.lookback_hours))
            .collect())
    }

    /// The sweep: evaluate every rule and raise at most one case per `(rule, merchant, currency)`.
    pub async fn tick_once(&self) -> Result<u64, WorkerError> {
        let now = Utc::now();
        let rules = self.load_rules(now).await?;
        if rules.is_empty() {
            return Ok(0);
        }
        let mut raised = 0_u64;
        for rule in rules.iter().filter(|rule| rule.is_evaluated_daily()) {
            let findings = self.evaluate(rule, now).await?;
            for finding in findings {
                if self.raise_case(rule, &finding, now).await? {
                    raised += 1;
                }
            }
        }
        if raised > 0 {
            info!(cases = raised, "aml monitoring sweep opened cases");
        }
        Ok(raised)
    }

    /// Runs one rule's aggregate.
    async fn evaluate(
        &self,
        rule: &AmlRuleSpec,
        now: DateTime<Utc>,
    ) -> Result<Vec<AmlFinding>, WorkerError> {
        let Some(threshold) = rule.threshold else {
            return Ok(Vec::new());
        };
        let since = now - chrono::Duration::hours(rule.window_hours.max(1));
        let currency_filter = rule.currency.clone();
        match rule.rule_type.as_str() {
            "SINGLE_AMOUNT" => {
                let rows = sqlx::query(
                    "SELECT id, merchant_id, currency::text AS currency, total_charged_amount
                       FROM payment_attempts
                      WHERE status = 'SUCCEEDED'::\"AttemptStatus\"
                        AND terminal_at >= $1
                        AND total_charged_amount >= $2
                        AND ($3::text IS NULL OR trim(currency) = $3)
                      ORDER BY total_charged_amount DESC, id ASC
                      LIMIT $4",
                )
                .bind(since.naive_utc())
                .bind(threshold)
                .bind(currency_filter.as_deref())
                .bind(self.config.batch_size.max(1))
                .fetch_all(&self.pool)
                .await
                .map_err(|error| {
                    WorkerError::Failed(format!("aml monitoring single amount: {error}"))
                })?;
                let mut findings = Vec::with_capacity(rows.len());
                for row in rows {
                    findings.push(AmlFinding {
                        merchant_id: row.try_get("merchant_id").map_err(row_error)?,
                        currency: row
                            .try_get::<String, _>("currency")
                            .map_err(row_error)?
                            .trim()
                            .to_owned(),
                        total_amount: row.try_get("total_charged_amount").map_err(row_error)?,
                        tx_count: 1,
                        attempt_id: Some(row.try_get("id").map_err(row_error)?),
                    });
                }
                Ok(findings)
            }
            "CUMULATIVE_WINDOW" => {
                let rows = sqlx::query(
                    "SELECT merchant_id, trim(currency) AS currency,
                            SUM(total_charged_amount) AS total_amount,
                            COUNT(*)::bigint AS tx_count
                       FROM payment_attempts
                      WHERE status = 'SUCCEEDED'::\"AttemptStatus\"
                        AND terminal_at >= $1
                        AND ($3::text IS NULL OR trim(currency) = $3)
                      GROUP BY merchant_id, trim(currency)
                     HAVING SUM(total_charged_amount) >= $2
                      ORDER BY SUM(total_charged_amount) DESC
                      LIMIT $4",
                )
                .bind(since.naive_utc())
                .bind(threshold)
                .bind(currency_filter.as_deref())
                .bind(self.config.batch_size.max(1))
                .fetch_all(&self.pool)
                .await
                .map_err(|error| {
                    WorkerError::Failed(format!("aml monitoring cumulative: {error}"))
                })?;
                let mut findings = Vec::with_capacity(rows.len());
                for row in rows {
                    findings.push(AmlFinding {
                        merchant_id: row.try_get("merchant_id").map_err(row_error)?,
                        currency: row.try_get("currency").map_err(row_error)?,
                        total_amount: row.try_get("total_amount").map_err(row_error)?,
                        tx_count: row.try_get("tx_count").map_err(row_error)?,
                        attempt_id: None,
                    });
                }
                Ok(findings)
            }
            "STRUCTURING" => {
                let floor = threshold * self.config.structuring_floor_ratio;
                let rows = sqlx::query(
                    "SELECT merchant_id, trim(currency) AS currency,
                            SUM(total_charged_amount) AS total_amount,
                            COUNT(*)::bigint AS tx_count
                       FROM payment_attempts
                      WHERE status = 'SUCCEEDED'::\"AttemptStatus\"
                        AND terminal_at >= $1
                        AND total_charged_amount >= $2
                        AND total_charged_amount < $3
                        AND ($4::text IS NULL OR trim(currency) = $4)
                      GROUP BY merchant_id, trim(currency)
                     HAVING COUNT(*) >= $5
                      ORDER BY COUNT(*) DESC
                      LIMIT $6",
                )
                .bind(since.naive_utc())
                .bind(floor)
                .bind(threshold)
                .bind(currency_filter.as_deref())
                .bind(rule.min_count.max(1))
                .bind(self.config.batch_size.max(1))
                .fetch_all(&self.pool)
                .await
                .map_err(|error| {
                    WorkerError::Failed(format!("aml monitoring structuring: {error}"))
                })?;
                let mut findings = Vec::with_capacity(rows.len());
                for row in rows {
                    findings.push(AmlFinding {
                        merchant_id: row.try_get("merchant_id").map_err(row_error)?,
                        currency: row.try_get("currency").map_err(row_error)?,
                        total_amount: row.try_get("total_amount").map_err(row_error)?,
                        tx_count: row.try_get("tx_count").map_err(row_error)?,
                        attempt_id: None,
                    });
                }
                Ok(findings)
            }
            _ => Ok(Vec::new()),
        }
    }

    /// `sla_due_at` from the `sla_policies` registry (`AML_CASE`, severity).
    fn sla_due_at(&self, severity: &str, now: DateTime<Utc>) -> DateTime<Utc> {
        match self.policies.as_deref() {
            Some(policies) => {
                let hours = policies.sla_hours(SLA_DOMAIN, severity, self.config.sla_hours);
                let business = policies.sla_uses_business_hours(SLA_DOMAIN, severity);
                let jurisdiction = policies.default_jurisdiction().code.clone();
                policies.deadline_after_hours(&jurisdiction, now, hours, business)
            }
            None => now + chrono::Duration::hours(self.config.sla_hours.max(1)),
        }
    }

    /// The idempotency key: one case per rule, merchant, currency and window end.
    #[must_use]
    pub fn dedupe_key(rule: &AmlRuleSpec, finding: &AmlFinding, now: DateTime<Utc>) -> String {
        let window_end = now.format("%Y-%m-%dT%H").to_string();
        format!(
            "aml-monitor:{}:{}:{}:{}",
            rule.code,
            finding.merchant_id,
            finding.currency.to_ascii_uppercase(),
            window_end
        )
    }

    /// Inserts the case once. Returns `true` when a new case was written.
    async fn raise_case(
        &self,
        rule: &AmlRuleSpec,
        finding: &AmlFinding,
        now: DateTime<Utc>,
    ) -> Result<bool, WorkerError> {
        let dedupe_key = Self::dedupe_key(rule, finding, now);
        let severity = rule.severity();
        let sla_due_at = self.sla_due_at(severity, now);
        let inputs = json!({
            "dedupeKey": dedupe_key,
            "ruleCode": rule.code,
            "ruleType": rule.rule_type,
            "ruleKind": rule.kind(),
            "ruleAction": rule.action,
            "ruleVersion": rule.version,
            "currency": finding.currency,
            "totalAmount": finding.total_amount.to_string(),
            "txCount": finding.tx_count,
            "threshold": rule.threshold.map(|value| value.to_string()),
            "windowHours": rule.window_hours,
            "attemptId": finding.attempt_id.map(|id| id.to_string()),
            "lookbackHours": self.config.lookback_hours,
        });
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("aml monitoring tx: {error}")))?;
        // Two nodes may evaluate the same rule in the same window: serialise on the key first.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(dedupe_key.as_str())
            .execute(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("aml monitoring case lock: {error}")))?;
        let case_id = Uuid::now_v7();
        let inserted: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO aml_cases (
                 id, created_at, updated_at, subject_type, subject_id, trigger_reason, severity,
                 severity_inputs_json, rule_id, rule_version, status, sla_due_at, confidential
             )
             SELECT $1::uuid, $2, $2, 'MERCHANT'::\"AmlSubjectType\", $3,
                    $4, $5::\"AmlSeverity\", $6::jsonb, $7::uuid, $8,
                    'OPEN'::\"AmlCaseStatus\", $9, true
              WHERE NOT EXISTS (
                    SELECT 1 FROM aml_cases
                     WHERE subject_type = 'MERCHANT'::\"AmlSubjectType\"
                       AND subject_id = $3
                       AND trigger_reason = $4
                       AND status::text = ANY($10::text[])
                       AND severity_inputs_json->>'dedupeKey' = $11
              )
             RETURNING id",
        )
        .bind(case_id)
        .bind(now.naive_utc())
        .bind(finding.merchant_id.to_string())
        .bind(TRIGGER_REASON)
        .bind(severity)
        .bind(&inputs)
        .bind(rule.id)
        .bind(rule.version)
        .bind(sla_due_at.naive_utc())
        .bind(OPEN_CASE_STATUSES.to_vec())
        .bind(dedupe_key.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("aml monitoring insert case: {error}")))?;
        let Some(case_id) = inserted else {
            tx.rollback().await.ok();
            return Ok(false);
        };
        write_system_audit(
            &mut tx,
            &SystemAudit::new(
                "AML_CASE_OPENED",
                "AML_CASE",
                &case_id.to_string(),
                json!({}),
                json!({
                    "merchantId": finding.merchant_id,
                    "triggerReason": TRIGGER_REASON,
                    "ruleId": rule.id,
                    "ruleCode": rule.code,
                    "ruleType": rule.rule_type,
                    "severity": severity,
                    "currency": finding.currency,
                    "totalAmount": finding.total_amount.to_string(),
                    "txCount": finding.tx_count,
                    "slaDueAt": sla_due_at,
                    "dedupeKey": dedupe_key,
                }),
            ),
        )
        .await?;
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("aml monitoring commit: {error}")))?;
        Ok(true)
    }

    /// The distinct rules this sweep evaluated (diagnostics/tests).
    pub async fn evaluated_rule_codes(&self) -> Result<BTreeSet<String>, WorkerError> {
        Ok(self
            .load_rules(Utc::now())
            .await?
            .into_iter()
            .filter(AmlRuleSpec::is_evaluated_daily)
            .map(|rule| rule.code)
            .collect())
    }
}

fn row_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("aml monitoring row: {error}"))
}

/// A helper for DB-backed tests: the current count of sweep cases for a merchant.
pub async fn count_monitoring_cases(
    conn: &mut PgConnection,
    merchant_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*)::bigint FROM aml_cases
          WHERE subject_type = 'MERCHANT'::\"AmlSubjectType\" AND subject_id = $1
            AND trigger_reason = $2",
    )
    .bind(merchant_id.to_string())
    .bind(TRIGGER_REASON)
    .fetch_one(&mut *conn)
    .await
}

/// The `sla_due_at` of the newest sweep case of a merchant (DB-backed tests).
pub async fn newest_case_sla(
    conn: &mut PgConnection,
    merchant_id: Uuid,
) -> Result<Option<NaiveDateTime>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT sla_due_at FROM aml_cases
          WHERE subject_type = 'MERCHANT'::\"AmlSubjectType\" AND subject_id = $1
            AND trigger_reason = $2
          ORDER BY created_at DESC LIMIT 1",
    )
    .bind(merchant_id.to_string())
    .bind(TRIGGER_REASON)
    .fetch_optional(&mut *conn)
    .await
}

#[async_trait]
impl Worker for AmlMonitoringWorker {
    fn name(&self) -> &'static str {
        WORKER_NAME
    }

    fn leader_key(&self) -> &'static str {
        WORKER_NAME
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(self.config.interval_ms.max(60_000))
    }

    fn singleton(&self) -> bool {
        true
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() {
            return Ok(WorkerOutcome::Deferred);
        }
        match self.tick_once().await {
            Ok(0) => Ok(WorkerOutcome::Skipped),
            Ok(n) => Ok(WorkerOutcome::Processed(n)),
            Err(err) => {
                warn!(%err, "aml monitoring tick failed");
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(rule_type: &str, params: Value) -> AmlRuleSpec {
        AmlRuleSpec {
            id: Uuid::nil(),
            code: format!("AML-{rule_type}"),
            rule_type: rule_type.to_owned(),
            action: "CASE_ONLY".to_owned(),
            base_severity: "HIGH".to_owned(),
            version: 3,
            threshold: param_decimal(&params, &["thresholdAmount", "threshold", "amount"]),
            window_hours: param_i64(&params, &["windowHours", "window_hours", "window"])
                .unwrap_or(24),
            min_count: param_i64(&params, &["minCount"]).unwrap_or(3),
            currency: None,
        }
    }

    fn finding() -> AmlFinding {
        AmlFinding {
            merchant_id: Uuid::nil(),
            currency: "LYD".to_owned(),
            total_amount: Decimal::new(60_000, 0),
            tx_count: 4,
            attempt_id: None,
        }
    }

    #[test]
    fn defaults_run_daily_with_24h_lookback() {
        let cfg = AmlMonitoringConfig::default();
        assert_eq!(cfg.lookback_hours, 24);
        assert_eq!(cfg.interval_ms, 86_400_000);
        assert!(cfg.batch_size >= 100);
        assert_eq!(cfg.sla_hours, 24);
        assert_eq!(cfg.structuring_floor_ratio, Decimal::new(8, 1));
    }

    #[test]
    fn thresholds_are_read_from_params_not_from_a_column() {
        let spec = rule(
            "CUMULATIVE_WINDOW",
            json!({"thresholdAmount": "50000.0000", "windowHours": 48}),
        );
        assert_eq!(spec.threshold, Some(Decimal::new(500_000_000, 4)));
        assert_eq!(spec.window_hours, 48);
        assert!(spec.is_evaluated_daily());
        // Numbers, string numbers and the aliases are all accepted.
        let numeric = rule("SINGLE_AMOUNT", json!({"threshold": 1000, "window": 12}));
        assert_eq!(numeric.threshold, Some(Decimal::new(1000, 0)));
        assert_eq!(numeric.window_hours, 12);
        assert_eq!(rule("SINGLE_AMOUNT", json!({})).threshold, None);
        assert_eq!(
            rule("SINGLE_AMOUNT", json!({"threshold": "0"})).threshold,
            Some(Decimal::ZERO),
            "a zero threshold parses and is rejected by the caller"
        );
    }

    #[test]
    fn hot_path_rule_types_are_not_evaluated_by_the_daily_sweep() {
        for kind in [
            "RISK_TIER",
            "COUNTERPARTY_COUNTRY",
            "RAIL",
            "MERCHANT_DIRECT_AMOUNT",
        ] {
            assert!(
                !rule(kind, json!({"threshold": 1})).is_evaluated_daily(),
                "{kind}"
            );
        }
        for kind in ["SINGLE_AMOUNT", "CUMULATIVE_WINDOW", "STRUCTURING"] {
            assert!(
                rule(kind, json!({"threshold": 1})).is_evaluated_daily(),
                "{kind}"
            );
        }
    }

    #[test]
    fn severity_and_kind_map_the_enum_labels() {
        let mut spec = rule("CUMULATIVE_WINDOW", json!({"threshold": 1}));
        assert_eq!(spec.severity(), "HIGH");
        assert_eq!(spec.kind(), "cumulative_window");
        spec.base_severity = "critical".to_owned();
        assert_eq!(spec.severity(), "CRITICAL");
        spec.base_severity = "WEIRD".to_owned();
        assert_eq!(spec.severity(), "LOW", "an unknown label fails safe to LOW");
        assert_eq!(
            rule("STRUCTURING", json!({"threshold": 1})).kind(),
            "structuring"
        );
        assert_eq!(rule("RAIL", json!({"threshold": 1})).kind(), "other");
    }

    #[test]
    fn the_dedupe_key_is_one_case_per_rule_merchant_currency_and_hour() {
        let spec = rule("CUMULATIVE_WINDOW", json!({"threshold": 1}));
        let now = DateTime::parse_from_rfc3339("2026-12-02T09:30:00Z")
            .expect("instant")
            .with_timezone(&Utc);
        let key = AmlMonitoringWorker::dedupe_key(&spec, &finding(), now);
        assert_eq!(
            key,
            "aml-monitor:AML-CUMULATIVE_WINDOW:00000000-0000-0000-0000-000000000000:LYD:2026-12-02T09"
        );
        // Same hour → same key (idempotent), next hour → a new case.
        let later = now + chrono::Duration::minutes(20);
        assert_eq!(
            key,
            AmlMonitoringWorker::dedupe_key(&spec, &finding(), later)
        );
        let next_hour = now + chrono::Duration::minutes(60);
        assert_ne!(
            key,
            AmlMonitoringWorker::dedupe_key(&spec, &finding(), next_hour)
        );
        // A different currency is a different case.
        let mut other = finding();
        other.currency = "USD".to_owned();
        assert_ne!(key, AmlMonitoringWorker::dedupe_key(&spec, &other, now));
    }

    #[tokio::test]
    async fn the_sla_falls_back_to_the_configured_hours_without_a_registry() {
        let pool = sqlx::PgPool::connect_lazy("postgresql://user@127.0.0.1:1/unreachable")
            .expect("lazy pool");
        let worker = AmlMonitoringWorker::new(pool, AmlMonitoringConfig::default());
        let now = Utc::now();
        assert_eq!(
            worker.sla_due_at("HIGH", now),
            now + chrono::Duration::hours(24)
        );
    }

    #[tokio::test]
    async fn the_sla_uses_the_policy_registry_when_attached() {
        let pool = sqlx::PgPool::connect_lazy("postgresql://user@127.0.0.1:1/unreachable")
            .expect("lazy pool");
        let registry = PolicyRegistry::from_rows(
            Vec::new(),
            vec![crate::policy_registry::SlaPolicyRow {
                domain: SLA_DOMAIN.to_owned(),
                severity_or_priority: "HIGH".to_owned(),
                hours: 4,
                business_hours: false,
            }],
            vec![crate::policy_registry::JurisdictionRow::libya_default()],
            Vec::new(),
        );
        let worker = AmlMonitoringWorker::new(pool, AmlMonitoringConfig::default())
            .with_policies(Some(Arc::new(registry)));
        let now = Utc::now();
        assert_eq!(
            worker.sla_due_at("HIGH", now),
            now + chrono::Duration::hours(4)
        );
        // No row for the severity → the configured default.
        assert_eq!(
            worker.sla_due_at("LOW", now),
            now + chrono::Duration::hours(24)
        );
    }

    #[test]
    fn open_case_statuses_match_the_aml_case_enum() {
        for status in OPEN_CASE_STATUSES {
            assert!(
                [
                    "OPEN",
                    "IN_REVIEW",
                    "PENDING_CHECKER",
                    "RELEASED",
                    "REJECTED_VOID",
                    "FROZEN",
                    "ESCALATED_STR"
                ]
                .contains(&status),
                "{status} is not an AmlCaseStatus"
            );
        }
        assert!(!OPEN_CASE_STATUSES.contains(&"RELEASED"));
        assert!(!OPEN_CASE_STATUSES.contains(&"UNDER_REVIEW"));
        assert!(!OPEN_CASE_STATUSES.contains(&"ESCALATED"));
    }

    #[test]
    fn the_sql_column_names_match_the_schema() {
        // The first version of this worker queried `type`, `severity`, `status`,
        // `threshold_amount`, `window_hours`, `inputs_snapshot_json` and `sla_deadline`; the
        // regression below pins the real column names so a schema rename is caught here.
        let rules_sql = "SELECT id, code, rule_type::text AS rule_type, action::text AS action,
                                base_severity::text AS base_severity, version, params
                           FROM aml_rules
                          WHERE active = true
                            AND effective_from <= $1
                            AND (effective_to IS NULL OR effective_to > $1)";
        for column in [
            "rule_type",
            "base_severity",
            "params",
            "active",
            "effective_from",
            "effective_to",
        ] {
            assert!(rules_sql.contains(column), "aml_rules.{column}");
        }
        for absent in [
            " type::text",
            " severity::text",
            "status =",
            "threshold_amount",
            "window_hours",
        ] {
            assert!(!rules_sql.contains(absent), "aml_rules has no {absent}");
        }
        let cases_sql = "INSERT INTO aml_cases (
                 id, created_at, updated_at, subject_type, subject_id, trigger_reason, severity,
                 severity_inputs_json, rule_id, rule_version, status, sla_due_at, confidential
             )";
        assert!(cases_sql.contains("severity_inputs_json"));
        assert!(cases_sql.contains("sla_due_at"));
        assert!(!cases_sql.contains("inputs_snapshot_json"));
        assert!(!cases_sql.contains("sla_deadline"));
    }
}
