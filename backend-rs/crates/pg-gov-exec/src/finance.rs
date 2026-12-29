//! Finance subject handlers: ADJUSTMENT, AML_CASE, OPERATOR_CASE, GL_SHARD_REPAIR and
//! ROUTE_HEALTH_OVERRIDE.
//!
//! Port of `core-back/engine/governance/GovernanceExecution.ts`:
//!
//! | Handler | TypeScript |
//! | :--- | :--- |
//! | [`execute`] ADJUSTMENT | `executeAdjustment` `:2899-3223` (refund phases `:2408-2816`) |
//! | [`execute`] AML_CASE | `executeAmlCaseResolution` `:1928-2106`, `resolveAmlHoldAmounts` `:1680-1745`, `finalizeAmlAttempt` `:1862-1915` |
//! | [`execute`] OPERATOR_CASE | `executeOperatorCaseResolution` `:3846-4145` |
//! | [`execute`] GL_SHARD_REPAIR | the dispatcher branch `:4478-4492` + `engine/ledger/ShardRepair.ts:452-615` |
//! | [`execute`] ROUTE_HEALTH_OVERRIDE | `engine/routeHealth/override.ts` (apply/clear) |
//!
//! Money moves only through `pg-ledger`; every posting, the subject state change, the audit row and
//! the outbox event join the caller's transaction.
//!
//! The refund gateway call is split into [`claim_refund_adjustment`] and
//! [`finalize_refund_adjustment`] because a refund is three short transactions in the TypeScript:
//! claim, gateway call with no transaction open, finalize. An `UNKNOWN`/`FAILED` gateway answer
//! takes [`mark_refund_pending_reconciliation`] instead of the finalize. `pg-gov-exec` owns no
//! gateway engine, so `execute_adjustment` refuses a REFUND with the exact TypeScript
//! `503 REFUND_ENGINE_UNAVAILABLE` and the `ADJUSTMENT_EXECUTION` background job drives the public
//! phases with the process rail engine.
//!
//! The cash-out money path lives here too: [`net_commission_before_cashout`] is the one
//! merchant-direct commission-netting sequence (`AUTO-21`, decision D8) that `executeCashout` and
//! every other cash-out executor share before a payout — wallet debit lock, the cash-out and
//! netting shard rows locked in one statement, the balance read under them, then the
//! `COMMISSION_NETTING` posting keyed `netting:<merchantId>:cashout:<cashoutId>:<receivableAccount>`.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use chrono::{NaiveDateTime, Utc};
use pg_domain_ledger::{AccountType, LedgerScenario, LedgerScenarioStage};
use pg_ledger::{JournalTemplate, PostContext, PostOptions};
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::{json, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::common::{
    as_record, money_fixed_4, payload_i64, payload_string, AuditContext, ExecutionInput,
    GovExecError, GovExecResult, SYSTEM_AUTOMATION_EMAIL,
};
use crate::support::{
    append_case_event, enqueue_attempt_terminal_outbox, enqueue_outbox, load_attempt,
    merchant_wallet_balance, negative_balance_ceiling, open_keyed_case, open_operator_case,
    resolve_merchant_wallet_gl_account, resolve_original_entry_lines, write_audit,
    write_audit_outbox, AttemptSnapshot,
};
use crate::templates::{
    build_ledger_template, build_payment_confirmation_template, correction_wallet_template,
    refund_scenario_for, ConfirmationInput, TemplateInput,
};

/// `REFUNDABLE_ATTEMPT_STATUSES`.
pub const REFUNDABLE_ATTEMPT_STATUSES: &[&str] = &["SUCCEEDED", "PARTIALLY_REFUNDED", "DISPUTED"];

/// Dispatch one finance subject.
pub async fn execute(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    subject_type: &str,
) -> Result<GovExecResult, GovExecError> {
    match subject_type {
        "ADJUSTMENT" => execute_adjustment(connection, input).await,
        "AML_CASE" => execute_aml_case(connection, input).await,
        "OPERATOR_CASE" => execute_operator_case(connection, input).await,
        "GL_SHARD_REPAIR" => execute_gl_shard_repair(connection, input).await,
        "ROUTE_HEALTH_OVERRIDE" => execute_route_health_override(connection, input).await,
        other => Err(GovExecError::new(
            409,
            "NO_EXECUTABLE_SUBJECT",
            format!("The approval subject type '{other}' has no executable handler"),
        )),
    }
}

// ---------------------------------------------------------------------------------------------
// adjustments
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct AdjustmentRow {
    id: Uuid,
    type_name: String,
    state: String,
    target_gl_account_id: Uuid,
    source_gl_account_id: Option<Uuid>,
    original_journal_entry_id: Option<Uuid>,
    reverses_adjustment_id: Option<Uuid>,
    finding_id: Option<Uuid>,
    source_attempt_id: Option<Uuid>,
    dispute_id: Option<Uuid>,
    amount: Decimal,
    reverse_commission: bool,
    journal_entry_id: Option<Uuid>,
}

async fn load_adjustment(
    connection: &mut PgConnection,
    adjustment_id: Uuid,
) -> Result<Option<AdjustmentRow>, GovExecError> {
    let row = sqlx::query(
        "SELECT id, type::text AS type_name, state::text AS state, target_gl_account_id,
                source_gl_account_id, original_journal_entry_id, reverses_adjustment_id,
                finding_id, source_attempt_id, dispute_id, amount, reverse_commission,
                journal_entry_id
           FROM adjustments WHERE id = $1::uuid",
    )
    .bind(adjustment_id)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row.map(|row| AdjustmentRow {
        id: row.get("id"),
        type_name: row.get("type_name"),
        state: row.get("state"),
        target_gl_account_id: row.get("target_gl_account_id"),
        source_gl_account_id: row.get("source_gl_account_id"),
        original_journal_entry_id: row.get("original_journal_entry_id"),
        reverses_adjustment_id: row.get("reverses_adjustment_id"),
        finding_id: row.get("finding_id"),
        source_attempt_id: row.get("source_attempt_id"),
        dispute_id: row.get("dispute_id"),
        amount: row.get("amount"),
        reverse_commission: row.get("reverse_commission"),
        journal_entry_id: row.get("journal_entry_id"),
    }))
}

async fn gl_account_type(
    connection: &mut PgConnection,
    account_id: Uuid,
) -> Result<Option<String>, GovExecError> {
    let row = sqlx::query(
        "SELECT account_type::text AS account_type FROM gl_accounts WHERE id = $1::uuid",
    )
    .bind(account_id)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row.map(|row| row.get("account_type")))
}

async fn gl_account_currency(
    connection: &mut PgConnection,
    account_id: Uuid,
) -> Result<Option<String>, GovExecError> {
    let row = sqlx::query("SELECT currency::text AS currency FROM gl_accounts WHERE id = $1::uuid")
        .bind(account_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(row.map(|row| row.get("currency")))
}

/// `resolveAdjustmentMerchantId`: dispute attempt → source attempt → the target account owner.
async fn resolve_adjustment_merchant_id(
    connection: &mut PgConnection,
    adjustment: &AdjustmentRow,
) -> Result<Option<Uuid>, GovExecError> {
    if let Some(dispute_id) = adjustment.dispute_id {
        let merchant: Option<Uuid> = sqlx::query_scalar(
            "SELECT a.merchant_id FROM disputes d
               JOIN payment_attempts a ON a.id = d.attempt_id
              WHERE d.id = $1::uuid",
        )
        .bind(dispute_id)
        .fetch_optional(&mut *connection)
        .await?;
        if merchant.is_some() {
            return Ok(merchant);
        }
    }
    if let Some(attempt_id) = adjustment.source_attempt_id {
        let merchant: Option<Uuid> =
            sqlx::query_scalar("SELECT merchant_id FROM payment_attempts WHERE id = $1::uuid")
                .bind(attempt_id)
                .fetch_optional(&mut *connection)
                .await?;
        if merchant.is_some() {
            return Ok(merchant);
        }
    }
    let owner: Option<String> =
        sqlx::query_scalar("SELECT owner_id FROM gl_accounts WHERE id = $1::uuid")
            .bind(adjustment.target_gl_account_id)
            .fetch_optional(&mut *connection)
            .await?;
    Ok(owner.and_then(|owner| Uuid::parse_str(&owner).ok()))
}

/// Proportional 4-dp platform commission reversal on a partial or full refund (`E-F13`).
///
/// Full refunds (`refund_amount >= refundable_gross`) reverse up to the entire commission;
/// partial refunds round `total_commission * refund_amount / refundable_gross` with `HALF_UP` to
/// 4 decimal places (`RoundingStrategy::MidpointAwayFromZero`), capped cleanly at both
/// `total_commission` and `refund_amount`.
#[must_use]
pub fn proportional_refund_commission(
    total_commission: Decimal,
    refund_amount: Decimal,
    refundable_gross: Decimal,
) -> Decimal {
    if total_commission <= Decimal::ZERO
        || refund_amount <= Decimal::ZERO
        || refundable_gross <= Decimal::ZERO
    {
        return Decimal::ZERO;
    }
    if refund_amount >= refundable_gross {
        return total_commission.min(refund_amount);
    }
    ((total_commission * refund_amount) / refundable_gross)
        .round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero)
        .min(total_commission)
        .min(refund_amount)
}

/// `sumGovernanceRefunds`: every refund and chargeback of an attempt in the given states. Both
/// adjustments reduce the refundable captured base and count toward full-refund completion.
pub async fn sum_governance_refunds(
    connection: &mut PgConnection,
    attempt_id: Uuid,
    states: &[&str],
) -> Result<Decimal, GovExecError> {
    let states: Vec<String> = states.iter().map(|state| (*state).to_owned()).collect();
    let total: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(a.amount), 0)
           FROM adjustments a
           LEFT JOIN disputes d ON d.id = a.dispute_id
          WHERE COALESCE(a.source_attempt_id, d.attempt_id) = $1::uuid
            AND a.type IN ('REFUND', 'CHARGEBACK')
            AND a.state::text = ANY($2::text[])
            AND (a.type = 'REFUND'
                 OR a.dispute_id IS NULL OR d.status IS NULL
                 OR d.status::text NOT IN ('WON', 'WITHDRAWN'))",
    )
    .bind(attempt_id)
    .bind(&states)
    .fetch_one(&mut *connection)
    .await?;
    Ok(total)
}

/// Commission already reversed by prior non-rejected, non-WON refunds/chargebacks of an attempt.
async fn prior_commission_reversed(
    connection: &mut PgConnection,
    attempt_id: Uuid,
    exclude_adjustment_id: Option<Uuid>,
    total_commission: Decimal,
    refundable_base: Decimal,
) -> Result<Decimal, GovExecError> {
    let rows: Vec<(Decimal,)> = sqlx::query_as(
        "SELECT a.amount
           FROM adjustments a
           LEFT JOIN disputes d ON d.id = a.dispute_id
          WHERE COALESCE(a.source_attempt_id, d.attempt_id) = $1::uuid
            AND a.type IN ('REFUND', 'CHARGEBACK')
            AND a.state IN ('PENDING_REVIEW', 'APPROVED', 'EXECUTING', 'EXECUTED')
            AND a.reverse_commission = TRUE
            AND ($2::uuid IS NULL OR a.id <> $2::uuid)
            AND (a.type = 'REFUND'
                 OR a.dispute_id IS NULL OR d.status IS NULL
                 OR d.status::text NOT IN ('WON', 'WITHDRAWN'))",
    )
    .bind(attempt_id)
    .bind(exclude_adjustment_id)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows
        .iter()
        .map(|(amount,)| proportional_refund_commission(total_commission, *amount, refundable_base))
        .sum())
}

/// `assertFinanceChecker`: a chargeback may only be authorised by an active FINANCE user.
pub async fn assert_finance_checker(
    connection: &mut PgConnection,
    checker_user_id: &str,
) -> Result<(), GovExecError> {
    if checker_user_id.is_empty() || checker_user_id == crate::common::SYSTEM_AUTOMATION_ID {
        return Err(GovExecError::new(
            403,
            "AUTOMATION_CANNOT_ACT_AS_CHECKER",
            "System automation can never act as a checker",
        ));
    }
    let checker_uuid = Uuid::parse_str(checker_user_id).map_err(|_| {
        GovExecError::new(
            400,
            "APPROVAL_CHECKER_MISSING",
            "A checker is required before execution",
        )
    })?;
    let row = sqlx::query(
        "SELECT email, status::text AS status, role::text AS role FROM users WHERE id = $1::uuid",
    )
    .bind(checker_uuid)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Err(GovExecError::new(
            403,
            "FINANCE_CHECKER_REQUIRED",
            "A chargeback may only be authorised by a finance checker",
        ));
    };
    let email: String = row.get("email");
    if email == crate::common::SYSTEM_AUTOMATION_EMAIL {
        return Err(GovExecError::new(
            403,
            "AUTOMATION_CANNOT_ACT_AS_CHECKER",
            "System automation can never act as a checker",
        ));
    }
    let status: String = row.get("status");
    if status != "ACTIVE" {
        return Err(GovExecError::new(
            403,
            "ACCOUNT_NOT_ACTIVE",
            "The checker account is not active",
        ));
    }
    let role: String = row.get("role");
    if role != "FINANCE" {
        return Err(GovExecError::new(
            403,
            "FINANCE_CHECKER_REQUIRED",
            "A chargeback may only be authorised by a finance checker",
        )
        .with_details(json!({ "role": role })));
    }
    Ok(())
}

fn post_context(
    merchant_id: Option<Uuid>,
    currency: &str,
    wallet_override: Option<Uuid>,
) -> PostContext {
    let mut context = PostContext::new().with_currency(currency);
    if let Some(merchant_id) = merchant_id {
        context = context.with_merchant(merchant_id.to_string());
    }
    if let Some(wallet) = wallet_override {
        context = context.with_account(AccountType::MerchantWallet, wallet);
    }
    context
}

/// The posting context of a refund (`finalizeRefundAdjustment`, `GovernanceExecution.ts:2690-2711`).
///
/// A refund of a SUSPENSE settlement must debit the exact account the settlement credited
/// (`accounts = { SUSPENSE: adjustment.targetGlAccountId }` in the TypeScript), never "the"
/// suspense account of the currency: resolving by type would leave the credited account funded if
/// the two ever differ.
fn refund_post_context(
    merchant_id: Uuid,
    currency: &str,
    wallet_override: Option<Uuid>,
    suspense_target: Option<Uuid>,
) -> PostContext {
    let mut context = post_context(Some(merchant_id), currency, wallet_override);
    if let Some(suspense) = suspense_target {
        context = context.with_account(AccountType::Suspense, suspense);
    }
    context
}

fn attempt_post_context(attempt: &AttemptSnapshot) -> PostContext {
    let mut context = PostContext::new()
        .with_currency(attempt.currency())
        .with_merchant(attempt.merchant_id.to_string())
        .with_credential_set(attempt.credential_set_id)
        .with_env(attempt.env.clone());
    if let Some(gateway_id) = attempt.gateway_id {
        context = context.with_gateway(gateway_id);
    }
    context
}

fn pin_line_account(template: &mut JournalTemplate, account_type: AccountType, account_id: Uuid) {
    for line in &mut template.lines {
        if line.account.account_type == account_type && line.account.account_id.is_none() {
            line.account.account_id = Some(account_id);
        }
    }
}

fn pin_attempt_wallet(
    template: &mut JournalTemplate,
    attempt: &AttemptSnapshot,
) -> Result<(), GovExecError> {
    let has_wallet_line = template
        .lines
        .iter()
        .any(|line| line.account.account_type == AccountType::MerchantWallet);
    if !has_wallet_line {
        return Ok(());
    }
    let Some(wallet_gl) = attempt.wallet_gl_account_id else {
        return Err(GovExecError::conflict(
            "MISSING_WALLET_GL_ACCOUNT",
            "The payment attempt has no pinned merchant wallet GL account",
        ));
    };
    pin_line_account(template, AccountType::MerchantWallet, wallet_gl);
    Ok(())
}

async fn post_template(
    connection: &mut PgConnection,
    template: &JournalTemplate,
    context: PostContext,
) -> Result<pg_ledger::PostResult, GovExecError> {
    let options = PostOptions::new(context).with_required_currency();
    pg_ledger::post_entry(connection, template, &options)
        .await
        .map_err(Into::into)
}

async fn post_template_with_options(
    connection: &mut PgConnection,
    template: &JournalTemplate,
    context: PostContext,
    purpose: pg_ledger::PostingPurpose,
    require_wallet_binding: bool,
) -> Result<pg_ledger::PostResult, GovExecError> {
    let mut options = PostOptions::new(context)
        .with_required_currency()
        .with_purpose(purpose);
    if require_wallet_binding {
        options = options.with_required_wallet_binding();
    }
    pg_ledger::post_entry(connection, template, &options)
        .await
        .map_err(Into::into)
}

fn negative(value: Decimal) -> Decimal {
    -value
}

