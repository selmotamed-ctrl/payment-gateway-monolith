//! The tester portal API (`/portal-api`), the service-to-service control plane (`/control`) and
//! the public hosted pages. Ported from `api/portal/**` and `api/control/index.ts`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::accounts::{
    adjust_account_in_plane, capture_hold_conn, create_account_in_plane,
    generate_clearing_statement_in_plane, get_account_in_plane, list_account_holds,
    list_account_movements, list_accounts_in_plane, list_accounts_page_in_plane,
    list_clearing_pools_in_plane, mark_clearing_settled_in_plane, mark_statement_included_in_plane,
    refund_transaction_conn, release_hold_conn, reset_accounts_in_plane,
    restore_preset_account_in_plane, AccountFilters, AdjustAccount, ClearingFilters, NewAccount,
};
use crate::chaos::{
    apply_preset, descriptor_json, get_scenario_in_plane, list_scenarios_in_plane, merge_scenario,
    reset_all_scenarios_in_plane, resolve_rail, save_scenario_in_plane, RAIL_DESCRIPTORS,
};
use crate::crypto::{
    constant_time_eq, hex_lower, hmac_sha256, sha256_hex, sign_jwt, verify_jwt, JWT_TTL_SECONDS,
};
use crate::db::{
    find_transaction_any_in_plane, list_step_events, list_transactions, now_iso,
    update_transaction, update_transaction_conn, uuid_v7, SeedStepEvent, Transaction,
    TransactionFilters,
};
use crate::error::{invalid_body_details, ApiError, ApiResult};
use crate::http::{AppResponse, IncomingRequest};
use crate::money::{lyd, micros};
use crate::state::AppState;
use crate::statements::{statement_xlsx, to_csv, Anomalies};
use crate::webhook::{
    allowed_webhook_hosts, webhook_target_allowed, DispatchInput, WebhookBehavior,
};

pub const HOSTED_ACTION_ROLE: &str = "FAKE_RAILS_HOSTED_ACTION";
pub const SSE_TICKET_ROLE: &str = "FAKE_RAILS_SSE_TICKET";
pub const HOSTED_ACTION_TTL_SECONDS: i64 = 15 * 60;
pub const SSE_TICKET_TTL_SECONDS: i64 = 30;
pub const TESTER_ROLE: &str = "FAKE_RAILS_TESTER";

/// S-SEC-10 request-signing headers accepted beside the bearer tokens (Standard-Webhooks style).
pub const CONTROL_SIGNATURE_HEADER: &str = "x-fake-rails-control-signature";
/// S-SEC-10 request-signing header for the seeder API.
pub const SEEDER_SIGNATURE_HEADER: &str = "x-fake-rails-seeder-signature";
const SEEDER_TOKEN_HEADER: &str = "x-fake-rails-seeder-token";
const CONTROL_TOKEN_HEADER: &str = "x-fake-rails-control-token";
/// Replay window for a signed request, in seconds (past or future).
pub const SIGNATURE_TOLERANCE_SECONDS: i64 = 300;

// ---------------------------------------------------------------------------------------------
// Entry points and authentication
// ---------------------------------------------------------------------------------------------

/// `/portal-api/*`.
pub async fn handle_portal(state: &AppState, request: &IncomingRequest) -> ApiResult<AppResponse> {
    let path = request.path.as_str();
    if path == "/auth/login" {
        return login(state, request);
    }
    if path.starts_with("/hosted/") {
        return handle_authenticated(state, request, "payer", false).await;
    }
    if path.starts_with("/internal/") {
        if !seeder_authorized(state, request) {
            return Err(ApiError::new(
                401,
                "INVALID_SEEDER_TOKEN",
                "A valid X-Fake-Rails-Seeder-Token header or X-Fake-Rails-Seeder-Signature is required",
            ));
        }
        return handle_authenticated(state, request, "seeder", false).await;
    }
    if path == "/transactions/stream" {
        if let Some(ticket) = request.query.get("ticket") {
            if !consume_sse_ticket(state, ticket) {
                return Err(ApiError::new(
                    401,
                    "UNAUTHENTICATED",
                    "The stream ticket is invalid, expired or already used",
                ));
            }
            return handle_authenticated(state, request, "tester", false).await;
        }
    }
    let header = request.header("authorization").unwrap_or_default();
    let token = header
        .strip_prefix("Bearer ")
        .map(str::trim)
        .unwrap_or_default();
    let payload = if token.is_empty() {
        None
    } else {
        verify_jwt(token, &state.config.jwt_secret)
    };
    let Some(payload) = payload else {
        return Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            "A valid tester session is required",
        ));
    };
    if payload.get("role").and_then(Value::as_str) != Some(TESTER_ROLE) {
        return Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            "A valid tester session is required",
        ));
    }
    let subject = payload
        .get("sub")
        .and_then(Value::as_str)
        .unwrap_or("tester")
        .to_owned();
    handle_authenticated(state, request, &subject, true).await
}

/// `/control/*`. The Sandbox core plane presents `x-fake-rails-control-token` (or a signed
/// `x-fake-rails-control-signature`).
pub async fn handle_control(state: &AppState, request: &IncomingRequest) -> ApiResult<AppResponse> {
    let expected = state.config.control_token.clone().unwrap_or_default();
    if expected.is_empty() {
        if state.config.node_env == "production" {
            return Err(ApiError::new(
                503,
                "FAKE_RAILS_CONTROL_DISABLED",
                "The Fake Rails control plane requires FAKE_RAILS_CONTROL_TOKEN in production",
            ));
        }
    } else if !secret_request_authorized(
        &expected,
        request,
        CONTROL_TOKEN_HEADER,
        CONTROL_SIGNATURE_HEADER,
    ) {
        return Err(ApiError::new(
            401,
            "FAKE_RAILS_CONTROL_UNAUTHORIZED",
            "A valid control token or signature is required",
        ));
    }
    handle_authenticated(state, request, "sandbox-control", false).await
}

/// Whether a shared-secret caller is authenticated for this request.
///
/// A present signature header is authoritative: an invalid signature fails closed even when a
/// valid bearer token is also present, so a caller cannot downgrade from signed requests by
/// accident. Without a signature the bearer token is compared in constant time (through fixed
/// length SHA-256 digests, so the comparison does not leak the secret length).
fn secret_request_authorized(
    secret: &str,
    request: &IncomingRequest,
    token_header: &str,
    signature_header: &str,
) -> bool {
    if let Some(signature) = request.header(signature_header) {
        return request_signature_valid(secret, request, signature);
    }
    let supplied = request.header(token_header).unwrap_or_default();
    !supplied.is_empty()
        && constant_time_eq(
            &sha256_hex(supplied.as_bytes()),
            &sha256_hex(secret.as_bytes()),
        )
}

fn seeder_authorized(state: &AppState, request: &IncomingRequest) -> bool {
    secret_request_authorized(
        &state.config.seeder_token,
        request,
        SEEDER_TOKEN_HEADER,
        SEEDER_SIGNATURE_HEADER,
    )
}

/// `v1 = HMAC-SHA256(secret, "{t}.{method}.{path}.{query-json}.{sha256(body)}")`, hex encoded.
/// The header is `t=<unix-seconds>,v1=<hex>`; `t` must be within
/// [`SIGNATURE_TOLERANCE_SECONDS`] of the local clock.
#[must_use]
pub fn request_signature_valid(secret: &str, request: &IncomingRequest, header: &str) -> bool {
    let Some((timestamp, supplied)) = parse_signature_header(header) else {
        return false;
    };
    let now = chrono::Utc::now().timestamp();
    let skew = now
        .checked_sub(timestamp)
        .map_or(u64::MAX, i64::unsigned_abs);
    if skew > u64::try_from(SIGNATURE_TOLERANCE_SECONDS).unwrap_or(u64::MAX) {
        return false;
    }
    let Some(expected) = request_signature(secret, request, timestamp) else {
        return false;
    };
    constant_time_eq(&supplied.to_ascii_lowercase(), &expected)
}

/// Computes the expected signature for one request (exposed for the docs and the tests).
#[must_use]
pub fn request_signature(
    secret: &str,
    request: &IncomingRequest,
    timestamp: i64,
) -> Option<String> {
    let query = serde_json::to_string(&request.query).ok()?;
    let canonical = format!(
        "{timestamp}.{}.{}.{query}.{}",
        request.method,
        request.path,
        sha256_hex(&request.body)
    );
    hmac_sha256(secret.as_bytes(), canonical.as_bytes())
        .ok()
        .map(|signature| hex_lower(&signature))
}

/// Parses `t=<seconds>,v1=<hex>`; every other component is ignored for forward compatibility.
fn parse_signature_header(header: &str) -> Option<(i64, String)> {
    let mut timestamp = None;
    let mut signature = None;
    for part in header.split(',') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix("t=") {
            timestamp = value.trim().parse::<i64>().ok();
        } else if let Some(value) = part.strip_prefix("v1=") {
            signature = Some(value.trim().to_owned());
        }
    }
    let timestamp = timestamp?;
    let signature = signature.filter(|value| !value.is_empty())?;
    Some((timestamp, signature))
}

fn environment_label(state: &AppState) -> &'static str {
    if state.config.node_env == "production" {
        "PRODUCTION TEST SERVER"
    } else {
        "SANDBOX"
    }
}

fn login(state: &AppState, request: &IncomingRequest) -> ApiResult<AppResponse> {
    let body = request.parse_json_strict()?;
    let attempted_user = body
        .get("username")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let ip_bucket = format!(
        "ip:{}",
        request
            .client_ip
            .map_or_else(|| "unknown".to_owned(), |client_ip| client_ip.to_string())
    );
    let account_bucket = format!("acct:{}", attempted_user.trim().to_ascii_lowercase());
    if is_rate_limited(state, &ip_bucket, state.config.portal_rate_limit)
        || (!attempted_user.is_empty()
            && is_rate_limited(state, &account_bucket, state.config.portal_account_lockout))
    {
        return Err(ApiError::new(
            429,
            "TOO_MANY_ATTEMPTS",
            "Too many failed login attempts; try again later",
        ));
    }
    let username = body
        .get("username")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= 128)
        .ok_or_else(|| invalid_body_details("username", "must be 1-128 characters"))?
        .to_owned();
    let password = body
        .get("password")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty() && value.len() <= 512)
        .ok_or_else(|| invalid_body_details("password", "must be 1-512 characters"))?;
    let valid_user = constant_time_eq(
        &sha256_hex(username.as_bytes()),
        &sha256_hex(state.config.admin_user.as_bytes()),
    );
    let valid_password = constant_time_eq(
        &sha256_hex(password.as_bytes()),
        &sha256_hex(state.config.admin_password.as_bytes()),
    );
    if !valid_user || !valid_password {
        record_failure(state, &ip_bucket);
        record_failure(state, &account_bucket);
        return Err(ApiError::new(
            401,
            "INVALID_CREDENTIALS",
            "Invalid username or password",
        ));
    }
    clear_failures(state, &ip_bucket);
    clear_failures(state, &account_bucket);
    let token = sign_jwt(
        &[
            ("sub", json!(state.config.admin_user)),
            ("role", json!(TESTER_ROLE)),
            ("allowInProduction", json!(state.config.allow_in_production)),
        ],
        &state.config.jwt_secret,
        JWT_TTL_SECONDS,
    );
    Ok(AppResponse::json(
        200,
        json!({
            "token": token,
            "user": {
                "username": state.config.admin_user,
                "allowInProduction": state.config.allow_in_production,
                "environment": environment_label(state),
            },
        }),
    ))
}

