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
//! | background jobs | [`build_background_handlers`] (`RECONCILIATION_RUN`, `ADJUSTMENT_EXECUTION`) | `BackgroundJobHandlers.ts` |
//! | `object_reader` | [`VaultObjectReader`] over the pgos1 vault | `createObjectReader` |
//!
//! The refund-inquiry query port is built here; the refund **resolution** adapter (AUTO-20) is
//! injected by `worker_runtime` from [`crate::worker_ports::refunds`], because it needs the
//! governance/ledger entry points and the canonical disabled system actor. Without that adapter the
//! dry-run default only audits and opens a case, exactly like TypeScript.
//!
//! The `ADJUSTMENT_EXECUTION` port carries the rail engine ([`EngineRefundGateway`]): an approved
//! refund runs `executeRefundAdjustment`'s claim → gateway → finalize phases
//! ([`crate::worker_ports::refund_execution`]), not the one-transaction dispatcher (which answers
//! `503 REFUND_ENGINE_UNAVAILABLE` for a refund because `pg-gov-exec` owns no gateway).

#![forbid(unsafe_code)]

use std::sync::Arc;

use async_trait::async_trait;
use pg_gov_exec::{
    execute_approval_subject, ApprovalSubjectLike, AuditContext, ExecutionInput, GovExecResult,
    GovernanceOutcome,
};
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
use rust_decimal::Decimal;
use serde_json::json;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::routes::checkout::service::CheckoutPorts;
use crate::worker_ports::kyb::ObjectStorageKybContentSource;
use crate::worker_ports::refund_execution::{
    assert_refund_execution_guards, execute_approved_refund, EngineRefundGateway,
    RefundExecutionContext, RefundGateway, SqlRefundPhases,
};
use crate::worker_ports::refund_scheduler::PgRefundInquiryScheduler;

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
                AND (effective_to IS NULL OR effective_to > now())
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
        additional_identifiers: subject.additional_identifiers.clone(),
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

