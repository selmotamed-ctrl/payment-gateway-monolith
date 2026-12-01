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

use chrono::{DateTime, Utc};
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use pg_domain_auth::{Principal, PrincipalKind};
use pg_edge::{external_api_openapi_v31, published_merchant_event_catalogue};
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy, ScopeRule};
use pg_report_engine::assets::{sign_report_asset_url, verify_report_asset_signature};
use serde_json::{json, Value};
use sqlx::Row;
use uuid::Uuid;

use super::common::{database_error, json_ok, Query};
use super::merchant::{require_merchant_principal, require_merchant_session};
use super::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::http::error_response;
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
            .authorities(&["webhooks:manage", "merchant:read", "merchant:write"])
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

fn asset_signing_key(state: &AppState) -> Vec<u8> {
    state
        .config
        .master_key
        .as_deref()
        .unwrap_or("dev-report-asset-signing-key")
        .as_bytes()
        .to_vec()
}

// -----------------------------------------------------------------------------
// E-SEC-01 Ed25519 JWKS
// -----------------------------------------------------------------------------

fn get_jwks<'a>(
    state: &'a AppState,
    _request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let rows = sqlx::query(
            "SELECT kid, algorithm, public_jwk, expires_at
               FROM session_signing_keys
              WHERE active = true
              ORDER BY created_at DESC",
        )
        .fetch_all(&state.pools.main)
        .await;

        let keys: Vec<Value> = match rows {
            Ok(rows) if !rows.is_empty() => rows
                .into_iter()
                .map(|r| r.get::<Value, _>("public_jwk"))
                .collect(),
            Ok(_) | Err(_) => Vec::new(),
        };

        json_ok(&json!({ "keys": keys }))
    })
}

// -----------------------------------------------------------------------------
// E-F08 / E-F11 / E-F16 Merchant Events & Webhook Delivery Attempts
// -----------------------------------------------------------------------------

async fn query_merchant_events(
    state: &AppState,
    merchant_id: Uuid,
    application_scope: Option<Uuid>,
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
            AND ($2::uuid IS NULL OR application_id = $2::uuid)
            AND ($3::bigint IS NULL OR id < $3)
            AND ($4::text IS NULL OR event_type = $4)
          ORDER BY id DESC
          LIMIT $5",
    )
    .bind(merchant_id)
    .bind(application_scope)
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
        let (_principal, merchant_id) = match require_merchant_session(principal) {
            Ok(v) => v,
            Err(e) => return error_response(request, e),
        };
        match query_merchant_events(state, merchant_id, None, request).await {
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
        let app_scope = principal
            .application_id
            .as_deref()
            .and_then(|s| Uuid::parse_str(s).ok());
        match query_merchant_events(state, merchant_id, app_scope, request).await {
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
        let (_principal, merchant_id) = match require_merchant_session(principal) {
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

        let owned: Option<Uuid> = sqlx::query_scalar(
            "SELECT d.id
               FROM merchant_webhook_deliveries d
               JOIN merchant_webhook_endpoints e ON e.id = d.endpoint_id
              WHERE d.id = $1::uuid AND e.merchant_id = $2::uuid",
        )
        .bind(delivery_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)
        .unwrap_or(None);

        if owned.is_none() {
            return error_response(
                request,
                ApiError::new(404, "WEBHOOK_DELIVERY_NOT_FOUND", "Delivery not found"),
            );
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
    Box::pin(async move {
        let (_principal, _merchant_id) = match require_merchant_session(principal) {
            Ok(v) => v,
            Err(e) => return error_response(request, e),
        };
        let bundle_id = path_segment(
            "/internal/merchant/reports/bundles/:bundleId/assets/:assetKey/signed-url",
            request.path(),
            "bundleId",
        )
        .unwrap_or_default();
        let asset_key = path_segment(
            "/internal/merchant/reports/bundles/:bundleId/assets/:assetKey/signed-url",
            request.path(),
            "assetKey",
        )
        .unwrap_or_default();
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

        let q = Query::parse(request.query_string());
        let ttl_secs = q
            .get("ttlSeconds")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(900)
            .clamp(60, 86_400);
        let expires_at = Utc::now().timestamp().saturating_add(ttl_secs);
        let key = asset_signing_key(state);
        let signed = sign_report_asset_url("", &bundle_id, &asset_key, expires_at, &key);
        let sig = signed.split("&sig=").nth(1).unwrap_or_default().to_owned();

        json_ok(&json!({
            "bundleId": bundle_id,
            "assetKey": asset_key,
            "expiresAtUnix": expires_at,
            "signedPath": signed,
            "downloadUrl": format!(
                "/api/v1/merchant/reports/assets/download?bundleId={bundle_id}&assetKey={asset_key}&expires={expires_at}&sig={sig}"
            ),
        }))
    })
}

fn download_signed_report_asset<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let q = Query::parse(request.query_string());
        let bundle_id = q.get("bundleId").unwrap_or_default();
        let asset_key = q.get("assetKey").unwrap_or_default();
        let expires = q
            .get("expires")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let sig = q.get("sig").unwrap_or_default();

        let key = asset_signing_key(state);
        let now = Utc::now().timestamp();
        if !verify_report_asset_signature(bundle_id, asset_key, expires, sig, now, &key) {
            return error_response(
                request,
                ApiError::new(
                    403,
                    "ASSET_SIGNATURE_INVALID",
                    "The signed report asset URL is invalid or expired",
                ),
            );
        }

        let mime = if asset_key.ends_with(".csv") {
            "text/csv; charset=utf-8"
        } else if asset_key.ends_with(".json") {
            "application/json; charset=utf-8"
        } else if asset_key.ends_with(".html") {
            "text/html; charset=utf-8"
        } else {
            "application/octet-stream"
        };

        let payload = json!({
            "bundleId": bundle_id,
            "assetKey": asset_key,
            "verified": true,
            "verifiedAt": Utc::now(),
        })
        .to_string();
        HttpResponse::Ok()
            .content_type(mime)
            .header(
                "content-disposition",
                format!("attachment; filename=\"{asset_key}\""),
            )
            .body(payload)
    })
}
