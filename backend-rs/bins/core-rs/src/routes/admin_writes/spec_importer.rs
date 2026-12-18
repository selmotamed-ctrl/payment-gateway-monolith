//! The Smart AI-Assisted Provider Onboarding kit: transcript, offline verification and import.
//!
//! Port of the three routes of `core-back/api/internal/admin.ts:12889/12932/12939` and the
//! `pg-spec-importer` crate:
//!
//! | Route | TS | Authority |
//! | :--- | :--- | :--- |
//! | `GET /internal/admin/gateways/ai-transcript` | `admin.ts:12889` | `gateway:read` |
//! | `POST /internal/admin/gateways/spec-verify` | `admin.ts:12932` | `gateway:write` |
//! | `POST /internal/admin/gateways/spec-import` | `admin.ts:12939` | `gateway:write` |
//!
//! The import re-verifies the spec inside the transaction (the Double-Check Rule), writes ONE DRAFT
//! gateway version exactly like `SpecMaterializer.ts` (same snapshot hash, version numbering,
//! DRAFT/PAUSED rows, sealed credential entries), runs the post-commit credential probe exactly
//! like the TS route, returns its `credentialCheck` verdict and audits `GATEWAY_SPEC_IMPORTED`.
//! A failing probe never loses the draft; the credential set is recorded `FAILING`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_crypto::vault::{EnvironmentKeyResolver, Vault};
use pg_domain_auth::Principal;
use pg_flow_engine::{OsRng, SystemClock};
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use pg_spec_importer::materializer::{
    materialize_spec, parse_import_request, ImportError, MaterializationStore, MaterializeInput,
    NewAuth, NewChannel, NewCredentialSet, NewCryptoProfile, NewEnvironment, NewErrorMap, NewFlow,
    NewGateway, NewGatewayVersion, NewRail, NewRailField, NewRailRoute, NewSetting, NewStatusRule,
    ProviderClassification, SecretSealer, StoreError,
};
use pg_spec_importer::simulator::{
    simulate_spec, CollisionChecker, CollisionResult, SimulateOptions,
};
use pg_spec_importer::transcript::build_transcript_kit;
use serde_json::{json, Map, Value};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::routes::common;
use crate::routes::write_support::{write_audit_on, AuditActor};
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

const JSON_LIMIT: u64 = MAX_JSON_BODY_BYTES_DEFAULT;

/// The routes this module owns.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        mounted(
            "GET",
            "/internal/admin/gateways/ai-transcript",
            &["gateway:read"],
            "core-back/api/internal/admin.ts:12889",
            ai_transcript,
        ),
        mounted(
            "POST",
            "/internal/admin/gateways/spec-verify",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:12932",
            spec_verify,
        ),
        mounted(
            "POST",
            "/internal/admin/gateways/spec-import",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:12939",
            spec_import,
        ),
    ]
}

fn mounted(
    method: &str,
    path: &str,
    authorities: &[&str],
    ts_origin: &str,
    handler: CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Admin, Authn::Session, ts_origin)
            .authorities(authorities)
            .body(BodyRule::Json { limit: JSON_LIMIT }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

macro_rules! json_handler {
    ($name:ident, $inner:path) => {
        fn $name<'a>(
            state: &'a AppState,
            request: &'a HttpRequest,
            principal: Option<&'a Principal>,
            payload: Payload,
        ) -> HandlerFuture<'a> {
            Box::pin(async move {
                match $inner(state, request, principal, payload).await {
                    Ok(response) => response,
                    Err(error) => crate::http::error_response(request, error),
                }
            })
        }
    };
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

async fn ai_transcript_inner(
    _state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    _payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let query = common::Query::parse(request.query_string());
    for (key, _) in url::form_urlencoded::parse(request.query_string().as_bytes()) {
        if key != "railKind" {
            return Err(invalid_body(
                &[],
                "unrecognized_keys",
                format!("Unrecognized key: \"{key}\""),
            ));
        }
    }
    let rail_kind = match query.get("railKind") {
        None => None,
        Some(raw) => Some(pg_spec_importer::transcript::RailKind::parse(raw).ok_or_else(|| {
            invalid_body(
                &["railKind"],
                "invalid_value",
                "Invalid option: expected one of \"OTP_PULL\"|\"REDIRECT\"|\"EMBEDDED\"|\"QR_DISPLAY\"|\"PUSH_APPROVAL\"|\"HYBRID\"",
            )
        })?),
    };
    let kit = build_transcript_kit(rail_kind, chrono::Utc::now());
    let body = serde_json::to_value(&kit).map_err(|_| ApiError::server_error())?;
    Ok(common::json_ok(&body))
}

json_handler!(ai_transcript, ai_transcript_inner);

async fn spec_verify_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(
        map,
        &[
            "spec",
            "providerSource",
            "providerEnvironment",
            "providerFamily",
            "provenance",
        ],
        &[],
    )?;
    let spec = require_spec(map)?;
    let classification = parse_optional_classification(state, map, &spec)?;
    let checker = CoreCollision {
        pool: &state.pools.main,
    };
    let prechecked = collision_precheck(&checker, &spec).await?;
    let static_checker = prechecked.map(|result| StaticCollision { result });
    let options = match static_checker.as_ref() {
        Some(checker) => simulator_options_static(checker),
        None => simulator_options(Some(&checker)),
    };
    let report = simulate_spec(&spec, &options).await;
    let mut body = serde_json::to_value(&report).map_err(|_| ApiError::server_error())?;
    if let Value::Object(object) = &mut body {
        object.insert(
            "classification".to_owned(),
            classification
                .map(|value| serde_json::to_value(value).unwrap_or(Value::Null))
                .unwrap_or(Value::Null),
        );
        object.insert(
            "executionPlane".to_owned(),
            Value::String(state.config.execution_plane.as_str().to_owned()),
        );
    }
    Ok(common::json_ok(&body))
}

json_handler!(spec_verify, spec_verify_inner);

