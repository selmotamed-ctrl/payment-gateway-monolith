//! Admin Platform Settings, communication test delivery and settings restore (P7-T06).
//!
//! Port of the write half of `core-back/api/internal/admin.ts`:
//!
//! | Route | TS | Notes |
//! | :--- | :--- | :--- |
//! | `PUT /internal/admin/settings` | `admin.ts:20582` | versioned write, sealed secrets, audit |
//! | `PUT /internal/admin/settings/checkout-support` | `admin.ts:19887` | one version per edit + two audit rows |
//! | `POST /internal/admin/settings/communication/test-email` | `admin.ts:20251` | real SMTP delivery |
//! | `POST /internal/admin/settings/communication/test-sms` | `admin.ts:20273` | signed webhook delivery |
//! | `POST /internal/admin/settings/restore-preview` | `admin.ts:20295` | diff against the current versions |
//! | `POST /internal/admin/settings/restore-apply` | `admin.ts:20377` | optimistic `expectedCurrentVersion` |
//!
//! Every route is `Channel::Admin`, `Authn::Session`, `PrincipalGuard::Staff` with the TS authority
//! list (`settings:write`, or `settings:read` for the restore preview) and the inventory's 1 MiB
//! JSON body limit.
//!
//! ## Secrets
//!
//! `platform_setting_secrets` is write-only: [`extract_setting_secrets`] removes the three known
//! secret fields (`smtpPassword`, `webhookSecret`, `clientSecret`) from the stored `value_json`,
//! keeps the previous ciphertext when the field is masked or absent, records an explicit clear and
//! seals a new value with the Vault under the `platform-setting-secret` key id, exactly as
//! `settingsWrite.ts` does. No secret value is ever logged, echoed or put in an audit row.
//!
//! ## Verification notes / deviations
//!
//! - **No settings cache exists in the Rust core.** TS invalidates three five-second caches after a
//!   write (`merchantReportPolicy`, `routeHealthPolicy`, `communicationSettings`); the Rust read
//!   routes load the current row on every request, so a write is immediately visible and there is
//!   nothing to invalidate. Same observable behaviour, one fewer stale window.
//! - **SMTP transport.** `pg-workers` carries the full lettre transport in
//!   `lifecycle_workers/notification.rs`, but that module is not mounted yet and `lettre` is not a
//!   dependency of `core-rs` (no `Cargo.toml` edit allowed). The test endpoint therefore speaks
//!   SMTP itself for `SMTP_SECURITY=NONE` (the local Maildev bootstrap) and refuses
//!   `TLS`/`STARTTLS` with `SMTP_TLS_TRANSPORT_UNAVAILABLE`, recorded as a failed test and returned
//!   as the TS `422 COMMUNICATION_TEST_FAILED`. Wiring the worker transport closes this.
//! - **JSON comparison in the restore preview** uses `serde_json::Value` equality, which ignores
//!   object key order; TS compares the serialised strings, so a backup with re-ordered keys would be
//!   `CHANGED` there and `UNCHANGED` here. Exports are produced from the database order, so the two
//!   agree on real backups.
//! - **Date parsing** accepts RFC 3339 and the `YYYY-MM-DD[THH:MM:SS[.fff]]` forms JS `Date.parse`
//!   accepts for stored values. An exotic format JS would accept is refused (`500` for
//!   `PUT /settings`, `400 INVALID_EFFECTIVE_FROM` for the restore, matching the TS error class).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use ntex::http::Method;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_crypto::vault::{EnvironmentKeyResolver, Vault};
use pg_domain_auth::Principal;
use pg_domain_comms::sms::SmsPayload;
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::http::error_response;
use crate::routes::common::{database_error, json_body, json_ok};
use crate::routes::write_support::{self, AuditActor};
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

/// `SECRET_MASK` of `settingsWrite.ts`.
pub const SECRET_MASK: &str = "••••";

/// The checkout help & support Platform Setting key.
pub const CHECKOUT_SUPPORT_KEY: &str = "checkout.support_config";

const COMMUNICATION_EMAIL: &str = "communication.email";
const COMMUNICATION_SMS: &str = "communication.sms";

/// `SECRET_FIELDS` of `settingsWrite.ts`.
#[must_use]
pub fn secret_fields(key: &str) -> &'static [&'static str] {
    match key {
        COMMUNICATION_EMAIL => &["smtpPassword"],
        COMMUNICATION_SMS => &["webhookSecret"],
        "auth.google" => &["clientSecret"],
        _ => &[],
    }
}

/// The Vault key id a Platform Setting secret is sealed under.
const SETTING_SECRET_KEY_ID: &str = "platform-setting-secret";

/// The checklist of `PUT /settings`.
const SETTINGS_CHECKLIST: &[&str] = &[
    "KEY_SCOPE_VERIFIED",
    "VALUE_SCHEMA_REVIEWED",
    "EFFECTIVE_DATE_REVIEWED",
    "IMMUTABLE_VERSION_ACKNOWLEDGED",
];

/// The checklist of `PUT /settings/checkout-support`.
const CHECKOUT_SUPPORT_CHECKLIST: &[&str] = &[
    "SUPPORT_CHANNELS_VERIFIED",
    "FAQ_CONTENT_REVIEWED",
    "WORKING_HOURS_VERIFIED",
    "PAYER_VISIBILITY_REVIEWED",
];

/// The checklist of `POST /settings/restore-apply`.
const RESTORE_CHECKLIST: &[&str] = &[
    "BACKUP_REVIEWED",
    "INVALID_ENTRIES_CLEARED",
    "VERSION_CONFLICTS_REVIEWED",
    "RESTORE_SCOPE_CONFIRMED",
];

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        mounted(
            "PUT",
            "/internal/admin/settings",
            "core-back/api/internal/admin.ts:20582",
            &["settings:write"],
            put_settings,
        ),
        mounted(
            "PUT",
            "/internal/admin/settings/checkout-support",
            "core-back/api/internal/admin.ts:19887",
            &["settings:write"],
            put_checkout_support,
        ),
        mounted(
            "POST",
            "/internal/admin/settings/communication/test-email",
            "core-back/api/internal/admin.ts:20251",
            &["settings:write"],
            test_email,
        ),
        mounted(
            "POST",
            "/internal/admin/settings/communication/test-sms",
            "core-back/api/internal/admin.ts:20273",
            &["settings:write"],
            test_sms,
        ),
        mounted(
            "POST",
            "/internal/admin/settings/restore-preview",
            "core-back/api/internal/admin.ts:20295",
            &["settings:read"],
            restore_preview,
        ),
        mounted(
            "POST",
            "/internal/admin/settings/restore-apply",
            "core-back/api/internal/admin.ts:20377",
            &["settings:write"],
            restore_apply,
        ),
    ]
}

fn mounted(
    method: &str,
    path: &str,
    ts_origin: &str,
    authorities: &[&str],
    handler: CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Admin, Authn::Session, ts_origin)
            .authorities(authorities)
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

fn respond<'a, F>(request: &'a HttpRequest, future: F) -> HandlerFuture<'a>
where
    F: std::future::Future<Output = Result<ntex::web::HttpResponse, ApiError>> + 'a,
{
    Box::pin(async move {
        match future.await {
            Ok(response) => response,
            Err(error) => error_response(request, error),
        }
    })
}

/* ------------------------------------------------------------------------------- audit actor */

/// `actorFromRequest` of `makerCheckerGuard.ts`: a human staff principal, never the system
/// automation. The TS codes are kept so an edge client sees the same refusal.
pub fn approval_actor(
    principal: Option<&Principal>,
    _request: &HttpRequest,
) -> Result<(Uuid, String, bool), ApiError> {
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    let user_id = principal
        .user_id
        .as_deref()
        .and_then(|value| Uuid::parse_str(value).ok())
        .ok_or_else(|| {
            ApiError::new(
                403,
                "APPROVAL_PRINCIPAL_REQUIRED",
                "A human user principal is required for maker-checker operations",
            )
        })?;
    let role = principal
        .role
        .clone()
        .unwrap_or_else(|| "SUPPORT".to_owned());
    if role == "SYSTEM_AUTOMATION" {
        return Err(ApiError::new(
            403,
            "AUTOMATION_CANNOT_ACT_AS_CHECKER",
            "System automation can never act as a checker",
        ));
    }
    let is_checker = principal
        .authorities
        .iter()
        .any(|authority| authority == "approval:check" || authority == "*");
    Ok((user_id, role, is_checker))
}

/// `auditActor` of `adminSliceHelpers.ts`: the audit identity plus the truncated request metadata.
pub fn audit_actor(
    principal: Option<&Principal>,
    request: &HttpRequest,
) -> Result<AuditActor, ApiError> {
    let (id, role, _) = approval_actor(principal, request)?;
    let user_agent = request
        .headers()
        .get("user-agent")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(512).collect::<String>());
    Ok(AuditActor {
        id,
        role,
        email: None,
        merchant_id: None,
        request_id: crate::http::request_id(request).map(|value| value.chars().take(64).collect()),
        client_ip: super::super::write_support::client_ip(request)
            .map(|value| value.chars().take(45).collect()),
        user_agent,
    })
}

/// `writeAudit` for a route: the audit row and, with a dedicated audit database, the outbox copy.
#[allow(clippy::too_many_arguments)]
pub async fn write_audit_on(
    connection: &mut PgConnection,
    state: &AppState,
    actor: &AuditActor,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before_json: Value,
    after_json: Value,
) -> Result<(), ApiError> {
    write_support::write_audit_on(
        connection,
        actor,
        state.pools.audit.is_some(),
        action,
        entity_type,
        entity_id,
        before_json,
        after_json,
    )
    .await
    .map(|_| ())
}

/* ----------------------------------------------------------------------------------- zod-ish */

/// The zod issue list (`{path, code, message}`) of one body.
#[derive(Debug, Default)]
pub struct Issues {
    items: Vec<Value>,
}

impl Issues {
    pub fn at(&mut self, path: &[&str], code: &str, message: impl Into<String>) {
        self.items.push(json!({
            "path": path
                .iter()
                .map(|segment| Value::String((*segment).to_owned()))
                .collect::<Vec<_>>(),
            "code": code,
            "message": message.into(),
        }));
    }

    #[must_use]
    pub fn has_any(&self) -> bool {
        !self.items.is_empty()
    }

    #[must_use]
    pub fn into_error(self) -> ApiError {
        ApiError::new(400, "INVALID_BODY", "Invalid request data")
            .with_details(Value::Array(self.items))
    }

    pub fn finish(self) -> Result<(), ApiError> {
        if self.has_any() {
            Err(self.into_error())
        } else {
            Ok(())
        }
    }
}

/// `String.prototype.length` (UTF-16 code units), which zod counts.
#[must_use]
pub fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

#[must_use]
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

/// A body that the route reads with `request.body ?? {}`.
#[must_use]
pub fn body_object(body: &Value) -> Map<String, Value> {
    match body {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    }
}

