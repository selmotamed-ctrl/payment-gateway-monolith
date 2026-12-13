//! Merchant account writes: API tokens, credential sets, merchant users, POS terminals/screens and
//! outbound webhook endpoints (P7-T02).
//!
//! Source of truth: `core-back/api/internal/merchant.ts:3150-4312` (handler bodies, zod schemas and
//! audit rows) and `core-back/engine/webhooks/WebhookEndpointService.ts` (endpoint management).
//!
//! # Routes
//!
//! | Method | Path | TS origin |
//! | :--- | :--- | :--- |
//! | POST | `/internal/merchant/tokens` | `merchant.ts:3150` |
//! | PUT | `/internal/merchant/tokens/:id/ips` | `merchant.ts:3232` |
//! | DELETE | `/internal/merchant/tokens/:id` | `merchant.ts:3265` |
//! | POST | `/internal/merchant/credential-sets` | `merchant.ts:3315` |
//! | PUT | `/internal/merchant/credential-sets/:id` | `merchant.ts:3391` |
//! | POST | `/internal/merchant/credential-sets/:id/verify` | `merchant.ts:3476` |
//! | POST | `/internal/merchant/users` | `merchant.ts:3538` |
//! | PATCH | `/internal/merchant/users` | `merchant.ts:3666` |
//! | PATCH | `/internal/merchant/users/:id` | `merchant.ts:3676` |
//! | POST | `/internal/merchant/pos/terminals` | `merchant.ts:3730` |
//! | PATCH | `/internal/merchant/pos/terminals/:id` | `merchant.ts:3774` |
//! | POST | `/internal/merchant/pos/terminals/:id/screens` | `merchant.ts:3801` |
//! | POST | `/internal/merchant/webhooks/endpoints` | `merchant.ts:4236` |
//! | PATCH | `/internal/merchant/webhooks/endpoints/:id` | `merchant.ts:4252` |
//! | POST | `/internal/merchant/webhooks/endpoints/:id/rotate-secret` | `merchant.ts:4260` |
//! | POST | `/internal/merchant/webhooks/endpoints/:id/test` | `merchant.ts:4268` |
//! | POST | `/internal/merchant/webhooks/deliveries/:id/redeliver` | `merchant.ts:4298` |
//!
//! # Contract notes (Track P)
//!
//! - Tokens: `pg_live_`/`pg_test_` prefix of the process plane, hex SHA-256 stored, `lastFour` of
//!   the plaintext, normalised scopes against the closed catalogue, no self-escalation, the
//!   two-year expiry window, `ip_whitelist_enabled` + `access_token_ips` rows.
//! - Credential sets: entries sealed with the vault `credential-set` key (`secretVersion` 1 on
//!   create, 2 on rotation), status `UNTESTED` until the check runs, then `VERIFIED`/`FAILING`.
//!   The merchant-facing entries view never returns a secret value (`account.rs` owns the read).
//! - Users: email + phone normalisation, bcrypt cost 12, `INVITED` + inviter, the creator's
//!   `app_scope_ids` inherited, no self-modification, no privilege escalation, a scoped manager can
//!   only manage users inside its own scope.
//! - POS: terminal create/patch in the caller's application scope, a `BLOCKED` terminal is a staff
//!   decision, `INACTIVE -> ACTIVE` on the Live plane creates a `POS_TERMINAL` `PENDING_REVIEW`
//!   approval (S-SEC-12; Sandbox stays self-service), a screen gets a one-time `scr_…` code and a
//!   hashed bearer token.
//! - Webhooks: Standard Webhooks `whsec_` secret sealed under `webhook-secret`, event-type
//!   allowlist, five endpoints per application, rotation overlap, `webhook.test` delivery row,
//!   redelivery reset. The secret is returned exactly once and never read back.
//!
//! # Deviations (Track P candidates, recorded in the task reply)
//!
//! 1. The TS `invalidationBus.invalidateCredential` publish has no Rust transport in the shell;
//!    the write commits the row and the later consumer/cache tier reads it back.
//! 2. Credential verification always probes (`CredentialCheckService` `PROBE` path) through
//!    `pg-egress`, resolving the pinned gateway version, auth recipe, allowed hosts and decrypted
//!    credential values exactly like `loadConsumerConfig`. A gateway version that defines
//!    `CREDENTIAL_CHECK` flow steps would run them in TS; that flow branch is a later phase, so the
//!    probe is used and reported as `method: "PROBE"`.
//! 3. Malformed UUID path ids answer the route's typed 404 (webhook params: the zod 400) instead of
//!    the Prisma `P2023` 500 (DEV-076 pattern).
//! 4. An API token on a non-`/external/` merchant route is refused by the route policy
//!    (`403 AUTHORITY_REQUIRED`) before the handler can answer the TS `403
//!    API_TOKEN_SCOPE_VIOLATION`; the status is the same.
//! 5. The webhook destination check mirrors `validateWebhookUrl` + `resolvePinnedAddress` locally
//!    (it allows any port and `allowInsecure` relaxes the private-host rule, as TS does) and reuses
//!    `pg-egress`'s address/local-host helpers. The test and redelivery routes only queue the
//!    delivery row like TS; the signed send is `MerchantWebhookWorker` (not in this module).
//!
//! Secrets, sealed values, token plaintext and webhook signatures never enter a log line; audit
//! rows carry key names and versions only.

#![forbid(unsafe_code)]

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, NaiveDateTime, Utc};
use ntex::http::header::CONTENT_TYPE;
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use ntex::web::HttpResponse;
use pg_crypto::vault::{EnvironmentKeyResolver, Vault};
use pg_domain_auth::api_token::{generate_api_token, generate_api_token_v2, hash_access_token};
use pg_domain_auth::authorities::{
    assert_grantable_authorities, assert_grantable_role, assert_grantable_v2_token_scopes,
    assert_known_authorities, assert_known_token_scopes, assert_known_v2_token_scopes,
    normalize_token_scopes,
};
use pg_domain_auth::Principal;
use pg_egress::{
    EgressClient, EgressConfig, EgressPolicy, GatewayAuthConfig, GatewayCredentials, HostAllowlist,
    SystemResolver, TokenKey,
};
use pg_flow_engine::adapters::BoundEgress;
use pg_flow_engine::{
    EgressPort, EgressRequest, HttpMethod, RetryPolicy as FlowRetryPolicy,
    SideEffect as FlowSideEffect,
};
use serde_json::{json, Map, Value};
use sqlx::Row;
use uuid::Uuid;

use super::super::common::{database_error, json_ok, json_response};
use super::super::write_support::{create_approval_on, write_audit_on, AuditActor};
use super::super::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use super::{
    application_scope, assert_application_in_scope, assert_merchant_authority, path_segment,
    require_merchant_session,
};
use crate::http::{error_response, is_json_content_type, is_urlencoded_content_type};
use crate::routes::merchant::tenant::begin_merchant_tx;
use crate::state::AppState;
use pg_http::limits::{json_limit_for, MAX_JSON_BODY_BYTES_DEFAULT, URLENCODED_LIMIT};
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy, ScopeRule};

const ORIGIN_TOKENS_CREATE: &str = "core-back/api/internal/merchant.ts:3150";
const ORIGIN_TOKENS_IPS: &str = "core-back/api/internal/merchant.ts:3232";
const ORIGIN_TOKENS_DELETE: &str = "core-back/api/internal/merchant.ts:3265";
const ORIGIN_CREDENTIAL_CREATE: &str = "core-back/api/internal/merchant.ts:3315";
const ORIGIN_CREDENTIAL_UPDATE: &str = "core-back/api/internal/merchant.ts:3391";
const ORIGIN_CREDENTIAL_VERIFY: &str = "core-back/api/internal/merchant.ts:3476";
const ORIGIN_USERS_CREATE: &str = "core-back/api/internal/merchant.ts:3538";
const ORIGIN_USERS_PATCH: &str = "core-back/api/internal/merchant.ts:3666";
const ORIGIN_USERS_PATCH_ID: &str = "core-back/api/internal/merchant.ts:3676";
const ORIGIN_POS_CREATE: &str = "core-back/api/internal/merchant.ts:3730";
const ORIGIN_POS_PATCH: &str = "core-back/api/internal/merchant.ts:3774";
const ORIGIN_POS_SCREENS: &str = "core-back/api/internal/merchant.ts:3801";
const ORIGIN_WEBHOOK_CREATE: &str = "core-back/api/internal/merchant.ts:4236";
const ORIGIN_WEBHOOK_UPDATE: &str = "core-back/api/internal/merchant.ts:4252";
const ORIGIN_WEBHOOK_ROTATE: &str = "core-back/api/internal/merchant.ts:4260";
const ORIGIN_WEBHOOK_TEST: &str = "core-back/api/internal/merchant.ts:4268";
const ORIGIN_WEBHOOK_REDELIVER: &str = "core-back/api/internal/merchant.ts:4298";

/// Vault key id of sealed credential-set entries (`chapter 2 §6`).
pub const CREDENTIAL_SET_KEY_ID: &str = "credential-set";
/// Vault key id of a webhook signing secret.
pub const WEBHOOK_SECRET_KEY_ID: &str = "webhook-secret";
/// Endpoints one application may register (`WebhookEndpointService.ts:150`).
pub const WEBHOOK_ENDPOINTS_PER_APPLICATION: i64 = 5;
/// Default rotation overlap (`MERCHANT_WEBHOOK_ROTATION_OVERLAP_HOURS`, 24 h).
pub const WEBHOOK_ROTATION_OVERLAP_HOURS_DEFAULT: i64 = 24;
/// The non-subscribable test event (`engine/webhooks/events.ts:22`).
pub const WEBHOOK_TEST_EVENT: &str = "webhook.test";
/// The nine events a merchant may subscribe to (`WEBHOOK_EVENT_TYPES`).
pub const WEBHOOK_EVENT_TYPES: [&str; 9] = [
    "payment.succeeded",
    "payment.failed",
    "payment.expired",
    "payment.refunded",
    "dispute.opened",
    "dispute.closed",
    "cashout.paid",
    "cashout.failed",
    "link.expired",
];
/// The merchant scoped application message (`merchant.ts:766`).
const APP_SCOPE_MESSAGE: &str =
    "The principal is restricted to specific applications and this one is not among them";
/// The id path schema regex (`idSchema`, `merchant.ts:597`).
const ID_PATTERN: &str = "^[A-Za-z0-9_-]+$";

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    let tokens = super::policy_authorities(&["token:manage"]);
    let credentials = super::policy_authorities(&["credential:manage"]);
    let users = super::policy_authorities(&["user:manage"]);
    let pos_manage = super::policy_authorities(&["pos:manage"]);
    let webhook_write = super::policy_authorities(&["application:manage"]);
    vec![
        write_route(
            "POST",
            "/internal/merchant/tokens",
            ORIGIN_TOKENS_CREATE,
            &tokens,
            create_token,
        ),
        write_route(
            "PUT",
            "/internal/merchant/tokens/:id/ips",
            ORIGIN_TOKENS_IPS,
            &tokens,
            update_token_ips,
        ),
        write_route(
            "DELETE",
            "/internal/merchant/tokens/:id",
            ORIGIN_TOKENS_DELETE,
            &tokens,
            revoke_token,
        ),
        write_route(
            "POST",
            "/internal/merchant/credential-sets",
            ORIGIN_CREDENTIAL_CREATE,
            &credentials,
            create_credential_set,
        ),
        write_route(
            "PUT",
            "/internal/merchant/credential-sets/:id",
            ORIGIN_CREDENTIAL_UPDATE,
            &credentials,
            update_credential_set,
        ),
        write_route(
            "POST",
            "/internal/merchant/credential-sets/:id/verify",
            ORIGIN_CREDENTIAL_VERIFY,
            &credentials,
            verify_credential_set_route,
        ),
        write_route(
            "POST",
            "/internal/merchant/users",
            ORIGIN_USERS_CREATE,
            &users,
            create_user,
        ),
        write_route(
            "PATCH",
            "/internal/merchant/users",
            ORIGIN_USERS_PATCH,
            &users,
            patch_user_by_body,
        ),
        write_route(
            "PATCH",
            "/internal/merchant/users/:id",
            ORIGIN_USERS_PATCH_ID,
            &users,
            patch_user_by_path,
        ),
        write_route(
            "POST",
            "/internal/merchant/pos/terminals",
            ORIGIN_POS_CREATE,
            &pos_manage,
            create_pos_terminal,
        ),
        write_route(
            "PATCH",
            "/internal/merchant/pos/terminals/:id",
            ORIGIN_POS_PATCH,
            &pos_manage,
            update_pos_terminal,
        ),
        write_route(
            "POST",
            "/internal/merchant/pos/terminals/:id/screens",
            ORIGIN_POS_SCREENS,
            &pos_manage,
            create_pos_screen,
        ),
        write_route(
            "POST",
            "/internal/merchant/webhooks/endpoints",
            ORIGIN_WEBHOOK_CREATE,
            &webhook_write,
            create_webhook_endpoint,
        ),
        write_route(
            "PATCH",
            "/internal/merchant/webhooks/endpoints/:id",
            ORIGIN_WEBHOOK_UPDATE,
            &webhook_write,
            update_webhook_endpoint,
        ),
        write_route(
            "POST",
            "/internal/merchant/webhooks/endpoints/:id/rotate-secret",
            ORIGIN_WEBHOOK_ROTATE,
            &webhook_write,
            rotate_webhook_secret,
        ),
        write_route(
            "POST",
            "/internal/merchant/webhooks/endpoints/:id/test",
            ORIGIN_WEBHOOK_TEST,
            &webhook_write,
            send_webhook_test,
        ),
        write_route(
            "POST",
            "/internal/merchant/webhooks/deliveries/:id/redeliver",
            ORIGIN_WEBHOOK_REDELIVER,
            &webhook_write,
            redeliver_webhook,
        ),
    ]
}

/// A merchant JSON write route: session, merchant scope, authorities and the 1 MB JSON limit.
fn write_route(
    method: &str,
    path: &str,
    ts_origin: &str,
    authorities: &[String],
    handler: super::super::CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Merchant, Authn::Session, ts_origin)
            .authorities(&authorities.iter().map(String::as_str).collect::<Vec<_>>())
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Merchant,
    }
}

// ---------------------------------------------------------------------------------------------
// Body parsing (Express parser semantics) and zod-shaped validation
// ---------------------------------------------------------------------------------------------

/// Read the body the way the Express parsers would leave it on `request.body`.
///
/// `None` means no parser matched the content type, so `request.body` is `undefined` in TS.
async fn read_json_body(
    request: &HttpRequest,
    payload: Payload,
) -> Result<Option<Value>, ApiError> {
    let content_type = request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let Some(content_type) = content_type else {
        return Ok(None);
    };
    if is_json_content_type(content_type) {
        let bytes = crate::http::read_payload(payload, json_limit_for(request.path())).await?;
        if bytes.is_empty() {
            return Ok(Some(Value::Object(Map::new())));
        }
        let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
        if !matches!(first, Some(b'{') | Some(b'[')) {
            return Err(ApiError::malformed_json());
        }
        return crate::http::parse_json_body(&bytes).map(Some);
    }
    if is_urlencoded_content_type(content_type) {
        let bytes = crate::http::read_payload(payload, URLENCODED_LIMIT).await?;
        let mut map = Map::new();
        for (key, value) in url::form_urlencoded::parse(&bytes) {
            map.insert(key.into_owned(), Value::String(value.into_owned()));
        }
        return Ok(Some(Value::Object(map)));
    }
    Ok(None)
}

/// The zod issue list (`{path, code, message}`) of one body.
#[derive(Debug, Default)]
struct Issues {
    items: Vec<Value>,
}

impl Issues {
    fn at(&mut self, path: &[&str], code: &str, message: impl Into<String>) {
        let message: String = message.into();
        self.items.push(json!({
            "path": path
                .iter()
                .map(|segment| Value::String((*segment).to_owned()))
                .collect::<Vec<_>>(),
            "code": code,
            "message": message,
        }));
    }

    fn into_error(self) -> ApiError {
        ApiError::new(400, "INVALID_BODY", "Invalid request data")
            .with_details(Value::Array(self.items))
    }
}

/// `String.prototype.length` (UTF-16 code units), which zod's `min`/`max` count.
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn json_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn object_field<'a>(
    body: Option<&'a Value>,
    issues: &mut Issues,
) -> Option<&'a Map<String, Value>> {
    match body {
        Some(Value::Object(map)) => Some(map),
        Some(other) => {
            issues.at(
                &[],
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    json_type(other)
                ),
            );
            None
        }
        None => {
            issues.at(
                &[],
                "invalid_type",
                "Invalid input: expected object, received undefined",
            );
            None
        }
    }
}

fn required_string(map: &Map<String, Value>, name: &str, issues: &mut Issues) -> Option<String> {
    match map.get(name) {
        Some(Value::String(value)) => Some(value.clone()),
        Some(other) => {
            issues.at(
                &[name],
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(other)
                ),
            );
            None
        }
        None => {
            issues.at(
                &[name],
                "invalid_type",
                "Invalid input: expected string, received undefined",
            );
            None
        }
    }
}

fn optional_string(
    map: &Map<String, Value>,
    name: &str,
    nullable: bool,
    issues: &mut Issues,
) -> Option<String> {
    match map.get(name) {
        None => None,
        Some(Value::Null) if nullable => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(other) => {
            issues.at(
                &[name],
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(other)
                ),
            );
            None
        }
    }
}

fn optional_bool(map: &Map<String, Value>, name: &str, issues: &mut Issues) -> Option<bool> {
    match map.get(name) {
        None => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(other) => {
            issues.at(
                &[name],
                "invalid_type",
                format!(
                    "Invalid input: expected boolean, received {}",
                    json_type(other)
                ),
            );
            None
        }
    }
}

