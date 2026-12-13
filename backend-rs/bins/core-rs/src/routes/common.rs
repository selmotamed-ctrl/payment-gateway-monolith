//! Small shared helpers for the domain route modules (P4+).
//!
//! These are deliberately thin: query parsing, JSON responses, pagination, principal ids and
//! money formatting. SQL stays in each route module so a reviewer can compare it with the TS file.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use ntex::http::StatusCode;
use ntex::web::{HttpRequest, HttpResponse};
use pg_db::replica::{
    PgLsn, ReadConsistency, ReplicaRouter, DEFAULT_LSN_WAIT_MS, DEFAULT_MAX_ACCEPTABLE_LAG_MS,
    MAX_LSN_WAIT_MS,
};
use pg_domain_auth::Principal;
use rust_decimal::Decimal;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::http::{parse_json_body, read_payload};
use crate::state::AppState;
use pg_http::ApiError;
use sqlx::{PgPool, Row};

/// Parsed query-string values (first value wins, like Express `req.query` for scalar reads).
#[derive(Debug, Clone, Default)]
pub struct Query {
    values: BTreeMap<String, String>,
}

impl Query {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let mut values = BTreeMap::new();
        for (key, value) in url::form_urlencoded::parse(raw.as_bytes()) {
            // Express turns repeated keys into an array and a scalar read takes `[0]`; the first
            // value is therefore the one every route helper must see.
            values
                .entry(key.into_owned())
                .or_insert_with(|| value.into_owned());
        }
        Self { values }
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    #[must_use]
    pub fn non_empty(&self, key: &str) -> Option<&str> {
        self.get(key).filter(|value| !value.is_empty())
    }

    pub fn required(&self, key: &str) -> Result<&str, ApiError> {
        self.non_empty(key)
            .ok_or_else(|| ApiError::new(400, "INVALID_BODY", format!("{key} is required")))
    }

    pub fn uuid(&self, key: &str) -> Result<Option<Uuid>, ApiError> {
        match self.non_empty(key) {
            None => Ok(None),
            Some(raw) => Uuid::parse_str(raw)
                .map(Some)
                .map_err(|_| ApiError::new(400, "INVALID_BODY", format!("{key} must be a UUID"))),
        }
    }

    #[must_use]
    pub fn bool(&self, key: &str) -> Option<bool> {
        match self.non_empty(key)?.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        }
    }

    pub fn u32_or(&self, key: &str, default: u32) -> Result<u32, ApiError> {
        match self.non_empty(key) {
            None => Ok(default),
            Some(raw) => raw.parse::<u32>().map_err(|_| {
                ApiError::new(400, "INVALID_BODY", format!("{key} must be an integer"))
            }),
        }
    }

    pub fn i64_opt(&self, key: &str) -> Result<Option<i64>, ApiError> {
        match self.non_empty(key) {
            None => Ok(None),
            Some(raw) => raw.parse::<i64>().map(Some).map_err(|_| {
                ApiError::new(400, "INVALID_BODY", format!("{key} must be an integer"))
            }),
        }
    }

    #[must_use]
    pub fn filter(&self, key: &str) -> Option<String> {
        self.non_empty(key).map(str::to_owned)
    }
}

/// Read an optional JSON body, with the caller's parser limit.
pub async fn json_body(payload: ntex::web::types::Payload, limit: u64) -> Result<Value, ApiError> {
    let bytes = read_payload(payload, limit).await?;
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    parse_json_body(&bytes)
}

/// Read an optional JSON body for a payer/merchant path and apply the S-SEC-07 PAN/CVV guard.
///
/// This is the reader every `/internal/checkout` and `/internal/merchant` JSON handler should use
/// instead of [`json_body`]: Express mounts `panGuardMiddleware` once for the whole app, while the
/// Rust dispatcher hands the raw body to the handler, so the guard has to be part of the read.
///
/// # Errors
/// The body-limit refusal, `400 SERVER_ERROR` for malformed JSON, or `400 PAN_NOT_ACCEPTED`.
pub async fn json_body_for_path(
    path: &str,
    payload: ntex::web::types::Payload,
    limit: u64,
) -> Result<Value, ApiError> {
    let bytes = read_payload(payload, limit).await?;
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    crate::http::parse_json_body_for_path(path, &bytes)
}