/// A body that the route reads without a fallback: `undefined`/`null` is an `invalid_type`.
pub fn required_object(body: &Value, issues: &mut Issues) -> Option<Map<String, Value>> {
    match body {
        Value::Object(map) => Some(map.clone()),
        Value::Null => {
            issues.at(
                &[],
                "invalid_type",
                "Invalid input: expected object, received undefined",
            );
            None
        }
        other => {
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
    }
}

pub fn required_string(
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

fn optional_string(map: &Map<String, Value>, name: &str, issues: &mut Issues) -> Option<String> {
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

fn required_bool(map: &Map<String, Value>, name: &str, issues: &mut Issues) -> Option<bool> {
    match map.get(name) {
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
        None => {
            issues.at(
                &[name],
                "invalid_type",
                "Invalid input: expected boolean, received undefined",
            );
            None
        }
    }
}

fn bool_with_default(
    map: &Map<String, Value>,
    name: &str,
    default: bool,
    issues: &mut Issues,
) -> Option<bool> {
    match map.get(name) {
        None => Some(default),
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

/// A `z.number().int()` value, also accepting the numeric strings `z.coerce.number()` accepts.
fn int_field(map: &Map<String, Value>, name: &str, issues: &mut Issues) -> Option<i64> {
    let Some(value) = map.get(name) else {
        issues.at(
            &[name],
            "invalid_type",
            "Invalid input: expected number, received undefined",
        );
        return None;
    };
    let parsed = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    };
    match parsed {
        Some(number) if number.is_finite() && number.fract() == 0.0 => Some(number as i64),
        Some(_) => {
            issues.at(
                &[name],
                "invalid_type",
                "Invalid input: expected number, received NaN",
            );
            None
        }
        None => {
            if value.is_null() {
                issues.at(
                    &[name],
                    "invalid_type",
                    "Invalid input: expected number, received null",
                );
            } else {
                issues.at(
                    &[name],
                    "invalid_type",
                    format!(
                        "Invalid input: expected number, received {}",
                        json_type(value)
                    ),
                );
            }
            None
        }
    }
}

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

/// The checklist array (`z.array(z.string().max(64)).max(10).optional()`), filtered by the TS
/// allow-list of the route.
fn checklist_field(
    map: &Map<String, Value>,
    allowed: &[&str],
    issues: &mut Issues,
) -> Option<Vec<String>> {
    let value = map.get("checklist")?;
    let Value::Array(entries) = value else {
        issues.at(
            &["checklist"],
            "invalid_type",
            format!(
                "Invalid input: expected array, received {}",
                json_type(value)
            ),
        );
        return None;
    };
    if entries.len() > 10 {
        issues.at(
            &["checklist"],
            "too_big",
            "Too big: expected array to have <=10 items",
        );
        return None;
    }
    let mut out = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let index_text = index.to_string();
        let Value::String(text) = entry else {
            issues.at(
                &["checklist", index_text.as_str()],
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(entry)
                ),
            );
            return None;
        };
        if js_len(text) > 64 {
            issues.at(
                &["checklist", index_text.as_str()],
                "too_big",
                "Too big: expected string to have <=64 characters",
            );
            return None;
        }
        if allowed.contains(&text.as_str()) {
            out.push(text.clone());
        }
    }
    Some(out)
}

/// `z.string().trim().min(n).max(m)` for the `reason` fields.
fn reason_field(map: &Map<String, Value>, min: usize, issues: &mut Issues) -> Option<String> {
    let raw = required_string(map, "reason", issues)?;
    let value = raw.trim().to_owned();
    if !check_len(issues, "reason", &value, Some(min), Some(500)) {
        return None;
    }
    Some(value)
}

/// `z.string().email()` (zod 4's practical rule: one `@`, no leading/trailing/double dot, a dotted
/// domain with a two-letter-plus alphabetic TLD).
#[must_use]
pub fn email_like(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || domain.is_empty()
        || value.chars().any(char::is_whitespace)
    {
        return false;
    }
    if local
        .chars()
        .any(|character| !(character.is_ascii_alphanumeric() || "._%+-'".contains(character)))
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for label in &labels {
        if label.is_empty()
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-')
        {
            return false;
        }
    }
    let tld = labels.last().copied().unwrap_or_default();
    tld.len() >= 2 && tld.chars().all(|character| character.is_ascii_alphabetic())
}

/// `hasRealEmail` of `lib/communication/settings.ts`.
#[must_use]
pub fn has_real_email(value: &str) -> bool {
    let lowered = value.trim().to_ascii_lowercase();
    if !lowered.contains('@') || lowered.contains("***") {
        return false;
    }
    !lowered.ends_with("@pending.payment-gateway.local")
        && !lowered.ends_with("@invited.payment-gateway.local")
}

/// `maskEmailAddress`.
#[must_use]
pub fn mask_email(value: &str) -> String {
    match value.split_once('@') {
        Some((local, domain)) => {
            format!("{}***@{domain}", local.chars().take(2).collect::<String>())
        }
        None => {
            if value.is_empty() {
                String::new()
            } else {
                format!("{}***", value.chars().take(2).collect::<String>())
            }
        }
    }
}

/* --------------------------------------------------------------------------------- secrets */

/// `ExtractedSecrets`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ExtractedSecrets {
    pub value_json: Map<String, Value>,
    /// New plaintext values to seal; absent fields keep the previous version's secret.
    pub set: BTreeMap<String, String>,
    /// Fields the administrator explicitly cleared.
    pub clear: Vec<String>,
}

fn is_secret_mask(value: &Value) -> bool {
    matches!(
        value,
        Value::String(text)
            if text == SECRET_MASK
                || text == "__unchanged__"
                || text == "********"
                || text == "<redacted>"
    )
}

/// `extractSettingSecrets`: removes the known secret fields from the stored value and decides what
/// to set or clear. A masked value means "keep"; `null`/`""` means "clear".
#[must_use]
pub fn extract_setting_secrets(key: &str, raw: &Map<String, Value>) -> ExtractedSecrets {
    let mut value_json = raw.clone();
    let mut extracted = ExtractedSecrets::default();
    for field in secret_fields(key) {
        let Some(value) = value_json.get(*field).cloned() else {
            continue;
        };
        value_json.remove(*field);
        if is_secret_mask(&value) {
            continue;
        }
        match &value {
            Value::Null => extracted.clear.push((*field).to_owned()),
            Value::String(text) if text.trim().is_empty() => {
                extracted.clear.push((*field).to_owned());
            }
            Value::String(text) => {
                extracted
                    .set
                    .insert((*field).to_owned(), text.trim().to_owned());
            }
            _ => {}
        }
    }
    extracted.value_json = value_json;
    extracted
}

fn vault() -> Vault<EnvironmentKeyResolver> {
    Vault::new(EnvironmentKeyResolver::from_process_env())
}

/// The sealer for a settings write: the state's master key plus the process-level Vault v2
/// settings, so a save seals exactly like the other write paths (and works under the test key).
pub(crate) fn settings_vault(state: &AppState) -> Vault<EnvironmentKeyResolver> {
    let mut env = std::collections::BTreeMap::new();
    for key in [
        pg_crypto::VAULT_V2_WRITE_ENABLED_ENV,
        pg_crypto::VAULT_V2_ACTIVE_VERSIONS_ENV,
        pg_crypto::VAULT_V2_BOUND_AAD_ENABLED_ENV,
    ] {
        if let Ok(value) = std::env::var(key) {
            env.insert(key.to_owned(), value);
        }
    }
    if let Some(key) = state.config.master_key.clone() {
        env.insert("KMS_MASTER_KEY".to_owned(), key);
    }
    if let Ok(value) = std::env::var("KMS_KEYS_JSON") {
        env.insert("KMS_KEYS_JSON".to_owned(), value);
    }
    Vault::new(EnvironmentKeyResolver::from_map(env))
}

/// `persistSettingSecrets`: inherit the previous version's ciphertext, apply clears and seal new
/// values. The secrets table is write-only; the ciphertext never leaves the database.
pub(crate) async fn persist_setting_secrets(
    connection: &mut PgConnection,
    sealer: &Vault<EnvironmentKeyResolver>,
    key: &str,
    scope: &str,
    version: i32,
    previous_version: Option<i32>,
    extracted: &ExtractedSecrets,
) -> Result<(), ApiError> {
    let now = Utc::now().naive_utc();
    // The carried-over fields and the newly sealed ones are written with one statement each
    // (a settings version can carry several secret fields).
    let mut carried: Vec<Value> = Vec::new();
    if let Some(previous_version) = previous_version {
        let rows = sqlx::query(
            "SELECT field, ciphertext FROM platform_setting_secrets
              WHERE key = $1 AND scope = $2 AND version = $3",
        )
        .bind(key)
        .bind(scope)
        .bind(previous_version)
        .fetch_all(&mut *connection)
        .await
        .map_err(database_error)?;
        for row in rows {
            let field: String = row.try_get("field").map_err(database_error)?;
            let ciphertext: String = row.try_get("ciphertext").map_err(database_error)?;
            if extracted.clear.contains(&field) || extracted.set.contains_key(&field) {
                continue;
            }
            carried.push(json!({
                "id": Uuid::now_v7().to_string(),
                "field": field,
                "ciphertext": ciphertext,
            }));
        }
    }
    if !carried.is_empty() {
        sqlx::query(
            "INSERT INTO platform_setting_secrets
               (id, created_at, updated_at, key, scope, version, field, ciphertext)
             SELECT x.id::uuid, $1, $1, $2, $3, $4, x.field, x.ciphertext
               FROM jsonb_to_recordset($5::jsonb) AS x(
                    id text, field text, ciphertext text)",
        )
        .bind(now)
        .bind(key)
        .bind(scope)
        .bind(version)
        .bind(Value::Array(carried))
        .execute(&mut *connection)
        .await
        .map_err(database_error)?;
    }
    let mut sealed: Vec<Value> = Vec::with_capacity(extracted.set.len());
    for (field, plaintext) in &extracted.set {
        let ciphertext = sealer
            .encrypt_secret(plaintext, SETTING_SECRET_KEY_ID)
            .map_err(|error| {
                tracing::error!(error = %error, "platform-setting secret could not be sealed");
                ApiError::server_error()
            })?;
        sealed.push(json!({
            "id": Uuid::now_v7().to_string(),
            "field": field,
            "ciphertext": ciphertext,
        }));
    }
    if !sealed.is_empty() {
        sqlx::query(
            "INSERT INTO platform_setting_secrets
               (id, created_at, updated_at, key, scope, version, field, ciphertext)
             SELECT x.id::uuid, $1, $1, $2, $3, $4, x.field, x.ciphertext
               FROM jsonb_to_recordset($5::jsonb) AS x(
                    id text, field text, ciphertext text)
             ON CONFLICT (key, scope, version, field) DO UPDATE SET ciphertext = EXCLUDED.ciphertext,
                                                                   updated_at = EXCLUDED.updated_at",
        )
        .bind(now)
        .bind(key)
        .bind(scope)
        .bind(version)
        .bind(Value::Array(sealed))
        .execute(&mut *connection)
        .await
        .map_err(database_error)?;
    }
    Ok(())
}

/* ----------------------------------------------------------------------------------- dates */

/// `new Date(value)` for a stored value. Returns the naive UTC instant the `timestamp(3)` columns
/// hold, plus whether the text was understood at all.
#[must_use]
pub fn parse_js_date(value: &str) -> Option<NaiveDateTime> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value.trim()) {
        return Some(parsed.naive_utc());
    }
    let text = value.trim();
    for pattern in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
    ] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(text, pattern) {
            return Some(parsed);
        }
    }
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
}

/* ------------------------------------------------------------------------------ PUT /settings */

/// The parsed entry of `PUT /settings`.
#[derive(Debug, Clone)]
pub struct SettingEntry {
    pub key: String,
    pub value_json: Map<String, Value>,
    pub effective_from: Option<String>,
}

/// The parsed body of `PUT /settings`.
#[derive(Debug, Clone)]
pub struct PutSettingsBody {
    pub settings: Vec<SettingEntry>,
    pub checklist: Vec<String>,
    pub reason: Option<String>,
}

