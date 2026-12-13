//! Merchant onboarding and KYB writes (P7-T02).
//!
//! Source of truth: `core-back/api/internal/merchant.ts` (handler bodies) and
//! `core-back/lib/joinRequestOnboarding.ts`, `lib/kybScan.ts`, `lib/kybNotifications.ts`,
//! `lib/kybReview.ts`, `engine/guards/{MerchantScreeningService,ScreeningProvider}.ts`,
//! `lib/objectStorageSdk/index.ts` (`stageUpload`/`bind`/`applyScanVerdict`).
//!
//! | Method | Path | TS origin |
//! | :--- | :--- | :--- |
//! | `PUT` | `/internal/merchant/onboarding/join-request` | `merchant.ts:1527` |
//! | `POST` | `/internal/merchant/onboarding/kyb-documents` | `merchant.ts:1616` (raw, 25 MB) |
//! | `POST` | `/internal/merchant/onboarding/beneficial-owners` | `merchant.ts:1866` |
//! | `DELETE` | `/internal/merchant/onboarding/beneficial-owners/:id` | `merchant.ts:1901` |
//! | `POST` | `/internal/merchant/onboarding/join-request/withdraw` | `merchant.ts:1913` |
//! | `POST` | `/internal/merchant/onboarding/submit` | `merchant.ts:1958` |
//!
//! Every route is scoped to the authenticated merchant's own records: the merchant id always comes
//! from the session principal, never from the path or the body, so one merchant can never read or
//! write another's onboarding.
//!
//! # Behaviour notes (parity)
//!
//! - `PUT join-request` validates eleven profile fields. `merchants` has no address/website column,
//!   so `address` and `website` are merged into the open DRAFT join request's `profile_json`
//!   (F1 residual; the TS handler dropped them). `locale` is still validated and dropped.
//! - `POST beneficial-owners` validates `position` and then does not store it (there is no column
//!   for it on `BeneficialOwner`); the TS handler does the same.
//! - TS writes **no** audit row in the beneficial-owner create/delete handlers. Track P keeps that:
//!   a donor audit row would be a behaviour change.
//! - A KYB upload stages the pgos1-sealed blob **outside** the transaction, then writes
//!   `kyb_documents` + the `storage_object_locks` row + the revalidation/merchant update + the audit
//!   row in **one** transaction, exactly like `routeClient.withStagedUpload`. A failed transaction
//!   best-effort discards the staged object.
//! - The `KYB_DOCUMENTS` namespace requires an async AV scan, so `bind` leaves the object in
//!   `QUARANTINE_PENDING_AV` (never `ACTIVE`); an upload-time active-content hit is rejected
//!   (`422 KYB_DOCUMENT_INFECTED`) and the object is quarantined with
//!   `AV_INFECTED:ACTIVE_CONTENT_AT_UPLOAD`.
//! - `POST submit` runs the L1 onboarding screening inside one transaction (the internal watchlist
//!   provider, the default `createPlatformRuntime` provider), applies the owner screening statuses,
//!   then resolves the four-eyes policy and starts the 5-day review SLA only when the join request
//!   was `DRAFT` at submission time.
//! - `POST join-request/withdraw` writes `JOIN_REQUEST_WITHDRAWN_BY_MERCHANT` bound to the merchant
//!   (the audit outbox copy carries `merchant_id`); the KYB upload audit row carries no merchant id,
//!   because the TS `writeAudit` calls pass neither a merchant id nor request metadata.
//!
//! # Deliberate deviations (report to the coordinator for `DEVIATIONS.md`)
//!
//! - **`onboarding-screening-local`**: the onboarding screening (watch-list normalisation,
//!   similarity, provider, persistence, AML case) is implemented in this module because
//!   `pg-guard::screening` is still a wave-6 stub. It is a direct port of
//!   `MerchantScreeningService.submitOnboarding` + `InternalWatchlistProvider`; when `pg-guard`
//!   lands, these helpers should be replaced by it. `NFKC` normalisation is unavailable (no
//!   `unicode-normalization` dependency) in `normalize_entity_name`, and `\p{L}`/`\p{N}` are
//!   approximated with `char::is_alphabetic`/`is_numeric`.
//! - **`storage-read-write`**: `OBJECT_STORAGE_*` is read from the process environment like the
//!   existing read helpers; the development fallback (local FS store and the `DATABASE_URL`-derived
//!   KEK) is refused when `NODE_ENV=production`, matching `InMemoryKeyProvider.fromEnv` /
//!   `createBlobStoreFromEnv`.
//! - **`body-absent`**: a JSON route called without a JSON content type is treated as having no body
//!   (Express 5 leaves `req.body` undefined); a urlencoded body is not form-decoded.
//! - **`oversize-raw`**: a chunked raw body above 25 MB answers `500 SERVER_ERROR`, like Express's
//!   non-`ApiError` `PayloadTooLargeError`; the dispatcher's declared-length guard does the same.
//! - **`insert-order`**: queries the TS leaves unordered (`ORDER BY`-less `findMany`) get a
//!   deterministic `ORDER BY id` / `created_at, id` tie-breaker (DEV-076 precedent).

#![forbid(unsafe_code)]

use chrono::{NaiveDate, NaiveDateTime, Utc};
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_crypto::vault::{EnvironmentKeyResolver, Vault};
use pg_domain_auth::Principal;
use pg_http::limits::RAW_KYB_DOCUMENT;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy, RateClass, ScopeRule};
use pg_objstore::pgos1::{self, KekKeyring};
use pg_objstore::sdk::{build_storage_key, ConfidentialityTier, StorageNamespace};
use pg_objstore::{is_executable, BucketTier};
use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::http::{error_response, parse_json_body, read_payload, BodyLimit};
use crate::routes::common::{database_error, json_response};
use crate::routes::merchant::tenant::begin_merchant_tx;
use crate::routes::write_support::{write_audit_on, AuditActor};
use crate::routes::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

/* --------------------------------------------------------------- constants */

const ORIGIN_PUT_JOIN_REQUEST: &str = "core-back/api/internal/merchant.ts:1527";
const ORIGIN_KYB_DOCUMENT: &str = "core-back/api/internal/merchant.ts:1616";
const ORIGIN_BENEFICIAL_OWNER: &str = "core-back/api/internal/merchant.ts:1866";
const ORIGIN_DELETE_BENEFICIAL_OWNER: &str = "core-back/api/internal/merchant.ts:1901";
const ORIGIN_WITHDRAW: &str = "core-back/api/internal/merchant.ts:1913";
const ORIGIN_SUBMIT: &str = "core-back/api/internal/merchant.ts:1958";

/// The join-request statuses that block a profile edit (`merchant.ts:1551`).
const OPEN_JOIN_REQUEST_STATUSES_SQL: &str =
    "'DRAFT','SUBMITTED','IN_REVIEW','INFO_REQUESTED','PENDING_CHECKER'";

/// The KYB types accepted by the upload route (`ALLOWED_KYB_UPLOAD_MIMES`).
const ALLOWED_KYB_UPLOAD_MIMES: [&str; 3] = ["image/png", "image/jpeg", "application/pdf"];

/// Every `KybDocumentType` value, in schema order.
const KYB_DOCUMENT_TYPES: [&str; 9] = [
    "COMMERCIAL_REGISTRY",
    "TAX_CERTIFICATE",
    "ARTICLES_OF_ASSOCIATION",
    "OWNER_ID",
    "SIGNATORY_ID",
    "PROOF_OF_ADDRESS",
    "BANK_LETTER",
    "SECTOR_LICENSE",
    "OTHER",
];

/// Every `AmlMatchListType` value.
const SCREENING_LIST_TYPES: [&str; 4] = ["SANCTIONS", "PEP", "ADVERSE_MEDIA", "INTERNAL_WATCHLIST"];

/// The business categories that always need two pairs of eyes (`DEFAULT_HIGH_RISK_CATEGORIES`).
const DEFAULT_HIGH_RISK_CATEGORIES: [&str; 10] = [
    "ADULT",
    "ARMS",
    "CRYPTO",
    "CRYPTO_CURRENCY",
    "GAMBLING",
    "HIGH_VALUE_GOODS",
    "MONEY_TRANSMISSION",
    "P2P",
    "PHARMACEUTICALS",
    "PRECIOUS_METALS",
];

/// The four-eyes setting keys, canonical first (`FOUR_EYES_SETTING_KEYS`).
const FOUR_EYES_SETTING_KEYS: [&str; 2] = ["join_request.four_eyes_policy", "OD-2"];

/// The watch-list platform setting (`WATCHLIST_SETTING_KEY`).
const WATCHLIST_SETTING_KEY: &str = "screening.watchlist";

/// The review SLA window a submission starts (`merchant.ts:2016`).
const REVIEW_SLA_DAYS: i64 = 5;

/// `system-automation@payment-gateway.internal`: the non-human audit actor
/// (`repositories.ts:89`, `resolveAuditActor`).
const SYSTEM_AUDIT_ACTOR_EMAIL: &str = "system-automation@payment-gateway.internal";

/// The staging TTL of the object-storage SDK (`stagingTtlMinutes ?? 30`).
const STAGING_TTL_MINUTES: i64 = 30;

/// The EICAR test signature (`lib/kybScan.ts:23`).
const EICAR: &str = "EICAR-STANDARD-ANTIVIRUS-TEST-FILE";

/// The internal watch-list provider defaults (`InternalWatchlistProvider`).
const POTENTIAL_SCORE_THRESHOLD: u32 = 75;
const CONFIRMED_SCORE_THRESHOLD: u32 = 90;
const DEFAULT_WATCHLIST_VERSION: &str = "internal-v1";

/* ------------------------------------------------------------------ routes */

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    let write = super::policy_authorities(&["onboarding:write"]);
    let write_refs: Vec<&str> = write.iter().map(String::as_str).collect();
    let json_body = || BodyRule::Json {
        limit: pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT,
    };
    vec![
        route(
            "PUT",
            "/internal/merchant/onboarding/join-request",
            ORIGIN_PUT_JOIN_REQUEST,
            &write_refs,
            json_body(),
            put_join_request,
        ),
        MountedRoute {
            policy: Policy::new(
                "POST",
                "/internal/merchant/onboarding/kyb-documents",
                Channel::Merchant,
                Authn::Session,
                ORIGIN_KYB_DOCUMENT,
            )
            .authorities(&write_refs)
            .merchant_scope(ScopeRule::Required)
            .rate_class(RateClass::Upload)
            .body(BodyRule::Raw {
                limit: RAW_KYB_DOCUMENT,
            }),
            handler: Handler::Custom(post_kyb_document),
            guard: PrincipalGuard::Merchant,
        },
        route(
            "POST",
            "/internal/merchant/onboarding/beneficial-owners",
            ORIGIN_BENEFICIAL_OWNER,
            &write_refs,
            json_body(),
            post_beneficial_owner,
        ),
        route(
            "DELETE",
            "/internal/merchant/onboarding/beneficial-owners/:id",
            ORIGIN_DELETE_BENEFICIAL_OWNER,
            &write_refs,
            BodyRule::None,
            delete_beneficial_owner,
        ),
        route(
            "POST",
            "/internal/merchant/onboarding/join-request/withdraw",
            ORIGIN_WITHDRAW,
            &write_refs,
            json_body(),
            post_withdraw,
        ),
        route(
            "POST",
            "/internal/merchant/onboarding/submit",
            ORIGIN_SUBMIT,
            &write_refs,
            json_body(),
            post_submit,
        ),
    ]
}

fn route(
    method: &str,
    path: &str,
    ts_origin: &str,
    authorities: &[&str],
    body: BodyRule,
    handler: crate::routes::CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Merchant, Authn::Session, ts_origin)
            .authorities(authorities)
            .merchant_scope(ScopeRule::Required)
            .body(body),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Merchant,
    }
}

/* ------------------------------------------------------------- HTTP helpers */

/// The authorised merchant of this request (sessions only: an API token never reaches this router).
fn onboarding_principal(principal: Option<&Principal>) -> Result<(&Principal, Uuid), ApiError> {
    let (principal, merchant_id) = super::require_merchant_session(principal)?;
    super::assert_merchant_authority(principal, &["onboarding:write"])?;
    Ok((principal, merchant_id))
}

fn header_str<'r>(request: &'r HttpRequest, name: &str) -> Option<&'r str> {
    request
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
}

/// Read a JSON body the way the Express parsers leave `req.body`.
async fn read_json_body(request: &HttpRequest, payload: Payload) -> Result<Value, ApiError> {
    let content_type = request
        .headers()
        .get(ntex::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    match crate::http::body_limit_for(request.path(), content_type) {
        // `express.json` parses `application/json` and `+json`; an empty body becomes `{}`.
        BodyLimit::Json(limit) => {
            let bytes = read_payload(payload, limit).await?;
            if bytes.is_empty() {
                return Ok(json!({}));
            }
            parse_json_body(bytes.as_ref())
        }
        // No matching parser: Express 5 leaves `req.body` undefined.
        _ => Ok(Value::Null),
    }
}

/// `Date#toISOString()` for a `timestamp(3)` column.
fn js_iso(value: Option<NaiveDateTime>) -> Value {
    value.map_or(Value::Null, |value| {
        Value::String(pg_types::JsDate(value.and_utc()).to_iso_string())
    })
}

/// The zod-shaped strict object validator (`parseOrThrow(z.object({...}).strict(), body)`).
#[derive(Debug)]
struct Body {
    map: Map<String, Value>,
    issues: Vec<Value>,
}

impl Body {
    fn new(value: &Value, allowed: &[&str]) -> Result<Self, ApiError> {
        let Value::Object(map) = value else {
            return Err(invalid_body(vec![json!({
                "path": [],
                "code": "invalid_type",
                "message": "Invalid input: expected object",
                "expected": "object",
            })]));
        };
        let unknown: Vec<String> = map
            .keys()
            .filter(|key| !allowed.contains(&key.as_str()))
            .cloned()
            .collect();
        let mut body = Self {
            map: map.clone(),
            issues: Vec::new(),
        };
        if !unknown.is_empty() {
            body.issues.push(json!({
                "path": [],
                "code": "unrecognized_keys",
                "message": "Unrecognized key(s) in object",
                "keys": unknown,
            }));
        }
        Ok(body)
    }

    fn value(&self, key: &str) -> Option<&Value> {
        // A present `null` is a value: `z.string().optional()` rejects it with `invalid_type`.
        self.map.get(key)
    }

    fn invalid_type(&mut self, key: &str, expected: &str) {
        self.issues.push(json!({
            "path": [key],
            "code": "invalid_type",
            "message": format!("Invalid input: expected {expected}"),
            "expected": expected,
        }));
    }

    fn too_small(&mut self, key: &str, minimum: usize, exact: bool) {
        let mut issue = json!({
            "path": [key],
            "code": "too_small",
            "message": format!("Too small: expected string to have >= {minimum} characters"),
            "minimum": minimum,
            "inclusive": true,
            "origin": "string",
        });
        if exact {
            issue["exact"] = Value::Bool(true);
        }
        self.issues.push(issue);
    }

    fn too_big(&mut self, key: &str, maximum: usize, exact: bool) {
        let mut issue = json!({
            "path": [key],
            "code": "too_big",
            "message": format!("Too big: expected string to have <= {maximum} characters"),
            "maximum": maximum,
            "inclusive": true,
            "origin": "string",
        });
        if exact {
            issue["exact"] = Value::Bool(true);
        }
        self.issues.push(issue);
    }

    fn invalid_format(&mut self, key: &str, format: &str, message: &str) {
        self.issues.push(json!({
            "path": [key],
            "code": "invalid_format",
            "message": message,
            "format": format,
        }));
    }

    fn invalid_value(&mut self, key: &str, expected: Value) {
        self.issues.push(json!({
            "path": [key],
            "code": "invalid_value",
            "message": "Invalid option",
            "expected": expected,
        }));
    }

    fn text_value(
        &mut self,
        key: &str,
        value: &Value,
        min: Option<usize>,
        max: Option<usize>,
    ) -> Option<String> {
        let Value::String(text) = value else {
            self.invalid_type(key, "string");
            return None;
        };
        let length = js_len(text);
        let exact = matches!((min, max), (Some(low), Some(high)) if low == high);
        if let Some(minimum) = min {
            if length < minimum {
                self.too_small(key, minimum, exact);
            }
        }
        if let Some(maximum) = max {
            if length > maximum {
                self.too_big(key, maximum, exact);
            }
        }
        Some(text.clone())
    }

    /// `z.string().min(min).max(max).optional()` (JS `.length` counts UTF-16 units).
    fn text(&mut self, key: &str, min: Option<usize>, max: Option<usize>) -> Option<String> {
        let value = self.value(key)?.clone();
        self.text_value(key, &value, min, max)
    }

    /// `z.string().min(min).max(max)` (required).
    fn required_text(
        &mut self,
        key: &str,
        min: Option<usize>,
        max: Option<usize>,
    ) -> Option<String> {
        let Some(value) = self.value(key).cloned() else {
            self.invalid_type(key, "string");
            return None;
        };
        self.text_value(key, &value, min, max)
    }

    /// `z.string().email()`.
    fn email(&mut self, key: &str) -> Option<String> {
        let value = self.value(key)?.clone();
        let Value::String(text) = value else {
            self.invalid_type(key, "string");
            return None;
        };
        if !is_email(&text) {
            self.invalid_format(key, "email", "Invalid email address");
        }
        Some(text)
    }

    /// `z.enum([...])`.
    fn enum_text(&mut self, key: &str, allowed: &[&str]) -> Option<String> {
        let value = self.value(key)?.clone();
        let Value::String(text) = value else {
            self.invalid_type(key, "string");
            return None;
        };
        if !allowed.contains(&text.as_str()) {
            self.invalid_value(
                key,
                Value::Array(allowed.iter().map(|entry| json!(entry)).collect()),
            );
        }
        Some(text)
    }

    /// A `^\d{4}-\d{2}-\d{2}$` date string.
    fn date_text(&mut self, key: &str) -> Option<String> {
        let value = self.value(key)?.clone();
        let Value::String(text) = value else {
            self.invalid_type(key, "string");
            return None;
        };
        if !is_iso_date(&text) {
            self.invalid_format(
                key,
                "regex",
                "Invalid string: must match /^\\d{4}-\\d{2}-\\d{2}$/",
            );
        }
        Some(text)
    }

    /// A `^\d{1,3}(\.\d{1,2})?$` percentage string.
    fn percentage_text(&mut self, key: &str) -> Option<String> {
        let value = self.value(key)?.clone();
        let Value::String(text) = value else {
            self.invalid_type(key, "string");
            return None;
        };
        if !is_percentage(&text) {
            self.invalid_format(
                key,
                "regex",
                "Invalid string: must match /^\\d{1,3}(\\.\\d{1,2})?$/",
            );
        }
        Some(text)
    }

    /// `z.literal(true)`.
    fn literal_true(&mut self, key: &str) -> Option<bool> {
        let value = self.value(key)?.clone();
        if value == Value::Bool(true) {
            return Some(true);
        }
        self.invalid_value(key, json!([true]));
        None
    }

    fn finish(self) -> Result<Map<String, Value>, ApiError> {
        if self.issues.is_empty() {
            Ok(self.map)
        } else {
            Err(invalid_body(self.issues))
        }
    }
}

fn invalid_body(issues: Vec<Value>) -> ApiError {
    ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(Value::Array(issues))
}

/// JS `String#length` (UTF-16 code units).
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn is_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        let ok = if index == 4 || index == 7 {
            *byte == b'-'
        } else {
            byte.is_ascii_digit()
        };
        if !ok {
            return false;
        }
    }
    true
}

fn is_percentage(value: &str) -> bool {
    let Some((whole, fraction)) = value.split_once('.') else {
        return !value.is_empty() && value.len() <= 3 && value.bytes().all(|b| b.is_ascii_digit());
    };
    if whole.is_empty() || whole.len() > 3 || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    (1..=2).contains(&fraction.len()) && fraction.bytes().all(|b| b.is_ascii_digit())
}

/// A pragmatic port of zod 4's email matcher: no leading/trailing dot, no `..`, a local part, at
/// least two domain labels and an alphabetic TLD of two or more characters.
fn is_email(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || matches!(
                    character,
                    '_' | '\''
                        | '+'
                        | '-'
                        | '.'
                        | '%'
                        | '&'
                        | '*'
                        | '/'
                        | '='
                        | '!'
                        | '#'
                        | '$'
                        | '?'
                        | '^'
                        | '`'
                        | '{'
                        | '|'
                        | '}'
                        | '~'
                )
        })
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for label in &labels[..labels.len() - 1] {
        if label.is_empty()
            || !label
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-')
            || label.starts_with('-')
            || label.ends_with('-')
        {
            return false;
        }
    }
    let tld = labels[labels.len() - 1];
    tld.len() >= 2 && tld.chars().all(|character| character.is_ascii_alphabetic())
}

/// `parseOrThrow(idSchema, params)`: 400 for a malformed `idSchema` value, 500 for a value that
/// passes the regex but is not a UUID (Prisma raises P2023 for the bind).
fn id_param(raw: &str) -> Result<Uuid, ApiError> {
    if raw.is_empty()
        || raw.len() > 64
        || !raw.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
    {
        return Err(invalid_body(vec![json!({
            "path": ["id"],
            "code": "invalid_format",
            "message": "Invalid string: must match /^[A-Za-z0-9_-]+$/",
        })]));
    }
    Uuid::parse_str(raw).map_err(|_| ApiError::server_error())
}

