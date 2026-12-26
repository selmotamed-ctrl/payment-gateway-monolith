//! Inbound gateway callbacks (P5-T07).
//!
//! Port of `core-back/api/internal/checkout.ts:1820-2034`
//! (`POST /internal/checkout/inbound/:gateway/:env/:pathToken`), its failure classification
//! `core-back/engine/workers/callbackInboundHandler.ts` and the channel verifier
//! `core-back/engine/runtime/callbackVerifier.ts` (`PrismaCallbackVerifier`).
//!
//! ## Contract
//!
//! - Raw bytes only: the route is registered with `BodyRule::Raw` at the 25 MB limit
//!   (`lib/rawBody/index.ts`, chapter 2 §2); the body is never parsed as JSON by Express.
//! - The channel is resolved by `confirmation_channels.path_token`; the `:gateway` segment must
//!   equal the channel's gateway code and `:env` (upper-cased) must be a bound, enabled
//!   `gateway_environments` row.
//! - The canonical dedupe key `sha256(channel_id + ":" + base64(rawBody))` is claimed by a verified
//!   body only. Every delivery first inserts an `inbound_events` row under a random pending key, so
//!   an unsigned or forged copy can never make the genuine delivery look like a duplicate.
//! - The signature is verified against every active credential of the channel's credential set
//!   through the channel's crypto profile: HMAC-SHA256, HMAC-SHA512 and RSA-SHA256 over the
//!   declarative canonicalisation modes; the replay window only trusts a *signed* timestamp and
//!   fails closed when the channel configures one but none is present. An unkeyed `SHA256` never
//!   verifies.
//! - A transient failure (database connection, lock timeout, write conflict, our own 502/503/504)
//!   is **not** a verdict on the webhook: the event stays unprocessed for the inbox worker and the
//!   gateway receives `503` + `Retry-After: 30` so it redelivers. Everything else is recorded as
//!   `REJECTED` and acknowledged with the channel's ack status, exactly like the TS handler.
//! - A verified callback runs the engine's callback path, which applies the finalize guard, the
//!   environment check, the five trusted-success facts and the normal finalize (slot commit,
//!   ledger posting, `attempt.transitioned` outbox) — the route itself books nothing.
//!
//! ## Wiring notes (historical compatibility context)
//!
//! - The raw bytes cannot travel through the `CallbackVerifier::verify(channel, rawRequest: &Value)`
//!   port as JSON, so the per-request verifier ([`InboundCallbackVerifier`]) carries the byte body,
//!   the lower-cased header map, the source IP and the inbound environment; `channel` is still the
//!   path token and the channel is re-read inside `verify` exactly like TS.
//! - `CheckoutPorts::engine` sets `callback_verifier`/`callback_inbox` to `None` and owns private
//!   executor knobs, so this module builds a per-request [`RailEngine`] from the public ports of
//!   `CheckoutPorts`. `callback_inbox` stays `None` — the TS production engine has no inbox either;
//!   idempotency is the `inbound_events (channel_id, dedupe_key)` claim plus the engine's
//!   finalize guard. The egress binding is resolved per request (an extra credential-set and
//!   gateway-version read if the callback correlates to an attempt) where TS binds once per process.
//! - Transient classification sees a SQLSTATE only where the Rust error carries one: the verifier
//!   stamps `details.sqlstate` on its own database failures. A store failure *inside* the engine is
//!   flattened to `500 DATABASE_ERROR` by that adapter, so it can only be recognised by the
//!   message allowlist (the connection-refused / lock-timeout wording, plus the PostgreSQL
//!   deadlock/serialization/timeout condition names so those stay retryable like the TS SQLSTATE
//!   regex).
//! - `Date.parse` is approximated by RFC 3339 plus the common zone-less forms; gateway timestamps
//!   are numeric in every seeded channel.
//! - Parsed JSON numbers are normalised (`10.0` → `10`) so `pg-crypto`'s canonical values match
//!   `String(value)`/`JSON.stringify` for integral floats; extreme exponents still differ.
//! - Prisma's `@default(now())`/`@updatedAt` are applied with the database clock (`now()`), while
//!   `received_at` uses the process clock like `new Date()`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use pg_crypto::canonical::CanonicalizationInput;
use pg_crypto::{
    canonicalize, decode_key, encode_output, hmac_sha256, hmac_sha512, rsa_sha256_verify,
    sha256_hex, timing_safe_string_equal, CanonicalizationMode, KeyEncoding, OutputEncoding,
};
use pg_db::list_query::js_number;
use pg_domain_auth::Principal;
use pg_flow_engine::adapters::vault::CREDENTIAL_SET_KEY;
use pg_flow_engine::adapters::PgVaultAdapter;
use pg_flow_engine::engine::{RailEngine, RailEngineOptions};
use pg_flow_engine::ports::{
    Attempt, CallbackVerification, CallbackVerifier, CredentialResolver, EgressError, EgressPort,
    EgressRequest, EgressResponse,
};
use pg_flow_engine::step::StepExecutor;
use pg_flow_engine::EngineError;
use pg_http::limits::RAW_CHECKOUT_INBOUND;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use pg_types::js_number_to_string;
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::{path_param, percent_decode};
use crate::http;
use crate::routes::checkout::service::CheckoutPorts;
use crate::routes::common::database_error;
use crate::routes::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

/// The TS path template (`checkout.ts:1820`).
pub(super) const INBOUND_PATH: &str = "/internal/checkout/inbound/:gateway/:env/:pathToken";

/// `UNVERIFIED_BODY_STORAGE_CAP`: an unverified body is attacker-controlled, so only this prefix is
/// persisted until the signature verifies.
const UNVERIFIED_BODY_STORAGE_CAP: usize = 64 * 1024;

/// Headers the verifier needs to re-verify the stored event later (`INBOUND_VERIFIER_HEADERS`).
const INBOUND_VERIFIER_HEADERS: [&str; 6] = [
    "x-signature",
    "x-gateway-signature",
    "x-hub-signature-256",
    "signature",
    "x-timestamp",
    "x-gateway-timestamp",
];

/// The header names `readSignature` tries when the channel names none.
const DEFAULT_SIGNATURE_HEADERS: [&str; 4] = [
    "x-signature",
    "x-gateway-signature",
    "x-hub-signature-256",
    "signature",
];

/// `response.setHeader("Retry-After", "30")` on a transient failure.
const RETRY_AFTER_SECONDS: &str = "30";

/// The `EgressPort` used when the attempt has no pinned outbound configuration.
const UNAVAILABLE_EGRESS_MESSAGE: &str =
    "The inbound callback attempt has no outbound gateway configuration";

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![MountedRoute {
        policy: Policy::new(
            "POST",
            INBOUND_PATH,
            Channel::Checkout,
            Authn::None,
            "core-back/api/internal/checkout.ts:1820",
        )
        .rate_class(pg_http::RateClass::Default)
        .body(BodyRule::Raw {
            limit: RAW_CHECKOUT_INBOUND,
        }),
        handler: Handler::Custom(inbound),
        guard: PrincipalGuard::None,
    }]
}

// ---------------------------------------------------------------------------------------------
// handler
// ---------------------------------------------------------------------------------------------

/// `route.post("/inbound/:gateway/:env/:pathToken", …)`.
fn inbound<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let gateway_code =
            percent_decode(path_param(INBOUND_PATH, request.path(), "gateway").unwrap_or_default());
        let environment =
            percent_decode(path_param(INBOUND_PATH, request.path(), "env").unwrap_or_default())
                .to_ascii_uppercase();
        let path_token = percent_decode(
            path_param(INBOUND_PATH, request.path(), "pathToken").unwrap_or_default(),
        );
        let raw_body = match http::read_payload(payload, RAW_CHECKOUT_INBOUND).await {
            Ok(bytes) => bytes.to_vec(),
            Err(error) => {
                // Express's `entity.too.large` is not an `ApiError`, so the TS error handler turns
                // an oversized plain body into `500 SERVER_ERROR` (chapter 2 §2). The declared
                // length is already checked by the dispatcher; this covers a chunked body.
                let mapped = if error.status == 413 {
                    http::oversize_error(request.path(), RAW_CHECKOUT_INBOUND)
                } else {
                    error
                };
                return http::error_response(request, mapped);
            }
        };
        let content_type = request
            .headers()
            .get(ntex::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok());
        if let Err(error) =
            crate::security::pan::guard_bytes(request.path(), content_type, &raw_body)
        {
            return http::error_response(request, error);
        }
        match process_inbound(
            state,
            request,
            &gateway_code,
            &environment,
            &path_token,
            &raw_body,
        )
        .await
        {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

/// The TS handler body (`checkout.ts:1820-2034`).
async fn process_inbound(
    state: &AppState,
    request: &HttpRequest,
    gateway_code: &str,
    environment: &str,
    path_token: &str,
    raw_body: &[u8],
) -> Result<HttpResponse, ApiError> {
    let pool = &state.pools.main;

    let Some(channel) = load_channel(pool, path_token)
        .await
        .map_err(database_error)?
    else {
        return Err(ApiError::new(
            404,
            "INBOUND_CHANNEL_UNKNOWN",
            "The inbound channel token is not registered",
        ));
    };
    if !gateway_matches(pool, &channel, gateway_code)
        .await
        .map_err(database_error)?
    {
        return Err(ApiError::new(
            403,
            "INBOUND_GATEWAY_MISMATCH",
            "The inbound gateway does not match the channel",
        ));
    }
    if environment != "SANDBOX" && environment != "LIVE" {
        return Err(ApiError::new(
            400,
            "INBOUND_ENVIRONMENT_INVALID",
            "The inbound environment is invalid",
        ));
    }
    if channel.execution_plane != state.config.execution_plane.as_str()
        || channel.execution_plane != environment
    {
        return Err(ApiError::new(
            403,
            "INBOUND_PLANE_MISMATCH",
            "The inbound channel is bound to another execution plane",
        ));
    }
    if !environment_bound(pool, &channel, environment)
        .await
        .map_err(database_error)?
    {
        return Err(ApiError::new(
            403,
            "INBOUND_ENVIRONMENT_NOT_BOUND",
            "The inbound channel is not bound to this environment",
        ));
    }

    let dedupe_key = dedupe_key(&channel.id, raw_body);
    let source_ip = crate::http::client_ip(request).unwrap_or_else(|| "0.0.0.0".to_owned());
    let headers = collect_headers(request);

    if verified_event_exists(pool, &channel.id, &dedupe_key)
        .await
        .map_err(database_error)?
    {
        return Ok(ack_response(
            channel.ack_status,
            channel.ack_body_template.as_deref(),
            &[("dedupeKey", dedupe_key.as_str())],
        ));
    }

    let event_id = Uuid::now_v7();
    let pending_dedupe_key = pending_dedupe_key(&channel.id, &Uuid::new_v4().to_string());

    // Async ingestion fast-path (`E-F09`): queue raw bytes in `inbound_events_v2` and return 202
    // Accepted only while the runtime `async_inbound_v2` drain policy is enabled. A caller-supplied
    // `x-pg-ack-mode: async` header may request async ack, but it must never bypass a disabled
    // drain (an accepted-but-never-drained event would be silently stranded); when the flag is off
    // the callback falls through to the synchronous verified path.
    let async_flag_enabled: bool =
        super::feature_enabled(pool, "async_inbound_v2", environment, None, false).await;
    if async_flag_enabled {
        let mut headers_map = serde_json::Map::new();
        for (k, v) in &headers {
            headers_map.insert(k.clone(), Value::String(v.clone()));
        }
        headers_map.insert(
            "_pg_channel_id".to_owned(),
            Value::String(channel.id.to_string()),
        );
        headers_map.insert(
            "_pg_gateway_id".to_owned(),
            Value::String(channel.gateway_id.to_string()),
        );
        headers_map.insert(
            "_pg_environment".to_owned(),
            Value::String(environment.to_owned()),
        );
        headers_map.insert("_pg_source_ip".to_owned(), Value::String(source_ip));
        let headers_value = Value::Object(headers_map);
        sqlx::query(
            "INSERT INTO inbound_events_v2 (
                gateway_code, dedupe_key, headers_json, raw_body, signature_verified, status
             ) VALUES ($1, $2, $3::jsonb, $4, false, 'QUEUED')
             ON CONFLICT (gateway_code, dedupe_key, created_at) DO NOTHING",
        )
        .bind(gateway_code)
        .bind(dedupe_key.as_str())
        .bind(headers_value)
        .bind(raw_body)
        .execute(pool)
        .await
        .map_err(database_error)?;
        return Ok(HttpResponse::builder(StatusCode::ACCEPTED)
            .content_type("application/json; charset=utf-8")
            .body(
                json!({
                    "accepted": true,
                    "mode": "ASYNC",
                    "dedupeKey": dedupe_key,
                    "gateway": gateway_code,
                    "environment": environment,
                })
                .to_string(),
            ));
    }

    insert_event(
        pool,
        &NewInboundEvent {
            event_id,
            channel: &channel,
            environment,
            raw_body,
            stored_headers: stored_headers_json(
                &headers,
                raw_body.len(),
                channel.signature_header.as_deref(),
                channel.timestamp_selector.as_deref(),
            ),
            source_ip: &source_ip,
            dedupe_key: &pending_dedupe_key,
        },
    )
    .await
    .map_err(database_error)?;

    // Claim the canonical dedupe key BEFORE the engine side effects. The unique index is the
    // single-writer guard: only one delivery can settle this body.
    let owns_canonical_key = match set_dedupe_key(pool, event_id, &dedupe_key).await {
        Ok(affected) => {
            expect_event_updated(affected)?;
            true
        }
        Err(error) => {
            if !is_unique_violation_error(&error) {
                return Err(database_error(error));
            }
            if verified_event_exists(pool, &channel.id, &dedupe_key)
                .await
                .map_err(database_error)?
            {
                return Ok(ack_response(
                    channel.ack_status,
                    channel.ack_body_template.as_deref(),
                    &[("dedupeKey", dedupe_key.as_str())],
                ));
            }
            // A concurrent delivery owns the pending claim. Continue: finalization is guarded per
            // attempt by the engine and the final update below marks this row DUPLICATE.
            false
        }
    };

    let correlation = extract_correlation(raw_body, channel.correlation_selector.as_deref());
    let attempt_id = match correlation.as_deref() {
        Some(correlation) => match find_attempt(pool, &channel, correlation)
            .await
            .map_err(database_error)?
        {
            AttemptLookup::Found(attempt) => Some(attempt.id),
            AttemptLookup::NotFound | AttemptLookup::Ambiguous => None,
        },
        None => None,
    };
    if let Some(attempt_id) = attempt_id {
        let affected = sqlx::query(
            "UPDATE inbound_events SET attempt_id = $2, updated_at = now() WHERE id = $1",
        )
        .bind(event_id)
        .bind(attempt_id)
        .execute(pool)
        .await
        .map_err(database_error)?
        .rows_affected();
        expect_event_updated(affected)?;
    }

    let binding_attempt_id = match attempt_id {
        Some(id) => Some(id),
        None => {
            // The verifier correlates from the parsed payload, which also covers FORM and XML
            // bodies; the TS handler's own `extractCorrelation` is JSON-only. Bind the engine to the
            // attempt the verifier will resolve so an inquiry can still run. Neither the event row
            // nor the ack body changes: both keep the TS JSON-only correlation.
            let payload = parse_payload(raw_body, &channel.body_format);
            match read_selector(&payload, channel.correlation_selector.as_deref()) {
                Some(correlation) => match find_attempt(pool, &channel, &correlation)
                    .await
                    .map_err(database_error)?
                {
                    AttemptLookup::Found(attempt) => Some(attempt.id),
                    AttemptLookup::NotFound | AttemptLookup::Ambiguous => None,
                },
                None => None,
            }
        }
    };
    let attempt_snapshot = match binding_attempt_id {
        Some(id) => state.checkout.load_attempt(&id.to_string()).await?,
        None => None,
    };
    let verifier = Arc::new(InboundCallbackVerifier {
        pool: pool.clone(),
        vault: state.checkout.vault.clone(),
        request: Arc::new(InboundRequest {
            raw_body: raw_body.to_vec(),
            headers,
            source_ip: source_ip.clone(),
            environment: environment.to_owned(),
        }),
    });
    let engine = build_engine(&state.checkout, attempt_snapshot.as_ref(), verifier).await;

    let mut verified = false;
    let mut verification_error: Option<String> = None;
    let processing_result: String;
    let mut retry_later = false;
    match engine {
        Err(error) => {
            let outcome = inbound_route_failure_outcome(&error);
            verification_error = Some(outcome.verification_error);
            processing_result = outcome.processing_result.to_owned();
            retry_later = outcome.retry_later;
        }
        Ok(engine) => match engine
            .verify_callback(path_token, &json!({ "environment": environment }))
            .await
        {
            Ok(result) => {
                verified = true;
                processing_result = result.status.as_str().to_owned();
            }
            Err(error) => {
                let outcome = inbound_route_failure_outcome(&error);
                verification_error = Some(outcome.verification_error);
                processing_result = outcome.processing_result.to_owned();
                retry_later = outcome.retry_later;
            }
        },
    }

    if !verified && owns_canonical_key {
        // Nothing was trusted: release the canonical key so the genuine delivery (or a corrected
        // retry) can claim it. The row keeps its unique pending key.
        let affected = set_dedupe_key(pool, event_id, &pending_dedupe_key)
            .await
            .map_err(database_error)?;
        expect_event_updated(affected)?;
    }

    let processed_at = if retry_later {
        None
    } else {
        Some(Utc::now().naive_utc())
    };
    let stored_body = if verified { Some(raw_body) } else { None };
    let re_claim_key = if verified && !owns_canonical_key {
        Some(dedupe_key.as_str())
    } else {
        None
    };
    if let Some(key) = re_claim_key {
        match finalise_event(
            pool,
            &FinalEventUpdate {
                event_id,
                verified,
                verification_error: verification_error.as_deref(),
                processed_at,
                processing_result: processing_result.as_str(),
                raw_body: stored_body,
                dedupe_key: Some(key),
            },
        )
        .await
        {
            Ok(affected) => expect_event_updated(affected)?,
            Err(error) if is_unique_violation_error(&error) => {
                // A concurrent verified delivery already claimed the canonical key.
                let affected = finalise_event(
                    pool,
                    &FinalEventUpdate {
                        event_id,
                        verified,
                        verification_error: verification_error.as_deref(),
                        processed_at,
                        processing_result: "DUPLICATE",
                        raw_body: stored_body,
                        dedupe_key: None,
                    },
                )
                .await
                .map_err(database_error)?;
                expect_event_updated(affected)?;
            }
            Err(error) => return Err(database_error(error)),
        }
    } else {
        let affected = finalise_event(
            pool,
            &FinalEventUpdate {
                event_id,
                verified,
                verification_error: verification_error.as_deref(),
                processed_at,
                processing_result: processing_result.as_str(),
                raw_body: stored_body,
                dedupe_key: None,
            },
        )
        .await
        .map_err(database_error)?;
        expect_event_updated(affected)?;
    }

    if retry_later {
        // No acknowledgement: a non-2xx answer is how every gateway is told to redeliver.
        return Ok(HttpResponse::builder(StatusCode::SERVICE_UNAVAILABLE)
            .header("retry-after", RETRY_AFTER_SECONDS)
            .content_type("text/html; charset=utf-8")
            .body(""));
    }

    let event_text = event_id.to_string();
    let attempt_text = attempt_id.map(|id| id.to_string()).unwrap_or_default();
    Ok(ack_response(
        channel.ack_status,
        channel.ack_body_template.as_deref(),
        &[
            ("eventId", event_text.as_str()),
            ("attemptId", attempt_text.as_str()),
        ],
    ))
}