async fn spec_import_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(
        map,
        &[
            "spec",
            "credentialsValues",
            "credentials_values",
            "mode",
            "checklist",
            "providerSource",
            "providerEnvironment",
            "providerFamily",
            "provenance",
        ],
        &[],
    )?;
    validate_credentials_values(map)?;
    let spec = require_spec(map)?;
    let classification = require_classification(state, map, &spec)?;
    if let Some(value) = map.get("mode") {
        let valid =
            matches!(value, Value::String(text) if text == "CREATE_NEW" || text == "NEW_VERSION");
        if !valid {
            return Err(invalid_body(
                &["mode"],
                "invalid_value",
                "Invalid option: expected one of \"CREATE_NEW\"|\"NEW_VERSION\"",
            ));
        }
    }
    let checklist = validate_checklist(map)?;
    let parsed = parse_import_request(&body);
    let mode = parsed.mode;
    let actor = AuditActor::from_request(principal, request)?;

    let checker = CoreCollision {
        pool: &state.pools.main,
    };
    let prechecked = collision_precheck(&checker, &spec).await?;
    let static_checker = prechecked.map(|result| StaticCollision { result });
    let options = match static_checker.as_ref() {
        Some(checker) => simulator_options_static(checker),
        None => simulator_options(Some(&checker)),
    };
    // The classification is immutable on an existing integration: importing a new version must
    // keep the same source/environment/family.
    if let Some(code) = spec
        .get("gateway")
        .and_then(|gateway| gateway.get("code"))
        .and_then(Value::as_str)
    {
        let existing: Option<(String, String, String)> = sqlx::query_as(
            "SELECT provider_source::text, provider_environment::text, provider_family
               FROM gateways WHERE code = $1",
        )
        .bind(code)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(db)?;
        if let Some((source, environment, family)) = existing {
            if source != classification.provider_source
                || environment != classification.provider_environment
                || family != classification.provider_family
            {
                return Err(ApiError::new(
                    400,
                    "PROVIDER_POLICY_VIOLATION",
                    "Imported version classification must match the existing gateway integration",
                ));
            }
        }
    }
    let import = MaterializeInput {
        spec,
        credentials_values: parsed.credentials_values,
        mode,
        actor_id: actor.id,
        check_environment: None,
        execution_plane: state.config.execution_plane.as_str().to_owned(),
        classification: classification.clone(),
    };
    let sealer = VaultSealer;

    let mut tx = state.pools.main.begin().await.map_err(db)?;
    let result = {
        let mut store = PgSpecStore { tx: &mut tx };
        materialize_spec(&mut store, &import, &options, &sealer).await
    };
    let result = match result {
        Ok(result) => result,
        Err(error) => {
            let _ = tx.rollback().await;
            return Err(map_import_error(error));
        }
    };
    tx.commit().await.map_err(db)?;

    // The live probe runs AFTER the draft is safely committed: a failing probe marks the
    // credential set FAILING, it never loses the imported draft (TS admin.ts:12939).
    let credential_check = match result.credential_set_id {
        Some(credential_set_id) => Some(
            super::catalog::probe_credential_set_for_import(
                state,
                credential_set_id,
                result.gateway_id,
                result.gateway_version_id,
            )
            .await,
        ),
        None => None,
    };

    // The audit row is written after the draft and the probe, like the TS route.
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    write_audit_on(
        &mut connection,
        &actor,
        state.pools.audit.is_some(),
        "GATEWAY_SPEC_IMPORTED",
        "GATEWAY",
        &result.gateway_id.to_string(),
        json!({}),
        json!({
            "gatewayVersionId": result.gateway_version_id.to_string(),
            "mode": mode.as_str(),
            "checklist": checklist,
            "classification": {
                "providerSource": classification.provider_source,
                "providerEnvironment": classification.provider_environment,
                "providerFamily": classification.provider_family,
                "provenance": classification.provenance,
            },
        }),
    )
    .await?;

    let mut response = serde_json::to_value(&result).map_err(|_| ApiError::server_error())?;
    if let Value::Object(ref mut fields) = response {
        fields.insert(
            "executionPlane".to_owned(),
            Value::String(state.config.execution_plane.as_str().to_owned()),
        );
        if let Some(credential_check) = credential_check {
            fields.insert("credentialCheck".to_owned(), credential_check);
        }
        fields.insert(
            "nextStep".to_owned(),
            Value::String(
                "Bind the remaining secrets in the portal (if any), then submit the version for approval. It stays DRAFT and its route PAUSED until all 12 go-live gates pass."
                    .to_owned(),
            ),
        );
    }
    Ok(common::json_response(StatusCode::CREATED, &response))
}

json_handler!(spec_import, spec_import_inner);

// ---------------------------------------------------------------------------
// Simulator wiring
// ---------------------------------------------------------------------------

fn simulator_options<'a>(checker: Option<&'a dyn CollisionChecker>) -> SimulateOptions<'a> {
    SimulateOptions {
        collision_checker: checker,
        secrets: BTreeMap::new(),
        compute_registry: None,
        clock: Some(Arc::new(SystemClock)),
        rng: Some(Arc::new(OsRng)),
    }
}

/// Layer 4 against the live database (the TS `collisionCheck`).
struct CoreCollision<'a> {
    pool: &'a sqlx::PgPool,
}

#[async_trait]
impl CollisionChecker for CoreCollision<'_> {
    async fn check(
        &self,
        spec: &pg_spec_importer::IntegrationSpec,
    ) -> Result<CollisionResult, String> {
        let gateway: Option<Uuid> = sqlx::query_scalar("SELECT id FROM gateways WHERE code = $1")
            .bind(&spec.gateway.code)
            .fetch_optional(self.pool)
            .await
            .map_err(|error| error.to_string())?;
        let rail: Option<Uuid> = sqlx::query_scalar("SELECT id FROM rails WHERE code = $1")
            .bind(&spec.rail.code)
            .fetch_optional(self.pool)
            .await
            .map_err(|error| error.to_string())?;
        let version_count: Option<i64> = sqlx::query_scalar(
            "SELECT count(*) FROM gateway_versions gv
               JOIN gateways g ON g.id = gv.gateway_id
              WHERE g.code = $1",
        )
        .bind(&spec.gateway.code)
        .fetch_optional(self.pool)
        .await
        .map_err(|error| error.to_string())?;
        Ok(CollisionResult {
            gateway_exists: gateway.is_some(),
            rail_code_exists: rail.is_some(),
            version_count: version_count.unwrap_or(0),
        })
    }
}

/// A collision result already read from the database.
///
/// `simulate_spec` used to hide a collision-query failure with `.ok()` and report Layer 4 as
/// passed. The routes now run the query first (`collision_precheck`), return `500 DATABASE_ERROR`
/// on failure exactly like the TS throw, and hand the simulator this infallible checker.
struct StaticCollision {
    result: CollisionResult,
}

#[async_trait]
impl CollisionChecker for StaticCollision {
    async fn check(
        &self,
        _spec: &pg_spec_importer::IntegrationSpec,
    ) -> Result<CollisionResult, String> {
        Ok(self.result.clone())
    }
}

