//! The unified integration spec: closed vocabulary, typed model and the Zod-equivalent decoder.
//!
//! Port of `core-back/engine/specImporter/specSchema.ts` (651 lines). The typed structs follow the
//! Zod object property order so `serde_json` reproduces `JSON.stringify(normalizedSpec)` (the
//! gateway-version snapshot) byte for byte, defaults included.
//!
//! The decoder reproduces Zod v4's issue paths and messages: the diagnostics are handed back to the
//! external AI, so a changed message would change the repair turn.

#![forbid(unsafe_code)]

use serde::Serialize;
use serde_json::{Map, Value};

/// `SPEC_VERSION`.
pub const SPEC_VERSION: &str = "1.0";
/// Evolution Spec v1.1 (`E-F09`).
pub const SPEC_VERSION_1_1: &str = "1.1";
/// Supported Integration Spec versions (`E-F09`).
pub const SPEC_VERSIONS: [&str; 2] = [SPEC_VERSION, SPEC_VERSION_1_1];
/// Supported confirmation channel acknowledgement modes (`E-F07` / `E-F09`).
pub const SPEC_ACK_MODES: [&str; 2] = ["SYNC", "ASYNC"];

// ---------------------------------------------------------------------------
// The closed lists (the single source of truth for the transcript)
// ---------------------------------------------------------------------------

pub const SPEC_AUTH_METHODS: [&str; 10] = [
    "NONE",
    "API_KEY",
    "PERMANENT_TOKEN",
    "TOKEN_ENDPOINT",
    "REFRESH_TOKEN",
    "USERNAME_PASSWORD",
    "BASIC",
    "REQUEST_SIGNATURE",
    "OAUTH2_CLIENT_CREDENTIALS",
    "MUTUAL_TLS",
];

pub const SPEC_AUTH_APPLY: [&str; 3] = ["HEADER", "QUERY", "BODY"];
pub const SPEC_GATEWAY_KINDS: [&str; 4] = ["DIRECT", "AGGREGATOR", "NATIVE_ADAPTER", "INTERNAL"];
pub const SPEC_ENVIRONMENTS: [&str; 2] = ["SANDBOX", "LIVE"];

pub const SPEC_FLOW_PHASES: [&str; 10] = [
    "CREDENTIAL_CHECK",
    "PRE_INITIATE",
    "INITIATE",
    "SUBMIT",
    "VERIFY",
    "CANCEL",
    "REFUND",
    "VOID",
    "CAPTURE",
    "SETTLEMENT_FETCH",
];

pub const SPEC_STEP_TYPES: [&str; 6] = ["HTTP", "COMPUTE", "RENDER", "WAIT", "ASSERT", "BRANCH"];
pub const SPEC_STEP_METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];
pub const SPEC_SIDE_EFFECTS: [&str; 3] = ["READ_ONLY", "SENDS_NOTIFICATION", "MOVES_MONEY"];
pub const SPEC_RETRY_POLICIES: [&str; 3] = ["SAFE", "SAFE_WITH_COOLDOWN", "NEVER"];
pub const SPEC_CONTENT_TYPES: [&str; 6] = [
    "application/json",
    "application/x-www-form-urlencoded",
    "multipart/form-data",
    "application/xml",
    "text/xml",
    "text/plain",
];

pub const SPEC_PARAMETER_PLACES: [&str; 7] = [
    "HEADERS",
    "QUERY",
    "PATH",
    "BODY",
    "FORM",
    "MULTIPART",
    "XML",
];

pub const SPEC_PARAMETER_SOURCES: [&str; 14] = [
    "GATEWAY_META",
    "ROUTE_META",
    "CREDENTIAL",
    "ATTEMPT",
    "CUSTOMER_FIELD",
    "STATE",
    "PREVIOUS_RESPONSE",
    "URLS",
    "CLIENT_CONTEXT",
    "CONSTANT",
    "NOW",
    "RANDOM",
    "COMPUTED",
    "CRYPTO_SIGNATURE",
];

pub const SPEC_OUTPUT_STORES: [&str; 6] = [
    "STATE",
    "PUBLIC",
    "SETTLED_AMOUNT",
    "PROVIDER_FEE",
    "PROVIDER_REF",
    "NETWORK_REF",
];

pub const SPEC_STATUS_OPS: [&str; 5] = ["equals", "not_equals", "in", "exists", "matches"];
pub const SPEC_CANONICAL_STATUSES: [&str; 5] = [
    "AWAITING_CUSTOMER",
    "VERIFYING",
    "SUCCEEDED",
    "FAILED",
    "UNKNOWN",
];

pub const SPEC_COLLECTION_MODES: [&str; 9] = [
    "OTP_PULL",
    "REDIRECT",
    "EMBEDDED",
    "PUSH_APPROVAL",
    "QR_DISPLAY",
    "PAY_CODE",
    "DEEP_LINK",
    "MANUAL",
    "HYBRID",
];

pub const SPEC_RAIL_FIELD_TYPES: [&str; 9] = [
    "PHONE",
    "NUMBER",
    "STRING",
    "OTP",
    "BIRTH_YEAR",
    "CARD_NUMBER",
    "PAN",
    "WALLET_ID",
    "FROM_LIST",
];

pub const SPEC_SENSITIVITY: [&str; 3] = ["NORMAL", "SENSITIVE", "PAN"];

pub const SPEC_CREDENTIAL_POLICIES: [&str; 3] =
    ["PLATFORM", "MERCHANT_REQUIRED", "MERCHANT_OR_PLATFORM"];

pub const SPEC_ROUTING_STRATEGIES: [&str; 3] = ["EFFECTIVE_COST", "STRICT_PRIORITY", "WEIGHTED"];

pub const SPEC_CRYPTO_ALGORITHMS: [&str; 4] =
    ["HMAC_SHA256", "HMAC_SHA512", "RSA_SHA256", "SHA256"];
pub const SPEC_CRYPTO_PURPOSES: [&str; 2] = ["OUTBOUND_SIGN", "INBOUND_VERIFY"];
pub const SPEC_KEY_ENCODINGS: [&str; 3] = ["UTF8", "HEX", "BASE64"];
pub const SPEC_OUTPUT_ENCODINGS: [&str; 3] = ["HEX_LOWER", "HEX_UPPER", "BASE64"];
pub const SPEC_CANONICALIZATION_MODES: [&str; 6] = [
    "SORTED_KEY_VALUE_AMP",
    "SORTED_VALUES_HASH",
    "TEMPLATE_STRING",
    "JSON_CANONICAL",
    "RAW_BODY",
    "TIMESTAMP_DOT_RAW_BODY",
];

pub const SPEC_CHANNEL_TYPES: [&str; 6] = [
    "WEBHOOK",
    "RETURN_URL",
    "BROWSER_CALLBACK",
    "POLL",
    "STATEMENT",
    "OPERATOR",
];

pub const SPEC_VERIFY_METHODS: [&str; 7] = [
    "HMAC_BODY",
    "HASH_FIELDS",
    "SORTED_VALUES_HASH",
    "RSA",
    "SHARED_TOKEN",
    "IP_ONLY",
    "NONE_PLUS_INQUIRY",
];

pub const SPEC_BODY_FORMATS: [&str; 3] = ["JSON", "FORM", "XML"];

pub const SPEC_ERROR_CLASSIFICATIONS: [&str; 5] = [
    "RETRYABLE_OTP",
    "TERMINAL_DECLINE",
    "LIMIT_EXCEEDED",
    "GATEWAY_FAULT",
    "AMBIGUOUS",
];

pub const SPEC_AMOUNT_ROUNDING: [&str; 4] = ["NONE", "NEAREST", "UP", "DOWN"];
pub const SPEC_AMOUNT_FORMATS: [&str; 3] = ["STRING_DECIMAL", "INTEGER_MINOR_UNITS", "NUMBER"];

/// The transform operations the engine accepts. Aliased from the flow engine so the transcript
/// can never advertise an operation the engine does not have (the TS test asserts the same).
pub const SPEC_TRANSFORM_OPERATIONS: [&str; 39] = pg_flow_engine::transform::TRANSFORM_OPERATIONS;

/// The five client actions a RENDER step accepts.
pub const SPEC_RENDER_ACTIONS: [&str; 5] = [
    "SHOW_OTP_FORM",
    "HTTP_REDIRECT",
    "RENDER_EMBEDDED",
    "SHOW_QR_OR_CODE",
    "SHOW_PUSH_OR_TRANSFER",
];

pub const SPEC_IDEMPOTENCY_MODES: [&str; 3] = ["NONE", "HEADER", "BODY_FIELD"];

