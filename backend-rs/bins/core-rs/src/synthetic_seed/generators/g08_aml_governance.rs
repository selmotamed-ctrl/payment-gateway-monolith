//! Generator 08 — screenings, AML cases, regulatory reports, approvals, notices and audit rows.
//!
//! Port of `core-back/prisma/syntheticSeeder/generators/08_amlAndGovernanceQueues.ts`.
//!
//! Every approval satisfies `maker != checker`, the maker carries `is_maker` and the checker
//! `is_checker` (the role flags of `scripts/createAdminPlan.ts`); a decided approval is dated after
//! its subject was proposed and before the simulation clock. Audit rows are derived from the events
//! that really happened (executed adjustments, opened disputes, resolved AML cases, onboarding
//! decisions), not invented at random.

use std::collections::BTreeMap;

use chrono::NaiveDateTime;

use crate::synthetic_seed::builders::{add_days, add_minutes, between, max_date, sha256_like};
use crate::synthetic_seed::context::SeederContext;
use crate::synthetic_seed::dataset::{Field, Row};
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::money::{decimal_of, money};

/// The screening results and their weights.
const SCREENING_RESULT: [(&str, f64); 4] = [
    ("CLEAR", 9000.0),
    ("POTENTIAL_MATCH", 800.0),
    ("CONFIRMED_MATCH", 100.0),
    ("ERROR", 100.0),
];
const SCREENING_TRIGGER: [(&str, f64); 3] =
    [("PERIODIC", 70.0), ("LIST_UPDATE", 25.0), ("MANUAL", 5.0)];
const MATCH_DISPOSITION: [(&str, f64); 4] = [
    ("UNREVIEWED", 40.0),
    ("FALSE_POSITIVE", 40.0),
    ("TRUE_MATCH", 10.0),
    ("ESCALATED", 10.0),
];
const SCREENING_CASE_STATUS: [(&str, f64); 7] = [
    ("OPEN", 25.0),
    ("IN_REVIEW", 25.0),
    ("PENDING_CHECKER", 15.0),
    ("RELEASED", 15.0),
    ("REJECTED_VOID", 8.0),
    ("FROZEN", 5.0),
    ("ESCALATED_STR", 7.0),
];
const REPORT_STATUS: [(&str, f64); 6] = [
    ("DRAFT", 15.0),
    ("PENDING_CHECKER", 20.0),
    ("APPROVED", 20.0),
    ("SUBMITTED", 20.0),
    ("ACKNOWLEDGED", 20.0),
    ("REJECTED_BY_AUTHORITY", 5.0),
];
const NOTIFICATION_STATUS: [(&str, f64); 3] =
    [("DELIVERED", 94.0), ("FAILED", 4.0), ("SUPPRESSED", 2.0)];
const MATCH_LISTS: [&str; 4] = ["SANCTIONS", "PEP", "ADVERSE_MEDIA", "INTERNAL_WATCHLIST"];
const MATCH_NAMES: [&str; 4] = ["Mohamed Ali", "Ahmed Salem", "Omar Khaled", "Ali Hassan"];
const ACTION_ROLES: [&str; 3] = ["OPERATOR", "GATEWAY_ADMIN", "SECURITY_ADMIN"];

/// A platform employee the generators can pick (`SeededStaff`).
#[derive(Debug, Clone)]
struct StaffRow {
    id: String,
    role: String,
    is_maker: bool,
    is_checker: bool,
}

fn load_staff(ctx: &SeederContext) -> Vec<StaffRow> {
    ctx.dataset
        .users
        .iter()
        .filter(|user| user.text("merchantId").is_none() && user.text("status") == Some("ACTIVE"))
        .filter_map(|user| {
            Some(StaffRow {
                id: user.id()?.to_string(),
                role: user.text_or("role", "").to_string(),
                is_maker: user.bool("isMaker").unwrap_or(false),
                is_checker: user.bool("isChecker").unwrap_or(false),
            })
        })
        .collect()
}

fn pick_index(ctx: &mut SeederContext, len: usize) -> usize {
    if len < 2 {
        return 0;
    }
    ctx.rng.int(0, len as i64 - 1) as usize
}

fn pick_staff(ctx: &mut SeederContext, list: &[StaffRow]) -> Option<StaffRow> {
    if list.is_empty() {
        return None;
    }
    let index = pick_index(ctx, list.len());
    list.get(index).cloned()
}

fn by_role(staff: &[StaffRow], roles: &[&str]) -> Vec<StaffRow> {
    staff
        .iter()
        .filter(|user| roles.contains(&user.role.as_str()))
        .cloned()
        .collect()
}

fn makers(staff: &[StaffRow]) -> Vec<StaffRow> {
    staff.iter().filter(|user| user.is_maker).cloned().collect()
}

fn checker_for(
    ctx: &mut SeederContext,
    staff: &[StaffRow],
    maker_id: &str,
    roles: &[&str],
) -> Option<StaffRow> {
    let pool: Vec<StaffRow> = if roles.is_empty() {
        staff
            .iter()
            .filter(|user| user.is_checker)
            .cloned()
            .collect()
    } else {
        staff
            .iter()
            .filter(|user| user.is_checker && roles.contains(&user.role.as_str()))
            .cloned()
            .collect()
    };
    let pool: Vec<StaffRow> = pool
        .into_iter()
        .filter(|user| user.id != maker_id)
        .collect();
    pick_staff(ctx, &pool)
}

/// `approvedMaker` fallbacks: an OPERATOR maker first, then any maker.
fn preferred_maker(
    ctx: &mut SeederContext,
    staff: &[StaffRow],
) -> Result<StaffRow, SyntheticSeedError> {
    let operators = by_role(staff, &["OPERATOR"])
        .into_iter()
        .filter(|user| user.is_maker)
        .collect::<Vec<_>>();
    if let Some(user) = pick_staff(ctx, &operators) {
        return Ok(user);
    }
    let any = makers(staff);
    if let Some(user) = pick_staff(ctx, &any) {
        return Ok(user);
    }
    Err(SyntheticSeedError::generation(
        "the synthetic staff has no maker principal for an approval",
    ))
}

fn maker_in_roles(
    ctx: &mut SeederContext,
    staff: &[StaffRow],
    roles: &[&str],
) -> Result<StaffRow, SyntheticSeedError> {
    let pool: Vec<StaffRow> = by_role(staff, roles)
        .into_iter()
        .filter(|user| user.is_maker)
        .collect();
    if let Some(user) = pick_staff(ctx, &pool) {
        return Ok(user);
    }
    preferred_maker(ctx, staff)
}

fn clamp(ctx: &SeederContext, at: NaiveDateTime) -> NaiveDateTime {
    at.min(ctx.timeline.end)
}

#[derive(Default)]
struct ApprovalFacts {
    id: String,
    updated_at: NaiveDateTime,
}

struct ApprovalInput<'a> {
    subject_type: &'a str,
    subject_id: &'a str,
    payload: serde_json::Value,
    maker: &'a StaffRow,
    checker: Option<&'a StaffRow>,
    state: &'a str,
    created_at: NaiveDateTime,
    decided_at: Option<NaiveDateTime>,
    mode: &'a str,
    base_version: Option<i64>,
}

