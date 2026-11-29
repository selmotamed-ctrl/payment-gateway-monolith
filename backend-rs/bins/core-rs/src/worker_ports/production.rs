//! Production collaborators for the background workers.
//!
//! `WorkerPorts::from_env()` can only build the object-storage client (it is pure
//! configuration). Every other port needs the process [`CheckoutPorts`], the main pool or the
//! platform settings, so they are built here once the [`AppState`] exists:
//!
//! | Port | Adapter | TypeScript source |
//! | :--- | :--- | :--- |
//! | `inquiry` | [`EngineInquiry`] over [`CheckoutPorts::engine`] | `productionRuntime.ts:362-374` |
//! | `screening` | [`WatchlistScreeningProvider`] over the `screening.watchlist` setting | `ScreeningProvider.ts` / `InternalWatchlistProvider` |
//! | background jobs | [`build_background_handlers`] (`RECONCILIATION_RUN`) | `BackgroundJobHandlers.ts` |
//! | `object_reader` | [`VaultObjectReader`] over the pgos1 vault | `createObjectReader` |
//!
//! The refund-inquiry query port is built here; the refund **resolution** adapter (AUTO-20) is
//! injected by `worker_runtime` from [`crate::worker_ports::refunds`], because it needs the
//! governance/ledger entry points and the canonical disabled system actor. Without that adapter the
//! dry-run default only audits and opens a case, exactly like TypeScript.

#![forbid(unsafe_code)]

use std::sync::Arc;

use async_trait::async_trait;
use pg_gov_exec::{execute_approval_subject, ApprovalSubjectLike, AuditContext, ExecutionInput};
use pg_guard::screening::{
    parse_published_watchlist, InternalWatchlistProvider, ScreeningResultCode as GuardResultCode,
    ScreeningSubject as GuardSubject, ScreeningSubjectType as GuardSubjectType,
};
use pg_workers::compliance_workers::{
    ScreeningListType, ScreeningMatch, ScreeningProvider, ScreeningResult, ScreeningResultCode,
    ScreeningSubject,
};
use pg_workers::expiry::{AttemptRow, InquiryOutcome, InquiryPort};
use pg_workers::lifecycle_workers::{
    default_background_job_handlers, AdjustmentExecutor, AdjustmentOutcome, BackgroundJobHandlers,
    BackgroundJobRow, ObjectReader, ReconciliationHandlerConfig, RefundInquiryHandlerConfig,
    RefundInquiryInput, RefundInquiryOutcome, RefundInquiryPort, RefundResolutionPort,
};
use pg_workers::runtime::WorkerError;
use sqlx::{PgPool, Row};

use crate::routes::checkout::service::CheckoutPorts;
use crate::worker_ports::kyb::ObjectStorageKybContentSource;

/// The TS `platform.engine.inquire` adapter (`productionRuntime.ts:362-374`).
///
/// The engine performs the transition (and the money finalisation on SUCCEEDED), so the worker
/// applies the returned status only as a conditional, idempotent write. `definitive` is true for
/// the two statuses the TypeScript treats as final: `SUCCEEDED` and `FAILED`.
pub struct EngineInquiry {
    checkout: Arc<CheckoutPorts>,
}

impl EngineInquiry {
    #[must_use]
    pub fn new(checkout: Arc<CheckoutPorts>) -> Self {
        Self { checkout }
    }
}

#[async_trait]
impl InquiryPort for EngineInquiry {
    async fn inquire(&self, attempt: &AttemptRow) -> Result<InquiryOutcome, WorkerError> {
        let attempt_id = attempt.id.to_string();
        let Some(loaded) = self
            .checkout
            .load_attempt(&attempt_id)
            .await
            .map_err(|error| WorkerError::Failed(format!("gateway inquiry: {error}")))?
        else {
            return Ok(InquiryOutcome {
                status: "UNKNOWN".to_owned(),
                substatus: Some("ATTEMPT_NOT_FOUND".to_owned()),
                canonical_error: None,
                settled_amount: None,
                provider_fee: None,
                definitive: false,
            });
        };
        let engine = self
            .checkout
            .engine(&loaded)
            .await
            .map_err(|error| WorkerError::Failed(format!("gateway inquiry: {error}")))?;
        let result = engine
            .inquire(&attempt_id)
            .await
            .map_err(|error| WorkerError::Failed(format!("gateway inquiry: {error}")))?;
        let status = result.status.as_str().to_owned();
        let definitive = status == "SUCCEEDED" || status == "FAILED";
        Ok(InquiryOutcome {
            status,
            substatus: result.substatus,
            canonical_error: result.canonical_error,
            settled_amount: result.attempt.settled_amount,
            provider_fee: result.attempt.gateway_fee_amount,
            definitive,
        })
    }
}

