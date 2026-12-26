//! Materialises a verified spec as a DRAFT gateway version.
//!
//! Port of `core-back/engine/specImporter/SpecMaterializer.ts` (583 lines). The whole write is ONE
//! transaction and the verification is re-run inside before the first row is written (the
//! Double-Check Rule: the edge is never trusted).
//!
//! The store is a trait so the orchestration (ids, hashes, version numbering, snapshot hash, row
//! order) is unit-testable without PostgreSQL; `core-rs` implements it with `sqlx` on its
//! transaction and maps [`StoreError`] onto the API error envelope.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::str::FromStr;

use async_trait::async_trait;
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use pg_crypto::sha256_hex;

use crate::schema::{
    snapshot_json, ConfirmationChannelSpec, CryptoProfileSpec, EnvironmentSpec, FlowSpec,
    FlowStepSpec, IntegrationSpec, StepOutputSpec,
};
use crate::simulator::{
    js_string, simulate_spec, SimulateOptions, VerificationLayer, VerificationReport,
};
use crate::validator::SpecDiagnostic;

/// `ImportMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImportMode {
    #[default]
    CreateNew,
    NewVersion,
}

impl ImportMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CreateNew => "CREATE_NEW",
            Self::NewVersion => "NEW_VERSION",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Self {
        if raw == "NEW_VERSION" {
            Self::NewVersion
        } else {
            Self::CreateNew
        }
    }
}

/// Explicit provider classification supplied beside an imported spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderClassification {
    pub provider_source: String,
    pub provider_environment: String,
    pub provider_family: String,
    pub provenance: String,
}

/// `MaterializeInput`.
#[derive(Debug, Clone)]
pub struct MaterializeInput {
    pub spec: Value,
    /// The real secret values the admin typed in the portal. Never logged.
    pub credentials_values: BTreeMap<String, String>,
    pub mode: ImportMode,
    /// The admin user id (the gateway version creator).
    pub actor_id: Uuid,
    /// Environment used to pick the base URL for the credential check.
    pub check_environment: Option<String>,
    /// The integration's execution plane (`LIVE` or `SANDBOX`). Spec environments and auth
    /// rows are filtered to this plane; a spec with no matching row is refused before any write.
    pub execution_plane: String,
    /// The provider classification validated against `pg_provider_policy` by the caller.
    pub classification: ProviderClassification,
}

/// `MaterializeResult`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterializeResult {
    pub gateway_id: Uuid,
    pub gateway_code: String,
    pub gateway_version_id: Uuid,
    pub version_number: i32,
    pub version_state: String,
    pub rail_id: Uuid,
    pub rail_code: String,
    pub rail_route_id: Uuid,
    pub credential_set_id: Option<Uuid>,
    pub counts: MaterializeCounts,
    pub verification: VerificationReport,
    pub classification: ProviderClassification,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterializeCounts {
    pub environments: usize,
    pub auth: usize,
    pub crypto_profiles: usize,
    pub flows: usize,
    pub steps: usize,
    pub channels: usize,
    pub status_rules: usize,
    pub error_maps: usize,
    pub rail_fields: usize,
}

/// A store failure (mapped to `500` by the route).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct StoreError {
    pub message: String,
}

impl StoreError {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// Seals a credential value (`Vault.encryptSecret(value, "credential-set")`).
pub trait SecretSealer: Send + Sync {
    fn seal(&self, plaintext: &str, key_id: &str) -> Result<String, String>;
}

/// The materialisation failure the route maps onto the API envelope.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportError {
    /// `400 SPEC_VERIFICATION_FAILED` with the layers, errors and repair prompt.
    Verification {
        layers: Vec<VerificationLayer>,
        errors: Vec<SpecDiagnostic>,
        ai_repair_prompt: Option<String>,
    },
    /// `409 GATEWAY_CODE_TAKEN`.
    GatewayCodeTaken { gateway_id: Uuid, code: String },
    /// `400 PROVIDER_ENVIRONMENT_MISMATCH`: the spec has no environment/auth row for the
    /// integration's execution plane.
    EnvironmentMismatch {
        expected: String,
        found: Vec<String>,
    },
    /// `500` from the store.
    Store(StoreError),
}

impl From<StoreError> for ImportError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

