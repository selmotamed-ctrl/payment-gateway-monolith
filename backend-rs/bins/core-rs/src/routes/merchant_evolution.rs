//! Evolution Phase Merchant & Auth routes (`E-SEC-01`, `E-F08`, `E-F11`, `E-F14`, `E-F16`):
//!
//! - `GET /internal/auth/jwks.json` (Ed25519 JWKS public key discovery)
//! - `GET /internal/merchant/events` (keyset-paginated event replay for portal sessions)
//! - `GET /internal/merchant/webhooks/deliveries/:id/attempts` (delivery attempt diagnostics)
//! - `GET /internal/merchant/reports/bundles/:bundleId/assets/:assetKey/signed-url`
//! - `GET /internal/merchant/reports/assets/download` (HMAC signed download verification)
//! - `GET /internal/merchant/external/events` (API v2 keyset-paginated events)
//! - `GET /internal/merchant/external/events/schema` (published event schema catalogue)
//! - `GET /internal/merchant/external/openapi.json` (OpenAPI 3.1 contract)

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::str::FromStr;

use chrono::{DateTime, Duration, Utc};
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use pg_domain_auth::{Principal, PrincipalKind};
use pg_edge::{external_api_openapi_v31, published_merchant_event_catalogue};
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy, ScopeRule};
use pg_report_engine::assets::{sign_report_asset_url, verify_report_asset_signature};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::Row;
use uuid::Uuid;

use super::common::{database_error, json_ok, Query};
use super::merchant::{
    application_scope, assert_application_in_scope, require_merchant_principal,
    require_merchant_session,
};
use super::write_support::{client_ip, create_approval_on, write_audit_on, AuditActor};
use super::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::http::{error_response, parse_json_body, read_payload};
use crate::state::AppState;

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        MountedRoute {
            policy: Policy::new(
                "GET",
                "/internal/auth/jwks.json",
                Channel::Internal,
                Authn::None,
                "evolution:jwks",
            )
            .body(BodyRule::None),
            handler: Handler::Custom(get_jwks),
            guard: PrincipalGuard::None,
        },
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/auth/introspect",
                Channel::Internal,
                Authn::None,
                "evolution:introspect",
            )
            .body(BodyRule::Json { limit: 16 * 1024 }),
            handler: Handler::Custom(post_introspect),
            guard: PrincipalGuard::None,
        },
        MountedRoute {
            policy: Policy::new(
                "GET",
                "/internal/merchant/events",
                Channel::Merchant,
                Authn::Session,
                "evolution:merchant",
            )
            .authorities(&["merchant:read", "payment:read", "event:read"])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::None),
            handler: Handler::Custom(get_merchant_events_session),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "GET",
                "/internal/merchant/webhooks/deliveries/:id/attempts",
                Channel::Merchant,
                Authn::Session,
                "evolution:merchant",
            )
            .authorities(&[
                "webhook:manage",
                "application:manage",
                "merchant:read",
                "merchant:write",
            ])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::None),
            handler: Handler::Custom(get_webhook_delivery_attempts),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "GET",
                "/internal/merchant/reports/bundles/:bundleId/assets/:assetKey/signed-url",
                Channel::Merchant,
                Authn::Session,
                "evolution:merchant",
            )
            .authorities(&["report_engine:run", "merchant:read", "report:read"])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::None),
            handler: Handler::Custom(get_report_asset_signed_url),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "GET",
                "/internal/merchant/reports/assets/download",
                Channel::Merchant,
                Authn::None,
                "evolution:merchant",
            )
            .body(BodyRule::None),
            handler: Handler::Custom(download_signed_report_asset),
            guard: PrincipalGuard::None,
        },
        MountedRoute {
            policy: Policy::new(
                "GET",
                "/internal/merchant/external/events",
                Channel::Merchant,
                Authn::SessionOrApiToken,
                "evolution:external",
            )
            .authorities(&["event:read", "payment:read", "merchant:read"])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::None),
            handler: Handler::Custom(get_external_events),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "GET",
                "/internal/merchant/external/events/schema",
                Channel::Merchant,
                Authn::None,
                "evolution:external",
            )
            .body(BodyRule::None),
            handler: Handler::Custom(get_external_events_schema),
            guard: PrincipalGuard::None,
        },
        MountedRoute {
            policy: Policy::new(
                "GET",
                "/internal/merchant/external/openapi.json",
                Channel::Merchant,
                Authn::None,
                "evolution:external",
            )
            .body(BodyRule::None),
            handler: Handler::Custom(get_external_openapi),
            guard: PrincipalGuard::None,
        },
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/merchant/external/payments/:reference/refund",
                Channel::Merchant,
                Authn::SessionOrApiToken,
                "evolution:external",
            )
            .authorities(&["payment:write", "merchant:write"])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::Json { limit: 64 * 1024 }),
            handler: Handler::Custom(external_payment_refund),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "GET",
                "/internal/merchant/external/webhooks/endpoints",
                Channel::Merchant,
                Authn::SessionOrApiToken,
                "evolution:external",
            )
            .authorities(&[
                "webhook:manage",
                "application:manage",
                "merchant:read",
                "merchant:write",
            ])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::None),
            handler: Handler::Custom(external_list_webhook_endpoints),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/merchant/external/webhooks/endpoints",
                Channel::Merchant,
                Authn::SessionOrApiToken,
                "evolution:external",
            )
            .authorities(&["webhook:manage", "application:manage", "merchant:write"])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::Json { limit: 64 * 1024 }),
            handler: Handler::Custom(
                super::merchant::account_writes::create_webhook_endpoint_for_principal,
            ),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "PATCH",
                "/internal/merchant/external/webhooks/endpoints/:id",
                Channel::Merchant,
                Authn::SessionOrApiToken,
                "evolution:external",
            )
            .authorities(&["webhook:manage", "application:manage"])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::Json { limit: 64 * 1024 }),
            handler: Handler::Custom(
                super::merchant::account_writes::update_webhook_endpoint_for_principal,
            ),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "DELETE",
                "/internal/merchant/external/webhooks/endpoints/:id",
                Channel::Merchant,
                Authn::SessionOrApiToken,
                "evolution:external",
            )
            .authorities(&["webhook:manage", "application:manage", "merchant:write"])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::None),
            handler: Handler::Custom(external_delete_webhook_endpoint),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/merchant/external/webhooks/deliveries/:id/redeliver",
                Channel::Merchant,
                Authn::SessionOrApiToken,
                "evolution:external",
            )
            .authorities(&["webhook:manage", "application:manage", "merchant:write"])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::None),
            handler: Handler::Custom(external_redeliver_webhook),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "GET",
                "/internal/merchant/external/reports/catalog",
                Channel::Merchant,
                Authn::SessionOrApiToken,
                "evolution:external",
            )
            .authorities(&["report:read", "report_engine:run", "merchant:read"])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::None),
            handler: Handler::Custom(super::merchant::report_catalog::catalog_for_principal),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/merchant/external/reports/:code/execute",
                Channel::Merchant,
                Authn::SessionOrApiToken,
                "evolution:external",
            )
            .authorities(&["report:read", "report_engine:run", "merchant:read"])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::Json { limit: 256 * 1024 }),
            handler: Handler::Custom(super::merchant::report_writes::catalog_execute_for_principal),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "GET",
                "/internal/merchant/external/reports/bundles/:bundleId/assets/:assetKey/signed-url",
                Channel::Merchant,
                Authn::SessionOrApiToken,
                "evolution:external",
            )
            .authorities(&["report:read", "report_engine:run", "merchant:read"])
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::None),
            handler: Handler::Custom(external_get_report_asset_signed_url),
            guard: PrincipalGuard::Merchant,
        },
    ]
}