/// Reads a reconciliation statement from the shared object vault (`createObjectReader`).
pub struct VaultObjectReader {
    content: Arc<ObjectStorageKybContentSource>,
}

impl VaultObjectReader {
    #[must_use]
    pub fn new(content: Arc<ObjectStorageKybContentSource>) -> Self {
        Self { content }
    }
}

#[async_trait]
impl ObjectReader for VaultObjectReader {
    async fn read_internal(
        &self,
        object_id: uuid::Uuid,
        _consumer: &str,
    ) -> Result<Vec<u8>, WorkerError> {
        self.content.read_object(object_id).await
    }
}

/// The ongoing-screening provider backed by the `screening.watchlist` setting.
///
/// The guard's `InternalWatchlistProvider` is the same local list the hot-path guard screens
/// against. The setting is read for every call instead of caching: a newly published list takes
/// effect on the next period, and a screening run is already a batched background operation.
pub struct WatchlistScreeningProvider {
    pool: PgPool,
    code: String,
}

impl WatchlistScreeningProvider {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            code: "INTERNAL_WATCHLIST".to_owned(),
        }
    }

    async fn provider(&self) -> Result<InternalWatchlistProvider, WorkerError> {
        let value: Option<serde_json::Value> = sqlx::query_scalar(
            "SELECT value_json FROM platform_settings
              WHERE key = 'screening.watchlist' AND scope = 'PLATFORM' AND effective_from <= now()
              ORDER BY version DESC LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("screening watchlist: {error}")))?;
        let mut provider = InternalWatchlistProvider::default();
        if let Some(value) = value {
            if let Some(published) = parse_published_watchlist(&value) {
                let mut versions = std::collections::BTreeMap::new();
                versions.insert("INTERNAL_WATCHLIST".to_owned(), published.version);
                provider = InternalWatchlistProvider::new(
                    Some(self.code.clone()),
                    published.entries,
                    None,
                    None,
                    Some(versions),
                );
            }
        }
        Ok(provider)
    }
}

fn guard_subject(subject: &ScreeningSubject) -> GuardSubject {
    GuardSubject {
        subject_type: match subject.subject_type.as_str() {
            "MERCHANT" => GuardSubjectType::Merchant,
            _ => GuardSubjectType::BeneficialOwner,
        },
        subject_id: subject.subject_id.to_string(),
        names: subject.names.clone(),
        date_of_birth: subject
            .date_of_birth
            .map(|date| date.format("%Y-%m-%d").to_string()),
        nationality: subject.nationality.clone(),
        identifier: subject.identifier.clone(),
        aliases: subject.aliases.clone(),
    }
}

fn worker_result(result: pg_guard::screening::ScreeningResult) -> ScreeningResult {
    let result_code = match result.result {
        GuardResultCode::Clear => ScreeningResultCode::Clear,
        GuardResultCode::PotentialMatch => ScreeningResultCode::PotentialMatch,
        GuardResultCode::ConfirmedMatch => ScreeningResultCode::ConfirmedMatch,
        GuardResultCode::Error => ScreeningResultCode::Error,
    };
    let matches = result
        .matches
        .into_iter()
        .map(|hit| ScreeningMatch {
            list_type: ScreeningListType::parse(hit.list_type.as_str())
                .unwrap_or(ScreeningListType::InternalWatchlist),
            list_name: hit.list_name,
            list_entry_ref: hit.list_entry_ref,
            matched_name: hit.matched_name,
            score: u16::from(hit.score),
            attributes: serde_json::Value::Object(hit.attributes),
        })
        .collect();
    ScreeningResult {
        result: result_code,
        matches,
        highest_score: result.highest_score.map(u16::from),
        provider_code: result.provider_code,
        provider_request_ref: result.provider_request_ref,
        list_versions: result.list_versions,
        input_hash: result.input_hash,
    }
}

#[async_trait]
impl ScreeningProvider for WatchlistScreeningProvider {
    fn code(&self) -> &str {
        &self.code
    }