fn is_rate_limited(state: &AppState, bucket: &str, limit: u32) -> bool {
    let now = AppState::now_ms();
    let window = state.config.portal_rate_window_ms;
    let Ok(mut attempts) = state.login_attempts.lock() else {
        return false;
    };
    let failures = attempts.entry(bucket.to_owned()).or_default();
    failures.retain(|at| now - *at < window);
    failures.len() >= limit as usize
}

fn record_failure(state: &AppState, bucket: &str) {
    if let Ok(mut attempts) = state.login_attempts.lock() {
        attempts
            .entry(bucket.to_owned())
            .or_default()
            .push(AppState::now_ms());
    }
}

fn clear_failures(state: &AppState, bucket: &str) {
    if let Ok(mut attempts) = state.login_attempts.lock() {
        attempts.remove(bucket);
    }
}

fn consume_sse_ticket(state: &AppState, ticket: &str) -> bool {
    let Some(payload) = verify_jwt(ticket, &state.config.jwt_secret) else {
        return false;
    };
    if payload.get("role").and_then(Value::as_str) != Some(SSE_TICKET_ROLE) {
        return false;
    }
    let (Some(jti), Some(exp)) = (
        payload.get("jti").and_then(Value::as_str),
        payload.get("exp").and_then(Value::as_i64),
    ) else {
        return false;
    };
    let now = AppState::now_ms();
    let Ok(mut used) = state.used_tickets.lock() else {
        return false;
    };
    used.retain(|_, expires_at| *expires_at * 1000 > now);
    if used.contains_key(jti) {
        return false;
    }
    used.insert(jti.to_owned(), exp);
    true
}

fn consume_hosted_action_token(
    state: &AppState,
    token: Option<&str>,
    transaction_id: &str,
) -> bool {
    let Some(token) = token else {
        return false;
    };
    let Some(payload) = verify_jwt(token, &state.config.jwt_secret) else {
        return false;
    };
    if payload.get("role").and_then(Value::as_str) != Some(HOSTED_ACTION_ROLE)
        || payload.get("sub").and_then(Value::as_str) != Some(transaction_id)
    {
        return false;
    }
    let Some(jti) = payload.get("jti").and_then(Value::as_str) else {
        return false;
    };
    let now = AppState::now_ms();
    let expires_ms = payload
        .get("exp")
        .and_then(Value::as_i64)
        .map_or(now + HOSTED_ACTION_TTL_SECONDS * 1000, |exp| exp * 1000);
    if expires_ms <= now {
        return false;
    }
    let Ok(mut used) = state.used_hosted_actions.lock() else {
        return false;
    };
    used.retain(|_, expires_at| *expires_at * 1000 > now);
    if used.contains_key(jti) {
        return false;
    }
    used.insert(jti.to_owned(), expires_ms / 1000);
    true
}

// ---------------------------------------------------------------------------------------------
// Routing after authentication
// ---------------------------------------------------------------------------------------------

