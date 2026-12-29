//! In-memory and post-seed audits.
//!
//! Port of `core-back/prisma/syntheticSeeder/verify/postSeedAudit.ts`. It has three jobs:
//!
//! 1. [`audit_in_memory`] proves the graph before anything is written: exact ledger drift, no
//!    unbalanced entry, every SUCCEEDED attempt has a journal entry, link slot counters agree and
//!    the full invariant suite is clean;
//! 2. [`audit_operator_cases`] checks evidence, backlinks, maker-checker and timestamps of the
//!    operator-case queue;
//! 3. [`post_seed_audit`] repeats the in-memory audit, then requires the database row count of
//!    every critical collection (ledger, attempts, links, merchants, adjustments, disputes,
//!    reconciliation, cash-outs, screenings/matches, AML cases, reports, approvals, operator cases,
//!    audit log, notifications and change logs) to equal the dataset — a skipped duplicate is a
//!    failure, never a silent success — and proves the SQL ledger drift and unbalanced-entry count
//!    are zero.
//!
//! The audit can fail the run: [`crate::synthetic_seed::runner`] converts a non-`ok` report into a
//! typed error before the completed-run marker is written.

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

use crate::synthetic_seed::context::SeederContext;
use crate::synthetic_seed::dataset::Row;
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::invariants::{check_invariants, InvariantReport};
use crate::synthetic_seed::money::{money_from_string, money_to_string};

/// The operator-case audit (`OperatorCaseAudit`).
#[derive(Debug, Clone, Default)]
pub struct OperatorCaseAudit {
    pub total: u64,
    pub missing_evidence: u64,
    pub wrong_evidence_kind: u64,
    pub matched_reconciliation: u64,
    pub pending_without_approval: u64,
    pub resolved_without_notes: u64,
    pub resolved_without_executed_approval: u64,
    pub maker_checker_violations: u64,
    pub invalid_resolution_action: u64,
    pub duplicate_open_cases: u64,
    pub timestamp_violations: u64,
    pub item_backlink_violations: u64,
    pub non_matched_without_case: u64,
    pub inbound_event_violations: u64,
    pub counts_by_kind: BTreeMap<String, u64>,
    pub counts_by_state: BTreeMap<String, u64>,
    pub samples: Vec<String>,
}

impl OperatorCaseAudit {
    /// The sum of every violation counter (the TypeScript `operatorCaseViolations`).
    #[must_use]
    pub fn violations(&self) -> u64 {
        self.missing_evidence
            + self.wrong_evidence_kind
            + self.matched_reconciliation
            + self.pending_without_approval
            + self.resolved_without_notes
            + self.resolved_without_executed_approval
            + self.maker_checker_violations
            + self.invalid_resolution_action
            + self.duplicate_open_cases
            + self.timestamp_violations
            + self.item_backlink_violations
            + self.non_matched_without_case
            + self.inbound_event_violations
    }
}

/// The audit report (`AuditReport`).
#[derive(Debug, Clone, Default)]
pub struct AuditReport {
    pub ok: bool,
    pub ledger_drift: String,
    pub unbalanced_entries: u64,
    pub attempts: u64,
    pub succeeded_without_ledger: u64,
    pub slot_violations: u64,
    pub operator_case_violations: u64,
    pub operator_cases: OperatorCaseAudit,
    pub invariants: InvariantReport,
    pub database_violations: u64,
    pub counts: BTreeMap<String, u64>,
}