    async fn screen_subject(
        &self,
        subject: &ScreeningSubject,
        _purpose: &str,
    ) -> Result<ScreeningResult, WorkerError> {
        let provider = self.provider().await?;
        let input = guard_subject(subject);
        let result = provider.lookup(&input);
        Ok(worker_result(result))
    }

    async fn list_versions(
        &self,
    ) -> Result<std::collections::BTreeMap<String, String>, WorkerError> {
        Ok(self.provider().await?.versions().clone())
    }
}

/// The background handlers this build wires: `RECONCILIATION_RUN` (real vault reader), the refund
/// inquiry (engine replay, dry run) and, when supplied, `ADJUSTMENT_EXECUTION`. The fee-variance
/// poster stays the no-op (the reduced scenario port cannot express the signed variance, exactly
/// like the TypeScript without a `feeVariancePoster`).
#[must_use]
pub fn build_background_handlers(
    pool: PgPool,
    object_reader: Option<Arc<dyn ObjectReader>>,
    refund_inquiry: Arc<dyn RefundInquiryPort>,
    adjustment: Option<Arc<dyn AdjustmentExecutor>>,
) -> BackgroundJobHandlers {
    let mut reconciliation = ReconciliationHandlerConfig::new(pool.clone());
    reconciliation.object_reader = object_reader;
    let mut refund = RefundInquiryHandlerConfig::new(pool);
    refund.inquiry = Some(refund_inquiry);
    // The first release runs the refund inquiry as a dry run (the TypeScript default): a definitive
    // answer is audited and handed to an operator, never booked automatically.
    refund.dry_run = true;
    refund.resolution = None::<Arc<dyn RefundResolutionPort>>;
    default_background_job_handlers(reconciliation, refund, adjustment)
}

/// The production refund inquiry: replay the refund with the same adjustment id on a rail that
/// declares `refund_idempotent` (`createEngineRefundInquiryPort`, `RefundInquiry.ts:342-379`).
///
/// No rail flow has a refund-status phase, so the replay is the only safe question. A replayed
/// `FAILED` is not treated as definitive: the first call may still have paid.
pub struct EngineRefundInquiry {
    checkout: Arc<CheckoutPorts>,
}

impl EngineRefundInquiry {
    #[must_use]
    pub fn new(checkout: Arc<CheckoutPorts>) -> Self {
        Self { checkout }
    }
}

#[async_trait]
impl RefundInquiryPort for EngineRefundInquiry {
    async fn inquire(
        &self,
        input: &RefundInquiryInput,
    ) -> Result<RefundInquiryOutcome, WorkerError> {
        let row = sqlx::query(
            "SELECT r.capabilities FROM payment_attempts a
               LEFT JOIN rails r ON r.id = a.rail_id
              WHERE a.id = $1::uuid",
        )
        .bind(input.attempt_id)
        .fetch_optional(&self.checkout.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("refund inquiry: {error}")))?;
        let Some(row) = row else {
            return Ok(RefundInquiryOutcome {
                status: "UNKNOWN".to_owned(),
                definitive: false,
                supported: Some(false),
                ownership_mode: None,
                detail: Some("The refunded attempt does not exist".to_owned()),
            });
        };
        let capabilities: serde_json::Value = row.try_get("capabilities").unwrap_or_default();
        if capabilities
            .get("refund_idempotent")
            .and_then(serde_json::Value::as_bool)
            != Some(true)
        {
            return Ok(RefundInquiryOutcome {
                status: "UNKNOWN".to_owned(),
                definitive: false,
                supported: Some(false),
                ownership_mode: None,
                detail: Some(
                    "The rail offers no refund inquiry (capability 'refund_idempotent' is not declared)"
                        .to_owned(),
                ),
            });
        }
        let amount = input.amount.parse::<rust_decimal::Decimal>().map_err(|_| {
            WorkerError::Failed("refund inquiry: the amount is not a decimal".to_owned())
        })?;
        let Some(attempt) = self
            .checkout
            .load_attempt(&input.attempt_id.to_string())
            .await
            .map_err(|error| WorkerError::Failed(format!("refund inquiry: {error}")))?
        else {
            return Ok(RefundInquiryOutcome {
                status: "UNKNOWN".to_owned(),
                definitive: false,
                supported: Some(false),
                ownership_mode: None,
                detail: Some("The refunded attempt does not exist".to_owned()),
            });
        };
        let engine = self
            .checkout
            .engine(&attempt)
            .await
            .map_err(|error| WorkerError::Failed(format!("refund inquiry: {error}")))?;
        let result = engine
            .refund(
                &input.attempt_id.to_string(),
                amount,
                &input.adjustment_id.to_string(),
            )
            .await
            .map_err(|error| WorkerError::Failed(format!("refund inquiry: {error}")))?;
        let status = result.status.as_str();
        if matches!(status, "REFUNDED" | "PARTIALLY_REFUNDED" | "SUCCEEDED") {
            return Ok(RefundInquiryOutcome {
                status: "SUCCEEDED".to_owned(),
                definitive: true,
                supported: Some(true),
                ownership_mode: Some(result.attempt.ownership_mode.as_str().to_owned()),
                detail: None,
            });
        }
        Ok(RefundInquiryOutcome {
            status: "UNKNOWN".to_owned(),
            definitive: false,
            supported: Some(true),
            ownership_mode: None,
            detail: Some(format!(
                "The replayed refund answered {}",
                if status.is_empty() { "nothing" } else { status }
            )),
        })
    }
}

