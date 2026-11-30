//! Derived `sample-context` sources for the regulatory-schema authoring preview.
//!
//! Port of the derived half of `core-back/api/internal/admin.ts:9500-9556` and of
//! `buildCanonicalReportContext` in `core-back/engine/compliance/reporting/CanonicalReportContext.ts`.
//!
//! The stored `SCHEMA` source stays in `aml::schema_sample_context_impl`; this module owns the
//! `PAYMENT_ATTEMPT` / `AML_CASE` / `REGULATORY_REPORT` sources:
//!
//! 1. A synthetic report header (`sample-<sourceId>`, the schema's report type/code/authority,
//!    `now`/`now`, `YYYY-MM`, no due date, no required formats) exactly like TypeScript.
//! 2. The rows TypeScript loads: the joined attempt (only for `PAYMENT_ATTEMPT`), the attempt's
//!    merchant (or `payload.merchantId`), the merchant wallet in the attempt currency (or
//!    `payload.currency`, default `LYD`) and the AML case (only for `AML_CASE`).
//! 3. The TypeScript `loadSettings` query for the six goAML keys.
//! 4. For `REGULATORY_REPORT`, `regulatory_reports.payload_ciphertext` decrypted with the Vault
//!    `reporting-payload` key; a missing report is `{}`, exactly like TypeScript's `?? {}`.
//! 5. [`pg_compliance::context::build_canonical_value`] produces the same camelCase value the
//!    generator binds to, and [`mask_context_pii`] applies the three redactions of
//!    `maskContextPii` unless `includePii` is set.
//!
//! **Deviation (for `DEVIATIONS.md`).** `payment_attempts` has no `payer_phone` / `payer_name`
//! columns: the TypeScript `loadAttempt` selects them, so the TypeScript `PAYMENT_ATTEMPT` path
//! fails with PostgreSQL 42703 as well. This port omits the two columns and lets `payerPhone` /
//! `payerName` come out as `null`. The masking paths are still reproduced because the
//! payload-transaction branch and future attempt columns can carry them.
//!
//! A non-UUID `sourceId` is treated as "row not found" (`None`) instead of surfacing a PostgreSQL
//! cast error. The synthetic report id still carries the raw value and the audit row records
//! exactly what the operator asked for.

#![forbid(unsafe_code)]

use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row};
use uuid::Uuid;

use pg_compliance::context::{build_canonical_value, ReportContextReport};
use pg_crypto::vault::{EnvironmentKeyResolver, Vault};
use pg_http::ApiError;
use pg_types::DecimalJs;

/// `loadSettings` keys, in the TypeScript order.
const GOAML_SETTING_KEYS: [&str; 6] = [
    "goaml.rentity_id",
    "goaml.rentity_branch",
    "goaml.submission_code",
    "goaml.local_currency_code",
    "goaml.reporting_person_name",
    "goaml.reporting_person_email",
];

/// The Vault key of `regulatory_reports.payload_ciphertext` (`reportingPayloadCipher`).
const REPORTING_PAYLOAD_KEY: &str = "reporting-payload";

/// The PII paths TypeScript reports when `includePii` is false, in the same order.
pub(super) const REDACTED_PII_PATHS: [&str; 3] = [
    "merchant.payoutBankDetails",
    "transactions[].payerPhone",
    "transactions[].payerName",
];

/// The synthetic report owner: one of the derived sources of the request body.
#[derive(Debug, Clone, Copy)]
pub(super) enum SampleSource<'a> {
    /// `sourceType: "PAYMENT_ATTEMPT"`.
    PaymentAttempt(&'a str),
    /// `sourceType: "AML_CASE"`.
    AmlCase(&'a str),
    /// `sourceType: "REGULATORY_REPORT"`.
    RegulatoryReport(&'a str),
}

impl<'a> SampleSource<'a> {
    /// The raw `sourceId` of the request.
    fn source_id(self) -> &'a str {
        match self {
            Self::PaymentAttempt(id) | Self::AmlCase(id) | Self::RegulatoryReport(id) => id,
        }
    }
}

/// The schema fields the synthetic report header copies (`schema.reportType/reportCode/authority`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SchemaIdentity {
    pub report_type: String,
    pub report_code: String,
    pub authority: String,
}