fn path_segment(template: &str, path: &str, name: &str) -> Option<String> {
    let mut t_iter = template.split('/');
    let mut p_iter = path.split('/');
    loop {
        match (t_iter.next(), p_iter.next()) {
            (Some(t), Some(p)) => {
                if let Some(key) = t.strip_prefix(':') {
                    if key == name {
                        return Some(p.to_owned());
                    }
                }
            }
            _ => return None,
        }
    }
}

/// A path/query value with `%XX` escapes decoded (`encodeURIComponent` round trip).
fn decode_component(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = hex_nibble(bytes[index + 1]);
            let low = hex_nibble(bytes[index + 2]);
            if let (Some(high), Some(low)) = (high, low) {
                out.push(high * 16 + low);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// `encodeURIComponent` for a query value.
fn encode_component(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

/// The requested asset key.
///
/// `:assetKey` is a single path segment, so a nested bundle key (`images/logo.svg`) travels in the
/// `assetKey` (or `key`) query parameter, URL encoded. The query parameter wins when both are
/// present, and the path segment is percent-decoded so `images%2Flogo.svg` works too.
fn requested_asset_key(request: &HttpRequest, query: &Query, template: &str) -> String {
    if let Some(value) = query
        .non_empty("assetKey")
        .or_else(|| query.non_empty("key"))
    {
        return value.to_owned();
    }
    path_segment(template, request.path(), "assetKey")
        .map(|raw| decode_component(&raw))
        .unwrap_or_default()
}

/// The refund `amount` accepts a JSON string or a JSON number; an absent/empty value means "all".
fn parse_refund_amount(value: Option<&Value>) -> Result<Option<Decimal>, ApiError> {
    let raw = match value {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Number(number)) => number.to_string(),
        Some(_) => {
            return Err(ApiError::new(
                400,
                "VALIDATION_FAILED",
                "amount must be a positive decimal",
            ))
        }
    };
    if raw.is_empty() {
        return Ok(None);
    }
    match Decimal::from_str(&raw) {
        Ok(amount) if amount > Decimal::ZERO => Ok(Some(amount)),
        _ => Err(ApiError::new(
            400,
            "VALIDATION_FAILED",
            "amount must be a positive decimal",
        )),
    }
}

/// The caller's refund idempotency key: the `Idempotency-Key` header, else `idempotencyKey`.
fn refund_idempotency_key(
    request: &HttpRequest,
    body: &serde_json::Map<String, Value>,
) -> Option<String> {
    request
        .headers()
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            body.get("idempotencyKey")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
        .map(|value| value.chars().take(128).collect())
}

/// A merchant-owned asset bundle (`merchant_report_asset_bundles`).
///
/// A staff bundle (`report_asset_bundles`) is never readable by a merchant: the signed URL is only
/// minted for a bundle this merchant owns.
async fn merchant_bundle_owned(
    state: &AppState,
    bundle_id: Uuid,
    merchant_id: Uuid,
) -> Result<bool, ApiError> {
    let row: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM merchant_report_asset_bundles \
          WHERE id = $1 AND merchant_id = $2 LIMIT 1",
    )
    .bind(bundle_id)
    .bind(merchant_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    Ok(row.is_some())
}

/// Whether a restricted principal may read this merchant bundle.
///
/// A bundle is merchant-level, so an `app_scope_ids` restriction is enforced through the merchant
/// report spec that owns it: every model the spec reads must be application-scopable. A bundle no
/// merchant spec references is refused (fail closed) for a restricted principal.
async fn bundle_visible_to_scope(
    state: &AppState,
    bundle_id: Uuid,
    merchant_id: Uuid,
    scope: Option<&[Uuid]>,
) -> Result<bool, ApiError> {
    if scope.is_none() {
        return Ok(true);
    }
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT spec_json FROM merchant_report_specs \
          WHERE asset_bundle_id = $1 AND merchant_id = $2",
    )
    .bind(bundle_id)
    .bind(merchant_id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    Ok(rows
        .iter()
        .any(super::merchant::report_writes::spec_json_fits_application_scope))
}

fn asset_signing_key(state: &AppState) -> Result<Vec<u8>, ApiError> {
    if let Some(key) = state
        .config
        .master_key
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        return Ok(key.as_bytes().to_vec());
    }
    #[cfg(test)]
    {
        Ok(b"dev-report-asset-signing-key".to_vec())
    }
    #[cfg(not(test))]
    {
        Err(ApiError::new(
            503,
            "KMS_MASTER_KEY_UNAVAILABLE",
            "Signing key is not configured",
        ))
    }
}

// -----------------------------------------------------------------------------
// E-SEC-01 Ed25519 JWKS
// -----------------------------------------------------------------------------

fn get_jwks<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        // The process caches the published document (`AuthService::jwks_document`), including its own
        // signing key; the expiry lookup below drops anything the cache still lists after rotation.
        let mut document = state.auth.jwks_document().await;
        let expired: Vec<String> = match sqlx::query_scalar(
            "SELECT kid FROM session_signing_keys
              WHERE expires_at IS NOT NULL AND expires_at <= now()",
        )
        .fetch_all(&state.pools.main)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                // A database outage must not look like "no signing keys": clients key rotation and
                // session verification off this endpoint, so answer a typed 503 instead of 200-empty.
                tracing::error!(error = %error, "failed to load expired JWKS kids");
                return error_response(
                    request,
                    ApiError::new(
                        503,
                        "JWKS_UNAVAILABLE",
                        "The signing key set is temporarily unavailable",
                    ),
                );
            }
        };
        document.keys.retain(|key| !expired.contains(&key.kid));

        json_ok(&json!({ "keys": document.keys }))
    })
}

