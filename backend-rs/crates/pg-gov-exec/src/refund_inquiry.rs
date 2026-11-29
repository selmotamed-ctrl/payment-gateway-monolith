//! AUTO-20: resolving a refund whose gateway outcome a reconciliation inquiry has established.
//!
//! Port of the non-dry-run half of `core-back/engine/workers/RefundInquiry.ts` together with the two
//! governance entry points it uses:
//!
//! - [`finalize_reconciled_refund_adjustment`] — `finalizeReconciledRefundAdjustment`
//!   (`engine/governance/GovernanceExecution.ts`): only an `EXECUTING` refund is booked, and the
//!   booking itself is the ordinary phase 3 (`finalizeRefundAdjustment`) with
//!   `approvalRequestId: null` and the system principal as the actor.
//! - [`fail_reconciled_refund_adjustment`] — `failReconciledRefundAdjustment`: the gateway
//!   definitively did not perform the refund, so the adjustment becomes `REJECTED` (it stops
//!   counting against the refundable amount) and nothing is posted.
//!
//! Both take the adjustment row with `FOR UPDATE`, so two workers (or a worker and an operator)
//! cannot resolve the same refund twice. The TypeScript relies on the conditional
//! `UPDATE ... WHERE state = 'EXECUTING'` for the failure branch and on the ledger's
//! `(ref_type, ref_id)` dedupe for the booking; the row lock is a strengthening with the same
//! outcome and is recorded in the parity notes.
//!
//! The caller owns the transaction: the adjustment state change, the journal entry, the attempt
//! status update and the audit row commit together.

#![forbid(unsafe_code)]

use rust_decimal::Decimal;
use serde_json::json;
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::common::{ExecutionInput, GovExecError, GovExecResult, GovernanceOutcome};
use crate::finance::{finalize_refund_adjustment_with_approval, RefundClaim};
use crate::support::{load_attempt, write_audit};

/// What the reconciliation resolution does with an adjustment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefundResolutionDecision {
    /// The refund is still `EXECUTING`: book it.
    Execute,
    /// It settled elsewhere (an operator, a repeated execution) or is not a refund: no-op.
    Skip(String),
}

/// The finalize guard of `finalizeReconciledRefundAdjustment`.
///
/// A non-refund is a conflict (`ADJUSTMENT_NOT_REFUND`, 409); any state other than `EXECUTING`
/// returns the TypeScript skip reason so a replayed job is an idempotent no-op.
pub fn reconciliation_finalize_decision(
    adjustment_type: &str,
    state: &str,
) -> Result<RefundResolutionDecision, GovExecError> {
    if adjustment_type != "REFUND" {
        return Err(GovExecError::conflict(
            "ADJUSTMENT_NOT_REFUND",
            "The adjustment is not a refund",
        ));
    }
    if state != "EXECUTING" {
        return Ok(RefundResolutionDecision::Skip(format!(
            "ADJUSTMENT_NOT_EXECUTING:{state}"
        )));
    }
    Ok(RefundResolutionDecision::Execute)
}

/// The failure branch only ever claims `type = REFUND AND state = EXECUTING`
/// (`failReconciledRefundAdjustment`): anything else is already settled and must not be rewritten.
#[must_use]
pub fn failure_is_claimable(adjustment_type: &str, state: &str) -> bool {
    adjustment_type == "REFUND" && state == "EXECUTING"
}

