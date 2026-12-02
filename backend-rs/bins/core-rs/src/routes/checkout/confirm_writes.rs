//! Checkout confirm/cancel/resend/client-event/return-POST/sandbox write routes (P5-T06).
//!
//! Port of the write half of `core-back/api/internal/checkout.ts`:
//!
//! | Route | TS | Notes |
//! | :--- | :--- | :--- |
//! | `POST /internal/checkout/pay/:linkKey/logs/:attemptId/confirm` | `checkout.ts:1647` | atomic claim + engine `SUBMIT` |
//! | `POST /internal/checkout/pay/:linkKey/logs/:attemptId/resend` | `checkout.ts:1703` | OTP resend + cooldown |
//! | `POST /internal/checkout/pay/:linkKey/logs/:attemptId/cancel` | `checkout.ts:1726` | atomic cancel (gateway `CANCEL` phase when defined) |
//! | `POST /internal/checkout/pay/:linkKey/logs/:attemptId/capture` | `checkout.ts:1264` | two-phase `CAPTURE` + finalize (`E-F07`) |
//! | `POST /internal/admin/checkout/pay/:linkKey/logs/:attemptId/settlement-fetch` | `checkout.ts:1264` | staff `SETTLEMENT_FETCH` inquiry (`finance:read`) |
//! | `POST /internal/checkout/pay/:linkKey/logs/:attemptId/client-event` | `checkout.ts:1737` | browser hint → `engine.inquire` |
//! | `GET/POST /internal/checkout/return/:attemptToken` | `checkout.ts:1793-1794` | shared handler: cooldown + `engine.inquire` (GET has no body parser) |
//! | `POST /internal/checkout/pay/:linkKey/logs/:attemptId/sandbox-simulate` | `checkout.ts:2198` | Fake Rails simulate-action |
//! | `POST /internal/checkout/pay/:linkKey/sandbox-accounts` | `checkout.ts:2105` | Fake Rails account create |
//! | `PATCH /internal/checkout/pay/:linkKey/sandbox-accounts/:accountId` | `checkout.ts:2135` | Fake Rails account adjust |
//!
//! Payer routes are `Channel::Checkout`, `Authn::None` (only the router-level `mtlsGuard` runs)
//! and `RateClass::Public`, with the inventory's 1 MiB JSON body limit. The staff
//! settlement-fetch inquiry is `Channel::Admin`, `Authn::Session`, `finance:read`. No handler logs the payer's OTP or
//! any credential: the OTP only travels to the engine evidence map, and the Fake Rails control
//! token is read from the environment and never logged.
//!
//! ## Parity notes
//!
//! - **Zod contracts:** the schemas are reproduced key by key, including `.strict()` unknown keys,
//!   the enum wording, the money/OTP regexes and the default values of the sandbox account create
//!   body. Issue lists match zod 4.6.7 (`{path, code, message}`), and all issues of a body are
//!   reported at once in shape order, then the unknown-key issue.
//! - **Body parsing:** Express's `express.json`/`express.urlencoded` semantics are mirrored: a
//!   request with no parser-matching content type has `body === undefined` (not `null`), an empty
//!   JSON body is `{}`, and a non-object/array top-level JSON value is the parser's
//!   `400 SERVER_ERROR` (strict mode), not `INVALID_BODY`.
//! - **Confirm claim:** `pg_flow_engine`'s `ConfirmOptions::claimed(Some(hash))` issues exactly the
//!   TS `claimAttemptForConfirm` conditional UPDATE with the `confirm_idempotency_key_hash` marker in
//!   `customer_fields_masked`; the hash is the lowercase hex SHA-256 of the idempotency key.
//! - **Commerce gate:** the confirm route re-reads the link and enforces plane + `ACTIVE`
//!   merchant/application/wallet, like `assertPlaneMatchesLink` + `assertCommerceActive`.
//!
//! ## Documented deviations (Track P parity markers)
//!
//! - **DEV-CHECKOUT-LSN-01:** after a successful confirm, both `x-pg-min-lsn` and `x-pg-lsn` are
//!   emitted with `pg_current_wal_flush_lsn()` read at response time. The TS runtime returns the
//!   exact commit LSN of the engine's unit of work; the Rust flow store does not expose it, and the
//!   flushed LSN is a safe (always ≥ committed) value for the edge's read-your-writes header.
//! - **DEV-CHECKOUT-RETURN-COOLDOWN-01:** the return-inquiry cooldown is the shared auth-state flag
//!   of `checkout.ts:1793-1806`, acquired with an atomic Redis `SET key 1 NX PX 10000` so every core
//!   instance shares one window. The bounded process-local map is used **only** when `REDIS_URL` is
//!   absent; a configured but unreachable Redis fails closed (no inquiry) instead of silently
//!   restoring the multi-instance race. On a denied/no-store path the handler still answers the
//!   stored status.
//! - **DEV-CHECKOUT-SANDBOX-CLIENT-01:** the Fake Rails write half (`createAccount`,
//!   `adjustAccount`, `simulateAction`) is a module-local HTTP/1.1 client, the same shape as
//!   `checkout::fake_rails`'s read-only client and `sandbox::control`'s copy; the shared client is
//!   private to its module and carries GET helpers only. Endpoints, bodies, merchant ownership
//!   checks and error mapping are the TS client's.
//! - **DEV-CHECKOUT-BODY-01:** an `application/x-www-form-urlencoded` body is parsed as a flat
//!   key/value object. Express uses `extended: true` (`qs`), which nests `a[b]=1`; no checkout
//!   caller (the edges, the portals) sends urlencoded write bodies, so the nested shape is not
//!   reproduced.
//! - **Malformed `:attemptId`:** `loadAttempt` treats a non-UUID attempt id as a missing attempt
//!   (404 `PAYMENT_ATTEMPT_NOT_FOUND`); Prisma raises a 500 for the same input. No payer-visible
//!   difference for real ids.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::time::Duration;

use chrono::{NaiveDateTime, Utc};
use ntex::http::header::CONTENT_TYPE;
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use pg_domain_auth::Principal;
use pg_flow_engine::engine::ConfirmOptions;
use pg_flow_engine::error::EngineError;
use pg_flow_engine::ports::Attempt;
use pg_http::limits::{json_limit_for, MAX_JSON_BODY_BYTES_DEFAULT, URLENCODED_LIMIT};
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy, RateClass};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, PgPool, Row};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use uuid::Uuid;

use crate::http;
use crate::routes::common::{database_error, json_ok, json_response};
use crate::routes::write_support::AuditActor;
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

const CONFIRM_PATH: &str = "/internal/checkout/pay/:linkKey/logs/:attemptId/confirm";
const RESEND_PATH: &str = "/internal/checkout/pay/:linkKey/logs/:attemptId/resend";
const CANCEL_PATH: &str = "/internal/checkout/pay/:linkKey/logs/:attemptId/cancel";
const CAPTURE_PATH: &str = "/internal/checkout/pay/:linkKey/logs/:attemptId/capture";
const SETTLEMENT_FETCH_PATH: &str =
    "/internal/admin/checkout/pay/:linkKey/logs/:attemptId/settlement-fetch";
const CLIENT_EVENT_PATH: &str = "/internal/checkout/pay/:linkKey/logs/:attemptId/client-event";
const RETURN_POST_PATH: &str = "/internal/checkout/return/:attemptToken";
const SANDBOX_SIMULATE_PATH: &str =
    "/internal/checkout/pay/:linkKey/logs/:attemptId/sandbox-simulate";
const SANDBOX_ACCOUNT_PATH: &str = "/internal/checkout/pay/:linkKey/sandbox-accounts/:accountId";

/// `CONFIRM_CLAIMABLE_STATUSES` (`checkout.ts:973`).
const CONFIRMABLE_STATUSES: [&str; 6] = [
    "CREATED",
    "INITIATING",
    "AWAITING_CUSTOMER",
    "VERIFYING",
    "UNKNOWN",
    "AUTHORIZING",
];

/// `RETURN_INQUIRY_COOLDOWN_MS` (`checkout.ts:1767`).
const RETURN_INQUIRY_COOLDOWN: Duration = Duration::from_secs(10);

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        mounted(
            "POST",
            CONFIRM_PATH,
            "core-back/api/internal/checkout.ts:1647",
            confirm_handler,
        ),
        mounted(
            "POST",
            RESEND_PATH,
            "core-back/api/internal/checkout.ts:1703",
            resend_handler,
        ),
        mounted(
            "POST",
            CANCEL_PATH,
            "core-back/api/internal/checkout.ts:1726",
            cancel_handler,
        ),
        mounted(
            "POST",
            CAPTURE_PATH,
            "core-back/api/internal/checkout.ts:1264",
            capture_handler,
        ),
        mounted_session(
            "POST",
            SETTLEMENT_FETCH_PATH,
            "core-back/api/internal/checkout.ts:1264",
            settlement_fetch_handler,
            &["finance:read"],
        ),
        mounted(
            "POST",
            CLIENT_EVENT_PATH,
            "core-back/api/internal/checkout.ts:1737",
            client_event_handler,
        ),
        mounted(
            "POST",
            RETURN_POST_PATH,
            "core-back/api/internal/checkout.ts:1794",
            return_post_handler,
        ),
        mounted(
            "POST",
            SANDBOX_SIMULATE_PATH,
            "core-back/api/internal/checkout.ts:2198",
            sandbox_simulate_handler,
        ),
        mounted(
            "POST",
            super::SANDBOX_ACCOUNTS_PATH,
            "core-back/api/internal/checkout.ts:2105",
            sandbox_create_account_handler,
        ),
        mounted(
            "PATCH",
            SANDBOX_ACCOUNT_PATH,
            "core-back/api/internal/checkout.ts:2135",
            sandbox_adjust_account_handler,
        ),
    ]
}

fn mounted(method: &str, path: &str, ts_origin: &str, handler: CustomHandler) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Checkout, Authn::None, ts_origin)
            .rate_class(RateClass::Public)
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::None,
    }
}

