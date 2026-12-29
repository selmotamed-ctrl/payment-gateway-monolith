//! Execution of an approved refund: claim, gateway call, finalize.
//!
//! Port of `executeRefundAdjustment` (`core-back/engine/governance/GovernanceExecution.ts:2760-2816`),
//! the three short transactions a refund needs:
//!
//! 1. **claim** — [`claim_refund_adjustment`] verifies every guard, locks the attempt, moves the
//!    adjustment to `EXECUTING` and COMMITs. No lock survives this phase, so the gateway call never
//!    contends with the attempt row.
//! 2. **gateway** — the engine's `refund` operation on the attempt's pinned gateway configuration.
//!    It runs with no transaction open.
//! 3. **finalize** — [`finalize_refund_adjustment`] re-reads the attempt and the adjustment, posts
//!    the refund journal, marks the adjustment `EXECUTED` and writes the audit row in one
//!    transaction. A gateway answer of `UNKNOWN`/`FAILED` does not finalize:
//!    [`mark_refund_pending_reconciliation`] keeps the refund `EXECUTING`, records
//!    `ADJUSTMENT_REFUND_PENDING_RECONCILIATION` and schedules the AUTO-20 `REFUND_INQUIRY` job.
//!
//! # Double-refund safety
//!
//! Only the conditional claim (`UPDATE adjustments ... WHERE state IN ('DRAFT','PENDING_REVIEW',
//! 'APPROVED')`) decides who may call the gateway. A second worker (or a retried job) sees
//! `EXECUTING` and returns the `HELD`/`REFUND_IN_FLIGHT` result **without a gateway call**. The
//! attempt lock makes the refund cap observe every committed sibling refund before the claim, and
//! the finalize journal is keyed by the adjustment id, so even a race between two finalizers can
//! only ever create one journal entry.
//!
//! A failure between the claim and the gateway (a crash, a transport error) leaves the refund
//! `EXECUTING`; the reconciliation inquiry asks the gateway with the same idempotency id
//! (`adjustmentId`) and books or rejects it. It is never automatically retried as a fresh refund.

#![forbid(unsafe_code)]

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pg_flow_engine::ports::ReconciliationScheduler;
use pg_gov_exec::common::{
    ApprovalSubjectLike, AuditContext, ExecutionInput, GovExecError, GovExecResult,
};
use pg_gov_exec::finance::{
    claim_refund_adjustment, finalize_refund_adjustment, mark_refund_pending_reconciliation,
    RefundClaim, RefundClaimOutcome,
};
use pg_workers::runtime::WorkerError;
use rust_decimal::Decimal;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::routes::checkout::service::CheckoutPorts;

/// Everything one refund execution needs, owned so it can cross the phase boundary.
///
/// The TypeScript builds an `ExecutionInput` per phase from the approval, the checker and the
/// platform clock; this is the owned form of the same values.
#[derive(Debug, Clone)]
pub struct RefundExecutionContext {
    pub approval: ApprovalSubjectLike,
    pub checker_user_id: String,
    pub checker_role: String,
    pub audit: AuditContext,
    pub now: DateTime<Utc>,
}

impl RefundExecutionContext {
    /// The adjustment id (`approval.subjectId`).
    #[must_use]
    pub fn adjustment_id(&self) -> Uuid {
        Uuid::parse_str(&self.approval.subject_id).unwrap_or_else(|_| Uuid::nil())
    }

    /// The per-phase `ExecutionInput` (`GovernanceExecution.ts:2763-2768`).
    #[must_use]
    pub fn input(&self) -> ExecutionInput<'_> {
        ExecutionInput {
            approval: &self.approval,
            checker_user_id: &self.checker_user_id,
            checker_role: &self.checker_role,
            notes: None,
            outcome: None,
            audit: self.audit.clone(),
            now: self.now,
        }
    }
}

/// The gateway-side refund (`ctx.engine.refund`, `GovernanceExecution.ts:2774`).
#[async_trait]
pub trait RefundGateway: Send + Sync {
    async fn refund(
        &self,
        attempt_id: &str,
        amount: Decimal,
        adjustment_id: &str,
    ) -> Result<RefundGatewayOutcome, WorkerError>;
}

/// What the gateway answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefundGatewayOutcome {
    /// `REFUNDED`, `PARTIALLY_REFUNDED`, `UNKNOWN`, `FAILED`, ...
    pub status: String,
    /// The ownership mode the ledger scenario is chosen from (`gatewayResult.attempt.ownershipMode`).
    pub ownership_mode: Option<String>,
}

