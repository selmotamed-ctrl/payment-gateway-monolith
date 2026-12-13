//! SLA and deadline escalation (AUTO-04) and unratified emergency actions (AUTO-22).
//!
//! Port of `core-back/engine/workers/DeadlineWorker.ts` and `engine/workers/deadlines/*`.
//!
//! Seven isolated rules — a failing rule is reported at the end of the tick and never stops the
//! others:
//!
//! | Rule | What it does |
//! | :--- | :--- |
//! | `operatorCases` | reminder before `sla_due_at`; at breach one priority bump, an annotation and a notice |
//! | `amlCases` | reminder to the reviewer/MLRO queue; at breach ONE keyed P1 case `aml.sla_breached:<id>` |
//! | `joinRequests` | reminder before the review SLA (the breach is `JoinRequestExpiryWorker`) |
//! | `disputes` | T-72 h / T-24 h reminders, EXPIRED at the deadline without evidence, overdue ruling case |
//! | `cashouts` | 75 % reminder, 100 % P2 case, 200 % P1 case, in Libyan BUSINESS hours |
//! | `emergency` | reminders, at the deadline one P1 case (a suspension stays), escalation, lift after the grace |
//! | `reports` | N business days reminder, one keyed P1 `report.overdue:<id>` case at the due date |
//!
//! Every action is guarded by a [`claim_stage`] row claimed in the same transaction as the action, so
//! a repeated tick, a restart or a second node performs it once. A failing action rolls the claim
//! back and the next tick retries it. Only deadlines inside the catch-up window are acted on.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool, Row};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::cases::{
    raise_keyed_case, write_system_audit, CaseKind, KeyedCaseInput, MonitorPriority, SystemAudit,
};
use crate::db::now_utc;
use crate::lifecycle_workers::calendar::{
    business_hours_between, minus_business_days, parse_holidays, round_two, BusinessCalendar,
};
use crate::lifecycle_workers::{
    claim_stage, dispute_evidence_due_notice, dispute_expired_notice, minutes_until,
    notify_merchant_cached, notify_staff, priority_bump, sla_breach_notice, sla_reminder_notice,
    suspension_ended_notice, TickStaffCache,
};
use crate::notices::NoticeAddressCipher;
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

/// The TS class name (health key).
pub const WORKER_NAME: &str = "DeadlineWorker";

/// `HOUR` in milliseconds.
const HOUR_MS: i64 = 3_600_000;
/// `DAY` in milliseconds.
const DAY_MS: i64 = 86_400_000;
/// `AML_OPEN` (`caseDeadlines.ts:112`).
const AML_OPEN: [&str; 4] = ["OPEN", "IN_REVIEW", "PENDING_CHECKER", "FROZEN"];
/// `NO_EVIDENCE` (`disputeDeadlines.ts:41`).
const NO_EVIDENCE: &str =
    "(d.evidence_json IS NULL OR d.evidence_json IN ('{}'::jsonb, '[]'::jsonb, 'null'::jsonb))";
/// `FILERS` (`reportDeadlines.ts:17`).
const FILERS: [&str; 2] = ["MLRO", "COMPLIANCE"];
/// `RATIFIER_ROLES` (`emergencyDeadlines.ts:9`).
const RATIFIER_ROLES: [&str; 2] = ["MLRO", "COMPLIANCE"];

/// A deadline rule (`DeadlineRuleName`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeadlineRule {
    OperatorCases,
    AmlCases,
    JoinRequests,
    Disputes,
    Cashouts,
    Emergency,
    Reports,
}

impl DeadlineRule {
    pub const ALL: [Self; 7] = [
        Self::OperatorCases,
        Self::AmlCases,
        Self::JoinRequests,
        Self::Disputes,
        Self::Cashouts,
        Self::Emergency,
        Self::Reports,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OperatorCases => "operatorCases",
            Self::AmlCases => "amlCases",
            Self::JoinRequests => "joinRequests",
            Self::Disputes => "disputes",
            Self::Cashouts => "cashouts",
            Self::Emergency => "emergency",
            Self::Reports => "reports",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "operatorCases" => Some(Self::OperatorCases),
            "amlCases" => Some(Self::AmlCases),
            "joinRequests" => Some(Self::JoinRequests),
            "disputes" => Some(Self::Disputes),
            "cashouts" => Some(Self::Cashouts),
            "emergency" => Some(Self::Emergency),
            "reports" => Some(Self::Reports),
            _ => None,
        }
    }
}

/// An emergency change that nobody ratified (`EmergencyReverter`).
#[async_trait]
pub trait EmergencyReverter: Send + Sync {
    /// Reverts the change to the last ratified values; `false` when nothing could be reverted.
    async fn revert(
        &self,
        conn: &mut PgConnection,
        approval: &EmergencyApproval,
    ) -> Result<bool, WorkerError>;
}

/// The approval an emergency rule acts on.
#[derive(Debug, Clone, PartialEq)]
pub struct EmergencyApproval {
    pub id: Uuid,
    pub subject_type: String,
    pub subject_id: String,
    /// The detail JSON of the approval, handed to the reverter.
    pub payload_diff_json: Value,
}

/// `DeadlineWorkerDeps` as an explicit configuration.
#[derive(Clone)]
pub struct DeadlineConfig {
    pub pool: PgPool,
    pub interval_ms: i64,
    pub batch_size: i64,
    /// Only deadlines of the last N hours are acted on (default 72).
    pub catchup_hours: i64,
    /// Reminder lead of operator and AML cases (default 60 minutes).
    pub case_reminder_lead_minutes: i64,
    /// Reminder lead of join requests (default 24 hours).
    pub join_reminder_lead_hours: i64,
    /// SLA of the cases these rules open (default 24 hours).
    pub case_sla_hours: i64,
    pub dispute_reminder_hours: Vec<i64>,
    pub dispute_ruling_sla_days: i64,
    pub cashout_sla_business_hours: f64,
    pub cashout_reminder_ratio: f64,
    pub emergency_grace_hours: i64,
    pub emergency_escalate_every_hours: i64,
    pub emergency_reminder_hours: Vec<i64>,
    pub report_reminder_business_days: i64,
    pub time_zone: String,
    /// `None` runs every rule.
    pub rules: Option<Vec<DeadlineRule>>,
    /// The `sla_policies`/`business_calendar` registry (`F2.3`). When attached its values replace the
    /// environment defaults and the Libyan calendar for every business-day calculation.
    pub policy: Option<Arc<crate::policy_registry::PolicyRegistry>>,
}

impl DeadlineConfig {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            interval_ms: 5 * 60 * 1000,
            batch_size: 100,
            catchup_hours: 72,
            case_reminder_lead_minutes: 60,
            join_reminder_lead_hours: 24,
            case_sla_hours: 24,
            dispute_reminder_hours: vec![72, 24],
            dispute_ruling_sla_days: 30,
            cashout_sla_business_hours: 24.0,
            cashout_reminder_ratio: 0.75,
            emergency_grace_hours: 48,
            emergency_escalate_every_hours: 4,
            emergency_reminder_hours: vec![4, 1],
            report_reminder_business_days: 3,
            time_zone: crate::cron::DEFAULT_TIME_ZONE.to_owned(),
            rules: None,
            policy: None,
        }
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

    fn catchup_ms(&self) -> i64 {
        self.catchup_hours.max(1).saturating_mul(HOUR_MS)
    }

    fn calendar(&self) -> BusinessCalendar {
        match self.policy.as_deref() {
            Some(policy) => policy.business_calendar(&jurisdiction_of(policy)),
            None => BusinessCalendar::default().with_time_zone(self.time_zone.clone()),
        }
    }
}

/// The jurisdiction the deadline rules use: the first active profile, Libya by default.
fn jurisdiction_of(policy: &crate::policy_registry::PolicyRegistry) -> String {
    policy.default_jurisdiction().code.clone()
}

/// The summary of one tick (`DeadlineSummary`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeadlineSummary {
    pub counts: BTreeMap<&'static str, u64>,
    pub failed: Vec<&'static str>,
}

impl DeadlineSummary {
    #[must_use]
    pub fn processed(&self) -> u64 {
        self.counts.values().copied().sum()
    }
}

/// The deadline worker.
pub struct DeadlineWorker {
    config: DeadlineConfig,
    cipher: Option<Arc<dyn NoticeAddressCipher>>,
    reverters: BTreeMap<String, Arc<dyn EmergencyReverter>>,
    /// Staff recipient sets by role list, for the duration of one tick.
    staff_cache: TickStaffCache,
    /// Merchant/admin contacts for the merchant notices of one tick.
    merchant_cache: crate::notices::MerchantContactCache,
}

impl DeadlineWorker {
    #[must_use]
    pub fn new(
        config: DeadlineConfig,
        cipher: Option<Arc<dyn NoticeAddressCipher>>,
        reverters: BTreeMap<String, Arc<dyn EmergencyReverter>>,
    ) -> Self {
        Self {
            config,
            cipher,
            reverters,
            staff_cache: TickStaffCache::new(),
            merchant_cache: crate::notices::MerchantContactCache::new(),
        }
    }

    /// The tick-scoped staff lookup: the first call for a role list queries, the rest reuse it.
    async fn staff_for(
        &self,
        conn: &mut PgConnection,
        roles: &[&str],
        exclude: &[Uuid],
    ) -> Result<Vec<Uuid>, WorkerError> {
        self.staff_cache.get(conn, roles, exclude).await
    }

    fn clear_staff_cache(&self) {
        self.staff_cache.clear();
    }

    fn cipher(&self) -> Option<&dyn NoticeAddressCipher> {
        self.cipher.as_deref()
    }