// ---------------------------------------------------------------------------
// The typed model (property order == the Zod object order)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct IntegrationSpec {
    pub spec_version: String,
    pub gateway: GatewaySpec,
    pub environments: Vec<EnvironmentSpec>,
    pub auth: Vec<AuthSpec>,
    pub required_credentials: Vec<RequiredCredentialSpec>,
    pub settings: GatewaySettingsSpec,
    pub rail: RailSpec,
    pub rail_fields: Vec<RailFieldSpec>,
    pub rail_route: RailRouteSpec,
    pub crypto_profiles: Vec<CryptoProfileSpec>,
    pub flows: Vec<FlowSpec>,
    pub confirmation_channels: Vec<ConfirmationChannelSpec>,
    pub error_maps: Vec<ErrorMapSpec>,
    pub status_rules: Vec<FlowStatusRuleSpec>,
    pub test_vectors: Vec<TestVectorSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trusted_success_statuses: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_action_mapping: Option<Map<String, Value>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GatewaySpec {
    pub code: String,
    pub name: String,
    pub operator: String,
    pub country: String,
    pub aliases: Vec<String>,
    pub kind: String,
    pub risk_class: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct EnvironmentSpec {
    pub env: String,
    pub base_urls: Map<String, Value>,
    pub allowed_hosts: Vec<String>,
    pub inbound_ip_allowlist: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AuthSpec {
    pub env: String,
    pub method: String,
    pub apply: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_period_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature_header: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp_header: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature_algorithm: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_config: Option<Map<String, Value>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RequiredCredentialSpec {
    pub key: String,
    pub is_secret: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "type")]
    pub credential_type: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GatewaySettingsSpec {
    pub amount_scale: i64,
    pub amount_precision: i64,
    pub amount_rounding: String,
    pub amount_format: String,
    pub reference_format: Map<String, Value>,
    pub session_ttl_seconds: i64,
    pub otp_ttl_seconds: i64,
    pub otp_resend_cooldown_seconds: i64,
    pub max_otp_attempts: i64,
    pub supports_status_check: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_check_min_age_seconds: Option<i64>,
    pub supports_idempotency_key: bool,
    pub supports_cancel: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate_limit_per_second: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concurrency_cap: Option<i64>,
    pub timeout_ms: i64,
    pub max_response_bytes: i64,
    pub gateway_timezone: String,
}

impl Default for GatewaySettingsSpec {
    fn default() -> Self {
        Self {
            amount_scale: 1,
            amount_precision: 2,
            amount_rounding: "NONE".to_owned(),
            amount_format: "STRING_DECIMAL".to_owned(),
            reference_format: Map::new(),
            session_ttl_seconds: 1200,
            otp_ttl_seconds: 300,
            otp_resend_cooldown_seconds: 60,
            max_otp_attempts: 3,
            supports_status_check: true,
            status_check_min_age_seconds: None,
            supports_idempotency_key: false,
            supports_cancel: true,
            rate_limit_per_second: None,
            concurrency_cap: None,
            timeout_ms: 15000,
            max_response_bytes: 2097152,
            gateway_timezone: "Africa/Tripoli".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RailSpec {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    pub collection_mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub_modes: Option<Vec<String>>,
    pub currency: String,
    pub capabilities: CapabilitiesSpec,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions_ar: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions_en: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CapabilitiesSpec {
    pub refund: bool,
    pub partial_refund: bool,
    pub void: bool,
    pub capture: bool,
    pub recurring: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RailFieldSpec {
    pub key: String,
    #[serde(rename = "type")]
    pub field_type: String,
    pub label_ar: String,
    pub label_en: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder_ar: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder_en: Option<String>,
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_length: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_length: Option<i64>,
    pub sensitivity: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    pub order_index: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RailRouteSpec {
    pub credential_policy: String,
    pub priority: i64,
    pub routing_strategy: String,
    pub weight: i64,
    pub cost_model: CostModelSpec,
    pub mismatch_policy: MismatchPolicySpec,
    pub min_amount: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_amount: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_cap_amount: Option<String>,
    pub scope: Map<String, Value>,
}

impl Default for RailRouteSpec {
    fn default() -> Self {
        Self {
            credential_policy: "PLATFORM".to_owned(),
            priority: 100,
            routing_strategy: "EFFECTIVE_COST".to_owned(),
            weight: 100,
            cost_model: CostModelSpec::default(),
            mismatch_policy: MismatchPolicySpec::default(),
            min_amount: "0.0001".to_owned(),
            max_amount: None,
            daily_cap_amount: None,
            scope: Map::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CostModelSpec {
    pub calc_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flat: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<String>,
    pub accrue_fee_at_confirm: bool,
}

impl Default for CostModelSpec {
    fn default() -> Self {
        Self {
            calc_type: "FLAT".to_owned(),
            flat: None,
            percent: None,
            min: None,
            max: None,
            accrue_fee_at_confirm: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MismatchPolicySpec {
    pub tolerance_amount: String,
    pub underpay_action: String,
    pub overpay_action: String,
}

impl Default for MismatchPolicySpec {
    fn default() -> Self {
        Self {
            tolerance_amount: "0.0000".to_owned(),
            underpay_action: "ACCEPT".to_owned(),
            overpay_action: "ACCEPT".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CryptoProfileSpec {
    pub name: String,
    pub purpose: String,
    pub algorithm: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret_key_ref: Option<String>,
    pub secret_key_encoding: String,
    pub canonicalization_mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template_string: Option<String>,
    pub included_fields: Vec<String>,
    pub excluded_fields: Vec<String>,
    pub output_encoding: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct FlowSpec {
    pub phase: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub_mode: Option<String>,
    pub steps: Vec<FlowStepSpec>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct FlowStepSpec {
    pub id: String,
    pub order_index: i64,
    #[serde(rename = "type")]
    pub step_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url_template: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xml_template: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
    pub side_effect: String,
    pub retry_policy: String,
    pub point_of_no_return: bool,
    pub idempotency_config: IdempotencyConfigSpec,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compute: Option<ComputeSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub render: Option<RenderSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<WaitSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assertions: Option<Vec<AssertionSpec>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<BranchSpec>,
    pub parameters: Vec<StepParameterSpec>,
    pub outputs: Vec<StepOutputSpec>,
    pub status_rules: Vec<StatusRuleSpec>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IdempotencyConfigSpec {
    pub mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_template: Option<String>,
}

impl Default for IdempotencyConfigSpec {
    fn default() -> Self {
        Self {
            mode: "NONE".to_owned(),
            key_name: None,
            source_template: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ComputeSpec {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transforms: Option<Vec<TransformPipeSpec>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RenderSpec {
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<Map<String, Value>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct WaitSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AssertionSpec {
    pub selector: String,
    pub op: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct BranchSpec {
    pub selector: String,
    pub op: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub then_step_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub else_step_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct StepParameterSpec {
    pub place: String,
    pub key: String,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub constant_value: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crypto_profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transforms: Option<Vec<TransformPipeSpec>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct StepOutputSpec {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transforms: Option<Vec<TransformPipeSpec>>,
    pub store_as: String,
    pub required: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct StatusRuleSpec {
    pub selector: String,
    pub op: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    pub canonical_status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canonical_substatus: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canonical_error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct FlowStatusRuleSpec {
    pub phase: String,
    pub selector: String,
    pub op: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    pub canonical_status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canonical_substatus: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canonical_error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ConfirmationChannelSpec {
    #[serde(rename = "type")]
    pub channel_type: String,
    pub path_token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crypto_profile: Option<String>,
    pub verify_method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature_header: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp_selector: Option<String>,
    pub timestamp_tolerance_sec: i64,
    pub ip_allowlist: Vec<String>,
    pub body_format: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correlation_selector: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dedupe_key_selector: Option<String>,
    pub event_map: Map<String, Value>,
    pub must_inquire: bool,
    pub ack_status: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ack_body_template: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ack_mode: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ErrorMapSpec {
    pub gateway_code: String,
    pub canonical_error: String,
    pub classification: String,
    pub retryable: bool,
    pub counts_toward_lockout: bool,
    pub counts_toward_breaker: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub customer_message_ar: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub customer_message_en: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator_hint: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TestVectorSpec {
    pub name: String,
    pub phase: String,
    pub request: Map<String, Value>,
    pub response: Value,
    pub expect: ExpectSpec,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ExpectSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extractions: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<SignatureExpectSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wire_amount: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SignatureExpectSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    pub expected: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TransformPipeSpec {
    pub op: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<Value>>,
}

// ---------------------------------------------------------------------------
// Diagnostics and the decoder
// ---------------------------------------------------------------------------

/// One Zod issue, already formatted like `zodToDiagnostics` (`path` + `message`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaIssue {
    pub path: String,
    pub message: String,
}

impl SchemaIssue {
    /// The diagnostic the verification report carries (code always `SCHEMA_INVALID`).
    #[must_use]
    pub fn message_for_ai(&self) -> String {
        let target = if self.path.is_empty() {
            "(root)".to_owned()
        } else {
            self.path.clone()
        };
        format!(
            "Fix the value at '{target}' so it matches the transcript's JSON schema: {}.",
            self.message
        )
    }
}

/// Decodes and validates the integration spec, applying every Zod default.
///
/// The error list is ordered exactly like Zod's issue list: object fields in declaration order,
/// then the unknown-key issue, then the next sibling.
pub fn decode_integration_spec(input: &Value) -> Result<IntegrationSpec, Vec<SchemaIssue>> {
    let mut decoder = Decode::default();
    let spec = decoder.integration_spec(input);
    if decoder.issues.is_empty() {
        Ok(spec)
    } else {
        Err(decoder.issues)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    Key(String),
    Index(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Path(Vec<Segment>);

impl Path {
    fn root() -> Self {
        Self(Vec::new())
    }

    fn key(&self, key: &str) -> Self {
        let mut segments = self.0.clone();
        segments.push(Segment::Key(key.to_owned()));
        Self(segments)
    }

    fn index(&self, index: usize) -> Self {
        let mut segments = self.0.clone();
        segments.push(Segment::Index(index));
        Self(segments)
    }

    /// `zodToDiagnostics`' path formatter: `flows[0].steps[1].url_template`.
    fn format(&self) -> String {
        let mut out = String::new();
        for segment in &self.0 {
            match segment {
                Segment::Key(key) => {
                    if !out.is_empty() {
                        out.push('.');
                    }
                    out.push_str(key);
                }
                Segment::Index(index) => {
                    out.push('[');
                    out.push_str(&index.to_string());
                    out.push(']');
                }
            }
        }
        out
    }
}

#[derive(Default)]
struct Decode {
    issues: Vec<SchemaIssue>,
}

fn received(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

/// `String.prototype.length`: zod counts UTF-16 code units.
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn one_of_message(options: &[&str]) -> String {
    let quoted: Vec<String> = options.iter().map(|value| format!("\"{value}\"")).collect();
    format!("Invalid option: expected one of {}", quoted.join("|"))
}

/// JS `JSON.parse`+"stringify" round-trip: an integral double prints without a fraction.
#[must_use]
pub fn js_normalise_value(value: &Value) -> Value {
    match value {
        Value::Number(number) => {
            if let Some(float) = number.as_f64() {
                if float.fract() == 0.0 && float.abs() < 9_007_199_254_740_992.0 {
                    if float == 0.0 {
                        return Value::Number(serde_json::Number::from(0));
                    }
                    if let Ok(int) = i64::try_from(float as i128) {
                        return Value::Number(serde_json::Number::from(int));
                    }
                }
            }
            value.clone()
        }
        Value::Array(items) => Value::Array(items.iter().map(js_normalise_value).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), js_normalise_value(item)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `createHash("sha256").update(JSON.stringify(value))` compatible serialisation.
///
/// Structs serialise in declaration order (the Zod insertion order) and the maps keep the input
/// order (`serde_json/preserve_order`), so this is the snapshot string the TS materializer hashes.
#[must_use]
pub fn js_json_stringify(value: &Value) -> String {
    serde_json::to_string(&js_normalise_value(value)).unwrap_or_default()
}

/// The `JSON.stringify(spec)` snapshot of a normalised spec.
#[must_use]
pub fn snapshot_json(spec: &IntegrationSpec) -> String {
    let value = serde_json::to_value(spec).unwrap_or(Value::Null);
    js_json_stringify(&value)
}

#[derive(Clone, Copy, Default)]
struct StrRule {
    trim: bool,
    min: Option<usize>,
    max: Option<usize>,
    exact: Option<usize>,
    pattern: Option<Pattern>,
    pattern_message: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pattern {
    LowerSlug,
    SnakeCase,
    StepSlug,
    UrlSafe,
    Decimal,
}

impl Pattern {
    fn matches(self, value: &str) -> bool {
        match self {
            Self::LowerSlug => {
                !value.is_empty()
                    && value.chars().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-'
                    })
            }
            Self::SnakeCase => {
                let mut chars = value.chars();
                match chars.next() {
                    Some(first) if first.is_ascii_lowercase() => {}
                    _ => return false,
                }
                chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            }
            Self::StepSlug => {
                let mut chars = value.chars();
                match chars.next() {
                    Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => {}
                    _ => return false,
                }
                chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
            }
            Self::UrlSafe => {
                !value.is_empty()
                    && value
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            }
            Self::Decimal => {
                let unsigned = value.strip_prefix('-').unwrap_or(value);
                let mut parts = unsigned.split('.');
                let Some(integer) = parts.next() else {
                    return false;
                };
                if integer.is_empty() || !integer.chars().all(|c| c.is_ascii_digit()) {
                    return false;
                }
                match parts.next() {
                    None => true,
                    Some(fraction) => {
                        !fraction.is_empty()
                            && fraction.chars().all(|c| c.is_ascii_digit())
                            && parts.next().is_none()
                    }
                }
            }
        }
    }
}

impl StrRule {
    const fn trimmed(min: usize, max: usize) -> Self {
        Self {
            trim: true,
            min: Some(min),
            max: Some(max),
            exact: None,
            pattern: None,
            pattern_message: "",
        }
    }

    const fn optional_trimmed(max: usize) -> Self {
        Self {
            trim: true,
            min: None,
            max: Some(max),
            exact: None,
            pattern: None,
            pattern_message: "",
        }
    }

    const fn plain(max: usize) -> Self {
        Self {
            trim: false,
            min: None,
            max: Some(max),
            exact: None,
            pattern: None,
            pattern_message: "",
        }
    }

    const fn with_pattern(mut self, pattern: Pattern, message: &'static str) -> Self {
        self.pattern = Some(pattern);
        self.pattern_message = message;
        self
    }

    const fn exact(exact: usize) -> Self {
        Self {
            trim: true,
            min: None,
            max: None,
            exact: Some(exact),
            pattern: None,
            pattern_message: "",
        }
    }

    const fn https() -> Self {
        Self {
            trim: true,
            min: None,
            max: Some(500),
            exact: None,
            pattern: None,
            pattern_message: "",
        }
    }

    const fn decimal() -> Self {
        Self {
            trim: true,
            min: None,
            max: Some(24),
            exact: None,
            pattern: Some(Pattern::Decimal),
            pattern_message: "must be a decimal string",
        }
    }
}

impl Decode {
    fn push(&mut self, path: &Path, message: impl Into<String>) {
        self.issues.push(SchemaIssue {
            path: path.format(),
            message: message.into(),
        });
    }

    fn type_error(&mut self, path: &Path, expected: &str, value: Option<&Value>) {
        self.push(
            path,
            format!(
                "Invalid input: expected {expected}, received {}",
                received(value)
            ),
        );
    }

    /// A required object; a missing/non-object value yields the issue and `None` (Zod does not
    /// descend into a value whose type check failed, so neither may we).
    fn object(&mut self, value: Option<&Value>, path: &Path) -> Option<Map<String, Value>> {
        match value {
            Some(Value::Object(map)) => Some(map.clone()),
            other => {
                self.type_error(path, "object", other);
                None
            }
        }
    }

    /// `z.object(...).prefault({})`: a missing value parses as `{}`.
    fn object_prefault(
        &mut self,
        value: Option<&Value>,
        path: &Path,
    ) -> Option<Map<String, Value>> {
        match value {
            None => Some(Map::new()),
            Some(Value::Object(map)) => Some(map.clone()),
            other => {
                self.type_error(path, "object", other);
                None
            }
        }
    }

    fn optional_object(
        &mut self,
        value: Option<&Value>,
        path: &Path,
    ) -> Option<Map<String, Value>> {
        match value {
            None => None,
            Some(Value::Object(map)) => Some(map.clone()),
            other => {
                self.type_error(path, "object", other);
                None
            }
        }
    }

    fn array(&mut self, value: Option<&Value>, path: &Path, min: usize, max: usize) -> Vec<Value> {
        let Some(value) = value else {
            self.type_error(path, "array", None);
            return Vec::new();
        };
        let Value::Array(items) = value else {
            self.type_error(path, "array", Some(value));
            return Vec::new();
        };
        if items.len() < min {
            self.push(
                path,
                format!("Too small: expected array to have >={min} items"),
            );
        }
        if items.len() > max {
            self.push(
                path,
                format!("Too big: expected array to have <={max} items"),
            );
        }
        items.clone()
    }

    /// A `.default([])` array: a missing value is an empty array, not a type error.
    fn array_or_empty(&mut self, value: Option<&Value>, path: &Path, max: usize) -> Vec<Value> {
        match value {
            None => Vec::new(),
            Some(value) => self.array(Some(value), path, 0, max),
        }
    }

    fn string(&mut self, value: Option<&Value>, path: &Path, rule: StrRule) -> String {
        let Some(value) = value else {
            self.type_error(path, "string", None);
            return String::new();
        };
        let Value::String(raw) = value else {
            self.type_error(path, "string", Some(value));
            return String::new();
        };
        let text = if rule.trim { raw.trim() } else { raw.as_str() };
        let length = js_len(text);
        if let Some(min) = rule.min {
            if length < min {
                self.push(
                    path,
                    format!("Too small: expected string to have >={min} characters"),
                );
            }
        }
        if let Some(max) = rule.max {
            if length > max {
                self.push(
                    path,
                    format!("Too big: expected string to have <={max} characters"),
                );
            }
        }
        if let Some(exact) = rule.exact {
            if length > exact {
                self.push(
                    path,
                    format!("Too big: expected string to have exactly {exact} characters"),
                );
            } else if length < exact {
                self.push(
                    path,
                    format!("Too small: expected string to have exactly {exact} characters"),
                );
            }
        }
        if let Some(pattern) = rule.pattern {
            if !pattern.matches(text) {
                self.push(path, rule.pattern_message);
            }
        }
        text.to_owned()
    }

    fn optional_string(
        &mut self,
        map: &Map<String, Value>,
        key: &str,
        path: &Path,
        rule: StrRule,
    ) -> Option<String> {
        map.get(key)
            .map(|value| self.string(Some(value), &path.key(key), rule))
    }

    fn https_url(&mut self, value: Option<&Value>, path: &Path) -> String {
        let text = self.string(value, path, StrRule::https());
        match url::Url::parse(&text) {
            Ok(parsed) if parsed.scheme() == "https" => text,
            _ => {
                self.push(path, "must be an absolute https:// URL");
                text
            }
        }
    }

    fn optional_https_url(
        &mut self,
        map: &Map<String, Value>,
        key: &str,
        path: &Path,
    ) -> Option<String> {
        map.get(key)
            .map(|value| self.https_url(Some(value), &path.key(key)))
    }

    fn boolean(&mut self, value: Option<&Value>, path: &Path, default: bool) -> bool {
        match value {
            None => default,
            Some(Value::Bool(flag)) => *flag,
            other => {
                self.type_error(path, "boolean", other);
                default
            }
        }
    }

    fn integer(
        &mut self,
        value: Option<&Value>,
        path: &Path,
        min: i64,
        max: i64,
        default: i64,
    ) -> i64 {
        match value {
            None => default,
            Some(Value::Number(number)) => match number.as_i64() {
                Some(int) => {
                    if int < min {
                        self.push(path, format!("Too small: expected number to be >={min}"));
                    }
                    if int > max {
                        self.push(path, format!("Too big: expected number to be <={max}"));
                    }
                    int
                }
                None => {
                    self.push(path, "Invalid input: expected int, received number");
                    default
                }
            },
            other => {
                self.type_error(path, "number", other);
                default
            }
        }
    }

    fn optional_integer(
        &mut self,
        map: &Map<String, Value>,
        key: &str,
        path: &Path,
        min: i64,
        max: i64,
    ) -> Option<i64> {
        map.get(key).map(|value| {
            // A present value always yields the default sentinel when invalid; the parse has already
            // failed, so the sentinel is never observed by a caller that checks the issue list.
            self.integer(Some(value), &path.key(key), min, max, min)
        })
    }

    /// `z.enum([...]).default(...)`: a missing value takes the default; anything else must be a
    /// member of the closed list.
    fn enum_str(
        &mut self,
        value: Option<&Value>,
        path: &Path,
        options: &[&str],
        default: Option<&str>,
    ) -> String {
        let Some(value) = value else {
            return match default {
                Some(fallback) => fallback.to_owned(),
                None => {
                    self.push(path, one_of_message(options));
                    String::new()
                }
            };
        };
        let Value::String(text) = value else {
            self.push(path, one_of_message(options));
            return default.unwrap_or_default().to_owned();
        };
        if options.contains(&text.as_str()) {
            text.clone()
        } else {
            self.push(path, one_of_message(options));
            default.unwrap_or_default().to_owned()
        }
    }

    fn optional_enum(
        &mut self,
        map: &Map<String, Value>,
        key: &str,
        path: &Path,
        options: &[&str],
    ) -> Option<String> {
        map.get(key)
            .map(|value| self.enum_str(Some(value), &path.key(key), options, None))
    }

    fn literal_version(&mut self, value: Option<&Value>, path: &Path) -> String {
        match value {
            Some(Value::String(text)) if SPEC_VERSIONS.contains(&text.as_str()) => text.clone(),
            _ => {
                self.push(path, "Invalid input: expected \"1.0\"");
                SPEC_VERSION.to_owned()
            }
        }
    }

    /// `z.union([z.literal(1), z.literal(100), z.literal(1000)])`.
    fn literal_int_union(
        &mut self,
        value: Option<&Value>,
        path: &Path,
        allowed: &[i64],
        default: i64,
    ) -> i64 {
        let Some(value) = value else {
            return default;
        };
        if let Some(int) = value.as_i64() {
            if allowed.contains(&int) {
                return int;
            }
        }
        self.push(path, "Invalid input");
        default
    }

    fn unknown(&mut self, value: Option<&Value>) -> Option<Value> {
        value.map(js_normalise_value)
    }

    /// `z.array(z.string().max(n))`.
    fn string_array(
        &mut self,
        value: Option<&Value>,
        path: &Path,
        max_items: usize,
        max_length: usize,
    ) -> Vec<String> {
        let items = self.array(value, path, 0, max_items);
        items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                self.string(Some(item), &path.index(index), StrRule::plain(max_length))
            })
            .collect()
    }

    /// `z.record(z.string().max(n), value)`: returns the entries whose key is valid.
    fn record_entries(
        &mut self,
        value: Option<&Value>,
        path: &Path,
        key_max: usize,
    ) -> Option<Vec<(String, Value)>> {
        let value = value?;
        let Value::Object(map) = value else {
            self.type_error(path, "record", Some(value));
            return None;
        };
        let mut entries = Vec::new();
        for (key, item) in map {
            if js_len(key) > key_max {
                self.push(&path.key(key), "Invalid key in record");
                continue;
            }
            entries.push((key.clone(), js_normalise_value(item)));
        }
        Some(entries)
    }

    fn string_map(
        &mut self,
        value: Option<&Value>,
        path: &Path,
        key_max: usize,
        value_max: usize,
    ) -> Map<String, Value> {
        let mut out = Map::new();
        for (key, item) in self
            .record_entries(value, path, key_max)
            .unwrap_or_default()
        {
            let text = self.string(Some(&item), &path.key(&key), StrRule::plain(value_max));
            out.insert(key, Value::String(text));
        }
        out
    }

    fn https_url_map(&mut self, value: Option<&Value>, path: &Path) -> Map<String, Value> {
        let mut out = Map::new();
        for (key, item) in self.record_entries(value, path, 40).unwrap_or_default() {
            let text = self.https_url(Some(&item), &path.key(&key));
            out.insert(key, Value::String(text));
        }
        out
    }

    fn unknown_map(
        &mut self,
        value: Option<&Value>,
        path: &Path,
        key_max: usize,
    ) -> Map<String, Value> {
        self.record_entries(value, path, key_max)
            .unwrap_or_default()
            .into_iter()
            .collect()
    }

    /// `strictObject`: unrecognised keys produce one issue after the known fields, as Zod does.
    fn no_unknown(&mut self, map: &Map<String, Value>, allowed: &[&str], path: &Path) {
        let unknown: Vec<&String> = map
            .keys()
            .filter(|key| !allowed.contains(&key.as_str()))
            .collect();
        if unknown.is_empty() {
            return;
        }
        let quoted: Vec<String> = unknown.iter().map(|key| format!("\"{key}\"")).collect();
        let message = if quoted.len() == 1 {
            format!("Unrecognized key: {}", quoted[0])
        } else {
            format!("Unrecognized keys: {}", quoted.join(", "))
        };
        self.push(path, message);
    }

    // -----------------------------------------------------------------------
    // The object decoders
    // -----------------------------------------------------------------------

    fn integration_spec(&mut self, value: &Value) -> IntegrationSpec {
        let path = Path::root();
        let Some(map) = self.object(Some(value), &path) else {
            return Default::default();
        };
        let spec = IntegrationSpec {
            spec_version: self.literal_version(map.get("spec_version"), &path.key("spec_version")),
            gateway: self.gateway(map.get("gateway"), &path.key("gateway")),
            environments: self
                .array(map.get("environments"), &path.key("environments"), 1, 2)
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.environment(Some(item), &path.key("environments").index(index))
                })
                .collect(),
            auth: self
                .array(map.get("auth"), &path.key("auth"), 1, 2)
                .iter()
                .enumerate()
                .map(|(index, item)| self.auth_entry(Some(item), &path.key("auth").index(index)))
                .collect(),
            required_credentials: self
                .array_or_empty(
                    map.get("required_credentials"),
                    &path.key("required_credentials"),
                    40,
                )
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.required_credential(
                        Some(item),
                        &path.key("required_credentials").index(index),
                    )
                })
                .collect(),
            settings: {
                match self.object_prefault(map.get("settings"), &path.key("settings")) {
                    Some(entry) => self.gateway_settings(&entry, &path.key("settings")),
                    None => GatewaySettingsSpec::default(),
                }
            },
            rail: self.rail(map.get("rail"), &path.key("rail")),
            rail_fields: self
                .array_or_empty(map.get("rail_fields"), &path.key("rail_fields"), 40)
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.rail_field(Some(item), &path.key("rail_fields").index(index))
                })
                .collect(),
            rail_route: {
                match self.object_prefault(map.get("rail_route"), &path.key("rail_route")) {
                    Some(entry) => self.rail_route(&entry, &path.key("rail_route")),
                    None => RailRouteSpec::default(),
                }
            },
            crypto_profiles: self
                .array_or_empty(map.get("crypto_profiles"), &path.key("crypto_profiles"), 20)
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.crypto_profile(Some(item), &path.key("crypto_profiles").index(index))
                })
                .collect(),
            flows: self
                .array(map.get("flows"), &path.key("flows"), 1, 20)
                .iter()
                .enumerate()
                .map(|(index, item)| self.flow(Some(item), &path.key("flows").index(index)))
                .collect(),
            confirmation_channels: self
                .array_or_empty(
                    map.get("confirmation_channels"),
                    &path.key("confirmation_channels"),
                    20,
                )
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.confirmation_channel(
                        Some(item),
                        &path.key("confirmation_channels").index(index),
                    )
                })
                .collect(),
            error_maps: self
                .array_or_empty(map.get("error_maps"), &path.key("error_maps"), 100)
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.error_map(Some(item), &path.key("error_maps").index(index))
                })
                .collect(),
            status_rules: self
                .array_or_empty(map.get("status_rules"), &path.key("status_rules"), 100)
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.flow_status_rule(Some(item), &path.key("status_rules").index(index))
                })
                .collect(),
            test_vectors: self
                .array_or_empty(map.get("test_vectors"), &path.key("test_vectors"), 20)
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.test_vector(Some(item), &path.key("test_vectors").index(index))
                })
                .collect(),
            trusted_success_statuses: map.get("trusted_success_statuses").map(|value| {
                self.string_array(Some(value), &path.key("trusted_success_statuses"), 32, 64)
            }),
            client_action_mapping: map.get("client_action_mapping").map(|value| {
                self.string_map(Some(value), &path.key("client_action_mapping"), 32, 64)
            }),
        };
        self.no_unknown(
            &map,
            &[
                "spec_version",
                "gateway",
                "environments",
                "auth",
                "required_credentials",
                "settings",
                "rail",
                "rail_fields",
                "rail_route",
                "crypto_profiles",
                "flows",
                "confirmation_channels",
                "error_maps",
                "status_rules",
                "test_vectors",
                "trusted_success_statuses",
                "client_action_mapping",
            ],
            &path,
        );
        spec
    }

    fn gateway(&mut self, value: Option<&Value>, path: &Path) -> GatewaySpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let gateway = GatewaySpec {
            code: self.string(
                map.get("code"),
                &path.key("code"),
                StrRule::trimmed(2, 64)
                    .with_pattern(Pattern::LowerSlug, "must be a lowercase slug"),
            ),
            name: self.string(map.get("name"), &path.key("name"), StrRule::trimmed(1, 160)),
            operator: self.string(
                map.get("operator"),
                &path.key("operator"),
                StrRule::trimmed(1, 160),
            ),
            country: match map.get("country") {
                None => "LY".to_owned(),
                Some(value) => self.string(Some(value), &path.key("country"), StrRule::exact(2)),
            },
            aliases: match map.get("aliases") {
                None => Vec::new(),
                Some(value) => self.string_array(Some(value), &path.key("aliases"), 20, 64),
            },
            kind: self.enum_str(
                map.get("kind"),
                &path.key("kind"),
                &SPEC_GATEWAY_KINDS,
                None,
            ),
            risk_class: self.enum_str(
                map.get("risk_class"),
                &path.key("risk_class"),
                &["NORMAL", "HIGH"],
                Some("NORMAL"),
            ),
        };
        self.no_unknown(
            &map,
            &[
                "code",
                "name",
                "operator",
                "country",
                "aliases",
                "kind",
                "risk_class",
            ],
            path,
        );
        gateway
    }

    fn environment(&mut self, value: Option<&Value>, path: &Path) -> EnvironmentSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let environment = EnvironmentSpec {
            env: self.enum_str(map.get("env"), &path.key("env"), &SPEC_ENVIRONMENTS, None),
            base_urls: self.https_url_map(map.get("base_urls"), &path.key("base_urls")),
            allowed_hosts: match map.get("allowed_hosts") {
                None => Vec::new(),
                Some(value) => self.string_array(Some(value), &path.key("allowed_hosts"), 20, 200),
            },
            inbound_ip_allowlist: match map.get("inbound_ip_allowlist") {
                None => Vec::new(),
                Some(value) => {
                    self.string_array(Some(value), &path.key("inbound_ip_allowlist"), 50, 64)
                }
            },
            enabled: self.boolean(map.get("enabled"), &path.key("enabled"), true),
        };
        self.no_unknown(
            &map,
            &[
                "env",
                "base_urls",
                "allowed_hosts",
                "inbound_ip_allowlist",
                "enabled",
            ],
            path,
        );
        environment
    }

    fn auth_entry(&mut self, value: Option<&Value>, path: &Path) -> AuthSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let auth = AuthSpec {
            env: self.enum_str(map.get("env"), &path.key("env"), &SPEC_ENVIRONMENTS, None),
            method: self.enum_str(
                map.get("method"),
                &path.key("method"),
                &SPEC_AUTH_METHODS,
                None,
            ),
            apply: self.enum_str(map.get("apply"), &path.key("apply"), &SPEC_AUTH_APPLY, None),
            header_name: self.optional_string(&map, "header_name", path, StrRule::plain(80)),
            query_name: self.optional_string(&map, "query_name", path, StrRule::plain(80)),
            body_name: self.optional_string(&map, "body_name", path, StrRule::plain(80)),
            token_endpoint: self.optional_https_url(&map, "token_endpoint", path),
            refresh_url: self.optional_https_url(&map, "refresh_url", path),
            refresh_period_ms: self.optional_integer(
                &map,
                "refresh_period_ms",
                path,
                1000,
                86_400_000,
            ),
            signature_header: self.optional_string(
                &map,
                "signature_header",
                path,
                StrRule::plain(80),
            ),
            timestamp_header: self.optional_string(
                &map,
                "timestamp_header",
                path,
                StrRule::plain(80),
            ),
            signature_algorithm: self.optional_enum(
                &map,
                "signature_algorithm",
                path,
                &["HMAC_SHA256", "HMAC_SHA512"],
            ),
            refresh_config: map
                .get("refresh_config")
                .map(|value| self.unknown_map(Some(value), &path.key("refresh_config"), 64)),
        };
        self.no_unknown(
            &map,
            &[
                "env",
                "method",
                "apply",
                "header_name",
                "query_name",
                "body_name",
                "token_endpoint",
                "refresh_url",
                "refresh_period_ms",
                "signature_header",
                "timestamp_header",
                "signature_algorithm",
                "refresh_config",
            ],
            path,
        );
        auth
    }

    fn required_credential(
        &mut self,
        value: Option<&Value>,
        path: &Path,
    ) -> RequiredCredentialSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let credential = RequiredCredentialSpec {
            key: self.string(map.get("key"), &path.key("key"), StrRule::trimmed(1, 64)),
            is_secret: self.boolean(map.get("is_secret"), &path.key("is_secret"), true),
            encoding: self.optional_enum(&map, "encoding", path, &SPEC_KEY_ENCODINGS),
            description: self.optional_string(&map, "description", path, StrRule::plain(300)),
            credential_type: self.enum_str(
                map.get("type"),
                &path.key("type"),
                &["HEADER", "QUERY", "BODY", "CERTIFICATE"],
                Some("HEADER"),
            ),
        };
        self.no_unknown(
            &map,
            &["key", "is_secret", "encoding", "description", "type"],
            path,
        );
        credential
    }

    fn gateway_settings(&mut self, map: &Map<String, Value>, path: &Path) -> GatewaySettingsSpec {
        let settings = GatewaySettingsSpec {
            amount_scale: self.literal_int_union(
                map.get("amount_scale"),
                &path.key("amount_scale"),
                &[1, 100, 1000],
                1,
            ),
            amount_precision: self.literal_int_union(
                map.get("amount_precision"),
                &path.key("amount_precision"),
                &[0, 2, 3],
                2,
            ),
            amount_rounding: self.enum_str(
                map.get("amount_rounding"),
                &path.key("amount_rounding"),
                &SPEC_AMOUNT_ROUNDING,
                Some("NONE"),
            ),
            amount_format: self.enum_str(
                map.get("amount_format"),
                &path.key("amount_format"),
                &SPEC_AMOUNT_FORMATS,
                Some("STRING_DECIMAL"),
            ),
            reference_format: self.unknown_map(
                map.get("reference_format"),
                &path.key("reference_format"),
                40,
            ),
            session_ttl_seconds: self.integer(
                map.get("session_ttl_seconds"),
                &path.key("session_ttl_seconds"),
                30,
                86_400,
                1200,
            ),
            otp_ttl_seconds: self.integer(
                map.get("otp_ttl_seconds"),
                &path.key("otp_ttl_seconds"),
                30,
                3600,
                300,
            ),
            otp_resend_cooldown_seconds: self.integer(
                map.get("otp_resend_cooldown_seconds"),
                &path.key("otp_resend_cooldown_seconds"),
                0,
                3600,
                60,
            ),
            max_otp_attempts: self.integer(
                map.get("max_otp_attempts"),
                &path.key("max_otp_attempts"),
                1,
                10,
                3,
            ),
            supports_status_check: self.boolean(
                map.get("supports_status_check"),
                &path.key("supports_status_check"),
                true,
            ),
            status_check_min_age_seconds: self.optional_integer(
                map,
                "status_check_min_age_seconds",
                path,
                0,
                86_400,
            ),
            supports_idempotency_key: self.boolean(
                map.get("supports_idempotency_key"),
                &path.key("supports_idempotency_key"),
                false,
            ),
            supports_cancel: self.boolean(
                map.get("supports_cancel"),
                &path.key("supports_cancel"),
                true,
            ),
            rate_limit_per_second: self.optional_integer(
                map,
                "rate_limit_per_second",
                path,
                1,
                1000,
            ),
            concurrency_cap: self.optional_integer(map, "concurrency_cap", path, 1, 1000),
            timeout_ms: self.integer(
                map.get("timeout_ms"),
                &path.key("timeout_ms"),
                1000,
                120_000,
                15_000,
            ),
            max_response_bytes: self.integer(
                map.get("max_response_bytes"),
                &path.key("max_response_bytes"),
                1024,
                10_485_760,
                2_097_152,
            ),
            gateway_timezone: match map.get("gateway_timezone") {
                None => "Africa/Tripoli".to_owned(),
                Some(value) => self.string(
                    Some(value),
                    &path.key("gateway_timezone"),
                    StrRule::plain(64),
                ),
            },
        };
        self.no_unknown(
            map,
            &[
                "amount_scale",
                "amount_precision",
                "amount_rounding",
                "amount_format",
                "reference_format",
                "session_ttl_seconds",
                "otp_ttl_seconds",
                "otp_resend_cooldown_seconds",
                "max_otp_attempts",
                "supports_status_check",
                "status_check_min_age_seconds",
                "supports_idempotency_key",
                "supports_cancel",
                "rate_limit_per_second",
                "concurrency_cap",
                "timeout_ms",
                "max_response_bytes",
                "gateway_timezone",
            ],
            path,
        );
        settings
    }

    fn rail(&mut self, value: Option<&Value>, path: &Path) -> RailSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let capabilities = {
            match self.object_prefault(map.get("capabilities"), &path.key("capabilities")) {
                Some(entry) => self.capabilities(&entry, &path.key("capabilities")),
                None => CapabilitiesSpec::default(),
            }
        };
        let rail = RailSpec {
            code: self.string(
                map.get("code"),
                &path.key("code"),
                StrRule::trimmed(2, 64)
                    .with_pattern(Pattern::LowerSlug, "must be a lowercase slug"),
            ),
            name_ar: self.string(
                map.get("name_ar"),
                &path.key("name_ar"),
                StrRule::trimmed(1, 160),
            ),
            name_en: self.string(
                map.get("name_en"),
                &path.key("name_en"),
                StrRule::trimmed(1, 160),
            ),
            collection_mode: self.enum_str(
                map.get("collection_mode"),
                &path.key("collection_mode"),
                &SPEC_COLLECTION_MODES,
                None,
            ),
            sub_modes: map
                .get("sub_modes")
                .map(|value| self.string_array(Some(value), &path.key("sub_modes"), 10, 40)),
            currency: match map.get("currency") {
                None => "LYD".to_owned(),
                Some(value) => self.string(Some(value), &path.key("currency"), StrRule::exact(3)),
            },
            capabilities,
            instructions_ar: self.optional_string(
                &map,
                "instructions_ar",
                path,
                StrRule::optional_trimmed(1000),
            ),
            instructions_en: self.optional_string(
                &map,
                "instructions_en",
                path,
                StrRule::optional_trimmed(1000),
            ),
        };
        self.no_unknown(
            &map,
            &[
                "code",
                "name_ar",
                "name_en",
                "collection_mode",
                "sub_modes",
                "currency",
                "capabilities",
                "instructions_ar",
                "instructions_en",
            ],
            path,
        );
        rail
    }

    fn capabilities(&mut self, map: &Map<String, Value>, path: &Path) -> CapabilitiesSpec {
        let capabilities = CapabilitiesSpec {
            refund: self.boolean(map.get("refund"), &path.key("refund"), false),
            partial_refund: self.boolean(
                map.get("partial_refund"),
                &path.key("partial_refund"),
                false,
            ),
            void: self.boolean(map.get("void"), &path.key("void"), false),
            capture: self.boolean(map.get("capture"), &path.key("capture"), false),
            recurring: self.boolean(map.get("recurring"), &path.key("recurring"), false),
        };
        self.no_unknown(
            map,
            &["refund", "partial_refund", "void", "capture", "recurring"],
            path,
        );
        capabilities
    }

    fn rail_field(&mut self, value: Option<&Value>, path: &Path) -> RailFieldSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let field = RailFieldSpec {
            key: self.string(
                map.get("key"),
                &path.key("key"),
                StrRule::trimmed(1, 64).with_pattern(Pattern::SnakeCase, "must be snake_case"),
            ),
            field_type: self.enum_str(
                map.get("type"),
                &path.key("type"),
                &SPEC_RAIL_FIELD_TYPES,
                None,
            ),
            label_ar: self.string(
                map.get("label_ar"),
                &path.key("label_ar"),
                StrRule::trimmed(1, 160),
            ),
            label_en: self.string(
                map.get("label_en"),
                &path.key("label_en"),
                StrRule::trimmed(1, 160),
            ),
            placeholder_ar: self.optional_string(
                &map,
                "placeholder_ar",
                path,
                StrRule::optional_trimmed(160),
            ),
            placeholder_en: self.optional_string(
                &map,
                "placeholder_en",
                path,
                StrRule::optional_trimmed(160),
            ),
            required: self.boolean(map.get("required"), &path.key("required"), true),
            regex: map
                .get("regex")
                .map(|value| self.string(Some(value), &path.key("regex"), StrRule::plain(300))),
            min_length: self.optional_integer(&map, "min_length", path, 0, 4096),
            max_length: self.optional_integer(&map, "max_length", path, 1, 4096),
            sensitivity: self.enum_str(
                map.get("sensitivity"),
                &path.key("sensitivity"),
                &SPEC_SENSITIVITY,
                Some("NORMAL"),
            ),
            options: map
                .get("options")
                .map(|value| self.string_array(Some(value), &path.key("options"), 100, 120)),
            order_index: self.integer(map.get("order_index"), &path.key("order_index"), 0, 1000, 0),
        };
        self.no_unknown(
            &map,
            &[
                "key",
                "type",
                "label_ar",
                "label_en",
                "placeholder_ar",
                "placeholder_en",
                "required",
                "regex",
                "min_length",
                "max_length",
                "sensitivity",
                "options",
                "order_index",
            ],
            path,
        );
        field
    }

    fn rail_route(&mut self, map: &Map<String, Value>, path: &Path) -> RailRouteSpec {
        let cost_model = {
            match self.object_prefault(map.get("cost_model"), &path.key("cost_model")) {
                Some(entry) => self.cost_model(&entry, &path.key("cost_model")),
                None => CostModelSpec::default(),
            }
        };
        let mismatch_policy = {
            match self.object_prefault(map.get("mismatch_policy"), &path.key("mismatch_policy")) {
                Some(entry) => self.mismatch_policy(&entry, &path.key("mismatch_policy")),
                None => MismatchPolicySpec::default(),
            }
        };
        let route = RailRouteSpec {
            credential_policy: self.enum_str(
                map.get("credential_policy"),
                &path.key("credential_policy"),
                &SPEC_CREDENTIAL_POLICIES,
                Some("PLATFORM"),
            ),
            priority: self.integer(map.get("priority"), &path.key("priority"), 0, 9999, 100),
            routing_strategy: self.enum_str(
                map.get("routing_strategy"),
                &path.key("routing_strategy"),
                &SPEC_ROUTING_STRATEGIES,
                Some("EFFECTIVE_COST"),
            ),
            weight: self.integer(map.get("weight"), &path.key("weight"), 1, 1000, 100),
            cost_model,
            mismatch_policy,
            min_amount: match map.get("min_amount") {
                None => "0.0001".to_owned(),
                Some(value) => self.decimal_string(Some(value), &path.key("min_amount")),
            },
            max_amount: map
                .get("max_amount")
                .map(|value| self.decimal_string(Some(value), &path.key("max_amount"))),
            daily_cap_amount: map
                .get("daily_cap_amount")
                .map(|value| self.decimal_string(Some(value), &path.key("daily_cap_amount"))),
            scope: self.unknown_map(map.get("scope"), &path.key("scope"), 40),
        };
        self.no_unknown(
            map,
            &[
                "credential_policy",
                "priority",
                "routing_strategy",
                "weight",
                "cost_model",
                "mismatch_policy",
                "min_amount",
                "max_amount",
                "daily_cap_amount",
                "scope",
            ],
            path,
        );
        route
    }

    fn decimal_string(&mut self, value: Option<&Value>, path: &Path) -> String {
        self.string(value, path, StrRule::decimal())
    }

    fn cost_model(&mut self, map: &Map<String, Value>, path: &Path) -> CostModelSpec {
        let model = CostModelSpec {
            calc_type: self.enum_str(
                map.get("calc_type"),
                &path.key("calc_type"),
                &["FLAT", "PERCENTAGE", "TIERED", "HYBRID"],
                Some("FLAT"),
            ),
            flat: map
                .get("flat")
                .map(|value| self.decimal_string(Some(value), &path.key("flat"))),
            percent: map
                .get("percent")
                .map(|value| self.decimal_string(Some(value), &path.key("percent"))),
            min: map
                .get("min")
                .map(|value| self.decimal_string(Some(value), &path.key("min"))),
            max: map
                .get("max")
                .map(|value| self.decimal_string(Some(value), &path.key("max"))),
            accrue_fee_at_confirm: self.boolean(
                map.get("accrue_fee_at_confirm"),
                &path.key("accrue_fee_at_confirm"),
                false,
            ),
        };
        self.no_unknown(
            map,
            &[
                "calc_type",
                "flat",
                "percent",
                "min",
                "max",
                "accrue_fee_at_confirm",
            ],
            path,
        );
        model
    }

    fn mismatch_policy(&mut self, map: &Map<String, Value>, path: &Path) -> MismatchPolicySpec {
        let policy = MismatchPolicySpec {
            tolerance_amount: match map.get("tolerance_amount") {
                None => "0.0000".to_owned(),
                Some(value) => self.decimal_string(Some(value), &path.key("tolerance_amount")),
            },
            underpay_action: self.enum_str(
                map.get("underpay_action"),
                &path.key("underpay_action"),
                &["ACCEPT", "INQUIRE", "REJECT"],
                Some("ACCEPT"),
            ),
            overpay_action: self.enum_str(
                map.get("overpay_action"),
                &path.key("overpay_action"),
                &["ACCEPT", "INQUIRE", "REJECT"],
                Some("ACCEPT"),
            ),
        };
        self.no_unknown(
            map,
            &["tolerance_amount", "underpay_action", "overpay_action"],
            path,
        );
        policy
    }

    fn crypto_profile(&mut self, value: Option<&Value>, path: &Path) -> CryptoProfileSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let profile = CryptoProfileSpec {
            name: self.string(map.get("name"), &path.key("name"), StrRule::trimmed(1, 64)),
            purpose: self.enum_str(
                map.get("purpose"),
                &path.key("purpose"),
                &SPEC_CRYPTO_PURPOSES,
                None,
            ),
            algorithm: self.enum_str(
                map.get("algorithm"),
                &path.key("algorithm"),
                &SPEC_CRYPTO_ALGORITHMS,
                None,
            ),
            secret_key_ref: self.optional_string(&map, "secret_key_ref", path, StrRule::plain(120)),
            secret_key_encoding: self.enum_str(
                map.get("secret_key_encoding"),
                &path.key("secret_key_encoding"),
                &SPEC_KEY_ENCODINGS,
                Some("UTF8"),
            ),
            canonicalization_mode: self.enum_str(
                map.get("canonicalization_mode"),
                &path.key("canonicalization_mode"),
                &SPEC_CANONICALIZATION_MODES,
                None,
            ),
            template_string: map.get("template_string").map(|value| {
                self.string(
                    Some(value),
                    &path.key("template_string"),
                    StrRule::plain(2000),
                )
            }),
            included_fields: match map.get("included_fields") {
                None => Vec::new(),
                Some(value) => {
                    self.string_array(Some(value), &path.key("included_fields"), 100, 80)
                }
            },
            excluded_fields: match map.get("excluded_fields") {
                None => Vec::new(),
                Some(value) => {
                    self.string_array(Some(value), &path.key("excluded_fields"), 100, 80)
                }
            },
            output_encoding: self.enum_str(
                map.get("output_encoding"),
                &path.key("output_encoding"),
                &SPEC_OUTPUT_ENCODINGS,
                Some("HEX_LOWER"),
            ),
        };
        self.no_unknown(
            &map,
            &[
                "name",
                "purpose",
                "algorithm",
                "secret_key_ref",
                "secret_key_encoding",
                "canonicalization_mode",
                "template_string",
                "included_fields",
                "excluded_fields",
                "output_encoding",
            ],
            path,
        );
        profile
    }

    fn flow(&mut self, value: Option<&Value>, path: &Path) -> FlowSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let flow = FlowSpec {
            phase: self.enum_str(
                map.get("phase"),
                &path.key("phase"),
                &SPEC_FLOW_PHASES,
                None,
            ),
            sub_mode: self.optional_string(&map, "sub_mode", path, StrRule::plain(40)),
            steps: self
                .array(map.get("steps"), &path.key("steps"), 1, 30)
                .iter()
                .enumerate()
                .map(|(index, item)| self.flow_step(Some(item), &path.key("steps").index(index)))
                .collect(),
        };
        self.no_unknown(&map, &["phase", "sub_mode", "steps"], path);
        flow
    }

    fn flow_step(&mut self, value: Option<&Value>, path: &Path) -> FlowStepSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let idempotency = {
            match self.object_prefault(
                map.get("idempotency_config"),
                &path.key("idempotency_config"),
            ) {
                Some(entry) => self.idempotency_config(&entry, &path.key("idempotency_config")),
                None => IdempotencyConfigSpec::default(),
            }
        };
        let compute = self
            .optional_object(map.get("compute"), &path.key("compute"))
            .map(|entry| self.compute_spec(&entry, &path.key("compute")));
        let render = self
            .optional_object(map.get("render"), &path.key("render"))
            .map(|entry| self.render_spec(&entry, &path.key("render")));
        let wait = self
            .optional_object(map.get("wait"), &path.key("wait"))
            .map(|entry| self.wait_spec(&entry, &path.key("wait")));
        let assertions = map.get("assertions").map(|value| {
            self.array(Some(value), &path.key("assertions"), 0, 20)
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.assertion(Some(item), &path.key("assertions").index(index))
                })
                .collect()
        });
        let branch = self
            .optional_object(map.get("branch"), &path.key("branch"))
            .map(|entry| self.branch_spec(&entry, &path.key("branch")));
        let step = FlowStepSpec {
            id: self.string(
                map.get("id"),
                &path.key("id"),
                StrRule::trimmed(1, 80).with_pattern(Pattern::StepSlug, "must be a slug"),
            ),
            order_index: self.integer(map.get("order_index"), &path.key("order_index"), 0, 1000, 0),
            step_type: self.enum_str(map.get("type"), &path.key("type"), &SPEC_STEP_TYPES, None),
            method: self.optional_enum(&map, "method", path, &SPEC_STEP_METHODS),
            url_template: map.get("url_template").map(|value| {
                self.string(Some(value), &path.key("url_template"), StrRule::plain(500))
            }),
            content_type: self.optional_enum(&map, "content_type", path, &SPEC_CONTENT_TYPES),
            xml_template: map.get("xml_template").map(|value| {
                self.string(Some(value), &path.key("xml_template"), StrRule::plain(8000))
            }),
            timeout_ms: self.optional_integer(&map, "timeout_ms", path, 500, 120_000),
            side_effect: self.enum_str(
                map.get("side_effect"),
                &path.key("side_effect"),
                &SPEC_SIDE_EFFECTS,
                Some("READ_ONLY"),
            ),
            retry_policy: self.enum_str(
                map.get("retry_policy"),
                &path.key("retry_policy"),
                &SPEC_RETRY_POLICIES,
                Some("SAFE"),
            ),
            point_of_no_return: self.boolean(
                map.get("point_of_no_return"),
                &path.key("point_of_no_return"),
                false,
            ),
            idempotency_config: idempotency,
            compute,
            render,
            wait,
            assertions,
            branch,
            parameters: self
                .array_or_empty(map.get("parameters"), &path.key("parameters"), 64)
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.step_parameter(Some(item), &path.key("parameters").index(index))
                })
                .collect(),
            outputs: self
                .array_or_empty(map.get("outputs"), &path.key("outputs"), 64)
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.step_output(Some(item), &path.key("outputs").index(index))
                })
                .collect(),
            status_rules: self
                .array_or_empty(map.get("status_rules"), &path.key("status_rules"), 40)
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.status_rule(Some(item), &path.key("status_rules").index(index))
                })
                .collect(),
        };
        self.no_unknown(
            &map,
            &[
                "id",
                "order_index",
                "type",
                "method",
                "url_template",
                "content_type",
                "xml_template",
                "timeout_ms",
                "side_effect",
                "retry_policy",
                "point_of_no_return",
                "idempotency_config",
                "compute",
                "render",
                "wait",
                "assertions",
                "branch",
                "parameters",
                "outputs",
                "status_rules",
            ],
            path,
        );
        step
    }

    fn idempotency_config(
        &mut self,
        map: &Map<String, Value>,
        path: &Path,
    ) -> IdempotencyConfigSpec {
        let config = IdempotencyConfigSpec {
            mode: self.enum_str(
                map.get("mode"),
                &path.key("mode"),
                &SPEC_IDEMPOTENCY_MODES,
                Some("NONE"),
            ),
            key_name: self.optional_string(map, "key_name", path, StrRule::plain(80)),
            source_template: self.optional_string(
                map,
                "source_template",
                path,
                StrRule::plain(200),
            ),
        };
        self.no_unknown(map, &["mode", "key_name", "source_template"], path);
        config
    }

    fn compute_spec(&mut self, map: &Map<String, Value>, path: &Path) -> ComputeSpec {
        let compute = ComputeSpec {
            name: self.string(map.get("name"), &path.key("name"), StrRule::trimmed(1, 80)),
            transforms: map
                .get("transforms")
                .map(|value| self.transform_array(Some(value), &path.key("transforms"))),
        };
        self.no_unknown(map, &["name", "transforms"], path);
        compute
    }

    fn render_spec(&mut self, map: &Map<String, Value>, path: &Path) -> RenderSpec {
        let render = RenderSpec {
            action: self.enum_str(
                map.get("action"),
                &path.key("action"),
                &SPEC_RENDER_ACTIONS,
                None,
            ),
            values: self
                .record_entries(map.get("values"), &path.key("values"), 64)
                .map(|entries| entries.into_iter().collect()),
        };
        self.no_unknown(map, &["action", "values"], path);
        render
    }

    fn wait_spec(&mut self, map: &Map<String, Value>, path: &Path) -> WaitSpec {
        let wait = WaitSpec {
            duration_ms: self.optional_integer(map, "duration_ms", path, 0, 60_000),
            timeout_ms: self.optional_integer(map, "timeout_ms", path, 0, 86_400_000),
        };
        self.no_unknown(map, &["duration_ms", "timeout_ms"], path);
        wait
    }

    fn assertion(&mut self, value: Option<&Value>, path: &Path) -> AssertionSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let assertion = AssertionSpec {
            selector: self.string(
                map.get("selector"),
                &path.key("selector"),
                StrRule::trimmed(1, 200),
            ),
            op: self.enum_str(map.get("op"), &path.key("op"), &SPEC_STATUS_OPS, None),
            value: self.unknown(map.get("value")),
        };
        self.no_unknown(&map, &["selector", "op", "value"], path);
        assertion
    }

    fn branch_spec(&mut self, map: &Map<String, Value>, path: &Path) -> BranchSpec {
        let branch = BranchSpec {
            selector: self.string(
                map.get("selector"),
                &path.key("selector"),
                StrRule::trimmed(1, 200),
            ),
            op: self.enum_str(map.get("op"), &path.key("op"), &SPEC_STATUS_OPS, None),
            value: self.unknown(map.get("value")),
            then_step_id: self.optional_string(map, "then_step_id", path, StrRule::plain(80)),
            else_step_id: self.optional_string(map, "else_step_id", path, StrRule::plain(80)),
        };
        self.no_unknown(
            map,
            &["selector", "op", "value", "then_step_id", "else_step_id"],
            path,
        );
        branch
    }

    fn step_parameter(&mut self, value: Option<&Value>, path: &Path) -> StepParameterSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let parameter = StepParameterSpec {
            place: self.enum_str(
                map.get("place"),
                &path.key("place"),
                &SPEC_PARAMETER_PLACES,
                None,
            ),
            key: self.string(map.get("key"), &path.key("key"), StrRule::trimmed(1, 120)),
            source: self.enum_str(
                map.get("source"),
                &path.key("source"),
                &SPEC_PARAMETER_SOURCES,
                None,
            ),
            selector: self.optional_string(&map, "selector", path, StrRule::optional_trimmed(200)),
            constant_value: self.unknown(map.get("constant_value")),
            crypto_profile: map.get("crypto_profile").map(|value| {
                self.string(Some(value), &path.key("crypto_profile"), StrRule::plain(64))
            }),
            transforms: map
                .get("transforms")
                .map(|value| self.transform_array(Some(value), &path.key("transforms"))),
        };
        self.no_unknown(
            &map,
            &[
                "place",
                "key",
                "source",
                "selector",
                "constant_value",
                "crypto_profile",
                "transforms",
            ],
            path,
        );
        parameter
    }

    fn step_output(&mut self, value: Option<&Value>, path: &Path) -> StepOutputSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let output = StepOutputSpec {
            name: self.string(map.get("name"), &path.key("name"), StrRule::trimmed(1, 80)),
            selector: self.optional_string(&map, "selector", path, StrRule::optional_trimmed(200)),
            transforms: map
                .get("transforms")
                .map(|value| self.transform_array(Some(value), &path.key("transforms"))),
            store_as: self.enum_str(
                map.get("store_as"),
                &path.key("store_as"),
                &SPEC_OUTPUT_STORES,
                None,
            ),
            required: self.boolean(map.get("required"), &path.key("required"), false),
        };
        self.no_unknown(
            &map,
            &["name", "selector", "transforms", "store_as", "required"],
            path,
        );
        output
    }

    fn status_rule(&mut self, value: Option<&Value>, path: &Path) -> StatusRuleSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let rule = StatusRuleSpec {
            selector: self.string(
                map.get("selector"),
                &path.key("selector"),
                StrRule::trimmed(1, 200),
            ),
            op: self.enum_str(map.get("op"), &path.key("op"), &SPEC_STATUS_OPS, None),
            value: self.unknown(map.get("value")),
            canonical_status: self.enum_str(
                map.get("canonical_status"),
                &path.key("canonical_status"),
                &SPEC_CANONICAL_STATUSES,
                None,
            ),
            canonical_substatus: self.optional_string(
                &map,
                "canonical_substatus",
                path,
                StrRule::plain(80),
            ),
            canonical_error: self.optional_string(
                &map,
                "canonical_error",
                path,
                StrRule::plain(80),
            ),
        };
        self.no_unknown(
            &map,
            &[
                "selector",
                "op",
                "value",
                "canonical_status",
                "canonical_substatus",
                "canonical_error",
            ],
            path,
        );
        rule
    }

    fn flow_status_rule(&mut self, value: Option<&Value>, path: &Path) -> FlowStatusRuleSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let rule = FlowStatusRuleSpec {
            phase: self.enum_str(
                map.get("phase"),
                &path.key("phase"),
                &SPEC_FLOW_PHASES,
                None,
            ),
            selector: self.string(
                map.get("selector"),
                &path.key("selector"),
                StrRule::trimmed(1, 200),
            ),
            op: self.enum_str(map.get("op"), &path.key("op"), &SPEC_STATUS_OPS, None),
            value: self.unknown(map.get("value")),
            canonical_status: self.enum_str(
                map.get("canonical_status"),
                &path.key("canonical_status"),
                &SPEC_CANONICAL_STATUSES,
                None,
            ),
            canonical_substatus: self.optional_string(
                &map,
                "canonical_substatus",
                path,
                StrRule::plain(80),
            ),
            canonical_error: self.optional_string(
                &map,
                "canonical_error",
                path,
                StrRule::plain(80),
            ),
        };
        self.no_unknown(
            &map,
            &[
                "phase",
                "selector",
                "op",
                "value",
                "canonical_status",
                "canonical_substatus",
                "canonical_error",
            ],
            path,
        );
        rule
    }

    fn confirmation_channel(
        &mut self,
        value: Option<&Value>,
        path: &Path,
    ) -> ConfirmationChannelSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let channel = ConfirmationChannelSpec {
            channel_type: self.enum_str(
                map.get("type"),
                &path.key("type"),
                &SPEC_CHANNEL_TYPES,
                None,
            ),
            path_token: self.string(
                map.get("path_token"),
                &path.key("path_token"),
                StrRule {
                    trim: true,
                    min: Some(8),
                    max: Some(120),
                    exact: None,
                    pattern: Some(Pattern::UrlSafe),
                    pattern_message: "must be url-safe",
                },
            ),
            crypto_profile: map.get("crypto_profile").map(|value| {
                self.string(Some(value), &path.key("crypto_profile"), StrRule::plain(64))
            }),
            verify_method: self.enum_str(
                map.get("verify_method"),
                &path.key("verify_method"),
                &SPEC_VERIFY_METHODS,
                None,
            ),
            signature_header: map.get("signature_header").map(|value| {
                self.string(
                    Some(value),
                    &path.key("signature_header"),
                    StrRule::plain(80),
                )
            }),
            timestamp_selector: map.get("timestamp_selector").map(|value| {
                self.string(
                    Some(value),
                    &path.key("timestamp_selector"),
                    StrRule::plain(120),
                )
            }),
            timestamp_tolerance_sec: self.integer(
                map.get("timestamp_tolerance_sec"),
                &path.key("timestamp_tolerance_sec"),
                0,
                86_400,
                300,
            ),
            ip_allowlist: match map.get("ip_allowlist") {
                None => Vec::new(),
                Some(value) => self.string_array(Some(value), &path.key("ip_allowlist"), 50, 64),
            },
            body_format: self.enum_str(
                map.get("body_format"),
                &path.key("body_format"),
                &SPEC_BODY_FORMATS,
                Some("JSON"),
            ),
            correlation_selector: map.get("correlation_selector").map(|value| {
                self.string(
                    Some(value),
                    &path.key("correlation_selector"),
                    StrRule::plain(160),
                )
            }),
            dedupe_key_selector: map.get("dedupe_key_selector").map(|value| {
                self.string(
                    Some(value),
                    &path.key("dedupe_key_selector"),
                    StrRule::plain(160),
                )
            }),
            event_map: self.string_map(map.get("event_map"), &path.key("event_map"), 64, 64),
            must_inquire: self.boolean(map.get("must_inquire"), &path.key("must_inquire"), false),
            ack_status: self.integer(
                map.get("ack_status"),
                &path.key("ack_status"),
                200,
                299,
                200,
            ),
            ack_body_template: map.get("ack_body_template").map(|value| {
                self.string(
                    Some(value),
                    &path.key("ack_body_template"),
                    StrRule::plain(2000),
                )
            }),
            ack_mode: self.optional_enum(&map, "ack_mode", path, &SPEC_ACK_MODES),
        };
        self.no_unknown(
            &map,
            &[
                "type",
                "path_token",
                "crypto_profile",
                "verify_method",
                "signature_header",
                "timestamp_selector",
                "timestamp_tolerance_sec",
                "ip_allowlist",
                "body_format",
                "correlation_selector",
                "dedupe_key_selector",
                "event_map",
                "must_inquire",
                "ack_status",
                "ack_body_template",
                "ack_mode",
            ],
            path,
        );
        channel
    }

    fn error_map(&mut self, value: Option<&Value>, path: &Path) -> ErrorMapSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let error_map = ErrorMapSpec {
            gateway_code: self.string(
                map.get("gateway_code"),
                &path.key("gateway_code"),
                StrRule::trimmed(1, 80),
            ),
            canonical_error: self.string(
                map.get("canonical_error"),
                &path.key("canonical_error"),
                StrRule::trimmed(1, 80),
            ),
            classification: self.enum_str(
                map.get("classification"),
                &path.key("classification"),
                &SPEC_ERROR_CLASSIFICATIONS,
                None,
            ),
            retryable: self.boolean(map.get("retryable"), &path.key("retryable"), false),
            counts_toward_lockout: self.boolean(
                map.get("counts_toward_lockout"),
                &path.key("counts_toward_lockout"),
                false,
            ),
            counts_toward_breaker: self.boolean(
                map.get("counts_toward_breaker"),
                &path.key("counts_toward_breaker"),
                false,
            ),
            customer_message_ar: self.optional_string(
                &map,
                "customer_message_ar",
                path,
                StrRule::optional_trimmed(300),
            ),
            customer_message_en: self.optional_string(
                &map,
                "customer_message_en",
                path,
                StrRule::optional_trimmed(300),
            ),
            operator_hint: self.optional_string(
                &map,
                "operator_hint",
                path,
                StrRule::optional_trimmed(500),
            ),
        };
        self.no_unknown(
            &map,
            &[
                "gateway_code",
                "canonical_error",
                "classification",
                "retryable",
                "counts_toward_lockout",
                "counts_toward_breaker",
                "customer_message_ar",
                "customer_message_en",
                "operator_hint",
            ],
            path,
        );
        error_map
    }

    fn test_vector(&mut self, value: Option<&Value>, path: &Path) -> TestVectorSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let response = match map.get("response") {
            None => {
                self.push(
                    &path.key("response"),
                    "Invalid input: expected nonoptional, received undefined",
                );
                Value::Null
            }
            Some(value) => js_normalise_value(value),
        };
        let expect = {
            match self.object_prefault(map.get("expect"), &path.key("expect")) {
                Some(entry) => self.expect_spec(&entry, &path.key("expect")),
                None => ExpectSpec::default(),
            }
        };
        let vector = TestVectorSpec {
            name: self.string(map.get("name"), &path.key("name"), StrRule::trimmed(1, 120)),
            phase: self.enum_str(
                map.get("phase"),
                &path.key("phase"),
                &SPEC_FLOW_PHASES,
                Some("INITIATE"),
            ),
            request: self.unknown_map(map.get("request"), &path.key("request"), 64),
            response,
            expect,
        };
        self.no_unknown(
            &map,
            &["name", "phase", "request", "response", "expect"],
            path,
        );
        vector
    }

    fn expect_spec(&mut self, map: &Map<String, Value>, path: &Path) -> ExpectSpec {
        let signature = self
            .optional_object(map.get("signature"), &path.key("signature"))
            .map(|entry| self.signature_expect(&entry, &path.key("signature")));
        let expect = ExpectSpec {
            status: self.optional_enum(map, "status", path, &SPEC_CANONICAL_STATUSES),
            extractions: map
                .get("extractions")
                .map(|value| self.unknown_map(Some(value), &path.key("extractions"), 80)),
            signature,
            wire_amount: map.get("wire_amount").map(|value| {
                self.string(Some(value), &path.key("wire_amount"), StrRule::plain(64))
            }),
        };
        self.no_unknown(
            map,
            &["status", "extractions", "signature", "wire_amount"],
            path,
        );
        expect
    }

    fn signature_expect(&mut self, map: &Map<String, Value>, path: &Path) -> SignatureExpectSpec {
        let signature = SignatureExpectSpec {
            profile: self.optional_string(map, "profile", path, StrRule::plain(64)),
            header: self.optional_string(map, "header", path, StrRule::plain(80)),
            expected: self.string(
                map.get("expected"),
                &path.key("expected"),
                StrRule::trimmed(1, 2048),
            ),
        };
        self.no_unknown(map, &["profile", "header", "expected"], path);
        signature
    }

    fn transform_array(&mut self, value: Option<&Value>, path: &Path) -> Vec<TransformPipeSpec> {
        self.array(value, path, 0, 32)
            .iter()
            .enumerate()
            .map(|(index, item)| self.transform_pipe(Some(item), &path.index(index)))
            .collect()
    }

    fn transform_pipe(&mut self, value: Option<&Value>, path: &Path) -> TransformPipeSpec {
        let Some(map) = self.object(value, path) else {
            return Default::default();
        };
        let pipe = TransformPipeSpec {
            op: self.enum_str(
                map.get("op"),
                &path.key("op"),
                &SPEC_TRANSFORM_OPERATIONS,
                None,
            ),
            args: map.get("args").map(|value| {
                self.array(Some(value), &path.key("args"), 0, 12)
                    .iter()
                    .map(js_normalise_value)
                    .collect()
            }),
        };
        self.no_unknown(&map, &["op", "args"], path);
        pipe
    }
}

