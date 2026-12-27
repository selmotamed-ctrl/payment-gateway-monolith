//! Merchant commerce writes (P7-T02): wallets, applications, payment links, cash-outs and dispute
//! evidence/attachments.
//!
//! Source of truth: `core-back/api/internal/merchant.ts` (handler bodies and registration order),
//! `core-back/lib/{cashoutBalance,joinRequestOnboarding,commerceStatus}.ts`,
//! `core-back/engine/ledger/{LedgerPoster,commissionNetting}.ts` and the object-storage SDK
//! (`core-back/lib/objectStorageSdk/**`).
//!
//! | Route | TS origin |
//! | :--- | :--- |
//! | `POST /internal/merchant/wallets` | `merchant.ts:2055` |
//! | `POST /internal/merchant/applications` | `merchant.ts:2219` |
//! | `PATCH /internal/merchant/applications/:id` | `merchant.ts:2273` |
//! | `POST /internal/merchant/links` | `merchant.ts:2556` |
//! | `POST /internal/merchant/links/:id/cancel` | `merchant.ts:2591` |
//! | `POST /internal/merchant/disputes/:id/evidence` | `merchant.ts:2707` |
//! | `POST /internal/merchant/disputes/:id/attachments` | `merchant.ts:2784` (raw, 25 MiB) |
//! | `DELETE /internal/merchant/disputes/:id/attachments/:attachmentId` | `merchant.ts:2884` |
//! | `POST /internal/merchant/cashouts` | `merchant.ts:2963` |
//! | `POST /internal/merchant/external/links` | `merchant.ts:4098` |
//! | `POST /internal/merchant/external/links/:key/cancel` | `merchant.ts:4146` |
//!
//! # Transaction boundaries (chapter 2 §17)
//!
//! - Wallet create: GL account + wallet in one transaction.
//! - Application create: one INSERT. Patch: one transaction for the update + the sandbox audit;
//!   a Live sensitive edit inserts the `APPLICATION` approval and answers `202` (no transaction).
//! - Link create/cancel: one INSERT/UPDATE; the visible-rail catalog reads follow the insert (TS
//!   resolves them after the link exists, so a later failure leaves the link behind).
//! - Cash-out: pre-checks outside, then one transaction that re-reads the idempotency key, takes the
//!   wallet **advisory** lock first (`pg_ledger::lock_wallet_ledger_balance`, never a shard row),
//!   sums the open cash-outs, inserts the request and writes the audit row. The a-priori idempotency
//!   lookup and the unique-index race are answered with the winner (200 `idempotent: true`).
//! - Dispute evidence: one conditional `UPDATE … WHERE status IN (OPENED, EVIDENCE_REQUESTED)` so a
//!   concurrent decision is never overwritten.
//! - Attachment upload: the blob is staged **outside** any transaction (row `STAGING`, pgos1 sealed,
//!   then written to the vault), the domain row + holder lock are inserted in one transaction, and a
//!   failure discards the staged blob with the SDK's GC claim. Delete = attachment delete + lock
//!   release in one transaction.
//!
//! # Deliberate parity notes
//!
//! - `POST /cashouts` does **not** post a ledger hold in TypeScript: the `PENDING`/`PROCESSING`
//!   request rows reserve the balance and `executeCashout` posts the `CASHOUT` journal on approval
//!   (with the merchant-direct commission netting). This module therefore takes the advisory lock,
//!   checks `balance - open_cashouts` and writes the request, exactly like the TS route.
//! - `POST /external/links` accepts `idempotencyKey` in its strict schema but the TS handler never
//!   reads it, so no replay lookup is performed (documented in the verification notes).
//! - Path ids are parsed as UUIDs first: a malformed id answers the route's 404 instead of the
//!   Prisma `P2023` → 500 that TS raises (same policy as the historical compatibility note for the read routes).
//! - S-SEC-08: a payment-link `redirectUrl` must be on the application's
//!   `redirectDomainAllowlist` (`core-back/lib/redirectAllowlist.ts`). An empty/absent allowlist
//!   refuses every redirect (`400 REDIRECT_DOMAIN_NOT_ALLOWED`, details `allowedHosts`); the same
//!   host comparison hides an off-list stored redirect from the checkout summary.
//! - `POST /internal/merchant/disputes/:id/attachments` is capped at 25 MiB by this handler; the
//!   shared pipeline constant is `25_000_000` while the inventory records `26_214_400`, so a body
//!   between the two is refused before the handler (recorded for the coordinator).
//! - `publishRealtimePos` is not wired: the shell exposes no Redis realtime publisher yet (the same
//!   simplification the P4 read modules document).
//! - Platform settings / route-health canary: link creation calls `resolveVisibleRails` without a
//!   canary key or percentage in TS, so every `DEGRADED` route is excluded here as well.

#![forbid(unsafe_code)]

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use pg_domain_auth::Principal;
use pg_http::limits::{json_limit_for, MAX_JSON_BODY_BYTES_DEFAULT, URLENCODED_LIMIT};
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy, RateClass, ScopeRule};
use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use super::super::common::{database_error, json_ok, json_response};
use super::super::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use super::{
    application_scope, assert_application_in_scope, assert_merchant_authority, path_segment,
    path_uuid, policy_authorities, require_merchant_principal, require_merchant_session,
};
use crate::http::{self, error_response};
use crate::routes::merchant::tenant::begin_merchant_tx;
use crate::routes::write_support::{self, AuditActor};
use crate::state::AppState;

const ORIGIN_WALLET_CREATE: &str = "core-back/api/internal/merchant.ts:2055";
const ORIGIN_APPLICATION_CREATE: &str = "core-back/api/internal/merchant.ts:2219";
const ORIGIN_APPLICATION_PATCH: &str = "core-back/api/internal/merchant.ts:2273";
const ORIGIN_LINK_CREATE: &str = "core-back/api/internal/merchant.ts:2556";
const ORIGIN_LINK_CANCEL: &str = "core-back/api/internal/merchant.ts:2591";
const ORIGIN_DISPUTE_EVIDENCE: &str = "core-back/api/internal/merchant.ts:2707";
const ORIGIN_DISPUTE_ATTACHMENT: &str = "core-back/api/internal/merchant.ts:2784";
const ORIGIN_DISPUTE_ATTACHMENT_DELETE: &str = "core-back/api/internal/merchant.ts:2884";
const ORIGIN_CASHOUT: &str = "core-back/api/internal/merchant.ts:2963";
const ORIGIN_EXTERNAL_LINK_CREATE: &str = "core-back/api/internal/merchant.ts:4098";
const ORIGIN_EXTERNAL_LINK_CANCEL: &str = "core-back/api/internal/merchant.ts:4146";

/// `express.raw({ limit: "25mb" })`: 25 × 1024 × 1024 (`bytes` parses `mb` as MiB).
const RAW_DISPUTE_ATTACHMENT_LIMIT: u64 = 25 * 1024 * 1024;

const EVIDENCE_OPEN_STATUSES: [&str; 2] = ["OPENED", "EVIDENCE_REQUESTED"];

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    let wallet_create = policy_authorities(&["wallet:create"]);
    let application_manage = policy_authorities(&["application:manage"]);
    let link_write = policy_authorities(&["link:write"]);
    let dispute_respond = policy_authorities(&["dispute:respond"]);
    let cashout_request = policy_authorities(&["cashout:request"]);
    vec![
        mounted_json(
            "POST",
            "/internal/merchant/wallets",
            ORIGIN_WALLET_CREATE,
            &wallet_create,
            create_wallet,
        ),
        mounted_json(
            "POST",
            "/internal/merchant/applications",
            ORIGIN_APPLICATION_CREATE,
            &application_manage,
            create_application,
        ),
        mounted_json(
            "PATCH",
            "/internal/merchant/applications/:id",
            ORIGIN_APPLICATION_PATCH,
            &application_manage,
            patch_application,
        ),
        mounted_json(
            "POST",
            "/internal/merchant/links",
            ORIGIN_LINK_CREATE,
            &link_write,
            create_link,
        ),
        mounted_json(
            "POST",
            "/internal/merchant/links/:id/cancel",
            ORIGIN_LINK_CANCEL,
            &link_write,
            cancel_link,
        ),
        mounted_json(
            "POST",
            "/internal/merchant/disputes/:id/evidence",
            ORIGIN_DISPUTE_EVIDENCE,
            &dispute_respond,
            submit_dispute_evidence,
        ),
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/merchant/disputes/:id/attachments",
                Channel::Merchant,
                Authn::Session,
                ORIGIN_DISPUTE_ATTACHMENT,
            )
            .authorities(
                &dispute_respond
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
            )
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::Raw {
                limit: RAW_DISPUTE_ATTACHMENT_LIMIT,
            }),
            handler: Handler::Custom(upload_dispute_attachment),
            guard: PrincipalGuard::Merchant,
        },
        mounted_json(
            "DELETE",
            "/internal/merchant/disputes/:id/attachments/:attachmentId",
            ORIGIN_DISPUTE_ATTACHMENT_DELETE,
            &dispute_respond,
            delete_dispute_attachment,
        ),
        mounted_json(
            "POST",
            "/internal/merchant/cashouts",
            ORIGIN_CASHOUT,
            &cashout_request,
            create_cashout,
        ),
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/merchant/external/links",
                Channel::Merchant,
                Authn::SessionOrApiToken,
                ORIGIN_EXTERNAL_LINK_CREATE,
            )
            .authorities(&link_write.iter().map(String::as_str).collect::<Vec<_>>())
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
            handler: Handler::Custom(create_external_link),
            guard: PrincipalGuard::Merchant,
        },
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/merchant/external/links/:key/cancel",
                Channel::Merchant,
                Authn::SessionOrApiToken,
                ORIGIN_EXTERNAL_LINK_CANCEL,
            )
            .authorities(&link_write.iter().map(String::as_str).collect::<Vec<_>>())
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
            handler: Handler::Custom(cancel_external_link),
            guard: PrincipalGuard::Merchant,
        },
    ]
}

fn mounted_json(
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
            .rate_class(RateClass::Default)
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Merchant,
    }
}

// ---------------------------------------------------------------------------------------------
// Request bodies
// ---------------------------------------------------------------------------------------------

/// Read the body the way the Express parsers leave it on `request.body`.
///
/// `Value::Null` means no parser matched the content type (`request.body` is `undefined` in TS);
/// an empty JSON body parses to `{}` exactly like `express.json`.
async fn read_body(request: &HttpRequest, payload: Payload) -> Result<Value, ApiError> {
    let content_type = request
        .headers()
        .get(ntex::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let Some(content_type) = content_type else {
        return Ok(Value::Null);
    };
    if http::is_json_content_type(content_type) {
        let bytes = http::read_payload(payload, json_limit_for(request.path())).await?;
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return Ok(Value::Object(Map::new()));
        }
        let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
        if !matches!(first, Some(&b'{') | Some(&b'[')) {
            return Err(ApiError::malformed_json());
        }
        return http::parse_json_body_for_path(request.path(), bytes.as_ref());
    }
    if http::is_urlencoded_content_type(content_type) {
        let bytes = http::read_payload(payload, URLENCODED_LIMIT).await?;
        let mut map = Map::new();
        for (key, value) in url::form_urlencoded::parse(bytes.as_ref()) {
            map.insert(key.into_owned(), Value::String(value.into_owned()));
        }
        let value = Value::Object(map);
        crate::security::pan::assert_no_pan_json(request.path(), &value)?;
        return Ok(value);
    }
    Ok(Value::Null)
}

/// The zod issue list (`{path, code, message}`) of one body.
#[derive(Debug, Default)]
struct Issues {
    items: Vec<Value>,
    /// The parent path of a nested object (`destinationBank`), so field errors point at it.
    prefix: Option<String>,
}

impl Issues {
    fn at(&mut self, path: &[&str], code: &str, message: impl Into<String>) {
        let path: Vec<String> = path.iter().map(|segment| (*segment).to_owned()).collect();
        self.at_path_values(path, code, message);
    }

    fn at_path_values(&mut self, path: Vec<String>, code: &str, message: impl Into<String>) {
        let message = message.into();
        self.items.push(json!({
            "path": path,
            "code": code,
            "message": message,
        }));
    }

    fn at_key(&mut self, key: &str, code: &str, message: impl Into<String>) {
        let mut path: Vec<String> = Vec::new();
        if let Some(prefix) = &self.prefix {
            path.push(prefix.clone());
        }
        path.push(key.to_owned());
        self.at_path_values(path, code, message);
    }

    fn path_values(&self) -> Vec<Value> {
        self.prefix
            .iter()
            .map(|prefix| Value::String(prefix.clone()))
            .collect()
    }

    fn error(self) -> ApiError {
        ApiError::new(400, "INVALID_BODY", "Invalid request data")
            .with_details(Value::Array(self.items))
    }
}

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

