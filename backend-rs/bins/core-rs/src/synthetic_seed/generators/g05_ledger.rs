//! Generator 05 — the ledger, gapless per-shard sequencing and month-end checkpoints.
//!
//! Port of `core-back/prisma/syntheticSeeder/generators/05_ledgerAndCheckpoints.ts`.
//!
//! Every ledger movement goes through the engine's own journal templates
//! ([`crate::synthetic_seed::ledger_templates`]) and the account resolution of
//! [`crate::synthetic_seed::builders::post_template`]. The seeder keeps INTERNAL and
//! MERCHANT_DIRECT rails on MERCHANT_ABSORBS because those templates book the requested amount
//! only (engine observation 1 in `core.ledger`).
//!
//! `generate_checkpoints` runs LAST, after every posting: it routes each line with the engine's
//! `route_line` at the account's routing width, assigns the gapless `shard_seq` in posting order,
//! writes the shard balances/`line_seq`, and takes one checkpoint per shard at the end of the last
//! complete UTC month. The checkpointed lines are therefore a prefix of each shard's sequence and
//! the invariant `balance = checkpoint + SUM(lines after checkpoint_seq)` holds.

use std::collections::BTreeMap;

use crate::synthetic_seed::ledger::{initial_shard_width, route_line, AccountType, Direction};
use chrono::{Datelike, Duration, NaiveDateTime};
use rust_decimal::Decimal;

use crate::synthetic_seed::builders::{
    add_minutes, ensure_system_accounts, post_template, PostingContext,
};
use crate::synthetic_seed::context::{AttemptKind, SeederContext, ShardCheckpoint};
use crate::synthetic_seed::dataset::{Field, Row};
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::ledger_templates::{
    build_ledger_template, build_payment_confirmation_template, LedgerStage, TemplateInput,
};
use crate::synthetic_seed::money::money;

fn posting_context(
    attempt: &Row,
    wallet_gl_account_id: &str,
) -> Result<PostingContext, SyntheticSeedError> {
    Ok(PostingContext::new()
        .with_currency(attempt.text_or("currency", "LYD"))
        .with_env(attempt.text_or("env", "LIVE"))
        .with_merchant(
            attempt
                .text("merchantId")
                .ok_or_else(|| SyntheticSeedError::generation("attempt has no merchantId"))?,
        )
        .with_credential_set(
            attempt
                .text("credentialSetId")
                .ok_or_else(|| SyntheticSeedError::generation("attempt has no credentialSetId"))?,
        )
        .with_account("MERCHANT_WALLET", wallet_gl_account_id.to_string()))
}

fn sla_hours(severity: &str) -> i64 {
    match severity {
        "CRITICAL" => 4,
        "HIGH" => 24,
        "MEDIUM" => 72,
        _ => 120,
    }
}

