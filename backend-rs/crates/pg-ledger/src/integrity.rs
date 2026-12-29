//! Read-only financial integrity reconciliation engine and single-attempt verifier.
//!
//! Shared by:
//! - `core-rs ledger audit` (dry-run by default, JSON or human summary);
//! - `FinancialIntegrityWorker` (incremental bounded monitoring with durable cursors);
//! - Admin Finance Integrity dashboard and Attempt/Wallet/Journal detail views.
//!
//! All multi-table audits execute inside `REPEATABLE READ READ ONLY` transactions so they observe
//! one consistent database snapshot without taking write locks on operational ledger tables.
//! Multi-currency amounts are never summed together: summaries are strictly keyed by ISO-4217 code.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::error::LedgerError;
use crate::reads::ENTRY_LINE_MARGIN_MINUTES;

/// Stable diagnostic codes for financial integrity findings (§14).
pub mod codes {
    pub const PAYMENT_WALLET_ACCOUNT_MISMATCH: &str = "PAYMENT_WALLET_ACCOUNT_MISMATCH";
    pub const PAYMENT_MISSING_WALLET_CREDIT: &str = "PAYMENT_MISSING_WALLET_CREDIT";
    pub const PAYMENT_DUPLICATE_WALLET_CREDIT: &str = "PAYMENT_DUPLICATE_WALLET_CREDIT";
    pub const PAYMENT_WRONG_MERCHANT_CREDIT: &str = "PAYMENT_WRONG_MERCHANT_CREDIT";
    pub const PAYMENT_WRONG_CURRENCY_CREDIT: &str = "PAYMENT_WRONG_CURRENCY_CREDIT";
    pub const PAYMENT_INCORRECT_NET_AMOUNT: &str = "PAYMENT_INCORRECT_NET_AMOUNT";
    pub const PAYMENT_MISSING_JOURNAL: &str = "PAYMENT_MISSING_JOURNAL";
    pub const PAYMENT_ACCOUNT_SNAPSHOT_MISSING: &str = "PAYMENT_ACCOUNT_SNAPSHOT_MISSING";
    pub const WALLET_GL_MAPPING_MISMATCH: &str = "WALLET_GL_MAPPING_MISMATCH";
    pub const WALLET_ORPHAN_GL_ACCOUNT: &str = "WALLET_ORPHAN_GL_ACCOUNT";
    pub const WALLET_ORPHAN_GL_ACTIVE: &str = "WALLET_ORPHAN_GL_ACTIVE";
    pub const GL_SHARD_BALANCE_MISMATCH: &str = "GL_SHARD_BALANCE_MISMATCH";
    pub const GL_SHARD_SEQUENCE_DUPLICATE: &str = "GL_SHARD_SEQUENCE_DUPLICATE";
    pub const GL_SHARD_SEQUENCE_GAP: &str = "GL_SHARD_SEQUENCE_GAP";
    pub const GL_SHARD_SEQUENCE_REGRESSION: &str = "GL_SHARD_SEQUENCE_REGRESSION";
    pub const GL_CHECKPOINT_MISMATCH: &str = "GL_CHECKPOINT_MISMATCH";
    pub const JOURNAL_UNBALANCED: &str = "JOURNAL_UNBALANCED";
    pub const JOURNAL_CURRENCY_MISMATCH: &str = "JOURNAL_CURRENCY_MISMATCH";
    pub const HISTORICAL_ACCOUNT_IDENTITY_UNRESOLVED: &str =
        "HISTORICAL_ACCOUNT_IDENTITY_UNRESOLVED";
    pub const REFUND_WRONG_WALLET: &str = "REFUND_WRONG_WALLET";
    pub const REFUND_EXCEEDS_ORIGINAL_CREDIT: &str = "REFUND_EXCEEDS_ORIGINAL_CREDIT";
    pub const PLATFORM_INCOME_MISMATCH: &str = "PLATFORM_INCOME_MISMATCH";
    pub const PROVIDER_FEE_MISMATCH: &str = "PROVIDER_FEE_MISMATCH";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AuditMode {
    Incremental,
    Full,
    Scoped,
}

impl AuditMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Incremental => "INCREMENTAL",
            Self::Full => "FULL",
            Self::Scoped => "SCOPED",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditFilter {
    pub execution_plane: String,
    pub mode: Option<AuditMode>,
    pub currency: Option<String>,
    pub merchant_id: Option<Uuid>,
    pub wallet_id: Option<Uuid>,
    pub gl_account_id: Option<Uuid>,
    pub attempt_id: Option<Uuid>,
    pub reference: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    /// Maximum rows inspected per check batch (defaults to 10_000 for full/scoped, 500 incremental).
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditFinding {
    pub finding_key: String,
    pub code: String,
    pub severity: String,
    pub execution_plane: String,
    pub currency: Option<String>,
    pub merchant_id: Option<Uuid>,
    pub application_id: Option<Uuid>,
    pub wallet_id: Option<Uuid>,
    pub source_entity_type: String,
    pub source_entity_id: Option<String>,
    pub source_reference: Option<String>,
    pub journal_entry_id: Option<Uuid>,
    pub expected_account_id: Option<Uuid>,
    pub actual_account_id: Option<Uuid>,
    pub expected_amount: Option<Decimal>,
    pub actual_amount: Option<Decimal>,
    pub difference_amount: Option<Decimal>,
    pub confidence: String,
    pub remediation_category: String,
    pub requires_maker_checker: bool,
    pub auto_repair_safe: bool,
    pub economic_correction_required: bool,
    pub evidence_blocked: bool,
    pub evidence_json: serde_json::Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrencySummary {
    pub currency: String,
    pub findings: u64,
    pub wrong_wallet_count: u64,
    pub missing_credit_count: u64,
    pub duplicate_credit_count: u64,
    pub shard_mismatch_count: u64,
    pub unresolved_exposure: Decimal,
    pub projection_drift_abs: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditReport {
    pub run_id: Uuid,
    pub execution_plane: String,
    pub mode: AuditMode,
    pub cutoff_at: DateTime<Utc>,
    pub complete: bool,
    pub payments_checked: u64,
    pub journals_checked: u64,
    pub shards_checked: u64,
    pub findings: Vec<AuditFinding>,
    pub by_currency: BTreeMap<String, CurrencySummary>,
    pub counts_by_code: BTreeMap<String, u64>,
    /// True when shard balances match journal-derived sums for `PLATFORM_INCOME`,
    /// `GATEWAY_FEE_EXPENSE`, and `PROVIDER_FEE_EXPENSE`.
    pub earnings_projection_consistent: bool,
}

impl AuditReport {
    fn summarize(&mut self) {
        self.by_currency.clear();
        self.counts_by_code.clear();
        self.earnings_projection_consistent = true;
        for f in &self.findings {
            *self.counts_by_code.entry(f.code.clone()).or_insert(0) += 1;
            if matches!(
                f.code.as_str(),
                codes::PLATFORM_INCOME_MISMATCH
                    | codes::PROVIDER_FEE_MISMATCH
                    | codes::GL_SHARD_BALANCE_MISMATCH
            ) {
                self.earnings_projection_consistent = false;
            }
            if let Some(cur) = f.currency.as_deref() {
                let entry = self
                    .by_currency
                    .entry(cur.trim().to_ascii_uppercase())
                    .or_insert_with(|| CurrencySummary {
                        currency: cur.trim().to_ascii_uppercase(),
                        ..CurrencySummary::default()
                    });
                entry.findings += 1;
                match f.code.as_str() {
                    codes::PAYMENT_WALLET_ACCOUNT_MISMATCH => entry.wrong_wallet_count += 1,
                    codes::PAYMENT_MISSING_WALLET_CREDIT | codes::PAYMENT_MISSING_JOURNAL => {
                        entry.missing_credit_count += 1
                    }
                    codes::PAYMENT_DUPLICATE_WALLET_CREDIT => entry.duplicate_credit_count += 1,
                    codes::GL_SHARD_BALANCE_MISMATCH => {
                        entry.shard_mismatch_count += 1;
                        if let Some(diff) = f.difference_amount {
                            entry.projection_drift_abs += diff.abs();
                        }
                    }
                    _ => {}
                }
                if f.economic_correction_required {
                    if let Some(diff) = f.difference_amount {
                        entry.unresolved_exposure += diff.abs();
                    }
                }
            }
        }
    }
}

/// Runs a consistent, read-only financial integrity audit without holding locks on operational
/// tables. Does NOT mutate any table.
pub async fn run_read_only_audit(
    pool: &PgPool,
    filter: &AuditFilter,
) -> Result<AuditReport, LedgerError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout = '120s'")
        .execute(&mut *tx)
        .await?;

    let db_plane: Option<String> =
        sqlx::query_scalar("SELECT plane::text FROM system_execution_plane LIMIT 1")
            .fetch_optional(&mut *tx)
            .await?;
    let plane = db_plane
        .filter(|p| p == "SANDBOX" || p == "LIVE")
        .unwrap_or_else(|| {
            if filter.execution_plane.eq_ignore_ascii_case("SANDBOX") {
                "SANDBOX".to_owned()
            } else {
                "LIVE".to_owned()
            }
        });
    let mode = filter.mode.unwrap_or(AuditMode::Full);
    let cutoff_at: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut *tx)
        .await?;
    let limit = filter
        .limit
        .unwrap_or(if mode == AuditMode::Incremental {
            500
        } else {
            20_000
        })
        .clamp(1, 100_000);
    let norm_cur = filter
        .currency
        .as_deref()
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty());
    let from_naive = filter.from.map(|dt| dt.naive_utc());
    let to_naive = filter.to.map(|dt| dt.naive_utc());

    let mut report = AuditReport {
        run_id: Uuid::now_v7(),
        execution_plane: plane.clone(),
        mode,
        cutoff_at,
        complete: true,
        payments_checked: 0,
        journals_checked: 0,
        shards_checked: 0,
        findings: Vec::new(),
        by_currency: BTreeMap::new(),
        counts_by_code: BTreeMap::new(),
        earnings_projection_consistent: true,
    };

    // 1. Check payment attempts against their posted confirmation journals.
    let attempt_rows = sqlx::query(
        "SELECT a.id, a.reference, a.merchant_id, a.application_id,
                a.wallet_id, a.wallet_gl_account_id, a.ledger_entry_id,
                a.status::text AS status, a.substatus, a.settlement_target::text AS settlement_target,
                trim(a.currency::text) AS currency, a.net_merchant_amount,
                a.platform_commission_amount, a.created_at,
                w.gl_account_id AS current_wallet_gl_id, w.merchant_id AS current_wallet_merchant_id,
                je.created_at AS entry_created_at
           FROM payment_attempts a
           LEFT JOIN wallets w ON w.id = a.wallet_id
           LEFT JOIN journal_entries je ON je.id = a.ledger_entry_id
          WHERE a.status IN ('SUCCEEDED', 'PARTIALLY_REFUNDED', 'REFUNDED', 'DISPUTED')
            AND ($1::text IS NULL OR trim(a.currency::text) = $1)
            AND ($2::uuid IS NULL OR a.merchant_id = $2)
            AND ($3::uuid IS NULL OR a.wallet_id = $3)
            AND ($4::uuid IS NULL OR a.wallet_gl_account_id = $4)
            AND ($5::uuid IS NULL OR a.id = $5)
            AND ($6::text IS NULL OR a.reference = $6)
            AND ($7::timestamp IS NULL OR a.created_at >= $7)
            AND ($8::timestamp IS NULL OR a.created_at <= $8)
          ORDER BY a.created_at DESC, a.id DESC
          LIMIT $9",
    )
    .bind(norm_cur.as_deref())
    .bind(filter.merchant_id)
    .bind(filter.wallet_id)
    .bind(filter.gl_account_id)
    .bind(filter.attempt_id)
    .bind(filter.reference.as_deref())
    .bind(from_naive)
    .bind(to_naive)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await?;

    if attempt_rows.len() as i64 == limit {
        report.complete = false;
    }
    report.payments_checked = attempt_rows.len() as u64;

    // Fetch wallet-credit lines for all attempts in the batch in ONE set-based query bounded by
    // the min/max journal entry timestamp ± 5m so partitions prune cleanly.
    let mut entry_ids: Vec<Uuid> = Vec::new();
    let mut min_ts: Option<NaiveDateTime> = None;
    let mut max_ts: Option<NaiveDateTime> = None;
    for row in &attempt_rows {
        if let Some(eid) = row.get::<Option<Uuid>, _>("ledger_entry_id") {
            entry_ids.push(eid);
        }
        if let Some(ts) = row.get::<Option<NaiveDateTime>, _>("entry_created_at") {
            min_ts = Some(min_ts.map_or(ts, |m| m.min(ts)));
            max_ts = Some(max_ts.map_or(ts, |m| m.max(ts)));
        }
    }

    #[derive(Clone)]
    struct CreditLineInfo {
        gl_account_id: Uuid,
        amount: Decimal,
        owner_id: Option<String>,
        currency: String,
    }
    let mut credits_by_entry: BTreeMap<Uuid, Vec<CreditLineInfo>> = BTreeMap::new();
    let mut entry_balances: BTreeMap<Uuid, Decimal> = BTreeMap::new();
    if !entry_ids.is_empty() {
        let margin = chrono::Duration::minutes(ENTRY_LINE_MARGIN_MINUTES);
        let lo = min_ts.map(|t| t - margin);
        let hi = max_ts.map(|t| t + margin);
        let line_rows = sqlx::query(
            "SELECT jl.entry_id, jl.gl_account_id, jl.direction::text AS direction, jl.amount,
                    g.account_type::text AS account_type, g.owner_id, trim(g.currency::text) AS currency
               FROM journal_lines jl
               JOIN gl_accounts g ON g.id = jl.gl_account_id
              WHERE jl.entry_id = ANY($1::uuid[])
                AND ($2::timestamp IS NULL OR jl.created_at >= $2)
                AND ($3::timestamp IS NULL OR jl.created_at <= $3)",
        )
        .bind(&entry_ids)
        .bind(lo)
        .bind(hi)
        .fetch_all(&mut *tx)
        .await?;
        for lr in line_rows {
            let entry_id: Uuid = lr.get("entry_id");
            let dir: String = lr.get("direction");
            let amt: Decimal = lr.get("amount");
            let signed = if dir == "DEBIT" { amt } else { -amt };
            *entry_balances.entry(entry_id).or_insert(Decimal::ZERO) += signed;
            let acct_type: String = lr.get("account_type");
            if acct_type == "MERCHANT_WALLET" && dir == "CREDIT" {
                credits_by_entry
                    .entry(entry_id)
                    .or_default()
                    .push(CreditLineInfo {
                        gl_account_id: lr.get("gl_account_id"),
                        amount: amt,
                        owner_id: lr.get("owner_id"),
                        currency: lr.get("currency"),
                    });
            }
        }
    }

    for row in &attempt_rows {
        let attempt_id: Uuid = row.get("id");
        let reference: String = row.get("reference");
        let merchant_id: Uuid = row.get("merchant_id");
        let application_id: Uuid = row.get("application_id");
        let wallet_id: Option<Uuid> = row.get("wallet_id");
        let wallet_gl: Option<Uuid> = row.get("wallet_gl_account_id");
        let current_wallet_gl: Option<Uuid> = row.get("current_wallet_gl_id");
        let ledger_entry_id: Option<Uuid> = row.get("ledger_entry_id");
        let substatus: Option<String> = row.get("substatus");
        let settlement_target: String = row.get("settlement_target");
        let currency: String = row.get("currency");
        let net_merchant: Decimal = row.get("net_merchant_amount");
        let commission: Decimal = row.get("platform_commission_amount");

        if wallet_id.is_none() || wallet_gl.is_none() {
            report.findings.push(AuditFinding {
                finding_key: format!("{plane}:{}:{attempt_id}", codes::PAYMENT_ACCOUNT_SNAPSHOT_MISSING),
                code: codes::PAYMENT_ACCOUNT_SNAPSHOT_MISSING.to_owned(),
                severity: "P2".to_owned(),
                execution_plane: plane.clone(),
                currency: Some(currency.clone()),
                merchant_id: Some(merchant_id),
                application_id: Some(application_id),
                wallet_id,
                source_entity_type: "PAYMENT_ATTEMPT".to_owned(),
                source_entity_id: Some(attempt_id.to_string()),
                source_reference: Some(reference.clone()),
                journal_entry_id: ledger_entry_id,
                expected_account_id: current_wallet_gl,
                actual_account_id: wallet_gl,
                expected_amount: Some(net_merchant),
                actual_amount: None,
                difference_amount: None,
                confidence: "HIGH".to_owned(),
                remediation_category: "SNAPSHOT_BACKFILL_OR_HISTORICAL".to_owned(),
                requires_maker_checker: false,
                auto_repair_safe: false,
                economic_correction_required: false,
                evidence_blocked: true,
                evidence_json: serde_json::json!({ "reason": "payment_attempts.wallet_id or wallet_gl_account_id is NULL" }),
            });
        } else if let (Some(wgl), Some(cur_gl)) = (wallet_gl, current_wallet_gl) {
            if wgl != cur_gl {
                report.findings.push(AuditFinding {
                    finding_key: format!("{plane}:{}:{attempt_id}", codes::WALLET_GL_MAPPING_MISMATCH),
                    code: codes::WALLET_GL_MAPPING_MISMATCH.to_owned(),
                    severity: "P0".to_owned(),
                    execution_plane: plane.clone(),
                    currency: Some(currency.clone()),
                    merchant_id: Some(merchant_id),
                    application_id: Some(application_id),
                    wallet_id,
                    source_entity_type: "PAYMENT_ATTEMPT".to_owned(),
                    source_entity_id: Some(attempt_id.to_string()),
                    source_reference: Some(reference.clone()),
                    journal_entry_id: ledger_entry_id,
                    expected_account_id: Some(cur_gl),
                    actual_account_id: Some(wgl),
                    expected_amount: Some(net_merchant),
                    actual_amount: None,
                    difference_amount: None,
                    confidence: "HIGH".to_owned(),
                    remediation_category: "INVESTIGATE_WALLET_MAPPING".to_owned(),
                    requires_maker_checker: true,
                    auto_repair_safe: false,
                    economic_correction_required: false,
                    evidence_blocked: false,
                    evidence_json: serde_json::json!({ "attemptWalletGl": wgl, "currentWalletGl": cur_gl }),
                });
            }
        }

        let is_merchant_direct_zero =
            settlement_target == "MERCHANT_DIRECT" && commission.is_zero();
        let is_suspense = substatus.as_deref() == Some("SUSPENSE_SETTLEMENT");
        let is_aml_hold = substatus.as_deref() == Some("AML_HOLD");

        let Some(entry_id) = ledger_entry_id else {
            if !is_merchant_direct_zero {
                report.findings.push(AuditFinding {
                    finding_key: format!("{plane}:{}:{attempt_id}", codes::PAYMENT_MISSING_JOURNAL),
                    code: codes::PAYMENT_MISSING_JOURNAL.to_owned(),
                    severity: "P0".to_owned(),
                    execution_plane: plane.clone(),
                    currency: Some(currency.clone()),
                    merchant_id: Some(merchant_id),
                    application_id: Some(application_id),
                    wallet_id,
                    source_entity_type: "PAYMENT_ATTEMPT".to_owned(),
                    source_entity_id: Some(attempt_id.to_string()),
                    source_reference: Some(reference.clone()),
                    journal_entry_id: None,
                    expected_account_id: wallet_gl,
                    actual_account_id: None,
                    expected_amount: Some(net_merchant),
                    actual_amount: Some(Decimal::ZERO),
                    difference_amount: Some(net_merchant),
                    confidence: "HIGH".to_owned(),
                    remediation_category: "LEDGER_POSTING_RECOVERY".to_owned(),
                    requires_maker_checker: true,
                    auto_repair_safe: false,
                    economic_correction_required: true,
                    evidence_blocked: false,
                    evidence_json: serde_json::json!({ "settlementTarget": settlement_target }),
                });
            }
            continue;
        };

        if let Some(net) = entry_balances.get(&entry_id).copied() {
            if !net.is_zero() {
                report.findings.push(AuditFinding {
                    finding_key: format!("{plane}:{}:{entry_id}", codes::JOURNAL_UNBALANCED),
                    code: codes::JOURNAL_UNBALANCED.to_owned(),
                    severity: "P0".to_owned(),
                    execution_plane: plane.clone(),
                    currency: Some(currency.clone()),
                    merchant_id: Some(merchant_id),
                    application_id: Some(application_id),
                    wallet_id,
                    source_entity_type: "JOURNAL_ENTRY".to_owned(),
                    source_entity_id: Some(entry_id.to_string()),
                    source_reference: Some(reference.clone()),
                    journal_entry_id: Some(entry_id),
                    expected_account_id: None,
                    actual_account_id: None,
                    expected_amount: Some(Decimal::ZERO),
                    actual_amount: Some(net),
                    difference_amount: Some(net),
                    confidence: "HIGH".to_owned(),
                    remediation_category: "CRITICAL_MANUAL_INVESTIGATION".to_owned(),
                    requires_maker_checker: true,
                    auto_repair_safe: false,
                    economic_correction_required: true,
                    evidence_blocked: false,
                    evidence_json: serde_json::json!({ "debitMinusCredit": net.to_string() }),
                });
            }
        }

        if settlement_target == "MERCHANT_DIRECT"
            || is_suspense
            || is_aml_hold
            || net_merchant.is_zero()
        {
            continue;
        }
        let credits = credits_by_entry
            .get(&entry_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if credits.is_empty() {
            report.findings.push(AuditFinding {
                finding_key: format!(
                    "{plane}:{}:{attempt_id}",
                    codes::PAYMENT_MISSING_WALLET_CREDIT
                ),
                code: codes::PAYMENT_MISSING_WALLET_CREDIT.to_owned(),
                severity: "P0".to_owned(),
                execution_plane: plane.clone(),
                currency: Some(currency.clone()),
                merchant_id: Some(merchant_id),
                application_id: Some(application_id),
                wallet_id,
                source_entity_type: "PAYMENT_ATTEMPT".to_owned(),
                source_entity_id: Some(attempt_id.to_string()),
                source_reference: Some(reference.clone()),
                journal_entry_id: Some(entry_id),
                expected_account_id: wallet_gl,
                actual_account_id: None,
                expected_amount: Some(net_merchant),
                actual_amount: Some(Decimal::ZERO),
                difference_amount: Some(net_merchant),
                confidence: "HIGH".to_owned(),
                remediation_category: "COMPENSATING_JOURNAL".to_owned(),
                requires_maker_checker: true,
                auto_repair_safe: false,
                economic_correction_required: true,
                evidence_blocked: false,
                evidence_json: serde_json::json!({ "entryId": entry_id }),
            });
            continue;
        }
        if credits.len() > 1 {
            let total: Decimal = credits.iter().map(|c| c.amount).sum();
            report.findings.push(AuditFinding {
                finding_key: format!(
                    "{plane}:{}:{attempt_id}",
                    codes::PAYMENT_DUPLICATE_WALLET_CREDIT
                ),
                code: codes::PAYMENT_DUPLICATE_WALLET_CREDIT.to_owned(),
                severity: "P0".to_owned(),
                execution_plane: plane.clone(),
                currency: Some(currency.clone()),
                merchant_id: Some(merchant_id),
                application_id: Some(application_id),
                wallet_id,
                source_entity_type: "PAYMENT_ATTEMPT".to_owned(),
                source_entity_id: Some(attempt_id.to_string()),
                source_reference: Some(reference.clone()),
                journal_entry_id: Some(entry_id),
                expected_account_id: wallet_gl,
                actual_account_id: Some(credits[0].gl_account_id),
                expected_amount: Some(net_merchant),
                actual_amount: Some(total),
                difference_amount: Some(total - net_merchant),
                confidence: "HIGH".to_owned(),
                remediation_category: "COMPENSATING_JOURNAL".to_owned(),
                requires_maker_checker: true,
                auto_repair_safe: false,
                economic_correction_required: true,
                evidence_blocked: false,
                evidence_json: serde_json::json!({ "creditLineCount": credits.len() }),
            });
            continue;
        }
        let credit = &credits[0];
        let expected_gl = wallet_gl.or(current_wallet_gl);
        if credit.owner_id.as_deref() != Some(&merchant_id.to_string()) {
            report.findings.push(AuditFinding {
                finding_key: format!("{plane}:{}:{attempt_id}", codes::PAYMENT_WRONG_MERCHANT_CREDIT),
                code: codes::PAYMENT_WRONG_MERCHANT_CREDIT.to_owned(),
                severity: "P0".to_owned(),
                execution_plane: plane.clone(),
                currency: Some(currency.clone()),
                merchant_id: Some(merchant_id),
                application_id: Some(application_id),
                wallet_id,
                source_entity_type: "PAYMENT_ATTEMPT".to_owned(),
                source_entity_id: Some(attempt_id.to_string()),
                source_reference: Some(reference.clone()),
                journal_entry_id: Some(entry_id),
                expected_account_id: expected_gl,
                actual_account_id: Some(credit.gl_account_id),
                expected_amount: Some(net_merchant),
                actual_amount: Some(credit.amount),
                difference_amount: Some(credit.amount),
                confidence: "HIGH".to_owned(),
                remediation_category: "WALLET_RECLASSIFICATION".to_owned(),
                requires_maker_checker: true,
                auto_repair_safe: false,
                economic_correction_required: true,
                evidence_blocked: false,
                evidence_json: serde_json::json!({ "actualOwnerId": credit.owner_id, "expectedMerchantId": merchant_id }),
            });
        } else if !credit.currency.eq_ignore_ascii_case(&currency) {
            report.findings.push(AuditFinding {
                finding_key: format!("{plane}:{}:{attempt_id}", codes::PAYMENT_WRONG_CURRENCY_CREDIT),
                code: codes::PAYMENT_WRONG_CURRENCY_CREDIT.to_owned(),
                severity: "P0".to_owned(),
                execution_plane: plane.clone(),
                currency: Some(currency.clone()),
                merchant_id: Some(merchant_id),
                application_id: Some(application_id),
                wallet_id,
                source_entity_type: "PAYMENT_ATTEMPT".to_owned(),
                source_entity_id: Some(attempt_id.to_string()),
                source_reference: Some(reference.clone()),
                journal_entry_id: Some(entry_id),
                expected_account_id: expected_gl,
                actual_account_id: Some(credit.gl_account_id),
                expected_amount: Some(net_merchant),
                actual_amount: Some(credit.amount),
                difference_amount: Some(credit.amount),
                confidence: "HIGH".to_owned(),
                remediation_category: "CRITICAL_MANUAL_INVESTIGATION".to_owned(),
                requires_maker_checker: true,
                auto_repair_safe: false,
                economic_correction_required: true,
                evidence_blocked: false,
                evidence_json: serde_json::json!({ "actualCurrency": credit.currency, "expectedCurrency": currency }),
            });
        } else if let Some(exp) = expected_gl {
            if credit.gl_account_id != exp {
                report.findings.push(AuditFinding {
                    finding_key: format!(
                        "{plane}:{}:{attempt_id}:{exp}:{}",
                        codes::PAYMENT_WALLET_ACCOUNT_MISMATCH,
                        credit.gl_account_id
                    ),
                    code: codes::PAYMENT_WALLET_ACCOUNT_MISMATCH.to_owned(),
                    severity: "P0".to_owned(),
                    execution_plane: plane.clone(),
                    currency: Some(currency.clone()),
                    merchant_id: Some(merchant_id),
                    application_id: Some(application_id),
                    wallet_id,
                    source_entity_type: "PAYMENT_ATTEMPT".to_owned(),
                    source_entity_id: Some(attempt_id.to_string()),
                    source_reference: Some(reference.clone()),
                    journal_entry_id: Some(entry_id),
                    expected_account_id: Some(exp),
                    actual_account_id: Some(credit.gl_account_id),
                    expected_amount: Some(net_merchant),
                    actual_amount: Some(credit.amount),
                    difference_amount: Some(credit.amount),
                    confidence: "HIGH".to_owned(),
                    remediation_category: "WALLET_RECLASSIFICATION".to_owned(),
                    requires_maker_checker: true,
                    auto_repair_safe: false,
                    economic_correction_required: true,
                    evidence_blocked: false,
                    evidence_json: serde_json::json!({
                        "intendedWalletId": wallet_id,
                        "intendedWalletGlAccountId": exp,
                        "actualCreditedGlAccountId": credit.gl_account_id,
                        "creditAmount": credit.amount.to_string(),
                        "attemptReference": reference,
                        "journalEntryId": entry_id,
                    }),
                });
            }
        }
        if credit.amount != net_merchant {
            report.findings.push(AuditFinding {
                finding_key: format!(
                    "{plane}:{}:{attempt_id}",
                    codes::PAYMENT_INCORRECT_NET_AMOUNT
                ),
                code: codes::PAYMENT_INCORRECT_NET_AMOUNT.to_owned(),
                severity: "P0".to_owned(),
                execution_plane: plane.clone(),
                currency: Some(currency.clone()),
                merchant_id: Some(merchant_id),
                application_id: Some(application_id),
                wallet_id,
                source_entity_type: "PAYMENT_ATTEMPT".to_owned(),
                source_entity_id: Some(attempt_id.to_string()),
                source_reference: Some(reference.clone()),
                journal_entry_id: Some(entry_id),
                expected_account_id: expected_gl,
                actual_account_id: Some(credit.gl_account_id),
                expected_amount: Some(net_merchant),
                actual_amount: Some(credit.amount),
                difference_amount: Some(credit.amount - net_merchant),
                confidence: "HIGH".to_owned(),
                remediation_category: "COMPENSATING_JOURNAL".to_owned(),
                requires_maker_checker: true,
                auto_repair_safe: false,
                economic_correction_required: true,
                evidence_blocked: false,
                evidence_json: serde_json::json!({
                    "expectedNetMerchant": net_merchant.to_string(),
                    "actualCredit": credit.amount.to_string(),
                }),
            });
        }
    }

    // Only run full/scoped table checks when NOT restricted to a single attempt.
    if filter.attempt_id.is_none() && filter.reference.is_none() {
        // 2. Orphan MERCHANT_WALLET GL accounts (owned, no current wallet row).
        let orphan_rows = sqlx::query(
            "SELECT g.id, g.owner_id, trim(g.currency::text) AS currency, g.lifecycle_status,
                    COALESCE((SELECT SUM(s.current_balance) FROM gl_account_shards s WHERE s.gl_account_id = g.id), 0) AS raw_bal
               FROM gl_accounts g
               LEFT JOIN wallets w ON w.gl_account_id = g.id
              WHERE g.account_type = 'MERCHANT_WALLET'
                AND g.owner_id IS NOT NULL
                AND w.id IS NULL
                AND ($1::text IS NULL OR trim(g.currency::text) = $1)
                AND ($2::uuid IS NULL OR g.owner_id = $2::text)
                AND ($3::uuid IS NULL OR g.id = $3)
              ORDER BY g.id
              LIMIT $4",
        )
        .bind(norm_cur.as_deref())
        .bind(filter.merchant_id)
        .bind(filter.gl_account_id)
        .bind(limit)
        .fetch_all(&mut *tx)
        .await?;
        for or in orphan_rows {
            let gid: Uuid = or.get("id");
            let owner_str: String = or.get("owner_id");
            let cur: String = or.get("currency");
            let lifecycle: String = or.get("lifecycle_status");
            let raw_bal: Decimal = or.get("raw_bal");
            let is_active = lifecycle == "ACTIVE";
            let code = if is_active {
                codes::WALLET_ORPHAN_GL_ACTIVE
            } else {
                codes::WALLET_ORPHAN_GL_ACCOUNT
            };
            report.findings.push(AuditFinding {
                finding_key: format!("{plane}:{code}:{gid}"),
                code: code.to_owned(),
                severity: if is_active { "P1" } else { "INFO" }.to_owned(),
                execution_plane: plane.clone(),
                currency: Some(cur),
                merchant_id: Uuid::parse_str(&owner_str).ok(),
                application_id: None,
                wallet_id: None,
                source_entity_type: "GL_ACCOUNT".to_owned(),
                source_entity_id: Some(gid.to_string()),
                source_reference: None,
                journal_entry_id: None,
                expected_account_id: None,
                actual_account_id: Some(gid),
                expected_amount: None,
                actual_amount: Some(-raw_bal),
                difference_amount: None,
                confidence: "HIGH".to_owned(),
                remediation_category: if is_active {
                    "ARCHIVE_ORPHAN_ACCOUNT"
                } else {
                    "HISTORICAL_RETENTION_INFORMATIONAL"
                }
                .to_owned(),
                requires_maker_checker: false,
                auto_repair_safe: false,
                economic_correction_required: false,
                evidence_blocked: false,
                evidence_json: serde_json::json!({ "lifecycleStatus": lifecycle, "naturalBalance": (-raw_bal).to_string() }),
            });
        }

        // 3. Retained PAYMENT_ATTEMPT journal entries without current attempt row (full audit only).
        if mode == AuditMode::Full {
            let orphan_journals: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint
                   FROM journal_entries je
                   LEFT JOIN payment_attempts a ON a.id::text = je.ref_id
                  WHERE je.ref_type = 'PAYMENT_ATTEMPT' AND a.id IS NULL",
            )
            .fetch_one(&mut *tx)
            .await?;
            report.journals_checked =
                sqlx::query_scalar::<_, i64>("SELECT COUNT(*)::bigint FROM journal_entries")
                    .fetch_one(&mut *tx)
                    .await? as u64;
            if orphan_journals > 0 {
                report.findings.push(AuditFinding {
                    finding_key: format!("{plane}:{}:aggregate", codes::HISTORICAL_ACCOUNT_IDENTITY_UNRESOLVED),
                    code: codes::HISTORICAL_ACCOUNT_IDENTITY_UNRESOLVED.to_owned(),
                    severity: "INFO".to_owned(),
                    execution_plane: plane.clone(),
                    currency: None,
                    merchant_id: None,
                    application_id: None,
                    wallet_id: None,
                    source_entity_type: "JOURNAL_ENTRY".to_owned(),
                    source_entity_id: None,
                    source_reference: None,
                    journal_entry_id: None,
                    expected_account_id: None,
                    actual_account_id: None,
                    expected_amount: None,
                    actual_amount: None,
                    difference_amount: None,
                    confidence: "LOW".to_owned(),
                    remediation_category: "RETAINED_HISTORY_NO_AUTO_REPAIR".to_owned(),
                    requires_maker_checker: false,
                    auto_repair_safe: false,
                    economic_correction_required: false,
                    evidence_blocked: true,
                    evidence_json: serde_json::json!({
                        "retainedPaymentAttemptJournalsWithoutAttemptRow": orphan_journals,
                        "note": "Typically retained append-only history from prior Sandbox resets; expected wallet cannot be reconstructed without attempt rows."
                    }),
                });
            }

            // 4. Shard balance, sequence regression & duplicate sequence checks (full/scoped).
            let shard_rows = sqlx::query(
                "WITH jl AS (
                    SELECT gl_account_id, shard_id,
                           COALESCE(SUM(CASE WHEN direction = 'DEBIT' THEN amount ELSE -amount END), 0) AS jl_bal,
                           COALESCE(MAX(shard_seq), 0) AS max_seq,
                           COUNT(*)::bigint AS line_cnt,
                           COUNT(DISTINCT shard_seq)::bigint AS distinct_seq
                      FROM journal_lines
                     GROUP BY gl_account_id, shard_id
                 )
                 SELECT s.gl_account_id, s.shard_id, g.account_type::text AS account_type,
                        trim(g.currency::text) AS currency,
                        s.current_balance, COALESCE(jl.jl_bal, 0) AS jl_bal,
                        s.line_seq, COALESCE(jl.max_seq, 0) AS max_seq,
                        COALESCE(jl.line_cnt, 0) AS line_cnt,
                        COALESCE(jl.distinct_seq, 0) AS distinct_seq,
                        c.status AS cp_status, c.checkpoint_seq, c.baseline_seq
                   FROM gl_account_shards s
                   JOIN gl_accounts g ON g.id = s.gl_account_id
                   LEFT JOIN jl ON jl.gl_account_id = s.gl_account_id AND jl.shard_id = s.shard_id
                   LEFT JOIN gl_shard_checkpoints c ON c.gl_account_id = s.gl_account_id AND c.shard_id = s.shard_id
                  WHERE ($1::text IS NULL OR trim(g.currency::text) = $1)
                    AND ($2::uuid IS NULL OR s.gl_account_id = $2)",
            )
            .bind(norm_cur.as_deref())
            .bind(filter.gl_account_id)
            .fetch_all(&mut *tx)
            .await?;
            report.shards_checked = shard_rows.len() as u64;

            for sr in shard_rows {
                let gid: Uuid = sr.get("gl_account_id");
                let shard_id: i16 = sr.get("shard_id");
                let acct_type: String = sr.get("account_type");
                let cur: String = sr.get("currency");
                let bal: Decimal = sr.get("current_balance");
                let jl_bal: Decimal = sr.get("jl_bal");
                let line_seq: i64 = sr.get("line_seq");
                let max_seq: i64 = sr.get("max_seq");
                let line_cnt: i64 = sr.get("line_cnt");
                let distinct_seq: i64 = sr.get("distinct_seq");
                let cp_status: Option<String> = sr.get("cp_status");
                let cp_seq: Option<i64> = sr.get("checkpoint_seq");
                let baseline_seq: i64 = sr.get::<Option<i64>, _>("baseline_seq").unwrap_or(0);

                if bal != jl_bal {
                    let code = if acct_type == "PLATFORM_INCOME" {
                        codes::PLATFORM_INCOME_MISMATCH
                    } else if matches!(
                        acct_type.as_str(),
                        "GATEWAY_FEE_EXPENSE" | "PROVIDER_FEE_EXPENSE"
                    ) {
                        codes::PROVIDER_FEE_MISMATCH
                    } else {
                        codes::GL_SHARD_BALANCE_MISMATCH
                    };
                    let seq_ok = line_seq >= max_seq
                        && distinct_seq == line_cnt
                        && line_cnt >= (line_seq - baseline_seq).max(0);
                    report.findings.push(AuditFinding {
                        finding_key: format!("{plane}:{code}:{gid}:{shard_id}"),
                        code: code.to_owned(),
                        severity: "P0".to_owned(),
                        execution_plane: plane.clone(),
                        currency: Some(cur.clone()),
                        merchant_id: None,
                        application_id: None,
                        wallet_id: None,
                        source_entity_type: "GL_SHARD".to_owned(),
                        source_entity_id: Some(format!("{gid}:{shard_id}")),
                        source_reference: None,
                        journal_entry_id: None,
                        expected_account_id: Some(gid),
                        actual_account_id: Some(gid),
                        expected_amount: Some(jl_bal),
                        actual_amount: Some(bal),
                        difference_amount: Some(bal - jl_bal),
                        confidence: "HIGH".to_owned(),
                        remediation_category: "SHARD_PROJECTION_REPAIR".to_owned(),
                        requires_maker_checker: !seq_ok,
                        auto_repair_safe: seq_ok,
                        economic_correction_required: false,
                        evidence_blocked: false,
                        evidence_json: serde_json::json!({
                            "accountType": acct_type,
                            "shardId": shard_id,
                            "storedBalance": bal.to_string(),
                            "journalDerivedBalance": jl_bal.to_string(),
                            "lineSeq": line_seq,
                            "maxSeq": max_seq,
                            "lineCount": line_cnt,
                            "distinctSeq": distinct_seq,
                        }),
                    });
                }
                if distinct_seq < line_cnt {
                    report.findings.push(AuditFinding {
                        finding_key: format!("{plane}:{}:{gid}:{shard_id}", codes::GL_SHARD_SEQUENCE_DUPLICATE),
                        code: codes::GL_SHARD_SEQUENCE_DUPLICATE.to_owned(),
                        severity: "P0".to_owned(),
                        execution_plane: plane.clone(),
                        currency: Some(cur.clone()),
                        merchant_id: None,
                        application_id: None,
                        wallet_id: None,
                        source_entity_type: "GL_SHARD".to_owned(),
                        source_entity_id: Some(format!("{gid}:{shard_id}")),
                        source_reference: None,
                        journal_entry_id: None,
                        expected_account_id: Some(gid),
                        actual_account_id: Some(gid),
                        expected_amount: None,
                        actual_amount: None,
                        difference_amount: None,
                        confidence: "HIGH".to_owned(),
                        remediation_category: "SHARD_REBASELINE_APPROVAL".to_owned(),
                        requires_maker_checker: true,
                        auto_repair_safe: false,
                        economic_correction_required: false,
                        evidence_blocked: false,
                        evidence_json: serde_json::json!({ "lineCount": line_cnt, "distinctSeq": distinct_seq }),
                    });
                }
                if line_seq < max_seq {
                    report.findings.push(AuditFinding {
                        finding_key: format!("{plane}:{}:{gid}:{shard_id}", codes::GL_SHARD_SEQUENCE_REGRESSION),
                        code: codes::GL_SHARD_SEQUENCE_REGRESSION.to_owned(),
                        severity: "P0".to_owned(),
                        execution_plane: plane.clone(),
                        currency: Some(cur.clone()),
                        merchant_id: None,
                        application_id: None,
                        wallet_id: None,
                        source_entity_type: "GL_SHARD".to_owned(),
                        source_entity_id: Some(format!("{gid}:{shard_id}")),
                        source_reference: None,
                        journal_entry_id: None,
                        expected_account_id: Some(gid),
                        actual_account_id: Some(gid),
                        expected_amount: None,
                        actual_amount: None,
                        difference_amount: None,
                        confidence: "HIGH".to_owned(),
                        remediation_category: "SHARD_REBASELINE_APPROVAL".to_owned(),
                        requires_maker_checker: true,
                        auto_repair_safe: false,
                        economic_correction_required: false,
                        evidence_blocked: false,
                        evidence_json: serde_json::json!({ "lineSeq": line_seq, "maxJournalSeq": max_seq }),
                    });
                }
                if cp_status.as_deref().is_some_and(|s| s != "OK")
                    || cp_seq.is_some_and(|s| s > line_seq)
                {
                    report.findings.push(AuditFinding {
                        finding_key: format!("{plane}:{}:{gid}:{shard_id}", codes::GL_CHECKPOINT_MISMATCH),
                        code: codes::GL_CHECKPOINT_MISMATCH.to_owned(),
                        severity: "P1".to_owned(),
                        execution_plane: plane.clone(),
                        currency: Some(cur),
                        merchant_id: None,
                        application_id: None,
                        wallet_id: None,
                        source_entity_type: "GL_SHARD".to_owned(),
                        source_entity_id: Some(format!("{gid}:{shard_id}")),
                        source_reference: None,
                        journal_entry_id: None,
                        expected_account_id: Some(gid),
                        actual_account_id: Some(gid),
                        expected_amount: None,
                        actual_amount: None,
                        difference_amount: None,
                        confidence: "HIGH".to_owned(),
                        remediation_category: "CHECKPOINT_INVESTIGATION".to_owned(),
                        requires_maker_checker: true,
                        auto_repair_safe: false,
                        economic_correction_required: false,
                        evidence_blocked: false,
                        evidence_json: serde_json::json!({ "checkpointStatus": cp_status, "checkpointSeq": cp_seq, "lineSeq": line_seq }),
                    });
                }
            }
        }
    }

