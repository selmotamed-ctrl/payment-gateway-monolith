//! The canonical regulatory report context.
//!
//! Port of `core-back/engine/compliance/reporting/CanonicalReportContext.ts` (the value shape that
//! the XML/XLSX/DOCX bindings read) plus the gateway/currency totals the payload builder emits in
//! `aggregates`.
//!
//! Field names are camelCase on the wire, exactly like the TS object: bindings such as
//! `report.periodKey` or `transactions[*].totalChargedAmount` depend on these names.
//! Money is always a plain decimal string with four places ([`money4`]); no float ever appears.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// `goaml.rentity_id` fallback (provisional configuration).
pub const PROVISIONAL_RENTITY_ID: &str = "PROVISIONAL-CBL-RENTITY";
/// `goaml.rentity_branch` fallback.
pub const PROVISIONAL_RENTITY_BRANCH: &str = "PROVISIONAL";
/// `goaml.submission_code` fallback.
pub const PROVISIONAL_SUBMISSION_CODE: &str = "E";
/// `goaml.local_currency_code` fallback.
pub const PROVISIONAL_LOCAL_CURRENCY_CODE: &str = "LYD";
/// `goaml.reporting_person_name` fallback.
pub const PROVISIONAL_REPORTING_PERSON_NAME: &str = "Compliance Officer";
/// `goaml.reporting_person_email` fallback.
pub const PROVISIONAL_REPORTING_PERSON_EMAIL: &str = "compliance@payment-gateway.internal";

/// `money()`: a four-place decimal string; `null` becomes `"0.0000"`.
#[must_use]
pub fn money4(value: Option<&str>) -> String {
    match value.map(str::trim) {
        None | Some("") => "0.0000".to_owned(),
        Some(text) if text.contains('.') => text.to_owned(),
        Some(text) => format!("{text}.0000"),
    }
}

/// `institution` — the goAML reporting institution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstitutionContext {
    pub rentity_id: String,
    pub rentity_branch: String,
    pub submission_code: String,
    pub local_currency_code: String,
    pub reporting_person_name: String,
    pub reporting_person_email: String,
}

impl Default for InstitutionContext {
    fn default() -> Self {
        Self {
            rentity_id: PROVISIONAL_RENTITY_ID.to_owned(),
            rentity_branch: PROVISIONAL_RENTITY_BRANCH.to_owned(),
            submission_code: PROVISIONAL_SUBMISSION_CODE.to_owned(),
            local_currency_code: PROVISIONAL_LOCAL_CURRENCY_CODE.to_owned(),
            reporting_person_name: PROVISIONAL_REPORTING_PERSON_NAME.to_owned(),
            reporting_person_email: PROVISIONAL_REPORTING_PERSON_EMAIL.to_owned(),
        }
    }
}

/// `report`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportContextReport {
    pub id: String,
    pub report_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_code: Option<String>,
    pub authority: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_end: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_at: Option<String>,
    #[serde(default)]
    pub required_output_formats: Vec<String>,
}

/// `merchant`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantContext {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legal_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration_no: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub business_category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kyb_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payout_bank_details: Option<Value>,
}

/// `wallet`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WalletContext {
    pub id: String,
    pub currency: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

/// `transactions[]` (`attemptContext`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionContext {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gateway_reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub substatus: Option<String>,
    /// Four-place decimal string.
    pub amount: String,
    /// Four-place decimal string.
    pub total_charged_amount: String,
    /// Four-place decimal string.
    pub settled_amount: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rail_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rail_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gateway_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gateway_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payer_phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payer_name: Option<String>,
}

impl TransactionContext {
    /// A transaction row with the mandatory amounts defaulted to `"0.0000"`.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            amount: money4(None),
            total_charged_amount: money4(None),
            settled_amount: money4(None),
            ..Self::default()
        }
    }
}

/// `amlCase`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AmlCaseContext {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution_notes: Option<String>,
}

/// `aggregates.summaryRows[]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryRow {
    pub metric: String,
    pub value: i64,
}

/// Per-gateway, per-environment, per-currency totals.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayTotals {
    pub gateway_code: String,
    /// `LIVE` / `SANDBOX`.
    pub environment: String,
    pub currency: String,
    pub attempts: u64,
    pub succeeded: u64,
    pub failed: u64,
    pub unknown: u64,
    /// Four-place decimal string.
    pub requested_amount: String,
    /// Four-place decimal string.
    pub total_charged_amount: String,
    /// Four-place decimal string.
    pub settled_amount: String,
}