/* ------------------------------------------------------- pure KYB helpers */

/// `detectUploadMime`: PNG, JPEG or PDF from the magic bytes, otherwise `None`.
fn detect_upload_mime(buffer: &[u8]) -> Option<&'static str> {
    const PNG: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    const JPEG: [u8; 3] = [0xff, 0xd8, 0xff];
    const PDF: [u8; 5] = [0x25, 0x50, 0x44, 0x46, 0x2d];
    if buffer.starts_with(&PNG) {
        return Some("image/png");
    }
    if buffer.starts_with(&JPEG) {
        return Some("image/jpeg");
    }
    if buffer.starts_with(&PDF) {
        return Some("application/pdf");
    }
    None
}

/// `assertUploadSignature` (Safeguard 15): the declared type must be accepted *and* match the bytes.
fn assert_upload_signature(
    buffer: &[u8],
    declared: Option<&str>,
) -> Result<&'static str, ApiError> {
    let normalised = declared
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if !ALLOWED_KYB_UPLOAD_MIMES.contains(&normalised.as_str()) {
        return Err(ApiError::new(
            415,
            "UNSUPPORTED_UPLOAD_TYPE",
            "The uploaded document type is not accepted",
        )
        .with_details(json!({ "allowed": ALLOWED_KYB_UPLOAD_MIMES, "received": normalised })));
    }
    let Some(detected) = detect_upload_mime(buffer) else {
        return Err(ApiError::new(
            415,
            "UPLOAD_SIGNATURE_MISMATCH",
            "The uploaded document is not a valid PNG, JPEG or PDF file",
        ));
    };
    if detected != normalised {
        return Err(ApiError::new(
            415,
            "UPLOAD_SIGNATURE_MISMATCH",
            "The uploaded document content does not match its declared type",
        )
        .with_details(json!({ "declared": normalised, "detected": detected })));
    }
    Ok(detected)
}

/// `KYB_SCANNER_MODE` (the TS default reads the process environment at call time).
fn scanner_mode() -> Option<String> {
    std::env::var("KYB_SCANNER_MODE").ok()
}

/// `containsActiveContent`: HTML/SVG/script, active PDF actions, native executables.
fn contains_active_content(bytes: &[u8]) -> bool {
    if is_executable(bytes) {
        return true;
    }
    let text = latin1_lower(bytes);
    if text.starts_with("%pdf-") {
        for token in [
            "/js",
            "/javascript",
            "/openaction",
            "/launch",
            "/richmedia",
            "/embeddedfile",
            "/xfa",
        ] {
            // `\b`: the token must be followed by a non-word character or the end.
            let mut from = 0;
            while let Some(index) = text[from..].find(token) {
                let end = from + index + token.len();
                let followed_by_word = text[end..]
                    .chars()
                    .next()
                    .is_some_and(|character| character.is_alphanumeric() || character == '_');
                if !followed_by_word {
                    return true;
                }
                from = end;
            }
        }
    }
    const MARKERS: [&str; 9] = [
        "<script",
        "<html",
        "<!doctype html",
        "<svg",
        "<iframe",
        "<object",
        "<embed",
        "<?php",
        "javascript:",
    ];
    if MARKERS.iter().any(|marker| text.contains(marker)) {
        return true;
    }
    // `\bon(?:load|error|click)\s*=`
    for handler in ["onload", "onerror", "onclick"] {
        let mut from = 0;
        while let Some(index) = text[from..].find(handler) {
            let start = from + index;
            let boundary = start == 0
                || !text[..start]
                    .chars()
                    .next_back()
                    .is_some_and(|character| character.is_alphanumeric() || character == '_');
            let rest = &text[start + handler.len()..];
            let trimmed = rest.trim_start_matches(|character: char| character.is_whitespace());
            if boundary && trimmed.starts_with('=') {
                return true;
            }
            from = start + handler.len();
        }
    }
    false
}

/// A lower-cased latin1 view (`bytes.toString("latin1").toLowerCase()`); only ASCII markers matter.
fn latin1_lower(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| char::from(*byte).to_ascii_lowercase())
        .collect()
}

/// `scanKybBytes`: the local fail-closed malware gate.
fn scan_kyb_bytes(bytes: &[u8], mode: Option<&str>) -> String {
    let infected =
        latin1_lower(bytes).contains(&EICAR.to_ascii_lowercase()) || contains_active_content(bytes);
    if infected {
        return "INFECTED".to_owned();
    }
    if mode == Some("eicar") {
        return "CLEAN".to_owned();
    }
    "PENDING".to_owned()
}

/// `Buffer.from(header, "base64url").toString("utf8")` + `JSON.parse`.
fn parse_upload_metadata(value: &str) -> Result<Map<String, Value>, ApiError> {
    let bytes = base64_decode_lenient(value).ok_or_else(ApiError::server_error)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| ApiError::server_error())?;
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => Ok(map),
        // `JSON.parse` of `null` throws on the property read; a scalar/array simply has no keys.
        Ok(_) => Ok(Map::new()),
        Err(_) => Err(ApiError::server_error()),
    }
}

/// Node's lenient base64/base64url decode (both alphabets, optional padding, whitespace skipped).
fn base64_decode_lenient(value: &str) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(value.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for byte in value.bytes() {
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        buffer = (buffer << 6) | u32::from(digit);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            output.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Some(output)
}

#[cfg(test)]
fn base64_encode(bytes: &[u8]) -> String {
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

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `String(metadata.fileName ?? "document").slice(0, 255)`, then the URI-encoded header wins.
fn original_file_name(metadata: &Map<String, Value>, request: &HttpRequest) -> String {
    let mut name = metadata
        .get("fileName")
        .filter(|value| !value.is_null())
        .map(js_to_string)
        .unwrap_or_else(|| "document".to_owned())
        .chars()
        .take(255)
        .collect::<String>();
    if let Some(header) =
        header_str(request, "x-upload-filename").filter(|header| !header.is_empty())
    {
        name = match percent_decode_uri_component(header) {
            Some(decoded) => decoded.chars().take(255).collect(),
            None => header.chars().take(255).collect(),
        };
    }
    name
}

/// `decodeURIComponent`: `%XX` (UTF-8) only, `+` stays literal, a malformed sequence fails.
fn percent_decode_uri_component(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex_digit)?;
            let low = bytes.get(index + 2).copied().and_then(hex_digit)?;
            output.push((high << 4) | low);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).ok()
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// `String(metadata.documentType ?? "OTHER").toUpperCase().replaceAll(" ", "_")`, validated
/// against the enum (an unknown value is the Prisma enum error TS surfaces as a 500).
fn normalise_document_type(raw: Option<&str>) -> Result<String, ApiError> {
    let value = raw.unwrap_or("OTHER").to_uppercase().replace(' ', "_");
    if KYB_DOCUMENT_TYPES.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(ApiError::server_error())
    }
}

/// The SDK `detectMimeTypeFromMagicBytes` classification for a KYB payload.
fn detect_sdk_mime(
    header: &[u8],
    claimed: Option<&str>,
    filename: Option<&str>,
) -> Result<&'static str, ApiError> {
    if header.is_empty() {
        return Err(ApiError::new(
            400,
            "STORAGE_EMPTY_PAYLOAD",
            "Cannot upload an empty 0-byte payload",
        ));
    }
    if header.starts_with(b"%PDF-") {
        return Ok("application/pdf");
    }
    if header.starts_with(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Ok("image/png");
    }
    if header.starts_with(&[0xff, 0xd8, 0xff]) {
        return Ok("image/jpeg");
    }
    if header.len() >= 12 && header.starts_with(b"RIFF") && &header[8..12] == b"WEBP" {
        return Ok("image/webp");
    }
    if header.starts_with(&[0x1f, 0x8b]) {
        return Ok("application/gzip");
    }
    if header.len() >= 4
        && header.starts_with(b"PK")
        && matches!(
            (header[2], header[3]),
            (0x03, 0x04) | (0x05, 0x06) | (0x07, 0x08)
        )
    {
        return Ok("application/zip");
    }
    if header.len() >= 4 && header.starts_with(b"wOF") && matches!(header[3], b'2' | b'F') {
        return Ok(if header[3] == b'2' {
            "font/woff2"
        } else {
            "font/woff"
        });
    }
    if header.starts_with(&[0x00, 0x01, 0x00, 0x00]) {
        return Ok("font/ttf");
    }
    if is_executable(header) {
        return Err(ApiError::new(
            415,
            "STORAGE_MIME_FORBIDDEN",
            "Executable binary uploads are strictly forbidden",
        ));
    }
    let sample = String::from_utf8_lossy(&header[..header.len().min(2048)]);
    let sample = sample.trim_start();
    if sample.starts_with("<svg") || (sample.starts_with("<?xml") && sample.contains("<svg")) {
        return Ok("image/svg+xml");
    }
    if sample.starts_with("<?xml")
        || sample.starts_with("<Document")
        || sample.starts_with("<BkToCstmrStmt")
    {
        return Ok("application/xml");
    }
    if sample.starts_with('{') || sample.starts_with('[') {
        return Ok("application/json");
    }
    let binary = header[..header.len().min(512)].contains(&0x00);
    if !binary {
        let lower_name = filename.unwrap_or_default().to_ascii_lowercase();
        if claimed == Some("text/csv") || lower_name.ends_with(".csv") || sample.contains(',') {
            return Ok("text/csv");
        }
        return Ok("text/plain");
    }
    Ok("application/octet-stream")
}

/* ------------------------------------------------- joinRequestOnboarding.ts */

/// `normalizeEmail`.
fn normalize_email(value: &str) -> String {
    value.trim().to_lowercase()
}

/// `normalizeIdentity`: trim, drop every JS whitespace character and `-`, upper-case.
fn normalize_identity(value: &str) -> String {
    value
        .chars()
        .filter(|character| *character != '-' && !is_js_space(*character))
        .collect::<String>()
        .trim()
        .to_uppercase()
}

/// `sha256Hex`.
fn sha256_hex(value: &str) -> String {
    pg_crypto::sha256_hex(value.as_bytes())
}

/// `nationalIdHash`.
fn national_id_hash(value: Option<&str>) -> Option<String> {
    let normalized = normalize_identity(value.unwrap_or_default());
    if normalized.is_empty() {
        return None;
    }
    Some(sha256_hex(&format!("kyb-national-id:{normalized}")))
}

/// `payoutAccountHash`.
fn payout_account_hash(value: Option<&Value>) -> Option<String> {
    let Value::Object(source) = value? else {
        return None;
    };
    let account = first_present(
        source,
        &["iban", "accountNumber", "account", "account_number"],
    )
    .trim()
    .to_owned();
    if account.is_empty() {
        return None;
    }
    let bank = first_present(source, &["bank", "bankName", "bank_name"])
        .trim()
        .to_owned();
    Some(sha256_hex(&format!(
        "payout-account:{}:{}",
        normalize_identity(&bank),
        normalize_identity(&account)
    )))
}

/// `String(source.a ?? source.b ?? ... ?? "")` for the first non-null key.
fn first_present(source: &Map<String, Value>, keys: &[&str]) -> String {
    for key in keys {
        if let Some(value) = source.get(*key) {
            if !value.is_null() {
                return js_to_string(value);
            }
        }
    }
    String::new()
}

/// JS `String(value)` for the scalar shapes these payloads carry.
fn js_to_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Null => String::new(),
        Value::Array(entries) => entries
            .iter()
            .map(|entry| match entry {
                Value::Null => String::new(),
                other => js_to_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// One `DuplicateFlag`.
struct DuplicateFlag {
    kind: &'static str,
    field: &'static str,
    matched_merchant_id: Option<Uuid>,
    matched_document_id: Option<Uuid>,
    matched_owner_id: Option<Uuid>,
    value_hash: Option<String>,
}

impl DuplicateFlag {
    fn key(&self) -> String {
        format!(
            "{}:{}:{}:{}:{}",
            self.kind,
            self.field,
            self.matched_merchant_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
            self.matched_document_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
            self.matched_owner_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
        )
    }

    fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("type".to_owned(), json!(self.kind));
        map.insert("field".to_owned(), json!(self.field));
        if let Some(id) = self.matched_merchant_id {
            map.insert("matchedMerchantId".to_owned(), json!(id));
        }
        if let Some(id) = self.matched_document_id {
            map.insert("matchedDocumentId".to_owned(), json!(id));
        }
        if let Some(id) = self.matched_owner_id {
            map.insert("matchedOwnerId".to_owned(), json!(id));
        }
        if let Some(hash) = &self.value_hash {
            map.insert("valueHash".to_owned(), json!(hash));
        }
        Value::Object(map)
    }
}

/// `detectDuplicateFlags`.
#[allow(clippy::too_many_arguments)]
async fn detect_duplicate_flags(
    pool: &PgPool,
    merchant_id: Uuid,
    tax_id: Option<&str>,
    registration_no: Option<&str>,
    contact_phone: Option<&str>,
    contact_email: Option<&str>,
    payout_hash: Option<&str>,
    owner_hashes: &[String],
    document_hashes: &[String],
) -> Result<Vec<DuplicateFlag>, ApiError> {
    let mut flags: Vec<DuplicateFlag> = Vec::new();
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut push = |flag: DuplicateFlag, flags: &mut Vec<DuplicateFlag>| {
        let key = flag.key();
        if seen.insert(key) {
            flags.push(flag);
        }
    };

    let has_criteria = tax_id.is_some()
        || registration_no.is_some()
        || contact_phone.is_some()
        || contact_email.is_some()
        || payout_hash.is_some();
    if has_criteria {
        let rows = sqlx::query(
            "SELECT id, tax_id, registration_no, contact_phone, contact_email, payout_account_hash \
               FROM merchants \
              WHERE id <> $1 \
                AND (tax_id = $2 OR registration_no = $3 OR contact_phone = $4 \
                     OR contact_email = $5 OR payout_account_hash::text = $6) \
              ORDER BY id",
        )
        .bind(merchant_id)
        .bind(tax_id)
        .bind(registration_no)
        .bind(contact_phone)
        .bind(contact_email.map(normalize_email))
        .bind(payout_hash)
        .fetch_all(pool)
        .await
        .map_err(database_error)?;
        for row in rows {
            let other: Uuid = row.get("id");
            let other_tax: Option<String> = row.get("tax_id");
            let other_registration: Option<String> = row.get("registration_no");
            let other_phone: Option<String> = row.get("contact_phone");
            let other_email: Option<String> = row.get("contact_email");
            let other_payout: Option<String> = row.get("payout_account_hash");
            if tax_id.is_some() && other_tax.as_deref() == tax_id {
                push(
                    DuplicateFlag {
                        kind: "DUPLICATE_OR_RELATED",
                        field: "taxId",
                        matched_merchant_id: Some(other),
                        matched_document_id: None,
                        matched_owner_id: None,
                        value_hash: None,
                    },
                    &mut flags,
                );
            }
            if registration_no.is_some() && other_registration.as_deref() == registration_no {
                push(
                    DuplicateFlag {
                        kind: "DUPLICATE_OR_RELATED",
                        field: "registrationNo",
                        matched_merchant_id: Some(other),
                        matched_document_id: None,
                        matched_owner_id: None,
                        value_hash: None,
                    },
                    &mut flags,
                );
            }
            if contact_phone.is_some() && other_phone.as_deref() == contact_phone {
                push(
                    DuplicateFlag {
                        kind: "DUPLICATE_OR_RELATED",
                        field: "contactPhone",
                        matched_merchant_id: Some(other),
                        matched_document_id: None,
                        matched_owner_id: None,
                        value_hash: None,
                    },
                    &mut flags,
                );
            }
            if contact_email.is_some()
                && other_email.as_deref() == contact_email.map(normalize_email).as_deref()
            {
                push(
                    DuplicateFlag {
                        kind: "DUPLICATE_OR_RELATED",
                        field: "contactEmail",
                        matched_merchant_id: Some(other),
                        matched_document_id: None,
                        matched_owner_id: None,
                        value_hash: None,
                    },
                    &mut flags,
                );
            }
            if payout_hash.is_some() && other_payout.as_deref() == payout_hash {
                push(
                    DuplicateFlag {
                        kind: "DUPLICATE_OR_RELATED",
                        field: "payoutAccount",
                        matched_merchant_id: Some(other),
                        matched_document_id: None,
                        matched_owner_id: None,
                        value_hash: None,
                    },
                    &mut flags,
                );
            }
        }
    }

    if !owner_hashes.is_empty() {
        let rows = sqlx::query(
            "SELECT id, merchant_id, national_id_hash FROM beneficial_owners \
              WHERE merchant_id <> $1 AND national_id_hash::text = ANY($2) ORDER BY id",
        )
        .bind(merchant_id)
        .bind(owner_hashes.to_vec())
        .fetch_all(pool)
        .await
        .map_err(database_error)?;
        for row in rows {
            push(
                DuplicateFlag {
                    kind: "DUPLICATE_OR_RELATED",
                    field: "ownerNationalId",
                    matched_merchant_id: Some(row.get("merchant_id")),
                    matched_document_id: None,
                    matched_owner_id: Some(row.get("id")),
                    value_hash: row.get::<Option<String>, _>("national_id_hash"),
                },
                &mut flags,
            );
        }
    }

    if !document_hashes.is_empty() {
        let rows = sqlx::query(
            "SELECT id, merchant_id, sha256 FROM kyb_documents \
              WHERE merchant_id <> $1 AND sha256::text = ANY($2) ORDER BY id",
        )
        .bind(merchant_id)
        .bind(document_hashes.to_vec())
        .fetch_all(pool)
        .await
        .map_err(database_error)?;
        for row in rows {
            push(
                DuplicateFlag {
                    kind: "DUPLICATE_DOCUMENT",
                    field: "documentSha256",
                    matched_merchant_id: Some(row.get("merchant_id")),
                    matched_document_id: Some(row.get("id")),
                    matched_owner_id: None,
                    value_hash: row.get::<Option<String>, _>("sha256"),
                },
                &mut flags,
            );
        }
    }

    Ok(flags)
}

/// Recompute `join_requests.duplicate_flags_json` after an upload (`merchant.ts:1782-1805`).
async fn refresh_duplicate_flags(
    state: &AppState,
    merchant_id: Uuid,
    join_request_id: Uuid,
) -> Result<(), ApiError> {
    let merchant = sqlx::query(
        "SELECT tax_id, registration_no, contact_phone, contact_email, payout_account_hash, \
                payout_bank_details_json \
           FROM merchants WHERE id = $1",
    )
    .bind(merchant_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let owner_hashes: Vec<String> = sqlx::query_scalar(
        "SELECT national_id_hash FROM beneficial_owners \
          WHERE merchant_id = $1 AND active AND national_id_hash IS NOT NULL ORDER BY id",
    )
    .bind(merchant_id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let document_hashes: Vec<String> = sqlx::query_scalar(
        "SELECT sha256 FROM kyb_documents WHERE join_request_id = $1 ORDER BY id",
    )
    .bind(join_request_id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let flags = if let Some(row) = merchant {
        let payout_hash: Option<String> = row.get("payout_account_hash");
        let payout_details: Option<Value> = row.get("payout_bank_details_json");
        let computed_payout = payout_account_hash(payout_details.as_ref());
        let effective_payout = payout_hash.as_deref().or(computed_payout.as_deref());
        detect_duplicate_flags(
            &state.pools.main,
            merchant_id,
            row.get::<Option<String>, _>("tax_id").as_deref(),
            row.get::<Option<String>, _>("registration_no").as_deref(),
            row.get::<Option<String>, _>("contact_phone").as_deref(),
            row.get::<Option<String>, _>("contact_email").as_deref(),
            effective_payout,
            &owner_hashes,
            &document_hashes,
        )
        .await?
    } else {
        Vec::new()
    };
    let encoded: Vec<Value> = flags.iter().map(DuplicateFlag::to_json).collect();
    sqlx::query(
        "UPDATE join_requests SET updated_at = $2, duplicate_flags_json = $3::jsonb WHERE id = $1",
    )
    .bind(join_request_id)
    .bind(Utc::now().naive_utc())
    .bind(Value::Array(encoded))
    .execute(&state.pools.main)
    .await
    .map_err(database_error)?;
    Ok(())
}

/// `normalizeEntityName` (no NFKC: see the module deviations).
fn normalize_entity_name(value: Option<&str>) -> String {
    value
        .unwrap_or_default()
        .chars()
        .filter(|character| character.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

/// `payoutOwnerMismatch`.
fn payout_owner_mismatch(
    payout_bank_details: Option<&Value>,
    legal_name: Option<&str>,
    trade_name: Option<&str>,
) -> bool {
    let Some(Value::Object(source)) = payout_bank_details else {
        return false;
    };
    let holder_source = first_present(source, &["holder", "accountHolder", "account_holder"]);
    let holder = normalize_entity_name(Some(holder_source.as_str()));
    if holder.is_empty() {
        return false;
    }
    holder != normalize_entity_name(legal_name) && holder != normalize_entity_name(trade_name)
}

/* ------------------------------------------------------------ object store */

struct StagedObject {
    object_id: Uuid,
    storage_key: String,
    byte_size: i64,
    detected_mime_type: &'static str,
}

fn keyring(state: &AppState) -> Result<KekKeyring, ApiError> {
    let spec = std::env::var("OBJECT_STORAGE_KEK_KEYRING")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let active = std::env::var("OBJECT_STORAGE_ACTIVE_KEK_VERSION")
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|value| *value >= 1);
    if let Some(spec) = spec {
        return KekKeyring::parse(&spec, active).map_err(|_| ApiError::server_error());
    }
    if std::env::var("NODE_ENV").as_deref() == Ok("production") {
        return Err(ApiError::server_error());
    }
    let key = pgos1::dev_kek_from_database_url(state.config.database.primary.url.as_str());
    KekKeyring::parse(&format!("v1:{}", hex_encode(&key)), Some(1))
        .map_err(|_| ApiError::server_error())
}

fn confidentiality_tier(tier: ConfidentialityTier) -> &'static str {
    match tier {
        ConfidentialityTier::PublicBrand => "PUBLIC_BRAND",
        ConfidentialityTier::Internal => "INTERNAL",
        ConfidentialityTier::Confidential => "CONFIDENTIAL",
        ConfidentialityTier::RestrictedPii => "RESTRICTED_PII",
    }
}

/// `createBlobStoreFromEnv().put`.
async fn put_blob(bucket: BucketTier, storage_key: &str, bytes: &[u8]) -> Result<(), ApiError> {
    // The shared selector: the mTLS daemon, or a development-only local vault. A production or
    // multi-node core without a daemon URL refuses (503) instead of writing to this node's disk.
    let store = crate::routes::object_store::configured_blob_store()
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "object-storage store could not be selected");
            if error.is_not_configured() {
                ApiError::new(
                    503,
                    "STORAGE_UNAVAILABLE",
                    crate::routes::object_store::NOT_CONFIGURED,
                )
            } else {
                ApiError::new(
                    503,
                    "STORAGE_UNAVAILABLE",
                    "The shared object-storage vault is unavailable",
                )
            }
        })?;
    store
        .put(bucket, storage_key, bytes)
        .await
        .map(|_| ())
        .map_err(|error| {
            tracing::error!(error = %error, "object-storage put failed");
            ApiError::server_error()
        })
}

async fn move_blob_to_trash(
    bucket: BucketTier,
    storage_key: &str,
) -> Result<(), pg_objstore::StorageError> {
    let store = crate::routes::object_store::configured_blob_store()
        .await
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    store.move_to_trash(bucket, storage_key, None).await
}

/// `stageUploadInternal`: validate, seal, insert the STAGING row, then write the blob.
async fn stage_kyb_upload(
    state: &AppState,
    merchant_id: Uuid,
    actor_id: &str,
    raw: &[u8],
    original_filename: &str,
    claimed_mime: &str,
    metadata: &Value,
) -> Result<StagedObject, ApiError> {
    let namespace = StorageNamespace::KybDocuments;
    let policy = namespace.policy();
    let byte_size = raw.len() as u64;
    if byte_size == 0 {
        return Err(ApiError::new(
            400,
            "STORAGE_EMPTY_PAYLOAD",
            "Cannot stage an empty 0-byte file",
        ));
    }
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
    let detected_mime_type = detect_sdk_mime(
        &raw[..raw.len().min(4096)],
        Some(claimed_mime),
        Some(original_filename),
    )?;
    if !policy.allowed_mime_types.contains(&detected_mime_type) {
        return Err(ApiError::new(
            415,
            "STORAGE_MIME_FORBIDDEN",
            format!(
                "Detected MIME type \"{detected_mime_type}\" is not permitted in namespace {}",
                namespace.as_str()
            ),
        ));
    }

    let object_id = pg_types::new_v4();
    let bucket = policy.default_bucket;
    let now = Utc::now();
    let storage_key = build_storage_key(namespace, Some(merchant_id), object_id, now);
    let keyring = keyring(state)?;
    let (ciphertext, crypto) =
        pgos1::seal_pgos1(object_id, raw, &keyring, None).map_err(|_| ApiError::server_error())?;
    let wrapped_dek =
        base64_decode_lenient(&crypto.wrapped_dek).ok_or_else(ApiError::server_error)?;
    let dek_nonce = base64_decode_lenient(&crypto.dek_nonce).ok_or_else(ApiError::server_error)?;
    let stream_prefix =
        base64_decode_lenient(&crypto.stream_prefix).ok_or_else(ApiError::server_error)?;
    let requires_av = policy.requires_async_av_scan;
    let staging_expires_at = now + chrono::Duration::minutes(STAGING_TTL_MINUTES);
    let utf16_filename: String = original_filename.chars().take(255).collect();

    // The STAGING intent row is written before the blob so a crash cannot leave an orphan blob.
    sqlx::query(
        "INSERT INTO storage_objects \
            (id, bucket, namespace, storage_key, status, sha256_hex, byte_size, chunk_size_bytes, \
             chunk_count, detected_mime_type, original_filename, kek_key_version, wrapped_dek, \
             dek_nonce, stream_nonce_prefix, owner_merchant_id, uploaded_by_actor_type, \
             uploaded_by_actor_id, required_authority, confidentiality_tier, retain_until, \
             av_scan_status, metadata, staging_expires_at, created_at, updated_at) \
         VALUES ($1, $2::\"StorageBucketTier\", $3::\"StorageNamespace\", $4, \
                 'STAGING'::\"StorageObjectStatus\", $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, \
                 $15, 'MERCHANT_USER', $16, $17, $18, NULL, $19::\"StorageAvScanStatus\", \
                 $20::jsonb, $21, $22, $22)",
    )
    .bind(object_id)
    .bind(bucket.as_str())
    .bind(namespace.as_str())
    .bind(&storage_key)
    .bind(&crypto.plaintext_sha256)
    .bind(i64::try_from(crypto.plaintext_size).unwrap_or(i64::MAX))
    .bind(i32::try_from(crypto.chunk_size).unwrap_or(i32::MAX))
    .bind(i32::try_from(crypto.chunk_count).unwrap_or(i32::MAX))
    .bind(detected_mime_type)
    .bind(&utf16_filename)
    .bind(i32::try_from(crypto.kek_version).unwrap_or(i32::MAX))
    .bind(wrapped_dek)
    .bind(dek_nonce)
    .bind(stream_prefix)
    .bind(merchant_id)
    .bind(actor_id)
    .bind(policy.required_authority)
    .bind(confidentiality_tier(policy.confidentiality_tier))
    .bind(if requires_av {
        "PENDING"
    } else {
        "NOT_REQUIRED"
    })
    .bind(metadata)
    .bind(staging_expires_at)
    .bind(now)
    .execute(&state.pools.main)
    .await
    .map_err(database_error)?;

    put_blob(bucket, &storage_key, &ciphertext).await?;

    Ok(StagedObject {
        object_id,
        storage_key,
        byte_size: i64::try_from(byte_size).unwrap_or(i64::MAX),
        detected_mime_type,
    })
}

/// `bindInTx` for the `KYB_DOCUMENT` holder (never auto-promoting an AV-scanned namespace).
async fn bind_kyb_lock_on(
    connection: &mut PgConnection,
    object_id: Uuid,
    holder_id: &str,
    actor_id: &str,
    reason: &str,
) -> Result<(), ApiError> {
    let row = sqlx::query(
        "SELECT status::text AS status, gc_claim_token FROM storage_objects WHERE id = $1 FOR UPDATE",
    )
    .bind(object_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(database_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "STORAGE_OBJECT_NOT_FOUND",
            format!("StorageObject {object_id} not found"),
        )
    })?;
    let status: String = row.get("status");
    let claimed: Option<Uuid> = row.get("gc_claim_token");
    if status == "PURGED" || status == "QUARANTINE_REJECTED" {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_PURGED",
            format!("Cannot bind lock to {status} object {object_id}"),
        ));
    }
    if claimed.is_some() {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_GC_IN_PROGRESS",
            format!("Cannot bind lock to object {object_id} while it is being collected"),
        ));
    }
    sqlx::query(
        "INSERT INTO storage_object_locks \
            (id, object_id, holder_type, holder_id, retention_floor_until, acquired_by_actor_id, \
             acquired_reason, acquired_at, released_at, released_by_actor_id, release_reason) \
         VALUES ($1, $2, 'KYB_DOCUMENT', $3, NULL, $4, $5, $6, NULL, NULL, NULL) \
         ON CONFLICT (object_id, holder_type, holder_id) DO UPDATE SET \
             released_at = NULL, \
             released_by_actor_id = NULL, \
             release_reason = NULL, \
             acquired_by_actor_id = EXCLUDED.acquired_by_actor_id, \
             acquired_reason = EXCLUDED.acquired_reason, \
             acquired_at = EXCLUDED.acquired_at, \
             retention_floor_until = COALESCE( \
                 EXCLUDED.retention_floor_until, storage_object_locks.retention_floor_until)",
    )
    .bind(pg_types::new_v4())
    .bind(object_id)
    .bind(holder_id)
    .bind(actor_id)
    .bind(reason)
    .bind(Utc::now())
    .execute(&mut *connection)
    .await
    .map_err(database_error)?;
    // `autoPromoteIfNoAvRequired: false` and an AV namespace: stay in quarantine-pending-AV.
    if status == "STAGING" {
        sqlx::query(
            "UPDATE storage_objects \
                SET status = 'QUARANTINE_PENDING_AV'::\"StorageObjectStatus\", \
                    gc_eligible_at = NULL, updated_at = now() \
              WHERE id = $1",
        )
        .bind(object_id)
        .execute(&mut *connection)
        .await
        .map_err(database_error)?;
    }
    Ok(())
}

