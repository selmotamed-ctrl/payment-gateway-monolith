//! Ongoing merchant and beneficial-owner screening (L2) and the event-driven re-screening of
//! AUTO-24.
//!
//! Port of `engine/workers/PeriodicScreeningWorker.ts` and
//! `engine/guards/MerchantScreeningService.ts`.
//!
//! Every tick:
//!
//! 1. refreshes the watch-list versions when the provider supports it;
//! 2. the list-update sweep: a changed fingerprint of the published list versions re-screens every
//!    ACTIVE merchant with trigger `LIST_UPDATE`, `screen_batch_size` per tick, with the
//!    `aml.list_sweep` keyset cursor persisted so the sweep resumes after a restart or a leader
//!    change; the first fingerprint ever seen only seeds the baseline;
//! 3. the owner-change trigger: an active owner of an ACTIVE merchant still `NOT_SCREENED` makes
//!    the merchant and its owners be screened with trigger `OWNER_CHANGE`;
//! 4. the periodic pass: active merchants whose latest MERCHANT screening is older than
//!    `rescreen_interval_ms` are locked with `FOR UPDATE SKIP LOCKED` and screened with trigger
//!    `PERIODIC`; the due condition is re-checked under the merchant row lock.
//!
//! A screening record and its match records are written for every subject. Only a
//! `CONFIRMED_MATCH` has an effect here: ONE open `SCREENING_CONFIRMED_MATCH:*` AML case
//! (`CRITICAL` for sanctions, `HIGH` otherwise) and the suspension of an ACTIVE merchant with the
//! closed merchant-visible reason `AML`. A `POTENTIAL_MATCH` stays for the screening queue and an
//! `ERROR` is never treated as clear (the strongest-result fold fails closed).
//!
//! The worker is a cluster singleton. The screening provider is injected: the Arabic
//! normalisation and watch-list matching live behind [`ScreeningProvider`] (the Rust provider is in
//! the separate `pg-guard` crate, which this crate does not depend on).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::cases::{write_system_audit, SystemAudit};
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

use super::common::{sanitize_error_message, WorkerCursorStore};

/// The TypeScript worker name.
pub const WORKER_NAME: &str = "PeriodicScreeningWorker";

/// `worker_cursors` key of the list-update baseline (AUTO-24).
pub const AML_LIST_FINGERPRINT_KEY: &str = "aml.list_fingerprint";
/// `worker_cursors` key of the list-update sweep (AUTO-24).
pub const AML_LIST_SWEEP_KEY: &str = "aml.list_sweep";
/// Default re-screening interval (`WORKER_RESCREEN_INTERVAL_MS`): 24 h.
pub const DEFAULT_RESCREEN_INTERVAL_MS: i64 = 24 * 60 * 60 * 1_000;
/// AML case states that count as still open (AUTO-24 de-duplication).
pub const OPEN_AML_CASE_STATUSES: [&str; 5] = [
    "OPEN",
    "IN_REVIEW",
    "PENDING_CHECKER",
    "FROZEN",
    "ESCALATED_STR",
];
/// `DUE_MERCHANTS_SQL` (`PeriodicScreeningWorker.ts:53-63`).
pub const DUE_MERCHANTS_SQL: &str = "SELECT m.id, m.legal_name, m.trade_name, m.registration_no, m.tax_id, m.status::text AS status \
     FROM merchants m \
     WHERE m.status = 'ACTIVE' \
       AND COALESCE( \
         (SELECT MAX(s.requested_at) FROM aml_screenings s \
           WHERE s.subject_type = 'MERCHANT' AND s.subject_id = m.id::text), \
         $1 \
       ) <= $2 \
     ORDER BY m.id LIMIT $3 FOR UPDATE SKIP LOCKED";

/// `ScreeningTrigger`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreeningTrigger {
    Periodic,
    ListUpdate,
    OwnerChange,
}

impl ScreeningTrigger {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Periodic => "PERIODIC",
            Self::ListUpdate => "LIST_UPDATE",
            Self::OwnerChange => "OWNER_CHANGE",
        }
    }
}

/// `ScreeningListType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScreeningListType {
    Sanctions,
    Pep,
    AdverseMedia,
    InternalWatchlist,
}

impl ScreeningListType {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sanctions => "SANCTIONS",
            Self::Pep => "PEP",
            Self::AdverseMedia => "ADVERSE_MEDIA",
            Self::InternalWatchlist => "INTERNAL_WATCHLIST",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "SANCTIONS" => Some(Self::Sanctions),
            "PEP" => Some(Self::Pep),
            "ADVERSE_MEDIA" => Some(Self::AdverseMedia),
            "INTERNAL_WATCHLIST" => Some(Self::InternalWatchlist),
            _ => None,
        }
    }
}

/// `ScreeningResultCode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreeningResultCode {
    Clear,
    PotentialMatch,
    ConfirmedMatch,
    Error,
}

impl ScreeningResultCode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Clear => "CLEAR",
            Self::PotentialMatch => "POTENTIAL_MATCH",
            Self::ConfirmedMatch => "CONFIRMED_MATCH",
            Self::Error => "ERROR",
        }
    }
}

/// `ScreeningSubjectType` restricted to the subjects this worker screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreeningSubjectKind {
    Merchant,
    BeneficialOwner,
}

impl ScreeningSubjectKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Merchant => "MERCHANT",
            Self::BeneficialOwner => "BENEFICIAL_OWNER",
        }
    }
}

/// `ScreeningMatch`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreeningMatch {
    pub list_type: ScreeningListType,
    pub list_name: String,
    pub list_entry_ref: String,
    pub matched_name: String,
    /// 0..=100, stored as `numeric(5,2)`.
    pub score: u16,
    pub attributes: Value,
}