/// Parse `PUT /settings` (`admin.ts:20586-20605`).
pub fn parse_put_settings(body: &Value) -> Result<PutSettingsBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = required_object(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(&map, &["settings", "checklist", "reason"], &mut issues);
    let checklist = checklist_field(&map, SETTINGS_CHECKLIST, &mut issues);
    let reason = match map.get("reason") {
        None => None,
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            if check_len(&mut issues, "reason", trimmed, Some(3), Some(500)) {
                Some(trimmed.to_owned())
            } else {
                None
            }
        }
        Some(other) => {
            issues.at(
                &["reason"],
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(other)
                ),
            );
            None
        }
    };
    let mut settings = Vec::new();
    match map.get("settings") {
        Some(Value::Array(entries)) => {
            if entries.is_empty() {
                issues.at(
                    &["settings"],
                    "too_small",
                    "Too small: expected array to have >=1 items",
                );
            }
            if entries.len() > 50 {
                issues.at(
                    &["settings"],
                    "too_big",
                    "Too big: expected array to have <=50 items",
                );
            }
            for (index, entry) in entries.iter().enumerate() {
                let path = index.to_string();
                let Some(entry) = entry.as_object() else {
                    issues.at(
                        &["settings", path.as_str()],
                        "invalid_type",
                        format!(
                            "Invalid input: expected object, received {}",
                            json_type(entry)
                        ),
                    );
                    continue;
                };
                reject_unknown(entry, &["key", "valueJson", "effectiveFrom"], &mut issues);
                let key = required_string(entry, "key", &mut issues);
                if let Some(key) = &key {
                    if !check_len(&mut issues, "key", key, Some(1), Some(120)) {
                        continue;
                    }
                }
                let value_json = match entry.get("valueJson") {
                    Some(Value::Object(value)) => {
                        let mut valid = true;
                        for name in value.keys() {
                            if js_len(name) > 64 {
                                issues.at(
                                    &["settings", path.as_str(), "valueJson", name.as_str()],
                                    "too_big",
                                    "Too big: expected string to have <=64 characters",
                                );
                                valid = false;
                            }
                        }
                        valid.then(|| value.clone())
                    }
                    Some(other) => {
                        issues.at(
                            &["settings", path.as_str(), "valueJson"],
                            "invalid_type",
                            format!(
                                "Invalid input: expected record, received {}",
                                json_type(other)
                            ),
                        );
                        None
                    }
                    None => {
                        issues.at(
                            &["settings", path.as_str(), "valueJson"],
                            "invalid_type",
                            "Invalid input: expected record, received undefined",
                        );
                        None
                    }
                };
                let effective_from = optional_string(entry, "effectiveFrom", &mut issues);
                if let Some(value) = &effective_from {
                    if js_len(value) > 64 {
                        issues.at(
                            &["settings", path.as_str(), "effectiveFrom"],
                            "too_big",
                            "Too big: expected string to have <=64 characters",
                        );
                        continue;
                    }
                }
                if let (Some(key), Some(value_json)) = (key, value_json) {
                    settings.push(SettingEntry {
                        key,
                        value_json,
                        effective_from,
                    });
                }
            }
        }
        Some(other) => {
            issues.at(
                &["settings"],
                "invalid_type",
                format!(
                    "Invalid input: expected array, received {}",
                    json_type(other)
                ),
            );
        }
        None => {
            issues.at(
                &["settings"],
                "invalid_type",
                "Invalid input: expected array, received undefined",
            );
        }
    }
    issues.finish()?;
    Ok(PutSettingsBody {
        settings,
        checklist: checklist.unwrap_or_default(),
        reason,
    })
}

/// `PUT /internal/admin/settings` (`admin.ts:20582`).
pub fn put_settings<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let parsed = parse_put_settings(&body)?;
        let actor = audit_actor(principal, request)?;
        let written = settings_transaction(state, &parsed).await?;
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        let entity_id = written
            .first()
            .map(|(key, _)| key.clone())
            .unwrap_or_else(|| "settings".to_owned());
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "PLATFORM_SETTINGS_UPDATED",
            "PLATFORM_SETTING",
            &entity_id,
            json!({}),
            json!({
                "settings": written
                    .iter()
                    .map(|(key, version)| json!({ "key": key, "version": version }))
                    .collect::<Vec<_>>(),
                "checklist": parsed.checklist,
                "reason": parsed.reason,
            }),
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        Ok(json_ok(&json!({
            "settings": written
                .iter()
                .map(|(key, version)| json!({ "key": key, "version": version }))
                .collect::<Vec<_>>(),
        })))
    })
}

pub(crate) async fn settings_transaction(
    state: &AppState,
    parsed: &PutSettingsBody,
) -> Result<Vec<(String, i32)>, ApiError> {
    let now = Utc::now();
    let sealer = settings_vault(state);
    let mut tx = state.pools.main.begin().await.map_err(database_error)?;
    // One query for every key's latest version, one insert for the whole batch (a settings save
    // can carry many keys), then the per-key secret carry-over.
    let keys: Vec<String> = parsed
        .settings
        .iter()
        .map(|entry| entry.key.clone())
        .collect();
    let latest_versions: std::collections::HashMap<String, i32> = if keys.is_empty() {
        std::collections::HashMap::new()
    } else {
        sqlx::query_as::<_, (String, i32)>(
            "SELECT key, max(version) FROM platform_settings
              WHERE key = ANY($1) AND scope = 'PLATFORM'
              GROUP BY key",
        )
        .bind(&keys)
        .fetch_all(&mut *tx)
        .await
        .map_err(database_error)?
        .into_iter()
        .collect()
    };
    let mut written = Vec::with_capacity(parsed.settings.len());
    let mut rows: Vec<Value> = Vec::with_capacity(parsed.settings.len());
    let mut extracted_by_key: Vec<(String, i32, Option<i32>, ExtractedSecrets)> =
        Vec::with_capacity(parsed.settings.len());
    for entry in &parsed.settings {
        let latest = latest_versions.get(&entry.key).copied();
        let version = latest.unwrap_or(0) + 1;
        let effective_from = match &entry.effective_from {
            None => now.naive_utc(),
            Some(raw) => parse_js_date(raw).ok_or_else(ApiError::server_error)?,
        };
        let extracted = extract_setting_secrets(&entry.key, &entry.value_json);
        rows.push(json!({
            "id": Uuid::now_v7().to_string(),
            "key": entry.key,
            "value_json": Value::Object(extracted.value_json.clone()),
            "version": version,
            "effective_from": effective_from,
        }));
        written.push((entry.key.clone(), version));
        extracted_by_key.push((entry.key.clone(), version, latest, extracted));
    }
    if !rows.is_empty() {
        sqlx::query(
            "INSERT INTO platform_settings
               (id, created_at, updated_at, key, scope, value_json, version, source, effective_from)
             SELECT x.id::uuid, $1, $1, x.key, 'PLATFORM', x.value_json, x.version, 'ADMIN',
                    x.effective_from
               FROM jsonb_to_recordset($2::jsonb) AS x(
                    id text, key text, value_json jsonb, version integer,
                    effective_from timestamp)",
        )
        .bind(now.naive_utc())
        .bind(Value::Array(rows))
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
    }
    for (key, version, latest, extracted) in &extracted_by_key {
        persist_setting_secrets(
            &mut tx, &sealer, key, "PLATFORM", *version, *latest, extracted,
        )
        .await?;
    }
    tx.commit().await.map_err(database_error)?;
    // The worker notification pipeline caches the communication snapshot for up to 30 s;
    // an admin write in this same process invalidates it immediately (Campaign v2 R3 review).
    pg_workers::lifecycle_workers::notification::reset_communication_config_cache();
    Ok(written)
}

/* --------------------------------------------------------------- PUT /settings/checkout-support */

/// The FAQ item of the checkout support configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutFaqItem {
    pub q_ar: String,
    pub a_ar: String,
    pub q_en: String,
    pub a_en: String,
}

/// The parsed checkout support value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutSupportValue {
    pub enabled: bool,
    pub show_platform_contact: bool,
    pub show_merchant_contact: bool,
    pub support_phone: Option<String>,
    pub support_whatsapp: Option<String>,
    pub support_email: Option<String>,
    pub working_hours_ar: Option<String>,
    pub working_hours_en: Option<String>,
    pub faq_items: Vec<CheckoutFaqItem>,
}

impl CheckoutSupportValue {
    /// The zod output object, in schema order.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("enabled".to_owned(), Value::Bool(self.enabled));
        map.insert(
            "show_platform_contact".to_owned(),
            Value::Bool(self.show_platform_contact),
        );
        map.insert(
            "show_merchant_contact".to_owned(),
            Value::Bool(self.show_merchant_contact),
        );
        if let Some(value) = &self.support_phone {
            map.insert("support_phone".to_owned(), Value::String(value.clone()));
        }
        if let Some(value) = &self.support_whatsapp {
            map.insert("support_whatsapp".to_owned(), Value::String(value.clone()));
        }
        if let Some(value) = &self.support_email {
            map.insert("support_email".to_owned(), Value::String(value.clone()));
        }
        if let Some(value) = &self.working_hours_ar {
            map.insert("working_hours_ar".to_owned(), Value::String(value.clone()));
        }
        if let Some(value) = &self.working_hours_en {
            map.insert("working_hours_en".to_owned(), Value::String(value.clone()));
        }
        map.insert(
            "faq_items".to_owned(),
            Value::Array(
                self.faq_items
                    .iter()
                    .map(|item| {
                        json!({
                            "q_ar": item.q_ar,
                            "a_ar": item.a_ar,
                            "q_en": item.q_en,
                            "a_en": item.a_en,
                        })
                    })
                    .collect(),
            ),
        );
        Value::Object(map)
    }
}

/// `checkoutSupportSchema`.
#[allow(clippy::too_many_arguments)]
pub fn parse_checkout_support(value: &Value, issues: &mut Issues) -> Option<CheckoutSupportValue> {
    let Some(map) = value.as_object() else {
        issues.at(
            &[],
            "invalid_type",
            format!(
                "Invalid input: expected object, received {}",
                json_type(value)
            ),
        );
        return None;
    };
    let mut scoped = Issues::default();
    reject_unknown(
        map,
        &[
            "enabled",
            "show_platform_contact",
            "show_merchant_contact",
            "support_phone",
            "support_whatsapp",
            "support_email",
            "working_hours_ar",
            "working_hours_en",
            "faq_items",
        ],
        &mut scoped,
    );
    let enabled = required_bool(map, "enabled", &mut scoped);
    let show_platform_contact = bool_with_default(map, "show_platform_contact", true, &mut scoped);
    let show_merchant_contact = bool_with_default(map, "show_merchant_contact", true, &mut scoped);
    let support_phone = trimmed_optional(map, "support_phone", 40, &mut scoped);
    let support_whatsapp = trimmed_optional(map, "support_whatsapp", 40, &mut scoped);
    let support_email = trimmed_optional(map, "support_email", 160, &mut scoped);
    let working_hours_ar = optional_string(map, "working_hours_ar", &mut scoped);
    let working_hours_en = optional_string(map, "working_hours_en", &mut scoped);
    if let Some(value) = &working_hours_ar {
        check_len(&mut scoped, "working_hours_ar", value, None, Some(300));
    }
    if let Some(value) = &working_hours_en {
        check_len(&mut scoped, "working_hours_en", value, None, Some(300));
    }
    let faq_items = match map.get("faq_items") {
        None => Some(Vec::new()),
        Some(Value::Array(items)) => {
            if items.len() > 50 {
                scoped.at(
                    &["faq_items"],
                    "too_big",
                    "Too big: expected array to have <=50 items",
                );
                None
            } else {
                let mut out = Vec::new();
                for (index, item) in items.iter().enumerate() {
                    let path = index.to_string();
                    let Some(item) = item.as_object() else {
                        scoped.at(
                            &["faq_items", path.as_str()],
                            "invalid_type",
                            format!(
                                "Invalid input: expected object, received {}",
                                json_type(item)
                            ),
                        );
                        continue;
                    };
                    reject_unknown(item, &["q_ar", "a_ar", "q_en", "a_en"], &mut scoped);
                    let q_ar = optional_string(item, "q_ar", &mut scoped);
                    let a_ar = optional_string(item, "a_ar", &mut scoped);
                    let q_en = optional_string(item, "q_en", &mut scoped);
                    let a_en = optional_string(item, "a_en", &mut scoped);
                    for (name, value, max) in [
                        ("q_ar", &q_ar, 1000usize),
                        ("a_ar", &a_ar, 4000),
                        ("q_en", &q_en, 1000),
                        ("a_en", &a_en, 4000),
                    ] {
                        match value {
                            Some(value) => {
                                check_len(&mut scoped, name, value, None, Some(max));
                            }
                            None => scoped.at(
                                &["faq_items", path.as_str(), name],
                                "invalid_type",
                                "Invalid input: expected string, received undefined",
                            ),
                        }
                    }
                    if let (Some(q_ar), Some(a_ar), Some(q_en), Some(a_en)) =
                        (q_ar, a_ar, q_en, a_en)
                    {
                        out.push(CheckoutFaqItem {
                            q_ar,
                            a_ar,
                            q_en,
                            a_en,
                        });
                    }
                }
                Some(out)
            }
        }
        Some(other) => {
            scoped.at(
                &["faq_items"],
                "invalid_type",
                format!(
                    "Invalid input: expected array, received {}",
                    json_type(other)
                ),
            );
            None
        }
    };
    if scoped.has_any() {
        prefix_issue_paths(&mut scoped.items, &["value"]);
        issues.items.extend(scoped.items);
        return None;
    }
    Some(CheckoutSupportValue {
        enabled: enabled?,
        show_platform_contact: show_platform_contact?,
        show_merchant_contact: show_merchant_contact?,
        support_phone,
        support_whatsapp,
        support_email,
        working_hours_ar,
        working_hours_en,
        faq_items: faq_items?,
    })
}

