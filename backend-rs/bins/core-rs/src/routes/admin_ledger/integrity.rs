//! Admin financial integrity API routes (§19.4).
//!
//! - `GET  /internal/admin/finance/integrity/summary` (`finance:read`)
//! - `GET  /internal/admin/finance/integrity/findings` (`finance:read`)
//! - `POST /internal/admin/finance/integrity/audit` (`finance:write`)
//! - `POST /internal/admin/finance/integrity/findings/:id/propose-correction` (`finance:write`)
//!
//! Never exposes a direct "fix balance" endpoint: economic corrections always go through a
//! maker-checker `WALLET_RECLASSIFICATION` adjustment approval.

#![forbid(unsafe_code)]

use chrono::{DateTime, Duration, Utc};
use ntex::web::{types::Payload, HttpRequest};
use pg_domain_auth::Principal;
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::ApiError;
use pg_ledger::integrity::{persist_audit_run, run_read_only_audit, AuditFilter, AuditMode};
use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use sqlx::Row;
use uuid::Uuid;

use crate::routes::common::json_ok;
use crate::routes::write_support::{create_approval_on, write_audit_with_approval_on, AuditActor};
use crate::routes::HandlerFuture;
use crate::state::AppState;

use super::support::{query_map, sqlx_error};

/// Maximum age (seconds) before an audit run is considered stale on the dashboard.
const AUDIT_FRESH_WINDOW_SECS: i64 = 1800;

fn audit_enabled(state: &AppState) -> bool {
    state.pools.audit.is_some()
}

async fn read_body_or_empty(request: &HttpRequest, payload: Payload) -> Result<Value, ApiError> {
    let content_type = request
        .headers()
        .get(ntex::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let Some(content_type) = content_type else {
        return Ok(Value::Object(Map::new()));
    };
    if crate::http::is_json_content_type(content_type) {
        let bytes = crate::http::read_payload(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        if bytes.is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        return crate::http::parse_json_body(bytes.as_ref());
    }
    Ok(Value::Object(Map::new()))
}

macro_rules! json_get_handler {
    ($name:ident, $inner:ident) => {
        pub fn $name<'a>(
            state: &'a AppState,
            request: &'a HttpRequest,
            principal: Option<&'a Principal>,
            _payload: Payload,
        ) -> HandlerFuture<'a> {
            Box::pin(async move {
                match $inner(state, request, principal).await {
                    Ok(value) => json_ok(&value),
                    Err(error) => crate::http::error_response(request, error),
                }
            })
        }
    };
}

macro_rules! json_post_handler {
    ($name:ident, $inner:ident) => {
        pub fn $name<'a>(
            state: &'a AppState,
            request: &'a HttpRequest,
            principal: Option<&'a Principal>,
            payload: Payload,
        ) -> HandlerFuture<'a> {
            Box::pin(async move {
                match $inner(state, request, principal, payload).await {
                    Ok(value) => json_ok(&value),
                    Err(error) => crate::http::error_response(request, error),
                }
            })
        }
    };
}

json_get_handler!(summary, summary_inner);
json_get_handler!(findings, findings_inner);
json_post_handler!(trigger_audit, trigger_audit_inner);
json_post_handler!(propose_correction, propose_correction_inner);