/// Executes an approved adjustment through the same dispatcher the approval route uses
/// (`executeApprovalSubject` in the `ADJUSTMENT_EXECUTION` handler).
pub struct GovernanceAdjustmentExecutor {
    pool: PgPool,
    audit_outbox_enabled: bool,
}

impl GovernanceAdjustmentExecutor {
    #[must_use]
    pub fn new(pool: PgPool, audit_outbox_enabled: bool) -> Self {
        Self {
            pool,
            audit_outbox_enabled,
        }
    }
}

#[async_trait]
impl AdjustmentExecutor for GovernanceAdjustmentExecutor {
    async fn execute(&self, job: &BackgroundJobRow) -> Result<AdjustmentOutcome, WorkerError> {
        let payload = job.payload_json.as_object();
        let text = |key: &str| -> Option<String> {
            payload
                .and_then(|object| object.get(key))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .filter(|value| !value.is_empty())
        };
        let approval_id = text("approvalRequestId")
            .or_else(|| Some(job.reference_id.clone()))
            .and_then(|value| uuid::Uuid::parse_str(&value).ok())
            .ok_or_else(|| {
                WorkerError::Failed(
                    "BACKGROUND_JOB_PAYLOAD_INVALID: approvalRequestId is required".to_owned(),
                )
            })?;
        let row = sqlx::query(
            "SELECT a.subject_type, a.subject_id, a.maker_user_id::text AS maker_user_id,
                    a.payload_diff_json, a.checker_user_id::text AS checker_user_id,
                    u.role::text AS checker_role, a.state::text AS state
               FROM approval_requests a
               LEFT JOIN users u ON u.id = a.checker_user_id
              WHERE a.id = $1::uuid",
        )
        .bind(approval_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("adjustment execution: {error}")))?;
        let Some(row) = row else {
            return Err(WorkerError::Failed(
                "APPROVAL_REQUEST_NOT_FOUND: the approval does not exist".to_owned(),
            ));
        };
        let state: String = row
            .try_get("state")
            .map_err(|error| WorkerError::Failed(format!("adjustment execution: {error}")))?;
        if state != "APPROVED" && state != "EXECUTED" {
            return Err(WorkerError::Failed(format!(
                "APPROVAL_NOT_APPROVED: the approval is {state}"
            )));
        }
        let checker_user_id: Option<String> = row.try_get("checker_user_id").ok().flatten();
        let Some(checker_user_id) = checker_user_id else {
            return Err(WorkerError::Failed(
                "APPROVAL_CHECKER_MISSING: the approval has no checker".to_owned(),
            ));
        };
        let checker_role: Option<String> = row.try_get("checker_role").ok().flatten();
        let checker_role = checker_role
            .or_else(|| text("checkerRole"))
            .ok_or_else(|| {
                WorkerError::Failed("APPROVAL_CHECKER_MISSING: the checker has no role".to_owned())
            })?;
        let subject_type: String = row
            .try_get("subject_type")
            .map_err(|error| WorkerError::Failed(format!("adjustment execution: {error}")))?;
        let subject_id: String = row
            .try_get("subject_id")
            .map_err(|error| WorkerError::Failed(format!("adjustment execution: {error}")))?;
        let maker_user_id: String = row
            .try_get("maker_user_id")
            .map_err(|error| WorkerError::Failed(format!("adjustment execution: {error}")))?;
        let payload_diff_json: serde_json::Value = row
            .try_get("payload_diff_json")
            .unwrap_or(serde_json::Value::Null);
        let notes = text("notes");
        let outcome = text("outcome");
        let approval = ApprovalSubjectLike {
            id: approval_id,
            subject_type,
            subject_id,
            maker_user_id,
            payload_diff_json,
        };
        let input = ExecutionInput {
            approval: &approval,
            checker_user_id: &checker_user_id,
            checker_role: &checker_role,
            notes: notes.as_deref(),
            outcome: outcome.as_deref(),
            audit: AuditContext {
                audit_outbox_enabled: self.audit_outbox_enabled,
                ..AuditContext::default()
            },
            now: chrono::Utc::now(),
        };
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("adjustment execution: {error}")))?;
        let result = execute_approval_subject(&mut tx, &input)
            .await
            .map_err(|error| WorkerError::Failed(format!("{}: {}", error.code, error.message)))?;
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("adjustment execution: {error}")))?;
        let status = result
            .status
            .map(|status| status.as_str().to_owned())
            .unwrap_or_else(|| "SKIPPED".to_owned());
        Ok(AdjustmentOutcome {
            status,
            journal_entry_id: result
                .journal_entry_id
                .and_then(|value| uuid::Uuid::parse_str(&value).ok()),
            idempotent: result.idempotent.unwrap_or(false),
        })
    }
}