/// The three governance phases, behind a seam so the state machine is testable without a database.
#[async_trait]
pub trait RefundLedgerPhases: Send + Sync {
    async fn claim(
        &self,
        context: &RefundExecutionContext,
    ) -> Result<RefundClaimOutcome, WorkerError>;

    async fn pending(
        &self,
        context: &RefundExecutionContext,
        attempt_id: Uuid,
        amount: Decimal,
        gateway_status: &str,
    ) -> Result<GovExecResult, WorkerError>;

    async fn finalize(
        &self,
        context: &RefundExecutionContext,
        claim: &RefundClaim,
        gateway_status: &str,
        ownership_mode: Option<&str>,
    ) -> Result<GovExecResult, WorkerError>;
}

/// `executeRefundAdjustment`: claim → gateway → finalize (or pending reconciliation).
pub async fn execute_approved_refund(
    context: &RefundExecutionContext,
    phases: &dyn RefundLedgerPhases,
    gateway: &dyn RefundGateway,
) -> Result<GovExecResult, WorkerError> {
    let claim = match phases.claim(context).await? {
        RefundClaimOutcome::Skipped(result) => return Ok(*result),
        RefundClaimOutcome::InFlight(result) => return Ok(*result),
        RefundClaimOutcome::Claimed(claim) => *claim,
    };
    // Phase 2: no transaction is open here, so the gateway's own attempt write never blocks on the
    // claim's row lock. The adjustment id is the idempotency id every rail receives.
    let attempt_id = claim.attempt.id.to_string();
    let adjustment_id = claim.adjustment_id.to_string();
    let gateway_outcome = match gateway
        .refund(&attempt_id, claim.amount, &adjustment_id)
        .await
    {
        Ok(outcome) => outcome,
        Err(error) => {
            // The provider request may already have executed before the transport/runtime error.
            // Transition immediately to pending reconciliation & schedule REFUND_INQUIRY rather
            // than returning Err while the adjustment sits in EXECUTING with no inquiry job.
            let _ = phases
                .pending(
                    context,
                    claim.attempt.id,
                    claim.amount,
                    &format!("PROVIDER_ERROR: {error}"),
                )
                .await;
            return Err(error);
        }
    };
    let status = gateway_outcome.status.trim().to_ascii_uppercase();
    if status == "UNKNOWN" || status == "FAILED" {
        // The gateway may or may not have moved the money: never book a refund it did not confirm.
        return phases
            .pending(context, claim.attempt.id, claim.amount, &status)
            .await;
    }
    // Phase 3: SUCCEEDED / REFUNDED / PARTIALLY_REFUNDED books the ordinary refund journal.
    // If local finalization fails AFTER the provider confirmed the refund, immediately park the
    // adjustment in pending reconciliation / REFUND_INQUIRY so the retry does not silently treat
    // `EXECUTING` as an `InFlight` no-op and reset the approval back to `PENDING_REVIEW`.
    let ownership_mode = gateway_outcome.ownership_mode;
    match phases
        .finalize(context, &claim, &status, ownership_mode.as_deref())
        .await
    {
        Ok(result) => Ok(result),
        Err(error) => {
            let _ = phases
                .pending(
                    context,
                    claim.attempt.id,
                    claim.amount,
                    &format!("FINALIZE_FAILED_AFTER_{status}: {error}"),
                )
                .await;
            Err(error)
        }
    }
}

/// The SQL implementation of the three phases (`runIsolatedTransaction` + the finance entry points).
pub struct SqlRefundPhases {
    pool: PgPool,
    /// The AUTO-20 scheduler (`ctx.reconciliationScheduler`). Without it the marker falls back to
    /// `payment_attempts.next_check_at`, exactly like the TypeScript.
    reconciliation: Option<Arc<dyn ReconciliationScheduler>>,
}

impl SqlRefundPhases {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            reconciliation: None,
        }
    }

    /// Installs the process `RefundInquiryScheduler`
    /// ([`crate::worker_ports::refund_scheduler::PgRefundInquiryScheduler`]).
    #[must_use]
    pub fn with_reconciliation(mut self, scheduler: Arc<dyn ReconciliationScheduler>) -> Self {
        self.reconciliation = Some(scheduler);
        self
    }
}