impl GatewayTotals {
    /// A row with zeroed counts and amounts.
    #[must_use]
    pub fn new(
        gateway_code: impl Into<String>,
        environment: impl Into<String>,
        currency: impl Into<String>,
    ) -> Self {
        Self {
            gateway_code: gateway_code.into(),
            environment: environment.into(),
            currency: currency.into(),
            attempts: 0,
            succeeded: 0,
            failed: 0,
            unknown: 0,
            requested_amount: money4(None),
            total_charged_amount: money4(None),
            settled_amount: money4(None),
        }
    }

    /// The success rate as a percentage with two decimals, `None` when there were no attempts.
    ///
    /// Integer arithmetic only: `succeeded * 10_000 / attempts` basis points, then formatted.
    #[must_use]
    pub fn success_rate_percent(&self) -> Option<String> {
        if self.attempts == 0 {
            return None;
        }
        let basis_points = self.succeeded.saturating_mul(10_000) / self.attempts;
        let whole = basis_points / 100;
        let fraction = basis_points % 100;
        Some(format!("{whole}.{fraction:02}"))
    }
}

/// Per-currency totals with their gateway breakdown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyTotals {
    pub currency: String,
    pub attempts: u64,
    pub succeeded: u64,
    pub failed: u64,
    pub unknown: u64,
    /// Four-place decimal string.
    pub requested_amount: String,
    /// Four-place decimal string.
    pub total_charged_amount: String,
    /// Four-place decimal string.
    pub settled_amount: String,
    #[serde(default)]
    pub gateways: Vec<GatewayTotals>,
}

impl CurrencyTotals {
    /// A row with zeroed counts and amounts.
    #[must_use]
    pub fn new(currency: impl Into<String>) -> Self {
        Self {
            currency: currency.into(),
            attempts: 0,
            succeeded: 0,
            failed: 0,
            unknown: 0,
            requested_amount: money4(None),
            total_charged_amount: money4(None),
            settled_amount: money4(None),
            gateways: Vec::new(),
        }
    }

    /// Recomputes the integer counts from the gateway breakdown (amounts stay as supplied, because
    /// decimal addition belongs to the reporting payload builder).
    pub fn recompute_counts(&mut self) {
        self.attempts = self.gateways.iter().map(|gateway| gateway.attempts).sum();
        self.succeeded = self.gateways.iter().map(|gateway| gateway.succeeded).sum();
        self.failed = self.gateways.iter().map(|gateway| gateway.failed).sum();
        self.unknown = self.gateways.iter().map(|gateway| gateway.unknown).sum();
    }
}

/// `aggregates` — the queryable section payload plus the gateway/currency totals.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Aggregates {
    #[serde(default)]
    pub gateway_totals: Vec<GatewayTotals>,
    #[serde(default)]
    pub currency_totals: Vec<CurrencyTotals>,
    #[serde(default)]
    pub summary_rows: Vec<SummaryRow>,
    #[serde(default)]
    pub payment_rails: Vec<Value>,
    /// The remaining `payload.sections` keys, unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `CanonicalReportContext`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanonicalReportContext {
    #[serde(default)]
    pub institution: InstitutionContext,
    pub report: ReportContextReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merchant: Option<MerchantContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallet: Option<WalletContext>,
    #[serde(default)]
    pub transactions: Vec<TransactionContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aml_case: Option<AmlCaseContext>,
    #[serde(default)]
    pub indicators: Vec<Value>,
    #[serde(default)]
    pub aggregates: Aggregates,
    #[serde(default)]
    pub narrative: Map<String, Value>,
    #[serde(default)]
    pub pending: Vec<String>,
}

impl CanonicalReportContext {
    /// A context for a report with the provisional institution settings.
    #[must_use]
    pub fn new(report: ReportContextReport) -> Self {
        Self {
            institution: InstitutionContext::default(),
            report,
            merchant: None,
            wallet: None,
            transactions: Vec::new(),
            aml_case: None,
            indicators: Vec::new(),
            aggregates: Aggregates::default(),
            narrative: Map::new(),
            pending: Vec::new(),
        }
    }

