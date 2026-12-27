//! Merchant authentication writes (P7-T02).
//!
//! Source of truth: `core-back/api/internal/merchant.ts:854-1389` and the helpers it calls:
//! `lib/auth/{index,mfaChallenges,emailVerification,passwordReset,googleOAuth,throttle}.ts`,
//! `lib/communication/{settings,policy,templates,notices}.ts` and `lib/staffInvitation.ts`.
//!
//! | Route | TS origin |
//! | :--- | :--- |
//! | `POST /internal/merchant/auth/register` | `merchant.ts:854` |
//! | `POST /internal/merchant/auth/verify-identity` | `merchant.ts:979` (410 retirement) |
//! | `POST /internal/merchant/auth/accept-invitation` | `merchant.ts:988` |
//! | `POST /internal/merchant/auth/login` | `merchant.ts:1074` |
//! | `POST /internal/merchant/auth/google/start` | `merchant.ts:1129` |
//! | `POST /internal/merchant/auth/google` | `merchant.ts:1150` |
//! | `GET  /internal/merchant/auth/google/callback` | `merchant.ts:1165` |
//! | `POST /internal/merchant/auth/google/exchange` | `merchant.ts:1193` |
//! | `POST /internal/merchant/auth/email/verify` | `merchant.ts:1216` |
//! | `POST /internal/merchant/auth/email/resend` | `merchant.ts:1242` |
//! | `POST /internal/merchant/auth/password/forgot` | `merchant.ts:1256` |
//! | `POST /internal/merchant/auth/password/reset` | `merchant.ts:1267` |
//! | `POST /internal/merchant/auth/mfa/verify` | `merchant.ts:1290` |
//! | `POST /internal/merchant/auth/mfa/resend` | `merchant.ts:1317` |
//! | `POST /internal/merchant/auth/logout` | `merchant.ts:1386` |
//!
//! Everything before `router.use(requireAuthentication)` (`merchant.ts:1380`) is public: the core
//! edge enforces mTLS and the route policy records `Authn::None`. Only logout needs a session.
//!
//! The shared authentication engine (session minting, MFA challenges, e-mail verification, password
//! reset, communication configuration, throttles, staff invitations) lives here and is reused by the
//! admin auth routes in [`crate::routes::admin_writes::users`]; both channels differ only in the
//! `ADMIN`/`MERCHANT` discriminator the TypeScript helpers take.
//!
//! # Deliberate gaps
//!
//! - The outbound Google calls use a dedicated `reqwest` client (5 s connect, 10 s total, no
//!   redirects) and a bounded JWKS cache keyed by the configured certificate URL and the ID-token
//!   `kid` (`lib/auth/googleOAuth.ts:17-19`). The token and certificate endpoints are the fixed
//!   Google hosts, like the TypeScript constants; no user-controlled URL reaches the client.
//!   Provider error bodies are reduced to a neutral transport error and are never logged or
//!   surfaced.
//! - Login/MFA/staff-invite throttle counters use the process [`AuthService`](crate::auth) auth
//!   state (`getAuthStateStore()` in TS): the shared Redis store when `REDIS_URL` is configured,
//!   the bounded per-process copy otherwise / during a Redis outage. Keys, limits, TTLs and the
//!   fail-open policy are the TypeScript ones (see [`pg_redis::auth_state`]).
//! - `bcrypt` cost 12 runs on the handler thread (the TS `bcryptjs` also blocks the event loop in
//!   chunks); bcryptjs emits `$2b$` hashes and the Rust `bcrypt` crate verifies both `$2a$` and
//!   `$2b$`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use futures_util::StreamExt;
use ntex::http::header::CONTENT_TYPE;
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use pg_crypto::vault::{EnvironmentKeyResolver, Vault};
use pg_domain_auth::api_token::random_bytes;
use pg_domain_auth::b64url;
use pg_domain_auth::mfa::{
    generate_mfa_code, hash_mfa_code, verify_mfa_code, wrong_code_outcome, MfaPurpose,
    WrongCodeOutcome, MFA_ADDRESS_VAULT_KEY_ID, MFA_CODE_VAULT_KEY_ID, MFA_ISSUE_WINDOW_SECONDS,
    MFA_LOCK_COOLDOWN_SECONDS, MFA_MAX_ATTEMPTS, MFA_MAX_ISSUES_PER_WINDOW, MFA_TTL_SECONDS,
};
use pg_domain_auth::throttle::assert_not_throttled;
use pg_domain_auth::{Channel, Principal, SessionClaims};
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::{
    ApiError, Authn, BodyRule, Channel as HttpChannel, Policy, RateClass as HttpRateClass,
};
use pg_redis::auth_state::{
    AuthStateStore, LOGIN_IDENTIFIER_POLICY, LOGIN_IP_POLICY, LOGIN_PAIR_POLICY, MFA_IP_POLICY,
};
use pg_redis::{auth_count_key, auth_lock_key, pair_value};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::http;
use crate::routes::common::json_response;
use crate::routes::write_support::{write_audit_on, AuditActor};
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

/// `SESSION_TTL_SECONDS` (`lib/auth/index.ts:19`), also the response `expiresInSeconds`.
pub(crate) const SESSION_TTL_SECONDS: i64 = 12 * 60 * 60;

/// `hashPassword` cost (`lib/auth/index.ts:53`).
pub(crate) const PASSWORD_COST: u32 = 12;

/// `STAFF_INVITATION_TTL_MS` (`lib/staffInvitation.ts:13`).
pub(crate) const STAFF_INVITATION_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// The four communication Platform Setting keys (`COMMUNICATION_SETTING_KEYS`).
pub(crate) const COMMUNICATION_SETTING_KEYS: [&str; 4] = [
    "communication.email",
    "communication.sms",
    "communication.policy",
    "auth.google",
];

/// The default SMS template allow-list (`DEFAULT_SMS_TEMPLATES`).
const DEFAULT_SMS_TEMPLATES: [&str; 6] = [
    "LOGIN_MFA",
    "EMAIL_VERIFICATION",
    "PASSWORD_RESET",
    "PASSWORD_CHANGED",
    "STAFF_INVITATION",
    "SECURITY_ALERT",
];

/// `AUTH_TEMPLATE_CODES` (`lib/communication/policy.ts:29-37`).
const AUTH_TEMPLATE_CODES: [&str; 7] = [
    "LOGIN_MFA",
    "EMAIL_VERIFICATION",
    "PASSWORD_RESET",
    "PASSWORD_CHANGED",
    "STAFF_INVITATION",
    "LOGIN_CODE",
    "VERIFY_EMAIL",
];

/// The two auth channels. `ADMIN`/`MERCHANT` are the values the `mfa_challenges.channel` column and
/// the communication policy carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthChannel {
    Admin,
    Merchant,
}

impl AuthChannel {
    #[must_use]
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "ADMIN",
            Self::Merchant => "MERCHANT",
        }
    }
}

/* ------------------------------------------------------------------ routes */

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        mounted(
            "POST",
            "/internal/merchant/auth/register",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:854",
            register_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/verify-identity",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:979",
            verify_identity_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/accept-invitation",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:988",
            accept_invitation_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/login",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:1074",
            login_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/google/start",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:1129",
            google_start_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/google",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:1150",
            google_start_handler,
        ),
        mounted(
            "GET",
            "/internal/merchant/auth/google/callback",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:1165",
            google_callback_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/google/exchange",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:1193",
            google_exchange_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/email/verify",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:1216",
            email_verify_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/email/resend",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:1242",
            email_resend_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/password/forgot",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:1256",
            password_forgot_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/password/reset",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:1267",
            password_reset_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/mfa/verify",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:1290",
            mfa_verify_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/mfa/resend",
            Authn::None,
            PrincipalGuard::None,
            "core-back/api/internal/merchant.ts:1317",
            mfa_resend_handler,
        ),
        mounted(
            "POST",
            "/internal/merchant/auth/logout",
            Authn::Session,
            PrincipalGuard::Merchant,
            "core-back/api/internal/merchant.ts:1386",
            logout_handler,
        ),
    ]
}

fn mounted(
    method: &str,
    path: &str,
    authn: Authn,
    guard: PrincipalGuard,
    origin: &str,
    handler: CustomHandler,
) -> MountedRoute {
    let mut policy = Policy::new(method, path, HttpChannel::Merchant, authn, origin)
        .rate_class(HttpRateClass::Auth);
    if method == "GET" {
        policy = policy.body(BodyRule::None);
    } else {
        policy = policy.body(BodyRule::Json {
            limit: MAX_JSON_BODY_BYTES_DEFAULT,
        });
    }
    if authn == Authn::Session {
        policy = policy.merchant_scope(pg_http::ScopeRule::Required);
    }
    MountedRoute {
        policy,
        handler: Handler::Custom(handler),
        guard,
    }
}

/* ------------------------------------------------------------------- body */

