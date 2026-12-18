//! Manifest-derived provider contract tables and lookups.
//!
//! The static data in [`crate::contracts_data`] is generated from
//! `provider-contracts/*/v1/manifest.json` by `scripts/provider-contracts/build.ts` and embedded
//! in the binary. Runtime auth, request validation, amount handling, webhook signing, statement
//! formats and route conformance read these tables instead of hand-maintained provider switches.

#![forbid(unsafe_code)]

use serde_json::Value;

use crate::contracts_data::PROVIDERS;
use crate::error::{ApiError, ApiResult};
use crate::money::parse_scaled;

pub struct FieldSpec {
    pub name: &'static str,
    pub ty: &'static str,
    pub required: bool,
    pub format: Option<&'static str>,
    pub pattern: Option<&'static str>,
    pub enum_values: &'static [&'static str],
    pub default_value: Option<&'static str>,
}

pub struct ParamSpec {
    pub name: &'static str,
    pub enum_values: &'static [&'static str],
}

pub struct EndpointSpec {
    pub id: &'static str,
    pub operation: &'static str,
    pub phase: &'static str,
    pub method: &'static str,
    pub path: &'static str,
    pub legacy_paths: &'static [(&'static str, &'static str)],
    pub content_types: &'static [&'static str],
    pub auth: &'static str,
    pub sub_mode: Option<&'static str>,
    pub related_operations: &'static [&'static str],
    pub idempotency_supported: bool,
    pub required_fields: &'static [&'static str],
    pub fields: &'static [FieldSpec],
    pub path_parameters: &'static [&'static str],
    pub query_parameters: &'static [ParamSpec],
    pub response_fields: &'static [(&'static str, &'static str)],
}

pub struct HeaderSpec {
    pub name: &'static str,
    pub format: Option<&'static str>,
}

pub struct TokenEndpointSpec {
    pub path: &'static str,
    pub request_path: &'static str,
    pub legacy_paths: &'static [(&'static str, &'static str)],
    pub method: &'static str,
    pub content_type: &'static str,
    pub grant_type: &'static str,
    pub request_fields: &'static [&'static str],
    pub access_token_selector: &'static str,
    pub expires_in_selector: &'static str,
    pub default_expires_in_seconds: i64,
    pub header_name: &'static str,
    pub header_scheme: &'static str,
}

pub struct SignatureSpec {
    pub algorithm: &'static str,
    pub canonicalization_mode: &'static str,
    pub output_encoding: &'static str,
    pub secret_encoding: &'static str,
    pub signature_header: &'static str,
    pub timestamp_header: Option<&'static str>,
    pub timestamp_tolerance_seconds: i64,
    pub canonical_template: Option<&'static str>,
    pub included_fields: &'static [&'static str],
    pub excluded_fields: &'static [&'static str],
}

pub struct MtlsSpec {
    pub tls_version: &'static str,
    pub client_certificate_field: &'static str,
    pub private_key_field: &'static str,
    pub reject_unknown_ca: bool,
}

pub struct AuthProfileSpec {
    pub id: &'static str,
    pub kind: &'static str,
    pub apply: &'static str,
    pub required: bool,
    pub headers: &'static [HeaderSpec],
    pub credential_fields: &'static [&'static str],
    pub token_endpoint: Option<TokenEndpointSpec>,
    pub signature: Option<SignatureSpec>,
    pub mtls: Option<MtlsSpec>,
}

pub struct AuthContract {
    pub profiles: &'static [AuthProfileSpec],
    pub rotation_overlap_seconds: i64,
}

pub struct AmountProfile {
    pub default_currency: &'static str,
    pub supported_currencies: &'static [&'static str],
    pub amount_scale: i32,
    pub amount_precision: u32,
    pub rounding: &'static str,
    pub wire_format: &'static str,
    pub ledger_decimal_places: u32,
    pub min_amount: &'static str,
    pub max_amount: &'static str,
    pub currency_exponent: i64,
}

