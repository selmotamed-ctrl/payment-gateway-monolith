//! Maker-checker creation of `COMMISSION_PROFILE` and `VELOCITY_RULE` rows.
//!
//! `POST /internal/admin/commission-profiles` and `POST /internal/admin/velocity-rules` validate the
//! body, pre-allocate the row id and propose an approval whose `subject_id` is that id and whose
//! payload is `{"kind":"CREATE", ...validated fields}` (`action: "CREATE"` is accepted as a legacy
//! spelling) with money as decimal strings. On approval the checker's transaction inserts the row
//! stamped with `approval_request_id` and writes the `*_CREATED` audit row. A replayed approval
//! whose row already carries this approval id is an idempotent success; an id owned by another
//! approval is refused instead of silently skipped.

#![forbid(unsafe_code)]

use std::str::FromStr;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::common::{as_record, ExecutionInput, GovExecError, GovExecResult};
use crate::support::write_audit;

/// Whether an approval payload asks for a row to be created.
///
/// `kind` is the unambiguous verb for a velocity rule (whose `action` field is the `REJECT`/`FLAG`
/// outcome); `action = CREATE` is accepted for commission profiles and as a legacy spelling.
#[must_use]
pub fn is_create_payload(payload: &Value) -> bool {
    let record = as_record(payload);
    ["action", "kind"].iter().any(|key| {
        record
            .get(*key)
            .and_then(Value::as_str)
            .is_some_and(|value| value.eq_ignore_ascii_case("CREATE"))
    })
}

/// What an already-existing row with the approval's pre-allocated id means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExistingRow {
    /// No row yet: insert it.
    Missing,
    /// The row was created by this same approval (a replay): idempotent success.
    AlreadyApplied,
    /// The id belongs to another approval or a row created outside governance: refuse.
    Conflicting,
}

fn classify_existing_row(existing: Option<Option<Uuid>>, approval_id: Uuid) -> ExistingRow {
    match existing {
        None => ExistingRow::Missing,
        Some(Some(row_approval)) if row_approval == approval_id => ExistingRow::AlreadyApplied,
        Some(_) => ExistingRow::Conflicting,
    }
}

fn invalid(field: &str) -> GovExecError {
    GovExecError::invalid(
        "CATALOG_CREATE_PAYLOAD_INVALID",
        format!("The approval payload field '{field}' is missing or invalid"),
    )
}

fn text(record: &Map<String, Value>, key: &str) -> Option<String> {
    record
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn decimal(record: &Map<String, Value>, key: &str) -> Result<Option<Decimal>, GovExecError> {
    match record.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => Decimal::from_str(raw.trim())
            .map(Some)
            .map_err(|_| invalid(key)),
        Some(_) => Err(invalid(key)),
    }
}

fn enum_text(
    record: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
) -> Result<String, GovExecError> {
    text(record, key)
        .filter(|value| allowed.contains(&value.as_str()))
        .ok_or_else(|| invalid(key))
}

fn optional_uuid(record: &Map<String, Value>, key: &str) -> Result<Option<Uuid>, GovExecError> {
    match text(record, key) {
        None => Ok(None),
        Some(raw) => Uuid::parse_str(&raw).map(Some).map_err(|_| invalid(key)),
    }
}

fn subject_uuid(input: &ExecutionInput<'_>) -> Result<Uuid, GovExecError> {
    Uuid::parse_str(input.approval.subject_id.trim()).map_err(|_| invalid("subjectId"))
}

/// Parse an ISO-8601 instant: RFC 3339, a naive timestamp, or a date-only value (midnight UTC).
fn parse_iso_instant(raw: &str) -> Option<DateTime<Utc>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(value) = DateTime::parse_from_rfc3339(raw) {
        return Some(value.with_timezone(&Utc));
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(value) = NaiveDateTime::parse_from_str(raw, format) {
            return Some(value.and_utc());
        }
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|value| value.and_utc())
}