async fn execute_adjustment(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let adjustment_id = parse_subject_uuid(
        input,
        "ADJUSTMENT_NOT_FOUND",
        "The adjustment does not exist",
    )?;
    // Serialize concurrent executions/finalizations of one adjustment and the attempt it
    // charges or refunds. The adjustment lock is taken before loading state; the attempt lock
    // is taken before loading the attempt so cap and commission reads see a stable row.
    sqlx::query("SELECT id FROM adjustments WHERE id = $1::uuid FOR UPDATE")
        .bind(adjustment_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(adjustment) = load_adjustment(connection, adjustment_id).await? else {
        return Err(GovExecError::not_found(
            "ADJUSTMENT_NOT_FOUND",
            "The adjustment does not exist",
        ));
    };
    if adjustment.state == "EXECUTED" {
        return Ok(GovExecResult {
            entity_id: Some(adjustment.id.to_string()),
            journal_entry_id: adjustment.journal_entry_id.map(|id| id.to_string()),
            idempotent: Some(true),
            ..GovExecResult::skipped("ADJUSTMENT_ALREADY_EXECUTED")
        });
    }
    if adjustment.state == "REJECTED" {
        return Ok(GovExecResult {
            entity_id: Some(adjustment.id.to_string()),
            idempotent: Some(true),
            ..GovExecResult::skipped("ADJUSTMENT_REJECTED")
        });
    }
    if adjustment.type_name == "REFUND" {
        // The TypeScript refuses with this exact code when the rail engine is not wired
        // (`claimRefundAdjustment`, `:2513-2519`). A refund is executed by the
        // `ADJUSTMENT_EXECUTION` job through the two public phases below.
        return Err(GovExecError::new(
            503,
            "REFUND_ENGINE_UNAVAILABLE",
            "The universal rail engine is not available to execute the gateway refund",
        ));
    }
    let amount = adjustment.amount;
    if amount <= Decimal::ZERO {
        return Err(GovExecError::new(
            400,
            "INVALID_LEDGER_AMOUNT",
            "The adjustment amount must be greater than zero",
        ));
    }
    let merchant_id = resolve_adjustment_merchant_id(connection, &adjustment).await?;
    let target_attempt_id: Option<Uuid> = match adjustment.source_attempt_id {
        Some(attempt_id) => Some(attempt_id),
        None => match adjustment.dispute_id {
            Some(dispute_id) => {
                sqlx::query_scalar("SELECT attempt_id FROM disputes WHERE id = $1::uuid")
                    .bind(dispute_id)
                    .fetch_optional(&mut *connection)
                    .await?
            }
            None => None,
        },
    };
    if let Some(attempt_id) = target_attempt_id {
        sqlx::query("SELECT id FROM payment_attempts WHERE id = $1::uuid FOR UPDATE")
            .bind(attempt_id)
            .fetch_optional(&mut *connection)
            .await?;
    }
    let source_attempt = match adjustment.source_attempt_id {
        Some(attempt_id) => load_attempt(connection, attempt_id).await?,
        None => None,
    };
    let dispute_attempt = if source_attempt.is_none() {
        match adjustment.dispute_id {
            Some(dispute_id) => {
                let attempt_id: Option<Uuid> =
                    sqlx::query_scalar("SELECT attempt_id FROM disputes WHERE id = $1::uuid")
                        .bind(dispute_id)
                        .fetch_optional(&mut *connection)
                        .await?;
                match attempt_id {
                    Some(attempt_id) => load_attempt(connection, attempt_id).await?,
                    None => None,
                }
            }
            None => None,
        }
    } else {
        None
    };
    let effective_attempt = source_attempt.as_ref().or(dispute_attempt.as_ref());
    let refundable_base = effective_attempt
        .map(|attempt| {
            attempt
                .settled_amount
                .unwrap_or(attempt.total_charged_amount)
                .max(Decimal::ZERO)
        })
        .unwrap_or(Decimal::ZERO);
    let mut commission = if adjustment.reverse_commission {
        effective_attempt
            .map(|attempt| {
                proportional_refund_commission(
                    attempt.platform_commission_amount,
                    amount,
                    refundable_base,
                )
            })
            .unwrap_or_default()
    } else {
        Decimal::ZERO
    };
    if adjustment.type_name == "CHARGEBACK" {
        if let Some(attempt) = effective_attempt {
            let early_dispute_status: Option<String> = match adjustment.dispute_id {
                Some(dispute_id) => {
                    sqlx::query_scalar("SELECT status::text FROM disputes WHERE id = $1::uuid")
                        .bind(dispute_id)
                        .fetch_optional(&mut *connection)
                        .await?
                }
                None => None,
            };
            let chargeback_won = input
                .outcome
                .map(|value| value.trim().eq_ignore_ascii_case("WON"))
                .unwrap_or(false)
                || early_dispute_status
                    .as_deref()
                    .is_some_and(|status| matches!(status, "WON" | "WITHDRAWN"));
            let prior_rows: Vec<(Decimal,)> = sqlx::query_as(
                "SELECT a.amount
                   FROM adjustments a
                   LEFT JOIN disputes d ON d.id = a.dispute_id
                  WHERE COALESCE(a.source_attempt_id, d.attempt_id) = $1::uuid
                    AND a.id <> $2::uuid
                    AND a.type IN ('REFUND', 'CHARGEBACK')
                    AND a.state IN ('PENDING_REVIEW', 'APPROVED', 'EXECUTING', 'EXECUTED')
                    AND (a.type = 'REFUND'
                         OR a.dispute_id IS NULL OR d.status IS NULL
                         OR d.status::text NOT IN ('WON', 'WITHDRAWN'))
                  ORDER BY a.created_at ASC, a.id ASC",
            )
            .bind(attempt.id)
            .bind(adjustment.id)
            .fetch_all(&mut *connection)
            .await?;
            let prior_recovered: Decimal = prior_rows.iter().map(|(prior,)| *prior).sum();
            if !chargeback_won
                && refundable_base > Decimal::ZERO
                && prior_recovered + amount > refundable_base
            {
                return Err(GovExecError::new(
                    409,
                    "ADJUSTMENT_EXCEEDS_REFUNDABLE_AMOUNT",
                    format!(
                        "The chargeback of {} exceeds the remaining unrefunded amount of {}",
                        money_fixed_4(amount),
                        money_fixed_4((refundable_base - prior_recovered).max(Decimal::ZERO))
                    ),
                ));
            }
            if adjustment.reverse_commission {
                let prior_commission = prior_commission_reversed(
                    &mut *connection,
                    attempt.id,
                    Some(adjustment.id),
                    attempt.platform_commission_amount,
                    refundable_base,
                )
                .await?;
                let remaining_commission =
                    (attempt.platform_commission_amount - prior_commission).max(Decimal::ZERO);
                commission = proportional_refund_commission(
                    attempt.platform_commission_amount,
                    amount,
                    refundable_base,
                )
                .min(remaining_commission);
            }
        }
    }
    let merchant_amount = amount - commission;
    if merchant_amount < Decimal::ZERO {
        return Err(GovExecError::conflict(
            "ADJUSTMENT_AMOUNT_INCONSISTENT",
            "The platform commission exceeds the adjustment amount",
        ));
    }
    let target_type = gl_account_type(connection, adjustment.target_gl_account_id).await?;
    let target_currency = gl_account_currency(connection, adjustment.target_gl_account_id).await?;
    let currency = effective_attempt
        .map(|attempt| attempt.currency().to_owned())
        .or(target_currency.clone())
        .unwrap_or_else(|| "LYD".to_owned());

    let mut template: JournalTemplate;
    let template_name: String;
    let mut dispute_outcome: Option<&'static str> = None;
    let mut purpose = pg_ledger::PostingPurpose::Normal;
    let mut require_wallet_binding = true;
    let mut wallet_override: Option<Uuid> = None;

    if adjustment.type_name == "WALLET_RECLASSIFICATION" {
        assert_finance_checker(connection, input.checker_user_id).await?;
        let source_gl_account_id = adjustment.source_gl_account_id.ok_or_else(|| {
            GovExecError::conflict(
                "RECLASSIFICATION_SOURCE_MISSING",
                "A wallet reclassification requires a source GL account",
            )
        })?;
        let original_entry_id = adjustment.original_journal_entry_id.ok_or_else(|| {
            GovExecError::conflict(
                "RECLASSIFICATION_ORIGINAL_ENTRY_MISSING",
                "A wallet reclassification requires the original journal entry id",
            )
        })?;
        if source_gl_account_id == adjustment.target_gl_account_id {
            return Err(GovExecError::conflict(
                "RECLASSIFICATION_SAME_ACCOUNT",
                "Source and target GL accounts must differ",
            ));
        }
        let source_row = sqlx::query(
            "SELECT account_type::text AS account_type, owner_id, trim(currency::text) AS currency
               FROM gl_accounts WHERE id = $1::uuid",
        )
        .bind(source_gl_account_id)
        .fetch_optional(&mut *connection)
        .await?
        .ok_or_else(|| {
            GovExecError::conflict(
                "GL_ACCOUNT_NOT_FOUND",
                "The source GL account does not exist",
            )
        })?;
        let target_row = sqlx::query(
            "SELECT g.account_type::text AS account_type, g.owner_id,
                    trim(g.currency::text) AS currency, g.lifecycle_status,
                    w.id AS wallet_id, w.merchant_id::text AS wallet_merchant_id,
                    trim(w.currency::text) AS wallet_currency, w.status::text AS wallet_status
               FROM gl_accounts g
               LEFT JOIN wallets w ON w.gl_account_id = g.id
              WHERE g.id = $1::uuid",
        )
        .bind(adjustment.target_gl_account_id)
        .fetch_optional(&mut *connection)
        .await?
        .ok_or_else(|| {
            GovExecError::conflict(
                "GL_ACCOUNT_NOT_FOUND",
                "The target GL account does not exist",
            )
        })?;
        let src_type: String = source_row.get("account_type");
        let tgt_type: String = target_row.get("account_type");
        let src_owner: Option<String> = source_row.get("owner_id");
        let tgt_owner: Option<String> = target_row.get("owner_id");
        let src_cur: String = source_row.get("currency");
        let tgt_cur: String = target_row.get("currency");
        let tgt_lifecycle: String = target_row.get("lifecycle_status");
        let tgt_wallet_id: Option<Uuid> = target_row.get("wallet_id");
        let tgt_wallet_status: Option<String> = target_row.get("wallet_status");
        if src_type != "MERCHANT_WALLET" || tgt_type != "MERCHANT_WALLET" {
            return Err(GovExecError::conflict(
                "GL_ACCOUNT_TYPE_MISMATCH",
                "Both source and target accounts of a wallet reclassification must be MERCHANT_WALLET",
            ));
        }
        if src_owner.is_none() || src_owner != tgt_owner {
            return Err(GovExecError::conflict(
                "GL_ACCOUNT_OWNER_MISMATCH",
                "Wallet reclassification must stay within the same merchant",
            ));
        }
        if src_cur != tgt_cur || tgt_cur != currency {
            return Err(GovExecError::conflict(
                "LEDGER_CURRENCY_MISMATCH",
                "Source account, target account, and transaction currencies must match",
            ));
        }
        if tgt_lifecycle != "ACTIVE"
            || tgt_wallet_id.is_none()
            || tgt_wallet_status.as_deref() == Some("CLOSED")
        {
            return Err(GovExecError::conflict(
                "RECLASSIFICATION_TARGET_INACTIVE",
                "Target wallet must be an active bound wallet",
            ));
        }
        // Revalidate immutable original evidence at execution time.
        let orig_lines = resolve_original_entry_lines(connection, original_entry_id).await?;
        let orig_credit: Decimal = orig_lines
            .iter()
            .filter(|line| {
                line.account_type == "MERCHANT_WALLET"
                    && line.direction == "CREDIT"
                    && line.gl_account_id == source_gl_account_id
            })
            .map(|line| line.amount)
            .sum();
        if orig_credit < amount {
            return Err(GovExecError::conflict(
                "RECLASSIFICATION_EVIDENCE_MISMATCH",
                "Original journal entry does not contain the requested credit on the source GL account",
            ));
        }
        let prior_reclass: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM adjustments
              WHERE id <> $1::uuid
                AND type = 'WALLET_RECLASSIFICATION'
                AND original_journal_entry_id = $2::uuid
                AND source_gl_account_id = $3::uuid
                AND state IN ('APPROVED', 'EXECUTING', 'EXECUTED')",
        )
        .bind(adjustment.id)
        .bind(original_entry_id)
        .bind(source_gl_account_id)
        .fetch_one(&mut *connection)
        .await?;
        if prior_reclass > 0 {
            return Err(GovExecError::conflict(
                "RECLASSIFICATION_ALREADY_EXISTS",
                "A reclassification already exists for this journal entry and source account",
            ));
        }
        if let Some(attempt_id) = adjustment.source_attempt_id {
            let intervening: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM adjustments
                  WHERE id <> $1::uuid
                    AND source_attempt_id = $2::uuid
                    AND type IN ('REFUND', 'CHARGEBACK')
                    AND state IN ('EXECUTING', 'EXECUTED')",
            )
            .bind(adjustment.id)
            .bind(attempt_id)
            .fetch_one(&mut *connection)
            .await?;
            if intervening > 0 {
                return Err(GovExecError::conflict(
                    "RECLASSIFICATION_EXPOSURE_CHANGED",
                    "An intervening refund or chargeback changed the payment exposure; re-evaluate before correcting",
                ));
            }
        }
        template = JournalTemplate::new(
            "ADJUSTMENT",
            adjustment.id.to_string(),
            format!(
                "Wallet reclassification from {} to {} (orig entry {})",
                source_gl_account_id, adjustment.target_gl_account_id, original_entry_id
            ),
            &currency,
        )
        .with_line(pg_ledger::LedgerLineTemplate::debit(
            amount,
            pg_ledger::AccountSelector::new(AccountType::MerchantWallet)
                .with_account_id(source_gl_account_id),
        ))
        .with_line(pg_ledger::LedgerLineTemplate::credit(
            amount,
            pg_ledger::AccountSelector::new(AccountType::MerchantWallet)
                .with_account_id(adjustment.target_gl_account_id),
        ));
        template_name = "WALLET_RECLASSIFICATION".to_owned();
        purpose = pg_ledger::PostingPurpose::HistoricalCorrection;
        require_wallet_binding = false;
    } else if adjustment.type_name == "CHARGEBACK" {
        // Only a human finance operator may authorise the money movement of a chargeback.
        assert_finance_checker(connection, input.checker_user_id).await?;
        let dispute = match adjustment.dispute_id {
            Some(dispute_id) => {
                sqlx::query("SELECT id, status::text AS status FROM disputes WHERE id = $1::uuid")
                    .bind(dispute_id)
                    .fetch_optional(&mut *connection)
                    .await?
            }
            None => None,
        };
        let from_payload = input
            .outcome
            .map(|outcome| outcome.trim().to_ascii_uppercase())
            .filter(|outcome| matches!(outcome.as_str(), "WON" | "LOST"))
            .map(|outcome| if outcome == "WON" { "WON" } else { "LOST" });
        let from_dispute = dispute.as_ref().and_then(|dispute| {
            let status: String = dispute.get("status");
            match status.as_str() {
                "WON" => Some("WON"),
                "LOST" | "EXPIRED" => Some("LOST"),
                _ => None,
            }
        });
        dispute_outcome = from_payload.or(from_dispute);
        let Some(outcome) = dispute_outcome else {
            let operator_case_id = open_operator_case(
                connection,
                "MANUAL_REVIEW",
                "P2",
                adjustment.source_attempt_id,
                Some(input.approval_id()),
                &format!(
                    "Chargeback adjustment {} has no dispute outcome yet",
                    adjustment.id
                ),
                72,
                input.now,
            )
            .await?;
            write_audit(
                connection,
                input,
                "ADJUSTMENT_HELD_FOR_REVIEW",
                "ADJUSTMENT",
                &adjustment.id.to_string(),
                Value::Null,
                json!({ "reason": "DISPUTE_OUTCOME_PENDING", "operatorCaseId": operator_case_id }),
                Some(input.approval_id()),
            )
            .await?;
            return Ok(GovExecResult {
                status: Some(crate::common::GovernanceOutcome::Held),
                reason: Some("DISPUTE_OUTCOME_PENDING".to_owned()),
                entity_id: Some(adjustment.id.to_string()),
                operator_case_id: operator_case_id.map(|id| id.to_string()),
                ..GovExecResult::default()
            });
        };

        // A missing merchant behaves like the TypeScript: no ceiling, no wallet balance.
        let merchant_uuid = merchant_id.unwrap_or_else(Uuid::nil);
        let ceiling = negative_balance_ceiling(connection, merchant_uuid).await?;
        let balance =
            merchant_wallet_balance(connection, merchant_uuid, Some(currency.as_str())).await?;
        let reserve_posted: Option<Uuid> = match dispute.as_ref().map(|row| row.get::<Uuid, _>("id")) {
            Some(dispute_id) => sqlx::query_scalar(
                "SELECT id FROM journal_entries WHERE ref_type = 'DISPUTE_OUTCOME' AND ref_id = $1 LIMIT 1",
            )
            .bind(dispute_id.to_string())
            .fetch_optional(&mut *connection)
            .await?,
            None => None,
        };
        // The TypeScript reads `settlementTarget`, not the ownership mode, for this branch.
        let merchant_direct = effective_attempt.map(|attempt| attempt.settlement_target.as_str())
            == Some("MERCHANT_DIRECT");
        let net_impact = if reserve_posted.is_some() {
            Decimal::ZERO
        } else {
            negative(merchant_amount)
        };
        let projected = balance + net_impact;
        if !merchant_direct && outcome == "LOST" && projected < negative(ceiling) {
            let operator_case_id = open_operator_case(
                connection,
                "HELD",
                "P1",
                adjustment.source_attempt_id,
                Some(input.approval_id()),
                &format!(
                    "Chargeback adjustment {} would take the wallet of {} to {}, below the ceiling of {}",
                    adjustment.id,
                    merchant_uuid,
                    money_fixed_4(projected),
                    money_fixed_4(ceiling)
                ),
                4,
                input.now,
            )
            .await?;
            write_audit(
                connection,
                input,
                "ADJUSTMENT_HELD_FOR_REVIEW",
                "ADJUSTMENT",
                &adjustment.id.to_string(),
                Value::Null,
                json!({
                    "reason": "NEGATIVE_BALANCE_CEILING_EXCEEDED",
                    "balance": money_fixed_4(balance),
                    "ceiling": money_fixed_4(ceiling),
                    "projected": money_fixed_4(projected),
                    "operatorCaseId": operator_case_id,
                }),
                Some(input.approval_id()),
            )
            .await?;
            return Ok(GovExecResult {
                status: Some(crate::common::GovernanceOutcome::Held),
                reason: Some("NEGATIVE_BALANCE_CEILING_EXCEEDED".to_owned()),
                entity_id: Some(adjustment.id.to_string()),
                operator_case_id: operator_case_id.map(|id| id.to_string()),
                ..GovExecResult::default()
            });
        }

        if merchant_direct {
            let reversal_commission = if outcome == "LOST" {
                commission
            } else {
                Decimal::ZERO
            };
            template = build_ledger_template(
                LedgerScenario::MerchantDirectConfirmation,
                &TemplateInput {
                    amount,
                    commission_amount: Some(reversal_commission),
                    merchant_amount: Some(amount - reversal_commission),
                    stage: Some(LedgerScenarioStage::Refund),
                    ..TemplateInput::default()
                },
                &currency,
            )?;
            template_name = "MERCHANT_DIRECT_CHARGEBACK".to_owned();
        } else if outcome == "WON" {
            if reserve_posted.is_none() {
                let operator_case_id = open_operator_case(
                    connection,
                    "MANUAL_REVIEW",
                    "P1",
                    adjustment.source_attempt_id,
                    Some(input.approval_id()),
                    &format!(
                        "Chargeback adjustment {} is WON but no intake reserve was posted",
                        adjustment.id
                    ),
                    4,
                    input.now,
                )
                .await?;
                return Ok(GovExecResult {
                    status: Some(crate::common::GovernanceOutcome::Held),
                    reason: Some("CHARGEBACK_RESERVE_MISSING".to_owned()),
                    entity_id: Some(adjustment.id.to_string()),
                    operator_case_id: operator_case_id.map(|id| id.to_string()),
                    ..GovExecResult::default()
                });
            }
            template = build_ledger_template(
                LedgerScenario::ChargebackWon,
                &TemplateInput {
                    amount,
                    commission_amount: Some(commission),
                    merchant_amount: Some(merchant_amount),
                    ..TemplateInput::default()
                },
                &currency,
            )?;
            template_name = "CHARGEBACK_WON".to_owned();
        } else if reserve_posted.is_some() {
            template = build_ledger_template(
                LedgerScenario::ChargebackReserveAndLost,
                &TemplateInput {
                    amount,
                    commission_amount: Some(commission),
                    merchant_amount: Some(merchant_amount),
                    stage: Some(LedgerScenarioStage::Lost),
                    ..TemplateInput::default()
                },
                &currency,
            )?;
            template_name = "CHARGEBACK_RESERVE_AND_LOST".to_owned();
        } else {
            template = build_ledger_template(
                LedgerScenario::ChargebackInsufficient,
                &TemplateInput {
                    amount,
                    commission_amount: Some(commission),
                    merchant_amount: Some(merchant_amount),
                    ..TemplateInput::default()
                },
                &currency,
            )?;
            template_name = "CHARGEBACK_INSUFFICIENT".to_owned();
        }
    } else if adjustment.type_name == "CORRECTION" {
        if target_type.as_deref() == Some("GATEWAY_FEE_ACCRUAL") {
            template = build_ledger_template(
                LedgerScenario::FeeVarianceTrueUp,
                &TemplateInput {
                    amount,
                    variance_amount: Some(amount),
                    ..TemplateInput::default()
                },
                &currency,
            )?;
            pin_line_account(
                &mut template,
                AccountType::GatewayFeeAccrual,
                adjustment.target_gl_account_id,
            );
            template_name = "FEE_VARIANCE_TRUE_UP".to_owned();
        } else if target_type.as_deref() == Some("MERCHANT_WALLET") {
            template = correction_wallet_template(amount, &currency)?;
            wallet_override = Some(adjustment.target_gl_account_id);
            template_name = "CORRECTION".to_owned();
        } else {
            return Err(GovExecError::conflict(
                "CORRECTION_TARGET_UNSUPPORTED",
                "A correction must target a merchant wallet or the gateway fee accrual",
            )
            .with_details(json!({
                "adjustmentId": adjustment.id.to_string(),
                "targetAccountType": target_type,
            })));
        }
    } else if adjustment.type_name == "MANUAL_DEBIT"
        || adjustment.type_name == "CASHOUT_SUBTRACTION"
    {
        if target_type.as_deref() != Some("MERCHANT_WALLET") {
            return Err(GovExecError::conflict(
                "ADJUSTMENT_TARGET_INVALID",
                "MANUAL_DEBIT and CASHOUT_SUBTRACTION must target a MERCHANT_WALLET account",
            ));
        }
        let merchant_uuid = merchant_id.ok_or_else(|| {
            GovExecError::conflict(
                "MERCHANT_WALLET_NOT_FOUND",
                "The target wallet has no merchant owner",
            )
        })?;
        // Serialize against concurrent cash-outs/debits and enforce negative-balance ceiling.
        pg_ledger::acquire_wallet_advisory_lock(connection, adjustment.target_gl_account_id)
            .await?;
        let ceiling = negative_balance_ceiling(connection, merchant_uuid).await?;
        let current_bal =
            pg_ledger::wallet_ledger_balance(connection, adjustment.target_gl_account_id).await?;
        if current_bal - amount < negative(ceiling) {
            return Err(GovExecError::conflict(
                "NEGATIVE_BALANCE_CEILING_EXCEEDED",
                "The debit would exceed the merchant's negative balance ceiling",
            ));
        }
        template = build_ledger_template(
            LedgerScenario::Cashout,
            &TemplateInput::amount(amount),
            &currency,
        )?;
        wallet_override = Some(adjustment.target_gl_account_id);
        template_name = "CASHOUT".to_owned();
    } else if adjustment.type_name == "MANUAL_CREDIT" {
        if target_type.as_deref() != Some("MERCHANT_WALLET") {
            return Err(GovExecError::conflict(
                "ADJUSTMENT_TARGET_INVALID",
                "MANUAL_CREDIT must target a MERCHANT_WALLET account",
            ));
        }
        template = build_ledger_template(
            LedgerScenario::InternalConfirmation,
            &TemplateInput {
                amount,
                commission_amount: Some(Decimal::ZERO),
                merchant_amount: Some(amount),
                ..TemplateInput::default()
            },
            &currency,
        )?;
        wallet_override = Some(adjustment.target_gl_account_id);
        template_name = "INTERNAL_CONFIRMATION".to_owned();
    } else {
        return Err(GovExecError::conflict(
            "ADJUSTMENT_TYPE_NOT_EXECUTABLE",
            format!(
                "The adjustment type '{}' cannot be executed",
                adjustment.type_name
            ),
        ));
    }

    // Every adjustment posting is keyed by the adjustment itself.
    template.ref_id = adjustment.id.to_string();
    if template.ref_type == "PAYMENT_ATTEMPT" {
        template.ref_type = "ADJUSTMENT".to_owned();
    }
    if adjustment.type_name != "WALLET_RECLASSIFICATION" {
        if wallet_override.is_none() {
            if adjustment.type_name == "CHARGEBACK"
                && target_type.as_deref() == Some("MERCHANT_WALLET")
            {
                wallet_override = Some(adjustment.target_gl_account_id);
            } else {
                wallet_override =
                    effective_attempt.and_then(|attempt| attempt.wallet_gl_account_id);
            }
        }
        if let Some(wallet_id) = wallet_override {
            // Verify original payment journal agreement before debiting a wallet on chargeback.
            if adjustment.type_name == "CHARGEBACK" {
                if let Some(entry_id) = effective_attempt.and_then(|a| a.ledger_entry_id) {
                    let orig_lines = resolve_original_entry_lines(connection, entry_id).await?;
                    let orig_wallet_ids: Vec<Uuid> = orig_lines
                        .iter()
                        .filter(|l| l.account_type == "MERCHANT_WALLET" && l.direction == "CREDIT")
                        .map(|l| l.gl_account_id)
                        .collect();
                    if orig_wallet_ids.len() == 1 && orig_wallet_ids[0] != wallet_id {
                        return Err(GovExecError::conflict(
                            "ORIGINAL_WALLET_MISMATCH_CORRECTION_REQUIRED",
                            "The original payment credited a different wallet GL account than the chargeback target; reclassify the payment before charging back",
                        ));
                    }
                }
                purpose = pg_ledger::PostingPurpose::Reversal;
                require_wallet_binding = false;
            }
            pin_line_account(&mut template, AccountType::MerchantWallet, wallet_id);
        }
    }
    let context = post_context(merchant_id, &currency, None);
    let posted = post_template_with_options(
        connection,
        &template,
        context,
        purpose,
        require_wallet_binding,
    )
    .await?;

    let transitioned = sqlx::query(
        "UPDATE adjustments SET state = 'EXECUTED', journal_entry_id = $2::uuid, updated_at = $3
          WHERE id = $1::uuid AND state = $4::\"AdjustmentState\"",
    )
    .bind(adjustment.id)
    .bind(posted.entry.id)
    .bind(input.now.naive_utc())
    .bind(&adjustment.state)
    .execute(&mut *connection)
    .await?;
    if transitioned.rows_affected() != 1 {
        return Err(GovExecError::conflict(
            "ADJUSTMENT_STATE_CHANGED",
            "The adjustment changed state concurrently",
        ));
    }

    if adjustment.type_name == "WALLET_RECLASSIFICATION" {
        if let Some(finding_id) = adjustment.finding_id {
            sqlx::query(
                "UPDATE financial_integrity_findings
                    SET status = 'CORRECTED',
                        correction_journal_entry_id = $2::uuid,
                        resolved_at = now(),
                        updated_at = now()
                  WHERE id = $1::uuid",
            )
            .bind(finding_id)
            .bind(posted.entry.id)
            .execute(&mut *connection)
            .await?;
        }
    }
    let _ = adjustment.reverses_adjustment_id;

    // A lost chargeback approved through the governance path must advance the attempt out of
    // DISPUTED and emit the same lifecycle/reversal events as the Sandbox chargeback path.
    if adjustment.type_name == "CHARGEBACK" && dispute_outcome == Some("LOST") {
        if let (Some(attempt), Some(dispute_id)) = (effective_attempt, adjustment.dispute_id) {
            let base = attempt
                .settled_amount
                .unwrap_or(attempt.total_charged_amount)
                .max(Decimal::ZERO);
            let recovered = sum_governance_refunds(connection, attempt.id, &["EXECUTED"]).await?;
            let next_status = if base > Decimal::ZERO && recovered >= base {
                "REFUNDED"
            } else {
                "PARTIALLY_REFUNDED"
            };
            sqlx::query(
                "UPDATE payment_attempts
                    SET status = $2::\"AttemptStatus\",
                        terminal_at = CASE WHEN $2 = 'REFUNDED' THEN COALESCE(terminal_at, $3)
                                           ELSE terminal_at END,
                        next_check_at = CASE WHEN $2 = 'REFUNDED' THEN NULL ELSE next_check_at END,
                        updated_at = $3
                  WHERE id = $1::uuid",
            )
            .bind(attempt.id)
            .bind(next_status)
            .bind(input.now.naive_utc())
            .execute(&mut *connection)
            .await?;
            enqueue_attempt_terminal_outbox(
                connection,
                attempt,
                next_status,
                "CHARGEBACK",
                input.now,
            )
            .await?;
            enqueue_outbox(
                connection,
                "payment.reversed",
                "DISPUTE",
                &dispute_id.to_string(),
                Some(attempt.merchant_id),
                json!({
                    "attemptId": attempt.id.to_string(),
                    "disputeId": dispute_id.to_string(),
                    "merchantId": attempt.merchant_id.to_string(),
                    "amount": money_fixed_4(amount),
                    "currency": attempt.currency,
                    "occurredAt": crate::support::iso_millis(input.now),
                    "dedupeKey": format!("payment.reversed:{dispute_id}"),
                }),
            )
            .await?;
        }
    }

    if let (Some(outcome), Some(dispute_id)) = (dispute_outcome, adjustment.dispute_id) {
        sqlx::query(
            "UPDATE disputes SET status = $2::\"DisputeStatus\", outcome_at = $3,
                                 adjustment_id = $4, updated_at = $3
              WHERE id = $1::uuid",
        )
        .bind(dispute_id)
        .bind(if outcome == "WON" { "WON" } else { "LOST" })
        .bind(input.now.naive_utc())
        .bind(adjustment.id)
        .execute(&mut *connection)
        .await?;
        enqueue_outbox(
            connection,
            "dispute.closed",
            "DISPUTE",
            &dispute_id.to_string(),
            merchant_id,
            json!({
                "disputeId": dispute_id.to_string(),
                "outcome": outcome,
                "amount": money_fixed_4(amount),
                "occurredAt": crate::support::iso_millis(input.now),
            }),
        )
        .await?;
    }

    write_audit(
        connection,
        input,
        "ADJUSTMENT_EXECUTED",
        "ADJUSTMENT",
        &adjustment.id.to_string(),
        json!({ "state": adjustment.state, "type": adjustment.type_name }),
        json!({
            "state": "EXECUTED",
            "type": adjustment.type_name,
            "template": template_name,
            "journalEntryId": posted.entry.id.to_string(),
            "amount": money_fixed_4(amount),
            "outcome": dispute_outcome,
        }),
        Some(input.approval_id()),
    )
    .await?;

    Ok(GovExecResult {
        status: Some(crate::common::GovernanceOutcome::Executed),
        entity_id: Some(adjustment.id.to_string()),
        template: Some(template_name),
        journal_entry_id: Some(posted.entry.id.to_string()),
        idempotent: Some(posted.idempotent),
        ..GovExecResult::default()
    })
}