/// A JSON response with the standard content type.
#[must_use]
pub fn json_response(status: StatusCode, value: &Value) -> HttpResponse {
    HttpResponse::builder(status)
        .content_type("application/json; charset=utf-8")
        .body(value.to_string())
}

#[must_use]
pub fn json_ok(value: &Value) -> HttpResponse {
    json_response(StatusCode::OK, value)
}

#[must_use]
pub fn no_content() -> HttpResponse {
    HttpResponse::NoContent().build()
}

#[must_use]
pub fn principal_id(principal: Option<&Principal>) -> Option<&str> {
    principal.and_then(|principal| principal.user_id.as_deref())
}

#[must_use]
pub fn principal_merchant_id(principal: Option<&Principal>) -> Option<&str> {
    principal.and_then(|principal| principal.merchant_id.as_deref())
}

/// The merchant id a merchant-channel route is scoped to.
///
/// Mirrors `requireMerchantScope` (S-SEC-02): a merchant-shaped principal (merchant session or API
/// token) without a merchant binding is refused with `403 MERCHANT_SCOPE_REQUIRED`, not reported as
/// a staff request; a non-merchant principal is `403 MERCHANT_PRINCIPAL_REQUIRED`.
pub fn require_merchant_scope(principal: Option<&Principal>) -> Result<&str, ApiError> {
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    let Some(merchant_id) = principal.merchant_id.as_deref() else {
        let (code, message) = if principal.is_merchant_shaped() {
            (
                "MERCHANT_SCOPE_REQUIRED",
                "A merchant principal must be bound to a merchant",
            )
        } else {
            (
                "MERCHANT_PRINCIPAL_REQUIRED",
                "This channel is reserved for merchant principals",
            )
        };
        return Err(ApiError::new(403, code, message));
    };
    Ok(merchant_id)
}

/// `isStaffPrincipal`: a session that is not bound to a merchant and does not hold a merchant role.
///
/// Delegates to the tested `Principal::is_staff`; comparing `kind` alone would classify every
/// merchant user session as staff.
#[must_use]
pub fn is_staff(principal: &Principal) -> bool {
    principal.is_staff()
}

/// `page`/`pageSize` as `(page, limit)` with the edge caps.
pub fn pagination(query: &Query, default_size: u32) -> (u32, u32) {
    let page = query.u32_or("page", 1).unwrap_or(1).max(1);
    let size = query
        .u32_or("pageSize", default_size)
        .unwrap_or(default_size)
        .clamp(1, 200);
    (page, size)
}

/// `Money4`: four fixed decimals, null as `0.0000`.
#[must_use]
pub fn money4(value: Option<Decimal>) -> String {
    pg_types::Money4(value.unwrap_or_default()).to_string()
}

/// Reads the filtered total a page carries from `count(*) OVER ()` (`page_total`, computed before
/// `LIMIT`/`OFFSET`), falling back to the separate count statement only when the page has no rows
/// (an out-of-range offset page). List readers that already use this keep one statement per
/// non-empty page; `count_table` must reproduce the page's FROM (and therefore its WHERE).
pub async fn page_total_or_count(
    built: &pg_db::BuiltListQuery,
    rows: &[sqlx::postgres::PgRow],
    pool: &sqlx::PgPool,
    count_table: &str,
) -> Result<i64, ApiError> {
    if let Some(total) = rows
        .first()
        .map(|row| sqlx::Row::try_get::<i64, _>(row, "page_total").map_err(database_error))
        .transpose()?
    {
        return Ok(total);
    }
    built
        .bind_count(&built.count_sql(count_table))
        .fetch_one(pool)
        .await
        .map(|row| sqlx::Row::get::<i64, _>(&row, 0))
        .map_err(database_error)
}

/// Map a sqlx failure to the TS error envelope.
#[must_use]
pub fn database_error(error: sqlx::Error) -> ApiError {
    // Logged here rather than through `crate::auth::db_error`, whose message names the
    // authentication path: a route failure must not read as an auth failure when triaging.
    tracing::error!(
        error = %crate::security::pan::redact_text(&error.to_string()),
        "route database operation failed"
    );
    ApiError::server_error()
}

// ---------------------------------------------------------------------------------------------
// Read-replica routing (`storageEngine/readStoreAdapter.ts`, `storageEngine/index.ts:267`)
// ---------------------------------------------------------------------------------------------