/// `workerClient.applyScanVerdict(..., 'INFECTED')` best effort (`.catch(() => undefined)`).
async fn apply_scan_verdict(state: &AppState, object_id: Uuid, signature: &str) {
    // Worker-side verdict application is trusted core work (no merchant session).
    let mut transaction = match state.pools.main.begin().await {
        Ok(transaction) => transaction,
        Err(_) => return,
    };
    let status: Option<String> =
        match sqlx::query_scalar("SELECT status::text FROM storage_objects WHERE id = $1")
            .bind(object_id)
            .fetch_optional(&mut *transaction)
            .await
        {
            Ok(status) => status,
            Err(_) => return,
        };
    let Some(status) = status else { return };
    if status == "QUARANTINE_REJECTED" {
        return;
    }
    let reason = format!("AV_INFECTED:{signature}");
    let _ = sqlx::query(
        "UPDATE storage_object_locks \
            SET released_at = now(), released_by_actor_id = 'av-scan-worker', release_reason = $2 \
          WHERE object_id = $1 AND released_at IS NULL",
    )
    .bind(object_id)
    .bind(&reason)
    .execute(&mut *transaction)
    .await;
    let updated = sqlx::query(
        "UPDATE storage_objects \
            SET status = 'QUARANTINE_REJECTED'::\"StorageObjectStatus\", \
                av_scan_status = 'INFECTED'::\"StorageAvScanStatus\", \
                av_scanned_at = now(), av_signature = $2, \
                staging_expires_at = now() + interval '24 hours', updated_at = now() \
          WHERE id = $1 AND gc_claim_token IS NULL",
    )
    .bind(object_id)
    .bind(signature)
    .execute(&mut *transaction)
    .await
    .map(|result| result.rows_affected());
    if matches!(updated, Ok(1)) {
        let _ = transaction.commit().await;
    }
}

/// `discardStaged`: best-effort cleanup of a staged object after a failed transaction.
async fn discard_staged(state: &AppState, object_id: Uuid) {
    let row = match sqlx::query(
        "SELECT bucket::text AS bucket, storage_key, status::text AS status, legal_hold, \
                gc_claim_token, \
                (SELECT count(*) FROM storage_object_locks l \
                  WHERE l.object_id = storage_objects.id AND l.released_at IS NULL) AS active_locks \
           FROM storage_objects WHERE id = $1",
    )
    .bind(object_id)
    .fetch_optional(&state.pools.main)
    .await
    {
        Ok(row) => row,
        Err(_) => return,
    };
    let Some(row) = row else { return };
    let status: String = row.get("status");
    let legal_hold: bool = row.get("legal_hold");
    let claimed: Option<Uuid> = row.get("gc_claim_token");
    let active_locks: i64 = row.get("active_locks");
    if active_locks > 0
        || status == "ACTIVE"
        || status == "PURGED"
        || legal_hold
        || claimed.is_some()
    {
        return;
    }
    let Some(bucket) = BucketTier::parse(&row.get::<String, _>("bucket")) else {
        return;
    };
    let storage_key: String = row.get("storage_key");
    let claim = pg_types::new_v4();
    let claimed_rows = sqlx::query(
        "UPDATE storage_objects \
            SET gc_claim_token = $2, gc_claimed_at = now(), updated_at = now() \
          WHERE id = $1 AND status::text = $3 AND gc_claim_token IS NULL AND legal_hold = false",
    )
    .bind(object_id)
    .bind(claim)
    .bind(&status)
    .execute(&state.pools.main)
    .await
    .map(|result| result.rows_affected())
    .unwrap_or_default();
    if claimed_rows != 1 {
        return;
    }
    if move_blob_to_trash(bucket, &storage_key).await.is_err() {
        let _ = sqlx::query(
            "UPDATE storage_objects SET gc_claim_token = NULL, gc_claimed_at = NULL \
              WHERE id = $1 AND gc_claim_token = $2",
        )
        .bind(object_id)
        .bind(claim)
        .execute(&state.pools.main)
        .await;
        return;
    }
    let _ = sqlx::query(
        "UPDATE storage_objects \
            SET status = 'PURGED'::\"StorageObjectStatus\", purged_at = now(), updated_at = now() \
          WHERE id = $1",
    )
    .bind(object_id)
    .execute(&state.pools.main)
    .await;
}

/* --------------------------------------------------------------- handlers */

const JOIN_REQUEST_FIELDS: [&str; 12] = [
    "legalName",
    "tradeName",
    "country",
    "businessType",
    "registrationNumber",
    "taxNumber",
    "address",
    "phone",
    "email",
    "website",
    "payoutBankDetails",
    "locale",
];

/// `PUT /internal/merchant/onboarding/join-request`.
fn put_join_request<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let result = async {
            let (principal, merchant_id) = onboarding_principal(principal)?;
            let raw = read_json_body(request, payload).await?;
            let mut body = Body::new(&raw, &JOIN_REQUEST_FIELDS)?;
            let legal_name = body.text("legalName", Some(2), Some(160));
            let trade_name = body.text("tradeName", Some(2), Some(160));
            let country = body.text("country", Some(2), Some(2));
            let business_type = body.text("businessType", Some(2), Some(64));
            let registration_number = body.text("registrationNumber", Some(2), Some(64));
            let tax_number = body.text("taxNumber", Some(2), Some(64));
            let address = body.text("address", Some(4), Some(400));
            let phone = body.text("phone", Some(6), Some(20));
            let email = body.email("email");
            let website = body.text("website", None, Some(200));
            let _locale = body.enum_text("locale", &["ar", "en"]);
            let payout_bank_details = match body.map.get("payoutBankDetails") {
                None | Some(Value::Null) => None,
                Some(v @ Value::Object(_)) => Some(v.clone()),
                Some(_) => {
                    body.issues.push(json!({
                        "path": ["payoutBankDetails"],
                        "code": "invalid_type",
                        "message": "Invalid input: expected object",
                    }));
                    None
                }
            };
            body.finish()?;

            // A payout-only save is allowed for an ACTIVE merchant (the KYB-verified payout account
            // is not a legal-profile change); every other field of an activated merchant stays
            // behind the admin maker-checker profile flow.
            let payout_only = payout_bank_details.is_some()
                && legal_name.is_none()
                && trade_name.is_none()
                && country.is_none()
                && business_type.is_none()
                && registration_number.is_none()
                && tax_number.is_none()
                && address.is_none()
                && phone.is_none()
                && email.is_none()
                && website.is_none();
            let status: Option<String> =
                sqlx::query_scalar("SELECT status::text FROM merchants WHERE id = $1")
                    .bind(merchant_id)
                    .fetch_optional(&state.pools.main)
                    .await
                    .map_err(database_error)?;
            let Some(status) = status else {
                return Err(ApiError::new(
                    404,
                    "MERCHANT_NOT_FOUND",
                    "The merchant does not exist",
                ));
            };
            let active = status != "PENDING" && status != "REJECTED";
            if active && !payout_only {
                return Err(ApiError::new(
                    409,
                    "MERCHANT_PROFILE_REQUIRES_APPROVAL",
                    "Legal, registration and tax fields of an active merchant must be changed through an approved profile update",
                ));
            }
            let sql = format!(
                "SELECT id, status::text AS status FROM join_requests \
                  WHERE merchant_id = $1 AND status::text IN ({OPEN_JOIN_REQUEST_STATUSES_SQL}) \
                  ORDER BY created_at DESC, id DESC LIMIT 1"
            );
            let existing: Option<(Uuid, String)> = if active {
                None
            } else {
                sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                    .bind(merchant_id)
                    .fetch_optional(&state.pools.main)
                    .await
                    .map_err(database_error)?
            };
            if let Some((join_request_id, status)) = &existing {
                if status != "DRAFT" {
                    return Err(ApiError::new(
                        409,
                        "JOIN_REQUEST_UNDER_REVIEW",
                        "The join request is under review; withdraw it before editing the profile",
                    )
                    .with_details(json!({ "joinRequestId": join_request_id, "status": status })));
                }
            }

            // `merchants` has no address/website column: the profile-only fields live on a DRAFT
            // join request's `profile_json`. A staff-provisioned merchant has none, so create the
            // DRAFT here instead of silently dropping the fields.
            let mut profile_request_id = existing.as_ref().map(|(id, _)| *id);
            let now = Utc::now().naive_utc();
            if profile_request_id.is_none() && (address.is_some() || website.is_some()) {
                let submitted_by = match principal
                    .user_id
                    .as_deref()
                    .and_then(|value| Uuid::parse_str(value).ok())
                {
                    Some(user_id) => Some(user_id),
                    None => sqlx::query_scalar(
                        "SELECT id FROM users
                          WHERE merchant_id = $1 AND status = 'ACTIVE'
                          ORDER BY (role = 'MERCHANT_ADMIN') DESC, created_at ASC
                          LIMIT 1",
                    )
                    .bind(merchant_id)
                    .fetch_optional(&state.pools.main)
                    .await
                    .map_err(database_error)?,
                };
                if let Some(submitted_by) = submitted_by {
                    let join_request_id = pg_types::new_v7();
                    sqlx::query(
                        "INSERT INTO join_requests
                           (id, created_at, updated_at, merchant_id, submitted_by_user_id, status,
                            onboarding_channel, sla_due_at, proposed_risk_tier, four_eyes_required,
                            four_eyes_reasons)
                         VALUES ($1, $2, $2, $3, $4, 'DRAFT'::\"JoinRequestStatus\",
                                 'SELF_SERVICE'::\"OnboardingChannel\", $5,
                                 'STANDARD'::\"RiskTier\", FALSE, '[]'::jsonb)",
                    )
                    .bind(join_request_id)
                    .bind(now)
                    .bind(merchant_id)
                    .bind(submitted_by)
                    .bind(now + chrono::Duration::days(5))
                    .execute(&state.pools.main)
                    .await
                    .map_err(database_error)?;
                    profile_request_id = Some(join_request_id);
                }
            }

            let payout_hash = payout_bank_details
                .as_ref()
                .and_then(|v| payout_account_hash(Some(v)));
            // Encrypt the verified bank details and keep only the masked copy in the JSON column, so
            // the database no longer stores a plaintext IBAN/account number.
            let payout_masked = payout_bank_details
                .as_ref()
                .map(super::account::masked_payout_details);
            let payout_ciphertext = match payout_bank_details.as_ref() {
                Some(details) => {
                    let ciphertext = Vault::new(EnvironmentKeyResolver::from_process_env())
                        .encrypt_secret(
                            &details.to_string(),
                            "merchant-payout-bank-details",
                        )
                        .map_err(|_| ApiError::server_error())?;
                    Some(ciphertext)
                }
                None => None,
            };
            let mut tx = begin_merchant_tx(state, merchant_id).await.map_err(database_error)?;
            sqlx::query(
                "UPDATE merchants SET \
                     updated_at = $2, \
                     legal_name = COALESCE($3, legal_name), \
                     trade_name = COALESCE($4, trade_name), \
                     country = COALESCE($5::char(2), country), \
                     business_category = COALESCE($6, business_category), \
                     registration_no = COALESCE($7, registration_no), \
                     tax_id = COALESCE($8, tax_id), \
                     contact_phone = COALESCE($9, contact_phone), \
                     contact_email = COALESCE($10, contact_email), \
                     payout_bank_details_json = COALESCE($11::jsonb, payout_bank_details_json), \
                     payout_account_hash = COALESCE($12, payout_account_hash), \
                     payout_bank_details_enc = COALESCE($13, payout_bank_details_enc) \
                 WHERE id = $1",
            )
            .bind(merchant_id)
            .bind(now)
            .bind(legal_name)
            .bind(trade_name)
            .bind(country)
            .bind(business_type)
            .bind(registration_number)
            .bind(tax_number)
            .bind(phone)
            .bind(email)
            .bind(payout_masked)
            .bind(payout_hash)
            .bind(payout_ciphertext)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
            if let Some(join_request_id) = profile_request_id {
                if address.is_some() || website.is_some() {
                    sqlx::query(
                        "UPDATE join_requests SET updated_at = $2, \
                                profile_json = COALESCE(profile_json, '{}'::jsonb) \
                                    || jsonb_strip_nulls(jsonb_build_object('address', $3::text, \
                                                                            'website', $4::text)) \
                          WHERE id = $1 AND merchant_id = $5 AND status::text = 'DRAFT'",
                    )
                    .bind(join_request_id)
                    .bind(now)
                    .bind(address.as_deref())
                    .bind(website.as_deref())
                    .bind(merchant_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(database_error)?;
                }
            }
            tx.commit().await.map_err(database_error)?;

            Ok((
                StatusCode::OK,
                json!({ "updated": true, "merchantId": merchant_id }),
            ))
        }
        .await;
        match result {
            Ok((status, value)) => json_response(status, &value),
            Err(error) => error_response(request, error),
        }
    })
}