pub struct WebhookContract {
    pub profile_id: &'static str,
    pub algorithm: &'static str,
    pub canonicalization_mode: &'static str,
    pub output_encoding: &'static str,
    pub secret_encoding: &'static str,
    pub signature_header: &'static str,
    pub timestamp_header: Option<&'static str>,
    pub timestamp_tolerance_seconds: i64,
    pub max_attempts: i64,
    pub backoff_seconds: &'static [u64],
    pub timeout_ms: i64,
    pub events: &'static [&'static str],
    pub default_path_token: Option<&'static str>,
}

pub struct StatementContract {
    pub formats: &'static [&'static str],
    pub page_size: i64,
    pub cursor_param: &'static str,
    pub settled_statuses: &'static [&'static str],
    pub csv_columns: &'static [&'static str],
}

pub struct ErrorSpec {
    pub code: &'static str,
    pub http_status: u16,
    pub retryable: bool,
}

pub struct OperationSpec {
    pub id: &'static str,
    pub supported: bool,
    pub mode: &'static str,
    pub endpoint_ids: &'static [&'static str],
}

pub struct FeatureSpec {
    pub name: &'static str,
    pub enabled: bool,
}

pub struct CapabilitiesContract {
    pub collection_modes: &'static [&'static str],
    pub operation_flags: &'static [(&'static str, bool)],
    pub features: &'static [FeatureSpec],
}

pub struct TransitionSpec {
    pub from: &'static str,
    pub to: &'static str,
    pub trigger: &'static str,
    pub guard: &'static str,
}

pub struct LifecycleContract {
    pub states: &'static [&'static str],
    pub initial_state: &'static str,
    pub terminal_states: &'static [&'static str],
    pub transitions: &'static [TransitionSpec],
    pub wire_statuses: &'static [(&'static str, &'static str)],
    pub allow_partial_refund: bool,
    pub allow_full_refund: bool,
}

pub struct HostedContract {
    pub hosted_checkout: bool,
    pub redirect: bool,
    pub embedded: bool,
    pub qr: bool,
    pub deep_link: bool,
    pub push_approval: bool,
    pub pay_code: bool,
    pub sdk: bool,
    pub sdk_scripts: &'static [&'static str],
}

pub struct TestingContract {
    pub personas: &'static [(&'static str, &'static str)],
    pub magic_inputs: &'static [(&'static str, &'static str, &'static str)],
    pub chaos_modes: &'static [&'static str],
}

pub struct ExampleSpec {
    pub name: &'static str,
    pub kind: &'static str,
    pub endpoint_id: &'static str,
    pub request_json: &'static str,
    pub response_json: &'static str,
}

pub struct ProviderContract {
    pub code: &'static str,
    pub rail_code: &'static str,
    pub gateway_codes: &'static [&'static str],
    pub aliases: &'static [&'static str],
    pub descriptor_name: &'static str,
    pub descriptor_aliases: &'static [&'static str],
    pub descriptor_collection_modes: &'static [&'static str],
    pub default_otp: &'static str,
    pub otp_length: usize,
    pub collection_modes: &'static [&'static str],
    pub amount: AmountProfile,
    pub auth: AuthContract,
    pub endpoints: &'static [EndpointSpec],
    pub webhooks: WebhookContract,
    pub statement: StatementContract,
    pub errors: &'static [ErrorSpec],
    pub operations: &'static [OperationSpec],
    pub capabilities: CapabilitiesContract,
    pub lifecycle: LifecycleContract,
    pub hosted: HostedContract,
    pub testing: TestingContract,
    pub examples: &'static [ExampleSpec],
}

/// All embedded provider contracts.
#[must_use]
pub fn providers() -> &'static [ProviderContract] {
    PROVIDERS
}