/// The posting currency of a reconciled refund.
///
/// The source attempt carries the currency the payment was captured in and is authoritative; the
/// target GL account is the fallback for a refund whose attempt row is no longer readable. An empty
/// value is never invented: `pg-ledger` then resolves the account by its own currency rule, like the
/// TypeScript posting with an undefined currency.
#[must_use]
pub fn reconciliation_currency(
    attempt_currency: Option<&str>,
    target_currency: Option<&str>,
) -> String {
    for value in [attempt_currency, target_currency] {
        if let Some(value) = value {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    String::new()
}

/// `refundSkippedResult`: the idempotent no-op result carrying the existing journal entry.
fn refund_skipped(row: &LockedAdjustmentRow, reason: &str) -> GovExecResult {
    GovExecResult {
        entity_id: Some(row.id.to_string()),
        journal_entry_id: row.journal_entry_id.map(|id| id.to_string()),
        idempotent: Some(true),
        ..GovExecResult::skipped(reason)
    }
}

/// The adjustment columns the resolution needs, read under `FOR UPDATE`.
#[derive(Debug, Clone)]
struct LockedAdjustmentRow {
    id: Uuid,
    type_name: String,
    state: String,
    source_attempt_id: Option<Uuid>,
    amount: Decimal,
    journal_entry_id: Option<Uuid>,
}

async fn load_locked_adjustment(
    connection: &mut PgConnection,
    adjustment_id: Uuid,
) -> Result<Option<LockedAdjustmentRow>, GovExecError> {
    let row = sqlx::query(
        "SELECT id, type::text AS type_name, state::text AS state, source_attempt_id, amount,
                journal_entry_id
           FROM adjustments WHERE id = $1::uuid FOR UPDATE",
    )
    .bind(adjustment_id)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row.map(|row| LockedAdjustmentRow {
        id: row.get("id"),
        type_name: row.get("type_name"),
        state: row.get("state"),
        source_attempt_id: row.get("source_attempt_id"),
        amount: row.get("amount"),
        journal_entry_id: row.get("journal_entry_id"),
    }))
}

/// Books an `EXECUTING` refund that the gateway has confirmed.
///
/// `gateway_ownership_mode` is the ownership mode the inquiry answered with; when absent the
/// attempt's own mode (internal gateway, merchant-direct settlement or platform clearing) decides
/// the ledger scenario, exactly like `refundScenarioFor`.
pub async fn finalize_reconciled_refund_adjustment(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    adjustment_id: Uuid,
    gateway_ownership_mode: Option<&str>,
) -> Result<GovExecResult, GovExecError> {
    let Some(row) = load_locked_adjustment(connection, adjustment_id).await? else {
        return Err(GovExecError::not_found(
            "ADJUSTMENT_NOT_FOUND",
            "The adjustment does not exist",
        ));
    };
    match reconciliation_finalize_decision(&row.type_name, &row.state)? {
        RefundResolutionDecision::Skip(reason) => return Ok(refund_skipped(&row, &reason)),
        RefundResolutionDecision::Execute => {}
    }
    let Some(attempt_id) = row.source_attempt_id else {
        return Err(GovExecError::conflict(
            "REFUND_ATTEMPT_REQUIRED",
            "A refund adjustment must point at the payment attempt that is refunded",
        ));
    };
    let Some(attempt) = load_attempt(connection, attempt_id).await? else {
        return Err(GovExecError::not_found(
            "PAYMENT_ATTEMPT_NOT_FOUND",
            "The refunded payment attempt does not exist",
        ));
    };
    let merchant_id = attempt.merchant_id;
    let claim = RefundClaim {
        adjustment_id: row.id,
        attempt,
        amount: row.amount,
        merchant_id,
    };
    // The booking is the ordinary phase 3: the same template, wallet resolution, posting,
    // `EXECUTED` write and `ADJUSTMENT_EXECUTED` audit. Only the approval binding differs: a
    // reconciliation has no approval, so `approval_request_id` stays NULL.
    finalize_refund_adjustment_with_approval(
        connection,
        input,
        &claim,
        "REFUNDED",
        gateway_ownership_mode,
        None,
    )
    .await
}

/// Rejects an `EXECUTING` refund that the gateway definitively did not perform.
///
/// Nothing is posted: the refund was never booked. The audit row carries the reason and the system
/// actor, and `approval_request_id` stays NULL (there is no approval).
pub async fn fail_reconciled_refund_adjustment(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    adjustment_id: Uuid,
    reason: &str,
) -> Result<GovExecResult, GovExecError> {
    let Some(row) = load_locked_adjustment(connection, adjustment_id).await? else {
        return Err(GovExecError::not_found(
            "ADJUSTMENT_NOT_FOUND",
            "The adjustment does not exist",
        ));
    };
    if !failure_is_claimable(&row.type_name, &row.state) {
        return Ok(refund_skipped(
            &row,
            &format!("ADJUSTMENT_NOT_EXECUTING:{}", row.state),
        ));
    }
    let updated = sqlx::query(
        "UPDATE adjustments SET state = 'REJECTED', updated_at = $2
          WHERE id = $1::uuid AND type = 'REFUND' AND state = 'EXECUTING'",
    )
    .bind(row.id)
    .bind(input.now.naive_utc())
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if updated == 0 {
        // The row was locked and checked above, so this is a writer outside the governance path.
        return Ok(refund_skipped(&row, "ADJUSTMENT_NOT_EXECUTING"));
    }
    write_audit(
        connection,
        input,
        "ADJUSTMENT_REFUND_FAILED",
        "ADJUSTMENT",
        &row.id.to_string(),
        json!({ "state": "EXECUTING", "type": "REFUND" }),
        json!({ "state": "REJECTED", "type": "REFUND", "reason": reason }),
        None,
    )
    .await?;
    Ok(GovExecResult {
        status: Some(GovernanceOutcome::Executed),
        entity_id: Some(row.id.to_string()),
        template: Some("REFUND_FAILED".to_owned()),
        ..GovExecResult::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_executing_refund_is_booked() {
        assert_eq!(
            reconciliation_finalize_decision("REFUND", "EXECUTING").expect("decision"),
            RefundResolutionDecision::Execute
        );
        assert_eq!(
            reconciliation_finalize_decision("REFUND", "EXECUTED").expect("decision"),
            RefundResolutionDecision::Skip("ADJUSTMENT_NOT_EXECUTING:EXECUTED".to_owned())
        );
        assert_eq!(
            reconciliation_finalize_decision("REFUND", "REJECTED").expect("decision"),
            RefundResolutionDecision::Skip("ADJUSTMENT_NOT_EXECUTING:REJECTED".to_owned())
        );
        assert_eq!(
            reconciliation_finalize_decision("REFUND", "PENDING_REVIEW").expect("decision"),
            RefundResolutionDecision::Skip("ADJUSTMENT_NOT_EXECUTING:PENDING_REVIEW".to_owned())
        );
    }

    #[test]
    fn a_non_refund_is_a_conflict_not_a_skip() {
        let error = reconciliation_finalize_decision("CHARGEBACK", "EXECUTING")
            .expect_err("a chargeback is not a refund");
        assert_eq!(error.status, 409);
        assert_eq!(error.code, "ADJUSTMENT_NOT_REFUND");
    }

    #[test]
    fn failure_claims_only_an_executing_refund() {
        assert!(failure_is_claimable("REFUND", "EXECUTING"));
        assert!(!failure_is_claimable("REFUND", "EXECUTED"));
        assert!(!failure_is_claimable("REFUND", "REJECTED"));
        assert!(!failure_is_claimable("REFUND", "PENDING_REVIEW"));
        assert!(!failure_is_claimable("CHARGEBACK", "EXECUTING"));
        assert!(!failure_is_claimable("ADJUSTMENT", "EXECUTING"));
    }

    #[test]
    fn the_attempt_currency_wins_over_the_target_account() {
        assert_eq!(reconciliation_currency(Some("LYD"), Some("USD")), "LYD");
        assert_eq!(reconciliation_currency(Some("  LYD  "), None), "LYD");
    }

    #[test]
    fn the_target_account_currency_is_the_fallback() {
        assert_eq!(reconciliation_currency(None, Some("USD")), "USD");
        assert_eq!(reconciliation_currency(Some(""), Some("USD")), "USD");
        assert_eq!(reconciliation_currency(Some("   "), Some("USD")), "USD");
    }

    #[test]
    fn no_currency_is_invented() {
        assert_eq!(reconciliation_currency(None, None), "");
        assert_eq!(reconciliation_currency(Some(""), Some("")), "");
    }

    #[test]
    fn a_skipped_refund_keeps_the_journal_entry_and_is_idempotent() {
        let row = LockedAdjustmentRow {
            id: Uuid::nil(),
            type_name: "REFUND".to_owned(),
            state: "EXECUTED".to_owned(),
            source_attempt_id: None,
            amount: Decimal::new(1000, 2),
            journal_entry_id: Some(Uuid::nil()),
        };
        let result = refund_skipped(&row, "ADJUSTMENT_NOT_EXECUTING:EXECUTED");
        let nil = Uuid::nil().to_string();
        assert_eq!(result.status, Some(GovernanceOutcome::Skipped));
        assert_eq!(result.idempotent, Some(true));
        assert_eq!(result.entity_id.as_deref(), Some(nil.as_str()));
        assert_eq!(result.journal_entry_id.as_deref(), Some(nil.as_str()));
        assert_eq!(
            result.reason.as_deref(),
            Some("ADJUSTMENT_NOT_EXECUTING:EXECUTED")
        );
    }
}
