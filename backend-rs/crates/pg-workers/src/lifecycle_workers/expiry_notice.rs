//! API token and credential expiry (AUTO-08) and scheduled credential re-verification (AUTO-26).
//!
//! Port of `core-back/engine/workers/ExpiryNoticeWorker.ts`. Cluster singleton, hourly; every stage
//! is exactly-once through `deadline_stages`, so the cadence only decides how soon a stage is
//! noticed.
//!
//! - **API tokens**: the merchant is told 30, 7 and 1 day before `expires_at`. The highest stage
//!   reached acts; a lower stage reached later claims nothing.
//! - **Credential sets**: staff are told at the same stages; within `credential_case_days` a P1 case
//!   `credential.expiring:<id>` opens; at `expires_at` the set becomes `FAILING` (audited
//!   `CREDENTIAL_SET_EXPIRED`), a P1 case `credential.expired:<id>` opens and staff are told. The
//!   payer-facing effect needs no route change: the visible-rails resolver only offers a route with
//!   a `VERIFIED` credential set.
//! - **Re-verification**: `VERIFIED` sets not verified for `reverify_after_hours` are verified again;
//!   a `FAILING` verdict opens `credential.failing:<id>` and tells staff. `UNREACHABLE` never takes
//!   a set out of use. Dry run by default.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::NaiveDateTime;
use serde_json::json;
use sqlx::{PgPool, Row};
use tracing::{info, warn};
use uuid::Uuid;

use crate::cases::{
    raise_keyed_case, write_system_audit, CaseKind, KeyedCaseInput, MonitorPriority, SystemAudit,
};
use crate::db::now_utc;
use crate::lifecycle_workers::notification::NotificationAddressVault;
use crate::lifecycle_workers::{
    api_token_expiring_notice, claim_stage, claim_stages, credential_expired_notice,
    credential_expiring_notice, credential_failing_notice, notify_merchant_cached, notify_staff,
    TickStaffCache,
};
use crate::notices::NoticeAddressCipher;
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

/// The TS class name (health key).
pub const WORKER_NAME: &str = "ExpiryNoticeWorker";

const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;

/// The verdict of a credential re-verification (`CredentialVerifierPort`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialVerdict {
    /// `VERIFIED`, `FAILING`, `UNREACHABLE`, ... as the credential-check service reports it.
    pub status: String,
    pub reason: Option<String>,
}

impl CredentialVerdict {
    #[must_use]
    pub fn new(status: impl Into<String>) -> Self {
        Self {
            status: status.into(),
            reason: None,
        }
    }

    #[must_use]
    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }
}

/// The credential-check service of the deployment.
#[async_trait]
pub trait CredentialVerifier: Send + Sync {
    async fn verify(&self, credential_set_id: Uuid) -> Result<CredentialVerdict, WorkerError>;
}

/// `ExpiryNoticeWorkerDeps` as an explicit configuration.
#[derive(Clone)]
pub struct ExpiryNoticeConfig {
    pub pool: PgPool,
    pub interval_ms: i64,
    pub batch_size: i64,
    pub token_notice_days: Vec<i64>,
    pub credential_notice_days: Vec<i64>,
    pub credential_case_days: i64,
    pub catchup_hours: i64,
    pub case_sla_hours: i64,
    /// `0` turns re-verification off.
    pub reverify_after_hours: i64,
    pub reverify_batch_size: i64,
    pub reverify_dry_run: bool,
}

impl ExpiryNoticeConfig {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            interval_ms: HOUR_MS,
            batch_size: 100,
            token_notice_days: vec![30, 7, 1],
            credential_notice_days: vec![30, 7, 1],
            credential_case_days: 7,
            catchup_hours: 72,
            case_sla_hours: 24,
            reverify_after_hours: 24,
            reverify_batch_size: 5,
            reverify_dry_run: true,
        }
    }

    fn catchup_ms(&self) -> i64 {
        self.catchup_hours.max(1).saturating_mul(HOUR_MS)
    }
}

/// One notice window: `(stage, lower_days, upper_days)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeWindow {
    pub stage: String,
    pub lower_days: i64,
    pub upper_days: i64,
}