/// `consistencyFor`: the `x-pg-min-lsn` header asks for a replica that replayed at least that
/// write's commit LSN (`atLeastLsn`, 250 ms budget); a request without it accepts any healthy
/// replica within the 2,000 ms lag budget, and a request whose header is not an LSN uses the
/// primary (the TS adapter parses it as an impossible watermark and ends on the primary too).
#[must_use]
pub fn read_consistency(min_lsn_header: Option<&str>) -> ReadConsistency {
    match min_lsn_header
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None => ReadConsistency::Replica {
            max_lag_ms: DEFAULT_MAX_ACCEPTABLE_LAG_MS,
        },
        Some(raw) => match PgLsn::parse(raw) {
            Some(lsn) => ReadConsistency::AtLeastLsn {
                lsn,
                max_wait_ms: DEFAULT_LSN_WAIT_MS,
            },
            None => ReadConsistency::Primary,
        },
    }
}

/// [`read_consistency`] for an inbound request.
#[must_use]
pub fn request_read_consistency(request: &HttpRequest) -> ReadConsistency {
    read_consistency(
        request
            .headers()
            .get("x-pg-min-lsn")
            .and_then(|value| value.to_str().ok()),
    )
}

/// The pool a replica-safe read should use.
///
/// Returns `primary` unchanged when the process has no read replicas, when the installed router
/// belongs to another database (a hand-built test state), or when no replica can meet the
/// consistency. `AtLeastLsn` waits a bounded time for a replica to catch up (`waitForReplica`)
/// and then falls back to the primary, exactly like the TS adapter.
///
/// Only call this for reads that tolerate bounded staleness: never for a write, a lock-taking
/// read, an audit/log query, or a read that must observe the caller's own write.
///
/// A replica that fails the query itself surfaces the error to the caller instead of being retried
/// here; the 150 ms watermark probe records the failure and two consecutive failures take the
/// replica out of rotation, so the following read is served by the primary.
pub async fn read_pool(primary: &PgPool, consistency: ReadConsistency) -> &PgPool {
    match crate::state::read_router_for(primary) {
        Some(router) => read_pool_from(router, primary, consistency).await,
        None => primary,
    }
}

/// Selection against an explicit router (also the unit-test seam of [`read_pool`]).
async fn read_pool_from<'a>(
    router: &'a ReplicaRouter,
    primary: &'a PgPool,
    consistency: ReadConsistency,
) -> &'a PgPool {
    match consistency {
        // `Primary` is the caller's own pool: it is the database the caller wrote to.
        ReadConsistency::Primary => primary,
        ReadConsistency::Replica { .. } => {
            router.refresh_if_stale().await;
            router.pick(consistency)
        }
        ReadConsistency::AtLeastLsn { max_wait_ms, .. } => {
            router.refresh_if_stale().await;
            let first = router.pick(consistency);
            if !std::ptr::eq(first, &router.primary) {
                return first;
            }
            let deadline = Instant::now() + Duration::from_millis(max_wait_ms.min(MAX_LSN_WAIT_MS));
            while Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(50)).await;
                router.refresh_if_stale().await;
                let candidate = router.pick(consistency);
                if !std::ptr::eq(candidate, &router.primary) {
                    return candidate;
                }
            }
            // `primary` is the caller's own pool: the router's primary is the same database.
            primary
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Public communication status (`publicCommunicationStatus` in `lib/communication/settings.ts`)
// ---------------------------------------------------------------------------------------------

/// The environment half of the communication readiness calculation.
///
/// Public settings come from `platform_settings`; secret fields are read from the process
/// environment because this module does not decrypt `platform_setting_secrets` (the merchant
/// `auth/me` implementation has the same limitation until the communication P8 work lands).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommunicationEnvironment {
    pub smtp_host: Option<String>,
    pub smtp_from_email: Option<String>,
    pub smtp_user: Option<String>,
    pub smtp_password: Option<String>,
    pub sms_webhook_url: Option<String>,
    pub sms_webhook_secret: Option<String>,
    pub google_client_id: Option<String>,
    pub google_client_secret: Option<String>,
    pub google_redirect_uri: Option<String>,
    pub email_enabled: Option<bool>,
    pub sms_enabled: Option<bool>,
    pub google_enabled: Option<bool>,
}