async fn handle_authenticated(
    state: &AppState,
    request: &IncomingRequest,
    actor: &str,
    allow_auth_routes: bool,
) -> ApiResult<AppResponse> {
    let plane = crate::plane::resolve_http_plane(state, request)?;
    let segments: Vec<&str> = request
        .path
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    if let ["webhooks", id, "send-now"] = segments.as_slice() {
        if request.method == "POST" {
            let existing = state
                .webhooks
                .get(id)?
                .ok_or_else(|| ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"))?;
            if existing
                .get("execution_plane")
                .and_then(Value::as_str)
                .is_some_and(|delivery_plane| delivery_plane != plane)
            {
                return Err(ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"));
            }
            let delivery = state
                .webhooks
                .send(id)
                .await?
                .ok_or_else(|| ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"))?;
            return Ok(AppResponse::json(200, json!({"delivery": delivery})));
        }
    }
    let state = state.clone();
    let request = request.clone();
    let actor = actor.to_owned();
    tokio::task::spawn_blocking(move || {
        handle_authenticated_sync(&state, &request, &actor, allow_auth_routes, &plane)
    })
    .await
    .map_err(|error| {
        ApiError::new(
            500,
            "PORTAL_TASK_JOIN_FAILED",
            format!("portal worker task failed: {error}"),
        )
    })?
}

fn handle_authenticated_sync(
    state: &AppState,
    request: &IncomingRequest,
    actor: &str,
    allow_auth_routes: bool,
    plane: &str,
) -> ApiResult<AppResponse> {
    let path = request.path.as_str();
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match segments.as_slice() {
        // Provider credential domain (issue / list / rotate / revoke), plane-scoped.
        ["credentials"] if request.method == "GET" => {
            let provider = request.query.get("provider").map(String::as_str);
            let merchant = request.query.get("merchantId").map(String::as_str);
            let status = request.query.get("status").map(String::as_str);
            let credentials =
                crate::provider_auth::list_credentials(&state.db, Some(plane), provider)?
                    .into_iter()
                    .filter(|credential| {
                        merchant
                            .is_none_or(|wanted| credential.merchant_id.as_deref() == Some(wanted))
                            && status
                                .is_none_or(|wanted| credential.status.eq_ignore_ascii_case(wanted))
                    })
                    .map(|credential| credential.json())
                    .collect::<Vec<_>>();
            Ok(AppResponse::json(
                200,
                json!({"credentials": credentials, "plane": plane}),
            ))
        }
        ["credentials"] if request.method == "POST" => {
            let body = request.json_body();
            let provider = body
                .get("provider")
                .or_else(|| body.get("providerCode"))
                .or_else(|| body.get("gatewayCode"))
                .or_else(|| body.get("railCode"))
                .or_else(|| body.get("gateway"))
                .and_then(Value::as_str)
                .unwrap_or("*")
                .to_owned();
            let merchant_id = body
                .get("merchantId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            let label = body.get("label").and_then(Value::as_str).map(str::to_owned);
            let scheme = body
                .get("scheme")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let expires_in_seconds = body
                .get("expiresInSeconds")
                .or_else(|| body.get("ttlSeconds"))
                .and_then(Value::as_i64);
            let issued = crate::provider_auth::issue_credential(
                &state.db,
                &state.config.seeder_token,
                &crate::provider_auth::IssueInput {
                    provider,
                    merchant_id,
                    execution_plane: plane.to_owned(),
                    label,
                    scheme,
                    expires_in_seconds,
                },
            )?;
            state.hub.broadcast(
                "credential.issued",
                json!({"id": issued.credential.id, "keyId": issued.credential.key_id, "plane": plane, "provider": issued.credential.provider}),
            );
            Ok(AppResponse::json(201, issued.json()))
        }
        ["credentials", id, "rotate"] if request.method == "POST" => {
            let issued = crate::provider_auth::rotate_credential(
                &state.db,
                &state.config.seeder_token,
                id,
                Some(plane),
            )?;
            state.hub.broadcast(
                "credential.rotated",
                json!({"id": issued.credential.id, "rotatedFrom": id, "plane": plane}),
            );
            Ok(AppResponse::json(200, issued.json()))
        }
        ["credentials", id, "revoke"] if request.method == "POST" => {
            let revoked = crate::provider_auth::revoke_credential(&state.db, id, Some(plane))?;
            state.hub.broadcast(
                "credential.revoked",
                json!({"id": revoked.id, "plane": plane}),
            );
            Ok(AppResponse::json(
                200,
                json!({"credential": revoked.json()}),
            ))
        }
        ["credentials", id] if request.method == "DELETE" => {
            let revoked = crate::provider_auth::revoke_credential(&state.db, id, Some(plane))?;
            Ok(AppResponse::json(
                200,
                json!({"credential": revoked.json()}),
            ))
        }
        ["providers", provider, "credentials"] if request.method == "GET" => {
            let credentials =
                crate::provider_auth::list_credentials(&state.db, Some(plane), Some(provider))?
                    .into_iter()
                    .map(|credential| credential.json())
                    .collect::<Vec<_>>();
            Ok(AppResponse::json(
                200,
                json!({"credentials": credentials, "plane": plane, "provider": provider}),
            ))
        }
        ["providers", provider, "credentials"] if request.method == "POST" => {
            let body = request.json_body();
            let issuer = provider.trim().to_ascii_lowercase();
            let merchant_id = body
                .get("merchantId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            let issued = crate::provider_auth::issue_credential(
                &state.db,
                &state.config.seeder_token,
                &crate::provider_auth::IssueInput {
                    provider: issuer,
                    merchant_id,
                    execution_plane: plane.to_owned(),
                    label: body.get("label").and_then(Value::as_str).map(str::to_owned),
                    scheme: body
                        .get("scheme")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    expires_in_seconds: body
                        .get("expiresInSeconds")
                        .or_else(|| body.get("ttlSeconds"))
                        .and_then(Value::as_i64),
                },
            )?;
            Ok(AppResponse::json(201, issued.json()))
        }
        ["providers"] if request.method == "GET" => {
            let rows: Vec<Value> = RAIL_DESCRIPTORS
                .iter()
                .map(|rail| {
                    let mut value = descriptor_json(rail);
                    if let Some(object) = value.as_object_mut() {
                        object.insert(
                            "providerAuthRequired".to_owned(),
                            json!(
                                state.config.require_provider_auth
                                    || crate::provider_auth::list_credentials(
                                        &state.db,
                                        Some(plane),
                                        Some(rail.gateway_code),
                                    )
                                    .map(|rows| !rows.is_empty())
                                    .unwrap_or(false)
                            ),
                        );
                        object.insert(
                            "endpoints".to_owned(),
                            json!(crate::rails::provider_endpoint_summary(rail.gateway_code)),
                        );
                    }
                    value
                })
                .collect();
            Ok(AppResponse::json(
                200,
                json!({"providers": rows, "plane": plane, "storeMode": state.config.store_mode}),
            ))
        }
        ["providers", code] if request.method == "GET" => {
            let descriptor = resolve_rail(code)
                .ok_or_else(|| ApiError::new(404, "UNKNOWN_RAIL", "Unknown provider"))?;
            let mut value = descriptor_json(descriptor);
            if let Some(object) = value.as_object_mut() {
                object.insert(
                    "endpoints".to_owned(),
                    json!(crate::rails::provider_endpoint_summary(
                        descriptor.gateway_code
                    )),
                );
                object.insert("executionPlane".to_owned(), json!(plane));
                object.insert(
                    "latestSupportedSchema".to_owned(),
                    json!(crate::migrations::LATEST_SQLITE_VERSION),
                );
            }
            Ok(AppResponse::json(200, json!({"provider": value})))
        }
        ["providers", code, "openapi.json"] if request.method == "GET" => {
            let descriptor = resolve_rail(code)
                .ok_or_else(|| ApiError::new(404, "UNKNOWN_RAIL", "Unknown provider"))?;
            let mut paths = serde_json::Map::new();
            for endpoint in crate::rails::provider_endpoint_summary(descriptor.gateway_code) {
                if endpoint.get("generic").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                let method = endpoint["method"]
                    .as_str()
                    .unwrap_or("post")
                    .to_ascii_lowercase();
                let path = endpoint["path"].as_str().unwrap_or("/");
                let openapi_path = path
                    .split('/')
                    .map(|segment| {
                        if let Some(name) = segment.strip_prefix(':') {
                            format!("{{{name}}}")
                        } else {
                            segment.to_owned()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("/");
                let full_path =
                    format!("/providers/{}/v1{}", descriptor.gateway_code, openapi_path);
                let entry = paths.entry(full_path).or_insert_with(|| json!({}));
                if let Some(object) = entry.as_object_mut() {
                    object.insert(
                        method,
                        json!({
                            "operationId": endpoint["operation"],
                            "summary": format!("{} {} ({})", endpoint["method"].as_str().unwrap_or(""), path, endpoint["phase"].as_str().unwrap_or("")),
                            "security": [{"providerAuth": []}],
                            "responses": {
                                "200": {"description": "Provider response"},
                                "400": {"description": "Invalid request or OTP required"},
                                "401": {"description": "Provider authentication required or invalid"},
                                "403": {"description": "Credential scope denied, revoked or expired"},
                                "409": {"description": "Invalid state or idempotency conflict"},
                                "404": {"description": "Unknown provider, endpoint or transaction"}
                            }
                        }),
                    );
                }
            }
            Ok(AppResponse::json(
                200,
                json!({
                    "openapi": "3.1.0",
                    "info": {
                        "title": format!("Fake Rails — {}", descriptor.name),
                        "version": "v1",
                        "description": "Emulated provider contract for the Fake Rails standalone engine."
                    },
                    "servers": [{"url": "/"}],
                    "components": {
                        "securitySchemes": {
                            "providerAuth": {
                                "type": "apiKey",
                                "in": "header",
                                "name": "Authorization",
                                "description": "Bearer <keyId>.<secret> (or X-Api-Key + X-Api-Secret)"
                            }
                        }
                    },
                    "paths": paths
                }),
            ))
        }
        ["providers", code, "asyncapi.json"] if request.method == "GET" => {
            let descriptor = resolve_rail(code)
                .ok_or_else(|| ApiError::new(404, "UNKNOWN_RAIL", "Unknown provider"))?;
            let mut channels = serde_json::Map::new();
            let mut messages = serde_json::Map::new();
            for event in ["payment.paid", "payment.refunded", "payment.failed"] {
                let message_name = format!("{}-message", event.replace('.', "-"));
                channels.insert(
                    event.to_owned(),
                    json!({"subscribe": {"message": {"$ref": format!("#/components/messages/{message_name}")}}}),
                );
                messages.insert(
                    message_name,
                    json!({
                        "name": event,
                        "payload": {
                            "type": "object",
                            "properties": {
                                "event": {"type": "string", "const": event},
                                "status": {"type": "string"},
                                "reference": {"type": "string"},
                                "provider_reference": {"type": "string"},
                                "amount": {"type": "string"},
                                "currency": {"type": "string"}
                            }
                        }
                    }),
                );
            }
            Ok(AppResponse::json(
                200,
                json!({
                    "asyncapi": "2.6.0",
                    "info": {
                        "title": format!("Fake Rails — {} webhooks", descriptor.name),
                        "version": "v1",
                        "description": "Signed outbound webhooks delivered to allowlisted callback URLs."
                    },
                    "channels": channels,
                    "components": {"messages": messages}
                }),
            ))
        }
        ["providers", code, "docs"] if request.method == "GET" => {
            let descriptor = resolve_rail(code)
                .ok_or_else(|| ApiError::new(404, "UNKNOWN_RAIL", "Unknown provider"))?;
            let mut doc = format!(
                "# {} — Fake Rails provider contract (v1)\n\nCollection modes: {}\n\nAuthentication: `Authorization: Bearer <keyId>.<secret>` or `X-Api-Key` + `X-Api-Secret`. Provider auth is required when credentials exist for the provider/plane or `FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true`.\n\nEndpoints:\n",
                descriptor.name,
                descriptor.collection_modes.join(", ")
            );
            for endpoint in crate::rails::provider_endpoint_summary(descriptor.gateway_code) {
                doc.push_str(&format!(
                    "- `{} /providers/{}/v1{}` ({})\n",
                    endpoint["method"].as_str().unwrap_or(""),
                    descriptor.gateway_code,
                    endpoint["path"].as_str().unwrap_or("/"),
                    endpoint["phase"].as_str().unwrap_or("")
                ));
            }
            doc.push_str("\nWebhooks: `payment.paid`, `payment.refunded`, `payment.failed` with provider-specific signature headers.\n");
            Ok(AppResponse::text(200, "text/markdown; charset=utf-8", doc))
        }
        ["auth", "me"] if allow_auth_routes => Ok(AppResponse::json(
            200,
            json!({"user": {"username": actor, "role": TESTER_ROLE, "environment": environment_label(state)}}),
        )),
        ["transactions"] if request.method == "GET" => {
            list_transaction_route(state, request, plane)
        }
        ["transactions", "stream-ticket"] if request.method == "POST" => {
            let ticket = sign_jwt(
                &[
                    ("sub", json!(actor)),
                    ("role", json!(SSE_TICKET_ROLE)),
                    ("jti", json!(uuid_v7())),
                ],
                &state.config.jwt_secret,
                SSE_TICKET_TTL_SECONDS,
            );
            Ok(AppResponse::json(
                200,
                json!({"ticket": ticket, "expiresInSeconds": SSE_TICKET_TTL_SECONDS}),
            ))
        }
        ["transactions", "stream"] => Ok(AppResponse::sse()),
        ["transactions", "summary"] => transaction_summary(state, plane),
        ["transactions", id] => transaction_detail(state, id, plane),
        ["transactions", id, "action"] if request.method == "POST" => {
            transaction_action(state, request, actor, id, plane)
        }
        ["transactions", id, "events"] => {
            let transaction = transaction_for(state, id, plane)?;
            Ok(AppResponse::json(
                200,
                json!({"events": list_step_events(&state.db, &transaction.id)?}),
            ))
        }
        ["scenarios"] if request.method == "GET" => Ok(AppResponse::json(
            200,
            json!({
                "rails": RAIL_DESCRIPTORS.iter().map(descriptor_json).collect::<Vec<_>>(),
                "scenarios": list_scenarios_in_plane(&state.db, plane)?,
            }),
        )),
        ["scenarios", "reset"] if request.method == "POST" => {
            let scenarios = reset_all_scenarios_in_plane(&state.db, plane)?;
            state
                .hub
                .broadcast("scenario.reset", json!({"count": scenarios.len()}));
            Ok(AppResponse::json(200, json!({"scenarios": scenarios})))
        }
        ["scenarios", "global", preset] if request.method == "POST" => {
            let mut scenarios = Vec::new();
            for rail in &RAIL_DESCRIPTORS {
                let base = get_scenario_in_plane(&state.db, rail.rail_code, plane)?;
                let updated = apply_preset(&base, preset)
                    .ok_or_else(|| ApiError::new(400, "UNKNOWN_PRESET", "Unknown preset"))?;
                scenarios.push(save_scenario_in_plane(&state.db, plane, &updated)?);
            }
            state.hub.broadcast(
                "scenario.reset",
                json!({"preset": preset, "count": scenarios.len()}),
            );
            Ok(AppResponse::json(200, json!({"scenarios": scenarios})))
        }
        ["scenarios", "preset", rail, preset] if request.method == "POST" => {
            let descriptor = resolve_rail(rail)
                .ok_or_else(|| ApiError::new(404, "UNKNOWN_RAIL", "Unknown rail"))?;
            let base = get_scenario_in_plane(&state.db, descriptor.rail_code, plane)?;
            let updated = apply_preset(&base, preset)
                .ok_or_else(|| ApiError::new(400, "UNKNOWN_PRESET", "Unknown preset"))?;
            let saved = save_scenario_in_plane(&state.db, plane, &updated)?;
            state.hub.broadcast(
                "scenario.updated",
                json!({"railCode": saved.rail_code, "scenario": saved}),
            );
            Ok(AppResponse::json(200, json!({"scenario": saved})))
        }
        ["scenarios", rail, "audit"] if request.method == "GET" => {
            let mut rows = state.db.query_json(
                "SELECT * FROM fake_portal_audit WHERE target = ? AND execution_plane = ? ORDER BY created_at DESC LIMIT 100",
                vec![crate::db::text(*rail), crate::db::text(plane)],
            )?;
            for row in &mut rows {
                if let Some(Value::String(payload)) = row.get_mut("payload_json") {
                    *payload = crate::redact::redact_body(payload);
                }
            }
            Ok(AppResponse::json(
                200,
                json!({"audit": rows, "at": now_iso()}),
            ))
        }
        ["scenarios", rail] => scenario_route(state, request, rail, plane),
        ["webhooks"] if request.method == "GET" => {
            let transaction_id = request.query.get("transactionId").map(String::as_str);
            Ok(AppResponse::json(
                200,
                json!({"deliveries": state.webhooks.list_in_plane(transaction_id, plane)?}),
            ))
        }
        ["webhooks", id, "replay"] if request.method == "POST" => {
            let tamper = request.query.get("tamper").map(String::as_str) == Some("true");
            let existing = state
                .webhooks
                .get(id)?
                .ok_or_else(|| ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"))?;
            if existing
                .get("execution_plane")
                .and_then(Value::as_str)
                .is_some_and(|delivery_plane| delivery_plane != plane)
            {
                return Err(ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"));
            }
            let delivery = state
                .webhooks
                .replay(id, tamper)?
                .ok_or_else(|| ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"))?;
            state.hub.broadcast(
                "webhook.replayed",
                json!({"deliveryId": delivery["id"], "tamper": tamper}),
            );
            Ok(AppResponse::json(200, json!({"delivery": delivery})))
        }
        ["webhooks", id, "fire"] if request.method == "POST" => {
            fire_webhook(state, request, id, plane)
        }
        ["webhooks", id, "dispute"] if request.method == "POST" => {
            dispute_webhook(state, id, plane)
        }
        ["statements"] if request.method == "GET" => {
            let rows = state.db.query_json(
                "SELECT * FROM fake_statements WHERE execution_plane = ? ORDER BY created_at DESC LIMIT 100",
                vec![crate::db::text(plane)],
            )?;
            Ok(AppResponse::json(200, json!({"statements": rows})))
        }
        ["statements", "generate"] if request.method == "POST" => {
            generate_statement_route(state, request, plane)
        }
        ["accounts"] if request.method == "GET" => accounts_route(state, request, plane),
        ["accounts"] if request.method == "POST" => create_account_route(state, request, plane),
        ["accounts", "reset"] if request.method == "POST" => {
            let body = request.json_body();
            let merchant_id = body.get("merchantId").and_then(Value::as_str);
            let removed = reset_accounts_in_plane(&state.db, merchant_id, plane)?;
            Ok(AppResponse::json(
                200,
                json!({"ok": true, "removed": removed, "merchantId": merchant_id, "plane": plane}),
            ))
        }
        ["accounts", id] if request.method == "GET" => {
            let account = get_account_in_plane(&state.db, id, plane)?.ok_or_else(|| {
                ApiError::new(
                    404,
                    "FAKE_ACCOUNT_NOT_FOUND",
                    format!("Account {id} not found"),
                )
            })?;
            Ok(AppResponse::json(
                200,
                json!({"account": account_json(&account)}),
            ))
        }
        ["accounts", id] if request.method == "PATCH" => {
            patch_account_route(state, request, id, plane)
        }
        ["accounts", id, "movements"] => {
            ensure_account(state, id, plane)?;
            let limit = query_i64(request, "limit", 100);
            Ok(AppResponse::json(
                200,
                json!({"movements": list_account_movements(&state.db, id, limit)?}),
            ))
        }
        ["accounts", id, "holds"] => {
            ensure_account(state, id, plane)?;
            let limit = query_i64(request, "limit", 100);
            Ok(AppResponse::json(
                200,
                json!({"holds": list_account_holds(&state.db, id, limit)?}),
            ))
        }
        ["accounts", id, "restore"] if request.method == "POST" => {
            let restored = restore_preset_account_in_plane(&state.db, id, plane)?;
            state.hub.broadcast(
                "account.updated",
                json!({"account": account_json(&restored)}),
            );
            Ok(AppResponse::json(
                200,
                json!({"account": account_json(&restored)}),
            ))
        }
        ["checkout-helper", reference] if request.method == "GET" => {
            checkout_helper(state, reference, plane)
        }
        ["checkout-helper", reference, "simulate-action"] if request.method == "POST" => {
            checkout_simulate(state, request, reference, plane)
        }
        ["clearing", "pools"] => Ok(AppResponse::json(
            200,
            json!({"pools": list_clearing_pools_in_plane(&state.db, plane)?}),
        )),
        ["clearing", "generate-statement"] if request.method == "POST" => {
            clearing_statement(state, request, plane)
        }
        ["clearing", "mark-included"] if request.method == "POST" => {
            let body = request.json_body();
            let entry_ids: Vec<String> = body
                .get("entryIds")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let run_id = body
                .get("runId")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if run_id.is_empty() {
                return Ok(AppResponse::json(
                    400,
                    json!({"code": "RUN_ID_REQUIRED", "message": "runId is required"}),
                ));
            }
            let updated = mark_statement_included_in_plane(&state.db, &entry_ids, run_id, plane)?;
            Ok(AppResponse::json(
                200,
                json!({"ok": true, "updated": updated}),
            ))
        }
        ["clearing", "settle"] if request.method == "POST" => {
            let body = request.json_body();
            let gateway_code = body.get("gatewayCode").and_then(Value::as_str);
            let settled = mark_clearing_settled_in_plane(&state.db, gateway_code, plane)?;
            Ok(AppResponse::json(
                200,
                json!({"ok": true, "settled": settled}),
            ))
        }
        ["hosted", "session", id] if request.method == "GET" => hosted_session(state, id, plane),
        ["hosted", "session", id, "action"] if request.method == "POST" => {
            hosted_action(state, request, id, plane)
        }
        ["internal", "seeder-handshake"] if request.method == "POST" => {
            let count = state
                .db
                .count("SELECT COUNT(*) FROM fake_transactions", vec![])?;
            let check = request
                .json_body()
                .get("check")
                .cloned()
                .unwrap_or(Value::Null);
            Ok(AppResponse::json(
                200,
                json!({
                    "ok": true,
                    "service": "fake-rails-back",
                    "ready": true,
                    "rails": RAIL_DESCRIPTORS.len(),
                    "transactionCount": count,
                    "executionPlane": plane,
                    "storeMode": state.config.store_mode,
                    "schemaVersion": state.db.schema_version().ok(),
                    "at": now_iso(),
                    "check": check,
                }),
            ))
        }
        ["internal", "bulk-seed"] if request.method == "POST" => bulk_seed(state, request, plane),
        _ => Err(ApiError::new(404, "NOT_FOUND", "Route not found")),
    }
}

// ---------------------------------------------------------------------------------------------
// Transactions
// ---------------------------------------------------------------------------------------------

fn query_i64(request: &IncomingRequest, name: &str, default: i64) -> i64 {
    request
        .query
        .get(name)
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(default)
}

fn list_transaction_route(
    state: &AppState,
    request: &IncomingRequest,
    plane: &str,
) -> ApiResult<AppResponse> {
    let (rows, total) = list_transactions(
        &state.db,
        &TransactionFilters {
            execution_plane: Some(plane.to_owned()),
            rail_code: request.query.get("railCode").cloned(),
            gateway_code: request.query.get("gatewayCode").cloned(),
            status: request.query.get("status").cloned(),
            reference: request.query.get("reference").cloned(),
            from: request.query.get("from").cloned(),
            to: request.query.get("to").cloned(),
            limit: request.query.get("limit").and_then(|v| v.parse().ok()),
            offset: request.query.get("offset").and_then(|v| v.parse().ok()),
        },
    )?;
    Ok(AppResponse::json(
        200,
        json!({"total": total, "rows": rows, "plane": plane}),
    ))
}

fn transaction_summary(state: &AppState, plane: &str) -> ApiResult<AppResponse> {
    let totals = state.db.query_json(
        "SELECT status, COUNT(*) AS count, COALESCE(SUM(CAST(normalized_amount_lyd AS REAL)), 0) AS amount
         FROM fake_transactions WHERE execution_plane = ? GROUP BY status",
        vec![crate::db::text(plane)],
    )?;
    let rails = state.db.query_json(
        "SELECT rail_code, COUNT(*) AS count FROM fake_transactions WHERE execution_plane = ? GROUP BY rail_code ORDER BY count DESC",
        vec![crate::db::text(plane)],
    )?;
    let pending = state.db.query_json(
        "SELECT id, rail_code, gateway_code, our_reference, provider_reference, expected_otp,
                normalized_amount_lyd, collection_mode, created_at
         FROM fake_transactions
         WHERE execution_plane = ? AND status IN ('AWAITING_ACTION','INITIATED')
         ORDER BY created_at DESC LIMIT 50",
        vec![crate::db::text(plane)],
    )?;
    Ok(AppResponse::json(
        200,
        json!({
            "totals": totals,
            "rails": rails,
            "pendingActions": pending,
            "plane": plane,
            "at": now_iso(),
        }),
    ))
}

fn transaction_for(state: &AppState, id: &str, plane: &str) -> ApiResult<Transaction> {
    find_transaction_any_in_plane(&state.db, id, plane)?.ok_or_else(|| {
        ApiError::new(
            404,
            "TRANSACTION_NOT_FOUND",
            format!("No fake transaction '{id}'"),
        )
    })
}

fn transaction_detail(state: &AppState, id: &str, plane: &str) -> ApiResult<AppResponse> {
    let transaction = transaction_for(state, id, plane)?;
    Ok(AppResponse::json(
        200,
        json!({
            "transaction": transaction_json(&transaction),
            "events": list_step_events(&state.db, &transaction.id)?,
            "deliveries": state.webhooks.list_in_plane(Some(&transaction.id), plane)?,
        }),
    ))
}

fn transaction_action(
    state: &AppState,
    request: &IncomingRequest,
    actor: &str,
    id: &str,
    plane: &str,
) -> ApiResult<AppResponse> {
    let transaction = transaction_for(state, id, plane)?;
    let body = request.json_body();
    let action = body
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_body_details("action", "is required"))?
        .to_owned();
    if ![
        "APPROVE",
        "REJECT",
        "APPROVE_MISMATCH",
        "APPROVE_LATE",
        "FORCE_OUTCOME",
        "CANCEL",
        "VOID",
        "CAPTURE",
        "REFUND",
    ]
    .contains(&action.as_str())
    {
        return Err(invalid_body_details("action", "unknown action"));
    }
    assert_open(&transaction, &action)?;
    let today = state.db.business_date();
    match action.as_str() {
        "APPROVE" => {
            let settled = transaction.normalized_amount_lyd.clone();
            state.db.transaction(|connection| {
                let _ = capture_hold_conn(connection, &today, &transaction.id, None)?;
                update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[
                        ("status", json!("PAID")),
                        ("settled_amount_lyd", json!(settled)),
                    ],
                )
            })?;
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.paid",
                json!({
                    "reference": transaction.our_reference,
                    "provider_reference": transaction.provider_reference,
                    "amount": transaction.normalized_amount_lyd,
                    "currency": transaction.currency,
                    "status": "PAID",
                }),
                WebhookBehavior::default(),
            )?;
        }
        "APPROVE_MISMATCH" => {
            let settled = lyd(micros(&transaction.normalized_amount_lyd) + 500);
            let settled_for_tx = settled.clone();
            state.db.transaction(|connection| {
                let _ = capture_hold_conn(connection, &today, &transaction.id, Some(&settled))?;
                update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[
                        ("status", json!("PAID")),
                        ("settled_amount_lyd", json!(settled_for_tx)),
                    ],
                )
            })?;
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.paid",
                json!({
                    "reference": transaction.our_reference,
                    "provider_reference": transaction.provider_reference,
                    "amount": settled,
                    "currency": transaction.currency,
                    "status": "PAID",
                }),
                WebhookBehavior::default(),
            )?;
        }
        "APPROVE_LATE" => {
            let settled = transaction.normalized_amount_lyd.clone();
            state.db.transaction(|connection| {
                let _ = capture_hold_conn(connection, &today, &transaction.id, None)?;
                update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[
                        ("status", json!("PAID")),
                        ("settled_amount_lyd", json!(settled)),
                    ],
                )
            })?;
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.paid",
                json!({
                    "reference": transaction.our_reference,
                    "provider_reference": transaction.provider_reference,
                    "amount": transaction.normalized_amount_lyd,
                    "currency": transaction.currency,
                    "status": "PAID",
                    "late": true,
                }),
                WebhookBehavior {
                    delay_seconds: 1.0,
                    ..WebhookBehavior::default()
                },
            )?;
        }
        "REJECT" => {
            state.db.transaction(|connection| {
                let _ = release_hold_conn(
                    connection,
                    &transaction.id,
                    "Rejected by the Fake Rails tester",
                )?;
                update_transaction_conn(connection, &transaction.id, &[("status", json!("FAILED"))])
            })?;
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.failed",
                json!({
                    "reference": transaction.our_reference,
                    "provider_reference": transaction.provider_reference,
                    "status": "FAILED",
                    "error": "DECLINED_BY_CUSTOMER",
                }),
                WebhookBehavior::default(),
            )?;
        }
        "CANCEL" => {
            state.db.transaction(|connection| {
                let _ = release_hold_conn(
                    connection,
                    &transaction.id,
                    "Cancelled by the Fake Rails tester",
                )?;
                update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[("status", json!("CANCELLED"))],
                )
            })?;
        }
        "CAPTURE" => {
            let settled = transaction.normalized_amount_lyd.clone();
            state.db.transaction(|connection| {
                let _ = capture_hold_conn(connection, &today, &transaction.id, None)?;
                update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[
                        ("status", json!("PAID")),
                        ("settled_amount_lyd", json!(settled)),
                    ],
                )
            })?;
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.paid",
                json!({
                    "reference": transaction.our_reference,
                    "provider_reference": transaction.provider_reference,
                    "amount": transaction.normalized_amount_lyd,
                    "currency": transaction.currency,
                    "status": "PAID",
                }),
                WebhookBehavior::default(),
            )?;
        }
        "VOID" => {
            state.db.transaction(|connection| {
                let _ = release_hold_conn(
                    connection,
                    &transaction.id,
                    "Voided by the Fake Rails tester",
                )?;
                update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[
                        ("status", json!("VOIDED")),
                        ("settled_amount_lyd", Value::Null),
                    ],
                )
            })?;
        }
        "REFUND" => {
            let remaining = micros(
                transaction
                    .settled_amount_lyd
                    .as_deref()
                    .unwrap_or(&transaction.normalized_amount_lyd),
            );
            if remaining <= 0 {
                return Err(ApiError::new(
                    409,
                    "REFUND_EXCEEDS_CAPTURED_AMOUNT",
                    "The transaction has nothing left to refund",
                ));
            }
            let requested = match body.get("amount").and_then(Value::as_str) {
                Some(raw) => crate::money::parse_scaled(raw, 4)
                    .and_then(|value| i64::try_from(value).ok())
                    .filter(|amount| *amount > 0)
                    .ok_or_else(|| {
                        invalid_body_details(
                            "amount",
                            "must be a positive decimal with at most 4 decimals",
                        )
                    })?,
                None => remaining,
            };
            if requested > remaining {
                return Err(ApiError::new(
                    409,
                    "REFUND_EXCEEDS_CAPTURED_AMOUNT",
                    "Refund would exceed the remaining captured amount",
                ));
            }
            let next_remaining = remaining - requested;
            let status = crate::lifecycle::refund_result_status(next_remaining).to_owned();
            let next_remaining_lyd = lyd(next_remaining);
            let refunded_lyd = lyd(requested);
            state.db.transaction(|connection| {
                update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[
                        ("status", json!(status)),
                        ("settled_amount_lyd", json!(next_remaining_lyd)),
                    ],
                )?;
                let _ = refund_transaction_conn(
                    connection,
                    &transaction.id,
                    Some(&refunded_lyd),
                    "Refund issued by the Fake Rails tester",
                )?;
                Ok(())
            })?;
            let mut payload = json!({
                "reference": transaction.our_reference,
                "provider_reference": transaction.provider_reference,
                "amount": refunded_lyd,
                "remaining_amount": next_remaining_lyd,
                "currency": transaction.currency,
                "status": status,
            });
            if let Some(object) = payload.as_object_mut() {
                object.insert("event".to_owned(), json!("payment.refunded"));
            }
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.refunded",
                payload,
                WebhookBehavior::default(),
            )?;
        }
        "FORCE_OUTCOME" => {
            let phase = body
                .get("phase")
                .and_then(Value::as_str)
                .unwrap_or("SUBMIT");
            let mode = body
                .get("failureMode")
                .and_then(Value::as_str)
                .unwrap_or("TERMINAL_DECLINE_INSUFFICIENT_FUNDS");
            update_transaction(
                &state.db,
                &transaction.id,
                &[
                    ("assigned_fail_phase", json!(phase)),
                    ("assigned_failure_mode", json!(mode)),
                ],
            )?;
        }
        _ => {}
    }
    let redacted_payload = crate::redact::redact_body(&body.to_string());
    state.db.execute(
        "INSERT INTO fake_portal_audit (id, execution_plane, actor, action, target, payload_json, created_at) VALUES (?,?,?,?,?,?,?)",
        vec![
            crate::db::text(uuid_v7()),
            crate::db::text(plane),
            crate::db::text(actor),
            crate::db::text(action.clone()),
            crate::db::text(transaction.id.clone()),
            crate::db::text(redacted_payload),
            crate::db::text(now_iso()),
        ],
    )?;
    state.hub.broadcast(
        "transaction.action",
        json!({"transactionId": transaction.id, "action": action, "actor": actor, "plane": plane}),
    );
    let updated = transaction_for(state, &transaction.id, plane)?;
    Ok(AppResponse::json(
        200,
        json!({"ok": true, "transaction": transaction_json(&updated)}),
    ))
}