/// `windows`: `[30, 7, 1]` → `(7, 30]`, `(1, 7]`, `(0, 1]` with stages `D30`, `D7`, `D1`.
#[must_use]
pub fn notice_windows(days: &[i64]) -> Vec<NoticeWindow> {
    let mut sorted: Vec<i64> = days.to_vec();
    sorted.sort_unstable_by(|left, right| right.cmp(left));
    sorted
        .iter()
        .enumerate()
        .map(|(index, upper)| NoticeWindow {
            stage: format!("D{upper}"),
            lower_days: sorted.get(index + 1).copied().unwrap_or(0),
            upper_days: *upper,
        })
        .collect()
}

/// The summary of one tick (`ExpiryNoticeSummary`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExpiryNoticeSummary {
    pub tokens: u64,
    pub credentials: u64,
    pub expired: u64,
    pub reverified: u64,
    pub failed: Vec<&'static str>,
}

impl ExpiryNoticeSummary {
    #[must_use]
    pub fn processed(&self) -> u64 {
        self.tokens + self.credentials + self.expired + self.reverified
    }
}

/// The expiry notice worker.
pub struct ExpiryNoticeWorker {
    config: ExpiryNoticeConfig,
    cipher: Option<Arc<dyn NoticeAddressCipher>>,
    verifier: Option<Arc<dyn CredentialVerifier>>,
    _vault: Option<Arc<dyn NotificationAddressVault>>,
    /// Staff recipients by role list for one tick (the same two roles for every subject).
    staff_cache: TickStaffCache,
    /// Merchant/admin contacts for the merchant notices of one tick.
    merchant_cache: crate::notices::MerchantContactCache,
}

impl ExpiryNoticeWorker {
    #[must_use]
    pub fn new(
        config: ExpiryNoticeConfig,
        cipher: Option<Arc<dyn NoticeAddressCipher>>,
        verifier: Option<Arc<dyn CredentialVerifier>>,
    ) -> Self {
        Self {
            config,
            cipher,
            verifier,
            _vault: None,
            staff_cache: TickStaffCache::new(),
            merchant_cache: crate::notices::MerchantContactCache::new(),
        }
    }

    #[must_use]
    pub fn with_vault(mut self, vault: Option<Arc<dyn NotificationAddressVault>>) -> Self {
        self._vault = vault;
        self
    }

    fn cipher(&self) -> Option<&dyn NoticeAddressCipher> {
        self.cipher.as_deref()
    }

    /// One tick; a failing pass is recorded and the other passes still run.
    pub async fn run_once(&self, now: NaiveDateTime) -> Result<ExpiryNoticeSummary, WorkerError> {
        self.staff_cache.clear();
        self.merchant_cache.clear();
        let mut summary = ExpiryNoticeSummary::default();
        let mut errors: Vec<String> = Vec::new();
        match self.token_notices(now).await {
            Ok(count) => summary.tokens = count,
            Err(error) => {
                summary.failed.push("tokens");
                errors.push(format!("tokens: {error}"));
            }
        }
        match self.credential_notices(now).await {
            Ok(count) => summary.credentials = count,
            Err(error) => {
                summary.failed.push("credentials");
                errors.push(format!("credentials: {error}"));
            }
        }
        match self.expire_credentials(now).await {
            Ok(count) => summary.expired = count,
            Err(error) => {
                summary.failed.push("expired");
                errors.push(format!("expired: {error}"));
            }
        }
        match self.reverify(now).await {
            Ok(count) => summary.reverified = count,
            Err(error) => {
                summary.failed.push("reverified");
                errors.push(format!("reverified: {error}"));
            }
        }
        if !summary.failed.is_empty() {
            return Err(WorkerError::Failed(format!(
                "expiry passes failed ({})",
                errors.join("; ")
            )));
        }
        Ok(summary)
    }

    // ---- API tokens -----------------------------------------------------------------------------