/// Prepend a path prefix to every issue (`["enabled"]` -> `["value","enabled"]`).
fn prefix_issue_paths(items: &mut [Value], prefix: &[&str]) {
    for issue in items.iter_mut() {
        let Some(object) = issue.as_object_mut() else {
            continue;
        };
        let existing = object
            .get("path")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut path: Vec<Value> = prefix
            .iter()
            .map(|segment| Value::String((*segment).to_owned()))
            .collect();
        path.extend(existing);
        object.insert("path".to_owned(), Value::Array(path));
    }
}

fn trimmed_optional(
    map: &Map<String, Value>,
    name: &str,
    max: usize,
    issues: &mut Issues,
) -> Option<String> {
    let value = optional_string(map, name, issues)?;
    let trimmed = value.trim().to_owned();
    if !check_len(issues, name, &trimmed, None, Some(max)) {
        return None;
    }
    Some(trimmed)
}

/// The parsed `PUT /settings/checkout-support` body.
#[derive(Debug, Clone)]
pub struct PutCheckoutSupportBody {
    pub value: CheckoutSupportValue,
    pub checklist: Vec<String>,
}

pub fn parse_put_checkout_support(body: &Value) -> Result<PutCheckoutSupportBody, ApiError> {
    let map = body_object(body);
    let mut issues = Issues::default();
    reject_unknown(&map, &["value", "checklist"], &mut issues);
    let checklist = checklist_field(&map, CHECKOUT_SUPPORT_CHECKLIST, &mut issues);
    let value = match map.get("value") {
        Some(value) => parse_checkout_support(value, &mut issues),
        None => {
            issues.at(
                &["value"],
                "invalid_type",
                "Invalid input: expected object, received undefined",
            );
            None
        }
    };
    issues.finish()?;
    Ok(PutCheckoutSupportBody {
        value: value.ok_or_else(ApiError::server_error)?,
        checklist: checklist.unwrap_or_default(),
    })
}

/// `PUT /internal/admin/settings/checkout-support` (`admin.ts:19887`).
pub fn put_checkout_support<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let parsed = parse_put_checkout_support(&body)?;
        let actor = audit_actor(principal, request)?;
        let value = parsed.value.to_json();
        let now = Utc::now();
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        let existing = sqlx::query(
            "SELECT scope, version, value_json FROM platform_settings
              WHERE key = $1 ORDER BY version DESC LIMIT 1",
        )
        .bind(CHECKOUT_SUPPORT_KEY)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let (scope, version, before_value) = match &existing {
            Some(row) => {
                let scope: String = row.try_get("scope").map_err(database_error)?;
                let version: i32 = row.try_get("version").map_err(database_error)?;
                let value: Value = row.try_get("value_json").map_err(database_error)?;
                (scope, version + 1, value)
            }
            None => ("PLATFORM".to_owned(), 1, Value::Null),
        };
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO platform_settings
               (id, created_at, updated_at, key, scope, value_json, version, source, effective_from)
             VALUES ($1::uuid, $2, $3, $4, $5, $6::jsonb, $7, 'ADMIN', $8)",
        )
        .bind(id)
        .bind(now.naive_utc())
        .bind(now.naive_utc())
        .bind(CHECKOUT_SUPPORT_KEY)
        .bind(&scope)
        .bind(&value)
        .bind(version)
        .bind(now.naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "CHECKOUT_SUPPORT_UPDATED",
            "PLATFORM_SETTING",
            &id.to_string(),
            before_value,
            value.clone(),
        )
        .await?;
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "CHECKOUT_SUPPORT_EDIT_CHECKLIST",
            "PLATFORM_SETTING",
            &id.to_string(),
            json!({}),
            json!({ "version": version, "checklist": parsed.checklist }),
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        Ok(json_ok(&json!({
            "key": CHECKOUT_SUPPORT_KEY,
            "value": value,
            "version": version,
        })))
    })
}

/* ------------------------------------------------------------------- communication configuration */

/// The merged e-mail configuration (`mergedEmail`), including the decrypted secret.
#[derive(Debug, Clone, Default)]
pub struct EmailConfig {
    pub enabled: bool,
    pub from_email: String,
    pub from_name: String,
    pub reply_to: String,
    pub host: String,
    pub port: u16,
    pub security: String,
    pub username: String,
    pub password: String,
    pub timeout_ms: u64,
    pub allow_insecure: bool,
    pub configured: bool,
}

/// The merged SMS configuration (`mergedSms`), including the decrypted secret.
#[derive(Debug, Clone, Default)]
pub struct SmsConfig {
    pub enabled: bool,
    pub webhook_url: String,
    pub webhook_secret: String,
    pub sender_id: String,
    pub timeout_ms: u64,
    pub configured: bool,
}

fn env_text(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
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

fn env_number(key: &str, fallback: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .map_or(fallback, |value| value as u64)
}

fn field_text(object: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(Value::String(value)) = object.get(*key) {
            if !value.trim().is_empty() {
                return Some(value.trim().to_owned());
            }
        }
    }
    None
}

fn first_text(values: impl IntoIterator<Item = Option<String>>) -> String {
    for value in values.into_iter().flatten() {
        let trimmed = value.trim().to_owned();
        if !trimmed.is_empty() {
            return trimmed;
        }
    }
    String::new()
}

pub(crate) struct CommunicationRows {
    email: Map<String, Value>,
    sms: Map<String, Value>,
    email_secret: String,
    sms_secret: String,
}

/// Load the latest `communication.email`/`communication.sms` rows and decrypt their secrets with
/// the process Vault (`getCommunicationConfiguration(db, {force:true})` without the cache).
async fn load_communication_rows(state: &AppState) -> Result<CommunicationRows, ApiError> {
    let keys = vec![COMMUNICATION_EMAIL.to_owned(), COMMUNICATION_SMS.to_owned()];
    let rows = sqlx::query(
        "SELECT key, version, value_json FROM platform_settings
          WHERE scope = 'PLATFORM' AND key = ANY($1::text[])
          ORDER BY key ASC, version DESC",
    )
    .bind(&keys)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let mut latest: BTreeMap<String, (i32, Map<String, Value>)> = BTreeMap::new();
    for row in &rows {
        let key: String = row.try_get("key").map_err(database_error)?;
        let version: i32 = row.try_get("version").map_err(database_error)?;
        let value: Value = row.try_get("value_json").map_err(database_error)?;
        match latest.get(&key) {
            Some((seen, _)) if *seen >= version => continue,
            _ => {}
        }
        let object = match value {
            Value::Object(object) => object,
            _ => Map::new(),
        };
        latest.insert(key, (version, object));
    }
    let secrets = sqlx::query(
        "SELECT key, version, field, ciphertext FROM platform_setting_secrets
          WHERE scope = 'PLATFORM' AND key = ANY($1::text[])
          ORDER BY version DESC",
    )
    .bind(&keys)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let vault = vault();
    let mut email_secret = String::new();
    let mut sms_secret = String::new();
    for row in &secrets {
        let key: String = row.try_get("key").map_err(database_error)?;
        let version: i32 = row.try_get("version").map_err(database_error)?;
        let Some((latest_version, _)) = latest.get(&key) else {
            continue;
        };
        if *latest_version != version {
            continue;
        }
        let field: String = row.try_get("field").map_err(database_error)?;
        let ciphertext: String = row.try_get("ciphertext").map_err(database_error)?;
        let Ok(plaintext) = vault.decrypt_secret(&ciphertext) else {
            continue;
        };
        match (key.as_str(), field.as_str()) {
            (COMMUNICATION_EMAIL, "smtpPassword") if email_secret.is_empty() => {
                email_secret = plaintext;
            }
            (COMMUNICATION_SMS, "webhookSecret") if sms_secret.is_empty() => {
                sms_secret = plaintext;
            }
            _ => {}
        }
    }
    Ok(CommunicationRows {
        email: latest
            .get(COMMUNICATION_EMAIL)
            .map(|(_, object)| object.clone())
            .unwrap_or_default(),
        sms: latest
            .get(COMMUNICATION_SMS)
            .map(|(_, object)| object.clone())
            .unwrap_or_default(),
        email_secret,
        sms_secret,
    })
}

/// `mergedEmail` with the TS environment-first quirks (`SMTP_PORT`/`SMTP_TIMEOUT_MS` always win,
/// `COMMUNICATION_EMAIL_ENABLED` gates `enabled`/`configured`).
#[must_use]
pub(crate) fn merged_email(rows: &CommunicationRows) -> EmailConfig {
    let object = &rows.email;
    let admin_disabled = object.get("enabled") == Some(&Value::Bool(false));
    let host = first_text([
        field_text(object, &["smtpHost", "host"]),
        env_text("SMTP_HOST"),
    ]);
    let from_email = first_text([
        field_text(object, &["fromEmail", "from"]),
        env_text("SMTP_FROM_EMAIL"),
    ]);
    let security_raw = first_text([
        field_text(object, &["smtpSecurity", "security"]),
        env_text("SMTP_SECURITY"),
    ])
    .to_ascii_uppercase();
    let security = if security_raw == "TLS" || security_raw == "NONE" {
        security_raw
    } else {
        "STARTTLS".to_owned()
    };
    let username = first_text([
        field_text(object, &["smtpUsername", "user", "username"]),
        env_text("SMTP_USER"),
    ]);
    let password = if rows.email_secret.is_empty() {
        env_text("SMTP_PASSWORD").unwrap_or_default()
    } else {
        rows.email_secret.clone()
    };
    let mut missing = Vec::new();
    if host.is_empty() {
        missing.push("smtpHost");
    }
    if !email_like(&from_email) {
        missing.push("fromEmail");
    }
    if !username.is_empty() && password.is_empty() {
        missing.push("smtpPassword");
    }
    let enabled = !admin_disabled && env_bool("COMMUNICATION_EMAIL_ENABLED", false);
    EmailConfig {
        enabled,
        from_email,
        from_name: first_text([
            field_text(object, &["fromName"]),
            env_text("SMTP_FROM_NAME"),
            Some("Payment Gateway".to_owned()),
        ]),
        reply_to: first_text([field_text(object, &["replyTo"]), env_text("SMTP_REPLY_TO")]),
        host,
        port: u16::try_from(env_number("SMTP_PORT", 587)).unwrap_or(587),
        security,
        username,
        password,
        timeout_ms: env_number("SMTP_TIMEOUT_MS", 10_000),
        allow_insecure: env_bool("SMTP_ALLOW_INSECURE", false),
        configured: !admin_disabled && missing.is_empty() && enabled,
    }
}

