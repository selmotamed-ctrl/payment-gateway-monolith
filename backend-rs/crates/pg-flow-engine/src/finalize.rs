//! The single-transaction finalize seam.
//!
//! The TypeScript engine runs the whole finalize decision inside one transaction
//! (`DynamicRailEngine.ts` `transactionRunner(finalize)`):
//!
//! 1. `claimFinalize` (`substatus = 'FINALIZING'`);
//! 2. `commitSlot` (the counters, or the SUSPENSE journal + refund draft + P1 case);
//! 3. the confirmation posting (`postPaymentConfirmation`, or `postScenario` for the AML escrow);
//! 4. the `SUCCEEDED` (or `SUSPENSE_SETTLEMENT`) status write.
//!
//! This module owns that sequence exactly once, over [`FinalizeUnit`] — a tiny write-set a caller
//! can back with the connection of its own transaction. The production implementation is
//! [`crate::adapters::finalize::PgFinalizeTransaction`], which joins the caller's
//! `&mut PgConnection`; [`crate::adapters::finalize::PgFinalizeUnit`] wraps it in one
//! `pool.begin()` … `commit()` for a caller that does not own a transaction yet.
//!
//! Everything **after** the transaction is the engine's (`RailEngine::after_finalize`): publishing
//! `attempt.transitioned`, sealing `trustedSuccessObserved` into the context, the P2 late-success
//! case and the reporting evaluation. The TypeScript runs exactly those steps after
//! `runner(finalize)` returns as well, so no HTTP call or Vault write ever runs while the finalize
//! row locks are held.
//!
//! The helper never begins, commits or rolls back a transaction. A `Err` return means the caller
//! must roll back (which is what releases the `FINALIZING` claim).

#![forbid(unsafe_code)]

use async_trait::async_trait;
use pg_domain_flow::{finalize_guard, FinalizeGuard, PaymentStatus};
use rust_decimal::Decimal;
use serde_json::Value;

use crate::engine::{AML_HOLD_SUBSTATUS, AML_VOID_SUBSTATUS, SUSPENSE_SETTLEMENT_SUBSTATUS};
use crate::error::{codes, EngineError};
use crate::ports::{
    confirmation_scenario, Attempt, AttemptPatch, ConfirmationPosting, OwnershipMode, PostedEntry,
    ScenarioPosting, SlotCommit, SlotOutcome, StoreError,
};

/// The write-set of one finalize, evaluated on the caller's transaction.
///
/// The methods are `&mut self` because the production implementation re-borrows one
/// `&mut PgConnection` for every statement: every call must run on the same connection, in order.
#[async_trait]
pub trait FinalizeUnit: Send {
    async fn load_attempt(&mut self, attempt_id: &str) -> Result<Option<Attempt>, StoreError>;

    /// `claimFinalize`: the single-writer claim (one caller may move the row to `FINALIZING`).
    async fn claim_finalize(
        &mut self,
        attempt_id: &str,
        expected_status: PaymentStatus,
    ) -> Result<bool, StoreError>;

    /// `commitSlot`: the counter advance, or the SUSPENSE journal/draft/case.
    async fn commit_slot(&mut self, attempt: &Attempt) -> Result<SlotCommit, StoreError>;

    async fn update_attempt(
        &mut self,
        attempt_id: &str,
        patch: AttemptPatch,
    ) -> Result<Attempt, StoreError>;

    async fn update_attempt_in_place(
        &mut self,
        attempt: &mut Attempt,
        patch: AttemptPatch,
    ) -> Result<(), StoreError> {
        *attempt = self.update_attempt(&attempt.id, patch).await?;
        Ok(())
    }

    /// `postPaymentConfirmation`. `Ok(None)` is the TS `null`: a merchant-direct confirmation with
    /// a zero commission has no journal to post and the attempt still settles.
    async fn post_confirmation(
        &mut self,
        posting: ConfirmationPosting,
    ) -> Result<Option<PostedEntry>, EngineError>;

    /// `postScenario` (the AML-held escrow; the SUSPENSE posting is written by `commitSlot`).
    async fn post_scenario(&mut self, posting: ScenarioPosting)
        -> Result<PostedEntry, EngineError>;

    /// False when the process has no ledger poster: the escrow is then unsupported rather than
    /// silently skipped.
    fn has_ledger(&self) -> bool;
}

