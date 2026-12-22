//! The tester portal API (`/portal-api`), the service-to-service control plane (`/control`) and
//! the public hosted pages. Ported from `api/portal/**` and `api/control/index.ts`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::{json, Value};

use crate::accounts::{
    adjust_account_in_plane, capture_hold_conn, create_account_in_plane, get_account_in_plane,
    list_account_holds, list_account_movements, list_accounts_in_plane,
    list_accounts_page_in_plane, list_clearing_pools_in_plane, list_clearing_rows_in_plane,
    mark_statement_included_in_plane, refund_transaction_conn, release_hold_conn,
    reset_accounts_in_plane, restore_preset_account_in_plane, AccountFilters, AdjustAccount,
    ClearingFilters, NewAccount,
};
use crate::chaos::{
    apply_preset, default_scenario, descriptor_json, get_scenario_in_plane,
    list_scenarios_in_plane, merge_scenario, reset_all_scenarios_in_plane, resolve_rail,
    save_scenario_in_plane, RailDescriptor, RAIL_DESCRIPTORS,
};
use crate::crypto::{
    constant_time_eq, hex_lower, hmac_sha256, sha256_hex, sign_jwt, verify_jwt, JWT_TTL_SECONDS,
};
use crate::db::{
    find_transaction_any_in_plane, list_step_events, list_transactions, now_iso, uuid_v7,
    SeedStepEvent, Transaction, TransactionFilters,
};
use crate::error::{invalid_body_details, ApiError, ApiResult};
use crate::http::{AppResponse, IncomingRequest};
use crate::money::{lyd, micros};
use crate::refunds::RefundRequestIdentity;
use crate::sql_compat::OptionalExtension;
use crate::state::AppState;
use crate::statements::{
    apply_anomalies, csv_row, statement_xlsx, to_csv, Anomalies, StatementLine, SETTLED_STATUSES,
};
use crate::webhook::{
    allowed_webhook_hosts, webhook_target_allowed, DispatchInput, WebhookBehavior,
};

pub const HOSTED_ACTION_ROLE: &str = "FAKE_RAILS_HOSTED_ACTION";
pub const SSE_TICKET_ROLE: &str = "FAKE_RAILS_SSE_TICKET";
pub const HOSTED_ACTION_TTL_SECONDS: i64 = 15 * 60;
pub const SSE_TICKET_TTL_SECONDS: i64 = 30;
pub const TESTER_ROLE: &str = "FAKE_RAILS_TESTER";
pub const ADMIN_ROLE: &str = "FAKE_RAILS_ADMIN";
pub const PORTAL_SESSION_COOKIE: &str = "fake_rails_session";
pub const CSRF_HEADER: &str = "x-csrf-token";
const PORTAL_USERS_ENV: &str = "FAKE_RAILS_PORTAL_USERS";
/// Maximum accepted statement fee-variance amount (999,999,999.9999 LYD), safely inside both
/// exact 4-decimal micros (i64) and f64 round-trip precision.
const MAX_FEE_VARIANCE_AMOUNT: i64 = 9_999_999_999_999; // scaled by 10^4

#[derive(Clone)]
struct PortalUserSpec {
    username: String,
    password: Option<String>,
    password_hash: Option<String>,
    role: String,
    execution_plane_scope: Option<String>,
    merchant_scope: Option<String>,
    legacy_admin: bool,
}

impl std::fmt::Debug for PortalUserSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortalUserSpec")
            .field("username", &self.username)
            .field("role", &self.role)
            .field("execution_plane_scope", &self.execution_plane_scope)
            .field("merchant_scope", &self.merchant_scope)
            .field("legacy_admin", &self.legacy_admin)
            .field(
                "credentials",
                &if self.password.is_some() || self.password_hash.is_some() {
                    "[REDACTED]"
                } else {
                    "<none>"
                },
            )
            .finish()
    }
}

#[derive(Clone)]
struct PortalPrincipal {
    username: String,
    role: String,
    execution_plane_scope: Option<String>,
    merchant_scope: Option<String>,
    legacy_admin: bool,
}

#[derive(Clone)]
struct PortalSession {
    jti: String,
    username: String,
    role: String,
    execution_plane_scope: Option<String>,
    merchant_scope: Option<String>,
    csrf_token: String,
    legacy_admin: bool,
    expires_at: i64,
}

impl std::fmt::Debug for PortalSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortalSession")
            .field("jti", &self.jti)
            .field("username", &self.username)
            .field("role", &self.role)
            .field("execution_plane_scope", &self.execution_plane_scope)
            .field("merchant_scope", &self.merchant_scope)
            .field("legacy_admin", &self.legacy_admin)
            .field("expires_at", &self.expires_at)
            .field("csrf_token", &"[REDACTED]")
            .finish()
    }
}

#[derive(Clone)]
struct AuthContext {
    actor: String,
    role: Option<String>,
    legacy_admin: bool,
    jti: Option<String>,
    csrf_token: Option<String>,
    #[allow(dead_code)]
    via_cookie: bool,
    execution_plane_scope: Option<String>,
    merchant_scope: Option<String>,
}

impl AuthContext {
    fn service(actor: &str) -> Self {
        Self {
            actor: actor.to_owned(),
            role: None,
            legacy_admin: false,
            jti: None,
            csrf_token: None,
            via_cookie: false,
            execution_plane_scope: None,
            merchant_scope: None,
        }
    }
}

impl std::fmt::Debug for AuthContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthContext")
            .field("actor", &self.actor)
            .field("role", &self.role)
            .field("legacy_admin", &self.legacy_admin)
            .field("jti", &self.jti)
            .field("via_cookie", &self.via_cookie)
            .field("execution_plane_scope", &self.execution_plane_scope)
            .field("merchant_scope", &self.merchant_scope)
            .finish()
    }
}

/// Role policy for state-changing tester portal routes. The legacy single-admin fallback keeps
/// full access (with `FAKE_RAILS_TESTER` for backward-compatible `/auth/me` payloads), while
/// configured `FAKE_RAILS_TESTER` users are read-only and configured `FAKE_RAILS_ADMIN` users can
/// mutate state.
#[must_use]
pub fn role_can_mutate(role: &str, legacy_admin: bool) -> bool {
    legacy_admin || role == ADMIN_ROLE
}

fn portal_config_error(message: impl Into<String>) -> ApiError {
    ApiError::new(500, "CONFIG_ERROR", message.into())
}

/// Validates `FAKE_RAILS_PORTAL_USERS` JSON without returning credentials.
pub fn validate_portal_users_env(raw: Option<&str>) -> ApiResult<()> {
    parse_portal_users(raw).map(|_| ())
}

fn parse_portal_users(raw: Option<&str>) -> ApiResult<Vec<PortalUserSpec>> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(Vec::new());
    };
    let value: Value = serde_json::from_str(raw).map_err(|error| {
        portal_config_error(format!(
            "FAKE_RAILS_PORTAL_USERS must be valid JSON: {error}"
        ))
    })?;
    let items = match &value {
        Value::Array(items) => items.as_slice(),
        Value::Object(map) => map
            .get("users")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .ok_or_else(|| {
                portal_config_error(
                    "FAKE_RAILS_PORTAL_USERS must be an array or an object with a 'users' array",
                )
            })?,
        _ => {
            return Err(portal_config_error(
                "FAKE_RAILS_PORTAL_USERS must be an array of user objects",
            ))
        }
    };
    let mut users = Vec::with_capacity(items.len());
    let mut seen = std::collections::BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let username = item
            .get("username")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty() && value.len() <= 128)
            .ok_or_else(|| {
                portal_config_error(format!(
                    "FAKE_RAILS_PORTAL_USERS[{index}].username must be 1-128 characters"
                ))
            })?
            .to_owned();
        if !seen.insert(username.clone()) {
            return Err(portal_config_error(format!(
                "FAKE_RAILS_PORTAL_USERS contains a duplicate username '{username}'"
            )));
        }
        let role = item
            .get("role")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(TESTER_ROLE)
            .to_ascii_uppercase();
        if role != ADMIN_ROLE && role != TESTER_ROLE {
            return Err(portal_config_error(format!(
                "FAKE_RAILS_PORTAL_USERS[{index}].role must be {ADMIN_ROLE} or {TESTER_ROLE}"
            )));
        }
        let password = item
            .get("password")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty() && value.len() <= 512)
            .map(str::to_owned);
        let password_hash = match item
            .get("passwordHash")
            .or_else(|| item.get("password_hash"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(raw_hash) => Some(normalize_password_hash(raw_hash, index)?),
            None => None,
        };
        if password.is_none() && password_hash.is_none() {
            return Err(portal_config_error(format!(
                "FAKE_RAILS_PORTAL_USERS[{index}] requires password or passwordHash"
            )));
        }
        if let Some(value) = item.get("password") {
            if value.as_str().is_none() {
                return Err(portal_config_error(format!(
                    "FAKE_RAILS_PORTAL_USERS[{index}].password must be a string"
                )));
            }
            if password.is_none() {
                return Err(portal_config_error(format!(
                    "FAKE_RAILS_PORTAL_USERS[{index}].password must be 1-512 characters"
                )));
            }
        }
        let execution_plane_scope = match item
            .get("executionPlane")
            .or_else(|| item.get("execution_plane"))
            .or_else(|| item.get("plane"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(plane) => {
                let normalized = plane.to_ascii_uppercase();
                if !matches!(normalized.as_str(), "SANDBOX" | "LIVE") {
                    return Err(portal_config_error(format!(
                        "FAKE_RAILS_PORTAL_USERS[{index}].executionPlane must be SANDBOX or LIVE"
                    )));
                }
                Some(normalized)
            }
            None => None,
        };
        let merchant_scope = item
            .get("merchantScope")
            .or_else(|| item.get("merchant_scope"))
            .or_else(|| item.get("merchantId"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        users.push(PortalUserSpec {
            username,
            password,
            password_hash,
            role,
            execution_plane_scope,
            merchant_scope,
            legacy_admin: false,
        });
    }
    Ok(users)
}

fn normalize_password_hash(raw: &str, index: usize) -> ApiResult<String> {
    let raw = raw.trim();
    let hash = raw
        .strip_prefix("sha256:")
        .or_else(|| raw.strip_prefix("sha256$"))
        .or_else(|| raw.strip_prefix("sha256="))
        .unwrap_or(raw);
    if hash.len() != 64 || !hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(portal_config_error(format!(
            "FAKE_RAILS_PORTAL_USERS[{index}].passwordHash must be a sha256:<64 hex> digest"
        )));
    }
    Ok(hash.to_ascii_lowercase())
}

fn load_portal_users(config: &crate::config::Config) -> ApiResult<Vec<PortalUserSpec>> {
    if let Some(raw) = config
        .portal_users
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return parse_portal_users(Some(raw));
    }
    let env_raw = std::env::var(PORTAL_USERS_ENV).ok();
    parse_portal_users(env_raw.as_deref())
}

fn authenticate_portal_user(
    config: &crate::config::Config,
    configured: &[PortalUserSpec],
    username: &str,
    password: &str,
) -> Option<PortalPrincipal> {
    let supplied_user_hash = sha256_hex(username.as_bytes());
    let supplied_password_hash = sha256_hex(password.as_bytes());
    for user in configured {
        let user_matches =
            constant_time_eq(&supplied_user_hash, &sha256_hex(user.username.as_bytes()));
        let password_matches = match (&user.password_hash, &user.password) {
            (Some(hash), _) => constant_time_eq(&supplied_password_hash, hash),
            (None, Some(plain)) => {
                constant_time_eq(&supplied_password_hash, &sha256_hex(plain.as_bytes()))
            }
            _ => false,
        };
        if user_matches && password_matches {
            return Some(PortalPrincipal {
                username: user.username.clone(),
                role: user.role.clone(),
                execution_plane_scope: user.execution_plane_scope.clone(),
                merchant_scope: user.merchant_scope.clone(),
                legacy_admin: false,
            });
        }
    }
    // The legacy single-admin fallback is only available when no scoped portal users are
    // configured; once FAKE_RAILS_PORTAL_USERS exists it must not bypass role/merchant scopes.
    if configured.is_empty() {
        let legacy_user_matches = constant_time_eq(
            &supplied_user_hash,
            &sha256_hex(config.admin_user.as_bytes()),
        );
        let legacy_password_matches = constant_time_eq(
            &supplied_password_hash,
            &sha256_hex(config.admin_password.as_bytes()),
        );
        if legacy_user_matches && legacy_password_matches {
            return Some(PortalPrincipal {
                username: config.admin_user.clone(),
                role: TESTER_ROLE.to_owned(),
                execution_plane_scope: None,
                merchant_scope: None,
                legacy_admin: true,
            });
        }
    }
    None
}

fn portal_idle_timeout_ms() -> i64 {
    std::env::var("FAKE_RAILS_PORTAL_IDLE_SECONDS")
        .ok()
        .and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(3600)
        .saturating_mul(1000)
}

/// Fingerprint of the configured principal's role/scope/secret material. Sessions are bound to
/// this value so a password, role, scope or configured-user removal invalidates all sessions on
/// every replica (without needing a list of prior passwords).
fn portal_user_fingerprint(
    config: &crate::config::Config,
    configured: &[PortalUserSpec],
    principal: &PortalPrincipal,
) -> String {
    if principal.legacy_admin {
        return sha256_hex(
            format!("legacy:{}:{}", config.admin_user, config.admin_password).as_bytes(),
        );
    }
    let Some(user) = configured.iter().find(|user| {
        user.username == principal.username
            && user.role == principal.role
            && user.execution_plane_scope == principal.execution_plane_scope
            && user.merchant_scope == principal.merchant_scope
    }) else {
        return String::new();
    };
    let secret = user
        .password_hash
        .clone()
        .unwrap_or_else(|| sha256_hex(user.password.as_deref().unwrap_or_default().as_bytes()));
    sha256_hex(
        format!(
            "user:{}:{}:{}:{}:{}",
            user.username,
            user.role,
            user.execution_plane_scope.as_deref().unwrap_or_default(),
            user.merchant_scope.as_deref().unwrap_or_default(),
            secret
        )
        .as_bytes(),
    )
}

fn create_portal_session(
    state: &AppState,
    principal: &PortalPrincipal,
    user_fingerprint: &str,
    now_ms: i64,
) -> ApiResult<(String, String)> {
    let jti = uuid_v7();
    let csrf_token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let expires_at = now_ms.saturating_add(JWT_TTL_SECONDS.saturating_mul(1000));
    state.db.execute(
        "INSERT INTO fake_portal_sessions (jti, username, role, execution_plane_scope, merchant_scope, csrf_token, legacy_admin, created_at, last_seen_at, expires_at, revoked_at, user_fingerprint) VALUES (?,?,?,?,?,?,?,?,?,?,NULL,?)",
        crate::params![
            jti.clone(),
            principal.username.clone(),
            principal.role.clone(),
            principal.execution_plane_scope.clone(),
            principal.merchant_scope.clone(),
            csrf_token.clone(),
            i64::from(principal.legacy_admin),
            now_ms,
            now_ms,
            expires_at,
            user_fingerprint.to_owned(),
        ],
    )?;
    Ok((jti, csrf_token))
}

fn unauthorized_session() -> ApiError {
    ApiError::new(401, "UNAUTHENTICATED", "A valid tester session is required")
}

fn load_active_session(
    state: &AppState,
    jti: &str,
    token_subject: &str,
    token_role: &str,
) -> ApiResult<PortalSession> {
    let now = AppState::now_ms();
    let row = state
        .db
        .query_one_json(
            "SELECT jti, username, role, execution_plane_scope, merchant_scope, csrf_token, legacy_admin, expires_at, last_seen_at, revoked_at, user_fingerprint FROM fake_portal_sessions WHERE jti = ?",
            vec![crate::db::text(jti)],
        )?
        .ok_or_else(unauthorized_session)?;
    let session = PortalSession {
        jti: row
            .get("jti")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        username: row
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        role: row
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        execution_plane_scope: row
            .get("execution_plane_scope")
            .and_then(Value::as_str)
            .map(str::to_owned),
        merchant_scope: row
            .get("merchant_scope")
            .and_then(Value::as_str)
            .map(str::to_owned),
        csrf_token: row
            .get("csrf_token")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        legacy_admin: row.get("legacy_admin").and_then(Value::as_i64).unwrap_or(0) != 0,
        expires_at: row.get("expires_at").and_then(Value::as_i64).unwrap_or(0),
    };
    let revoked = row.get("revoked_at").is_some_and(|value| !value.is_null());
    let last_seen_at = row.get("last_seen_at").and_then(Value::as_i64).unwrap_or(0);
    let stored_fingerprint = row
        .get("user_fingerprint")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if session.jti.is_empty()
        || session.username.is_empty()
        || session.csrf_token.is_empty()
        || session.username != token_subject
        || session.role != token_role
        || !matches!(session.role.as_str(), TESTER_ROLE | ADMIN_ROLE)
        || revoked
        || session.expires_at <= now
        || last_seen_at <= 0
        || now.saturating_sub(last_seen_at) > portal_idle_timeout_ms()
    {
        if !session.jti.is_empty() {
            let _ = state.db.execute(
                "UPDATE fake_portal_sessions SET revoked_at = COALESCE(revoked_at, ?) WHERE jti = ?",
                crate::params![now, session.jti],
            );
        }
        return Err(unauthorized_session());
    }
    let configured = load_portal_users(&state.config).unwrap_or_default();
    let principal = PortalPrincipal {
        username: session.username.clone(),
        role: session.role.clone(),
        execution_plane_scope: session.execution_plane_scope.clone(),
        merchant_scope: session.merchant_scope.clone(),
        legacy_admin: session.legacy_admin,
    };
    let expected_fingerprint = portal_user_fingerprint(&state.config, &configured, &principal);
    if stored_fingerprint.is_empty()
        || expected_fingerprint.is_empty()
        || !constant_time_eq(&stored_fingerprint, &expected_fingerprint)
    {
        let _ = state.db.execute(
            "UPDATE fake_portal_sessions SET revoked_at = COALESCE(revoked_at, ?) WHERE jti = ?",
            crate::params![now, session.jti],
        );
        return Err(unauthorized_session());
    }
    // Touch the idle deadline at most once per 5 seconds to avoid a write per request.
    if now.saturating_sub(last_seen_at) >= 5_000 {
        let _ = state.db.execute(
            "UPDATE fake_portal_sessions SET last_seen_at = ? WHERE jti = ?",
            crate::params![now, session.jti],
        );
    }
    Ok(session)
}

/// Prunes expired/revoked portal sessions, stale login-attempt buckets, expired hosted-action
/// nonces and expired SSE tickets in bounded indexed batches (>200 rows per table can be removed
/// across ticks; each tick is small and indexed so cleanup never scans unbounded tables).
pub fn prune_portal_state(state: &AppState, now_ms: i64) -> ApiResult<(i64, i64, i64, i64)> {
    state.db.transaction(|connection| {
        let sessions = connection.execute(
            "DELETE FROM fake_portal_sessions
              WHERE jti IN (
                SELECT jti FROM fake_portal_sessions
                 WHERE revoked_at IS NOT NULL OR expires_at <= ? OR last_seen_at <= ?
                 ORDER BY expires_at ASC LIMIT 200
              )",
            crate::params![now_ms, now_ms.saturating_sub(portal_idle_timeout_ms())],
        )? as i64;
        let attempts = connection.execute(
            "DELETE FROM fake_portal_login_attempts
              WHERE id IN (
                SELECT id FROM fake_portal_login_attempts
                 WHERE attempted_at <= ?
                 ORDER BY attempted_at ASC LIMIT 200
              )",
            crate::params![now_ms.saturating_sub(state.config.portal_rate_window_ms.max(0))],
        )? as i64;
        let hosted = connection.execute(
            "DELETE FROM fake_hosted_action_uses
              WHERE jti IN (
                SELECT jti FROM fake_hosted_action_uses
                 WHERE expires_at <= ? ORDER BY expires_at ASC LIMIT 200
              )",
            crate::params![now_ms],
        )? as i64;
        let tickets = connection.execute(
            "DELETE FROM fake_sse_ticket_uses
              WHERE jti IN (
                SELECT jti FROM fake_sse_ticket_uses
                 WHERE expires_at <= ? ORDER BY expires_at ASC LIMIT 200
              )",
            crate::params![now_ms],
        )? as i64;
        Ok((sessions, attempts, hosted, tickets))
    })
}

fn parse_cookie_value(header: &str, name: &str) -> Option<String> {
    for part in header.split(';') {
        let part = part.trim();
        if let Some((key, value)) = part.split_once('=') {
            if key.trim() == name {
                return Some(value.trim().to_owned());
            }
        }
    }
    None
}

fn extract_session_token(request: &IncomingRequest) -> (String, bool) {
    let authorization = request.header("authorization").unwrap_or_default().trim();
    if !authorization.is_empty() {
        if let Some(token) = authorization.strip_prefix("Bearer ") {
            let token = token.trim();
            if !token.is_empty() {
                return (token.to_owned(), false);
            }
        }
        // A malformed/non-Bearer Authorization header never falls back to the ambient cookie.
        return (String::new(), false);
    }
    if let Some(cookie) = request.header("cookie") {
        if let Some(value) = parse_cookie_value(cookie, PORTAL_SESSION_COOKIE) {
            if !value.is_empty() {
                return (value, true);
            }
        }
    }
    (String::new(), false)
}

fn session_cookie_header(state: &AppState, token: &str) -> String {
    let secure = if state.config.node_env == "production" {
        "; Secure"
    } else {
        ""
    };
    format!(
        "{PORTAL_SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={JWT_TTL_SECONDS}{secure}"
    )
}

fn clear_session_cookie_header(state: &AppState) -> String {
    let secure = if state.config.node_env == "production" {
        "; Secure"
    } else {
        ""
    };
    format!("{PORTAL_SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}")
}

fn is_mutation_method(method: &str) -> bool {
    matches!(
        method.to_ascii_uppercase().as_str(),
        "POST" | "PUT" | "PATCH" | "DELETE"
    )
}