/// What the handler returns next to the `source` object.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SampleContext {
    pub context: Value,
    pub redacted_fields: Vec<&'static str>,
}

/// Builds the canonical report context of one derived source.
///
/// # Errors
/// A database failure, an unreadable stored payload (`409 REPORT_PAYLOAD_UNREADABLE`) or an
/// impossible body state (`500`, the handler validated the enum already).
pub(super) async fn build_sample_context(
    pool: &PgPool,
    schema: &SchemaIdentity,
    source: SampleSource<'_>,
    include_pii: bool,
) -> Result<SampleContext, ApiError> {
    let report = sample_report(schema, source, Utc::now());
    let payload = match source {
        SampleSource::RegulatoryReport(report_id) => read_report_payload(pool, report_id).await?,
        SampleSource::PaymentAttempt(_) | SampleSource::AmlCase(_) => json!({}),
    };
    let settings = load_settings(pool).await?;
    let attempt = match source {
        SampleSource::PaymentAttempt(attempt_id) => load_attempt(pool, attempt_id).await?,
        SampleSource::AmlCase(_) | SampleSource::RegulatoryReport(_) => None,
    };
    let merchant_id = attempt
        .as_ref()
        .and_then(|row| row.get("merchantId"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            payload
                .get("merchantId")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    let merchant = match merchant_id {
        Some(merchant_id) => load_merchant(pool, &merchant_id).await?,
        None => None,
    };
    let currency = attempt
        .as_ref()
        .and_then(|row| row.get("currency"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            payload
                .get("currency")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "LYD".to_owned());
    let wallet = match merchant
        .as_ref()
        .and_then(|row| row.get("id"))
        .and_then(Value::as_str)
    {
        Some(merchant_id) => load_wallet(pool, merchant_id, &currency).await?,
        None => None,
    };
    let aml_case = match source {
        SampleSource::AmlCase(case_id) => load_aml_case(pool, case_id).await?,
        SampleSource::PaymentAttempt(_) | SampleSource::RegulatoryReport(_) => None,
    };
    let context = build_canonical_value(
        &report,
        &payload,
        &settings,
        attempt.as_ref(),
        merchant.as_ref(),
        wallet.as_ref(),
        aml_case.as_ref(),
    );
    if include_pii {
        Ok(SampleContext {
            context,
            redacted_fields: Vec::new(),
        })
    } else {
        Ok(SampleContext {
            context: mask_context_pii(&context),
            redacted_fields: REDACTED_PII_PATHS.to_vec(),
        })
    }
}

/// The `report` object of the handler: `sample-<sourceId>`, now/now, `YYYY-MM`, no due date.
fn sample_report(
    schema: &SchemaIdentity,
    source: SampleSource<'_>,
    now: DateTime<Utc>,
) -> ReportContextReport {
    let stamp = now.to_rfc3339_opts(SecondsFormat::Millis, true);
    let source_id = source.source_id();
    ReportContextReport {
        id: format!("sample-{source_id}"),
        report_type: schema.report_type.clone(),
        report_code: Some(schema.report_code.clone()),
        authority: schema.authority.clone(),
        period_start: Some(stamp.clone()),
        period_end: Some(stamp),
        period_key: Some(now.format("%Y-%m").to_string()),
        due_at: None,
        required_output_formats: Vec::new(),
    }
}

/* ------------------------------------------------------------ PII masking */

/// `maskContextPii`: the three redactions of the TypeScript handler, same truthiness rules.
///
/// `payoutBankDetails` becomes `"***"` for any JavaScript-truthy value (an empty object is truthy)
/// and `null` otherwise; `payerPhone`/`payerName` become `"***"` only for a non-empty string and
/// keep every other value (an absent key stays absent, like `undefined` disappearing on
/// `JSON.stringify`).
#[must_use]
pub(super) fn mask_context_pii(context: &Value) -> Value {
    let mut clone = context.clone();
    if let Some(merchant) = clone.get_mut("merchant").and_then(Value::as_object_mut) {
        let masked = if js_truthy(merchant.get("payoutBankDetails").unwrap_or(&Value::Null)) {
            Value::String("***".to_owned())
        } else {
            Value::Null
        };
        merchant.insert("payoutBankDetails".to_owned(), masked);
    }
    if let Some(transactions) = clone.get_mut("transactions").and_then(Value::as_array_mut) {
        for transaction in transactions {
            let Some(object) = transaction.as_object_mut() else {
                continue;
            };
            for key in ["payerPhone", "payerName"] {
                if let Some(current) = object.get(key).cloned() {
                    let masked = match current {
                        Value::String(text) if !text.is_empty() => Value::String("***".to_owned()),
                        other => other,
                    };
                    object.insert(key.to_owned(), masked);
                }
            }
        }
    }
    clone
}

/// JavaScript truthiness for the JSON values a masked field can hold.
fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/* ------------------------------------------------------------- DB loaders */

/// `loadSettings`: the latest effective goAML platform settings (same `DISTINCT ON` query).
async fn load_settings(pool: &PgPool) -> Result<Map<String, Value>, ApiError> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (key) key, value_json FROM platform_settings \
         WHERE key = ANY($1::text[]) \
         ORDER BY key, effective_from DESC, version DESC",
    )
    .bind(
        GOAML_SETTING_KEYS
            .iter()
            .map(|key| (*key).to_owned())
            .collect::<Vec<String>>(),
    )
    .fetch_all(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let mut settings = Map::new();
    for row in &rows {
        let key: String = get(row, "key")?;
        settings.insert(
            key,
            opt_get::<Value>(row, "value_json")?.unwrap_or(Value::Null),
        );
    }
    Ok(settings)
}

/// `loadAttempt`: the joined attempt/merchant/rail/gateway row.
async fn load_attempt(pool: &PgPool, attempt_id: &str) -> Result<Option<Value>, ApiError> {
    let Ok(attempt_id) = Uuid::parse_str(attempt_id) else {
        return Ok(None);
    };
    let row = sqlx::query(
        "SELECT a.id, a.reference, a.created_at, a.status::text AS status, a.substatus, \
                a.requested_amount, a.total_charged_amount, a.settled_amount, a.currency, \
                a.provider_reference, a.gateway_reference, a.network_reference, a.merchant_id, \
                r.code AS rail_code, r.name_en AS rail_name, \
                r.collection_mode::text AS collection_mode, \
                g.code AS gateway_code, g.name AS gateway_name \
         FROM payment_attempts a \
         JOIN merchants m ON m.id = a.merchant_id \
         JOIN rails r ON r.id = a.rail_id \
         JOIN rail_routes rr ON rr.id = a.route_id \
         JOIN gateways g ON g.id = rr.gateway_id \
         WHERE a.id = $1::uuid",
    )
    .bind(attempt_id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(AttemptRecord::from_row(&row)?.to_value()))
}

/// `loadMerchant`.
async fn load_merchant(pool: &PgPool, merchant_id: &str) -> Result<Option<Value>, ApiError> {
    let Ok(merchant_id) = Uuid::parse_str(merchant_id) else {
        return Ok(None);
    };
    let row = sqlx::query(
        "SELECT id, legal_name, trade_name, registration_no, tax_id, business_category, country, \
                status::text AS status, kyb_status::text AS kyb_status, \
                risk_tier::text AS risk_tier, contact_phone, contact_email, \
                payout_bank_details_json \
         FROM merchants WHERE id = $1::uuid",
    )
    .bind(merchant_id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(MerchantRecord::from_row(&row)?.to_value()))
}

/// `loadWallet`: the oldest wallet of the merchant in the attempt currency.
async fn load_wallet(
    pool: &PgPool,
    merchant_id: &str,
    currency: &str,
) -> Result<Option<Value>, ApiError> {
    let Ok(merchant_id) = Uuid::parse_str(merchant_id) else {
        return Ok(None);
    };
    let row = sqlx::query(
        "SELECT id, currency, status::text AS status FROM wallets \
         WHERE merchant_id = $1::uuid AND currency = $2 \
         ORDER BY created_at ASC LIMIT 1",
    )
    .bind(merchant_id)
    .bind(currency)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(WalletRecord::from_row(&row)?.to_value()))
}

/// `loadAmlCase`.
async fn load_aml_case(pool: &PgPool, case_id: &str) -> Result<Option<Value>, ApiError> {
    let Ok(case_id) = Uuid::parse_str(case_id) else {
        return Ok(None);
    };
    let row = sqlx::query(
        "SELECT id, subject_type::text AS subject_type, subject_id, trigger_reason, \
                severity::text AS severity, status::text AS status, resolution_notes \
         FROM aml_cases WHERE id = $1::uuid",
    )
    .bind(case_id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(AmlCaseRecord::from_row(&row)?.to_value()))
}

/// `readRegulatoryReportPayload` for `REGULATORY_REPORT`: the stored payload, `{}` when there is
/// no such report, `409 REPORT_PAYLOAD_UNREADABLE` when the ciphertext cannot be decoded.
async fn read_report_payload(pool: &PgPool, report_id: &str) -> Result<Value, ApiError> {
    let Ok(report_id) = Uuid::parse_str(report_id) else {
        return Ok(json!({}));
    };
    let ciphertext = sqlx::query_scalar::<_, String>(
        "SELECT payload_ciphertext FROM regulatory_reports WHERE id = $1::uuid",
    )
    .bind(report_id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    match ciphertext {
        Some(ciphertext) => decode_report_payload(&ciphertext),
        None => Ok(json!({})),
    }
}

/// A legacy plaintext JSON object, otherwise the Vault-encrypted form (`VaultContextCipher`).
fn decode_report_payload(ciphertext: &str) -> Result<Value, ApiError> {
    if let Ok(value) = serde_json::from_str::<Value>(ciphertext) {
        if value.is_object() {
            return Ok(value);
        }
    }
    let plain = Vault::new(EnvironmentKeyResolver::from_process_env())
        .decrypt_secret(ciphertext)
        .map_err(|error| {
            tracing::error!(
                key = REPORTING_PAYLOAD_KEY,
                error = %error,
                "reporting payload decryption failed"
            );
            unreadable_payload()
        })?;
    let parsed = serde_json::from_str::<Value>(&plain).map_err(|_| unreadable_payload())?;
    if parsed.is_object() {
        Ok(parsed)
    } else {
        Err(unreadable_payload())
    }
}

fn unreadable_payload() -> ApiError {
    ApiError::new(
        409,
        "REPORT_PAYLOAD_UNREADABLE",
        "The stored report payload cannot be read",
    )
}

/* --------------------------------------------------------------- row maps */

/// The joined `loadAttempt` row, decoded. Kept as plain fields so the value mapping is testable
/// without a database.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AttemptRecord {
    id: String,
    reference: Option<String>,
    created_at: NaiveDateTime,
    status: String,
    substatus: Option<String>,
    requested_amount: String,
    total_charged_amount: String,
    settled_amount: Option<String>,
    currency: String,
    provider_reference: Option<String>,
    gateway_reference: Option<String>,
    network_reference: Option<String>,
    merchant_id: String,
    rail_code: String,
    rail_name: String,
    collection_mode: String,
    gateway_code: String,
    gateway_name: String,
}

impl AttemptRecord {
    fn from_row(row: &PgRow) -> Result<Self, ApiError> {
        Ok(Self {
            id: get::<Uuid>(row, "id")?.to_string(),
            reference: opt_get(row, "reference")?,
            created_at: get(row, "created_at")?,
            status: get(row, "status")?,
            substatus: opt_get(row, "substatus")?,
            requested_amount: decimal_js(get::<Decimal>(row, "requested_amount")?),
            total_charged_amount: decimal_js(get::<Decimal>(row, "total_charged_amount")?),
            settled_amount: opt_get::<Decimal>(row, "settled_amount")?.map(decimal_js),
            currency: get(row, "currency")?,
            provider_reference: opt_get(row, "provider_reference")?,
            gateway_reference: opt_get(row, "gateway_reference")?,
            network_reference: opt_get(row, "network_reference")?,
            merchant_id: get::<Uuid>(row, "merchant_id")?.to_string(),
            rail_code: get(row, "rail_code")?,
            rail_name: get(row, "rail_name")?,
            collection_mode: get(row, "collection_mode")?,
            gateway_code: get(row, "gateway_code")?,
            gateway_name: get(row, "gateway_name")?,
        })
    }

    /// The camelCase row `attemptContext` reads (`payerPhone`/`payerName` are always null here).
    fn to_value(&self) -> Value {
        json!({
            "id": self.id,
            "reference": self.reference,
            "createdAt": iso_naive(self.created_at),
            "status": self.status,
            "substatus": self.substatus,
            "requestedAmount": self.requested_amount,
            "totalChargedAmount": self.total_charged_amount,
            "settledAmount": self.settled_amount,
            "currency": self.currency,
            "providerReference": self.provider_reference,
            "gatewayReference": self.gateway_reference,
            "networkReference": self.network_reference,
            "merchantId": self.merchant_id,
            "railCode": self.rail_code,
            "railName": self.rail_name,
            "collectionMode": self.collection_mode,
            "gatewayCode": self.gateway_code,
            "gatewayName": self.gateway_name,
            "payerPhone": Value::Null,
            "payerName": Value::Null,
        })
    }
}

/// The `loadMerchant` row, decoded.
#[derive(Debug, Clone, PartialEq)]
struct MerchantRecord {
    id: String,
    legal_name: String,
    trade_name: String,
    registration_no: Option<String>,
    tax_id: Option<String>,
    business_category: Option<String>,
    country: String,
    status: String,
    kyb_status: String,
    risk_tier: String,
    contact_phone: Option<String>,
    contact_email: Option<String>,
    payout_bank_details: Value,
}

impl MerchantRecord {
    fn from_row(row: &PgRow) -> Result<Self, ApiError> {
        Ok(Self {
            id: get::<Uuid>(row, "id")?.to_string(),
            legal_name: get(row, "legal_name")?,
            trade_name: get(row, "trade_name")?,
            registration_no: opt_get(row, "registration_no")?,
            tax_id: opt_get(row, "tax_id")?,
            business_category: opt_get(row, "business_category")?,
            country: get(row, "country")?,
            status: get(row, "status")?,
            kyb_status: get(row, "kyb_status")?,
            risk_tier: get(row, "risk_tier")?,
            contact_phone: opt_get(row, "contact_phone")?,
            contact_email: opt_get(row, "contact_email")?,
            payout_bank_details: opt_get::<Value>(row, "payout_bank_details_json")?
                .unwrap_or(Value::Null),
        })
    }

    /// The camelCase row `merchantContext` reads.
    fn to_value(&self) -> Value {
        json!({
            "id": self.id,
            "legalName": self.legal_name,
            "tradeName": self.trade_name,
            "registrationNo": self.registration_no,
            "taxId": self.tax_id,
            "businessCategory": self.business_category,
            "country": self.country,
            "status": self.status,
            "kybStatus": self.kyb_status,
            "riskTier": self.risk_tier,
            "contactPhone": self.contact_phone,
            "contactEmail": self.contact_email,
            "payoutBankDetailsJson": self.payout_bank_details,
        })
    }
}

/// The `loadWallet` row, decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
struct WalletRecord {
    id: String,
    currency: String,
    status: String,
}

impl WalletRecord {
    fn from_row(row: &PgRow) -> Result<Self, ApiError> {
        Ok(Self {
            id: get::<Uuid>(row, "id")?.to_string(),
            currency: get(row, "currency")?,
            status: get(row, "status")?,
        })
    }

    fn to_value(&self) -> Value {
        json!({
            "id": self.id,
            "currency": self.currency,
            "status": self.status,
        })
    }
}

/// The `loadAmlCase` row, decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AmlCaseRecord {
    id: String,
    subject_type: String,
    subject_id: String,
    trigger_reason: String,
    severity: String,
    status: String,
    resolution_notes: Option<String>,
}