/// A claimed refund: the gateway call happens between the two public phases.
#[derive(Debug, Clone)]
pub struct RefundClaim {
    pub adjustment_id: Uuid,
    pub attempt: AttemptSnapshot,
    pub amount: Decimal,
    pub merchant_id: Uuid,
}

/// The outcome of [`claim_refund_adjustment`].
///
/// The claimed variant is boxed: it owns the attempt snapshot, and the enum is matched once per
/// refund rather than stored.
#[derive(Debug, Clone)]
pub enum RefundClaimOutcome {
    Skipped(Box<GovExecResult>),
    InFlight(Box<GovExecResult>),
    Claimed(Box<RefundClaim>),
}

fn refund_skipped(adjustment: &AdjustmentRow, reason: &str) -> GovExecResult {
    GovExecResult {
        entity_id: Some(adjustment.id.to_string()),
        journal_entry_id: adjustment.journal_entry_id.map(|id| id.to_string()),
        idempotent: Some(true),
        ..GovExecResult::skipped(reason)
    }
}

fn refund_in_flight(adjustment: &AdjustmentRow) -> GovExecResult {
    GovExecResult {
        status: Some(crate::common::GovernanceOutcome::Held),
        reason: Some("REFUND_IN_FLIGHT".to_owned()),
        entity_id: Some(adjustment.id.to_string()),
        idempotent: Some(true),
        ..GovExecResult::default()
    }
}

/// `assertRefundAllowedByRail`: the pinned rail must support the refund and its window not expired.
async fn assert_refund_allowed_by_rail(
    connection: &mut PgConnection,
    attempt: &AttemptSnapshot,
    amount: Decimal,
    refundable_amount: Decimal,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), GovExecError> {
    let row = sqlx::query(
        "SELECT r.capabilities, r.refund_window_days, rr.scope
           FROM rails r
           LEFT JOIN rail_routes rr ON rr.id = $2::uuid
          WHERE r.id = $1::uuid",
    )
    .bind(attempt.rail_id)
    .bind(attempt.route_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(());
    };
    let capabilities: Value = row
        .try_get::<Option<Value>, _>("capabilities")?
        .unwrap_or(Value::Null);
    let refund_supported = capabilities
        .get("refund")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let partial_supported = capabilities
        .get("partial_refund")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if amount < refundable_amount {
        if !partial_supported {
            return Err(GovExecError::new(
                409,
                "PARTIAL_REFUND_NOT_SUPPORTED",
                "The pinned rail does not support partial refunds",
            )
            .with_details(json!({ "railId": attempt.rail_id.to_string() })));
        }
    } else if !refund_supported {
        return Err(GovExecError::new(
            409,
            "REFUND_NOT_SUPPORTED",
            "The pinned rail does not support refunds",
        )
        .with_details(json!({ "railId": attempt.rail_id.to_string() })));
    }
    let from_rail: Option<i32> = row.try_get("refund_window_days")?;
    let window_days = match from_rail {
        Some(days) if days >= 0 => Some(i64::from(days)),
        _ => {
            let scope: Value = row
                .try_get::<Option<Value>, _>("scope")?
                .unwrap_or(Value::Null);
            scope
                .get("refund_window_days")
                .or_else(|| scope.get("refundWindowDays"))
                .and_then(|value| {
                    value
                        .as_i64()
                        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
                })
                .filter(|days| *days >= 0)
        }
    };
    let Some(window_days) = window_days else {
        return Ok(());
    };
    let Some(base) = attempt.terminal_at else {
        return Ok(());
    };
    let deadline = base + chrono::Duration::days(window_days);
    if now.naive_utc() > deadline {
        return Err(GovExecError::new(
            409,
            "REFUND_WINDOW_EXPIRED",
            format!("The {window_days}-day refund window of the pinned rail has expired"),
        )
        .with_details(json!({
            "railId": attempt.rail_id.to_string(),
            "windowDays": window_days,
            "deadline": crate::commerce::iso_naive(deadline),
        })));
    }
    Ok(())
}

/// Phase 1 of an approved refund: verify the guards, lock the attempt, move the adjustment to
/// `EXECUTING` and commit (the caller's transaction ends here).
pub async fn claim_refund_adjustment(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    initial_attempt_id: Option<Uuid>,
) -> Result<RefundClaimOutcome, GovExecError> {
    let adjustment_id = parse_subject_uuid(
        input,
        "ADJUSTMENT_NOT_FOUND",
        "The adjustment does not exist",
    )?;
    // The attempt lock is the first statement of the claim transaction.
    let mut locked_attempt = match initial_attempt_id {
        Some(attempt_id) => lock_attempt(connection, attempt_id).await?,
        None => None,
    };
    let Some(adjustment) = load_adjustment(connection, adjustment_id).await? else {
        return Err(GovExecError::not_found(
            "ADJUSTMENT_NOT_FOUND",
            "The adjustment does not exist",
        ));
    };
    if adjustment.type_name != "REFUND" {
        return Err(GovExecError::conflict(
            "ADJUSTMENT_NOT_REFUND",
            "The adjustment is not a refund",
        ));
    }
    match adjustment.state.as_str() {
        "EXECUTED" => {
            return Ok(RefundClaimOutcome::Skipped(Box::new(refund_skipped(
                &adjustment,
                "ADJUSTMENT_ALREADY_EXECUTED",
            ))))
        }
        "REJECTED" => {
            return Ok(RefundClaimOutcome::Skipped(Box::new(refund_skipped(
                &adjustment,
                "ADJUSTMENT_REJECTED",
            ))))
        }
        "EXECUTING" => {
            return Ok(RefundClaimOutcome::InFlight(Box::new(refund_in_flight(
                &adjustment,
            ))))
        }
        _ => {}
    }
    let amount = adjustment.amount;
    if amount <= Decimal::ZERO {
        return Err(GovExecError::new(
            400,
            "INVALID_LEDGER_AMOUNT",
            "The adjustment amount must be greater than zero",
        ));
    }
    let Some(source_attempt_id) = adjustment.source_attempt_id else {
        return Err(GovExecError::conflict(
            "REFUND_ATTEMPT_REQUIRED",
            "A refund adjustment must point at the payment attempt that is refunded",
        ));
    };
    if locked_attempt.is_none() {
        locked_attempt = lock_attempt(connection, source_attempt_id).await?;
    }
    let Some(attempt) = locked_attempt else {
        return Err(GovExecError::not_found(
            "PAYMENT_ATTEMPT_NOT_FOUND",
            "The refunded payment attempt does not exist",
        ));
    };
    if !REFUNDABLE_ATTEMPT_STATUSES.contains(&attempt.status.as_str())
        || attempt.substatus.as_deref() == Some("AML_HOLD")
    {
        return Err(GovExecError::new(
            409,
            "REFUND_ATTEMPT_NOT_SETTLED",
            format!(
                "A refund needs a settled payment; the attempt is {}{}",
                attempt.status,
                if attempt.substatus.as_deref() == Some("AML_HOLD") {
                    " (AML hold)"
                } else {
                    ""
                }
            ),
        )
        .with_details(json!({
            "attemptId": attempt.id.to_string(),
            "status": attempt.status,
        })));
    }
    let refundable_amount = attempt
        .settled_amount
        .unwrap_or(attempt.total_charged_amount);
    assert_refund_allowed_by_rail(connection, &attempt, amount, refundable_amount, input.now)
        .await?;
    let prior_refunds =
        sum_governance_refunds(connection, attempt.id, &["EXECUTED", "EXECUTING"]).await?;
    if prior_refunds + amount > refundable_amount {
        let remaining = (refundable_amount - prior_refunds).max(Decimal::ZERO);
        return Err(GovExecError::new(
            409,
            "REFUND_EXCEEDS_SETTLED_AMOUNT",
            format!(
                "The refund of {} exceeds the unrefunded settled amount of {}",
                money_fixed_4(amount),
                money_fixed_4(remaining)
            ),
        )
        .with_details(json!({
            "attemptId": attempt.id.to_string(),
            "refundableAmount": money_fixed_4(refundable_amount),
            "alreadyRefunded": money_fixed_4(prior_refunds),
            "requestedAmount": money_fixed_4(amount),
        })));
    }
    let claimed = sqlx::query(
        "UPDATE adjustments SET state = 'EXECUTING', updated_at = $2
          WHERE id = $1::uuid AND state IN ('DRAFT', 'PENDING_REVIEW', 'APPROVED')",
    )
    .bind(adjustment.id)
    .bind(input.now.naive_utc())
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if claimed == 0 {
        let Some(current) = load_adjustment(connection, adjustment.id).await? else {
            return Err(GovExecError::not_found(
                "ADJUSTMENT_NOT_FOUND",
                "The adjustment does not exist",
            ));
        };
        return match current.state.as_str() {
            "EXECUTED" => Ok(RefundClaimOutcome::Skipped(Box::new(refund_skipped(
                &current,
                "ADJUSTMENT_ALREADY_EXECUTED",
            )))),
            "REJECTED" => Ok(RefundClaimOutcome::Skipped(Box::new(refund_skipped(
                &current,
                "ADJUSTMENT_REJECTED",
            )))),
            _ => Ok(RefundClaimOutcome::InFlight(Box::new(refund_in_flight(
                &current,
            )))),
        };
    }
    let merchant_id = resolve_adjustment_merchant_id(connection, &adjustment)
        .await?
        .ok_or_else(|| {
            GovExecError::conflict(
                "ADJUSTMENT_MERCHANT_UNRESOLVED",
                "The merchant of the adjustment could not be resolved",
            )
        })?;
    if gl_account_type(connection, adjustment.target_gl_account_id)
        .await?
        .as_deref()
        == Some("MERCHANT_WALLET")
    {
        let commission = if adjustment.reverse_commission {
            let prior_commission = prior_commission_reversed(
                &mut *connection,
                attempt.id,
                Some(adjustment.id),
                attempt.platform_commission_amount,
                refundable_amount,
            )
            .await?;
            let remaining =
                (attempt.platform_commission_amount - prior_commission).max(Decimal::ZERO);
            proportional_refund_commission(
                attempt.platform_commission_amount,
                amount,
                refundable_amount,
            )
            .min(remaining)
        } else {
            Decimal::ZERO
        };
        let merchant_amount = amount - commission;
        let ceiling = negative_balance_ceiling(connection, merchant_id).await?;
        let balance =
            merchant_wallet_balance(connection, merchant_id, Some(attempt.currency())).await?;
        let projected = balance - merchant_amount;
        if projected < negative(ceiling) {
            return Err(GovExecError::new(
                409,
                "REFUND_NEGATIVE_BALANCE_CEILING_EXCEEDED",
                "The refund would take the merchant wallet below its negative-balance ceiling",
            )
            .with_details(json!({
                "adjustmentId": adjustment.id.to_string(),
                "balance": money_fixed_4(balance),
                "ceiling": money_fixed_4(ceiling),
                "projected": money_fixed_4(projected),
            })));
        }
    }
    Ok(RefundClaimOutcome::Claimed(Box::new(RefundClaim {
        adjustment_id: adjustment.id,
        attempt,
        amount,
        merchant_id,
    })))
}

/// Phase 2b of an approved refund: the gateway may or may not have moved the money.
///
/// Port of `executeRefundAdjustment` (`GovernanceExecution.ts:2776-2813`). The adjustment stays
/// `EXECUTING` (it still counts against the refundable amount), the attempt is re-checked soon and
/// `ADJUSTMENT_REFUND_PENDING_RECONCILIATION` records the gateway answer. Reconciliation (the
/// `REFUND_INQUIRY` job, or the platform monitor when it is not enqueued) later books or rejects it
/// through [`finalize_refund_adjustment`] / [`crate::refund_inquiry`].
///
/// Nothing is booked here: a refund the gateway did not confirm is never posted.
#[allow(clippy::too_many_arguments)]
pub async fn mark_refund_pending_reconciliation(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    adjustment_id: Uuid,
    attempt_id: Uuid,
    amount: Decimal,
    gateway_status: &str,
    approval_request_id: Option<Uuid>,
    reconciliation_scheduled: bool,
) -> Result<GovExecResult, GovExecError> {
    // The TypeScript re-reads the adjustment and only records the marker while it is still
    // EXECUTING (`:2781-2784`): a refund that settled elsewhere meanwhile is left alone.
    if let Some(current) = load_adjustment(connection, adjustment_id).await? {
        if current.state == "EXECUTING" {
            if !reconciliation_scheduled {
                // No reconciliation scheduler: poll the attempt in a minute (`:2785-2790`).
                sqlx::query(
                    "UPDATE payment_attempts SET next_check_at = $2, updated_at = $3
                      WHERE id = $1::uuid",
                )
                .bind(attempt_id)
                .bind((input.now + chrono::Duration::minutes(1)).naive_utc())
                .bind(input.now.naive_utc())
                .execute(&mut *connection)
                .await?;
            }
            write_audit(
                connection,
                input,
                "ADJUSTMENT_REFUND_PENDING_RECONCILIATION",
                "ADJUSTMENT",
                &current.id.to_string(),
                json!({}),
                json!({
                    "state": "EXECUTING",
                    "gatewayStatus": gateway_status,
                    "attemptId": attempt_id.to_string(),
                    "amount": money_fixed_4(amount),
                }),
                approval_request_id,
            )
            .await?;
        }
    }
    let reason = if gateway_status.eq_ignore_ascii_case("FAILED") {
        "REFUND_GATEWAY_FAILED"
    } else {
        "REFUND_GATEWAY_UNKNOWN"
    };
    Ok(GovExecResult {
        status: Some(crate::common::GovernanceOutcome::Held),
        reason: Some(reason.to_owned()),
        entity_id: Some(adjustment_id.to_string()),
        ..GovExecResult::default()
    })
}

/// Phase 3 of an approved refund: re-read, post the refund journal, mark `EXECUTED` and audit.
pub async fn finalize_refund_adjustment(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    claim: &RefundClaim,
    gateway_status: &str,
    gateway_ownership_mode: Option<&str>,
) -> Result<GovExecResult, GovExecError> {
    finalize_refund_adjustment_with_approval(
        connection,
        input,
        claim,
        gateway_status,
        gateway_ownership_mode,
        Some(input.approval_id()),
    )
    .await
}

/// A merchant-direct refund with nothing to reverse has an empty template by design
/// (`MERCHANT_DIRECT_ZERO_COMMISSION`, `GovernanceExecution.ts:2702-2711`).
fn empty_refund_template_by_design(
    scenario: LedgerScenario,
    stage: Option<LedgerScenarioStage>,
    commission: Decimal,
) -> bool {
    scenario == LedgerScenario::MerchantDirectConfirmation
        && stage == Some(LedgerScenarioStage::Refund)
        && commission.is_zero()
}