/// A staff/session checkout route: the admin or merchant edge forwards a signed-in operator here
/// over mTLS. The `authn`/authority pair is duplicated in the edge route policy.
fn mounted_session(
    method: &str,
    path: &str,
    ts_origin: &str,
    handler: CustomHandler,
    authorities: &[&str],
) -> MountedRoute {
    // The staff settlement-fetch inquiry lives on the admin channel so the admin edge can reach
    // it; every payer route uses `mounted()` (Checkout, `Authn::None`).
    let channel = if path.starts_with("/internal/admin/") {
        Channel::Admin
    } else {
        Channel::Checkout
    };
    MountedRoute {
        policy: Policy::new(method, path, channel, Authn::Session, ts_origin)
            .authorities(authorities)
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

// ---- request bodies ------------------------------------------------------------------------

/// Read the body the way the Express parsers would leave it on `request.body`.
///
/// `None` means no parser matched the content type, so `request.body` is `undefined` in TS.
/// A JSON body must start with `{` or `[` (body-parser `strict: true`); anything else is the
/// parser's `400 SERVER_ERROR`, not a zod failure. An empty JSON/urlencoded body parses to `{}`.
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
    if http::is_json_content_type(content_type) {
        let bytes = http::read_payload(payload, json_limit_for(request.path())).await?;
        if bytes.is_empty() {
            return Ok(Some(Value::Object(Map::new())));
        }
        let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
        if !matches!(first, Some(&b'{') | Some(&b'[')) {
            return Err(ApiError::malformed_json());
        }
        return http::parse_json_body(bytes.as_ref()).map(Some);
    }
    if http::is_urlencoded_content_type(content_type) {
        let bytes = http::read_payload(payload, URLENCODED_LIMIT).await?;
        let mut map = Map::new();
        for (key, value) in url::form_urlencoded::parse(bytes.as_ref()) {
            map.insert(key.into_owned(), Value::String(value.into_owned()));
        }
        return Ok(Some(Value::Object(map)));
    }
    Ok(None)
}

// ---- zod-shaped validation -----------------------------------------------------------------

/// The zod issue list (`{path, code, message}`) of one body.
#[derive(Debug, Default)]
struct Issues {
    items: Vec<Value>,
}

impl Issues {
    fn at(&mut self, path: &[&str], code: &str, message: impl Into<String>) {
        let message = message.into();
        self.items.push(json!({
            "path": path
                .iter()
                .map(|segment| Value::String((*segment).to_owned()))
                .collect::<Vec<_>>(),
            "code": code,
            "message": message,
        }));
    }

    fn has_any(&self) -> bool {
        !self.items.is_empty()
    }

    fn into_error(self) -> ApiError {
        ApiError::new(400, "INVALID_BODY", "Invalid request data")
            .with_details(Value::Array(self.items))
    }
}

/// `String.prototype.length` (UTF-16 code units), which is what zod's `min`/`max` count.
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

fn pattern_message(pattern: &str) -> String {
    format!("Invalid string: must match pattern /{pattern}/")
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

fn record_field(map: &Map<String, Value>, name: &str, issues: &mut Issues) {
    let Some(value) = map.get(name) else {
        return;
    };
    match value {
        Value::Object(entries) => {
            for key in entries.keys() {
                if js_len(key) > 64 {
                    issues.at(
                        &[name, key.as_str()],
                        "invalid_key",
                        "Invalid key in record",
                    );
                }
            }
        }
        other => issues.at(
            &[name],
            "invalid_type",
            format!(
                "Invalid input: expected record, received {}",
                json_type(other)
            ),
        ),
    }
}

/// `^\d{1,14}(\.\d{1,4})?$` with the optional leading `-` of the delta field.
fn is_money(value: &str, allow_negative: bool) -> bool {
    let unsigned = match value.strip_prefix('-') {
        Some(rest) if allow_negative => rest,
        Some(_) => return false,
        None => value,
    };
    let mut parts = unsigned.split('.');
    let integer = parts.next().unwrap_or_default();
    let fraction = parts.next();
    if parts.next().is_some() {
        return false;
    }
    if integer.is_empty()
        || integer.len() > 14
        || !integer.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    match fraction {
        None => true,
        Some(fraction) => {
            !fraction.is_empty()
                && fraction.len() <= 4
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

/// `^\d{4,8}$`.
fn is_otp(value: &str) -> bool {
    (4..=8).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// `^[A-Za-z0-9_.:-]+$`.
fn is_idempotency_key(value: &str) -> bool {
    value.chars().all(|character| {
        character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | ':' | '-')
    })
}

const OTP_PATTERN: &str = r"^\d{4,8}$";
const MONEY_PATTERN: &str = r"^\d{1,14}(\.\d{1,4})?$";
const DELTA_PATTERN: &str = r"^-?\d{1,14}(\.\d{1,4})?$";
const IDEMPOTENCY_PATTERN: &str = r"^[A-Za-z0-9_.:-]+$";

const CLIENT_EVENTS: [&str; 4] = [
    "completeCallback",
    "errorCallback",
    "widgetEvent",
    "returnHint",
];
const INSTRUMENT_TYPES: [&str; 4] = ["MOBILE_WALLET", "BANK_ACCOUNT", "CARD", "VOUCHER"];
const ACCOUNT_STATUSES: [&str; 4] = ["ACTIVE", "FROZEN", "EXPIRED", "BLOCKED"];
const QUICK_PRESETS: [&str; 4] = [
    "SET_ZERO",
    "SET_LINK_AMOUNT",
    "TOP_UP_5000",
    "RESET_DAILY_SPENT",
];
const SANDBOX_ACTIONS: [&str; 6] = [
    "APPROVE_PUSH_OR_QR",
    "DECLINE_PUSH_OR_QR",
    "APPROVE_WITH_VARIANCE",
    "FIRE_WEBHOOK_NOW",
    "REPLAY_DUPLICATE_WEBHOOK",
    "FIRE_TAMPERED_WEBHOOK",
];

/// `confirmSchema` (`checkout.ts:110`), `.strict()`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConfirmBody {
    otp: Option<String>,
    idempotency_key: String,
}

fn parse_confirm_body(body: Option<&Value>) -> Result<ConfirmBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    let otp = match optional_string(map, "otp", false, &mut issues) {
        Some(otp) => {
            if !is_otp(&otp) {
                issues.at(&["otp"], "invalid_format", pattern_message(OTP_PATTERN));
            }
            Some(otp)
        }
        None => None,
    };
    record_field(map, "evidence", &mut issues);
    let idempotency_key = match required_string(map, "idempotencyKey", &mut issues) {
        Some(key) => {
            // zod reports the length and the pattern independently.
            check_len(&mut issues, "idempotencyKey", &key, Some(8), Some(128));
            if !is_idempotency_key(&key) {
                issues.at(
                    &["idempotencyKey"],
                    "invalid_format",
                    pattern_message(IDEMPOTENCY_PATTERN),
                );
            }
            Some(key)
        }
        None => None,
    };
    reject_unknown(map, &["otp", "evidence", "idempotencyKey"], &mut issues);
    if issues.has_any() {
        return Err(issues.into_error());
    }
    Ok(ConfirmBody {
        otp,
        // Present after the empty-issue check above.
        idempotency_key: idempotency_key.unwrap_or_default(),
    })
}

fn parse_resend_body(body: Option<&Value>) -> Result<(), ApiError> {
    let mut issues = Issues::default();
    // `request.body ?? {}` also maps a JSON `null` body to `{}`.
    let empty = Map::new();
    let map = match body {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(map)) => map,
        Some(other) => {
            issues.at(
                &[],
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    json_type(other)
                ),
            );
            return Err(issues.into_error());
        }
    };
    if let Some(key) = optional_string(map, "idempotencyKey", false, &mut issues) {
        // zod reports the length and the pattern independently.
        check_len(&mut issues, "idempotencyKey", &key, Some(8), Some(128));
        if !is_idempotency_key(&key) {
            issues.at(
                &["idempotencyKey"],
                "invalid_format",
                pattern_message(IDEMPOTENCY_PATTERN),
            );
        }
    }
    reject_unknown(map, &["idempotencyKey"], &mut issues);
    if issues.has_any() {
        return Err(issues.into_error());
    }
    Ok(())
}

fn parse_cancel_body(body: Option<&Value>) -> Result<(), ApiError> {
    let mut issues = Issues::default();
    // `request.body ?? {}` also maps a JSON `null` body to `{}`.
    let empty = Map::new();
    let map = match body {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(map)) => map,
        Some(other) => {
            issues.at(
                &[],
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    json_type(other)
                ),
            );
            return Err(issues.into_error());
        }
    };
    if let Some(reason) = optional_string(map, "reason", false, &mut issues) {
        check_len(&mut issues, "reason", &reason, None, Some(256));
    }
    if let Some(key) = optional_string(map, "idempotencyKey", false, &mut issues) {
        // zod reports the length and the pattern independently.
        check_len(&mut issues, "idempotencyKey", &key, Some(8), Some(128));
        if !is_idempotency_key(&key) {
            issues.at(
                &["idempotencyKey"],
                "invalid_format",
                pattern_message(IDEMPOTENCY_PATTERN),
            );
        }
    }
    reject_unknown(map, &["reason", "idempotencyKey"], &mut issues);
    if issues.has_any() {
        return Err(issues.into_error());
    }
    Ok(())
}

/// `captureSchema`: the payer presents the attempt reference as a capability token. The link key
/// and attempt id already scope the row; the token defends a leaked attempt id from being captured
/// through a different payer session.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CaptureBody {
    attempt_token: Option<String>,
    idempotency_key: Option<String>,
}

fn parse_capture_body(body: Option<&Value>) -> Result<CaptureBody, ApiError> {
    let mut issues = Issues::default();
    let empty = Map::new();
    let map = match body {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(map)) => map,
        Some(other) => {
            issues.at(
                &[],
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    json_type(other)
                ),
            );
            return Err(issues.into_error());
        }
    };
    let attempt_token = optional_string(map, "attemptToken", false, &mut issues);
    if let Some(token) = &attempt_token {
        check_len(&mut issues, "attemptToken", token, Some(8), Some(256));
    }
    let idempotency_key = optional_string(map, "idempotencyKey", false, &mut issues);
    if let Some(key) = &idempotency_key {
        check_len(&mut issues, "idempotencyKey", key, Some(8), Some(128));
        if !is_idempotency_key(key) {
            issues.at(
                &["idempotencyKey"],
                "invalid_format",
                pattern_message(IDEMPOTENCY_PATTERN),
            );
        }
    }
    reject_unknown(map, &["attemptToken", "idempotencyKey"], &mut issues);
    if issues.has_any() {
        return Err(issues.into_error());
    }
    Ok(CaptureBody {
        attempt_token,
        idempotency_key,
    })
}

/// `settlementFetchSchema`: optional `input` object passed to the read-only `SETTLEMENT_FETCH`
/// phase, plus the same attempt-token capability as capture.
#[derive(Debug, Clone, PartialEq)]
struct SettlementFetchBody {
    attempt_token: Option<String>,
    input: Map<String, Value>,
}

fn parse_settlement_fetch_body(body: Option<&Value>) -> Result<SettlementFetchBody, ApiError> {
    let mut issues = Issues::default();
    let empty = Map::new();
    let map = match body {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(map)) => map,
        Some(other) => {
            issues.at(
                &[],
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    json_type(other)
                ),
            );
            return Err(issues.into_error());
        }
    };
    let attempt_token = optional_string(map, "attemptToken", false, &mut issues);
    if let Some(token) = &attempt_token {
        check_len(&mut issues, "attemptToken", token, Some(8), Some(256));
    }
    let input = match map.get("input") {
        None => Map::new(),
        Some(Value::Object(input)) => input.clone(),
        Some(other) => {
            issues.at(
                &["input"],
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    json_type(other)
                ),
            );
            Map::new()
        }
    };
    reject_unknown(map, &["attemptToken", "input"], &mut issues);
    if issues.has_any() {
        return Err(issues.into_error());
    }
    Ok(SettlementFetchBody {
        attempt_token,
        input,
    })
}