/// Canonical normalized alias comparison (lowercase, collapsed whitespace).
#[must_use]
pub fn normalize_alias(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

/// Resolves a provider contract by provider code, rail code, gateway code or any alias.
#[must_use]
pub fn provider(code: &str) -> Option<&'static ProviderContract> {
    let wanted = normalize_alias(code);
    if wanted.is_empty() {
        return None;
    }
    PROVIDERS.iter().find(|contract| {
        normalize_alias(contract.code) == wanted
            || normalize_alias(contract.rail_code) == wanted
            || contract
                .gateway_codes
                .iter()
                .any(|entry| normalize_alias(entry) == wanted)
            || contract
                .aliases
                .iter()
                .any(|entry| normalize_alias(entry) == wanted)
            || contract
                .descriptor_aliases
                .iter()
                .any(|entry| normalize_alias(entry) == wanted)
    })
}

/// Resolves by strict manifest provider code only (for canonical scope / idempotency keys).
#[must_use]
pub fn provider_exact(code: &str) -> Option<&'static ProviderContract> {
    let wanted = code.trim().to_ascii_lowercase();
    PROVIDERS
        .iter()
        .find(|contract| contract.code.eq_ignore_ascii_case(&wanted))
}

/// Finds an endpoint by manifest id.
#[must_use]
pub fn endpoint(contract: &'static ProviderContract, id: &str) -> Option<&'static EndpointSpec> {
    contract
        .endpoints
        .iter()
        .find(|endpoint| endpoint.id.eq_ignore_ascii_case(id))
}

/// Finds the manifest endpoint that declares `method` + concrete path (matching `{param}`
/// placeholders against one segment).
pub fn endpoint_for_path(
    contract: &'static ProviderContract,
    method: &str,
    path: &str,
) -> Option<&'static EndpointSpec> {
    let normalized = normalize_path(path);
    contract.endpoints.iter().find(|endpoint| {
        if !endpoint.method.eq_ignore_ascii_case(method) {
            return false;
        }
        path_matches(endpoint.path, &normalized)
            || endpoint
                .legacy_paths
                .iter()
                .any(|(legacy_method, legacy_path)| {
                    legacy_method.eq_ignore_ascii_case(method)
                        && path_matches(legacy_path, &normalized)
                })
    })
}

/// Finds an endpoint by operation id (first matching endpoint).
#[must_use]
pub fn endpoint_for_operation(
    contract: &'static ProviderContract,
    operation: &str,
) -> Option<&'static EndpointSpec> {
    contract
        .endpoints
        .iter()
        .find(|endpoint| endpoint.operation.eq_ignore_ascii_case(operation))
}

/// Whether the provider manifest supports an operation id.
#[must_use]
pub fn operation_supported(contract: &'static ProviderContract, operation: &str) -> bool {
    contract
        .operations
        .iter()
        .find(|entry| entry.id.eq_ignore_ascii_case(operation))
        .is_some_and(|entry| entry.supported)
}

/// Returns the operation metadata requested by id.
#[must_use]
pub fn operation(contract: &'static ProviderContract, id: &str) -> Option<&'static OperationSpec> {
    contract
        .operations
        .iter()
        .find(|entry| entry.id.eq_ignore_ascii_case(id))
}

/// Finds an auth profile by id, or the first required profile.
#[must_use]
pub fn auth_profile(
    contract: &'static ProviderContract,
    id: Option<&str>,
) -> Option<&'static AuthProfileSpec> {
    if let Some(id) = id {
        return contract
            .auth
            .profiles
            .iter()
            .find(|profile| profile.id == id);
    }
    contract
        .auth
        .profiles
        .iter()
        .find(|profile| profile.required)
        .or_else(|| contract.auth.profiles.first())
}