impl std::fmt::Display for SchemaIssue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.path.is_empty() {
            write!(formatter, "(root): {}", self.message)
        } else {
            write!(formatter, "{}: {}", self.path, self.message)
        }
    }
}

impl std::error::Error for SchemaIssue {}

#[cfg(test)]
mod v1_1_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_spec_v1_1_optional_fields_and_preserves_v1_0_wire_shape() {
        let doc = json!({
            "spec_version": "1.1",
            "gateway": {
                "code": "gw_v11",
                "name": "GW",
                "operator": "Op",
                "country": "LY",
                "kind": "DIRECT",
                "risk_class": "NORMAL"
            },
            "environments": [{
                "env": "SANDBOX",
                "base_urls": { "api": "https://sbx.example.ly" },
                "allowed_hosts": ["sbx.example.ly"]
            }],
            "auth": [{ "env": "SANDBOX", "method": "NONE", "apply": "HEADER" }],
            "rail": {
                "code": "gw_v11_rail",
                "name_ar": "بوابة",
                "name_en": "GW Rail",
                "collection_mode": "REDIRECT",
                "currency": "LYD",
                "capabilities": {
                    "refund": false,
                    "partial_refund": false,
                    "void": false,
                    "capture": true,
                    "recurring": false
                }
            },
            "flows": [{
                "phase": "INITIATE",
                "steps": [{
                    "id": "init",
                    "order_index": 1,
                    "type": "RENDER",
                    "render": { "action": "SHOW_PUSH_OR_TRANSFER" }
                }]
            }],
            "trusted_success_statuses": ["SETTLED_BY_ACQUIRER"],
            "client_action_mapping": { "QR_CUSTOM": "SHOW_QR_OR_CODE" },
            "confirmation_channels": [{
                "type": "WEBHOOK",
                "path_token": "tok_12345678",
                "verify_method": "HMAC_BODY",
                "ack_mode": "ASYNC"
            }]
        });
        let spec = decode_integration_spec(&doc).expect("valid v1.1 spec");
        assert_eq!(spec.spec_version, "1.1");
        assert_eq!(
            spec.trusted_success_statuses.as_deref(),
            Some(&["SETTLED_BY_ACQUIRER".to_owned()][..])
        );
        assert_eq!(
            spec.confirmation_channels[0].ack_mode.as_deref(),
            Some("ASYNC")
        );
    }
}