/// `ScreeningResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreeningResult {
    pub result: ScreeningResultCode,
    pub matches: Vec<ScreeningMatch>,
    pub highest_score: Option<u16>,
    pub provider_code: String,
    pub provider_request_ref: Option<String>,
    pub list_versions: BTreeMap<String, String>,
    pub input_hash: String,
}

/// `ScreeningSubjectSpec` (camelCase names, as the provider receives them).
#[derive(Debug, Clone, PartialEq)]
pub struct ScreeningSubjectSpec {
    pub subject_type: ScreeningSubjectKind,
    pub subject_id: Uuid,
    pub names: Vec<String>,
    pub date_of_birth: Option<NaiveDate>,
    pub nationality: Option<String>,
    pub identifier: Option<String>,
    pub additional_identifiers: Vec<String>,
    pub aliases: Vec<String>,
}

/// `ScreeningSubject` after the provider folds the names.
pub type ScreeningSubject = ScreeningSubjectSpec;

/// The screening provider (L2).
///
/// A provider that is unavailable for one subject must return a
/// [`ScreeningResult`] with `result == ScreeningResultCode::Error` (fail closed, exactly like the
/// TypeScript provider), not `Err`: an `Err` aborts and rolls back the merchant transaction, while
/// an `ERROR` outcome is persisted and keeps the owner `NOT_SCREENED` so the next tick retries it.
#[async_trait]
pub trait ScreeningProvider: Send + Sync {
    fn code(&self) -> &str;
    async fn screen_subject(
        &self,
        subject: &ScreeningSubject,
        purpose: &str,
    ) -> Result<ScreeningResult, WorkerError>;
    async fn list_versions(&self) -> Result<BTreeMap<String, String>, WorkerError>;
    /// Re-reads the upstream list versions; `false`/default when the provider does not cache.
    async fn refresh_list_versions(&self) -> Result<bool, WorkerError> {
        Ok(false)
    }
}

/// `ScreeningOutcome` persisted per subject.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreeningOutcome {
    pub screening_id: Uuid,
    pub subject_type: ScreeningSubjectKind,
    pub subject_id: Uuid,
    pub result: ScreeningResultCode,
    pub matches: Vec<ScreeningMatch>,
    pub highest_score: Option<u16>,
    pub input_hash: String,
    pub provider_code: String,
}

/// `MerchantScreeningReport`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreeningReport {
    pub merchant_id: Uuid,
    pub result: ScreeningResultCode,
    pub outcomes: Vec<ScreeningOutcome>,
    pub confirmed_matches: Vec<ScreeningMatch>,
    pub potential_matches: Vec<ScreeningMatch>,
}

/// The merchant facts the subject builder needs.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreeningMerchant {
    pub id: Uuid,
    pub legal_name: String,
    pub trade_name: Option<String>,
    pub registration_no: Option<String>,
    pub tax_id: Option<String>,
    pub status: String,
}

/// The beneficial-owner facts the subject builder needs.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreeningOwner {
    pub id: Uuid,
    pub full_name_ar: String,
    pub full_name_en: Option<String>,
    pub date_of_birth: NaiveDate,
    pub nationality: String,
    pub active: bool,
    pub screening_status: String,
}

fn compact_names(values: &[Option<String>]) -> Vec<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut output = Vec::new();
    for value in values.iter().flatten() {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            output.push(trimmed.to_owned());
        }
    }
    output
}

/// `merchantScreeningSubjects` (`MerchantScreeningService.ts:157-185`).
#[must_use]
pub fn merchant_screening_subjects(
    merchant: &ScreeningMerchant,
    owners: &[ScreeningOwner],
) -> Vec<ScreeningSubjectSpec> {
    let mut merchant_identifiers = Vec::new();
    for value in [
        merchant.registration_no.as_deref(),
        merchant.tax_id.as_deref(),
    ] {
        if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
            if !merchant_identifiers
                .iter()
                .any(|existing: &String| existing == value)
            {
                merchant_identifiers.push(value.to_owned());
            }
        }
    }
    let primary_identifier = merchant_identifiers.first().cloned();
    let additional_identifiers = merchant_identifiers.into_iter().skip(1).collect();
    let mut subjects = vec![ScreeningSubjectSpec {
        subject_type: ScreeningSubjectKind::Merchant,
        subject_id: merchant.id,
        names: compact_names(&[
            Some(merchant.legal_name.clone()),
            merchant.trade_name.clone(),
        ]),
        date_of_birth: None,
        nationality: None,
        identifier: primary_identifier,
        additional_identifiers,
        aliases: Vec::new(),
    }];
    for owner in owners {
        if !owner.active {
            continue;
        }
        subjects.push(ScreeningSubjectSpec {
            subject_type: ScreeningSubjectKind::BeneficialOwner,
            subject_id: owner.id,
            names: compact_names(&[Some(owner.full_name_ar.clone()), owner.full_name_en.clone()]),
            date_of_birth: Some(owner.date_of_birth),
            nationality: Some(owner.nationality.clone()),
            identifier: None,
            additional_identifiers: Vec::new(),
            aliases: Vec::new(),
        });
    }
    subjects
}

/// `owner_screening_status` (`MerchantScreeningService.ts:388-397`).
#[must_use]
pub fn owner_screening_status(result: ScreeningResultCode) -> &'static str {
    match result {
        ScreeningResultCode::ConfirmedMatch => "CONFIRMED_MATCH",
        ScreeningResultCode::PotentialMatch => "POTENTIAL_MATCH",
        ScreeningResultCode::Error => "NOT_SCREENED",
        ScreeningResultCode::Clear => "CLEAR",
    }
}

/// `strongestResult` (`MerchantScreeningService.ts:523-534`): fail closed.
#[must_use]
pub fn strongest_screening_result(results: &[ScreeningResultCode]) -> ScreeningResultCode {
    if results.contains(&ScreeningResultCode::ConfirmedMatch) {
        return ScreeningResultCode::ConfirmedMatch;
    }
    if results.contains(&ScreeningResultCode::Error) {
        return ScreeningResultCode::Error;
    }
    if results.contains(&ScreeningResultCode::PotentialMatch) {
        return ScreeningResultCode::PotentialMatch;
    }
    ScreeningResultCode::Clear
}