async fn summary_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
) -> Result<Value, ApiError> {
    let _ = (principal, request);
    let plane = state.config.execution_plane.as_str().to_owned();
    let pool = &state.pools.main;

    let latest_run = sqlx::query(
        "SELECT id, mode, status, complete, cutoff_at, started_at, completed_at,
                    payments_checked, journals_checked, shards_checked, findings_count,
                    critical_count, summary_json
               FROM financial_integrity_audit_runs
              WHERE execution_plane = $1
              ORDER BY completed_at DESC NULLS LAST, id DESC
              LIMIT 1",
    )
    .bind(&plane)
    .fetch_optional(pool)
    .await
    .map_err(sqlx_error)?;

    let status_rows = sqlx::query(
        "SELECT code, status, severity, COUNT(*)::bigint AS cnt
               FROM financial_integrity_findings
              WHERE execution_plane = $1
              GROUP BY code, status, severity",
    )
    .bind(&plane)
    .fetch_all(pool)
    .await
    .map_err(sqlx_error)?;

    let exposure_rows = sqlx::query(
            "SELECT trim(currency::text) AS currency,
                    COUNT(*)::bigint AS open_count,
                    COALESCE(SUM(ABS(difference_amount)) FILTER (WHERE economic_correction_required), 0)::text AS economic_exposure,
                    COALESCE(SUM(ABS(difference_amount)) FILTER (WHERE NOT economic_correction_required), 0)::text AS projection_drift
               FROM financial_integrity_findings
              WHERE execution_plane = $1
                AND currency IS NOT NULL
                AND status IN ('OPEN', 'CORRECTION_PENDING')
              GROUP BY trim(currency::text)
              ORDER BY trim(currency::text)",
        )
        .bind(&plane)
        .fetch_all(pool)
        .await
        .map_err(sqlx_error)?;

    let mut counts_by_code = Map::new();
    let mut wrong_wallets = 0i64;
    let mut missing_credits = 0i64;
    let mut duplicate_credits = 0i64;
    let mut projection_mismatches = 0i64;
    let mut sequence_issues = 0i64;
    let mut checkpoint_issues = 0i64;
    let mut orphan_accounts = 0i64;
    let mut unresolved_historical = 0i64;
    let mut pending_corrections = 0i64;
    let mut corrected = 0i64;
    let mut open_total = 0i64;

    for r in status_rows {
        let code: String = r.try_get("code").map_err(sqlx_error)?;
        let st: String = r.try_get("status").map_err(sqlx_error)?;
        let cnt: i64 = r.try_get("cnt").map_err(sqlx_error)?;
        let prev = counts_by_code
            .get(&code)
            .and_then(Value::as_i64)
            .unwrap_or(0);
        counts_by_code.insert(code.clone(), Value::from(prev + cnt));
        match st.as_str() {
            "OPEN" => {
                open_total += cnt;
                match code.as_str() {
                    "PAYMENT_WALLET_ACCOUNT_MISMATCH" => wrong_wallets += cnt,
                    "PAYMENT_MISSING_WALLET_CREDIT" | "PAYMENT_MISSING_JOURNAL" => {
                        missing_credits += cnt
                    }
                    "PAYMENT_DUPLICATE_WALLET_CREDIT" => duplicate_credits += cnt,
                    "GL_SHARD_BALANCE_MISMATCH"
                    | "PLATFORM_INCOME_MISMATCH"
                    | "PROVIDER_FEE_MISMATCH" => projection_mismatches += cnt,
                    "GL_SHARD_SEQUENCE_DUPLICATE"
                    | "GL_SHARD_SEQUENCE_GAP"
                    | "GL_SHARD_SEQUENCE_REGRESSION" => sequence_issues += cnt,
                    "GL_CHECKPOINT_MISMATCH" => checkpoint_issues += cnt,
                    "WALLET_ORPHAN_GL_ACCOUNT" | "WALLET_ORPHAN_GL_ACTIVE" => {
                        orphan_accounts += cnt
                    }
                    _ => {}
                }
            }
            "CORRECTION_PENDING" => pending_corrections += cnt,
            "CORRECTED" => corrected += cnt,
            "UNRESOLVED" => unresolved_historical += cnt,
            _ => {}
        }
    }

    let exposure_by_currency: Vec<Value> = exposure_rows
            .into_iter()
            .map(|r| {
                json!({
                    "currency": r.try_get::<String, _>("currency").unwrap_or_default(),
                    "openCount": r.try_get::<i64, _>("open_count").unwrap_or(0),
                    "economicExposure": r.try_get::<String, _>("economic_exposure").unwrap_or_else(|_| "0.0000".to_owned()),
                    "projectionDrift": r.try_get::<String, _>("projection_drift").unwrap_or_else(|_| "0.0000".to_owned()),
                })
            })
            .collect();

    let (audit_obj, is_fresh, audit_complete) = if let Some(run) = latest_run {
        let cutoff: DateTime<Utc> = run.try_get("cutoff_at").map_err(sqlx_error)?;
        let completed: Option<DateTime<Utc>> = run.try_get("completed_at").map_err(sqlx_error)?;
        let complete: bool = run.try_get("complete").map_err(sqlx_error)?;
        let age_secs = Utc::now()
            .signed_duration_since(cutoff)
            .num_seconds()
            .max(0);
        let fresh = complete && age_secs <= AUDIT_FRESH_WINDOW_SECS;
        (
            json!({
                "id": run.try_get::<Uuid, _>("id").map_err(sqlx_error)?,
                "mode": run.try_get::<String, _>("mode").map_err(sqlx_error)?,
                "status": run.try_get::<String, _>("status").map_err(sqlx_error)?,
                "complete": complete,
                "cutoffAt": cutoff.to_rfc3339(),
                "completedAt": completed.map(|d| d.to_rfc3339()),
                "ageSeconds": age_secs,
                "paymentsChecked": run.try_get::<i64, _>("payments_checked").map_err(sqlx_error)?,
                "journalsChecked": run.try_get::<i64, _>("journals_checked").map_err(sqlx_error)?,
                "shardsChecked": run.try_get::<i64, _>("shards_checked").map_err(sqlx_error)?,
                "findingsCount": run.try_get::<i64, _>("findings_count").map_err(sqlx_error)?,
                "criticalCount": run.try_get::<i64, _>("critical_count").map_err(sqlx_error)?,
                "summary": run.try_get::<Value, _>("summary_json").map_err(sqlx_error)?,
            }),
            fresh,
            complete,
        )
    } else {
        (Value::Null, false, false)
    };

    Ok(json!({
        "executionPlane": plane,
        "latestAudit": audit_obj,
        "auditFresh": is_fresh,
        "auditComplete": audit_complete,
        "openTotal": open_total,
        "wrongWallets": wrong_wallets,
        "missingCredits": missing_credits,
        "duplicateCredits": duplicate_credits,
        "projectionMismatches": projection_mismatches,
        "sequenceIssues": sequence_issues,
        "checkpointIssues": checkpoint_issues,
        "orphanAccounts": orphan_accounts,
        "unresolvedHistorical": unresolved_historical,
        "pendingCorrections": pending_corrections,
        "corrected": corrected,
        "countsByCode": counts_by_code,
        "exposureByCurrency": exposure_by_currency,
    }))
}