    /// True when the payload still has sections the generator could not fill.
    #[must_use]
    pub fn has_pending_sections(&self) -> bool {
        !self.pending.is_empty()
    }
}

/* ------------------------------------------- full canonical context builder */

fn value_at<'a>(row: &'a Value, camel: &str, snake: &str) -> Option<&'a Value> {
    row.get(camel).or_else(|| row.get(snake))
}

fn text_at(row: &Value, camel: &str, snake: &str) -> Option<String> {
    value_at(row, camel, snake)
        .filter(|value| !value.is_null())
        .map(|value| match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
}

fn money_at(row: &Value, camel: &str, snake: &str) -> String {
    match value_at(row, camel, snake) {
        None | Some(Value::Null) => "0.0000".to_owned(),
        Some(Value::String(text)) => money4(Some(text)),
        Some(Value::Number(number)) => money4(Some(&number.to_string())),
        Some(_) => "0.0000".to_owned(),
    }
}

/// `iso()`: `new Date(String(value)).toISOString()` for the values a payload can carry.
#[must_use]
pub fn iso_string(value: Option<&Value>) -> Option<String> {
    let value = value?;
    if value.is_null() {
        return None;
    }
    let text = match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let parsed = chrono::DateTime::parse_from_rfc3339(text.trim())
        .map(|date| date.with_timezone(&chrono::Utc))
        .ok()
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%dT%H:%M:%S")
                .ok()
                .map(|naive| naive.and_utc())
        })
        .or_else(|| {
            chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d")
                .ok()
                .and_then(|date| date.and_hms_opt(0, 0, 0))
                .map(|naive| naive.and_utc())
        })?;
    Some(parsed.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

/// `settingString(settings, key, fallback)`: a plain string or `{ value: "..." }`.
#[must_use]
pub fn setting_string(
    settings: &serde_json::Map<String, Value>,
    key: &str,
    fallback: &str,
) -> String {
    match settings.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Object(object)) => object
            .get("value")
            .and_then(Value::as_str)
            .map_or_else(|| fallback.to_owned(), str::to_owned),
        _ => fallback.to_owned(),
    }
}

fn attempt_context(attempt: &Value) -> Value {
    serde_json::json!({
        "id": text_at(attempt, "id", "id").unwrap_or_default(),
        "reference": text_at(attempt, "reference", "reference"),
        "providerReference": text_at(attempt, "providerReference", "provider_reference"),
        "gatewayReference": text_at(attempt, "gatewayReference", "gateway_reference"),
        "networkReference": text_at(attempt, "networkReference", "network_reference"),
        "createdAt": iso_string(value_at(attempt, "createdAt", "created_at")),
        "date": iso_string(value_at(attempt, "createdAt", "created_at")),
        "status": text_at(attempt, "status", "status"),
        "substatus": text_at(attempt, "substatus", "substatus"),
        "amount": money_at(attempt, "requestedAmount", "requested_amount"),
        "totalChargedAmount": money_at(attempt, "totalChargedAmount", "total_charged_amount"),
        "settledAmount": money_at(attempt, "settledAmount", "settled_amount"),
        "currency": text_at(attempt, "currency", "currency"),
        "railCode": text_at(attempt, "railCode", "rail_code"),
        "railName": text_at(attempt, "railName", "rail_name"),
        "gatewayCode": text_at(attempt, "gatewayCode", "gateway_code"),
        "gatewayName": text_at(attempt, "gatewayName", "gateway_name"),
        "collectionMode": text_at(attempt, "collectionMode", "collection_mode"),
        "payerPhone": text_at(attempt, "payerPhone", "payer_phone"),
        "payerName": text_at(attempt, "payerName", "payer_name"),
    })
}

