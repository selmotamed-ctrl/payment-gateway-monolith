//! Commerce subject handlers: MERCHANT, WALLET, APPLICATION, POS_TERMINAL, USER, JOIN_REQUEST,
//! BENEFICIAL_OWNER, COMMISSION_PROFILE and VELOCITY_RULE.
//!
//! Port of `core-back/engine/governance/GovernanceExecution.ts` sections and
//! `core-back/lib/merchantOps.ts`:
//!
//! | Handler | TypeScript |
//! | :--- | :--- |
//! | [`execute`] MERCHANT | `executeMerchantPatch` `:981-1089`, `executeMerchantLifecycle` `:857-971` |
//! | [`execute`] WALLET | `executeWalletStatusChange` `:1183-1224` |
//! | [`execute`] APPLICATION | `executeApplicationChange` `:1286-1407` |
//! | [`execute`] POS_TERMINAL | `executePosTerminalStatusChange` `:1229-1271` |
//! | [`execute`] USER | `executeUserAuthorityChange` `:1412-1495` |
//! | [`execute`] JOIN_REQUEST | `activateApprovedJoinRequest` `:654-754` and the reject branch `:4368-4450` |
//! | [`execute`] COMMISSION_PROFILE | `executeCommissionProfileExpiry` `:1094-1134`, plus the `CREATE` branch in [`crate::catalog_create`] |
//! | [`execute`] VELOCITY_RULE | `executeVelocityRuleDeactivation` `:1139-1174`, plus the `CREATE` branch in [`crate::catalog_create`] |
//! | [`execute`] BENEFICIAL_OWNER | additive (the TS never proposes it as an approval) |
//!
//! Every guard is re-validated against the current row inside the checker's transaction: the state
//! at proposal time is never trusted. Money columns are `rust_decimal::Decimal` end to end.

#![forbid(unsafe_code)]

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use uuid::Uuid;

use crate::common::{
    as_record, money_fixed_4, money_string, ExecutionInput, GovExecError, GovExecResult,
};
use crate::json_patch::{
    apply_patch, read_pointer_value, top_level_field, validate_patch, PatchOperation,
};
use crate::support::{insert_detail_change, queue_merchant_lifecycle_notification, write_audit};

/// `MERCHANT_PATCH_FIELDS` (`lib/merchantOps.ts:38-44`): the fields an approved merchant edit may
/// touch.
pub const MERCHANT_PATCH_FIELDS: &[&str] = &[
    "tradeName",
    "displayName",
    "logoUrl",
    "supportEmail",
    "supportPhone",
    "contactEmail",
    "contactPhone",
    "legalName",
    "taxId",
    "registrationNo",
    "businessCategory",
    "payoutBankDetailsJson",
    "riskTier",
    "kybStatus",
    "commissionReceivableCeiling",
    "negativeBalanceCeiling",
];

/// `MERCHANT_SUSPENSION_REASON_CODES`.
pub const MERCHANT_SUSPENSION_REASON_CODES: &[&str] = &[
    "AML",
    "FRAUD",
    "KYB_EXPIRED",
    "COMMISSION_CEILING",
    "MERCHANT_REQUEST",
    "OTHER",
];

/// `MERCHANT_CLOSE_REASON_CODES`.
pub const MERCHANT_CLOSE_REASON_CODES: &[&str] =
    &["MERCHANT_REQUEST", "COMPLIANCE", "BUSINESS_CLOSED", "OTHER"];

/// Dispatch one commerce subject.
pub async fn execute(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    subject_type: &str,
) -> Result<GovExecResult, GovExecError> {
    match subject_type {
        "MERCHANT" => execute_merchant(connection, input).await,
        "WALLET" => execute_wallet(connection, input).await,
        "APPLICATION" => execute_application(connection, input).await,
        "POS_TERMINAL" => execute_pos_terminal(connection, input).await,
        "USER" => execute_user(connection, input).await,
        "JOIN_REQUEST" => execute_join_request(connection, input).await,
        "BENEFICIAL_OWNER" => execute_beneficial_owner(connection, input).await,
        "COMMISSION_PROFILE" => execute_commission_profile(connection, input).await,
        "VELOCITY_RULE" => execute_velocity_rule(connection, input).await,
        other => Err(GovExecError::new(
            409,
            "NO_EXECUTABLE_SUBJECT",
            format!("The approval subject type '{other}' has no executable handler"),
        )),
    }
}

// ---------------------------------------------------------------------------------------------
// merchants
// ---------------------------------------------------------------------------------------------

/// The lifecycle fields of `merchants` the executor reads and writes.
#[derive(Debug, Clone, sqlx::FromRow)]
struct MerchantRow {
    id: Uuid,
    version: i32,
    legal_name: String,
    trade_name: String,
    display_name: Option<String>,
    logo_url: Option<String>,
    support_email: Option<String>,
    support_phone: Option<String>,
    tax_id: Option<String>,
    registration_no: Option<String>,
    business_category: Option<String>,
    status: String,
    kyb_status: String,
    risk_tier: String,
    onboarding_channel: String,
    country: String,
    contact_phone: Option<String>,
    contact_email: Option<String>,
    activated_at: Option<NaiveDateTime>,
    suspended_at: Option<NaiveDateTime>,
    suspension_reason_code: Option<String>,
    suspension_notes: Option<String>,
    closed_at: Option<NaiveDateTime>,
    closed_reason_code: Option<String>,
    closed_notes: Option<String>,
    commission_receivable_ceiling: Option<Decimal>,
    negative_balance_ceiling: Decimal,
    payout_bank_details_json: Option<Value>,
    payout_account_hash: Option<String>,
    next_kyb_review_at: Option<NaiveDateTime>,
}

impl MerchantRow {
    /// The JSON snapshot the patch is applied to and the audit rows carry.
    fn to_json(&self, now: DateTime<Utc>) -> Value {
        let _ = now;
        json!({
            "id": self.id.to_string(),
            "version": self.version,
            "legalName": self.legal_name,
            "tradeName": self.trade_name,
            "displayName": self.display_name,
            "logoUrl": self.logo_url,
            "supportEmail": self.support_email,
            "supportPhone": self.support_phone,
            "taxId": self.tax_id,
            "registrationNo": self.registration_no,
            "businessCategory": self.business_category,
            "status": self.status,
            "kybStatus": self.kyb_status,
            "riskTier": self.risk_tier,
            "onboardingChannel": self.onboarding_channel,
            "country": self.country,
            "contactPhone": self.contact_phone,
            "contactEmail": self.contact_email,
            "activatedAt": self.activated_at.map(iso_naive),
            "suspendedAt": self.suspended_at.map(iso_naive),
            "suspensionReasonCode": self.suspension_reason_code,
            "suspensionNotes": self.suspension_notes,
            "closedAt": self.closed_at.map(iso_naive),
            "closedReasonCode": self.closed_reason_code,
            "closedNotes": self.closed_notes,
            "commissionReceivableCeiling": self
                .commission_receivable_ceiling
                .map(money_string),
            "negativeBalanceCeiling": money_string(self.negative_balance_ceiling),
            "payoutBankDetailsJson": self.payout_bank_details_json,
            "payoutAccountHash": self.payout_account_hash,
            "nextKybReviewAt": self.next_kyb_review_at.map(iso_naive),
        })
    }
}

async fn load_merchant(
    connection: &mut PgConnection,
    merchant_id: Uuid,
) -> Result<Option<MerchantRow>, GovExecError> {
    let row = sqlx::query_as::<_, MerchantRow>(
        "SELECT id, version, legal_name, trade_name, display_name, logo_url, support_email,
                support_phone, tax_id, registration_no, business_category, status::text AS status,
                kyb_status::text AS kyb_status, risk_tier::text AS risk_tier,
                onboarding_channel, country::text AS country, contact_phone, contact_email,
                activated_at, suspended_at, suspension_reason_code, suspension_notes, closed_at,
                closed_reason_code, closed_notes, commission_receivable_ceiling,
                negative_balance_ceiling, payout_bank_details_json, payout_account_hash,
                next_kyb_review_at
           FROM merchants
          WHERE id = $1::uuid",
    )
    .bind(merchant_id)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row)
}

/// `merchantApprovalPayload`.
#[derive(Debug, Clone)]
pub struct MerchantApprovalPayload {
    pub kind: String,
    pub reason_code: Option<String>,
    pub notes: Option<String>,
    pub base_version: Option<i64>,
    /// `baseVersion` was present but not an integer (`Number.isInteger` false in TS).
    pub base_version_invalid: bool,
    pub patch: Value,
}

/// `merchantApprovalPayload` (`GovernanceExecution.ts:817-836`).
#[must_use]
pub fn merchant_approval_payload(payload: &Value) -> MerchantApprovalPayload {
    let record = as_record(payload);
    let kind = match record.get("kind") {
        None | Some(Value::Null) => "EDIT".to_owned(),
        Some(other) => value_text(other).unwrap_or_else(|| "EDIT".to_owned()),
    }
    .to_uppercase();
    let reason_code = match record.get("reasonCode") {
        Some(Value::Null) | None => record.get("reason").and_then(|reason| match reason {
            Value::Null => None,
            other => value_text(other),
        }),
        Some(other) => value_text(other),
    };
    let notes = record.get("notes").and_then(|notes| match notes {
        Value::Null => None,
        other => value_text(other),
    });
    let (base_version, base_version_invalid) = match record.get("baseVersion") {
        None | Some(Value::Null) => (None, false),
        Some(other) => match exact_integer(other) {
            Some(value) => (Some(value), false),
            None => (None, true),
        },
    };
    let patch = if payload.is_array() {
        payload.clone()
    } else {
        record.get("patch").cloned().unwrap_or(Value::Null)
    };
    MerchantApprovalPayload {
        kind,
        reason_code,
        notes,
        base_version,
        base_version_invalid,
        patch,
    }
}

fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

/// `Number(value)` restricted to integers (`Number.isInteger`), so `4.0` is accepted and `4.5`
/// is not.
fn exact_integer(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64().or_else(|| {
            number
                .as_f64()
                .filter(|float| float.fract() == 0.0)
                .map(|float| float as i64)
        }),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// `merchantVersion`.
#[must_use]
pub fn merchant_version(version: i64) -> i64 {
    if version > 0 {
        version
    } else {
        1
    }
}

/// `assertMerchantVersion`.
pub fn assert_merchant_version(
    version: i64,
    base_version: Option<i64>,
) -> Result<(), GovExecError> {
    let Some(expected) = base_version else {
        return Ok(());
    };
    if expected < 1 {
        return Err(GovExecError::invalid(
            "MERCHANT_BASE_VERSION_INVALID",
            "The base version is invalid",
        ));
    }
    if expected != merchant_version(version) {
        return Err(GovExecError::new(
            409,
            "MERCHANT_VERSION_CONFLICT",
            "The merchant changed after this form was opened",
        )
        .with_details(json!({ "expected": expected, "current": merchant_version(version) })));
    }
    Ok(())
}

/// `merchantLifecycleReason`.
pub fn merchant_lifecycle_reason(
    kind: &str,
    reason_code: Option<&str>,
) -> Result<String, GovExecError> {
    let provided = reason_code.unwrap_or_default();
    if kind == "SUSPEND" || kind == "SUSPEND_EMERGENCY" {
        if !MERCHANT_SUSPENSION_REASON_CODES.contains(&provided) {
            return Err(GovExecError::invalid(
                "MERCHANT_SUSPENSION_REASON_REQUIRED",
                "A valid suspension reason code is required",
            ));
        }
        return Ok(provided.to_owned());
    }
    if kind == "CLOSE" {
        if !MERCHANT_CLOSE_REASON_CODES.contains(&provided) {
            return Err(GovExecError::invalid(
                "MERCHANT_CLOSE_REASON_REQUIRED",
                "A valid close reason code is required",
            ));
        }
        return Ok(provided.to_owned());
    }
    Ok(reason_code.unwrap_or("REINSTATEMENT").to_owned())
}

/// `assertMerchantSuspendable`.
pub fn assert_merchant_suspendable(status: &str) -> Result<(), GovExecError> {
    if status != "ACTIVE" {
        return Err(GovExecError::conflict(
            "MERCHANT_NOT_SUSPENDABLE",
            "Only an active merchant can be suspended",
        ));
    }
    Ok(())
}

/// `assertMerchantReinstatable`.
pub fn assert_merchant_reinstatable(status: &str) -> Result<(), GovExecError> {
    if status != "SUSPENDED" {
        return Err(GovExecError::conflict(
            "MERCHANT_NOT_REINSTATABLE",
            "Only a suspended merchant can be reinstated",
        ));
    }
    Ok(())
}

/// `assertMerchantClosable`.
pub fn assert_merchant_closable(status: &str) -> Result<(), GovExecError> {
    if !matches!(status, "ACTIVE" | "SUSPENDED") {
        return Err(GovExecError::conflict(
            "MERCHANT_NOT_CLOSABLE",
            "Only an active or suspended merchant can be closed",
        ));
    }
    Ok(())
}

/// `merchantPatchOperations`: an op/path pair per operation (the full validation happens in
/// [`validate_patch`]).
pub fn merchant_patch_operations(payload: &Value) -> Result<Vec<PatchOperation>, GovExecError> {
    let source = if payload.is_array() {
        payload.clone()
    } else {
        as_record(payload)
            .get("patch")
            .cloned()
            .unwrap_or(Value::Null)
    };
    let Some(entries) = source.as_array() else {
        return Err(GovExecError::invalid(
            "MERCHANT_PATCH_INVALID",
            "The merchant patch must be an array",
        ));
    };
    let mut operations = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(op) = entry.get("op").and_then(Value::as_str) else {
            return Err(GovExecError::invalid(
                "MERCHANT_PATCH_INVALID",
                "Every merchant patch operation needs op and path",
            ));
        };
        let Some(path) = entry.get("path").and_then(Value::as_str) else {
            return Err(GovExecError::invalid(
                "MERCHANT_PATCH_INVALID",
                "Every merchant patch operation needs op and path",
            ));
        };
        operations.push(PatchOperation {
            op: op.to_owned(),
            path: path.to_owned(),
            value: entry.get("value").cloned(),
            from: entry.get("from").and_then(Value::as_str).map(str::to_owned),
        });
    }
    Ok(operations)
}