async fn findings_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
) -> Result<Value, ApiError> {
    let _ = principal;
    let query = query_map(request);
    let plane = state.config.execution_plane.as_str().to_owned();
    let page = query
        .get("page")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    let page_size = query
        .get("pageSize")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(25)
        .clamp(1, 200);
    let offset = (page - 1) * page_size;
    let opt_str = |k: &str| {
        query
            .get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let opt_uuid = |k: &str| opt_str(k).and_then(|s| Uuid::parse_str(&s).ok());
    let status = opt_str("status");
    let severity = opt_str("severity");
    let code = opt_str("code");
    let currency = opt_str("currency").map(|c| c.to_ascii_uppercase());
    let reference = opt_str("reference");
    let merchant_id = opt_uuid("merchantId");
    let wallet_id = opt_uuid("walletId");
    let account_id = opt_uuid("accountId");

    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint
               FROM financial_integrity_findings
              WHERE execution_plane = $1
                AND ($2::text IS NULL OR status = $2)
                AND ($3::text IS NULL OR severity = $3)
                AND ($4::text IS NULL OR code = $4)
                AND ($5::text IS NULL OR trim(currency::text) = $5)
                AND ($6::text IS NULL OR source_reference = $6)
                AND ($7::uuid IS NULL OR merchant_id = $7)
                AND ($8::uuid IS NULL OR wallet_id = $8)
                AND ($9::uuid IS NULL OR expected_account_id = $9 OR actual_account_id = $9)",
    )
    .bind(&plane)
    .bind(status.as_deref())
    .bind(severity.as_deref())
    .bind(code.as_deref())
    .bind(currency.as_deref())
    .bind(reference.as_deref())
    .bind(merchant_id)
    .bind(wallet_id)
    .bind(account_id)
    .fetch_one(&state.pools.main)
    .await
    .map_err(sqlx_error)?;

    let rows = sqlx::query(
        "SELECT id, finding_key, code, severity, status, execution_plane,
                    trim(currency::text) AS currency, merchant_id, application_id, wallet_id,
                    source_entity_type, source_entity_id, source_reference,
                    journal_entry_id, expected_account_id, actual_account_id,
                    expected_amount::text AS expected_amount,
                    actual_amount::text AS actual_amount,
                    difference_amount::text AS difference_amount,
                    confidence, remediation_category, requires_maker_checker,
                    auto_repair_safe, economic_correction_required, evidence_blocked,
                    evidence_json, approval_request_id, correction_journal_entry_id,
                    first_detected_at, last_detected_at, resolved_at
               FROM financial_integrity_findings
              WHERE execution_plane = $1
                AND ($2::text IS NULL OR status = $2)
                AND ($3::text IS NULL OR severity = $3)
                AND ($4::text IS NULL OR code = $4)
                AND ($5::text IS NULL OR trim(currency::text) = $5)
                AND ($6::text IS NULL OR source_reference = $6)
                AND ($7::uuid IS NULL OR merchant_id = $7)
                AND ($8::uuid IS NULL OR wallet_id = $8)
                AND ($9::uuid IS NULL OR expected_account_id = $9 OR actual_account_id = $9)
              ORDER BY CASE severity WHEN 'P0' THEN 0 WHEN 'P1' THEN 1 WHEN 'P2' THEN 2 ELSE 3 END,
                       last_detected_at DESC, id DESC
              LIMIT $10 OFFSET $11",
    )
    .bind(&plane)
    .bind(status.as_deref())
    .bind(severity.as_deref())
    .bind(code.as_deref())
    .bind(currency.as_deref())
    .bind(reference.as_deref())
    .bind(merchant_id)
    .bind(wallet_id)
    .bind(account_id)
    .bind(page_size)
    .bind(offset)
    .fetch_all(&state.pools.main)
    .await
    .map_err(sqlx_error)?;

    let items: Vec<Value> = rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "findingKey": r.try_get::<String, _>("finding_key").unwrap_or_default(),
                    "code": r.try_get::<String, _>("code").unwrap_or_default(),
                    "severity": r.try_get::<String, _>("severity").unwrap_or_default(),
                    "status": r.try_get::<String, _>("status").unwrap_or_default(),
                    "executionPlane": r.try_get::<String, _>("execution_plane").unwrap_or_default(),
                    "currency": r.try_get::<Option<String>, _>("currency").unwrap_or(None),
                    "merchantId": r.try_get::<Option<Uuid>, _>("merchant_id").unwrap_or(None),
                    "applicationId": r.try_get::<Option<Uuid>, _>("application_id").unwrap_or(None),
                    "walletId": r.try_get::<Option<Uuid>, _>("wallet_id").unwrap_or(None),
                    "sourceEntityType": r.try_get::<String, _>("source_entity_type").unwrap_or_default(),
                    "sourceEntityId": r.try_get::<Option<String>, _>("source_entity_id").unwrap_or(None),
                    "sourceReference": r.try_get::<Option<String>, _>("source_reference").unwrap_or(None),
                    "journalEntryId": r.try_get::<Option<Uuid>, _>("journal_entry_id").unwrap_or(None),
                    "expectedAccountId": r.try_get::<Option<Uuid>, _>("expected_account_id").unwrap_or(None),
                    "actualAccountId": r.try_get::<Option<Uuid>, _>("actual_account_id").unwrap_or(None),
                    "expectedAmount": r.try_get::<Option<String>, _>("expected_amount").unwrap_or(None),
                    "actualAmount": r.try_get::<Option<String>, _>("actual_amount").unwrap_or(None),
                    "differenceAmount": r.try_get::<Option<String>, _>("difference_amount").unwrap_or(None),
                    "confidence": r.try_get::<String, _>("confidence").unwrap_or_default(),
                    "remediationCategory": r.try_get::<String, _>("remediation_category").unwrap_or_default(),
                    "requiresMakerChecker": r.try_get::<bool, _>("requires_maker_checker").unwrap_or(true),
                    "autoRepairSafe": r.try_get::<bool, _>("auto_repair_safe").unwrap_or(false),
                    "economicCorrectionRequired": r.try_get::<bool, _>("economic_correction_required").unwrap_or(false),
                    "evidenceBlocked": r.try_get::<bool, _>("evidence_blocked").unwrap_or(false),
                    "evidence": r.try_get::<Value, _>("evidence_json").unwrap_or(Value::Null),
                    "approvalRequestId": r.try_get::<Option<Uuid>, _>("approval_request_id").unwrap_or(None),
                    "correctionJournalEntryId": r.try_get::<Option<Uuid>, _>("correction_journal_entry_id").unwrap_or(None),
                    "firstDetectedAt": r.try_get::<DateTime<Utc>, _>("first_detected_at").ok().map(|d| d.to_rfc3339()),
                    "lastDetectedAt": r.try_get::<DateTime<Utc>, _>("last_detected_at").ok().map(|d| d.to_rfc3339()),
                    "resolvedAt": r.try_get::<Option<DateTime<Utc>>, _>("resolved_at").unwrap_or(None).map(|d| d.to_rfc3339()),
                })
            })
            .collect();

    Ok(json!({
        "findings": items,
        "total": total,
        "page": page,
        "pageSize": page_size,
    }))
}