/// The validated commission profile of a `CREATE` approval.
#[derive(Debug, Clone, PartialEq)]
pub struct CommissionProfileCreate {
    pub merchant_id: Option<Uuid>,
    pub application_id: Option<Uuid>,
    pub rail_code: String,
    pub calc_type: String,
    pub flat_fee: Decimal,
    pub percentage_rate: Decimal,
    pub tiers_json: Option<Value>,
    pub min_fee: Decimal,
    pub max_fee: Option<Decimal>,
    pub fee_bearer_default: String,
    pub rounding_mode: String,
    pub effective_from: Option<DateTime<Utc>>,
}

/// Parse the `CREATE` payload of a commission profile approval.
pub fn parse_commission_profile_create(
    payload: &Value,
) -> Result<CommissionProfileCreate, GovExecError> {
    let record = as_record(payload);
    let effective_from = match text(record, "effectiveFrom") {
        None => None,
        Some(raw) => Some(parse_iso_instant(&raw).ok_or_else(|| invalid("effectiveFrom"))?),
    };
    let tiers_json = match record.get("tiersJson") {
        None | Some(Value::Null) => None,
        Some(value @ (Value::Array(_) | Value::Object(_))) => Some(value.clone()),
        Some(_) => return Err(invalid("tiersJson")),
    };
    // The direct create route defaults `feeBearerDefault` to `MERCHANT_ABSORBS`; the approval
    // parser must accept the same payload the route accepts (the proposal builder may omit it).
    let fee_bearer_default = match record.get("feeBearerDefault") {
        None | Some(Value::Null) => "MERCHANT_ABSORBS".to_owned(),
        Some(_) => enum_text(
            record,
            "feeBearerDefault",
            &["MERCHANT_ABSORBS", "PAYER_SURCHARGE", "SPLIT"],
        )?,
    };
    Ok(CommissionProfileCreate {
        merchant_id: optional_uuid(record, "merchantId")?,
        application_id: optional_uuid(record, "applicationId")?,
        rail_code: text(record, "railCode").ok_or_else(|| invalid("railCode"))?,
        calc_type: enum_text(
            record,
            "calcType",
            &["FLAT", "PERCENTAGE", "TIERED", "HYBRID"],
        )?,
        flat_fee: decimal(record, "flatFee")?.unwrap_or(Decimal::ZERO),
        percentage_rate: decimal(record, "percentageRate")?.unwrap_or(Decimal::ZERO),
        tiers_json,
        min_fee: decimal(record, "minFee")?.unwrap_or(Decimal::ZERO),
        max_fee: decimal(record, "maxFee")?,
        fee_bearer_default,
        rounding_mode: text(record, "roundingMode").unwrap_or_else(|| "HALF_UP".to_owned()),
        effective_from,
    })
}

/// The rule outcome of a velocity-rule create payload.
///
/// `ruleAction` is the canonical field; `velocityAction` is an accepted alias; `action` is accepted
/// only when it holds `REJECT`/`FLAG` (the direct route's field name), never the approval verb
/// `CREATE`.
fn velocity_rule_action(record: &Map<String, Value>) -> Result<String, GovExecError> {
    for key in ["ruleAction", "velocityAction", "action"] {
        if let Some(value) = text(record, key) {
            let upper = value.to_ascii_uppercase();
            if matches!(upper.as_str(), "REJECT" | "FLAG") {
                return Ok(upper);
            }
        }
    }
    Err(invalid("ruleAction"))
}

/// The validated velocity rule of a `CREATE` approval.
#[derive(Debug, Clone, PartialEq)]
pub struct VelocityRuleCreate {
    pub scope_type: String,
    pub scope_value: Option<String>,
    pub window_seconds: i32,
    pub max_count: i32,
    pub max_amount: Option<Decimal>,
    pub action: String,
}