/// Audits the operator-case queue (`auditOperatorCases`).
#[must_use]
pub fn audit_operator_cases(ctx: &SeederContext) -> OperatorCaseAudit {
    let mut audit = OperatorCaseAudit::default();
    let attempts: BTreeMap<&str, &Row> = ctx
        .dataset
        .payment_attempts
        .iter()
        .filter_map(|row| Some((row.id()?, row)))
        .collect();
    let items: BTreeMap<&str, &Row> = ctx
        .dataset
        .reconciliation_items
        .iter()
        .filter_map(|row| Some((row.id()?, row)))
        .collect();
    let approvals: BTreeMap<&str, &Row> = ctx
        .dataset
        .approval_requests
        .iter()
        .filter_map(|row| Some((row.id()?, row)))
        .collect();
    let mut channels: BTreeSet<String> = ctx
        .refs
        .confirmation_channels
        .iter()
        .map(|channel| channel.id.clone())
        .collect();
    for channel in &ctx.dataset.confirmation_channels {
        if let Some(id) = channel.id() {
            channels.insert(id.to_string());
        }
    }
    let mut duplicate_open: BTreeMap<String, u64> = BTreeMap::new();
    let mut inbound_keys: BTreeSet<String> = BTreeSet::new();
    let note = |audit: &mut OperatorCaseAudit, message: String| {
        if audit.samples.len() < 20 {
            audit.samples.push(message);
        }
    };

    for operator_case in &ctx.dataset.operator_cases {
        let kind = operator_case.text_or("kind", "");
        let state = operator_case.text_or("state", "");
        *audit.counts_by_kind.entry(kind.to_string()).or_insert(0) += 1;
        *audit.counts_by_state.entry(state.to_string()).or_insert(0) += 1;
        let attempt = operator_case
            .text("attemptId")
            .and_then(|id| attempts.get(id).copied());
        let item = operator_case
            .text("reconciliationItemId")
            .and_then(|id| items.get(id).copied());
        let approval = operator_case
            .text("approvalRequestId")
            .and_then(|id| approvals.get(id).copied());
        if attempt.is_none() && item.is_none() {
            audit.missing_evidence += 1;
        }
        if matches!(
            kind,
            "UNKNOWN" | "CONFLICT" | "HELD" | "MANUAL_REVIEW" | "LATE_SUCCESS"
        ) && attempt.is_none()
        {
            audit.wrong_evidence_kind += 1;
            note(
                &mut audit,
                format!("{} {kind}: no attempt", operator_case.id().unwrap_or("?")),
            );
        }
        if matches!(kind, "MISMATCH" | "UNMATCHED_STATEMENT") && item.is_none() {
            audit.wrong_evidence_kind += 1;
            note(
                &mut audit,
                format!(
                    "{} {kind}: no reconciliation item",
                    operator_case.id().unwrap_or("?")
                ),
            );
        }
        if kind == "UNMATCHED_STATEMENT"
            && item.is_some_and(|item| item.text("attemptId").is_some())
        {
            audit.wrong_evidence_kind += 1;
            note(
                &mut audit,
                format!(
                    "{} {kind}: item has an attempt",
                    operator_case.id().unwrap_or("?")
                ),
            );
        }
        if kind != "UNMATCHED_STATEMENT"
            && item.is_some_and(|item| item.text("result") == Some("MATCHED"))
        {
            audit.matched_reconciliation += 1;
        }
        if let (Some(item), Some(case_attempt)) = (item, operator_case.text("attemptId")) {
            if item
                .text("attemptId")
                .is_some_and(|value| value != case_attempt)
            {
                audit.wrong_evidence_kind += 1;
                note(
                    &mut audit,
                    format!(
                        "{} {kind}: attempt {case_attempt} != item attempt {}",
                        operator_case.id().unwrap_or("?"),
                        item.text("attemptId").unwrap_or("")
                    ),
                );
            }
        }
        if item.is_some_and(|item| item.text("operatorCaseId") != operator_case.id()) {
            audit.item_backlink_violations += 1;
        }
        if state == "PENDING_CHECKER"
            && approval.is_none_or(|approval| approval.text("state") != Some("PENDING_REVIEW"))
        {
            audit.pending_without_approval += 1;
        }
        if state == "RESOLVED" {
            if operator_case.text("resolutionNotes").is_none() {
                audit.resolved_without_notes += 1;
            }
            if approval.is_none_or(|approval| approval.text("state") != Some("EXECUTED")) {
                audit.resolved_without_executed_approval += 1;
            }
        }
        if let Some(approval) = approval {
            if approval.text("makerUserId") == approval.text("checkerUserId") {
                audit.maker_checker_violations += 1;
            }
            let action = approval
                .json("payloadDiffJson")
                .and_then(|payload| payload.get("action"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if action == "CLOSE_CASE"
                && attempt.is_some_and(|attempt| attempt.time("terminalAt").is_none())
            {
                audit.invalid_resolution_action += 1;
            }
        }
        if let (Some(created), Some(updated), Some(sla)) = (
            operator_case.time("createdAt"),
            operator_case.time("updatedAt"),
            operator_case.time("slaDueAt"),
        ) {
            if created > updated || sla < created {
                audit.timestamp_violations += 1;
            }
        }
        if state != "RESOLVED" {
            if let Some(attempt_id) = operator_case.text("attemptId") {
                *duplicate_open
                    .entry(format!("{attempt_id}:{kind}"))
                    .or_insert(0) += 1;
            }
        }
    }
    audit.duplicate_open_cases = duplicate_open.values().filter(|count| **count > 1).count() as u64;
    let case_by_item: BTreeSet<&str> = ctx
        .dataset
        .operator_cases
        .iter()
        .filter_map(|operator_case| operator_case.text("reconciliationItemId"))
        .collect();
    for item in &ctx.dataset.reconciliation_items {
        if item.text("result") != Some("MATCHED")
            && !item.id().is_some_and(|id| case_by_item.contains(id))
        {
            audit.non_matched_without_case += 1;
        }
    }
    for event in &ctx.dataset.inbound_events {
        let channel_ok = event
            .text("channelId")
            .is_some_and(|id| channels.contains(id));
        let attempt_ok = event
            .text("attemptId")
            .is_some_and(|id| attempts.contains_key(id));
        let received_ok = event
            .time("receivedAt")
            .is_some_and(|at| at <= ctx.timeline.end);
        let key = format!(
            "{}:{}",
            event.text_or("channelId", ""),
            event.text_or("dedupeKey", "")
        );
        if !channel_ok || !attempt_ok || !received_ok || !inbound_keys.insert(key) {
            audit.inbound_event_violations += 1;
        }
    }
    audit.total = ctx.dataset.operator_cases.len() as u64;
    audit
}

/// The in-memory audit (`auditInMemory`).
#[must_use]
pub fn audit_in_memory(ctx: &SeederContext) -> AuditReport {
    let invariants = check_invariants(ctx);
    let mut per_entry: BTreeMap<String, i128> = BTreeMap::new();
    let mut drift: i128 = 0;
    for line in &ctx.dataset.journal_lines {
        let value = line
            .money("amount")
            .and_then(|text| money_from_string(&text).ok())
            .unwrap_or(0);
        let signed = if line.text("direction") == Some("DEBIT") {
            value
        } else {
            -value
        };
        drift += signed;
        if let Some(entry) = line.text("entryId") {
            *per_entry.entry(entry.to_string()).or_insert(0) += signed;
        }
    }
    let unbalanced_entries = per_entry.values().filter(|total| **total != 0).count() as u64;
    let succeeded_without_ledger = ctx
        .dataset
        .payment_attempts
        .iter()
        .filter(|attempt| {
            attempt.text("status") == Some("SUCCEEDED") && attempt.text("ledgerEntryId").is_none()
        })
        .count() as u64;
    let mut in_flight_by_link: BTreeMap<String, u64> = BTreeMap::new();
    for attempt in &ctx.dataset.payment_attempts {
        let status = attempt.text_or("status", "");
        if matches!(
            status,
            "CREATED"
                | "INITIATING"
                | "AWAITING_CUSTOMER"
                | "AUTHORIZING"
                | "VERIFYING"
                | "UNKNOWN"
        ) {
            *in_flight_by_link
                .entry(attempt.text_or("linkId", "").to_string())
                .or_insert(0) += 1;
        }
    }
    let slot_violations = ctx
        .dataset
        .payment_links
        .iter()
        .filter(|link| {
            link.int("activeLockedCount").unwrap_or(0)
                != in_flight_by_link
                    .get(link.id().unwrap_or(""))
                    .copied()
                    .unwrap_or(0) as i64
        })
        .count() as u64;
    let operator_cases = audit_operator_cases(ctx);
    let operator_case_violations = operator_cases.violations();
    let ledger_drift = if drift == 0 {
        "0.0000".to_string()
    } else {
        money_to_string(drift)
    };
    let mut counts = ctx.dataset.counts();
    counts.insert(
        "attempts".to_string(),
        ctx.dataset.payment_attempts.len() as u64,
    );
    let ok = drift == 0
        && unbalanced_entries == 0
        && succeeded_without_ledger == 0
        && slot_violations == 0
        && operator_case_violations == 0
        && invariants.total == 0;
    AuditReport {
        ok,
        ledger_drift,
        unbalanced_entries,
        attempts: ctx.dataset.payment_attempts.len() as u64,
        succeeded_without_ledger,
        slot_violations,
        operator_case_violations,
        operator_cases,
        invariants,
        database_violations: 0,
        counts,
    }
}

async fn count_by_ids(pool: &PgPool, table: &str, rows: &[Row]) -> Result<u64, SyntheticSeedError> {
    let mut total = 0_u64;
    for chunk in rows.chunks(20_000) {
        let mut ids: Vec<Uuid> = Vec::with_capacity(chunk.len());
        for row in chunk {
            let Some(id) = row.id() else {
                continue;
            };
            ids.push(Uuid::parse_str(id).map_err(|_| {
                SyntheticSeedError::audit(format!(
                    "dataset row in {table} has an invalid uuid '{id}'"
                ))
            })?);
        }
        if ids.is_empty() {
            continue;
        }
        let sql =
            format!("SELECT COUNT(*)::bigint AS n FROM \"{table}\" WHERE id = ANY($1::uuid[])");
        let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(&ids)
            .fetch_one(pool)
            .await?;
        total += count.max(0) as u64;
    }
    Ok(total)
}

/// After the write: the database must hold EXACTLY what the dataset holds (`postSeedAudit`).
pub async fn post_seed_audit(
    pool: &PgPool,
    ctx: &SeederContext,
) -> Result<AuditReport, SyntheticSeedError> {
    let mut report = audit_in_memory(ctx);
    let expected = &ctx.dataset;
    let counted: [(&str, &str, &Vec<Row>); 16] = [
        (
            "PaymentAttempts",
            "payment_attempts",
            &expected.payment_attempts,
        ),
        (
            "JournalEntries",
            "journal_entries",
            &expected.journal_entries,
        ),
        ("JournalLines", "journal_lines", &expected.journal_lines),
        ("PaymentLinks", "payment_links", &expected.payment_links),
        ("Merchants", "merchants", &expected.merchants),
        ("Adjustments", "adjustments", &expected.adjustments),
        ("Disputes", "disputes", &expected.disputes),
        (
            "ReconciliationRuns",
            "reconciliation_runs",
            &expected.reconciliation_runs,
        ),
        (
            "ReconciliationItems",
            "reconciliation_items",
            &expected.reconciliation_items,
        ),
        (
            "CashoutRequests",
            "cashout_requests",
            &expected.cashout_requests,
        ),
        ("AmlScreenings", "aml_screenings", &expected.aml_screenings),
        (
            "AmlScreeningMatches",
            "aml_screening_matches",
            &expected.aml_screening_matches,
        ),
        ("AmlCases", "aml_cases", &expected.aml_cases),
        (
            "RegulatoryReports",
            "regulatory_reports",
            &expected.regulatory_reports,
        ),
        (
            "ApprovalRequests",
            "approval_requests",
            &expected.approval_requests,
        ),
        ("OperatorCases", "operator_cases", &expected.operator_cases),
    ];
    for (label, table, rows) in counted {
        let actual = count_by_ids(pool, table, rows).await?;
        report.counts.insert(format!("db{label}"), actual);
        if actual != rows.len() as u64 {
            report.database_violations += 1;
            report.invariants.samples.push(format!(
                "database.count {table}: db={actual} dataset={}",
                rows.len()
            ));
        }
    }
    // `audit_log` has an append-only trigger, so it is counted separately and never cleaned by a
    // test helper without the maintenance GUC.
    let audit_log = count_by_ids(pool, "audit_log", &expected.audit_logs).await?;
    report.counts.insert("dbAuditLogs".to_string(), audit_log);
    if audit_log != expected.audit_logs.len() as u64 {
        report.database_violations += 1;
        report.invariants.samples.push(format!(
            "database.count audit_log: db={audit_log} dataset={}",
            expected.audit_logs.len()
        ));
    }
    let notifications = count_by_ids(pool, "notifications", &expected.notifications).await?;
    report
        .counts
        .insert("dbNotifications".to_string(), notifications);
    if notifications != expected.notifications.len() as u64 {
        report.database_violations += 1;
        report.invariants.samples.push(format!(
            "database.count notifications: db={notifications} dataset={}",
            expected.notifications.len()
        ));
    }
    let change_logs =
        count_by_ids(pool, "detail_change_logs", &expected.detail_change_logs).await?;
    report
        .counts
        .insert("dbDetailChangeLogs".to_string(), change_logs);
    if change_logs != expected.detail_change_logs.len() as u64 {
        report.database_violations += 1;
        report.invariants.samples.push(format!(
            "database.count detail_change_logs: db={change_logs} dataset={}",
            expected.detail_change_logs.len()
        ));
    }
    let drift: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(CASE direction WHEN 'DEBIT' THEN amount ELSE -amount END), 0)::numeric(18,4) AS drift FROM journal_lines",
    )
    .fetch_one(pool)
    .await?;
    let unbalanced: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint AS n FROM (
           SELECT entry_id FROM journal_lines GROUP BY entry_id
           HAVING SUM(CASE direction WHEN 'DEBIT' THEN amount ELSE -amount END) <> 0) t",
    )
    .fetch_one(pool)
    .await?;
    report
        .counts
        .insert("dbUnbalancedEntries".to_string(), unbalanced.max(0) as u64);
    let shard_mismatches: i64 = sqlx::query_scalar(
        "WITH jl AS (
            SELECT gl_account_id, shard_id,
                   COALESCE(SUM(CASE WHEN direction = 'DEBIT' THEN amount ELSE -amount END), 0) AS bal,
                   COALESCE(MAX(shard_seq), 0) AS max_seq,
                   COUNT(*)::bigint AS cnt
              FROM journal_lines
             GROUP BY gl_account_id, shard_id
         )
         SELECT COUNT(*)::bigint
           FROM gl_account_shards s
           LEFT JOIN jl ON jl.gl_account_id = s.gl_account_id AND jl.shard_id = s.shard_id
          WHERE s.current_balance <> COALESCE(jl.bal, 0)
             OR s.line_seq <> COALESCE(jl.max_seq, 0)
             OR s.line_seq <> COALESCE(jl.cnt, 0)",
    )
    .fetch_one(pool)
    .await?;
    let dup_seqs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM (
            SELECT 1 FROM journal_lines
             GROUP BY gl_account_id, shard_id, shard_seq
            HAVING COUNT(*) > 1
         ) d",
    )
    .fetch_one(pool)
    .await?;
    report.counts.insert(
        "dbShardMismatches".to_string(),
        shard_mismatches.max(0) as u64,
    );
    report
        .counts
        .insert("dbDuplicateShardSeqs".to_string(), dup_seqs.max(0) as u64);
    if drift != Decimal::ZERO || unbalanced != 0 || shard_mismatches != 0 || dup_seqs != 0 {
        report.database_violations += 1;
        report.invariants.samples.push(format!(
            "database.ledger drift={drift} unbalanced={unbalanced} shardMismatches={shard_mismatches} dupSeqs={dup_seqs}"
        ));
    }
    report.ok = report.ok && report.database_violations == 0;
    Ok(report)
}