/// What one finalize did, so the caller can run the post-transaction steps.
#[derive(Debug, Clone, PartialEq)]
pub struct FinalizeOutcome {
    pub commit: SlotCommit,
    /// The status row after the finalize (the last write of the transaction).
    pub attempt: Attempt,
    /// The status the flow observed before the claim (`FAILED`/`EXPIRED` = a late success).
    pub previous_status: PaymentStatus,
    /// True when the attempt was already settled and nothing was written.
    pub idempotent: bool,
}

/// The finalize decision, on the caller's transaction (see the module documentation for the order).
pub async fn finalize_success_with<U: FinalizeUnit + ?Sized>(
    unit: &mut U,
    attempt_id: &str,
) -> Result<FinalizeOutcome, EngineError> {
    finalize_success_with_patch(unit, attempt_id, None).await
}

/// Same as [`finalize_success_with`], optionally merging a deferred phase-output patch (context
/// ciphertext, public outputs, provider/network references, settled amount) into the single
/// terminal/escrow `UPDATE payment_attempts` inside this transaction.
pub async fn finalize_success_with_patch<U: FinalizeUnit + ?Sized>(
    unit: &mut U,
    attempt_id: &str,
    phase_patch: Option<AttemptPatch>,
) -> Result<FinalizeOutcome, EngineError> {
    let mut fresh = unit
        .load_attempt(attempt_id)
        .await?
        .ok_or_else(|| EngineError::attempt_not_found(attempt_id))?;
    match finalize_guard(fresh.status) {
        FinalizeGuard::Idempotent => {
            return Ok(FinalizeOutcome {
                commit: idempotent_commit(&fresh),
                attempt: fresh.clone(),
                previous_status: fresh.status,
                idempotent: true,
            });
        }
        FinalizeGuard::Refuse => {
            return Err(EngineError::terminal_cannot_finalize(fresh.status.as_str()));
        }
        FinalizeGuard::Allow => {}
    }
    if fresh.status == PaymentStatus::Failed
        && fresh.substatus.as_deref() == Some(AML_VOID_SUBSTATUS)
    {
        return Err(EngineError::terminal_aml_void());
    }
    if fresh.is_aml_held() {
        return escrow_held_capture_with(unit, &fresh, phase_patch).await;
    }
    let previous_status = fresh.status;
    let claimed = unit.claim_finalize(&fresh.id, fresh.status).await?;
    if !claimed {
        let latest = unit
            .load_attempt(attempt_id)
            .await?
            .ok_or_else(|| EngineError::attempt_not_found(attempt_id))?;
        if latest.status != PaymentStatus::Succeeded {
            return Err(EngineError::new(
                409,
                codes::ATTEMPT_FINALIZE_CONFLICT,
                format!(
                    "The attempt is already being finalized (status {})",
                    latest.status
                ),
            ));
        }
        return Ok(FinalizeOutcome {
            commit: idempotent_commit(&latest),
            attempt: latest,
            previous_status,
            idempotent: true,
        });
    }

    // The slot decision comes first: it either advances the counters or books the money to
    // SUSPENSE (journal, refund draft and P1 case), all inside this transaction.
    let commit = unit.commit_slot(&fresh).await?;
    if commit.outcome == SlotOutcome::Suspense {
        let expected_status = fresh.status;
        let mut patch = AttemptPatch {
            status: Some(PaymentStatus::Succeeded),
            substatus: Some(SUSPENSE_SETTLEMENT_SUBSTATUS.to_owned()),
            clear_canonical_error: true,
            ledger_entry_id: commit.journal_entry_id.clone(),
            expected_status: Some(expected_status),
            ..AttemptPatch::default()
        };
        if let Some(extra) = phase_patch {
            merge_phase_patch(&mut patch, extra);
        }
        unit.update_attempt_in_place(&mut fresh, patch).await?;
        return Ok(FinalizeOutcome {
            commit,
            attempt: fresh,
            previous_status,
            idempotent: false,
        });
    }

    let posted = match build_confirmation_posting(&fresh) {
        Ok(posting) => unit.post_confirmation(posting).await?,
        Err(error) => return Err(error),
    };
    let mut patch = AttemptPatch {
        status: Some(PaymentStatus::Succeeded),
        clear_substatus: true,
        clear_canonical_error: true,
        expected_status: Some(fresh.status),
        ..AttemptPatch::default()
    };
    if let Some(entry) = &posted {
        patch.ledger_entry_id = Some(entry.entry_id.clone());
    }
    if let Some(extra) = phase_patch {
        merge_phase_patch(&mut patch, extra);
    }
    unit.update_attempt_in_place(&mut fresh, patch).await?;
    Ok(FinalizeOutcome {
        commit: SlotCommit {
            outcome: SlotOutcome::Committed,
            journal_entry_id: posted.map(|entry| entry.entry_id),
            adjustment_id: None,
            operator_case_id: None,
            reason: None,
        },
        attempt: fresh,
        previous_status,
        idempotent: false,
    })
}