/// `POST /internal/auth/introspect` (`P3-T02`): Live returns the authoritative session context
/// for the Sandbox mirror. The route is mTLS-only (`pg-mtls` permits the core channel CN) and
/// applies the same status/MFA/idle/merchant/revocation checks as a Live request.
fn post_introspect<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let bytes = match read_payload(payload, 16 * 1024).await {
            Ok(bytes) => bytes,
            Err(error) => return error_response(request, error),
        };
        let body = match parse_json_body(&bytes) {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        let Some(map) = body.as_object() else {
            return error_response(
                request,
                ApiError::new(400, "INVALID_BODY", "Invalid request data"),
            );
        };
        if map.len() != 1 || !map.contains_key("token") {
            return error_response(
                request,
                ApiError::new(400, "INVALID_BODY", "Invalid request data"),
            );
        }
        let Some(token) = map
            .get("token")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return error_response(
                request,
                ApiError::new(400, "INVALID_BODY", "Invalid request data"),
            );
        };
        match state.auth.introspect_token(token, Utc::now()).await {
            Ok(response) => match serde_json::to_value(&response) {
                Ok(value) => json_ok(&value),
                Err(_) => error_response(
                    request,
                    ApiError::new(
                        503,
                        "AUTH_STATE_UNAVAILABLE",
                        "Authentication state is temporarily unavailable",
                    ),
                ),
            },
            Err(error) => error_response(request, error),
        }
    })
}

// -----------------------------------------------------------------------------
// E-F08 / E-F11 / E-F16 Merchant Events & Webhook Delivery Attempts
// -----------------------------------------------------------------------------

async fn query_merchant_events(
    state: &AppState,
    merchant_id: Uuid,
    application_scope: Option<&[Uuid]>,
    request: &HttpRequest,
) -> Result<Value, ApiError> {
    let q = Query::parse(request.query_string());
    let limit = q
        .get("limit")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(50)
        .clamp(1, 200);
    let cursor = q.get("cursor").and_then(|s| s.parse::<i64>().ok());
    let event_type = q
        .get("eventType")
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let rows = sqlx::query(
        "SELECT id, merchant_id, application_id, event_type, schema_version, payload_json, created_at
           FROM merchant_events
          WHERE merchant_id = $1::uuid
            AND ($2::uuid[] IS NULL OR application_id = ANY($2::uuid[]))
            AND ($3::bigint IS NULL OR id < $3)
            AND ($4::text IS NULL OR event_type = $4)
          ORDER BY id DESC
          LIMIT $5",
    )
    .bind(merchant_id)
    .bind(application_scope.map(<[Uuid]>::to_vec))
    .bind(cursor)
    .bind(event_type.as_deref())
    .bind(limit + 1)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;

    let has_more = rows.len() as i64 > limit;
    let take_count = rows.len().min(limit as usize);
    let mut events = Vec::with_capacity(take_count);
    let mut next_cursor: Option<String> = None;

    for row in rows.into_iter().take(take_count) {
        let id: i64 = row.get("id");
        next_cursor = Some(id.to_string());
        events.push(json!({
            "id": id.to_string(),
            "merchantId": row.get::<Uuid, _>("merchant_id").to_string(),
            "applicationId": row.get::<Option<Uuid>, _>("application_id").map(|u| u.to_string()),
            "eventType": row.get::<String, _>("event_type"),
            "schemaVersion": row.get::<String, _>("schema_version"),
            "payload": row.get::<Value, _>("payload_json"),
            "createdAt": row.get::<DateTime<Utc>, _>("created_at"),
        }));
    }

    Ok(json!({
        "events": events,
        "nextCursor": if has_more { next_cursor } else { None },
        "hasMore": has_more,
    }))
}

fn get_merchant_events_session<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (principal, merchant_id) = match require_merchant_session(principal) {
            Ok(v) => v,
            Err(e) => return error_response(request, e),
        };
        // A session restricted to specific applications only sees those applications' events.
        let scope = application_scope(principal);
        match query_merchant_events(state, merchant_id, scope.as_deref(), request).await {
            Ok(v) => json_ok(&v),
            Err(e) => error_response(request, e),
        }
    })
}