fn csrf_matches(request: &IncomingRequest, expected: &str) -> bool {
    let supplied = request.header(CSRF_HEADER).unwrap_or_default().trim();
    !supplied.is_empty() && constant_time_eq(supplied, expected)
}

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
        // Validate the hosted single-use action token before idempotency replay can look up a
        // cached response for an unauthenticated caller (finding FR-05).
        if request.method.eq_ignore_ascii_case("POST") {
            let segments: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
            if let ["hosted", "session", id, "action"] = segments.as_slice() {
                let plane = crate::plane::resolve_http_plane(state, request)?;
                let transaction = transaction_for(state, id, &plane, None)?;
                if verify_hosted_action_token(
                    state,
                    request.header("x-hosted-action-token"),
                    &transaction.id,
                )
                .is_none()
                {
                    return Err(ApiError::new(
                        401,
                        "HOSTED_ACTION_TOKEN_REQUIRED",
                        "A valid single-use X-Hosted-Action-Token for this session is required",
                    ));
                }
            }
        }
        return handle_authenticated(
            state,
            request,
            AuthContext::service("payer"),
            false,
            "portal",
        )
        .await;
    }
    if path.starts_with("/internal/") {
        if !seeder_authorized(state, request) {
            return Err(ApiError::new(
                401,
                "INVALID_SEEDER_TOKEN",
                "A valid X-Fake-Rails-Seeder-Token header or X-Fake-Rails-Seeder-Signature is required",
            ));
        }
        return handle_authenticated(
            state,
            request,
            AuthContext::service("seeder"),
            false,
            "portal",
        )
        .await;
    }
    if path == "/transactions/stream" {
        if let Some(ticket) = request.query.get("ticket") {
            let Some(claims) = consume_sse_ticket(state, ticket) else {
                return Err(ApiError::new(
                    401,
                    "UNAUTHENTICATED",
                    "The stream ticket is invalid, expired or already used",
                ));
            };
            let mut auth = AuthContext::service(&claims.username);
            auth.execution_plane_scope = Some(claims.plane);
            auth.merchant_scope = claims.merchant_scope;
            return handle_authenticated(state, request, auth, false, "portal").await;
        }
    }
    let (token, via_cookie) = extract_session_token(request);
    let payload = if token.is_empty() {
        None
    } else {
        verify_jwt(&token, &state.config.jwt_secret)
    };
    let Some(payload) = payload else {
        return Err(unauthorized_session());
    };
    let token_role = payload
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !matches!(token_role, TESTER_ROLE | ADMIN_ROLE) {
        return Err(unauthorized_session());
    }
    let subject = payload
        .get("sub")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let jti = payload
        .get("jti")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if subject.is_empty() || jti.is_empty() {
        return Err(unauthorized_session());
    }
    let session = load_active_session(state, jti, subject, token_role)?;
    let method = request.method.to_ascii_uppercase();
    if via_cookie && is_mutation_method(&method) && !csrf_matches(request, &session.csrf_token) {
        return Err(ApiError::new(
            403,
            "CSRF_TOKEN_INVALID",
            "A valid X-CSRF-Token header is required for cookie-authenticated mutations",
        ));
    }
    if path != "/auth/logout"
        && is_mutation_method(&method)
        && !role_can_mutate(&session.role, session.legacy_admin)
    {
        return Err(ApiError::new(
            403,
            "ROLE_FORBIDDEN",
            format!("This portal role is read-only; {ADMIN_ROLE} is required for state-changing actions"),
        ));
    }
    let auth = AuthContext {
        actor: session.username.clone(),
        role: Some(session.role.clone()),
        legacy_admin: session.legacy_admin,
        jti: Some(session.jti.clone()),
        csrf_token: Some(session.csrf_token.clone()),
        via_cookie,
        execution_plane_scope: session.execution_plane_scope.clone(),
        merchant_scope: session.merchant_scope.clone(),
    };
    handle_authenticated(state, request, auth, true, "portal").await
}