fn merge_phase_patch(target: &mut AttemptPatch, source: AttemptPatch) {
    if source.context_ciphertext.is_some() {
        target.context_ciphertext = source.context_ciphertext;
    }
    if source.public_outputs.is_some() {
        target.public_outputs = source.public_outputs;
    }
    if source.settled_amount.is_some() {
        target.settled_amount = source.settled_amount;
    }
    if source.provider_reference.is_some() {
        target.provider_reference = source.provider_reference;
    }
    if source.network_reference.is_some() {
        target.network_reference = source.network_reference;
    }
}

/// `GAP-015`: the gateway capture of an AML-held attempt is verified, so the money is escrowed
/// (`Dr GATEWAY_CLEARING` / `Cr AML_HOLD`). The attempt is **not** settled and the slot is not
/// committed: the checker's release is the only settlement.
async fn escrow_held_capture_with<U: FinalizeUnit + ?Sized>(
    unit: &mut U,
    attempt: &Attempt,
    phase_patch: Option<AttemptPatch>,
) -> Result<FinalizeOutcome, EngineError> {
    let mut journal_entry_id = attempt.ledger_entry_id.clone();
    let mut updated = attempt.clone();
    if attempt.ownership_mode != OwnershipMode::MerchantDirect
        && journal_entry_id.is_none()
        && unit.has_ledger()
    {
        let posted = unit.post_scenario(held_escrow_posting(attempt)).await?;
        journal_entry_id = Some(posted.entry_id.clone());
        let mut patch = AttemptPatch {
            substatus: Some(AML_HOLD_SUBSTATUS.to_owned()),
            ledger_entry_id: Some(posted.entry_id),
            ..AttemptPatch::default()
        };
        if let Some(extra) = phase_patch {
            merge_phase_patch(&mut patch, extra);
        }
        unit.update_attempt_in_place(&mut updated, patch).await?;
    } else if let Some(extra) = phase_patch {
        unit.update_attempt_in_place(&mut updated, extra).await?;
    }
    updated.substatus = Some(AML_HOLD_SUBSTATUS.to_owned());
    if let Some(entry) = &journal_entry_id {
        updated.ledger_entry_id = Some(entry.clone());
    }
    let reason = if journal_entry_id.is_some() {
        "AML_HOLD_ESCROWED"
    } else {
        "AML_HOLD_NO_ESCROW"
    };
    Ok(FinalizeOutcome {
        commit: SlotCommit {
            outcome: SlotOutcome::Held,
            journal_entry_id,
            adjustment_id: None,
            operator_case_id: None,
            reason: Some(reason.to_owned()),
        },
        attempt: updated,
        previous_status: attempt.status,
        idempotent: false,
    })
}

/// `buildPaymentConfirmationTemplate`: the confirmation posting of a settled attempt.
///
/// The route fee is one economic amount, so it is supplied under both names the ledger templates
/// read (`gatewayFeeAmount` for the accrual/surcharge templates and `providerFeeAmount` for the
/// fee-at-source one), exactly like the TypeScript engine.
pub fn build_confirmation_posting(attempt: &Attempt) -> Result<ConfirmationPosting, EngineError> {
    let amount = attempt.requested_amount;
    let commission = commission_for_attempt(attempt)?;
    let merchant_amount = attempt
        .net_merchant_amount
        .unwrap_or_else(|| amount - commission);
    let mut posting = ConfirmationPosting {
        attempt_id: attempt.id.clone(),
        ownership_mode: attempt.ownership_mode,
        fee_bearer: attempt.fee_bearer,
        fee_accrual: attempt.fee_accrual,
        amount,
        surcharge_amount: attempt.surcharge_amount,
        commission_amount: commission,
        merchant_amount,
        gateway_fee_amount: attempt.gateway_fee_amount,
        provider_fee_amount: attempt.gateway_fee_amount,
        scenario: pg_domain_ledger::LedgerScenario::PlatformHeldConfirmation,
        merchant_id: attempt.merchant_id.clone(),
        gateway_id: attempt.gateway_id.clone(),
        credential_set_id: attempt.credential_set_id.clone(),
        wallet_gl_account_id: attempt.wallet_gl_account_id.clone(),
        currency: attempt.currency.clone(),
        env: attempt.env,
    };
    posting.scenario = confirmation_scenario(&posting)?;
    Ok(posting)
}