    /// The SLA hours of a domain/severity: the `sla_policies` row, or the configured default.
    fn sla_hours(&self, domain: &str, severity: &str) -> i64 {
        match self.config.policy.as_deref() {
            Some(policy) => policy.sla_hours(domain, severity, self.config.case_sla_hours.max(1)),
            None => self.config.case_sla_hours.max(1),
        }
    }

    /// The dispute ruling SLA in days (`DISPUTE`/`RULING` hours ÷ 24, at least the configured days
    /// when no row exists).
    fn dispute_ruling_days(&self) -> i64 {
        match self.config.policy.as_deref() {
            Some(policy) => policy
                .sla("DISPUTE", "RULING")
                .map_or(self.config.dispute_ruling_sla_days, |row| {
                    i64::from(row.hours).max(0) / 24
                })
                .max(0),
            None => self.config.dispute_ruling_sla_days,
        }
    }

    /// The cash-out SLA in business hours (`CASHOUT`/`STANDARD`), falling back to the configured
    /// value.
    fn cashout_sla_hours(&self) -> f64 {
        match self.config.policy.as_deref() {
            Some(policy) => policy
                .sla("CASHOUT", "STANDARD")
                .map_or(self.config.cashout_sla_business_hours, |row| {
                    f64::from(row.hours.max(0))
                }),
            None => self.config.cashout_sla_business_hours,
        }
    }

    /// One tick; a failing rule is recorded and the tick still runs the others.
    pub async fn run_once(&self, now: NaiveDateTime) -> Result<DeadlineSummary, WorkerError> {
        self.clear_staff_cache();
        self.merchant_cache.clear();
        let rules: Vec<DeadlineRule> = self
            .config
            .rules
            .clone()
            .unwrap_or_else(|| DeadlineRule::ALL.to_vec());
        let mut summary = DeadlineSummary::default();
        let mut errors: Vec<String> = Vec::new();
        for rule in rules {
            let outcome = match rule {
                DeadlineRule::OperatorCases => self.run_operator_cases(now).await,
                DeadlineRule::AmlCases => self.run_aml_cases(now).await,
                DeadlineRule::JoinRequests => self.run_join_requests(now).await,
                DeadlineRule::Disputes => self.run_disputes(now).await,
                DeadlineRule::Cashouts => self.run_cashouts(now).await,
                DeadlineRule::Emergency => self.run_emergency(now).await,
                DeadlineRule::Reports => self.run_reports(now).await,
            };
            match outcome {
                Ok(count) => {
                    summary.counts.insert(rule.as_str(), count);
                }
                Err(error) => {
                    let message =
                        crate::lifecycle_workers::sanitize_worker_error(&error.to_string());
                    summary.failed.push(rule.as_str());
                    errors.push(format!("{}: {message}", rule.as_str()));
                    error!(rule = rule.as_str(), %message, "deadline rule failed");
                }
            }
        }
        if summary.processed() > 0 {
            info!(counts = ?summary.counts, "deadlines handled");
        }
        if !summary.failed.is_empty() {
            return Err(WorkerError::Failed(format!(
                "deadline rules failed ({})",
                errors.join("; ")
            )));
        }
        Ok(summary)
    }

    // ---------------------------------------------------------------------------------------------
    // operator cases
    // ---------------------------------------------------------------------------------------------