/// `clientEventSchema` (`checkout.ts:129`); returns the validated `event`.
fn parse_client_event_body(body: Option<&Value>) -> Result<String, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    let event = enum_field(map, "event", &CLIENT_EVENTS, None, &mut issues);
    record_field(map, "payload", &mut issues);
    if let Some(key) = optional_string(map, "idempotencyKey", false, &mut issues) {
        // zod reports the length and the pattern independently.
        check_len(&mut issues, "idempotencyKey", &key, Some(8), Some(128));
        if !is_idempotency_key(&key) {
            issues.at(
                &["idempotencyKey"],
                "invalid_format",
                pattern_message(IDEMPOTENCY_PATTERN),
            );
        }
    }
    reject_unknown(map, &["event", "payload", "idempotencyKey"], &mut issues);
    if issues.has_any() {
        return Err(issues.into_error());
    }
    Ok(event.unwrap_or_default())
}

fn sandbox_money(
    map: &Map<String, Value>,
    name: &str,
    allow_negative: bool,
    out: &mut Map<String, Value>,
    issues: &mut Issues,
) {
    let Some(value) = map.get(name) else {
        return;
    };
    let Some(text) = value.as_str() else {
        issues.at(
            &[name],
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                json_type(value)
            ),
        );
        return;
    };
    if !is_money(text, allow_negative) {
        issues.at(
            &[name],
            "invalid_format",
            pattern_message(if allow_negative {
                DELTA_PATTERN
            } else {
                MONEY_PATTERN
            }),
        );
        return;
    }
    out.insert(name.to_owned(), Value::String(text.to_owned()));
}

/// `sandboxPatchSchema` (`checkout.ts:2040`), `.strict()`; returns the patch to send.
fn parse_sandbox_patch_body(body: Option<&Value>) -> Result<Map<String, Value>, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    let mut out = Map::new();
    sandbox_money(map, "availableBalanceLyd", false, &mut out, &mut issues);
    sandbox_money(map, "deltaLyd", true, &mut out, &mut issues);
    sandbox_money(map, "dailyLimitLyd", false, &mut out, &mut issues);
    sandbox_money(map, "dailySpentLyd", false, &mut out, &mut issues);
    if let Some(status) = enum_field(map, "status", &ACCOUNT_STATUSES, None, &mut issues) {
        out.insert("status".to_owned(), Value::String(status));
    }
    match map.get("staticOtp") {
        None => {}
        Some(Value::Null) => {
            out.insert("staticOtp".to_owned(), Value::Null);
        }
        Some(Value::String(value)) => {
            if is_otp(value) {
                out.insert("staticOtp".to_owned(), Value::String(value.clone()));
            } else {
                issues.at(
                    &["staticOtp"],
                    "invalid_format",
                    pattern_message(OTP_PATTERN),
                );
            }
        }
        Some(other) => issues.at(
            &["staticOtp"],
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                json_type(other)
            ),
        ),
    }
    match map.get("presetFault") {
        None => {}
        Some(Value::Null) => {
            out.insert("presetFault".to_owned(), Value::Null);
        }
        Some(Value::String(value)) => {
            if check_len(&mut issues, "presetFault", value, None, Some(64)) {
                out.insert("presetFault".to_owned(), Value::String(value.clone()));
            }
        }
        Some(other) => issues.at(
            &["presetFault"],
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                json_type(other)
            ),
        ),
    }
    if let Some(preset) = enum_field(map, "quickPreset", &QUICK_PRESETS, None, &mut issues) {
        out.insert("quickPreset".to_owned(), Value::String(preset));
    }
    if let Some(amount) = optional_string(map, "linkAmountLyd", false, &mut issues) {
        out.insert("linkAmountLyd".to_owned(), Value::String(amount));
    }
    if let Some(reason) = optional_string(map, "reason", false, &mut issues) {
        if check_len(&mut issues, "reason", &reason, None, Some(255)) {
            out.insert("reason".to_owned(), Value::String(reason));
        }
    }
    reject_unknown(
        map,
        &[
            "availableBalanceLyd",
            "deltaLyd",
            "dailyLimitLyd",
            "dailySpentLyd",
            "status",
            "staticOtp",
            "presetFault",
            "quickPreset",
            "linkAmountLyd",
            "reason",
        ],
        &mut issues,
    );
    if issues.has_any() {
        return Err(issues.into_error());
    }
    Ok(out)
}

fn parse_sandbox_simulate_body(body: Option<&Value>) -> Result<String, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    let action = enum_field(map, "action", &SANDBOX_ACTIONS, None, &mut issues);
    reject_unknown(map, &["action"], &mut issues);
    if issues.has_any() {
        return Err(issues.into_error());
    }
    Ok(action.unwrap_or_default())
}

/// `sandboxCreateAccountSchema` (`checkout.ts:2088`), `.strict()`, with every default applied.
fn parse_sandbox_create_body(body: Option<&Value>) -> Result<Map<String, Value>, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_field(body, &mut issues) else {
        return Err(issues.into_error());
    };
    let mut out = Map::new();

    let rail_code = required_string(map, "railCode", &mut issues);
    if let Some(value) = &rail_code {
        if check_len(&mut issues, "railCode", value, Some(2), Some(64)) {
            out.insert("railCode".to_owned(), Value::String(value.clone()));
        }
    }
    let gateway_code = required_string(map, "gatewayCode", &mut issues);
    if let Some(value) = &gateway_code {
        if check_len(&mut issues, "gatewayCode", value, Some(2), Some(64)) {
            out.insert("gatewayCode".to_owned(), Value::String(value.clone()));
        }
    }
    if let Some(instrument) = enum_field(
        map,
        "instrumentType",
        &INSTRUMENT_TYPES,
        Some("MOBILE_WALLET"),
        &mut issues,
    ) {
        out.insert("instrumentType".to_owned(), Value::String(instrument));
    }
    let identifier = required_string(map, "identifier", &mut issues);
    if let Some(value) = &identifier {
        if check_len(&mut issues, "identifier", value, Some(3), Some(64)) {
            out.insert("identifier".to_owned(), Value::String(value.clone()));
        }
    }
    let holder_name = required_string(map, "holderName", &mut issues);
    if let Some(value) = &holder_name {
        if check_len(&mut issues, "holderName", value, Some(2), Some(120)) {
            out.insert("holderName".to_owned(), Value::String(value.clone()));
        }
    }
    match optional_string(map, "secretPin", false, &mut issues) {
        Some(value) => {
            if check_len(&mut issues, "secretPin", &value, Some(3), Some(16)) {
                out.insert("secretPin".to_owned(), Value::String(value));
            }
        }
        None => {
            if !map.contains_key("secretPin") {
                out.insert("secretPin".to_owned(), Value::String("1234".to_owned()));
            }
        }
    }
    match map.get("expiry") {
        None => {}
        Some(Value::Null) => {
            out.insert("expiry".to_owned(), Value::Null);
        }
        Some(Value::String(value)) => {
            if check_len(&mut issues, "expiry", value, None, Some(16)) {
                out.insert("expiry".to_owned(), Value::String(value.clone()));
            }
        }
        Some(other) => issues.at(
            &["expiry"],
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                json_type(other)
            ),
        ),
    }
    sandbox_money_default(
        map,
        "availableBalanceLyd",
        "5000.0000",
        &mut out,
        &mut issues,
    );
    sandbox_money_default(map, "dailyLimitLyd", "10000.0000", &mut out, &mut issues);
    if let Some(status) = enum_field(
        map,
        "status",
        &ACCOUNT_STATUSES,
        Some("ACTIVE"),
        &mut issues,
    ) {
        out.insert("status".to_owned(), Value::String(status));
    }
    match map.get("staticOtp") {
        None => {}
        Some(Value::Null) => {
            out.insert("staticOtp".to_owned(), Value::Null);
        }
        Some(Value::String(value)) => {
            if is_otp(value) {
                out.insert("staticOtp".to_owned(), Value::String(value.clone()));
            } else {
                issues.at(
                    &["staticOtp"],
                    "invalid_format",
                    pattern_message(OTP_PATTERN),
                );
            }
        }
        Some(other) => issues.at(
            &["staticOtp"],
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                json_type(other)
            ),
        ),
    }
    match map.get("notes") {
        None => {}
        Some(Value::Null) => {
            out.insert("notes".to_owned(), Value::Null);
        }
        Some(Value::String(value)) => {
            if check_len(&mut issues, "notes", value, None, Some(255)) {
                out.insert("notes".to_owned(), Value::String(value.clone()));
            }
        }
        Some(other) => issues.at(
            &["notes"],
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                json_type(other)
            ),
        ),
    }
    reject_unknown(
        map,
        &[
            "railCode",
            "gatewayCode",
            "instrumentType",
            "identifier",
            "holderName",
            "secretPin",
            "expiry",
            "availableBalanceLyd",
            "dailyLimitLyd",
            "status",
            "staticOtp",
            "notes",
        ],
        &mut issues,
    );
    if issues.has_any() {
        return Err(issues.into_error());
    }
    Ok(out)
}

fn sandbox_money_default(
    map: &Map<String, Value>,
    name: &str,
    default: &str,
    out: &mut Map<String, Value>,
    issues: &mut Issues,
) {
    match map.get(name) {
        None => {
            out.insert(name.to_owned(), Value::String(default.to_owned()));
        }
        Some(_) => sandbox_money(map, name, false, out, issues),
    }
}

/// `confirmIdempotencyHash` (`checkout.ts:989`): lowercase hex SHA-256.
fn confirm_idempotency_hash(idempotency_key: &str) -> String {
    pg_crypto::sha256_hex(idempotency_key.as_bytes())
}

// ---- shared route helpers ------------------------------------------------------------------

fn engine_api_error(error: EngineError) -> ApiError {
    let EngineError {
        status,
        code,
        message,
        details,
    } = error;
    let mapped = ApiError::new(status, code, message);
    match details {
        Some(details) => mapped.with_details(details),
        None => mapped,
    }
}

/// The domain attempt the engine binds its egress/credentials to.
async fn domain_attempt(state: &AppState, attempt_id: &str) -> Result<Attempt, ApiError> {
    state
        .checkout
        .load_attempt(attempt_id)
        .await?
        .ok_or_else(|| engine_api_error(EngineError::attempt_not_found(attempt_id)))
}

async fn current_status(pool: &PgPool, attempt_id: Uuid) -> Result<Option<String>, ApiError> {
    sqlx::query_scalar::<_, String>("SELECT status::text FROM payment_attempts WHERE id = $1")
        .bind(attempt_id)
        .fetch_optional(pool)
        .await
        .map_err(database_error)
}

/// `toClientActionPayload` (`checkout.ts:912`): flatten `{type, payload}` to `{kind, ...payload}`.
#[must_use]
fn client_action_payload(action: &Value) -> Value {
    let action_type = action
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("SHOW_OTP_FORM");
    let kind = match action_type {
        "HTTP_REDIRECT" | "RENDER_EMBEDDED" | "SHOW_QR_OR_CODE" | "SHOW_PUSH_OR_TRANSFER" => {
            action_type
        }
        _ => "SHOW_OTP_FORM",
    };
    let mut payload = Map::new();
    payload.insert("kind".to_owned(), Value::String(kind.to_owned()));
    if let Some(Value::Object(fields)) = action.get("payload") {
        for (key, value) in fields {
            payload.insert(key.clone(), value.clone());
        }
    }
    Value::Object(payload)
}