/// Posts every confirmation, AML hold/release/void and SUSPENSE movement and creates the AML cases.
pub fn generate_ledger(ctx: &mut SeederContext) -> Result<(), SyntheticSeedError> {
    ensure_system_accounts(ctx)?;
    let compliance: Vec<String> = ctx
        .dataset
        .users
        .iter()
        .filter(|user| {
            user.text("merchantId").is_none()
                && user.text("status") == Some("ACTIVE")
                && matches!(user.text("role"), Some("COMPLIANCE") | Some("MLRO"))
        })
        .filter_map(|user| user.id().map(str::to_string))
        .collect();
    let aml_rule = ctx
        .dataset
        .aml_rules
        .iter()
        .find(|rule| rule.text("ruleType") == Some("SINGLE_AMOUNT"))
        .map(|rule| {
            (
                rule.id().unwrap_or_default().to_string(),
                rule.text("code").unwrap_or("AML-SINGLE-LARGE").to_string(),
                rule.text("baseSeverity").unwrap_or("HIGH").to_string(),
            )
        });

    let attempt_count = ctx.dataset.payment_attempts.len();
    for index in 0..attempt_count {
        let Some(attempt_id) = ctx
            .dataset
            .payment_attempts
            .get(index)
            .and_then(|row| row.id())
            .map(str::to_string)
        else {
            continue;
        };
        let Some(info) = ctx.meta.attempts.get(&attempt_id).cloned() else {
            continue;
        };
        let attempt = match ctx.dataset.payment_attempts.get(index) {
            Some(row) => row,
            None => continue,
        };
        let context = posting_context(attempt, &info.wallet_gl_account_id)?;
        let requested = attempt.amount("requestedAmount").unwrap_or_default();
        let total = attempt.amount("totalChargedAmount").unwrap_or_default();
        let commission = attempt
            .amount("platformCommissionAmount")
            .unwrap_or_default();
        let net = attempt.amount("netMerchantAmount").unwrap_or_default();
        let surcharge = attempt.amount("surchargeAmount").unwrap_or_default();
        let fee = attempt.amount("gatewayFeeAmount");
        let created_at = attempt.time("createdAt").unwrap_or(ctx.timeline.start);
        let terminal_at = attempt.time("terminalAt");
        let status = attempt.text_or("status", "").to_string();
        let fee_bearer = attempt.text_or("feeBearer", "MERCHANT_ABSORBS").to_string();

        let is_aml = matches!(
            info.kind,
            AttemptKind::AmlHeld | AttemptKind::AmlReleased | AttemptKind::AmlVoided
        );
        if is_aml {
            // Guard pipeline: Dr GATEWAY_CLEARING / Cr AML_HOLD at attempt creation.
            let hold = build_ledger_template(
                crate::synthetic_seed::ledger_templates::LedgerScenario::AmlHoldAndRelease,
                &TemplateInput::amount(total)
                    .with_commission(Decimal::ZERO)
                    .with_merchant(Decimal::ZERO),
            )?;
            let hold_entry = post_template(ctx, &hold, &attempt_id, &context, created_at)?;
            let severity = aml_rule
                .as_ref()
                .map(|(_, _, severity)| severity.clone())
                .unwrap_or_else(|| "HIGH".to_string());
            let resolved_at = terminal_at;
            let case_status = match info.kind {
                AttemptKind::AmlReleased => "RELEASED".to_string(),
                AttemptKind::AmlVoided => "REJECTED_VOID".to_string(),
                _ => ctx
                    .rng
                    .weighted(&[
                        ("OPEN", 30.0),
                        ("IN_REVIEW", 25.0),
                        ("PENDING_CHECKER", 20.0),
                        ("FROZEN", 8.0),
                        ("ESCALATED_STR", 17.0),
                    ])
                    .unwrap_or("OPEN")
                    .to_string(),
            };
            let assignee = if case_status == "OPEN" && ctx.rng.chance(40.0) {
                None
            } else {
                ctx.rng.pick(&compliance).cloned()
            };
            let case_updated =
                resolved_at.unwrap_or_else(|| add_minutes(created_at, ctx.rng.int(5, 600)));
            let reviewer_notes = match case_status.as_str() {
                "RELEASED" => Some("Source of funds verified; released.".to_string()),
                "REJECTED_VOID" => {
                    Some("Could not verify the source of funds; voided.".to_string())
                }
                "PENDING_CHECKER" => Some("Proposed release; awaiting MLRO.".to_string()),
                _ => None,
            };
            let mut ledger_entry_id: Option<String> = None;
            if info.kind == AttemptKind::AmlReleased {
                let release = build_ledger_template(
                    crate::synthetic_seed::ledger_templates::LedgerScenario::AmlHoldAndRelease,
                    &TemplateInput::amount(total)
                        .with_commission(commission)
                        .with_merchant(total - commission)
                        .with_stage(LedgerStage::Release),
                )?;
                let at = resolved_at.ok_or_else(|| {
                    SyntheticSeedError::generation(
                        "an AML release attempt has no terminal timestamp",
                    )
                })?;
                ledger_entry_id = Some(post_template(ctx, &release, &attempt_id, &context, at)?);
            } else if info.kind == AttemptKind::AmlVoided {
                let voided = build_ledger_template(
                    crate::synthetic_seed::ledger_templates::LedgerScenario::AmlVoid,
                    &TemplateInput::amount(total),
                )?;
                let at = resolved_at.ok_or_else(|| {
                    SyntheticSeedError::generation("an AML void attempt has no terminal timestamp")
                })?;
                post_template(ctx, &voided, &attempt_id, &context, at)?;
            }
            let (rule_id, rule_code) = aml_rule
                .as_ref()
                .map(|(id, code, _)| (Some(id.clone()), code.clone()))
                .unwrap_or((None, "AML-SINGLE-LARGE".to_string()));
            crate::push_row!(ctx.dataset.aml_cases,
                Row::new()
                    .set("id", ctx.next_id("aml-case")?)
                    .set("createdAt", created_at)
                    .set("updatedAt", case_updated)
                    .set("subjectType", "PAYMENT_ATTEMPT")
                    .set("subjectId", attempt_id.clone())
                    .set("triggerReason", format!("AML_RULE:{rule_code}"))
                    .set("severity", severity.clone())
                    .set(
                        "severityInputsJson",
                        serde_json::json!([{"rule": rule_code, "amount": money(total), "currency": "LYD"}]),
                    )
                    .set("screeningId", Field::Null)
                    .set("ruleId", rule_id.map(Field::from).unwrap_or(Field::Null))
                    .set("ruleVersion", if aml_rule.is_some() { Field::from(1_i64) } else { Field::Null })
                    .set("holdJournalEntryId", hold_entry.clone())
                    .set("status", case_status.clone())
                    .set(
                        "slaDueAt",
                        add_minutes(created_at, sla_hours(&severity) * 60),
                    )
                    .set(
                        "assignedReviewerId",
                        assignee.map(Field::from).unwrap_or(Field::Null),
                    )
                    .set("regulatoryReportId", Field::Null)
                    .set("confidential", true)
                    .set(
                        "reviewerNotes",
                        reviewer_notes.map(Field::from).unwrap_or(Field::Null),
                    ),
            );
            // Persist the generator facts and the entry id on the attempt row.
            if let Some(row) = ctx.dataset.payment_attempts.get_mut(index) {
                if let Some(entry) = &ledger_entry_id {
                    row.put("ledgerEntryId", entry.clone());
                }
            }
            if let Some(meta) = ctx.meta.attempts.get_mut(&attempt_id) {
                meta.hold_entry_id = Some(hold_entry);
                meta.aml_case_status = Some(case_status);
                meta.aml_severity = Some(severity);
            }
            continue;
        }

        if info.kind == AttemptKind::Suspense {
            let template = build_ledger_template(
                crate::synthetic_seed::ledger_templates::LedgerScenario::SuspenseSettlement,
                &TemplateInput::amount(total).with_ownership(info.ownership_mode),
            )?;
            let at = terminal_at.ok_or_else(|| {
                SyntheticSeedError::generation("a SUSPENSE attempt has no terminal timestamp")
            })?;
            let entry = post_template(ctx, &template, &attempt_id, &context, at)?;
            let suspense_account =
                crate::synthetic_seed::builders::system_account_id(ctx, "SUSPENSE")?;
            crate::push_row!(ctx.dataset.adjustments,
                Row::new()
                    .set("id", ctx.next_id("adjustment")?)
                    .set("createdAt", at)
                    .set("updatedAt", at)
                    .set("type", "REFUND")
                    .set("targetGlAccountId", suspense_account)
                    .set("sourceAttemptId", attempt_id.clone())
                    .set("disputeId", Field::Null)
                    .set("draftedBySystem", true)
                    .set("amount", money(total))
                    .set("reverseCommission", false)
                    .set(
                        "reason",
                        format!(
                            "Automatic refund draft: the settlement of attempt {attempt_id} was routed to SUSPENSE because the payment link slot was already used."
                        ),
                    )
                    .set("externalDisputeRef", Field::Null)
                    .set("providerRefundRef", Field::Null)
                    .set("state", "PENDING_REVIEW")
                    .set("journalEntryId", Field::Null),
            );
            if let Some(row) = ctx.dataset.payment_attempts.get_mut(index) {
                row.put("ledgerEntryId", entry);
            }
            continue;
        }

        if status == "SUCCEEDED" {
            if let Some(at) = terminal_at {
                let mut input = TemplateInput::amount(requested)
                    .with_commission(commission)
                    .with_merchant(net)
                    .with_surcharge(surcharge);
                if let Some(fee) = fee {
                    input = input.with_gateway_fee(fee).with_provider_fee(fee);
                }
                let template = build_payment_confirmation_template(
                    &input,
                    info.ownership_mode,
                    &fee_bearer,
                    info.fee_accrual,
                )?;
                let entry = post_template(ctx, &template, &attempt_id, &context, at)?;
                if let Some(row) = ctx.dataset.payment_attempts.get_mut(index) {
                    row.put("ledgerEntryId", entry);
                }
            }
        }
    }
    Ok(())
}

