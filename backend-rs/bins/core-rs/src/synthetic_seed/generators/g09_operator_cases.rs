//! Generator 09 — the operator-case queue.
//!
//! Port of `core-back/prisma/syntheticSeeder/generators/09_operatorCasesGenerator.ts`.
//!
//! The queue is fed by evidence that already exists in the graph: UNKNOWN/CONFLICT attempts, held
//! payments, late successes, SUSPENSE settlements and every non-MATCHED reconciliation item. A
//! resolved case always has an executed approval, a pending-checker case always has a pending
//! approval, and a non-terminal attempt is never left behind by a resolved case.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use crate::synthetic_seed::builders::{add_days, add_minutes, chance};
use crate::synthetic_seed::context::{AttemptKind, AttemptMeta, GatewayTruth, SeederContext};
use crate::synthetic_seed::dataset::{Field, Row};
use crate::synthetic_seed::error::SyntheticSeedError;

const STATE_WEIGHTS: [(&str, f64); 4] = [
    ("OPEN", 32.0),
    ("IN_PROGRESS", 24.0),
    ("PENDING_CHECKER", 14.0),
    ("RESOLVED", 30.0),
];

const ATTEMPT_QUOTAS: [(&str, f64); 5] = [
    ("UNKNOWN", 0.35),
    ("CONFLICT", 0.10),
    ("HELD", 0.15),
    ("LATE_SUCCESS", 0.25),
    ("MANUAL_REVIEW", 0.15),
];

const POOL_KINDS: [&str; 7] = [
    "UNKNOWN",
    "HELD",
    "CONFLICT",
    "MISMATCH",
    "LATE_SUCCESS",
    "MANUAL_REVIEW",
    "UNMATCHED_STATEMENT",
];

fn sla_hours(priority: &str) -> i64 {
    match priority {
        "P1" => 4,
        "P2" => 24,
        _ => 72,
    }
}

fn reason_for(kind: &str) -> &'static str {
    match kind {
        "CONFLICT" => "Verified webhook and gateway inquiry disagree; manual outcome requested.",
        "UNKNOWN" => {
            "Gateway did not return a definitive status; attempted inquiry remains inconclusive."
        }
        "HELD" => "Payment is held for manual review before funds can be released.",
        "MISMATCH" => "Statement amount or reference does not match the local attempt.",
        "LATE_SUCCESS" => "A verified payment arrived after the attempt expired.",
        "MANUAL_REVIEW" => "Risk evidence requires an operator decision.",
        _ => "Statement line could not be matched to a local attempt.",
    }
}

fn priority_for(ctx: &mut SeederContext, kind: &str, amount: Decimal) -> &'static str {
    let at_least = |value: i64| amount >= Decimal::from(value);
    match kind {
        "CONFLICT" => "P1",
        "MANUAL_REVIEW" | "UNMATCHED_STATEMENT" => {
            if at_least(1500) {
                "P2"
            } else {
                "P3"
            }
        }
        "UNKNOWN" | "HELD" | "LATE_SUCCESS" => {
            if at_least(750) || ctx.rng.chance(30.0) {
                "P1"
            } else {
                "P2"
            }
        }
        _ => {
            if at_least(1000) {
                "P1"
            } else if ctx.rng.chance(60.0) {
                "P2"
            } else {
                "P3"
            }
        }
    }
}

fn action_for(attempt: Option<&Row>, truth: Option<GatewayTruth>) -> &'static str {
    match attempt {
        Some(attempt)
            if attempt.time("terminalAt").is_none()
                && attempt.text("status") == Some("UNKNOWN") =>
        {
            if truth == Some(GatewayTruth::Paid) {
                "MARK_SUCCEEDED"
            } else {
                "MARK_FAILED"
            }
        }
        _ => "CLOSE_CASE",
    }
}

fn attempt_meta<'a>(ctx: &'a SeederContext, attempt: &Row) -> Option<&'a AttemptMeta> {
    attempt.id().and_then(|id| ctx.meta.attempts.get(id))
}