fn json_ok_with_lsn(value: &Value, lsn: Option<String>) -> HttpResponse {
    let mut builder = HttpResponse::Ok();
    builder.content_type("application/json; charset=utf-8");
    if let Some(lsn) = lsn {
        builder.header("x-pg-min-lsn", lsn.clone());
        builder.header("x-pg-lsn", lsn);
    }
    builder.body(value.to_string())
}

/// The flushed WAL position used for `x-pg-min-lsn`/`x-pg-lsn` after a confirm.
async fn flushed_lsn(pool: &PgPool) -> Option<String> {
    sqlx::query_scalar::<_, String>("SELECT pg_current_wal_flush_lsn()::text AS lsn")
        .fetch_one(pool)
        .await
        .ok()
}

/// The confirm commerce gate statuses (`loadLink` columns the confirm route reads).
struct CommerceStatuses {
    application_status: String,
    wallet_status: String,
    merchant_status: String,
}

async fn commerce_statuses(
    pool: &PgPool,
    link_key: &str,
) -> Result<Option<CommerceStatuses>, ApiError> {
    let row = sqlx::query(
        "SELECT a.status::text AS application_status, w.status::text AS wallet_status,
                m.status::text AS merchant_status
           FROM payment_links pl
           JOIN applications a ON a.id = pl.application_id
           JOIN merchants m ON m.id = a.merchant_id
           JOIN wallets w ON w.id = pl.wallet_id
          WHERE pl.key = $1",
    )
    .bind(link_key)
    .fetch_optional(pool)
    .await
    .map_err(database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(CommerceStatuses {
        application_status: super::get_string(&row, "application_status")?,
        wallet_status: super::get_string(&row, "wallet_status")?,
        merchant_status: super::get_string(&row, "merchant_status")?,
    }))
}

fn normalized_status(status: &str) -> String {
    status.trim().to_ascii_uppercase()
}

/// `assertCommerceActive` (`lib/commerceStatus.ts`), same order and details.
fn assert_commerce_active(
    merchant_status: &str,
    application_status: &str,
    wallet_status: &str,
) -> Result<(), ApiError> {
    let merchant = normalized_status(merchant_status);
    if merchant != "ACTIVE" {
        return Err(ApiError::new(
            409,
            "MERCHANT_NOT_ACTIVE",
            "The merchant is not active and can not take payments",
        )
        .with_details(json!({
            "merchantStatus": if merchant.is_empty() { Value::Null } else { Value::String(merchant) },
        })));
    }
    if normalized_status(application_status) != "ACTIVE" {
        return Err(ApiError::new(
            409,
            "APPLICATION_NOT_ACTIVE",
            "The application is not active and can not accept payments",
        )
        .with_details(json!({ "applicationStatus": application_status })));
    }
    if normalized_status(wallet_status) != "ACTIVE" {
        return Err(ApiError::new(
            409,
            "WALLET_NOT_ACTIVE",
            "The settlement wallet is not active and can not accept payments",
        )
        .with_details(json!({ "walletStatus": wallet_status })));
    }
    Ok(())
}

// ---- confirm -------------------------------------------------------------------------------

/// Port of `route.post("/pay/:linkKey/logs/:attemptId/confirm", …)` (`checkout.ts:1647`).
fn confirm_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match confirm_inner(state, request, payload).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn confirm_inner(
    state: &AppState,
    request: &HttpRequest,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    // Express parses the body before the router runs, so a malformed body wins over path validation.
    let body = read_json_body(request, payload).await?;
    let link_key =
        super::link_key_parameter(super::path_param(CONFIRM_PATH, request.path(), "linkKey"))?;
    let attempt_id =
        super::attempt_id_parameter(super::path_param(CONFIRM_PATH, request.path(), "attemptId"))?;
    let parsed = parse_confirm_body(body.as_ref())?;
    let attempt = super::load_attempt(&state.pools.main, &link_key, &attempt_id).await?;
    if attempt.status == "SUCCEEDED" {
        return Ok(json_ok(&json!({
            "attemptId": attempt.id.to_string(),
            "status": attempt.status,
        })));
    }
    if !CONFIRMABLE_STATUSES.contains(&attempt.status.as_str()) {
        return Err(ApiError::new(
            409,
            "ATTEMPT_NOT_CONFIRMABLE",
            "The attempt is not in a confirmable state",
        ));
    }
    // Continuing a payment (the SUBMIT phase) needs an active application and wallet too.
    if let Some(link) = super::load_link(&state.pools.main, &link_key).await? {
        super::assert_plane_matches(state, &link)?;
        if let Some(statuses) = commerce_statuses(&state.pools.main, &link_key).await? {
            let merchant_status = if link.env == "LIVE" {
                statuses.merchant_status.as_str()
            } else {
                "ACTIVE"
            };
            assert_commerce_active(
                merchant_status,
                &statuses.application_status,
                &statuses.wallet_status,
            )?;
        }
    }

    let attempt_row = domain_attempt(state, &attempt.id.to_string()).await?;
    let engine = state.checkout.engine(&attempt_row).await?;
    let mut evidence = Map::new();
    if let Some(otp) = parsed.otp {
        evidence.insert("otp".to_owned(), Value::String(otp));
    }
    let result = engine
        .confirm(
            &attempt_row.id,
            &evidence,
            ConfirmOptions::claimed(Some(confirm_idempotency_hash(&parsed.idempotency_key)))
                .without_finalize(),
        )
        .await
        .map_err(engine_api_error)?;
    // The verified SUBMIT is now claimed (AUTHORIZING) but not settled: one transaction owns the
    // claim, slot decision, ledger posting and status write (TS `transactionRunner(finalize)`).
    if result.status.as_str() == "AUTHORIZING" {
        let finalized = state
            .checkout
            .finalizer
            .finalize_success(&attempt_row.id)
            .await
            .map_err(engine_api_error)?;
        if !finalized.idempotent {
            // The payment is already committed; the tail (transition event, sealed trusted facts,
            // late-success case, reporting) must never turn a settled payment into an error.
            if let Err(error) = engine.after_finalize(&finalized).await {
                tracing::error!(%error, attempt = %attempt.id, "post-finalize tail failed");
            }
        }
    }
    let status = current_status(&state.pools.main, attempt.id)
        .await?
        .unwrap_or_else(|| result.status.as_str().to_owned());
    let client_action = result
        .client_action
        .as_ref()
        .map(client_action_payload)
        .unwrap_or(Value::Null);
    if let Err(error) = super::service::persist_attempt_details(
        &state.pools.main,
        attempt.id,
        &attempt_row,
        (!client_action.is_null()).then_some(&client_action),
        &result.outputs,
    )
    .await
    {
        tracing::warn!(%error, attempt = %attempt.id, "payment attempt details were not persisted");
    }
    let payload = json!({
        "attemptId": attempt.id.to_string(),
        "reference": attempt.reference,
        "status": status,
        "canonicalError": result.canonical_error,
        "clientAction": client_action,
    });
    let lsn = flushed_lsn(&state.pools.main).await;
    Ok(json_ok_with_lsn(&payload, lsn))
}

// ---- resend --------------------------------------------------------------------------------