fn object_body<'a>(body: &'a Value, issues: &mut Issues) -> Option<&'a Map<String, Value>> {
    match body {
        Value::Object(map) => Some(map),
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

fn reject_unknown(map: &Map<String, Value>, allowed: &[&str], issues: &mut Issues) {
    let unknown: Vec<&str> = map
        .keys()
        .map(String::as_str)
        .filter(|key| !allowed.contains(key))
        .collect();
    if !unknown.is_empty() {
        let path = issues.path_values();
        issues.items.push(json!({
            "path": path,
            "code": "unrecognized_keys",
            "message": format!(
                "Unrecognized key(s) in object: {}",
                unknown
                    .iter()
                    .map(|key| format!("\"{key}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }));
    }
}

fn check_len(issues: &mut Issues, name: &str, value: &str, min: usize, max: usize) -> bool {
    let length = js_len(value);
    if length < min {
        issues.at_key(
            name,
            "too_small",
            format!("Too small: expected string to have >={min} characters"),
        );
        return false;
    }
    if length > max {
        issues.at_key(
            name,
            "too_big",
            format!("Too big: expected string to have <={max} characters"),
        );
        return false;
    }
    true
}

fn required_string(
    map: &Map<String, Value>,
    name: &str,
    min: usize,
    max: usize,
    issues: &mut Issues,
) -> Option<String> {
    match map.get(name) {
        Some(Value::String(value)) => {
            if check_len(issues, name, value, min, max) {
                Some(value.clone())
            } else {
                None
            }
        }
        Some(other) => {
            issues.at_key(
                name,
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(other)
                ),
            );
            None
        }
        None => {
            issues.at_key(
                name,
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
    max: usize,
    issues: &mut Issues,
) -> Option<String> {
    match map.get(name) {
        None => None,
        Some(Value::String(value)) => {
            if check_len(issues, name, value, 0, max) {
                Some(value.clone())
            } else {
                None
            }
        }
        Some(other) => {
            issues.at_key(
                name,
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
            issues.at_key(
                name,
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

fn optional_i32(
    map: &Map<String, Value>,
    name: &str,
    min: i32,
    max: i32,
    issues: &mut Issues,
) -> Option<i32> {
    let value = match map.get(name) {
        None => return None,
        Some(Value::Number(number)) => number.as_i64(),
        Some(other) => {
            issues.at_key(
                name,
                "invalid_type",
                format!(
                    "Invalid input: expected number, received {}",
                    json_type(other)
                ),
            );
            return None;
        }
    };
    let Some(value) = value else {
        issues.at_key(
            name,
            "invalid_type",
            "Invalid input: expected int, received number",
        );
        return None;
    };
    if value < i64::from(min) {
        issues.at_key(
            name,
            "too_small",
            format!("Too small: expected number to be >={min}"),
        );
        return None;
    }
    if value > i64::from(max) {
        issues.at_key(
            name,
            "too_big",
            format!("Too big: expected number to be <={max}"),
        );
        return None;
    }
    i32::try_from(value).ok()
}

fn optional_string_array(
    map: &Map<String, Value>,
    name: &str,
    min_items: usize,
    item_max: usize,
    issues: &mut Issues,
) -> Option<Vec<String>> {
    let value = map.get(name)?;
    let Value::Array(entries) = value else {
        issues.at_key(
            name,
            "invalid_type",
            format!(
                "Invalid input: expected array, received {}",
                json_type(value)
            ),
        );
        return None;
    };
    if entries.len() < min_items {
        issues.at_key(
            name,
            "too_small",
            format!("Too small: expected array to have >={min_items} items"),
        );
        return None;
    }
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        match entry {
            Value::String(text) => {
                if !check_len(issues, name, text, 1, item_max) {
                    return None;
                }
                out.push(text.clone());
            }
            other => {
                issues.at_key(
                    name,
                    "invalid_type",
                    format!(
                        "Invalid input: expected string, received {}",
                        json_type(other)
                    ),
                );
                return None;
            }
        }
    }
    Some(out)
}

fn optional_object<'a>(
    map: &'a Map<String, Value>,
    name: &str,
    issues: &mut Issues,
) -> Option<&'a Map<String, Value>> {
    match map.get(name) {
        None => None,
        Some(Value::Object(inner)) => Some(inner),
        Some(other) => {
            issues.at_key(
                name,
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

/// `^\d{1,max_int_digits}(\.\d{1,4})?$` (the two money patterns of `merchant.ts`).
fn is_money_string(value: &str, max_int_digits: usize) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut dot = None;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'.' {
            if dot.is_some() {
                return false;
            }
            dot = Some(index);
        } else if !byte.is_ascii_digit() {
            return false;
        }
    }
    let (int_len, frac_len) = match dot {
        Some(index) => (index, bytes.len() - index - 1),
        None => (bytes.len(), 0),
    };
    let fraction_ok = dot.is_none() || (1..=4).contains(&frac_len);
    (1..=max_int_digits).contains(&int_len) && fraction_ok
}

fn parse_money(value: &str, max_int_digits: usize) -> Option<Decimal> {
    if is_money_string(value, max_int_digits) {
        Decimal::from_str_exact(value).ok()
    } else {
        None
    }
}

fn optional_money(
    map: &Map<String, Value>,
    name: &str,
    max_int_digits: usize,
    issues: &mut Issues,
) -> Option<Decimal> {
    let raw = optional_string(map, name, 32, issues)?;
    match parse_money(&raw, max_int_digits) {
        Some(value) => Some(value),
        None => {
            issues.at_key(
                name,
                "invalid_format",
                format!(
                    "Invalid string: must match pattern /^\\d{{1,{max_int_digits}}}(\\.\\d{{1,4}})?$/"
                ),
            );
            None
        }
    }
}

fn required_money(
    map: &Map<String, Value>,
    name: &str,
    max_int_digits: usize,
    issues: &mut Issues,
) -> Option<(String, Decimal)> {
    let raw = required_string(map, name, 1, 32, issues)?;
    match parse_money(&raw, max_int_digits) {
        Some(value) => Some((raw, value)),
        None => {
            issues.at_key(
                name,
                "invalid_format",
                format!(
                    "Invalid string: must match pattern /^\\d{{1,{max_int_digits}}}(\\.\\d{{1,4}})?$/"
                ),
            );
            None
        }
    }
}

/// `express` URL check: `new URL(value)` must parse (`z.url()`).
fn is_http_url(value: &str) -> bool {
    url::Url::parse(value).is_ok()
}

// ---------------------------------------------------------------------------------------------
// Pure route helpers (unit-tested)
// ---------------------------------------------------------------------------------------------

/// `[A-Za-z0-9_.:-]{8,128}` is the chapter 2 idempotency-key pattern for the *ledger/attempt* path;
/// the merchant cash-out route only enforces the 8..128 length zod schema and the header length.
#[must_use]
fn valid_idempotency_key(value: &str) -> bool {
    let length = js_len(value);
    (8..=128).contains(&length)
}

fn normalize_fee_bearer(value: Option<&str>) -> &'static str {
    match value.map(str::to_ascii_uppercase).as_deref() {
        Some("PAYER") | Some("PAYER_SURCHARGE") => "PAYER_SURCHARGE",
        Some("SPLIT") => "SPLIT",
        _ => "MERCHANT_ABSORBS",
    }
}

fn evidence_open(status: &str) -> bool {
    EVIDENCE_OPEN_STATUSES.contains(&status)
}

fn application_status_editable(status: &str) -> bool {
    matches!(status, "ACTIVE" | "SUSPENDED")
}

fn normalize_identity(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '-')
        .collect::<String>()
        .to_uppercase()
}

fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Null => "null".to_owned(),
        Value::Array(entries) => entries.iter().map(js_string).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// `payoutAccountHash` (`core-back/lib/joinRequestOnboarding.ts:37-46`).
fn payout_account_hash(value: Option<&Value>) -> Option<String> {
    let object = value?.as_object()?;
    let first = |keys: &[&str]| -> Option<String> {
        keys.iter()
            .filter_map(|key| object.get(*key))
            .find(|value| !value.is_null())
            .map(js_string)
    };
    let account = first(&["iban", "accountNumber", "account", "account_number"])?;
    let account = account.trim();
    if account.is_empty() {
        return None;
    }
    let bank = first(&["bank", "bankName", "bank_name"]).unwrap_or_default();
    Some(pg_crypto::sha256_hex(
        format!(
            "payout-account:{}:{}",
            normalize_identity(&bank),
            normalize_identity(account)
        )
        .as_bytes(),
    ))
}

fn take_js_chars(value: &str, max: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for character in value.chars() {
        let length = character.len_utf16();
        if units + length > max {
            break;
        }
        units += length;
        out.push(character);
    }
    out
}

fn js_trimmed(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn parse_js_date(raw: &str) -> Option<DateTime<Utc>> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(raw) {
        return Some(parsed.with_timezone(&Utc));
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(raw, format) {
            return Some(naive.and_utc());
        }
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|naive| naive.and_utc())
}

/// Link key: `pl_`/`sbx_` + base64url of 12 random bytes (16 characters).
fn new_link_key(plane: &str) -> String {
    let uuid = Uuid::new_v4();
    let token = encode_base64url(&uuid.as_bytes()[..12]);
    if plane == "SANDBOX" {
        format!("sbx_{token}")
    } else {
        format!("pl_{token}")
    }
}

fn encode_base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        out.push(char::from(ALPHABET[usize::from(first >> 2)]));
        if chunk.len() == 1 {
            out.push(char::from(ALPHABET[usize::from((first & 0x03) << 4)]));
            break;
        }
        let second = chunk[1];
        out.push(char::from(
            ALPHABET[usize::from(((first & 0x03) << 4) | (second >> 4))],
        ));
        if chunk.len() == 2 {
            out.push(char::from(ALPHABET[usize::from((second & 0x0f) << 2)]));
            break;
        }
        let third = chunk[2];
        out.push(char::from(
            ALPHABET[usize::from(((second & 0x0f) << 2) | (third >> 6))],
        ));
        out.push(char::from(ALPHABET[usize::from(third & 0x3f)]));
    }
    out
}

/// Lenient `Buffer.from(value, "base64url")`: URL-safe alphabet, padding and whitespace ignored.
fn decode_base64url(value: &str) -> Option<Vec<u8>> {
    let mut values: Vec<u8> = Vec::with_capacity(value.len());
    for byte in value.bytes() {
        let mapped = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            b'=' | b' ' | b'\t' | b'\r' | b'\n' => continue,
            _ => return None,
        };
        values.push(mapped);
    }
    if values.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(values.len() * 3 / 4);
    for chunk in values.chunks(4) {
        let first = chunk[0];
        if chunk.len() == 1 {
            break;
        }
        let second = chunk[1];
        out.push((first << 2) | (second >> 4));
        if chunk.len() >= 3 {
            let third = chunk[2];
            out.push(((second & 0x0f) << 4) | (third >> 2));
            if chunk.len() == 4 {
                let fourth = chunk[3];
                out.push(((third & 0x03) << 6) | fourth);
            }
        }
    }
    Some(out)
}

/// `decodeURIComponent` for `x-upload-filename` (a malformed escape is kept literally).
fn percent_decode(value: &str) -> String {
    fn hex(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                out.push((high << 4) | low);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn normalize_status(value: &str) -> String {
    value.trim().to_ascii_uppercase()
}

/// `assertCommerceActive` (`core-back/lib/commerceStatus.ts:74-85`).
fn assert_commerce_active(
    merchant_status: Option<&str>,
    application_status: &str,
    wallet_status: &str,
) -> Result<(), ApiError> {
    if let Some(status) = merchant_status {
        if normalize_status(status) != "ACTIVE" {
            let normalized = normalize_status(status);
            return Err(ApiError::new(
                409,
                "MERCHANT_NOT_ACTIVE",
                "The merchant is not active and can not take payments",
            )
            .with_details(json!({
                "merchantStatus": if normalized.is_empty() { Value::Null } else { Value::String(normalized) },
            })));
        }
    }
    if normalize_status(application_status) != "ACTIVE" {
        return Err(ApiError::new(
            409,
            "APPLICATION_NOT_ACTIVE",
            "The application is not active and can not accept payments",
        )
        .with_details(json!({ "applicationStatus": application_status })));
    }
    if normalize_status(wallet_status) != "ACTIVE" {
        return Err(ApiError::new(
            409,
            "WALLET_NOT_ACTIVE",
            "The settlement wallet is not active and can not accept payments",
        )
        .with_details(json!({ "walletStatus": wallet_status })));
    }
    Ok(())
}

/// `asStringArray` (`VisibleRailsCatalog.ts:26-34`).
fn string_list(value: Option<&Value>) -> Option<Vec<String>> {
    match value? {
        Value::Array(entries) => Some(entries.iter().map(js_string).collect()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// Redirect allowlist (`core-back/lib/redirectAllowlist.ts`, S-SEC-08)
//
// Shared by the merchant link create path and the checkout payer summary: a stored link created
// before the check existed (or edited directly in the database) must never become a live open
// redirect. An allowlist entry is a bare hostname, an https origin or any absolute URL whose
// hostname is compared exactly and case-insensitively. An empty allowlist allows no redirect.
// ---------------------------------------------------------------------------------------------

/// `HOSTNAME` (`redirectAllowlist.ts:17`): a bare DNS hostname or `localhost` (lowercase input).
fn is_redirect_hostname(value: &str) -> bool {
    if value == "localhost" {
        return true;
    }
    let length = js_len(value);
    if length == 0 || length > 253 {
        return false;
    }
    let labels: Vec<&str> = value.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let last_index = labels.len() - 1;
    for (index, label) in labels.iter().enumerate() {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        if !label
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return false;
        }
        let bytes = label.as_bytes();
        if bytes.first() == Some(&b'-') || bytes.last() == Some(&b'-') {
            return false;
        }
        if index == last_index
            && (!(2..=63).contains(&label.len())
                || !label.bytes().all(|byte| byte.is_ascii_lowercase()))
        {
            return false;
        }
    }
    true
}

/// `allowlistHostname` (`redirectAllowlist.ts:35`): the host of a stored entry, or `None` when it
/// is not a usable entry (empty, `*`, `*.example.com`, credentials, unparsable).
fn allowlist_hostname(entry: &Value) -> Option<String> {
    let raw = match entry {
        Value::Null => String::new(),
        other => js_string(other),
    };
    let value = raw.trim().to_lowercase();
    if value.is_empty() || value == "*" || value.starts_with("*.") {
        return None;
    }
    if is_redirect_hostname(&value) {
        return Some(value);
    }
    let parsed = url::Url::parse(&value).ok()?;
    if !parsed.username().is_empty()
        || parsed
            .password()
            .is_some_and(|password| !password.is_empty())
    {
        return None;
    }
    parsed
        .host_str()
        .map(str::to_lowercase)
        .filter(|host| !host.is_empty())
}

/// `redirectHostname` (`redirectAllowlist.ts:50`): the hostname of a merchant redirect URL, or
/// `None` when it is not an absolute http(s) URL without credentials.
pub(crate) fn redirect_hostname(raw: Option<&str>) -> Option<String> {
    let value = raw?.trim();
    if value.is_empty() {
        return None;
    }
    let parsed = url::Url::parse(value).ok()?;
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return None;
    }
    if !parsed.username().is_empty()
        || parsed
            .password()
            .is_some_and(|password| !password.is_empty())
    {
        return None;
    }
    parsed
        .host_str()
        .map(str::to_lowercase)
        .filter(|host| !host.is_empty())
}

/// `isRedirectDomainAllowed` (`redirectAllowlist.ts:63`): fail-closed host comparison.
pub(crate) fn is_redirect_domain_allowed(
    redirect_url: Option<&str>,
    allowlist: Option<&Value>,
) -> bool {
    let Some(host) = redirect_hostname(redirect_url) else {
        return false;
    };
    allowlist.and_then(Value::as_array).is_some_and(|entries| {
        entries
            .iter()
            .any(|entry| allowlist_hostname(entry).as_deref() == Some(host.as_str()))
    })
}

/// `allowedRedirectUrl` (`redirectAllowlist.ts:77`): the redirect to hand the payer, or `None`.
pub(crate) fn allowed_redirect_url(
    redirect_url: Option<&str>,
    allowlist: Option<&Value>,
) -> Option<String> {
    let raw = redirect_url?;
    let trimmed = raw.trim();
    if trimmed.is_empty() || !is_redirect_domain_allowed(Some(trimmed), allowlist) {
        return None;
    }
    Some(trimmed.to_owned())
}

/// The request body of a payment-link create (`linkCreateSchema`).
#[derive(Debug)]
struct LinkBody {
    title: String,
    description: Option<String>,
    amount: Decimal,
    currency: String,
    fee_bearer: Option<String>,
    application_id: Option<String>,
    wallet_id: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    max_uses: Option<i32>,
    infinite_use: Option<bool>,
    allowed_rails: Option<Vec<String>>,
    redirect_url: Option<String>,
}

fn parse_link_body(body: &Value) -> Result<LinkBody, ApiError> {
    const ALLOWED: &[&str] = &[
        "title",
        "description",
        "amount",
        "currency",
        "feeBearer",
        "applicationId",
        "walletId",
        "expiresAt",
        "maxUses",
        "infiniteUse",
        "activeSlots",
        "allowedRails",
        "redirectUrl",
        "metadata",
        "idempotencyKey",
    ];
    let mut issues = Issues::default();
    let Some(map) = object_body(body, &mut issues) else {
        return Err(issues.error());
    };
    reject_unknown(map, ALLOWED, &mut issues);
    let title = required_string(map, "title", 1, 160, &mut issues);
    let description = optional_string(map, "description", 1000, &mut issues);
    let amount = required_money(map, "amount", 14, &mut issues);
    let currency = required_string(map, "currency", 3, 3, &mut issues);
    let fee_bearer = match map.get("feeBearer") {
        None => None,
        Some(Value::String(value)) => {
            const OPTIONS: &[&str] = &[
                "PAYER",
                "MERCHANT",
                "PLATFORM",
                "MERCHANT_ABSORBS",
                "PAYER_SURCHARGE",
                "SPLIT",
            ];
            if OPTIONS.contains(&value.as_str()) {
                Some(value.clone())
            } else {
                issues.at_key(
                    "feeBearer",
                    "invalid_value",
                    "Invalid option: expected one of \"PAYER\"|\"MERCHANT\"|\"PLATFORM\"|\"MERCHANT_ABSORBS\"|\"PAYER_SURCHARGE\"|\"SPLIT\"",
                );
                None
            }
        }
        Some(other) => {
            issues.at_key(
                "feeBearer",
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(other)
                ),
            );
            None
        }
    };
    let application_id = optional_string(map, "applicationId", 64, &mut issues);
    let wallet_id = optional_string(map, "walletId", 64, &mut issues);
    let expires_at_raw = optional_string(map, "expiresAt", 64, &mut issues);
    let expires_at = match expires_at_raw.as_deref() {
        None => None,
        Some(raw) => match parse_js_date(raw) {
            Some(value) => Some(value),
            None => {
                issues.at_key("expiresAt", "invalid_format", "Invalid ISO date");
                None
            }
        },
    };
    let max_uses = optional_i32(map, "maxUses", 1, 1_000_000, &mut issues);
    let _active_slots = optional_i32(map, "activeSlots", 1, 100_000, &mut issues);
    let infinite_use = optional_bool(map, "infiniteUse", &mut issues);
    let allowed_rails = optional_string_array(map, "allowedRails", 0, 64, &mut issues);
    if let Some(rails) = &allowed_rails {
        if rails.len() > 50 {
            issues.at_key(
                "allowedRails",
                "too_big",
                "Too big: expected array to have <=50 items",
            );
        }
    }
    let redirect_url = match optional_string(map, "redirectUrl", 1000, &mut issues) {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim().to_owned();
            if is_http_url(&trimmed) {
                Some(trimmed)
            } else {
                issues.at_key("redirectUrl", "invalid_format", "Invalid URL");
                None
            }
        }
    };
    {
        if let Some(record) = optional_object(map, "metadata", &mut issues) {
            for key in record.keys() {
                if js_len(key) > 64 {
                    issues.at_key(
                        key,
                        "too_big",
                        "Too big: expected string to have <=64 characters",
                    );
                }
            }
        }
    }
    let _idempotency_key = match map.get("idempotencyKey") {
        None => None,
        Some(Value::String(value)) => {
            if check_len(&mut issues, "idempotencyKey", value, 8, 128) {
                Some(value.clone())
            } else {
                None
            }
        }
        Some(other) => {
            issues.at_key(
                "idempotencyKey",
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(other)
                ),
            );
            None
        }
    };
    if !issues.items.is_empty() {
        return Err(issues.error());
    }
    Ok(LinkBody {
        title: title.unwrap_or_default(),
        description,
        amount: amount.map(|(_, value)| value).unwrap_or_default(),
        currency: currency.unwrap_or_default(),
        fee_bearer,
        application_id,
        wallet_id,
        expires_at,
        max_uses,
        infinite_use,
        allowed_rails,
        redirect_url,
    })
}

/// The request body of an application create/patch.
#[derive(Debug)]
struct ApplicationBody {
    name: Option<String>,
    business_use_description: Option<String>,
    expected_monthly_volume: Option<Decimal>,
    assigned_wallet_id: Option<String>,
    rail_whitelist: Option<Vec<String>>,
    redirect_domain_allowlist: Option<Vec<String>>,
    status: Option<String>,
}

fn parse_application_body(body: &Value, create: bool) -> Result<ApplicationBody, ApiError> {
    const PATCH_KEYS: &[&str] = &[
        "name",
        "businessUseDescription",
        "expectedMonthlyVolume",
        "assignedWalletId",
        "railWhitelist",
        "redirectDomainAllowlist",
        "status",
    ];
    const CREATE_KEYS: &[&str] = &[
        "name",
        "businessUseDescription",
        "expectedMonthlyVolume",
        "assignedWalletId",
        "railWhitelist",
        "redirectDomainAllowlist",
    ];
    let allowed = if create { CREATE_KEYS } else { PATCH_KEYS };
    let mut issues = Issues::default();
    let Some(map) = object_body(body, &mut issues) else {
        return Err(issues.error());
    };
    reject_unknown(map, allowed, &mut issues);
    let name = if create {
        required_string(map, "name", 2, 160, &mut issues)
    } else {
        match map.get("name") {
            None => None,
            Some(Value::String(value)) => {
                if check_len(&mut issues, "name", value, 2, 160) {
                    Some(value.clone())
                } else {
                    None
                }
            }
            Some(other) => {
                issues.at_key(
                    "name",
                    "invalid_type",
                    format!(
                        "Invalid input: expected string, received {}",
                        json_type(other)
                    ),
                );
                None
            }
        }
    };
    let business_use_description =
        optional_string(map, "businessUseDescription", 2000, &mut issues);
    let expected_monthly_volume = optional_money(map, "expectedMonthlyVolume", 12, &mut issues);
    let assigned_wallet_id = if create {
        required_string(map, "assignedWalletId", 1, 64, &mut issues)
    } else {
        optional_string(map, "assignedWalletId", 64, &mut issues)
    };
    let rail_whitelist = optional_string_array(map, "railWhitelist", 1, 64, &mut issues);
    let redirect_domain_allowlist =
        optional_string_array(map, "redirectDomainAllowlist", 1, 200, &mut issues);
    let status = match map.get("status") {
        None => None,
        Some(Value::String(value)) => {
            if application_status_editable(value) {
                Some(value.clone())
            } else {
                issues.at_key(
                    "status",
                    "invalid_value",
                    "Invalid option: expected one of \"ACTIVE\"|\"SUSPENDED\"",
                );
                None
            }
        }
        Some(other) => {
            issues.at_key(
                "status",
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(other)
                ),
            );
            None
        }
    };
    if !issues.items.is_empty() {
        return Err(issues.error());
    }
    Ok(ApplicationBody {
        name,
        business_use_description,
        expected_monthly_volume,
        assigned_wallet_id,
        rail_whitelist,
        redirect_domain_allowlist,
        status,
    })
}

/// The request body of a cash-out (`cashoutDestinationSchema` + the wrapper).
#[derive(Debug)]
struct CashoutBody {
    wallet_id: String,
    amount_raw: String,
    amount: Decimal,
    currency: Option<String>,
    destination: Map<String, Value>,
    destination_with_verified: Value,
    idempotency_key: Option<String>,
}

fn parse_cashout_body(body: &Value) -> Result<CashoutBody, ApiError> {
    const ALLOWED: &[&str] = &[
        "walletId",
        "amount",
        "currency",
        "destinationBank",
        "idempotencyKey",
    ];
    const DESTINATION_KEYS: &[&str] = &[
        "bankName",
        "bank",
        "accountNumber",
        "iban",
        "accountHolder",
        "swift",
        "bankAccountId",
    ];
    let mut issues = Issues::default();
    let Some(map) = object_body(body, &mut issues) else {
        return Err(issues.error());
    };
    reject_unknown(map, ALLOWED, &mut issues);
    let wallet_id = required_string(map, "walletId", 1, 64, &mut issues);
    let amount = required_money(map, "amount", 14, &mut issues);
    let currency = optional_string(map, "currency", 3, &mut issues).and_then(|value| {
        if js_len(&value) == 3 {
            Some(value)
        } else {
            issues.at_key(
                "currency",
                "too_small",
                "Too small: expected string to have exactly 3 characters",
            );
            None
        }
    });
    let idempotency_key = match map.get("idempotencyKey") {
        None => None,
        Some(Value::String(value)) => {
            if check_len(&mut issues, "idempotencyKey", value, 8, 128) {
                Some(value.clone())
            } else {
                None
            }
        }
        Some(other) => {
            issues.at_key(
                "idempotencyKey",
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(other)
                ),
            );
            None
        }
    };
    let mut destination = Map::new();
    match map.get("destinationBank") {
        None => {
            issues.at_key(
                "destinationBank",
                "invalid_type",
                "Invalid input: expected object, received undefined",
            );
        }
        Some(Value::Object(raw)) => {
            issues.prefix = Some("destinationBank".to_owned());
            reject_unknown(raw, DESTINATION_KEYS, &mut issues);
            if let Some(value) = optional_string(raw, "bankName", 120, &mut issues) {
                if check_len(&mut issues, "bankName", &value, 2, 120) {
                    destination.insert("bankName".to_owned(), Value::String(value));
                }
            }
            if let Some(value) = optional_string(raw, "bank", 120, &mut issues) {
                if check_len(&mut issues, "bank", &value, 2, 120) {
                    destination.insert("bank".to_owned(), Value::String(value));
                }
            }
            if let Some(value) = optional_string(raw, "accountNumber", 40, &mut issues) {
                let valid = (4..=40).contains(&js_len(&value))
                    && value.chars().all(|character| {
                        character.is_ascii_alphanumeric() || character == '-' || character == ' '
                    });
                if valid {
                    destination.insert("accountNumber".to_owned(), Value::String(value));
                } else {
                    issues.at_key(
                        "accountNumber",
                        "invalid_format",
                        "Invalid string: must match pattern /^[0-9A-Za-z\\- ]{4,40}$/",
                    );
                }
            }
            if let Some(value) = optional_string(raw, "iban", 38, &mut issues) {
                if valid_iban(&value) {
                    destination.insert("iban".to_owned(), Value::String(value));
                } else {
                    issues.at_key(
                        "iban",
                        "invalid_format",
                        "Invalid string: must match pattern /^[A-Za-z]{2}[0-9]{2}[0-9A-Za-z ]{10,34}$/",
                    );
                }
            }
            if let Some(value) = optional_string(raw, "accountHolder", 140, &mut issues) {
                if check_len(&mut issues, "accountHolder", &value, 2, 140) {
                    destination.insert("accountHolder".to_owned(), Value::String(value));
                }
            }
            if let Some(value) = optional_string(raw, "swift", 11, &mut issues) {
                if valid_swift(&value) {
                    destination.insert("swift".to_owned(), Value::String(value));
                } else {
                    issues.at_key(
                        "swift",
                        "invalid_format",
                        "Invalid string: must match pattern /^[A-Za-z]{6}[A-Za-z0-9]{2}([A-Za-z0-9]{3})?$/",
                    );
                }
            }
            if let Some(value) = optional_string(raw, "bankAccountId", 64, &mut issues) {
                if check_len(&mut issues, "bankAccountId", &value, 1, 64) {
                    destination.insert("bankAccountId".to_owned(), Value::String(value));
                }
            }
            // `.refine(Boolean(value.accountNumber || value.iban), "an account number or an IBAN is required")`
            issues.prefix = None;
            if !destination.contains_key("accountNumber") && !destination.contains_key("iban") {
                issues.items.push(json!({
                    "path": ["destinationBank"],
                    "code": "custom",
                    "message": "an account number or an IBAN is required",
                }));
            }
        }
        Some(other) => {
            issues.at_key(
                "destinationBank",
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    json_type(other)
                ),
            );
        }
    }
    if !issues.items.is_empty() {
        return Err(issues.error());
    }
    let mut verified = destination.clone();
    verified.insert("payoutVerified".to_owned(), Value::Bool(true));
    let Some((amount_raw, amount)) = amount else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    Ok(CashoutBody {
        wallet_id: wallet_id.unwrap_or_default(),
        amount_raw,
        amount,
        currency,
        destination,
        destination_with_verified: Value::Object(verified),
        idempotency_key,
    })
}

fn valid_iban(value: &str) -> bool {
    let bytes = value.as_bytes();
    if !(14..=38).contains(&bytes.len()) {
        return false;
    }
    if !bytes[0].is_ascii_alphabetic() || !bytes[1].is_ascii_alphabetic() {
        return false;
    }
    if !bytes[2].is_ascii_digit() || !bytes[3].is_ascii_digit() {
        return false;
    }
    bytes[4..]
        .iter()
        .all(|byte| byte.is_ascii_alphanumeric() || *byte == b' ')
}

fn valid_swift(value: &str) -> bool {
    let bytes = value.as_bytes();
    (bytes.len() == 8 || bytes.len() == 11)
        && bytes[..6].iter().all(u8::is_ascii_alphabetic)
        && bytes[6..].iter().all(u8::is_ascii_alphanumeric)
}

/// The evidence body (`{ evidence: record, notes?: string }`).
fn parse_evidence_body(body: &Value) -> Result<Map<String, Value>, ApiError> {
    const ALLOWED: &[&str] = &["evidence", "notes"];
    let mut issues = Issues::default();
    let Some(map) = object_body(body, &mut issues) else {
        return Err(issues.error());
    };
    reject_unknown(map, ALLOWED, &mut issues);
    let Some(evidence) = optional_object(map, "evidence", &mut issues) else {
        if !map.contains_key("evidence") {
            issues.at_key(
                "evidence",
                "invalid_type",
                "Invalid input: expected object, received undefined",
            );
        }
        return Err(issues.error());
    };
    for key in evidence.keys() {
        if js_len(key) > 64 {
            issues.at_key(
                key,
                "too_big",
                "Too big: expected string to have <=64 characters",
            );
        }
    }
    let _notes = optional_string(map, "notes", 4000, &mut issues);
    if !issues.items.is_empty() {
        return Err(issues.error());
    }
    Ok(evidence.clone())
}

// ---------------------------------------------------------------------------------------------
// SQL row helpers
// ---------------------------------------------------------------------------------------------

fn decode_error(column: &str) -> ApiError {
    // The column name is schema metadata, never customer data.
    tracing::error!(column, "merchant commerce row could not be decoded");
    ApiError::server_error()
}

fn row_text(row: &PgRow, column: &str) -> Result<String, ApiError> {
    row.try_get::<String, _>(column)
        .map_err(|_| decode_error(column))
}

fn row_opt_text(row: &PgRow, column: &str) -> Result<Option<String>, ApiError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| decode_error(column))
}

fn row_uuid(row: &PgRow, column: &str) -> Result<Uuid, ApiError> {
    row.try_get::<Uuid, _>(column)
        .map_err(|_| decode_error(column))
}

fn row_opt_uuid(row: &PgRow, column: &str) -> Result<Option<Uuid>, ApiError> {
    row.try_get::<Option<Uuid>, _>(column)
        .map_err(|_| decode_error(column))
}

fn row_decimal(row: &PgRow, column: &str) -> Result<Decimal, ApiError> {
    row.try_get::<Decimal, _>(column)
        .map_err(|_| decode_error(column))
}

fn row_i64(row: &PgRow, column: &str) -> Result<i64, ApiError> {
    row.try_get::<i64, _>(column)
        .map_err(|_| decode_error(column))
}

fn row_opt_json(row: &PgRow, column: &str) -> Result<Option<Value>, ApiError> {
    row.try_get::<Option<Value>, _>(column)
        .map_err(|_| decode_error(column))
}

fn json_option(value: Option<Value>) -> Option<Value> {
    value.filter(|value| !value.is_null())
}

fn money4(value: Decimal) -> String {
    pg_types::Money4(value).to_fixed_4()
}

fn audit_outbox_enabled(state: &AppState) -> bool {
    state.pools.audit.is_some()
}

/// The `occurredAt` of an outbox payload (`toISOString()`).
fn iso_now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// `payouts.cashout_approval`: the platform cash-out maker-checker policy.
///
/// Shape: `{"requiresApproval": bool, "approvalThreshold": "1000.0000"}`. An absent setting (or a
/// database without it) means no approval, exactly like the pre-policy behaviour. The key is read
/// as a platform setting so an operator can tune the threshold without a deploy; it lives in the
/// settings registry once that definition is added (`pg-config/src/registry.rs`).
async fn cashout_approval_required(
    conn: &mut PgConnection,
    amount: Decimal,
) -> Result<bool, ApiError> {
    let value: Option<Value> = sqlx::query_scalar(
        "SELECT value_json FROM platform_settings
          WHERE key = 'payouts.cashout_approval' AND scope = 'PLATFORM' AND effective_from <= now()
          ORDER BY version DESC LIMIT 1",
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    Ok(cashout_approval_policy_says_required(
        value.as_ref(),
        amount,
    ))
}

/// The pure decision of [`cashout_approval_required`] (`None` = no policy configured).
fn cashout_approval_policy_says_required(value: Option<&Value>, amount: Decimal) -> bool {
    let Some(value) = value else {
        return false;
    };
    let requires = value
        .get("requiresApproval")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let threshold = value.get("approvalThreshold").and_then(|raw| match raw {
        Value::String(text) => text.trim().parse::<Decimal>().ok(),
        Value::Number(number) => number.to_string().parse::<Decimal>().ok(),
        _ => None,
    });
    requires || threshold.is_some_and(|threshold| amount >= threshold)
}

fn principal_user_uuid(principal: &Principal) -> Option<Uuid> {
    principal
        .user_id
        .as_deref()
        .and_then(|value| Uuid::parse_str(value).ok())
}

// ---------------------------------------------------------------------------------------------
// POST /internal/merchant/wallets
// ---------------------------------------------------------------------------------------------

#[derive(Debug)]
struct WalletBody {
    currency: String,
    label: Option<String>,
}

fn parse_wallet_body(body: &Value) -> Result<WalletBody, ApiError> {
    const ALLOWED: &[&str] = &["currency", "label"];
    let empty = Map::new();
    let mut issues = Issues::default();
    let map = match body {
        Value::Null => &empty,
        Value::Object(map) => map,
        other => {
            issues.at(
                &[],
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    json_type(other)
                ),
            );
            return Err(issues.error());
        }
    };
    reject_unknown(map, ALLOWED, &mut issues);
    let currency = match map.get("currency") {
        None => Some("LYD".to_owned()),
        Some(Value::String(value)) => {
            if check_len(&mut issues, "currency", value, 3, 3) {
                Some(value.clone())
            } else {
                None
            }
        }
        Some(other) => {
            issues.at_key(
                "currency",
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(other)
                ),
            );
            None
        }
    };
    let label = optional_string(map, "label", 80, &mut issues);
    if !issues.items.is_empty() {
        return Err(issues.error());
    }
    Ok(WalletBody {
        currency: currency.unwrap_or_else(|| "LYD".to_owned()),
        label: js_trimmed(label),
    })
}

pub fn create_wallet<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let setup = (|| {
            let (principal, merchant_id) = require_merchant_session(principal)?;
            assert_merchant_authority(principal, &["wallet:create"])?;
            Ok(merchant_id)
        })();
        let merchant_id = match setup {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let body = match read_body(request, payload).await {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let parsed = match parse_wallet_body(&body) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        match insert_wallet(state, merchant_id, &parsed).await {
            Ok(value) => json_response(StatusCode::CREATED, &value),
            Err(error) => error_response(request, error),
        }
    })
}

async fn insert_wallet(
    state: &AppState,
    merchant_id: Uuid,
    body: &WalletBody,
) -> Result<Value, ApiError> {
    let currency = body.currency.to_uppercase();
    let status = if state.config.execution_plane.as_str() == "SANDBOX" {
        "ACTIVE"
    } else {
        "PENDING"
    };
    let now = Utc::now().naive_utc();
    let gl_account_id = Uuid::now_v7();
    let wallet_id = Uuid::now_v7();
    let mut tx = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    sqlx::query(
        "INSERT INTO gl_accounts (id, created_at, updated_at, account_type, owner_id, currency, shard_count) \
         VALUES ($1, $2, $2, 'MERCHANT_WALLET'::\"GlAccountType\", $3, $4::char(3), 64)",
    )
    .bind(gl_account_id)
    .bind(now)
    .bind(merchant_id.to_string())
    .bind(&currency)
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    let row = sqlx::query(
        "INSERT INTO wallets \
           (id, created_at, updated_at, merchant_id, gl_account_id, currency, name, status) \
         VALUES ($1, $2, $2, $3, $4, $5::char(3), $6, $7::\"WalletStatus\") \
         RETURNING currency::text AS currency, status::text AS status",
    )
    .bind(wallet_id)
    .bind(now)
    .bind(merchant_id)
    .bind(gl_account_id)
    .bind(&currency)
    .bind(body.label.as_deref())
    .bind(status)
    .fetch_one(&mut *tx)
    .await
    .map_err(database_error)?;
    tx.commit().await.map_err(database_error)?;
    let currency = row_text(&row, "currency")?.trim().to_owned();
    Ok(json!({
        "id": wallet_id.to_string(),
        "currency": currency,
        "status": row_text(&row, "status")?,
    }))
}

// ---------------------------------------------------------------------------------------------
// POST /internal/merchant/applications
// PATCH /internal/merchant/applications/:id
// ---------------------------------------------------------------------------------------------

pub fn create_application<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let setup = (|| {
            let (principal, merchant_id) = require_merchant_session(principal)?;
            assert_merchant_authority(principal, &["application:manage"])?;
            Ok(merchant_id)
        })();
        let merchant_id = match setup {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let body = match read_body(request, payload).await {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let parsed = match parse_application_body(&body, true) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        match insert_application(state, merchant_id, &parsed).await {
            Ok(value) => json_response(StatusCode::CREATED, &value),
            Err(error) => error_response(request, error),
        }
    })
}