/// `response.status(channel.ackStatus).send(template ? renderTemplate(template, values) : "")`.
fn ack_response(ack_status: i32, template: Option<&str>, values: &[(&str, &str)]) -> HttpResponse {
    let status = u16::try_from(ack_status)
        .ok()
        .and_then(|code| StatusCode::from_u16(code).ok())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let body = template
        .map(|template| render_template(template, values))
        .unwrap_or_default();
    HttpResponse::builder(status)
        .content_type("text/html; charset=utf-8")
        .body(body)
}

/// Prisma `update` on a row that no longer exists raises `P2025` → `500 SERVER_ERROR`.
fn expect_event_updated(affected: u64) -> Result<(), ApiError> {
    if affected == 0 {
        return Err(ApiError::server_error());
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// channel reads (route + verifier share them)
// ---------------------------------------------------------------------------------------------

const LOAD_CHANNEL_SQL: &str = "SELECT cc.id,
       cc.gateway_version_id,
       cc.route_id,
       gv.gateway_id,
       cc.verify_method::text AS verify_method,
       cc.signature_header,
       cc.timestamp_selector,
       cc.timestamp_tolerance_sec,
       cc.ip_allowlist,
       cc.body_format::text AS body_format,
       cc.correlation_selector,
       cc.event_map,
       cc.must_inquire,
       cc.ack_status,
       cc.ack_body_template,
       cc.execution_plane::text AS execution_plane,
       cp.algorithm::text AS profile_algorithm,
       cp.secret_key_ref AS profile_secret_key_ref,
       cp.secret_key_encoding::text AS profile_secret_key_encoding,
       cp.canonicalization_mode::text AS profile_canonicalization_mode,
       cp.template_string AS profile_template_string,
       cp.included_fields AS profile_included_fields,
       cp.excluded_fields AS profile_excluded_fields,
       cp.output_encoding::text AS profile_output_encoding
  FROM confirmation_channels cc
  JOIN gateway_versions gv ON gv.id = cc.gateway_version_id
  LEFT JOIN crypto_profiles cp ON cp.id = cc.crypto_profile_id
 WHERE cc.path_token = $1";

#[derive(Debug, Clone, sqlx::FromRow)]
struct ChannelDbRow {
    id: Uuid,
    gateway_version_id: Uuid,
    route_id: Option<Uuid>,
    gateway_id: Uuid,
    verify_method: String,
    signature_header: Option<String>,
    timestamp_selector: Option<String>,
    timestamp_tolerance_sec: i32,
    ip_allowlist: Option<Value>,
    body_format: String,
    correlation_selector: Option<String>,
    event_map: Value,
    must_inquire: bool,
    ack_status: i32,
    ack_body_template: Option<String>,
    execution_plane: String,
    profile_algorithm: Option<String>,
    profile_secret_key_ref: Option<String>,
    profile_secret_key_encoding: Option<String>,
    profile_canonicalization_mode: Option<String>,
    profile_template_string: Option<String>,
    profile_included_fields: Option<Value>,
    profile_excluded_fields: Option<Value>,
    profile_output_encoding: Option<String>,
}

/// `confirmation_channel` with `gatewayVersion` and `cryptoProfile` (the columns this module uses).
#[derive(Debug, Clone)]
struct InboundChannel {
    id: Uuid,
    gateway_id: Uuid,
    gateway_version_id: Uuid,
    route_id: Option<Uuid>,
    verify_method: String,
    signature_header: Option<String>,
    timestamp_selector: Option<String>,
    timestamp_tolerance_sec: i32,
    ip_allowlist: Option<Value>,
    body_format: String,
    correlation_selector: Option<String>,
    event_map: Value,
    must_inquire: bool,
    ack_status: i32,
    ack_body_template: Option<String>,
    execution_plane: String,
    profile: Option<CryptoProfile>,
}

impl InboundChannel {
    /// `String(profile?.canonicalizationMode ?? "RAW_BODY")`.
    fn canonicalization_mode(&self) -> String {
        self.profile
            .as_ref()
            .map(|profile| profile.canonicalization_mode.clone())
            .unwrap_or_else(|| "RAW_BODY".to_owned())
    }
}

/// `crypto_profiles` subset used by the inbound verifier.
#[derive(Debug, Clone)]
struct CryptoProfile {
    algorithm: String,
    secret_key_ref: Option<String>,
    secret_key_encoding: String,
    canonicalization_mode: String,
    template_string: Option<String>,
    included_fields: Option<Value>,
    excluded_fields: Option<Value>,
    output_encoding: String,
}

async fn load_channel(
    pool: &PgPool,
    path_token: &str,
) -> Result<Option<InboundChannel>, sqlx::Error> {
    let row = sqlx::query_as::<_, ChannelDbRow>(LOAD_CHANNEL_SQL)
        .bind(path_token)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(into_channel))
}

fn into_channel(row: ChannelDbRow) -> InboundChannel {
    let ChannelDbRow {
        id,
        gateway_version_id,
        route_id,
        gateway_id,
        verify_method,
        signature_header,
        timestamp_selector,
        timestamp_tolerance_sec,
        ip_allowlist,
        body_format,
        correlation_selector,
        event_map,
        must_inquire,
        ack_status,
        ack_body_template,
        execution_plane,
        profile_algorithm,
        profile_secret_key_ref,
        profile_secret_key_encoding,
        profile_canonicalization_mode,
        profile_template_string,
        profile_included_fields,
        profile_excluded_fields,
        profile_output_encoding,
    } = row;
    let profile = profile_algorithm.map(|algorithm| CryptoProfile {
        algorithm,
        secret_key_ref: profile_secret_key_ref,
        secret_key_encoding: profile_secret_key_encoding.unwrap_or_else(|| "UTF8".to_owned()),
        canonicalization_mode: profile_canonicalization_mode
            .unwrap_or_else(|| "RAW_BODY".to_owned()),
        template_string: profile_template_string,
        included_fields: profile_included_fields,
        excluded_fields: profile_excluded_fields,
        output_encoding: profile_output_encoding.unwrap_or_else(|| "HEX_LOWER".to_owned()),
    });
    InboundChannel {
        id,
        gateway_id,
        gateway_version_id,
        route_id,
        verify_method,
        signature_header,
        timestamp_selector,
        timestamp_tolerance_sec,
        ip_allowlist,
        body_format,
        correlation_selector,
        event_map,
        must_inquire,
        ack_status,
        ack_body_template,
        execution_plane,
        profile,
    }
}

/// `gateway.code !== gatewayCode`; a missing gateway is the same 403.
async fn gateway_matches(
    pool: &PgPool,
    channel: &InboundChannel,
    gateway_code: &str,
) -> Result<bool, sqlx::Error> {
    let code: Option<String> = sqlx::query_scalar("SELECT code FROM gateways WHERE id = $1")
        .bind(channel.gateway_id)
        .fetch_optional(pool)
        .await?;
    Ok(code.is_some_and(|code| code == gateway_code))
}

/// `gatewayEnvironment.findFirst({gatewayVersionId, env})` must exist and be enabled.
async fn environment_bound(
    pool: &PgPool,
    channel: &InboundChannel,
    environment: &str,
) -> Result<bool, sqlx::Error> {
    let enabled: Option<bool> = sqlx::query_scalar(
        "SELECT enabled FROM gateway_environments
          WHERE gateway_version_id = $1 AND env = $2::text::\"GatewayEnvironmentType\"",
    )
    .bind(channel.gateway_version_id)
    .bind(environment)
    .fetch_optional(pool)
    .await?;
    Ok(enabled == Some(true))
}

/// `payment_attempts.findFirst({OR: [reference, providerReference, networkReference,
/// gatewayReference]})`, scoped to the callback channel's gateway/version/route/provider
/// classification.
#[derive(Debug, Clone, sqlx::FromRow)]
struct AttemptRefRow {
    id: Uuid,
    env: String,
    credential_set_id: Option<Uuid>,
    match_priority: i32,
}

#[derive(Debug, Clone)]
enum AttemptLookup {
    Found(AttemptRefRow),
    NotFound,
    Ambiguous,
}

/// Correlates a callback reference to one attempt inside the channel binding.
///
/// Scoping rules (CORE-A-05/A14):
/// - the attempt's pinned `gateway_version_id` must be the channel's version and belong to the
///   channel's gateway;
/// - the attempt's pinned route must belong to that same gateway;
/// - the attempt provider classification snapshot must equal the gateway classification;
/// - when several attempts match, the most specific reference column wins deterministically
///   (`reference`, then `provider_reference`, `network_reference`, `gateway_reference`, newest
///   first); two attempts tying at the same priority are rejected as ambiguous instead of guessing.
async fn find_attempt(
    pool: &PgPool,
    channel: &InboundChannel,
    correlation: &str,
) -> Result<AttemptLookup, sqlx::Error> {
    let rows = sqlx::query_as::<_, AttemptRefRow>(
        "SELECT a.id,
                a.env::text AS env,
                a.credential_set_id,
                CASE
                  WHEN a.reference = $1 THEN 0
                  WHEN a.provider_reference = $1 THEN 1
                  WHEN a.network_reference = $1 THEN 2
                  WHEN a.gateway_reference = $1 THEN 3
                  ELSE 4
                END AS match_priority
           FROM payment_attempts a
           JOIN gateway_versions gv ON gv.id = a.gateway_version_id
           JOIN gateways g ON g.id = gv.gateway_id
           JOIN rail_routes rr ON rr.id = a.route_id
          WHERE a.gateway_version_id = $2
            AND gv.gateway_id = $3
            AND g.id = $3
            AND rr.gateway_id = $3
            AND ($4::uuid IS NULL OR a.route_id = $4)
            AND rr.provider_source = a.provider_source
            AND rr.provider_environment = a.provider_environment
            AND a.provider_source = g.provider_source
            AND a.provider_environment = g.provider_environment
            AND (a.reference = $1
                 OR a.provider_reference = $1
                 OR a.network_reference = $1
                 OR a.gateway_reference = $1)
          ORDER BY match_priority ASC, a.created_at DESC, a.id DESC
          LIMIT 2",
    )
    .bind(correlation)
    .bind(channel.gateway_version_id)
    .bind(channel.gateway_id)
    .bind(channel.route_id)
    .fetch_all(pool)
    .await?;
    match rows.as_slice() {
        [] => Ok(AttemptLookup::NotFound),
        [only] => Ok(AttemptLookup::Found(only.clone())),
        [first, second] if first.match_priority == second.match_priority => {
            Ok(AttemptLookup::Ambiguous)
        }
        [first, ..] => Ok(AttemptLookup::Found(first.clone())),
    }
}

async fn verified_event_exists(
    pool: &PgPool,
    channel_id: &Uuid,
    dedupe_key: &str,
) -> Result<bool, sqlx::Error> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM inbound_events
          WHERE channel_id = $1 AND dedupe_key = $2 AND verified = true
          LIMIT 1",
    )
    .bind(channel_id)
    .bind(dedupe_key)
    .fetch_optional(pool)
    .await?;
    Ok(id.is_some())
}

/// `inboundEvent.update({data: {dedupeKey}})`; the caller owns unique-violation handling.
async fn set_dedupe_key(
    pool: &PgPool,
    event_id: Uuid,
    dedupe_key: &str,
) -> Result<u64, sqlx::Error> {
    let result =
        sqlx::query("UPDATE inbound_events SET dedupe_key = $2, updated_at = now() WHERE id = $1")
            .bind(event_id)
            .bind(dedupe_key)
            .execute(pool)
            .await?;
    Ok(result.rows_affected())
}

struct NewInboundEvent<'a> {
    event_id: Uuid,
    channel: &'a InboundChannel,
    environment: &'a str,
    raw_body: &'a [u8],
    stored_headers: Value,
    source_ip: &'a str,
    dedupe_key: &'a str,
}

async fn insert_event(pool: &PgPool, event: &NewInboundEvent<'_>) -> Result<(), sqlx::Error> {
    let capped = &event.raw_body[..event.raw_body.len().min(UNVERIFIED_BODY_STORAGE_CAP)];
    sqlx::query(
        "INSERT INTO inbound_events (
             id, created_at, updated_at, channel_id, gateway_id, env, raw_body_bytes,
             redacted_headers_json, source_ip, verified, verification_error, dedupe_key,
             received_at
         ) VALUES ($1, now(), now(), $2, $3, $4, $5, $6, $7, false, 'VERIFICATION_PENDING',
                   $8, $9)",
    )
    .bind(event.event_id)
    .bind(event.channel.id)
    .bind(event.channel.gateway_id)
    .bind(event.environment)
    .bind(capped.to_vec())
    .bind(event.stored_headers.clone())
    .bind(event.source_ip)
    .bind(event.dedupe_key)
    .bind(Utc::now().naive_utc())
    .execute(pool)
    .await?;
    Ok(())
}