/// The same phase 3 without an approval: the AUTO-20 reconciliation path books a refund the gateway
/// has since confirmed (`finalizeReconciledRefundAdjustment`). Its audit rows carry
/// `approval_request_id = NULL`, exactly like the TypeScript (`approvalRequestId: null`).
pub(crate) async fn finalize_refund_adjustment_with_approval(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    claim: &RefundClaim,
    gateway_status: &str,
    gateway_ownership_mode: Option<&str>,
    approval_request_id: Option<Uuid>,
) -> Result<GovExecResult, GovExecError> {
    sqlx::query("SELECT id FROM adjustments WHERE id = $1::uuid FOR UPDATE")
        .bind(claim.adjustment_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(adjustment) = load_adjustment(connection, claim.adjustment_id).await? else {
        return Err(GovExecError::not_found(
            "ADJUSTMENT_NOT_FOUND",
            "The adjustment does not exist",
        ));
    };
    if adjustment.state == "EXECUTED" {
        return Ok(refund_skipped(&adjustment, "ADJUSTMENT_ALREADY_EXECUTED"));
    }
    if adjustment.state == "REJECTED" {
        return Ok(refund_skipped(&adjustment, "ADJUSTMENT_REJECTED"));
    }
    let amount = adjustment.amount;
    sqlx::query("SELECT id FROM payment_attempts WHERE id = $1::uuid FOR UPDATE")
        .bind(claim.attempt.id)
        .fetch_optional(&mut *connection)
        .await?;
    let attempt = load_attempt(connection, claim.attempt.id)
        .await?
        .unwrap_or_else(|| claim.attempt.clone());
    let merchant_id = resolve_adjustment_merchant_id(connection, &adjustment)
        .await?
        .unwrap_or(claim.merchant_id);
    let refundable_gross = attempt
        .settled_amount
        .unwrap_or(attempt.total_charged_amount);
    let is_partial_refund = amount < refundable_gross;
    let commission = if adjustment.reverse_commission {
        let prior_commission = prior_commission_reversed(
            &mut *connection,
            attempt.id,
            Some(adjustment.id),
            attempt.platform_commission_amount,
            refundable_gross,
        )
        .await?;
        let remaining = (attempt.platform_commission_amount - prior_commission).max(Decimal::ZERO);
        proportional_refund_commission(attempt.platform_commission_amount, amount, refundable_gross)
            .min(remaining)
    } else {
        Decimal::ZERO
    };
    let merchant_amount = amount - commission;
    if merchant_amount < Decimal::ZERO {
        return Err(GovExecError::conflict(
            "ADJUSTMENT_AMOUNT_INCONSISTENT",
            "The platform commission exceeds the adjustment amount",
        ));
    }
    let target_type = gl_account_type(connection, adjustment.target_gl_account_id).await?;
    let from_suspense = target_type.as_deref() == Some("SUSPENSE");
    let wallet_override = if target_type.as_deref() == Some("MERCHANT_WALLET") {
        Some(adjustment.target_gl_account_id)
    } else {
        None
    };
    let ownership_mode = gateway_ownership_mode
        .map(str::to_owned)
        .unwrap_or_else(|| attempt.ownership_mode().to_owned());
    let (scenario, stage, label) = refund_scenario_for(Some(ownership_mode.as_str()));
    let (template_scenario, template_stage, template_label) = if from_suspense {
        (
            LedgerScenario::SuspenseRefund,
            None,
            "SUSPENSE_REFUND".to_owned(),
        )
    } else if is_partial_refund && scenario == LedgerScenario::FullRefund {
        (scenario, stage, "PARTIAL_REFUND".to_owned())
    } else {
        (scenario, stage, label.to_owned())
    };
    let currency = attempt.currency().to_owned();
    let mut template = match build_ledger_template(
        template_scenario,
        &TemplateInput {
            amount,
            commission_amount: Some(commission),
            merchant_amount: Some(merchant_amount),
            stage: template_stage,
            ..TemplateInput::default()
        },
        &currency,
    ) {
        Ok(template) => Some(template),
        // The one documented empty template: a merchant-direct refund with no commission to
        // reverse moves nothing on the ledger (the merchant refunds the payer from their own
        // gateway account). Any other `INVALID_JOURNAL_TEMPLATE` is a real defect and must fail
        // the finalize instead of silently marking the refund EXECUTED without a posting.
        Err(error)
            if error.code == "INVALID_JOURNAL_TEMPLATE"
                && empty_refund_template_by_design(
                    template_scenario,
                    template_stage,
                    commission,
                ) =>
        {
            None
        }
        Err(error) => return Err(error),
    };
    if let Some(template) = template.as_mut() {
        template.ref_id = adjustment.id.to_string();
        if template.ref_type == "PAYMENT_ATTEMPT" {
            template.ref_type = "ADJUSTMENT".to_owned();
        }
    }
    let posted = match template.as_mut() {
        None => None,
        Some(template) => {
            let original_lines = if let Some(entry_id) = attempt.ledger_entry_id {
                resolve_original_entry_lines(connection, entry_id).await?
            } else {
                Vec::new()
            };
            let wallet = match wallet_override {
                Some(wallet) => Some(wallet),
                None if from_suspense => None,
                None => Some(
                    resolve_merchant_wallet_gl_account(
                        connection,
                        merchant_id,
                        Some(attempt.id),
                        Some(currency.as_str()),
                    )
                    .await?,
                ),
            };
            // Verify refund target matches the exact account originally credited (preventing a
            // refund from debiting the innocent wallet after a misdirected payment posting).
            if from_suspense {
                let orig_suspense: Vec<Uuid> = original_lines
                    .iter()
                    .filter(|l| l.account_type == "SUSPENSE" && l.direction == "CREDIT")
                    .map(|l| l.gl_account_id)
                    .collect();
                if orig_suspense.len() == 1 && orig_suspense[0] != adjustment.target_gl_account_id {
                    return Err(GovExecError::conflict(
                        "ORIGINAL_WALLET_MISMATCH_CORRECTION_REQUIRED",
                        "The refund target SUSPENSE account does not match the original suspense credit",
                    ));
                }
                pin_line_account(
                    template,
                    AccountType::Suspense,
                    adjustment.target_gl_account_id,
                );
            } else if let Some(wallet_id) = wallet {
                let orig_wallets: Vec<Uuid> = original_lines
                    .iter()
                    .filter(|l| l.account_type == "MERCHANT_WALLET" && l.direction == "CREDIT")
                    .map(|l| l.gl_account_id)
                    .collect();
                if orig_wallets.len() == 1 && orig_wallets[0] != wallet_id {
                    return Err(GovExecError::conflict(
                        "ORIGINAL_WALLET_MISMATCH_CORRECTION_REQUIRED",
                        "The original payment credited a different wallet GL account than the refund target; reclassify the payment before refunding",
                    ));
                }
                pin_line_account(template, AccountType::MerchantWallet, wallet_id);
            }
            let context = refund_post_context(merchant_id, &currency, None, None);
            Some(
                post_template_with_options(
                    connection,
                    template,
                    context,
                    pg_ledger::PostingPurpose::Reversal,
                    false,
                )
                .await?,
            )
        }
    };
    let journal_entry_id = posted.as_ref().map(|posted| posted.entry.id);
    let transitioned = sqlx::query(
        "UPDATE adjustments SET state = 'EXECUTED', journal_entry_id = $2::uuid, updated_at = $3
          WHERE id = $1::uuid AND state = $4::\"AdjustmentState\"",
    )
    .bind(adjustment.id)
    .bind(journal_entry_id)
    .bind(input.now.naive_utc())
    .bind(&adjustment.state)
    .execute(&mut *connection)
    .await?;
    if transitioned.rows_affected() != 1 {
        return Err(GovExecError::conflict(
            "ADJUSTMENT_STATE_CHANGED",
            "The adjustment changed state concurrently",
        ));
    }

    if matches!(attempt.status.as_str(), "SUCCEEDED" | "PARTIALLY_REFUNDED") {
        let refundable = attempt
            .settled_amount
            .unwrap_or(attempt.total_charged_amount)
            .max(Decimal::ZERO);
        let executed = sum_governance_refunds(connection, attempt.id, &["EXECUTED"]).await?;
        let next_status = if refundable > Decimal::ZERO && executed >= refundable {
            "REFUNDED"
        } else {
            "PARTIALLY_REFUNDED"
        };
        sqlx::query(
            "UPDATE payment_attempts
                SET status = $2::\"AttemptStatus\",
                    terminal_at = CASE WHEN $2 = 'REFUNDED' THEN COALESCE(terminal_at, $3)
                                       ELSE terminal_at END,
                    next_check_at = CASE WHEN $2 = 'REFUNDED' THEN NULL ELSE next_check_at END,
                    updated_at = $3
              WHERE id = $1::uuid",
        )
        .bind(attempt.id)
        .bind(next_status)
        .bind(input.now.naive_utc())
        .execute(&mut *connection)
        .await?;
        if next_status != attempt.status.as_str() {
            enqueue_attempt_terminal_outbox(connection, &attempt, next_status, "REFUND", input.now)
                .await?;
        }
    }

    write_audit(
        connection,
        input,
        "ADJUSTMENT_EXECUTED",
        "ADJUSTMENT",
        &adjustment.id.to_string(),
        json!({ "state": "EXECUTING", "type": "REFUND" }),
        json!({
            "state": "EXECUTED",
            "type": "REFUND",
            "template": template_label,
            "journalEntryId": journal_entry_id.map(|id| id.to_string()),
            "amount": money_fixed_4(amount),
            "outcome": Value::Null,
            "gatewayStatus": gateway_status,
        }),
        approval_request_id,
    )
    .await?;
    Ok(GovExecResult {
        status: Some(crate::common::GovernanceOutcome::Executed),
        entity_id: Some(adjustment.id.to_string()),
        template: Some(template_label),
        journal_entry_id: journal_entry_id.map(|id| id.to_string()),
        idempotent: Some(
            posted
                .as_ref()
                .map(|posted| posted.idempotent)
                .unwrap_or(false),
        ),
        ..GovExecResult::default()
    })
}

// ---------------------------------------------------------------------------------------------
// adjustment rejection (the reject route's special branch)
// ---------------------------------------------------------------------------------------------

/// The ADJUSTMENT reject branch of `POST /approvals/:id/reject` (`api/internal/admin.ts:7523-7607`).
///
/// Claims `PENDING_REVIEW -> REJECTED` and, for a chargeback whose intake reserve was posted,
/// books the reserve back with `CHARGEBACK_WON`. Returns the reversal journal entry id.
pub async fn reject_adjustment_on(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    adjustment_subject_id: &str,
    reason: &str,
) -> Result<Option<Uuid>, GovExecError> {
    let adjustment_id = Uuid::parse_str(adjustment_subject_id).map_err(|_| {
        GovExecError::not_found("ADJUSTMENT_NOT_FOUND", "The adjustment does not exist")
    })?;
    let Some(adjustment) = load_adjustment(connection, adjustment_id).await? else {
        return Err(GovExecError::not_found(
            "ADJUSTMENT_NOT_FOUND",
            "The adjustment does not exist",
        ));
    };
    let prior_state = adjustment.state.clone();
    let claimed = sqlx::query(
        "UPDATE adjustments SET state = 'REJECTED', updated_at = $2
          WHERE id = $1::uuid AND state = 'PENDING_REVIEW'",
    )
    .bind(adjustment.id)
    .bind(input.now.naive_utc())
    .execute(&mut *connection)
    .await?
    .rows_affected();
    let mut reversal_journal_entry_id: Option<Uuid> = None;
    if claimed == 1 && adjustment.type_name == "CHARGEBACK" {
        if let (Some(dispute_id), Some(attempt_id)) =
            (adjustment.dispute_id, adjustment.source_attempt_id)
        {
            let reserve: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM journal_entries
                  WHERE ref_type = 'DISPUTE_OUTCOME' AND ref_id = $1 LIMIT 1",
            )
            .bind(dispute_id.to_string())
            .fetch_optional(&mut *connection)
            .await?;
            let attempt = load_attempt(connection, attempt_id).await?;
            if let (Some(reserve_entry_id), Some(attempt)) = (reserve, attempt) {
                if attempt.settlement_target != "MERCHANT_DIRECT" {
                    let reserve_lines =
                        resolve_original_entry_lines(connection, reserve_entry_id).await?;
                    let gateway_id: Option<Uuid> = sqlx::query_scalar(
                        "SELECT gateway_id FROM rail_routes WHERE id = $1::uuid",
                    )
                    .bind(attempt.route_id)
                    .fetch_optional(&mut *connection)
                    .await?;
                    let amount = adjustment.amount;
                    let refundable_gross = attempt
                        .settled_amount
                        .unwrap_or(attempt.total_charged_amount)
                        .max(Decimal::ZERO);
                    let commission = if adjustment.reverse_commission {
                        let prior_commission = prior_commission_reversed(
                            &mut *connection,
                            attempt.id,
                            Some(adjustment.id),
                            attempt.platform_commission_amount,
                            refundable_gross,
                        )
                        .await?;
                        let remaining = (attempt.platform_commission_amount - prior_commission)
                            .max(Decimal::ZERO);
                        proportional_refund_commission(
                            attempt.platform_commission_amount,
                            amount,
                            refundable_gross,
                        )
                        .min(remaining)
                    } else {
                        Decimal::ZERO
                    };
                    let merchant_amount = amount - commission;
                    let currency = attempt.currency().to_owned();
                    let mut template = build_ledger_template(
                        LedgerScenario::ChargebackWon,
                        &TemplateInput {
                            amount,
                            commission_amount: Some(commission),
                            merchant_amount: Some(merchant_amount),
                            ..TemplateInput::default()
                        },
                        &currency,
                    )?;
                    template.ref_id = adjustment.id.to_string();
                    // Pin exact accounts from the original reserve entry (falling back to the
                    // attempt's pinned wallet only if the reserve entry lacked a wallet line).
                    let reserve_account = reserve_lines
                        .iter()
                        .find(|l| l.account_type == "CHARGEBACK_RESERVE" && l.direction == "CREDIT")
                        .map(|l| l.gl_account_id);
                    if let Some(id) = reserve_account {
                        pin_line_account(&mut template, AccountType::ChargebackReserve, id);
                    }
                    let wallet_account = reserve_lines
                        .iter()
                        .find(|l| l.account_type == "MERCHANT_WALLET" && l.direction == "DEBIT")
                        .map(|l| l.gl_account_id)
                        .or(attempt.wallet_gl_account_id);
                    if let Some(id) = wallet_account {
                        pin_line_account(&mut template, AccountType::MerchantWallet, id);
                    } else {
                        return Err(GovExecError::conflict(
                            "MISSING_WALLET_GL_ACCOUNT",
                            "Cannot release chargeback reserve without the original merchant wallet GL account",
                        ));
                    }
                    let mut context = PostContext::new()
                        .with_currency(&currency)
                        .with_merchant(attempt.merchant_id.to_string())
                        .with_credential_set(attempt.credential_set_id)
                        .with_env(attempt.env.clone());
                    if let Some(gateway_id) = gateway_id.or(attempt.gateway_id) {
                        context = context.with_gateway(gateway_id);
                    }
                    let posted = post_template_with_options(
                        connection,
                        &template,
                        context,
                        pg_ledger::PostingPurpose::Reversal,
                        false,
                    )
                    .await?;
                    reversal_journal_entry_id = Some(posted.entry.id);
                    sqlx::query(
                        "UPDATE adjustments SET journal_entry_id = $2::uuid, updated_at = $3
                          WHERE id = $1::uuid",
                    )
                    .bind(adjustment.id)
                    .bind(posted.entry.id)
                    .bind(input.now.naive_utc())
                    .execute(&mut *connection)
                    .await?;
                }
            }
        }
    }
    write_audit(
        connection,
        input,
        "ADJUSTMENT_APPROVAL_REJECTED",
        "ADJUSTMENT",
        &adjustment.id.to_string(),
        json!({ "state": prior_state }),
        json!({
            "state": "REJECTED",
            "rejectionReason": reason,
            "reversalJournalEntryId": reversal_journal_entry_id.map(|id| id.to_string()),
        }),
        Some(input.approval_id()),
    )
    .await?;
    Ok(reversal_journal_entry_id)
}

// ---------------------------------------------------------------------------------------------
// Merchant-direct commission netting at cash-out (AUTO-21, decision D8)
// ---------------------------------------------------------------------------------------------

/// `OPEN_CASHOUT_STATES` (`lib/cashoutBalance.ts:14`): cash-outs that already reserve the balance.
pub const OPEN_CASHOUT_STATES: [&str; 2] = ["PENDING", "PROCESSING"];

/// `nettingRefPrefix` (`engine/ledger/commissionNetting.ts:30`).
#[must_use]
pub fn netting_ref_prefix(merchant_id: Uuid) -> String {
    format!("netting:{merchant_id}:")
}

/// `nettingRefId` (`engine/ledger/commissionNetting.ts:32`): one entry per merchant, run and
/// receivable account, so a repeated run of the same day (or the same cash-out) never nets twice.
#[must_use]
pub fn netting_ref_id(merchant_id: Uuid, run_key: &str, receivable_account_id: Uuid) -> String {
    format!(
        "{}{run_key}:{receivable_account_id}",
        netting_ref_prefix(merchant_id)
    )
}

/// `computeNettingAmount` (`engine/ledger/commissionNetting.ts:38`):
/// `min(receivable, max(0, wallet balance - open cash-outs))`, 4 dp, never negative.
#[must_use]
pub fn compute_netting_amount(
    receivable: Decimal,
    wallet_balance: Decimal,
    open_cashouts: Decimal,
) -> Decimal {
    if receivable <= Decimal::ZERO {
        return Decimal::ZERO;
    }
    let available = (wallet_balance - open_cashouts).max(Decimal::ZERO);
    receivable
        .min(available)
        .round_dp_with_strategy(4, RoundingStrategy::ToZero)
}

/// The netting decision for one receivable bucket (`commissionNetting.ts:233-244`): the bucket
/// still owes something, it is in the cash-out's currency, and this run key has not netted it yet.
///
/// The merchant's `commissionReceivableCeiling` is deliberately not consulted. The ceiling pauses
/// new merchant-direct attempts in the attempt guard (`pg-guard` → `CEILING_EXCEEDED_PAUSE`); a
/// collection at cash-out time must still take whatever the wallet can cover, otherwise a merchant
/// above the ceiling could never settle the receivable it owes.
#[must_use]
pub fn netting_is_due(
    requested_currency: &str,
    bucket_currency: &str,
    receivable: Decimal,
    already_posted: bool,
) -> bool {
    !already_posted
        && receivable > Decimal::ZERO
        && bucket_currency.trim() == requested_currency.trim()
}

/// The receivable movement attribution of `commissionNetting.ts:307-335`, scoped to one merchant
/// (`$1`) and one currency (`$2`).
///
/// `COMMISSION_RECEIVABLE` is debit-natural: a recognition (debit) adds to the receivable, a netting
/// or a refund reversal (credit) subtracts. Recognitions are attributed through the attempt the
/// journal entry names; refund reversals through the adjustment's source attempt; merchant-level
/// netting entries through the `netting:<merchantId>:` ref prefix.
const RECEIVABLE_MOVEMENT_SQL: &str = "\
WITH movement AS ( \
  SELECT jl.gl_account_id AS account_id, a.currency::text AS currency, \
         CASE WHEN jl.direction = 'DEBIT' THEN jl.amount ELSE -jl.amount END AS delta \
    FROM journal_lines jl \
    INNER JOIN gl_accounts a ON a.id = jl.gl_account_id \
    INNER JOIN journal_entries je ON je.id = jl.entry_id \
    INNER JOIN payment_attempts pa ON je.ref_id = pa.id::text \
   WHERE a.account_type = 'COMMISSION_RECEIVABLE' \
     AND je.ref_type IN ('PAYMENT_ATTEMPT', 'COMMISSION_NETTING') \
     AND pa.merchant_id = $1::uuid \
  UNION ALL \
  SELECT jl.gl_account_id, a.currency::text, \
         CASE WHEN jl.direction = 'DEBIT' THEN jl.amount ELSE -jl.amount END \
    FROM journal_lines jl \
    INNER JOIN gl_accounts a ON a.id = jl.gl_account_id \
    INNER JOIN journal_entries je ON je.id = jl.entry_id AND je.ref_type = 'ADJUSTMENT' \
    INNER JOIN adjustments adj ON je.ref_id = adj.id::text \
    INNER JOIN payment_attempts pa ON pa.id = adj.source_attempt_id \
   WHERE a.account_type = 'COMMISSION_RECEIVABLE' AND pa.merchant_id = $1::uuid \
  UNION ALL \
  SELECT jl.gl_account_id, a.currency::text, \
         CASE WHEN jl.direction = 'DEBIT' THEN jl.amount ELSE -jl.amount END \
    FROM journal_entries je \
    INNER JOIN journal_lines jl ON jl.entry_id = je.id \
    INNER JOIN gl_accounts a ON a.id = jl.gl_account_id \
   WHERE je.ref_type = 'COMMISSION_NETTING' \
     AND a.account_type = 'COMMISSION_RECEIVABLE' \
     AND starts_with(je.ref_id, 'netting:' || $1::text || ':') \
) \
SELECT account_id, currency, SUM(delta)::text AS receivable \
  FROM movement \
 WHERE ($2::text IS NULL OR trim(currency) = $2::text) \
 GROUP BY account_id, currency \
 ORDER BY account_id";

/// One receivable account of a merchant.
#[derive(Debug, Clone)]
struct ReceivableBucket {
    account_id: Uuid,
    currency: String,
    receivable: Decimal,
}

/// A decimal read from a `::text` projection; an unparseable value reads zero.
fn decimal_text(value: &str) -> Decimal {
    use std::str::FromStr;
    Decimal::from_str(value.trim()).unwrap_or_default()
}

async fn receivable_buckets(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    currency: Option<&str>,
) -> Result<Vec<ReceivableBucket>, GovExecError> {
    let rows = sqlx::query(RECEIVABLE_MOVEMENT_SQL)
        .bind(merchant_id)
        .bind(currency)
        .fetch_all(&mut *connection)
        .await?;
    let mut buckets = Vec::with_capacity(rows.len());
    for row in &rows {
        buckets.push(ReceivableBucket {
            account_id: row.try_get("account_id")?,
            currency: row.try_get("currency")?,
            receivable: decimal_text(&row.try_get::<String, _>("receivable")?),
        });
    }
    Ok(buckets)
}

/// `merchantReceivable` (`engine/ledger/commissionNetting.ts:377-387`): the receivable of one
/// merchant, optionally for one currency (what the PAUSE guard compares with the ceiling).
pub async fn merchant_receivable(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    currency: Option<&str>,
) -> Result<Decimal, GovExecError> {
    let buckets = receivable_buckets(connection, merchant_id, currency).await?;
    Ok(buckets.iter().map(|bucket| bucket.receivable).sum())
}

async fn receivable_for_account(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    receivable_account_id: Uuid,
    currency: &str,
) -> Result<Decimal, GovExecError> {
    let buckets = receivable_buckets(connection, merchant_id, Some(currency)).await?;
    Ok(buckets
        .into_iter()
        .find(|bucket| bucket.account_id == receivable_account_id)
        .map_or(Decimal::ZERO, |bucket| bucket.receivable))
}