fn assert_open(transaction: &Transaction, action: &str) -> ApiResult<()> {
    use crate::lifecycle::Operation;
    let operation = match action {
        "CANCEL" | "REJECT" => Operation::Cancel,
        "VOID" => Operation::Void,
        "REFUND" => Operation::Refund,
        _ => Operation::Confirm,
    };
    crate::lifecycle::validate_operation(&transaction.status, operation).map_err(|error| {
        ApiError::new(
            409,
            "TRANSACTION_STATE_INVALID",
            format!(
                "Cannot {} a transaction in status {}",
                action.to_ascii_lowercase().replace('_', " "),
                transaction.status
            ),
        )
        .with_details(json!({"cause": error.message}))
    })
}

fn dispatch_action_webhook(
    state: &AppState,
    transaction: &Transaction,
    event: &str,
    payload: Value,
    behavior: WebhookBehavior,
) -> ApiResult<()> {
    state.webhooks.dispatch(&DispatchInput {
        transaction,
        event,
        payload,
        url: None,
        behavior,
        headers: BTreeMap::new(),
    })?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Scenarios
// ---------------------------------------------------------------------------------------------

fn scenario_route(
    state: &AppState,
    request: &IncomingRequest,
    rail: &str,
    plane: &str,
) -> ApiResult<AppResponse> {
    match request.method.as_str() {
        "GET" => Ok(AppResponse::json(
            200,
            json!({"scenario": get_scenario_in_plane(&state.db, rail, plane)?, "plane": plane}),
        )),
        "PUT" => {
            let descriptor = resolve_rail(rail)
                .ok_or_else(|| ApiError::new(404, "UNKNOWN_RAIL", "Unknown rail"))?;
            let base = get_scenario_in_plane(&state.db, descriptor.rail_code, plane)?;
            let merged = merge_scenario(&base, &request.json_body());
            let saved = save_scenario_in_plane(&state.db, plane, &merged)?;
            state.hub.broadcast(
                "scenario.updated",
                json!({"railCode": saved.rail_code, "scenario": saved, "plane": plane}),
            );
            Ok(AppResponse::json(200, json!({"scenario": saved})))
        }
        _ => Err(ApiError::new(404, "NOT_FOUND", "Route not found")),
    }
}

// ---------------------------------------------------------------------------------------------
// Webhooks
// ---------------------------------------------------------------------------------------------

fn fire_webhook(
    state: &AppState,
    request: &IncomingRequest,
    id: &str,
    plane: &str,
) -> ApiResult<AppResponse> {
    let transaction = transaction_for(state, id, plane)?;
    let body = request.json_body();
    let event = body
        .get("event")
        .and_then(Value::as_str)
        .unwrap_or("payment.paid");
    let behavior = WebhookBehavior {
        delay_seconds: body
            .get("delaySeconds")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .clamp(0.0, 3600.0),
        duplicate_count: body
            .get("duplicateCount")
            .and_then(Value::as_f64)
            .unwrap_or(1.0)
            .clamp(1.0, 5.0),
        out_of_order_pending_after_paid: body
            .get("outOfOrderPendingAfterPaid")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        corrupt_signature_chance_percent: body
            .get("corruptSignatureChancePercent")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .clamp(0.0, 100.0),
    };
    let status = body.get("status").and_then(Value::as_str).unwrap_or("PAID");
    let deliveries = state.webhooks.dispatch(&DispatchInput {
        transaction: &transaction,
        event,
        payload: json!({
            "reference": transaction.our_reference,
            "provider_reference": transaction.provider_reference,
            "amount": transaction.settled_amount_lyd.clone().unwrap_or_else(|| transaction.normalized_amount_lyd.clone()),
            "currency": transaction.currency,
            "status": status,
        }),
        url: None,
        behavior,
        headers: BTreeMap::new(),
    })?;
    state.hub.broadcast(
        "webhook.queued",
        json!({"transactionId": transaction.id, "count": deliveries.len()}),
    );
    Ok(AppResponse::json(202, json!({"deliveries": deliveries})))
}

fn dispute_webhook(state: &AppState, id: &str, plane: &str) -> ApiResult<AppResponse> {
    let transaction = transaction_for(state, id, plane)?;
    let deliveries = state.webhooks.dispatch(&DispatchInput {
        transaction: &transaction,
        event: "DISPUTE_OPENED",
        payload: json!({
            "reference": transaction.our_reference,
            "provider_reference": transaction.provider_reference,
            "external_dispute_ref": format!("DSP-{}", transaction.provider_reference),
            "amount": transaction.settled_amount_lyd.clone().unwrap_or_else(|| transaction.normalized_amount_lyd.clone()),
            "currency": transaction.currency,
            "status": "DISPUTE_OPENED",
            "reason_code": "FRAUD",
        }),
        url: None,
        behavior: WebhookBehavior::default(),
        headers: BTreeMap::new(),
    })?;
    state.hub.broadcast(
        "webhook.dispute",
        json!({"transactionId": transaction.id, "count": deliveries.len()}),
    );
    Ok(AppResponse::json(202, json!({"deliveries": deliveries})))
}

// ---------------------------------------------------------------------------------------------
// Statements
// ---------------------------------------------------------------------------------------------

fn generate_statement_route(
    state: &AppState,
    request: &IncomingRequest,
    plane: &str,
) -> ApiResult<AppResponse> {
    let body = request.json_body();
    let gateway_code = body
        .get("gatewayCode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= 60)
        .ok_or_else(|| invalid_body_details("gatewayCode", "is required"))?
        .to_owned();
    let format = body.get("format").and_then(Value::as_str).unwrap_or("csv");
    if !["csv", "json", "xlsx"].contains(&format) {
        return Err(invalid_body_details("format", "must be csv, json or xlsx"));
    }
    let anomalies_body = body.get("anomalies").cloned().unwrap_or(Value::Null);
    let anomalies = Anomalies {
        fee_variance_percent: anomalies_body
            .get("feeVariancePercent")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .clamp(0.0, 100.0),
        fee_variance_amount: anomalies_body
            .get("feeVarianceAmount")
            .and_then(Value::as_f64)
            .unwrap_or(0.15)
            .max(0.0),
        omit_one: anomalies_body
            .get("omitOne")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        add_unrecorded: anomalies_body
            .get("addUnrecorded")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    };
    let from = body.get("from").and_then(Value::as_str);
    let to = body.get("to").and_then(Value::as_str);
    let generated = crate::statements::generate_statement_in_plane(
        &state.db,
        &gateway_code,
        from,
        to,
        format,
        &anomalies,
        plane,
    )?;
    state.hub.broadcast(
        "statement.generated",
        json!({
            "id": generated.id,
            "gatewayCode": generated.gateway_code,
            "format": generated.format,
            "rows": generated.lines.len(),
        }),
    );
    match format {
        "json" => {
            let lines: Vec<Value> = generated.lines.iter().map(|line| line.to_json()).collect();
            Ok(AppResponse::json(
                200,
                json!({
                    "id": generated.id,
                    "gatewayCode": generated.gateway_code,
                    "executionPlane": generated.execution_plane,
                    "currency": generated.currency,
                    "from": generated.from,
                    "to": generated.to,
                    "rows": lines.len(),
                    "truncated": false,
                    "lines": lines,
                }),
            ))
        }
        "xlsx" => {
            let bytes = statement_xlsx(&gateway_code, &generated.lines);
            Ok(AppResponse::bytes(
                200,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                bytes,
            )
            .with_header(
                "content-disposition",
                format!("attachment; filename=\"{gateway_code}-statement.xlsx\""),
            ))
        }
        _ => Ok(
            AppResponse::text(200, "text/csv", to_csv(&generated.lines)).with_header(
                "content-disposition",
                format!("attachment; filename=\"{gateway_code}-statement.csv\""),
            ),
        ),
    }
}

// ---------------------------------------------------------------------------------------------
// Accounts
// ---------------------------------------------------------------------------------------------

fn account_json(account: &crate::accounts::Account) -> Value {
    json!({
        "id": account.id,
        "rail_code": account.rail_code,
        "gateway_code": account.gateway_code,
        "execution_plane": account.execution_plane,
        "merchant_id": account.merchant_id,
        "instrument_type": account.instrument_type,
        "identifier": account.identifier,
        "holder_name": account.holder_name,
        "secret_pin": account.secret_pin,
        "expiry": account.expiry,
        "currency": account.currency,
        "available_balance_lyd": account.available_balance_lyd,
        "reserved_balance_lyd": account.reserved_balance_lyd,
        "daily_limit_lyd": account.daily_limit_lyd,
        "daily_spent_lyd": account.daily_spent_lyd,
        "daily_spent_date": account.daily_spent_date,
        "status": account.status,
        "static_otp": account.static_otp,
        "preset_fault": account.preset_fault,
        "notes": account.notes,
        "created_at": account.created_at,
        "updated_at": account.updated_at,
    })
}

fn accounts_route(
    state: &AppState,
    request: &IncomingRequest,
    plane: &str,
) -> ApiResult<AppResponse> {
    let page = request
        .query
        .get("page")
        .and_then(|value| value.parse::<i64>().ok());
    let page_size = request
        .query
        .get("pageSize")
        .and_then(|value| value.parse::<i64>().ok());
    let search = request.query.get("search").cloned();
    let filters = AccountFilters {
        rail_code: request.query.get("railCode").cloned(),
        gateway_code: request.query.get("gatewayCode").cloned(),
        merchant_id: request.query.get("merchantId").cloned(),
        status: request.query.get("status").cloned(),
        instrument_type: request.query.get("instrumentType").cloned(),
        scope: request.query.get("scope").cloned(),
        created_from: request.query.get("from").cloned(),
        created_to: request.query.get("to").cloned(),
        search: search.clone(),
        page,
        page_size,
        include_global: request.query.get("includeGlobal").map(String::as_str) == Some("true"),
    };
    if page.is_some() || page_size.is_some() || search.is_some() {
        let result = list_accounts_page_in_plane(&state.db, &filters, plane)?;
        return Ok(AppResponse::json(
            200,
            json!({
                "accounts": result.accounts,
                "total": result.total,
                "page": result.page,
                "pageSize": result.page_size,
            }),
        ));
    }
    Ok(AppResponse::json(
        200,
        json!({"accounts": list_accounts_in_plane(&state.db, &filters, plane)?, "plane": plane}),
    ))
}

fn ensure_amount(field: &str, value: &str) -> ApiResult<()> {
    let valid = !value.is_empty()
        && value.len() <= 19
        && value.chars().next().is_some_and(|ch| ch.is_ascii_digit())
        && value.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
        && value.matches('.').count() <= 1
        && value
            .split_once('.')
            .is_none_or(|(_, fraction)| fraction.len() <= 4);
    if valid {
        Ok(())
    } else {
        Err(invalid_body_details(
            field,
            "must be a decimal amount with at most 4 decimals",
        ))
    }
}

fn create_account_route(
    state: &AppState,
    request: &IncomingRequest,
    plane: &str,
) -> ApiResult<AppResponse> {
    let body = request.json_body();
    let rail_code = body
        .get("railCode")
        .and_then(Value::as_str)
        .filter(|value| value.len() >= 2 && value.len() <= 64)
        .ok_or_else(|| invalid_body_details("railCode", "is required"))?;
    let gateway_code = body
        .get("gatewayCode")
        .and_then(Value::as_str)
        .filter(|value| value.len() >= 2 && value.len() <= 64)
        .ok_or_else(|| invalid_body_details("gatewayCode", "is required"))?;
    let merchant_id = match body.get("merchantId") {
        Some(Value::String(value)) if is_uuid(value) => Some(value.as_str()),
        Some(Value::Null) | None => None,
        _ => return Err(invalid_body_details("merchantId", "must be a UUID")),
    };
    let instrument_type = body
        .get("instrumentType")
        .and_then(Value::as_str)
        .unwrap_or("MOBILE_WALLET");
    if !crate::accounts::INSTRUMENT_TYPES.contains(&instrument_type) {
        return Err(invalid_body_details(
            "instrumentType",
            "unknown instrument type",
        ));
    }
    let identifier = body
        .get("identifier")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| value.len() >= 3 && value.len() <= 64)
        .ok_or_else(|| invalid_body_details("identifier", "must be 3-64 characters"))?;
    let holder_name = body
        .get("holderName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| value.len() >= 2 && value.len() <= 120)
        .ok_or_else(|| invalid_body_details("holderName", "must be 2-120 characters"))?;
    let secret_pin = body
        .get("secretPin")
        .and_then(Value::as_str)
        .unwrap_or("1234");
    if secret_pin.len() < 3 || secret_pin.len() > 16 {
        return Err(invalid_body_details("secretPin", "must be 3-16 characters"));
    }
    let available = body
        .get("availableBalanceLyd")
        .and_then(Value::as_str)
        .unwrap_or("5000.0000");
    ensure_amount("availableBalanceLyd", available)?;
    let daily_limit = body
        .get("dailyLimitLyd")
        .and_then(Value::as_str)
        .unwrap_or("10000.0000");
    ensure_amount("dailyLimitLyd", daily_limit)?;
    let status = body
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("ACTIVE");
    if !crate::accounts::ACCOUNT_STATUSES.contains(&status) {
        return Err(invalid_body_details("status", "unknown account status"));
    }
    let static_otp = body.get("staticOtp").and_then(Value::as_str);
    if let Some(otp) = static_otp {
        if otp.len() < 4 || otp.len() > 8 || !otp.chars().all(|ch| ch.is_ascii_digit()) {
            return Err(invalid_body_details("staticOtp", "must be 4-8 digits"));
        }
    }
    let expiry = body.get("expiry").and_then(Value::as_str);
    let notes = body.get("notes").and_then(Value::as_str);
    let currency = body
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or("LYD")
        .trim()
        .to_ascii_uppercase();
    if currency.len() != 3 || !currency.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return Err(invalid_body_details(
            "currency",
            "must be a 3-letter ISO currency code",
        ));
    }
    let account = create_account_in_plane(
        &state.db,
        &NewAccount {
            rail_code,
            gateway_code,
            currency: &currency,
            merchant_id,
            instrument_type,
            identifier,
            holder_name,
            secret_pin,
            expiry,
            available_balance_lyd: available,
            daily_limit_lyd: daily_limit,
            status,
            static_otp,
            notes,
        },
        plane,
    )?;
    Ok(AppResponse::json(
        201,
        json!({"account": account_json(&account)}),
    ))
}

fn patch_account_route(
    state: &AppState,
    request: &IncomingRequest,
    id: &str,
    plane: &str,
) -> ApiResult<AppResponse> {
    let body = request.json_body();
    let current = get_account_in_plane(&state.db, id, plane)?.ok_or_else(|| {
        ApiError::new(
            404,
            "FAKE_ACCOUNT_NOT_FOUND",
            format!("Account {id} not found"),
        )
    })?;
    let mut available = body
        .get("availableBalanceLyd")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let delta = body.get("deltaLyd").and_then(Value::as_str);
    if let Some(value) = &available {
        ensure_amount("availableBalanceLyd", value)?;
    }
    if let Some(value) = delta {
        ensure_amount("deltaLyd", value)?;
    }
    let mut daily_spent = body
        .get("dailySpentLyd")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let quick = body.get("quickPreset").and_then(Value::as_str);
    if let Some(quick) = quick {
        if !crate::accounts::QUICK_PRESETS.contains(&quick) {
            return Err(invalid_body_details("quickPreset", "unknown preset"));
        }
        match quick {
            "SET_ZERO" => available = Some("0.0000".to_owned()),
            "SET_LINK_AMOUNT" => {
                let amount = body
                    .get("linkAmountLyd")
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid_body_details("linkAmountLyd", "is required"))?;
                ensure_amount("linkAmountLyd", amount)?;
                available = Some(lyd(micros(amount)));
            }
            "TOP_UP_5000" => {
                available = Some(lyd(
                    micros(&current.available_balance_lyd) + micros("5000.0000")
                ));
            }
            "RESET_DAILY_SPENT" => daily_spent = Some("0.0000".to_owned()),
            _ => {}
        }
    }
    let daily_limit = body.get("dailyLimitLyd").and_then(Value::as_str);
    if let Some(value) = daily_limit {
        ensure_amount("dailyLimitLyd", value)?;
    }
    if let Some(value) = &daily_spent {
        ensure_amount("dailySpentLyd", value)?;
    }
    let status = body.get("status").and_then(Value::as_str);
    if let Some(status) = status {
        if !crate::accounts::ACCOUNT_STATUSES.contains(&status) {
            return Err(invalid_body_details("status", "unknown account status"));
        }
    }
    let static_otp = match body.get("staticOtp") {
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) => {
            if value.len() < 4 || value.len() > 8 || !value.chars().all(|ch| ch.is_ascii_digit()) {
                return Err(invalid_body_details("staticOtp", "must be 4-8 digits"));
            }
            Some(Some(value.as_str()))
        }
        _ => None,
    };
    let preset_fault = match body.get("presetFault") {
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) => Some(Some(value.as_str())),
        _ => None,
    };
    let reason = body.get("reason").and_then(Value::as_str).map_or_else(
        || format!("Quick preset: {}", quick.unwrap_or("manual edit")),
        str::to_owned,
    );
    let updated = adjust_account_in_plane(
        &state.db,
        &AdjustAccount {
            account_id: id,
            available_balance_lyd: available.as_deref(),
            delta_lyd: delta,
            daily_limit_lyd: daily_limit,
            daily_spent_lyd: daily_spent.as_deref(),
            status,
            static_otp,
            preset_fault,
            actor: None,
            reason: Some(&reason),
        },
        plane,
    )?;
    state.hub.broadcast(
        "account.updated",
        json!({"account": account_json(&updated)}),
    );
    Ok(AppResponse::json(
        200,
        json!({"account": account_json(&updated)}),
    ))
}