/// `escrowHeldCapture`'s `postScenario("AML_HOLD_AND_RELEASE", …)` input.
#[must_use]
pub fn held_escrow_posting(attempt: &Attempt) -> ScenarioPosting {
    ScenarioPosting {
        scenario: pg_domain_ledger::LedgerScenario::AmlHoldAndRelease,
        stage: None,
        ref_id: attempt.id.clone(),
        amount: attempt.charged_amount(),
        commission_amount: Decimal::ZERO,
        merchant_amount: Decimal::ZERO,
        ownership_mode: Some(attempt.ownership_mode),
        merchant_id: attempt.merchant_id.clone(),
        gateway_id: attempt.gateway_id.clone(),
        credential_set_id: attempt.credential_set_id.clone(),
        wallet_gl_account_id: attempt.wallet_gl_account_id.clone(),
        currency: attempt.currency.clone(),
        env: attempt.env,
    }
}

/// `commissionForAttempt`: the pinned commission, else the contextual one, else `400`.
pub(crate) fn commission_for_attempt(attempt: &Attempt) -> Result<Decimal, EngineError> {
    if let Some(commission) = attempt.platform_commission_amount {
        return Ok(commission);
    }
    if let Some(value) = attempt.context.get("platformCommissionAmount") {
        if let Some(commission) = decimal_from_value(value) {
            return Ok(commission);
        }
    }
    Err(EngineError::new(
        400,
        codes::COMMISSION_NOT_RESOLVED,
        "The platform commission must be resolved from the pinned commission profile",
    ))
}

/// `idempotentCommit`: the commit a settled attempt answers with.
#[must_use]
pub fn idempotent_commit(attempt: &Attempt) -> SlotCommit {
    let outcome = if attempt.substatus.as_deref() == Some(SUSPENSE_SETTLEMENT_SUBSTATUS) {
        SlotOutcome::Suspense
    } else if attempt.substatus.as_deref() == Some(AML_HOLD_SUBSTATUS) {
        SlotOutcome::Held
    } else {
        SlotOutcome::Committed
    };
    SlotCommit {
        outcome,
        journal_entry_id: attempt.ledger_entry_id.clone(),
        adjustment_id: None,
        operator_case_id: None,
        reason: None,
    }
}