    async fn run_operator_cases(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let mut processed = 0_u64;
        let reminders = sqlx::query(
            "SELECT c.id AS id, c.priority::text AS priority, c.assignee_user_id, c.sla_due_at
               FROM operator_cases c
              WHERE c.state <> 'RESOLVED' AND c.sla_due_at > $1 AND c.sla_due_at <= $2
                AND NOT EXISTS (SELECT 1 FROM deadline_stages s
                                 WHERE s.subject_type = 'OPERATOR_CASE' AND s.subject_id = c.id::text
                                   AND s.stage = 'REMINDER')
              ORDER BY c.sla_due_at ASC LIMIT $3",
        )
        .bind(now)
        .bind(now + chrono::Duration::minutes(self.config.case_reminder_lead_minutes.max(1)))
        .bind(self.config.batch_size.max(1))
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("operator case reminders: {error}")))?;
        for row in reminders {
            let id: Uuid = row.try_get("id").map_err(row_error)?;
            let assignee: Option<Uuid> = row.try_get("assignee_user_id").map_err(row_error)?;
            let due: Option<NaiveDateTime> = row.try_get("sla_due_at").map_err(row_error)?;
            let Some(due) = due else { continue };
            processed += self.one_operator_reminder(now, id, assignee, due).await?;
        }

        let breaches = sqlx::query(
            "SELECT c.id AS id, c.priority::text AS priority, c.assignee_user_id, c.sla_due_at
               FROM operator_cases c
              WHERE c.state <> 'RESOLVED' AND c.sla_due_at <= $1 AND c.sla_due_at > $2
                AND NOT EXISTS (SELECT 1 FROM deadline_stages s
                                 WHERE s.subject_type = 'OPERATOR_CASE' AND s.subject_id = c.id::text
                                   AND s.stage = 'BREACH')
              ORDER BY c.sla_due_at ASC LIMIT $3",
        )
        .bind(now)
        .bind(now - chrono::Duration::milliseconds(self.config.catchup_ms()))
        .bind(self.config.batch_size.max(1))
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("operator case breaches: {error}")))?;
        for row in breaches {
            let id: Uuid = row.try_get("id").map_err(row_error)?;
            let priority: String = row.try_get("priority").map_err(row_error)?;
            let assignee: Option<Uuid> = row.try_get("assignee_user_id").map_err(row_error)?;
            let due: Option<NaiveDateTime> = row.try_get("sla_due_at").map_err(row_error)?;
            let Some(due) = due else { continue };
            processed += self
                .one_operator_breach(now, id, &priority, assignee, due)
                .await?;
        }
        Ok(processed)
    }

    async fn one_operator_reminder(
        &self,
        now: NaiveDateTime,
        id: Uuid,
        assignee: Option<Uuid>,
        due: NaiveDateTime,
    ) -> Result<u64, WorkerError> {
        let mut tx = self.config.pool.begin().await.map_err(db_error)?;
        if !claim_stage(&mut tx, "OPERATOR_CASE", &id.to_string(), "REMINDER", None).await? {
            tx.commit().await.map_err(db_error)?;
            return Ok(0);
        }
        let recipients = match assignee {
            Some(user) => vec![user],
            None => self.staff_for(&mut tx, &["OPERATOR"], &[]).await?,
        };
        let payload = json!({
            "kind": "Operator case",
            "ref": id.to_string(),
            "minutes": minutes_until(due, now),
        });
        notify_staff(
            &mut tx,
            &sla_reminder_notice(),
            &format!("deadline:operator-case:{id}:REMINDER"),
            &payload,
            &recipients,
            self.cipher(),
        )
        .await?;
        write_system_audit(
            &mut tx,
            &SystemAudit::new(
                "DEADLINE_REMINDER_SENT",
                "OPERATOR_CASE",
                &id.to_string(),
                json!({}),
                json!({
                    "stage": "REMINDER",
                    "dueAt": as_utc(due).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                    "recipients": recipients.len(),
                }),
            ),
        )
        .await?;
        tx.commit().await.map_err(db_error)?;
        Ok(1)
    }

    async fn one_operator_breach(
        &self,
        now: NaiveDateTime,
        id: Uuid,
        priority: &str,
        assignee: Option<Uuid>,
        due: NaiveDateTime,
    ) -> Result<u64, WorkerError> {
        let mut tx = self.config.pool.begin().await.map_err(db_error)?;
        if !claim_stage(&mut tx, "OPERATOR_CASE", &id.to_string(), "BREACH", None).await? {
            tx.commit().await.map_err(db_error)?;
            return Ok(0);
        }
        let before = priority.to_owned();
        let after = priority_bump(priority);
        let note = format!(
            "[SLA BREACHED {}] priority {before} -> {after}",
            as_utc(now).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        );
        let updated = sqlx::query(
            "UPDATE operator_cases
                SET priority = $2::\"OperatorCasePriority\",
                    resolution_notes = left(coalesce(resolution_notes, '') || E'\\n' || $3, 8000),
                    updated_at = $4
              WHERE id = $1::uuid AND state <> 'RESOLVED'",
        )
        .bind(id)
        .bind(after)
        .bind(&note)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?
        .rows_affected();
        if updated == 0 {
            tx.commit().await.map_err(db_error)?;
            return Ok(0);
        }
        let mut recipients = self.staff_for(&mut tx, &["OPERATOR"], &[]).await?;
        if let Some(assignee) = assignee {
            if !recipients.contains(&assignee) {
                recipients.push(assignee);
            }
        }
        let payload = json!({
            "kind": "Operator case",
            "ref": id.to_string(),
            "action": format!("Priority {before} is now {after}."),
        });
        notify_staff(
            &mut tx,
            &sla_breach_notice(),
            &format!("deadline:operator-case:{id}:BREACH"),
            &payload,
            &recipients,
            self.cipher(),
        )
        .await?;
        write_system_audit(
            &mut tx,
            &SystemAudit::new(
                "OPERATOR_CASE_SLA_BREACHED",
                "OPERATOR_CASE",
                &id.to_string(),
                json!({ "priority": before }),
                json!({
                    "priority": after,
                    "dueAt": as_utc(due).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                }),
            ),
        )
        .await?;
        tx.commit().await.map_err(db_error)?;
        Ok(1)
    }

    // ---------------------------------------------------------------------------------------------
    // AML cases
    // ---------------------------------------------------------------------------------------------

    async fn run_aml_cases(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let mut processed = 0_u64;
        let reminders = sqlx::query(
            "SELECT c.id AS id, c.assigned_reviewer_id, c.sla_due_at
               FROM aml_cases c
              WHERE c.status::text = ANY($1::text[]) AND c.sla_due_at IS NOT NULL
                AND c.sla_due_at > $2 AND c.sla_due_at <= $3
                AND NOT EXISTS (SELECT 1 FROM deadline_stages s
                                 WHERE s.subject_type = 'AML_CASE' AND s.subject_id = c.id::text
                                   AND s.stage = 'REMINDER')
              ORDER BY c.sla_due_at ASC LIMIT $4",
        )
        .bind(AML_OPEN.map(str::to_owned).to_vec())
        .bind(now)
        .bind(now + chrono::Duration::minutes(self.config.case_reminder_lead_minutes.max(1)))
        .bind(self.config.batch_size.max(1))
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("AML reminders: {error}")))?;
        for row in reminders {
            let id: Uuid = row.try_get("id").map_err(row_error)?;
            let reviewer: Option<Uuid> = row.try_get("assigned_reviewer_id").map_err(row_error)?;
            let due: Option<NaiveDateTime> = row.try_get("sla_due_at").map_err(row_error)?;
            let Some(due) = due else { continue };
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            if !claim_stage(&mut tx, "AML_CASE", &id.to_string(), "REMINDER", None).await? {
                tx.commit().await.map_err(db_error)?;
                continue;
            }
            let recipients = match reviewer {
                Some(user) => vec![user],
                None => {
                    self.staff_for(&mut tx, &["MLRO", "COMPLIANCE"], &[])
                        .await?
                }
            };
            // Only the case id travels: nothing about the subject, the trigger or the severity.
            notify_staff(
                &mut tx,
                &sla_reminder_notice(),
                &format!("deadline:aml-case:{id}:REMINDER"),
                &json!({
                    "kind": "AML case",
                    "ref": id.to_string(),
                    "minutes": minutes_until(due, now),
                }),
                &recipients,
                self.cipher(),
            )
            .await?;
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "DEADLINE_REMINDER_SENT",
                    "AML_CASE",
                    &id.to_string(),
                    json!({}),
                    json!({
                        "stage": "REMINDER",
                        "dueAt": as_utc(due).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        "recipients": recipients.len(),
                    }),
                ),
            )
            .await?;
            tx.commit().await.map_err(db_error)?;
            processed += 1;
        }

        let breaches = sqlx::query(
            "SELECT c.id AS id, c.assigned_reviewer_id, c.sla_due_at
               FROM aml_cases c
              WHERE c.status::text = ANY($1::text[]) AND c.sla_due_at IS NOT NULL
                AND c.sla_due_at <= $2 AND c.sla_due_at > $3
                AND NOT EXISTS (SELECT 1 FROM deadline_stages s
                                 WHERE s.subject_type = 'AML_CASE' AND s.subject_id = c.id::text
                                   AND s.stage = 'BREACH')
              ORDER BY c.sla_due_at ASC LIMIT $4",
        )
        .bind(AML_OPEN.map(str::to_owned).to_vec())
        .bind(now)
        .bind(now - chrono::Duration::milliseconds(self.config.catchup_ms()))
        .bind(self.config.batch_size.max(1))
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("AML breaches: {error}")))?;
        for row in breaches {
            let id: Uuid = row.try_get("id").map_err(row_error)?;
            let reviewer: Option<Uuid> = row.try_get("assigned_reviewer_id").map_err(row_error)?;
            let due: Option<NaiveDateTime> = row.try_get("sla_due_at").map_err(row_error)?;
            let Some(due) = due else { continue };
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            if !claim_stage(&mut tx, "AML_CASE", &id.to_string(), "BREACH", None).await? {
                tx.commit().await.map_err(db_error)?;
                continue;
            }
            let notes = format!(
                "AML case {id} passed its review deadline ({}). Review it or reassign it.",
                as_utc(due).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            );
            let escalation = raise_keyed_case(
                &mut tx,
                &KeyedCaseInput {
                    kind: CaseKind::ManualReview,
                    priority: MonitorPriority::P1,
                    subject_key: &format!("aml.sla_breached:{id}"),
                    attempt_id: None,
                    reconciliation_item_id: None,
                    notes: &notes,
                    sla_hours: self.sla_hours("AML_CASE", "HIGH"),
                    now,
                    dedupe_on_attempt: false,
                    title: None,
                },
            )
            .await?;
            let mut recipients = self
                .staff_for(&mut tx, &["MLRO", "COMPLIANCE"], &[])
                .await?;
            if let Some(reviewer) = reviewer {
                if !recipients.contains(&reviewer) {
                    recipients.push(reviewer);
                }
            }
            notify_staff(
                &mut tx,
                &sla_breach_notice(),
                &format!("deadline:aml-case:{id}:BREACH"),
                &json!({
                    "kind": "AML case",
                    "ref": id.to_string(),
                    "action": "An escalation case was opened.",
                }),
                &recipients,
                self.cipher(),
            )
            .await?;
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "AML_CASE_SLA_BREACHED",
                    "AML_CASE",
                    &id.to_string(),
                    json!({}),
                    json!({
                        "dueAt": as_utc(due).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        "escalationCaseId": escalation.id,
                    }),
                ),
            )
            .await?;
            tx.commit().await.map_err(db_error)?;
            processed += 1;
        }
        Ok(processed)
    }

    // ---------------------------------------------------------------------------------------------
    // join requests
    // ---------------------------------------------------------------------------------------------

    async fn run_join_requests(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let mut processed = 0_u64;
        let reminders = sqlx::query(
            "SELECT j.id AS id, j.assigned_reviewer_id, j.sla_due_at
               FROM join_requests j
              WHERE j.status::text = ANY($1::text[]) AND j.sla_due_at IS NOT NULL
                AND j.sla_due_at > $2 AND j.sla_due_at <= $3
                AND NOT EXISTS (SELECT 1 FROM deadline_stages s
                                 WHERE s.subject_type = 'JOIN_REQUEST' AND s.subject_id = j.id::text
                                   AND s.stage = 'REMINDER')
              ORDER BY j.sla_due_at ASC LIMIT $4",
        )
        .bind(
            ["SUBMITTED", "IN_REVIEW", "INFO_REQUESTED"]
                .map(str::to_owned)
                .to_vec(),
        )
        .bind(now)
        .bind(now + chrono::Duration::hours(self.config.join_reminder_lead_hours.max(1)))
        .bind(self.config.batch_size.max(1))
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("join request reminders: {error}")))?;
        for row in reminders {
            let id: Uuid = row.try_get("id").map_err(row_error)?;
            let reviewer: Option<Uuid> = row.try_get("assigned_reviewer_id").map_err(row_error)?;
            let due: Option<NaiveDateTime> = row.try_get("sla_due_at").map_err(row_error)?;
            let Some(due) = due else { continue };
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            if !claim_stage(&mut tx, "JOIN_REQUEST", &id.to_string(), "REMINDER", None).await? {
                tx.commit().await.map_err(db_error)?;
                continue;
            }
            let recipients = match reviewer {
                Some(user) => vec![user],
                None => {
                    self.staff_for(&mut tx, &["COMPLIANCE", "OPERATOR"], &[])
                        .await?
                }
            };
            notify_staff(
                &mut tx,
                &sla_reminder_notice(),
                &format!("deadline:join-request:{id}:REMINDER"),
                &json!({
                    "kind": "Join request",
                    "ref": id.to_string(),
                    "minutes": minutes_until(due, now),
                }),
                &recipients,
                self.cipher(),
            )
            .await?;
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "DEADLINE_REMINDER_SENT",
                    "JOIN_REQUEST",
                    &id.to_string(),
                    json!({}),
                    json!({
                        "stage": "REMINDER",
                        "dueAt": as_utc(due).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        "recipients": recipients.len(),
                    }),
                ),
            )
            .await?;
            tx.commit().await.map_err(db_error)?;
            processed += 1;
        }
        Ok(processed)
    }

    // ---------------------------------------------------------------------------------------------
    // disputes
    // ---------------------------------------------------------------------------------------------

    async fn run_disputes(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let mut processed = 0_u64;
        let mut hours = self.config.dispute_reminder_hours.clone();
        hours.sort_unstable_by(|left, right| right.cmp(left));
        for (index, upper) in hours.iter().enumerate() {
            let lower = hours.get(index + 1).copied().unwrap_or(0);
            let stage = format!("T{upper}H");
            // audited: static fragments only (`NO_EVIDENCE` is a constant).
            let sql = format!(
                "SELECT d.id AS id, d.external_dispute_ref AS reference, d.evidence_due_at,
                        a.merchant_id
                   FROM disputes d JOIN payment_attempts a ON a.id = d.attempt_id
                  WHERE d.status::text = ANY($1::text[]) AND {NO_EVIDENCE}
                    AND d.evidence_due_at > $2 AND d.evidence_due_at <= $3
                    AND NOT EXISTS (SELECT 1 FROM deadline_stages s
                                     WHERE s.subject_type = 'DISPUTE' AND s.subject_id = d.id::text
                                       AND s.stage = $4)
                  ORDER BY d.evidence_due_at ASC LIMIT $5"
            );
            let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(["OPENED", "EVIDENCE_REQUESTED"].map(str::to_owned).to_vec())
                .bind(now + chrono::Duration::hours(lower))
                .bind(now + chrono::Duration::hours(*upper))
                .bind(&stage)
                .bind(self.config.batch_size.max(1))
                .fetch_all(&self.config.pool)
                .await
                .map_err(|error| WorkerError::Failed(format!("dispute reminders: {error}")))?;
            for row in rows {
                let id: Uuid = row.try_get("id").map_err(row_error)?;
                let reference: String = row.try_get("reference").map_err(row_error)?;
                let due: Option<NaiveDateTime> =
                    row.try_get("evidence_due_at").map_err(row_error)?;
                let merchant_id: Uuid = row.try_get("merchant_id").map_err(row_error)?;
                let Some(due) = due else { continue };
                let mut tx = self.config.pool.begin().await.map_err(db_error)?;
                if !claim_stage(&mut tx, "DISPUTE", &id.to_string(), &stage, None).await? {
                    tx.commit().await.map_err(db_error)?;
                    continue;
                }
                let remaining = ((due - now).num_milliseconds() as f64 / HOUR_MS as f64)
                    .round()
                    .max(1.0) as i64;
                notify_merchant_cached(
                    &mut tx,
                    &dispute_evidence_due_notice(),
                    &format!("deadline:dispute:{id}:{stage}"),
                    &json!({ "reference": reference, "hours": remaining }),
                    merchant_id,
                    self.cipher(),
                    Some(&self.merchant_cache),
                )
                .await?;
                let finance = self.staff_for(&mut tx, &["FINANCE"], &[]).await?;
                notify_staff(
                    &mut tx,
                    &sla_reminder_notice(),
                    &format!("deadline:dispute:{id}:{stage}"),
                    &json!({
                        "kind": "Dispute",
                        "ref": reference,
                        "minutes": remaining.saturating_mul(60),
                    }),
                    &finance,
                    self.cipher(),
                )
                .await?;
                write_system_audit(
                    &mut tx,
                    &SystemAudit::new(
                        "DEADLINE_REMINDER_SENT",
                        "DISPUTE",
                        &id.to_string(),
                        json!({}),
                        json!({
                            "stage": stage,
                            "evidenceDueAt": as_utc(due).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        }),
                    ),
                )
                .await?;
                tx.commit().await.map_err(db_error)?;
                processed += 1;
            }
        }

        // audited: static fragments only (`NO_EVIDENCE` is a constant).
        let expired_sql = format!(
            "SELECT d.id AS id, d.external_dispute_ref AS reference, d.evidence_due_at,
                    d.status::text AS status, a.merchant_id
               FROM disputes d JOIN payment_attempts a ON a.id = d.attempt_id
              WHERE d.status::text = ANY($1::text[]) AND {NO_EVIDENCE}
                AND d.evidence_due_at <= $2 AND d.evidence_due_at > $3
                AND NOT EXISTS (SELECT 1 FROM deadline_stages s
                                 WHERE s.subject_type = 'DISPUTE' AND s.subject_id = d.id::text
                                   AND s.stage = 'EXPIRY')
              ORDER BY d.evidence_due_at ASC LIMIT $4"
        );
        let expired = sqlx::query(sqlx::AssertSqlSafe(expired_sql.as_str()))
            .bind(["OPENED", "EVIDENCE_REQUESTED"].map(str::to_owned).to_vec())
            .bind(now)
            .bind(now - chrono::Duration::milliseconds(self.config.catchup_ms()))
            .bind(self.config.batch_size.max(1))
            .fetch_all(&self.config.pool)
            .await
            .map_err(|error| WorkerError::Failed(format!("dispute expiry: {error}")))?;
        for row in expired {
            let id: Uuid = row.try_get("id").map_err(row_error)?;
            let reference: String = row.try_get("reference").map_err(row_error)?;
            let due: Option<NaiveDateTime> = row.try_get("evidence_due_at").map_err(row_error)?;
            let status: String = row.try_get("status").map_err(row_error)?;
            let merchant_id: Uuid = row.try_get("merchant_id").map_err(row_error)?;
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            if !claim_stage(&mut tx, "DISPUTE", &id.to_string(), "EXPIRY", None).await? {
                tx.commit().await.map_err(db_error)?;
                continue;
            }
            let changed = sqlx::query(
                "UPDATE disputes SET status = 'EXPIRED', outcome_at = $2, updated_at = $2
                  WHERE id = $1::uuid AND status::text = ANY($3::text[])",
            )
            .bind(id)
            .bind(now)
            .bind(["OPENED", "EVIDENCE_REQUESTED"].map(str::to_owned).to_vec())
            .execute(&mut *tx)
            .await
            .map_err(db_error)?
            .rows_affected();
            if changed == 0 {
                tx.commit().await.map_err(db_error)?;
                continue;
            }
            // The merchant webhook (AUTO-34), in the same transaction as the expiry.
            sqlx::query(
                "INSERT INTO outbox_events (topic, aggregate_type, aggregate_id, merchant_id, payload_json)
                 SELECT 'dispute.closed', 'DISPUTE', d.id::text, a.merchant_id,
                        jsonb_build_object('disputeId', d.id::text, 'outcome', 'LOST',
                                           'reason', 'EVIDENCE_NOT_SUBMITTED', 'amount', d.amount::text,
                                           'occurredAt', $2::text)
                   FROM disputes d JOIN payment_attempts a ON a.id = d.attempt_id
                  WHERE d.id = $1::uuid",
            )
            .bind(id)
            .bind(as_utc(now).to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
            let notes = format!(
                "Dispute {reference} passed its evidence deadline without evidence and was closed as LOST by default. \
                 Approve its chargeback adjustment to book the reserve loss. A later provider ruling in the merchant's \
                 favour is booked with CHARGEBACK_WON."
            );
            let finance_case = raise_keyed_case(
                &mut tx,
                &KeyedCaseInput {
                    kind: CaseKind::ManualReview,
                    priority: MonitorPriority::P2,
                    subject_key: &format!("dispute.expired:{id}"),
                    attempt_id: None,
                    reconciliation_item_id: None,
                    notes: &notes,
                    sla_hours: self.sla_hours("DISPUTE", "STANDARD"),
                    now,
                    dedupe_on_attempt: false,
                    title: None,
                },
            )
            .await?;
            notify_merchant_cached(
                &mut tx,
                &dispute_expired_notice(),
                &format!("deadline:dispute:{id}:EXPIRY"),
                &json!({ "reference": reference }),
                merchant_id,
                self.cipher(),
                Some(&self.merchant_cache),
            )
            .await?;
            let finance = self.staff_for(&mut tx, &["FINANCE"], &[]).await?;
            notify_staff(
                &mut tx,
                &sla_breach_notice(),
                &format!("deadline:dispute:{id}:EXPIRY"),
                &json!({
                    "kind": "Dispute",
                    "ref": reference,
                    "action": "It was closed as lost by default; a finance case asks for the chargeback approval.",
                }),
                &finance,
                self.cipher(),
            )
            .await?;
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "DISPUTE_EXPIRED_LOST_BY_DEFAULT",
                    "DISPUTE",
                    &id.to_string(),
                    json!({ "status": status }),
                    json!({
                        "status": "EXPIRED",
                        "outcome": "LOST",
                        "evidenceDueAt": due.map(|value| as_utc(value).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
                        "financeCaseId": finance_case.id,
                    }),
                ),
            )
            .await?;
            tx.commit().await.map_err(db_error)?;
            processed += 1;
        }

        let sla_ms = self.dispute_ruling_days().max(0).saturating_mul(DAY_MS);
        let overdue = sqlx::query(
            "SELECT d.id AS id, d.external_dispute_ref AS reference, d.updated_at
               FROM disputes d
              WHERE d.status::text = 'EVIDENCE_SUBMITTED' AND d.updated_at <= $1 AND d.updated_at > $2
                AND NOT EXISTS (SELECT 1 FROM deadline_stages s
                                 WHERE s.subject_type = 'DISPUTE' AND s.subject_id = d.id::text
                                   AND s.stage = 'RULING_OVERDUE')
              ORDER BY d.updated_at ASC LIMIT $3",
        )
        .bind(now - chrono::Duration::milliseconds(sla_ms))
        .bind(now - chrono::Duration::milliseconds(sla_ms + self.config.catchup_ms()))
        .bind(self.config.batch_size.max(1))
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("dispute ruling overdue: {error}")))?;
        for row in overdue {
            let id: Uuid = row.try_get("id").map_err(row_error)?;
            let reference: String = row.try_get("reference").map_err(row_error)?;
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            if !claim_stage(&mut tx, "DISPUTE", &id.to_string(), "RULING_OVERDUE", None).await? {
                tx.commit().await.map_err(db_error)?;
                continue;
            }
            let notes = format!(
                "Dispute {reference} has had its evidence with the provider for more than {} days without a ruling. Ask the provider for the outcome.",
                self.dispute_ruling_days()
            );
            let finance_case = raise_keyed_case(
                &mut tx,
                &KeyedCaseInput {
                    kind: CaseKind::ManualReview,
                    priority: MonitorPriority::P2,
                    subject_key: &format!("dispute.ruling_overdue:{id}"),
                    attempt_id: None,
                    reconciliation_item_id: None,
                    notes: &notes,
                    sla_hours: self.sla_hours("DISPUTE", "STANDARD"),
                    now,
                    dedupe_on_attempt: false,
                    title: None,
                },
            )
            .await?;
            let finance = self.staff_for(&mut tx, &["FINANCE"], &[]).await?;
            notify_staff(
                &mut tx,
                &sla_breach_notice(),
                &format!("deadline:dispute:{id}:RULING_OVERDUE"),
                &json!({
                    "kind": "Dispute",
                    "ref": reference,
                    "action": "The provider's ruling is overdue; a finance case was opened.",
                }),
                &finance,
                self.cipher(),
            )
            .await?;
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "DISPUTE_RULING_OVERDUE",
                    "DISPUTE",
                    &id.to_string(),
                    json!({}),
                    json!({
                        "rulingSlaDays": self.dispute_ruling_days(),
                        "financeCaseId": finance_case.id,
                    }),
                ),
            )
            .await?;
            tx.commit().await.map_err(db_error)?;
            processed += 1;
        }
        Ok(processed)
    }

    // ---------------------------------------------------------------------------------------------
    // cash-outs (business hours)
    // ---------------------------------------------------------------------------------------------

    async fn run_cashouts(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let calendar = self
            .config
            .calendar()
            .with_holidays(load_platform_holidays(&self.config.pool).await?);
        let open = sqlx::query(
            "SELECT c.id AS id, c.created_at, c.amount::text AS amount, c.merchant_id
               FROM cashout_requests c JOIN merchants m ON m.id = c.merchant_id
              WHERE c.state::text = ANY($1::text[]) AND m.status::text = 'ACTIVE'
              ORDER BY c.created_at ASC LIMIT $2",
        )
        .bind(["PENDING", "PROCESSING"].map(str::to_owned).to_vec())
        .bind(self.config.batch_size.max(1).saturating_mul(5))
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("cash-out deadlines: {error}")))?;
        if open.is_empty() {
            return Ok(0);
        }
        let mut processed = 0_u64;
        let now_utc = as_utc(now);
        for row in open {
            let id: Uuid = row.try_get("id").map_err(row_error)?;
            let created: NaiveDateTime = row.try_get("created_at").map_err(row_error)?;
            let amount: String = row.try_get("amount").map_err(row_error)?;
            let hours = match business_hours_between(as_utc(created), now_utc, &calendar) {
                Ok(hours) => hours,
                Err(error) => {
                    warn!(%error, "cash-out business hours unavailable");
                    0.0
                }
            };
            let reached = reached_cashout_stages(
                hours,
                self.cashout_sla_hours(),
                self.config.cashout_reminder_ratio,
            );
            if reached.is_empty() {
                continue;
            }
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            let mut won: Vec<&'static str> = Vec::new();
            for stage in &reached {
                let detail = json!({ "businessHours": round_two(hours) });
                if claim_stage(&mut tx, "CASHOUT", &id.to_string(), stage, Some(&detail)).await? {
                    won.push(stage);
                }
            }
            let Some(top) = won.last().copied() else {
                tx.commit().await.map_err(db_error)?;
                continue;
            };
            let reference = id.to_string();
            if top == "REMIND_75" {
                let finance = self.staff_for(&mut tx, &["FINANCE"], &[]).await?;
                let minutes = ((self.cashout_sla_hours() - hours) * 60.0).round().max(1.0) as i64;
                notify_staff(
                    &mut tx,
                    &sla_reminder_notice(),
                    &format!("deadline:cashout:{reference}:{top}"),
                    &json!({ "kind": "Cash-out", "ref": reference, "minutes": minutes }),
                    &finance,
                    self.cipher(),
                )
                .await?;
            } else {
                let level = if top == "BREACH_100" { 1 } else { 2 };
                let priority = if level == 1 {
                    MonitorPriority::P2
                } else {
                    MonitorPriority::P1
                };
                let notes = format!(
                    "Cash-out {reference} ({amount}) has been open for {:.1} business hours, {} its {} hour operator SLA. Pay it, reject it, or document the hold.",
                    hours,
                    if level == 1 { "past" } else { "twice" },
                    self.cashout_sla_hours()
                );
                let escalation = raise_keyed_case(
                    &mut tx,
                    &KeyedCaseInput {
                        kind: CaseKind::ManualReview,
                        priority,
                        subject_key: &format!("cashout.sla:{reference}:{level}"),
                        attempt_id: None,
                        reconciliation_item_id: None,
                        notes: &notes,
                        sla_hours: self.sla_hours("CASHOUT", "HIGH"),
                        now,
                        dedupe_on_attempt: false,
                        title: None,
                    },
                )
                .await?;
                let mut recipients = self.staff_for(&mut tx, &["FINANCE"], &[]).await?;
                if level == 2 {
                    for user in self.staff_for(&mut tx, &["COMPLIANCE"], &[]).await? {
                        if !recipients.contains(&user) {
                            recipients.push(user);
                        }
                    }
                }
                notify_staff(
                    &mut tx,
                    &sla_breach_notice(),
                    &format!("deadline:cashout:{reference}:{top}"),
                    &json!({
                        "kind": "Cash-out",
                        "ref": reference,
                        "action": format!("A {} case was opened.", if level == 1 { "P2" } else { "P1" }),
                    }),
                    &recipients,
                    self.cipher(),
                )
                .await?;
                write_system_audit(
                    &mut tx,
                    &SystemAudit::new(
                        "CASHOUT_SLA_BREACHED",
                        "CASHOUT_REQUEST",
                        &reference,
                        json!({}),
                        json!({
                            "stage": top,
                            "businessHours": round_two(hours),
                            "slaBusinessHours": self.cashout_sla_hours(),
                            "caseId": escalation.id,
                        }),
                    ),
                )
                .await?;
            }
            tx.commit().await.map_err(db_error)?;
            processed += 1;
        }
        Ok(processed)
    }

    // ---------------------------------------------------------------------------------------------
    // emergency actions (decision D7)
    // ---------------------------------------------------------------------------------------------

    async fn run_emergency(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let approvals = sqlx::query(
            "SELECT id AS id, subject_type, subject_id, maker_user_id, ratify_due_at, payload_diff_json
               FROM approval_requests
              WHERE mode::text = 'EMERGENCY_RATIFICATION' AND state::text = 'PENDING_REVIEW'
                AND checker_user_id IS NULL AND ratify_due_at IS NOT NULL
              ORDER BY ratify_due_at ASC LIMIT $1",
        )
        .bind(self.config.batch_size.max(1))
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("emergency deadlines: {error}")))?;
        let mut processed = 0_u64;
        let mut reminders = self.config.emergency_reminder_hours.clone();
        reminders.sort_unstable_by(|left, right| right.cmp(left));
        let now_utc = as_utc(now);
        for approval in approvals {
            let id: Uuid = approval.try_get("id").map_err(row_error)?;
            let subject_type: String = approval.try_get("subject_type").map_err(row_error)?;
            let subject_id: String = approval.try_get("subject_id").map_err(row_error)?;
            let maker: Option<Uuid> = approval.try_get("maker_user_id").map_err(row_error)?;
            let due: Option<NaiveDateTime> =
                approval.try_get("ratify_due_at").map_err(row_error)?;
            let payload_diff: Value = approval.try_get("payload_diff_json").unwrap_or(Value::Null);
            let Some(due) = due else { continue };
            let due_utc = as_utc(due);
            let since_due_ms = (now_utc - due_utc).num_milliseconds();
            let exclude: Vec<Uuid> = maker.into_iter().collect();

            if since_due_ms < 0 {
                let reached: Vec<i64> = reminders
                    .iter()
                    .copied()
                    .filter(|hours| -since_due_ms <= hours.saturating_mul(HOUR_MS))
                    .collect();
                if reached.is_empty() {
                    continue;
                }
                let mut tx = self.config.pool.begin().await.map_err(db_error)?;
                let mut won: Vec<i64> = Vec::new();
                for hours in &reached {
                    if claim_stage(
                        &mut tx,
                        "EMERGENCY_APPROVAL",
                        &id.to_string(),
                        &format!("REMIND_{hours}H"),
                        None,
                    )
                    .await?
                    {
                        won.push(*hours);
                    }
                }
                let Some(hours) = won.iter().copied().min() else {
                    tx.commit().await.map_err(db_error)?;
                    continue;
                };
                let recipients = self.staff_for(&mut tx, &RATIFIER_ROLES, &exclude).await?;
                notify_staff(
                    &mut tx,
                    &sla_reminder_notice(),
                    &format!("deadline:emergency:{id}:REMIND_{hours}H"),
                    &json!({
                        "kind": "Emergency action awaiting ratification",
                        "ref": format!("{subject_type} {subject_id}"),
                        "minutes": ((-since_due_ms as f64) / 60_000.0).round().max(1.0) as i64,
                    }),
                    &recipients,
                    self.cipher(),
                )
                .await?;
                write_system_audit(
                    &mut tx,
                    &SystemAudit::new(
                        "DEADLINE_REMINDER_SENT",
                        "APPROVAL_REQUEST",
                        &id.to_string(),
                        json!({}),
                        json!({
                            "stage": format!("REMIND_{hours}H"),
                            "ratifyDueAt": due_utc.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        }),
                    ),
                )
                .await?;
                tx.commit().await.map_err(db_error)?;
                processed += 1;
                continue;
            }

            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            let mut acted = 0_u64;
            let mut reverted = false;
            if claim_stage(
                &mut tx,
                "EMERGENCY_APPROVAL",
                &id.to_string(),
                "OVERDUE",
                None,
            )
            .await?
            {
                acted += 1;
                if subject_type != "MERCHANT" {
                    if let Some(reverter) = self.reverters.get(&subject_type) {
                        let approval_view = EmergencyApproval {
                            id,
                            subject_type: subject_type.clone(),
                            subject_id: subject_id.clone(),
                            payload_diff_json: payload_diff.clone(),
                        };
                        reverted = reverter.revert(&mut tx, &approval_view).await?;
                        if reverted {
                            sqlx::query(
                                "UPDATE approval_requests
                                    SET state = 'EXPIRED', rejection_reason = 'EMERGENCY_NOT_RATIFIED: reverted', updated_at = $2
                                  WHERE id = $1::uuid AND state::text = 'PENDING_REVIEW'",
                            )
                            .bind(id)
                            .bind(now)
                            .execute(&mut *tx)
                            .await
                            .map_err(db_error)?;
                            write_system_audit(
                                &mut tx,
                                &SystemAudit::new(
                                    "EMERGENCY_ACTION_REVERTED",
                                    &subject_type,
                                    &subject_id,
                                    json!({}),
                                    json!({
                                        "approvalRequestId": id,
                                        "ratifyDueAt": due_utc.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                                    }),
                                ),
                            )
                            .await?;
                        }
                    }
                }
                let detail = if subject_type == "MERCHANT" {
                    "The suspension stays in force and is lifted automatically if it is still unratified 48 hours after the deadline."
                        .to_owned()
                } else if reverted {
                    "The emergency change was reverted to the last ratified values.".to_owned()
                } else {
                    format!(
                        "No automatic revert is registered for {subject_type}: revert it manually."
                    )
                };
                let notes = format!(
                    "Emergency action on {subject_type} {subject_id} (approval {id}) was not ratified by {}. {detail}",
                    due_utc.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                );
                raise_keyed_case(
                    &mut tx,
                    &KeyedCaseInput {
                        kind: CaseKind::ManualReview,
                        priority: MonitorPriority::P1,
                        subject_key: &format!("emergency.unratified:{id}"),
                        attempt_id: None,
                        reconciliation_item_id: None,
                        notes: &notes,
                        sla_hours: self.sla_hours("INCIDENT", "CRITICAL").clamp(1, 4),
                        now,
                        dedupe_on_attempt: false,
                        title: None,
                    },
                )
                .await?;
                let recipients = self.staff_for(&mut tx, &RATIFIER_ROLES, &exclude).await?;
                notify_staff(
                    &mut tx,
                    &sla_breach_notice(),
                    &format!("deadline:emergency:{id}:OVERDUE"),
                    &json!({
                        "kind": "Emergency action",
                        "ref": format!("{subject_type} {subject_id}"),
                        "action": detail,
                    }),
                    &recipients,
                    self.cipher(),
                )
                .await?;
                write_system_audit(
                    &mut tx,
                    &SystemAudit::new(
                        "EMERGENCY_ACTION_UNRATIFIED",
                        "APPROVAL_REQUEST",
                        &id.to_string(),
                        json!({}),
                        json!({
                            "ratifyDueAt": due_utc.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                            "subjectType": subject_type,
                            "subjectId": subject_id,
                            "reverted": reverted,
                        }),
                    ),
                )
                .await?;
            }

            let grace_end =
                due_utc + chrono::Duration::hours(self.config.emergency_grace_hours.max(0));
            // A reverted change closes the approval: nothing is left to escalate or lift.
            if !reverted && now_utc >= grace_end {
                if claim_stage(&mut tx, "EMERGENCY_APPROVAL", &id.to_string(), "LIFT", None).await?
                {
                    acted += 1;
                    self.lift_suspension(&mut tx, now, id, &subject_type, &subject_id, due)
                        .await?;
                }
                tx.commit().await.map_err(db_error)?;
                if acted > 0 {
                    processed += 1;
                }
                continue;
            }

            if !reverted {
                let escalate_every = self
                    .config
                    .emergency_escalate_every_hours
                    .max(1)
                    .saturating_mul(HOUR_MS);
                let round = since_due_ms / escalate_every;
                if round >= 1
                    && claim_stage(
                        &mut tx,
                        "EMERGENCY_APPROVAL",
                        &id.to_string(),
                        &format!("ESCALATE_{round}"),
                        None,
                    )
                    .await?
                {
                    acted += 1;
                    let recipients = self.staff_for(&mut tx, &RATIFIER_ROLES, &exclude).await?;
                    notify_staff(
                        &mut tx,
                        &sla_breach_notice(),
                        &format!("deadline:emergency:{id}:ESCALATE_{round}"),
                        &json!({
                            "kind": "Emergency action",
                            "ref": format!("{subject_type} {subject_id}"),
                            "action": format!(
                                "Still unratified {} hours after its deadline.",
                                (since_due_ms as f64 / HOUR_MS as f64).round() as i64
                            ),
                        }),
                        &recipients,
                        self.cipher(),
                    )
                    .await?;
                    write_system_audit(
                        &mut tx,
                        &SystemAudit::new(
                            "EMERGENCY_ACTION_ESCALATED",
                            "APPROVAL_REQUEST",
                            &id.to_string(),
                            json!({}),
                            json!({
                                "round": round,
                                "hoursOverdue": (since_due_ms as f64 / HOUR_MS as f64).round() as i64,
                            }),
                        ),
                    )
                    .await?;
                }
            }
            tx.commit().await.map_err(db_error)?;
            if acted > 0 {
                processed += 1;
            }
        }
        Ok(processed)
    }

    async fn lift_suspension(
        &self,
        tx: &mut PgConnection,
        now: NaiveDateTime,
        approval_id: Uuid,
        subject_type: &str,
        subject_id: &str,
        due: NaiveDateTime,
    ) -> Result<(), WorkerError> {
        sqlx::query(
            "UPDATE approval_requests
                SET state = 'EXPIRED', rejection_reason = 'EMERGENCY_NOT_RATIFIED: lifted', updated_at = $2
              WHERE id = $1::uuid AND state::text = 'PENDING_REVIEW'",
        )
        .bind(approval_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        if subject_type != "MERCHANT" {
            let notes = format!(
                "The emergency action on {subject_type} {subject_id} (approval {approval_id}) was not ratified within the grace period and its approval was closed. It was NOT reverted automatically: revert it manually."
            );
            raise_keyed_case(
                tx,
                &KeyedCaseInput {
                    kind: CaseKind::ManualReview,
                    priority: MonitorPriority::P1,
                    subject_key: &format!("emergency.lifted:{approval_id}"),
                    attempt_id: None,
                    reconciliation_item_id: None,
                    notes: &notes,
                    sla_hours: self.sla_hours("INCIDENT", "CRITICAL").clamp(1, 4),
                    now,
                    dedupe_on_attempt: false,
                    title: None,
                },
            )
            .await?;
            return Ok(());
        }
        let previous: Option<String> = sqlx::query_scalar(
            "SELECT old_value FROM detail_change_logs
              WHERE approval_request_id = $1::uuid AND field_name = '/status'
              ORDER BY created_at ASC LIMIT 1",
        )
        .bind(approval_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let restore_to = match previous.as_deref() {
            Some(value)
                if !value.is_empty()
                    && value
                        .chars()
                        .all(|character| character.is_ascii_uppercase() || character == '_')
                    && value != "SUSPENDED" =>
            {
                value.to_owned()
            }
            _ => "ACTIVE".to_owned(),
        };
        let merchant_id = Uuid::parse_str(subject_id).ok();
        let lifted = match merchant_id {
            Some(merchant_id) => sqlx::query(
                "UPDATE merchants
                    SET status = $2::\"MerchantStatus\", suspended_at = NULL,
                        suspension_reason_code = NULL, suspension_notes = NULL,
                        version = version + 1, updated_at = $3
                  WHERE id = $1::uuid AND status::text = 'SUSPENDED'",
            )
            .bind(merchant_id)
            .bind(&restore_to)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?
            .rows_affected(),
            None => 0,
        };
        write_system_audit(
            tx,
            &SystemAudit::new(
                "EMERGENCY_ACTION_LIFTED",
                "MERCHANT",
                subject_id,
                json!({ "status": "SUSPENDED" }),
                json!({
                    "status": if lifted > 0 { restore_to.clone() } else { "UNCHANGED".to_owned() },
                    "approvalRequestId": approval_id,
                    "ratifyDueAt": as_utc(due).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                    "reason": "NOT_RATIFIED_WITHIN_GRACE",
                }),
            ),
        )
        .await?;
        let notes = if lifted > 0 {
            format!(
                "The emergency suspension of merchant {subject_id} (approval {approval_id}) was not ratified within {} hours of its deadline and was LIFTED (status {restore_to}). Review whether a regular suspension is needed.",
                self.config.emergency_grace_hours
            )
        } else {
            format!(
                "The emergency suspension approval {approval_id} was closed unratified, but the merchant {subject_id} was no longer suspended, so nothing was lifted."
            )
        };
        raise_keyed_case(
            tx,
            &KeyedCaseInput {
                kind: CaseKind::ManualReview,
                priority: MonitorPriority::P1,
                subject_key: &format!("emergency.lifted:{approval_id}"),
                attempt_id: None,
                reconciliation_item_id: None,
                notes: &notes,
                sla_hours: self.sla_hours("INCIDENT", "CRITICAL").clamp(1, 4),
                now,
                dedupe_on_attempt: false,
                title: None,
            },
        )
        .await?;
        if lifted > 0 {
            if let Some(merchant_id) = merchant_id {
                // The merchant learns only that the suspension ended.
                notify_merchant_cached(
                    tx,
                    &suspension_ended_notice(),
                    &format!("deadline:emergency:{approval_id}:LIFT"),
                    &json!({}),
                    merchant_id,
                    self.cipher(),
                    Some(&self.merchant_cache),
                )
                .await?;
            }
            let recipients = self.staff_for(tx, &RATIFIER_ROLES, &[]).await?;
            notify_staff(
                tx,
                &sla_breach_notice(),
                &format!("deadline:emergency:{approval_id}:LIFT"),
                &json!({
                    "kind": "Emergency suspension",
                    "ref": format!("MERCHANT {subject_id}"),
                    "action": "It was lifted automatically because nobody ratified it.",
                }),
                &recipients,
                self.cipher(),
            )
            .await?;
        }
        Ok(())
    }

    // ---------------------------------------------------------------------------------------------
    // regulatory reports
    // ---------------------------------------------------------------------------------------------

    async fn run_reports(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let calendar = self
            .config
            .calendar()
            .with_holidays(load_platform_holidays(&self.config.pool).await?);
        let now_utc = as_utc(now);
        let window_ms = self.config.catchup_ms().max(30 * DAY_MS);
        let mut processed = 0_u64;

        let upcoming = sqlx::query(
            "SELECT r.id AS id, r.report_code, r.period_key, r.due_at
               FROM regulatory_reports r
              WHERE r.due_at > $1 AND r.due_at <= $2
                AND r.status IN ('DRAFT', 'PENDING_CHECKER', 'APPROVED')
                AND NOT EXISTS (SELECT 1 FROM deadline_stages s
                                 WHERE s.subject_type = 'REPORT' AND s.subject_id = r.id::text
                                   AND s.stage = 'REMINDER')
              ORDER BY r.due_at ASC LIMIT $3",
        )
        .bind(now)
        .bind(now + chrono::Duration::milliseconds(14 * DAY_MS))
        .bind(self.config.batch_size.max(1))
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("report reminders: {error}")))?;
        for row in upcoming {
            let id: Uuid = row.try_get("id").map_err(row_error)?;
            let report_code: Option<String> = row.try_get("report_code").unwrap_or(None);
            let period_key: Option<String> = row.try_get("period_key").unwrap_or(None);
            let due: Option<NaiveDateTime> = row.try_get("due_at").map_err(row_error)?;
            let Some(due) = due else { continue };
            let remind_at = minus_business_days(
                as_utc(due),
                u32::try_from(self.config.report_reminder_business_days.max(0)).unwrap_or(0),
                &calendar,
            )
            .map_err(|error| WorkerError::Failed(format!("report reminder date: {error}")))?;
            if remind_at > now_utc {
                continue;
            }
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            if !claim_stage(&mut tx, "REPORT", &id.to_string(), "REMINDER", None).await? {
                tx.commit().await.map_err(db_error)?;
                continue;
            }
            let recipients = self.staff_for(&mut tx, &FILERS, &[]).await?;
            let kind = format!(
                "Regulatory report {} {}",
                report_code.unwrap_or_default(),
                period_key.unwrap_or_default()
            )
            .trim()
            .to_owned();
            notify_staff(
                &mut tx,
                &sla_reminder_notice(),
                &format!("deadline:report:{id}:REMINDER"),
                &json!({
                    "kind": kind,
                    "ref": id.to_string(),
                    "minutes": minutes_until(due, now),
                }),
                &recipients,
                self.cipher(),
            )
            .await?;
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "DEADLINE_REMINDER_SENT",
                    "REGULATORY_REPORT",
                    &id.to_string(),
                    json!({}),
                    json!({
                        "stage": "REMINDER",
                        "dueAt": as_utc(due).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        "recipients": recipients.len(),
                    }),
                ),
            )
            .await?;
            tx.commit().await.map_err(db_error)?;
            processed += 1;
        }

        let overdue = sqlx::query(
            "SELECT r.id AS id, r.report_code, r.period_key, r.status::text AS status, r.due_at
               FROM regulatory_reports r
              WHERE r.due_at <= $1 AND r.due_at > $2
                AND r.status IN ('DRAFT', 'PENDING_CHECKER', 'APPROVED')
                AND NOT EXISTS (SELECT 1 FROM deadline_stages s
                                 WHERE s.subject_type = 'REPORT' AND s.subject_id = r.id::text
                                   AND s.stage = 'OVERDUE')
              ORDER BY r.due_at ASC LIMIT $3",
        )
        .bind(now)
        .bind(now - chrono::Duration::milliseconds(window_ms))
        .bind(self.config.batch_size.max(1))
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("report overdue: {error}")))?;
        for row in overdue {
            let id: Uuid = row.try_get("id").map_err(row_error)?;
            let report_code: Option<String> = row.try_get("report_code").unwrap_or(None);
            let period_key: Option<String> = row.try_get("period_key").unwrap_or(None);
            let status: String = row.try_get("status").map_err(row_error)?;
            let due: Option<NaiveDateTime> = row.try_get("due_at").map_err(row_error)?;
            let Some(due) = due else { continue };
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            if !claim_stage(&mut tx, "REPORT", &id.to_string(), "OVERDUE", None).await? {
                tx.commit().await.map_err(db_error)?;
                continue;
            }
            let label = format!(
                "{} {}",
                report_code.unwrap_or_else(|| "report".to_owned()),
                period_key.unwrap_or_default()
            )
            .trim()
            .to_owned();
            let notes = format!(
                "Regulatory report {label} ({id}) was due {} and is still {status}. File it with the authority, record the reference and mark it submitted.",
                as_utc(due).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            );
            raise_keyed_case(
                &mut tx,
                &KeyedCaseInput {
                    kind: CaseKind::ManualReview,
                    priority: MonitorPriority::P1,
                    subject_key: &format!("report.overdue:{id}"),
                    attempt_id: None,
                    reconciliation_item_id: None,
                    notes: &notes,
                    sla_hours: self.sla_hours("REPORT", "HIGH"),
                    now,
                    dedupe_on_attempt: false,
                    title: None,
                },
            )
            .await?;
            let recipients = self.staff_for(&mut tx, &FILERS, &[]).await?;
            notify_staff(
                &mut tx,
                &sla_breach_notice(),
                &format!("deadline:report:{id}:OVERDUE"),
                &json!({
                    "kind": "Regulatory report",
                    "ref": label,
                    "action": "A P1 case was opened for the MLRO queue.",
                }),
                &recipients,
                self.cipher(),
            )
            .await?;
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "REGULATORY_REPORT_OVERDUE",
                    "REGULATORY_REPORT",
                    &id.to_string(),
                    json!({}),
                    json!({
                        "stage": "OVERDUE",
                        "dueAt": as_utc(due).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        "status": status,
                        "recipients": recipients.len(),
                    }),
                ),
            )
            .await?;
            tx.commit().await.map_err(db_error)?;
            processed += 1;
        }
        Ok(processed)
    }
}