// ---------------------------------------------------------------------------
// Rows handed to the store
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct NewGateway {
    pub code: String,
    pub name: String,
    pub operator: String,
    pub country: String,
    pub aliases: Value,
    pub kind: String,
    pub verification_state: String,
    pub risk_class: String,
    pub provider_family: String,
    pub provider_source: String,
    pub provider_environment: String,
    pub provenance: String,
    pub contract_version: Option<String>,
    pub contract_hash: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewGatewayVersion {
    pub gateway_id: Uuid,
    pub version_number: i32,
    pub snapshot: String,
    pub content_hash: String,
    pub state: String,
    pub created_by: Uuid,
    pub change_note: String,
}

#[derive(Debug, Clone)]
pub struct NewEnvironment {
    pub gateway_version_id: Uuid,
    pub env: String,
    pub base_urls: Value,
    pub allowed_hosts: Value,
    pub inbound_ip_allowlist: Value,
    pub outbound_egress_ips: Value,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct NewAuth {
    pub gateway_version_id: Uuid,
    pub env: String,
    pub method: String,
    pub apply: String,
    pub refresh_config: Value,
}

#[derive(Debug, Clone)]
pub struct NewSetting {
    pub gateway_version_id: Uuid,
    pub amount_scale: i64,
    pub amount_precision: i64,
    pub amount_rounding: String,
    pub amount_format: String,
    pub reference_format: Value,
    pub session_ttl_seconds: i64,
    pub otp_ttl_seconds: i64,
    pub otp_resend_cooldown_seconds: i64,
    pub max_otp_attempts: i64,
    pub supports_status_check: bool,
    pub status_check_min_age_seconds: Option<i64>,
    pub supports_idempotency_key: bool,
    pub supports_cancel: bool,
    pub rate_limit_per_second: Option<i64>,
    pub concurrency_cap: Option<i64>,
    pub timeout_ms: i64,
    pub max_response_bytes: i64,
    pub gateway_timezone: String,
}

#[derive(Debug, Clone)]
pub struct NewCryptoProfile {
    pub gateway_version_id: Uuid,
    pub name: String,
    pub purpose: String,
    pub algorithm: String,
    pub secret_key_ref: Option<String>,
    pub secret_key_encoding: String,
    pub canonicalization_mode: String,
    pub template_string: Option<String>,
    pub included_fields: Value,
    pub excluded_fields: Value,
    pub output_encoding: String,
}

#[derive(Debug, Clone)]
pub struct NewRail {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    pub collection_mode: String,
    pub sub_modes: Option<Value>,
    pub currency: String,
    pub capabilities: Value,
    pub instructions_ar: Option<String>,
    pub instructions_en: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewRailField {
    pub key: String,
    pub field_type: String,
    pub label_ar: String,
    pub label_en: String,
    pub placeholder_ar: Option<String>,
    pub placeholder_en: Option<String>,
    pub required: bool,
    pub regex: Option<String>,
    pub min_length: Option<i64>,
    pub max_length: Option<i64>,
    pub sensitivity: String,
    pub options: Option<Value>,
    pub order_index: i64,
}

#[derive(Debug, Clone)]
pub struct NewStepParameter {
    pub place: String,
    pub key: String,
    pub source: String,
    pub selector: Option<String>,
    pub constant_value: Option<String>,
    pub crypto_profile_id: Option<Uuid>,
    pub transforms: Value,
}

#[derive(Debug, Clone)]
pub struct NewStepOutput {
    pub name: String,
    pub selector: Option<String>,
    pub transforms: Value,
    pub store_as: String,
    pub required: bool,
}

#[derive(Debug, Clone)]
pub struct NewFlowStep {
    pub order_index: i32,
    pub step_type: String,
    pub method: Option<String>,
    pub url_template: Option<String>,
    pub content_type: Option<String>,
    pub xml_template: Option<String>,
    pub timeout_ms: Option<i64>,
    pub success_check: Option<Value>,
    pub side_effect: String,
    pub retry_policy: String,
    pub point_of_no_return: bool,
    pub idempotency_config: Value,
    pub parameters: Vec<NewStepParameter>,
    pub outputs: Vec<NewStepOutput>,
}

#[derive(Debug, Clone)]
pub struct NewFlow {
    pub gateway_version_id: Uuid,
    pub rail_id: Uuid,
    pub sub_mode: Option<String>,
    pub phase: String,
    pub steps: Vec<NewFlowStep>,
}

#[derive(Debug, Clone)]
pub struct NewStatusRule {
    pub gateway_version_id: Uuid,
    pub phase: String,
    pub order_index: i32,
    pub selector: String,
    pub op: String,
    pub value_json: Value,
    pub canonical_status: String,
    pub canonical_substatus: Option<String>,
    pub canonical_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewErrorMap {
    pub gateway_version_id: Uuid,
    pub gateway_code: String,
    pub canonical_error: String,
    pub classification: String,
    pub retryable: bool,
    pub counts_toward_lockout: bool,
    pub counts_toward_breaker: bool,
    pub customer_message_ar: Option<String>,
    pub customer_message_en: Option<String>,
    pub operator_hint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewChannel {
    pub gateway_version_id: Uuid,
    pub channel_type: String,
    pub path_token: String,
    pub crypto_profile_id: Option<Uuid>,
    pub verify_method: String,
    pub signature_header: Option<String>,
    pub timestamp_selector: Option<String>,
    pub timestamp_tolerance_sec: i64,
    pub ip_allowlist: Value,
    pub body_format: String,
    pub correlation_selector: Option<String>,
    pub dedupe_key_selector: Option<String>,
    pub event_map: Value,
    pub must_inquire: bool,
    pub ack_status: i64,
    pub ack_body_template: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewRailRoute {
    pub rail_id: Uuid,
    pub gateway_id: Uuid,
    pub credential_policy: String,
    pub priority: i64,
    pub routing_strategy: String,
    pub weight: i64,
    pub cost_model: Value,
    pub mismatch_policy: Value,
    pub min_amount: Decimal,
    pub max_amount: Option<Decimal>,
    pub daily_cap_amount: Option<Decimal>,
    pub status: String,
    pub health_state: String,
    pub scope: Value,
}

#[derive(Debug, Clone)]
pub struct NewCredentialEntry {
    pub key: String,
    pub entry_type: String,
    pub value: String,
    pub is_secret: bool,
    pub secret_version: i32,
}

#[derive(Debug, Clone)]
pub struct NewCredentialSet {
    pub gateway_id: Uuid,
    pub env: String,
    pub owner_type: String,
    pub settlement_target: String,
    pub entries: Value,
    pub status: String,
}

/// The write operations the materialiser needs. Every method joins the caller's transaction.
#[async_trait]
pub trait MaterializationStore: Send {
    async fn find_gateway_by_code(&mut self, code: &str) -> Result<Option<Uuid>, StoreError>;
    async fn create_gateway(&mut self, row: &NewGateway) -> Result<Uuid, StoreError>;
    async fn latest_version_number(&mut self, gateway_id: Uuid) -> Result<Option<i32>, StoreError>;
    async fn create_version(&mut self, row: &NewGatewayVersion) -> Result<Uuid, StoreError>;
    async fn create_environment(&mut self, row: &NewEnvironment) -> Result<(), StoreError>;
    async fn create_auth(&mut self, row: &NewAuth) -> Result<(), StoreError>;
    async fn create_setting(&mut self, row: &NewSetting) -> Result<(), StoreError>;
    async fn create_crypto_profile(&mut self, row: &NewCryptoProfile) -> Result<Uuid, StoreError>;
    async fn upsert_rail(&mut self, row: &NewRail) -> Result<Uuid, StoreError>;
    async fn replace_rail_fields(
        &mut self,
        rail_id: Uuid,
        rows: &[NewRailField],
    ) -> Result<(), StoreError>;
    async fn create_flow(&mut self, row: &NewFlow) -> Result<(), StoreError>;
    async fn create_status_rule(&mut self, row: &NewStatusRule) -> Result<(), StoreError>;
    async fn create_error_map(&mut self, row: &NewErrorMap) -> Result<(), StoreError>;
    async fn create_channel(&mut self, row: &NewChannel) -> Result<(), StoreError>;
    async fn upsert_rail_route(&mut self, row: &NewRailRoute) -> Result<Uuid, StoreError>;
    async fn upsert_credential_set(&mut self, row: &NewCredentialSet) -> Result<Uuid, StoreError>;
}

// ---------------------------------------------------------------------------
// The pure materialisation plan (what will be written, in order)
// ---------------------------------------------------------------------------

/// The row plan computed from a normalised spec before any row is written.
#[derive(Debug, Clone)]
pub struct MaterializePlan {
    pub snapshot: String,
    pub content_hash: String,
    pub change_note: String,
    pub environments: Vec<NewEnvironmentTemplate>,
    pub auth: Vec<NewAuthTemplate>,
    pub setting: NewSettingTemplate,
    pub crypto_profiles: Vec<NewCryptoProfileTemplate>,
    pub rail: NewRailTemplate,
    pub rail_fields: Vec<NewRailFieldTemplate>,
    pub flows: Vec<NewFlowTemplate>,
    pub status_rules: Vec<NewStatusRuleTemplate>,
    pub error_maps: Vec<NewErrorMapTemplate>,
    pub channels: Vec<NewChannelTemplate>,
    pub rail_route: NewRailRouteTemplate,
    pub credential_entries: Vec<NewCredentialEntryTemplate>,
}

/// Environment row without the version id (assigned by the transaction).
#[derive(Debug, Clone)]
pub struct NewEnvironmentTemplate {
    pub env: String,
    pub base_urls: Value,
    pub allowed_hosts: Value,
    pub inbound_ip_allowlist: Value,
    pub outbound_egress_ips: Value,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct NewAuthTemplate {
    pub env: String,
    pub method: String,
    pub apply: String,
    pub refresh_config: Value,
}

#[derive(Debug, Clone)]
pub struct NewSettingTemplate {
    pub amount_scale: i64,
    pub amount_precision: i64,
    pub amount_rounding: String,
    pub amount_format: String,
    pub reference_format: Value,
    pub session_ttl_seconds: i64,
    pub otp_ttl_seconds: i64,
    pub otp_resend_cooldown_seconds: i64,
    pub max_otp_attempts: i64,
    pub supports_status_check: bool,
    pub status_check_min_age_seconds: Option<i64>,
    pub supports_idempotency_key: bool,
    pub supports_cancel: bool,
    pub rate_limit_per_second: Option<i64>,
    pub concurrency_cap: Option<i64>,
    pub timeout_ms: i64,
    pub max_response_bytes: i64,
    pub gateway_timezone: String,
}

#[derive(Debug, Clone)]
pub struct NewCryptoProfileTemplate {
    pub name: String,
    pub purpose: String,
    pub algorithm: String,
    pub secret_key_ref: Option<String>,
    pub secret_key_encoding: String,
    pub canonicalization_mode: String,
    pub template_string: Option<String>,
    pub included_fields: Value,
    pub excluded_fields: Value,
    pub output_encoding: String,
}

#[derive(Debug, Clone)]
pub struct NewRailTemplate {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    pub collection_mode: String,
    pub sub_modes: Option<Value>,
    pub currency: String,
    pub capabilities: Value,
    pub instructions_ar: Option<String>,
    pub instructions_en: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewRailFieldTemplate {
    pub key: String,
    pub field_type: String,
    pub label_ar: String,
    pub label_en: String,
    pub placeholder_ar: Option<String>,
    pub placeholder_en: Option<String>,
    pub required: bool,
    pub regex: Option<String>,
    pub min_length: Option<i64>,
    pub max_length: Option<i64>,
    pub sensitivity: String,
    pub options: Option<Value>,
    pub order_index: i64,
}

#[derive(Debug, Clone)]
pub struct NewFlowTemplate {
    pub sub_mode: Option<String>,
    pub phase: String,
    pub steps: Vec<NewFlowStepTemplate>,
}

#[derive(Debug, Clone)]
pub struct NewFlowStepTemplate {
    pub order_index: i32,
    pub step_type: String,
    pub method: Option<String>,
    pub url_template: Option<String>,
    pub content_type: Option<String>,
    pub xml_template: Option<String>,
    pub timeout_ms: Option<i64>,
    pub success_check: Option<Value>,
    pub side_effect: String,
    pub retry_policy: String,
    pub point_of_no_return: bool,
    pub idempotency_config: Value,
    pub parameters: Vec<NewStepParameterTemplate>,
    pub outputs: Vec<NewStepOutputTemplate>,
}

#[derive(Debug, Clone)]
pub struct NewStepParameterTemplate {
    pub place: String,
    pub key: String,
    pub source: String,
    pub selector: Option<String>,
    pub constant_value: Option<String>,
    pub crypto_profile_name: Option<String>,
    pub transforms: Value,
}

#[derive(Debug, Clone)]
pub struct NewStepOutputTemplate {
    pub name: String,
    pub selector: Option<String>,
    pub transforms: Value,
    pub store_as: String,
    pub required: bool,
}

#[derive(Debug, Clone)]
pub struct NewStatusRuleTemplate {
    pub phase: String,
    pub order_index: i32,
    pub selector: String,
    pub op: String,
    pub value_json: Value,
    pub canonical_status: String,
    pub canonical_substatus: Option<String>,
    pub canonical_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewErrorMapTemplate {
    pub gateway_code: String,
    pub canonical_error: String,
    pub classification: String,
    pub retryable: bool,
    pub counts_toward_lockout: bool,
    pub counts_toward_breaker: bool,
    pub customer_message_ar: Option<String>,
    pub customer_message_en: Option<String>,
    pub operator_hint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewChannelTemplate {
    pub channel_type: String,
    pub path_token: String,
    pub crypto_profile_name: Option<String>,
    pub verify_method: String,
    pub signature_header: Option<String>,
    pub timestamp_selector: Option<String>,
    pub timestamp_tolerance_sec: i64,
    pub ip_allowlist: Value,
    pub body_format: String,
    pub correlation_selector: Option<String>,
    pub dedupe_key_selector: Option<String>,
    pub event_map: Value,
    pub must_inquire: bool,
    pub ack_status: i64,
    pub ack_body_template: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewRailRouteTemplate {
    pub credential_policy: String,
    pub priority: i64,
    pub routing_strategy: String,
    pub weight: i64,
    pub cost_model: Value,
    pub mismatch_policy: Value,
    pub min_amount: Decimal,
    pub max_amount: Option<Decimal>,
    pub daily_cap_amount: Option<Decimal>,
    pub status: String,
    pub health_state: String,
    pub scope: Value,
}

#[derive(Debug, Clone)]
pub struct NewCredentialEntryTemplate {
    pub key: String,
    pub entry_type: String,
    pub value: String,
    pub is_secret: bool,
    pub secret_version: i32,
}

const CONTENT_TYPE_VALUES: [(&str, &str); 6] = [
    ("application/json", "APPLICATION_JSON"),
    (
        "application/x-www-form-urlencoded",
        "APPLICATION_FORM_URLENCODED",
    ),
    ("multipart/form-data", "MULTIPART_FORM_DATA"),
    ("application/xml", "APPLICATION_XML"),
    ("text/xml", "TEXT_XML"),
    ("text/plain", "TEXT_PLAIN"),
];

fn content_type_enum(value: Option<&str>) -> Option<String> {
    let value = value?.trim().to_ascii_lowercase();
    CONTENT_TYPE_VALUES
        .iter()
        .find(|(mime, _)| *mime == value)
        .map(|(_, name)| (*name).to_owned())
}

fn json(value: &Value) -> Value {
    js_normalise_value_owned(value)
}

fn js_normalise_value_owned(value: &Value) -> Value {
    crate::schema::js_normalise_value(value)
}

fn decimal(value: &str) -> Decimal {
    Decimal::from_str(value).unwrap_or_default()
}

fn to_flow_template(flow: &FlowSpec) -> NewFlowTemplate {
    let mut steps: Vec<&FlowStepSpec> = flow.steps.iter().collect();
    steps.sort_by_key(|step| step.order_index);
    NewFlowTemplate {
        sub_mode: flow.sub_mode.clone(),
        phase: flow.phase.clone(),
        steps: steps
            .iter()
            .enumerate()
            .map(|(index, step)| NewFlowStepTemplate {
                order_index: i32::try_from(index).unwrap_or(0),
                step_type: step.step_type.clone(),
                method: if step.step_type == "COMPUTE" {
                    step.compute.as_ref().map(|compute| compute.name.clone())
                } else if step.step_type == "RENDER" {
                    step.render.as_ref().map(|render| render.action.clone())
                } else {
                    step.method.clone()
                },
                url_template: step.url_template.clone(),
                content_type: content_type_enum(step.content_type.as_deref()),
                xml_template: step.xml_template.clone(),
                timeout_ms: step.timeout_ms,
                success_check: step
                    .assertions
                    .as_ref()
                    .filter(|assertions| !assertions.is_empty())
                    .and_then(|assertions| serde_json::to_value(assertions).ok())
                    .map(|value| json(&value)),
                side_effect: step.side_effect.clone(),
                retry_policy: step.retry_policy.clone(),
                point_of_no_return: step.point_of_no_return,
                idempotency_config: serde_json::to_value(&step.idempotency_config)
                    .map(|value| json(&value))
                    .unwrap_or(Value::Null),
                parameters: step
                    .parameters
                    .iter()
                    .map(|parameter| NewStepParameterTemplate {
                        place: parameter.place.clone(),
                        key: parameter.key.clone(),
                        source: parameter.source.clone(),
                        selector: parameter.selector.clone(),
                        constant_value: parameter
                            .constant_value
                            .as_ref()
                            .map(|value| js_string(Some(value))),
                        crypto_profile_name: parameter.crypto_profile.clone(),
                        transforms: serde_json::to_value(
                            parameter.transforms.clone().unwrap_or_default(),
                        )
                        .map(|value| json(&value))
                        .unwrap_or_else(|_| Value::Array(Vec::new())),
                    })
                    .collect(),
                outputs: step.outputs.iter().map(output_template).collect(),
            })
            .collect(),
    }
}

fn output_template(output: &StepOutputSpec) -> NewStepOutputTemplate {
    NewStepOutputTemplate {
        name: output.name.clone(),
        selector: output.selector.clone(),
        transforms: serde_json::to_value(output.transforms.clone().unwrap_or_default())
            .map(|value| json(&value))
            .unwrap_or_else(|_| Value::Array(Vec::new())),
        store_as: output.store_as.clone(),
        required: output.required,
    }
}

fn to_channel_template(channel: &ConfirmationChannelSpec) -> NewChannelTemplate {
    NewChannelTemplate {
        channel_type: channel.channel_type.clone(),
        path_token: channel.path_token.clone(),
        crypto_profile_name: channel.crypto_profile.clone(),
        verify_method: channel.verify_method.clone(),
        signature_header: channel.signature_header.clone(),
        timestamp_selector: channel.timestamp_selector.clone(),
        timestamp_tolerance_sec: channel.timestamp_tolerance_sec,
        ip_allowlist: Value::Array(
            channel
                .ip_allowlist
                .iter()
                .map(|ip| Value::String(ip.clone()))
                .collect(),
        ),
        body_format: channel.body_format.clone(),
        correlation_selector: channel.correlation_selector.clone(),
        dedupe_key_selector: channel.dedupe_key_selector.clone(),
        event_map: Value::Object(channel.event_map.clone()),
        must_inquire: channel.must_inquire,
        ack_status: channel.ack_status,
        ack_body_template: channel.ack_body_template.clone(),
    }
}

fn to_crypto_template(profile: &CryptoProfileSpec) -> NewCryptoProfileTemplate {
    NewCryptoProfileTemplate {
        name: profile.name.clone(),
        purpose: profile.purpose.clone(),
        algorithm: profile.algorithm.clone(),
        secret_key_ref: profile.secret_key_ref.clone(),
        secret_key_encoding: profile.secret_key_encoding.clone(),
        canonicalization_mode: profile.canonicalization_mode.clone(),
        template_string: profile.template_string.clone(),
        included_fields: Value::Array(
            profile
                .included_fields
                .iter()
                .map(|field| Value::String(field.clone()))
                .collect(),
        ),
        excluded_fields: Value::Array(
            profile
                .excluded_fields
                .iter()
                .map(|field| Value::String(field.clone()))
                .collect(),
        ),
        output_encoding: profile.output_encoding.clone(),
    }
}

fn auth_refresh_config(auth: &crate::schema::AuthSpec) -> Value {
    let mut map = Map::new();
    if let Some(value) = &auth.header_name {
        map.insert("header_name".to_owned(), Value::String(value.clone()));
    }
    if let Some(value) = &auth.query_name {
        map.insert("query_name".to_owned(), Value::String(value.clone()));
    }
    if let Some(value) = &auth.body_name {
        map.insert("body_name".to_owned(), Value::String(value.clone()));
    }
    if let Some(value) = &auth.token_endpoint {
        map.insert("token_endpoint".to_owned(), Value::String(value.clone()));
    }
    if let Some(value) = &auth.refresh_url {
        map.insert("refresh_url".to_owned(), Value::String(value.clone()));
    }
    if let Some(value) = auth.refresh_period_ms {
        map.insert("refresh_period_ms".to_owned(), Value::from(value));
    }
    if let Some(value) = &auth.signature_header {
        map.insert("signature_header".to_owned(), Value::String(value.clone()));
    }
    if let Some(value) = &auth.timestamp_header {
        map.insert("timestamp_header".to_owned(), Value::String(value.clone()));
    }
    if let Some(value) = &auth.signature_algorithm {
        map.insert(
            "signature_algorithm".to_owned(),
            Value::String(value.clone()),
        );
    }
    if let Some(extra) = &auth.refresh_config {
        for (key, value) in extra {
            map.insert(key.clone(), value.clone());
        }
    }
    Value::Object(map)
}

fn environment_template(environment: &EnvironmentSpec) -> NewEnvironmentTemplate {
    NewEnvironmentTemplate {
        env: environment.env.clone(),
        base_urls: Value::Object(environment.base_urls.clone()),
        allowed_hosts: Value::Array(
            environment
                .allowed_hosts
                .iter()
                .map(|host| Value::String(host.clone()))
                .collect(),
        ),
        inbound_ip_allowlist: Value::Array(
            environment
                .inbound_ip_allowlist
                .iter()
                .map(|ip| Value::String(ip.clone()))
                .collect(),
        ),
        outbound_egress_ips: Value::Array(Vec::new()),
        enabled: environment.enabled,
    }
}

/// Builds the pure plan. Public so tests (and reviewers) can assert it without a database.
pub fn plan_materialization(
    spec: &IntegrationSpec,
    mode: ImportMode,
    credentials_values: &BTreeMap<String, String>,
    sealer: &dyn SecretSealer,
) -> Result<MaterializePlan, ImportError> {
    let snapshot = snapshot_json(spec);
    let content_hash = sha256_hex(snapshot.as_bytes());
    let change_note = format!(
        "Smart AI import ({}) for rail '{}'",
        mode.as_str(),
        spec.rail.code
    );

    let mut credential_entries = Vec::new();
    for credential in &spec.required_credentials {
        let supplied = credentials_values.get(&credential.key);
        if credential.is_secret && supplied.is_none_or(String::is_empty) {
            // A missing secret does not fail the import: the DRAFT is created and the admin binds
            // it later from the portal. It is recorded as absent.
            continue;
        }
        let value = supplied.cloned().unwrap_or_default();
        let sealed = if credential.is_secret {
            sealer.seal(&value, "credential-set").map_err(|error| {
                ImportError::Store(StoreError::new(format!("CREDENTIAL_SEAL_FAILED: {error}")))
            })?
        } else {
            value
        };
        credential_entries.push(NewCredentialEntryTemplate {
            key: credential.key.clone(),
            entry_type: credential.credential_type.clone(),
            value: sealed,
            is_secret: credential.is_secret,
            secret_version: 1,
        });
    }

    Ok(MaterializePlan {
        snapshot,
        content_hash,
        change_note,
        environments: spec.environments.iter().map(environment_template).collect(),
        auth: spec
            .auth
            .iter()
            .map(|auth| NewAuthTemplate {
                env: auth.env.clone(),
                method: auth.method.clone(),
                apply: auth.apply.clone(),
                refresh_config: auth_refresh_config(auth),
            })
            .collect(),
        setting: NewSettingTemplate {
            amount_scale: spec.settings.amount_scale,
            amount_precision: spec.settings.amount_precision,
            amount_rounding: spec.settings.amount_rounding.clone(),
            amount_format: spec.settings.amount_format.clone(),
            reference_format: Value::Object(spec.settings.reference_format.clone()),
            session_ttl_seconds: spec.settings.session_ttl_seconds,
            otp_ttl_seconds: spec.settings.otp_ttl_seconds,
            otp_resend_cooldown_seconds: spec.settings.otp_resend_cooldown_seconds,
            max_otp_attempts: spec.settings.max_otp_attempts,
            supports_status_check: spec.settings.supports_status_check,
            status_check_min_age_seconds: spec.settings.status_check_min_age_seconds,
            supports_idempotency_key: spec.settings.supports_idempotency_key,
            supports_cancel: spec.settings.supports_cancel,
            rate_limit_per_second: spec.settings.rate_limit_per_second,
            concurrency_cap: spec.settings.concurrency_cap,
            timeout_ms: spec.settings.timeout_ms,
            max_response_bytes: spec.settings.max_response_bytes,
            gateway_timezone: spec.settings.gateway_timezone.clone(),
        },
        crypto_profiles: spec
            .crypto_profiles
            .iter()
            .map(to_crypto_template)
            .collect(),
        rail: NewRailTemplate {
            code: spec.rail.code.clone(),
            name_ar: spec.rail.name_ar.clone(),
            name_en: spec.rail.name_en.clone(),
            collection_mode: spec.rail.collection_mode.clone(),
            sub_modes: spec.rail.sub_modes.as_ref().map(|modes| {
                Value::Array(
                    modes
                        .iter()
                        .map(|mode| Value::String(mode.clone()))
                        .collect(),
                )
            }),
            currency: spec.rail.currency.clone(),
            capabilities: serde_json::to_value(&spec.rail.capabilities).unwrap_or(Value::Null),
            instructions_ar: spec.rail.instructions_ar.clone(),
            instructions_en: spec.rail.instructions_en.clone(),
        },
        rail_fields: spec
            .rail_fields
            .iter()
            .map(|field| NewRailFieldTemplate {
                key: field.key.clone(),
                field_type: field.field_type.clone(),
                label_ar: field.label_ar.clone(),
                label_en: field.label_en.clone(),
                placeholder_ar: field.placeholder_ar.clone(),
                placeholder_en: field.placeholder_en.clone(),
                required: field.required,
                regex: field.regex.clone(),
                min_length: field.min_length,
                max_length: field.max_length,
                sensitivity: field.sensitivity.clone(),
                options: field.options.as_ref().map(|options| {
                    Value::Array(
                        options
                            .iter()
                            .map(|option| Value::String(option.clone()))
                            .collect(),
                    )
                }),
                order_index: field.order_index,
            })
            .collect(),
        flows: spec.flows.iter().map(to_flow_template).collect(),
        status_rules: spec
            .status_rules
            .iter()
            .enumerate()
            .map(|(index, rule)| NewStatusRuleTemplate {
                phase: rule.phase.clone(),
                order_index: i32::try_from(index).unwrap_or(0),
                selector: rule.selector.clone(),
                op: rule.op.to_uppercase(),
                value_json: rule.value.clone().unwrap_or(Value::Null),
                canonical_status: rule.canonical_status.clone(),
                canonical_substatus: rule.canonical_substatus.clone(),
                canonical_error: rule.canonical_error.clone(),
            })
            .collect(),
        error_maps: spec
            .error_maps
            .iter()
            .map(|error_map| NewErrorMapTemplate {
                gateway_code: error_map.gateway_code.clone(),
                canonical_error: error_map.canonical_error.clone(),
                classification: error_map.classification.clone(),
                retryable: error_map.retryable,
                counts_toward_lockout: error_map.counts_toward_lockout,
                counts_toward_breaker: error_map.counts_toward_breaker,
                customer_message_ar: error_map.customer_message_ar.clone(),
                customer_message_en: error_map.customer_message_en.clone(),
                operator_hint: error_map.operator_hint.clone(),
            })
            .collect(),
        channels: spec
            .confirmation_channels
            .iter()
            .map(to_channel_template)
            .collect(),
        rail_route: NewRailRouteTemplate {
            credential_policy: spec.rail_route.credential_policy.clone(),
            priority: spec.rail_route.priority,
            routing_strategy: spec.rail_route.routing_strategy.clone(),
            weight: spec.rail_route.weight,
            cost_model: serde_json::to_value(&spec.rail_route.cost_model).unwrap_or(Value::Null),
            mismatch_policy: serde_json::to_value(&spec.rail_route.mismatch_policy)
                .unwrap_or(Value::Null),
            min_amount: decimal(&spec.rail_route.min_amount),
            max_amount: spec.rail_route.max_amount.as_deref().map(decimal),
            daily_cap_amount: spec.rail_route.daily_cap_amount.as_deref().map(decimal),
            status: "PAUSED".to_owned(),
            health_state: "HEALTHY".to_owned(),
            scope: Value::Object(spec.rail_route.scope.clone()),
        },
        credential_entries,
    })
}

/// Imports a verified spec as a DRAFT gateway version.
///
/// `store` owns the transaction; on any `Err` the caller rolls back.
pub async fn materialize_spec(
    store: &mut dyn MaterializationStore,
    input: &MaterializeInput,
    simulate_options: &SimulateOptions<'_>,
    sealer: &dyn SecretSealer,
) -> Result<MaterializeResult, ImportError> {
    // ---- 1. Double-check the spec inside core -------------------------------
    let verification = simulate_spec(&input.spec, simulate_options).await;
    let Some(spec) = verification
        .normalized_spec
        .clone()
        .filter(|_| verification.valid)
    else {
        return Err(ImportError::Verification {
            layers: verification.layers,
            errors: verification.errors,
            ai_repair_prompt: verification.ai_repair_prompt,
        });
    };

    // ---- 2. Bind the secrets with the Vault ---------------------------------
    let plan = plan_materialization(&spec, input.mode, &input.credentials_values, sealer)?;
    let execution_plane = input.execution_plane.trim().to_ascii_uppercase();
    if execution_plane != "LIVE" && execution_plane != "SANDBOX" {
        return Err(ImportError::EnvironmentMismatch {
            expected: execution_plane,
            found: spec
                .environments
                .iter()
                .map(|entry| entry.env.clone())
                .collect(),
        });
    }
    // Only the environment/auth rows of the current execution plane are written. A spec with
    // both SANDBOX and LIVE blocks (the common provider-doc shape) imports the row matching the
    // plane; a spec with no matching environment is refused before the transaction writes.
    let plane_environments: Vec<&crate::schema::EnvironmentSpec> = spec
        .environments
        .iter()
        .filter(|entry| entry.env.eq_ignore_ascii_case(&execution_plane))
        .collect();
    if plane_environments.is_empty() {
        return Err(ImportError::EnvironmentMismatch {
            expected: execution_plane,
            found: spec
                .environments
                .iter()
                .map(|entry| entry.env.clone())
                .collect(),
        });
    }
    let plane_auth: Vec<&crate::schema::AuthSpec> = spec
        .auth
        .iter()
        .filter(|entry| entry.env.eq_ignore_ascii_case(&execution_plane))
        .collect();

    // ---- 3. One atomic transaction (the store's) ----------------------------
    let gateway_id = match store.find_gateway_by_code(&spec.gateway.code).await? {
        Some(existing) => {
            if input.mode == ImportMode::CreateNew {
                return Err(ImportError::GatewayCodeTaken {
                    gateway_id: existing,
                    code: spec.gateway.code.clone(),
                });
            }
            existing
        }
        None => {
            let contract_version = spec.spec_version.clone();
            store
                .create_gateway(&NewGateway {
                    code: spec.gateway.code.clone(),
                    name: spec.gateway.name.clone(),
                    operator: spec.gateway.operator.clone(),
                    country: spec.gateway.country.to_uppercase(),
                    aliases: Value::Array(
                        spec.gateway
                            .aliases
                            .iter()
                            .map(|alias| Value::String(alias.clone()))
                            .collect(),
                    ),
                    kind: spec.gateway.kind.clone(),
                    verification_state: "UNVERIFIED".to_owned(),
                    risk_class: spec.gateway.risk_class.clone(),
                    provider_family: input.classification.provider_family.clone(),
                    provider_source: input.classification.provider_source.clone(),
                    provider_environment: input.classification.provider_environment.clone(),
                    provenance: input.classification.provenance.clone(),
                    contract_version: Some(contract_version),
                    contract_hash: Some(plan.content_hash.clone()),
                })
                .await?
        }
    };

    let latest = store.latest_version_number(gateway_id).await?;
    let version_number = latest.unwrap_or(0) + 1;
    let version_id = store
        .create_version(&NewGatewayVersion {
            gateway_id,
            version_number,
            snapshot: plan.snapshot.clone(),
            content_hash: plan.content_hash.clone(),
            state: "DRAFT".to_owned(),
            created_by: input.actor_id,
            change_note: plan.change_note.clone(),
        })
        .await?;

    for environment in &plan.environments {
        if !environment.env.eq_ignore_ascii_case(&execution_plane) {
            continue;
        }
        store
            .create_environment(&NewEnvironment {
                gateway_version_id: version_id,
                env: execution_plane.clone(),
                base_urls: environment.base_urls.clone(),
                allowed_hosts: environment.allowed_hosts.clone(),
                inbound_ip_allowlist: environment.inbound_ip_allowlist.clone(),
                outbound_egress_ips: environment.outbound_egress_ips.clone(),
                enabled: environment.enabled,
            })
            .await?;
    }

    for auth in &plan.auth {
        if !auth.env.eq_ignore_ascii_case(&execution_plane) {
            continue;
        }
        store
            .create_auth(&NewAuth {
                gateway_version_id: version_id,
                env: execution_plane.clone(),
                method: auth.method.clone(),
                apply: auth.apply.clone(),
                refresh_config: auth.refresh_config.clone(),
            })
            .await?;
    }

    store
        .create_setting(&NewSetting {
            gateway_version_id: version_id,
            amount_scale: plan.setting.amount_scale,
            amount_precision: plan.setting.amount_precision,
            amount_rounding: plan.setting.amount_rounding.clone(),
            amount_format: plan.setting.amount_format.clone(),
            reference_format: plan.setting.reference_format.clone(),
            session_ttl_seconds: plan.setting.session_ttl_seconds,
            otp_ttl_seconds: plan.setting.otp_ttl_seconds,
            otp_resend_cooldown_seconds: plan.setting.otp_resend_cooldown_seconds,
            max_otp_attempts: plan.setting.max_otp_attempts,
            supports_status_check: plan.setting.supports_status_check,
            status_check_min_age_seconds: plan.setting.status_check_min_age_seconds,
            supports_idempotency_key: plan.setting.supports_idempotency_key,
            supports_cancel: plan.setting.supports_cancel,
            rate_limit_per_second: plan.setting.rate_limit_per_second,
            concurrency_cap: plan.setting.concurrency_cap,
            timeout_ms: plan.setting.timeout_ms,
            max_response_bytes: plan.setting.max_response_bytes,
            gateway_timezone: plan.setting.gateway_timezone.clone(),
        })
        .await?;

    // Crypto profiles first so the channels and step parameters can reference them.
    let mut profile_ids: BTreeMap<String, Uuid> = BTreeMap::new();
    for profile in &plan.crypto_profiles {
        let id = store
            .create_crypto_profile(&NewCryptoProfile {
                gateway_version_id: version_id,
                name: profile.name.clone(),
                purpose: profile.purpose.clone(),
                algorithm: profile.algorithm.clone(),
                secret_key_ref: profile.secret_key_ref.clone(),
                secret_key_encoding: profile.secret_key_encoding.clone(),
                canonicalization_mode: profile.canonicalization_mode.clone(),
                template_string: profile.template_string.clone(),
                included_fields: profile.included_fields.clone(),
                excluded_fields: profile.excluded_fields.clone(),
                output_encoding: profile.output_encoding.clone(),
            })
            .await?;
        profile_ids.insert(profile.name.clone(), id);
    }

    let rail_id = store
        .upsert_rail(&NewRail {
            code: plan.rail.code.clone(),
            name_ar: plan.rail.name_ar.clone(),
            name_en: plan.rail.name_en.clone(),
            collection_mode: plan.rail.collection_mode.clone(),
            sub_modes: plan.rail.sub_modes.clone(),
            currency: plan.rail.currency.clone(),
            capabilities: plan.rail.capabilities.clone(),
            instructions_ar: plan.rail.instructions_ar.clone(),
            instructions_en: plan.rail.instructions_en.clone(),
        })
        .await?;

    let rail_fields: Vec<NewRailField> = plan
        .rail_fields
        .iter()
        .map(|field| NewRailField {
            key: field.key.clone(),
            field_type: field.field_type.clone(),
            label_ar: field.label_ar.clone(),
            label_en: field.label_en.clone(),
            placeholder_ar: field.placeholder_ar.clone(),
            placeholder_en: field.placeholder_en.clone(),
            required: field.required,
            regex: field.regex.clone(),
            min_length: field.min_length,
            max_length: field.max_length,
            sensitivity: field.sensitivity.clone(),
            options: field.options.clone(),
            order_index: field.order_index,
        })
        .collect();
    store.replace_rail_fields(rail_id, &rail_fields).await?;

    for flow in &plan.flows {
        store
            .create_flow(&NewFlow {
                gateway_version_id: version_id,
                rail_id,
                sub_mode: flow.sub_mode.clone(),
                phase: flow.phase.clone(),
                steps: flow
                    .steps
                    .iter()
                    .map(|step| NewFlowStep {
                        order_index: step.order_index,
                        step_type: step.step_type.clone(),
                        method: step.method.clone(),
                        url_template: step.url_template.clone(),
                        content_type: step.content_type.clone(),
                        xml_template: step.xml_template.clone(),
                        timeout_ms: step.timeout_ms,
                        success_check: step.success_check.clone(),
                        side_effect: step.side_effect.clone(),
                        retry_policy: step.retry_policy.clone(),
                        point_of_no_return: step.point_of_no_return,
                        idempotency_config: step.idempotency_config.clone(),
                        parameters: step
                            .parameters
                            .iter()
                            .map(|parameter| NewStepParameter {
                                place: parameter.place.clone(),
                                key: parameter.key.clone(),
                                source: parameter.source.clone(),
                                selector: parameter.selector.clone(),
                                constant_value: parameter.constant_value.clone(),
                                crypto_profile_id: parameter
                                    .crypto_profile_name
                                    .as_ref()
                                    .and_then(|name| profile_ids.get(name).copied()),
                                transforms: parameter.transforms.clone(),
                            })
                            .collect(),
                        outputs: step
                            .outputs
                            .iter()
                            .map(|output| NewStepOutput {
                                name: output.name.clone(),
                                selector: output.selector.clone(),
                                transforms: output.transforms.clone(),
                                store_as: output.store_as.clone(),
                                required: output.required,
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .await?;
    }

    let mut status_rule_count = 0usize;
    for rule in &plan.status_rules {
        store
            .create_status_rule(&NewStatusRule {
                gateway_version_id: version_id,
                phase: rule.phase.clone(),
                order_index: rule.order_index,
                selector: rule.selector.clone(),
                op: rule.op.clone(),
                value_json: rule.value_json.clone(),
                canonical_status: rule.canonical_status.clone(),
                canonical_substatus: rule.canonical_substatus.clone(),
                canonical_error: rule.canonical_error.clone(),
            })
            .await?;
        status_rule_count += 1;
    }

    for error_map in &plan.error_maps {
        store
            .create_error_map(&NewErrorMap {
                gateway_version_id: version_id,
                gateway_code: error_map.gateway_code.clone(),
                canonical_error: error_map.canonical_error.clone(),
                classification: error_map.classification.clone(),
                retryable: error_map.retryable,
                counts_toward_lockout: error_map.counts_toward_lockout,
                counts_toward_breaker: error_map.counts_toward_breaker,
                customer_message_ar: error_map.customer_message_ar.clone(),
                customer_message_en: error_map.customer_message_en.clone(),
                operator_hint: error_map.operator_hint.clone(),
            })
            .await?;
    }

    for channel in &plan.channels {
        store
            .create_channel(&NewChannel {
                gateway_version_id: version_id,
                channel_type: channel.channel_type.clone(),
                path_token: channel.path_token.clone(),
                crypto_profile_id: channel
                    .crypto_profile_name
                    .as_ref()
                    .and_then(|name| profile_ids.get(name).copied()),
                verify_method: channel.verify_method.clone(),
                signature_header: channel.signature_header.clone(),
                timestamp_selector: channel.timestamp_selector.clone(),
                timestamp_tolerance_sec: channel.timestamp_tolerance_sec,
                ip_allowlist: channel.ip_allowlist.clone(),
                body_format: channel.body_format.clone(),
                correlation_selector: channel.correlation_selector.clone(),
                dedupe_key_selector: channel.dedupe_key_selector.clone(),
                event_map: channel.event_map.clone(),
                must_inquire: channel.must_inquire,
                ack_status: channel.ack_status,
                ack_body_template: channel.ack_body_template.clone(),
            })
            .await?;
    }

    // The route is PAUSED on import: never live until the admin promotes it.
    let rail_route_id = store
        .upsert_rail_route(&NewRailRoute {
            rail_id,
            gateway_id,
            credential_policy: plan.rail_route.credential_policy.clone(),
            priority: plan.rail_route.priority,
            routing_strategy: plan.rail_route.routing_strategy.clone(),
            weight: plan.rail_route.weight,
            cost_model: plan.rail_route.cost_model.clone(),
            mismatch_policy: plan.rail_route.mismatch_policy.clone(),
            min_amount: plan.rail_route.min_amount,
            max_amount: plan.rail_route.max_amount,
            daily_cap_amount: plan.rail_route.daily_cap_amount,
            status: plan.rail_route.status.clone(),
            health_state: plan.rail_route.health_state.clone(),
            scope: plan.rail_route.scope.clone(),
        })
        .await?;

    let mut credential_set_id = None;
    if !spec.required_credentials.is_empty() {
        // The credential set belongs to the integration's execution plane. `check_environment`
        // is only honoured when it names that same plane.
        let env = match input.check_environment.as_deref() {
            Some(requested) if requested.eq_ignore_ascii_case(&execution_plane) => {
                execution_plane.clone()
            }
            _ => execution_plane.clone(),
        };
        credential_set_id = Some(
            store
                .upsert_credential_set(&NewCredentialSet {
                    gateway_id,
                    env,
                    owner_type: "PLATFORM".to_owned(),
                    settlement_target: "PLATFORM_CLEARING".to_owned(),
                    entries: Value::Array(
                        plan.credential_entries
                            .iter()
                            .map(|entry| {
                                serde_json::json!({
                                    "key": entry.key,
                                    "type": entry.entry_type,
                                    "value": entry.value,
                                    "isSecret": entry.is_secret,
                                    "secretVersion": entry.secret_version,
                                })
                            })
                            .collect(),
                    ),
                    status: "UNTESTED".to_owned(),
                })
                .await?,
        );
    }

    let counts = MaterializeCounts {
        environments: plane_environments.len(),
        auth: plane_auth.len(),
        crypto_profiles: spec.crypto_profiles.len(),
        flows: spec.flows.len(),
        steps: spec.flows.iter().map(|flow| flow.steps.len()).sum(),
        channels: spec.confirmation_channels.len(),
        status_rules: status_rule_count,
        error_maps: spec.error_maps.len(),
        rail_fields: spec.rail_fields.len(),
    };

    Ok(MaterializeResult {
        gateway_id,
        gateway_code: spec.gateway.code.clone(),
        gateway_version_id: version_id,
        version_number,
        version_state: "DRAFT".to_owned(),
        rail_id,
        rail_code: spec.rail.code.clone(),
        rail_route_id,
        credential_set_id,
        counts,
        verification,
        classification: input.classification.clone(),
    })
}

/// `parseImportRequest`: the payload shape before simulating.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedImportRequest {
    pub spec: Value,
    pub credentials_values: BTreeMap<String, String>,
    pub mode: ImportMode,
}

#[must_use]
pub fn parse_import_request(body: &Value) -> ParsedImportRequest {
    let record = body.as_object().cloned().unwrap_or_default();
    let mode = ImportMode::parse(
        record
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("CREATE_NEW"),
    );
    let raw_credentials = record
        .get("credentialsValues")
        .or_else(|| record.get("credentials_values"))
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));
    let mut credentials_values = BTreeMap::new();
    if let Value::Object(map) = raw_credentials {
        for (key, value) in map {
            if let Value::String(text) = value {
                credentials_values.insert(key, text);
            }
        }
    }
    ParsedImportRequest {
        spec: record.get("spec").cloned().unwrap_or(Value::Null),
        credentials_values,
        mode,
    }
}