/// `openCashoutTotal` (`lib/cashoutBalance.ts:62-70`): the reserved amount of a wallet.
async fn open_cashouts(
    connection: &mut PgConnection,
    wallet_id: Uuid,
) -> Result<Decimal, GovExecError> {
    let states: Vec<String> = OPEN_CASHOUT_STATES
        .iter()
        .map(|state| (*state).to_owned())
        .collect();
    let value: String = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount), 0)::text FROM cashout_requests \
          WHERE wallet_id = $1::uuid AND state::text = ANY($2::text[])",
    )
    .bind(wallet_id)
    .bind(states)
    .fetch_one(&mut *connection)
    .await?;
    Ok(decimal_text(&value))
}

async fn netting_entry_exists(
    connection: &mut PgConnection,
    ref_id: &str,
) -> Result<bool, GovExecError> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM journal_entries \
          WHERE ref_type = 'COMMISSION_NETTING'::\"JournalRefType\" AND ref_id = $1 LIMIT 1",
    )
    .bind(ref_id)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(id.is_some())
}

/// `ensureLedgerSystemActor` (`engine/ledger/ledgerAlerts.ts:67-91`): the canonical disabled system
/// user, found (and created) by its e-mail so the database assigns the UUID.
async fn ensure_system_actor(connection: &mut PgConnection) -> Result<Uuid, GovExecError> {
    if let Some(id) = sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE email = $1 LIMIT 1")
        .bind(SYSTEM_AUTOMATION_EMAIL)
        .fetch_optional(&mut *connection)
        .await?
    {
        return Ok(id);
    }
    sqlx::query(
        "INSERT INTO users (id, created_at, updated_at, email, role, authorities_map, app_scope_ids,
                            is_maker, is_checker, mfa_required, status)
         VALUES ($1, now(), now(), $2, 'OPERATOR', '{}'::jsonb, '[]'::jsonb, false, false, false,
                 'DISABLED')
         ON CONFLICT (email) DO NOTHING",
    )
    .bind(pg_types::new_v7())
    .bind(SYSTEM_AUTOMATION_EMAIL)
    .execute(&mut *connection)
    .await?;
    sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE email = $1 LIMIT 1")
        .bind(SYSTEM_AUTOMATION_EMAIL)
        .fetch_one(&mut *connection)
        .await
        .map_err(GovExecError::from)
}

/// `writeSystemAudit` (`engine/ledger/ledgerAlerts.ts:94-112`): one `audit_log` row as the system
/// actor, mirrored to the transactional audit outbox when a dedicated audit database exists.
#[allow(clippy::too_many_arguments)]
async fn write_system_audit(
    connection: &mut PgConnection,
    audit_outbox_enabled: bool,
    merchant_id: Option<Uuid>,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before_json: Value,
    after_json: Value,
) -> Result<(), GovExecError> {
    let actor_id = ensure_system_actor(connection).await?;
    let id = pg_types::new_v7();
    let now = Utc::now();
    sqlx::query(
        "INSERT INTO audit_log (id, created_at, updated_at, actor_id, role, action, entity_type,
                                entity_id, before_json, after_json, approval_request_id)
         VALUES ($1::uuid, $2, $3, $4::uuid, 'SYSTEM', $5, $6, $7, $8::jsonb, $9::jsonb, NULL)",
    )
    .bind(id)
    .bind(now.naive_utc())
    .bind(now.naive_utc())
    .bind(actor_id)
    .bind(action)
    .bind(entity_type)
    .bind(entity_id)
    .bind(before_json.clone())
    .bind(after_json.clone())
    .execute(&mut *connection)
    .await?;
    if audit_outbox_enabled {
        let audit = AuditContext {
            audit_outbox_enabled,
            merchant_id,
            email: None,
            request_id: None,
            client_ip: None,
            user_agent: None,
        };
        write_audit_outbox(
            connection,
            id,
            actor_id,
            "SYSTEM",
            &audit,
            action,
            entity_type,
            entity_id,
            before_json,
            after_json,
            None,
            now,
        )
        .await?;
    }
    Ok(())
}

/// One receivable account of a prepared cash-out netting.
#[derive(Debug, Clone)]
struct PendingNetting {
    ref_id: String,
    receivable_account_id: Uuid,
    receivable: Decimal,
}

/// `CashoutNettingInput` (`engine/ledger/commissionNetting.ts:201-207`).
#[derive(Debug, Clone)]
pub struct CashoutNettingInput {
    pub merchant_id: Uuid,
    pub wallet_id: Uuid,
    pub wallet_gl_account_id: Uuid,
    pub currency: String,
    pub cashout_id: Uuid,
}

/// `PreparedCashoutNetting` (`engine/ledger/commissionNetting.ts:209-217`).
///
/// The netting postings must be locked together with the cash-out's, before the wallet balance is
/// read; [`PreparedCashoutNetting::apply`] then nets with that balance under the lock. The
/// receivable is read again inside `apply` because another netting run (the daily worker or a
/// concurrent cash-out) may have collected part of it while this one waited.
#[derive(Debug, Clone)]
pub struct PreparedCashoutNetting {
    merchant_id: Uuid,
    wallet_id: Uuid,
    wallet_gl_account_id: Uuid,
    currency: String,
    cashout_id: Uuid,
    dry_run: bool,
    audit_outbox_enabled: bool,
    pending: Vec<PendingNetting>,
}

impl PreparedCashoutNetting {
    /// The netting postings whose shard rows must be locked in the same statement as the cash-out's
    /// (`lockTemplates`).
    pub fn lock_postings(&self) -> Result<Vec<(JournalTemplate, PostContext)>, GovExecError> {
        let mut postings = Vec::with_capacity(self.pending.len());
        for item in &self.pending {
            postings.push((
                self.netting_template(item, item.receivable)?,
                self.netting_context(item.receivable_account_id),
            ));
        }
        Ok(postings)
    }

    /// The receivable this preparation saw before the wallet lock (diagnostics only).
    #[must_use]
    pub fn receivable_total(&self) -> Decimal {
        self.pending.iter().map(|item| item.receivable).sum()
    }

    /// `apply` (`engine/ledger/commissionNetting.ts:248-292`): nets with the wallet balance read
    /// under the wallet lock and returns the amount netted.
    pub async fn apply(
        &self,
        connection: &mut PgConnection,
        wallet_balance: Decimal,
    ) -> Result<Decimal, GovExecError> {
        let open = open_cashouts(connection, self.wallet_id).await?;
        let mut available = (wallet_balance - open).max(Decimal::ZERO);
        let mut netted = Decimal::ZERO;
        let run_key = format!("cashout:{}", self.cashout_id);
        for item in &self.pending {
            let fresh = receivable_for_account(
                connection,
                self.merchant_id,
                item.receivable_account_id,
                &self.currency,
            )
            .await?;
            if fresh <= Decimal::ZERO {
                continue;
            }
            let amount = compute_netting_amount(fresh, available, Decimal::ZERO);
            if amount <= Decimal::ZERO {
                break;
            }
            let details = json!({
                "trigger": "CASHOUT",
                "runKey": run_key,
                "cashoutId": self.cashout_id.to_string(),
                "currency": self.currency,
                "receivableAccountId": item.receivable_account_id.to_string(),
                "walletId": self.wallet_id.to_string(),
                "receivable": money_fixed_4(fresh),
                "walletBalance": money_fixed_4(wallet_balance),
                "openCashouts": money_fixed_4(open),
                "amount": money_fixed_4(amount),
                "remainder": money_fixed_4(fresh - amount),
            });
            if self.dry_run {
                let after = with_fields(details, json!({ "dryRun": true }));
                write_system_audit(
                    connection,
                    self.audit_outbox_enabled,
                    Some(self.merchant_id),
                    "COMMISSION_NETTING_PROPOSED",
                    "MERCHANT",
                    &self.merchant_id.to_string(),
                    json!({}),
                    after,
                )
                .await?;
                available -= amount;
                continue;
            }
            let template = self.netting_template(item, amount)?;
            let posted = pg_ledger::post_entry(
                connection,
                &template,
                &PostOptions::from_env(self.netting_context(item.receivable_account_id))?,
            )
            .await?;
            if !posted.created {
                continue;
            }
            let after = with_fields(
                details,
                json!({ "journalEntryId": posted.entry.id.to_string() }),
            );
            write_system_audit(
                connection,
                self.audit_outbox_enabled,
                Some(self.merchant_id),
                "COMMISSION_NETTED",
                "MERCHANT",
                &self.merchant_id.to_string(),
                json!({ "receivable": money_fixed_4(fresh) }),
                after,
            )
            .await?;
            available -= amount;
            netted += amount;
        }
        Ok(netted)
    }

    /// `nettingTemplate` (`engine/ledger/commissionNetting.ts:106-110`): the NETTING stage of
    /// `MERCHANT_DIRECT_CONFIRMATION` (`Dr MERCHANT_WALLET / Cr COMMISSION_RECEIVABLE`).
    fn netting_template(
        &self,
        item: &PendingNetting,
        amount: Decimal,
    ) -> Result<JournalTemplate, GovExecError> {
        let mut template = build_ledger_template(
            LedgerScenario::MerchantDirectConfirmation,
            &TemplateInput {
                amount,
                commission_amount: Some(amount),
                merchant_amount: Some(amount),
                stage: Some(LedgerScenarioStage::Netting),
                ..TemplateInput::default()
            },
            &self.currency,
        )?;
        template.ref_id = item.ref_id.clone();
        Ok(template)
    }

    /// `nettingContext` (`engine/ledger/commissionNetting.ts:112-116`).
    fn netting_context(&self, receivable_account_id: Uuid) -> PostContext {
        let mut accounts = HashMap::new();
        accounts.insert(AccountType::MerchantWallet, self.wallet_gl_account_id);
        accounts.insert(AccountType::CommissionReceivable, receivable_account_id);
        PostContext {
            accounts,
            merchant_id: Some(self.merchant_id.to_string()),
            gateway_id: None,
            credential_set_id: None,
            env: None,
            currency: Some(self.currency.clone()),
        }
    }
}

/// `createCashoutCommissionNetting(...).prepare` (`engine/ledger/commissionNetting.ts:231-246`).
///
/// Returns `None` when the merchant owes nothing in `currency` or every netting of this cash-out is
/// already posted. `dry_run` audits `COMMISSION_NETTING_PROPOSED` instead of posting, exactly like
/// `COMMISSION_NETTING_DRY_RUN` (default `true` in TypeScript).
pub async fn prepare_cashout_netting(
    connection: &mut PgConnection,
    input: &CashoutNettingInput,
    dry_run: bool,
    audit_outbox_enabled: bool,
) -> Result<Option<PreparedCashoutNetting>, GovExecError> {
    let run_key = format!("cashout:{}", input.cashout_id);
    let buckets =
        receivable_buckets(connection, input.merchant_id, Some(input.currency.as_str())).await?;
    let mut pending = Vec::new();
    for bucket in buckets {
        let ref_id = netting_ref_id(input.merchant_id, &run_key, bucket.account_id);
        let already_posted = netting_entry_exists(connection, &ref_id).await?;
        if !netting_is_due(
            &input.currency,
            &bucket.currency,
            bucket.receivable,
            already_posted,
        ) {
            continue;
        }
        pending.push(PendingNetting {
            ref_id,
            receivable_account_id: bucket.account_id,
            receivable: bucket.receivable,
        });
    }
    if pending.is_empty() {
        return Ok(None);
    }
    Ok(Some(PreparedCashoutNetting {
        merchant_id: input.merchant_id,
        wallet_id: input.wallet_id,
        wallet_gl_account_id: input.wallet_gl_account_id,
        currency: input.currency.clone(),
        cashout_id: input.cashout_id,
        dry_run,
        audit_outbox_enabled,
        pending,
    }))
}

/// The result of [`net_commission_before_cashout`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CashoutNettingOutcome {
    /// The wallet ledger balance read under the debit lock, before the netting (credit positive).
    pub wallet_balance: Decimal,
    /// The amount collected from the merchant-direct commission receivable. Zero when nothing was
    /// owed, the wallet had no balance the open cash-outs do not reserve, or the run is a dry run.
    pub netted: Decimal,
    /// The receivable the preparation saw before the wallet lock (diagnostics only).
    pub receivable_before: Decimal,
    /// `true` when the netting only audited `COMMISSION_NETTING_PROPOSED` and posted nothing.
    pub dry_run: bool,
}

impl CashoutNettingOutcome {
    /// What the wallet still holds once the netting has collected: what the payout may spend
    /// without touching an open cash-out's reservation (`balance.minus(netted)` in `executeCashout`).
    #[must_use]
    pub fn available_after_netting(&self) -> Decimal {
        self.wallet_balance - self.netted
    }
}

/// Lock the wallet, read its balance and net the merchant-direct commission receivable before a
/// cash-out payout (`executeCashout` `GovernanceExecution.ts:3386-3436` plus
/// `createCashoutCommissionNetting(...).prepare/apply` `commissionNetting.ts:231-292`).
///
/// This is the ONE netting-before-cash-out sequence, so the admin process route and any other
/// cash-out executor (the sandbox path) share exactly the TypeScript order:
///
/// 1. prepare the netting **unlocked**: which receivable accounts still owe, and which
///    `netting:<merchantId>:cashout:<cashoutId>:<accountId>` keys this run has already posted;
/// 2. take the wallet debit advisory lock (`pg_ledger::acquire_wallet_advisory_lock`);
/// 3. lock, in ONE statement and the global `(account, shard)` order, the shard rows of the cash-out
///    posting AND every netting posting (`lock_shards_for_many`), so a confirmation/refund cannot
///    slip between the check and the debits;
/// 4. read the wallet balance under those locks;
/// 5. net with that balance, protecting the open cash-outs that already reserve it (the cash-out
///    being approved is `PROCESSING` and therefore among them).
///
/// The caller's transaction must already have claimed the cash-out (`PROCESSING`) and must post the
/// payout only after this returns, because the netting and the payout share the locks and commit
/// together. `enabled = false` reproduces the pre-netting behaviour (lock + balance only), and
/// `dry_run = true` only audits `COMMISSION_NETTING_PROPOSED` (`COMMISSION_NETTING_DRY_RUN`, the TS
/// default).
pub async fn net_commission_before_cashout(
    connection: &mut PgConnection,
    cashout_posting: (&JournalTemplate, &PostContext),
    input: &CashoutNettingInput,
    enabled: bool,
    dry_run: bool,
    audit_outbox_enabled: bool,
) -> Result<CashoutNettingOutcome, GovExecError> {
    let prepared = if enabled {
        prepare_cashout_netting(connection, input, dry_run, audit_outbox_enabled).await?
    } else {
        None
    };
    let netting_postings = match &prepared {
        Some(plan) => plan.lock_postings()?,
        None => Vec::new(),
    };
    pg_ledger::acquire_wallet_advisory_lock(connection, input.wallet_gl_account_id).await?;
    let mut postings: Vec<(&JournalTemplate, &PostContext)> =
        Vec::with_capacity(1 + netting_postings.len());
    postings.push(cashout_posting);
    for (template, context) in &netting_postings {
        postings.push((template, context));
    }
    pg_ledger::lock_shards_for_many(connection, &postings, None).await?;
    let wallet_balance =
        pg_ledger::wallet_ledger_balance(connection, input.wallet_gl_account_id).await?;
    let mut outcome = CashoutNettingOutcome {
        wallet_balance,
        netted: Decimal::ZERO,
        receivable_before: Decimal::ZERO,
        dry_run,
    };
    if let Some(plan) = &prepared {
        outcome.receivable_before = plan.receivable_total();
        outcome.netted = plan.apply(connection, wallet_balance).await?;
    }
    Ok(outcome)
}

/// `{ ...details, ...extra }` (a small local helper so the audit payload keeps the TypeScript key
/// order).
fn with_fields(mut value: Value, extra: Value) -> Value {
    if let (Some(target), Some(source)) = (value.as_object_mut(), extra.as_object()) {
        for (key, entry) in source {
            target.insert(key.clone(), entry.clone());
        }
    }
    value
}

// ---------------------------------------------------------------------------------------------
// AML cases
// ---------------------------------------------------------------------------------------------

struct AmlCaseRow {
    id: Uuid,
    subject_type: String,
    subject_id: String,
    severity: String,
    status: String,
    hold_journal_entry_id: Option<Uuid>,
}

/// The resolved money an AML hold carries.
#[derive(Debug, Clone, Copy)]
struct AmlHoldAmounts {
    amount: Decimal,
    commission: Decimal,
    merchant_amount: Decimal,
    escrowed: bool,
    hold_account_id: Option<Uuid>,
}

/// Parse an AML case action strictly; missing, non-string, empty, or unknown values fail closed
/// so a malformed approval payload can never silently release held funds.
fn aml_action(payload: &Value) -> Result<pg_domain_gov::AmlCaseAction, GovExecError> {
    let raw = payload.get("action").and_then(Value::as_str);
    pg_domain_gov::AmlCaseAction::parse_wire(raw).ok_or_else(|| {
        GovExecError::conflict(
            "AML_CASE_ACTION_INVALID",
            "The AML case approval must specify a valid action (HOLD, RELEASE, REJECT, or ESCALATE)",
        )
    })
}

/// `slaHoursForSeverity`.
fn sla_hours_for_severity(severity: &str) -> i64 {
    match severity {
        "CRITICAL" => 4,
        "HIGH" => 24,
        "MEDIUM" => 72,
        _ => 120,
    }
}

/// `resolveAmlHoldAmounts`: the authoritative amount is the AML_HOLD credit of the hold entry.
async fn resolve_aml_hold_amounts(
    connection: &mut PgConnection,
    aml_case: &AmlCaseRow,
    attempt: Option<&AttemptSnapshot>,
    require_escrow: bool,
) -> Result<AmlHoldAmounts, GovExecError> {
    let mut hold_entry_id = aml_case.hold_journal_entry_id;
    let hold_entry: Option<(Uuid, NaiveDateTime)> = match hold_entry_id {
        Some(entry_id) => {
            sqlx::query_as::<_, (Uuid, NaiveDateTime)>(
                "SELECT id, created_at FROM journal_entries WHERE id = $1::uuid",
            )
            .bind(entry_id)
            .fetch_optional(&mut *connection)
            .await?
        }
        None => match attempt {
            Some(attempt) => {
                sqlx::query_as::<_, (Uuid, NaiveDateTime)>(
                    "SELECT id, created_at FROM journal_entries
                  WHERE ref_type = 'PAYMENT_ATTEMPT' AND ref_id = $1 LIMIT 1",
                )
                .bind(attempt.id.to_string())
                .fetch_optional(&mut *connection)
                .await?
            }
            None => None,
        },
    };
    if let Some((entry_id, _)) = hold_entry {
        hold_entry_id = Some(entry_id);
    }
    let mut held = Decimal::ZERO;
    let mut hold_account_id: Option<Uuid> = None;
    if let (Some(entry_id), Some((_, created_at))) = (hold_entry_id, hold_entry) {
        let from = created_at - chrono::Duration::minutes(5);
        let to = created_at + chrono::Duration::minutes(5);
        let rows = sqlx::query(
            "SELECT jl.gl_account_id, jl.amount FROM journal_lines jl
               JOIN gl_accounts ga ON ga.id = jl.gl_account_id
              WHERE jl.entry_id = $1::uuid AND ga.account_type = 'AML_HOLD'
                AND jl.direction = 'CREDIT' AND jl.created_at BETWEEN $2 AND $3",
        )
        .bind(entry_id)
        .bind(from)
        .bind(to)
        .fetch_all(&mut *connection)
        .await?;
        for row in rows {
            if hold_account_id.is_none() {
                hold_account_id = Some(row.get("gl_account_id"));
            }
            held += row.get::<Decimal, _>("amount");
        }
    }
    if require_escrow && held <= Decimal::ZERO {
        return Err(GovExecError::conflict(
            "AML_HOLD_CAPTURE_NOT_VERIFIED",
            "The held payment has no verified gateway capture (no AML_HOLD escrow), so it cannot be released",
        ));
    }
    let amount = if held > Decimal::ZERO {
        held
    } else {
        attempt
            .map(|attempt| attempt.total_charged_amount)
            .unwrap_or_default()
    };
    if amount <= Decimal::ZERO {
        return Err(GovExecError::conflict(
            "AML_HOLD_AMOUNT_UNRESOLVED",
            "The held amount of the AML case could not be resolved",
        ));
    }
    let commission = attempt
        .map(|attempt| attempt.platform_commission_amount)
        .unwrap_or_default();
    let merchant_amount = amount - commission;
    if merchant_amount < Decimal::ZERO {
        return Err(GovExecError::conflict(
            "AML_HOLD_AMOUNT_INCONSISTENT",
            "The platform commission exceeds the held amount",
        ));
    }
    Ok(AmlHoldAmounts {
        amount,
        commission,
        merchant_amount,
        escrowed: held > Decimal::ZERO,
        hold_account_id,
    })
}