fn push_approval(
    ctx: &mut SeederContext,
    input: ApprovalInput<'_>,
) -> Result<ApprovalFacts, SyntheticSeedError> {
    let created_at = clamp(ctx, input.created_at);
    let decided_at = input
        .decided_at
        .map(|at| {
            clamp(
                ctx,
                max_date(&[Some(at), Some(add_minutes(created_at, 1))]).unwrap_or(at),
            )
        })
        .unwrap_or(created_at);
    let id = ctx.next_id("approval")?;
    let checker_id = if matches!(input.state, "PENDING_REVIEW" | "DRAFT") {
        None
    } else {
        input.checker.map(|user| user.id.clone())
    };
    let rejection = if input.state == "REJECTED" {
        Some("Rejected after policy review.".to_string())
    } else {
        None
    };
    let ratify_due = if input.mode == "EMERGENCY_RATIFICATION" {
        Some(add_days(created_at, 1))
    } else {
        None
    };
    crate::push_row!(
        ctx.dataset.approval_requests,
        Row::new()
            .set("id", id.clone())
            .set("createdAt", created_at)
            .set("updatedAt", decided_at)
            .set("subjectType", input.subject_type.to_string())
            .set("subjectId", input.subject_id.to_string())
            .set("payloadDiffJson", input.payload)
            .set(
                "makerReason",
                "Maker request submitted for four-eyes review.".to_string()
            )
            .set("mode", input.mode.to_string())
            .set(
                "baseVersion",
                input.base_version.map(Field::from).unwrap_or(Field::Null)
            )
            .set("expiresAt", add_days(created_at, 7))
            .set(
                "ratifyDueAt",
                ratify_due.map(Field::from).unwrap_or(Field::Null)
            )
            .set("makerUserId", input.maker.id.clone())
            .set(
                "checkerUserId",
                checker_id.map(Field::from).unwrap_or(Field::Null)
            )
            .set("state", input.state.to_string())
            .set(
                "rejectionReason",
                rejection.map(Field::from).unwrap_or(Field::Null)
            )
            .set("riskAcceptanceNote", Field::Null),
    );
    Ok(ApprovalFacts {
        id,
        updated_at: decided_at,
    })
}

fn push_audit(
    ctx: &mut SeederContext,
    actor: &StaffRow,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    at: NaiveDateTime,
    before: serde_json::Value,
    after: serde_json::Value,
    approval_request_id: Option<&str>,
) -> Result<(), SyntheticSeedError> {
    let when = clamp(ctx, at);
    let id = ctx.next_id("audit")?;
    crate::push_row!(
        ctx.dataset.audit_logs,
        Row::new()
            .set("id", id)
            .set("createdAt", when)
            .set("updatedAt", when)
            .set("actorId", actor.id.clone())
            .set("role", actor.role.clone())
            .set("action", action.to_string())
            .set("entityType", entity_type.to_string())
            .set("entityId", entity_id.to_string())
            .set("beforeJson", before)
            .set("afterJson", after)
            .set(
                "approvalRequestId",
                approval_request_id.map(Field::from).unwrap_or(Field::Null)
            ),
    );
    Ok(())
}

fn sla_hours(severity: &str) -> i64 {
    match severity {
        "CRITICAL" => 4,
        "HIGH" => 24,
        "MEDIUM" => 72,
        _ => 120,
    }
}

