//! Merchant-channel read routes (P4-T02).
//!
//! Source of truth: `core-back/api/internal/merchant.ts` (registration order and handler bodies) and
//! `core-back/api/internal/merchantReportEngine.ts` (Studio reads). Every route below is a **GET**;
//! write routes stay 501 through the shell until P7.
//!
//! # Implemented (`GET`)
//!
//! | Path | TS origin |
//! | :--- | :--- |
//! | `/internal/merchant/auth/me` | `merchant.ts:1354` (public) |
//! | `/internal/merchant/options/:kind` | `merchant.ts:1403` |
//! | `/internal/merchant/onboarding/join-request` | `merchant.ts:1512` |
//! | `/internal/merchant/onboarding/kyb-revalidations` | `merchant.ts:1590` |
//! | `/internal/merchant/onboarding/beneficial-owners` | `merchant.ts:1855` |
//! | `/internal/merchant/wallets` | `merchant.ts:2031` |
//! | `/internal/merchant/wallets/:id` | `merchant.ts:2085` |
//! | `/internal/merchant/wallets/:id/balance` | `merchant.ts:2096` |
//! | `/internal/merchant/wallets/:id/statements` | `merchant.ts:2120` |
//! | `/internal/merchant/wallets/:id/statements/:month/export` | `merchant.ts:2148` |
//! | `/internal/merchant/applications` | `merchant.ts:2201` |
//! | `/internal/merchant/applications/:id` | `merchant.ts:2261` |
//! | `/internal/merchant/links` | `merchant.ts:2525` |
//! | `/internal/merchant/links/:id` | `merchant.ts:2579` |
//! | `/internal/merchant/links/:id/attempts` | `merchant.ts:2607` |
//! | `/internal/merchant/payments` | `merchant.ts:2627` |
//! | `/internal/merchant/disputes` | `merchant.ts:2667` |
//! | `/internal/merchant/disputes/:id` | `merchant.ts:2693` |
//! | `/internal/merchant/disputes/:id/attachments` | `merchant.ts:2771` |
//! | `/internal/merchant/disputes/:id/attachments/:attachmentId/content` | `merchant.ts:2852` |
//! | `/internal/merchant/cashouts` | `merchant.ts:2910` |
//! | `/internal/merchant/tokens` | `merchant.ts:3116` |
//! | `/internal/merchant/credential-sets` | `merchant.ts:3288` |
//! | `/internal/merchant/credential-sets/:id` | `merchant.ts:3442` |
//! | `/internal/merchant/users` | `merchant.ts:3512` |
//! | `/internal/merchant/pos/terminals` | `merchant.ts:3712` |
//! | `/internal/merchant/pos/terminals/:id` | `merchant.ts:3759` |
//! | `/internal/merchant/stats/overview` | `merchant.ts:3918` |
//! | `/internal/merchant/external/links/:key` | `merchant.ts:4124` |
//! | `/internal/merchant/external/payments/:reference` | `merchant.ts:4162` |
//! | `/internal/merchant/webhooks/event-types` | `merchant.ts:4218` |
//! | `/internal/merchant/webhooks/endpoints` | `merchant.ts:4227` |
//! | `/internal/merchant/webhooks/deliveries` | `merchant.ts:4275` |
//! | `/internal/merchant/report-engine/studio/specs` | `merchantReportEngine.ts:1405` |
//! | `/internal/merchant/report-engine/studio/specs/:id` | `merchantReportEngine.ts:1507` |
//! | `/internal/merchant/report-engine/studio/needs-migration` | `merchantReportEngine.ts:1434` |
//! | `/internal/merchant/report-engine/studio/usage` | `merchantReportEngine.ts:1680` |
//! | `/internal/merchant/report-engine/studio/chrome` | `merchantReportEngine.ts:770` |
//! | `/internal/merchant/report-engine/studio/chrome/:id` | `merchantReportEngine.ts:886` |
//! | `/internal/merchant/report-engine/studio/chrome/needs-migration` | `merchantReportEngine.ts:824` |
//! | `/internal/merchant/report-engine/catalog` | `merchantReportEngine.ts:576` |
//! | `/internal/merchant/report-engine/autocomplete/:sourceKey` | `merchantReportEngine.ts:735` |
//! | `/internal/merchant/report-engine/studio/transcript` | `merchantReportEngine.ts:1161` |
//! | `/internal/merchant/report-engine/studio/chrome/transcript` | `merchantReportEngine.ts:808` |
//! | `/internal/merchant/report-engine/studio/specs/:id/migration-prompt` | `merchantReportEngine.ts:1470` |
//! | `/internal/merchant/report-engine/studio/chrome/:id/migration-prompt` | `merchantReportEngine.ts:1120` |
//!
//! `GET /internal/merchant/health` is mounted by the P3 shell (`routes/mod.rs`).
//!
//! # Not implemented in P4-T02 (still 501) and why
//!
//! - `GET /internal/merchant/auth/google/callback` (`merchant.ts:1165`): the OAuth code exchange,
//!   ticket, cookie/session write and redirect are the P7-T02 authentication write path.
//! - `GET /internal/merchant/pos/screens/:screenCode/stream` (`merchant.ts:3826`): Server-Sent Events
//!   with realtime fan-out and a 15-minute deadline are P5-T08 (SSE), not a request/response read.
//!
//! # Deliberate P4 simplifications and known deviations
//!
//! - Reads use `state.pools.main` (the primary). Replica routing lands in P3-T02.
//! - `?merchantId=` and every other tenant id in the query are ignored: the merchant predicate is
//!   always the authenticated principal's merchant.
//! - Path ids must parse as UUIDs; a malformed id answers the route's 404 instead of the TS 500 that
//!   Prisma raises for an invalid `uuid` bind.
//! - Query scalars take the first value of a repeated key; Express turns repeats into an array and
//!   most TS handlers then treat the parameter as absent.
//! - `GET /disputes` maps the (non-existent) Prisma field `disputeRef` to `external_dispute_ref` in
//!   the search/sort; TS raises a 500 for `?search=`/`?sortKey=disputeRef`.
//! - `GET /stats/overview` counts zero pending cash-outs when the merchant has no wallet in the
//!   requested currency; TS binds the literal `"__none__"` to a `uuid` column and fails.
//! - Merchant report chrome views return `assetDataUrls: {}`: the asset bundle bytes live in the
//!   object-storage SDK, which the request state does not wire for Studio assets yet. The chrome
//!   `spec` is the stored JSON rather than the zod-parsed object, and the chrome compatibility schema
//!   check is structural (`chrome` object present) instead of the full schema.
//! - The authoring transcripts are the released SDK artefacts committed beside this module (the
//!   request timestamp is substituted); the catalog/autocomplete/migration routes use the same
//!   allow-list, tier and chrome-dependency rules as the TS host.
//! - `GET /auth/me` reads the shared communication configuration, so an SMTP password, SMS webhook
//!   secret or Google client secret that exists only encrypted still counts as configured (the
//!   maintenance banner and the login gate agree).
//! - The Studio reads implemented here are exactly those that do not execute a spec; execution,
//!   verification and preview are write/POST paths in P8.

#![forbid(unsafe_code)]

pub mod account;
pub mod account_writes;
pub mod auth_writes;
pub mod commerce;
pub mod commerce_writes;
pub mod object_storage;
pub mod onboarding_writes;
pub mod pos_stream;
pub mod report_catalog;
pub mod report_engine;
pub mod report_writes;
pub mod tenant;
pub mod wallets;

#[cfg(test)]
mod scope_guard;

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use ntex::web::HttpRequest;
use pg_db::list_query::{CursorValue, KeysetPlan};
use pg_domain_auth::authorities::{
    has_authority, API_TOKEN_SCOPE_CATALOGUE, MERCHANT_AUTHORITY_CATALOGUE,
};
use pg_domain_auth::{MerchantPrincipal, Principal, PrincipalKind};
use rust_decimal::Decimal;
use serde_json::{Map, Value};
use sqlx::postgres::PgRow;
use sqlx::{Postgres, Row};
use uuid::Uuid;

use pg_http::ApiError;

use super::common::database_error;
use super::MountedRoute;

/// The union of every authority a merchant principal can hold (sessions and API tokens).
pub const CANDIDATE_AUTHORITIES: [&str; 17] = MERCHANT_AUTHORITY_CATALOGUE;
/// The scopes an API token may carry (`API_TOKEN_SCOPE_CATALOGUE`).
pub const CANDIDATE_TOKEN_SCOPES: [&str; 3] = API_TOKEN_SCOPE_CATALOGUE;

/// Routes owned by this module (and its submodules).
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    let mut routes = Vec::new();
    routes.extend(wallets::routes());
    routes.extend(commerce::routes());
    routes.extend(account::routes());
    routes.extend(report_engine::routes());
    routes.extend(report_catalog::routes());
    routes.extend(auth_writes::routes());
    routes.extend(onboarding_writes::routes());
    routes.extend(commerce_writes::routes());
    routes.extend(account_writes::routes());
    routes.extend(pos_stream::routes());
    routes.extend(report_writes::routes());
    routes
}

// ---------------------------------------------------------------------------------------------
// Authority and scope helpers
// ---------------------------------------------------------------------------------------------

/// The policy authority list for a TS `assertMerchantAuthority(principal, required)` call.
///
/// `Policy::authorities` matches the **raw** stored strings with OR semantics, while the TS check
/// uses `effectiveMerchantAuthorities` (coarse grants imply fine-grained ones; a `MERCHANT_ADMIN`
/// with `merchant:write` also holds the privileged set). The policy must not reject a principal the
/// handler would accept, so it lists every raw authority that can *effectively* grant one of
/// `required`, for either merchant role or an API token. The handler then applies the exact,
/// role-aware check, which also rejects the raw authority when its implication does not apply.
#[must_use]
pub fn policy_authorities(required: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = required.iter().map(|value| (*value).to_owned()).collect();
    let mut candidates: BTreeSet<&str> = CANDIDATE_AUTHORITIES.iter().copied().collect();
    candidates.extend(CANDIDATE_TOKEN_SCOPES.iter().copied());
    for candidate in candidates {
        if out.iter().any(|held| held == candidate) {
            continue;
        }
        let raw = vec![candidate.to_owned()];
        let admin = MerchantPrincipal::session("MERCHANT_ADMIN", raw.clone());
        let staff = MerchantPrincipal::session("MERCHANT_STAFF", raw.clone());
        let token = MerchantPrincipal::api_token(raw);
        if has_authority(&admin, required)
            || has_authority(&staff, required)
            || has_authority(&token, required)
        {
            out.push(candidate.to_owned());
        }
    }
    out
}

/// `assertMerchantAuthority`: deny by default, OR semantics, role-aware implications.
pub fn assert_merchant_authority(principal: &Principal, required: &[&str]) -> Result<(), ApiError> {
    principal
        .require_merchant_authority(required)
        .map_err(crate::auth::api_error)
}

/// A merchant SESSION principal for the non-`/external/` routes.
///
/// TS mounts `requireMerchantPrincipal` and then refuses an API token on every path outside
/// `/external/` with `403 API_TOKEN_SCOPE_VIOLATION`. The order matches the TS middleware chain:
/// the principal guard answers first (an unbound token is `MERCHANT_SCOPE_REQUIRED`), and only
/// then is a bound token refused as out of channel.
pub fn require_merchant_session(
    principal: Option<&Principal>,
) -> Result<(&Principal, Uuid), ApiError> {
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    let merchant_id = principal_merchant_id(principal)?;
    if principal.kind == PrincipalKind::ApiToken {
        return Err(ApiError::new(
            403,
            "API_TOKEN_SCOPE_VIOLATION",
            "API access tokens can only call the external API",
        ));
    }
    Ok((principal, merchant_id))
}

/// A merchant principal of either kind (`/external/*` and `/auth/me`).
pub fn require_merchant_principal(
    principal: Option<&Principal>,
) -> Result<(&Principal, Uuid), ApiError> {
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    Ok((principal, principal_merchant_id(principal)?))
}

/// `merchantIdOf`: the merchant the principal is bound to, never a query value.
///
/// S-SEC-02: the refusal codes are the ones the TypeScript helper uses after the channel guard —
/// `403 MERCHANT_SCOPE_REQUIRED` for a merchant-shaped principal without a binding and
/// `403 MERCHANT_PRINCIPAL_REQUIRED` for a staff session. The dispatcher's `ScopeRule::Required`
/// check runs first for every mounted merchant route, so this is the same decision stated once
/// more in the handler (and the only check for a handler reached without a policy).
pub fn principal_merchant_id(principal: &Principal) -> Result<Uuid, ApiError> {
    let raw = super::common::require_merchant_scope(Some(principal))?;
    Uuid::parse_str(raw).map_err(|_| {
        ApiError::new(
            403,
            "MERCHANT_SCOPE_REQUIRED",
            "A merchant principal must be bound to a merchant",
        )
    })
}

/// S-SEC-02: a resource loaded by id must belong to the caller's merchant.
///
/// Every merchant query already carries the tenant predicate
/// (`WHERE id = $1 AND merchant_id = $2`, or through the owning application). This is the explicit
/// second comparison for a handler that holds the resource (or its storage object) and would
/// otherwise trust the SQL alone; a mismatch is `403 MERCHANT_SCOPE_VIOLATION`, like the resource
/// id form of `requireMerchantScope`.
pub fn require_resource_merchant(
    merchant_id: Uuid,
    resource_merchant_id: Option<Uuid>,
) -> Result<(), ApiError> {
    if resource_merchant_id == Some(merchant_id) {
        return Ok(());
    }
    Err(ApiError::new(
        403,
        "MERCHANT_SCOPE_VIOLATION",
        "The principal is not bound to this merchant",
    ))
}

/// The applications the principal may touch (`app_scope_ids` for sessions, the issued application
/// for an API token); `None` means the whole merchant.
#[must_use]
pub fn application_scope(principal: &Principal) -> Option<Vec<Uuid>> {
    if principal.kind == PrincipalKind::ApiToken {
        return principal
            .application_id
            .as_deref()
            .and_then(|raw| Uuid::parse_str(raw).ok())
            .map(|id| vec![id]);
    }
    if principal.app_scope_ids.is_empty() {
        None
    } else {
        Some(
            principal
                .app_scope_ids
                .iter()
                .filter_map(|raw| Uuid::parse_str(raw).ok())
                .collect(),
        )
    }
}

/// `assertApplicationInScope`: 403 when a scoped principal addresses another application.
pub fn assert_application_in_scope(
    scope: Option<&[Uuid]>,
    application_id: Option<Uuid>,
) -> Result<(), ApiError> {
    if let Some(scope) = scope {
        if !application_id.is_some_and(|id| scope.contains(&id)) {
            return Err(ApiError::new(
                403,
                "APP_SCOPE_VIOLATION",
                "The principal is restricted to specific applications and this one is not among them",
            ));
        }
    }
    Ok(())
}

/// A UUID path segment, or the route's 404 for a malformed id.
pub fn path_uuid(
    request: &HttpRequest,
    index: usize,
    code: &str,
    message: &str,
) -> Result<Uuid, ApiError> {
    let raw = path_segment(request, index).ok_or_else(|| ApiError::new(404, code, message))?;
    Uuid::parse_str(raw).map_err(|_| ApiError::new(404, code, message))
}

/// The raw path segment at `index` (0 is the empty string before the leading `/`).
#[must_use]
pub fn path_segment(request: &HttpRequest, index: usize) -> Option<&str> {
    request.path().split('/').nth(index)
}

/// The last path segment (a key, a reference, a month).
#[must_use]
pub fn last_segment(request: &HttpRequest) -> Option<&str> {
    request
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|segment| !segment.is_empty())
}

/// The raw query map with repeated keys as arrays (Express `req.query` shape).
#[must_use]
pub fn query_map(request: &HttpRequest) -> Map<String, Value> {
    let mut map: Map<String, Value> = Map::new();
    for (key, value) in url::form_urlencoded::parse(request.query_string().as_bytes()) {
        let key = key.into_owned();
        let value = Value::String(value.into_owned());
        match map.get_mut(&key) {
            None => {
                map.insert(key, value);
            }
            Some(existing) => {
                if let Value::Array(entries) = existing {
                    entries.push(value);
                } else {
                    let first = std::mem::replace(existing, Value::Null);
                    *existing = Value::Array(vec![first, value]);
                }
            }
        }
    }
    map
}

/// The first scalar value of a query key (`asString` in `listQuery.ts` trims it; scalar readers in
/// the handlers do not, so this does not either).
#[must_use]
pub fn query_scalar(request: &HttpRequest, key: &str) -> Option<String> {
    match query_map(request).get(key) {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Array(entries)) => entries.first().and_then(|entry| match entry {
            Value::String(text) => Some(text.clone()),
            _ => None,
        }),
        _ => None,
    }
}