/// `assertMerchantPatchFields`: only whitelisted top-level fields, no nested path.
pub fn assert_merchant_patch_fields(
    operations: &[PatchOperation],
    allowed: &[&str],
) -> Result<(), GovExecError> {
    let invalid: Vec<String> = operations
        .iter()
        .map(|operation| top_level_field(&operation.path))
        .filter(|field| !field.is_empty())
        .filter(|field| !allowed.contains(&field.as_str()))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    if !invalid.is_empty() {
        return Err(GovExecError::invalid(
            "MERCHANT_PATCH_FIELD_FORBIDDEN",
            "The patch contains a field that cannot be edited here",
        )
        .with_details(json!({ "fields": invalid })));
    }
    let nested: Vec<String> = operations
        .iter()
        .map(|operation| operation.path.as_str())
        .filter(|path| path.split('/').count() > 2)
        .map(str::to_owned)
        .collect();
    if !nested.is_empty() {
        return Err(GovExecError::invalid(
            "MERCHANT_PATCH_NESTED_PATH",
            "Merchant fields are edited at the top level only",
        )
        .with_details(json!({ "paths": nested })));
    }
    Ok(())
}

async fn execute_merchant(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let merchant_id =
        parse_subject_uuid(input, "MERCHANT_NOT_FOUND", "The merchant does not exist")?;
    let payload = merchant_approval_payload(&input.approval.payload_diff_json);
    let Some(merchant) = load_merchant(connection, merchant_id).await? else {
        return Err(GovExecError::not_found(
            "MERCHANT_NOT_FOUND",
            "The merchant does not exist",
        ));
    };
    if matches!(
        payload.kind.as_str(),
        "SUSPEND" | "SUSPEND_EMERGENCY" | "REINSTATE" | "CLOSE"
    ) {
        return execute_merchant_lifecycle(connection, input, merchant_id, &payload, &merchant)
            .await;
    }
    execute_merchant_edit(connection, input, merchant_id, &payload, &merchant).await
}

async fn execute_merchant_lifecycle(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    merchant_id: Uuid,
    payload: &MerchantApprovalPayload,
    merchant: &MerchantRow,
) -> Result<GovExecResult, GovExecError> {
    let kind = payload.kind.as_str();
    let status = merchant.status.as_str();
    if kind == "SUSPEND" {
        assert_merchant_suspendable(status)?;
    }
    if kind == "SUSPEND_EMERGENCY" && !matches!(status, "ACTIVE" | "SUSPENDED") {
        return Err(GovExecError::conflict(
            "MERCHANT_NOT_SUSPENDABLE",
            "Only an active merchant can be suspended",
        ));
    }
    if kind == "REINSTATE" {
        assert_merchant_reinstatable(status)?;
    }
    if kind == "CLOSE" {
        assert_merchant_closable(status)?;
    }
    if kind != "SUSPEND_EMERGENCY" {
        if payload.base_version_invalid {
            return Err(GovExecError::invalid(
                "MERCHANT_BASE_VERSION_INVALID",
                "The base version is invalid",
            ));
        }
        assert_merchant_version(i64::from(merchant.version), payload.base_version)?;
    }
    let reason_code = merchant_lifecycle_reason(kind, payload.reason_code.as_deref())?;
    let now = input.now;
    let (
        new_status,
        suspended_at,
        suspension_reason,
        suspension_notes,
        closed_at,
        closed_reason,
        closed_notes,
    ) = match kind {
        "SUSPEND" | "SUSPEND_EMERGENCY" => (
            "SUSPENDED",
            Some(now.naive_utc()),
            Some(reason_code.clone()),
            payload.notes.clone(),
            merchant.closed_at,
            merchant.closed_reason_code.clone(),
            merchant.closed_notes.clone(),
        ),
        "REINSTATE" => (
            "ACTIVE",
            None,
            None,
            None,
            merchant.closed_at,
            merchant.closed_reason_code.clone(),
            merchant.closed_notes.clone(),
        ),
        "CLOSE" => (
            "CLOSED",
            merchant.suspended_at,
            merchant.suspension_reason_code.clone(),
            merchant.suspension_notes.clone(),
            Some(now.naive_utc()),
            Some(reason_code.clone()),
            payload.notes.clone(),
        ),
        other => {
            return Err(GovExecError::conflict(
                "MERCHANT_LIFECYCLE_KIND_INVALID",
                format!("Unknown merchant lifecycle action '{other}'"),
            ))
        }
    };
    sqlx::query(
        "UPDATE merchants
            SET status = $2::\"MerchantStatus\", suspended_at = $3, suspension_reason_code = $4,
                suspension_notes = $5, closed_at = $6, closed_reason_code = $7, closed_notes = $8,
                version = version + 1, updated_at = $9
          WHERE id = $1::uuid",
    )
    .bind(merchant_id)
    .bind(new_status)
    .bind(suspended_at)
    .bind(suspension_reason.as_deref())
    .bind(suspension_notes.as_deref())
    .bind(closed_at)
    .bind(closed_reason.as_deref())
    .bind(closed_notes.as_deref())
    .bind(now.naive_utc())
    .execute(&mut *connection)
    .await?;

    if matches!(
        kind,
        "SUSPEND" | "SUSPEND_EMERGENCY" | "CLOSE" | "REINSTATE"
    ) {
        // Suspension/closure terminates every merchant user's interactive sessions and refresh
        // families in the same transaction as the status change. Reinstatement does not remove
        // the cutoff, so old tokens never revive after the merchant is active again.
        sqlx::query(
            "UPDATE users SET sessions_invalid_before = $2, updated_at = $3
              WHERE merchant_id = $1::uuid
                AND (sessions_invalid_before IS NULL OR sessions_invalid_before < $2)",
        )
        .bind(merchant_id)
        .bind(now)
        .bind(now.naive_utc())
        .execute(&mut *connection)
        .await?;
        sqlx::query(
            "UPDATE refresh_token_families SET revoked = TRUE, updated_at = $2
              WHERE revoked = FALSE
                AND user_id IN (SELECT id FROM users WHERE merchant_id = $1::uuid)",
        )
        .bind(merchant_id)
        .bind(now.naive_utc())
        .execute(&mut *connection)
        .await?;
    }
    if kind == "CLOSE" {
        // Closing ends the merchant's API access in the same transaction as the status change.
        sqlx::query(
            "UPDATE access_tokens SET revoked_at = $2, updated_at = $2
              WHERE merchant_id = $1::uuid AND revoked_at IS NULL",
        )
        .bind(merchant_id)
        .bind(now.naive_utc())
        .execute(&mut *connection)
        .await?;
    }

    let before_json = merchant.to_json(now);
    let after_json = json!({
        "status": new_status,
        "suspendedAt": suspended_at.map(iso_naive),
        "suspensionReasonCode": suspension_reason,
        "suspensionNotes": suspension_notes,
        "closedAt": closed_at.map(iso_naive),
        "closedReasonCode": closed_reason,
        "closedNotes": closed_notes,
    });
    for field in [
        "status",
        "suspendedAt",
        "suspensionReasonCode",
        "suspensionNotes",
        "closedAt",
        "closedReasonCode",
        "closedNotes",
    ] {
        let old = before_json.get(field).cloned();
        let new = after_json.get(field).cloned();
        if old == new {
            continue;
        }
        insert_detail_change(
            connection,
            input.checker_uuid()?,
            merchant_id,
            "MERCHANT",
            &merchant_id.to_string(),
            field,
            stringify_change_value(old.as_ref()),
            stringify_change_value(new.as_ref()),
            input.approval_id(),
            now,
        )
        .await?;
    }

    let audit_action = match kind {
        "REINSTATE" => "MERCHANT_REINSTATED",
        "CLOSE" => "MERCHANT_CLOSED",
        _ => "MERCHANT_SUSPENDED",
    };
    write_audit(
        connection,
        input,
        audit_action,
        "MERCHANT",
        &merchant_id.to_string(),
        json!({
            "status": merchant.status,
            "suspensionReasonCode": merchant.suspension_reason_code,
        }),
        json!({
            "status": new_status,
            "reasonCode": reason_code,
            "notes": payload.notes,
            "emergency": kind == "SUSPEND_EMERGENCY",
        }),
        Some(input.approval_id()),
    )
    .await?;

    let code = match kind {
        "REINSTATE" => "MERCHANT_REINSTATED",
        "CLOSE" => "MERCHANT_CLOSED",
        _ => "MERCHANT_SUSPENDED",
    };
    queue_merchant_lifecycle_notification(
        connection,
        merchant_id,
        code,
        &json!({
            "merchantId": merchant_id.to_string(),
            "reasonCode": reason_code,
            "notes": payload.notes,
        }),
        &format!("approval:{}", input.approval_id()),
        now,
    )
    .await?;

    Ok(GovExecResult::executed(merchant_id.to_string()).with_idempotent(false))
}