fn ensure_account(state: &AppState, id: &str, plane: &str) -> ApiResult<()> {
    get_account_in_plane(&state.db, id, plane)?
        .map(|_| ())
        .ok_or_else(|| {
            ApiError::new(
                404,
                "FAKE_ACCOUNT_NOT_FOUND",
                format!("Account {id} not found"),
            )
        })
}

fn checkout_helper(state: &AppState, reference: &str, plane: &str) -> ApiResult<AppResponse> {
    let Some(transaction) = find_transaction_any_in_plane(&state.db, reference, plane)? else {
        return Ok(AppResponse::json(
            200,
            json!({"activeAttemptSecrets": Value::Null}),
        ));
    };
    let hold = state.db.query_one_json(
        "SELECT * FROM fake_account_holds WHERE transaction_id = ? AND execution_plane = ?",
        vec![
            crate::db::text(transaction.id.clone()),
            crate::db::text(plane),
        ],
    )?;
    let account = match hold
        .as_ref()
        .and_then(|row| row.get("account_id"))
        .and_then(Value::as_str)
    {
        Some(account_id) => get_account_in_plane(&state.db, account_id, plane)?,
        None => None,
    };
    let events = state.db.query_json(
        "SELECT phase, response_status as status, injected_fault as fault,
                duration_ms as durationMs, created_at as createdAt
           FROM fake_step_events WHERE transaction_id = ? AND execution_plane = ? ORDER BY created_at DESC LIMIT 10",
        vec![crate::db::text(transaction.id.clone()), crate::db::text(plane)],
    )?;
    let async_modes = [
        "QR_DISPLAY",
        "PUSH_APPROVAL",
        "PAY_CODE",
        "DEEP_LINK",
        "REDIRECT",
        "EMBEDDED",
    ];
    Ok(AppResponse::json(
        200,
        json!({
            "activeAttemptSecrets": {
                "ourReference": transaction.our_reference,
                "providerReference": transaction.provider_reference,
                "expectedOtp": transaction.expected_otp,
                "collectionMode": transaction.collection_mode,
                "boundAccountIdentifier": account.as_ref().map_or_else(
                    || transaction.customer_identifier_masked.clone(),
                    |account| Some(account.identifier.clone()),
                ),
                "boundAccountBalanceAfterHoldLyd": account.as_ref().map(|account| account.available_balance_lyd.clone()),
                "heldAmountLyd": hold.as_ref().and_then(|row| row.get("amount_lyd")).cloned()
                    .or_else(|| transaction.held_amount_lyd.clone().map(Value::String)),
                "canSimulateMobilePushOrQrApproval": async_modes.contains(&transaction.collection_mode.as_str())
                    && transaction.status != "PAID",
                "qrPayload": transaction.qr_payload,
                "deepLinkUrl": transaction.deep_link_url,
                "redirectUrl": transaction.redirect_url,
                "expiresAt": transaction.updated_at,
                "recentWireEvents": events,
            },
        }),
    ))
}