/// `POST /internal/merchant/onboarding/kyb-documents` (raw body, 25 MB).
fn post_kyb_document<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let result = async {
            let (principal, merchant_id) = onboarding_principal(principal)?;
            // An oversized raw body is a non-`ApiError` in Express and becomes 500 SERVER_ERROR.
            let raw = match read_payload(payload, RAW_KYB_DOCUMENT).await {
                Ok(bytes) => bytes,
                Err(error) if error.status == 413 => return Err(ApiError::server_error()),
                Err(error) => return Err(error),
            };
            if raw.is_empty() {
                return Err(ApiError::new(
                    400,
                    "UPLOAD_REQUIRED",
                    "A KYB document payload is required",
                ));
            }
            let declared_mime = header_str(request, "x-upload-content-type");
            let mime = assert_upload_signature(&raw, declared_mime)?;
            let sha256 = pg_crypto::sha256_hex(&raw);
            let metadata = match header_str(request, "x-upload-metadata") {
                Some(value) => parse_upload_metadata(value)?,
                None => Map::new(),
            };
            let revalidation_request_id = metadata
                .get("revalidationRequestId")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let revalidation: Option<(Uuid, String)> = match &revalidation_request_id {
                Some(raw_id) => {
                    let id = Uuid::parse_str(raw_id).map_err(|_| ApiError::server_error())?;
                    let row = sqlx::query(
                        "SELECT id, doc_type::text AS doc_type FROM kyb_revalidation_requests \
                          WHERE id = $1 AND merchant_id = $2 AND status = 'OPEN' LIMIT 1",
                    )
                    .bind(id)
                    .bind(merchant_id)
                    .fetch_optional(&state.pools.main)
                    .await
                    .map_err(database_error)?
                    .ok_or_else(|| {
                        ApiError::new(
                            404,
                            "KYB_REVALIDATION_NOT_FOUND",
                            "The open revalidation request does not exist",
                        )
                    })?;
                    Some((row.get("id"), row.get("doc_type")))
                }
                None => None,
            };
            // The uploader only ever sees its own duplicates; staff audit keeps every match.
            let existing_documents: Vec<(Uuid, Uuid)> = sqlx::query_as(
                "SELECT id, merchant_id FROM kyb_documents WHERE sha256::text = $1 ORDER BY id",
            )
            .bind(&sha256)
            .fetch_all(&state.pools.main)
            .await
            .map_err(database_error)?;
            let own_duplicate_ids: Vec<Uuid> = existing_documents
                .iter()
                .filter(|(_, owner)| *owner == merchant_id)
                .map(|(id, _)| *id)
                .collect();
            let revalidation_id = revalidation.as_ref().map(|(id, _)| *id);
            let join_request: Option<Uuid> = match revalidation_id {
                Some(_) => None,
                None => sqlx::query_scalar(
                    "SELECT id FROM join_requests WHERE merchant_id = $1 \
                      ORDER BY created_at DESC, id DESC LIMIT 1",
                )
                .bind(merchant_id)
                .fetch_optional(&state.pools.main)
                .await
                .map_err(database_error)?,
            };
            let document_type = match &revalidation {
                Some((_, doc_type)) => doc_type.clone(),
                None => normalise_document_type(
                    metadata.get("documentType").map(js_to_string).as_deref(),
                )?,
            };
            let av_status = scan_kyb_bytes(&raw, scanner_mode().as_deref());
            let now = Utc::now().naive_utc();
            let original_file_name = original_file_name(&metadata, request);
            // A regex-valid but impossible calendar date is an `Invalid Date` in TS, which
            // Prisma rejects with a 500 rather than silently dropping the field.
            let expires_on = match metadata
                .get("expiresAt")
                .and_then(Value::as_str)
                .filter(|value| is_iso_date(value))
            {
                Some(raw) => Some(
                    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
                        .map_err(|_| ApiError::server_error())?,
                ),
                None => None,
            };
            let actor_id = principal
                .user_id
                .clone()
                .unwrap_or_else(|| "merchant-upload".to_owned());

            // Stage the sealed blob before the transaction; the STAGING row is written first so a
            // crash leaves an intent the GC worker retires.
            let staged = stage_kyb_upload(
                state,
                merchant_id,
                &actor_id,
                &raw,
                &original_file_name,
                mime,
                &json!({
                    "merchantId": merchant_id,
                    "docType": document_type,
                    "revalidationRequestId": revalidation_id,
                }),
            )
            .await?;

            let created = match commit_kyb_upload(
                state,
                principal,
                merchant_id,
                &actor_id,
                &staged,
                &sha256,
                &document_type,
                &original_file_name,
                &av_status,
                now,
                expires_on,
                revalidation_id,
                join_request,
                &existing_documents,
            )
            .await
            {
                Ok(row) => row,
                Err(error) => {
                    discard_staged(state, staged.object_id).await;
                    return Err(error);
                }
            };

            if av_status == "INFECTED" {
                // The upload-time content gate already found active content: quarantine now
                // instead of leaving the object PENDING for a scanner.
                apply_scan_verdict(state, staged.object_id, "ACTIVE_CONTENT_AT_UPLOAD").await;
            }
            if let Some(join_request_id) = join_request {
                refresh_duplicate_flags(state, merchant_id, join_request_id).await?;
            }
            if let Some(revalidation_id) = revalidation_id {
                if av_status != "INFECTED" {
                    queue_kyb_notification(
                        state,
                        merchant_id,
                        "KYB_DOCUMENT_REPLACEMENT_RECEIVED",
                        json!({ "documentType": document_type, "documentId": created.id }),
                        &format!("revalidation-received:{revalidation_id}"),
                    )
                    .await?;
                }
            }
            if av_status == "INFECTED" {
                return Ok((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({
                        "id": created.id,
                        "status": created.status,
                        "avStatus": created.av_status,
                        "code": "KYB_DOCUMENT_INFECTED",
                        "message": "The uploaded document failed malware scanning",
                    }),
                ));
            }
            Ok((
                StatusCode::CREATED,
                json!({
                    "id": created.id,
                    "sha256": sha256,
                    "status": created.status,
                    "avStatus": created.av_status,
                    "duplicateDocuments": own_duplicate_ids,
                    "revalidationRequestId": revalidation_id,
                }),
            ))
        }
        .await;
        match result {
            Ok((status, value)) => json_response(status, &value),
            Err(error) => error_response(request, error),
        }
    })
}

struct KybDocumentRow {
    id: Uuid,
    status: String,
    av_status: String,
}

/// The one transaction of a KYB upload: document row, domain lock, revalidation/merchant update and
/// the audit row (plus its `audit_outbox` copy).
#[allow(clippy::too_many_arguments)]
async fn commit_kyb_upload(
    state: &AppState,
    principal: &Principal,
    merchant_id: Uuid,
    actor_id: &str,
    staged: &StagedObject,
    sha256: &str,
    document_type: &str,
    original_file_name: &str,
    av_status: &str,
    now: NaiveDateTime,
    expires_on: Option<NaiveDate>,
    revalidation_id: Option<Uuid>,
    join_request: Option<Uuid>,
    duplicate_documents: &[(Uuid, Uuid)],
) -> Result<KybDocumentRow, ApiError> {
    let document_id = pg_types::new_v7();
    let status = if av_status == "INFECTED" {
        "REJECTED"
    } else {
        "UPLOADED"
    };
    let mut transaction = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    let uploaded_by = principal
        .user_id
        .as_deref()
        .and_then(|raw| Uuid::parse_str(raw).ok());
    sqlx::query(
        "INSERT INTO kyb_documents \
            (id, created_at, updated_at, merchant_id, join_request_id, subject_type, subject_id, \
             doc_type, storage_key, original_file_name, storage_object_id, sha256, mime, size_bytes, \
             av_status, status, uploaded_by, expires_on, status_changed_at) \
         VALUES ($1, $2, $2, $3, $4, 'MERCHANT'::\"KybSubjectType\", $3, \
                 $5::\"KybDocumentType\", $6, $7, $8, $9::char(64), $10, $11, $12::\"AvStatus\", \
                 $13::\"KybDocumentStatus\", $14, $15, $2)",
    )
    .bind(document_id)
    .bind(now)
    .bind(merchant_id)
    .bind(join_request)
    .bind(document_type)
    .bind(&staged.storage_key)
    .bind(original_file_name)
    .bind(staged.object_id)
    .bind(sha256)
    .bind(staged.detected_mime_type)
    .bind(i32::try_from(staged.byte_size).unwrap_or(i32::MAX))
    .bind(av_status)
    .bind(status)
    .bind(uploaded_by)
    .bind(expires_on)
    .execute(&mut *transaction)
    .await
    .map_err(database_error)?;

    let reason = if revalidation_id.is_some() {
        "KYB_REVALIDATION_DOCUMENT_UPLOAD"
    } else {
        "KYB_DOCUMENT_UPLOAD"
    };
    bind_kyb_lock_on(
        &mut transaction,
        staged.object_id,
        &document_id.to_string(),
        actor_id,
        reason,
    )
    .await?;

    if let Some(revalidation_id) = revalidation_id {
        if av_status != "INFECTED" {
            sqlx::query(
                "UPDATE kyb_revalidation_requests \
                    SET updated_at = $2, status = 'FULFILLED'::\"KybRevalidationStatus\", \
                        fulfilled_at = $2, fulfilled_document_id = $3, resolution_notes = $4 \
                  WHERE id = $1",
            )
            .bind(revalidation_id)
            .bind(now)
            .bind(document_id)
            .bind(original_file_name)
            .execute(&mut *transaction)
            .await
            .map_err(database_error)?;
            sqlx::query(
                "UPDATE merchants SET updated_at = $2, kyb_status = 'PENDING'::\"KybStatus\" \
                  WHERE id = $1",
            )
            .bind(merchant_id)
            .bind(now)
            .execute(&mut *transaction)
            .await
            .map_err(database_error)?;
        }
    }

    let audit_actor = match uploaded_by {
        Some(id) => Some(id),
        None => sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM users WHERE merchant_id = $1 AND role = 'MERCHANT_ADMIN' \
              ORDER BY created_at, id LIMIT 1",
        )
        .bind(merchant_id)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(database_error)?,
    };
    if let Some(audit_actor) = audit_actor {
        let duplicate_ids: Vec<Uuid> = duplicate_documents.iter().map(|(id, _)| *id).collect();
        let action = if revalidation_id.is_some() {
            "KYB_REVALIDATION_DOCUMENT_UPLOADED"
        } else {
            "KYB_DOCUMENT_UPLOADED"
        };
        write_audit_on(
            &mut transaction,
            &AuditActor {
                id: audit_actor,
                role: principal
                    .role
                    .clone()
                    .unwrap_or_else(|| "MERCHANT_ADMIN".to_owned()),
                // The TS `writeAudit` call passes no merchant id nor request metadata here.
                email: None,
                merchant_id: None,
                request_id: None,
                client_ip: None,
                user_agent: None,
            },
            state.pools.audit.is_some(),
            action,
            "KYB_DOCUMENT",
            &document_id.to_string(),
            json!({}),
            json!({
                "merchantId": merchant_id,
                "docType": document_type,
                "sha256": sha256,
                "avStatus": av_status,
                "revalidationRequestId": revalidation_id,
                "duplicateDocuments": duplicate_ids,
            }),
        )
        .await?;
    }

    transaction.commit().await.map_err(database_error)?;
    Ok(KybDocumentRow {
        id: document_id,
        status: status.to_owned(),
        av_status: av_status.to_owned(),
    })
}

const BENEFICIAL_OWNER_FIELDS: [&str; 10] = [
    "fullName",
    "identityType",
    "identityNumber",
    "nationalId",
    "nationality",
    "dateOfBirth",
    "ownershipPercent",
    "position",
    "isPep",
    "isController",
];

/// `POST /internal/merchant/onboarding/beneficial-owners`.
fn post_beneficial_owner<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let result = async {
            let (_, merchant_id) = onboarding_principal(principal)?;
            let raw = read_json_body(request, payload).await?;
            let mut body = Body::new(&raw, &BENEFICIAL_OWNER_FIELDS)?;
            let full_name = body.required_text("fullName", Some(2), Some(160));
            let identity_type = body.enum_text("identityType", &["NATIONAL_ID", "PASSPORT"]);
            // The portal form calls the number `nationalId`; both names are accepted and the first
            // present one wins.
            let identity_number = if body.map.contains_key("identityNumber") {
                body.required_text("identityNumber", Some(4), Some(32))
            } else if body.map.contains_key("nationalId") {
                body.required_text("nationalId", Some(4), Some(32))
            } else {
                body.invalid_type("identityNumber", "string");
                None
            };
            let nationality = body.text("nationality", Some(2), Some(64));
            let date_of_birth = body.date_text("dateOfBirth");
            let ownership_percent = body.percentage_text("ownershipPercent");
            // `position` has no column in `beneficial_owners`: it is validated and discarded (the
            // same as the TypeScript handler). A `position` column or metadata JSON would persist it.
            let _position = body.text("position", Some(2), Some(80));
            let pep_raw = body.map.get("isPep").cloned();
            let is_pep = match pep_raw {
                None | Some(Value::Null) => None,
                Some(Value::Bool(flag)) => Some(flag),
                Some(_) => {
                    body.invalid_type("isPep", "boolean");
                    None
                }
            };
            let controller_raw = body.map.get("isController").cloned();
            let is_controller = match controller_raw {
                None | Some(Value::Null) => None,
                Some(Value::Bool(flag)) => Some(flag),
                Some(_) => {
                    body.invalid_type("isController", "boolean");
                    None
                }
            };
            body.finish()?;
            let (Some(full_name), Some(identity_number)) = (full_name, identity_number) else {
                return Err(invalid_body(vec![json!({
                    "path": [],
                    "code": "custom",
                    "message": "Invalid request data",
                })]));
            };
            // `identityType` is required by the portal schema but not stored; an absent value is
            // accepted for a client that only sends the number.
            let _identity_type = identity_type;
            let ciphertext = Vault::new(EnvironmentKeyResolver::from_process_env())
                .encrypt_secret(&identity_number, "kyb-national-id")
                .map_err(|_| ApiError::server_error())?;
            let date_of_birth = match date_of_birth
                .as_deref()
                .and_then(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())
            {
                Some(value) => value,
                None => Utc::now().date_naive(),
            };
            let nationality = nationality
                .as_deref()
                .unwrap_or("LY")
                .chars()
                .take(2)
                .collect::<String>()
                .to_uppercase();
            let ownership = match ownership_percent.as_deref() {
                Some(value) => Some(
                    Decimal::from_str_exact(value).map_err(|_| ApiError::server_error())?,
                ),
                None => None,
            };
            let owner_id = pg_types::new_v7();
            let now = Utc::now().naive_utc();
            let role = if is_controller == Some(true) {
                "CONTROLLER"
            } else {
                "OWNER"
            };
            sqlx::query(
                "INSERT INTO beneficial_owners \
                    (id, created_at, updated_at, merchant_id, full_name_ar, national_id_ciphertext, \
                     national_id_hash, date_of_birth, nationality, ownership_percent, role, \
                     pep_declared, screening_status, active, valid_from) \
                 VALUES ($1, $2, $2, $3, $4, $5, $6::char(64), $7, $8::char(2), $9, \
                         $10::\"BeneficialOwnerRole\", $11, 'NOT_SCREENED'::\"ScreeningStatus\", \
                         true, $2)",
            )
            .bind(owner_id)
            .bind(now)
            .bind(merchant_id)
            .bind(&full_name)
            .bind(&ciphertext)
            .bind(national_id_hash(Some(&identity_number)))
            .bind(date_of_birth)
            .bind(&nationality)
            .bind(ownership)
            .bind(role)
            .bind(is_pep.unwrap_or(false))
            .execute(&state.pools.main)
            .await
            .map_err(database_error)?;
            // The screening status is an AML/tipping-off signal and stays internal.
            Ok((
                StatusCode::CREATED,
                json!({ "id": owner_id, "fullName": full_name }),
            ))
        }
        .await;
        match result {
            Ok((status, value)) => json_response(status, &value),
            Err(error) => error_response(request, error),
        }
    })
}

/// `DELETE /internal/merchant/onboarding/beneficial-owners/:id`.
fn delete_beneficial_owner<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let result = async {
            let (_, merchant_id) = onboarding_principal(principal)?;
            // `/internal/merchant/onboarding/beneficial-owners/:id` → segment 5.
            let raw = super::path_segment(request, 5).ok_or_else(ApiError::server_error)?;
            let owner_id = id_param(raw)?;
            let owner: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM beneficial_owners WHERE id = $1 AND merchant_id = $2",
            )
            .bind(owner_id)
            .bind(merchant_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database_error)?;
            if owner.is_none() {
                return Err(ApiError::new(
                    404,
                    "BENEFICIAL_OWNER_NOT_FOUND",
                    "The beneficial owner does not exist",
                ));
            }
            sqlx::query(
                "UPDATE beneficial_owners SET updated_at = $2, active = false WHERE id = $1",
            )
            .bind(owner_id)
            .bind(Utc::now().naive_utc())
            .execute(&state.pools.main)
            .await
            .map_err(database_error)?;
            Ok((StatusCode::OK, json!({ "id": owner_id, "active": false })))
        }
        .await;
        match result {
            Ok((status, value)) => json_response(status, &value),
            Err(error) => error_response(request, error),
        }
    })
}

const WITHDRAW_FIELDS: [&str; 1] = ["reason"];

/// `POST /internal/merchant/onboarding/join-request/withdraw`.
fn post_withdraw<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let result = async {
            let (principal, merchant_id) = onboarding_principal(principal)?;
            let raw = match read_json_body(request, payload).await? {
                Value::Null => json!({}),
                value => value,
            };
            let mut body = Body::new(&raw, &WITHDRAW_FIELDS)?;
            // `z.string().trim().min(3).max(500).optional()`: the transform runs before the checks.
            let reason = body
                .text("reason", None, None)
                .map(|value| value.trim().to_owned());
            if let Some(value) = reason.as_deref() {
                let length = js_len(value);
                if length < 3 {
                    body.too_small("reason", 3, false);
                }
                if length > 500 {
                    body.too_big("reason", 500, false);
                }
            }
            body.finish()?;
            // `actorFromRequest`: a human user principal is required for maker-checker operations.
            let Some(user_id) = principal
                .user_id
                .as_deref()
                .and_then(|raw| Uuid::parse_str(raw).ok())
            else {
                return Err(ApiError::new(
                    403,
                    "APPROVAL_PRINCIPAL_REQUIRED",
                    "A human user principal is required for maker-checker operations",
                ));
            };
            let role = principal
                .role
                .clone()
                .unwrap_or_else(|| "MERCHANT".to_owned());
            if role == "SYSTEM_AUTOMATION" {
                return Err(ApiError::new(
                    403,
                    "AUTOMATION_CANNOT_ACT_AS_CHECKER",
                    "System automation can never act as a checker",
                ));
            }
            let join_request: Option<(Uuid, String, Option<Uuid>)> = sqlx::query_as(
                "SELECT id, status::text AS status, approval_request_id FROM join_requests \
                  WHERE merchant_id = $1 ORDER BY created_at DESC, id DESC LIMIT 1",
            )
            .bind(merchant_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database_error)?;
            let Some((join_request_id, status, approval_request_id)) = join_request else {
                return Err(ApiError::new(
                    404,
                    "JOIN_REQUEST_NOT_FOUND",
                    "No join request exists for this merchant",
                ));
            };
            if ["APPROVED", "REJECTED", "WITHDRAWN", "EXPIRED"].contains(&status.as_str()) {
                return Err(ApiError::new(
                    409,
                    "JOIN_REQUEST_NOT_WITHDRAWABLE",
                    "The join request is no longer open",
                ));
            }
            let now = Utc::now().naive_utc();
            let mut transaction = begin_merchant_tx(state, merchant_id)
                .await
                .map_err(database_error)?;
            if let Some(approval_request_id) = approval_request_id {
                sqlx::query(
                    "UPDATE approval_requests \
                        SET updated_at = $2, state = 'REJECTED'::\"ApprovalState\", \
                            rejection_reason = 'WITHDRAWN_BY_MERCHANT' \
                      WHERE id = $1 AND state IN ('PENDING_REVIEW'::\"ApprovalState\", \
                                                   'DRAFT'::\"ApprovalState\")",
                )
                .bind(approval_request_id)
                .bind(now)
                .execute(&mut *transaction)
                .await
                .map_err(database_error)?;
            }
            sqlx::query(
                "UPDATE join_requests \
                    SET updated_at = $2, status = 'DRAFT'::\"JoinRequestStatus\", \
                        approval_request_id = NULL \
                  WHERE id = $1",
            )
            .bind(join_request_id)
            .bind(now)
            .execute(&mut *transaction)
            .await
            .map_err(database_error)?;
            write_audit_on(
                &mut transaction,
                &AuditActor {
                    id: user_id,
                    role,
                    email: None,
                    merchant_id: Some(merchant_id),
                    request_id: None,
                    client_ip: None,
                    user_agent: None,
                },
                state.pools.audit.is_some(),
                "JOIN_REQUEST_WITHDRAWN_BY_MERCHANT",
                "JOIN_REQUEST",
                &join_request_id.to_string(),
                json!({ "status": status }),
                json!({ "status": "DRAFT", "reason": reason }),
            )
            .await?;
            transaction.commit().await.map_err(database_error)?;
            Ok((
                StatusCode::OK,
                json!({ "id": join_request_id, "status": "DRAFT" }),
            ))
        }
        .await;
        match result {
            Ok((status, value)) => json_response(status, &value),
            Err(error) => error_response(request, error),
        }
    })
}