/// `mergedSms`.
#[must_use]
pub(crate) fn merged_sms(rows: &CommunicationRows) -> SmsConfig {
    let object = &rows.sms;
    let admin_disabled = object.get("enabled") == Some(&Value::Bool(false));
    let webhook_url = first_text([
        field_text(object, &["webhookUrl", "url"]),
        env_text("SMS_WEBHOOK_URL"),
    ]);
    let webhook_secret = if rows.sms_secret.is_empty() {
        env_text("SMS_WEBHOOK_SECRET").unwrap_or_default()
    } else {
        rows.sms_secret.clone()
    };
    let mut missing = Vec::new();
    if webhook_url.is_empty() {
        missing.push("webhookUrl");
    }
    if webhook_secret.is_empty() {
        missing.push("webhookSecret");
    }
    let enabled = !admin_disabled && env_bool("COMMUNICATION_SMS_ENABLED", false);
    SmsConfig {
        enabled,
        webhook_url,
        webhook_secret,
        sender_id: first_text([field_text(object, &["senderId"]), env_text("SMS_SENDER_ID")]),
        timeout_ms: env_number("SMS_TIMEOUT_MS", 10_000),
        configured: !admin_disabled && missing.is_empty() && enabled,
    }
}

/* ------------------------------------------------------------------- communication test delivery */

/// `TestDeliveryResult`.
#[derive(Debug, Clone, Default)]
pub struct TestDelivery {
    pub ok: bool,
    pub provider_message_id: Option<String>,
    pub error: Option<String>,
}

impl TestDelivery {
    #[must_use]
    pub fn failed(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            provider_message_id: None,
            error: Some(error.into()),
        }
    }

    /// The TS response object (`error` omitted on success).
    #[must_use]
    pub fn to_json(&self, channel: &str) -> Value {
        let mut map = Map::new();
        map.insert("ok".to_owned(), Value::Bool(self.ok));
        map.insert("channel".to_owned(), Value::String(channel.to_owned()));
        if let Some(value) = &self.provider_message_id {
            map.insert("providerMessageId".to_owned(), Value::String(value.clone()));
        }
        if let Some(value) = &self.error {
            map.insert("error".to_owned(), Value::String(value.clone()));
        }
        Value::Object(map)
    }
}

/// `recordCommunicationTest`: telemetry only, a failure never fails the route.
async fn record_communication_test(state: &AppState, channel: &str, result: &TestDelivery) {
    let now = Utc::now();
    let status = if result.ok { "PASSED" } else { "FAILED" };
    let error = if result.ok {
        None
    } else {
        Some(
            result
                .error
                .clone()
                .unwrap_or_else(|| "Test failed".to_owned()),
        )
    };
    let _ = sqlx::query(
        "INSERT INTO communication_channel_status
           (channel, created_at, updated_at, last_test_at, last_test_status, last_test_error)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (channel) DO UPDATE SET
           updated_at = EXCLUDED.updated_at,
           last_test_at = EXCLUDED.last_test_at,
           last_test_status = EXCLUDED.last_test_status,
           last_test_error = EXCLUDED.last_test_error",
    )
    .bind(channel)
    .bind(now.naive_utc())
    .bind(now.naive_utc())
    .bind(now)
    .bind(status)
    .bind(error)
    .execute(&state.pools.main)
    .await;
}

/// One SMTP reply: the status code and the text after it.
struct SmtpReply {
    code: u16,
    text: String,
}

/// Read one (possibly multi-line) SMTP reply.
async fn read_smtp_reply(
    stream: &mut tokio::net::TcpStream,
    buffer: &mut Vec<u8>,
) -> Result<SmtpReply, String> {
    use tokio::io::AsyncReadExt;
    loop {
        // A complete reply ends with a line whose fourth byte is a space ("NNN <text>") or that is
        // exactly the three-digit code. A continuation line uses a hyphen ("NNN-...").
        let mut start = 0;
        while let Some(offset) = buffer[start..]
            .windows(2)
            .position(|window| window == b"\r\n")
        {
            let end = start + offset;
            let line = &buffer[start..end];
            let final_line = line.len() >= 4 && line[3] == b' '
                || (line.len() == 3 && line.iter().all(|byte| byte.is_ascii_digit()));
            if final_line {
                let raw = String::from_utf8_lossy(&buffer[start..end]).to_string();
                let code = raw
                    .get(0..3)
                    .and_then(|value| value.parse::<u16>().ok())
                    .ok_or_else(|| "SMTP reply is not understood".to_owned())?;
                let text = raw.get(4..).unwrap_or_default().trim().to_owned();
                buffer.drain(..end + 2);
                return Ok(SmtpReply { code, text });
            }
            start = end + 2;
        }
        if buffer.len() > 65_536 {
            return Err("SMTP reply is too long".to_owned());
        }
        let mut chunk = [0_u8; 1024];
        let read = stream
            .read(&mut chunk)
            .await
            .map_err(|error| format!("SMTP connection failed: {error}"))?;
        if read == 0 {
            return Err("SMTP connection closed".to_owned());
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
}

async fn write_smtp(stream: &mut tokio::net::TcpStream, line: &str) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    stream
        .write_all(line.as_bytes())
        .await
        .map_err(|error| format!("SMTP connection failed: {error}"))?;
    stream
        .flush()
        .await
        .map_err(|error| format!("SMTP connection failed: {error}"))
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        output.push(char::from(ALPHABET[usize::from(first >> 2)]));
        output.push(char::from(
            ALPHABET[usize::from(((first & 0x03) << 4) | (second >> 4))],
        ));
        output.push(if chunk.len() > 1 {
            char::from(ALPHABET[usize::from(((second & 0x0f) << 2) | (third >> 6))])
        } else {
            '='
        });
        output.push(if chunk.len() > 2 {
            char::from(ALPHABET[usize::from(third & 0x3f)])
        } else {
            '='
        });
    }
    output
}

const SMTP_CRLF: &str = "\r\n";

/// The plain-SMTP delivery of one test message (`SmtpEmailTransport.deliver` with
/// `SMTP_SECURITY=NONE`).
async fn deliver_test_email(config: &EmailConfig, to: &str) -> TestDelivery {
    if !config.configured {
        return TestDelivery::failed("CHANNEL_NOT_CONFIGURED: e-mail");
    }
    if !has_real_email(to) {
        return TestDelivery::failed("RECIPIENT_ADDRESS_MISSING");
    }
    if config.security != "NONE" {
        return TestDelivery::failed("SMTP_TLS_TRANSPORT_UNAVAILABLE");
    }
    let timeout = std::time::Duration::from_millis(config.timeout_ms.max(1_000));
    let connect = tokio::time::timeout(
        timeout,
        tokio::net::TcpStream::connect((config.host.as_str(), config.port)),
    )
    .await;
    let mut stream = match connect {
        Ok(Ok(stream)) => stream,
        Ok(Err(error)) => {
            return TestDelivery::failed(format!("SMTP delivery failed: {error}"));
        }
        Err(_) => {
            return TestDelivery::failed(format!(
                "SMTP delivery failed: timed out after {}ms",
                config.timeout_ms
            ))
        }
    };
    let result = tokio::time::timeout(timeout, smtp_conversation(&mut stream, config, to)).await;
    match result {
        Err(_) => TestDelivery::failed(format!(
            "SMTP delivery failed: timed out after {}ms",
            config.timeout_ms
        )),
        Ok(Ok(message_id)) => TestDelivery {
            ok: true,
            provider_message_id: Some(message_id),
            error: None,
        },
        Ok(Err(error)) => {
            let mut message = error.replace(['\r', '\n'], " ");
            if !config.password.is_empty() {
                message = message.replace(&config.password, "***");
            }
            TestDelivery::failed(message.chars().take(300).collect::<String>())
        }
    }
}

async fn smtp_conversation(
    stream: &mut tokio::net::TcpStream,
    config: &EmailConfig,
    to: &str,
) -> Result<String, String> {
    let mut buffer = Vec::new();
    let greeting = read_smtp_reply(stream, &mut buffer).await?;
    if greeting.code != 220 {
        return Err(format!("SMTP greeting refused: {}", greeting.text));
    }
    let hostname = "payment-gateway.local";
    write_smtp(stream, &format!("EHLO {hostname}{SMTP_CRLF}")).await?;
    let ehlo = read_smtp_reply(stream, &mut buffer).await?;
    if ehlo.code != 250 {
        return Err(format!(
            "SMTP delivery failed: EHLO refused ({})",
            ehlo.text
        ));
    }
    if !config.username.is_empty() {
        write_smtp(stream, &format!("AUTH LOGIN{SMTP_CRLF}")).await?;
        let auth = read_smtp_reply(stream, &mut buffer).await?;
        if auth.code != 334 {
            return Err(format!(
                "SMTP delivery failed: AUTH refused ({})",
                auth.text
            ));
        }
        write_smtp(
            stream,
            &format!("{}{SMTP_CRLF}", base64_encode(config.username.as_bytes())),
        )
        .await?;
        let user = read_smtp_reply(stream, &mut buffer).await?;
        if user.code != 334 {
            return Err(format!(
                "SMTP delivery failed: authentication refused ({})",
                user.text
            ));
        }
        write_smtp(
            stream,
            &format!("{}{SMTP_CRLF}", base64_encode(config.password.as_bytes())),
        )
        .await?;
        let pass = read_smtp_reply(stream, &mut buffer).await?;
        if pass.code != 235 {
            return Err(format!(
                "SMTP delivery failed: authentication refused ({})",
                pass.text
            ));
        }
    }
    let from = format_from_address(config);
    write_smtp(
        stream,
        &format!("MAIL FROM:<{}>{SMTP_CRLF}", config.from_email),
    )
    .await?;
    let mail = read_smtp_reply(stream, &mut buffer).await?;
    if mail.code != 250 {
        return Err(format!(
            "SMTP delivery failed: sender refused ({})",
            mail.text
        ));
    }
    write_smtp(stream, &format!("RCPT TO:<{to}>{SMTP_CRLF}")).await?;
    let rcpt = read_smtp_reply(stream, &mut buffer).await?;
    if rcpt.code != 250 && rcpt.code != 251 {
        return Err(format!(
            "SMTP delivery failed: recipient refused ({})",
            rcpt.text
        ));
    }
    write_smtp(stream, &format!("DATA{SMTP_CRLF}")).await?;
    let data = read_smtp_reply(stream, &mut buffer).await?;
    if data.code != 354 {
        return Err(format!(
            "SMTP delivery failed: DATA refused ({})",
            data.text
        ));
    }
    let message_id = format!("<{}@payment-gateway.local>", Uuid::new_v4());
    let subject = "Payment Gateway communication test";
    let body = "This is a test message from the Payment Gateway. If you received it, email delivery is configured correctly.";
    let mut message = String::new();
    message.push_str(&format!("From: {from}{SMTP_CRLF}"));
    message.push_str(&format!("To: <{to}>{SMTP_CRLF}"));
    if !config.reply_to.is_empty() {
        message.push_str(&format!("Reply-To: <{}>{SMTP_CRLF}", config.reply_to));
    }
    message.push_str(&format!("Subject: {subject}{SMTP_CRLF}"));
    message.push_str(&format!("Message-ID: {message_id}{SMTP_CRLF}"));
    message.push_str("MIME-Version: 1.0\r\n");
    message.push_str("Content-Type: text/plain; charset=utf-8\r\n");
    message.push_str("Content-Transfer-Encoding: 8bit\r\n");
    message.push_str(SMTP_CRLF);
    for line in body.lines() {
        // SMTP dot-stuffing: a line starting with '.' is escaped.
        if line.starts_with('.') {
            message.push('.');
        }
        message.push_str(line);
        message.push_str(SMTP_CRLF);
    }
    message.push_str(&format!(".{SMTP_CRLF}"));
    write_smtp(stream, &message).await?;
    let accepted = read_smtp_reply(stream, &mut buffer).await?;
    if accepted.code != 250 {
        return Err(format!(
            "SMTP delivery failed: message refused ({})",
            accepted.text
        ));
    }
    let _ = write_smtp(stream, &format!("QUIT{SMTP_CRLF}")).await;
    Ok(message_id)
}