    async fn token_notices(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let mut processed = 0_u64;
        let windows = notice_windows(&self.config.token_notice_days);
        for window in &windows {
            let rows = sqlx::query(
                "SELECT t.id AS id, t.merchant_id, t.name, t.last_four, t.expires_at
                   FROM access_tokens t
                  WHERE t.revoked_at IS NULL AND t.expires_at > $1 AND t.expires_at <= $2
                    AND NOT EXISTS (SELECT 1 FROM deadline_stages s
                                     WHERE s.subject_type = 'ACCESS_TOKEN' AND s.subject_id = t.id::text
                                       AND s.stage = $4)
                  ORDER BY t.expires_at ASC LIMIT $3",
            )
            .bind(now + chrono::Duration::milliseconds(window.lower_days.saturating_mul(DAY_MS)))
            .bind(now + chrono::Duration::milliseconds(window.upper_days.saturating_mul(DAY_MS)))
            .bind(self.config.batch_size.max(1))
            .bind(&window.stage)
            .fetch_all(&self.config.pool)
            .await
            .map_err(|error| WorkerError::Failed(format!("token notices: {error}")))?;
            for row in rows {
                let id: Uuid = row.try_get("id").map_err(row_error)?;
                let merchant_id: Uuid = row.try_get("merchant_id").map_err(row_error)?;
                let name: String = row.try_get("name").map_err(row_error)?;
                let last_four: String = row.try_get("last_four").map_err(row_error)?;
                let expires_at: Option<NaiveDateTime> =
                    row.try_get("expires_at").map_err(row_error)?;
                let Some(expires_at) = expires_at else {
                    continue;
                };
                let mut tx = self.config.pool.begin().await.map_err(db_error)?;
                // A token created with a short life reaches a lower stage first; the higher stages
                // are claimed silently (one statement) so they never fire later.
                let higher_stages: Vec<String> = windows
                    .iter()
                    .filter(|entry| entry.upper_days > window.upper_days)
                    .map(|entry| entry.stage.clone())
                    .collect();
                claim_stages(
                    &mut tx,
                    "ACCESS_TOKEN",
                    &id.to_string(),
                    &higher_stages,
                    Some(&json!({ "silent": true })),
                )
                .await?;
                if !claim_stage(
                    &mut tx,
                    "ACCESS_TOKEN",
                    &id.to_string(),
                    &window.stage,
                    None,
                )
                .await?
                {
                    tx.commit().await.map_err(db_error)?;
                    continue;
                }
                let days = (((expires_at - now).num_milliseconds() as f64) / DAY_MS as f64)
                    .round()
                    .max(1.0) as i64;
                notify_merchant_cached(
                    &mut tx,
                    &api_token_expiring_notice(),
                    &format!("token-expiring:{id}:{}", window.stage),
                    &json!({ "name": name, "lastFour": last_four, "days": days }),
                    merchant_id,
                    self.cipher(),
                    Some(&self.merchant_cache),
                )
                .await?;
                write_system_audit(
                    &mut tx,
                    &SystemAudit::new(
                        "API_TOKEN_EXPIRY_NOTICE_SENT",
                        "ACCESS_TOKEN",
                        &id.to_string(),
                        json!({}),
                        json!({
                            "stage": window.stage,
                            "expiresAt": as_utc(expires_at).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        }),
                    ),
                )
                .await?;
                tx.commit().await.map_err(db_error)?;
                processed += 1;
            }
        }
        Ok(processed)
    }

    // ---- credential sets: notices and the P1 case -----------------------------------------------