fn decimal_from_value(value: &Value) -> Option<Decimal> {
    match value {
        Value::String(text) => text.trim().parse::<Decimal>().ok(),
        Value::Number(number) => number.to_string().parse::<Decimal>().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::{Environment, FeeBearer};
    use serde_json::Map;

    /// A finalize unit with a real (in-memory) transaction: writes are staged until `commit`,
    /// `rollback` discards them together with the claim.
    struct FakeUnit {
        committed: Attempt,
        committed_claimed: bool,
        live: Attempt,
        live_claimed: bool,
        log: Vec<&'static str>,
        fail_posting: bool,
        suspense: bool,
        has_ledger: bool,
    }

    impl FakeUnit {
        fn new(attempt: Attempt) -> Self {
            Self {
                committed: attempt.clone(),
                committed_claimed: false,
                live: attempt,
                live_claimed: false,
                log: Vec::new(),
                fail_posting: false,
                suspense: false,
                has_ledger: true,
            }
        }

        fn commit(&mut self) {
            self.committed = self.live.clone();
            self.committed_claimed = self.live_claimed;
        }

        fn rollback(&mut self) {
            // Uncommitted writes are discarded, so a staged claim disappears as well.
            self.live = self.committed.clone();
            self.live_claimed = self.committed_claimed;
        }
    }

    #[async_trait]
    impl FinalizeUnit for FakeUnit {
        async fn load_attempt(&mut self, _attempt_id: &str) -> Result<Option<Attempt>, StoreError> {
            Ok(Some(self.live.clone()))
        }

        async fn claim_finalize(
            &mut self,
            _attempt_id: &str,
            expected_status: PaymentStatus,
        ) -> Result<bool, StoreError> {
            self.log.push("claim");
            if self.live.status != expected_status || self.live_claimed {
                return Ok(false);
            }
            self.live_claimed = true;
            self.live.substatus = Some("FINALIZING".to_owned());
            Ok(true)
        }

        async fn commit_slot(&mut self, _attempt: &Attempt) -> Result<SlotCommit, StoreError> {
            self.log.push("commit_slot");
            if self.suspense {
                return Ok(SlotCommit::suspense("SLOT_ALREADY_SETTLED"));
            }
            Ok(SlotCommit::committed())
        }

        async fn update_attempt(
            &mut self,
            _attempt_id: &str,
            patch: AttemptPatch,
        ) -> Result<Attempt, StoreError> {
            self.log.push("update_attempt");
            let status = patch.status;
            patch.apply(&mut self.live, chrono::Utc::now());
            if let Some(status) = status {
                self.live.status = status;
            }
            Ok(self.live.clone())
        }

        async fn post_confirmation(
            &mut self,
            posting: ConfirmationPosting,
        ) -> Result<Option<PostedEntry>, EngineError> {
            self.log.push("post_confirmation");
            if self.fail_posting {
                return Err(EngineError::new(500, "LEDGER_DOWN", "temporary"));
            }
            // The real adapter answers `None` for the no-journal merchant-direct confirmation.
            if posting.ownership_mode == OwnershipMode::MerchantDirect
                && posting.commission_amount.is_zero()
            {
                return Ok(None);
            }
            Ok(Some(PostedEntry {
                entry_id: "entry-1".to_owned(),
                idempotent: false,
            }))
        }

        async fn post_scenario(
            &mut self,
            _posting: ScenarioPosting,
        ) -> Result<PostedEntry, EngineError> {
            self.log.push("post_scenario");
            Ok(PostedEntry {
                entry_id: "escrow-1".to_owned(),
                idempotent: false,
            })
        }

        fn has_ledger(&self) -> bool {
            self.has_ledger
        }
    }

    fn attempt() -> Attempt {
        let mut attempt = Attempt::new("a1", "PA-1", Decimal::new(100, 0), "LYD");
        attempt.total_charged_amount = Decimal::new(100, 0);
        attempt.platform_commission_amount = Some(Decimal::new(3, 0));
        attempt.net_merchant_amount = Some(Decimal::new(97, 0));
        attempt.surcharge_amount = Decimal::ZERO;
        attempt.gateway_fee_amount = Some(Decimal::new(8, 1));
        attempt.env = Environment::Live;
        attempt.fee_bearer = FeeBearer::MerchantAbsorbs;
        attempt.context = Map::new();
        attempt
    }

    #[tokio::test]
    async fn the_finalize_order_is_claim_commit_post_status() {
        let mut unit = FakeUnit::new(attempt());
        let outcome = finalize_success_with(&mut unit, "a1")
            .await
            .expect("finalize");
        assert_eq!(
            unit.log,
            vec![
                "claim",
                "commit_slot",
                "post_confirmation",
                "update_attempt"
            ]
        );
        assert_eq!(outcome.attempt.status, PaymentStatus::Succeeded);
        assert_eq!(outcome.commit.journal_entry_id.as_deref(), Some("entry-1"));
        assert_eq!(unit.live.ledger_entry_id.as_deref(), Some("entry-1"));
        assert!(!outcome.idempotent);
        assert_eq!(outcome.previous_status, PaymentStatus::Created);
    }

    #[tokio::test]
    async fn a_settled_attempt_is_idempotent_and_writes_nothing() {
        let mut settled = attempt();
        settled.status = PaymentStatus::Succeeded;
        let mut unit = FakeUnit::new(settled);
        let outcome = finalize_success_with(&mut unit, "a1")
            .await
            .expect("finalize");
        assert!(outcome.idempotent);
        assert!(unit.log.is_empty());
    }

    #[tokio::test]
    async fn a_held_capture_escrows_and_never_settles() {
        let mut held = attempt();
        held.substatus = Some(AML_HOLD_SUBSTATUS.to_owned());
        let mut unit = FakeUnit::new(held);
        let outcome = finalize_success_with(&mut unit, "a1")
            .await
            .expect("finalize");
        assert_eq!(outcome.commit.outcome, SlotOutcome::Held);
        assert_eq!(outcome.commit.journal_entry_id.as_deref(), Some("escrow-1"));
        assert_eq!(unit.log, vec!["post_scenario", "update_attempt"]);
        assert_eq!(
            outcome.attempt.substatus.as_deref(),
            Some(AML_HOLD_SUBSTATUS)
        );
        assert_ne!(outcome.attempt.status, PaymentStatus::Succeeded);
    }

    #[tokio::test]
    async fn a_suspense_settlement_writes_the_substatus_without_a_confirmation() {
        let mut unit = FakeUnit::new(attempt());
        unit.suspense = true;
        let outcome = finalize_success_with(&mut unit, "a1")
            .await
            .expect("finalize");
        assert_eq!(outcome.commit.outcome, SlotOutcome::Suspense);
        assert_eq!(unit.log, vec!["claim", "commit_slot", "update_attempt"]);
        assert_eq!(outcome.attempt.status, PaymentStatus::Succeeded);
        assert_eq!(
            outcome.attempt.substatus.as_deref(),
            Some(SUSPENSE_SETTLEMENT_SUBSTATUS)
        );
    }

    #[tokio::test]
    async fn the_status_is_never_written_before_the_posting() {
        let mut unit = FakeUnit::new(attempt());
        unit.fail_posting = true;
        let error = finalize_success_with(&mut unit, "a1")
            .await
            .expect_err("posting fails");
        assert_eq!(error.code, "LEDGER_DOWN");
        let posting_at = unit
            .log
            .iter()
            .position(|entry| *entry == "post_confirmation")
            .expect("posting attempted");
        assert!(!unit.log[..posting_at].contains(&"update_attempt"));
        assert_ne!(unit.live.status, PaymentStatus::Succeeded);
    }

    #[tokio::test]
    async fn a_rollback_after_a_failed_posting_releases_the_claim() {
        let mut unit = FakeUnit::new(attempt());
        unit.fail_posting = true;
        assert!(finalize_success_with(&mut unit, "a1").await.is_err());
        assert!(unit.live_claimed, "the claim was staged");
        assert!(!unit.committed_claimed, "nothing was committed");

        // The caller rolls back: the staged claim disappears, so a retry can claim again.
        unit.rollback();
        assert!(!unit.live_claimed);
        assert_ne!(unit.live.status, PaymentStatus::Succeeded);

        unit.fail_posting = false;
        let outcome = finalize_success_with(&mut unit, "a1")
            .await
            .expect("retry settles");
        assert_eq!(outcome.attempt.status, PaymentStatus::Succeeded);
        unit.commit();
        assert!(unit.committed_claimed);
        assert_eq!(unit.committed.status, PaymentStatus::Succeeded);
    }

    #[tokio::test]
    async fn a_zero_commission_merchant_direct_confirmation_writes_no_ledger_id() {
        let mut direct = attempt();
        direct.ownership_mode = OwnershipMode::MerchantDirect;
        direct.platform_commission_amount = Some(Decimal::ZERO);
        let mut unit = FakeUnit::new(direct);
        let outcome = finalize_success_with(&mut unit, "a1")
            .await
            .expect("finalize");
        assert_eq!(outcome.attempt.status, PaymentStatus::Succeeded);
        assert!(outcome.attempt.ledger_entry_id.is_none());
        assert!(outcome.commit.journal_entry_id.is_none());
    }

    #[tokio::test]
    async fn a_second_finalizer_sees_the_conflict_instead_of_committing_twice() {
        let mut unit = FakeUnit::new(attempt());
        unit.live_claimed = true;
        let error = finalize_success_with(&mut unit, "a1")
            .await
            .expect_err("claimed");
        assert_eq!(error.code, "ATTEMPT_FINALIZE_CONFLICT");
        assert!(!unit.log.contains(&"commit_slot"));
        assert!(!unit.log.contains(&"post_confirmation"));
    }

    #[test]
    fn the_posting_carries_the_fee_under_both_names() {
        let posting = build_confirmation_posting(&attempt()).expect("posting");
        assert_eq!(posting.gateway_fee_amount, posting.provider_fee_amount);
        assert_eq!(
            posting.scenario,
            pg_domain_ledger::LedgerScenario::PlatformHeldConfirmation
        );
    }

    #[tokio::test]
    async fn a_terminal_success_clears_stale_unknown_error_and_substatus() {
        let mut unresolved = attempt();
        unresolved.status = PaymentStatus::Unknown;
        unresolved.canonical_error =
            Some("MISSING_REQUIRED_OUTPUT: status, provider_reference".to_owned());
        unresolved.substatus = unresolved.canonical_error.clone();
        let mut unit = FakeUnit::new(unresolved);
        let outcome = finalize_success_with(&mut unit, "a1")
            .await
            .expect("finalize");
        assert_eq!(outcome.attempt.status, PaymentStatus::Succeeded);
        assert!(outcome.attempt.substatus.is_none());
        assert!(outcome.attempt.canonical_error.is_none());
        assert!(unit.live.canonical_error.is_none());
    }
}
