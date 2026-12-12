//! Generator 06 — T+N statement reconciliation and the settlement sweep.
//!
//! Port of `core-back/prisma/syntheticSeeder/generators/06_reconAndStatements.ts`.
//!
//! Every run is a window of ONE statement source (gateway); its lines are the settled attempts of
//! that gateway whose terminal time falls in the window (each attempt appears once), so
//! `reconciliation_items` is an upper bound (the profile volume) capped by what the payment history
//! can really feed. MATCHED lines of platform-cleared attempts are swept (`SETTLEMENT_SWEEP`:
//! Dr TREASURY net / Dr GATEWAY_FEE_ACCRUAL fee / Cr GATEWAY_CLEARING gross) at ingestion time.
//!
//! The exception budget is derived from the operator-case volume, so every non-MATCHED line gets a
//! case in generator 09.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use crate::synthetic_seed::builders::{
    add_days, ensure_system_accounts, post_template, sha256_like, PostingContext,
};
use crate::synthetic_seed::context::{AttemptKind, SeederContext};
use crate::synthetic_seed::dataset::Row;
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::ledger_templates::{
    build_ledger_template, LedgerScenario, TemplateInput,
};
use crate::synthetic_seed::lifecycle::is_settled;
use crate::synthetic_seed::money::{decimal_of, money};

/// The five reconciliation results (`ReconciliationResult`).
const RESULTS: [(&str, f64); 4] = [
    ("AMOUNT_MISMATCH", 40.0),
    ("MISSING_AT_GATEWAY", 30.0),
    ("DUPLICATE", 20.0),
    ("MISSING_LOCALLY", 10.0),
];

fn day_key(value: NaiveDateTime) -> String {
    value.format("%Y%m%d").to_string()
}

fn scaled_offset(
    start: NaiveDateTime,
    span_ms: i64,
    numerator: i64,
    denominator: i64,
) -> NaiveDateTime {
    if denominator <= 0 {
        return start;
    }
    let offset = (i128::from(span_ms) * i128::from(numerator) / i128::from(denominator)) as i64;
    start + chrono::Duration::milliseconds(offset)
}

/// Per-run counters (`stats` in the TypeScript closure).
#[derive(Debug, Default, Clone, Copy)]
struct RunStats {
    statement_lines: i64,
    matched: i64,
    mismatched: i64,
}

impl RunStats {
    fn to_json(self) -> serde_json::Value {
        serde_json::json!({
            "statementLines": self.statement_lines,
            "matched": self.matched,
            "mismatched": self.mismatched,
            "currency": "LYD",
        })
    }
}

struct ItemWriter {
    run_id: String,
    gateway_code: String,
    window_end: NaiveDateTime,
    ingested_at: NaiveDateTime,
    sequence: i64,
    stats: RunStats,
    items_created: usize,
    namespace: String,
}

impl ItemWriter {
    /// Adds one statement line and returns its batch reference.
    fn add(
        &mut self,
        ctx: &mut SeederContext,
        attempt: Option<&Row>,
        result: &'static str,
        amount: Decimal,
        fee: Decimal,
    ) -> Result<String, SyntheticSeedError> {
        self.sequence += 1;
        let batch_reference = format!(
            "{}-{}-{}",
            self.gateway_code.to_ascii_uppercase(),
            day_key(self.window_end),
            self.sequence
        );
        let our_reference = match attempt {
            Some(attempt) => attempt.text_or("reference", "").to_string(),
            None => format!("UNMATCHED-{}-{}", self.namespace, self.sequence),
        };
        let provider_reference = match attempt {
            Some(attempt) => attempt.text_or("providerReference", "").to_string(),
            None => format!("FK-UNMATCHED-{}-{}", self.namespace, self.sequence),
        };
        let item_id = ctx.next_id("recon-item")?;
        let attempt_id = attempt
            .and_then(Row::id)
            .map(|id| crate::synthetic_seed::dataset::Field::from(id.to_string()))
            .unwrap_or(crate::synthetic_seed::dataset::Field::Null);
        crate::push_row!(
            ctx.dataset.reconciliation_items,
            Row::new()
                .set("id", item_id)
                .set("createdAt", self.ingested_at)
                .set("updatedAt", self.ingested_at)
                .set("runId", self.run_id.clone())
                .set("attemptId", attempt_id)
                .set("ourReference", our_reference)
                .set("providerReference", provider_reference)
                .set("batchReference", batch_reference.clone())
                .set("statementAmount", money(amount))
                .set("statementFee", money(fee))
                .set("result", result.to_string())
                .set(
                    "operatorCaseId",
                    crate::synthetic_seed::dataset::Field::Null
                ),
        );
        self.stats.statement_lines += 1;
        if result == "MATCHED" {
            self.stats.matched += 1;
        } else {
            self.stats.mismatched += 1;
        }
        self.items_created += 1;
        Ok(batch_reference)
    }
}