async fn execute_merchant_edit(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    merchant_id: Uuid,
    payload: &MerchantApprovalPayload,
    merchant: &MerchantRow,
) -> Result<GovExecResult, GovExecError> {
    let now = input.now;
    let operations = merchant_patch_operations(&payload.patch)?;
    assert_merchant_patch_fields(&operations, MERCHANT_PATCH_FIELDS)?;
    let validated = validate_patch(&payload.patch)?;
    if payload.base_version_invalid {
        return Err(GovExecError::invalid(
            "MERCHANT_BASE_VERSION_INVALID",
            "The base version is invalid",
        ));
    }
    assert_merchant_version(i64::from(merchant.version), payload.base_version)?;

    let before = merchant.to_json(now);
    let after = apply_patch(&before, &validated)?;
    let touched: std::collections::BTreeSet<String> = validated
        .iter()
        .map(|operation| top_level_field(&operation.path))
        .filter(|field| !field.is_empty())
        .collect();

    let mut assignments: Vec<(&'static str, BoundValue)> = Vec::new();
    for field in &touched {
        if matches!(field.as_str(), "id" | "createdAt" | "updatedAt" | "version") {
            continue;
        }
        // A `remove` leaves the key absent: the TypeScript sets the Prisma argument to
        // `undefined`, which the ORM drops, so the column keeps its value (parity).
        let Some(value) = after.get(field) else {
            continue;
        };
        let assignment = merchant_assignment(field, value)?;
        assignments.push(assignment);
    }
    if assignments.is_empty() {
        return Ok(GovExecResult {
            status: Some(crate::common::GovernanceOutcome::Skipped),
            reason: Some("MERCHANT_PATCH_EMPTY".to_owned()),
            entity_id: Some(merchant_id.to_string()),
            idempotent: Some(true),
            ..GovExecResult::default()
        });
    }
    if touched.contains("payoutBankDetailsJson") {
        // GAP-017: the KYB hash that binds cash-out destinations is re-derived from the approved
        // account, and an account that yields no hash is refused instead of silently unbinding.
        let hash = payout_account_hash(after.get("payoutBankDetailsJson").unwrap_or(&Value::Null));
        let Some(hash) = hash else {
            return Err(GovExecError::new(
                422,
                "PAYOUT_ACCOUNT_HASH_REQUIRED",
                "The payout account must include a bank and an account number or IBAN",
            ));
        };
        assignments.push(("payout_account_hash", BoundValue::Text(Some(hash))));
    }

    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new("UPDATE merchants SET ");
    push_assignments(&mut builder, &assignments);
    builder.push(", version = version + 1, updated_at = ");
    builder.push_bind(now.naive_utc());
    builder.push(" WHERE id = ");
    builder.push_bind(merchant_id);
    builder.push(" AND version = ");
    builder.push_bind(i64::from(merchant.version));
    let result = builder.build().execute(&mut *connection).await?;
    if result.rows_affected() == 0 {
        return Err(GovExecError::new(
            409,
            "MERCHANT_VERSION_CONFLICT",
            "The merchant changed after this form was opened",
        )
        .with_details(json!({
            "expected": merchant.version,
            "current": merchant.version,
        })));
    }

    for operation in &validated {
        insert_detail_change(
            connection,
            input.checker_uuid()?,
            merchant_id,
            "MERCHANT",
            &merchant_id.to_string(),
            &operation.path,
            stringify_change_value(read_pointer_value(&before, &operation.path).as_ref()),
            stringify_change_value(read_pointer_value(&after, &operation.path).as_ref()),
            input.approval_id(),
            now,
        )
        .await?;
    }

    write_audit(
        connection,
        input,
        "MERCHANT_EDIT_APPLIED",
        "MERCHANT",
        &merchant_id.to_string(),
        before,
        after,
        Some(input.approval_id()),
    )
    .await?;

    Ok(GovExecResult::executed(merchant_id.to_string()).with_idempotent(false))
}

/// One `SET` assignment of a merchant patch.
fn merchant_assignment(
    field: &str,
    value: &Value,
) -> Result<(&'static str, BoundValue), GovExecError> {
    let assignment = match field {
        "tradeName" => ("trade_name", BoundValue::Text(text_value(value))),
        "displayName" => ("display_name", BoundValue::Text(text_value(value))),
        "logoUrl" => ("logo_url", BoundValue::Text(text_value(value))),
        "supportEmail" => ("support_email", BoundValue::Text(text_value(value))),
        "supportPhone" => ("support_phone", BoundValue::Text(text_value(value))),
        "contactEmail" => ("contact_email", BoundValue::Text(text_value(value))),
        "contactPhone" => ("contact_phone", BoundValue::Text(text_value(value))),
        "legalName" => ("legal_name", BoundValue::Text(text_value(value))),
        "taxId" => ("tax_id", BoundValue::Text(text_value(value))),
        "registrationNo" => ("registration_no", BoundValue::Text(text_value(value))),
        "businessCategory" => ("business_category", BoundValue::Text(text_value(value))),
        "riskTier" => ("risk_tier", BoundValue::Enum(text_value(value), "RiskTier")),
        "kybStatus" => (
            "kyb_status",
            BoundValue::Enum(text_value(value), "KybStatus"),
        ),
        "commissionReceivableCeiling" => (
            "commission_receivable_ceiling",
            BoundValue::Decimal(decimal_value(value)?),
        ),
        "negativeBalanceCeiling" => (
            "negative_balance_ceiling",
            BoundValue::Decimal(decimal_value(value)?),
        ),
        "payoutBankDetailsJson" => (
            "payout_bank_details_json",
            BoundValue::Json(if value.is_null() {
                None
            } else {
                Some(value.clone())
            }),
        ),
        other => {
            return Err(GovExecError::invalid(
                "MERCHANT_PATCH_FIELD_FORBIDDEN",
                format!("The field '{other}' cannot be edited through an approval"),
            ))
        }
    };
    Ok(assignment)
}

/// A value bound into a dynamic `SET`/`INSERT` list.
pub enum BoundValue {
    Text(Option<String>),
    Enum(Option<String>, &'static str),
    Decimal(Option<Decimal>),
    Int(Option<i32>),
    Bool(Option<bool>),
    Uuid(Option<Uuid>),
    Date(Option<NaiveDateTime>),
    DateOnly(Option<NaiveDate>),
    Json(Option<Value>),
}

/// Push `column = $n[, …]` assignments (column names are static whitelist entries).
pub fn push_assignments(builder: &mut QueryBuilder<Postgres>, assignments: &[(&str, BoundValue)]) {
    let mut separated = builder.separated(", ");
    for (column, value) in assignments {
        separated.push(*column);
        separated.push_unseparated(" = ");
        match value {
            BoundValue::Text(value) => {
                separated.push_bind_unseparated(value.clone());
            }
            BoundValue::Enum(value, type_name) => {
                separated.push_bind_unseparated(value.clone());
                separated.push_unseparated(format!("::\"{type_name}\""));
            }
            BoundValue::Decimal(value) => {
                separated.push_bind_unseparated(*value);
            }
            BoundValue::Int(value) => {
                separated.push_bind_unseparated(*value);
            }
            BoundValue::Bool(value) => {
                separated.push_bind_unseparated(*value);
            }
            BoundValue::Uuid(value) => {
                separated.push_bind_unseparated(*value);
            }
            BoundValue::Date(value) => {
                separated.push_bind_unseparated(*value);
            }
            BoundValue::DateOnly(value) => {
                separated.push_bind_unseparated(*value);
            }
            BoundValue::Json(value) => {
                separated.push_bind_unseparated(value.clone());
                separated.push_unseparated("::jsonb");
            }
        }
    }
}

fn text_value(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

fn decimal_value(value: &Value) -> Result<Option<Decimal>, GovExecError> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) => text.trim().parse::<Decimal>().map(Some).map_err(|_| {
            GovExecError::invalid("MERCHANT_PATCH_INVALID", "A money value is invalid")
        }),
        Value::Number(number) => number
            .to_string()
            .parse::<Decimal>()
            .map(Some)
            .map_err(|_| {
                GovExecError::invalid("MERCHANT_PATCH_INVALID", "A money value is invalid")
            }),
        _ => Err(GovExecError::invalid(
            "MERCHANT_PATCH_INVALID",
            "A money value is invalid",
        )),
    }
}

/// `stringifyChangeValue`: `undefined` → null, a string as-is, everything else JSON text.
#[must_use]
pub fn stringify_change_value(value: Option<&Value>) -> Option<String> {
    match value {
        None => None,
        Some(Value::Null) => Some("null".to_owned()),
        Some(Value::String(text)) => Some(text.clone()),
        Some(other) => Some(other.to_string()),
    }
}

/// `payoutAccountHash` (`lib/joinRequestOnboarding.ts:37-46`).
#[must_use]
pub fn payout_account_hash(value: &Value) -> Option<String> {
    if !value.is_object() {
        return None;
    }
    let record = as_record(value);
    let account = ["iban", "accountNumber", "account", "account_number"]
        .iter()
        .find_map(|key| {
            record
                .get(*key)
                .map(|value| value_text(value).unwrap_or_default())
        })
        .unwrap_or_default();
    let account = account.trim();
    if account.is_empty() {
        return None;
    }
    let bank = ["bank", "bankName", "bank_name"]
        .iter()
        .find_map(|key| {
            record
                .get(*key)
                .map(|value| value_text(value).unwrap_or_default())
        })
        .unwrap_or_default();
    let bank = bank.trim();
    Some(pg_crypto::sha256_hex(
        format!(
            "payout-account:{}:{}",
            normalize_identity(bank),
            normalize_identity(account)
        )
        .as_bytes(),
    ))
}

/// `normalizeIdentity`: trim, drop whitespace and hyphens, upper-case.
fn normalize_identity(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '-')
        .flat_map(char::to_uppercase)
        .collect()
}

// ---------------------------------------------------------------------------------------------
// wallets, applications, POS terminals, users
// ---------------------------------------------------------------------------------------------

async fn execute_wallet(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let wallet_id = parse_subject_uuid(input, "WALLET_NOT_FOUND", "The wallet does not exist")?;
    let row = sqlx::query("SELECT id, status::text AS status FROM wallets WHERE id = $1::uuid")
        .bind(wallet_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(GovExecError::not_found(
            "WALLET_NOT_FOUND",
            "The wallet does not exist",
        ));
    };
    let status: String = row.try_get("status")?;
    let payload = as_record(&input.approval.payload_diff_json);
    let target = payload
        .get("toStatus")
        .or_else(|| payload.get("status"))
        .and_then(Value::as_str)
        .unwrap_or("ACTIVE")
        .trim()
        .to_ascii_uppercase();
    if target != "ACTIVE" {
        return Err(GovExecError::invalid(
            "WALLET_APPROVAL_PAYLOAD_INVALID",
            "Only a reactivation is executed through an approval",
        ));
    }
    if status == "ACTIVE" {
        return Ok(GovExecResult::executed_idempotent(wallet_id.to_string()));
    }
    if status != "FROZEN" {
        return Err(GovExecError::new(
            409,
            "WALLET_STATE_CHANGED",
            "The wallet is no longer frozen",
        )
        .with_details(json!({ "currentStatus": status })));
    }
    sqlx::query("UPDATE wallets SET status = 'ACTIVE', updated_at = $2 WHERE id = $1::uuid")
        .bind(wallet_id)
        .bind(input.now.naive_utc())
        .execute(&mut *connection)
        .await?;
    write_audit(
        connection,
        input,
        "WALLET_UNFROZEN",
        "WALLET",
        &wallet_id.to_string(),
        json!({ "status": status }),
        json!({ "status": "ACTIVE", "reason": payload.get("reason") }),
        Some(input.approval_id()),
    )
    .await?;
    Ok(GovExecResult::executed(wallet_id.to_string()).with_idempotent(false))
}

async fn execute_pos_terminal(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let terminal_id = parse_subject_uuid(
        input,
        "POS_TERMINAL_NOT_FOUND",
        "The POS terminal does not exist",
    )?;
    let row = sqlx::query("SELECT status::text AS status FROM pos_terminals WHERE id = $1::uuid")
        .bind(terminal_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(GovExecError::not_found(
            "POS_TERMINAL_NOT_FOUND",
            "The POS terminal does not exist",
        ));
    };
    let status: String = row.try_get("status")?;
    let payload = as_record(&input.approval.payload_diff_json);
    let target = payload
        .get("toStatus")
        .or_else(|| payload.get("status"))
        .and_then(Value::as_str)
        .unwrap_or("ACTIVE")
        .trim()
        .to_ascii_uppercase();
    if target != "ACTIVE" {
        return Err(GovExecError::invalid(
            "POS_TERMINAL_APPROVAL_PAYLOAD_INVALID",
            "Only a reactivation is executed through an approval",
        ));
    }
    if status == "ACTIVE" {
        return Ok(GovExecResult::executed_idempotent(terminal_id.to_string()));
    }
    if let Some(expected) = payload.get("fromStatus").and_then(Value::as_str) {
        if expected != status {
            return Err(GovExecError::new(
                409,
                "POS_TERMINAL_STATE_CHANGED",
                "The POS terminal changed after the approval was requested",
            )
            .with_details(json!({ "expected": expected, "currentStatus": status })));
        }
    }
    sqlx::query("UPDATE pos_terminals SET status = 'ACTIVE', updated_at = $2 WHERE id = $1::uuid")
        .bind(terminal_id)
        .bind(input.now.naive_utc())
        .execute(&mut *connection)
        .await?;
    write_audit(
        connection,
        input,
        "POS_TERMINAL_STATUS_CHANGED",
        "POS_TERMINAL",
        &terminal_id.to_string(),
        json!({ "status": status }),
        json!({ "status": "ACTIVE", "reason": payload.get("reason") }),
        Some(input.approval_id()),
    )
    .await?;
    Ok(GovExecResult::executed(terminal_id.to_string()).with_idempotent(false))
}