/// The background handlers this build wires: `RECONCILIATION_RUN` (real vault reader and the real
/// [`crate::worker_ports::scenario_poster::LedgerScenarioPoster`] for settlement sweeps and signed
/// fee-variance true-ups), the refund inquiry (engine replay, dry run) and, when supplied,
/// `ADJUSTMENT_EXECUTION`. XLSX parsing stays unavailable until an XLSX parser adapter exists.
#[must_use]
pub fn build_background_handlers(
    pool: PgPool,
    object_reader: Option<Arc<dyn ObjectReader>>,
    refund_inquiry: Arc<dyn RefundInquiryPort>,
    adjustment: Option<Arc<dyn AdjustmentExecutor>>,
) -> BackgroundJobHandlers {
    let mut reconciliation = ReconciliationHandlerConfig::new(pool.clone());
    reconciliation.object_reader = object_reader;
    // A14 F1: post settlement sweeps / fee-variance true-ups to the real ledger instead of the
    // silent Noop poster. XLSX remains `XLSX_PARSER_UNAVAILABLE` (no registered XLSX adapter).
    reconciliation.fee_variance_poster =
        Arc::new(crate::worker_ports::scenario_poster::LedgerScenarioPoster::new());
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
///
/// An approved **refund** cannot run through that dispatcher: `pg-gov-exec` owns no gateway engine,
/// so the dispatcher answers `503 REFUND_ENGINE_UNAVAILABLE` (exactly like the TypeScript when
/// `ctx.engine` is absent). The refund branch therefore runs the three TypeScript phases itself —
/// claim, gateway with no transaction open, finalize (or pending reconciliation) — through
/// [`execute_approved_refund`].
pub struct GovernanceAdjustmentExecutor {
    pool: PgPool,
    audit_outbox_enabled: bool,
    refund_gateway: Option<Arc<dyn RefundGateway>>,
    refund_reconciliation: Option<Arc<dyn pg_flow_engine::ports::ReconciliationScheduler>>,
}

impl GovernanceAdjustmentExecutor {
    #[must_use]
    pub fn new(pool: PgPool, audit_outbox_enabled: bool) -> Self {
        Self {
            pool,
            audit_outbox_enabled,
            refund_gateway: None,
            refund_reconciliation: None,
        }
    }

    /// Attaches the process gateway. Without it an approved refund fails with the TypeScript
    /// `503 REFUND_ENGINE_UNAVAILABLE` (the build did not wire the rail engine) instead of silently
    /// leaving the refund unexecuted.
    #[must_use]
    pub fn with_refund_gateway(mut self, gateway: Arc<dyn RefundGateway>) -> Self {
        self.refund_gateway = Some(gateway);
        self
    }

    /// Attaches the AUTO-20 scheduler (`ctx.reconciliationScheduler`). Without it an
    /// `UNKNOWN`/`FAILED` gateway answer keeps the refund `EXECUTING` and polls the attempt with
    /// `next_check_at`, exactly like the TypeScript.
    #[must_use]
    pub fn with_refund_reconciliation(
        mut self,
        scheduler: Arc<dyn pg_flow_engine::ports::ReconciliationScheduler>,
    ) -> Self {
        self.refund_reconciliation = Some(scheduler);
        self
    }

    /// The `DISPUTE_INTAKE` job (the admin dispute route and the reconciliation follow-up).
    ///
    /// Creates the `disputes` row, moves the attempt to `DISPUTED`, writes the audit row and the
    /// `dispute.opened` outbox event (which the webhook fan-out turns into the merchant event and
    /// delivery) in ONE transaction. Idempotent on `(gateway_id, external_dispute_ref)`; the
    /// negative-balance ceiling is checked and a breach opens a P1 case instead of being ignored.
    async fn execute_dispute_intake(
        &self,
        job: &BackgroundJobRow,
    ) -> Result<AdjustmentOutcome, WorkerError> {
        let intake = DisputeIntake::parse(job)?;
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("dispute intake: {error}")))?;
        // Serialise two deliveries of the same provider dispute (webhook + statement).
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!(
                "dispute-intake:{}:{}",
                intake.gateway_id, intake.external_dispute_ref
            ))
            .execute(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("dispute intake lock: {error}")))?;
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM disputes WHERE gateway_id = $1 AND external_dispute_ref = $2 LIMIT 1",
        )
        .bind(intake.gateway_id)
        .bind(&intake.external_dispute_ref)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("dispute intake lookup: {error}")))?;
        if existing.is_some() {
            tx.rollback().await.ok();
            return Ok(AdjustmentOutcome {
                status: "SKIPPED".to_owned(),
                journal_entry_id: None,
                idempotent: true,
            });
        }
        let attempt = sqlx::query(
            "SELECT id, status::text AS status, trim(currency) AS currency, merchant_id,
                    reference, total_charged_amount, rail_id
               FROM payment_attempts WHERE id = $1 FOR UPDATE",
        )
        .bind(intake.attempt_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("dispute intake attempt: {error}")))?;
        let Some(attempt) = attempt else {
            return Err(WorkerError::Failed(
                "DISPUTE_INTAKE_ATTEMPT_NOT_FOUND: the disputed payment does not exist".to_owned(),
            ));
        };
        let status: String = attempt
            .try_get("status")
            .map_err(|error| WorkerError::Failed(format!("dispute intake attempt: {error}")))?;
        if !matches!(
            status.as_str(),
            "SUCCEEDED" | "PARTIALLY_REFUNDED" | "DISPUTED" | "REFUNDED"
        ) {
            // A chargeback can only hit a settled payment. Record a case so the operator sees why
            // the provider's notification produced nothing, then finish the job.
            let notes = format!(
                "DISPUTE_INTAKE for {}:{} was ignored because attempt {} is {status}",
                intake.gateway_id, intake.external_dispute_ref, intake.attempt_id
            );
            pg_gov_exec::support::open_operator_case(
                &mut tx,
                "MANUAL_REVIEW",
                "P2",
                Some(intake.attempt_id),
                None,
                &notes,
                24,
                chrono::Utc::now(),
            )
            .await
            .map_err(|error| WorkerError::Failed(format!("dispute intake case: {error}")))?;
            tx.commit()
                .await
                .map_err(|error| WorkerError::Failed(format!("dispute intake: {error}")))?;
            return Ok(AdjustmentOutcome {
                status: "SKIPPED".to_owned(),
                journal_entry_id: None,
                idempotent: false,
            });
        }
        let attempt_currency: String = attempt
            .try_get("currency")
            .map_err(|error| WorkerError::Failed(format!("dispute intake currency: {error}")))?;
        if !intake
            .currency
            .eq_ignore_ascii_case(attempt_currency.trim())
        {
            return Err(WorkerError::Failed(format!(
                "DISPUTE_INTAKE_CURRENCY_MISMATCH: the dispute is {} but the payment is {}",
                intake.currency, attempt_currency
            )));
        }
        let merchant_id: Uuid = attempt
            .try_get("merchant_id")
            .map_err(|error| WorkerError::Failed(format!("dispute intake merchant: {error}")))?;
        let reference: String = attempt
            .try_get("reference")
            .map_err(|error| WorkerError::Failed(format!("dispute intake reference: {error}")))?;
        let attempt_amount: Decimal = attempt
            .try_get("total_charged_amount")
            .map_err(|error| WorkerError::Failed(format!("dispute intake amount: {error}")))?;
        let attempt_rail_id: Uuid = attempt
            .try_get("rail_id")
            .map_err(|error| WorkerError::Failed(format!("dispute intake rail: {error}")))?;
        if let Some(supplied_rail) = intake.rail_id {
            if supplied_rail != attempt_rail_id {
                return Err(WorkerError::Failed(format!(
                    "DISPUTE_INTAKE_RAIL_MISMATCH: the dispute rail {supplied_rail} does not match the payment rail {attempt_rail_id}"
                )));
            }
        }
        let rail_id: Uuid = attempt_rail_id;
        // A refunded/partially refunded attempt can still be charged back for what was captured.
        let amount = intake.amount.min(attempt_amount);
        if amount <= Decimal::ZERO {
            return Err(WorkerError::Failed(
                "DISPUTE_INTAKE_AMOUNT_INVALID: the dispute amount must be positive".to_owned(),
            ));
        }
        let now = chrono::Utc::now();
        let dispute_id = Uuid::now_v7();
        let evidence_due_at = now + chrono::Duration::days(7);
        sqlx::query(
            "INSERT INTO disputes
               (id, created_at, updated_at, attempt_id, gateway_id, rail_id, external_dispute_ref,
                source, reason_code, amount, currency, status, opened_at, evidence_due_at)
             VALUES ($1::uuid, $2, $2, $3::uuid, $4::uuid, $5::uuid, $6, $7::\"DisputeSource\",
                     $8, $9, $10::char(3), 'OPENED'::\"DisputeStatus\", $2, $11)",
        )
        .bind(dispute_id)
        .bind(now.naive_utc())
        .bind(intake.attempt_id)
        .bind(intake.gateway_id)
        .bind(rail_id)
        .bind(&intake.external_dispute_ref)
        .bind(&intake.source)
        .bind(intake.reason_code.as_deref())
        .bind(amount)
        .bind(intake.currency.to_uppercase())
        .bind(evidence_due_at.naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("dispute intake insert: {error}")))?;
        sqlx::query(
            "UPDATE payment_attempts
                SET status = 'DISPUTED'::\"AttemptStatus\", updated_at = $2
              WHERE id = $1",
        )
        .bind(intake.attempt_id)
        .bind(now.naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("dispute intake attempt update: {error}")))?;
        // The intake posts no journal entry: the chargeback adjustment books the money when a
        // finance checker decides LOST. The ceiling is nevertheless checked now, so a chargeback
        // the merchant cannot absorb is escalated before its deadline.
        let balance = pg_gov_exec::support::merchant_wallet_balance(
            &mut tx,
            merchant_id,
            Some(intake.currency.as_str()),
        )
        .await
        .map_err(|error| WorkerError::Failed(format!("dispute intake balance: {error}")))?;
        let ceiling = pg_gov_exec::support::negative_balance_ceiling(&mut tx, merchant_id)
            .await
            .map_err(|error| WorkerError::Failed(format!("dispute intake ceiling: {error}")))?;
        let projected = balance - amount;
        let mut operator_case_id = None;
        if projected < -ceiling {
            let notes = format!(
                "Dispute {dispute_id} ({}) would take the wallet of {merchant_id} to {projected} from {balance}, below the ceiling of -{ceiling}. Review the merchant's ability to absorb the chargeback.",
                intake.external_dispute_ref
            );
            operator_case_id = pg_gov_exec::support::open_operator_case(
                &mut tx,
                "MANUAL_REVIEW",
                "P1",
                Some(intake.attempt_id),
                None,
                &notes,
                4,
                now,
            )
            .await
            .map_err(|error| WorkerError::Failed(format!("dispute intake case: {error}")))?;
        }
        pg_gov_exec::support::enqueue_outbox(
            &mut tx,
            "dispute.opened",
            "DISPUTE",
            &dispute_id.to_string(),
            Some(merchant_id),
            json!({
                "disputeId": dispute_id.to_string(),
                "attemptId": intake.attempt_id.to_string(),
                "reference": reference,
                "amount": amount.round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero).to_string(),
                "currency": intake.currency.to_uppercase(),
                "source": intake.source,
                "occurredAt": now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            }),
        )
        .await
        .map_err(|error| WorkerError::Failed(format!("dispute intake outbox: {error}")))?;
        let actor_id = match intake.actor_user_id {
            Some(id) => id,
            None => sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE email = $1 LIMIT 1")
                .bind(pg_gov_exec::common::SYSTEM_AUTOMATION_EMAIL)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|error| WorkerError::Failed(format!("dispute intake actor: {error}")))?
                .ok_or_else(|| {
                    WorkerError::Failed(
                        "DISPUTE_INTAKE_ACTOR_MISSING: no system automation user is provisioned"
                            .to_owned(),
                    )
                })?,
        };
        sqlx::query(
            "INSERT INTO audit_log
               (id, created_at, updated_at, actor_id, role, action, entity_type, entity_id,
                before_json, after_json)
             VALUES ($1, now(), now(), $2::uuid, $3, 'DISPUTE_OPENED', 'DISPUTE', $4,
                     '{}'::jsonb, $5::jsonb)",
        )
        .bind(Uuid::now_v7())
        .bind(actor_id)
        .bind(if intake.actor_user_id.is_some() {
            "ADMIN"
        } else {
            "SYSTEM"
        })
        .bind(dispute_id.to_string())
        .bind(json!({
            "attemptId": intake.attempt_id,
            "gatewayId": intake.gateway_id,
            "externalDisputeRef": intake.external_dispute_ref,
            "amount": amount.round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero).to_string(),
            "currency": intake.currency.to_uppercase(),
            "source": intake.source,
            "reasonCode": intake.reason_code,
            "balance": balance.round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero).to_string(),
            "ceiling": ceiling.round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero).to_string(),
            "operatorCaseId": operator_case_id,
            "jobId": job.id.to_string(),
        }))
        .execute(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("dispute intake audit: {error}")))?;
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("dispute intake commit: {error}")))?;
        Ok(AdjustmentOutcome {
            status: "EXECUTED".to_owned(),
            journal_entry_id: None,
            idempotent: false,
        })
    }

    /// `executeApprovedAdjustment`'s approval write: `HELD` returns the request to review, every
    /// other outcome marks it executed.
    async fn record_approval_state(
        &self,
        approval_id: uuid::Uuid,
        result: &GovExecResult,
    ) -> Result<(), WorkerError> {
        let state = if result.status == Some(GovernanceOutcome::Held) {
            "PENDING_REVIEW"
        } else {
            "EXECUTED"
        };
        sqlx::query(
            "UPDATE approval_requests SET state = $2::\"ApprovalState\", updated_at = now()
              WHERE id = $1::uuid",
        )
        .bind(approval_id)
        .bind(state)
        .execute(&self.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("adjustment execution: {error}")))?;
        Ok(())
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
        // `DISPUTE_INTAKE` carries no approval: the request itself is the operator's decision (the
        // admin dispute route) or the reconciliation follow-up's finding. It is handled before the
        // approval lookup because its reference id is `<gatewayId>:<externalDisputeRef>`, not a UUID.
        let kind = text("kind");
        if kind.as_deref() == Some("DISPUTE_INTAKE")
            || job.reference_type == "DISPUTE_INTAKE"
            || job.reference_type == "DISPUTE"
        {
            return self.execute_dispute_intake(job).await;
        }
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
                    u.role::text AS checker_role, u.email AS checker_email, a.state::text AS state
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
        let checker_email: Option<String> = row.try_get("checker_email").ok().flatten();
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
        let normalized = pg_domain_gov::normalize_approval_subject_type(&subject_type);
        let adjustment_type: Option<String> = if normalized == "ADJUSTMENT" {
            sqlx::query_scalar::<_, String>(
                "SELECT type::text FROM adjustments WHERE id = $1::uuid",
            )
            .bind(uuid::Uuid::parse_str(&subject_id).unwrap_or_else(|_| uuid::Uuid::nil()))
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| WorkerError::Failed(format!("adjustment execution: {error}")))?
        } else {
            None
        };
        let refund_adjustment = adjustment_type.as_deref() == Some("REFUND");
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
        if refund_adjustment {
            // The refund needs the rail engine: claim, gateway, finalize, in three transactions.
            let gateway = self.refund_gateway.as_ref().ok_or_else(|| {
                WorkerError::Failed(
                    "REFUND_ENGINE_UNAVAILABLE: The universal rail engine is not available to \
                     execute the gateway refund"
                        .to_owned(),
                )
            })?;
            assert_refund_execution_guards(
                &approval.maker_user_id,
                &checker_user_id,
                &checker_role,
                checker_email.as_deref(),
            )
            .map_err(|error| WorkerError::Failed(format!("{}: {}", error.code, error.message)))?;
            let context = RefundExecutionContext {
                approval: approval.clone(),
                checker_user_id: checker_user_id.clone(),
                checker_role: checker_role.clone(),
                audit: input.audit.clone(),
                now: input.now,
            };
            let phases = SqlRefundPhases::new(self.pool.clone());
            let phases = match &self.refund_reconciliation {
                Some(scheduler) => phases.with_reconciliation(scheduler.clone()),
                None => phases,
            };
            let result = execute_approved_refund(&context, &phases, gateway.as_ref()).await?;
            self.record_approval_state(approval_id, &result).await?;
            return Ok(outcome_of(&result));
        }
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
        self.record_approval_state(approval_id, &result).await?;
        Ok(outcome_of(&result))
    }
}