fn checkout_simulate(
    state: &AppState,
    request: &IncomingRequest,
    reference: &str,
    plane: &str,
) -> ApiResult<AppResponse> {
    let transaction =
        find_transaction_any_in_plane(&state.db, reference, plane)?.ok_or_else(|| {
            ApiError::new(
                404,
                "FAKE_TX_NOT_FOUND",
                format!("Transaction {reference} not found"),
            )
        })?;
    let body = request.json_body();
    let action = body
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_body_details("action", "is required"))?;
    if ![
        "APPROVE_PUSH_OR_QR",
        "DECLINE_PUSH_OR_QR",
        "APPROVE_WITH_VARIANCE",
        "FIRE_WEBHOOK_NOW",
        "REPLAY_DUPLICATE_WEBHOOK",
        "FIRE_TAMPERED_WEBHOOK",
    ]
    .contains(&action)
    {
        return Err(invalid_body_details("action", "unknown action"));
    }
    let base_payload = json!({
        "reference": transaction.our_reference,
        "our_reference": transaction.our_reference,
        "provider_reference": transaction.provider_reference,
        "transaction_id": transaction.provider_reference,
        "amount": transaction.normalized_amount_lyd,
        "currency": transaction.currency,
    });
    let today = state.db.business_date();
    match action {
        "APPROVE_PUSH_OR_QR" | "FIRE_WEBHOOK_NOW" => {
            crate::lifecycle::validate_operation(
                &transaction.status,
                crate::lifecycle::Operation::Confirm,
            )?;
            let settled = transaction.normalized_amount_lyd.clone();
            state.db.transaction(|connection| {
                let _ = capture_hold_conn(connection, &today, &transaction.id, None)?;
                crate::db::update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[
                        ("status", json!("PAID")),
                        ("settled_amount_lyd", json!(settled)),
                    ],
                )
            })?;
            let mut payload = base_payload;
            payload["status"] = json!("PAID");
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.paid",
                payload,
                WebhookBehavior::default(),
            )?;
        }
        "APPROVE_WITH_VARIANCE" => {
            crate::lifecycle::validate_operation(
                &transaction.status,
                crate::lifecycle::Operation::Confirm,
            )?;
            let settled = lyd(micros(&transaction.normalized_amount_lyd) + 500);
            let settled_for_tx = settled.clone();
            state.db.transaction(|connection| {
                let _ = capture_hold_conn(connection, &today, &transaction.id, Some(&settled))?;
                crate::db::update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[
                        ("status", json!("PAID")),
                        ("settled_amount_lyd", json!(settled_for_tx)),
                    ],
                )
            })?;
            let mut payload = base_payload;
            payload["amount"] = json!(settled);
            payload["settled_amount"] = json!(settled);
            payload["status"] = json!("PAID");
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.paid",
                payload,
                WebhookBehavior::default(),
            )?;
        }
        "DECLINE_PUSH_OR_QR" => {
            crate::lifecycle::validate_operation(
                &transaction.status,
                crate::lifecycle::Operation::Cancel,
            )?;
            state.db.transaction(|connection| {
                let _ = release_hold_conn(
                    connection,
                    &transaction.id,
                    "Customer rejected push/QR on the simulated mobile app",
                )?;
                crate::db::update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[("status", json!("FAILED"))],
                )
            })?;
            let mut payload = base_payload;
            payload["status"] = json!("FAILED");
            payload["error"] = json!("CUSTOMER_REJECTED");
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.failed",
                payload,
                WebhookBehavior::default(),
            )?;
        }
        "REPLAY_DUPLICATE_WEBHOOK" => {
            let mut payload = base_payload;
            payload["status"] = json!("PAID");
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.paid",
                payload,
                WebhookBehavior {
                    duplicate_count: 2.0,
                    ..WebhookBehavior::default()
                },
            )?;
        }
        "FIRE_TAMPERED_WEBHOOK" => {
            let mut payload = base_payload;
            payload["status"] = json!("PAID");
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.paid",
                payload,
                WebhookBehavior {
                    corrupt_signature_chance_percent: 100.0,
                    ..WebhookBehavior::default()
                },
            )?;
        }
        _ => {}
    }
    Ok(AppResponse::json(
        200,
        json!({"ok": true, "action": action, "transactionId": transaction.id, "plane": plane}),
    ))
}