/// The `too_small`/`too_big` string length checks, in zod order (the first failure only).
fn check_len(
    issues: &mut Issues,
    name: &str,
    value: &str,
    min: Option<usize>,
    max: Option<usize>,
) -> bool {
    let length = js_len(value);
    if let Some(min) = min {
        if length < min {
            issues.at(
                &[name],
                "too_small",
                format!("Too small: expected string to have >={min} characters"),
            );
            return false;
        }
    }
    if let Some(max) = max {
        if length > max {
            issues.at(
                &[name],
                "too_big",
                format!("Too big: expected string to have <={max} characters"),
            );
            return false;
        }
    }
    true
}

fn enum_message(options: &[&str]) -> String {
    format!(
        "Invalid option: expected one of {}",
        options
            .iter()
            .map(|option| format!("\"{option}\""))
            .collect::<Vec<_>>()
            .join("|")
    )
}

fn enum_field(
    map: &Map<String, Value>,
    name: &str,
    options: &[&str],
    default: Option<&str>,
    issues: &mut Issues,
) -> Option<String> {
    match map.get(name) {
        None => default.map(str::to_owned),
        Some(Value::String(value)) if options.contains(&value.as_str()) => Some(value.clone()),
        _ => {
            issues.at(&[name], "invalid_value", enum_message(options));
            None
        }
    }
}

fn reject_unknown(map: &Map<String, Value>, allowed: &[&str], issues: &mut Issues) {
    let unknown: Vec<&str> = map
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .map(String::as_str)
        .collect();
    if unknown.is_empty() {
        return;
    }
    if unknown.len() == 1 {
        issues.at(
            &[],
            "unrecognized_keys",
            format!("Unrecognized key: \"{}\"", unknown[0]),
        );
        return;
    }
    let listed = unknown
        .iter()
        .map(|key| format!("\"{key}\""))
        .collect::<Vec<_>>()
        .join(", ");
    issues.at(
        &[],
        "unrecognized_keys",
        format!("Unrecognized keys: {listed}"),
    );
}

/// A required array of strings with per-item bounds and an array length range.
fn string_list(
    map: &Map<String, Value>,
    name: &str,
    min_items: Option<usize>,
    max_items: Option<usize>,
    item_min: Option<usize>,
    item_max: Option<usize>,
    issues: &mut Issues,
) -> Option<Vec<String>> {
    let Some(value) = map.get(name) else {
        issues.at(
            &[name],
            "invalid_type",
            "Invalid input: expected array, received undefined",
        );
        return None;
    };
    list_value(
        value, name, min_items, max_items, item_min, item_max, issues,
    )
}

fn optional_string_list(
    map: &Map<String, Value>,
    name: &str,
    max_items: Option<usize>,
    item_min: Option<usize>,
    item_max: Option<usize>,
    issues: &mut Issues,
) -> Option<Vec<String>> {
    match map.get(name) {
        None => None,
        Some(value) => list_value(value, name, None, max_items, item_min, item_max, issues),
    }
}

fn list_value(
    value: &Value,
    name: &str,
    min_items: Option<usize>,
    max_items: Option<usize>,
    item_min: Option<usize>,
    item_max: Option<usize>,
    issues: &mut Issues,
) -> Option<Vec<String>> {
    let Value::Array(items) = value else {
        issues.at(
            &[name],
            "invalid_type",
            format!(
                "Invalid input: expected array, received {}",
                json_type(value)
            ),
        );
        return None;
    };
    if let Some(min) = min_items {
        if items.len() < min {
            issues.at(
                &[name],
                "too_small",
                format!("Too small: expected array to have >={min} items"),
            );
            return None;
        }
    }
    if let Some(max) = max_items {
        if items.len() > max {
            issues.at(
                &[name],
                "too_big",
                format!("Too big: expected array to have <={max} items"),
            );
            return None;
        }
    }
    let mut out = Vec::with_capacity(items.len());
    let mut valid = true;
    for item in items {
        let Value::String(text) = item else {
            issues.at(
                &[name],
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(item)
                ),
            );
            valid = false;
            break;
        };
        if !check_len(issues, name, text, item_min, item_max) {
            valid = false;
            break;
        }
        out.push(text.clone());
    }
    valid.then_some(out)
}

/// `z.string().email()` — an address with one local part and a dotted, alphabetic-TLD domain.
fn is_email(value: &str) -> bool {
    if value.chars().any(char::is_whitespace) {
        return false;
    }
    let mut parts = value.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if local.is_empty()
        || local.starts_with('.')
        || local.ends_with('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 || labels.iter().any(|label| label.is_empty()) {
        return false;
    }
    let Some(tld) = labels.last() else {
        return false;
    };
    tld.len() >= 2 && tld.chars().all(|character| character.is_ascii_alphabetic())
}

/// `z.string().datetime()` (ISO 8601 with an explicit offset). Test-only today; the token expiry
/// parser calls `DateTime::parse_from_rfc3339` directly.
#[cfg(test)]
fn is_datetime(value: &str) -> bool {
    DateTime::parse_from_rfc3339(value).is_ok()
}

/// `cidrSchema` (`merchant.ts:3106`): `IP` or `IP/<0..128>`.
fn is_cidr(value: &str) -> bool {
    // TS `const [network, prefix] = value.split("/")` ignores any further segment.
    let mut parts = value.split('/');
    let network = parts.next().unwrap_or_default();
    let prefix = parts.next();
    if network.parse::<IpAddr>().is_err() {
        return false;
    }
    match prefix {
        None => true,
        Some(prefix) => {
            !prefix.is_empty()
                && prefix.len() <= 3
                && prefix.bytes().all(|byte| byte.is_ascii_digit())
                && prefix.parse::<u16>().is_ok_and(|value| value <= 128)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Small write-path helpers
// ---------------------------------------------------------------------------------------------

/// The vault built from the process environment (`new Vault()` in TS).
fn vault() -> Vault<EnvironmentKeyResolver> {
    Vault::new(EnvironmentKeyResolver::from_process_env())
}

fn env_text(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn env_bool(key: &str, default: bool) -> bool {
    match env_text(key).map(|value| value.to_ascii_lowercase()) {
        Some(raw) => matches!(raw.as_str(), "true" | "1" | "yes" | "on"),
        None => default,
    }
}

fn env_i64(key: &str, default: i64) -> i64 {
    env_text(key)
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(default)
}

/// `Date#toISOString()`.
fn iso_now(value: DateTime<Utc>) -> String {
    pg_types::JsDate(value).to_iso_string()
}

fn iso_naive_option(value: Option<NaiveDateTime>) -> Value {
    super::iso_timestamp(value)
}

/// The audit actor of a merchant write. TS passes only `{actorId, role}`; request metadata and the
/// merchant id stay null on the row.
fn merchant_actor(principal: &Principal, fallback_role: &str, fallback_id: Uuid) -> AuditActor {
    let id = principal
        .user_id
        .as_deref()
        .and_then(|value| Uuid::parse_str(value).ok())
        .unwrap_or(fallback_id);
    AuditActor {
        id,
        role: principal
            .role
            .clone()
            .unwrap_or_else(|| fallback_role.to_owned()),
        email: None,
        merchant_id: None,
        request_id: None,
        client_ip: None,
        user_agent: None,
    }
}

/// `auditMerchantAction` role fallback (`merchant.ts:730`).
fn webhook_actor(principal: &Principal, fallback_id: Uuid) -> AuditActor {
    merchant_actor(principal, "MERCHANT_ADMIN", fallback_id)
}

/// `normalizeEmail` (`merchant.ts:95`).
fn normalize_email(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

/// `normalizePhone` (`merchant.ts:94`): drop spaces/`-()./` and a leading `218`.
fn normalize_phone(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .filter(|character| !matches!(character, ' ' | '\t' | '\r' | '\n' | '-' | '(' | ')' | '.'))
        .collect();
    match cleaned.strip_prefix("218") {
        Some(rest) => format!("0{rest}"),
        None => cleaned,
    }
}

/// `userScopeWithin` (`merchant.ts:773`).
fn user_scope_within(scope: &[Uuid], user_app_scope_ids: &Value) -> bool {
    let Some(items) = user_app_scope_ids.as_array() else {
        return false;
    };
    let ids: Vec<String> = items
        .iter()
        .filter_map(|value| match value {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        })
        .collect();
    !ids.is_empty()
        && ids.iter().all(|id| {
            Uuid::parse_str(id)
                .ok()
                .is_some_and(|parsed| scope.contains(&parsed))
        })
}

/// Random bytes for a screen code/token. `uuid` v4 is the shell's CSPRNG source (DEV-015).
fn random_bytes(count: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(count);
    while bytes.len() < count {
        let uuid = Uuid::new_v4();
        let chunk = uuid.as_bytes();
        let take = (count - bytes.len()).min(chunk.len());
        bytes.extend_from_slice(&chunk[..take]);
    }
    bytes
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// The route's 404 for a malformed `idSchema` path id; a regex failure is the zod 400.
fn id_from_path(
    request: &HttpRequest,
    index: usize,
    code: &str,
    message: &str,
) -> Result<Uuid, ApiError> {
    let raw = path_segment(request, index)
        .filter(|segment| !segment.is_empty())
        .ok_or_else(|| ApiError::new(404, code, message))?;
    if raw.is_empty()
        || js_len(raw) > 64
        || !raw.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
    {
        let mut issues = Issues::default();
        issues.at(
            &["id"],
            "invalid_format",
            format!("Invalid string: must match pattern /{ID_PATTERN}/"),
        );
        return Err(issues.into_error());
    }
    Uuid::parse_str(raw).map_err(|_| ApiError::new(404, code, message))
}

/// A `z.string().uuid()` path param (webhook endpoints and deliveries): invalid is the zod 400.
fn uuid_param(request: &HttpRequest, index: usize) -> Result<Uuid, ApiError> {
    let raw = path_segment(request, index)
        .filter(|segment| !segment.is_empty())
        .ok_or_else(|| {
            let mut issues = Issues::default();
            issues.at(
                &["id"],
                "invalid_type",
                "Invalid input: expected string, received undefined",
            );
            issues.into_error()
        })?;
    Uuid::parse_str(raw).map_err(|_| {
        let mut issues = Issues::default();
        issues.at(&["id"], "invalid_format", "Invalid UUID");
        issues.into_error()
    })
}

fn access_token_not_found() -> ApiError {
    ApiError::new(
        404,
        "ACCESS_TOKEN_NOT_FOUND",
        "The access token does not exist",
    )
}

fn credential_set_not_found() -> ApiError {
    ApiError::new(
        404,
        "CREDENTIAL_SET_NOT_FOUND",
        "The credential set does not exist",
    )
}

fn user_not_found() -> ApiError {
    ApiError::new(404, "USER_NOT_FOUND", "The user does not exist")
}

fn pos_terminal_not_found() -> ApiError {
    ApiError::new(
        404,
        "POS_TERMINAL_NOT_FOUND",
        "The POS terminal does not exist",
    )
}

fn application_not_found() -> ApiError {
    ApiError::new(
        404,
        "APPLICATION_NOT_FOUND",
        "The application does not exist",
    )
}

fn webhook_endpoint_not_found() -> ApiError {
    ApiError::new(
        404,
        "WEBHOOK_ENDPOINT_NOT_FOUND",
        "The webhook endpoint does not exist",
    )
}

fn webhook_delivery_not_found() -> ApiError {
    ApiError::new(
        404,
        "WEBHOOK_DELIVERY_NOT_FOUND",
        "The delivery does not exist",
    )
}

/// `assertPosTerminalActive` (`lib/commerceStatus.ts:67`).
pub(super) fn assert_pos_terminal_active(status: Option<&str>) -> Result<(), ApiError> {
    if status == Some("ACTIVE") {
        Ok(())
    } else {
        Err(ApiError::new(
            409,
            "POS_TERMINAL_NOT_ACTIVE",
            "The POS terminal is not active",
        )
        .with_details(json!({ "terminalStatus": status })))
    }
}

/// `assertMerchantAuthority` on an already-authenticated session.
fn session_merchant(
    principal: Option<&Principal>,
    required: &[&str],
) -> Result<(Uuid, Option<Vec<Uuid>>, String), ApiError> {
    let (principal, merchant_id) = require_merchant_session(principal)?;
    assert_merchant_authority(principal, required)?;
    let scope = application_scope(principal);
    let role = principal.role.clone().unwrap_or_default();
    Ok((merchant_id, scope, role))
}

fn principal_merchant(
    principal: Option<&Principal>,
    required: &[&str],
) -> Result<(Uuid, Option<Vec<Uuid>>, String), ApiError> {
    let (principal, merchant_id) = super::require_merchant_principal(principal)?;
    assert_merchant_authority(principal, required)?;
    let scope = application_scope(principal);
    let role = principal.role.clone().unwrap_or_default();
    Ok((merchant_id, scope, role))
}

async fn validate_app_scope_ids(
    pool: &sqlx::PgPool,
    merchant_id: Uuid,
    actor_scope: Option<&[Uuid]>,
    requested: &[Uuid],
) -> Result<(), ApiError> {
    if requested.is_empty() {
        return Ok(());
    }
    if let Some(scope) = actor_scope {
        if !requested.iter().all(|id| scope.contains(id)) {
            return Err(ApiError::new(403, "APP_SCOPE_VIOLATION", APP_SCOPE_MESSAGE));
        }
    }
    let found: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM applications WHERE merchant_id = $1 AND id = ANY($2::uuid[])",
    )
    .bind(merchant_id)
    .bind(requested)
    .fetch_one(pool)
    .await
    .map_err(database_error)?;
    let unique: std::collections::BTreeSet<Uuid> = requested.iter().copied().collect();
    if found != i64::try_from(unique.len()).unwrap_or(i64::MAX) {
        return Err(application_not_found());
    }
    Ok(())
}

fn principal_user(principal: &Principal) -> Option<Uuid> {
    principal
        .user_id
        .as_deref()
        .and_then(|value| Uuid::parse_str(value).ok())
}

/// Render one endpoint row as the merchant-facing view (`publicView`).
fn endpoint_view(row: &sqlx::postgres::PgRow, now: DateTime<Utc>) -> Value {
    let previous_ciphertext: Option<String> =
        row.try_get("previous_secret_ciphertext").unwrap_or(None);
    let previous_expires: Option<NaiveDateTime> =
        row.try_get("previous_secret_expires_at").unwrap_or(None);
    let rotation_overlap_active = previous_ciphertext.is_some()
        && previous_expires.is_some_and(|expires| expires.and_utc() > now);
    let event_types: Value = row
        .try_get("event_types")
        .unwrap_or_else(|_| Value::Array(Vec::new()));
    let mut view = Map::new();
    view.insert(
        "id".to_owned(),
        Value::String(row.get::<Uuid, _>("id").to_string()),
    );
    view.insert(
        "applicationId".to_owned(),
        Value::String(row.get::<Uuid, _>("application_id").to_string()),
    );
    view.insert("url".to_owned(), Value::String(row.get("url")));
    view.insert(
        "description".to_owned(),
        row.try_get::<Option<String>, _>("description")
            .unwrap_or(None)
            .map_or(Value::Null, Value::String),
    );
    view.insert("eventTypes".to_owned(), event_types);
    view.insert("status".to_owned(), Value::String(row.get("status")));
    view.insert(
        "disabledReason".to_owned(),
        row.try_get::<Option<String>, _>("disabled_reason")
            .unwrap_or(None)
            .map_or(Value::Null, Value::String),
    );
    view.insert(
        "disabledAt".to_owned(),
        iso_naive_option(row.try_get("disabled_at").unwrap_or(None)),
    );
    view.insert(
        "secretRotatedAt".to_owned(),
        iso_naive_option(row.try_get("secret_rotated_at").unwrap_or(None)),
    );
    view.insert(
        "rotationOverlapActive".to_owned(),
        Value::Bool(rotation_overlap_active),
    );
    view.insert(
        "lastSuccessAt".to_owned(),
        iso_naive_option(row.try_get("last_success_at").unwrap_or(None)),
    );
    view.insert(
        "lastFailureAt".to_owned(),
        iso_naive_option(row.try_get("last_failure_at").unwrap_or(None)),
    );
    view.insert(
        "failingSince".to_owned(),
        iso_naive_option(row.try_get("failing_since").unwrap_or(None)),
    );
    view.insert(
        "createdAt".to_owned(),
        iso_naive_option(row.try_get("created_at").unwrap_or(None)),
    );
    Value::Object(view)
}

const ENDPOINT_COLUMNS: &str = "id, application_id, url, description, event_types, status, \
     disabled_reason, disabled_at, secret_ciphertext, previous_secret_ciphertext, \
     previous_secret_expires_at, secret_rotated_at, failing_since, last_success_at, \
     last_failure_at, created_at";

/// Load one endpoint of the merchant (404 when it is not theirs).
async fn load_endpoint(
    pool: &sqlx::PgPool,
    merchant_id: Uuid,
    endpoint_id: Uuid,
) -> Result<sqlx::postgres::PgRow, ApiError> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {ENDPOINT_COLUMNS} FROM merchant_webhook_endpoints \
          WHERE id = $1 AND merchant_id = $2"
    )))
    .bind(endpoint_id)
    .bind(merchant_id)
    .fetch_optional(pool)
    .await
    .map_err(database_error)?
    .ok_or_else(webhook_endpoint_not_found)
}

fn endpoint_application_id(row: &sqlx::postgres::PgRow) -> Uuid {
    row.get("application_id")
}

/// `scopedEndpoint`: 404 for another merchant, 403 for an application outside the caller's scope.
async fn require_endpoint_in_scope(
    pool: &sqlx::PgPool,
    merchant_id: Uuid,
    endpoint_id: Uuid,
    scope: Option<&[Uuid]>,
) -> Result<sqlx::postgres::PgRow, ApiError> {
    let row = load_endpoint(pool, merchant_id, endpoint_id).await?;
    assert_application_in_scope(scope, Some(endpoint_application_id(&row)))?;
    Ok(row)
}

/// A JSON response with `Cache-Control: no-store` (create/rotate secret paths).
fn json_no_store(status: StatusCode, value: &Value) -> HttpResponse {
    HttpResponse::builder(status)
        .content_type("application/json; charset=utf-8")
        .header("cache-control", "no-store")
        .body(value.to_string())
}

fn created(value: &Value) -> HttpResponse {
    json_response(StatusCode::CREATED, value)
}

// ---------------------------------------------------------------------------------------------
// API tokens
// ---------------------------------------------------------------------------------------------

/// A parsed `POST /tokens` body.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TokenCreateBody {
    name: String,
    scopes: Vec<String>,
    allowed_cidrs: Option<Vec<String>>,
    application_id: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    token_version: Option<i16>,
}

