//! Generator 07 — refunds, chargebacks (disputes), cash-outs and manual adjustments.
//!
//! Port of `core-back/prisma/syntheticSeeder/generators/07_disputesCashoutsAdjustments.ts`.
//!
//! Every executed adjustment carries the journal entry the real executor (`executeAdjustment`)
//! would post, with the engine's own template, keyed `(ADJUSTMENT|DISPUTE_OUTCOME, id)`. The attempt
//! status is advanced along `SUCCEEDED -> REFUNDED | PARTIALLY_REFUNDED | DISPUTED` only when the
//! event happened before the simulation clock. Cash-outs and manual debits are sized so that a
//! wallet never goes below zero at any instant (the negative-balance ceiling would otherwise hold
//! them in a P1 case).

use std::collections::BTreeMap;

use chrono::NaiveDateTime;
use rust_decimal::{Decimal, RoundingStrategy};

use crate::synthetic_seed::builders::{
    add_days, add_minutes, between, ensure_system_accounts, post_template, sha256_like,
    with_ref_type, PostingContext,
};
use crate::synthetic_seed::context::{AttemptKind, MerchantInfo, OwnershipMode, SeederContext};
use crate::synthetic_seed::dataset::{Field, Row};
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::ledger_templates::{
    build_ledger_template, refund_scenario_for, LedgerScenario, LedgerStage, Template,
    TemplateInput,
};
use crate::synthetic_seed::money::{decimal_of, money, round4};

/// `DISPUTE_STATUS` weights.
const DISPUTE_STATUS: [(&str, f64); 6] = [
    ("OPENED", 20.0),
    ("EVIDENCE_REQUESTED", 15.0),
    ("EVIDENCE_SUBMITTED", 15.0),
    ("WON", 22.0),
    ("LOST", 18.0),
    ("EXPIRED", 10.0),
];
const CASHOUT_STATE_OLD: [(&str, f64); 2] = [("COMPLETE", 86.0), ("REJECTED", 14.0)];
const OPEN_REFUND_STATE: [(&str, f64); 4] = [
    ("DRAFT", 15.0),
    ("PENDING_REVIEW", 45.0),
    ("APPROVED", 20.0),
    ("REJECTED", 20.0),
];
const MANUAL_TYPE: [(&str, f64); 3] = [
    ("MANUAL_CREDIT", 35.0),
    ("MANUAL_DEBIT", 45.0),
    ("CORRECTION", 20.0),
];
const MANUAL_STATE: [(&str, f64); 5] = [
    ("EXECUTED", 55.0),
    ("PENDING_REVIEW", 20.0),
    ("DRAFT", 8.0),
    ("APPROVED", 7.0),
    ("REJECTED", 10.0),
];