fn merchant_context_value(merchant: &Value) -> Value {
    serde_json::json!({
        "id": text_at(merchant, "id", "id").unwrap_or_default(),
        "legalName": text_at(merchant, "legalName", "legal_name"),
        "tradeName": text_at(merchant, "tradeName", "trade_name"),
        "registrationNo": text_at(merchant, "registrationNo", "registration_no"),
        "taxId": text_at(merchant, "taxId", "tax_id"),
        "businessCategory": text_at(merchant, "businessCategory", "business_category"),
        "country": text_at(merchant, "country", "country"),
        "status": text_at(merchant, "status", "status")
            .or_else(|| text_at(merchant, "merchantStatus", "merchant_status")),
        "kybStatus": text_at(merchant, "kybStatus", "kyb_status"),
        "riskTier": text_at(merchant, "riskTier", "risk_tier"),
        "contactPhone": text_at(merchant, "contactPhone", "contact_phone"),
        "contactEmail": text_at(merchant, "contactEmail", "contact_email"),
        "payoutBankDetails": value_at(merchant, "payoutBankDetailsJson", "payout_bank_details_json")
            .or_else(|| value_at(merchant, "payoutBankDetails", "payout_bank_details"))
            .cloned()
            .unwrap_or(Value::Null),
    })
}

fn js_number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number.as_f64().unwrap_or(0.0),
        Some(Value::String(text)) => text.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn js_count(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9.0e15 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

fn row_objects(value: Option<&Value>) -> Vec<Value> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    if item.is_object() {
                        item.clone()
                    } else {
                        Value::Object(serde_json::Map::new())
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `mapRows(value)`: `{ "KEY::currency": { count, amount } }` to sorted-free row objects.
fn map_rows(value: Option<&Value>) -> Vec<Value> {
    let Some(entries) = value.and_then(Value::as_object) else {
        return Vec::new();
    };
    entries
        .iter()
        .map(|(key, entry)| {
            let (raw_key, key_currency) = match key.split_once("::") {
                Some((raw, currency)) => (raw, Some(currency)),
                None => (key.as_str(), None),
            };
            serde_json::json!({
                "key": raw_key,
                "currency": entry.get("currency").cloned()
                    .unwrap_or_else(|| key_currency.map_or(Value::Null, |currency| Value::String(currency.to_owned()))),
                "count": match entry.get("count") {
                    None | Some(Value::Null) => Value::from(0),
                    Some(Value::Number(number)) => Value::Number(number.clone()),
                    Some(Value::String(text)) => text
                        .trim()
                        .parse::<i64>()
                        .map_or(Value::Null, Value::from),
                    Some(_) => Value::Null,
                },
                "amount": match entry.get("amount") {
                    None => Value::Null,
                    // `row.amount !== undefined ? money(row.amount) : null`: an explicit null
                    // becomes "0.0000" in TS (money(null)), only an absent key stays null.
                    Some(Value::Null) => Value::String(money4(None)),
                    Some(Value::String(text)) => Value::String(money4(Some(text))),
                    Some(Value::Number(number)) => Value::String(money4(Some(&number.to_string()))),
                    Some(_) => Value::String(money4(None)),
                },
            })
        })
        .collect()
}

fn map_section<'a>(payload: &'a Value, key: &str) -> Option<&'a Value> {
    payload
        .get("sections")
        .and_then(|sections| sections.get(key))
}