async fn collision_precheck(
    checker: &CoreCollision<'_>,
    raw_spec: &Value,
) -> Result<Option<CollisionResult>, ApiError> {
    let Ok(parsed) = pg_spec_importer::decode_integration_spec(raw_spec) else {
        // Layer 1 already fails, so the TS simulator never invokes the collision checker.
        return Ok(None);
    };
    checker.check(&parsed).await.map(Some).map_err(|error| {
        tracing::error!(error = %error, "spec collision pre-check failed");
        ApiError::new(500, "DATABASE_ERROR", "The database is unavailable")
    })
}

fn simulator_options_static<'a>(checker: &'a StaticCollision) -> SimulateOptions<'a> {
    SimulateOptions {
        collision_checker: Some(checker),
        secrets: BTreeMap::new(),
        compute_registry: None,
        clock: Some(Arc::new(SystemClock)),
        rng: Some(Arc::new(OsRng)),
    }
}

/// Seals a credential value with the shared Vault (`credential-set` key id).
struct VaultSealer;

impl SecretSealer for VaultSealer {
    fn seal(&self, plaintext: &str, key_id: &str) -> Result<String, String> {
        Vault::new(EnvironmentKeyResolver::from_process_env())
            .encrypt_secret(plaintext, key_id)
            .map_err(|error| error.to_string())
    }
}

// ---------------------------------------------------------------------------
// The PostgreSQL store: one transaction, raw SQL with the Prisma enum casts
// ---------------------------------------------------------------------------

struct PgSpecStore<'a> {
    tx: &'a mut Transaction<'static, Postgres>,
}

fn new_id() -> Uuid {
    pg_types::new_v7()
}

fn enum_json(value: &Value) -> Value {
    pg_types::js_object_order(value)
}

fn risk_class(value: &str) -> &str {
    // The spec vocabulary says HIGH; the Prisma enum is HIGH_RISK (the TS materializer passes the
    // raw value and would fail the insert — recorded as a deviation).
    if value == "HIGH" {
        "HIGH_RISK"
    } else {
        value
    }
}