struct FinalEventUpdate<'a> {
    event_id: Uuid,
    verified: bool,
    verification_error: Option<&'a str>,
    processed_at: Option<NaiveDateTime>,
    processing_result: &'a str,
    raw_body: Option<&'a [u8]>,
    dedupe_key: Option<&'a str>,
}

const FINALISE_EVENT_SQL: &str = "UPDATE inbound_events
   SET verified = $2,
       verification_error = $3,
       processed_at = $4,
       processing_result = $5,
       raw_body_bytes = COALESCE($6::bytea, raw_body_bytes),
       updated_at = now()
 WHERE id = $1";

const FINALISE_EVENT_WITH_KEY_SQL: &str = "UPDATE inbound_events
   SET verified = $2,
       verification_error = $3,
       processed_at = $4,
       processing_result = $5,
       raw_body_bytes = COALESCE($6::bytea, raw_body_bytes),
       dedupe_key = $7,
       updated_at = now()
 WHERE id = $1";

async fn finalise_event(pool: &PgPool, update: &FinalEventUpdate<'_>) -> Result<u64, sqlx::Error> {
    let statement = if update.dedupe_key.is_some() {
        FINALISE_EVENT_WITH_KEY_SQL
    } else {
        FINALISE_EVENT_SQL
    };
    let mut query = sqlx::query(statement)
        .bind(update.event_id)
        .bind(update.verified)
        .bind(update.verification_error)
        .bind(update.processed_at)
        .bind(update.processing_result)
        .bind(update.raw_body.map(|bytes| bytes.to_vec()));
    if let Some(key) = update.dedupe_key {
        query = query.bind(key);
    }
    let result = query.execute(pool).await?;
    Ok(result.rows_affected())
}

fn sqlstate_of(error: &sqlx::Error) -> Option<String> {
    match error {
        sqlx::Error::Database(database) => database.code().map(|code| code.into_owned()),
        _ => None,
    }
}

fn is_unique_violation_error(error: &sqlx::Error) -> bool {
    sqlstate_of(error).is_some_and(|state| pg_db::sqlstate::is_unique_violation(&state))
}

// ---------------------------------------------------------------------------------------------
// request context
// ---------------------------------------------------------------------------------------------

/// The `InboundCallbackRequest` of `callbackVerifier.ts`. The bytes cannot round-trip through the
/// JSON port, so the per-request verifier owns them. Deliberately not `Debug`: it carries an
/// attacker-controlled body.
pub(crate) struct InboundRequest {
    pub(crate) raw_body: Vec<u8>,
    pub(crate) headers: BTreeMap<String, String>,
    pub(crate) source_ip: String,
    pub(crate) environment: String,
}

/// Lower-cased request headers; repeated values are joined with `", "` like Node's header object.
fn collect_headers(request: &HttpRequest) -> BTreeMap<String, String> {
    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    for (name, value) in request.headers() {
        let Ok(value) = value.to_str() else {
            continue;
        };
        let key = name.as_str().to_ascii_lowercase();
        headers
            .entry(key)
            .and_modify(|existing| {
                existing.push_str(", ");
                existing.push_str(value);
            })
            .or_insert_with(|| value.to_owned());
    }
    headers
}

/// `storedHeaders` (`checkout.ts:1872-1889`): content type/length plus the verifier's headers.
fn stored_headers_json(
    headers: &BTreeMap<String, String>,
    content_length: usize,
    signature_header: Option<&str>,
    timestamp_selector: Option<&str>,
) -> Value {
    let mut stored = Map::new();
    stored.insert(
        "content-type".to_owned(),
        headers
            .get("content-type")
            .map(|value| Value::String(value.clone()))
            .unwrap_or(Value::Null),
    );
    stored.insert("content-length".to_owned(), Value::from(content_length));
    let mut names: Vec<String> = INBOUND_VERIFIER_HEADERS
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    for configured in [signature_header, timestamp_selector].into_iter().flatten() {
        let key = configured.trim().to_ascii_lowercase();
        if !key.is_empty() && !names.contains(&key) {
            names.push(key);
        }
    }
    for name in names {
        let value = headers
            .get(&name)
            .map(String::as_str)
            .or_else(|| header_value_ci(headers, &name));
        if let Some(value) = value {
            stored.insert(name, Value::String(take_chars(value, 1024)));
        }
    }
    Value::Object(stored)
}

fn take_chars(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
}

// ---------------------------------------------------------------------------------------------
// callback verifier (PrismaCallbackVerifier)
// ---------------------------------------------------------------------------------------------

/// `PrismaCallbackVerifier` for one request.
pub(crate) struct InboundCallbackVerifier {
    pub(crate) pool: PgPool,
    pub(crate) vault: Arc<PgVaultAdapter>,
    pub(crate) request: Arc<InboundRequest>,
}

impl InboundCallbackVerifier {
    async fn verify_request(
        &self,
        channel_token: &str,
        _raw_request: &Value,
    ) -> Result<CallbackVerification, EngineError> {
        let request = &self.request;
        let Some(channel) = load_channel(&self.pool, channel_token)
            .await
            .map_err(|error| verifier_db_error(&error))?
        else {
            return Ok(CallbackVerification::rejected("INBOUND_CHANNEL_UNKNOWN"));
        };

        if channel.execution_plane != request.environment {
            return Ok(CallbackVerification::rejected("INBOUND_PLANE_MISMATCH"));
        }
        if !ip_allowed(&request.source_ip, channel.ip_allowlist.as_ref()) {
            return Ok(CallbackVerification::rejected("INBOUND_IP_NOT_ALLOWED"));
        }

        let payload = parse_payload(&request.raw_body, &channel.body_format);
        let keyed_method =
            channel.verify_method != "IP_ONLY" && channel.verify_method != "NONE_PLUS_INQUIRY";
        let tolerance = channel.timestamp_tolerance_sec;
        let canonicalization = channel.canonicalization_mode();
        let timestamp_parts = read_timestamp_parts(
            &payload,
            &request.headers,
            &channel,
            canonicalization.as_str(),
        );
        let timestamp = timestamp_parts.as_ref().map(|parts| parts.millis);
        let timestamp_required = keyed_method
            && tolerance > 0
            && (channel
                .timestamp_selector
                .as_deref()
                .is_some_and(|selector| !selector.trim().is_empty())
                || canonicalization != "SORTED_KEY_VALUE_AMP");
        if let Some(timestamp) = timestamp {
            if tolerance > 0 {
                let drift_seconds = (now_millis() - timestamp).abs() / 1000.0;
                if drift_seconds > f64::from(tolerance) {
                    return Ok(CallbackVerification::rejected(
                        "INBOUND_TIMESTAMP_OUTSIDE_WINDOW",
                    ));
                }
            }
        } else if timestamp_required {
            // A replay window is configured but no timestamp is available: fail closed. Seeded
            // SORTED_KEY_VALUE_AMP profiles without a configured timestamp header are the
            // documented exception (their manifest carries no timestamp source).
            return Ok(CallbackVerification::rejected("INBOUND_TIMESTAMP_MISSING"));
        }

        let Some(correlation) = read_selector(&payload, channel.correlation_selector.as_deref())
        else {
            return Ok(CallbackVerification::rejected(
                "INBOUND_CORRELATION_MISSING",
            ));
        };
        let attempt = match find_attempt(&self.pool, &channel, &correlation)
            .await
            .map_err(|error| verifier_db_error(&error))?
        {
            AttemptLookup::Found(attempt) => attempt,
            AttemptLookup::NotFound => {
                return Ok(CallbackVerification::rejected("INBOUND_ATTEMPT_UNKNOWN"))
            }
            AttemptLookup::Ambiguous => {
                return Ok(CallbackVerification::rejected("INBOUND_ATTEMPT_AMBIGUOUS"))
            }
        };
        if attempt.env != request.environment {
            return Ok(CallbackVerification::rejected(
                "INBOUND_ENVIRONMENT_MISMATCH",
            ));
        }
        // The attempt's pinned credential set must belong to the channel's gateway and plane
        // before any IP-only / inquiry-only path can finalize it.
        if let Some(reason) = self
            .validate_attempt_credential_binding(&channel, &attempt)
            .await?
        {
            return Ok(CallbackVerification::rejected(reason));
        }

        if channel.verify_method == "IP_ONLY" {
            // An IP-only channel with no allowlist would accept every source: fail closed.
            if allowlist_entries(channel.ip_allowlist.as_ref()).is_empty() {
                return Ok(CallbackVerification::rejected(
                    "INBOUND_IP_ALLOWLIST_MISSING",
                ));
            }
            return Ok(verified_inquiry_only(
                attempt.id,
                "IP_ONLY_REQUIRES_INQUIRY",
            ));
        }
        if channel.verify_method == "NONE_PLUS_INQUIRY" {
            return Ok(verified_inquiry_only(
                attempt.id,
                "UNSIGNED_REQUIRES_INQUIRY",
            ));
        }

        let Some(signature) = read_signature(&request.headers, channel.signature_header.as_deref())
        else {
            return Ok(CallbackVerification::rejected("INBOUND_SIGNATURE_MISSING"));
        };
        let secret_key_ref = channel
            .profile
            .as_ref()
            .and_then(|profile| profile.secret_key_ref.as_deref())
            .filter(|value| !value.is_empty());
        let resolved = match self
            .resolve_bound_secrets(&channel, &attempt, secret_key_ref)
            .await?
        {
            Ok(resolved) => resolved,
            Err(reason) => return Ok(CallbackVerification::rejected(reason)),
        };
        if resolved.entries.is_empty() {
            return Ok(CallbackVerification::rejected("INBOUND_CREDENTIAL_MISSING"));
        }
        let verified = resolved.entries.iter().any(|secret| {
            verify_with_secret_at(
                channel.profile.as_ref(),
                secret,
                &payload,
                &request.raw_body,
                timestamp,
                timestamp_parts
                    .as_ref()
                    .map(|parts| parts.signed_text.as_str()),
                &signature,
            )
        });
        if !verified {
            return Ok(CallbackVerification::rejected("INBOUND_SIGNATURE_INVALID"));
        }

        // The derived facts are authoritative: the raw payload may only fill the gaps, it may
        // never overwrite the mapped status, amount or currency.
        let mut evidence = match &payload {
            Value::Object(fields) => fields.clone(),
            _ => Map::new(),
        };
        evidence.insert(
            "status".to_owned(),
            Value::String(derive_status(&payload, &channel.event_map)),
        );
        evidence.insert("reference".to_owned(), Value::String(correlation));
        if let Some(amount) = derive_amount(&payload) {
            evidence.insert("amount".to_owned(), Value::String(amount));
        }
        if let Some(currency) = derive_currency(&payload) {
            evidence.insert("currency".to_owned(), Value::String(currency));
        }
        evidence.insert(
            "environment".to_owned(),
            Value::String(request.environment.clone()),
        );

        Ok(CallbackVerification {
            verified: true,
            attempt_id: Some(attempt.id.to_string()),
            evidence,
            // Safer default: when the channel does not say, ask the gateway. A merchant-owned
            // credential set can be signed by the merchant itself, so it also forces an inquiry.
            must_inquire: resolved.merchant_owned || channel.must_inquire,
            duplicate: false,
            reason: None,
        })
    }

    /// Validates that the attempt's credential set belongs to the channel gateway/environment.
    async fn validate_attempt_credential_binding(
        &self,
        channel: &InboundChannel,
        attempt: &AttemptRefRow,
    ) -> Result<Option<&'static str>, EngineError> {
        let Some(credential_set_id) = attempt.credential_set_id else {
            return Ok(Some("INBOUND_CREDENTIAL_MISSING"));
        };
        let row = sqlx::query_as::<_, CredentialBindingRow>(
            "SELECT gateway_id, env::text AS env FROM credential_sets WHERE id = $1",
        )
        .bind(credential_set_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| verifier_db_error(&error))?;
        let Some(row) = row else {
            return Ok(Some("INBOUND_CREDENTIAL_MISSING"));
        };
        if row.gateway_id != channel.gateway_id
            || !row.env.eq_ignore_ascii_case(&channel.execution_plane)
        {
            return Ok(Some("INBOUND_CREDENTIAL_BINDING_MISMATCH"));
        }
        if let Some(route_id) = channel.route_id {
            let route: Option<(Uuid, Uuid)> = sqlx::query_as(
                "SELECT gateway_id, credential_set_id FROM rail_routes WHERE id = $1",
            )
            .bind(route_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| verifier_db_error(&error))?;
            let Some((route_gateway_id, _)) = route else {
                return Ok(Some("INBOUND_ROUTE_MISSING"));
            };
            if route_gateway_id != channel.gateway_id {
                return Ok(Some("INBOUND_ROUTE_GATEWAY_MISMATCH"));
            }
        }
        Ok(None)
    }

    /// Resolves verification secrets from the channel-bound credential sets: the channel route's
    /// credential set (when the channel names a route) and the attempt's pinned set. Every set
    /// must belong to the channel's gateway and plane; a cross-gateway credential set is rejected.
    async fn resolve_bound_secrets(
        &self,
        channel: &InboundChannel,
        attempt: &AttemptRefRow,
        secret_key_ref: Option<&str>,
    ) -> Result<Result<ResolvedSecrets, &'static str>, EngineError> {
        let Some(attempt_credential_set_id) = attempt.credential_set_id else {
            return Ok(Err("INBOUND_CREDENTIAL_MISSING"));
        };
        let mut candidate_ids = vec![attempt_credential_set_id];
        if let Some(route_id) = channel.route_id {
            let route: Option<(Uuid, Uuid)> = sqlx::query_as(
                "SELECT gateway_id, credential_set_id FROM rail_routes WHERE id = $1",
            )
            .bind(route_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| verifier_db_error(&error))?;
            let Some((route_gateway_id, route_credential_set_id)) = route else {
                return Ok(Err("INBOUND_ROUTE_MISSING"));
            };
            if route_gateway_id != channel.gateway_id {
                return Ok(Err("INBOUND_ROUTE_GATEWAY_MISMATCH"));
            }
            if route_credential_set_id != attempt_credential_set_id {
                candidate_ids.push(route_credential_set_id);
            }
        }
        let mut resolved = ResolvedSecrets::default();
        for credential_set_id in candidate_ids {
            let row = sqlx::query_as::<_, CredentialSetRow>(
                "SELECT gateway_id, env::text AS env, entries_ciphertext,
                        owner_type::text AS owner_type
                   FROM credential_sets
                  WHERE id = $1",
            )
            .bind(credential_set_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| verifier_db_error(&error))?;
            let Some(row) = row else {
                return Ok(Err("INBOUND_CREDENTIAL_MISSING"));
            };
            if row.gateway_id != channel.gateway_id
                || !row.env.eq_ignore_ascii_case(&channel.execution_plane)
            {
                return Ok(Err("INBOUND_CREDENTIAL_BINDING_MISMATCH"));
            }
            let entries = match row.entries_ciphertext {
                Value::Array(entries) => entries,
                _ => Vec::new(),
            };
            if row.owner_type == "MERCHANT" {
                resolved.merchant_owned = true;
            }
            for entry in entries {
                let Value::Object(entry) = entry else {
                    continue;
                };
                let Some(key) = entry.get("key").and_then(Value::as_str) else {
                    continue;
                };
                if secret_key_ref.is_some_and(|wanted| !secret_key_matches(key, wanted)) {
                    continue;
                }
                let Some(value) = entry.get("value").and_then(Value::as_str) else {
                    continue;
                };
                let is_secret = entry
                    .get("isSecret")
                    .or_else(|| entry.get("is_secret"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let plaintext = if is_secret {
                    match self.vault.open_with(value, CREDENTIAL_SET_KEY) {
                        Ok(plaintext) => plaintext,
                        // A credential the vault cannot open never verifies a callback.
                        Err(_) => continue,
                    }
                } else {
                    value.to_owned()
                };
                if !resolved.entries.contains(&plaintext) {
                    resolved.entries.push(plaintext);
                }
            }
        }
        Ok(Ok(resolved))
    }
}

#[derive(Clone, sqlx::FromRow)]
struct CredentialBindingRow {
    gateway_id: Uuid,
    env: String,
}