/// `Promise`-free `Math.min(MAX, Math.max(1, Number(raw ?? fallback) || fallback))`.
#[must_use]
pub fn positive_int(raw: Option<&str>, fallback: u32, max: u32) -> u32 {
    let parsed = raw
        .map(str::trim)
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value != 0.0)
        .map(|value| value.trunc() as i64)
        .unwrap_or(i64::from(fallback));
    parsed.clamp(1, i64::from(max)) as u32
}

/// Add a synthetic equality filter to a `pg_db` list query. The key is prefixed so a client cannot
/// collide with it; the value always comes from the server.
pub fn set_filter(map: &mut Map<String, Value>, key: &str, value: impl Into<String>) {
    map.insert(format!("__{key}"), Value::String(value.into()));
}

/// Add a synthetic `IN` filter (`pg_db` splits the value on commas).
pub fn set_in_filter(map: &mut Map<String, Value>, key: &str, values: &[Uuid]) {
    if values.is_empty() {
        return;
    }
    map.insert(
        format!("__{key}"),
        Value::String(
            values
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(","),
        ),
    );
}

/// The `IN` list for a handful of enum strings.
pub fn set_in_list(map: &mut Map<String, Value>, key: &str, values: &[&str]) {
    if values.is_empty() {
        return;
    }
    map.insert(format!("__{key}"), Value::String(values.join(",")));
}

// ---------------------------------------------------------------------------------------------
// Row serialisation
// ---------------------------------------------------------------------------------------------

/// How a selected column is rendered in the JSON body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Uuid,
    /// `timestamp(3)` without time zone holding UTC.
    Timestamp,
    /// `timestamptz(3)`.
    Timestamptz,
    /// `date`.
    DateOnly,
    /// Prisma `Decimal` inside `JSON.stringify` (decimal.js `toString()`).
    Decimal,
    /// `toFixed(4)` (handler-level money fields).
    Money4,
    Bool,
    Int,
    /// BigInt rendered as a string (`sizeBytes.toString()`).
    BigIntText,
    Json,
    TextArray,
}

/// One selected column and the JSON key it becomes (Prisma model field order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub column: &'static str,
    pub key: &'static str,
    pub kind: FieldKind,
}

/// Build a [`Field`] (a short constructor keeps the field tables readable).
#[must_use]
pub const fn f(column: &'static str, key: &'static str, kind: FieldKind) -> Field {
    Field { column, key, kind }
}

fn get_opt<'r, T>(row: &'r PgRow, column: &str) -> Result<Option<T>, ApiError>
where
    T: sqlx::Decode<'r, Postgres> + sqlx::Type<Postgres>,
{
    row.try_get::<Option<T>, _>(column).map_err(database_error)
}

/// `Date#toISOString()` from a `timestamp(3)` UTC column.
#[must_use]
pub fn iso_timestamp(value: Option<NaiveDateTime>) -> Value {
    value.map_or(Value::Null, |value| {
        Value::String(pg_types::JsDate(value.and_utc()).to_iso_string())
    })
}

/// `Date#toISOString()` from a `timestamptz(3)` column.
#[must_use]
pub fn iso_timestamptz(value: Option<DateTime<Utc>>) -> Value {
    value.map_or(Value::Null, |value| {
        Value::String(pg_types::JsDate(value).to_iso_string())
    })
}

/// `Date#toISOString()` from a `date` column (midnight UTC).
#[must_use]
pub fn iso_date(value: Option<NaiveDate>) -> Value {
    value.map_or(Value::Null, |value| {
        let midnight = value.and_hms_opt(0, 0, 0).unwrap_or_else(|| {
            NaiveDate::from_ymd_opt(1970, 1, 1)
                .unwrap_or_default()
                .and_hms_opt(0, 0, 0)
                .unwrap_or_default()
        });
        Value::String(pg_types::JsDate(midnight.and_utc()).to_iso_string())
    })
}

/// Render one selected row as a JSON object with Prisma field names and JS value shapes.
pub fn row_json(row: &PgRow, fields: &[Field]) -> Result<Value, ApiError> {
    let mut map = Map::new();
    for field in fields {
        let value = match field.kind {
            FieldKind::Text => {
                get_opt::<String>(row, field.column)?.map_or(Value::Null, Value::String)
            }
            FieldKind::Uuid => get_opt::<Uuid>(row, field.column)?
                .map_or(Value::Null, |value| Value::String(value.to_string())),
            FieldKind::Timestamp => iso_timestamp(get_opt::<NaiveDateTime>(row, field.column)?),
            FieldKind::Timestamptz => iso_timestamptz(get_opt::<DateTime<Utc>>(row, field.column)?),
            FieldKind::DateOnly => iso_date(get_opt::<NaiveDate>(row, field.column)?),
            FieldKind::Decimal => get_opt::<Decimal>(row, field.column)?
                .map_or(Value::Null, |value| {
                    Value::String(pg_types::DecimalJs(value).to_decimal_js_string())
                }),
            FieldKind::Money4 => get_opt::<Decimal>(row, field.column)?
                .map_or(Value::Null, |value| {
                    Value::String(pg_types::Money4(value).to_fixed_4())
                }),
            FieldKind::Bool => get_opt::<bool>(row, field.column)?.map_or(Value::Null, Value::Bool),
            FieldKind::Int => get_opt::<i32>(row, field.column)?.map_or(Value::Null, Value::from),
            FieldKind::BigIntText => get_opt::<i64>(row, field.column)?
                .map_or(Value::Null, |value| Value::String(value.to_string())),
            FieldKind::Json => get_opt::<Value>(row, field.column)?
                .map(|value| pg_types::js_object_order(&value))
                .unwrap_or(Value::Null),
            FieldKind::TextArray => get_opt::<Vec<String>>(row, field.column)?
                .map_or(Value::Null, |values| {
                    Value::Array(values.into_iter().map(Value::String).collect())
                }),
        };
        map.insert(field.key.to_owned(), value);
    }
    Ok(Value::Object(map))
}

/// Render selected rows.
pub fn rows_json(rows: &[PgRow], fields: &[Field]) -> Result<Vec<Value>, ApiError> {
    rows.iter().map(|row| row_json(row, fields)).collect()
}

/// One ORDER BY term and the selected column that carries its value (for `nextCursor`).
#[derive(Debug, Clone, Copy)]
pub struct CursorColumn {
    pub path: &'static str,
    pub column: &'static str,
    pub kind: FieldKind,
}

/// Build the cursor source rows for [`pg_db::list_query::list_response`].
pub fn cursor_rows(
    keyset: Option<&KeysetPlan>,
    rows: &[PgRow],
    columns: &[CursorColumn],
) -> Result<Vec<Vec<CursorValue>>, ApiError> {
    let Some(keyset) = keyset else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut values = Vec::with_capacity(keyset.fields.len());
        for field in &keyset.fields {
            let Some(column) = columns.iter().find(|column| column.path == field.path) else {
                return Ok(Vec::new());
            };
            values.push(cursor_value(row, column)?);
        }
        out.push(values);
    }
    Ok(out)
}

fn cursor_value(row: &PgRow, column: &CursorColumn) -> Result<CursorValue, ApiError> {
    Ok(match column.kind {
        FieldKind::Text | FieldKind::Uuid => CursorValue::Text(match column.kind {
            FieldKind::Text => get_opt::<String>(row, column.column)?.unwrap_or_default(),
            _ => get_opt::<Uuid>(row, column.column)?
                .map(|value| value.to_string())
                .unwrap_or_default(),
        }),
        FieldKind::Timestamp => {
            let value = get_opt::<NaiveDateTime>(row, column.column)?;
            CursorValue::Date(
                value
                    .map(|value| pg_types::JsDate(value.and_utc()).to_iso_string())
                    .unwrap_or_default(),
            )
        }
        FieldKind::Decimal => CursorValue::Numeric(
            get_opt::<Decimal>(row, column.column)?
                .map(|value| pg_types::DecimalJs(value).to_decimal_js_string())
                .unwrap_or_default(),
        ),
        FieldKind::Bool => CursorValue::Bool(get_opt::<bool>(row, column.column)?.unwrap_or(false)),
        FieldKind::Int => CursorValue::Number(f64::from(
            get_opt::<i32>(row, column.column)?.unwrap_or_default(),
        )),
        _ => return Ok(CursorValue::Text(String::new())),
    })
}

/// A `Field` table for the columns of one SELECT reused by several handlers.
pub type Fields = &'static [Field];