/// `commitAmlLinkSlot`: consumes the reserved slot of a released hold (unconditional increment).
async fn commit_aml_link_slot(
    connection: &mut PgConnection,
    link_id: Uuid,
    now: NaiveDateTime,
) -> Result<(), GovExecError> {
    sqlx::query(
        "UPDATE payment_links
            SET state = CASE
                  WHEN infinite_use = false AND confirmed_count + 1 >= use_count THEN 'COMPLETED'
                  ELSE state
                END,
                confirmed_count = confirmed_count + 1,
                active_locked_count = GREATEST(0, active_locked_count - 1),
                updated_at = $2
          WHERE id = $1::uuid",
    )
    .bind(link_id)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// `releaseAmlLinkSlot`: gives the reservation of a voided hold back.
async fn release_aml_link_slot(
    connection: &mut PgConnection,
    link_id: Uuid,
    now: NaiveDateTime,
) -> Result<(), GovExecError> {
    sqlx::query(
        "UPDATE payment_links
            SET active_locked_count = GREATEST(0, active_locked_count - 1), updated_at = $2
          WHERE id = $1::uuid",
    )
    .bind(link_id)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// `finalizeAmlAttempt`: the `terminal_at IS NULL` claim makes the transition single-writer.
async fn finalize_aml_attempt(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    attempt: &AttemptSnapshot,
    status: &str,
    ledger_entry_id: Option<Uuid>,
    is_release: bool,
) -> Result<bool, GovExecError> {
    let substatus = if is_release {
        "AML_RELEASED"
    } else {
        "AML_VOID"
    };
    let updated = sqlx::query(
        "UPDATE payment_attempts
            SET status = $2::\"AttemptStatus\", substatus = $3, terminal_at = $4,
                next_check_at = NULL, ledger_entry_id = COALESCE($5::uuid, ledger_entry_id),
                updated_at = $4
          WHERE id = $1::uuid AND terminal_at IS NULL",
    )
    .bind(attempt.id)
    .bind(status)
    .bind(substatus)
    .bind(input.now.naive_utc())
    .bind(ledger_entry_id)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if updated == 0 {
        return Ok(false);
    }
    if status == "SUCCEEDED" {
        commit_aml_link_slot(connection, attempt.link_id, input.now.naive_utc()).await?;
    } else {
        release_aml_link_slot(connection, attempt.link_id, input.now.naive_utc()).await?;
    }
    enqueue_attempt_terminal_outbox(connection, attempt, status, substatus, input.now).await?;
    Ok(true)
}

async fn execute_aml_case(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let aml_case_id =
        parse_subject_uuid(input, "AML_CASE_NOT_FOUND", "The AML case does not exist")?;
    let row = sqlx::query(
        "SELECT id, subject_type::text AS subject_type, subject_id, severity::text AS severity,
                status::text AS status, hold_journal_entry_id
           FROM aml_cases WHERE id = $1::uuid FOR UPDATE",
    )
    .bind(aml_case_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Err(GovExecError::not_found(
            "AML_CASE_NOT_FOUND",
            "The AML case does not exist",
        ));
    };
    let aml_case = AmlCaseRow {
        id: row.get("id"),
        subject_type: row.get("subject_type"),
        subject_id: row.get("subject_id"),
        severity: row.get("severity"),
        status: row.get("status"),
        hold_journal_entry_id: row.get("hold_journal_entry_id"),
    };
    if matches!(aml_case.status.as_str(), "RELEASED" | "REJECTED_VOID") {
        return Ok(GovExecResult::executed_idempotent(aml_case.id.to_string())
            .with_reason("AML_CASE_ALREADY_RESOLVED"));
    }
    let attempt = if aml_case.subject_type == "PAYMENT_ATTEMPT" {
        match Uuid::parse_str(&aml_case.subject_id) {
            Ok(attempt_id) => load_attempt(connection, attempt_id).await?,
            Err(_) => None,
        }
    } else {
        None
    };
    let merchant_direct = attempt
        .as_ref()
        .map(|attempt| attempt.settlement_target == "MERCHANT_DIRECT")
        .unwrap_or(false);
    let action = aml_action(&input.approval.payload_diff_json)?;
    let target_status = action.target_status().as_str();
    if action.resolves_the_case() {
        let claimed = sqlx::query(
            "UPDATE aml_cases SET status = $2::\"AmlCaseStatus\", updated_at = $3
              WHERE id = $1::uuid AND status = $4::\"AmlCaseStatus\"",
        )
        .bind(aml_case.id)
        .bind(target_status)
        .bind(input.now.naive_utc())
        .bind(&aml_case.status)
        .execute(&mut *connection)
        .await?
        .rows_affected();
        if claimed == 0 {
            return Ok(GovExecResult::executed_idempotent(aml_case.id.to_string())
                .with_reason("AML_CASE_ALREADY_RESOLVED"));
        }
    }

    let mut journal_entry_id: Option<Uuid> = None;
    let mut template: Option<&'static str> = None;
    let mut posting_reason: Option<&'static str> = None;
    match action {
        pg_domain_gov::AmlCaseAction::Escalate => posting_reason = Some("ESCALATED_TO_STR"),
        pg_domain_gov::AmlCaseAction::Hold => posting_reason = Some("FROZEN_WITHOUT_POSTING"),
        _ => {
            if merchant_direct {
                posting_reason = Some("CASE_ONLY_NO_POSTING");
            } else {
                let amounts = resolve_aml_hold_amounts(
                    connection,
                    &aml_case,
                    attempt.as_ref(),
                    action == pg_domain_gov::AmlCaseAction::Release,
                )
                .await?;
                let Some(attempt) = attempt.as_ref() else {
                    return Err(GovExecError::conflict(
                        "AML_CASE_MERCHANT_UNRESOLVED",
                        "The merchant of the held payment could not be resolved, so the hold cannot be released",
                    ));
                };
                if action == pg_domain_gov::AmlCaseAction::Reject && !amounts.escrowed {
                    posting_reason = Some("NO_CAPTURE_NOTHING_TO_VOID");
                } else {
                    let currency = attempt.currency().to_owned();
                    let wallet = resolve_merchant_wallet_gl_account(
                        connection,
                        attempt.merchant_id,
                        Some(attempt.id),
                        Some(currency.as_str()),
                    )
                    .await?;
                    let gateway_fee_amount = attempt
                        .fee_accrual()
                        .then_some(attempt.gateway_fee_amount)
                        .flatten();
                    let mut journal = match action {
                        pg_domain_gov::AmlCaseAction::Release => build_ledger_template(
                            LedgerScenario::AmlHoldAndRelease,
                            &TemplateInput {
                                amount: amounts.amount,
                                commission_amount: Some(amounts.commission),
                                merchant_amount: Some(amounts.merchant_amount),
                                gateway_fee_amount,
                                stage: Some(LedgerScenarioStage::Release),
                                ..TemplateInput::default()
                            },
                            &currency,
                        )?,
                        _ => build_ledger_template(
                            LedgerScenario::AmlVoid,
                            &TemplateInput {
                                amount: amounts.amount,
                                commission_amount: Some(amounts.commission),
                                merchant_amount: Some(amounts.merchant_amount),
                                ..TemplateInput::default()
                            },
                            &currency,
                        )?,
                    };
                    journal.ref_id = attempt.id.to_string();
                    if let Some(hold_gl) = amounts.hold_account_id {
                        pin_line_account(&mut journal, AccountType::AmlHold, hold_gl);
                    }
                    let is_void = action != pg_domain_gov::AmlCaseAction::Release;
                    if !is_void {
                        pin_line_account(&mut journal, AccountType::MerchantWallet, wallet);
                    }
                    template = Some(if !is_void {
                        "AML_HOLD_AND_RELEASE"
                    } else {
                        "AML_VOID"
                    });
                    let posted = post_template_with_options(
                        connection,
                        &journal,
                        attempt_post_context(attempt),
                        if is_void {
                            pg_ledger::PostingPurpose::Reversal
                        } else {
                            pg_ledger::PostingPurpose::Normal
                        },
                        !is_void,
                    )
                    .await?;
                    journal_entry_id = Some(posted.entry.id);
                }
            }
        }
    }

    if action.resolves_the_case() {
        sqlx::query(
            "UPDATE aml_cases
                SET status = $2::\"AmlCaseStatus\", assigned_reviewer_id = $3::uuid,
                    reviewer_notes = COALESCE($4, reviewer_notes), updated_at = $5
              WHERE id = $1::uuid AND status = $2::\"AmlCaseStatus\"",
        )
        .bind(aml_case.id)
        .bind(target_status)
        .bind(input.checker_uuid()?)
        .bind(input.notes)
        .bind(input.now.naive_utc())
        .execute(&mut *connection)
        .await?;
    } else {
        let updated = sqlx::query(
            "UPDATE aml_cases
                SET status = $2::\"AmlCaseStatus\", assigned_reviewer_id = $3::uuid,
                    reviewer_notes = COALESCE($4, reviewer_notes), updated_at = $5
              WHERE id = $1::uuid
                AND status NOT IN ('RELEASED'::\"AmlCaseStatus\", 'REJECTED_VOID'::\"AmlCaseStatus\")",
        )
        .bind(aml_case.id)
        .bind(target_status)
        .bind(input.checker_uuid()?)
        .bind(input.notes)
        .bind(input.now.naive_utc())
        .execute(&mut *connection)
        .await?
        .rows_affected();
        if updated == 0 {
            return Ok(GovExecResult::executed_idempotent(aml_case.id.to_string())
                .with_reason("AML_CASE_ALREADY_RESOLVED"));
        }
    }

    let attempt_finalized = match (action, attempt.as_ref()) {
        (pg_domain_gov::AmlCaseAction::Release, Some(attempt)) => {
            finalize_aml_attempt(
                connection,
                input,
                attempt,
                "SUCCEEDED",
                journal_entry_id,
                true,
            )
            .await?
        }
        (pg_domain_gov::AmlCaseAction::Reject, Some(attempt)) => {
            finalize_aml_attempt(connection, input, attempt, "FAILED", None, false).await?
        }
        _ => false,
    };

    let severity = aml_case.severity.clone();
    let mut operator_case_id: Option<Uuid> = None;
    if action == pg_domain_gov::AmlCaseAction::Escalate {
        operator_case_id = open_operator_case(
            connection,
            "MANUAL_REVIEW",
            "P1",
            attempt.as_ref().map(|attempt| attempt.id),
            Some(input.approval_id()),
            &format!(
                "AML case {} was escalated to a suspicious activity review",
                aml_case.id
            ),
            sla_hours_for_severity(&severity),
            input.now,
        )
        .await?;
    } else if severity == "CRITICAL" {
        operator_case_id = open_operator_case(
            connection,
            "HELD",
            "P1",
            attempt.as_ref().map(|attempt| attempt.id),
            Some(input.approval_id()),
            &format!(
                "AML case {} is CRITICAL and the hold was resolved by a checker",
                aml_case.id
            ),
            sla_hours_for_severity(&severity),
            input.now,
        )
        .await?;
    }

    write_audit(
        connection,
        input,
        "AML_CASE_RESOLVED",
        "AML_CASE",
        &aml_case.id.to_string(),
        json!({ "status": aml_case.status, "severity": severity }),
        json!({
            "status": target_status,
            "action": action.as_str(),
            "template": template,
            "journalEntryId": journal_entry_id.map(|id| id.to_string()),
            "settlementTarget": attempt.as_ref().map(|attempt| attempt.settlement_target.clone()),
            "postingReason": posting_reason,
            "operatorCaseId": operator_case_id.map(|id| id.to_string()),
            "attemptFinalized": attempt_finalized,
        }),
        Some(input.approval_id()),
    )
    .await?;

    Ok(GovExecResult {
        status: Some(crate::common::GovernanceOutcome::Executed),
        entity_id: Some(aml_case.id.to_string()),
        template: template.map(str::to_owned),
        journal_entry_id: journal_entry_id.map(|id| id.to_string()),
        operator_case_id: operator_case_id.map(|id| id.to_string()),
        reason: posting_reason.map(str::to_owned),
        ..GovExecResult::default()
    })
}

// ---------------------------------------------------------------------------------------------
// operator cases
// ---------------------------------------------------------------------------------------------

/// `OPERATOR_CASE_SUCCESS_STATUSES`.
pub const OPERATOR_CASE_SUCCESS_STATUSES: &[&str] = &["UNKNOWN", "VERIFYING", "FAILED", "EXPIRED"];
/// `OPERATOR_CASE_CLOSEABLE_STATUSES`.
pub const OPERATOR_CASE_CLOSEABLE_STATUSES: &[&str] = &[
    "SUCCEEDED",
    "FAILED",
    "EXPIRED",
    "CANCELLED",
    "BLOCKED",
    "REFUNDED",
    "PARTIALLY_REFUNDED",
    "DISPUTED",
];
/// `OPERATOR_CASE_RELEASE_STATUSES`.
pub const OPERATOR_CASE_RELEASE_STATUSES: &[&str] = &["UNKNOWN", "VERIFYING"];

/// `OperatorCaseResolutionAction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperatorCaseAction {
    MarkSucceeded,
    MarkFailed,
    CloseCase,
}

impl OperatorCaseAction {
    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "MARK_SUCCEEDED" => Some(Self::MarkSucceeded),
            "MARK_FAILED" => Some(Self::MarkFailed),
            "CLOSE_CASE" => Some(Self::CloseCase),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::MarkSucceeded => "MARK_SUCCEEDED",
            Self::MarkFailed => "MARK_FAILED",
            Self::CloseCase => "CLOSE_CASE",
        }
    }
}

/// `operatorCaseResolutionNotes`.
fn operator_case_resolution_notes(
    action: OperatorCaseAction,
    reason: Option<&str>,
    notes: Option<&str>,
    provider_reference: Option<&str>,
    checker_user_id: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> String {
    let mut parts = vec![format!("Resolution action: {}", action.as_str())];
    if let Some(reason) = reason {
        parts.push(format!("Reason: {reason}"));
    }
    if let Some(notes) = notes {
        parts.push(format!("Notes: {notes}"));
    }
    if let Some(reference) = provider_reference {
        parts.push(format!("Provider reference: {reference}"));
    }
    parts.push(format!("Checker: {checker_user_id}"));
    parts.push(format!("Executed at: {}", crate::support::iso_millis(now)));
    parts.join("\n")
}

/// The slot outcome of a confirmed settlement.
///
/// The TypeScript `SlotCommitResult` also returns the refund-draft and operator-case ids; the
/// governance executor only surfaces the journal entry, so those two are kept for parity of the
/// decision and reviewed here.
#[allow(dead_code)]
enum SlotOutcome {
    Committed,
    Suspense {
        journal_entry_id: Uuid,
        adjustment_id: Uuid,
        operator_case_id: Uuid,
    },
}

/// `commitSlot`: advance the counters only when a slot is still free, else route to SUSPENSE.
async fn commit_link_slot(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    attempt: &AttemptSnapshot,
) -> Result<SlotOutcome, GovExecError> {
    let now = input.now.naive_utc();
    let updated = sqlx::query(
        "UPDATE payment_links
            SET state = CASE WHEN infinite_use = false AND confirmed_count + 1 >= use_count
                             THEN 'COMPLETED' ELSE state END,
                confirmed_count = confirmed_count + 1,
                active_locked_count = GREATEST(0, active_locked_count - 1),
                updated_at = $2
          WHERE id = $1::uuid AND (infinite_use = true OR confirmed_count + 1 <= use_count)",
    )
    .bind(attempt.link_id)
    .bind(now)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if updated > 0 {
        return Ok(SlotOutcome::Committed);
    }
    // No row moved: the link is gone or the settlement would pass `use_count`. Read the locked row
    // to take the safe path (money to SUSPENSE, never a normal merchant credit).
    let link = sqlx::query(
        "SELECT confirmed_count, use_count FROM payment_links WHERE id = $1::uuid FOR UPDATE",
    )
    .bind(attempt.link_id)
    .fetch_optional(&mut *connection)
    .await?;
    let (confirmed_count, use_count) = match link {
        Some(link) => (
            link.get::<i32, _>("confirmed_count"),
            link.get::<i32, _>("use_count"),
        ),
        None => (0, 1),
    };
    route_to_suspense(connection, input, attempt, confirmed_count, use_count).await
}

/// `routeToSuspense`: park the settlement in SUSPENSE, draft its refund and open a P1 case.
async fn route_to_suspense(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    attempt: &AttemptSnapshot,
    confirmed_count: i32,
    use_count: i32,
) -> Result<SlotOutcome, GovExecError> {
    let now = input.now.naive_utc();
    sqlx::query(
        "UPDATE payment_links
            SET state = CASE WHEN infinite_use = false AND confirmed_count >= use_count
                             THEN 'COMPLETED' ELSE state END,
                active_locked_count = GREATEST(0, active_locked_count - 1),
                updated_at = $2
          WHERE id = $1::uuid",
    )
    .bind(attempt.link_id)
    .bind(now)
    .execute(&mut *connection)
    .await?;

    let amount = attempt.total_charged_amount.max(attempt.requested_amount);
    let mut template = build_ledger_template(
        LedgerScenario::SuspenseSettlement,
        &TemplateInput {
            amount,
            ownership_mode: Some(attempt.ownership_mode().to_owned()),
            ..TemplateInput::default()
        },
        attempt.currency(),
    )?;
    template.ref_id = attempt.id.to_string();
    let posted = post_template(connection, &template, attempt_post_context(attempt)).await?;
    let posted_lines = resolve_original_entry_lines(connection, posted.entry.id).await?;
    let suspense_account = posted_lines
        .iter()
        .find(|line| line.account_type == "SUSPENSE" && line.direction == "CREDIT")
        .map(|line| line.gl_account_id)
        .ok_or_else(|| {
            GovExecError::new(
                400,
                "GL_ACCOUNT_NOT_FOUND",
                "The posted SUSPENSE settlement entry has no SUSPENSE credit line",
            )
        })?;

    let existing_adjustment: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM adjustments WHERE source_attempt_id = $1::uuid AND type = 'REFUND'
          ORDER BY created_at LIMIT 1",
    )
    .bind(attempt.id)
    .fetch_optional(&mut *connection)
    .await?;
    let adjustment_id = match existing_adjustment {
        Some(id) => id,
        None => {
            let id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO adjustments (id, created_at, updated_at, type, target_gl_account_id,
                                          source_attempt_id, drafted_by_system, amount,
                                          reverse_commission, reason, state)
                 VALUES ($1::uuid, $2, $2, 'REFUND', $3::uuid, $4::uuid, true, $5, false, $6,
                         'PENDING_REVIEW')",
            )
            .bind(id)
            .bind(now)
            .bind(suspense_account)
            .bind(attempt.id)
            .bind(amount)
            .bind(format!(
                "Automatic refund draft: the settlement of attempt {} was routed to SUSPENSE because payment link {} already used {} of {} slot(s).",
                attempt.id, attempt.link_id, confirmed_count, use_count
            ))
            .execute(&mut *connection)
            .await?;
            id
        }
    };

    let existing_case: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM operator_cases WHERE attempt_id = $1::uuid AND kind = 'LATE_SUCCESS'
          ORDER BY created_at LIMIT 1",
    )
    .bind(attempt.id)
    .fetch_optional(&mut *connection)
    .await?;
    let operator_case_id = match existing_case {
        Some(id) => id,
        None => {
            let id = pg_types::new_v7();
            let sla_due_at = input.now + chrono::Duration::hours(24);
            sqlx::query(
                "INSERT INTO operator_cases (id, created_at, updated_at, attempt_id, kind, priority,
                                             state, sla_due_at, resolution_notes)
                 VALUES ($1::uuid, $2, $2, $3::uuid, 'LATE_SUCCESS', 'P1', 'OPEN', $4, $5)",
            )
            .bind(id)
            .bind(now)
            .bind(attempt.id)
            .bind(sla_due_at.naive_utc())
            .bind(format!(
                "Settlement of {} on link {} was routed to SUSPENSE; an automatic refund adjustment is waiting for review.",
                money_fixed_4(amount),
                attempt.link_id
            ))
            .execute(&mut *connection)
            .await?;
            append_case_event(
                connection,
                id,
                "OPENED",
                "Late payment success",
                "SYSTEM",
                None,
                json!({ "attemptId": attempt.id.to_string(), "reason": "SLOT_ALREADY_SETTLED" }),
                input.now,
            )
            .await?;
            id
        }
    };
    Ok(SlotOutcome::Suspense {
        journal_entry_id: posted.entry.id,
        adjustment_id,
        operator_case_id,
    })
}

/// `resolveOperatorCaseRow`.
#[allow(clippy::too_many_arguments)]
async fn resolve_operator_case_row(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    operator_case_id: Uuid,
    previous_state: &str,
    action: OperatorCaseAction,
    reason: Option<&str>,
    notes: Option<&str>,
    provider_reference: Option<&str>,
    resolution_code: Option<&str>,
    reference: Option<&str>,
    extra: Value,
) -> Result<GovExecResult, GovExecError> {
    let resolution_notes = operator_case_resolution_notes(
        action,
        reason,
        notes,
        provider_reference,
        input.checker_user_id,
        input.now,
    );
    let resolution_code = resolution_code
        .map(str::to_owned)
        .unwrap_or_else(|| action.as_str().to_owned());
    sqlx::query(
        "UPDATE operator_cases
            SET state = 'RESOLVED', resolution_notes = $2, resolution_code = $3,
                resolution_summary = $2, resolved_at = $4, resolved_by_user_id = $5::uuid,
                updated_at = $4
          WHERE id = $1::uuid",
    )
    .bind(operator_case_id)
    .bind(&resolution_notes)
    .bind(&resolution_code)
    .bind(input.now.naive_utc())
    .bind(input.checker_uuid()?)
    .execute(&mut *connection)
    .await?;
    let code_suffix = if resolution_code.is_empty() {
        String::new()
    } else {
        format!(" ({resolution_code})")
    };
    append_case_event(
        connection,
        operator_case_id,
        "RESOLVED",
        &format!("{} resolved{code_suffix}", action.as_str()),
        "USER",
        Some(input.checker_uuid()?),
        json!({
            "action": action.as_str(),
            "resolutionCode": resolution_code,
            "reference": reference,
            "approvalRequestId": input.approval_id().to_string(),
        }),
        input.now,
    )
    .await?;
    let mut after = json!({
        "state": "RESOLVED",
        "action": action.as_str(),
    });
    if let (Some(after), Some(extra)) = (after.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            after.insert(key.clone(), value.clone());
        }
    }
    write_audit(
        connection,
        input,
        "OPERATOR_CASE_RESOLVED",
        "OPERATOR_CASE",
        &operator_case_id.to_string(),
        json!({ "state": previous_state }),
        after.clone(),
        Some(input.approval_id()),
    )
    .await?;
    let journal_entry_id = after
        .get("journalEntryId")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok(GovExecResult {
        status: Some(crate::common::GovernanceOutcome::Executed),
        entity_id: Some(operator_case_id.to_string()),
        template: Some(format!("OPERATOR_CASE_{}", action.as_str())),
        journal_entry_id,
        ..GovExecResult::default()
    })
}