/// `stringListOrNull` for an application whitelist.
fn string_list_or_null(value: &Value) -> Result<Option<Vec<String>>, GovExecError> {
    if value.is_null() {
        return Ok(None);
    }
    let Some(items) = value.as_array() else {
        return Err(GovExecError::invalid(
            "APPLICATION_APPROVAL_PAYLOAD_INVALID",
            "A list of strings was expected",
        ));
    };
    let mut unique: Vec<String> = Vec::new();
    for item in items {
        let text = value_text(item).unwrap_or_default();
        if !unique.contains(&text) {
            unique.push(text);
        }
    }
    Ok(Some(unique))
}

async fn execute_application(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let application_id = parse_subject_uuid(
        input,
        "APPLICATION_NOT_FOUND",
        "The application does not exist",
    )?;
    let row = sqlx::query(
        "SELECT id, merchant_id, status::text AS status, updated_at, assigned_wallet_id,
                rail_whitelist, redirect_domain_allowlist, name, business_use_description,
                expected_monthly_volume
           FROM applications WHERE id = $1::uuid",
    )
    .bind(application_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Err(GovExecError::not_found(
            "APPLICATION_NOT_FOUND",
            "The application does not exist",
        ));
    };
    let merchant_id: Uuid = row.try_get("merchant_id")?;
    let status: String = row.try_get("status")?;
    let updated_at: Option<NaiveDateTime> = row.try_get("updated_at")?;
    let assigned_wallet_id: Uuid = row.try_get("assigned_wallet_id")?;
    let rail_whitelist: Option<Value> = row.try_get("rail_whitelist")?;
    let redirect_allowlist: Option<Value> = row.try_get("redirect_domain_allowlist")?;
    let name: String = row.try_get("name")?;
    let business_use_description: Option<String> = row.try_get("business_use_description")?;
    let expected_monthly_volume: Decimal = row.try_get("expected_monthly_volume")?;

    let payload = as_record(&input.approval.payload_diff_json);
    let now = input.now;
    let mut before = Map::new();
    let mut after = Map::new();
    let mut assignments: Vec<(&'static str, BoundValue)> = Vec::new();

    if let Some(expected) = payload.get("baseUpdatedAt").and_then(Value::as_str) {
        let current = updated_at.map(iso_naive);
        if let Some(current) = current {
            if current != expected {
                return Err(GovExecError::new(
                    409,
                    "APPLICATION_STATE_CHANGED",
                    "The application changed after the approval was requested",
                )
                .with_details(json!({ "expected": expected, "current": current })));
            }
        }
    }
    if let Some(expected) = payload.get("fromStatus").and_then(Value::as_str) {
        if expected != status {
            return Err(GovExecError::new(
                409,
                "APPLICATION_STATE_CHANGED",
                "The application status changed after the approval was requested",
            )
            .with_details(json!({ "expected": expected, "currentStatus": status })));
        }
    }

    if let Some(target) = payload.get("status").and_then(Value::as_str) {
        if !target.eq_ignore_ascii_case("ACTIVE") {
            return Err(GovExecError::invalid(
                "APPLICATION_APPROVAL_PAYLOAD_INVALID",
                "Only a reactivation is executed through an approval",
            ));
        }
        if status != "ACTIVE" {
            if status != "SUSPENDED" {
                return Err(GovExecError::new(
                    409,
                    "APPLICATION_STATE_CHANGED",
                    "Only a suspended application can be reactivated",
                )
                .with_details(json!({ "currentStatus": status })));
            }
            assignments.push((
                "status",
                BoundValue::Enum(Some("ACTIVE".to_owned()), "ApplicationStatus"),
            ));
            before.insert("status".to_owned(), json!(status));
            after.insert("status".to_owned(), json!("ACTIVE"));
        }
    }

    if let Some(wallet_value) = payload.get("assignedWalletId") {
        if !wallet_value.is_null() {
            let wallet_id = wallet_value
                .as_str()
                .and_then(|value| Uuid::parse_str(value).ok())
                .ok_or_else(|| {
                    GovExecError::not_found(
                        "WALLET_NOT_FOUND",
                        "The wallet does not exist for this merchant",
                    )
                })?;
            let wallet = sqlx::query(
                "SELECT id, merchant_id, currency::text AS currency, status::text AS status
                   FROM wallets WHERE id = $1::uuid",
            )
            .bind(wallet_id)
            .fetch_optional(&mut *connection)
            .await?;
            let Some(wallet) = wallet else {
                return Err(GovExecError::not_found(
                    "WALLET_NOT_FOUND",
                    "The wallet does not exist for this merchant",
                ));
            };
            if wallet.try_get::<Uuid, _>("merchant_id")? != merchant_id {
                return Err(GovExecError::not_found(
                    "WALLET_NOT_FOUND",
                    "The wallet does not exist for this merchant",
                ));
            }
            let current_wallet = sqlx::query(
                "SELECT id, currency::text AS currency FROM wallets WHERE id = $1::uuid",
            )
            .bind(assigned_wallet_id)
            .fetch_optional(&mut *connection)
            .await?;
            if let Some(current_wallet) = current_wallet {
                let current_currency: String = current_wallet.try_get("currency")?;
                let new_currency: String = wallet.try_get("currency")?;
                if current_currency != new_currency {
                    return Err(GovExecError::conflict(
                        "WALLET_CURRENCY_MISMATCH",
                        "The new wallet must use the same currency as the current one",
                    ));
                }
            }
            let wallet_status: String = wallet.try_get("status")?;
            if wallet_status != "ACTIVE" {
                return Err(GovExecError::conflict(
                    "WALLET_NOT_ACTIVE",
                    "The application can only be assigned to an active wallet",
                ));
            }
            if wallet_id != assigned_wallet_id {
                assignments.push(("assigned_wallet_id", BoundValue::Uuid(Some(wallet_id))));
                before.insert(
                    "assignedWalletId".to_owned(),
                    json!(assigned_wallet_id.to_string()),
                );
                after.insert("assignedWalletId".to_owned(), json!(wallet_id.to_string()));
            }
        }
    }

    if payload.contains_key("railWhitelist") {
        let rails = string_list_or_null(payload.get("railWhitelist").unwrap_or(&Value::Null))?;
        if let Some(rails) = rails.as_ref() {
            if !rails.is_empty() {
                let known: Vec<String> =
                    sqlx::query_scalar("SELECT code FROM rails WHERE code = ANY($1::text[])")
                        .bind(rails)
                        .fetch_all(&mut *connection)
                        .await?;
                let unknown: Vec<&String> =
                    rails.iter().filter(|code| !known.contains(code)).collect();
                if !unknown.is_empty() {
                    return Err(GovExecError::new(
                        409,
                        "RAIL_NOT_FOUND",
                        "The rail whitelist contains an unknown rail",
                    )
                    .with_details(json!({ "unknown": unknown })));
                }
            }
        }
        assignments.push((
            "rail_whitelist",
            BoundValue::Json(rails.as_ref().map(|rails| json!(rails))),
        ));
        before.insert(
            "railWhitelist".to_owned(),
            rail_whitelist.unwrap_or(Value::Null),
        );
        after.insert(
            "railWhitelist".to_owned(),
            rails.as_ref().map_or(Value::Null, |rails| json!(rails)),
        );
    }
    if payload.contains_key("redirectDomainAllowlist") {
        let domains = string_list_or_null(
            payload
                .get("redirectDomainAllowlist")
                .unwrap_or(&Value::Null),
        )?
        .unwrap_or_default();
        assignments.push((
            "redirect_domain_allowlist",
            BoundValue::Json(Some(json!(domains))),
        ));
        before.insert(
            "redirectDomainAllowlist".to_owned(),
            redirect_allowlist.unwrap_or(Value::Null),
        );
        after.insert("redirectDomainAllowlist".to_owned(), json!(domains));
    }
    for field in ["name", "businessUseDescription"] {
        let Some(value) = payload.get(field).and_then(Value::as_str) else {
            continue;
        };
        let current = if field == "name" {
            Some(name.clone())
        } else {
            business_use_description.clone()
        };
        if current.as_deref() == Some(value) {
            continue;
        }
        let (column, before_key) = if field == "name" {
            ("name", "name")
        } else {
            ("business_use_description", "businessUseDescription")
        };
        assignments.push((column, BoundValue::Text(Some(value.to_owned()))));
        before.insert(
            before_key.to_owned(),
            current.map_or(Value::Null, Value::String),
        );
        after.insert(before_key.to_owned(), json!(value));
    }
    if let Some(value) = payload.get("expectedMonthlyVolume").and_then(Value::as_str) {
        let parsed = value.parse::<Decimal>().map_err(|_| {
            GovExecError::invalid(
                "APPLICATION_APPROVAL_PAYLOAD_INVALID",
                "expectedMonthlyVolume must be a decimal",
            )
        })?;
        let rounded = money_fixed_4(parsed);
        assignments.push((
            "expected_monthly_volume",
            BoundValue::Decimal(Some(parsed.round_dp_with_strategy(
                4,
                rust_decimal::RoundingStrategy::MidpointAwayFromZero,
            ))),
        ));
        before.insert(
            "expectedMonthlyVolume".to_owned(),
            json!(money_fixed_4(expected_monthly_volume)),
        );
        after.insert("expectedMonthlyVolume".to_owned(), json!(rounded));
    }

    if assignments.is_empty() {
        return Ok(GovExecResult::executed_idempotent(
            application_id.to_string(),
        ));
    }
    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new("UPDATE applications SET ");
    push_assignments(&mut builder, &assignments);
    builder.push(", updated_at = ");
    builder.push_bind(now.naive_utc());
    builder.push(" WHERE id = ");
    builder.push_bind(application_id);
    builder.build().execute(&mut *connection).await?;

    let action = if assignments.iter().any(|(column, _)| *column == "status") {
        "APPLICATION_REACTIVATED"
    } else {
        "APPLICATION_UPDATED"
    };
    let mut after_object = after;
    after_object.insert(
        "reason".to_owned(),
        payload.get("reason").cloned().unwrap_or(Value::Null),
    );
    write_audit(
        connection,
        input,
        action,
        "APPLICATION",
        &application_id.to_string(),
        Value::Object(before),
        Value::Object(after_object),
        Some(input.approval_id()),
    )
    .await?;
    Ok(GovExecResult::executed(application_id.to_string()).with_idempotent(false))
}

/// Canonical JSON text with object keys sorted recursively, so the fingerprint does not depend
/// on key order (`preserve_order` is on, and jsonb normalises keys differently than callers).
fn canonical_json(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(key.clone()).to_string());
                out.push(':');
                if let Some(entry) = map.get(key) {
                    canonical_json(entry, out);
                }
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                canonical_json(item, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// The optimistic-concurrency version of a staff user's governed state.
///
/// `users` has no `version` column, so the version is a stable 31-bit FNV-1a fingerprint of the
/// fields a USER approval governs (role, status, authorities map and the maker/checker flags).
/// It is always `>= 1`, is exposed as `version` on the admin user projection, sent back by the UI
/// as `baseVersion`, stored in `approval_requests.base_version`, and re-checked by the executor:
/// any change to the governed state between proposal and approval yields `409`.
#[must_use]
pub fn user_state_version(
    role: &str,
    status: &str,
    authorities_map: &Value,
    is_maker: bool,
    is_checker: bool,
    mfa_required: bool,
) -> i32 {
    let mut text = String::new();
    text.push_str(role);
    text.push('|');
    text.push_str(status);
    text.push('|');
    canonical_json(authorities_map, &mut text);
    text.push('|');
    text.push(if is_maker { '1' } else { '0' });
    text.push(if is_checker { '1' } else { '0' });
    text.push('|');
    text.push(if mfa_required { '1' } else { '0' });
    let mut hash: u32 = 0x811c_9dc5;
    for byte in text.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    let folded = i32::try_from(hash & 0x7fff_ffff).unwrap_or(i32::MAX);
    folded.max(1)
}

/// The governed-state fingerprint including the two access layers.
///
/// The role ids, direct grants and deny overrides are sorted before hashing so the version does
/// not depend on insertion or query order.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn user_state_version_with_roles(
    role: &str,
    status: &str,
    authorities_map: &Value,
    is_maker: bool,
    is_checker: bool,
    mfa_required: bool,
    role_ids: &[String],
    direct_authorities: &[String],
    denied_authorities: &[String],
) -> i32 {
    let mut text = String::new();
    text.push_str(role);
    text.push('|');
    text.push_str(status);
    text.push('|');
    canonical_json(authorities_map, &mut text);
    text.push('|');
    text.push(if is_maker { '1' } else { '0' });
    text.push(if is_checker { '1' } else { '0' });
    text.push('|');
    text.push(if mfa_required { '1' } else { '0' });
    for (label, list) in [
        ("|roles|", role_ids),
        ("|direct|", direct_authorities),
        ("|denied|", denied_authorities),
    ] {
        text.push_str(label);
        let mut sorted = list.to_vec();
        sorted.sort();
        sorted.dedup();
        text.push_str(&sorted.join(","));
    }
    let mut hash: u32 = 0x811c_9dc5;
    for byte in text.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    let folded = i32::try_from(hash & 0x7fff_ffff).unwrap_or(i32::MAX);
    folded.max(1)
}

fn payload_string_list(
    payload: &Map<String, Value>,
    key: &str,
) -> Result<Option<Vec<String>>, GovExecError> {
    let Some(value) = payload.get(key) else {
        return Ok(None);
    };
    let Value::Array(items) = value else {
        return Err(GovExecError::conflict(
            "USER_APPROVAL_INVALID",
            format!("'{key}' must be an array of strings"),
        ));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str() else {
            return Err(GovExecError::conflict(
                "USER_APPROVAL_INVALID",
                format!("'{key}' must be an array of strings"),
            ));
        };
        out.push(text.to_owned());
    }
    Ok(Some(out))
}

/// `409 USER_VERSION_CONFLICT` when the approval carries a base version that no longer matches.
pub fn assert_user_version(current: i32, base_version: Option<i32>) -> Result<(), GovExecError> {
    let Some(expected) = base_version else {
        return Ok(());
    };
    if expected != current {
        return Err(GovExecError::new(
            409,
            "USER_VERSION_CONFLICT",
            "The user changed after this approval was proposed",
        )
        .with_details(json!({ "baseVersion": expected, "currentVersion": current })));
    }
    Ok(())
}

async fn execute_user(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let user_id = parse_subject_uuid(input, "USER_NOT_FOUND", "The user does not exist")?;
    let row = sqlx::query(
        "SELECT role::text AS role, authorities_map, is_maker, is_checker, status::text AS status,
                password_hash, mfa_required, phone, email
           FROM users WHERE id = $1::uuid
          FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Err(GovExecError::not_found(
            "USER_NOT_FOUND",
            "The user does not exist",
        ));
    };
    let base_version: Option<i32> =
        sqlx::query_scalar("SELECT base_version FROM approval_requests WHERE id = $1::uuid")
            .bind(input.approval_id())
            .fetch_optional(&mut *connection)
            .await?
            .flatten();
    let role_uuids = crate::access_roles::assigned_role_ids(connection, user_id).await?;
    let role_ids: Vec<String> = role_uuids.iter().map(Uuid::to_string).collect();
    let (direct_authorities, denied_authorities) =
        crate::access_roles::direct_and_denied(connection, user_id).await?;
    let current_version = user_state_version_with_roles(
        &row.try_get::<String, _>("role")?,
        &row.try_get::<String, _>("status")?,
        &row.try_get::<Option<Value>, _>("authorities_map")?
            .unwrap_or(Value::Null),
        row.try_get::<bool, _>("is_maker")?,
        row.try_get::<bool, _>("is_checker")?,
        row.try_get::<bool, _>("mfa_required")?,
        &role_ids,
        &direct_authorities,
        &denied_authorities,
    );
    assert_user_version(current_version, base_version)?;
    if input.checker_user_id == user_id.to_string() {
        return Err(GovExecError::conflict(
            "APPROVAL_SELF_CHANGE",
            "A user cannot approve a change to their own account",
        ));
    }
    let payload = as_record(&input.approval.payload_diff_json);
    let rbac_role_ids = payload_string_list(payload, "roleIds")?;
    let rbac_direct = payload_string_list(payload, "directAuthorities")?;
    let rbac_denied = payload_string_list(payload, "deniedAuthorities")?;
    let has_rbac = rbac_role_ids.is_some() || rbac_direct.is_some() || rbac_denied.is_some();
    let authorities = payload
        .get("authoritiesMap")
        .or_else(|| payload.get("authorities_map"));
    let role = payload.get("role");
    let mut assignments: Vec<(&'static str, BoundValue)> = Vec::new();
    let mut before = Map::new();
    let mut after = Map::new();
    before.insert(
        "role".to_owned(),
        row.try_get::<String, _>("role").map(Value::String)?,
    );
    before.insert(
        "authoritiesMap".to_owned(),
        row.try_get::<Option<Value>, _>("authorities_map")?
            .unwrap_or(Value::Null),
    );
    before.insert(
        "isMaker".to_owned(),
        json!(row.try_get::<bool, _>("is_maker")?),
    );
    before.insert(
        "isChecker".to_owned(),
        json!(row.try_get::<bool, _>("is_checker")?),
    );
    before.insert(
        "status".to_owned(),
        row.try_get::<String, _>("status").map(Value::String)?,
    );
    before.insert(
        "mfaRequired".to_owned(),
        json!(row.try_get::<bool, _>("mfa_required")?),
    );
    if has_rbac {
        before.insert("roleIds".to_owned(), json!(role_ids));
        before.insert("directAuthorities".to_owned(), json!(direct_authorities));
        before.insert("deniedAuthorities".to_owned(), json!(denied_authorities));
    }

    if let Some(authorities) = authorities {
        if !has_rbac {
            assignments.push((
                "authorities_map",
                BoundValue::Json(Some(authorities.clone())),
            ));
        }
    }
    if let Some(role) = role.and_then(Value::as_str) {
        assignments.push(("role", BoundValue::Enum(Some(role.to_owned()), "UserRole")));
    }
    if let Some(is_maker) = payload.get("isMaker").and_then(Value::as_bool) {
        assignments.push(("is_maker", BoundValue::Bool(Some(is_maker))));
    }
    if let Some(is_checker) = payload.get("isChecker").and_then(Value::as_bool) {
        assignments.push(("is_checker", BoundValue::Bool(Some(is_checker))));
    }
    if let Some(mfa_required) = payload.get("mfaRequired").and_then(Value::as_bool) {
        assignments.push(("mfa_required", BoundValue::Bool(Some(mfa_required))));
    }
    if let Some(status) = payload.get("status").and_then(Value::as_str) {
        if status == "ACTIVE" {
            // The invitee must have set their own password and have a deliverable e-mail
            // (email is the primary MFA channel; a phone adds SMS as a second channel).
            let password_hash: Option<String> = row.try_get("password_hash")?;
            let mfa_required: bool = row.try_get("mfa_required")?;
            let email: String = row.try_get("email")?;
            let deliverable_email = email.contains('@')
                && !email.contains("***")
                && !email.ends_with("@pending.payment-gateway.local")
                && !email.ends_with("@invited.payment-gateway.local");
            if password_hash.is_none() || (mfa_required && !deliverable_email) {
                return Err(GovExecError::conflict(
                    "USER_INVITATION_PENDING",
                    "The invitee has not accepted the invitation yet (no password or deliverable e-mail set by the user)",
                ));
            }
        }
        assignments.push((
            "status",
            BoundValue::Enum(Some(status.to_owned()), "UserStatus"),
        ));
    }
    if !has_rbac && assignments.is_empty() {
        return Err(GovExecError::conflict(
            "USER_APPROVAL_NO_FIELDS",
            "The approval carries no authorities map, role, maker/checker flag, MFA requirement or status change",
        ));
    }
    if let Some(role_ids) = rbac_role_ids.as_ref() {
        let mut parsed = Vec::with_capacity(role_ids.len());
        for role_id in role_ids {
            parsed.push(Uuid::parse_str(role_id).map_err(|_| {
                GovExecError::conflict(
                    "USER_APPROVAL_INVALID",
                    "Every assigned role id must be a UUID",
                )
                .with_details(json!({ "roleId": role_id }))
            })?);
        }
        crate::access_roles::replace_user_roles(
            connection,
            user_id,
            &parsed,
            Some(input.checker_uuid()?),
            input.now,
        )
        .await?;
    }
    if rbac_direct.is_some() || rbac_denied.is_some() {
        crate::access_roles::set_overrides(
            connection,
            user_id,
            rbac_direct.as_deref(),
            rbac_denied.as_deref(),
            input.now,
        )
        .await?;
    }
    if !assignments.is_empty() {
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new("UPDATE users SET ");
        push_assignments(&mut builder, &assignments);
        builder.push(", updated_at = ");
        builder.push_bind(input.now.naive_utc());
        builder.push(" WHERE id = ");
        builder.push_bind(user_id);
        builder.build().execute(&mut *connection).await?;
    }
    // Any executed USER approval changes access/status/mfa/maker-checker: cut off existing
    // access sessions at this instant and revoke every refresh family of the user so a new
    // login is required under the new access state.
    sqlx::query("UPDATE users SET sessions_invalid_before = $2 WHERE id = $1::uuid")
        .bind(user_id)
        .bind(input.now)
        .execute(&mut *connection)
        .await?;
    sqlx::query(
        "UPDATE refresh_token_families SET revoked = TRUE, updated_at = $2
          WHERE user_id = $1::uuid AND revoked = FALSE",
    )
    .bind(user_id)
    .bind(input.now.naive_utc())
    .execute(&mut *connection)
    .await?;
    if has_rbac {
        crate::access_roles::materialize_user(connection, user_id, input.now).await?;
        let new_role_ids: Vec<String> = crate::access_roles::assigned_role_ids(connection, user_id)
            .await?
            .into_iter()
            .map(|id| id.to_string())
            .collect();
        let (new_direct, new_denied) =
            crate::access_roles::direct_and_denied(connection, user_id).await?;
        after.insert("roleIds".to_owned(), json!(new_role_ids));
        after.insert("directAuthorities".to_owned(), json!(new_direct));
        after.insert("deniedAuthorities".to_owned(), json!(new_denied));
    }

    let updated = sqlx::query(
        "SELECT role::text AS role, authorities_map, is_maker, is_checker, status::text AS status,
                mfa_required
           FROM users WHERE id = $1::uuid",
    )
    .bind(user_id)
    .fetch_one(&mut *connection)
    .await?;
    after.insert(
        "role".to_owned(),
        updated.try_get::<String, _>("role").map(Value::String)?,
    );
    after.insert(
        "authoritiesMap".to_owned(),
        updated
            .try_get::<Option<Value>, _>("authorities_map")?
            .unwrap_or(Value::Null),
    );
    after.insert(
        "isMaker".to_owned(),
        json!(updated.try_get::<bool, _>("is_maker")?),
    );
    after.insert(
        "isChecker".to_owned(),
        json!(updated.try_get::<bool, _>("is_checker")?),
    );
    after.insert(
        "status".to_owned(),
        updated.try_get::<String, _>("status").map(Value::String)?,
    );
    after.insert(
        "mfaRequired".to_owned(),
        json!(updated.try_get::<bool, _>("mfa_required")?),
    );
    write_audit(
        connection,
        input,
        "USER_AUTHORITY_UPDATED",
        "USER",
        &user_id.to_string(),
        Value::Object(before),
        Value::Object(after),
        Some(input.approval_id()),
    )
    .await?;
    Ok(GovExecResult::executed(user_id.to_string()).with_idempotent(false))
}

// ---------------------------------------------------------------------------------------------
// join requests
// ---------------------------------------------------------------------------------------------

/// `nextKybReviewAt` (UTC month addition).
///
/// JavaScript's `setUTCMonth` **overflows** an absent day (31 January + one month is 3 March), so
/// this adds whole calendar months and then the original day offset, which reproduces the overflow
/// rather than clamping to the last day of the month.
#[must_use]
pub fn next_kyb_review_at(
    risk_tier: Option<&str>,
    from: DateTime<Utc>,
    months: u32,
) -> DateTime<Utc> {
    use chrono::Datelike;
    let _ = risk_tier;
    let month0 = i64::from(from.month0()) + i64::from(months);
    let target_year = from.year() + i32::try_from(month0 / 12).unwrap_or(0);
    let target_month = u32::try_from(month0 % 12).unwrap_or(0) + 1;
    let Some(first) = NaiveDate::from_ymd_opt(target_year, target_month, 1) else {
        return from;
    };
    let target = first.and_hms_opt(0, 0, 0).unwrap_or_default()
        + chrono::Duration::days(i64::from(from.day()) - 1);
    let delta = target.date() - from.date_naive();
    from + delta
}

/// `parseKybRefreshPolicy`: the month count of the tier, defaulting like the TS.
fn kyb_refresh_months(policy: Option<&Value>, risk_tier: Option<&str>) -> u32 {
    let record = policy.map(as_record);
    let default_for = |standard: u32, low: u32, high: u32| {
        let tier = risk_tier.unwrap_or("STANDARD").to_ascii_uppercase();
        match tier.as_str() {
            "HIGH" => high,
            "LOW" => low,
            _ => standard,
        }
    };
    let read = |camel: &str, snake: &str, fallback: u32| -> u32 {
        record
            .and_then(|record| record.get(camel).or_else(|| record.get(snake)))
            .and_then(|value| {
                value.as_u64().or_else(|| {
                    value
                        .as_str()
                        .and_then(|text| text.trim().parse::<u64>().ok())
                })
            })
            .filter(|value| *value > 0)
            .map(|value| value.min(u64::from(u32::MAX)) as u32)
            .unwrap_or(fallback)
    };
    let standard = read("standardMonths", "standard_months", 24);
    let low = read("lowMonths", "low_months", 36);
    let high = read("highMonths", "high_months", 12);
    default_for(standard, low, high)
}

async fn execute_join_request(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let join_request_id = parse_subject_uuid(
        input,
        "JOIN_REQUEST_NOT_FOUND",
        "The join request does not exist",
    )?;
    let payload = as_record(&input.approval.payload_diff_json);
    let decision = payload
        .get("decision")
        .and_then(Value::as_str)
        .unwrap_or("APPROVED")
        .trim()
        .to_ascii_uppercase();
    let reason_code = payload.get("reasonCode").and_then(Value::as_str);
    let notes = payload.get("notes").and_then(Value::as_str);

    let join_request = sqlx::query(
        "SELECT id, merchant_id, status::text AS status, proposed_risk_tier::text AS proposed_risk_tier
           FROM join_requests WHERE id = $1::uuid FOR UPDATE",
    )
    .bind(join_request_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(join_request) = join_request else {
        return Err(GovExecError::not_found(
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        ));
    };
    let merchant_id: Uuid = join_request.try_get("merchant_id")?;
    let join_status: String = join_request.try_get("status")?;
    let join_tier: String = join_request.try_get("proposed_risk_tier")?;
    let merchant = sqlx::query(
        "SELECT id, status::text AS status, kyb_status::text AS kyb_status,
                risk_tier::text AS risk_tier, version
           FROM merchants WHERE id = $1::uuid FOR UPDATE",
    )
    .bind(merchant_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(merchant) = merchant else {
        return Err(GovExecError::not_found(
            "MERCHANT_NOT_FOUND",
            "The merchant does not exist",
        ));
    };
    let merchant_status: String = merchant.try_get("status")?;
    let merchant_kyb: String = merchant.try_get("kyb_status")?;
    let merchant_tier: String = merchant.try_get("risk_tier")?;
    let merchant_version: i32 = merchant.try_get("version")?;

    if decision == "REJECTED" {
        if join_status == "REJECTED" {
            return Ok(GovExecResult::executed_idempotent(
                join_request_id.to_string(),
            ));
        }
        if !matches!(
            join_status.as_str(),
            "SUBMITTED" | "IN_REVIEW" | "INFO_REQUESTED" | "PENDING_CHECKER"
        ) {
            return Err(GovExecError::conflict(
                "JOIN_REQUEST_NOT_APPROVABLE",
                format!("The join request is '{join_status}' and cannot be rejected"),
            ));
        }
        let updated = sqlx::query(
            "UPDATE join_requests
                SET status = 'REJECTED', decision = 'REJECTED', decision_reason_code = $2,
                    decision_notes = $3, updated_at = $4
              WHERE id = $1::uuid AND status = $5::\"JoinRequestStatus\"",
        )
        .bind(join_request_id)
        .bind(reason_code)
        .bind(notes)
        .bind(input.now.naive_utc())
        .bind(&join_status)
        .execute(&mut *connection)
        .await?
        .rows_affected();
        if updated == 0 {
            return Err(GovExecError::conflict(
                "JOIN_REQUEST_NOT_APPROVABLE",
                "The join request state changed before rejection could be applied",
            ));
        }
        let next_merchant_status = if merchant_status == "PENDING" {
            "REJECTED"
        } else {
            merchant_status.as_str()
        };
        let next_kyb = if matches!(merchant_kyb.as_str(), "PENDING" | "UNVERIFIED") {
            "REJECTED"
        } else {
            merchant_kyb.as_str()
        };
        sqlx::query(
            "UPDATE merchants
                SET status = $2::\"MerchantStatus\", kyb_status = $3::\"KybStatus\",
                    version = $4, updated_at = $5
              WHERE id = $1::uuid",
        )
        .bind(merchant_id)
        .bind(next_merchant_status)
        .bind(next_kyb)
        .bind(merchant_version + 1)
        .bind(input.now.naive_utc())
        .execute(&mut *connection)
        .await?;
        write_audit(
            connection,
            input,
            "JOIN_REQUEST_REJECTED",
            "JOIN_REQUEST",
            &join_request_id.to_string(),
            json!({ "status": join_status, "merchantStatus": merchant_status }),
            json!({
                "status": "REJECTED",
                "merchantStatus": next_merchant_status,
                "reasonCode": reason_code,
            }),
            Some(input.approval_id()),
        )
        .await?;
        return Ok(GovExecResult::executed(join_request_id.to_string()).with_idempotent(false));
    }
    if decision != "APPROVED" {
        return Err(GovExecError::conflict(
            "JOIN_REQUEST_NOT_APPROVABLE",
            format!("The join request approval carries a '{decision}' decision, so it cannot be executed"),
        ));
    }
    if join_status == "APPROVED" && merchant_status == "ACTIVE" {
        return Ok(GovExecResult::executed_idempotent(
            join_request_id.to_string(),
        ));
    }
    if !matches!(
        join_status.as_str(),
        "SUBMITTED" | "IN_REVIEW" | "INFO_REQUESTED" | "PENDING_CHECKER"
    ) {
        return Err(GovExecError::conflict(
            "JOIN_REQUEST_NOT_APPROVABLE",
            format!("The join request is '{join_status}' and cannot be approved"),
        ));
    }
    if merchant_status != "PENDING" {
        return Err(GovExecError::conflict(
            "JOIN_REQUEST_NOT_APPROVABLE",
            format!(
                "The merchant is '{merchant_status}' and cannot be activated by a join request"
            ),
        ));
    }
    let proposed = payload
        .get("proposedRiskTier")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let risk_tier = proposed.unwrap_or_else(|| {
        if !join_tier.is_empty() {
            join_tier.clone()
        } else {
            merchant_tier.clone()
        }
    });
    let activated_at = input.now;
    let setting = sqlx::query_scalar::<_, Value>(
        "SELECT value_json FROM platform_settings
          WHERE key = 'kyb.refresh_policy' ORDER BY version DESC LIMIT 1",
    )
    .fetch_optional(&mut *connection)
    .await?;
    let months = kyb_refresh_months(setting.as_ref(), Some(risk_tier.as_str()));
    let next_review = next_kyb_review_at(Some(risk_tier.as_str()), activated_at, months);

    let join_updated = sqlx::query(
        "UPDATE join_requests
            SET status = 'APPROVED', decision = 'APPROVED', decision_reason_code = $2,
                decision_notes = $3, proposed_risk_tier = $4::\"RiskTier\", updated_at = $5
          WHERE id = $1::uuid AND status = $6::\"JoinRequestStatus\"",
    )
    .bind(join_request_id)
    .bind(reason_code)
    .bind(notes)
    .bind(&risk_tier)
    .bind(activated_at.naive_utc())
    .bind(&join_status)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if join_updated == 0 {
        return Err(GovExecError::conflict(
            "JOIN_REQUEST_NOT_APPROVABLE",
            "The join request state changed before approval could be applied",
        ));
    }
    let merchant_updated = sqlx::query(
        "UPDATE merchants
            SET status = 'ACTIVE', kyb_status = 'VERIFIED', risk_tier = $2::\"RiskTier\",
                activated_at = $3, next_kyb_review_at = $4, version = version + 1, updated_at = $5
          WHERE id = $1::uuid AND status = 'PENDING'::\"MerchantStatus\"",
    )
    .bind(merchant_id)
    .bind(&risk_tier)
    .bind(activated_at.naive_utc())
    .bind(next_review.naive_utc())
    .bind(activated_at.naive_utc())
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if merchant_updated == 0 {
        return Err(GovExecError::conflict(
            "JOIN_REQUEST_NOT_APPROVABLE",
            "The merchant state changed before approval could be applied",
        ));
    }

    // An approved merchant must never be left without a wallet.
    let wallet_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM wallets WHERE merchant_id = $1::uuid")
            .bind(merchant_id)
            .fetch_one(&mut *connection)
            .await?;
    if wallet_count == 0 {
        let gl_account_id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO gl_accounts (id, created_at, updated_at, account_type, owner_id, currency, shard_count)
             VALUES ($1::uuid, $2, $3, 'MERCHANT_WALLET', $4, 'LYD', 64)",
        )
        .bind(gl_account_id)
        .bind(activated_at.naive_utc())
        .bind(activated_at.naive_utc())
        .bind(merchant_id.to_string())
        .execute(&mut *connection)
        .await?;
        sqlx::query(
            "INSERT INTO wallets (id, created_at, updated_at, merchant_id, gl_account_id, currency, status)
             VALUES ($1::uuid, $2, $3, $4::uuid, $5::uuid, 'LYD', 'PENDING')",
        )
        .bind(pg_types::new_v7())
        .bind(activated_at.naive_utc())
        .bind(activated_at.naive_utc())
        .bind(merchant_id)
        .bind(gl_account_id)
        .execute(&mut *connection)
        .await?;
    }
    sqlx::query(
        "UPDATE wallets SET status = 'ACTIVE', updated_at = $2
          WHERE merchant_id = $1::uuid AND status = 'PENDING'::\"WalletStatus\"",
    )
    .bind(merchant_id)
    .bind(activated_at.naive_utc())
    .execute(&mut *connection)
    .await?;
    // Applications created while the merchant was PENDING become usable at approval.
    sqlx::query(
        "UPDATE applications SET status = 'ACTIVE', updated_at = $2
          WHERE merchant_id = $1::uuid AND status = 'PENDING'",
    )
    .bind(merchant_id)
    .bind(activated_at.naive_utc())
    .execute(&mut *connection)
    .await?;

    write_audit(
        connection,
        input,
        "JOIN_REQUEST_APPROVED",
        "JOIN_REQUEST",
        &join_request_id.to_string(),
        json!({ "status": join_status, "merchantStatus": merchant_status }),
        json!({
            "status": "APPROVED",
            "merchantId": merchant_id.to_string(),
            "merchantStatus": "ACTIVE",
            "kybStatus": "VERIFIED",
            "riskTier": risk_tier,
            "activatedAt": crate::support::iso_millis(activated_at),
        }),
        Some(input.approval_id()),
    )
    .await?;
    Ok(GovExecResult::executed(join_request_id.to_string()).with_idempotent(false))
}

// ---------------------------------------------------------------------------------------------
// beneficial owners (additive)
// ---------------------------------------------------------------------------------------------

async fn execute_beneficial_owner(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let payload = as_record(&input.approval.payload_diff_json);
    let action = payload
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("UPDATE")
        .trim()
        .to_ascii_uppercase();
    let now = input.now;
    match action.as_str() {
        "ADD" => {
            let merchant_id = payload
                .get("merchantId")
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
                .or_else(|| Uuid::parse_str(&input.approval.subject_id).ok())
                .ok_or_else(|| {
                    GovExecError::invalid(
                        "BENEFICIAL_OWNER_PAYLOAD_INVALID",
                        "merchantId must be a UUID",
                    )
                })?;
            let full_name = payload
                .get("fullName")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| {
                    GovExecError::invalid(
                        "BENEFICIAL_OWNER_PAYLOAD_INVALID",
                        "fullName is required",
                    )
                })?;
            let identity_number = payload
                .get("identityNumber")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| {
                    GovExecError::invalid(
                        "BENEFICIAL_OWNER_PAYLOAD_INVALID",
                        "identityNumber is required",
                    )
                })?;
            let vault =
                pg_crypto::Vault::new(pg_crypto::vault::EnvironmentKeyResolver::from_process_env());
            let national_id_ciphertext = vault
                .encrypt_secret(identity_number, "kyb-national-id")
                .map_err(|error| {
                GovExecError::new(
                    500,
                    "BENEFICIAL_OWNER_ENCRYPTION_FAILED",
                    format!("The national id could not be encrypted: {error}"),
                )
            })?;
            let national_id_hash = Some(pg_crypto::sha256_hex(
                format!("kyb-national-id:{}", normalize_identity(identity_number)).as_bytes(),
            ));
            let date_of_birth = payload
                .get("dateOfBirth")
                .and_then(Value::as_str)
                .and_then(parse_date)
                .unwrap_or_else(|| now.date_naive());
            let nationality = payload
                .get("nationality")
                .and_then(Value::as_str)
                .unwrap_or("LY")
                .trim()
                .to_ascii_uppercase();
            let ownership_percent = payload
                .get("ownershipPercent")
                .map(decimal_value)
                .transpose()?
                .flatten();
            let role = payload
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("OWNER")
                .to_owned();
            let pep_declared = payload
                .get("pepDeclared")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let owner_id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO beneficial_owners (id, created_at, updated_at, merchant_id, full_name_ar,
                                                full_name_en, national_id_ciphertext, national_id_hash,
                                                date_of_birth, nationality, ownership_percent, role,
                                                pep_declared, screening_status, active, valid_from)
                 VALUES ($1::uuid, $2, $3, $4::uuid, $5, $6, $7, $8, $9, $10, $11,
                         $12::\"BeneficialOwnerRole\", $13, 'NOT_SCREENED', true, $2)",
            )
            .bind(owner_id)
            .bind(now.naive_utc())
            .bind(now.naive_utc())
            .bind(merchant_id)
            .bind(full_name)
            .bind(payload.get("fullNameEn").and_then(Value::as_str))
            .bind(national_id_ciphertext)
            .bind(national_id_hash)
            .bind(date_of_birth)
            .bind(&nationality)
            .bind(ownership_percent)
            .bind(&role)
            .bind(pep_declared)
            .execute(&mut *connection)
            .await?;
            write_audit(
                connection,
                input,
                "BENEFICIAL_OWNER_ADDED",
                "BENEFICIAL_OWNER",
                &owner_id.to_string(),
                Value::Null,
                json!({
                    "merchantId": merchant_id.to_string(),
                    "role": role,
                    "ownershipPercent": ownership_percent.map(money_fixed_4),
                    "pepDeclared": pep_declared,
                }),
                Some(input.approval_id()),
            )
            .await?;
            Ok(GovExecResult::executed(owner_id.to_string()).with_idempotent(false))
        }
        "UPDATE" => {
            let owner_id = parse_owner_id(input)?;
            let row = sqlx::query(
                "SELECT active, role::text AS role, screening_status::text AS screening_status
                   FROM beneficial_owners WHERE id = $1::uuid",
            )
            .bind(owner_id)
            .fetch_optional(&mut *connection)
            .await?;
            let Some(row) = row else {
                return Err(GovExecError::not_found(
                    "BENEFICIAL_OWNER_NOT_FOUND",
                    "The beneficial owner does not exist",
                ));
            };
            let active: bool = row.try_get("active")?;
            if !active {
                return Err(GovExecError::conflict(
                    "BENEFICIAL_OWNER_INACTIVE",
                    "A deactivated beneficial owner can not be edited",
                ));
            }
            let old_role: String = row.try_get("role")?;
            let old_screening: String = row.try_get("screening_status")?;
            let mut assignments: Vec<(&'static str, BoundValue)> = Vec::new();
            let mut identity_changed = false;
            if let Some(name) = payload.get("fullName").and_then(Value::as_str) {
                assignments.push(("full_name_ar", BoundValue::Text(Some(name.to_owned()))));
                identity_changed = true;
            }
            if let Some(name) = payload.get("fullNameEn") {
                assignments.push(("full_name_en", BoundValue::Text(text_value(name))));
            }
            if let Some(identity) = payload.get("identityNumber").and_then(Value::as_str) {
                let vault = pg_crypto::Vault::new(
                    pg_crypto::vault::EnvironmentKeyResolver::from_process_env(),
                );
                let ciphertext =
                    vault
                        .encrypt_secret(identity, "kyb-national-id")
                        .map_err(|error| {
                            GovExecError::new(
                                500,
                                "BENEFICIAL_OWNER_ENCRYPTION_FAILED",
                                format!("The national id could not be encrypted: {error}"),
                            )
                        })?;
                assignments.push(("national_id_ciphertext", BoundValue::Text(Some(ciphertext))));
                assignments.push((
                    "national_id_hash",
                    BoundValue::Text(Some(pg_crypto::sha256_hex(
                        format!("kyb-national-id:{}", normalize_identity(identity)).as_bytes(),
                    ))),
                ));
                identity_changed = true;
            }
            if let Some(nationality) = payload.get("nationality").and_then(Value::as_str) {
                assignments.push((
                    "nationality",
                    BoundValue::Text(Some(nationality.trim().to_ascii_uppercase())),
                ));
                identity_changed = true;
            }
            if let Some(date) = payload
                .get("dateOfBirth")
                .and_then(Value::as_str)
                .and_then(parse_date)
            {
                assignments.push(("date_of_birth", BoundValue::DateOnly(Some(date))));
                identity_changed = true;
            }
            if payload.contains_key("ownershipPercent") {
                let percent =
                    decimal_value(payload.get("ownershipPercent").unwrap_or(&Value::Null))?;
                assignments.push(("ownership_percent", BoundValue::Decimal(percent)));
            }
            if let Some(role) = payload.get("role").and_then(Value::as_str) {
                assignments.push((
                    "role",
                    BoundValue::Enum(Some(role.to_owned()), "BeneficialOwnerRole"),
                ));
            }
            if let Some(pep) = payload.get("pepDeclared").and_then(Value::as_bool) {
                assignments.push(("pep_declared", BoundValue::Bool(Some(pep))));
                identity_changed = true;
            }
            if assignments.is_empty() {
                return Err(GovExecError::invalid(
                    "BENEFICIAL_OWNER_UPDATE_REQUIRED",
                    "At least one beneficial owner field is required",
                ));
            }
            if identity_changed {
                assignments.push((
                    "screening_status",
                    BoundValue::Enum(Some("NOT_SCREENED".to_owned()), "ScreeningStatus"),
                ));
            }
            let mut builder: QueryBuilder<Postgres> =
                QueryBuilder::new("UPDATE beneficial_owners SET ");
            push_assignments(&mut builder, &assignments);
            builder.push(", updated_at = ");
            builder.push_bind(now.naive_utc());
            builder.push(" WHERE id = ");
            builder.push_bind(owner_id);
            builder.build().execute(&mut *connection).await?;
            write_audit(
                connection,
                input,
                "BENEFICIAL_OWNER_UPDATED",
                "BENEFICIAL_OWNER",
                &owner_id.to_string(),
                json!({ "role": old_role, "screeningStatus": old_screening }),
                json!({ "changedFields": assignments.iter().map(|(column, _)| *column).collect::<Vec<_>>(), "screeningReset": identity_changed }),
                Some(input.approval_id()),
            )
            .await?;
            Ok(GovExecResult::executed(owner_id.to_string()).with_idempotent(false))
        }
        "DELETE" => {
            let owner_id = parse_owner_id(input)?;
            let changed = sqlx::query(
                "UPDATE beneficial_owners
                    SET active = false, valid_to = $2, updated_at = $2
                  WHERE id = $1::uuid AND active = true",
            )
            .bind(owner_id)
            .bind(now.naive_utc())
            .execute(&mut *connection)
            .await?
            .rows_affected();
            if changed == 0 {
                let exists: Option<Uuid> =
                    sqlx::query_scalar("SELECT id FROM beneficial_owners WHERE id = $1::uuid")
                        .bind(owner_id)
                        .fetch_optional(&mut *connection)
                        .await?;
                if exists.is_some() {
                    return Ok(GovExecResult::executed_idempotent(owner_id.to_string()));
                }
                return Err(GovExecError::not_found(
                    "BENEFICIAL_OWNER_NOT_FOUND",
                    "The beneficial owner does not exist",
                ));
            }
            write_audit(
                connection,
                input,
                "BENEFICIAL_OWNER_DEACTIVATED",
                "BENEFICIAL_OWNER",
                &owner_id.to_string(),
                json!({ "active": true }),
                json!({ "active": false }),
                Some(input.approval_id()),
            )
            .await?;
            Ok(GovExecResult::executed(owner_id.to_string()).with_idempotent(false))
        }
        other => Err(GovExecError::invalid(
            "BENEFICIAL_OWNER_PAYLOAD_INVALID",
            format!("The beneficial owner action '{other}' is not supported"),
        )),
    }
}

fn parse_owner_id(input: &ExecutionInput<'_>) -> Result<Uuid, GovExecError> {
    Uuid::parse_str(&input.approval.subject_id).map_err(|_| {
        GovExecError::not_found(
            "BENEFICIAL_OWNER_NOT_FOUND",
            "The beneficial owner does not exist",
        )
    })
}

// ---------------------------------------------------------------------------------------------
// commission profiles and velocity rules
// ---------------------------------------------------------------------------------------------

async fn execute_commission_profile(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    // A `CREATE` approval inserts a pre-allocated row; only a non-create payload is the
    // expire-in-place path below. Check the verb BEFORE looking up an existing row: a create
    // approval whose row does not exist yet must never be reported as "not found", and a create
    // payload whose row does exist must not expire it.
    if crate::catalog_create::is_create_payload(&input.approval.payload_diff_json) {
        return crate::catalog_create::create_commission_profile(connection, input).await;
    }
    let profile_id = parse_subject_uuid(
        input,
        "COMMISSION_PROFILE_NOT_FOUND",
        "The commission profile does not exist",
    )?;
    let existing =
        sqlx::query("SELECT id, effective_to FROM commission_profiles WHERE id = $1::uuid")
            .bind(profile_id)
            .fetch_optional(&mut *connection)
            .await?;
    let Some(existing) = existing else {
        return Err(GovExecError::not_found(
            "COMMISSION_PROFILE_NOT_FOUND",
            "The commission profile does not exist",
        ));
    };
    let before_effective_to: Option<NaiveDateTime> = existing.try_get("effective_to")?;
    let payload = as_record(&input.approval.payload_diff_json);
    let effective_to = payload
        .get("effectiveTo")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(parse_timestamp)
        .transpose()?
        .unwrap_or_else(|| input.now.naive_utc());
    sqlx::query(
        "UPDATE commission_profiles
            SET effective_to = $2, approval_request_id = $3::uuid, updated_at = $4
          WHERE id = $1::uuid",
    )
    .bind(profile_id)
    .bind(effective_to)
    .bind(input.approval_id())
    .bind(input.now.naive_utc())
    .execute(&mut *connection)
    .await?;
    write_audit(
        connection,
        input,
        "COMMISSION_PROFILE_EXPIRED",
        "COMMISSION_PROFILE",
        &profile_id.to_string(),
        json!({ "effectiveTo": before_effective_to.map(iso_naive) }),
        json!({ "effectiveTo": iso_naive(effective_to) }),
        Some(input.approval_id()),
    )
    .await?;
    Ok(GovExecResult::executed(profile_id.to_string()).with_idempotent(false))
}

async fn execute_velocity_rule(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    // `kind: CREATE` / `action: CREATE` is the creation branch; the deactivate path below stays
    // for every non-create payload (the existing expire/deactivate behaviour is unchanged).
    if crate::catalog_create::is_create_payload(&input.approval.payload_diff_json) {
        return crate::catalog_create::create_velocity_rule(connection, input).await;
    }
    let rule_id = parse_subject_uuid(
        input,
        "VELOCITY_RULE_NOT_FOUND",
        "The velocity rule does not exist",
    )?;
    let existing =
        sqlx::query("SELECT id, active, effective_to FROM velocity_rules WHERE id = $1::uuid")
            .bind(rule_id)
            .fetch_optional(&mut *connection)
            .await?;
    let Some(existing) = existing else {
        return Err(GovExecError::not_found(
            "VELOCITY_RULE_NOT_FOUND",
            "The velocity rule does not exist",
        ));
    };
    let active: bool = existing.try_get("active")?;
    let before_effective_to: Option<NaiveDateTime> = existing.try_get("effective_to")?;
    if !active {
        return Ok(GovExecResult::executed_idempotent(rule_id.to_string()));
    }
    let effective_to = input.now.naive_utc();
    sqlx::query(
        "UPDATE velocity_rules
            SET active = false, effective_to = $2, approval_request_id = $3::uuid, updated_at = $2
          WHERE id = $1::uuid",
    )
    .bind(rule_id)
    .bind(effective_to)
    .bind(input.approval_id())
    .execute(&mut *connection)
    .await?;
    write_audit(
        connection,
        input,
        "VELOCITY_RULE_DEACTIVATED",
        "VELOCITY_RULE",
        &rule_id.to_string(),
        json!({ "active": active, "effectiveTo": before_effective_to.map(iso_naive) }),
        json!({ "active": false, "effectiveTo": iso_naive(effective_to) }),
        Some(input.approval_id()),
    )
    .await?;
    Ok(GovExecResult::executed(rule_id.to_string()).with_idempotent(false))
}

// ---------------------------------------------------------------------------------------------
// small helpers
// ---------------------------------------------------------------------------------------------

fn parse_subject_uuid(
    input: &ExecutionInput<'_>,
    code: &str,
    message: &str,
) -> Result<Uuid, GovExecError> {
    Uuid::parse_str(&input.approval.subject_id).map_err(|_| GovExecError::not_found(code, message))
}

/// `Date.prototype.toISOString()` for a `timestamp(3)` column.
#[must_use]
pub fn iso_naive(value: NaiveDateTime) -> String {
    value.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

fn parse_date(value: &str) -> Option<NaiveDate> {
    if let Ok(parsed) = NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d") {
        return Some(parsed);
    }
    parse_timestamp(value).ok().map(|stamp| stamp.date())
}

/// Parse an ISO instant into the UTC naive form the `timestamp(3)` columns store.
pub fn parse_timestamp(value: &str) -> Result<NaiveDateTime, GovExecError> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value.trim()) {
        return Ok(parsed.with_timezone(&Utc).naive_utc());
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(value.trim(), format) {
            return Ok(parsed);
        }
    }
    if let Ok(date) = NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d") {
        return Ok(date.and_hms_opt(0, 0, 0).unwrap_or_default());
    }
    Err(GovExecError::invalid(
        "INVALID_EFFECTIVE_TO",
        "effectiveTo must be a valid date",
    ))
}