    tx.rollback().await?;
    report.summarize();
    Ok(report)
}

/// Persists a completed audit run and upserts its findings idempotently without losing existing
/// workflow states (`CORRECTION_PENDING`, `CORRECTED`, `DISMISSED`). Only a `complete` `FULL` run
/// may mark previously `OPEN` findings absent from this run as `RESOLVED`.
pub async fn persist_audit_run(
    pool: &PgPool,
    report: &AuditReport,
    triggered_by_user_id: Option<Uuid>,
) -> Result<(), LedgerError> {
    let mut tx = pool.begin().await?;
    let critical_count = report
        .findings
        .iter()
        .filter(|f| f.severity == "P0")
        .count() as i64;
    let summary_json = serde_json::json!({
        "byCurrency": report.by_currency,
        "countsByCode": report.counts_by_code,
        "earningsProjectionConsistent": report.earnings_projection_consistent,
    });
    let status = if report.complete {
        "COMPLETED"
    } else {
        "PARTIAL"
    };
    sqlx::query(
        "INSERT INTO financial_integrity_audit_runs
            (id, execution_plane, mode, scope_json, cutoff_at, started_at, completed_at,
             status, complete, payments_checked, journals_checked, shards_checked,
             findings_count, critical_count, summary_json, triggered_by_user_id, updated_at)
         VALUES ($1, $2, $3, '{}'::jsonb, $4, now(), now(), $5, $6, $7, $8, $9, $10, $11, $12::jsonb, $13, now())",
    )
    .bind(report.run_id)
    .bind(&report.execution_plane)
    .bind(report.mode.as_str())
    .bind(report.cutoff_at)
    .bind(status)
    .bind(report.complete)
    .bind(report.payments_checked as i64)
    .bind(report.journals_checked as i64)
    .bind(report.shards_checked as i64)
    .bind(report.findings.len() as i64)
    .bind(critical_count)
    .bind(&summary_json)
    .bind(triggered_by_user_id)
    .execute(&mut *tx)
    .await?;

    let mut active_keys: Vec<String> = Vec::with_capacity(report.findings.len());
    for f in &report.findings {
        active_keys.push(f.finding_key.clone());
        sqlx::query(
            "INSERT INTO financial_integrity_findings
                (id, finding_key, audit_run_id, code, severity, status, execution_plane,
                 currency, merchant_id, application_id, wallet_id,
                 source_entity_type, source_entity_id, source_reference,
                 journal_entry_id, expected_account_id, actual_account_id,
                 expected_amount, actual_amount, difference_amount,
                 confidence, remediation_category, requires_maker_checker,
                 auto_repair_safe, economic_correction_required, evidence_blocked,
                 evidence_json, first_detected_at, last_detected_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8::char(3), $9, $10, $11,
                     $12, $13, $14, $15, $16, $17, $18, $19, $20,
                     $21, $22, $23, $24, $25, $26, $27::jsonb, now(), now(), now())
             ON CONFLICT (finding_key) DO UPDATE SET
                 audit_run_id = EXCLUDED.audit_run_id,
                 severity = EXCLUDED.severity,
                 expected_amount = EXCLUDED.expected_amount,
                 actual_amount = EXCLUDED.actual_amount,
                 difference_amount = EXCLUDED.difference_amount,
                 evidence_json = EXCLUDED.evidence_json,
                 last_detected_at = now(),
                 updated_at = now()",
        )
        .bind(Uuid::now_v7())
        .bind(&f.finding_key)
        .bind(report.run_id)
        .bind(&f.code)
        .bind(&f.severity)
        .bind(
            if f.evidence_blocked && f.code == codes::HISTORICAL_ACCOUNT_IDENTITY_UNRESOLVED {
                "UNRESOLVED"
            } else {
                "OPEN"
            },
        )
        .bind(&f.execution_plane)
        .bind(f.currency.as_deref())
        .bind(f.merchant_id)
        .bind(f.application_id)
        .bind(f.wallet_id)
        .bind(&f.source_entity_type)
        .bind(f.source_entity_id.as_deref())
        .bind(f.source_reference.as_deref())
        .bind(f.journal_entry_id)
        .bind(f.expected_account_id)
        .bind(f.actual_account_id)
        .bind(f.expected_amount)
        .bind(f.actual_amount)
        .bind(f.difference_amount)
        .bind(&f.confidence)
        .bind(&f.remediation_category)
        .bind(f.requires_maker_checker)
        .bind(f.auto_repair_safe)
        .bind(f.economic_correction_required)
        .bind(f.evidence_blocked)
        .bind(&f.evidence_json)
        .execute(&mut *tx)
        .await?;
    }

    // Only a complete FULL run may clear findings that are no longer reproduced.
    if report.complete && report.mode == AuditMode::Full {
        sqlx::query(
            "UPDATE financial_integrity_findings
                SET status = 'RESOLVED', resolved_at = now(), updated_at = now()
              WHERE execution_plane = $1
                AND status = 'OPEN'
                AND NOT (finding_key = ANY($2::text[]))",
        )
        .bind(&report.execution_plane)
        .bind(&active_keys)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(())
}

/// Fast single-attempt wallet posting verification for the Payment Financials tab (§19.1) and
/// merchant-safe status display (§19.5). Partition-bounded to `created_at ± 5m`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WalletPostingVerification {
    pub status: String,
    pub intended_merchant_id: Uuid,
    pub intended_wallet_id: Option<Uuid>,
    pub intended_wallet_name: Option<String>,
    pub intended_wallet_gl_account_id: Option<Uuid>,
    pub actual_credited_wallet_id: Option<Uuid>,
    pub actual_credited_wallet_name: Option<String>,
    pub actual_credited_gl_account_id: Option<Uuid>,
    pub expected_merchant_credit: String,
    pub posted_credit_to_intended_wallet: String,
    pub credit_to_other_gl_account: String,
    pub difference: String,
    pub currency: String,
    pub confirmation_journal_entry_id: Option<Uuid>,
    pub correction_journal_entry_ids: Vec<Uuid>,
    pub pending_correction_adjustment_id: Option<Uuid>,
    pub finding_id: Option<Uuid>,
}