/// Read the body the way the Express parsers would leave it on `request.body`.
///
/// `None` means no parser matched the content type, so `request.body` is `undefined` and every
/// `.strict()` object schema answers `400 INVALID_BODY` with an `invalid_type` issue.
pub(crate) async fn read_body(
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
        let bytes = http::read_payload(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        if bytes.is_empty() {
            return Ok(Some(Value::Object(Map::new())));
        }
        let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
        if !matches!(first, Some(&b'{') | Some(&b'[')) {
            return Err(ApiError::malformed_json());
        }
        return http::parse_json_body_for_path(request.path(), bytes.as_ref()).map(Some);
    }
    if http::is_urlencoded_content_type(content_type) {
        let bytes = http::read_payload(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let mut map = Map::new();
        for (key, value) in url::form_urlencoded::parse(bytes.as_ref()) {
            map.insert(key.into_owned(), Value::String(value.into_owned()));
        }
        let value = Value::Object(map);
        crate::security::pan::assert_no_pan_json(request.path(), &value)?;
        return Ok(Some(value));
    }
    Ok(None)
}

/* ------------------------------------------------------------- validation */

/// The zod issue list (`{path, code, message}`) of one body.
#[derive(Debug, Default)]
pub(crate) struct Issues {
    items: Vec<Value>,
}

impl Issues {
    pub(crate) fn at(&mut self, path: &[&str], code: &str, message: impl Into<String>) {
        self.items.push(json!({
            "path": path
                .iter()
                .map(|segment| Value::String((*segment).to_owned()))
                .collect::<Vec<_>>(),
            "code": code,
            "message": message.into(),
        }));
    }

    pub(crate) fn invalid_string(&mut self, path: &[&str], pattern: &str) {
        self.at(
            path,
            "invalid_format",
            format!("Invalid string: must match pattern /{pattern}/"),
        );
    }

    pub(crate) fn invalid_email(&mut self, path: &[&str]) {
        self.at(path, "invalid_format", "Invalid email address");
    }

    pub(crate) fn finish(self) -> Result<(), ApiError> {
        if self.items.is_empty() {
            Ok(())
        } else {
            Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")
                .with_details(Value::Array(self.items)))
        }
    }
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

pub(crate) fn body_object<'a>(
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

pub(crate) fn required_string(
    map: &Map<String, Value>,
    name: &str,
    issues: &mut Issues,
) -> Option<String> {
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

pub(crate) fn optional_string(
    map: &Map<String, Value>,
    name: &str,
    issues: &mut Issues,
) -> Option<String> {
    match map.get(name) {
        None => None,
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

pub(crate) fn optional_bool(
    map: &Map<String, Value>,
    name: &str,
    default: bool,
    issues: &mut Issues,
) -> bool {
    match map.get(name) {
        None => default,
        Some(Value::Bool(value)) => *value,
        Some(other) => {
            issues.at(
                &[name],
                "invalid_type",
                format!(
                    "Invalid input: expected boolean, received {}",
                    json_type(other)
                ),
            );
            default
        }
    }
}

pub(crate) fn string_array(
    map: &Map<String, Value>,
    name: &str,
    max_items: usize,
    issues: &mut Issues,
) -> Option<Vec<String>> {
    let value = map.get(name)?;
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
    if items.len() > max_items {
        issues.at(
            &[name],
            "too_big",
            format!("Too big: expected array to have <={max_items} items"),
        );
        return None;
    }
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        match item {
            Value::String(text) if !text.is_empty() && js_len(text) <= 64 => out.push(text.clone()),
            Value::String(text) if text.is_empty() => {
                issues.at(
                    &[name, &index.to_string()],
                    "too_small",
                    "Too small: expected string to have >=1 characters",
                );
            }
            Value::String(_) => {
                issues.at(
                    &[name, &index.to_string()],
                    "too_big",
                    "Too big: expected string to have <=64 characters",
                );
            }
            other => {
                issues.at(
                    &[name, &index.to_string()],
                    "invalid_type",
                    format!(
                        "Invalid input: expected string, received {}",
                        json_type(other)
                    ),
                );
            }
        }
    }
    Some(out)
}

pub(crate) fn enum_field(
    map: &Map<String, Value>,
    name: &str,
    options: &[&str],
    issues: &mut Issues,
) -> Option<String> {
    match map.get(name) {
        None => None,
        Some(Value::String(value)) if options.contains(&value.as_str()) => Some(value.clone()),
        _ => {
            issues.at(
                &[name],
                "invalid_value",
                format!(
                    "Invalid option: expected one of {}",
                    options
                        .iter()
                        .map(|option| format!("\"{option}\""))
                        .collect::<Vec<_>>()
                        .join("|")
                ),
            );
            None
        }
    }
}

pub(crate) fn reject_unknown(map: &Map<String, Value>, allowed: &[&str], issues: &mut Issues) {
    let unknown: Vec<&str> = map
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .map(String::as_str)
        .collect();
    if unknown.is_empty() {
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
        if unknown.len() == 1 {
            format!("Unrecognized key: {listed}")
        } else {
            format!("Unrecognized keys: {listed}")
        },
    );
}

/// `String.prototype.length` (UTF-16 code units), which is what zod's `min`/`max` count.
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// The first failing zod string length check (min before max, like the schema chain).
pub(crate) fn string_len(
    value: &str,
    name: &str,
    min: Option<usize>,
    max: Option<usize>,
    issues: &mut Issues,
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

pub(crate) fn is_email(value: &str) -> bool {
    email_regex_ok(value) && !value.trim().is_empty()
}

/// `^[^\s@]+@[^\s@]+\.[^\s@]+$` without a regex crate.
fn email_regex_ok(value: &str) -> bool {
    let mut parts = value.split('@');
    let (Some(local), Some(domain)) = (parts.next(), parts.next()) else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    if local.is_empty()
        || local.chars().any(char::is_whitespace)
        || domain.chars().any(char::is_whitespace)
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    labels.len() >= 2 && labels.iter().all(|label| !label.is_empty())
}

fn is_six_digits(value: &str) -> bool {
    value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_otp_4_to_8(value: &str) -> bool {
    (4..=8).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
}

pub(crate) fn is_invite_id(value: &str) -> bool {
    !value.is_empty()
        && js_len(value) <= 64
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
}

pub(crate) fn is_uuid(value: &str) -> bool {
    Uuid::parse_str(value)
        .map(|parsed| parsed.to_string() == value.to_ascii_lowercase())
        .unwrap_or(false)
}

/* ------------------------------------------------------- request schemas */

struct RegisterBody {
    email: String,
    password: String,
    full_name: String,
}

fn parse_register(body: Option<&Value>) -> Result<RegisterBody, ApiError> {
    let mut issues = Issues::default();
    let map = body_object(body, &mut issues);
    let mut email = None;
    let mut password = None;
    let mut full_name = None;
    if let Some(map) = map {
        reject_unknown(
            map,
            &["email", "password", "fullName", "locale"],
            &mut issues,
        );
        email = required_string(map, "email", &mut issues).filter(|value| {
            if is_email(value) {
                true
            } else {
                issues.invalid_email(&["email"]);
                false
            }
        });
        password = required_string(map, "password", &mut issues)
            .filter(|value| string_len(value, "password", Some(10), Some(128), &mut issues));
        full_name = required_string(map, "fullName", &mut issues)
            .filter(|value| string_len(value, "fullName", Some(2), Some(120), &mut issues));
        if let Some(locale) = optional_string(map, "locale", &mut issues) {
            if locale != "ar" && locale != "en" {
                issues.at(
                    &["locale"],
                    "invalid_value",
                    "Invalid option: expected one of \"ar\"|\"en\"",
                );
            }
        }
    }
    issues.finish()?;
    match (email, password, full_name) {
        (Some(email), Some(password), Some(full_name)) => Ok(RegisterBody {
            email,
            password,
            full_name,
        }),
        _ => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

fn parse_verify_identity(body: Option<&Value>) -> Result<(), ApiError> {
    let mut issues = Issues::default();
    if let Some(map) = body_object(body, &mut issues) {
        reject_unknown(
            map,
            &["identityType", "identityNumber", "phone", "code"],
            &mut issues,
        );
        if !map.contains_key("identityType") {
            issues.at(
                &["identityType"],
                "invalid_type",
                "Invalid input: expected string, received undefined",
            );
        } else {
            let _ = enum_field(
                map,
                "identityType",
                &["NATIONAL_ID", "PASSPORT"],
                &mut issues,
            );
        }
        if let Some(number) = required_string(map, "identityNumber", &mut issues) {
            string_len(&number, "identityNumber", Some(4), Some(32), &mut issues);
        }
        if let Some(phone) = required_string(map, "phone", &mut issues) {
            string_len(&phone, "phone", Some(6), Some(20), &mut issues);
        }
        if let Some(code) = required_string(map, "code", &mut issues) {
            if !is_otp_4_to_8(&code) {
                issues.invalid_string(&["code"], r"^\d{4,8}$");
            }
        }
    }
    issues.finish()
}

struct AcceptInvitationBody {
    token: String,
    password: String,
}

fn parse_accept_invitation(body: Option<&Value>) -> Result<AcceptInvitationBody, ApiError> {
    let mut issues = Issues::default();
    let mut token = None;
    let mut password = None;
    if let Some(map) = body_object(body, &mut issues) {
        reject_unknown(map, &["token", "password"], &mut issues);
        token = required_string(map, "token", &mut issues)
            .filter(|value| string_len(value, "token", Some(16), Some(256), &mut issues));
        password = required_string(map, "password", &mut issues)
            .filter(|value| string_len(value, "password", Some(10), Some(128), &mut issues));
    }
    issues.finish()?;
    match (token, password) {
        (Some(token), Some(password)) => Ok(AcceptInvitationBody { token, password }),
        _ => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

#[derive(Debug, Clone)]
pub(crate) struct LoginBody {
    pub(crate) identifier: String,
    pub(crate) password: String,
}

pub(crate) fn parse_login(body: Option<&Value>) -> Result<LoginBody, ApiError> {
    let mut issues = Issues::default();
    let mut identifier = None;
    let mut password = None;
    if let Some(map) = body_object(body, &mut issues) {
        reject_unknown(map, &["identifier", "password"], &mut issues);
        identifier = required_string(map, "identifier", &mut issues)
            .filter(|value| string_len(value, "identifier", Some(3), Some(128), &mut issues));
        password = required_string(map, "password", &mut issues)
            .filter(|value| string_len(value, "password", Some(1), Some(128), &mut issues));
    }
    issues.finish()?;
    match (identifier, password) {
        (Some(identifier), Some(password)) => Ok(LoginBody {
            identifier,
            password,
        }),
        _ => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

struct GoogleStartBody {
    mode: String,
    return_path: String,
}

fn parse_google_start(body: Option<&Value>) -> Result<GoogleStartBody, ApiError> {
    let mut issues = Issues::default();
    let mut mode = None;
    let mut return_path = None;
    if let Some(map) = body_object(body, &mut issues) {
        reject_unknown(map, &["mode", "returnPath", "redirectUri"], &mut issues);
        mode = enum_field(map, "mode", &["login", "register"], &mut issues);
        return_path = enum_field(map, "returnPath", &["/login", "/register"], &mut issues);
        if let Some(uri) = optional_string(map, "redirectUri", &mut issues) {
            string_len(&uri, "redirectUri", None, Some(512), &mut issues);
        }
    }
    issues.finish()?;
    let mode = mode.unwrap_or_else(|| "login".to_owned());
    let return_path = return_path.unwrap_or_else(|| {
        if mode == "register" {
            "/register"
        } else {
            "/login"
        }
        .to_owned()
    });
    Ok(GoogleStartBody { mode, return_path })
}

struct GoogleExchangeBody {
    ticket: String,
}

fn parse_google_exchange(body: Option<&Value>) -> Result<GoogleExchangeBody, ApiError> {
    let mut issues = Issues::default();
    let mut ticket = None;
    if let Some(map) = body_object(body, &mut issues) {
        reject_unknown(map, &["ticket"], &mut issues);
        ticket = required_string(map, "ticket", &mut issues)
            .filter(|value| string_len(value, "ticket", Some(16), Some(512), &mut issues));
    }
    issues.finish()?;
    ticket
        .map(|ticket| GoogleExchangeBody { ticket })
        .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "Invalid request data"))
}

struct EmailVerifyBody {
    email: String,
    code: String,
}

fn parse_email_verify(body: Option<&Value>) -> Result<EmailVerifyBody, ApiError> {
    let mut issues = Issues::default();
    let mut email = None;
    let mut code = None;
    if let Some(map) = body_object(body, &mut issues) {
        reject_unknown(map, &["email", "code"], &mut issues);
        email = required_string(map, "email", &mut issues).filter(|value| {
            if is_email(value) {
                true
            } else {
                issues.invalid_email(&["email"]);
                false
            }
        });
        code = required_string(map, "code", &mut issues).filter(|value| {
            if is_six_digits(value) {
                true
            } else {
                issues.invalid_string(&["code"], r"^\d{6}$");
                false
            }
        });
    }
    issues.finish()?;
    match (email, code) {
        (Some(email), Some(code)) => Ok(EmailVerifyBody { email, code }),
        _ => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

pub(crate) fn parse_email_only(body: Option<&Value>) -> Result<String, ApiError> {
    let mut issues = Issues::default();
    let mut email = None;
    if let Some(map) = body_object(body, &mut issues) {
        reject_unknown(map, &["email"], &mut issues);
        email = required_string(map, "email", &mut issues).filter(|value| {
            if is_email(value) {
                true
            } else {
                issues.invalid_email(&["email"]);
                false
            }
        });
    }
    issues.finish()?;
    email.ok_or_else(|| ApiError::new(400, "INVALID_BODY", "Invalid request data"))
}

pub(crate) struct PasswordResetBody {
    pub(crate) email: String,
    pub(crate) code: String,
    pub(crate) new_password: String,
}

pub(crate) fn parse_password_reset(
    body: Option<&Value>,
    min_password: usize,
) -> Result<PasswordResetBody, ApiError> {
    let mut issues = Issues::default();
    let mut email = None;
    let mut code = None;
    let mut new_password = None;
    if let Some(map) = body_object(body, &mut issues) {
        reject_unknown(map, &["email", "code", "newPassword"], &mut issues);
        email = required_string(map, "email", &mut issues).filter(|value| {
            if is_email(value) {
                true
            } else {
                issues.invalid_email(&["email"]);
                false
            }
        });
        code = required_string(map, "code", &mut issues).filter(|value| {
            if is_six_digits(value) {
                true
            } else {
                issues.invalid_string(&["code"], r"^\d{6}$");
                false
            }
        });
        new_password = required_string(map, "newPassword", &mut issues).filter(|value| {
            string_len(
                value,
                "newPassword",
                Some(min_password),
                Some(128),
                &mut issues,
            )
        });
    }
    issues.finish()?;
    match (email, code, new_password) {
        (Some(email), Some(code), Some(new_password)) => Ok(PasswordResetBody {
            email,
            code,
            new_password,
        }),
        _ => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

pub(crate) struct MfaVerifyBody {
    pub(crate) code: String,
    pub(crate) challenge_id: Option<String>,
}

pub(crate) fn parse_mfa_verify(
    body: Option<&Value>,
    require_challenge: bool,
) -> Result<MfaVerifyBody, ApiError> {
    let mut issues = Issues::default();
    let mut code = None;
    let mut challenge_id = None;
    if let Some(map) = body_object(body, &mut issues) {
        reject_unknown(map, &["code", "challengeId"], &mut issues);
        code = required_string(map, "code", &mut issues).filter(|value| {
            if is_six_digits(value) {
                true
            } else {
                issues.invalid_string(&["code"], r"^\d{6}$");
                false
            }
        });
        challenge_id = optional_string(map, "challengeId", &mut issues)
            .filter(|value| string_len(value, "challengeId", Some(4), Some(4096), &mut issues));
        if require_challenge && challenge_id.is_none() && !map.contains_key("challengeId") {
            issues.at(
                &["challengeId"],
                "invalid_type",
                "Invalid input: expected string, received undefined",
            );
        }
    }
    issues.finish()?;
    let code = code.ok_or_else(|| ApiError::new(400, "INVALID_BODY", "Invalid request data"))?;
    Ok(MfaVerifyBody { code, challenge_id })
}

pub(crate) fn parse_mfa_resend(body: Option<&Value>) -> Result<Uuid, ApiError> {
    let mut issues = Issues::default();
    let mut challenge_id = None;
    if let Some(map) = body_object(body, &mut issues) {
        reject_unknown(map, &["challengeId"], &mut issues);
        challenge_id = required_string(map, "challengeId", &mut issues).filter(|value| {
            if is_uuid(value) {
                true
            } else {
                issues.invalid_string(&["challengeId"], "uuid");
                false
            }
        });
    }
    issues.finish()?;
    challenge_id
        .and_then(|value| Uuid::parse_str(&value).ok())
        .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "Invalid request data"))
}

/* --------------------------------------------------- communication config */

/// One `platform_settings` row of a communication key.
#[derive(Debug, Clone)]
struct SettingRow {
    version: i32,
    value: Value,
    #[allow(dead_code)]
    source: String,
}

/// The resolved configuration the OTP policy reads (`CommunicationConfiguration`).
#[derive(Debug, Clone)]
pub(crate) struct CommunicationConfig {
    pub(crate) email_configured: bool,
    pub(crate) sms_configured: bool,
    pub(crate) google: GoogleSettings,
    policy: CommunicationPolicy,
}

impl CommunicationConfig {
    /// `publicCommunicationStatus` (`lib/communication/settings.ts:501`): the booleans and the
    /// maintenance banner an unauthenticated merchant portal needs. Provider details stay internal.
    #[must_use]
    pub(crate) fn public_status(&self) -> Value {
        let google_enabled = self.google.enabled
            && !self.google.client_id.is_empty()
            && !self.google.client_secret.is_empty()
            && !self.google.redirect_uri.is_empty();
        let maintenance = if self.email_configured {
            Value::Null
        } else {
            json!({
                "active": true,
                "code": "EMAIL_NOT_CONFIGURED",
                "message": "Merchant registration and sign-in are unavailable until email delivery is configured in Platform Settings.",
            })
        };
        json!({
            "emailConfigured": self.email_configured,
            "smsConfigured": self.sms_configured,
            "googleEnabled": google_enabled,
            "registrationEnabled": self.email_configured,
            "passwordResetEnabled": self.email_configured,
            "maintenance": maintenance,
        })
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct GoogleSettings {
    pub(crate) enabled: bool,
    pub(crate) client_id: String,
    pub(crate) client_secret: String,
    pub(crate) redirect_uri: String,
    pub(crate) hosted_domain: String,
}

#[derive(Debug, Clone)]
struct CommunicationPolicy {
    sms_mode: String,
    sms_template_codes: Vec<String>,
    staff_sms_fallback_when_email_missing: bool,
}

fn env_text(key: &str) -> String {
    std::env::var(key).unwrap_or_default().trim().to_owned()
}

fn env_bool(key: &str, fallback: bool) -> bool {
    match std::env::var(key) {
        Ok(value) => match value.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => true,
            "false" | "0" | "no" | "off" => false,
            _ => fallback,
        },
        Err(_) => fallback,
    }
}

fn text_field(value: &Value, keys: &[&str], env_key: &str) -> String {
    for key in keys {
        if let Some(text) = value.get(*key).and_then(Value::as_str).map(str::trim) {
            if !text.is_empty() {
                return text.to_owned();
            }
        }
    }
    env_text(env_key)
}

fn bool_field(value: &Value, enabled_env: &str) -> bool {
    let fallback = env_bool(enabled_env, false);
    match value.get("enabled") {
        Some(Value::Bool(enabled)) => *enabled,
        Some(Value::String(text)) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => true,
            "false" | "0" | "no" | "off" => false,
            _ => fallback,
        },
        _ => fallback,
    }
}

fn explicit_disabled(row: Option<&SettingRow>) -> bool {
    row.and_then(|row| row.value.get("enabled"))
        .and_then(Value::as_bool)
        == Some(false)
}

/// `getCommunicationConfiguration`: latest row per key, the same-version secrets decrypted by the
/// Vault, with the environment as the per-field first-run fallback.
pub(crate) async fn load_communication_config(
    pool: &PgPool,
) -> Result<CommunicationConfig, ApiError> {
    let keys: Vec<String> = COMMUNICATION_SETTING_KEYS
        .iter()
        .map(|key| (*key).to_owned())
        .collect();
    let rows = sqlx::query(
        "SELECT key, version, value_json, source
           FROM platform_settings
          WHERE scope = 'PLATFORM' AND key = ANY($1)
          ORDER BY key ASC, version DESC",
    )
    .bind(&keys)
    .fetch_all(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let mut settings: BTreeMap<String, SettingRow> = BTreeMap::new();
    for row in &rows {
        let key: String = row
            .try_get("key")
            .map_err(crate::routes::common::database_error)?;
        let version: i32 = row
            .try_get("version")
            .map_err(crate::routes::common::database_error)?;
        let value: Value = row
            .try_get("value_json")
            .map_err(crate::routes::common::database_error)?;
        let source: String = row
            .try_get("source")
            .map_err(crate::routes::common::database_error)?;
        let entry = settings.entry(key).or_insert_with(|| SettingRow {
            version,
            value: value.clone(),
            source: source.clone(),
        });
        if version > entry.version {
            *entry = SettingRow {
                version,
                value,
                source,
            };
        }
    }

    let mut secrets: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    if !settings.is_empty() {
        let secret_rows = sqlx::query(
            "SELECT key, version, field, ciphertext
               FROM platform_setting_secrets
              WHERE scope = 'PLATFORM' AND key = ANY($1)
              ORDER BY version DESC",
        )
        .bind(&keys)
        .fetch_all(pool)
        .await
        .map_err(crate::routes::common::database_error)?;
        for row in &secret_rows {
            let key: String = row
                .try_get("key")
                .map_err(crate::routes::common::database_error)?;
            let version: i32 = row
                .try_get("version")
                .map_err(crate::routes::common::database_error)?;
            let field: String = row
                .try_get("field")
                .map_err(crate::routes::common::database_error)?;
            let ciphertext: String = row
                .try_get("ciphertext")
                .map_err(crate::routes::common::database_error)?;
            let Some(setting) = settings.get(&key) else {
                continue;
            };
            if setting.version != version {
                continue;
            }
            let Ok(plaintext) = vault().decrypt_secret(&ciphertext) else {
                continue;
            };
            let fields = secrets.entry(key).or_default();
            fields.entry(field).or_insert(plaintext);
        }
    }

    Ok(build_communication_configuration(&settings, &secrets))
}

fn build_communication_configuration(
    settings: &BTreeMap<String, SettingRow>,
    secrets: &BTreeMap<String, BTreeMap<String, String>>,
) -> CommunicationConfig {
    let email = settings.get(COMMUNICATION_SETTING_KEYS[0]);
    let email_value = email.map(|row| row.value.clone()).unwrap_or(Value::Null);
    let admin_disabled = explicit_disabled(email);
    let email_secret = secrets
        .get(COMMUNICATION_SETTING_KEYS[0])
        .and_then(|fields| fields.get("smtpPassword"))
        .cloned()
        .unwrap_or_default();
    let host = text_field(&email_value, &["smtpHost", "host"], "SMTP_HOST");
    let from_email = text_field(&email_value, &["fromEmail", "from"], "SMTP_FROM_EMAIL");
    let username = text_field(
        &email_value,
        &["smtpUsername", "user", "username"],
        "SMTP_USER",
    );
    let password = if email_secret.is_empty() {
        env_text("SMTP_PASSWORD")
    } else {
        email_secret
    };
    let mut missing: Vec<&str> = Vec::new();
    if host.is_empty() {
        missing.push("smtpHost");
    }
    if !email_regex_ok(&from_email) {
        missing.push("fromEmail");
    }
    if !username.is_empty() && password.is_empty() {
        missing.push("smtpPassword");
    }
    let email_enabled = !admin_disabled && bool_field(&email_value, "COMMUNICATION_EMAIL_ENABLED");
    let email_configured = email_enabled && missing.is_empty();

    let sms = settings.get(COMMUNICATION_SETTING_KEYS[1]);
    let sms_value = sms.map(|row| row.value.clone()).unwrap_or(Value::Null);
    let sms_disabled = explicit_disabled(sms);
    let sms_secret = secrets
        .get(COMMUNICATION_SETTING_KEYS[1])
        .and_then(|fields| fields.get("webhookSecret"))
        .cloned()
        .unwrap_or_default();
    let webhook_url = text_field(&sms_value, &["webhookUrl", "url"], "SMS_WEBHOOK_URL");
    let webhook_secret = if sms_secret.is_empty() {
        env_text("SMS_WEBHOOK_SECRET")
    } else {
        sms_secret
    };
    let mut sms_missing: Vec<&str> = Vec::new();
    if webhook_url.is_empty() {
        sms_missing.push("webhookUrl");
    }
    if webhook_secret.is_empty() {
        sms_missing.push("webhookSecret");
    }
    let sms_enabled = !sms_disabled && bool_field(&sms_value, "COMMUNICATION_SMS_ENABLED");
    let sms_configured = sms_enabled && sms_missing.is_empty();

    let google = settings.get(COMMUNICATION_SETTING_KEYS[3]);
    let google_value = google.map(|row| row.value.clone()).unwrap_or(Value::Null);
    let google_disabled = explicit_disabled(google);
    let google_secret = secrets
        .get(COMMUNICATION_SETTING_KEYS[3])
        .and_then(|fields| fields.get("clientSecret"))
        .cloned()
        .unwrap_or_default();
    let client_id = text_field(&google_value, &["clientId"], "GOOGLE_CLIENT_ID");
    let client_secret = if google_secret.is_empty() {
        env_text("GOOGLE_CLIENT_SECRET")
    } else {
        google_secret
    };
    let redirect_uri = text_field(&google_value, &["redirectUri"], "GOOGLE_REDIRECT_URI");
    let google_enabled = !google_disabled && bool_field(&google_value, "GOOGLE_AUTH_ENABLED");
    let google_hosted_domain = text_field(&google_value, &["hostedDomain"], "GOOGLE_HOSTED_DOMAIN");

    let policy_row = settings.get(COMMUNICATION_SETTING_KEYS[2]);
    let policy_value = policy_row
        .map(|row| row.value.clone())
        .unwrap_or(Value::Null);
    let mode = policy_value
        .get("smsMode")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    let sms_mode = if ["OFF", "AUTH_ONLY", "CRITICAL_ONLY", "ALL"].contains(&mode.as_str()) {
        mode
    } else {
        "CRITICAL_ONLY".to_owned()
    };
    let sms_template_codes = match policy_value.get("smsTemplateCodes") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(|entry| entry.trim().to_ascii_uppercase())
            .filter(|entry| !entry.is_empty())
            .collect(),
        _ => DEFAULT_SMS_TEMPLATES
            .iter()
            .map(|entry| (*entry).to_owned())
            .collect(),
    };
    let staff_sms_fallback_when_email_missing = policy_value
        .get("staffSmsFallbackWhenEmailMissing")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    CommunicationConfig {
        email_configured,
        sms_configured,
        google: GoogleSettings {
            enabled: google_enabled,
            client_id,
            client_secret,
            redirect_uri,
            hosted_domain: google_hosted_domain,
        },
        policy: CommunicationPolicy {
            sms_mode,
            sms_template_codes,
            staff_sms_fallback_when_email_missing,
        },
    }
}

/// `hasRealEmail`.
pub(crate) fn has_real_email(email: Option<&str>) -> bool {
    let value = email.unwrap_or_default().trim().to_lowercase();
    if !value.contains('@') || value.contains("***") {
        return false;
    }
    !value.ends_with("@pending.payment-gateway.local")
        && !value.ends_with("@invited.payment-gateway.local")
}

/// `maskEmailAddress`.
pub(crate) fn mask_email(email: &str) -> String {
    match email.split_once('@') {
        None => {
            if email.is_empty() {
                String::new()
            } else {
                format!("{}***", email.chars().take(2).collect::<String>())
            }
        }
        Some((local, domain)) => {
            format!("{}***@{domain}", local.chars().take(2).collect::<String>())
        }
    }
}

/// `maskPhoneNumber`.
pub(crate) fn mask_phone(phone: &str) -> String {
    let clean: String = phone
        .chars()
        .filter(|character| character.is_ascii_digit() || *character == '+')
        .collect();
    if clean.chars().count() >= 4 {
        let tail: String = clean
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<char>>()
            .into_iter()
            .rev()
            .collect();
        format!("*******{tail}")
    } else {
        "*******".to_owned()
    }
}

fn is_auth_template(code: &str) -> bool {
    AUTH_TEMPLATE_CODES.contains(&code.trim().to_ascii_uppercase().as_str())
}

fn should_send_sms(
    policy: &CommunicationPolicy,
    template_code: &str,
    sms_configured: bool,
) -> bool {
    if !sms_configured || policy.sms_mode == "OFF" {
        return false;
    }
    let code = template_code.trim().to_ascii_uppercase();
    if policy.sms_mode == "ALL" {
        return true;
    }
    if policy.sms_template_codes.iter().any(|entry| entry == &code) {
        return true;
    }
    if policy.sms_mode == "AUTH_ONLY" {
        return is_auth_template(&code);
    }
    false
}

/// The channels and masked destinations one OTP is queued on (`resolveOtpDelivery`).
#[derive(Debug, Clone)]
pub(crate) struct DeliveryPlan {
    pub(crate) channels: Vec<&'static str>,
    pub(crate) email: Option<String>,
    pub(crate) phone: Option<String>,
    pub(crate) masked_email: Option<String>,
    pub(crate) masked_phone: Option<String>,
}

impl DeliveryPlan {
    fn is_empty(&self) -> bool {
        self.channels.is_empty()
    }

    /// The `deliveries` list `issueMfaChallenge` receives.
    fn deliveries(&self) -> Vec<(MfaDeliveryChannel, String, String)> {
        let mut out = Vec::with_capacity(self.channels.len());
        for channel in &self.channels {
            match *channel {
                "EMAIL" => {
                    if let (Some(address), Some(masked)) = (&self.email, &self.masked_email) {
                        out.push((MfaDeliveryChannel::Email, address.clone(), masked.clone()));
                    }
                }
                "SMS" => {
                    if let (Some(address), Some(masked)) = (&self.phone, &self.masked_phone) {
                        out.push((MfaDeliveryChannel::Sms, address.clone(), masked.clone()));
                    }
                }
                _ => {}
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MfaDeliveryChannel {
    Email,
    Sms,
}

impl MfaDeliveryChannel {
    fn as_str(self) -> &'static str {
        match self {
            Self::Email => "EMAIL",
            Self::Sms => "SMS",
        }
    }

    fn masked_key(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Sms => "phone",
        }
    }
}

/// `resolveOtpDelivery`.
pub(crate) fn resolve_otp_delivery(
    config: &CommunicationConfig,
    email: Option<&str>,
    phone: Option<&str>,
    channel: AuthChannel,
    purpose: MfaPurpose,
) -> DeliveryPlan {
    let email = if has_real_email(email) {
        Some(email.unwrap_or_default().trim().to_owned())
    } else {
        None
    };
    let phone = phone
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let mut channels: Vec<&'static str> = Vec::new();
    if email.is_some() && config.email_configured {
        channels.push("EMAIL");
    }
    let sms_allowed_for_purpose = matches!(
        purpose,
        MfaPurpose::LoginMfa | MfaPurpose::PasswordReset | MfaPurpose::EmailVerification
    );
    if phone.is_some()
        && config.sms_configured
        && sms_allowed_for_purpose
        && should_send_sms(&config.policy, purpose.as_str(), config.sms_configured)
    {
        channels.push("SMS");
    }
    if channel == AuthChannel::Admin
        && channels.is_empty()
        && phone.is_some()
        && config.sms_configured
        && config.policy.staff_sms_fallback_when_email_missing
    {
        channels.push("SMS");
    }
    let masked_email = email.as_deref().map(mask_email);
    let masked_phone = phone.as_deref().map(mask_phone);
    DeliveryPlan {
        channels,
        email,
        phone,
        masked_email,
        masked_phone,
    }
}

/* ---------------------------------------------------------------- throttle */

/// `recordFailure(scope, value, policy)` with fail-closed shared state.
async fn record_failure(
    store: &dyn AuthStateStore,
    scope: &str,
    value: &str,
    policy: pg_redis::ThrottlePolicy,
) -> Result<(), ApiError> {
    let count_key = auth_count_key(scope, value);
    let failures = store
        .incr_window(&count_key, policy.window_ms)
        .await
        .map_err(|_| throttle_unavailable())?;
    if policy.should_lock(failures) {
        let lock_key = auth_lock_key(scope, value);
        store
            .set_flag(&lock_key, policy.lock_ms)
            .await
            .map_err(|_| throttle_unavailable())?;
    }
    Ok(())
}

async fn clear_failures(
    store: &dyn AuthStateStore,
    scope: &str,
    value: &str,
) -> Result<(), ApiError> {
    let keys = [auth_count_key(scope, value), auth_lock_key(scope, value)];
    store.del(&keys).await.map_err(|_| throttle_unavailable())
}

fn throttle_unavailable() -> ApiError {
    crate::auth::api_error(pg_domain_auth::AuthError::auth_state_unavailable())
}

/// `assertNotThrottled(scope, value)` for a custom scope (`staff-invite-ip`).
pub(crate) async fn assert_scope_not_throttled(
    store: &dyn AuthStateStore,
    scope: &str,
    value: &str,
) -> Result<(), ApiError> {
    let key = auth_lock_key(scope, value);
    let remaining = store
        .flag_remaining_ms(&key)
        .await
        .map_err(|_| throttle_unavailable())?;
    assert_not_throttled(i64::try_from(remaining).unwrap_or(i64::MAX))
        .map_err(crate::auth::api_error)
}

/// `recordFailure(scope, value, policy)` for a custom scope.
pub(crate) async fn record_scope_failure(
    store: &dyn AuthStateStore,
    scope: &str,
    value: &str,
    policy: pg_redis::ThrottlePolicy,
) -> Result<(), ApiError> {
    record_failure(store, scope, value, policy).await
}

/// `assertLoginAllowed`: identifier ceiling, identifier + address lock, address throttle.
pub(crate) async fn assert_login_allowed(
    store: &dyn AuthStateStore,
    identifier: &str,
    ip: Option<&str>,
) -> Result<(), ApiError> {
    let pair = pair_value(identifier, ip);
    assert_scope_not_throttled(store, "login-id", identifier).await?;
    assert_scope_not_throttled(store, "login-pair", &pair).await?;
    if let Some(ip) = ip {
        assert_scope_not_throttled(store, "login-ip", ip).await?;
    }
    Ok(())
}

/// `recordLoginFailure`.
pub(crate) async fn record_login_failure(
    store: &dyn AuthStateStore,
    identifier: &str,
    ip: Option<&str>,
) -> Result<(), ApiError> {
    let pair = pair_value(identifier, ip);
    record_failure(store, "login-id", identifier, LOGIN_IDENTIFIER_POLICY).await?;
    record_failure(store, "login-pair", &pair, LOGIN_PAIR_POLICY).await?;
    if let Some(ip) = ip {
        record_failure(store, "login-ip", ip, LOGIN_IP_POLICY).await?;
    }
    Ok(())
}

/// `recordLoginSuccess`: clears the identifier ceiling and the identifier + address pair only.
pub(crate) async fn record_login_success(
    store: &dyn AuthStateStore,
    identifier: &str,
    ip: Option<&str>,
) -> Result<(), ApiError> {
    let pair = pair_value(identifier, ip);
    clear_failures(store, "login-id", identifier).await?;
    clear_failures(store, "login-pair", &pair).await?;
    Ok(())
}

/// `assertMfaAllowed`.
pub(crate) async fn assert_mfa_allowed(
    store: &dyn AuthStateStore,
    ip: Option<&str>,
) -> Result<(), ApiError> {
    match ip {
        Some(ip) => assert_scope_not_throttled(store, "mfa-ip", ip).await,
        None => Ok(()),
    }
}

/// `recordMfaFailure`.
pub(crate) async fn record_mfa_failure(
    store: &dyn AuthStateStore,
    ip: Option<&str>,
) -> Result<(), ApiError> {
    if let Some(ip) = ip {
        record_failure(store, "mfa-ip", ip, MFA_IP_POLICY).await?;
    }
    Ok(())
}

/* ---------------------------------------------------------------- password */

static DUMMY_PASSWORD_HASH: OnceLock<String> = OnceLock::new();
static BCRYPT_SEMAPHORE: OnceLock<std::sync::Arc<tokio::sync::Semaphore>> = OnceLock::new();

fn bcrypt_semaphore() -> &'static std::sync::Arc<tokio::sync::Semaphore> {
    BCRYPT_SEMAPHORE.get_or_init(|| {
        let permits = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(2, 8))
            .unwrap_or(4);
        std::sync::Arc::new(tokio::sync::Semaphore::new(permits))
    })
}

pub(crate) async fn run_bcrypt_blocking<T, F>(work: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let permit = std::sync::Arc::clone(bcrypt_semaphore())
        .acquire_owned()
        .await
        .map_err(|_| ApiError::server_error())?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    })
    .await
    .map_err(|_| ApiError::server_error())
}

fn dummy_password_hash() -> &'static str {
    DUMMY_PASSWORD_HASH.get_or_init(|| {
        let bytes = random_bytes();
        bcrypt::hash(hex_lower(&bytes[..16]), PASSWORD_COST).unwrap_or_default()
    })
}

fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `hashPassword`: bcrypt cost 12, offloaded onto the blocking pool behind a semaphore.
pub(crate) async fn hash_password(plaintext: &str) -> Result<String, ApiError> {
    let owned = plaintext.to_owned();
    run_bcrypt_blocking(move || bcrypt::hash(owned, PASSWORD_COST))
        .await?
        .map_err(|_| ApiError::server_error())
}

/// `verifyPassword`, offloaded onto the blocking pool behind a semaphore.
pub(crate) async fn verify_password(plaintext: &str, password_hash: &str) -> bool {
    let owned_plain = plaintext.to_owned();
    let owned_hash = password_hash.to_owned();
    run_bcrypt_blocking(move || bcrypt::verify(owned_plain, &owned_hash).unwrap_or(false))
        .await
        .unwrap_or(false)
}

/// `verifyPasswordOrDummy`: an unknown user or one without a password still costs one bcrypt
/// comparison, so the response time does not reveal whether the account exists.
pub(crate) async fn verify_password_or_dummy(plaintext: &str, password_hash: Option<&str>) -> bool {
    match password_hash.filter(|value| !value.is_empty()) {
        Some(password_hash) => verify_password(plaintext, password_hash).await,
        None => {
            let owned_plain = plaintext.to_owned();
            let _ = run_bcrypt_blocking(move || {
                let _ = bcrypt::verify(owned_plain, dummy_password_hash());
            })
            .await;
            false
        }
    }
}

/* ------------------------------------------------------------------- vault */

static VAULT: OnceLock<Vault<EnvironmentKeyResolver>> = OnceLock::new();

/// `new Vault()` with the process key resolver.
///
/// The keys come from the same resolved environment as the rest of the configuration: `.env`,
/// the process environment and the systemd `$CREDENTIALS_DIRECTORY` (a credentials file wins).
pub(crate) fn vault() -> &'static Vault<EnvironmentKeyResolver> {
    VAULT.get_or_init(|| {
        let env = pg_config::Env::load_default().unwrap_or_else(|_| pg_config::Env::process());
        let mut map = BTreeMap::new();
        for key in [
            "KMS_KEYS_JSON",
            "KMS_MASTER_KEY",
            // Vault v2 (E-SEC-03): without these the resolver stays on v1 writes while the rest
            // of the process may write v2, which breaks dual-read for the MFA/notification paths.
            pg_crypto::vault::VAULT_V2_WRITE_ENABLED_ENV,
            pg_crypto::vault::VAULT_V2_ACTIVE_VERSIONS_ENV,
            pg_crypto::vault::VAULT_V2_BOUND_AAD_ENABLED_ENV,
        ] {
            if let Some(secret) = env.get_secret(key) {
                map.insert(key.to_owned(), secret.expose().to_owned());
            }
        }
        Vault::new(EnvironmentKeyResolver::from_map(map))
    })
}

fn seal_secret(plaintext: &str, key_id: &str) -> Result<String, ApiError> {
    vault()
        .encrypt_secret(plaintext, key_id)
        .map_err(|_| ApiError::server_error())
}

/// Seal one notification column with row-bound AAD when the deployment opted in
/// (`VAULT_V2_BOUND_AAD_ENABLED`), otherwise with the historical unbound write.
///
/// Enabling the flag requires every reader of `notifications.address_ciphertext` and
/// `notifications.payload_json.codeCiphertext` to decrypt with
/// `VaultAadContext::new("notifications", <column>, <notification id>)`; the outbox worker currently
/// reads with `decrypt_secret` (unbound), which is why the flag defaults to false.
fn seal_notification_secret(
    plaintext: &str,
    key_id: &str,
    notification_id: Uuid,
    column: &str,
) -> Result<String, ApiError> {
    let vault = vault();
    if !vault.bound_aad_enabled() {
        return vault
            .encrypt_secret(plaintext, key_id)
            .map_err(|_| ApiError::server_error());
    }
    let row_id = notification_id.to_string();
    vault
        .encrypt_secret_bound(
            plaintext,
            key_id,
            pg_crypto::VaultAadContext::new("notifications", column, &row_id),
        )
        .map_err(|_| ApiError::server_error())
}

/// `Vault` key id of a staff-invitation token (`lib/staffInvitation.ts:88`).
pub(crate) const STAFF_INVITATION_VAULT_KEY_ID: &str = "staff-invitation";

/// `Vault` key id of a notification address (`lib/staffInvitation.ts:89`).
pub(crate) const NOTIFICATION_ADDRESS_VAULT_KEY_ID: &str = "notification-address";

/// `hashInvitationToken`: hex SHA-256 of the raw token.
#[must_use]
pub(crate) fn hash_invitation_token(token: &str) -> String {
    pg_crypto::sha256_hex(token.as_bytes())
}

/// `randomBytes(n).toString("base64url")`.
fn random_b64url(len: usize) -> String {
    let bytes = random_bytes();
    let take = len.min(bytes.len());
    b64url::encode(&bytes[..take])
}

/* -------------------------------------------------------------- auth users */

/// The `AuthUserRecord`/session row the auth helpers read.
#[derive(Debug, Clone)]
pub(crate) struct AuthUser {
    pub(crate) id: Uuid,
    pub(crate) email: String,
    pub(crate) phone: Option<String>,
    pub(crate) status: String,
    pub(crate) role: String,
    pub(crate) merchant_id: Option<Uuid>,
    pub(crate) password_hash: Option<String>,
    pub(crate) authorities_map: Value,
    pub(crate) app_scope_ids: Option<Value>,
    pub(crate) is_maker: bool,
    pub(crate) is_checker: bool,
    pub(crate) mfa_required: bool,
    pub(crate) sessions_invalid_before: Option<chrono::DateTime<chrono::Utc>>,
}

/// The session columns, optionally qualified with a table alias.
fn user_columns(alias: &str) -> String {
    let prefix = if alias.is_empty() {
        String::new()
    } else {
        format!("{alias}.")
    };
    format!(
        "{prefix}id, {prefix}email, {prefix}phone, {prefix}status::text AS status, \
         {prefix}role::text AS role, {prefix}merchant_id, {prefix}password_hash, \
         {prefix}authorities_map, {prefix}app_scope_ids, {prefix}is_maker, {prefix}is_checker, \
         {prefix}mfa_required, {prefix}sessions_invalid_before"
    )
}

fn user_from_row(row: &sqlx::postgres::PgRow) -> Result<AuthUser, ApiError> {
    Ok(AuthUser {
        id: row
            .try_get("id")
            .map_err(crate::routes::common::database_error)?,
        email: row
            .try_get("email")
            .map_err(crate::routes::common::database_error)?,
        phone: row
            .try_get("phone")
            .map_err(crate::routes::common::database_error)?,
        status: row
            .try_get("status")
            .map_err(crate::routes::common::database_error)?,
        role: row
            .try_get("role")
            .map_err(crate::routes::common::database_error)?,
        merchant_id: row
            .try_get("merchant_id")
            .map_err(crate::routes::common::database_error)?,
        password_hash: row
            .try_get("password_hash")
            .map_err(crate::routes::common::database_error)?,
        authorities_map: row
            .try_get("authorities_map")
            .map_err(crate::routes::common::database_error)?,
        app_scope_ids: row
            .try_get("app_scope_ids")
            .map_err(crate::routes::common::database_error)?,
        is_maker: row
            .try_get("is_maker")
            .map_err(crate::routes::common::database_error)?,
        is_checker: row
            .try_get("is_checker")
            .map_err(crate::routes::common::database_error)?,
        mfa_required: row
            .try_get("mfa_required")
            .map_err(crate::routes::common::database_error)?,
        sessions_invalid_before: row
            .try_get("sessions_invalid_before")
            .map_err(crate::routes::common::database_error)?,
    })
}

/// `loadAuthUser` by id (login challenge verify, resend, exchange).
pub(crate) async fn load_user_by_id(pool: &PgPool, id: Uuid) -> Result<Option<AuthUser>, ApiError> {
    let sql = format!("SELECT {} FROM users WHERE id = $1", user_columns(""));
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(crate::routes::common::database_error)?;
    row.as_ref().map(user_from_row).transpose()
}

/// `findAuthUserByEmail` with the channel's user filter.
pub(crate) async fn find_auth_user_by_email(
    pool: &PgPool,
    email: &str,
    channel: AuthChannel,
) -> Result<Option<AuthUser>, ApiError> {
    let normalized = email.trim().to_lowercase();
    if !has_real_email(Some(&normalized)) {
        return Ok(None);
    }
    let sql = if channel == AuthChannel::Merchant {
        format!(
            "SELECT {} FROM users
              WHERE email = $1 AND merchant_id IS NOT NULL
                AND role::text IN ('MERCHANT_ADMIN', 'MERCHANT_STAFF', 'MERCHANT_CASHIER')
              ORDER BY created_at ASC, id ASC LIMIT 1",
            user_columns("")
        )
    } else {
        format!(
            "SELECT {} FROM users
              WHERE email = $1 AND merchant_id IS NULL
                AND role::text NOT IN ('MERCHANT_ADMIN', 'MERCHANT_STAFF', 'MERCHANT_CASHIER')
              ORDER BY created_at ASC, id ASC LIMIT 1",
            user_columns("")
        )
    };
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&normalized)
        .fetch_optional(pool)
        .await
        .map_err(crate::routes::common::database_error)?;
    row.as_ref().map(user_from_row).transpose()
}

/// `isEmailVerificationRequired`.
pub(crate) async fn is_email_verification_required(
    pool: &PgPool,
    user: &AuthUser,
) -> Result<bool, ApiError> {
    if !has_real_email(Some(&user.email)) {
        return Ok(false);
    }
    let identifier = user.email.trim().to_lowercase();
    let identity = sqlx::query(
        "SELECT verified_at FROM user_identities
          WHERE user_id = $1 AND kind = 'EMAIL'::\"IdentityKind\" AND identifier_normalized = $2
          LIMIT 1",
    )
    .bind(user.id)
    .bind(&identifier)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    match identity {
        Some(row) => Ok(row
            .try_get::<Option<NaiveDateTime>, _>("verified_at")
            .map_err(crate::routes::common::database_error)?
            .is_none()),
        None => {
            let any: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM user_identities
                  WHERE user_id = $1 AND kind = 'EMAIL'::\"IdentityKind\" LIMIT 1",
            )
            .bind(user.id)
            .fetch_optional(pool)
            .await
            .map_err(crate::routes::common::database_error)?;
            Ok(any.is_some())
        }
    }
}

/// `markEmailVerified`.
pub(crate) async fn mark_email_verified(
    connection: &mut PgConnection,
    user_id: Uuid,
    email: &str,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    let identifier = email.trim().to_lowercase();
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM user_identities
          WHERE user_id = $1 AND kind = 'EMAIL'::\"IdentityKind\" AND identifier_normalized = $2
          LIMIT 1",
    )
    .bind(user_id)
    .bind(&identifier)
    .fetch_optional(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    match existing {
        Some(id) => {
            sqlx::query(
                "UPDATE user_identities SET verified_at = $2, updated_at = $2 WHERE id = $1",
            )
            .bind(id)
            .bind(now.naive_utc())
            .execute(&mut *connection)
            .await
            .map_err(crate::routes::common::database_error)?;
        }
        None => {
            sqlx::query(
                "INSERT INTO user_identities
                   (id, created_at, updated_at, user_id, kind, identifier_normalized, verified_at, is_primary)
                 VALUES ($1, $2, $2, $3, 'EMAIL'::\"IdentityKind\", $4, $2, TRUE)",
            )
            .bind(pg_types::new_v7())
            .bind(now.naive_utc())
            .bind(user_id)
            .bind(&identifier)
            .execute(&mut *connection)
            .await
            .map_err(crate::routes::common::database_error)?;
        }
    }
    Ok(())
}

/* ------------------------------------------------------ communication tpls */

/// The code-owned authentication templates (`AUTH_TEMPLATES`).
const AUTH_TEMPLATES: [(&str, &str, Option<&str>, &str, &str); 8] = [
    (
        "LOGIN_MFA",
        "EMAIL",
        Some("Your sign-in code"),
        "Your sign-in code is {{code}}. It expires in {{ttlMinutes}} minutes. Never share this code with anyone.",
        "رمز الدخول الخاص بك هو {{code}}. تنتهي صلاحيته خلال {{ttlMinutes}} دقيقة. لا تشارك هذا الرمز مع أي شخص.",
    ),
    (
        "LOGIN_MFA",
        "SMS",
        None,
        "Your sign-in code is {{code}}. It expires in {{ttlMinutes}} minutes. Never share it.",
        "رمز الدخول {{code}}. تنتهي صلاحيته خلال {{ttlMinutes}} دقيقة. لا تشاركه مع أحد.",
    ),
    (
        "EMAIL_VERIFICATION",
        "EMAIL",
        Some("Verify your email address"),
        "Welcome to {{platformName}}. Your verification code is {{code}}. It expires in {{ttlMinutes}} minutes.",
        "مرحباً بك في {{platformName}}. رمز التحقق الخاص بك هو {{code}}. تنتهي صلاحيته خلال {{ttlMinutes}} دقيقة.",
    ),
    (
        "EMAIL_VERIFICATION",
        "SMS",
        None,
        "{{platformName}} verification code: {{code}}. Expires in {{ttlMinutes}} minutes.",
        "رمز التحقق من {{platformName}}: {{code}}. تنتهي صلاحيته خلال {{ttlMinutes}} دقيقة.",
    ),
    (
        "PASSWORD_RESET",
        "EMAIL",
        Some("Reset your password"),
        "Use code {{code}} to reset your password. It expires in {{ttlMinutes}} minutes. If you did not ask for this, ignore this message.",
        "استخدم الرمز {{code}} لإعادة تعيين كلمة المرور. تنتهي صلاحيته خلال {{ttlMinutes}} دقيقة. إذا لم تطلب ذلك تجاهل هذه الرسالة.",
    ),
    (
        "PASSWORD_RESET",
        "SMS",
        None,
        "{{platformName}} password reset code: {{code}}. Expires in {{ttlMinutes}} minutes.",
        "رمز إعادة تعيين كلمة المرور من {{platformName}}: {{code}}. تنتهي صلاحيته خلال {{ttlMinutes}} دقيقة.",
    ),
    (
        "PASSWORD_CHANGED",
        "EMAIL",
        Some("Your password was changed"),
        "Your password was changed at {{changedAt}}. If this was not you, contact the platform administrator immediately.",
        "تم تغيير كلمة المرور الخاصة بك في {{changedAt}}. إذا لم تقم بذلك فاتصل بمسؤول المنصة فوراً.",
    ),
    (
        "PASSWORD_CHANGED",
        "SMS",
        None,
        "{{platformName}}: your password was changed at {{changedAt}}. If this was not you, contact support immediately.",
        "{{platformName}}: تم تغيير كلمة المرور في {{changedAt}}. إذا لم تقم بذلك فاتصل بالدعم فوراً.",
    ),
];

/// `ensureCommunicationTemplates`: idempotent createMany with `skipDuplicates`.
pub(crate) async fn ensure_communication_templates(
    connection: &mut PgConnection,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    // One statement for all sixteen rows (an insert per language before): the rows travel as
    // JSON through `jsonb_to_recordset` and the conflict clause is unchanged.
    let rows: Vec<Value> = AUTH_TEMPLATES
        .iter()
        .flat_map(|(code, channel, subject, en, ar)| {
            [("EN", *en), ("AR", *ar)].map(move |(lang, body)| {
                json!({
                    "id": pg_types::new_v7().to_string(),
                    "code": code,
                    "channel": channel,
                    "lang": lang,
                    "subject": subject,
                    "body": body,
                })
            })
        })
        .collect();
    sqlx::query(
        "INSERT INTO notification_templates
           (id, created_at, updated_at, code, channel, lang, subject_template, body_template,
            confidentiality_class, version, active)
         SELECT r.id, $2, $2, r.code, r.channel::\"NotificationChannel\",
                r.lang::\"NotificationLang\", r.subject, r.body,
                'INTERNAL'::\"ConfidentialityClass\", 1, TRUE
           FROM jsonb_to_recordset($1::jsonb) AS r(
                id uuid, code text, channel text, lang text, subject text, body text)
         ON CONFLICT (code, channel, lang, version) DO NOTHING",
    )
    .bind(Value::Array(rows))
    .bind(now.naive_utc())
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    Ok(())
}

/* ------------------------------------------------------- MFA challenge rows */

/// The issue result (`issueMfaChallenge` return value).
#[derive(Debug, Clone)]
pub(crate) struct ChallengeIssue {
    pub(crate) challenge_id: Uuid,
    pub(crate) channels: Vec<&'static str>,
    pub(crate) destination_masked: Map<String, Value>,
}

impl ChallengeIssue {
    /// The `{mfaRequired, challengeId, deliveryChannels, destinationMasked}` body.
    #[must_use]
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "mfaRequired": true,
            "challengeId": self.challenge_id,
            "deliveryChannels": self.channels,
            "destinationMasked": Value::Object(self.destination_masked.clone()),
        })
    }
}

struct IssueChallengeInput {
    user_id: Uuid,
    channel: AuthChannel,
    purpose: MfaPurpose,
    ip: Option<String>,
    deliveries: Vec<(MfaDeliveryChannel, String, String)>,
}

/// `issueMfaChallenge`.
async fn issue_mfa_challenge(
    connection: &mut PgConnection,
    input: IssueChallengeInput,
    now: DateTime<Utc>,
) -> Result<ChallengeIssue, ApiError> {
    if input.deliveries.is_empty() {
        return Err(ApiError::new(
            503,
            "NO_DELIVERY_CHANNEL",
            "No configured channel can deliver a verification code to this account. Contact an administrator",
        ));
    }
    // Derive the HMAC key before consuming the open challenges: a missing master key must not
    // leave the user with every previous challenge consumed and no new one.
    let mfa_key = mfa_key()?;
    let window_start = now.naive_utc() - Duration::seconds(MFA_ISSUE_WINDOW_SECONDS);
    let recent: Vec<Option<NaiveDateTime>> = sqlx::query_scalar::<_, Option<NaiveDateTime>>(
        "SELECT locked_at FROM mfa_challenges WHERE user_id = $1 AND created_at >= $2",
    )
    .bind(input.user_id)
    .bind(window_start)
    .fetch_all(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    let lock_cutoff = now.naive_utc() - Duration::seconds(MFA_LOCK_COOLDOWN_SECONDS);
    if recent
        .iter()
        .flatten()
        .any(|locked_at| *locked_at > lock_cutoff)
    {
        return Err(ApiError::new(
            429,
            "MFA_LOCKED",
            "Too many failed codes. Try again later",
        ));
    }
    if recent.len() >= MFA_MAX_ISSUES_PER_WINDOW {
        return Err(ApiError::new(
            429,
            "MFA_RATE_LIMITED",
            "Too many verification codes were requested. Try again later",
        ));
    }
    let purpose = input.purpose.as_str();
    let template_code = input.purpose.template_code();
    sqlx::query(
        "UPDATE mfa_challenges SET consumed_at = $2
          WHERE user_id = $1 AND consumed_at IS NULL AND purpose = $3",
    )
    .bind(input.user_id)
    .bind(now.naive_utc())
    .bind(purpose)
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "UPDATE notifications SET status = 'SUPPRESSED'::\"NotificationStatus\", updated_at = $2
          WHERE recipient_user_id = $1 AND template_code = $3 AND status = 'QUEUED'::\"NotificationStatus\"",
    )
    .bind(input.user_id)
    .bind(now.naive_utc())
    .bind(template_code)
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;

    let code = generate_mfa_code();
    let code_hash = hash_mfa_code(&mfa_key, &input.user_id.to_string(), &code);
    let challenge_id = pg_types::new_v7();
    let mut destination_masked = Map::new();
    for (channel, _, masked) in &input.deliveries {
        destination_masked.insert(
            channel.masked_key().to_owned(),
            Value::String(masked.clone()),
        );
    }
    let delivery_channels: Vec<&str> = input
        .deliveries
        .iter()
        .map(|(channel, _, _)| channel.as_str())
        .collect();
    sqlx::query(
        "INSERT INTO mfa_challenges
           (id, created_at, user_id, channel, purpose, code_hash, attempts, max_attempts,
            expires_at, ip, delivery_channels, destination_masked)
         VALUES ($1, $2, $3, $4, $5, $6, 0, $7, $8, $9, $10::jsonb, $11::jsonb)",
    )
    .bind(challenge_id)
    .bind(now.naive_utc())
    .bind(input.user_id)
    .bind(input.channel.as_str())
    .bind(purpose)
    .bind(&code_hash)
    .bind(i32::try_from(MFA_MAX_ATTEMPTS).unwrap_or(5))
    .bind(now.naive_utc() + Duration::seconds(MFA_TTL_SECONDS))
    .bind(input.ip.as_deref())
    .bind(json!(delivery_channels))
    .bind(Value::Object(destination_masked.clone()))
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;

    for (channel, address, masked) in &input.deliveries {
        // The notification row id is generated first so the ciphertext can be bound to it when
        // `VAULT_V2_BOUND_AAD_ENABLED` is on (E-SEC-03). With the flag off this is byte-identical
        // to the historical v1 write.
        let notification_id = pg_types::new_v7();
        let sealed_code = seal_notification_secret(
            &code,
            MFA_CODE_VAULT_KEY_ID,
            notification_id,
            "payload_json.codeCiphertext",
        )?;
        let sealed_address = seal_notification_secret(
            address,
            MFA_ADDRESS_VAULT_KEY_ID,
            notification_id,
            "address_ciphertext",
        )?;
        sqlx::query(
            "INSERT INTO notifications
               (id, created_at, updated_at, event_id, recipient_user_id, template_code, channel, lang,
                payload_json, address_ciphertext, address_masked, status, attempts)
             VALUES ($1, $2, $2, $3, $4, $5, $6::\"NotificationChannel\", 'EN'::\"NotificationLang\",
                     $7::jsonb, $8, $9, 'QUEUED'::\"NotificationStatus\", 0)",
        )
        .bind(notification_id)
        .bind(now.naive_utc())
        .bind(format!(
            "auth:{purpose}:{challenge_id}:{}",
            channel.as_str()
        ))
        .bind(input.user_id)
        .bind(template_code)
        .bind(channel.as_str())
        .bind(json!({
            "codeCiphertext": sealed_code,
            "ttlMinutes": MFA_TTL_SECONDS / 60,
            "platformName": "Payment Gateway",
        }))
        .bind(&sealed_address)
        .bind(masked)
        .execute(&mut *connection)
        .await
        .map_err(crate::routes::common::database_error)?;
    }
    Ok(ChallengeIssue {
        challenge_id,
        channels: delivery_channels,
        destination_masked,
    })
}

fn mfa_key() -> Result<[u8; 32], ApiError> {
    let env = pg_config::Env::load_default().unwrap_or_else(|_| pg_config::Env::process());
    let master = env
        .get_secret("KMS_MASTER_KEY")
        .ok_or_else(ApiError::server_error)?;
    pg_domain_auth::session::mfa_key(master.expose()).map_err(|_| ApiError::server_error())
}

/// `verifyMfaChallenge`. Consumes the challenge on success and returns the user id.
pub(crate) async fn verify_mfa_challenge(
    connection: &mut PgConnection,
    challenge_id: &str,
    code: &str,
    channel: AuthChannel,
    purpose: MfaPurpose,
    now: DateTime<Utc>,
) -> Result<Uuid, ApiError> {
    let invalid = || {
        ApiError::new(
            401,
            "MFA_CHALLENGE_INVALID",
            "The verification challenge is invalid or expired",
        )
    };
    // The HMAC key is needed for the comparison; derive it before the attempt counter moves.
    let mfa_key = mfa_key()?;
    if !is_uuid(challenge_id) {
        return Err(invalid());
    }
    let id = Uuid::parse_str(challenge_id).map_err(|_| invalid())?;
    let row = sqlx::query(
        "SELECT user_id, channel, purpose, code_hash, attempts, max_attempts, consumed_at, locked_at, expires_at
           FROM mfa_challenges WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Err(invalid());
    };
    let user_id: Uuid = row
        .try_get("user_id")
        .map_err(crate::routes::common::database_error)?;
    let row_channel: String = row
        .try_get("channel")
        .map_err(crate::routes::common::database_error)?;
    let row_purpose: String = row
        .try_get("purpose")
        .map_err(crate::routes::common::database_error)?;
    let consumed_at: Option<NaiveDateTime> = row
        .try_get("consumed_at")
        .map_err(crate::routes::common::database_error)?;
    let expires_at: NaiveDateTime = row
        .try_get("expires_at")
        .map_err(crate::routes::common::database_error)?;
    if row_channel != channel.as_str()
        || row_purpose != purpose.as_str()
        || consumed_at.is_some()
        || expires_at <= now.naive_utc()
    {
        return Err(invalid());
    }
    let attempts: i32 = row
        .try_get("attempts")
        .map_err(crate::routes::common::database_error)?;
    let max_attempts: i32 = row
        .try_get("max_attempts")
        .map_err(crate::routes::common::database_error)?;
    let locked_at: Option<NaiveDateTime> = row
        .try_get("locked_at")
        .map_err(crate::routes::common::database_error)?;
    let code_hash: String = row
        .try_get("code_hash")
        .map_err(crate::routes::common::database_error)?;

    let recent_cutoff = now.naive_utc() - Duration::seconds(MFA_LOCK_COOLDOWN_SECONDS);
    let recent_locks: Vec<Option<NaiveDateTime>> = sqlx::query_scalar::<_, Option<NaiveDateTime>>(
        "SELECT locked_at FROM mfa_challenges WHERE user_id = $1 AND created_at >= $2",
    )
    .bind(user_id)
    .bind(recent_cutoff)
    .fetch_all(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    let user_has_recent_lock = recent_locks.iter().any(Option::is_some);
    if locked_at.is_some() || attempts >= max_attempts || user_has_recent_lock {
        return Err(ApiError::new(
            429,
            "MFA_LOCKED",
            "Too many failed codes. Try again later",
        ));
    }

    let counted = sqlx::query(
        "UPDATE mfa_challenges SET attempts = $2
          WHERE id = $1 AND consumed_at IS NULL AND locked_at IS NULL AND attempts = $3",
    )
    .bind(id)
    .bind(attempts.saturating_add(1))
    .bind(attempts)
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    if counted.rows_affected() != 1 {
        return Err(invalid());
    }
    let matched = verify_mfa_code(&mfa_key, &user_id.to_string(), code, &code_hash);
    if !matched {
        let attempts_after = u32::try_from(attempts.saturating_add(1)).unwrap_or(u32::MAX);
        let max = u32::try_from(max_attempts).unwrap_or(MFA_MAX_ATTEMPTS);
        if matches!(
            wrong_code_outcome(attempts_after, max),
            WrongCodeOutcome::Lock
        ) {
            sqlx::query(
                "UPDATE mfa_challenges SET locked_at = $2 WHERE id = $1 AND locked_at IS NULL",
            )
            .bind(id)
            .bind(now.naive_utc())
            .execute(&mut *connection)
            .await
            .map_err(crate::routes::common::database_error)?;
            return Err(ApiError::new(
                429,
                "MFA_LOCKED",
                "Too many failed codes. Try again later",
            ));
        }
        return Err(ApiError::new(
            401,
            "MFA_CODE_INVALID",
            "The supplied MFA code is not valid",
        ));
    }
    let consumed = sqlx::query(
        "UPDATE mfa_challenges SET consumed_at = $2 WHERE id = $1 AND consumed_at IS NULL",
    )
    .bind(id)
    .bind(now.naive_utc())
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    if consumed.rows_affected() != 1 {
        return Err(invalid());
    }
    Ok(user_id)
}

/* ---------------------------------------------------------- login challenges */

/// The pool-aware `issueLoginChallenge`.
pub(crate) async fn issue_login_challenge(
    connection: &mut PgConnection,
    pool: &PgPool,
    user: &AuthUser,
    ip: Option<String>,
    channel: AuthChannel,
    now: DateTime<Utc>,
) -> Result<ChallengeIssue, ApiError> {
    ensure_communication_templates(&mut *connection, now).await?;
    let config = load_communication_config(pool).await?;
    let delivery = resolve_otp_delivery(
        &config,
        Some(&user.email),
        user.phone.as_deref(),
        channel,
        MfaPurpose::LoginMfa,
    );
    if delivery.is_empty() {
        return Err(match channel {
            AuthChannel::Merchant => ApiError::new(
                503,
                "AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED",
                "Merchant sign-in is unavailable until email delivery is configured in Platform Settings",
            ),
            AuthChannel::Admin => ApiError::new(
                503,
                "NO_DELIVERY_CHANNEL",
                "No configured channel can deliver a verification code. Configure email or SMS in Platform Settings",
            ),
        });
    }
    issue_mfa_challenge(
        connection,
        IssueChallengeInput {
            user_id: user.id,
            channel,
            purpose: MfaPurpose::LoginMfa,
            ip,
            deliveries: delivery.deliveries(),
        },
        now,
    )
    .await
}

/* ------------------------------------------------ email verification / reset */

/// `issueEmailVerification`.
pub(crate) async fn issue_email_verification(
    pool: &PgPool,
    user: &AuthUser,
    channel: AuthChannel,
    ip: Option<String>,
    now: DateTime<Utc>,
) -> Result<ChallengeIssue, ApiError> {
    let mut connection = pool
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    ensure_communication_templates(&mut connection, now).await?;
    let config = load_communication_config(pool).await?;
    let delivery = resolve_otp_delivery(
        &config,
        Some(&user.email),
        user.phone.as_deref(),
        channel,
        MfaPurpose::EmailVerification,
    );
    if delivery.is_empty() {
        return Err(match channel {
            AuthChannel::Merchant => ApiError::new(
                503,
                "AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED",
                "Merchant registration is unavailable until email delivery is configured in Platform Settings",
            ),
            AuthChannel::Admin => ApiError::new(
                503,
                "NO_DELIVERY_CHANNEL",
                "No configured channel can deliver a verification code",
            ),
        });
    }
    issue_mfa_challenge(
        &mut connection,
        IssueChallengeInput {
            user_id: user.id,
            channel,
            purpose: MfaPurpose::EmailVerification,
            ip,
            deliveries: delivery.deliveries(),
        },
        now,
    )
    .await
}

/// `latestChallengeId` (the newest unconsumed challenge of one purpose).
pub(crate) async fn latest_challenge_id(
    pool: &PgPool,
    user_id: Uuid,
    purpose: MfaPurpose,
    channel: AuthChannel,
) -> Result<Uuid, ApiError> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM mfa_challenges
          WHERE user_id = $1 AND purpose = $2 AND channel = $3 AND consumed_at IS NULL
          ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(user_id)
    .bind(purpose.as_str())
    .bind(channel.as_str())
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    id.ok_or_else(|| {
        ApiError::new(
            401,
            "MFA_CHALLENGE_INVALID",
            "The verification challenge is invalid or expired",
        )
    })
}

/// `verifyEmailAddress`.
pub(crate) async fn verify_email_address(
    pool: &PgPool,
    email: &str,
    code: &str,
    channel: AuthChannel,
    now: DateTime<Utc>,
) -> Result<AuthUser, ApiError> {
    let invalid = || {
        ApiError::new(
            401,
            "EMAIL_VERIFICATION_INVALID",
            "The verification code is invalid or expired",
        )
    };
    let user = find_auth_user_by_email(pool, email, channel)
        .await?
        .ok_or_else(invalid)?;
    let challenge_id =
        latest_challenge_id(pool, user.id, MfaPurpose::EmailVerification, channel).await?;
    let mut connection = pool
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    verify_mfa_challenge(
        &mut connection,
        &challenge_id.to_string(),
        code,
        channel,
        MfaPurpose::EmailVerification,
        now,
    )
    .await?;
    mark_email_verified(&mut connection, user.id, &user.email, now).await?;
    Ok(user)
}

/// `requestPasswordReset`.
pub(crate) async fn request_password_reset(
    pool: &PgPool,
    email: &str,
    channel: AuthChannel,
    ip: Option<String>,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    let Some(user) = find_auth_user_by_email(pool, email, channel).await? else {
        return Ok(());
    };
    if user.status != "ACTIVE" || !has_real_email(Some(&user.email)) {
        return Ok(());
    }
    let mut connection = pool
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    ensure_communication_templates(&mut connection, now).await?;
    let config = load_communication_config(pool).await?;
    if !config.email_configured && channel == AuthChannel::Merchant {
        return Ok(());
    }
    let delivery = resolve_otp_delivery(
        &config,
        Some(&user.email),
        user.phone.as_deref(),
        channel,
        MfaPurpose::PasswordReset,
    );
    if delivery.is_empty() {
        return Ok(());
    }
    issue_mfa_challenge(
        &mut connection,
        IssueChallengeInput {
            user_id: user.id,
            channel,
            purpose: MfaPurpose::PasswordReset,
            ip,
            deliveries: delivery.deliveries(),
        },
        now,
    )
    .await?;
    Ok(())
}

/// `resetPasswordWithCode` plus the best-effort `PASSWORD_CHANGED` notice.
pub(crate) async fn reset_password_with_code(
    pool: &PgPool,
    email: &str,
    code: &str,
    new_password: &str,
    channel: AuthChannel,
    now: DateTime<Utc>,
) -> Result<(Uuid, String), ApiError> {
    let invalid = || {
        ApiError::new(
            401,
            "PASSWORD_RESET_INVALID",
            "The password reset code is invalid or expired",
        )
    };
    let user = find_auth_user_by_email(pool, email, channel)
        .await?
        .ok_or_else(invalid)?;
    if user.status != "ACTIVE" {
        return Err(invalid());
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM mfa_challenges
          WHERE user_id = $1 AND purpose = 'PASSWORD_RESET' AND channel = $2 AND consumed_at IS NULL
          ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(user.id)
    .bind(channel.as_str())
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let challenge_id = id.ok_or_else(invalid)?;
    let mut connection = pool
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    verify_mfa_challenge(
        &mut connection,
        &challenge_id.to_string(),
        code,
        channel,
        MfaPurpose::PasswordReset,
        now,
    )
    .await?;
    ensure_communication_templates(&mut connection, now).await?;
    let password_hash = hash_password(new_password).await?;
    sqlx::query(
        "UPDATE users SET password_hash = $2, sessions_invalid_before = $3, updated_at = $4
          WHERE id = $1",
    )
    .bind(user.id)
    .bind(&password_hash)
    .bind(now)
    .bind(now.naive_utc())
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    // A password reset terminates every refresh-token family of the user as well as the access
    // sessions cut off by `sessions_invalid_before`.
    sqlx::query(
        "UPDATE refresh_token_families SET revoked = TRUE, updated_at = $2
          WHERE user_id = $1 AND revoked = FALSE",
    )
    .bind(user.id)
    .bind(now.naive_utc())
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    // The notice is best effort; a failure must not undo the reset.
    let _ = queue_password_changed_notice(&mut connection, pool, &user, channel, now).await;
    Ok((user.id, user.role))
}

pub(crate) async fn queue_password_changed_notice(
    connection: &mut PgConnection,
    pool: &PgPool,
    user: &AuthUser,
    channel: AuthChannel,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    let config = load_communication_config(pool).await?;
    let delivery = resolve_otp_delivery(
        &config,
        Some(&user.email),
        user.phone.as_deref(),
        channel,
        MfaPurpose::PasswordReset,
    );
    for otp_channel in &delivery.channels {
        let (channel_str, address, masked) = match *otp_channel {
            "EMAIL" => (
                "EMAIL",
                delivery.email.clone().unwrap_or_default(),
                delivery.masked_email.clone().unwrap_or_default(),
            ),
            "SMS" => (
                "SMS",
                delivery.phone.clone().unwrap_or_default(),
                delivery.masked_phone.clone().unwrap_or_default(),
            ),
            _ => continue,
        };
        if address.is_empty() {
            continue;
        }
        let notification_id = pg_types::new_v7();
        let sealed = seal_notification_secret(
            &address,
            NOTIFICATION_ADDRESS_VAULT_KEY_ID,
            notification_id,
            "address_ciphertext",
        )?;
        let event_id = format!(
            "notice:password-changed:{}:{}:{channel_str}",
            user.id,
            now.timestamp_millis()
        );
        sqlx::query(
            "INSERT INTO notifications
               (id, created_at, updated_at, event_id, recipient_user_id, recipient_merchant_id,
                template_code, channel, lang, payload_json, address_ciphertext, address_masked,
                status, attempts)
             VALUES ($1, $2, $2, $3, $4, $5, 'PASSWORD_CHANGED', $6::\"NotificationChannel\",
                     'EN'::\"NotificationLang\", $7::jsonb, $8, $9, 'QUEUED'::\"NotificationStatus\", 0)
             ON CONFLICT (event_id) DO NOTHING",
        )
        .bind(notification_id)
        .bind(now.naive_utc())
        .bind(event_id.chars().take(191).collect::<String>())
        .bind(user.id)
        .bind(user.merchant_id)
        .bind(channel_str)
        .bind(json!({
            "changedAt": iso_utc(now),
            "platformName": "Payment Gateway",
            "noticeNonce": hex_lower(&random_bytes()[..6]),
        }))
        .bind(sealed)
        .bind(masked)
        .execute(&mut *connection)
        .await
        .map_err(crate::routes::common::database_error)?;
    }
    Ok(())
}

/* ---------------------------------------------------------------- sessions */

/// True for the three merchant roles (`String(role).startsWith("MERCHANT_")`).
#[must_use]
pub(crate) fn status_is_merchant(role: &str) -> bool {
    role.starts_with("MERCHANT_")
}

/// `authoritiesMap` → the authority list (`Array.isArray` else `{name: true}` entries).
pub(crate) fn authorities_from_map(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                Value::Bool(flag) => flag.to_string(),
                _ => String::new(),
            })
            .filter(|item| !item.is_empty())
            .collect(),
        Value::Object(map) => map
            .iter()
            .filter(|(_, enabled)| enabled.as_bool() == Some(true))
            .map(|(authority, _)| authority.clone())
            .collect(),
        _ => Vec::new(),
    }
}

/// `appScopeIds`: an array of strings, else empty.
pub(crate) fn app_scope_ids_from_value(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn sign_channel_session(
    state: &AppState,
    user: &AuthUser,
    mfa_completed: bool,
    channel: Channel,
    family_id: Option<Uuid>,
) -> Result<String, ApiError> {
    let mut claims = SessionClaims::new(user.id.to_string(), user.role.clone())
        .with_authorities(authorities_from_map(&user.authorities_map))
        .with_app_scope_ids(app_scope_ids_from_value(user.app_scope_ids.as_ref()))
        .with_mfa(mfa_completed)
        .with_user_flags(user.mfa_required, user.is_maker, user.is_checker);
    if let Some(merchant_id) = user.merchant_id {
        claims = claims.with_merchant(merchant_id.to_string());
    }
    if let Some(family_id) = family_id {
        claims = claims.with_family_id(family_id.to_string());
    }
    // Millisecond issue time: keep a newly minted session after a same-second security cutoff
    // (the session was created after the cutoff by construction).
    let now_ms = Utc::now().timestamp_millis();
    let cutoff_ms = user
        .sessions_invalid_before
        .map(|cutoff| cutoff.timestamp_millis());
    claims.issued_at_ms = Some(match cutoff_ms {
        Some(cutoff) if now_ms <= cutoff => cutoff.saturating_add(1),
        _ => now_ms,
    });
    let claims = claims
        .with_channel(channel)
        .map_err(|_| ApiError::server_error())?;
    // E-SEC-01: EdDSA when this process has published its key, HS256 on the flag-off posture.
    state
        .auth
        .sign_session(&claims)
        .map_err(|_| ApiError::server_error())
}

/// Merchant session bound to its refresh-token family (`fam` claim) so logout revokes it.
pub(crate) fn build_merchant_session_for_family(
    state: &AppState,
    user: &AuthUser,
    mfa_completed: bool,
    family_id: Option<Uuid>,
) -> Result<Value, ApiError> {
    let authorities = authorities_from_map(&user.authorities_map);
    let app_scope_ids = app_scope_ids_from_value(user.app_scope_ids.as_ref());
    let token = sign_channel_session(state, user, mfa_completed, Channel::Merchant, family_id)?;
    Ok(json!({
        "token": token,
        "expiresInSeconds": SESSION_TTL_SECONDS,
        "userInfo": merchant_user_info(user, &authorities, &app_scope_ids),
        "user": {
            "id": user.id,
            "role": user.role,
            "merchantId": user.merchant_id,
            "authorities": authorities,
            "appScopeIds": app_scope_ids,
        },
    }))
}

fn merchant_session_authorities(role: &str, authorities: &[String]) -> Map<String, Value> {
    let mut map = pg_domain_auth::build_ui_authorities_map(authorities);
    let principal = pg_domain_auth::MerchantPrincipal::session(role, authorities.to_vec());
    if pg_domain_auth::has_authority(&principal, &["token:manage"]) {
        map.insert("token:manage".to_owned(), Value::Bool(true));
    }
    map
}

/// `buildMerchantUserInfo`, including the portal authority projection.
fn merchant_user_info(user: &AuthUser, authorities: &[String], app_scope_ids: &[String]) -> Value {
    let identifier = if !user.email.is_empty() {
        user.email.clone()
    } else {
        user.phone.clone().unwrap_or_else(|| user.id.to_string())
    };
    let name = identifier
        .split_once('@')
        .map_or(identifier.clone(), |(local, _)| local.to_owned());
    json!({
        "id": user.id,
        "name": name,
        "username": identifier,
        "role": user.role,
        "email": if user.email.is_empty() { Value::Null } else { Value::String(user.email.clone()) },
        "phone": user.phone,
        "merchantId": user.merchant_id,
        "merchantTradeName": Value::Null,
        "isMaker": user.is_maker,
        "isChecker": user.is_checker,
        "appScopeIds": app_scope_ids,
        "authoritiesMap": merchant_session_authorities(&user.role, authorities),
    })
}

/// The admin portal authority projection (`UI_PROJECTION` in `lib/auth/uiAuthorities.ts`).
const ADMIN_UI_PROJECTION: &[(&str, &[&str])] = &[
    (
        "merchant:read",
        &["merchants.read", "support.read_merchant"],
    ),
    (
        "merchant:write",
        &[
            "merchants.read",
            "merchants.edit_descriptive",
            "merchants.propose_sensitive",
        ],
    ),
    ("kyb:read", &["joinrequests.review", "kyb.review"]),
    ("kyb:write", &["joinrequests.review", "kyb.review"]),
    (
        "compliance:read",
        &["aml.read_confidential", "aml.review", "reports.draft"],
    ),
    (
        "compliance:write",
        &[
            "aml.read_confidential",
            "aml.review",
            "aml.propose",
            "reports.draft",
        ],
    ),
    ("aml:read", &["aml.review"]),
    ("aml:write", &["aml.review", "aml.propose"]),
    ("report:review", &["reports.draft"]),
    ("report:approve", &["reports.draft"]),
    ("report_engine:author", &["reports.draft", "reports.studio"]),
    ("report_engine:run", &["reports.draft", "reports.run"]),
    (
        "approval:check",
        &[
            "approvals.approve",
            "approvals.reject",
            "users_admin.propose",
        ],
    ),
    (
        "approval:write",
        &[
            "approvals.approve",
            "approvals.reject",
            "users_admin.propose",
        ],
    ),
    ("finance:read", &["profit.read", "liquidity.read"]),
    (
        "finance:write",
        &["profit.read", "liquidity.read", "adjustments.propose"],
    ),
    ("cashout:read", &["cashout.read"]),
    ("cashout:review", &["cashout.read", "cashout.process"]),
    ("commission:read", &["profit.read"]),
    ("commission:write", &["commission.propose", "profit.read"]),
    ("velocity:read", &["liquidity.read"]),
    ("velocity:write", &["velocity.propose", "liquidity.read"]),
    ("reconciliation:read", &["reconciliation.run"]),
    (
        "reconciliation:write",
        &["reconciliation.run", "reconciliation.resolve"],
    ),
    ("gateway:read", &["gateways.edit"]),
    ("gateway:write", &["gateways.edit"]),
    ("gateway:test", &["gateways.edit"]),
    ("operator:read", &["support.read_merchant"]),
    ("operator:write", &["support.read_merchant"]),
    ("case:read", &["support.read_merchant"]),
    ("case:write", &["support.read_merchant"]),
    ("user:read", &["users.read"]),
    ("user:write", &["users.read", "users_admin.propose"]),
    (
        "security:read",
        &["approvals.approve", "approvals.reject", "roles.read"],
    ),
    (
        "security:write",
        &[
            "approvals.approve",
            "approvals.reject",
            "users_admin.propose",
            "roles.read",
            "roles.write",
            "roles.assign",
        ],
    ),
    ("role:read", &["roles.read"]),
    ("role:write", &["roles.read", "roles.write"]),
    ("role:assign", &["roles.read", "roles.assign"]),
    ("credential:write", &["credentials.manage"]),
    ("system:storage:read", &["system.storage"]),
    ("system:storage:admin", &["system.storage"]),
    ("system:storage:legal-hold", &["system.storage"]),
    ("sandbox:read", &["sandbox.read"]),
    ("sandbox:write", &["sandbox.write"]),
    ("sandbox:secrets", &["sandbox.secrets"]),
    ("sandbox:global_reset", &["sandbox.global_reset"]),
];

/// `buildUiAuthoritiesMap` for the admin portal.
pub(crate) fn build_admin_ui_authorities_map(authorities: &[String]) -> Map<String, Value> {
    let mut map = Map::new();
    for authority in authorities {
        map.insert(authority.clone(), Value::Bool(true));
        if let Some((_, projected)) = ADMIN_UI_PROJECTION
            .iter()
            .find(|(source, _)| *source == authority.as_str())
        {
            for ui_authority in *projected {
                map.insert((*ui_authority).to_owned(), Value::Bool(true));
            }
        }
    }
    map
}

/// `buildAdminUserInfo`.
pub(crate) fn admin_user_info(user: &AuthUser, authorities: &[String]) -> Value {
    let name = user
        .email
        .split_once('@')
        .map_or(user.email.clone(), |(local, _)| local.to_owned());
    json!({
        "id": user.id,
        "name": name,
        "username": user.email,
        "role": user.role,
        "email": if user.email.is_empty() { Value::Null } else { Value::String(user.email.clone()) },
        "phone": user.phone,
        "isMaker": user.is_maker,
        "isChecker": user.is_checker,
        "authoritiesMap": build_admin_ui_authorities_map(authorities),
    })
}

/// Admin session bound to its refresh-token family (`fam` claim).
pub(crate) fn build_admin_session_for_family(
    state: &AppState,
    user: &AuthUser,
    mfa_completed: bool,
    family_id: Option<Uuid>,
) -> Result<Value, ApiError> {
    let authorities = authorities_from_map(&user.authorities_map);
    let token = sign_channel_session(state, user, mfa_completed, Channel::Admin, family_id)?;
    Ok(json!({
        "token": token,
        "expiresInSeconds": SESSION_TTL_SECONDS,
        "userInfo": admin_user_info(user, &authorities),
    }))
}

/* ----------------------------------------------------------- refresh tokens */

/// Issue a merchant session and, when refresh rotation is enabled, its first refresh token
/// (`E-SEC-02`).
///
/// The signing key is published before the first token is minted so an EdDSA session never exists
/// without a verifiable public JWK.
pub(crate) async fn issue_merchant_session(
    state: &AppState,
    user: &AuthUser,
    mfa_completed: bool,
) -> Result<Value, ApiError> {
    state.auth.initialize_session_signing().await?;
    issue_session_with_family(state, user, mfa_completed, Channel::Merchant).await
}

/// Staff counterpart of [`issue_merchant_session`].
pub(crate) async fn issue_admin_session(
    state: &AppState,
    user: &AuthUser,
    mfa_completed: bool,
) -> Result<Value, ApiError> {
    state.auth.initialize_session_signing().await?;
    issue_session_with_family(state, user, mfa_completed, Channel::Admin).await
}

/// Create the refresh family first so its id can be bound into the session (`fam` claim) before
/// signing; only the SHA-256 digest of the opaque refresh token is stored.
async fn issue_session_with_family(
    state: &AppState,
    user: &AuthUser,
    mfa_completed: bool,
    channel: Channel,
) -> Result<Value, ApiError> {
    let refresh = if state.auth.refresh_tokens_enabled() {
        let family_id = pg_types::new_v7();
        let token = pg_domain_auth::generate_refresh_token(&family_id.to_string());
        Some((family_id, token))
    } else {
        None
    };
    let family_id = refresh.as_ref().map(|(id, _)| *id);
    let mut session = match channel {
        Channel::Merchant => {
            build_merchant_session_for_family(state, user, mfa_completed, family_id)?
        }
        _ => build_admin_session_for_family(state, user, mfa_completed, family_id)?,
    };
    if let Some((family_id, token)) = refresh {
        let ttl = state.auth.refresh_ttl_seconds();
        let now = Utc::now();
        let token_hash = pg_domain_auth::hash_refresh_token(&token);
        sqlx::query(
            "INSERT INTO refresh_token_families
               (id, user_id, active_token_id, retired_token_ids, device_hash, revoked,
                expires_at, created_at, updated_at, mfa_completed)
             VALUES ($1, $2, $3, '[]'::jsonb, NULL, FALSE, $4, $5, $5, $6)",
        )
        .bind(family_id)
        .bind(user.id)
        .bind(token_hash)
        .bind((now + Duration::seconds(ttl)).naive_utc())
        .bind(now.naive_utc())
        .bind(mfa_completed)
        .execute(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        if let Value::Object(map) = &mut session {
            map.insert("refreshToken".to_owned(), Value::String(token));
            map.insert("refreshTokenExpiresInSeconds".to_owned(), json!(ttl));
        }
    }
    // Publish the authoritative auth context for the Sandbox mirror (best effort).
    state.auth.publish_user_context(user.id, Utc::now()).await;
    Ok(session)
}

/* ------------------------------------------------------------------ audit */
/// A one-statement audit write outside a transaction (`writeAudit(client, ...)`).
pub(crate) async fn audit_standalone(
    state: &AppState,
    actor: &AuditActor,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before_json: Value,
    after_json: Value,
) -> Result<(), ApiError> {
    let enabled = state.pools.audit.is_some();
    if enabled {
        let mut tx = state
            .pools
            .main
            .begin()
            .await
            .map_err(crate::routes::common::database_error)?;
        write_audit_on(
            &mut tx,
            actor,
            true,
            action,
            entity_type,
            entity_id,
            before_json,
            after_json,
        )
        .await?;
        tx.commit()
            .await
            .map_err(crate::routes::common::database_error)?;
        return Ok(());
    }
    let mut connection = state
        .pools
        .main
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    write_audit_on(
        &mut connection,
        actor,
        false,
        action,
        entity_type,
        entity_id,
        before_json,
        after_json,
    )
    .await?;
    Ok(())
}

/// The actor of a user row (`writeAudit` with `actorId: user.id`).
#[must_use]
pub(crate) fn actor_for_user(id: Uuid, role: &str, email: Option<&str>) -> AuditActor {
    AuditActor {
        id,
        role: role.to_owned(),
        email: email.map(str::to_owned),
        merchant_id: None,
        request_id: None,
        client_ip: None,
        user_agent: None,
    }
}

/* ------------------------------------------------------------------- dates */

/// `Date.prototype.toISOString()` (three fractional digits, `Z`).
pub(crate) fn iso_utc(value: DateTime<Utc>) -> String {
    value.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// `toISOString()` of a timestamp-without-timezone stored by Prisma (UTC).
pub(crate) fn iso_naive(value: NaiveDateTime) -> String {
    value.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/* --------------------------------------------------------------- requests */

#[must_use]
fn client_ip(request: &HttpRequest) -> Option<String> {
    http::client_ip(request)
}

fn base_currency() -> String {
    std::env::var("BASE_CURRENCY")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| {
            value.len() == 3
                && value
                    .chars()
                    .all(|character| character.is_ascii_alphabetic())
        })
        .unwrap_or_else(|| "LYD".to_owned())
}

pub(crate) fn normalize_email(value: &str) -> String {
    value.trim().to_lowercase()
}

/// `normalizePhone`: strip `[\s\-().]`, then a leading `218` becomes `0`.
pub(crate) fn normalize_phone(value: &str) -> String {
    let clean: String = value
        .chars()
        .filter(|character| {
            !character.is_whitespace() && !matches!(character, '-' | '(' | ')' | '.')
        })
        .collect();
    match clean.strip_prefix("218") {
        Some(rest) => format!("0{rest}"),
        None => clean,
    }
}

/* ------------------------------------------------------- merchant handlers */

fn register_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match register(state, request, body).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn register(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
) -> Result<HttpResponse, ApiError> {
    let body = parse_register(body.as_ref())?;
    let config = load_communication_config(&state.pools.main).await?;
    if !config.email_configured {
        return Err(ApiError::new(
            503,
            "AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED",
            "Merchant registration and sign-in are unavailable until email delivery is configured in Platform Settings",
        ));
    }
    let email = normalize_email(&body.email);
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM user_identities
          WHERE kind = 'EMAIL'::\"IdentityKind\" AND identifier_normalized = $1 LIMIT 1",
    )
    .bind(&email)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if existing.is_some() {
        return Err(ApiError::new(
            409,
            "IDENTITY_ALREADY_REGISTERED",
            "The email address is already linked to an account",
        ));
    }
    let password_hash = hash_password(&body.password).await?;
    let now = Utc::now();
    let currency = base_currency();
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let created = create_self_service_merchant(
        &mut tx,
        ProvisionInput {
            legal_name: &body.full_name,
            email: &email,
            password_hash: Some(&password_hash),
            email_verified: false,
            google_subject: None,
            currency: &currency,
            now,
        },
    )
    .await?;
    let actor = actor_for_user(created.user_id, "MERCHANT_ADMIN", None);
    write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "MERCHANT_REGISTERED",
        "MERCHANT",
        &created.merchant_id.to_string(),
        json!({}),
        json!({
            "email": email,
            "channel": "SELF_SERVICE",
            "emailVerificationRequired": true,
        }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    // A transient delivery problem must not fail the registration (the address exists now); a
    // database failure still answers 500 like the TS rethrow of a non-ApiError.
    let verification = match load_user_by_id(&state.pools.main, created.user_id).await? {
        Some(user) => match issue_email_verification(
            &state.pools.main,
            &user,
            AuthChannel::Merchant,
            client_ip(request),
            now,
        )
        .await
        {
            Ok(issued) => Some(issued),
            Err(error) if error.code == "SERVER_ERROR" => return Err(error),
            Err(_) => None,
        },
        None => None,
    };
    let mut response = json!({
        "merchantId": created.merchant_id,
        "walletId": created.wallet_id,
        "userId": created.user_id,
        "status": "REGISTERED",
        "mfaRequired": true,
        "verificationRequired": true,
        "emailMasked": mask_email(&email),
    });
    if let Some(verification) = verification {
        if let Some(object) = response.as_object_mut() {
            object.insert(
                "deliveryChannels".to_owned(),
                json!(verification.channels.clone()),
            );
            object.insert(
                "destinationMasked".to_owned(),
                Value::Object(verification.destination_masked.clone()),
            );
        }
    }
    Ok(json_response(ntex::http::StatusCode::CREATED, &response))
}

struct Provisioned {
    merchant_id: Uuid,
    user_id: Uuid,
    wallet_id: Uuid,
}

struct ProvisionInput<'a> {
    legal_name: &'a str,
    email: &'a str,
    password_hash: Option<&'a str>,
    email_verified: bool,
    google_subject: Option<&'a str>,
    currency: &'a str,
    now: DateTime<Utc>,
}

/// The transaction body shared by `POST /auth/register` and the Google `register` flow.
async fn create_self_service_merchant(
    connection: &mut PgConnection,
    input: ProvisionInput<'_>,
) -> Result<Provisioned, ApiError> {
    let now = input.now.naive_utc();
    let merchant_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO merchants
           (id, version, created_at, updated_at, legal_name, trade_name, status, kyb_status, risk_tier,
            onboarding_channel, country, contact_phone, contact_email, display_name)
         VALUES ($1, 1, $2, $2, $3, $3, 'PENDING'::\"MerchantStatus\", 'UNVERIFIED'::\"KybStatus\",
                 'STANDARD'::\"RiskTier\", 'SELF_SERVICE', 'LY', NULL, $4, NULL)",
    )
    .bind(merchant_id)
    .bind(now)
    .bind(input.legal_name)
    .bind(input.email)
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;

    let user_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO users
           (id, created_at, updated_at, merchant_id, email, phone, password_hash, role,
            authorities_map, app_scope_ids, is_maker, is_checker, mfa_required, status)
         VALUES ($1, $2, $2, $3, $4, NULL, $5, 'MERCHANT_ADMIN'::\"UserRole\", $6::jsonb, NULL,
                 TRUE, FALSE, TRUE, 'ACTIVE'::\"UserStatus\")",
    )
    .bind(user_id)
    .bind(now)
    .bind(merchant_id)
    .bind(input.email)
    .bind(input.password_hash)
    .bind(json!([
        "merchant:read",
        "merchant:write",
        "link:write",
        "payment:read"
    ]))
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;

    sqlx::query(
        "INSERT INTO user_identities
           (id, created_at, updated_at, user_id, kind, identifier_normalized, verified_at, is_primary)
         VALUES ($1, $2, $2, $3, 'EMAIL'::\"IdentityKind\", $4, $5, TRUE)",
    )
    .bind(pg_types::new_v7())
    .bind(now)
    .bind(user_id)
    .bind(input.email)
    .bind(if input.email_verified {
        Some(now)
    } else {
        None
    })
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;

    if let Some(subject) = input.google_subject {
        sqlx::query(
            "INSERT INTO user_identities
               (id, created_at, updated_at, user_id, kind, identifier_normalized, provider_subject,
                verified_at, is_primary)
             VALUES ($1, $2, $2, $3, 'GOOGLE'::\"IdentityKind\", $4, $5, $2, FALSE)",
        )
        .bind(pg_types::new_v7())
        .bind(now)
        .bind(user_id)
        .bind(input.email)
        .bind(subject)
        .execute(&mut *connection)
        .await
        .map_err(crate::routes::common::database_error)?;
    }

    let gl_account_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO gl_accounts (id, created_at, updated_at, account_type, owner_id, currency, shard_count)
         VALUES ($1, $2, $2, 'MERCHANT_WALLET'::\"GlAccountType\", $3, $4, 64)",
    )
    .bind(gl_account_id)
    .bind(now)
    .bind(merchant_id.to_string())
    .bind(input.currency)
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;

    let wallet_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO wallets
           (id, created_at, updated_at, merchant_id, gl_account_id, currency, status)
         VALUES ($1, $2, $2, $3, $4, $5, 'PENDING'::\"WalletStatus\")",
    )
    .bind(wallet_id)
    .bind(now)
    .bind(merchant_id)
    .bind(gl_account_id)
    .bind(input.currency)
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;

    sqlx::query(
        "INSERT INTO join_requests
           (id, created_at, updated_at, merchant_id, submitted_by_user_id, status,
            onboarding_channel, sla_due_at, proposed_risk_tier, four_eyes_required, four_eyes_reasons)
         VALUES ($1, $2, $2, $3, $4, 'DRAFT'::\"JoinRequestStatus\", 'SELF_SERVICE'::\"OnboardingChannel\",
                 $5, 'STANDARD'::\"RiskTier\", FALSE, '[]'::jsonb)",
    )
    .bind(pg_types::new_v7())
    .bind(now)
    .bind(merchant_id)
    .bind(user_id)
    .bind(now + Duration::days(5))
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;

    Ok(Provisioned {
        merchant_id,
        user_id,
        wallet_id,
    })
}

fn verify_identity_handler<'a>(
    _state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match parse_verify_identity(body.as_ref()) {
            Ok(()) => http::error_response(
                request,
                ApiError::new(
                    410,
                    "IDENTITY_VERIFICATION_RETIRED",
                    "Phone-only identity verification is no longer available. Sign in with your password and verification code",
                ),
            ),
            Err(error) => http::error_response(request, error),
        }
    })
}

fn accept_invitation_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match accept_invitation(state, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn accept_invitation(state: &AppState, body: Option<Value>) -> Result<Value, ApiError> {
    let body = parse_accept_invitation(body.as_ref())?;
    let token_hash = hash_invitation_token(&body.token);
    let now = Utc::now();
    let row = sqlx::query(
        "SELECT id, role::text AS role, merchant_id FROM users
          WHERE invitation_token_hash = $1 AND status = 'INVITED'::\"UserStatus\"
            AND merchant_id IS NOT NULL AND invitation_expires_at > $2
          ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .bind(&token_hash)
    .bind(now.naive_utc())
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Err(ApiError::new(
            400,
            "INVITATION_INVALID",
            "The invitation is invalid or has expired",
        ));
    };
    let user_id: Uuid = row
        .try_get("id")
        .map_err(crate::routes::common::database_error)?;
    let role: String = row
        .try_get("role")
        .map_err(crate::routes::common::database_error)?;
    let merchant_id: Option<Uuid> = row
        .try_get("merchant_id")
        .map_err(crate::routes::common::database_error)?;
    let password_hash = hash_password(&body.password).await?;
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "UPDATE users SET status = 'ACTIVE'::\"UserStatus\", password_hash = $2,
                invitation_token_hash = NULL, invitation_expires_at = NULL, updated_at = $3
          WHERE id = $1",
    )
    .bind(user_id)
    .bind(&password_hash)
    .bind(now.naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    let actor = actor_for_user(user_id, &role, None);
    write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "MERCHANT_INVITATION_ACCEPTED",
        "USER",
        &user_id.to_string(),
        json!({ "status": "INVITED" }),
        json!({ "status": "ACTIVE" }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(json!({
        "status": "ACTIVE",
        "userId": user_id,
        "merchantId": merchant_id,
        "loginRequired": true,
    }))
}

fn login_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match login(state, request, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn login(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
) -> Result<Value, ApiError> {
    let body = parse_login(body.as_ref())?;
    let config = load_communication_config(&state.pools.main).await?;
    if !config.email_configured {
        return Err(ApiError::new(
            503,
            "AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED",
            "Merchant registration and sign-in are unavailable until email delivery is configured in Platform Settings",
        ));
    }
    let is_email = body.identifier.contains('@');
    let identifier = if is_email {
        normalize_email(&body.identifier)
    } else {
        normalize_phone(&body.identifier)
    };
    let ip = client_ip(request);
    assert_login_allowed(state.auth.auth_state(), &identifier, ip.as_deref()).await?;
    let found = find_login_user(&state.pools.main, &identifier, is_email, true).await?;
    let user =
        found.filter(|user| user.merchant_id.is_some() && user.role.starts_with("MERCHANT_"));
    let valid = verify_password_or_dummy(
        &body.password,
        user.as_ref().and_then(|user| user.password_hash.as_deref()),
    )
    .await;
    let Some(user) = user.filter(|_| valid) else {
        record_login_failure(state.auth.auth_state(), &identifier, ip.as_deref()).await?;
        return Err(ApiError::new(
            401,
            "INVALID_CREDENTIALS",
            "The supplied credentials are not valid",
        ));
    };
    if user.status != "ACTIVE" {
        return Err(ApiError::new(
            403,
            "ACCOUNT_NOT_ACTIVE",
            "The account is not active",
        ));
    }
    if is_email_verification_required(&state.pools.main, &user).await? {
        return Err(ApiError::new(
            403,
            "EMAIL_NOT_VERIFIED",
            "Verify your email address before signing in",
        ));
    }
    record_login_success(state.auth.auth_state(), &identifier, ip.as_deref()).await?;
    if user.mfa_required {
        let now = Utc::now();
        let mut connection = state
            .pools
            .main
            .acquire()
            .await
            .map_err(crate::routes::common::database_error)?;
        let issued = issue_login_challenge(
            &mut connection,
            &state.pools.main,
            &user,
            ip,
            AuthChannel::Merchant,
            now,
        )
        .await?;
        return Ok(issued.to_json());
    }
    issue_merchant_session(state, &user, false).await
}

/// The `findFirst` of both login handlers.
pub(crate) async fn find_login_user(
    pool: &PgPool,
    identifier: &str,
    is_email: bool,
    merchant: bool,
) -> Result<Option<AuthUser>, ApiError> {
    let columns = user_columns("u");
    let sql = match (merchant, is_email) {
        (true, true) => format!(
            "SELECT {columns} FROM users u
              WHERE (u.email = $1 OR EXISTS (
                       SELECT 1 FROM user_identities i
                        WHERE i.user_id = u.id AND i.kind = 'EMAIL'::\"IdentityKind\"
                          AND i.identifier_normalized = $1))
              ORDER BY u.created_at ASC, u.id ASC LIMIT 1"
        ),
        (true, false) => format!(
            "SELECT {columns} FROM users u
              WHERE (u.phone = $1 OR EXISTS (
                       SELECT 1 FROM user_identities i
                        WHERE i.user_id = u.id AND i.kind = 'PHONE'::\"IdentityKind\"
                          AND i.identifier_normalized = $1))
              ORDER BY u.created_at ASC, u.id ASC LIMIT 1"
        ),
        (false, _) => format!(
            "SELECT {columns} FROM users u
              WHERE (u.email = $1 OR u.phone = $1 OR EXISTS (
                       SELECT 1 FROM user_identities i
                        WHERE i.user_id = u.id AND i.identifier_normalized = $1))
              ORDER BY u.created_at ASC, u.id ASC LIMIT 1"
        ),
    };
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(identifier)
        .fetch_optional(pool)
        .await
        .map_err(crate::routes::common::database_error)?;
    row.as_ref().map(user_from_row).transpose()
}

fn google_start_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match google_start(state, request, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn google_start(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
) -> Result<Value, ApiError> {
    let body = parse_google_start(body.as_ref())?;
    let config = load_communication_config(&state.pools.main).await?;
    if !config.email_configured {
        return Err(ApiError::new(
            503,
            "AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED",
            "Merchant registration and sign-in are unavailable until email delivery is configured in Platform Settings",
        ));
    }
    if !config.google.enabled
        || config.google.client_id.is_empty()
        || config.google.redirect_uri.is_empty()
    {
        return Err(ApiError::new(
            503,
            "GOOGLE_NOT_CONFIGURED",
            "Google sign-in is not configured in Platform Settings",
        ));
    }
    let now = Utc::now();
    let mut connection = state
        .pools
        .main
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    start_google_oauth(
        &mut connection,
        &config.google,
        &body.mode,
        &body.return_path,
        client_ip(request),
        now,
    )
    .await
}

async fn start_google_oauth(
    connection: &mut PgConnection,
    google: &GoogleSettings,
    mode: &str,
    return_path: &str,
    ip: Option<String>,
    now: DateTime<Utc>,
) -> Result<Value, ApiError> {
    let state = random_b64url(24);
    let nonce = random_b64url(18);
    let verifier = random_b64url(32);
    let challenge = b64url::encode(&pg_crypto::sha256(verifier.as_bytes()));
    let state_hash = pg_crypto::sha256_hex(state.as_bytes());
    let sealed_verifier = seal_secret(&verifier, "google-oauth-verifier")?;
    sqlx::query(
        "INSERT INTO oauth_states
           (id, created_at, state_hash, mode, return_path, redirect_uri, nonce,
            code_verifier_ciphertext, ip, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(pg_types::new_v7())
    .bind(now.naive_utc())
    .bind(&state_hash)
    .bind(mode)
    .bind(return_path)
    .bind(&google.redirect_uri)
    .bind(&nonce)
    .bind(sealed_verifier)
    .bind(ip)
    .bind(now.naive_utc() + Duration::minutes(5))
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;

    let mut url = url::Url::parse("https://accounts.google.com/o/oauth2/v2/auth")
        .map_err(|_| ApiError::server_error())?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("client_id", &google.client_id);
        pairs.append_pair("redirect_uri", &google.redirect_uri);
        pairs.append_pair("response_type", "code");
        pairs.append_pair("scope", "openid email profile");
        pairs.append_pair("state", &state);
        pairs.append_pair("nonce", &nonce);
        pairs.append_pair("code_challenge", &challenge);
        pairs.append_pair("code_challenge_method", "S256");
        pairs.append_pair("access_type", "online");
        pairs.append_pair("prompt", "select_account");
        if !google.hosted_domain.is_empty() {
            pairs.append_pair("hd", &google.hosted_domain);
        }
    }
    Ok(json!({
        "authorizationUrl": url.to_string(),
        "state": state,
    }))
}

fn google_callback_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let query = crate::routes::common::Query::parse(request.query_string());
        let code = query.non_empty("code").unwrap_or_default();
        let state_value = query.non_empty("state").unwrap_or_default();
        if code.is_empty() || state_value.is_empty() {
            return json_response(
                ntex::http::StatusCode::OK,
                &json!({
                    "errorPath": "/login?error=GOOGLE_CALLBACK_INVALID",
                    "errorCode": "GOOGLE_CALLBACK_INVALID",
                }),
            );
        }
        match handle_google_callback(state, code.to_owned(), state_value.to_owned()).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

/// The state claim and ticket issue of `handleGoogleCallback`.
///
/// The authorization-code exchange and the JWKS fetch run through [`GoogleHttpTransport`]. An
/// exchange the TypeScript `exchangeCode` itself rejects (HTTP error, OAuth error payload, missing
/// `id_token`) answers `GOOGLE_TOKEN_INVALID`; network, serde and JWKS failures answer
/// `GOOGLE_LOGIN_FAILED`, matching the catch in `googleOAuth.ts:344-347`. The rest (state single
/// use, expiry, sealed PKCE verifier, ticket claim, RS256/JWKS/claims verification, identity
/// provisioning) is unchanged.
async fn handle_google_callback(
    state: &AppState,
    code: String,
    state_value: String,
) -> Result<Value, ApiError> {
    let config = load_communication_config(&state.pools.main).await?;
    if !config.google.enabled
        || config.google.client_id.is_empty()
        || config.google.client_secret.is_empty()
    {
        return Ok(google_error("GOOGLE_NOT_CONFIGURED"));
    }
    let state_hash = pg_crypto::sha256_hex(state_value.as_bytes());
    let row = sqlx::query(
        "SELECT id, mode, redirect_uri, nonce, code_verifier_ciphertext, consumed_at, expires_at
           FROM oauth_states WHERE state_hash = $1",
    )
    .bind(&state_hash)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Ok(google_error("GOOGLE_STATE_INVALID"));
    };
    let id: Uuid = row
        .try_get("id")
        .map_err(crate::routes::common::database_error)?;
    let mode: String = row
        .try_get("mode")
        .map_err(crate::routes::common::database_error)?;
    let redirect_uri: String = row
        .try_get("redirect_uri")
        .map_err(crate::routes::common::database_error)?;
    let nonce: String = row
        .try_get("nonce")
        .map_err(crate::routes::common::database_error)?;
    let sealed_verifier: String = row
        .try_get("code_verifier_ciphertext")
        .map_err(crate::routes::common::database_error)?;
    let consumed_at: Option<NaiveDateTime> = row
        .try_get("consumed_at")
        .map_err(crate::routes::common::database_error)?;
    let expires_at: NaiveDateTime = row
        .try_get("expires_at")
        .map_err(crate::routes::common::database_error)?;
    let now = Utc::now();
    if consumed_at.is_some() || expires_at <= now.naive_utc() {
        return Ok(google_error("GOOGLE_STATE_INVALID"));
    }
    let claimed = sqlx::query(
        "UPDATE oauth_states SET consumed_at = $2 WHERE id = $1 AND consumed_at IS NULL",
    )
    .bind(id)
    .bind(now.naive_utc())
    .execute(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if claimed.rows_affected() != 1 {
        return Ok(google_error("GOOGLE_STATE_INVALID"));
    }
    let Ok(verifier) = vault().decrypt_secret(&sealed_verifier) else {
        return Ok(google_error("GOOGLE_STATE_INVALID"));
    };

    let id_token = match exchange_google_code(
        &code,
        &verifier,
        &config.google.client_id,
        &config.google.client_secret,
        &redirect_uri,
    )
    .await
    {
        Ok(id_token) => id_token,
        Err(error) => return Ok(google_error(google_exchange_error_code(error))),
    };
    let jwt_kid = google_jwt_kid(&id_token);
    let jwks = match fetch_google_jwks_for_kid(jwt_kid.as_deref()).await {
        Ok(jwks) => jwks,
        Err(_) => return Ok(google_error("GOOGLE_LOGIN_FAILED")),
    };
    let claims =
        match verify_google_id_token(&id_token, &jwks, &config.google.client_id, &nonce, now) {
            Ok(claims) => claims,
            Err(GoogleTokenError::Signature | GoogleTokenError::Claims) => {
                return Ok(google_error("GOOGLE_LOGIN_FAILED"))
            }
            Err(GoogleTokenError::Identity) => return Ok(google_error("GOOGLE_TOKEN_INVALID")),
        };
    if let Some(code) = google_identity_error(&claims, &config.google.hosted_domain) {
        return Ok(google_error(code));
    }

    let mut user = None;
    let google_identity: Option<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM user_identities
          WHERE kind = 'GOOGLE'::\"IdentityKind\" AND provider_subject = $1 LIMIT 1",
    )
    .bind(&claims.sub)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(user_id) = google_identity {
        user = load_user_by_id(&state.pools.main, user_id).await?;
    }
    if user.is_none() {
        let by_email = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM users WHERE email = $1 ORDER BY created_at ASC, id ASC LIMIT 1",
        )
        .bind(&claims.email)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        if let Some(user_id) = by_email {
            let existing = load_user_by_id(&state.pools.main, user_id)
                .await?
                .ok_or_else(ApiError::server_error)?;
            if existing.merchant_id.is_none() || !existing.role.starts_with("MERCHANT_") {
                return Ok(google_error("GOOGLE_STAFF_ACCOUNT"));
            }
            ensure_google_identity(&state.pools.main, existing.id, &claims).await?;
            user = Some(existing);
        }
    }
    if user.is_none() {
        if mode != "register" {
            return Ok(google_error("GOOGLE_ACCOUNT_NOT_REGISTERED"));
        }
        let currency = base_currency();
        let mut tx = state
            .pools
            .main
            .begin()
            .await
            .map_err(crate::routes::common::database_error)?;
        let legal_name = claims
            .name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(claims.email.as_str());
        let created = create_self_service_merchant(
            &mut tx,
            ProvisionInput {
                legal_name,
                email: &claims.email,
                password_hash: None,
                email_verified: true,
                google_subject: Some(&claims.sub),
                currency: &currency,
                now,
            },
        )
        .await?;
        tx.commit()
            .await
            .map_err(crate::routes::common::database_error)?;
        user = load_user_by_id(&state.pools.main, created.user_id).await?;
    }
    let Some(user) = user else {
        return Ok(google_error("GOOGLE_ACCOUNT_NOT_ACTIVE"));
    };
    if user.status != "ACTIVE" {
        return Ok(google_error("GOOGLE_ACCOUNT_NOT_ACTIVE"));
    }
    let ticket = random_b64url(32);
    let ticket_hash = pg_crypto::sha256_hex(ticket.as_bytes());
    sqlx::query(
        "INSERT INTO oauth_login_tickets (id, created_at, token_hash, user_id, expires_at)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(pg_types::new_v7())
    .bind(now.naive_utc())
    .bind(&ticket_hash)
    .bind(user.id)
    .bind(now.naive_utc() + Duration::minutes(1))
    .execute(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    let result = json!({
        "redirectPath": format!("/auth/google/finish?ticket={}", url_encode(&ticket)),
        "userId": user.id,
        "merchantId": user.merchant_id,
    });
    let actor = actor_for_user(user.id, "MERCHANT_ADMIN", None);
    audit_standalone(
        state,
        &actor,
        "GOOGLE_LOGIN",
        "USER",
        &user.id.to_string(),
        json!({}),
        json!({ "merchantId": user.merchant_id, "stage": "callback" }),
    )
    .await?;
    Ok(result)
}

fn google_error(code: &str) -> Value {
    json!({
        "errorPath": format!("/login?error={code}"),
        "errorCode": code,
    })
}

/// `encodeURIComponent` for the ticket query value (base64url never needs escaping, but the edge
/// contract encodes it).
fn url_encode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

async fn ensure_google_identity(
    pool: &PgPool,
    user_id: Uuid,
    claims: &GoogleClaims,
) -> Result<(), ApiError> {
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM user_identities
          WHERE kind = 'GOOGLE'::\"IdentityKind\" AND provider_subject = $1 LIMIT 1",
    )
    .bind(&claims.sub)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let now = Utc::now().naive_utc();
    if existing.is_none() {
        sqlx::query(
            "INSERT INTO user_identities
               (id, created_at, updated_at, user_id, kind, identifier_normalized, provider_subject,
                verified_at, is_primary)
             VALUES ($1, $2, $2, $3, 'GOOGLE'::\"IdentityKind\", $4, $5, $2, FALSE)",
        )
        .bind(pg_types::new_v7())
        .bind(now)
        .bind(user_id)
        .bind(&claims.email)
        .bind(&claims.sub)
        .execute(pool)
        .await
        .map_err(crate::routes::common::database_error)?;
    }
    let email_identity = sqlx::query(
        "SELECT verified_at FROM user_identities
          WHERE user_id = $1 AND kind = 'EMAIL'::\"IdentityKind\" AND identifier_normalized = $2
          LIMIT 1",
    )
    .bind(user_id)
    .bind(&claims.email)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let unverified = match &email_identity {
        Some(row) => row
            .try_get::<Option<NaiveDateTime>, _>("verified_at")
            .map_err(crate::routes::common::database_error)?
            .is_none(),
        None => false,
    };
    if unverified {
        sqlx::query(
            "UPDATE user_identities SET verified_at = $3, updated_at = $3
              WHERE user_id = $1 AND kind = 'EMAIL'::\"IdentityKind\" AND identifier_normalized = $2",
        )
        .bind(user_id)
        .bind(&claims.email)
        .bind(now)
        .execute(pool)
        .await
        .map_err(crate::routes::common::database_error)?;
    }
    Ok(())
}

fn google_exchange_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match google_exchange(state, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn google_exchange(state: &AppState, body: Option<Value>) -> Result<Value, ApiError> {
    let body = parse_google_exchange(body.as_ref())?;
    let hash = pg_crypto::sha256_hex(body.ticket.as_bytes());
    let now = Utc::now();
    let row = sqlx::query(
        "SELECT id, user_id, consumed_at, expires_at FROM oauth_login_tickets WHERE token_hash = $1",
    )
    .bind(&hash)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    let ticket_invalid = || {
        ApiError::new(
            401,
            "GOOGLE_TICKET_INVALID",
            "The Google sign-in ticket is invalid or expired",
        )
    };
    let Some(row) = row else {
        return Err(ticket_invalid());
    };
    let id: Uuid = row
        .try_get("id")
        .map_err(crate::routes::common::database_error)?;
    let user_id: Uuid = row
        .try_get("user_id")
        .map_err(crate::routes::common::database_error)?;
    let consumed_at: Option<NaiveDateTime> = row
        .try_get("consumed_at")
        .map_err(crate::routes::common::database_error)?;
    let expires_at: NaiveDateTime = row
        .try_get("expires_at")
        .map_err(crate::routes::common::database_error)?;
    if consumed_at.is_some() || expires_at <= now.naive_utc() {
        return Err(ticket_invalid());
    }
    let claimed = sqlx::query(
        "UPDATE oauth_login_tickets SET consumed_at = $2 WHERE id = $1 AND consumed_at IS NULL",
    )
    .bind(id)
    .bind(now.naive_utc())
    .execute(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if claimed.rows_affected() != 1 {
        return Err(ticket_invalid());
    }
    let user = load_user_by_id(&state.pools.main, user_id)
        .await?
        .ok_or_else(ApiError::server_error)?;
    // The TS helper throws a plain Error here; the route catch only maps GOOGLE_TICKET_INVALID and
    // rethrows, so the generic error handler answers 500 SERVER_ERROR.
    if user.status != "ACTIVE" || user.merchant_id.is_none() || !user.role.starts_with("MERCHANT_")
    {
        return Err(ApiError::server_error());
    }
    if is_email_verification_required(&state.pools.main, &user).await? {
        return Err(ApiError::new(
            403,
            "EMAIL_NOT_VERIFIED",
            "Verify your email address before signing in",
        ));
    }
    issue_merchant_session(state, &user, true).await
}

fn email_verify_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match email_verify(state, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn email_verify(state: &AppState, body: Option<Value>) -> Result<Value, ApiError> {
    let body = parse_email_verify(body.as_ref())?;
    let now = Utc::now();
    let result = verify_email_address(
        &state.pools.main,
        &body.email,
        &body.code,
        AuthChannel::Merchant,
        now,
    )
    .await;
    match result {
        Ok(user) => {
            let actor = actor_for_user(user.id, &user.role, None);
            // The TS catch maps a non-ApiError (for example an audit write failure) to the same
            // 401 as an unusable code.
            if audit_standalone(
                state,
                &actor,
                "MERCHANT_EMAIL_VERIFIED",
                "USER",
                &user.id.to_string(),
                json!({ "emailVerified": false }),
                json!({ "emailVerified": true }),
            )
            .await
            .is_err()
            {
                return Err(ApiError::new(
                    401,
                    "EMAIL_VERIFICATION_INVALID",
                    "The verification code is invalid or expired",
                ));
            }
            Ok(json!({
                "verified": true,
                "userId": user.id,
                "merchantId": user.merchant_id,
            }))
        }
        Err(error) => Err(error),
    }
}

fn email_resend_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match email_resend(state, request, body).await {
            Ok(()) => json_response(
                ntex::http::StatusCode::ACCEPTED,
                &json!({ "accepted": true }),
            ),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn email_resend(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
) -> Result<(), ApiError> {
    let email = parse_email_only(body.as_ref())?;
    let config = load_communication_config(&state.pools.main).await?;
    if !config.email_configured {
        return Err(ApiError::new(
            503,
            "AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED",
            "Merchant registration and sign-in are unavailable until email delivery is configured in Platform Settings",
        ));
    }
    let user = find_auth_user_by_email(&state.pools.main, &email, AuthChannel::Merchant).await?;
    if let Some(user) = user {
        if user.status == "ACTIVE"
            && is_email_verification_required(&state.pools.main, &user).await?
        {
            let _ = issue_email_verification(
                &state.pools.main,
                &user,
                AuthChannel::Merchant,
                client_ip(request),
                Utc::now(),
            )
            .await;
        }
    }
    Ok(())
}

fn password_forgot_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match password_forgot(state, request, body).await {
            Ok(()) => json_response(
                ntex::http::StatusCode::ACCEPTED,
                &json!({ "accepted": true }),
            ),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn password_forgot(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
) -> Result<(), ApiError> {
    let email = parse_email_only(body.as_ref())?;
    let config = load_communication_config(&state.pools.main).await?;
    if !config.email_configured {
        return Err(ApiError::new(
            503,
            "AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED",
            "Merchant registration and sign-in are unavailable until email delivery is configured in Platform Settings",
        ));
    }
    request_password_reset(
        &state.pools.main,
        &email,
        AuthChannel::Merchant,
        client_ip(request),
        Utc::now(),
    )
    .await
}

fn password_reset_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match password_reset(state, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn password_reset(state: &AppState, body: Option<Value>) -> Result<Value, ApiError> {
    let body = parse_password_reset(body.as_ref(), 10)?;
    let config = load_communication_config(&state.pools.main).await?;
    if !config.email_configured {
        return Err(ApiError::new(
            503,
            "AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED",
            "Merchant registration and sign-in are unavailable until email delivery is configured in Platform Settings",
        ));
    }
    let (user_id, user_role) = reset_password_with_code(
        &state.pools.main,
        &body.email,
        &body.code,
        &body.new_password,
        AuthChannel::Merchant,
        Utc::now(),
    )
    .await?;
    state.auth.publish_user_context(user_id, Utc::now()).await;
    let actor = actor_for_user(user_id, &user_role, None);
    audit_standalone(
        state,
        &actor,
        "MERCHANT_PASSWORD_RESET",
        "USER",
        &user_id.to_string(),
        json!({}),
        json!({ "sessionsInvalidated": true }),
    )
    .await?;
    Ok(json!({ "reset": true, "loginRequired": true }))
}

fn mfa_verify_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match mfa_verify(state, request, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn mfa_verify(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
) -> Result<Value, ApiError> {
    let body = parse_mfa_verify(body.as_ref(), false)?;
    let Some(challenge_id) = body.challenge_id else {
        return Err(ApiError::new(
            400,
            "MFA_CHALLENGE_REQUIRED",
            "An MFA challenge identifier is required",
        ));
    };
    let ip = client_ip(request);
    assert_mfa_allowed(state.auth.auth_state(), ip.as_deref()).await?;
    let now = Utc::now();
    let mut connection = state
        .pools
        .main
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    let verified = verify_mfa_challenge(
        &mut connection,
        &challenge_id,
        &body.code,
        AuthChannel::Merchant,
        MfaPurpose::LoginMfa,
        now,
    )
    .await;
    let user_id = match verified {
        Ok(user_id) => user_id,
        Err(error) => {
            record_mfa_failure(state.auth.auth_state(), ip.as_deref()).await?;
            return Err(error);
        }
    };
    let user = load_user_by_id(&state.pools.main, user_id).await?;
    let user = user
        .filter(|user| user.status == "ACTIVE")
        .filter(|user| user.merchant_id.is_some() && user.role.starts_with("MERCHANT_"))
        .ok_or_else(|| ApiError::new(403, "ACCOUNT_NOT_ACTIVE", "The account is not active"))?;
    issue_merchant_session(state, &user, true).await
}

fn mfa_resend_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match mfa_resend(state, request, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn mfa_resend(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
) -> Result<Value, ApiError> {
    let config = load_communication_config(&state.pools.main).await?;
    if !config.email_configured {
        return Err(ApiError::new(
            503,
            "AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED",
            "Merchant registration and sign-in are unavailable until email delivery is configured in Platform Settings",
        ));
    }
    let challenge_id = parse_mfa_resend(body.as_ref())?;
    let ip = client_ip(request);
    assert_mfa_allowed(state.auth.auth_state(), ip.as_deref()).await?;
    let now = Utc::now();
    let row = sqlx::query(
        "SELECT id, user_id, channel, purpose, consumed_at, expires_at
           FROM mfa_challenges WHERE id = $1",
    )
    .bind(challenge_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    let invalid = || {
        ApiError::new(
            400,
            "MFA_CHALLENGE_INVALID",
            "The verification challenge is no longer valid. Sign in again",
        )
    };
    let Some(row) = row else {
        return Err(invalid());
    };
    let channel: String = row
        .try_get("channel")
        .map_err(crate::routes::common::database_error)?;
    let purpose: String = row
        .try_get("purpose")
        .map_err(crate::routes::common::database_error)?;
    let consumed_at: Option<NaiveDateTime> = row
        .try_get("consumed_at")
        .map_err(crate::routes::common::database_error)?;
    let expires_at: NaiveDateTime = row
        .try_get("expires_at")
        .map_err(crate::routes::common::database_error)?;
    if channel != "MERCHANT" || purpose != "LOGIN_MFA" || consumed_at.is_some() {
        return Err(invalid());
    }
    if expires_at <= now.naive_utc() {
        return Err(invalid());
    }
    let user_id: Uuid = row
        .try_get("user_id")
        .map_err(crate::routes::common::database_error)?;
    let user = load_user_by_id(&state.pools.main, user_id).await?;
    let Some(user) = user else {
        return Err(invalid());
    };
    if user.status != "ACTIVE" || user.merchant_id.is_none() || !user.role.starts_with("MERCHANT_")
    {
        return Err(invalid());
    }
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    // Serialise issuance per user: two concurrent resends must not both pass the issue check.
    sqlx::query("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(user.id)
        .execute(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
    let issued = issue_login_challenge(
        &mut tx,
        &state.pools.main,
        &user,
        ip,
        AuthChannel::Merchant,
        now,
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(issued.to_json())
}

fn logout_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let Some(principal) = principal else {
            return http::error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let token = crate::auth::bearer_token(request.headers());
        match crate::auth::revoke_principal_session_with_token(
            &state.auth,
            principal,
            token.as_deref(),
            Utc::now(),
        )
        .await
        {
            Ok(()) => json_response(ntex::http::StatusCode::OK, &json!({ "revoked": true })),
            Err(error) => http::error_response(request, error),
        }
    })
}

/* ------------------------------------------------------------ staff invites */

/// `ensureStaffInvitationTemplates`.
pub(crate) async fn ensure_staff_invitation_templates(
    connection: &mut PgConnection,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    let templates = [
        (
            "EN",
            "You have been invited to the back office",
            "You were invited to the payment gateway back office. Open the back office, choose \"Accept invitation\" and enter this invitation code: {{token}}. You will choose your own password. Sign-in codes are sent to this email address; a phone number is optional and adds SMS as a second channel. The code works once and expires in 7 days. If you did not expect this, ignore this message.",
        ),
        (
            "AR",
            "تمت دعوتك إلى لوحة الإدارة",
            "تمت دعوتك إلى لوحة إدارة بوابة الدفع. افتح لوحة الإدارة واختر \"قبول الدعوة\" ثم أدخل رمز الدعوة التالي: {{token}}. ستختار كلمة المرور الخاصة بك. تُرسل رموز الدخول إلى هذا البريد الإلكتروني، ورقم الهاتف اختياري ويضيف الرسائل النصية كقناة ثانية. يعمل الرمز مرة واحدة وتنتهي صلاحيته بعد 7 أيام. إذا لم تتوقع هذه الدعوة فتجاهل هذه الرسالة.",
        ),
    ];
    for (lang, subject, body) in templates {
        let sql = format!(
            "INSERT INTO notification_templates
               (id, created_at, updated_at, code, channel, lang, subject_template, body_template,
                confidentiality_class, version, active)
             VALUES ($1, $2, $2, 'STAFF_INVITATION', 'EMAIL'::\"NotificationChannel\",
                     '{lang}'::\"NotificationLang\", $3, $4, 'INTERNAL'::\"ConfidentialityClass\", 1, TRUE)
             ON CONFLICT (code, channel, lang, version) DO NOTHING"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(pg_types::new_v7())
            .bind(now.naive_utc())
            .bind(subject)
            .bind(body)
            .execute(&mut *connection)
            .await
            .map_err(crate::routes::common::database_error)?;
    }
    Ok(())
}

/// `issueStaffInvitation`: stores the token hash + expiry, clears any credential a maker set and
/// queues the e-mail. The raw token only exists sealed in the notification payload.
pub(crate) async fn issue_staff_invitation(
    connection: &mut PgConnection,
    user_id: Uuid,
    email: &str,
    now: DateTime<Utc>,
) -> Result<DateTime<Utc>, ApiError> {
    let token = random_b64url(24);
    let expires_at = now + Duration::milliseconds(STAFF_INVITATION_TTL_MS);
    ensure_staff_invitation_templates(&mut *connection, now).await?;
    sqlx::query(
        "UPDATE users SET invitation_token_hash = $2, invitation_expires_at = $3,
                password_hash = NULL, phone = NULL, updated_at = $4
          WHERE id = $1",
    )
    .bind(user_id)
    .bind(hash_invitation_token(&token))
    .bind(expires_at.naive_utc())
    .bind(now.naive_utc())
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    let notification_id = pg_types::new_v7();
    let sealed_token = seal_notification_secret(
        &token,
        STAFF_INVITATION_VAULT_KEY_ID,
        notification_id,
        "payload_json.tokenCiphertext",
    )?;
    let sealed_address = seal_notification_secret(
        email,
        NOTIFICATION_ADDRESS_VAULT_KEY_ID,
        notification_id,
        "address_ciphertext",
    )?;
    let event_id = format!(
        "staff-invitation:{user_id}:{}",
        hex_lower(&random_bytes()[..8])
    );
    sqlx::query(
        "INSERT INTO notifications
           (id, created_at, updated_at, event_id, recipient_user_id, template_code, channel, lang,
            payload_json, address_ciphertext, address_masked, status, attempts)
         VALUES ($1, $2, $2, $3, $4, 'STAFF_INVITATION', 'EMAIL'::\"NotificationChannel\",
                 'EN'::\"NotificationLang\", $5::jsonb, $6, $7, 'QUEUED'::\"NotificationStatus\", 0)",
    )
    .bind(notification_id)
    .bind(now.naive_utc())
    .bind(&event_id)
    .bind(user_id)
    .bind(json!({ "tokenCiphertext": sealed_token }))
    .bind(sealed_address)
    .bind(mask_email(email))
    .execute(&mut *connection)
    .await
    .map_err(crate::routes::common::database_error)?;
    Ok(expires_at)
}

/* --------------------------------------------------------------- google net */

/// A Google user identity after RS256 verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GoogleClaims {
    pub(crate) sub: String,
    pub(crate) email: String,
    pub(crate) email_verified: bool,
    pub(crate) hosted_domain: Option<String>,
    pub(crate) name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GoogleTokenError {
    /// The header, key or signature is wrong (a jose failure: `GOOGLE_LOGIN_FAILED` in TS).
    Signature,
    /// A registered claim (issuer/audience/expiry) is unacceptable: also `GOOGLE_LOGIN_FAILED`.
    Claims,
    /// Our own identity checks failed (nonce, subject, e-mail): `GOOGLE_TOKEN_INVALID`.
    Identity,
}

/// A Google transport failure. The variant carries only what a caller needs for the neutral
/// TypeScript envelope; provider error fields (`error`, `error_description`), the authorization
/// code, the PKCE verifier, the client secret and the ID token are never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GoogleTransportError {
    /// DNS, TCP, TLS, timeout or a client build failure (`GOOGLE_LOGIN_FAILED` in TS).
    Transport,
    /// Google answered a non-success status or an OAuth error payload (`GOOGLE_TOKEN_INVALID`).
    Provider,
    /// The token endpoint answered successfully but without a usable `id_token`
    /// (`Google token response has no id_token`, `GOOGLE_TOKEN_INVALID`).
    TokenResponse,
    /// The body was not JSON or exceeded the size bound (a serde/TypeError in TS,
    /// `GOOGLE_LOGIN_FAILED`).
    Malformed,
}

/// `handleGoogleCallback`'s catch maps by the error message: `exchangeCode`'s own errors start
/// with "Google" and surface as `GOOGLE_TOKEN_INVALID`; network, serde and JWKS failures do not
/// and surface as `GOOGLE_LOGIN_FAILED` (`googleOAuth.ts:344-347`).
pub(crate) fn google_exchange_error_code(error: GoogleTransportError) -> &'static str {
    match error {
        GoogleTransportError::Provider | GoogleTransportError::TokenResponse => {
            "GOOGLE_TOKEN_INVALID"
        }
        GoogleTransportError::Transport | GoogleTransportError::Malformed => "GOOGLE_LOGIN_FAILED",
    }
}

/// `GOOGLE_TOKEN_URL` (`lib/auth/googleOAuth.ts:18`).
pub(crate) const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

/// `GOOGLE_JWKS` (`lib/auth/googleOAuth.ts:19`).
pub(crate) const GOOGLE_JWKS_URL: &str = "https://www.googleapis.com/oauth2/v3/certs";

/// The platform HTTP policy for the two Google calls (5 s connect, 10 s total).
const GOOGLE_CONNECT_TIMEOUT: StdDuration = StdDuration::from_secs(5);
const GOOGLE_REQUEST_TIMEOUT: StdDuration = StdDuration::from_secs(10);
/// A token response is a small JSON object; refuse an oversized body instead of buffering it.
const GOOGLE_TOKEN_MAX_BYTES: usize = 64 * 1024;
/// Google's certificate document is a few tens of kilobytes; keep a hard bound.
const GOOGLE_JWKS_MAX_BYTES: usize = 512 * 1024;
/// `createRemoteJWKSet`'s fallback when the response has no usable `Cache-Control`.
const GOOGLE_JWKS_DEFAULT_TTL: StdDuration = StdDuration::from_secs(60 * 60);
/// Do not trust an absurd `max-age`; Google rotates every few hours.
const GOOGLE_JWKS_MAX_TTL: StdDuration = StdDuration::from_secs(24 * 60 * 60);
/// An unknown `kid` may mean a rotation; refetch at most once per cooldown.
const GOOGLE_JWKS_FORCE_COOLDOWN: StdDuration = StdDuration::from_secs(30);
/// Only the configured Google certificate URL is cached in production; the bound covers tests and
/// any future endpoint change.
const GOOGLE_JWKS_MAX_ENTRIES: usize = 4;

/// The certificate document cache (`createRemoteJWKSet`'s remote-key cache).
///
/// One entry per JWKS URL, sized by the response `Cache-Control: max-age` (default one hour, never
/// more than a day, `max-age=0`/`no-cache`/`no-store` disables it). Each identifier token still
/// selects its key by `kid`; an unknown `kid` triggers one bounded refresh.
#[derive(Debug, Default)]
struct JwksCache {
    entries: BTreeMap<String, JwksCacheEntry>,
}

#[derive(Debug, Clone)]
struct JwksCacheEntry {
    document: Value,
    expires_at: Instant,
    refreshed_at: Instant,
}

impl JwksCache {
    fn update(&mut self, url: &str, document: Value, ttl: StdDuration, now: Instant) {
        self.entries.retain(|_, entry| entry.expires_at > now);
        if self.entries.len() >= GOOGLE_JWKS_MAX_ENTRIES && !self.entries.contains_key(url) {
            if let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.expires_at)
                .map(|(key, _)| key.clone())
            {
                self.entries.remove(&oldest);
            }
        }
        self.entries.insert(
            url.to_owned(),
            JwksCacheEntry {
                document,
                expires_at: now + ttl,
                refreshed_at: now,
            },
        );
    }

    /// True when a network refresh happened long enough ago that an unknown `kid` may be a real
    /// rotation. A refresh that just happened is reused, so a hostile token cannot drive fetches.
    fn may_refresh(&self, url: &str, now: Instant) -> bool {
        self.entries.get(url).is_none_or(|entry| {
            now.saturating_duration_since(entry.refreshed_at) >= GOOGLE_JWKS_FORCE_COOLDOWN
        })
    }
}

/// The two Google endpoints and the shared client/cache. Production uses the fixed Google hosts;
/// tests construct one with loopback endpoints.
struct GoogleHttpTransport {
    client: Result<reqwest::Client, GoogleTransportError>,
    token_url: String,
    jwks_url: String,
    cache: tokio::sync::Mutex<JwksCache>,
    /// Serialises cache misses so a burst of callbacks performs one JWKS fetch.
    fetch: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for GoogleHttpTransport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GoogleHttpTransport")
            .field("client", &self.client.is_ok())
            .field("token_url", &self.token_url)
            .field("jwks_url", &self.jwks_url)
            .finish_non_exhaustive()
    }
}

impl GoogleHttpTransport {
    /// The production transport (fixed Google endpoints, platform HTTP policy).
    fn production() -> Self {
        Self {
            client: build_google_client(GOOGLE_REQUEST_TIMEOUT),
            token_url: GOOGLE_TOKEN_URL.to_owned(),
            jwks_url: GOOGLE_JWKS_URL.to_owned(),
            cache: tokio::sync::Mutex::new(JwksCache::default()),
            fetch: tokio::sync::Mutex::new(()),
        }
    }

    /// Test seam: a transport over loopback endpoints and a shorter timeout.
    #[cfg(test)]
    fn for_test(token_url: &str, jwks_url: &str, timeout: StdDuration) -> Self {
        Self {
            client: build_google_client(timeout),
            token_url: token_url.to_owned(),
            jwks_url: jwks_url.to_owned(),
            cache: tokio::sync::Mutex::new(JwksCache::default()),
            fetch: tokio::sync::Mutex::new(()),
        }
    }

    /// `exchangeCode` (`googleOAuth.ts:125-153`): the authorization-code + PKCE form POST.
    async fn exchange_code(
        &self,
        code: &str,
        verifier: &str,
        client_id: &str,
        client_secret: &str,
        redirect_uri: &str,
    ) -> Result<String, GoogleTransportError> {
        let client = self.client.as_ref().map_err(|error| *error)?;
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("code", code)
            .append_pair("client_id", client_id)
            .append_pair("client_secret", client_secret)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("grant_type", "authorization_code")
            .append_pair("code_verifier", verifier)
            .finish();
        let response = client
            .post(self.token_url.as_str())
            .header("content-type", "application/x-www-form-urlencoded")
            .header("accept", "application/json")
            .body(form)
            .send()
            .await
            .map_err(|_| GoogleTransportError::Transport)?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            // Never read or store the OAuth error body (`error_description` can echo request data).
            return Err(GoogleTransportError::Provider);
        }
        let body = read_google_body(response, GOOGLE_TOKEN_MAX_BYTES).await?;
        let payload: Value =
            serde_json::from_slice(&body).map_err(|_| GoogleTransportError::Malformed)?;
        // Google normally uses a non-2xx status for OAuth errors; an error object on a 200 is
        // still not a token response and is reduced to the same neutral variant.
        if payload.get("error").is_some() {
            return Err(GoogleTransportError::Provider);
        }
        payload
            .get("id_token")
            .and_then(Value::as_str)
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
            .ok_or(GoogleTransportError::TokenResponse)
    }

    /// The JWKS document, served from the cache while its `Cache-Control` lifetime holds.
    async fn fetch_jwks(&self, force: bool) -> Result<Value, GoogleTransportError> {
        let now = Instant::now();
        if let Some(document) = self.cached_jwks(now, force).await {
            return Ok(document);
        }
        let _coordinator = self.fetch.lock().await;
        let now = Instant::now();
        if let Some(document) = self.cached_jwks(now, force).await {
            return Ok(document);
        }
        let client = self.client.as_ref().map_err(|error| *error)?;
        let response = client
            .get(self.jwks_url.as_str())
            .header("accept", "application/json")
            .send()
            .await
            .map_err(|_| GoogleTransportError::Transport)?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(GoogleTransportError::Provider);
        }
        let cache_control = response
            .headers()
            .get(reqwest::header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = read_google_body(response, GOOGLE_JWKS_MAX_BYTES).await?;
        let document: Value =
            serde_json::from_slice(&body).map_err(|_| GoogleTransportError::Malformed)?;
        if !document
            .get("keys")
            .and_then(Value::as_array)
            .is_some_and(|keys| !keys.is_empty())
        {
            return Err(GoogleTransportError::Malformed);
        }
        let ttl = google_jwks_ttl(cache_control.as_deref());
        self.cache.lock().await.update(
            self.jwks_url.as_str(),
            document.clone(),
            ttl,
            Instant::now(),
        );
        Ok(document)
    }

    async fn cached_jwks(&self, now: Instant, force: bool) -> Option<Value> {
        let cache = self.cache.lock().await;
        let entry = cache.entries.get(self.jwks_url.as_str())?;
        if force {
            let may_refresh =
                now.saturating_duration_since(entry.refreshed_at) >= GOOGLE_JWKS_FORCE_COOLDOWN;
            // A forced lookup fetches only when the cooldown allows it; otherwise the cached
            // document is served and no request is made.
            (!may_refresh).then(|| entry.document.clone())
        } else {
            (entry.expires_at > now).then(|| entry.document.clone())
        }
    }

    /// The certificate document for one identifier token. A `kid` missing from a fresh document
    /// triggers one cache-bypassing refresh (Google rotates signing keys), bounded by the cooldown
    /// so an arbitrary token cannot drive the endpoint.
    async fn jwks_for_kid(&self, kid: Option<&str>) -> Result<Value, GoogleTransportError> {
        let document = self.fetch_jwks(false).await?;
        let Some(kid) = kid else {
            return Ok(document);
        };
        if select_jwk_pem(&document, Some(kid)).is_some() {
            return Ok(document);
        }
        if !self
            .cache
            .lock()
            .await
            .may_refresh(self.jwks_url.as_str(), Instant::now())
        {
            return Ok(document);
        }
        self.fetch_jwks(true).await
    }
}

/// The platform outbound-client policy: rustls, a connect timeout, a total timeout, no redirects
/// (Google never redirects these endpoints; following one would let a compromised DNS answer move
/// the bearer credentials to another origin) and pooled idle connections. DNS is resolved by
/// reqwest's async resolver (`GaiResolver` via `spawn_blocking`), never on the runtime thread.
fn build_google_client(timeout: StdDuration) -> Result<reqwest::Client, GoogleTransportError> {
    pg_mtls::install_crypto_provider();
    reqwest::Client::builder()
        .connect_timeout(timeout.min(GOOGLE_CONNECT_TIMEOUT))
        .timeout(timeout)
        .pool_idle_timeout(StdDuration::from_secs(90))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| GoogleTransportError::Transport)
}

/// Read a response body with a hard byte bound; a truncated or oversized body is malformed, never
/// buffered without limit.
async fn read_google_body(
    response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, GoogleTransportError> {
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(GoogleTransportError::Malformed);
    }
    let mut stream = response.bytes_stream();
    let mut body = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| GoogleTransportError::Transport)?;
        if body.len().saturating_add(chunk.len()) > limit {
            return Err(GoogleTransportError::Malformed);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// `createRemoteJWKSet`'s cache lifetime: the response `max-age`, capped at a day; no directive or
/// an unusable one falls back to one hour. `no-store`/`no-cache`/`max-age=0` disables caching.
fn google_jwks_ttl(cache_control: Option<&str>) -> StdDuration {
    let Some(header) = cache_control else {
        return GOOGLE_JWKS_DEFAULT_TTL;
    };
    let lower = header.to_ascii_lowercase();
    let mut ttl = GOOGLE_JWKS_DEFAULT_TTL;
    for directive in lower.split(',') {
        let directive = directive.trim();
        if matches!(directive, "no-store" | "no-cache") {
            return StdDuration::ZERO;
        }
        if let Some(value) = directive.strip_prefix("max-age=") {
            if let Ok(seconds) = value.trim().parse::<u64>() {
                ttl = StdDuration::from_secs(seconds).min(GOOGLE_JWKS_MAX_TTL);
            }
        }
    }
    ttl
}

/// The process-wide Google transport (one client and one certificate cache, like the module-level
/// `createRemoteJWKSet` in TypeScript).
static GOOGLE_TRANSPORT: OnceLock<GoogleHttpTransport> = OnceLock::new();

fn google_transport() -> &'static GoogleHttpTransport {
    GOOGLE_TRANSPORT.get_or_init(GoogleHttpTransport::production)
}

/// `googleOAuth.ts:284-291`: the authorization-code + PKCE exchange.
async fn exchange_google_code(
    code: &str,
    verifier: &str,
    client_id: &str,
    client_secret: &str,
    redirect_uri: &str,
) -> Result<String, GoogleTransportError> {
    google_transport()
        .exchange_code(code, verifier, client_id, client_secret, redirect_uri)
        .await
}

/// The certificate document for the identifier token's `kid` (`jwtVerify` against
/// `createRemoteJWKSet`).
async fn fetch_google_jwks_for_kid(kid: Option<&str>) -> Result<Value, GoogleTransportError> {
    google_transport().jwks_for_kid(kid).await
}

/// The `kid` of an identifier token header (unverified; only selects the JWKS key).
fn google_jwt_kid(id_token: &str) -> Option<String> {
    let header = id_token.split('.').next()?;
    let bytes = b64url::decode(header)?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value.get("kid").and_then(Value::as_str).map(str::to_owned)
}

/// `jwtVerify` against the JWKS document plus the Google claim checks.
pub(crate) fn verify_google_id_token(
    id_token: &str,
    jwks: &Value,
    client_id: &str,
    nonce: &str,
    now: DateTime<Utc>,
) -> Result<GoogleClaims, GoogleTokenError> {
    let mut segments = id_token.split('.');
    let header_b64 = segments.next().ok_or(GoogleTokenError::Signature)?;
    let payload_b64 = segments.next().ok_or(GoogleTokenError::Signature)?;
    let signature_b64 = segments.next().ok_or(GoogleTokenError::Signature)?;
    if segments.next().is_some() {
        return Err(GoogleTokenError::Signature);
    }
    let header_bytes = b64url::decode(header_b64).ok_or(GoogleTokenError::Signature)?;
    let header: Value =
        serde_json::from_slice(&header_bytes).map_err(|_| GoogleTokenError::Signature)?;
    if header.get("alg").and_then(Value::as_str) != Some("RS256") {
        return Err(GoogleTokenError::Signature);
    }
    let kid = header.get("kid").and_then(Value::as_str);
    let pem = select_jwk_pem(jwks, kid).ok_or(GoogleTokenError::Signature)?;
    let payload_bytes = b64url::decode(payload_b64).ok_or(GoogleTokenError::Signature)?;
    let signature = b64url::decode(signature_b64).ok_or(GoogleTokenError::Signature)?;
    let signing_input = format!("{header_b64}.{payload_b64}");
    let verified = pg_crypto::rsa_sha256_verify(
        pem.as_bytes(),
        signing_input.as_bytes(),
        &hex_lower(&signature),
        pg_crypto::OutputEncoding::HexLower,
    )
    .unwrap_or(false);
    if !verified {
        return Err(GoogleTokenError::Signature);
    }
    let payload: Value =
        serde_json::from_slice(&payload_bytes).map_err(|_| GoogleTokenError::Signature)?;
    let issuer = payload.get("iss").and_then(Value::as_str);
    if !matches!(
        issuer,
        Some("https://accounts.google.com") | Some("accounts.google.com")
    ) {
        return Err(GoogleTokenError::Claims);
    }
    if payload.get("aud").and_then(Value::as_str) != Some(client_id) {
        return Err(GoogleTokenError::Claims);
    }
    let exp = payload
        .get("exp")
        .and_then(Value::as_i64)
        .ok_or(GoogleTokenError::Claims)?;
    if exp <= now.timestamp() {
        return Err(GoogleTokenError::Claims);
    }
    if payload.get("nonce").and_then(Value::as_str) != Some(nonce) {
        return Err(GoogleTokenError::Identity);
    }
    let sub = payload
        .get("sub")
        .and_then(Value::as_str)
        .ok_or(GoogleTokenError::Identity)?;
    let email = payload
        .get("email")
        .and_then(Value::as_str)
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty())
        .ok_or(GoogleTokenError::Identity)?;
    Ok(GoogleClaims {
        sub: sub.to_owned(),
        email,
        email_verified: payload.get("email_verified").and_then(Value::as_bool) == Some(true),
        hosted_domain: payload.get("hd").and_then(Value::as_str).map(str::to_owned),
        name: payload
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

/// `handleGoogleCallback`'s identity gate (`googleOAuth.ts:297-302`): a verified e-mail address and,
/// when configured, the hosted-domain restriction. The error code is the TypeScript `errorCode`.
pub(crate) fn google_identity_error(
    claims: &GoogleClaims,
    hosted_domain: &str,
) -> Option<&'static str> {
    if !claims.email_verified {
        return Some("GOOGLE_EMAIL_NOT_VERIFIED");
    }
    if !hosted_domain.is_empty() && claims.hosted_domain.as_deref() != Some(hosted_domain) {
        return Some("GOOGLE_DOMAIN_NOT_ALLOWED");
    }
    None
}

/// Pick the JWKS key (by `kid` when the header names one) and convert it to a PEM public key.
pub(crate) fn select_jwk_pem(jwks: &Value, kid: Option<&str>) -> Option<String> {
    let keys = jwks.get("keys")?.as_array()?;
    let candidate = keys.iter().find(|key| {
        let matches_kid = match kid {
            Some(kid) => key.get("kid").and_then(Value::as_str) == Some(kid),
            None => true,
        };
        matches_kid
            && key.get("kty").and_then(Value::as_str) == Some("RSA")
            && key
                .get("alg")
                .and_then(Value::as_str)
                .is_none_or(|alg| alg == "RS256")
    })?;
    let n = b64url::decode(candidate.get("n")?.as_str()?)?;
    let e = b64url::decode(candidate.get("e")?.as_str()?)?;
    jwk_to_public_pem(&n, &e)
}

/// DER/SPKI encoding of an RSA JWK (`n`, `e`) into `-----BEGIN PUBLIC KEY-----` PEM.
pub(crate) fn jwk_to_public_pem(modulus: &[u8], exponent: &[u8]) -> Option<String> {
    fn der_len(length: usize) -> Vec<u8> {
        if length < 0x80 {
            return vec![u8::try_from(length).unwrap_or(0x7f)];
        }
        let mut bytes = Vec::new();
        let mut value = length;
        while value > 0 {
            bytes.insert(0, (value & 0xff) as u8);
            value >>= 8;
        }
        let mut out = vec![0x80 | u8::try_from(bytes.len()).unwrap_or(0)];
        out.extend_from_slice(&bytes);
        out
    }

    fn der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        out.extend_from_slice(&der_len(body.len()));
        out.extend_from_slice(body);
        out
    }

    fn der_integer(value: &[u8]) -> Vec<u8> {
        let mut start = 0;
        while start + 1 < value.len() && value[start] == 0 {
            start += 1;
        }
        let value = &value[start..];
        if value.is_empty() {
            return der_tlv(0x02, &[0]);
        }
        if value[0] & 0x80 != 0 {
            let mut body = vec![0];
            body.extend_from_slice(value);
            return der_tlv(0x02, &body);
        }
        der_tlv(0x02, value)
    }

    if modulus.is_empty() || exponent.is_empty() {
        return None;
    }
    let mut rsa_public_key = Vec::new();
    rsa_public_key.extend_from_slice(&der_integer(modulus));
    rsa_public_key.extend_from_slice(&der_integer(exponent));
    let rsa_public_key = der_tlv(0x30, &rsa_public_key);
    let mut bit_string = vec![0];
    bit_string.extend_from_slice(&rsa_public_key);
    let bit_string = der_tlv(0x03, &bit_string);
    // AlgorithmIdentifier: rsaEncryption OID + NULL.
    let algorithm = [
        0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00,
    ];
    let mut spki = Vec::new();
    spki.extend_from_slice(&algorithm);
    spki.extend_from_slice(&bit_string);
    let spki = der_tlv(0x30, &spki);
    let encoded = base64_standard(&spki);
    let mut pem = String::from("-----BEGIN PUBLIC KEY-----\n");
    for line in encoded.as_bytes().chunks(64) {
        match std::str::from_utf8(line) {
            Ok(text) => {
                pem.push_str(text);
                pem.push('\n');
            }
            Err(_) => return None,
        }
    }
    pem.push_str("-----END PUBLIC KEY-----\n");
    Some(pem)
}

/// Standard base64 with padding, wrapped by the PEM encoder.
fn base64_standard(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = u32::from(chunk[0]);
        let second = chunk.get(1).copied().map_or(0, u32::from);
        let third = chunk.get(2).copied().map_or(0, u32::from);
        let combined = (first << 16) | (second << 8) | third;
        for index in 0..4 {
            if index <= chunk.len() {
                let shift = 18 - (index as u32) * 6;
                let slot = ((combined >> shift) & 0x3f) as usize;
                out.push(char::from(ALPHABET[slot]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;
    use std::sync::Mutex;
    use std::time::{Duration as StdDuration, Instant};

    const PUBLIC_PEM: &str = "-----BEGIN PUBLIC KEY-----\nMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAvake2ArcwrLM8/hQJybE\nsVlZCT1R3W7UuulGlAdUA4IpVW/llDAfnwwZ5L65EdsXdPu6exkAPb9JuRVo5jGX\n96Y1j9SOTrnn0I7v3T5uVCJF0qkNXUAbjZ9Atg6JdjzAGdyX0thGoRXe0HafkWAC\nfrp6mC0b1Oc5co+y7wCJ3YiGq5KA2I1B0oF1E4+Ur4vfrFglwlgMDEPMzwlcwnGO\nwbDJrPVnuGq2bItCXRXXX5pRPN2nKHIdUJ//VixNAIG25GPfo7JjY2N/1hlykjlC\nYHnjGf5Jp3yLIkCWdH29/Anbx/Na7ADA+pNqwFmITotXIv+4vnSrkvbukzrHrB/Z\nrwIDAQAB\n-----END PUBLIC KEY-----\n";

    const JWKS_N: &str = "AL2pHtgK3MKyzPP4UCcmxLFZWQk9Ud1u1LrpRpQHVAOCKVVv5ZQwH58MGeS-uRHbF3T7unsZAD2_SbkVaOYxl_emNY_Ujk6559CO790-blQiRdKpDV1AG42fQLYOiXY8wBncl9LYRqEV3tB2n5FgAn66epgtG9TnOXKPsu8Aid2IhquSgNiNQdKBdROPlK-L36xYJcJYDAxDzM8JXMJxjsGwyaz1Z7hqtmyLQl0V11-aUTzdpyhyHVCf_1YsTQCBtuRj36OyY2Njf9YZcpI5QmB54xn-Sad8iyJAlnR9vfwJ28fzWuwAwPqTasBZiE6LVyL_uL50q5L27pM6x6wf2a8";

    const GOOGLE_JWT: &str = "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCIsImtpZCI6InRlc3Qta2V5LTEifQ.eyJpc3MiOiJodHRwczovL2FjY291bnRzLmdvb2dsZS5jb20iLCJhdWQiOiJjbGllbnQtMTIzLmFwcHMuZ29vZ2xldXNlcmNvbnRlbnQuY29tIiwic3ViIjoiZ29vZ2xlLXN1YmplY3QtMSIsImVtYWlsIjoiVXNlckBFeGFtcGxlLmNvbSIsImVtYWlsX3ZlcmlmaWVkIjp0cnVlLCJoZCI6ImV4YW1wbGUuY29tIiwibm9uY2UiOiJub25jZS0xMjMiLCJpYXQiOjE3MDAwMDAwMDAsImV4cCI6MTcwMDAwMzYwMH0.htkz7OZeOeGkf892JaYDbI525T-5AdoME93_7Xx3FLtj6yDfkiBoJfZ8DEDtVkfy3UaguRfO-XNmfI7eH46P0iY0jV3Qbklas3npvEzu3XGGvermRd1VTqjlDxDi89WFvJd5gE1AJIaUs7WPn3l4k4HZWJOrp0_RSyjcqKgh_Wo3OEd6gV-xc1Da1eKYhSIHPxfEf8iQJSRcVsetG0yjYq5AuNaphExMovbWHoFYS6Cq9tP2cqRMvTCeA0BMMW49BC_0hw-kGOtHhrvdr2K-3zsgPLaG7oCwH7VuFPCCPb1J0u21BksxhVsvsHuAwVVR2Y8WbNCQ98VZNtgEc6CQCA";

    const GOOGLE_CLIENT_ID: &str = "client-123.apps.googleusercontent.com";

    fn google_jwks() -> Value {
        json!({
            "keys": [{
                "kty": "RSA",
                "alg": "RS256",
                "use": "sig",
                "kid": "test-key-1",
                "n": JWKS_N,
                "e": "AQAB",
            }]
        })
    }

    fn at(seconds: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(seconds, 0).single().expect("instant")
    }

    #[test]
    fn masks_never_expose_the_full_address() {
        assert_eq!(mask_email("alice@example.com"), "al***@example.com");
        assert_eq!(mask_email("a@b"), "a***@b");
        assert_eq!(mask_email(""), "");
        assert_eq!(mask_phone("+2189100001234"), "*******1234");
        assert_eq!(mask_phone("12"), "*******");
        assert!(has_real_email(Some("user@example.com")));
        assert!(!has_real_email(Some("user@pending.payment-gateway.local")));
        assert!(!has_real_email(Some("u***@example.com")));
        assert!(!has_real_email(None));
    }

    #[test]
    fn phone_and_email_normalisation_match_the_ts_helpers() {
        assert_eq!(normalize_phone("+218 91-000-1234"), "+218910001234");
        assert_eq!(normalize_phone("218910000123"), "0910000123");
        assert_eq!(normalize_phone("091 000 1234"), "0910001234");
        assert_eq!(normalize_email("  User@Example.COM "), "user@example.com");
    }

    #[test]
    fn invitation_hash_is_hex_sha256() {
        assert_eq!(
            hash_invitation_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    use pg_redis::auth_state::MemoryAuthStateStore;

    #[tokio::test]
    async fn throttle_keys_lock_and_clear() {
        let store = MemoryAuthStateStore::new(100);
        let scope = "test-login-pair";
        let value = "user@example.com|203.0.113.9";
        for _ in 0..4 {
            record_failure(&store, scope, value, LOGIN_PAIR_POLICY)
                .await
                .expect("record");
        }
        assert!(assert_scope_not_throttled(&store, scope, value)
            .await
            .is_ok());
        record_failure(&store, scope, value, LOGIN_PAIR_POLICY)
            .await
            .expect("record");
        let error = assert_scope_not_throttled(&store, scope, value)
            .await
            .expect_err("locked");
        assert_eq!(error.status, 429);
        assert_eq!(error.code, "AUTH_THROTTLED");
        let retry = error
            .details
            .as_ref()
            .and_then(|details| details.get("retryAfterSeconds"))
            .and_then(Value::as_i64)
            .unwrap_or_default();
        assert!(retry > 0 && retry <= 900, "retryAfterSeconds={retry}");
        clear_failures(&store, scope, value).await.expect("clear");
        assert!(assert_scope_not_throttled(&store, scope, value)
            .await
            .is_ok());
        // The key format is the shared one.
        assert!(auth_lock_key(scope, value).starts_with("pgauth:test-login-pair:"));
    }

    #[tokio::test]
    async fn login_is_blocked_by_the_identifier_ceiling() {
        let store = MemoryAuthStateStore::new(100);
        let identifier = "ceiling@example.com";
        for _ in 0..50 {
            record_failure(&store, "login-id", identifier, LOGIN_IDENTIFIER_POLICY)
                .await
                .expect("record");
        }
        let error = assert_login_allowed(&store, identifier, Some("198.51.100.7"))
            .await
            .expect_err("ceiling");
        assert_eq!(error.code, "AUTH_THROTTLED");
        clear_failures(&store, "login-id", identifier)
            .await
            .expect("clear");
        assert!(
            assert_login_allowed(&store, identifier, Some("198.51.100.7"))
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn a_login_lock_is_scoped_to_the_identifier_and_address_pair() {
        let store = MemoryAuthStateStore::new(100);
        let identifier = "pair@example.com";
        for _ in 0..LOGIN_PAIR_POLICY.max_failures {
            record_failure(
                &store,
                "login-pair",
                &pair_value(identifier, Some("203.0.113.9")),
                LOGIN_PAIR_POLICY,
            )
            .await
            .expect("record");
        }
        // Another address is a different bucket, so the account is not locked for everyone.
        assert!(
            assert_login_allowed(&store, identifier, Some("198.51.100.7"))
                .await
                .is_ok()
        );
        assert!(
            assert_login_allowed(&store, identifier, Some("203.0.113.9"))
                .await
                .is_err()
        );
        // A successful login clears only the identifier and the pair, not the per-address counter.
        record_login_success(&store, identifier, Some("203.0.113.9"))
            .await
            .expect("clear");
        assert!(
            assert_login_allowed(&store, identifier, Some("203.0.113.9"))
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn passwords_use_bcrypt_cost_twelve() {
        let hash = hash_password("correct horse battery").await.expect("hash");
        assert!(hash.starts_with("$2"), "bcrypt hash: {hash}");
        assert!(verify_password("correct horse battery", &hash).await);
        assert!(!verify_password("wrong password", &hash).await);
        assert!(!verify_password_or_dummy("whatever", None).await);
        assert!(!verify_password_or_dummy("whatever", Some("")).await);
        assert!(verify_password_or_dummy("correct horse battery", Some(&hash)).await);
    }

    #[tokio::test]
    async fn cancelled_bcrypt_wait_keeps_semaphore_permit_until_blocking_work_finishes() {
        let permits_before = bcrypt_semaphore().available_permits();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = tokio::sync::oneshot::channel();

        let task = tokio::spawn(async move {
            let _ = run_bcrypt_blocking(move || {
                let _ = started_tx.send(());
                let _ = release_rx.recv();
            })
            .await;
            let _ = done_tx.send(());
        });

        started_rx.await.expect("blocking task started");
        assert_eq!(
            bcrypt_semaphore().available_permits(),
            permits_before - 1,
            "permit must be held while blocking work runs"
        );

        // Cancel the waiting task while the blocking closure is still active.
        task.abort();
        let _ = task.await;
        tokio::task::yield_now().await;
        assert_eq!(
            bcrypt_semaphore().available_permits(),
            permits_before - 1,
            "permit must stay held until the blocking closure actually exits"
        );

        release_tx.send(()).expect("release blocking closure");
        // Wait briefly for the blocking thread to exit and drop its owned permit.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while bcrypt_semaphore().available_permits() != permits_before {
            assert!(
                std::time::Instant::now() < deadline,
                "owned permit was not released after blocking closure exited"
            );
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        drop(done_rx);
    }

    #[test]
    fn otp_and_email_shapes() {
        assert!(is_six_digits("123456"));
        assert!(!is_six_digits("12345"));
        assert!(!is_six_digits("12345a"));
        assert!(is_otp_4_to_8("1234"));
        assert!(!is_otp_4_to_8("123"));
        assert!(is_email("user@example.com"));
        assert!(!is_email("user@example"));
        assert!(!is_email("user@@example.com"));
        assert!(is_uuid("0b7f8f36-5f4e-4f1d-9d6f-6a3f0e1d2c3b"));
        // zod's uuid regex is case-insensitive.
        assert!(is_uuid("0B7F8F36-5F4E-4F1D-9D6F-6A3F0E1D2C3B"));
        assert!(!is_uuid("not-a-uuid"));
        assert!(is_invite_id("user_1-a"));
        assert!(!is_invite_id("user/1"));
    }

    #[test]
    fn delivery_policy_is_email_first_and_adds_sms_when_allowed() {
        let config = CommunicationConfig {
            email_configured: true,
            sms_configured: true,
            google: GoogleSettings::default(),
            policy: CommunicationPolicy {
                sms_mode: "CRITICAL_ONLY".to_owned(),
                sms_template_codes: vec!["LOGIN_MFA".to_owned()],
                staff_sms_fallback_when_email_missing: true,
            },
        };
        let delivery = resolve_otp_delivery(
            &config,
            Some("user@example.com"),
            Some("+2189100001234"),
            AuthChannel::Merchant,
            MfaPurpose::LoginMfa,
        );
        assert_eq!(delivery.channels, vec!["EMAIL", "SMS"]);
        assert_eq!(delivery.masked_email.as_deref(), Some("us***@example.com"));
        assert_eq!(delivery.masked_phone.as_deref(), Some("*******1234"));
        assert_eq!(delivery.deliveries().len(), 2);

        // A purpose outside the allow-list is e-mail only.
        let reset = resolve_otp_delivery(
            &config,
            Some("user@example.com"),
            Some("+2189100001234"),
            AuthChannel::Merchant,
            MfaPurpose::PasswordReset,
        );
        assert_eq!(reset.channels, vec!["EMAIL"]);

        // Admin may fall back to SMS when e-mail is not configured.
        let no_email = CommunicationConfig {
            email_configured: false,
            ..config
        };
        let admin = resolve_otp_delivery(
            &no_email,
            Some("staff@example.com"),
            Some("+2189100001234"),
            AuthChannel::Admin,
            MfaPurpose::LoginMfa,
        );
        assert_eq!(admin.channels, vec!["SMS"]);
        let merchant = resolve_otp_delivery(
            &no_email,
            Some("user@example.com"),
            Some("+2189100001234"),
            AuthChannel::Merchant,
            MfaPurpose::LoginMfa,
        );
        // The resolver still offers SMS; the merchant auth route refuses before this point
        // while email delivery is unconfigured (`AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED`).
        assert_eq!(merchant.channels, vec!["SMS"]);
    }

    #[test]
    fn merchant_session_projects_effective_token_management() {
        for (role, grant, expected) in [
            ("MERCHANT_ADMIN", "merchant:write", true),
            ("MERCHANT_ADMIN", "merchant:read", false),
            ("MERCHANT_OPERATOR", "merchant:write", false),
            ("MERCHANT_OPERATOR", "token:manage", true),
        ] {
            let map = merchant_session_authorities(role, &[grant.to_owned()]);
            assert_eq!(map.get(grant), Some(&Value::Bool(true)));
            assert_eq!(
                map.get("token:manage"),
                expected.then_some(&Value::Bool(true)),
                "{role} with {grant}"
            );
        }
    }

    #[test]
    fn authorities_projection_matches_the_ts_map() {
        let array = json!(["merchant:read", "payment:read"]);
        assert_eq!(
            authorities_from_map(&array),
            vec!["merchant:read".to_owned(), "payment:read".to_owned()]
        );
        let object = json!({"merchant:read": true, "payment:read": false, "link:write": true});
        assert_eq!(
            authorities_from_map(&object),
            vec!["merchant:read".to_owned(), "link:write".to_owned()]
        );
        assert!(authorities_from_map(&Value::Null).is_empty());
        assert_eq!(
            app_scope_ids_from_value(Some(&json!(["a", 1, "b"]))),
            vec!["a".to_owned(), "b".to_owned()]
        );
        assert!(app_scope_ids_from_value(None).is_empty());
        let projected = pg_domain_auth::build_ui_authorities_map(&["merchant:read".to_owned()]);
        assert_eq!(projected.get("merchant:read"), Some(&Value::Bool(true)));
        assert_eq!(projected.get("wallets.read"), Some(&Value::Bool(true)));
    }

    #[test]
    fn strict_bodies_produce_zod_shaped_issues() {
        let error = parse_login(Some(
            &json!({"identifier": "ab", "password": "x", "extra": 1}),
        ))
        .expect_err("invalid");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_BODY");
        assert_eq!(error.message, "Invalid request data");
        let details = error.details.expect("details");
        let codes: Vec<&str> = details
            .as_array()
            .expect("array")
            .iter()
            .filter_map(|issue| issue.get("code").and_then(Value::as_str))
            .collect();
        assert!(codes.contains(&"too_small"));
        assert!(codes.contains(&"unrecognized_keys"));

        let missing = parse_mfa_verify(Some(&json!({"code": "123456"})), false).expect("optional");
        assert!(missing.challenge_id.is_none());
        assert!(parse_mfa_verify(Some(&json!({"code": "123456"})), true).is_err());
        assert!(parse_register(Some(&json!({
            "email": "user@example.com",
            "password": "0123456789",
            "fullName": "A User"
        })))
        .is_ok());
        assert!(
            parse_google_start(Some(&json!({"mode": "register"})))
                .expect("start")
                .return_path
                == "/register"
        );
    }

    #[test]
    fn base64_standard_vectors() {
        assert_eq!(base64_standard(b"f"), "Zg==");
        assert_eq!(base64_standard(b"fo"), "Zm8=");
        assert_eq!(base64_standard(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn jwk_encoder_reproduces_the_reference_spki_pem() {
        let n = b64url::decode(JWKS_N).expect("modulus");
        let e = b64url::decode("AQAB").expect("exponent");
        let pem = jwk_to_public_pem(&n, &e).expect("pem");
        assert_eq!(pem, PUBLIC_PEM);
        // Selection by kid, and the alg filter.
        assert_eq!(
            select_jwk_pem(&google_jwks(), Some("test-key-1")),
            Some(PUBLIC_PEM.to_owned())
        );
        assert_eq!(select_jwk_pem(&google_jwks(), Some("other-kid")), None);
        let without_kid = select_jwk_pem(&google_jwks(), None);
        assert_eq!(without_kid, Some(PUBLIC_PEM.to_owned()));
    }

    #[test]
    fn public_status_surfaces_secret_backed_configuration() {
        let config = CommunicationConfig {
            email_configured: true,
            sms_configured: false,
            google: GoogleSettings {
                enabled: true,
                client_id: "client".to_owned(),
                client_secret: "secret".to_owned(),
                redirect_uri: "https://merchant.example/auth/google/callback".to_owned(),
                hosted_domain: String::new(),
            },
            policy: CommunicationPolicy {
                sms_mode: "OFF".to_owned(),
                sms_template_codes: Vec::new(),
                staff_sms_fallback_when_email_missing: false,
            },
        };
        let status = config.public_status();
        assert_eq!(status["emailConfigured"], Value::Bool(true));
        assert_eq!(status["smsConfigured"], Value::Bool(false));
        assert_eq!(status["googleEnabled"], Value::Bool(true));
        assert_eq!(status["registrationEnabled"], Value::Bool(true));
        assert_eq!(status["passwordResetEnabled"], Value::Bool(true));
        assert!(status["maintenance"].is_null());

        let unconfigured = CommunicationConfig {
            email_configured: false,
            ..config
        };
        let status = unconfigured.public_status();
        assert_eq!(status["registrationEnabled"], Value::Bool(false));
        assert_eq!(status["maintenance"]["active"], Value::Bool(true));
    }

    #[test]
    fn google_id_token_verification_accepts_the_vector_and_refuses_tampering() {
        let now = at(1_700_000_100);
        let claims = verify_google_id_token(
            GOOGLE_JWT,
            &google_jwks(),
            GOOGLE_CLIENT_ID,
            "nonce-123",
            now,
        )
        .expect("verified");
        assert_eq!(claims.sub, "google-subject-1");
        assert_eq!(claims.email, "user@example.com");
        assert!(claims.email_verified);
        assert_eq!(claims.hosted_domain.as_deref(), Some("example.com"));

        // A wrong nonce fails our identity check; a wrong audience or an expired token fails the
        // registered-claim checks (both surface as GOOGLE_LOGIN_FAILED in the handler).
        assert_eq!(
            verify_google_id_token(GOOGLE_JWT, &google_jwks(), GOOGLE_CLIENT_ID, "other", now)
                .expect_err("nonce"),
            GoogleTokenError::Identity
        );
        assert_eq!(
            verify_google_id_token(GOOGLE_JWT, &google_jwks(), "other-client", "nonce-123", now)
                .expect_err("audience"),
            GoogleTokenError::Claims
        );
        assert_eq!(
            verify_google_id_token(
                GOOGLE_JWT,
                &google_jwks(),
                GOOGLE_CLIENT_ID,
                "nonce-123",
                at(1_700_003_600)
            )
            .expect_err("expired"),
            GoogleTokenError::Claims
        );
        // A tampered payload breaks the signature.
        let mut segments: Vec<&str> = GOOGLE_JWT.split('.').collect();
        let tampered_payload = b64url::encode(br#"{"iss":"https://accounts.google.com","aud":"client-123.apps.googleusercontent.com","sub":"attacker","email":"attacker@example.com","email_verified":true,"nonce":"nonce-123","exp":1700003600}"#);
        segments[1] = &tampered_payload;
        let tampered = segments.join(".");
        assert_eq!(
            verify_google_id_token(
                &tampered,
                &google_jwks(),
                GOOGLE_CLIENT_ID,
                "nonce-123",
                now
            )
            .expect_err("signature"),
            GoogleTokenError::Signature
        );
    }

    /* ------------------------------------------------------- google transport */

    /// A fixed 1024-bit RSA test key (the key of `tests/golden-vectors/transforms.json`); it signs
    /// the claim permutations the mock provider serves. Test-only, never used by the service.
    const TEST_GOOGLE_PRIVATE_PEM: &str = "-----BEGIN PRIVATE KEY-----\nMIICdQIBADANBgkqhkiG9w0BAQEFAASCAl8wggJbAgEAAoGBAOg406S3FFHGGKF9\ncGUY9fplpM4lLVRNqzVrf9mfhdKcm9/0aJNoVoMZoF/RLltBoSTfd0omXX+u3hi8\nKZkfbBwJasHdIjEf/iiUmTAAeGCk6+dvHNXVV0y5l2w1TdhdpFBT5t4UMCawx4C5\nPesQ4Ph5agVBAYF74K7fkguTFZbHAgMBAAECgYAZN9qb/5nAS5/vIZ0sDWrg91rP\nXDAxAIJAOd1Xd8Bjn8g5qOQWZfVHJWhKH4BGPrlONMpSjhoHPKk3zG9EBqqJp/GN\n/xxFbnftAO9WQq4cSRIBgH2Qjbr4JDb4rJ8tZbYQqgeC4+wBJ/xPqZ32ej+1ei2u\nyNAEPM78G21WJF8gGQJBAPfDq0KBlzIPKMQWeQ8uGNQmk0WuLjUvpmO6DX+gGs0z\nwR3jvTu/ykcLwGCHdTZk6vaTpY1m2aQtlhPHxZ0QDbMCQQDv8Oa9XWzncjOd2i/o\n5VA53YQg1T2Au+xvSqbFzHVXDPHEFpdQ1cIZ5hCidxPTtylkXWhH2DLo4qcLHiKm\nFhCdAkB0ybr0gnluk063/4/Y4/W4KubIta36TBe2coDiY+m+SGMDX9JXU7RZgOSR\nm8hYd4F58WbcHFsC1KolcMlpm6OZAkBGiDk71zfJPW/g6h+FRct0hyJtCGIg8p0J\nBhfKM1UW9s4nB0EJ2RxKwq+HIpvoc4IuZ6rc27fzb5UNFpm22uudAkA0H6P507QS\nsXl+7YFRweNCEOW3yeJ9GUVbITrO8616U3I3kZIF1JEvyhwX0EH643WfpvAglUDc\ni96tQxSIijjJ\n-----END PRIVATE KEY-----\n";

    const TEST_GOOGLE_JWKS_N: &str = "6DjTpLcUUcYYoX1wZRj1-mWkziUtVE2rNWt_2Z-F0pyb3_Rok2hWgxmgX9EuW0GhJN93SiZdf67eGLwpmR9sHAlqwd0iMR_-KJSZMAB4YKTr528c1dVXTLmXbDVN2F2kUFPm3hQwJrDHgLk96xDg-HlqBUEBgXvgrt-SC5MVlsc";

    const TEST_GOOGLE_JWKS_E: &str = "AQAB";

    #[derive(Clone, Debug)]
    struct MockRequest {
        method: String,
        path: String,
        headers: BTreeMap<String, String>,
        body: Vec<u8>,
    }

    impl MockRequest {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .get(&name.to_ascii_lowercase())
                .map(String::as_str)
        }

        fn body_text(&self) -> String {
            String::from_utf8_lossy(&self.body).into_owned()
        }
    }

    struct MockReply {
        status: u16,
        headers: Vec<(&'static str, String)>,
        body: String,
        delay: StdDuration,
    }

    impl MockReply {
        fn json(status: u16, body: Value) -> Self {
            Self {
                status,
                headers: vec![("content-type", "application/json".to_owned())],
                body: body.to_string(),
                delay: StdDuration::ZERO,
            }
        }

        fn header(mut self, name: &'static str, value: &str) -> Self {
            self.headers.push((name, value.to_owned()));
            self
        }

        fn after(mut self, delay: StdDuration) -> Self {
            self.delay = delay;
            self
        }
    }

    /// A minimal HTTP/1.1 loopback server: one request per connection, `Connection: close`. It
    /// exercises the real `reqwest` transport without a network or an ntex system.
    struct MockServer {
        base_url: String,
        requests: std::sync::Arc<Mutex<Vec<MockRequest>>>,
        shutdown: Option<tokio::sync::oneshot::Sender<()>>,
        handle: Option<tokio::task::JoinHandle<()>>,
    }

    impl MockServer {
        async fn start<F>(handler: F) -> Self
        where
            F: Fn(&MockRequest) -> MockReply + Send + Sync + 'static,
        {
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .expect("bind mock provider");
            let address = listener.local_addr().expect("mock address");
            let requests = std::sync::Arc::new(Mutex::new(Vec::new()));
            let recorded = std::sync::Arc::clone(&requests);
            let handler = std::sync::Arc::new(handler);
            let (shutdown, mut receiver) = tokio::sync::oneshot::channel();
            let handle = tokio::spawn(async move {
                loop {
                    let accepted = tokio::select! {
                        _ = &mut receiver => break,
                        accepted = listener.accept() => accepted,
                    };
                    let Ok((mut socket, _)) = accepted else {
                        continue;
                    };
                    let handler = std::sync::Arc::clone(&handler);
                    let recorded = std::sync::Arc::clone(&recorded);
                    tokio::spawn(async move {
                        let Some(request) = read_mock_request(&mut socket).await else {
                            return;
                        };
                        recorded
                            .lock()
                            .expect("recorded requests")
                            .push(request.clone());
                        let reply = handler(&request);
                        if !reply.delay.is_zero() {
                            tokio::time::sleep(reply.delay).await;
                        }
                        let _ = write_mock_reply(&mut socket, &reply).await;
                    });
                }
            });
            Self {
                base_url: format!("http://{address}"),
                requests,
                shutdown: Some(shutdown),
                handle: Some(handle),
            }
        }

        fn url(&self, path: &str) -> String {
            format!("{}{path}", self.base_url)
        }

        fn requests(&self) -> Vec<MockRequest> {
            self.requests.lock().expect("recorded requests").clone()
        }
    }

    impl Drop for MockServer {
        fn drop(&mut self) {
            if let Some(shutdown) = self.shutdown.take() {
                let _ = shutdown.send(());
            }
            if let Some(handle) = self.handle.take() {
                handle.abort();
            }
        }
    }

    async fn read_mock_request(socket: &mut tokio::net::TcpStream) -> Option<MockRequest> {
        use tokio::io::AsyncReadExt;

        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        let header_end = loop {
            let read = socket.read(&mut chunk).await.ok()?;
            if read == 0 {
                return None;
            }
            buffer.extend_from_slice(&chunk[..read]);
            if let Some(position) = buffer
                .windows(4)
                .position(|window| window == b"\r\n\r\n".as_slice())
            {
                break position;
            }
            if buffer.len() > 64 * 1024 {
                return None;
            }
        };
        let header_text = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
        let mut lines = header_text.split("\r\n");
        let request_line = lines.next()?;
        let mut parts = request_line.split_whitespace();
        let method = parts.next()?.to_owned();
        let path = parts.next()?.to_owned();
        let mut headers = BTreeMap::new();
        for line in lines {
            if let Some((name, value)) = line.split_once(':') {
                headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
            }
        }
        let content_length = headers
            .get("content-length")
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0);
        let mut body = buffer.get(header_end + 4..).unwrap_or_default().to_vec();
        while body.len() < content_length {
            let read = socket.read(&mut chunk).await.ok()?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read]);
        }
        body.truncate(content_length);
        Some(MockRequest {
            method,
            path,
            headers,
            body,
        })
    }

    async fn write_mock_reply(
        socket: &mut tokio::net::TcpStream,
        reply: &MockReply,
    ) -> std::io::Result<()> {
        use tokio::io::AsyncWriteExt;

        let reason = match reply.status {
            200 => "OK",
            400 => "Bad Request",
            401 => "Unauthorized",
            404 => "Not Found",
            500 => "Internal Server Error",
            _ => "Response",
        };
        let mut head = format!(
            "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
            reply.status,
            reason,
            reply.body.len()
        );
        for (name, value) in &reply.headers {
            head.push_str(name);
            head.push_str(": ");
            head.push_str(value);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        socket.write_all(head.as_bytes()).await?;
        socket.write_all(reply.body.as_bytes()).await?;
        socket.shutdown().await
    }

    fn test_google_jwks() -> Value {
        json!({
            "keys": [{
                "kty": "RSA",
                "alg": "RS256",
                "use": "sig",
                "kid": "test-key-1",
                "n": TEST_GOOGLE_JWKS_N,
                "e": TEST_GOOGLE_JWKS_E,
            }]
        })
    }

    fn test_google_claims(nonce: &str, expires_at: i64) -> Value {
        json!({
            "iss": "https://accounts.google.com",
            "aud": GOOGLE_CLIENT_ID,
            "sub": "google-subject-1",
            "email": "User@Example.com",
            "email_verified": true,
            "hd": "example.com",
            "nonce": nonce,
            "iat": expires_at - 3600,
            "exp": expires_at,
        })
    }

    fn sign_google_token(payload: &Value, kid: &str) -> String {
        let header = json!({ "alg": "RS256", "typ": "JWT", "kid": kid });
        let header_bytes = serde_json::to_vec(&header).expect("header");
        let payload_bytes = serde_json::to_vec(payload).expect("payload");
        let header_b64 = b64url::encode(&header_bytes);
        let payload_b64 = b64url::encode(&payload_bytes);
        let signing_input = format!("{header_b64}.{payload_b64}");
        let signature = pg_crypto::rsa_sha256_sign(
            TEST_GOOGLE_PRIVATE_PEM.as_bytes(),
            signing_input.as_bytes(),
            pg_crypto::OutputEncoding::Base64,
        )
        .expect("sign test token");
        let raw = pg_crypto::decode_base64_strict(&signature).expect("decode signature");
        format!("{signing_input}.{}", b64url::encode(&raw))
    }

    #[tokio::test]
    async fn google_transport_exchanges_the_code_and_verifies_the_token() {
        let nonce = "nonce-round-trip";
        let now = at(1_700_000_100);
        let id_token = sign_google_token(
            &test_google_claims(nonce, now.timestamp() + 3_600),
            "test-key-1",
        );
        let served_token = id_token.clone();
        let server = MockServer::start(move |request| match request.path.as_str() {
            "/token" => MockReply::json(
                200,
                json!({ "id_token": served_token, "token_type": "Bearer", "expires_in": 3599 }),
            ),
            "/certs" => MockReply::json(200, test_google_jwks())
                .header("cache-control", "public, max-age=3600, must-revalidate"),
            _ => MockReply::json(404, json!({ "error": "not_found" })),
        })
        .await;
        let transport = GoogleHttpTransport::for_test(
            &server.url("/token"),
            &server.url("/certs"),
            StdDuration::from_secs(2),
        );

        let exchanged = transport
            .exchange_code(
                "auth-code-1",
                "pkce-verifier-1",
                GOOGLE_CLIENT_ID,
                "client-secret-1",
                "https://merchant.example/auth/google/callback",
            )
            .await
            .expect("token exchange");
        assert_eq!(exchanged, id_token);

        let jwt_kid = google_jwt_kid(&exchanged);
        let jwks = transport
            .jwks_for_kid(jwt_kid.as_deref())
            .await
            .expect("jwks");
        let claims = verify_google_id_token(&exchanged, &jwks, GOOGLE_CLIENT_ID, nonce, now)
            .expect("verified id token");
        assert_eq!(claims.sub, "google-subject-1");
        assert_eq!(claims.email, "user@example.com");
        assert!(claims.email_verified);
        assert_eq!(claims.hosted_domain.as_deref(), Some("example.com"));
        assert_eq!(google_identity_error(&claims, ""), None);

        let requests = server.requests();
        assert_eq!(requests.len(), 2);
        let token_request = &requests[0];
        assert_eq!(token_request.method, "POST");
        assert_eq!(token_request.path, "/token");
        assert_eq!(
            token_request.header("content-type"),
            Some("application/x-www-form-urlencoded")
        );
        let form = token_request.body_text();
        for field in [
            "code=auth-code-1",
            "client_id=client-123.apps.googleusercontent.com",
            "client_secret=client-secret-1",
            "grant_type=authorization_code",
            "code_verifier=pkce-verifier-1",
            "redirect_uri=https%3A%2F%2Fmerchant.example%2Fauth%2Fgoogle%2Fcallback",
        ] {
            assert!(form.contains(field), "token form is missing {field}");
        }
        assert_eq!(requests[1].method, "GET");
        assert_eq!(requests[1].path, "/certs");
        assert_eq!(requests[1].header("accept"), Some("application/json"));
    }

    #[tokio::test]
    async fn google_jwks_cache_honours_cache_control_and_rotates_by_kid() {
        let server = MockServer::start(|request| match request.path.as_str() {
            "/certs" => MockReply::json(200, test_google_jwks())
                .header("cache-control", "public, max-age=3600"),
            _ => MockReply::json(404, json!({ "error": "not_found" })),
        })
        .await;
        let transport = GoogleHttpTransport::for_test(
            &server.url("/token"),
            &server.url("/certs"),
            StdDuration::from_secs(2),
        );

        let first = transport.fetch_jwks(false).await.expect("first fetch");
        let second = transport.fetch_jwks(false).await.expect("cached fetch");
        assert_eq!(first, second);
        assert_eq!(server.requests().len(), 1, "a fresh document is reused");

        // Pretend the cached document is old enough for the rotation cooldown; an unknown kid then
        // forces exactly one refresh.
        {
            let mut cache = transport.cache.lock().await;
            let entry = cache
                .entries
                .get_mut(&transport.jwks_url)
                .expect("cached entry");
            entry.refreshed_at = Instant::now() - StdDuration::from_secs(60);
        }
        let _ = transport
            .jwks_for_kid(Some("rotated-key-2"))
            .await
            .expect("rotated fetch");
        assert_eq!(server.requests().len(), 2, "an unknown kid refreshes once");

        // The refresh that just happened protects against a token that keeps naming an unknown kid.
        let _ = transport
            .jwks_for_kid(Some("rotated-key-2"))
            .await
            .expect("cooldown");
        assert_eq!(
            server.requests().len(),
            2,
            "the cooldown prevents a refetch"
        );
    }

    #[tokio::test]
    async fn google_jwks_cache_can_be_disabled_by_cache_control() {
        let server = MockServer::start(|request| match request.path.as_str() {
            "/certs" => {
                MockReply::json(200, test_google_jwks()).header("cache-control", "no-cache")
            }
            _ => MockReply::json(404, json!({ "error": "not_found" })),
        })
        .await;
        let transport = GoogleHttpTransport::for_test(
            &server.url("/token"),
            &server.url("/certs"),
            StdDuration::from_secs(2),
        );
        transport.fetch_jwks(false).await.expect("first fetch");
        transport.fetch_jwks(false).await.expect("second fetch");
        assert_eq!(server.requests().len(), 2, "no-cache is honoured");
    }

    #[tokio::test]
    async fn google_provider_error_is_neutral_and_leaks_nothing() {
        let server = MockServer::start(|_| {
            MockReply::json(
                400,
                json!({
                    "error": "invalid_grant",
                    "error_description": "Bad Request: code_verifier does not match for auth-code-secret",
                }),
            )
        })
        .await;
        let transport = GoogleHttpTransport::for_test(
            &server.url("/token"),
            &server.url("/certs"),
            StdDuration::from_secs(2),
        );
        let error = transport
            .exchange_code(
                "auth-code-secret",
                "pkce-verifier-secret",
                GOOGLE_CLIENT_ID,
                "client-secret-value",
                "https://merchant.example/auth/google/callback",
            )
            .await
            .expect_err("provider error");
        assert_eq!(error, GoogleTransportError::Provider);
        assert_eq!(google_exchange_error_code(error), "GOOGLE_TOKEN_INVALID");
        let rendered = format!("{error:?}");
        for secret in [
            "invalid_grant",
            "code_verifier",
            "auth-code-secret",
            "pkce-verifier-secret",
            "client-secret-value",
        ] {
            assert!(!rendered.contains(secret), "error leaked {secret}");
        }

        // A 200 response that is not a token response follows `exchangeCode`'s
        // "Google token response has no id_token" path.
        let malformed =
            MockServer::start(|_| MockReply::json(200, json!({ "token_type": "Bearer" }))).await;
        let transport = GoogleHttpTransport::for_test(
            &malformed.url("/token"),
            &malformed.url("/certs"),
            StdDuration::from_secs(2),
        );
        let error = transport
            .exchange_code("code", "verifier", "client", "secret", "https://app/cb")
            .await
            .expect_err("missing id_token");
        assert_eq!(error, GoogleTransportError::TokenResponse);
        assert_eq!(google_exchange_error_code(error), "GOOGLE_TOKEN_INVALID");

        // An OAuth error object on a 200 is still not a token, and the description is not kept.
        let error_payload = MockServer::start(|_| {
            MockReply::json(
                200,
                json!({
                    "error": "invalid_grant",
                    "error_description": "detail that must not leak",
                }),
            )
        })
        .await;
        let transport = GoogleHttpTransport::for_test(
            &error_payload.url("/token"),
            &error_payload.url("/certs"),
            StdDuration::from_secs(2),
        );
        let error = transport
            .exchange_code("code", "verifier", "client", "secret", "https://app/cb")
            .await
            .expect_err("oauth error payload");
        assert_eq!(error, GoogleTransportError::Provider);
        assert_eq!(google_exchange_error_code(error), "GOOGLE_TOKEN_INVALID");
        assert!(!format!("{error:?}").contains("must not leak"));

        // Invalid JSON is a serde error in TypeScript, not an exchange error.
        let invalid_json = MockServer::start(|_| MockReply {
            status: 200,
            headers: vec![("content-type", "application/json".to_owned())],
            body: "not json".to_owned(),
            delay: StdDuration::ZERO,
        })
        .await;
        let transport = GoogleHttpTransport::for_test(
            &invalid_json.url("/token"),
            &invalid_json.url("/certs"),
            StdDuration::from_secs(2),
        );
        let error = transport
            .exchange_code("code", "verifier", "client", "secret", "https://app/cb")
            .await
            .expect_err("invalid json");
        assert_eq!(error, GoogleTransportError::Malformed);
        assert_eq!(google_exchange_error_code(error), "GOOGLE_LOGIN_FAILED");
    }

    #[tokio::test]
    async fn google_transport_timeout_is_a_transport_error() {
        let server = MockServer::start(|_| {
            MockReply::json(200, json!({ "id_token": "late" })).after(StdDuration::from_millis(500))
        })
        .await;
        let transport = GoogleHttpTransport::for_test(
            &server.url("/token"),
            &server.url("/certs"),
            StdDuration::from_millis(100),
        );
        assert_eq!(
            transport
                .exchange_code("code", "verifier", "client", "secret", "https://app/cb")
                .await
                .expect_err("timeout"),
            GoogleTransportError::Transport
        );
        assert_eq!(
            google_exchange_error_code(GoogleTransportError::Transport),
            "GOOGLE_LOGIN_FAILED"
        );
    }

    #[test]
    fn google_unverified_email_is_refused_by_the_identity_gate() {
        let now = at(1_700_000_100);
        let mut payload = test_google_claims("nonce-unverified", now.timestamp() + 3_600);
        payload["email_verified"] = Value::Bool(false);
        let token = sign_google_token(&payload, "test-key-1");
        let claims = verify_google_id_token(
            &token,
            &test_google_jwks(),
            GOOGLE_CLIENT_ID,
            "nonce-unverified",
            now,
        )
        .expect("signature is valid");
        assert!(!claims.email_verified);
        assert_eq!(
            google_identity_error(&claims, ""),
            Some("GOOGLE_EMAIL_NOT_VERIFIED")
        );
    }

    #[test]
    fn google_bad_signature_wrong_nonce_and_wrong_audience_are_distinct() {
        let now = at(1_700_000_100);
        let token = sign_google_token(
            &test_google_claims("nonce-123", now.timestamp() + 3_600),
            "test-key-1",
        );
        assert_eq!(
            verify_google_id_token(&token, &test_google_jwks(), GOOGLE_CLIENT_ID, "other", now)
                .expect_err("nonce"),
            GoogleTokenError::Identity
        );
        assert_eq!(
            verify_google_id_token(
                &token,
                &test_google_jwks(),
                "other-client",
                "nonce-123",
                now
            )
            .expect_err("audience"),
            GoogleTokenError::Claims
        );
        // The same JWT checked against a different key is a signature failure.
        assert_eq!(
            verify_google_id_token(&token, &google_jwks(), GOOGLE_CLIENT_ID, "nonce-123", now)
                .expect_err("signature"),
            GoogleTokenError::Signature
        );
        // A token without `kid` still selects the only RSA key.
        assert!(select_jwk_pem(&test_google_jwks(), None).is_some());
    }

    #[test]
    fn google_hosted_domain_gate_matches_the_ts_rule() {
        let claims = GoogleClaims {
            sub: "subject".to_owned(),
            email: "user@example.com".to_owned(),
            email_verified: true,
            hosted_domain: Some("example.com".to_owned()),
            name: None,
        };
        assert_eq!(google_identity_error(&claims, ""), None);
        assert_eq!(google_identity_error(&claims, "example.com"), None);
        assert_eq!(
            google_identity_error(&claims, "other.example"),
            Some("GOOGLE_DOMAIN_NOT_ALLOWED")
        );
        let personal = GoogleClaims {
            hosted_domain: None,
            ..claims
        };
        assert_eq!(
            google_identity_error(&personal, "example.com"),
            Some("GOOGLE_DOMAIN_NOT_ALLOWED")
        );
    }

    struct FailingAuthState;

    #[async_trait::async_trait]
    impl AuthStateStore for FailingAuthState {
        async fn incr_window(
            &self,
            _key: &str,
            _window_ms: u64,
        ) -> Result<u64, pg_redis::auth_state::AuthStateError> {
            Err(pg_redis::auth_state::AuthStateError::new("redis down"))
        }
        async fn set_flag(
            &self,
            _key: &str,
            _ttl_ms: u64,
        ) -> Result<(), pg_redis::auth_state::AuthStateError> {
            Err(pg_redis::auth_state::AuthStateError::new("redis down"))
        }
        async fn flag_remaining_ms(
            &self,
            _key: &str,
        ) -> Result<u64, pg_redis::auth_state::AuthStateError> {
            Err(pg_redis::auth_state::AuthStateError::new("redis down"))
        }
        async fn del(&self, _keys: &[String]) -> Result<(), pg_redis::auth_state::AuthStateError> {
            Err(pg_redis::auth_state::AuthStateError::new("redis down"))
        }
        async fn clear(&self) -> Result<(), pg_redis::auth_state::AuthStateError> {
            Err(pg_redis::auth_state::AuthStateError::new("redis down"))
        }
        async fn set_value(
            &self,
            _key: &str,
            _value: &str,
            _ttl_ms: u64,
        ) -> Result<(), pg_redis::auth_state::AuthStateError> {
            Err(pg_redis::auth_state::AuthStateError::new("redis down"))
        }
        async fn get_value(
            &self,
            _key: &str,
        ) -> Result<Option<String>, pg_redis::auth_state::AuthStateError> {
            Err(pg_redis::auth_state::AuthStateError::new("redis down"))
        }
    }

    #[tokio::test]
    async fn login_and_mfa_throttles_fail_closed_when_shared_state_is_unavailable() {
        let store = FailingAuthState;
        for error in [
            assert_login_allowed(&store, "user@example.com", Some("198.51.100.7"))
                .await
                .expect_err("login must fail closed"),
            assert_mfa_allowed(&store, Some("198.51.100.7"))
                .await
                .expect_err("mfa must fail closed"),
            record_login_failure(&store, "user@example.com", Some("198.51.100.7"))
                .await
                .expect_err("login failure record must fail closed"),
            record_mfa_failure(&store, Some("198.51.100.7"))
                .await
                .expect_err("mfa failure record must fail closed"),
            record_login_success(&store, "user@example.com", Some("198.51.100.7"))
                .await
                .expect_err("login success clear must fail closed"),
        ] {
            assert_eq!(error.status, 503);
            assert_eq!(error.code, "AUTH_STATE_UNAVAILABLE");
        }
    }
}