async fn insert_application(
    state: &AppState,
    merchant_id: Uuid,
    body: &ApplicationBody,
) -> Result<Value, ApiError> {
    let Some(name) = body.name.as_deref() else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    let Some(wallet_raw) = body.assigned_wallet_id.as_deref() else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    let Ok(wallet_id) = Uuid::parse_str(wallet_raw) else {
        return Err(ApiError::new(
            404,
            "WALLET_NOT_FOUND",
            "The assigned wallet does not exist",
        ));
    };
    let wallet: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM wallets WHERE id = $1 AND merchant_id = $2")
            .bind(wallet_id)
            .bind(merchant_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database_error)?;
    if wallet.is_none() {
        return Err(ApiError::new(
            404,
            "WALLET_NOT_FOUND",
            "The assigned wallet does not exist",
        ));
    }
    let merchant_status: Option<String> =
        sqlx::query_scalar("SELECT status::text FROM merchants WHERE id = $1")
            .bind(merchant_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database_error)?;
    let status = if state.config.execution_plane.as_str() == "SANDBOX"
        || merchant_status.as_deref() == Some("ACTIVE")
    {
        "ACTIVE"
    } else {
        "PENDING"
    };
    let application_id = Uuid::now_v7();
    let now = Utc::now().naive_utc();
    let rail_whitelist = body
        .rail_whitelist
        .as_ref()
        .map(|values| Value::Array(values.iter().cloned().map(Value::String).collect()));
    let redirect_allowlist = body
        .redirect_domain_allowlist
        .as_ref()
        .map(|values| Value::Array(values.iter().cloned().map(Value::String).collect()));
    let row = sqlx::query(
        "INSERT INTO applications \
           (id, created_at, updated_at, merchant_id, name, business_use_description, \
            expected_monthly_volume, assigned_wallet_id, rail_whitelist, \
            redirect_domain_allowlist, status) \
         VALUES ($1, $2, $2, $3, $4, $5, $6, $7, $8::jsonb, $9::jsonb, $10::\"ApplicationStatus\") \
         RETURNING name, status::text AS status",
    )
    .bind(application_id)
    .bind(now)
    .bind(merchant_id)
    .bind(name)
    .bind(body.business_use_description.as_deref())
    .bind(body.expected_monthly_volume.unwrap_or(Decimal::ZERO))
    .bind(wallet_id)
    .bind(json_option(rail_whitelist))
    .bind(json_option(redirect_allowlist))
    .bind(status)
    .fetch_one(&state.pools.main)
    .await
    .map_err(database_error)?;
    Ok(json!({
        "id": application_id.to_string(),
        "name": row_text(&row, "name")?,
        "status": row_text(&row, "status")?,
    }))
}

struct ApplicationRow {
    id: Uuid,
    merchant_id: Uuid,
    name: String,
    business_use_description: Option<String>,
    expected_monthly_volume: Decimal,
    assigned_wallet_id: Uuid,
    rail_whitelist: Option<Value>,
    redirect_domain_allowlist: Option<Value>,
    status: String,
    updated_at: Option<NaiveDateTime>,
}

async fn load_application(
    state: &AppState,
    merchant_id: Uuid,
    application_id: Uuid,
) -> Result<Option<ApplicationRow>, ApiError> {
    let row = sqlx::query(
        "SELECT id, merchant_id, name, business_use_description, expected_monthly_volume, \
                assigned_wallet_id, rail_whitelist, redirect_domain_allowlist, \
                status::text AS status, updated_at \
           FROM applications WHERE id = $1 AND merchant_id = $2",
    )
    .bind(application_id)
    .bind(merchant_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(ApplicationRow {
        id: row_uuid(&row, "id")?,
        merchant_id: row_uuid(&row, "merchant_id")?,
        name: row_text(&row, "name")?,
        business_use_description: row_opt_text(&row, "business_use_description")?,
        expected_monthly_volume: row_decimal(&row, "expected_monthly_volume")?,
        assigned_wallet_id: row_uuid(&row, "assigned_wallet_id")?,
        rail_whitelist: row_opt_json(&row, "rail_whitelist")?,
        redirect_domain_allowlist: row_opt_json(&row, "redirect_domain_allowlist")?,
        status: row_text(&row, "status")?,
        updated_at: row.try_get("updated_at").ok().flatten(),
    }))
}

pub fn patch_application<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let setup = (|| {
            let (principal, merchant_id) = require_merchant_session(principal)?;
            assert_merchant_authority(principal, &["application:manage"])?;
            let application_id = path_uuid(
                request,
                4,
                "APPLICATION_NOT_FOUND",
                "The application does not exist",
            )?;
            Ok((principal, merchant_id, application_id))
        })();
        let (principal, merchant_id, application_id) = match setup {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let body = match read_body(request, payload).await {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let parsed = match parse_application_body(&body, false) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let application = match load_application(state, merchant_id, application_id).await {
            Ok(Some(application)) => application,
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(
                        404,
                        "APPLICATION_NOT_FOUND",
                        "The application does not exist",
                    ),
                )
            }
            Err(error) => return error_response(request, error),
        };
        let scope = application_scope(principal);
        if let Err(error) = assert_application_in_scope(scope.as_deref(), Some(application.id)) {
            return error_response(request, error);
        }
        if let Some(wallet_raw) = parsed.assigned_wallet_id.as_deref() {
            let wallet_id = Uuid::parse_str(wallet_raw).ok();
            let owned = match wallet_id {
                Some(id) => sqlx::query_scalar::<_, Uuid>(
                    "SELECT id FROM wallets WHERE id = $1 AND merchant_id = $2",
                )
                .bind(id)
                .bind(merchant_id)
                .fetch_optional(&state.pools.main)
                .await
                .map_err(database_error),
                None => Ok(None),
            };
            match owned {
                Ok(Some(_)) => {}
                Ok(None) => {
                    return error_response(
                        request,
                        ApiError::new(
                            404,
                            "WALLET_NOT_FOUND",
                            "The assigned wallet does not exist",
                        ),
                    )
                }
                Err(error) => return error_response(request, error),
            }
        }
        let plane = state.config.execution_plane.as_str();
        if plane != "SANDBOX" && parsed.status.is_some() {
            return error_response(
                request,
                ApiError::new(
                    400,
                    "APPLICATION_STATUS_LIVE_MANAGED",
                    "An application status is changed by the platform review flow on Live",
                ),
            );
        }
        let sensitive = parsed.assigned_wallet_id.is_some()
            || parsed.rail_whitelist.is_some()
            || parsed.redirect_domain_allowlist.is_some();
        if sensitive && plane != "SANDBOX" {
            let pending_approval: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM approval_requests
                  WHERE subject_type = 'APPLICATION' AND subject_id = $1
                    AND state IN ('DRAFT'::\"ApprovalState\", 'PENDING_REVIEW'::\"ApprovalState\")
                  LIMIT 1",
            )
            .bind(application.id.to_string())
            .fetch_optional(&state.pools.main)
            .await
            .ok()
            .flatten();
            if let Some(pending_id) = pending_approval {
                return error_response(
                    request,
                    ApiError::new(
                        409,
                        "APPLICATION_APPROVAL_PENDING",
                        "An application change is already awaiting a checker",
                    )
                    .with_details(json!({ "approvalRequestId": pending_id.to_string() })),
                );
            }
            let mut approval_payload = body.as_object().cloned().unwrap_or_default();
            approval_payload.insert(
                "fromStatus".to_owned(),
                Value::String(application.status.clone()),
            );
            if let Some(updated_at) = application.updated_at {
                approval_payload.insert(
                    "baseUpdatedAt".to_owned(),
                    Value::String(crate::routes::admin_commerce::common::iso_naive(updated_at)),
                );
            }
            if let Some(domains) = &parsed.redirect_domain_allowlist {
                let mut clean: Vec<String> = domains
                    .iter()
                    .map(|d| d.trim().to_ascii_lowercase())
                    .filter(|d| !d.is_empty())
                    .collect();
                clean.sort();
                clean.dedup();
                approval_payload.insert(
                    "redirectDomainAllowlist".to_owned(),
                    Value::Array(clean.into_iter().map(Value::String).collect()),
                );
            }
            let maker = principal_user_uuid(principal).unwrap_or(application.merchant_id);
            let mut connection = match state.pools.main.acquire().await {
                Ok(value) => value,
                Err(error) => return error_response(request, database_error(error)),
            };
            match write_support::create_approval_on(
                &mut connection,
                maker,
                "APPLICATION",
                &application.id.to_string(),
                Value::Object(approval_payload),
                None,
                "STANDARD",
                None,
                Some(Utc::now() + chrono::Duration::days(7)),
                "PENDING_REVIEW",
            )
            .await
            {
                Ok(approval_id) => json_response(
                    StatusCode::ACCEPTED,
                    &json!({
                        "status": "PENDING_REVIEW",
                        "approvalRequestId": approval_id.to_string(),
                    }),
                ),
                Err(error) => error_response(request, error),
            }
        } else {
            match update_application(
                state,
                principal,
                merchant_id,
                &application,
                &parsed,
                plane == "SANDBOX",
            )
            .await
            {
                Ok(value) => json_ok(&value),
                Err(error) => error_response(request, error),
            }
        }
    })
}