fn get_external_events<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (principal, merchant_id) = match require_merchant_principal(principal) {
            Ok(v) => v,
            Err(e) => return error_response(request, e),
        };
        if principal.kind == PrincipalKind::ApiToken
            && !principal
                .scopes
                .iter()
                .any(|s| s == "event:read" || s == "payment:read")
        {
            return error_response(
                request,
                ApiError::new(
                    403,
                    "INSUFFICIENT_SCOPE",
                    "API token requires event:read scope",
                ),
            );
        }
        // `application_scope` resolves an API token's issued application and a session's
        // `app_scope_ids`; a token can never widen past its application.
        let scope = application_scope(principal);
        match query_merchant_events(state, merchant_id, scope.as_deref(), request).await {
            Ok(v) => json_ok(&v),
            Err(e) => error_response(request, e),
        }
    })
}

fn get_external_events_schema<'a>(
    _state: &'a AppState,
    _request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move { json_ok(&published_merchant_event_catalogue()) })
}

fn get_external_openapi<'a>(
    _state: &'a AppState,
    _request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move { json_ok(&external_api_openapi_v31()) })
}

fn get_webhook_delivery_attempts<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (principal, merchant_id) = match require_merchant_session(principal) {
            Ok(v) => v,
            Err(e) => return error_response(request, e),
        };
        let raw_id = path_segment(
            "/internal/merchant/webhooks/deliveries/:id/attempts",
            request.path(),
            "id",
        )
        .unwrap_or_default();
        let Ok(delivery_id) = Uuid::parse_str(raw_id.trim()) else {
            return error_response(
                request,
                ApiError::new(404, "WEBHOOK_DELIVERY_NOT_FOUND", "Delivery not found"),
            );
        };

        // A database failure is a 5xx, never a 404: only a real ownership mismatch is "not found".
        let endpoint_row = match sqlx::query(
            "SELECT e.application_id
               FROM merchant_webhook_deliveries d
               JOIN merchant_webhook_endpoints e ON e.id = d.endpoint_id
              WHERE d.id = $1::uuid AND e.merchant_id = $2::uuid",
        )
        .bind(delivery_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(404, "WEBHOOK_DELIVERY_NOT_FOUND", "Delivery not found"),
                )
            }
            Err(error) => return error_response(request, database_error(error)),
        };
        let application_id: Uuid = endpoint_row.get("application_id");
        if let Err(error) = assert_application_in_scope(
            application_scope(principal).as_deref(),
            Some(application_id),
        ) {
            return error_response(request, error);
        }

        let rows = match sqlx::query(
            "SELECT id, attempt_no, started_at, duration_ms, status_code, error_class
               FROM webhook_delivery_attempts
              WHERE delivery_id = $1::uuid
              ORDER BY attempt_no ASC",
        )
        .bind(delivery_id)
        .fetch_all(&state.pools.main)
        .await
        {
            Ok(r) => r,
            Err(e) => return error_response(request, database_error(e)),
        };

        let attempts: Vec<Value> = rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<Uuid, _>("id").to_string(),
                    "attemptNo": r.get::<i32, _>("attempt_no"),
                    "startedAt": r.get::<DateTime<Utc>, _>("started_at"),
                    "durationMs": r.get::<i32, _>("duration_ms"),
                    "statusCode": r.get::<Option<i32>, _>("status_code"),
                    "errorClass": r.get::<Option<String>, _>("error_class"),
                })
            })
            .collect();

        json_ok(&json!({
            "deliveryId": delivery_id.to_string(),
            "attempts": attempts,
        }))
    })
}

// -----------------------------------------------------------------------------
// E-F14 Signed Report Asset URLs
// -----------------------------------------------------------------------------

fn get_report_asset_signed_url<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    get_report_asset_signed_url_impl(
        state,
        request,
        principal,
        "/internal/merchant/reports/bundles/:bundleId/assets/:assetKey/signed-url",
        false,
    )
}

fn external_get_report_asset_signed_url<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    get_report_asset_signed_url_impl(
        state,
        request,
        principal,
        "/internal/merchant/external/reports/bundles/:bundleId/assets/:assetKey/signed-url",
        true,
    )
}

fn get_report_asset_signed_url_impl<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    pattern: &'static str,
    allow_api_token: bool,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let auth = if allow_api_token {
            require_merchant_principal(principal)
        } else {
            require_merchant_session(principal)
        };
        let (principal_ref, merchant_id) = match auth {
            Ok(v) => v,
            Err(e) => return error_response(request, e),
        };
        if let Err(e) = super::merchant::assert_merchant_authority(
            principal_ref,
            &["report:read", "report_engine:run"],
        ) {
            return error_response(request, e);
        }
        let q = Query::parse(request.query_string());
        let bundle_id = path_segment(pattern, request.path(), "bundleId").unwrap_or_default();
        let asset_key = requested_asset_key(request, &q, pattern);
        if bundle_id.is_empty() || asset_key.is_empty() {
            return error_response(
                request,
                ApiError::new(
                    400,
                    "INVALID_ASSET_REF",
                    "bundleId and assetKey are required",
                ),
            );
        }
        let Ok(bundle_uuid) = Uuid::parse_str(bundle_id.trim()) else {
            return error_response(
                request,
                ApiError::new(400, "INVALID_ASSET_REF", "bundleId must be a UUID"),
            );
        };
        // Only a bundle this merchant owns is signable; a staff bundle is never exposed here.
        match merchant_bundle_owned(state, bundle_uuid, merchant_id).await {
            Ok(true) => {}
            Ok(false) => {
                return error_response(
                    request,
                    ApiError::new(
                        404,
                        "ASSET_BUNDLE_NOT_FOUND",
                        "The report asset bundle does not exist",
                    ),
                )
            }
            Err(e) => return error_response(request, e),
        }
        let scope = application_scope(principal_ref);
        match bundle_visible_to_scope(state, bundle_uuid, merchant_id, scope.as_deref()).await {
            Ok(true) => {}
            Ok(false) => {
                return error_response(
                    request,
                    ApiError::new(
                        403,
                        "APP_SCOPE_RESTRICTED",
                        "This report asset bundle is not available to a user restricted to specific applications",
                    ),
                )
            }
            Err(e) => return error_response(request, e),
        }

        let ttl_secs = q
            .get("ttlSeconds")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(900)
            .clamp(60, 86_400);
        let expires_at = Utc::now().timestamp().saturating_add(ttl_secs);
        let key = match asset_signing_key(state) {
            Ok(k) => k,
            Err(e) => return error_response(request, e),
        };
        let signed = sign_report_asset_url("", &bundle_id, &asset_key, expires_at, &key);
        let sig = signed.split("&sig=").nth(1).unwrap_or_default().to_owned();
        // The sandbox plane mints its own public download path so a browser on the mirror can open
        // the link without a bearer token and without touching the Live plane.
        let download_path =
            if state.config.execution_plane == pg_domain_auth::ExecutionPlane::Sandbox {
                "/api/v1/merchant/sandbox/mirror/reports/assets/download"
            } else {
                "/api/v1/merchant/reports/assets/download"
            };

        json_ok(&json!({
            "bundleId": bundle_id,
            "assetKey": asset_key,
            "expiresAtUnix": expires_at,
            "signedPath": signed,
            "downloadUrl": format!(
                "{download_path}?bundleId={}&assetKey={}&expires={expires_at}&sig={sig}",
                encode_component(bundle_id.trim()),
                encode_component(&asset_key),
            ),
        }))
    })
}