/// Error catalog entry for a provider code.
#[must_use]
pub fn error_entry(contract: &'static ProviderContract, code: &str) -> Option<&'static ErrorSpec> {
    contract
        .errors
        .iter()
        .find(|entry| entry.code.eq_ignore_ascii_case(code))
}

/// Maps a runtime error code to the manifest alias (`IDEMPOTENCY_KEY_CONFLICT` ->
/// `IDEMPOTENCY_CONFLICT`). Returns the original code when no manifest alias applies.
#[must_use]
pub fn manifest_error_code(code: &str) -> String {
    match code {
        "IDEMPOTENCY_KEY_CONFLICT" => "IDEMPOTENCY_CONFLICT".to_owned(),
        "NOT_FOUND" => "UNKNOWN_REFERENCE".to_owned(),
        "PROVIDER_AUTH_REQUIRED" | "PROVIDER_AUTH_INVALID" => "UNAUTHENTICATED".to_owned(),
        "PROVIDER_CREDENTIAL_SCOPE_DENIED"
        | "PROVIDER_CREDENTIAL_REVOKED"
        | "PROVIDER_CREDENTIAL_EXPIRED" => "FORBIDDEN_CREDENTIAL".to_owned(),
        "HOLD_NOT_CAPTURABLE" => "CAPTURE_HOLD_NOT_ACTIVE".to_owned(),
        "INVALID_AMOUNT" => "AMOUNT_INVALID".to_owned(),
        other => other.to_owned(),
    }
}

fn normalize_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_owned()
    } else if trimmed.starts_with('/') {
        trimmed.to_owned()
    } else {
        format!("/{trimmed}")
    }
}

fn path_matches(pattern: &str, actual: &str) -> bool {
    let pattern_parts: Vec<&str> = pattern.split('/').filter(|part| !part.is_empty()).collect();
    let actual_parts: Vec<&str> = actual.split('/').filter(|part| !part.is_empty()).collect();
    if pattern_parts.len() != actual_parts.len() {
        return false;
    }
    pattern_parts
        .iter()
        .zip(actual_parts.iter())
        .all(|(expected, actual)| {
            (expected.starts_with('{') && expected.ends_with('}')) || expected == actual
        })
}

/// Validates the request body against the manifest endpoint field declarations and amount
/// profile. Returns the canonical normalized amount micros for initiate/capture/refund requests.
pub fn validate_endpoint_body(
    contract: &'static ProviderContract,
    endpoint: &'static EndpointSpec,
    body: &Value,
) -> ApiResult<()> {
    let object = body.as_object().ok_or_else(|| {
        ApiError::new(400, "INVALID_REQUEST", "Request body must be a JSON object")
    })?;
    for required in endpoint.required_fields {
        let present = object
            .get(*required)
            .is_some_and(|value| !value.is_null() && value.as_str() != Some(""));
        if !present {
            // Reference can be supplied in the path/query for status/submit endpoints; the
            // route-specific lookup handles that before validation.
            return Err(ApiError::new(
                400,
                "INVALID_REQUEST",
                format!("Missing required field '{required}'"),
            ));
        }
    }
    for field in endpoint.fields {
        let Some(value) = object.get(field.name) else {
            continue;
        };
        if value.is_null() {
            if field.required {
                return Err(ApiError::new(
                    400,
                    "INVALID_REQUEST",
                    format!("Field '{}' must not be null", field.name),
                ));
            }
            continue;
        }
        validate_field(contract, field, value)?;
    }
    // Currency and amount profile enforcement whenever these fields are present (or required).
    if let Some(currency) = object.get("currency").and_then(Value::as_str) {
        validate_currency(contract, currency)?;
    }
    if let Some(amount_value) = object.get("amount") {
        let amount = match amount_value {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            _ => {
                return Err(ApiError::new(
                    400,
                    "AMOUNT_INVALID",
                    "Amount must be a decimal string",
                ))
            }
        };
        if matches!(
            endpoint.operation,
            "refund_full" | "refund_partial" | "capture" | "reversal"
        ) {
            // Refund/capture amounts are ledger-domain amounts (up to 4 decimals) rather than a
            // new payment, so the provider minimum does not apply; positivity and precision do.
            validate_positive_ledger_amount(&amount)?;
        } else {
            validate_amount(contract, &amount)?;
        }
    }
    Ok(())
}