#[derive(Debug, Clone)]
struct Candidate {
    kind: &'static str,
    attempt: Option<Row>,
    item: Option<Row>,
    evidence_at: NaiveDateTime,
}

fn take(
    ctx: &mut SeederContext,
    pools: &mut BTreeMap<&'static str, Vec<Candidate>>,
    selected: &mut Vec<Candidate>,
    used_attempts: &mut BTreeSet<String>,
    used_items: &mut BTreeSet<String>,
    kind: &'static str,
    mut limit: usize,
) {
    loop {
        if selected.len() >= ctx.config.volumes.operator_cases || limit == 0 {
            break;
        }
        let Some(pool) = pools.get_mut(kind) else {
            break;
        };
        if pool.is_empty() {
            break;
        }
        let index = ctx.rng.int(0, pool.len() as i64 - 1) as usize;
        let candidate = pool.remove(index);
        let attempt_used = candidate
            .attempt
            .as_ref()
            .and_then(Row::id)
            .is_some_and(|id| used_attempts.contains(id));
        let item_used = candidate
            .item
            .as_ref()
            .and_then(Row::id)
            .is_some_and(|id| used_items.contains(id));
        if attempt_used || item_used {
            continue;
        }
        if let Some(id) = candidate.attempt.as_ref().and_then(Row::id) {
            used_attempts.insert(id.to_string());
        }
        if let Some(id) = candidate.item.as_ref().and_then(Row::id) {
            used_items.insert(id.to_string());
        }
        selected.push(candidate);
        limit -= 1;
    }
}

fn push_case_audit(
    ctx: &mut SeederContext,
    actor_id: &str,
    role: &str,
    action: &str,
    case_id: &str,
    at: NaiveDateTime,
    before: serde_json::Value,
    after: serde_json::Value,
    approval_request_id: Option<&str>,
) -> Result<(), SyntheticSeedError> {
    let id = ctx.next_id("audit")?;
    crate::push_row!(
        ctx.dataset.audit_logs,
        Row::new()
            .set("id", id)
            .set("createdAt", at)
            .set("updatedAt", at)
            .set("actorId", actor_id.to_string())
            .set("role", role.to_string())
            .set("action", action.to_string())
            .set("entityType", "OPERATOR_CASE")
            .set("entityId", case_id.to_string())
            .set("beforeJson", before)
            .set("afterJson", after)
            .set(
                "approvalRequestId",
                approval_request_id.map(Field::from).unwrap_or(Field::Null)
            ),
    );
    Ok(())
}