impl AuditReport {
    /// A short failure description used by the runner and the CLI.
    #[must_use]
    pub fn failure_message(&self) -> String {
        format!(
            "drift={} unbalanced={} succeededWithoutLedger={} slotViolations={} \
             operatorCaseViolations={} invariantViolations={} databaseViolations={} samples={:?}",
            self.ledger_drift,
            self.unbalanced_entries,
            self.succeeded_without_ledger,
            self.slot_violations,
            self.operator_case_violations,
            self.invariants.total,
            self.database_violations,
            self.invariants.samples.iter().take(10).collect::<Vec<_>>()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::config::{SyntheticProfile, PROFILES};
    use crate::synthetic_seed::context::SeedReferences;

    fn context() -> SeederContext {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("date");
        SeederContext::build(
            crate::synthetic_seed::config::SyntheticSeedConfig {
                profile: SyntheticProfile::Compact,
                seed_key: "audit".to_string(),
                namespace: "synthv1".to_string(),
                volumes: crate::synthetic_seed::config::scaled_volumes(PROFILES.compact, 1, 1),
                now,
            },
            SeedReferences::default(),
        )
    }

    #[test]
    fn empty_case_queue_is_clean() {
        let ctx = context();
        let cases = audit_operator_cases(&ctx);
        assert_eq!(cases.total, 0);
        assert_eq!(cases.violations(), 0);
    }

    #[test]
    fn unbalanced_ledger_fails_the_audit() {
        let mut ctx = context();
        let at = ctx.timeline.end;
        crate::push_row!(
            ctx.dataset.journal_entries,
            Row::new()
                .set("id", "e1")
                .set("createdAt", at)
                .set("updatedAt", at)
                .set("refType", "TEST")
                .set("refId", "r1")
                .set("description", "test"),
        );
        crate::push_row!(
            ctx.dataset.journal_lines,
            Row::new()
                .set("id", "l1")
                .set("createdAt", at)
                .set("updatedAt", at)
                .set("entryId", "e1")
                .set("glAccountId", "a1")
                .set("direction", "DEBIT")
                .set("amount", "10.0000"),
        );
        let report = audit_in_memory(&ctx);
        assert!(!report.ok);
        assert_eq!(report.ledger_drift, "10.0000");
        assert_eq!(report.unbalanced_entries, 1);
        assert!(report.failure_message().contains("unbalanced=1"));
    }

    #[test]
    fn operator_case_evidence_and_maker_checker_are_checked() {
        let mut ctx = context();
        let at = ctx.timeline.end;
        crate::push_row!(
            ctx.dataset.payment_attempts,
            Row::new()
                .set("id", "a1")
                .set("createdAt", at)
                .set("updatedAt", at)
                .set("status", "UNKNOWN"),
        );
        crate::push_row!(
            ctx.dataset.users,
            Row::new()
                .set("id", "u1")
                .set("createdAt", at)
                .set("updatedAt", at)
                .set("email", "maker@example.ly")
                .set("role", "OPERATOR")
                .set("isMaker", true)
                .set("isChecker", true),
        );
        crate::push_row!(
            ctx.dataset.approval_requests,
            Row::new()
                .set("id", "ap1")
                .set("createdAt", at)
                .set("updatedAt", at)
                .set("makerUserId", "u1")
                .set("checkerUserId", "u1")
                .set("state", "EXECUTED")
                .set(
                    "payloadDiffJson",
                    serde_json::json!({"action": "MARK_FAILED"}),
                ),
        );
        crate::push_row!(
            ctx.dataset.operator_cases,
            Row::new()
                .set("id", "c1")
                .set("createdAt", at)
                .set("updatedAt", at)
                .set("slaDueAt", at)
                .set("attemptId", "a1")
                .set("kind", "UNKNOWN")
                .set("state", "RESOLVED")
                .set("approvalRequestId", "ap1")
                .set("resolutionNotes", "done"),
        );
        let cases = audit_operator_cases(&ctx);
        assert_eq!(cases.total, 1);
        assert_eq!(cases.maker_checker_violations, 1);
        assert_eq!(cases.violations(), 1);
    }
}
