//! The seven production blueprints of design v5 §10.
//!
//! Port of `core-back/prisma/seedBlueprints.ts` (pure catalogue + `seedBlueprints` +
//! `seedPlatformCredentialSets`). The catalogue itself is the committed
//! [`crate::seed::data::BLUEPRINTS`] snapshot generated from the TypeScript module, so the data is
//! byte-identical. Everything that decides *what the database ends up with* is here:
//!
//! * the per-table upsert keys and which columns an update touches (operator changes survive a
//!   re-run exactly as with the Prisma `upsert` calls);
//! * flows and status rules have no natural unique key and are deleted and rebuilt per version;
//! * the gateway content hash (`sha256("<blueprint>:<gateway>:v1")`), the snapshot text and the
//!   single-`LIVE`-version state;
//! * the confirmation channels resolve their route and crypto profile after the version exists;
//! * one `PLATFORM`-owned `VERIFIED` credential set per gateway and environment so the seeded
//!   routes are visible.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use pg_types::generated::enums;

use crate::seed::data::{BLUEPRINTS, BLUEPRINT_SNAPSHOTS};
use crate::seed::SeedError;

const GATEWAY_VERSION_NUMBER: i32 = 1;
const SEED_ACTOR_EMAIL: &str = "gateway-admin@payment-gateway.internal";

/// `PLATFORM_EXTERNAL_MERCHANT_ID` — the sentinel of a platform-owned credential set.
pub const PLATFORM_EXTERNAL_MERCHANT_ID: &str = "PLATFORM";