/// `buildCanonicalReportContext` with the database rows the caller loaded.
///
/// `attempt` is the joined `payment_attempts` row (camelCase or snake_case keys); `merchant` is
/// either the attempt's merchant or the payload merchant; `wallet` and `aml_case` are optional.
/// The returned value is the exact TypeScript object (camelCase, money as four-place strings).
#[must_use]
pub fn build_canonical_value(
    report: &ReportContextReport,
    payload: &Value,
    settings: &serde_json::Map<String, Value>,
    attempt: Option<&Value>,
    merchant: Option<&Value>,
    wallet: Option<&Value>,
    aml_case: Option<&Value>,
) -> Value {
    let institution = serde_json::json!({
        "rentityId": setting_string(settings, "goaml.rentity_id", PROVISIONAL_RENTITY_ID),
        "rentityBranch": setting_string(settings, "goaml.rentity_branch", PROVISIONAL_RENTITY_BRANCH),
        "submissionCode": setting_string(settings, "goaml.submission_code", PROVISIONAL_SUBMISSION_CODE),
        "localCurrencyCode": setting_string(settings, "goaml.local_currency_code", PROVISIONAL_LOCAL_CURRENCY_CODE),
        "reportingPersonName": setting_string(settings, "goaml.reporting_person_name", PROVISIONAL_REPORTING_PERSON_NAME),
        "reportingPersonEmail": setting_string(settings, "goaml.reporting_person_email", PROVISIONAL_REPORTING_PERSON_EMAIL),
    });
    let report_value = serde_json::json!({
        "id": report.id,
        "reportType": report.report_type,
        "reportCode": report.report_code,
        "authority": report.authority,
        "periodStart": report.period_start,
        "periodEnd": report.period_end,
        "periodKey": report.period_key,
        "dueAt": report.due_at,
        "requiredOutputFormats": report.required_output_formats,
    });
    let transactions: Vec<Value> = match attempt {
        Some(attempt) => vec![attempt_context(attempt)],
        None => row_objects(map_section(payload, "transactions"))
            .iter()
            .map(|row| {
                serde_json::json!({
                    "id": row.get("id").cloned().unwrap_or(Value::Null),
                    "reference": row.get("reference").cloned().unwrap_or(Value::Null),
                    "date": row.get("date").cloned().or_else(|| row.get("createdAt").cloned()).unwrap_or(Value::Null),
                    "amount": money_value(row.get("amount").or_else(|| row.get("requestedAmount"))),
                    "totalChargedAmount": money_value(row.get("totalChargedAmount").or_else(|| row.get("amount"))),
                    "settledAmount": money_value(row.get("settledAmount").or_else(|| row.get("amount"))),
                    "currency": row.get("currency").cloned().unwrap_or(Value::Null),
                    "railCode": row.get("railCode").cloned().or_else(|| row.get("rail").cloned()).unwrap_or(Value::Null),
                    "gatewayCode": row.get("gatewayCode").cloned().unwrap_or(Value::Null),
                    "status": row.get("status").cloned().unwrap_or(Value::Null),
                    "merchantId": row.get("merchantId").cloned().unwrap_or(Value::Null),
                })
            })
            .collect(),
    };
    let payment_rails = row_objects(map_section(payload, "paymentsByRail"));
    let rail_sum = |key: &str| -> f64 {
        payment_rails
            .iter()
            .map(|row| js_number(row.get(key)))
            .sum()
    };
    let summary_rows: Vec<Value> = vec![
        serde_json::json!({ "metric": "Payment rails", "value": js_count(payment_rails.len() as f64) }),
        serde_json::json!({ "metric": "Attempts", "value": js_count(rail_sum("attempts")) }),
        serde_json::json!({ "metric": "Succeeded", "value": js_count(rail_sum("succeeded")) }),
        serde_json::json!({ "metric": "Failed", "value": js_count(rail_sum("failed")) }),
        serde_json::json!({ "metric": "Unknown", "value": js_count(rail_sum("unknown")) }),
    ];
    let aggregates = {
        let mut object = payload
            .get("sections")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        object.insert("paymentRails".to_owned(), Value::Array(payment_rails));
        object.insert("summaryRows".to_owned(), Value::Array(summary_rows));
        object.insert(
            "refundsRows".to_owned(),
            Value::Array(map_rows(map_section(payload, "refunds"))),
        );
        object.insert(
            "disputesOpenedRows".to_owned(),
            Value::Array(map_rows(map_section(payload, "disputesOpened"))),
        );
        object.insert(
            "disputesDecidedRows".to_owned(),
            Value::Array(map_rows(map_section(payload, "disputesDecided"))),
        );
        object.insert(
            "cashoutsRows".to_owned(),
            Value::Array(map_rows(map_section(payload, "cashouts"))),
        );
        object.insert(
            "merchantStatusRows".to_owned(),
            Value::Array(map_rows(
                map_section(payload, "merchants")
                    .and_then(|value| value.get("byStatusAtGeneration")),
            )),
        );
        object.insert(
            "fundsRows".to_owned(),
            Value::Array(row_objects(map_section(
                payload,
                "fundsPositionAtGeneration",
            ))),
        );
        object.insert(
            "screeningRows".to_owned(),
            Value::Array(map_rows(map_section(payload, "screenings"))),
        );
        object.insert(
            "amlCaseRows".to_owned(),
            Value::Array(map_rows(map_section(
                payload,
                "amlCasesOpenedByCurrentStatus",
            ))),
        );
        object.insert(
            "kybRows".to_owned(),
            Value::Array(map_rows(map_section(
                payload,
                "kybStatusDistributionAtGeneration",
            ))),
        );
        object.insert(
            "riskTierRows".to_owned(),
            Value::Array(map_rows(map_section(
                payload,
                "merchantRiskTiersAtGeneration",
            ))),
        );
        Value::Object(object)
    };
    let merchant_value = merchant.map(merchant_context_value);
    let wallet_value = wallet.map(|wallet| {
        serde_json::json!({
            "id": text_at(wallet, "id", "id").unwrap_or_default(),
            "currency": text_at(wallet, "currency", "currency").unwrap_or_default(),
            "status": text_at(wallet, "status", "status"),
        })
    });
    let aml_case_value = aml_case.map(|case| {
        serde_json::json!({
            "id": text_at(case, "id", "id").unwrap_or_default(),
            "subjectType": text_at(case, "subjectType", "subject_type"),
            "subjectId": text_at(case, "subjectId", "subject_id"),
            "triggerReason": text_at(case, "triggerReason", "trigger_reason"),
            "severity": text_at(case, "severity", "severity"),
            "status": text_at(case, "status", "status"),
            "resolutionNotes": text_at(case, "resolutionNotes", "resolution_notes"),
        })
    });
    let indicators = row_objects(payload.get("indicators"));
    let narrative = payload
        .get("narrative")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let pending: Vec<String> = payload
        .get("pending")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| match item {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    serde_json::json!({
        "institution": institution,
        "report": report_value,
        "merchant": merchant_value,
        "wallet": wallet_value,
        "transactions": transactions,
        "amlCase": aml_case_value,
        "indicators": indicators,
        "aggregates": aggregates,
        "narrative": narrative,
        "pending": pending,
    })
}

fn money_value(value: Option<&Value>) -> Value {
    match value {
        None | Some(Value::Null) => Value::String(money4(None)),
        Some(Value::String(text)) => Value::String(money4(Some(text))),
        Some(Value::Number(number)) => Value::String(money4(Some(&number.to_string()))),
        Some(_) => Value::String(money4(None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report() -> ReportContextReport {
        ReportContextReport {
            id: "r-1".to_owned(),
            report_type: "PSP-M".to_owned(),
            report_code: Some("PSP-M".to_owned()),
            authority: "CBL".to_owned(),
            period_start: Some("2026-09-30T22:00:00.000Z".to_owned()),
            period_end: Some("2026-10-31T22:00:00.000Z".to_owned()),
            period_key: Some("2026-10".to_owned()),
            due_at: Some("2026-11-20T22:00:00.000Z".to_owned()),
            required_output_formats: vec!["XML".to_owned(), "XLSX".to_owned()],
        }
    }

    #[test]
    fn money_is_always_four_places() {
        assert_eq!(money4(None), "0.0000");
        assert_eq!(money4(Some("")), "0.0000");
        assert_eq!(money4(Some("12")), "12.0000");
        assert_eq!(money4(Some("12.5")), "12.5");
        assert_eq!(money4(Some(" 1500.0000 ")), "1500.0000");
    }

    #[test]
    fn the_institution_defaults_are_the_provisional_goaml_values() {
        let institution = InstitutionContext::default();
        assert_eq!(institution.rentity_id, PROVISIONAL_RENTITY_ID);
        assert_eq!(institution.rentity_branch, "PROVISIONAL");
        assert_eq!(institution.submission_code, "E");
        assert_eq!(institution.local_currency_code, "LYD");
        assert!(institution.reporting_person_email.contains('@'));
    }

    #[test]
    fn serde_names_match_the_ts_bindings() {
        let mut context = CanonicalReportContext::new(report());
        context.transactions.push(TransactionContext {
            reference: Some("ATT-1".to_owned()),
            amount: money4(Some("10")),
            total_charged_amount: money4(Some("10.5")),
            settled_amount: money4(Some("10.5")),
            currency: Some("LYD".to_owned()),
            ..TransactionContext::new("a-1")
        });
        context.merchant = Some(MerchantContext {
            id: "m-1".to_owned(),
            trade_name: Some("ACME".to_owned()),
            ..MerchantContext::default()
        });
        context.wallet = Some(WalletContext {
            id: "w-1".to_owned(),
            currency: "LYD".to_owned(),
            status: Some("ACTIVE".to_owned()),
        });
        context.pending = vec!["suspiciousActivity".to_owned()];
        context.aggregates.summary_rows = vec![SummaryRow {
            metric: "Attempts".to_owned(),
            value: 12,
        }];
        context
            .narrative
            .insert("summary".to_owned(), json!("A monthly return"));

        let value = serde_json::to_value(&context).expect("serialises");
        assert_eq!(value["institution"]["rentityId"], PROVISIONAL_RENTITY_ID);
        assert_eq!(value["report"]["periodKey"], "2026-10");
        assert_eq!(value["report"]["requiredOutputFormats"][0], "XML");
        assert_eq!(value["merchant"]["tradeName"], "ACME");
        assert_eq!(value["wallet"]["currency"], "LYD");
        assert_eq!(value["transactions"][0]["totalChargedAmount"], "10.5");
        assert_eq!(value["transactions"][0]["reference"], "ATT-1");
        assert_eq!(value["aggregates"]["summaryRows"][0]["metric"], "Attempts");
        assert_eq!(value["narrative"]["summary"], "A monthly return");
        assert_eq!(value["pending"][0], "suspiciousActivity");
        assert!(value.get("amlCase").is_none());
        assert!(context.has_pending_sections());
    }

    #[test]
    fn gateway_and_currency_totals_use_integer_counts() {
        let mut gateway = GatewayTotals::new("edfali", "LIVE", "LYD");
        gateway.attempts = 3;
        gateway.succeeded = 2;
        gateway.failed = 1;
        gateway.total_charged_amount = money4(Some("300"));
        assert_eq!(gateway.success_rate_percent().as_deref(), Some("66.66"));
        assert_eq!(
            GatewayTotals::new("edfali", "LIVE", "LYD").success_rate_percent(),
            None
        );

        let mut currency = CurrencyTotals::new("LYD");
        currency.gateways = vec![gateway.clone(), {
            let mut second = GatewayTotals::new("sadad", "LIVE", "LYD");
            second.attempts = 7;
            second.succeeded = 6;
            second.failed = 1;
            second
        }];
        currency.recompute_counts();
        assert_eq!(currency.attempts, 10);
        assert_eq!(currency.succeeded, 8);
        assert_eq!(currency.failed, 2);
        assert_eq!(currency.unknown, 0);
        assert_eq!(currency.total_charged_amount, "0.0000");

        let aggregates = Aggregates {
            gateway_totals: vec![gateway],
            currency_totals: vec![currency],
            payment_rails: vec![json!({"rail": "edfali", "attempts": 3})],
            ..Aggregates::default()
        };
        let value = serde_json::to_value(&aggregates).expect("serialises");
        assert_eq!(value["gatewayTotals"][0]["attempts"], 3);
        assert_eq!(
            value["currencyTotals"][0]["gateways"][1]["gatewayCode"],
            "sadad"
        );
        assert_eq!(value["paymentRails"][0]["rail"], "edfali");
    }

    #[test]
    fn aggregate_rows_keep_the_ts_null_and_zero_rules() {
        let payload = json!({
            "sections": {
                "refunds": {
                    "2026-10::LYD": {"count": 2, "amount": null},
                    "missing-amount::LYD": {"count": null}
                }
            }
        });
        let context =
            build_canonical_value(&report(), &payload, &Map::new(), None, None, None, None);
        assert_eq!(context["aggregates"]["refunds"]["2026-10::LYD"]["count"], 2);
        let rows = context["aggregates"]["refundsRows"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let with_null_amount = rows
            .iter()
            .find(|row| row["key"] == "2026-10")
            .expect("first row");
        assert_eq!(with_null_amount["amount"], "0.0000");
        let missing_amount = rows
            .iter()
            .find(|row| row["key"] == "missing-amount")
            .expect("second row");
        assert!(missing_amount["amount"].is_null());
        assert_eq!(missing_amount["count"], 0);
    }

    #[test]
    fn extra_aggregate_sections_are_preserved() {
        let mut aggregates = Aggregates::default();
        aggregates.extra.insert(
            "refunds".to_owned(),
            json!({"2026-10::LYD": {"count": 2, "amount": "20.0000"}}),
        );
        let value = serde_json::to_value(&aggregates).expect("serialises");
        assert_eq!(value["refunds"]["2026-10::LYD"]["count"], 2);
        let round_trip: Aggregates = serde_json::from_value(value).expect("deserialises");
        assert_eq!(
            round_trip.extra["refunds"]["2026-10::LYD"]["amount"],
            "20.0000"
        );
    }
}