    async fn credential_notices(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let mut processed = 0_u64;
        let windows = notice_windows(&self.config.credential_notice_days);
        for window in &windows {
            let rows = sqlx::query(
                "SELECT c.id AS id, c.env::text AS env, c.expires_at, g.code AS gateway
                   FROM credential_sets c JOIN gateways g ON g.id = c.gateway_id
                  WHERE c.status::text <> 'REVOKED' AND c.expires_at > $1 AND c.expires_at <= $2
                    AND NOT EXISTS (SELECT 1 FROM deadline_stages s
                                     WHERE s.subject_type = 'CREDENTIAL_SET' AND s.subject_id = c.id::text
                                       AND s.stage = $4)
                  ORDER BY c.expires_at ASC LIMIT $3",
            )
            .bind(now + chrono::Duration::milliseconds(window.lower_days.saturating_mul(DAY_MS)))
            .bind(now + chrono::Duration::milliseconds(window.upper_days.saturating_mul(DAY_MS)))
            .bind(self.config.batch_size.max(1))
            .bind(&window.stage)
            .fetch_all(&self.config.pool)
            .await
            .map_err(|error| WorkerError::Failed(format!("credential notices: {error}")))?;
            for row in rows {
                let id: Uuid = row.try_get("id").map_err(row_error)?;
                let env: String = row.try_get("env").map_err(row_error)?;
                let gateway: String = row.try_get("gateway").map_err(row_error)?;
                let expires_at: Option<NaiveDateTime> =
                    row.try_get("expires_at").map_err(row_error)?;
                let Some(expires_at) = expires_at else {
                    continue;
                };
                let mut tx = self.config.pool.begin().await.map_err(db_error)?;
                for higher in windows
                    .iter()
                    .filter(|entry| entry.upper_days > window.upper_days)
                {
                    claim_stage(
                        &mut tx,
                        "CREDENTIAL_SET",
                        &id.to_string(),
                        &higher.stage,
                        Some(&json!({ "silent": true })),
                    )
                    .await?;
                }
                if !claim_stage(
                    &mut tx,
                    "CREDENTIAL_SET",
                    &id.to_string(),
                    &window.stage,
                    None,
                )
                .await?
                {
                    tx.commit().await.map_err(db_error)?;
                    continue;
                }
                let remaining = (((expires_at - now).num_milliseconds() as f64) / DAY_MS as f64)
                    .round()
                    .max(1.0) as i64;
                let recipients = self
                    .staff_cache
                    .get(&mut tx, &["GATEWAY_ADMIN", "SECURITY_ADMIN"], &[])
                    .await?;
                notify_staff(
                    &mut tx,
                    &credential_expiring_notice(),
                    &format!("credential-expiring:{id}:{}", window.stage),
                    &json!({ "gateway": gateway, "env": env, "days": remaining }),
                    &recipients,
                    self.cipher(),
                )
                .await?;
                if remaining <= self.config.credential_case_days {
                    let notes = format!(
                        "The {env} credential set {id} of gateway {gateway} expires at {}. Replace it before then.",
                        as_utc(expires_at).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                    );
                    raise_keyed_case(
                        &mut tx,
                        &KeyedCaseInput {
                            kind: CaseKind::ManualReview,
                            priority: MonitorPriority::P1,
                            subject_key: &format!("credential.expiring:{id}"),
                            attempt_id: None,
                            reconciliation_item_id: None,
                            notes: &notes,
                            sla_hours: self.config.case_sla_hours.max(1),
                            now,
                            dedupe_on_attempt: false,
                            title: None,
                        },
                    )
                    .await?;
                }
                write_system_audit(
                    &mut tx,
                    &SystemAudit::new(
                        "CREDENTIAL_EXPIRY_NOTICE_SENT",
                        "CREDENTIAL_SET",
                        &id.to_string(),
                        json!({}),
                        json!({
                            "stage": window.stage,
                            "expiresAt": as_utc(expires_at).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        }),
                    ),
                )
                .await?;
                tx.commit().await.map_err(db_error)?;
                processed += 1;
            }
        }
        Ok(processed)
    }

    // ---- credential sets: the expiry itself ------------------------------------------------------