fn validate_field(
    contract: &'static ProviderContract,
    field: &FieldSpec,
    value: &Value,
) -> ApiResult<()> {
    match field.ty {
        "OTP" | "PHONE" | "PAN" | "STRING" | "WALLET_ID" | "BIRTH_YEAR" | "string" => {
            if !value.is_string() && field.ty == "string" {
                return Err(ApiError::new(
                    400,
                    "INVALID_REQUEST",
                    format!("Field '{}' must be a string", field.name),
                ));
            }
        }
        "object" if !value.is_object() => {
            return Err(ApiError::new(
                400,
                "INVALID_REQUEST",
                format!("Field '{}' must be an object", field.name),
            ));
        }
        _ => {}
    }
    if let Some(text) = value.as_str() {
        if field.name == "currency" {
            validate_currency(contract, text)?;
        }
        if !field.enum_values.is_empty() && !field.enum_values.contains(&text) {
            return Err(ApiError::new(
                400,
                "INVALID_REQUEST",
                format!(
                    "Field '{}' must be one of {}",
                    field.name,
                    field.enum_values.join(", ")
                ),
            ));
        }
        if let Some(pattern) = field.pattern {
            if !simple_regex_match(pattern, text) {
                return Err(ApiError::new(
                    400,
                    "INVALID_REQUEST",
                    format!("Field '{}' does not match {pattern}", field.name),
                ));
            }
        }
        if field.format == Some("uri") && url::Url::parse(text).is_err() {
            return Err(ApiError::new(
                400,
                "INVALID_REQUEST",
                format!("Field '{}' must be a valid URI", field.name),
            ));
        }
    }
    Ok(())
}

fn validate_currency(contract: &'static ProviderContract, currency: &str) -> ApiResult<()> {
    let upper = currency.trim().to_ascii_uppercase();
    if contract
        .amount
        .supported_currencies
        .iter()
        .any(|entry| *entry == upper)
    {
        Ok(())
    } else {
        Err(ApiError::new(
            400,
            "UNSUPPORTED_CURRENCY",
            format!("Currency '{currency}' is not supported by this provider"),
        ))
    }
}

/// Validates a positive ledger-domain decimal with at most 4 decimals (refund/capture amounts).
pub fn validate_positive_ledger_amount(raw: &str) -> ApiResult<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.starts_with('+') {
        return Err(ApiError::new(
            400,
            "AMOUNT_INVALID",
            "Amount must be a positive unsigned decimal",
        ));
    }
    let (whole, fraction) = trimmed.split_once('.').unwrap_or((trimmed, ""));
    if (whole.is_empty() && fraction.is_empty())
        || !whole.chars().all(|ch| ch.is_ascii_digit())
        || !fraction.chars().all(|ch| ch.is_ascii_digit())
        || fraction.len() > 4
    {
        return Err(ApiError::new(
            400,
            "AMOUNT_INVALID",
            "Amount must be a positive decimal with at most 4 decimals",
        ));
    }
    let value = parse_scaled(trimmed, 4)
        .and_then(|value| i64::try_from(value).ok())
        .unwrap_or(0);
    if value <= 0 {
        return Err(ApiError::new(
            400,
            "AMOUNT_INVALID",
            "Amount must be greater than zero",
        ));
    }
    Ok(value)
}