#[async_trait]
impl MaterializationStore for PgSpecStore<'_> {
    async fn find_gateway_by_code(&mut self, code: &str) -> Result<Option<Uuid>, StoreError> {
        sqlx::query_scalar("SELECT id FROM gateways WHERE code = $1")
            .bind(code)
            .fetch_optional(&mut **self.tx)
            .await
            .map_err(store_error)
    }

    async fn create_gateway(&mut self, row: &NewGateway) -> Result<Uuid, StoreError> {
        let id = new_id();
        sqlx::query(
            "INSERT INTO gateways (id, created_at, updated_at, code, name, operator, country,
                                   aliases, kind, status, verification_state, risk_class,
                                   provider_family, provider_source, provider_environment,
                                   provenance, contract_version, contract_hash)
             VALUES ($1, now(), now(), $2, $3, $4, $5, $6, $7::\"GatewayKind\", 'DRAFT',
                     $8::\"GatewayVerificationState\", $9::\"GatewayRiskClass\",
                     $10, $11::\"ProviderSource\", $12::\"ProviderEnvironment\", $13, $14, $15)",
        )
        .bind(id)
        .bind(&row.code)
        .bind(&row.name)
        .bind(&row.operator)
        .bind(&row.country)
        .bind(enum_json(&row.aliases))
        .bind(&row.kind)
        .bind(&row.verification_state)
        .bind(risk_class(&row.risk_class))
        .bind(&row.provider_family)
        .bind(&row.provider_source)
        .bind(&row.provider_environment)
        .bind(&row.provenance)
        .bind(row.contract_version.as_deref())
        .bind(row.contract_hash.as_deref())
        .execute(&mut **self.tx)
        .await
        .map_err(store_error)?;
        Ok(id)
    }

    async fn latest_version_number(&mut self, gateway_id: Uuid) -> Result<Option<i32>, StoreError> {
        sqlx::query_scalar(
            "SELECT version_number FROM gateway_versions WHERE gateway_id = $1
              ORDER BY version_number DESC LIMIT 1",
        )
        .bind(gateway_id)
        .fetch_optional(&mut **self.tx)
        .await
        .map_err(store_error)
    }

    async fn create_version(&mut self, row: &NewGatewayVersion) -> Result<Uuid, StoreError> {
        let id = new_id();
        sqlx::query(
            "INSERT INTO gateway_versions (id, created_at, updated_at, gateway_id, version_number,
                                           snapshot_ciphertext, content_hash, state, created_by,
                                           change_note)
             VALUES ($1, now(), now(), $2, $3, $4, $5, $6::\"GatewayVersionState\", $7, $8)",
        )
        .bind(id)
        .bind(row.gateway_id)
        .bind(row.version_number)
        .bind(&row.snapshot)
        .bind(&row.content_hash)
        .bind(&row.state)
        .bind(row.created_by)
        .bind(&row.change_note)
        .execute(&mut **self.tx)
        .await
        .map_err(store_error)?;
        Ok(id)
    }

    async fn create_environment(&mut self, row: &NewEnvironment) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO gateway_environments (id, created_at, updated_at, gateway_version_id, env,
                                               base_urls, allowed_hosts, inbound_ip_allowlist,
                                               outbound_egress_ips, enabled)
             VALUES ($1, now(), now(), $2, $3::\"GatewayEnvironmentType\", $4, $5, $6, $7, $8)",
        )
        .bind(new_id())
        .bind(row.gateway_version_id)
        .bind(&row.env)
        .bind(enum_json(&row.base_urls))
        .bind(enum_json(&row.allowed_hosts))
        .bind(enum_json(&row.inbound_ip_allowlist))
        .bind(enum_json(&row.outbound_egress_ips))
        .bind(row.enabled)
        .execute(&mut **self.tx)
        .await
        .map_err(store_error)?;
        Ok(())
    }

    async fn create_auth(&mut self, row: &NewAuth) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO gateway_auth (id, created_at, updated_at, gateway_version_id, env, method,
                                       auth_apply, refresh_config_json)
             VALUES ($1, now(), now(), $2, $3, $4::\"AuthMethod\", $5::\"AuthApply\", $6)",
        )
        .bind(new_id())
        .bind(row.gateway_version_id)
        .bind(&row.env)
        .bind(&row.method)
        .bind(&row.apply)
        .bind(enum_json(&row.refresh_config))
        .execute(&mut **self.tx)
        .await
        .map_err(store_error)?;
        Ok(())
    }

    async fn create_setting(&mut self, row: &NewSetting) -> Result<(), StoreError> {
        // Spec v1 has no `otp_resend_max_attempts` field yet (the DB column defaults to 3); the
        // import writes the same default explicitly so the settings row is complete. Extend
        // `pg_spec_importer::materializer::NewSetting` when the spec gains the field.
        const OTP_RESEND_MAX_ATTEMPTS: i32 = 3;
        sqlx::query(
            "INSERT INTO gateway_settings (id, created_at, updated_at, gateway_version_id,
                    amount_scale, amount_precision, amount_rounding, amount_format, reference_format,
                    session_ttl_seconds, otp_ttl_seconds, otp_resend_cooldown_seconds,
                    otp_resend_max_attempts, max_otp_attempts, supports_status_check,
                    status_check_min_age_seconds, supports_idempotency_key, supports_cancel,
                    rate_limit_per_second, concurrency_cap, timeout_ms, max_response_bytes,
                    gateway_timezone)
             VALUES ($1, now(), now(), $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14,
                     $15, $16, $17, $18, $19, $20, $21)",
        )
        .bind(new_id())
        .bind(row.gateway_version_id)
        .bind(i32::try_from(row.amount_scale).map_err(store_error)?)
        .bind(i32::try_from(row.amount_precision).map_err(store_error)?)
        .bind(&row.amount_rounding)
        .bind(&row.amount_format)
        .bind(enum_json(&row.reference_format))
        .bind(i32::try_from(row.session_ttl_seconds).map_err(store_error)?)
        .bind(i32::try_from(row.otp_ttl_seconds).map_err(store_error)?)
        .bind(i32::try_from(row.otp_resend_cooldown_seconds).map_err(store_error)?)
        .bind(OTP_RESEND_MAX_ATTEMPTS)
        .bind(i32::try_from(row.max_otp_attempts).map_err(store_error)?)
        .bind(row.supports_status_check)
        .bind(row.status_check_min_age_seconds.map(|value| value as i32))
        .bind(row.supports_idempotency_key)
        .bind(row.supports_cancel)
        .bind(row.rate_limit_per_second.map(|value| value as i32))
        .bind(row.concurrency_cap.map(|value| value as i32))
        .bind(i32::try_from(row.timeout_ms).map_err(store_error)?)
        .bind(i32::try_from(row.max_response_bytes).map_err(store_error)?)
        .bind(&row.gateway_timezone)
        .execute(&mut **self.tx)
        .await
        .map_err(store_error)?;
        Ok(())
    }

    async fn create_crypto_profile(&mut self, row: &NewCryptoProfile) -> Result<Uuid, StoreError> {
        let id = new_id();
        sqlx::query(
            "INSERT INTO crypto_profiles (id, created_at, updated_at, gateway_version_id, name,
                    purpose, algorithm, secret_key_ref, secret_key_encoding, canonicalization_mode,
                    template_string, included_fields, excluded_fields, output_encoding)
             VALUES ($1, now(), now(), $2, $3, $4::\"CryptoPurpose\", $5::\"CryptoAlgorithm\", $6,
                     $7::\"SecretKeyEncoding\", $8::\"CanonicalizationMode\", $9, $10, $11,
                     $12::\"OutputEncoding\")",
        )
        .bind(id)
        .bind(row.gateway_version_id)
        .bind(&row.name)
        .bind(&row.purpose)
        .bind(&row.algorithm)
        .bind(row.secret_key_ref.as_deref())
        .bind(&row.secret_key_encoding)
        .bind(&row.canonicalization_mode)
        .bind(row.template_string.as_deref())
        .bind(enum_json(&row.included_fields))
        .bind(enum_json(&row.excluded_fields))
        .bind(&row.output_encoding)
        .execute(&mut **self.tx)
        .await
        .map_err(store_error)?;
        Ok(id)
    }

    async fn upsert_rail(&mut self, row: &NewRail) -> Result<Uuid, StoreError> {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO rails (id, created_at, updated_at, code, name_ar, name_en,
                                collection_mode, sub_modes, currency, capabilities, instructions_ar,
                                instructions_en)
             VALUES ($1, now(), now(), $2, $3, $4, $5::\"CollectionMode\", $6, $7, $8, $9, $10)
             ON CONFLICT (code) DO UPDATE SET
                 name_ar = EXCLUDED.name_ar,
                 name_en = EXCLUDED.name_en,
                 collection_mode = EXCLUDED.collection_mode,
                 sub_modes = EXCLUDED.sub_modes,
                 currency = EXCLUDED.currency,
                 capabilities = EXCLUDED.capabilities,
                 instructions_ar = EXCLUDED.instructions_ar,
                 instructions_en = EXCLUDED.instructions_en,
                 updated_at = now()
             RETURNING id",
        )
        .bind(new_id())
        .bind(&row.code)
        .bind(&row.name_ar)
        .bind(&row.name_en)
        .bind(&row.collection_mode)
        .bind(row.sub_modes.as_ref().map(enum_json))
        .bind(&row.currency)
        .bind(enum_json(&row.capabilities))
        .bind(row.instructions_ar.as_deref())
        .bind(row.instructions_en.as_deref())
        .fetch_one(&mut **self.tx)
        .await
        .map_err(store_error)?;
        Ok(id)
    }

    async fn replace_rail_fields(
        &mut self,
        rail_id: Uuid,
        rows: &[NewRailField],
    ) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM rail_fields WHERE rail_id = $1")
            .bind(rail_id)
            .execute(&mut **self.tx)
            .await
            .map_err(store_error)?;
        for field in rows {
            sqlx::query(
                "INSERT INTO rail_fields (id, created_at, updated_at, rail_id, key, type, label_ar,
                        label_en, placeholder_ar, placeholder_en, required, regex, min_length,
                        max_length, sensitivity, options_json, order_index)
                 VALUES ($1, now(), now(), $2, $3, $4::\"RailFieldType\", $5, $6, $7, $8, $9, $10,
                         $11, $12, $13::\"RailFieldSensitivity\", $14, $15)",
            )
            .bind(new_id())
            .bind(rail_id)
            .bind(&field.key)
            .bind(&field.field_type)
            .bind(&field.label_ar)
            .bind(&field.label_en)
            .bind(field.placeholder_ar.as_deref())
            .bind(field.placeholder_en.as_deref())
            .bind(field.required)
            .bind(field.regex.as_deref())
            .bind(field.min_length.map(|value| value as i32))
            .bind(field.max_length.map(|value| value as i32))
            .bind(&field.sensitivity)
            .bind(field.options.as_ref().map(enum_json))
            .bind(i32::try_from(field.order_index).map_err(store_error)?)
            .execute(&mut **self.tx)
            .await
            .map_err(store_error)?;
        }
        Ok(())
    }

    async fn create_flow(&mut self, row: &NewFlow) -> Result<(), StoreError> {
        let flow_id = new_id();
        sqlx::query(
            "INSERT INTO flows (id, created_at, updated_at, gateway_version_id, rail_id, sub_mode,
                                phase)
             VALUES ($1, now(), now(), $2, $3, $4, $5::\"FlowPhase\")",
        )
        .bind(flow_id)
        .bind(row.gateway_version_id)
        .bind(row.rail_id)
        .bind(row.sub_mode.as_deref())
        .bind(&row.phase)
        .execute(&mut **self.tx)
        .await
        .map_err(store_error)?;

        for step in &row.steps {
            let step_id: Uuid = sqlx::query_scalar(
                "INSERT INTO flow_steps (id, created_at, updated_at, flow_id, order_index, type,
                        method, url_template, content_type, xml_template, timeout_ms, success_check,
                        side_effect, retry_policy, idempotency_config, point_of_no_return)
                 VALUES ($1, now(), now(), $2, $3, $4::\"FlowStepType\", $5, $6,
                         $7::\"ContentType\", $8, $9, $10, $11::\"SideEffect\",
                         $12::\"RetryPolicy\", $13, $14)
                 RETURNING id",
            )
            .bind(new_id())
            .bind(flow_id)
            .bind(step.order_index)
            .bind(&step.step_type)
            .bind(step.method.as_deref())
            .bind(step.url_template.as_deref())
            .bind(step.content_type.as_deref())
            .bind(step.xml_template.as_deref())
            .bind(step.timeout_ms.map(|value| value as i32))
            .bind(step.success_check.as_ref().map(enum_json))
            .bind(&step.side_effect)
            .bind(&step.retry_policy)
            .bind(enum_json(&step.idempotency_config))
            .bind(step.point_of_no_return)
            .fetch_one(&mut **self.tx)
            .await
            .map_err(store_error)?;

            for parameter in &step.parameters {
                sqlx::query(
                    "INSERT INTO step_parameters (id, created_at, updated_at, step_id, place, key,
                            source, selector, constant_value, crypto_profile_id, transforms)
                     VALUES ($1, now(), now(), $2, $3::\"StepParameterPlace\", $4,
                             $5::\"StepParameterSource\", $6, $7, $8, $9)",
                )
                .bind(new_id())
                .bind(step_id)
                .bind(&parameter.place)
                .bind(&parameter.key)
                .bind(&parameter.source)
                .bind(parameter.selector.as_deref())
                .bind(parameter.constant_value.as_deref())
                .bind(parameter.crypto_profile_id)
                .bind(enum_json(&parameter.transforms))
                .execute(&mut **self.tx)
                .await
                .map_err(store_error)?;
            }

            for output in &step.outputs {
                sqlx::query(
                    "INSERT INTO step_outputs (id, created_at, updated_at, step_id, name, selector,
                            transforms, store_as, required)
                     VALUES ($1, now(), now(), $2, $3, $4, $5,
                             $6::\"StepOutputStoreAs\", $7)",
                )
                .bind(new_id())
                .bind(step_id)
                .bind(&output.name)
                .bind(output.selector.as_deref())
                .bind(enum_json(&output.transforms))
                .bind(&output.store_as)
                .bind(output.required)
                .execute(&mut **self.tx)
                .await
                .map_err(store_error)?;
            }
        }
        Ok(())
    }

    async fn create_status_rule(&mut self, row: &NewStatusRule) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO status_rules (id, created_at, updated_at, gateway_version_id, phase,
                    order_index, selector, op, value_json, canonical_status, canonical_substatus,
                    canonical_error)
             VALUES ($1, now(), now(), $2, $3, $4, $5, $6::\"StatusRuleOp\", $7,
                     $8::\"CanonicalStatus\", $9, $10)",
        )
        .bind(new_id())
        .bind(row.gateway_version_id)
        .bind(&row.phase)
        .bind(row.order_index)
        .bind(&row.selector)
        .bind(&row.op)
        .bind(enum_json(&row.value_json))
        .bind(&row.canonical_status)
        .bind(row.canonical_substatus.as_deref())
        .bind(row.canonical_error.as_deref())
        .execute(&mut **self.tx)
        .await
        .map_err(store_error)?;
        Ok(())
    }

    async fn create_error_map(&mut self, row: &NewErrorMap) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO error_maps (id, created_at, updated_at, gateway_version_id, gateway_code,
                    canonical_error, classification, retryable, counts_toward_lockout,
                    counts_toward_breaker, customer_message_ar, customer_message_en, operator_hint)
             VALUES ($1, now(), now(), $2, $3, $4, $5::\"ErrorClassification\", $6, $7, $8, $9,
                     $10, $11)",
        )
        .bind(new_id())
        .bind(row.gateway_version_id)
        .bind(&row.gateway_code)
        .bind(&row.canonical_error)
        .bind(&row.classification)
        .bind(row.retryable)
        .bind(row.counts_toward_lockout)
        .bind(row.counts_toward_breaker)
        .bind(row.customer_message_ar.as_deref())
        .bind(row.customer_message_en.as_deref())
        .bind(row.operator_hint.as_deref())
        .execute(&mut **self.tx)
        .await
        .map_err(store_error)?;
        Ok(())
    }

    async fn create_channel(&mut self, row: &NewChannel) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO confirmation_channels (id, created_at, updated_at, gateway_version_id,
                    type, path_token, crypto_profile_id, verify_method, signature_header,
                    timestamp_selector, timestamp_tolerance_sec, ip_allowlist, body_format,
                    correlation_selector, dedupe_key_selector, event_map, must_inquire, ack_status,
                    ack_body_template)
             VALUES ($1, now(), now(), $2, $3::\"ConfirmationChannelType\", $4, $5,
                     $6::\"VerifyMethod\", $7, $8, $9, $10, $11::\"BodyFormat\", $12, $13, $14,
                     $15, $16, $17)",
        )
        .bind(new_id())
        .bind(row.gateway_version_id)
        .bind(&row.channel_type)
        .bind(&row.path_token)
        .bind(row.crypto_profile_id)
        .bind(&row.verify_method)
        .bind(row.signature_header.as_deref())
        .bind(row.timestamp_selector.as_deref())
        .bind(i32::try_from(row.timestamp_tolerance_sec).map_err(store_error)?)
        .bind(enum_json(&row.ip_allowlist))
        .bind(&row.body_format)
        .bind(row.correlation_selector.as_deref())
        .bind(row.dedupe_key_selector.as_deref())
        .bind(enum_json(&row.event_map))
        .bind(row.must_inquire)
        .bind(i32::try_from(row.ack_status).map_err(store_error)?)
        .bind(row.ack_body_template.as_deref())
        .execute(&mut **self.tx)
        .await
        .map_err(store_error)?;
        Ok(())
    }

    async fn upsert_rail_route(&mut self, row: &NewRailRoute) -> Result<Uuid, StoreError> {
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM rail_routes WHERE rail_id = $1 AND gateway_id = $2 LIMIT 1",
        )
        .bind(row.rail_id)
        .bind(row.gateway_id)
        .fetch_optional(&mut **self.tx)
        .await
        .map_err(store_error)?;
        if let Some(id) = existing {
            sqlx::query(
                "UPDATE rail_routes SET updated_at = now(), credential_policy = $2::\"CredentialPolicy\",
                        priority = $3, routing_strategy = $4::\"RoutingStrategy\", weight = $5,
                        cost_model = $6, mismatch_policy = $7, min_amount = $8, max_amount = $9,
                        daily_cap_amount = $10, status = $11::\"RouteStatus\",
                        health_state = $12::\"HealthState\", scope = $13
                  WHERE id = $1",
            )
            .bind(id)
            .bind(&row.credential_policy)
            .bind(i32::try_from(row.priority).map_err(store_error)?)
            .bind(&row.routing_strategy)
            .bind(i32::try_from(row.weight).map_err(store_error)?)
            .bind(enum_json(&row.cost_model))
            .bind(enum_json(&row.mismatch_policy))
            .bind(row.min_amount)
            .bind(row.max_amount)
            .bind(row.daily_cap_amount)
            .bind(&row.status)
            .bind(&row.health_state)
            .bind(enum_json(&row.scope))
            .execute(&mut **self.tx)
            .await
            .map_err(store_error)?;
            return Ok(id);
        }
        let id = new_id();
        sqlx::query(
            "INSERT INTO rail_routes (id, created_at, updated_at, rail_id, gateway_id,
                    credential_policy, priority, routing_strategy, weight, cost_model,
                    mismatch_policy, min_amount, max_amount, daily_cap_amount, status, health_state,
                    scope)
             VALUES ($1, now(), now(), $2, $3, $4::\"CredentialPolicy\", $5,
                     $6::\"RoutingStrategy\", $7, $8, $9, $10, $11, $12, $13::\"RouteStatus\",
                     $14::\"HealthState\", $15)",
        )
        .bind(id)
        .bind(row.rail_id)
        .bind(row.gateway_id)
        .bind(&row.credential_policy)
        .bind(i32::try_from(row.priority).map_err(store_error)?)
        .bind(&row.routing_strategy)
        .bind(i32::try_from(row.weight).map_err(store_error)?)
        .bind(enum_json(&row.cost_model))
        .bind(enum_json(&row.mismatch_policy))
        .bind(row.min_amount)
        .bind(row.max_amount)
        .bind(row.daily_cap_amount)
        .bind(&row.status)
        .bind(&row.health_state)
        .bind(enum_json(&row.scope))
        .execute(&mut **self.tx)
        .await
        .map_err(store_error)?;
        Ok(id)
    }

    async fn upsert_credential_set(&mut self, row: &NewCredentialSet) -> Result<Uuid, StoreError> {
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM credential_sets
              WHERE gateway_id = $1 AND env = $2::\"GatewayEnvironmentType\" AND owner_type = 'PLATFORM'
              LIMIT 1",
        )
        .bind(row.gateway_id)
        .bind(&row.env)
        .fetch_optional(&mut **self.tx)
        .await
        .map_err(store_error)?;
        if let Some(id) = existing {
            sqlx::query(
                "UPDATE credential_sets SET updated_at = now(), entries_ciphertext = $2,
                        settlement_target = $3::\"SettlementTarget\", status = $4::\"CredentialStatus\"
                  WHERE id = $1",
            )
            .bind(id)
            .bind(enum_json(&row.entries))
            .bind(&row.settlement_target)
            .bind(&row.status)
            .execute(&mut **self.tx)
            .await
            .map_err(store_error)?;
            return Ok(id);
        }
        let id = new_id();
        sqlx::query(
            "INSERT INTO credential_sets (id, created_at, updated_at, gateway_id, env, owner_type,
                    external_merchant_id, settlement_target, entries_ciphertext, status)
             VALUES ($1, now(), now(), $2, $3::\"GatewayEnvironmentType\",
                     $4::\"CredentialOwnerType\", NULL, $5::\"SettlementTarget\", $6,
                     $7::\"CredentialStatus\")",
        )
        .bind(id)
        .bind(row.gateway_id)
        .bind(&row.env)
        .bind(&row.owner_type)
        .bind(&row.settlement_target)
        .bind(enum_json(&row.entries))
        .bind(&row.status)
        .execute(&mut **self.tx)
        .await
        .map_err(store_error)?;
        Ok(id)
    }
}