/// The BTreeMap form of a JSON object (some helpers need deterministic iteration).
pub fn json_map(value: &Value) -> BTreeMap<String, Value> {
    match value {
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        _ => BTreeMap::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// Shared row field tables
// ---------------------------------------------------------------------------------------------

/// `merchantAttemptListSelect` (`merchant.ts:680`): the merchant-safe attempt columns.
pub const ATTEMPT_FIELDS: Fields = &[
    f("id", "id", FieldKind::Uuid),
    f("created_at", "createdAt", FieldKind::Timestamp),
    f("updated_at", "updatedAt", FieldKind::Timestamp),
    f("reference", "reference", FieldKind::Text),
    f("link_id", "linkId", FieldKind::Uuid),
    f("application_id", "applicationId", FieldKind::Uuid),
    f("merchant_id", "merchantId", FieldKind::Uuid),
    f("rail_id", "railId", FieldKind::Uuid),
    f("route_id", "routeId", FieldKind::Uuid),
    f("env", "env", FieldKind::Text),
    f("mode", "mode", FieldKind::Text),
    f("sub_mode", "subMode", FieldKind::Text),
    f("status", "status", FieldKind::Text),
    f("substatus", "substatus", FieldKind::Text),
    f("gateway_reference", "gatewayReference", FieldKind::Text),
    f("provider_reference", "providerReference", FieldKind::Text),
    f("network_reference", "networkReference", FieldKind::Text),
    f("requested_amount", "requestedAmount", FieldKind::Decimal),
    f("surcharge_amount", "surchargeAmount", FieldKind::Decimal),
    f(
        "total_charged_amount",
        "totalChargedAmount",
        FieldKind::Decimal,
    ),
    f("settled_amount", "settledAmount", FieldKind::Decimal),
    f(
        "platform_commission_amount",
        "platformCommissionAmount",
        FieldKind::Decimal,
    ),
    f(
        "net_merchant_amount",
        "netMerchantAmount",
        FieldKind::Decimal,
    ),
    f("fee_bearer", "feeBearer", FieldKind::Text),
    f("settlement_target", "settlementTarget", FieldKind::Text),
    f("currency", "currency", FieldKind::Text),
    f("expires_at", "expiresAt", FieldKind::Timestamp),
    f("terminal_at", "terminalAt", FieldKind::Timestamp),
];

/// The projection that yields [`ATTEMPT_FIELDS`] in order (`pa` alias).
pub const ATTEMPT_COLUMNS: &str = "pa.id, pa.created_at, pa.updated_at, pa.reference, pa.link_id, \
     pa.application_id, pa.merchant_id, pa.rail_id, pa.route_id, pa.env::text AS env, pa.mode, \
     pa.sub_mode, pa.status::text AS status, pa.substatus, pa.gateway_reference, \
     pa.provider_reference, pa.network_reference, pa.requested_amount, pa.surcharge_amount, \
     pa.total_charged_amount, pa.settled_amount, pa.platform_commission_amount, \
     pa.net_merchant_amount, pa.fee_bearer::text AS fee_bearer, \
     pa.settlement_target::text AS settlement_target, pa.currency, pa.expires_at, pa.terminal_at";

/// The attempt cursor columns.
pub const ATTEMPT_CURSORS: &[CursorColumn] = &[
    CursorColumn {
        path: "createdAt",
        column: "created_at",
        kind: FieldKind::Timestamp,
    },
    CursorColumn {
        path: "id",
        column: "id",
        kind: FieldKind::Uuid,
    },
    CursorColumn {
        path: "reference",
        column: "reference",
        kind: FieldKind::Text,
    },
    CursorColumn {
        path: "totalChargedAmount",
        column: "total_charged_amount",
        kind: FieldKind::Decimal,
    },
    CursorColumn {
        path: "status",
        column: "status",
        kind: FieldKind::Text,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn principal(role: &str, authorities: &[&str], kind: PrincipalKind) -> Principal {
        let raw = pg_domain_auth::generate_api_token(pg_domain_auth::ExecutionPlane::Live);
        let token = pg_domain_auth::ApiToken::parse(&raw).expect("valid generated token");
        let mut principal = Principal::from_api_token(
            &token,
            "token-id",
            Some("00000000-0000-4000-8000-000000000001".to_owned()),
            Some("00000000-0000-4000-8000-000000000002".to_owned()),
            authorities
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        );
        principal.kind = kind;
        principal.role = Some(role.to_owned());
        principal
    }

    #[test]
    fn coarse_grants_satisfy_the_fine_grained_policy() {
        // `merchant:write` implies payment:read, link:read and report_engine:run.
        let write = principal(
            "MERCHANT_STAFF",
            &["merchant:write"],
            PrincipalKind::Session,
        );
        assert_merchant_authority(&write, &["payment:read"]).expect("implied payment:read");
        assert_merchant_authority(&write, &["link:read"]).expect("implied link:read");
        assert_merchant_authority(&write, &["report_engine:run"]).expect("implied run");
        // ... but only a MERCHANT_ADMIN gets the authoring and privileged authorities.
        assert!(assert_merchant_authority(&write, &["report_engine:author"]).is_err());
        assert!(assert_merchant_authority(&write, &["user:manage"]).is_err());
        let admin = principal(
            "MERCHANT_ADMIN",
            &["merchant:write"],
            PrincipalKind::Session,
        );
        assert_merchant_authority(&admin, &["report_engine:author"]).expect("admin author");
        assert_merchant_authority(&admin, &["token:manage"]).expect("admin token");
    }

    #[test]
    fn read_grants_cover_the_read_routes() {
        let read = principal("MERCHANT_STAFF", &["merchant:read"], PrincipalKind::Session);
        assert_merchant_authority(&read, &["payment:read"]).expect("implied payment:read");
        assert_merchant_authority(&read, &["cashout:read"]).expect("implied cashout:read");
        assert_merchant_authority(&read, &["report_engine:run"]).expect("implied run");
        assert!(assert_merchant_authority(&read, &["dispute:respond"]).is_err());
        assert!(assert_merchant_authority(&read, &["onboarding:write"]).is_err());
    }

    #[test]
    fn api_tokens_hold_exactly_their_scopes() {
        let token = principal("MERCHANT_API", &["link:write"], PrincipalKind::ApiToken);
        assert_merchant_authority(&token, &["link:read"]).expect("link:write implies link:read");
        assert!(assert_merchant_authority(&token, &["payment:read"]).is_err());
        let token = principal("MERCHANT_API", &["payment:read"], PrincipalKind::ApiToken);
        assert_merchant_authority(&token, &["payment:read"]).expect("scope");
    }

    #[test]
    fn policy_lists_every_raw_authority_that_can_pass() {
        let payment = policy_authorities(&["payment:read"]);
        for raw in [
            "payment:read",
            "merchant:read",
            "merchant:write",
            "link:write",
        ] {
            assert!(payment.iter().any(|value| value == raw), "{raw} missing");
        }
        let author = policy_authorities(&["report_engine:author"]);
        assert!(author.iter().any(|value| value == "merchant:write"));
        assert!(!author.iter().any(|value| value == "merchant:read"));
        let cashout = policy_authorities(&["cashout:read", "cashout:request"]);
        assert!(cashout.iter().any(|value| value == "merchant:read"));
        assert!(cashout.iter().any(|value| value == "cashout:request"));
    }

    #[test]
    fn merchant_scope_rejects_a_principal_without_a_merchant() {
        // A merchant SESSION that is not bound to a merchant cannot name one.
        let mut session = principal("MERCHANT_STAFF", &["merchant:read"], PrincipalKind::Session);
        session.merchant_id = None;
        let error = require_merchant_session(Some(&session)).expect_err("no merchant");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "MERCHANT_SCOPE_REQUIRED");
        // A staff session is on the wrong channel, not an unbound merchant.
        let mut staff = principal("COMPLIANCE", &["merchant:read"], PrincipalKind::Session);
        staff.merchant_id = None;
        assert_eq!(
            require_merchant_session(Some(&staff))
                .expect_err("staff")
                .code,
            "MERCHANT_PRINCIPAL_REQUIRED"
        );
        assert_eq!(
            require_merchant_principal(Some(&staff))
                .expect_err("staff")
                .code,
            "MERCHANT_PRINCIPAL_REQUIRED"
        );
        // An API token never reaches a non-external route (the TS middleware runs before the handler).
        let mut token = principal("MERCHANT_API", &["payment:read"], PrincipalKind::ApiToken);
        token.merchant_id = Some("00000000-0000-4000-8000-000000000001".to_owned());
        let error = require_merchant_session(Some(&token)).expect_err("token on a session route");
        assert_eq!(error.code, "API_TOKEN_SCOPE_VIOLATION");
        require_merchant_principal(Some(&token)).expect("the external API accepts tokens");
        // An API token with no merchant cannot be scoped to one either.
        token.merchant_id = None;
        assert_eq!(
            principal_merchant_id(&token)
                .expect_err("unbound token")
                .code,
            "MERCHANT_SCOPE_REQUIRED"
        );
        // The handler keeps the TS middleware order: the principal guard answers before the
        // API-token gate, so an unbound token is a scope error, not an out-of-channel error.
        assert_eq!(
            require_merchant_session(Some(&token))
                .expect_err("unbound token")
                .code,
            "MERCHANT_SCOPE_REQUIRED"
        );
    }

    #[test]
    fn a_resource_of_another_merchant_is_refused() {
        let own = Uuid::parse_str("00000000-0000-4000-8000-000000000001").expect("uuid");
        let other = Uuid::parse_str("00000000-0000-4000-8000-000000000002").expect("uuid");
        assert!(require_resource_merchant(own, Some(own)).is_ok());
        let error = require_resource_merchant(own, Some(other)).expect_err("another merchant");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "MERCHANT_SCOPE_VIOLATION");
        assert_eq!(
            require_resource_merchant(own, None)
                .expect_err("unowned")
                .code,
            "MERCHANT_SCOPE_VIOLATION"
        );
    }

    #[test]
    fn application_scope_is_empty_for_unrestricted_users() {
        let mut session = principal("MERCHANT_STAFF", &["merchant:read"], PrincipalKind::Session);
        session.app_scope_ids = Vec::new();
        assert!(application_scope(&session).is_none());
        session.app_scope_ids = vec!["00000000-0000-4000-8000-000000000002".to_owned()];
        let scope = application_scope(&session).expect("restricted");
        assert_eq!(scope.len(), 1);
        assert!(assert_application_in_scope(Some(&scope), Some(scope[0])).is_ok());
        assert_eq!(
            assert_application_in_scope(Some(&scope), None)
                .expect_err("outside")
                .code,
            "APP_SCOPE_VIOLATION"
        );
    }

    #[test]
    fn positive_int_matches_the_js_expression() {
        assert_eq!(positive_int(None, 50, 100), 50);
        assert_eq!(positive_int(Some("0"), 50, 100), 50);
        assert_eq!(positive_int(Some("abc"), 50, 100), 50);
        assert_eq!(positive_int(Some("500"), 50, 100), 100);
        assert_eq!(positive_int(Some("3.9"), 50, 100), 3);
        assert_eq!(positive_int(Some("-2"), 50, 100), 1);
    }

    #[test]
    fn query_scalar_reads_the_first_repeated_value() {
        // `query_map` mirrors Express: repeated keys become arrays and `asString` takes `[0]`.
        let mut map = Map::new();
        for (key, value) in url::form_urlencoded::parse(b"state=ACTIVE&state=PENDING") {
            let value = Value::String(value.into_owned());
            match map.get_mut(key.as_ref()) {
                None => {
                    map.insert(key.into_owned(), value);
                }
                Some(existing) => {
                    let first = std::mem::replace(existing, Value::Null);
                    *existing = Value::Array(vec![first, value]);
                }
            }
        }
        assert_eq!(map["state"], serde_json::json!(["ACTIVE", "PENDING"]));
    }
}

#[cfg(test)]
mod scope_tests {
    //! S-SEC-02 decision table and handler-level guard tests (no database required).
    //!
    //! 1. Every mounted merchant route is classified once: a private route must declare
    //!    `ScopeRule::Required` and `PrincipalGuard::Merchant`; only the fifteen pre-authentication
    //!    auth routes are exempt. A new route that forgets its scope fails this test.
    //! 2. The post-authentication half of the dispatcher (token gate, `require_merchant`, then
    //!    `require_merchant_scope`) is run against fake principals for every route in the table.
    //! 3. Two real handlers are called with fake principals: one that answers without SQL proves the
    //!    "correct merchant -> allowed" path, one that refuses an out-of-scope application proves the
    //!    `403 APP_SCOPE_VIOLATION` path before any query.

    use std::sync::Arc;
    use std::time::Instant;

    use pg_domain_auth::{Channel, ExecutionPlane};
    use pg_http::{Authn, Channel as PolicyChannel, ScopeRule};

    use super::super::common;
    use super::super::PrincipalGuard;
    use super::*;
    use crate::auth::AuthService;
    use crate::config::CoreConfig;
    use crate::routes::checkout::service::CheckoutPorts;
    use crate::routes::Handler;
    use crate::state::{AppState, LeaderProbe, Pools};
    use crate::workers::WorkerRegistry;

    const MASTER_KEY: &str = "core-rs-merchant-scope-tests-key-0123456789abcdef";
    const DATABASE_URL: &str = "postgresql://merchant@127.0.0.1:1/merchant_scope_test";
    const MERCHANT_A: &str = "00000000-0000-4000-8000-0000000000a1";
    const APP_1: &str = "00000000-0000-4000-8000-0000000000c1";
    const APP_2: &str = "00000000-0000-4000-8000-0000000000c2";

    /// The routes mounted before `requireAuthentication` in `merchant.ts:848-1354`.
    const PUBLIC_ROUTES: &[(&str, &str)] = &[
        ("GET", "/internal/merchant/auth/me"),
        ("GET", "/internal/merchant/auth/google/callback"),
        ("POST", "/internal/merchant/auth/register"),
        ("POST", "/internal/merchant/auth/verify-identity"),
        ("POST", "/internal/merchant/auth/accept-invitation"),
        ("POST", "/internal/merchant/auth/login"),
        ("POST", "/internal/merchant/auth/google/start"),
        ("POST", "/internal/merchant/auth/google"),
        ("POST", "/internal/merchant/auth/google/exchange"),
        ("POST", "/internal/merchant/auth/email/verify"),
        ("POST", "/internal/merchant/auth/email/resend"),
        ("POST", "/internal/merchant/auth/password/forgot"),
        ("POST", "/internal/merchant/auth/password/reset"),
        ("POST", "/internal/merchant/auth/mfa/verify"),
        ("POST", "/internal/merchant/auth/mfa/resend"),
    ];

    fn is_public(route: &MountedRoute) -> bool {
        PUBLIC_ROUTES
            .iter()
            .any(|(method, path)| route.policy.method == *method && route.policy.path == *path)
    }

    fn session_principal(
        role: &str,
        merchant_id: Option<&str>,
        authorities: &[&str],
        app_scope_ids: &[&str],
    ) -> Principal {
        Principal {
            kind: PrincipalKind::Session,
            user_id: Some("00000000-0000-4000-8000-0000000000a0".to_owned()),
            role: Some(role.to_owned()),
            merchant_id: merchant_id.map(str::to_owned),
            application_id: None,
            authorities: authorities
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            scopes: authorities
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            token_id: None,
            token_plane: None,
            session_jti: Some("session-jti".to_owned()),
            session_exp: None,
            session_channel: Some(Channel::Merchant),
            app_scope_ids: app_scope_ids
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn api_token_principal(merchant_id: Option<&str>) -> Principal {
        Principal {
            kind: PrincipalKind::ApiToken,
            user_id: None,
            role: Some("MERCHANT_API".to_owned()),
            merchant_id: merchant_id.map(str::to_owned),
            application_id: Some(APP_1.to_owned()),
            authorities: vec!["link:write".to_owned(), "link:read".to_owned()],
            scopes: vec!["link:write".to_owned(), "link:read".to_owned()],
            token_id: Some("00000000-0000-4000-8000-0000000000f1".to_owned()),
            token_plane: Some(ExecutionPlane::Live),
            session_jti: None,
            session_exp: None,
            session_channel: None,
            app_scope_ids: Vec::new(),
        }
    }

    /// The post-authentication half of `routes::authorize` (channel guard, then merchant scope).
    fn guard_error(route: &MountedRoute, principal: &Principal) -> Option<ApiError> {
        if super::super::rejects_api_token_on_merchant_session(
            route.policy.authn,
            route.policy.channel,
            principal.kind,
        ) {
            return Some(ApiError::new(
                403,
                "API_TOKEN_SCOPE_VIOLATION",
                "API access tokens can only call the external API",
            ));
        }
        match route.guard {
            PrincipalGuard::None => {}
            PrincipalGuard::Staff => {
                if let Err(error) = principal.require_staff() {
                    return Some(crate::auth::api_error(error));
                }
            }
            PrincipalGuard::Merchant => {
                if let Err(error) = principal.require_merchant() {
                    return Some(crate::auth::api_error(error));
                }
            }
        }
        if route.policy.merchant_scope == ScopeRule::Required {
            return common::require_merchant_scope(Some(principal)).err();
        }
        None
    }

    fn lazy_state() -> Arc<AppState> {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy(DATABASE_URL)
            .expect("a lazy pool parses the URL without connecting");
        Arc::new(AppState {
            config: Arc::new(CoreConfig::for_tests(DATABASE_URL, MASTER_KEY)),
            pools: Pools {
                main: pool.clone(),
                worker: None,
                audit: None,
                log: None,
                leader: None,
            },
            auth: AuthService::new(
                pool.clone(),
                MASTER_KEY.to_owned(),
                ExecutionPlane::Live,
                None,
            ),
            leader: None,
            leader_probe: parking_lot::RwLock::new(LeaderProbe::default()),
            workers: WorkerRegistry::new(),
            checkout: CheckoutPorts::new(pool),
            log_sink: None,
            started_at: Instant::now(),
        })
    }

    async fn read_response(response: ntex::web::HttpResponse) -> (u16, Value) {
        let status = response.status().as_u16();
        let body = ntex::web::test::read_body(response).await;
        (
            status,
            serde_json::from_slice(body.as_ref()).unwrap_or(Value::Null),
        )
    }

    fn empty_payload() -> ntex::web::types::Payload {
        ntex::web::types::Payload(ntex::http::Payload::None)
    }

    #[test]
    fn every_private_merchant_route_requires_scope_and_the_merchant_guard() {
        let routes = routes();
        let route_count = routes.len();
        assert!(
            route_count >= 90,
            "merchant route table shrank: {route_count}"
        );
        // A module that stops registering its routes would otherwise remove them from the table.
        for prefix in [
            "/internal/merchant/wallets",
            "/internal/merchant/applications",
            "/internal/merchant/links",
            "/internal/merchant/payments",
            "/internal/merchant/disputes",
            "/internal/merchant/cashouts",
            "/internal/merchant/tokens",
            "/internal/merchant/credential-sets",
            "/internal/merchant/users",
            "/internal/merchant/pos/",
            "/internal/merchant/onboarding/",
            "/internal/merchant/webhooks/",
            "/internal/merchant/external/",
            "/internal/merchant/stats/overview",
            "/internal/merchant/report-engine/",
        ] {
            assert!(
                routes
                    .iter()
                    .any(|route| route.policy.path.starts_with(prefix)),
                "no merchant route under {prefix}"
            );
        }
        let mut seen = BTreeSet::new();
        for route in &routes {
            let key = route.key();
            assert!(seen.insert(key.clone()), "duplicate route {key}");
            assert_eq!(
                route.policy.method,
                route.policy.method.to_ascii_uppercase()
            );
            assert!(
                route
                    .policy
                    .ts_origin
                    .starts_with("core-back/api/internal/"),
                "{key}: no TS origin"
            );
            if is_public(route) {
                assert_eq!(route.policy.channel, PolicyChannel::Merchant, "{key}");
                assert_eq!(route.policy.authn, Authn::None, "{key}");
                assert_eq!(
                    route.policy.merchant_scope,
                    ScopeRule::NotApplicable,
                    "{key}: a public route must not demand a merchant"
                );
                assert_eq!(route.guard, PrincipalGuard::None, "{key}");
                assert!(matches!(route.handler, Handler::Custom(_)), "{key}");
                continue;
            }
            assert_eq!(
                route.policy.channel,
                PolicyChannel::Merchant,
                "{key}: wrong channel"
            );
            assert_ne!(
                route.policy.authn,
                Authn::None,
                "{key}: a private merchant route must authenticate"
            );
            assert_eq!(
                route.policy.merchant_scope,
                ScopeRule::Required,
                "{key}: S-SEC-02 requires ScopeRule::Required"
            );
            assert_eq!(
                route.guard,
                PrincipalGuard::Merchant,
                "{key}: S-SEC-02 requires the merchant channel guard"
            );
            if route
                .policy
                .path
                .starts_with("/internal/merchant/external/")
            {
                assert_eq!(
                    route.policy.authn,
                    Authn::SessionOrApiToken,
                    "{key}: the external API accepts a session or a token"
                );
            } else {
                assert_eq!(
                    route.policy.authn,
                    Authn::Session,
                    "{key}: only /external/ is token-reachable"
                );
            }
        }
        let classified = routes.iter().filter(|route| is_public(route)).count();
        assert_eq!(classified, PUBLIC_ROUTES.len());
    }

    #[test]
    fn the_router_refuses_staff_unbound_and_unbound_token_principals() {
        let staff = session_principal("COMPLIANCE", None, &["*"], &[]);
        let unbound = session_principal("MERCHANT_ADMIN", None, &["merchant:read"], &[]);
        let bound = session_principal("MERCHANT_ADMIN", Some(MERCHANT_A), &["merchant:read"], &[]);
        let unbound_token = api_token_principal(None);
        let bound_token = api_token_principal(Some(MERCHANT_A));
        let routes = routes();
        let mut checked = 0_u32;
        for route in &routes {
            if route.policy.merchant_scope != ScopeRule::Required {
                continue;
            }
            checked += 1;
            let key = route.key();
            assert_eq!(
                guard_error(route, &staff).expect("staff").code,
                "MERCHANT_PRINCIPAL_REQUIRED",
                "{key}"
            );
            assert_eq!(
                guard_error(route, &unbound).expect("unbound").code,
                "MERCHANT_SCOPE_REQUIRED",
                "{key}"
            );
            // `routes::authorize` refuses a token on a portal route before the scope guard; the
            // external routes accept a token, so there the missing merchant is the scope error.
            let token_code = if route.policy.authn == Authn::Session {
                "API_TOKEN_SCOPE_VIOLATION"
            } else {
                "MERCHANT_SCOPE_REQUIRED"
            };
            assert_eq!(
                guard_error(route, &unbound_token)
                    .expect("unbound token")
                    .code,
                token_code,
                "{key}"
            );
            assert!(
                guard_error(route, &bound).is_none(),
                "{key}: a bound merchant must pass the scope guard"
            );
            if route.policy.authn == Authn::SessionOrApiToken {
                assert!(
                    guard_error(route, &bound_token).is_none(),
                    "{key}: the external API accepts a bound token"
                );
            } else {
                assert_eq!(
                    guard_error(route, &bound_token)
                        .expect("token on a portal route")
                        .code,
                    "API_TOKEN_SCOPE_VIOLATION",
                    "{key}"
                );
            }
        }
        assert_eq!(checked as usize, routes.len() - PUBLIC_ROUTES.len());
    }

    #[tokio::test]
    async fn the_event_types_handler_allows_only_a_bound_merchant_session() {
        let state = lazy_state();
        let path = "/internal/merchant/webhooks/event-types";
        let request = || {
            ntex::web::test::TestRequest::get()
                .uri(path)
                .to_http_request()
        };

        let (status, body) = read_response(
            super::account::webhook_event_types(&state, &request(), None, empty_payload()).await,
        )
        .await;
        assert_eq!(status, 401);
        assert_eq!(body["code"], "AUTH_REQUIRED");

        let staff = session_principal("COMPLIANCE", None, &["merchant:read"], &[]);
        let (status, body) = read_response(
            super::account::webhook_event_types(&state, &request(), Some(&staff), empty_payload())
                .await,
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["code"], "MERCHANT_PRINCIPAL_REQUIRED");

        let unbound = session_principal("MERCHANT_ADMIN", None, &["merchant:read"], &[]);
        let (status, body) = read_response(
            super::account::webhook_event_types(
                &state,
                &request(),
                Some(&unbound),
                empty_payload(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["code"], "MERCHANT_SCOPE_REQUIRED");

        let token = api_token_principal(Some(MERCHANT_A));
        let (status, body) = read_response(
            super::account::webhook_event_types(&state, &request(), Some(&token), empty_payload())
                .await,
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["code"], "API_TOKEN_SCOPE_VIOLATION");

        // A token with no merchant fails the principal guard first (TS middleware order).
        let unbound_token = api_token_principal(None);
        let (status, body) = read_response(
            super::account::webhook_event_types(
                &state,
                &request(),
                Some(&unbound_token),
                empty_payload(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["code"], "MERCHANT_SCOPE_REQUIRED");

        let unprivileged =
            session_principal("MERCHANT_STAFF", Some(MERCHANT_A), &["payment:read"], &[]);
        let (status, body) = read_response(
            super::account::webhook_event_types(
                &state,
                &request(),
                Some(&unprivileged),
                empty_payload(),
            )
            .await,
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["code"], "AUTHORITY_REQUIRED");

        let reader = session_principal("MERCHANT_STAFF", Some(MERCHANT_A), &["merchant:read"], &[]);
        let (status, body) = read_response(
            super::account::webhook_event_types(&state, &request(), Some(&reader), empty_payload())
                .await,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["eventTypes"].as_array().map(Vec::len), Some(9));
        assert_eq!(body["signature"]["scheme"], "standard-webhooks");
    }

    #[tokio::test]
    async fn an_application_outside_the_scope_is_refused_before_any_query() {
        let state = lazy_state();
        let scoped = session_principal(
            "MERCHANT_STAFF",
            Some(MERCHANT_A),
            &["merchant:read"],
            &[APP_1],
        );
        let path = format!("/internal/merchant/webhooks/endpoints?applicationId={APP_2}");
        let request = ntex::web::test::TestRequest::get()
            .uri(&path)
            .to_http_request();
        let (status, body) = read_response(
            super::account::webhook_endpoints(&state, &request, Some(&scoped), empty_payload())
                .await,
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["code"], "APP_SCOPE_VIOLATION");

        // The same principal is allowed through the scope check for its own application; the query
        // then fails on the unreachable lazy pool, which proves the guard ran before the database.
        let path = format!("/internal/merchant/webhooks/endpoints?applicationId={APP_1}");
        let request = ntex::web::test::TestRequest::get()
            .uri(&path)
            .to_http_request();
        let (status, body) = read_response(
            super::account::webhook_endpoints(&state, &request, Some(&scoped), empty_payload())
                .await,
        )
        .await;
        assert_eq!(status, 500, "{body}");
        assert_ne!(body["code"], "APP_SCOPE_VIOLATION");
    }
}

#[cfg(test)]
mod db_tests {
    use std::sync::Arc;

    use chrono::Utc;
    use ntex::http::Method;
    use ntex::web::test;
    use ntex::web::types::Payload;
    use pg_domain_auth::{
        generate_api_token, hash_access_token, sign_session_at, Channel, ExecutionPlane,
        SessionClaims,
    };
    use serde_json::Value;
    use uuid::Uuid;

    use super::super::common::json_ok;
    use super::report_catalog::TEMPLATE_GENERATED_AT;
    use super::{require_merchant_session, routes};
    use crate::config::CoreConfig;
    use crate::routes::Handler;
    use crate::state::AppState;

    const MASTER_KEY: &str = "core-rs-merchant-read-integration-key-0123456789";
    const DEFAULT_URL: &str = "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

    fn database_url() -> String {
        std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| DEFAULT_URL.to_owned())
    }

    async fn state_or_skip() -> Option<Arc<AppState>> {
        let url = database_url();
        match AppState::connect(CoreConfig::for_tests(&url, MASTER_KEY)).await {
            Ok(state) => Some(state),
            Err(error) => {
                eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
                None
            }
        }
    }

    struct Response {
        status: u16,
        body: Value,
    }

    async fn call(
        state: &Arc<AppState>,
        method: &str,
        path: &str,
        token: Option<&str>,
    ) -> Response {
        let mut request = test::TestRequest::default()
            .method(Method::from_bytes(method.as_bytes()).expect("method"))
            .uri(path);
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let response = crate::app::dispatch(
            state.clone(),
            request.to_http_request(),
            Payload(ntex::http::Payload::None),
        )
        .await;
        let status = response.status().as_u16();
        let body = ntex::web::test::read_body(response).await;
        Response {
            status,
            body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        }
    }

    /// Dispatch a request with a JSON body (`POST`/`PUT`) and read the JSON answer.
    async fn json_call(
        state: &Arc<AppState>,
        method: &str,
        path: &str,
        token: &str,
        body: Value,
    ) -> Response {
        let bytes = serde_json::to_vec(&body).expect("serialize body");
        let request = test::TestRequest::default()
            .method(Method::from_bytes(method.as_bytes()).expect("method"))
            .uri(path)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .header("content-length", bytes.len())
            .to_http_request();
        let chunk = ntex::util::Bytes::from(bytes);
        let stream = futures_util::stream::once(async move { Ok(chunk) });
        let response = crate::app::dispatch(
            state.clone(),
            request,
            Payload(ntex::http::Payload::Stream(Box::pin(stream))),
        )
        .await;
        let status = response.status().as_u16();
        let body = ntex::web::test::read_body(response).await;
        Response {
            status,
            body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        }
    }

    /// Dispatch a CSV response (status, content-type, body text).
    async fn csv_call(
        state: &Arc<AppState>,
        path: &str,
        token: &str,
    ) -> (u16, Option<String>, String) {
        let request = test::TestRequest::default()
            .uri(path)
            .header("authorization", format!("Bearer {token}"))
            .to_http_request();
        let response =
            crate::app::dispatch(state.clone(), request, Payload(ntex::http::Payload::None)).await;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = ntex::web::test::read_body(response).await;
        (
            status,
            content_type,
            String::from_utf8_lossy(&body).to_string(),
        )
    }

    async fn insert_user(
        state: &AppState,
        merchant_id: Option<Uuid>,
        role: &str,
        authorities: Value,
        app_scope: Value,
    ) -> Uuid {
        let id = Uuid::new_v4();
        let email = format!("{id}@merchant-read.integration.local");
        sqlx::query(
            "INSERT INTO users (id, updated_at, merchant_id, email, role, authorities_map, \
                                app_scope_ids, is_maker, is_checker, mfa_required, status) \
             VALUES ($1, now(), $2, $3, $4::\"UserRole\", $5::jsonb, $6::jsonb, false, false, false, 'ACTIVE')",
        )
        .bind(id)
        .bind(merchant_id)
        .bind(email)
        .bind(role)
        .bind(authorities)
        .bind(app_scope)
        .execute(&state.pools.main)
        .await
        .expect("insert merchant user");
        id
    }

    async fn delete_user(state: &AppState, id: Uuid) {
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(id)
            .execute(&state.pools.main)
            .await
            .expect("delete merchant user");
    }

    fn mint_session(
        user_id: Uuid,
        role: &str,
        merchant_id: Option<Uuid>,
        authorities: &[&str],
        app_scope: &[Uuid],
    ) -> String {
        let now = Utc::now();
        let jti = Uuid::new_v4();
        let mut claims = SessionClaims::new(user_id.to_string(), role)
            .with_authorities(authorities.iter().copied())
            .with_app_scope_ids(app_scope.iter().map(|id| id.to_string()))
            .with_channel(Channel::Merchant)
            .expect("merchant channel");
        if let Some(merchant_id) = merchant_id {
            claims = claims.with_merchant(merchant_id.to_string());
        }
        claims.mfa = true;
        claims.jti = Some(jti.to_string());
        claims.iat = Some(now.timestamp());
        claims.exp = Some(now.timestamp() + pg_domain_auth::SESSION_TTL_SECONDS);
        sign_session_at(&claims, MASTER_KEY, now).expect("sign session")
    }

    /// A merchant with at least two attempts, one wallet, one link and one application.
    async fn populated_merchant(state: &AppState) -> Option<(Uuid, Uuid, Uuid, Uuid, Uuid)> {
        // The list is ordered newest-first, so choose the newest attempt's group; picking an
        // arbitrary group from a large seeded database makes this assertion data-dependent.
        let row: Option<(Uuid, Uuid, Uuid, Uuid, Uuid)> = sqlx::query_as(
            "SELECT pa.merchant_id, pa.application_id, pa.link_id, w.id, l.id \
               FROM payment_attempts pa \
               JOIN payment_links l ON l.id = pa.link_id \
               JOIN applications ap ON ap.id = pa.application_id \
               JOIN wallets w ON w.id = l.wallet_id \
              WHERE (SELECT count(*) FROM payment_attempts x WHERE x.merchant_id = pa.merchant_id) >= 2 \
              ORDER BY pa.created_at DESC, pa.id DESC \
              LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        .expect("populated merchant lookup");
        row
    }

    /// The password-changed notice queues both channel rows with one statement: the e-mail and the
    /// SMS address are sealed per row, and a repeat is a no-op.
    #[tokio::test]
    async fn password_changed_notice_writes_both_channels_once() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let merchant_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();
        let suffix = Uuid::now_v7().simple().to_string();
        let email = format!("reset-notice-{suffix}@test.local");
        let phone = "+218910000001";
        sqlx::query(
            "INSERT INTO merchants (id, updated_at, legal_name, trade_name, status, kyb_status,
                                    onboarding_channel, country, contact_email, negative_balance_ceiling)
             VALUES ($1, now(), $2, $2, 'ACTIVE', 'VERIFIED', 'SELF_SERVICE', 'LY', $3, 0)",
        )
        .bind(merchant_id)
        .bind(format!("Notice fixture {suffix}"))
        .bind(&email)
        .execute(&state.pools.main)
        .await
        .expect("merchant");
        sqlx::query(
            "INSERT INTO users (id, updated_at, email, phone, role, authorities_map, status,
                                merchant_id)
             VALUES ($1, now(), $2, $3, 'MERCHANT_ADMIN', '[]'::jsonb, 'ACTIVE', $4)",
        )
        .bind(user_id)
        .bind(&email)
        .bind(phone)
        .bind(merchant_id)
        .execute(&state.pools.main)
        .await
        .expect("merchant admin");

        // Communication settings: e-mail + SMS configured, SMS policy covering auth codes.
        let mut versions: Vec<(&str, i32)> = Vec::new();
        for key in [
            "communication.email",
            "communication.sms",
            "communication.policy",
        ] {
            let next: i32 = sqlx::query_scalar(
                "SELECT COALESCE(max(version), 0) + 1 FROM platform_settings
                  WHERE key = $1 AND scope = 'PLATFORM'",
            )
            .bind(key)
            .fetch_one(&state.pools.main)
            .await
            .expect("next version");
            versions.push((key, next));
        }
        for (key, version) in &versions {
            let value = match *key {
                "communication.email" => serde_json::json!({
                    "enabled": true,
                    "smtpHost": "mail.test",
                    "fromEmail": "no-reply@test.local",
                }),
                "communication.sms" => serde_json::json!({
                    "enabled": true,
                    "webhookUrl": "https://sms.test/hook",
                }),
                _ => serde_json::json!({ "smsMode": "AUTH_ONLY" }),
            };
            sqlx::query(
                "INSERT INTO platform_settings
                   (id, updated_at, key, scope, value_json, version, source, effective_from)
                 VALUES ($1, now(), $2, 'PLATFORM', $3, $4, 'ADMIN', now())",
            )
            .bind(Uuid::now_v7())
            .bind(key)
            .bind(value)
            .bind(version)
            .execute(&state.pools.main)
            .await
            .expect("communication setting");
        }
        let sealer = crate::routes::admin_writes::settings::settings_vault(&state);
        let sealed = sealer
            .encrypt_secret("hook-secret", "platform-setting-secret")
            .expect("seal sms secret");
        sqlx::query(
            "INSERT INTO platform_setting_secrets
               (id, updated_at, key, scope, version, field, ciphertext)
             VALUES ($1, now(), 'communication.sms', 'PLATFORM', $2, 'webhookSecret', $3)",
        )
        .bind(Uuid::now_v7())
        .bind(versions[1].1)
        .bind(sealed)
        .execute(&state.pools.main)
        .await
        .expect("sms secret");

        let user = crate::routes::merchant::auth_writes::AuthUser {
            id: user_id,
            email: email.clone(),
            phone: Some(phone.to_owned()),
            status: "ACTIVE".to_owned(),
            role: "MERCHANT_ADMIN".to_owned(),
            merchant_id: Some(merchant_id),
            password_hash: None,
            authorities_map: serde_json::json!([]),
            app_scope_ids: None,
            is_maker: false,
            is_checker: false,
            mfa_required: false,
            sessions_invalid_before: None,
        };
        let now = Utc::now();
        for _ in 0..2 {
            let mut connection = state.pools.main.acquire().await.expect("connection");
            crate::routes::merchant::auth_writes::queue_password_changed_notice(
                &state,
                &mut connection,
                &state.pools.main,
                &user,
                crate::routes::merchant::auth_writes::AuthChannel::Merchant,
                now,
            )
            .await
            .expect("queue password-changed notice");
        }
        let rows: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT channel::text, address_masked, address_ciphertext FROM notifications
              WHERE recipient_user_id = $1 ORDER BY channel",
        )
        .bind(user_id)
        .fetch_all(&state.pools.main)
        .await
        .expect("notifications");
        assert_eq!(rows.len(), 2, "one row per channel, the repeat is a no-op");
        assert_eq!(rows[0].0, "EMAIL");
        assert_eq!(rows[1].0, "SMS");
        assert!(rows[0].1.contains("***@test.local"), "{}", rows[0].1);
        assert!(rows[1].1.contains("***"), "{}", rows[1].1);
        assert!(!rows[0].2.is_empty() && !rows[1].2.is_empty());
        assert_ne!(rows[0].2, rows[1].2, "each address is sealed on its own");
        assert!(!rows.iter().any(|row| row.2 == email || row.2 == phone));

        sqlx::query("DELETE FROM notifications WHERE recipient_user_id = $1")
            .bind(user_id)
            .execute(&state.pools.main)
            .await
            .expect("cleanup notifications");
        for (key, version) in &versions {
            sqlx::query(
                "DELETE FROM platform_setting_secrets
                  WHERE key = $1 AND scope = 'PLATFORM' AND version = $2",
            )
            .bind(key)
            .bind(version)
            .execute(&state.pools.main)
            .await
            .expect("cleanup secrets");
            sqlx::query("DELETE FROM platform_settings WHERE key = $1 AND version = $2")
                .bind(key)
                .bind(version)
                .execute(&state.pools.main)
                .await
                .expect("cleanup settings");
        }
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user_id)
            .execute(&state.pools.main)
            .await
            .expect("cleanup user");
        sqlx::query("DELETE FROM merchants WHERE id = $1")
            .bind(merchant_id)
            .execute(&state.pools.main)
            .await
            .expect("cleanup merchant");
    }

    /// The token allowlist is written by one statement; this pins the stored result: the request
    /// order, the flag, and the full replacement on update. The actor is an existing merchant admin
    /// so the audit row keeps a real actor and nothing has to be deleted afterwards.
    #[tokio::test]
    async fn merchant_token_allowlists_are_stored_in_order_and_replaced() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let Some((merchant_id, application_id, ..)) = populated_merchant(&state).await else {
            eprintln!("SKIP: no populated merchant");
            return;
        };
        let actor: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM users WHERE merchant_id = $1 AND role = 'MERCHANT_ADMIN' \
              AND status = 'ACTIVE' ORDER BY created_at ASC LIMIT 1",
        )
        .bind(merchant_id)
        .fetch_optional(&state.pools.main)
        .await
        .expect("merchant admin lookup");
        let Some(actor) = actor else {
            eprintln!("SKIP: the merchant has no active admin to act as");
            return;
        };
        let token = mint_session(
            actor,
            "MERCHANT_ADMIN",
            Some(merchant_id),
            &["token:manage", "merchant:read"],
            &[application_id],
        );
        let name = format!("allowlist-{}", Uuid::new_v4());
        let created = json_call(
            &state,
            "POST",
            "/internal/merchant/tokens",
            &token,
            serde_json::json!({
                "name": name,
                "scopes": ["link:read"],
                "applicationId": application_id,
                "allowedCidrs": ["10.0.0.0/8", "192.168.1.0/24", "2001:db8::/32"],
            }),
        )
        .await;
        assert_eq!(created.status, 201, "{:?}", created.body);
        let token_id: Uuid = created.body["id"]
            .as_str()
            .and_then(|value| Uuid::parse_str(value).ok())
            .expect("token id");

        let stored = |id: Uuid| {
            let pool = state.pools.main.clone();
            async move {
                let rows: Vec<String> = sqlx::query_scalar(
                    "SELECT cidr FROM access_token_ips WHERE token_id = $1 \
                      ORDER BY created_at ASC, id ASC",
                )
                .bind(id)
                .fetch_all(&pool)
                .await
                .expect("stored cidrs");
                let flag: bool = sqlx::query_scalar(
                    "SELECT ip_whitelist_enabled FROM access_tokens WHERE id = $1",
                )
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("flag");
                (rows, flag)
            }
        };
        assert_eq!(
            stored(token_id).await,
            (
                vec![
                    "10.0.0.0/8".to_owned(),
                    "192.168.1.0/24".to_owned(),
                    "2001:db8::/32".to_owned()
                ],
                true
            )
        );

        let replaced = json_call(
            &state,
            "PUT",
            &format!("/internal/merchant/tokens/{token_id}/ips"),
            &token,
            serde_json::json!({ "allowedCidrs": ["203.0.113.0/24", "198.51.100.0/24"] }),
        )
        .await;
        assert_eq!(replaced.status, 200, "{:?}", replaced.body);
        assert_eq!(
            stored(token_id).await,
            (
                vec!["203.0.113.0/24".to_owned(), "198.51.100.0/24".to_owned()],
                true
            )
        );

        let cleared = json_call(
            &state,
            "PUT",
            &format!("/internal/merchant/tokens/{token_id}/ips"),
            &token,
            serde_json::json!({ "allowedCidrs": [] }),
        )
        .await;
        assert_eq!(cleared.status, 200, "{:?}", cleared.body);
        assert_eq!(stored(token_id).await, (Vec::new(), false));

        sqlx::query("DELETE FROM access_token_ips WHERE token_id = $1")
            .bind(token_id)
            .execute(&state.pools.main)
            .await
            .expect("cleanup ips");
        sqlx::query("DELETE FROM access_tokens WHERE id = $1")
            .bind(token_id)
            .execute(&state.pools.main)
            .await
            .expect("cleanup token");
    }

    #[tokio::test]
    async fn a_merchant_transaction_is_pinned_to_its_tenant_by_rls() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        // Two merchants that both own attempts.
        let rows: Vec<(Uuid, i64)> = sqlx::query_as(
            "SELECT merchant_id, count(*) FROM payment_attempts GROUP BY merchant_id \
              ORDER BY count(*) DESC LIMIT 2",
        )
        .fetch_all(&state.pools.main)
        .await
        .expect("merchant lookup");
        if rows.len() < 2 {
            eprintln!("SKIP: the test database has fewer than two merchants with attempts");
            return;
        }
        let (merchant_id, own_count) = rows[0];
        let (other_merchant, other_count) = rows[1];
        assert_ne!(merchant_id, other_merchant);
        assert!(other_count > 0, "the second merchant must own attempts");

        let mut tx = super::tenant::begin_merchant_tx(&state, merchant_id)
            .await
            .expect("scoped transaction");
        let current_user: String = sqlx::query_scalar("SELECT current_user")
            .fetch_one(&mut *tx)
            .await
            .expect("current_user");
        assert_eq!(current_user, "pgw_merchant_rt");
        let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM payment_attempts")
            .fetch_one(&mut *tx)
            .await
            .expect("scoped count");
        assert_eq!(
            visible, own_count,
            "RLS must expose only the session merchant"
        );
        let other: i64 =
            sqlx::query_scalar("SELECT count(*) FROM payment_attempts WHERE merchant_id = $1")
                .bind(other_merchant)
                .fetch_one(&mut *tx)
                .await
                .expect("cross-tenant count");
        assert_eq!(
            other, 0,
            "RLS must hide merchant {other_merchant}'s {other_count} attempts from the scoped session"
        );
        tx.rollback().await.expect("rollback");

        // The scope is transaction-local: the pooled connection returns to the trusted role.
        let after: String = sqlx::query_scalar("SELECT current_user")
            .fetch_one(&state.pools.main)
            .await
            .expect("current_user after rollback");
        assert_ne!(after, "pgw_merchant_rt");
    }

    #[tokio::test]
    async fn merchant_lists_are_scoped_paged_and_cursored() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let Some((merchant_id, application_id, link_id, wallet_id, _)) =
            populated_merchant(&state).await
        else {
            eprintln!("SKIP: no merchant with two attempts in the test database");
            return;
        };
        let user = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_STAFF",
            serde_json::json!(["merchant:read", "merchant:write"]),
            serde_json::json!([]),
        )
        .await;
        let token = mint_session(
            user,
            "MERCHANT_STAFF",
            Some(merchant_id),
            &["merchant:read", "merchant:write"],
            &[],
        );

        // A populated list with keyset pagination on the default sort.
        let first = call(
            &state,
            "GET",
            "/internal/merchant/payments?pageSize=1",
            Some(&token),
        )
        .await;
        assert_eq!(first.status, 200, "{:?}", first.body);
        assert_eq!(first.body["page"], 1);
        assert_eq!(first.body["pageSize"], 1);
        assert!(first.body["total"].as_i64().is_some_and(|total| total >= 2));
        // The page carries the filtered total; an out-of-range page has no rows and falls back
        // to the count statement.
        let direct_total: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM payment_attempts WHERE merchant_id = $1",
        )
        .bind(merchant_id)
        .fetch_one(&state.pools.main)
        .await
        .expect("direct merchant payments");
        assert_eq!(first.body["total"], serde_json::json!(direct_total));

        // The payment-link list carries the same filtered total on its page.
        let links = call(
            &state,
            "GET",
            "/internal/merchant/links?pageSize=2",
            Some(&token),
        )
        .await;
        assert_eq!(links.status, 200, "{:?}", links.body);
        let direct_links: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM payment_links l \
               JOIN applications ap ON ap.id = l.application_id WHERE ap.merchant_id = $1",
        )
        .bind(merchant_id)
        .fetch_one(&state.pools.main)
        .await
        .expect("direct merchant links");
        assert!(direct_links >= 1, "the populated merchant owns links");
        assert_eq!(links.body["total"], serde_json::json!(direct_links));
        let links_beyond = call(
            &state,
            "GET",
            "/internal/merchant/links?pageSize=2&page=100000",
            Some(&token),
        )
        .await;
        assert_eq!(links_beyond.status, 200, "{:?}", links_beyond.body);
        assert_eq!(links_beyond.body["total"], serde_json::json!(direct_links));
        assert_eq!(links_beyond.body["links"].as_array().map(Vec::len), Some(0));

        // The cash-out list carries the same filtered total on its page.
        let cashouts = call(
            &state,
            "GET",
            "/internal/merchant/cashouts?pageSize=2",
            Some(&token),
        )
        .await;
        assert_eq!(cashouts.status, 200, "{:?}", cashouts.body);
        let direct_cashouts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM cashout_requests WHERE merchant_id = $1",
        )
        .bind(merchant_id)
        .fetch_one(&state.pools.main)
        .await
        .expect("direct merchant cashouts");
        assert_eq!(cashouts.body["total"], serde_json::json!(direct_cashouts));
        let cashouts_beyond = call(
            &state,
            "GET",
            "/internal/merchant/cashouts?pageSize=2&page=100000",
            Some(&token),
        )
        .await;
        assert_eq!(cashouts_beyond.status, 200, "{:?}", cashouts_beyond.body);
        assert_eq!(
            cashouts_beyond.body["total"],
            serde_json::json!(direct_cashouts)
        );
        assert_eq!(
            cashouts_beyond.body["cashouts"].as_array().map(Vec::len),
            Some(0)
        );

        // The access-token list carries the same filtered total on its page (it requires
        // `token:manage`, so use a dedicated principal for that merchant).
        let token_manager = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_STAFF",
            serde_json::json!(["token:manage"]),
            serde_json::json!([]),
        )
        .await;
        let token_manager_token = mint_session(
            token_manager,
            "MERCHANT_STAFF",
            Some(merchant_id),
            &["token:manage"],
            &[],
        );
        let tokens = call(
            &state,
            "GET",
            "/internal/merchant/tokens?pageSize=2",
            Some(&token_manager_token),
        )
        .await;
        assert_eq!(tokens.status, 200, "{:?}", tokens.body);
        let direct_tokens: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM access_tokens WHERE merchant_id = $1")
                .bind(merchant_id)
                .fetch_one(&state.pools.main)
                .await
                .expect("direct merchant tokens");
        assert_eq!(tokens.body["total"], serde_json::json!(direct_tokens));
        let tokens_beyond = call(
            &state,
            "GET",
            "/internal/merchant/tokens?pageSize=2&page=100000",
            Some(&token_manager_token),
        )
        .await;
        assert_eq!(tokens_beyond.status, 200, "{:?}", tokens_beyond.body);
        assert_eq!(
            tokens_beyond.body["total"],
            serde_json::json!(direct_tokens)
        );
        assert_eq!(
            tokens_beyond.body["tokens"].as_array().map(Vec::len),
            Some(0)
        );

        // The credential-set list carries the same filtered total on its page.
        let credential_manager = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_STAFF",
            serde_json::json!(["credential:manage"]),
            serde_json::json!([]),
        )
        .await;
        let credential_manager_token = mint_session(
            credential_manager,
            "MERCHANT_STAFF",
            Some(merchant_id),
            &["credential:manage"],
            &[],
        );
        let credential_sets = call(
            &state,
            "GET",
            "/internal/merchant/credential-sets?pageSize=2",
            Some(&credential_manager_token),
        )
        .await;
        assert_eq!(credential_sets.status, 200, "{:?}", credential_sets.body);
        let direct_credential_sets: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM credential_sets WHERE owner_merchant_id = $1",
        )
        .bind(merchant_id)
        .fetch_one(&state.pools.main)
        .await
        .expect("direct merchant credential sets");
        assert_eq!(
            credential_sets.body["total"],
            serde_json::json!(direct_credential_sets)
        );
        let credential_sets_beyond = call(
            &state,
            "GET",
            "/internal/merchant/credential-sets?pageSize=2&page=100000",
            Some(&credential_manager_token),
        )
        .await;
        assert_eq!(
            credential_sets_beyond.status, 200,
            "{:?}",
            credential_sets_beyond.body
        );
        assert_eq!(
            credential_sets_beyond.body["total"],
            serde_json::json!(direct_credential_sets)
        );
        assert_eq!(
            credential_sets_beyond.body["credentialSets"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );

        // The merchant user list carries the same filtered total on its page.
        let user_manager = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_ADMIN",
            serde_json::json!(["user:manage"]),
            serde_json::json!([]),
        )
        .await;
        let user_manager_token = mint_session(
            user_manager,
            "MERCHANT_ADMIN",
            Some(merchant_id),
            &["user:manage"],
            &[],
        );
        let merchant_users = call(
            &state,
            "GET",
            "/internal/merchant/users?pageSize=2",
            Some(&user_manager_token),
        )
        .await;
        assert_eq!(merchant_users.status, 200, "{:?}", merchant_users.body);
        let direct_merchant_users: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM users WHERE merchant_id = $1")
                .bind(merchant_id)
                .fetch_one(&state.pools.main)
                .await
                .expect("direct merchant users");
        assert_eq!(
            merchant_users.body["total"],
            serde_json::json!(direct_merchant_users)
        );
        let merchant_users_beyond = call(
            &state,
            "GET",
            "/internal/merchant/users?pageSize=2&page=100000",
            Some(&user_manager_token),
        )
        .await;
        assert_eq!(
            merchant_users_beyond.status, 200,
            "{:?}",
            merchant_users_beyond.body
        );
        assert_eq!(
            merchant_users_beyond.body["total"],
            serde_json::json!(direct_merchant_users)
        );
        assert_eq!(
            merchant_users_beyond.body["users"].as_array().map(Vec::len),
            Some(0)
        );

        // The wallet list carries the same filtered total on its page.
        let wallet_list = call(
            &state,
            "GET",
            "/internal/merchant/wallets?pageSize=2",
            Some(&token),
        )
        .await;
        assert_eq!(wallet_list.status, 200, "{:?}", wallet_list.body);
        let direct_wallet_list: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM wallets WHERE merchant_id = $1")
                .bind(merchant_id)
                .fetch_one(&state.pools.main)
                .await
                .expect("direct merchant wallets");
        assert_eq!(
            wallet_list.body["total"],
            serde_json::json!(direct_wallet_list)
        );
        let wallets_beyond = call(
            &state,
            "GET",
            "/internal/merchant/wallets?pageSize=2&page=100000",
            Some(&token),
        )
        .await;
        assert_eq!(wallets_beyond.status, 200, "{:?}", wallets_beyond.body);
        assert_eq!(
            wallets_beyond.body["total"],
            serde_json::json!(direct_wallet_list)
        );
        assert_eq!(
            wallets_beyond.body["wallets"].as_array().map(Vec::len),
            Some(0)
        );

        // The application list carries the same filtered total on its page.
        let applications = call(
            &state,
            "GET",
            "/internal/merchant/applications?pageSize=2",
            Some(&token),
        )
        .await;
        assert_eq!(applications.status, 200, "{:?}", applications.body);
        let direct_applications: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM applications WHERE merchant_id = $1")
                .bind(merchant_id)
                .fetch_one(&state.pools.main)
                .await
                .expect("direct merchant applications");
        assert_eq!(
            applications.body["total"],
            serde_json::json!(direct_applications)
        );
        let applications_beyond = call(
            &state,
            "GET",
            "/internal/merchant/applications?pageSize=2&page=100000",
            Some(&token),
        )
        .await;
        assert_eq!(
            applications_beyond.status, 200,
            "{:?}",
            applications_beyond.body
        );
        assert_eq!(
            applications_beyond.body["total"],
            serde_json::json!(direct_applications)
        );
        assert_eq!(
            applications_beyond.body["applications"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
        let beyond = call(
            &state,
            "GET",
            "/internal/merchant/payments?pageSize=1&page=100000",
            Some(&token),
        )
        .await;
        assert_eq!(beyond.status, 200, "{:?}", beyond.body);
        assert_eq!(beyond.body["total"], serde_json::json!(direct_total));
        assert_eq!(beyond.body["payments"].as_array().map(Vec::len), Some(0));
        let payments = first.body["payments"].as_array().expect("payments array");
        assert_eq!(payments.len(), 1);
        assert_eq!(payments[0]["merchantId"], merchant_id.to_string());
        assert_eq!(payments[0]["applicationId"], application_id.to_string());
        let cursor = first.body["nextCursor"]
            .as_str()
            .expect("nextCursor on a full page")
            .to_owned();
        let second = call(
            &state,
            "GET",
            &format!("/internal/merchant/payments?pageSize=1&cursor={cursor}"),
            Some(&token),
        )
        .await;
        assert_eq!(second.status, 200);
        let second_payments = second.body["payments"].as_array().expect("payments array");
        assert_eq!(second_payments.len(), 1);
        assert_ne!(
            second_payments[0]["reference"], payments[0]["reference"],
            "the cursor moves past the first row"
        );
        assert!(
            second.body.get("nextCursor").is_some(),
            "a full page keeps carrying a cursor"
        );

        // An unknown filter returns an empty page, not an error.
        let empty = call(
            &state,
            "GET",
            "/internal/merchant/payments?search=zzz-no-such-reference",
            Some(&token),
        )
        .await;
        assert_eq!(empty.status, 200);
        assert_eq!(empty.body["total"], 0);
        assert_eq!(empty.body["payments"].as_array().map(Vec::len), Some(0));

        // A merchant id in the query must never widen the scope.
        let other = Uuid::new_v4();
        let ignored = call(
            &state,
            "GET",
            &format!("/internal/merchant/payments?merchantId={other}"),
            Some(&token),
        )
        .await;
        assert_eq!(ignored.status, 200);
        for payment in ignored.body["payments"].as_array().expect("payments") {
            assert_eq!(payment["merchantId"], merchant_id.to_string());
        }

        for path in [
            "/internal/merchant/wallets?pageSize=1",
            "/internal/merchant/applications?pageSize=1",
            "/internal/merchant/links?pageSize=1",
            "/internal/merchant/cashouts?pageSize=1",
        ] {
            let response = call(&state, "GET", path, Some(&token)).await;
            assert_eq!(response.status, 200, "{path}: {:?}", response.body);
            assert!(response.body["total"].as_i64().is_some(), "{path} total");
            assert!(
                response.body["pageSize"].as_i64().is_some(),
                "{path} pageSize"
            );
        }

        // The overview aggregates the same merchant: attempts, currency breakdown and rate.
        let overview = call(
            &state,
            "GET",
            "/internal/merchant/stats/overview",
            Some(&token),
        )
        .await;
        assert_eq!(overview.status, 200, "{:?}", overview.body);
        assert!(overview.body["currency"].is_string());
        assert!(overview.body["attempts"].as_i64().is_some());
        assert!(overview.body["byStatus"].is_object());
        assert!(overview.body["byCurrency"].is_array());
        assert!(overview.body["successRate"]
            .as_str()
            .is_some_and(|value| value.contains('.')));
        assert!(overview.body["recentPayments"].is_array());

        // Detail routes (dynamic segments) through the real dispatcher.
        let wallet = call(
            &state,
            "GET",
            &format!("/internal/merchant/wallets/{wallet_id}"),
            Some(&token),
        )
        .await;
        assert_eq!(wallet.status, 200, "{:?}", wallet.body);
        assert_eq!(wallet.body["wallet"]["id"], wallet_id.to_string());
        assert!(wallet.body["wallet"]["glAccount"]["currency"].is_string());

        let balance = call(
            &state,
            "GET",
            &format!("/internal/merchant/wallets/{wallet_id}/balance"),
            Some(&token),
        )
        .await;
        assert_eq!(balance.status, 200, "{:?}", balance.body);
        assert!(balance.body["balance"]
            .as_str()
            .is_some_and(|value| value.contains('.')));
        assert!(balance.body["checkpointBalance"].as_str().is_some());

        // The statement export is a CSV response (the month comes from a settled attempt).
        let month: Option<String> = sqlx::query_scalar(
            "SELECT to_char(pa.created_at, 'YYYY-MM') FROM payment_attempts pa \
             JOIN payment_links l ON l.id = pa.link_id \
              WHERE l.wallet_id = $1 AND pa.status = 'SUCCEEDED' \
              ORDER BY pa.created_at DESC LIMIT 1",
        )
        .bind(wallet_id)
        .fetch_optional(&state.pools.main)
        .await
        .expect("statement month");
        if let Some(month) = month {
            let export = csv_call(
                &state,
                &format!("/internal/merchant/wallets/{wallet_id}/statements/{month}/export"),
                &token,
            )
            .await;
            assert_eq!(export.0, 200);
            assert_eq!(export.1.as_deref(), Some("text/csv; charset=utf-8"));
            assert!(export.2.starts_with(
                "reference,created_at,total_charged,commission,net_merchant,currency,status"
            ));
        }
        let invalid = call(
            &state,
            "GET",
            &format!("/internal/merchant/wallets/{wallet_id}/statements/2026-13/export"),
            Some(&token),
        )
        .await;
        assert_eq!(invalid.status, 400);
        assert_eq!(invalid.body["code"], "STATEMENT_MONTH_INVALID");

        let application = call(
            &state,
            "GET",
            &format!("/internal/merchant/applications/{application_id}"),
            Some(&token),
        )
        .await;
        assert_eq!(application.status, 200, "{:?}", application.body);
        assert_eq!(
            application.body["application"]["id"],
            application_id.to_string()
        );

        let link = call(
            &state,
            "GET",
            &format!("/internal/merchant/links/{link_id}"),
            Some(&token),
        )
        .await;
        assert_eq!(link.status, 200, "{:?}", link.body);
        assert_eq!(link.body["link"]["id"], link_id.to_string());

        let attempts = call(
            &state,
            "GET",
            &format!("/internal/merchant/links/{link_id}/attempts"),
            Some(&token),
        )
        .await;
        assert_eq!(attempts.status, 200, "{:?}", attempts.body);
        assert!(attempts.body["attempts"].as_array().is_some());

        // The onboarding and webhook reads answer their envelopes.
        for (path, key) in [
            ("/internal/merchant/onboarding/join-request", "joinRequest"),
            (
                "/internal/merchant/onboarding/kyb-revalidations",
                "revalidations",
            ),
            ("/internal/merchant/onboarding/beneficial-owners", "owners"),
            ("/internal/merchant/webhooks/event-types", "eventTypes"),
            ("/internal/merchant/webhooks/endpoints", "endpoints"),
            ("/internal/merchant/webhooks/deliveries", "deliveries"),
        ] {
            let response = call(&state, "GET", path, Some(&token)).await;
            assert_eq!(response.status, 200, "{path}: {:?}", response.body);
            assert!(response.body.get(key).is_some(), "{path} key {key}");
        }

        delete_user(&state, user_manager).await;
        delete_user(&state, credential_manager).await;
        delete_user(&state, token_manager).await;
        delete_user(&state, user).await;
    }

    #[tokio::test]
    async fn scoped_principals_and_api_tokens_are_rejected() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let Some((merchant_id, application_id, _, _, _)) = populated_merchant(&state).await else {
            eprintln!("SKIP: no populated merchant");
            return;
        };

        // A user restricted to an application cannot read the merchant-wide overview.
        let scoped = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_STAFF",
            serde_json::json!(["merchant:read"]),
            serde_json::json!([application_id.to_string()]),
        )
        .await;
        let token = mint_session(
            scoped,
            "MERCHANT_STAFF",
            Some(merchant_id),
            &["merchant:read"],
            &[application_id],
        );
        let response = call(
            &state,
            "GET",
            "/internal/merchant/stats/overview",
            Some(&token),
        )
        .await;
        assert_eq!(response.status, 403);
        assert_eq!(response.body["code"], "APP_SCOPE_RESTRICTED");

        // The scoped list still answers, narrowed to the application.
        let response = call(
            &state,
            "GET",
            "/internal/merchant/applications",
            Some(&token),
        )
        .await;
        assert_eq!(response.status, 200);
        for application in response.body["applications"]
            .as_array()
            .expect("applications")
        {
            assert_eq!(application["id"], application_id.to_string());
        }

        // Another merchant's wallet is not found, never returned and never leaked.
        let foreign_wallet: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM wallets WHERE merchant_id <> $1 LIMIT 1")
                .bind(merchant_id)
                .fetch_optional(&state.pools.main)
                .await
                .expect("foreign wallet");
        if let Some(foreign_wallet) = foreign_wallet {
            let response = call(
                &state,
                "GET",
                &format!("/internal/merchant/wallets/{foreign_wallet}"),
                Some(&token),
            )
            .await;
            assert_eq!(response.status, 404);
            assert_eq!(response.body["code"], "WALLET_NOT_FOUND");
        }

        // No authority: token management is privileged and never implied by merchant:read.
        let unprivileged = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_STAFF",
            serde_json::json!(["merchant:read"]),
            serde_json::json!([]),
        )
        .await;
        let token = mint_session(
            unprivileged,
            "MERCHANT_STAFF",
            Some(merchant_id),
            &["merchant:read"],
            &[],
        );
        let response = call(&state, "GET", "/internal/merchant/tokens", Some(&token)).await;
        assert_eq!(response.status, 403);
        assert_eq!(response.body["code"], "AUTHORITY_REQUIRED");
        assert_eq!(response.body["details"]["required"][0], "token:manage");

        // A staff session never reaches a merchant route.
        let staff = insert_user(
            &state,
            None,
            "COMPLIANCE",
            serde_json::json!(["merchant:read"]),
            serde_json::json!([]),
        )
        .await;
        let token = mint_session(staff, "COMPLIANCE", None, &["merchant:read"], &[]);
        let response = call(&state, "GET", "/internal/merchant/wallets", Some(&token)).await;
        assert_eq!(response.status, 403);
        assert_eq!(response.body["code"], "MERCHANT_PRINCIPAL_REQUIRED");

        // An API token is confined to `/external/*`.
        let raw = generate_api_token(ExecutionPlane::Live);
        let token_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO access_tokens (id, updated_at, merchant_id, application_id, name, \
                                        token_hash, last_four, scopes, ip_whitelist_enabled, env) \
             VALUES ($1, now(), $2, $3, 'merchant-read-test', $4, 'test', $5::jsonb, false, \
                     'LIVE'::\"GatewayEnvironmentType\")",
        )
        .bind(token_id)
        .bind(merchant_id)
        .bind(application_id)
        .bind(hash_access_token(&raw))
        .bind(serde_json::json!(["payment:read"]))
        .execute(&state.pools.main)
        .await
        .expect("insert access token");
        let response = call(&state, "GET", "/internal/merchant/payments", Some(&raw)).await;
        assert_eq!(response.status, 403);
        assert_eq!(response.body["code"], "API_TOKEN_SCOPE_VIOLATION");
        let response = call(
            &state,
            "GET",
            "/internal/merchant/external/payments/does-not-exist",
            Some(&raw),
        )
        .await;
        assert_eq!(response.status, 404);
        assert_eq!(response.body["code"], "PAYMENT_ATTEMPT_NOT_FOUND");
        sqlx::query("DELETE FROM access_tokens WHERE id = $1")
            .bind(token_id)
            .execute(&state.pools.main)
            .await
            .expect("delete token");

        delete_user(&state, scoped).await;
        delete_user(&state, unprivileged).await;
        delete_user(&state, staff).await;
    }

    #[tokio::test]
    async fn report_engine_reads_and_public_auth_status_answer() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let Some((merchant_id, _, _, _, _)) = populated_merchant(&state).await else {
            eprintln!("SKIP: no populated merchant");
            return;
        };

        // `auth/me` is public (registered before `requireAuthentication`).
        let response = call(&state, "GET", "/internal/merchant/auth/me", None).await;
        assert_eq!(response.status, 200);
        assert_eq!(response.body["platformName"], "Payment Gateway");
        assert_eq!(response.body["suspended"], false);
        assert!(response.body["communication"]["emailConfigured"].is_boolean());

        // A merchant admin holds `report_engine:author` through `merchant:write`.
        let admin = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_ADMIN",
            serde_json::json!(["merchant:write"]),
            serde_json::json!([]),
        )
        .await;
        let token = mint_session(
            admin,
            "MERCHANT_ADMIN",
            Some(merchant_id),
            &["merchant:write"],
            &[],
        );
        for path in [
            "/internal/merchant/report-engine/studio/specs",
            "/internal/merchant/report-engine/studio/needs-migration",
            "/internal/merchant/report-engine/studio/chrome",
            "/internal/merchant/report-engine/studio/chrome/needs-migration",
            "/internal/merchant/report-engine/studio/usage",
        ] {
            let response = call(&state, "GET", path, Some(&token)).await;
            assert_eq!(response.status, 200, "{path}: {:?}", response.body);
        }
        let response = call(
            &state,
            "GET",
            "/internal/merchant/report-engine/studio/usage",
            Some(&token),
        )
        .await;
        assert_eq!(response.body["maxCodes"], 50);
        assert!(response.body["codes"].as_i64().is_some());

        // A staff member with `merchant:write` does not get the authoring line.
        let staff_writer = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_STAFF",
            serde_json::json!(["merchant:write"]),
            serde_json::json!([]),
        )
        .await;
        let token = mint_session(
            staff_writer,
            "MERCHANT_STAFF",
            Some(merchant_id),
            &["merchant:write"],
            &[],
        );
        let response = call(
            &state,
            "GET",
            "/internal/merchant/report-engine/studio/specs",
            Some(&token),
        )
        .await;
        assert_eq!(response.status, 403);
        assert_eq!(response.body["code"], "AUTHORITY_REQUIRED");

        delete_user(&state, admin).await;
        delete_user(&state, staff_writer).await;
    }

    #[test]
    fn every_registered_route_has_a_policy_and_scope() {
        let all = routes();
        assert!(all.len() >= 90, "registered {} routes", all.len());
        for route in &all {
            assert_eq!(route.policy.channel, pg_http::Channel::Merchant);
            let session = route.policy.authn == pg_http::Authn::Session;
            // Authenticated merchant routes are tenant-scoped; the public auth routes are not.
            if session && route.policy.path != "/internal/merchant/auth/me" {
                assert_eq!(
                    route.policy.merchant_scope,
                    pg_http::ScopeRule::Required,
                    "{}",
                    route.key()
                );
                // Logout only needs an authenticated session; every other tenant route names an
                // authority.
                if route.policy.path != "/internal/merchant/auth/logout" {
                    assert!(!route.policy.authorities.is_empty(), "{}", route.key());
                }
            }
            assert!(!route.policy.ts_origin.trim().is_empty());
            assert!(matches!(route.handler, Handler::Custom(_)));
            // The policy must be satisfiable by at least one raw authority.
            let mut registry = pg_http::RouteRegistry::new();
            registry
                .register(route.policy.clone())
                .expect("unique policy");
        }
        // The list is unique.
        let mut keys: Vec<String> = all.iter().map(|route| route.key()).collect();
        let total = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), total, "duplicate mounted route");
    }

    #[test]
    fn body_rule_is_none_for_every_read() {
        for route in routes()
            .into_iter()
            .filter(|route| route.policy.method == "GET")
        {
            assert_eq!(
                route.policy.body,
                pg_http::BodyRule::None,
                "{}",
                route.key()
            );
        }
    }

    /// The route inventory is the contract: every `GET /internal/merchant/*` entry is mounted here
    /// (or by the shell for `/health`) or listed with its deferral reason in the module doc.
    #[test]
    fn every_inventory_merchant_get_is_mounted_or_deferred() {
        use std::collections::BTreeSet;

        // The inventory is a sibling of the crate inside `backend-rs/`.
        let inventory: Value = serde_json::from_str(include_str!(
            "../../../../tests/golden-vectors/route-inventory/routes.json"
        ))
        .expect("route inventory json");
        let inventory_paths: BTreeSet<String> = inventory
            .as_array()
            .expect("inventory array")
            .iter()
            .filter(|entry| entry["method"] == "GET")
            .filter_map(|entry| entry["fullPath"].as_str())
            .filter(|path| path.starts_with("/internal/merchant/"))
            .map(str::to_owned)
            .collect();
        assert_eq!(inventory_paths.len(), 49, "the P4-T02 inventory");

        let mut mounted: BTreeSet<String> = routes()
            .into_iter()
            .filter(|route| route.policy.method == "GET")
            .map(|route| route.policy.path)
            // The sandbox summary is mounted from this module but lives on the sandbox control
            // path, outside the merchant route inventory.
            .filter(|path| path.starts_with("/internal/merchant/"))
            .collect();
        // The P3 shell mounts the channel health route.
        mounted.insert("/internal/merchant/health".to_owned());

        // P7/P5 added both previously deferred GETs (Google callback, POS SSE).
        let deferred: BTreeSet<&str> = BTreeSet::new();

        for path in &mounted {
            assert!(
                inventory_paths.contains(path),
                "{path} is mounted but not in the route inventory"
            );
        }
        for path in &inventory_paths {
            assert!(
                mounted.contains(path) || deferred.contains(path.as_str()),
                "{path} is neither mounted nor deferred with a reason"
            );
        }
        assert_eq!(
            mounted.len() + deferred.len(),
            inventory_paths.len(),
            "mounted and deferred must cover the inventory exactly"
        );
        assert_eq!(mounted.len(), 49, "all merchant GETs plus /health");
        assert!(deferred.is_empty(), "no merchant GET is deferred");
    }

    #[test]
    fn require_scope_helpers_are_exported_for_the_edge() {
        // `require_merchant_scope` is what the dispatcher and the edges share.
        let _ = json_ok(&serde_json::json!({ "ok": true }));
        assert!(require_merchant_session(None).is_err());
    }
    // -----------------------------------------------------------------------------------------
    // P4-T02 follow-up: catalog, autocomplete, transcripts, prompts and attachment bytes
    // -----------------------------------------------------------------------------------------

    const OLD_ENGINE: &str = "0.9.0";
    const SHA: &str = "0000000000000000000000000000000000000000000000000000000000000000";

    fn merchant_spec_json(code: &str) -> Value {
        serde_json::json!({
            "spec_kind": "REPORT_DESCRIPTOR",
            "spec_version": "1.0",
            "report": {
                "code": code,
                "version": 1,
                "category": "MERCHANT_SETTLEMENT",
                "audience_scope": "MERCHANT_FACING",
                "merchant_scope_input_key": "merchantId",
                "classification": "MERCHANT_CONFIDENTIAL"
            },
            "page_layout": {
                "paper_size": "A4",
                "orientation": "PORTRAIT",
                "header_mode": "GLOBAL_DEFAULT",
                "footer_mode": "GLOBAL_DEFAULT"
            },
            "required_assets": [],
            "i18n": {
                "default_locale": "en",
                "prompt_user_when_multi_locale": true,
                "locales": {
                    "en": { "report.title": "Catalog test" },
                    "ar": { "report.title": "اختبار" }
                }
            },
            "inputs": [
                {
                    "key": "merchantId",
                    "label_i18n_key": "report.title",
                    "type": "entity_autocomplete",
                    "autocomplete": { "source": "merchants" }
                },
                {
                    "key": "periodRange",
                    "label_i18n_key": "report.title",
                    "type": "daterange",
                    "validation": { "max_range_days": 30 }
                }
            ],
            "datasets": [{
                "dataset_id": "daily",
                "description": "Daily totals",
                "from_model": "payment_attempts",
                "from_alias": "pa",
                "select": [{
                    "alias": "total",
                    "column": "total_charged_amount",
                    "expression": "COLUMN",
                    "aggregate": "SUM",
                    "format_hint": "CURRENCY_MINOR"
                }],
                "where": {
                    "kind": "GROUP",
                    "logic": "AND",
                    "conditions": [
                        {
                            "kind": "PREDICATE",
                            "column": "merchant_id",
                            "op": "eq",
                            "binding": { "source": "INPUT", "input_key": "merchantId" }
                        },
                        {
                            "kind": "PREDICATE",
                            "column": "created_at",
                            "op": "between",
                            "binding": { "source": "INPUT", "input_key": "periodRange", "range_bound": "BOTH" }
                        }
                    ]
                },
                "limit": 10
            }],
            "transforms": [],
            "sections": [{
                "section_id": "kpi",
                "section_type": "KPI_GRID",
                "title_i18n_key": "report.title",
                "columns": 2,
                "cards": [{
                    "label_i18n_key": "report.title",
                    "dataset_id": "daily",
                    "value_field": "total",
                    "format_hint": "CURRENCY_MINOR"
                }]
            }]
        })
    }

    fn chrome_spec_json(code: &str) -> Value {
        serde_json::json!({
            "spec_kind": "REPORT_CHROME",
            "spec_version": "1.0",
            "chrome": {
                "code": code,
                "name": "Test chrome",
                "chrome_type": "HEADER",
                "height_mm": 22,
                "show_on_first_page": true,
                "border_style": "THIN_RULE"
            },
            "required_assets": [],
            "i18n": { "default_locale": "en", "locales": { "en": {}, "ar": {} } },
            "template": { "html": "<div>test</div>", "scoped_css": "", "used_variables": [] }
        })
    }

    async fn insert_template_spec(state: &AppState, code: &str, engine: &str, user: Uuid) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO report_definition_specs \
                (id, code, version, category, audience_scope, status, is_latest_published, \
                 supported_locales, default_locale, spec_json, spec_sha256, \
                 verification_report_json, created_by_user_id, created_at, updated_at, \
                 engine_version, spec_schema_version) \
             VALUES ($1, $2, 1, 'MERCHANT_SETTLEMENT', 'MERCHANT_FACING', 'PUBLISHED', true, \
                     ARRAY['en','ar'], 'en', $3::jsonb, $4, '{}'::jsonb, $5, now(), now(), $6, '1.0')",
        )
        .bind(id)
        .bind(code)
        .bind(merchant_spec_json(code))
        .bind(SHA)
        .bind(user)
        .bind(engine)
        .execute(&state.pools.main)
        .await
        .expect("insert template spec");
        id
    }

    async fn insert_merchant_spec(
        state: &AppState,
        merchant_id: Uuid,
        code: &str,
        version: i32,
        engine: &str,
        latest: bool,
        user: Uuid,
    ) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO merchant_report_specs \
                (id, merchant_id, code, version, category, status, is_latest_published, \
                 supported_locales, default_locale, spec_json, spec_sha256, \
                 verification_report_json, created_by_user_id, published_by_user_id, \
                 published_at, created_at, updated_at, engine_version, spec_schema_version) \
             VALUES ($1, $2, $3, $4, 'MERCHANT_SETTLEMENT', 'PUBLISHED', $5, \
                     ARRAY['en','ar'], 'en', $6::jsonb, $7, '{}'::jsonb, $8, $8, \
                     CASE WHEN $5 THEN now() ELSE NULL END, now(), now(), $9, '1.0')",
        )
        .bind(id)
        .bind(merchant_id)
        .bind(code)
        .bind(version)
        .bind(latest)
        .bind(merchant_spec_json(code))
        .bind(SHA)
        .bind(user)
        .bind(engine)
        .execute(&state.pools.main)
        .await
        .expect("insert merchant spec");
        id
    }

    async fn insert_chrome_default(
        state: &AppState,
        code: &str,
        chrome_type: &str,
        user: Uuid,
    ) -> Uuid {
        let id = Uuid::new_v4();
        let mut spec = chrome_spec_json(code);
        spec["chrome"]["chrome_type"] = Value::String(chrome_type.to_owned());
        // A previous test or the seed may already own the single default slot for this type.
        sqlx::query(
            "UPDATE report_chrome_specs SET is_default_global = false \
              WHERE chrome_type = $1::\"ReportChromeType\" AND is_default_global",
        )
        .bind(chrome_type)
        .execute(&state.pools.main)
        .await
        .expect("clear the previous chrome default");
        sqlx::query(
            "INSERT INTO report_chrome_specs \
                (id, code, version, name, chrome_type, status, is_default_global, \
                 supported_locales, spec_json, spec_sha256, created_by_user_id, \
                 published_by_user_id, published_at, created_at, updated_at, engine_version, \
                 spec_schema_version) \
             VALUES ($1, $2, 1, 'Test chrome', $3::\"ReportChromeType\", 'PUBLISHED', true, \
                     ARRAY['en','ar'], $4::jsonb, $5, $6, $6, now(), now(), now(), '1.0.0', '1.0')",
        )
        .bind(id)
        .bind(code)
        .bind(chrome_type)
        .bind(spec)
        .bind(SHA)
        .bind(user)
        .execute(&state.pools.main)
        .await
        .expect("insert chrome default");
        id
    }

    async fn insert_merchant_chrome(
        state: &AppState,
        merchant_id: Uuid,
        code: &str,
        engine: &str,
        user: Uuid,
    ) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO merchant_report_chrome_specs \
                (id, merchant_id, code, version, name, chrome_type, status, \
                 is_default_for_merchant, supported_locales, spec_json, spec_sha256, \
                 created_by_user_id, created_at, updated_at, engine_version, spec_schema_version) \
             VALUES ($1, $2, $3, 1, 'Test chrome', 'HEADER'::\"ReportChromeType\", 'PUBLISHED', \
                     false, ARRAY['en','ar'], $4::jsonb, $5, $6, now(), now(), $7, '1.0')",
        )
        .bind(id)
        .bind(merchant_id)
        .bind(code)
        .bind(chrome_spec_json(code))
        .bind(SHA)
        .bind(user)
        .bind(engine)
        .execute(&state.pools.main)
        .await
        .expect("insert merchant chrome");
        id
    }

    async fn delete_report_fixtures(
        state: &AppState,
        merchant_id: Uuid,
        template_id: Uuid,
        spec_ids: &[Uuid],
        chrome_ids: &[Uuid],
        platform_chrome_ids: &[Uuid],
    ) {
        for id in chrome_ids {
            let _ = sqlx::query("DELETE FROM merchant_report_chrome_specs WHERE id = $1")
                .bind(id)
                .execute(&state.pools.main)
                .await;
        }
        for id in spec_ids {
            let _ =
                sqlx::query("DELETE FROM merchant_report_specs WHERE id = $1 AND merchant_id = $2")
                    .bind(id)
                    .bind(merchant_id)
                    .execute(&state.pools.main)
                    .await;
        }
        let _ = sqlx::query("DELETE FROM report_definition_specs WHERE id = $1")
            .bind(template_id)
            .execute(&state.pools.main)
            .await;
        for id in platform_chrome_ids {
            let _ = sqlx::query("DELETE FROM report_chrome_specs WHERE id = $1")
                .bind(id)
                .execute(&state.pools.main)
                .await;
        }
    }

    #[tokio::test]
    async fn catalog_autocomplete_transcripts_and_prompts_answer() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let Some((merchant_id, _, _, _, _)) = populated_merchant(&state).await else {
            eprintln!("SKIP: no populated merchant");
            return;
        };
        let user = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_ADMIN",
            serde_json::json!(["merchant:write"]),
            serde_json::json!([]),
        )
        .await;
        let token = mint_session(
            user,
            "MERCHANT_ADMIN",
            Some(merchant_id),
            &["merchant:write"],
            &[],
        );
        let suffix = Uuid::new_v4().simple().to_string();
        let template_code = format!("catalog-template-{suffix}");
        let own_code = format!("catalog-own-{suffix}");
        let old_code = format!("catalog-old-{suffix}");
        let chrome_old_code = format!("chrome-old-{suffix}");
        let chrome_ok_code = format!("chrome-ok-{suffix}");
        let header_code = format!("platform-header-{suffix}");
        let footer_code = format!("platform-footer-{suffix}");
        let template_id = insert_template_spec(&state, &template_code, "1.0.0", user).await;
        let own_id =
            insert_merchant_spec(&state, merchant_id, &own_code, 1, "1.0.0", true, user).await;
        let old_id =
            insert_merchant_spec(&state, merchant_id, &old_code, 1, OLD_ENGINE, false, user).await;
        let chrome_old =
            insert_merchant_chrome(&state, merchant_id, &chrome_old_code, OLD_ENGINE, user).await;
        let chrome_ok =
            insert_merchant_chrome(&state, merchant_id, &chrome_ok_code, "1.0.0", user).await;
        let header = insert_chrome_default(&state, &header_code, "HEADER", user).await;
        let footer = insert_chrome_default(&state, &footer_code, "FOOTER", user).await;

        // Catalog: the released template and the merchant's own published report.
        let catalog = call(
            &state,
            "GET",
            "/internal/merchant/report-engine/catalog?search=catalog-&pageSize=50",
            Some(&token),
        )
        .await;
        assert_eq!(catalog.status, 200, "{:?}", catalog.body);
        let reports = catalog.body["reports"].as_array().expect("reports");
        let codes: Vec<&str> = reports
            .iter()
            .filter_map(|report| report["code"].as_str())
            .collect();
        assert!(
            codes.contains(&template_code.as_str()),
            "template missing: {codes:?}"
        );
        assert!(
            codes.contains(&own_code.as_str()),
            "own report missing: {codes:?}"
        );
        for report in reports {
            assert!(report["spec"].get("suggested_access").is_none());
            if let Some(datasets) = report["spec"]["datasets"].as_array() {
                for dataset in datasets {
                    assert!(dataset.get("from_model").is_none());
                    assert!(dataset.get("joins").is_none());
                }
            }
        }
        assert!(catalog.body["health"]["brokenChromeSpecs"]
            .as_i64()
            .is_some());

        // Autocomplete: the merchant-safe sources, and the staff sources are refused.
        let app_name: Option<String> =
            sqlx::query_scalar("SELECT name FROM applications WHERE merchant_id = $1 LIMIT 1")
                .bind(merchant_id)
                .fetch_optional(&state.pools.main)
                .await
                .expect("application name");
        if let Some(app_name) = app_name {
            let response = call(
                &state,
                "GET",
                &format!(
                    "/internal/merchant/report-engine/autocomplete/applications?q={}",
                    url::form_urlencoded::byte_serialize(app_name.as_bytes()).collect::<String>()
                ),
                Some(&token),
            )
            .await;
            assert_eq!(response.status, 200, "{:?}", response.body);
            assert!(response.body["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item["label"] == app_name)));
        }
        let currencies = call(
            &state,
            "GET",
            "/internal/merchant/report-engine/autocomplete/currencies?q=ly",
            Some(&token),
        )
        .await;
        assert_eq!(currencies.status, 200);
        assert_eq!(currencies.body["items"][0]["value"], "LYD");
        let forbidden = call(
            &state,
            "GET",
            "/internal/merchant/report-engine/autocomplete/gateways",
            Some(&token),
        )
        .await;
        assert_eq!(forbidden.status, 403);
        assert_eq!(
            forbidden.body["code"],
            "MERCHANT_AUTOCOMPLETE_SOURCE_NOT_ALLOWED"
        );

        // The released transcripts (merchant mode, assets policy).
        let transcript = call(
            &state,
            "GET",
            "/internal/merchant/report-engine/studio/transcript",
            Some(&token),
        )
        .await;
        assert_eq!(transcript.status, 200, "{:?}", transcript.body);
        assert_eq!(transcript.body["contentType"], "text/markdown");
        assert_eq!(
            transcript.body["filename"],
            "report-engine-ai-transcript-v1.1.md"
        );
        let markdown = transcript.body["markdown"].as_str().expect("markdown");
        assert!(markdown.starts_with(
            "# Libyan National Payment Gateway — Merchant Report Authoring Transcript (v1.1)"
        ));
        assert!(!markdown.contains(TEMPLATE_GENERATED_AT));
        let chrome_transcript = call(
            &state,
            "GET",
            "/internal/merchant/report-engine/studio/chrome/transcript",
            Some(&token),
        )
        .await;
        assert_eq!(
            chrome_transcript.status, 200,
            "{:?}",
            chrome_transcript.body
        );
        assert_eq!(
            chrome_transcript.body["filename"],
            "chrome-engine-ai-transcript-v1.1.md"
        );
        assert!(chrome_transcript.body["markdown"]
            .as_str()
            .is_some_and(|markdown| markdown.contains("Merchant Report Branding")));

        // Migration prompts: old specs prompt, compatible specs refuse with 409.
        let prompt = call(
            &state,
            "GET",
            &format!("/internal/merchant/report-engine/studio/specs/{old_id}/migration-prompt"),
            Some(&token),
        )
        .await;
        assert_eq!(prompt.status, 200, "{:?}", prompt.body);
        assert_eq!(
            prompt.body["filename"],
            format!("migrate-{old_code}-v1-to-engine-1.0.0.md")
        );
        assert!(prompt.body["prompt"]
            .as_str()
            .is_some_and(|value| value.starts_with("# Report Descriptor Migration")));
        assert!(prompt.body["prompt"]
            .as_str()
            .is_some_and(|value| value.contains("Target Authoring Transcript")));
        let not_migratable = call(
            &state,
            "GET",
            &format!("/internal/merchant/report-engine/studio/specs/{own_id}/migration-prompt"),
            Some(&token),
        )
        .await;
        assert_eq!(not_migratable.status, 409);
        assert_eq!(
            not_migratable.body["code"],
            "MERCHANT_REPORT_SPEC_NOT_MIGRATABLE"
        );
        let chrome_prompt = call(
            &state,
            "GET",
            &format!(
                "/internal/merchant/report-engine/studio/chrome/{chrome_old}/migration-prompt"
            ),
            Some(&token),
        )
        .await;
        assert_eq!(chrome_prompt.status, 200, "{:?}", chrome_prompt.body);
        assert!(chrome_prompt.body["prompt"]
            .as_str()
            .is_some_and(|value| value.starts_with("# Report Header/Footer Migration")));
        let chrome_not_migratable = call(
            &state,
            "GET",
            &format!("/internal/merchant/report-engine/studio/chrome/{chrome_ok}/migration-prompt"),
            Some(&token),
        )
        .await;
        assert_eq!(chrome_not_migratable.status, 409);
        assert_eq!(
            chrome_not_migratable.body["code"],
            "MERCHANT_REPORT_CHROME_NOT_MIGRATABLE"
        );

        delete_report_fixtures(
            &state,
            merchant_id,
            template_id,
            &[own_id, old_id],
            &[chrome_old, chrome_ok],
            &[header, footer],
        )
        .await;
        delete_user(&state, user).await;
    }

    static ATTACHMENT_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    async fn purge_storage_fixture(state: &AppState, object_id: Uuid, attachment_id: Uuid) {
        let Ok(mut connection) = state.pools.main.acquire().await else {
            return;
        };
        let _ = sqlx::query("SET session_replication_role = replica")
            .execute(&mut *connection)
            .await;
        let _ = sqlx::query("DELETE FROM storage_object_access_logs WHERE object_id = $1")
            .bind(object_id)
            .execute(&mut *connection)
            .await;
        let _ = sqlx::query("DELETE FROM dispute_attachments WHERE id = $1")
            .bind(attachment_id)
            .execute(&mut *connection)
            .await;
        let _ = sqlx::query("DELETE FROM storage_object_locks WHERE object_id = $1")
            .bind(object_id)
            .execute(&mut *connection)
            .await;
        let _ = sqlx::query("DELETE FROM storage_objects WHERE id = $1")
            .bind(object_id)
            .execute(&mut *connection)
            .await;
        let _ = sqlx::query("SET session_replication_role = DEFAULT")
            .execute(&mut *connection)
            .await;
    }

    #[tokio::test]
    async fn dispute_attachment_content_decrypts_the_shared_vault() {
        use pg_objstore::blob_store::{BlobStore, BucketTier, FsBlobStore};
        use pg_objstore::pgos1::{seal_pgos1, KekKeyring};

        let Some(state) = state_or_skip().await else {
            return;
        };
        let dispute: Option<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT d.id, a.merchant_id FROM disputes d \
             JOIN payment_attempts a ON a.id = d.attempt_id LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        .expect("dispute fixture");
        let Some((dispute_id, merchant_id)) = dispute else {
            eprintln!("SKIP: no dispute in the test database");
            return;
        };
        let _guard = ATTACHMENT_ENV_LOCK.lock().await;
        let previous_root = std::env::var("OBJECT_STORAGE_ROOT_DIR").ok();
        let previous_keyring = std::env::var("OBJECT_STORAGE_KEK_KEYRING").ok();
        let previous_daemon = std::env::var("OBJECT_STORAGE_DAEMON_URL").ok();
        let root = std::env::temp_dir().join(format!("pg-object-storage-test-{}", Uuid::new_v4()));
        std::env::set_var("OBJECT_STORAGE_ROOT_DIR", &root);
        std::env::set_var(
            "OBJECT_STORAGE_KEK_KEYRING",
            format!("v1:{}", "11".repeat(32)),
        );
        std::env::remove_var("OBJECT_STORAGE_DAEMON_URL");
        let keyring = KekKeyring::parse(
            "v1:1111111111111111111111111111111111111111111111111111111111111111",
            Some(1),
        )
        .expect("test keyring");

        let object_id = Uuid::new_v4();
        let attachment_id = Uuid::new_v4();
        let plaintext = b"the sealed evidence bytes";
        let (ciphertext, metadata) =
            seal_pgos1(object_id, plaintext, &keyring, None).expect("seal object");
        let store = FsBlobStore::new(root.clone()).await.expect("fs store");
        let storage_key = format!("dispute-evidence-test/{object_id}.bin");
        store
            .put(BucketTier::Hot, &storage_key, &ciphertext)
            .await
            .expect("write blob");

        let wrapped =
            super::object_storage::base64_decode(&metadata.wrapped_dek).expect("wrapped dek");
        let nonce = super::object_storage::base64_decode(&metadata.dek_nonce).expect("dek nonce");
        let prefix =
            super::object_storage::base64_decode(&metadata.stream_prefix).expect("stream prefix");
        sqlx::query(
            "INSERT INTO storage_objects \
                (id, bucket, namespace, storage_key, status, sha256_hex, byte_size, \
                 chunk_size_bytes, chunk_count, detected_mime_type, original_filename, \
                 kek_key_version, wrapped_dek, dek_nonce, stream_nonce_prefix, owner_merchant_id, \
                 uploaded_by_actor_type, uploaded_by_actor_id, required_authority, \
                 confidentiality_tier, metadata, staging_expires_at, activated_at, created_at, \
                 updated_at) \
             VALUES ($1, 'HOT', 'DISPUTE_EVIDENCE', $2, 'ACTIVE', $3, $4, $5, $6, 'image/png', \
                     'evidence.png', 1, $7, $8, $9, $10, 'MERCHANT_USER', $11, 'disputes:read', \
                     'CONFIDENTIAL', '{}'::jsonb, now(), now(), now(), now())",
        )
        .bind(object_id)
        .bind(&storage_key)
        .bind(&metadata.plaintext_sha256)
        .bind(plaintext.len() as i64)
        .bind(metadata.chunk_size as i32)
        .bind(metadata.chunk_count as i32)
        .bind(&wrapped)
        .bind(&nonce)
        .bind(&prefix)
        .bind(merchant_id)
        .bind(format!("merchant-read-test-{merchant_id}"))
        .execute(&state.pools.main)
        .await
        .expect("insert storage object");
        sqlx::query(
            "INSERT INTO storage_object_locks \
                (object_id, holder_type, holder_id, acquired_by_actor_id, acquired_reason) \
             VALUES ($1, 'DISPUTE_ATTACHMENT', $2, 'merchant-read-test', 'DISPUTE_EVIDENCE_UPLOAD')",
        )
        .bind(object_id)
        .bind(attachment_id.to_string())
        .execute(&state.pools.main)
        .await
        .expect("insert lock");
        sqlx::query(
            "INSERT INTO dispute_attachments \
                (id, dispute_id, merchant_id, storage_object_id, label, uploaded_by_id, created_at) \
             VALUES ($1, $2, $3, $4, 'evidence', 'merchant-read-test', now())",
        )
        .bind(attachment_id)
        .bind(dispute_id)
        .bind(merchant_id)
        .bind(object_id)
        .execute(&state.pools.main)
        .await
        .expect("insert attachment");

        let admin = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_ADMIN",
            serde_json::json!(["merchant:write"]),
            serde_json::json!([]),
        )
        .await;
        let admin_token = mint_session(
            admin,
            "MERCHANT_ADMIN",
            Some(merchant_id),
            &["merchant:write"],
            &[],
        );
        let path =
            format!("/internal/merchant/disputes/{dispute_id}/attachments/{attachment_id}/content");
        let response = call(&state, "GET", &path, Some(&admin_token)).await;
        assert_eq!(response.status, 200, "{:?}", response.body);
        // The JSON helper cannot read binary bodies; call the route again through a raw request.
        let request = test::TestRequest::default()
            .uri(&path)
            .header("authorization", format!("Bearer {admin_token}"))
            .to_http_request();
        let response =
            crate::app::dispatch(state.clone(), request, Payload(ntex::http::Payload::None)).await;
        assert_eq!(response.status().as_u16(), 200);
        assert_eq!(
            response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok()),
            Some("image/png")
        );
        assert_eq!(
            response
                .headers()
                .get("content-disposition")
                .and_then(|value| value.to_str().ok()),
            Some("attachment; filename=\"evidence.png\"")
        );
        assert_eq!(
            response
                .headers()
                .get("content-security-policy")
                .and_then(|value| value.to_str().ok()),
            Some("sandbox; default-src 'none'")
        );
        let body = ntex::web::test::read_body(response).await;
        assert_eq!(&body[..], plaintext);

        // A read-only user passes the route authority (payment:read) but not the
        // DISPUTE_EVIDENCE object authority (dispute:respond).
        let reader = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_STAFF",
            serde_json::json!(["merchant:read"]),
            serde_json::json!([]),
        )
        .await;
        let reader_token = mint_session(
            reader,
            "MERCHANT_STAFF",
            Some(merchant_id),
            &["merchant:read"],
            &[],
        );
        let denied = call(&state, "GET", &path, Some(&reader_token)).await;
        assert_eq!(denied.status, 403);
        assert_eq!(denied.body["code"], "STORAGE_ACCESS_DENIED");

        purge_storage_fixture(&state, object_id, attachment_id).await;
        let _ = std::fs::remove_dir_all(&root);
        match previous_root {
            Some(value) => std::env::set_var("OBJECT_STORAGE_ROOT_DIR", value),
            None => std::env::remove_var("OBJECT_STORAGE_ROOT_DIR"),
        }
        match previous_keyring {
            Some(value) => std::env::set_var("OBJECT_STORAGE_KEK_KEYRING", value),
            None => std::env::remove_var("OBJECT_STORAGE_KEK_KEYRING"),
        }
        if let Some(value) = previous_daemon {
            std::env::set_var("OBJECT_STORAGE_DAEMON_URL", value);
        }
        delete_user(&state, admin).await;
        delete_user(&state, reader).await;
    }
    #[tokio::test]
    async fn merchant_overview_wallet_balance_matches_direct_shard_sums() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let Some((merchant_id, _, _, _, _)) = populated_merchant(&state).await else {
            eprintln!("SKIP: no populated merchant");
            return;
        };
        let user = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_STAFF",
            serde_json::json!(["merchant:read"]),
            serde_json::json!([]),
        )
        .await;
        let token = mint_session(
            user,
            "MERCHANT_STAFF",
            Some(merchant_id),
            &["merchant:read"],
            &[],
        );
        let response = call(
            &state,
            "GET",
            "/internal/merchant/stats/overview?period=last_90d&currency=LYD",
            Some(&token),
        )
        .await;
        assert_eq!(response.status, 200, "{:?}", response.body);
        // The overview joins wallets to shard sums in one statement; the reported LYD wallet
        // balance must equal the same natural-sign sum computed independently.
        let rows: Vec<(String, rust_decimal::Decimal)> = sqlx::query_as(
            "SELECT g.account_type::text, COALESCE(SUM(s.current_balance), 0) \
               FROM wallets w
               JOIN gl_accounts g ON g.id = w.gl_account_id
               LEFT JOIN gl_account_shards s ON s.gl_account_id = g.id
              WHERE w.merchant_id = $1 AND btrim(w.currency::text) = 'LYD'
              GROUP BY g.id, g.account_type",
        )
        .bind(merchant_id)
        .fetch_all(&state.pools.main)
        .await
        .expect("wallet shard sums");
        let expected: rust_decimal::Decimal = rows
            .iter()
            .map(|(account_type, stored)| {
                super::wallets::natural_shard_balance(account_type, *stored)
            })
            .sum();
        let reported = response.body["byCurrency"]
            .as_array()
            .and_then(|rows| {
                rows.iter()
                    .find(|row| row["currency"].as_str() == Some("LYD"))
            })
            .and_then(|row| row["walletBalance"].as_str())
            .map(str::to_owned);
        assert_eq!(
            reported,
            Some(pg_types::Money4(expected).to_string()),
            "walletBalance must equal the direct shard sum"
        );
        // The pending cash-out card now rides on the same wallet statement.
        let direct_pending: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM cashout_requests c
               JOIN wallets w ON w.id = c.wallet_id
              WHERE c.merchant_id = $1 AND c.state IN ('PENDING','PROCESSING')
                AND btrim(w.currency::text) = 'LYD'",
        )
        .bind(merchant_id)
        .fetch_one(&state.pools.main)
        .await
        .expect("pending cash-outs");
        assert_eq!(
            response.body["pendingCashouts"].as_str(),
            Some(direct_pending.to_string().as_str()),
            "pendingCashouts must equal the direct count"
        );
        delete_user(&state, user).await;
    }

    #[tokio::test]
    async fn four_eyes_submission_settings_read_three_keys_in_one_statement() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        // Pin the policy, the legacy key and the volume threshold, then remove them again.
        let mut pinned = Vec::new();
        for (key, value) in [
            (
                "join_request.four_eyes_policy",
                r#"{"policy": "ALWAYS", "ownerThresholdPercent": 40}"#,
            ),
            (
                "OD-2",
                r#"{"policy": "NEVER", "ownerThresholdPercent": 10}"#,
            ),
            ("join_request.volume_threshold", r#"{"amount": "777777"}"#),
        ] {
            let id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO platform_settings
                   (id, created_at, updated_at, key, scope, value_json, version, effective_from, source)
                 SELECT $1, now(), now(), $2, 'PLATFORM', $3::jsonb,
                        COALESCE(max(version), 0) + 1, now(), 'ADMIN'
                   FROM platform_settings WHERE key = $2",
            )
            .bind(id)
            .bind(key)
            .bind(value)
            .execute(&state.pools.main)
            .await
            .expect("pin submission setting");
            pinned.push(id);
        }

        let (setting, threshold) =
            super::onboarding_writes::four_eyes_submission_settings(&state.pools.main)
                .await
                .expect("submission settings");
        // Unpin before asserting so a failure cannot leave rows behind on the shared database.
        for id in pinned {
            sqlx::query("DELETE FROM platform_settings WHERE id = $1")
                .bind(id)
                .execute(&state.pools.main)
                .await
                .expect("unpin submission setting");
        }
        assert_eq!(setting.policy, "ALWAYS");
        assert_eq!(setting.owner_threshold_percent.to_string(), "40");
        assert_eq!(
            threshold.map(|value| value.to_string()),
            Some("777777".to_owned())
        );
    }

    #[tokio::test]
    async fn merchant_pos_list_reads_total_with_the_page() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let Some(merchant_id): Option<Uuid> = sqlx::query_scalar(
            "SELECT a.merchant_id FROM pos_terminals p \
               JOIN applications a ON a.id = p.application_id \
              GROUP BY a.merchant_id ORDER BY count(*) DESC LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        .expect("merchant with POS terminals") else {
            eprintln!("SKIP: no merchant owns POS terminals in this database");
            return;
        };
        let user = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_STAFF",
            serde_json::json!(["merchant:read"]),
            serde_json::json!([]),
        )
        .await;
        let token = mint_session(
            user,
            "MERCHANT_STAFF",
            Some(merchant_id),
            &["merchant:read"],
            &[],
        );
        let page = call(
            &state,
            "GET",
            "/internal/merchant/pos/terminals?pageSize=2",
            Some(&token),
        )
        .await;
        let direct: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pos_terminals p \
               JOIN applications a ON a.id = p.application_id WHERE a.merchant_id = $1",
        )
        .bind(merchant_id)
        .fetch_one(&state.pools.main)
        .await
        .expect("direct POS terminals");
        let beyond = call(
            &state,
            "GET",
            "/internal/merchant/pos/terminals?pageSize=2&page=100000",
            Some(&token),
        )
        .await;
        delete_user(&state, user).await;
        assert_eq!(page.status, 200, "{:?}", page.body);
        assert_eq!(beyond.status, 200, "{:?}", beyond.body);
        assert!(direct >= 1, "the chosen merchant owns POS terminals");
        assert_eq!(page.body["total"], serde_json::json!(direct));
        assert_eq!(
            page.body["terminals"].as_array().map(Vec::len),
            Some(usize::try_from(direct.min(2)).unwrap_or(0))
        );
        assert_eq!(beyond.body["total"], serde_json::json!(direct));
        assert_eq!(beyond.body["terminals"].as_array().map(Vec::len), Some(0));
    }

    #[tokio::test]
    async fn merchant_dispute_list_reads_total_with_the_page() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let Some(merchant_id): Option<Uuid> = sqlx::query_scalar(
            "SELECT a.merchant_id FROM disputes d \
               JOIN payment_attempts a ON a.id = d.attempt_id \
              GROUP BY a.merchant_id ORDER BY count(*) DESC LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        .expect("merchant with disputes") else {
            eprintln!("SKIP: no merchant owns disputes in this database");
            return;
        };
        let user = insert_user(
            &state,
            Some(merchant_id),
            "MERCHANT_STAFF",
            serde_json::json!(["payment:read"]),
            serde_json::json!([]),
        )
        .await;
        let token = mint_session(
            user,
            "MERCHANT_STAFF",
            Some(merchant_id),
            &["payment:read"],
            &[],
        );
        let page = call(
            &state,
            "GET",
            "/internal/merchant/disputes?pageSize=2",
            Some(&token),
        )
        .await;
        let direct: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM disputes d \
               JOIN payment_attempts a ON a.id = d.attempt_id WHERE a.merchant_id = $1",
        )
        .bind(merchant_id)
        .fetch_one(&state.pools.main)
        .await
        .expect("direct merchant disputes");
        let beyond = call(
            &state,
            "GET",
            "/internal/merchant/disputes?pageSize=2&page=100000",
            Some(&token),
        )
        .await;
        delete_user(&state, user).await;
        assert_eq!(page.status, 200, "{:?}", page.body);
        assert_eq!(beyond.status, 200, "{:?}", beyond.body);
        assert!(direct >= 1, "the chosen merchant owns disputes");
        assert_eq!(page.body["total"], serde_json::json!(direct));
        assert_eq!(
            page.body["disputes"].as_array().map(Vec::len),
            Some(usize::try_from(direct.min(2)).unwrap_or(0))
        );
        assert_eq!(beyond.body["total"], serde_json::json!(direct));
        assert_eq!(beyond.body["disputes"].as_array().map(Vec::len), Some(0));
    }

    #[tokio::test]
    async fn auth_and_staff_notification_templates_are_seeded_in_one_statement() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        // A rolled-back transaction proves the insert path without touching the shared rows.
        let mut tx = state.pools.main.begin().await.expect("template tx");
        let auth_codes: Vec<String> = super::auth_writes::AUTH_TEMPLATES
            .iter()
            .map(|(code, ..)| (*code).to_owned())
            .collect();
        sqlx::query("DELETE FROM notification_templates WHERE code = ANY($1)")
            .bind(&auth_codes)
            .execute(&mut *tx)
            .await
            .expect("clear auth templates");
        super::auth_writes::ensure_communication_templates(&mut tx, Utc::now())
            .await
            .expect("seed auth templates");
        // A second call must insert nothing (the conflict clause is unchanged).
        super::auth_writes::ensure_communication_templates(&mut tx, Utc::now())
            .await
            .expect("reseed auth templates");

        for (code, channel, subject, en, ar) in super::auth_writes::AUTH_TEMPLATES {
            for (lang, body) in [("EN", en), ("AR", ar)] {
                let row: Option<(String, String, Option<String>, String)> = sqlx::query_as(
                    "SELECT channel::text, lang::text, subject_template, body_template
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
                let (db_channel, db_lang, db_subject, db_body) =
                    row.unwrap_or_else(|| panic!("missing {code}/{channel}/{lang}"));
                assert_eq!(db_channel, channel, "{code}/{lang} channel");
                assert_eq!(db_lang, lang, "{code}/{lang} lang");
                assert_eq!(db_subject.as_deref(), subject, "{code}/{lang} subject");
                assert_eq!(db_body, body, "{code}/{lang} body");
            }
        }
        let seeded: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM notification_templates WHERE code = ANY($1)",
        )
        .bind(&auth_codes)
        .fetch_one(&mut *tx)
        .await
        .expect("auth template count");
        assert_eq!(seeded, 16, "eight codes x two languages, inserted twice");

        sqlx::query("DELETE FROM notification_templates WHERE code = 'STAFF_INVITATION'")
            .execute(&mut *tx)
            .await
            .expect("clear staff template");
        super::auth_writes::ensure_staff_invitation_templates(&mut tx, Utc::now())
            .await
            .expect("seed staff templates");
        super::auth_writes::ensure_staff_invitation_templates(&mut tx, Utc::now())
            .await
            .expect("reseed staff templates");
        let staff: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM notification_templates
              WHERE code = 'STAFF_INVITATION' AND channel = 'EMAIL' AND version = 1",
        )
        .fetch_one(&mut *tx)
        .await
        .expect("staff template count");
        assert_eq!(staff, 2, "one row per language, inserted twice");

        tx.rollback().await.expect("template rollback");
    }
}