impl AmlCaseRecord {
    fn from_row(row: &PgRow) -> Result<Self, ApiError> {
        Ok(Self {
            id: get::<Uuid>(row, "id")?.to_string(),
            subject_type: get(row, "subject_type")?,
            subject_id: get(row, "subject_id")?,
            trigger_reason: get(row, "trigger_reason")?,
            severity: get(row, "severity")?,
            status: get(row, "status")?,
            resolution_notes: opt_get(row, "resolution_notes")?,
        })
    }

    fn to_value(&self) -> Value {
        json!({
            "id": self.id,
            "subjectType": self.subject_type,
            "subjectId": self.subject_id,
            "triggerReason": self.trigger_reason,
            "severity": self.severity,
            "status": self.status,
            "resolutionNotes": self.resolution_notes,
        })
    }
}

/* ---------------------------------------------------------------- helpers */

/// `String(prisma.Decimal)` (decimal.js trims trailing fractional zeros).
fn decimal_js(value: Decimal) -> String {
    DecimalJs(value).to_string()
}

/// `Date#toISOString()` for a `timestamp(3)` column.
fn iso_naive(value: NaiveDateTime) -> String {
    value.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn decode_error(column: &str) -> ApiError {
    tracing::error!(column, "admin AML sample-context row could not be decoded");
    ApiError::server_error()
}

fn get<'r, T>(row: &'r PgRow, name: &str) -> Result<T, ApiError>
where
    T: sqlx::Decode<'r, Postgres> + sqlx::Type<Postgres>,
{
    row.try_get(name).map_err(|_| decode_error(name))
}