    async fn expire_credentials(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        let rows = sqlx::query(
            "SELECT c.id AS id, c.env::text AS env, c.expires_at, g.code AS gateway
               FROM credential_sets c JOIN gateways g ON g.id = c.gateway_id
              WHERE c.status::text IN ('VERIFIED', 'UNTESTED') AND c.expires_at IS NOT NULL
                AND c.expires_at <= $1
              ORDER BY c.expires_at ASC LIMIT $2",
        )
        .bind(now)
        .bind(self.config.batch_size.max(1))
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("credential expiry: {error}")))?;
        let mut processed = 0_u64;
        for row in rows {
            let id: Uuid = row.try_get("id").map_err(row_error)?;
            let env: String = row.try_get("env").map_err(row_error)?;
            let gateway: String = row.try_get("gateway").map_err(row_error)?;
            let expires_at: Option<NaiveDateTime> = row.try_get("expires_at").map_err(row_error)?;
            let Some(expires_at) = expires_at else {
                continue;
            };
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            let changed = sqlx::query(
                "UPDATE credential_sets SET status = 'FAILING', updated_at = $2
                  WHERE id = $1::uuid AND status::text IN ('VERIFIED', 'UNTESTED')",
            )
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?
            .rows_affected();
            if changed == 0 {
                tx.commit().await.map_err(db_error)?;
                continue;
            }
            let recent = (now - expires_at).num_milliseconds() <= self.config.catchup_ms();
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "CREDENTIAL_SET_EXPIRED",
                    "CREDENTIAL_SET",
                    &id.to_string(),
                    json!({ "status": "VERIFIED" }),
                    json!({
                        "status": "FAILING",
                        "expiresAt": as_utc(expires_at).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        "gateway": gateway,
                        "env": env,
                    }),
                ),
            )
            .await?;
            if recent
                && claim_stage(&mut tx, "CREDENTIAL_SET", &id.to_string(), "EXPIRED", None).await?
            {
                let notes = format!(
                    "The {env} credential set {id} of gateway {gateway} expired at {} and was taken out of use. Rails that depend on it are hidden from payers until a verified credential set exists.",
                    as_utc(expires_at).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                );
                raise_keyed_case(
                    &mut tx,
                    &KeyedCaseInput {
                        kind: CaseKind::ManualReview,
                        priority: MonitorPriority::P1,
                        subject_key: &format!("credential.expired:{id}"),
                        attempt_id: None,
                        reconciliation_item_id: None,
                        notes: &notes,
                        sla_hours: self.config.case_sla_hours.max(1),
                        now,
                        dedupe_on_attempt: false,
                        title: None,
                    },
                )
                .await?;
                let recipients = self
                    .staff_cache
                    .get(&mut tx, &["GATEWAY_ADMIN", "SECURITY_ADMIN"], &[])
                    .await?;
                notify_staff(
                    &mut tx,
                    &credential_expired_notice(),
                    &format!("credential-expired:{id}"),
                    &json!({ "gateway": gateway, "env": env }),
                    &recipients,
                    self.cipher(),
                )
                .await?;
            }
            tx.commit().await.map_err(db_error)?;
            processed += 1;
        }
        Ok(processed)
    }

    // ---- AUTO-26: scheduled re-verification ------------------------------------------------------

    async fn reverify(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        if self.config.reverify_after_hours <= 0 {
            return Ok(0);
        }
        if !self.config.reverify_dry_run && self.verifier.is_none() {
            return Ok(0);
        }
        let rows = sqlx::query(
            "SELECT c.id AS id, c.env::text AS env, c.last_verified_at, g.code AS gateway
               FROM credential_sets c JOIN gateways g ON g.id = c.gateway_id
              WHERE c.status::text = 'VERIFIED'
                AND (c.last_verified_at IS NULL OR c.last_verified_at < $1)
                AND (c.expires_at IS NULL OR c.expires_at > $2)
              ORDER BY c.last_verified_at ASC NULLS FIRST LIMIT $3",
        )
        .bind(now - chrono::Duration::hours(self.config.reverify_after_hours.max(0)))
        .bind(now)
        .bind(self.config.reverify_batch_size.max(1))
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("credential re-verification: {error}")))?;
        let mut processed = 0_u64;
        for row in rows {
            let id: Uuid = row.try_get("id").map_err(row_error)?;
            let env: String = row.try_get("env").map_err(row_error)?;
            let gateway: String = row.try_get("gateway").map_err(row_error)?;
            if self.config.reverify_dry_run {
                let mut tx = self.config.pool.begin().await.map_err(db_error)?;
                write_system_audit(
                    &mut tx,
                    &SystemAudit::new(
                        "CREDENTIAL_REVERIFY_PROPOSED",
                        "CREDENTIAL_SET",
                        &id.to_string(),
                        json!({}),
                        json!({ "gateway": gateway, "env": env, "dryRun": true }),
                    ),
                )
                .await?;
                tx.commit().await.map_err(db_error)?;
                processed += 1;
                continue;
            }
            let Some(verifier) = &self.verifier else {
                continue;
            };
            let verdict = verifier.verify(id).await.unwrap_or_else(|error| {
                CredentialVerdict::new("UNREACHABLE").with_reason(
                    crate::lifecycle_workers::sanitize_worker_error(&error.to_string()),
                )
            });
            processed += 1;
            if verdict.status == "VERIFIED" {
                continue;
            }
            if verdict.status != "FAILING" {
                // UNREACHABLE (our side or the network) never takes a set out of use.
                warn!(
                    credential_set_id = %id,
                    reason = verdict.reason.as_deref().unwrap_or(""),
                    "credential re-verification inconclusive"
                );
                continue;
            }
            let mut tx = self.config.pool.begin().await.map_err(db_error)?;
            let reason_text = verdict
                .reason
                .as_deref()
                .filter(|reason| !reason.is_empty())
                .map(|reason| format!(": {reason}"))
                .unwrap_or_default();
            let notes = format!(
                "The scheduled re-verification of the {env} credential set {id} of gateway {gateway} failed{reason_text}. The set is out of use until it verifies again."
            );
            raise_keyed_case(
                &mut tx,
                &KeyedCaseInput {
                    kind: CaseKind::ManualReview,
                    priority: MonitorPriority::P1,
                    subject_key: &format!("credential.failing:{id}"),
                    attempt_id: None,
                    reconciliation_item_id: None,
                    notes: &notes,
                    sla_hours: self.config.case_sla_hours.max(1),
                    now,
                    dedupe_on_attempt: false,
                    title: None,
                },
            )
            .await?;
            let recipients = self
                .staff_cache
                .get(&mut tx, &["GATEWAY_ADMIN", "SECURITY_ADMIN"], &[])
                .await?;
            let day: String = as_utc(now).format("%Y-%m-%d").to_string();
            notify_staff(
                &mut tx,
                &credential_failing_notice(),
                &format!("credential-failing:{id}:{day}"),
                &json!({ "gateway": gateway, "env": env }),
                &recipients,
                self.cipher(),
            )
            .await?;
            write_system_audit(
                &mut tx,
                &SystemAudit::new(
                    "CREDENTIAL_REVERIFY_FAILED",
                    "CREDENTIAL_SET",
                    &id.to_string(),
                    json!({}),
                    json!({
                        "gateway": gateway,
                        "env": env,
                        "reason": verdict.reason,
                    }),
                ),
            )
            .await?;
            tx.commit().await.map_err(db_error)?;
        }
        Ok(processed)
    }
}