fn asset_mime_type(asset_key: &str) -> &'static str {
    let lower = asset_key.to_ascii_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if lower.ends_with(".woff2") {
        "font/woff2"
    } else if lower.ends_with(".pdf") {
        "application/pdf"
    } else if lower.ends_with(".csv") {
        "text/csv; charset=utf-8"
    } else if lower.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if lower.ends_with(".html") {
        "text/html; charset=utf-8"
    } else {
        "application/octet-stream"
    }
}

fn sanitize_filename(asset_key: &str) -> String {
    let base = asset_key.rsplit('/').next().unwrap_or("asset");
    let cleaned: String = base
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
        .collect();
    if cleaned.is_empty() {
        "asset".to_owned()
    } else {
        cleaned
    }
}

fn download_signed_report_asset<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let q = Query::parse(request.query_string());
        let bundle_id = q.non_empty("bundleId").unwrap_or_default();
        let asset_key =
            requested_asset_key(request, &q, "/internal/merchant/reports/assets/download");
        let expires = q
            .get("expires")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let sig = q.get("sig").unwrap_or_default();

        let key = match asset_signing_key(state) {
            Ok(k) => k,
            Err(e) => return error_response(request, e),
        };
        let now = Utc::now().timestamp();
        if !verify_report_asset_signature(bundle_id, &asset_key, expires, sig, now, &key) {
            return error_response(
                request,
                ApiError::new(
                    403,
                    "ASSET_SIGNATURE_INVALID",
                    "The signed report asset URL is invalid or expired",
                ),
            );
        }

        let Ok(bundle_uuid) = Uuid::parse_str(bundle_id.trim()) else {
            return error_response(
                request,
                ApiError::new(400, "INVALID_ASSET_REF", "bundleId must be a UUID"),
            );
        };

        // The signed URL is minted only for a merchant-owned bundle; the staff bundle table is never
        // consulted here, so a leaked staff bundle id cannot be read by a merchant.
        let owner_merchant: Option<Uuid> = match sqlx::query_scalar(
            "SELECT merchant_id FROM merchant_report_asset_bundles WHERE id = $1",
        )
        .bind(bundle_uuid)
        .fetch_optional(&state.pools.main)
        .await
        {
            Ok(row) => row,
            Err(e) => return error_response(request, database_error(e)),
        };
        if owner_merchant.is_none() {
            return error_response(
                request,
                ApiError::new(
                    404,
                    "ASSET_BUNDLE_NOT_FOUND",
                    "The report asset bundle does not exist",
                ),
            );
        }

        let files: BTreeMap<String, Vec<u8>> =
            match crate::routes::report_host::assets::load_bundle_files(
                state,
                bundle_uuid,
                owner_merchant,
            )
            .await
            {
                Ok(files) => files,
                Err(e) => return error_response(request, e),
            };
        let Some(bytes) = files.get(&asset_key) else {
            return error_response(
                request,
                ApiError::new(
                    404,
                    "ASSET_NOT_FOUND",
                    "The requested asset key does not exist",
                ),
            );
        };

        let mime = asset_mime_type(&asset_key);
        let filename = sanitize_filename(&asset_key);
        // Always `attachment`: an SVG/HTML asset served inline is stored XSS on the portal origin.
        HttpResponse::Ok()
            .content_type(mime)
            .header("x-content-type-options", "nosniff")
            .header("content-security-policy", "default-src 'none'; sandbox")
            .header("cache-control", "private, max-age=300")
            .header(
                "content-disposition",
                format!("attachment; filename=\"{filename}\""),
            )
            .body(bytes.clone())
    })
}