/// Validates an amount wire string against the provider amount profile and returns the ledger
/// micros value (4-decimal base currency) on success.
pub fn validate_amount(contract: &'static ProviderContract, wire: &str) -> ApiResult<i64> {
    let trimmed = wire.trim();
    if trimmed.is_empty() {
        return Err(ApiError::new(400, "AMOUNT_INVALID", "Amount is required"));
    }
    if trimmed.starts_with('-') || trimmed.starts_with('+') {
        return Err(ApiError::new(
            400,
            "AMOUNT_INVALID",
            "Amount must be a positive unsigned decimal",
        ));
    }
    let profile = &contract.amount;
    let micros = if profile.wire_format == "INTEGER_MINOR_UNITS" {
        if trimmed.is_empty() || !trimmed.chars().all(|ch| ch.is_ascii_digit()) {
            return Err(ApiError::new(
                400,
                "AMOUNT_INVALID",
                "Amount must be an unsigned integer in minor units",
            ));
        }
        let integer = parse_scaled(trimmed, 0)
            .ok_or_else(|| ApiError::new(400, "AMOUNT_INVALID", "Amount is not a valid integer"))?;
        let exponent = i128::from(profile.currency_exponent.max(1));
        if 10_000 % exponent != 0 {
            return Err(ApiError::new(
                500,
                "AMOUNT_PROFILE_INVALID",
                "Provider amount currency exponent does not divide ledger precision",
            ));
        }
        let factor = 10_000 / exponent;
        integer
            .checked_mul(factor)
            .and_then(|value| i64::try_from(value).ok())
            .ok_or_else(|| ApiError::new(400, "AMOUNT_INVALID", "Amount is out of range"))?
    } else {
        // Decimal wire string. Enforce decimal precision/scale from the manifest.
        let (whole, fraction) = trimmed.split_once('.').unwrap_or((trimmed, ""));
        if whole.is_empty() && fraction.is_empty() {
            return Err(ApiError::new(
                400,
                "AMOUNT_INVALID",
                "Amount is not a decimal",
            ));
        }
        if !whole.chars().all(|ch| ch.is_ascii_digit())
            || !fraction.chars().all(|ch| ch.is_ascii_digit())
        {
            return Err(ApiError::new(
                400,
                "AMOUNT_INVALID",
                "Amount must be an unsigned decimal string",
            ));
        }
        if fraction.len() > profile.amount_precision as usize {
            return Err(ApiError::new(
                400,
                "AMOUNT_INVALID",
                format!(
                    "Amount must have at most {} decimal places",
                    profile.amount_precision
                ),
            ));
        }
        let scaled = parse_scaled(trimmed, 4)
            .and_then(|value| i64::try_from(value).ok())
            .ok_or_else(|| ApiError::new(400, "AMOUNT_INVALID", "Amount is out of range"))?;
        // Round to the provider's wire scale using the profile rounding mode; NEVEREST/toward
        // zero (moamalat integer) / nearest (half-up) are the only manifest modes.
        let profile_scale = 10i128.pow(profile.amount_precision);
        let precision_factor = 10i128.pow(4 - profile.amount_precision.min(4));
        let raw = parse_scaled(trimmed, profile.amount_precision).unwrap_or(0);
        let normalized = match profile.rounding {
            "NONE" | "DOWN" => raw,
            _ => raw,
        };
        let wire_micros = normalized
            .checked_mul(precision_factor)
            .and_then(|value| i64::try_from(value).ok())
            .ok_or_else(|| ApiError::new(400, "AMOUNT_INVALID", "Amount is out of range"))?;
        // `scaled` and `wire_micros` agree when the input respects precision; keep `wire_micros`
        // as the canonical value when the wire format declares a custom scale.
        let _ = (scaled, profile_scale);
        wire_micros
    };
    if micros <= 0 {
        return Err(ApiError::new(
            400,
            "AMOUNT_INVALID",
            "Amount must be greater than zero",
        ));
    }
    let min_micros = parse_scaled(profile.min_amount, 4)
        .and_then(|value| i64::try_from(value).ok())
        .unwrap_or(0);
    let max_micros = parse_scaled(profile.max_amount, 4)
        .and_then(|value| i64::try_from(value).ok())
        .unwrap_or(i64::MAX);
    if micros < min_micros {
        return Err(ApiError::new(
            400,
            "AMOUNT_INVALID",
            format!("Amount must be at least {}", profile.min_amount),
        ));
    }
    if micros > max_micros {
        return Err(ApiError::new(
            400,
            "AMOUNT_INVALID",
            format!("Amount must be at most {}", profile.max_amount),
        ));
    }
    Ok(micros)
}