fn as_utc(value: NaiveDateTime) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(value, chrono::Utc)
}

fn db_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("expiry transaction: {error}"))
}

fn row_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("expiry row: {error}"))
}

#[async_trait]
impl Worker for ExpiryNoticeWorker {
    fn name(&self) -> &'static str {
        WORKER_NAME
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(u64::try_from(self.config.interval_ms.max(1)).unwrap_or(3_600_000))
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
            info!(
                tokens = summary.tokens,
                credentials = summary.credentials,
                expired = summary.expired,
                reverified = summary.reverified,
                "expiry notices handled"
            );
            Ok(WorkerOutcome::Processed(summary.processed()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notice_windows_are_descending_and_bounded() {
        let windows = notice_windows(&[30, 7, 1]);
        assert_eq!(
            windows,
            vec![
                NoticeWindow {
                    stage: "D30".to_owned(),
                    lower_days: 7,
                    upper_days: 30
                },
                NoticeWindow {
                    stage: "D7".to_owned(),
                    lower_days: 1,
                    upper_days: 7
                },
                NoticeWindow {
                    stage: "D1".to_owned(),
                    lower_days: 0,
                    upper_days: 1
                }
            ]
        );
        // The input order does not matter.
        assert_eq!(notice_windows(&[1, 30, 7]), windows);
    }

    #[tokio::test]
    async fn the_default_configuration_is_the_typescript_default() {
        let pool = sqlx::PgPool::connect_lazy("postgres://user@127.0.0.1/db").expect("lazy pool");
        let config = ExpiryNoticeConfig::new(pool);
        assert_eq!(config.interval_ms, 3_600_000);
        assert_eq!(config.batch_size, 100);
        assert_eq!(config.token_notice_days, vec![30, 7, 1]);
        assert_eq!(config.credential_notice_days, vec![30, 7, 1]);
        assert_eq!(config.credential_case_days, 7);
        assert_eq!(config.catchup_hours, 72);
        assert_eq!(config.case_sla_hours, 24);
        assert_eq!(config.reverify_after_hours, 24);
        assert_eq!(config.reverify_batch_size, 5);
        assert!(config.reverify_dry_run);
        assert_eq!(config.catchup_ms(), 72 * 3_600_000);
    }

    #[test]
    fn a_summary_totals_its_passes() {
        let summary = ExpiryNoticeSummary {
            tokens: 2,
            credentials: 3,
            expired: 1,
            reverified: 4,
            failed: Vec::new(),
        };
        assert_eq!(summary.processed(), 10);
    }

    #[test]
    fn verdicts_carry_an_optional_reason() {
        let verdict = CredentialVerdict::new("FAILING").with_reason("401 from the gateway");
        assert_eq!(verdict.status, "FAILING");
        assert_eq!(verdict.reason.as_deref(), Some("401 from the gateway"));
        assert_eq!(CredentialVerdict::new("VERIFIED").reason, None);
    }
}