fn external_payment_refund<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (principal, merchant_id) = match require_merchant_principal(principal) {
            Ok(v) => v,
            Err(e) => return error_response(request, e),
        };
        if let Err(e) = super::merchant::assert_merchant_authority(
            principal,
            &["payment:write", "merchant:write"],
        ) {
            return error_response(request, e);
        }
        let reference = path_segment(
            "/internal/merchant/external/payments/:reference/refund",
            request.path(),
            "reference",
        )
        .map(|raw| decode_component(&raw))
        .unwrap_or_default();
        if reference.is_empty() {
            return error_response(
                request,
                ApiError::new(404, "PAYMENT_NOT_FOUND", "Payment attempt not found"),
            );
        }
        let bytes = match read_payload(payload, 64 * 1024).await {
            Ok(b) => b,
            Err(e) => return error_response(request, e),
        };
        let body: Value = if bytes.iter().all(u8::is_ascii_whitespace) {
            json!({})
        } else {
            match crate::http::parse_json_body_for_path(request.path(), &bytes) {
                Ok(v) => v,
                Err(e) => return error_response(request, e),
            }
        };
        let Some(obj) = body.as_object() else {
            return error_response(
                request,
                ApiError::new(
                    400,
                    "VALIDATION_FAILED",
                    "Request body must be a JSON object",
                ),
            );
        };
        for key in obj.keys() {
            if !matches!(key.as_str(), "amount" | "reason" | "idempotencyKey") {
                return error_response(
                    request,
                    ApiError::new(
                        400,
                        "VALIDATION_FAILED",
                        format!("Unknown field '{key}' in refund request"),
                    ),
                );
            }
        }
        let requested_amount = match parse_refund_amount(obj.get("amount")) {
            Ok(value) => value,
            Err(e) => return error_response(request, e),
        };
        let idempotency_key = refund_idempotency_key(request, obj);
        let reason = obj
            .get("reason")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Merchant API refund request")
            .chars()
            .take(500)
            .collect::<String>();

        // The public reference (`pa.reference`) is the canonical identifier; the attempt id and the
        // creation idempotency key stay as fallbacks for older callers.
        let attempt_id = Uuid::parse_str(reference.trim()).ok();
        let resolved = match sqlx::query(
            "SELECT pa.id, pa.application_id
               FROM payment_attempts pa
              WHERE pa.merchant_id = $1
                AND (pa.reference = $2
                     OR ($3::uuid IS NOT NULL AND pa.id = $3::uuid)
                     OR pa.idempotency_key = $2)
              ORDER BY (pa.reference = $2) DESC, pa.created_at DESC
              LIMIT 1",
        )
        .bind(merchant_id)
        .bind(reference.trim())
        .bind(attempt_id)
        .fetch_optional(&state.pools.main)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(404, "PAYMENT_NOT_FOUND", "Payment attempt not found"),
                );
            }
            Err(e) => return error_response(request, database_error(e)),
        };
        let pa_id: Uuid = resolved.get("id");
        let resolved_application: Uuid = resolved.get("application_id");
        if let Err(e) = assert_application_in_scope(
            application_scope(principal).as_deref(),
            Some(resolved_application),
        ) {
            return error_response(request, e);
        }

        let maker_user_id: Option<Uuid> = match principal
            .user_id
            .as_deref()
            .and_then(|s| Uuid::parse_str(s).ok())
        {
            Some(uid) => Some(uid),
            None => sqlx::query_scalar(
                "SELECT id FROM users
                  WHERE merchant_id = $1 AND status = 'ACTIVE'
                  ORDER BY (role = 'MERCHANT_ADMIN') DESC, created_at ASC
                  LIMIT 1",
            )
            .bind(merchant_id)
            .fetch_optional(&state.pools.main)
            .await
            .unwrap_or(None),
        };
        let Some(maker_user_id) = maker_user_id else {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "MERCHANT_ADMIN_REQUIRED",
                    "No active merchant user found to anchor refund approval",
                ),
            );
        };

        let mut tx = match state.pools.main.begin().await {
            Ok(tx) => tx,
            Err(e) => return error_response(request, database_error(e)),
        };
        // Serialize concurrent refunds of the same attempt: the row lock is held for the whole
        // idempotency check + sum + insert, so two requests cannot both pass the ceiling.
        let attempt = match sqlx::query(
            "SELECT pa.id, pa.application_id, pa.status::text AS status,
                    pa.settled_amount, pa.total_charged_amount, pa.currency,
                    pa.wallet_gl_account_id
               FROM payment_attempts pa
              WHERE pa.id = $1
              FOR UPDATE",
        )
        .bind(pa_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(404, "PAYMENT_NOT_FOUND", "Payment attempt not found"),
                );
            }
            Err(e) => return error_response(request, database_error(e)),
        };
        let app_id: Uuid = attempt.get("application_id");
        if let Err(e) =
            assert_application_in_scope(application_scope(principal).as_deref(), Some(app_id))
        {
            return error_response(request, e);
        }
        let status: String = attempt.get("status");
        if status != "SUCCEEDED" && status != "PARTIALLY_REFUNDED" {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "REFUND_NOT_ALLOWED",
                    "Only settled payments can be refunded",
                ),
            );
        }

        // Idempotent replay: the same key returns the adjustment created by the first request
        // instead of booking a second refund.
        if let Some(key) = idempotency_key.as_deref() {
            let existing = match sqlx::query(
                "SELECT id, amount::text AS amount, state::text AS state
                   FROM adjustments
                  WHERE source_attempt_id = $1 AND type = 'REFUND'::\"AdjustmentType\"
                    AND provider_refund_ref = $2
                  LIMIT 1",
            )
            .bind(pa_id)
            .bind(key)
            .fetch_optional(&mut *tx)
            .await
            {
                Ok(row) => row,
                Err(e) => return error_response(request, database_error(e)),
            };
            if let Some(existing) = existing {
                let adjustment_id: Uuid = existing.get("id");
                let amount: String = existing.get("amount");
                let state: String = existing.get("state");
                let approval_id: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM approval_requests
                      WHERE subject_type = 'ADJUSTMENT' AND subject_id = $1
                      ORDER BY created_at DESC LIMIT 1",
                )
                .bind(adjustment_id.to_string())
                .fetch_optional(&mut *tx)
                .await
                .unwrap_or(None);
                if let Err(e) = tx.commit().await {
                    return error_response(request, database_error(e));
                }
                return json_ok(&json!({
                    "attemptId": pa_id.to_string(),
                    "adjustmentId": adjustment_id.to_string(),
                    "approvalId": approval_id.map(|id| id.to_string()),
                    "amount": amount,
                    "currency": attempt.get::<String, _>("currency"),
                    "state": state,
                    "idempotentReplay": true,
                }));
            }
        }

        // The refund moves money back to the wallet the attempt settled into (the attempt snapshot),
        // never the link's *current* wallet which may have been reassigned since.
        let gl_account_id: Option<Uuid> = attempt.get("wallet_gl_account_id");
        let Some(gl_account_id) = gl_account_id else {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "REFUND_TARGET_UNAVAILABLE",
                    "The payment attempt has no settlement wallet to refund",
                ),
            );
        };
        let currency: String = attempt.get("currency");
        let settled: Option<Decimal> = attempt.get("settled_amount");
        let total_charged: Decimal = attempt.get("total_charged_amount");
        let refundable_base = settled.unwrap_or(total_charged);
        let already_refunded_raw: String = match sqlx::query_scalar(
            "SELECT COALESCE(SUM(amount), 0)::text FROM adjustments
              WHERE source_attempt_id = $1 AND type = 'REFUND'
                AND state IN ('EXECUTED', 'EXECUTING', 'APPROVED', 'PENDING_REVIEW')",
        )
        .bind(pa_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(v) => v,
            Err(e) => return error_response(request, database_error(e)),
        };
        let already_refunded = Decimal::from_str(&already_refunded_raw).unwrap_or(Decimal::ZERO);
        let refundable = (refundable_base - already_refunded).max(Decimal::ZERO);
        if refundable <= Decimal::ZERO {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "REFUND_ALREADY_COMPLETED",
                    "This payment is already fully refunded or has a pending refund",
                ),
            );
        }
        let amount = requested_amount.unwrap_or(refundable);
        if amount > refundable {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "REFUND_EXCEEDS_SETTLED_AMOUNT",
                    "Requested refund exceeds remaining refundable amount",
                ),
            );
        }

        let adjustment_id = pg_types::new_v7();
        let now = Utc::now().naive_utc();
        if let Err(e) = sqlx::query(
            "INSERT INTO adjustments
                (id, created_at, updated_at, type, target_gl_account_id, source_attempt_id,
                 drafted_by_system, amount, reverse_commission, reason, state, provider_refund_ref)
             VALUES ($1, $2, $2, 'REFUND'::\"AdjustmentType\", $3, $4, false, $5, true, $6,
                     'PENDING_REVIEW'::\"AdjustmentState\", $7)",
        )
        .bind(adjustment_id)
        .bind(now)
        .bind(gl_account_id)
        .bind(pa_id)
        .bind(amount)
        .bind(&reason)
        .bind(idempotency_key.as_deref())
        .execute(&mut *tx)
        .await
        {
            return error_response(request, database_error(e));
        }

        let approval_id = match create_approval_on(
            &mut tx,
            maker_user_id,
            "ADJUSTMENT",
            &adjustment_id.to_string(),
            json!({
                "type": "REFUND",
                "attemptId": pa_id,
                "amount": amount.normalize().to_string(),
                "reason": reason,
                "source": "EXTERNAL_API",
            }),
            Some(&reason),
            "STANDARD",
            None,
            Some(Utc::now() + Duration::days(3)),
            "PENDING_REVIEW",
        )
        .await
        {
            Ok(id) => id,
            Err(e) => return error_response(request, e),
        };

        let actor = AuditActor {
            id: maker_user_id,
            role: principal
                .role
                .clone()
                .unwrap_or_else(|| "MERCHANT_ADMIN".to_owned()),
            email: None,
            merchant_id: Some(merchant_id),
            request_id: crate::http::request_id(request),
            client_ip: client_ip(request),
            user_agent: request
                .headers()
                .get("x-client-user-agent")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned),
        };
        if let Err(e) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "MERCHANT_REFUND_REQUESTED",
            "ADJUSTMENT",
            &adjustment_id.to_string(),
            json!({}),
            json!({
                "attemptId": pa_id.to_string(),
                "amount": amount.normalize().to_string(),
                "currency": currency,
                "approvalId": approval_id.to_string(),
                "idempotencyKey": idempotency_key,
            }),
        )
        .await
        {
            return error_response(request, e);
        }

        if let Err(e) = tx.commit().await {
            return error_response(request, database_error(e));
        }

        json_ok(&json!({
            "attemptId": pa_id.to_string(),
            "adjustmentId": adjustment_id.to_string(),
            "approvalId": approval_id.to_string(),
            "amount": amount.normalize().to_string(),
            "currency": currency,
            "state": "PENDING_REVIEW",
        }))
    })
}