/* ------------------------------------------------------------------------- *
 * Catalogue types (field names mirror the TypeScript interfaces)
 * ------------------------------------------------------------------------- */

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub catalogue: Vec<BlueprintCatalogEntry>,
    pub rail_capabilities: Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintCatalogEntry {
    pub key: String,
    pub name: String,
    pub description: String,
    pub gateway_codes: Vec<String>,
    pub rail_codes: Vec<String>,
    pub collection_modes: Vec<String>,
    pub kind: enums::GatewayKind,
    pub country: String,
    pub risk_class: enums::GatewayRiskClass,
    pub gateway_kinds: BTreeMap<String, enums::GatewayKind>,
    pub gateways: Vec<BlueprintGateway>,
    pub rails: Vec<BlueprintRail>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintGateway {
    pub code: String,
    pub name: String,
    pub operator: String,
    pub aliases: Vec<String>,
    pub kind: enums::GatewayKind,
    pub verification_state: enums::GatewayVerificationState,
    /// Raw `auth` object. Kept as JSON so [`snapshot_for`] reproduces the TypeScript
    /// `JSON.stringify` byte for byte (the literal key order differs from the interface order).
    pub auth: Value,
    pub environments: Vec<BlueprintEnvironment>,
    /// Raw `settings` object (same reason as [`Self::auth`]).
    pub settings: Value,
    pub crypto_profiles: Vec<BlueprintCryptoProfile>,
    pub flows: Vec<BlueprintFlow>,
    pub channels: Vec<BlueprintChannel>,
    pub status_rules: Vec<BlueprintStatusRule>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintAuth {
    pub method: enums::AuthMethod,
    pub auth_apply: enums::AuthApply,
    #[serde(default)]
    pub refresh_config_json: Option<Value>,
    #[serde(default)]
    pub token_endpoint_path: Option<String>,
    #[serde(default)]
    pub access_token_selector: Option<String>,
    #[serde(default)]
    pub expires_in_selector: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintEnvironment {
    pub env: enums::GatewayEnvironmentType,
    pub base_urls: Value,
    pub allowed_hosts: Vec<String>,
    pub inbound_ip_allowlist: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintSettings {
    pub amount_scale: i32,
    pub amount_precision: i32,
    pub amount_rounding: String,
    pub amount_format: String,
    pub reference_format: Value,
    pub session_ttl_seconds: i32,
    pub otp_ttl_seconds: i32,
    pub otp_resend_cooldown_seconds: i32,
    pub max_otp_attempts: i32,
    pub supports_status_check: bool,
    #[serde(default)]
    pub status_check_min_age_seconds: Option<i32>,
    pub supports_idempotency_key: bool,
    pub supports_cancel: bool,
    pub timeout_ms: i32,
    pub max_response_bytes: i32,
    pub gateway_timezone: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintCryptoProfile {
    pub name: String,
    pub purpose: enums::CryptoPurpose,
    pub algorithm: enums::CryptoAlgorithm,
    #[serde(default)]
    pub secret_key_ref: Option<String>,
    pub secret_key_encoding: enums::SecretKeyEncoding,
    pub canonicalization_mode: enums::CanonicalizationMode,
    #[serde(default)]
    pub template_string: Option<String>,
    pub included_fields: Vec<String>,
    pub excluded_fields: Vec<String>,
    pub output_encoding: enums::OutputEncoding,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintFlow {
    pub phase: enums::FlowPhase,
    #[serde(default)]
    pub sub_mode: Option<String>,
    #[serde(default)]
    pub rail_code: Option<String>,
    pub steps: Vec<BlueprintStep>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintStep {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: enums::FlowStepType,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub url_template: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub timeout_ms: Option<i32>,
    pub side_effect: enums::SideEffect,
    pub retry_policy: enums::RetryPolicy,
    pub point_of_no_return: bool,
    pub idempotency_config: Value,
    #[serde(default)]
    pub success_check: Option<Value>,
    #[serde(default)]
    pub parameters: Vec<BlueprintParameter>,
    #[serde(default)]
    pub outputs: Vec<BlueprintOutput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintParameter {
    pub place: enums::StepParameterPlace,
    pub key: String,
    pub source: enums::StepParameterSource,
    #[serde(default)]
    pub selector: Option<String>,
    #[serde(default)]
    pub constant_value: Option<String>,
    #[serde(default)]
    pub transforms: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintOutput {
    pub name: String,
    #[serde(default)]
    pub selector: Option<String>,
    #[serde(default)]
    pub transforms: Option<Value>,
    pub store_as: enums::StepOutputStoreAs,
    #[serde(default)]
    pub required: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintChannel {
    #[serde(rename = "type")]
    pub kind: enums::ConfirmationChannelType,
    pub rail_code: String,
    pub path_token: String,
    pub verify_method: enums::VerifyMethod,
    #[serde(default)]
    pub signature_header: Option<String>,
    #[serde(default)]
    pub timestamp_selector: Option<String>,
    pub timestamp_tolerance_sec: i32,
    pub ip_allowlist: Vec<String>,
    pub body_format: enums::BodyFormat,
    #[serde(default)]
    pub correlation_selector: Option<String>,
    #[serde(default)]
    pub dedupe_key_selector: Option<String>,
    pub event_map: Value,
    pub must_inquire: bool,
    pub ack_status: i32,
    #[serde(default)]
    pub ack_body_template: Option<String>,
    #[serde(default)]
    pub crypto_profile_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintStatusRule {
    pub phase: String,
    pub selector: String,
    pub op: enums::StatusRuleOp,
    #[serde(default)]
    pub value: Option<Value>,
    pub canonical_status: enums::CanonicalStatus,
    #[serde(default)]
    pub canonical_substatus: Option<String>,
    #[serde(default)]
    pub canonical_error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintRail {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    pub collection_mode: enums::CollectionMode,
    pub sub_modes: Vec<String>,
    #[serde(with = "rust_decimal::serde::str")]
    pub min_amount: Decimal,
    #[serde(default, with = "rust_decimal::serde::str_option")]
    pub max_amount: Option<Decimal>,
    pub instructions_ar: String,
    pub instructions_en: String,
    pub fields: Vec<BlueprintRailField>,
    pub routes: Vec<BlueprintRailRoute>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintRailField {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: enums::RailFieldType,
    #[serde(default)]
    pub checksum: Option<enums::ChecksumType>,
    pub label_ar: String,
    pub label_en: String,
    #[serde(default)]
    pub placeholder_ar: Option<String>,
    #[serde(default)]
    pub placeholder_en: Option<String>,
    #[serde(default)]
    pub regex: Option<String>,
    #[serde(default)]
    pub min_length: Option<i32>,
    #[serde(default)]
    pub max_length: Option<i32>,
    #[serde(default, with = "rust_decimal::serde::str_option")]
    pub min_val: Option<Decimal>,
    #[serde(default, with = "rust_decimal::serde::str_option")]
    pub max_val: Option<Decimal>,
    #[serde(default)]
    pub options_json: Option<Value>,
    pub required: bool,
    pub order_index: i32,
    pub sensitivity: enums::RailFieldSensitivity,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintRailRoute {
    pub gateway_code: String,
    pub credential_policy: enums::CredentialPolicy,
    pub priority: i32,
    #[serde(default)]
    pub routing_strategy: Option<enums::RoutingStrategy>,
    #[serde(default)]
    pub weight: Option<i32>,
    pub cost_model: Value,
    pub mismatch_policy: Value,
    #[serde(with = "rust_decimal::serde::str")]
    pub min_amount: Decimal,
    #[serde(default, with = "rust_decimal::serde::str_option")]
    pub max_amount: Option<Decimal>,
    #[serde(default, with = "rust_decimal::serde::str_option")]
    pub daily_cap_amount: Option<Decimal>,
    pub status: enums::RouteStatus,
    pub health_state: enums::HealthState,
    pub scope: Value,
    #[serde(default)]
    pub widget: Option<BlueprintWidget>,
    #[serde(default)]
    pub redirect: Option<BlueprintRedirect>,
    #[serde(default)]
    pub poll_policy: Option<BlueprintPollPolicy>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintWidget {
    pub kind: enums::WidgetKind,
    #[serde(default)]
    pub sdk_driver: Option<String>,
    pub script_urls: Value,
    pub script_sri_hashes: Value,
    pub config_template: Value,
    pub callbacks_map: Value,
    pub allowed_origins: Value,
    pub iframe_sandbox_attrs: Value,
    #[serde(default)]
    pub csp_additions: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintRedirect {
    pub method: enums::RedirectMethod,
    pub url_source_output: String,
    #[serde(default)]
    pub form_fields_output: Option<String>,
    pub target: enums::RedirectTarget,
    pub return_method_expected: enums::ReturnMethod,
    pub return_params_map: Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintPollPolicy {
    pub first_after_seconds: i32,
    pub backoff_seconds: Value,
    pub max_duration_seconds: i32,
    pub stop_on_states: Value,
}

/// `blueprint-snapshots.json`: the TS-computed version hashes and snapshot texts.
#[derive(Debug, Clone, Deserialize)]
pub struct SnapshotCatalog(pub BTreeMap<String, BTreeMap<String, SnapshotEntry>>);

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotEntry {
    pub content_hash: String,
    pub snapshot: String,
}

/// Parses the committed blueprint catalogue.
///
/// # Errors
/// Returns [`SeedError::Data`] when the snapshot is malformed.
pub fn catalogue() -> Result<Catalog, SeedError> {
    serde_json::from_str(BLUEPRINTS)
        .map_err(|error| SeedError::Data(format!("seed data/blueprints.json: {error}")))
}

/// Parses the TS-computed version hashes/snapshots.
///
/// # Errors
/// Returns [`SeedError::Data`] when the snapshot is malformed.
pub fn snapshots() -> Result<SnapshotCatalog, SeedError> {
    serde_json::from_str(BLUEPRINT_SNAPSHOTS)
        .map_err(|error| SeedError::Data(format!("seed data/blueprint-snapshots.json: {error}")))
}

/// `contentHashFor(blueprintKey, gatewayCode, 1)`.
#[must_use]
pub fn content_hash(blueprint_key: &str, gateway_code: &str) -> String {
    pg_crypto::sha256_hex(
        format!("{blueprint_key}:{gateway_code}:v{GATEWAY_VERSION_NUMBER}").as_bytes(),
    )
}

/// `snapshotFor(...)`: the exact `JSON.stringify` text the TS seeder stores.
///
/// # Errors
/// Returns [`SeedError::Data`] when the catalogue value cannot be serialised.
pub fn snapshot_for(
    blueprint: &BlueprintCatalogEntry,
    gateway: &BlueprintGateway,
) -> Result<String, SeedError> {
    let crypto_profiles: Vec<Value> = gateway
        .crypto_profiles
        .iter()
        .map(|profile| Value::String(profile.name.clone()))
        .collect();
    let flows: Vec<Value> = gateway
        .flows
        .iter()
        .map(|flow| {
            let steps: Vec<Value> = flow
                .steps
                .iter()
                .map(|step| {
                    json!({
                        "name": step.name,
                        "type": step.kind,
                        "sideEffect": step.side_effect,
                        "retryPolicy": step.retry_policy,
                        "pointOfNoReturn": step.point_of_no_return,
                    })
                })
                .collect();
            json!({
                "phase": flow.phase,
                "subMode": flow.sub_mode,
                "railCode": flow.rail_code,
                "steps": steps,
            })
        })
        .collect();
    let channels: Vec<Value> = gateway
        .channels
        .iter()
        .map(|channel| Value::String(channel.path_token.clone()))
        .collect();
    let snapshot = json!({
        "blueprintKey": blueprint.key,
        "gatewayCode": gateway.code,
        "versionNumber": GATEWAY_VERSION_NUMBER,
        "kind": gateway.kind,
        "auth": gateway.auth,
        "settings": gateway.settings,
        "cryptoProfiles": crypto_profiles,
        "flows": flows,
        "channels": channels,
    });
    serde_json::to_string(&snapshot)
        .map_err(|error| SeedError::Data(format!("blueprint snapshot: {error}")))
}

impl BlueprintGateway {
    /// The typed `auth` view used by the seeder.
    ///
    /// # Errors
    /// Returns [`SeedError::Data`] when the committed snapshot is malformed.
    pub fn typed_auth(&self) -> Result<BlueprintAuth, SeedError> {
        serde_json::from_value(self.auth.clone())
            .map_err(|error| SeedError::Data(format!("gateway {} auth: {error}", self.code)))
    }

    /// The typed `settings` view used by the seeder.
    ///
    /// # Errors
    /// Returns [`SeedError::Data`] when the committed snapshot is malformed.
    pub fn typed_settings(&self) -> Result<BlueprintSettings, SeedError> {
        serde_json::from_value(self.settings.clone())
            .map_err(|error| SeedError::Data(format!("gateway {} settings: {error}", self.code)))
    }
}

/// Verifies every gateway's content hash and snapshot text against the TS-generated vector.
///
/// # Errors
/// Returns [`SeedError::Data`] on the first mismatch.
pub fn verify_snapshots(catalog: &Catalog, expected: &SnapshotCatalog) -> Result<(), SeedError> {
    for blueprint in &catalog.catalogue {
        let entries = expected.0.get(&blueprint.key).ok_or_else(|| {
            SeedError::Data(format!(
                "blueprint-snapshots.json has no entry for {}",
                blueprint.key
            ))
        })?;
        for gateway in &blueprint.gateways {
            let entry = entries.get(&gateway.code).ok_or_else(|| {
                SeedError::Data(format!(
                    "blueprint-snapshots.json has no entry for {}:{}",
                    blueprint.key, gateway.code
                ))
            })?;
            let hash = content_hash(&blueprint.key, &gateway.code);
            if hash != entry.content_hash {
                return Err(SeedError::Data(format!(
                    "blueprint content hash mismatch for {}:{}",
                    blueprint.key, gateway.code
                )));
            }
            let snapshot = snapshot_for(blueprint, gateway)?;
            if snapshot != entry.snapshot {
                return Err(SeedError::Data(format!(
                    "blueprint snapshot mismatch for {}:{}",
                    blueprint.key, gateway.code
                )));
            }
        }
    }
    Ok(())
}

/* ------------------------------------------------------------------------- *
 * Pure helpers
 * ------------------------------------------------------------------------- */

/// `normalizeRouteScope`: drops empty arrays (an empty list would exclude every merchant).
#[must_use]
pub fn normalize_route_scope(scope: &Value) -> Value {
    let Some(map) = scope.as_object() else {
        return scope.clone();
    };
    let mut output = Map::new();
    for (key, value) in map {
        if value.as_array().is_some_and(Vec::is_empty) {
            continue;
        }
        output.insert(key.clone(), value.clone());
    }
    Value::Object(output)
}

/// `refreshConfigFor`: adds the token-endpoint triple when `tokenEndpointPath` is set.
#[must_use]
pub fn refresh_config_for(
    auth: &BlueprintAuth,
    environment: &BlueprintEnvironment,
) -> Option<Value> {
    let mut config = auth
        .refresh_config_json
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(path) = &auth.token_endpoint_path {
        let base = environment
            .base_urls
            .get("api")
            .and_then(Value::as_str)
            .unwrap_or_default();
        config.insert(
            "token_endpoint".to_owned(),
            Value::String(format!("{base}{path}")),
        );
        config.insert(
            "access_token_selector".to_owned(),
            Value::String(
                auth.access_token_selector
                    .clone()
                    .unwrap_or_else(|| "access_token".to_owned()),
            ),
        );
        config.insert(
            "expires_in_selector".to_owned(),
            Value::String(
                auth.expires_in_selector
                    .clone()
                    .unwrap_or_else(|| "expires_in".to_owned()),
            ),
        );
    }
    if config.is_empty() {
        None
    } else {
        Some(Value::Object(config))
    }
}

/// The mime → `ContentType` map of `seedBlueprints.ts`.
#[must_use]
pub fn content_type_for(value: Option<&str>) -> Option<enums::ContentType> {
    value.map(|mime| match mime {
        "application/json" => enums::ContentType::ApplicationJson,
        "application/x-www-form-urlencoded" => enums::ContentType::ApplicationFormUrlencoded,
        "multipart/form-data" => enums::ContentType::MultipartFormData,
        "application/xml" => enums::ContentType::ApplicationXml,
        "text/xml" => enums::ContentType::TextXml,
        _ => enums::ContentType::TextPlain,
    })
}

/// Rows written by [`seed_blueprints`] (created *or* refreshed, except flows/steps which are
/// rebuilt).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BlueprintCounts {
    pub gateways: u64,
    pub rails: u64,
    pub rail_fields: u64,
    pub routes: u64,
    pub flows: u64,
    pub flow_steps: u64,
    pub status_rules: u64,
    pub channels: u64,
    pub versions: u64,
}

fn empty_array() -> Value {
    Value::Array(Vec::new())
}

async fn rail_row_id(pool: &PgPool, code: &str) -> Result<Option<Uuid>, SeedError> {
    Ok(sqlx::query_scalar("SELECT id FROM rails WHERE code = $1")
        .bind(code)
        .fetch_optional(pool)
        .await?)
}

/* ------------------------------------------------------------------------- *
 * Seeding
 * ------------------------------------------------------------------------- */

/// Seeds (or refreshes) the whole blueprint catalogue.
///
/// The caller must run the base seed first: the `LIVE` gateway versions are attributed to
/// `gateway-admin@payment-gateway.internal`, exactly as TS requires.
///
/// # Errors
/// Returns [`SeedError::Data`] when the actor is missing or the catalogue is inconsistent and
/// [`SeedError::Database`] on a rejected statement.
pub async fn seed_blueprints(
    pool: &PgPool,
    catalog: &Catalog,
) -> Result<BlueprintCounts, SeedError> {
    let actor: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(SEED_ACTOR_EMAIL)
        .fetch_optional(pool)
        .await?;
    let actor = actor.ok_or_else(|| {
        SeedError::Data(format!(
            "The seed actor '{SEED_ACTOR_EMAIL}' does not exist. Run the platform seed before the blueprints."
        ))
    })?;

    let capabilities = serde_json::to_string(&catalog.rail_capabilities)
        .map_err(|error| SeedError::Data(format!("rail capabilities: {error}")))?;
    let plane: String = sqlx::query_scalar("SELECT plane FROM system_execution_plane WHERE id = 1")
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| SeedError::Config("system_execution_plane row is missing".to_owned()))?;
    let sandbox = plane.eq_ignore_ascii_case("SANDBOX");
    let provider_source = if sandbox {
        "EMULATED_FAKE_RAILS"
    } else {
        "OFFICIAL_PROVIDER"
    };
    let provider_environment = if sandbox { "EMULATOR" } else { "PRODUCTION" };
    let provenance = if sandbox { "EMULATOR_FIXTURE" } else { "SEED" };
    let mut counts = BlueprintCounts::default();

    for blueprint in &catalog.catalogue {
        // 1. The gateway rows themselves.
        for gateway in &blueprint.gateways {
            let kind = blueprint
                .gateway_kinds
                .get(&gateway.code)
                .copied()
                .unwrap_or(gateway.kind);
            let metadata = json!({
                "blueprintKey": blueprint.key,
                "collectionModes": blueprint.collection_modes,
                "description": blueprint.description,
            });
            let metadata = serde_json::to_string(&metadata)
                .map_err(|error| SeedError::Data(format!("gateway metadata: {error}")))?;
            sqlx::query(
                r#"INSERT INTO gateways
                     (id, updated_at, code, name, operator, country, aliases, kind,
                      verification_state, risk_class, metadata, provider_family,
                      provider_source, provider_environment, provenance, contract_version)
                   VALUES ($1, now(), $2, $3, $4, $5, $6::jsonb, $7::"GatewayKind",
                           $8::"GatewayVerificationState", $9::"GatewayRiskClass", $10::jsonb,
                           $11, $12::"ProviderSource", $13::"ProviderEnvironment", $14, 'v1')
                   ON CONFLICT (code) DO UPDATE SET
                     name = EXCLUDED.name,
                     operator = EXCLUDED.operator,
                     aliases = EXCLUDED.aliases,
                     kind = EXCLUDED.kind,
                     country = EXCLUDED.country,
                     risk_class = EXCLUDED.risk_class,
                     verification_state = EXCLUDED.verification_state,
                     metadata = EXCLUDED.metadata,
                     updated_at = now()"#,
            )
            .bind(Uuid::now_v7())
            .bind(&gateway.code)
            .bind(&gateway.name)
            .bind(&gateway.operator)
            .bind(&blueprint.country)
            .bind(
                serde_json::to_string(&gateway.aliases)
                    .map_err(|error| SeedError::Data(format!("gateway aliases: {error}")))?,
            )
            .bind(kind)
            .bind(gateway.verification_state)
            .bind(blueprint.risk_class)
            .bind(metadata)
            .bind(&gateway.code)
            .bind(provider_source)
            .bind(provider_environment)
            .bind(provenance)
            .execute(pool)
            .await?;
            counts.gateways += 1;
        }

        // 2. The rails, their customer-facing fields and their routes.
        for rail in &blueprint.rails {
            seed_rail(pool, blueprint, rail, &capabilities, &mut counts).await?;
            seed_routes(
                pool,
                rail,
                provider_source,
                provider_environment,
                &mut counts,
            )
            .await?;
        }

        // 3. The current execution-plane configuration version of every gateway.
        for gateway in &blueprint.gateways {
            let version_id =
                seed_gateway_version(pool, blueprint, gateway, actor, &plane, &mut counts).await?;
            sqlx::query(
                "UPDATE gateways SET active_version_id = $2, status = 'LIVE', updated_at = now() \
                 WHERE code = $1",
            )
            .bind(&gateway.code)
            .bind(version_id)
            .execute(pool)
            .await?;
        }

        // 4. The confirmation channels (they reference the rail routes).
        for gateway in &blueprint.gateways {
            let content_hash = content_hash(&blueprint.key, &gateway.code);
            let version_id: Option<Uuid> =
                sqlx::query_scalar("SELECT id FROM gateway_versions WHERE content_hash = $1")
                    .bind(content_hash)
                    .fetch_optional(pool)
                    .await?;
            let version_id = version_id.ok_or_else(|| {
                SeedError::Data(format!(
                    "gateway version for {}:{} disappeared during seeding",
                    blueprint.key, gateway.code
                ))
            })?;
            seed_channels(pool, gateway, version_id, &plane).await?;
            counts.channels += gateway.channels.len() as u64;
        }
    }

    Ok(counts)
}

async fn seed_rail(
    pool: &PgPool,
    blueprint: &BlueprintCatalogEntry,
    rail: &BlueprintRail,
    capabilities: &str,
    counts: &mut BlueprintCounts,
) -> Result<(), SeedError> {
    let metadata = serde_json::to_string(&json!({
        "blueprintKey": blueprint.key,
        "collectionModes": blueprint.collection_modes,
    }))
    .map_err(|error| SeedError::Data(format!("rail metadata: {error}")))?;
    let sub_modes = serde_json::to_string(&rail.sub_modes)
        .map_err(|error| SeedError::Data(format!("rail subModes: {error}")))?;

    sqlx::query(
        r#"INSERT INTO rails
             (id, updated_at, code, name_ar, name_en, collection_mode, sub_modes, currency,
              min_amount, max_amount, blocked, capabilities, instructions_ar, instructions_en,
              metadata)
           VALUES ($1, now(), $2, $3, $4, $5::"CollectionMode", $6::jsonb, 'LYD',
                   $7, $8, false, $9::jsonb, $10, $11, $12::jsonb)
           ON CONFLICT (code) DO UPDATE SET
             name_ar = EXCLUDED.name_ar,
             name_en = EXCLUDED.name_en,
             collection_mode = EXCLUDED.collection_mode,
             sub_modes = EXCLUDED.sub_modes,
             currency = EXCLUDED.currency,
             min_amount = EXCLUDED.min_amount,
             max_amount = EXCLUDED.max_amount,
             blocked = false,
             capabilities = EXCLUDED.capabilities,
             instructions_ar = EXCLUDED.instructions_ar,
             instructions_en = EXCLUDED.instructions_en,
             metadata = EXCLUDED.metadata,
             updated_at = now()"#,
    )
    .bind(Uuid::now_v7())
    .bind(&rail.code)
    .bind(&rail.name_ar)
    .bind(&rail.name_en)
    .bind(rail.collection_mode)
    .bind(sub_modes)
    .bind(rail.min_amount)
    .bind(rail.max_amount)
    .bind(capabilities)
    .bind(&rail.instructions_ar)
    .bind(&rail.instructions_en)
    .bind(metadata)
    .execute(pool)
    .await?;
    counts.rails += 1;

    let rail_id = rail_row_id(pool, &rail.code)
        .await?
        .ok_or_else(|| SeedError::Data(format!("rail {} disappeared during seeding", rail.code)))?;

    for field in &rail.fields {
        sqlx::query(
            r#"INSERT INTO rail_fields
                 (id, updated_at, rail_id, key, type, checksum, label_ar, label_en,
                  placeholder_ar, placeholder_en, regex, min_length, max_length, min_val,
                  max_val, options_json, required, order_index, sensitivity)
               VALUES ($1, now(), $2, $3, $4::"RailFieldType", $5::"ChecksumType", $6, $7,
                       $8, $9, $10, $11, $12, $13, $14, $15::jsonb, $16, $17,
                       $18::"RailFieldSensitivity")
               ON CONFLICT (rail_id, key) DO UPDATE SET
                 type = EXCLUDED.type,
                 checksum = EXCLUDED.checksum,
                 label_ar = EXCLUDED.label_ar,
                 label_en = EXCLUDED.label_en,
                 placeholder_ar = EXCLUDED.placeholder_ar,
                 placeholder_en = EXCLUDED.placeholder_en,
                 regex = EXCLUDED.regex,
                 min_length = EXCLUDED.min_length,
                 max_length = EXCLUDED.max_length,
                 min_val = EXCLUDED.min_val,
                 max_val = EXCLUDED.max_val,
                 options_json = EXCLUDED.options_json,
                 required = EXCLUDED.required,
                 order_index = EXCLUDED.order_index,
                 sensitivity = EXCLUDED.sensitivity,
                 updated_at = now()"#,
        )
        .bind(Uuid::now_v7())
        .bind(rail_id)
        .bind(&field.key)
        .bind(field.kind)
        .bind(field.checksum.unwrap_or(enums::ChecksumType::None))
        .bind(&field.label_ar)
        .bind(&field.label_en)
        .bind(&field.placeholder_ar)
        .bind(&field.placeholder_en)
        .bind(&field.regex)
        .bind(field.min_length)
        .bind(field.max_length)
        .bind(field.min_val)
        .bind(field.max_val)
        .bind(
            field
                .options_json
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(|error| SeedError::Data(format!("rail field options: {error}")))?,
        )
        .bind(field.required)
        .bind(field.order_index)
        .bind(field.sensitivity)
        .execute(pool)
        .await?;
        counts.rail_fields += 1;
    }

    Ok(())
}

async fn seed_routes(
    pool: &PgPool,
    rail: &BlueprintRail,
    provider_source: &str,
    provider_environment: &str,
    counts: &mut BlueprintCounts,
) -> Result<(), SeedError> {
    let rail_id = rail_row_id(pool, &rail.code)
        .await?
        .ok_or_else(|| SeedError::Data(format!("rail {} disappeared during seeding", rail.code)))?;

    for route in &rail.routes {
        let gateway_id: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM gateways WHERE code = $1")
                .bind(&route.gateway_code)
                .fetch_optional(pool)
                .await?;
        let gateway_id = gateway_id.ok_or_else(|| {
            SeedError::Data(format!(
                "route gateway {} does not exist",
                route.gateway_code
            ))
        })?;
        let cost_model = serde_json::to_string(&route.cost_model)
            .map_err(|error| SeedError::Data(format!("route cost model: {error}")))?;
        let mismatch = serde_json::to_string(&route.mismatch_policy)
            .map_err(|error| SeedError::Data(format!("route mismatch policy: {error}")))?;
        let scope = serde_json::to_string(&normalize_route_scope(&route.scope))
            .map_err(|error| SeedError::Data(format!("route scope: {error}")))?;

        let route_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO rail_routes
                 (id, updated_at, rail_id, gateway_id, credential_policy, priority,
                  routing_strategy, weight, cost_model, mismatch_policy, min_amount, max_amount,
                  daily_cap_amount, status, health_state, maintenance_windows, scope,
                  provider_source, provider_environment)
               VALUES ($1, now(), $2, $3, $4::"CredentialPolicy", $5,
                       $6::"RoutingStrategy", $7, $8::jsonb, $9::jsonb, $10, $11, $12,
                       $13::"RouteStatus", $14::"HealthState", '[]'::jsonb, $15::jsonb,
                       $16::"ProviderSource", $17::"ProviderEnvironment")
               ON CONFLICT (rail_id, gateway_id, credential_policy) DO UPDATE SET
                 priority = EXCLUDED.priority,
                 routing_strategy = EXCLUDED.routing_strategy,
                 weight = EXCLUDED.weight,
                 cost_model = EXCLUDED.cost_model,
                 mismatch_policy = EXCLUDED.mismatch_policy,
                 min_amount = EXCLUDED.min_amount,
                 max_amount = EXCLUDED.max_amount,
                 daily_cap_amount = EXCLUDED.daily_cap_amount,
                 scope = EXCLUDED.scope,
                 updated_at = now()
               RETURNING id"#,
        )
        .bind(Uuid::now_v7())
        .bind(rail_id)
        .bind(gateway_id)
        .bind(route.credential_policy)
        .bind(route.priority)
        .bind(
            route
                .routing_strategy
                .unwrap_or(enums::RoutingStrategy::EffectiveCost),
        )
        .bind(route.weight.unwrap_or(100))
        .bind(cost_model)
        .bind(mismatch)
        .bind(route.min_amount)
        .bind(route.max_amount)
        .bind(route.daily_cap_amount)
        .bind(route.status)
        .bind(route.health_state)
        .bind(scope)
        .bind(provider_source)
        .bind(provider_environment)
        .fetch_one(pool)
        .await?;
        counts.routes += 1;

        if let Some(policy) = &route.poll_policy {
            let backoff = serde_json::to_string(&policy.backoff_seconds)
                .map_err(|error| SeedError::Data(format!("poll backoff: {error}")))?;
            let stop = serde_json::to_string(&policy.stop_on_states)
                .map_err(|error| SeedError::Data(format!("poll stop states: {error}")))?;
            sqlx::query(
                r#"INSERT INTO poll_policies
                     (id, updated_at, route_id, first_after_seconds, backoff_seconds,
                      max_duration_seconds, stop_on_states)
                   VALUES ($1, now(), $2, $3, $4::jsonb, $5, $6::jsonb)
                   ON CONFLICT (route_id) DO UPDATE SET
                     first_after_seconds = EXCLUDED.first_after_seconds,
                     backoff_seconds = EXCLUDED.backoff_seconds,
                     max_duration_seconds = EXCLUDED.max_duration_seconds,
                     stop_on_states = EXCLUDED.stop_on_states,
                     updated_at = now()"#,
            )
            .bind(Uuid::now_v7())
            .bind(route_id)
            .bind(policy.first_after_seconds)
            .bind(backoff)
            .bind(policy.max_duration_seconds)
            .bind(stop)
            .execute(pool)
            .await?;
        }

        if let Some(widget) = &route.widget {
            sqlx::query(
                r#"INSERT INTO widget_definitions
                     (id, updated_at, route_id, kind, sdk_driver, script_urls, script_sri_hashes,
                      config_template, callbacks_map, allowed_origins, iframe_sandbox_attrs,
                      csp_additions)
                   VALUES ($1, now(), $2, $3::"WidgetKind", $4, $5::jsonb, $6::jsonb, $7::jsonb,
                           $8::jsonb, $9::jsonb, $10::jsonb, $11)
                   ON CONFLICT (route_id) DO UPDATE SET
                     kind = EXCLUDED.kind,
                     sdk_driver = EXCLUDED.sdk_driver,
                     script_urls = EXCLUDED.script_urls,
                     script_sri_hashes = EXCLUDED.script_sri_hashes,
                     config_template = EXCLUDED.config_template,
                     callbacks_map = EXCLUDED.callbacks_map,
                     allowed_origins = EXCLUDED.allowed_origins,
                     iframe_sandbox_attrs = EXCLUDED.iframe_sandbox_attrs,
                     csp_additions = EXCLUDED.csp_additions,
                     updated_at = now()"#,
            )
            .bind(Uuid::now_v7())
            .bind(route_id)
            .bind(widget.kind)
            .bind(&widget.sdk_driver)
            .bind(json_text(&widget.script_urls)?)
            .bind(json_text(&widget.script_sri_hashes)?)
            .bind(json_text(&widget.config_template)?)
            .bind(json_text(&widget.callbacks_map)?)
            .bind(json_text(&widget.allowed_origins)?)
            .bind(json_text(&widget.iframe_sandbox_attrs)?)
            .bind(&widget.csp_additions)
            .execute(pool)
            .await?;
        }

        if let Some(redirect) = &route.redirect {
            sqlx::query(
                r#"INSERT INTO redirect_definitions
                     (id, updated_at, route_id, method, url_source_output, form_fields_output,
                      target, return_method_expected, return_params_map)
                   VALUES ($1, now(), $2, $3::"RedirectMethod", $4, $5,
                           $6::"RedirectTarget", $7::"ReturnMethod", $8::jsonb)
                   ON CONFLICT (route_id) DO UPDATE SET
                     method = EXCLUDED.method,
                     url_source_output = EXCLUDED.url_source_output,
                     form_fields_output = EXCLUDED.form_fields_output,
                     target = EXCLUDED.target,
                     return_method_expected = EXCLUDED.return_method_expected,
                     return_params_map = EXCLUDED.return_params_map,
                     updated_at = now()"#,
            )
            .bind(Uuid::now_v7())
            .bind(route_id)
            .bind(redirect.method)
            .bind(&redirect.url_source_output)
            .bind(&redirect.form_fields_output)
            .bind(redirect.target)
            .bind(redirect.return_method_expected)
            .bind(json_text(&redirect.return_params_map)?)
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

fn json_text(value: &Value) -> Result<String, SeedError> {
    serde_json::to_string(value).map_err(|error| SeedError::Data(format!("json value: {error}")))
}

async fn seed_gateway_version(
    pool: &PgPool,
    blueprint: &BlueprintCatalogEntry,
    gateway: &BlueprintGateway,
    actor: Uuid,
    plane: &str,
    counts: &mut BlueprintCounts,
) -> Result<Uuid, SeedError> {
    let gateway_id: Option<Uuid> = sqlx::query_scalar("SELECT id FROM gateways WHERE code = $1")
        .bind(&gateway.code)
        .fetch_optional(pool)
        .await?;
    let gateway_id = gateway_id.ok_or_else(|| {
        SeedError::Data(format!(
            "gateway {} disappeared during seeding",
            gateway.code
        ))
    })?;
    let auth = gateway.typed_auth()?;
    let settings = gateway.typed_settings()?;
    let hash = content_hash(&blueprint.key, &gateway.code);
    let snapshot = snapshot_for(blueprint, gateway)?;
    let change_note = format!("Seeded production blueprint '{}'.", blueprint.key);

    let version_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO gateway_versions
             (id, updated_at, gateway_id, version_number, snapshot_ciphertext, content_hash,
              state, created_by, change_note)
           VALUES ($1, now(), $2, $3, $4, $5, 'LIVE'::"GatewayVersionState", $6, $7)
           ON CONFLICT (content_hash) DO UPDATE SET
             gateway_id = EXCLUDED.gateway_id,
             version_number = EXCLUDED.version_number,
             snapshot_ciphertext = EXCLUDED.snapshot_ciphertext,
             state = EXCLUDED.state,
             created_by = EXCLUDED.created_by,
             change_note = EXCLUDED.change_note,
             updated_at = now()
           RETURNING id"#,
    )
    .bind(Uuid::now_v7())
    .bind(gateway_id)
    .bind(GATEWAY_VERSION_NUMBER)
    .bind(&snapshot)
    .bind(&hash)
    .bind(actor)
    .bind(&change_note)
    .fetch_one(pool)
    .await?;
    counts.versions += 1;

    for environment in &gateway.environments {
        if !environment.env.as_str().eq_ignore_ascii_case(plane) {
            continue;
        }
        sqlx::query(
            r#"INSERT INTO gateway_environments
                 (id, updated_at, gateway_version_id, env, base_urls, allowed_hosts,
                  inbound_ip_allowlist, outbound_egress_ips, enabled)
               VALUES ($1, now(), $2, $3::"GatewayEnvironmentType", $4::jsonb, $5::jsonb,
                       $6::jsonb, '[]'::jsonb, true)
               ON CONFLICT (gateway_version_id, env) DO UPDATE SET
                 base_urls = EXCLUDED.base_urls,
                 allowed_hosts = EXCLUDED.allowed_hosts,
                 inbound_ip_allowlist = EXCLUDED.inbound_ip_allowlist,
                 outbound_egress_ips = '[]'::jsonb,
                 enabled = true,
                 updated_at = now()"#,
        )
        .bind(Uuid::now_v7())
        .bind(version_id)
        .bind(environment.env)
        .bind(json_text(&environment.base_urls)?)
        .bind(json_text(
            &serde_json::to_value(&environment.allowed_hosts)
                .map_err(|error| SeedError::Data(format!("allowed hosts: {error}")))?,
        )?)
        .bind(json_text(
            &serde_json::to_value(&environment.inbound_ip_allowlist)
                .map_err(|error| SeedError::Data(format!("inbound allowlist: {error}")))?,
        )?)
        .execute(pool)
        .await?;

        let refresh = refresh_config_for(&auth, environment);
        match refresh {
            Some(config) => {
                sqlx::query(
                    r#"INSERT INTO gateway_auth
                         (id, updated_at, gateway_version_id, env, method, auth_apply,
                          refresh_config_json)
                       VALUES ($1, now(), $2, $3, $4::"AuthMethod", $5::"AuthApply", $6::jsonb)
                       ON CONFLICT (gateway_version_id, env) DO UPDATE SET
                         method = EXCLUDED.method,
                         auth_apply = EXCLUDED.auth_apply,
                         refresh_config_json = EXCLUDED.refresh_config_json,
                         updated_at = now()"#,
                )
                .bind(Uuid::now_v7())
                .bind(version_id)
                .bind(environment.env.as_str())
                .bind(auth.method)
                .bind(auth.auth_apply)
                .bind(json_text(&config)?)
                .execute(pool)
                .await?;
            }
            None => {
                // Prisma leaves an undefined `refreshConfigJson` unchanged on update and writes
                // NULL on create.
                sqlx::query(
                    r#"INSERT INTO gateway_auth
                         (id, updated_at, gateway_version_id, env, method, auth_apply,
                          refresh_config_json)
                       VALUES ($1, now(), $2, $3, $4::"AuthMethod", $5::"AuthApply", NULL)
                       ON CONFLICT (gateway_version_id, env) DO UPDATE SET
                         method = EXCLUDED.method,
                         auth_apply = EXCLUDED.auth_apply,
                         updated_at = now()"#,
                )
                .bind(Uuid::now_v7())
                .bind(version_id)
                .bind(environment.env.as_str())
                .bind(auth.method)
                .bind(auth.auth_apply)
                .execute(pool)
                .await?;
            }
        }
    }

    sqlx::query(
        r#"INSERT INTO gateway_settings
             (id, updated_at, gateway_version_id, amount_scale, amount_precision, amount_rounding,
              amount_format, reference_format, session_ttl_seconds, otp_ttl_seconds,
              otp_resend_cooldown_seconds, max_otp_attempts, supports_status_check,
              status_check_min_age_seconds, supports_idempotency_key, supports_cancel, timeout_ms,
              max_response_bytes, gateway_timezone)
           VALUES ($1, now(), $2, $3, $4, $5, $6, $7::jsonb, $8, $9, $10, $11, $12, $13, $14,
                   $15, $16, $17, $18)
           ON CONFLICT (gateway_version_id) DO UPDATE SET
             amount_scale = EXCLUDED.amount_scale,
             amount_precision = EXCLUDED.amount_precision,
             amount_rounding = EXCLUDED.amount_rounding,
             amount_format = EXCLUDED.amount_format,
             reference_format = EXCLUDED.reference_format,
             session_ttl_seconds = EXCLUDED.session_ttl_seconds,
             otp_ttl_seconds = EXCLUDED.otp_ttl_seconds,
             otp_resend_cooldown_seconds = EXCLUDED.otp_resend_cooldown_seconds,
             max_otp_attempts = EXCLUDED.max_otp_attempts,
             supports_status_check = EXCLUDED.supports_status_check,
             status_check_min_age_seconds = EXCLUDED.status_check_min_age_seconds,
             supports_idempotency_key = EXCLUDED.supports_idempotency_key,
             supports_cancel = EXCLUDED.supports_cancel,
             timeout_ms = EXCLUDED.timeout_ms,
             max_response_bytes = EXCLUDED.max_response_bytes,
             gateway_timezone = EXCLUDED.gateway_timezone,
             updated_at = now()"#,
    )
    .bind(Uuid::now_v7())
    .bind(version_id)
    .bind(settings.amount_scale)
    .bind(settings.amount_precision)
    .bind(&settings.amount_rounding)
    .bind(&settings.amount_format)
    .bind(json_text(&settings.reference_format)?)
    .bind(settings.session_ttl_seconds)
    .bind(settings.otp_ttl_seconds)
    .bind(settings.otp_resend_cooldown_seconds)
    .bind(settings.max_otp_attempts)
    .bind(settings.supports_status_check)
    .bind(settings.status_check_min_age_seconds)
    .bind(settings.supports_idempotency_key)
    .bind(settings.supports_cancel)
    .bind(settings.timeout_ms)
    .bind(settings.max_response_bytes)
    .bind(&settings.gateway_timezone)
    .execute(pool)
    .await?;

    for profile in &gateway.crypto_profiles {
        sqlx::query(
            r#"INSERT INTO crypto_profiles
                 (id, updated_at, gateway_version_id, name, purpose, algorithm, secret_key_ref,
                  secret_key_encoding, canonicalization_mode, template_string, included_fields,
                  excluded_fields, output_encoding)
               VALUES ($1, now(), $2, $3, $4::"CryptoPurpose", $5::"CryptoAlgorithm", $6,
                       $7::"SecretKeyEncoding", $8::"CanonicalizationMode", $9, $10::jsonb,
                       $11::jsonb, $12::"OutputEncoding")
               ON CONFLICT (gateway_version_id, name) DO UPDATE SET
                 purpose = EXCLUDED.purpose,
                 algorithm = EXCLUDED.algorithm,
                 secret_key_ref = EXCLUDED.secret_key_ref,
                 secret_key_encoding = EXCLUDED.secret_key_encoding,
                 canonicalization_mode = EXCLUDED.canonicalization_mode,
                 template_string = EXCLUDED.template_string,
                 included_fields = EXCLUDED.included_fields,
                 excluded_fields = EXCLUDED.excluded_fields,
                 output_encoding = EXCLUDED.output_encoding,
                 updated_at = now()"#,
        )
        .bind(Uuid::now_v7())
        .bind(version_id)
        .bind(&profile.name)
        .bind(profile.purpose)
        .bind(profile.algorithm)
        .bind(&profile.secret_key_ref)
        .bind(profile.secret_key_encoding)
        .bind(profile.canonicalization_mode)
        .bind(&profile.template_string)
        .bind(json_text(
            &serde_json::to_value(&profile.included_fields)
                .map_err(|error| SeedError::Data(format!("included fields: {error}")))?,
        )?)
        .bind(json_text(
            &serde_json::to_value(&profile.excluded_fields)
                .map_err(|error| SeedError::Data(format!("excluded fields: {error}")))?,
        )?)
        .bind(profile.output_encoding)
        .execute(pool)
        .await?;
    }

    // Flows have no natural unique key, so the version is rebuilt as a whole. The children are
    // deleted explicitly: a real schema cascades, but the seed gate clones tables with
    // `LIKE ... INCLUDING ALL` (which does not copy foreign keys), and an upgrade path may add the
    // same rows without a cascade. Deleting in child order is safe in both shapes.
    sqlx::query(
        "DELETE FROM step_outputs WHERE step_id IN ( \
           SELECT id FROM flow_steps WHERE flow_id IN ( \
             SELECT id FROM flows WHERE gateway_version_id = $1))",
    )
    .bind(version_id)
    .execute(pool)
    .await?;
    sqlx::query(
        "DELETE FROM step_parameters WHERE step_id IN ( \
           SELECT id FROM flow_steps WHERE flow_id IN ( \
             SELECT id FROM flows WHERE gateway_version_id = $1))",
    )
    .bind(version_id)
    .execute(pool)
    .await?;
    sqlx::query(
        "DELETE FROM flow_steps WHERE flow_id IN ( \
           SELECT id FROM flows WHERE gateway_version_id = $1)",
    )
    .bind(version_id)
    .execute(pool)
    .await?;
    sqlx::query("DELETE FROM flows WHERE gateway_version_id = $1")
        .bind(version_id)
        .execute(pool)
        .await?;
    for flow in &gateway.flows {
        let rail_id = match &flow.rail_code {
            Some(code) => rail_row_id(pool, code).await?,
            None => None,
        };
        let flow_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO flows
                 (id, updated_at, gateway_version_id, rail_id, sub_mode, phase)
               VALUES ($1, now(), $2, $3, $4, $5::"FlowPhase") RETURNING id"#,
        )
        .bind(Uuid::now_v7())
        .bind(version_id)
        .bind(rail_id)
        .bind(&flow.sub_mode)
        .bind(flow.phase)
        .fetch_one(pool)
        .await?;
        counts.flows += 1;

        for (index, step) in flow.steps.iter().enumerate() {
            let step_id: Uuid = sqlx::query_scalar(
                r#"INSERT INTO flow_steps
                     (id, updated_at, flow_id, order_index, type, method, url_template,
                      content_type, timeout_ms, success_check, side_effect, retry_policy,
                      idempotency_config, point_of_no_return)
                   VALUES ($1, now(), $2, $3, $4::"FlowStepType", $5, $6,
                           $7::"ContentType", $8, $9::jsonb, $10::"SideEffect",
                           $11::"RetryPolicy", $12::jsonb, $13)
                   RETURNING id"#,
            )
            .bind(Uuid::now_v7())
            .bind(flow_id)
            .bind(index as i32)
            .bind(step.kind)
            .bind(&step.method)
            .bind(&step.url_template)
            .bind(content_type_for(step.content_type.as_deref()))
            .bind(step.timeout_ms)
            .bind(step.success_check.as_ref().map(json_text).transpose()?)
            .bind(step.side_effect)
            .bind(step.retry_policy)
            .bind(json_text(&step.idempotency_config)?)
            .bind(step.point_of_no_return)
            .fetch_one(pool)
            .await?;
            counts.flow_steps += 1;

            for parameter in &step.parameters {
                let transforms = parameter.transforms.clone().unwrap_or_else(empty_array);
                sqlx::query(
                    r#"INSERT INTO step_parameters
                         (id, updated_at, step_id, place, key, source, selector, constant_value,
                          transforms)
                       VALUES ($1, now(), $2, $3::"StepParameterPlace", $4,
                               $5::"StepParameterSource", $6, $7, $8::jsonb)"#,
                )
                .bind(Uuid::now_v7())
                .bind(step_id)
                .bind(parameter.place)
                .bind(&parameter.key)
                .bind(parameter.source)
                .bind(&parameter.selector)
                .bind(&parameter.constant_value)
                .bind(json_text(&transforms)?)
                .execute(pool)
                .await?;
            }

            for output in &step.outputs {
                let transforms = output.transforms.clone().unwrap_or_else(empty_array);
                sqlx::query(
                    r#"INSERT INTO step_outputs
                         (id, updated_at, step_id, name, selector, transforms, store_as, required)
                       VALUES ($1, now(), $2, $3, $4, $5::jsonb, $6::"StepOutputStoreAs", $7)"#,
                )
                .bind(Uuid::now_v7())
                .bind(step_id)
                .bind(&output.name)
                .bind(&output.selector)
                .bind(json_text(&transforms)?)
                .bind(output.store_as)
                .bind(output.required.unwrap_or(false))
                .execute(pool)
                .await?;
            }
        }
    }

    sqlx::query("DELETE FROM status_rules WHERE gateway_version_id = $1")
        .bind(version_id)
        .execute(pool)
        .await?;
    for (index, rule) in gateway.status_rules.iter().enumerate() {
        sqlx::query(
            r#"INSERT INTO status_rules
                 (id, updated_at, gateway_version_id, phase, order_index, selector, op,
                  value_json, canonical_status, canonical_substatus, canonical_error)
               VALUES ($1, now(), $2, $3, $4, $5, $6::"StatusRuleOp", $7::jsonb,
                       $8::"CanonicalStatus", $9, $10)"#,
        )
        .bind(Uuid::now_v7())
        .bind(version_id)
        .bind(&rule.phase)
        .bind(index as i32)
        .bind(&rule.selector)
        .bind(rule.op)
        .bind(json_text(&rule.value.clone().unwrap_or(Value::Null))?)
        .bind(rule.canonical_status)
        .bind(&rule.canonical_substatus)
        .bind(&rule.canonical_error)
        .execute(pool)
        .await?;
        counts.status_rules += 1;
    }

    Ok(version_id)
}

async fn seed_channels(
    pool: &PgPool,
    gateway: &BlueprintGateway,
    version_id: Uuid,
    plane: &str,
) -> Result<(), SeedError> {
    for channel in &gateway.channels {
        let route_id: Option<Uuid> = match rail_row_id(pool, &channel.rail_code).await? {
            Some(rail_id) => {
                sqlx::query_scalar(
                    "SELECT id FROM rail_routes WHERE rail_id = $1 \
                     AND gateway_id = (SELECT id FROM gateways WHERE code = $2) LIMIT 1",
                )
                .bind(rail_id)
                .bind(&gateway.code)
                .fetch_optional(pool)
                .await?
            }
            None => None,
        };
        let crypto_profile_id: Option<Uuid> =
            match &channel.crypto_profile_name {
                Some(name) => sqlx::query_scalar(
                    "SELECT id FROM crypto_profiles WHERE gateway_version_id = $1 AND name = $2 \
                     LIMIT 1",
                )
                .bind(version_id)
                .bind(name)
                .fetch_optional(pool)
                .await?,
                None => None,
            };
        let ip_allowlist = json_text(
            &serde_json::to_value(&channel.ip_allowlist)
                .map_err(|error| SeedError::Data(format!("channel allowlist: {error}")))?,
        )?;
        sqlx::query(
            r#"INSERT INTO confirmation_channels
                 (id, updated_at, gateway_version_id, route_id, type, path_token,
                  crypto_profile_id, verify_method, signature_header, timestamp_selector,
                  timestamp_tolerance_sec, ip_allowlist, body_format, correlation_selector,
                  dedupe_key_selector, event_map, must_inquire, ack_status, ack_body_template,
                  execution_plane)
               VALUES ($1, now(), $2, $3, $4::"ConfirmationChannelType", $5, $6,
                       $7::"VerifyMethod", $8, $9, $10, $11::jsonb, $12::"BodyFormat", $13,
                       $14, $15::jsonb, $16, $17, $18, $19::"GatewayEnvironmentType")
               ON CONFLICT (path_token) DO UPDATE SET
                 gateway_version_id = EXCLUDED.gateway_version_id,
                 route_id = EXCLUDED.route_id,
                 type = EXCLUDED.type,
                 crypto_profile_id = EXCLUDED.crypto_profile_id,
                 verify_method = EXCLUDED.verify_method,
                 signature_header = EXCLUDED.signature_header,
                 timestamp_selector = EXCLUDED.timestamp_selector,
                 timestamp_tolerance_sec = EXCLUDED.timestamp_tolerance_sec,
                 ip_allowlist = EXCLUDED.ip_allowlist,
                 body_format = EXCLUDED.body_format,
                 correlation_selector = EXCLUDED.correlation_selector,
                 dedupe_key_selector = EXCLUDED.dedupe_key_selector,
                 event_map = EXCLUDED.event_map,
                 must_inquire = EXCLUDED.must_inquire,
                 ack_status = EXCLUDED.ack_status,
                 ack_body_template = EXCLUDED.ack_body_template,
                 updated_at = now()"#,
        )
        .bind(Uuid::now_v7())
        .bind(version_id)
        .bind(route_id)
        .bind(channel.kind)
        .bind(&channel.path_token)
        .bind(crypto_profile_id)
        .bind(channel.verify_method)
        .bind(&channel.signature_header)
        .bind(&channel.timestamp_selector)
        .bind(channel.timestamp_tolerance_sec)
        .bind(ip_allowlist)
        .bind(channel.body_format)
        .bind(&channel.correlation_selector)
        .bind(&channel.dedupe_key_selector)
        .bind(json_text(&channel.event_map)?)
        .bind(channel.must_inquire)
        .bind(channel.ack_status)
        .bind(&channel.ack_body_template)
        .bind(plane)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Seeds one `PLATFORM`-owned `VERIFIED` credential set per live gateway and environment.
///
/// Returns the number of **created** sets (an existing set is refreshed and not counted), which is
/// what the TypeScript seeder prints.
///
/// # Errors
/// Returns a [`SeedError`] on a database error.
pub async fn seed_platform_credential_sets(pool: &PgPool) -> Result<u64, SeedError> {
    let plane: String = sqlx::query_scalar("SELECT plane FROM system_execution_plane WHERE id = 1")
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| SeedError::Config("system_execution_plane row is missing".to_owned()))?;
    let rows = sqlx::query(
        "SELECT v.id AS version_id, v.gateway_id, e.env::text AS env \
         FROM gateway_versions v \
         JOIN gateway_environments e ON e.gateway_version_id = v.id \
         WHERE v.state = 'LIVE' AND e.env::text = $1",
    )
    .bind(&plane)
    .fetch_all(pool)
    .await?;
    let mut seeded = 0_u64;
    for row in rows {
        let gateway_id: Uuid = row.try_get("gateway_id")?;
        let env: String = row.try_get("env")?;
        let existing: Option<(Uuid, Option<chrono::NaiveDateTime>)> = sqlx::query_as(
            "SELECT id, last_verified_at FROM credential_sets \
             WHERE gateway_id = $1 AND env = $2::\"GatewayEnvironmentType\" \
               AND external_merchant_id = $3 LIMIT 1",
        )
        .bind(gateway_id)
        .bind(&env)
        .bind(PLATFORM_EXTERNAL_MERCHANT_ID)
        .fetch_optional(pool)
        .await?;
        if let Some((id, last_verified_at)) = existing {
            sqlx::query(
                r#"UPDATE credential_sets SET
                     owner_type = 'PLATFORM'::"CredentialOwnerType",
                     owner_merchant_id = NULL,
                     settlement_target = 'PLATFORM_CLEARING'::"SettlementTarget",
                     status = 'VERIFIED'::"CredentialStatus",
                     last_verified_at = $2,
                     updated_at = now()
                   WHERE id = $1"#,
            )
            .bind(id)
            .bind(last_verified_at.unwrap_or_else(|| chrono::Utc::now().naive_utc()))
            .execute(pool)
            .await?;
            continue;
        }
        sqlx::query(
            r#"INSERT INTO credential_sets
                 (id, updated_at, gateway_id, env, owner_type, owner_merchant_id,
                  external_merchant_id, settlement_target, entries_ciphertext, status,
                  last_verified_at)
               VALUES ($1, now(), $2, $3::"GatewayEnvironmentType", 'PLATFORM'::"CredentialOwnerType",
                       NULL, $4, 'PLATFORM_CLEARING'::"SettlementTarget", '[]'::jsonb,
                       'VERIFIED'::"CredentialStatus", $5)"#,
        )
        .bind(Uuid::now_v7())
        .bind(gateway_id)
        .bind(&env)
        .bind(PLATFORM_EXTERNAL_MERCHANT_ID)
        .bind(chrono::Utc::now().naive_utc())
        .execute(pool)
        .await?;
        seeded += 1;
    }
    Ok(seeded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_matches_the_typescript_snapshot_hashes_and_texts() {
        let catalog = catalogue().expect("catalogue");
        let expected = snapshots().expect("snapshots");
        verify_snapshots(&catalog, &expected).expect("snapshots must match");
    }

    #[test]
    fn the_seven_blueprints_and_their_invariants_are_present() {
        let catalog = catalogue().expect("catalogue");
        let keys: Vec<&str> = catalog
            .catalogue
            .iter()
            .map(|blueprint| blueprint.key.as_str())
            .collect();
        assert_eq!(
            keys,
            [
                "edfali-sadad-otp",
                "moamalat-lightbox",
                "cbl-lypay",
                "mypay-tlync-redirect",
                "hybrid-wallet-rails",
                "mpgs-evo-pay",
                "neompay-internal",
            ]
        );
        for blueprint in &catalog.catalogue {
            assert!(!blueprint.gateways.is_empty(), "{}", blueprint.key);
            assert!(!blueprint.rails.is_empty(), "{}", blueprint.key);
            for gateway in &blueprint.gateways {
                assert!(!gateway.flows.is_empty(), "{}", gateway.code);
                assert!(
                    !gateway.channels.is_empty(),
                    "{} must have a confirmation channel",
                    gateway.code
                );
                assert!(
                    gateway
                        .typed_settings()
                        .expect("settings")
                        .session_ttl_seconds
                        > 0,
                    "{} session TTL",
                    gateway.code
                );
                for flow in &gateway.flows {
                    assert!(!flow.steps.is_empty(), "{} flow", gateway.code);
                }
            }
        }
    }

    #[test]
    fn snapshot_builder_is_byte_identical_to_typescript() {
        // One gateway is enough at unit level: `verify_snapshots` compares every one of the 13.
        let catalog = catalogue().expect("catalogue");
        let expected = snapshots().expect("snapshots");
        let blueprint = &catalog.catalogue[0];
        let gateway = &blueprint.gateways[0];
        let snapshot = snapshot_for(blueprint, gateway).expect("snapshot");
        assert_eq!(snapshot, expected.0[&blueprint.key][&gateway.code].snapshot);
        assert_eq!(
            content_hash(&blueprint.key, &gateway.code),
            expected.0[&blueprint.key][&gateway.code].content_hash
        );
        assert_eq!(
            content_hash("edfali-sadad-otp", "edfali"),
            pg_crypto::sha256_hex(b"edfali-sadad-otp:edfali:v1")
        );
    }

    #[test]
    fn route_scope_drops_only_empty_arrays() {
        let scope = json!({
            "merchantIds": [],
            "applicationIds": ["a"],
            "riskTiers": [],
            "channels": ["WEB"],
            "note": "",
        });
        assert_eq!(
            normalize_route_scope(&scope),
            json!({ "applicationIds": ["a"], "channels": ["WEB"], "note": "" })
        );
    }

    #[test]
    fn refresh_config_adds_the_token_triple() {
        let auth = BlueprintAuth {
            method: enums::AuthMethod::TokenEndpoint,
            auth_apply: enums::AuthApply::Header,
            refresh_config_json: Some(json!({ "extra": true })),
            token_endpoint_path: Some("/oauth/token".to_owned()),
            access_token_selector: None,
            expires_in_selector: Some("expires".to_owned()),
        };
        let environment = BlueprintEnvironment {
            env: enums::GatewayEnvironmentType::Sandbox,
            base_urls: json!({ "api": "https://sandbox.example" }),
            allowed_hosts: Vec::new(),
            inbound_ip_allowlist: Vec::new(),
        };
        assert_eq!(
            refresh_config_for(&auth, &environment),
            Some(json!({
                "extra": true,
                "token_endpoint": "https://sandbox.example/oauth/token",
                "access_token_selector": "access_token",
                "expires_in_selector": "expires",
            }))
        );
    }

    #[test]
    fn content_types_map_exactly() {
        assert_eq!(
            content_type_for(Some("application/json")),
            Some(enums::ContentType::ApplicationJson)
        );
        assert_eq!(
            content_type_for(Some("application/x-www-form-urlencoded")),
            Some(enums::ContentType::ApplicationFormUrlencoded)
        );
        assert_eq!(
            content_type_for(Some("multipart/form-data")),
            Some(enums::ContentType::MultipartFormData)
        );
        assert_eq!(
            content_type_for(Some("application/xml")),
            Some(enums::ContentType::ApplicationXml)
        );
        assert_eq!(
            content_type_for(Some("text/xml")),
            Some(enums::ContentType::TextXml)
        );
        assert_eq!(
            content_type_for(Some("text/plain")),
            Some(enums::ContentType::TextPlain)
        );
        assert_eq!(content_type_for(None), None);
    }

    #[test]
    fn rail_capabilities_are_the_design_flags() {
        let catalog = catalogue().expect("catalogue");
        assert_eq!(
            catalog.rail_capabilities,
            json!({
                "refund": true,
                "partial_refund": true,
                "void": true,
                "capture": true,
                "recurring": false,
            })
        );
    }
}