/// `POST /approvals/:id/extend-emergency`: clears the stages of an extended suspension so the rules
/// run again against the new `ratify_due_at`.
pub async fn reset_emergency_stages(
    conn: &mut PgConnection,
    approval_id: Uuid,
) -> Result<u64, WorkerError> {
    let deleted = sqlx::query(
        "DELETE FROM deadline_stages
          WHERE subject_type = 'EMERGENCY_APPROVAL' AND subject_id = $1",
    )
    .bind(approval_id.to_string())
    .execute(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("emergency stages: {error}")))?
    .rows_affected();
    Ok(deleted)
}

/// `reachedCashoutStages` (pure).
#[must_use]
pub fn reached_cashout_stages(
    business_hours: f64,
    sla_business_hours: f64,
    reminder_ratio: f64,
) -> Vec<&'static str> {
    let mut reached = Vec::with_capacity(3);
    if business_hours >= sla_business_hours * reminder_ratio {
        reached.push("REMIND_75");
    }
    if business_hours >= sla_business_hours {
        reached.push("BREACH_100");
    }
    if business_hours >= sla_business_hours * 2.0 {
        reached.push("BREACH_200");
    }
    reached
}

/// `loadPlatformHolidays`: the latest effective `calendar.holidays` platform setting.
pub async fn load_platform_holidays(pool: &PgPool) -> Result<BTreeSet<NaiveDate>, WorkerError> {
    let row = sqlx::query(
        "SELECT value_json FROM platform_settings
          WHERE key = 'calendar.holidays' AND scope = 'PLATFORM' AND effective_from <= now()
          ORDER BY version DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|error| WorkerError::Failed(format!("holiday calendar: {error}")))?;
    Ok(row
        .and_then(|row| row.try_get::<Value, _>("value_json").ok())
        .map(|value| parse_holidays(Some(&value)))
        .unwrap_or_default())
}