fn r2(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

fn r4(value: Decimal) -> Decimal {
    round4(value)
}

/// Appends one status to the attempt path and its timestamp (`advance`).
fn advance(
    ctx: &mut SeederContext,
    attempt_index: usize,
    status: &str,
    at: NaiveDateTime,
) -> Result<(), SyntheticSeedError> {
    let Some(attempt_id) = ctx
        .dataset
        .payment_attempts
        .get(attempt_index)
        .and_then(Row::id)
        .map(str::to_string)
    else {
        return Err(SyntheticSeedError::generation(
            "an attempt row has no id while advancing its status",
        ));
    };
    let Some(info) = ctx.meta.attempts.get_mut(&attempt_id) else {
        return Err(SyntheticSeedError::generation(format!(
            "attempt {attempt_id} has no meta row while advancing its status"
        )));
    };
    info.path.push(status.to_string());
    info.times.push(at);
    if let Some(row) = ctx.dataset.payment_attempts.get_mut(attempt_index) {
        row.put("status", status.to_string());
        row.put("updatedAt", at);
    }
    Ok(())
}

/// Posts a template under an explicit reference type (`execJournal`).
fn post_as(
    ctx: &mut SeederContext,
    template: Template,
    ref_type: Option<&'static str>,
    ref_id: &str,
    context: &PostingContext,
    at: NaiveDateTime,
) -> Result<String, SyntheticSeedError> {
    let template = match ref_type {
        Some(ref_type) => with_ref_type(&template, ref_type),
        None => template,
    };
    post_template(ctx, &template, ref_id, context, at)
}

fn accounts_of(ctx: &SeederContext, attempt_id: &str) -> PostingContext {
    let mut context = PostingContext::new();
    if let Some(info) = ctx.meta.attempts.get(attempt_id) {
        context = context.with_account("MERCHANT_WALLET", info.wallet_gl_account_id.clone());
    }
    context
}

/// The wallet posting context of one attempt (`accountsOf`).
fn attempt_accounts(ctx: &SeederContext, attempt: &Row, attempt_id: &str) -> PostingContext {
    let mut context = accounts_of(ctx, attempt_id)
        .with_currency("LYD")
        .with_env(attempt.text_or("env", "LIVE"));
    if let Some(merchant_id) = attempt.text("merchantId") {
        context = context.with_merchant(merchant_id.to_string());
    }
    if let Some(credential_set_id) = attempt.text("credentialSetId") {
        context = context.with_credential_set(credential_set_id.to_string());
    }
    context
}

fn merchant_accounts(merchant_id: &str, wallet_gl: &str) -> PostingContext {
    PostingContext::new()
        .with_currency("LYD")
        .with_merchant(merchant_id.to_string())
        .with_account("MERCHANT_WALLET", wallet_gl.to_string())
}

/// The wallet balance timeline (`timelines` + `record`).
type Timeline = BTreeMap<String, Vec<(i64, Decimal)>>;

fn record(timeline: &mut Timeline, gl_account_id: &str, at: NaiveDateTime, delta: Decimal) {
    timeline
        .entry(gl_account_id.to_string())
        .or_default()
        .push((at.and_utc().timestamp_millis(), delta));
}

/// Can `amount` leave the wallet at `at` with the running balance never below `reserve` afterwards?
fn can_withdraw(
    timeline: &Timeline,
    gl_account_id: &str,
    at: NaiveDateTime,
    amount: Decimal,
    reserve: Decimal,
) -> bool {
    let at_ms = at.and_utc().timestamp_millis();
    let mut events: Vec<(i64, Decimal)> = timeline.get(gl_account_id).cloned().unwrap_or_default();
    events.push((at_ms, -amount));
    events.sort_by_key(|(when, _)| *when);
    let mut running = Decimal::ZERO;
    for (when, delta) in events {
        running += delta;
        if when >= at_ms && running < reserve {
            return false;
        }
    }
    true
}

fn split_commission(attempt: &Row, amount: Decimal) -> (Decimal, Decimal) {
    let total = attempt.amount("totalChargedAmount").unwrap_or_default();
    let commission = if total.is_zero() {
        Decimal::ZERO
    } else {
        let platform = attempt
            .amount("platformCommissionAmount")
            .unwrap_or_default();
        r4(platform * amount / total)
    };
    (commission, amount - commission)
}

/// Builds the refunds, disputes, cash-outs and manual adjustments (`generateDisputesCashoutsAdjustments`).
pub fn generate_disputes_cashouts_adjustments(
    ctx: &mut SeederContext,
) -> Result<(), SyntheticSeedError> {
    ensure_system_accounts(ctx)?;
    let end = ctx.timeline.end;

    // The settled attempts that can be refunded or disputed (NORMAL and LATE_SUCCESS only).
    let mut settled: Vec<usize> = Vec::new();
    for (index, attempt) in ctx.dataset.payment_attempts.iter().enumerate() {
        let Some(id) = attempt.id() else {
            continue;
        };
        let Some(info) = ctx.meta.attempts.get(id) else {
            continue;
        };
        if attempt.text("status") == Some("SUCCEEDED")
            && matches!(info.kind, AttemptKind::Normal | AttemptKind::LateSuccess)
            && attempt.time("terminalAt").is_some()
        {
            settled.push(index);
        }
    }

    // ----------------------------------------------------------------- refunds
    for index in settled.clone() {
        let Some(attempt_id) = ctx.dataset.payment_attempts[index].id().map(str::to_string) else {
            continue;
        };
        let Some(info) = ctx.meta.attempts.get(&attempt_id).cloned() else {
            continue;
        };
        let full = match info.post_settlement.as_deref() {
            Some("REFUNDED") => true,
            Some("PARTIALLY_REFUNDED") => false,
            _ => continue,
        };
        add_refund(ctx, index, full)?;
    }

    // ---------------------------------------------------------------- disputes
    // Only platform-cleared payments are disputed (a card chargeback needs the platform-held
    // reserve; MERCHANT_DIRECT money never sits in clearing).
    let disputable: Vec<usize> = settled
        .iter()
        .copied()
        .filter(|index| {
            let Some(id) = ctx.dataset.payment_attempts[*index].id() else {
                return false;
            };
            let Some(info) = ctx.meta.attempts.get(id) else {
                return false;
            };
            ctx.dataset.payment_attempts[*index].text("status") == Some("SUCCEEDED")
                && info.ownership_mode == OwnershipMode::PlatformClearing
        })
        .collect();
    let mut wanted: Vec<String> = Vec::new();
    for index in &disputable {
        let Some(row) = ctx.dataset.payment_attempts.get(*index) else {
            continue;
        };
        let Some(id) = row.id().map(str::to_string) else {
            continue;
        };
        let disputed = ctx
            .meta
            .attempts
            .get(&id)
            .and_then(|info| info.post_settlement.as_deref())
            == Some("DISPUTED");
        if disputed && !wanted.contains(&id) {
            wanted.push(id);
        }
    }
    let extra = ctx.config.volumes.disputes.saturating_sub(wanted.len());
    for _ in 0..extra {
        if disputable.is_empty() {
            break;
        }
        let pick = disputable[ctx.rng.int(0, disputable.len() as i64 - 1) as usize];
        if let Some(id) = ctx.dataset.payment_attempts[pick].id().map(str::to_string) {
            if !wanted.contains(&id) {
                wanted.push(id);
            }
        }
    }
    let dispute_cap = ctx.config.volumes.disputes.max(1) * 2;
    let mut dispute_count = 0_usize;
    for attempt_id in wanted {
        if dispute_count >= dispute_cap {
            break;
        }
        let Some(index) = ctx
            .dataset
            .payment_attempts
            .iter()
            .position(|row| row.id() == Some(attempt_id.as_str()))
        else {
            continue;
        };
        let Some(attempt) = ctx.dataset.payment_attempts.get(index).cloned() else {
            continue;
        };
        if attempt.text("status") != Some("SUCCEEDED") {
            continue;
        }
        let Some(info) = ctx.meta.attempts.get(&attempt_id).cloned() else {
            continue;
        };
        let Some(route) = attempt.text("routeId").and_then(|route_id| {
            ctx.refs
                .routes
                .iter()
                .find(|route| route.id == route_id)
                .cloned()
        }) else {
            continue;
        };
        let terminal_at = attempt.time("terminalAt").unwrap_or(ctx.timeline.start);
        let opened_at = add_minutes(terminal_at, ctx.rng.int(2 * 24 * 60, 45 * 24 * 60));
        if opened_at > end {
            continue;
        }
        let status = ctx.rng.weighted(&DISPUTE_STATUS).unwrap_or("OPENED");
        let outcome = matches!(status, "WON" | "LOST" | "EXPIRED");
        let outcome_at = if outcome {
            Some(between(
                ctx,
                add_days(opened_at, 5),
                add_days(opened_at, 40),
            ))
        } else {
            None
        };
        if outcome_at.is_some_and(|at| at > end) {
            continue;
        }
        let dispute_id = ctx.next_id("dispute")?;
        let adjustment_id = ctx.next_id("adjustment")?;
        let external_ref = format!(
            "DSP-{}-{}",
            ctx.config.namespace.to_ascii_uppercase(),
            sha256_like(ctx, &attempt_id)
                .get(0..12)
                .unwrap_or("000000000000")
                .to_ascii_uppercase()
        );
        let total = attempt.amount("totalChargedAmount").unwrap_or_default();
        let commission = attempt
            .amount("platformCommissionAmount")
            .unwrap_or_default()
            .min(total);
        let merchant = total - commission;
        let accounts = attempt_accounts(ctx, &attempt, &attempt_id);
        // Intake: the reserve is escrowed in the same transaction as the draft.
        let reserve = build_ledger_template(
            LedgerScenario::ChargebackReserveAndLost,
            &TemplateInput::amount(total)
                .with_commission(commission)
                .with_merchant(merchant)
                .with_stage(LedgerStage::Reserve),
        )?;
        post_as(
            ctx,
            reserve,
            Some("DISPUTE_OUTCOME"),
            &dispute_id,
            &accounts,
            opened_at,
        )?;
        let mut adjustment_state = "PENDING_REVIEW";
        let mut journal_entry_id: Option<String> = None;
        let mut updated_at = opened_at;
        if let Some(at) = outcome_at {
            let template = if status == "WON" {
                build_ledger_template(
                    LedgerScenario::ChargebackWon,
                    &TemplateInput::amount(total)
                        .with_commission(commission)
                        .with_merchant(merchant),
                )?
            } else {
                build_ledger_template(
                    LedgerScenario::ChargebackReserveAndLost,
                    &TemplateInput::amount(total)
                        .with_commission(commission)
                        .with_merchant(merchant)
                        .with_stage(LedgerStage::Lost),
                )?
            };
            journal_entry_id = Some(post_as(
                ctx,
                template,
                Some("DISPUTE_OUTCOME"),
                &adjustment_id,
                &accounts,
                at,
            )?);
            adjustment_state = "EXECUTED";
            updated_at = at;
        }
        let evidence_json = if matches!(status, "EVIDENCE_SUBMITTED" | "WON" | "LOST") {
            serde_json::json!({"documents": ["receipt.pdf", "delivery-note.pdf"]})
        } else {
            serde_json::Value::Null
        };
        crate::push_row!(
            ctx.dataset.disputes,
            Row::new()
                .set("id", dispute_id.clone())
                .set("createdAt", opened_at)
                .set("updatedAt", updated_at)
                .set("attemptId", attempt_id.clone())
                .set("gatewayId", route.gateway_id.clone())
                .set("railId", route.rail_id.clone())
                .set("externalDisputeRef", external_ref.clone())
                .set(
                    "source",
                    ctx.rng
                        .weighted(&[("WEBHOOK", 70.0), ("STATEMENT", 20.0), ("MANUAL", 10.0)])
                        .unwrap_or("WEBHOOK")
                        .to_string(),
                )
                .set(
                    "reasonCode",
                    ctx.rng
                        .pick(&[
                            "FRAUD",
                            "PRODUCT_NOT_RECEIVED",
                            "DUPLICATE",
                            "AUTHORIZATION_ISSUE",
                            "OTHER",
                        ])
                        .copied()
                        .unwrap_or("OTHER")
                        .to_string(),
                )
                .set("amount", money(total))
                .set("currency", "LYD")
                .set("status", status.to_string())
                .set("openedAt", opened_at)
                .set("evidenceDueAt", add_days(opened_at, ctx.rng.int(7, 21)))
                .set(
                    "outcomeAt",
                    outcome_at.map(Field::from).unwrap_or(Field::Null),
                )
                .set("adjustmentId", adjustment_id.clone())
                .set("evidenceJson", evidence_json),
        );
        crate::push_row!(
            ctx.dataset.adjustments,
            Row::new()
                .set("id", adjustment_id)
                .set("createdAt", opened_at)
                .set("updatedAt", updated_at)
                .set("type", "CHARGEBACK")
                .set("targetGlAccountId", info.wallet_gl_account_id.clone())
                .set("sourceAttemptId", attempt_id.clone())
                .set("disputeId", dispute_id.clone())
                .set("draftedBySystem", true)
                .set("amount", money(total))
                .set("reverseCommission", true)
                .set(
                    "reason",
                    format!("Chargeback drafted for dispute {external_ref}"),
                )
                .set("externalDisputeRef", external_ref)
                .set("providerRefundRef", Field::Null)
                .set("state", adjustment_state.to_string())
                .set(
                    "journalEntryId",
                    journal_entry_id.map(Field::from).unwrap_or(Field::Null),
                ),
        );
        advance(ctx, index, "DISPUTED", opened_at)?;
        if let Some(meta) = ctx.meta.attempts.get_mut(&attempt_id) {
            meta.dispute_at = Some(opened_at);
        }
        dispute_count += 1;
    }

    // ------------------------------------------- wallet timelines (balance guard)
    let wallet_accounts: std::collections::BTreeSet<String> = ctx
        .dataset
        .wallets
        .iter()
        .filter_map(|wallet| wallet.text("glAccountId").map(str::to_string))
        .collect();
    let mut timeline: Timeline = BTreeMap::new();
    for line in &ctx.dataset.journal_lines {
        let Some(gl_account_id) = line.text("glAccountId") else {
            continue;
        };
        if !wallet_accounts.contains(gl_account_id) {
            continue;
        }
        let amount = line.amount("amount").unwrap_or_default();
        let delta = if line.text("direction") == Some("CREDIT") {
            amount
        } else {
            -amount
        };
        record(
            &mut timeline,
            gl_account_id,
            line.time("createdAt").unwrap_or(ctx.timeline.start),
            delta,
        );
    }

    // ----------------------------------------------------------- cash-outs
    let merchant_infos: Vec<MerchantInfo> = ctx
        .meta
        .merchants
        .values()
        .filter(|merchant| {
            merchant.activated_at.is_some()
                && matches!(merchant.status.as_str(), "ACTIVE" | "SUSPENDED" | "CLOSED")
        })
        .cloned()
        .collect();
    let mut cashout_count = 0_usize;
    let reserve_buffer = Decimal::new(20, 0);
    let mut attempt_no = 0_usize;
    while attempt_no < ctx.config.volumes.cashouts * 4
        && cashout_count < ctx.config.volumes.cashouts
        && !merchant_infos.is_empty()
    {
        attempt_no += 1;
        let merchant =
            merchant_infos[ctx.rng.int(0, merchant_infos.len() as i64 - 1) as usize].clone();
        let Some(wallet) = merchant.wallets.first().cloned() else {
            continue;
        };
        let recent = ctx.rng.chance(12.0) && merchant.status == "ACTIVE";
        let Some(activated_at) = merchant.activated_at else {
            continue;
        };
        let lo = add_days(activated_at, 7);
        let hi = (merchant.stopped_at.unwrap_or(end) - chrono::Duration::days(1))
            .min(end - chrono::Duration::hours(4));
        if hi <= lo {
            continue;
        }
        let created_at = if recent {
            end - chrono::Duration::hours(ctx.rng.int(2, 60))
        } else {
            between(ctx, lo, hi)
        };
        if created_at > hi && !recent {
            continue;
        }
        let requested = r4(decimal_of(&ctx.rng.decimal_text(50.0, 25_000.0, 4))?);
        let mut approved = requested;
        let mut shrink = 0;
        while shrink < 6
            && !can_withdraw(
                &timeline,
                &wallet.gl_account_id,
                created_at,
                approved,
                reserve_buffer,
            )
        {
            approved = r4(approved / Decimal::new(2, 0));
            shrink += 1;
        }
        if approved < Decimal::new(50, 0)
            || !can_withdraw(
                &timeline,
                &wallet.gl_account_id,
                created_at,
                approved,
                reserve_buffer,
            )
        {
            continue;
        }
        let payout_bank = ctx
            .dataset
            .merchants
            .iter()
            .find(|row| row.id() == Some(merchant.id.as_str()))
            .and_then(|row| row.json("payoutBankDetailsJson").cloned())
            .unwrap_or_else(|| serde_json::json!({"bank": "Jumhouria Bank"}));
        let state = if recent {
            ctx.rng
                .weighted(&[("PENDING", 70.0), ("PROCESSING", 30.0)])
                .unwrap_or("PENDING")
        } else {
            ctx.rng.weighted(&CASHOUT_STATE_OLD).unwrap_or("COMPLETE")
        };
        let cashout_id = ctx.next_id("cashout")?;
        let mut adjustment_id: Option<String> = None;
        let mut updated_at = created_at;
        if matches!(state, "COMPLETE" | "REJECTED") {
            let decided_at = add_minutes(created_at, ctx.rng.int(4 * 60, 72 * 60));
            if decided_at > end {
                continue;
            }
            let adjustment = ctx.next_id("adjustment")?;
            updated_at = decided_at;
            let mut journal_entry_id: Option<String> = None;
            if state == "COMPLETE" {
                let template = build_ledger_template(
                    LedgerScenario::Cashout,
                    &TemplateInput::amount(approved),
                )?;
                journal_entry_id = Some(post_as(
                    ctx,
                    template,
                    Some("ADJUSTMENT"),
                    &adjustment,
                    &merchant_accounts(&merchant.id, &wallet.gl_account_id),
                    decided_at,
                )?);
                record(&mut timeline, &wallet.gl_account_id, decided_at, -approved);
            }
            crate::push_row!(
                ctx.dataset.adjustments,
                Row::new()
                    .set("id", adjustment.clone())
                    .set("createdAt", decided_at)
                    .set("updatedAt", decided_at)
                    .set("type", "CASHOUT_SUBTRACTION")
                    .set("targetGlAccountId", wallet.gl_account_id.clone())
                    .set("sourceAttemptId", Field::Null)
                    .set("disputeId", Field::Null)
                    .set("draftedBySystem", false)
                    .set("amount", money(approved))
                    .set("reverseCommission", false)
                    .set(
                        "reason",
                        if state == "COMPLETE" {
                            format!("Cash-out execution for request {cashout_id}")
                        } else {
                            format!(
                                "Cash-out rejected for request {cashout_id}: payout account under review"
                            )
                        },
                    )
                    .set("externalDisputeRef", Field::Null)
                    .set("providerRefundRef", Field::Null)
                    .set(
                        "state",
                        if state == "COMPLETE" {
                            "EXECUTED"
                        } else {
                            "REJECTED"
                        },
                    )
                    .set(
                        "journalEntryId",
                        journal_entry_id.map(Field::from).unwrap_or(Field::Null),
                    ),
            );
            adjustment_id = Some(adjustment);
        }
        crate::push_row!(
            ctx.dataset.cashout_requests,
            Row::new()
                .set("id", cashout_id)
                .set("createdAt", created_at)
                .set("updatedAt", updated_at)
                .set("merchantId", merchant.id.clone())
                .set("walletId", wallet.id.clone())
                .set("amount", money(approved))
                .set("destinationBankJson", payout_bank)
                .set("state", state.to_string())
                .set(
                    "adjustmentId",
                    adjustment_id.map(Field::from).unwrap_or(Field::Null),
                ),
        );
        cashout_count += 1;
    }

    // ------------------------------------------------- manual adjustments
    let needed = ctx
        .config
        .volumes
        .adjustments
        .saturating_sub(ctx.dataset.adjustments.len());
    let with_wallets: Vec<MerchantInfo> = merchant_infos
        .iter()
        .filter(|merchant| !merchant.wallets.is_empty())
        .cloned()
        .collect();
    for _ in 0..needed {
        if with_wallets.is_empty() {
            break;
        }
        let merchant = with_wallets[ctx.rng.int(0, with_wallets.len() as i64 - 1) as usize].clone();
        let wallet = merchant.wallets[0].clone();
        let adjustment_type = ctx.rng.weighted(&MANUAL_TYPE).unwrap_or("MANUAL_DEBIT");
        let state = ctx.rng.weighted(&MANUAL_STATE).unwrap_or("EXECUTED");
        let Some(activated_at) = merchant.activated_at else {
            continue;
        };
        let lo = add_days(activated_at, 3);
        let hi = (merchant.stopped_at.unwrap_or(end) - chrono::Duration::hours(1))
            .min(end - chrono::Duration::hours(1));
        if hi <= lo {
            continue;
        }
        let created_at = if matches!(state, "PENDING_REVIEW" | "DRAFT" | "APPROVED") {
            between(ctx, lo.max(end - chrono::Duration::days(20)), hi)
        } else {
            between(ctx, lo, hi)
        };
        let amount = r4(decimal_of(&ctx.rng.decimal_text(5.0, 200.0, 4))?);
        let adjustment_id = ctx.next_id("adjustment")?;
        let mut journal_entry_id: Option<String> = None;
        let mut updated_at = created_at;
        if state == "EXECUTED" {
            let at = add_minutes(created_at, ctx.rng.int(60, 48 * 60));
            if at > end {
                continue;
            }
            if adjustment_type == "MANUAL_DEBIT"
                && !can_withdraw(&timeline, &wallet.gl_account_id, at, amount, reserve_buffer)
            {
                continue;
            }
            let context = merchant_accounts(&merchant.id, &wallet.gl_account_id);
            journal_entry_id = match adjustment_type {
                "MANUAL_DEBIT" => {
                    let template = build_ledger_template(
                        LedgerScenario::Cashout,
                        &TemplateInput::amount(amount),
                    )?;
                    record(&mut timeline, &wallet.gl_account_id, at, -amount);
                    Some(post_as(
                        ctx,
                        template,
                        Some("ADJUSTMENT"),
                        &adjustment_id,
                        &context,
                        at,
                    )?)
                }
                "MANUAL_CREDIT" => {
                    let template = build_ledger_template(
                        LedgerScenario::InternalConfirmation,
                        &TemplateInput::amount(amount)
                            .with_commission(Decimal::ZERO)
                            .with_merchant(amount),
                    )?;
                    record(&mut timeline, &wallet.gl_account_id, at, amount);
                    Some(post_as(
                        ctx,
                        template,
                        Some("ADJUSTMENT"),
                        &adjustment_id,
                        &context,
                        at,
                    )?)
                }
                _ => {
                    let template = build_ledger_template(
                        LedgerScenario::FeeVarianceTrueUp,
                        &TemplateInput::amount(amount).with_variance_amount(amount),
                    )?;
                    Some(post_as(ctx, template, None, &adjustment_id, &context, at)?)
                }
            };
            updated_at = at;
        }
        let reason = match adjustment_type {
            "CORRECTION" => "Gateway fee variance true-up",
            "MANUAL_CREDIT" => "Goodwill credit after a failed settlement",
            _ => "Manual debit: duplicate payout reversal",
        };
        crate::push_row!(
            ctx.dataset.adjustments,
            Row::new()
                .set("id", adjustment_id)
                .set("createdAt", created_at)
                .set("updatedAt", updated_at)
                .set("type", adjustment_type.to_string())
                .set("targetGlAccountId", wallet.gl_account_id.clone())
                .set("sourceAttemptId", Field::Null)
                .set("disputeId", Field::Null)
                .set("draftedBySystem", false)
                .set("amount", money(amount))
                .set("reverseCommission", false)
                .set("reason", reason.to_string())
                .set("externalDisputeRef", Field::Null)
                .set("providerRefundRef", Field::Null)
                .set("state", state.to_string())
                .set(
                    "journalEntryId",
                    journal_entry_id.map(Field::from).unwrap_or(Field::Null),
                ),
        );
    }

    // Open refund requests that were not executed yet (no ledger effect).
    let open_refunds = (ctx.config.volumes.adjustments as f64 * 0.05).round() as usize;
    let candidates: Vec<usize> = settled
        .iter()
        .copied()
        .filter(|index| {
            ctx.dataset.payment_attempts[*index].text("status") == Some("SUCCEEDED")
                && ctx.dataset.payment_attempts[*index]
                    .time("terminalAt")
                    .is_some_and(|at| at > end - chrono::Duration::days(25))
        })
        .collect();
    for _ in 0..open_refunds {
        if candidates.is_empty() {
            break;
        }
        let index = candidates[ctx.rng.int(0, candidates.len() as i64 - 1) as usize];
        let Some(attempt) = ctx.dataset.payment_attempts.get(index).cloned() else {
            continue;
        };
        let Some(attempt_id) = attempt.id().map(str::to_string) else {
            continue;
        };
        let created_at = between(
            ctx,
            attempt.time("terminalAt").unwrap_or(ctx.timeline.start),
            end,
        );
        let state = ctx
            .rng
            .weighted(&OPEN_REFUND_STATE)
            .unwrap_or("PENDING_REVIEW");
        let wallet_gl = ctx
            .meta
            .attempts
            .get(&attempt_id)
            .map(|info| info.wallet_gl_account_id.clone())
            .unwrap_or_default();
        let amount = attempt
            .money("totalChargedAmount")
            .unwrap_or_else(|| "0.0000".to_string());
        crate::push_row!(
            ctx.dataset.adjustments,
            Row::new()
                .set("id", ctx.next_id("adjustment")?)
                .set("createdAt", created_at)
                .set("updatedAt", created_at)
                .set("type", "REFUND")
                .set("targetGlAccountId", wallet_gl)
                .set("sourceAttemptId", attempt_id)
                .set("disputeId", Field::Null)
                .set("draftedBySystem", false)
                .set("amount", amount)
                .set("reverseCommission", true)
                .set("reason", "Merchant-requested refund")
                .set("externalDisputeRef", Field::Null)
                .set("providerRefundRef", Field::Null)
                .set("state", state.to_string())
                .set("journalEntryId", Field::Null),
        );
    }
    Ok(())
}

/// Adds one executed refund and advances the attempt (`addRefund`).
fn add_refund(
    ctx: &mut SeederContext,
    index: usize,
    full: bool,
) -> Result<bool, SyntheticSeedError> {
    let end = ctx.timeline.end;
    let Some(attempt) = ctx.dataset.payment_attempts.get(index).cloned() else {
        return Ok(false);
    };
    let Some(attempt_id) = attempt.id().map(str::to_string) else {
        return Ok(false);
    };
    let Some(info) = ctx.meta.attempts.get(&attempt_id).cloned() else {
        return Ok(false);
    };
    let terminal_at = match attempt.time("terminalAt") {
        Some(at) => at,
        None => return Ok(false),
    };
    let at = add_minutes(terminal_at, ctx.rng.int(60, 20 * 24 * 60));
    if at > end {
        return Ok(false);
    }
    let total = attempt.amount("totalChargedAmount").unwrap_or_default();
    let amount = if full {
        total
    } else {
        let percent = Decimal::from(ctx.rng.int(30, 70));
        r4(r2(total * percent / Decimal::new(100, 0)))
    };
    if amount <= Decimal::ZERO {
        return Ok(false);
    }
    let (commission, merchant) = split_commission(&attempt, amount);
    let (scenario, stage, _) = refund_scenario_for(info.ownership_mode);
    let mut input = TemplateInput::amount(amount)
        .with_commission(commission)
        .with_merchant(merchant);
    if let Some(stage) = stage {
        input = input.with_stage(stage);
    }
    let template = build_ledger_template(scenario, &input)?;
    // A merchant-direct refund only reverses commission. With none to reverse nothing would be
    // booked, and the seeded dataset requires every executed adjustment to carry a journal entry.
    if template.lines.is_empty() {
        return Ok(false);
    }
    let adjustment_id = ctx.next_id("adjustment")?;
    let context = attempt_accounts(ctx, &attempt, &attempt_id);
    let journal_id = post_as(
        ctx,
        template,
        Some("ADJUSTMENT"),
        &adjustment_id,
        &context,
        at,
    )?;
    let provider_refund_ref = format!(
        "RF-{}-{}",
        ctx.config.namespace,
        sha256_like(ctx, &adjustment_id)
            .get(0..10)
            .unwrap_or("0000000000")
            .to_ascii_uppercase()
    );
    crate::push_row!(
        ctx.dataset.adjustments,
        Row::new()
            .set("id", adjustment_id)
            .set("createdAt", add_minutes(at, -ctx.rng.int(5, 240)))
            .set("updatedAt", at)
            .set("type", "REFUND")
            .set("targetGlAccountId", info.wallet_gl_account_id.clone())
            .set("sourceAttemptId", attempt_id.clone())
            .set("disputeId", Field::Null)
            .set("draftedBySystem", false)
            .set("amount", money(amount))
            .set("reverseCommission", true)
            .set(
                "reason",
                if full {
                    "Merchant-requested full refund"
                } else {
                    "Merchant-requested partial refund"
                },
            )
            .set("externalDisputeRef", Field::Null)
            .set("providerRefundRef", provider_refund_ref)
            .set("state", "EXECUTED")
            .set("journalEntryId", journal_id),
    );
    advance(
        ctx,
        index,
        if full {
            "REFUNDED"
        } else {
            "PARTIALLY_REFUNDED"
        },
        at,
    )?;
    if let Some(meta) = ctx.meta.attempts.get_mut(&attempt_id) {
        meta.refund = Some(crate::synthetic_seed::context::RefundMeta { at, amount, full });
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::config::{SyntheticProfile, PROFILES};
    use crate::synthetic_seed::context::{
        AttemptMeta, GatewayTruth, MerchantJoinInfo, MerchantWallet, SeedReferences,
    };
    use crate::synthetic_seed::ledger::Direction;
    use crate::synthetic_seed::timeline::date_at;

    fn instant(day: u32) -> NaiveDateTime {
        date_at(
            chrono::NaiveDate::from_ymd_opt(2026, 6, day).expect("date"),
            12,
            0,
            0,
        )
        .expect("instant")
    }

    fn context(volumes: crate::synthetic_seed::config::ProfileVolumes) -> SeederContext {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("date");
        SeederContext::build(
            crate::synthetic_seed::config::SyntheticSeedConfig {
                profile: SyntheticProfile::Compact,
                seed_key: "g07".to_string(),
                namespace: "synthv1".to_string(),
                volumes,
                now,
            },
            SeedReferences::default(),
        )
    }

    fn base_volumes() -> crate::synthetic_seed::config::ProfileVolumes {
        let mut volumes = PROFILES.compact;
        volumes.merchants = 1;
        volumes.users = 1;
        volumes.years_span = 0.5;
        volumes.disputes = 0;
        volumes.adjustments = 1;
        volumes.cashouts = 0;
        volumes.reconciliation_runs = 0;
        volumes.reconciliation_items = 0;
        volumes.operator_cases = 0;
        volumes.aml_screenings = 0;
        volumes.aml_cases = 0;
        volumes
    }

    /// One ACTIVE merchant with a wallet whose GL account holds `balance`.
    fn push_merchant(ctx: &mut SeederContext, balance: Decimal) -> String {
        let merchant_id = ctx.next_id("merchant").expect("merchant id");
        crate::push_row!(
            ctx.dataset.merchants,
            Row::new()
                .set("id", merchant_id.clone())
                .set("createdAt", instant(1))
                .set("updatedAt", instant(1))
                .set("status", "ACTIVE")
                .set(
                    "payoutBankDetailsJson",
                    serde_json::json!({"bank":"Jumhouria Bank"})
                )
        );
        let gl = crate::synthetic_seed::builders::create_wallet_account(
            ctx,
            &merchant_id,
            instant(2),
            0,
        )
        .expect("wallet account");
        let wallet_id = ctx.next_id("wallet").expect("wallet id");
        crate::push_row!(
            ctx.dataset.wallets,
            Row::new()
                .set("id", wallet_id.clone())
                .set("createdAt", instant(2))
                .set("updatedAt", instant(2))
                .set("merchantId", merchant_id.clone())
                .set("glAccountId", gl.clone())
                .set("currency", "LYD")
                .set("status", "ACTIVE")
        );
        ctx.meta.merchants.insert(
            merchant_id.clone(),
            MerchantInfo {
                id: merchant_id.clone(),
                status: "ACTIVE".to_string(),
                category_code: "RETAIL".to_string(),
                ticket_min: 5.0,
                ticket_max: 250.0,
                pos: false,
                created_at: instant(1),
                activated_at: Some(instant(2)),
                stopped_at: None,
                suspension_reason: None,
                admin_user_id: None,
                wallets: vec![MerchantWallet {
                    id: wallet_id,
                    gl_account_id: gl.clone(),
                    created_at: instant(2),
                    status: "ACTIVE".to_string(),
                }],
                application_ids: vec![],
                negative_balance_ceiling: Decimal::ZERO,
                join: Some(MerchantJoinInfo::default()),
            },
        );
        if balance > Decimal::ZERO {
            let treasury = crate::synthetic_seed::builders::ensure_system_accounts(ctx)
                .expect("accounts")
                .treasury;
            crate::synthetic_seed::builders::post_ledger(
                ctx,
                "TEST_FUNDING",
                &format!("funding-{merchant_id}"),
                "synthetic funding",
                instant(3),
                &[
                    (gl.clone(), Direction::Credit, balance),
                    (treasury, Direction::Debit, balance),
                ],
            )
            .expect("funding");
        }
        gl
    }

    fn push_settled_attempt(
        ctx: &mut SeederContext,
        wallet_gl: &str,
        post_settlement: Option<&str>,
    ) -> (usize, String) {
        let attempt_id = ctx.next_id("attempt").expect("attempt id");
        crate::push_row!(
            ctx.dataset.payment_attempts,
            Row::new()
                .set("id", attempt_id.clone())
                .set("createdAt", instant(4))
                .set("updatedAt", instant(5))
                .set("reference", format!("REF-{attempt_id}"))
                .set("providerReference", format!("FK-{attempt_id}"))
                .set("status", "SUCCEEDED")
                .set("terminalAt", instant(5))
                .set("merchantId", "00000000-0000-7000-8000-000000000301")
                .set("credentialSetId", "00000000-0000-7000-8000-000000000302")
                .set("routeId", "00000000-0000-7000-8000-000000000303")
                .set("env", "LIVE")
                .set("currency", "LYD")
                .set("totalChargedAmount", "100.0000")
                .set("settledAmount", "99.2000")
                .set("gatewayFeeAmount", "0.8000")
                .set("platformCommissionAmount", "3.0000")
                .set("feeBearer", "MERCHANT_ABSORBS"),
        );
        let index = ctx.dataset.payment_attempts.len() - 1;
        ctx.meta.attempts.insert(
            attempt_id.clone(),
            AttemptMeta {
                path: vec!["CREATED".to_string(), "SUCCEEDED".to_string()],
                times: vec![instant(4), instant(5)],
                kind: AttemptKind::Normal,
                ownership_mode: OwnershipMode::PlatformClearing,
                fee_accrual: false,
                gateway_id: "00000000-0000-7000-8000-000000000304".to_string(),
                gateway_code: "testgw".to_string(),
                wallet_gl_account_id: wallet_gl.to_string(),
                wallet_id: "00000000-0000-7000-8000-000000000305".to_string(),
                rail_mode: "OTP_PULL".to_string(),
                reached_gateway: true,
                gateway_truth: Some(GatewayTruth::Paid),
                aml_case_status: None,
                aml_severity: None,
                hold_entry_id: None,
                refund: None,
                dispute_at: None,
                failure_code: None,
                post_settlement: post_settlement.map(str::to_string),
            },
        );
        (index, attempt_id)
    }

    #[test]
    fn full_refund_posts_the_reversal_and_advances_the_status() {
        let mut volumes = base_volumes();
        volumes.disputes = 0;
        let mut ctx = context(volumes);
        let wallet = push_merchant(&mut ctx, Decimal::from(500));
        let (_, attempt_id) = push_settled_attempt(&mut ctx, &wallet, Some("REFUNDED"));
        generate_disputes_cashouts_adjustments(&mut ctx).expect("generator");

        let refund = ctx
            .dataset
            .adjustments
            .iter()
            .find(|row| {
                row.text("type") == Some("REFUND")
                    && row.text("sourceAttemptId") == Some(attempt_id.as_str())
            })
            .expect("refund adjustment");
        assert_eq!(refund.text("state"), Some("EXECUTED"));
        assert!(refund.text("journalEntryId").is_some());
        assert_eq!(
            ctx.dataset.payment_attempts[0].text("status"),
            Some("REFUNDED")
        );
        let entry = refund.text("journalEntryId");
        let lines = ctx
            .dataset
            .journal_lines
            .iter()
            .filter(|line| line.text("entryId") == entry)
            .count();
        assert!(lines >= 2, "the refund journal must be balanced");
        assert_eq!(
            ctx.dataset
                .journal_entries
                .iter()
                .find(|row| row.id() == entry)
                .map(|row| row.text("refType")),
            Some(Some("ADJUSTMENT"))
        );
    }

    #[test]
    fn cashout_never_takes_the_wallet_below_the_buffer() {
        let mut volumes = base_volumes();
        volumes.adjustments = 0;
        volumes.cashouts = 3;
        let mut ctx = context(volumes);
        let wallet = push_merchant(&mut ctx, Decimal::from(300));
        let _ = push_settled_attempt(&mut ctx, &wallet, None);
        generate_disputes_cashouts_adjustments(&mut ctx).expect("generator");

        let mut running = Decimal::from(300);
        let mut events: Vec<(NaiveDateTime, Decimal)> = ctx
            .dataset
            .journal_lines
            .iter()
            .filter(|line| line.text("glAccountId") == Some(wallet.as_str()))
            .map(|line| {
                let amount = line.amount("amount").unwrap_or_default();
                (
                    line.time("createdAt").unwrap_or(ctx.timeline.start),
                    if line.text("direction") == Some("CREDIT") {
                        amount
                    } else {
                        -amount
                    },
                )
            })
            .collect();
        events.sort_by_key(|(at, _)| *at);
        let mut lowest = running;
        for (_, delta) in &events {
            running += delta;
            if running < lowest {
                lowest = running;
            }
        }
        assert!(
            lowest >= Decimal::ZERO,
            "wallet went below zero: {lowest} (cash-outs must respect the buffer)"
        );
        assert!(!ctx.dataset.cashout_requests.is_empty());
        for cashout in &ctx.dataset.cashout_requests {
            if matches!(cashout.text("state"), Some("COMPLETE") | Some("REJECTED")) {
                assert!(cashout.text("adjustmentId").is_some());
            }
        }
    }

    #[test]
    fn merchant_direct_zero_commission_refund_is_skipped() {
        let mut volumes = base_volumes();
        volumes.adjustments = 1;
        let mut ctx = context(volumes);
        let wallet = push_merchant(&mut ctx, Decimal::from(500));
        let (index, attempt_id) = push_settled_attempt(&mut ctx, &wallet, Some("REFUNDED"));
        if let Some(info) = ctx.meta.attempts.get_mut(&attempt_id) {
            info.ownership_mode = OwnershipMode::MerchantDirect;
        }
        if let Some(row) = ctx.dataset.payment_attempts.get_mut(index) {
            row.put("platformCommissionAmount", "0.0000");
        }
        generate_disputes_cashouts_adjustments(&mut ctx).expect("generator");
        assert_eq!(
            ctx.dataset.payment_attempts[0].text("status"),
            Some("SUCCEEDED"),
            "a zero-commission merchant-direct refund must not advance the attempt"
        );
    }
}