fn parse_token_create_body(body: Option<&Value>) -> Result<TokenCreateBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(
        map,
        &[
            "name",
            "scopes",
            "allowedCidrs",
            "applicationId",
            "expiresAt",
            "tokenVersion",
        ],
        &mut issues,
    );
    let name = required_string(map, "name", &mut issues)
        .filter(|value| check_len(&mut issues, "name", value, Some(2), Some(120)));
    let scopes = string_list(
        map,
        "scopes",
        Some(1),
        Some(50),
        Some(2),
        Some(64),
        &mut issues,
    );
    let allowed_cidrs = optional_string_list(
        map,
        "allowedCidrs",
        Some(64),
        Some(3),
        Some(64),
        &mut issues,
    )
    .inspect(|cidrs| {
        let invalid = cidrs.iter().any(|cidr| !is_cidr(cidr));
        if invalid {
            issues.at(
                &["allowedCidrs"],
                "custom",
                "must be an IP address or a CIDR range",
            );
        }
    });
    let application_id = optional_string(map, "applicationId", false, &mut issues)
        .filter(|value| check_len(&mut issues, "applicationId", value, Some(1), Some(64)));
    let expires_at = optional_string(map, "expiresAt", false, &mut issues).and_then(|value| {
        match DateTime::parse_from_rfc3339(&value) {
            Ok(parsed) => Some(parsed.with_timezone(&Utc)),
            Err(_) => {
                issues.at(&["expiresAt"], "invalid_format", "Invalid ISO datetime");
                None
            }
        }
    });
    let token_version = match map.get("tokenVersion") {
        None | Some(Value::Null) => None,
        Some(value) => match value.as_i64() {
            Some(1) => Some(1_i16),
            Some(2) => Some(2_i16),
            _ => {
                issues.at(&["tokenVersion"], "custom", "tokenVersion must be 1 or 2");
                Some(1_i16)
            }
        },
    };
    if !issues.items.is_empty() {
        return Err(issues.into_error());
    }
    let (Some(name), Some(scopes)) = (name, scopes) else {
        return Err(issues.into_error());
    };
    Ok(TokenCreateBody {
        name,
        scopes,
        allowed_cidrs,
        application_id,
        expires_at,
        token_version,
    })
}

/// Stores a token's IP allowlist with one statement. The ids are generated in order (v7), so the
/// rows keep the creation order the per-row inserts produced.
async fn insert_token_ips(
    tx: &mut sqlx::PgConnection,
    token_id: Uuid,
    cidrs: &[String],
    now: NaiveDateTime,
) -> Result<(), sqlx::Error> {
    if cidrs.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = cidrs.iter().map(|_| pg_types::new_v7()).collect();
    sqlx::query(
        "INSERT INTO access_token_ips (id, created_at, updated_at, token_id, cidr)
         SELECT id, $2, $2, $3, cidr
           FROM unnest($1::uuid[], $4::text[]) AS rows(id, cidr)",
    )
    .bind(&ids)
    .bind(now)
    .bind(token_id)
    .bind(cidrs)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// `POST /internal/merchant/tokens` (`merchant.ts:3150`).
pub fn create_token<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, issuer_scope, _) = match session_merchant(principal, &["token:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let body = match read_json_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        let body = match parse_token_create_body(body.as_ref()) {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };

        let token_scopes = normalize_token_scopes(body.scopes.iter());
        let has_v2_only_scope = token_scopes.iter().any(|s| {
            matches!(
                s.as_str(),
                "event:read" | "payment:write" | "webhook:manage" | "report:read"
            )
        });
        let default_v2 = sqlx::query_scalar::<_, bool>(
            "SELECT enabled FROM feature_flags WHERE key = 'api_tokens_v2_default' LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        .ok()
        .flatten()
        .unwrap_or(false);
        let effective_version = if has_v2_only_scope
            || body.token_version == Some(2)
            || (body.token_version.is_none() && default_v2)
        {
            2_i16
        } else {
            body.token_version.unwrap_or(1_i16)
        };
        let merchant_principal = principal.as_merchant_principal();
        if effective_version == 2 {
            if let Err(error) = assert_known_v2_token_scopes(&token_scopes) {
                return error_response(request, crate::auth::api_error(error));
            }
            if let Err(error) = assert_grantable_v2_token_scopes(&merchant_principal, &token_scopes)
            {
                return error_response(request, crate::auth::api_error(error));
            }
        } else {
            if let Err(error) = assert_known_token_scopes(&token_scopes) {
                return error_response(request, crate::auth::api_error(error));
            }
            if let Err(error) = assert_grantable_authorities(&merchant_principal, &token_scopes) {
                return error_response(request, crate::auth::api_error(error));
            }
        }

        let now = Utc::now();
        if let Some(expires_at) = body.expires_at {
            let maximum = now + chrono::Duration::days(2 * 365);
            if expires_at <= now || expires_at > maximum {
                return error_response(
                    request,
                    ApiError::new(
                        400,
                        "TOKEN_EXPIRY_INVALID",
                        "The expiry must be in the future and within two years",
                    ),
                );
            }
        }

        let requested_application = body
            .application_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok());
        if body.application_id.is_some() {
            if let Err(error) =
                assert_application_in_scope(issuer_scope.as_deref(), requested_application)
            {
                return error_response(request, error);
            }
        }
        let application_id = match body.application_id.as_deref() {
            Some(_) => match requested_application {
                Some(application_id)
                    if application_id_matches(&state.pools.main, application_id, merchant_id)
                        .await =>
                {
                    Some(application_id)
                }
                _ => None,
            },
            None => {
                match first_application(&state.pools.main, merchant_id, issuer_scope.as_deref())
                    .await
                {
                    Ok(value) => value,
                    Err(error) => return error_response(request, error),
                }
            }
        };
        let Some(application_id) = application_id else {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "APPLICATION_REQUIRED",
                    "An application is required to issue an access token",
                ),
            );
        };

        let plane = state.config.execution_plane;
        let (token, public_id, secret_hmac) = if effective_version == 2 {
            let pepper = state
                .config
                .master_key
                .as_deref()
                .unwrap_or_default()
                .as_bytes();
            let (v2, hmac) = generate_api_token_v2(plane, pepper);
            (
                v2.as_str().to_owned(),
                Some(v2.public_id().to_owned()),
                Some(hmac),
            )
        } else {
            (generate_api_token(plane), None, None)
        };
        let last_four: String = token
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<char>>()
            .into_iter()
            .rev()
            .collect();
        let token_id = pg_types::new_v7();
        let now_naive = now.naive_utc();

        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        if let Err(error) = sqlx::query(
            "INSERT INTO access_tokens (id, created_at, updated_at, merchant_id, application_id,
                                       name, token_hash, last_four, scopes, expires_at,
                                       ip_whitelist_enabled, env, token_version, public_id, secret_hmac)
             VALUES ($1, $2, $2, $3, $4, $5, $6, $7, $8::jsonb, $9, $10,
                     $11::\"GatewayEnvironmentType\", $12, $13, $14)",
        )
        .bind(token_id)
        .bind(now_naive)
        .bind(merchant_id)
        .bind(application_id)
        .bind(body.name.as_str())
        .bind(hash_access_token(&token))
        .bind(last_four.as_str())
        .bind(Value::Array(
            token_scopes.iter().cloned().map(Value::String).collect(),
        ))
        .bind(body.expires_at.map(|value| value.naive_utc()))
        .bind(
            body.allowed_cidrs
                .as_ref()
                .is_some_and(|cidrs| !cidrs.is_empty()),
        )
        .bind(plane.as_str())
        .bind(effective_version)
        .bind(public_id.as_deref())
        .bind(secret_hmac.as_deref())
        .execute(&mut *tx)
        .await
        {
            return error_response(request, database_error(error));
        }
        if let Some(cidrs) = &body.allowed_cidrs {
            if let Err(error) = insert_token_ips(&mut tx, token_id, cidrs, now_naive).await {
                return error_response(request, database_error(error));
            }
        }
        let actor = merchant_actor(principal, "MERCHANT_API", token_id);
        if let Err(error) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "ACCESS_TOKEN_CREATED",
            "ACCESS_TOKEN",
            &token_id.to_string(),
            json!({}),
            json!({ "name": body.name, "scopes": body.scopes }),
        )
        .await
        {
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        created(&json!({
            "id": token_id.to_string(),
            "token": token,
            "lastFour": last_four,
            "tokenVersion": effective_version,
            "publicId": public_id,
            "warning": "This token is shown once and cannot be retrieved again",
        }))
    })
}

async fn application_id_matches(
    pool: &sqlx::PgPool,
    application_id: Uuid,
    merchant_id: Uuid,
) -> bool {
    matches!(
        sqlx::query("SELECT id FROM applications WHERE id = $1 AND merchant_id = $2")
            .bind(application_id)
            .bind(merchant_id)
            .fetch_optional(pool)
            .await,
        Ok(Some(_))
    )
}

#[allow(clippy::redundant_guards)]
async fn first_application(
    pool: &sqlx::PgPool,
    merchant_id: Uuid,
    scope: Option<&[Uuid]>,
) -> Result<Option<Uuid>, ApiError> {
    let row = match scope {
        Some(scope) if scope.is_empty() => return Ok(None),
        Some(scope) => {
            sqlx::query(
                "SELECT id FROM applications WHERE merchant_id = $1 AND id = ANY($2::uuid[]) \
                  ORDER BY created_at ASC, id ASC LIMIT 1",
            )
            .bind(merchant_id)
            .bind(scope)
            .fetch_optional(pool)
            .await
        }
        None => {
            sqlx::query(
                "SELECT id FROM applications WHERE merchant_id = $1 \
                  ORDER BY created_at ASC, id ASC LIMIT 1",
            )
            .bind(merchant_id)
            .fetch_optional(pool)
            .await
        }
    };
    let row = row.map_err(database_error)?;
    Ok(row.map(|row| row.get::<Uuid, _>("id")))
}

/// `PUT /internal/merchant/tokens/:id/ips` (`merchant.ts:3232`).
pub fn update_token_ips<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, scope, _) = match session_merchant(principal, &["token:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let token_id = match id_from_path(
            request,
            4,
            "ACCESS_TOKEN_NOT_FOUND",
            "The access token does not exist",
        ) {
            Ok(id) => id,
            Err(error) => return error_response(request, error),
        };
        let body = match read_json_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        let cidrs = match parse_token_ips_body(body.as_ref()) {
            Ok(cidrs) => cidrs,
            Err(error) => return error_response(request, error),
        };
        let row = match sqlx::query(
            "SELECT id, application_id FROM access_tokens WHERE id = $1 AND merchant_id = $2",
        )
        .bind(token_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        {
            Ok(row) => row,
            Err(error) => return error_response(request, database_error(error)),
        };
        let Some(row) = row else {
            return error_response(request, access_token_not_found());
        };
        let application_id: Uuid = row.get("application_id");
        if let Err(error) = assert_application_in_scope(scope.as_deref(), Some(application_id)) {
            return error_response(request, error);
        }

        let now = Utc::now().naive_utc();
        let mut tx = match state.pools.main.begin().await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        let previous: Vec<String> = match sqlx::query(
            "SELECT cidr FROM access_token_ips WHERE token_id = $1 ORDER BY created_at ASC, id ASC",
        )
        .bind(token_id)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(rows) => rows
                .iter()
                .map(|row| row.get::<String, _>("cidr"))
                .collect(),
            Err(error) => return error_response(request, database_error(error)),
        };
        if let Err(error) = sqlx::query("DELETE FROM access_token_ips WHERE token_id = $1")
            .bind(token_id)
            .execute(&mut *tx)
            .await
        {
            return error_response(request, database_error(error));
        }
        if let Err(error) = insert_token_ips(&mut tx, token_id, &cidrs, now).await {
            return error_response(request, database_error(error));
        }
        if let Err(error) = sqlx::query(
            "UPDATE access_tokens SET ip_whitelist_enabled = $2, updated_at = $3 WHERE id = $1",
        )
        .bind(token_id)
        .bind(!cidrs.is_empty())
        .bind(now)
        .execute(&mut *tx)
        .await
        {
            return error_response(request, database_error(error));
        }
        let actor = merchant_actor(principal, "MERCHANT_ADMIN", token_id);
        if let Err(error) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "ACCESS_TOKEN_IP_ALLOWLIST_CHANGED",
            "ACCESS_TOKEN",
            &token_id.to_string(),
            json!({ "allowedCidrs": previous }),
            json!({ "allowedCidrs": cidrs }),
        )
        .await
        {
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        json_ok(&json!({
            "id": token_id.to_string(),
            "allowedCidrs": cidrs,
        }))
    })
}

fn parse_token_ips_body(body: Option<&Value>) -> Result<Vec<String>, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(map, &["allowedCidrs"], &mut issues);
    let cidrs = string_list(
        map,
        "allowedCidrs",
        None,
        Some(64),
        Some(3),
        Some(64),
        &mut issues,
    );
    if let Some(cidrs) = &cidrs {
        if cidrs.iter().any(|cidr| !is_cidr(cidr)) {
            issues.at(
                &["allowedCidrs"],
                "custom",
                "must be an IP address or a CIDR range",
            );
        }
    }
    if !issues.items.is_empty() {
        return Err(issues.into_error());
    }
    cidrs.ok_or_else(|| issues.into_error())
}

/// `DELETE /internal/merchant/tokens/:id` (`merchant.ts:3265`).
pub fn revoke_token<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, scope, _) = match session_merchant(principal, &["token:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let token_id = match id_from_path(
            request,
            4,
            "ACCESS_TOKEN_NOT_FOUND",
            "The access token does not exist",
        ) {
            Ok(id) => id,
            Err(error) => return error_response(request, error),
        };
        let row = match sqlx::query(
            "SELECT id, application_id, name, revoked_at FROM access_tokens \
              WHERE id = $1 AND merchant_id = $2",
        )
        .bind(token_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        {
            Ok(row) => row,
            Err(error) => return error_response(request, database_error(error)),
        };
        let Some(row) = row else {
            return error_response(request, access_token_not_found());
        };
        let application_id: Uuid = row.get("application_id");
        if let Err(error) = assert_application_in_scope(scope.as_deref(), Some(application_id)) {
            return error_response(request, error);
        }
        let name: String = row.get("name");
        let revoked_before: Option<NaiveDateTime> = row.try_get("revoked_at").unwrap_or(None);

        let now = Utc::now();
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        if let Err(error) =
            sqlx::query("UPDATE access_tokens SET revoked_at = $2, updated_at = $2 WHERE id = $1")
                .bind(token_id)
                .bind(now.naive_utc())
                .execute(&mut *tx)
                .await
        {
            return error_response(request, database_error(error));
        }
        let actor = merchant_actor(principal, "MERCHANT_ADMIN", token_id);
        if let Err(error) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "ACCESS_TOKEN_REVOKED",
            "ACCESS_TOKEN",
            &token_id.to_string(),
            json!({ "name": name, "revoked": revoked_before.is_some() }),
            json!({ "revoked": true }),
        )
        .await
        {
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        json_ok(&json!({
            "id": token_id.to_string(),
            "revokedAt": iso_now(now),
        }))
    })
}

// ---------------------------------------------------------------------------------------------
// Credential sets
// ---------------------------------------------------------------------------------------------

/// One sealed entry as stored in `credential_sets.entries_ciphertext`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CredentialEntryBody {
    key: String,
    kind: String,
    value: String,
    is_secret: bool,
}

fn parse_credential_entries(
    map: &Map<String, Value>,
    issues: &mut Issues,
) -> Option<Vec<CredentialEntryBody>> {
    let Some(value) = map.get("entries") else {
        issues.at(
            &["entries"],
            "invalid_type",
            "Invalid input: expected array, received undefined",
        );
        return None;
    };
    let Value::Array(items) = value else {
        issues.at(
            &["entries"],
            "invalid_type",
            format!(
                "Invalid input: expected array, received {}",
                json_type(value)
            ),
        );
        return None;
    };
    if items.is_empty() {
        issues.at(
            &["entries"],
            "too_small",
            "Too small: expected array to have >=1 items",
        );
        return None;
    }
    if items.len() > 40 {
        issues.at(
            &["entries"],
            "too_big",
            "Too big: expected array to have <=40 items",
        );
        return None;
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Value::Object(entry) = item else {
            issues.at(
                &["entries"],
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    json_type(item)
                ),
            );
            return None;
        };
        // The TS entry schema is not `.strict()`: extra keys are ignored (stripped).
        let key = required_string(entry, "key", issues)
            .filter(|value| check_len(issues, "key", value, Some(1), Some(64)));
        let kind = enum_field(
            entry,
            "type",
            &["HEADER", "QUERY", "BODY", "CERTIFICATE"],
            None,
            issues,
        );
        let value = required_string(entry, "value", issues)
            .filter(|value| check_len(issues, "value", value, None, Some(4096)));
        let is_secret = match entry.get("isSecret") {
            None => Some(true),
            Some(Value::Bool(value)) => Some(*value),
            Some(other) => {
                issues.at(
                    &["isSecret"],
                    "invalid_type",
                    format!(
                        "Invalid input: expected boolean, received {}",
                        json_type(other)
                    ),
                );
                None
            }
        };
        match (key, kind, value, is_secret) {
            (Some(key), Some(kind), Some(value), Some(is_secret)) => {
                out.push(CredentialEntryBody {
                    key,
                    kind,
                    value,
                    is_secret,
                });
            }
            _ => return None,
        }
    }
    Some(out)
}