#[async_trait]
impl RefundLedgerPhases for SqlRefundPhases {
    async fn claim(
        &self,
        context: &RefundExecutionContext,
    ) -> Result<RefundClaimOutcome, WorkerError> {
        let input = context.input();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let outcome = claim_refund_adjustment(&mut tx, &input, None)
            .await
            .map_err(gov_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(outcome)
    }

    async fn pending(
        &self,
        context: &RefundExecutionContext,
        attempt_id: Uuid,
        amount: Decimal,
        gateway_status: &str,
    ) -> Result<GovExecResult, WorkerError> {
        let input = context.input();
        let adjustment_id = context.adjustment_id();
        // The TypeScript schedules the inquiry only when a scheduler exists; otherwise the marker
        // polls the attempt with `next_check_at` (`GovernanceExecution.ts:2785-2808`).
        let scheduled = self.reconciliation.is_some();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let outcome = mark_refund_pending_reconciliation(
            &mut tx,
            &input,
            adjustment_id,
            attempt_id,
            amount,
            gateway_status,
            Some(context.approval.id),
            scheduled,
        )
        .await
        .map_err(gov_error)?;
        tx.commit().await.map_err(db_error)?;
        if let Some(scheduler) = &self.reconciliation {
            let attempt_id = attempt_id.to_string();
            let adjustment_id = adjustment_id.to_string();
            scheduler.schedule(attempt_id.as_str(), Some(adjustment_id.as_str()));
        }
        Ok(outcome)
    }

    async fn finalize(
        &self,
        context: &RefundExecutionContext,
        claim: &RefundClaim,
        gateway_status: &str,
        ownership_mode: Option<&str>,
    ) -> Result<GovExecResult, WorkerError> {
        let input = context.input();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let result = finalize_phase(&mut tx, &input, claim, gateway_status, ownership_mode).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(result)
    }
}

/// The phase-3 entry point, bound to one line (the five-argument call is wider than the call budget
/// rustfmt keeps on one line inside the transaction method above).
async fn finalize_phase(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    claim: &RefundClaim,
    gateway_status: &str,
    ownership_mode: Option<&str>,
) -> Result<GovExecResult, WorkerError> {
    finalize_refund_adjustment(connection, input, claim, gateway_status, ownership_mode)
        .await
        .map_err(gov_error)
}

/// The dispatcher guards `execute_approval_subject` applies before it hands a subject to a handler
/// (`GovernanceExecution.ts:4154-4210`), repeated here because the refund claim and finalize run in
/// their own transactions instead of through that dispatcher.
pub fn assert_refund_execution_guards(
    maker_user_id: &str,
    checker_user_id: &str,
    checker_role: &str,
    checker_email: Option<&str>,
) -> Result<(), GovExecError> {
    if checker_user_id.is_empty() {
        return Err(GovExecError::new(
            400,
            "APPROVAL_CHECKER_MISSING",
            "A checker is required before execution",
        ));
    }
    if checker_user_id == pg_gov_exec::common::SYSTEM_AUTOMATION_ID
        || checker_email == Some(pg_gov_exec::common::SYSTEM_AUTOMATION_EMAIL)
    {
        return Err(GovExecError::new(
            403,
            "AUTOMATION_CANNOT_ACT_AS_CHECKER",
            "System automation can never act as a checker",
        ));
    }
    if maker_user_id == checker_user_id {
        return Err(GovExecError::new(
            409,
            "APPROVAL_MAKER_EQUALS_CHECKER",
            "The maker and the checker must be different users",
        ));
    }
    pg_gov_exec::assert_domain_checker("ADJUSTMENT", checker_role)
}

/// `ctx.engine.refund` over the process checkout ports: the same pinned gateway stack the payment
/// used (`CheckoutPorts::engine` binds the attempt's gateway version and credential set).
pub struct EngineRefundGateway {
    checkout: Arc<CheckoutPorts>,
}

impl EngineRefundGateway {
    #[must_use]
    pub fn new(checkout: Arc<CheckoutPorts>) -> Self {
        Self { checkout }
    }
}

#[async_trait]
impl RefundGateway for EngineRefundGateway {
    async fn refund(
        &self,
        attempt_id: &str,
        amount: Decimal,
        adjustment_id: &str,
    ) -> Result<RefundGatewayOutcome, WorkerError> {
        let fail =
            |error: pg_http::ApiError| WorkerError::Failed(format!("refund execution: {error}"));
        let attempt = self.checkout.load_attempt(attempt_id).await.map_err(fail)?;
        let Some(attempt) = attempt else {
            return Err(WorkerError::Failed(
                "PAYMENT_ATTEMPT_NOT_FOUND: the refunded payment attempt does not exist".to_owned(),
            ));
        };
        let engine = self.checkout.engine(&attempt).await.map_err(fail)?;
        let result = engine
            .refund(attempt_id, amount, adjustment_id)
            .await
            .map_err(engine_error)?;
        Ok(RefundGatewayOutcome {
            status: result.status.as_str().to_owned(),
            ownership_mode: Some(result.attempt.ownership_mode.as_str().to_owned()),
        })
    }
}

/// The engine refusal (amount guards, a transport failure after the gateway call) as a job error.
/// The adjustment stays `EXECUTING`; the retry sees it and stops, and AUTO-20 resolves it.
fn engine_error(error: pg_flow_engine::EngineError) -> WorkerError {
    WorkerError::Failed(format!(
        "refund execution: {}: {}",
        error.code, error.message
    ))
}

fn db_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("refund execution: {error}"))
}