/// Parse the `CREATE` payload of a velocity rule approval (`ruleAction` is the REJECT/FLAG
/// outcome; `kind` is the approval verb).
pub fn parse_velocity_rule_create(payload: &Value) -> Result<VelocityRuleCreate, GovExecError> {
    let record = as_record(payload);
    let int = |key: &str, max: i64| -> Result<i32, GovExecError> {
        record
            .get(key)
            .and_then(Value::as_i64)
            .filter(|value| (1..=max).contains(value))
            .and_then(|value| i32::try_from(value).ok())
            .ok_or_else(|| invalid(key))
    };
    Ok(VelocityRuleCreate {
        scope_type: enum_text(
            record,
            "scopeType",
            &[
                "END_CLIENT_IP",
                "END_CLIENT_PHONE",
                "END_CLIENT_CARD",
                "MERCHANT",
                "APPLICATION",
                "RAIL",
                "LINK",
            ],
        )?,
        scope_value: text(record, "scopeValue"),
        window_seconds: int("windowSeconds", 31_536_000)?,
        max_count: int("maxCount", 1_000_000)?,
        max_amount: decimal(record, "maxAmount")?,
        action: velocity_rule_action(record)?,
    })
}

/// Insert the approved commission profile.
pub async fn create_commission_profile(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let id = subject_uuid(input)?;
    let profile = parse_commission_profile_create(&input.approval.payload_diff_json)?;
    let existing: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT approval_request_id FROM commission_profiles WHERE id = $1::uuid",
    )
    .bind(id)
    .fetch_optional(&mut *connection)
    .await?;
    match classify_existing_row(existing, input.approval.id) {
        ExistingRow::AlreadyApplied => {
            return Ok(GovExecResult::executed_idempotent(id.to_string()))
        }
        ExistingRow::Conflicting => {
            return Err(GovExecError::conflict(
                "CATALOG_CREATE_ID_CONFLICT",
                "The commission profile id already exists and does not belong to this approval",
            )
            .with_details(json!({ "commissionProfileId": id })))
        }
        ExistingRow::Missing => {}
    }
    let now = input.now.naive_utc();
    let effective_from = profile
        .effective_from
        .map_or(now, |value| value.naive_utc());
    let inserted = sqlx::query(
        "INSERT INTO commission_profiles (id, created_at, updated_at, merchant_id, application_id,
                                          rail_code, calc_type, flat_fee, percentage_rate,
                                          tiers_json, min_fee, max_fee, fee_bearer_default,
                                          rounding_mode, effective_from, approval_request_id)
         VALUES ($1::uuid, $2, $2, $3::uuid, $4::uuid, $5, $6::\"CommissionCalcType\", $7, $8,
                 $9::jsonb, $10, $11, $12::\"FeeBearer\", $13, $14, $15::uuid)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(id)
    .bind(now)
    .bind(profile.merchant_id)
    .bind(profile.application_id)
    .bind(profile.rail_code.as_str())
    .bind(profile.calc_type.as_str())
    .bind(profile.flat_fee)
    .bind(profile.percentage_rate)
    .bind(profile.tiers_json.clone())
    .bind(profile.min_fee)
    .bind(profile.max_fee)
    .bind(profile.fee_bearer_default.as_str())
    .bind(profile.rounding_mode.as_str())
    .bind(effective_from)
    .bind(input.approval.id)
    .execute(&mut *connection)
    .await?;
    if inserted.rows_affected() == 0 {
        // A concurrent replay of this approval won the insert; anything else is a real conflict.
        let existing: Option<Option<Uuid>> = sqlx::query_scalar(
            "SELECT approval_request_id FROM commission_profiles WHERE id = $1::uuid",
        )
        .bind(id)
        .fetch_optional(&mut *connection)
        .await?;
        return match classify_existing_row(existing, input.approval.id) {
            ExistingRow::AlreadyApplied => Ok(GovExecResult::executed_idempotent(id.to_string())),
            _ => Err(GovExecError::conflict(
                "CATALOG_CREATE_ID_CONFLICT",
                "The commission profile id was created outside this approval",
            )
            .with_details(json!({ "commissionProfileId": id }))),
        };
    }
    write_audit(
        connection,
        input,
        "COMMISSION_PROFILE_CREATED",
        "COMMISSION_PROFILE",
        &id.to_string(),
        json!({}),
        json!({
            "railCode": profile.rail_code,
            "calcType": profile.calc_type,
            "merchantId": profile.merchant_id,
            "applicationId": profile.application_id,
            "version": 1,
            "checklist": input.approval.payload_diff_json.get("checklist").cloned().unwrap_or(Value::Null),
        }),
        Some(input.approval.id),
    )
    .await?;
    Ok(GovExecResult::executed(id.to_string()).with_idempotent(false))
}