/// Deliberately not `Debug`: the value is encrypted credential material.
#[derive(Clone, sqlx::FromRow)]
struct CredentialSetRow {
    gateway_id: Uuid,
    env: String,
    entries_ciphertext: Value,
    owner_type: String,
}

/// Deliberately not `Debug`: `entries` holds decrypted credential values.
#[derive(Default)]
struct ResolvedSecrets {
    entries: Vec<String>,
    merchant_owned: bool,
}

/// Normalizes a credential key reference (`CREDENTIAL.webhook_secret`) or a credential entry key
/// (`webhook_secret`, `webhookSecret`, `PublicKey`, ...) so manifest-style references match the
/// runtime entry keys case- and underscore-insensitively.
fn normalize_secret_key(value: &str) -> String {
    const PREFIX: &str = "CREDENTIAL.";
    let trimmed = value.trim();
    let without_prefix = if trimmed
        .as_bytes()
        .get(..PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(PREFIX.as_bytes()))
    {
        &trimmed[PREFIX.len()..]
    } else {
        trimmed
    };
    let mut normalized = String::with_capacity(without_prefix.len());
    for character in without_prefix.chars() {
        if character.is_ascii_alphanumeric() {
            normalized.push(character.to_ascii_lowercase());
        }
    }
    normalized
}

fn secret_key_matches(entry_key: &str, wanted_ref: &str) -> bool {
    entry_key == wanted_ref || normalize_secret_key(entry_key) == normalize_secret_key(wanted_ref)
}

fn verified_inquiry_only(attempt_id: Uuid, reason: &str) -> CallbackVerification {
    CallbackVerification {
        verified: true,
        attempt_id: Some(attempt_id.to_string()),
        evidence: Map::new(),
        must_inquire: true,
        duplicate: false,
        reason: Some(reason.to_owned()),
    }
}

/// The `CallbackVerifier` port. `async-trait` is not a dependency of `core-rs`, so the expansion is
/// written out (`Pin<Box<dyn Future + Send>>` with the three input lifetimes).
impl CallbackVerifier for InboundCallbackVerifier {
    fn verify<'a, 'b, 'c, 'async_trait>(
        &'a self,
        channel: &'b str,
        raw_request: &'c Value,
    ) -> Pin<
        Box<dyn Future<Output = Result<CallbackVerification, EngineError>> + Send + 'async_trait>,
    >
    where
        'a: 'async_trait,
        'b: 'async_trait,
        'c: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { self.verify_request(channel, raw_request).await })
    }
}

/// The verifier's own database failure: the SQLSTATE travels in `details` so the route's transient
/// classification still sees it (the engine does not forward the sqlx error itself).
fn verifier_db_error(error: &sqlx::Error) -> EngineError {
    let mut engine = EngineError::with_code(
        500,
        "DATABASE_ERROR",
        format!("The inbound callback could not be read: {error}"),
    );
    if let Some(sqlstate) = sqlstate_of(error) {
        engine = engine.with_details(json!({ "sqlstate": sqlstate }));
    }
    engine
}

// ---------------------------------------------------------------------------------------------
// crypto verification helpers (pure)
// ---------------------------------------------------------------------------------------------

/// `verifyWithSecret`: only keyed (HMAC) or asymmetric (RSA) methods may verify a callback.
#[cfg_attr(not(test), allow(dead_code))]
fn verify_with_secret(
    profile: Option<&CryptoProfile>,
    secret_value: &str,
    payload: &Value,
    raw_body: &[u8],
    timestamp: Option<f64>,
    signature: &str,
) -> bool {
    let signed_timestamp = timestamp.map(js_number_to_string);
    verify_with_secret_at(
        profile,
        secret_value,
        payload,
        raw_body,
        timestamp,
        signed_timestamp.as_deref(),
        signature,
    )
}

/// Same as [`verify_with_secret`], with the exact timestamp text the signer covered (webhook
/// headers are unix seconds while freshness math works in milliseconds).
fn verify_with_secret_at(
    profile: Option<&CryptoProfile>,
    secret_value: &str,
    payload: &Value,
    raw_body: &[u8],
    timestamp: Option<f64>,
    signed_timestamp: Option<&str>,
    signature: &str,
) -> bool {
    let algorithm = profile
        .map(|profile| profile.algorithm.as_str())
        .unwrap_or("HMAC_SHA256");
    // An unkeyed digest proves nothing: anyone can compute it.
    if !matches!(algorithm, "HMAC_SHA256" | "HMAC_SHA512" | "RSA_SHA256") {
        return false;
    }
    let Some(canonical) =
        canonical_string_at(profile, payload, raw_body, timestamp, signed_timestamp)
    else {
        return false;
    };
    let output = output_encoding(profile);
    if algorithm == "RSA_SHA256" {
        let encoding = if output == OutputEncoding::Base64 {
            OutputEncoding::Base64
        } else {
            OutputEncoding::HexLower
        };
        return rsa_sha256_verify(
            secret_value.as_bytes(),
            canonical.as_bytes(),
            signature,
            encoding,
        )
        .unwrap_or(false);
    }
    let Ok(key) = decode_key(secret_value, key_encoding(profile)) else {
        return false;
    };
    let digest = if algorithm == "HMAC_SHA512" {
        hmac_sha512(&key, canonical.as_bytes())
    } else {
        hmac_sha256(&key, canonical.as_bytes())
    };
    let expected = encode_output(&digest, output);
    timing_safe_string_equal(expected.as_bytes(), signature.as_bytes())
}

/// `canonicalString`: the signer's canonicalisation, including the template and field filters.
#[cfg_attr(not(test), allow(dead_code))]
fn canonical_string(
    profile: Option<&CryptoProfile>,
    payload: &Value,
    raw_body: &[u8],
    timestamp: Option<f64>,
) -> Option<String> {
    let signed_timestamp = timestamp.map(js_number_to_string);
    canonical_string_at(
        profile,
        payload,
        raw_body,
        timestamp,
        signed_timestamp.as_deref(),
    )
}

fn canonical_string_at(
    profile: Option<&CryptoProfile>,
    payload: &Value,
    raw_body: &[u8],
    timestamp: Option<f64>,
    signed_timestamp: Option<&str>,
) -> Option<String> {
    let mode = profile
        .map(|profile| profile.canonicalization_mode.as_str())
        .and_then(CanonicalizationMode::parse)
        .unwrap_or(CanonicalizationMode::RawBody);
    let signed_timestamp = signed_timestamp
        .map(str::to_owned)
        .or_else(|| timestamp.map(js_number_to_string));
    let input = CanonicalizationInput {
        fields: match payload {
            Value::Object(fields) => fields.clone(),
            _ => Map::new(),
        },
        raw_body: Some(raw_body.to_vec()),
        timestamp: signed_timestamp,
        included_fields: profile.and_then(|profile| string_list(profile.included_fields.as_ref())),
        excluded_fields: profile.and_then(|profile| string_list(profile.excluded_fields.as_ref())),
        template_string: profile.and_then(|profile| profile.template_string.clone()),
        value_separator: None,
    };
    canonicalize(mode, &input).ok()
}

fn key_encoding(profile: Option<&CryptoProfile>) -> KeyEncoding {
    match profile
        .map(|profile| profile.secret_key_encoding.as_str())
        .unwrap_or("UTF8")
    {
        "UTF8" => KeyEncoding::Utf8,
        "HEX" => KeyEncoding::Hex,
        _ => KeyEncoding::Base64,
    }
}

fn output_encoding(profile: Option<&CryptoProfile>) -> OutputEncoding {
    match profile
        .map(|profile| profile.output_encoding.as_str())
        .unwrap_or("HEX_LOWER")
    {
        "BASE64" => OutputEncoding::Base64,
        "HEX_UPPER" => OutputEncoding::HexUpper,
        _ => OutputEncoding::HexLower,
    }
}

fn string_list(value: Option<&Value>) -> Option<Vec<String>> {
    value
        .and_then(Value::as_array)
        .map(|items| items.iter().map(js_string).collect())
}

// ---------------------------------------------------------------------------------------------
// payload helpers (pure)
// ---------------------------------------------------------------------------------------------

/// `parsePayload`: FORM is `URLSearchParams`, XML is `{raw}`, JSON falls back to `{raw}`.
fn parse_payload(raw_body: &[u8], format: &str) -> Value {
    if raw_body.is_empty() {
        return Value::Object(Map::new());
    }
    if format == "FORM" {
        let mut fields = Map::new();
        for (key, value) in url::form_urlencoded::parse(raw_body) {
            fields.insert(key.into_owned(), Value::String(value.into_owned()));
        }
        return Value::Object(fields);
    }
    let text = String::from_utf8_lossy(raw_body).into_owned();
    if format == "XML" {
        return json!({ "raw": text });
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(mut value) => {
            normalize_js_numbers(&mut value);
            value
        }
        Err(_) => json!({ "raw": text }),
    }
}

/// Integral floats become integers so `pg-crypto`'s canonical values match `String(value)`.
fn normalize_js_numbers(value: &mut Value) {
    if value.is_number() {
        let is_integer = value.as_i64().is_some() || value.as_u64().is_some();
        let replacement = if is_integer {
            None
        } else {
            value.as_f64().and_then(|float| {
                let normalisable =
                    is_integral_float(float) && float.abs() < 9_007_199_254_740_992.0;
                normalisable.then(|| Value::from(float as i64))
            })
        };
        if let Some(replacement) = replacement {
            *value = replacement;
        }
        return;
    }
    match value {
        Value::Array(items) => {
            for item in items {
                normalize_js_numbers(item);
            }
        }
        Value::Object(fields) => {
            for item in fields.values_mut() {
                normalize_js_numbers(item);
            }
        }
        _ => {}
    }
}