fn severity_rank(value: &str) -> u8 {
    match value {
        "CRITICAL" => 3,
        "HIGH" => 2,
        "MEDIUM" => 1,
        _ => 0,
    }
}

/// `CONFIRMED_MATCH_SEVERITY`.
#[must_use]
pub fn severity_for_lists(lists: &[ScreeningListType]) -> &'static str {
    lists
        .iter()
        .map(|list| match list {
            ScreeningListType::Sanctions => "CRITICAL",
            ScreeningListType::Pep
            | ScreeningListType::AdverseMedia
            | ScreeningListType::InternalWatchlist => "HIGH",
        })
        .fold("MEDIUM", |worst, candidate| {
            if severity_rank(candidate) > severity_rank(worst) {
                candidate
            } else {
                worst
            }
        })
}

/// `severitySlaHours` (`MerchantScreeningService.ts:110-111`).
#[must_use]
pub fn severity_sla_hours(severity: &str) -> i64 {
    match severity {
        "CRITICAL" => 4,
        "HIGH" => 24,
        "MEDIUM" => 72,
        _ => 120,
    }
}

/// `listVersionsFingerprint`: sorted `name=version` joined with `&`.
#[must_use]
pub fn fingerprint_list_versions(versions: &BTreeMap<String, String>) -> String {
    versions
        .iter()
        .map(|(name, version)| format!("{name}={version}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// `PeriodicScreeningWorkerDeps` (configuration half).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeriodicScreeningConfig {
    pub interval_ms: u64,
    /// Merchants screened per tick (defaults to the worker batch size, 50).
    pub screen_batch_size: i64,
    pub rescreen_interval_ms: i64,
}

impl Default for PeriodicScreeningConfig {
    fn default() -> Self {
        Self {
            interval_ms: 60_000,
            screen_batch_size: 50,
            rescreen_interval_ms: DEFAULT_RESCREEN_INTERVAL_MS,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListSweepState {
    fingerprint: String,
    #[serde(default)]
    after_id: Option<String>,
    #[serde(default)]
    screened: u64,
    #[serde(default)]
    started_at: String,
}

/// L2 screening and AUTO-24 event-driven re-screening.
pub struct PeriodicScreeningWorker {
    pool: PgPool,
    config: PeriodicScreeningConfig,
    provider: Option<Arc<dyn ScreeningProvider>>,
    cursors: Arc<dyn WorkerCursorStore>,
}

impl PeriodicScreeningWorker {
    pub fn new(
        pool: PgPool,
        config: PeriodicScreeningConfig,
        provider: Option<Arc<dyn ScreeningProvider>>,
        cursors: Arc<dyn WorkerCursorStore>,
    ) -> Self {
        Self {
            pool,
            config,
            provider,
            cursors,
        }
    }

    pub async fn tick_once(&self) -> Result<u64, WorkerError> {
        let Some(provider) = self.provider.as_ref() else {
            return Ok(0);
        };
        if self.config.screen_batch_size < 1 {
            return Err(WorkerError::Failed(
                "PeriodicScreeningWorker: screenBatchSize must be positive".to_owned(),
            ));
        }
        if let Err(error) = provider.refresh_list_versions().await {
            warn!(
                error = %sanitize_error_message(&error.to_string()),
                "PeriodicScreeningWorker: unable to refresh the watch-list versions"
            );
        }
        let now = crate::db::now_utc();
        let mut processed = self.list_update_sweep(now).await;
        processed += self.screen_new_owners(now).await;
        let cutoff = now
            .checked_sub_signed(chrono::Duration::milliseconds(
                self.config.rescreen_interval_ms.max(0),
            ))
            .unwrap_or(now);
        let due = match self.lock_due_merchants(cutoff).await {
            Ok(due) => due,
            Err(error) => {
                error!(
                    error = %sanitize_error_message(&error.to_string()),
                    "PeriodicScreeningWorker: due-merchant selection failed"
                );
                return Err(error);
            }
        };
        for merchant in due {
            match self
                .rescreen_merchant(&merchant, now, ScreeningTrigger::Periodic, Some(cutoff))
                .await
            {
                Ok(()) => processed += 1,
                Err(error) => error!(
                    merchant = %merchant.id,
                    error = %sanitize_error_message(&error.to_string()),
                    "PeriodicScreeningWorker: unable to screen the merchant"
                ),
            }
        }
        Ok(processed)
    }

    async fn list_update_sweep(&self, now: NaiveDateTime) -> u64 {
        let Some(provider) = self.provider.as_ref() else {
            return 0;
        };
        let fingerprint = match provider.list_versions().await {
            Ok(versions) => fingerprint_list_versions(&versions),
            Err(error) => {
                warn!(
                    error = %sanitize_error_message(&error.to_string()),
                    "PeriodicScreeningWorker: cannot read the list versions"
                );
                return 0;
            }
        };
        let known = self
            .cursors
            .read(AML_LIST_FINGERPRINT_KEY)
            .await
            .unwrap_or(None);
        let mut state = self
            .cursors
            .read(AML_LIST_SWEEP_KEY)
            .await
            .ok()
            .flatten()
            .and_then(|raw| parse_sweep(&raw));
        if known.is_none() {
            let _ = self
                .cursors
                .write(AML_LIST_FINGERPRINT_KEY, Some(&fingerprint))
                .await;
        } else if known.as_deref() != Some(fingerprint.as_str()) {
            let _ = self
                .cursors
                .write(AML_LIST_FINGERPRINT_KEY, Some(&fingerprint))
                .await;
            state = Some(ListSweepState {
                fingerprint: fingerprint.clone(),
                after_id: None,
                screened: 0,
                started_at: iso(now),
            });
            if let Some(state) = &state {
                if let Ok(raw) = serde_json::to_string(state) {
                    let _ = self.cursors.write(AML_LIST_SWEEP_KEY, Some(&raw)).await;
                }
            }
            self.audit_sweep(
                "AML_LIST_UPDATE_SWEEP_STARTED",
                json!({ "fingerprint": fingerprint }),
            )
            .await;
            info!(
                fingerprint,
                "PeriodicScreeningWorker: the watch list changed, every active merchant is re-screened"
            );
        }
        let Some(state) = state else {
            return 0;
        };
        let rows = sqlx::query(
            "SELECT id, legal_name, trade_name, registration_no, tax_id, status::text AS status
               FROM merchants
              WHERE status = 'ACTIVE' AND ($1::text IS NULL OR id::text > $1)
              ORDER BY id LIMIT $2",
        )
        .bind(state.after_id.as_deref())
        .bind(self.config.screen_batch_size)
        .fetch_all(&self.pool)
        .await;
        let rows = match rows {
            Ok(rows) => rows,
            Err(error) => {
                error!(
                    error = %sanitize_error_message(&format!("{error}")),
                    "PeriodicScreeningWorker: list sweep selection failed"
                );
                return 0;
            }
        };
        let mut screened = 0_u64;
        let mut last_id = state.after_id.clone();
        for row in &rows {
            let merchant = match ScreeningMerchant::from_row(row) {
                Ok(merchant) => merchant,
                Err(error) => {
                    error!(
                        error = %sanitize_error_message(&error.to_string()),
                        "PeriodicScreeningWorker: malformed merchant row"
                    );
                    continue;
                }
            };
            last_id = Some(merchant.id.to_string());
            match self
                .rescreen_merchant(&merchant, now, ScreeningTrigger::ListUpdate, None)
                .await
            {
                Ok(()) => screened += 1,
                Err(error) => error!(
                    merchant = %merchant.id,
                    error = %sanitize_error_message(&error.to_string()),
                    "PeriodicScreeningWorker: unable to re-screen the merchant after a list update"
                ),
            }
        }
        let short_page = i64::try_from(rows.len()).unwrap_or(0) < self.config.screen_batch_size;
        let total = state.screened + screened;
        if short_page {
            let _ = self.cursors.write(AML_LIST_SWEEP_KEY, None).await;
            self.audit_sweep(
                "AML_LIST_UPDATE_SWEEP_FINISHED",
                json!({
                    "fingerprint": state.fingerprint,
                    "screened": total,
                    "startedAt": state.started_at,
                }),
            )
            .await;
        } else {
            let next = ListSweepState {
                fingerprint: state.fingerprint,
                after_id: last_id.or(state.after_id),
                screened: total,
                started_at: state.started_at,
            };
            if let Ok(raw) = serde_json::to_string(&next) {
                let _ = self.cursors.write(AML_LIST_SWEEP_KEY, Some(&raw)).await;
            }
        }
        screened
    }

    async fn audit_sweep(&self, action: &str, after: Value) {
        let mut tx = match self.pool.begin().await {
            Ok(tx) => tx,
            Err(error) => {
                warn!(%error, action, "PeriodicScreeningWorker: cannot audit the sweep");
                return;
            }
        };
        if let Err(error) = write_system_audit(
            &mut tx,
            &SystemAudit::new(action, "AML_SCREENING", "watchlist", json!({}), after),
        )
        .await
        {
            warn!(
                error = %sanitize_error_message(&error.to_string()),
                action,
                "PeriodicScreeningWorker: cannot audit the sweep"
            );
            return;
        }
        if let Err(error) = tx.commit().await {
            warn!(%error, action, "PeriodicScreeningWorker: cannot commit the sweep audit");
        }
    }

    async fn screen_new_owners(&self, now: NaiveDateTime) -> u64 {
        let rows = sqlx::query(
            "SELECT DISTINCT o.merchant_id FROM beneficial_owners o
               JOIN merchants m ON m.id = o.merchant_id
              WHERE o.active = true AND o.screening_status = 'NOT_SCREENED' AND m.status = 'ACTIVE'
              LIMIT $1",
        )
        .bind(self.config.screen_batch_size)
        .fetch_all(&self.pool)
        .await;
        let rows = match rows {
            Ok(rows) => rows,
            Err(error) => {
                warn!(
                    error = %sanitize_error_message(&format!("{error}")),
                    "PeriodicScreeningWorker: new-owner selection failed"
                );
                return 0;
            }
        };
        let mut screened = 0_u64;
        for row in &rows {
            let Ok(merchant_id) = row.try_get::<Uuid, _>("merchant_id") else {
                continue;
            };
            let merchant = sqlx::query(
                "SELECT id, legal_name, trade_name, registration_no, tax_id, status::text AS status
                   FROM merchants WHERE id = $1",
            )
            .bind(merchant_id)
            .fetch_optional(&self.pool)
            .await;
            let merchant = match merchant {
                Ok(Some(row)) => match ScreeningMerchant::from_row(&row) {
                    Ok(merchant) => merchant,
                    Err(error) => {
                        error!(
                            error = %sanitize_error_message(&error.to_string()),
                            "PeriodicScreeningWorker: malformed merchant row"
                        );
                        continue;
                    }
                },
                Ok(None) => continue,
                Err(error) => {
                    error!(
                        error = %sanitize_error_message(&format!("{error}")),
                        "PeriodicScreeningWorker: unable to load the merchant of a new owner"
                    );
                    continue;
                }
            };
            match self
                .rescreen_merchant(&merchant, now, ScreeningTrigger::OwnerChange, None)
                .await
            {
                Ok(()) => screened += 1,
                Err(error) => error!(
                    merchant = %merchant_id,
                    error = %sanitize_error_message(&error.to_string()),
                    "PeriodicScreeningWorker: unable to screen the merchant of a new owner"
                ),
            }
        }
        screened
    }

    async fn lock_due_merchants(
        &self,
        cutoff: NaiveDateTime,
    ) -> Result<Vec<ScreeningMerchant>, WorkerError> {
        let epoch = NaiveDate::from_ymd_opt(1970, 1, 1)
            .and_then(|date| date.and_hms_opt(0, 0, 0))
            .unwrap_or(cutoff);
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
        let rows = sqlx::query(DUE_MERCHANTS_SQL)
            .bind(epoch)
            .bind(cutoff)
            .bind(self.config.screen_batch_size)
            .fetch_all(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
        let mut merchants = Vec::with_capacity(rows.len());
        for row in &rows {
            merchants.push(ScreeningMerchant::from_row(row)?);
        }
        // The row locks are released here; the transaction only made the SKIP LOCKED selection
        // atomic (a lock taken outside a transaction would be released immediately).
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
        Ok(merchants)
    }

    async fn rescreen_merchant(
        &self,
        merchant: &ScreeningMerchant,
        now: NaiveDateTime,
        trigger: ScreeningTrigger,
        cutoff: Option<NaiveDateTime>,
    ) -> Result<(), WorkerError> {
        let Some(provider) = self.provider.as_ref() else {
            return Ok(());
        };
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
        let locked = sqlx::query(
            "SELECT id, legal_name, trade_name, registration_no, tax_id, status::text AS status
               FROM merchants WHERE id = $1 FOR UPDATE",
        )
        .bind(merchant.id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
        let Some(locked) = locked else {
            tx.commit()
                .await
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
            return Ok(());
        };
        let locked = ScreeningMerchant::from_row(&locked)?;
        if locked.status != "ACTIVE" {
            tx.commit()
                .await
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
            return Ok(());
        }
        if let Some(cutoff) = cutoff {
            let latest: Option<NaiveDateTime> = sqlx::query_scalar(
                "SELECT MAX(requested_at) FROM aml_screenings
                  WHERE subject_type = 'MERCHANT' AND subject_id = $1::text",
            )
            .bind(locked.id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
            if latest.is_some_and(|latest| latest > cutoff) {
                tx.commit()
                    .await
                    .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
                return Ok(());
            }
        }
        let owners = load_active_owners(&mut tx, locked.id).await?;
        let specs = merchant_screening_subjects(&locked, &owners);
        let mut report = ScreeningReport {
            merchant_id: locked.id,
            result: ScreeningResultCode::Clear,
            outcomes: Vec::new(),
            confirmed_matches: Vec::new(),
            potential_matches: Vec::new(),
        };
        for spec in &specs {
            let raw_result = provider
                .screen_subject(spec, &format!("AML_{}", trigger.as_str()))
                .await?;
            let suppressed = load_active_suppressions(
                &mut tx,
                spec.subject_type.as_str(),
                &spec.subject_id.to_string(),
                now.date(),
            )
            .await?;
            let result = apply_match_suppressions(raw_result, &suppressed);
            let outcome = persist_outcome(&mut tx, spec, &result, trigger, now).await?;
            match result.result {
                ScreeningResultCode::ConfirmedMatch => {
                    report.confirmed_matches.extend(result.matches.clone());
                }
                ScreeningResultCode::PotentialMatch => {
                    report.potential_matches.extend(result.matches.clone());
                }
                _ => {}
            }
            report.outcomes.push(outcome);
        }
        report.result = strongest_screening_result(
            &report
                .outcomes
                .iter()
                .map(|outcome| outcome.result)
                .collect::<Vec<_>>(),
        );
        apply_owner_screening_statuses(&mut tx, &owners, &report).await?;
        if report.result == ScreeningResultCode::ConfirmedMatch {
            handle_confirmed_match(&mut tx, &locked, &owners, &report, now).await?;
        }
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
        Ok(())
    }
}

impl ScreeningMerchant {
    fn from_row(row: &sqlx::postgres::PgRow) -> Result<Self, WorkerError> {
        Ok(Self {
            id: row
                .try_get("id")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
            legal_name: row
                .try_get("legal_name")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
            trade_name: row
                .try_get("trade_name")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
            registration_no: row
                .try_get("registration_no")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
            tax_id: row
                .try_get("tax_id")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
            status: row
                .try_get("status")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
        })
    }
}

async fn load_active_owners(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    merchant_id: Uuid,
) -> Result<Vec<ScreeningOwner>, WorkerError> {
    let rows = sqlx::query(
        "SELECT id, full_name_ar, full_name_en, date_of_birth, nationality, active,
                screening_status::text AS screening_status
           FROM beneficial_owners
          WHERE merchant_id = $1 AND active = true
          ORDER BY created_at ASC, id ASC",
    )
    .bind(merchant_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
    let mut owners = Vec::with_capacity(rows.len());
    for row in &rows {
        owners.push(ScreeningOwner {
            id: row
                .try_get("id")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
            full_name_ar: row
                .try_get("full_name_ar")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
            full_name_en: row
                .try_get("full_name_en")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
            date_of_birth: row
                .try_get("date_of_birth")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
            nationality: row
                .try_get("nationality")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
            active: row
                .try_get("active")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
            screening_status: row
                .try_get("screening_status")
                .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?,
        });
    }
    Ok(owners)
}

async fn load_active_suppressions(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    subject_type: &str,
    subject_id: &str,
    today: chrono::NaiveDate,
) -> Result<std::collections::BTreeSet<(String, String)>, WorkerError> {
    let rows = sqlx::query(
        "SELECT DISTINCT m.list_type::text AS list_type, m.list_entry_ref
           FROM aml_screening_matches m
           JOIN aml_screenings s ON s.id = m.screening_id
          WHERE s.subject_type::text = $1
            AND s.subject_id = $2
            AND m.disposition = 'FALSE_POSITIVE'::\"AmlMatchDisposition\"
            AND m.suppress_future = true
            AND (m.suppress_until IS NULL OR m.suppress_until >= $3)",
    )
    .bind(subject_type)
    .bind(subject_id)
    .bind(today)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            Some((
                r.try_get::<String, _>("list_type").ok()?,
                r.try_get::<String, _>("list_entry_ref").ok()?,
            ))
        })
        .collect())
}

fn apply_match_suppressions(
    mut result: ScreeningResult,
    suppressed: &std::collections::BTreeSet<(String, String)>,
) -> ScreeningResult {
    if suppressed.is_empty() || result.matches.is_empty() {
        return result;
    }
    result.matches.retain(|m| {
        !suppressed.contains(&(m.list_type.as_str().to_owned(), m.list_entry_ref.clone()))
    });
    if result.matches.is_empty() {
        result.result = ScreeningResultCode::Clear;
        result.highest_score = None;
    } else {
        result.highest_score = result.matches.iter().map(|m| m.score).max();
    }
    result
}

async fn persist_outcome(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    spec: &ScreeningSubjectSpec,
    result: &ScreeningResult,
    trigger: ScreeningTrigger,
    now: NaiveDateTime,
) -> Result<ScreeningOutcome, WorkerError> {
    let screening_id = Uuid::now_v7();
    let highest_score = result.highest_score.map(rust_decimal::Decimal::from);
    let list_versions = serde_json::to_value(&result.list_versions).unwrap_or(Value::Null);
    sqlx::query(
        "INSERT INTO aml_screenings (
            id, created_at, updated_at, subject_type, subject_id, trigger, provider_code,
            provider_request_ref, list_versions_json, input_hash, result, match_count,
            highest_score, requested_at, completed_at
         ) VALUES ($1, $2, $2, $3::\"AmlScreeningSubjectType\", $4, $5::\"AmlScreeningTrigger\",
                   $6, $7, $8::jsonb, $9, $10::\"AmlScreeningResult\", $11, $12, $2, $2)",
    )
    .bind(screening_id)
    .bind(now)
    .bind(spec.subject_type.as_str())
    .bind(spec.subject_id.to_string())
    .bind(trigger.as_str())
    .bind(&result.provider_code)
    .bind(result.provider_request_ref.as_deref())
    .bind(&list_versions)
    .bind(&result.input_hash)
    .bind(result.result.as_str())
    .bind(i32::try_from(result.matches.len()).unwrap_or(i32::MAX))
    .bind(highest_score)
    .execute(&mut **tx)
    .await
    .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
    for matched in &result.matches {
        sqlx::query(
            "INSERT INTO aml_screening_matches (
                id, created_at, updated_at, screening_id, list_type, list_name, list_entry_ref,
                matched_name, score, attributes_json, disposition
             ) VALUES ($1, $2, $2, $3, $4::\"AmlMatchListType\", $5, $6, $7, $8, $9::jsonb, 'UNREVIEWED')",
        )
        .bind(Uuid::now_v7())
        .bind(now)
        .bind(screening_id)
        .bind(matched.list_type.as_str())
        .bind(&matched.list_name)
        .bind(&matched.list_entry_ref)
        .bind(&matched.matched_name)
        .bind(rust_decimal::Decimal::from(matched.score))
        .bind(&matched.attributes)
        .execute(&mut **tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
    }
    Ok(ScreeningOutcome {
        screening_id,
        subject_type: spec.subject_type,
        subject_id: spec.subject_id,
        result: result.result,
        matches: result.matches.clone(),
        highest_score: result.highest_score,
        input_hash: result.input_hash.clone(),
        provider_code: result.provider_code.clone(),
    })
}

async fn apply_owner_screening_statuses(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owners: &[ScreeningOwner],
    report: &ScreeningReport,
) -> Result<(), WorkerError> {
    for outcome in &report.outcomes {
        if outcome.subject_type != ScreeningSubjectKind::BeneficialOwner {
            continue;
        }
        let status = owner_screening_status(outcome.result);
        let Some(owner) = owners.iter().find(|owner| owner.id == outcome.subject_id) else {
            continue;
        };
        if owner.screening_status == status {
            continue;
        }
        sqlx::query(
            "UPDATE beneficial_owners SET screening_status = $2::\"ScreeningStatus\", updated_at = now()
              WHERE id = $1",
        )
        .bind(owner.id)
        .bind(status)
        .execute(&mut **tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
    }
    Ok(())
}

async fn handle_confirmed_match(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    merchant: &ScreeningMerchant,
    owners: &[ScreeningOwner],
    report: &ScreeningReport,
    now: NaiveDateTime,
) -> Result<(), WorkerError> {
    let rows = sqlx::query(
        "SELECT status::text AS status, trigger_reason FROM aml_cases
          WHERE subject_type = 'MERCHANT' AND subject_id = $1
          ORDER BY created_at DESC LIMIT 50",
    )
    .bind(merchant.id.to_string())
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
    let mut already_raised = false;
    for row in &rows {
        let status: String = row
            .try_get("status")
            .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
        let trigger: String = row
            .try_get("trigger_reason")
            .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
        if OPEN_AML_CASE_STATUSES.contains(&status.as_str())
            && trigger.starts_with("SCREENING_CONFIRMED_MATCH")
        {
            already_raised = true;
            break;
        }
    }
    let mut raised_trigger = "SCREENING_CONFIRMED_MATCH".to_owned();
    if !already_raised {
        if let Some((case_id, trigger_reason, severity)) =
            raise_confirmed_match_case(tx, report, now).await?
        {
            raised_trigger = trigger_reason.clone();
            write_system_audit(
                tx,
                &SystemAudit::new(
                    "AML_CASE_OPENED",
                    "AML_CASE",
                    &case_id.to_string(),
                    json!({}),
                    json!({
                        "merchantId": merchant.id,
                        "trigger_reason": trigger_reason,
                        "severity": severity,
                        "source": "PERIODIC_SCREENING",
                    }),
                ),
            )
            .await?;

            // F3: Auto-draft an STR regulatory report on confirmed SANCTIONS match.
            let has_sanctions = report
                .confirmed_matches
                .iter()
                .any(|m| matches!(m.list_type, ScreeningListType::Sanctions));
            if has_sanctions {
                let existing_str: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM regulatory_reports
                      WHERE aml_case_id = $1 AND report_type = 'SUSPICIOUS_ACTIVITY'::\"ReportingType\"
                      LIMIT 1",
                )
                .bind(case_id)
                .fetch_optional(&mut **tx)
                .await
                .unwrap_or(None);
                if existing_str.is_none() {
                    let payload_str = json!({
                        "trigger": "SANCTIONS_CONFIRMED_MATCH",
                        "merchantId": merchant.id,
                        "amlCaseId": case_id,
                        "matchCount": report.confirmed_matches.len(),
                        "generatedAt": now.and_utc().to_rfc3339(),
                    })
                    .to_string();
                    let _ = sqlx::query(
                        "INSERT INTO regulatory_reports (
                             id, created_at, updated_at, report_type, authority, subject_type,
                             subject_id, aml_case_id, payload_ciphertext, payload_sha256, status,
                             confidential, report_code, required_output_formats
                         ) VALUES (
                             $1::uuid, $2, $2, 'SUSPICIOUS_ACTIVITY'::\"ReportingType\", 'CBL',
                             'MERCHANT', $3, $4::uuid, $5, $6, 'DRAFT'::\"RegulatoryReportStatus\",
                             true, 'STR', ARRAY['XML']::text[]::\"ReportOutputFormat\"[]
                         )",
                    )
                    .bind(Uuid::now_v7())
                    .bind(now)
                    .bind(merchant.id.to_string())
                    .bind(case_id)
                    .bind(format!("draft:{payload_str}"))
                    .bind(pg_crypto::sha256_hex(payload_str.as_bytes()))
                    .execute(&mut **tx)
                    .await;
                }
            }
        }
    }
    if merchant.status == "ACTIVE" {
        sqlx::query(
            "UPDATE merchants SET status = 'SUSPENDED', suspended_at = $2,
                    suspension_reason_code = 'AML', updated_at = now(), version = version + 1
              WHERE id = $1 AND status = 'ACTIVE'",
        )
        .bind(merchant.id)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
        write_system_audit(
            tx,
            &SystemAudit::new(
                "MERCHANT_SUSPENDED",
                "MERCHANT",
                &merchant.id.to_string(),
                json!({}),
                json!({
                    "reason_code": "AML",
                    "trigger_reason": raised_trigger,
                    "source": "PERIODIC_SCREENING",
                    "owners": owners.iter().map(|owner| owner.id).collect::<Vec<_>>(),
                }),
            ),
        )
        .await?;
    }
    Ok(())
}

/// Opens the AML case of a confirmed match; returns `(id, triggerReason, severity)`.
async fn raise_confirmed_match_case(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    report: &ScreeningReport,
    now: NaiveDateTime,
) -> Result<Option<(Uuid, String, String)>, WorkerError> {
    if report.result != ScreeningResultCode::ConfirmedMatch || report.confirmed_matches.is_empty() {
        return Ok(None);
    }
    let mut list_types: Vec<ScreeningListType> = Vec::new();
    for matched in &report.confirmed_matches {
        if !list_types.contains(&matched.list_type) {
            list_types.push(matched.list_type);
        }
    }
    let severity = severity_for_lists(&list_types);
    let trigger_reason = format!(
        "SCREENING_CONFIRMED_MATCH:{}",
        list_types
            .iter()
            .map(|list| list.as_str())
            .collect::<Vec<_>>()
            .join(",")
    );
    let screening_id = report
        .outcomes
        .iter()
        .find(|outcome| outcome.result == ScreeningResultCode::ConfirmedMatch)
        .map(|outcome| outcome.screening_id);
    let subject = report
        .outcomes
        .iter()
        .find(|outcome| outcome.result == ScreeningResultCode::ConfirmedMatch);
    let highest_score = report
        .outcomes
        .iter()
        .filter_map(|outcome| outcome.highest_score)
        .max()
        .unwrap_or(0);
    let severity_inputs = json!({
        "screening_id": screening_id,
        "subject_type": subject.map(|outcome| outcome.subject_type.as_str()).unwrap_or("MERCHANT"),
        "subject_id": subject.map(|outcome| outcome.subject_id.to_string())
            .unwrap_or_else(|| report.merchant_id.to_string()),
        "list_types": list_types.iter().map(|list| list.as_str()).collect::<Vec<_>>(),
        "highest_score": highest_score,
        "matches": report.confirmed_matches.iter().map(|matched| json!({
            "list_type": matched.list_type.as_str(),
            "list_name": matched.list_name,
            "list_entry_ref": matched.list_entry_ref,
            "matched_name": matched.matched_name,
            "score": matched.score,
        })).collect::<Vec<_>>(),
    });
    let id = Uuid::now_v7();
    let sla_due_at = now + chrono::Duration::hours(severity_sla_hours(severity).max(1));
    sqlx::query(
        "INSERT INTO aml_cases (
            id, created_at, updated_at, subject_type, subject_id, trigger_reason, severity,
            severity_inputs_json, screening_id, status, sla_due_at, confidential
         ) VALUES ($1, $2, $2, 'MERCHANT'::\"AmlSubjectType\", $3, $4, $5::\"AmlSeverity\",
                   $6::jsonb, $7, 'OPEN'::\"AmlCaseStatus\", $8, true)",
    )
    .bind(id)
    .bind(now)
    .bind(report.merchant_id.to_string())
    .bind(&trigger_reason)
    .bind(severity)
    .bind(&severity_inputs)
    .bind(screening_id)
    .bind(sla_due_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| WorkerError::Failed(format!("periodic screening: {error}")))?;
    Ok(Some((id, trigger_reason, severity.to_owned())))
}

fn parse_sweep(raw: &str) -> Option<ListSweepState> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let fingerprint = value.get("fingerprint")?.as_str()?.to_owned();
    Some(ListSweepState {
        fingerprint,
        after_id: value
            .get("after_id")
            .or_else(|| value.get("afterId"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        screened: value.get("screened").and_then(Value::as_u64).unwrap_or(0),
        started_at: value
            .get("started_at")
            .or_else(|| value.get("startedAt"))
            .and_then(Value::as_str)
            .unwrap_or("1970-01-01T00:00:00.000Z")
            .to_owned(),
    })
}

fn iso(value: NaiveDateTime) -> String {
    value
        .and_utc()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[async_trait]
impl Worker for PeriodicScreeningWorker {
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
        let processed = self.tick_once().await?;
        if processed == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(processed))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fingerprint_is_sorted_and_stable() {
        let mut versions = BTreeMap::new();
        versions.insert("PEP".to_owned(), "v2".to_owned());
        versions.insert("SANCTIONS".to_owned(), "v1".to_owned());
        assert_eq!(fingerprint_list_versions(&versions), "PEP=v2&SANCTIONS=v1");
        assert_eq!(fingerprint_list_versions(&BTreeMap::new()), "");
    }

    #[test]
    fn the_strongest_result_fails_closed() {
        assert_eq!(
            strongest_screening_result(&[ScreeningResultCode::Clear, ScreeningResultCode::Error]),
            ScreeningResultCode::Error
        );
        assert_eq!(
            strongest_screening_result(&[
                ScreeningResultCode::Error,
                ScreeningResultCode::ConfirmedMatch
            ]),
            ScreeningResultCode::ConfirmedMatch
        );
        assert_eq!(
            strongest_screening_result(&[ScreeningResultCode::Clear]),
            ScreeningResultCode::Clear
        );
    }

    #[test]
    fn sanctions_are_critical_and_everything_else_high() {
        assert_eq!(
            severity_for_lists(&[ScreeningListType::Sanctions]),
            "CRITICAL"
        );
        assert_eq!(
            severity_for_lists(&[ScreeningListType::Pep, ScreeningListType::InternalWatchlist]),
            "HIGH"
        );
        assert_eq!(severity_sla_hours("CRITICAL"), 4);
        assert_eq!(severity_sla_hours("HIGH"), 24);
        assert_eq!(severity_sla_hours("MEDIUM"), 72);
        assert_eq!(severity_sla_hours("LOW"), 120);
    }

    #[test]
    fn owner_statuses_match_the_service() {
        assert_eq!(
            owner_screening_status(ScreeningResultCode::ConfirmedMatch),
            "CONFIRMED_MATCH"
        );
        assert_eq!(
            owner_screening_status(ScreeningResultCode::Error),
            "NOT_SCREENED"
        );
        assert_eq!(owner_screening_status(ScreeningResultCode::Clear), "CLEAR");
    }

    #[test]
    fn subjects_name_the_merchant_and_every_active_owner() {
        let merchant = ScreeningMerchant {
            id: Uuid::nil(),
            legal_name: "Acme Ltd".to_owned(),
            trade_name: Some("Acme".to_owned()),
            registration_no: Some("REG-1".to_owned()),
            tax_id: Some("TAX-1".to_owned()),
            status: "ACTIVE".to_owned(),
        };
        let owners = vec![
            ScreeningOwner {
                id: Uuid::from_u128(1),
                full_name_ar: "أحمد".to_owned(),
                full_name_en: Some("Ahmed".to_owned()),
                date_of_birth: NaiveDate::from_ymd_opt(1980, 1, 1).expect("date"),
                nationality: "LY".to_owned(),
                active: true,
                screening_status: "CLEAR".to_owned(),
            },
            ScreeningOwner {
                id: Uuid::from_u128(2),
                full_name_ar: "Inactive".to_owned(),
                full_name_en: None,
                date_of_birth: NaiveDate::from_ymd_opt(1980, 1, 1).expect("date"),
                nationality: "LY".to_owned(),
                active: false,
                screening_status: "CLEAR".to_owned(),
            },
        ];
        let subjects = merchant_screening_subjects(&merchant, &owners);
        assert_eq!(subjects.len(), 2);
        assert_eq!(subjects[0].subject_type, ScreeningSubjectKind::Merchant);
        assert_eq!(subjects[0].identifier.as_deref(), Some("REG-1"));
        assert_eq!(subjects[0].additional_identifiers, vec!["TAX-1"]);
        assert!(subjects[0].aliases.is_empty());
        assert_eq!(
            subjects[1].subject_type,
            ScreeningSubjectKind::BeneficialOwner
        );
        assert_eq!(subjects[1].names, vec!["أحمد", "Ahmed"]);
    }

    #[test]
    fn the_defaults_match_the_typescript_worker() {
        let config = PeriodicScreeningConfig::default();
        assert_eq!(config.interval_ms, 60_000, "Campaign v2 R2: 5 s -> 60 s");
        assert_eq!(config.screen_batch_size, 50);
        assert_eq!(config.rescreen_interval_ms, 24 * 60 * 60 * 1_000);
        assert_eq!(AML_LIST_FINGERPRINT_KEY, "aml.list_fingerprint");
        assert_eq!(AML_LIST_SWEEP_KEY, "aml.list_sweep");
    }

    #[test]
    fn the_due_query_uses_the_documented_placeholders() {
        assert!(DUE_MERCHANTS_SQL.contains("$1"));
        assert!(DUE_MERCHANTS_SQL.contains("$2"));
        assert!(DUE_MERCHANTS_SQL.contains("$3"));
        assert!(DUE_MERCHANTS_SQL.contains("FOR UPDATE SKIP LOCKED"));
        assert!(DUE_MERCHANTS_SQL.contains("subject_type = 'MERCHANT'"));
    }
}