async fn update_application(
    state: &AppState,
    principal: &Principal,
    merchant_id: Uuid,
    application: &ApplicationRow,
    body: &ApplicationBody,
    sandbox: bool,
) -> Result<Value, ApiError> {
    let name = body
        .name
        .clone()
        .unwrap_or_else(|| application.name.clone());
    let description = body
        .business_use_description
        .clone()
        .or_else(|| application.business_use_description.clone());
    let volume = body
        .expected_monthly_volume
        .unwrap_or(application.expected_monthly_volume);
    let assigned_wallet = body
        .assigned_wallet_id
        .as_deref()
        .and_then(|raw| Uuid::parse_str(raw).ok())
        .unwrap_or(application.assigned_wallet_id);
    let rail_whitelist = match &body.rail_whitelist {
        Some(values) => Some(Value::Array(
            values.iter().cloned().map(Value::String).collect(),
        )),
        None => application.rail_whitelist.clone(),
    };
    let redirect_allowlist = match &body.redirect_domain_allowlist {
        Some(values) => Some(Value::Array(
            values.iter().cloned().map(Value::String).collect(),
        )),
        None => application.redirect_domain_allowlist.clone(),
    };
    let status = body
        .status
        .clone()
        .unwrap_or_else(|| application.status.clone());
    let now = Utc::now().naive_utc();
    let mut tx = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    let row = sqlx::query(
        "UPDATE applications SET \
            name = $2, business_use_description = $3, expected_monthly_volume = $4, \
            assigned_wallet_id = $5, rail_whitelist = $6::jsonb, \
            redirect_domain_allowlist = $7::jsonb, status = $8::\"ApplicationStatus\", \
            updated_at = $9 \
          WHERE id = $1 \
          RETURNING name, status::text AS status",
    )
    .bind(application.id)
    .bind(&name)
    .bind(description.as_deref())
    .bind(volume)
    .bind(assigned_wallet)
    .bind(json_option(rail_whitelist.clone()))
    .bind(json_option(redirect_allowlist.clone()))
    .bind(&status)
    .bind(now)
    .fetch_one(&mut *tx)
    .await
    .map_err(database_error)?;
    if sandbox {
        let actor = AuditActor {
            id: principal_user_uuid(principal).unwrap_or(merchant_id),
            role: principal
                .role
                .clone()
                .unwrap_or_else(|| "MERCHANT_ADMIN".to_owned()),
            email: None,
            merchant_id: Some(merchant_id),
            request_id: None,
            client_ip: None,
            user_agent: None,
        };
        write_support::write_audit_on(
            &mut tx,
            &actor,
            audit_outbox_enabled(state),
            "SANDBOX_APPLICATION_UPDATED",
            "APPLICATION",
            &application.id.to_string(),
            json!({
                "status": application.status,
                "assignedWalletId": application.assigned_wallet_id.to_string(),
                "railWhitelist": application.rail_whitelist,
                "redirectDomainAllowlist": application.redirect_domain_allowlist,
            }),
            json!({
                "status": status,
                "assignedWalletId": assigned_wallet.to_string(),
                "railWhitelist": rail_whitelist,
                "redirectDomainAllowlist": redirect_allowlist,
            }),
        )
        .await?;
    }
    tx.commit().await.map_err(database_error)?;
    Ok(json!({
        "id": application.id.to_string(),
        "name": row_text(&row, "name")?,
        "status": row_text(&row, "status")?,
    }))
}

// ---------------------------------------------------------------------------------------------
// POST /internal/merchant/links · POST /internal/merchant/links/:id/cancel
// POST /internal/merchant/external/links · POST /internal/merchant/external/links/:key/cancel
// ---------------------------------------------------------------------------------------------

struct LinkRow {
    id: Uuid,
    key: String,
    amount: Decimal,
    currency: String,
    fee_bearer: String,
    state: String,
}

struct VisibleOutcome {
    rails: Vec<String>,
    excluded: Vec<Value>,
}

struct LinkContextRow {
    application_id: Uuid,
    assigned_wallet_id: Uuid,
    rail_whitelist: Option<Value>,
    redirect_domain_allowlist: Option<Value>,
    application_status: String,
    wallet_merchant_id: Option<Uuid>,
    wallet_currency: Option<String>,
    wallet_status: Option<String>,
    merchant_status: Option<String>,
    merchant_risk_tier: Option<String>,
}

pub fn create_link<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let setup = (|| {
            let (principal, merchant_id) = require_merchant_session(principal)?;
            assert_merchant_authority(principal, &["link:write"])?;
            Ok((principal, merchant_id))
        })();
        let (principal, merchant_id) = match setup {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let body = match read_body(request, payload).await {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let parsed = match parse_link_body(&body) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let scope = application_scope(principal);
        match insert_link(state, merchant_id, &parsed, scope.as_deref()).await {
            Ok((link, visible)) => json_response(
                StatusCode::CREATED,
                &json!({
                    "id": link.id.to_string(),
                    "key": link.key,
                    "amount": money4(link.amount),
                    "currency": link.currency,
                    "feeBearer": link.fee_bearer,
                    "state": link.state,
                    "visibleRails": visible.rails,
                    "excludedRails": visible.excluded,
                }),
            ),
            Err(error) => error_response(request, error),
        }
    })
}

pub fn create_external_link<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let setup = (|| {
            let (principal, merchant_id) = require_merchant_principal(principal)?;
            assert_merchant_authority(principal, &["link:write"])?;
            if principal.kind != pg_domain_auth::PrincipalKind::ApiToken {
                return Err(ApiError::new(
                    403,
                    "API_TOKEN_REQUIRED",
                    "An API access token is required for the external API",
                ));
            }
            Ok((principal, merchant_id))
        })();
        let (principal, merchant_id) = match setup {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let body = match read_body(request, payload).await {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let parsed = match parse_link_body(&body) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let scope = application_scope(principal);
        match insert_link(state, merchant_id, &parsed, scope.as_deref()).await {
            Ok((link, visible)) => json_response(
                StatusCode::CREATED,
                &json!({
                    "key": link.key,
                    "amount": money4(link.amount),
                    "currency": link.currency,
                    "feeBearer": link.fee_bearer,
                    "state": link.state,
                    "visibleRails": visible.rails,
                    "excludedRails": visible.excluded,
                }),
            ),
            Err(error) => error_response(request, error),
        }
    })
}

/// The shared `createLink` helper (`merchant.ts:2405-2554`).
async fn insert_link(
    state: &AppState,
    merchant_id: Uuid,
    body: &LinkBody,
    scope: Option<&[Uuid]>,
) -> Result<(LinkRow, VisibleOutcome), ApiError> {
    let context = load_link_context(state, merchant_id, body, scope).await?;
    if let Some(wallet_raw) = body.wallet_id.as_deref() {
        let assigned_wallet_id = context.assigned_wallet_id.to_string();
        if wallet_raw != assigned_wallet_id.as_str() {
            return Err(ApiError::new(
                409,
                "LINK_WALLET_MUST_MATCH_APPLICATION",
                "A payment link settles to the wallet assigned to its application",
            )
            .with_details(json!({
                "applicationId": context.application_id.to_string(),
                "applicationWalletId": context.assigned_wallet_id.to_string(),
                "requestedWalletId": wallet_raw,
            })));
        }
    }
    if context.wallet_merchant_id != Some(merchant_id) {
        return Err(ApiError::new(
            404,
            "WALLET_NOT_FOUND",
            "The settlement wallet does not exist",
        ));
    }
    let (Some(wallet_currency), Some(wallet_status)) = (
        context.wallet_currency.as_deref(),
        context.wallet_status.as_deref(),
    ) else {
        return Err(ApiError::new(
            404,
            "WALLET_NOT_FOUND",
            "The settlement wallet does not exist",
        ));
    };
    let link_currency = body.currency.trim().to_uppercase();
    if wallet_currency.trim().to_uppercase() != link_currency {
        return Err(ApiError::new(
            409,
            "LINK_WALLET_CURRENCY_MISMATCH",
            "The payment link currency must match its settlement wallet currency",
        )
        .with_details(json!({
            "linkCurrency": body.currency.to_uppercase(),
            "walletCurrency": wallet_currency,
        })));
    }
    // TS stores `body.currency.toUpperCase()`; the comparison above trims first.
    let stored_currency = body.currency.to_uppercase();
    let (Some(merchant_status_raw), Some(merchant_risk_tier)) = (
        context.merchant_status.as_deref(),
        context.merchant_risk_tier.as_deref(),
    ) else {
        return Err(ApiError::new(
            404,
            "MERCHANT_NOT_FOUND",
            "The merchant does not exist",
        ));
    };
    let plane = state.config.execution_plane.as_str();
    let merchant_status = if plane == "LIVE" {
        merchant_status_raw
    } else {
        "ACTIVE"
    };
    assert_commerce_active(
        Some(merchant_status),
        &context.application_status,
        wallet_status,
    )?;
    if let Some(redirect) = body.redirect_url.as_deref() {
        // S-SEC-08: an empty allowlist permits no redirect (fail closed); a stored link is
        // re-checked on the checkout summary as well. `400`, not the old `409`.
        let allowlist = context.redirect_domain_allowlist.as_ref();
        if !is_redirect_domain_allowed(Some(redirect), allowlist) {
            let allowed_hosts = allowlist
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            return Err(ApiError::new(
                400,
                "REDIRECT_DOMAIN_NOT_ALLOWED",
                "The redirect URL host is not on the application redirect allowlist",
            )
            .with_details(json!({ "allowedHosts": allowed_hosts })));
        }
    }
    validate_link_rails(
        context.rail_whitelist.as_ref(),
        body.allowed_rails.as_deref(),
    )?;
    let key = new_link_key(plane);
    let infinite_use = body.infinite_use.unwrap_or(false);
    let use_count = if infinite_use {
        1_000_000
    } else {
        body.max_uses.unwrap_or(1)
    };
    let rail_whitelist = body
        .allowed_rails
        .as_ref()
        .map(|rails| Value::Array(rails.iter().cloned().map(Value::String).collect()));
    let link_id = Uuid::now_v7();
    let now = Utc::now().naive_utc();
    // The link row and its `link.created` event commit together: the outbox fan-out turns the event
    // into the merchant event and webhook delivery, so a merchant that polls `/merchant/events`
    // never sees a link without its event.
    let mut tx = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    let row = sqlx::query(
        "INSERT INTO payment_links \
           (id, created_at, updated_at, key, title, description, application_id, wallet_id, \
            amount, currency, fee_bearer, infinite_use, use_count, redirect_url, rail_whitelist, \
            env, state, expires_at) \
         VALUES ($1, $2, $2, $3, $4, $5, $6, $7, $8, $9::char(3), $10::\"FeeBearer\", $11, \
                 $12, $13, $14::jsonb, $15::\"GatewayEnvironmentType\", \
                 'PENDING'::\"PaymentLinkState\", $16) \
         RETURNING amount, currency::text AS currency, fee_bearer::text AS fee_bearer, \
                   state::text AS state",
    )
    .bind(link_id)
    .bind(now)
    .bind(&key)
    .bind(body.title.trim())
    .bind(js_trimmed(body.description.clone()))
    .bind(context.application_id)
    .bind(context.assigned_wallet_id)
    .bind(body.amount)
    .bind(&stored_currency)
    .bind(normalize_fee_bearer(body.fee_bearer.as_deref()))
    .bind(infinite_use)
    .bind(use_count)
    .bind(body.redirect_url.as_deref())
    .bind(json_option(rail_whitelist.clone()))
    .bind(plane)
    .bind(body.expires_at.map(|value| value.naive_utc()))
    .fetch_one(&mut *tx)
    .await
    .map_err(database_error)?;
    write_support::enqueue_outbox_on(
        &mut tx,
        "link.created",
        "PAYMENT_LINK",
        &link_id.to_string(),
        Some(merchant_id),
        json!({
            "linkId": link_id.to_string(),
            "linkKey": key,
            "applicationId": context.application_id.to_string(),
            "amount": money4(body.amount),
            "currency": stored_currency,
            "createdAt": iso_now(),
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    let link = LinkRow {
        id: link_id,
        key,
        amount: row_decimal(&row, "amount")?,
        currency: row_text(&row, "currency")?.trim().to_owned(),
        fee_bearer: row_text(&row, "fee_bearer")?,
        state: row_text(&row, "state")?,
    };
    let visible = visible_rails_for_link(
        &state.pools.main,
        context.application_id,
        merchant_id,
        merchant_risk_tier,
        context.rail_whitelist.as_ref(),
        link.amount,
        &link.currency,
        rail_whitelist.as_ref(),
        plane,
    )
    .await?;
    Ok((link, visible))
}

fn validate_link_rails(
    application: Option<&Value>,
    selected: Option<&[String]>,
) -> Result<(), ApiError> {
    if let (Some(allowed), Some(codes)) = (application.and_then(Value::as_array), selected) {
        if codes.iter().any(|code| {
            !allowed
                .iter()
                .any(|entry| entry.as_str() == Some(code.as_str()))
        }) {
            return Err(ApiError::new(
                400,
                "INVALID_BODY",
                "Allowed rails must be a subset of the application rail whitelist",
            ));
        }
    }
    Ok(())
}

async fn load_link_context(
    state: &AppState,
    merchant_id: Uuid,
    body: &LinkBody,
    scope: Option<&[Uuid]>,
) -> Result<LinkContextRow, ApiError> {
    const LINK_CONTEXT_SELECT: &str =
        "SELECT a.id, a.assigned_wallet_id, a.rail_whitelist, a.redirect_domain_allowlist, \
                a.status::text AS application_status, \
                w.merchant_id AS wallet_merchant_id, w.currency::text AS wallet_currency, \
                w.status::text AS wallet_status, \
                m.status::text AS merchant_status, m.risk_tier::text AS merchant_risk_tier \
           FROM applications a \
           LEFT JOIN wallets w ON w.id = a.assigned_wallet_id \
           LEFT JOIN merchants m ON m.id = a.merchant_id ";
    let row = if let Some(raw) = body.application_id.as_deref() {
        let application_id = Uuid::parse_str(raw).map_err(|_| {
            ApiError::new(
                409,
                "APPLICATION_REQUIRED",
                "A merchant application is required before creating links",
            )
        })?;
        if let Some(scope) = scope {
            if !scope.contains(&application_id) {
                return Err(ApiError::new(
                    403,
                    "APP_SCOPE_VIOLATION",
                    "The principal is restricted to specific applications and this one is not among them",
                ));
            }
        }
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{LINK_CONTEXT_SELECT}WHERE a.id = $1 AND a.merchant_id = $2"
        )))
        .bind(application_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?
    } else if let Some(scope) = scope {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{LINK_CONTEXT_SELECT}WHERE a.merchant_id = $1 AND a.id = ANY($2::uuid[]) \
             ORDER BY a.created_at ASC, a.id ASC LIMIT 1"
        )))
        .bind(merchant_id)
        .bind(scope)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?
    } else {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{LINK_CONTEXT_SELECT}WHERE a.merchant_id = $1 \
             ORDER BY a.created_at ASC, a.id ASC LIMIT 1"
        )))
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?
    };
    let Some(row) = row else {
        return Err(ApiError::new(
            409,
            "APPLICATION_REQUIRED",
            "A merchant application is required before creating links",
        ));
    };
    Ok(LinkContextRow {
        application_id: row_uuid(&row, "id")?,
        assigned_wallet_id: row_uuid(&row, "assigned_wallet_id")?,
        rail_whitelist: row_opt_json(&row, "rail_whitelist")?,
        redirect_domain_allowlist: row_opt_json(&row, "redirect_domain_allowlist")?,
        application_status: row_text(&row, "application_status")?,
        wallet_merchant_id: row_opt_uuid(&row, "wallet_merchant_id")?,
        wallet_currency: row_opt_text(&row, "wallet_currency")?,
        wallet_status: row_opt_text(&row, "wallet_status")?,
        merchant_status: row_opt_text(&row, "merchant_status")?,
        merchant_risk_tier: row_opt_text(&row, "merchant_risk_tier")?,
    })
}

pub fn cancel_link<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let setup = (|| {
            let (principal, merchant_id) = require_merchant_session(principal)?;
            assert_merchant_authority(principal, &["link:write"])?;
            let link_id = path_uuid(
                request,
                4,
                "PAYMENT_LINK_NOT_FOUND",
                "The payment link does not exist",
            )?;
            Ok((principal, merchant_id, link_id))
        })();
        let (principal, merchant_id, link_id) = match setup {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let row = sqlx::query(
            "SELECT l.id, l.state::text AS state, l.application_id \
               FROM payment_links l \
               JOIN applications a ON a.id = l.application_id \
              WHERE l.id = $1 AND a.merchant_id = $2",
        )
        .bind(link_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await;
        let row = match row {
            Ok(Some(row)) => row,
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(
                        404,
                        "PAYMENT_LINK_NOT_FOUND",
                        "The payment link does not exist",
                    ),
                )
            }
            Err(error) => return error_response(request, database_error(error)),
        };
        let application_id = match row_uuid(&row, "application_id") {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        if let Err(error) = assert_application_in_scope(
            application_scope(principal).as_deref(),
            Some(application_id),
        ) {
            return error_response(request, error);
        }
        let state_value = match row_text(&row, "state") {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        if state_value == "COMPLETED" {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "PAYMENT_LINK_COMPLETED",
                    "A completed payment link cannot be cancelled",
                ),
            );
        }
        // The state change and `link.cancelled` commit together (`link.created` symmetry).
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        let updated = sqlx::query(
            "UPDATE payment_links SET state = 'CANCELLED'::\"PaymentLinkState\", updated_at = $2 \
              WHERE id = $1 RETURNING key, state::text AS state",
        )
        .bind(link_id)
        .bind(Utc::now().naive_utc())
        .fetch_one(&mut *tx)
        .await;
        let updated = match updated {
            Ok(updated) => updated,
            Err(error) => {
                let _ = tx.rollback().await;
                return error_response(request, database_error(error));
            }
        };
        let cancelled_key = match row_text(&updated, "key") {
            Ok(value) => value,
            Err(error) => {
                let _ = tx.rollback().await;
                return error_response(request, error);
            }
        };
        if let Err(error) = write_support::enqueue_outbox_on(
            &mut tx,
            "link.cancelled",
            "PAYMENT_LINK",
            &link_id.to_string(),
            Some(merchant_id),
            json!({
                "linkId": link_id.to_string(),
                "linkKey": cancelled_key,
                "cancelledAt": iso_now(),
            }),
        )
        .await
        {
            let _ = tx.rollback().await;
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        match row_text(&updated, "state") {
            Ok(state) => json_ok(&json!({ "id": link_id.to_string(), "state": state })),
            Err(error) => error_response(request, error),
        }
    })
}

pub fn cancel_external_link<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let setup = (|| {
            let (principal, merchant_id) = require_merchant_principal(principal)?;
            assert_merchant_authority(principal, &["link:write"])?;
            let key = path_segment(request, 5)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    ApiError::new(
                        404,
                        "PAYMENT_LINK_NOT_FOUND",
                        "The payment link does not exist",
                    )
                })?
                .to_owned();
            Ok((principal, merchant_id, key))
        })();
        let (principal, merchant_id, key) = match setup {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let scope = application_scope(principal);
        // S-SEC-02: the merchant predicate stays on both branches. TS narrows with
        // `withAppScope(request, { key, application: { merchantId } })`, so a stale or foreign
        // `app_scope_ids` entry can never reach another merchant's link.
        let row = if let Some(scope) = scope.as_deref() {
            sqlx::query(
                "SELECT l.id FROM payment_links l \
                   JOIN applications a ON a.id = l.application_id \
                  WHERE l.key = $1 AND a.merchant_id = $2 AND l.application_id = ANY($3::uuid[])",
            )
            .bind(&key)
            .bind(merchant_id)
            .bind(scope)
            .fetch_optional(&state.pools.main)
            .await
        } else {
            sqlx::query(
                "SELECT l.id FROM payment_links l \
                   JOIN applications a ON a.id = l.application_id \
                  WHERE l.key = $1 AND a.merchant_id = $2",
            )
            .bind(&key)
            .bind(merchant_id)
            .fetch_optional(&state.pools.main)
            .await
        };
        let row = match row {
            Ok(Some(row)) => row,
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(
                        404,
                        "PAYMENT_LINK_NOT_FOUND",
                        "The payment link does not exist",
                    ),
                )
            }
            Err(error) => return error_response(request, database_error(error)),
        };
        let link_id = match row_uuid(&row, "id") {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(tx) => tx,
            Err(error) => return error_response(request, database_error(error)),
        };
        let updated = sqlx::query(
            "UPDATE payment_links SET state = 'CANCELLED'::\"PaymentLinkState\", updated_at = $2 \
              WHERE id = $1 RETURNING key, state::text AS state",
        )
        .bind(link_id)
        .bind(Utc::now().naive_utc())
        .fetch_one(&mut *tx)
        .await;
        let updated = match updated {
            Ok(updated) => updated,
            Err(error) => {
                let _ = tx.rollback().await;
                return error_response(request, database_error(error));
            }
        };
        let updated_key = match row_text(&updated, "key") {
            Ok(value) => value,
            Err(error) => {
                let _ = tx.rollback().await;
                return error_response(request, error);
            }
        };
        let updated_state = match row_text(&updated, "state") {
            Ok(value) => value,
            Err(error) => {
                let _ = tx.rollback().await;
                return error_response(request, error);
            }
        };
        if let Err(error) = write_support::enqueue_outbox_on(
            &mut tx,
            "link.cancelled",
            "PAYMENT_LINK",
            &link_id.to_string(),
            Some(merchant_id),
            json!({
                "linkId": link_id.to_string(),
                "linkKey": updated_key,
                "cancelledAt": iso_now(),
            }),
        )
        .await
        {
            let _ = tx.rollback().await;
            return error_response(request, error);
        }
        if let Err(error) = tx.commit().await {
            return error_response(request, database_error(error));
        }
        json_ok(&json!({ "key": updated_key, "state": updated_state }))
    })
}