fn external_list_webhook_endpoints<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (principal, merchant_id) = match require_merchant_principal(principal) {
            Ok(v) => v,
            Err(e) => return error_response(request, e),
        };
        if let Err(e) = super::merchant::assert_merchant_authority(
            principal,
            &[
                "webhook:manage",
                "application:manage",
                "merchant:read",
                "merchant:write",
            ],
        ) {
            return error_response(request, e);
        }
        let q = Query::parse(request.query_string());
        let app_id = match q.get("applicationId").filter(|s| !s.is_empty()) {
            None => None,
            Some(raw) => match Uuid::parse_str(raw.trim()) {
                Ok(id) => Some(id),
                Err(_) => {
                    return error_response(
                        request,
                        ApiError::new(400, "VALIDATION_FAILED", "Invalid applicationId"),
                    );
                }
            },
        };
        let scope = application_scope(principal);
        if let Some(id) = app_id {
            if let Err(e) = assert_application_in_scope(scope.as_deref(), Some(id)) {
                return error_response(request, e);
            }
        }
        let endpoints =
            match super::merchant::account::list_endpoints(state, merchant_id, app_id).await {
                Ok(v) => v,
                Err(e) => return error_response(request, e),
            };
        let views: Vec<Value> = endpoints
            .into_iter()
            .filter(|ep| {
                scope
                    .as_deref()
                    .is_none_or(|ids| ids.contains(&ep.application_id))
            })
            .map(|ep| ep.view)
            .collect();
        json_ok(&json!({ "endpoints": views }))
    })
}