async fn execute_operator_case(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let operator_case_id = parse_subject_uuid(
        input,
        "OPERATOR_CASE_NOT_FOUND",
        "The operator case does not exist",
    )?;
    let payload = as_record(&input.approval.payload_diff_json);
    let raw_action = payload
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let Some(action) = OperatorCaseAction::parse(raw_action) else {
        return Err(GovExecError::invalid(
            "INVALID_OPERATOR_CASE_ACTION",
            format!("The operator-case approval carries an unknown action '{raw_action}'"),
        ));
    };
    let reason = payload.get("reason").and_then(Value::as_str);
    let notes = payload.get("notes").and_then(Value::as_str);
    let provider_reference = payload.get("providerReference").and_then(Value::as_str);
    let settled_amount = payload.get("settledAmount").and_then(Value::as_str);
    let resolution_code = payload.get("resolutionCode").and_then(Value::as_str);
    let reference = payload.get("reference").and_then(Value::as_str);

    let row = sqlx::query(
        "SELECT id, attempt_id, state::text AS state FROM operator_cases WHERE id = $1::uuid",
    )
    .bind(operator_case_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Err(GovExecError::not_found(
            "OPERATOR_CASE_NOT_FOUND",
            "The operator case does not exist",
        ));
    };
    let previous_state: String = row.get("state");
    if previous_state == "RESOLVED" {
        return Ok(
            GovExecResult::executed_idempotent(operator_case_id.to_string())
                .with_reason("OPERATOR_CASE_ALREADY_RESOLVED"),
        );
    }
    let attempt_id: Option<Uuid> = row.get("attempt_id");
    let attempt = match attempt_id {
        Some(attempt_id) => load_attempt(connection, attempt_id).await?,
        None => None,
    };

    if action == OperatorCaseAction::CloseCase {
        if let Some(attempt) = attempt.as_ref() {
            if attempt.terminal_at.is_none() {
                return Err(GovExecError::conflict(
                    "ATTEMPT_OUTCOME_REQUIRED",
                    "The linked attempt is still open; resolve it as succeeded or failed instead of closing the case",
                ));
            }
        }
        return resolve_operator_case_row(
            connection,
            input,
            operator_case_id,
            &previous_state,
            action,
            reason,
            notes,
            provider_reference,
            resolution_code,
            reference,
            Value::Null,
        )
        .await;
    }

    let Some(attempt) = attempt else {
        return Err(GovExecError::conflict(
            "CASE_HAS_NO_ATTEMPT",
            "This action requires a linked payment attempt",
        ));
    };
    let existing_ledger: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM journal_entries WHERE ref_type = 'PAYMENT_ATTEMPT' AND ref_id = $1 LIMIT 1",
    )
    .bind(attempt.id.to_string())
    .fetch_optional(&mut *connection)
    .await?;

    if action == OperatorCaseAction::MarkSucceeded {
        if attempt.status == "SUCCEEDED" {
            return resolve_operator_case_row(
                connection,
                input,
                operator_case_id,
                &previous_state,
                action,
                reason,
                notes,
                provider_reference,
                resolution_code,
                reference,
                json!({ "attemptStatus": attempt.status, "idempotent": true }),
            )
            .await;
        }
        if !OPERATOR_CASE_SUCCESS_STATUSES.contains(&attempt.status.as_str()) {
            return Err(GovExecError::new(
                409,
                "ATTEMPT_CANNOT_SUCCEED",
                format!(
                    "An attempt in '{}' can not be resolved as succeeded",
                    attempt.status
                ),
            )
            .with_details(json!({ "attemptStatus": attempt.status })));
        }
        let Some(provider_reference) = provider_reference else {
            return Err(GovExecError::invalid(
                "PROVIDER_REFERENCE_REQUIRED",
                "A provider reference is required to resolve an attempt as succeeded",
            ));
        };
        if let Some(ledger_entry_id) = existing_ledger {
            return Err(GovExecError::new(
                409,
                "ATTEMPT_LEDGER_CONFLICT",
                "The attempt already has a ledger entry; use reconciliation or the AML case workflow instead",
            )
            .with_details(json!({ "ledgerEntryId": ledger_entry_id.to_string() })));
        }
        let charged = attempt.total_charged_amount;
        if let Some(settled) = settled_amount {
            let settled = settled.trim().parse::<Decimal>().map_err(|_| {
                GovExecError::invalid(
                    "MANUAL_SETTLEMENT_AMOUNT_MISMATCH",
                    "The settled amount must equal the charged amount; use the reconciliation adjustment flow for a mismatch",
                )
            })?;
            if settled != charged {
                return Err(GovExecError::new(
                    409,
                    "MANUAL_SETTLEMENT_AMOUNT_MISMATCH",
                    "The settled amount must equal the charged amount; use the reconciliation adjustment flow for a mismatch",
                )
                .with_details(json!({
                    "chargedAmount": money_fixed_4(charged),
                    "settledAmount": money_fixed_4(settled),
                })));
            }
        }
        let claim_statuses: Vec<String> = OPERATOR_CASE_SUCCESS_STATUSES
            .iter()
            .map(|status| (*status).to_owned())
            .collect();
        let claimed = sqlx::query(
            "UPDATE payment_attempts
                SET status = 'SUCCEEDED', substatus = 'OPERATOR_RESOLVED_SUCCEEDED',
                    terminal_at = $2, next_check_at = NULL, provider_reference = $3,
                    settled_amount = $4, updated_at = $2
              WHERE id = $1::uuid AND status::text = ANY($5::text[])",
        )
        .bind(attempt.id)
        .bind(input.now.naive_utc())
        .bind(provider_reference)
        .bind(charged)
        .bind(&claim_statuses)
        .execute(&mut *connection)
        .await?
        .rows_affected();
        if claimed == 0 {
            return Ok(
                GovExecResult::executed_idempotent(operator_case_id.to_string())
                    .with_reason("ATTEMPT_STATE_CHANGED"),
            );
        }
        let mut ledger_entry_id: Option<Uuid> = None;
        let mut final_substatus = "OPERATOR_RESOLVED_SUCCEEDED".to_owned();
        match commit_link_slot(connection, input, &attempt).await? {
            SlotOutcome::Suspense {
                journal_entry_id, ..
            } => {
                ledger_entry_id = Some(journal_entry_id);
                final_substatus = "SUSPENSE_SETTLEMENT".to_owned();
            }
            SlotOutcome::Committed => {
                let amount = attempt.requested_amount;
                let commission = attempt.platform_commission_amount;
                let surcharge = attempt.surcharge_amount;
                let merchant_amount = attempt.net_merchant_amount;
                let gateway_fee = attempt.gateway_fee_amount;
                let fee_bearer = match attempt.fee_bearer.as_str() {
                    "PAYER_SURCHARGE" => "PAYER_SURCHARGE",
                    "SPLIT" => "SPLIT",
                    _ => "MERCHANT_ABSORBS",
                };
                let confirmation = ConfirmationInput {
                    ownership_mode: attempt.ownership_mode(),
                    fee_bearer,
                    fee_accrual: attempt.fee_accrual(),
                    amount,
                    surcharge_amount: surcharge,
                    commission_amount: commission,
                    merchant_amount,
                    gateway_fee_amount: gateway_fee,
                    provider_fee_amount: gateway_fee,
                };
                if let Some(mut template) =
                    build_payment_confirmation_template(&confirmation, attempt.currency())?
                {
                    template.ref_id = attempt.id.to_string();
                    pin_attempt_wallet(&mut template, &attempt)?;
                    let posted = post_template_with_options(
                        connection,
                        &template,
                        attempt_post_context(&attempt),
                        pg_ledger::PostingPurpose::Normal,
                        true,
                    )
                    .await?;
                    ledger_entry_id = Some(posted.entry.id);
                }
            }
        }
        sqlx::query(
            "UPDATE payment_attempts
                SET status = 'SUCCEEDED', substatus = $2, terminal_at = $3, next_check_at = NULL,
                    ledger_entry_id = COALESCE($4::uuid, ledger_entry_id), updated_at = $3
              WHERE id = $1::uuid",
        )
        .bind(attempt.id)
        .bind(&final_substatus)
        .bind(input.now.naive_utc())
        .bind(ledger_entry_id)
        .execute(&mut *connection)
        .await?;
        enqueue_attempt_terminal_outbox(
            connection,
            &attempt,
            "SUCCEEDED",
            &final_substatus,
            input.now,
        )
        .await?;
        return resolve_operator_case_row(
            connection,
            input,
            operator_case_id,
            &previous_state,
            action,
            reason,
            notes,
            Some(provider_reference),
            resolution_code,
            reference,
            json!({
                "attemptId": attempt.id.to_string(),
                "attemptStatus": "SUCCEEDED",
                "providerReference": provider_reference,
                "ledgerEntryId": ledger_entry_id.map(|id| id.to_string()),
                "substatus": final_substatus,
            }),
        )
        .await;
    }

    // MARK_FAILED
    if matches!(
        attempt.status.as_str(),
        "SUCCEEDED" | "REFUNDED" | "PARTIALLY_REFUNDED" | "DISPUTED"
    ) {
        return Err(GovExecError::new(
            409,
            "ATTEMPT_CANNOT_FAIL",
            format!(
                "An attempt in '{}' can not be resolved as failed",
                attempt.status
            ),
        )
        .with_details(json!({ "attemptStatus": attempt.status })));
    }
    if let Some(ledger_entry_id) = existing_ledger {
        return Err(GovExecError::new(
            409,
            "ATTEMPT_LEDGER_CONFLICT",
            "The attempt already has a ledger entry; resolve it through reconciliation or the AML case workflow",
        )
        .with_details(json!({ "ledgerEntryId": ledger_entry_id.to_string() })));
    }
    if !OPERATOR_CASE_RELEASE_STATUSES.contains(&attempt.status.as_str()) {
        if OPERATOR_CASE_CLOSEABLE_STATUSES.contains(&attempt.status.as_str()) {
            return resolve_operator_case_row(
                connection,
                input,
                operator_case_id,
                &previous_state,
                action,
                reason,
                notes,
                provider_reference,
                resolution_code,
                reference,
                json!({ "attemptStatus": attempt.status, "idempotent": true }),
            )
            .await;
        }
        return Err(GovExecError::new(
            409,
            "ATTEMPT_CANNOT_FAIL",
            format!(
                "An attempt in '{}' can not be resolved as failed",
                attempt.status
            ),
        )
        .with_details(json!({ "attemptStatus": attempt.status })));
    }
    let statuses: Vec<String> = OPERATOR_CASE_RELEASE_STATUSES
        .iter()
        .map(|status| (*status).to_owned())
        .collect();
    let claimed = sqlx::query(
        "UPDATE payment_attempts
            SET status = 'FAILED', substatus = 'OPERATOR_RESOLVED_FAILED', terminal_at = $2,
                next_check_at = NULL, updated_at = $2
          WHERE id = $1::uuid AND terminal_at IS NULL AND status::text = ANY($3::text[])",
    )
    .bind(attempt.id)
    .bind(input.now.naive_utc())
    .bind(&statuses)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if claimed == 0 {
        return Ok(
            GovExecResult::executed_idempotent(operator_case_id.to_string())
                .with_reason("ATTEMPT_STATE_CHANGED"),
        );
    }
    // `releaseSlot` gives the reservation back and records the substatus.
    release_aml_link_slot(connection, attempt.link_id, input.now.naive_utc()).await?;
    sqlx::query(
        "UPDATE payment_attempts SET substatus = 'OPERATOR_RESOLVED_FAILED', updated_at = $2
          WHERE id = $1::uuid",
    )
    .bind(attempt.id)
    .bind(input.now.naive_utc())
    .execute(&mut *connection)
    .await?;
    enqueue_attempt_terminal_outbox(
        connection,
        &attempt,
        "FAILED",
        "OPERATOR_RESOLVED_FAILED",
        input.now,
    )
    .await?;
    resolve_operator_case_row(
        connection,
        input,
        operator_case_id,
        &previous_state,
        action,
        reason,
        notes,
        provider_reference,
        resolution_code,
        reference,
        json!({
            "attemptId": attempt.id.to_string(),
            "attemptStatus": "FAILED",
            "reservationReleased": true,
        }),
    )
    .await
}

// ---------------------------------------------------------------------------------------------
// gl shard repair
// ---------------------------------------------------------------------------------------------

async fn execute_gl_shard_repair(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let payload = as_record(&input.approval.payload_diff_json);
    let gl_account_id = payload
        .get("glAccountId")
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
        .ok_or_else(|| GovExecError::not_found("GL_SHARD_NOT_FOUND", "The shard does not exist"))?;
    let shard_id = payload_i64(&input.approval.payload_diff_json, "shardId")
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| GovExecError::not_found("GL_SHARD_NOT_FOUND", "The shard does not exist"))?;
    let plan_hash =
        payload_string(&input.approval.payload_diff_json, "planHash").unwrap_or_default();
    let reason = payload_string(&input.approval.payload_diff_json, "reason")
        .unwrap_or_else(|| "approved shard repair".to_owned());
    let repair = pg_ledger::apply_shard_repair(
        connection,
        &pg_ledger::ApplyRepairInput {
            gl_account_id,
            shard_id,
            mode: pg_ledger::RepairMode::Approved,
            allowed_kinds: vec![
                pg_domain_ledger::ShardRepairKind::Recompute,
                pg_domain_ledger::ShardRepairKind::Rebaseline,
            ],
            expected_plan_hash: Some(plan_hash),
            reason: reason.clone(),
            actor_id: Some(input.checker_uuid()?),
            approval_request_id: Some(input.approval_id()),
        },
    )
    .await?;
    if repair.stale {
        return Err(GovExecError::new(
            409,
            "SHARD_REPAIR_PLAN_CHANGED",
            "The shard changed since the repair was previewed; preview it again",
        ));
    }
    let plan = &repair.plan;
    let kind = plan
        .kind
        .map(|kind| kind.as_str())
        .unwrap_or("NONE")
        .to_owned();
    write_audit(
        connection,
        input,
        "GL_SHARD_REPAIRED",
        "GL_ACCOUNT",
        &gl_account_id.to_string(),
        json!({
            "shardId": shard_id,
            "balance": money_fixed_4(plan.before.balance),
            "lineSeq": plan.before.line_seq.to_string(),
            "checkpointSeq": plan.before.checkpoint_seq.to_string(),
            "status": plan.status,
        }),
        json!({
            "shardId": shard_id,
            "kind": kind,
            "mode": "APPROVED",
            "balance": money_fixed_4(plan.after.balance),
            "delta": money_fixed_4(plan.delta),
            "lineSeq": plan.after.line_seq.to_string(),
            "baselineSeq": plan.after.baseline_seq.to_string(),
            "planHash": plan.plan_hash,
            "repairId": repair.repair_id.map(|id| id.to_string()),
            "reason": reason,
        }),
        Some(input.approval_id()),
    )
    .await?;
    // The per-shard case stays open for a person to review and resolve; it is annotated.
    let open_case: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM operator_cases
          WHERE kind = 'MISMATCH' AND subject_key = $1 AND state::text <> 'RESOLVED'
          ORDER BY created_at LIMIT 1",
    )
    .bind(format!("ledger.shard:{gl_account_id}:{shard_id}"))
    .fetch_optional(&mut *connection)
    .await?;
    if let Some(case_id) = open_case {
        let note = format!(
            "[APPROVED] {kind} applied: balance {} -> {} (delta {}). Review and resolve this case.",
            money_fixed_4(plan.before.balance),
            money_fixed_4(plan.after.balance),
            money_fixed_4(plan.delta)
        );
        sqlx::query(
            "UPDATE operator_cases
                SET resolution_notes = LEFT(COALESCE(resolution_notes, '') || E'\n' || $2, 4000),
                    updated_at = $3
              WHERE id = $1::uuid",
        )
        .bind(case_id)
        .bind(&note)
        .bind(input.now.naive_utc())
        .execute(&mut *connection)
        .await?;
    }
    Ok(GovExecResult {
        status: Some(crate::common::GovernanceOutcome::Executed),
        entity_id: Some(input.approval.subject_id.clone()),
        template: Some(format!("GL_SHARD_REPAIR_{kind}")),
        idempotent: Some(!repair.repaired),
        ..GovExecResult::default()
    })
}

// ---------------------------------------------------------------------------------------------
// route health overrides
// ---------------------------------------------------------------------------------------------

/// The route-health states (`HealthState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthState {
    Healthy,
    Degraded,
    OpenBreaker,
}

impl HealthState {
    fn parse(value: Option<&str>) -> Result<Self, GovExecError> {
        match value
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase()
            .as_str()
        {
            "HEALTHY" => Ok(Self::Healthy),
            "DEGRADED" => Ok(Self::Degraded),
            "OPEN_BREAKER" => Ok(Self::OpenBreaker),
            _ => Err(GovExecError::invalid(
                "OVERRIDE_STATE_INVALID",
                "The override state must be HEALTHY, DEGRADED or OPEN_BREAKER",
            )),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "HEALTHY",
            Self::Degraded => "DEGRADED",
            Self::OpenBreaker => "OPEN_BREAKER",
        }
    }

    #[cfg(test)]
    fn rank(self) -> i32 {
        match self {
            Self::Healthy => 2,
            Self::Degraded => 1,
            Self::OpenBreaker => 0,
        }
    }
}

/// `assertReason`: 10 to 500 characters after trimming.
fn override_reason(value: Option<&str>) -> Result<String, GovExecError> {
    let reason = value.unwrap_or_default().trim();
    let length = reason.chars().count();
    if !(10..=500).contains(&length) {
        return Err(GovExecError::invalid(
            "OVERRIDE_REASON_INVALID",
            "The override reason must be between 10 and 500 characters",
        ));
    }
    Ok(reason.to_owned())
}