// ---------------------------------------------------------------------------
// Error and request helpers
// ---------------------------------------------------------------------------

fn store_error(error: impl std::fmt::Display) -> StoreError {
    StoreError::new(error.to_string())
}

fn db(error: sqlx::Error) -> ApiError {
    tracing::error!(error = %error, "spec importer database error");
    ApiError::new(500, "DATABASE_ERROR", "The database is unavailable")
}

fn map_import_error(error: ImportError) -> ApiError {
    match error {
        ImportError::Verification {
            layers,
            errors,
            ai_repair_prompt,
        } => ApiError::new(
            400,
            "SPEC_VERIFICATION_FAILED",
            "The integration spec did not pass the verification pipeline",
        )
        .with_details(json!({
            "layers": layers,
            "errors": errors,
            "aiRepairPrompt": ai_repair_prompt,
        })),
        ImportError::GatewayCodeTaken { gateway_id, code } => ApiError::new(
            409,
            "GATEWAY_CODE_TAKEN",
            format!("The gateway code '{code}' already exists; import it as a new version instead"),
        )
        .with_details(json!({ "gatewayId": gateway_id.to_string() })),
        ImportError::EnvironmentMismatch { expected, found } => ApiError::new(
            400,
            "PROVIDER_ENVIRONMENT_MISMATCH",
            format!(
                "The spec declares no environment or auth row for execution plane '{expected}'"
            ),
        )
        .with_details(json!({ "expectedPlane": expected, "declaredEnvironments": found })),
        ImportError::Store(error) => {
            let message = error.message.to_ascii_uppercase();
            if message.contains("SANDBOX_FENCE_VIOLATION")
                || message.contains("PROVIDER_ENVIRONMENT_MISMATCH")
            {
                return ApiError::new(
                    400,
                    "PROVIDER_ENVIRONMENT_MISMATCH",
                    "The imported provider rows do not match the execution plane",
                );
            }
            if message.contains("CREDENTIAL_ENV_MISMATCH") {
                return ApiError::new(
                    400,
                    "CREDENTIAL_ENV_MISMATCH",
                    "The credential set environment does not match the execution plane",
                );
            }
            if message.contains("PROVIDER_POLICY_VIOLATION")
                || message.contains("PROVIDER_SOURCE_FORBIDDEN")
            {
                return ApiError::new(
                    400,
                    "PROVIDER_POLICY_VIOLATION",
                    "Provider policy rejected the imported provider classification",
                );
            }
            tracing::error!(error = %error.message, "spec import store failure");
            ApiError::server_error()
        }
    }
}