fn external_delete_webhook_endpoint<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (principal, merchant_id) = match require_merchant_principal(principal) {
            Ok(v) => v,
            Err(e) => return error_response(request, e),
        };
        if let Err(e) = super::merchant::assert_merchant_authority(
            principal,
            &["webhook:manage", "application:manage", "merchant:write"],
        ) {
            return error_response(request, e);
        }
        let raw_id = path_segment(
            "/internal/merchant/external/webhooks/endpoints/:id",
            request.path(),
            "id",
        )
        .unwrap_or_default();
        let Ok(endpoint_id) = Uuid::parse_str(raw_id.trim()) else {
            return error_response(
                request,
                ApiError::new(
                    404,
                    "WEBHOOK_ENDPOINT_NOT_FOUND",
                    "The webhook endpoint does not exist",
                ),
            );
        };
        let row = match sqlx::query(
            "SELECT application_id FROM merchant_webhook_endpoints WHERE id = $1 AND merchant_id = $2",
        )
        .bind(endpoint_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(404, "WEBHOOK_ENDPOINT_NOT_FOUND", "The webhook endpoint does not exist"),
                );
            }
            Err(e) => return error_response(request, database_error(e)),
        };
        let app_id: Uuid = row.get("application_id");
        if let Err(e) =
            assert_application_in_scope(application_scope(principal).as_deref(), Some(app_id))
        {
            return error_response(request, e);
        }
        let now = Utc::now().naive_utc();
        if let Err(e) = sqlx::query(
            "UPDATE merchant_webhook_endpoints
                SET status = 'DISABLED', disabled_reason = 'DELETED_VIA_EXTERNAL_API',
                    disabled_at = $2, updated_at = $2
              WHERE id = $1 AND merchant_id = $3",
        )
        .bind(endpoint_id)
        .bind(now)
        .bind(merchant_id)
        .execute(&state.pools.main)
        .await
        {
            return error_response(request, database_error(e));
        }
        json_ok(&json!({ "id": endpoint_id.to_string(), "deleted": true }))
    })
}

fn external_redeliver_webhook<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    super::merchant::account_writes::redeliver_webhook_for_principal(
        state, request, principal, payload, 6,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refund_amount_accepts_strings_and_numbers() {
        assert_eq!(
            parse_refund_amount(Some(&json!("12.5"))).expect("string"),
            Some("12.5".parse::<Decimal>().expect("decimal"))
        );
        assert_eq!(
            parse_refund_amount(Some(&json!(12.5))).expect("number"),
            Some("12.5".parse::<Decimal>().expect("decimal"))
        );
        assert_eq!(parse_refund_amount(None).expect("absent"), None);
        assert_eq!(parse_refund_amount(Some(&Value::Null)).expect("null"), None);
        assert_eq!(
            parse_refund_amount(Some(&json!("   "))).expect("blank"),
            None
        );
        for invalid in [
            json!("0"),
            json!("-1"),
            json!("abc"),
            json!(0),
            json!(-2),
            json!(true),
        ] {
            let error = parse_refund_amount(Some(&invalid)).expect_err("refused");
            assert_eq!(error.status, 400);
            assert_eq!(error.code, "VALIDATION_FAILED");
        }
    }

    #[test]
    fn the_idempotency_key_prefers_the_header_then_the_body() {
        use ntex::web::test;
        let request = test::TestRequest::default()
            .uri("/internal/merchant/external/payments/ref/refund")
            .header("idempotency-key", " header-key ")
            .to_http_request();
        let body = json!({ "idempotencyKey": "body-key" })
            .as_object()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            refund_idempotency_key(&request, &body).as_deref(),
            Some("header-key")
        );

        let request = test::TestRequest::default()
            .uri("/internal/merchant/external/payments/ref/refund")
            .to_http_request();
        assert_eq!(
            refund_idempotency_key(&request, &body).as_deref(),
            Some("body-key")
        );
        assert_eq!(
            refund_idempotency_key(&request, &serde_json::Map::new()),
            None
        );
    }

    #[test]
    fn a_nested_asset_key_travels_url_encoded_in_the_query() {
        use ntex::web::test;
        let request = test::TestRequest::default()
            .uri("/internal/merchant/reports/assets/download?bundleId=b&assetKey=images%2Flogo.svg")
            .to_http_request();
        let query = Query::parse(request.query_string());
        assert_eq!(
            requested_asset_key(
                &request,
                &query,
                "/internal/merchant/reports/assets/download"
            ),
            "images/logo.svg"
        );

        // The single path segment still works, and is percent-decoded.
        let request = test::TestRequest::default()
            .uri("/internal/merchant/reports/bundles/b/assets/images%2Flogo.svg/signed-url")
            .to_http_request();
        let query = Query::parse(request.query_string());
        assert_eq!(
            requested_asset_key(
                &request,
                &query,
                "/internal/merchant/reports/bundles/:bundleId/assets/:assetKey/signed-url"
            ),
            "images/logo.svg"
        );
    }

    #[test]
    fn the_download_url_encodes_the_asset_key() {
        assert_eq!(encode_component("images/logo.svg"), "images%2Flogo.svg");
        assert_eq!(encode_component("logo.svg"), "logo.svg");
        assert_eq!(decode_component("images%2Flogo.svg"), "images/logo.svg");
    }

    #[test]
    fn a_scoped_principal_is_refused_outside_its_applications() {
        let scoped = Uuid::parse_str("018f0000-0000-7000-8000-0000000000aa").expect("uuid");
        let other = Uuid::parse_str("018f0000-0000-7000-8000-0000000000bb").expect("uuid");
        let error = assert_application_in_scope(Some(&[scoped]), Some(other))
            .expect_err("outside the scope");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "APP_SCOPE_VIOLATION");
        assert!(assert_application_in_scope(Some(&[scoped]), Some(scoped)).is_ok());
        assert!(assert_application_in_scope(None, Some(other)).is_ok());
    }

    #[test]
    fn an_svg_or_html_asset_is_a_download_not_an_inline_document() {
        for key in ["logo.svg", "page.html", "chart.png", "data.json"] {
            assert!(!asset_mime_type(key).is_empty());
        }
        assert_eq!(asset_mime_type("logo.svg"), "image/svg+xml");
        assert_eq!(asset_mime_type("page.html"), "text/html; charset=utf-8");
    }
}