// ---------------------------------------------------------------------------------------------
// POST /internal/merchant/cashouts
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct CashoutRow {
    id: Uuid,
    state: String,
    wallet_id: Uuid,
    amount: Decimal,
}

enum CashoutOutcome {
    Created(CashoutRow),
    Replayed(CashoutRow),
    Raced,
}

pub fn create_cashout<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let setup = (|| {
            let (principal, merchant_id) = require_merchant_session(principal)?;
            assert_merchant_authority(principal, &["cashout:request"])?;
            Ok((principal, merchant_id))
        })();
        let (principal, merchant_id) = match setup {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let body = match read_body(request, payload).await {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let parsed = match parse_cashout_body(&body) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let header_key = request
            .headers()
            .get("idempotency-key")
            .and_then(|value| value.to_str().ok())
            .filter(|value| valid_idempotency_key(value))
            .map(str::to_owned);
        let Some(idempotency_key) = parsed.idempotency_key.clone().or(header_key) else {
            return error_response(
                request,
                ApiError::new(
                    400,
                    "IDEMPOTENCY_KEY_REQUIRED",
                    "An idempotency key (8 to 128 characters) is required to request a cash-out",
                ),
            );
        };
        if parsed.amount <= Decimal::ZERO {
            return error_response(
                request,
                ApiError::new(
                    400,
                    "CASHOUT_AMOUNT_INVALID",
                    "The cash-out amount must be greater than zero",
                ),
            );
        }
        let merchant = match sqlx::query(
            "SELECT status::text AS status, payout_account_hash, payout_bank_details_json \
               FROM merchants WHERE id = $1",
        )
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        {
            Ok(value) => value,
            Err(error) => return error_response(request, database_error(error)),
        };
        let Some(merchant) = merchant else {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "MERCHANT_NOT_ACTIVE",
                    "Cash-outs are only available to active merchants",
                ),
            );
        };
        let merchant_status = match row_text(&merchant, "status") {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        if merchant_status != "ACTIVE" {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "MERCHANT_NOT_ACTIVE",
                    "Cash-outs are only available to active merchants",
                ),
            );
        }
        let Ok(wallet_id) = Uuid::parse_str(&parsed.wallet_id) else {
            return error_response(
                request,
                ApiError::new(404, "WALLET_NOT_FOUND", "The wallet does not exist"),
            );
        };
        let wallet = match sqlx::query(
            "SELECT gl_account_id, status::text AS status, currency::text AS currency \
               FROM wallets WHERE id = $1 AND merchant_id = $2",
        )
        .bind(wallet_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        {
            Ok(value) => value,
            Err(error) => return error_response(request, database_error(error)),
        };
        let Some(wallet) = wallet else {
            return error_response(
                request,
                ApiError::new(404, "WALLET_NOT_FOUND", "The wallet does not exist"),
            );
        };
        let wallet_status = match row_text(&wallet, "status") {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        if wallet_status != "ACTIVE" {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "WALLET_NOT_ACTIVE",
                    "Cash-outs are only available from an active wallet",
                ),
            );
        }
        let wallet_currency = match row_text(&wallet, "currency") {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        if let Some(currency) = parsed.currency.as_deref() {
            if currency.to_uppercase() != wallet_currency {
                return error_response(
                    request,
                    ApiError::new(
                        400,
                        "CASHOUT_CURRENCY_MISMATCH",
                        "The cash-out currency must match the wallet currency",
                    ),
                );
            }
        }
        let gl_account_id = match row_uuid(&wallet, "gl_account_id") {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        // GAP-017: the destination is bound to the KYB-verified payout account. A legacy merchant
        // with bank details but a null hash gets it derived and backfilled instead of being locked out.
        let mut verified_hash = match row_opt_text(&merchant, "payout_account_hash") {
            Ok(value) => value.unwrap_or_default(),
            Err(error) => return error_response(request, error),
        };
        if verified_hash.trim().is_empty() {
            let bank_details = match row_opt_json(&merchant, "payout_bank_details_json") {
                Ok(value) => value.unwrap_or_default(),
                Err(error) => return error_response(request, error),
            };
            if let Some(derived) = payout_account_hash(Some(&bank_details)) {
                if let Err(error) = sqlx::query(
                    "UPDATE merchants SET payout_account_hash = $2, updated_at = $3 WHERE id = $1",
                )
                .bind(merchant_id)
                .bind(&derived)
                .bind(Utc::now().naive_utc())
                .execute(&state.pools.main)
                .await
                {
                    return error_response(request, database_error(error));
                }
                verified_hash = derived;
            }
        }
        if verified_hash.trim().is_empty() {
            return error_response(
                request,
                ApiError::new(
                    403,
                    "CASHOUT_PAYOUT_ACCOUNT_NOT_VERIFIED",
                    "No KYB-verified payout account is on record for this merchant, so a cash-out cannot be requested",
                ),
            );
        }
        let destination_value = Value::Object(parsed.destination.clone());
        let destination_hash = payout_account_hash(Some(&destination_value));
        if destination_hash.as_deref() != Some(verified_hash.trim()) {
            return error_response(
                request,
                ApiError::new(
                    403,
                    "CASHOUT_DESTINATION_NOT_VERIFIED",
                    "The destination account does not match the payout account verified during onboarding",
                ),
            );
        }
        match find_cashout_by_key(&state.pools.main, merchant_id, &idempotency_key).await {
            Ok(Some(existing)) => {
                return match replay_cashout(&existing, wallet_id, parsed.amount) {
                    Ok(response) => response,
                    Err(error) => error_response(request, error),
                }
            }
            Ok(None) => {}
            Err(error) => return error_response(request, error),
        }
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(value) => value,
            Err(error) => return error_response(request, database_error(error)),
        };
        let outcome = cashout_transaction(
            &mut tx,
            state,
            principal,
            merchant_id,
            wallet_id,
            gl_account_id,
            &wallet_currency,
            &parsed,
            &idempotency_key,
        )
        .await;
        let outcome = match outcome {
            Ok(value) => value,
            Err(error) => {
                let _ = tx.rollback().await;
                return error_response(request, error);
            }
        };
        match outcome {
            CashoutOutcome::Raced => {
                let _ = tx.rollback().await;
                match find_cashout_by_key(&state.pools.main, merchant_id, &idempotency_key).await {
                    Ok(Some(existing)) => match replay_cashout(&existing, wallet_id, parsed.amount)
                    {
                        Ok(response) => response,
                        Err(error) => error_response(request, error),
                    },
                    Ok(None) => error_response(
                        request,
                        ApiError::new(409, "CASHOUT_CONFLICT", "The cash-out could not be created"),
                    ),
                    Err(error) => error_response(request, error),
                }
            }
            CashoutOutcome::Created(row) => {
                if let Err(error) = tx.commit().await {
                    return error_response(request, database_error(error));
                }
                json_response(
                    StatusCode::CREATED,
                    &json!({ "id": row.id.to_string(), "state": row.state }),
                )
            }
            CashoutOutcome::Replayed(row) => {
                if let Err(error) = tx.commit().await {
                    return error_response(request, database_error(error));
                }
                match replay_cashout(&row, wallet_id, parsed.amount) {
                    Ok(response) => response,
                    Err(error) => error_response(request, error),
                }
            }
        }
    })
}

fn replay_cashout(
    row: &CashoutRow,
    wallet_id: Uuid,
    amount: Decimal,
) -> Result<HttpResponse, ApiError> {
    if row.wallet_id != wallet_id || row.amount != amount {
        return Err(ApiError::new(
            409,
            "IDEMPOTENCY_KEY_REUSED",
            "The idempotency key was already used for a different cash-out",
        ));
    }
    Ok(json_ok(&json!({
        "id": row.id.to_string(),
        "state": row.state,
        "idempotent": true,
    })))
}

async fn find_cashout_by_key(
    pool: &PgPool,
    merchant_id: Uuid,
    idempotency_key: &str,
) -> Result<Option<CashoutRow>, ApiError> {
    let row = sqlx::query(
        "SELECT id, state::text AS state, wallet_id, amount \
           FROM cashout_requests WHERE merchant_id = $1 AND idempotency_key = $2",
    )
    .bind(merchant_id)
    .bind(idempotency_key)
    .fetch_optional(pool)
    .await
    .map_err(database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(CashoutRow {
        id: row_uuid(&row, "id")?,
        state: row_text(&row, "state")?,
        wallet_id: row_uuid(&row, "wallet_id")?,
        amount: row_decimal(&row, "amount")?,
    }))
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    match error {
        sqlx::Error::Database(database) => database.code().as_deref() == Some("23505"),
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
async fn cashout_transaction(
    conn: &mut PgConnection,
    state: &AppState,
    principal: &Principal,
    merchant_id: Uuid,
    wallet_id: Uuid,
    gl_account_id: Uuid,
    wallet_currency: &str,
    body: &CashoutBody,
    idempotency_key: &str,
) -> Result<CashoutOutcome, ApiError> {
    // Re-check the key before the wallet lock: a concurrent retry must replay the winner, not join
    // its balance reservation.
    let existing = sqlx::query(
        "SELECT id, state::text AS state, wallet_id, amount \
           FROM cashout_requests WHERE merchant_id = $1 AND idempotency_key = $2",
    )
    .bind(merchant_id)
    .bind(idempotency_key)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    if let Some(row) = existing {
        return Ok(CashoutOutcome::Replayed(CashoutRow {
            id: row_uuid(&row, "id")?,
            state: row_text(&row, "state")?,
            wallet_id: row_uuid(&row, "wallet_id")?,
            amount: row_decimal(&row, "amount")?,
        }));
    }
    // Wallet debits are serialized by the transaction-scoped advisory lock, taken FIRST, before
    // any shard row (GAP-200). TS `lockWalletLedgerBalance` then sums every shard.
    let ledger_balance = pg_ledger::lock_wallet_ledger_balance(&mut *conn, gl_account_id)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "wallet balance lock failed");
            ApiError::server_error()
        })?;
    let reserved: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount), 0) FROM cashout_requests \
          WHERE wallet_id = $1 AND state IN ('PENDING', 'PROCESSING')",
    )
    .bind(wallet_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(database_error)?;
    if ledger_balance - reserved < body.amount {
        let raced = sqlx::query(
            "SELECT id, state::text AS state, wallet_id, amount \
               FROM cashout_requests WHERE merchant_id = $1 AND idempotency_key = $2",
        )
        .bind(merchant_id)
        .bind(idempotency_key)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?;
        if let Some(row) = raced {
            return Ok(CashoutOutcome::Replayed(CashoutRow {
                id: row_uuid(&row, "id")?,
                state: row_text(&row, "state")?,
                wallet_id: row_uuid(&row, "wallet_id")?,
                amount: row_decimal(&row, "amount")?,
            }));
        }
        return Err(ApiError::new(
            409,
            "INSUFFICIENT_BALANCE",
            "The available balance does not cover this cash-out",
        ));
    }
    let cashout_id = Uuid::now_v7();
    let now = Utc::now().naive_utc();
    let row = sqlx::query(
        "INSERT INTO cashout_requests \
           (id, created_at, updated_at, merchant_id, wallet_id, amount, destination_bank_json, \
            state, idempotency_key, requested_by_user_id) \
         VALUES ($1, $2, $2, $3, $4, $5, $6::jsonb, 'PENDING'::\"CashoutState\", $7, $8) \
         RETURNING id, state::text AS state, wallet_id, amount",
    )
    .bind(cashout_id)
    .bind(now)
    .bind(merchant_id)
    .bind(wallet_id)
    .bind(body.amount)
    .bind(body.destination_with_verified.clone())
    .bind(idempotency_key)
    .bind(principal_user_uuid(principal))
    .fetch_optional(&mut *conn)
    .await;
    let row = match row {
        Ok(Some(row)) => row,
        Ok(None) => return Err(ApiError::server_error()),
        Err(error) if is_unique_violation(&error) => return Ok(CashoutOutcome::Raced),
        Err(error) => return Err(database_error(error)),
    };
    let actor = AuditActor {
        id: principal_user_uuid(principal).unwrap_or(merchant_id),
        role: principal
            .role
            .clone()
            .unwrap_or_else(|| "MERCHANT_API".to_owned()),
        email: None,
        merchant_id: Some(merchant_id),
        request_id: None,
        client_ip: None,
        user_agent: None,
    };
    write_support::write_audit_on(
        &mut *conn,
        &actor,
        audit_outbox_enabled(state),
        "CASHOUT_REQUESTED",
        "CASHOUT_REQUEST",
        &cashout_id.to_string(),
        json!({}),
        json!({
            "walletId": wallet_id.to_string(),
            "amount": body.amount_raw,
            "payoutVerified": true,
        }),
    )
    .await?;
    // `cashout.requested` in the same transaction as the request: the outbox fan-out turns it into
    // the merchant event and webhook delivery.
    write_support::enqueue_outbox_on(
        &mut *conn,
        "cashout.requested",
        "CASHOUT_REQUEST",
        &cashout_id.to_string(),
        Some(merchant_id),
        json!({
            "cashoutId": cashout_id.to_string(),
            "walletId": wallet_id.to_string(),
            "amount": body.amount_raw,
            "currency": wallet_currency.to_uppercase(),
            "state": "PENDING",
            "occurredAt": iso_now(),
        }),
    )
    .await?;
    // Maker-checker when the platform policy asks for it (`payouts.cashout_approval`). The
    // `CASHOUT_REQUEST` approval is linked by `subject_id` = the cash-out id; the cash-out stays
    // PENDING until the checker executes it. An API-token caller has no user to be the maker, so
    // the policy can only apply to an interactive session.
    if let Some(maker_id) = principal_user_uuid(principal) {
        if cashout_approval_required(&mut *conn, body.amount).await? {
            write_support::create_approval_on(
                &mut *conn,
                maker_id,
                "CASHOUT_REQUEST",
                &cashout_id.to_string(),
                json!({
                    "cashoutId": cashout_id.to_string(),
                    "walletId": wallet_id.to_string(),
                    "merchantId": merchant_id.to_string(),
                    "amount": body.amount_raw,
                    "currency": wallet_currency.to_uppercase(),
                    "destinationHash": payout_account_hash(Some(&body.destination_with_verified)),
                    "policy": "payouts.cashout_approval",
                }),
                Some("Cash-out above the maker-checker policy"),
                "STANDARD",
                None,
                Some(Utc::now() + chrono::Duration::hours(72)),
                "PENDING_REVIEW",
            )
            .await?;
        }
    }
    Ok(CashoutOutcome::Created(CashoutRow {
        id: row_uuid(&row, "id")?,
        state: row_text(&row, "state")?,
        wallet_id: row_uuid(&row, "wallet_id")?,
        amount: row_decimal(&row, "amount")?,
    }))
}

// ---------------------------------------------------------------------------------------------
// POST /internal/merchant/disputes/:id/evidence
// ---------------------------------------------------------------------------------------------

pub fn submit_dispute_evidence<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let setup = (|| {
            let (principal, merchant_id) = require_merchant_session(principal)?;
            assert_merchant_authority(principal, &["dispute:respond"])?;
            let dispute_id = path_uuid(
                request,
                4,
                "DISPUTE_NOT_FOUND",
                "The dispute does not exist",
            )?;
            Ok((principal, merchant_id, dispute_id))
        })();
        let (principal, merchant_id, dispute_id) = match setup {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let body = match read_body(request, payload).await {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let evidence = match parse_evidence_body(&body) {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let scope = application_scope(principal);
        let dispute = match load_dispute(state, merchant_id, dispute_id, scope.as_deref()).await {
            Ok(Some(value)) => value,
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(404, "DISPUTE_NOT_FOUND", "The dispute does not exist"),
                )
            }
            Err(error) => return error_response(request, error),
        };
        if !evidence_open(&dispute.status) {
            return error_response(
                request,
                ApiError::new(
                    409,
                    "DISPUTE_NOT_ACCEPTING_EVIDENCE",
                    "The dispute is not accepting evidence",
                )
                .with_details(json!({ "status": dispute.status })),
            );
        }
        let merged = merge_evidence(dispute.evidence_json.as_ref(), &evidence);
        match sqlx::query(
            "UPDATE disputes SET status = 'EVIDENCE_SUBMITTED'::\"DisputeStatus\", \
                    evidence_json = $2::jsonb, updated_at = $3 \
              WHERE id = $1 AND status IN ('OPENED', 'EVIDENCE_REQUESTED')",
        )
        .bind(dispute_id)
        .bind(Value::Object(merged))
        .bind(Utc::now().naive_utc())
        .execute(&state.pools.main)
        .await
        {
            Ok(result) if result.rows_affected() == 1 => json_ok(&json!({
                "id": dispute.id.to_string(),
                "status": "EVIDENCE_SUBMITTED",
            })),
            Ok(_) => error_response(
                request,
                ApiError::new(
                    409,
                    "DISPUTE_NOT_ACCEPTING_EVIDENCE",
                    "The dispute is not accepting evidence",
                ),
            ),
            Err(error) => error_response(request, database_error(error)),
        }
    })
}

struct DisputeRow {
    id: Uuid,
    status: String,
    evidence_json: Option<Value>,
}

async fn load_dispute(
    state: &AppState,
    merchant_id: Uuid,
    dispute_id: Uuid,
    scope: Option<&[Uuid]>,
) -> Result<Option<DisputeRow>, ApiError> {
    let row = if let Some(scope) = scope {
        sqlx::query(
            "SELECT d.id, d.status::text AS status, d.evidence_json \
               FROM disputes d \
               JOIN payment_attempts pa ON pa.id = d.attempt_id \
              WHERE d.id = $1 AND pa.merchant_id = $2 AND pa.application_id = ANY($3::uuid[])",
        )
        .bind(dispute_id)
        .bind(merchant_id)
        .bind(scope)
        .fetch_optional(&state.pools.main)
        .await
    } else {
        sqlx::query(
            "SELECT d.id, d.status::text AS status, d.evidence_json \
               FROM disputes d \
               JOIN payment_attempts pa ON pa.id = d.attempt_id \
              WHERE d.id = $1 AND pa.merchant_id = $2",
        )
        .bind(dispute_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
    };
    let row = row.map_err(database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(DisputeRow {
        id: row_uuid(&row, "id")?,
        status: row_text(&row, "status")?,
        evidence_json: row_opt_json(&row, "evidence_json")?,
    }))
}

fn merge_evidence(existing: Option<&Value>, evidence: &Map<String, Value>) -> Map<String, Value> {
    let mut merged = existing
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (key, value) in evidence {
        merged.insert(key.clone(), value.clone());
    }
    merged
}

// ---------------------------------------------------------------------------------------------
// POST   /internal/merchant/disputes/:id/attachments
// DELETE /internal/merchant/disputes/:id/attachments/:attachmentId
// ---------------------------------------------------------------------------------------------

pub fn upload_dispute_attachment<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let setup = (|| {
            let (principal, merchant_id) = require_merchant_session(principal)?;
            assert_merchant_authority(principal, &["dispute:respond"])?;
            let dispute_id = path_uuid(
                request,
                4,
                "DISPUTE_NOT_FOUND",
                "The dispute does not exist",
            )?;
            Ok((principal, merchant_id, dispute_id))
        })();
        let (principal, merchant_id, dispute_id) = match setup {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let scope = application_scope(principal);
        match load_dispute_id(state, merchant_id, dispute_id, scope.as_deref()).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(404, "DISPUTE_NOT_FOUND", "The dispute does not exist"),
                )
            }
            Err(error) => return error_response(request, error),
        }
        let bytes = match http::read_payload(payload, RAW_DISPUTE_ATTACHMENT_LIMIT).await {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        if bytes.is_empty() {
            return error_response(
                request,
                ApiError::new(400, "UPLOAD_REQUIRED", "An evidence file is required"),
            );
        }
        let metadata_value = match request
            .headers()
            .get("x-upload-metadata")
            .and_then(|value| value.to_str().ok())
        {
            None => Value::Object(Map::new()),
            Some(header) => match decode_base64url(header)
                .and_then(|decoded| String::from_utf8(decoded).ok())
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            {
                Some(value) => value,
                None => {
                    return error_response(
                        request,
                        ApiError::new(
                            400,
                            "UPLOAD_METADATA_INVALID",
                            "The upload metadata is not valid JSON",
                        ),
                    )
                }
            },
        };
        let metadata_map = metadata_value.as_object().cloned().unwrap_or_default();
        let file_name = request
            .headers()
            .get("x-upload-filename")
            .and_then(|value| value.to_str().ok())
            .map(percent_decode)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "evidence".to_owned());
        let label = metadata_map
            .get("label")
            .filter(|value| !value.is_null())
            .map_or_else(|| file_name.clone(), js_string);
        let label = take_js_chars(&label, 255);
        let claimed_mime = request
            .headers()
            .get("x-upload-content-type")
            .and_then(|value| value.to_str().ok());
        let actor_id = principal
            .user_id
            .clone()
            .unwrap_or_else(|| merchant_id.to_string());
        let staged = match stage_dispute_evidence(
            &state.pools.main,
            bytes.as_ref(),
            &file_name,
            claimed_mime,
            merchant_id,
            &actor_id,
            json!({ "disputeId": dispute_id.to_string(), "label": label }),
        )
        .await
        {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let mut tx = match begin_merchant_tx(state, merchant_id).await {
            Ok(value) => value,
            Err(error) => {
                discard_staged(&state.pools.main, staged.object_id).await;
                return error_response(request, database_error(error));
            }
        };
        let uploaded_by = principal
            .user_id
            .clone()
            .unwrap_or_else(|| merchant_id.to_string());
        let attachment = insert_attachment(
            &mut tx,
            dispute_id,
            merchant_id,
            staged.object_id,
            &label,
            &uploaded_by,
            &actor_id,
        )
        .await;
        match attachment {
            Ok(value) => match tx.commit().await {
                Ok(()) => json_response(StatusCode::CREATED, &json!({ "attachment": value })),
                Err(error) => {
                    discard_staged(&state.pools.main, staged.object_id).await;
                    error_response(request, database_error(error))
                }
            },
            Err(error) => {
                let _ = tx.rollback().await;
                discard_staged(&state.pools.main, staged.object_id).await;
                error_response(request, error)
            }
        }
    })
}