/// `parseExpiry`: default 7 days, maximum 30.
fn override_expiry(
    value: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<chrono::DateTime<chrono::Utc>, GovExecError> {
    let date = match value {
        Some(text) if !text.trim().is_empty() => chrono::DateTime::parse_from_rfc3339(text.trim())
            .map(|parsed| parsed.with_timezone(&chrono::Utc))
            .map_err(|_| {
                GovExecError::invalid(
                    "OVERRIDE_EXPIRY_INVALID",
                    "The override expiry must be in the future",
                )
            })?,
        _ => now + chrono::Duration::days(7),
    };
    if date <= now {
        return Err(GovExecError::invalid(
            "OVERRIDE_EXPIRY_INVALID",
            "The override expiry must be in the future",
        ));
    }
    if date > now + chrono::Duration::days(30) {
        return Err(GovExecError::invalid(
            "OVERRIDE_EXPIRY_TOO_LONG",
            "An override may last at most 30 days",
        ));
    }
    Ok(date)
}

async fn execute_route_health_override(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let route_id = parse_subject_uuid(input, "ROUTE_NOT_FOUND", "The route does not exist")?;
    let payload = as_record(&input.approval.payload_diff_json);
    let reason = override_reason(Some(
        payload
            .get("reason")
            .and_then(Value::as_str)
            .or(input.notes)
            .unwrap_or("emergency route health override"),
    ))?;
    let expected_override: Option<Option<&str>> = match payload.get("expectedOverrideState") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(state)) => Some(Some(state.as_str())),
        Some(_) => {
            return Err(GovExecError::invalid(
                "OVERRIDE_STATE_INVALID",
                "The override state must be HEALTHY, DEGRADED or OPEN_BREAKER",
            ))
        }
    };
    let row = sqlx::query(
        "SELECT health_state::text AS health_state, health_computed_state::text AS computed_state,
                health_override_state::text AS override_state,
                health_override_expires_at
           FROM rail_routes WHERE id = $1::uuid FOR UPDATE",
    )
    .bind(route_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Err(GovExecError::not_found(
            "ROUTE_NOT_FOUND",
            "The route does not exist",
        ));
    };
    let health_state: String = row.get("health_state");
    let computed_state: String = row.get("computed_state");
    let override_state: Option<String> = row.get("override_state");
    if let Some(expected) = expected_override {
        let current = override_state.as_deref();
        if expected != current {
            return Err(GovExecError::conflict(
                "OVERRIDE_CHANGED",
                "The route override changed after the approval request was created",
            ));
        }
    }
    let now = input.now;
    if payload.get("action").and_then(Value::as_str) == Some("CLEAR") {
        let Some(active) = override_state.clone() else {
            return Err(GovExecError::conflict(
                "OVERRIDE_NOT_ACTIVE",
                "The route has no active override",
            ));
        };
        // With an approval request present the TypeScript skips the "needs a second approval"
        // refusal: this execution IS the second approval.
        sqlx::query(
            "UPDATE rail_routes SET
               health_override_state = NULL, health_override_reason = NULL,
               health_override_set_at = NULL, health_override_set_by = NULL,
               health_override_expires_at = NULL, health_override_approval_id = NULL,
               health_state = $2::\"HealthState\", health_reason = $3,
               health_changed_at = CASE WHEN health_state <> $2::\"HealthState\" THEN $4
                                        ELSE health_changed_at END,
               health_probe_successes = 0, health_probe_failures = 0,
               health_next_probe_at = CASE WHEN $2::text = 'HEALTHY' THEN NULL ELSE $4 END,
               updated_at = $4
             WHERE id = $1::uuid",
        )
        .bind(route_id)
        .bind(&computed_state)
        .bind(format!("OVERRIDE_CLEARED:{computed_state}"))
        .bind(now.naive_utc())
        .execute(&mut *connection)
        .await?;
        sqlx::query(
            "INSERT INTO route_health_events
               (id, created_at, route_id, from_state, to_state, source, reason, evidence_json,
                actor_user_id, approval_request_id)
             VALUES ($1::uuid, $2, $3::uuid, $4::\"HealthState\", $5::\"HealthState\", 'OVERRIDE',
                     $6, $7::jsonb, $8::uuid, $9::uuid)",
        )
        .bind(pg_types::new_v7())
        .bind(now.naive_utc())
        .bind(route_id)
        .bind(&health_state)
        .bind(&computed_state)
        .bind(&reason)
        .bind(json!({ "reason": reason, "clearedOverride": active }))
        .bind(input.checker_uuid()?)
        .bind(input.approval_id())
        .execute(&mut *connection)
        .await?;
        write_audit(
            connection,
            input,
            "ROUTE_HEALTH_OVERRIDE_CLEARED",
            "RAIL_ROUTE",
            &route_id.to_string(),
            json!({ "override": active, "state": health_state }),
            json!({ "state": computed_state, "reason": reason }),
            Some(input.approval_id()),
        )
        .await?;
        for subject_key in [
            format!("route.health.override:{route_id}"),
            format!("route.health.override_conflict:{route_id}"),
            format!("route.health.override_review:{route_id}"),
        ] {
            crate::support::clear_keyed_case(
                connection,
                "MANUAL_REVIEW",
                &subject_key,
                &reason,
                now,
                Some(input.checker_uuid()?),
            )
            .await?;
        }
        return Ok(GovExecResult::executed(route_id.to_string()).with_idempotent(false));
    }

    let state = HealthState::parse(payload.get("state").and_then(Value::as_str))?;
    let expires_at = override_expiry(payload.get("expiresAt").and_then(Value::as_str), now)?;
    sqlx::query(
        "UPDATE rail_routes SET
           health_override_state = $2::\"HealthState\", health_override_reason = $3,
           health_override_set_at = $4, health_override_set_by = $5::uuid,
           health_override_expires_at = $6, health_override_approval_id = $7::uuid,
           health_state = $2::\"HealthState\", health_reason = $8,
           health_changed_at = CASE WHEN health_state <> $2::\"HealthState\" THEN $4
                                    ELSE health_changed_at END,
           health_next_probe_at = CASE WHEN $2::text = 'HEALTHY' AND $9::text = 'HEALTHY'
                                       THEN NULL ELSE $4 END,
           updated_at = $4
         WHERE id = $1::uuid",
    )
    .bind(route_id)
    .bind(state.as_str())
    .bind(&reason)
    .bind(now.naive_utc())
    .bind(input.checker_uuid()?)
    .bind(expires_at.naive_utc())
    .bind(input.approval_id())
    .bind(format!("ADMIN_OVERRIDE_{}", state.as_str()))
    .bind(&computed_state)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO route_health_events
           (id, created_at, route_id, from_state, to_state, source, reason, evidence_json,
            actor_user_id, approval_request_id)
         VALUES ($1::uuid, $2, $3::uuid, $4::\"HealthState\", $5::\"HealthState\", 'OVERRIDE',
                 $6, $7::jsonb, $8::uuid, $9::uuid)",
    )
    .bind(pg_types::new_v7())
    .bind(now.naive_utc())
    .bind(route_id)
    .bind(&health_state)
    .bind(state.as_str())
    .bind(&reason)
    .bind(json!({
        "reason": reason,
        "expiresAt": crate::support::iso_millis(expires_at),
        "evidence": payload.get("evidence").cloned().unwrap_or(Value::Null),
    }))
    .bind(input.checker_uuid()?)
    .bind(input.approval_id())
    .execute(&mut *connection)
    .await?;
    write_audit(
        connection,
        input,
        "ROUTE_HEALTH_OVERRIDDEN",
        "RAIL_ROUTE",
        &route_id.to_string(),
        json!({ "state": health_state, "computed": computed_state }),
        json!({
            "state": state.as_str(),
            "reason": reason,
            "expiresAt": crate::support::iso_millis(expires_at),
        }),
        Some(input.approval_id()),
    )
    .await?;
    // A new override supersedes the previous review case.
    crate::support::clear_keyed_case(
        connection,
        "MANUAL_REVIEW",
        &format!("route.health.override_review:{route_id}"),
        "A new override was applied.",
        now,
        Some(input.checker_uuid()?),
    )
    .await?;
    open_keyed_case(
        connection,
        "MANUAL_REVIEW",
        &format!("route.health.override:{route_id}"),
        if state == HealthState::Healthy {
            "P2"
        } else {
            "P1"
        },
        24,
        &format!(
            "Route {route_id} was forced to {}. Reason: {reason}. Expires: {}.",
            state.as_str(),
            crate::support::iso_millis(expires_at)
        ),
        now,
    )
    .await?;
    if state.as_str() != computed_state {
        open_keyed_case(
            connection,
            "MANUAL_REVIEW",
            &format!("route.health.override_conflict:{route_id}"),
            "P2",
            24,
            &format!(
                "Route {route_id} is forced to {}, but automation computes {computed_state}.",
                state.as_str()
            ),
            now,
        )
        .await?;
    }
    Ok(GovExecResult::executed(route_id.to_string()).with_idempotent(false))
}

// ---------------------------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------------------------

fn parse_subject_uuid(
    input: &ExecutionInput<'_>,
    code: &str,
    message: &str,
) -> Result<Uuid, GovExecError> {
    Uuid::parse_str(&input.approval.subject_id).map_err(|_| GovExecError::not_found(code, message))
}

/// `lockAttemptForGovernance`: `SELECT … FOR UPDATE` on the attempt row.
async fn lock_attempt(
    connection: &mut PgConnection,
    attempt_id: Uuid,
) -> Result<Option<AttemptSnapshot>, GovExecError> {
    // The joins are LEFT JOINs, so the row lock is asked of the attempt alone.
    let row = sqlx::query(
        "SELECT a.id, a.status::text AS status, a.substatus, a.merchant_id, a.link_id,
                a.currency::text AS currency, a.total_charged_amount, a.requested_amount,
                a.platform_commission_amount, a.net_merchant_amount, a.surcharge_amount,
                a.gateway_fee_amount, a.settled_amount, a.fee_bearer::text AS fee_bearer,
                a.settlement_target::text AS settlement_target, a.credential_set_id,
                a.env::text AS env, a.rail_id, a.route_id, a.wallet_gl_account_id,
                a.ledger_entry_id,
                gv.gateway_id, g.kind::text AS gateway_kind,
                r.cost_model AS route_cost_model, a.terminal_at
           FROM payment_attempts a
           LEFT JOIN gateway_versions gv ON gv.id = a.gateway_version_id
           LEFT JOIN gateways g ON g.id = gv.gateway_id
           LEFT JOIN rail_routes r ON r.id = a.route_id
          WHERE a.id = $1::uuid
          FOR UPDATE OF a",
    )
    .bind(attempt_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(AttemptSnapshot {
        id: row.get("id"),
        status: row.get("status"),
        substatus: row.get("substatus"),
        merchant_id: row.get("merchant_id"),
        link_id: row.get("link_id"),
        currency: row.get("currency"),
        total_charged_amount: row.get("total_charged_amount"),
        requested_amount: row.get("requested_amount"),
        platform_commission_amount: row.get("platform_commission_amount"),
        net_merchant_amount: row.get("net_merchant_amount"),
        surcharge_amount: row.get("surcharge_amount"),
        gateway_fee_amount: row.get("gateway_fee_amount"),
        settled_amount: row.get("settled_amount"),
        fee_bearer: row.get("fee_bearer"),
        settlement_target: row.get("settlement_target"),
        credential_set_id: row.get("credential_set_id"),
        env: row.get("env"),
        rail_id: row.get("rail_id"),
        route_id: row.get("route_id"),
        wallet_gl_account_id: row.get("wallet_gl_account_id"),
        ledger_entry_id: row.get("ledger_entry_id"),
        gateway_id: row.get("gateway_id"),
        gateway_kind: row.get("gateway_kind"),
        route_cost_model: row.get("route_cost_model"),
        terminal_at: row.get("terminal_at"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aml_action_fails_closed_on_missing_or_unknown() {
        assert_eq!(
            aml_action(&json!({})).expect_err("missing").code,
            "AML_CASE_ACTION_INVALID"
        );
        assert_eq!(
            aml_action(&json!({ "action": 42 }))
                .expect_err("non-string")
                .code,
            "AML_CASE_ACTION_INVALID"
        );
        assert_eq!(
            aml_action(&json!({ "action": "reject" })).expect("reject"),
            pg_domain_gov::AmlCaseAction::Reject
        );
        assert_eq!(
            aml_action(&json!({ "action": "RELEASE" })).expect("release"),
            pg_domain_gov::AmlCaseAction::Release
        );
        assert_eq!(
            aml_action(&json!({ "action": "HOLD" })).expect("hold"),
            pg_domain_gov::AmlCaseAction::Hold
        );
        assert_eq!(
            aml_action(&json!({ "action": "ESCALATE" })).expect("escalate"),
            pg_domain_gov::AmlCaseAction::Escalate
        );
        assert_eq!(
            aml_action(&json!({ "action": "nonsense" }))
                .expect_err("unknown")
                .code,
            "AML_CASE_ACTION_INVALID"
        );
    }

    #[test]
    fn severity_sla_matches_the_typescript() {
        assert_eq!(sla_hours_for_severity("CRITICAL"), 4);
        assert_eq!(sla_hours_for_severity("HIGH"), 24);
        assert_eq!(sla_hours_for_severity("MEDIUM"), 72);
        assert_eq!(sla_hours_for_severity("LOW"), 120);
        assert_eq!(sla_hours_for_severity(""), 120);
    }

    #[test]
    fn operator_case_actions_parse_exactly() {
        assert_eq!(
            OperatorCaseAction::parse("mark_succeeded"),
            Some(OperatorCaseAction::MarkSucceeded)
        );
        assert_eq!(
            OperatorCaseAction::parse("CLOSE_CASE"),
            Some(OperatorCaseAction::CloseCase)
        );
        assert_eq!(OperatorCaseAction::parse("WON"), None);
        assert_eq!(OperatorCaseAction::MarkFailed.as_str(), "MARK_FAILED");
    }

    #[test]
    fn resolution_notes_are_the_typescript_lines() {
        let now = "2026-11-28T10:00:00.123Z"
            .parse::<chrono::DateTime<chrono::Utc>>()
            .expect("date");
        let notes = operator_case_resolution_notes(
            OperatorCaseAction::MarkSucceeded,
            Some("provider confirmed"),
            Some("bank statement"),
            Some("PR-9"),
            "checker-1",
            now,
        );
        assert_eq!(
            notes,
            "Resolution action: MARK_SUCCEEDED\n\
             Reason: provider confirmed\n\
             Notes: bank statement\n\
             Provider reference: PR-9\n\
             Checker: checker-1\n\
             Executed at: 2026-11-28T10:00:00.123Z"
        );
    }

    #[test]
    fn override_reason_and_expiry_guards() {
        assert!(override_reason(Some("short")).is_err());
        assert!(override_reason(Some("a valid override reason")).is_ok());
        let now = chrono::Utc::now();
        assert!(override_expiry(None, now).is_ok());
        assert!(override_expiry(Some("2026-01-01T00:00:00Z"), now).is_err());
        let too_long = (now + chrono::Duration::days(40)).to_rfc3339();
        let error = override_expiry(Some(&too_long), now).expect_err("too long");
        assert_eq!(error.code, "OVERRIDE_EXPIRY_TOO_LONG");
        assert_eq!(
            HealthState::parse(Some("degraded")).expect("state"),
            HealthState::Degraded
        );
        assert!(HealthState::parse(Some("BROKEN")).is_err());
        assert!(HealthState::Healthy.rank() > HealthState::OpenBreaker.rank());
    }

    #[test]
    fn refund_states_match_the_typescript_lists() {
        assert_eq!(
            REFUNDABLE_ATTEMPT_STATUSES,
            &["SUCCEEDED", "PARTIALLY_REFUNDED", "DISPUTED"]
        );
        assert!(OPERATOR_CASE_SUCCESS_STATUSES.contains(&"FAILED"));
        assert!(!OPERATOR_CASE_CLOSEABLE_STATUSES.contains(&"CREATED"));
        assert_eq!(OPERATOR_CASE_RELEASE_STATUSES, &["UNKNOWN", "VERIFYING"]);
    }

    #[test]
    fn a_suspense_refund_targets_the_settlement_suspense_account() {
        let merchant = Uuid::parse_str("0190a5c4-0000-7000-8000-000000000001").expect("merchant");
        let suspense = Uuid::parse_str("0190a5c4-0000-7000-8000-0000000000aa").expect("suspense");
        let wallet = Uuid::parse_str("0190a5c4-0000-7000-8000-0000000000bb").expect("wallet");

        // A SUSPENSE refund overrides the suspense leg and never a merchant wallet.
        let context = refund_post_context(merchant, "LYD", None, Some(suspense));
        assert_eq!(
            context.accounts.get(&AccountType::Suspense),
            Some(&suspense)
        );
        assert!(!context.accounts.contains_key(&AccountType::MerchantWallet));

        // A wallet-target refund carries the explicit wallet and no suspense override.
        let context = refund_post_context(merchant, "LYD", Some(wallet), None);
        assert_eq!(
            context.accounts.get(&AccountType::MerchantWallet),
            Some(&wallet)
        );
        assert!(!context.accounts.contains_key(&AccountType::Suspense));
    }

    fn dec(raw: &str) -> Decimal {
        use std::str::FromStr;
        Decimal::from_str(raw).expect("test decimal")
    }

    #[test]
    fn only_the_merchant_direct_zero_commission_refund_has_an_empty_template() {
        assert!(empty_refund_template_by_design(
            LedgerScenario::MerchantDirectConfirmation,
            Some(LedgerScenarioStage::Refund),
            Decimal::ZERO
        ));
        // A commission reversal has lines, so the template must never be skipped.
        assert!(!empty_refund_template_by_design(
            LedgerScenario::MerchantDirectConfirmation,
            Some(LedgerScenarioStage::Refund),
            dec("0.0300")
        ));
        assert!(!empty_refund_template_by_design(
            LedgerScenario::MerchantDirectConfirmation,
            Some(LedgerScenarioStage::Netting),
            Decimal::ZERO
        ));
        assert!(!empty_refund_template_by_design(
            LedgerScenario::FullRefund,
            None,
            Decimal::ZERO
        ));
        assert!(!empty_refund_template_by_design(
            LedgerScenario::InternalRefund,
            None,
            Decimal::ZERO
        ));

        // The real builder still reports the empty template; the finalizer only tolerates it for
        // the documented merchant-direct zero-commission refund.
        let error = build_ledger_template(
            LedgerScenario::MerchantDirectConfirmation,
            &TemplateInput {
                amount: dec("10"),
                commission_amount: Some(Decimal::ZERO),
                merchant_amount: Some(dec("10")),
                stage: Some(LedgerScenarioStage::Refund),
                ..TemplateInput::default()
            },
            "LYD",
        )
        .expect_err("the empty merchant-direct refund template");
        assert_eq!(error.code, "INVALID_JOURNAL_TEMPLATE");

        // With a commission the same scenario builds a two-line template.
        let template = build_ledger_template(
            LedgerScenario::MerchantDirectConfirmation,
            &TemplateInput {
                amount: dec("10"),
                commission_amount: Some(dec("0.3000")),
                merchant_amount: Some(dec("9.7000")),
                stage: Some(LedgerScenarioStage::Refund),
                ..TemplateInput::default()
            },
            "LYD",
        )
        .expect("commission reversal template");
        assert_eq!(template.lines.len(), 2);
    }

    #[test]
    fn a_zero_amount_refund_template_is_not_the_documented_empty_one() {
        // `build_ledger_template` also answers INVALID_JOURNAL_TEMPLATE for a non-empty scenario
        // when the template has no line; the finalizer must not treat that as "no posting".
        let error = build_ledger_template(
            LedgerScenario::MerchantDirectConfirmation,
            &TemplateInput {
                amount: dec("10"),
                commission_amount: Some(Decimal::ZERO),
                merchant_amount: Some(dec("10")),
                stage: Some(LedgerScenarioStage::Confirm),
                ..TemplateInput::default()
            },
            "LYD",
        )
        .expect_err("a confirmation without commission");
        assert_eq!(error.code, "INVALID_JOURNAL_TEMPLATE");
        assert!(!empty_refund_template_by_design(
            LedgerScenario::MerchantDirectConfirmation,
            Some(LedgerScenarioStage::Confirm),
            Decimal::ZERO
        ));
    }

    #[test]
    fn netting_amount_is_the_typescript_formula() {
        // min(receivable, max(0, wallet - open cash-outs)), truncated to 4 dp, never negative.
        assert_eq!(
            compute_netting_amount(dec("10"), dec("125"), dec("0")),
            dec("10")
        );
        assert_eq!(
            compute_netting_amount(dec("500"), dec("125"), dec("100")),
            dec("25")
        );
        assert_eq!(
            compute_netting_amount(dec("500"), dec("100"), dec("125")),
            Decimal::ZERO
        );
        assert_eq!(
            compute_netting_amount(dec("0"), dec("100"), dec("0")),
            Decimal::ZERO
        );
        // Rounds DOWN to the money scale, so a fractional receivable can never over-collect.
        assert_eq!(
            compute_netting_amount(dec("1.23456"), dec("100"), dec("0")),
            dec("1.2345")
        );
    }

    #[test]
    fn netting_ref_ids_are_merchant_and_run_scoped() {
        let merchant = Uuid::parse_str("0190a5c4-0000-7000-8000-000000000001").expect("merchant");
        let account = Uuid::parse_str("0190a5c4-0000-7000-8000-0000000000aa").expect("account");
        assert_eq!(netting_ref_prefix(merchant), format!("netting:{merchant}:"));
        assert_eq!(
            netting_ref_id(merchant, "cashout:c1", account),
            format!("netting:{merchant}:cashout:c1:{account}")
        );
        // A different run key (the daily run) is a different idempotency key.
        assert_ne!(
            netting_ref_id(merchant, "cashout:c1", account),
            netting_ref_id(merchant, "daily:2026-11-30", account)
        );
        assert_eq!(OPEN_CASHOUT_STATES, ["PENDING", "PROCESSING"]);
    }

    #[test]
    fn netting_decision_needs_a_positive_receivable() {
        // Nothing owed: no candidate, even when the wallet has money and nothing is reserved.
        assert!(!netting_is_due("LYD", "LYD", Decimal::ZERO, false));
        // A negative bucket (a refund reversal beyond the recognition) is not collected either.
        assert!(!netting_is_due("LYD", "LYD", dec("-0.5000"), false));
        assert!(netting_is_due("LYD", "LYD", dec("0.0001"), false));
    }

    #[test]
    fn netting_decision_is_per_currency() {
        // The cash-out of a LYD wallet may only net LYD receivable, even when the same merchant
        // owes USD on another receivable account.
        assert!(netting_is_due("LYD", "LYD", dec("10"), false));
        assert!(netting_is_due("LYD", " LYD ", dec("10"), false));
        assert!(!netting_is_due("LYD", "USD", dec("10"), false));
        assert!(!netting_is_due("LYD", "EUR", dec("10"), false));
    }

    #[test]
    fn netting_decision_is_idempotent_per_cashout_run() {
        // `netting:<merchantId>:cashout:<cashoutId>:<accountId>` already posted: never net twice.
        assert!(!netting_is_due("LYD", "LYD", dec("10"), true));
    }

    #[test]
    fn netting_decision_collects_above_the_receivable_ceiling() {
        // The ceiling pauses new merchant-direct attempts in pg-guard; it must not stop a
        // collection. A receivable far above any ceiling still nets what the wallet can cover.
        assert_eq!(
            compute_netting_amount(dec("500"), dec("200"), dec("50")),
            dec("150")
        );
        // ... and never more than the available balance.
        assert_eq!(
            compute_netting_amount(dec("500"), dec("200"), dec("200")),
            Decimal::ZERO
        );
    }

    #[test]
    fn cashout_netting_outcome_reports_the_available_balance() {
        let outcome = CashoutNettingOutcome {
            wallet_balance: dec("100"),
            netted: dec("10"),
            receivable_before: dec("10"),
            dry_run: false,
        };
        assert_eq!(outcome.available_after_netting(), dec("90"));
        // Nothing netted (nothing owed, no available balance, or a dry run): the payout sees the
        // whole balance.
        let untouched = CashoutNettingOutcome {
            wallet_balance: dec("100"),
            netted: Decimal::ZERO,
            receivable_before: Decimal::ZERO,
            dry_run: true,
        };
        assert_eq!(untouched.available_after_netting(), dec("100"));
    }

    #[test]
    fn partial_refund_commission_splits_with_4dp_half_up_rounding() {
        // 30.0000 commission on 100.0000 gross; partial refund of 33.3333 => 9.99999 => 10.0000
        assert_eq!(
            proportional_refund_commission(dec("30.0000"), dec("33.3333"), dec("100.0000")),
            dec("10.0000")
        );
        // 1.0005 commission on 3.0000 gross, refund 1.0000 => 0.3335
        assert_eq!(
            proportional_refund_commission(dec("1.0005"), dec("1.0000"), dec("3.0000")),
            dec("0.3335")
        );
        // Full refund returns full commission
        assert_eq!(
            proportional_refund_commission(dec("3.0000"), dec("100.0000"), dec("100.0000")),
            dec("3.0000")
        );
    }

    #[test]
    fn aml_release_includes_fee_accrual_legs_when_present() {
        let template = build_ledger_template(
            LedgerScenario::AmlHoldAndRelease,
            &TemplateInput {
                amount: dec("100.0000"),
                commission_amount: Some(dec("3.0000")),
                merchant_amount: Some(dec("97.0000")),
                gateway_fee_amount: Some(dec("1.2500")),
                stage: Some(LedgerScenarioStage::Release),
                ..TemplateInput::default()
            },
            "LYD",
        )
        .expect("balanced release with fee accrual");
        assert_eq!(template.lines.len(), 5);
    }
}