/// The sealed JSON array stored in `entries_ciphertext`.
fn seal_entries(entries: &[CredentialEntryBody], secret_version: i64) -> Result<Value, ApiError> {
    let vault = vault();
    let mut sealed = Vec::with_capacity(entries.len());
    for entry in entries {
        let value = if entry.is_secret {
            vault
                .encrypt_secret(&entry.value, CREDENTIAL_SET_KEY_ID)
                .map_err(|_| ApiError::server_error())?
        } else {
            entry.value.clone()
        };
        let mut map = Map::new();
        map.insert("key".to_owned(), Value::String(entry.key.clone()));
        map.insert("type".to_owned(), Value::String(entry.kind.clone()));
        map.insert("value".to_owned(), Value::String(value));
        map.insert("isSecret".to_owned(), Value::Bool(entry.is_secret));
        map.insert("secretVersion".to_owned(), Value::from(secret_version));
        sealed.push(Value::Object(map));
    }
    Ok(Value::Array(sealed))
}

fn parse_credential_create_body(
    body: Option<&Value>,
) -> Result<(String, String, String, String, Vec<CredentialEntryBody>), ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(
        map,
        &[
            "gatewayCode",
            "env",
            "externalMerchantId",
            "settlementTarget",
            "entries",
        ],
        &mut issues,
    );
    let gateway_code = required_string(map, "gatewayCode", &mut issues)
        .filter(|value| check_len(&mut issues, "gatewayCode", value, Some(2), Some(64)));
    let env = enum_field(map, "env", &["SANDBOX", "LIVE"], None, &mut issues);
    let external_merchant_id = required_string(map, "externalMerchantId", &mut issues)
        .filter(|value| check_len(&mut issues, "externalMerchantId", value, Some(2), Some(120)));
    let settlement_target = enum_field(
        map,
        "settlementTarget",
        &["PLATFORM_CLEARING", "MERCHANT_DIRECT", "PROVIDER_HELD"],
        None,
        &mut issues,
    );
    let entries = parse_credential_entries(map, &mut issues);
    if !issues.items.is_empty() {
        return Err(issues.into_error());
    }
    match (
        gateway_code,
        env,
        external_merchant_id,
        settlement_target,
        entries,
    ) {
        (
            Some(gateway_code),
            Some(env),
            Some(external_merchant_id),
            Some(settlement_target),
            Some(entries),
        ) => Ok((
            gateway_code,
            env,
            external_merchant_id,
            settlement_target,
            entries,
        )),
        _ => Err(issues.into_error()),
    }
}

fn parse_credential_entries_body(
    body: Option<&Value>,
) -> Result<Vec<CredentialEntryBody>, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(map, &["entries"], &mut issues);
    let entries = parse_credential_entries(map, &mut issues);
    if !issues.items.is_empty() {
        return Err(issues.into_error());
    }
    entries.ok_or_else(|| issues.into_error())
}

/// `POST /internal/merchant/credential-sets` (`merchant.ts:3315`).
pub fn create_credential_set<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, _scope, _) = match session_merchant(principal, &["credential:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let body = match read_json_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        let (gateway_code, env, external_merchant_id, settlement_target, entries) =
            match parse_credential_create_body(body.as_ref()) {
                Ok(value) => value,
                Err(error) => return error_response(request, error),
            };
        let gateway = match sqlx::query("SELECT id FROM gateways WHERE code = $1")
            .bind(gateway_code.as_str())
            .fetch_optional(&state.pools.main)
            .await
        {
            Ok(row) => row,
            Err(error) => return error_response(request, database_error(error)),
        };
        let Some(gateway) = gateway else {
            return error_response(
                request,
                ApiError::new(404, "GATEWAY_NOT_FOUND", "The gateway does not exist"),
            );
        };
        let gateway_id: Uuid = gateway.get("id");
        let sealed = match seal_entries(&entries, 1) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let credential_set_id = pg_types::new_v7();
        let now = Utc::now().naive_utc();
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        if let Err(error) = sqlx::query(
            "INSERT INTO credential_sets (id, created_at, updated_at, gateway_id, env, owner_type,
                                          owner_merchant_id, external_merchant_id, settlement_target,
                                          entries_ciphertext, status)
             VALUES ($1, $2, $2, $3, $4::\"GatewayEnvironmentType\", 'MERCHANT'::\"CredentialOwnerType\",
                     $5, $6, $7::\"SettlementTarget\", $8::jsonb, 'UNTESTED'::\"CredentialStatus\")",
        )
        .bind(credential_set_id)
        .bind(now)
        .bind(gateway_id)
        .bind(env.as_str())
        .bind(merchant_id)
        .bind(external_merchant_id.as_str())
        .bind(settlement_target.as_str())
        .bind(sealed)
        .execute(&mut *tx)
        .await
        {
            return error_response(request, database_error(error));
        }
        let entry_keys: Vec<Value> = entries
            .iter()
            .map(|entry| Value::String(entry.key.clone()))
            .collect();
        let actor = merchant_actor(principal, "MERCHANT_ADMIN", credential_set_id);
        if let Err(error) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "CREDENTIAL_SET_CREATED",
            "CREDENTIAL_SET",
            &credential_set_id.to_string(),
            json!({}),
            json!({
                "gatewayCode": gateway_code,
                "env": env,
                "settlementTarget": settlement_target,
                "entryKeys": entry_keys,
            }),
        )
        .await
        {
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }

        // The credential check runs as soon as the merchant registers the credentials, so a set
        // that works is trusted without an operator in the loop.
        let verification = match verify_credential_set(state, credential_set_id).await {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        created(&json!({
            "id": credential_set_id.to_string(),
            "status": verification.status,
            "verification": {
                "status": verification.status,
                "method": verification.method,
                "reason": verification.reason,
            },
        }))
    })
}

/// `PUT /internal/merchant/credential-sets/:id` (`merchant.ts:3391`).
pub fn update_credential_set<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, _scope, _) = match session_merchant(principal, &["credential:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let credential_set_id = match id_from_path(
            request,
            4,
            "CREDENTIAL_SET_NOT_FOUND",
            "The credential set does not exist",
        ) {
            Ok(id) => id,
            Err(error) => return error_response(request, error),
        };
        let body = match read_json_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        let entries = match parse_credential_entries_body(body.as_ref()) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let row = match sqlx::query(
            "SELECT id, status::text AS status FROM credential_sets \
              WHERE id = $1 AND owner_type = 'MERCHANT'::\"CredentialOwnerType\" \
                AND owner_merchant_id = $2",
        )
        .bind(credential_set_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        {
            Ok(row) => row,
            Err(error) => return error_response(request, database_error(error)),
        };
        let Some(row) = row else {
            return error_response(request, credential_set_not_found());
        };
        let previous_status: String = row.get("status");
        let sealed = match seal_entries(&entries, 2) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let now = Utc::now().naive_utc();
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        if let Err(error) = sqlx::query(
            "UPDATE credential_sets SET entries_ciphertext = $2::jsonb, \
                    status = 'UNTESTED'::\"CredentialStatus\", updated_at = $3 WHERE id = $1",
        )
        .bind(credential_set_id)
        .bind(sealed)
        .bind(now)
        .execute(&mut *tx)
        .await
        {
            return error_response(request, database_error(error));
        }
        let entry_keys: Vec<Value> = entries
            .iter()
            .map(|entry| Value::String(entry.key.clone()))
            .collect();
        let actor = merchant_actor(principal, "MERCHANT_ADMIN", credential_set_id);
        if let Err(error) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "CREDENTIAL_SET_ROTATED",
            "CREDENTIAL_SET",
            &credential_set_id.to_string(),
            json!({ "status": previous_status }),
            json!({ "status": "UNTESTED", "entryKeys": entry_keys, "secretVersion": 2 }),
        )
        .await
        {
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        json_ok(&json!({
            "id": credential_set_id.to_string(),
            "status": "UNTESTED",
        }))
    })
}

/// `POST /internal/merchant/credential-sets/:id/verify` (`merchant.ts:3476`).
pub fn verify_credential_set_route<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, _scope, _) = match session_merchant(principal, &["credential:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let credential_set_id = match id_from_path(
            request,
            4,
            "CREDENTIAL_SET_NOT_FOUND",
            "The credential set does not exist",
        ) {
            Ok(id) => id,
            Err(error) => return error_response(request, error),
        };
        let row = match sqlx::query(
            "SELECT id, status::text AS status FROM credential_sets \
              WHERE id = $1 AND owner_type = 'MERCHANT'::\"CredentialOwnerType\" \
                AND owner_merchant_id = $2",
        )
        .bind(credential_set_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        {
            Ok(row) => row,
            Err(error) => return error_response(request, database_error(error)),
        };
        let Some(row) = row else {
            return error_response(request, credential_set_not_found());
        };
        let previous_status: String = row.get("status");
        let result = match verify_credential_set(state, credential_set_id).await {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let actor = merchant_actor(principal, "MERCHANT_ADMIN", credential_set_id);
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        if let Err(error) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "CREDENTIAL_SET_VERIFIED",
            "CREDENTIAL_SET",
            &credential_set_id.to_string(),
            json!({ "status": previous_status }),
            json!({ "status": result.status, "method": result.method }),
        )
        .await
        {
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        if result.status != "VERIFIED" {
            return error_response(
                request,
                ApiError::new(
                    502,
                    "CREDENTIAL_VERIFICATION_FAILED",
                    result.reason.clone().unwrap_or_else(|| {
                        "The credentials of the gateway could not be verified".to_owned()
                    }),
                )
                .with_details(json!({
                    "credentialSetId": credential_set_id.to_string(),
                    "method": result.method,
                    "httpStatus": result.http_status,
                })),
            );
        }
        json_ok(&json!({
            "id": credential_set_id.to_string(),
            "status": result.status,
            "method": result.method,
            "lastVerifiedAt": iso_now(result.checked_at),
        }))
    })
}

/// One credential-check verdict (`CredentialCheckResult`).
#[derive(Debug, Clone)]
struct CredentialCheck {
    status: &'static str,
    method: &'static str,
    reason: Option<String>,
    http_status: Option<u16>,
    checked_at: DateTime<Utc>,
}

impl CredentialCheck {
    fn failing(reason: impl Into<String>) -> Self {
        Self {
            status: "FAILING",
            method: "PROBE",
            reason: Some(reason.into()),
            http_status: None,
            checked_at: Utc::now(),
        }
    }

    fn failing_at(reason: impl Into<String>, http_status: Option<u16>) -> Self {
        Self {
            http_status,
            ..Self::failing(reason)
        }
    }

    fn verified(http_status: u16) -> Self {
        Self {
            status: "VERIFIED",
            method: "PROBE",
            reason: Some("The gateway accepted the credentials".to_owned()),
            http_status: Some(http_status),
            checked_at: Utc::now(),
        }
    }
}

fn first_object_string(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn base_url_of(base_urls: &Value) -> Option<String> {
    let map = base_urls.as_object()?;
    if let Some(url) = first_object_string(map, "api") {
        return Some(url);
    }
    if let Some(url) = first_object_string(map, "checkout") {
        return Some(url);
    }
    map.values()
        .find_map(|value| value.as_str().map(str::to_owned))
}

/// A decrypted credential value. Never logged.
struct PlainCredential {
    key: String,
    value: String,
}

/// `resolveCredentialValues`: ordered key/value pairs, secret entries opened with the vault.
fn plain_entries(entries: &Value) -> Result<Vec<PlainCredential>, String> {
    let Some(items) = entries.as_array() else {
        return Ok(Vec::new());
    };
    let vault = vault();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(entry) = item.as_object() else {
            continue;
        };
        let (Some(key), Some(value)) = (
            entry.get("key").and_then(Value::as_str),
            entry.get("value").and_then(Value::as_str),
        ) else {
            continue;
        };
        let is_secret = entry
            .get("isSecret")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if is_secret {
            let plain = vault
                .decrypt_secret(value)
                .map_err(|error| error.to_string())?;
            out.push(PlainCredential {
                key: key.to_owned(),
                value: plain,
            });
        } else {
            out.push(PlainCredential {
                key: key.to_owned(),
                value: value.to_owned(),
            });
        }
    }
    Ok(out)
}

/// `{ method, apply, ...refreshConfigJson }` (`loadConsumerConfig`).
fn gateway_auth_config(
    method: &str,
    apply: &str,
    refresh: &Value,
) -> Result<GatewayAuthConfig, String> {
    let mut map = Map::new();
    map.insert("method".to_owned(), Value::String(method.to_owned()));
    map.insert("apply".to_owned(), Value::String(apply.to_owned()));
    if let Value::Object(refresh) = refresh {
        for (key, value) in refresh {
            map.insert(key.clone(), value.clone());
        }
    }
    GatewayAuthConfig::from_json(&Value::Object(map)).map_err(|error| error.to_string())
}

/// The pinned configuration of one gateway call (`loadConsumerConfig`).
struct LoadedConsumer {
    auth: GatewayAuthConfig,
    credentials: GatewayCredentials,
    allowed_hosts: Vec<String>,
    base_url: Option<String>,
    timeout_ms: u64,
}

/// Resolve the pinned gateway version, auth recipe, environment, allowed hosts and decrypted
/// credential values. An `Err` string is the TS `loadConsumerConfig` throw that the probe records
/// as the FAILING reason.
async fn load_consumer(
    state: &AppState,
    credential_set_id: Uuid,
    gateway_id: Uuid,
    version_id: Uuid,
    env: &str,
) -> Result<Result<LoadedConsumer, String>, ApiError> {
    let credential_set =
        sqlx::query("SELECT entries_ciphertext FROM credential_sets WHERE id = $1")
            .bind(credential_set_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database_error)?;
    let Some(credential_set) = credential_set else {
        return Ok(Err(format!(
            "Credential set '{credential_set_id}' does not exist"
        )));
    };
    let entries: Value = credential_set
        .try_get("entries_ciphertext")
        .unwrap_or(Value::Null);

    let version = sqlx::query("SELECT gateway_id FROM gateway_versions WHERE id = $1")
        .bind(version_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?;
    let Some(version) = version else {
        return Ok(Err(format!(
            "Gateway version '{version_id}' does not exist"
        )));
    };
    let version_gateway: Uuid = version.get("gateway_id");
    if version_gateway != gateway_id {
        return Ok(Err(format!(
            "Credential set '{credential_set_id}' does not belong to gateway '{version_gateway}'"
        )));
    }

    let auth_row = sqlx::query(
        "SELECT method::text AS method, auth_apply::text AS auth_apply, refresh_config_json \
           FROM gateway_auth WHERE gateway_version_id = $1 AND env = $2 \
           ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .bind(version_id)
    .bind(env)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let auth_row = match auth_row {
        Some(row) => Some(row),
        None => sqlx::query(
            "SELECT method::text AS method, auth_apply::text AS auth_apply, refresh_config_json \
               FROM gateway_auth WHERE gateway_version_id = $1 \
               ORDER BY created_at ASC, id ASC LIMIT 1",
        )
        .bind(version_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?,
    };
    let (method, apply, refresh) = match &auth_row {
        Some(row) => (
            row.get::<String, _>("method"),
            row.get::<String, _>("auth_apply"),
            row.try_get::<Value, _>("refresh_config_json")
                .unwrap_or(Value::Null),
        ),
        // `loadConsumerConfig` defaults an absent recipe to API_KEY/HEADER.
        None => ("API_KEY".to_owned(), "HEADER".to_owned(), Value::Null),
    };
    let auth = match gateway_auth_config(&method, &apply, &refresh) {
        Ok(auth) => auth,
        Err(reason) => return Ok(Err(reason)),
    };

    let environment = sqlx::query(
        "SELECT base_urls, allowed_hosts FROM gateway_environments \
          WHERE gateway_version_id = $1 AND env::text = $2 \
          ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .bind(version_id)
    .bind(env)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let (base_url, allowed_hosts) = match environment {
        Some(row) => {
            let base_urls: Value = row.try_get("base_urls").unwrap_or(Value::Null);
            let allowed: Value = row.try_get("allowed_hosts").unwrap_or(Value::Null);
            (
                base_url_of(&base_urls),
                allowed
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_owned))
                            .collect::<Vec<String>>()
                    })
                    .unwrap_or_default(),
            )
        }
        None => (None, Vec::new()),
    };

    let decrypted = match plain_entries(&entries) {
        Ok(values) => values,
        Err(reason) => return Ok(Err(reason)),
    };
    let credentials = GatewayCredentials::from_pairs(
        decrypted
            .iter()
            .map(|entry| (entry.key.as_str(), entry.value.as_str())),
    );

    let settings =
        sqlx::query("SELECT timeout_ms FROM gateway_settings WHERE gateway_version_id = $1")
            .bind(version_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database_error)?;
    let timeout_ms = settings
        .and_then(|row| row.try_get::<i32, _>("timeout_ms").ok())
        .and_then(|value| u64::try_from(value).ok())
        .filter(|value| *value > 0)
        .unwrap_or(15_000);

    Ok(Ok(LoadedConsumer {
        auth,
        credentials,
        allowed_hosts,
        base_url,
        timeout_ms,
    }))
}