/// Builds screenings, AML cases, STR reports, approvals, notifications, audit rows and change logs.
pub fn generate_aml_and_governance_queues(
    ctx: &mut SeederContext,
) -> Result<(), SyntheticSeedError> {
    let staff = load_staff(ctx);
    if staff.is_empty() {
        return Ok(());
    }
    // The disabled system-drafter principal is not part of `staff` (it is not ACTIVE) but it may
    // still be the maker of a chargeback or report draft, exactly like the TypeScript lookup.
    let system_user = ctx.meta.system_user_id.as_deref().and_then(|id| {
        ctx.dataset
            .users
            .iter()
            .find(|user| user.id() == Some(id))
            .map(|user| StaffRow {
                id: id.to_string(),
                role: user.text_or("role", "").to_string(),
                is_maker: user.bool("isMaker").unwrap_or(false),
                is_checker: user.bool("isChecker").unwrap_or(false),
            })
    });
    let end = ctx.timeline.end;
    let compliance_pool = {
        let pool = by_role(&staff, &["COMPLIANCE", "MLRO"]);
        if pool.is_empty() {
            staff.clone()
        } else {
            pool
        }
    };

    // ------------------------------------------------------------ screenings
    let mut join_by_merchant: BTreeMap<String, Row> = BTreeMap::new();
    for join in &ctx.dataset.join_requests {
        if let Some(merchant_id) = join.text("merchantId") {
            join_by_merchant.insert(merchant_id.to_string(), join.clone());
        }
    }
    let merchant_ids: Vec<(String, Row)> = ctx
        .dataset
        .merchants
        .iter()
        .filter_map(|merchant| Some((merchant.id()?.to_string(), merchant.clone())))
        .collect();

    struct ScreeningFacts {
        id: String,
        subject_type: String,
        subject_id: String,
        result: String,
        highest_score: Option<rust_decimal::Decimal>,
        requested_at: NaiveDateTime,
    }

    let add_screening = |ctx: &mut SeederContext,
                         subject_type: &str,
                         subject_id: &str,
                         trigger: &str,
                         result: &str,
                         requested_at: NaiveDateTime|
     -> Result<ScreeningFacts, SyntheticSeedError> {
        let id = ctx.next_id("aml-screening")?;
        let match_count = if matches!(result, "POTENTIAL_MATCH" | "CONFIRMED_MATCH") {
            ctx.rng.int(1, 2)
        } else {
            0
        };
        let at = clamp(ctx, requested_at);
        let highest_score = if match_count > 0 {
            Some(decimal_of(&ctx.rng.decimal_text(70.0, 99.0, 2))?)
        } else {
            None
        };
        let provider_ref = format!(
            "scr-{}",
            sha256_like(ctx, &id).get(0..12).unwrap_or("000000000000")
        );
        let input_hash = sha256_like(ctx, &format!("screening-input:{id}"));
        let completed = if result == "ERROR" {
            None
        } else {
            let delay = ctx.rng.int(1, 30);
            Some(clamp(ctx, add_minutes(at, delay)))
        };
        crate::push_row!(
            ctx.dataset.aml_screenings,
            Row::new()
                .set("id", id.clone())
                .set("createdAt", at)
                .set("updatedAt", at)
                .set("subjectType", subject_type.to_string())
                .set("subjectId", subject_id.to_string())
                .set("trigger", trigger.to_string())
                .set("providerCode", "INTERNAL_WATCHLIST")
                .set("providerRequestRef", provider_ref)
                .set(
                    "listVersionsJson",
                    serde_json::json!({
                        "sanctions": "v2026.10",
                        "pep": "v2026.10",
                        "adverse_media": "v2026.09"
                    })
                )
                .set("inputHash", input_hash)
                .set("result", result.to_string())
                .set("matchCount", match_count)
                .set(
                    "highestScore",
                    highest_score.map(Field::from).unwrap_or(Field::Null)
                )
                .set("requestedAt", at)
                .set(
                    "completedAt",
                    completed.map(Field::from).unwrap_or(Field::Null)
                ),
        );
        for _ in 0..match_count {
            let disposition = ctx.rng.weighted(&MATCH_DISPOSITION).unwrap_or("UNREVIEWED");
            let reviewer = pick_staff(ctx, &compliance_pool);
            let reviewer_id = if disposition == "UNREVIEWED" {
                Field::Null
            } else {
                reviewer
                    .as_ref()
                    .map(|user| Field::from(user.id.clone()))
                    .unwrap_or(Field::Null)
            };
            let notes = match disposition {
                "FALSE_POSITIVE" => Some("Reviewed and dismissed.".to_string()),
                "UNREVIEWED" => None,
                _ => Some("Reviewed by compliance.".to_string()),
            };
            let score = decimal_of(&ctx.rng.decimal_text(70.0, 99.0, 2))?;
            let list_type = ctx.rng.pick(&MATCH_LISTS).copied().unwrap_or("SANCTIONS");
            let matched_name = ctx.rng.pick(&MATCH_NAMES).copied().unwrap_or("Ali Hassan");
            let entry_ref = format!("LST-{}", ctx.rng.int(10_000, 99_999));
            let suppress = disposition == "FALSE_POSITIVE" && ctx.rng.chance(30.0);
            let match_id = ctx.next_id("aml-match")?;
            crate::push_row!(
                ctx.dataset.aml_screening_matches,
                Row::new()
                    .set("id", match_id)
                    .set("createdAt", at)
                    .set("updatedAt", at)
                    .set("screeningId", id.clone())
                    .set("listType", list_type.to_string())
                    .set("listName", "Consolidated screening list")
                    .set("listEntryRef", entry_ref)
                    .set("matchedName", matched_name.to_string())
                    .set("score", score)
                    .set(
                        "attributesJson",
                        serde_json::json!({"country": "LY", "dateOfBirth": "1980-01-01"})
                    )
                    .set("disposition", disposition.to_string())
                    .set("dispositionById", reviewer_id)
                    .set(
                        "dispositionNotes",
                        notes.map(Field::from).unwrap_or(Field::Null)
                    )
                    .set("suppressFuture", suppress)
                    .set("suppressUntil", Field::Null),
            );
        }
        Ok(ScreeningFacts {
            id,
            subject_type: subject_type.to_string(),
            subject_id: subject_id.to_string(),
            result: result.to_string(),
            highest_score,
            requested_at: at,
        })
    };

    for (merchant_id, _) in &merchant_ids {
        let Some(join) = join_by_merchant.get(merchant_id) else {
            continue;
        };
        let Some(submitted_at) = join.time("submittedAt") else {
            continue;
        };
        let at = add_minutes(submitted_at, ctx.rng.int(1, 20));
        let screening = add_screening(ctx, "MERCHANT", merchant_id, "ONBOARDING", "CLEAR", at)?;
        let join_id = join.id().map(str::to_string);
        if let Some(join_id) = join_id {
            crate::synthetic_seed::builders::update_row_by_id(
                ctx,
                "joinRequests",
                &join_id,
                |row| {
                    row.put("screeningId", screening.id.clone());
                    row.put("lastScreenedAt", screening.requested_at);
                },
            );
        }
    }
    let owners: Vec<(String, String, NaiveDateTime)> = ctx
        .dataset
        .beneficial_owners
        .iter()
        .filter_map(|owner| {
            let status = owner.text("screeningStatus")?;
            if status == "NOT_SCREENED" {
                return None;
            }
            Some((
                owner.id()?.to_string(),
                status.to_string(),
                owner.time("createdAt")?,
            ))
        })
        .collect();
    for (owner_id, status, created_at) in owners {
        let requested_at = add_minutes(created_at, ctx.rng.int(5, 90));
        add_screening(
            ctx,
            "BENEFICIAL_OWNER",
            &owner_id,
            "ONBOARDING",
            &status,
            requested_at,
        )?;
    }
    let operating: Vec<(String, NaiveDateTime)> = ctx
        .dataset
        .merchants
        .iter()
        .filter_map(|merchant| Some((merchant.id()?.to_string(), merchant.time("activatedAt")?)))
        .collect();
    while ctx.dataset.aml_screenings.len() < ctx.config.volumes.aml_screenings
        && !operating.is_empty()
    {
        let (merchant_id, activated_at) = operating[pick_index(ctx, operating.len())].clone();
        let at = between(ctx, add_days(activated_at, 30), end);
        let trigger = ctx.rng.weighted(&SCREENING_TRIGGER).unwrap_or("PERIODIC");
        let result = ctx.rng.weighted(&SCREENING_RESULT).unwrap_or("CLEAR");
        add_screening(ctx, "MERCHANT", &merchant_id, trigger, result, at)?;
        if ctx.dataset.aml_screenings.len() > ctx.config.volumes.aml_screenings.saturating_mul(3) {
            break;
        }
    }

    // ------------------------------------------------- screening AML cases
    let case_budget = ctx
        .config
        .volumes
        .aml_cases
        .saturating_sub(ctx.dataset.aml_cases.len());
    let flagged: Vec<ScreeningFacts> = ctx
        .dataset
        .aml_screenings
        .iter()
        .filter(|screening| {
            matches!(
                screening.text("result"),
                Some("POTENTIAL_MATCH") | Some("CONFIRMED_MATCH")
            )
        })
        .filter_map(|screening| {
            Some(ScreeningFacts {
                id: screening.id()?.to_string(),
                subject_type: screening.text_or("subjectType", "").to_string(),
                subject_id: screening.text_or("subjectId", "").to_string(),
                result: screening.text_or("result", "").to_string(),
                highest_score: screening.amount("highestScore"),
                requested_at: screening.time("requestedAt")?,
            })
        })
        .collect();
    let mut screening_cases = 0_usize;
    for screening in flagged {
        if screening_cases >= case_budget {
            break;
        }
        if !ctx.rng.chance(60.0) {
            continue;
        }
        let status = ctx.rng.weighted(&SCREENING_CASE_STATUS).unwrap_or("OPEN");
        let case_delay = ctx.rng.int(10, 600);
        let created_at = clamp(ctx, add_minutes(screening.requested_at, case_delay));
        let severity = if screening.result == "CONFIRMED_MATCH" {
            ctx.rng
                .weighted(&[("HIGH", 55.0), ("CRITICAL", 45.0)])
                .unwrap_or("HIGH")
        } else {
            ctx.rng
                .weighted(&[("LOW", 25.0), ("MEDIUM", 45.0), ("HIGH", 30.0)])
                .unwrap_or("MEDIUM")
        };
        let updated_at = if matches!(status, "RELEASED" | "REJECTED_VOID") {
            let days = ctx.rng.int(1, 5);
            clamp(ctx, add_days(created_at, days))
        } else {
            created_at
        };
        let reviewer = if status == "OPEN" && ctx.rng.chance(40.0) {
            None
        } else {
            pick_staff(ctx, &compliance_pool)
        };
        let trigger = format!(
            "SCREENING_{}:{}",
            screening.result,
            ctx.rng
                .pick(&["SANCTIONS", "PEP", "ADVERSE_MEDIA"])
                .copied()
                .unwrap_or("SANCTIONS")
        );
        let severity_inputs = serde_json::json!([{
            "screening": screening.id.clone(),
            "score": screening.highest_score.map(money).unwrap_or_else(|| "0.0000".to_string()),
        }]);
        let notes = if status == "PENDING_CHECKER" {
            Some("Proposed release; awaiting MLRO.".to_string())
        } else {
            None
        };
        let case_id = ctx.next_id("aml-case")?;
        crate::push_row!(
            ctx.dataset.aml_cases,
            Row::new()
                .set("id", case_id)
                .set("createdAt", created_at)
                .set("updatedAt", updated_at)
                .set("subjectType", screening.subject_type.clone())
                .set("subjectId", screening.subject_id.clone())
                .set("triggerReason", trigger)
                .set("severity", severity.to_string())
                .set("severityInputsJson", severity_inputs)
                .set("screeningId", screening.id.clone())
                .set("ruleId", Field::Null)
                .set("ruleVersion", Field::Null)
                .set("holdJournalEntryId", Field::Null)
                .set("status", status.to_string())
                .set(
                    "slaDueAt",
                    add_minutes(created_at, sla_hours(severity) * 60)
                )
                .set(
                    "assignedReviewerId",
                    reviewer
                        .map(|user| Field::from(user.id))
                        .unwrap_or(Field::Null)
                )
                .set("regulatoryReportId", Field::Null)
                .set("confidential", true)
                .set(
                    "reviewerNotes",
                    notes.map(Field::from).unwrap_or(Field::Null)
                ),
        );
        screening_cases += 1;
    }

    // -------------------------------------------------- AML case approvals
    let aml_cases: Vec<Row> = ctx.dataset.aml_cases.clone();
    for aml_case in aml_cases {
        let Some(case_id) = aml_case.id().map(str::to_string) else {
            continue;
        };
        let status = aml_case.text_or("status", "").to_string();
        if !matches!(
            status.as_str(),
            "PENDING_CHECKER" | "RELEASED" | "REJECTED_VOID" | "ESCALATED_STR" | "FROZEN"
        ) {
            continue;
        }
        let maker = maker_in_roles(ctx, &staff, &["COMPLIANCE", "OPERATOR"])?;
        let Some(created_at) = aml_case.time("createdAt") else {
            continue;
        };
        let proposed_at = add_minutes(created_at, ctx.rng.int(30, 24 * 60));
        let action = match status.as_str() {
            "RELEASED" => "RELEASE",
            "REJECTED_VOID" => "REJECT",
            "ESCALATED_STR" => "ESCALATE",
            "FROZEN" => "HOLD",
            _ => "RELEASE",
        };
        let decided = matches!(
            status.as_str(),
            "RELEASED" | "REJECTED_VOID" | "ESCALATED_STR" | "FROZEN"
        );
        let checker = checker_for(ctx, &staff, &maker.id, &["MLRO", "COMPLIANCE"]);
        let decided_at = if decided {
            aml_case.time("updatedAt")
        } else {
            None
        };
        let facts = push_approval(
            ctx,
            ApprovalInput {
                subject_type: "AML_CASE",
                subject_id: &case_id,
                payload: serde_json::json!({
                    "action": action,
                    "notes": "Reviewed against the screening and rule evidence."
                }),
                maker: &maker,
                checker: checker.as_ref(),
                state: if decided {
                    "EXECUTED"
                } else {
                    "PENDING_REVIEW"
                },
                created_at: proposed_at,
                decided_at,
                mode: "STANDARD",
                base_version: None,
            },
        )?;
        if decided {
            let actor = checker.clone().unwrap_or_else(|| maker.clone());
            push_audit(
                ctx,
                &actor,
                "AML_CASE_RESOLVED",
                "AML_CASE",
                &case_id,
                facts.updated_at,
                serde_json::json!({"status": "PENDING_CHECKER"}),
                serde_json::json!({"status": status, "action": action}),
                Some(&facts.id),
            )?;
        }
        // Suspicious-activity report for escalated cases.
        if status == "ESCALATED_STR" {
            let report_id = ctx.next_id("report")?;
            let payload = serde_json::json!({
                "caseId": case_id,
                "subjectType": aml_case.text_or("subjectType", ""),
                "subjectId": aml_case.text_or("subjectId", ""),
                "narrative": "Escalated suspicious activity."
            });
            let plaintext = payload.to_string();
            let report_status = ctx.rng.weighted(&REPORT_STATUS).unwrap_or("DRAFT");
            let report_at = clamp(ctx, add_days(facts.updated_at, 1));
            let submitted = matches!(
                report_status,
                "SUBMITTED" | "ACKNOWLEDGED" | "REJECTED_BY_AUTHORITY"
            );
            let needs_approval = report_status != "DRAFT";
            let report_maker = {
                let operators: Vec<StaffRow> = by_role(&staff, &["OPERATOR"])
                    .into_iter()
                    .filter(|user| user.is_maker)
                    .collect();
                pick_staff(ctx, &operators)
                    .map(Ok)
                    .unwrap_or_else(|| preferred_maker(ctx, &staff))?
            };
            let report_approval = if needs_approval {
                let checker = checker_for(ctx, &staff, &report_maker.id, &["MLRO"]);
                let decided_at = add_minutes(report_at, ctx.rng.int(60, 24 * 60));
                Some(push_approval(
                    ctx,
                    ApprovalInput {
                        subject_type: "REGULATORY_REPORT",
                        subject_id: &report_id,
                        payload: serde_json::json!({"reportType": "SUSPICIOUS_ACTIVITY"}),
                        maker: &report_maker,
                        checker: checker.as_ref(),
                        state: if report_status == "PENDING_CHECKER" {
                            "PENDING_REVIEW"
                        } else {
                            "EXECUTED"
                        },
                        created_at: report_at,
                        decided_at: Some(decided_at),
                        mode: "STANDARD",
                        base_version: None,
                    },
                )?)
            } else {
                None
            };
            let updated_at = report_approval
                .as_ref()
                .map(|facts| facts.updated_at)
                .unwrap_or(report_at);
            let submission_ref = if submitted {
                Some(format!(
                    "CBL-STR-{}-{}",
                    ctx.config.namespace.to_ascii_uppercase(),
                    ctx.rng.int(10_000, 99_999)
                ))
            } else {
                None
            };
            let submitted_at = if submitted {
                let delay = ctx.rng.int(30, 240);
                Some(clamp(ctx, add_minutes(updated_at, delay)))
            } else {
                None
            };
            let payload_sha256 = pg_crypto::sha256_hex(plaintext.as_bytes());
            let report_row = Row::new()
                .set("id", report_id.clone())
                .set("createdAt", report_at)
                .set("updatedAt", updated_at)
                .set("reportType", "SUSPICIOUS_ACTIVITY")
                .set("authority", "CBL")
                .set(
                    "subjectType",
                    aml_case.text_or("subjectType", "").to_string(),
                )
                .set("subjectId", aml_case.text_or("subjectId", "").to_string())
                .set("amlCaseId", case_id.clone())
                .set("periodStart", add_days(created_at, -30))
                .set("periodEnd", created_at)
                .set("status", report_status.to_string())
                .set("payloadCiphertext", "")
                .set("payloadSha256", payload_sha256)
                .set(
                    "submissionRef",
                    submission_ref.map(Field::from).unwrap_or(Field::Null),
                )
                .set(
                    "submittedAt",
                    submitted_at.map(Field::from).unwrap_or(Field::Null),
                )
                .set("confidential", true)
                .set(
                    "approvalRequestId",
                    report_approval
                        .as_ref()
                        .map(|facts| Field::from(facts.id.clone()))
                        .unwrap_or(Field::Null),
                );
            crate::push_row!(ctx.dataset.regulatory_reports, report_row);
            ctx.meta
                .pending_secrets
                .push(crate::synthetic_seed::context::PendingSecret {
                    collection: "regulatoryReports",
                    row_id: report_id.clone(),
                    field: "payloadCiphertext",
                    // `JSON.stringify(plaintext)` in the TypeScript source: a JSON-encoded string.
                    plaintext: serde_json::to_string(&plaintext)
                        .unwrap_or_else(|_| plaintext.clone()),
                    key_id: "reporting-payload".to_string(),
                    mode: crate::synthetic_seed::context::PendingSecretMode::Context,
                });
            crate::synthetic_seed::builders::update_row_by_id(ctx, "amlCases", &case_id, |row| {
                row.put("regulatoryReportId", report_id.clone());
            });
        }
    }

    // ---------------------------------------------------- join request approvals
    let merchants: Vec<Row> = ctx.dataset.merchants.clone();
    for merchant in merchants {
        let Some(merchant_id) = merchant.id().map(str::to_string) else {
            continue;
        };
        let Some(info) = ctx.meta.merchants.get(&merchant_id).cloned() else {
            continue;
        };
        let Some(join_info) = info.join.clone() else {
            continue;
        };
        let Some(join) = join_by_merchant.get(&merchant_id).cloned() else {
            continue;
        };
        let reviewer = join_info
            .reviewer_id
            .as_deref()
            .and_then(|id| staff.iter().find(|user| user.id == id).cloned());
        let Some(reviewer) = reviewer.filter(|user| user.is_maker) else {
            continue;
        };
        let join_id = join_info.request_id.clone();
        let join_status = join_info.status.clone();
        if join_status == "PENDING_CHECKER" {
            let created_at = join_info
                .proposed_at
                .or_else(|| join.time("submittedAt").map(|at| add_minutes(at, 600)))
                .unwrap_or(end);
            let facts = push_approval(
                ctx,
                ApprovalInput {
                    subject_type: "JOIN_REQUEST",
                    subject_id: &join_id,
                    payload: serde_json::json!({
                        "decision": "APPROVED",
                        "proposedRiskTier": join.text_or("proposedRiskTier", "")
                    }),
                    maker: &reviewer,
                    checker: None,
                    state: "PENDING_REVIEW",
                    created_at,
                    decided_at: None,
                    mode: "STANDARD",
                    base_version: None,
                },
            )?;
            crate::synthetic_seed::builders::update_row_by_id(
                ctx,
                "joinRequests",
                &join_id,
                |row| {
                    row.put("approvalRequestId", facts.id.clone());
                },
            );
        } else if matches!(join_status.as_str(), "APPROVED" | "REJECTED")
            && join_info.four_eyes
            && join_info.proposed_at.is_some()
            && join_info.decided_at.is_some()
        {
            let checker = checker_for(ctx, &staff, &reviewer.id, &[]);
            let facts = push_approval(
                ctx,
                ApprovalInput {
                    subject_type: "JOIN_REQUEST",
                    subject_id: &join_id,
                    payload: serde_json::json!({
                        "decision": if join_status == "APPROVED" { "APPROVED" } else { "REJECTED" },
                        "reasonCode": join.text("decisionReasonCode"),
                        "proposedRiskTier": join.text_or("proposedRiskTier", "")
                    }),
                    maker: &reviewer,
                    checker: checker.as_ref(),
                    state: if join_status == "APPROVED" {
                        "EXECUTED"
                    } else {
                        "REJECTED"
                    },
                    created_at: join_info.proposed_at.unwrap_or(end),
                    decided_at: join_info.decided_at,
                    mode: "STANDARD",
                    base_version: None,
                },
            )?;
            crate::synthetic_seed::builders::update_row_by_id(
                ctx,
                "joinRequests",
                &join_id,
                |row| {
                    row.put("approvalRequestId", facts.id.clone());
                },
            );
            let actor = checker.clone().unwrap_or_else(|| reviewer.clone());
            push_audit(
                ctx,
                &actor,
                if join_status == "APPROVED" {
                    "JOIN_REQUEST_APPROVED"
                } else {
                    "JOIN_REQUEST_REJECTED"
                },
                "JOIN_REQUEST",
                &join_id,
                join_info.decided_at.unwrap_or(end),
                serde_json::json!({"status": "PENDING_CHECKER"}),
                serde_json::json!({"status": join_status}),
                Some(&facts.id),
            )?;
        } else if matches!(join_status.as_str(), "APPROVED" | "REJECTED") {
            if let Some(decided_at) = join_info.decided_at {
                push_audit(
                    ctx,
                    &reviewer,
                    if join_status == "APPROVED" {
                        "JOIN_REQUEST_APPROVED"
                    } else {
                        "JOIN_REQUEST_REJECTED"
                    },
                    "JOIN_REQUEST",
                    &join_id,
                    decided_at,
                    serde_json::json!({"status": "IN_REVIEW"}),
                    serde_json::json!({"status": join_status}),
                    None,
                )?;
            }
        }
        // Suspensions and closures were decided by a checker.
        if merchant.text("status") == Some("SUSPENDED") {
            if let Some(suspended_at) = merchant.time("suspendedAt") {
                let maker = preferred_maker(ctx, &staff)?;
                let checker = checker_for(ctx, &staff, &maker.id, &[]);
                let proposed_at = add_minutes(suspended_at, -ctx.rng.int(30, 600));
                let facts = push_approval(
                    ctx,
                    ApprovalInput {
                        subject_type: "MERCHANT",
                        subject_id: &merchant_id,
                        payload: serde_json::json!({
                            "kind": "SUSPEND",
                            "reasonCode": merchant.text("suspensionReasonCode"),
                            "baseVersion": 1
                        }),
                        maker: &maker,
                        checker: checker.as_ref(),
                        state: "EXECUTED",
                        created_at: proposed_at,
                        decided_at: Some(suspended_at),
                        mode: "STANDARD",
                        base_version: Some(1),
                    },
                )?;
                let actor = checker.clone().unwrap_or_else(|| maker.clone());
                push_audit(
                    ctx,
                    &actor,
                    "MERCHANT_SUSPENDED",
                    "MERCHANT",
                    &merchant_id,
                    suspended_at,
                    serde_json::json!({"status": "ACTIVE"}),
                    serde_json::json!({
                        "status": "SUSPENDED",
                        "reason": merchant.text("suspensionReasonCode")
                    }),
                    Some(&facts.id),
                )?;
            }
        }
    }
    // Two live emergency suspensions waiting for ratification.
    let emergency: Vec<String> = ctx
        .dataset
        .merchants
        .iter()
        .filter(|merchant| merchant.text("status") == Some("ACTIVE"))
        .filter_map(|merchant| merchant.id().map(str::to_string))
        .take(2)
        .collect();
    for merchant_id in emergency {
        let maker = preferred_maker(ctx, &staff)?;
        let proposed_at = add_minutes(end, -ctx.rng.int(60, 12 * 60));
        push_approval(
            ctx,
            ApprovalInput {
                subject_type: "MERCHANT",
                subject_id: &merchant_id,
                payload: serde_json::json!({
                    "kind": "SUSPEND_EMERGENCY",
                    "reasonCode": "FRAUD",
                    "baseVersion": 1
                }),
                maker: &maker,
                checker: None,
                state: "PENDING_REVIEW",
                created_at: proposed_at,
                decided_at: None,
                mode: "EMERGENCY_RATIFICATION",
                base_version: Some(1),
            },
        )?;
    }

    // ------------------------------------------------------ adjustment approvals
    let adjustments: Vec<Row> = ctx.dataset.adjustments.clone();
    for adjustment in adjustments {
        let Some(adjustment_id) = adjustment.id().map(str::to_string) else {
            continue;
        };
        let state = adjustment.text_or("state", "").to_string();
        if state == "DRAFT" {
            continue;
        }
        let maker = if adjustment.bool("draftedBySystem").unwrap_or(false) {
            match system_user.clone() {
                Some(user) => user,
                None => maker_in_roles(ctx, &staff, &ACTION_ROLES)?,
            }
        } else {
            maker_in_roles(ctx, &staff, &ACTION_ROLES)?
        };
        let adjustment_type = adjustment.text_or("type", "");
        let needs_finance = matches!(
            adjustment_type,
            "CHARGEBACK" | "CASHOUT_SUBTRACTION" | "REFUND"
        );
        let checker = checker_for(
            ctx,
            &staff,
            &maker.id,
            if needs_finance {
                &["FINANCE"]
            } else {
                &["SECURITY_ADMIN", "FINANCE"]
            },
        );
        let approval_state = match state.as_str() {
            "EXECUTING" => "APPROVED",
            "PENDING_REVIEW" => "PENDING_REVIEW",
            other => other,
        };
        if !matches!(
            approval_state,
            "APPROVED" | "PENDING_REVIEW" | "EXECUTED" | "REJECTED"
        ) {
            continue;
        }
        let facts = push_approval(
            ctx,
            ApprovalInput {
                subject_type: "ADJUSTMENT",
                subject_id: &adjustment_id,
                payload: serde_json::json!({
                    "type": adjustment_type,
                    "outcome": "PENDING",
                    "amount": adjustment.money("amount").unwrap_or_else(|| "0.0000".to_string())
                }),
                maker: &maker,
                checker: checker.as_ref(),
                state: approval_state,
                created_at: adjustment.time("createdAt").unwrap_or(end),
                decided_at: some_if(
                    adjustment.time("updatedAt"),
                    approval_state != "PENDING_REVIEW",
                ),
                mode: "STANDARD",
                base_version: None,
            },
        )?;
        if state == "EXECUTED" {
            if let Some(checker) = checker {
                push_audit(
                    ctx,
                    &checker,
                    "ADJUSTMENT_EXECUTED",
                    "ADJUSTMENT",
                    &adjustment_id,
                    adjustment.time("updatedAt").unwrap_or(end),
                    serde_json::json!({"state": "APPROVED", "type": adjustment_type}),
                    serde_json::json!({
                        "state": "EXECUTED",
                        "type": adjustment_type,
                        "journalEntryId": adjustment.text("journalEntryId"),
                        "amount": adjustment.money("amount")
                    }),
                    Some(&facts.id),
                )?;
            }
        }
    }
    let dispute_actor = system_user.clone().or_else(|| staff.first().cloned());
    if let Some(actor) = dispute_actor {
        let disputes: Vec<Row> = ctx.dataset.disputes.clone();
        for dispute in disputes {
            let Some(dispute_id) = dispute.id().map(str::to_string) else {
                continue;
            };
            push_audit(
                ctx,
                &actor,
                "DISPUTE_OPENED",
                "DISPUTE",
                &dispute_id,
                dispute.time("openedAt").unwrap_or(end),
                serde_json::json!({}),
                serde_json::json!({
                    "status": "OPENED",
                    "amount": dispute.money("amount"),
                    "externalDisputeRef": dispute.text("externalDisputeRef")
                }),
                None,
            )?;
        }
    }

    // ------------------------------------------- gateway version approvals
    let versions: Vec<Row> = ctx.dataset.gateway_versions.clone();
    let pending = ctx.meta.pending_version_ids.clone();
    for version_id in pending {
        let Some(version) = versions
            .iter()
            .find(|row| row.id() == Some(version_id.as_str()))
        else {
            continue;
        };
        let maker = version
            .text("createdById")
            .and_then(|id| staff.iter().find(|user| user.id == id).cloned())
            .map(Ok)
            .unwrap_or_else(|| preferred_maker(ctx, &staff))?;
        let created = version
            .time("createdAt")
            .map(|at| add_minutes(at, 90))
            .unwrap_or(end);
        let facts = push_approval(
            ctx,
            ApprovalInput {
                subject_type: "GATEWAY_VERSION",
                subject_id: &version_id,
                payload: serde_json::json!({"action": "ACTIVATE"}),
                maker: &maker,
                checker: None,
                state: "PENDING_REVIEW",
                created_at: created,
                decided_at: None,
                mode: "STANDARD",
                base_version: None,
            },
        )?;
        crate::synthetic_seed::builders::update_row_by_id(
            ctx,
            "gatewayVersions",
            &version_id,
            |row| {
                row.put("approvalRequestId", facts.id.clone());
            },
        );
    }
    let rolled_back = ctx.meta.rolled_back_version_ids.clone();
    for version_id in rolled_back {
        let Some(version) = versions
            .iter()
            .find(|row| row.id() == Some(version_id.as_str()))
        else {
            continue;
        };
        let Some(created_at) = version.time("createdAt") else {
            continue;
        };
        let maker = version
            .text("createdById")
            .and_then(|id| staff.iter().find(|user| user.id == id).cloned())
            .map(Ok)
            .unwrap_or_else(|| preferred_maker(ctx, &staff))?;
        let checker = checker_for(ctx, &staff, &maker.id, &["SECURITY_ADMIN"]);
        let facts = push_approval(
            ctx,
            ApprovalInput {
                subject_type: "GATEWAY_VERSION",
                subject_id: &version_id,
                payload: serde_json::json!({"action": "ACTIVATE"}),
                maker: &maker,
                checker: checker.as_ref(),
                state: "EXECUTED",
                created_at: add_minutes(created_at, 90),
                decided_at: Some(add_days(created_at, 1)),
                mode: "STANDARD",
                base_version: None,
            },
        )?;
        crate::synthetic_seed::builders::update_row_by_id(
            ctx,
            "gatewayVersions",
            &version_id,
            |row| {
                row.put("approvalRequestId", facts.id.clone());
            },
        );
        let actor = checker.clone().unwrap_or_else(|| maker.clone());
        push_audit(
            ctx,
            &actor,
            "GATEWAY_VERSION_PROMOTED",
            "GATEWAY_VERSION",
            &version_id,
            facts.updated_at,
            serde_json::json!({"state": "PENDING_APPROVAL"}),
            serde_json::json!({"state": "LIVE"}),
            Some(&facts.id),
        )?;
    }
    // Negotiated commission profiles went through a checker.
    let profiles: Vec<Row> = ctx.dataset.commission_profiles.clone();
    for profile in profiles {
        if profile.text("merchantId").is_none() || !ctx.rng.chance(20.0) {
            continue;
        }
        let Some(profile_id) = profile.id().map(str::to_string) else {
            continue;
        };
        let maker = maker_in_roles(ctx, &staff, &ACTION_ROLES)?;
        let checker = checker_for(ctx, &staff, &maker.id, &["FINANCE"]);
        let created_at = profile
            .time("createdAt")
            .map(|at| add_minutes(at, -600))
            .unwrap_or(end);
        let facts = push_approval(
            ctx,
            ApprovalInput {
                subject_type: "COMMISSION_PROFILE",
                subject_id: &profile_id,
                payload: serde_json::json!({"effectiveFrom": profile.time("effectiveFrom").map(crate::synthetic_seed::registry::format_iso)}),
                maker: &maker,
                checker: checker.as_ref(),
                state: "EXECUTED",
                created_at,
                decided_at: profile.time("createdAt"),
                mode: "STANDARD",
                base_version: None,
            },
        )?;
        crate::synthetic_seed::builders::update_row_by_id(
            ctx,
            "commissionProfiles",
            &profile_id,
            |row| {
                row.put("approvalRequestId", facts.id.clone());
            },
        );
    }

    // ----------------------------------------------------------- notifications
    let templates = ctx.refs.notification_templates.clone();
    let has_template = |code: &str, channel: &str, lang: &str| -> bool {
        templates.is_empty()
            || templates
                .iter()
                .any(|entry| entry.code == code && entry.channel == channel && entry.lang == lang)
    };
    let dispute_notifications: Vec<(String, String, NaiveDateTime, String, String)> = ctx
        .dataset
        .disputes
        .iter()
        .filter_map(|dispute| {
            let attempt_id = dispute.text("attemptId")?;
            let attempt = ctx
                .dataset
                .payment_attempts
                .iter()
                .find(|attempt| attempt.id() == Some(attempt_id))?;
            let merchant_id = attempt.text("merchantId")?.to_string();
            Some((
                dispute.id()?.to_string(),
                merchant_id,
                dispute.time("openedAt")?,
                attempt.text_or("reference", "").to_string(),
                dispute
                    .money("amount")
                    .unwrap_or_else(|| "0.0000".to_string()),
            ))
        })
        .collect();
    for (entity_id, merchant_id, at, reference, amount) in dispute_notifications {
        notify(
            ctx,
            &templates,
            &has_template,
            "DISPUTE_OPENED",
            &entity_id,
            Some(&merchant_id),
            None,
            at,
            serde_json::json!({"reference": reference, "amount": amount}),
        )?;
    }
    let cashouts: Vec<(String, String, NaiveDateTime, String)> = ctx
        .dataset
        .cashout_requests
        .iter()
        .filter_map(|cashout| {
            Some((
                cashout.id()?.to_string(),
                cashout.text("merchantId")?.to_string(),
                cashout.time("createdAt")?,
                cashout
                    .money("amount")
                    .unwrap_or_else(|| "0.0000".to_string()),
            ))
        })
        .collect();
    for (entity_id, merchant_id, at, amount) in cashouts {
        notify(
            ctx,
            &templates,
            &has_template,
            "CASHOUT_REQUESTED",
            &entity_id,
            Some(&merchant_id),
            None,
            at,
            serde_json::json!({"amount": amount}),
        )?;
    }
    let attempt_sample: Vec<(String, String, String, NaiveDateTime, String, String)> = {
        let total = ctx.dataset.payment_attempts.len().max(1);
        let rate = (600.0 / total as f64).min(1.0);
        let mut sample = Vec::new();
        for attempt in &ctx.dataset.payment_attempts {
            if ctx.rng.next() >= rate {
                continue;
            }
            let status = attempt.text_or("status", "");
            if !matches!(status, "SUCCEEDED" | "FAILED") {
                continue;
            }
            let (Some(id), Some(merchant_id), Some(at)) = (
                attempt.id(),
                attempt.text("merchantId"),
                attempt.time("terminalAt"),
            ) else {
                continue;
            };
            sample.push((
                id.to_string(),
                merchant_id.to_string(),
                status.to_string(),
                at,
                attempt.text_or("reference", "").to_string(),
                attempt
                    .money("totalChargedAmount")
                    .unwrap_or_else(|| "0.0000".to_string()),
            ));
        }
        sample
    };
    for (attempt_id, merchant_id, status, at, reference, amount) in attempt_sample {
        notify(
            ctx,
            &templates,
            &has_template,
            if status == "SUCCEEDED" {
                "PAYMENT_SUCCEEDED"
            } else {
                "PAYMENT_FAILED"
            },
            &attempt_id,
            Some(&merchant_id),
            None,
            at,
            serde_json::json!({"reference": reference, "amount": amount}),
        )?;
    }
    let pending_approvals: Vec<Row> = ctx
        .dataset
        .approval_requests
        .iter()
        .filter(|approval| approval.text("state") == Some("PENDING_REVIEW"))
        .cloned()
        .collect();
    for approval in pending_approvals {
        let Some(approval_id) = approval.id().map(str::to_string) else {
            continue;
        };
        let maker_id = approval.text_or("makerUserId", "").to_string();
        let checker = checker_for(ctx, &staff, &maker_id, &[]);
        if let Some(checker) = checker {
            notify(
                ctx,
                &templates,
                &has_template,
                "APPROVAL_REQUIRED",
                &approval_id,
                None,
                Some(&checker.id),
                approval.time("createdAt").unwrap_or(end),
                serde_json::json!({"subjectType": approval.text_or("subjectType", "")}),
            )?;
        }
    }

    // -------------------------------------------------------- detail change logs
    for (merchant_id, _) in merchant_ids {
        let Some(info) = ctx.meta.merchants.get(&merchant_id).cloned() else {
            continue;
        };
        let Some(actor_id) = info.admin_user_id else {
            continue;
        };
        let Some(activated_at) = info.activated_at else {
            continue;
        };
        if !ctx.rng.chance(12.0) {
            continue;
        }
        let Some(merchant) = ctx
            .dataset
            .merchants
            .iter()
            .find(|row| row.id() == Some(merchant_id.as_str()))
            .cloned()
        else {
            continue;
        };
        let at = between(ctx, add_days(activated_at, 10), end);
        let old_phone = format!("09{}{:07}", ctx.rng.int(1, 5), ctx.rng.int(0, 9_999_999));
        let request_id = sha256_like(ctx, &format!("detail:{merchant_id}"))
            .get(0..16)
            .unwrap_or("0000000000000000")
            .to_string();
        let client_ip = format!("203.0.113.{}", ctx.rng.int(1, 250));
        let id = ctx.next_id("detail-change")?;
        crate::push_row!(
            ctx.dataset.detail_change_logs,
            Row::new()
                .set("id", id)
                .set("createdAt", at)
                .set("updatedAt", at)
                .set("actorId", actor_id)
                .set("merchantId", merchant_id.clone())
                .set("entityType", "Merchant")
                .set("entityId", merchant_id)
                .set("fieldName", "contact_phone")
                .set("oldValue", old_phone)
                .set("newValue", merchant.text_or("contactPhone", "").to_string())
                .set("approvalRequestId", Field::Null)
                .set("source", "PORTAL")
                .set("requestId", request_id)
                .set("clientIp", client_ip),
        );
    }
    Ok(())
}