pub async fn verify_attempt_wallet_posting(
    conn: &mut PgConnection,
    attempt_id: Uuid,
) -> Result<Option<WalletPostingVerification>, LedgerError> {
    let row = sqlx::query(
        "SELECT a.id, a.merchant_id, a.wallet_id, a.wallet_gl_account_id, a.ledger_entry_id,
                a.status::text AS status, a.substatus, a.settlement_target::text AS settlement_target,
                trim(a.currency::text) AS currency, a.net_merchant_amount, a.platform_commission_amount,
                iw.name AS intended_wallet_name,
                je.created_at AS entry_created_at
           FROM payment_attempts a
           LEFT JOIN wallets iw ON iw.id = a.wallet_id
           LEFT JOIN journal_entries je ON je.id = a.ledger_entry_id
          WHERE a.id = $1::uuid",
    )
    .bind(attempt_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };

    let merchant_id: Uuid = row.get("merchant_id");
    let wallet_id: Option<Uuid> = row.get("wallet_id");
    let wallet_gl: Option<Uuid> = row.get("wallet_gl_account_id");
    let intended_name: Option<String> = row.get("intended_wallet_name");
    let entry_id: Option<Uuid> = row.get("ledger_entry_id");
    let entry_created_at: Option<NaiveDateTime> = row.get("entry_created_at");
    let status: String = row.get("status");
    let substatus: Option<String> = row.get("substatus");
    let settlement_target: String = row.get("settlement_target");
    let currency: String = row.get("currency");
    let expected: Decimal = row.get("net_merchant_amount");
    let commission: Decimal = row.get("platform_commission_amount");

    let mut posted_to_intended = Decimal::ZERO;
    let mut posted_to_other = Decimal::ZERO;
    let mut actual_gl: Option<Uuid> = None;
    let mut actual_wallet_id: Option<Uuid> = None;
    let mut actual_wallet_name: Option<String> = None;
    let mut credit_line_count = 0usize;

    if let (Some(eid), Some(created)) = (entry_id, entry_created_at) {
        let margin = chrono::Duration::minutes(ENTRY_LINE_MARGIN_MINUTES);
        let credits = sqlx::query(
            "SELECT jl.gl_account_id, jl.amount, w.id AS wallet_id, w.name AS wallet_name
               FROM journal_lines jl
               JOIN gl_accounts g ON g.id = jl.gl_account_id
               LEFT JOIN wallets w ON w.gl_account_id = g.id
              WHERE jl.entry_id = $1::uuid
                AND jl.created_at >= $2 AND jl.created_at <= $3
                AND g.account_type = 'MERCHANT_WALLET'
                AND jl.direction = 'CREDIT'",
        )
        .bind(eid)
        .bind(created - margin)
        .bind(created + margin)
        .fetch_all(&mut *conn)
        .await?;
        credit_line_count = credits.len();
        for c in credits {
            let gid: Uuid = c.get("gl_account_id");
            let amt: Decimal = c.get("amount");
            if actual_gl.is_none() {
                actual_gl = Some(gid);
                actual_wallet_id = c.get("wallet_id");
                actual_wallet_name = c.get("wallet_name");
            }
            if Some(gid) == wallet_gl {
                posted_to_intended += amt;
            } else {
                posted_to_other += amt;
            }
        }
    }

    // Look for executed or pending WALLET_RECLASSIFICATION adjustments linked to this attempt.
    let reclass_rows = sqlx::query(
        "SELECT id, state::text AS state, journal_entry_id, amount
           FROM adjustments
          WHERE type = 'WALLET_RECLASSIFICATION'
            AND (source_attempt_id = $1::uuid OR ($2::uuid IS NOT NULL AND original_journal_entry_id = $2::uuid))
          ORDER BY created_at DESC",
    )
    .bind(attempt_id)
    .bind(entry_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut correction_entries = Vec::new();
    let mut pending_correction: Option<Uuid> = None;
    let mut corrected_amount = Decimal::ZERO;
    for rr in reclass_rows {
        let st: String = rr.get("state");
        if st == "EXECUTED" {
            if let Some(je) = rr.get::<Option<Uuid>, _>("journal_entry_id") {
                correction_entries.push(je);
            }
            corrected_amount += rr.get::<Decimal, _>("amount");
        } else if matches!(st.as_str(), "PENDING_REVIEW" | "APPROVED" | "EXECUTING")
            && pending_correction.is_none()
        {
            pending_correction = Some(rr.get("id"));
        }
    }

    let finding_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM financial_integrity_findings
          WHERE source_entity_type = 'PAYMENT_ATTEMPT' AND source_entity_id = $1
            AND code IN ('PAYMENT_WALLET_ACCOUNT_MISMATCH','PAYMENT_MISSING_WALLET_CREDIT',
                         'PAYMENT_DUPLICATE_WALLET_CREDIT','PAYMENT_WRONG_MERCHANT_CREDIT',
                         'PAYMENT_INCORRECT_NET_AMOUNT','PAYMENT_MISSING_JOURNAL')
          ORDER BY last_detected_at DESC
          LIMIT 1",
    )
    .bind(attempt_id.to_string())
    .fetch_optional(&mut *conn)
    .await?;

    let verification_status = if !matches!(
        status.as_str(),
        "SUCCEEDED" | "PARTIALLY_REFUNDED" | "REFUNDED" | "DISPUTED"
    ) || substatus.as_deref() == Some("AML_HOLD")
        || substatus.as_deref() == Some("SUSPENSE_SETTLEMENT")
        || (settlement_target == "MERCHANT_DIRECT" && commission.is_zero())
    {
        "PENDING"
    } else if entry_id.is_none() {
        "MISSING_POSTING"
    } else if wallet_gl.is_none() {
        "HISTORICAL_EVIDENCE_UNAVAILABLE"
    } else if credit_line_count == 0 {
        "MISSING_POSTING"
    } else if credit_line_count > 1 {
        "MULTIPLE_POSTINGS"
    } else if posted_to_other > Decimal::ZERO && corrected_amount >= posted_to_other {
        "CORRECTED"
    } else if posted_to_other > Decimal::ZERO && pending_correction.is_some() {
        "CORRECTION_PENDING"
    } else if posted_to_other > Decimal::ZERO {
        "ACCOUNT_MISMATCH"
    } else if posted_to_intended != expected {
        "AMOUNT_MISMATCH"
    } else {
        "VERIFIED"
    };

    let effective_intended = posted_to_intended + corrected_amount;
    let diff = expected - effective_intended;

    Ok(Some(WalletPostingVerification {
        status: verification_status.to_owned(),
        intended_merchant_id: merchant_id,
        intended_wallet_id: wallet_id,
        intended_wallet_name: intended_name,
        intended_wallet_gl_account_id: wallet_gl,
        actual_credited_wallet_id: actual_wallet_id,
        actual_credited_wallet_name: actual_wallet_name,
        actual_credited_gl_account_id: actual_gl,
        expected_merchant_credit: format!("{:.4}", expected.round_dp(4)),
        posted_credit_to_intended_wallet: format!("{:.4}", posted_to_intended.round_dp(4)),
        credit_to_other_gl_account: format!("{:.4}", posted_to_other.round_dp(4)),
        difference: format!("{:.4}", diff.round_dp(4)),
        currency,
        confirmation_journal_entry_id: entry_id,
        correction_journal_entry_ids: correction_entries,
        pending_correction_adjustment_id: pending_correction,
        finding_id,
    }))
}