/// `formatFromAddress`: `"Name" <addr>` unless the name is empty.
#[must_use]
pub fn format_from_address(config: &EmailConfig) -> String {
    let name: String = config
        .from_name
        .chars()
        .filter(|character| *character != '\r' && *character != '\n' && *character != '"')
        .collect();
    let name = name.trim();
    if name.is_empty() {
        config.from_email.clone()
    } else {
        format!("\"{name}\" <{}>", config.from_email)
    }
}

/// The signed SMS webhook POST (`SmsWebhookTransport.deliver`).
async fn deliver_test_sms(config: &SmsConfig, to: &str) -> TestDelivery {
    if !config.configured {
        return TestDelivery::failed("CHANNEL_NOT_CONFIGURED: SMS");
    }
    if to.is_empty() {
        return TestDelivery::failed("RECIPIENT_ADDRESS_MISSING");
    }
    let notification_id = format!("test-{}", Utc::now().timestamp_millis());
    let event_id = notification_id.clone();
    let body = "Payment Gateway test message. SMS delivery is configured correctly.";
    let payload = SmsPayload::new(
        &notification_id,
        &event_id,
        to,
        &config.sender_id,
        "COMMUNICATION_TEST",
        body,
        pg_domain_comms::NotificationLocale::En,
    );
    let headers = match payload.headers(&config.webhook_secret) {
        Ok(headers) => headers,
        Err(error) => {
            return TestDelivery::failed(format!("SMS_PAYLOAD_FAILED: {error}"));
        }
    };
    let Ok(json) = payload.to_json() else {
        return TestDelivery::failed("SMS_PAYLOAD_FAILED");
    };
    let Ok(client) = build_public_client() else {
        return TestDelivery::failed("SMS provider transport is unavailable");
    };
    let timeout = std::time::Duration::from_millis(config.timeout_ms.max(1_000));
    let mut request = client
        .request(Method::POST, &config.webhook_url)
        .timeout(timeout);
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let response = tokio::time::timeout(timeout, request.send_body(json)).await;
    match response {
        Err(_) => TestDelivery::failed(format!(
            "The SMS provider timed out after {}ms",
            config.timeout_ms
        )),
        Ok(Err(error)) => {
            let _ = error;
            TestDelivery::failed("The SMS provider request failed")
        }
        Ok(Ok(response)) => {
            let status = response.status().as_u16();
            if (200..300).contains(&status) {
                TestDelivery {
                    ok: true,
                    provider_message_id: Some(notification_id),
                    error: None,
                }
            } else {
                TestDelivery::failed(format!("The SMS provider responded with HTTP {status}"))
            }
        }
    }
}

fn build_public_client() -> Result<ntex::client::Client, String> {
    Ok(ntex::client::Client::builder().build(ntex::SharedCfg::default()))
}

/* ------------------------------------------------------------------- test-email / test-sms */

fn parse_test_email(body: &Value) -> Result<String, ApiError> {
    let map = body_object(body);
    let mut issues = Issues::default();
    reject_unknown(&map, &["to"], &mut issues);
    let to = required_string(&map, "to", &mut issues);
    if let Some(value) = &to {
        if !email_like(value) {
            issues.at(&["to"], "invalid_format", "Invalid email address");
        }
    }
    issues.finish()?;
    to.ok_or_else(ApiError::server_error)
}

fn parse_test_sms(body: &Value) -> Result<String, ApiError> {
    let map = body_object(body);
    let mut issues = Issues::default();
    reject_unknown(&map, &["to"], &mut issues);
    let to = required_string(&map, "to", &mut issues);
    if let Some(value) = &to {
        check_len(&mut issues, "to", value, Some(6), Some(32));
    }
    issues.finish()?;
    to.ok_or_else(ApiError::server_error)
}

/// `POST /internal/admin/settings/communication/test-email` (`admin.ts:20251`).
pub fn test_email<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let to = parse_test_email(&body)?;
        let actor = audit_actor(principal, request)?;
        let rows = load_communication_rows(state).await?;
        let config = merged_email(&rows);
        let result = deliver_test_email(&config, &to).await;
        record_communication_test(state, "EMAIL", &result).await;
        let to_masked = mask_email(&to);
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "COMMUNICATION_EMAIL_TESTED",
            "PLATFORM_SETTING",
            COMMUNICATION_EMAIL,
            json!({}),
            json!({ "ok": result.ok, "toMasked": to_masked }),
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        if !result.ok {
            return Err(ApiError::new(
                422,
                "COMMUNICATION_TEST_FAILED",
                result
                    .error
                    .clone()
                    .unwrap_or_else(|| "The test email could not be sent".to_owned()),
            ));
        }
        Ok(json_ok(&result.to_json("EMAIL")))
    })
}

/// `POST /internal/admin/settings/communication/test-sms` (`admin.ts:20273`).
pub fn test_sms<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let to = parse_test_sms(&body)?;
        let actor = audit_actor(principal, request)?;
        let rows = load_communication_rows(state).await?;
        let config = merged_sms(&rows);
        let result = deliver_test_sms(&config, &to).await;
        record_communication_test(state, "SMS", &result).await;
        let last_four: String = to
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let to_masked = format!("*******{last_four}");
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "COMMUNICATION_SMS_TESTED",
            "PLATFORM_SETTING",
            COMMUNICATION_SMS,
            json!({}),
            json!({ "ok": result.ok, "toMasked": to_masked }),
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        if !result.ok {
            return Err(ApiError::new(
                422,
                "COMMUNICATION_TEST_FAILED",
                result
                    .error
                    .clone()
                    .unwrap_or_else(|| "The test SMS could not be sent".to_owned()),
            ));
        }
        Ok(json_ok(&result.to_json("SMS")))
    })
}

/* ------------------------------------------------------------------------------ restore preview */

/// One preview entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestorePreviewEntry {
    pub index: usize,
    pub key: String,
    pub scope: String,
    pub status: &'static str,
    pub reason: Option<String>,
    pub current_version: Option<i32>,
    pub next_version: Option<i32>,
    pub current_value: Option<Value>,
    pub backup_value: Option<Value>,
    pub effective_from: Option<String>,
}

impl RestorePreviewEntry {
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("index".to_owned(), Value::from(self.index));
        map.insert("key".to_owned(), Value::String(self.key.clone()));
        map.insert("scope".to_owned(), Value::String(self.scope.clone()));
        map.insert("status".to_owned(), Value::String(self.status.to_owned()));
        if let Some(reason) = &self.reason {
            map.insert("reason".to_owned(), Value::String(reason.clone()));
            return Value::Object(map);
        }
        map.insert(
            "currentVersion".to_owned(),
            self.current_version.map_or(Value::Null, Value::from),
        );
        map.insert(
            "nextVersion".to_owned(),
            self.next_version.map_or(Value::Null, Value::from),
        );
        map.insert(
            "currentValue".to_owned(),
            self.current_value.clone().unwrap_or(Value::Null),
        );
        map.insert(
            "backupValue".to_owned(),
            self.backup_value.clone().unwrap_or(Value::Null),
        );
        map.insert(
            "effectiveFrom".to_owned(),
            self.effective_from
                .clone()
                .map_or(Value::Null, Value::String),
        );
        Value::Object(map)
    }
}

/// The latest stored setting of one `scope:key`.
#[derive(Debug, Clone)]
pub struct LatestSetting {
    pub version: i32,
    pub value_json: Value,
}

/// `buildRestorePreview` (the pure half of `admin.ts:20295`).
#[must_use]
pub fn build_restore_preview(
    source: &[Value],
    latest: &BTreeMap<String, LatestSetting>,
) -> (Vec<RestorePreviewEntry>, BTreeMap<String, i64>, Vec<String>) {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut entries = Vec::with_capacity(source.len());
    for (index, raw) in source.iter().enumerate() {
        let Some(source_entry) = raw.as_object() else {
            entries.push(RestorePreviewEntry {
                index,
                key: String::new(),
                scope: "PLATFORM".to_owned(),
                status: "INVALID",
                reason: Some("Entry must be an object".to_owned()),
                current_version: None,
                next_version: None,
                current_value: None,
                backup_value: None,
                effective_from: None,
            });
            continue;
        };
        let key = source_entry
            .get("key")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_owned();
        let scope = match source_entry.get("scope").and_then(Value::as_str) {
            Some(value) if !value.trim().is_empty() => value.trim().to_ascii_uppercase(),
            _ => "PLATFORM".to_owned(),
        };
        let invalid = |reason: &str| RestorePreviewEntry {
            index,
            key: key.clone(),
            scope: scope.clone(),
            status: "INVALID",
            reason: Some(reason.to_owned()),
            current_version: None,
            next_version: None,
            current_value: None,
            backup_value: None,
            effective_from: None,
        };
        if key.is_empty() || js_len(&key) > 120 {
            entries.push(invalid("key must be 1-120 characters"));
            continue;
        }
        let Some(value) = source_entry.get("valueJson") else {
            entries.push(invalid("valueJson must be an object"));
            continue;
        };
        if !value.is_object() {
            entries.push(invalid("valueJson must be an object"));
            continue;
        }
        if let Some(effective) = source_entry.get("effectiveFrom") {
            if !effective.is_string() {
                entries.push(invalid("effectiveFrom must be a string"));
                continue;
            }
            if parse_js_date(effective.as_str().unwrap_or_default()).is_none() {
                entries.push(invalid("effectiveFrom is not a valid date"));
                continue;
            }
        }
        let map_key = format!("{scope}:{key}");
        seen.insert(map_key.clone());
        let effective_from = source_entry
            .get("effectiveFrom")
            .and_then(Value::as_str)
            .map(str::to_owned);
        match latest.get(&map_key) {
            Some(current) => {
                let unchanged = current.value_json == *value;
                entries.push(RestorePreviewEntry {
                    index,
                    key,
                    scope,
                    status: if unchanged { "UNCHANGED" } else { "CHANGED" },
                    reason: None,
                    current_version: Some(current.version),
                    next_version: Some(current.version + 1),
                    current_value: Some(current.value_json.clone()),
                    backup_value: Some(value.clone()),
                    effective_from,
                });
            }
            None => entries.push(RestorePreviewEntry {
                index,
                key,
                scope,
                status: "ADDED",
                reason: None,
                current_version: None,
                next_version: Some(1),
                current_value: None,
                backup_value: Some(value.clone()),
                effective_from,
            }),
        }
    }
    let mut summary: BTreeMap<String, i64> = BTreeMap::new();
    summary.insert(
        "backupKeys".to_owned(),
        i64::try_from(source.len()).unwrap_or(i64::MAX),
    );
    for entry in &entries {
        let bucket = match entry.status {
            "ADDED" => "added",
            "CHANGED" => "changed",
            "UNCHANGED" => "unchanged",
            _ => "invalid",
        };
        *summary.entry(bucket.to_owned()).or_insert(0) += 1;
    }
    for bucket in ["added", "changed", "unchanged", "invalid"] {
        summary.entry(bucket.to_owned()).or_insert(0);
    }
    let missing: Vec<String> = latest
        .keys()
        .filter(|key| !seen.contains(*key))
        .cloned()
        .collect();
    summary.insert(
        "missingInBackup".to_owned(),
        i64::try_from(missing.len()).unwrap_or(i64::MAX),
    );
    (entries, summary, missing)
}