// `BoundValue` covers every SQL type the commerce handler binds.

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Execute;

    #[test]
    fn dynamic_assignments_bind_without_an_extra_separator() {
        let mut builder = QueryBuilder::<Postgres>::new("UPDATE users SET ");
        push_assignments(
            &mut builder,
            &[
                (
                    "role",
                    BoundValue::Enum(Some("OPERATOR".to_owned()), "UserRole"),
                ),
                ("mfa_required", BoundValue::Bool(Some(false))),
                (
                    "authorities_map",
                    BoundValue::Json(Some(json!(["user:read"]))),
                ),
            ],
        );
        let query = builder.build();
        let sql = query.sql().as_ref().to_owned();
        assert_eq!(
            sql,
            "UPDATE users SET role = $1::\"UserRole\", mfa_required = $2, authorities_map = $3::jsonb"
        );
        assert!(!sql.contains("=,"));
    }

    #[test]
    fn user_state_version_is_order_independent_and_change_sensitive() {
        let a = user_state_version(
            "OPERATOR",
            "ACTIVE",
            &json!({"b": ["x"], "a": true}),
            true,
            false,
            true,
        );
        let b = user_state_version(
            "OPERATOR",
            "ACTIVE",
            &json!({"a": true, "b": ["x"]}),
            true,
            false,
            true,
        );
        assert_eq!(a, b);
        assert!(a >= 1);
        assert_ne!(
            a,
            user_state_version(
                "OPERATOR",
                "ACTIVE",
                &json!({"a": true, "b": ["x"]}),
                true,
                true,
                true
            )
        );
        assert_ne!(
            a,
            user_state_version(
                "FINANCE",
                "ACTIVE",
                &json!({"a": true, "b": ["x"]}),
                true,
                false,
                true
            )
        );
        assert_ne!(
            a,
            user_state_version(
                "OPERATOR",
                "ACTIVE",
                &json!({"a": true, "b": ["x"]}),
                true,
                false,
                false
            )
        );
        assert!(assert_user_version(a, None).is_ok());
        assert!(assert_user_version(a, Some(a)).is_ok());
        let conflict = assert_user_version(a, Some(a.wrapping_add(1))).expect_err("stale");
        assert_eq!(conflict.status, 409);
        assert_eq!(conflict.code, "USER_VERSION_CONFLICT");
    }

    #[test]
    fn merchant_payload_reads_the_legacy_and_new_shapes() {
        let legacy = merchant_approval_payload(&json!([
            { "op": "replace", "path": "/tradeName", "value": "New" }
        ]));
        assert_eq!(legacy.kind, "EDIT");
        assert!(legacy.patch.is_array());

        let current = merchant_approval_payload(&json!({
            "kind": "suspend",
            "reasonCode": "AML",
            "notes": "hold",
            "baseVersion": 4,
            "patch": [],
        }));
        assert_eq!(current.kind, "SUSPEND");
        assert_eq!(current.reason_code.as_deref(), Some("AML"));
        assert_eq!(current.notes.as_deref(), Some("hold"));
        assert_eq!(current.base_version, Some(4));
    }

    #[test]
    fn lifecycle_reason_codes_are_enforced() {
        assert_eq!(
            merchant_lifecycle_reason("SUSPEND", Some("AML")).expect("valid"),
            "AML"
        );
        let error = merchant_lifecycle_reason("SUSPEND", Some("NOPE")).expect_err("invalid");
        assert_eq!(error.code, "MERCHANT_SUSPENSION_REASON_REQUIRED");
        let error = merchant_lifecycle_reason("CLOSE", None).expect_err("invalid");
        assert_eq!(error.code, "MERCHANT_CLOSE_REASON_REQUIRED");
        assert_eq!(
            merchant_lifecycle_reason("REINSTATE", None).expect("valid"),
            "REINSTATEMENT"
        );
    }

    #[test]
    fn lifecycle_status_guards() {
        assert!(assert_merchant_suspendable("ACTIVE").is_ok());
        assert!(assert_merchant_suspendable("SUSPENDED").is_err());
        assert!(assert_merchant_reinstatable("SUSPENDED").is_ok());
        assert!(assert_merchant_reinstatable("ACTIVE").is_err());
        assert!(assert_merchant_closable("ACTIVE").is_ok());
        assert!(assert_merchant_closable("SUSPENDED").is_ok());
        assert!(assert_merchant_closable("CLOSED").is_err());
    }

    #[test]
    fn merchant_version_conflicts_use_the_typescript_codes() {
        assert!(assert_merchant_version(3, Some(3)).is_ok());
        assert!(assert_merchant_version(3, None).is_ok());
        let error = assert_merchant_version(3, Some(2)).expect_err("conflict");
        assert_eq!(error.code, "MERCHANT_VERSION_CONFLICT");
        assert_eq!(error.status, 409);
        let error = assert_merchant_version(3, Some(0)).expect_err("invalid");
        assert_eq!(error.code, "MERCHANT_BASE_VERSION_INVALID");
    }

    #[test]
    fn patch_fields_are_whitelisted_at_the_top_level_only() {
        let operations = merchant_patch_operations(&json!([
            { "op": "replace", "path": "/tradeName", "value": "x" }
        ]))
        .expect("operations");
        assert!(assert_merchant_patch_fields(&operations, MERCHANT_PATCH_FIELDS).is_ok());

        let forbidden = merchant_patch_operations(&json!([
            { "op": "replace", "path": "/country", "value": "EG" }
        ]))
        .expect("operations");
        let error =
            assert_merchant_patch_fields(&forbidden, MERCHANT_PATCH_FIELDS).expect_err("forbidden");
        assert_eq!(error.code, "MERCHANT_PATCH_FIELD_FORBIDDEN");

        let forbidden_status = merchant_patch_operations(&json!([
            { "op": "replace", "path": "/status", "value": "CLOSED" }
        ]))
        .expect("status operations");
        let error = assert_merchant_patch_fields(&forbidden_status, MERCHANT_PATCH_FIELDS)
            .expect_err("status forbidden");
        assert_eq!(error.code, "MERCHANT_PATCH_FIELD_FORBIDDEN");
        let Err(error) = merchant_assignment("status", &json!("CLOSED")) else {
            panic!("status assignment must be forbidden");
        };
        assert_eq!(error.code, "MERCHANT_PATCH_FIELD_FORBIDDEN");

        let nested = merchant_patch_operations(&json!([
            { "op": "replace", "path": "/payoutBankDetailsJson/iban", "value": "x" }
        ]))
        .expect("operations");
        let error =
            assert_merchant_patch_fields(&nested, MERCHANT_PATCH_FIELDS).expect_err("nested");
        assert_eq!(error.code, "MERCHANT_PATCH_NESTED_PATH");
    }

    #[test]
    fn payout_hash_normalises_the_account_identity() {
        // `normalizeIdentity` strips whitespace and hyphens and upper-cases both parts.
        assert_eq!(
            payout_account_hash(&json!({
                "bank": "Bank of Commerce",
                "iban": "LY 12-3456 7890",
            })),
            Some(pg_crypto::sha256_hex(
                b"payout-account:BANKOFCOMMERCE:LY1234567890"
            ))
        );
        assert_eq!(
            payout_account_hash(&json!({ "bank_name": "Bank", "account_number": "1-2-3" })),
            Some(pg_crypto::sha256_hex(b"payout-account:BANK:123"))
        );
        assert!(payout_account_hash(&json!({ "bank": "Bank" })).is_none());
        assert!(payout_account_hash(&Value::Null).is_none());
    }

    #[test]
    fn kyb_review_months_follow_the_tier() {
        let policy = json!({ "lowMonths": 36, "standardMonths": 24, "highMonths": 12 });
        assert_eq!(kyb_refresh_months(Some(&policy), Some("HIGH")), 12);
        assert_eq!(kyb_refresh_months(Some(&policy), Some("LOW")), 36);
        assert_eq!(kyb_refresh_months(Some(&policy), None), 24);
        assert_eq!(kyb_refresh_months(None, Some("HIGH")), 12);
    }

    #[test]
    fn stringify_matches_json_stringify() {
        assert_eq!(stringify_change_value(None), None);
        assert_eq!(
            stringify_change_value(Some(&json!("text"))),
            Some("text".to_owned())
        );
        assert_eq!(
            stringify_change_value(Some(&json!({"a": 1}))),
            Some("{\"a\":1}".to_owned())
        );
    }
}