/// `isFakeRailsHostAllowed`: `ALLOW_FAKE_RAILS_HOSTS`, the deployment host list AND the gateway's
/// own `allowed_hosts` must all name the host.
fn fake_rails_target(host: &str, allowed_hosts: &[String]) -> bool {
    if !env_bool("ALLOW_FAKE_RAILS_HOSTS", false) {
        return false;
    }
    let normalized = pg_egress::normalize_host(host);
    let configured = env_text("FAKE_RAILS_ALLOWED_HOSTS").unwrap_or_default();
    let listed = configured.split(',').any(|entry| {
        let entry = entry.trim().to_ascii_lowercase();
        !entry.is_empty() && entry == normalized
    });
    listed
        && allowed_hosts
            .iter()
            .any(|entry| pg_egress::normalize_host(entry) == normalized)
}

fn probe_policy(base_url: &str, allowed_hosts: &[String]) -> EgressPolicy {
    let hosts: Vec<&str> = allowed_hosts.iter().map(String::as_str).collect();
    let mut allowlist = HostAllowlist::new(&hosts);
    if env_bool("ALLOW_EMPTY_OUTBOUND_HOST_ALLOWLIST", false) {
        allowlist = allowlist.with_allow_any();
    }
    let mut policy = EgressPolicy::new(allowlist);
    let target = url::Url::parse(base_url).ok().and_then(|parsed| {
        parsed
            .host_str()
            .map(|host| (host.to_owned(), parsed.port()))
    });
    let Some((host, port)) = target else {
        return policy;
    };
    if !fake_rails_target(&host, allowed_hosts) {
        return policy;
    }
    policy.allow_insecure_http = true;
    policy.allow_private_hosts = true;
    if let Some(port) = port.filter(|port| *port != 80 && *port != 443) {
        policy.extra_ports.push(port);
    }
    policy
}

/// `CredentialCheckService.verify` (`platform.ts:512-773`): PROBE through `pg-egress` and persist
/// the verdict.
async fn verify_credential_set(
    state: &AppState,
    credential_set_id: Uuid,
) -> Result<CredentialCheck, ApiError> {
    let credential_set =
        sqlx::query("SELECT id, gateway_id, env::text AS env FROM credential_sets WHERE id = $1")
            .bind(credential_set_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database_error)?
            .ok_or_else(credential_set_not_found)?;
    let gateway_id: Uuid = credential_set.get("gateway_id");
    let env: String = credential_set.get("env");

    let version_id = resolve_gateway_version(state, gateway_id).await?;
    let Some(version_id) = version_id else {
        let check = CredentialCheck::failing(
            "The gateway has no configuration version to verify the credentials against",
        );
        record_credential_check(state, credential_set_id, &check).await?;
        return Ok(check);
    };

    let loaded = match load_consumer(state, credential_set_id, gateway_id, version_id, &env).await?
    {
        Ok(loaded) => loaded,
        Err(reason) => {
            let check = CredentialCheck::failing(reason);
            record_credential_check(state, credential_set_id, &check).await?;
            return Ok(check);
        }
    };
    let Some(base_url) = loaded.base_url.filter(|value| !value.is_empty()) else {
        let check = CredentialCheck::failing("The gateway environment has no base URL to probe");
        record_credential_check(state, credential_set_id, &check).await?;
        return Ok(check);
    };

    let timeout = loaded.timeout_ms.min(60_000);
    let policy = probe_policy(&base_url, &loaded.allowed_hosts);
    let config = EgressConfig::new(policy, Arc::new(SystemResolver)).with_timeouts(
        Duration::from_millis(timeout),
        Duration::from_millis(timeout),
        Duration::from_millis(timeout),
    );
    let client = match EgressClient::new(config) {
        Ok(client) => client,
        Err(error) => {
            let check = CredentialCheck::failing(error.to_string());
            record_credential_check(state, credential_set_id, &check).await?;
            return Ok(check);
        }
    };
    let token_key = TokenKey::new(gateway_id.to_string(), credential_set_id.to_string(), env);
    let bound = BoundEgress::new(
        Arc::new(client),
        loaded.auth,
        loaded.credentials,
        token_key,
        timeout,
        format!("credential-check:{credential_set_id}"),
    );
    let request = EgressRequest {
        method: HttpMethod::Get,
        url: base_url,
        headers: std::collections::BTreeMap::new(),
        body: None,
        timeout_ms: timeout,
        side_effect: FlowSideEffect::ReadOnly,
        retry_policy: FlowRetryPolicy::Never,
        point_of_no_return: false,
    };
    let check = match bound.send(request).await {
        Ok(response) if (200..300).contains(&response.status) => {
            CredentialCheck::verified(response.status)
        }
        Ok(response) if response.status == 401 || response.status == 403 => {
            CredentialCheck::failing_at(
                format!(
                    "The gateway rejected the credentials with HTTP {}",
                    response.status
                ),
                Some(response.status),
            )
        }
        Ok(response) => CredentialCheck::failing_at(
            format!("The gateway answered with HTTP {}", response.status),
            Some(response.status),
        ),
        Err(error) => match error.status {
            Some(status) if status == 401 || status == 403 => CredentialCheck::failing_at(
                format!("The gateway rejected the credentials with HTTP {status}"),
                Some(status),
            ),
            Some(status) => CredentialCheck::failing_at(
                format!("The gateway answered with HTTP {status}"),
                Some(status),
            ),
            None => CredentialCheck::failing(error.message),
        },
    };
    record_credential_check(state, credential_set_id, &check).await?;
    Ok(check)
}

async fn resolve_gateway_version(
    state: &AppState,
    gateway_id: Uuid,
) -> Result<Option<Uuid>, ApiError> {
    let gateway = sqlx::query("SELECT active_version_id FROM gateways WHERE id = $1")
        .bind(gateway_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?;
    if let Some(gateway) = gateway {
        let active: Option<Uuid> = gateway.try_get("active_version_id").unwrap_or(None);
        if let Some(active) = active {
            let exists = sqlx::query("SELECT id FROM gateway_versions WHERE id = $1")
                .bind(active)
                .fetch_optional(&state.pools.main)
                .await
                .map_err(database_error)?;
            if exists.is_some() {
                return Ok(Some(active));
            }
        }
    }
    let live = sqlx::query(
        "SELECT id FROM gateway_versions WHERE gateway_id = $1 AND state = 'LIVE' \
          ORDER BY version_number DESC LIMIT 1",
    )
    .bind(gateway_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    Ok(live.map(|row| row.get::<Uuid, _>("id")))
}

async fn record_credential_check(
    state: &AppState,
    credential_set_id: Uuid,
    check: &CredentialCheck,
) -> Result<(), ApiError> {
    let now = Utc::now().naive_utc();
    if check.status == "VERIFIED" {
        sqlx::query(
            "UPDATE credential_sets SET status = $2::\"CredentialStatus\", \
                    last_verified_at = $3, updated_at = $4 WHERE id = $1",
        )
        .bind(credential_set_id)
        .bind(check.status)
        .bind(now)
        .bind(now)
        .execute(&state.pools.main)
        .await
        .map_err(database_error)?;
    } else {
        sqlx::query(
            "UPDATE credential_sets SET status = $2::\"CredentialStatus\", updated_at = $3 \
              WHERE id = $1",
        )
        .bind(credential_set_id)
        .bind(check.status)
        .bind(now)
        .execute(&state.pools.main)
        .await
        .map_err(database_error)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Merchant users
// ---------------------------------------------------------------------------------------------

/// A parsed `POST /users` body.
#[derive(Debug, Clone, PartialEq, Eq)]
struct UserCreateBody {
    email: String,
    phone: Option<String>,
    password: String,
    role: String,
    authorities: Vec<String>,
    app_scope_ids: Option<Vec<Uuid>>,
}

fn parse_uuid_list_field(
    map: &Map<String, Value>,
    key: &str,
    issues: &mut Issues,
) -> Option<Vec<Uuid>> {
    let items = string_list(map, key, None, Some(100), Some(32), Some(40), issues)?;
    let mut parsed = Vec::with_capacity(items.len());
    for item in items {
        match Uuid::parse_str(item.trim()) {
            Ok(id) => {
                if !parsed.contains(&id) {
                    parsed.push(id);
                }
            }
            Err(_) => {
                issues.at(&[key], "invalid_string", "Invalid application uuid");
                return None;
            }
        }
    }
    Some(parsed)
}

fn parse_user_create_body(body: Option<&Value>) -> Result<UserCreateBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(
        map,
        &[
            "email",
            "phone",
            "password",
            "role",
            "authoritiesMap",
            "appScopeIds",
        ],
        &mut issues,
    );
    let email = required_string(map, "email", &mut issues).filter(|value| {
        if is_email(value) {
            true
        } else {
            issues.at(&["email"], "invalid_format", "Invalid email address");
            false
        }
    });
    let phone = optional_string(map, "phone", false, &mut issues)
        .filter(|value| check_len(&mut issues, "phone", value, Some(6), Some(20)));
    let password = required_string(map, "password", &mut issues)
        .filter(|value| check_len(&mut issues, "password", value, Some(10), Some(128)));
    let role = enum_field(
        map,
        "role",
        &["MERCHANT_ADMIN", "MERCHANT_STAFF", "MERCHANT_CASHIER"],
        None,
        &mut issues,
    );
    let authorities = match map.get("authoritiesMap") {
        None => Some(Vec::new()),
        Some(_) => string_list(
            map,
            "authoritiesMap",
            None,
            Some(50),
            Some(2),
            Some(64),
            &mut issues,
        ),
    };
    let app_scope_ids = match map.get("appScopeIds") {
        None => Some(None),
        Some(_) => parse_uuid_list_field(map, "appScopeIds", &mut issues).map(Some),
    };
    if !issues.items.is_empty() {
        return Err(issues.into_error());
    }
    match (email, password, role, authorities, app_scope_ids) {
        (Some(email), Some(password), Some(role), Some(authorities), Some(app_scope_ids)) => {
            Ok(UserCreateBody {
                email,
                phone,
                password,
                role,
                authorities,
                app_scope_ids,
            })
        }
        _ => Err(issues.into_error()),
    }
}

/// A parsed merchant user patch (all fields optional).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct UserPatchBody {
    authorities: Option<Vec<String>>,
    role: Option<String>,
    status: Option<String>,
    app_scope_ids: Option<Vec<Uuid>>,
}

fn parse_user_patch_body(
    body: Option<&Value>,
    with_id: bool,
) -> Result<(Option<String>, UserPatchBody), ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    let mut allowed = vec!["authoritiesMap", "role", "status", "appScopeIds"];
    if with_id {
        allowed.push("id");
    }
    reject_unknown(map, &allowed, &mut issues);
    let id = if with_id {
        required_string(map, "id", &mut issues)
            .filter(|value| check_len(&mut issues, "id", value, Some(1), Some(64)))
    } else {
        None
    };
    let authorities = match map.get("authoritiesMap") {
        None => Some(None),
        Some(_) => string_list(
            map,
            "authoritiesMap",
            None,
            Some(50),
            Some(2),
            Some(64),
            &mut issues,
        )
        .map(Some),
    };
    let role = match map.get("role") {
        None => Some(None),
        Some(_) => enum_field(
            map,
            "role",
            &["MERCHANT_ADMIN", "MERCHANT_STAFF", "MERCHANT_CASHIER"],
            None,
            &mut issues,
        )
        .map(Some),
    };
    let status = match map.get("status") {
        None => Some(None),
        Some(_) => enum_field(
            map,
            "status",
            &["INVITED", "ACTIVE", "SUSPENDED", "DISABLED"],
            None,
            &mut issues,
        )
        .map(Some),
    };
    let app_scope_ids = match map.get("appScopeIds") {
        None => Some(None),
        Some(_) => parse_uuid_list_field(map, "appScopeIds", &mut issues).map(Some),
    };
    if !issues.items.is_empty() {
        return Err(issues.into_error());
    }
    match (authorities, role, status, app_scope_ids) {
        (Some(authorities), Some(role), Some(status), Some(app_scope_ids)) => Ok((
            id,
            UserPatchBody {
                authorities,
                role,
                status,
                app_scope_ids,
            },
        )),
        _ => Err(issues.into_error()),
    }
}

/// `assertGrantableMerchantRole` / `assertKnownMerchantAuthorities` wrappers.
fn check_authority_grant(
    principal: &Principal,
    authorities: &[String],
    role: Option<&str>,
) -> Result<(), ApiError> {
    let merchant = principal.as_merchant_principal();
    assert_known_authorities(authorities).map_err(crate::auth::api_error)?;
    assert_grantable_authorities(&merchant, authorities).map_err(crate::auth::api_error)?;
    if let Some(role) = role {
        assert_grantable_role(principal.role.as_deref().unwrap_or_default(), role)
            .map_err(crate::auth::api_error)?;
    }
    Ok(())
}

/// `hashPassword`: bcrypt cost 12; bcrypt truncates at 72 bytes exactly as bcryptjs does.
fn hash_password(password: &str) -> Result<String, ApiError> {
    let bytes = password.as_bytes();
    let truncated = &bytes[..bytes.len().min(72)];
    bcrypt::hash(truncated, 12).map_err(|_| ApiError::server_error())
}

/// `POST /internal/merchant/users` (`merchant.ts:3538`).
pub fn create_user<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, creator_scope, _) = match session_merchant(principal, &["user:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let body = match read_json_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        let body = match parse_user_create_body(body.as_ref()) {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        if let Err(error) =
            check_authority_grant(principal, &body.authorities, Some(body.role.as_str()))
        {
            return error_response(request, error);
        }
        let email = normalize_email(&body.email);
        match sqlx::query("SELECT id FROM users WHERE email = $1")
            .bind(email.as_str())
            .fetch_optional(&state.pools.main)
            .await
        {
            Ok(Some(_)) => {
                return error_response(
                    request,
                    ApiError::new(
                        409,
                        "USER_ALREADY_EXISTS",
                        "A user with this email already exists",
                    ),
                )
            }
            Ok(None) => {}
            Err(error) => return error_response(request, database_error(error)),
        }
        let password_hash = match hash_password(&body.password) {
            Ok(hash) => hash,
            Err(error) => return error_response(request, error),
        };
        let effective_scope = match body.app_scope_ids.as_ref() {
            Some(requested) => {
                if let Err(error) = validate_app_scope_ids(
                    &state.pools.main,
                    merchant_id,
                    creator_scope.as_deref(),
                    requested,
                )
                .await
                {
                    return error_response(request, error);
                }
                if requested.is_empty() {
                    creator_scope.clone()
                } else {
                    Some(requested.clone())
                }
            }
            None => creator_scope.clone(),
        };
        let phone = body.phone.as_deref().map(normalize_phone);
        let user_id = pg_types::new_v7();
        let now = Utc::now().naive_utc();
        let creator_user = principal_user(principal);
        let actor_id = creator_user.unwrap_or(merchant_id);
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        if let Err(error) = sqlx::query(
            "INSERT INTO users (id, created_at, updated_at, merchant_id, email, phone, password_hash,
                               role, authorities_map, app_scope_ids, mfa_required, status,
                               invited_by_id)
             VALUES ($1, $2, $2, $3, $4, $5, $6, $7::\"UserRole\", $8::jsonb, $9::jsonb, true,
                     'INVITED'::\"UserStatus\", $10)",
        )
        .bind(user_id)
        .bind(now)
        .bind(merchant_id)
        .bind(email.as_str())
        .bind(phone.as_deref())
        .bind(password_hash)
        .bind(body.role.as_str())
        .bind(Value::Array(
            body.authorities
                .iter()
                .cloned()
                .map(Value::String)
                .collect(),
        ))
        .bind(effective_scope.as_ref().map(|scope| {
            Value::Array(
                scope
                    .iter()
                    .map(|id| Value::String(id.to_string()))
                    .collect(),
            )
        }))
        .bind(creator_user)
        .execute(&mut *tx)
        .await
        {
            return error_response(request, database_error(error));
        }
        let mut after = Map::new();
        after.insert("role".to_owned(), Value::String(body.role.clone()));
        after.insert(
            "authoritiesMap".to_owned(),
            Value::Array(
                body.authorities
                    .iter()
                    .cloned()
                    .map(Value::String)
                    .collect(),
            ),
        );
        after.insert("status".to_owned(), Value::String("INVITED".to_owned()));
        if let Some(scope) = &effective_scope {
            after.insert(
                "appScopeIds".to_owned(),
                Value::Array(
                    scope
                        .iter()
                        .map(|id| Value::String(id.to_string()))
                        .collect(),
                ),
            );
        }
        let actor = merchant_actor(principal, "MERCHANT_API", actor_id);
        if let Err(error) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "MERCHANT_USER_CREATED",
            "USER",
            &user_id.to_string(),
            json!({}),
            Value::Object(after),
        )
        .await
        {
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        created(&json!({
            "id": user_id.to_string(),
            "email": email,
            "role": body.role,
            "status": "INVITED",
        }))
    })
}

/// `PATCH /internal/merchant/users` (`merchant.ts:3666`).
pub fn patch_user_by_body<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, scope, _) = match session_merchant(principal, &["user:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let body = match read_json_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        let (id, patch) = match parse_user_patch_body(body.as_ref(), true) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(id) = id.and_then(|value| Uuid::parse_str(&value).ok()) else {
            return error_response(request, user_not_found());
        };
        apply_user_patch(
            state,
            request,
            principal,
            merchant_id,
            scope.as_deref(),
            id,
            &patch,
        )
        .await
    })
}

/// `PATCH /internal/merchant/users/:id` (`merchant.ts:3676`).
pub fn patch_user_by_path<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, scope, _) = match session_merchant(principal, &["user:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let user_id = match id_from_path(request, 4, "USER_NOT_FOUND", "The user does not exist") {
            Ok(id) => id,
            Err(error) => return error_response(request, error),
        };
        let body = match read_json_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        let (_, patch) = match parse_user_patch_body(body.as_ref(), false) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        apply_user_patch(
            state,
            request,
            principal,
            merchant_id,
            scope.as_deref(),
            user_id,
            &patch,
        )
        .await
    })
}