/// `/control/*`. The Sandbox core plane presents `x-fake-rails-control-token` (or a signed
/// `x-fake-rails-control-signature`).
pub async fn handle_control(state: &AppState, request: &IncomingRequest) -> ApiResult<AppResponse> {
    let expected = state.config.control_token.clone().unwrap_or_default();
    if expected.is_empty() {
        if !matches!(state.config.node_env.as_str(), "development" | "test") {
            return Err(ApiError::new(
                503,
                "FAKE_RAILS_CONTROL_DISABLED",
                "The Fake Rails control plane requires FAKE_RAILS_CONTROL_TOKEN outside development/test",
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
    handle_authenticated(
        state,
        request,
        AuthContext::service("sandbox-control"),
        false,
        "control",
    )
    .await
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

fn advisory_lock_bucket_conn(
    connection: &crate::sql_compat::Connection,
    bucket: &str,
) -> ApiResult<()> {
    if connection.is_postgres() {
        let mut hash: u64 = 0xcbf29ce484222325;
        for byte in format!("portal-login:{bucket}").bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        let key = hash as i64;
        connection.query_row(
            "SELECT count(*)::int8 FROM (SELECT pg_advisory_xact_lock(?)) locked",
            crate::params![key],
            |row| row.get::<_, i64>(0),
        )?;
    }
    Ok(())
}

enum LoginAttempt {
    Locked,
    Invalid,
    Authenticated(PortalPrincipal),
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
    let configured = load_portal_users(&state.config)?;
    let attempt = state.db.transaction(|connection| {
        let now = AppState::now_ms();
        let cutoff = now.saturating_sub(state.config.portal_rate_window_ms.max(0));
        let mut locks = vec![ip_bucket.as_str()];
        if !attempted_user.is_empty() {
            locks.push(account_bucket.as_str());
        }
        locks.sort_unstable();
        locks.dedup();
        for bucket in locks {
            advisory_lock_bucket_conn(connection, bucket)?;
        }
        let ip_failures: i64 = connection.query_row(
            "SELECT COUNT(*) FROM fake_portal_login_attempts WHERE bucket = ? AND attempted_at > ?",
            crate::params![ip_bucket.as_str(), cutoff],
            |row| row.get(0),
        )?;
        let account_failures: i64 = if attempted_user.is_empty() {
            0
        } else {
            connection.query_row(
                "SELECT COUNT(*) FROM fake_portal_login_attempts WHERE bucket = ? AND attempted_at > ?",
                crate::params![account_bucket.as_str(), cutoff],
                |row| row.get(0),
            )?
        };
        if ip_failures >= i64::from(state.config.portal_rate_limit)
            || (!attempted_user.is_empty()
                && account_failures >= i64::from(state.config.portal_account_lockout))
        {
            return Ok(LoginAttempt::Locked);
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
        let Some(principal) =
            authenticate_portal_user(&state.config, &configured, &username, password)
        else {
            for bucket in [&ip_bucket, &account_bucket] {
                connection.execute(
                    "DELETE FROM fake_portal_login_attempts WHERE bucket = ? AND attempted_at <= ?",
                    crate::params![bucket.as_str(), cutoff],
                )?;
                connection.execute(
                    "INSERT INTO fake_portal_login_attempts (id, bucket, attempted_at) VALUES (?, ?, ?)",
                    crate::params![uuid_v7(), bucket.as_str(), now],
                )?;
            }
            return Ok(LoginAttempt::Invalid);
        };
        for bucket in [&ip_bucket, &account_bucket] {
            connection.execute(
                "DELETE FROM fake_portal_login_attempts WHERE bucket = ?",
                crate::params![bucket.as_str()],
            )?;
        }
        Ok(LoginAttempt::Authenticated(principal))
    })?;
    let principal = match attempt {
        LoginAttempt::Locked => {
            return Err(ApiError::new(
                429,
                "TOO_MANY_ATTEMPTS",
                "Too many failed login attempts; try again later",
            ))
        }
        LoginAttempt::Invalid => {
            return Err(ApiError::new(
                401,
                "INVALID_CREDENTIALS",
                "Invalid username or password",
            ))
        }
        LoginAttempt::Authenticated(principal) => principal,
    };
    let now = AppState::now_ms();
    let fingerprint = portal_user_fingerprint(&state.config, &configured, &principal);
    let (jti, csrf_token) = create_portal_session(state, &principal, &fingerprint, now)?;
    let mut claims = vec![
        ("sub", json!(principal.username.clone())),
        ("role", json!(principal.role.clone())),
        ("jti", json!(jti)),
        ("allowInProduction", json!(state.config.allow_in_production)),
        ("legacyAdmin", json!(principal.legacy_admin)),
    ];
    if let Some(scope) = &principal.execution_plane_scope {
        claims.push(("executionPlane", json!(scope.clone())));
    }
    if let Some(scope) = &principal.merchant_scope {
        claims.push(("merchantScope", json!(scope.clone())));
    }
    let token = sign_jwt(&claims, &state.config.jwt_secret, JWT_TTL_SECONDS);
    let mut user = json!({
        "username": principal.username.clone(),
        "role": principal.role.clone(),
        "allowInProduction": state.config.allow_in_production,
        "environment": environment_label(state),
    });
    if let Some(scope) = &principal.execution_plane_scope {
        user["executionPlane"] = json!(scope);
    }
    if let Some(scope) = &principal.merchant_scope {
        user["merchantScope"] = json!(scope);
    }
    Ok(AppResponse::json(
        200,
        json!({
            "token": token,
            "csrfToken": csrf_token,
            "csrf_token": csrf_token,
            "user": user,
        }),
    )
    .with_header("set-cookie", session_cookie_header(state, &token)))
}

struct SseTicketClaims {
    username: String,
    plane: String,
    merchant_scope: Option<String>,
}

fn consume_sse_ticket(state: &AppState, ticket: &str) -> Option<SseTicketClaims> {
    let payload = verify_jwt(ticket, &state.config.jwt_secret)?;
    if payload.get("role").and_then(Value::as_str) != Some(SSE_TICKET_ROLE) {
        return None;
    }
    let (jti, exp) = (
        payload.get("jti").and_then(Value::as_str)?,
        payload.get("exp").and_then(Value::as_i64)?,
    );
    let now = AppState::now_ms();
    if exp.saturating_mul(1000) <= now {
        return None;
    }
    let plane = payload
        .get("executionPlane")
        .and_then(Value::as_str)
        .unwrap_or(state.config.execution_plane.as_str())
        .to_owned();
    let username = payload
        .get("sub")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let merchant_scope = payload
        .get("merchantScope")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let inserted = state
        .db
        .transaction(|connection| {
            let inserted = connection.execute(
                "INSERT OR IGNORE INTO fake_sse_ticket_uses
                   (jti, execution_plane, username, merchant_scope, expires_at, created_at)
                 VALUES (?,?,?,?,?,?)",
                crate::params![
                    jti.to_owned(),
                    plane.clone(),
                    username.clone(),
                    merchant_scope.clone(),
                    exp.saturating_mul(1000),
                    now,
                ],
            )?;
            Ok(inserted == 1)
        })
        .unwrap_or(false);
    if !inserted {
        return None;
    }
    Some(SseTicketClaims {
        username,
        plane,
        merchant_scope,
    })
}

fn verify_hosted_action_token(
    state: &AppState,
    token: Option<&str>,
    transaction_id: &str,
) -> Option<(String, i64)> {
    let token = token?;
    let payload = verify_jwt(token, &state.config.jwt_secret)?;
    if payload.get("role").and_then(Value::as_str) != Some(HOSTED_ACTION_ROLE)
        || payload.get("sub").and_then(Value::as_str) != Some(transaction_id)
    {
        return None;
    }
    let jti = payload.get("jti").and_then(Value::as_str)?.to_owned();
    let now = AppState::now_ms();
    let expires_ms = payload
        .get("exp")
        .and_then(Value::as_i64)
        .map_or(now + HOSTED_ACTION_TTL_SECONDS * 1000, |exp| exp * 1000);
    if expires_ms <= now {
        return None;
    }
    // Replay protection is authoritative in the database table (`fake_hosted_action_uses`),
    // checked atomically when the action is consumed, so every replica sees the single use.
    Some((jti, expires_ms))
}

// ---------------------------------------------------------------------------------------------
// Routing after authentication
// ---------------------------------------------------------------------------------------------

async fn handle_authenticated(
    state: &AppState,
    request: &IncomingRequest,
    auth: AuthContext,
    allow_auth_routes: bool,
    idempotency_scope: &str,
) -> ApiResult<AppResponse> {
    let plane = crate::plane::resolve_http_plane(state, request)?;
    let endpoint = format!("{} {}", request.method, request.path);
    let mut scope = format!("{idempotency_scope}:{}", auth.actor);
    if let Some(token) = request.header("x-hosted-action-token") {
        scope.push_str(&format!(":{}", crate::crypto::sha256_hex(token.as_bytes())));
    }
    crate::http::with_idempotency(
        state,
        request,
        &scope,
        &endpoint,
        &request.path,
        &plane,
        handle_authenticated_inner(state, request, auth, allow_auth_routes),
    )
    .await
}

async fn handle_authenticated_inner(
    state: &AppState,
    request: &IncomingRequest,
    auth: AuthContext,
    allow_auth_routes: bool,
) -> ApiResult<AppResponse> {
    let plane = crate::plane::resolve_http_plane(state, request)?;
    if let Some(scope) = &auth.execution_plane_scope {
        if !scope.eq_ignore_ascii_case(&plane) {
            return Err(ApiError::new(
                403,
                "PLANE_SCOPE_FORBIDDEN",
                format!("This tester session is restricted to the {scope} execution plane"),
            ));
        }
    }
    if let Some(scope) = &auth.merchant_scope {
        if let Some(requested) = request
            .query
            .get("merchantId")
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
        {
            if requested != scope {
                return Err(ApiError::new(
                    403,
                    "MERCHANT_SCOPE_FORBIDDEN",
                    "This tester session is restricted to a different merchant",
                ));
            }
        }
        if let Some(requested) = request
            .json_body()
            .get("merchantId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if requested != scope {
                return Err(ApiError::new(
                    403,
                    "MERCHANT_SCOPE_FORBIDDEN",
                    "This tester session is restricted to a different merchant",
                ));
            }
        }
    }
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
            if let Some(scope) = auth.merchant_scope.as_deref() {
                let transaction_id = existing
                    .get("transaction_id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"))?;
                let transaction = find_transaction_any_in_plane(&state.db, transaction_id, &plane)?
                    .ok_or_else(|| ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"))?;
                if transaction.merchant_id.as_deref() != Some(scope) {
                    return Err(ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"));
                }
            }
            let delivery = state
                .webhooks
                .send(id)
                .await?
                .ok_or_else(|| ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"))?;
            let outcome = delivery
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("UNKNOWN");
            write_portal_audit(
                state,
                &plane,
                &auth.actor,
                "WEBHOOK_SENT_NOW",
                id,
                &json!({"deliveryId": delivery.get("id"), "state": outcome, "transactionId": delivery.get("transaction_id")}),
            )?;
            return Ok(AppResponse::json(200, json!({"delivery": delivery})));
        }
    }
    let state = state.clone();
    let request = request.clone();
    ntex::rt::spawn_blocking(move || {
        handle_authenticated_sync(&state, &request, &auth, allow_auth_routes, &plane)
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

fn merchant_scope_forbidden(message: &str) -> ApiError {
    ApiError::new(403, "MERCHANT_SCOPE_FORBIDDEN", message.to_owned())
}

fn account_broadcast_json(account: &crate::accounts::Account) -> Value {
    let mut value = account_json(account);
    if let Some(object) = value.as_object_mut() {
        for key in ["secret_pin", "static_otp", "notes"] {
            object.remove(key);
        }
    }
    value
}

fn delivery_for_scope(
    state: &AppState,
    id: &str,
    plane: &str,
    scope: Option<&str>,
) -> ApiResult<Value> {
    let delivery = state
        .webhooks
        .get(id)?
        .ok_or_else(|| ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"))?;
    if delivery
        .get("execution_plane")
        .and_then(Value::as_str)
        .is_some_and(|delivery_plane| delivery_plane != plane)
    {
        return Err(ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"));
    }
    if let Some(scope) = scope {
        let transaction_id = delivery
            .get("transaction_id")
            .and_then(Value::as_str)
            .ok_or_else(|| ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"))?;
        let transaction = find_transaction_any_in_plane(&state.db, transaction_id, plane)?
            .ok_or_else(|| ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"))?;
        if transaction.merchant_id.as_deref() != Some(scope) {
            return Err(ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"));
        }
    }
    Ok(delivery)
}

fn ensure_account_scoped(
    state: &AppState,
    id: &str,
    plane: &str,
    scope: Option<&str>,
) -> ApiResult<()> {
    let account = get_account_in_plane(&state.db, id, plane)?.ok_or_else(|| {
        ApiError::new(
            404,
            "FAKE_ACCOUNT_NOT_FOUND",
            format!("Account {id} not found"),
        )
    })?;
    if let Some(scope) = scope {
        if account.merchant_id.as_deref() != Some(scope) {
            return Err(ApiError::new(
                404,
                "FAKE_ACCOUNT_NOT_FOUND",
                format!("Account {id} not found"),
            ));
        }
    }
    Ok(())
}

fn credential_for_scope(
    state: &AppState,
    id: &str,
    plane: &str,
    scope: Option<&str>,
) -> ApiResult<crate::provider_auth::ProviderCredential> {
    let credential = crate::provider_auth::find_credential(&state.db, id)?.ok_or_else(|| {
        ApiError::new(
            404,
            "CREDENTIAL_NOT_FOUND",
            format!("Credential {id} not found"),
        )
    })?;
    if credential.execution_plane != plane
        || scope.is_some_and(|scope| credential.merchant_id.as_deref() != Some(scope))
    {
        return Err(ApiError::new(
            404,
            "CREDENTIAL_NOT_FOUND",
            format!("Credential {id} not found"),
        ));
    }
    Ok(credential)
}

fn handle_authenticated_sync(
    state: &AppState,
    request: &IncomingRequest,
    auth: &AuthContext,
    allow_auth_routes: bool,
    plane: &str,
) -> ApiResult<AppResponse> {
    let actor = auth.actor.as_str();
    let scope = auth.merchant_scope.as_deref();
    let path = request.path.as_str();
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    if let Some(scope) = scope {
        match segments.as_slice() {
            ["clearing", ..]
            | ["statements", ..]
            | ["scenarios", ..]
            | ["internal", ..]
            | ["hosted", ..] => {
                return Err(merchant_scope_forbidden(
                    "This tester session is restricted to one merchant and cannot access global resources",
                ));
            }
            ["accounts", "reset"] => {
                let body = request.json_body();
                if body.get("merchantId").and_then(Value::as_str) != Some(scope) {
                    return Err(merchant_scope_forbidden(
                        "A merchant-scoped session can only reset its own merchant",
                    ));
                }
            }
            _ => {}
        }
    }
    match segments.as_slice() {
        ["auth", "logout"] if request.method == "POST" && allow_auth_routes => {
            let Some(jti) = auth.jti.as_deref() else {
                return Err(unauthorized_session());
            };
            state.db.execute(
                "UPDATE fake_portal_sessions SET revoked_at = ?
                  WHERE jti = ? AND revoked_at IS NULL
                    AND (execution_plane_scope IS NULL OR execution_plane_scope = ?)",
                crate::params![AppState::now_ms(), jti, plane],
            )?;
            write_portal_audit(
                state,
                plane,
                actor,
                "SESSION_REVOKED",
                jti,
                &json!({"username": actor}),
            )?;
            Ok(
                AppResponse::json(200, json!({"ok": true, "loggedOut": true}))
                    .with_header("set-cookie", clear_session_cookie_header(state)),
            )
        }
        ["sessions", "revoke"] if request.method == "POST" && allow_auth_routes => {
            if scope.is_some() {
                return Err(merchant_scope_forbidden(
                    "A merchant-scoped tester cannot revoke portal sessions",
                ));
            }
            let role = auth.role.as_deref().unwrap_or(TESTER_ROLE);
            if !role_can_mutate(role, auth.legacy_admin) {
                return Err(ApiError::new(
                    403,
                    "ROLE_FORBIDDEN",
                    format!(
                        "This portal role is read-only; {ADMIN_ROLE} is required for state-changing actions"
                    ),
                ));
            }
            let body = request.json_body();
            let username = body
                .get("username")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            let now = AppState::now_ms();
            // A plane-scoped administrator may only revoke sessions restricted to that same
            // plane; unscoped (global) administrators acting in a plane may also revoke
            // unscoped sessions. Sessions scoped to the other plane are never touched.
            let plane_scoped = auth.execution_plane_scope.is_some();
            let revoked = match (&username, plane_scoped) {
                (Some(target), true) => state.db.execute(
                    "UPDATE fake_portal_sessions SET revoked_at = ?
                      WHERE username = ? AND revoked_at IS NULL
                        AND execution_plane_scope = ?",
                    crate::params![now, target.clone(), plane],
                )?,
                (Some(target), false) => state.db.execute(
                    "UPDATE fake_portal_sessions SET revoked_at = ?
                      WHERE username = ? AND revoked_at IS NULL
                        AND (execution_plane_scope IS NULL OR execution_plane_scope = ?)",
                    crate::params![now, target.clone(), plane],
                )?,
                (None, true) => state.db.execute(
                    "UPDATE fake_portal_sessions SET revoked_at = ?
                      WHERE revoked_at IS NULL AND execution_plane_scope = ?",
                    crate::params![now, plane],
                )?,
                (None, false) => state.db.execute(
                    "UPDATE fake_portal_sessions SET revoked_at = ?
                      WHERE revoked_at IS NULL
                        AND (execution_plane_scope IS NULL OR execution_plane_scope = ?)",
                    crate::params![now, plane],
                )?,
            };
            write_portal_audit(
                state,
                plane,
                actor,
                "PORTAL_SESSIONS_REVOKED",
                username.as_deref().unwrap_or("all"),
                &json!({"username": username, "revoked": revoked}),
            )?;
            Ok(AppResponse::json(
                200,
                json!({"ok": true, "revoked": revoked, "username": username}),
            ))
        }
        // Provider credential domain (issue / list / rotate / revoke), plane-scoped.
        ["credentials"] if request.method == "GET" => {
            let provider = request.query.get("provider").map(String::as_str);
            let merchant = scope.or(request.query.get("merchantId").map(String::as_str));
            let status = request.query.get("status").map(String::as_str);
            let credentials =
                crate::provider_auth::list_credentials(&state.db, Some(plane), provider)?
                    .into_iter()
                    .map(|credential| credential_view(&credential))
                    .filter(|credential| {
                        if scope.is_some() {
                            credential.get("merchantId").and_then(Value::as_str) == scope
                        } else {
                            credential.get("merchantId").and_then(Value::as_str) == merchant
                                || merchant.is_none()
                        }
                    })
                    .filter(|credential| {
                        status.is_none_or(|wanted| {
                            credential
                                .get("status")
                                .and_then(Value::as_str)
                                .is_some_and(|value| value.eq_ignore_ascii_case(wanted))
                        })
                    })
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
            let requested_merchant = body
                .get("merchantId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            if let (Some(scope), Some(requested)) = (scope, requested_merchant.as_deref()) {
                if requested != scope {
                    return Err(merchant_scope_forbidden(
                        "A merchant-scoped session can only issue credentials for its own merchant",
                    ));
                }
            }
            let merchant_id = scope.map(str::to_owned).or(requested_merchant);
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
                    provider: provider.clone(),
                    merchant_id: merchant_id.clone(),
                    execution_plane: plane.to_owned(),
                    label: label.clone(),
                    scheme,
                    expires_in_seconds,
                },
            )?;
            write_portal_audit(
                state,
                plane,
                actor,
                "CREDENTIAL_ISSUED",
                &issued.credential.id,
                &json!({
                    "provider": issued.credential.provider,
                    "merchantId": issued.credential.merchant_id,
                    "scheme": issued.credential.scheme,
                    "label": issued.credential.label,
                    "expiresAt": issued.credential.expires_at,
                }),
            )?;
            state.hub.broadcast_in_plane(
                plane,
                "credential.issued",
                json!({"id": issued.credential.id, "keyId": issued.credential.key_id, "plane": plane, "provider": issued.credential.provider}),
            );
            Ok(AppResponse::json(201, issued.json()))
        }
        ["credentials", id, "rotate"] if request.method == "POST" => {
            credential_for_scope(state, id, plane, scope)?;
            let issued = crate::provider_auth::rotate_credential(
                &state.db,
                &state.config.seeder_token,
                id,
                Some(plane),
            )?;
            write_portal_audit(
                state,
                plane,
                actor,
                "CREDENTIAL_ROTATED",
                &issued.credential.id,
                &json!({"rotatedFrom": id, "provider": issued.credential.provider, "expiresAt": issued.credential.expires_at}),
            )?;
            state.hub.broadcast_in_plane(
                plane,
                "credential.rotated",
                json!({"id": issued.credential.id, "rotatedFrom": id, "plane": plane}),
            );
            Ok(AppResponse::json(200, issued.json()))
        }
        ["credentials", id, "revoke"] if request.method == "POST" => {
            credential_for_scope(state, id, plane, scope)?;
            let revoked = crate::provider_auth::revoke_credential(&state.db, id, Some(plane))?;
            write_portal_audit(
                state,
                plane,
                actor,
                "CREDENTIAL_REVOKED",
                &revoked.id,
                &json!({"provider": revoked.provider, "keyId": revoked.key_id}),
            )?;
            state.hub.broadcast_in_plane(
                plane,
                "credential.revoked",
                json!({"id": revoked.id, "plane": plane}),
            );
            Ok(AppResponse::json(
                200,
                json!({"credential": revoked.json()}),
            ))
        }
        ["credentials", id] if request.method == "DELETE" => {
            credential_for_scope(state, id, plane, scope)?;
            let revoked = crate::provider_auth::revoke_credential(&state.db, id, Some(plane))?;
            write_portal_audit(
                state,
                plane,
                actor,
                "CREDENTIAL_REVOKED",
                &revoked.id,
                &json!({"provider": revoked.provider, "keyId": revoked.key_id, "via": "DELETE"}),
            )?;
            Ok(AppResponse::json(
                200,
                json!({"credential": revoked.json()}),
            ))
        }
        ["providers", provider, "credentials"] if request.method == "GET" => {
            let credentials =
                crate::provider_auth::list_credentials(&state.db, Some(plane), Some(provider))?
                    .iter()
                    .filter(|credential| {
                        scope.is_none_or(|scope| credential.merchant_id.as_deref() == Some(scope))
                    })
                    .map(credential_view)
                    .collect::<Vec<_>>();
            Ok(AppResponse::json(
                200,
                json!({"credentials": credentials, "plane": plane, "provider": provider}),
            ))
        }
        ["providers", provider, "credentials"] if request.method == "POST" => {
            let body = request.json_body();
            let issuer = provider.trim().to_ascii_lowercase();
            let requested_merchant = body
                .get("merchantId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            if let (Some(scope), Some(requested)) = (scope, requested_merchant.as_deref()) {
                if requested != scope {
                    return Err(merchant_scope_forbidden(
                        "A merchant-scoped session can only issue credentials for its own merchant",
                    ));
                }
            }
            let merchant_id = scope.map(str::to_owned).or(requested_merchant);
            let issued = crate::provider_auth::issue_credential(
                &state.db,
                &state.config.seeder_token,
                &crate::provider_auth::IssueInput {
                    provider: issuer.clone(),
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
            write_portal_audit(
                state,
                plane,
                actor,
                "CREDENTIAL_ISSUED",
                &issued.credential.id,
                &json!({"provider": issued.credential.provider, "merchantId": issued.credential.merchant_id, "scheme": issued.credential.scheme, "label": issued.credential.label}),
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
                    json!(crate::migrations::latest_schema_version(
                        &state.config.store_mode
                    )),
                );
            }
            Ok(AppResponse::json(200, json!({"provider": value})))
        }
        ["providers", code, "openapi.json"] if request.method == "GET" => {
            let descriptor = resolve_rail(code)
                .ok_or_else(|| ApiError::new(404, "UNKNOWN_RAIL", "Unknown provider"))?;
            Ok(AppResponse::json(
                200,
                provider_openapi_document(descriptor),
            ))
        }
        ["providers", code, "asyncapi.json"] if request.method == "GET" => {
            let descriptor = resolve_rail(code)
                .ok_or_else(|| ApiError::new(404, "UNKNOWN_RAIL", "Unknown provider"))?;
            Ok(AppResponse::json(
                200,
                provider_asyncapi_document(descriptor),
            ))
        }
        ["providers", code, "docs"] if request.method == "GET" => {
            let descriptor = resolve_rail(code)
                .ok_or_else(|| ApiError::new(404, "UNKNOWN_RAIL", "Unknown provider"))?;
            Ok(AppResponse::text(
                200,
                "text/markdown; charset=utf-8",
                provider_markdown_docs(descriptor),
            ))
        }
        ["auth", "me"] | ["auth", "session"] if allow_auth_routes => {
            let mut user = json!({
                "username": actor,
                "role": auth.role.clone().unwrap_or_else(|| TESTER_ROLE.to_owned()),
                "environment": environment_label(state),
                "allowInProduction": state.config.allow_in_production,
            });
            if let Some(scope) = &auth.execution_plane_scope {
                user["executionPlane"] = json!(scope);
            }
            if let Some(scope) = &auth.merchant_scope {
                user["merchantScope"] = json!(scope);
            }
            Ok(AppResponse::json(
                200,
                json!({"user": user, "csrfToken": auth.csrf_token}),
            ))
        }
        ["transactions"] if request.method == "GET" => {
            list_transaction_route(state, request, plane, scope)
        }
        ["transactions", "stream-ticket"] if request.method == "POST" => {
            if auth.merchant_scope.is_some() {
                return Err(ApiError::new(
                    403,
                    "MERCHANT_SCOPE_FORBIDDEN",
                    "Merchant-scoped testers must use the scoped transaction APIs rather than the global event stream",
                ));
            }
            let ticket = sign_jwt(
                &[
                    ("sub", json!(actor)),
                    ("role", json!(SSE_TICKET_ROLE)),
                    ("jti", json!(uuid_v7())),
                    ("executionPlane", json!(plane)),
                ],
                &state.config.jwt_secret,
                SSE_TICKET_TTL_SECONDS,
            );
            Ok(AppResponse::json(
                200,
                json!({"ticket": ticket, "expiresInSeconds": SSE_TICKET_TTL_SECONDS}),
            ))
        }
        ["transactions", "stream"] => {
            if auth.merchant_scope.is_some() {
                return Err(ApiError::new(
                    403,
                    "MERCHANT_SCOPE_FORBIDDEN",
                    "Merchant-scoped testers must use the scoped transaction APIs rather than the global event stream",
                ));
            }
            Ok(AppResponse::sse_scoped(plane))
        }
        ["transactions", "summary"] => transaction_summary(state, plane, scope),
        ["transactions", id] => transaction_detail(state, id, plane, scope),
        ["transactions", id, "action"] if request.method == "POST" => {
            transaction_action(state, request, actor, id, plane, scope)
        }
        ["transactions", id, "events"] => {
            let transaction = transaction_for(state, id, plane, scope)?;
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
            for scenario in &scenarios {
                write_portal_audit(
                    state,
                    plane,
                    actor,
                    "SCENARIO_RESET",
                    &scenario.rail_code,
                    &json!({"source": "reset_all"}),
                )?;
            }
            state.hub.broadcast_in_plane(
                plane,
                "scenario.reset",
                json!({"count": scenarios.len()}),
            );
            Ok(AppResponse::json(200, json!({"scenarios": scenarios})))
        }
        ["scenarios", "global", preset] if request.method == "POST" => {
            let mut scenarios = Vec::new();
            for rail in &RAIL_DESCRIPTORS {
                let base = default_scenario(rail);
                let updated = apply_preset(&base, preset)
                    .ok_or_else(|| ApiError::new(400, "UNKNOWN_PRESET", "Unknown preset"))?;
                let saved = save_scenario_in_plane(&state.db, plane, &updated)?;
                write_portal_audit(
                    state,
                    plane,
                    actor,
                    "SCENARIO_PRESET_APPLIED",
                    &saved.rail_code,
                    &json!({"source": "global", "preset": preset}),
                )?;
                scenarios.push(saved);
            }
            state.hub.broadcast_in_plane(
                plane,
                "scenario.reset",
                json!({"preset": preset, "count": scenarios.len()}),
            );
            Ok(AppResponse::json(200, json!({"scenarios": scenarios})))
        }
        ["scenarios", "preset", rail, preset] if request.method == "POST" => {
            let descriptor = resolve_rail(rail)
                .ok_or_else(|| ApiError::new(404, "UNKNOWN_RAIL", "Unknown rail"))?;
            let base = default_scenario(descriptor);
            let updated = apply_preset(&base, preset)
                .ok_or_else(|| ApiError::new(400, "UNKNOWN_PRESET", "Unknown preset"))?;
            let saved = save_scenario_in_plane(&state.db, plane, &updated)?;
            write_portal_audit(
                state,
                plane,
                actor,
                "SCENARIO_PRESET_APPLIED",
                &saved.rail_code,
                &json!({"source": "rail", "preset": preset}),
            )?;
            state.hub.broadcast_in_plane(
                plane,
                "scenario.updated",
                json!({"railCode": saved.rail_code, "scenario": saved, "plane": plane}),
            );
            Ok(AppResponse::json(200, json!({"scenario": saved})))
        }
        ["scenarios", rail, "audit"] if request.method == "GET" => {
            let target = resolve_rail(rail)
                .map(|descriptor| descriptor.rail_code.to_owned())
                .unwrap_or_else(|| (*rail).to_owned());
            let mut rows = state.db.query_json(
                "SELECT * FROM fake_portal_audit WHERE target = ? AND execution_plane = ? ORDER BY created_at DESC LIMIT 100",
                vec![crate::db::text(target), crate::db::text(plane)],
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
        ["scenarios", rail] => scenario_route(state, request, actor, rail, plane),
        ["webhooks"] if request.method == "GET" => {
            let transaction_id = request.query.get("transactionId").map(String::as_str);
            let mut deliveries = state.webhooks.list_in_plane(transaction_id, plane)?;
            if let Some(scope) = scope {
                let transactions = state.db.query_json(
                    "SELECT id FROM fake_transactions WHERE execution_plane = ? AND merchant_id = ?",
                    crate::params![plane, scope],
                )?;
                let allowed: std::collections::HashSet<String> = transactions
                    .iter()
                    .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_owned))
                    .collect();
                deliveries.retain(|delivery| {
                    delivery
                        .get("transaction_id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| allowed.contains(id))
                });
            }
            Ok(AppResponse::json(200, json!({"deliveries": deliveries})))
        }
        ["webhooks", id, "replay"] if request.method == "POST" => {
            let tamper = request.query.get("tamper").map(String::as_str) == Some("true");
            let _ = delivery_for_scope(state, id, plane, scope)?;
            let delivery = state
                .webhooks
                .replay(id, tamper)?
                .ok_or_else(|| ApiError::new(404, "DELIVERY_NOT_FOUND", "Unknown delivery"))?;
            write_portal_audit(
                state,
                plane,
                actor,
                "WEBHOOK_REPLAYED",
                id,
                &json!({"deliveryId": delivery.get("id"), "tamper": tamper}),
            )?;
            state.hub.broadcast_in_plane(
                plane,
                "webhook.replayed",
                json!({"deliveryId": delivery["id"], "tamper": tamper}),
            );
            Ok(AppResponse::json(200, json!({"delivery": delivery})))
        }
        ["webhooks", id, "fire"] if request.method == "POST" => {
            fire_webhook(state, request, actor, id, plane, scope)
        }
        ["webhooks", id, "dispute"] if request.method == "POST" => {
            dispute_webhook(state, actor, id, plane, scope)
        }
        ["statements"] if request.method == "GET" => {
            let rows = state.db.query_json(
                "SELECT * FROM fake_statements WHERE execution_plane = ? ORDER BY created_at DESC LIMIT 100",
                vec![crate::db::text(plane)],
            )?;
            Ok(AppResponse::json(200, json!({"statements": rows})))
        }
        ["statements", "generate"] if request.method == "POST" => {
            generate_statement_route(state, request, actor, plane)
        }
        ["statements", id, "download"] if request.method == "POST" => {
            download_statement_route(state, id, plane)
        }
        ["accounts"] if request.method == "GET" => accounts_route(state, request, plane, scope),
        ["accounts"] if request.method == "POST" => {
            create_account_route(state, request, actor, plane, scope)
        }
        ["accounts", "reset"] if request.method == "POST" => {
            let body = request.json_body();
            let merchant_id = body.get("merchantId").and_then(Value::as_str);
            if let Some(value) = merchant_id {
                if !is_uuid(value) {
                    return Err(invalid_body_details("merchantId", "must be a UUID"));
                }
            }
            let removed = reset_accounts_in_plane(&state.db, merchant_id, plane)?;
            write_portal_audit(
                state,
                plane,
                actor,
                "ACCOUNTS_RESET",
                merchant_id.unwrap_or("global"),
                &json!({"merchantId": merchant_id, "removed": removed}),
            )?;
            Ok(AppResponse::json(
                200,
                json!({"ok": true, "removed": removed, "merchantId": merchant_id, "plane": plane}),
            ))
        }
        ["accounts", id] if request.method == "GET" => {
            ensure_account_scoped(state, id, plane, scope)?;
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
            patch_account_route(state, request, actor, id, plane, scope)
        }
        ["accounts", id, "movements"] => {
            ensure_account_scoped(state, id, plane, scope)?;
            let limit = query_i64(request, "limit", 100);
            Ok(AppResponse::json(
                200,
                json!({"movements": list_account_movements(&state.db, id, limit)?}),
            ))
        }
        ["accounts", id, "holds"] => {
            ensure_account_scoped(state, id, plane, scope)?;
            let limit = query_i64(request, "limit", 100);
            Ok(AppResponse::json(
                200,
                json!({"holds": list_account_holds(&state.db, id, limit)?}),
            ))
        }
        ["accounts", id, "restore"] if request.method == "POST" => {
            ensure_account_scoped(state, id, plane, scope)?;
            let restored = restore_preset_account_in_plane(&state.db, id, plane)?;
            write_portal_audit(
                state,
                plane,
                actor,
                "ACCOUNT_RESTORED",
                &restored.id,
                &json!({"identifier": restored.identifier, "merchantId": restored.merchant_id}),
            )?;
            state.hub.broadcast_in_plane(
                plane,
                "account.updated",
                json!({"account": account_broadcast_json(&restored)}),
            );
            Ok(AppResponse::json(
                200,
                json!({"account": account_json(&restored)}),
            ))
        }
        ["checkout-helper", reference] if request.method == "GET" => {
            checkout_helper(state, reference, plane, scope)
        }
        ["checkout-helper", reference, "simulate-action"] if request.method == "POST" => {
            checkout_simulate(state, request, actor, reference, plane, scope)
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
            write_portal_audit(
                state,
                plane,
                actor,
                "CLEARING_MARKED_INCLUDED",
                run_id,
                &json!({"entryIds": entry_ids, "updated": updated}),
            )?;
            Ok(AppResponse::json(
                200,
                json!({"ok": true, "updated": updated}),
            ))
        }
        ["clearing", "settle"] if request.method == "POST" => {
            settle_clearing(state, request, actor, plane)
        }
        ["hosted", "session", id] if request.method == "GET" => hosted_session(state, id, plane),
        ["hosted", "session", id, "action"] if request.method == "POST" => {
            hosted_action(state, request, actor, id, plane)
        }
        ["internal", "seeder-handshake"] if request.method == "POST" => {
            let count = state.db.count(
                "SELECT COUNT(*) FROM fake_transactions WHERE execution_plane = ?",
                vec![crate::db::text(plane)],
            )?;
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
    scope: Option<&str>,
) -> ApiResult<AppResponse> {
    let (rows, total) = list_transactions(
        &state.db,
        &TransactionFilters {
            execution_plane: Some(plane.to_owned()),
            merchant_id: scope.map(str::to_owned),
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

fn transaction_summary(
    state: &AppState,
    plane: &str,
    scope: Option<&str>,
) -> ApiResult<AppResponse> {
    let scope_sql = if scope.is_some() {
        " AND merchant_id = ?"
    } else {
        ""
    };
    let mut params = vec![crate::db::text(plane)];
    if let Some(scope) = scope {
        params.push(crate::db::text(scope));
    }
    let rows = state.db.query_json(
        &format!(
            "SELECT status, currency, normalized_amount_lyd FROM fake_transactions WHERE execution_plane = ?{scope_sql}"
        ),
        params.clone(),
    )?;
    let mut grouped: std::collections::BTreeMap<(String, String), (i64, i64)> =
        std::collections::BTreeMap::new();
    for row in rows {
        let status = row
            .get("status")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("UNKNOWN")
            .to_owned();
        let currency = row
            .get("currency")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("LYD")
            .trim()
            .to_ascii_uppercase();
        let amount = row
            .get("normalized_amount_lyd")
            .and_then(serde_json::Value::as_str)
            .map(crate::money::micros)
            .unwrap_or(0);
        let entry = grouped.entry((currency, status)).or_insert((0, 0));
        entry.0 += 1;
        entry.1 += amount;
    }
    let totals: Vec<serde_json::Value> = grouped
        .into_iter()
        .map(|((currency, status), (count, amount))| {
            json!({
                "currency": currency,
                "status": status,
                "count": count,
                "amount": crate::money::lyd(amount),
            })
        })
        .collect();
    let rails = state.db.query_json(
        &format!(
            "SELECT rail_code, COUNT(*) AS count FROM fake_transactions WHERE execution_plane = ?{scope_sql} GROUP BY rail_code ORDER BY count DESC"
        ),
        params.clone(),
    )?;
    let pending = state.db.query_json(
        &format!(
            "SELECT id, rail_code, gateway_code, execution_plane, status, currency,
                    our_reference, provider_reference, expected_otp,
                    normalized_amount_lyd, settled_amount_lyd, held_amount_lyd,
                    collection_mode, merchant_id, created_at
             FROM fake_transactions
             WHERE execution_plane = ? AND status IN ('AWAITING_ACTION','INITIATED'){scope_sql}
             ORDER BY created_at DESC LIMIT 50"
        ),
        params,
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

fn transaction_for(
    state: &AppState,
    id: &str,
    plane: &str,
    scope: Option<&str>,
) -> ApiResult<Transaction> {
    let transaction = find_transaction_any_in_plane(&state.db, id, plane)?.ok_or_else(|| {
        ApiError::new(
            404,
            "TRANSACTION_NOT_FOUND",
            format!("No fake transaction '{id}'"),
        )
    })?;
    if let Some(scope) = scope {
        if transaction.merchant_id.as_deref() != Some(scope) {
            return Err(ApiError::new(
                404,
                "TRANSACTION_NOT_FOUND",
                format!("No fake transaction '{id}'"),
            ));
        }
    }
    Ok(transaction)
}

fn transaction_detail(
    state: &AppState,
    id: &str,
    plane: &str,
    scope: Option<&str>,
) -> ApiResult<AppResponse> {
    let transaction = transaction_for(state, id, plane, scope)?;
    Ok(AppResponse::json(
        200,
        json!({
            "transaction": transaction_json(&transaction),
            "events": list_step_events(&state.db, &transaction.id)?,
            "deliveries": state.webhooks.list_in_plane(Some(&transaction.id), plane)?,
        }),
    ))
}

fn locked_transaction_for_action(
    connection: &crate::sql_compat::Connection,
    id: &str,
    plane: &str,
    scope: Option<&str>,
    action: &str,
) -> ApiResult<Transaction> {
    let transaction = crate::db::lock_transaction_in_plane_conn(connection, id, plane)?
        .ok_or_else(|| {
            ApiError::new(
                404,
                "TRANSACTION_NOT_FOUND",
                format!("No fake transaction '{id}'"),
            )
        })?;
    if let Some(scope) = scope {
        if transaction.merchant_id.as_deref() != Some(scope) {
            return Err(ApiError::new(
                404,
                "TRANSACTION_NOT_FOUND",
                format!("No fake transaction '{id}'"),
            ));
        }
    }
    assert_open(&transaction, action)?;
    Ok(transaction)
}

fn cas_update_transaction_conn(
    connection: &crate::sql_compat::Connection,
    plane: &str,
    locked: &Transaction,
    patch: &[(&str, Value)],
) -> ApiResult<()> {
    crate::db::update_transaction_cas_conn(connection, &locked.id, plane, &locked.status, patch)
}

fn transaction_action(
    state: &AppState,
    request: &IncomingRequest,
    actor: &str,
    id: &str,
    plane: &str,
    scope: Option<&str>,
) -> ApiResult<AppResponse> {
    let transaction = transaction_for(state, id, plane, scope)?;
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
                let locked = locked_transaction_for_action(
                    connection,
                    &transaction.id,
                    plane,
                    scope,
                    &action,
                )?;
                let _ = capture_hold_conn(connection, &today, &locked.id, None)?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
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
                let locked = locked_transaction_for_action(
                    connection,
                    &transaction.id,
                    plane,
                    scope,
                    &action,
                )?;
                let _ = capture_hold_conn(connection, &today, &locked.id, Some(&settled))?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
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
                let locked = locked_transaction_for_action(
                    connection,
                    &transaction.id,
                    plane,
                    scope,
                    &action,
                )?;
                let _ = capture_hold_conn(connection, &today, &locked.id, None)?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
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
                let locked = locked_transaction_for_action(
                    connection,
                    &transaction.id,
                    plane,
                    scope,
                    &action,
                )?;
                let _ =
                    release_hold_conn(connection, &locked.id, "Rejected by the Fake Rails tester")?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
                    &[("status", json!("FAILED"))],
                )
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
                let locked = locked_transaction_for_action(
                    connection,
                    &transaction.id,
                    plane,
                    scope,
                    &action,
                )?;
                let _ = release_hold_conn(
                    connection,
                    &locked.id,
                    "Cancelled by the Fake Rails tester",
                )?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
                    &[("status", json!("CANCELLED"))],
                )
            })?;
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.cancelled",
                json!({
                    "reference": transaction.our_reference,
                    "provider_reference": transaction.provider_reference,
                    "amount": transaction.normalized_amount_lyd,
                    "currency": transaction.currency,
                    "status": "CANCELLED",
                }),
                WebhookBehavior::default(),
            )?;
        }
        "CAPTURE" => {
            let settled = transaction.normalized_amount_lyd.clone();
            state.db.transaction(|connection| {
                let locked = locked_transaction_for_action(
                    connection,
                    &transaction.id,
                    plane,
                    scope,
                    &action,
                )?;
                let _ = capture_hold_conn(connection, &today, &locked.id, None)?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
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
                let locked = locked_transaction_for_action(
                    connection,
                    &transaction.id,
                    plane,
                    scope,
                    &action,
                )?;
                let _ =
                    release_hold_conn(connection, &locked.id, "Voided by the Fake Rails tester")?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
                    &[
                        ("status", json!("VOIDED")),
                        ("settled_amount_lyd", Value::Null),
                    ],
                )
            })?;
            dispatch_action_webhook(
                state,
                &transaction,
                "payment.voided",
                json!({
                    "reference": transaction.our_reference,
                    "provider_reference": transaction.provider_reference,
                    "amount": transaction.normalized_amount_lyd,
                    "currency": transaction.currency,
                    "status": "VOIDED",
                }),
                WebhookBehavior::default(),
            )?;
        }
        "REFUND" => {
            let requested_opt = match body.get("amount") {
                None | Some(Value::Null) => None,
                Some(Value::String(raw)) if raw.trim().is_empty() => None,
                Some(Value::String(raw)) => Some(
                    crate::money::parse_scaled(raw, 4)
                        .and_then(|value| i64::try_from(value).ok())
                        .filter(|amount| *amount > 0)
                        .ok_or_else(|| {
                            invalid_body_details(
                                "amount",
                                "must be a positive decimal with at most 4 decimals",
                            )
                        })?,
                ),
                Some(Value::Number(number)) => Some(
                    crate::money::parse_scaled(&number.to_string(), 4)
                        .and_then(|value| i64::try_from(value).ok())
                        .filter(|amount| *amount > 0)
                        .ok_or_else(|| {
                            invalid_body_details(
                                "amount",
                                "must be a positive decimal with at most 4 decimals",
                            )
                        })?,
                ),
                Some(_) => {
                    return Err(invalid_body_details(
                        "amount",
                        "must be a positive decimal with at most 4 decimals",
                    ))
                }
            };
            // Manual portal refunds use the same durable refund ledger/identity as provider
            // refunds: a stable provider_refund_ref is generated, the row is committed in the
            // same transaction as the transaction/account/clearing mutation, and an Idempotency-Key
            // retry reuses the durable response (finding F-04).
            let identity_value = request
                .header("idempotency-key")
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(uuid_v7);
            let identity_material = format!(
                "POST|/portal-api/transactions/{}|{}|{}",
                transaction.id,
                requested_opt.map(lyd).unwrap_or_else(|| "FULL".to_owned()),
                body.get("amount").map(Value::to_string).unwrap_or_default()
            );
            let request_identity =
                RefundRequestIdentity::new("portal", &identity_value, &identity_material);
            let gateway_code = transaction.gateway_code.clone();
            let rail_code = transaction.rail_code.clone();
            let our_reference = transaction.our_reference.clone();
            let provider_reference = transaction.provider_reference.clone();
            let currency = transaction.currency.clone();
            let transaction_id = transaction.id.clone();
            let execution_plane = plane.to_owned();
            let mut replayed: Option<(i64, String)> = None;
            let mut outcome: Option<(String, String, String, String, String)> = None;
            state.db.transaction(|connection| {
                // Lock the transaction row first so a concurrent same-key refund completes and
                // commits before replay is checked; losers then return the stored response
                // instead of re-running the mutation or observing a terminal status first.
                let locked = crate::db::lock_transaction_in_plane_conn(
                    connection,
                    &transaction_id,
                    &execution_plane,
                )?
                .ok_or_else(|| {
                    ApiError::new(
                        404,
                        "TRANSACTION_NOT_FOUND",
                        format!("No fake transaction '{transaction_id}'"),
                    )
                })?;
                if let Some(scope) = scope {
                    if locked.merchant_id.as_deref() != Some(scope) {
                        return Err(ApiError::new(
                            404,
                            "TRANSACTION_NOT_FOUND",
                            format!("No fake transaction '{transaction_id}'"),
                        ));
                    }
                }
                if let Some(stored) = crate::refunds::replay_or_conflict_conn(
                    connection,
                    &execution_plane,
                    &gateway_code,
                    &transaction_id,
                    &request_identity,
                )? {
                    replayed = Some((stored.response_status, stored.response_json));
                    return Ok(());
                }
                assert_open(&locked, "REFUND")?;
                let settled = locked.settled_amount_lyd.clone();
                let normalized = locked.normalized_amount_lyd.clone();
                let remaining = micros(settled.as_deref().unwrap_or(&normalized));
                if remaining <= 0 {
                    return Err(ApiError::new(
                        409,
                        "REFUND_EXCEEDS_CAPTURED_AMOUNT",
                        "The transaction has nothing left to refund",
                    ));
                }
                let requested = requested_opt.unwrap_or(remaining);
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
                let postgres = connection.is_postgres();
                let changed = if settled.is_some() {
                    let sql = if postgres {
                        "UPDATE fake_transactions
                            SET status = ?, settled_amount_lyd = CAST(? AS NUMERIC), updated_at = ?
                          WHERE id = ? AND execution_plane = ?
                            AND settled_amount_lyd IS NOT DISTINCT FROM CAST(? AS NUMERIC)"
                    } else {
                        "UPDATE fake_transactions
                            SET status = ?, settled_amount_lyd = ?, updated_at = ?
                          WHERE id = ? AND execution_plane = ?
                            AND settled_amount_lyd IS NOT DISTINCT FROM ?"
                    };
                    connection.execute(
                        sql,
                        crate::params![
                            status.clone(),
                            next_remaining_lyd.clone(),
                            now_iso(),
                            transaction_id.clone(),
                            execution_plane.clone(),
                            settled.clone().unwrap_or_default()
                        ],
                    )?
                } else {
                    let sql = if postgres {
                        "UPDATE fake_transactions
                            SET status = ?, settled_amount_lyd = CAST(? AS NUMERIC), updated_at = ?
                          WHERE id = ? AND execution_plane = ? AND settled_amount_lyd IS NULL"
                    } else {
                        "UPDATE fake_transactions
                            SET status = ?, settled_amount_lyd = ?, updated_at = ?
                          WHERE id = ? AND execution_plane = ? AND settled_amount_lyd IS NULL"
                    };
                    connection.execute(
                        sql,
                        crate::params![
                            status.clone(),
                            next_remaining_lyd.clone(),
                            now_iso(),
                            transaction_id.clone(),
                            execution_plane.clone()
                        ],
                    )?
                };
                if changed != 1 {
                    return Err(ApiError::new(
                        409,
                        "REFUND_CONFLICT",
                        "The transaction changed concurrently; retry the refund",
                    ));
                }
                let _ = refund_transaction_conn(
                    connection,
                    &transaction_id,
                    Some(&refunded_lyd),
                    "Refund issued by the Fake Rails tester",
                )?;
                let suffix = uuid::Uuid::new_v4().simple().to_string();
                let provider_refund_ref = format!("RF-{}-{}", provider_reference, &suffix[..12]);
                let response_json = json!({
                    "ok": true,
                    "transactionId": transaction_id,
                    "provider_refund_ref": provider_refund_ref,
                    "amount": refunded_lyd,
                    "remaining_amount": next_remaining_lyd,
                    "status": status,
                })
                .to_string();
                crate::refunds::insert_refund_conn(
                    connection,
                    &crate::refunds::NewRefund {
                        id: &uuid_v7(),
                        transaction_id: &transaction_id,
                        execution_plane: &execution_plane,
                        gateway_code: &gateway_code,
                        rail_code: &rail_code,
                        our_reference: &our_reference,
                        provider_reference: &provider_reference,
                        provider_refund_ref: &provider_refund_ref,
                        request: &request_identity,
                        amount_lyd: &refunded_lyd,
                        currency: &currency,
                        status: &status,
                        response_status: 200,
                        response_json: &response_json,
                    },
                )?;
                outcome = Some((
                    status,
                    refunded_lyd,
                    next_remaining_lyd,
                    provider_refund_ref,
                    response_json.clone(),
                ));
                Ok(())
            })?;
            if let Some((response_status, response_json)) = replayed {
                let value: Value =
                    serde_json::from_str(&response_json).unwrap_or_else(|_| json!({}));
                return Ok(AppResponse::json(
                    u16::try_from(response_status).unwrap_or(200),
                    value,
                ));
            }
            let Some((status, refunded_lyd, next_remaining_lyd, provider_refund_ref, _)) = outcome
            else {
                return Err(ApiError::new(
                    500,
                    "REFUND_FAILED",
                    "The refund did not complete",
                ));
            };
            let mut payload = json!({
                "reference": transaction.our_reference,
                "provider_reference": transaction.provider_reference,
                "provider_refund_ref": provider_refund_ref,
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
            state.db.transaction(|connection| {
                let locked = locked_transaction_for_action(
                    connection,
                    &transaction.id,
                    plane,
                    scope,
                    &action,
                )?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
                    &[
                        ("assigned_fail_phase", json!(phase)),
                        ("assigned_failure_mode", json!(mode)),
                    ],
                )
            })?;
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
    state.hub.broadcast_in_plane(
        plane,
        "transaction.action",
        json!({"transactionId": transaction.id, "action": action, "actor": actor, "plane": plane}),
    );
    let updated = transaction_for(state, &transaction.id, plane, scope)?;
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
        signer: crate::webhook::WebhookSigner::Resolve,
    })?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Scenarios
// ---------------------------------------------------------------------------------------------

fn scenario_route(
    state: &AppState,
    request: &IncomingRequest,
    actor: &str,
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
            let body = request.json_body();
            let merged = merge_scenario(&base, &body);
            let saved = save_scenario_in_plane(&state.db, plane, &merged)?;
            write_portal_audit(
                state,
                plane,
                actor,
                "SCENARIO_UPDATED",
                &saved.rail_code,
                &json!({
                    "overallFailureChancePercent": saved.overall_failure_chance_percent,
                    "enabled": saved.enabled,
                    "patch": body,
                }),
            )?;
            state.hub.broadcast_in_plane(
                plane,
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
    actor: &str,
    id: &str,
    plane: &str,
    scope: Option<&str>,
) -> ApiResult<AppResponse> {
    let transaction = transaction_for(state, id, plane, scope)?;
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
        signer: crate::webhook::WebhookSigner::Resolve,
    })?;
    write_portal_audit(
        state,
        plane,
        actor,
        "WEBHOOK_FIRED",
        &transaction.id,
        &json!({"event": event, "status": status, "deliveries": deliveries.len(), "delaySeconds": body.get("delaySeconds"), "duplicateCount": body.get("duplicateCount"), "outOfOrderPendingAfterPaid": body.get("outOfOrderPendingAfterPaid"), "corruptSignatureChancePercent": body.get("corruptSignatureChancePercent")}),
    )?;
    state.hub.broadcast_in_plane(
        plane,
        "webhook.queued",
        json!({"transactionId": transaction.id, "count": deliveries.len()}),
    );
    Ok(AppResponse::json(202, json!({"deliveries": deliveries})))
}

fn dispute_webhook(
    state: &AppState,
    actor: &str,
    id: &str,
    plane: &str,
    scope: Option<&str>,
) -> ApiResult<AppResponse> {
    let transaction = transaction_for(state, id, plane, scope)?;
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
        signer: crate::webhook::WebhookSigner::Resolve,
    })?;
    write_portal_audit(
        state,
        plane,
        actor,
        "WEBHOOK_DISPUTE_FIRED",
        &transaction.id,
        &json!({"event": "DISPUTE_OPENED", "deliveries": deliveries.len()}),
    )?;
    state.hub.broadcast_in_plane(
        plane,
        "webhook.dispute",
        json!({"transactionId": transaction.id, "count": deliveries.len()}),
    );
    Ok(AppResponse::json(202, json!({"deliveries": deliveries})))
}

// ---------------------------------------------------------------------------------------------
// Statements
// ---------------------------------------------------------------------------------------------

struct StatementRequest {
    gateway_code: String,
    from: String,
    to: String,
    merchant_id: Option<String>,
    currency: Option<String>,
    anomalies: Anomalies,
}

fn parse_currency(value: Option<&str>, field: &str) -> ApiResult<Option<String>> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let upper = raw.to_ascii_uppercase();
    if upper.len() != 3 || !upper.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return Err(invalid_body_details(
            field,
            "must be a 3-letter ISO currency code",
        ));
    }
    Ok(Some(upper))
}

fn parse_merchant(value: Option<&Value>) -> ApiResult<Option<String>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) if raw.trim().is_empty() => Ok(None),
        Some(Value::String(raw)) if is_uuid(raw.trim()) => Ok(Some(raw.trim().to_owned())),
        _ => Err(invalid_body_details("merchantId", "must be a UUID")),
    }
}

fn parse_exact_decimal(raw: &str, field: &str) -> ApiResult<Decimal> {
    Decimal::from_str_exact(raw.trim())
        .or_else(|_| Decimal::from_scientific(raw.trim()))
        .map_err(|_| invalid_body_details(field, "must be a finite decimal number"))
}

fn parse_decimal_anomaly(value: Option<&Value>, field: &str) -> ApiResult<Option<Decimal>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => parse_exact_decimal(&number.to_string(), field).map(Some),
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            parse_exact_decimal(trimmed, field).map(Some)
        }
        Some(_) => Err(invalid_body_details(
            field,
            "must be a finite decimal number",
        )),
    }
}

fn parse_anomalies(anomalies_body: Option<&Value>) -> ApiResult<Anomalies> {
    let body = match anomalies_body {
        None | Some(Value::Null) => &Value::Null,
        Some(Value::Object(_)) => anomalies_body.unwrap_or(&Value::Null),
        Some(_) => return Err(invalid_body_details("anomalies", "must be an object")),
    };
    let percent = parse_decimal_anomaly(body.get("feeVariancePercent"), "feeVariancePercent")?
        .unwrap_or(Decimal::ZERO)
        .clamp(Decimal::ZERO, Decimal::from(100));
    let amount = parse_decimal_anomaly(body.get("feeVarianceAmount"), "feeVarianceAmount")?
        .unwrap_or_else(|| Decimal::new(15, 2))
        .max(Decimal::ZERO);
    let max_amount = Decimal::new(MAX_FEE_VARIANCE_AMOUNT, 4);
    if amount > max_amount {
        return Err(invalid_body_details(
            "feeVarianceAmount",
            "exceeds the supported maximum",
        ));
    }
    // Fee variance is money: normalise to exact 4-decimal half-up micros before handing the
    // legacy f64 fields to statements.rs, so no binary-float parsing/rounding decision is made
    // in the portal boundary.
    let amount = amount.round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero);
    let percent_f64 = percent
        .to_f64()
        .filter(|value| value.is_finite())
        .ok_or_else(|| {
            invalid_body_details("feeVariancePercent", "must be a finite decimal number")
        })?;
    let amount_f64 = amount
        .to_f64()
        .filter(|value| value.is_finite())
        .ok_or_else(|| {
            invalid_body_details("feeVarianceAmount", "must be a finite decimal number")
        })?;
    Ok(Anomalies {
        fee_variance_percent: percent_f64,
        fee_variance_amount: amount_f64,
        omit_one: body
            .get("omitOne")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        add_unrecorded: body
            .get("addUnrecorded")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn statement_lines_for(
    state: &AppState,
    request: &StatementRequest,
    plane: &str,
) -> ApiResult<Vec<StatementLine>> {
    let from_instant = chrono::DateTime::parse_from_rfc3339(&request.from)
        .map_err(|_| ApiError::new(400, "INVALID_WINDOW", "from must be an ISO instant"))?;
    let to_instant = chrono::DateTime::parse_from_rfc3339(&request.to)
        .map_err(|_| ApiError::new(400, "INVALID_WINDOW", "to must be an ISO instant"))?;
    if from_instant > to_instant {
        return Err(ApiError::new(
            400,
            "INVALID_WINDOW",
            "from must be before to",
        ));
    }
    let mut clauses = vec![
        "execution_plane = ?".to_owned(),
        "gateway_code = ?".to_owned(),
        "COALESCE(updated_at, created_at) >= ?".to_owned(),
        "COALESCE(updated_at, created_at) <= ?".to_owned(),
    ];
    let mut params = vec![
        crate::db::text(plane),
        crate::db::text(request.gateway_code.clone()),
        crate::db::text(request.from.clone()),
        crate::db::text(request.to.clone()),
    ];
    if let Some(merchant_id) = &request.merchant_id {
        clauses.push("merchant_id = ?".to_owned());
        params.push(crate::db::text(merchant_id.clone()));
    }
    if let Some(currency) = &request.currency {
        clauses.push("UPPER(COALESCE(currency, 'LYD')) = ?".to_owned());
        params.push(crate::db::text(currency.clone()));
    }
    let rows = state.db.query_json(
        &format!(
            "SELECT * FROM fake_transactions WHERE {} ORDER BY created_at ASC, id ASC",
            clauses.join(" AND ")
        ),
        params,
    )?;
    let lines = rows
        .iter()
        .filter(|row| {
            row.get("status")
                .and_then(Value::as_str)
                .is_some_and(|status| SETTLED_STATUSES.contains(&status))
        })
        .map(|row| {
            let normalized = row
                .get("normalized_amount_lyd")
                .and_then(Value::as_str)
                .unwrap_or("0.0000");
            StatementLine {
                provider_reference: row
                    .get("provider_reference")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                our_reference: row
                    .get("our_reference")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                amount: normalized.to_owned(),
                fee: row
                    .get("gateway_fee_lyd")
                    .and_then(Value::as_str)
                    .unwrap_or("0.0000")
                    .to_owned(),
                currency: row
                    .get("currency")
                    .and_then(Value::as_str)
                    .unwrap_or("LYD")
                    .to_owned(),
                status: row
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                settled_at: row
                    .get("updated_at")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            }
        })
        .collect::<Vec<_>>();
    Ok(apply_anomalies(
        &lines,
        &request.anomalies,
        &format!("{}:{}:{}", request.gateway_code, request.from, request.to),
    ))
}

fn statement_currency(lines: &[StatementLine], fallback: &str) -> String {
    let Some(first) = lines.first().map(|line| line.currency.clone()) else {
        return fallback.to_owned();
    };
    if lines.iter().any(|line| line.currency != first) {
        "MIXED".to_owned()
    } else {
        first
    }
}

#[allow(clippy::too_many_arguments)]
fn statement_response(
    id: &str,
    gateway_code: &str,
    execution_plane: &str,
    currency: &str,
    format: &str,
    from: &str,
    to: &str,
    lines: &[StatementLine],
    file_gateway: &str,
) -> AppResponse {
    match format {
        "json" => {
            let json_lines: Vec<Value> = lines.iter().map(StatementLine::to_json).collect();
            AppResponse::json(
                200,
                json!({
                    "id": id,
                    "gatewayCode": gateway_code,
                    "executionPlane": execution_plane,
                    "currency": currency,
                    "from": from,
                    "to": to,
                    "rows": json_lines.len(),
                    "truncated": false,
                    "lines": json_lines,
                }),
            )
            .with_header(
                "content-disposition",
                format!("attachment; filename=\"{file_gateway}-statement.json\""),
            )
        }
        "xlsx" => AppResponse::bytes(
            200,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            statement_xlsx(file_gateway, lines),
        )
        .with_header(
            "content-disposition",
            format!("attachment; filename=\"{file_gateway}-statement.xlsx\""),
        ),
        _ => AppResponse::text(200, "text/csv", to_csv(lines)).with_header(
            "content-disposition",
            format!("attachment; filename=\"{file_gateway}-statement.csv\""),
        ),
    }
}

fn generate_statement_route(
    state: &AppState,
    request: &IncomingRequest,
    actor: &str,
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
    let format = body
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("csv")
        .to_owned();
    if !["csv", "json", "xlsx"].contains(&format.as_str()) {
        return Err(invalid_body_details("format", "must be csv, json or xlsx"));
    }
    let merchant_id = parse_merchant(body.get("merchantId"))?;
    let currency = parse_currency(body.get("currency").and_then(Value::as_str), "currency")?;
    let anomalies = parse_anomalies(body.get("anomalies"))?;
    let from = body
        .get("from")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            (chrono::Utc::now() - chrono::Duration::days(30))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        });
    let to = body
        .get("to")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
    let request = StatementRequest {
        gateway_code: gateway_code.clone(),
        from,
        to,
        merchant_id: merchant_id.clone(),
        currency: currency.clone(),
        anomalies,
    };
    let lines = statement_lines_for(state, &request, plane)?;
    let statement_currency = statement_currency(&lines, currency.as_deref().unwrap_or("LYD"));
    let id = uuid_v7();
    let anomaly_json = json!({
        "feeVariancePercent": request.anomalies.fee_variance_percent,
        "feeVarianceAmount": request.anomalies.fee_variance_amount,
        "omitOne": request.anomalies.omit_one,
        "addUnrecorded": request.anomalies.add_unrecorded,
        "merchantId": request.merchant_id,
        "currency": currency,
    })
    .to_string();
    state.db.execute(
        "INSERT INTO fake_statements (id, gateway_code, execution_plane, currency, format, window_start, window_end, anomaly_json, row_count, created_at)
         VALUES (?,?,?,?,?,?,?,?,?,?)",
        vec![
            crate::db::text(id.clone()),
            crate::db::text(gateway_code.clone()),
            crate::db::text(plane),
            crate::db::text(statement_currency.clone()),
            crate::db::text(format.clone()),
            crate::db::text(request.from.clone()),
            crate::db::text(request.to.clone()),
            crate::db::text(anomaly_json),
            crate::db::int(lines.len() as i64),
            crate::db::text(now_iso()),
        ],
    )?;
    write_portal_audit(
        state,
        plane,
        actor,
        "STATEMENT_GENERATED",
        &id,
        &json!({
            "gatewayCode": gateway_code,
            "format": format,
            "currency": currency,
            "merchantId": merchant_id,
            "rows": lines.len(),
            "from": request.from,
            "to": request.to,
        }),
    )?;
    state.hub.broadcast_in_plane(
        plane,
        "statement.generated",
        json!({
            "id": id,
            "gatewayCode": gateway_code,
            "format": format,
            "rows": lines.len(),
            "currency": statement_currency,
        }),
    );
    Ok(statement_response(
        &id,
        &gateway_code,
        plane,
        &statement_currency,
        &format,
        &request.from,
        &request.to,
        &lines,
        &gateway_code,
    ))
}

fn download_statement_route(state: &AppState, id: &str, plane: &str) -> ApiResult<AppResponse> {
    let row = state
        .db
        .query_one_json(
            "SELECT * FROM fake_statements WHERE id = ? AND execution_plane = ?",
            vec![crate::db::text(id), crate::db::text(plane)],
        )?
        .ok_or_else(|| ApiError::new(404, "STATEMENT_NOT_FOUND", "Statement not found"))?;
    let gateway_code = row
        .get("gateway_code")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let format = row
        .get("format")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| "csv".to_owned());
    let from = row
        .get("window_start")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let to = row
        .get("window_end")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let stored_currency = row
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or("LYD")
        .to_owned();
    let currency = if stored_currency == "MIXED" || stored_currency.is_empty() {
        None
    } else {
        Some(stored_currency.clone())
    };
    let anomalies_value: Value = row
        .get("anomaly_json")
        .and_then(Value::as_str)
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .unwrap_or(Value::Null);
    let merchant_id = parse_merchant(anomalies_value.get("merchantId"))?;
    let request = StatementRequest {
        gateway_code: gateway_code.clone(),
        from,
        to,
        merchant_id,
        currency,
        anomalies: parse_anomalies(Some(&anomalies_value))?,
    };
    let lines = statement_lines_for(state, &request, plane)?;
    let currency = statement_currency(&lines, &stored_currency);
    Ok(statement_response(
        id,
        &gateway_code,
        plane,
        &currency,
        &format,
        &request.from,
        &request.to,
        &lines,
        &gateway_code,
    ))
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
    scope: Option<&str>,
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
        merchant_id: scope
            .map(str::to_owned)
            .or_else(|| request.query.get("merchantId").cloned()),
        status: request.query.get("status").cloned(),
        instrument_type: request.query.get("instrumentType").cloned(),
        scope: if scope.is_some() {
            None
        } else {
            request.query.get("scope").cloned()
        },
        created_from: request.query.get("from").cloned(),
        created_to: request.query.get("to").cloned(),
        search: search.clone(),
        page,
        page_size,
        include_global: scope.is_none()
            && request.query.get("includeGlobal").map(String::as_str) == Some("true"),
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
    actor: &str,
    plane: &str,
    scope: Option<&str>,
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
    let requested_merchant = match body.get("merchantId") {
        Some(Value::String(value)) if is_uuid(value) => Some(value.as_str()),
        Some(Value::Null) | None => None,
        _ => return Err(invalid_body_details("merchantId", "must be a UUID")),
    };
    if let (Some(scope), Some(requested)) = (scope, requested_merchant) {
        if requested != scope {
            return Err(merchant_scope_forbidden(
                "A merchant-scoped session can only create accounts for its own merchant",
            ));
        }
    }
    let merchant_id = scope.or(requested_merchant);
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
    write_portal_audit(
        state,
        plane,
        actor,
        "ACCOUNT_CREATED",
        &account.id,
        &json!({
            "railCode": account.rail_code,
            "gatewayCode": account.gateway_code,
            "merchantId": account.merchant_id,
            "identifier": account.identifier,
            "currency": account.currency,
            "instrumentType": account.instrument_type,
            "status": account.status,
            "availableBalanceLyd": account.available_balance_lyd,
            "dailyLimitLyd": account.daily_limit_lyd,
        }),
    )?;
    state.hub.broadcast_in_plane(
        plane,
        "account.updated",
        json!({"account": account_broadcast_json(&account), "created": true}),
    );
    Ok(AppResponse::json(
        201,
        json!({"account": account_json(&account)}),
    ))
}

fn patch_account_route(
    state: &AppState,
    request: &IncomingRequest,
    actor: &str,
    id: &str,
    plane: &str,
    scope: Option<&str>,
) -> ApiResult<AppResponse> {
    ensure_account_scoped(state, id, plane, scope)?;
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
            actor: Some(actor),
            reason: Some(&reason),
        },
        plane,
    )?;
    write_portal_audit(
        state,
        plane,
        actor,
        "ACCOUNT_UPDATED",
        &updated.id,
        &json!({
            "reason": reason,
            "quickPreset": quick,
            "availableBalanceLyd": updated.available_balance_lyd,
            "dailyLimitLyd": updated.daily_limit_lyd,
            "dailySpentLyd": updated.daily_spent_lyd,
            "status": updated.status,
            "merchantId": updated.merchant_id,
            "staticOtpChanged": body.get("staticOtp").is_some(),
            "presetFault": updated.preset_fault,
        }),
    )?;
    state.hub.broadcast_in_plane(
        plane,
        "account.updated",
        json!({"account": account_broadcast_json(&updated)}),
    );
    Ok(AppResponse::json(
        200,
        json!({"account": account_json(&updated)}),
    ))
}