fn clearing_statement(
    state: &AppState,
    request: &IncomingRequest,
    plane: &str,
) -> ApiResult<AppResponse> {
    let body = request.json_body();
    let statement = generate_clearing_statement_in_plane(
        &state.db,
        &ClearingFilters {
            from: body.get("from").and_then(Value::as_str),
            to: body.get("to").and_then(Value::as_str),
            gateway_code: body.get("gatewayCode").and_then(Value::as_str),
            merchant_id: body.get("merchantId").and_then(Value::as_str),
            include_settled: body
                .get("includeSettled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            include_included: body
                .get("includeIncluded")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        },
        plane,
    )?;
    Ok(AppResponse::json(
        200,
        json!({
            "rows": statement.rows,
            "totals": {
                "grossLyd": statement.gross_lyd,
                "refundsLyd": statement.refunds_lyd,
                "netLyd": statement.net_lyd,
                "feesLyd": statement.fees_lyd,
            },
            "csv": statement.csv,
        }),
    ))
}

// ---------------------------------------------------------------------------------------------
// Hosted pages
// ---------------------------------------------------------------------------------------------

fn hosted_session(state: &AppState, id: &str, plane: &str) -> ApiResult<AppResponse> {
    let transaction = transaction_for(state, id, plane)?;
    let action_token = sign_jwt(
        &[
            ("sub", json!(transaction.id)),
            ("role", json!(HOSTED_ACTION_ROLE)),
            ("jti", json!(uuid_v7())),
        ],
        &state.config.jwt_secret,
        HOSTED_ACTION_TTL_SECONDS,
    );
    Ok(AppResponse::json(
        200,
        json!({
            "transaction": public_hosted_transaction(&transaction),
            "rail": resolve_rail(&transaction.rail_code).map(descriptor_json),
            "action_token": action_token,
        }),
    ))
}

fn public_hosted_transaction(transaction: &Transaction) -> Value {
    let mut object = transaction_json(transaction);
    if let Some(map) = object.as_object_mut() {
        map.remove("expected_otp");
        map.remove("webhook_url");
    }
    object
}

fn hosted_action(
    state: &AppState,
    request: &IncomingRequest,
    id: &str,
    plane: &str,
) -> ApiResult<AppResponse> {
    let transaction = transaction_for(state, id, plane)?;
    if !consume_hosted_action_token(
        state,
        request.header("x-hosted-action-token"),
        &transaction.id,
    ) {
        return Err(ApiError::new(
            401,
            "HOSTED_ACTION_TOKEN_REQUIRED",
            "A valid single-use X-Hosted-Action-Token for this session is required",
        ));
    }
    let body = request.json_body();
    let action = body
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_body_details("action", "is required"))?;
    let base = state.config.public_origin();
    let payload = json!({
        "reference": transaction.our_reference,
        "provider_reference": transaction.provider_reference,
        "transaction_id": transaction.provider_reference,
        "amount": transaction.normalized_amount_lyd,
        "currency": transaction.currency,
        "status": "PAID",
    });
    let mut redirect_url = transaction
        .return_url
        .clone()
        .unwrap_or_else(|| format!("{base}/hosted/done"));
    let today = state.db.business_date();
    match action {
        "APPROVE" | "APPROVE_TAMPERED" => {
            crate::lifecycle::validate_operation(
                &transaction.status,
                crate::lifecycle::Operation::Confirm,
            )?;
            let settled = transaction.normalized_amount_lyd.clone();
            state.db.transaction(|connection| {
                let _ = capture_hold_conn(connection, &today, &transaction.id, None)?;
                crate::db::update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[
                        ("status", json!("PAID")),
                        ("settled_amount_lyd", json!(settled)),
                    ],
                )
            })?;
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.paid",
                payload,
                WebhookBehavior::default(),
            )?;
            if action == "APPROVE_TAMPERED" {
                let separator = if redirect_url.contains('?') { "&" } else { "?" };
                redirect_url = format!("{redirect_url}{separator}status=failed&amount=0.01");
            }
        }
        "DROP_WEBHOOK" => {
            crate::lifecycle::validate_operation(
                &transaction.status,
                crate::lifecycle::Operation::Confirm,
            )?;
            update_transaction(
                &state.db,
                &transaction.id,
                &[("status", json!("AWAITING_ACTION"))],
            )?;
        }
        "ABANDON" => {
            crate::lifecycle::validate_operation(
                &transaction.status,
                crate::lifecycle::Operation::Confirm,
            )?;
            update_transaction(
                &state.db,
                &transaction.id,
                &[("status", json!("AWAITING_ACTION"))],
            )?;
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.paid",
                payload,
                WebhookBehavior {
                    delay_seconds: 30.0,
                    ..WebhookBehavior::default()
                },
            )?;
        }
        "DECLINE" => {
            crate::lifecycle::validate_operation(
                &transaction.status,
                crate::lifecycle::Operation::Cancel,
            )?;
            state.db.transaction(|connection| {
                let _ = release_hold_conn(
                    connection,
                    &transaction.id,
                    "Customer declined on the hosted page",
                )?;
                crate::db::update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[("status", json!("FAILED"))],
                )
            })?;
            let mut failed_payload = payload;
            failed_payload["status"] = json!("FAILED");
            failed_payload["error"] = json!("INSUFFICIENT_FUNDS");
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.failed",
                failed_payload,
                WebhookBehavior::default(),
            )?;
            redirect_url = transaction.cancel_url.clone().unwrap_or(redirect_url);
        }
        "CANCEL" => {
            crate::lifecycle::validate_operation(
                &transaction.status,
                crate::lifecycle::Operation::Cancel,
            )?;
            state.db.transaction(|connection| {
                let _ = release_hold_conn(
                    connection,
                    &transaction.id,
                    "Customer cancelled on the hosted page",
                )?;
                crate::db::update_transaction_conn(
                    connection,
                    &transaction.id,
                    &[("status", json!("CANCELLED"))],
                )
            })?;
            redirect_url = transaction.cancel_url.clone().unwrap_or(redirect_url);
        }
        _ => return Err(invalid_body_details("action", "unknown action")),
    }
    state.hub.broadcast(
        "hosted.action",
        json!({"transactionId": transaction.id, "action": action, "plane": plane}),
    );
    let updated = transaction_for(state, &transaction.id, plane)?;
    Ok(AppResponse::json(
        200,
        json!({
            "ok": true,
            "action": action,
            "redirect_url": redirect_url,
            "transaction": public_hosted_transaction(&updated),
        }),
    ))
}

// ---------------------------------------------------------------------------------------------
// Seeder sync
// ---------------------------------------------------------------------------------------------