async fn apply_user_patch(
    state: &AppState,
    request: &HttpRequest,
    principal: &Principal,
    merchant_id: Uuid,
    scope: Option<&[Uuid]>,
    user_id: Uuid,
    patch: &UserPatchBody,
) -> HttpResponse {
    let row = match sqlx::query(
        "SELECT id, role::text AS role, status::text AS status, authorities_map, app_scope_ids \
           FROM users WHERE id = $1 AND merchant_id = $2",
    )
    .bind(user_id)
    .bind(merchant_id)
    .fetch_optional(&state.pools.main)
    .await
    {
        Ok(row) => row,
        Err(error) => return error_response(request, database_error(error)),
    };
    let Some(row) = row else {
        return error_response(request, user_not_found());
    };
    if principal_user(principal) == Some(user_id) {
        return error_response(
            request,
            ApiError::new(
                403,
                "SELF_MODIFICATION_FORBIDDEN",
                "You cannot change your own account",
            ),
        );
    }
    let previous_role: String = row.get("role");
    let previous_status: String = row.get("status");
    let previous_authorities: Value = row.try_get("authorities_map").unwrap_or(Value::Null);
    let user_scope: Value = row.try_get("app_scope_ids").unwrap_or(Value::Null);
    if previous_role == "MERCHANT_ADMIN" && principal.role.as_deref() != Some("MERCHANT_ADMIN") {
        return error_response(
            request,
            ApiError::new(
                403,
                "ROLE_ESCALATION_FORBIDDEN",
                "Only a merchant administrator can change an administrator",
            ),
        );
    }
    if let Some(scope) = scope {
        if !user_scope_within(scope, &user_scope) {
            return error_response(
                request,
                ApiError::new(403, "APP_SCOPE_VIOLATION", APP_SCOPE_MESSAGE),
            );
        }
    }
    if let Some(authorities) = &patch.authorities {
        if let Err(error) = check_authority_grant(principal, authorities, patch.role.as_deref()) {
            return error_response(request, error);
        }
    } else if let Some(role) = patch.role.as_deref() {
        if let Err(error) = check_authority_grant(principal, &[], Some(role)) {
            return error_response(request, error);
        }
    }

    if let Some(requested_scope) = &patch.app_scope_ids {
        if let Err(error) =
            validate_app_scope_ids(&state.pools.main, merchant_id, scope, requested_scope).await
        {
            return error_response(request, error);
        }
    }

    let now = Utc::now().naive_utc();
    let next_role = patch.role.clone().unwrap_or_else(|| previous_role.clone());
    let next_status = patch
        .status
        .clone()
        .unwrap_or_else(|| previous_status.clone());
    let next_authorities = patch
        .authorities
        .as_ref()
        .map(|values| Value::Array(values.iter().cloned().map(Value::String).collect()))
        .unwrap_or_else(|| previous_authorities.clone());
    let next_app_scope = match &patch.app_scope_ids {
        Some(ids) => Value::Array(ids.iter().map(|id| Value::String(id.to_string())).collect()),
        None => user_scope.clone(),
    };

    let mut tx = match begin_merchant_tx(state, merchant_id).await {
        Ok(tx) => tx,
        Err(error) => return error_response(request, database_error(error)),
    };
    if let Err(error) = sqlx::query(
        "UPDATE users SET role = $2::\"UserRole\", status = $3::\"UserStatus\", \
                authorities_map = $4::jsonb, app_scope_ids = $5::jsonb, updated_at = $6 WHERE id = $1",
    )
    .bind(user_id)
    .bind(next_role.as_str())
    .bind(next_status.as_str())
    .bind(next_authorities.clone())
    .bind(next_app_scope.clone())
    .bind(now)
    .execute(&mut *tx)
    .await
    {
        return error_response(request, database_error(error));
    }
    let actor_id = principal_user(principal).unwrap_or(merchant_id);
    let actor = merchant_actor(principal, "MERCHANT_API", actor_id);
    if let Err(error) = write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "MERCHANT_USER_UPDATED",
        "USER",
        &user_id.to_string(),
        json!({
            "role": previous_role,
            "status": previous_status,
            "authoritiesMap": previous_authorities,
            "appScopeIds": user_scope,
        }),
        json!({
            "role": next_role.clone(),
            "status": next_status.clone(),
            "authoritiesMap": next_authorities,
            "appScopeIds": next_app_scope,
        }),
    )
    .await
    {
        return error_response(request, error);
    }
    if let Err(error) = tx.commit().await {
        return error_response(request, database_error(error));
    }
    json_ok(&json!({
        "id": user_id.to_string(),
        "role": next_role,
        "status": next_status,
    }))
}

// ---------------------------------------------------------------------------------------------
// POS terminals and screens
// ---------------------------------------------------------------------------------------------

/// Load a terminal of the caller's merchant; 404 for another merchant and 403 for another
/// application of a scoped user (`posTerminalInCallerScope`, `merchant.ts:3703`).
async fn pos_terminal_in_scope(
    state: &AppState,
    merchant_id: Uuid,
    terminal_id: Uuid,
    scope: Option<&[Uuid]>,
) -> Result<sqlx::postgres::PgRow, ApiError> {
    let row = sqlx::query(
        "SELECT t.id, t.status::text AS status, t.application_id \
           FROM pos_terminals t JOIN applications a ON a.id = t.application_id \
          WHERE t.id = $1 AND a.merchant_id = $2",
    )
    .bind(terminal_id)
    .bind(merchant_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?
    .ok_or_else(pos_terminal_not_found)?;
    assert_application_in_scope(scope, Some(row.get::<Uuid, _>("application_id")))?;
    Ok(row)
}

/// `POST /internal/merchant/pos/terminals` (`merchant.ts:3730`).
pub fn create_pos_terminal<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, scope, _) = match session_merchant(principal, &["pos:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let body = match read_json_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        let (application_id, name, location) = match parse_pos_create_body(body.as_ref()) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let application_id = match Uuid::parse_str(&application_id) {
            Ok(value) => value,
            Err(_) => return error_response(request, application_not_found()),
        };
        let application =
            match sqlx::query("SELECT id FROM applications WHERE id = $1 AND merchant_id = $2")
                .bind(application_id)
                .bind(merchant_id)
                .fetch_optional(&state.pools.main)
                .await
            {
                Ok(row) => row,
                Err(error) => return error_response(request, database_error(error)),
            };
        if application.is_none() {
            return error_response(request, application_not_found());
        }
        if let Err(error) = assert_application_in_scope(scope.as_deref(), Some(application_id)) {
            return error_response(request, error);
        }
        let terminal_id = pg_types::new_v7();
        let now = Utc::now().naive_utc();
        if let Err(error) = sqlx::query(
            "INSERT INTO pos_terminals (id, created_at, updated_at, application_id, name, location, status)
             VALUES ($1, $2, $2, $3, $4, $5, 'ACTIVE'::\"PosStatus\")",
        )
        .bind(terminal_id)
        .bind(now)
        .bind(application_id)
        .bind(name.as_str())
        .bind(location.as_deref())
        .execute(&state.pools.main)
        .await
        {
            return error_response(request, database_error(error));
        }
        created(&json!({
            "id": terminal_id.to_string(),
            "name": name,
            "status": "ACTIVE",
        }))
    })
}

fn parse_pos_create_body(
    body: Option<&Value>,
) -> Result<(String, String, Option<String>), ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(map, &["applicationId", "name", "location"], &mut issues);
    let application_id = required_string(map, "applicationId", &mut issues)
        .filter(|value| check_len(&mut issues, "applicationId", value, Some(1), Some(64)));
    let name = required_string(map, "name", &mut issues)
        .filter(|value| check_len(&mut issues, "name", value, Some(1), Some(120)));
    let location = optional_string(map, "location", false, &mut issues)
        .filter(|value| check_len(&mut issues, "location", value, None, Some(200)));
    if !issues.items.is_empty() {
        return Err(issues.into_error());
    }
    match (application_id, name) {
        (Some(application_id), Some(name)) => Ok((application_id, name, location)),
        _ => Err(issues.into_error()),
    }
}

/// `PATCH /internal/merchant/pos/terminals/:id` (`merchant.ts:3774`).
pub fn update_pos_terminal<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, scope, _) = match session_merchant(principal, &["pos:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let terminal_id = match id_from_path(
            request,
            5,
            "POS_TERMINAL_NOT_FOUND",
            "The POS terminal does not exist",
        ) {
            Ok(id) => id,
            Err(error) => return error_response(request, error),
        };
        let body = match read_json_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        let patch = match parse_pos_patch_body(body.as_ref()) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let row =
            match pos_terminal_in_scope(state, merchant_id, terminal_id, scope.as_deref()).await {
                Ok(row) => row,
                Err(error) => return error_response(request, error),
            };
        let current_status: String = row.get("status");
        if current_status == "BLOCKED"
            && patch
                .status
                .as_deref()
                .is_some_and(|status| status != "BLOCKED")
        {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "POS_TERMINAL_BLOCKED",
                    "A blocked terminal can only be reactivated by the platform",
                ),
            );
        }
        // S-SEC-12: a merchant may deactivate (or rename) its own terminal, but may not
        // silently reactivate an INACTIVE one; the reactivation goes through a staff checker
        // (`POS_TERMINAL` approval), exactly like the admin route. Sandbox stays self-service
        // because it holds no real traffic.
        if pos_reactivation_requires_approval(
            &current_status,
            patch.status.as_deref(),
            state.config.execution_plane.as_str(),
        ) {
            let Some(principal_ref) = principal else {
                return error_response(
                    request,
                    ApiError::new(
                        401,
                        "AUTH_REQUIRED",
                        "A bearer token is required for this endpoint",
                    ),
                );
            };
            let Some(requester) = principal_user(principal_ref) else {
                return error_response(
                    request,
                    ApiError::new(
                        403,
                        "MERCHANT_SESSION_REQUIRED",
                        "A merchant user session is required to request a reactivation",
                    ),
                );
            };
            let variants = crate::routes::admin_commerce::common::subject_variants("POS_TERMINAL");
            let pending = match sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM approval_requests \
                  WHERE subject_type = ANY($1::text[]) AND subject_id = $2 \
                    AND state::text IN ('DRAFT', 'PENDING_REVIEW') \
                  ORDER BY created_at DESC LIMIT 1",
            )
            .bind(&variants)
            .bind(terminal_id.to_string())
            .fetch_optional(&state.pools.main)
            .await
            {
                Ok(value) => value,
                Err(error) => return error_response(request, database_error(error)),
            };
            if let Some(pending) = pending {
                return error_response(
                    request,
                    ApiError::new(
                        409,
                        "POS_TERMINAL_APPROVAL_PENDING",
                        "A POS terminal change is already awaiting a checker",
                    )
                    .with_details(json!({ "approvalRequestId": pending.to_string() })),
                );
            }
            let now = Utc::now();
            let expires = now + chrono::Duration::days(7);
            let mut tx = match begin_merchant_tx(state, merchant_id).await {
                Ok(tx) => tx,
                Err(error) => return error_response(request, database_error(error)),
            };
            if patch.name.is_some() || patch.location.is_some() {
                if let Err(error) = sqlx::query(
                    "UPDATE pos_terminals SET name = COALESCE($2, name), \
                            location = CASE WHEN $3 THEN $4 ELSE location END, \
                            updated_at = $5 WHERE id = $1",
                )
                .bind(terminal_id)
                .bind(patch.name.as_deref())
                .bind(patch.location.is_some())
                .bind(patch.location.as_deref())
                .bind(now.naive_utc())
                .execute(&mut *tx)
                .await
                {
                    return error_response(request, database_error(error));
                }
            }
            let approval_id = match create_approval_on(
                &mut tx,
                requester,
                "POS_TERMINAL",
                &terminal_id.to_string(),
                json!({
                    "action": "POS_TERMINAL_REACTIVATE",
                    "fromStatus": "INACTIVE",
                    "toStatus": "ACTIVE",
                    "reason": "MERCHANT_REQUEST",
                    "requestedBy": requester.to_string(),
                    "requestedByChannel": "MERCHANT",
                }),
                Some("Merchant requested POS terminal reactivation"),
                "STANDARD",
                None,
                Some(expires),
                "PENDING_REVIEW",
            )
            .await
            {
                Ok(value) => value,
                Err(error) => return error_response(request, error),
            };
            let actor = merchant_actor(principal_ref, "MERCHANT_ADMIN", requester);
            if let Err(error) = write_audit_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "POS_TERMINAL_REACTIVATE_REQUESTED",
                "POS_TERMINAL",
                &terminal_id.to_string(),
                json!({ "status": "INACTIVE" }),
                json!({
                    "status": "INACTIVE",
                    "requestedStatus": "ACTIVE",
                    "approvalRequestId": approval_id,
                    "merchantId": merchant_id.to_string(),
                }),
            )
            .await
            {
                return error_response(request, error);
            }
            if let Err(error) = tx.commit().await {
                return error_response(request, database_error(error));
            }
            return json_response(
                StatusCode::ACCEPTED,
                &json!({
                    "status": "PENDING_REVIEW",
                    "approvalRequestId": approval_id.to_string(),
                }),
            );
        }
        let next_status = patch
            .status
            .clone()
            .unwrap_or_else(|| current_status.clone());
        let now = Utc::now().naive_utc();
        if let Err(error) = sqlx::query(
            "UPDATE pos_terminals SET name = COALESCE($2, name), \
                    location = CASE WHEN $3 THEN $4 ELSE location END, \
                    status = $5::\"PosStatus\", updated_at = $6 WHERE id = $1",
        )
        .bind(terminal_id)
        .bind(patch.name.as_deref())
        .bind(patch.location.is_some())
        .bind(patch.location.as_deref())
        .bind(next_status.as_str())
        .bind(now)
        .execute(&state.pools.main)
        .await
        {
            return error_response(request, database_error(error));
        }
        json_ok(&json!({
            "id": terminal_id.to_string(),
            "status": next_status,
        }))
    })
}

/// S-SEC-12: `INACTIVE -> ACTIVE` is a maker-checker request on the Live plane. A rename or a
/// deactivation stays immediate, and Sandbox (no real traffic) keeps self-service reactivation.
fn pos_reactivation_requires_approval(current: &str, requested: Option<&str>, plane: &str) -> bool {
    current == "INACTIVE" && requested == Some("ACTIVE") && plane != "SANDBOX"
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct PosPatchBody {
    name: Option<String>,
    location: Option<String>,
    status: Option<String>,
}

fn parse_pos_patch_body(body: Option<&Value>) -> Result<PosPatchBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(map, &["name", "location", "status"], &mut issues);
    let name = optional_string(map, "name", false, &mut issues)
        .filter(|value| check_len(&mut issues, "name", value, Some(1), Some(120)));
    let location = optional_string(map, "location", false, &mut issues)
        .filter(|value| check_len(&mut issues, "location", value, None, Some(200)));
    let status = match map.get("status") {
        None => None,
        Some(_) => enum_field(
            map,
            "status",
            &["ACTIVE", "INACTIVE", "BLOCKED"],
            None,
            &mut issues,
        ),
    };
    if !issues.items.is_empty() {
        return Err(issues.into_error());
    }
    Ok(PosPatchBody {
        name,
        location,
        status,
    })
}

/// `POST /internal/merchant/pos/terminals/:id/screens` (`merchant.ts:3801`).
pub fn create_pos_screen<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, scope, _) = match session_merchant(principal, &["pos:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let terminal_id = match id_from_path(
            request,
            5,
            "POS_TERMINAL_NOT_FOUND",
            "The POS terminal does not exist",
        ) {
            Ok(id) => id,
            Err(error) => return error_response(request, error),
        };
        let row =
            match pos_terminal_in_scope(state, merchant_id, terminal_id, scope.as_deref()).await {
                Ok(row) => row,
                Err(error) => return error_response(request, error),
            };
        let status: String = row.get("status");
        if let Err(error) = assert_pos_terminal_active(Some(status.as_str())) {
            return error_response(request, error);
        }
        let screen_code = format!("scr_{}", pg_domain_auth::b64url::encode(&random_bytes(9)));
        let auth_token = pg_domain_auth::b64url::encode(&random_bytes(24));
        let auth_token_hash = pg_crypto::sha256_hex(auth_token.as_bytes());
        let realtime_room_id = format!("room_{}", hex_lower(&random_bytes(8)));
        let screen_id = pg_types::new_v7();
        let now = Utc::now().naive_utc();
        if let Err(error) = sqlx::query(
            "INSERT INTO pos_screens (id, created_at, updated_at, pos_id, screen_code, \
                                      auth_token_hash, realtime_room_id, last_active_at)
             VALUES ($1, $2, $2, $3, $4, $5, $6, $2)",
        )
        .bind(screen_id)
        .bind(now)
        .bind(terminal_id)
        .bind(screen_code.as_str())
        .bind(auth_token_hash)
        .bind(realtime_room_id.as_str())
        .execute(&state.pools.main)
        .await
        {
            return error_response(request, database_error(error));
        }
        created(&json!({
            "id": screen_id.to_string(),
            "screenCode": screen_code,
            "realtimeRoomId": realtime_room_id,
            "authToken": auth_token,
        }))
    })
}

// ---------------------------------------------------------------------------------------------
// Outbound webhooks (AUTO-34)
// ---------------------------------------------------------------------------------------------