impl CommunicationEnvironment {
    /// Read the environment exactly like the TS `communicationStatus` fallbacks.
    #[must_use]
    pub fn from_process() -> Self {
        Self {
            smtp_host: env_text("SMTP_HOST"),
            smtp_from_email: env_text("SMTP_FROM_EMAIL"),
            smtp_user: env_text("SMTP_USER"),
            smtp_password: env_text("SMTP_PASSWORD"),
            sms_webhook_url: env_text("SMS_WEBHOOK_URL"),
            sms_webhook_secret: env_text("SMS_WEBHOOK_SECRET"),
            google_client_id: env_text("GOOGLE_CLIENT_ID"),
            google_client_secret: env_text("GOOGLE_CLIENT_SECRET"),
            google_redirect_uri: env_text("GOOGLE_REDIRECT_URI"),
            email_enabled: env_bool("COMMUNICATION_EMAIL_ENABLED"),
            sms_enabled: env_bool("COMMUNICATION_SMS_ENABLED"),
            google_enabled: env_bool("GOOGLE_AUTH_ENABLED"),
        }
    }
}

fn env_text(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn env_bool(key: &str) -> Option<bool> {
    match env_text(key)?.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// The highest-versioned value of one setting key (newest wins).
fn latest_setting<'a>(settings: &'a [(String, i32, Value)], key: &str) -> Option<&'a Value> {
    let mut best: Option<(i32, &Value)> = None;
    for (row_key, version, value) in settings {
        if row_key != key {
            continue;
        }
        if best.as_ref().is_none_or(|(current, _)| version > current) {
            best = Some((*version, value));
        }
    }
    best.map(|(_, value)| value)
}