fn opt_get<'r, T>(row: &'r PgRow, name: &str) -> Result<Option<T>, ApiError>
where
    T: sqlx::Decode<'r, Postgres> + sqlx::Type<Postgres>,
{
    get::<Option<T>>(row, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-11-29T10:15:30.987Z")
            .expect("timestamp")
            .with_timezone(&Utc)
    }

    fn schema() -> SchemaIdentity {
        SchemaIdentity {
            report_type: "PERIODIC_RETURN".to_owned(),
            report_code: "PSP-M".to_owned(),
            authority: "CBL".to_owned(),
        }
    }

    fn attempt_record() -> AttemptRecord {
        AttemptRecord {
            id: "a-1".to_owned(),
            reference: Some("ATT-1".to_owned()),
            created_at: NaiveDateTime::parse_from_str(
                "2026-11-29T10:15:30.987",
                "%Y-%m-%dT%H:%M:%S%.f",
            )
            .expect("timestamp"),
            status: "SUCCEEDED".to_owned(),
            substatus: None,
            requested_amount: "10".to_owned(),
            total_charged_amount: "10.5".to_owned(),
            settled_amount: None,
            currency: "LYD".to_owned(),
            provider_reference: Some("PR-1".to_owned()),
            gateway_reference: None,
            network_reference: None,
            merchant_id: "m-1".to_owned(),
            rail_code: "edfali".to_owned(),
            rail_name: "Edfali".to_owned(),
            collection_mode: "OTP".to_owned(),
            gateway_code: "edfali".to_owned(),
            gateway_name: "Edfali".to_owned(),
        }
    }

    fn merchant_record() -> MerchantRecord {
        MerchantRecord {
            id: "m-1".to_owned(),
            legal_name: "Acme Ltd".to_owned(),
            trade_name: "Acme".to_owned(),
            registration_no: Some("REG-1".to_owned()),
            tax_id: None,
            business_category: Some("RETAIL".to_owned()),
            country: "LY".to_owned(),
            status: "ACTIVE".to_owned(),
            kyb_status: "VERIFIED".to_owned(),
            risk_tier: "STANDARD".to_owned(),
            contact_phone: Some("0910000000".to_owned()),
            contact_email: Some("ops@acme.test".to_owned()),
            payout_bank_details: json!({ "iban": "LY000000000000000000" }),
        }
    }

    fn wallet_record() -> WalletRecord {
        WalletRecord {
            id: "w-1".to_owned(),
            currency: "LYD".to_owned(),
            status: "ACTIVE".to_owned(),
        }
    }

    fn aml_case_record() -> AmlCaseRecord {
        AmlCaseRecord {
            id: "c-1".to_owned(),
            subject_type: "MERCHANT".to_owned(),
            subject_id: "m-1".to_owned(),
            trigger_reason: "STRUCTURING:3".to_owned(),
            severity: "HIGH".to_owned(),
            status: "OPEN".to_owned(),
            resolution_notes: None,
        }
    }

    fn masked_sample() -> Value {
        json!({
            "merchant": {
                "id": "m-1",
                "payoutBankDetails": { "iban": "LY000000000000000000" }
            },
            "transactions": [
                { "id": "a-1", "payerPhone": "0912345678", "payerName": "Ada Lovelace" },
                { "id": "a-2", "payerPhone": "", "payerName": null },
                { "id": "a-3" }
            ]
        })
    }

    #[test]
    fn the_sample_report_copies_the_schema_and_the_source_id() {
        let report = sample_report(&schema(), SampleSource::AmlCase("case-1"), now());
        assert_eq!(report.id, "sample-case-1");
        assert_eq!(report.report_type, "PERIODIC_RETURN");
        assert_eq!(report.report_code.as_deref(), Some("PSP-M"));
        assert_eq!(report.authority, "CBL");
        assert_eq!(
            report.period_start.as_deref(),
            Some("2026-11-29T10:15:30.987Z")
        );
        assert_eq!(report.period_end, report.period_start);
        assert_eq!(report.period_key.as_deref(), Some("2026-11"));
        assert!(report.due_at.is_none());
        assert!(report.required_output_formats.is_empty());
    }

    #[test]
    fn each_source_type_uses_its_own_id_in_the_report_header() {
        for (source, expected) in [
            (SampleSource::PaymentAttempt("a-9"), "sample-a-9"),
            (SampleSource::AmlCase("c-9"), "sample-c-9"),
            (SampleSource::RegulatoryReport("r-9"), "sample-r-9"),
        ] {
            assert_eq!(sample_report(&schema(), source, now()).id, expected);
        }
    }

    #[test]
    fn the_attempt_record_feeds_the_canonical_transaction_shape() {
        let attempt = attempt_record().to_value();
        let merchant = merchant_record().to_value();
        let wallet = wallet_record().to_value();
        let context = build_canonical_value(
            &sample_report(&schema(), SampleSource::PaymentAttempt("a-1"), now()),
            &json!({}),
            &Map::new(),
            Some(&attempt),
            Some(&merchant),
            Some(&wallet),
            None,
        );
        let transaction = &context["transactions"][0];
        assert_eq!(context["transactions"].as_array().map(Vec::len), Some(1));
        assert_eq!(transaction["id"], "a-1");
        assert_eq!(transaction["reference"], "ATT-1");
        assert_eq!(transaction["createdAt"], "2026-11-29T10:15:30.987Z");
        assert_eq!(transaction["date"], "2026-11-29T10:15:30.987Z");
        assert_eq!(transaction["amount"], "10.0000");
        assert_eq!(transaction["totalChargedAmount"], "10.5");
        assert_eq!(transaction["settledAmount"], "0.0000");
        assert_eq!(transaction["currency"], "LYD");
        assert_eq!(transaction["railCode"], "edfali");
        assert_eq!(transaction["railName"], "Edfali");
        assert_eq!(transaction["collectionMode"], "OTP");
        assert_eq!(transaction["gatewayCode"], "edfali");
        assert_eq!(transaction["gatewayName"], "Edfali");
        assert!(transaction.get("payerPhone").is_some());
        assert_eq!(context["merchant"]["legalName"], "Acme Ltd");
        assert_eq!(context["merchant"]["status"], "ACTIVE");
        assert_eq!(context["merchant"]["riskTier"], "STANDARD");
        assert_eq!(context["wallet"]["id"], "w-1");
        assert_eq!(context["wallet"]["currency"], "LYD");
        assert_eq!(context["report"]["reportCode"], "PSP-M");
        assert_eq!(
            context["institution"]["rentityId"],
            pg_compliance::context::PROVISIONAL_RENTITY_ID
        );
        assert_eq!(
            context["aggregates"]["summaryRows"][0]["metric"],
            "Payment rails"
        );
        assert_eq!(context["aggregates"]["summaryRows"][1]["value"], 0);
        assert_eq!(context["pending"], json!([]));
        assert_eq!(context["amlCase"], Value::Null);
    }

    #[test]
    fn the_aml_case_record_feeds_the_canonical_case_shape() {
        let case = aml_case_record().to_value();
        let context = build_canonical_value(
            &sample_report(&schema(), SampleSource::AmlCase("c-1"), now()),
            &json!({}),
            &Map::new(),
            None,
            None,
            None,
            Some(&case),
        );
        assert_eq!(context["amlCase"]["id"], "c-1");
        assert_eq!(context["amlCase"]["subjectType"], "MERCHANT");
        assert_eq!(context["amlCase"]["severity"], "HIGH");
        assert_eq!(context["amlCase"]["resolutionNotes"], Value::Null);
        assert!(context["transactions"]
            .as_array()
            .is_some_and(Vec::is_empty));
        assert_eq!(context["merchant"], Value::Null);
        assert_eq!(context["wallet"], Value::Null);
    }

    #[test]
    fn pii_masking_matches_the_typescript_paths() {
        let masked = mask_context_pii(&masked_sample());
        assert_eq!(masked["merchant"]["payoutBankDetails"], "***");
        assert_eq!(masked["transactions"][0]["payerPhone"], "***");
        assert_eq!(masked["transactions"][0]["payerName"], "***");
        assert_eq!(masked["transactions"][1]["payerPhone"], "");
        assert_eq!(masked["transactions"][1]["payerName"], Value::Null);
        assert_eq!(masked["transactions"][2]["id"], "a-3");
        assert!(masked["transactions"][2].get("payerPhone").is_none());
        assert!(masked["transactions"][2].get("payerName").is_none());
    }

    #[test]
    fn an_empty_payout_object_is_truthy_and_masked() {
        for payout in [json!({}), json!([]), json!("iban"), json!(1)] {
            let masked = mask_context_pii(&json!({ "merchant": { "payoutBankDetails": payout } }));
            assert_eq!(masked["merchant"]["payoutBankDetails"], "***");
        }
    }

    #[test]
    fn falsy_payout_values_become_null() {
        for payout in [Value::Null, json!(""), json!(0), json!(false)] {
            let masked = mask_context_pii(&json!({ "merchant": { "payoutBankDetails": payout } }));
            assert_eq!(masked["merchant"]["payoutBankDetails"], Value::Null);
        }
        let absent = mask_context_pii(&json!({ "merchant": { "id": "m-1" } }));
        assert_eq!(absent["merchant"]["payoutBankDetails"], Value::Null);
    }

    #[test]
    fn masking_never_mutates_the_input() {
        let original = masked_sample();
        let before = original.clone();
        let masked = mask_context_pii(&original);
        assert_eq!(original, before);
        assert_ne!(masked, original);
    }

    #[test]
    fn masking_tolerates_missing_sections_and_payload_transactions() {
        let masked = mask_context_pii(&json!({ "merchant": Value::Null }));
        assert_eq!(masked["merchant"], Value::Null);

        let payload = json!({ "sections": { "transactions": [{ "id": "t-1", "amount": "5" }] } });
        let context = build_canonical_value(
            &sample_report(&schema(), SampleSource::RegulatoryReport("r-1"), now()),
            &payload,
            &Map::new(),
            None,
            None,
            None,
            None,
        );
        assert!(context["transactions"][0].get("payerPhone").is_none());
        let masked = mask_context_pii(&context);
        assert!(masked["transactions"][0].get("payerPhone").is_none());
        assert_eq!(masked["transactions"][0]["totalChargedAmount"], "5.0000");
    }
}