async fn load_latest_settings(
    state: &AppState,
) -> Result<BTreeMap<String, LatestSetting>, ApiError> {
    let rows = sqlx::query(
        "SELECT key, scope, version, value_json FROM platform_settings
          ORDER BY key ASC, scope ASC, version DESC",
    )
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let mut latest = BTreeMap::new();
    for row in &rows {
        let key: String = row.try_get("key").map_err(database_error)?;
        let scope: String = row.try_get("scope").map_err(database_error)?;
        let map_key = format!("{scope}:{key}");
        if latest.contains_key(&map_key) {
            continue;
        }
        let version: i32 = row.try_get("version").map_err(database_error)?;
        let value_json: Value = row.try_get("value_json").map_err(database_error)?;
        latest.insert(
            map_key,
            LatestSetting {
                version,
                value_json,
            },
        );
    }
    Ok(latest)
}

/// `POST /internal/admin/settings/restore-preview` (`admin.ts:20295`).
pub fn restore_preview<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let map = body_object(&body);
        let mut issues = Issues::default();
        reject_unknown(&map, &["backup"], &mut issues);
        issues.finish()?;
        let backup = map.get("backup").cloned().unwrap_or(Value::Null);
        let backup = if backup.is_object() {
            backup
        } else {
            Value::Null
        };
        let source: Vec<Value> = backup
            .get("settings")
            .and_then(Value::as_array)
            .map(|entries| entries.iter().take(500).cloned().collect())
            .unwrap_or_default();
        if source.is_empty() {
            return Err(ApiError::new(
                400,
                "EMPTY_SETTINGS_BACKUP",
                "The backup contains no settings",
            ));
        }
        let latest = load_latest_settings(state).await?;
        let (entries, summary, missing) = build_restore_preview(&source, &latest);
        let summary_json = json!({
            "backupKeys": summary.get("backupKeys").copied().unwrap_or(0),
            "added": summary.get("added").copied().unwrap_or(0),
            "changed": summary.get("changed").copied().unwrap_or(0),
            "unchanged": summary.get("unchanged").copied().unwrap_or(0),
            "invalid": summary.get("invalid").copied().unwrap_or(0),
            "missingInBackup": summary.get("missingInBackup").copied().unwrap_or(0),
        });
        let actor = audit_actor(principal, request)?;
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "PLATFORM_SETTINGS_RESTORE_PREVIEWED",
            "PLATFORM_SETTING",
            "restore-preview",
            json!({}),
            summary_json.clone(),
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        Ok(json_ok(&json!({
            "summary": summary_json,
            "entries": entries.iter().map(RestorePreviewEntry::to_json).collect::<Vec<_>>(),
            "missingInBackup": missing,
        })))
    })
}

/* -------------------------------------------------------------------------------- restore apply */

/// One entry of the `restore-apply` body.
#[derive(Debug, Clone)]
pub struct RestoreEntry {
    pub key: String,
    pub scope: String,
    pub value_json: Map<String, Value>,
    pub expected_current_version: i64,
    pub effective_from: Option<String>,
}

/// The parsed `restore-apply` body.
#[derive(Debug, Clone)]
pub struct RestoreApplyBody {
    pub reason: String,
    pub checklist: Vec<String>,
    pub settings: Vec<RestoreEntry>,
}

/// Parse `POST /settings/restore-apply` (`admin.ts:20379-20410`).
pub fn parse_restore_apply(body: &Value) -> Result<RestoreApplyBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = required_object(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(
        &map,
        &["confirm", "reason", "checklist", "backup"],
        &mut issues,
    );
    match map.get("confirm") {
        Some(Value::Bool(true)) => {}
        Some(_) => issues.at(
            &["confirm"],
            "invalid_value",
            "Invalid literal value: expected true",
        ),
        None => issues.at(
            &["confirm"],
            "invalid_type",
            "Invalid input: expected true, received undefined",
        ),
    }
    let reason = reason_field(&map, 3, &mut issues);
    let checklist = checklist_field(&map, RESTORE_CHECKLIST, &mut issues);
    let mut settings = Vec::new();
    match map.get("backup") {
        Some(Value::Object(backup)) => {
            reject_unknown(backup, &["settings"], &mut issues);
            match backup.get("settings") {
                Some(Value::Array(entries)) => {
                    if entries.is_empty() {
                        issues.at(
                            &["backup", "settings"],
                            "too_small",
                            "Too small: expected array to have >=1 items",
                        );
                    }
                    if entries.len() > 100 {
                        issues.at(
                            &["backup", "settings"],
                            "too_big",
                            "Too big: expected array to have <=100 items",
                        );
                    }
                    for (index, entry) in entries.iter().enumerate() {
                        let path = index.to_string();
                        let Some(entry) = entry.as_object() else {
                            issues.at(
                                &["backup", "settings", path.as_str()],
                                "invalid_type",
                                "Invalid input: expected object, received undefined",
                            );
                            continue;
                        };
                        reject_unknown(
                            entry,
                            &[
                                "key",
                                "scope",
                                "valueJson",
                                "expectedCurrentVersion",
                                "effectiveFrom",
                            ],
                            &mut issues,
                        );
                        let key = required_string(entry, "key", &mut issues);
                        if let Some(key) = &key {
                            check_len(&mut issues, "key", key, Some(1), Some(120));
                        }
                        let scope = match entry.get("scope") {
                            None => Some("PLATFORM".to_owned()),
                            Some(Value::String(value)) => Some(value.clone()),
                            Some(other) => {
                                issues.at(
                                    &["backup", "settings", path.as_str(), "scope"],
                                    "invalid_type",
                                    format!(
                                        "Invalid input: expected string, received {}",
                                        json_type(other)
                                    ),
                                );
                                None
                            }
                        };
                        if let Some(scope) = &scope {
                            if js_len(scope) > 40 {
                                issues.at(
                                    &["backup", "settings", path.as_str(), "scope"],
                                    "too_big",
                                    "Too big: expected string to have <=40 characters",
                                );
                            }
                        }
                        let value_json = match entry.get("valueJson") {
                            Some(Value::Object(value)) => {
                                for name in value.keys() {
                                    if js_len(name) > 64 {
                                        issues.at(
                                            &[
                                                "backup",
                                                "settings",
                                                path.as_str(),
                                                "valueJson",
                                                name.as_str(),
                                            ],
                                            "too_big",
                                            "Too big: expected string to have <=64 characters",
                                        );
                                    }
                                }
                                Some(value.clone())
                            }
                            Some(other) => {
                                issues.at(
                                    &["backup", "settings", path.as_str(), "valueJson"],
                                    "invalid_type",
                                    format!(
                                        "Invalid input: expected record, received {}",
                                        json_type(other)
                                    ),
                                );
                                None
                            }
                            None => {
                                issues.at(
                                    &["backup", "settings", path.as_str(), "valueJson"],
                                    "invalid_type",
                                    "Invalid input: expected record, received undefined",
                                );
                                None
                            }
                        };
                        let expected = int_field(entry, "expectedCurrentVersion", &mut issues);
                        if let Some(expected) = expected {
                            if expected < 0 {
                                issues.at(
                                    &[
                                        "backup",
                                        "settings",
                                        path.as_str(),
                                        "expectedCurrentVersion",
                                    ],
                                    "too_small",
                                    "Too small: expected number to be >=0",
                                );
                            }
                        }
                        let effective_from = optional_string(entry, "effectiveFrom", &mut issues);
                        if let Some(value) = &effective_from {
                            check_len(&mut issues, "effectiveFrom", value, None, Some(64));
                        }
                        if let (Some(key), Some(scope), Some(value_json), Some(expected)) =
                            (key, scope, value_json, expected)
                        {
                            settings.push(RestoreEntry {
                                key,
                                scope: if scope.trim().is_empty() {
                                    "PLATFORM".to_owned()
                                } else {
                                    scope.trim().to_ascii_uppercase()
                                },
                                value_json,
                                expected_current_version: expected,
                                effective_from,
                            });
                        }
                    }
                }
                Some(other) => issues.at(
                    &["backup", "settings"],
                    "invalid_type",
                    format!(
                        "Invalid input: expected array, received {}",
                        json_type(other)
                    ),
                ),
                None => issues.at(
                    &["backup", "settings"],
                    "invalid_type",
                    "Invalid input: expected array, received undefined",
                ),
            }
        }
        Some(other) => issues.at(
            &["backup"],
            "invalid_type",
            format!(
                "Invalid input: expected object, received {}",
                json_type(other)
            ),
        ),
        None => issues.at(
            &["backup"],
            "invalid_type",
            "Invalid input: expected object, received undefined",
        ),
    }
    issues.finish()?;
    Ok(RestoreApplyBody {
        reason: reason.ok_or_else(ApiError::server_error)?,
        checklist: checklist.unwrap_or_default(),
        settings,
    })
}

/// `POST /internal/admin/settings/restore-apply` (`admin.ts:20377`).
pub fn restore_apply<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let body = json_body(payload, MAX_JSON_BODY_BYTES_DEFAULT).await?;
        let parsed = parse_restore_apply(&body)?;
        let actor = audit_actor(principal, request)?;
        let now = Utc::now();
        let mut tx = state.pools.main.begin().await.map_err(database_error)?;
        // One query for every (key, scope) pair's latest version, then one insert for the batch;
        // every expected version is validated before anything is written.
        let pairs: Vec<Value> = parsed
            .settings
            .iter()
            .map(|entry| json!({ "key": entry.key, "scope": entry.scope }))
            .collect();
        let latest_versions: std::collections::HashMap<(String, String), i32> =
            sqlx::query_as::<_, (String, String, i32)>(
                "SELECT s.key, s.scope, max(s.version) AS version
                   FROM platform_settings s
                   JOIN jsonb_to_recordset($1::jsonb) AS x(key text, scope text)
                     ON s.key = x.key AND s.scope = x.scope
                  GROUP BY s.key, s.scope",
            )
            .bind(Value::Array(pairs.clone()))
            .fetch_all(&mut *tx)
            .await
            .map_err(database_error)?
            .into_iter()
            .map(|(key, scope, version)| ((key, scope), version))
            .collect();
        let sealer = settings_vault(state);
        let mut rows: Vec<Value> = Vec::with_capacity(parsed.settings.len());
        let mut extracted_by_entry: Vec<(String, String, i32, Option<i32>, ExtractedSecrets)> =
            Vec::with_capacity(parsed.settings.len());
        let mut written: Vec<Value> = Vec::with_capacity(parsed.settings.len());
        for entry in &parsed.settings {
            let latest = latest_versions
                .get(&(entry.key.clone(), entry.scope.clone()))
                .copied();
            let actual_version = i64::from(latest.unwrap_or(0));
            if actual_version != entry.expected_current_version {
                return Err(ApiError::new(
                    409,
                    "SETTING_VERSION_CONFLICT",
                    format!(
                        "The setting '{}' changed after the preview was generated",
                        entry.key
                    ),
                )
                .with_details(json!({
                    "key": entry.key,
                    "scope": entry.scope,
                    "expectedVersion": entry.expected_current_version,
                    "actualVersion": actual_version,
                })));
            }
            let effective_from = match &entry.effective_from {
                None => now.naive_utc(),
                Some(raw) => parse_js_date(raw).ok_or_else(|| {
                    ApiError::new(
                        400,
                        "INVALID_EFFECTIVE_FROM",
                        format!("The setting '{}' has an invalid effective date", entry.key),
                    )
                    .with_details(json!({ "key": entry.key, "scope": entry.scope }))
                })?,
            };
            let version = latest.unwrap_or(0) + 1;
            let extracted = extract_setting_secrets(&entry.key, &entry.value_json);
            rows.push(json!({
                "id": Uuid::now_v7().to_string(),
                "key": entry.key,
                "scope": entry.scope,
                "value_json": Value::Object(extracted.value_json.clone()),
                "version": version,
                "effective_from": effective_from,
            }));
            extracted_by_entry.push((
                entry.key.clone(),
                entry.scope.clone(),
                version,
                latest,
                extracted,
            ));
            written.push(json!({
                "key": entry.key,
                "scope": entry.scope,
                "version": version,
            }));
        }
        if !rows.is_empty() {
            sqlx::query(
                "INSERT INTO platform_settings
                   (id, created_at, updated_at, key, scope, value_json, version, source,
                    effective_from)
                 SELECT x.id::uuid, $1, $1, x.key, x.scope, x.value_json, x.version, 'ADMIN',
                        x.effective_from
                   FROM jsonb_to_recordset($2::jsonb) AS x(
                        id text, key text, scope text, value_json jsonb, version integer,
                        effective_from timestamp)",
            )
            .bind(now.naive_utc())
            .bind(Value::Array(rows))
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
        for (key, scope, version, latest, extracted) in &extracted_by_entry {
            persist_setting_secrets(&mut tx, &sealer, key, scope, *version, *latest, extracted)
                .await?;
        }
        write_audit_on(
            &mut tx,
            state,
            &actor,
            "PLATFORM_SETTINGS_RESTORED",
            "PLATFORM_SETTING",
            "restore",
            json!({}),
            json!({
                "reason": parsed.reason,
                "settings": written,
                "checklist": parsed.checklist,
            }),
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        // A restore can change communication.* / SMTP secrets; burst the worker snapshot cache.
        pg_workers::lifecycle_workers::notification::reset_communication_config_cache();
        Ok(json_ok(&json!({
            "applied": written.len(),
            "settings": written,
        })))
    })
}