/// Port of `route.post("/pay/:linkKey/logs/:attemptId/resend", …)` (`checkout.ts:1703`).
fn resend_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match resend_inner(state, request, payload).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn resend_inner(
    state: &AppState,
    request: &HttpRequest,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let link_key =
        super::link_key_parameter(super::path_param(RESEND_PATH, request.path(), "linkKey"))?;
    let attempt_id =
        super::attempt_id_parameter(super::path_param(RESEND_PATH, request.path(), "attemptId"))?;
    parse_resend_body(body.as_ref())?;
    let attempt = super::load_attempt(&state.pools.main, &link_key, &attempt_id).await?;
    if attempt.status != "AWAITING_CUSTOMER" {
        return Err(ApiError::new(
            409,
            "ATTEMPT_NOT_AWAITING_CUSTOMER",
            "The attempt is not awaiting customer input",
        ));
    }
    let row = sqlx::query(
        "SELECT pa.last_otp_sent_at, pa.otp_resend_attempts,
                gs.otp_resend_cooldown_seconds, gs.otp_resend_max_attempts
           FROM payment_attempts pa
           LEFT JOIN gateway_settings gs ON gs.gateway_version_id = pa.gateway_version_id
          WHERE pa.id = $1",
    )
    .bind(attempt.id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let Some(row) = row else {
        return Err(ApiError::server_error());
    };
    let last_sent = row
        .try_get::<Option<NaiveDateTime>, _>("last_otp_sent_at")
        .map_err(|_| ApiError::server_error())?;
    let max_resends = row
        .try_get::<Option<i32>, _>("otp_resend_max_attempts")
        .map_err(|_| ApiError::server_error())?
        .unwrap_or(3);
    let cooldown = row
        .try_get::<Option<i32>, _>("otp_resend_cooldown_seconds")
        .map_err(|_| ApiError::server_error())?
        .unwrap_or(60);

    // Reserve the resend atomically before dispatching. The conditional update is the single
    // writer for both the cap and the cooldown, so two browsers can never exceed
    // `otp_resend_max_attempts` or bypass the cooldown through a read-then-write race.
    let reserved = sqlx::query(
        "UPDATE payment_attempts pa
            SET last_otp_sent_at = now(),
                otp_resend_attempts = pa.otp_resend_attempts + 1,
                updated_at = now()
          WHERE pa.id = $1
            AND pa.otp_resend_attempts < COALESCE(
                  (SELECT gs.otp_resend_max_attempts
                     FROM gateway_settings gs
                    WHERE gs.gateway_version_id = pa.gateway_version_id), 3)
            AND (pa.last_otp_sent_at IS NULL
                 OR pa.last_otp_sent_at <= now() - make_interval(
                       secs => COALESCE(
                         (SELECT gs.otp_resend_cooldown_seconds
                            FROM gateway_settings gs
                           WHERE gs.gateway_version_id = pa.gateway_version_id), 60)::double precision))
      RETURNING pa.otp_resend_attempts",
    )
    .bind(attempt.id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let Some(reserved) = reserved else {
        // Distinguish the cap from the cooldown with a re-read (the row is unchanged by the
        // failed conditional update).
        let attempts = sqlx::query_scalar::<_, i32>(
            "SELECT otp_resend_attempts FROM payment_attempts WHERE id = $1",
        )
        .bind(attempt.id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?
        .unwrap_or(0);
        let code = if attempts >= max_resends {
            "OTP_RESEND_LIMIT_EXCEEDED"
        } else {
            "OTP_RESEND_COOLDOWN"
        };
        let message = if attempts >= max_resends {
            "The maximum number of OTP resends has been reached"
        } else {
            "The OTP resend cooldown has not elapsed"
        };
        return Err(ApiError::new(429, code, message));
    };
    let resend_attempts = reserved
        .try_get::<i32, _>("otp_resend_attempts")
        .unwrap_or(1)
        .saturating_sub(1);
    let attempt_row = domain_attempt(state, &attempt.id.to_string()).await?;
    let engine = state.checkout.engine(&attempt_row).await?;
    let resend_outcome = match engine.resend_otp(&attempt_row.id).await {
        Ok(outcome) => outcome,
        Err(error) => {
            // The dispatch failed, so the reservation must not consume a resend.
            if let Err(rollback_error) = sqlx::query(
                "UPDATE payment_attempts
                    SET otp_resend_attempts = GREATEST(0, otp_resend_attempts - 1),
                        last_otp_sent_at = $2,
                        updated_at = now()
                  WHERE id = $1",
            )
            .bind(attempt.id)
            .bind(last_sent)
            .execute(&state.pools.main)
            .await
            {
                tracing::warn!(%rollback_error, attempt = %attempt.id,
                    "OTP resend reservation could not be rolled back");
            }
            return Err(engine_api_error(error));
        }
    };
    let updated = resend_outcome.attempt.status.as_str().to_owned();
    let client_action = resend_outcome
        .client_action
        .as_ref()
        .map(client_action_payload);
    if let Err(error) = super::service::persist_attempt_details(
        &state.pools.main,
        attempt.id,
        &attempt_row,
        client_action.as_ref().filter(|action| !action.is_null()),
        &resend_outcome.outputs,
    )
    .await
    {
        tracing::warn!(%error, attempt = %attempt.id, "resend details were not persisted");
    }
    Ok(json_ok(&json!({
        "attemptId": attempt.id.to_string(),
        "status": updated,
        "resendAvailableInSeconds": cooldown,
        "resendAttemptsRemaining": (max_resends - resend_attempts - 1).max(0),
    })))
}

// ---- cancel --------------------------------------------------------------------------------

/// Port of `route.post("/pay/:linkKey/logs/:attemptId/cancel", …)` (`checkout.ts:1726`).
fn cancel_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match cancel_inner(state, request, payload).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn cancel_inner(
    state: &AppState,
    request: &HttpRequest,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let link_key =
        super::link_key_parameter(super::path_param(CANCEL_PATH, request.path(), "linkKey"))?;
    let attempt_id =
        super::attempt_id_parameter(super::path_param(CANCEL_PATH, request.path(), "attemptId"))?;
    parse_cancel_body(body.as_ref())?;
    let attempt = super::load_attempt(&state.pools.main, &link_key, &attempt_id).await?;
    let attempt_row = domain_attempt(state, &attempt.id.to_string()).await?;
    let engine = state.checkout.engine(&attempt_row).await?;
    let cancelled = engine
        .cancel_at_gateway(&attempt_row.id)
        .await
        .map_err(engine_api_error)?;
    Ok(json_ok(&json!({
        "attemptId": cancelled.attempt_id,
        "status": cancelled.status.as_str(),
    })))
}

// ---- capture / settlement fetch ------------------------------------------------------------

/// `POST /internal/checkout/pay/:linkKey/logs/:attemptId/capture` (`E-F07`).
fn capture_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match capture_inner(state, request, payload).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

fn capture_status_is_pending(status: &str) -> bool {
    matches!(status, "AUTHORIZING" | "UNKNOWN" | "VERIFYING")
}

async fn capture_inner(
    state: &AppState,
    request: &HttpRequest,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let link_key =
        super::link_key_parameter(super::path_param(CAPTURE_PATH, request.path(), "linkKey"))?;
    let attempt_id =
        super::attempt_id_parameter(super::path_param(CAPTURE_PATH, request.path(), "attemptId"))?;
    let parsed = parse_capture_body(body.as_ref())?;
    let idempotency_key = parsed.idempotency_key;
    let attempt = super::load_attempt(&state.pools.main, &link_key, &attempt_id).await?;
    if let Some(token) = &parsed.attempt_token {
        if token != &attempt.reference {
            return Err(ApiError::new(
                403,
                "ATTEMPT_TOKEN_MISMATCH",
                "The attempt token does not match this payment attempt",
            ));
        }
    }
    if attempt.status == "SUCCEEDED" {
        return Ok(json_ok(&json!({
            "attemptId": attempt.id.to_string(),
            "reference": attempt.reference,
            "status": attempt.status,
            "substatus": attempt.substatus,
            "publicOutputs": attempt.public_outputs.unwrap_or_else(|| json!({})),
        })));
    }
    if !capture_status_is_pending(&attempt.status) {
        return Err(ApiError::new(
            409,
            "ATTEMPT_NOT_CAPTURABLE",
            "The attempt is not awaiting capture",
        ));
    }
    let attempt_row = domain_attempt(state, &attempt.id.to_string()).await?;
    let engine = state.checkout.engine(&attempt_row).await?;
    let result = engine
        .capture(&attempt_row.id)
        .await
        .map_err(engine_api_error)?;
    let client_action = result
        .client_action
        .as_ref()
        .map(client_action_payload)
        .filter(|action| !action.is_null());
    if let Err(error) = super::service::persist_attempt_details(
        &state.pools.main,
        attempt.id,
        &result.attempt,
        client_action.as_ref(),
        &result.outputs,
    )
    .await
    {
        tracing::warn!(%error, attempt = %attempt.id, "capture details were not persisted");
    }
    if let Err(error) = audit_capture(
        state,
        &attempt,
        &attempt_row,
        result.status.as_str(),
        idempotency_key.as_deref(),
    )
    .await
    {
        tracing::warn!(%error, attempt = %attempt.id, "capture audit was not written");
    }
    Ok(json_ok(&json!({
        "attemptId": attempt.id.to_string(),
        "reference": attempt.reference,
        "status": result.status.as_str(),
        "substatus": result.substatus,
        "canonicalError": result.canonical_error,
        "settlement": result.settlement.map(|settlement| match settlement {
            pg_flow_engine::engine::Settlement::Normal => "NORMAL",
            pg_flow_engine::engine::Settlement::Suspense => "SUSPENSE",
        }),
        "clientAction": client_action.unwrap_or(Value::Null),
        "publicOutputs": Value::Object(result.outputs),
    })))
}

const SYSTEM_AUDIT_ACTOR_EMAIL: &str = "system-drafter@payment-gateway.internal";

/// Resolve (or create) the canonical disabled automation principal for a payer-initiated action
/// that has no staff session. The audit row records the system actor rather than inventing a user.
async fn resolve_system_audit_actor(conn: &mut PgConnection) -> Result<AuditActor, ApiError> {
    let existing: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM users WHERE email = $1 LIMIT 1")
            .bind(SYSTEM_AUDIT_ACTOR_EMAIL)
            .fetch_optional(&mut *conn)
            .await
            .map_err(database_error)?;
    let id = match existing {
        Some(id) => id,
        None => {
            let id = Uuid::now_v7();
            let now = Utc::now().naive_utc();
            sqlx::query(
                "INSERT INTO users \
                    (id, created_at, updated_at, email, role, authorities_map, app_scope_ids, \
                     is_maker, is_checker, mfa_required, status) \
                 VALUES ($1, $2, $2, $3, 'OPERATOR'::\"UserRole\", '{}'::jsonb, '[]'::jsonb, \
                         false, false, false, 'ACTIVE'::\"UserStatus\") \
                 ON CONFLICT (email) DO NOTHING",
            )
            .bind(id)
            .bind(now)
            .bind(SYSTEM_AUDIT_ACTOR_EMAIL)
            .execute(&mut *conn)
            .await
            .map_err(database_error)?;
            sqlx::query_scalar("SELECT id FROM users WHERE email = $1 LIMIT 1")
                .bind(SYSTEM_AUDIT_ACTOR_EMAIL)
                .fetch_one(&mut *conn)
                .await
                .map_err(database_error)?
        }
    };
    Ok(AuditActor {
        id,
        role: "SYSTEM".to_owned(),
        email: None,
        merchant_id: None,
        request_id: None,
        client_ip: None,
        user_agent: None,
    })
}

async fn audit_capture(
    state: &AppState,
    attempt: &super::LoadedAttempt,
    attempt_row: &Attempt,
    status: &str,
    idempotency_key: Option<&str>,
) -> Result<(), ApiError> {
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    let actor = resolve_system_audit_actor(&mut tx).await?;
    crate::routes::write_support::write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "PAYMENT_CAPTURED",
        "PAYMENT_ATTEMPT",
        &attempt.id.to_string(),
        json!({ "status": attempt.status }),
        json!({
            "status": status,
            "reference": attempt.reference,
            "routeId": attempt_row.route_id,
            "idempotencyKey": idempotency_key,
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok(())
}

/// `POST /internal/admin/checkout/pay/:linkKey/logs/:attemptId/settlement-fetch` (`E-F07`).
///
/// This is the staff inquiry path for `SETTLEMENT_FETCH` gateways. The admin/merchant edges do not
/// forward it yet (the checkout edge deliberately does not expose a read-only statement phase to a
/// payer); a signed-in operator calls the core route over mTLS with `finance:read`.
fn settlement_fetch_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match settlement_fetch_inner(state, request, payload).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn settlement_fetch_inner(
    state: &AppState,
    request: &HttpRequest,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let link_key = super::link_key_parameter(super::path_param(
        SETTLEMENT_FETCH_PATH,
        request.path(),
        "linkKey",
    ))?;
    let attempt_id = super::attempt_id_parameter(super::path_param(
        SETTLEMENT_FETCH_PATH,
        request.path(),
        "attemptId",
    ))?;
    let parsed = parse_settlement_fetch_body(body.as_ref())?;
    let attempt = super::load_attempt(&state.pools.main, &link_key, &attempt_id).await?;
    if let Some(token) = &parsed.attempt_token {
        if token != &attempt.reference {
            return Err(ApiError::new(
                403,
                "ATTEMPT_TOKEN_MISMATCH",
                "The attempt token does not match this payment attempt",
            ));
        }
    }
    let attempt_row = domain_attempt(state, &attempt.id.to_string()).await?;
    let engine = state.checkout.engine(&attempt_row).await?;
    let outputs = engine
        .fetch_settlement(&attempt_row.id, &parsed.input)
        .await
        .map_err(engine_api_error)?;
    if !outputs.is_empty() {
        // `payment_attempts.public_outputs` is the canonical hydration snapshot.
        if let Err(error) = sqlx::query(
            "UPDATE payment_attempts
                SET public_outputs = COALESCE(public_outputs, '{}'::jsonb) || $2::jsonb,
                    updated_at = now()
              WHERE id = $1",
        )
        .bind(attempt.id)
        .bind(Value::Object(outputs.clone()))
        .execute(&state.pools.main)
        .await
        {
            tracing::warn!(%error, attempt = %attempt.id, "settlement outputs were not persisted");
        }
    }
    let mut merged_outputs = attempt
        .public_outputs
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    merged_outputs.extend(outputs.clone());
    if let Err(error) = super::service::persist_attempt_details(
        &state.pools.main,
        attempt.id,
        &attempt_row,
        None,
        &merged_outputs,
    )
    .await
    {
        tracing::warn!(%error, attempt = %attempt.id, "settlement details were not persisted");
    }
    Ok(json_ok(&json!({
        "attemptId": attempt.id.to_string(),
        "reference": attempt.reference,
        "status": attempt.status,
        "publicOutputs": Value::Object(outputs),
    })))
}

// ---- client event --------------------------------------------------------------------------

/// Port of `route.post("/pay/:linkKey/logs/:attemptId/client-event", …)` (`checkout.ts:1737`).
fn client_event_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match client_event_inner(state, request, payload).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn client_event_inner(
    state: &AppState,
    request: &HttpRequest,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let link_key = super::link_key_parameter(super::path_param(
        CLIENT_EVENT_PATH,
        request.path(),
        "linkKey",
    ))?;
    let attempt_id = super::attempt_id_parameter(super::path_param(
        CLIENT_EVENT_PATH,
        request.path(),
        "attemptId",
    ))?;
    let event = parse_client_event_body(body.as_ref())?;
    let attempt = super::load_attempt(&state.pools.main, &link_key, &attempt_id).await?;
    if attempt.status == "SUCCEEDED" {
        return Ok(json_ok(&json!({
            "attemptId": attempt.id.to_string(),
            "status": attempt.status,
        })));
    }
    // A browser callback is only a hint: the engine inquires and trusts verified facts only.
    let attempt_row = domain_attempt(state, &attempt.id.to_string()).await?;
    let engine = state.checkout.engine(&attempt_row).await?;
    let result = engine
        .inquire(&attempt_row.id)
        .await
        .map_err(engine_api_error)?;
    let status = current_status(&state.pools.main, attempt.id)
        .await?
        .unwrap_or_else(|| result.status.as_str().to_owned());
    Ok(json_ok(&json!({
        "attemptId": attempt.id.to_string(),
        "status": status,
        "event": event,
    })))
}

// ---- return (POST) -------------------------------------------------------------------------

/// Port of `route.post("/return/:attemptToken", handleReturn)` (`checkout.ts:1794`).
fn return_post_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match return_inner(state, request, Some(payload)).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

/// Shared `handleReturn` for `GET` and `POST /internal/checkout/return/:attemptToken`.
pub(super) async fn return_inner(
    state: &AppState,
    request: &HttpRequest,
    payload: Option<Payload>,
) -> Result<HttpResponse, ApiError> {
    // The TS handler ignores the body, but `express.json` parses it first on POST and a malformed
    // body is the parser's 400 before the handler runs. GET has no body parser.
    if let Some(payload) = payload {
        let _ = read_json_body(request, payload).await?;
    }
    let attempt_token = super::path_param(RETURN_POST_PATH, request.path(), "attemptToken")
        .map(super::percent_decode)
        .unwrap_or_default();
    let row = sqlx::query(
        "SELECT id, reference, status::text AS status
           FROM payment_attempts
          WHERE reference = $1",
    )
    .bind(&attempt_token)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let Some(row) = row else {
        return Err(ApiError::new(
            404,
            "PAYMENT_ATTEMPT_NOT_FOUND",
            "The attempt token is not recognised",
        ));
    };
    let id = super::get_uuid(&row, "id")?;
    let reference = super::get_string(&row, "reference")?;
    let initial_status = super::get_string(&row, "status")?;
    let mut inquired_status = None;
    // `engine.inquire` returns immediately for a SUCCEEDED attempt (no VERIFY phase), so skipping
    // it here is observationally identical and avoids binding egress for a settled payment.
    if initial_status != "SUCCEEDED"
        && super::return_cooldown::reserve(
            state.checkout.return_inquiry().as_ref(),
            id,
            RETURN_INQUIRY_COOLDOWN,
        )
        .await
    {
        let attempt_row = domain_attempt(state, &id.to_string()).await?;
        let engine = state.checkout.engine(&attempt_row).await?;
        let result = engine
            .inquire(&attempt_row.id)
            .await
            .map_err(engine_api_error)?;
        inquired_status = Some(result.status.as_str().to_owned());
    }
    let status = current_status(&state.pools.main, id)
        .await?
        .or(inquired_status)
        .unwrap_or(initial_status);
    Ok(json_ok(&json!({
        "attemptId": id.to_string(),
        "reference": reference,
        "status": status,
        "redirect": format!("/pay/{reference}/status"),
    })))
}

// ---- sandbox writes ------------------------------------------------------------------------

/// `loadLink` + `assertSandboxLink`, after the caller has parsed its parameters and body
/// (the TS handlers parse before the link read).
async fn load_sandbox_link(
    state: &AppState,
    link_key: &str,
) -> Result<super::LoadedLink, ApiError> {
    let link = match super::load_link(&state.pools.main, link_key).await? {
        Some(link) => link,
        None => {
            return Err(ApiError::new(
                404,
                "PAYMENT_LINK_NOT_FOUND",
                "The payment link does not exist",
            ))
        }
    };
    super::assert_sandbox_link(state, &link)?;
    Ok(link)
}

/// Port of `route.post("/pay/:linkKey/logs/:attemptId/sandbox-simulate", …)`
/// (`checkout.ts:2198`).
fn sandbox_simulate_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match sandbox_simulate_inner(state, request, payload).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn sandbox_simulate_inner(
    state: &AppState,
    request: &HttpRequest,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let link_key = super::link_key_parameter(super::path_param(
        SANDBOX_SIMULATE_PATH,
        request.path(),
        "linkKey",
    ))?;
    let attempt_id = super::attempt_id_parameter(super::path_param(
        SANDBOX_SIMULATE_PATH,
        request.path(),
        "attemptId",
    ))?;
    let action = parse_sandbox_simulate_body(body.as_ref())?;
    load_sandbox_link(state, &link_key).await?;
    let attempt = super::load_attempt(&state.pools.main, &link_key, &attempt_id).await?;
    let reference = attempt
        .provider_reference
        .clone()
        .unwrap_or_else(|| attempt.reference.clone());
    let client = SandboxClient::from_env();
    let result = client.simulate_action(&reference, &action).await?;
    let mut response = Map::new();
    response.insert("ok".to_owned(), Value::Bool(true));
    response.insert("action".to_owned(), Value::String(action));
    if let Some(transaction_id) = result.get("transactionId") {
        response.insert("transactionId".to_owned(), transaction_id.clone());
    }
    response.insert(
        "attemptId".to_owned(),
        Value::String(attempt.id.to_string()),
    );
    Ok(json_ok(&Value::Object(response)))
}

/// Port of `route.post("/pay/:linkKey/sandbox-accounts", …)` (`checkout.ts:2105`).
fn sandbox_create_account_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match sandbox_create_account_inner(state, request, payload).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn sandbox_create_account_inner(
    state: &AppState,
    request: &HttpRequest,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let link_key = super::link_key_parameter(super::path_param(
        super::SANDBOX_ACCOUNTS_PATH,
        request.path(),
        "linkKey",
    ))?;
    let mut account = parse_sandbox_create_body(body.as_ref())?;
    let link = load_sandbox_link(state, &link_key).await?;
    account.insert(
        "merchantId".to_owned(),
        Value::String(link.merchant_id.to_string()),
    );
    let client = SandboxClient::from_env();
    let created = client.create_account(&Value::Object(account)).await?;
    Ok(json_response(
        StatusCode::CREATED,
        &json!({ "account": super::sandbox_account_payload(&created) }),
    ))
}

/// Port of `route.patch("/pay/:linkKey/sandbox-accounts/:accountId", …)` (`checkout.ts:2135`).
fn sandbox_adjust_account_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match sandbox_adjust_account_inner(state, request, payload).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn sandbox_adjust_account_inner(
    state: &AppState,
    request: &HttpRequest,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let link_key = super::link_key_parameter(super::path_param(
        SANDBOX_ACCOUNT_PATH,
        request.path(),
        "linkKey",
    ))?;
    let account_id = super::account_id_parameter(super::path_param(
        SANDBOX_ACCOUNT_PATH,
        request.path(),
        "accountId",
    ))?;
    let patch = parse_sandbox_patch_body(body.as_ref())?;
    let link = load_sandbox_link(state, &link_key).await?;
    let merchant_id = link.merchant_id.to_string();
    let client = SandboxClient::from_env();
    let account = client
        .adjust_account(&account_id, &Value::Object(patch), Some(&merchant_id))
        .await?;
    Ok(json_ok(
        &json!({ "account": super::sandbox_account_payload(&account) }),
    ))
}

// ---- Fake Rails write client ---------------------------------------------------------------

/// `FakeRailsControlClient` default (`controlBaseUrl`).
const DEFAULT_CONTROL_URL: &str = "http://127.0.0.1:4104";
/// The TS client's `AbortController` budget.
const CONTROL_TIMEOUT: Duration = Duration::from_secs(10);
/// A bounded response buffer.
const MAX_CONTROL_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

/// The Fake Rails v2 control-plane write half (`createAccount`, `adjustAccount`,
/// `simulateAction`).
///
/// The shared read client keeps its fields private, so this module carries the same minimal
/// HTTP/1.1 transport the checkout read route and the Sandbox module use
/// (`DEV-CHECKOUT-SANDBOX-CLIENT-01`).
#[derive(Debug, Clone)]
struct SandboxClient {
    base: String,
    base_path: String,
    host_header: String,
    host: String,
    port: u16,
    token: Option<String>,
}

impl SandboxClient {
    /// `new FakeRailsControlClient()`.
    fn from_env() -> Self {
        let configured = std::env::var("FAKE_RAILS_CONTROL_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                std::env::var("FAKE_RAILS_PUBLIC_BASE_URL")
                    .ok()
                    .filter(|value| !value.trim().is_empty())
            })
            .unwrap_or_else(|| DEFAULT_CONTROL_URL.to_owned());
        let token = std::env::var("FAKE_RAILS_CONTROL_TOKEN")
            .ok()
            .filter(|value| !value.is_empty());
        Self::parse(&configured, token)
    }

    fn parse(base: &str, token: Option<String>) -> Self {
        let base = base.trim().trim_end_matches('/').to_owned();
        match url::Url::parse(&base) {
            Ok(parsed)
                if parsed.scheme() == "http"
                    && parsed.host_str().is_some()
                    && parsed.port_or_known_default().is_some() =>
            {
                let host = parsed.host_str().unwrap_or_default().to_owned();
                let port = parsed.port_or_known_default().unwrap_or(80);
                let host_header = if port == 80 {
                    host.clone()
                } else {
                    format!("{host}:{port}")
                };
                let base_path = parsed.path().trim_end_matches('/').to_owned();
                Self {
                    base,
                    base_path,
                    host_header,
                    host,
                    port,
                    token,
                }
            }
            _ => Self {
                base,
                base_path: String::new(),
                host_header: String::new(),
                host: String::new(),
                port: 0,
                token,
            },
        }
    }

    /// `request<T>()` with the TS error mapping.
    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, ApiError> {
        let body_text = body.map(Value::to_string);
        let (status, bytes) = self
            .send(method, path, body_text.as_deref().map(str::as_bytes))
            .await?;
        let payload: Value = if String::from_utf8_lossy(&bytes).trim().is_empty() {
            Value::Object(Map::new())
        } else {
            serde_json::from_slice(&bytes).map_err(|_| {
                ApiError::new(
                    502,
                    "FAKE_RAILS_UNAVAILABLE",
                    "The Fake Rails emulator is unreachable: invalid JSON body",
                )
            })?
        };
        if (200..300).contains(&status) {
            return Ok(payload);
        }
        let code = payload
            .get("code")
            .and_then(Value::as_str)
            .or_else(|| payload.get("error").and_then(Value::as_str))
            .unwrap_or("FAKE_RAILS_CONTROL_ERROR")
            .to_owned();
        let message = payload
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Fake Rails answered {status}"));
        let mapped = if status == 404 {
            404
        } else if status >= 500 {
            502
        } else {
            status
        };
        Err(ApiError::new(mapped, code, message))
    }

    async fn get_account(&self, account_id: &str) -> Result<Option<Value>, ApiError> {
        match self
            .request(
                "GET",
                &format!("/accounts/{}", encode_component(account_id)),
                None,
            )
            .await
        {
            Ok(payload) => Ok(payload.get("account").cloned()),
            Err(error) if error.status == 404 => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// `createAccount(input)`.
    ///
    /// A 2xx answer without `account` makes the TS route throw on `account.id` (500), so it is
    /// mapped to `500 SERVER_ERROR` here rather than returning an empty body.
    async fn create_account(&self, input: &Value) -> Result<Value, ApiError> {
        let payload = self.request("POST", "/accounts", Some(input)).await?;
        require_account(&payload)
    }

    /// `adjustAccount(accountId, patch, merchantId)` including `assertMerchantAccount`.
    async fn adjust_account(
        &self,
        account_id: &str,
        patch: &Value,
        merchant_id: Option<&str>,
    ) -> Result<Value, ApiError> {
        let Some(account) = self.get_account(account_id).await? else {
            return Err(ApiError::new(
                404,
                "FAKE_ACCOUNT_NOT_FOUND",
                format!("Fake account {account_id} not found"),
            ));
        };
        if let Some(merchant_id) = merchant_id.filter(|value| !value.is_empty()) {
            match account
                .get("merchant_id")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
            {
                None => return Err(ApiError::new(
                    403,
                    "FAKE_ACCOUNT_GLOBAL_READONLY",
                    "The shared Fake Rails preset is read-only; duplicate it into the merchant \
                         sandbox before editing",
                )),
                Some(owner) if owner != merchant_id => {
                    return Err(ApiError::new(
                        403,
                        "FAKE_ACCOUNT_FORBIDDEN",
                        "The test account belongs to another merchant",
                    ))
                }
                Some(_) => {}
            }
        }
        let payload = self
            .request(
                "PATCH",
                &format!("/accounts/{}", encode_component(account_id)),
                Some(patch),
            )
            .await?;
        require_account(&payload)
    }

    /// `simulateAction(reference, action)`.
    async fn simulate_action(&self, reference: &str, action: &str) -> Result<Value, ApiError> {
        self.request(
            "POST",
            &format!(
                "/checkout-helper/{}/simulate-action",
                encode_component(reference)
            ),
            Some(&json!({ "action": action })),
        )
        .await
    }

    async fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<&[u8]>,
    ) -> Result<(u16, Vec<u8>), ApiError> {
        if self.host.is_empty() || self.port == 0 {
            return Err(ApiError::new(
                502,
                "FAKE_RAILS_UNAVAILABLE",
                format!(
                    "The Fake Rails emulator is unreachable: unsupported control URL '{}'",
                    self.base
                ),
            ));
        }
        let target = format!("{}/control{path}", self.base_path);
        let request = build_request(
            method,
            &target,
            &self.host_header,
            self.token.as_deref(),
            body,
        );
        let exchange = async {
            let mut stream = TcpStream::connect((self.host.as_str(), self.port))
                .await
                .map_err(transport_error)?;
            stream.write_all(&request).await.map_err(transport_error)?;
            stream.flush().await.map_err(transport_error)?;
            let mut buffer = Vec::new();
            let mut chunk = [0_u8; 16 * 1024];
            loop {
                let read = stream.read(&mut chunk).await.map_err(transport_error)?;
                if read == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..read]);
                if buffer.len() > MAX_CONTROL_RESPONSE_BYTES {
                    return Err(ApiError::new(
                        502,
                        "FAKE_RAILS_UNAVAILABLE",
                        "The Fake Rails emulator answered more than the 8 MiB response cap",
                    ));
                }
            }
            parse_response(&buffer)
        };
        timeout(CONTROL_TIMEOUT, exchange).await.map_err(|_| {
            ApiError::new(
                502,
                "FAKE_RAILS_UNAVAILABLE",
                "The Fake Rails emulator is unreachable: request timed out",
            )
        })?
    }
}

/// `payload.account` of a 2xx Fake Rails answer, or the TS route's `500 SERVER_ERROR` when the
/// emulator omitted it.
fn require_account(payload: &Value) -> Result<Value, ApiError> {
    payload
        .get("account")
        .cloned()
        .ok_or_else(ApiError::server_error)
}

fn transport_error(error: std::io::Error) -> ApiError {
    ApiError::new(
        502,
        "FAKE_RAILS_UNAVAILABLE",
        format!("The Fake Rails emulator is unreachable: {error}"),
    )
}

/// One HTTP/1.1 request. Pure so the framing (content length, token sanitising) is unit-tested.
fn build_request(
    method: &str,
    target: &str,
    host_header: &str,
    token: Option<&str>,
    body: Option<&[u8]>,
) -> Vec<u8> {
    let mut head = format!(
        "{method} {target} HTTP/1.1\r\nHost: {host_header}\r\naccept: application/json\r\n\
         connection: close\r\n"
    );
    if let Some(body) = body {
        head.push_str("content-type: application/json\r\n");
        head.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    if let Some(token) = token {
        // A header value cannot contain CR/LF; the token comes from configuration.
        let sanitized: String = token
            .chars()
            .filter(|character| !matches!(character, '\r' | '\n'))
            .collect();
        head.push_str(&format!("x-fake-rails-control-token: {sanitized}\r\n"));
    }
    head.push_str("\r\n");
    let mut request = head.into_bytes();
    if let Some(body) = body {
        request.extend_from_slice(body);
    }
    request
}

fn parse_response(raw: &[u8]) -> Result<(u16, Vec<u8>), ApiError> {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| {
            ApiError::new(
                502,
                "FAKE_RAILS_UNAVAILABLE",
                "The Fake Rails emulator is unreachable: malformed HTTP response",
            )
        })?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| {
            ApiError::new(
                502,
                "FAKE_RAILS_UNAVAILABLE",
                "The Fake Rails emulator is unreachable: malformed status line",
            )
        })?;
    let mut headers: HashMap<String, String> = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    let body = &raw[split + 4..];
    let chunked = headers
        .get("transfer-encoding")
        .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"));
    let body = if chunked {
        decode_chunked(body)?
    } else {
        body.to_vec()
    };
    Ok((status, body))
}

fn decode_chunked(mut body: &[u8]) -> Result<Vec<u8>, ApiError> {
    let mut decoded = Vec::new();
    while let Some(line_end) = body.windows(2).position(|window| window == b"\r\n") {
        let size_text = String::from_utf8_lossy(&body[..line_end]);
        let size = usize::from_str_radix(size_text.trim(), 16).unwrap_or(0);
        body = &body[line_end + 2..];
        if size == 0 {
            break;
        }
        if body.len() < size {
            return Err(ApiError::new(
                502,
                "FAKE_RAILS_UNAVAILABLE",
                "The Fake Rails emulator is unreachable: truncated chunked response",
            ));
        }
        decoded.extend_from_slice(&body[..size]);
        body = &body[(size + 2).min(body.len())..];
    }
    Ok(decoded)
}

/// `encodeURIComponent` (unreserved marks kept, everything else `%XX`).
fn encode_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if keep {
            encoded.push(char::from(*byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details<T: std::fmt::Debug>(result: &Result<T, ApiError>) -> &Value {
        result
            .as_ref()
            .expect_err("expected a validation failure")
            .details
            .as_ref()
            .expect("details")
    }

    #[test]
    fn confirm_missing_key_reports_the_zod_issue_verbatim() {
        let error = parse_confirm_body(Some(&json!({}))).expect_err("missing key");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_BODY");
        assert_eq!(error.message, "Invalid request data");
        assert_eq!(
            error.details,
            Some(json!([{
                "path": ["idempotencyKey"],
                "code": "invalid_type",
                "message": "Invalid input: expected string, received undefined",
            }]))
        );
    }

    #[test]
    fn confirm_accepts_otp_and_a_record_evidence_document() {
        let body = parse_confirm_body(Some(&json!({
            "otp": "1234",
            "evidence": {"anything": [1, 2]},
            "idempotencyKey": "abcdefgh",
        })))
        .expect("valid");
        assert_eq!(
            body,
            ConfirmBody {
                otp: Some("1234".to_owned()),
                idempotency_key: "abcdefgh".to_owned(),
            }
        );
    }

    #[test]
    fn confirm_rejects_a_bad_otp_with_the_regex_message() {
        let result = parse_confirm_body(Some(&json!({
            "otp": "12",
            "idempotencyKey": "abcdefgh",
        })));
        assert_eq!(
            details(&result),
            &json!([{
                "path": ["otp"],
                "code": "invalid_format",
                "message": pattern_message(OTP_PATTERN),
            }])
        );
    }

    #[test]
    fn confirm_evidence_key_over_64_units_is_an_invalid_key_issue() {
        let long_key = "k".repeat(65);
        let result = parse_confirm_body(Some(&json!({
            "evidence": { long_key.clone(): 1 },
            "idempotencyKey": "abcdefgh",
        })));
        let items = details(&result).as_array().expect("array");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["code"], json!("invalid_key"));
        assert_eq!(items[0]["message"], json!("Invalid key in record"));
        assert_eq!(items[0]["path"], json!(["evidence", long_key]));
    }

    #[test]
    fn confirm_rejects_unknown_keys_after_the_shape_issues() {
        let result = parse_confirm_body(Some(&json!({"foo": 1})));
        let items = details(&result).as_array().expect("array");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["path"], json!(["idempotencyKey"]));
        assert_eq!(items[1]["code"], json!("unrecognized_keys"));
        assert_eq!(items[1]["message"], json!("Unrecognized key: \"foo\""));
    }

    #[test]
    fn resend_and_cancel_treat_an_absent_or_null_body_as_empty() {
        assert!(parse_resend_body(None).is_ok());
        assert!(parse_resend_body(Some(&Value::Null)).is_ok());
        assert!(parse_cancel_body(None).is_ok());
        assert!(parse_cancel_body(Some(&Value::Null)).is_ok());
        assert!(parse_resend_body(Some(&json!({"idempotencyKey": "abcdefgh"}))).is_ok());
        assert!(parse_cancel_body(Some(&json!({"reason": "changed my mind"}))).is_ok());

        let result = parse_resend_body(Some(&json!({"idempotencyKey": "short"})));
        assert_eq!(
            details(&result),
            &json!([{
                "path": ["idempotencyKey"],
                "code": "too_small",
                "message": "Too small: expected string to have >=8 characters",
            }])
        );

        let result = parse_cancel_body(Some(&json!({"reason": "x".repeat(257)})));
        assert_eq!(
            details(&result),
            &json!([{
                "path": ["reason"],
                "code": "too_big",
                "message": "Too big: expected string to have <=256 characters",
            }])
        );
    }

    #[test]
    fn capture_and_settlement_bodies_validate_the_attempt_token_and_input() {
        let capture = parse_capture_body(Some(&json!({
            "attemptToken": "PG-REF-0001",
            "idempotencyKey": "capture-idem-1",
        })))
        .expect("capture body");
        assert_eq!(capture.attempt_token.as_deref(), Some("PG-REF-0001"));
        assert_eq!(capture.idempotency_key.as_deref(), Some("capture-idem-1"));
        assert!(parse_capture_body(None).is_ok());
        assert!(parse_capture_body(Some(&Value::Null)).is_ok());

        let result = parse_capture_body(Some(&json!({"attemptToken": "short"})));
        assert_eq!(details(&result)[0]["code"], json!("too_small"));
        let result = parse_capture_body(Some(&json!({"amount": "10.0000"})));
        assert_eq!(details(&result)[0]["code"], json!("unrecognized_keys"));
        let result = parse_capture_body(Some(&json!({"idempotencyKey": "bad key!!"})));
        assert_eq!(details(&result)[0]["code"], json!("invalid_format"));

        let settlement = parse_settlement_fetch_body(Some(&json!({
            "attemptToken": "PG-REF-0001",
            "input": {"batch": "2026-12-01"},
        })))
        .expect("settlement body");
        assert_eq!(settlement.input["batch"], json!("2026-12-01"));
        let result = parse_settlement_fetch_body(Some(&json!({"input": []})));
        assert_eq!(details(&result)[0]["path"], json!(["input"]));
    }

    #[test]
    fn capture_only_accepts_a_pending_authorization_or_verification() {
        assert!(capture_status_is_pending("AUTHORIZING"));
        assert!(capture_status_is_pending("UNKNOWN"));
        assert!(capture_status_is_pending("VERIFYING"));
        for status in [
            "CREATED",
            "AWAITING_CUSTOMER",
            "SUCCEEDED",
            "FAILED",
            "CANCELLED",
            "EXPIRED",
            "BLOCKED",
        ] {
            assert!(!capture_status_is_pending(status), "{status}");
        }
    }

    #[test]
    fn client_event_uses_the_zod_enum_wording() {
        let result = parse_client_event_body(Some(&json!({"event": "nope"})));
        assert_eq!(
            details(&result),
            &json!([{
                "path": ["event"],
                "code": "invalid_value",
                "message": "Invalid option: expected one of \"completeCallback\"|\"errorCallback\"|\"widgetEvent\"|\"returnHint\"",
            }])
        );
        assert_eq!(
            parse_client_event_body(Some(&json!({"event": "returnHint"}))).expect("valid"),
            "returnHint"
        );
    }

    #[test]
    fn sandbox_patch_keeps_nullable_fields_and_checks_money() {
        let patch = parse_sandbox_patch_body(Some(&json!({
            "staticOtp": null,
            "presetFault": null,
            "deltaLyd": "-1.5000",
            "quickPreset": "SET_ZERO",
        })))
        .expect("valid");
        assert_eq!(patch.get("staticOtp"), Some(&Value::Null));
        assert_eq!(patch.get("presetFault"), Some(&Value::Null));
        assert_eq!(patch.get("deltaLyd"), Some(&json!("-1.5000")));
        assert_eq!(patch.get("quickPreset"), Some(&json!("SET_ZERO")));

        let result = parse_sandbox_patch_body(Some(&json!({"availableBalanceLyd": "12.12345"})));
        assert_eq!(
            details(&result),
            &json!([{
                "path": ["availableBalanceLyd"],
                "code": "invalid_format",
                "message": pattern_message(MONEY_PATTERN),
            }])
        );
    }

    #[test]
    fn sandbox_create_applies_every_default() {
        let account = parse_sandbox_create_body(Some(&json!({
            "railCode": "edfali",
            "gatewayCode": "edfali",
            "identifier": "0910000000",
            "holderName": "Payer",
        })))
        .expect("valid");
        assert_eq!(account.get("instrumentType"), Some(&json!("MOBILE_WALLET")));
        assert_eq!(account.get("secretPin"), Some(&json!("1234")));
        assert_eq!(
            account.get("availableBalanceLyd"),
            Some(&json!("5000.0000"))
        );
        assert_eq!(account.get("dailyLimitLyd"), Some(&json!("10000.0000")));
        assert_eq!(account.get("status"), Some(&json!("ACTIVE")));
        assert!(!account.contains_key("expiry"));
        assert_eq!(account.get("railCode"), Some(&json!("edfali")));
    }

    #[test]
    fn sandbox_create_reports_shape_issues_before_unknown_keys() {
        let result = parse_sandbox_create_body(Some(&json!({"foo": 1, "bar": 2})));
        let items = details(&result).as_array().expect("array");
        assert_eq!(items.len(), 5);
        assert_eq!(items[0]["path"], json!(["railCode"]));
        assert_eq!(items[1]["path"], json!(["gatewayCode"]));
        assert_eq!(items[2]["path"], json!(["identifier"]));
        assert_eq!(items[3]["path"], json!(["holderName"]));
        assert_eq!(items[4]["code"], json!("unrecognized_keys"));
        assert_eq!(
            items[4]["message"],
            json!("Unrecognized keys: \"foo\", \"bar\"")
        );
    }

    #[test]
    fn sandbox_simulate_requires_a_known_action() {
        let result = parse_sandbox_simulate_body(Some(&json!({"action": "APPROVE"})));
        let message = details(&result)[0]["message"]
            .as_str()
            .expect("message")
            .to_owned();
        assert!(message.starts_with(
            "Invalid option: expected one of \"APPROVE_PUSH_OR_QR\"|\"DECLINE_PUSH_OR_QR\"|"
        ));
        assert!(message.ends_with("\"REPLAY_DUPLICATE_WEBHOOK\"|\"FIRE_TAMPERED_WEBHOOK\""));
        assert_eq!(
            parse_sandbox_simulate_body(Some(&json!({"action": "FIRE_WEBHOOK_NOW"})))
                .expect("valid"),
            "FIRE_WEBHOOK_NOW"
        );
    }

    #[test]
    fn confirm_hash_is_the_lowercase_sha256_of_the_key() {
        assert_eq!(
            confirm_idempotency_hash("confirm-idem-1"),
            "1afbf7f3a6cb75ac6663881ad2d6a6aaa985307d971ba0d2344918b54bd7426a"
        );
        assert_eq!(
            confirm_idempotency_hash("abcdefgh"),
            "9c56cc51b374c3ba189210d5b6d4bf57790d351c96c47c02190ecf1e430635ab"
        );
    }

    #[test]
    fn money_and_otp_patterns_match_the_ts_regexes() {
        assert!(is_money("0", false));
        assert!(is_money("12345678901234", false));
        assert!(is_money("1.0000", false));
        assert!(!is_money("123456789012345", false));
        assert!(!is_money("1.00000", false));
        assert!(!is_money(".5", false));
        assert!(!is_money("5.", false));
        assert!(!is_money("1.2.3", false));
        assert!(!is_money("-1", false));
        assert!(is_money("-1.5", true));
        assert!(!is_money("-", true));
        assert!(is_otp("1234"));
        assert!(is_otp("12345678"));
        assert!(!is_otp("123"));
        assert!(!is_otp("123456789"));
        assert!(!is_otp("\u{0661}\u{0662}\u{0663}\u{0664}"));
        assert!(is_idempotency_key("abc_DEF.1:2-3"));
        assert!(!is_idempotency_key("has space"));
    }

    #[test]
    fn js_length_counts_utf16_code_units() {
        assert_eq!(js_len("abc"), 3);
        assert_eq!(js_len("\u{1F600}"), 2);
    }

    #[test]
    fn client_action_payload_flattens_kind_and_payload() {
        assert_eq!(
            client_action_payload(&json!({
                "type": "HTTP_REDIRECT",
                "payload": {"url": "https://gateway.test/pay"},
            })),
            json!({"kind": "HTTP_REDIRECT", "url": "https://gateway.test/pay"})
        );
        assert_eq!(
            client_action_payload(&json!({"type": "SOMETHING_ELSE", "payload": {}})),
            json!({"kind": "SHOW_OTP_FORM"})
        );
    }

    #[test]
    fn control_request_framing_carries_length_and_a_sanitised_token() {
        let request = build_request(
            "POST",
            "/control/accounts",
            "127.0.0.1:4104",
            Some("tok\r\n"),
            Some(b"{}"),
        );
        let text = String::from_utf8(request).expect("utf8");
        assert!(text.starts_with("POST /control/accounts HTTP/1.1\r\nHost: 127.0.0.1:4104\r\n"));
        assert!(text.contains("content-type: application/json\r\n"));
        assert!(text.contains("content-length: 2\r\n"));
        assert!(text.contains("x-fake-rails-control-token: tok\r\n"));
        assert_eq!(text.matches("x-fake-rails-control-token").count(), 1);
        assert!(text.ends_with("\r\n\r\n{}"));

        let get = build_request("GET", "/control/accounts", "127.0.0.1:4104", None, None);
        let get = String::from_utf8(get).expect("utf8");
        assert!(!get.contains("content-length"));
        assert!(!get.contains("content-type"));
        assert!(!get.contains("x-fake-rails-control-token"));
    }

    #[test]
    fn control_response_parses_plain_and_chunked_bodies() {
        let (status, body) = parse_response(
            b"HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}",
        )
        .expect("plain");
        assert_eq!(status, 201);
        assert_eq!(body, b"{}");

        let (status, body) = parse_response(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n",
        )
        .expect("chunked");
        assert_eq!(status, 200);
        assert_eq!(body, b"{}");
    }

    #[test]
    fn routes_are_public_checkout_json_routes() {
        let routes = routes();
        assert_eq!(
            routes.len(),
            10,
            "capture and staff settlement-fetch were added"
        );
        // `settlement-fetch` is staff-only (Session + finance:read); every other route in this
        // module is an anonymous payer route.
        let public: Vec<_> = routes
            .iter()
            .filter(|route| route.policy.authn == Authn::None)
            .collect();
        assert_eq!(public.len(), 9);
        let expected = [
            ("POST", CONFIRM_PATH),
            ("POST", RESEND_PATH),
            ("POST", CANCEL_PATH),
            ("POST", CAPTURE_PATH),
            ("POST", CLIENT_EVENT_PATH),
            ("POST", RETURN_POST_PATH),
            ("POST", SANDBOX_SIMULATE_PATH),
            ("POST", super::super::SANDBOX_ACCOUNTS_PATH),
            ("PATCH", SANDBOX_ACCOUNT_PATH),
        ];
        for (route, (method, path)) in public.iter().zip(expected) {
            assert_eq!(route.policy.method, method);
            assert_eq!(route.policy.path, path);
            assert_eq!(route.policy.channel, Channel::Checkout);
            assert_eq!(route.policy.authn, Authn::None);
            assert_eq!(route.policy.rate_class, RateClass::Public);
            assert!(route.policy.authorities.is_empty());
            assert_eq!(
                route.policy.body,
                BodyRule::Json {
                    limit: MAX_JSON_BODY_BYTES_DEFAULT
                }
            );
            assert!(route
                .policy
                .ts_origin
                .starts_with("core-back/api/internal/checkout.ts:"));
            assert!(matches!(route.handler, Handler::Custom(_)));
            assert_eq!(route.guard, PrincipalGuard::None);
        }
    }
}