/// `checkEventTypes` (`WebhookEndpointService.ts:82`): de-duplicated, order preserved.
fn check_event_types(types: &[String]) -> Result<Vec<String>, ApiError> {
    let mut out: Vec<String> = Vec::new();
    let mut unknown: Vec<&str> = Vec::new();
    for value in types {
        if !WEBHOOK_EVENT_TYPES.contains(&value.as_str()) && !unknown.contains(&value.as_str()) {
            unknown.push(value.as_str());
        } else if !out.contains(value) {
            out.push(value.clone());
        }
    }
    if !unknown.is_empty() {
        return Err(ApiError::new(
            422,
            "WEBHOOK_EVENT_TYPE_UNKNOWN",
            format!("Unknown event type(s): {}", unknown.join(", ")),
        )
        .with_details(json!({ "allowed": WEBHOOK_EVENT_TYPES })));
    }
    Ok(out)
}

/// `checkUrl` (`WebhookEndpointService.ts:64`): HTTPS/public only (a development opt-in relaxes
/// both); a name that does not resolve yet is accepted (delivery retries later), a private answer
/// is refused. Mirrors `validateWebhookUrl` + `resolvePinnedAddress` (`lib/webhooks/egress.ts`).
async fn check_webhook_url(url: &str) -> Result<String, ApiError> {
    let allow_insecure = env_bool("MERCHANT_WEBHOOK_ALLOW_INSECURE", false);
    let (parsed, host) = validate_webhook_url(url, allow_insecure)?;
    if let Err(error) = resolve_webhook_host(&host, allow_insecure).await {
        // A DNS failure is retryable: the endpoint may not resolve yet.
        if error.code != "WEBHOOK_DNS_FAILURE" {
            return Err(error);
        }
    }
    Ok(parsed.to_string())
}

/// The URL/host syntax check of `validateWebhookUrl` (no DNS).
fn validate_webhook_url(value: &str, allow_insecure: bool) -> Result<(url::Url, String), ApiError> {
    let fail = |code: &str, message: &str| -> ApiError {
        ApiError::new(422, format!("WEBHOOK_{code}"), message)
    };
    if value.is_empty() || js_len(value) > 2_000 {
        return Err(fail("INVALID_URL", "The URL is empty or too long"));
    }
    if value
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(fail(
            "INVALID_URL",
            "The URL contains whitespace or control characters",
        ));
    }
    let parsed = url::Url::parse(value).map_err(|_| fail("INVALID_URL", "The URL is not valid"))?;
    let scheme = parsed.scheme();
    if scheme != "https" && !(allow_insecure && scheme == "http") {
        return Err(fail("INSECURE_URL", "Only HTTPS endpoints are allowed"));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(fail("URL_USERINFO", "URL credentials are not allowed"));
    }
    if parsed.fragment().is_some() {
        return Err(fail("URL_FRAGMENT", "URL fragments are not allowed"));
    }
    let host = pg_egress::normalize_host(parsed.host_str().unwrap_or_default());
    if pg_egress::is_local_host_name(&host) && !allow_insecure {
        return Err(fail("PRIVATE_HOST", "Local host names are not allowed"));
    }
    let literal = host.parse::<std::net::IpAddr>().ok();
    if !allow_insecure && literal.is_some_and(|address| !pg_egress::is_public_ip(address)) {
        return Err(fail(
            "PRIVATE_HOST",
            "Private, loopback and link-local addresses are not allowed",
        ));
    }
    Ok((parsed, host))
}

/// `resolvePinnedAddress`: resolve once; every answer must be public unless the development opt-in
/// is on.
async fn resolve_webhook_host(host: &str, allow_insecure: bool) -> Result<(), ApiError> {
    let addresses: Vec<std::net::IpAddr> = match host.parse::<std::net::IpAddr>() {
        Ok(address) => vec![address],
        Err(_) => match tokio::net::lookup_host((host, 0_u16)).await {
            Ok(entries) => entries.map(|entry| entry.ip()).collect(),
            Err(_) => {
                return Err(ApiError::new(
                    422,
                    "WEBHOOK_DNS_FAILURE",
                    format!("The host {host} did not resolve"),
                ))
            }
        },
    };
    if addresses.is_empty() {
        return Err(ApiError::new(
            422,
            "WEBHOOK_DNS_FAILURE",
            format!("The host {host} did not resolve"),
        ));
    }
    if !allow_insecure
        && addresses
            .iter()
            .any(|address| !pg_egress::is_public_ip(*address))
    {
        return Err(ApiError::new(
            422,
            "WEBHOOK_PRIVATE_HOST",
            format!("The host {host} resolves to a non-public address"),
        ));
    }
    Ok(())
}

fn webhook_secret() -> String {
    pg_crypto::webhooks::standard_webhook_secret()
}

/// `serializeWebhookBody` key order: `id`, `type`, `created`, `data`.
fn webhook_test_body(event_id: &str, created: &str) -> String {
    let mut envelope = Map::new();
    envelope.insert("id".to_owned(), Value::String(event_id.to_owned()));
    envelope.insert(
        "type".to_owned(),
        Value::String(WEBHOOK_TEST_EVENT.to_owned()),
    );
    envelope.insert("created".to_owned(), Value::String(created.to_owned()));
    envelope.insert(
        "data".to_owned(),
        json!({ "message": "This is a test event from the payment gateway." }),
    );
    Value::Object(envelope).to_string()
}

/// The parsed webhook create body.
#[derive(Debug, Clone, PartialEq, Eq)]
struct WebhookCreateBody {
    url: String,
    event_types: Vec<String>,
    description: Option<String>,
    application_id: Uuid,
}

fn parse_webhook_create_body(body: Option<&Value>) -> Result<WebhookCreateBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(
        map,
        &["url", "eventTypes", "description", "applicationId"],
        &mut issues,
    );
    let url = required_string(map, "url", &mut issues)
        .filter(|value| check_len(&mut issues, "url", value, Some(1), Some(2000)));
    let event_types =
        optional_string_list(map, "eventTypes", Some(32), Some(1), Some(64), &mut issues);
    let description = optional_string(map, "description", true, &mut issues)
        .filter(|value| check_len(&mut issues, "description", value, None, Some(200)));
    let application_id =
        required_string(map, "applicationId", &mut issues).and_then(|value| match Uuid::parse_str(
            &value,
        ) {
            Ok(id) => Some(id),
            Err(_) => {
                issues.at(&["applicationId"], "invalid_format", "Invalid UUID");
                None
            }
        });
    if !issues.items.is_empty() {
        return Err(issues.into_error());
    }
    match (url, application_id) {
        (Some(url), Some(application_id)) => Ok(WebhookCreateBody {
            url,
            event_types: event_types.unwrap_or_default(),
            description,
            application_id,
        }),
        _ => Err(issues.into_error()),
    }
}

/// The parsed webhook patch body (`webhookEndpointBody.partial()` + `enabled`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct WebhookPatchBody {
    url: Option<String>,
    event_types: Option<Vec<String>>,
    description: Option<Option<String>>,
    enabled: Option<bool>,
}

fn parse_webhook_patch_body(body: Option<&Value>) -> Result<WebhookPatchBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(
        map,
        &["url", "eventTypes", "description", "enabled"],
        &mut issues,
    );
    let url = optional_string(map, "url", false, &mut issues)
        .filter(|value| check_len(&mut issues, "url", value, Some(1), Some(2000)));
    let event_types =
        optional_string_list(map, "eventTypes", Some(32), Some(1), Some(64), &mut issues);
    let description = if map.contains_key("description") {
        Some(
            optional_string(map, "description", true, &mut issues)
                .filter(|value| check_len(&mut issues, "description", value, None, Some(200))),
        )
    } else {
        None
    };
    let enabled = optional_bool(map, "enabled", &mut issues);
    if !issues.items.is_empty() {
        return Err(issues.into_error());
    }
    Ok(WebhookPatchBody {
        url,
        event_types,
        description,
        enabled,
    })
}

/// `WebhookEndpointService.create` (`:140`).
pub fn create_webhook_endpoint<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    create_webhook_endpoint_impl(state, request, principal, payload, false)
}

pub(crate) fn create_webhook_endpoint_for_principal<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    create_webhook_endpoint_impl(state, request, principal, payload, true)
}

fn create_webhook_endpoint_impl<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
    allow_api_token: bool,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let auth = if allow_api_token {
            principal_merchant(principal, &["application:manage", "webhook:manage"])
        } else {
            session_merchant(principal, &["application:manage", "webhook:manage"])
        };
        let (merchant_id, scope, _) = match auth {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let body = match read_json_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        let body = match parse_webhook_create_body(body.as_ref()) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        if let Err(error) = assert_application_in_scope(scope.as_deref(), Some(body.application_id))
        {
            return error_response(request, error);
        }
        let application =
            match sqlx::query("SELECT id FROM applications WHERE id = $1 AND merchant_id = $2")
                .bind(body.application_id)
                .bind(merchant_id)
                .fetch_optional(&state.pools.main)
                .await
            {
                Ok(row) => row,
                Err(error) => return error_response(request, database_error(error)),
            };
        if application.is_none() {
            return error_response(request, application_not_found());
        }
        let url = match check_webhook_url(&body.url).await {
            Ok(url) => url,
            Err(error) => return error_response(request, error),
        };
        let event_types = match check_event_types(&body.event_types) {
            Ok(types) => types,
            Err(error) => return error_response(request, error),
        };
        let existing: i64 = match sqlx::query_scalar(
            "SELECT count(*) FROM merchant_webhook_endpoints WHERE application_id = $1",
        )
        .bind(body.application_id)
        .fetch_one(&state.pools.main)
        .await
        {
            Ok(count) => count,
            Err(error) => return error_response(request, database_error(error)),
        };
        if existing >= WEBHOOK_ENDPOINTS_PER_APPLICATION {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "WEBHOOK_ENDPOINT_LIMIT",
                    format!(
                        "An application can have at most {WEBHOOK_ENDPOINTS_PER_APPLICATION} webhook endpoints"
                    ),
                ),
            );
        }
        let secret = webhook_secret();
        let sealed = match vault().encrypt_secret(&secret, WEBHOOK_SECRET_KEY_ID) {
            Ok(value) => value,
            Err(_) => return error_response(request, ApiError::server_error()),
        };
        let endpoint_id = pg_types::new_v7();
        let now = Utc::now();
        let event_types_json =
            Value::Array(event_types.iter().cloned().map(Value::String).collect());
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        if let Err(error) = sqlx::query(
            "INSERT INTO merchant_webhook_endpoints (id, created_at, updated_at, merchant_id, \
                                                     application_id, url, description, event_types, \
                                                     status, secret_ciphertext)
             VALUES ($1, $2, $2, $3, $4, $5, $6, $7::jsonb, 'ACTIVE', $8)",
        )
        .bind(endpoint_id)
        .bind(now.naive_utc())
        .bind(merchant_id)
        .bind(body.application_id)
        .bind(url.as_str())
        .bind(body.description.as_deref())
        .bind(event_types_json)
        .bind(sealed)
        .execute(&mut *tx)
        .await
        {
            return error_response(request, database_error(error));
        }
        let actor = webhook_actor(principal, endpoint_id);
        if let Err(error) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "MERCHANT_WEBHOOK_ENDPOINT_CREATED",
            "MERCHANT_WEBHOOK_ENDPOINT",
            &endpoint_id.to_string(),
            json!({}),
            json!({
                "applicationId": body.application_id.to_string(),
                "url": url,
                "eventTypes": event_types,
            }),
        )
        .await
        {
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        let endpoint = match load_endpoint(&state.pools.main, merchant_id, endpoint_id).await {
            Ok(row) => endpoint_view(&row, now),
            Err(error) => return error_response(request, error),
        };
        json_no_store(
            StatusCode::CREATED,
            &json!({ "endpoint": endpoint, "secret": secret }),
        )
    })
}

/// `WebhookEndpointService.update` (`:171`).
pub fn update_webhook_endpoint<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    update_webhook_endpoint_impl(state, request, principal, payload, false)
}

/// `PATCH /internal/merchant/external/webhooks/endpoints/:id`: the same update for a session or
/// an API token holding `webhook:manage`/`application:manage` (token application scope applies).
pub(crate) fn update_webhook_endpoint_for_principal<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    update_webhook_endpoint_impl(state, request, principal, payload, true)
}

fn update_webhook_endpoint_impl<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
    allow_api_token: bool,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let auth = if allow_api_token {
            principal_merchant(principal, &["application:manage", "webhook:manage"])
        } else {
            session_merchant(principal, &["application:manage"])
        };
        let (merchant_id, scope, _) = match auth {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let id_index = if allow_api_token { 6 } else { 5 };
        let endpoint_id = match uuid_param(request, id_index) {
            Ok(id) => id,
            Err(error) => return error_response(request, error),
        };
        let body = match read_json_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return error_response(request, error),
        };
        let patch = match parse_webhook_patch_body(body.as_ref()) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let row = match require_endpoint_in_scope(
            &state.pools.main,
            merchant_id,
            endpoint_id,
            scope.as_deref(),
        )
        .await
        {
            Ok(row) => row,
            Err(error) => return error_response(request, error),
        };
        let now = Utc::now();
        let current_url: String = row.get("url");
        let current_event_types: Value = row
            .try_get("event_types")
            .unwrap_or_else(|_| Value::Array(Vec::new()));
        let current_description: Option<String> = row.try_get("description").unwrap_or(None);
        let current_status: String = row.get("status");
        let current_disabled_reason: Option<String> =
            row.try_get("disabled_reason").unwrap_or(None);
        let current_disabled_at: Option<NaiveDateTime> = row.try_get("disabled_at").unwrap_or(None);
        let current_failing_since: Option<NaiveDateTime> =
            row.try_get("failing_since").unwrap_or(None);

        let url = match &patch.url {
            Some(url) => match check_webhook_url(url).await {
                Ok(url) => url,
                Err(error) => return error_response(request, error),
            },
            None => current_url,
        };
        let event_types = match &patch.event_types {
            Some(types) => match check_event_types(types) {
                Ok(types) => types,
                Err(error) => return error_response(request, error),
            },
            None => current_event_types
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        };
        let description = match &patch.description {
            Some(value) => value.clone(),
            None => current_description,
        };
        let mut status = current_status.clone();
        let mut disabled_reason = current_disabled_reason;
        let mut disabled_at = current_disabled_at;
        let mut failing_since = current_failing_since;
        match patch.enabled {
            Some(true) if status != "ACTIVE" => {
                status = "ACTIVE".to_owned();
                disabled_reason = None;
                disabled_at = None;
                failing_since = None;
            }
            Some(false) if status == "ACTIVE" => {
                status = "DISABLED".to_owned();
                disabled_reason = Some("DISABLED_BY_MERCHANT".to_owned());
                disabled_at = Some(now.naive_utc());
            }
            _ => {}
        }

        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        if let Err(error) = sqlx::query(
            "UPDATE merchant_webhook_endpoints SET url = $2, description = $3, \
                    event_types = $4::jsonb, status = $5, disabled_reason = $6, \
                    disabled_at = $7, failing_since = $8, updated_at = $9 WHERE id = $1",
        )
        .bind(endpoint_id)
        .bind(url.as_str())
        .bind(description.as_deref())
        .bind(Value::Array(
            event_types.iter().cloned().map(Value::String).collect(),
        ))
        .bind(status.as_str())
        .bind(disabled_reason.as_deref())
        .bind(disabled_at)
        .bind(failing_since)
        .bind(now.naive_utc())
        .execute(&mut *tx)
        .await
        {
            return error_response(request, database_error(error));
        }
        if status != "ACTIVE" && current_status == "ACTIVE" {
            // Pending deliveries of a disabled endpoint wait parked until it is re-enabled.
            if let Err(error) = sqlx::query(
                "UPDATE merchant_webhook_deliveries SET status = 'PARKED', parked_at = $2, \
                        park_reason = 'ENDPOINT_DISABLED', next_attempt_at = NULL, updated_at = $2 \
                  WHERE endpoint_id = $1 AND status = 'PENDING'",
            )
            .bind(endpoint_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            {
                return error_response(request, database_error(error));
            }
        }
        let actor = webhook_actor(principal, endpoint_id);
        if let Err(error) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "MERCHANT_WEBHOOK_ENDPOINT_UPDATED",
            "MERCHANT_WEBHOOK_ENDPOINT",
            &endpoint_id.to_string(),
            json!({}),
            json!({ "url": url, "eventTypes": event_types, "status": status }),
        )
        .await
        {
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        let endpoint = match load_endpoint(&state.pools.main, merchant_id, endpoint_id).await {
            Ok(row) => endpoint_view(&row, now),
            Err(error) => return error_response(request, error),
        };
        json_ok(&endpoint)
    })
}

/// `WebhookEndpointService.rotateSecret` (`:215`).
pub fn rotate_webhook_secret<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, scope, _) = match session_merchant(principal, &["application:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let endpoint_id = match uuid_param(request, 5) {
            Ok(id) => id,
            Err(error) => return error_response(request, error),
        };
        let row = match require_endpoint_in_scope(
            &state.pools.main,
            merchant_id,
            endpoint_id,
            scope.as_deref(),
        )
        .await
        {
            Ok(row) => row,
            Err(error) => return error_response(request, error),
        };
        let had_previous = row
            .try_get::<Option<String>, _>("previous_secret_ciphertext")
            .unwrap_or(None)
            .is_some();
        let secret = webhook_secret();
        let sealed = match vault().encrypt_secret(&secret, WEBHOOK_SECRET_KEY_ID) {
            Ok(value) => value,
            Err(_) => return error_response(request, ApiError::server_error()),
        };
        let overlap_hours = env_i64(
            "MERCHANT_WEBHOOK_ROTATION_OVERLAP_HOURS",
            WEBHOOK_ROTATION_OVERLAP_HOURS_DEFAULT,
        )
        .clamp(1, 720);
        let now = Utc::now();
        let previous_expires = now + chrono::Duration::hours(overlap_hours);
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        if let Err(error) = sqlx::query(
            "UPDATE merchant_webhook_endpoints SET previous_secret_ciphertext = secret_ciphertext, \
                    previous_secret_expires_at = $2, secret_ciphertext = $3, \
                    secret_rotated_at = $4, updated_at = $4 WHERE id = $1",
        )
        .bind(endpoint_id)
        .bind(previous_expires.naive_utc())
        .bind(sealed)
        .bind(now.naive_utc())
        .execute(&mut *tx)
        .await
        {
            return error_response(request, database_error(error));
        }
        let actor = webhook_actor(principal, endpoint_id);
        if let Err(error) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "MERCHANT_WEBHOOK_SECRET_ROTATED",
            "MERCHANT_WEBHOOK_ENDPOINT",
            &endpoint_id.to_string(),
            json!({}),
            json!({ "overlapHours": overlap_hours, "hadPrevious": had_previous }),
        )
        .await
        {
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        let endpoint = match load_endpoint(&state.pools.main, merchant_id, endpoint_id).await {
            Ok(row) => endpoint_view(&row, now),
            Err(error) => return error_response(request, error),
        };
        json_no_store(
            StatusCode::OK,
            &json!({ "endpoint": endpoint, "secret": secret }),
        )
    })
}