async fn trigger_audit_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<Value, ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let parsed = read_body_or_empty(request, payload).await?;
    let mode = match parsed
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("FULL")
        .to_ascii_uppercase()
        .as_str()
    {
        "INCREMENTAL" => AuditMode::Incremental,
        "SCOPED" => AuditMode::Scoped,
        _ => AuditMode::Full,
    };
    let filter = AuditFilter {
        execution_plane: state.config.execution_plane.as_str().to_owned(),
        mode: Some(mode),
        currency: parsed
            .get("currency")
            .and_then(Value::as_str)
            .map(str::to_owned),
        merchant_id: parsed
            .get("merchantId")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok()),
        wallet_id: parsed
            .get("walletId")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok()),
        ..AuditFilter::default()
    };
    let report = run_read_only_audit(&state.pools.main, &filter)
        .await
        .map_err(|e| ApiError::new(500, e.code(), e.to_string()))?;
    persist_audit_run(&state.pools.main, &report, Some(actor.id))
        .await
        .map_err(|e| ApiError::new(500, e.code(), e.to_string()))?;
    serde_json::to_value(&report)
        .map_err(|e| ApiError::new(500, "SERIALIZATION_ERROR", e.to_string()))
}

async fn propose_correction_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<Value, ApiError> {
    let actor = AuditActor::from_request(principal, request)?;
    let id_str = request.match_info().get("id").unwrap_or_default();
    let finding_id = Uuid::parse_str(id_str)
        .map_err(|_| ApiError::new(404, "FINDING_NOT_FOUND", "Finding not found"))?;
    let parsed = read_body_or_empty(request, payload).await?;
    let reason = parsed
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.len() >= 5)
        .ok_or_else(|| {
            ApiError::new(
                400,
                "REASON_REQUIRED",
                "Provide a correction reason of at least 5 characters",
            )
        })?
        .to_owned();

    let mut tx = state.pools.main.begin().await.map_err(sqlx_error)?;
    let finding = sqlx::query(
        "SELECT id, code, status, source_entity_type, source_entity_id, source_reference,
                    journal_entry_id, expected_account_id, actual_account_id,
                    actual_amount, currency, evidence_blocked
               FROM financial_integrity_findings
              WHERE id = $1::uuid AND execution_plane = $2
              FOR UPDATE",
    )
    .bind(finding_id)
    .bind(state.config.execution_plane.as_str())
    .fetch_optional(&mut *tx)
    .await
    .map_err(sqlx_error)?
    .ok_or_else(|| ApiError::new(404, "FINDING_NOT_FOUND", "Finding not found"))?;

    let status: String = finding.try_get("status").map_err(sqlx_error)?;
    if status != "OPEN" {
        return Err(ApiError::new(
            409,
            "FINDING_NOT_PROPOSABLE",
            format!("Finding status '{status}' cannot accept a new correction proposal"),
        ));
    }
    let code: String = finding.try_get("code").map_err(sqlx_error)?;
    if code != "PAYMENT_WALLET_ACCOUNT_MISMATCH" {
        return Err(ApiError::new(
                409,
                "FINDING_CORRECTION_UNSUPPORTED",
                "Automated wallet reclassification proposals apply only to PAYMENT_WALLET_ACCOUNT_MISMATCH findings",
            ));
    }
    if finding
        .try_get::<bool, _>("evidence_blocked")
        .map_err(sqlx_error)?
    {
        return Err(ApiError::new(
                409,
                "EVIDENCE_INCOMPLETE",
                "This finding lacks sufficient historical evidence to propose an automatic reclassification",
            ));
    }
    let orig_entry_id: Uuid = finding
        .try_get::<Option<Uuid>, _>("journal_entry_id")
        .map_err(sqlx_error)?
        .ok_or_else(|| ApiError::new(409, "EVIDENCE_INCOMPLETE", "Missing journal entry id"))?;
    let target_gl: Uuid = finding
        .try_get::<Option<Uuid>, _>("expected_account_id")
        .map_err(sqlx_error)?
        .ok_or_else(|| {
            ApiError::new(
                409,
                "EVIDENCE_INCOMPLETE",
                "Missing intended wallet GL account id",
            )
        })?;
    let source_gl: Uuid = finding
        .try_get::<Option<Uuid>, _>("actual_account_id")
        .map_err(sqlx_error)?
        .ok_or_else(|| {
            ApiError::new(
                409,
                "EVIDENCE_INCOMPLETE",
                "Missing actual credited GL account id",
            )
        })?;
    let amount: Decimal = finding
        .try_get::<Option<Decimal>, _>("actual_amount")
        .map_err(sqlx_error)?
        .ok_or_else(|| ApiError::new(409, "EVIDENCE_INCOMPLETE", "Missing verified amount"))?;
    if source_gl == target_gl || amount <= Decimal::ZERO {
        return Err(ApiError::new(
            409,
            "EVIDENCE_INCOMPLETE",
            "Correction requires distinct source/target GL accounts and a positive amount",
        ));
    }
    let source_attempt_id: Option<Uuid> = finding
        .try_get::<Option<String>, _>("source_entity_id")
        .map_err(sqlx_error)?
        .and_then(|s: String| Uuid::parse_str(&s).ok());
    let source_ref: Option<String> = finding.try_get("source_reference").map_err(sqlx_error)?;

    let adjustment_id = pg_types::new_v7();
    sqlx::query(
            "INSERT INTO adjustments
                (id, created_at, updated_at, type, source_gl_account_id, target_gl_account_id,
                 source_attempt_id, original_journal_entry_id, finding_id, drafted_by_system,
                 amount, reverse_commission, reason, state)
             VALUES ($1, now(), now(), 'WALLET_RECLASSIFICATION'::\"AdjustmentType\",
                     $2, $3, $4, $5, $6, false, $7, false, $8, 'PENDING_REVIEW'::\"AdjustmentState\")",
        )
        .bind(adjustment_id)
        .bind(source_gl)
        .bind(target_gl)
        .bind(source_attempt_id)
        .bind(orig_entry_id)
        .bind(finding_id)
        .bind(amount)
        .bind(&reason)
        .execute(&mut *tx)
        .await
        .map_err(sqlx_error)?;

    let approval_id = create_approval_on(
        &mut tx,
        actor.id,
        "ADJUSTMENT",
        &adjustment_id.to_string(),
        json!({
            "type": "WALLET_RECLASSIFICATION",
            "findingId": finding_id,
            "originalJournalEntryId": orig_entry_id,
            "sourceGlAccountId": source_gl,
            "targetGlAccountId": target_gl,
            "sourceReference": source_ref,
            "amount": amount.round_dp(4).to_string(),
            "reason": reason,
        }),
        None,
        "STANDARD",
        None,
        Some(Utc::now() + Duration::days(7)),
        "PENDING_REVIEW",
    )
    .await?;

    sqlx::query(
        "UPDATE financial_integrity_findings
                SET status = 'CORRECTION_PENDING',
                    approval_request_id = $2,
                    updated_at = now()
              WHERE id = $1",
    )
    .bind(finding_id)
    .bind(approval_id)
    .execute(&mut *tx)
    .await
    .map_err(sqlx_error)?;

    write_audit_with_approval_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "WALLET_RECLASSIFICATION_PROPOSED",
        "ADJUSTMENT",
        &adjustment_id.to_string(),
        json!({}),
        json!({
            "findingId": finding_id,
            "sourceGlAccountId": source_gl,
            "targetGlAccountId": target_gl,
            "originalJournalEntryId": orig_entry_id,
            "amount": amount.round_dp(4).to_string(),
            "approvalRequestId": approval_id,
            "reason": reason,
        }),
        Some(approval_id),
    )
    .await?;
    tx.commit().await.map_err(sqlx_error)?;

    Ok(json!({
        "adjustmentId": adjustment_id,
        "approvalRequestId": approval_id,
        "findingId": finding_id,
        "status": "CORRECTION_PENDING",
    }))
}