pub fn delete_dispute_attachment<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let setup = (|| {
            let (principal, merchant_id) = require_merchant_session(principal)?;
            assert_merchant_authority(principal, &["dispute:respond"])?;
            let dispute_id = path_uuid(
                request,
                4,
                "DISPUTE_NOT_FOUND",
                "The dispute does not exist",
            )?;
            let attachment_id = path_uuid(
                request,
                6,
                "DISPUTE_ATTACHMENT_NOT_FOUND",
                "The dispute attachment does not exist",
            )?;
            Ok((principal, merchant_id, dispute_id, attachment_id))
        })();
        let (principal, merchant_id, dispute_id, attachment_id) = match setup {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let scope = application_scope(principal);
        match load_dispute_id(state, merchant_id, dispute_id, scope.as_deref()).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(404, "DISPUTE_NOT_FOUND", "The dispute does not exist"),
                )
            }
            Err(error) => return error_response(request, error),
        }
        let row = sqlx::query(
            "SELECT id, storage_object_id FROM dispute_attachments \
              WHERE id = $1 AND dispute_id = $2 AND merchant_id = $3",
        )
        .bind(attachment_id)
        .bind(dispute_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await;
        let row = match row {
            Ok(Some(row)) => row,
            Ok(None) => {
                return error_response(
                    request,
                    ApiError::new(
                        404,
                        "DISPUTE_ATTACHMENT_NOT_FOUND",
                        "The dispute attachment does not exist",
                    ),
                )
            }
            Err(error) => return error_response(request, database_error(error)),
        };
        let object_id = match row_uuid(&row, "storage_object_id") {
            Ok(value) => value,
            Err(error) => return error_response(request, error),
        };
        let actor_id = principal
            .user_id
            .clone()
            .unwrap_or_else(|| merchant_id.to_string());
        let mut tx = match state.pools.main.begin().await {
            Ok(value) => value,
            Err(error) => return error_response(request, database_error(error)),
        };
        let delete = sqlx::query("DELETE FROM dispute_attachments WHERE id = $1")
            .bind(attachment_id)
            .execute(&mut *tx)
            .await;
        if let Err(error) = delete {
            let _ = tx.rollback().await;
            return error_response(request, database_error(error));
        }
        if let Err(error) = release_attachment_lock(
            &mut tx,
            object_id,
            &attachment_id.to_string(),
            &actor_id,
            "DISPUTE_ATTACHMENT_DELETED",
        )
        .await
        {
            let _ = tx.rollback().await;
            return error_response(request, error);
        }
        match tx.commit().await {
            Ok(()) => json_ok(&json!({
                "id": attachment_id.to_string(),
                "deleted": true,
            })),
            Err(error) => error_response(request, database_error(error)),
        }
    })
}

async fn load_dispute_id(
    state: &AppState,
    merchant_id: Uuid,
    dispute_id: Uuid,
    scope: Option<&[Uuid]>,
) -> Result<Option<Uuid>, ApiError> {
    let row = if let Some(scope) = scope {
        sqlx::query(
            "SELECT d.id FROM disputes d \
               JOIN payment_attempts pa ON pa.id = d.attempt_id \
              WHERE d.id = $1 AND pa.merchant_id = $2 AND pa.application_id = ANY($3::uuid[])",
        )
        .bind(dispute_id)
        .bind(merchant_id)
        .bind(scope)
        .fetch_optional(&state.pools.main)
        .await
    } else {
        sqlx::query(
            "SELECT d.id FROM disputes d \
               JOIN payment_attempts pa ON pa.id = d.attempt_id \
              WHERE d.id = $1 AND pa.merchant_id = $2",
        )
        .bind(dispute_id)
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
    };
    let row = row.map_err(database_error)?;
    row.map(|row| row_uuid(&row, "id")).transpose()
}

/// Insert the attachment row, take the `DISPUTE_ATTACHMENT` holder lock and read the response row.
#[allow(clippy::too_many_arguments)]
async fn insert_attachment(
    conn: &mut PgConnection,
    dispute_id: Uuid,
    merchant_id: Uuid,
    object_id: Uuid,
    label: &str,
    uploaded_by: &str,
    actor_id: &str,
) -> Result<Value, ApiError> {
    let attachment_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO dispute_attachments \
           (id, dispute_id, merchant_id, storage_object_id, label, uploaded_by_id) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(attachment_id)
    .bind(dispute_id)
    .bind(merchant_id)
    .bind(object_id)
    .bind(label)
    .bind(uploaded_by)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    bind_attachment_lock(&mut *conn, object_id, &attachment_id.to_string(), actor_id).await?;
    let row = sqlx::query(
        "SELECT a.id, a.dispute_id, a.label, a.uploaded_by_id, a.created_at, \
                s.original_filename, s.detected_mime_type, s.byte_size, s.sha256_hex, \
                s.status::text AS status, s.av_scan_status::text AS av_scan_status \
           FROM dispute_attachments a \
           JOIN storage_objects s ON s.id = a.storage_object_id \
          WHERE a.id = $1",
    )
    .bind(attachment_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(database_error)?;
    attachment_json(&row)
}

fn attachment_json(row: &PgRow) -> Result<Value, ApiError> {
    let created_at = row
        .try_get::<DateTime<Utc>, _>("created_at")
        .map_err(|_| decode_error("created_at"))?;
    Ok(json!({
        "id": row_uuid(row, "id")?.to_string(),
        "disputeId": row_uuid(row, "dispute_id")?.to_string(),
        "label": row_text(row, "label")?,
        "uploadedById": row_text(row, "uploaded_by_id")?,
        "createdAt": pg_types::JsDate(created_at).to_iso_string(),
        "fileName": row_opt_text(row, "original_filename")?,
        "mimeType": row_text(row, "detected_mime_type")?,
        "byteSize": row_i64(row, "byte_size")?.to_string(),
        "sha256": row_text(row, "sha256_hex")?,
        "status": row_text(row, "status")?,
        "avScanStatus": row_text(row, "av_scan_status")?,
    }))
}

/// `routeClient.bind(...)` with `autoPromoteIfNoAvRequired: false`.
async fn bind_attachment_lock(
    conn: &mut PgConnection,
    object_id: Uuid,
    holder_id: &str,
    actor_id: &str,
) -> Result<(), ApiError> {
    // Serialize with the GC claim: a lock must never be inserted after the GC re-check.
    let object = sqlx::query(
        "SELECT status::text AS status, gc_claim_token, gc_eligible_at \
           FROM storage_objects WHERE id = $1 FOR UPDATE",
    )
    .bind(object_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    let Some(object) = object else {
        return Err(ApiError::new(
            404,
            "STORAGE_OBJECT_NOT_FOUND",
            format!("StorageObject {object_id} not found"),
        ));
    };
    let status = row_text(&object, "status")?;
    if status == "PURGED" || status == "QUARANTINE_REJECTED" {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_PURGED",
            format!("Cannot bind lock to {status} object {object_id}"),
        ));
    }
    if object
        .try_get::<Option<Uuid>, _>("gc_claim_token")
        .map_err(|_| decode_error("gc_claim_token"))?
        .is_some()
    {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_GC_IN_PROGRESS",
            format!("Cannot bind lock to object {object_id} while it is being collected"),
        ));
    }
    sqlx::query(
        "INSERT INTO storage_object_locks \
           (id, object_id, holder_type, holder_id, retention_floor_until, \
            acquired_by_actor_id, acquired_reason) \
         VALUES ($1, $2, 'DISPUTE_ATTACHMENT', $3, NULL, $4, 'DISPUTE_EVIDENCE_UPLOAD') \
         ON CONFLICT (object_id, holder_type, holder_id) DO UPDATE SET \
           released_at = NULL, released_by_actor_id = NULL, release_reason = NULL, \
           acquired_by_actor_id = EXCLUDED.acquired_by_actor_id, \
           acquired_reason = EXCLUDED.acquired_reason, acquired_at = now(), \
           retention_floor_until = COALESCE(EXCLUDED.retention_floor_until, \
                                            storage_object_locks.retention_floor_until)",
    )
    .bind(Uuid::new_v4())
    .bind(object_id)
    .bind(holder_id)
    .bind(actor_id)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    let gc_eligible = object
        .try_get::<Option<DateTime<Utc>>, _>("gc_eligible_at")
        .map_err(|_| decode_error("gc_eligible_at"))?;
    if status == "STAGING" {
        sqlx::query(
            "UPDATE storage_objects \
                SET status = 'QUARANTINE_PENDING_AV'::\"StorageObjectStatus\", \
                    gc_eligible_at = NULL, updated_at = now() \
              WHERE id = $1",
        )
        .bind(object_id)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    } else if gc_eligible.is_some() {
        sqlx::query(
            "UPDATE storage_objects SET gc_eligible_at = NULL, updated_at = now() WHERE id = $1",
        )
        .bind(object_id)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    }
    Ok(())
}

/// `routeClient.release(...)`: release the lock and, when none remain, stamp the GC grace window.
async fn release_attachment_lock(
    conn: &mut PgConnection,
    object_id: Uuid,
    holder_id: &str,
    actor_id: &str,
    reason: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE storage_object_locks \
            SET released_at = now(), released_by_actor_id = $3, release_reason = $4 \
          WHERE object_id = $1 AND holder_type = 'DISPUTE_ATTACHMENT' AND holder_id = $2 \
            AND released_at IS NULL",
    )
    .bind(object_id)
    .bind(holder_id)
    .bind(actor_id)
    .bind(reason)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    let remaining: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM storage_object_locks WHERE object_id = $1 AND released_at IS NULL",
    )
    .bind(object_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(database_error)?;
    if remaining == 0 {
        let object = sqlx::query(
            "SELECT status::text AS status, retain_until FROM storage_objects WHERE id = $1",
        )
        .bind(object_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database_error)?;
        if let Some(object) = object {
            let status = row_text(&object, "status")?;
            if status != "PURGED" {
                let retain_until = object
                    .try_get::<Option<DateTime<Utc>>, _>("retain_until")
                    .map_err(|_| decode_error("retain_until"))?;
                let now = Utc::now();
                let grace = now + chrono::Duration::hours(gc_grace_hours());
                let eligible = match retain_until {
                    Some(retain) if retain > grace => retain,
                    _ => grace,
                };
                sqlx::query(
                    "UPDATE storage_objects SET gc_eligible_at = $2, updated_at = now() \
                      WHERE id = $1",
                )
                .bind(object_id)
                .bind(eligible)
                .execute(&mut *conn)
                .await
                .map_err(database_error)?;
            }
        }
    }
    Ok(())
}

fn gc_grace_hours() -> i64 {
    std::env::var("OBJECT_STORAGE_GC_GRACE_HOURS")
        .ok()
        .and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|hours| *hours >= 0)
        .unwrap_or(24)
}

// ---------------------------------------------------------------------------------------------
// Object-storage staging (SDK `stageUploadInternal` + `discardStaged`)
// ---------------------------------------------------------------------------------------------

struct StagedObject {
    object_id: Uuid,
}

fn confidentiality_tier_name(tier: pg_objstore::ConfidentialityTier) -> &'static str {
    match tier {
        pg_objstore::ConfidentialityTier::PublicBrand => "PUBLIC_BRAND",
        pg_objstore::ConfidentialityTier::Internal => "INTERNAL",
        pg_objstore::ConfidentialityTier::Confidential => "CONFIDENTIAL",
        pg_objstore::ConfidentialityTier::RestrictedPii => "RESTRICTED_PII",
    }
}

fn storage_keyring() -> Result<pg_objstore::KekKeyring, String> {
    let spec = std::env::var("OBJECT_STORAGE_KEK_KEYRING")
        .map_err(|_| "OBJECT_STORAGE_KEK_KEYRING is not configured".to_owned())?;
    let active = std::env::var("OBJECT_STORAGE_ACTIVE_KEK_VERSION")
        .ok()
        .and_then(|value| value.parse::<u32>().ok());
    pg_objstore::KekKeyring::parse(&spec, active).map_err(|error| error.to_string())
}

#[allow(clippy::too_many_arguments)]
async fn stage_dispute_evidence(
    pool: &PgPool,
    bytes: &[u8],
    original_filename: &str,
    claimed_mime: Option<&str>,
    owner_merchant_id: Uuid,
    actor_id: &str,
    metadata: Value,
) -> Result<StagedObject, ApiError> {
    let namespace = pg_objstore::StorageNamespace::DisputeEvidence;
    let policy = namespace.policy();
    if bytes.is_empty() {
        return Err(ApiError::new(
            400,
            "STORAGE_EMPTY_PAYLOAD",
            "Cannot stage an empty 0-byte file",
        ));
    }
    let byte_size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if byte_size > policy.max_byte_size {
        return Err(ApiError::new(
            413,
            "STORAGE_SIZE_EXCEEDED",
            format!(
                "Payload size {byte_size} exceeds max allowed {} for namespace {}",
                policy.max_byte_size,
                namespace.as_str()
            ),
        ));
    }
    let header = &bytes[..bytes.len().min(4096)];
    let detected = pg_objstore::sniff::detect_mime(header);
    let detected_mime = if detected == pg_objstore::sniff::DetectedKind::Executable {
        return Err(ApiError::new(
            415,
            "STORAGE_MIME_FORBIDDEN",
            "Executable binary uploads are strictly forbidden",
        ));
    } else {
        detected.mime()
    };
    if !policy.allowed_mime_types.contains(&detected_mime) {
        return Err(ApiError::new(
            415,
            "STORAGE_MIME_FORBIDDEN",
            format!(
                "Detected MIME type \"{detected_mime}\" is not permitted in namespace {}",
                namespace.as_str()
            ),
        ));
    }
    let _ = claimed_mime;
    let object_id = Uuid::new_v4();
    let bucket = policy.default_bucket;
    let now = Utc::now();
    let storage_key =
        pg_objstore::build_storage_key(namespace, Some(owner_merchant_id), object_id, now);
    let keyring = storage_keyring().map_err(|error| {
        tracing::error!(error = %error, "object-storage keyring is unavailable");
        ApiError::new(
            503,
            "STORAGE_OBJECT_UNAVAILABLE",
            "The storage vault is unavailable",
        )
    })?;
    let (sealed, envelope) =
        pg_objstore::seal_pgos1(object_id, bytes, &keyring, None).map_err(|error| {
            tracing::error!(error = %error, "object seal failed");
            ApiError::server_error()
        })?;
    let wrapped_dek = pg_crypto::decode_base64_strict(&envelope.wrapped_dek).map_err(|error| {
        tracing::error!(error = %error, "pgos1 wrapped key is malformed");
        ApiError::server_error()
    })?;
    let dek_nonce = pg_crypto::decode_base64_strict(&envelope.dek_nonce).map_err(|error| {
        tracing::error!(error = %error, "pgos1 nonce is malformed");
        ApiError::server_error()
    })?;
    let stream_prefix =
        pg_crypto::decode_base64_strict(&envelope.stream_prefix).map_err(|error| {
            tracing::error!(error = %error, "pgos1 stream prefix is malformed");
            ApiError::server_error()
        })?;
    let chunk_size = i32::try_from(envelope.chunk_size).unwrap_or(65_536);
    let chunk_count = i32::try_from(envelope.chunk_count).unwrap_or(i32::MAX);
    let plaintext_size = i64::try_from(envelope.plaintext_size).unwrap_or(i64::MAX);
    let kek_version = i32::try_from(envelope.kek_version).unwrap_or(1);
    let file_name = take_js_chars(original_filename, 255);
    let staging_expires_at = now + chrono::Duration::minutes(30);
    let av_scan_status = if policy.requires_async_av_scan {
        "PENDING"
    } else {
        "NOT_REQUIRED"
    };
    sqlx::query(
        "INSERT INTO storage_objects \
           (id, bucket, namespace, storage_key, status, sha256_hex, byte_size, \
            chunk_size_bytes, chunk_count, detected_mime_type, original_filename, \
            kek_key_version, wrapped_dek, dek_nonce, stream_nonce_prefix, owner_merchant_id, \
            uploaded_by_actor_type, uploaded_by_actor_id, required_authority, \
            confidentiality_tier, retain_until, av_scan_status, metadata, staging_expires_at, \
            created_at, updated_at) \
         VALUES ($1, $2::\"StorageBucketTier\", $3::\"StorageNamespace\", $4, \
                 'STAGING'::\"StorageObjectStatus\", $5, $6, $7, $8, $9, $10, $11, $12, $13, \
                 $14, $15, 'MERCHANT_USER', $16, $17, $18, NULL, \
                 $19::\"StorageAvScanStatus\", $20::jsonb, $21, $22, $22)",
    )
    .bind(object_id)
    .bind(bucket.as_str())
    .bind(namespace.as_str())
    .bind(&storage_key)
    .bind(&envelope.plaintext_sha256)
    .bind(plaintext_size)
    .bind(chunk_size)
    .bind(chunk_count)
    .bind(detected_mime)
    .bind(&file_name)
    .bind(kek_version)
    .bind(wrapped_dek)
    .bind(dek_nonce)
    .bind(stream_prefix)
    .bind(owner_merchant_id)
    .bind(actor_id)
    .bind(policy.required_authority)
    .bind(confidentiality_tier_name(policy.confidentiality_tier))
    .bind(av_scan_status)
    .bind(metadata)
    .bind(staging_expires_at)
    .bind(now)
    .execute(pool)
    .await
    .map_err(database_error)?;
    // The row exists before the bytes: a crash leaves a STAGING row the GC retires after its TTL.
    put_blob(bucket, &storage_key, &sealed)
        .await
        .map_err(|error| {
            tracing::error!(object = %object_id, error = %error, "object-storage write failed");
            ApiError::new(
                503,
                "STORAGE_OBJECT_UNAVAILABLE",
                "The storage vault is unavailable",
            )
        })?;
    Ok(StagedObject { object_id })
}

async fn put_blob(
    bucket: pg_objstore::BucketTier,
    storage_key: &str,
    data: &[u8],
) -> Result<(), String> {
    // `createBlobStoreFromEnv()`: the mTLS daemon, or a development-only local vault. A production
    // or multi-node core without a daemon URL is refused instead of writing to this node's disk.
    let store = crate::routes::object_store::configured_blob_store()
        .await
        .map_err(|error| error.to_string())?;
    pg_objstore::BlobStore::put(&*store, bucket, storage_key, data)
        .await
        .map(|_| ())
        .map_err(|error| error.to_string())
}

async fn trash_blob(bucket: pg_objstore::BucketTier, storage_key: &str) -> Result<(), String> {
    let store = crate::routes::object_store::configured_blob_store()
        .await
        .map_err(|error| error.to_string())?;
    pg_objstore::BlobStore::move_to_trash(&*store, bucket, storage_key, None)
        .await
        .map_err(|error| error.to_string())
}