fn as_utc(value: NaiveDateTime) -> DateTime<Utc> {
    DateTime::<Utc>::from_naive_utc_and_offset(value, Utc)
}

fn db_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("deadline transaction: {error}"))
}

fn row_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("deadline row: {error}"))
}

#[async_trait]
impl Worker for DeadlineWorker {
    fn name(&self) -> &'static str {
        WORKER_NAME
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(u64::try_from(self.config.interval_ms.max(1)).unwrap_or(300_000))
    }

    fn singleton(&self) -> bool {
        true
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() {
            return Ok(WorkerOutcome::Skipped);
        }
        let summary = self.run_once(now_utc()).await?;
        if summary.processed() == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(summary.processed()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle_workers::staff_by_role;

    #[tokio::test]
    async fn the_tick_staff_cache_returns_the_uncached_recipients() {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| {
                "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test".to_owned()
            });
        let Ok(pool) = PgPool::connect(&url).await else {
            eprintln!("SKIP: PostgreSQL is unreachable at {url}");
            return;
        };
        let worker = DeadlineWorker::new(DeadlineConfig::new(pool.clone()), None, BTreeMap::new());
        let mut conn = pool.acquire().await.expect("connection");
        for roles in [
            vec!["OPERATOR"],
            vec!["MLRO", "COMPLIANCE"],
            vec!["FINANCE"],
        ] {
            let direct = staff_by_role(&mut conn, &roles, &[], 20)
                .await
                .expect("uncached staff");
            let first = worker
                .staff_for(&mut conn, &roles, &[])
                .await
                .expect("cached staff");
            let second = worker
                .staff_for(&mut conn, &roles, &[])
                .await
                .expect("cached staff again");
            assert_eq!(first, direct, "{roles:?} first lookup");
            assert_eq!(second, direct, "{roles:?} cached lookup");
        }
        // A new tick starts from a fresh cache and answers the same way.
        worker.clear_staff_cache();
        let after_clear = worker
            .staff_for(&mut conn, &["OPERATOR"], &[])
            .await
            .expect("refetched staff");
        let direct = staff_by_role(&mut conn, &["OPERATOR"], &[], 20)
            .await
            .expect("uncached staff");
        assert_eq!(after_clear, direct, "after a tick boundary");
    }

    #[tokio::test]
    async fn the_shared_staff_cache_matches_the_uncached_lookup_and_clears() {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| {
                "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test".to_owned()
            });
        let Ok(pool) = PgPool::connect(&url).await else {
            eprintln!("SKIP: PostgreSQL is unreachable at {url}");
            return;
        };
        let cache = TickStaffCache::new();
        let mut conn = pool.acquire().await.expect("connection");
        let roles = ["GATEWAY_ADMIN", "SECURITY_ADMIN"];
        let direct = staff_by_role(&mut conn, &roles, &[], 20)
            .await
            .expect("uncached staff");
        let first = cache
            .get(&mut conn, &roles, &[])
            .await
            .expect("cached staff");
        let second = cache
            .get(&mut conn, &roles, &[])
            .await
            .expect("cached staff again");
        assert_eq!(first, direct);
        assert_eq!(second, direct);
        cache.clear();
        let after_clear = cache
            .get(&mut conn, &roles, &[])
            .await
            .expect("refetched staff");
        assert_eq!(after_clear, direct);

        // A non-empty exclusion is part of the cache key: cached and direct answers agree, and a
        // different exclusion is a separate entry.
        let excluded = direct.first().copied().unwrap_or_else(Uuid::now_v7);
        let direct_excluded = staff_by_role(&mut conn, &roles, &[excluded], 20)
            .await
            .expect("uncached staff with an exclusion");
        let cached_excluded = cache
            .get(&mut conn, &roles, &[excluded])
            .await
            .expect("cached staff with an exclusion");
        assert_eq!(cached_excluded, direct_excluded);
        assert!(!cached_excluded.contains(&excluded));
        let other_excluded = Uuid::now_v7();
        let direct_other = staff_by_role(&mut conn, &roles, &[other_excluded], 20)
            .await
            .expect("uncached staff with another exclusion");
        let cached_other = cache
            .get(&mut conn, &roles, &[other_excluded])
            .await
            .expect("cached staff with another exclusion");
        assert_eq!(cached_other, direct_other);
    }

    #[test]
    fn the_rule_names_match_the_typescript_keys() {
        for (rule, name) in [
            (DeadlineRule::OperatorCases, "operatorCases"),
            (DeadlineRule::AmlCases, "amlCases"),
            (DeadlineRule::JoinRequests, "joinRequests"),
            (DeadlineRule::Disputes, "disputes"),
            (DeadlineRule::Cashouts, "cashouts"),
            (DeadlineRule::Emergency, "emergency"),
            (DeadlineRule::Reports, "reports"),
        ] {
            assert_eq!(rule.as_str(), name);
            assert_eq!(DeadlineRule::parse(name), Some(rule));
        }
        assert_eq!(DeadlineRule::ALL.len(), 7);
        assert_eq!(DeadlineRule::parse("nope"), None);
    }

    #[test]
    fn cashout_stages_follow_the_thresholds() {
        assert!(reached_cashout_stages(17.9, 24.0, 0.75).is_empty());
        assert_eq!(reached_cashout_stages(18.0, 24.0, 0.75), vec!["REMIND_75"]);
        assert_eq!(
            reached_cashout_stages(24.0, 24.0, 0.75),
            vec!["REMIND_75", "BREACH_100"]
        );
        assert_eq!(
            reached_cashout_stages(48.0, 24.0, 0.75),
            vec!["REMIND_75", "BREACH_100", "BREACH_200"]
        );
    }

    #[tokio::test]
    async fn the_default_configuration_is_the_typescript_default() {
        let pool = sqlx::PgPool::connect_lazy("postgres://user@127.0.0.1/db").expect("lazy pool");
        let config = DeadlineConfig::new(pool);
        assert_eq!(config.interval_ms, 300_000);
        assert_eq!(config.batch_size, 100);
        assert_eq!(config.catchup_hours, 72);
        assert_eq!(config.case_reminder_lead_minutes, 60);
        assert_eq!(config.join_reminder_lead_hours, 24);
        assert_eq!(config.case_sla_hours, 24);
        assert_eq!(config.dispute_reminder_hours, vec![72, 24]);
        assert_eq!(config.dispute_ruling_sla_days, 30);
        assert!((config.cashout_sla_business_hours - 24.0).abs() < 1e-9);
        assert!((config.cashout_reminder_ratio - 0.75).abs() < 1e-9);
        assert_eq!(config.emergency_grace_hours, 48);
        assert_eq!(config.emergency_escalate_every_hours, 4);
        assert_eq!(config.emergency_reminder_hours, vec![4, 1]);
        assert_eq!(config.report_reminder_business_days, 3);
        assert_eq!(config.catchup_ms(), 72 * 3_600_000);
        assert!(config.rules.is_none());
    }

    #[test]
    fn the_aml_open_list_and_roles_match_the_typescript() {
        assert_eq!(AML_OPEN, ["OPEN", "IN_REVIEW", "PENDING_CHECKER", "FROZEN"]);
        assert_eq!(FILERS, ["MLRO", "COMPLIANCE"]);
        assert_eq!(RATIFIER_ROLES, ["MLRO", "COMPLIANCE"]);
        assert!(NO_EVIDENCE.contains("evidence_json"));
    }

    #[test]
    fn a_summary_totals_its_counts() {
        let mut summary = DeadlineSummary::default();
        summary.counts.insert("operatorCases", 2);
        summary.counts.insert("reports", 1);
        assert_eq!(summary.processed(), 3);
        assert!(summary.failed.is_empty());
    }

    #[tokio::test]
    async fn the_sla_values_come_from_the_policy_registry_when_attached() {
        let pool = sqlx::PgPool::connect_lazy("postgresql://user@127.0.0.1:1/unreachable")
            .expect("lazy pool");
        let base = DeadlineConfig::new(pool.clone());
        let worker = DeadlineWorker::new(base.clone(), None, BTreeMap::new());
        assert_eq!(worker.sla_hours("AML_CASE", "HIGH"), 24);
        assert_eq!(worker.dispute_ruling_days(), 30);
        assert!((worker.cashout_sla_hours() - 24.0).abs() < 1e-9);

        let registry = crate::policy_registry::PolicyRegistry::from_rows(
            Vec::new(),
            vec![
                crate::policy_registry::SlaPolicyRow {
                    domain: "AML_CASE".to_owned(),
                    severity_or_priority: "HIGH".to_owned(),
                    hours: 6,
                    business_hours: false,
                },
                crate::policy_registry::SlaPolicyRow {
                    domain: "DISPUTE".to_owned(),
                    severity_or_priority: "RULING".to_owned(),
                    hours: 72,
                    business_hours: false,
                },
                crate::policy_registry::SlaPolicyRow {
                    domain: "CASHOUT".to_owned(),
                    severity_or_priority: "STANDARD".to_owned(),
                    hours: 8,
                    business_hours: true,
                },
            ],
            vec![crate::policy_registry::JurisdictionRow::libya_default()],
            Vec::new(),
        );
        let worker = DeadlineWorker::new(
            base.with_policy(Some(Arc::new(registry))),
            None,
            BTreeMap::new(),
        );
        assert_eq!(worker.sla_hours("AML_CASE", "HIGH"), 6);
        assert_eq!(
            worker.sla_hours("OPERATOR_CASE", "HIGH"),
            24,
            "an unmatched domain keeps the configured default"
        );
        assert_eq!(worker.dispute_ruling_days(), 3);
        assert!((worker.cashout_sla_hours() - 8.0).abs() < 1e-9);
    }

    #[tokio::test]
    async fn the_deadline_calendar_uses_the_jurisdiction_profile() {
        let pool = sqlx::PgPool::connect_lazy("postgresql://user@127.0.0.1:1/unreachable")
            .expect("lazy pool");
        let saturday = chrono::NaiveDate::from_ymd_opt(2026, 12, 5).expect("date");
        let config = DeadlineConfig::new(pool).with_policy(Some(Arc::new(
            crate::policy_registry::PolicyRegistry::from_rows(
                Vec::new(),
                Vec::new(),
                vec![crate::policy_registry::JurisdictionRow::libya_default()],
                vec![(
                    "LY".to_owned(),
                    saturday,
                    crate::policy_registry::CalendarDayKind::WorkdayOverride,
                )],
            ),
        )));
        let worker = DeadlineWorker::new(config, None, BTreeMap::new());
        // The registry turned Saturday into a working day; the built-in calendar would not.
        assert!(worker.config.calendar().is_business_day(
            saturday,
            chrono::Datelike::weekday(&saturday).num_days_from_sunday()
        ));
        let plain = DeadlineWorker::new(
            DeadlineConfig::new(
                sqlx::PgPool::connect_lazy("postgresql://user@127.0.0.1:1/unreachable")
                    .expect("lazy pool"),
            ),
            None,
            BTreeMap::new(),
        );
        assert!(!plain.config.calendar().is_business_day(
            saturday,
            chrono::Datelike::weekday(&saturday).num_days_from_sunday()
        ));
    }
}