fn gov_error(error: GovExecError) -> WorkerError {
    WorkerError::Failed(format!("{}: {}", error.code, error.message))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use pg_gov_exec::common::GovernanceOutcome;
    use pg_gov_exec::support::AttemptSnapshot;

    fn dec(raw: &str) -> Decimal {
        use std::str::FromStr;
        Decimal::from_str(raw).expect("test decimal")
    }

    fn attempt() -> AttemptSnapshot {
        AttemptSnapshot {
            id: Uuid::parse_str("0190a5c4-0000-7000-8000-000000000001").expect("attempt"),
            status: "SUCCEEDED".to_owned(),
            substatus: None,
            merchant_id: Uuid::parse_str("0190a5c4-0000-7000-8000-000000000002").expect("merchant"),
            link_id: Uuid::parse_str("0190a5c4-0000-7000-8000-000000000003").expect("link"),
            currency: "LYD".to_owned(),
            total_charged_amount: dec("100.0000"),
            requested_amount: dec("100.0000"),
            platform_commission_amount: dec("3.0000"),
            net_merchant_amount: dec("97.0000"),
            surcharge_amount: Decimal::ZERO,
            gateway_fee_amount: None,
            settled_amount: Some(dec("100.0000")),
            fee_bearer: "MERCHANT_ABSORBS".to_owned(),
            settlement_target: "PLATFORM_CLEARING".to_owned(),
            credential_set_id: Uuid::parse_str("0190a5c4-0000-7000-8000-000000000004")
                .expect("credential set"),
            env: "LIVE".to_owned(),
            rail_id: Uuid::parse_str("0190a5c4-0000-7000-8000-000000000005").expect("rail"),
            route_id: Uuid::parse_str("0190a5c4-0000-7000-8000-000000000006").expect("route"),
            wallet_gl_account_id: None,
            ledger_entry_id: None,
            gateway_id: None,
            gateway_kind: None,
            route_cost_model: None,
            terminal_at: None,
        }
    }

    fn claim() -> RefundClaim {
        RefundClaim {
            adjustment_id: Uuid::parse_str("0190a5c4-0000-7000-8000-0000000000aa")
                .expect("adjustment"),
            attempt: attempt(),
            amount: dec("30.0000"),
            merchant_id: Uuid::parse_str("0190a5c4-0000-7000-8000-000000000002").expect("merchant"),
        }
    }

    fn context(adjustment_id: Uuid) -> RefundExecutionContext {
        RefundExecutionContext {
            approval: ApprovalSubjectLike {
                id: Uuid::parse_str("0190a5c4-0000-7000-8000-0000000000bb").expect("approval"),
                subject_type: "ADJUSTMENT".to_owned(),
                subject_id: adjustment_id.to_string(),
                maker_user_id: "0190a5c4-0000-7000-8000-0000000000cc".to_owned(),
                payload_diff_json: serde_json::Value::Null,
            },
            checker_user_id: "0190a5c4-0000-7000-8000-0000000000dd".to_owned(),
            checker_role: "FINANCE".to_owned(),
            audit: AuditContext::default(),
            now: Utc::now(),
        }
    }

    /// A phase fake that records the order and answers like the SQL implementation.
    struct FakePhases {
        claim_outcome: Mutex<Option<RefundClaimOutcome>>,
        calls: Mutex<Vec<String>>,
    }

    impl FakePhases {
        fn new(claim_outcome: RefundClaimOutcome) -> Self {
            Self {
                claim_outcome: Mutex::new(Some(claim_outcome)),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls").clone()
        }
    }

    fn held(reason: &str) -> GovExecResult {
        GovExecResult {
            status: Some(GovernanceOutcome::Held),
            reason: Some(reason.to_owned()),
            ..GovExecResult::default()
        }
    }

    fn claimed(claim: &RefundClaim) -> RefundClaimOutcome {
        RefundClaimOutcome::Claimed(Box::new(claim.clone()))
    }

    fn in_flight() -> RefundClaimOutcome {
        RefundClaimOutcome::InFlight(Box::new(held("REFUND_IN_FLIGHT")))
    }

    fn already_executed() -> RefundClaimOutcome {
        RefundClaimOutcome::Skipped(Box::new(GovExecResult::skipped(
            "ADJUSTMENT_ALREADY_EXECUTED",
        )))
    }

    #[async_trait]
    impl RefundLedgerPhases for FakePhases {
        async fn claim(
            &self,
            _context: &RefundExecutionContext,
        ) -> Result<RefundClaimOutcome, WorkerError> {
            self.calls.lock().expect("calls").push("claim".to_owned());
            Ok(self
                .claim_outcome
                .lock()
                .expect("claim")
                .take()
                .expect("one claim"))
        }

        async fn pending(
            &self,
            _context: &RefundExecutionContext,
            _attempt_id: Uuid,
            _amount: Decimal,
            gateway_status: &str,
        ) -> Result<GovExecResult, WorkerError> {
            self.calls.lock().expect("calls").push(format!(
                "pending:{}",
                if gateway_status == "FAILED" {
                    "FAILED"
                } else {
                    "UNKNOWN"
                }
            ));
            Ok(held(if gateway_status == "FAILED" {
                "REFUND_GATEWAY_FAILED"
            } else {
                "REFUND_GATEWAY_UNKNOWN"
            }))
        }

        async fn finalize(
            &self,
            _context: &RefundExecutionContext,
            claim: &RefundClaim,
            gateway_status: &str,
            ownership_mode: Option<&str>,
        ) -> Result<GovExecResult, WorkerError> {
            self.calls.lock().expect("calls").push(format!(
                "finalize:{}:{}:{}",
                claim.adjustment_id,
                ownership_mode.unwrap_or(""),
                gateway_status
            ));
            Ok(GovExecResult::executed(claim.adjustment_id.to_string()))
        }
    }

    /// A gateway fake: records the call and answers with a canned status.
    struct FakeGateway {
        status: &'static str,
        calls: Mutex<Vec<(String, Decimal, String)>>,
    }

    impl FakeGateway {
        fn new(status: &'static str) -> Self {
            Self {
                status,
                calls: Mutex::new(Vec::new()),
            }
        }

        fn calls(&self) -> Vec<(String, Decimal, String)> {
            self.calls.lock().expect("calls").clone()
        }
    }

    #[async_trait]
    impl RefundGateway for FakeGateway {
        async fn refund(
            &self,
            attempt_id: &str,
            amount: Decimal,
            adjustment_id: &str,
        ) -> Result<RefundGatewayOutcome, WorkerError> {
            self.calls.lock().expect("calls").push((
                attempt_id.to_owned(),
                amount,
                adjustment_id.to_owned(),
            ));
            Ok(RefundGatewayOutcome {
                status: self.status.to_owned(),
                ownership_mode: Some("PLATFORM_CLEARING".to_owned()),
            })
        }
    }

    /// A scheduler fake: records the AUTO-20 schedule calls.
    #[derive(Default)]
    struct FakeScheduler {
        calls: Mutex<Vec<(String, Option<String>)>>,
    }

    impl FakeScheduler {
        fn calls(&self) -> Vec<(String, Option<String>)> {
            self.calls.lock().expect("calls").clone()
        }
    }

    impl ReconciliationScheduler for FakeScheduler {
        fn schedule(&self, attempt_id: &str, adjustment_id: Option<&str>) {
            self.calls
                .lock()
                .expect("calls")
                .push((attempt_id.to_owned(), adjustment_id.map(str::to_owned)));
        }
    }

    #[tokio::test]
    async fn a_confirmed_refund_runs_claim_gateway_finalize_in_that_order() {
        let claim = claim();
        let phases = FakePhases::new(claimed(&claim));
        let gateway = FakeGateway::new("refunded");
        let context = context(claim.adjustment_id);

        let result = execute_approved_refund(&context, &phases, &gateway)
            .await
            .expect("execute");

        assert_eq!(result.status, Some(GovernanceOutcome::Executed));
        let calls = phases.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0], "claim");
        let expected = format!(
            "finalize:{}:PLATFORM_CLEARING:REFUNDED",
            claim.adjustment_id
        );
        assert_eq!(calls[1], expected);
        // The gateway receives the attempt, the approved amount and the adjustment as the
        // idempotency id, once.
        let gateway_calls = gateway.calls();
        assert_eq!(gateway_calls.len(), 1);
        assert_eq!(gateway_calls[0].0, claim.attempt.id.to_string());
        assert_eq!(gateway_calls[0].1, dec("30.0000"));
        assert_eq!(gateway_calls[0].2, claim.adjustment_id.to_string());
    }

    #[tokio::test]
    async fn a_duplicate_claim_never_calls_the_gateway() {
        let claim = claim();
        let phases = FakePhases::new(in_flight());
        let gateway = FakeGateway::new("REFUNDED");
        let context = context(claim.adjustment_id);

        let result = execute_approved_refund(&context, &phases, &gateway)
            .await
            .expect("execute");

        assert_eq!(result.status, Some(GovernanceOutcome::Held));
        assert_eq!(result.reason.as_deref(), Some("REFUND_IN_FLIGHT"));
        assert!(
            gateway.calls().is_empty(),
            "a duplicate claim must not refund"
        );
        assert_eq!(phases.calls().len(), 1);
    }

    #[tokio::test]
    async fn an_already_executed_refund_is_a_skip_without_a_gateway_call() {
        let claim = claim();
        let phases = FakePhases::new(already_executed());
        let gateway = FakeGateway::new("REFUNDED");

        let result = execute_approved_refund(&context(claim.adjustment_id), &phases, &gateway)
            .await
            .expect("execute");

        assert_eq!(result.status, Some(GovernanceOutcome::Skipped));
        assert!(gateway.calls().is_empty());
        assert_eq!(phases.calls().len(), 1);
    }

    #[tokio::test]
    async fn an_unknown_gateway_answer_keeps_the_refund_open_and_schedules_reconciliation() {
        let claim = claim();
        let phases = FakePhases::new(claimed(&claim));
        let gateway = FakeGateway::new("unknown");
        let context = context(claim.adjustment_id);

        let result = execute_approved_refund(&context, &phases, &gateway)
            .await
            .expect("execute");

        assert_eq!(result.status, Some(GovernanceOutcome::Held));
        assert_eq!(result.reason.as_deref(), Some("REFUND_GATEWAY_UNKNOWN"));
        let calls = phases.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1], "pending:UNKNOWN");
        assert_eq!(gateway.calls().len(), 1);
    }

    #[tokio::test]
    async fn a_failed_gateway_answer_is_pending_reconciliation_not_a_posting() {
        let claim = claim();
        let phases = FakePhases::new(claimed(&claim));
        let gateway = FakeGateway::new("FAILED");

        let result = execute_approved_refund(&context(claim.adjustment_id), &phases, &gateway)
            .await
            .expect("execute");

        assert_eq!(result.reason.as_deref(), Some("REFUND_GATEWAY_FAILED"));
        let calls = phases.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1], "pending:FAILED");
    }

    #[tokio::test]
    async fn a_gateway_transport_error_stops_after_the_claim() {
        struct BrokenGateway;
        #[async_trait]
        impl RefundGateway for BrokenGateway {
            async fn refund(
                &self,
                _attempt_id: &str,
                _amount: Decimal,
                _adjustment_id: &str,
            ) -> Result<RefundGatewayOutcome, WorkerError> {
                Err(WorkerError::Failed(
                    "refund execution: GATEWAY_TIMEOUT".to_owned(),
                ))
            }
        }
        let claim = claim();
        let phases = FakePhases::new(claimed(&claim));

        let error = execute_approved_refund(&context(claim.adjustment_id), &phases, &BrokenGateway)
            .await
            .expect_err("a thrown gateway error propagates to the job retry");
        assert!(error.to_string().contains("GATEWAY_TIMEOUT"));
        // Marks the operation pending (`REFUND_INQUIRY`) after a gateway transport error so a
        // retry cannot skip inquiry or reset approval state.
        assert_eq!(phases.calls().len(), 2);
    }

    #[test]
    fn the_executor_guards_match_the_dispatcher() {
        let maker = "0190a5c4-0000-7000-8000-000000000001";
        let checker = "0190a5c4-0000-7000-8000-000000000002";
        assert!(assert_refund_execution_guards(maker, checker, "FINANCE", None).is_ok());
        assert_eq!(
            assert_refund_execution_guards(maker, maker, "FINANCE", None)
                .expect_err("maker equals checker")
                .code,
            "APPROVAL_MAKER_EQUALS_CHECKER"
        );
        assert_eq!(
            assert_refund_execution_guards(maker, "", "FINANCE", None)
                .expect_err("no checker")
                .code,
            "APPROVAL_CHECKER_MISSING"
        );
        assert_eq!(
            assert_refund_execution_guards(
                maker,
                pg_gov_exec::common::SYSTEM_AUTOMATION_ID,
                "FINANCE",
                None
            )
            .expect_err("system id")
            .code,
            "AUTOMATION_CANNOT_ACT_AS_CHECKER"
        );
        assert_eq!(
            assert_refund_execution_guards(
                maker,
                checker,
                "FINANCE",
                Some(pg_gov_exec::common::SYSTEM_AUTOMATION_EMAIL)
            )
            .expect_err("system email")
            .code,
            "AUTOMATION_CANNOT_ACT_AS_CHECKER"
        );
        assert_eq!(
            assert_refund_execution_guards(maker, checker, "OPERATOR", None)
                .expect_err("wrong domain role")
                .code,
            "DOMAIN_CHECKER_REQUIRED"
        );
    }

    #[test]
    fn the_context_reads_the_adjustment_from_the_subject_id() {
        let claim = claim();
        let context = context(claim.adjustment_id);
        assert_eq!(context.adjustment_id(), claim.adjustment_id);
        let input = context.input();
        assert_eq!(input.approval.subject_id, claim.adjustment_id.to_string());
        assert_eq!(input.checker_role, "FINANCE");
        assert_eq!(input.now, context.now);
    }

    /// Exercise the SQL phases against the real schema: one claim wins, the duplicate is
    /// `REFUND_IN_FLIGHT`, and an `UNKNOWN` answer leaves the refund `EXECUTING` with the audit
    /// marker and the AUTO-20 scheduler called once.
    ///
    /// Skips cleanly without PostgreSQL. The fixture is removed even when an assertion fails.
    #[tokio::test]
    async fn the_sql_phases_claim_once_and_mark_an_unknown_refund_pending() {
        let pool = crate::routes::admin_commerce::test_support::pool_or_skip().await;
        let Some(pool) = pool else {
            return;
        };
        let mut fixture =
            crate::routes::admin_commerce::test_support::Fixture::new("refund-execution");
        if let Err(error) = fixture.populate(&pool).await {
            eprintln!("SKIP: refund-execution fixture: {error}");
            return;
        }
        let result = sql_phases_assertions(&pool, &fixture).await;
        // Always clean up, even after a failed assertion.
        let cleanup = fixture.cleanup(&pool).await;
        assert!(result.is_ok(), "refund execution: {:?}", result.err());
        assert!(cleanup.is_ok(), "refund execution cleanup: {cleanup:?}");
    }

    async fn sql_phases_assertions(
        pool: &PgPool,
        fixture: &crate::routes::admin_commerce::test_support::Fixture,
    ) -> Result<(), String> {
        let treasury = Uuid::now_v7();
        let adjustment = Uuid::now_v7();
        sqlx::query(
            "UPDATE rails SET capabilities = '{\"refund\": true, \"partial_refund\": true}'::jsonb
              WHERE id = $1::uuid",
        )
        .bind(fixture.rail)
        .execute(pool)
        .await
        .map_err(|error| format!("rail capabilities: {error}"))?;
        sqlx::query(
            "UPDATE payment_attempts
                SET status = 'SUCCEEDED', settled_amount = 150.7500,
                    total_charged_amount = 150.7500, platform_commission_amount = 0,
                    terminal_at = now(), next_check_at = NULL
              WHERE id = $1::uuid",
        )
        .bind(fixture.attempt)
        .execute(pool)
        .await
        .map_err(|error| format!("attempt: {error}"))?;
        sqlx::query(
            "INSERT INTO gl_accounts (id, updated_at, account_type, currency, shard_count)
             VALUES ($1::uuid, now(), 'TREASURY', 'LYD', 1)
             ON CONFLICT (account_type, currency)
             WHERE owner_id IS NULL AND gateway_id IS NULL AND credential_set_id IS NULL AND env IS NULL
             DO NOTHING",
        )
        .bind(treasury)
        .execute(pool)
        .await
        .map_err(|error| format!("treasury account: {error}"))?;
        let treasury: Uuid = sqlx::query_scalar(
            "SELECT id FROM gl_accounts
              WHERE account_type = 'TREASURY' AND currency = 'LYD'
                AND owner_id IS NULL AND gateway_id IS NULL AND credential_set_id IS NULL AND env IS NULL",
        )
        .fetch_one(pool)
        .await
        .map_err(|error| format!("treasury lookup: {error}"))?;
        sqlx::query(
            "INSERT INTO adjustments (id, created_at, updated_at, type, target_gl_account_id,
                                      source_attempt_id, amount, reverse_commission, reason, state,
                                      drafted_by_system)
             VALUES ($1::uuid, now(), now(), 'REFUND', $2::uuid, $3::uuid, 30.0000, false,
                     'refund execution test', 'APPROVED', false)",
        )
        .bind(adjustment)
        .bind(treasury)
        .bind(fixture.attempt)
        .execute(pool)
        .await
        .map_err(|error| format!("adjustment: {error}"))?;

        // The fixture creates one WALLET approval; use its id so the audit FK is valid.
        let approval_id: Uuid = sqlx::query_scalar(
            "SELECT id FROM approval_requests WHERE subject_type = 'WALLET' AND subject_id = $1 LIMIT 1",
        )
        .bind(fixture.wallet.to_string())
        .fetch_one(pool)
        .await
        .map_err(|error| format!("approval fixture: {error}"))?;
        let context = RefundExecutionContext {
            approval: ApprovalSubjectLike {
                id: approval_id,
                subject_type: "ADJUSTMENT".to_owned(),
                subject_id: adjustment.to_string(),
                maker_user_id: Uuid::now_v7().to_string(),
                payload_diff_json: serde_json::Value::Null,
            },
            checker_user_id: fixture.user.to_string(),
            checker_role: "FINANCE".to_owned(),
            audit: AuditContext::default(),
            now: Utc::now(),
        };
        let scheduler = Arc::new(FakeScheduler::default());
        let phases = SqlRefundPhases::new(pool.clone()).with_reconciliation(scheduler.clone());
        let first = phases
            .claim(&context)
            .await
            .map_err(|error| format!("first claim: {error}"))?;
        assert!(
            matches!(first, RefundClaimOutcome::Claimed(_)),
            "the first claim must win the adjustment"
        );
        let state: String =
            sqlx::query_scalar("SELECT state::text FROM adjustments WHERE id = $1::uuid")
                .bind(adjustment)
                .fetch_one(pool)
                .await
                .map_err(|error| format!("adjustment state: {error}"))?;
        assert_eq!(state, "EXECUTING");

        // A second worker sees EXECUTING and stops before any gateway call.
        let duplicate = phases
            .claim(&context)
            .await
            .map_err(|error| format!("duplicate claim: {error}"))?;
        match duplicate {
            RefundClaimOutcome::InFlight(result) => {
                assert_eq!(result.reason.as_deref(), Some("REFUND_IN_FLIGHT"));
            }
            _ => return Err("a duplicate claim must be REFUND_IN_FLIGHT".to_owned()),
        }

        let pending = phases
            .pending(&context, fixture.attempt, dec("30.0000"), "UNKNOWN")
            .await
            .map_err(|error| format!("pending: {error}"))?;
        assert_eq!(pending.status, Some(GovernanceOutcome::Held));
        assert_eq!(pending.reason.as_deref(), Some("REFUND_GATEWAY_UNKNOWN"));

        let state: String =
            sqlx::query_scalar("SELECT state::text FROM adjustments WHERE id = $1::uuid")
                .bind(adjustment)
                .fetch_one(pool)
                .await
                .map_err(|error| format!("adjustment state: {error}"))?;
        assert_eq!(state, "EXECUTING", "an UNKNOWN refund is never booked");

        let audits: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_log
              WHERE action = 'ADJUSTMENT_REFUND_PENDING_RECONCILIATION' AND entity_id = $1",
        )
        .bind(adjustment.to_string())
        .fetch_one(pool)
        .await
        .map_err(|error| format!("audit: {error}"))?;
        assert!(audits >= 1, "the pending marker is audited");

        // The AUTO-20 scheduler receives the inquiry request once the marker committed.
        let calls = scheduler.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, fixture.attempt.to_string());
        assert_eq!(calls[0].1, Some(adjustment.to_string()));
        let next_check: Option<chrono::NaiveDateTime> =
            sqlx::query_scalar("SELECT next_check_at FROM payment_attempts WHERE id = $1::uuid")
                .bind(fixture.attempt)
                .fetch_one(pool)
                .await
                .map_err(|error| format!("next_check_at: {error}"))?;
        assert!(
            next_check.is_none(),
            "a scheduled inquiry does not need the monitor's next_check_at"
        );

        // Cleanup of the extra rows the fixture does not own. The pending audit row keeps an FK to
        // the fixture approval, so remove it through the audit-retention maintenance GUC first.
        if let Ok(mut tx) = pool.begin().await {
            // The append-only audit trigger permits DELETE only as `pgw_retention`; the test
            // database owner may switch to that NOLOGIN role for the cleanup.
            let _ = sqlx::query("SET LOCAL ROLE pgw_retention")
                .execute(&mut *tx)
                .await;
            let _ = sqlx::query("DELETE FROM audit_log WHERE approval_request_id = $1::uuid")
                .bind(approval_id)
                .execute(&mut *tx)
                .await;
            let _ = tx.commit().await;
        }
        let _ = sqlx::query("DELETE FROM adjustments WHERE id = $1::uuid")
            .bind(adjustment)
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM gl_account_shards WHERE gl_account_id = $1::uuid")
            .bind(treasury)
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM gl_accounts WHERE id = $1::uuid")
            .bind(treasury)
            .execute(pool)
            .await;
        Ok(())
    }
}