/// `discardStaged`: best-effort, claim-before-move, never logs the storage key.
async fn discard_staged(pool: &PgPool, object_id: Uuid) {
    if let Err(error) = discard_staged_inner(pool, object_id).await {
        tracing::warn!(object = %object_id, error = %error, "staged object discard failed");
    }
}

async fn discard_staged_inner(pool: &PgPool, object_id: Uuid) -> Result<(), String> {
    let row = sqlx::query(
        "SELECT status::text AS status, bucket::text AS bucket, storage_key, legal_hold, \
                gc_claim_token \
           FROM storage_objects WHERE id = $1",
    )
    .bind(object_id)
    .fetch_optional(pool)
    .await
    .map_err(|error| error.to_string())?;
    let Some(row) = row else {
        return Ok(());
    };
    let status: String = row.try_get("status").map_err(|error| error.to_string())?;
    let active_locks: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM storage_object_locks WHERE object_id = $1 AND released_at IS NULL",
    )
    .bind(object_id)
    .fetch_one(pool)
    .await
    .map_err(|error| error.to_string())?;
    let legal_hold: bool = row
        .try_get("legal_hold")
        .map_err(|error| error.to_string())?;
    let claimed: Option<Uuid> = row
        .try_get("gc_claim_token")
        .map_err(|error| error.to_string())?;
    if active_locks > 0
        || status == "ACTIVE"
        || status == "PURGED"
        || legal_hold
        || claimed.is_some()
    {
        return Ok(());
    }
    let claim = Uuid::new_v4();
    let claimed_rows = sqlx::query(
        "UPDATE storage_objects SET gc_claim_token = $2, gc_claimed_at = now(), \
                updated_at = now() \
          WHERE id = $1 AND status = $3::\"StorageObjectStatus\" AND gc_claim_token IS NULL \
            AND legal_hold = false",
    )
    .bind(object_id)
    .bind(claim)
    .bind(&status)
    .execute(pool)
    .await
    .map_err(|error| error.to_string())?
    .rows_affected();
    if claimed_rows != 1 {
        return Ok(());
    }
    let bucket_raw: String = row.try_get("bucket").map_err(|error| error.to_string())?;
    let storage_key: String = row
        .try_get("storage_key")
        .map_err(|error| error.to_string())?;
    let bucket = pg_objstore::BucketTier::parse(&bucket_raw)
        .ok_or_else(|| format!("invalid bucket {bucket_raw}"))?;
    match trash_blob(bucket, &storage_key).await {
        Ok(()) => {
            sqlx::query(
                "UPDATE storage_objects SET status = 'PURGED'::\"StorageObjectStatus\", \
                        purged_at = now(), updated_at = now() WHERE id = $1",
            )
            .bind(object_id)
            .execute(pool)
            .await
            .map_err(|error| error.to_string())?;
            Ok(())
        }
        Err(error) => {
            let _ = sqlx::query(
                "UPDATE storage_objects SET gc_claim_token = NULL, gc_claimed_at = NULL, \
                        updated_at = now() WHERE id = $1 AND gc_claim_token = $2",
            )
            .bind(object_id)
            .bind(claim)
            .execute(pool)
            .await;
            Err(error)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Visible rails (`VisibleRailsCatalog.loadRailCatalog` + `VisibleRailsResolver.resolve`)
//
// Port of the rail-level filters and the status/health/canary/limit slice, which is everything that
// decides whether a rail is visible on link creation. The route ranking (`rankRoutes`) is not
// needed for the createLink response and is therefore not reproduced here; the checkout read
// module owns the full ordering.
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct RailRecord {
    id: Uuid,
    code: String,
    currency: String,
    blocked: bool,
}

#[derive(Debug, Clone)]
struct RouteRecord {
    id: Uuid,
    rail_id: Uuid,
    gateway_id: Uuid,
    gateway_status: String,
    gateway_health_state: String,
    gateway_health_computed_state: Option<String>,
    gateway_health_override_state: Option<String>,
    gateway_health_override_expires_at: Option<NaiveDateTime>,
    credential_policy: String,
    status: String,
    health_state: String,
    health_computed_state: Option<String>,
    health_override_state: Option<String>,
    health_override_expires_at: Option<NaiveDateTime>,
    min_amount: Decimal,
    max_amount: Option<Decimal>,
    daily_cap_amount: Option<Decimal>,
    daily_processed: Decimal,
    maintenance_windows: Option<Value>,
    scope: Value,
}

#[derive(Debug, Clone)]
struct CredentialSetRecord {
    gateway_id: Uuid,
    env: String,
    owner_type: String,
    owner_merchant_id: Option<Uuid>,
}

#[derive(Debug, Clone)]
struct CommissionProfileRecord {
    merchant_id: Option<Uuid>,
    application_id: Option<Uuid>,
    rail_code: String,
    effective_from: NaiveDateTime,
    effective_to: Option<NaiveDateTime>,
}

#[derive(Debug, Default)]
struct Catalog {
    rails: Vec<RailRecord>,
    routes: Vec<RouteRecord>,
    credential_sets: Vec<CredentialSetRecord>,
    commission_profiles: Vec<CommissionProfileRecord>,
}

struct VisibleInput<'a> {
    application_id: Uuid,
    merchant_id: Uuid,
    risk_tier: &'a str,
    application_rail_whitelist: Option<&'a Value>,
    amount: Decimal,
    currency: &'a str,
    link_rail_whitelist: Option<&'a Value>,
    canary_key: Option<&'a str>,
    canary_percent: Decimal,
    canary_max_amount: Option<Decimal>,
    environment: &'a str,
}

#[allow(clippy::too_many_arguments)]
async fn visible_rails_for_link(
    pool: &PgPool,
    application_id: Uuid,
    merchant_id: Uuid,
    risk_tier: &str,
    application_rail_whitelist: Option<&Value>,
    amount: Decimal,
    currency: &str,
    link_rail_whitelist: Option<&Value>,
    environment: &str,
) -> Result<VisibleOutcome, ApiError> {
    let now = Utc::now();
    let metadata = crate::routes::checkout::visible_rails::load_metadata(pool).await?;
    let processed = if metadata.any_route_has_daily_cap() {
        Some(
            crate::routes::checkout::visible_rails::load_daily_processed(
                pool,
                now,
                &metadata.gateway_timezone,
            )
            .await?,
        )
    } else {
        None
    };
    let catalog = catalog_from_visible_metadata(&metadata, processed.as_deref());
    let input = VisibleInput {
        application_id,
        merchant_id,
        risk_tier,
        application_rail_whitelist,
        amount,
        currency,
        link_rail_whitelist,
        canary_key: None,
        canary_percent: Decimal::ZERO,
        canary_max_amount: None,
        environment,
    };
    let (rails, excluded) = resolve_catalog(&input, &catalog, now);
    Ok(VisibleOutcome { rails, excluded })
}

fn catalog_from_visible_metadata(
    metadata: &crate::routes::checkout::visible_rails::CheckoutMetadata,
    processed: Option<&std::collections::HashMap<Uuid, Decimal>>,
) -> Catalog {
    Catalog {
        rails: metadata
            .rails
            .iter()
            .map(|rail| RailRecord {
                id: rail.id,
                code: rail.code.clone(),
                currency: rail.currency.clone(),
                blocked: rail.blocked,
            })
            .collect(),
        routes: metadata
            .routes
            .iter()
            .map(|route| RouteRecord {
                id: route.id,
                rail_id: route.rail_id,
                gateway_id: route.gateway_id,
                gateway_status: route.gateway_status.clone(),
                gateway_health_state: route.gateway_health_state.clone(),
                gateway_health_computed_state: route.gateway_health_computed_state.clone(),
                gateway_health_override_state: route.gateway_health_override_state.clone(),
                gateway_health_override_expires_at: route.gateway_health_override_expires_at,
                credential_policy: route.credential_policy.clone(),
                status: route.status.clone(),
                health_state: route.health_state.clone(),
                health_computed_state: route.health_computed_state.clone(),
                health_override_state: route.health_override_state.clone(),
                health_override_expires_at: route.health_override_expires_at,
                min_amount: route.min_amount,
                max_amount: route.max_amount,
                daily_cap_amount: route.daily_cap_amount,
                daily_processed: processed
                    .and_then(|totals| totals.get(&route.id).copied())
                    .unwrap_or_default(),
                maintenance_windows: route.maintenance_windows.clone(),
                scope: route.scope.clone(),
            })
            .collect(),
        credential_sets: metadata
            .credential_sets
            .iter()
            .map(|cs| CredentialSetRecord {
                gateway_id: cs.gateway_id,
                env: cs.env.clone(),
                owner_type: cs.owner_type.clone(),
                owner_merchant_id: cs.owner_merchant_id,
            })
            .collect(),
        commission_profiles: metadata
            .commission_profiles
            .iter()
            .map(|cp| CommissionProfileRecord {
                merchant_id: cp.merchant_id,
                application_id: cp.application_id,
                rail_code: cp.rail_code.clone(),
                effective_from: cp.effective_from,
                effective_to: cp.effective_to,
            })
            .collect(),
    }
}

fn resolve_catalog(
    input: &VisibleInput<'_>,
    catalog: &Catalog,
    now: DateTime<Utc>,
) -> (Vec<String>, Vec<Value>) {
    let application_whitelist = string_list(input.application_rail_whitelist).map(|entries| {
        entries
            .into_iter()
            .collect::<std::collections::HashSet<_>>()
    });
    let link_whitelist = string_list(input.link_rail_whitelist).map(|entries| {
        entries
            .into_iter()
            .collect::<std::collections::HashSet<_>>()
    });
    let allowed: Option<std::collections::HashSet<String>> =
        match (application_whitelist, link_whitelist) {
            (None, None) => None,
            (Some(only), None) | (None, Some(only)) => Some(only),
            (Some(application), Some(link)) => {
                Some(application.intersection(&link).cloned().collect())
            }
        };
    let mut visible = Vec::new();
    let mut excluded = Vec::new();
    for rail in &catalog.rails {
        if rail.blocked {
            excluded.push(exclusion(&rail.code, rail.id, None, "RAIL_BLOCKED", None));
            continue;
        }
        if rail.currency != input.currency {
            excluded.push(exclusion(
                &rail.code,
                rail.id,
                None,
                "CURRENCY_MISMATCH",
                Some(json!({
                    "railCurrency": rail.currency,
                    "linkCurrency": input.currency,
                })),
            ));
            continue;
        }
        if allowed
            .as_ref()
            .is_some_and(|codes| !codes.contains(&rail.code))
        {
            excluded.push(exclusion(
                &rail.code,
                rail.id,
                None,
                "RAIL_NOT_WHITELISTED",
                None,
            ));
            continue;
        }
        if resolve_commission_profile(
            &catalog.commission_profiles,
            input.merchant_id,
            input.application_id,
            &rail.code,
            now,
        )
        .is_none()
        {
            excluded.push(exclusion(
                &rail.code,
                rail.id,
                None,
                "NO_COMMISSION_PROFILE",
                None,
            ));
            continue;
        }
        let mut candidates = 0_usize;
        for route in catalog
            .routes
            .iter()
            .filter(|route| route.rail_id == rail.id)
        {
            if !resolve_credential_set(input, route, catalog) {
                excluded.push(exclusion(
                    &rail.code,
                    rail.id,
                    Some(route.id),
                    "NO_VERIFIED_CREDENTIAL_SET",
                    None,
                ));
                continue;
            }
            if let Some((reason, detail)) = route_exclusion(route, input, now) {
                excluded.push(exclusion(
                    &rail.code,
                    rail.id,
                    Some(route.id),
                    reason,
                    detail,
                ));
                continue;
            }
            candidates += 1;
        }
        if candidates > 0 {
            visible.push(rail.code.clone());
        }
    }
    (visible, excluded)
}

fn exclusion(
    rail_code: &str,
    rail_id: Uuid,
    route_id: Option<Uuid>,
    reason: &str,
    detail: Option<Value>,
) -> Value {
    let mut object = Map::new();
    object.insert("railCode".to_owned(), Value::String(rail_code.to_owned()));
    object.insert("railId".to_owned(), Value::String(rail_id.to_string()));
    object.insert(
        "routeId".to_owned(),
        route_id.map_or(Value::Null, |id| Value::String(id.to_string())),
    );
    object.insert("reason".to_owned(), Value::String(reason.to_owned()));
    if let Some(detail) = detail {
        object.insert("detail".to_owned(), detail);
    }
    Value::Object(object)
}

fn resolve_commission_profile(
    profiles: &[CommissionProfileRecord],
    merchant_id: Uuid,
    application_id: Uuid,
    rail_code: &str,
    now: DateTime<Utc>,
) -> Option<()> {
    let now = now.naive_utc();
    let is_effective = |profile: &CommissionProfileRecord| {
        profile.effective_from <= now && profile.effective_to.is_none_or(|until| until > now)
    };
    let newest = |merchant: Option<Uuid>, application: Option<Uuid>, code: &str| {
        profiles.iter().any(|profile| {
            profile.rail_code == code
                && profile.merchant_id == merchant
                && profile.application_id == application
                && is_effective(profile)
        })
    };
    (newest(Some(merchant_id), Some(application_id), rail_code)
        || newest(Some(merchant_id), None, rail_code)
        || newest(None, None, rail_code)
        || newest(None, None, "default"))
    .then_some(())
}

fn resolve_credential_set(
    input: &VisibleInput<'_>,
    route: &RouteRecord,
    catalog: &Catalog,
) -> bool {
    catalog.credential_sets.iter().any(|set| {
        if set.gateway_id != route.gateway_id || set.env != input.environment {
            return false;
        }
        match route.credential_policy.as_str() {
            "PLATFORM" => set.owner_type == "PLATFORM",
            "MERCHANT_REQUIRED" => {
                set.owner_type == "MERCHANT" && set.owner_merchant_id == Some(input.merchant_id)
            }
            _ => {
                set.owner_type == "PLATFORM"
                    || (set.owner_type == "MERCHANT"
                        && set.owner_merchant_id == Some(input.merchant_id))
            }
        }
    })
}

fn effective_health(route: &RouteRecord, now: DateTime<Utc>) -> String {
    if let Some(override_state) = &route.health_override_state {
        let active = route
            .health_override_expires_at
            .is_none_or(|expires| expires > now.naive_utc());
        if active {
            return override_state.clone();
        }
    }
    route
        .health_computed_state
        .clone()
        .unwrap_or_else(|| route.health_state.clone())
}

fn effective_gateway_health(route: &RouteRecord, now: DateTime<Utc>) -> String {
    if let Some(override_state) = &route.gateway_health_override_state {
        let active = route
            .gateway_health_override_expires_at
            .is_none_or(|expires| expires > now.naive_utc());
        if active {
            return override_state.clone();
        }
    }
    route
        .gateway_health_computed_state
        .clone()
        .unwrap_or_else(|| route.gateway_health_state.clone())
}

fn route_exclusion(
    route: &RouteRecord,
    input: &VisibleInput<'_>,
    now: DateTime<Utc>,
) -> Option<(&'static str, Option<Value>)> {
    match route.gateway_status.as_str() {
        "LIVE" => {}
        "SUSPENDED" => {
            return Some((
                "GATEWAY_SUSPENDED",
                Some(json!({ "gatewayStatus": "SUSPENDED" })),
            ))
        }
        "RETIRED" => {
            return Some((
                "GATEWAY_RETIRED",
                Some(json!({ "gatewayStatus": "RETIRED" })),
            ))
        }
        status => return Some(("GATEWAY_NOT_LIVE", Some(json!({ "gatewayStatus": status })))),
    }
    if route.status != "ACTIVE" {
        return Some(("ROUTE_NOT_ACTIVE", Some(json!({ "status": route.status }))));
    }
    let route_health = effective_health(route, now);
    let gateway_health = effective_gateway_health(route, now);
    if gateway_health == "OPEN_BREAKER" {
        return Some((
            "GATEWAY_OPEN_BREAKER",
            Some(json!({ "healthState": gateway_health })),
        ));
    }
    let gateway_degraded = gateway_health == "DEGRADED";
    let health = if gateway_degraded || route_health == "DEGRADED" {
        "DEGRADED".to_owned()
    } else {
        route_health
    };
    if health == "OPEN_BREAKER" {
        return Some(("ROUTE_NOT_HEALTHY", Some(json!({ "healthState": health }))));
    }
    if health == "DEGRADED" {
        if !canary_selected(route.id, input.canary_key, input.canary_percent) {
            return Some((
                if gateway_degraded {
                    if input.canary_percent > Decimal::ZERO {
                        "GATEWAY_DEGRADED_CANARY_EXCLUDED"
                    } else {
                        "GATEWAY_NOT_HEALTHY"
                    }
                } else if input.canary_percent > Decimal::ZERO {
                    "ROUTE_DEGRADED_CANARY_EXCLUDED"
                } else {
                    "ROUTE_NOT_HEALTHY"
                },
                Some(json!({ "healthState": health })),
            ));
        }
        if let Some(max) = input.canary_max_amount {
            if input.amount > max {
                return Some((
                    if gateway_degraded {
                        "GATEWAY_DEGRADED_CANARY_EXCLUDED"
                    } else {
                        "ROUTE_DEGRADED_CANARY_EXCLUDED"
                    },
                    Some(json!({
                        "healthState": health,
                        "canaryMaxAmount": money4(max),
                    })),
                ));
            }
        }
    }
    if health != "HEALTHY" && health != "DEGRADED" {
        return Some(("ROUTE_NOT_HEALTHY", Some(json!({ "healthState": health }))));
    }
    if input.amount < route.min_amount {
        return Some((
            "AMOUNT_BELOW_MINIMUM",
            Some(json!({
                "amount": money4(input.amount),
                "minAmount": money4(route.min_amount),
            })),
        ));
    }
    if let Some(max_amount) = route.max_amount {
        if input.amount > max_amount {
            return Some((
                "AMOUNT_ABOVE_MAXIMUM",
                Some(json!({
                    "amount": money4(input.amount),
                    "maxAmount": money4(max_amount),
                })),
            ));
        }
    }
    if let Some(cap) = route.daily_cap_amount {
        let processed = route.daily_processed;
        if processed + input.amount > cap {
            return Some((
                "DAILY_CAP_EXCEEDED",
                Some(json!({
                    "amount": money4(input.amount),
                    "dailyProcessedAmount": money4(processed),
                    "dailyCapAmount": money4(cap),
                    "remaining": money4(cap - processed),
                })),
            ));
        }
    }
    if maintenance_window_active(route.maintenance_windows.as_ref(), now) {
        return Some(("MAINTENANCE_WINDOW", None));
    }
    if !in_scope(&route.scope, input) {
        return Some(("OUT_OF_SCOPE", None));
    }
    None
}

fn maintenance_window_active(value: Option<&Value>, now: DateTime<Utc>) -> bool {
    let Some(Value::Array(windows)) = value else {
        return false;
    };
    let instant = now.timestamp_millis();
    windows.iter().any(|window| {
        let Some(object) = window.as_object() else {
            return false;
        };
        let start = object.get("start").and_then(parse_instant);
        let end = object.get("end").and_then(parse_instant);
        match (start, end) {
            (Some(start), Some(end)) => instant >= start && instant < end,
            _ => false,
        }
    })
}

fn parse_instant(value: &Value) -> Option<i64> {
    value
        .as_str()
        .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
        .map(|instant| instant.timestamp_millis())
}

fn in_scope(scope: &Value, input: &VisibleInput<'_>) -> bool {
    let Some(object) = scope.as_object() else {
        return true;
    };
    let list = |snake: &str, camel: &str| -> Option<Vec<String>> {
        object
            .get(snake)
            .or_else(|| object.get(camel))
            .and_then(Value::as_array)
            .map(|entries| entries.iter().map(js_string).collect())
    };
    if let Some(merchants) = list("merchant_ids", "merchantIds") {
        let merchant_id = input.merchant_id.to_string();
        if !merchants.iter().any(|id| id == &merchant_id) {
            return false;
        }
    }
    if let Some(applications) = list("application_ids", "applicationIds") {
        let application_id = input.application_id.to_string();
        if !applications.iter().any(|id| id == &application_id) {
            return false;
        }
    }
    if let Some(tiers) = list("risk_tiers", "riskTiers") {
        if !tiers.iter().any(|tier| tier == input.risk_tier) {
            return false;
        }
    }
    if let Some(channels) = list("channels", "channels") {
        if !channels.iter().any(|channel| channel == "WEB") {
            return false;
        }
    }
    true
}

fn canary_selected(route_id: Uuid, canary_key: Option<&str>, percent: Decimal) -> bool {
    let Some(canary_key) = canary_key.filter(|key| !key.is_empty()) else {
        return false;
    };
    if percent <= Decimal::ZERO {
        return false;
    }
    if percent >= Decimal::from(100) {
        return true;
    }
    let text = format!("{route_id}:{canary_key}");
    let mut hash: u32 = 2_166_136_261;
    for unit in text.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(16_777_619);
    }
    Decimal::from(hash % 100) < percent
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(raw: &str) -> Decimal {
        Decimal::from_str_exact(raw).expect("test decimal")
    }

    #[test]
    fn money_pattern_matches_the_ts_regex() {
        assert!(is_money_string("1", 14));
        assert!(is_money_string("12345678901234", 14));
        assert!(!is_money_string("123456789012345", 14));
        assert!(is_money_string("0.0001", 14));
        assert!(!is_money_string("0.00001", 14));
        assert!(!is_money_string("1.", 14));
        assert!(!is_money_string(".5", 14));
        assert!(!is_money_string("-1", 14));
        assert!(!is_money_string("1e3", 14));
        assert!(!is_money_string("", 14));
        assert_eq!(parse_money("10.5", 14), Some(dec("10.5")));
        assert_eq!(parse_money("10.50001", 14), None);
    }

    #[test]
    fn idempotency_keys_are_length_checked_like_the_ts_schema() {
        assert!(!valid_idempotency_key("1234567"));
        assert!(valid_idempotency_key("12345678"));
        assert!(valid_idempotency_key(&"a".repeat(128)));
        assert!(!valid_idempotency_key(&"a".repeat(129)));
        // The TS route only enforces length; the chapter 2 charset is for attempts.
        assert!(valid_idempotency_key("key with space!"));
    }

    #[test]
    fn fee_bearer_normalisation_matches_the_ts_switch() {
        assert_eq!(normalize_fee_bearer(Some("PAYER")), "PAYER_SURCHARGE");
        assert_eq!(
            normalize_fee_bearer(Some("payer_surcharge")),
            "PAYER_SURCHARGE"
        );
        assert_eq!(normalize_fee_bearer(Some("SPLIT")), "SPLIT");
        assert_eq!(normalize_fee_bearer(Some("MERCHANT")), "MERCHANT_ABSORBS");
        assert_eq!(normalize_fee_bearer(Some("PLATFORM")), "MERCHANT_ABSORBS");
        assert_eq!(normalize_fee_bearer(None), "MERCHANT_ABSORBS");
    }

    #[test]
    fn dispute_evidence_and_application_statuses() {
        assert!(evidence_open("OPENED"));
        assert!(evidence_open("EVIDENCE_REQUESTED"));
        assert!(!evidence_open("EVIDENCE_SUBMITTED"));
        assert!(!evidence_open("WON"));
        assert!(application_status_editable("ACTIVE"));
        assert!(application_status_editable("SUSPENDED"));
        assert!(!application_status_editable("PENDING"));
        assert!(!application_status_editable("CLOSED"));
    }

    #[test]
    fn payout_account_hash_ignores_bank_spelling_and_spacing() {
        let first = payout_account_hash(Some(&json!({
            "bankName": "Bank of Libya",
            "accountNumber": "1234-5678",
        })))
        .expect("first hash");
        let second = payout_account_hash(Some(&json!({
            "bank_name": "bank of libya",
            "account_number": "12345678",
        })))
        .expect("second hash");
        assert_eq!(first, second);
        assert!(payout_account_hash(Some(&json!({ "bank": "x" }))).is_none());
        assert!(payout_account_hash(Some(&json!({ "iban": "  " }))).is_none());
        assert_eq!(first.len(), 64);
    }

    #[test]
    fn base64url_round_trip_and_link_key_shape() {
        assert_eq!(encode_base64url(&[0_u8; 12]), "AAAAAAAAAAAAAAAA");
        let bytes = [251, 255, 190, 0, 1, 2, 3, 250, 128, 127, 64, 9, 8, 7, 6, 5];
        let encoded = encode_base64url(&bytes);
        assert_eq!(decode_base64url(&encoded), Some(bytes.to_vec()));
        // Padding and whitespace are ignored like Node's decoder.
        assert_eq!(decode_base64url("AA==\n"), Some(vec![0]));
        let link = new_link_key("LIVE");
        assert!(link.starts_with("pl_"));
        assert_eq!(link.len(), 19);
        let sandbox = new_link_key("SANDBOX");
        assert!(sandbox.starts_with("sbx_"));
        assert_eq!(sandbox.len(), 20);
    }

    #[test]
    fn percent_decode_keeps_plus_and_reads_escapes() {
        assert_eq!(percent_decode("evidence%20file.pdf"), "evidence file.pdf");
        assert_eq!(percent_decode("a+b.pdf"), "a+b.pdf");
        assert_eq!(percent_decode("bad%2"), "bad%2");
    }

    #[test]
    fn dates_accept_the_js_shapes_and_reject_garbage() {
        assert!(parse_js_date("2026-11-28T10:00:00.000Z").is_some());
        assert!(parse_js_date("2026-11-28").is_some());
        assert!(parse_js_date("2026-11-28 10:00:00").is_some());
        assert!(parse_js_date("not a date").is_none());
    }

    #[test]
    fn iban_swift_and_utf16_truncation() {
        assert!(valid_iban("LY880000000000000000000000"));
        assert!(!valid_iban("LY8"));
        assert!(!valid_iban("L1880000000000000000000000"));
        assert!(valid_swift("ABCDEF12"));
        assert!(valid_swift("ABCDEF12XYZ"));
        assert!(!valid_swift("ABCDEF1"));
        assert!(!valid_swift("ABCDE112"));
        assert_eq!(take_js_chars("abc", 2), "ab");
        assert_eq!(take_js_chars("😀", 1), "");
        assert_eq!(take_js_chars("😀", 2), "😀");
    }

    #[test]
    fn cashout_destination_requires_an_account_or_iban() {
        let valid = json!({
            "walletId": "11111111-1111-4111-8111-111111111111",
            "amount": "12.3456",
            "destinationBank": { "bankName": "Bank", "accountNumber": "1234-5678" },
            "idempotencyKey": "cashout-key-1"
        });
        let body = parse_cashout_body(&valid).expect("valid cashout");
        assert_eq!(body.amount, dec("12.3456"));
        assert_eq!(body.amount_raw, "12.3456");
        assert_eq!(
            body.destination_with_verified["payoutVerified"],
            Value::Bool(true)
        );
        assert_eq!(body.idempotency_key.as_deref(), Some("cashout-key-1"));

        let missing_account = json!({
            "walletId": "w",
            "amount": "1",
            "destinationBank": { "bankName": "Bank" }
        });
        let error = parse_cashout_body(&missing_account).expect_err("no account");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_BODY");

        let bad_currency = json!({
            "walletId": "w",
            "amount": "1",
            "currency": "LY",
            "destinationBank": { "iban": "LY880000000000000000000000" }
        });
        assert!(parse_cashout_body(&bad_currency).is_err());
    }

    #[test]
    fn link_rails_can_only_narrow_application_permissions() {
        let allowed = json!(["A", "B"]);
        let selected = vec!["B".to_owned()];
        assert!(validate_link_rails(Some(&allowed), None).is_ok());
        assert!(validate_link_rails(None, Some(&selected)).is_ok());
        assert!(validate_link_rails(Some(&allowed), Some(&selected)).is_ok());
        assert!(validate_link_rails(Some(&json!([])), Some(&selected)).is_err());
        assert!(validate_link_rails(Some(&allowed), Some(&["A".into(), "C".into()])).is_err());
    }

    #[test]
    fn link_body_validates_the_strict_schema() {
        let valid = json!({
            "title": "Invoice 42",
            "amount": "25.0000",
            "currency": "LYD",
            "feeBearer": "PAYER",
            "allowedRails": ["EDFALI"],
            "redirectUrl": "https://merchant.example/return",
            "maxUses": 3
        });
        let body = parse_link_body(&valid).expect("valid link");
        assert!(body.expires_at.is_none());
        assert_eq!(body.amount, dec("25"));
        assert_eq!(body.fee_bearer.as_deref(), Some("PAYER"));
        assert_eq!(body.max_uses, Some(3));
        assert_eq!(
            body.redirect_url.as_deref(),
            Some("https://merchant.example/return")
        );

        let unknown = json!({ "title": "x", "amount": "1", "currency": "LYD", "nope": 1 });
        assert!(parse_link_body(&unknown).is_err());
        let bad_amount = json!({ "title": "x", "amount": "1.00001", "currency": "LYD" });
        assert!(parse_link_body(&bad_amount).is_err());
        let bad_url = json!({
            "title": "x", "amount": "1", "currency": "LYD", "redirectUrl": "not-a-url"
        });
        assert!(parse_link_body(&bad_url).is_err());
    }

    #[test]
    fn redirect_allowlist_fails_closed_and_compares_hostnames() {
        // An empty / missing allowlist allows nothing (the old Rust check skipped when empty).
        assert!(!is_redirect_domain_allowed(
            Some("https://shop.example.com/return"),
            None
        ));
        assert!(!is_redirect_domain_allowed(
            Some("https://shop.example.com/return"),
            Some(&json!([]))
        ));
        assert!(!is_redirect_domain_allowed(
            Some("https://shop.example.com/return"),
            Some(&json!({ "not": "an array" }))
        ));

        // Bare hostname entries, https origins, case and the port-less hostname comparison.
        let bare = json!(["shop.example.com"]);
        assert!(is_redirect_domain_allowed(
            Some("https://shop.example.com/return"),
            Some(&bare)
        ));
        assert!(is_redirect_domain_allowed(
            Some("https://SHOP.Example.com/return"),
            Some(&json!(["https://Shop.Example.COM"]))
        ));
        assert!(is_redirect_domain_allowed(
            Some("https://shop.example.com:9443/return"),
            Some(&json!(["https://shop.example.com:8443"]))
        ));
        assert!(!is_redirect_domain_allowed(
            Some("https://other.example.com/return"),
            Some(&bare)
        ));
        // An entry with a path is still reduced to its hostname, exactly like `allowlistHostname`.
        assert!(is_redirect_domain_allowed(
            Some("https://shop.example.com/return"),
            Some(&json!(["https://shop.example.com/ignored/path"]))
        ));
        // `localhost` is a usable entry, and the redirect may carry an http localhost origin.
        assert!(is_redirect_domain_allowed(
            Some("http://localhost:3000/pay/return"),
            Some(&json!(["localhost"]))
        ));

        // Unusable entries never match: wildcards, credentials, garbage, null entries.
        for entry in [
            json!(["*"]),
            json!(["*.example.com"]),
            json!(["https://user:pass@shop.example.com"]),
            json!(["not a host"]),
            json!([null]),
            json!([42]),
        ] {
            assert!(
                !is_redirect_domain_allowed(Some("https://shop.example.com/return"), Some(&entry)),
                "matched {entry}"
            );
        }

        // The redirect itself must be an absolute http(s) URL without credentials.
        for redirect in [
            Some("ftp://shop.example.com/return"),
            Some("https://user:pass@shop.example.com/return"),
            Some("//shop.example.com/return"),
            Some("shop.example.com"),
            Some(""),
            None,
        ] {
            assert!(
                !is_redirect_domain_allowed(redirect, Some(&bare)),
                "matched {redirect:?}"
            );
        }
    }

    #[test]
    fn allowed_redirect_url_returns_the_trimmed_stored_url_or_none() {
        let allowlist = json!(["shop.example.com"]);
        assert_eq!(
            allowed_redirect_url(
                Some("  https://shop.example.com/return  "),
                Some(&allowlist)
            ),
            Some("https://shop.example.com/return".to_owned())
        );
        assert_eq!(
            allowed_redirect_url(Some("https://evil.example/return"), Some(&allowlist)),
            None
        );
        assert_eq!(allowed_redirect_url(None, Some(&allowlist)), None);
        assert_eq!(
            allowed_redirect_url(Some("https://shop.example.com/return"), None),
            None
        );
        // A stored link with a blank redirect has nothing to hand out.
        assert_eq!(allowed_redirect_url(Some("   "), Some(&allowlist)), None);
    }

    #[test]
    fn application_bodies_distinguish_create_and_patch() {
        let create = json!({
            "name": "Shop",
            "assignedWalletId": "wallet-1",
            "railWhitelist": ["EDFALI"]
        });
        let body = parse_application_body(&create, true).expect("create");
        assert_eq!(body.name.as_deref(), Some("Shop"));
        assert_eq!(body.rail_whitelist, Some(vec!["EDFALI".to_owned()]));

        // `status` is not part of the create schema.
        let with_status = json!({
            "name": "Shop",
            "assignedWalletId": "wallet-1",
            "status": "ACTIVE"
        });
        assert!(parse_application_body(&with_status, true).is_err());

        let patch = json!({ "status": "SUSPENDED" });
        let body = parse_application_body(&patch, false).expect("patch");
        assert_eq!(body.status.as_deref(), Some("SUSPENDED"));
        assert!(parse_application_body(&json!({ "status": "CLOSED" }), false).is_err());
        assert!(parse_application_body(&json!({ "railWhitelist": [] }), false).is_err());
    }

    #[test]
    fn evidence_body_is_a_strict_object_with_bounded_keys() {
        let body = parse_evidence_body(&json!({
            "evidence": { "receipt": "s3://x", "note": 1 },
            "notes": "ok"
        }))
        .expect("evidence");
        assert_eq!(body.len(), 2);
        assert!(parse_evidence_body(&json!({ "evidence": "x" })).is_err());
        let long_key = "k".repeat(65);
        assert!(parse_evidence_body(&json!({ "evidence": { long_key: true } })).is_err());
    }

    fn sample_route(rail_id: Uuid) -> RouteRecord {
        RouteRecord {
            id: Uuid::new_v4(),
            rail_id,
            gateway_id: Uuid::new_v4(),
            gateway_status: "LIVE".to_owned(),
            gateway_health_state: "HEALTHY".to_owned(),
            gateway_health_computed_state: Some("HEALTHY".to_owned()),
            gateway_health_override_state: None,
            gateway_health_override_expires_at: None,
            credential_policy: "PLATFORM".to_owned(),
            status: "ACTIVE".to_owned(),
            health_state: "HEALTHY".to_owned(),
            health_computed_state: Some("HEALTHY".to_owned()),
            health_override_state: None,
            health_override_expires_at: None,
            min_amount: Decimal::ZERO,
            max_amount: None,
            daily_cap_amount: None,
            daily_processed: Decimal::ZERO,
            maintenance_windows: None,
            scope: json!({}),
        }
    }

    fn sample_catalog() -> (Catalog, Uuid, Uuid) {
        let rail_id = Uuid::new_v4();
        let merchant_id = Uuid::new_v4();
        let route = sample_route(rail_id);
        let catalog = Catalog {
            rails: vec![RailRecord {
                id: rail_id,
                code: "EDFALI".to_owned(),
                currency: "LYD".to_owned(),
                blocked: false,
            }],
            routes: vec![route.clone()],
            credential_sets: vec![CredentialSetRecord {
                gateway_id: route.gateway_id,
                env: "LIVE".to_owned(),
                owner_type: "PLATFORM".to_owned(),
                owner_merchant_id: None,
            }],
            commission_profiles: vec![CommissionProfileRecord {
                merchant_id: None,
                application_id: None,
                rail_code: "EDFALI".to_owned(),
                effective_from: NaiveDate::from_ymd_opt(2020, 1, 1)
                    .expect("date")
                    .and_hms_opt(0, 0, 0)
                    .expect("midnight"),
                effective_to: None,
            }],
        };
        (catalog, rail_id, merchant_id)
    }

    #[test]
    fn visible_rails_follow_the_formula() {
        let (mut catalog, rail_id, merchant_id) = sample_catalog();
        let application_id = Uuid::new_v4();
        let now = Utc::now();
        let input = VisibleInput {
            application_id,
            merchant_id,
            risk_tier: "STANDARD",
            application_rail_whitelist: None,
            amount: dec("10"),
            currency: "LYD",
            link_rail_whitelist: None,
            canary_key: None,
            canary_percent: Decimal::ZERO,
            canary_max_amount: None,
            environment: "LIVE",
        };
        let (rails, excluded) = resolve_catalog(&input, &catalog, now);
        assert_eq!(rails, vec!["EDFALI".to_owned()]);
        assert!(excluded.is_empty());

        catalog.rails[0].blocked = true;
        let (rails, excluded) = resolve_catalog(&input, &catalog, now);
        assert!(rails.is_empty());
        assert_eq!(excluded[0]["reason"], "RAIL_BLOCKED");

        catalog.rails[0].blocked = false;
        let other_currency = VisibleInput {
            application_id,
            merchant_id,
            risk_tier: "STANDARD",
            application_rail_whitelist: None,
            amount: dec("10"),
            currency: "USD",
            link_rail_whitelist: None,
            canary_key: None,
            canary_percent: Decimal::ZERO,
            canary_max_amount: None,
            environment: "LIVE",
        };
        let (rails, excluded) = resolve_catalog(&other_currency, &catalog, now);
        assert!(rails.is_empty());
        assert_eq!(excluded[0]["reason"], "CURRENCY_MISMATCH");

        // A route with no verified credential set is excluded.
        catalog.credential_sets.clear();
        let (rails, excluded) = resolve_catalog(&input, &catalog, now);
        assert!(rails.is_empty());
        assert_eq!(excluded[0]["reason"], "NO_VERIFIED_CREDENTIAL_SET");
        assert_eq!(excluded[0]["railId"], rail_id.to_string());

        // A degraded route is excluded because link creation passes no canary key.
        let gateway_id = catalog.routes[0].gateway_id;
        catalog.credential_sets.push(CredentialSetRecord {
            gateway_id,
            env: "LIVE".to_owned(),
            owner_type: "PLATFORM".to_owned(),
            owner_merchant_id: None,
        });
        catalog.routes[0].health_computed_state = Some("DEGRADED".to_owned());
        let (rails, excluded) = resolve_catalog(&input, &catalog, now);
        assert!(rails.is_empty());
        assert_eq!(excluded[0]["reason"], "ROUTE_NOT_HEALTHY");

        // Amount limits and the daily cap.
        catalog.routes[0].health_computed_state = Some("HEALTHY".to_owned());
        catalog.routes[0].max_amount = Some(dec("5"));
        let (rails, excluded) = resolve_catalog(&input, &catalog, now);
        assert!(rails.is_empty());
        assert_eq!(excluded[0]["reason"], "AMOUNT_ABOVE_MAXIMUM");
        catalog.routes[0].max_amount = None;
        catalog.routes[0].daily_cap_amount = Some(dec("10"));
        catalog.routes[0].daily_processed = dec("1");
        let (rails, _) = resolve_catalog(&input, &catalog, now);
        assert!(rails.is_empty());

        // A suspended gateway excludes its routes from the link preview even while the route
        // itself is marked healthy.
        catalog.routes[0].daily_cap_amount = None;
        catalog.routes[0].gateway_status = "SUSPENDED".to_owned();
        let (rails, excluded) = resolve_catalog(&input, &catalog, now);
        assert!(rails.is_empty());
        assert_eq!(excluded[0]["reason"], "GATEWAY_SUSPENDED");

        catalog.routes[0].gateway_status = "LIVE".to_owned();
        catalog.routes[0].gateway_health_computed_state = Some("OPEN_BREAKER".to_owned());
        let (rails, excluded) = resolve_catalog(&input, &catalog, now);
        assert!(rails.is_empty());
        assert_eq!(excluded[0]["reason"], "GATEWAY_OPEN_BREAKER");
    }

    #[test]
    fn the_cashout_approval_policy_is_opt_in_and_threshold_aware() {
        let amount = Decimal::new(5_000_000, 4); // 500.0000
                                                 // No setting at all: the historical behaviour (no approval).
        assert!(!cashout_approval_policy_says_required(None, amount));
        // An empty object is not an opt-in.
        assert!(!cashout_approval_policy_says_required(
            Some(&json!({})),
            amount
        ));
        // Explicit opt-in for every cash-out.
        assert!(cashout_approval_policy_says_required(
            Some(&json!({"requiresApproval": true})),
            amount
        ));
        // A string threshold: at/above it requires approval.
        let policy = json!({"approvalThreshold": "500.0000"});
        assert!(cashout_approval_policy_says_required(Some(&policy), amount));
        assert!(!cashout_approval_policy_says_required(
            Some(&policy),
            Decimal::new(4_999_999, 4)
        ));
        // A numeric threshold is accepted too.
        let policy = json!({"approvalThreshold": 100});
        assert!(cashout_approval_policy_says_required(
            Some(&policy),
            Decimal::new(10_000_000, 4)
        ));
        assert!(!cashout_approval_policy_says_required(
            Some(&json!({"approvalThreshold": "not-a-number"})),
            amount
        ));
    }
}