fn can_simulate_async_approval(transaction: &Transaction) -> bool {
    let async_modes = [
        "QR_DISPLAY",
        "PUSH_APPROVAL",
        "PAY_CODE",
        "DEEP_LINK",
        "REDIRECT",
        "EMBEDDED",
    ];
    async_modes.contains(&transaction.collection_mode.as_str())
        && crate::lifecycle::is_open_status(&transaction.status)
}

fn checkout_helper(
    state: &AppState,
    reference: &str,
    plane: &str,
    scope: Option<&str>,
) -> ApiResult<AppResponse> {
    let Some(transaction) = find_transaction_any_in_plane(&state.db, reference, plane)? else {
        return Ok(AppResponse::json(
            200,
            json!({"activeAttemptSecrets": Value::Null}),
        ));
    };
    if scope.is_some_and(|scope| transaction.merchant_id.as_deref() != Some(scope)) {
        return Ok(AppResponse::json(
            200,
            json!({"activeAttemptSecrets": Value::Null}),
        ));
    }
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
                "canSimulateMobilePushOrQrApproval": can_simulate_async_approval(&transaction),
                "canSimulateCollectionMode": async_modes.contains(&transaction.collection_mode.as_str()),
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
    actor: &str,
    reference: &str,
    plane: &str,
    scope: Option<&str>,
) -> ApiResult<AppResponse> {
    let transaction =
        find_transaction_any_in_plane(&state.db, reference, plane)?.ok_or_else(|| {
            ApiError::new(
                404,
                "FAKE_TX_NOT_FOUND",
                format!("Transaction {reference} not found"),
            )
        })?;
    if scope.is_some_and(|scope| transaction.merchant_id.as_deref() != Some(scope)) {
        return Err(ApiError::new(
            404,
            "FAKE_TX_NOT_FOUND",
            format!("Transaction {reference} not found"),
        ));
    }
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
    if matches!(
        action,
        "APPROVE_PUSH_OR_QR" | "DECLINE_PUSH_OR_QR" | "APPROVE_WITH_VARIANCE"
    ) && !can_simulate_async_approval(&transaction)
    {
        return Err(ApiError::new(
            409,
            "COLLECTION_MODE_NOT_SIMULATABLE",
            format!(
                "Collection mode {} in status {} cannot simulate QR/push approval",
                transaction.collection_mode, transaction.status
            ),
        ));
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
        "APPROVE_PUSH_OR_QR" => {
            let settled = transaction.normalized_amount_lyd.clone();
            state.db.transaction(|connection| {
                let locked =
                    crate::db::lock_transaction_in_plane_conn(connection, &transaction.id, plane)?
                        .ok_or_else(|| {
                            ApiError::new(
                                404,
                                "FAKE_TX_NOT_FOUND",
                                format!("Transaction {} not found", transaction.id),
                            )
                        })?;
                if scope.is_some_and(|scope| locked.merchant_id.as_deref() != Some(scope)) {
                    return Err(ApiError::new(
                        404,
                        "FAKE_TX_NOT_FOUND",
                        format!("Transaction {} not found", transaction.id),
                    ));
                }
                crate::lifecycle::validate_operation(
                    &locked.status,
                    crate::lifecycle::Operation::Confirm,
                )?;
                let _ = capture_hold_conn(connection, &today, &locked.id, None)?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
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
            let settled = lyd(micros(&transaction.normalized_amount_lyd) + 500);
            let settled_for_tx = settled.clone();
            state.db.transaction(|connection| {
                let locked =
                    crate::db::lock_transaction_in_plane_conn(connection, &transaction.id, plane)?
                        .ok_or_else(|| {
                            ApiError::new(
                                404,
                                "FAKE_TX_NOT_FOUND",
                                format!("Transaction {} not found", transaction.id),
                            )
                        })?;
                if scope.is_some_and(|scope| locked.merchant_id.as_deref() != Some(scope)) {
                    return Err(ApiError::new(
                        404,
                        "FAKE_TX_NOT_FOUND",
                        format!("Transaction {} not found", transaction.id),
                    ));
                }
                crate::lifecycle::validate_operation(
                    &locked.status,
                    crate::lifecycle::Operation::Confirm,
                )?;
                let _ = capture_hold_conn(connection, &today, &locked.id, Some(&settled))?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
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
            state.db.transaction(|connection| {
                let locked =
                    crate::db::lock_transaction_in_plane_conn(connection, &transaction.id, plane)?
                        .ok_or_else(|| {
                            ApiError::new(
                                404,
                                "FAKE_TX_NOT_FOUND",
                                format!("Transaction {} not found", transaction.id),
                            )
                        })?;
                if scope.is_some_and(|scope| locked.merchant_id.as_deref() != Some(scope)) {
                    return Err(ApiError::new(
                        404,
                        "FAKE_TX_NOT_FOUND",
                        format!("Transaction {} not found", transaction.id),
                    ));
                }
                crate::lifecycle::validate_operation(
                    &locked.status,
                    crate::lifecycle::Operation::Cancel,
                )?;
                let _ = release_hold_conn(
                    connection,
                    &locked.id,
                    "Customer rejected push/QR on the simulated mobile app",
                )?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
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
        "FIRE_WEBHOOK_NOW" => {
            // Pure webhook dispatch: never changes the transaction status or settles funds.
            let mut payload = base_payload;
            payload["status"] = json!(body.get("status").and_then(Value::as_str).unwrap_or("PAID"));
            let event = body
                .get("event")
                .and_then(Value::as_str)
                .unwrap_or("payment.paid");
            dispatch_action_webhook(
                state,
                &transaction,
                event,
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
    write_portal_audit(
        state,
        plane,
        actor,
        "CHECKOUT_SIMULATED",
        &transaction.id,
        &json!({
            "action": action,
            "collectionMode": transaction.collection_mode,
            "statusBefore": transaction.status,
        }),
    )?;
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
    let requested_currency =
        parse_currency(body.get("currency").and_then(Value::as_str), "currency")?;
    let statement_rows: Vec<Value> = list_clearing_rows_in_plane(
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
            // Group `byCurrency` across all currencies; `rows`/`totals` stay filtered below.
            currency: None,
        },
        plane,
    )?
    .into_iter()
    .map(|row| {
        json!({
            "id": row.get("id").cloned().unwrap_or(Value::Null),
            "transactionId": row.get("transaction_id").cloned().unwrap_or(Value::Null),
            "gatewayCode": row.get("gateway_code").cloned().unwrap_or(Value::Null),
            "railCode": row.get("rail_code").cloned().unwrap_or(Value::Null),
            "accountId": row.get("account_id").cloned().unwrap_or(Value::Null),
            "ourReference": row.get("our_reference").cloned().unwrap_or(Value::Null),
            "providerReference": row.get("provider_reference").cloned().unwrap_or(Value::Null),
            "currency": row.get("currency").cloned().unwrap_or(Value::Null),
            "status": row.get("status").cloned().unwrap_or(Value::Null),
            "entryType": row.get("entry_type").cloned().unwrap_or(Value::Null),
            "amountLyd": row.get("amount_lyd").cloned().unwrap_or(Value::Null),
            "gatewayFeeLyd": row.get("gateway_fee_lyd").cloned().unwrap_or(Value::Null),
            "createdAt": row.get("created_at").cloned().unwrap_or(Value::Null),
        })
    })
    .collect();
    let mut grouped: BTreeMap<String, (i64, i64, i64)> = BTreeMap::new();
    for row in &statement_rows {
        let entry_type = row.get("entryType").and_then(Value::as_str).unwrap_or("");
        let amount = row
            .get("amountLyd")
            .and_then(Value::as_str)
            .unwrap_or("0.0000");
        let fee = row
            .get("gatewayFeeLyd")
            .and_then(Value::as_str)
            .unwrap_or("0.0000");
        let currency = row
            .get("currency")
            .and_then(Value::as_str)
            .unwrap_or("LYD")
            .trim()
            .to_ascii_uppercase();
        let totals = grouped.entry(currency).or_insert((0, 0, 0));
        match entry_type {
            "CAPTURE" => {
                totals.0 += micros(amount);
                totals.2 += micros(fee);
            }
            "REFUND" => totals.1 += micros(amount),
            _ => {}
        }
    }
    if requested_currency.is_none() && grouped.len() > 1 {
        return Err(ApiError::new(
            400,
            "CURRENCY_FILTER_REQUIRED",
            "Clearing totals cannot aggregate across currencies; supply a currency filter",
        )
        .with_details(json!({
            "currencies": grouped.keys().cloned().collect::<Vec<_>>(),
        })));
    }
    let rows: Vec<Value> = statement_rows
        .into_iter()
        .filter(|row| {
            requested_currency.as_deref().is_none_or(|wanted| {
                row.get("currency")
                    .and_then(Value::as_str)
                    .unwrap_or("LYD")
                    .eq_ignore_ascii_case(wanted)
            })
        })
        .collect();
    let mut overall = (0i64, 0i64, 0i64);
    let mut csv_rows = Vec::new();
    for row in &rows {
        let entry_type = row.get("entryType").and_then(Value::as_str).unwrap_or("");
        let amount = row
            .get("amountLyd")
            .and_then(Value::as_str)
            .unwrap_or("0.0000");
        let fee = row
            .get("gatewayFeeLyd")
            .and_then(Value::as_str)
            .unwrap_or("0.0000");
        let currency = row.get("currency").and_then(Value::as_str).unwrap_or("LYD");
        match entry_type {
            "CAPTURE" => {
                overall.0 += micros(amount);
                overall.2 += micros(fee);
            }
            "REFUND" => overall.1 += micros(amount),
            _ => {}
        }
        let entry_label = match entry_type {
            "CAPTURE" => "SETTLEMENT",
            "REFUND" => "REVERSAL",
            other => other,
        };
        csv_rows.push(csv_row(&[
            row.get("ourReference")
                .and_then(Value::as_str)
                .unwrap_or(""),
            row.get("providerReference")
                .and_then(Value::as_str)
                .unwrap_or(""),
            row.get("gatewayCode").and_then(Value::as_str).unwrap_or(""),
            row.get("railCode").and_then(Value::as_str).unwrap_or(""),
            currency,
            row.get("status").and_then(Value::as_str).unwrap_or(""),
            entry_label,
            amount,
            fee,
            row.get("createdAt").and_then(Value::as_str).unwrap_or(""),
        ]));
    }
    let totals_for = |(gross, refunds, fees): (i64, i64, i64)| {
        json!({
            "grossLyd": lyd(gross),
            "refundsLyd": lyd(refunds),
            "netLyd": lyd(gross - refunds),
            "feesLyd": lyd(fees),
        })
    };
    let top_totals = requested_currency
        .as_deref()
        .map(|currency| {
            grouped
                .get(&currency.to_ascii_uppercase())
                .copied()
                .unwrap_or((0, 0, 0))
        })
        .unwrap_or(overall);
    let by_currency: serde_json::Map<String, Value> = grouped
        .into_iter()
        .map(|(currency, totals)| (currency, totals_for(totals)))
        .collect();
    let csv = format!(
        "our_reference,provider_reference,gateway_code,rail_code,currency,status,entry_type,amount_lyd,fee_lyd,occurred_at\n{}",
        csv_rows.join("\n")
    );
    Ok(AppResponse::json(
        200,
        json!({
            "rows": rows,
            "totals": totals_for(top_totals),
            "byCurrency": by_currency,
            "currency": requested_currency,
            "csv": csv,
        }),
    ))
}

fn settle_clearing(
    state: &AppState,
    request: &IncomingRequest,
    actor: &str,
    plane: &str,
) -> ApiResult<AppResponse> {
    let body = request.json_body();
    let gateway_code = body
        .get("gatewayCode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let rail_code = body
        .get("railCode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let currency = parse_currency(body.get("currency").and_then(Value::as_str), "currency")?;
    let now = now_iso();
    let settled = state.db.transaction(|connection| {
        let mut scope_clauses = vec!["execution_plane = ?".to_owned()];
        let mut scope_params = vec![crate::db::text(plane)];
        if let Some(gateway) = &gateway_code {
            scope_clauses.push("gateway_code = ?".to_owned());
            scope_params.push(crate::db::text(gateway.clone()));
        }
        if let Some(rail) = &rail_code {
            scope_clauses.push("rail_code = ?".to_owned());
            scope_params.push(crate::db::text(rail.clone()));
        }
        if let Some(currency) = &currency {
            scope_clauses.push("UPPER(COALESCE(currency, 'LYD')) = ?".to_owned());
            scope_params.push(crate::db::text(currency.clone()));
        }
        let scope_where = scope_clauses.join(" AND ");
        let mut update_params = vec![crate::db::text(now.clone())];
        update_params.extend(scope_params.clone());
        let changed = connection.execute(
            &format!(
                "UPDATE fake_clearing_entries SET settled_at = ? WHERE settled_at IS NULL AND {scope_where}"
            ),
            crate::sql_compat::params_from_iter(update_params),
        )? as i64;
        let mut pool_rows = connection.query_rows(
            &format!(
                "SELECT id, pending_settlement_lyd, settled_lyd FROM fake_merchant_clearing_pools WHERE {scope_where}"
            ),
            crate::sql_compat::params_from_iter(scope_params),
        )?;
        while let Some(row) = pool_rows.next()? {
            let id: String = row.get("id")?;
            let pending: String = row.get("pending_settlement_lyd")?;
            let settled_before: String = row.get("settled_lyd")?;
            let accumulated = lyd(micros(&settled_before) + micros(&pending));
            connection.execute(
                "UPDATE fake_merchant_clearing_pools
                    SET settled_lyd = ?, pending_settlement_lyd = '0.0000', updated_at = ?
                  WHERE id = ? AND execution_plane = ?",
                crate::params![accumulated, now, id, plane],
            )?;
        }
        Ok(changed)
    })?;
    write_portal_audit(
        state,
        plane,
        actor,
        "CLEARING_SETTLED",
        gateway_code.as_deref().unwrap_or("all"),
        &json!({
            "gatewayCode": gateway_code,
            "railCode": rail_code,
            "currency": currency,
            "settled": settled,
        }),
    )?;
    Ok(AppResponse::json(
        200,
        json!({
            "ok": true,
            "settled": settled,
            "scope": {
                "gatewayCode": gateway_code,
                "railCode": rail_code,
                "currency": currency,
            },
        }),
    ))
}

// ---------------------------------------------------------------------------------------------
// Hosted pages
// ---------------------------------------------------------------------------------------------

fn hosted_session(state: &AppState, id: &str, plane: &str) -> ApiResult<AppResponse> {
    let transaction = transaction_for(state, id, plane, None)?;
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

fn begin_hosted_action_tx(
    connection: &crate::sql_compat::Connection,
    transaction_id: &str,
    plane: &str,
    jti: &str,
    expires_ms: i64,
    operation: crate::lifecycle::Operation,
) -> ApiResult<Transaction> {
    let locked = crate::db::lock_transaction_in_plane_conn(connection, transaction_id, plane)?
        .ok_or_else(|| {
            ApiError::new(
                404,
                "TRANSACTION_NOT_FOUND",
                format!("No fake transaction '{transaction_id}'"),
            )
        })?;
    let used = connection
        .query_row(
            "SELECT jti FROM fake_hosted_action_uses WHERE jti = ?",
            crate::params![jti.to_owned()],
            |row| row.get::<_, String>(0),
        )
        .optional()?
        .is_some();
    if used {
        return Err(ApiError::new(
            401,
            "HOSTED_ACTION_TOKEN_REQUIRED",
            "A valid single-use X-Hosted-Action-Token for this session is required",
        ));
    }
    crate::lifecycle::validate_operation(&locked.status, operation)?;
    let inserted = connection.execute(
        "INSERT OR IGNORE INTO fake_hosted_action_uses
           (jti, execution_plane, expires_at, created_at)
         VALUES (?,?,?,?)",
        crate::params![
            jti.to_owned(),
            plane.to_owned(),
            expires_ms,
            AppState::now_ms(),
        ],
    )?;
    if inserted != 1 {
        return Err(ApiError::new(
            401,
            "HOSTED_ACTION_TOKEN_REQUIRED",
            "A valid single-use X-Hosted-Action-Token for this session is required",
        ));
    }
    Ok(locked)
}

fn hosted_action(
    state: &AppState,
    request: &IncomingRequest,
    actor: &str,
    id: &str,
    plane: &str,
) -> ApiResult<AppResponse> {
    let transaction = transaction_for(state, id, plane, None)?;
    let Some((jti, expires_ms)) = verify_hosted_action_token(
        state,
        request.header("x-hosted-action-token"),
        &transaction.id,
    ) else {
        return Err(ApiError::new(
            401,
            "HOSTED_ACTION_TOKEN_REQUIRED",
            "A valid single-use X-Hosted-Action-Token for this session is required",
        ));
    };
    let body = request.json_body();
    let action = body
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_body_details("action", "is required"))?
        .to_owned();
    let operation = match action.as_str() {
        "APPROVE" | "APPROVE_TAMPERED" | "DROP_WEBHOOK" | "ABANDON" => {
            crate::lifecycle::Operation::Confirm
        }
        "DECLINE" | "CANCEL" => crate::lifecycle::Operation::Cancel,
        _ => return Err(invalid_body_details("action", "unknown action")),
    };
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
    match action.as_str() {
        "APPROVE" | "APPROVE_TAMPERED" => {
            let settled = transaction.normalized_amount_lyd.clone();
            state.db.transaction(|connection| {
                let locked = begin_hosted_action_tx(
                    connection,
                    &transaction.id,
                    plane,
                    &jti,
                    expires_ms,
                    operation,
                )?;
                let _ = capture_hold_conn(connection, &today, &locked.id, None)?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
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
        "DROP_WEBHOOK" | "ABANDON" => {
            state.db.transaction(|connection| {
                let locked = begin_hosted_action_tx(
                    connection,
                    &transaction.id,
                    plane,
                    &jti,
                    expires_ms,
                    operation,
                )?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
                    &[("status", json!("AWAITING_ACTION"))],
                )
            })?;
            if action == "ABANDON" {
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
        }
        "DECLINE" => {
            state.db.transaction(|connection| {
                let locked = begin_hosted_action_tx(
                    connection,
                    &transaction.id,
                    plane,
                    &jti,
                    expires_ms,
                    operation,
                )?;
                let _ = release_hold_conn(
                    connection,
                    &locked.id,
                    "Customer declined on the hosted page",
                )?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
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
            state.db.transaction(|connection| {
                let locked = begin_hosted_action_tx(
                    connection,
                    &transaction.id,
                    plane,
                    &jti,
                    expires_ms,
                    operation,
                )?;
                let _ = release_hold_conn(
                    connection,
                    &locked.id,
                    "Customer cancelled on the hosted page",
                )?;
                cas_update_transaction_conn(
                    connection,
                    plane,
                    &locked,
                    &[("status", json!("CANCELLED"))],
                )
            })?;
            redirect_url = transaction.cancel_url.clone().unwrap_or(redirect_url);
        }
        _ => return Err(invalid_body_details("action", "unknown action")),
    }
    write_portal_audit(
        state,
        plane,
        actor,
        "HOSTED_ACTION",
        &transaction.id,
        &json!({"action": action, "statusBefore": transaction.status}),
    )?;
    state.hub.broadcast_in_plane(
        plane,
        "hosted.action",
        json!({"transactionId": transaction.id, "action": action, "plane": plane}),
    );
    let updated = transaction_for(state, &transaction.id, plane, None)?;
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
    state.hub.broadcast_in_plane(
        plane,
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

fn write_portal_audit(
    state: &AppState,
    plane: &str,
    actor: &str,
    action: &str,
    target: &str,
    payload: &Value,
) -> ApiResult<()> {
    let redacted = crate::redact::redact_body(&payload.to_string());
    state.db.execute(
        "INSERT INTO fake_portal_audit (id, execution_plane, actor, action, target, payload_json, created_at) VALUES (?,?,?,?,?,?,?)",
        vec![
            crate::db::text(uuid_v7()),
            crate::db::text(plane),
            crate::db::text(actor),
            crate::db::text(action),
            crate::db::text(target),
            crate::db::text(redacted),
            crate::db::text(now_iso()),
        ],
    )?;
    Ok(())
}

fn credential_view(credential: &crate::provider_auth::ProviderCredential) -> Value {
    let mut value = credential.json();
    let now = now_iso();
    let active = value
        .get("status")
        .and_then(Value::as_str)
        .is_some_and(|status| status == crate::provider_auth::STATUS_ACTIVE);
    let expired = value
        .get("expiresAt")
        .and_then(Value::as_str)
        .is_some_and(|expires_at| expires_at <= now.as_str());
    if active && expired {
        if let Some(object) = value.as_object_mut() {
            object.insert(
                "status".to_owned(),
                json!(crate::provider_auth::STATUS_EXPIRED),
            );
            object.insert(
                "projectedStatus".to_owned(),
                json!(crate::provider_auth::STATUS_EXPIRED),
            );
        }
    }
    value
}

const PROVIDER_WEBHOOK_EVENTS: [(&str, &str, &str); 6] = [
    (
        "payment.paid",
        "Payment captured/settled successfully.",
        "PAID",
    ),
    (
        "payment.refunded",
        "Payment refunded (full or partial).",
        "REFUNDED",
    ),
    (
        "payment.failed",
        "Payment declined or failed terminally.",
        "FAILED",
    ),
    (
        "payment.cancelled",
        "Payment cancelled before completion.",
        "CANCELLED",
    ),
    (
        "payment.voided",
        "Authorization voided before capture.",
        "VOIDED",
    ),
    (
        "payment.reversed",
        "Payment reversed / chargeback outcome recorded.",
        "REVERSED",
    ),
];

fn openapi_path(path: &str) -> String {
    path.split('/')
        .map(|segment| {
            if let Some(name) = segment.strip_prefix(':') {
                format!("{{{name}}}")
            } else {
                segment.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn provider_openapi_document(descriptor: &RailDescriptor) -> Value {
    let mut paths = serde_json::Map::new();
    for endpoint in crate::rails::provider_endpoint_summary(descriptor.gateway_code) {
        let method = endpoint["method"]
            .as_str()
            .unwrap_or("post")
            .to_ascii_lowercase();
        let path = endpoint["path"].as_str().unwrap_or("/");
        let generic = endpoint
            .get("generic")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let phase = endpoint["phase"].as_str().unwrap_or("");
        let operation = endpoint["operation"].as_str().unwrap_or("");
        let full_path = format!(
            "/providers/{}/v1{}",
            descriptor.gateway_code,
            openapi_path(path)
        );
        let entry = paths.entry(full_path).or_insert_with(|| json!({}));
        if let Some(object) = entry.as_object_mut() {
            object.insert(
                method,
                json!({
                    "operationId": operation,
                    "summary": format!(
                        "{} {} ({}{})",
                        endpoint["method"].as_str().unwrap_or(""),
                        path,
                        phase,
                        if generic { " · generic" } else { "" }
                    ),
                    "description": if generic {
                        "Generic lifecycle operation available on every provider."
                    } else {
                        "Provider-specific operation implemented by the Fake Rails engine."
                    },
                    "tags": [if generic { "generic" } else { "provider" }],
                    "x-phase": phase,
                    "x-operation": operation,
                    "x-generic": generic,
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
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": format!("Fake Rails — {}", descriptor.name),
            "version": "v1",
            "description": format!(
                "Emulated provider contract for {} ({}). Collection modes: {}. Endpoints include provider-specific and generic lifecycle operations.",
                descriptor.name,
                descriptor.gateway_code,
                descriptor.collection_modes.join(", ")
            ),
            "x-provider-code": descriptor.gateway_code,
            "x-rail-code": descriptor.rail_code,
        },
        "servers": [{"url": "/"}],
        "tags": [
            {"name": "provider", "description": "Provider-specific endpoints"},
            {"name": "generic", "description": "Generic lifecycle operations shared by every provider"}
        ],
        "components": {
            "securitySchemes": {
                "providerAuth": {
                    "type": "apiKey",
                    "in": "header",
                    "name": "Authorization",
                    "description": "Bearer <keyId>.<secret> (or X-Api-Key + X-Api-Secret, or HMAC signature credentials)"
                }
            }
        },
        "paths": paths
    })
}

fn provider_asyncapi_document(descriptor: &RailDescriptor) -> Value {
    let mut channels = serde_json::Map::new();
    let mut operations = serde_json::Map::new();
    let mut messages = serde_json::Map::new();
    for (event, description, status) in PROVIDER_WEBHOOK_EVENTS {
        let message_name = format!("{}Message", event.replace('.', "_"));
        channels.insert(
            event.to_owned(),
            json!({
                "address": event,
                "title": format!("{event} webhook"),
                "description": description,
                "messages": {
                    message_name.clone(): {"$ref": format!("#/components/messages/{message_name}")}
                },
                "x-canonical-status": status,
            }),
        );
        operations.insert(
            format!("receive_{}", event.replace('.', "_")),
            json!({
                "action": "receive",
                "channel": {"$ref": format!("#/channels/{event}")},
                "summary": description,
                "messages": [{"$ref": format!("#/channels/{event}/messages/{message_name}")}],
            }),
        );
        messages.insert(
            message_name,
            json!({
                "name": event,
                "title": format!("{event} webhook"),
                "payload": {
                    "type": "object",
                    "required": ["event", "reference", "status"],
                    "properties": {
                        "event": {"type": "string", "const": event},
                        "reference": {"type": "string"},
                        "our_reference": {"type": "string"},
                        "provider_reference": {"type": "string"},
                        "transaction_id": {"type": "string"},
                        "amount": {"type": "string"},
                        "currency": {"type": "string"},
                        "status": {"type": "string"},
                        "env": {"type": "string"},
                        "environment": {"type": "string"}
                    }
                }
            }),
        );
    }
    json!({
        "asyncapi": "3.0.0",
        "id": format!("urn:payment-gateway:fake-rails:{}:v1", descriptor.gateway_code),
        "info": {
            "title": format!("Fake Rails — {} webhooks", descriptor.name),
            "version": "v1",
            "description": format!(
                "{} Signed outbound webhooks delivered to allowlisted callback URLs with provider signature profiles.",
                descriptor.name
            ),
            "x-provider-code": descriptor.gateway_code,
            "x-rail-code": descriptor.rail_code,
            "x-signing": {
                "algorithm": "HMAC_SHA256",
                "profile": "provider-specific provider signature profile",
                "canonicalizationMode": "provider-specific (sorted key/value, sorted values, raw body or timestamp + raw body)",
                "signatureHeader": "provider-specific (X-Fake-Rails-Signature default)",
                "delivery": "HTTP POST to allowlisted callback hosts; redirects are not followed"
            }
        },
        "defaultContentType": "application/json",
        "servers": {
            "merchantCallback": {
                "host": "allowlisted.callback.example",
                "protocol": "https",
                "description": "Merchant/core callback endpoint allowlisted by the Fake Rails service (CORE_INBOUND_BASE_URL or FAKE_RAILS_WEBHOOK_ALLOWED_HOSTS)."
            }
        },
        "channels": channels,
        "operations": operations,
        "components": {
            "messages": messages
        }
    })
}

fn provider_markdown_docs(descriptor: &RailDescriptor) -> String {
    let mut doc = format!(
        "# {} — Fake Rails provider contract (v1)\n\nProvider code: `{}` · Rail code: `{}`\n\n## Collection modes\n\n{}\n\n## Authentication\n\nUse `Authorization: Bearer <keyId>.<secret>` (`API_KEY`/`BEARER`) or `X-Api-Key` + `X-Api-Secret`, or HMAC signature credentials. Provider auth is required when credentials exist for the provider/plane or `FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true`.\n\n## Endpoints\n\n",
        descriptor.name,
        descriptor.gateway_code,
        descriptor.rail_code,
        descriptor.collection_modes.join(", ")
    );
    for endpoint in crate::rails::provider_endpoint_summary(descriptor.gateway_code) {
        let generic = endpoint
            .get("generic")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        doc.push_str(&format!(
            "- `{} /providers/{}/v1{}` — {} ({}){}\n",
            endpoint["method"].as_str().unwrap_or(""),
            descriptor.gateway_code,
            openapi_path(endpoint["path"].as_str().unwrap_or("/")),
            endpoint["operation"].as_str().unwrap_or(""),
            endpoint["phase"].as_str().unwrap_or(""),
            if generic {
                " · generic lifecycle operation"
            } else {
                ""
            }
        ));
    }
    doc.push_str("\n## Webhooks\n\n");
    for (event, description, _) in PROVIDER_WEBHOOK_EVENTS {
        doc.push_str(&format!("- `{}` — {}\n", event, description));
    }
    doc.push_str("\nDelivery uses provider HMAC signing profiles and the server-side callback host allowlist; see the bundled provider manuals and `AsyncAPI` document for payload details.\n");
    doc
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
        config.store_mode = "postgres".to_owned();
        config.database_url = Some("postgresql://127.0.0.1/fake_rails".to_owned());
        config.require_provider_auth = true;
        let error = config.validate().expect_err("control token required");
        assert_eq!(error.code, "FAKE_RAILS_WEAK_CREDENTIALS");
        config.require_provider_auth = false;
        config.control_token = Some("control-secret-Rk7Qm2Xv9Lp4Zn8Bc3Wd".to_owned());
        let error = config.validate().expect_err("provider auth required");
        assert_eq!(error.code, "FAKE_RAILS_INSECURE_PROVIDER_AUTH");
        config.require_provider_auth = true;
        assert!(config.validate().is_ok());
        // The production control handler path is exercised on an in-memory state whose config is
        // swapped after startup validation (production refuses SQLite at startup).
        let mut state = crate::state::AppState::new(crate::config::Config::test_config(":memory:"))
            .expect("state");
        state.config = std::sync::Arc::new(config);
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

    use crate::http::ResponseBody;
    use crate::params;

    fn legacy_test_fingerprint(state: &AppState) -> String {
        sha256_hex(
            format!(
                "legacy:{}:{}",
                state.config.admin_user, state.config.admin_password
            )
            .as_bytes(),
        )
    }

    fn tester_token(state: &AppState) -> String {
        let jti = uuid_v7();
        let now = AppState::now_ms();
        let fingerprint = legacy_test_fingerprint(state);
        state
            .db
            .execute(
                "INSERT INTO fake_portal_sessions (jti, username, role, execution_plane_scope, merchant_scope, csrf_token, legacy_admin, created_at, last_seen_at, expires_at, revoked_at, user_fingerprint) VALUES (?,?,?,?,?,?,?,?,?,?,NULL,?)",
                params![
                    jti.clone(),
                    "tester_admin",
                    TESTER_ROLE,
                    Option::<String>::None,
                    Option::<String>::None,
                    "test-csrf-token",
                    1_i64,
                    now,
                    now,
                    now + 3_600_000_i64,
                    fingerprint
                ],
            )
            .expect("insert tester session");
        sign_jwt(
            &[
                ("sub", json!("tester_admin")),
                ("role", json!(TESTER_ROLE)),
                ("jti", json!(jti)),
                ("legacyAdmin", json!(true)),
            ],
            &state.config.jwt_secret,
            3600,
        )
    }

    fn authed_request(method: &str, path: &str, body: &str, token: &str) -> IncomingRequest {
        with_header(
            request(method, path, body),
            "authorization",
            &format!("Bearer {token}"),
        )
    }

    fn with_query(mut req: IncomingRequest, pairs: &[(&str, &str)]) -> IncomingRequest {
        for (key, value) in pairs {
            req.query.insert((*key).to_owned(), (*value).to_owned());
        }
        req
    }

    fn response_json(response: &AppResponse) -> Value {
        match &response.body {
            ResponseBody::Json(value) => value.clone(),
            ResponseBody::Text(text) => serde_json::from_str(text).unwrap_or(Value::Null),
            ResponseBody::Bytes(bytes) => serde_json::from_slice(bytes).unwrap_or(Value::Null),
            _ => Value::Null,
        }
    }

    fn seed_hold(state: &AppState, transaction_id: &str, amount: &str, currency: &str) {
        let account = state
            .db
            .query_one_json(
                "SELECT id FROM fake_accounts WHERE execution_plane = 'SANDBOX' LIMIT 1",
                vec![],
            )
            .expect("account query")
            .expect("seeded account");
        let account_id = account["id"].as_str().expect("account id").to_owned();
        let now = "2026-06-01T10:00:00.000Z".to_owned();
        state
            .db
            .execute(
                "INSERT INTO fake_account_holds (id, account_id, transaction_id, execution_plane, amount_lyd, currency, state, created_at, updated_at)
                 VALUES (?,?,?,?,?,?,?,?,?)",
                params![
                    format!("hold-{transaction_id}"),
                    account_id,
                    transaction_id,
                    "SANDBOX",
                    amount,
                    currency,
                    "HELD",
                    now,
                    now
                ],
            )
            .expect("insert hold");
    }

    #[allow(clippy::too_many_arguments)]
    fn seed_transaction(
        state: &AppState,
        id: &str,
        reference: &str,
        gateway_code: &str,
        rail_code: &str,
        merchant_id: Option<&str>,
        currency: &str,
        collection_mode: &str,
        status: &str,
        amount: &str,
        fee: &str,
        settled: Option<&str>,
    ) {
        let stamp = "2026-06-01T10:00:00.000Z".to_owned();
        let tx = crate::db::Transaction {
            id: id.to_owned(),
            gateway_code: gateway_code.to_owned(),
            rail_code: rail_code.to_owned(),
            execution_plane: "SANDBOX".to_owned(),
            env: "SANDBOX".to_owned(),
            our_reference: reference.to_owned(),
            provider_reference: format!("PRV-{reference}"),
            network_reference: None,
            idempotency_key: None,
            requested_amount_wire: amount.to_owned(),
            normalized_amount_lyd: amount.to_owned(),
            settled_amount_lyd: settled.map(str::to_owned),
            gateway_fee_lyd: fee.to_owned(),
            currency: currency.to_owned(),
            collection_mode: collection_mode.to_owned(),
            customer_identifier_masked: None,
            expected_otp: Some("1234".to_owned()),
            merchant_id: merchant_id.map(str::to_owned),
            qr_payload: None,
            deep_link_url: None,
            redirect_url: None,
            account_id: None,
            held_amount_lyd: None,
            status: status.to_owned(),
            assigned_fail_phase: None,
            assigned_failure_mode: None,
            inquiry_override_status: None,
            return_url: None,
            cancel_url: None,
            webhook_url: None,
            is_seeded_historical: 0,
            created_at: stamp.clone(),
            updated_at: stamp,
        };
        crate::db::insert_transaction(&state.db, &tx).expect("insert transaction");
    }

    #[tokio::test]
    async fn statements_filter_by_merchant_and_currency_with_zero_anomaly_and_download() {
        let state = AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        let token = tester_token(&state);
        let merchant_a = "11111111-1111-4111-8111-111111111111";
        let merchant_b = "22222222-2222-4222-8222-222222222222";
        seed_transaction(
            &state,
            "stmt-tx-1",
            "STMT-A-LYD",
            "edfali",
            "edfali",
            Some(merchant_a),
            "LYD",
            "OTP_PULL",
            "PAID",
            "10.0000",
            "0.1000",
            Some("10.0000"),
        );
        seed_transaction(
            &state,
            "stmt-tx-2",
            "STMT-A-USD",
            "edfali",
            "edfali",
            Some(merchant_a),
            "USD",
            "OTP_PULL",
            "PAID",
            "20.0000",
            "0.2000",
            Some("20.0000"),
        );
        seed_transaction(
            &state,
            "stmt-tx-3",
            "STMT-B-LYD",
            "edfali",
            "edfali",
            Some(merchant_b),
            "LYD",
            "OTP_PULL",
            "PAID",
            "30.0000",
            "0.3000",
            Some("30.0000"),
        );
        let req = authed_request(
            "POST",
            "/statements/generate",
            &json!({
                "gatewayCode": "edfali",
                "format": "json",
                "from": "2026-01-01T00:00:00.000Z",
                "to": "2026-12-31T23:59:59.999Z",
                "merchantId": merchant_a,
                "currency": "LYD",
                "anomalies": {"feeVariancePercent": 100, "feeVarianceAmount": 0}
            })
            .to_string(),
            &token,
        );
        let response = handle_portal(&state, &req)
            .await
            .expect("statement generated");
        assert_eq!(response.status, 200);
        let body = response_json(&response);
        assert_eq!(body["rows"], 1);
        assert_eq!(body["currency"], "LYD");
        let lines = body["lines"].as_array().expect("lines");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["our_reference"], "STMT-A-LYD");
        // Explicit feeVarianceAmount=0 leaves the fee untouched (no fallback to 0.15).
        assert_eq!(lines[0]["fee"], "0.1000");
        let statement_id = body["id"].as_str().expect("statement id").to_owned();
        assert_eq!(
            state
                .db
                .count("SELECT COUNT(*) FROM fake_statements", vec![])
                .expect("count"),
            1
        );
        // Stored download regenerates the same filtered scope without inserting another row.
        let download = handle_portal(
            &state,
            &authed_request(
                "POST",
                &format!("/statements/{statement_id}/download"),
                "{}",
                &token,
            ),
        )
        .await
        .expect("download");
        assert_eq!(download.status, 200);
        let downloaded = response_json(&download);
        assert_eq!(downloaded["rows"], 1);
        assert_eq!(downloaded["lines"][0]["our_reference"], "STMT-A-LYD");
        assert_eq!(
            state
                .db
                .count("SELECT COUNT(*) FROM fake_statements", vec![])
                .expect("count"),
            1
        );
        // Invalid merchant/currency filters are rejected.
        let bad_merchant = handle_portal(
            &state,
            &authed_request(
                "POST",
                "/statements/generate",
                &json!({"gatewayCode": "edfali", "merchantId": "not-a-uuid"}).to_string(),
                &token,
            ),
        )
        .await
        .expect_err("invalid merchant");
        assert_eq!(bad_merchant.status, 400);
        let bad_currency = handle_portal(
            &state,
            &authed_request(
                "POST",
                "/statements/generate",
                &json!({"gatewayCode": "edfali", "currency": "US"}).to_string(),
                &token,
            ),
        )
        .await
        .expect_err("invalid currency");
        assert_eq!(bad_currency.status, 400);
        let missing = handle_portal(
            &state,
            &authed_request("POST", "/statements/no-such/download", "{}", &token),
        )
        .await
        .expect_err("missing statement");
        assert_eq!(missing.status, 404);
        assert_eq!(missing.code, "STATEMENT_NOT_FOUND");

        // Pending-actions summary includes status, currency and execution_plane.
        seed_transaction(
            &state,
            "pending-tx",
            "PENDING-REF",
            "edfali",
            "edfali",
            Some(merchant_a),
            "USD",
            "OTP_PULL",
            "AWAITING_ACTION",
            "15.0000",
            "0.1500",
            None,
        );
        let summary = response_json(
            &handle_portal(
                &state,
                &authed_request("GET", "/transactions/summary", "", &token),
            )
            .await
            .expect("summary"),
        );
        let pending = summary["pendingActions"]
            .as_array()
            .and_then(|rows| rows.first())
            .expect("pending action row");
        assert_eq!(pending["status"], "AWAITING_ACTION");
        assert_eq!(pending["currency"], "USD");
        assert_eq!(pending["execution_plane"], "SANDBOX");
        assert_eq!(pending["our_reference"], "PENDING-REF");
    }

    #[tokio::test]
    async fn scenario_writes_audit_and_presets_reset_all_fields_from_the_baseline() {
        let state = AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        let token = tester_token(&state);
        let put = handle_portal(
            &state,
            &authed_request(
                "PUT",
                "/scenarios/edfali",
                &json!({
                    "overallFailureChancePercent": 35,
                    "autoApproveAsyncAfterSec": 9,
                    "failureModeWeights": {"TERMINAL_DECLINE_INSUFFICIENT_FUNDS": 99}
                })
                .to_string(),
                &token,
            ),
        )
        .await
        .expect("save scenario");
        assert_eq!(put.status, 200);
        let audit = handle_portal(
            &state,
            &authed_request("GET", "/scenarios/edfali/audit", "", &token),
        )
        .await
        .expect("audit");
        let audit_body = response_json(&audit);
        let entries = audit_body["audit"].as_array().expect("audit rows");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["action"], "SCENARIO_UPDATED");
        assert_eq!(entries[0]["actor"], "tester_admin");
        assert_eq!(entries[0]["target"], "edfali");

        let preset = handle_portal(
            &state,
            &authed_request("POST", "/scenarios/preset/edfali/healthy", "{}", &token),
        )
        .await
        .expect("preset");
        let scenario = &response_json(&preset)["scenario"];
        assert_eq!(scenario["overallFailureChancePercent"], 0.0);
        assert!(scenario["autoApproveAsyncAfterSec"].is_null());
        assert_eq!(
            scenario["failureModeWeights"]["TERMINAL_DECLINE_INSUFFICIENT_FUNDS"],
            18.0
        );
        assert_eq!(scenario["latencyMs"]["min"], 20.0);
        assert_eq!(scenario["enabled"], true);

        let audit = response_json(
            &handle_portal(
                &state,
                &authed_request("GET", "/scenarios/edfali/audit", "", &token),
            )
            .await
            .expect("audit"),
        );
        assert_eq!(audit["audit"].as_array().map(Vec::len), Some(2));

        let reset = handle_portal(
            &state,
            &authed_request("POST", "/scenarios/reset", "{}", &token),
        )
        .await
        .expect("reset");
        assert_eq!(
            response_json(&reset)["scenarios"].as_array().map(Vec::len),
            Some(20)
        );
        let audit = response_json(
            &handle_portal(
                &state,
                &authed_request("GET", "/scenarios/edfali/audit", "", &token),
            )
            .await
            .expect("audit"),
        );
        assert_eq!(audit["audit"].as_array().map(Vec::len), Some(3));
        assert_eq!(
            state
                .db
                .count(
                    "SELECT COUNT(*) FROM fake_portal_audit WHERE action = 'SCENARIO_RESET' AND target = 'edfali'",
                    vec![]
                )
                .expect("count"),
            1
        );
    }

    #[tokio::test]
    async fn checkout_simulate_enforces_collection_mode_and_webhook_only_fire_does_not_mutate() {
        let state = AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        let token = tester_token(&state);
        seed_transaction(
            &state,
            "sim-sync",
            "PUSH-SYNC",
            "edfali",
            "edfali",
            None,
            "LYD",
            "OTP_PULL",
            "AWAITING_ACTION",
            "30.0000",
            "0.3000",
            None,
        );
        let rejected = handle_portal(
            &state,
            &authed_request(
                "POST",
                "/checkout-helper/PUSH-SYNC/simulate-action",
                &json!({"action": "APPROVE_PUSH_OR_QR"}).to_string(),
                &token,
            ),
        )
        .await
        .expect_err("sync mode refused");
        assert_eq!(rejected.status, 409);
        assert_eq!(rejected.code, "COLLECTION_MODE_NOT_SIMULATABLE");
        seed_transaction(
            &state,
            "sim-async",
            "PUSH-QR",
            "onepay",
            "onepay",
            None,
            "LYD",
            "QR_DISPLAY",
            "AWAITING_ACTION",
            "30.0000",
            "0.3000",
            None,
        );
        seed_hold(&state, "sim-async", "30.0000", "LYD");
        let fire = handle_portal(
            &state,
            &authed_request(
                "POST",
                "/checkout-helper/PUSH-QR/simulate-action",
                &json!({"action": "FIRE_WEBHOOK_NOW"}).to_string(),
                &token,
            ),
        )
        .await
        .expect("fire webhook");
        assert_eq!(fire.status, 200);
        let after_fire = crate::db::find_transaction_any_in_plane(&state.db, "PUSH-QR", "SANDBOX")
            .expect("lookup")
            .expect("transaction");
        assert_eq!(after_fire.status, "AWAITING_ACTION");
        assert_eq!(after_fire.settled_amount_lyd, None);
        assert!(
            state
                .db
                .count("SELECT COUNT(*) FROM fake_webhook_deliveries", vec![])
                .expect("deliveries")
                >= 1
        );
        let approve = handle_portal(
            &state,
            &authed_request(
                "POST",
                "/checkout-helper/PUSH-QR/simulate-action",
                &json!({"action": "APPROVE_PUSH_OR_QR"}).to_string(),
                &token,
            ),
        )
        .await
        .expect("approve async");
        assert_eq!(approve.status, 200);
        let after_approve =
            crate::db::find_transaction_any_in_plane(&state.db, "PUSH-QR", "SANDBOX")
                .expect("lookup")
                .expect("transaction");
        assert_eq!(after_approve.status, "PAID");
        assert_eq!(after_approve.settled_amount_lyd.as_deref(), Some("30.0000"));
    }

    #[tokio::test]
    async fn concurrent_approve_and_cancel_keep_status_hold_and_clearing_consistent() {
        let state = AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        let token = tester_token(&state);
        seed_transaction(
            &state,
            "race-tx",
            "RACE-REF-1",
            "edfali",
            "edfali",
            None,
            "LYD",
            "OTP_PULL",
            "AWAITING_ACTION",
            "25.0000",
            "0.2500",
            None,
        );
        seed_hold(&state, "race-tx", "25.0000", "LYD");
        let approve = authed_request(
            "POST",
            "/transactions/race-tx/action",
            &json!({"action": "APPROVE"}).to_string(),
            &token,
        );
        let cancel = authed_request(
            "POST",
            "/transactions/race-tx/action",
            &json!({"action": "CANCEL"}).to_string(),
            &token,
        );
        let (approve_result, cancel_result) = tokio::join!(
            handle_portal(&state, &approve),
            handle_portal(&state, &cancel)
        );
        let successes = [&approve_result, &cancel_result]
            .iter()
            .filter(|result| matches!(result, Ok(response) if response.status == 200))
            .count();
        assert_eq!(
            successes, 1,
            "exactly one transition may win: {approve_result:?} {cancel_result:?}"
        );
        let loser = if approve_result.is_ok() {
            cancel_result.as_ref().expect_err("cancel must lose")
        } else {
            approve_result.as_ref().expect_err("approve must lose")
        };
        assert_eq!(
            loser.status, 409,
            "loser observes state conflict: {loser:?}"
        );
        let final_tx = crate::db::find_transaction_any_in_plane(&state.db, "race-tx", "SANDBOX")
            .expect("lookup")
            .expect("transaction");
        let hold_state = state
            .db
            .query_one_json(
                "SELECT state FROM fake_account_holds WHERE transaction_id = 'race-tx'",
                vec![],
            )
            .expect("hold query")
            .expect("hold")["state"]
            .as_str()
            .expect("state")
            .to_owned();
        let clearing = state
            .db
            .count(
                "SELECT COUNT(*) FROM fake_clearing_entries WHERE transaction_id = 'race-tx' AND entry_type = 'CAPTURE'",
                vec![],
            )
            .expect("clearing count");
        match final_tx.status.as_str() {
            "PAID" => {
                assert_eq!(hold_state, "CAPTURED");
                assert_eq!(clearing, 1);
            }
            "CANCELLED" => {
                assert_eq!(hold_state, "RELEASED");
                assert_eq!(clearing, 0);
            }
            other => panic!("unexpected final transaction status {other}"),
        }
    }

    #[tokio::test]
    async fn hosted_action_validation_precedes_single_use_token_consumption() {
        let state = AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        seed_transaction(
            &state,
            "hosted-tx",
            "HOSTED-REF-1",
            "tlync",
            "tlync",
            None,
            "LYD",
            "REDIRECT",
            "AWAITING_ACTION",
            "10.0000",
            "0.1000",
            None,
        );
        seed_hold(&state, "hosted-tx", "10.0000", "LYD");
        let session = handle_portal(&state, &request("GET", "/hosted/session/hosted-tx", ""))
            .await
            .expect("hosted session");
        let token = response_json(&session)["action_token"]
            .as_str()
            .expect("action token")
            .to_owned();
        let action_req = |action: &str| {
            with_header(
                request(
                    "POST",
                    "/hosted/session/hosted-tx/action",
                    &json!({"action": action}).to_string(),
                ),
                "x-hosted-action-token",
                &token,
            )
        };
        let invalid = handle_portal(&state, &action_req("UNKNOWN_ACTION"))
            .await
            .expect_err("unknown action");
        assert_eq!(invalid.status, 400);
        // Token was not consumed by the rejected action; a valid action still works once.
        let approved = handle_portal(&state, &action_req("APPROVE"))
            .await
            .expect("approve with still-valid token");
        assert_eq!(approved.status, 200);
        assert_eq!(response_json(&approved)["transaction"]["status"], "PAID");
        let reused = handle_portal(&state, &action_req("CANCEL"))
            .await
            .expect_err("token single use");
        assert_eq!(reused.status, 401);
        assert_eq!(reused.code, "HOSTED_ACTION_TOKEN_REQUIRED");

        // A lifecycle-invalid action with a fresh token returns 409 without consuming it.
        seed_transaction(
            &state,
            "hosted-paid",
            "HOSTED-REF-2",
            "tlync",
            "tlync",
            None,
            "LYD",
            "REDIRECT",
            "PAID",
            "12.0000",
            "0.1200",
            Some("12.0000"),
        );
        let session2 = response_json(
            &handle_portal(&state, &request("GET", "/hosted/session/hosted-paid", ""))
                .await
                .expect("session"),
        );
        let token2 = session2["action_token"]
            .as_str()
            .expect("token2")
            .to_owned();
        let invalid_state = handle_portal(
            &state,
            &with_header(
                request(
                    "POST",
                    "/hosted/session/hosted-paid/action",
                    &json!({"action": "CANCEL"}).to_string(),
                ),
                "x-hosted-action-token",
                &token2,
            ),
        )
        .await
        .expect_err("invalid state");
        assert_eq!(invalid_state.status, 409);
        assert_eq!(invalid_state.code, "INVALID_STATE");
    }

    #[tokio::test]
    async fn credentials_accept_hmac_and_project_expired_status() {
        let state = AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        let token = tester_token(&state);
        let issued = handle_portal(
            &state,
            &authed_request(
                "POST",
                "/credentials",
                &json!({"provider": "edfali", "scheme": "HMAC", "label": "hmac key", "expiresInSeconds": 60}).to_string(),
                &token,
            ),
        )
        .await
        .expect("issue hmac credential");
        assert_eq!(issued.status, 201);
        let credential_id = response_json(&issued)["credential"]["id"]
            .as_str()
            .expect("credential id")
            .to_owned();
        assert_eq!(
            response_json(&issued)["credential"]["scheme"],
            "REQUEST_SIGNATURE"
        );
        state
            .db
            .execute(
                "UPDATE fake_provider_credentials SET expires_at = '2000-01-01T00:00:00.000Z' WHERE id = ?",
                vec![crate::db::text(credential_id.clone())],
            )
            .expect("expire credential");
        let expired = handle_portal(
            &state,
            &with_query(
                authed_request("GET", "/credentials", "", &token),
                &[("status", "EXPIRED")],
            ),
        )
        .await
        .expect("list expired");
        let credentials = response_json(&expired)["credentials"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(credentials.len(), 1);
        assert_eq!(credentials[0]["id"], credential_id);
        assert_eq!(credentials[0]["status"], "EXPIRED");
        let active = handle_portal(
            &state,
            &with_query(
                authed_request("GET", "/credentials", "", &token),
                &[("status", "ACTIVE")],
            ),
        )
        .await
        .expect("list active");
        assert!(response_json(&active)["credentials"]
            .as_array()
            .is_some_and(Vec::is_empty));
    }

    #[tokio::test]
    async fn clearing_settle_is_currency_scoped_and_accumulates_settled_totals() {
        let state = AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        let token = tester_token(&state);
        let now = now_iso();
        state
            .db
            .execute(
                "UPDATE fake_merchant_clearing_pools
                    SET pending_settlement_lyd = '120.0000', settled_lyd = '80.0000', updated_at = ?
                  WHERE gateway_code = 'cbl_lypay' AND rail_code = 'ly_pay' AND execution_plane = 'SANDBOX' AND currency = 'LYD'",
                params![now.clone()],
            )
            .expect("seed LYD pool");
        state
            .db
            .execute(
                "INSERT INTO fake_merchant_clearing_pools (id, gateway_code, rail_code, execution_plane, currency, pending_settlement_lyd, settled_lyd, accumulated_gateway_fee_lyd, tx_count, updated_at)
                 VALUES (?,?,?,?,?,?,?,?,?,?)",
                params!["pool-usd", "cbl_lypay", "ly_pay", "SANDBOX", "USD", "40.0000", "10.0000", "0.0000", 1, now.clone()],
            )
            .expect("insert USD pool");
        for (id, currency, amount, fee) in [
            ("entry-lyd", "LYD", "120.0000", "1.2000"),
            ("entry-usd", "USD", "40.0000", "0.4000"),
        ] {
            state
                .db
                .execute(
                    "INSERT INTO fake_clearing_entries (id, transaction_id, gateway_code, rail_code, execution_plane, currency, status, entry_type, amount_lyd, gateway_fee_lyd, created_at)
                     VALUES (?,?,?,?,?,?,?,?,?,?,?)",
                    params![id, format!("tx-{id}"), "cbl_lypay", "ly_pay", "SANDBOX", currency, "PAID", "CAPTURE", amount, fee, now.clone()],
                )
                .expect("insert entry");
        }
        let settle = handle_portal(
            &state,
            &authed_request(
                "POST",
                "/clearing/settle",
                &json!({"gatewayCode": "cbl_lypay", "railCode": "ly_pay", "currency": "LYD"})
                    .to_string(),
                &token,
            ),
        )
        .await
        .expect("settle LYD");
        assert_eq!(response_json(&settle)["settled"], 1);
        let pools = list_clearing_pools_in_plane(&state.db, "SANDBOX").expect("pools");
        let lyd = pools
            .iter()
            .find(|row| row["currency"] == "LYD")
            .expect("lyd pool");
        assert_eq!(lyd["pending_settlement_lyd"], "0.0000");
        assert_eq!(lyd["settled_lyd"], "200.0000");
        let usd = pools
            .iter()
            .find(|row| row["currency"] == "USD")
            .expect("usd pool");
        assert_eq!(usd["pending_settlement_lyd"], "40.0000");
        assert_eq!(usd["settled_lyd"], "10.0000");
        let unsettled_usd = state
            .db
            .count(
                "SELECT COUNT(*) FROM fake_clearing_entries WHERE id = 'entry-usd' AND settled_at IS NULL",
                vec![],
            )
            .expect("count");
        assert_eq!(unsettled_usd, 1);

        let mixed = handle_portal(
            &state,
            &authed_request(
                "POST",
                "/clearing/generate-statement",
                &json!({"gatewayCode": "cbl_lypay", "includeSettled": true}).to_string(),
                &token,
            ),
        )
        .await
        .expect_err("mixed currencies require an explicit currency filter");
        assert_eq!(mixed.status, 400);
        assert_eq!(mixed.code, "CURRENCY_FILTER_REQUIRED");
        let statement = handle_portal(
            &state,
            &authed_request(
                "POST",
                "/clearing/generate-statement",
                &json!({"gatewayCode": "cbl_lypay", "currency": "USD", "includeSettled": true})
                    .to_string(),
                &token,
            ),
        )
        .await
        .expect("clearing statement");
        let statement_body = response_json(&statement);
        assert_eq!(statement_body["rows"].as_array().map(Vec::len), Some(1));
        assert_eq!(statement_body["rows"][0]["currency"], "USD");
        assert_eq!(statement_body["totals"]["grossLyd"], "40.0000");
        assert_eq!(statement_body["byCurrency"]["LYD"]["grossLyd"], "120.0000");
        assert_eq!(statement_body["byCurrency"]["USD"]["grossLyd"], "40.0000");
        assert_eq!(
            state
                .db
                .count(
                    "SELECT COUNT(*) FROM fake_portal_audit WHERE action = 'CLEARING_SETTLED'",
                    vec![]
                )
                .expect("audit"),
            1
        );
    }

    #[tokio::test]
    async fn account_patch_records_an_audit_row_with_reason() {
        let state = AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        let token = tester_token(&state);
        let accounts = response_json(
            &handle_portal(
                &state,
                &with_query(
                    authed_request("GET", "/accounts", "", &token),
                    &[("page", "1"), ("pageSize", "1")],
                ),
            )
            .await
            .expect("accounts"),
        );
        let account_id = accounts["accounts"][0]["id"]
            .as_str()
            .expect("account id")
            .to_owned();
        let patched = handle_portal(
            &state,
            &authed_request(
                "PATCH",
                &format!("/accounts/{account_id}"),
                &json!({"dailyLimitLyd": "12345.0000", "reason": "QA audit note"}).to_string(),
                &token,
            ),
        )
        .await
        .expect("patch account");
        assert_eq!(patched.status, 200);
        let row = state
            .db
            .query_one_json(
                "SELECT * FROM fake_portal_audit WHERE action = 'ACCOUNT_UPDATED' AND target = ?",
                vec![crate::db::text(account_id)],
            )
            .expect("audit query")
            .expect("audit row");
        assert_eq!(row["actor"], "tester_admin");
        let payload = row["payload_json"].as_str().unwrap_or_default();
        assert!(payload.contains("QA audit note"));
        assert!(payload.contains("12345.0000"));
    }

    fn scoped_session_token(state: &AppState, scope: Option<&str>, jti: &str) -> String {
        let now = AppState::now_ms();
        let fingerprint = legacy_test_fingerprint(state);
        state
            .db
            .execute(
                "INSERT INTO fake_portal_sessions (jti, username, role, execution_plane_scope, merchant_scope, csrf_token, legacy_admin, created_at, last_seen_at, expires_at, revoked_at, user_fingerprint) VALUES (?,?,?,?,?,?,?,?,?,?,NULL,?)",
                params![
                    jti.to_owned(),
                    "tester_admin",
                    TESTER_ROLE,
                    scope.map(str::to_owned),
                    Option::<String>::None,
                    "test-csrf-token",
                    1_i64,
                    now,
                    now,
                    now + 3_600_000_i64,
                    fingerprint,
                ],
            )
            .expect("insert scoped session");
        sign_jwt(
            &[
                ("sub", json!("tester_admin")),
                ("role", json!(TESTER_ROLE)),
                ("jti", json!(jti)),
                ("legacyAdmin", json!(true)),
            ],
            &state.config.jwt_secret,
            3600,
        )
    }

    #[tokio::test]
    async fn merchant_scoped_tester_cannot_open_global_streams_or_other_merchants() {
        let mut config = crate::config::Config::test_config(":memory:");
        config.portal_users = Some(
            json!([{
                "username": "merchant_tester",
                "password": "Strong-Merchant-Pass-2026!",
                "role": ADMIN_ROLE,
                "executionPlane": "SANDBOX",
                "merchantScope": "merchant-a"
            }])
            .to_string(),
        );
        let state = AppState::new(config).expect("state");
        let login = handle_portal(
            &state,
            &request(
                "POST",
                "/auth/login",
                &login_body("merchant_tester", "Strong-Merchant-Pass-2026!"),
            ),
        )
        .await
        .expect("login");
        assert_eq!(login.status, 200);
        let token = response_json(&login)["token"]
            .as_str()
            .expect("token")
            .to_owned();

        let stream = handle_portal(
            &state,
            &authed_request("GET", "/transactions/stream", "", &token),
        )
        .await
        .expect_err("merchant-scoped direct stream refused");
        assert_eq!(stream.status, 403);
        assert_eq!(stream.code, "MERCHANT_SCOPE_FORBIDDEN");
        let ticket = handle_portal(
            &state,
            &authed_request("POST", "/transactions/stream-ticket", "{}", &token),
        )
        .await
        .expect_err("merchant-scoped ticket refused");
        assert_eq!(ticket.status, 403);
        assert_eq!(ticket.code, "MERCHANT_SCOPE_FORBIDDEN");
        let other = handle_portal(
            &state,
            &with_query(
                authed_request("GET", "/transactions", "", &token),
                &[("merchantId", "merchant-b")],
            ),
        )
        .await
        .expect_err("other merchant refused");
        assert_eq!(other.status, 403);
        assert_eq!(other.code, "MERCHANT_SCOPE_FORBIDDEN");
    }

    #[tokio::test]
    async fn plane_scoped_admin_cannot_revoke_other_plane_or_global_sessions() {
        let state = AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        let sandbox_token = scoped_session_token(&state, Some("SANDBOX"), "sbx-admin");
        let _live_token = scoped_session_token(&state, Some("LIVE"), "live-admin");
        let _global_token = scoped_session_token(&state, None, "global-admin");
        let response = handle_portal(
            &state,
            &authed_request("POST", "/sessions/revoke", "{}", &sandbox_token),
        )
        .await
        .expect("revoke sandbox");
        assert_eq!(response.status, 200);
        let revoked = response_json(&response)["revoked"].as_i64().unwrap_or(-1);
        assert_eq!(revoked, 1, "only the sandbox-scoped session is revoked");
        let live_revoked = state
            .db
            .query_one_json(
                "SELECT revoked_at FROM fake_portal_sessions WHERE jti = ?",
                params!["live-admin"],
            )
            .expect("live query")
            .expect("live row");
        assert!(live_revoked["revoked_at"].is_null());
        let global_revoked = state
            .db
            .query_one_json(
                "SELECT revoked_at FROM fake_portal_sessions WHERE jti = ?",
                params!["global-admin"],
            )
            .expect("global query")
            .expect("global row");
        assert!(global_revoked["revoked_at"].is_null());
    }

    #[tokio::test]
    async fn login_prune_honors_configured_rate_windows_longer_than_fifteen_minutes() {
        let mut config = crate::config::Config::test_config(":memory:");
        config.portal_rate_window_ms = 60 * 60 * 1000;
        let state = AppState::new(config).expect("state");
        let now = 10_000_000_i64;
        // 20 minutes old: inside the configured 60-minute window, must be retained.
        let keep = now - 20 * 60 * 1000;
        // 90 minutes old: outside the configured window, must be pruned.
        let drop_at = now - 90 * 60 * 1000;
        for (id, at) in [("attempt-keep", keep), ("attempt-drop", drop_at)] {
            state
                .db
                .execute(
                    "INSERT INTO fake_portal_login_attempts (id, bucket, attempted_at) VALUES (?,?,?)",
                    params![id, "acct:alice", at],
                )
                .expect("insert attempt");
        }
        let (_, attempts, _, _) = prune_portal_state(&state, now).expect("prune");
        assert_eq!(attempts, 1);
        let remaining = state
            .db
            .count(
                "SELECT COUNT(*) FROM fake_portal_login_attempts WHERE bucket = 'acct:alice'",
                vec![],
            )
            .expect("count");
        assert_eq!(remaining, 1);
        let kept = state
            .db
            .query_one_json(
                "SELECT id FROM fake_portal_login_attempts WHERE bucket = 'acct:alice'",
                vec![],
            )
            .expect("row query")
            .expect("row");
        assert_eq!(kept["id"], "attempt-keep");
    }

    #[test]
    fn provider_documents_include_generic_operations_and_all_webhook_events() {
        let descriptor = resolve_rail("edfali").expect("descriptor");
        let openapi = provider_openapi_document(descriptor);
        assert_eq!(openapi["openapi"], "3.1.0");
        let paths = openapi["paths"].as_object().expect("paths");
        for generic in [
            "/providers/edfali/v1/void",
            "/providers/edfali/v1/cancel",
            "/providers/edfali/v1/capture",
            "/providers/edfali/v1/refund",
            "/providers/edfali/v1/reversal",
            "/providers/edfali/v1/credential/check",
            "/providers/edfali/v1/pre-initiate",
        ] {
            assert!(paths.contains_key(generic), "missing generic {generic}");
        }
        let manifest_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../provider-contracts/edfali/v1/manifest.json");
        let manifest: Value =
            serde_json::from_str(&std::fs::read_to_string(&manifest_path).expect("manifest"))
                .expect("manifest json");
        let normalize_path = |path: &str| {
            path.split('/')
                .map(|segment| {
                    if segment.starts_with('{') && segment.ends_with('}') {
                        "{}"
                    } else {
                        segment
                    }
                })
                .collect::<Vec<_>>()
                .join("/")
        };
        for endpoint in manifest["endpoints"]
            .as_array()
            .expect("manifest endpoints")
        {
            let path = endpoint["path"].as_str().expect("path");
            let expected = format!("/providers/edfali/v1{path}");
            assert!(
                paths
                    .keys()
                    .any(|candidate| normalize_path(candidate) == normalize_path(&expected)),
                "missing manifest path {expected}"
            );
        }
        for endpoint in crate::rails::provider_endpoint_summary("edfali") {
            let path = format!(
                "/providers/edfali/v1{}",
                openapi_path(endpoint["path"].as_str().unwrap_or("/"))
            );
            assert!(paths.contains_key(&path), "missing runtime path {path}");
        }
        let asyncapi = provider_asyncapi_document(descriptor);
        assert_eq!(asyncapi["asyncapi"], "3.0.0");
        assert_eq!(asyncapi["info"]["x-signing"]["algorithm"], "HMAC_SHA256");
        let channels = asyncapi["channels"].as_object().expect("channels");
        let manifest_events = manifest["webhooks"]["events"].as_array().expect("events");
        assert_eq!(manifest_events.len(), 6);
        for event in manifest_events {
            let name = event["name"].as_str().expect("event name");
            let channel = channels.get(name).expect("manifest event channel");
            assert_eq!(channel["address"], name);
        }
        assert_eq!(
            asyncapi["operations"].as_object().map(serde_json::Map::len),
            Some(6)
        );
        assert_eq!(channels.len(), 6);
        let docs = provider_markdown_docs(descriptor);
        assert!(docs.contains("/credential/check"));
        assert!(docs.contains("generic lifecycle operation"));
        for event in manifest_events {
            assert!(docs.contains(event["name"].as_str().expect("event name")));
        }
    }

    fn login_body(username: &str, password: &str) -> String {
        json!({"username": username, "password": password}).to_string()
    }

    fn session_cookie_value(response: &AppResponse) -> String {
        response
            .headers
            .iter()
            .find(|(name, _)| name == "set-cookie")
            .and_then(|(_, value)| {
                value
                    .split(';')
                    .next()
                    .and_then(|pair| pair.strip_prefix(&format!("{PORTAL_SESSION_COOKIE}=")))
                    .map(str::to_owned)
            })
            .expect("session cookie")
    }

    #[tokio::test]
    async fn login_persists_revocable_session_and_logout_revokes_it() {
        let state = AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        let response = handle_portal(
            &state,
            &request(
                "POST",
                "/auth/login",
                &login_body("tester_admin", "Strong-Tester-Pass-2026!"),
            ),
        )
        .await
        .expect("login");
        assert_eq!(response.status, 200);
        let body = response_json(&response);
        let token = body["token"].as_str().expect("token").to_owned();
        let csrf = body["csrfToken"].as_str().expect("csrf").to_owned();
        assert!(!csrf.is_empty());
        assert_eq!(body["csrf_token"], body["csrfToken"]);
        assert_eq!(body["user"]["role"], TESTER_ROLE);
        let cookie_header = response
            .headers
            .iter()
            .find(|(name, _)| name == "set-cookie")
            .map(|(_, value)| value.clone())
            .expect("set-cookie");
        assert!(cookie_header.starts_with(&format!("{PORTAL_SESSION_COOKIE}={token};")));
        assert!(cookie_header.contains("HttpOnly"));
        assert!(cookie_header.contains("SameSite=Lax"));
        assert!(!cookie_header.contains("Secure"));
        let row = state
            .db
            .query_one_json("SELECT * FROM fake_portal_sessions", vec![])
            .expect("query")
            .expect("session row");
        assert_eq!(row["username"], "tester_admin");
        assert_eq!(row["role"], TESTER_ROLE);
        assert_eq!(row["csrf_token"], csrf.as_str());
        assert_eq!(row["legacy_admin"], 1);
        assert!(row["revoked_at"].is_null());
        let jti = row["jti"].as_str().expect("jti").to_owned();
        let me = handle_portal(&state, &authed_request("GET", "/auth/me", "", &token))
            .await
            .expect("me");
        let me_body = response_json(&me);
        assert_eq!(me_body["user"]["role"], TESTER_ROLE);
        assert_eq!(me_body["csrfToken"], csrf.as_str());
        let logout = handle_portal(
            &state,
            &authed_request("POST", "/auth/logout", "{}", &token),
        )
        .await
        .expect("logout");
        assert_eq!(logout.status, 200);
        assert_eq!(response_json(&logout)["loggedOut"], true);
        assert!(logout.headers.iter().any(|(name, value)| {
            name == "set-cookie" && value.contains("Max-Age=0") && value.contains("HttpOnly")
        }));
        let revoked = state
            .db
            .query_one_json(
                "SELECT revoked_at FROM fake_portal_sessions WHERE jti = ?",
                params![jti],
            )
            .expect("query")
            .expect("session row");
        assert!(!revoked["revoked_at"].is_null());
        let error = handle_portal(&state, &authed_request("GET", "/auth/me", "", &token))
            .await
            .expect_err("revoked token rejected");
        assert_eq!(error.status, 401);
        assert_eq!(error.code, "UNAUTHENTICATED");
        let audit = state
            .db
            .count(
                "SELECT COUNT(*) FROM fake_portal_audit WHERE action = 'SESSION_REVOKED'",
                vec![],
            )
            .expect("audit count");
        assert_eq!(audit, 1);
    }

    #[tokio::test]
    async fn session_verification_rejects_missing_expired_and_mismatched_sessions() {
        let state = AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        // A validly signed JWT with no persisted session row is refused (fail closed).
        let orphan = sign_jwt(
            &[
                ("sub", json!("tester_admin")),
                ("role", json!(TESTER_ROLE)),
                ("jti", json!(uuid_v7())),
            ],
            &state.config.jwt_secret,
            3600,
        );
        let error = handle_portal(&state, &authed_request("GET", "/auth/me", "", &orphan))
            .await
            .expect_err("missing session");
        assert_eq!(error.status, 401);
        assert_eq!(error.code, "UNAUTHENTICATED");
        // Expired session row is refused even when the JWT itself is unexpired.
        let token = tester_token(&state);
        assert_eq!(
            handle_portal(&state, &authed_request("GET", "/auth/me", "", &token))
                .await
                .expect("active session")
                .status,
            200
        );
        state
            .db
            .execute(
                "UPDATE fake_portal_sessions SET expires_at = ?",
                params![AppState::now_ms() - 1],
            )
            .expect("expire session");
        let error = handle_portal(&state, &authed_request("GET", "/auth/me", "", &token))
            .await
            .expect_err("expired session");
        assert_eq!(error.status, 401);
        // A token whose subject/role differs from the stored session row is refused.
        state
            .db
            .execute(
                "UPDATE fake_portal_sessions SET expires_at = ?",
                params![AppState::now_ms() + 60_000],
            )
            .expect("restore session expiry");
        state
            .db
            .execute(
                "UPDATE fake_portal_sessions SET role = ?",
                params![ADMIN_ROLE],
            )
            .expect("mismatch role");
        let error = handle_portal(&state, &authed_request("GET", "/auth/me", "", &token))
            .await
            .expect_err("role mismatch");
        assert_eq!(error.status, 401);
    }

    #[tokio::test]
    async fn cookie_sessions_require_csrf_on_mutations_while_bearer_still_works() {
        let state = AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        let login = handle_portal(
            &state,
            &request(
                "POST",
                "/auth/login",
                &login_body("tester_admin", "Strong-Tester-Pass-2026!"),
            ),
        )
        .await
        .expect("login");
        let login_body = response_json(&login);
        let token = login_body["token"].as_str().expect("token").to_owned();
        let csrf = login_body["csrfToken"].as_str().expect("csrf").to_owned();
        let cookie_header = format!("{PORTAL_SESSION_COOKIE}={}", session_cookie_value(&login));
        let cookie_get = with_header(request("GET", "/auth/me", ""), "cookie", &cookie_header);
        assert_eq!(
            handle_portal(&state, &cookie_get)
                .await
                .expect("cookie auth")
                .status,
            200
        );
        let cookie_post = with_header(
            request("POST", "/scenarios/reset", "{}"),
            "cookie",
            &cookie_header,
        );
        let missing = handle_portal(&state, &cookie_post)
            .await
            .expect_err("csrf required");
        assert_eq!(missing.status, 403);
        assert_eq!(missing.code, "CSRF_TOKEN_INVALID");
        let wrong = with_header(cookie_post.clone(), CSRF_HEADER, "wrong-csrf");
        let wrong = handle_portal(&state, &wrong)
            .await
            .expect_err("csrf mismatch");
        assert_eq!(wrong.status, 403);
        assert_eq!(wrong.code, "CSRF_TOKEN_INVALID");
        let permitted = with_header(cookie_post, CSRF_HEADER, &csrf);
        let response = handle_portal(&state, &permitted)
            .await
            .expect("cookie csrf accepted");
        assert_eq!(response.status, 200);
        // Bearer-authenticated mutations do not need CSRF.
        let bearer = handle_portal(
            &state,
            &authed_request("POST", "/scenarios/reset", "{}", &token),
        )
        .await
        .expect("bearer mutation");
        assert_eq!(bearer.status, 200);
        // Cookie logout requires CSRF and clears the cookie.
        let logout_cookie = with_header(
            with_header(
                request("POST", "/auth/logout", "{}"),
                "cookie",
                &cookie_header,
            ),
            CSRF_HEADER,
            &csrf,
        );
        let logout = handle_portal(&state, &logout_cookie)
            .await
            .expect("cookie logout");
        assert_eq!(logout.status, 200);
        assert!(logout
            .headers
            .iter()
            .any(|(name, value)| name == "set-cookie" && value.contains("Max-Age=0")));
        let rejected = handle_portal(&state, &cookie_get)
            .await
            .expect_err("revoked cookie rejected");
        assert_eq!(rejected.status, 401);
    }

    #[tokio::test]
    async fn configured_portal_users_enforce_roles_password_hash_and_scopes() {
        let admin_hash = sha256_hex(b"Admin-Tester-Pass-2026!");
        let global_hash = sha256_hex(b"Global-Admin-Pass-2026!");
        let users = json!([
            {
                "username": "portal_admin",
                "passwordHash": format!("sha256:{admin_hash}"),
                "role": ADMIN_ROLE,
                "executionPlane": "SANDBOX",
                "merchantScope": "11111111-1111-4111-8111-111111111111"
            },
            {
                "username": "global_admin",
                "passwordHash": format!("sha256:{global_hash}"),
                "role": ADMIN_ROLE,
                "executionPlane": "SANDBOX"
            },
            {
                "username": "readonly_tester",
                "password": "Readonly-Tester-Pass-2026!",
                "role": TESTER_ROLE
            }
        ]);
        let config = crate::config::Config {
            portal_users: Some(users.to_string()),
            ..crate::config::Config::test_config(":memory:")
        };
        let state = AppState::new(config).expect("state");
        let admin_login = handle_portal(
            &state,
            &request(
                "POST",
                "/auth/login",
                &login_body("portal_admin", "Admin-Tester-Pass-2026!"),
            ),
        )
        .await
        .expect("admin login");
        let admin_body = response_json(&admin_login);
        assert_eq!(admin_body["user"]["role"], ADMIN_ROLE);
        let admin_token = admin_body["token"]
            .as_str()
            .expect("admin token")
            .to_owned();
        let admin_me = response_json(
            &handle_portal(&state, &authed_request("GET", "/auth/me", "", &admin_token))
                .await
                .expect("admin me"),
        );
        assert_eq!(admin_me["user"]["role"], ADMIN_ROLE);
        assert_eq!(admin_me["user"]["executionPlane"], "SANDBOX");
        assert_eq!(
            admin_me["user"]["merchantScope"],
            "11111111-1111-4111-8111-111111111111"
        );
        // A merchant-scoped admin cannot mutate global scenario/clearing/statement resources.
        let scoped_global = handle_portal(
            &state,
            &authed_request("POST", "/scenarios/reset", "{}", &admin_token),
        )
        .await
        .expect_err("scoped admin global mutation denied");
        assert_eq!(scoped_global.status, 403);
        assert_eq!(scoped_global.code, "MERCHANT_SCOPE_FORBIDDEN");
        // Global admin (no merchantScope) retains global mutation and cross-merchant access.
        let global_login = handle_portal(
            &state,
            &request(
                "POST",
                "/auth/login",
                &login_body("global_admin", "Global-Admin-Pass-2026!"),
            ),
        )
        .await
        .expect("global admin login");
        let global_token = response_json(&global_login)["token"]
            .as_str()
            .expect("global token")
            .to_owned();
        let global_mutation = handle_portal(
            &state,
            &authed_request("POST", "/scenarios/reset", "{}", &global_token),
        )
        .await
        .expect("global admin mutation");
        assert_eq!(global_mutation.status, 200);

        // Merchant-scoped admin cannot read another merchant's transactions/accounts/credentials
        // nor use global statements with a mismatched merchantId.
        seed_transaction(
            &state,
            "scope-a-tx",
            "SCOPE-A-1",
            "edfali",
            "edfali",
            Some("11111111-1111-4111-8111-111111111111"),
            "LYD",
            "OTP_PULL",
            "AWAITING_ACTION",
            "10.0000",
            "0.1000",
            None,
        );
        seed_transaction(
            &state,
            "scope-b-tx",
            "SCOPE-B-1",
            "edfali",
            "edfali",
            Some("22222222-2222-4222-8222-222222222222"),
            "LYD",
            "OTP_PULL",
            "AWAITING_ACTION",
            "12.0000",
            "0.1200",
            None,
        );
        let list = handle_portal(
            &state,
            &authed_request("GET", "/transactions", "", &admin_token),
        )
        .await
        .expect("scoped list");
        assert_eq!(list.status, 200);
        let listed = response_json(&list);
        assert_eq!(listed["total"], 1);
        assert_eq!(listed["rows"][0]["our_reference"], "SCOPE-A-1");
        let detail_b = handle_portal(
            &state,
            &authed_request("GET", "/transactions/scope-b-tx", "", &admin_token),
        )
        .await
        .expect_err("cross-merchant detail hidden");
        assert_eq!(detail_b.status, 404);
        let action_b = handle_portal(
            &state,
            &authed_request(
                "POST",
                "/transactions/scope-b-tx/action",
                &json!({"action": "CANCEL"}).to_string(),
                &admin_token,
            ),
        )
        .await
        .expect_err("cross-merchant action hidden");
        assert_eq!(action_b.status, 404);
        let wrong_merchant = handle_portal(
            &state,
            &authed_request(
                "POST",
                "/statements/generate",
                &json!({
                    "gatewayCode": "edfali",
                    "merchantId": "22222222-2222-4222-8222-222222222222"
                })
                .to_string(),
                &admin_token,
            ),
        )
        .await
        .expect_err("merchant scope");
        assert_eq!(wrong_merchant.status, 403);
        assert_eq!(wrong_merchant.code, "MERCHANT_SCOPE_FORBIDDEN");

        // Legacy single-admin fallback is disabled once scoped portal users are configured.
        let legacy = handle_portal(
            &state,
            &request(
                "POST",
                "/auth/login",
                &login_body("tester_admin", "Strong-Tester-Pass-2026!"),
            ),
        )
        .await
        .expect_err("legacy login disabled with portal users");
        assert_eq!(legacy.status, 401);
        assert!(role_can_mutate(TESTER_ROLE, true));
        assert!(!role_can_mutate(TESTER_ROLE, false));
        assert!(role_can_mutate(ADMIN_ROLE, false));
    }

    #[tokio::test]
    async fn sessions_and_lockout_persist_across_sqlite_restart() {
        let path = std::env::temp_dir().join(format!(
            "fake-rails-portal-session-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or_default()
        ));
        let path_string = path.to_string_lossy().into_owned();
        let token;
        {
            let config = crate::config::Config {
                db_path: path_string.clone(),
                portal_account_lockout: 2,
                ..crate::config::Config::test_config(":memory:")
            };
            let state = AppState::new(config).expect("state");
            let login = handle_portal(
                &state,
                &request(
                    "POST",
                    "/auth/login",
                    &login_body("tester_admin", "Strong-Tester-Pass-2026!"),
                ),
            )
            .await
            .expect("login");
            token = response_json(&login)["token"]
                .as_str()
                .expect("token")
                .to_owned();
            for _ in 0..2 {
                let failed = handle_portal(
                    &state,
                    &request(
                        "POST",
                        "/auth/login",
                        &login_body("locked_user", "wrong-password"),
                    ),
                )
                .await
                .expect_err("failed login");
                assert_eq!(failed.status, 401);
            }
            let locked = handle_portal(
                &state,
                &request(
                    "POST",
                    "/auth/login",
                    &login_body("locked_user", "wrong-again"),
                ),
            )
            .await
            .expect_err("locked");
            assert_eq!(locked.status, 429);
            assert!(
                state
                    .db
                    .count("SELECT COUNT(*) FROM fake_portal_login_attempts", vec![])
                    .expect("attempt rows")
                    >= 2
            );
        }
        {
            let config = crate::config::Config {
                db_path: path_string.clone(),
                portal_account_lockout: 2,
                ..crate::config::Config::test_config(":memory:")
            };
            let state = AppState::new(config).expect("reopen state");
            let me = handle_portal(&state, &authed_request("GET", "/auth/me", "", &token))
                .await
                .expect("session survives restart");
            assert_eq!(me.status, 200);
            let still_locked = handle_portal(
                &state,
                &request(
                    "POST",
                    "/auth/login",
                    &login_body("locked_user", "wrong-again"),
                ),
            )
            .await
            .expect_err("durable lockout");
            assert_eq!(still_locked.status, 429);
            let logout = handle_portal(
                &state,
                &authed_request("POST", "/auth/logout", "{}", &token),
            )
            .await
            .expect("logout");
            assert_eq!(logout.status, 200);
        }
        {
            let config = crate::config::Config {
                db_path: path_string.clone(),
                portal_account_lockout: 2,
                ..crate::config::Config::test_config(":memory:")
            };
            let state = AppState::new(config).expect("reopen revoked state");
            let rejected = handle_portal(&state, &authed_request("GET", "/auth/me", "", &token))
                .await
                .expect_err("revocation persists");
            assert_eq!(rejected.status, 401);
        }
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{path_string}{suffix}"));
        }
    }

    #[test]
    fn session_cookie_flags_are_secure_in_production() {
        let mut state =
            AppState::new(crate::config::Config::test_config(":memory:")).expect("state");
        let mut config = crate::config::Config::test_config(":memory:");
        config.node_env = "production".to_owned();
        config.store_mode = "postgres".to_owned();
        config.database_url = Some("postgresql://localhost/fake".to_owned());
        config.require_provider_auth = true;
        config.control_token = Some("control-secret-Rk7Qm2Xv9Lp4Zn8Bc3Wd".to_owned());
        state.config = std::sync::Arc::new(config);
        let header = session_cookie_header(&state, "token.value");
        assert!(header.contains("HttpOnly"));
        assert!(header.contains("SameSite=Lax"));
        assert!(header.contains("; Secure"));
        let cleared = clear_session_cookie_header(&state);
        assert!(cleared.contains("Max-Age=0"));
        assert!(cleared.contains("; Secure"));
    }

    #[test]
    fn parse_anomalies_uses_exact_decimal_and_validates() {
        let default = parse_anomalies(None).expect("default");
        assert_eq!(default.fee_variance_percent, 0.0);
        assert_eq!(
            crate::money::micros(&default.fee_variance_amount.to_string()),
            1_500
        );
        let zero = parse_anomalies(Some(
            &json!({"feeVariancePercent": 100, "feeVarianceAmount": 0}),
        ))
        .expect("explicit zero");
        assert_eq!(zero.fee_variance_percent, 100.0);
        assert_eq!(zero.fee_variance_amount, 0.0);
        let exact = parse_anomalies(Some(
            &json!({"feeVariancePercent": "12.5", "feeVarianceAmount": "0.12345"}),
        ))
        .expect("exact decimal");
        assert_eq!(exact.fee_variance_percent, 12.5);
        assert_eq!(
            crate::money::micros(&exact.fee_variance_amount.to_string()),
            1_235
        );
        let from_number = parse_anomalies(Some(
            &json!({"feeVarianceAmount": 0.1234, "feeVariancePercent": 150}),
        ))
        .expect("number");
        assert_eq!(
            crate::money::micros(&from_number.fee_variance_amount.to_string()),
            1_234
        );
        assert_eq!(from_number.fee_variance_percent, 100.0);
        let clamped = parse_anomalies(Some(
            &json!({"feeVariancePercent": -5, "feeVarianceAmount": "-10.5"}),
        ))
        .expect("clamped");
        assert_eq!(clamped.fee_variance_percent, 0.0);
        assert_eq!(clamped.fee_variance_amount, 0.0);
        let large = parse_anomalies(Some(&json!({"feeVarianceAmount": "999999999.9999"})))
            .expect("max amount");
        assert_eq!(
            format!("{:.4}", large.fee_variance_amount),
            "999999999.9999"
        );
        for bad in [
            json!({"feeVarianceAmount": "NaN"}),
            json!({"feeVarianceAmount": "Infinity"}),
            json!({"feeVarianceAmount": "abc"}),
            json!({"feeVariancePercent": "1e100"}),
            json!({"feeVarianceAmount": "1000000000.0000"}),
            json!({"feeVarianceAmount": true}),
            json!({"feeVarianceAmount": 9_007_199_254_740_993_i64}),
            json!("not-an-object"),
        ] {
            let error = parse_anomalies(Some(&bad)).expect_err("invalid anomaly rejected");
            assert_eq!(error.status, 400);
        }
    }
}