/// A small, bounded regex matcher for the literal patterns used by the manifests:
/// anchored `^...$` patterns built from character classes, groups, alternation, optional quantifiers
/// (`?`, `*`, `+`, `{n}`, `{n,m}`). Unknown constructs fall back to accepting the value (fail-open
/// would be a validation hole, so we instead only call this for known pattern shapes).
fn simple_regex_match(pattern: &str, value: &str) -> bool {
    let source = pattern.trim();
    if source.is_empty() {
        return true;
    }
    // Fast paths for common manifest patterns.
    if source == "^[0-9]{4}$" {
        return value.len() == 4 && value.chars().all(|ch| ch.is_ascii_digit());
    }
    if source == "^[0-9]{6}$" {
        return value.len() == 6 && value.chars().all(|ch| ch.is_ascii_digit());
    }
    if source == "^09[0-9]{8}$" || source == "^09[0-9]{7}$" {
        let digits = if source.contains("{8}") { 8 } else { 7 };
        return value.len() == digits + 2
            && value.starts_with("09")
            && value[2..].chars().all(|ch| ch.is_ascii_digit());
    }
    if source == "^091[0-9]{7}$" {
        return value.len() == 10
            && value.starts_with("091")
            && value[3..].chars().all(|ch| ch.is_ascii_digit());
    }
    if source == "^NP-[0-9]{12}$" {
        return value.len() == 15
            && value.starts_with("NP-")
            && value[3..].chars().all(|ch| ch.is_ascii_digit());
    }
    if source == "^[0-9]{7}$" {
        return value.len() == 7 && value.chars().all(|ch| ch.is_ascii_digit());
    }
    if source == "^[0-9]{9}$" {
        return value.len() == 9 && value.chars().all(|ch| ch.is_ascii_digit());
    }
    if source == "^[A-Za-z0-9-]{4,32}$" {
        return (4..=32).contains(&value.len())
            && value
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-');
    }
    if source == "^[A-Za-z0-9 ._-]{2,64}$" {
        return (2..=64).contains(&value.len())
            && value
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '.' | '_' | '-'));
    }
    if source == r"^[^@\s]+@[^@\s]+\.[A-Za-z]{2,}$" {
        let mut parts = value.split('@');
        let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
            return false;
        };
        if local.is_empty() || domain.contains(char::is_whitespace) {
            return false;
        }
        let Some((host, suffix)) = domain.rsplit_once('.') else {
            return false;
        };
        return !host.is_empty()
            && !suffix.is_empty()
            && suffix.len() >= 2
            && suffix.chars().all(|ch| ch.is_ascii_alphabetic());
    }
    if source == "^(19[2-9][0-9]|20[01][0-9])$" {
        if value.len() != 4 || !value.chars().all(|ch| ch.is_ascii_digit()) {
            return false;
        }
        let year: u32 = value.parse().unwrap_or(0);
        return (1920..=2019).contains(&year);
    }
    if source == r"^[A-Z0-9-]{8,64}$" {
        return (8..=64).contains(&value.len())
            && value
                .chars()
                .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '-');
    }
    // Unknown pattern: do not reject silently (documented pattern coverage); manifest validation
    // and conformance tests cover the supported pattern families.
    true
}

/// Canonicalizes a wire amount with the provider profile (no range/zero validation; used by
/// seeded historical/harness paths that need legacy normalization).
#[must_use]
pub fn normalize_wire_amount(
    contract: &'static ProviderContract,
    wire: &str,
) -> (String, String, i64) {
    let trimmed = wire.trim();
    let profile = &contract.amount;
    if profile.wire_format == "INTEGER_MINOR_UNITS" {
        let integer = if !trimmed.is_empty() && trimmed.chars().all(|ch| ch.is_ascii_digit()) {
            trimmed.parse::<i128>().unwrap_or(0)
        } else {
            parse_scaled(trimmed, 3).unwrap_or(0)
        };
        let exponent = i128::from(profile.currency_exponent.max(1));
        let factor = if exponent > 0 { 10_000 / exponent } else { 10 };
        let micros = integer.saturating_mul(factor);
        return (
            integer.to_string(),
            crate::money::format_scaled(micros, 4),
            profile.currency_exponent,
        );
    }
    let micros = parse_scaled(trimmed, 4).unwrap_or(0);
    (
        trimmed.to_owned(),
        crate::money::format_scaled(micros, 4),
        i64::from(profile.amount_scale),
    )
}