/* ------------------------------------------------------------------------------------ tests */

#[cfg(test)]
mod tests {
    use super::*;

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn secret_fields_are_the_three_known_keys() {
        assert_eq!(secret_fields(COMMUNICATION_EMAIL), &["smtpPassword"]);
        assert_eq!(secret_fields(COMMUNICATION_SMS), &["webhookSecret"]);
        assert_eq!(secret_fields("auth.google"), &["clientSecret"]);
        assert!(secret_fields("calendar.holidays").is_empty());
    }

    #[test]
    fn secret_extraction_sets_clears_and_keeps_on_mask() {
        let raw = object(json!({
            "smtpHost": "mail.test",
            "smtpPassword": " sup3r-secret ",
        }));
        let extracted = extract_setting_secrets(COMMUNICATION_EMAIL, &raw);
        assert_eq!(
            extracted.set.get("smtpPassword").map(String::as_str),
            Some("sup3r-secret")
        );
        assert!(extracted.clear.is_empty());
        assert!(extracted.value_json.get("smtpPassword").is_none());
        assert_eq!(
            extracted.value_json.get("smtpHost"),
            Some(&json!("mail.test"))
        );

        let masked = object(json!({"smtpPassword": SECRET_MASK, "smtpHost": "mail.test"}));
        let keep = extract_setting_secrets(COMMUNICATION_EMAIL, &masked);
        assert!(keep.set.is_empty() && keep.clear.is_empty());
        assert!(keep.value_json.get("smtpPassword").is_none());

        let cleared = object(json!({"webhookSecret": "", "webhookUrl": "https://sms.test"}));
        let clear = extract_setting_secrets(COMMUNICATION_SMS, &cleared);
        assert_eq!(clear.clear, vec!["webhookSecret".to_owned()]);
        assert!(clear.set.is_empty());
    }

    #[test]
    fn settings_body_is_strict_and_bounded() {
        let parsed = parse_put_settings(&json!({
            "settings": [
                {"key": "calendar.holidays", "valueJson": {"holidays": []}},
                {"key": "communication.email",
                 "valueJson": {"enabled": true, "smtpPassword": "x"},
                 "effectiveFrom": "2026-12-01T00:00:00.000Z"}
            ],
            "checklist": ["KEY_SCOPE_VERIFIED", "NOT_ALLOWED"],
            "reason": "  reviewed  "
        }))
        .expect("valid body");
        assert_eq!(parsed.settings.len(), 2);
        assert_eq!(parsed.checklist, vec!["KEY_SCOPE_VERIFIED".to_owned()]);
        assert_eq!(parsed.reason.as_deref(), Some("reviewed"));

        let unknown = parse_put_settings(&json!({
            "settings": [{"key": "a", "valueJson": {}}],
            "extra": true
        }))
        .expect_err("unknown keys are refused");
        assert_eq!(unknown.code, "INVALID_BODY");
        let details = unknown.details.unwrap_or(Value::Null);
        assert_eq!(details[0]["code"], "unrecognized_keys");

        let empty = parse_put_settings(&json!({"settings": []})).expect_err("at least one");
        assert_eq!(empty.code, "INVALID_BODY");
        let details = empty.details.unwrap_or(Value::Null);
        assert_eq!(details[0]["code"], "too_small");
    }

    #[test]
    fn checkout_support_applies_the_schema_defaults() {
        let parsed = parse_put_checkout_support(&json!({
            "value": {
                "enabled": true,
                "support_phone": "  +218 91 000 0000  ",
                "faq_items": [
                    {"q_ar": "س", "a_ar": "ج", "q_en": "Q", "a_en": "A"}
                ]
            },
            "checklist": ["FAQ_CONTENT_REVIEWED", "PAYER_VISIBILITY_REVIEWED"]
        }))
        .expect("valid");
        assert!(parsed.value.show_platform_contact);
        assert!(parsed.value.show_merchant_contact);
        assert_eq!(
            parsed.value.support_phone.as_deref(),
            Some("+218 91 000 0000")
        );
        assert_eq!(parsed.value.faq_items.len(), 1);
        let json = parsed.value.to_json();
        assert_eq!(json["enabled"], true);
        assert_eq!(json["faq_items"][0]["q_en"], "Q");
        assert_eq!(parsed.checklist.len(), 2);

        let missing = parse_put_checkout_support(&json!({"value": {
            "show_platform_contact": true
        }}))
        .expect_err("enabled is required");
        let details = missing.details.unwrap_or(Value::Null);
        assert!(details
            .as_array()
            .expect("issues")
            .iter()
            .any(|issue| issue["path"] == json!(["value", "enabled"])));
    }

    #[test]
    fn email_validation_and_masking_follow_the_ts() {
        assert!(email_like("ops@example.com"));
        assert!(email_like("first.last+tag@sub.example.ly"));
        assert!(!email_like("ops@example"));
        assert!(!email_like("ops example.com"));
        assert!(!email_like("@example.com"));
        assert!(!email_like(".ops@example.com"));
        assert_eq!(mask_email("ops.admin@example.com"), "op***@example.com");
        assert_eq!(mask_email("a"), "a***");
        assert!(has_real_email("ops@example.com"));
        assert!(!has_real_email("ops@pending.payment-gateway.local"));
        assert!(!has_real_email("op***@example.com"));
    }

    #[test]
    fn restore_preview_classifies_every_entry() {
        let mut latest = BTreeMap::new();
        latest.insert(
            "PLATFORM:fees.policy".to_owned(),
            LatestSetting {
                version: 4,
                value_json: json!({"percent": "1.5000"}),
            },
        );
        latest.insert(
            "PLATFORM:calendar.holidays".to_owned(),
            LatestSetting {
                version: 1,
                value_json: json!({"holidays": ["2026-12-24"]}),
            },
        );
        let source = vec![
            json!({"key": "fees.policy", "scope": "platform", "valueJson": {"percent": "2.0000"}}),
            json!({"key": "calendar.holidays", "valueJson": {"holidays": ["2026-12-24"]}}),
            json!({"key": "new.key", "valueJson": {"a": 1}}),
            json!({"key": "bad.key", "valueJson": [1, 2]}),
            json!({"key": "bad-date", "valueJson": {}, "effectiveFrom": "not-a-date"}),
            json!(["not-an-object"]),
        ];
        let (entries, summary, missing) = build_restore_preview(&source, &latest);
        assert_eq!(entries.len(), 6);
        assert_eq!(entries[0].status, "CHANGED");
        assert_eq!(entries[0].next_version, Some(5));
        assert_eq!(entries[1].status, "UNCHANGED");
        assert_eq!(entries[2].status, "ADDED");
        assert_eq!(entries[3].status, "INVALID");
        assert_eq!(
            entries[3].reason.as_deref(),
            Some("valueJson must be an object")
        );
        assert_eq!(
            entries[4].reason.as_deref(),
            Some("effectiveFrom is not a valid date")
        );
        assert_eq!(
            entries[5].reason.as_deref(),
            Some("Entry must be an object")
        );
        assert_eq!(summary["changed"], 1);
        assert_eq!(summary["unchanged"], 1);
        assert_eq!(summary["added"], 1);
        assert_eq!(summary["invalid"], 3);
        assert_eq!(summary["backupKeys"], 6);
        assert_eq!(summary["missingInBackup"], 0);
        assert!(missing.is_empty());
    }

    #[test]
    fn restore_apply_requires_confirm_and_a_reason() {
        let parsed = parse_restore_apply(&json!({
            "confirm": true,
            "reason": "restore the reviewed backup",
            "checklist": ["BACKUP_REVIEWED", "BOGUS"],
            "backup": {"settings": [{
                "key": "fees.policy",
                "valueJson": {"percent": "2.0000"},
                "expectedCurrentVersion": 4
            }]}
        }))
        .expect("valid");
        assert_eq!(parsed.settings.len(), 1);
        assert_eq!(parsed.settings[0].scope, "PLATFORM");
        assert_eq!(parsed.settings[0].expected_current_version, 4);
        assert_eq!(parsed.checklist, vec!["BACKUP_REVIEWED".to_owned()]);

        let refused = parse_restore_apply(&json!({
            "confirm": false,
            "reason": "restore",
            "backup": {"settings": [{"key": "a", "valueJson": {}, "expectedCurrentVersion": 0}]}
        }))
        .expect_err("confirm must be true");
        let details = refused.details.unwrap_or(Value::Null);
        assert!(details
            .as_array()
            .expect("issues")
            .iter()
            .any(|issue| issue["path"] == json!(["confirm"])));
    }

    #[test]
    fn merged_communication_config_matches_the_setting_and_environment_rules() {
        let rows = CommunicationRows {
            email: object(json!({
                "enabled": true,
                "smtpHost": "smtp.setting",
                "fromEmail": "ops@example.com",
                "fromName": "Ops",
                "smtpSecurity": "none"
            })),
            sms: object(json!({
                "enabled": true,
                "webhookUrl": "https://sms.example.com/hook",
                "senderId": "PG"
            })),
            email_secret: "sealed".to_owned(),
            sms_secret: "hook-secret".to_owned(),
        };
        let email = merged_email(&rows);
        assert_eq!(email.host, "smtp.setting");
        assert_eq!(email.security, "NONE");
        assert_eq!(email.password, "sealed");
        assert_eq!(email.from_name, "Ops");
        // The channel is enabled only by the environment gate (`COMMUNICATION_EMAIL_ENABLED`),
        // exactly as `mergedEmail` does, so no assertion on the process environment here.
        let sms = merged_sms(&rows);
        assert_eq!(sms.webhook_url, "https://sms.example.com/hook");
        assert_eq!(sms.sender_id, "PG");
        assert_eq!(sms.webhook_secret, "hook-secret");
    }

    #[test]
    fn js_dates_accept_the_stored_forms() {
        assert!(parse_js_date("2026-11-28T10:20:30.000Z").is_some());
        assert!(parse_js_date("2026-11-28T10:20:30+02:00").is_some());
        assert!(parse_js_date("2026-11-28").is_some());
        assert!(parse_js_date("not-a-date").is_none());
    }

    #[test]
    fn test_delivery_json_omits_the_error_on_success() {
        let success = TestDelivery {
            ok: true,
            provider_message_id: Some("test-1".to_owned()),
            error: None,
        };
        let json = success.to_json("SMS");
        assert_eq!(json["ok"], true);
        assert_eq!(json["channel"], "SMS");
        assert_eq!(json["providerMessageId"], "test-1");
        assert!(json.get("error").is_none());
        let failure = TestDelivery::failed("CHANNEL_NOT_CONFIGURED: SMS");
        assert_eq!(
            failure.to_json("SMS")["error"],
            "CHANNEL_NOT_CONFIGURED: SMS"
        );
    }
}