/// The ports every production build has: the engine inquiry, the watchlist screening provider, the
/// stored-callback retry handler and the background-job handlers.
pub struct ProductionPorts {
    pub inquiry: Arc<dyn InquiryPort>,
    pub screening: Arc<dyn ScreeningProvider>,
    pub inbound_handler: Arc<dyn pg_workers::inbox::InboundEventHandler>,
    pub background_jobs: BackgroundJobHandlers,
}

/// Builds the ports that only need the checkout service and the main pool.
#[must_use]
pub fn build_production_ports(
    checkout: Arc<CheckoutPorts>,
    pool: PgPool,
    object_reader: Option<Arc<dyn ObjectReader>>,
    audit_outbox_enabled: bool,
) -> ProductionPorts {
    let refund_inquiry = Arc::new(EngineRefundInquiry::new(checkout.clone()));
    let adjustment = Arc::new(GovernanceAdjustmentExecutor::new(
        pool.clone(),
        audit_outbox_enabled,
    ));
    ProductionPorts {
        inquiry: Arc::new(EngineInquiry::new(checkout.clone())),
        screening: Arc::new(WatchlistScreeningProvider::new(pool.clone())),
        inbound_handler: Arc::new(crate::worker_ports::inbound::StoredInboundHandler::new(
            checkout,
            pool.clone(),
        )),
        background_jobs: build_background_handlers(
            pool,
            object_reader,
            refund_inquiry,
            Some(adjustment),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_workers::lifecycle_workers::BackgroundJobHandlers;
    use sqlx::postgres::PgPoolOptions;

    fn lazy_pool() -> PgPool {
        PgPoolOptions::new()
            .connect_lazy("postgresql://user@127.0.0.1:1/unreachable")
            .expect("lazy pool")
    }

    #[tokio::test]
    async fn reconciliation_is_registered_as_a_background_job_type() {
        let handlers = build_background_handlers(
            lazy_pool(),
            None,
            std::sync::Arc::new(EngineRefundInquiry::new(
                crate::routes::checkout::service::CheckoutPorts::new(lazy_pool()),
            )),
            None,
        );
        assert!(handlers.get("RECONCILIATION_RUN").is_some());
        assert!(handlers.get("REFUND_INQUIRY").is_some());
        assert_eq!(
            handlers.job_types(),
            vec!["RECONCILIATION_RUN", "REFUND_INQUIRY"]
        );
    }

    #[tokio::test]
    async fn the_production_builder_returns_every_required_port() {
        let pool = lazy_pool();
        let checkout = crate::routes::checkout::service::CheckoutPorts::new(pool.clone());
        let ports = build_production_ports(checkout, pool, None, false);
        let _ = &ports.inquiry;
        let _ = &ports.screening;
        assert!(ports.background_jobs.get("RECONCILIATION_RUN").is_some());
        assert!(ports.background_jobs.get("REFUND_INQUIRY").is_some());
        assert!(ports.background_jobs.get("ADJUSTMENT_EXECUTION").is_some());
        let _ = &ports.inbound_handler;
    }

    #[test]
    fn an_empty_background_set_is_detected() {
        assert!(BackgroundJobHandlers::new().is_empty());
    }
}