/// Builds the reconciliation runs, items and settlement sweeps (`generateReconciliation`).
pub fn generate_reconciliation(ctx: &mut SeederContext) -> Result<(), SyntheticSeedError> {
    let sources = ctx.refs.statement_sources.clone();
    if sources.is_empty() {
        return Ok(());
    }
    ensure_system_accounts(ctx)?;
    let end = ctx.timeline.end;
    let start = ctx.timeline.start;

    // Settled attempts of every gateway, in terminal order.
    let mut attempts_by_gateway: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, attempt) in ctx.dataset.payment_attempts.iter().enumerate() {
        let Some(id) = attempt.id() else {
            continue;
        };
        let Some(info) = ctx.meta.attempts.get(id) else {
            continue;
        };
        if attempt.time("terminalAt").is_none() {
            continue;
        }
        if !is_settled(attempt.text_or("status", "")) || info.kind == AttemptKind::AmlReleased {
            continue;
        }
        attempts_by_gateway
            .entry(info.gateway_id.clone())
            .or_default()
            .push(index);
    }
    for list in attempts_by_gateway.values_mut() {
        list.sort_by_key(|index| {
            ctx.dataset.payment_attempts[*index]
                .time("terminalAt")
                .unwrap_or(start)
        });
    }

    let run_divisor = sources.len().max(1);
    let runs_per_source =
        ((ctx.config.volumes.reconciliation_runs as f64) / run_divisor as f64).round() as usize;
    let runs_per_source = runs_per_source.max(1);
    let total_candidates: usize = attempts_by_gateway.values().map(Vec::len).sum();
    let item_budget = ctx
        .config
        .volumes
        .reconciliation_items
        .min(total_candidates);
    let exception_budget =
        item_budget.min(((ctx.config.volumes.operator_cases as f64) * 0.48).round() as usize);
    let exception_rate = if total_candidates > 0 {
        exception_budget as f64 / total_candidates as f64
    } else {
        0.0
    };
    let span_ms = (end - start).num_milliseconds();

    let mut items_created = 0_usize;
    let mut exceptions = 0_usize;
    let mut sequence = 0_i64;
    let mut swept: BTreeSet<String> = BTreeSet::new();

    for source in &sources {
        let list = attempts_by_gateway
            .get(&source.gateway_id)
            .cloned()
            .unwrap_or_default();
        let lag_days = i64::from(source.settlement_lag_days);
        let mut cursor = 0_usize;
        for index in 0..runs_per_source {
            let window_start = scaled_offset(start, span_ms, index as i64, runs_per_source as i64);
            let window_end =
                scaled_offset(start, span_ms, index as i64 + 1, runs_per_source as i64);
            let ingested_at = add_days(window_end, lag_days) + chrono::Duration::hours(6);
            if ingested_at > end {
                // The statement has not arrived yet.
                break;
            }
            let mut in_window: Vec<usize> = Vec::new();
            while cursor < list.len() {
                let attempt_index = list[cursor];
                let terminal = ctx.dataset.payment_attempts[attempt_index]
                    .time("terminalAt")
                    .unwrap_or(start);
                if terminal > window_end {
                    break;
                }
                if terminal > window_start || index == 0 {
                    in_window.push(attempt_index);
                }
                cursor += 1;
            }

            let run_id = ctx.next_id("recon-run")?;
            let file_name = format!(
                "{}-{}-{}.csv",
                source.gateway_code,
                day_key(window_start),
                day_key(window_end)
            );
            let file_hash = sha256_like(
                ctx,
                &format!(
                    "recon:{}:{}",
                    source.id,
                    crate::synthetic_seed::registry::format_iso(window_end)
                ),
            );
            let mut writer = ItemWriter {
                run_id: run_id.clone(),
                gateway_code: source.gateway_code.clone(),
                window_end,
                ingested_at,
                sequence,
                stats: RunStats::default(),
                items_created,
                namespace: ctx.config.namespace.clone(),
            };

            for attempt_index in in_window {
                if writer.items_created >= item_budget {
                    break;
                }
                let Some(attempt_row) = ctx.dataset.payment_attempts.get(attempt_index).cloned()
                else {
                    continue;
                };
                let Some(attempt_id) = attempt_row.id().map(str::to_string) else {
                    continue;
                };
                let Some(info) = ctx.meta.attempts.get(&attempt_id).cloned() else {
                    continue;
                };
                let settled_amount = attempt_row
                    .amount("settledAmount")
                    .or_else(|| attempt_row.amount("totalChargedAmount"))
                    .unwrap_or_default();
                let total_charged = attempt_row.amount("totalChargedAmount").unwrap_or_default();
                let gateway_fee = if info.ownership_mode
                    == crate::synthetic_seed::context::OwnershipMode::Internal
                {
                    Decimal::ZERO
                } else {
                    attempt_row.amount("gatewayFeeAmount").unwrap_or_default()
                };
                let mut result = "MATCHED";
                if exceptions < exception_budget && ctx.rng.next() < exception_rate {
                    result = ctx.rng.weighted(&RESULTS).unwrap_or("MATCHED");
                }
                let attempt_ref = Some(&attempt_row);
                if result == "MISSING_LOCALLY" {
                    // A statement line for a payment we never saw: it replaces this slot.
                    writer.add(ctx, None, "MISSING_LOCALLY", total_charged, Decimal::ZERO)?;
                    exceptions += 1;
                    writer.add(ctx, attempt_ref, "MATCHED", settled_amount, gateway_fee)?;
                    continue;
                }
                if result == "AMOUNT_MISMATCH" {
                    let delta = if ctx.rng.chance(50.0) {
                        decimal_of("0.5000")?
                    } else {
                        decimal_of("-0.5000")?
                    };
                    writer.add(
                        ctx,
                        attempt_ref,
                        "AMOUNT_MISMATCH",
                        settled_amount + delta,
                        gateway_fee,
                    )?;
                    exceptions += 1;
                    continue;
                }
                if result == "MISSING_AT_GATEWAY" {
                    writer.add(
                        ctx,
                        attempt_ref,
                        "MISSING_AT_GATEWAY",
                        Decimal::ZERO,
                        Decimal::ZERO,
                    )?;
                    exceptions += 1;
                    continue;
                }
                let batch_reference =
                    writer.add(ctx, attempt_ref, "MATCHED", settled_amount, gateway_fee)?;
                if result == "DUPLICATE" {
                    writer.add(ctx, attempt_ref, "DUPLICATE", settled_amount, gateway_fee)?;
                    exceptions += 1;
                }
                // Settlement sweep for platform-held money that sits in GATEWAY_CLEARING.
                let substatus = attempt_row.text_or("substatus", "");
                let clearing_leg = info.ownership_mode
                    == crate::synthetic_seed::context::OwnershipMode::PlatformClearing
                    && (info.fee_accrual
                        || attempt_row.text_or("feeBearer", "") != "MERCHANT_ABSORBS"
                        || substatus == "SUSPENSE_SETTLEMENT");
                if clearing_leg && substatus != "SUSPENSE_SETTLEMENT" {
                    let ref_id = format!("settlement:{batch_reference}");
                    if swept.insert(ref_id.clone()) {
                        let gross = total_charged;
                        let fee = attempt_row.amount("gatewayFeeAmount").unwrap_or_default();
                        let template = build_ledger_template(
                            LedgerScenario::SettlementSweep,
                            &TemplateInput::amount(gross)
                                .with_gateway_fee(fee)
                                .with_settled_amount(gross - fee),
                        )?;
                        let posting = PostingContext::new()
                            .with_currency("LYD")
                            .with_gateway(info.gateway_id.clone());
                        post_template(ctx, &template, &ref_id, &posting, ingested_at)?;
                    }
                }
            }

            sequence = writer.sequence;
            items_created = writer.items_created;
            let stats = writer.stats;
            crate::push_row!(
                ctx.dataset.reconciliation_runs,
                Row::new()
                    .set("id", run_id)
                    .set("createdAt", ingested_at)
                    .set("updatedAt", ingested_at)
                    .set("statementSourceId", source.id.clone())
                    .set("windowStart", window_start)
                    .set("windowEnd", window_end)
                    .set("fileHash", file_hash)
                    .set("statsJson", stats.to_json())
                    .set("fileName", file_name)
                    .set("ingestedAt", ingested_at),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::config::{SyntheticProfile, PROFILES};
    use crate::synthetic_seed::context::{
        AttemptMeta, GatewayTruth, OwnershipMode, SeedReferences,
    };
    use crate::synthetic_seed::timeline::date_at;

    fn context() -> SeederContext {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("date");
        let mut volumes = PROFILES.compact;
        volumes.merchants = 1;
        volumes.users = 1;
        volumes.years_span = 0.5;
        volumes.reconciliation_runs = 20;
        volumes.reconciliation_items = 10;
        volumes.operator_cases = 0;
        SeederContext::build(
            crate::synthetic_seed::config::SyntheticSeedConfig {
                profile: SyntheticProfile::Compact,
                seed_key: "g06".to_string(),
                namespace: "synthv1".to_string(),
                volumes,
                now,
            },
            SeedReferences {
                statement_sources: vec![crate::synthetic_seed::context::StatementSourceRef {
                    id: "00000000-0000-7000-8000-000000000101".to_string(),
                    gateway_id: "00000000-0000-7000-8000-000000000102".to_string(),
                    gateway_code: "testgw".to_string(),
                    settlement_lag_days: 1,
                    parser_config: None,
                }],
                ..SeedReferences::default()
            },
        )
    }

    fn push_attempt(ctx: &mut SeederContext, index: usize, at: NaiveDateTime, status: &str) {
        let id = ctx.next_id("attempt").expect("attempt id");
        crate::push_row!(
            ctx.dataset.payment_attempts,
            Row::new()
                .set("id", id.clone())
                .set("createdAt", at - chrono::Duration::minutes(5))
                .set("updatedAt", at)
                .set("reference", format!("REF-{index}"))
                .set("providerReference", format!("FK-{index}"))
                .set("status", status.to_string())
                .set("substatus", crate::synthetic_seed::dataset::Field::Null)
                .set("terminalAt", at)
                .set("totalChargedAmount", "100.0000")
                .set("settledAmount", "99.2000")
                .set("gatewayFeeAmount", "0.8000")
                .set("feeBearer", "MERCHANT_ABSORBS")
                .set("merchantId", "00000000-0000-7000-8000-000000000103")
                .set("credentialSetId", "00000000-0000-7000-8000-000000000104")
                .set("env", "LIVE")
                .set("currency", "LYD"),
        );
        ctx.meta.attempts.insert(
            id,
            AttemptMeta {
                path: vec!["CREATED".to_string(), status.to_string()],
                times: vec![at - chrono::Duration::minutes(5), at],
                kind: AttemptKind::Normal,
                ownership_mode: OwnershipMode::PlatformClearing,
                fee_accrual: true,
                gateway_id: "00000000-0000-7000-8000-000000000102".to_string(),
                gateway_code: "testgw".to_string(),
                wallet_gl_account_id: "00000000-0000-7000-8000-000000000105".to_string(),
                wallet_id: "00000000-0000-7000-8000-000000000106".to_string(),
                rail_mode: "OTP_PULL".to_string(),
                reached_gateway: true,
                gateway_truth: Some(GatewayTruth::Paid),
                aml_case_status: None,
                aml_severity: None,
                hold_entry_id: None,
                refund: None,
                dispute_at: None,
                failure_code: None,
                post_settlement: None,
            },
        );
    }

    #[test]
    fn runs_have_items_stats_and_settlement_sweeps() {
        let mut ctx = context();
        let first = date_at(
            chrono::NaiveDate::from_ymd_opt(2026, 6, 10).expect("date"),
            12,
            0,
            0,
        )
        .expect("instant");
        for index in 0..3 {
            push_attempt(
                &mut ctx,
                index,
                first + chrono::Duration::days(index as i64),
                "SUCCEEDED",
            );
        }
        generate_reconciliation(&mut ctx).expect("reconciliation");

        assert!(!ctx.dataset.reconciliation_runs.is_empty());
        assert_eq!(ctx.dataset.reconciliation_items.len(), 3);
        let mut matched_total = 0_i64;
        for run in &ctx.dataset.reconciliation_runs {
            let json = run.json("statsJson").expect("stats");
            let id = run.id().expect("run id");
            let items: Vec<&Row> = ctx
                .dataset
                .reconciliation_items
                .iter()
                .filter(|item| item.text("runId") == Some(id))
                .collect();
            let lines = i64::try_from(items.len()).unwrap_or(0);
            let matched = items
                .iter()
                .filter(|item| item.text("result") == Some("MATCHED"))
                .count() as i64;
            assert_eq!(
                json.get("statementLines")
                    .and_then(serde_json::Value::as_i64),
                Some(lines)
            );
            assert_eq!(
                json.get("matched").and_then(serde_json::Value::as_i64),
                Some(matched)
            );
            assert_eq!(
                json.get("mismatched").and_then(serde_json::Value::as_i64),
                Some(lines - matched)
            );
            matched_total += matched;
        }
        assert_eq!(matched_total, 3);
        // Each MATCHED platform-cleared line is swept exactly once under its batch reference.
        let sweeps: Vec<_> = ctx
            .dataset
            .journal_entries
            .iter()
            .filter(|entry| {
                entry
                    .text("refId")
                    .is_some_and(|id| id.starts_with("settlement:"))
            })
            .collect();
        assert!(!sweeps.is_empty());
        for entry in sweeps {
            assert_eq!(entry.text("refType"), Some("SETTLEMENT_SWEEP"));
        }
        // Every item points at the run and (except MISSING_LOCALLY) at a settled attempt.
        for item in &ctx.dataset.reconciliation_items {
            assert!(item.text("runId").is_some());
            assert!(item.amount("statementAmount").is_some());
            if item.text("result") != Some("MISSING_LOCALLY") {
                assert!(item.text("attemptId").is_some());
            }
        }
    }

    #[test]
    fn no_statement_source_is_a_noop() {
        let mut ctx = SeederContext::build(
            crate::synthetic_seed::config::SyntheticSeedConfig {
                profile: SyntheticProfile::Compact,
                seed_key: "g06b".to_string(),
                namespace: "synthv1".to_string(),
                volumes: PROFILES.compact,
                now: chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
                    .and_then(|date| date.and_hms_opt(12, 0, 0))
                    .expect("date"),
            },
            SeedReferences::default(),
        );
        generate_reconciliation(&mut ctx).expect("noop");
        assert!(ctx.dataset.reconciliation_runs.is_empty());
    }
}