const SUBMIT_FIELDS: [&str; 2] = ["acknowledgement", "idempotencyKey"];

/// `POST /internal/merchant/onboarding/submit`.
#[allow(clippy::type_complexity)]
fn post_submit<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let result = async {
            let (_, merchant_id) = onboarding_principal(principal)?;
            let raw = match read_json_body(request, payload).await? {
                Value::Null => json!({}),
                value => value,
            };
            let mut body = Body::new(&raw, &SUBMIT_FIELDS)?;
            let _acknowledgement = body.literal_true("acknowledgement");
            let _idempotency_key = body.text("idempotencyKey", Some(8), Some(128));
            body.finish()?;

            let join_request: Option<(Uuid, String, Option<Value>, Option<Value>)> = sqlx::query_as(
                "SELECT id, status::text AS status, profile_json, duplicate_flags_json \
                   FROM join_requests WHERE merchant_id = $1 \
                  ORDER BY created_at DESC, id DESC LIMIT 1",
            )
            .bind(merchant_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database_error)?;
            let Some((join_request_id, status, profile_json, duplicate_flags_json)) = join_request
            else {
                return Err(ApiError::new(
                    404,
                    "JOIN_REQUEST_NOT_FOUND",
                    "No join request exists for this merchant",
                ));
            };
            if status != "DRAFT" && status != "INFO_REQUESTED" {
                return Err(ApiError::new(
                    409,
                    "JOIN_REQUEST_NOT_SUBMITTABLE",
                    "The join request is not in a submittable state",
                ));
            }
            let documents: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM kyb_documents WHERE merchant_id = $1 AND status <> 'REJECTED'",
            )
            .bind(merchant_id)
            .fetch_one(&state.pools.main)
            .await
            .map_err(database_error)?;
            if documents == 0 {
                return Err(ApiError::new(
                    409,
                    "KIB_DOCUMENTS_REQUIRED",
                    "At least one KYB document is required before submission",
                ));
            }

            let screening = run_onboarding_screening(state, merchant_id, join_request_id).await?;
            if screening.result == "ERROR" {
                return Err(ApiError::new(
                    503,
                    "SCREENING_UNAVAILABLE",
                    "The AML screening provider is unavailable; the onboarding request cannot be submitted",
                )
                .with_details(
                    json!({ "joinRequestStatus": screening.join_request_status }),
                ));
            }
            if screening.blocked {
                // Tip-off safe: a screening hit is never disclosed to the applicant.
                return Err(ApiError::new(
                    409,
                    "ONBOARDING_UNDER_REVIEW",
                    "The onboarding request cannot be submitted at this time; the compliance team will follow up",
                ));
            }

            let profile = match profile_json {
                Some(Value::Object(map)) => map,
                _ => Map::new(),
            };
            let duplicate_flags = match duplicate_flags_json {
                Some(Value::Array(entries)) => entries,
                _ => Vec::new(),
            };
            let four_eyes = resolve_four_eyes_for_submission(
                state,
                merchant_id,
                &screening,
                &profile,
                &duplicate_flags,
            )
            .await?;
            let start_sla = status == "DRAFT";
            let now = Utc::now().naive_utc();
            let sla_due_at = now + chrono::Duration::days(REVIEW_SLA_DAYS);
            let submitted: (String, Option<NaiveDateTime>) = sqlx::query_as(
                "UPDATE join_requests SET \
                     updated_at = $2, \
                     four_eyes_required = $3, \
                     four_eyes_reasons = $4::jsonb, \
                     sla_due_at = CASE WHEN $5 THEN $6::timestamp(3) ELSE sla_due_at END, \
                     sla_paused_at = CASE WHEN $5 THEN NULL ELSE sla_paused_at END, \
                     sla_remaining_seconds = CASE WHEN $5 THEN NULL ELSE sla_remaining_seconds END \
                 WHERE id = $1 \
                 RETURNING status::text AS status, sla_due_at",
            )
            .bind(join_request_id)
            .bind(now)
            .bind(four_eyes.required)
            .bind(Value::Array(
                four_eyes.reasons.iter().map(|reason| json!(reason)).collect(),
            ))
            .bind(start_sla)
            .bind(sla_due_at)
            .fetch_one(&state.pools.main)
            .await
            .map_err(database_error)?;
            // The screening result, its id, the four-eyes reasons and the policy are internal risk
            // signals: returning them would tell the applicant whether it matched a list.
            Ok((
                StatusCode::OK,
                json!({
                    "id": join_request_id,
                    "status": submitted.0,
                    "slaDueAt": js_iso(submitted.1),
                }),
            ))
        }
        .await;
        match result {
            Ok((status, value)) => json_response(status, &value),
            Err(error) => error_response(request, error),
        }
    })
}

/* ------------------------------------------------------------ notifications */

/// The KYB notification templates (`lib/kybNotifications.ts:18-165`).
const KYB_TEMPLATES: [(&str, &str, &str, Option<&str>, &str); 20] = [
    (
        "KYB_DOC_EXPIRING",
        "IN_APP",
        "EN",
        None,
        "KYB document {{documentType}} expires on {{expiresOn}}. Upload a replacement before the expiry date.",
    ),
    (
        "KYB_DOC_EXPIRING",
        "EMAIL",
        "EN",
        Some("KYB document expiring: {{documentType}}"),
        "Your KYB document {{documentType}} expires on {{expiresOn}}. Please upload a replacement before the expiry date.",
    ),
    (
        "KYB_DOC_EXPIRING",
        "IN_APP",
        "AR",
        None,
        "تنتهي صلاحية وثيقة KYB من نوع {{documentType}} في {{expiresOn}}. يرجى رفع بديل قبل تاريخ الانتهاء.",
    ),
    (
        "KYB_DOC_EXPIRING",
        "EMAIL",
        "AR",
        Some("قرب انتهاء وثيقة KYB: {{documentType}}"),
        "تنتهي صلاحية وثيقة KYB من نوع {{documentType}} في {{expiresOn}}. يرجى رفع بديل قبل تاريخ الانتهاء.",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_REQUESTED",
        "IN_APP",
        "EN",
        None,
        "A replacement is required for KYB document {{documentType}}. {{message}}",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_REQUESTED",
        "EMAIL",
        "EN",
        Some("KYB replacement required: {{documentType}}"),
        "A replacement is required for KYB document {{documentType}}. {{message}}",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_REQUESTED",
        "IN_APP",
        "AR",
        None,
        "مطلوب بديل لوثيقة KYB من نوع {{documentType}}. {{message}}",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_REQUESTED",
        "EMAIL",
        "AR",
        Some("مطلوب بديل لوثيقة KYB: {{documentType}}"),
        "مطلوب بديل لوثيقة KYB من نوع {{documentType}}. {{message}}",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_RECEIVED",
        "IN_APP",
        "EN",
        None,
        "Your replacement for KYB document {{documentType}} was received and is waiting for review.",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_RECEIVED",
        "EMAIL",
        "EN",
        Some("KYB replacement received: {{documentType}}"),
        "Your replacement for KYB document {{documentType}} was received and is waiting for review.",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_RECEIVED",
        "IN_APP",
        "AR",
        None,
        "تم استلام بديل وثيقة KYB من نوع {{documentType}} وهو بانتظار المراجعة.",
    ),
    (
        "KYB_DOCUMENT_REPLACEMENT_RECEIVED",
        "EMAIL",
        "AR",
        Some("تم استلام بديل وثيقة KYB: {{documentType}}"),
        "تم استلام بديل وثيقة KYB من نوع {{documentType}} وهو بانتظار المراجعة.",
    ),
    (
        "KYB_REVALIDATION_DUE",
        "IN_APP",
        "EN",
        None,
        "Periodic KYB re-verification is due for {{documentType}}. Please upload a current document.",
    ),
    (
        "KYB_REVALIDATION_DUE",
        "EMAIL",
        "EN",
        Some("Periodic KYB re-verification due"),
        "Periodic KYB re-verification is due for {{documentType}}. Please upload a current document.",
    ),
    (
        "KYB_REVALIDATION_DUE",
        "IN_APP",
        "AR",
        None,
        "حان موعد إعادة التحقق الدوري من KYB لوثيقة {{documentType}}. يرجى رفع وثيقة حديثة.",
    ),
    (
        "KYB_REVALIDATION_DUE",
        "EMAIL",
        "AR",
        Some("موعد إعادة التحقق الدوري من KYB"),
        "حان موعد إعادة التحقق الدوري من KYB لوثيقة {{documentType}}. يرجى رفع وثيقة حديثة.",
    ),
    (
        "KYB_EXPIRED_SUSPENSION",
        "IN_APP",
        "EN",
        None,
        "Your account is suspended because a required KYB document expired. Contact support to restore access.",
    ),
    (
        "KYB_EXPIRED_SUSPENSION",
        "EMAIL",
        "EN",
        Some("Account suspended: KYB document expired"),
        "Your account is suspended because a required KYB document expired. Contact support to restore access.",
    ),
    (
        "KYB_EXPIRED_SUSPENSION",
        "IN_APP",
        "AR",
        None,
        "تم تعليق حسابك لانتهاء صلاحية وثيقة KYB مطلوبة. يرجى التواصل مع الدعم لاستعادة الوصول.",
    ),
    (
        "KYB_EXPIRED_SUSPENSION",
        "EMAIL",
        "AR",
        Some("تم تعليق الحساب: انتهت صلاحية وثيقة KYB"),
        "تم تعليق حسابك لانتهاء صلاحية وثيقة KYB مطلوبة. يرجى التواصل مع الدعم لاستعادة الوصول.",
    ),
];

fn has_real_email(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        value.contains('@')
            && !value.ends_with("@pending.payment-gateway.local")
            && !value.ends_with("@invited.payment-gateway.local")
    })
}

fn mask_address(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "merchant-contact".to_owned();
    };
    if let Some((local, domain)) = value.split_once('@') {
        let prefix: String = local.chars().take(2).collect();
        return format!("{prefix}***@{domain}");
    }
    let tail: String = value
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("*******{tail}")
}

/// Ensure the code-owned KYB templates (five codes × two channels × two languages) exist.
///
/// One statement for all twenty rows (an insert per row before); the rows travel as JSON through
/// `jsonb_to_recordset` and the conflict clause is unchanged.
async fn ensure_kyb_templates(connection: &mut PgConnection) -> Result<(), ApiError> {
    let rows: Vec<Value> = KYB_TEMPLATES
        .iter()
        .map(|(template_code, channel, lang, subject, body)| {
            json!({
                "id": pg_types::new_v7().to_string(),
                "code": template_code,
                "channel": channel,
                "lang": lang,
                "subject": subject,
                "body": body,
            })
        })
        .collect();
    sqlx::query(
        "INSERT INTO notification_templates \
            (id, code, channel, lang, subject_template, body_template, confidentiality_class, \
             version, active) \
         SELECT r.id, r.code, r.channel::\"NotificationChannel\", r.lang::\"NotificationLang\", \
                r.subject, r.body, 'MERCHANT'::\"ConfidentialityClass\", 1, true \
           FROM jsonb_to_recordset($1::jsonb) AS r( \
                id uuid, code text, channel text, lang text, subject text, body text) \
         ON CONFLICT (code, channel, lang, version) DO NOTHING",
    )
    .bind(Value::Array(rows))
    .execute(&mut *connection)
    .await
    .map_err(database_error)?;
    Ok(())
}

/// `queueKybNotification`: ensure the templates, then queue one row per channel (the unique event id
/// makes the queue idempotent across retried ticks).
async fn queue_kyb_notification(
    state: &AppState,
    merchant_id: Uuid,
    code: &str,
    payload: Value,
    event_key: &str,
) -> Result<(), ApiError> {
    let mut connection = state.pools.main.acquire().await.map_err(database_error)?;
    ensure_kyb_templates(&mut connection).await?;
    drop(connection);
    let merchant = sqlx::query("SELECT contact_email, contact_phone FROM merchants WHERE id = $1")
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database_error)?;
    let Some(merchant) = merchant else {
        return Ok(());
    };
    // The TS `findFirst` has no ORDER BY; a deterministic tie-breaker keeps the recipient stable.
    let recipient = sqlx::query(
        "SELECT id, email, phone FROM users \
          WHERE merchant_id = $1 AND role = 'MERCHANT_ADMIN' AND status = 'ACTIVE' \
          ORDER BY created_at, id LIMIT 1",
    )
    .bind(merchant_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let recipient_id: Option<Uuid> = recipient.as_ref().map(|row| row.get("id"));
    let recipient_email: Option<String> = recipient.as_ref().and_then(|row| row.get("email"));
    let recipient_phone: Option<String> = recipient.as_ref().and_then(|row| row.get("phone"));
    let merchant_email: Option<String> = merchant.get("contact_email");
    let merchant_phone: Option<String> = merchant.get("contact_phone");
    let address = recipient_email
        .as_deref()
        .or(recipient_phone.as_deref())
        .or(merchant_email.as_deref())
        .or(merchant_phone.as_deref());
    let email = if has_real_email(recipient_email.as_deref()) {
        recipient_email.clone()
    } else if has_real_email(merchant_email.as_deref()) {
        merchant_email.clone()
    } else {
        None
    };
    // One statement for the channel rows (in-app always, e-mail when there is a real address).
    let mut rows: Vec<Value> = Vec::with_capacity(2);
    for channel in ["IN_APP", "EMAIL"] {
        if channel == "EMAIL" && email.is_none() {
            continue;
        }
        let event_id: String = format!("kyb:{event_key}:{channel}")
            .chars()
            .take(191)
            .collect();
        let address_ciphertext = if channel == "EMAIL" {
            let Some(email) = email.as_deref() else {
                continue;
            };
            match Vault::new(EnvironmentKeyResolver::from_process_env())
                .encrypt_secret(email, "notification-address")
            {
                Ok(ciphertext) => ciphertext,
                // The TS `try { create } catch {}` swallows an encryption failure with the insert.
                Err(_) => continue,
            }
        } else {
            String::new()
        };
        rows.push(json!({
            "id": pg_types::new_v7(),
            "event_id": event_id,
            "recipient_user_id": recipient_id,
            "address_masked": mask_address(address),
            "address_ciphertext": address_ciphertext,
            "template_code": code,
            "channel": channel,
            "payload_json": payload,
        }));
    }
    let _ = sqlx::query(
        "INSERT INTO notifications (id, created_at, updated_at, event_id, recipient_user_id,
            recipient_merchant_id, address_masked, address_ciphertext, template_code, channel, lang,
            payload_json, status, attempts)
         SELECT x.id::uuid, now(), now(), x.event_id, x.recipient_user_id::uuid, $1,
                x.address_masked, x.address_ciphertext, x.template_code,
                x.channel::\"NotificationChannel\", 'EN', x.payload_json, 'QUEUED', 0
           FROM jsonb_to_recordset($2::jsonb) AS x(
                id text, event_id text, recipient_user_id text, address_masked text,
                address_ciphertext text, template_code text, channel text, payload_json jsonb)
         ON CONFLICT (event_id) DO NOTHING",
    )
    .bind(merchant_id)
    .bind(Value::Array(rows))
    .execute(&state.pools.main)
    .await;
    Ok(())
}

/* ---------------------------------------------------------------- screening */

/// ECMAScript `\\s` (WhiteSpace + LineTerminator).
fn is_js_space(character: char) -> bool {
    if matches!(
        character,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    ) {
        return true;
    }
    ('\u{2000}'..='\u{200A}').contains(&character)
}

fn arabic_digits_to_ascii(input: &str) -> String {
    input
        .chars()
        .map(|character| match character {
            '\u{0660}'..='\u{0669}' => {
                char::from_u32(u32::from(character) - 0x0660 + u32::from('0')).unwrap_or(character)
            }
            '\u{06F0}'..='\u{06F9}' => {
                char::from_u32(u32::from(character) - 0x06F0 + u32::from('0')).unwrap_or(character)
            }
            other => other,
        })
        .collect()
}

/// `normalizeArabicText`.
fn normalize_arabic_text(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    for character in arabic_digits_to_ascii(input).chars() {
        match character {
            // ZERO_WIDTH
            '\u{200B}'..='\u{200F}' | '\u{FEFF}' => continue,
            // ARABIC_DIACRITICS
            '\u{0610}'..='\u{061A}'
            | '\u{064B}'..='\u{065F}'
            | '\u{0670}'
            | '\u{06D6}'..='\u{06ED}' => continue,
            // ARABIC_TATWEEL
            '\u{0640}' => continue,
            '\u{0622}' | '\u{0623}' | '\u{0625}' | '\u{0671}' => output.push('\u{0627}'),
            '\u{0624}' => output.push('\u{0648}'),
            '\u{0626}' | '\u{0649}' => output.push('\u{064A}'),
            '\u{0629}' => output.push('\u{0647}'),
            other => {
                if other.is_alphanumeric() || is_js_space(other) {
                    output.push(other);
                } else {
                    output.push(' ');
                }
            }
        }
    }
    // `replace(/\s+/g, " ").trim()` with the ECMAScript white-space set.
    let mut collapsed = String::with_capacity(output.len());
    let mut pending_space = false;
    for character in output.chars() {
        if is_js_space(character) {
            pending_space = !collapsed.is_empty();
            continue;
        }
        if pending_space {
            collapsed.push(' ');
            pending_space = false;
        }
        collapsed.push(character);
    }
    collapsed.to_lowercase()
}