/// Builds the operator cases, their approvals and the audit trail (`generateOperatorCases`).
pub fn generate_operator_cases(ctx: &mut SeederContext) -> Result<(), SyntheticSeedError> {
    let active_platform: Vec<(String, String, bool, bool, String)> = ctx
        .dataset
        .users
        .iter()
        .filter(|user| user.text("merchantId").is_none() && user.text("status") == Some("ACTIVE"))
        .filter_map(|user| {
            Some((
                user.id()?.to_string(),
                user.text_or("role", "").to_string(),
                user.bool("isMaker").unwrap_or(false),
                user.bool("isChecker").unwrap_or(false),
                user.text_or("email", "").to_string(),
            ))
        })
        .collect();
    let operators: Vec<(String, bool)> = active_platform
        .iter()
        .filter(|(_, role, _, _, _)| role == "OPERATOR")
        .map(|(id, _, maker, _, _)| (id.clone(), *maker))
        .collect();
    let operator_pool: Vec<(String, bool)> = if operators.is_empty() {
        active_platform
            .iter()
            .map(|(id, _, maker, _, _)| (id.clone(), *maker))
            .collect()
    } else {
        operators
    };
    if operator_pool.is_empty() {
        return Ok(());
    }
    let checkers: Vec<(String, String, String)> = active_platform
        .iter()
        .filter(|(_, role, _, checker, _)| {
            *checker && matches!(role.as_str(), "FINANCE" | "MLRO" | "SECURITY_ADMIN")
        })
        .map(|(id, role, _, _, email)| (id.clone(), role.clone(), email.clone()))
        .collect();
    let pick_operator = |ctx: &mut SeederContext| -> (String, bool) {
        let index = if operator_pool.len() < 2 {
            0
        } else {
            ctx.rng.int(0, operator_pool.len() as i64 - 1) as usize
        };
        operator_pool[index].clone()
    };

    // Latest step log and inbound event per attempt (the evidence timestamp).
    let mut last_step: BTreeMap<String, NaiveDateTime> = BTreeMap::new();
    for log in &ctx.dataset.attempt_step_logs {
        let Some(attempt_id) = log.text("attemptId") else {
            continue;
        };
        let Some(at) = log.time("createdAt") else {
            continue;
        };
        last_step
            .entry(attempt_id.to_string())
            .and_modify(|current| {
                if at > *current {
                    *current = at;
                }
            })
            .or_insert(at);
    }
    let mut last_inbound: BTreeMap<String, NaiveDateTime> = BTreeMap::new();
    for event in &ctx.dataset.inbound_events {
        let Some(attempt_id) = event.text("attemptId") else {
            continue;
        };
        let Some(at) = event.time("receivedAt") else {
            continue;
        };
        last_inbound
            .entry(attempt_id.to_string())
            .and_modify(|current| {
                if at > *current {
                    *current = at;
                }
            })
            .or_insert(at);
    }
    let runs: BTreeMap<String, NaiveDateTime> = ctx
        .dataset
        .reconciliation_runs
        .iter()
        .filter_map(|run| {
            Some((
                run.id()?.to_string(),
                run.time("ingestedAt")
                    .or_else(|| run.time("windowEnd"))
                    .unwrap_or(ctx.timeline.start),
            ))
        })
        .collect();
    let attempts_by_id: BTreeMap<String, Row> = ctx
        .dataset
        .payment_attempts
        .iter()
        .filter_map(|attempt| Some((attempt.id()?.to_string(), attempt.clone())))
        .collect();

    let mut pools: BTreeMap<&'static str, Vec<Candidate>> =
        POOL_KINDS.iter().map(|kind| (*kind, Vec::new())).collect();

    // Reconciliation-linked cases. The exception budget in generator 06 is derived from this
    // volume, so every non-MATCHED item has a candidate here.
    let items: Vec<Row> = ctx.dataset.reconciliation_items.clone();
    for item in items {
        if item.text("result") == Some("MATCHED") {
            continue;
        }
        let attempt = item
            .text("attemptId")
            .and_then(|id| attempts_by_id.get(id))
            .cloned();
        let evidence_at = item
            .text("runId")
            .and_then(|id| runs.get(id).copied())
            .or_else(|| item.time("createdAt"))
            .unwrap_or(ctx.timeline.start);
        if item.text("result") == Some("MISSING_LOCALLY") {
            pools
                .entry("UNMATCHED_STATEMENT")
                .or_default()
                .push(Candidate {
                    kind: "UNMATCHED_STATEMENT",
                    attempt: None,
                    item: Some(item),
                    evidence_at,
                });
        } else if attempt.is_some() {
            pools.entry("MISMATCH").or_default().push(Candidate {
                kind: "MISMATCH",
                attempt,
                item: Some(item),
                evidence_at,
            });
        }
    }

    let attempt_rows: Vec<Row> = ctx.dataset.payment_attempts.clone();
    for attempt in attempt_rows {
        let Some(id) = attempt.id().map(str::to_string) else {
            continue;
        };
        let Some(info) = ctx.meta.attempts.get(&id).cloned() else {
            continue;
        };
        let status = attempt.text_or("status", "").to_string();
        let step_at = last_step
            .get(&id)
            .copied()
            .or_else(|| attempt.time("createdAt"))
            .unwrap_or(ctx.timeline.start);
        let inbound_at = last_inbound.get(&id).copied().unwrap_or(step_at);
        if status == "UNKNOWN" && info.kind == AttemptKind::Conflict {
            pools.entry("CONFLICT").or_default().push(Candidate {
                kind: "CONFLICT",
                attempt: Some(attempt.clone()),
                item: None,
                evidence_at: inbound_at,
            });
        } else if status == "UNKNOWN" {
            pools.entry("UNKNOWN").or_default().push(Candidate {
                kind: "UNKNOWN",
                attempt: Some(attempt.clone()),
                item: None,
                evidence_at: step_at,
            });
        } else if info.kind == AttemptKind::AmlHeld {
            let escalated = info.aml_case_status.as_deref() == Some("ESCALATED_STR");
            let kind = if escalated { "MANUAL_REVIEW" } else { "HELD" };
            pools.entry(kind).or_default().push(Candidate {
                kind: if escalated { "MANUAL_REVIEW" } else { "HELD" },
                attempt: Some(attempt.clone()),
                item: None,
                evidence_at: attempt.time("createdAt").unwrap_or(step_at),
            });
        } else if matches!(info.kind, AttemptKind::LateSuccess | AttemptKind::Suspense) {
            pools.entry("LATE_SUCCESS").or_default().push(Candidate {
                kind: "LATE_SUCCESS",
                attempt: Some(attempt.clone()),
                item: None,
                evidence_at: last_inbound
                    .get(&id)
                    .copied()
                    .or_else(|| attempt.time("terminalAt"))
                    .unwrap_or(step_at),
            });
        }
    }

    let mut used_attempts: BTreeSet<String> = BTreeSet::new();
    let mut used_items: BTreeSet<String> = BTreeSet::new();
    let mut selected: Vec<Candidate> = Vec::new();
    // Reconciliation exceptions come first: every non-MATCHED statement line must end up with a
    // case, otherwise the reconciliation page shows an unexplained exception nobody can resolve.
    let budget = ctx.config.volumes.operator_cases;
    take(
        ctx,
        &mut pools,
        &mut selected,
        &mut used_attempts,
        &mut used_items,
        "MISMATCH",
        budget,
    );
    take(
        ctx,
        &mut pools,
        &mut selected,
        &mut used_attempts,
        &mut used_items,
        "UNMATCHED_STATEMENT",
        budget,
    );
    let remaining_budget = budget.saturating_sub(selected.len());
    for (kind, ratio) in ATTEMPT_QUOTAS {
        let quota = (remaining_budget as f64 * ratio).round() as usize;
        take(
            ctx,
            &mut pools,
            &mut selected,
            &mut used_attempts,
            &mut used_items,
            kind,
            quota,
        );
    }
    // Fill any shortfall from all remaining valid candidates.
    let mut cursor = 0_usize;
    while selected.len() < budget {
        let kind = POOL_KINDS[cursor % POOL_KINDS.len()];
        cursor += 1;
        if POOL_KINDS
            .iter()
            .all(|entry| pools.get(*entry).map(Vec::is_empty).unwrap_or(true))
        {
            break;
        }
        take(
            ctx,
            &mut pools,
            &mut selected,
            &mut used_attempts,
            &mut used_items,
            kind,
            1,
        );
    }

    for candidate in selected {
        let attempt = candidate.attempt.clone();
        let item = candidate.item.clone();
        let amount = attempt
            .as_ref()
            .and_then(|row| row.amount("totalChargedAmount"))
            .or_else(|| item.as_ref().and_then(|row| row.amount("statementAmount")))
            .unwrap_or_default();
        let suspense = candidate
            .attempt
            .as_ref()
            .and_then(|row| attempt_meta(ctx, row))
            .map(|info| info.kind == AttemptKind::Suspense)
            .unwrap_or(false);
        let priority = if suspense {
            "P1"
        } else {
            priority_for(ctx, candidate.kind, amount)
        };
        let created_at = std::cmp::min(
            ctx.timeline.end,
            add_minutes(candidate.evidence_at, ctx.rng.int(2, 45)),
        );
        let mut state = if suspense {
            "OPEN"
        } else {
            ctx.rng.weighted(&STATE_WEIGHTS).unwrap_or("OPEN")
        };
        // A resolved case must never leave a non-terminal attempt behind: the real resolution
        // workflow would have closed or failed it first.
        let non_terminal = attempt
            .as_ref()
            .is_some_and(|row| row.time("terminalAt").is_none());
        if non_terminal {
            if state == "RESOLVED" {
                state = "PENDING_CHECKER";
            }
            if state == "PENDING_CHECKER"
                && attempt.as_ref().and_then(|row| row.text("status")) != Some("UNKNOWN")
            {
                state = "IN_PROGRESS";
            }
        }
        let assigned_at = std::cmp::min(
            ctx.timeline.end,
            add_minutes(created_at, ctx.rng.int(2, 90)),
        );
        let inquiry_at = std::cmp::min(
            ctx.timeline.end,
            add_minutes(created_at, ctx.rng.int(5, 180)),
        );
        let assignee = if state == "OPEN" && !chance(ctx, 55.0) {
            None
        } else {
            Some(pick_operator(ctx))
        };
        let maker = assignee.clone().unwrap_or_else(|| pick_operator(ctx));
        let checker = checkers
            .iter()
            .find(|(id, _, _)| *id != maker.0)
            .or_else(|| checkers.first())
            .cloned();
        let proposed_at = std::cmp::min(
            ctx.timeline.end,
            add_minutes(created_at, ctx.rng.int(10, 360)),
        );
        let resolved_at = std::cmp::min(
            ctx.timeline.end,
            add_minutes(proposed_at, ctx.rng.int(10, 480)),
        );
        let mut updated_at = if state == "OPEN" && assignee.is_none() {
            created_at
        } else {
            assigned_at
        };
        if state == "IN_PROGRESS" {
            updated_at = inquiry_at;
        }
        if matches!(state, "PENDING_CHECKER" | "RESOLVED") {
            if let Some((checker_id, checker_role, checker_email)) = checker {
                let approval_id = ctx.next_id("approval")?;
                let truth = attempt
                    .as_ref()
                    .and_then(|row| attempt_meta(ctx, row))
                    .and_then(|info| info.gateway_truth);
                let action = action_for(attempt.as_ref(), truth);
                let provider_reference = attempt
                    .as_ref()
                    .and_then(|row| row.text("providerReference"))
                    .map(str::to_string)
                    .or_else(|| {
                        if candidate.kind == "LATE_SUCCESS" {
                            attempt.as_ref().and_then(Row::id).map(|id| {
                                format!(
                                    "FK-LATE-{}",
                                    id.chars()
                                        .rev()
                                        .take(8)
                                        .collect::<String>()
                                        .chars()
                                        .rev()
                                        .collect::<String>()
                                )
                            })
                        } else {
                            None
                        }
                    });
                let case_id = ctx.next_id("operator-case")?;
                let payload = serde_json::json!({
                    "action": action,
                    "reason": reason_for(candidate.kind),
                    "notes": format!("Seeded {} case resolution.", candidate.kind),
                    "providerReference": provider_reference,
                    "settledAmount": if action == "MARK_SUCCEEDED" {
                        attempt
                            .as_ref()
                            .and_then(|row| row.money("settledAmount"))
                            .or_else(|| attempt.as_ref().and_then(|row| row.money("totalChargedAmount")))
                    } else {
                        None
                    },
                    "caseId": case_id,
                    "caseRef": attempt
                        .as_ref()
                        .and_then(|row| row.text("reference"))
                        .or_else(|| item.as_ref().and_then(|row| row.text("ourReference")))
                        .unwrap_or(""),
                    "attemptId": attempt.as_ref().and_then(Row::id),
                    "attemptReference": attempt.as_ref().and_then(|row| row.text("reference")),
                    "proposedAt": crate::synthetic_seed::registry::format_iso(proposed_at),
                });
                let approval_state = if state == "RESOLVED" {
                    "EXECUTED"
                } else {
                    "PENDING_REVIEW"
                };
                crate::push_row!(
                    ctx.dataset.approval_requests,
                    Row::new()
                        .set("id", approval_id.clone())
                        .set("createdAt", proposed_at)
                        .set(
                            "updatedAt",
                            if state == "RESOLVED" {
                                resolved_at
                            } else {
                                proposed_at
                            }
                        )
                        .set("subjectType", "OPERATOR_CASE")
                        .set("subjectId", case_id.clone())
                        .set("payloadDiffJson", payload)
                        .set("makerReason", Field::Null)
                        .set("mode", "STANDARD")
                        .set("baseVersion", Field::Null)
                        .set("expiresAt", add_days(proposed_at, 3))
                        .set("ratifyDueAt", Field::Null)
                        .set("makerUserId", maker.0.clone())
                        .set(
                            "checkerUserId",
                            if state == "RESOLVED" {
                                Field::from(checker_id.clone())
                            } else {
                                Field::Null
                            }
                        )
                        .set("state", approval_state.to_string())
                        .set("rejectionReason", Field::Null)
                        .set("riskAcceptanceNote", Field::Null),
                );
                updated_at = if state == "RESOLVED" {
                    resolved_at
                } else {
                    proposed_at
                };
                let resolution_notes = if state == "RESOLVED" {
                    Some(format!(
                        "Resolution action: {action}\nReason: {}\nChecker: {checker_email}\nExecuted at: {}",
                        reason_for(candidate.kind),
                        crate::synthetic_seed::registry::format_iso(resolved_at)
                    ))
                } else {
                    None
                };
                crate::push_row!(
                    ctx.dataset.operator_cases,
                    Row::new()
                        .set("id", case_id.clone())
                        .set("createdAt", created_at)
                        .set("updatedAt", updated_at)
                        .set(
                            "attemptId",
                            attempt
                                .as_ref()
                                .and_then(Row::id)
                                .map(Field::from)
                                .unwrap_or(Field::Null)
                        )
                        .set(
                            "reconciliationItemId",
                            item.as_ref()
                                .and_then(Row::id)
                                .map(Field::from)
                                .unwrap_or(Field::Null)
                        )
                        .set("kind", candidate.kind.to_string())
                        .set("priority", priority.to_string())
                        .set(
                            "slaDueAt",
                            add_minutes(created_at, sla_hours(priority) * 60)
                        )
                        .set("state", state.to_string())
                        .set(
                            "assigneeUserId",
                            assignee
                                .clone()
                                .map(|(id, _)| id)
                                .unwrap_or(maker.0.clone())
                        )
                        .set(
                            "resolutionNotes",
                            resolution_notes.map(Field::from).unwrap_or(Field::Null)
                        )
                        .set("approvalRequestId", approval_id.clone()),
                );
                if let Some(item) = &item {
                    if let Some(item_id) = item.id() {
                        crate::synthetic_seed::builders::update_row_by_id(
                            ctx,
                            "reconciliationItems",
                            item_id,
                            |row| {
                                row.put("operatorCaseId", case_id.clone());
                            },
                        );
                    }
                }
                push_case_audit(
                    ctx,
                    &maker.0,
                    "OPERATOR",
                    "OPERATOR_CASE_OPENED",
                    &case_id,
                    created_at,
                    serde_json::json!({}),
                    serde_json::json!({
                        "kind": candidate.kind,
                        "priority": priority,
                        "state": "OPEN"
                    }),
                    None,
                )?;
                push_case_audit(
                    ctx,
                    &maker.0,
                    "OPERATOR",
                    "OPERATOR_CASE_RESOLUTION_PROPOSED",
                    &case_id,
                    proposed_at,
                    serde_json::json!({"state": state}),
                    serde_json::json!({"state": "PENDING_CHECKER", "action": action}),
                    Some(&approval_id),
                )?;
                if state == "RESOLVED" {
                    push_case_audit(
                        ctx,
                        &checker_id,
                        &checker_role,
                        "OPERATOR_CASE_RESOLVED",
                        &case_id,
                        resolved_at,
                        serde_json::json!({"state": "PENDING_CHECKER"}),
                        serde_json::json!({"state": "RESOLVED", "action": action}),
                        Some(&approval_id),
                    )?;
                }
                continue;
            }
        }

        let case_id = ctx.next_id("operator-case")?;
        crate::push_row!(
            ctx.dataset.operator_cases,
            Row::new()
                .set("id", case_id.clone())
                .set("createdAt", created_at)
                .set("updatedAt", updated_at)
                .set(
                    "attemptId",
                    attempt
                        .as_ref()
                        .and_then(Row::id)
                        .map(Field::from)
                        .unwrap_or(Field::Null)
                )
                .set(
                    "reconciliationItemId",
                    item.as_ref()
                        .and_then(Row::id)
                        .map(Field::from)
                        .unwrap_or(Field::Null)
                )
                .set("kind", candidate.kind.to_string())
                .set("priority", priority.to_string())
                .set(
                    "slaDueAt",
                    add_minutes(created_at, sla_hours(priority) * 60)
                )
                .set("state", state.to_string())
                .set(
                    "assigneeUserId",
                    assignee
                        .clone()
                        .map(|(id, _)| id)
                        .map(Field::from)
                        .unwrap_or(Field::Null)
                )
                .set("resolutionNotes", Field::Null)
                .set("approvalRequestId", Field::Null),
        );
        if let Some(item) = &item {
            if let Some(item_id) = item.id() {
                crate::synthetic_seed::builders::update_row_by_id(
                    ctx,
                    "reconciliationItems",
                    item_id,
                    |row| {
                        row.put("operatorCaseId", case_id.clone());
                    },
                );
            }
        }
        let actor = assignee.clone().unwrap_or_else(|| maker.clone());
        push_case_audit(
            ctx,
            &actor.0,
            "OPERATOR",
            "OPERATOR_CASE_OPENED",
            &case_id,
            created_at,
            serde_json::json!({}),
            serde_json::json!({
                "kind": candidate.kind,
                "priority": priority,
                "state": "OPEN"
            }),
            None,
        )?;
        if let Some(assignee) = &assignee {
            push_case_audit(
                ctx,
                &assignee.0,
                "OPERATOR",
                "OPERATOR_CASE_ASSIGNED",
                &case_id,
                assigned_at,
                serde_json::json!({"assigneeUserId": null}),
                serde_json::json!({"assigneeUserId": assignee.0}),
                None,
            )?;
        }
        if state == "IN_PROGRESS" && matches!(candidate.kind, "UNKNOWN" | "CONFLICT") {
            push_case_audit(
                ctx,
                &actor.0,
                "OPERATOR",
                "OPERATOR_CASE_INQUIRY_SCHEDULED",
                &case_id,
                inquiry_at,
                serde_json::json!({"state": "OPEN"}),
                serde_json::json!({
                    "state": "IN_PROGRESS",
                    "attemptId": attempt.as_ref().and_then(Row::id)
                }),
                None,
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::audit::audit_operator_cases;
    use crate::synthetic_seed::config::{SyntheticProfile, PROFILES};
    use crate::synthetic_seed::context::SeedReferences;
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

    fn context() -> SeederContext {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("date");
        let mut volumes = PROFILES.compact;
        volumes.merchants = 1;
        volumes.users = 2;
        volumes.years_span = 0.5;
        volumes.operator_cases = 1;
        volumes.disputes = 0;
        volumes.adjustments = 0;
        volumes.cashouts = 0;
        volumes.reconciliation_runs = 0;
        volumes.reconciliation_items = 0;
        volumes.aml_screenings = 0;
        volumes.aml_cases = 0;
        SeederContext::build(
            crate::synthetic_seed::config::SyntheticSeedConfig {
                profile: SyntheticProfile::Compact,
                seed_key: "g09".to_string(),
                namespace: "synthv1".to_string(),
                volumes,
                now,
            },
            SeedReferences::default(),
        )
    }

    fn push_user(ctx: &mut SeederContext, role: &str, maker: bool, checker: bool, email: &str) {
        let id = ctx.next_id("user").expect("user id");
        crate::push_row!(
            ctx.dataset.users,
            Row::new()
                .set("id", id)
                .set("createdAt", instant(1))
                .set("updatedAt", instant(1))
                .set("merchantId", Field::Null)
                .set("email", email.to_string())
                .set("status", "ACTIVE")
                .set("role", role.to_string())
                .set("isMaker", maker)
                .set("isChecker", checker)
        );
    }

    #[test]
    fn unknown_attempt_becomes_an_evidenced_case() {
        let mut ctx = context();
        push_user(&mut ctx, "OPERATOR", true, false, "operator@test.ly");
        push_user(&mut ctx, "FINANCE", false, true, "finance@test.ly");
        let attempt_id = ctx.next_id("attempt").expect("attempt");
        crate::push_row!(
            ctx.dataset.payment_attempts,
            Row::new()
                .set("id", attempt_id.clone())
                .set("createdAt", instant(2))
                .set("updatedAt", instant(3))
                .set("reference", "REF-UNKNOWN")
                .set("status", "UNKNOWN")
                .set("totalChargedAmount", "900.0000")
                .set("settledAmount", Field::Null)
                .set("providerReference", "FK-UNKNOWN")
        );
        ctx.meta.attempts.insert(
            attempt_id.clone(),
            AttemptMeta {
                path: vec!["CREATED".to_string(), "UNKNOWN".to_string()],
                times: vec![instant(2), instant(3)],
                kind: AttemptKind::StuckUnknown,
                ownership_mode: crate::synthetic_seed::context::OwnershipMode::PlatformClearing,
                fee_accrual: false,
                gateway_id: "00000000-0000-7000-8000-000000000401".to_string(),
                gateway_code: "testgw".to_string(),
                wallet_gl_account_id: "00000000-0000-7000-8000-000000000402".to_string(),
                wallet_id: "00000000-0000-7000-8000-000000000403".to_string(),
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
        crate::push_row!(
            ctx.dataset.attempt_step_logs,
            Row::new()
                .set("id", ctx.next_id("step").expect("step"))
                .set("createdAt", instant(3))
                .set("updatedAt", instant(3))
                .set("attemptId", attempt_id.clone())
                .set("phase", "SUBMIT")
                .set("outcome", "TIMEOUT")
        );

        generate_operator_cases(&mut ctx).expect("generator");

        assert_eq!(ctx.dataset.operator_cases.len(), 1);
        let case = &ctx.dataset.operator_cases[0];
        assert_eq!(case.text("kind"), Some("UNKNOWN"));
        assert!(case.text("attemptId").is_some());
        assert!(case.time("slaDueAt") >= case.time("createdAt"));
        let state = case.text_or("state", "");
        if matches!(state, "PENDING_CHECKER" | "RESOLVED") {
            let approval_id = case.text("approvalRequestId").expect("approval");
            let approval = ctx
                .dataset
                .approval_requests
                .iter()
                .find(|row| row.id() == Some(approval_id))
                .expect("approval row");
            assert_ne!(approval.text("makerUserId"), approval.text("checkerUserId"));
            assert_eq!(approval.text("subjectType"), Some("OPERATOR_CASE"));
        }
        assert!(!ctx.dataset.audit_logs.is_empty());
        let audit = audit_operator_cases(&ctx);
        assert_eq!(audit.violations(), 0, "{:?}", audit.samples);
    }

    #[test]
    fn empty_operator_pool_is_a_noop() {
        let mut ctx = context();
        generate_operator_cases(&mut ctx).expect("noop");
        assert!(ctx.dataset.operator_cases.is_empty());
    }
}