/// `WebhookEndpointService.sendTest` (`:291`): queue a `webhook.test` delivery row.
pub fn send_webhook_test<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let (merchant_id, scope, _) = match session_merchant(principal, &["application:manage"]) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let endpoint_id = match uuid_param(request, 5) {
            Ok(id) => id,
            Err(error) => return error_response(request, error),
        };
        let row = match require_endpoint_in_scope(
            &state.pools.main,
            merchant_id,
            endpoint_id,
            scope.as_deref(),
        )
        .await
        {
            Ok(row) => row,
            Err(error) => return error_response(request, error),
        };
        let status: String = row.get("status");
        if status != "ACTIVE" {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "WEBHOOK_ENDPOINT_DISABLED",
                    "Enable the endpoint before sending a test event",
                ),
            );
        }
        let now = Utc::now();
        let event_id = format!("evt_test_{}", Uuid::new_v4());
        let body = webhook_test_body(&event_id, &iso_now(now));
        let delivery_id = pg_types::new_v7();
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        if let Err(error) = sqlx::query(
            "INSERT INTO merchant_webhook_deliveries (id, created_at, updated_at, endpoint_id, \
                                                      merchant_id, event_id, event_type, body, \
                                                      status, attempts, next_attempt_at)
             VALUES ($1, $2, $2, $3, $4, $5, $6, $7, 'PENDING', 0, $2)",
        )
        .bind(delivery_id)
        .bind(now.naive_utc())
        .bind(endpoint_id)
        .bind(merchant_id)
        .bind(event_id.as_str())
        .bind(WEBHOOK_TEST_EVENT)
        .bind(body)
        .execute(&mut *tx)
        .await
        {
            return error_response(request, database_error(error));
        }
        let actor = webhook_actor(principal, endpoint_id);
        if let Err(error) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "MERCHANT_WEBHOOK_TEST_SENT",
            "MERCHANT_WEBHOOK_ENDPOINT",
            &endpoint_id.to_string(),
            json!({}),
            json!({
                "deliveryId": delivery_id.to_string(),
                "eventId": event_id.clone(),
            }),
        )
        .await
        {
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        json_response(
            StatusCode::ACCEPTED,
            &json!({ "deliveryId": delivery_id.to_string(), "eventId": event_id }),
        )
    })
}

/// `WebhookEndpointService.redeliver` (`:266`).
pub fn redeliver_webhook<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    redeliver_webhook_impl(state, request, principal, payload, 5, false)
}

pub(crate) fn redeliver_webhook_for_principal<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
    delivery_segment_idx: usize,
) -> HandlerFuture<'a> {
    redeliver_webhook_impl(
        state,
        request,
        principal,
        payload,
        delivery_segment_idx,
        true,
    )
}

fn redeliver_webhook_impl<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
    delivery_segment_idx: usize,
    allow_api_token: bool,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let auth = if allow_api_token {
            principal_merchant(principal, &["application:manage", "webhook:manage"])
        } else {
            session_merchant(principal, &["application:manage", "webhook:manage"])
        };
        let (merchant_id, scope, _) = match auth {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let Some(principal) = principal else {
            return error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let delivery_id = match uuid_param(request, delivery_segment_idx) {
            Ok(id) => id,
            Err(error) => return error_response(request, error),
        };
        let delivery = match sqlx::query(
            "SELECT id, endpoint_id, status FROM merchant_webhook_deliveries \
              WHERE id = $1 AND merchant_id = $2",
        )
        .bind(delivery_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        {
            Ok(row) => row,
            Err(error) => return error_response(request, database_error(error)),
        };
        let Some(delivery) = delivery else {
            return error_response(request, webhook_delivery_not_found());
        };
        let endpoint_id: Uuid = delivery.get("endpoint_id");
        let delivery_status: String = delivery.get("status");
        let endpoint = match require_endpoint_in_scope(
            &state.pools.main,
            merchant_id,
            endpoint_id,
            scope.as_deref(),
        )
        .await
        {
            Ok(row) => row,
            Err(error) => return error_response(request, error),
        };
        let endpoint_status: String = endpoint.get("status");
        if endpoint_status != "ACTIVE" {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "WEBHOOK_ENDPOINT_DISABLED",
                    "Enable the endpoint before redelivering",
                ),
            );
        }
        if delivery_status == "PENDING" {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "WEBHOOK_DELIVERY_PENDING",
                    "The delivery is already queued",
                ),
            );
        }
        let now = Utc::now().naive_utc();
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        if let Err(error) = sqlx::query(
            "UPDATE merchant_webhook_deliveries SET status = 'PENDING', attempts = 0, \
                    next_attempt_at = $2, parked_at = NULL, park_reason = NULL, \
                    delivered_at = NULL, updated_at = $2 \
              WHERE id = $1 AND status <> 'PENDING'",
        )
        .bind(delivery_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        {
            return error_response(request, database_error(error));
        }
        let actor = webhook_actor(principal, endpoint_id);
        if let Err(error) = write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "MERCHANT_WEBHOOK_REDELIVERED",
            "MERCHANT_WEBHOOK_ENDPOINT",
            &endpoint_id.to_string(),
            json!({}),
            json!({ "deliveryId": delivery_id.to_string() }),
        )
        .await
        {
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        json_response(
            StatusCode::ACCEPTED,
            &json!({ "id": delivery_id.to_string(), "status": "PENDING" }),
        )
    })
}

// `Principal::as_merchant_principal` keeps the authority checks tied to the crate type.

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn token_ip_batch_preserves_order_and_handles_empty_input() {
        let Ok(url) = std::env::var("PG_TEST_DATABASE_URL") else {
            eprintln!("SKIP: PG_TEST_DATABASE_URL not set");
            return;
        };
        let pool = sqlx::PgPool::connect(&url).await.expect("test database");
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("CREATE TEMP TABLE access_token_ips (LIKE public.access_token_ips INCLUDING INDEXES) ON COMMIT DROP")
            .execute(&mut *tx)
            .await
            .unwrap();
        let token = Uuid::new_v4();
        let now = Utc::now().naive_utc();
        let cidrs = vec!["203.0.113.0/24".to_owned(), "2001:db8::/32".to_owned()];
        insert_token_ips(&mut tx, token, &[], now).await.unwrap();
        insert_token_ips(&mut tx, token, &cidrs, now).await.unwrap();
        let stored: Vec<String> = sqlx::query_scalar(
            "SELECT cidr FROM access_token_ips WHERE token_id = $1 ORDER BY created_at, id",
        )
        .bind(token)
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(stored, cidrs);
        tx.rollback().await.unwrap();
    }

    #[test]
    fn cidr_schema_accepts_ips_and_ranges_only() {
        assert!(is_cidr("203.0.113.9"));
        assert!(is_cidr("203.0.113.0/24"));
        assert!(is_cidr("::1"));
        assert!(is_cidr("2001:db8::/32"));
        assert!(is_cidr("::/0"));
        assert!(is_cidr("10.0.0.0/00"));
        assert!(!is_cidr("not-an-ip"));
        assert!(!is_cidr("10.0.0.0/"));
        assert!(!is_cidr("10.0.0.0/129"));
        assert!(!is_cidr("10.0.0.0/abc"));
        // TS destructures the first two `/` segments and ignores the rest.
        assert!(is_cidr("10.0.0.0/1/2"));
    }

    #[test]
    fn pos_reactivation_goes_through_an_approval_on_the_live_plane_only() {
        // S-SEC-12: the merchant may deactivate or rename immediately, but INACTIVE -> ACTIVE
        // is a POS_TERMINAL approval on Live.
        assert!(pos_reactivation_requires_approval(
            "INACTIVE",
            Some("ACTIVE"),
            "LIVE"
        ));
        assert!(!pos_reactivation_requires_approval(
            "INACTIVE",
            Some("ACTIVE"),
            "SANDBOX"
        ));
        // Everything else stays an immediate update.
        assert!(!pos_reactivation_requires_approval(
            "ACTIVE",
            Some("ACTIVE"),
            "LIVE"
        ));
        assert!(!pos_reactivation_requires_approval(
            "ACTIVE",
            Some("INACTIVE"),
            "LIVE"
        ));
        assert!(!pos_reactivation_requires_approval(
            "INACTIVE",
            Some("INACTIVE"),
            "LIVE"
        ));
        assert!(!pos_reactivation_requires_approval(
            "INACTIVE", None, "LIVE"
        ));
        assert!(!pos_reactivation_requires_approval(
            "INACTIVE",
            Some("BLOCKED"),
            "LIVE"
        ));
        // A BLOCKED terminal is refused before this predicate (staff-only status).
        assert!(!pos_reactivation_requires_approval(
            "BLOCKED",
            Some("ACTIVE"),
            "LIVE"
        ));

        // The pending lookup uses the same three spellings `approvalSubjectTypeVariants` emits,
        // so a staff-created `PosTerminal` request also blocks a duplicate merchant request.
        let variants = crate::routes::admin_commerce::common::subject_variants("POS_TERMINAL");
        assert!(variants.contains(&"POS_TERMINAL".to_owned()));
        assert!(variants.contains(&"PosTerminal".to_owned()));
        assert!(variants.contains(&"pos_terminal".to_owned()));
    }

    #[test]
    fn phone_and_email_follow_the_ts_transforms() {
        assert_eq!(normalize_phone("+218 91-123 45.67"), "+218911234567");
        assert_eq!(normalize_phone("21891 1234567"), "0911234567");
        assert_eq!(normalize_phone("0911234567"), "0911234567");
        assert_eq!(normalize_email("  User@Example.COM "), "user@example.com");
    }

    #[test]
    fn user_scope_requires_every_id_inside_the_manager_scope() {
        let in_scope = Uuid::parse_str("11111111-1111-4111-8111-111111111111").expect("uuid");
        let other = Uuid::parse_str("22222222-2222-4222-8222-222222222222").expect("uuid");
        let scope = vec![in_scope];
        assert!(user_scope_within(&scope, &json!([in_scope.to_string()])));
        assert!(!user_scope_within(&scope, &json!([])));
        assert!(!user_scope_within(
            &scope,
            &json!([in_scope.to_string(), other.to_string()])
        ));
        assert!(!user_scope_within(&scope, &Value::Null));
        assert!(!user_scope_within(&scope, &json!([other.to_string()])));
    }

    #[test]
    fn generated_token_shape_and_hash() {
        let token = generate_api_token(pg_domain_auth::api_token::ExecutionPlane::Live);
        assert!(token.starts_with("pg_live_"));
        assert_eq!(token.len(), "pg_live_".len() + 43);
        assert_eq!(hash_access_token(&token).len(), 64);
        let sandbox = generate_api_token(pg_domain_auth::api_token::ExecutionPlane::Sandbox);
        assert!(sandbox.starts_with("pg_test_"));
        let last_four: String = sandbox
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<char>>()
            .into_iter()
            .rev()
            .collect();
        assert_eq!(last_four.len(), 4);
        assert!(sandbox.ends_with(&last_four));
    }

    #[test]
    fn webhook_secret_has_the_standard_webhooks_shape() {
        let secret = webhook_secret();
        assert!(secret.starts_with("whsec_"));
        // 32 random bytes, padded standard base64 = 44 characters.
        let encoded = secret.trim_start_matches("whsec_");
        assert_eq!(encoded.len(), 44);
        assert!(encoded
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=')));
        assert!(secret.len() < 128);
    }

    #[test]
    fn event_filters_deduplicate_and_reject_unknown_types() {
        assert_eq!(
            check_event_types(&[
                "payment.succeeded".to_owned(),
                "payment.succeeded".to_owned(),
                "dispute.opened".to_owned()
            ])
            .expect("filter"),
            vec!["payment.succeeded".to_owned(), "dispute.opened".to_owned()]
        );
        let error = check_event_types(&["webhook.test".to_owned()]).expect_err("test event");
        assert_eq!(error.status, 422);
        assert_eq!(error.code, "WEBHOOK_EVENT_TYPE_UNKNOWN");
        assert!(error.message.contains("webhook.test"));
    }

    #[test]
    fn webhook_test_body_key_order_is_the_ts_one() {
        let body = webhook_test_body("evt_test_1", "2026-01-01T00:00:00.000Z");
        assert_eq!(
            body,
            "{\"id\":\"evt_test_1\",\"type\":\"webhook.test\",\"created\":\"2026-01-01T00:00:00.000Z\",\"data\":{\"message\":\"This is a test event from the payment gateway.\"}}"
        );
    }

    #[test]
    fn expiry_window_is_two_years() {
        let now = Utc::now();
        let maximum = now + chrono::Duration::days(2 * 365);
        assert_eq!((maximum - now).num_days(), 730);
        assert!(is_datetime(&iso_now(now)));
        assert!(!is_datetime("2026-01-01 00:00:00"));
    }

    #[test]
    fn email_validation_rejects_obvious_noise() {
        assert!(is_email("merchant@example.com"));
        assert!(!is_email("merchant"));
        assert!(!is_email("merchant@"));
        assert!(!is_email("@example.com"));
        assert!(!is_email("merchant@example"));
        assert!(!is_email("mer chant@example.com"));
        assert!(!is_email("a@b@example.com"));
    }

    #[test]
    fn plain_entries_reads_non_secret_values_and_skips_malformed_rows() {
        let entries = json!([
            { "key": "MID", "type": "HEADER", "value": "123", "isSecret": false },
            { "key": "ignored" },
            { "key": "TID", "value": "456", "isSecret": false }
        ]);
        let parsed = plain_entries(&entries).expect("entries");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].key, "MID");
        assert_eq!(parsed[0].value, "123");
        assert_eq!(parsed[1].key, "TID");
        assert_eq!(parsed[1].value, "456");
    }

    #[test]
    fn auth_config_spreads_the_refresh_overrides_last() {
        let config = gateway_auth_config("API_KEY", "HEADER", &json!({ "header_name": "X-Key" }))
            .expect("auth config");
        assert_eq!(config.header_name(), "X-Key");
        // A refresh config that names a method overrides the row value, like the TS spread.
        let overridden =
            gateway_auth_config("API_KEY", "HEADER", &json!({ "method": "PERMANENT_TOKEN" }))
                .expect("auth config");
        assert_eq!(
            overridden.method,
            pg_egress::ApiConsumerAuth::PermanentToken
        );
    }

    #[test]
    fn webhook_url_validation_matches_the_ts_rules() {
        let (_, host) =
            validate_webhook_url("https://merchant.example.com/hook", false).expect("https url");
        assert_eq!(host, "merchant.example.com");
        assert_eq!(
            validate_webhook_url("http://merchant.example.com/hook", false)
                .expect_err("http")
                .code,
            "WEBHOOK_INSECURE_URL"
        );
        assert_eq!(
            validate_webhook_url("https://localhost/hook", false)
                .expect_err("localhost")
                .code,
            "WEBHOOK_PRIVATE_HOST"
        );
        assert_eq!(
            validate_webhook_url("https://127.0.0.1/hook", false)
                .expect_err("private literal")
                .code,
            "WEBHOOK_PRIVATE_HOST"
        );
        assert_eq!(
            validate_webhook_url("https://user:pass@merchant.example.com/hook", false)
                .expect_err("userinfo")
                .code,
            "WEBHOOK_URL_USERINFO"
        );
        assert_eq!(
            validate_webhook_url("https://merchant.example.com/hook#frag", false)
                .expect_err("fragment")
                .code,
            "WEBHOOK_URL_FRAGMENT"
        );
        // The development opt-in relaxes the scheme and the private-host rule.
        assert!(validate_webhook_url("http://localhost:4104/hook", true).is_ok());
    }

    #[test]
    fn base_url_prefers_api_then_checkout_then_the_first_value() {
        assert_eq!(
            base_url_of(&json!({ "checkout": "https://c", "api": "https://a" })),
            Some("https://a".to_owned())
        );
        assert_eq!(
            base_url_of(&json!({ "widget": "https://w", "checkout": "https://c" })),
            Some("https://c".to_owned())
        );
        assert_eq!(
            base_url_of(&json!({ "widget": "https://w" })),
            Some("https://w".to_owned())
        );
        assert_eq!(base_url_of(&json!({})), None);
        assert_eq!(base_url_of(&Value::Null), None);
    }

    #[test]
    fn random_bytes_and_hex_helpers() {
        let bytes = random_bytes(9);
        assert_eq!(bytes.len(), 9);
        assert_eq!(random_bytes(24).len(), 24);
        assert_eq!(hex_lower(&[0xab, 0x01]), "ab01");
        let code = format!("scr_{}", pg_domain_auth::b64url::encode(&bytes));
        assert_eq!(code.len(), 4 + 12);
    }
}