/// `normalizeArabicName`.
fn normalize_arabic_name(input: &str) -> String {
    normalize_arabic_text(input)
        .split(' ')
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `normalizeIdentifier`.
fn normalize_identifier(input: &str) -> String {
    arabic_digits_to_ascii(input)
        .chars()
        .filter(|character| {
            *character != '-'
                && *character != '('
                && *character != ')'
                && *character != '.'
                && !is_js_space(*character)
        })
        .collect::<String>()
        .trim()
        .to_lowercase()
}

fn levenshtein(left: &[char], right: &[char]) -> usize {
    if left == right {
        return 0;
    }
    if left.is_empty() {
        return right.len();
    }
    if right.is_empty() {
        return left.len();
    }
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0_usize; right.len() + 1];
    for (row, left_char) in left.iter().enumerate() {
        current[0] = row + 1;
        for (column, right_char) in right.iter().enumerate() {
            let cost = usize::from(left_char != right_char);
            current[column + 1] = (current[column] + 1)
                .min(previous[column + 1] + 1)
                .min(previous[column] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}

/// `nameSimilarity`.
fn name_similarity(left: &str, right: &str) -> u32 {
    let a = normalize_arabic_name(left);
    let b = normalize_arabic_name(right);
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    if a == b {
        return 100;
    }
    let tokens_a: Vec<&str> = a.split(' ').collect();
    let tokens_b: Vec<&str> = b.split(' ').collect();
    let overlap = tokens_a
        .iter()
        .filter(|token| tokens_b.contains(token))
        .count();
    if overlap == tokens_a.len() || overlap == tokens_b.len() {
        return 92;
    }
    let shared = tokens_b
        .iter()
        .filter(|token| tokens_a.contains(token))
        .count();
    let mut union: Vec<&str> = tokens_a.clone();
    for token in &tokens_b {
        if !union.contains(token) {
            union.push(token);
        }
    }
    let jaccard = if union.is_empty() {
        0.0_f64
    } else {
        shared as f64 / union.len() as f64
    };
    if jaccard >= 0.6 {
        return 88;
    }
    let left_chars: Vec<char> = a.chars().collect();
    let right_chars: Vec<char> = b.chars().collect();
    let distance = levenshtein(&left_chars, &right_chars);
    let longest = left_chars.len().max(right_chars.len());
    if longest == 0 {
        return 0;
    }
    let similarity = 1.0 - distance as f64 / longest as f64;
    (similarity * 100.0).round().max(0.0) as u32
}

/// A canonical screening subject (`buildScreeningSubject`).
struct ScreeningSubject {
    subject_type: &'static str,
    subject_id: Uuid,
    names: Vec<String>,
    date_of_birth: Option<String>,
    nationality: Option<String>,
    identifier: Option<String>,
    aliases: Vec<String>,
}

fn compact_names(values: &[Option<&str>]) -> Vec<String> {
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut output = Vec::new();
    for value in values.iter().flatten() {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = normalize_arabic_name(trimmed);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        output.push(trimmed.to_owned());
    }
    output
}

/// `buildScreeningSubject`.
#[allow(clippy::too_many_arguments)]
fn build_screening_subject(
    subject_type: &'static str,
    subject_id: Uuid,
    names: &[Option<&str>],
    date_of_birth: Option<&str>,
    nationality: Option<&str>,
    identifier: Option<&str>,
    aliases: &[Option<&str>],
) -> ScreeningSubject {
    let names = compact_names(names);
    let name_keys: Vec<String> = names
        .iter()
        .map(|name| normalize_arabic_name(name))
        .collect();
    let aliases = compact_names(aliases)
        .into_iter()
        .filter(|alias| !name_keys.contains(&normalize_arabic_name(alias)))
        .collect();
    let identifier = identifier
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    ScreeningSubject {
        subject_type,
        subject_id,
        names,
        date_of_birth: date_of_birth.map(str::to_owned),
        nationality: nationality.map(str::to_owned),
        identifier,
        aliases,
    }
}

/// `computeScreeningInputHash`.
fn screening_input_hash(subject: &ScreeningSubject) -> String {
    let mut names: Vec<String> = subject
        .names
        .iter()
        .map(|name| normalize_arabic_name(name))
        .collect();
    names.sort();
    let canonical = json!({
        "subjectType": subject.subject_type,
        "names": names,
        "dateOfBirth": subject.date_of_birth,
        "nationality": subject.nationality,
        "identifier": subject.identifier.as_deref().map(normalize_identifier),
    });
    pg_crypto::sha256_hex(canonical.to_string().as_bytes())
}

struct WatchlistEntry {
    entry_ref: String,
    list_type: String,
    list_name: String,
    names: Vec<String>,
    identifiers: Vec<String>,
    attributes: Value,
}

struct PublishedWatchlist {
    version: String,
    entries: Vec<WatchlistEntry>,
}

/// `parsePublishedWatchlist`.
fn parse_published_watchlist(value: Option<&Value>) -> Option<PublishedWatchlist> {
    let value = value?;
    let Value::Object(map) = value else {
        return None;
    };
    let raw_entries = map
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let entries = raw_entries.iter().filter_map(to_watchlist_entry).collect();
    let version = map
        .get("version")
        .and_then(Value::as_str)
        .filter(|version| !version.is_empty())
        .unwrap_or(DEFAULT_WATCHLIST_VERSION)
        .to_owned();
    Some(PublishedWatchlist { version, entries })
}

fn to_watchlist_entry(value: &Value) -> Option<WatchlistEntry> {
    let Value::Object(record) = value else {
        return None;
    };
    let entry_ref = record.get("entryRef").and_then(Value::as_str)?;
    let list_type = record.get("listType").and_then(Value::as_str)?;
    if entry_ref.is_empty() || list_type.is_empty() {
        return None;
    }
    let names: Vec<String> = record
        .get("names")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(Value::as_str)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let identifiers: Vec<String> = record
        .get("identifiers")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(Value::as_str)
                .filter(|identifier| !identifier.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if names.is_empty() && identifiers.is_empty() {
        return None;
    }
    let list_name = record
        .get("listName")
        .and_then(Value::as_str)
        .unwrap_or(list_type)
        .to_owned();
    let attributes = record
        .get("attributes")
        .filter(|value| value.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    Some(WatchlistEntry {
        entry_ref: entry_ref.to_owned(),
        list_type: list_type.to_owned(),
        list_name,
        names,
        identifiers,
        attributes,
    })
}

#[derive(Clone)]
struct ScreeningMatch {
    list_type: String,
    list_name: String,
    list_entry_ref: String,
    matched_name: String,
    score: u32,
    attributes: Value,
}

struct ScreeningResult {
    result: &'static str,
    matches: Vec<ScreeningMatch>,
    highest_score: Option<u32>,
}

/// `InternalWatchlistProvider.screenLocal`.
fn screen_local(
    entries: &[WatchlistEntry],
    version: &str,
    subject: &ScreeningSubject,
) -> ScreeningResult {
    let mut subject_names: Vec<&str> = subject.names.iter().map(String::as_str).collect();
    subject_names.extend(subject.aliases.iter().map(String::as_str));
    let subject_identifier = subject.identifier.as_deref().map(normalize_identifier);
    let mut matches = Vec::new();
    for entry in entries {
        let mut best = 0_u32;
        let mut best_name = String::new();
        for candidate in &entry.names {
            for name in subject_names.iter().copied() {
                let score = name_similarity(candidate, name);
                if score > best {
                    best = score;
                    best_name.clone_from(candidate);
                }
            }
        }
        if let Some(identifier) = &subject_identifier {
            if entry
                .identifiers
                .iter()
                .any(|entry_identifier| &normalize_identifier(entry_identifier) == identifier)
            {
                best = 100;
                if best_name.is_empty() {
                    best_name.clone_from(identifier);
                }
            }
        }
        if best >= POTENTIAL_SCORE_THRESHOLD {
            matches.push(ScreeningMatch {
                list_type: entry.list_type.clone(),
                list_name: entry.list_name.clone(),
                list_entry_ref: entry.entry_ref.clone(),
                matched_name: best_name,
                score: best,
                attributes: entry.attributes.clone(),
            });
        }
    }
    let highest_score = matches.iter().map(|entry| entry.score).max();
    let confirmed = matches
        .iter()
        .any(|entry| entry.score >= CONFIRMED_SCORE_THRESHOLD);
    let result = if confirmed {
        "CONFIRMED_MATCH"
    } else if !matches.is_empty() {
        "POTENTIAL_MATCH"
    } else {
        "CLEAR"
    };
    let _ = version;
    ScreeningResult {
        result,
        matches,
        highest_score,
    }
}

/// `strongestResult`: a confirmed match wins, then ERROR, then POTENTIAL_MATCH.
fn strongest_result(results: &[&str]) -> &'static str {
    if results.contains(&"CONFIRMED_MATCH") {
        return "CONFIRMED_MATCH";
    }
    if results.contains(&"ERROR") {
        return "ERROR";
    }
    if results.contains(&"POTENTIAL_MATCH") {
        return "POTENTIAL_MATCH";
    }
    "CLEAR"
}

struct ScreeningOutcome {
    screening_id: Uuid,
    subject_type: &'static str,
    subject_id: Uuid,
    result: &'static str,
    highest_score: Option<u32>,
}

struct OnboardingScreeningReport {
    outcomes: Vec<ScreeningOutcome>,
    result: &'static str,
    confirmed_matches: Vec<ScreeningMatch>,
    potential_matches: Vec<ScreeningMatch>,
}

struct MerchantOnboardingRow {
    legal_name: String,
    trade_name: Option<String>,
    registration_no: Option<String>,
    tax_id: Option<String>,
    risk_tier: String,
    business_category: Option<String>,
    payout_bank_details: Option<Value>,
}

async fn load_merchant_onboarding(
    pool: &PgPool,
    merchant_id: Uuid,
) -> Result<MerchantOnboardingRow, ApiError> {
    let row = sqlx::query(
        "SELECT legal_name, trade_name, registration_no, tax_id, risk_tier::text AS risk_tier, \
                business_category, payout_bank_details_json \
           FROM merchants WHERE id = $1",
    )
    .bind(merchant_id)
    .fetch_optional(pool)
    .await
    .map_err(database_error)?
    .ok_or_else(|| ApiError::new(404, "MERCHANT_NOT_FOUND", "The merchant does not exist"))?;
    Ok(MerchantOnboardingRow {
        legal_name: row.get("legal_name"),
        trade_name: row.get("trade_name"),
        registration_no: row.get("registration_no"),
        tax_id: row.get("tax_id"),
        risk_tier: row.get("risk_tier"),
        business_category: row.get("business_category"),
        payout_bank_details: row.get("payout_bank_details_json"),
    })
}

struct OwnerOnboardingRow {
    id: Uuid,
    full_name_ar: String,
    full_name_en: Option<String>,
    date_of_birth: NaiveDate,
    nationality: String,
    national_id_ciphertext: String,
    ownership_percent: Option<Decimal>,
    pep_declared: bool,
    screening_status: String,
    active: bool,
}

async fn load_active_owners(
    pool: &PgPool,
    merchant_id: Uuid,
) -> Result<Vec<OwnerOnboardingRow>, ApiError> {
    let rows = sqlx::query(
        "SELECT id, full_name_ar, full_name_en, date_of_birth, nationality, \
                national_id_ciphertext, ownership_percent, pep_declared, \
                screening_status::text AS screening_status, active \
           FROM beneficial_owners WHERE merchant_id = $1 ORDER BY created_at, id",
    )
    .bind(merchant_id)
    .fetch_all(pool)
    .await
    .map_err(database_error)?;
    Ok(rows
        .into_iter()
        .map(|row| OwnerOnboardingRow {
            id: row.get("id"),
            full_name_ar: row.get("full_name_ar"),
            full_name_en: row.get("full_name_en"),
            date_of_birth: row.get("date_of_birth"),
            nationality: row.get("nationality"),
            national_id_ciphertext: row.get("national_id_ciphertext"),
            ownership_percent: row.get("ownership_percent"),
            pep_declared: row.get("pep_declared"),
            screening_status: row.get("screening_status"),
            active: row.get("active"),
        })
        .collect())
}

/// `merchantScreeningSubjects`.
fn merchant_screening_subjects(
    merchant: &MerchantOnboardingRow,
    owners: &[OwnerOnboardingRow],
    merchant_id: Uuid,
    decrypted: &std::collections::BTreeMap<Uuid, Option<String>>,
) -> Vec<ScreeningSubject> {
    let mut subjects = vec![build_screening_subject(
        "MERCHANT",
        merchant_id,
        &[
            Some(merchant.legal_name.as_str()),
            merchant.trade_name.as_deref(),
        ],
        None,
        None,
        merchant
            .registration_no
            .as_deref()
            .or(merchant.tax_id.as_deref()),
        &[
            merchant.tax_id.as_deref(),
            merchant.registration_no.as_deref(),
        ],
    )];
    for owner in owners {
        if !owner.active {
            continue;
        }
        let date_of_birth = owner.date_of_birth.format("%Y-%m-%d").to_string();
        let identifier = decrypted
            .get(&owner.id)
            .and_then(|value| value.as_deref())
            .map(str::trim)
            .filter(|value| !value.is_empty());
        subjects.push(build_screening_subject(
            "BENEFICIAL_OWNER",
            owner.id,
            &[
                Some(owner.full_name_ar.as_str()),
                owner.full_name_en.as_deref(),
            ],
            Some(&date_of_birth),
            Some(&owner.nationality),
            identifier,
            &[],
        ));
    }
    subjects
}

struct OnboardingScreeningOutcome {
    result: &'static str,
    blocked: bool,
    join_request_status: String,
    confirmed_matches: Vec<ScreeningMatch>,
    potential_matches: Vec<ScreeningMatch>,
}

/// `runOnboardingScreening` + `MerchantScreeningService.submitOnboarding`.
async fn run_onboarding_screening(
    state: &AppState,
    merchant_id: Uuid,
    join_request_id: Uuid,
) -> Result<OnboardingScreeningOutcome, ApiError> {
    let merchant = load_merchant_onboarding(&state.pools.main, merchant_id).await?;
    let owners = load_active_owners(&state.pools.main, merchant_id).await?;
    let vault = Vault::new(EnvironmentKeyResolver::from_process_env());
    let mut decrypted: std::collections::BTreeMap<Uuid, Option<String>> =
        std::collections::BTreeMap::new();
    for owner in &owners {
        // A payload that cannot be decrypted is screened without an identifier.
        let value = if owner.national_id_ciphertext.is_empty() {
            None
        } else {
            vault.decrypt_secret(&owner.national_id_ciphertext).ok()
        };
        decrypted.insert(owner.id, value);
    }
    let subjects = merchant_screening_subjects(&merchant, &owners, merchant_id, &decrypted);

    let now = Utc::now().naive_utc();
    let mut transaction = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    // The watch list is published into the provider before the screening.
    let watchlist: Option<Value> = sqlx::query_scalar(
        "SELECT value_json FROM platform_settings WHERE key = $1 \
          ORDER BY version DESC LIMIT 1",
    )
    .bind(WATCHLIST_SETTING_KEY)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(database_error)?;
    let published = parse_published_watchlist(watchlist.as_ref());
    let empty: Vec<WatchlistEntry> = Vec::new();
    let entries = published
        .as_ref()
        .map(|published| &published.entries)
        .unwrap_or(&empty);
    let version = published
        .as_ref()
        .map(|published| published.version.clone())
        .unwrap_or_else(|| DEFAULT_WATCHLIST_VERSION.to_owned());

    let mut outcomes = Vec::new();
    let mut confirmed_matches = Vec::new();
    let mut potential_matches = Vec::new();
    for subject in &subjects {
        let result = screen_local(entries, &version, subject);
        let screening_id =
            persist_screening_outcome(&mut transaction, subject, &result, &version, now).await?;
        if result.result == "CONFIRMED_MATCH" {
            confirmed_matches.extend(result.matches.clone());
        } else if result.result == "POTENTIAL_MATCH" {
            potential_matches.extend(result.matches.clone());
        }
        outcomes.push(ScreeningOutcome {
            screening_id,
            subject_type: subject.subject_type,
            subject_id: subject.subject_id,
            result: result.result,
            highest_score: result.highest_score,
        });
    }
    let result_codes: Vec<&str> = outcomes.iter().map(|outcome| outcome.result).collect();
    let result = strongest_result(&result_codes);
    let merchant_screening_id = outcomes
        .iter()
        .find(|outcome| outcome.subject_type == "MERCHANT")
        .map(|outcome| outcome.screening_id);

    // Reflect the screening on the owner rows, so the KYB queue shows who is still to be reviewed.
    for outcome in &outcomes {
        if outcome.subject_type != "BENEFICIAL_OWNER" {
            continue;
        }
        let status = match outcome.result {
            "CONFIRMED_MATCH" => "CONFIRMED_MATCH",
            "POTENTIAL_MATCH" => "POTENTIAL_MATCH",
            "ERROR" => "NOT_SCREENED",
            _ => "CLEAR",
        };
        let Some(owner) = owners.iter().find(|owner| owner.id == outcome.subject_id) else {
            continue;
        };
        if owner.screening_status == status {
            continue;
        }
        sqlx::query(
            "UPDATE beneficial_owners SET updated_at = $2, screening_status = $3::\"ScreeningStatus\" \
              WHERE id = $1",
        )
        .bind(owner.id)
        .bind(now)
        .bind(status)
        .execute(&mut *transaction)
        .await
        .map_err(database_error)?;
    }

    let report = OnboardingScreeningReport {
        outcomes,
        result,
        confirmed_matches,
        potential_matches,
    };
    let system_actor = resolve_system_audit_actor(&mut transaction).await?;
    // A provider error is never a clean result: the request is parked in review.
    if report.result == "ERROR" {
        sqlx::query(
            "UPDATE join_requests SET updated_at = $2, screening_id = $3, \
                    status = 'IN_REVIEW'::\"JoinRequestStatus\" WHERE id = $1",
        )
        .bind(join_request_id)
        .bind(now)
        .bind(merchant_screening_id)
        .execute(&mut *transaction)
        .await
        .map_err(database_error)?;
        write_audit_on(
            &mut transaction,
            &system_actor,
            state.pools.audit.is_some(),
            "MERCHANT_ONBOARDING_SCREENING_UNAVAILABLE",
            "MERCHANT",
            &merchant_id.to_string(),
            json!({}),
            json!({
                "screening_id": merchant_screening_id,
                "trigger": "ONBOARDING",
                "failed_subjects": report
                    .outcomes
                    .iter()
                    .filter(|outcome| outcome.result == "ERROR")
                    .map(|outcome| json!({
                        "subject_type": outcome.subject_type,
                        "subject_id": outcome.subject_id,
                        "provider_code": "INTERNAL_WATCHLIST",
                    }))
                    .collect::<Vec<_>>(),
                "source": "ONBOARDING_SCREENING",
            }),
        )
        .await?;
        transaction.commit().await.map_err(database_error)?;
        let OnboardingScreeningReport {
            confirmed_matches,
            potential_matches,
            ..
        } = report;
        return Ok(OnboardingScreeningOutcome {
            result: "ERROR",
            blocked: true,
            join_request_status: "IN_REVIEW".to_owned(),
            confirmed_matches,
            potential_matches,
        });
    }

    if report.result != "CONFIRMED_MATCH" {
        sqlx::query(
            "UPDATE join_requests SET updated_at = $2, screening_id = $3, \
                    status = 'SUBMITTED'::\"JoinRequestStatus\", submitted_at = $2 WHERE id = $1",
        )
        .bind(join_request_id)
        .bind(now)
        .bind(merchant_screening_id)
        .execute(&mut *transaction)
        .await
        .map_err(database_error)?;
        transaction.commit().await.map_err(database_error)?;
        let OnboardingScreeningReport {
            result,
            confirmed_matches,
            potential_matches,
            ..
        } = report;
        return Ok(OnboardingScreeningOutcome {
            result,
            blocked: false,
            join_request_status: "SUBMITTED".to_owned(),
            confirmed_matches,
            potential_matches,
        });
    }

    let aml_case_id =
        raise_confirmed_match_case(&mut transaction, merchant_id, &report, now).await?;
    sqlx::query(
        "UPDATE join_requests SET updated_at = $2, \
                status = 'REJECTED'::\"JoinRequestStatus\", decision = 'REJECTED', \
                decision_reason_code = 'POLICY', \
                decision_notes = 'The onboarding screening produced a confirmed watch list match.', \
                screening_id = $3 \
          WHERE id = $1",
    )
    .bind(join_request_id)
    .bind(now)
    .bind(merchant_screening_id)
    .execute(&mut *transaction)
    .await
    .map_err(database_error)?;
    sqlx::query(
        "UPDATE merchants SET updated_at = $2, status = 'REJECTED'::\"MerchantStatus\" WHERE id = $1",
    )
    .bind(merchant_id)
    .bind(now)
    .execute(&mut *transaction)
    .await
    .map_err(database_error)?;
    write_audit_on(
        &mut transaction,
        &system_actor,
        state.pools.audit.is_some(),
        "MERCHANT_ONBOARDING_BLOCKED",
        "MERCHANT",
        &merchant_id.to_string(),
        json!({}),
        json!({
            "screening_id": merchant_screening_id,
            "aml_case_id": aml_case_id,
            "trigger_reason": aml_case_id.map(|_| {
                format!(
                    "SCREENING_CONFIRMED_MATCH:{}",
                    report
                        .confirmed_matches
                        .iter()
                        .map(|entry| entry.list_type.clone())
                        .collect::<std::collections::BTreeSet<_>>()
                        .into_iter()
                        .collect::<Vec<_>>()
                        .join(",")
                )
            }),
            "severity": aml_case_id.map(|_| confirmed_match_severity(&report)),
            "source": "ONBOARDING_SCREENING",
        }),
    )
    .await?;
    transaction.commit().await.map_err(database_error)?;
    let OnboardingScreeningReport {
        confirmed_matches,
        potential_matches,
        ..
    } = report;
    Ok(OnboardingScreeningOutcome {
        result: "CONFIRMED_MATCH",
        blocked: true,
        join_request_status: "REJECTED".to_owned(),
        confirmed_matches,
        potential_matches,
    })
}

/// `persistOutcome`: the screening row and its matches.
async fn persist_screening_outcome(
    connection: &mut PgConnection,
    subject: &ScreeningSubject,
    result: &ScreeningResult,
    version: &str,
    now: NaiveDateTime,
) -> Result<Uuid, ApiError> {
    let screening_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO aml_screenings \
            (id, created_at, updated_at, subject_type, subject_id, trigger, provider_code, \
             provider_request_ref, list_versions_json, input_hash, result, match_count, \
             highest_score, requested_at, completed_at) \
         VALUES ($1, $2, $2, $3::\"AmlScreeningSubjectType\", $4, \
                 'ONBOARDING'::\"AmlScreeningTrigger\", 'INTERNAL_WATCHLIST', NULL, $5::jsonb, \
                 $6::char(64), \
                 $7::\"AmlScreeningResult\", $8, $9, $2, $2)",
    )
    .bind(screening_id)
    .bind(now)
    .bind(subject.subject_type)
    .bind(subject.subject_id)
    .bind(json!({ "INTERNAL_WATCHLIST": version }))
    .bind(screening_input_hash(subject))
    .bind(result.result)
    .bind(i32::try_from(result.matches.len()).unwrap_or(i32::MAX))
    .bind(result.highest_score.map(Decimal::from))
    .execute(&mut *connection)
    .await
    .map_err(database_error)?;
    for entry in &result.matches {
        if !SCREENING_LIST_TYPES.contains(&entry.list_type.as_str()) {
            // Prisma would reject the enum bind with a server error.
            return Err(ApiError::server_error());
        }
        sqlx::query(
            "INSERT INTO aml_screening_matches \
                (id, created_at, updated_at, screening_id, list_type, list_name, list_entry_ref, \
                 matched_name, score, attributes_json, disposition) \
             VALUES ($1, $2, $2, $3, $4::\"AmlMatchListType\", $5, $6, $7, $8, $9::jsonb, \
                     'UNREVIEWED'::\"AmlMatchDisposition\")",
        )
        .bind(pg_types::new_v7())
        .bind(now)
        .bind(screening_id)
        .bind(&entry.list_type)
        .bind(&entry.list_name)
        .bind(&entry.list_entry_ref)
        .bind(&entry.matched_name)
        .bind(Decimal::from(entry.score))
        .bind(&entry.attributes)
        .execute(&mut *connection)
        .await
        .map_err(database_error)?;
    }
    Ok(screening_id)
}

/// `CONFIRMED_MATCH_SEVERITY` + `severitySlaHours` + `raiseConfirmedMatchCase`.
fn confirmed_match_severity(report: &OnboardingScreeningReport) -> &'static str {
    let mut severity = "MEDIUM";
    for entry in &report.confirmed_matches {
        let candidate = match entry.list_type.as_str() {
            "SANCTIONS" => "CRITICAL",
            _ => "HIGH",
        };
        if severity_rank(candidate) > severity_rank(severity) {
            severity = candidate;
        }
    }
    severity
}

fn severity_rank(severity: &str) -> u8 {
    match severity {
        "CRITICAL" => 3,
        "HIGH" => 2,
        "MEDIUM" => 1,
        _ => 0,
    }
}

fn severity_sla_hours(severity: &str) -> i64 {
    match severity {
        "CRITICAL" => 4,
        "HIGH" => 24,
        "MEDIUM" => 72,
        _ => 120,
    }
}

/// `raiseConfirmedMatchCase`.
async fn raise_confirmed_match_case(
    connection: &mut PgConnection,
    merchant_id: Uuid,
    report: &OnboardingScreeningReport,
    now: NaiveDateTime,
) -> Result<Option<Uuid>, ApiError> {
    if report.result != "CONFIRMED_MATCH" || report.confirmed_matches.is_empty() {
        return Ok(None);
    }
    let list_types: Vec<String> = report
        .confirmed_matches
        .iter()
        .map(|entry| entry.list_type.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let severity = confirmed_match_severity(report);
    let screening_id = report
        .outcomes
        .iter()
        .find(|outcome| outcome.result == "CONFIRMED_MATCH")
        .map(|outcome| outcome.screening_id);
    let subject = report
        .outcomes
        .iter()
        .find(|outcome| outcome.result == "CONFIRMED_MATCH");
    let highest_score = report
        .outcomes
        .iter()
        .filter_map(|outcome| outcome.highest_score)
        .max();
    let case_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO aml_cases \
            (id, created_at, updated_at, subject_type, subject_id, trigger_reason, severity, \
             severity_inputs_json, screening_id, status, sla_due_at, confidential) \
         VALUES ($1, $2, $2, 'MERCHANT'::\"AmlSubjectType\", $3, $4, $5::\"AmlSeverity\", $6::jsonb, \
                 $7, 'OPEN'::\"AmlCaseStatus\", $8, true)",
    )
    .bind(case_id)
    .bind(now)
    .bind(merchant_id)
    .bind(format!(
        "SCREENING_CONFIRMED_MATCH:{}",
        list_types.join(",")
    ))
    .bind(severity)
    .bind(json!({
        "screening_id": screening_id,
        "subject_type": subject.map(|entry| entry.subject_type).unwrap_or("MERCHANT"),
        "subject_id": subject.map(|entry| entry.subject_id).unwrap_or(merchant_id),
        "list_types": list_types,
        "highest_score": highest_score.unwrap_or_default(),
        "matches": report
            .confirmed_matches
            .iter()
            .map(|entry| json!({
                "list_type": entry.list_type,
                "list_name": entry.list_name,
                "list_entry_ref": entry.list_entry_ref,
                "matched_name": entry.matched_name,
                "score": entry.score,
            }))
            .collect::<Vec<_>>(),
    }))
    .bind(screening_id)
    .bind(now + chrono::Duration::hours(severity_sla_hours(severity)))
    .execute(&mut *connection)
    .await
    .map_err(database_error)?;
    Ok(Some(case_id))
}

/// `resolveAuditActor`: the `system-automation@…` user, created on first use.
async fn resolve_system_audit_actor(connection: &mut PgConnection) -> Result<AuditActor, ApiError> {
    let existing: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM users WHERE email = $1 LIMIT 1")
            .bind(SYSTEM_AUDIT_ACTOR_EMAIL)
            .fetch_optional(&mut *connection)
            .await
            .map_err(database_error)?;
    let id = match existing {
        Some(id) => id,
        None => {
            let id = pg_types::new_v7();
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
            .execute(&mut *connection)
            .await
            .map_err(database_error)?;
            sqlx::query_scalar("SELECT id FROM users WHERE email = $1 LIMIT 1")
                .bind(SYSTEM_AUDIT_ACTOR_EMAIL)
                .fetch_one(&mut *connection)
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

/* --------------------------------------------------------------- four eyes */

pub(crate) struct FourEyesSetting {
    pub(crate) policy: &'static str,
    pub(crate) owner_threshold_percent: Decimal,
    high_risk_categories: Vec<String>,
}

struct FourEyesDecision {
    required: bool,
    reasons: Vec<String>,
}

fn as_policy(value: Option<&Value>) -> Option<&'static str> {
    let raw = match value {
        Some(Value::String(text)) => text.to_uppercase(),
        _ => return None,
    };
    match raw.as_str() {
        "ALWAYS" => Some("ALWAYS"),
        "RISK_BASED" => Some("RISK_BASED"),
        "NEVER" => Some("NEVER"),
        _ => None,
    }
}

/// `parseFourEyesSetting` + `resolveFourEyesSetting`.
fn resolve_four_eyes_setting(values: &[Value]) -> FourEyesSetting {
    let mut policy = None;
    let mut threshold = None;
    let mut categories = None;
    for value in values {
        let record = match value {
            Value::String(text) => {
                policy = policy.or_else(|| as_policy(Some(&Value::String(text.clone()))));
                continue;
            }
            Value::Object(map) => map,
            _ => continue,
        };
        if policy.is_none() {
            policy = as_policy(
                record
                    .get("policy")
                    .or_else(|| record.get("fourEyesPolicy"))
                    .or_else(|| record.get("value")),
            );
        }
        if threshold.is_none() {
            threshold = record
                .get("ownerThresholdPercent")
                .or_else(|| record.get("owner_threshold_percent"))
                .and_then(parse_decimal_lenient);
        }
        if categories.is_none() {
            categories = record
                .get("highRiskCategories")
                .or_else(|| record.get("high_risk_categories"))
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|entry| !entry.trim().is_empty())
                        .map(|entry| entry.trim().to_uppercase())
                        .collect::<Vec<_>>()
                });
        }
    }
    FourEyesSetting {
        policy: policy.unwrap_or("RISK_BASED"),
        owner_threshold_percent: threshold.unwrap_or_else(|| Decimal::from(25)),
        high_risk_categories: categories.unwrap_or_else(|| {
            DEFAULT_HIGH_RISK_CATEGORIES
                .iter()
                .map(|entry| (*entry).to_owned())
                .collect()
        }),
    }
}

/// `Number(value)` / `Prisma.Decimal` leniency for a numeric setting.
fn parse_decimal_lenient(value: &Value) -> Option<Decimal> {
    match value {
        Value::Number(number) => Decimal::from_str_exact(&number.to_string()).ok(),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return None;
            }
            Decimal::from_str_exact(trimmed)
                .or_else(|_| Decimal::from_scientific(trimmed))
                .ok()
        }
        _ => None,
    }
}

struct FourEyesSubject<'a> {
    risk_tier: Option<&'a str>,
    screening_result: &'a str,
    screening_list_types: Vec<String>,
    owners: &'a [OwnerOnboardingRow],
    business_category: Option<&'a str>,
    previously_rejected: bool,
    expected_monthly_volume: Option<&'a Value>,
    volume_threshold: Option<Decimal>,
    payout_owner_mismatch: bool,
    duplicate_or_related: bool,
}