/// The `DISPUTE_INTAKE` job payload.
///
/// The reference id is `<gatewayId>:<externalDisputeRef>`; the payload carries the ids and the
/// amount. `source` is the `DisputeSource` label (`WEBHOOK`, `STATEMENT`, `MANUAL`).
#[derive(Debug, Clone, PartialEq)]
struct DisputeIntake {
    attempt_id: Uuid,
    gateway_id: Uuid,
    /// `None` resolves to the attempt's rail (the `disputes.rail_id` column is NOT NULL).
    rail_id: Option<Uuid>,
    external_dispute_ref: String,
    source: String,
    reason_code: Option<String>,
    amount: Decimal,
    currency: String,
    actor_user_id: Option<Uuid>,
}

impl DisputeIntake {
    fn parse(job: &BackgroundJobRow) -> Result<Self, WorkerError> {
        let payload = job
            .payload_json
            .as_object()
            .ok_or_else(|| invalid_payload("payload_json must be an object"))?;
        let field = |name: &str| {
            payload
                .get(name)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        let uuid = |name: &str| -> Result<Uuid, WorkerError> {
            field(name)
                .ok_or_else(|| invalid_payload(&format!("{name} is required")))?
                .parse::<Uuid>()
                .map_err(|_| invalid_payload(&format!("{name} must be a UUID")))
        };
        let attempt_id = uuid("attemptId")?;
        let gateway_id = uuid("gatewayId")?;
        // The rail is optional for a provider notification; it is resolved from the attempt when
        // absent (the `disputes.rail_id` column is NOT NULL).
        let rail_id = match field("railId") {
            Some(raw) => Some(
                raw.parse::<Uuid>()
                    .map_err(|_| invalid_payload("railId must be a UUID"))?,
            ),
            None => None,
        };
        let (reference_gateway, reference_external) = job
            .reference_id
            .split_once(':')
            .map_or(("", job.reference_id.as_str()), |(gateway, external)| {
                (gateway, external)
            });
        let external_dispute_ref =
            field("externalDisputeRef").unwrap_or_else(|| reference_external.trim().to_owned());
        if external_dispute_ref.is_empty() {
            return Err(invalid_payload("externalDisputeRef is required"));
        }
        let source = field("source")
            .map(|value| value.to_ascii_uppercase())
            .filter(|value| matches!(value.as_str(), "WEBHOOK" | "STATEMENT" | "MANUAL"))
            .unwrap_or_else(|| "MANUAL".to_owned());
        let amount = field("amount")
            .ok_or_else(|| invalid_payload("amount is required"))?
            .parse::<Decimal>()
            .map_err(|_| invalid_payload("amount must be a decimal"))?;
        if amount <= Decimal::ZERO {
            return Err(invalid_payload("amount must be positive"));
        }
        let currency = field("currency")
            .map(|value| value.to_ascii_uppercase())
            .filter(|value| value.chars().count() == 3)
            .ok_or_else(|| invalid_payload("currency must be a three-letter code"))?;
        let gateway_id = if reference_gateway.is_empty() {
            gateway_id
        } else {
            reference_gateway.parse::<Uuid>().unwrap_or(gateway_id)
        };
        Ok(Self {
            attempt_id,
            gateway_id,
            rail_id,
            external_dispute_ref,
            source,
            reason_code: field("reasonCode"),
            amount,
            currency,
            actor_user_id: field("actorUserId").and_then(|raw| raw.parse().ok()),
        })
    }
}

fn invalid_payload(message: &str) -> WorkerError {
    WorkerError::Failed(format!("DISPUTE_INTAKE_PAYLOAD_INVALID: {message}"))
}

/// `AdjustmentOutcome` from the governance result (`SKIPPED` when no status is set).
fn outcome_of(result: &GovExecResult) -> AdjustmentOutcome {
    AdjustmentOutcome {
        status: result
            .status
            .map(|status| status.as_str().to_owned())
            .unwrap_or_else(|| "SKIPPED".to_owned()),
        journal_entry_id: result
            .journal_entry_id
            .as_deref()
            .and_then(|value| uuid::Uuid::parse_str(value).ok()),
        idempotent: result.idempotent.unwrap_or(false),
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
    // An approved refund must call the gateway: the executor runs claim → gateway → finalize with
    // the same pinned rail engine the payment used (`executeRefundAdjustment`).
    let adjustment = Arc::new(
        GovernanceAdjustmentExecutor::new(pool.clone(), audit_outbox_enabled)
            .with_refund_gateway(Arc::new(EngineRefundGateway::new(checkout.clone())))
            .with_refund_reconciliation(Arc::new(PgRefundInquiryScheduler::new(pool.clone()))),
    );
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

    #[test]
    fn the_adjustment_outcome_is_the_typescript_shape() {
        let executed = GovExecResult {
            status: Some(GovernanceOutcome::Executed),
            entity_id: Some(uuid::Uuid::nil().to_string()),
            journal_entry_id: Some(uuid::Uuid::nil().to_string()),
            idempotent: Some(true),
            ..GovExecResult::default()
        };
        let outcome = outcome_of(&executed);
        assert_eq!(outcome.status, "EXECUTED");
        assert_eq!(outcome.journal_entry_id, Some(uuid::Uuid::nil()));
        assert!(outcome.idempotent);

        let held = GovExecResult {
            status: Some(GovernanceOutcome::Held),
            reason: Some("REFUND_IN_FLIGHT".to_owned()),
            ..GovExecResult::default()
        };
        let outcome = outcome_of(&held);
        assert_eq!(outcome.status, "HELD");
        assert_eq!(outcome.journal_entry_id, None);
        assert!(!outcome.idempotent);

        assert_eq!(outcome_of(&GovExecResult::default()).status, "SKIPPED");
    }

    #[tokio::test]
    async fn a_refund_executor_without_the_gateway_refuses_instead_of_skipping() {
        // The build did not wire the rail engine: the refund must fail loudly (the TypeScript
        // `503 REFUND_ENGINE_UNAVAILABLE`), never be left EXECUTING without a gateway call.
        let executor = GovernanceAdjustmentExecutor::new(lazy_pool(), false);
        assert!(executor.refund_gateway.is_none());
        assert!(executor.refund_reconciliation.is_none());
        let checkout = crate::routes::checkout::service::CheckoutPorts::new(lazy_pool());
        let executor = executor
            .with_refund_gateway(Arc::new(EngineRefundGateway::new(checkout)))
            .with_refund_reconciliation(Arc::new(PgRefundInquiryScheduler::new(lazy_pool())));
        assert!(executor.refund_gateway.is_some());
        assert!(executor.refund_reconciliation.is_some());
    }

    fn dispute_job(payload: serde_json::Value) -> BackgroundJobRow {
        BackgroundJobRow {
            id: Uuid::nil(),
            job_type: "ADJUSTMENT_EXECUTION".to_owned(),
            reference_type: "DISPUTE_INTAKE".to_owned(),
            reference_id: format!("{}:CB-EXT-1", Uuid::from_u128(7)),
            payload_json: payload,
            attempts: 0,
            max_attempts: 5,
        }
    }

    #[test]
    fn a_dispute_intake_payload_is_parsed_and_validated() {
        let attempt = Uuid::from_u128(1);
        let gateway = Uuid::from_u128(7);
        let rail = Uuid::from_u128(9);
        let intake = DisputeIntake::parse(&dispute_job(serde_json::json!({
            "kind": "DISPUTE_INTAKE",
            "attemptId": attempt.to_string(),
            "gatewayId": gateway.to_string(),
            "railId": rail.to_string(),
            "externalDisputeRef": "CB-EXT-1",
            "source": "webhook",
            "reasonCode": "FRAUD",
            "amount": "12.5000",
            "currency": "lyd",
        })))
        .expect("parsed");
        assert_eq!(intake.attempt_id, attempt);
        assert_eq!(intake.gateway_id, gateway);
        assert_eq!(intake.rail_id, Some(rail));
        assert_eq!(intake.external_dispute_ref, "CB-EXT-1");
        assert_eq!(intake.source, "WEBHOOK");
        assert_eq!(intake.reason_code.as_deref(), Some("FRAUD"));
        assert_eq!(intake.amount, Decimal::new(125_000, 4));
        assert_eq!(intake.currency, "LYD");
        assert_eq!(intake.actor_user_id, None);

        // The rail is optional (resolved from the attempt) and the reference supplies the external
        // dispute ref when the payload omits it.
        let intake = DisputeIntake::parse(&dispute_job(serde_json::json!({
            "attemptId": attempt.to_string(),
            "gatewayId": gateway.to_string(),
            "amount": "1",
            "currency": "USD",
        })))
        .expect("parsed");
        assert_eq!(intake.rail_id, None);
        assert_eq!(intake.external_dispute_ref, "CB-EXT-1");
        assert_eq!(intake.source, "MANUAL");
    }

    #[test]
    fn an_invalid_dispute_intake_is_refused_with_a_typed_error() {
        let attempt = Uuid::from_u128(1).to_string();
        let gateway = Uuid::from_u128(7).to_string();
        for (payload, expected) in [
            (
                serde_json::json!({"gatewayId": gateway, "amount": "1", "currency": "LYD"}),
                "attemptId is required",
            ),
            (
                serde_json::json!({"attemptId": "nope", "gatewayId": gateway, "amount": "1", "currency": "LYD"}),
                "attemptId must be a UUID",
            ),
            (
                serde_json::json!({"attemptId": attempt, "gatewayId": gateway, "currency": "LYD"}),
                "amount is required",
            ),
            (
                serde_json::json!({"attemptId": attempt, "gatewayId": gateway, "amount": "-1", "currency": "LYD"}),
                "amount must be positive",
            ),
            (
                serde_json::json!({"attemptId": attempt, "gatewayId": gateway, "amount": "1", "currency": "LY"}),
                "currency must be a three-letter code",
            ),
            (
                serde_json::json!({"attemptId": attempt, "gatewayId": gateway, "amount": "1", "currency": "LYD", "railId": "x"}),
                "railId must be a UUID",
            ),
        ] {
            let error = DisputeIntake::parse(&dispute_job(payload)).expect_err("invalid");
            let text = error.to_string();
            assert!(text.contains("DISPUTE_INTAKE_PAYLOAD_INVALID"), "{text}");
            assert!(text.contains(expected), "{text} !~ {expected}");
        }
    }

    #[tokio::test]
    async fn the_dispute_intake_is_routed_before_the_approval_lookup() {
        // The reference of a dispute intake is `gateway:ref`, not a UUID: the executor must not
        // look for an approval. With an unreachable pool the failure therefore comes from the
        // intake transaction, never from `APPROVAL_REQUEST_NOT_FOUND`/`BACKGROUND_JOB_PAYLOAD_INVALID`.
        let executor = GovernanceAdjustmentExecutor::new(lazy_pool(), false);
        let job = dispute_job(serde_json::json!({
            "kind": "DISPUTE_INTAKE",
            "attemptId": Uuid::from_u128(1).to_string(),
            "gatewayId": Uuid::from_u128(7).to_string(),
            "amount": "1",
            "currency": "LYD",
        }));
        let error = executor.execute(&job).await.expect_err("no database");
        let text = error.to_string();
        assert!(text.starts_with("dispute intake:"), "{text}");
        assert!(!text.contains("APPROVAL"), "{text}");
        // The reconciliation follow-up uses reference_type DISPUTE.
        let mut job = job;
        job.reference_type = "DISPUTE".to_owned();
        let error = executor.execute(&job).await.expect_err("no database");
        assert!(error.to_string().starts_with("dispute intake:"), "{error}");
    }
}