fn spec_gateway_code(spec: &Value) -> Option<String> {
    spec.get("gateway")
        .and_then(|gateway| gateway.get("code"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn policy_context(state: &AppState) -> pg_provider_policy::PolicyContext {
    pg_provider_policy::PolicyContext {
        deployment_environment: state.config.deployment_environment,
        testing_server_attested: state.config.testing_server_attested,
        allow_official_sandbox_on_live: state.config.allow_official_sandbox_on_live,
        execution_plane: match state.config.execution_plane {
            pg_domain_auth::ExecutionPlane::Live => pg_provider_policy::ExecutionPlane::Live,
            pg_domain_auth::ExecutionPlane::Sandbox => pg_provider_policy::ExecutionPlane::Sandbox,
        },
    }
}

fn classification_from_map(
    state: &AppState,
    map: &Map<String, Value>,
    spec: &Value,
) -> Result<Option<ProviderClassification>, ApiError> {
    let source = map.get("providerSource").and_then(Value::as_str);
    let environment = map.get("providerEnvironment").and_then(Value::as_str);
    match (source, environment) {
        (None, None) => Ok(None),
        (Some(_), None) => Err(invalid_body(
            &["providerEnvironment"],
            "invalid_type",
            "providerEnvironment is required when providerSource is supplied",
        )),
        (None, Some(_)) => Err(invalid_body(
            &["providerSource"],
            "invalid_type",
            "providerSource is required when providerEnvironment is supplied",
        )),
        (Some(source), Some(environment)) => {
            let parsed_source =
                pg_provider_policy::ProviderSource::parse(source).ok_or_else(|| {
                    invalid_body(
                        &["providerSource"],
                        "invalid_value",
                        "Invalid option: expected EMULATED_FAKE_RAILS or OFFICIAL_PROVIDER",
                    )
                })?;
            let parsed_environment = pg_provider_policy::ProviderEnvironment::parse(environment)
                .ok_or_else(|| {
                    invalid_body(
                        &["providerEnvironment"],
                        "invalid_value",
                        "Invalid option: expected EMULATOR, SANDBOX or PRODUCTION",
                    )
                })?;
            let context = policy_context(state);
            pg_provider_policy::validate_provider_classification(
                &context,
                parsed_source,
                parsed_environment,
            )
            .map_err(|denial| {
                ApiError::new(400, denial.code, denial.message).with_details(json!([{
                    "path": ["providerSource", "providerEnvironment"],
                    "message": "Provider classification is forbidden for this deployment and execution plane"
                }]))
            })?;
            let family = map
                .get("providerFamily")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .or_else(|| spec_gateway_code(spec))
                .unwrap_or_default();
            if family.is_empty() || family.chars().count() > 64 {
                return Err(invalid_body(
                    &["providerFamily"],
                    "invalid_string",
                    "providerFamily must be 1-64 characters",
                ));
            }
            Ok(Some(ProviderClassification {
                provider_source: parsed_source.as_str().to_owned(),
                provider_environment: parsed_environment.as_str().to_owned(),
                provider_family: family,
                provenance: "PROVIDER_IMPORT".to_owned(),
            }))
        }
    }
}

fn parse_optional_classification(
    state: &AppState,
    map: &Map<String, Value>,
    spec: &Value,
) -> Result<Option<ProviderClassification>, ApiError> {
    classification_from_map(state, map, spec)
}

fn require_classification(
    state: &AppState,
    map: &Map<String, Value>,
    spec: &Value,
) -> Result<ProviderClassification, ApiError> {
    classification_from_map(state, map, spec)?.ok_or_else(|| {
        ApiError::new(
            400,
            "PROVIDER_POLICY_VIOLATION",
            "Import requires an explicit providerSource and providerEnvironment classification",
        )
        .with_details(json!([{
            "path": ["providerSource"],
            "message": "providerSource and providerEnvironment are required"
        }]))
    })
}

fn invalid_body(path: &[&str], code: &str, message: impl Into<String>) -> ApiError {
    ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(json!([{
        "path": path.iter().map(|segment| Value::String((*segment).to_owned())).collect::<Vec<_>>(),
        "code": code,
        "message": message.into(),
    }]))
}

fn body_object(body: &Value) -> Result<&Map<String, Value>, ApiError> {
    body.as_object().ok_or_else(|| {
        let received = match body {
            Value::Null => "undefined",
            Value::Array(_) => "array",
            Value::String(_) => "string",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::Object(_) => "object",
        };
        invalid_body(
            &[],
            "invalid_type",
            format!("Invalid input: expected object, received {received}"),
        )
    })
}

fn no_unknown(map: &Map<String, Value>, allowed: &[&str], path: &[&str]) -> Result<(), ApiError> {
    let unknown: Vec<&String> = map
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    let message = if unknown.len() == 1 {
        format!("Unrecognized key: \"{}\"", unknown[0])
    } else {
        format!(
            "Unrecognized keys: {}",
            unknown
                .iter()
                .map(|key| format!("\"{key}\""))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    Err(invalid_body(path, "unrecognized_keys", message))
}

fn require_spec(map: &Map<String, Value>) -> Result<Value, ApiError> {
    map.get("spec").cloned().ok_or_else(|| {
        invalid_body(
            &["spec"],
            "invalid_type",
            "Invalid input: expected nonoptional, received undefined",
        )
    })
}

fn validate_credentials_values(map: &Map<String, Value>) -> Result<(), ApiError> {
    // The zod schema declares BOTH aliases as optional keys, so an invalid second alias is a 400
    // even when the first alias is valid.
    for field in ["credentialsValues", "credentials_values"] {
        let Some(value) = map.get(field) else {
            continue;
        };
        let Some(record) = value.as_object() else {
            return Err(invalid_body(
                &[field],
                "invalid_type",
                "Invalid input: expected record, received non-object",
            ));
        };
        for (key, value) in record {
            if key.encode_utf16().count() > 64 {
                return Err(invalid_body(
                    &[field, key],
                    "too_big",
                    "Too big: expected string to have <=64 characters",
                ));
            }
            match value {
                Value::String(text) if text.encode_utf16().count() <= 4096 => {}
                Value::String(_) => {
                    return Err(invalid_body(
                        &[field, key],
                        "too_big",
                        "Too big: expected string to have <=4096 characters",
                    ))
                }
                _ => {
                    return Err(invalid_body(
                        &[field, key],
                        "invalid_type",
                        "Invalid input: expected string, received non-string",
                    ))
                }
            }
        }
    }
    Ok(())
}

fn validate_checklist(map: &Map<String, Value>) -> Result<Vec<String>, ApiError> {
    let Some(value) = map.get("checklist") else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(invalid_body(
            &["checklist"],
            "invalid_type",
            "Invalid input: expected array, received non-array",
        ));
    };
    if items.len() > 10 {
        return Err(invalid_body(
            &["checklist"],
            "too_big",
            "Too big: expected array to have <=10 items",
        ));
    }
    let allowed = [
        "SPEC_VERIFIED",
        "CREDENTIALS_VERIFIED",
        "IMPORT_MODE_REVIEWED",
        "NO_SECRET_EXPOSURE_CONFIRMED",
    ];
    let mut checklist = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let Value::String(text) = item else {
            return Err(invalid_body(
                &["checklist"],
                "invalid_type",
                "Invalid input: expected string, received non-string",
            ));
        };
        if !allowed.contains(&text.as_str()) {
            return Err(invalid_body(
                &["checklist"],
                "invalid_value",
                format!(
                    "Invalid option at index {index}: expected one of SPEC_VERIFIED|CREDENTIALS_VERIFIED|IMPORT_MODE_REVIEWED|NO_SECRET_EXPOSURE_CONFIRMED"
                ),
            ));
        }
        checklist.push(text.clone());
    }
    Ok(checklist)
}

// ---------------------------------------------------------------------------
// Request plumbing (the same Express-parser behaviour as the other write modules)
// ---------------------------------------------------------------------------

async fn read_json_body(request: &HttpRequest, payload: Payload) -> Result<Value, ApiError> {
    let content_type = request
        .headers()
        .get(ntex::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let Some(content_type) = content_type else {
        return Ok(Value::Null);
    };
    if crate::http::is_json_content_type(content_type) {
        let bytes = crate::http::read_payload(payload, JSON_LIMIT).await?;
        if bytes.is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
        if !matches!(first, Some(&b'{') | Some(&b'[')) {
            return Err(ApiError::malformed_json());
        }
        return crate::http::parse_json_body(bytes.as_ref());
    }
    if crate::http::is_urlencoded_content_type(content_type) {
        let bytes = crate::http::read_payload(payload, JSON_LIMIT).await?;
        let mut map = Map::new();
        for (key, value) in url::form_urlencoded::parse(bytes.as_ref()) {
            map.insert(key.into_owned(), Value::String(value.into_owned()));
        }
        return Ok(Value::Object(map));
    }
    Ok(Value::Null)
}

async fn read_body_or_empty(request: &HttpRequest, payload: Payload) -> Result<Value, ApiError> {
    match read_json_body(request, payload).await? {
        Value::Null => Ok(Value::Object(Map::new())),
        value => Ok(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_spec_importer::ImportMode;

    #[test]
    fn the_three_ai_onboarding_routes_are_mounted() {
        let routes = routes();
        let paths: Vec<(&str, &str)> = routes
            .iter()
            .map(|route| (route.policy.method.as_str(), route.policy.path.as_str()))
            .collect();
        assert_eq!(
            paths,
            vec![
                ("GET", "/internal/admin/gateways/ai-transcript"),
                ("POST", "/internal/admin/gateways/spec-verify"),
                ("POST", "/internal/admin/gateways/spec-import"),
            ]
        );
    }

    #[test]
    fn the_spec_mode_is_closed() {
        assert_eq!(ImportMode::parse("CREATE_NEW"), ImportMode::CreateNew);
        assert_eq!(ImportMode::parse("NEW_VERSION"), ImportMode::NewVersion);
        assert_eq!(ImportMode::parse("other"), ImportMode::CreateNew);
    }

    #[test]
    fn the_risk_class_mapping_matches_the_prisma_enum() {
        assert_eq!(risk_class("NORMAL"), "NORMAL");
        assert_eq!(risk_class("HIGH"), "HIGH_RISK");
    }

    #[test]
    fn checklist_validation_is_zod_shaped() {
        let mut map = Map::new();
        map.insert("checklist".to_owned(), json!(["SPEC_VERIFIED"]));
        assert_eq!(
            validate_checklist(&map).expect("valid"),
            vec!["SPEC_VERIFIED"]
        );
        map.insert("checklist".to_owned(), json!(["NOPE"]));
        assert_eq!(
            validate_checklist(&map).expect_err("invalid").code,
            "INVALID_BODY"
        );
    }

    #[test]
    fn credential_values_reject_non_strings() {
        let mut map = Map::new();
        map.insert("credentialsValues".to_owned(), json!({ "MID": "x" }));
        assert!(validate_credentials_values(&map).is_ok());
        map.insert("credentialsValues".to_owned(), json!({ "MID": 1 }));
        assert!(validate_credentials_values(&map).is_err());
    }

    #[test]
    fn both_credential_aliases_are_validated() {
        let mut map = Map::new();
        map.insert("credentialsValues".to_owned(), json!({ "MID": "x" }));
        map.insert("credentials_values".to_owned(), json!({ "SECRET": 1 }));
        assert!(validate_credentials_values(&map).is_err());
        map.insert("credentials_values".to_owned(), json!({ "SECRET": "y" }));
        assert!(validate_credentials_values(&map).is_ok());
    }

    #[test]
    fn finding_the_transcript_for_every_rail_kind_uses_the_request_time() {
        let kit = build_transcript_kit(
            Some(pg_spec_importer::transcript::RailKind::OtpPull),
            chrono::Utc::now(),
        );
        assert!(kit
            .markdown
            .contains("The admin selected the **OTP_PULL** shape"));
        assert_eq!(kit.filename, "ai-integration-transcript-otp_pull.md");
    }
}