fn bulk_seed(state: &AppState, request: &IncomingRequest, plane: &str) -> ApiResult<AppResponse> {
    let parsed: Value = if request
        .content_type()
        .is_some_and(|value| value.starts_with("text/plain"))
    {
        let raw = request.raw_text();
        let items: Vec<Value> = raw
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .collect();
        json!({ "transactions": items, "events": [] })
    } else {
        let body = request.json_body();
        if body.is_array() {
            json!({ "transactions": body, "events": [] })
        } else {
            body
        }
    };
    let transactions = parsed
        .get("transactions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let events = parsed
        .get("events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if transactions.len() > 5000 || events.len() > 5000 {
        return Err(invalid_body_details(
            "transactions",
            "at most 5000 rows per batch",
        ));
    }
    let allowed = allowed_webhook_hosts(&state.config);
    let inserted = state.db.transaction(|connection| {
        for value in &transactions {
            let transaction = transaction_from_seed(value, &allowed, plane)?;
            crate::db::insert_transaction_conn(connection, &transaction)?;
        }
        for value in &events {
            let event = event_from_seed(value)?;
            crate::db::insert_step_event_conn(connection, &event)?;
        }
        Ok((transactions.len(), events.len()))
    })?;
    state.hub.broadcast(
        "seeder.bulk",
        json!({"transactions": inserted.0, "events": inserted.1}),
    );
    Ok(AppResponse::json(
        200,
        json!({
            "ok": true,
            "insertedTransactions": inserted.0,
            "insertedEvents": inserted.1,
            "at": now_iso(),
        }),
    ))
}

fn transaction_from_seed(value: &Value, allowed: &[String], plane: &str) -> ApiResult<Transaction> {
    let text = |field: &str| -> ApiResult<String> {
        value
            .get(field)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| invalid_body_details(field, "is required"))
    };
    let optional_text = |field: &str| value.get(field).and_then(Value::as_str).map(str::to_owned);
    let webhook_url = optional_text("webhook_url");
    if let Some(url) = &webhook_url {
        if !webhook_target_allowed(url, allowed) {
            return Err(invalid_body_details("webhook_url", "host is not allowed"));
        }
    }
    Ok(Transaction {
        id: text("id")?,
        gateway_code: text("gateway_code")?,
        rail_code: text("rail_code")?,
        execution_plane: plane.to_owned(),
        env: optional_text("env").unwrap_or_else(|| plane.to_owned()),
        our_reference: text("our_reference")?,
        provider_reference: text("provider_reference")?,
        network_reference: optional_text("network_reference"),
        idempotency_key: optional_text("idempotency_key"),
        requested_amount_wire: text("requested_amount_wire")?,
        normalized_amount_lyd: text("normalized_amount_lyd")?,
        settled_amount_lyd: optional_text("settled_amount_lyd"),
        gateway_fee_lyd: optional_text("gateway_fee_lyd").unwrap_or_else(|| "0.0000".to_owned()),
        currency: optional_text("currency").unwrap_or_else(|| "LYD".to_owned()),
        collection_mode: text("collection_mode")?,
        customer_identifier_masked: optional_text("customer_identifier_masked"),
        expected_otp: optional_text("expected_otp"),
        merchant_id: optional_text("merchant_id"),
        qr_payload: optional_text("qr_payload"),
        deep_link_url: optional_text("deep_link_url"),
        redirect_url: optional_text("redirect_url"),
        account_id: optional_text("account_id"),
        held_amount_lyd: optional_text("held_amount_lyd"),
        status: text("status")?,
        assigned_fail_phase: optional_text("assigned_fail_phase"),
        assigned_failure_mode: optional_text("assigned_failure_mode"),
        inquiry_override_status: optional_text("inquiry_override_status"),
        return_url: optional_text("return_url"),
        cancel_url: optional_text("cancel_url"),
        webhook_url,
        is_seeded_historical: value
            .get("is_seeded_historical")
            .and_then(Value::as_i64)
            .unwrap_or(1),
        created_at: text("created_at")?,
        updated_at: text("updated_at")?,
    })
}

fn event_from_seed(value: &Value) -> ApiResult<SeedStepEvent> {
    let text = |field: &str| -> ApiResult<String> {
        value
            .get(field)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| invalid_body_details(field, "is required"))
    };
    Ok(SeedStepEvent {
        id: text("id")?,
        transaction_id: value
            .get("transaction_id")
            .and_then(Value::as_str)
            .map(str::to_owned),
        gateway_code: text("gateway_code")?,
        phase: text("phase")?,
        method: text("method")?,
        path: text("path")?,
        request_headers_json: crate::redact::redact_headers_json(
            value
                .get("request_headers_json")
                .and_then(Value::as_str)
                .unwrap_or("{}"),
        )
        .unwrap_or_else(|| {
            value
                .get("request_headers_json")
                .and_then(Value::as_str)
                .unwrap_or("{}")
                .to_owned()
        }),
        request_body_raw: value
            .get("request_body_raw")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        response_status: value.get("response_status").and_then(Value::as_i64),
        response_body_raw: value
            .get("response_body_raw")
            .and_then(Value::as_str)
            .map(str::to_owned),
        injected_fault: value
            .get("injected_fault")
            .and_then(Value::as_str)
            .map(str::to_owned),
        duration_ms: value
            .get("duration_ms")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        created_at: text("created_at")?,
    })
}

fn transaction_json(transaction: &Transaction) -> Value {
    json!({
        "id": transaction.id,
        "gateway_code": transaction.gateway_code,
        "rail_code": transaction.rail_code,
        "execution_plane": transaction.execution_plane,
        "env": transaction.env,
        "our_reference": transaction.our_reference,
        "provider_reference": transaction.provider_reference,
        "network_reference": transaction.network_reference,
        "idempotency_key": transaction.idempotency_key,
        "requested_amount_wire": transaction.requested_amount_wire,
        "normalized_amount_lyd": transaction.normalized_amount_lyd,
        "settled_amount_lyd": transaction.settled_amount_lyd,
        "gateway_fee_lyd": transaction.gateway_fee_lyd,
        "currency": transaction.currency,
        "collection_mode": transaction.collection_mode,
        "customer_identifier_masked": transaction.customer_identifier_masked,
        "expected_otp": transaction.expected_otp,
        "merchant_id": transaction.merchant_id,
        "qr_payload": transaction.qr_payload,
        "deep_link_url": transaction.deep_link_url,
        "redirect_url": transaction.redirect_url,
        "account_id": transaction.account_id,
        "held_amount_lyd": transaction.held_amount_lyd,
        "status": transaction.status,
        "assigned_fail_phase": transaction.assigned_fail_phase,
        "assigned_failure_mode": transaction.assigned_failure_mode,
        "inquiry_override_status": transaction.inquiry_override_status,
        "return_url": transaction.return_url,
        "cancel_url": transaction.cancel_url,
        "webhook_url": transaction.webhook_url,
        "is_seeded_historical": transaction.is_seeded_historical,
        "created_at": transaction.created_at,
        "updated_at": transaction.updated_at,
    })
}

fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.chars().enumerate().all(|(index, ch)| match index {
            8 | 13 | 18 | 23 => ch == '-',
            _ => ch.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(method: &str, path: &str, body: &str) -> IncomingRequest {
        let mut query = BTreeMap::new();
        query.insert("limit".to_owned(), "10".to_owned());
        IncomingRequest {
            method: method.to_owned(),
            path: path.to_owned(),
            query,
            headers: BTreeMap::new(),
            body: body.as_bytes().to_vec(),
            peer: Some(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)),
            client_ip: Some(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)),
        }
    }

    fn with_header(mut request: IncomingRequest, name: &str, value: &str) -> IncomingRequest {
        request.headers.insert(name.to_owned(), value.to_owned());
        request
    }

    fn signature(secret: &str, request: &IncomingRequest) -> String {
        let timestamp = chrono::Utc::now().timestamp();
        format!(
            "t={timestamp},v1={}",
            request_signature(secret, request, timestamp).expect("signature")
        )
    }

    #[test]
    fn signed_control_and_seeder_requests_are_accepted() {
        let secret = "control-secret-Rk7Qm2Xv9Lp4Zn8Bc3Wd";
        let base = request("POST", "/control/accounts", "{\"railCode\":\"edfali\"}");
        let signed = with_header(
            base.clone(),
            CONTROL_SIGNATURE_HEADER,
            &signature(secret, &base),
        );
        assert!(secret_request_authorized(
            secret,
            &signed,
            CONTROL_TOKEN_HEADER,
            CONTROL_SIGNATURE_HEADER
        ));
        let token = with_header(base.clone(), CONTROL_TOKEN_HEADER, secret);
        assert!(secret_request_authorized(
            secret,
            &token,
            CONTROL_TOKEN_HEADER,
            CONTROL_SIGNATURE_HEADER
        ));
        let seeder = state_with_control_token();
        let handshake = request("POST", "/internal/seeder-handshake", "{}");
        let signed = with_header(
            handshake.clone(),
            SEEDER_SIGNATURE_HEADER,
            &signature(&seeder.config.seeder_token, &handshake),
        );
        assert!(seeder_authorized(&seeder, &signed));
    }

    #[test]
    fn signatures_reject_tampering_staleness_and_downgrade_attempts() {
        let secret = "control-secret-Rk7Qm2Xv9Lp4Zn8Bc3Wd";
        let base = request("POST", "/control/accounts", "{\"railCode\":\"edfali\"}");
        let header = signature(secret, &base);
        let mut tampered = base.clone();
        tampered.body = b"{\"railCode\":\"sadad\"}".to_vec();
        assert!(!request_signature_valid(secret, &tampered, &header));
        let mut other_path = base.clone();
        other_path.path = "/control/scenarios".to_owned();
        assert!(!request_signature_valid(secret, &other_path, &header));
        let mut other_query = base.clone();
        other_query
            .query
            .insert("limit".to_owned(), "11".to_owned());
        assert!(!request_signature_valid(secret, &other_query, &header));
        // A different secret cannot sign for this one.
        let wrong_secret = with_header(
            base.clone(),
            CONTROL_SIGNATURE_HEADER,
            &signature("another-control-secret-Value-123", &base),
        );
        assert!(!secret_request_authorized(
            secret,
            &wrong_secret,
            CONTROL_TOKEN_HEADER,
            CONTROL_SIGNATURE_HEADER
        ));
        // A stale timestamp outside the tolerance window is refused.
        let stale_timestamp = chrono::Utc::now().timestamp() - SIGNATURE_TOLERANCE_SECONDS - 1;
        let stale = format!(
            "t={stale_timestamp},v1={}",
            request_signature(secret, &base, stale_timestamp).expect("signature")
        );
        assert!(!request_signature_valid(secret, &base, &stale));
        // A present but invalid signature fails closed even with a valid bearer token.
        let downgrade = with_header(
            with_header(base.clone(), CONTROL_TOKEN_HEADER, secret),
            CONTROL_SIGNATURE_HEADER,
            "t=1,v1=deadbeef",
        );
        assert!(!secret_request_authorized(
            secret,
            &downgrade,
            CONTROL_TOKEN_HEADER,
            CONTROL_SIGNATURE_HEADER
        ));
        // Malformed headers never panic or pass.
        for header in ["", "t=x,v1=aa", "v1=aa", "t=123", "t=123,v1="] {
            assert!(!request_signature_valid(secret, &base, header));
        }
    }

    #[tokio::test]
    async fn production_requires_control_token_and_provider_auth_at_startup() {
        let mut config = crate::config::Config::test_config(":memory:");
        config.node_env = "production".to_owned();
        config.allow_in_production = true;
        config.require_provider_auth = true;
        let error =
            crate::state::AppState::new(config.clone()).expect_err("control token required");
        assert_eq!(error.code, "FAKE_RAILS_WEAK_CREDENTIALS");
        config.require_provider_auth = false;
        config.control_token = Some("control-secret-Rk7Qm2Xv9Lp4Zn8Bc3Wd".to_owned());
        let error =
            crate::state::AppState::new(config.clone()).expect_err("provider auth required");
        assert_eq!(error.code, "FAKE_RAILS_INSECURE_PROVIDER_AUTH");
        config.require_provider_auth = true;
        let state = crate::state::AppState::new(config).expect("state");
        let request = request("GET", "/accounts", "");
        let error = handle_control(&state, &request)
            .await
            .expect_err("production control");
        assert_eq!(error.code, "FAKE_RAILS_CONTROL_UNAUTHORIZED");
        assert_eq!(error.status, 401);
    }

    fn state_with_control_token() -> AppState {
        let config = crate::config::Config {
            control_token: Some("control-secret-Rk7Qm2Xv9Lp4Zn8Bc3Wd".to_owned()),
            ..crate::config::Config::test_config(":memory:")
        };
        AppState::new(config).expect("state")
    }
}