fn checkpoint_cut(end: NaiveDateTime) -> NaiveDateTime {
    let first = chrono::NaiveDate::from_ymd_opt(end.year(), end.month(), 1)
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .unwrap_or(end);
    first - Duration::milliseconds(1)
}

/// Sequences the ledger per shard and takes the month-end shard checkpoints (`generateCheckpoints`).
pub fn generate_checkpoints(ctx: &mut SeederContext) -> Result<(), SyntheticSeedError> {
    let mut account_type: BTreeMap<String, String> = BTreeMap::new();
    let mut width: BTreeMap<String, u32> = BTreeMap::new();
    for account in &ctx.refs.gl_accounts {
        account_type.insert(account.id.clone(), account.account_type.clone());
        let declared = account.shard_count.clamp(1, 256);
        width.insert(account.id.clone(), declared);
    }
    for row in &ctx.dataset.gl_accounts {
        let Some(id) = row.id() else {
            continue;
        };
        let kind = row.text_or("accountType", "TREASURY").to_string();
        let fallback = AccountType::parse(&kind)
            .map(initial_shard_width)
            .unwrap_or(1);
        let declared = row
            .int("shardCount")
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(fallback);
        account_type.insert(id.to_string(), kind);
        width.insert(id.to_string(), declared.clamp(1, 256));
    }
    let ref_id_by_entry: BTreeMap<String, String> = ctx
        .dataset
        .journal_entries
        .iter()
        .filter_map(|entry| Some((entry.id()?.to_string(), entry.text("refId")?.to_string())))
        .collect();

    // Posting order: createdAt, then generation order.
    let line_count = ctx.dataset.journal_lines.len();
    let mut order: Vec<usize> = (0..line_count).collect();
    order.sort_by(|left, right| {
        let left_at = ctx
            .dataset
            .journal_lines
            .get(*left)
            .and_then(|line| line.time("createdAt"));
        let right_at = ctx
            .dataset
            .journal_lines
            .get(*right)
            .and_then(|line| line.time("createdAt"));
        match (left_at, right_at) {
            (Some(a), Some(b)) => a.cmp(&b).then_with(|| left.cmp(right)),
            _ => left.cmp(right),
        }
    });

    let cut = checkpoint_cut(ctx.timeline.end);
    struct ShardState {
        gl_account_id: String,
        shard_id: i16,
        balance: Decimal,
        seq: i64,
        cp_balance: Decimal,
        cp_seq: i64,
    }
    let mut shards: BTreeMap<String, ShardState> = BTreeMap::new();
    for (account_id, declared_width) in &width {
        for shard_id in 0..*declared_width {
            let key = format!("{account_id}:{shard_id}");
            shards.entry(key).or_insert_with(|| ShardState {
                gl_account_id: account_id.clone(),
                shard_id: shard_id as i16,
                balance: Decimal::ZERO,
                seq: 0,
                cp_balance: Decimal::ZERO,
                cp_seq: 0,
            });
        }
    }

    for index in order {
        let Some(line) = ctx.dataset.journal_lines.get(index) else {
            continue;
        };
        let Some(gl_account_id) = line.text("glAccountId").map(str::to_string) else {
            continue;
        };
        let Some(kind) = account_type.get(&gl_account_id) else {
            return Err(SyntheticSeedError::generation(format!(
                "Synthetic journal line points to an unknown GL account {gl_account_id}"
            )));
        };
        let Some(account_kind) = AccountType::parse(kind) else {
            return Err(SyntheticSeedError::generation(format!(
                "Unknown GL account type '{kind}'"
            )));
        };
        let Some(direction) = line.text("direction").and_then(Direction::parse) else {
            return Err(SyntheticSeedError::generation(
                "journal line has an invalid direction",
            ));
        };
        let entry_id = line.text("entryId").unwrap_or("").to_string();
        let ref_id = ref_id_by_entry
            .get(&entry_id)
            .cloned()
            .unwrap_or_else(|| entry_id.clone());
        let effective_width = width.get(&gl_account_id).copied().unwrap_or(1);
        let shard_id = route_line(account_kind, effective_width, &ref_id, direction);
        let key = format!("{gl_account_id}:{shard_id}");
        let Some(state) = shards.get_mut(&key) else {
            return Err(SyntheticSeedError::generation(format!(
                "no shard row for {key}"
            )));
        };
        let amount = line.amount("amount").unwrap_or_default();
        let signed = if direction == Direction::Debit {
            amount
        } else {
            -amount
        };
        state.seq += 1;
        state.balance += signed;
        let created_at = line.time("createdAt").unwrap_or(ctx.timeline.start);
        if created_at <= cut {
            state.cp_seq = state.seq;
            state.cp_balance += signed;
        }
        let shard_number = i64::from(shard_id);
        let seq = state.seq;
        if let Some(row) = ctx.dataset.journal_lines.get_mut(index) {
            row.put("shardId", shard_number);
            row.put("shardSeq", seq);
        }
    }

    ctx.dataset.gl_account_shards.clear();
    ctx.checkpoints.clear();
    let mut sorted: Vec<&ShardState> = shards.values().collect();
    sorted.sort_by(|left, right| {
        left.gl_account_id
            .cmp(&right.gl_account_id)
            .then_with(|| left.shard_id.cmp(&right.shard_id))
    });
    for shard in sorted {
        crate::push_row!(
            ctx.dataset.gl_account_shards,
            Row::new()
                .set("glAccountId", shard.gl_account_id.clone())
                .set("shardId", i64::from(shard.shard_id))
                .set("currentBalance", money(shard.balance))
                .set("lineSeq", shard.seq)
                .set("updatedAt", ctx.timeline.end),
        );
        ctx.checkpoints.insert(
            format!("{}:{}", shard.gl_account_id, shard.shard_id),
            ShardCheckpoint {
                gl_account_id: shard.gl_account_id.clone(),
                shard_id: shard.shard_id,
                balance: shard.cp_balance,
                seq: shard.cp_seq,
                at: cut,
            },
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::config::{SyntheticProfile, PROFILES};
    use crate::synthetic_seed::context::SeedReferences;
    use crate::synthetic_seed::money::decimal_of;

    fn context() -> SeederContext {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("date");
        SeederContext::build(
            crate::synthetic_seed::config::SyntheticSeedConfig {
                profile: SyntheticProfile::Compact,
                seed_key: "g05".to_string(),
                namespace: "synthv1".to_string(),
                volumes: PROFILES.compact,
                now,
            },
            SeedReferences::default(),
        )
    }

    #[test]
    fn checkpoints_are_gapless_and_balanced() {
        let mut ctx = context();
        let accounts = ensure_system_accounts(&mut ctx).expect("accounts");
        let context = PostingContext::new()
            .with_currency("LYD")
            .with_account("TREASURY", accounts.treasury.clone())
            .with_account("PLATFORM_INCOME", accounts.platform_income.clone());
        let template = crate::synthetic_seed::ledger_templates::Template {
            ref_type: "TEST",
            description: "test",
            lines: vec![
                crate::synthetic_seed::ledger_templates::TemplateLine {
                    direction: Direction::Debit,
                    amount: decimal_of("10").expect("amount"),
                    account: AccountType::Treasury,
                },
                crate::synthetic_seed::ledger_templates::TemplateLine {
                    direction: Direction::Credit,
                    amount: decimal_of("10").expect("amount"),
                    account: AccountType::PlatformIncome,
                },
            ],
        };
        let end = ctx.timeline.end;
        for index in 0..3 {
            post_template(&mut ctx, &template, &format!("ref-{index}"), &context, end)
                .expect("posting");
        }
        generate_checkpoints(&mut ctx).expect("checkpoints");
        // Every account shard exists (3 hot accounts x 128 + 7 system accounts x 16).
        assert_eq!(ctx.dataset.gl_account_shards.len(), 3 * 128 + 7 * 16);
        let treasury_shards: Vec<_> = ctx
            .dataset
            .gl_account_shards
            .iter()
            .filter(|row| row.text("glAccountId") == Some(accounts.treasury.as_str()))
            .collect();
        let total_seq: i64 = treasury_shards
            .iter()
            .filter_map(|row| row.int("lineSeq"))
            .sum();
        assert_eq!(total_seq, 3);
        let checkpoint = ctx
            .checkpoints
            .values()
            .find(|cp| cp.gl_account_id == accounts.treasury)
            .expect("checkpoint");
        assert!(checkpoint.seq <= 3);
    }
}