fn some_if(value: Option<NaiveDateTime>, condition: bool) -> Option<NaiveDateTime> {
    if condition {
        value
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn notify(
    ctx: &mut SeederContext,
    templates: &[crate::synthetic_seed::context::NotificationTemplateRef],
    has_template: &impl Fn(&str, &str, &str) -> bool,
    code: &str,
    entity_id: &str,
    merchant_id: Option<&str>,
    user_id: Option<&str>,
    at: NaiveDateTime,
    payload: serde_json::Value,
) -> Result<(), SyntheticSeedError> {
    let channel = templates
        .iter()
        .filter(|entry| entry.code == code)
        .map(|entry| entry.channel.clone())
        .next()
        .unwrap_or_else(|| "EMAIL".to_string());
    let lang = if ctx.rng.chance(70.0) { "AR" } else { "EN" };
    if !has_template(code, &channel, lang) {
        return Ok(());
    }
    let merchant = merchant_id.and_then(|id| {
        ctx.dataset
            .merchants
            .iter()
            .find(|row| row.id() == Some(id))
    });
    let address = if channel == "EMAIL" {
        merchant
            .and_then(|row| row.text("contactEmail"))
            .unwrap_or("ops@example.ly")
            .to_string()
    } else {
        merchant
            .and_then(|row| row.text("contactPhone"))
            .unwrap_or("0911234567")
            .to_string()
    };
    let when = clamp(ctx, at);
    let age_hours = (ctx.timeline.end - when).num_minutes() as f64 / 60.0;
    let status = if age_hours < 0.1 {
        "QUEUED"
    } else if age_hours < 1.0 {
        "SENT"
    } else {
        ctx.rng
            .weighted(&NOTIFICATION_STATUS)
            .unwrap_or("DELIVERED")
    };
    let address_masked = if channel == "EMAIL" {
        let domain = address.split('@').nth(1).unwrap_or("example.ly");
        format!(
            "{}***@{domain}",
            address.chars().take(2).collect::<String>()
        )
    } else {
        let tail: String = address
            .chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        format!("*******{tail}")
    };
    let event_id = format!("{code}:{entity_id}:{channel}");
    let provider_message_id = if matches!(status, "QUEUED" | "SUPPRESSED") {
        None
    } else {
        Some(format!(
            "msg-{}",
            sha256_like(ctx, &format!("{code}:{entity_id}"))
                .get(0..12)
                .unwrap_or("000000000000")
        ))
    };
    let attempts = match status {
        "QUEUED" => 0,
        "FAILED" => 3,
        _ => 1,
    };
    let next_attempt_at = if status == "QUEUED" {
        Some(add_minutes(when, 1))
    } else {
        None
    };
    let notification_id = ctx.next_id("notification")?;
    crate::push_row!(
        ctx.dataset.notifications,
        Row::new()
            .set("id", notification_id.clone())
            .set("createdAt", when)
            .set(
                "updatedAt",
                if status == "QUEUED" {
                    when
                } else {
                    add_minutes(when, 1)
                }
            )
            .set("eventId", event_id)
            .set(
                "recipientUserId",
                user_id.map(Field::from).unwrap_or(Field::Null)
            )
            .set(
                "recipientMerchantId",
                merchant_id.map(Field::from).unwrap_or(Field::Null)
            )
            .set("addressMasked", address_masked)
            .set("addressCiphertext", "")
            .set("templateCode", code.to_string())
            .set("channel", channel)
            .set("lang", lang.to_string())
            .set("payloadJson", payload)
            .set("status", status.to_string())
            .set(
                "providerMessageId",
                provider_message_id.map(Field::from).unwrap_or(Field::Null)
            )
            .set("attempts", attempts)
            .set(
                "nextAttemptAt",
                next_attempt_at.map(Field::from).unwrap_or(Field::Null)
            ),
    );
    ctx.meta
        .pending_secrets
        .push(crate::synthetic_seed::context::PendingSecret {
            collection: "notifications",
            row_id: notification_id,
            field: "addressCiphertext",
            plaintext: address,
            key_id: "notification-address".to_string(),
            mode: crate::synthetic_seed::context::PendingSecretMode::Secret,
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::config::{SyntheticProfile, PROFILES};
    use crate::synthetic_seed::context::{
        MerchantInfo, MerchantJoinInfo, MerchantWallet, SeedReferences,
    };
    use crate::synthetic_seed::timeline::date_at;

    fn instant(day: u32, hour: u32) -> NaiveDateTime {
        date_at(
            chrono::NaiveDate::from_ymd_opt(2026, 6, day).expect("date"),
            hour,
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
        volumes.aml_screenings = 1;
        volumes.aml_cases = 1;
        volumes.operator_cases = 1;
        volumes.disputes = 0;
        volumes.adjustments = 0;
        volumes.cashouts = 0;
        SeederContext::build(
            crate::synthetic_seed::config::SyntheticSeedConfig {
                profile: SyntheticProfile::Compact,
                seed_key: "g08".to_string(),
                namespace: "synthv1".to_string(),
                volumes,
                now,
            },
            SeedReferences::default(),
        )
    }

    fn push_user(
        ctx: &mut SeederContext,
        role: &str,
        maker: bool,
        checker: bool,
        email: &str,
    ) -> String {
        let id = ctx.next_id("user").expect("user id");
        crate::push_row!(
            ctx.dataset.users,
            Row::new()
                .set("id", id.clone())
                .set("createdAt", instant(1, 9))
                .set("updatedAt", instant(1, 9))
                .set("merchantId", Field::Null)
                .set("email", email.to_string())
                .set("status", "ACTIVE")
                .set("role", role.to_string())
                .set("isMaker", maker)
                .set("isChecker", checker)
        );
        id
    }

    #[test]
    fn approvals_bind_real_subjects_and_the_str_is_sealed() {
        let mut ctx = context();
        let maker = push_user(&mut ctx, "OPERATOR", true, false, "maker@test.ly");
        let checker = push_user(&mut ctx, "MLRO", false, true, "checker@test.ly");
        let _ = push_user(&mut ctx, "COMPLIANCE", false, true, "compliance@test.ly");
        ctx.meta.system_user_id = Some(maker.clone());

        let merchant_id = ctx.next_id("merchant").expect("merchant id");
        crate::push_row!(
            ctx.dataset.merchants,
            Row::new()
                .set("id", merchant_id.clone())
                .set("createdAt", instant(2, 9))
                .set("updatedAt", instant(2, 9))
                .set("activatedAt", instant(3, 9))
                .set("status", "ACTIVE")
                .set("contactEmail", "merchant@test.ly")
                .set("contactPhone", "0912345678")
        );
        let wallet_gl = ctx.next_id("gl").expect("gl id");
        let wallet_id = ctx.next_id("wallet").expect("wallet");
        ctx.meta.merchants.insert(
            merchant_id.clone(),
            MerchantInfo {
                id: merchant_id.clone(),
                status: "ACTIVE".to_string(),
                category_code: "RETAIL".to_string(),
                ticket_min: 5.0,
                ticket_max: 250.0,
                pos: false,
                created_at: instant(2, 9),
                activated_at: Some(instant(3, 9)),
                stopped_at: None,
                suspension_reason: None,
                admin_user_id: Some(maker.clone()),
                wallets: vec![MerchantWallet {
                    id: wallet_id,
                    gl_account_id: wallet_gl,
                    created_at: instant(3, 9),
                    status: "ACTIVE".to_string(),
                }],
                application_ids: vec![],
                negative_balance_ceiling: rust_decimal::Decimal::ZERO,
                join: Some(MerchantJoinInfo {
                    request_id: String::new(),
                    status: "APPROVED".to_string(),
                    reviewer_id: Some(maker.clone()),
                    proposed_at: Some(instant(4, 9)),
                    decided_at: Some(instant(5, 9)),
                    four_eyes: true,
                }),
            },
        );
        let join_id = ctx.next_id("join").expect("join id");
        if let Some(info) = ctx.meta.merchants.get_mut(&merchant_id) {
            if let Some(join) = &mut info.join {
                join.request_id = join_id.clone();
            }
        }
        crate::push_row!(
            ctx.dataset.join_requests,
            Row::new()
                .set("id", join_id.clone())
                .set("createdAt", instant(2, 9))
                .set("updatedAt", instant(5, 9))
                .set("merchantId", merchant_id.clone())
                .set("status", "APPROVED")
                .set("submittedAt", instant(2, 10))
                .set("assignedReviewerId", maker.clone())
                .set("proposedRiskTier", "STANDARD")
                .set("fourEyesRequired", true)
                .set("decision", "APPROVED")
                .set("screeningId", Field::Null)
        );
        // One escalation so the STR path runs.
        let case_id = ctx.next_id("aml-case").expect("case");
        crate::push_row!(
            ctx.dataset.aml_cases,
            Row::new()
                .set("id", case_id.clone())
                .set("createdAt", instant(6, 9))
                .set("updatedAt", instant(7, 9))
                .set("subjectType", "MERCHANT")
                .set("subjectId", merchant_id.clone())
                .set("triggerReason", "SCREENING_CONFIRMED_MATCH:SANCTIONS")
                .set("severity", "HIGH")
                .set("severityInputsJson", serde_json::json!([]))
                .set("screeningId", Field::Null)
                .set("ruleId", Field::Null)
                .set("ruleVersion", Field::Null)
                .set("holdJournalEntryId", Field::Null)
                .set("status", "ESCALATED_STR")
                .set("slaDueAt", instant(7, 12))
                .set("assignedReviewerId", Field::Null)
                .set("regulatoryReportId", Field::Null)
                .set("confidential", true)
                .set("reviewerNotes", Field::Null)
        );

        generate_aml_and_governance_queues(&mut ctx).expect("generator");

        assert_eq!(ctx.dataset.aml_screenings.len(), 1);
        for approval in &ctx.dataset.approval_requests {
            assert_ne!(approval.text("makerUserId"), approval.text("checkerUserId"));
            if matches!(approval.text("state"), Some("EXECUTED") | Some("REJECTED")) {
                assert!(approval.text("checkerUserId").is_some());
            }
        }
        assert!(ctx
            .dataset
            .approval_requests
            .iter()
            .any(|row| row.text("subjectType") == Some("AML_CASE")));
        assert!(ctx
            .dataset
            .approval_requests
            .iter()
            .any(|row| row.text("subjectType") == Some("JOIN_REQUEST")));
        let join = ctx
            .dataset
            .join_requests
            .iter()
            .find(|row| row.id() == Some(join_id.as_str()))
            .expect("join row");
        assert!(join.text("approvalRequestId").is_some());
        assert!(join.text("screeningId").is_some());

        assert_eq!(ctx.dataset.regulatory_reports.len(), 1);
        let report = &ctx.dataset.regulatory_reports[0];
        assert_eq!(report.text("reportType"), Some("SUSPICIOUS_ACTIVITY"));
        assert_eq!(report.text("payloadCiphertext"), Some(""));
        assert_eq!(report.text("payloadSha256").map(str::len), Some(64));
        assert!(ctx
            .meta
            .pending_secrets
            .iter()
            .any(|secret| secret.field == "payloadCiphertext"));
        let aml_case = ctx
            .dataset
            .aml_cases
            .iter()
            .find(|row| row.id() == Some(case_id.as_str()))
            .expect("case");
        assert!(aml_case.text("regulatoryReportId").is_some());
        assert!(!ctx.dataset.audit_logs.is_empty());
        // Maker/checker pairs are valid.
        assert_ne!(maker, checker);
    }
}