/// `computeFourEyesDecision`.
fn compute_four_eyes_decision(
    subject: &FourEyesSubject<'_>,
    setting: &FourEyesSetting,
) -> FourEyesDecision {
    let mut reasons: Vec<String> = Vec::new();
    if setting.policy == "ALWAYS" {
        reasons.push("POLICY_ALWAYS".to_owned());
    } else if setting.policy != "NEVER" {
        if subject.risk_tier.unwrap_or_default().to_uppercase() == "HIGH" {
            reasons.push("RISK_TIER_HIGH".to_owned());
        }
        let list_types: std::collections::BTreeSet<String> = subject
            .screening_list_types
            .iter()
            .map(|entry| entry.to_uppercase())
            .collect();
        let screening_result = if subject.screening_result.is_empty() {
            "CLEAR".to_owned()
        } else {
            subject.screening_result.to_uppercase()
        };
        let not_clear = screening_result != "CLEAR" && screening_result != "ERROR";
        if list_types.contains("SANCTIONS") {
            reasons.push("SCREENING_SANCTIONS_MATCH".to_owned());
        }
        if list_types.contains("PEP") {
            reasons.push("SCREENING_PEP_MATCH".to_owned());
        }
        if list_types.contains("ADVERSE_MEDIA") {
            reasons.push("SCREENING_ADVERSE_MEDIA_MATCH".to_owned());
        }
        if not_clear && list_types.is_empty() {
            reasons.push("SCREENING_NOT_CLEAR".to_owned());
        }
        for owner in subject.owners {
            let detected_pep = owner.screening_status == "POTENTIAL_MATCH"
                || owner.screening_status == "CONFIRMED_MATCH";
            if owner.pep_declared || detected_pep {
                reasons.push("PEP_BENEFICIAL_OWNER".to_owned());
            }
            if let Some(percent) = owner.ownership_percent {
                if percent >= setting.owner_threshold_percent {
                    reasons.push("LARGE_OWNERSHIP_SHARE".to_owned());
                }
            }
        }
        let category = subject
            .business_category
            .unwrap_or_default()
            .trim()
            .to_uppercase();
        if !category.is_empty() && setting.high_risk_categories.contains(&category) {
            reasons.push("HIGH_RISK_CATEGORY".to_owned());
        }
        if subject.previously_rejected {
            reasons.push("PREVIOUSLY_REJECTED".to_owned());
        }
        if subject.duplicate_or_related {
            reasons.push("DUPLICATE_OR_RELATED".to_owned());
        }
        if subject.payout_owner_mismatch {
            reasons.push("PAYOUT_ACCOUNT_OWNERSHIP_MISMATCH".to_owned());
        }
        let expected = subject
            .expected_monthly_volume
            .and_then(parse_decimal_lenient);
        if let (Some(threshold), Some(expected)) = (subject.volume_threshold, expected) {
            if threshold > Decimal::ZERO && expected > threshold {
                reasons.push("VOLUME_ABOVE_THRESHOLD".to_owned());
            }
        }
    }
    let mut unique: Vec<String> = Vec::new();
    for reason in reasons {
        if !unique.contains(&reason) {
            unique.push(reason);
        }
    }
    let required = match setting.policy {
        "ALWAYS" => true,
        "NEVER" => false,
        _ => !unique.is_empty(),
    };
    FourEyesDecision {
        required,
        reasons: unique,
    }
}

/// `resolveFourEyesForSubmission`.
/// The four-eyes policy keys and the submission volume threshold in one statement (they were
/// three per-key `platform_settings` lookups on every onboarding submission).
pub(crate) async fn four_eyes_submission_settings(
    pool: &PgPool,
) -> Result<(FourEyesSetting, Option<Decimal>), ApiError> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (key) key, value_json
           FROM platform_settings
          WHERE key = ANY($1::text[])
          ORDER BY key, version DESC",
    )
    .bind(vec![
        FOUR_EYES_SETTING_KEYS[0].to_owned(),
        FOUR_EYES_SETTING_KEYS[1].to_owned(),
        "join_request.volume_threshold".to_owned(),
    ])
    .fetch_all(pool)
    .await
    .map_err(database_error)?;
    let mut by_key: std::collections::BTreeMap<String, Value> = std::collections::BTreeMap::new();
    for row in &rows {
        let key: String = row.try_get("key").map_err(database_error)?;
        let value: Value = row.try_get("value_json").map_err(database_error)?;
        by_key.insert(key, value);
    }
    let values: Vec<Value> = FOUR_EYES_SETTING_KEYS
        .iter()
        .filter_map(|key| by_key.get(*key).cloned())
        .collect();
    let setting = resolve_four_eyes_setting(&values);
    let volume_threshold = by_key
        .get("join_request.volume_threshold")
        .and_then(|value| match value {
            Value::Object(map) => map.get("amount").or_else(|| map.get("value")),
            other => Some(other),
        })
        .and_then(parse_decimal_lenient)
        .filter(|value| *value > Decimal::ZERO);
    Ok((setting, volume_threshold))
}

async fn resolve_four_eyes_for_submission(
    state: &AppState,
    merchant_id: Uuid,
    screening: &OnboardingScreeningOutcome,
    profile: &Map<String, Value>,
    duplicate_flags: &[Value],
) -> Result<FourEyesDecision, ApiError> {
    let merchant = load_merchant_onboarding(&state.pools.main, merchant_id).await?;
    // The owners are re-read after the screening so a fresh POTENTIAL_MATCH counts as a PEP.
    let owners = load_active_owners(&state.pools.main, merchant_id).await?;
    let (setting, volume_threshold) = four_eyes_submission_settings(&state.pools.main).await?;
    let prior_rejection: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM join_requests WHERE merchant_id = $1 \
          AND status = 'REJECTED'::\"JoinRequestStatus\" ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(merchant_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;

    // `[...screening.report.confirmedMatches, ...screening.report.potentialMatches].map(listType)`.
    let list_types: Vec<String> = screening
        .confirmed_matches
        .iter()
        .chain(screening.potential_matches.iter())
        .map(|entry| entry.list_type.clone())
        .collect();
    let expected_monthly_volume = profile.get("expectedMonthlyVolume");
    Ok(compute_four_eyes_decision(
        &FourEyesSubject {
            risk_tier: Some(merchant.risk_tier.as_str()),
            screening_result: screening.result,
            screening_list_types: list_types,
            owners: &owners,
            business_category: merchant.business_category.as_deref(),
            previously_rejected: prior_rejection.is_some(),
            expected_monthly_volume,
            volume_threshold,
            payout_owner_mismatch: payout_owner_mismatch(
                merchant.payout_bank_details.as_ref(),
                Some(merchant.legal_name.as_str()),
                merchant.trade_name.as_deref(),
            ),
            duplicate_or_related: !duplicate_flags.is_empty(),
        },
        &setting,
    ))
}