/// JavaScript `String(value)` for a JSON value.
fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number
            .as_f64()
            .map_or_else(|| number.to_string(), js_number_to_string),
        Value::String(text) => text.clone(),
        // `Array.prototype.toString()` joins with "," and renders null/undefined as "".
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// `readSelector`: strings (non-empty) and finite numbers, otherwise null.
fn read_selector(payload: &Value, selector: Option<&str>) -> Option<String> {
    let selector = selector?;
    let mut cursor = payload;
    for segment in selector.split('.') {
        cursor = match cursor {
            Value::Object(fields) => fields.get(segment)?,
            Value::Array(items) => items.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    match cursor {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Number(number) => number
            .as_f64()
            .filter(|value| value.is_finite())
            .map(js_number_to_string),
        _ => None,
    }
}

/// `extractCorrelation`: JSON only, dot path, strings only (a number is not a reference).
fn extract_correlation(raw_body: &[u8], selector: Option<&str>) -> Option<String> {
    if raw_body.is_empty() {
        return None;
    }
    let payload: Value = serde_json::from_slice(raw_body).ok()?;
    let selector = selector?;
    let mut cursor = &payload;
    for segment in selector.split('.') {
        cursor = match cursor {
            Value::Object(fields) => fields.get(segment)?,
            Value::Array(items) => items.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    match cursor {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

/// `readSignature`.
fn read_signature(
    headers: &BTreeMap<String, String>,
    signature_header: Option<&str>,
) -> Option<String> {
    let candidates: Vec<String> = match signature_header.filter(|name| !name.is_empty()) {
        Some(name) => vec![name.to_ascii_lowercase()],
        None => DEFAULT_SIGNATURE_HEADERS
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
    };
    for name in candidates {
        let value = headers
            .get(&name)
            .or_else(|| headers.get(&name.to_ascii_uppercase()));
        if let Some(value) = value {
            if !value.is_empty() {
                return Some(value.trim().to_owned());
            }
        }
    }
    None
}

/// Case-insensitive header lookup for verifier headers.
fn header_value_ci<'a>(headers: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
    headers
        .get(name)
        .or_else(|| {
            headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value)
        })
        .map(String::as_str)
}

struct ParsedTimestamp {
    /// Milliseconds since the Unix epoch, used for the replay window.
    millis: f64,
    /// Exact timestamp token covered by the signature (`TIMESTAMP_DOT_RAW_BODY`).
    signed_text: String,
}

/// `readTimestamp`: reads the signed timestamp field or the channel's configured timestamp header
/// (case-insensitively) plus the legacy common-header fallback.
fn read_timestamp_parts(
    payload: &Value,
    headers: &BTreeMap<String, String>,
    channel: &InboundChannel,
    canonicalization: &str,
) -> Option<ParsedTimestamp> {
    let selector = channel
        .timestamp_selector
        .as_deref()
        .map(str::trim)
        .filter(|selector| !selector.is_empty());
    let from_payload = read_selector(payload, selector);
    let from_selector_header = if from_payload.is_none() {
        selector
            .and_then(|name| header_value_ci(headers, name))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    } else {
        None
    };
    let from_common_header = if canonicalization == "TIMESTAMP_DOT_RAW_BODY" {
        header_value_ci(headers, "x-timestamp")
            .or_else(|| header_value_ci(headers, "x-gateway-timestamp"))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    } else {
        None
    };
    let raw = from_payload
        .or(from_selector_header)
        .or(from_common_header)?;
    let signed_text = raw.trim().to_owned();
    if let Some(numeric) = js_number(&raw) {
        if numeric.is_finite() {
            return Some(ParsedTimestamp {
                millis: if numeric > 1_000_000_000_000.0 {
                    numeric
                } else {
                    numeric * 1000.0
                },
                signed_text,
            });
        }
    }
    parse_js_date(&raw).map(|millis| ParsedTimestamp {
        millis: millis as f64,
        signed_text,
    })
}

#[cfg_attr(not(test), allow(dead_code))]
fn read_timestamp(
    payload: &Value,
    headers: &BTreeMap<String, String>,
    channel: &InboundChannel,
    canonicalization: &str,
) -> Option<f64> {
    read_timestamp_parts(payload, headers, channel, canonicalization).map(|parts| parts.millis)
}

fn now_millis() -> f64 {
    Utc::now().timestamp_millis() as f64
}

/// The `Date.parse` subset gateways use: RFC 3339, then the common zone-less forms as UTC.
fn parse_js_date(raw: &str) -> Option<i64> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(raw) {
        return Some(parsed.timestamp_millis());
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(raw, format) {
            return Some(parsed.and_utc().timestamp_millis());
        }
    }
    if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        return date
            .and_hms_opt(0, 0, 0)
            .map(|value| value.and_utc().timestamp_millis());
    }
    None
}

/// `isIpAllowed` + CIDR matching for IPv4 and IPv6 (exact entries and `network/prefix`).
fn ip_allowed(source_ip: &str, allowlist: Option<&Value>) -> bool {
    let entries = allowlist_entries(allowlist);
    if entries.is_empty() {
        return true;
    }
    let source = normalize_ip_text(source_ip);
    entries.iter().any(|entry| {
        let entry = entry.trim();
        if entry.is_empty() {
            return false;
        }
        if entry == source_ip.trim() {
            return true;
        }
        if let (Some(source_addr), Ok(entry_addr)) = (source, entry.parse::<std::net::IpAddr>()) {
            if normalize_ip(entry_addr) == source_addr {
                return true;
            }
        }
        cidr_contains(source, entry)
    })
}

fn allowlist_entries(allowlist: Option<&Value>) -> Vec<String> {
    match allowlist {
        Some(Value::Array(items)) => items
            .iter()
            .map(js_string)
            .filter(|entry| !entry.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn normalize_ip(address: std::net::IpAddr) -> std::net::IpAddr {
    match address {
        std::net::IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(std::net::IpAddr::V4)
            .unwrap_or(std::net::IpAddr::V6(v6)),
        other => other,
    }
}

fn normalize_ip_text(value: &str) -> Option<std::net::IpAddr> {
    value
        .trim()
        .trim_matches(['[', ']'])
        .parse::<std::net::IpAddr>()
        .ok()
        .map(normalize_ip)
}

fn cidr_contains(source: Option<std::net::IpAddr>, entry: &str) -> bool {
    let Some((network_text, prefix_text)) = entry.split_once('/') else {
        return false;
    };
    let Ok(prefix) = prefix_text.trim().parse::<u32>() else {
        return false;
    };
    let Ok(network_addr) = network_text
        .trim()
        .trim_matches(['[', ']'])
        .parse::<std::net::IpAddr>()
    else {
        return false;
    };
    let network = normalize_ip(network_addr);
    let Some(source) = source else {
        return false;
    };
    match (source, network) {
        (std::net::IpAddr::V4(source), std::net::IpAddr::V4(network)) => {
            if prefix > 32 {
                return false;
            }
            if prefix == 0 {
                return true;
            }
            let mask = u32::MAX << (32 - prefix);
            (u32::from(source) & mask) == (u32::from(network) & mask)
        }
        (std::net::IpAddr::V6(source), std::net::IpAddr::V6(network)) => {
            if prefix > 128 {
                return false;
            }
            if prefix == 0 {
                return true;
            }
            let mask = u128::MAX << (128 - prefix);
            (u128::from(source) & mask) == (u128::from(network) & mask)
        }
        _ => false,
    }
}

/// A finite float with no fractional part (`10.0` and `-0.0` are integral).
fn is_integral_float(value: f64) -> bool {
    value.is_finite() && value.trunc().to_bits() == value.to_bits()
}

/// `deriveStatus` (`channel.eventMap`, then the upper-cased key, else the raw value).
fn derive_status(payload: &Value, event_map: &Value) -> String {
    let fields = payload.as_object();
    let raw = fields.and_then(|fields| {
        ["status", "result", "ActionCode", "action"]
            .iter()
            .filter_map(|key| fields.get(*key))
            .find(|value| !value.is_null())
    });
    let Some(raw) = raw else {
        // No status in the payload is NOT a success signal.
        return "UNKNOWN".to_owned();
    };
    let key = js_string(raw);
    let upper = key.to_uppercase();
    let mapped = event_map
        .get(key.as_str())
        .and_then(Value::as_str)
        .or_else(|| event_map.get(upper.as_str()).and_then(Value::as_str));
    if let Some(mapped) = mapped {
        return mapped.to_owned();
    }
    key
}

fn derive_amount(payload: &Value) -> Option<String> {
    let fields = payload.as_object()?;
    ["amount", "settled_amount", "total_charged_amount"]
        .iter()
        .filter_map(|key| fields.get(*key))
        .find(|value| !value.is_null())
        .map(js_string)
}

fn derive_currency(payload: &Value) -> Option<String> {
    let fields = payload.as_object()?;
    ["currency", "Currency"]
        .iter()
        .filter_map(|key| fields.get(*key))
        .find(|value| !value.is_null())
        .map(js_string)
}

/// `renderTemplate`: `/\{\{\s*([A-Za-z0-9_.]+)\s*\}\}/g`, missing values become the empty string.
fn render_template(template: &str, values: &[(&str, &str)]) -> String {
    let chars: Vec<char> = template.chars().collect();
    let mut output = String::with_capacity(template.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '{' && chars.get(index + 1) == Some(&'{') {
            let mut cursor = index + 2;
            while cursor < chars.len() && chars[cursor].is_whitespace() {
                cursor += 1;
            }
            let key_start = cursor;
            while cursor < chars.len()
                && (chars[cursor].is_ascii_alphanumeric()
                    || chars[cursor] == '_'
                    || chars[cursor] == '.')
            {
                cursor += 1;
            }
            let key_end = cursor;
            let mut closing = cursor;
            while closing < chars.len() && chars[closing].is_whitespace() {
                closing += 1;
            }
            if key_end > key_start
                && chars.get(closing) == Some(&'}')
                && chars.get(closing + 1) == Some(&'}')
            {
                let key: String = chars[key_start..key_end].iter().collect();
                if let Some(entry) = values.iter().find(|entry| entry.0 == key.as_str()) {
                    output.push_str(entry.1);
                }
                index = closing + 2;
                continue;
            }
        }
        output.push(chars[index]);
        index += 1;
    }
    output
}

/// `sha256(channelId + ":" + base64(rawBody))` in hex — the canonical dedupe key.
fn dedupe_key(channel_id: &Uuid, raw_body: &[u8]) -> String {
    sha256_hex(format!("{channel_id}:{}", base64_encode(raw_body)).as_bytes())
}

/// `sha256(channelId + ":pending:" + randomUUID())` in hex — the unverified row's key.
fn pending_dedupe_key(channel_id: &Uuid, random_uuid: &str) -> String {
    sha256_hex(format!("{channel_id}:pending:{random_uuid}").as_bytes())
}

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard padded base64 (`Buffer#toString("base64")`); `base64` is not a `core-rs` dependency.
fn base64_encode(input: &[u8]) -> String {
    let mut output = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let first = chunk.first().copied().unwrap_or(0);
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        output.push(BASE64_ALPHABET[(first >> 2) as usize] as char);
        output.push(BASE64_ALPHABET[(((first & 0b11) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            output
                .push(BASE64_ALPHABET[(((second & 0b1111) << 2) | (third >> 6)) as usize] as char);
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(BASE64_ALPHABET[(third & 0b11_1111) as usize] as char);
        } else {
            output.push('=');
        }
    }
    output
}

// ---------------------------------------------------------------------------------------------
// failure classification (callbackInboundHandler.ts)
// ---------------------------------------------------------------------------------------------

const TRANSIENT_PRISMA_CODES: [&str; 7] = [
    "P1001", "P1002", "P1008", "P1017", "P2024", "P2028", "P2034",
];
const TRANSIENT_ERROR_NAMES: [&str; 2] = [
    "PrismaClientInitializationError",
    "PrismaClientRustPanicError",
];
const TRANSIENT_HTTP_STATUSES: [u16; 3] = [502, 503, 504];
const NETWORK_ERROR_CODES: [&str; 11] = [
    "ECONNREFUSED",
    "ECONNRESET",
    "ECONNABORTED",
    "ETIMEDOUT",
    "EPIPE",
    "EHOSTUNREACH",
    "ENETUNREACH",
    "EAI_AGAIN",
    "ENOTFOUND",
    "UND_ERR_CONNECT_TIMEOUT",
    "UND_ERR_SOCKET",
];
const TRANSIENT_MESSAGE: [&str; 9] = [
    "can't reach database server",
    "timed out fetching a new connection",
    "connection terminated",
    "connection refused",
    "server closed the connection",
    "too many clients",
    "databasenotreachable",
    "sockettimeout",
    "transactionwriteconflict",
];
/// PostgreSQL condition names that sqlx prints in `error returned from database: …` while its
/// SQLSTATE (`40P01`, `40001`, `55P03`, `57014`) is not forwarded by the flow adapters. The TS
/// classifier retries these through the SQLSTATE regex, so the intent is preserved.
const RUST_TRANSIENT_MESSAGE: [&str; 4] = [
    "deadlock detected",
    "could not serialize access",
    "canceling statement due to statement timeout",
    "canceling statement due to lock timeout",
];
const FAILURE_CAUSE_DEPTH: usize = 4;

/// The `{code,name,statusCode,message,kind,cause}` shape the TS predicate reads.
#[derive(Debug, Clone, Default)]
struct CallbackFailure {
    code: Option<String>,
    name: Option<String>,
    status_code: Option<u16>,
    message: Option<String>,
    kind: Option<String>,
    sqlstate: Option<String>,
    cause: Option<Box<CallbackFailure>>,
}

impl CallbackFailure {
    fn from_engine_error(error: &EngineError) -> Self {
        Self {
            code: Some(error.code.clone()),
            status_code: Some(error.status),
            message: Some(error.message.clone()),
            sqlstate: error
                .details
                .as_ref()
                .and_then(|details| details.get("sqlstate"))
                .and_then(Value::as_str)
                .map(str::to_owned),
            ..Self::default()
        }
    }
}

/// `inboundRouteFailureOutcome`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct InboundFailureOutcome {
    retry_later: bool,
    verification_error: String,
    processing_result: &'static str,
}

fn inbound_route_failure_outcome(error: &EngineError) -> InboundFailureOutcome {
    inbound_failure_outcome(&CallbackFailure::from_engine_error(error))
}

fn inbound_failure_outcome(failure: &CallbackFailure) -> InboundFailureOutcome {
    if !is_transient_callback_failure(failure) {
        return InboundFailureOutcome {
            retry_later: false,
            verification_error: rejection_code(failure).to_owned(),
            processing_result: "REJECTED",
        };
    }
    let label = failure
        .code
        .as_deref()
        .filter(|code| !code.is_empty())
        .or_else(|| failure.name.as_deref().filter(|name| !name.is_empty()))
        .unwrap_or("ERROR");
    InboundFailureOutcome {
        retry_later: true,
        verification_error: take_chars(&format!("RETRYABLE:{label}"), 200),
        processing_result: "RETRY_PENDING",
    }
}

fn rejection_code(failure: &CallbackFailure) -> &str {
    failure
        .code
        .as_deref()
        .filter(|code| !code.is_empty())
        .unwrap_or("CALLBACK_VERIFICATION_FAILED")
}

fn is_transient_callback_failure(failure: &CallbackFailure) -> bool {
    let mut current = Some(failure);
    for _ in 0..FAILURE_CAUSE_DEPTH {
        let Some(item) = current else {
            return false;
        };
        if is_transient_one(item) {
            return true;
        }
        current = item.cause.as_deref();
    }
    false
}

fn is_transient_one(failure: &CallbackFailure) -> bool {
    if let Some(name) = failure.name.as_deref() {
        if TRANSIENT_ERROR_NAMES.contains(&name) {
            return true;
        }
    }
    if let Some(code) = failure.code.as_deref() {
        if TRANSIENT_PRISMA_CODES.contains(&code)
            || NETWORK_ERROR_CODES.contains(&code)
            || is_transient_sqlstate(code)
        {
            return true;
        }
    }
    if let Some(kind) = failure.kind.as_deref() {
        if is_transient_message(kind) {
            return true;
        }
    }
    if let Some(status) = failure.status_code {
        if TRANSIENT_HTTP_STATUSES.contains(&status) {
            return true;
        }
    }
    if let Some(sqlstate) = failure.sqlstate.as_deref() {
        if is_transient_sqlstate(sqlstate) {
            return true;
        }
    }
    failure.message.as_deref().is_some_and(is_transient_message)
}

/// `^(08|53|57)[0-9A-Z]{3}$|^(40001|40P01|55P03)$`.
fn is_transient_sqlstate(value: &str) -> bool {
    if matches!(value, "40001" | "40P01" | "55P03") {
        return true;
    }
    let bytes = value.as_bytes();
    bytes.len() == 5
        && (bytes.starts_with(b"08") || bytes.starts_with(b"53") || bytes.starts_with(b"57"))
        && bytes[2..]
            .iter()
            .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase())
}

fn is_transient_message(message: &str) -> bool {
    let lowered = message.to_ascii_lowercase();
    TRANSIENT_MESSAGE
        .iter()
        .chain(RUST_TRANSIENT_MESSAGE.iter())
        .any(|needle| lowered.contains(needle))
}

// ---------------------------------------------------------------------------------------------
// engine wiring
// ---------------------------------------------------------------------------------------------

/// Build the per-request engine from the shared checkout ports, adding the callback verifier.
///
/// `callback_inbox` stays `None` exactly like the TS production engine; the route's
/// `inbound_events` claim is the single-writer guard.
async fn build_engine(
    checkout: &CheckoutPorts,
    attempt: Option<&Attempt>,
    verifier: Arc<InboundCallbackVerifier>,
) -> Result<RailEngine, EngineError> {
    let mut egress: Arc<dyn EgressPort> = Arc::new(UnavailableEgress);
    let mut credentials: Option<Arc<dyn CredentialResolver>> = None;
    let mut executor_options = None;
    let mut outbound_policy = None;
    if let Some(attempt) = attempt {
        match checkout.egress.bind(attempt).await {
            Ok(bound) => {
                let bound = Arc::new(bound);
                let port: Arc<dyn EgressPort> = bound.clone();
                let resolver: Arc<dyn CredentialResolver> = bound;
                egress = port;
                credentials = Some(resolver);
            }
            Err(error) => {
                // The pinned outbound configuration is missing or unreadable. Verification and
                // finalisation do not need it; an inquiry step reports a retryable failure.
                tracing::warn!(
                    code = %error.code,
                    "inbound callback: the pinned outbound configuration is unavailable"
                );
            }
        }
        let identity = super::service::attempt_provider_identity(&checkout.pool, &attempt.id)
            .await
            .map_err(|error| {
                EngineError::with_code(
                    error.status,
                    "PROVIDER_IDENTITY_UNAVAILABLE",
                    format!("{}: {}", error.code, error.message),
                )
            })?;
        executor_options = Some(checkout.step_executor_options());
        outbound_policy = Some(checkout.outbound_policy(&identity));
    }
    let callback_verifier: Arc<dyn CallbackVerifier> = verifier;
    let executor = StepExecutor::new(egress, checkout.clock.clone(), checkout.rng.clone())
        .with_options(executor_options.unwrap_or_default());
    let executor = match outbound_policy {
        Some(policy) => executor.with_outbound_policy(policy),
        None => executor,
    };
    Ok(RailEngine::new(RailEngineOptions {
        store: checkout.store.clone(),
        slots: checkout.slots.clone(),
        flow: checkout.flow.clone(),
        executor: Arc::new(executor),
        clock: checkout.clock.clone(),
        vault: Some(checkout.vault.clone()),
        ledger: Some(checkout.ledger.clone()),
        credentials,
        transition_sink: Some(checkout.transitions.clone()),
        callback_verifier: Some(callback_verifier),
        callback_inbox: None,
        reconciliation: Some(checkout.reconciliation_port()),
        cases: Some(checkout.cases.clone()),
        reporting: Some(checkout.reporting_port()),
        pan_field_names: vec![
            "cardNumber".to_owned(),
            "pan".to_owned(),
            "card_number".to_owned(),
        ],
    }))
}

// ---------------------------------------------------------------------------------------------
// stored-event retry (InboundInboxWorker)
// ---------------------------------------------------------------------------------------------

/// The fields of one stored `inbound_events` row the callback verifier needs.
pub(crate) struct StoredInboundEvent {
    pub(crate) event_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) environment: String,
    pub(crate) raw_body: Vec<u8>,
    pub(crate) headers: std::collections::BTreeMap<String, String>,
    pub(crate) source_ip: String,
    pub(crate) attempt_id: Option<Uuid>,
}

/// The outcome of re-verifying one stored callback.
pub(crate) enum StoredInboundResult {
    /// The callback verified and the engine applied it.
    Processed(String),
    /// A transient failure: the inbox retries with its backoff.
    Retryable(String),
    /// A definitive rejection: the inbox marks the event failed (and escalates).
    Failed(String),
}

/// Re-runs the real callback verification for a persisted event (`createCallbackInboundHandler`).
///
/// The HTTP ingress does this inline and leaves `processed_at` NULL only for a transient failure;
/// this function is that retry. It reuses [`InboundCallbackVerifier`] and [`build_engine`] rather
/// than duplicating the signature/provenance rules, and records `verified`/`verification_error` on
/// the row before the inbox marks its processing result.
pub(crate) async fn retry_stored_inbound(
    checkout: &CheckoutPorts,
    pool: &PgPool,
    event: &StoredInboundEvent,
) -> StoredInboundResult {
    let path_token: Option<String> = match sqlx::query_scalar(
        "SELECT path_token FROM confirmation_channels WHERE id = $1::uuid",
    )
    .bind(event.channel_id)
    .fetch_optional(pool)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            return StoredInboundResult::Retryable(format!("inbound channel read: {error}"));
        }
    };
    let Some(path_token) = path_token else {
        return StoredInboundResult::Failed("INBOUND_CHANNEL_UNKNOWN".to_owned());
    };
    let Some(channel) = load_channel(pool, &path_token).await.ok().flatten() else {
        return StoredInboundResult::Retryable("INBOUND_CHANNEL_UNREADABLE".to_owned());
    };
    if !matches!(
        environment_bound(pool, &channel, &event.environment).await,
        Ok(true)
    ) {
        return StoredInboundResult::Failed("INBOUND_ENVIRONMENT_NOT_BOUND".to_owned());
    }
    let attempt = match event.attempt_id {
        Some(id) => checkout.load_attempt(&id.to_string()).await.ok().flatten(),
        None => None,
    };
    let verifier = Arc::new(InboundCallbackVerifier {
        pool: pool.clone(),
        vault: checkout.vault.clone(),
        request: Arc::new(InboundRequest {
            raw_body: event.raw_body.clone(),
            headers: event.headers.clone(),
            source_ip: event.source_ip.clone(),
            environment: event.environment.clone(),
        }),
    });
    let engine = match build_engine(checkout, attempt.as_ref(), verifier).await {
        Ok(engine) => engine,
        Err(error) => {
            let outcome = inbound_route_failure_outcome(&error);
            let _ = sqlx::query(
                "UPDATE inbound_events
                    SET verified = false, verification_error = $2, updated_at = now()
                  WHERE id = $1::uuid",
            )
            .bind(event.event_id)
            .bind(&outcome.verification_error)
            .execute(pool)
            .await;
            return if outcome.retry_later {
                StoredInboundResult::Retryable(outcome.processing_result.to_owned())
            } else {
                StoredInboundResult::Failed(outcome.processing_result.to_owned())
            };
        }
    };
    match engine
        .verify_callback(
            &path_token,
            &json!({ "environment": event.environment.clone() }),
        )
        .await
    {
        Ok(result) => {
            let _ = sqlx::query(
                "UPDATE inbound_events
                    SET verified = true, verification_error = NULL,
                        attempt_id = COALESCE(attempt_id, $2), updated_at = now()
                  WHERE id = $1::uuid",
            )
            .bind(event.event_id)
            .bind(event.attempt_id)
            .execute(pool)
            .await;
            StoredInboundResult::Processed(result.status.as_str().to_owned())
        }
        Err(error) => {
            let outcome = inbound_route_failure_outcome(&error);
            let _ = sqlx::query(
                "UPDATE inbound_events
                    SET verified = false, verification_error = $2, updated_at = now()
                  WHERE id = $1::uuid",
            )
            .bind(event.event_id)
            .bind(&outcome.verification_error)
            .execute(pool)
            .await;
            if outcome.retry_later {
                StoredInboundResult::Retryable(outcome.processing_result.to_owned())
            } else {
                StoredInboundResult::Failed(outcome.processing_result.to_owned())
            }
        }
    }
}

/// Stand-in executor for an attempt with no pinned outbound configuration.
struct UnavailableEgress;

impl EgressPort for UnavailableEgress {
    fn send<'a, 'async_trait>(
        &'a self,
        _request: EgressRequest,
    ) -> Pin<Box<dyn Future<Output = Result<EgressResponse, EgressError>> + Send + 'async_trait>>
    where
        'a: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { Err(EgressError::transport(UNAVAILABLE_EGRESS_MESSAGE)) })
    }
}

// ---------------------------------------------------------------------------------------------
// tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use pg_http::RateClass;

    fn profile(mode: &str) -> CryptoProfile {
        CryptoProfile {
            algorithm: "HMAC_SHA256".to_owned(),
            secret_key_ref: None,
            secret_key_encoding: "UTF8".to_owned(),
            canonicalization_mode: mode.to_owned(),
            template_string: None,
            included_fields: None,
            excluded_fields: None,
            output_encoding: "HEX_LOWER".to_owned(),
        }
    }

    #[test]
    fn the_route_is_a_raw_checkout_post_at_the_ts_limit() {
        let routes = routes();
        assert_eq!(routes.len(), 1);
        let route = &routes[0];
        assert_eq!(route.policy.method, "POST");
        assert_eq!(route.policy.path, INBOUND_PATH);
        assert_eq!(route.policy.channel, Channel::Checkout);
        assert_eq!(route.policy.authn, Authn::None);
        assert_eq!(route.guard, PrincipalGuard::None);
        assert_eq!(route.policy.rate_class, RateClass::Default);
        assert_eq!(
            route.policy.body,
            BodyRule::Raw {
                limit: 25 * 1024 * 1024
            }
        );
        assert_eq!(
            route.policy.ts_origin,
            "core-back/api/internal/checkout.ts:1820"
        );
    }

    #[test]
    fn base64_matches_rfc4648_vectors() {
        let cases: Vec<(&[u8], &str)> = vec![
            (b"", ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
            (b"foobar", "Zm9vYmFy"),
            (&[0_u8, 255, 254, 128], "AP/+gA=="),
        ];
        for (input, expected) in cases {
            assert_eq!(base64_encode(input), expected);
        }
    }

    #[test]
    fn dedupe_keys_are_sha256_hex_of_the_documented_preimage() {
        let channel = Uuid::parse_str("018f0f7e-0000-7000-8000-000000000001").expect("uuid");
        let key = dedupe_key(&channel, b"{\"status\":\"SUCCESS\"}");
        assert_eq!(key.len(), 64);
        assert!(key.chars().all(|character| character.is_ascii_hexdigit()));
        assert_eq!(
            key,
            sha256_hex(
                format!("{channel}:{}", base64_encode(b"{\"status\":\"SUCCESS\"}")).as_bytes()
            )
        );

        let pending = pending_dedupe_key(&channel, "3f2504e0-4f89-41d3-9a0c-0305e82c3301");
        assert_eq!(
            pending,
            sha256_hex(
                format!("{channel}:pending:3f2504e0-4f89-41d3-9a0c-0305e82c3301").as_bytes()
            )
        );
    }

    #[test]
    fn form_and_xml_payloads_follow_the_ts_parser() {
        let form = parse_payload(b"a=1&b=two+words&a=3", "FORM");
        assert_eq!(form["a"], "3");
        assert_eq!(form["b"], "two words");

        let xml = parse_payload(b"<ok/>", "XML");
        assert_eq!(xml["raw"], "<ok/>");

        let invalid = parse_payload(b"not json", "JSON");
        assert_eq!(invalid["raw"], "not json");

        let empty = parse_payload(b"", "FORM");
        assert_eq!(empty, json!({}));
    }

    #[test]
    fn integral_json_numbers_are_normalised_for_canonicalisation() {
        let payload = parse_payload(br#"{"amount":10.0,"nested":{"flag":1.0}}"#, "JSON");
        assert_eq!(payload["amount"], json!(10));
        assert_eq!(payload["nested"]["flag"], json!(1));
        assert_eq!(js_string(&payload["amount"]), "10");
        // JSON.parse("10") and JSON.parse("10.0") are the same number in JS.
        let rendered = canonical_string(
            Some(&CryptoProfile {
                canonicalization_mode: "JSON_CANONICAL".to_owned(),
                ..profile("JSON_CANONICAL")
            }),
            &payload,
            b"",
            None,
        )
        .expect("canonical");
        assert_eq!(rendered, r#"{"amount":10,"nested":{"flag":1}}"#);
    }

    #[test]
    fn selectors_read_strings_and_numbers_but_not_objects() {
        let payload = json!({"reference": "REF-1", "meta": {"id": 7}, "empty": ""});
        assert_eq!(
            read_selector(&payload, Some("reference")),
            Some("REF-1".to_owned())
        );
        assert_eq!(
            read_selector(&payload, Some("meta.id")),
            Some("7".to_owned())
        );
        assert_eq!(read_selector(&payload, Some("empty")), None);
        assert_eq!(read_selector(&payload, Some("meta")), None);
        assert_eq!(read_selector(&payload, None), None);
        assert_eq!(read_selector(&payload, Some("missing.deep")), None);

        // extractCorrelation is JSON-only and drops numeric references.
        assert_eq!(
            extract_correlation(br#"{"data":{"reference":"REF-2"}}"#, Some("data.reference")),
            Some("REF-2".to_owned())
        );
        assert_eq!(
            extract_correlation(br#"{"reference":42}"#, Some("reference")),
            None
        );
        assert_eq!(extract_correlation(b"", Some("reference")), None);
        assert_eq!(extract_correlation(b"nope", Some("reference")), None);
    }

    #[test]
    fn ip_allowlist_matches_exact_and_cidr_entries() {
        let list = json!(["203.0.113.7", "198.51.100.0/24", "bad/entry"]);
        assert!(ip_allowed("203.0.113.7", Some(&list)));
        assert!(ip_allowed("198.51.100.42", Some(&list)));
        assert!(!ip_allowed("198.51.101.42", Some(&list)));
        assert!(!ip_allowed("2001:db8::1", Some(&list)));
        assert!(ip_allowed("203.0.113.9", None));
        assert!(ip_allowed("203.0.113.9", Some(&json!([]))));
        // `/0` matches every IPv4 address; `/33` matches nothing.
        let source = normalize_ip_text("8.8.8.8");
        assert!(cidr_contains(source, "0.0.0.0/0"));
        assert!(!cidr_contains(source, "0.0.0.0/33"));
        assert!(cidr_contains(source, "8.8.8.8/32"));
        assert!(!cidr_contains(source, "8.8.8.0"));
    }

    #[test]
    fn timestamps_use_signed_fields_and_the_replay_window() {
        let channel = InboundChannel {
            id: Uuid::nil(),
            gateway_id: Uuid::nil(),
            gateway_version_id: Uuid::nil(),
            route_id: None,
            verify_method: "HMAC_BODY".to_owned(),
            signature_header: None,
            timestamp_selector: Some("ts".to_owned()),
            timestamp_tolerance_sec: 300,
            ip_allowlist: None,
            body_format: "JSON".to_owned(),
            correlation_selector: Some("reference".to_owned()),
            event_map: json!({}),
            must_inquire: false,
            ack_status: 200,
            ack_body_template: None,
            execution_plane: "LIVE".to_owned(),
            profile: Some(profile("TIMESTAMP_DOT_RAW_BODY")),
        };
        let payload = json!({"ts": 1_700_000_000, "reference": "R-1"});
        assert_eq!(
            read_timestamp(
                &payload,
                &BTreeMap::new(),
                &channel,
                "TIMESTAMP_DOT_RAW_BODY"
            )
            .map(|value| value as i64),
            Some(1_700_000_000_000_i64)
        );
        // A millisecond value is used as-is.
        let millis = json!({"ts": 1_700_000_000_123_i64});
        assert_eq!(
            read_timestamp(
                &millis,
                &BTreeMap::new(),
                &channel,
                "TIMESTAMP_DOT_RAW_BODY"
            )
            .map(|value| value as i64),
            Some(1_700_000_000_123_i64)
        );
        // A header timestamp only counts when the canonical string embeds it.
        let mut headers = BTreeMap::new();
        headers.insert("x-timestamp".to_owned(), "1700000000".to_owned());
        let no_selector = InboundChannel {
            timestamp_selector: None,
            ..channel.clone()
        };
        assert_eq!(
            read_timestamp(&json!({}), &headers, &no_selector, "TIMESTAMP_DOT_RAW_BODY")
                .map(|value| value as i64),
            Some(1_700_000_000_000_i64)
        );
        assert_eq!(
            read_timestamp(&json!({}), &headers, &no_selector, "RAW_BODY"),
            None
        );
        assert_eq!(
            read_timestamp(&json!({}), &BTreeMap::new(), &no_selector, "RAW_BODY"),
            None
        );
    }

    #[test]
    fn credential_secret_references_match_manifest_and_runtime_aliases() {
        for (entry, wanted) in [
            ("webhook_secret", "CREDENTIAL.webhook_secret"),
            ("webhookSecret", "CREDENTIAL.webhook_secret"),
            ("publicKey", "CREDENTIAL.publicKey"),
            ("PublicKey", "CREDENTIAL.publicKey"),
            ("public_key", "CREDENTIAL.publicKey"),
            ("privateKey", "CREDENTIAL.PrivateKey"),
            ("secret", "CREDENTIAL.secret"),
            ("secret", "secret"),
        ] {
            assert!(secret_key_matches(entry, wanted), "{entry} vs {wanted}");
        }
        assert!(!secret_key_matches(
            "api_secret",
            "CREDENTIAL.webhook_secret"
        ));
        assert_eq!(
            normalize_secret_key("CREDENTIAL.webhook_secret"),
            "webhooksecret"
        );
        assert_eq!(normalize_secret_key("credential.publicKey"), "publickey");
    }

    #[test]
    fn timestamp_headers_use_the_channel_selector_case_insensitively() {
        let mut channel = InboundChannel {
            id: Uuid::nil(),
            gateway_id: Uuid::nil(),
            gateway_version_id: Uuid::nil(),
            route_id: None,
            verify_method: "HMAC_BODY".to_owned(),
            signature_header: Some("X-DPay-Signature".to_owned()),
            timestamp_selector: Some("X-DPay-Timestamp".to_owned()),
            timestamp_tolerance_sec: 300,
            ip_allowlist: None,
            body_format: "JSON".to_owned(),
            correlation_selector: Some("reference".to_owned()),
            event_map: json!({}),
            must_inquire: false,
            ack_status: 200,
            ack_body_template: None,
            execution_plane: "SANDBOX".to_owned(),
            profile: Some(profile("TIMESTAMP_DOT_RAW_BODY")),
        };
        let mut headers = BTreeMap::new();
        headers.insert("x-dpay-timestamp".to_owned(), "1765939200".to_owned());
        let parts = read_timestamp_parts(&json!({}), &headers, &channel, "TIMESTAMP_DOT_RAW_BODY")
            .expect("selector header timestamp");
        assert_eq!(parts.millis as i64, 1_765_939_200_000_i64);
        assert_eq!(parts.signed_text, "1765939200");
        assert_eq!(
            read_timestamp(&json!({}), &headers, &channel, "TIMESTAMP_DOT_RAW_BODY")
                .map(|value| value as i64),
            Some(1_765_939_200_000_i64)
        );

        // Header names are matched case-insensitively and selector headers count for sorted
        // key/value profiles too.
        channel.timestamp_selector = Some("timestamp".to_owned());
        channel.profile = Some(profile("SORTED_KEY_VALUE_AMP"));
        let mut mixed_headers = BTreeMap::new();
        mixed_headers.insert("Timestamp".to_owned(), "1765939200".to_owned());
        let sorted =
            read_timestamp_parts(&json!({}), &mixed_headers, &channel, "SORTED_KEY_VALUE_AMP")
                .expect("mixed-case selector header");
        assert_eq!(sorted.millis as i64, 1_765_939_200_000_i64);

        // A payload timestamp still wins over the header.
        let payload_parts = read_timestamp_parts(
            &json!({ "timestamp": "1700000000" }),
            &mixed_headers,
            &channel,
            "SORTED_KEY_VALUE_AMP",
        )
        .expect("payload timestamp");
        assert_eq!(payload_parts.signed_text, "1700000000");

        // No selector and a non-timestamp canonicalisation keeps ignoring arbitrary headers.
        channel.timestamp_selector = None;
        channel.profile = Some(profile("RAW_BODY"));
        assert_eq!(
            read_timestamp(&json!({}), &mixed_headers, &channel, "RAW_BODY"),
            None
        );
        assert_eq!(
            read_timestamp(&json!({}), &BTreeMap::new(), &channel, "RAW_BODY"),
            None
        );
    }

    fn generated_rsa_pem_pair() -> (String, String) {
        use std::io::Write as _;
        use std::process::{Command, Stdio};
        let generated = Command::new("openssl")
            .args([
                "genpkey",
                "-algorithm",
                "RSA",
                "-pkeyopt",
                "rsa_keygen_bits:2048",
            ])
            .output()
            .expect("openssl genpkey");
        assert!(generated.status.success(), "openssl genpkey failed");
        let private = String::from_utf8(generated.stdout).expect("private pem");
        let mut child = Command::new("openssl")
            .args(["pkey", "-pubout"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("openssl pkey");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(private.as_bytes())
            .expect("write private pem");
        let output = child.wait_with_output().expect("openssl pkey output");
        assert!(output.status.success(), "openssl pkey failed");
        let public = String::from_utf8(output.stdout).expect("public pem");
        (private, public)
    }

    #[test]
    fn seeded_webhook_profiles_verify_with_resolved_secrets_and_algorithms() {
        let payload = json!({
            "event": "payment.paid",
            "reference": "REF-1",
            "provider_reference": "FK-1",
            "network_reference": null,
            "amount": "10.0000",
            "currency": "LYD",
            "status": "PAID"
        });
        let raw_body = payload.to_string().into_bytes();
        let secret = "derived-webhook-secret";

        // edfali: HMAC_SHA256 / SORTED_VALUES_HASH / HEX_UPPER.
        let edfali = CryptoProfile {
            algorithm: "HMAC_SHA256".to_owned(),
            secret_key_encoding: "UTF8".to_owned(),
            canonicalization_mode: "SORTED_VALUES_HASH".to_owned(),
            output_encoding: "HEX_UPPER".to_owned(),
            ..profile("SORTED_VALUES_HASH")
        };
        let canonical =
            canonical_string(Some(&edfali), &payload, &raw_body, None).expect("edfali canonical");
        let signature = encode_output(
            &hmac_sha256(secret.as_bytes(), canonical.as_bytes()),
            OutputEncoding::HexUpper,
        );
        assert!(verify_with_secret(
            Some(&edfali),
            secret,
            &payload,
            &raw_body,
            None,
            &signature
        ));
        assert!(!verify_with_secret(
            Some(&edfali),
            "wrong-secret",
            &payload,
            &raw_body,
            None,
            &signature
        ));

        // dpay: TIMESTAMP_DOT_RAW_BODY where the header carries unix seconds and the freshness
        // check works in milliseconds.
        let dpay = CryptoProfile {
            algorithm: "HMAC_SHA256".to_owned(),
            canonicalization_mode: "TIMESTAMP_DOT_RAW_BODY".to_owned(),
            output_encoding: "HEX_LOWER".to_owned(),
            ..profile("TIMESTAMP_DOT_RAW_BODY")
        };
        let timestamp = "1765939200";
        let canonical = format!("{timestamp}.{}", String::from_utf8_lossy(&raw_body));
        let signature = encode_output(
            &hmac_sha256(secret.as_bytes(), canonical.as_bytes()),
            OutputEncoding::HexLower,
        );
        assert!(verify_with_secret_at(
            Some(&dpay),
            secret,
            &payload,
            &raw_body,
            Some(1_765_939_200_000.0),
            Some(timestamp),
            &signature
        ));

        // moamalat: SORTED_KEY_VALUE_AMP includes null fields as empty values.
        let moamalat = CryptoProfile {
            algorithm: "HMAC_SHA256".to_owned(),
            canonicalization_mode: "SORTED_KEY_VALUE_AMP".to_owned(),
            output_encoding: "HEX_LOWER".to_owned(),
            ..profile("SORTED_KEY_VALUE_AMP")
        };
        let canonical = canonical_string(Some(&moamalat), &payload, &raw_body, None)
            .expect("moamalat canonical");
        assert!(canonical.contains("network_reference="), "{canonical}");
        let signature = encode_output(
            &hmac_sha256(secret.as_bytes(), canonical.as_bytes()),
            OutputEncoding::HexLower,
        );
        assert!(verify_with_secret(
            Some(&moamalat),
            secret,
            &payload,
            &raw_body,
            None,
            &signature
        ));

        // evo_pay: RSA_SHA256 / JSON_CANONICAL / BASE64 verified with a public PEM.
        let (private_pem, public_pem) = generated_rsa_pem_pair();
        let evo = CryptoProfile {
            algorithm: "RSA_SHA256".to_owned(),
            canonicalization_mode: "JSON_CANONICAL".to_owned(),
            output_encoding: "BASE64".to_owned(),
            ..profile("JSON_CANONICAL")
        };
        let canonical =
            canonical_string(Some(&evo), &payload, &raw_body, None).expect("evo canonical");
        let signature = pg_crypto::rsa_sha256_sign(
            private_pem.as_bytes(),
            canonical.as_bytes(),
            OutputEncoding::Base64,
        )
        .expect("rsa sign");
        assert!(verify_with_secret_at(
            Some(&evo),
            &public_pem,
            &payload,
            &raw_body,
            None,
            None,
            &signature
        ));
        assert!(!verify_with_secret_at(
            Some(&evo),
            &public_pem,
            &json!({"tampered": true}),
            &raw_body,
            None,
            None,
            &signature
        ));
    }

    #[test]
    fn hmac_sha256_matches_rfc4231_vectors() {
        // Case 2: UTF-8 key.
        let utf8 = profile("RAW_BODY");
        assert!(verify_with_secret(
            Some(&utf8),
            "Jefe",
            &json!({}),
            b"what do ya want for nothing?",
            None,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
        ));
        assert!(!verify_with_secret(
            Some(&utf8),
            "Jefe",
            &json!({}),
            b"what do ya want for nothing?",
            None,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3844",
        ));

        // Case 1: 20 bytes of 0x0b, hex key encoding.
        let hex = CryptoProfile {
            secret_key_encoding: "HEX".to_owned(),
            ..profile("RAW_BODY")
        };
        assert!(verify_with_secret(
            Some(&hex),
            "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b",
            &json!({}),
            b"Hi There",
            None,
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7",
        ));

        // Case 2 with HMAC-SHA512.
        let sha512 = CryptoProfile {
            algorithm: "HMAC_SHA512".to_owned(),
            ..profile("RAW_BODY")
        };
        assert!(verify_with_secret(
            Some(&sha512),
            "Jefe",
            &json!({}),
            b"what do ya want for nothing?",
            None,
            "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737",
        ));
    }

    #[test]
    fn only_keyed_algorithms_verify_and_bad_keys_fail_closed() {
        let unkeyed = CryptoProfile {
            algorithm: "SHA256".to_owned(),
            ..profile("RAW_BODY")
        };
        assert!(!verify_with_secret(
            Some(&unkeyed),
            "",
            &json!({}),
            b"body",
            None,
            "ignored",
        ));
        let broken_hex = CryptoProfile {
            secret_key_encoding: "HEX".to_owned(),
            ..profile("RAW_BODY")
        };
        assert!(!verify_with_secret(
            Some(&broken_hex),
            "not-hex",
            &json!({}),
            b"body",
            None,
            "00",
        ));
        // HEX_UPPER output is accepted by comparing the encoded digest.
        let upper = CryptoProfile {
            output_encoding: "HEX_UPPER".to_owned(),
            ..profile("RAW_BODY")
        };
        assert!(verify_with_secret(
            Some(&upper),
            "Jefe",
            &json!({}),
            b"what do ya want for nothing?",
            None,
            "5BDCC146BF60754E6A042426089575C75A003F089D2739839DEC58B964EC3843",
        ));
    }

    #[test]
    fn declarative_canonicalisation_modes_are_wired_to_the_profile() {
        let payload = json!({"b": 2, "a": "x", "C": null});
        assert_eq!(
            canonical_string(Some(&profile("SORTED_KEY_VALUE_AMP")), &payload, b"", None),
            Some("C=&a=x&b=2".to_owned())
        );
        assert_eq!(
            canonical_string(Some(&profile("RAW_BODY")), &payload, b"{\"raw\":1}", None),
            Some("{\"raw\":1}".to_owned())
        );
        assert_eq!(
            canonical_string(
                Some(&profile("TIMESTAMP_DOT_RAW_BODY")),
                &payload,
                b"body",
                Some(1_700_000_000_000.0)
            ),
            Some("1700000000000.body".to_owned())
        );
        // Timestamp-dot-raw-body without a timestamp cannot be canonicalised.
        assert_eq!(
            canonical_string(
                Some(&profile("TIMESTAMP_DOT_RAW_BODY")),
                &payload,
                b"body",
                None
            ),
            None
        );
        // Template and include/exclude recipes come from the profile.
        let template = CryptoProfile {
            canonicalization_mode: "TEMPLATE_STRING".to_owned(),
            template_string: Some("{{a}}-{b}".to_owned()),
            included_fields: Some(json!(["a", "b"])),
            ..profile("TEMPLATE_STRING")
        };
        assert_eq!(
            canonical_string(Some(&template), &payload, b"", None),
            Some("x-2".to_owned())
        );
        let excluded = CryptoProfile {
            canonicalization_mode: "SORTED_VALUES_HASH".to_owned(),
            excluded_fields: Some(json!(["hashed"])),
            ..profile("SORTED_VALUES_HASH")
        };
        assert_eq!(
            canonical_string(
                Some(&excluded),
                &json!({"hashed": "h", "a": "x"}),
                b"",
                None
            ),
            Some("x".to_owned())
        );
    }

    #[test]
    fn signature_headers_follow_the_channel_then_the_defaults() {
        let mut headers = BTreeMap::new();
        headers.insert("x-signature".to_owned(), "  sig-1 ".to_owned());
        headers.insert("x-custom-signature".to_owned(), "sig-2".to_owned());
        assert_eq!(read_signature(&headers, None), Some("sig-1".to_owned()));
        assert_eq!(
            read_signature(&headers, Some("X-Custom-Signature")),
            Some("sig-2".to_owned())
        );
        assert_eq!(read_signature(&headers, Some("x-absent")), None);
        // An empty configured header name is falsy in TS and falls back to the defaults.
        assert_eq!(read_signature(&headers, Some("")), Some("sig-1".to_owned()));
        let mut empty = BTreeMap::new();
        empty.insert("x-signature".to_owned(), String::new());
        empty.insert("signature".to_owned(), "sig-3".to_owned());
        assert_eq!(read_signature(&empty, None), Some("sig-3".to_owned()));
    }

    #[test]
    fn derived_evidence_uses_the_event_map_and_never_a_missing_status() {
        let event_map = json!({"SUCCESS": "SUCCEEDED", "failed": "FAILED"});
        assert_eq!(
            derive_status(&json!({"status": "success"}), &event_map),
            "SUCCEEDED"
        );
        assert_eq!(
            derive_status(&json!({"result": "FAILED"}), &event_map),
            "FAILED"
        );
        assert_eq!(
            derive_status(&json!({"ActionCode": "SALE"}), &event_map),
            "SALE"
        );
        assert_eq!(
            derive_status(&json!({"action": null}), &event_map),
            "UNKNOWN"
        );
        assert_eq!(derive_status(&json!({}), &event_map), "UNKNOWN");
        assert_eq!(
            derive_amount(&json!({"settled_amount": 10.5})),
            Some("10.5".to_owned())
        );
        assert_eq!(derive_amount(&json!({"amount": null})), None);
        assert_eq!(
            derive_currency(&json!({"Currency": "LYD"})),
            Some("LYD".to_owned())
        );
        assert_eq!(derive_currency(&json!({})), None);
    }

    #[test]
    fn the_ack_template_renders_only_known_placeholders() {
        let values = [
            ("dedupeKey", "abc"),
            ("eventId", "evt-1"),
            ("attemptId", ""),
        ];
        assert_eq!(render_template("OK {{dedupeKey}}", &values), "OK abc");
        assert_eq!(
            render_template("{{  eventId  }}|{{attemptId}}|{{missing}}", &values),
            "evt-1||"
        );
        assert_eq!(
            render_template("no placeholders", &values),
            "no placeholders"
        );
        assert_eq!(render_template("{{bad key}}", &values), "{{bad key}}");
        assert_eq!(render_template("{{", &values), "{{");
    }

    #[test]
    fn transient_failures_are_retried_and_verdicts_are_not() {
        let rejected = EngineError::with_code(
            401,
            "CALLBACK_VERIFICATION_FAILED",
            "INBOUND_SIGNATURE_INVALID",
        );
        let outcome = inbound_route_failure_outcome(&rejected);
        assert!(!outcome.retry_later);
        assert_eq!(outcome.verification_error, "CALLBACK_VERIFICATION_FAILED");
        assert_eq!(outcome.processing_result, "REJECTED");

        let ours = EngineError::with_code(503, "UPSTREAM_UNAVAILABLE", "try later");
        let outcome = inbound_route_failure_outcome(&ours);
        assert!(outcome.retry_later);
        assert_eq!(outcome.verification_error, "RETRYABLE:UPSTREAM_UNAVAILABLE");
        assert_eq!(outcome.processing_result, "RETRY_PENDING");

        let sqlstate = EngineError::with_code(500, "DATABASE_ERROR", "write failed")
            .with_details(json!({"sqlstate": "40P01"}));
        assert!(inbound_route_failure_outcome(&sqlstate).retry_later);

        let network = EngineError::with_code(
            500,
            "DATABASE_ERROR",
            "error returned from database: connection refused",
        );
        assert!(inbound_route_failure_outcome(&network).retry_later);

        let data =
            EngineError::with_code(500, "DATABASE_ERROR", "invalid input syntax for type uuid");
        assert!(!inbound_route_failure_outcome(&data).retry_later);

        let deadlock = EngineError::with_code(
            500,
            "DATABASE_ERROR",
            "error returned from database: deadlock detected",
        );
        assert!(inbound_route_failure_outcome(&deadlock).retry_later);

        // The classification follows `cause` up to four levels.
        let mut deepest = CallbackFailure {
            code: Some("40P01".to_owned()),
            ..CallbackFailure::default()
        };
        for _ in 0..3 {
            deepest = CallbackFailure {
                cause: Some(Box::new(deepest)),
                ..CallbackFailure::default()
            };
        }
        assert!(is_transient_callback_failure(&deepest));
        let too_deep = CallbackFailure {
            cause: Some(Box::new(CallbackFailure {
                cause: Some(Box::new(CallbackFailure {
                    cause: Some(Box::new(CallbackFailure {
                        cause: Some(Box::new(CallbackFailure {
                            code: Some("40P01".to_owned()),
                            ..CallbackFailure::default()
                        })),
                        ..CallbackFailure::default()
                    })),
                    ..CallbackFailure::default()
                })),
                ..CallbackFailure::default()
            })),
            ..CallbackFailure::default()
        };
        assert!(!is_transient_callback_failure(&too_deep));
    }

    #[test]
    fn transient_sqlstate_matches_the_ts_regex() {
        for value in ["08006", "53300", "57P01", "40001", "40P01", "55P03"] {
            assert!(is_transient_sqlstate(value), "{value}");
        }
        for value in ["23505", "08", "0800", "0800a", "40002", "XX000", ""] {
            assert!(!is_transient_sqlstate(value), "{value}");
        }
    }

    #[test]
    fn stored_headers_cap_values_and_keep_the_verifier_fields() {
        let mut headers = BTreeMap::new();
        headers.insert("content-type".to_owned(), "application/json".to_owned());
        headers.insert("x-signature".to_owned(), "a".repeat(2000));
        headers.insert("x-custom".to_owned(), "sig".to_owned());
        headers.insert("x-dpay-timestamp".to_owned(), "1765939200".to_owned());
        let stored = stored_headers_json(&headers, 42, Some("X-Custom"), Some("X-DPay-Timestamp"));
        assert_eq!(stored["content-type"], "application/json");
        assert_eq!(stored["content-length"], 42);
        assert_eq!(stored["x-signature"].as_str().map(str::len), Some(1024));
        assert_eq!(stored["x-custom"], "sig");
        assert_eq!(stored["x-dpay-timestamp"], "1765939200");
        assert!(stored.get("x-timestamp").is_none());

        let mut absent = BTreeMap::new();
        absent.insert("content-length".to_owned(), "999".to_owned());
        let stored = stored_headers_json(&absent, 7, None, None);
        assert_eq!(stored["content-type"], Value::Null);
        assert_eq!(stored["content-length"], 7);
    }

    #[test]
    fn ip_allowlist_matches_ipv4_and_ipv6_cidrs_and_exact_entries() {
        let allow_v4 = Some(json!(["10.0.0.0/8"]));
        assert!(ip_allowed("10.1.2.3", allow_v4.as_ref()));
        assert!(!ip_allowed("11.0.0.1", allow_v4.as_ref()));
        assert!(!ip_allowed("::1", allow_v4.as_ref()));
        // `::/0` matches every IPv6 address but never an IPv4 address.
        let allow_v6_any = Some(json!(["::/0"]));
        assert!(ip_allowed("2001:db8::1", allow_v6_any.as_ref()));
        assert!(ip_allowed("::1", allow_v6_any.as_ref()));
        assert!(!ip_allowed("10.1.2.3", allow_v6_any.as_ref()));
        // 0.0.0.0/0 matches any IPv4 address but no IPv6 address.
        let allow_v4_any = Some(json!(["0.0.0.0/0"]));
        assert!(ip_allowed("203.0.113.7", allow_v4_any.as_ref()));
        assert!(!ip_allowed("2001:db8::1", allow_v4_any.as_ref()));
        // IPv6 prefix and exact IPv6 entry.
        let allow_v6 = Some(json!(["2001:db8::/32", "::1"]));
        assert!(ip_allowed("2001:db8:1::5", allow_v6.as_ref()));
        assert!(!ip_allowed("2001:db9::1", allow_v6.as_ref()));
        assert!(ip_allowed("0:0:0:0:0:0:0:1", allow_v6.as_ref()));
        // IPv4-mapped IPv6 source matches the IPv4 CIDR.
        assert!(ip_allowed("::ffff:10.1.2.3", allow_v4.as_ref()));
        // An empty allowlist allows everything (non-IP_ONLY channels).
        assert!(ip_allowed("203.0.113.7", None));
        // Invalid entries never match.
        let invalid = Some(json!(["not-an-ip/24", "10.0.0.0/99"]));
        assert!(!ip_allowed("10.0.0.1", invalid.as_ref()));
    }

    #[tokio::test]
    async fn scoped_correlation_binding_and_ip_only_wrong_gateway_are_enforced() {
        use sqlx::postgres::PgConnectOptions;
        use std::str::FromStr;

        let base = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| "postgresql://postgres@127.0.0.1:55434/postgres".to_owned());
        let admin_options = match PgConnectOptions::from_str(&base) {
            Ok(options) => options,
            Err(_) => {
                eprintln!("SKIP: invalid test database URL");
                return;
            }
        };
        let admin = match sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(std::time::Duration::from_secs(3))
            .connect_with(admin_options)
            .await
        {
            Ok(pool) => pool,
            Err(error) => {
                eprintln!("SKIP: PostgreSQL is unreachable at {base}: {error}");
                return;
            }
        };
        let suffix = &Uuid::new_v4().simple().to_string()[..10];
        let schema = format!("inbound_test_{suffix}");
        let create = format!("CREATE SCHEMA \"{schema}\"");
        if sqlx::query(sqlx::AssertSqlSafe(create.as_str()))
            .execute(&admin)
            .await
            .is_err()
        {
            eprintln!("SKIP: cannot create scratch schema");
            return;
        }
        let mut admin_conn = admin.acquire().await.expect("admin connection");
        let set_path = format!("SET search_path TO \"{schema}\"");
        sqlx::query(sqlx::AssertSqlSafe(set_path.as_str()))
            .execute(&mut *admin_conn)
            .await
            .expect("search_path");
        let ddl = [
            "CREATE TABLE gateways (id uuid PRIMARY KEY, code text NOT NULL, provider_source text NOT NULL, provider_environment text NOT NULL)",
            "CREATE TABLE gateway_versions (id uuid PRIMARY KEY, gateway_id uuid NOT NULL)",
            "CREATE TABLE crypto_profiles (id uuid PRIMARY KEY, algorithm text, secret_key_ref text, secret_key_encoding text, canonicalization_mode text, template_string text, included_fields jsonb, excluded_fields jsonb, output_encoding text)",
            "CREATE TABLE credential_sets (id uuid PRIMARY KEY, gateway_id uuid NOT NULL, env text NOT NULL, owner_type text NOT NULL, owner_merchant_id uuid, settlement_target text, entries_ciphertext jsonb NOT NULL, status text NOT NULL, created_at timestamptz DEFAULT now())",
            "CREATE TABLE rail_routes (id uuid PRIMARY KEY, gateway_id uuid NOT NULL, credential_set_id uuid NOT NULL, provider_source text NOT NULL, provider_environment text NOT NULL)",
            "CREATE TABLE payment_attempts (id uuid PRIMARY KEY, reference text, provider_reference text, network_reference text, gateway_reference text, env text NOT NULL, credential_set_id uuid, gateway_version_id uuid NOT NULL, route_id uuid NOT NULL, provider_source text NOT NULL, provider_environment text NOT NULL, created_at timestamptz DEFAULT now())",
            "CREATE TABLE confirmation_channels (id uuid PRIMARY KEY, gateway_version_id uuid NOT NULL, route_id uuid, path_token text NOT NULL, crypto_profile_id uuid, verify_method text NOT NULL, signature_header text, timestamp_selector text, timestamp_tolerance_sec integer NOT NULL, ip_allowlist jsonb, body_format text NOT NULL, correlation_selector text, event_map jsonb NOT NULL, must_inquire boolean NOT NULL, ack_status integer NOT NULL, ack_body_template text, execution_plane text NOT NULL)",
        ];
        for statement in ddl {
            sqlx::query(sqlx::AssertSqlSafe(statement))
                .execute(&mut *admin_conn)
                .await
                .expect("ddl");
        }
        drop(admin_conn);
        let pool_options = PgConnectOptions::from_str(&base)
            .expect("options")
            .options([("search_path", schema.as_str())]);
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(4)
            .connect_with(pool_options)
            .await
            .expect("scratch pool");

        let sql = [
            "INSERT INTO gateways VALUES ('00000000-0000-4000-8000-000000000001','gw1','EMULATED_FAKE_RAILS','EMULATOR')",
            "INSERT INTO gateways VALUES ('00000000-0000-4000-8000-000000000002','gw2','EMULATED_FAKE_RAILS','EMULATOR')",
            "INSERT INTO gateway_versions VALUES ('00000000-0000-4000-8000-000000000011','00000000-0000-4000-8000-000000000001')",
            "INSERT INTO gateway_versions VALUES ('00000000-0000-4000-8000-000000000012','00000000-0000-4000-8000-000000000002')",
            "INSERT INTO credential_sets (id,gateway_id,env,owner_type,settlement_target,entries_ciphertext,status) VALUES ('00000000-0000-4000-8000-000000000021','00000000-0000-4000-8000-000000000001','LIVE','PLATFORM','PLATFORM_CLEARING','[{\"key\":\"secret\",\"value\":\"shared-secret\",\"isSecret\":false}]'::jsonb,'VERIFIED')",
            "INSERT INTO credential_sets (id,gateway_id,env,owner_type,settlement_target,entries_ciphertext,status) VALUES ('00000000-0000-4000-8000-000000000022','00000000-0000-4000-8000-000000000002','LIVE','PLATFORM','PLATFORM_CLEARING','[{\"key\":\"secret\",\"value\":\"shared-secret\",\"isSecret\":false}]'::jsonb,'VERIFIED')",
            "INSERT INTO rail_routes VALUES ('00000000-0000-4000-8000-000000000031','00000000-0000-4000-8000-000000000001','00000000-0000-4000-8000-000000000021','EMULATED_FAKE_RAILS','EMULATOR')",
            "INSERT INTO rail_routes VALUES ('00000000-0000-4000-8000-000000000032','00000000-0000-4000-8000-000000000002','00000000-0000-4000-8000-000000000022','EMULATED_FAKE_RAILS','EMULATOR')",
            // Second route on gateway 1 (different route from the channel's bound route).
            "INSERT INTO rail_routes VALUES ('00000000-0000-4000-8000-000000000033','00000000-0000-4000-8000-000000000001','00000000-0000-4000-8000-000000000021','EMULATED_FAKE_RAILS','EMULATOR')",
            "INSERT INTO payment_attempts (id,reference,provider_reference,env,credential_set_id,gateway_version_id,route_id,provider_source,provider_environment) VALUES ('00000000-0000-4000-8000-000000000041','REF-ONE','PROV-1','LIVE','00000000-0000-4000-8000-000000000021','00000000-0000-4000-8000-000000000011','00000000-0000-4000-8000-000000000031','EMULATED_FAKE_RAILS','EMULATOR')",
            // Attempt on gateway 1 pinned to route 033, not the channel route 031.
            "INSERT INTO payment_attempts (id,reference,provider_reference,env,credential_set_id,gateway_version_id,route_id,provider_source,provider_environment) VALUES ('00000000-0000-4000-8000-000000000048','REF-ROUTE','PROV-ROUTE','LIVE','00000000-0000-4000-8000-000000000021','00000000-0000-4000-8000-000000000011','00000000-0000-4000-8000-000000000033','EMULATED_FAKE_RAILS','EMULATOR')",
            // Attempt on gateway 2 uses a provider reference that overlaps gateway 1's route.
            "INSERT INTO payment_attempts (id,reference,provider_reference,env,credential_set_id,gateway_version_id,route_id,provider_source,provider_environment) VALUES ('00000000-0000-4000-8000-000000000042','REF-TWO','PROV-2','LIVE','00000000-0000-4000-8000-000000000022','00000000-0000-4000-8000-000000000012','00000000-0000-4000-8000-000000000032','EMULATED_FAKE_RAILS','EMULATOR')",
            // Attempt on gateway 1 pinned to gateway 2's credential set (cross-gateway binding).
            "INSERT INTO payment_attempts (id,reference,provider_reference,env,credential_set_id,gateway_version_id,route_id,provider_source,provider_environment) VALUES ('00000000-0000-4000-8000-000000000043','REF-MISMATCH','PROV-MISMATCH','LIVE','00000000-0000-4000-8000-000000000022','00000000-0000-4000-8000-000000000011','00000000-0000-4000-8000-000000000031','EMULATED_FAKE_RAILS','EMULATOR')",
            // Two same-priority attempts on gateway 1 sharing a provider reference (ambiguous).
            "INSERT INTO payment_attempts (id,reference,provider_reference,env,credential_set_id,gateway_version_id,route_id,provider_source,provider_environment) VALUES ('00000000-0000-4000-8000-000000000044','REF-A','PROV-AMB','LIVE','00000000-0000-4000-8000-000000000021','00000000-0000-4000-8000-000000000011','00000000-0000-4000-8000-000000000031','EMULATED_FAKE_RAILS','EMULATOR')",
            "INSERT INTO payment_attempts (id,reference,provider_reference,env,credential_set_id,gateway_version_id,route_id,provider_source,provider_environment) VALUES ('00000000-0000-4000-8000-000000000045','REF-B','PROV-AMB','LIVE','00000000-0000-4000-8000-000000000021','00000000-0000-4000-8000-000000000011','00000000-0000-4000-8000-000000000031','EMULATED_FAKE_RAILS','EMULATOR')",
            // Deterministic priority: exact reference wins over another attempt's provider_reference.
            "INSERT INTO payment_attempts (id,reference,provider_reference,env,credential_set_id,gateway_version_id,route_id,provider_source,provider_environment) VALUES ('00000000-0000-4000-8000-000000000046','PRIO-1','PROV-PRIO','LIVE','00000000-0000-4000-8000-000000000021','00000000-0000-4000-8000-000000000011','00000000-0000-4000-8000-000000000031','EMULATED_FAKE_RAILS','EMULATOR')",
            "INSERT INTO payment_attempts (id,reference,provider_reference,env,credential_set_id,gateway_version_id,route_id,provider_source,provider_environment) VALUES ('00000000-0000-4000-8000-000000000047','REF-PRIO','PRIO-1','LIVE','00000000-0000-4000-8000-000000000021','00000000-0000-4000-8000-000000000011','00000000-0000-4000-8000-000000000031','EMULATED_FAKE_RAILS','EMULATOR')",
            // Channel 1 on gateway 1 (IP_ONLY, IPv4 + IPv6 allowlist).
            "INSERT INTO confirmation_channels (id,gateway_version_id,route_id,path_token,verify_method,timestamp_tolerance_sec,ip_allowlist,body_format,correlation_selector,event_map,must_inquire,ack_status,execution_plane) VALUES ('00000000-0000-4000-8000-000000000051','00000000-0000-4000-8000-000000000011','00000000-0000-4000-8000-000000000031','tok-gw1','IP_ONLY',0,'[\"10.0.0.0/8\",\"2001:db8::/32\"]'::jsonb,'JSON','reference','{}'::jsonb,false,200,'LIVE')",
            // Channel 2 on gateway 2 sharing the same family and credentials.
            "INSERT INTO confirmation_channels (id,gateway_version_id,route_id,path_token,verify_method,timestamp_tolerance_sec,ip_allowlist,body_format,correlation_selector,event_map,must_inquire,ack_status,execution_plane) VALUES ('00000000-0000-4000-8000-000000000052','00000000-0000-4000-8000-000000000012','00000000-0000-4000-8000-000000000032','tok-gw2','IP_ONLY',0,'[\"10.0.0.0/8\"]'::jsonb,'JSON','reference','{}'::jsonb,false,200,'LIVE')",
        ];
        for statement in sql {
            sqlx::query(sqlx::AssertSqlSafe(statement))
                .execute(&pool)
                .await
                .expect("fixture");
        }

        let verify = |token: &'static str, body: Value, source_ip: &'static str| {
            let pool = pool.clone();
            async move {
                let verifier = InboundCallbackVerifier {
                    pool: pool.clone(),
                    vault: Arc::new(PgVaultAdapter::from_process_env()),
                    request: Arc::new(InboundRequest {
                        raw_body: body.to_string().into_bytes(),
                        headers: BTreeMap::new(),
                        source_ip: source_ip.to_owned(),
                        environment: "LIVE".to_owned(),
                    }),
                };
                verifier
                    .verify_request(token, &json!({"environment": "LIVE"}))
                    .await
                    .expect("verify")
            }
        };

        // Gateway 1 channel cannot correlate gateway 2's attempt through an overlapping reference.
        let wrong_gateway = verify("tok-gw1", json!({"reference": "PROV-2"}), "10.1.2.3").await;
        assert!(!wrong_gateway.verified);
        assert_eq!(
            wrong_gateway.reason.as_deref(),
            Some("INBOUND_ATTEMPT_UNKNOWN")
        );

        // The same gateway's attempt pinned to another route is not correlated to this
        // route-bound channel either.
        let wrong_route = verify("tok-gw1", json!({"reference": "PROV-ROUTE"}), "10.1.2.3").await;
        assert!(!wrong_route.verified);
        assert_eq!(
            wrong_route.reason.as_deref(),
            Some("INBOUND_ATTEMPT_UNKNOWN")
        );

        // Gateway 1 channel accepts its own attempt and returns an inquiry-only verification; IPv6
        // CIDR source is accepted too.
        let own = verify("tok-gw1", json!({"reference": "PROV-1"}), "2001:db8::5").await;
        assert!(own.verified);
        assert_eq!(
            own.attempt_id.as_deref(),
            Some("00000000-0000-4000-8000-000000000041")
        );
        assert!(own.must_inquire);
        assert_eq!(own.reason.as_deref(), Some("IP_ONLY_REQUIRES_INQUIRY"));

        // IP allowlist rejects a source outside the CIDR.
        let blocked_ip = verify("tok-gw1", json!({"reference": "PROV-1"}), "192.0.2.10").await;
        assert!(!blocked_ip.verified);
        assert_eq!(blocked_ip.reason.as_deref(), Some("INBOUND_IP_NOT_ALLOWED"));

        // Attempt pinned to another gateway's credential set is rejected for IP_ONLY too.
        let mismatch = verify("tok-gw1", json!({"reference": "PROV-MISMATCH"}), "10.1.2.3").await;
        assert!(!mismatch.verified);
        assert_eq!(
            mismatch.reason.as_deref(),
            Some("INBOUND_CREDENTIAL_BINDING_MISMATCH")
        );

        // Ambiguous same-priority matches are rejected instead of guessing.
        let ambiguous = verify("tok-gw1", json!({"reference": "PROV-AMB"}), "10.1.2.3").await;
        assert!(!ambiguous.verified);
        assert_eq!(
            ambiguous.reason.as_deref(),
            Some("INBOUND_ATTEMPT_AMBIGUOUS")
        );

        // Deterministic priority selects the exact reference over a provider_reference match.
        let prio = verify("tok-gw1", json!({"reference": "PRIO-1"}), "10.1.2.3").await;
        assert!(prio.verified);
        assert_eq!(
            prio.attempt_id.as_deref(),
            Some("00000000-0000-4000-8000-000000000046")
        );

        // Gateway 2 channel accepts gateway 2's attempt, not gateway 1's.
        let own2 = verify("tok-gw2", json!({"reference": "PROV-2"}), "10.1.2.3").await;
        assert!(own2.verified);
        assert_eq!(
            own2.attempt_id.as_deref(),
            Some("00000000-0000-4000-8000-000000000042")
        );

        pool.close().await;
        let drop_schema = format!("DROP SCHEMA \"{schema}\" CASCADE");
        let _ = sqlx::query(sqlx::AssertSqlSafe(drop_schema.as_str()))
            .execute(&admin)
            .await;
        admin.close().await;
    }
}