fn setting_text(value: Option<&Value>, keys: &[&str]) -> Option<String> {
    let map = value?.as_object()?;
    for key in keys {
        if let Some(Value::String(text)) = map.get(*key) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn setting_enabled(value: Option<&Value>) -> Option<bool> {
    match value?.as_object()?.get("enabled")? {
        Value::Bool(flag) => Some(*flag),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Some(true),
            "false" | "0" | "no" | "off" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn email_looks_valid(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty() && !domain.is_empty() && domain.contains('.')
}

/// The boolean-only public projection of `publicCommunicationStatus`
/// (`lib/communication/settings.ts:501-515`).
///
/// Read-only and pure: the caller supplies the `platform_settings` rows and the environment
/// snapshot, so the projection is tested without a database or process environment.
#[must_use]
pub fn public_communication_status(
    settings: &[(String, i32, Value)],
    environment: &CommunicationEnvironment,
) -> Value {
    let email = latest_setting(settings, "communication.email");
    let sms = latest_setting(settings, "communication.sms");
    let google = latest_setting(settings, "auth.google");

    let email_disabled = email.and_then(|value| value.get("enabled")) == Some(&Value::Bool(false));
    let host = setting_text(email, &["smtpHost", "host"])
        .or_else(|| environment.smtp_host.clone())
        .unwrap_or_default();
    let from_email = setting_text(email, &["fromEmail", "from"])
        .or_else(|| environment.smtp_from_email.clone())
        .unwrap_or_default();
    let username = setting_text(email, &["smtpUsername", "user", "username"])
        .or_else(|| environment.smtp_user.clone())
        .unwrap_or_default();
    let password_from_env = environment.smtp_password.clone().unwrap_or_default();
    let mut email_missing = Vec::new();
    if host.is_empty() {
        email_missing.push("smtpHost");
    }
    if !email_looks_valid(&from_email) {
        email_missing.push("fromEmail");
    }
    if !username.is_empty() && password_from_env.is_empty() {
        email_missing.push("smtpPassword");
    }
    let email_enabled = !email_disabled
        && setting_enabled(email)
            .or(environment.email_enabled)
            .unwrap_or(false);
    let email_configured = !email_disabled && email_missing.is_empty() && email_enabled;

    let sms_disabled = sms.and_then(|value| value.get("enabled")) == Some(&Value::Bool(false));
    let webhook_url = setting_text(sms, &["webhookUrl", "url"])
        .or_else(|| environment.sms_webhook_url.clone())
        .unwrap_or_default();
    let webhook_secret = environment.sms_webhook_secret.clone().unwrap_or_default();
    let mut sms_missing = Vec::new();
    if webhook_url.is_empty() {
        sms_missing.push("webhookUrl");
    }
    if webhook_secret.is_empty() {
        sms_missing.push("webhookSecret");
    }
    let sms_enabled = !sms_disabled
        && setting_enabled(sms)
            .or(environment.sms_enabled)
            .unwrap_or(false);
    let sms_configured = !sms_disabled && sms_missing.is_empty() && sms_enabled;

    let google_disabled =
        google.and_then(|value| value.get("enabled")) == Some(&Value::Bool(false));
    let client_id = setting_text(google, &["clientId"])
        .or_else(|| environment.google_client_id.clone())
        .unwrap_or_default();
    let client_secret = environment.google_client_secret.clone().unwrap_or_default();
    let redirect_uri = setting_text(google, &["redirectUri"])
        .or_else(|| environment.google_redirect_uri.clone())
        .unwrap_or_default();
    let google_configured = !google_disabled
        && !client_id.is_empty()
        && !client_secret.is_empty()
        && !redirect_uri.is_empty()
        && setting_enabled(google)
            .or(environment.google_enabled)
            .unwrap_or(false);

    let maintenance = if email_configured {
        Value::Null
    } else {
        json!({
            "active": true,
            "code": "EMAIL_NOT_CONFIGURED",
            "message": "Merchant registration and sign-in are unavailable until email delivery is configured in Platform Settings.",
        })
    };
    json!({
        "emailConfigured": email_configured,
        "smsConfigured": sms_configured,
        "googleEnabled": google_configured,
        "registrationEnabled": email_configured,
        "passwordResetEnabled": email_configured,
        "maintenance": maintenance,
    })
}

/// Read the three communication settings and project the public status.
///
/// # Errors
/// The database failure of the `platform_settings` read (callers that fill a public envelope should
/// use [`authenticated_communication_status`], which turns the error into `null` like the TS
/// handler's `try/catch`).
pub async fn read_public_communication_status(state: &AppState) -> Result<Value, ApiError> {
    let rows = sqlx::query(
        "SELECT key, version, value_json FROM platform_settings \
          WHERE scope = 'PLATFORM' AND key IN ('communication.email', 'communication.sms', 'auth.google')",
    )
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let settings: Vec<(String, i32, Value)> = rows
        .iter()
        .map(|row| {
            (
                row.get::<String, _>("key"),
                row.get::<i32, _>("version"),
                row.try_get::<Value, _>("value_json").unwrap_or(Value::Null),
            )
        })
        .collect();
    Ok(public_communication_status(
        &settings,
        &CommunicationEnvironment::from_process(),
    ))
}

/// The admin `auth/me` value: the public status, or `null` when the read fails (TS catches).
pub async fn authenticated_communication_status(state: &AppState) -> Value {
    match read_public_communication_status(state).await {
        Ok(status) => status,
        Err(_) => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_domain_auth::PrincipalKind;

    fn principal(kind: PrincipalKind, role: &str, merchant_id: Option<&str>) -> Principal {
        Principal {
            kind,
            user_id: Some("00000000-0000-4000-8000-000000000001".to_owned()),
            role: Some(role.to_owned()),
            merchant_id: merchant_id.map(str::to_owned),
            application_id: None,
            authorities: Vec::new(),
            scopes: Vec::new(),
            token_id: None,
            token_plane: None,
            session_jti: None,
            session_exp: None,
            session_channel: None,
            app_scope_ids: Vec::new(),
        }
    }

    #[test]
    fn query_parses_and_validates() {
        let query = Query::parse("page=2&pageSize=50&active=true&id=not-a-uuid");
        assert_eq!(query.get("page"), Some("2"));
        assert_eq!(query.bool("active"), Some(true));
        assert!(query.uuid("id").is_err());
        assert_eq!(pagination(&query, 20), (2, 50));
    }

    #[test]
    fn repeated_query_keys_take_the_first_value() {
        // Express yields an array and every scalar read takes `[0]`.
        let query = Query::parse("page=2&page=9&merchantId=first&merchantId=second");
        assert_eq!(query.get("page"), Some("2"));
        assert_eq!(query.get("merchantId"), Some("first"));
    }

    #[test]
    fn staff_and_merchant_scope_match_the_ts_guards() {
        let staff = principal(PrincipalKind::Session, "COMPLIANCE", None);
        let merchant = principal(
            PrincipalKind::Session,
            "MERCHANT_ADMIN",
            Some("00000000-0000-4000-8000-000000000002"),
        );
        let unbound = principal(PrincipalKind::Session, "MERCHANT_ADMIN", None);
        let token = principal(PrincipalKind::ApiToken, "MERCHANT_API", None);

        assert!(is_staff(&staff));
        assert!(!is_staff(&merchant));
        assert!(!is_staff(&token));

        assert_eq!(
            require_merchant_scope(None)
                .expect_err("missing principal")
                .status,
            401
        );
        assert_eq!(
            require_merchant_scope(Some(&staff))
                .expect_err("staff")
                .code,
            "MERCHANT_PRINCIPAL_REQUIRED"
        );
        assert_eq!(
            require_merchant_scope(Some(&unbound))
                .expect_err("unbound")
                .code,
            "MERCHANT_SCOPE_REQUIRED"
        );
        assert_eq!(
            require_merchant_scope(Some(&token))
                .expect_err("unbound token")
                .code,
            "MERCHANT_SCOPE_REQUIRED"
        );
        assert_eq!(
            require_merchant_scope(Some(&merchant)).expect("merchant"),
            "00000000-0000-4000-8000-000000000002"
        );
    }

    #[tokio::test]
    async fn the_path_aware_json_reader_applies_the_pan_guard() {
        let (_request, payload, ()) = ntex::web::test::TestRequest::default()
            .payload(r#"{"card_number":"4111111111111111"}"#)
            .to_http_parts();
        let error = json_body_for_path(
            "/internal/merchant/links",
            ntex::web::types::Payload(payload),
            1_048_576,
        )
        .await
        .expect_err("pan");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "PAN_NOT_ACCEPTED");

        let (_request, payload, ()) = ntex::web::test::TestRequest::default()
            .payload(r#"{"amount":"10.0000"}"#)
            .to_http_parts();
        let value = json_body_for_path(
            "/internal/merchant/links",
            ntex::web::types::Payload(payload),
            1_048_576,
        )
        .await
        .expect("body");
        assert_eq!(value["amount"], "10.0000");
    }

    #[test]
    fn communication_status_is_maintenance_until_email_is_configured() {
        let status = public_communication_status(&[], &CommunicationEnvironment::default());
        assert_eq!(status["emailConfigured"], false);
        assert_eq!(status["smsConfigured"], false);
        assert_eq!(status["googleEnabled"], false);
        assert_eq!(status["registrationEnabled"], false);
        assert_eq!(status["passwordResetEnabled"], false);
        assert_eq!(status["maintenance"]["active"], true);
        assert_eq!(status["maintenance"]["code"], "EMAIL_NOT_CONFIGURED");
    }

    #[test]
    fn communication_status_reads_settings_with_env_fallbacks() {
        let settings = vec![
            (
                "communication.email".to_owned(),
                1,
                json!({
                    "smtpHost": "smtp.example.com",
                    "fromEmail": "ops@example.com",
                    "enabled": true
                }),
            ),
            (
                "communication.sms".to_owned(),
                1,
                json!({
                    "webhookUrl": "https://sms.example.com/hook",
                    "enabled": true
                }),
            ),
            (
                "auth.google".to_owned(),
                1,
                json!({
                    "clientId": "client-id",
                    "redirectUri": "https://example.com/cb",
                    "enabled": true
                }),
            ),
        ];
        let environment = CommunicationEnvironment {
            smtp_user: Some("mailer".to_owned()),
            smtp_password: Some("smtp-secret".to_owned()),
            sms_webhook_secret: Some("sms-secret".to_owned()),
            google_client_secret: Some("google-secret".to_owned()),
            ..CommunicationEnvironment::default()
        };
        let status = public_communication_status(&settings, &environment);
        assert_eq!(status["emailConfigured"], true);
        assert_eq!(status["smsConfigured"], true);
        assert_eq!(status["googleEnabled"], true);
        assert_eq!(status["registrationEnabled"], true);
        assert_eq!(status["passwordResetEnabled"], true);
        assert_eq!(status["maintenance"], Value::Null);
    }

    #[test]
    fn the_highest_setting_version_wins() {
        let settings = vec![
            (
                "communication.email".to_owned(),
                1,
                json!({ "smtpHost": "old.example.com", "enabled": true }),
            ),
            (
                "communication.email".to_owned(),
                3,
                json!({ "smtpHost": "new.example.com", "enabled": true }),
            ),
            (
                "communication.email".to_owned(),
                2,
                json!({ "smtpHost": "middle.example.com", "enabled": true }),
            ),
        ];
        let selected = latest_setting(&settings, "communication.email")
            .and_then(|value| value.get("smtpHost"))
            .and_then(Value::as_str);
        assert_eq!(selected, Some("new.example.com"));
    }

    #[test]
    fn email_address_validation_matches_the_ts_helper() {
        assert!(email_looks_valid("ops@example.com"));
        assert!(!email_looks_valid("ops@example"));
        assert!(!email_looks_valid("@example.com"));
        assert!(!email_looks_valid("ops@"));
        assert!(!email_looks_valid(""));
    }

    #[test]
    fn money_is_four_places() {
        assert_eq!(money4(None), "0.0000");
        assert_eq!(money4(Some(Decimal::new(5, 0))), "5.0000");
    }

    #[test]
    fn read_consistency_matches_the_ts_adapter() {
        assert_eq!(
            read_consistency(None),
            ReadConsistency::Replica { max_lag_ms: 2_000 }
        );
        assert_eq!(
            read_consistency(Some("   ")),
            ReadConsistency::Replica { max_lag_ms: 2_000 }
        );
        let lsn = PgLsn::parse("0/16B6C50").expect("lsn");
        assert_eq!(
            read_consistency(Some(" 0/16B6C50 ")),
            ReadConsistency::AtLeastLsn {
                lsn,
                max_wait_ms: 250,
            }
        );
        // An invalid watermark can never be met; the TS adapter also ends on the primary.
        assert_eq!(
            read_consistency(Some("not-an-lsn")),
            ReadConsistency::Primary
        );
    }

    #[test]
    fn the_min_lsn_header_selects_the_consistency() {
        let tagged = ntex::web::test::TestRequest::get()
            .header("x-pg-min-lsn", "0/16B6C50")
            .to_http_request();
        assert!(matches!(
            request_read_consistency(&tagged),
            ReadConsistency::AtLeastLsn { .. }
        ));
        let plain = ntex::web::test::TestRequest::get().to_http_request();
        assert_eq!(
            request_read_consistency(&plain),
            ReadConsistency::Replica { max_lag_ms: 2_000 }
        );
    }

    #[tokio::test]
    async fn read_pool_is_a_passthrough_without_replicas() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgresql://reader@127.0.0.1:5432/app")
            .expect("lazy pool");
        for consistency in [
            ReadConsistency::Primary,
            ReadConsistency::Replica { max_lag_ms: 2_000 },
            ReadConsistency::AtLeastLsn {
                lsn: PgLsn(1),
                max_wait_ms: 250,
            },
        ] {
            let selected = read_pool(&pool, consistency).await;
            assert!(std::ptr::eq(selected, &pool), "{consistency:?}");
        }
    }

    fn lazy_pool() -> PgPool {
        sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgresql://reader@127.0.0.1:5432/app")
            .expect("lazy pool")
    }

    fn replica_node(lag_ms: i64, lsn: u64) -> pg_db::replica::ReplicaNode {
        let state = pg_db::replica::ReplicaState::default();
        state.record_success(lag_ms, PgLsn(lsn));
        pg_db::replica::ReplicaNode {
            pool: lazy_pool(),
            state: std::sync::Arc::new(state),
        }
    }

    #[tokio::test]
    async fn read_pool_uses_a_replica_only_when_it_can_meet_the_consistency() {
        let primary = lazy_pool();
        // `i64::MAX` freezes the watermark monitor, so the selection is decided by the states
        // below and the lazy pools are never dialled.
        let router = ReplicaRouter::with_monitor_interval(
            primary.clone(),
            vec![replica_node(50, 5), replica_node(9_000, 9)],
            i64::MAX,
        );

        let picked = read_pool_from(
            &router,
            &primary,
            ReadConsistency::Replica { max_lag_ms: 2_000 },
        )
        .await;
        assert!(std::ptr::eq(picked, &router.replicas[0].pool));

        let picked = read_pool_from(
            &router,
            &primary,
            ReadConsistency::Replica { max_lag_ms: 10 },
        )
        .await;
        assert!(std::ptr::eq(picked, &router.primary));

        let picked = read_pool_from(
            &router,
            &primary,
            ReadConsistency::AtLeastLsn {
                lsn: PgLsn(100),
                max_wait_ms: 0,
            },
        )
        .await;
        assert!(std::ptr::eq(picked, &primary));

        let picked = read_pool_from(
            &router,
            &primary,
            ReadConsistency::AtLeastLsn {
                lsn: PgLsn(4),
                max_wait_ms: 250,
            },
        )
        .await;
        assert!(std::ptr::eq(picked, &router.replicas[0].pool));
    }
}