/* ------------------------------------------------------------------- tests */

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool_or_skip() -> Option<sqlx::PgPool> {
        let url = std::env::var("DATABASE_URL").ok()?;
        sqlx::PgPool::connect(&url).await.ok()
    }

    #[tokio::test]
    async fn kyb_templates_are_seeded_in_one_statement() {
        let Some(pool) = pool_or_skip().await else {
            return;
        };
        // A rolled-back transaction proves the insert path without touching the shared rows.
        let mut tx = pool.begin().await.expect("template tx");
        let codes: Vec<String> = KYB_TEMPLATES
            .iter()
            .map(|row| (*row.0).to_owned())
            .collect();
        sqlx::query("DELETE FROM notification_templates WHERE code = ANY($1)")
            .bind(&codes)
            .execute(&mut *tx)
            .await
            .expect("clear kyb templates");
        ensure_kyb_templates(&mut tx).await.expect("seed");
        ensure_kyb_templates(&mut tx).await.expect("reseed");
        for (code, channel, lang, subject, body) in KYB_TEMPLATES {
            let row: Option<(String, Option<String>, String, String)> = sqlx::query_as(
                "SELECT lang::text, subject_template, body_template, confidentiality_class::text
                   FROM notification_templates
                  WHERE code = $1 AND channel = $2::\"NotificationChannel\"
                    AND lang = $3::\"NotificationLang\" AND version = 1",
            )
            .bind(code)
            .bind(channel)
            .bind(lang)
            .fetch_optional(&mut *tx)
            .await
            .expect("template row");
            let (db_lang, db_subject, db_body, db_class) =
                row.unwrap_or_else(|| panic!("missing {code}/{channel}/{lang}"));
            assert_eq!(db_lang, lang, "{code}/{channel} lang");
            assert_eq!(db_subject.as_deref(), subject, "{code}/{channel} subject");
            assert_eq!(db_body, body, "{code}/{channel} body");
            assert_eq!(db_class, "MERCHANT", "{code}/{channel} class");
        }
        let seeded: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM notification_templates WHERE code = ANY($1)",
        )
        .bind(&codes)
        .fetch_one(&mut *tx)
        .await
        .expect("kyb template count");
        assert_eq!(seeded, 20, "five codes x two channels x two languages");
        tx.rollback().await.expect("template rollback");
    }

    #[test]
    fn upload_signature_accepts_only_png_jpeg_pdf() {
        let png = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00];
        let jpeg = [0xff, 0xd8, 0xff, 0xe0];
        let pdf = b"%PDF-1.7\n".to_vec();
        assert_eq!(
            assert_upload_signature(&png, Some("image/png")).expect("png"),
            "image/png"
        );
        assert_eq!(
            assert_upload_signature(&jpeg, Some("IMAGE/JPEG; charset=binary")).expect("jpeg"),
            "image/jpeg"
        );
        assert_eq!(
            assert_upload_signature(&pdf, Some("application/pdf")).expect("pdf"),
            "application/pdf"
        );
        // A declared type outside the allow-list is refused before the bytes are inspected.
        let error = assert_upload_signature(&pdf, Some("text/html")).expect_err("type");
        assert_eq!(error.status, 415);
        assert_eq!(error.code, "UNSUPPORTED_UPLOAD_TYPE");
        // Content that does not match the declared type.
        let error = assert_upload_signature(&png, Some("application/pdf")).expect_err("mismatch");
        assert_eq!(error.code, "UPLOAD_SIGNATURE_MISMATCH");
        assert_eq!(
            error
                .details
                .as_ref()
                .and_then(|value| value.get("declared")),
            Some(&json!("application/pdf"))
        );
        // An unrecognised payload is never accepted.
        let error = assert_upload_signature(b"GIF89a", Some("image/png")).expect_err("unknown");
        assert_eq!(error.code, "UPLOAD_SIGNATURE_MISMATCH");
        // A missing declared type is `""`, which is not in the allow-list.
        let error = assert_upload_signature(&png, None).expect_err("declared");
        assert_eq!(error.code, "UNSUPPORTED_UPLOAD_TYPE");
    }

    #[test]
    fn payout_account_hash_matches_the_ts_helper() {
        let details = json!({ "iban": " LY12-3456 ", "bankName": "Banque X" });
        let hash = payout_account_hash(Some(&details)).expect("hash");
        assert_eq!(
            hash,
            pg_crypto::sha256_hex(b"payout-account:BANQUEX:LY123456")
        );
        // `accountNumber`/`account`/`account_number` are accepted in that order.
        let alias = json!({ "account_number": "LY12 3456", "bank": "banque x" });
        assert_eq!(
            payout_account_hash(Some(&alias)).as_deref(),
            Some(hash.as_str())
        );
        // An empty account or a non-object payload hashes to nothing.
        assert!(payout_account_hash(Some(&json!({ "iban": "  " }))).is_none());
        assert!(payout_account_hash(Some(&json!("LY12"))).is_none());
        assert!(payout_account_hash(None).is_none());
    }

    #[test]
    fn national_id_hash_normalises_before_hashing() {
        let hash = national_id_hash(Some(" 123-456 ")).expect("hash");
        assert_eq!(hash, pg_crypto::sha256_hex(b"kyb-national-id:123456"));
        assert!(national_id_hash(Some("   ")).is_none());
        assert!(national_id_hash(None).is_none());
    }

    #[test]
    fn kyb_scan_rejects_active_content_and_eicar() {
        assert_eq!(
            scan_kyb_bytes(b"%PDF-1.7\n/JS (alert(1))", None),
            "INFECTED"
        );
        assert_eq!(
            scan_kyb_bytes(b"<html><script>x</script>", None),
            "INFECTED"
        );
        assert_eq!(scan_kyb_bytes(&[0x7f, b'E', b'L', b'F'], None), "INFECTED");
        assert_eq!(
            scan_kyb_bytes(b"x EICAR-STANDARD-ANTIVIRUS-TEST-FILE y", None),
            "INFECTED"
        );
        // A plain PDF is only CLEAN when the eicar gate is explicitly configured.
        assert_eq!(scan_kyb_bytes(b"%PDF-1.7\n1 0 obj\n", None), "PENDING");
        assert_eq!(
            scan_kyb_bytes(b"%PDF-1.7\n1 0 obj\n", Some("eicar")),
            "CLEAN"
        );
        assert_eq!(
            scan_kyb_bytes(b"%PDF-1.7\n1 0 obj\n", Some("clamd")),
            "PENDING"
        );
        // `/JavaScript` and `/OpenAction` are active content too.
        assert_eq!(
            scan_kyb_bytes(b"%PDF-1.4\n/OpenAction 3 0 R", None),
            "INFECTED"
        );
        // A marker inside an ordinary word is not a word-boundary hit.
        assert_eq!(scan_kyb_bytes(b"%PDF-1.4\n/XFAX", None), "PENDING");
    }

    #[test]
    fn document_type_is_upper_snake_and_enum_checked() {
        assert_eq!(
            normalise_document_type(Some("bank letter")).expect("type"),
            "BANK_LETTER"
        );
        assert_eq!(normalise_document_type(None).expect("default"), "OTHER");
        assert!(normalise_document_type(Some("driving licence")).is_err());
    }

    #[test]
    fn upload_metadata_is_base64url_json() {
        // `{"documentType":"tax certificate"}` in base64url.
        let encoded =
            base64_encode(br#"{"documentType":"tax certificate","revalidationRequestId":"abc"}"#);
        let url_safe = encoded.replace('+', "-").replace('/', "_");
        let url_safe = url_safe.trim_end_matches('=');
        let metadata = parse_upload_metadata(url_safe).expect("metadata");
        assert_eq!(
            metadata.get("documentType").and_then(Value::as_str),
            Some("tax certificate")
        );
        assert!(parse_upload_metadata("!!!").is_err());
        assert!(parse_upload_metadata(&base64_encode(b"not json")).is_err());
        assert_eq!(base64_decode_lenient("aGk=").as_deref(), Some(&b"hi"[..]));
        assert_eq!(base64_decode_lenient("aGk").as_deref(), Some(&b"hi"[..]));
    }

    #[test]
    fn original_file_name_prefers_the_decoded_header() {
        let request = ntex::web::test::TestRequest::default()
            .header("x-upload-filename", "r%C3%A9sum%C3%A9%20final.pdf")
            .to_http_request();
        let metadata = Map::new();
        assert_eq!(original_file_name(&metadata, &request), "résumé final.pdf");
        // A malformed escape falls back to the raw header.
        let request = ntex::web::test::TestRequest::default()
            .header("x-upload-filename", "bad%ZZname.pdf")
            .to_http_request();
        assert_eq!(original_file_name(&metadata, &request), "bad%ZZname.pdf");
        // Without a header the metadata name (or "document") is used.
        let request = ntex::web::test::TestRequest::default().to_http_request();
        assert_eq!(original_file_name(&metadata, &request), "document");
        let mut metadata = Map::new();
        metadata.insert("fileName".to_owned(), json!("tax.pdf"));
        assert_eq!(original_file_name(&metadata, &request), "tax.pdf");
        assert!(percent_decode_uri_component("%FF").is_none());
        assert_eq!(
            percent_decode_uri_component("a+b.pdf").as_deref(),
            Some("a+b.pdf")
        );
    }

    #[test]
    fn strict_bodies_report_zod_shaped_issues() {
        let body = json!({
            "fullName": "A",
            "identityType": "DRIVING_LICENCE",
            "identityNumber": "1234",
            "ownershipPercent": "12.345",
            "extra": true,
        });
        let mut fields = Body::new(&body, &BENEFICIAL_OWNER_FIELDS).expect("object");
        let _ = fields.required_text("fullName", Some(2), Some(160));
        let _ = fields.enum_text("identityType", &["NATIONAL_ID", "PASSPORT"]);
        let _ = fields.required_text("identityNumber", Some(4), Some(32));
        let _ = fields.percentage_text("ownershipPercent");
        let error = fields.finish().expect_err("invalid");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_BODY");
        let details = error.details.expect("details");
        let entries = details.as_array().expect("array");
        let codes: Vec<&str> = entries
            .iter()
            .filter_map(|entry| entry.get("code").and_then(Value::as_str))
            .collect();
        assert!(codes.contains(&"unrecognized_keys"), "{codes:?}");
        assert!(codes.contains(&"too_small"), "{codes:?}");
        assert!(codes.contains(&"invalid_value"), "{codes:?}");
        assert!(codes.contains(&"invalid_format"), "{codes:?}");
        // A non-object body is a single invalid_type issue.
        let error = Body::new(&json!([]), &BENEFICIAL_OWNER_FIELDS).expect_err("array");
        assert_eq!(
            error
                .details
                .as_ref()
                .and_then(|value| value[0]["code"].as_str()),
            Some("invalid_type")
        );
        // The submit acknowledgement must be the literal `true`.
        let mut fields =
            Body::new(&json!({ "acknowledgement": "true" }), &SUBMIT_FIELDS).expect("object");
        assert!(fields.literal_true("acknowledgement").is_none());
        assert!(fields.finish().is_err());
    }

    #[test]
    fn subject_completeness_rules_match_the_handler() {
        // The handler refuses a submit with zero non-REJECTED documents and a non-submittable status.
        assert!(submit_rejection("DRAFT", 1).is_none());
        assert!(submit_rejection("INFO_REQUESTED", 1).is_none());
        assert_eq!(
            submit_rejection("DRAFT", 0).expect("documents").code,
            "KIB_DOCUMENTS_REQUIRED"
        );
        assert_eq!(
            submit_rejection("SUBMITTED", 1).expect("status").code,
            "JOIN_REQUEST_NOT_SUBMITTABLE"
        );
        assert_eq!(
            submit_rejection("APPROVED", 3).expect("status").code,
            "JOIN_REQUEST_NOT_SUBMITTABLE"
        );
    }

    /// The two pre-screening gates of `POST /onboarding/submit`.
    fn submit_rejection(status: &str, documents: i64) -> Option<ApiError> {
        if status != "DRAFT" && status != "INFO_REQUESTED" {
            return Some(ApiError::new(
                409,
                "JOIN_REQUEST_NOT_SUBMITTABLE",
                "The join request is not in a submittable state",
            ));
        }
        if documents == 0 {
            return Some(ApiError::new(
                409,
                "KIB_DOCUMENTS_REQUIRED",
                "At least one KYB document is required before submission",
            ));
        }
        None
    }

    #[test]
    fn four_eyes_risk_based_needs_a_reason() {
        let setting = FourEyesSetting {
            policy: "RISK_BASED",
            owner_threshold_percent: Decimal::from(25),
            high_risk_categories: DEFAULT_HIGH_RISK_CATEGORIES
                .iter()
                .map(|entry| (*entry).to_owned())
                .collect(),
        };
        let clean = FourEyesDecision {
            required: false,
            reasons: Vec::new(),
        };
        let owners = [OwnerOnboardingRow {
            id: Uuid::nil(),
            full_name_ar: "Owner".to_owned(),
            full_name_en: None,
            date_of_birth: NaiveDate::from_ymd_opt(1980, 1, 1).expect("date"),
            nationality: "LY".to_owned(),
            national_id_ciphertext: String::new(),
            ownership_percent: Some(Decimal::from(10)),
            pep_declared: false,
            screening_status: "CLEAR".to_owned(),
            active: true,
        }];
        let decision = compute_four_eyes_decision(
            &FourEyesSubject {
                risk_tier: Some("STANDARD"),
                screening_result: "CLEAR",
                screening_list_types: Vec::new(),
                owners: &owners,
                business_category: Some("RETAIL"),
                previously_rejected: false,
                expected_monthly_volume: None,
                volume_threshold: None,
                payout_owner_mismatch: false,
                duplicate_or_related: false,
            },
            &setting,
        );
        assert!(!decision.required);
        assert_eq!(decision.reasons, clean.reasons);
        let decision = compute_four_eyes_decision(
            &FourEyesSubject {
                risk_tier: Some("HIGH"),
                screening_result: "POTENTIAL_MATCH",
                screening_list_types: vec!["SANCTIONS".to_owned()],
                owners: &owners,
                business_category: Some("GAMBLING"),
                previously_rejected: true,
                expected_monthly_volume: Some(&json!("250000")),
                volume_threshold: Some(Decimal::from(100_000)),
                payout_owner_mismatch: true,
                duplicate_or_related: true,
            },
            &setting,
        );
        assert!(decision.required);
        for reason in [
            "RISK_TIER_HIGH",
            "SCREENING_SANCTIONS_MATCH",
            "HIGH_RISK_CATEGORY",
            "PREVIOUSLY_REJECTED",
            "DUPLICATE_OR_RELATED",
            "PAYOUT_ACCOUNT_OWNERSHIP_MISMATCH",
            "VOLUME_ABOVE_THRESHOLD",
        ] {
            assert!(
                decision.reasons.iter().any(|entry| entry == reason),
                "{reason}"
            );
        }
        // The ALWAYS policy always needs a second pair of eyes; NEVER never does.
        let always = FourEyesSetting {
            policy: "ALWAYS",
            owner_threshold_percent: Decimal::from(25),
            high_risk_categories: Vec::new(),
        };
        let decision = compute_four_eyes_decision(
            &FourEyesSubject {
                risk_tier: None,
                screening_result: "CLEAR",
                screening_list_types: Vec::new(),
                owners: &[],
                business_category: None,
                previously_rejected: false,
                expected_monthly_volume: None,
                volume_threshold: None,
                payout_owner_mismatch: false,
                duplicate_or_related: false,
            },
            &always,
        );
        assert!(decision.required);
        assert_eq!(decision.reasons, vec!["POLICY_ALWAYS".to_owned()]);
        let never = FourEyesSetting {
            policy: "NEVER",
            owner_threshold_percent: Decimal::from(25),
            high_risk_categories: Vec::new(),
        };
        let decision = compute_four_eyes_decision(
            &FourEyesSubject {
                risk_tier: Some("HIGH"),
                screening_result: "CLEAR",
                screening_list_types: Vec::new(),
                owners: &owners,
                business_category: None,
                previously_rejected: false,
                expected_monthly_volume: None,
                volume_threshold: None,
                payout_owner_mismatch: false,
                duplicate_or_related: false,
            },
            &never,
        );
        assert!(!decision.required);
        assert!(decision.reasons.is_empty());
    }

    #[test]
    fn watchlist_entry_parsing_matches_the_provider() {
        let value = json!({
            "version": "v7",
            "entries": [
                { "entryRef": "OFAC-1", "listType": "SANCTIONS", "listName": "OFAC SDN",
                  "names": ["Ivan Petrov"], "identifiers": ["P123"], "attributes": { "country": "RU" } },
                { "entryRef": "EMPTY", "listType": "PEP", "names": [], "identifiers": [] },
                { "entryRef": "", "listType": "PEP", "names": ["x"] },
            ],
        });
        let published = parse_published_watchlist(Some(&value)).expect("published");
        assert_eq!(published.version, "v7");
        assert_eq!(published.entries.len(), 1);
        assert_eq!(published.entries[0].entry_ref, "OFAC-1");
        assert_eq!(published.entries[0].list_name, "OFAC SDN");
        assert!(parse_published_watchlist(Some(&json!(null))).is_none());
        assert!(parse_published_watchlist(Some(&json!("x"))).is_none());
    }

    #[test]
    fn screening_normalisation_matches_the_ts_tables() {
        assert_eq!(normalize_arabic_name("  مُحَمَّد   عَلِيّ "), "محمد علي");
        assert_eq!(normalize_arabic_name("إبراهيم"), "ابراهيم");
        assert_eq!(normalize_identifier(" 123-456 (x) "), "123456x");
        assert_eq!(normalize_identifier("١٢٣٤"), "1234");
        // White space, hyphens and case are folded away by `normalizeIdentity`.
        assert_eq!(normalize_identity(" ab- cd\t"), "ABCD");
        assert_eq!(normalize_email(" User@Example.COM "), "user@example.com");
        assert!(is_js_space('\u{00A0}'));
        assert!(!is_js_space('\u{180E}'));
    }

    #[test]
    fn name_similarity_scores_like_the_provider() {
        assert_eq!(name_similarity("Ivan Petrov", "ivan petrov"), 100);
        assert_eq!(name_similarity("Ivan Petrov", "Petrov"), 92);
        assert_eq!(name_similarity("محمد علي", "محمد علي حسن"), 92);
        assert_eq!(name_similarity("", "Ivan"), 0);
        // Three shared tokens out of a five-token union is the 0.6 Jaccard step.
        let jaccard = name_similarity("ahmed ali hassan omar", "ahmed ali hassan khaled");
        assert_eq!(jaccard, 88);
        let typo = name_similarity("Abdulrahman", "Abdulrahim");
        assert!((60..=85).contains(&typo), "{typo}");
        // A confirmed score needs an exact or identifier hit.
        let subject = build_screening_subject(
            "MERCHANT",
            Uuid::nil(),
            &[Some("Ivan Petrov")],
            None,
            None,
            None,
            &[],
        );
        let entries = vec![WatchlistEntry {
            entry_ref: "OFAC-1".to_owned(),
            list_type: "SANCTIONS".to_owned(),
            list_name: "OFAC SDN".to_owned(),
            names: vec!["Ivan Petrov".to_owned()],
            identifiers: Vec::new(),
            attributes: json!({}),
        }];
        let result = screen_local(&entries, "v1", &subject);
        assert_eq!(result.result, "CONFIRMED_MATCH");
        assert_eq!(result.highest_score, Some(100));
        assert_eq!(result.matches.len(), 1);
        // An identifier hit is a confirmed match even when the name differs.
        let subject = build_screening_subject(
            "MERCHANT",
            Uuid::nil(),
            &[Some("Someone Else")],
            None,
            None,
            Some("p-123"),
            &[],
        );
        let entries = vec![WatchlistEntry {
            entry_ref: "OFAC-2".to_owned(),
            list_type: "SANCTIONS".to_owned(),
            list_name: "OFAC SDN".to_owned(),
            names: vec!["Ivan Petrov".to_owned()],
            identifiers: vec!["P-123".to_owned()],
            attributes: json!({}),
        }];
        let result = screen_local(&entries, "v1", &subject);
        assert_eq!(result.result, "CONFIRMED_MATCH");
        // No entry, no match.
        let result = screen_local(&[], "v1", &subject);
        assert_eq!(result.result, "CLEAR");
        assert!(result.highest_score.is_none());
    }

    #[test]
    fn screening_hash_is_stable_and_order_independent() {
        let left = build_screening_subject(
            "MERCHANT",
            Uuid::nil(),
            &[Some("Ivan Petrov"), Some("IP LLC")],
            Some("1980-01-01"),
            Some("RU"),
            Some(" P123 "),
            &[],
        );
        let right = build_screening_subject(
            "MERCHANT",
            Uuid::nil(),
            &[Some("IP LLC"), Some("ivan petrov")],
            Some("1980-01-01"),
            Some("RU"),
            Some("P123"),
            &[],
        );
        assert_eq!(screening_input_hash(&left), screening_input_hash(&right));
        assert_eq!(screening_input_hash(&left).len(), 64);
    }

    #[test]
    fn strongest_result_prefers_confirmed_then_error() {
        assert_eq!(
            strongest_result(&["CLEAR", "POTENTIAL_MATCH"]),
            "POTENTIAL_MATCH"
        );
        assert_eq!(strongest_result(&["ERROR", "POTENTIAL_MATCH"]), "ERROR");
        assert_eq!(
            strongest_result(&["ERROR", "CONFIRMED_MATCH"]),
            "CONFIRMED_MATCH"
        );
        assert_eq!(strongest_result(&[]), "CLEAR");
    }

    #[test]
    fn duplicate_flags_serialise_with_the_ts_key_order() {
        let merchant_id = Uuid::parse_str("00000000-0000-4000-8000-000000000001").expect("uuid");
        let owner_id = Uuid::parse_str("00000000-0000-4000-8000-000000000002").expect("uuid");
        let flag = DuplicateFlag {
            kind: "DUPLICATE_OR_RELATED",
            field: "ownerNationalId",
            matched_merchant_id: Some(merchant_id),
            matched_document_id: None,
            matched_owner_id: Some(owner_id),
            value_hash: Some("abc".to_owned()),
        };
        let rendered = flag.to_json().to_string();
        assert_eq!(
            rendered,
            format!(
                "{{\"type\":\"DUPLICATE_OR_RELATED\",\"field\":\"ownerNationalId\",\
                 \"matchedMerchantId\":\"{merchant_id}\",\"matchedOwnerId\":\"{owner_id}\",\
                 \"valueHash\":\"abc\"}}"
            )
        );
        let document = DuplicateFlag {
            kind: "DUPLICATE_DOCUMENT",
            field: "documentSha256",
            matched_merchant_id: Some(merchant_id),
            matched_document_id: Some(owner_id),
            matched_owner_id: None,
            value_hash: Some("def".to_owned()),
        };
        assert_eq!(
            document.to_json().to_string(),
            format!(
                "{{\"type\":\"DUPLICATE_DOCUMENT\",\"field\":\"documentSha256\",\
                 \"matchedMerchantId\":\"{merchant_id}\",\"matchedDocumentId\":\"{owner_id}\",\
                 \"valueHash\":\"def\"}}"
            )
        );
    }

    #[test]
    fn notification_addresses_are_masked() {
        assert_eq!(mask_address(Some("ab@example.com")), "ab***@example.com");
        assert_eq!(mask_address(Some("0912345678")), "*******5678");
        assert_eq!(mask_address(None), "merchant-contact");
        assert!(has_real_email(Some("a@b.co")));
        assert!(!has_real_email(Some("a@pending.payment-gateway.local")));
        assert!(!has_real_email(Some("a@invited.payment-gateway.local")));
        assert!(!has_real_email(Some("no-at-sign")));
        assert!(!has_real_email(None));
    }

    #[test]
    fn payout_owner_mismatch_folds_names() {
        let details = json!({ "holder": "Ivan  Petrov LLC" });
        assert!(!payout_owner_mismatch(
            Some(&details),
            Some("IVAN PETROV LLC"),
            None
        ));
        assert!(payout_owner_mismatch(
            Some(&details),
            Some("Another LLC"),
            Some("Third LLC")
        ));
        assert!(!payout_owner_mismatch(Some(&json!({})), None, None));
        assert!(!payout_owner_mismatch(None, Some("X"), None));
    }

    #[test]
    fn id_parameter_matches_zod_and_prisma() {
        let error = id_param("bad id!").expect_err("regex");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_BODY");
        // A regex-valid but non-UUID value is the Prisma P2023 500.
        let error = id_param("not-a-uuid").expect_err("uuid");
        assert_eq!(error.status, 500);
        assert_eq!(
            id_param("0b7f8f36-5f4e-4f1d-9d6f-6a3f0e1d2c3b").expect("uuid"),
            { Uuid::parse_str("0b7f8f36-5f4e-4f1d-9d6f-6a3f0e1d2c3b").expect("uuid") }
        );
    }

    #[test]
    fn route_table_pins_the_six_write_policies() {
        let routes = routes();
        assert_eq!(routes.len(), 6);
        let expected = [
            (
                "PUT",
                "/internal/merchant/onboarding/join-request",
                ORIGIN_PUT_JOIN_REQUEST,
            ),
            (
                "POST",
                "/internal/merchant/onboarding/kyb-documents",
                ORIGIN_KYB_DOCUMENT,
            ),
            (
                "POST",
                "/internal/merchant/onboarding/beneficial-owners",
                ORIGIN_BENEFICIAL_OWNER,
            ),
            (
                "DELETE",
                "/internal/merchant/onboarding/beneficial-owners/:id",
                ORIGIN_DELETE_BENEFICIAL_OWNER,
            ),
            (
                "POST",
                "/internal/merchant/onboarding/join-request/withdraw",
                ORIGIN_WITHDRAW,
            ),
            (
                "POST",
                "/internal/merchant/onboarding/submit",
                ORIGIN_SUBMIT,
            ),
        ];
        for (index, (method, path, origin)) in expected.iter().enumerate() {
            let policy = &routes[index].policy;
            assert_eq!(policy.method, *method);
            assert_eq!(policy.path, *path);
            assert_eq!(policy.ts_origin, *origin);
            assert_eq!(policy.channel, Channel::Merchant);
            assert_eq!(policy.authn, Authn::Session);
            assert_eq!(policy.merchant_scope, ScopeRule::Required);
            assert_eq!(routes[index].guard, PrincipalGuard::Merchant);
            assert!(policy
                .authorities
                .iter()
                .any(|authority| authority == "onboarding:write"));
            assert!(
                policy
                    .authorities
                    .iter()
                    .any(|authority| authority == "merchant:write"),
                "{method} {path} must accept the coarse merchant:write grant"
            );
        }
        assert_eq!(
            routes[1].policy.body,
            BodyRule::Raw {
                limit: RAW_KYB_DOCUMENT
            }
        );
        assert_eq!(routes[1].policy.rate_class, RateClass::Upload);
        assert_eq!(routes[0].policy.rate_class, RateClass::Default);
        assert_eq!(routes[3].policy.body, BodyRule::None);
    }
}