/// Insert the approved velocity rule.
pub async fn create_velocity_rule(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
) -> Result<GovExecResult, GovExecError> {
    let id = subject_uuid(input)?;
    let rule = parse_velocity_rule_create(&input.approval.payload_diff_json)?;
    let existing: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT approval_request_id FROM velocity_rules WHERE id = $1::uuid")
            .bind(id)
            .fetch_optional(&mut *connection)
            .await?;
    match classify_existing_row(existing, input.approval.id) {
        ExistingRow::AlreadyApplied => {
            return Ok(GovExecResult::executed_idempotent(id.to_string()))
        }
        ExistingRow::Conflicting => {
            return Err(GovExecError::conflict(
                "CATALOG_CREATE_ID_CONFLICT",
                "The velocity rule id already exists and does not belong to this approval",
            )
            .with_details(json!({ "velocityRuleId": id })))
        }
        ExistingRow::Missing => {}
    }
    let now = input.now.naive_utc();
    let inserted = sqlx::query(
        "INSERT INTO velocity_rules (id, created_at, updated_at, scope_type, scope_value,
                                     window_seconds, max_count, max_amount, action,
                                     effective_from, approval_request_id)
         VALUES ($1::uuid, $2, $2, $3::\"VelocityScopeType\", $4, $5, $6, $7,
                 $8::\"VelocityAction\", $2, $9::uuid)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(id)
    .bind(now)
    .bind(rule.scope_type.as_str())
    .bind(rule.scope_value.as_deref())
    .bind(rule.window_seconds)
    .bind(rule.max_count)
    .bind(rule.max_amount)
    .bind(rule.action.as_str())
    .bind(input.approval.id)
    .execute(&mut *connection)
    .await?;
    if inserted.rows_affected() == 0 {
        // A concurrent replay of this approval won the insert; anything else is a real conflict.
        let existing: Option<Option<Uuid>> = sqlx::query_scalar(
            "SELECT approval_request_id FROM velocity_rules WHERE id = $1::uuid",
        )
        .bind(id)
        .fetch_optional(&mut *connection)
        .await?;
        return match classify_existing_row(existing, input.approval.id) {
            ExistingRow::AlreadyApplied => Ok(GovExecResult::executed_idempotent(id.to_string())),
            _ => Err(GovExecError::conflict(
                "CATALOG_CREATE_ID_CONFLICT",
                "The velocity rule id was created outside this approval",
            )
            .with_details(json!({ "velocityRuleId": id }))),
        };
    }
    write_audit(
        connection,
        input,
        "VELOCITY_RULE_CREATED",
        "VELOCITY_RULE",
        &id.to_string(),
        json!({}),
        json!({
            "scopeType": rule.scope_type,
            "action": rule.action,
            "windowSeconds": rule.window_seconds,
            "maxCount": rule.max_count,
            "version": 1,
            "checklist": input.approval.payload_diff_json.get("checklist").cloned().unwrap_or(Value::Null),
        }),
        Some(input.approval.id),
    )
    .await?;
    Ok(GovExecResult::executed(id.to_string()).with_idempotent(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_payload_is_detected_by_action_or_kind() {
        assert!(is_create_payload(&json!({ "action": "CREATE" })));
        assert!(is_create_payload(&json!({ "kind": "create" })));
        // A velocity rule carries its REJECT/FLAG outcome in `action`, so the create verb is `kind`.
        assert!(is_create_payload(
            &json!({ "kind": "CREATE", "action": "FLAG" })
        ));
        assert!(!is_create_payload(&json!({ "action": "EXPIRE" })));
        assert!(!is_create_payload(&json!({ "action": "FLAG" })));
        assert!(!is_create_payload(&json!({})));
    }

    #[test]
    fn commission_profile_payload_keeps_decimal_money() {
        let profile = parse_commission_profile_create(&json!({
            "action": "CREATE",
            "railCode": "CARD",
            "calcType": "HYBRID",
            "flatFee": "0.1000",
            "percentageRate": "0.012500",
            "minFee": "0.0500",
            "maxFee": "25.0000",
            "feeBearerDefault": "MERCHANT_ABSORBS",
            "effectiveFrom": "2027-01-01T00:00:00.000Z",
        }))
        .expect("valid");
        assert_eq!(profile.flat_fee, Decimal::from_str("0.1").expect("dec"));
        assert_eq!(profile.max_fee, Some(Decimal::from_str("25").expect("dec")));
        assert_eq!(profile.rounding_mode, "HALF_UP");
        assert!(profile.effective_from.is_some());
        // A float is never accepted for money.
        assert!(parse_commission_profile_create(&json!({
            "railCode": "CARD", "calcType": "FLAT", "flatFee": 0.1,
            "feeBearerDefault": "SPLIT",
        }))
        .is_err());
    }

    #[test]
    fn commission_profile_payload_defaults_fee_bearer_and_accepts_iso_dates() {
        let profile = parse_commission_profile_create(&json!({
            "kind": "CREATE",
            "railCode": "EDFALI",
            "calcType": "FLAT",
            "effectiveFrom": "2027-01-01",
        }))
        .expect("valid");
        assert_eq!(profile.fee_bearer_default, "MERCHANT_ABSORBS");
        assert_eq!(
            profile
                .effective_from
                .expect("date")
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            "2027-01-01T00:00:00Z"
        );
        // A naive timestamp is also ISO, and an invalid one is refused.
        assert!(parse_commission_profile_create(&json!({
            "railCode": "EDFALI",
            "calcType": "FLAT",
            "effectiveFrom": "2027-01-01T00:00:00",
        }))
        .is_ok());
        let error = parse_commission_profile_create(&json!({
            "railCode": "EDFALI",
            "calcType": "FLAT",
            "effectiveFrom": "tomorrow",
        }))
        .expect_err("refused");
        assert_eq!(error.code, "CATALOG_CREATE_PAYLOAD_INVALID");
    }

    #[test]
    fn velocity_rule_payload_requires_the_canonical_fields() {
        let rule = parse_velocity_rule_create(&json!({
            "action": "CREATE",
            "scopeType": "MERCHANT",
            "windowSeconds": 60,
            "maxCount": 5,
            "maxAmount": "100.0000",
            "ruleAction": "REJECT",
        }))
        .expect("valid");
        assert_eq!(rule.window_seconds, 60);
        assert_eq!(rule.action, "REJECT");
        assert!(parse_velocity_rule_create(&json!({
            "scopeType": "MERCHANT", "windowSeconds": 0, "maxCount": 5, "ruleAction": "FLAG",
        }))
        .is_err());
    }

    #[test]
    fn velocity_rule_payload_accepts_the_route_action_field() {
        // The direct route calls the outcome `action`; a create proposal uses `kind` as its verb.
        let rule = parse_velocity_rule_create(&json!({
            "kind": "CREATE",
            "scopeType": "MERCHANT",
            "windowSeconds": 60,
            "maxCount": 5,
            "action": "flag",
        }))
        .expect("valid");
        assert_eq!(rule.action, "FLAG");
        // `action: CREATE` alone is the approval verb, not the rule outcome.
        let error = parse_velocity_rule_create(&json!({
            "action": "CREATE",
            "scopeType": "MERCHANT",
            "windowSeconds": 60,
            "maxCount": 5,
        }))
        .expect_err("refused");
        assert_eq!(error.code, "CATALOG_CREATE_PAYLOAD_INVALID");
    }

    #[test]
    fn existing_row_is_idempotent_only_for_the_same_approval() {
        let approval = Uuid::nil();
        let other = Uuid::from_u128(7);
        assert_eq!(classify_existing_row(None, approval), ExistingRow::Missing);
        assert_eq!(
            classify_existing_row(Some(Some(approval)), approval),
            ExistingRow::AlreadyApplied
        );
        assert_eq!(
            classify_existing_row(Some(Some(other)), approval),
            ExistingRow::Conflicting
        );
        assert_eq!(
            classify_existing_row(Some(None), approval),
            ExistingRow::Conflicting
        );
    }
}