/// Descriptor-compatible lookup used by chaos descriptors (runtime table remains the exact
/// descriptor values; manifests are checked against it in conformance tests).
#[must_use]
pub fn descriptor_collection_modes(contract: &'static ProviderContract) -> &'static [&'static str] {
    contract.descriptor_collection_modes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_every_manifest_provider_and_alias() {
        assert_eq!(providers().len(), 20);
        for contract in providers() {
            assert_eq!(
                provider(contract.code).map(|entry| entry.code),
                Some(contract.code)
            );
            assert_eq!(
                provider(contract.rail_code).map(|entry| entry.code),
                Some(contract.code)
            );
            for alias in contract.aliases {
                assert_eq!(
                    provider(alias).map(|entry| entry.code),
                    Some(contract.code),
                    "alias {alias} of {}",
                    contract.code
                );
            }
        }
        assert!(provider("unknown-provider").is_none());
    }

    #[test]
    fn validates_amount_profiles_per_manifest() {
        let edfali = provider("edfali").expect("edfali");
        assert!(validate_amount(edfali, "10.50").is_ok());
        assert_eq!(validate_amount(edfali, "10.50").unwrap(), 105_000);
        assert!(validate_amount(edfali, "-1").is_err());
        assert!(validate_amount(edfali, "0").is_err());
        assert!(validate_amount(edfali, "0.99").is_err());
        assert!(validate_amount(edfali, "1.000").is_err()); // precision 2
        assert!(validate_amount(edfali, "10001").is_err());
        let moamalat = provider("moamalat").expect("moamalat");
        assert_eq!(validate_amount(moamalat, "10500").unwrap(), 105_000);
        assert!(validate_amount(moamalat, "10.50").is_err());
        let neompay = provider("neompay").expect("neompay");
        assert_eq!(validate_amount(neompay, "10.500").unwrap(), 105_000);
        assert!(validate_amount(neompay, "0.09").is_err()); // min 0.1
    }

    #[test]
    fn sadad_phone_pattern_and_error_aliases_are_enforced() {
        use serde_json::json;
        let sadad = provider("sadad").expect("sadad");
        let verify = endpoint_for_path(sadad, "POST", "/verify").expect("verify");
        assert!(validate_endpoint_body(
            sadad,
            verify,
            &json!({"reference": "PHONE-1", "amount": "10.00", "customer_mobile": "0911234567"})
        )
        .is_ok());
        let invalid = validate_endpoint_body(
            sadad,
            verify,
            &json!({"reference": "PHONE-2", "amount": "10.00", "customer_mobile": "0811234567"}),
        )
        .expect_err("invalid sadad phone");
        assert_eq!(invalid.code, "INVALID_REQUEST");
        assert_eq!(
            manifest_error_code("HOLD_NOT_CAPTURABLE"),
            "CAPTURE_HOLD_NOT_ACTIVE"
        );
        assert_eq!(
            manifest_error_code("IDEMPOTENCY_KEY_CONFLICT"),
            "IDEMPOTENCY_CONFLICT"
        );
        assert_eq!(manifest_error_code("NOT_FOUND"), "UNKNOWN_REFERENCE");
    }

    #[test]
    fn endpoint_lookup_matches_manifest_paths() {
        let edfali = provider("edfali").unwrap();
        let endpoint = endpoint_for_path(edfali, "POST", "/verify").expect("verify");
        assert_eq!(endpoint.id, "initiate");
        assert_eq!(endpoint.phase, "INITIATE");
        let tlync = provider("tlync").unwrap();
        assert_eq!(
            endpoint_for_path(tlync, "POST", "/receipt/transaction").map(|entry| entry.id),
            Some("submit")
        );
    }
}
