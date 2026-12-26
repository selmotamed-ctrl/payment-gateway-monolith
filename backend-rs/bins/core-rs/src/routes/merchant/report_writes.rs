//! Merchant Report Studio writes (P8-T02, wave 6).
//!
//! Source of truth: `core-back/api/internal/merchantReportEngine.ts` (handler bodies and order) and
//! `core-back/engine/reportStudio/merchantReportEngine.ts` (policy, tier limits, quota, rate limit,
//! suspension). The merchant host catalog is the committed snapshot `report_catalog.json`.
//!
//! | Route | TypeScript |
//! | :--- | :--- |
//! | `POST /internal/merchant/report-engine/studio/verify` | `merchantReportEngine.ts:1174` |
//! | `POST /internal/merchant/report-engine/studio/preview` | `merchantReportEngine.ts:1193` |
//! | `POST /internal/merchant/report-engine/studio/specs` | `merchantReportEngine.ts:1309` |
//! | `POST /internal/merchant/report-engine/studio/specs/:id/publish` | `merchantReportEngine.ts:1530` |
//! | `POST /internal/merchant/report-engine/studio/specs/:id/archive` | `merchantReportEngine.ts:1621` |
//! | `POST /internal/merchant/report-engine/studio/templates/:code/clone` | `merchantReportEngine.ts:1718` |
//! | `POST /internal/merchant/report-engine/studio/chrome` | `merchantReportEngine.ts:896` |
//! | `POST /internal/merchant/report-engine/studio/chrome/:id/archive` | `merchantReportEngine.ts:1031` |
//! | `POST /internal/merchant/report-engine/studio/chrome/:id/set-default` | `merchantReportEngine.ts:1070` |
//! | `POST /internal/merchant/report-engine/catalog/:code/execute` | `merchantReportEngine.ts:1811` |
//!
//! Every route is `Channel::Merchant`, `Authn::Session`, `ScopeRule::Required`, JSON body limit
//! 25,165,824 bytes (the committed route inventory), authorities `report_engine:author` (Studio) and
//! `report_engine:run` (execute), asserted again in the handler exactly like
//! `assertMerchantAuthority`. Publishing/setting a default additionally requires the exact
//! `MERCHANT_ADMIN` role (`requireMerchantAdmin`).
//!
//! # Merchant invariants reproduced here
//!
//! - ownership: every read/update binds `merchant_id = principal.merchant`; another merchant's row
//!   is the route's 404 (`MERCHANT_REPORT_SPEC_NOT_FOUND` / `MERCHANT_REPORT_CHROME_NOT_FOUND`);
//! - `merchant_reports.policy` (`enabled`, `assetsEnabled`), the per-merchant Studio suspension,
//!   the hourly verify counter (execute takes its counter with the executor wiring), the
//!   50-code/20-version quota and the 30/60 hour limits;
//! - merchant-only audience (`MERCHANT_FACING`/`BOTH`), AML-confidential templates refused, merchant
//!   tier limits (6 datasets / 2 joins / 20 selects / 2 windows / 24 sections / 10,000 rows /
//!   92-day bounded range / 256 KiB spec / 2 MiB zip), `validateMerchantReportScope`, the
//!   application-scope refusal for `app_scope_ids` users (`APP_SCOPE_RESTRICTED`);
//! - latest-published uniqueness, previous-version promotion on archive, merge rules on publish
//!   (`MERCHANT_REPORT_NEWER_VERSION_PUBLISHED`), 23505 → the route's 409 conflict code;
//! - engine/spec/transcript versions stamped from the released contract versions, `spec_sha256`
//!   from the canonical content hash (`specHash.ts`), audit rows in the same transaction.
//!
//! # Verification behaviour
//!
//! - **Asset bundles** are implemented in `report_host::assets`: the merchant line hashes the
//!   concatenated file bytes (the TS `storeMerchantAssets` hash), the staff line hashes the
//!   uploaded archive, both are content-addressed, sealed with `pgos1` into the shared vault
//!   (`REPORT_STUDIO_ASSETS`), bound through `storage_object_id` + a `REPORT_ASSET_ENTRY` lock,
//!   and re-read on publish/execute. Pre-v36 local-directory bundles are not readable (the vault
//!   is required; documented deviation).
//! - `verify` runs the same five layers as `verifyAndSimulateReportSpec`: Layer 2 includes the
//!   released `optimizationRule` checks (`INDEXED_FILTER_REQUIRED`, mandatory bounded filters) and
//!   the `EXPLAIN` cost/seq-scan diagnostics; Layer 4 runs the shared section/inline-chrome
//!   sanitizer and the real archive validator; Layer 5 runs the read-only dry run through
//!   `report_host::verify::dry_run_with` and reports `SKIPPED` (never `PASSED`) when an earlier
//!   layer failed. `aiRepairPrompt` is emitted for an invalid report exactly like the TS builder.
//! - Zod **unknown-key stripping**: the stored spec keeps members the TS schema would have stripped
//!   (the schema has no `.strict()`, so TS silently drops them). Applied defaults (`report.version`,
//!   `classification`, `page_layout`, dataset `limit`/aliases, section defaults) are written the way
//!   zod writes them.
//!
//! Deviation candidates reported to the coordinator: the structural/schema subset above and a
//! malformed UUID path segment answering the route's 404 instead of the Prisma 500 (the P4
//! convention).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_domain_auth::Principal;
use pg_report_engine::chrome::ChromeScope;
use pg_report_engine::{
    classify_stored_report_spec, infer_authorities, validate_merchant_scope, validate_spec,
    AuthorityInference, Catalog, CatalogColumn, CatalogModel, Domain, MerchantScopable,
    ReportDiagnostic, ReportSpec, Sensitivity, Severity, StoredSpecInput, VerificationOptions,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::super::report_host::{self, assets as host_assets};
use super::super::write_support::{write_audit_on, AuditActor};
use super::super::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use super::report_catalog::{REPORT_CHROME_TRANSCRIPT_VERSION, REPORT_TRANSCRIPT_VERSION};
use super::report_engine::{
    assert_engine_available, chrome_compatibility, report_compatibility,
    REPORT_CHROME_SPEC_VERSION, REPORT_ENGINE_VERSION, REPORT_SPEC_VERSION,
};
use super::{
    application_scope, assert_merchant_authority, path_segment, path_uuid, require_merchant_session,
};
use crate::http::error_response;
use crate::routes::common::{database_error, json_ok, json_response};
use crate::routes::merchant::tenant::begin_merchant_tx;
use crate::state::AppState;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy, ScopeRule};

/// The exact JSON body limit of every merchant report-engine route (route inventory:
/// `jsonLimitBytes = 25165824`).
const REPORT_JSON_LIMIT: u64 = 25_165_824;

const ORIGIN_VERIFY: &str = "core-back/api/internal/merchantReportEngine.ts:1174";
const ORIGIN_PREVIEW: &str = "core-back/api/internal/merchantReportEngine.ts:1193";
const ORIGIN_SAVE: &str = "core-back/api/internal/merchantReportEngine.ts:1309";
const ORIGIN_PUBLISH: &str = "core-back/api/internal/merchantReportEngine.ts:1530";
const ORIGIN_ARCHIVE: &str = "core-back/api/internal/merchantReportEngine.ts:1621";
const ORIGIN_CLONE: &str = "core-back/api/internal/merchantReportEngine.ts:1718";
const ORIGIN_CHROME_SAVE: &str = "core-back/api/internal/merchantReportEngine.ts:896";
const ORIGIN_CHROME_ARCHIVE: &str = "core-back/api/internal/merchantReportEngine.ts:1031";
const ORIGIN_CHROME_DEFAULT: &str = "core-back/api/internal/merchantReportEngine.ts:1070";
const ORIGIN_EXECUTE: &str = "core-back/api/internal/merchantReportEngine.ts:1811";

const MERCHANT_TIER_MAX_DATASETS: usize = 6;
const MERCHANT_TIER_MAX_JOINS: usize = 2;
const MERCHANT_TIER_MAX_SELECTS: usize = 20;
const MERCHANT_TIER_MAX_WINDOWS: usize = 2;
const MERCHANT_TIER_MAX_SECTIONS: usize = 24;
const MERCHANT_TIER_MAX_ROWS: i64 = 10_000;
const MERCHANT_TIER_MAX_RANGE_DAYS: i64 = 92;
const MERCHANT_TIER_MAX_SPEC_BYTES: usize = 256 * 1024;
const MERCHANT_TIER_MAX_ZIP_BYTES: u64 = 2 * 1024 * 1024;
const MERCHANT_TIER_MAX_CODES: usize = 50;
const MERCHANT_TIER_MAX_VERSIONS_PER_CODE: i64 = 20;

const DEFAULT_VERIFY_PER_HOUR: i64 = 30;

const REPORT_CATEGORIES: [&str; 7] = [
    "FINANCE_LEDGER",
    "MERCHANT_SETTLEMENT",
    "RECONCILIATION",
    "COMPLIANCE_AML",
    "GATEWAY_PERFORMANCE",
    "OPERATIONS_SUPPORT",
    "SECURITY_AUDIT",
];

/// The merchant catalog snapshot (`buildSchemaCatalog()` + `pickMerchantModels()`).
const SNAPSHOT: &str = include_str!("report_catalog.json");

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    let author = super::policy_authorities(&["report_engine:author"]);
    let run = super::policy_authorities(&["report_engine:run"]);
    let author_refs: Vec<&str> = author.iter().map(String::as_str).collect();
    let run_refs: Vec<&str> = run.iter().map(String::as_str).collect();
    vec![
        // Chrome collection before `/chrome/:id/...`: the dispatcher prefers a static path, and the
        // Express router registers `POST /chrome` before the `:id` actions.
        mounted(
            "/internal/merchant/report-engine/studio/verify",
            ORIGIN_VERIFY,
            &author_refs,
            studio_verify,
        ),
        mounted(
            "/internal/merchant/report-engine/studio/preview",
            ORIGIN_PREVIEW,
            &author_refs,
            studio_preview,
        ),
        mounted(
            "/internal/merchant/report-engine/studio/specs",
            ORIGIN_SAVE,
            &author_refs,
            studio_save,
        ),
        mounted(
            "/internal/merchant/report-engine/studio/specs/:id/publish",
            ORIGIN_PUBLISH,
            &author_refs,
            studio_publish,
        ),
        mounted(
            "/internal/merchant/report-engine/studio/specs/:id/archive",
            ORIGIN_ARCHIVE,
            &author_refs,
            studio_archive,
        ),
        mounted(
            "/internal/merchant/report-engine/studio/templates/:code/clone",
            ORIGIN_CLONE,
            &author_refs,
            studio_clone,
        ),
        mounted(
            "/internal/merchant/report-engine/studio/chrome",
            ORIGIN_CHROME_SAVE,
            &author_refs,
            chrome_save,
        ),
        mounted(
            "/internal/merchant/report-engine/studio/chrome/:id/archive",
            ORIGIN_CHROME_ARCHIVE,
            &author_refs,
            chrome_archive,
        ),
        mounted(
            "/internal/merchant/report-engine/studio/chrome/:id/set-default",
            ORIGIN_CHROME_DEFAULT,
            &author_refs,
            chrome_set_default,
        ),
        mounted(
            "/internal/merchant/report-engine/catalog/:code/execute",
            ORIGIN_EXECUTE,
            &run_refs,
            catalog_execute,
        ),
    ]
}

fn mounted(
    path: &str,
    ts_origin: &str,
    authorities: &[&str],
    handler: crate::routes::CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new("POST", path, Channel::Merchant, Authn::Session, ts_origin)
            .authorities(authorities)
            .merchant_scope(ScopeRule::Required)
            .body(BodyRule::Json {
                limit: REPORT_JSON_LIMIT,
            }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Merchant,
    }
}

macro_rules! inner_handler {
    ($name:ident, $inner:path) => {
        fn $name<'a>(
            state: &'a AppState,
            request: &'a HttpRequest,
            principal: Option<&'a Principal>,
            payload: Payload,
        ) -> HandlerFuture<'a> {
            Box::pin(async move {
                match $inner(state, request, principal, payload).await {
                    Ok(response) => response,
                    Err(error) => error_response(request, error),
                }
            })
        }
    };
}

inner_handler!(studio_verify, studio_verify_inner);
inner_handler!(studio_preview, studio_preview_inner);
inner_handler!(studio_save, studio_save_inner);
inner_handler!(studio_publish, studio_publish_inner);
inner_handler!(studio_archive, studio_archive_inner);
inner_handler!(studio_clone, studio_clone_inner);
inner_handler!(chrome_save, chrome_save_inner);
inner_handler!(chrome_archive, chrome_archive_inner);
inner_handler!(chrome_set_default, chrome_set_default_inner);
inner_handler!(catalog_execute, catalog_execute_inner);

pub(crate) fn catalog_execute_for_principal<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        match catalog_execute_inner_with(state, request, principal, payload, true).await {
            Ok(response) => response,
            Err(error) => error_response(request, error),
        }
    })
}

// ---------------------------------------------------------------------------------------------
// Request plumbing (Express `req.body` semantics)
// ---------------------------------------------------------------------------------------------

/// `req.body` after the Express parsers: `Null` when no parser matched (TS `undefined`).
async fn read_json_body(request: &HttpRequest, payload: Payload) -> Result<Value, ApiError> {
    let content_type = request
        .headers()
        .get(ntex::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let Some(content_type) = content_type else {
        return Ok(Value::Null);
    };
    if crate::http::is_json_content_type(content_type) {
        let bytes =
            crate::http::read_payload(payload, crate::http::route_json_limit_for(request)).await?;
        if bytes.is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        return crate::http::parse_json_body_for_path(request.path(), bytes.as_ref());
    }
    if crate::http::is_urlencoded_content_type(content_type) {
        let bytes = crate::http::read_payload(payload, pg_http::limits::URLENCODED_LIMIT).await?;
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

/// `request.body ?? {}`.
async fn read_body_or_empty(request: &HttpRequest, payload: Payload) -> Result<Value, ApiError> {
    match read_json_body(request, payload).await? {
        Value::Null => Ok(Value::Object(Map::new())),
        value => Ok(value),
    }
}

fn body_object(body: &Value) -> Result<&Map<String, Value>, ApiError> {
    body.as_object().ok_or_else(|| {
        invalid_issue(
            &[],
            "invalid_type",
            "Invalid input: expected object, received non-object",
        )
    })
}

/// `Vec<String>` → the `&str` slice sqlx encodes as `text[]`.
fn text_array(values: &[String]) -> Vec<&str> {
    values.iter().map(String::as_str).collect()
}

fn invalid_issue(path: &[&str], code: &str, message: impl Into<String>) -> ApiError {
    ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(json!([{
        "path": path,
        "code": code,
        "message": message.into(),
    }]))
}

/// `.strict()`: unknown keys are a zod `unrecognized_keys` issue.
fn reject_unknown_keys(object: &Map<String, Value>, allowed: &[&str]) -> Result<(), ApiError> {
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(invalid_issue(
                &[],
                "unrecognized_keys",
                format!("Unrecognized key: \"{key}\""),
            ));
        }
    }
    Ok(())
}

fn optional_bool(object: &Map<String, Value>, key: &str) -> Result<Option<bool>, ApiError> {
    match object.get(key) {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(invalid_issue(
            &[key],
            "invalid_type",
            "Invalid input: expected boolean",
        )),
    }
}

fn required_bool(object: &Map<String, Value>, key: &str) -> Result<bool, ApiError> {
    optional_bool(object, key)?.ok_or_else(|| {
        invalid_issue(
            &[key],
            "invalid_type",
            "Invalid input: expected boolean, received undefined",
        )
    })
}

fn optional_string(object: &Map<String, Value>, key: &str) -> Result<Option<String>, ApiError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(invalid_issue(
            &[key],
            "invalid_type",
            "Invalid input: expected string",
        )),
    }
}

/// `specJson: z.union([z.string(), z.record(...)])` → the exact raw text and the parsed value.
///
/// A string is returned untouched even when it is not JSON so `verify` can answer the TS
/// `INVALID_JSON_SYNTAX` verification diagnostic; routes that need a parsed spec call
/// [`require_parsed_spec_json`].
fn spec_json_field(object: &Map<String, Value>) -> Result<(String, Value), ApiError> {
    match object.get("specJson") {
        Some(Value::String(text)) => {
            let parsed = serde_json::from_str::<Value>(text).unwrap_or(Value::Null);
            Ok((text.clone(), parsed))
        }
        Some(Value::Object(_)) => {
            let value = object.get("specJson").cloned().unwrap_or(Value::Null);
            let text = serde_json::to_string(&value).map_err(|_| ApiError::server_error())?;
            Ok((text, value))
        }
        Some(_) => Err(invalid_issue(
            &["specJson"],
            "invalid_type",
            "Invalid input: expected string or object",
        )),
        None => Err(invalid_issue(
            &["specJson"],
            "invalid_type",
            "Invalid input: expected string, received undefined",
        )),
    }
}

/// The parsed value of `specJson`, with the TS `INVALID_JSON_SYNTAX` error for a string that is not
/// JSON (`POST /studio/chrome` parses before validating; the preview maps a parse failure to
/// `SCHEMA_VALIDATION_ERROR` instead, as its handler does).
fn require_parsed_spec_json(
    object: &Map<String, Value>,
    message: &str,
) -> Result<(String, Value), ApiError> {
    let (raw, parsed) = spec_json_field(object)?;
    if parsed.is_null() && raw.trim() != "null" {
        return Err(ApiError::new(400, "INVALID_JSON_SYNTAX", message));
    }
    Ok((raw, parsed))
}

/// `assetsZipBase64` → its decoded byte count (the 2 MiB merchant cap). The archive is decoded and
/// staged by the save/publish path (`report_host::assets`); this helper only enforces the size
/// before the body is parsed further.
fn zip_bytes_of(object: &Map<String, Value>) -> Result<Option<u64>, ApiError> {
    match object.get("assetsZipBase64") {
        None => Ok(None),
        Some(Value::String(text)) if text.is_empty() => Ok(None),
        Some(Value::String(text)) => {
            let bytes = base64_decoded_len(text);
            if bytes > MERCHANT_TIER_MAX_ZIP_BYTES {
                return Err(ApiError::new(
                    400,
                    "MERCHANT_ASSET_ZIP_TOO_LARGE",
                    format!("The asset bundle exceeds {MERCHANT_TIER_MAX_ZIP_BYTES} bytes"),
                ));
            }
            Ok(Some(bytes))
        }
        Some(_) => Err(invalid_issue(
            &["assetsZipBase64"],
            "invalid_type",
            "Invalid input: expected string",
        )),
    }
}

/// `Buffer.from(value, "base64").byteLength` without decoding: base64 is 4 chars → 3 bytes minus
/// the `=` padding.
fn base64_decoded_len(text: &str) -> u64 {
    let compact: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    let padding = compact
        .iter()
        .rev()
        .take_while(|byte| **byte == b'=')
        .count()
        .min(2) as u64;
    ((compact.len() as u64 / 4) * 3).saturating_sub(padding)
}

// ---------------------------------------------------------------------------------------------
// Actor and guards
// ---------------------------------------------------------------------------------------------

/// `actorOf(request)` for the merchant line. TS audits report rows with only `actorId` and `role`
/// (`actorEmail`/`merchantId` stay null), so the audit actor deliberately clears both.
fn merchant_actor(principal: &Principal, request: &HttpRequest) -> AuditActor {
    let id = principal
        .user_id
        .as_deref()
        .and_then(|raw| Uuid::parse_str(raw).ok())
        .unwrap_or_else(Uuid::nil);
    AuditActor {
        id,
        role: principal
            .role
            .clone()
            .unwrap_or_else(|| "MERCHANT_STAFF".to_owned()),
        email: None,
        merchant_id: None,
        request_id: crate::http::request_id(request),
        client_ip: super::super::write_support::client_ip(request),
        user_agent: request
            .headers()
            .get("x-client-user-agent")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
    }
}

fn is_merchant_admin(role: Option<&str>) -> bool {
    role == Some("MERCHANT_ADMIN")
}

fn require_merchant_admin(principal: &Principal) -> Result<(), ApiError> {
    if is_merchant_admin(principal.role.as_deref()) {
        Ok(())
    } else {
        Err(ApiError::new(
            403,
            "MERCHANT_ADMIN_REQUIRED",
            "Only a merchant administrator may publish or set the default header/footer",
        ))
    }
}

// ---------------------------------------------------------------------------------------------
// Merchant catalog snapshot
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    models: Vec<SnapModel>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapModel {
    model_name: String,
    table_name: String,
    domain: String,
    columns: Vec<SnapColumn>,
    #[serde(default)]
    required_authorities: Vec<String>,
    #[serde(default)]
    natural_roles: Vec<String>,
    #[serde(default)]
    confidential_aml_only: bool,
    #[serde(default)]
    merchant_scopable: Option<SnapScopable>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapColumn {
    name: String,
    #[serde(default)]
    sensitivity: String,
    // The compiler needs these: `dbColumnName` (13 columns differ from their name), `type` (bind
    // hints and casts; without it every bind was text and `uuid = text` failed verification),
    // `enumName` (enum casts) and `minorUnitScale` (money scaling).
    #[serde(default)]
    db_column_name: Option<String>,
    #[serde(default, rename = "type")]
    column_type: Option<String>,
    #[serde(default)]
    enum_name: Option<String>,
    #[serde(default)]
    minor_unit_scale: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapScopable {
    merchant_id_column: String,
    #[serde(default)]
    application_id_column: Option<String>,
}

fn snapshot() -> &'static Snapshot {
    static VALUE: OnceLock<Snapshot> = OnceLock::new();
    VALUE.get_or_init(|| serde_json::from_str(SNAPSHOT).unwrap_or(Snapshot { models: Vec::new() }))
}

fn parse_domain(raw: &str) -> Domain {
    match raw {
        "LEDGER" => Domain::Ledger,
        "PAYMENTS" => Domain::Payments,
        "MERCHANTS" => Domain::Merchants,
        "COMPLIANCE_AML" => Domain::ComplianceAml,
        "GATEWAYS" => Domain::Gateways,
        "RECONCILIATION" => Domain::Reconciliation,
        "SECURITY_AUDIT" => Domain::SecurityAudit,
        _ => Domain::Operations,
    }
}

fn parse_sensitivity(raw: &str) -> Sensitivity {
    match raw {
        "PUBLIC" => Sensitivity::Public,
        "CONFIDENTIAL_AML" => Sensitivity::ConfidentialAml,
        "PII_MASKED" => Sensitivity::PiiMasked,
        "FORBIDDEN_SECRET" => Sensitivity::ForbiddenSecret,
        _ => Sensitivity::Internal,
    }
}

fn merchant_catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut catalog = Catalog::new();
        for model in &snapshot().models {
            let mut entry = CatalogModel::new(
                &model.model_name,
                &model.table_name,
                parse_domain(&model.domain),
            );
            for column in &model.columns {
                entry.columns.insert(column.name.clone(), {
                    let mut entry =
                        CatalogColumn::new(&column.name, parse_sensitivity(&column.sensitivity));
                    entry.db_column_name = column.db_column_name.clone();
                    entry.column_type = column.column_type.clone();
                    entry.enum_name = column.enum_name.clone();
                    entry.minor_unit_scale = column.minor_unit_scale;
                    entry
                });
            }
            entry.required_authorities = model.required_authorities.clone();
            entry.natural_roles = model.natural_roles.clone();
            entry.confidential_aml_only = model.confidential_aml_only;
            entry.merchant_scopable =
                model
                    .merchant_scopable
                    .as_ref()
                    .map(|scopable| MerchantScopable {
                        merchant_id_column: scopable.merchant_id_column.clone(),
                        application_id_column: scopable.application_id_column.clone(),
                    });
            catalog = catalog.with_model(entry);
        }
        // `rolesCatalog`, `authoritiesCatalog` and `autocompleteProviders` of the merchant host.
        catalog.roles = vec!["MERCHANT_ADMIN".to_owned(), "MERCHANT_STAFF".to_owned()];
        catalog.authorities = vec![
            "report_engine:run".to_owned(),
            "report_engine:author".to_owned(),
        ];
        catalog.autocomplete_sources = vec![
            "merchants".to_owned(),
            "applications".to_owned(),
            "currencies".to_owned(),
            "payment_links".to_owned(),
            "pos_terminals".to_owned(),
        ];
        catalog
    })
}

fn model_date_column(model: &str) -> Option<&'static str> {
    let entry = snapshot()
        .models
        .iter()
        .find(|entry| entry.table_name == model)?;
    if entry
        .columns
        .iter()
        .any(|column| column.name == "created_at")
    {
        Some("created_at")
    } else if entry.columns.iter().any(|column| column.name == "day") {
        Some("day")
    } else {
        None
    }
}

// ---------------------------------------------------------------------------------------------
// Merchant tier limits (`merchantReportEngine.ts:127`)
// ---------------------------------------------------------------------------------------------

fn tier_error(
    diagnostics: &mut Vec<ReportDiagnostic>,
    path: &str,
    code: &str,
    message: String,
    hint: &str,
) {
    diagnostics.push(ReportDiagnostic::error(1, path, code, message).with_hint(hint));
}

#[allow(clippy::collapsible_if)]
fn collect_range_predicates<'a>(node: Option<&'a Value>, out: &mut Vec<&'a Value>) {
    let Some(node) = node else {
        return;
    };
    match node.get("kind").and_then(Value::as_str) {
        Some("PREDICATE") => out.push(node),
        Some("GROUP") if node.get("logic").and_then(Value::as_str) == Some("AND") => {
            if let Some(Value::Array(conditions)) = node.get("conditions") {
                for condition in conditions {
                    collect_range_predicates(Some(condition), out);
                }
            }
        }
        _ => {}
    }
}

fn parse_js_date(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if let Ok(value) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(value.timestamp_millis());
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return date
            .and_hms_opt(0, 0, 0)
            .map(|value| value.and_utc().timestamp_millis());
    }
    for format in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
    ] {
        if let Ok(value) = NaiveDateTime::parse_from_str(trimmed, format) {
            return Some(value.and_utc().timestamp_millis());
        }
    }
    None
}

/// `daysBetween(start, end) <= maxDays` compared on the raw millisecond delta, so a 92.5-day
/// range is rejected exactly like the TS fractional division.
fn range_within_days(start: &Value, end: &Value, max_days: i64) -> bool {
    let (Some(start), Some(end)) = (
        start.as_str().and_then(parse_js_date),
        end.as_str().and_then(parse_js_date),
    ) else {
        return false;
    };
    end.saturating_sub(start) <= max_days.saturating_mul(24 * 3600 * 1000)
}

fn input_max_range_days(spec: &ReportSpec, input_key: &str) -> i64 {
    spec.inputs
        .iter()
        .find(|input| input.key == input_key)
        .and_then(|input| input.extra.get("validation"))
        .and_then(|validation| validation.get("max_range_days"))
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

fn literal_pair(binding: &Value) -> Option<(Value, Value)> {
    let value = binding.get("value")?;
    if let Value::Array(items) = value {
        return Some((items.first()?.clone(), items.get(1)?.clone()));
    }
    let object = value.as_object()?;
    Some((object.get("start")?.clone(), object.get("end")?.clone()))
}

/// `validateMerchantTierLimits` (E05). Strictly stricter than the staff schema limits.
#[allow(clippy::collapsible_if)]
fn merchant_tier_diagnostics(
    spec: &ReportSpec,
    spec_bytes: Option<usize>,
    zip_bytes: Option<u64>,
) -> Vec<ReportDiagnostic> {
    let mut diagnostics = Vec::new();
    if spec_bytes.is_some_and(|bytes| bytes > MERCHANT_TIER_MAX_SPEC_BYTES) {
        tier_error(
            &mut diagnostics,
            "spec",
            "MERCHANT_SPEC_TOO_LARGE",
            format!("The report spec exceeds {MERCHANT_TIER_MAX_SPEC_BYTES} bytes."),
            "Split the report into smaller reports.",
        );
    }
    if zip_bytes.is_some_and(|bytes| bytes > MERCHANT_TIER_MAX_ZIP_BYTES) {
        tier_error(
            &mut diagnostics,
            "assets.zip",
            "MERCHANT_ASSET_ZIP_TOO_LARGE",
            format!("The asset bundle exceeds {MERCHANT_TIER_MAX_ZIP_BYTES} bytes."),
            "Use smaller assets (the merchant limit is 2 MB).",
        );
    }
    if spec.datasets.len() > MERCHANT_TIER_MAX_DATASETS {
        tier_error(
            &mut diagnostics,
            "datasets",
            "MERCHANT_TOO_MANY_DATASETS",
            format!("At most {MERCHANT_TIER_MAX_DATASETS} datasets are allowed."),
            "Remove datasets or split the report.",
        );
    }
    if spec.sections.len() > MERCHANT_TIER_MAX_SECTIONS {
        tier_error(
            &mut diagnostics,
            "sections",
            "MERCHANT_TOO_MANY_SECTIONS",
            format!("At most {MERCHANT_TIER_MAX_SECTIONS} sections are allowed."),
            "Remove sections.",
        );
    }
    for (index, dataset) in spec.datasets.iter().enumerate() {
        let path = format!("datasets[{index}]({})", dataset.dataset_id);
        if dataset.joins.len() > MERCHANT_TIER_MAX_JOINS {
            tier_error(
                &mut diagnostics,
                &format!("{path}.joins"),
                "MERCHANT_TOO_MANY_JOINS",
                format!("At most {MERCHANT_TIER_MAX_JOINS} joins per dataset are allowed."),
                "Remove joins.",
            );
        }
        if dataset.select.len() > MERCHANT_TIER_MAX_SELECTS {
            tier_error(
                &mut diagnostics,
                &format!("{path}.select"),
                "MERCHANT_TOO_MANY_SELECTS",
                format!("At most {MERCHANT_TIER_MAX_SELECTS} select fields are allowed."),
                "Remove select fields.",
            );
        }
        if dataset.window_fields.len() > MERCHANT_TIER_MAX_WINDOWS {
            tier_error(
                &mut diagnostics,
                &format!("{path}.window_fields"),
                "MERCHANT_TOO_MANY_WINDOWS",
                format!("At most {MERCHANT_TIER_MAX_WINDOWS} window fields are allowed."),
                "Remove window fields.",
            );
        }
        let limit = dataset
            .extra
            .get("limit")
            .and_then(Value::as_i64)
            .unwrap_or(1_000);
        if limit > MERCHANT_TIER_MAX_ROWS {
            tier_error(
                &mut diagnostics,
                &format!("{path}.limit"),
                "MERCHANT_ROW_LIMIT_EXCEEDED",
                format!("The dataset limit exceeds {MERCHANT_TIER_MAX_ROWS} rows."),
                "Lower the limit.",
            );
        }
        let Some(date_column) = model_date_column(&dataset.from_model) else {
            tier_error(
                &mut diagnostics,
                &format!("{path}.from_model"),
                "MERCHANT_DATE_RANGE_UNBOUNDED",
                format!(
                    "Model \"{}\" has no date column for the mandatory bounded range.",
                    dataset.from_model
                ),
                "Use a dated model.",
            );
            continue;
        };
        let mut predicates = Vec::new();
        collect_range_predicates(dataset.where_filter.as_ref(), &mut predicates);
        let date_predicates: Vec<&&Value> = predicates
            .iter()
            .filter(|predicate| {
                predicate.get("column").and_then(Value::as_str) == Some(date_column)
            })
            .collect();
        let mut bounded = false;
        for predicate in &date_predicates {
            if predicate.get("op").and_then(Value::as_str) != Some("between") {
                continue;
            }
            let Some(binding) = predicate.get("binding") else {
                continue;
            };
            match binding.get("source").and_then(Value::as_str) {
                Some("INPUT") => {
                    let input_key = binding
                        .get("input_key")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let max_range = input_max_range_days(spec, input_key);
                    if max_range > 0 && max_range <= MERCHANT_TIER_MAX_RANGE_DAYS {
                        bounded = true;
                    }
                }
                Some("LITERAL") => {
                    if let Some((start, end)) = literal_pair(binding) {
                        if range_within_days(&start, &end, MERCHANT_TIER_MAX_RANGE_DAYS) {
                            bounded = true;
                        }
                    }
                }
                _ => {}
            }
        }
        if !bounded {
            let lower = date_predicates.iter().find(|predicate| {
                matches!(
                    predicate.get("op").and_then(Value::as_str),
                    Some("gte" | "gt")
                )
            });
            let upper = date_predicates.iter().find(|predicate| {
                matches!(
                    predicate.get("op").and_then(Value::as_str),
                    Some("lte" | "lt")
                )
            });
            if let (Some(lower), Some(upper)) = (lower, upper) {
                let lower_binding = lower.get("binding");
                let upper_binding = upper.get("binding");
                if let (Some(lower_binding), Some(upper_binding)) = (lower_binding, upper_binding) {
                    let lower_source = lower_binding.get("source").and_then(Value::as_str);
                    let upper_source = upper_binding.get("source").and_then(Value::as_str);
                    if lower_source == Some("INPUT") && upper_source == Some("INPUT") {
                        let lower_key = lower_binding
                            .get("input_key")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        let upper_key = upper_binding
                            .get("input_key")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        if lower_key == upper_key
                            && lower_binding.get("range_bound").and_then(Value::as_str)
                                == Some("START")
                            && upper_binding.get("range_bound").and_then(Value::as_str)
                                == Some("END")
                        {
                            let max_range = input_max_range_days(spec, lower_key);
                            if max_range > 0 && max_range <= MERCHANT_TIER_MAX_RANGE_DAYS {
                                bounded = true;
                            }
                        }
                    } else if lower_source == Some("LITERAL") && upper_source == Some("LITERAL") {
                        let lower_value =
                            lower_binding.get("value").cloned().unwrap_or(Value::Null);
                        let upper_value =
                            upper_binding.get("value").cloned().unwrap_or(Value::Null);
                        if range_within_days(
                            &lower_value,
                            &upper_value,
                            MERCHANT_TIER_MAX_RANGE_DAYS,
                        ) {
                            bounded = true;
                        }
                    }
                }
            }
        }
        if !bounded {
            tier_error(
                &mut diagnostics,
                &format!("{path}.where"),
                "MERCHANT_DATE_RANGE_UNBOUNDED",
                format!(
                    "Every merchant dataset must bound {date_column} to at most {MERCHANT_TIER_MAX_RANGE_DAYS} days."
                ),
                &format!(
                    "Add a between predicate on {date_column} bound to a daterange input with validation.max_range_days <= {MERCHANT_TIER_MAX_RANGE_DAYS}."
                ),
            );
        }
    }
    diagnostics
}

// ---------------------------------------------------------------------------------------------
// Structural subset, i18n completeness and assets (Layer 1/4)
// ---------------------------------------------------------------------------------------------

fn schema_error(diagnostics: &mut Vec<ReportDiagnostic>, path: &str, message: &str) {
    diagnostics.push(ReportDiagnostic::error(
        1,
        path,
        "SCHEMA_VALIDATION_ERROR",
        message.to_owned(),
    ));
}

fn kebab_code(value: &str) -> bool {
    if !(3..=64).contains(&value.len()) {
        return false;
    }
    value.split('-').all(|segment| {
        !segment.is_empty()
            && segment
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
    })
}

/// The zod constraints the typed [`ReportSpec`] view cannot enforce (required root members,
/// literal versions, non-empty datasets/sections, category/audience enums).
pub(crate) fn structural_diagnostics(spec: &ReportSpec, raw: &Value) -> Vec<ReportDiagnostic> {
    let mut diagnostics = Vec::new();
    match raw.get("spec_kind").and_then(Value::as_str) {
        Some("REPORT_DESCRIPTOR") => {}
        Some(other) => schema_error(
            &mut diagnostics,
            "spec_kind",
            &format!("Invalid literal value: expected \"REPORT_DESCRIPTOR\", received \"{other}\""),
        ),
        None => schema_error(&mut diagnostics, "spec_kind", "Required"),
    }
    match raw.get("spec_version").and_then(Value::as_str) {
        Some(REPORT_SPEC_VERSION) => {}
        Some(other) => schema_error(
            &mut diagnostics,
            "spec_version",
            &format!(
                "Invalid literal value: expected \"{REPORT_SPEC_VERSION}\", received \"{other}\""
            ),
        ),
        None => schema_error(&mut diagnostics, "spec_version", "Required"),
    }
    let Some(report) = spec.report.as_ref() else {
        schema_error(&mut diagnostics, "report", "Required");
        return diagnostics;
    };
    if !kebab_code(&report.code) {
        schema_error(
            &mut diagnostics,
            "report.code",
            "Must be kebab-case, 3-64 characters, e.g. merchant-daily-settlement-summary",
        );
    }
    match report.category.as_deref() {
        Some(category) if REPORT_CATEGORIES.contains(&category) => {}
        Some(other) => schema_error(
            &mut diagnostics,
            "report.category",
            &format!("Invalid enum value: \"{other}\""),
        ),
        None => schema_error(&mut diagnostics, "report.category", "Required"),
    }
    if !report.audience_scope.is_known() {
        schema_error(
            &mut diagnostics,
            "report.audience_scope",
            "Invalid enum value; expected BACKOFFICE_INTERNAL, MERCHANT_FACING or BOTH",
        );
    }
    if spec.datasets.is_empty() {
        schema_error(
            &mut diagnostics,
            "datasets",
            "Array must contain at least 1 element(s)",
        );
    }
    if spec.sections.is_empty() {
        schema_error(
            &mut diagnostics,
            "sections",
            "Array must contain at least 1 element(s)",
        );
    }
    for (index, dataset) in spec.datasets.iter().enumerate() {
        if dataset.select.is_empty() {
            schema_error(
                &mut diagnostics,
                &format!("datasets[{index}].select"),
                "Array must contain at least 1 element(s)",
            );
        }
    }
    diagnostics
}

pub(crate) fn locales_of(spec: &ReportSpec) -> Map<String, Value> {
    spec.extra
        .get("i18n")
        .and_then(|i18n| i18n.get("locales"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// `Object.keys(spec.i18n.locales)` in the stored order.
fn locale_keys(value: &Value) -> Vec<String> {
    value
        .get("i18n")
        .and_then(|i18n| i18n.get("locales"))
        .and_then(Value::as_object)
        .map(|locales| locales.keys().cloned().collect())
        .unwrap_or_default()
}

pub(crate) fn default_locale_of(value: &Value) -> String {
    value
        .get("i18n")
        .and_then(|i18n| i18n.get("default_locale"))
        .and_then(Value::as_str)
        .unwrap_or("en")
        .to_owned()
}

fn translation_missing(locales: &Map<String, Value>, locale: &str, key: &str) -> bool {
    locales
        .get(locale)
        .and_then(Value::as_object)
        .and_then(|dictionary| dictionary.get(key))
        .and_then(Value::as_str)
        .is_none_or(|value| value.trim().is_empty())
}

fn html_template_tokens(template: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        let token = after[..end].trim();
        if let Some(key) = token.strip_prefix("$t.") {
            tokens.push(key.trim().to_owned());
        }
        rest = &after[end + 2..];
    }
    tokens
}

pub(crate) fn i18n_diagnostics(spec: &ReportSpec) -> Vec<ReportDiagnostic> {
    let mut diagnostics = Vec::new();
    let locales = locales_of(spec);
    if !locales.contains_key("en") || !locales.contains_key("ar") {
        diagnostics.push(ReportDiagnostic::error(
            1,
            "i18n.locales",
            "MISSING_DEFAULT_LOCALE_AR",
            "i18n.locales MUST contain at least 'en' (English) and 'ar' (Arabic) translations.",
        ));
    }
    let declared: Vec<&String> = locales.keys().collect();
    let mut referenced: Vec<(String, String)> = Vec::new();
    for (index, input) in spec.inputs.iter().enumerate() {
        if let Some(key) = input.extra.get("label_i18n_key").and_then(Value::as_str) {
            referenced.push((key.to_owned(), format!("inputs[{index}].label_i18n_key")));
        }
        for (member, path) in [
            ("help_i18n_key", "help_i18n_key"),
            ("placeholder_i18n_key", "placeholder_i18n_key"),
        ] {
            if let Some(key) = input.extra.get(member).and_then(Value::as_str) {
                referenced.push((key.to_owned(), format!("inputs[{index}].{path}")));
            }
        }
    }
    for (index, section) in spec.sections.iter().enumerate() {
        let path = format!("sections[{index}]({})", section.section_id);
        if let Some(key) = section.title_i18n_key.as_deref() {
            referenced.push((key.to_owned(), format!("{path}.title_i18n_key")));
        }
        if let Some(key) = section.subtitle_i18n_key.as_deref() {
            referenced.push((key.to_owned(), format!("{path}.subtitle_i18n_key")));
        }
        for (card_index, card) in section.cards.iter().enumerate() {
            if let Some(key) = card.extra.get("label_i18n_key").and_then(Value::as_str) {
                referenced.push((
                    key.to_owned(),
                    format!("{path}.cards[{card_index}].label_i18n_key"),
                ));
            }
        }
        for (column_index, column) in section.columns.list().iter().enumerate() {
            if let Some(key) = column.header_i18n_key.as_deref() {
                referenced.push((
                    key.to_owned(),
                    format!("{path}.columns[{column_index}].header_i18n_key"),
                ));
            }
        }
        for (series_index, series) in section.series.iter().enumerate() {
            if let Some(key) = series.label_i18n_key.as_deref() {
                referenced.push((
                    key.to_owned(),
                    format!("{path}.series[{series_index}].label_i18n_key"),
                ));
            }
        }
        if let Some(key) = section
            .extra
            .get("x_label_i18n_key")
            .and_then(Value::as_str)
        {
            referenced.push((key.to_owned(), format!("{path}.x_label_i18n_key")));
        }
        for (node_index, node) in section.nodes.iter().enumerate() {
            if let Some(key) = node.label_i18n_key.as_deref() {
                referenced.push((
                    key.to_owned(),
                    format!("{path}.nodes[{node_index}].label_i18n_key"),
                ));
            }
        }
        for (edge_index, edge) in section.edges.iter().enumerate() {
            if let Some(key) = edge.extra.get("label_i18n_key").and_then(Value::as_str) {
                referenced.push((
                    key.to_owned(),
                    format!("{path}.edges[{edge_index}].label_i18n_key"),
                ));
            }
        }
        if let Some(template) = section.html_template.as_deref() {
            for key in html_template_tokens(template) {
                referenced.push((key, format!("{path}.html_template")));
            }
        }
        if let Some(key) = section
            .extra
            .get("caption_i18n_key")
            .and_then(Value::as_str)
        {
            referenced.push((key.to_owned(), format!("{path}.caption_i18n_key")));
        }
        if matches!(
            section.section_type,
            pg_report_engine::SectionType::Chart | pg_report_engine::SectionType::DataTable
        ) && section.subtitle_i18n_key.is_none()
        {
            let kind = if section.section_type == pg_report_engine::SectionType::Chart {
                "Chart"
            } else {
                "Table"
            };
            diagnostics.push(
                ReportDiagnostic::warning(
                    1,
                    format!("{path}.subtitle_i18n_key"),
                    "MISSING_SECTION_DESCRIPTION",
                    format!("{kind} \"{}\" has no subtitle/description.", section.section_id),
                )
                .with_hint(
                    "Add a short subtitle_i18n_key that describes what the section shows; the Studio renders it between the title and the chart/table.",
                ),
            );
        }
    }
    let seen: BTreeSet<&str> = declared.iter().map(|value| value.as_str()).collect();
    for (key, path) in &referenced {
        if key.is_empty() {
            continue;
        }
        for locale in &seen {
            if translation_missing(&locales, locale, key) {
                diagnostics.push(
                    ReportDiagnostic::error(
                        1,
                        format!("i18n.locales.{locale}[\"{key}\"]"),
                        "MISSING_I18N_KEY_FOR_LOCALE",
                        format!(
                            "Translation key \"{key}\" (referenced at {path}) is missing or empty in locale \"{locale}\"."
                        ),
                    )
                    .with_hint(format!(
                        "Add a non-empty translation for \"{key}\" inside i18n.locales.{locale}."
                    )),
                );
            }
        }
    }
    diagnostics
}

// ---------------------------------------------------------------------------------------------
// Verification report
// ---------------------------------------------------------------------------------------------

const LAYER_NAMES: [&str; 5] = [
    "Layer 1: Zod Schema & Bilingual (en+ar) i18n Completeness",
    "Layer 2: Read-Only AST Safety, Partition Pruning & EXPLAIN Cost",
    "Layer 3: Automatic Authority Inference & Conflict Detection",
    "Layer 4: HTML/CSS/SVG Sanitizer & .zip Asset Bundle Verification",
    "Layer 5: Read-Only Dry-Run Simulation",
];

pub(crate) fn layer_scorecard(
    diagnostics: &[ReportDiagnostic],
    spec_missing: bool,
    dry_run_ran: bool,
) -> Value {
    let first_error_layer = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.severity == Severity::Error)
        .map(|diagnostic| diagnostic.layer);
    let layers: Vec<Value> = LAYER_NAMES
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let layer = (index + 1) as u8;
            let layer_diagnostics: Vec<&ReportDiagnostic> = diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.layer == layer)
                .collect();
            let error_count = layer_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.severity == Severity::Error)
                .count();
            let warning_count = layer_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.severity == Severity::Warning)
                .count();
            let status = if (spec_missing && layer > 1)
                || (layer == 5
                    && (!dry_run_ran || first_error_layer.is_some_and(|first| first < 5)))
            {
                "SKIPPED"
            } else if error_count > 0 {
                "FAILED"
            } else {
                "PASSED"
            };
            json!({
                "layer": layer,
                "name": name,
                "passed": status == "PASSED",
                "status": status,
                "errorCount": error_count,
                "warningCount": warning_count,
            })
        })
        .collect();
    Value::Array(layers)
}

pub(crate) fn diagnostics_json(diagnostics: &[ReportDiagnostic]) -> Value {
    serde_json::to_value(diagnostics).unwrap_or_else(|_| Value::Array(Vec::new()))
}

pub(crate) fn inference_json(inference: &AuthorityInference) -> Value {
    serde_json::to_value(inference).unwrap_or(Value::Null)
}

fn build_verification(
    raw_spec_json: &str,
    spec_version: Option<&str>,
    inference: Option<&AuthorityInference>,
    verified_assets: &[host_assets::VerifiedAsset],
    diagnostics: &[ReportDiagnostic],
    spec_missing: bool,
    dry_run_ran: bool,
) -> Value {
    let valid = diagnostics
        .iter()
        .all(|diagnostic| diagnostic.severity != Severity::Error);
    let assets: Vec<Value> = verified_assets
        .iter()
        .map(|asset| {
            json!({
                "assetKey": asset.asset_key,
                "fileName": asset.file_name,
                "mimeType": asset.mime_type,
                "sha256": asset.sha256,
                "bytes": asset.bytes,
            })
        })
        .collect();
    let mut report = json!({
        "valid": valid,
        "specVersion": spec_version,
        "layers": layer_scorecard(diagnostics, spec_missing, dry_run_ran),
        "authorityInference": inference.map_or(Value::Null, inference_json),
        "verifiedAssets": assets,
        "diagnostics": diagnostics_json(diagnostics),
    });
    if !valid {
        if let Some(object) = report.as_object_mut() {
            object.insert(
                "aiRepairPrompt".to_owned(),
                Value::String(pg_report_engine::build_report_repair_prompt(
                    raw_spec_json,
                    diagnostics,
                )),
            );
        }
    }
    report
}

/// `verifyMerchantSpec`: engine diagnostics + merchant tier limits + merchant policy diagnostics.
///
/// `zip_attached` and `files` describe the supplied archive: an assetless spec still gets real
/// `REQUIRED_ASSET_MISSING_FROM_ZIP` diagnostics when it declares assets. When `dry_run` is true
/// (the route path) the Layer 5 read-only simulation runs exactly like
/// `verifyAndSimulateReportSpec`; the cfg-test wrapper `verify_merchant_spec` keeps it `SKIPPED`.
async fn verify_merchant_spec_with_dry_run(
    raw_spec_json: &str,
    spec_bytes: usize,
    zip_attached: bool,
    assets_enabled: bool,
    files: &BTreeMap<String, Vec<u8>>,
    dry_run: bool,
) -> Value {
    let mut diagnostics: Vec<ReportDiagnostic> = Vec::new();
    let parsed = match serde_json::from_str::<Value>(raw_spec_json) {
        Ok(value) => value,
        Err(error) => {
            diagnostics.push(
                ReportDiagnostic::error(
                    1,
                    "<root>",
                    "INVALID_JSON_SYNTAX",
                    format!("Spec file is not valid JSON: {error}"),
                )
                .with_hint("Return valid, parseable JSON without markdown commentary outside the JSON block."),
            );
            return build_verification(raw_spec_json, None, None, &[], &diagnostics, true, false);
        }
    };
    let normalized = pg_report_engine::normalize_spec(parsed);
    let spec: ReportSpec = match serde_json::from_value(normalized.clone()) {
        Ok(spec) => spec,
        Err(error) => {
            diagnostics.push(ReportDiagnostic::error(
                1,
                "<root>",
                "SCHEMA_VALIDATION_ERROR",
                format!("The report spec does not match the current schema: {error}"),
            ));
            return build_verification(raw_spec_json, None, None, &[], &diagnostics, true, false);
        }
    };

    diagnostics.extend(structural_diagnostics(&spec, &normalized));
    diagnostics.extend(i18n_diagnostics(&spec));
    diagnostics.extend(validate_spec(
        &spec,
        merchant_catalog(),
        &VerificationOptions::default(),
    ));
    diagnostics.extend(pg_report_engine::validate_query_safety(
        &spec,
        merchant_catalog(),
    ));
    // Layer 4: the same section/inline-chrome sanitizer the staff verifier runs.
    diagnostics.extend(report_host::verify::section_markup_diagnostics(&spec));
    diagnostics.extend(report_host::verify::inline_chrome_markup_diagnostics(&spec));
    let inference = infer_authorities(&spec, merchant_catalog());
    for conflict in &inference.conflict_details {
        diagnostics.push(
            ReportDiagnostic::warning(
                3,
                "datasets",
                conflict.code.clone(),
                conflict.message.clone(),
            )
            .with_hint(conflict.resolution_hint.clone()),
        );
    }
    diagnostics.extend(merchant_tier_diagnostics(&spec, Some(spec_bytes), None));

    if !matches!(
        spec.audience(),
        pg_report_engine::AudienceScope::MerchantFacing | pg_report_engine::AudienceScope::Both
    ) {
        diagnostics.push(
            ReportDiagnostic::error(
                1,
                "report.audience_scope",
                "MERCHANT_REPORT_AUDIENCE_INVALID",
                "A merchant-authored report must use audience_scope MERCHANT_FACING (or BOTH).",
            )
            .with_hint("Set report.audience_scope to \"MERCHANT_FACING\"."),
        );
    }
    if !assets_enabled && (!spec.required_assets().is_empty() || zip_attached) {
        diagnostics.push(
            ReportDiagnostic::error(
                1,
                "required_assets",
                "MERCHANT_REPORT_ASSETS_DISABLED",
                "Merchant report asset bundles are disabled by platform policy.",
            )
            .with_hint("Remove required_assets and do not upload an asset bundle; the platform policy currently rejects them."),
        );
    }
    let (verified_assets, asset_diagnostics) = host_assets::verify_extracted_assets(
        &spec.required_assets(),
        files,
        MERCHANT_TIER_MAX_ZIP_BYTES.min(1024 * 1024),
        &|html: &str, css: &str, path: &str| validate_safe_html_and_css(html, css, path),
    );
    diagnostics.extend(asset_diagnostics);
    let mut dry_run_ran = false;
    if dry_run
        && !diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        let limits = report_host::host_snapshot().host.merchant_view().limits;
        diagnostics.extend(
            report_host::verify::dry_run_with(
                &spec,
                files,
                merchant_catalog(),
                limits.max_explain_cost,
                limits.max_seq_scan_cost,
            )
            .await,
        );
        dry_run_ran = true;
    }

    build_verification(
        raw_spec_json,
        spec.version.as_deref(),
        Some(&inference),
        &verified_assets,
        &diagnostics,
        false,
        dry_run_ran,
    )
}

/// The pure (no database) test entry point: the static layers only (Layer 5 stays `SKIPPED`).
#[cfg(test)]
fn verify_merchant_spec(
    raw_spec_json: &str,
    spec_bytes: usize,
    zip_attached: bool,
    assets_enabled: bool,
    files: &BTreeMap<String, Vec<u8>>,
) -> Value {
    block_on(verify_merchant_spec_with_dry_run(
        raw_spec_json,
        spec_bytes,
        zip_attached,
        assets_enabled,
        files,
        false,
    ))
}

#[cfg(test)]
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    use std::task::{Context, Poll};
    let waker = std::task::Waker::noop();
    let mut context = Context::from_waker(waker);
    let mut future = Box::pin(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => std::thread::sleep(std::time::Duration::from_millis(1)),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Merchant policy, quota and rate limit
// ---------------------------------------------------------------------------------------------

fn env_limit(key: &str, fallback: i64) -> i64 {
    std::env::var(key)
        .ok()
        .and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(fallback)
}

/// `assertMerchantRateLimit`: count the last hour, then record the attempt (a rejected body still
/// consumes a verify budget in TS, so the event is written before the body is parsed).
async fn assert_rate_limit(
    state: &AppState,
    merchant_id: Uuid,
    action: &str,
    limit: i64,
) -> Result<(), ApiError> {
    let since = Utc::now() - chrono::Duration::hours(1);
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM merchant_report_rate_events
          WHERE merchant_id = $1 AND action = $2 AND created_at >= $3",
    )
    .bind(merchant_id)
    .bind(action)
    .bind(since)
    .fetch_one(&state.pools.main)
    .await
    .map_err(database_error)?;
    if count >= limit {
        return Err(ApiError::new(
            429,
            "MERCHANT_REPORT_RATE_LIMITED",
            format!("The merchant {action} limit ({limit}/hour) is exhausted"),
        ));
    }
    sqlx::query(
        "INSERT INTO merchant_report_rate_events (id, merchant_id, action, created_at)
         VALUES ($1, $2, $3, now())",
    )
    .bind(pg_types::new_v7())
    .bind(merchant_id)
    .bind(action)
    .execute(&state.pools.main)
    .await
    .map_err(database_error)?;
    Ok(())
}

/// `assertMerchantQuota`: 50 distinct codes and 20 versions per code.
async fn assert_quota(state: &AppState, merchant_id: Uuid, code: &str) -> Result<(), ApiError> {
    let codes: Vec<String> = sqlx::query_scalar(
        "SELECT code FROM merchant_report_specs WHERE merchant_id = $1 GROUP BY code",
    )
    .bind(merchant_id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let is_new_code = !code.is_empty() && !codes.iter().any(|existing| existing == code);
    if codes.len() >= MERCHANT_TIER_MAX_CODES && (code.is_empty() || is_new_code) {
        return Err(ApiError::new(
            429,
            "MERCHANT_REPORT_QUOTA_EXHAUSTED",
            format!("The merchant report-code quota ({MERCHANT_TIER_MAX_CODES}) is exhausted"),
        ));
    }
    if !code.is_empty() {
        let versions: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM merchant_report_specs WHERE merchant_id = $1 AND code = $2",
        )
        .bind(merchant_id)
        .bind(code)
        .fetch_one(&state.pools.main)
        .await
        .map_err(database_error)?;
        if versions >= MERCHANT_TIER_MAX_VERSIONS_PER_CODE {
            return Err(ApiError::new(
                429,
                "MERCHANT_REPORT_VERSION_QUOTA_EXHAUSTED",
                format!(
                    "The version quota ({MERCHANT_TIER_MAX_VERSIONS_PER_CODE}) for this report code is exhausted"
                ),
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Compatibility helpers
// ---------------------------------------------------------------------------------------------

fn compatibility_api_error(subject: &str, id: &str, compatibility: &Value) -> ApiError {
    let needs_migration =
        compatibility.get("status").and_then(Value::as_str) == Some("NEEDS_MIGRATION");
    let status = if needs_migration { 409 } else { 422 };
    let code = match (subject, needs_migration) {
        ("CHROME", true) => "REPORT_CHROME_NEEDS_MIGRATION",
        ("CHROME", false) => "REPORT_CHROME_SPEC_INVALID",
        (_, true) => "REPORT_NEEDS_MIGRATION",
        (_, false) => "REPORT_SPEC_INVALID",
    };
    let message = compatibility
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("The stored spec is not compatible with the running engine")
        .to_owned();
    let prompt_available = compatibility
        .get("promptAvailable")
        .cloned()
        .unwrap_or(Value::Bool(false));
    ApiError::new(status, code, message).with_details(json!({
        "id": id,
        "subject": subject,
        "compatibility": compatibility,
        "promptAvailable": prompt_available,
    }))
}

fn compatibility_status(compatibility: &Value) -> Option<&str> {
    compatibility.get("status").and_then(Value::as_str)
}

// ---------------------------------------------------------------------------------------------
// Spec normalization (the zod `.default()` output)
// ---------------------------------------------------------------------------------------------

fn ensure_object<'a>(
    root: &'a mut Map<String, Value>,
    key: &str,
) -> Option<&'a mut Map<String, Value>> {
    if !root.get(key).is_some_and(|value| value.is_object()) {
        root.insert(key.to_owned(), Value::Object(Map::new()));
    }
    root.get_mut(key).and_then(Value::as_object_mut)
}

#[allow(clippy::collapsible_if)]
fn default_where_binding(node: &mut Value) {
    let Some(object) = node.as_object_mut() else {
        return;
    };
    match object.get("kind").and_then(Value::as_str) {
        Some("GROUP") => {
            if let Some(Value::Array(conditions)) = object.get_mut("conditions") {
                for condition in conditions {
                    default_where_binding(condition);
                }
            }
        }
        Some("PREDICATE") => {
            if let Some(binding) = object.get_mut("binding").and_then(Value::as_object_mut) {
                if binding.get("source").and_then(Value::as_str) == Some("INPUT") {
                    binding.entry("omit_if_empty").or_insert(Value::Bool(false));
                }
            }
        }
        _ => {}
    }
}

fn normalize_report_spec_for_storage(raw: Value) -> Value {
    let mut value = pg_report_engine::normalize_spec(raw);
    if let Some(root) = value.as_object_mut() {
        apply_report_defaults(root);
    }
    value
}

/// Applies the zod `.default()` values in place (the stored spec shape).
fn apply_report_defaults(root: &mut Map<String, Value>) {
    if let Some(report) = root.get_mut("report").and_then(Value::as_object_mut) {
        report.entry("version").or_insert(json!(1));
        report.entry("classification").or_insert(json!("INTERNAL"));
    }
    if let Some(layout) = ensure_object(root, "page_layout") {
        layout.entry("paper_size").or_insert(json!("A4"));
        layout.entry("orientation").or_insert(json!("PORTRAIT"));
        if let Some(margins) = ensure_object(layout, "margins_mm") {
            margins.entry("top").or_insert(json!(26));
            margins.entry("right").or_insert(json!(14));
            margins.entry("bottom").or_insert(json!(24));
            margins.entry("left").or_insert(json!(14));
        }
        layout
            .entry("header_mode")
            .or_insert(json!("GLOBAL_DEFAULT"));
        layout
            .entry("footer_mode")
            .or_insert(json!("GLOBAL_DEFAULT"));
        layout
            .entry("allow_runtime_chrome_selection")
            .or_insert(Value::Bool(true));
        layout.entry("global_scoped_css").or_insert(json!(""));
    }
    root.entry("required_assets").or_insert(json!([]));
    root.entry("inputs").or_insert(json!([]));
    root.entry("transforms").or_insert(json!([]));
    if let Some(i18n) = ensure_object(root, "i18n") {
        i18n.entry("default_locale").or_insert(json!("en"));
        i18n.entry("prompt_user_when_multi_locale")
            .or_insert(Value::Bool(true));
    }
    if let Some(inputs) = root.get_mut("inputs").and_then(Value::as_array_mut) {
        for input in inputs {
            if let Some(object) = input.as_object_mut() {
                object.entry("required").or_insert(Value::Bool(true));
                object.entry("layout_col_span").or_insert(json!(6));
            }
        }
    }
    if let Some(datasets) = root.get_mut("datasets").and_then(Value::as_array_mut) {
        for dataset in datasets {
            let Some(object) = dataset.as_object_mut() else {
                continue;
            };
            object.entry("from_alias").or_insert(json!("t0"));
            object.entry("joins").or_insert(json!([]));
            object.entry("group_by").or_insert(json!([]));
            object.entry("having").or_insert(json!([]));
            object.entry("window_fields").or_insert(json!([]));
            object.entry("order_by").or_insert(json!([]));
            object.entry("limit").or_insert(json!(1_000));
            if let Some(selects) = object.get_mut("select").and_then(Value::as_array_mut) {
                for select in selects {
                    if let Some(field) = select.as_object_mut() {
                        field.entry("expression").or_insert(json!("COLUMN"));
                        field.entry("format_hint").or_insert(json!("RAW"));
                    }
                }
            }
            if let Some(where_filter) = object.get_mut("where") {
                default_where_binding(where_filter);
            }
            if let Some(order_by) = object.get_mut("order_by").and_then(Value::as_array_mut) {
                for entry in order_by {
                    if let Some(field) = entry.as_object_mut() {
                        field.entry("direction").or_insert(json!("ASC"));
                    }
                }
            }
            if let Some(windows) = object
                .get_mut("window_fields")
                .and_then(Value::as_array_mut)
            {
                for window in windows {
                    if let Some(field) = window.as_object_mut() {
                        field.entry("partition_by").or_insert(json!([]));
                        field.entry("order_by").or_insert(json!([]));
                        if let Some(order_by) =
                            field.get_mut("order_by").and_then(Value::as_array_mut)
                        {
                            for entry in order_by {
                                if let Some(order) = entry.as_object_mut() {
                                    order.entry("direction").or_insert(json!("ASC"));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(transforms) = root.get_mut("transforms").and_then(Value::as_array_mut) {
        for transform in transforms {
            let Some(object) = transform.as_object_mut() else {
                continue;
            };
            match object.get("operation").and_then(Value::as_str) {
                Some("COMPUTE_COLUMN") => {
                    object.entry("format_hint").or_insert(json!("DECIMAL_2"));
                }
                Some("PIVOT_DATASET") => {
                    object.entry("aggregation").or_insert(json!("SUM"));
                }
                Some("COMPARE_WITH_ASSET") => {
                    if let Some(fields) = object
                        .get_mut("compare_fields")
                        .and_then(Value::as_array_mut)
                    {
                        for field in fields {
                            if let Some(compare) = field.as_object_mut() {
                                compare.entry("tolerance_minor").or_insert(json!(0));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(sections) = root.get_mut("sections").and_then(Value::as_array_mut) {
        for section in sections {
            let Some(object) = section.as_object_mut() else {
                continue;
            };
            let section_type = object
                .get("section_type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            match section_type.as_str() {
                "KPI_GRID" => {
                    object.entry("columns").or_insert(json!(3));
                    if let Some(cards) = object.get_mut("cards").and_then(Value::as_array_mut) {
                        for card in cards {
                            if let Some(field) = card.as_object_mut() {
                                field.entry("row_index").or_insert(json!(0));
                                field
                                    .entry("format_hint")
                                    .or_insert(json!("CURRENCY_MINOR"));
                                field.entry("tone").or_insert(json!("NEUTRAL"));
                            }
                        }
                    }
                }
                "DATA_TABLE" => {
                    object
                        .entry("repeat_header_on_page_break")
                        .or_insert(Value::Bool(true));
                    object.entry("avoid_row_split").or_insert(Value::Bool(true));
                    object.entry("zebra_striping").or_insert(Value::Bool(true));
                    if let Some(columns) = object.get_mut("columns").and_then(Value::as_array_mut) {
                        for column in columns {
                            if let Some(field) = column.as_object_mut() {
                                field.entry("align").or_insert(json!("START"));
                                field.entry("format_hint").or_insert(json!("RAW"));
                                field.entry("summary_footer").or_insert(json!("NONE"));
                            }
                        }
                    }
                }
                "CHART" => {
                    object.entry("height_mm").or_insert(json!(75));
                    object.entry("width_percent").or_insert(json!(100));
                    object
                        .entry("y_axis_format")
                        .or_insert(json!("CURRENCY_MINOR"));
                    if let Some(series) = object.get_mut("series").and_then(Value::as_array_mut) {
                        for entry in series {
                            if let Some(field) = entry.as_object_mut() {
                                field
                                    .entry("show_value_labels")
                                    .or_insert(Value::Bool(false));
                            }
                        }
                    }
                }
                "VECTOR_DRAW" => {
                    object.entry("height_mm").or_insert(json!(65));
                    if let Some(view_box) = ensure_object(object, "view_box") {
                        view_box.entry("width").or_insert(json!(800));
                        view_box.entry("height").or_insert(json!(260));
                    }
                    object.entry("nodes").or_insert(json!([]));
                    object.entry("edges").or_insert(json!([]));
                    if let Some(nodes) = object.get_mut("nodes").and_then(Value::as_array_mut) {
                        for node in nodes {
                            if let Some(field) = node.as_object_mut() {
                                field.entry("width").or_insert(json!(150));
                                field.entry("height").or_insert(json!(56));
                                field.entry("fill_hex").or_insert(json!("#F8FAFC"));
                                field.entry("stroke_hex").or_insert(json!("#1E293B"));
                                field.entry("text_hex").or_insert(json!("#0F172A"));
                            }
                        }
                    }
                    if let Some(edges) = object.get_mut("edges").and_then(Value::as_array_mut) {
                        for edge in edges {
                            if let Some(field) = edge.as_object_mut() {
                                field.entry("style").or_insert(json!("SOLID"));
                                field.entry("color_hex").or_insert(json!("#475569"));
                            }
                        }
                    }
                }
                "HTML_TEMPLATE" => {
                    object.entry("scoped_css").or_insert(json!(""));
                }
                "IMAGE_BANNER" => {
                    object.entry("align").or_insert(json!("CENTER"));
                    object.entry("max_height_mm").or_insert(json!(45));
                }
                _ => {}
            }
            if let Some(visibility) = object.get_mut("visibility").and_then(Value::as_object_mut) {
                visibility.entry("when").or_insert(json!("ALWAYS"));
            }
        }
    }
}

fn set_report_version(value: &mut Value, version: i32) {
    if let Some(report) = value.get_mut("report").and_then(Value::as_object_mut) {
        report.insert("version".to_owned(), json!(version));
    }
}

// ---------------------------------------------------------------------------------------------
// Chrome spec schema, i18n and sanitizer (Layer 1/4)
// ---------------------------------------------------------------------------------------------

const CHROME_VARIABLES: [&str; 20] = [
    "institutionName",
    "reportTitle",
    "reportSubtitle",
    "reportCode",
    "reportVersion",
    "generatedAtIso",
    "generatedAtFormatted",
    "actorName",
    "actorEmail",
    "actorRole",
    "selectedLocale",
    "merchantTradeName",
    "merchantLegalName",
    "merchantDisplayName",
    "periodSummary",
    "defaultCurrency",
    "classificationBadge",
    "verificationHashShort",
    "pageNumber",
    "totalPages",
];

const CHROME_IMAGE_MIME_TYPES: [&str; 4] =
    ["image/png", "image/jpeg", "image/webp", "image/svg+xml"];

fn chrome_issue(issues: &mut Vec<Value>, path: &str, code: &str, message: impl Into<String>) {
    issues.push(json!({
        "path": if path.is_empty() { Vec::<String>::new() } else { path.split('.').map(str::to_owned).collect::<Vec<String>>() },
        "code": code,
        "message": message.into(),
    }));
}

fn valid_asset_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
}

fn valid_file_name(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
        })
}

fn hex_colour(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value
            .chars()
            .skip(1)
            .all(|character| character.is_ascii_hexdigit())
}

fn number_in(value: &Value, min: f64, max: f64) -> Option<f64> {
    value
        .as_f64()
        .filter(|number| *number >= min && *number <= max)
}

/// `ReportChromeSpecSchema.safeParse` at the JSON level, applying the schema defaults in place.
#[allow(clippy::collapsible_if)]
fn normalize_and_check_chrome_spec(spec: &mut Value) -> Vec<Value> {
    let mut issues = Vec::new();
    let Value::Object(root) = spec else {
        chrome_issue(
            &mut issues,
            "",
            "invalid_type",
            "Invalid input: expected object",
        );
        return issues;
    };
    match root.get("spec_kind").and_then(Value::as_str) {
        Some("REPORT_CHROME") => {}
        Some(other) => chrome_issue(
            &mut issues,
            "spec_kind",
            "invalid_value",
            format!("Invalid literal value: expected \"REPORT_CHROME\", received \"{other}\""),
        ),
        None => chrome_issue(&mut issues, "spec_kind", "invalid_type", "Required"),
    }
    match root.get("spec_version").and_then(Value::as_str) {
        Some(REPORT_CHROME_SPEC_VERSION) => {}
        Some(other) => chrome_issue(
            &mut issues,
            "spec_version",
            "invalid_value",
            format!(
                "Invalid literal value: expected \"{REPORT_CHROME_SPEC_VERSION}\", received \"{other}\""
            ),
        ),
        None => chrome_issue(&mut issues, "spec_version", "invalid_type", "Required"),
    }
    let Some(chrome) = ensure_object(root, "chrome") else {
        chrome_issue(&mut issues, "chrome", "invalid_type", "Required");
        return issues;
    };
    match chrome.get("code").and_then(Value::as_str) {
        Some(code) if kebab_code(code) => {}
        Some(_) => chrome_issue(
            &mut issues,
            "chrome.code",
            "invalid_format",
            "Must be kebab-case, 3-64 characters, e.g. cbl-official-header-v1",
        ),
        None => chrome_issue(&mut issues, "chrome.code", "invalid_type", "Required"),
    }
    match chrome.get("name").and_then(Value::as_str) {
        Some(name) if (3..=120).contains(&name.len()) => {}
        Some(_) => chrome_issue(
            &mut issues,
            "chrome.name",
            "too_small",
            "Name must be 3-120 characters",
        ),
        None => chrome_issue(&mut issues, "chrome.name", "invalid_type", "Required"),
    }
    if !matches!(
        chrome.get("chrome_type").and_then(Value::as_str),
        Some("HEADER" | "FOOTER")
    ) {
        chrome_issue(
            &mut issues,
            "chrome.chrome_type",
            "invalid_value",
            "Invalid enum value; expected HEADER or FOOTER",
        );
    }
    if let Some(description) = chrome.get("description").and_then(Value::as_str) {
        if description.len() > 500 {
            chrome_issue(
                &mut issues,
                "chrome.description",
                "too_big",
                "Description must be at most 500 characters",
            );
        }
    }
    chrome.entry("height_mm").or_insert(json!(22.0));
    if number_in(chrome.get("height_mm").unwrap_or(&Value::Null), 8.0, 45.0).is_none() {
        chrome_issue(
            &mut issues,
            "chrome.height_mm",
            "too_big",
            "Height must be between 8 and 45 mm",
        );
    }
    chrome
        .entry("show_on_first_page")
        .or_insert(Value::Bool(true));
    if !chrome
        .get("show_on_first_page")
        .is_some_and(Value::is_boolean)
    {
        chrome_issue(
            &mut issues,
            "chrome.show_on_first_page",
            "invalid_type",
            "Expected boolean",
        );
    }
    chrome.entry("border_style").or_insert(json!("THIN_RULE"));
    if !matches!(
        chrome.get("border_style").and_then(Value::as_str),
        Some("NONE" | "THIN_RULE" | "DOUBLE_BANK_RULE" | "ACCENT_BAND")
    ) {
        chrome_issue(
            &mut issues,
            "chrome.border_style",
            "invalid_value",
            "Invalid border style",
        );
    }
    if let Some(band) = chrome.get_mut("accent_band") {
        if let Some(object) = band.as_object_mut() {
            object.entry("position").or_insert(json!("BOTTOM"));
            object.entry("height_mm").or_insert(json!(1.4));
            object.entry("radius_mm").or_insert(json!(0));
            if let Some(Value::Array(segments)) = object.get_mut("segments") {
                if !(2..=6).contains(&segments.len()) {
                    chrome_issue(
                        &mut issues,
                        "chrome.accent_band.segments",
                        "too_small",
                        "Accent band needs 2-6 segments",
                    );
                }
                for segment in segments {
                    let Some(segment) = segment.as_object_mut() else {
                        continue;
                    };
                    let colour_ok = segment
                        .get("color")
                        .and_then(Value::as_str)
                        .is_some_and(hex_colour);
                    if !colour_ok {
                        chrome_issue(
                            &mut issues,
                            "chrome.accent_band.segments",
                            "invalid_format",
                            "Accent band colors must be #RRGGBB",
                        );
                    }
                    if number_in(
                        segment.get("width_percent").unwrap_or(&Value::Null),
                        1.0,
                        100.0,
                    )
                    .is_none()
                    {
                        chrome_issue(
                            &mut issues,
                            "chrome.accent_band.segments",
                            "too_big",
                            "Segment width must be 1-100 percent",
                        );
                    }
                }
            } else {
                chrome_issue(
                    &mut issues,
                    "chrome.accent_band.segments",
                    "invalid_type",
                    "Segments are required",
                );
            }
        } else {
            chrome_issue(
                &mut issues,
                "chrome.accent_band",
                "invalid_type",
                "Expected object",
            );
        }
    }
    root.entry("required_assets").or_insert(json!([]));
    if let Some(Value::Array(assets)) = root.get_mut("required_assets") {
        if assets.len() > 10 {
            chrome_issue(
                &mut issues,
                "required_assets",
                "too_big",
                "At most 10 required assets are allowed",
            );
        }
        for asset in assets {
            let Some(asset) = asset.as_object_mut() else {
                chrome_issue(
                    &mut issues,
                    "required_assets",
                    "invalid_type",
                    "Expected object",
                );
                continue;
            };
            let key_ok = asset
                .get("asset_key")
                .and_then(Value::as_str)
                .is_some_and(valid_asset_token);
            if !key_ok {
                chrome_issue(
                    &mut issues,
                    "required_assets.asset_key",
                    "invalid_format",
                    "Asset key must match ^[a-zA-Z0-9_-]+$",
                );
            }
            let file_ok = asset
                .get("file_name")
                .and_then(Value::as_str)
                .is_some_and(valid_file_name);
            if !file_ok {
                chrome_issue(
                    &mut issues,
                    "required_assets.file_name",
                    "invalid_format",
                    "File name must match ^[a-zA-Z0-9._-]+$",
                );
            }
            if !asset
                .get("mime_type")
                .and_then(Value::as_str)
                .is_some_and(|mime| CHROME_IMAGE_MIME_TYPES.contains(&mime))
            {
                chrome_issue(
                    &mut issues,
                    "required_assets.mime_type",
                    "invalid_value",
                    "Unsupported image MIME type",
                );
            }
            if asset
                .get("alt_i18n_key")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
            {
                chrome_issue(
                    &mut issues,
                    "required_assets.alt_i18n_key",
                    "invalid_type",
                    "Required",
                );
            }
            for (member, max) in [("max_width_mm", 180.0), ("max_height_mm", 40.0)] {
                if let Some(value) = asset.get(member) {
                    if number_in(value, 2.0, max).is_none() {
                        chrome_issue(
                            &mut issues,
                            &format!("required_assets.{member}"),
                            "too_big",
                            "Asset dimension is out of range",
                        );
                    }
                }
            }
        }
    }
    let Some(i18n) = ensure_object(root, "i18n") else {
        chrome_issue(&mut issues, "i18n", "invalid_type", "Required");
        return issues;
    };
    i18n.entry("default_locale").or_insert(json!("en"));
    let has_both = i18n
        .get("locales")
        .and_then(Value::as_object)
        .is_some_and(|locales| locales.contains_key("en") && locales.contains_key("ar"));
    if !has_both {
        chrome_issue(
            &mut issues,
            "i18n.locales",
            "custom",
            "i18n.locales MUST include both 'en' (English) and 'ar' (Arabic) translation dictionaries by default.",
        );
    }
    let Some(template) = ensure_object(root, "template") else {
        chrome_issue(&mut issues, "template", "invalid_type", "Required");
        return issues;
    };
    match template.get("html").and_then(Value::as_str) {
        Some(html) if !html.is_empty() && html.len() <= 20_000 => {}
        Some(_) => chrome_issue(
            &mut issues,
            "template.html",
            "too_big",
            "HTML must be 1-20,000 characters",
        ),
        None => chrome_issue(&mut issues, "template.html", "invalid_type", "Required"),
    }
    template.entry("scoped_css").or_insert(json!(""));
    if template
        .get("scoped_css")
        .and_then(Value::as_str)
        .is_some_and(|css| css.len() > 15_000)
    {
        chrome_issue(
            &mut issues,
            "template.scoped_css",
            "too_big",
            "Scoped CSS must be at most 15,000 characters",
        );
    }
    template.entry("used_variables").or_insert(json!([]));
    if let Some(Value::Array(variables)) = template.get_mut("used_variables") {
        for variable in variables {
            if !variable
                .as_str()
                .is_some_and(|value| CHROME_VARIABLES.contains(&value))
            {
                chrome_issue(
                    &mut issues,
                    "template.used_variables",
                    "invalid_value",
                    "Unknown chrome variable",
                );
            }
        }
    }
    issues
}

// ---------------------------------------------------------------------------------------------
// HTML/CSS sanitizer (conservative port of CssAndHtmlSanitizer.ts)
// ---------------------------------------------------------------------------------------------

const ALLOWED_TAGS: [&str; 99] = [
    "div",
    "span",
    "p",
    "br",
    "hr",
    "strong",
    "b",
    "em",
    "i",
    "u",
    "s",
    "small",
    "sub",
    "sup",
    "mark",
    "code",
    "pre",
    "kbd",
    "samp",
    "blockquote",
    "q",
    "abbr",
    "time",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "th",
    "td",
    "caption",
    "colgroup",
    "col",
    "section",
    "article",
    "header",
    "footer",
    "aside",
    "main",
    "nav",
    "figure",
    "figcaption",
    "img",
    "picture",
    "wbr",
    "bdi",
    "bdo",
    "svg",
    "g",
    "defs",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "text",
    "tspan",
    "textpath",
    "title",
    "desc",
    "lineargradient",
    "radialgradient",
    "stop",
    "clippath",
    "mask",
    "pattern",
    "marker",
    "symbol",
    "use",
    "image",
    "metadata",
    "filter",
    "fegaussianblur",
    "feoffset",
    "feblend",
    "feflood",
    "fecomposite",
    "femerge",
    "femergenode",
    "fecolormatrix",
    "fedropshadow",
    "thead",
    "tbody",
    "tr",
    "td",
];

const ALLOWED_ATTRIBUTES: [&str; 76] = [
    "class",
    "id",
    "style",
    "dir",
    "lang",
    "title",
    "role",
    "colspan",
    "rowspan",
    "scope",
    "headers",
    "width",
    "height",
    "align",
    "valign",
    "alt",
    "span",
    "start",
    "reversed",
    "datetime",
    "abbr",
    "viewbox",
    "x",
    "y",
    "x1",
    "y1",
    "x2",
    "y2",
    "cx",
    "cy",
    "r",
    "rx",
    "ry",
    "fx",
    "fy",
    "d",
    "points",
    "fill",
    "fill-opacity",
    "fill-rule",
    "stroke",
    "stroke-width",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-opacity",
    "opacity",
    "transform",
    "font-size",
    "font-family",
    "font-weight",
    "font-style",
    "text-anchor",
    "dominant-baseline",
    "alignment-baseline",
    "baseline-shift",
    "letter-spacing",
    "word-spacing",
    "text-decoration",
    "writing-mode",
    "direction",
    "unicode-bidi",
    "offset",
    "stop-color",
    "stop-opacity",
    "gradientunits",
    "gradienttransform",
    "spreadmethod",
    "preserveaspectratio",
    "clip-path",
    "clip-rule",
    "mask",
    "display",
    "visibility",
];

fn css_findings(raw_css: &str) -> Vec<String> {
    let mut findings = Vec::new();
    if raw_css.is_empty() {
        return findings;
    }
    if raw_css.contains('<') {
        findings.push("'<' (style element breakout)".to_owned());
    }
    let without_comments = strip_css_comments(raw_css);
    let decoded = decode_css_escapes(&without_comments);
    if decoded.contains('<') {
        findings.push("escaped '<'".to_owned());
    }
    let lower = decoded.to_lowercase();
    for (needle, label) in [
        ("@import", "@import"),
        ("@namespace", "@namespace"),
        ("@document", "@document"),
        ("@-moz-document", "@-moz-document"),
        ("expression(", "expression()"),
        ("image-set(", "image-set()"),
        ("cross-fade(", "cross-fade()"),
        ("element(", "element()"),
        ("behavior:", "behavior"),
        ("-moz-binding", "-moz-binding"),
    ] {
        if lower.contains(needle) {
            findings.push(label.to_owned());
        }
    }
    let compact: String = decoded
        .chars()
        .filter(|character| !is_ignored_scheme_character(*character))
        .collect::<String>()
        .to_lowercase();
    if compact.contains("javascript:")
        || compact.contains("vbscript:")
        || compact.contains("livescript:")
    {
        findings.push("script URL scheme".to_owned());
    }
    for target in css_url_targets(&lower) {
        let trimmed = target.trim();
        if trimmed.is_empty() || trimmed.starts_with("asset://") || trimmed.starts_with('#') {
            continue;
        }
        findings.push(format!(
            "url({})",
            trimmed.chars().take(60).collect::<String>()
        ));
    }
    findings
}

fn strip_css_comments(css: &str) -> String {
    let mut output = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut previous = '\0';
            for next in chars.by_ref() {
                if previous == '*' && next == '/' {
                    break;
                }
                previous = next;
            }
        } else {
            output.push(character);
        }
    }
    output
}

#[allow(clippy::collapsible_if)]
fn decode_css_escapes(css: &str) -> String {
    let mut output = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        let mut hex = String::new();
        while hex.len() < 6 {
            match chars.peek() {
                Some(next) if next.is_ascii_hexdigit() => {
                    hex.push(*next);
                    chars.next();
                }
                _ => break,
            }
        }
        if !hex.is_empty() {
            if chars.peek() == Some(&' ') {
                chars.next();
            }
            if let Ok(code) = u32::from_str_radix(&hex, 16) {
                if let Some(decoded) = char::from_u32(code) {
                    output.push(decoded);
                }
            }
            continue;
        }
        if let Some(next) = chars.next() {
            if next != '\n' {
                output.push(next);
            }
        }
    }
    output
}

fn is_ignored_scheme_character(character: char) -> bool {
    character <= '\u{20}'
        || ('\u{7f}'..='\u{a0}').contains(&character)
        || character == '\u{ad}'
        || ('\u{200b}'..='\u{200f}').contains(&character)
        || matches!(character, '\u{2028}' | '\u{2029}' | '\u{feff}')
}

fn css_url_targets(lower: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let bytes = lower.as_bytes();
    let mut offset = 0;
    while offset + 3 <= bytes.len() {
        if &bytes[offset..offset + 3] != b"url" {
            offset += 1;
            continue;
        }
        let mut index = offset + 3;
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'(' {
            offset += 3;
            continue;
        }
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let mut target = String::new();
        let quote = match bytes.get(index) {
            Some(b'"') => Some(b'"'),
            Some(b'\'') => Some(b'\''),
            _ => None,
        };
        if quote.is_some() {
            index += 1;
        }
        while index < bytes.len() {
            let byte = bytes[index];
            if quote == Some(byte) || (quote.is_none() && byte == b')') {
                break;
            }
            target.push(byte as char);
            index += 1;
        }
        targets.push(target);
        offset = index.max(offset + 3);
    }
    targets
}

fn decode_html_entities(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(position) = rest.find('&') {
        output.push_str(&rest[..position]);
        let after = &rest[position + 1..];
        let Some(end) = after.find(';') else {
            output.push('&');
            rest = after;
            continue;
        };
        let body = &after[..end];
        let decoded = if let Some(hex) = body.strip_prefix("#x").or_else(|| body.strip_prefix("#X"))
        {
            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
        } else if let Some(decimal) = body.strip_prefix('#') {
            decimal.parse::<u32>().ok().and_then(char::from_u32)
        } else {
            match body.to_ascii_lowercase().as_str() {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "colon" => Some(':'),
                "sol" => Some('/'),
                "lpar" => Some('('),
                "rpar" => Some(')'),
                "period" => Some('.'),
                "num" => Some('#'),
                _ => None,
            }
        };
        match decoded {
            Some(character) => output.push(character),
            None => {
                output.push('&');
                output.push_str(body);
                output.push(';');
            }
        }
        rest = &after[end + 1..];
    }
    output.push_str(rest);
    output
}

fn allowed_url(value: &str, allow_asset: bool) -> bool {
    let decoded = decode_html_entities(value);
    let compact: String = decoded
        .chars()
        .filter(|character| !is_ignored_scheme_character(*character))
        .collect();
    if compact.is_empty() {
        return true;
    }
    if allow_asset && compact.starts_with("asset://") {
        return true;
    }
    compact.starts_with('#')
}

fn chars_allowed_attribute(attribute: &str) -> bool {
    ALLOWED_ATTRIBUTES.contains(&attribute)
        || attribute.starts_with("data-")
        || attribute.starts_with("aria-")
}

/// A conservative, fail-closed port of `validateSafeHtmlAndScopedCss` for chrome templates.
///
/// It tokenizes tags and attributes by hand (no regex crate) and reports the same codes for
/// disallowed tags/attributes, executable URI schemes, unsafe inline CSS and unsafe scoped CSS.
#[allow(clippy::collapsible_if)]
pub(crate) fn validate_safe_html_and_css(
    html: &str,
    scoped_css: &str,
    base_path: &str,
) -> Vec<ReportDiagnostic> {
    let mut offenders: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    {
        let mut add = |code: &'static str, detail: String| {
            let list = offenders.entry(code).or_default();
            if list.len() < 8 && !list.contains(&detail) {
                list.push(detail);
            }
        };
        let chars: Vec<char> = html.chars().collect();
        let mut index = 0;
        while index < chars.len() {
            if chars[index] != '<' {
                index += 1;
                continue;
            }
            if index + 3 < chars.len()
                && chars[index + 1] == '!'
                && chars[index + 2] == '-'
                && chars[index + 3] == '-'
            {
                match find_sequence(&chars, index + 4, &['-', '-', '>']) {
                    Some(end) => index = end + 3,
                    None => {
                        add("MALFORMED_HTML_MARKUP", "unterminated comment".to_owned());
                        break;
                    }
                }
                continue;
            }
            if matches!(chars.get(index + 1), Some(&'!') | Some(&'?')) {
                match chars[index..]
                    .iter()
                    .position(|character| *character == '>')
                {
                    Some(offset) => index += offset + 1,
                    None => {
                        add(
                            "MALFORMED_HTML_MARKUP",
                            "unterminated declaration".to_owned(),
                        );
                        break;
                    }
                }
                continue;
            }
            let closing = chars.get(index + 1) == Some(&'/');
            let name_start = if closing { index + 2 } else { index + 1 };
            let mut name_end = name_start;
            while name_end < chars.len()
                && (chars[name_end].is_ascii_alphanumeric() || matches!(chars[name_end], '-' | ':'))
            {
                name_end += 1;
            }
            if name_end == name_start {
                add(
                    "MALFORMED_HTML_MARKUP",
                    "< followed by an invalid tag name".to_owned(),
                );
                index += 1;
                continue;
            }
            let name: String = chars[name_start..name_end]
                .iter()
                .collect::<String>()
                .to_ascii_lowercase();
            if !ALLOWED_TAGS.contains(&name.as_str()) {
                add("UNSAFE_HTML_TAG_FORBIDDEN", format!("<{name}>"));
            }
            if closing {
                index = name_end;
                while index < chars.len() && chars[index] != '>' {
                    index += 1;
                }
                index += 1;
                continue;
            }
            // Attributes until the closing `>`.
            let mut cursor = name_end;
            loop {
                while cursor < chars.len() && chars[cursor].is_ascii_whitespace() {
                    cursor += 1;
                }
                if cursor >= chars.len() {
                    add("MALFORMED_HTML_MARKUP", format!("<{name}> is not closed"));
                    index = chars.len();
                    break;
                }
                if chars[cursor] == '>' {
                    cursor += 1;
                    break;
                }
                if chars[cursor] == '/' {
                    cursor += 1;
                    continue;
                }
                let attribute_start = cursor;
                while cursor < chars.len()
                    && !chars[cursor].is_ascii_whitespace()
                    && !matches!(chars[cursor], '=' | '>' | '/')
                {
                    cursor += 1;
                }
                let attribute: String = chars[attribute_start..cursor]
                    .iter()
                    .collect::<String>()
                    .to_ascii_lowercase();
                while cursor < chars.len() && chars[cursor].is_ascii_whitespace() {
                    cursor += 1;
                }
                let mut value = String::new();
                if chars.get(cursor) == Some(&'=') {
                    cursor += 1;
                    while cursor < chars.len() && chars[cursor].is_ascii_whitespace() {
                        cursor += 1;
                    }
                    match chars.get(cursor) {
                        Some(&'"') | Some(&'\'') => {
                            let quote = chars[cursor];
                            cursor += 1;
                            let value_start = cursor;
                            while cursor < chars.len() && chars[cursor] != quote {
                                cursor += 1;
                            }
                            value = chars[value_start..cursor].iter().collect();
                            cursor += 1;
                        }
                        _ => {
                            let value_start = cursor;
                            while cursor < chars.len()
                                && !chars[cursor].is_ascii_whitespace()
                                && !matches!(chars[cursor], '>' | '/')
                            {
                                cursor += 1;
                            }
                            value = chars[value_start..cursor].iter().collect();
                        }
                    }
                }
                if attribute.starts_with("on") {
                    add("UNSAFE_HTML_ATTRIBUTE_FORBIDDEN", format!("{attribute}="));
                    continue;
                }
                if attribute == "srcset" {
                    add("UNSAFE_HTML_ATTRIBUTE_FORBIDDEN", "srcset".to_owned());
                    continue;
                }
                if attribute == "style" {
                    if !css_findings(&value).is_empty() {
                        add(
                            "UNSAFE_CSS_CONSTRUCT_FORBIDDEN",
                            format!("{} contains a forbidden construct", "style"),
                        );
                    }
                    continue;
                }
                if matches!(attribute.as_str(), "src" | "href" | "xlink:href") {
                    if !allowed_url(&value, attribute != "xlink:href") {
                        add(
                            "UNSAFE_EXTERNAL_URL_FORBIDDEN",
                            format!("{attribute}={}", value.chars().take(60).collect::<String>()),
                        );
                    }
                    continue;
                }
                if !chars_allowed_attribute(&attribute) {
                    add("UNSAFE_HTML_ATTRIBUTE_FORBIDDEN", attribute);
                }
            }
            index = cursor.max(index + 1);
        }
        if !scoped_css.is_empty() {
            let findings = css_findings(scoped_css);
            if !findings.is_empty() {
                let unique: BTreeSet<&str> = findings.iter().map(String::as_str).collect();
                let joined: Vec<&str> = unique.into_iter().take(8).collect();
                add("UNSAFE_CSS_CONSTRUCT_FORBIDDEN", joined.join(", "));
            }
        }
    }

    let messages: [(&str, &str, &str); 5] = [
        (
            "UNSAFE_HTML_TAG_FORBIDDEN",
            "HTML/SVG contains tags outside the report allow-list (script, style, iframe, object, form, foreignObject, animate, link, ... are forbidden)",
            "Use only semantic layout/typography tags (<div>, <span>, <p>, <table>, <section>, <img>) and static SVG shapes; reference images as asset://key.",
        ),
        (
            "UNSAFE_HTML_ATTRIBUTE_FORBIDDEN",
            "HTML/SVG contains forbidden attributes (on* event handlers, srcset, script/data URI schemes or attributes outside the allow-list)",
            "Remove event handlers, srcset and javascript:/data: values; use class/style/layout attributes only.",
        ),
        (
            "UNSAFE_EXTERNAL_URL_FORBIDDEN",
            "HTML/SVG references a URL other than asset://key (images) or #fragment (SVG internals)",
            "Replace external, protocol-relative and data: URLs with asset://asset_key references declared in required_assets.",
        ),
        (
            "UNSAFE_CSS_CONSTRUCT_FORBIDDEN",
            "An inline style attribute or scoped CSS contains a forbidden CSS construct",
            "Inline styles may not use url() other than asset://#, @import, image-set(), expression() or CSS escapes that decode to them.",
        ),
        (
            "MALFORMED_HTML_MARKUP",
            "HTML/SVG markup could not be parsed safely",
            "Close every tag and attribute quote; do not use bogus end tags or unterminated comments.",
        ),
    ];
    let mut diagnostics = Vec::new();
    for (code, message, hint) in messages {
        if let Some(details) = offenders.get(code) {
            diagnostics.push(
                ReportDiagnostic::error(
                    4,
                    format!("{base_path}.html"),
                    code,
                    format!("{message}: {}.", details.join("; ")),
                )
                .with_hint(hint),
            );
        }
    }
    diagnostics
}

fn find_sequence(chars: &[char], start: usize, needle: &[char]) -> Option<usize> {
    if needle.is_empty() || start >= chars.len() {
        return None;
    }
    let mut index = start;
    while index + needle.len() <= chars.len() {
        if &chars[index..index + needle.len()] == needle {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn chrome_verification_report(
    issues: &[Value],
    diagnostics: &[ReportDiagnostic],
    spec: &Value,
) -> Value {
    let valid = issues.is_empty()
        && diagnostics
            .iter()
            .all(|diagnostic| diagnostic.severity != Severity::Error);
    json!({
        "valid": valid,
        "spec": spec,
        "verifiedAssets": [],
        "diagnostics": diagnostics_json(diagnostics),
    })
}

// ---------------------------------------------------------------------------------------------
// Row shapes
// ---------------------------------------------------------------------------------------------

const SPEC_COLUMNS: &str = "id, code, version, status::text AS status, \
    is_latest_published, engine_version, spec_schema_version, spec_json, asset_bundle_id";

struct SpecRow {
    id: Uuid,
    code: String,
    version: i32,
    status: String,
    is_latest_published: bool,
    engine_version: Option<String>,
    spec_schema_version: Option<String>,
    spec_json: Value,
    asset_bundle_id: Option<Uuid>,
}

impl SpecRow {
    fn from_row(row: &sqlx::postgres::PgRow) -> Result<Self, ApiError> {
        Ok(Self {
            id: row.try_get("id").map_err(|_| ApiError::server_error())?,
            code: row.try_get("code").map_err(|_| ApiError::server_error())?,
            version: row
                .try_get("version")
                .map_err(|_| ApiError::server_error())?,
            status: row
                .try_get("status")
                .map_err(|_| ApiError::server_error())?,
            is_latest_published: row
                .try_get("is_latest_published")
                .map_err(|_| ApiError::server_error())?,
            engine_version: row.try_get("engine_version").unwrap_or(None),
            spec_schema_version: row.try_get("spec_schema_version").unwrap_or(None),
            spec_json: row.try_get("spec_json").unwrap_or(Value::Null),
            asset_bundle_id: row.try_get("asset_bundle_id").unwrap_or(None),
        })
    }

    fn compatibility(&self) -> Value {
        report_compatibility(
            &self.spec_json,
            self.engine_version.as_deref(),
            self.spec_schema_version.as_deref(),
        )
    }

    fn spec_bytes(&self) -> usize {
        serde_json::to_string(&self.spec_json)
            .map(|text| text.len())
            .unwrap_or(0)
    }
}

async fn load_spec(
    pool: &PgPool,
    id: Uuid,
    merchant_id: Uuid,
) -> Result<Option<SpecRow>, ApiError> {
    let sql = format!(
        "SELECT {SPEC_COLUMNS} FROM merchant_report_specs WHERE id = $1 AND merchant_id = $2"
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(merchant_id)
        .fetch_optional(pool)
        .await
        .map_err(database_error)?;
    row.as_ref().map(SpecRow::from_row).transpose()
}

struct ChromeRow {
    id: Uuid,
    chrome_type: String,
    status: String,
    is_default_for_merchant: bool,
    engine_version: Option<String>,
    spec_schema_version: Option<String>,
    spec_json: Value,
}

impl ChromeRow {
    fn from_row(row: &sqlx::postgres::PgRow) -> Result<Self, ApiError> {
        Ok(Self {
            id: row.try_get("id").map_err(|_| ApiError::server_error())?,
            chrome_type: row
                .try_get("chrome_type")
                .map_err(|_| ApiError::server_error())?,
            status: row
                .try_get("status")
                .map_err(|_| ApiError::server_error())?,
            is_default_for_merchant: row
                .try_get("is_default_for_merchant")
                .map_err(|_| ApiError::server_error())?,
            engine_version: row.try_get("engine_version").unwrap_or(None),
            spec_schema_version: row.try_get("spec_schema_version").unwrap_or(None),
            spec_json: row.try_get("spec_json").unwrap_or(Value::Null),
        })
    }

    fn compatibility(&self) -> Value {
        chrome_compatibility(
            &self.spec_json,
            self.engine_version.as_deref(),
            self.spec_schema_version.as_deref(),
        )
    }
}

const CHROME_COLUMNS: &str = "id, chrome_type::text AS chrome_type, status::text AS status, \
    is_default_for_merchant, engine_version, spec_schema_version, spec_json";

async fn load_chrome(
    pool: &PgPool,
    id: Uuid,
    merchant_id: Uuid,
) -> Result<Option<ChromeRow>, ApiError> {
    let sql = format!(
        "SELECT {CHROME_COLUMNS} FROM merchant_report_chrome_specs WHERE id = $1 AND merchant_id = $2"
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(merchant_id)
        .fetch_optional(pool)
        .await
        .map_err(database_error)?;
    row.as_ref().map(ChromeRow::from_row).transpose()
}

fn spec_not_found() -> ApiError {
    ApiError::new(
        404,
        "MERCHANT_REPORT_SPEC_NOT_FOUND",
        "The report spec does not exist",
    )
}

fn chrome_not_found() -> ApiError {
    ApiError::new(
        404,
        "MERCHANT_REPORT_CHROME_NOT_FOUND",
        "The header/footer does not exist",
    )
}

fn sqlstate_of(error: &sqlx::Error) -> Option<String> {
    match error {
        sqlx::Error::Database(database) => database.code().map(|code| code.into_owned()),
        _ => None,
    }
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    sqlstate_of(error).is_some_and(|state| pg_db::sqlstate::is_unique_violation(&state))
}

// ---------------------------------------------------------------------------------------------
// POST /report-engine/studio/verify
// ---------------------------------------------------------------------------------------------

async fn studio_verify_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let (principal, merchant_id) = require_merchant_session(principal)?;
    assert_merchant_authority(principal, &["report_engine:author"])?;
    let policy = assert_engine_available(state, merchant_id).await?;
    assert_rate_limit(
        state,
        merchant_id,
        "verify",
        env_limit("MERCHANT_REPORT_VERIFY_PER_HOUR", DEFAULT_VERIFY_PER_HOUR),
    )
    .await?;
    let body = read_body_or_empty(request, payload).await?;
    let object = body_object(&body)?;
    reject_unknown_keys(object, &["specJson", "assetsZipBase64"])?;
    let (raw_spec_json, _parsed) = spec_json_field(object)?;
    let zip_bytes = zip_bytes_of(object)?;
    let base64 = optional_string(object, "assetsZipBase64")?;
    let archive = report_host::decode_asset_archive(base64.as_deref())?;
    let extraction = report_host::extract_archive(archive.as_deref(), true);
    if extraction.has_errors() {
        return Err(ApiError::new(
            400,
            "REPORT_ASSET_BUNDLE_INVALID",
            "The asset archive is invalid",
        )
        .with_details(json!({ "diagnostics": diagnostics_json(&extraction.diagnostics) })));
    }
    let verification = verify_merchant_spec_with_dry_run(
        &raw_spec_json,
        raw_spec_json.len(),
        zip_bytes.is_some(),
        policy.assets_enabled,
        &extraction.files,
        true,
    )
    .await;
    Ok(json_ok(&verification))
}

// ---------------------------------------------------------------------------------------------
// POST /report-engine/studio/preview
// ---------------------------------------------------------------------------------------------

#[allow(clippy::collapsible_if)]
async fn studio_preview_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let (principal, merchant_id) = require_merchant_session(principal)?;
    assert_merchant_authority(principal, &["report_engine:author"])?;
    let policy = assert_engine_available(state, merchant_id).await?;
    let body = read_body_or_empty(request, payload).await?;
    let object = body_object(&body)?;
    reject_unknown_keys(
        object,
        &["specJson", "assetsZipBase64", "inputs", "locale", "mode"],
    )?;
    let (raw_spec_json, parsed) = spec_json_field(object)?;
    if parsed.is_null() && raw_spec_json.trim() != "null" {
        return Err(ApiError::new(
            400,
            "SCHEMA_VALIDATION_ERROR",
            "The report spec is not valid",
        )
        .with_details(json!({ "reason": "The report spec is not valid JSON" })));
    }
    let spec: ReportSpec = serde_json::from_value(pg_report_engine::normalize_spec(parsed.clone()))
        .map_err(|error| {
            ApiError::new(
                400,
                "SCHEMA_VALIDATION_ERROR",
                "The report spec is not valid",
            )
            .with_details(json!({ "reason": error.to_string() }))
        })?;
    let zip_bytes = zip_bytes_of(object)?;
    let base64 = optional_string(object, "assetsZipBase64")?;
    let archive = report_host::decode_asset_archive(base64.as_deref())?;
    let extraction = report_host::extract_archive(archive.as_deref(), true);
    if extraction.has_errors() {
        return Err(ApiError::new(
            400,
            "REPORT_ASSET_BUNDLE_INVALID",
            "The asset archive is invalid",
        )
        .with_details(json!({ "diagnostics": diagnostics_json(&extraction.diagnostics) })));
    }
    let tier = merchant_tier_diagnostics(&spec, Some(raw_spec_json.len()), zip_bytes);
    let scope = validate_merchant_scope(&spec, merchant_catalog());
    if tier
        .iter()
        .chain(scope.iter())
        .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        let mut diagnostics = tier;
        diagnostics.extend(scope);
        return Err(ApiError::new(
            409,
            "MERCHANT_REPORT_SCOPE_INVALID",
            "This report is not safely scoped for a merchant",
        )
        .with_details(json!({ "diagnostics": diagnostics_json(&diagnostics) })));
    }
    let verification = verify_merchant_spec_with_dry_run(
        &raw_spec_json,
        raw_spec_json.len(),
        zip_bytes.is_some(),
        policy.assets_enabled,
        &extraction.files,
        true,
    )
    .await;
    if verification.get("valid").and_then(Value::as_bool) != Some(true) {
        return Err(ApiError::new(
            400,
            "REPORT_SPEC_VERIFICATION_FAILED",
            "The report spec failed verification",
        )
        .with_details(json!({ "verification": verification })));
    }
    let mode = match optional_string(object, "mode")?.as_deref() {
        None | Some("MOCK") => "MOCK",
        Some("LIVE") => "LIVE",
        Some(_) => {
            return Err(invalid_issue(
                &["mode"],
                "invalid_value",
                "Invalid enum value; expected MOCK or LIVE",
            ));
        }
    };
    if let Some(locale) = optional_string(object, "locale")? {
        if locale.len() > 16 {
            return Err(invalid_issue(
                &["locale"],
                "too_big",
                "Locale must be at most 16 characters",
            ));
        }
    }
    let inputs = match object.get("inputs") {
        None => Map::new(),
        Some(Value::Object(inputs)) => inputs.clone(),
        Some(_) => {
            return Err(invalid_issue(
                &["inputs"],
                "invalid_type",
                "Invalid input: expected object",
            ));
        }
    };
    let chrome = report_host::load_merchant_chrome_state(state, merchant_id).await?;
    let draft_compatibility = classify_stored_report_spec(StoredSpecInput {
        spec_json: &parsed,
        stored_engine_version: Some(REPORT_ENGINE_VERSION),
        stored_spec_version: Some(REPORT_SPEC_VERSION),
    });
    let incompatible = if draft_compatibility.status == pg_report_engine::Compatibility::Compatible
    {
        None
    } else {
        Some((
            draft_compatibility
                .reason_code
                .map_or("REPORT_SPEC_INVALID", |code| code.as_str()),
            draft_compatibility.message.as_str(),
        ))
    };
    let dependency = pg_report_engine::report_chrome_dependency(
        &spec,
        &chrome.combined,
        ChromeScope::Merchant,
        incompatible,
    );
    if !dependency.ready {
        return Err(ApiError::new(
            409,
            dependency
                .reason_code
                .as_deref()
                .unwrap_or("REPORT_CHROME_UNAVAILABLE"),
            dependency
                .message
                .clone()
                .unwrap_or_else(|| "The selected header/footer is not available".to_owned()),
        )
        .with_details(json!({
            "chromeCode": dependency.broken_chrome_code,
            "dependency": dependency.to_json(),
        })));
    }
    let chrome_variables = report_host::merchant_identity_variables(state, merchant_id).await?;
    let actor = report_host::report_actor(principal);
    let scope_key = spec.merchant_scope_input_key().map(str::to_owned);
    if mode == "MOCK" {
        let params = report_host::ExecuteParams {
            spec: &spec,
            inputs: &inputs,
            actor: &actor,
            chrome: &chrome.combined,
            chrome_override: None,
            chrome_scope: ChromeScope::Merchant,
            merchant_id: Some(merchant_id),
            merchant_scope: None,
            asset_bundle_id: None,
            provided_files: extraction.files,
            allow_confidential_aml_bypass: false,
            chrome_variables,
            merchant_response: true,
            chrome_fallback_used: false,
        };
        let (bundle, _) = report_host::preview_bundle(state, &params).await?;
        return Ok(json_ok(&json!({
            "verification": verification,
            "bundle": bundle,
            "mode": "MOCK",
        })));
    }
    let application_ids = application_scope(principal);
    assert_spec_fits_application_scope(&spec, application_ids.as_deref())?;
    let mut forced_inputs = inputs;
    if let Some(scope_key) = scope_key {
        forced_inputs.insert(scope_key, Value::String(merchant_id.to_string()));
    }
    let merchant_scope = pg_report_engine::spec::MerchantScope {
        merchant_id: merchant_id.to_string(),
        application_ids: application_ids
            .clone()
            .unwrap_or_default()
            .iter()
            .map(Uuid::to_string)
            .collect(),
    };
    let fallback = report_host::merchant_fallback_used(&spec, &chrome.rows, &chrome.combined);
    let params = report_host::ExecuteParams {
        spec: &spec,
        inputs: &forced_inputs,
        actor: &actor,
        chrome: &chrome.combined,
        chrome_override: None,
        chrome_scope: ChromeScope::Merchant,
        merchant_id: Some(merchant_id),
        merchant_scope: Some(merchant_scope),
        asset_bundle_id: None,
        provided_files: extraction.files,
        allow_confidential_aml_bypass: false,
        chrome_variables,
        merchant_response: true,
        chrome_fallback_used: fallback,
    };
    let bundle = report_host::execute_report(state, &params).await?;
    Ok(json_ok(&json!({
        "verification": verification,
        "bundle": bundle,
        "mode": "LIVE",
    })))
}

/// Models of `spec` that a principal restricted to specific applications may not read.
///
/// `assertSpecFitsApplicationScope`: a restricted session user may only report on models that carry
/// an application column (`payment_attempts`); merchant-wide models are refused.
pub(crate) fn merchant_wide_models(spec: &ReportSpec) -> Vec<String> {
    let mut unsupported: Vec<String> = Vec::new();
    for dataset in &spec.datasets {
        let mut models = vec![dataset.from_model.clone()];
        models.extend(dataset.joins.iter().map(|join| join.target_model.clone()));
        for model in models {
            if unsupported.contains(&model) {
                continue;
            }
            let scoped = merchant_catalog()
                .model(&model)
                .and_then(|entry| entry.merchant_scopable.as_ref())
                .is_some_and(|scopable| scopable.application_id_column.is_some());
            if !scoped {
                unsupported.push(model);
            }
        }
    }
    unsupported
}

fn assert_spec_fits_application_scope(
    spec: &ReportSpec,
    application_ids: Option<&[Uuid]>,
) -> Result<(), ApiError> {
    if application_ids.is_none() {
        return Ok(());
    }
    let unsupported = merchant_wide_models(spec);
    if unsupported.is_empty() {
        Ok(())
    } else {
        Err(ApiError::new(
            403,
            "APP_SCOPE_RESTRICTED",
            "This report reads merchant-wide data and is not available to a user restricted to specific applications",
        )
        .with_details(json!({ "models": unsupported })))
    }
}

/// Whether a stored merchant report spec (`merchant_report_specs.spec_json`) is app-scope safe.
///
/// The signed-asset plane is merchant-level (a bundle has no application column), so a principal
/// restricted to specific applications may only download a bundle owned by a spec it could run.
#[must_use]
pub(crate) fn spec_json_fits_application_scope(spec_json: &Value) -> bool {
    serde_json::from_value::<ReportSpec>(spec_json.clone())
        .map(|spec| merchant_wide_models(&spec).is_empty())
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------------------------
// POST /report-engine/studio/specs
// ---------------------------------------------------------------------------------------------

async fn studio_save_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let (principal, merchant_id) = require_merchant_session(principal)?;
    assert_merchant_authority(principal, &["report_engine:author"])?;
    let actor = merchant_actor(principal, request);
    let policy = assert_engine_available(state, merchant_id).await?;
    assert_rate_limit(
        state,
        merchant_id,
        "verify",
        env_limit("MERCHANT_REPORT_VERIFY_PER_HOUR", DEFAULT_VERIFY_PER_HOUR),
    )
    .await?;
    let body = read_body_or_empty(request, payload).await?;
    let object = body_object(&body)?;
    reject_unknown_keys(object, &["specJson", "assetsZipBase64", "publish"])?;
    let (raw_spec_json, parsed) = spec_json_field(object)?;
    let zip_bytes = zip_bytes_of(object)?;
    let base64 = optional_string(object, "assetsZipBase64")?;
    let archive = report_host::decode_asset_archive(base64.as_deref())?;
    let extraction = report_host::extract_archive(archive.as_deref(), true);
    if extraction.has_errors() {
        return Err(ApiError::new(
            400,
            "REPORT_ASSET_BUNDLE_INVALID",
            "The asset archive is invalid",
        )
        .with_details(json!({ "diagnostics": diagnostics_json(&extraction.diagnostics) })));
    }
    let publish = optional_bool(object, "publish")?.unwrap_or(false);
    let verification = verify_merchant_spec_with_dry_run(
        &raw_spec_json,
        raw_spec_json.len(),
        zip_bytes.is_some(),
        policy.assets_enabled,
        &extraction.files,
        true,
    )
    .await;
    if verification.get("valid").and_then(Value::as_bool) != Some(true) {
        return Err(ApiError::new(
            400,
            "REPORT_SPEC_VERIFICATION_FAILED",
            "The report spec failed verification",
        )
        .with_details(json!({ "verification": verification })));
    }
    let normalized = pg_report_engine::normalize_spec(parsed);
    let spec: ReportSpec = serde_json::from_value(normalized.clone()).map_err(|_| {
        ApiError::new(
            400,
            "SCHEMA_VALIDATION_ERROR",
            "The report spec is not valid",
        )
    })?;
    let Some(report) = spec.report.as_ref() else {
        return Err(ApiError::new(
            400,
            "SCHEMA_VALIDATION_ERROR",
            "The report spec is not valid",
        ));
    };
    let code = report.code.clone();
    assert_quota(state, merchant_id, &code).await?;

    let staged = report_host::stage_merchant_assets(
        state,
        merchant_id,
        actor.id,
        archive.as_deref(),
        &spec.required_assets(),
    )
    .await?;
    let persisted_base = normalize_report_spec_for_storage(normalized);
    let supported_locales = locale_keys(&persisted_base);
    let default_locale = default_locale_of(&persisted_base);
    let category = report.category.clone().unwrap_or_default();
    let desired_version = i64::from(report.version.unwrap_or(1));

    let mut tx = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    let previous: Option<i32> = sqlx::query_scalar(
        "SELECT MAX(version) FROM merchant_report_specs WHERE merchant_id = $1 AND code = $2",
    )
    .bind(merchant_id)
    .bind(code.as_str())
    .fetch_one(&mut *tx)
    .await
    .map_err(database_error)?;
    let version_i64 = desired_version.max(i64::from(previous.unwrap_or(0)) + 1);
    let version = i32::try_from(version_i64).map_err(|_| ApiError::server_error())?;
    let mut persisted = persisted_base;
    set_report_version(&mut persisted, version);
    let spec_sha256 = pg_report_engine::spec_hash(&persisted);
    if publish {
        sqlx::query(
            "UPDATE merchant_report_specs SET is_latest_published = false, updated_at = now()
              WHERE merchant_id = $1 AND code = $2 AND is_latest_published = true",
        )
        .bind(merchant_id)
        .bind(code.as_str())
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
    }
    let id = pg_types::new_v7();
    let inserted = sqlx::query(
        r#"INSERT INTO merchant_report_specs (
               id, merchant_id, code, version, category, status, is_latest_published,
               supported_locales, default_locale, engine_version, spec_schema_version,
               authoring_transcript_version, spec_json, spec_sha256, verification_report_json,
               asset_bundle_id, created_by_user_id, published_by_user_id, published_at,
               created_at, updated_at)
           VALUES ($1, $2, $3, $4, $5, $6::text::"ReportSpecStatus", $7, $8, $9, $10, $11, $12,
                   $13::jsonb, $14, $15::jsonb, $16, $17, $18, $19, now(), now())
           RETURNING id"#,
    )
    .bind(id)
    .bind(merchant_id)
    .bind(code.as_str())
    .bind(version)
    .bind(category.as_str())
    .bind(if publish { "PUBLISHED" } else { "VERIFIED" })
    .bind(publish)
    .bind(text_array(&supported_locales))
    .bind(default_locale.as_str())
    .bind(REPORT_ENGINE_VERSION)
    .bind(REPORT_SPEC_VERSION)
    .bind(REPORT_TRANSCRIPT_VERSION)
    .bind(&persisted)
    .bind(spec_sha256.as_str())
    .bind(&verification)
    .bind(staged.asset_bundle_id)
    .bind(actor.id)
    .bind(if publish { Some(actor.id) } else { None })
    .bind(if publish { Some(Utc::now()) } else { None })
    .fetch_one(&mut *tx)
    .await;
    let id = match inserted {
        Ok(row) => row
            .try_get::<Uuid, _>("id")
            .map_err(|_| ApiError::server_error())?,
        Err(error) => {
            let _ = tx.rollback().await;
            if is_unique_violation(&error) {
                return Err(ApiError::new(
                    409,
                    "MERCHANT_REPORT_SPEC_CONFLICT",
                    "Another version was saved at the same time; retry",
                ));
            }
            return Err(database_error(error));
        }
    };
    write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        if publish {
            "MERCHANT_REPORT_PUBLISHED"
        } else {
            "MERCHANT_REPORT_VERIFIED"
        },
        "MERCHANT_REPORT_SPEC",
        &id.to_string(),
        Value::Null,
        json!({
            "merchantId": merchant_id,
            "code": code,
            "version": version,
            "status": if publish { "PUBLISHED" } else { "VERIFIED" },
            "specSha256": spec_sha256,
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok(json_response(
        StatusCode::CREATED,
        &json!({
            "id": id,
            "code": code,
            "version": version,
            "status": if publish { "PUBLISHED" } else { "VERIFIED" },
            "verification": verification,
        }),
    ))
}

// ---------------------------------------------------------------------------------------------
// POST /report-engine/studio/specs/:id/publish
// ---------------------------------------------------------------------------------------------

#[allow(clippy::collapsible_if)]
async fn studio_publish_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    _payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let (principal, merchant_id) = require_merchant_session(principal)?;
    assert_merchant_authority(principal, &["report_engine:author"])?;
    let actor = merchant_actor(principal, request);
    let policy = assert_engine_available(state, merchant_id).await?;
    let id = path_uuid(
        request,
        6,
        "MERCHANT_REPORT_SPEC_NOT_FOUND",
        "The report spec does not exist",
    )?;
    let existing = load_spec(&state.pools.main, id, merchant_id)
        .await?
        .ok_or_else(spec_not_found)?;
    if existing.status != "VERIFIED" {
        return Err(ApiError::new(
            409,
            "MERCHANT_REPORT_SPEC_NOT_VERIFIED",
            "Only a verified version can be published",
        )
        .with_details(json!({ "status": existing.status })));
    }
    let compatibility = existing.compatibility();
    if compatibility_status(&compatibility) != Some("COMPATIBLE") {
        return Err(compatibility_api_error(
            "REPORT",
            &existing.id.to_string(),
            &compatibility,
        ));
    }
    let _spec: ReportSpec = serde_json::from_value(existing.spec_json.clone())
        .map_err(|_| compatibility_api_error("REPORT", &existing.id.to_string(), &compatibility))?;
    let files = match existing.asset_bundle_id {
        Some(bundle_id) => {
            host_assets::load_bundle_files(state, bundle_id, Some(merchant_id)).await?
        }
        None => BTreeMap::new(),
    };
    let verification = verify_merchant_spec_with_dry_run(
        &serde_json::to_string(&existing.spec_json).unwrap_or_default(),
        existing.spec_bytes(),
        !files.is_empty(),
        policy.assets_enabled,
        &files,
        true,
    )
    .await;
    if verification.get("valid").and_then(Value::as_bool) != Some(true) {
        return Err(ApiError::new(
            400,
            "REPORT_SPEC_VERIFICATION_FAILED",
            "The report spec no longer passes verification",
        )
        .with_details(json!({ "verification": verification })));
    }

    let mut tx = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    let newer: Option<i32> = sqlx::query_scalar(
        "SELECT version FROM merchant_report_specs
          WHERE merchant_id = $1 AND code = $2 AND status = 'PUBLISHED' AND version > $3
          ORDER BY version DESC LIMIT 1",
    )
    .bind(merchant_id)
    .bind(existing.code.as_str())
    .bind(existing.version)
    .fetch_optional(&mut *tx)
    .await
    .map_err(database_error)?;
    if let Some(published_version) = newer {
        let _ = tx.rollback().await;
        return Err(ApiError::new(
            409,
            "MERCHANT_REPORT_NEWER_VERSION_PUBLISHED",
            "A newer version of this report is already published",
        )
        .with_details(json!({ "publishedVersion": published_version })));
    }
    sqlx::query(
        "UPDATE merchant_report_specs SET is_latest_published = false, updated_at = now()
          WHERE merchant_id = $1 AND code = $2 AND is_latest_published = true AND id <> $3",
    )
    .bind(merchant_id)
    .bind(existing.code.as_str())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    let claimed = sqlx::query(
        r#"UPDATE merchant_report_specs
              SET status = 'PUBLISHED', is_latest_published = true, published_by_user_id = $3,
                  published_at = now(), verification_report_json = $4::jsonb, updated_at = now()
            WHERE id = $1 AND merchant_id = $2 AND status = 'VERIFIED'"#,
    )
    .bind(id)
    .bind(merchant_id)
    .bind(actor.id)
    .bind(&verification)
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    if claimed.rows_affected() != 1 {
        let _ = tx.rollback().await;
        return Err(ApiError::new(
            409,
            "MERCHANT_REPORT_SPEC_NOT_VERIFIED",
            "Only a verified version can be published",
        ));
    }
    write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "MERCHANT_REPORT_PUBLISHED",
        "MERCHANT_REPORT_SPEC",
        &id.to_string(),
        json!({
            "status": existing.status,
            "isLatestPublished": existing.is_latest_published,
        }),
        json!({
            "status": "PUBLISHED",
            "isLatestPublished": true,
            "merchantId": merchant_id,
        }),
    )
    .await?;
    if let Err(error) = tx.commit().await {
        if is_unique_violation(&error) {
            return Err(ApiError::new(
                409,
                "MERCHANT_REPORT_PUBLISH_CONFLICT",
                "Another version was published at the same time; retry",
            ));
        }
        return Err(database_error(error));
    }
    Ok(json_ok(&json!({
        "id": id,
        "code": existing.code,
        "version": existing.version,
        "status": "PUBLISHED",
        "verification": verification,
    })))
}

// ---------------------------------------------------------------------------------------------
// POST /report-engine/studio/specs/:id/archive
// ---------------------------------------------------------------------------------------------

async fn studio_archive_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    _payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let (principal, merchant_id) = require_merchant_session(principal)?;
    assert_merchant_authority(principal, &["report_engine:author"])?;
    let actor = merchant_actor(principal, request);
    assert_engine_available(state, merchant_id).await?;
    let id = path_uuid(
        request,
        6,
        "MERCHANT_REPORT_SPEC_NOT_FOUND",
        "The report spec does not exist",
    )?;
    let existing = load_spec(&state.pools.main, id, merchant_id)
        .await?
        .ok_or_else(spec_not_found)?;
    if existing.status == "ARCHIVED" {
        return Ok(json_ok(&json!({
            "id": id,
            "status": "ARCHIVED",
            "isLatestPublished": false,
            "promotedSpecId": Value::Null,
        })));
    }

    let mut tx = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    sqlx::query(
        "UPDATE merchant_report_specs SET status = 'ARCHIVED', is_latest_published = false,
                updated_at = now()
          WHERE id = $1 AND merchant_id = $2",
    )
    .bind(id)
    .bind(merchant_id)
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    let mut promoted: Option<Uuid> = None;
    if existing.is_latest_published {
        let candidates = sqlx::query(
            "SELECT id, spec_json, engine_version, spec_schema_version
               FROM merchant_report_specs
              WHERE merchant_id = $1 AND code = $2 AND status = 'PUBLISHED' AND id <> $3
              ORDER BY version DESC",
        )
        .bind(merchant_id)
        .bind(existing.code.as_str())
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(database_error)?;
        for candidate in &candidates {
            let candidate_id: Uuid = candidate
                .try_get("id")
                .map_err(|_| ApiError::server_error())?;
            let candidate_spec: Value = candidate.try_get("spec_json").unwrap_or(Value::Null);
            let engine: Option<String> = candidate.try_get("engine_version").unwrap_or(None);
            let schema: Option<String> = candidate.try_get("spec_schema_version").unwrap_or(None);
            let compatibility =
                report_compatibility(&candidate_spec, engine.as_deref(), schema.as_deref());
            if compatibility_status(&compatibility) == Some("COMPATIBLE") {
                promoted = Some(candidate_id);
                break;
            }
        }
        if let Some(promoted_id) = promoted {
            sqlx::query(
                "UPDATE merchant_report_specs SET is_latest_published = true, updated_at = now()
                  WHERE id = $1 AND merchant_id = $2",
            )
            .bind(promoted_id)
            .bind(merchant_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
    }
    write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "MERCHANT_REPORT_ARCHIVED",
        "MERCHANT_REPORT_SPEC",
        &id.to_string(),
        json!({
            "status": existing.status,
            "isLatestPublished": existing.is_latest_published,
        }),
        json!({
            "status": "ARCHIVED",
            "promotedSpecId": promoted.map(|value| value.to_string()),
            "merchantId": merchant_id,
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok(json_ok(&json!({
        "id": id,
        "status": "ARCHIVED",
        "isLatestPublished": false,
        "promotedSpecId": promoted.map(|value| value.to_string()),
    })))
}

// ---------------------------------------------------------------------------------------------
// POST /report-engine/studio/templates/:code/clone
// ---------------------------------------------------------------------------------------------

fn clone_code(requested: Option<&str>, base: &str) -> String {
    let raw = requested
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{base}-mine"));
    raw.chars().take(64).collect()
}

async fn studio_clone_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let (principal, merchant_id) = require_merchant_session(principal)?;
    assert_merchant_authority(principal, &["report_engine:author"])?;
    let actor = merchant_actor(principal, request);
    let policy = assert_engine_available(state, merchant_id).await?;
    let code = path_segment(request, 7)
        .filter(|value| !value.is_empty() && value.len() <= 64)
        .map(str::to_owned)
        .ok_or_else(|| {
            invalid_issue(
                &["code"],
                "too_big",
                "Template code must be 1-64 characters",
            )
        })?;
    let body = read_body_or_empty(request, payload).await?;
    let object = body_object(&body)?;
    reject_unknown_keys(object, &["code"])?;
    let requested_code = optional_string(object, "code")?;
    if requested_code
        .as_deref()
        .is_some_and(|value| value.is_empty() || value.len() > 64)
    {
        return Err(invalid_issue(
            &["code"],
            "too_big",
            "Clone code must be 1-64 characters",
        ));
    }

    let template = sqlx::query(
        "SELECT id, code, version, audience_scope::text AS audience_scope, spec_json
           FROM report_definition_specs
          WHERE code = $1 AND status = 'PUBLISHED' AND is_latest_published = true
          ORDER BY version DESC LIMIT 1",
    )
    .bind(code.as_str())
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?
    .ok_or_else(|| ApiError::new(404, "REPORT_NOT_FOUND", "The template does not exist"))?;
    let template_version: i32 = template
        .try_get("version")
        .map_err(|_| ApiError::server_error())?;
    let audience: String = template
        .try_get("audience_scope")
        .map_err(|_| ApiError::server_error())?;
    if audience != "MERCHANT_FACING" && audience != "BOTH" {
        return Err(ApiError::new(
            403,
            "REPORT_ACCESS_DENIED",
            "This template is not available to merchants",
        ));
    }
    let template_spec: Value =
        pg_report_engine::normalize_spec(template.try_get("spec_json").unwrap_or(Value::Null));
    let parsed_template: ReportSpec =
        serde_json::from_value(template_spec.clone()).map_err(|_| ApiError::server_error())?;
    let base_code = parsed_template
        .report
        .as_ref()
        .map(|report| report.code.clone())
        .ok_or_else(ApiError::server_error)?;
    if !parsed_template.required_assets().is_empty() {
        let (status, code) = if policy.assets_enabled {
            (409, "MERCHANT_TEMPLATE_ASSETS_NOT_CLONEABLE")
        } else {
            (409, "MERCHANT_REPORT_ASSETS_DISABLED")
        };
        let message = if policy.assets_enabled {
            "This template uses assets; attach your own asset bundle by re-authoring the spec"
        } else {
            "Merchant report asset bundles are disabled by platform policy"
        };
        return Err(ApiError::new(status, code, message));
    }
    let clone_code = clone_code(requested_code.as_deref(), &base_code);
    let Value::Object(mut cloned) = template_spec else {
        return Err(ApiError::server_error());
    };
    {
        let Some(report) = cloned.get_mut("report").and_then(Value::as_object_mut) else {
            return Err(ApiError::server_error());
        };
        report.insert("code".to_owned(), Value::String(clone_code.clone()));
        report.insert("version".to_owned(), json!(1));
    }
    let cloned = Value::Object(cloned);
    let cloned_raw = serde_json::to_string(&cloned).map_err(|_| ApiError::server_error())?;
    let verification = verify_merchant_spec_with_dry_run(
        &cloned_raw,
        cloned_raw.len(),
        false,
        policy.assets_enabled,
        &BTreeMap::new(),
        true,
    )
    .await;
    if verification.get("valid").and_then(Value::as_bool) != Some(true) {
        return Err(ApiError::new(
            409,
            "MERCHANT_TEMPLATE_NOT_CLONEABLE",
            "This template is not valid on the merchant line",
        )
        .with_details(json!({ "verification": verification })));
    }
    assert_quota(state, merchant_id, &clone_code).await?;
    let category = cloned
        .get("report")
        .and_then(|report| report.get("category"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let supported_locales = locale_keys(&cloned);
    let default_locale = default_locale_of(&cloned);
    let spec_sha256 = pg_report_engine::spec_hash(&cloned);

    let mut tx = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    let id = pg_types::new_v7();
    let inserted = sqlx::query(
        r#"INSERT INTO merchant_report_specs (
               id, merchant_id, code, version, category, status, is_latest_published,
               supported_locales, default_locale, engine_version, spec_schema_version,
               authoring_transcript_version, spec_json, spec_sha256, verification_report_json,
               created_by_user_id, created_at, updated_at)
           VALUES ($1, $2, $3, 1, $4, 'VERIFIED'::"ReportSpecStatus", false, $5, $6, $7, $8, $9,
                   $10::jsonb, $11, $12::jsonb, $13, now(), now())
           RETURNING id"#,
    )
    .bind(id)
    .bind(merchant_id)
    .bind(clone_code.as_str())
    .bind(category.as_str())
    .bind(text_array(&supported_locales))
    .bind(default_locale.as_str())
    .bind(REPORT_ENGINE_VERSION)
    .bind(REPORT_SPEC_VERSION)
    .bind(REPORT_TRANSCRIPT_VERSION)
    .bind(&cloned)
    .bind(spec_sha256.as_str())
    .bind(&verification)
    .bind(actor.id)
    .fetch_one(&mut *tx)
    .await;
    let id = match inserted {
        Ok(row) => row
            .try_get::<Uuid, _>("id")
            .map_err(|_| ApiError::server_error())?,
        Err(error) => {
            let _ = tx.rollback().await;
            if is_unique_violation(&error) {
                return Err(ApiError::new(
                    409,
                    "MERCHANT_REPORT_CLONE_CONFLICT",
                    "A report with this code already exists",
                ));
            }
            return Err(database_error(error));
        }
    };
    write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "MERCHANT_REPORT_TEMPLATE_CLONED",
        "MERCHANT_REPORT_SPEC",
        &id.to_string(),
        json!({ "templateCode": code, "templateVersion": template_version }),
        json!({ "merchantId": merchant_id, "code": clone_code, "version": 1 }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok(json_response(
        StatusCode::CREATED,
        &json!({
            "id": id,
            "code": clone_code,
            "version": 1,
            "status": "VERIFIED",
            "verification": verification,
        }),
    ))
}

// ---------------------------------------------------------------------------------------------
// POST /report-engine/studio/chrome
// ---------------------------------------------------------------------------------------------

async fn chrome_save_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let (principal, merchant_id) = require_merchant_session(principal)?;
    assert_merchant_authority(principal, &["report_engine:author"])?;
    let policy = assert_engine_available(state, merchant_id).await?;
    let body = read_body_or_empty(request, payload).await?;
    let object = body_object(&body)?;
    reject_unknown_keys(
        object,
        &["specJson", "assetsZipBase64", "publish", "makeDefault"],
    )?;
    let publish = optional_bool(object, "publish")?.unwrap_or(false);
    let make_default_requested = optional_bool(object, "makeDefault")?.unwrap_or(false);
    if publish || make_default_requested {
        require_merchant_admin(principal)?;
    }
    let (raw_from_body, mut spec) =
        require_parsed_spec_json(object, "The header/footer spec is not valid JSON")?;
    let mut issues = normalize_and_check_chrome_spec(&mut spec);
    if !issues.is_empty() {
        issues.truncate(50);
        return Err(ApiError::new(
            400,
            "SCHEMA_VALIDATION_ERROR",
            "The header/footer spec is not valid",
        )
        .with_details(json!({ "issues": issues })));
    }
    let required_assets = spec
        .get("required_assets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !policy.assets_enabled && !required_assets.is_empty() {
        return Err(ApiError::new(
            409,
            "MERCHANT_REPORT_CHROME_ASSETS_DISABLED",
            "Merchant report assets are disabled by platform policy",
        ));
    }
    let raw_spec_json = if object.get("specJson").is_some_and(Value::is_string) {
        raw_from_body
    } else {
        serde_json::to_string(&spec).map_err(|_| ApiError::server_error())?
    };
    let zip_bytes = zip_bytes_of(object)?;
    let base64 = optional_string(object, "assetsZipBase64")?;
    let archive = report_host::decode_asset_archive(base64.as_deref())?;
    let extraction = report_host::extract_archive(archive.as_deref(), true);
    if extraction.has_errors() {
        return Err(ApiError::new(
            400,
            "REPORT_ASSET_BUNDLE_INVALID",
            "The asset archive is invalid",
        )
        .with_details(json!({ "diagnostics": diagnostics_json(&extraction.diagnostics) })));
    }
    if !policy.assets_enabled && (zip_bytes.is_some() || !required_assets.is_empty()) {
        return Err(ApiError::new(
            409,
            "MERCHANT_REPORT_CHROME_ASSETS_DISABLED",
            "Merchant report assets are disabled by platform policy",
        ));
    }
    let diagnostics =
        pg_report_engine::chrome::chrome_verification_diagnostics(&spec, &extraction.files);
    let verification = chrome_verification_report(&issues, &diagnostics, &spec);
    if verification.get("valid").and_then(Value::as_bool) != Some(true) {
        return Err(ApiError::new(
            400,
            "MERCHANT_REPORT_CHROME_VERIFICATION_FAILED",
            "The header/footer failed verification",
        )
        .with_details(json!({ "verification": verification })));
    }
    let actor = merchant_actor(principal, request);
    let staged = report_host::stage_merchant_assets(
        state,
        merchant_id,
        actor.id,
        archive.as_deref(),
        &pg_report_engine::chrome::chrome_required_assets(&spec),
    )
    .await?;
    let spec_sha256 = pg_crypto::sha256_hex(raw_spec_json.as_bytes());
    let chrome = spec
        .get("chrome")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let code = chrome
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let name = chrome
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let chrome_type = chrome
        .get("chrome_type")
        .and_then(Value::as_str)
        .unwrap_or("HEADER")
        .to_owned();
    let supported_locales = locale_keys(&spec);

    let saved = save_chrome_transaction(
        state,
        merchant_id,
        &actor,
        &spec,
        &code,
        &name,
        &chrome_type,
        &supported_locales,
        &spec_sha256,
        staged.asset_bundle_id,
        publish,
        make_default_requested,
    )
    .await
    .map_err(|error| {
        if error.code.starts_with("MERCHANT_") {
            error
        } else {
            ApiError::new(
                409,
                "MERCHANT_REPORT_CHROME_SAVE_CONFLICT",
                "The header/footer could not be saved; retry",
            )
        }
    })?;
    Ok(json_response(
        StatusCode::CREATED,
        &json!({
            "id": saved.id,
            "code": saved.code,
            "version": saved.version,
            "status": saved.status,
            "isDefaultForMerchant": saved.is_default,
            "verification": verification,
        }),
    ))
}

struct SavedChrome {
    id: Uuid,
    code: String,
    version: i32,
    status: String,
    is_default: bool,
}

#[allow(clippy::too_many_arguments)]
async fn save_chrome_transaction(
    state: &AppState,
    merchant_id: Uuid,
    actor: &AuditActor,
    spec: &Value,
    code: &str,
    name: &str,
    chrome_type: &str,
    supported_locales: &[String],
    spec_sha256: &str,
    asset_bundle_id: Option<Uuid>,
    publish: bool,
    make_default_requested: bool,
) -> Result<SavedChrome, ApiError> {
    let mut tx = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    let previous: Option<i32> = sqlx::query_scalar(
        "SELECT MAX(version) FROM merchant_report_chrome_specs
          WHERE merchant_id = $1 AND code = $2",
    )
    .bind(merchant_id)
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .map_err(database_error)?;
    let version = i32::try_from(i64::from(previous.unwrap_or(0)) + 1)
        .map_err(|_| ApiError::server_error())?;
    let mut superseded: Vec<(Uuid, i32, bool)> = Vec::new();
    if publish {
        let rows = sqlx::query(
            "SELECT id, version, is_default_for_merchant
               FROM merchant_report_chrome_specs
              WHERE merchant_id = $1 AND code = $2 AND status = 'PUBLISHED'",
        )
        .bind(merchant_id)
        .bind(code)
        .fetch_all(&mut *tx)
        .await
        .map_err(database_error)?;
        for row in &rows {
            superseded.push((
                row.try_get("id").map_err(|_| ApiError::server_error())?,
                row.try_get("version")
                    .map_err(|_| ApiError::server_error())?,
                row.try_get("is_default_for_merchant")
                    .map_err(|_| ApiError::server_error())?,
            ));
        }
        if !superseded.is_empty() {
            let ids: Vec<Uuid> = superseded.iter().map(|(id, _, _)| *id).collect();
            sqlx::query(
                "UPDATE merchant_report_chrome_specs
                    SET status = 'ARCHIVED', is_default_for_merchant = false, updated_at = now()
                  WHERE id = ANY($1::uuid[]) AND merchant_id = $2",
            )
            .bind(ids)
            .bind(merchant_id)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
        }
    }
    let make_default = publish
        && (make_default_requested || superseded.iter().any(|(_, _, is_default)| *is_default));
    if make_default {
        sqlx::query(
            "UPDATE merchant_report_chrome_specs
                SET is_default_for_merchant = false, updated_at = now()
              WHERE merchant_id = $1 AND chrome_type = $2::text::\"ReportChromeType\"
                AND is_default_for_merchant = true",
        )
        .bind(merchant_id)
        .bind(chrome_type)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
    }
    let id = pg_types::new_v7();
    let inserted = sqlx::query(
        r#"INSERT INTO merchant_report_chrome_specs (
               id, merchant_id, code, version, name, chrome_type, status,
               is_default_for_merchant, engine_version, spec_schema_version,
               authoring_transcript_version, supported_locales, spec_json, spec_sha256,
               asset_bundle_id, created_by_user_id, published_by_user_id, published_at,
               created_at, updated_at)
           VALUES ($1, $2, $3, $4, $5, $6::text::"ReportChromeType",
                   $7::text::"ReportSpecStatus", $8, $9, $10, $11, $12, $13::jsonb, $14, $15, $16,
                   $17, $18, now(), now())
           RETURNING id"#,
    )
    .bind(id)
    .bind(merchant_id)
    .bind(code)
    .bind(version)
    .bind(name)
    .bind(chrome_type)
    .bind(if publish { "PUBLISHED" } else { "VERIFIED" })
    .bind(make_default)
    .bind(REPORT_ENGINE_VERSION)
    .bind(REPORT_CHROME_SPEC_VERSION)
    .bind(REPORT_CHROME_TRANSCRIPT_VERSION)
    .bind(text_array(supported_locales))
    .bind(spec)
    .bind(spec_sha256)
    .bind(asset_bundle_id)
    .bind(actor.id)
    .bind(if publish { Some(actor.id) } else { None })
    .bind(if publish { Some(Utc::now()) } else { None })
    .fetch_one(&mut *tx)
    .await;
    let id = match inserted {
        Ok(row) => row
            .try_get::<Uuid, _>("id")
            .map_err(|_| ApiError::server_error())?,
        Err(error) => {
            let _ = tx.rollback().await;
            return Err(database_error(error));
        }
    };
    let before = if superseded.is_empty() {
        Value::Null
    } else {
        json!({
            "superseded": superseded
                .iter()
                .map(|(id, version, is_default)| json!({
                    "id": id,
                    "version": version,
                    "isDefaultForMerchant": is_default,
                }))
                .collect::<Vec<Value>>(),
        })
    };
    write_audit_on(
        &mut tx,
        actor,
        state.pools.audit.is_some(),
        if publish {
            "MERCHANT_REPORT_CHROME_PUBLISHED"
        } else {
            "MERCHANT_REPORT_CHROME_VERIFIED"
        },
        "MERCHANT_REPORT_CHROME_SPEC",
        &id.to_string(),
        before,
        json!({
            "merchantId": merchant_id,
            "code": code,
            "version": version,
            "chromeType": chrome_type,
            "status": if publish { "PUBLISHED" } else { "VERIFIED" },
            "isDefaultForMerchant": make_default,
            "specSha256": spec_sha256,
            "assetBundleId": asset_bundle_id,
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok(SavedChrome {
        id,
        code: code.to_owned(),
        version,
        status: if publish { "PUBLISHED" } else { "VERIFIED" }.to_owned(),
        is_default: make_default,
    })
}

// ---------------------------------------------------------------------------------------------
// POST /report-engine/studio/chrome/:id/archive
// ---------------------------------------------------------------------------------------------

async fn chrome_archive_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    _payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let (principal, merchant_id) = require_merchant_session(principal)?;
    assert_merchant_authority(principal, &["report_engine:author"])?;
    let id = path_uuid(
        request,
        6,
        "MERCHANT_REPORT_CHROME_NOT_FOUND",
        "The header/footer does not exist",
    )?;
    let existing = load_chrome(&state.pools.main, id, merchant_id)
        .await?
        .ok_or_else(chrome_not_found)?;
    if existing.is_default_for_merchant {
        require_merchant_admin(principal)?;
    }
    if existing.status == "ARCHIVED" {
        return Ok(json_ok(&json!({
            "id": id,
            "status": "ARCHIVED",
            "isDefaultForMerchant": false,
        })));
    }
    let actor = merchant_actor(principal, request);
    let mut tx = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    sqlx::query(
        "UPDATE merchant_report_chrome_specs
            SET status = 'ARCHIVED',
                is_default_for_merchant = false,
                default_revoked_at = CASE WHEN is_default_for_merchant THEN now()
                                          ELSE default_revoked_at END,
                default_revoked_reason = CASE WHEN is_default_for_merchant THEN 'ARCHIVED'
                                              ELSE default_revoked_reason END,
                updated_at = now()
          WHERE id = $1 AND merchant_id = $2",
    )
    .bind(id)
    .bind(merchant_id)
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "MERCHANT_REPORT_CHROME_ARCHIVED",
        "MERCHANT_REPORT_CHROME_SPEC",
        &id.to_string(),
        json!({
            "status": existing.status,
            "isDefaultForMerchant": existing.is_default_for_merchant,
        }),
        json!({
            "status": "ARCHIVED",
            "isDefaultForMerchant": false,
            "merchantId": merchant_id,
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok(json_ok(&json!({
        "id": id,
        "status": "ARCHIVED",
        "isDefaultForMerchant": false,
    })))
}

// ---------------------------------------------------------------------------------------------
// POST /report-engine/studio/chrome/:id/set-default
// ---------------------------------------------------------------------------------------------

async fn chrome_set_default_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let (principal, merchant_id) = require_merchant_session(principal)?;
    assert_merchant_authority(principal, &["report_engine:author"])?;
    require_merchant_admin(principal)?;
    let id = path_uuid(
        request,
        6,
        "MERCHANT_REPORT_CHROME_NOT_FOUND",
        "The header/footer does not exist",
    )?;
    let body = read_body_or_empty(request, payload).await?;
    let object = body_object(&body)?;
    reject_unknown_keys(object, &["isDefault"])?;
    let is_default = required_bool(object, "isDefault")?;
    let existing = load_chrome(&state.pools.main, id, merchant_id)
        .await?
        .ok_or_else(chrome_not_found)?;
    if is_default && existing.status != "PUBLISHED" {
        return Err(ApiError::new(
            409,
            "MERCHANT_REPORT_CHROME_NOT_PUBLISHED",
            "Only a published header/footer can be the default",
        ));
    }
    if is_default {
        let compatibility = existing.compatibility();
        if compatibility_status(&compatibility) != Some("COMPATIBLE") {
            return Err(compatibility_api_error(
                "CHROME",
                &existing.id.to_string(),
                &compatibility,
            ));
        }
    }
    let actor = merchant_actor(principal, request);
    let mut tx = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    if is_default {
        sqlx::query(
            "UPDATE merchant_report_chrome_specs
                SET is_default_for_merchant = false, updated_at = now()
              WHERE merchant_id = $1 AND chrome_type = $2::text::\"ReportChromeType\"
                AND is_default_for_merchant = true",
        )
        .bind(merchant_id)
        .bind(existing.chrome_type.as_str())
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
    }
    sqlx::query(
        "UPDATE merchant_report_chrome_specs
            SET is_default_for_merchant = $3,
                default_revoked_at = CASE WHEN $3 THEN NULL ELSE default_revoked_at END,
                default_revoked_reason = CASE WHEN $3 THEN NULL ELSE default_revoked_reason END,
                updated_at = now()
          WHERE id = $1 AND merchant_id = $2",
    )
    .bind(id)
    .bind(merchant_id)
    .bind(is_default)
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "MERCHANT_REPORT_CHROME_DEFAULT_CHANGED",
        "MERCHANT_REPORT_CHROME_SPEC",
        &id.to_string(),
        json!({ "isDefaultForMerchant": existing.is_default_for_merchant }),
        json!({
            "isDefaultForMerchant": is_default,
            "merchantId": merchant_id,
            "chromeType": existing.chrome_type,
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    Ok(json_ok(&json!({
        "id": id,
        "isDefaultForMerchant": is_default,
    })))
}

// ---------------------------------------------------------------------------------------------
// POST /report-engine/catalog/:code/execute
// ---------------------------------------------------------------------------------------------

struct ExecuteSpecRow {
    id: Uuid,
    code: String,
    version: i32,
    audience_scope: String,
    requires_confidential_aml: bool,
    engine_version: Option<String>,
    spec_schema_version: Option<String>,
    spec_json: Value,
    asset_bundle_id: Option<Uuid>,
    own: bool,
}

async fn catalog_execute_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    catalog_execute_inner_with(state, request, principal, payload, false).await
}

async fn catalog_execute_inner_with(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
    allow_api_token: bool,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let (principal, merchant_id) = if allow_api_token {
        super::require_merchant_principal(principal)?
    } else {
        require_merchant_session(principal)?
    };
    assert_merchant_authority(principal, &["report_engine:run", "report:read"])?;
    let policy = assert_engine_available(state, merchant_id).await?;
    let code = path_segment(request, 5)
        .filter(|value| !value.is_empty() && value.len() <= 64)
        .map(str::to_owned)
        .ok_or_else(|| {
            invalid_issue(&["code"], "too_big", "Report code must be 1-64 characters")
        })?;
    let body = read_body_or_empty(request, payload).await?;
    let object = body_object(&body)?;
    reject_unknown_keys(object, &["inputs", "locale", "renderMode"])?;
    let inputs = match object.get("inputs") {
        None => Map::new(),
        Some(Value::Object(inputs)) => inputs.clone(),
        Some(_) => {
            return Err(invalid_issue(
                &["inputs"],
                "invalid_type",
                "Invalid input: expected object",
            ));
        }
    };
    let locale = optional_string(object, "locale")?;
    if locale.as_deref().is_some_and(|value| value.len() > 16) {
        return Err(invalid_issue(
            &["locale"],
            "too_big",
            "Locale must be at most 16 characters",
        ));
    }
    let render_mode = optional_string(object, "renderMode")?;
    if render_mode
        .as_deref()
        .is_some_and(|value| value != "CLIENT_PAGED_VECTOR" && value != "SERVER_PDF")
    {
        return Err(invalid_issue(
            &["renderMode"],
            "invalid_value",
            "Invalid enum value; expected CLIENT_PAGED_VECTOR or SERVER_PDF",
        ));
    }

    let own = sqlx::query(
        "SELECT id, code, version, engine_version, spec_schema_version, spec_json, asset_bundle_id
           FROM merchant_report_specs
          WHERE merchant_id = $1 AND code = $2 AND status = 'PUBLISHED'
            AND is_latest_published = true
          ORDER BY version DESC LIMIT 1",
    )
    .bind(merchant_id)
    .bind(code.as_str())
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database_error)?;
    let row = match own {
        Some(row) => ExecuteSpecRow {
            id: row.try_get("id").map_err(|_| ApiError::server_error())?,
            code: row.try_get("code").map_err(|_| ApiError::server_error())?,
            version: row
                .try_get("version")
                .map_err(|_| ApiError::server_error())?,
            audience_scope: "MERCHANT_FACING".to_owned(),
            requires_confidential_aml: false,
            engine_version: row.try_get("engine_version").unwrap_or(None),
            spec_schema_version: row.try_get("spec_schema_version").unwrap_or(None),
            spec_json: row.try_get("spec_json").unwrap_or(Value::Null),
            asset_bundle_id: row.try_get("asset_bundle_id").unwrap_or(None),
            own: true,
        },
        None => {
            let template = sqlx::query(
                "SELECT id, code, version, audience_scope::text AS audience_scope,
                        requires_confidential_aml, engine_version, spec_schema_version, spec_json
                   FROM report_definition_specs
                  WHERE code = $1 AND status = 'PUBLISHED' AND is_latest_published = true
                  ORDER BY version DESC LIMIT 1",
            )
            .bind(code.as_str())
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database_error)?
            .ok_or_else(|| {
                ApiError::new(
                    404,
                    "REPORT_NOT_FOUND",
                    "The published report does not exist",
                )
            })?;
            ExecuteSpecRow {
                id: template
                    .try_get("id")
                    .map_err(|_| ApiError::server_error())?,
                code: template
                    .try_get("code")
                    .map_err(|_| ApiError::server_error())?,
                version: template
                    .try_get("version")
                    .map_err(|_| ApiError::server_error())?,
                audience_scope: template
                    .try_get("audience_scope")
                    .map_err(|_| ApiError::server_error())?,
                requires_confidential_aml: template
                    .try_get("requires_confidential_aml")
                    .unwrap_or(false),
                engine_version: template.try_get("engine_version").unwrap_or(None),
                spec_schema_version: template.try_get("spec_schema_version").unwrap_or(None),
                spec_json: template.try_get("spec_json").unwrap_or(Value::Null),
                asset_bundle_id: None,
                own: false,
            }
        }
    };
    if !row.own && row.audience_scope != "MERCHANT_FACING" && row.audience_scope != "BOTH" {
        return Err(ApiError::new(
            403,
            "REPORT_ACCESS_DENIED",
            "This report is not available to merchants",
        ));
    }
    if !row.own && row.requires_confidential_aml {
        return Err(ApiError::new(
            403,
            "REPORT_ACCESS_DENIED",
            "This report is not available to merchants",
        ));
    }
    let compatibility = report_compatibility(
        &row.spec_json,
        row.engine_version.as_deref(),
        row.spec_schema_version.as_deref(),
    );
    if compatibility_status(&compatibility) != Some("COMPATIBLE") {
        return Err(compatibility_api_error(
            "REPORT",
            &row.id.to_string(),
            &compatibility,
        ));
    }
    let spec: ReportSpec =
        serde_json::from_value(pg_report_engine::normalize_spec(row.spec_json.clone()))
            .map_err(|_| compatibility_api_error("REPORT", &row.id.to_string(), &compatibility))?;
    if !policy.assets_enabled && !spec.required_assets().is_empty() {
        return Err(ApiError::new(
            409,
            "MERCHANT_REPORT_ASSETS_DISABLED",
            "Merchant report asset bundles are disabled by platform policy",
        ));
    }
    let spec_bytes = serde_json::to_string(&row.spec_json)
        .map(|text| text.len())
        .unwrap_or(0);
    let tier = merchant_tier_diagnostics(&spec, Some(spec_bytes), None);
    if tier
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return Err(ApiError::new(
            409,
            "MERCHANT_REPORT_LIMIT_EXCEEDED",
            "This report exceeds the merchant reporting limits",
        )
        .with_details(json!({ "diagnostics": diagnostics_json(&tier) })));
    }
    let scope = validate_merchant_scope(&spec, merchant_catalog());
    if scope
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return Err(ApiError::new(
            409,
            "MERCHANT_REPORT_SCOPE_INVALID",
            "This report is not safely scoped for a merchant",
        )
        .with_details(json!({ "diagnostics": diagnostics_json(&scope) })));
    }
    if row.own && !spec.required_assets().is_empty() && row.asset_bundle_id.is_none() {
        return Err(ApiError::new(
            409,
            "MERCHANT_REPORT_ASSETS_MISSING",
            "The report assets are missing",
        ));
    }
    if !row.own && !spec.required_assets().is_empty() {
        return Err(ApiError::new(
            409,
            "MERCHANT_TEMPLATE_ASSETS_NOT_SUPPORTED",
            "This template uses assets; clone it into your Studio and attach your own bundle",
        ));
    }
    let Some(scope_key) = spec.merchant_scope_input_key() else {
        return Err(ApiError::new(
            409,
            "MERCHANT_SCOPE_INPUT_MISSING",
            "The report has no merchant scope input",
        ));
    };
    let _ = scope_key;
    if let Some(locale) = locale.as_deref() {
        let supported = locale_keys(&row.spec_json);
        if !supported.iter().any(|entry| entry == locale) {
            return Err(ApiError::new(
                400,
                "REPORT_LOCALE_NOT_SUPPORTED",
                format!("The report does not provide locale \"{locale}\""),
            ));
        }
    }
    if render_mode.as_deref() == Some("SERVER_PDF") {
        return Err(ApiError::new(
            501,
            "SERVER_PDF_NOT_CONFIGURED",
            "The optional server-side PDF renderer is not configured",
        ));
    }
    let application_ids = application_scope(principal);
    assert_spec_fits_application_scope(&spec, application_ids.as_deref())?;
    let chrome = report_host::load_merchant_chrome_state(state, merchant_id).await?;
    let scope = if row.own {
        ChromeScope::Merchant
    } else {
        ChromeScope::Platform
    };
    let dependency =
        pg_report_engine::report_chrome_dependency(&spec, &chrome.combined, scope, None);
    if !dependency.ready {
        return Err(ApiError::new(
            409,
            dependency
                .reason_code
                .as_deref()
                .unwrap_or("REPORT_CHROME_UNAVAILABLE"),
            dependency
                .message
                .clone()
                .unwrap_or_else(|| "The selected header/footer is not available".to_owned()),
        )
        .with_details(json!({
            "chromeCode": dependency.broken_chrome_code,
            "dependency": dependency.to_json(),
        })));
    }
    let chrome_variables = report_host::merchant_identity_variables(state, merchant_id).await?;
    assert_merchant_budget(state, merchant_id).await?;
    assert_rate_limit(
        state,
        merchant_id,
        "execute",
        env_limit("MERCHANT_REPORT_EXECUTE_PER_HOUR", 60),
    )
    .await?;
    let _slot = report_host::acquire_merchant_slot(merchant_id)?;
    let mut forced_inputs = inputs.clone();
    forced_inputs.insert(scope_key.to_owned(), Value::String(merchant_id.to_string()));
    let forced_inputs_value = Value::Object(forced_inputs.clone());
    let fingerprint = report_host::chrome_fingerprint(&chrome.combined.entries);
    let cache_key = report_host::merchant_cache_key(
        merchant_id,
        &row.spec_json,
        &forced_inputs_value,
        application_ids.as_deref(),
        &fingerprint,
    );
    if let Some(cached) = report_host::merchant_cache_read(&cache_key) {
        return Ok(json_ok(&cached));
    }
    let fallback = report_host::merchant_fallback_used(&spec, &chrome.rows, &chrome.combined);
    let merchant_scope = pg_report_engine::spec::MerchantScope {
        merchant_id: merchant_id.to_string(),
        application_ids: application_ids
            .clone()
            .unwrap_or_default()
            .iter()
            .map(Uuid::to_string)
            .collect(),
    };
    let actor_report = report_host::report_actor(principal);
    let params = report_host::ExecuteParams {
        spec: &spec,
        inputs: &forced_inputs,
        actor: &actor_report,
        chrome: &chrome.combined,
        chrome_override: None,
        chrome_scope: scope,
        merchant_id: Some(merchant_id),
        merchant_scope: Some(merchant_scope),
        asset_bundle_id: row.asset_bundle_id,
        provided_files: BTreeMap::new(),
        allow_confidential_aml_bypass: false,
        chrome_variables,
        merchant_response: true,
        chrome_fallback_used: fallback,
    };
    let mut bundle = report_host::execute_report(state, &params).await?;
    // The execution bundle names the merchant asset bundle the result rendered from, so the portal
    // can sign an execution asset without re-reading the catalog row. Nullable: a report with no
    // assets has no bundle.
    if let Value::Object(map) = &mut bundle {
        map.insert(
            "assetBundleId".to_owned(),
            row.asset_bundle_id
                .map_or(Value::Null, |id| Value::String(id.to_string())),
        );
    }
    let selected_locale = locale
        .clone()
        .unwrap_or_else(|| default_locale_of(&row.spec_json));
    let actor = merchant_actor(principal, request);
    let mut tx = begin_merchant_tx(state, merchant_id)
        .await
        .map_err(database_error)?;
    sqlx::query(
        r#"INSERT INTO merchant_report_execution_audit (
               id, merchant_spec_id, merchant_id, report_code, report_version, engine_version,
               spec_schema_version, actor_user_id, actor_role, selected_locale,
               inputs_redacted_json, row_count_total, duration_ms, served_by_node,
               verification_sha256, render_target, created_at)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::jsonb, $12, $13, $14, $15,
                   'CLIENT_PAGED_VECTOR', now())"#,
    )
    .bind(pg_types::new_v7())
    .bind(if row.own { Some(row.id) } else { None })
    .bind(merchant_id)
    .bind(row.code.as_str())
    .bind(row.version)
    .bind(REPORT_ENGINE_VERSION)
    .bind(REPORT_SPEC_VERSION)
    .bind(
        principal
            .user_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok())
            .unwrap_or_else(Uuid::nil),
    )
    .bind(actor.role.as_str())
    .bind(selected_locale.as_str())
    .bind(crate::routes::admin_report_engine::writes::redact_inputs(
        bundle.get("inputsUsed").unwrap_or(&Value::Null),
    ))
    .bind(
        bundle
            .get("rowCountTotal")
            .and_then(Value::as_i64)
            .and_then(|value| i32::try_from(value).ok())
            .unwrap_or(0),
    )
    .bind(
        bundle
            .get("durationMs")
            .and_then(Value::as_i64)
            .and_then(|value| i32::try_from(value).ok())
            .unwrap_or(0),
    )
    .bind(
        bundle
            .get("servedByNode")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    )
    .bind(
        bundle
            .get("verificationSha256")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    )
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "MERCHANT_REPORT_EXECUTED",
        if row.own {
            "MERCHANT_REPORT_SPEC"
        } else {
            "REPORT_SPEC"
        },
        &row.id.to_string(),
        Value::Null,
        json!({
            "code": row.code,
            "version": row.version,
            "merchantId": merchant_id,
            "locale": selected_locale,
            "verificationSha256": bundle.get("verificationSha256").cloned().unwrap_or(Value::Null),
        }),
    )
    .await?;
    tx.commit().await.map_err(database_error)?;
    report_host::merchant_cache_write(cache_key, bundle.clone());
    Ok(json_ok(&bundle))
}

/// `assertMerchantBudget`: the daily read-only database-time budget for one merchant.
async fn assert_merchant_budget(state: &AppState, merchant_id: Uuid) -> Result<(), ApiError> {
    let mut start_of_day = Utc::now();
    start_of_day = start_of_day
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|value| value.and_utc())
        .unwrap_or(start_of_day);
    let used: Option<i64> = sqlx::query_scalar(
        "SELECT SUM(duration_ms)::bigint FROM merchant_report_execution_audit
          WHERE merchant_id = $1 AND created_at >= $2",
    )
    .bind(merchant_id)
    .bind(start_of_day)
    .fetch_one(&state.pools.main)
    .await
    .map_err(database_error)?;
    if used.unwrap_or(0) >= env_limit("MERCHANT_REPORT_DAILY_DB_TIME_MS", 600_000) {
        return Err(ApiError::new(
            429,
            "MERCHANT_REPORT_BUDGET_EXHAUSTED",
            "The daily merchant reporting database-time budget is exhausted",
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Tests: pure helpers only (tier limits, ownership/role guards, clone ids, normalization).
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse_spec(value: Value) -> ReportSpec {
        serde_json::from_value(value).expect("spec deserialises")
    }

    fn base_spec(dataset_count: usize) -> Value {
        let datasets: Vec<Value> = (0..dataset_count)
            .map(|index| {
                json!({
                    "dataset_id": format!("dataset{index}"),
                    "description": "rows",
                    "from_model": "payment_attempts",
                    "select": [{ "alias": "id", "column": "id" }],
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
                                "binding": {
                                    "source": "LITERAL",
                                    "value": ["2026-01-01", "2026-01-10"]
                                }
                            }
                        ]
                    }
                })
            })
            .collect();
        json!({
            "spec_kind": "REPORT_DESCRIPTOR",
            "spec_version": REPORT_SPEC_VERSION,
            "report": {
                "code": "merchant-test-report",
                "category": "MERCHANT_SETTLEMENT",
                "audience_scope": "MERCHANT_FACING",
                "merchant_scope_input_key": "merchantId"
            },
            "i18n": {
                "default_locale": "en",
                "locales": {
                    "en": { "title": "Title" },
                    "ar": { "title": "عنوان" }
                }
            },
            "inputs": [{
                "key": "merchantId",
                "label_i18n_key": "title",
                "type": "entity_autocomplete",
                "autocomplete": { "source": "merchants" }
            }],
            "datasets": datasets,
            "sections": [{
                "section_type": "DATA_TABLE",
                "section_id": "table",
                "title_i18n_key": "title",
                "dataset_id": "dataset0",
                "columns": [{ "field": "id", "header_i18n_key": "title" }]
            }]
        })
    }

    #[test]
    fn tier_limits_flag_counts_row_caps_and_unbounded_ranges() {
        let mut value = base_spec(7);
        for dataset in value["datasets"].as_array_mut().expect("datasets") {
            dataset["limit"] = json!(10_001);
            dataset["where"] = json!({
                "kind": "PREDICATE",
                "column": "created_at",
                "op": "gte",
                "binding": { "source": "LITERAL", "value": "2026-01-01" }
            });
        }
        let diagnostics = merchant_tier_diagnostics(&parse_spec(value), Some(10), None);
        let codes: Vec<&str> = diagnostics
            .iter()
            .map(|entry| entry.code.as_str())
            .collect();
        assert!(codes.contains(&"MERCHANT_TOO_MANY_DATASETS"));
        assert!(codes.contains(&"MERCHANT_ROW_LIMIT_EXCEEDED"));
        assert!(codes.contains(&"MERCHANT_DATE_RANGE_UNBOUNDED"));
    }

    #[test]
    fn tier_limits_accept_an_input_bound_range_within_92_days() {
        let mut value = base_spec(1);
        value["inputs"] = json!([{
            "key": "period",
            "label_i18n_key": "title",
            "type": "daterange",
            "validation": { "max_range_days": 92 }
        }]);
        value["datasets"][0]["where"] = json!({
            "kind": "PREDICATE",
            "column": "created_at",
            "op": "between",
            "binding": { "source": "INPUT", "input_key": "period", "range_bound": "BOTH" }
        });
        let diagnostics = merchant_tier_diagnostics(&parse_spec(value.clone()), Some(10), None);
        assert!(diagnostics
            .iter()
            .all(|entry| entry.code != "MERCHANT_DATE_RANGE_UNBOUNDED"));

        value["inputs"][0]["validation"]["max_range_days"] = json!(93);
        let diagnostics = merchant_tier_diagnostics(&parse_spec(value), Some(10), None);
        assert!(diagnostics
            .iter()
            .any(|entry| entry.code == "MERCHANT_DATE_RANGE_UNBOUNDED"));
    }

    #[test]
    fn tier_limits_accept_gte_lte_pair_on_the_same_input() {
        let mut value = base_spec(1);
        value["inputs"] = json!([{
            "key": "period",
            "label_i18n_key": "title",
            "type": "daterange",
            "validation": { "max_range_days": 30 }
        }]);
        value["datasets"][0]["where"] = json!({
            "kind": "GROUP",
            "logic": "AND",
            "conditions": [
                {
                    "kind": "PREDICATE",
                    "column": "created_at",
                    "op": "gte",
                    "binding": { "source": "INPUT", "input_key": "period", "range_bound": "START" }
                },
                {
                    "kind": "PREDICATE",
                    "column": "created_at",
                    "op": "lte",
                    "binding": { "source": "INPUT", "input_key": "period", "range_bound": "END" }
                }
            ]
        });
        let diagnostics = merchant_tier_diagnostics(&parse_spec(value), Some(10), None);
        assert!(diagnostics
            .iter()
            .all(|entry| entry.code != "MERCHANT_DATE_RANGE_UNBOUNDED"));
    }

    #[test]
    fn tier_limits_reject_a_literal_range_over_92_days() {
        let mut value = base_spec(1);
        value["datasets"][0]["where"] = json!({
            "kind": "PREDICATE",
            "column": "created_at",
            "op": "between",
            "binding": { "source": "LITERAL", "value": ["2026-01-01", "2026-06-01"] }
        });
        let diagnostics = merchant_tier_diagnostics(&parse_spec(value), Some(10), None);
        assert!(diagnostics
            .iter()
            .any(|entry| entry.code == "MERCHANT_DATE_RANGE_UNBOUNDED"));
    }

    #[test]
    fn date_range_compares_the_fractional_delta_like_javascript() {
        assert!(range_within_days(
            &json!("2026-01-01"),
            &json!("2026-04-03"),
            92
        ));
        assert!(!range_within_days(
            &json!("2026-01-01T00:00:00Z"),
            &json!("2026-04-03T12:00:00Z"),
            92
        ));
        assert!(!range_within_days(
            &json!("not a date"),
            &json!("2026-04-03"),
            92
        ));
    }

    #[test]
    fn clone_code_defaults_and_truncates_like_js_slice() {
        assert_eq!(clone_code(None, "merchant-daily"), "merchant-daily-mine");
        assert_eq!(clone_code(Some("my-report"), "x"), "my-report");
        let long = "a".repeat(80);
        assert_eq!(clone_code(Some(&long), "x").len(), 64);
    }

    #[test]
    fn base64_length_matches_node_buffer_semantics() {
        assert_eq!(base64_decoded_len(""), 0);
        assert_eq!(base64_decoded_len("QQ=="), 1);
        assert_eq!(base64_decoded_len("QUI="), 2);
        assert_eq!(base64_decoded_len("QUJD"), 3);
        assert_eq!(base64_decoded_len("QUJD\nRA=="), 4);
    }

    #[test]
    fn merchant_admin_role_is_exact() {
        assert!(is_merchant_admin(Some("MERCHANT_ADMIN")));
        assert!(!is_merchant_admin(Some("MERCHANT_STAFF")));
        assert!(!is_merchant_admin(Some("merchant_admin")));
        assert!(!is_merchant_admin(None));
    }

    #[test]
    fn strict_body_rejects_unknown_keys() {
        let mut object = Map::new();
        object.insert("specJson".to_owned(), json!("{}"));
        object.insert("extra".to_owned(), json!(true));
        let error = reject_unknown_keys(&object, &["specJson", "assetsZipBase64"])
            .expect_err("unknown key");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_BODY");
    }

    #[test]
    fn spec_hash_is_canonical_across_key_order() {
        let left: Value = serde_json::from_str(r#"{"b":1,"a":{"d":2,"c":3}}"#).expect("left");
        let right: Value = serde_json::from_str(r#"{"a":{"c":3,"d":2},"b":1}"#).expect("right");
        assert_eq!(
            pg_report_engine::spec_hash(&left),
            pg_report_engine::spec_hash(&right)
        );
    }

    #[test]
    fn normalization_applies_zod_defaults() {
        let value = normalize_report_spec_for_storage(base_spec(1));
        assert_eq!(value["report"]["version"], 1);
        assert_eq!(value["report"]["classification"], "INTERNAL");
        assert_eq!(value["page_layout"]["paper_size"], "A4");
        assert_eq!(value["page_layout"]["margins_mm"]["top"], 26);
        assert_eq!(value["datasets"][0]["from_alias"], "t0");
        assert_eq!(value["datasets"][0]["limit"], 1_000);
        assert_eq!(value["sections"][0]["zebra_striping"], Value::Bool(true));
        assert_eq!(value["sections"][0]["columns"][0]["align"], "START");
    }

    #[test]
    fn chrome_schema_applies_defaults_and_rejects_bad_codes() {
        let mut spec = json!({
            "spec_kind": "REPORT_CHROME",
            "spec_version": REPORT_CHROME_SPEC_VERSION,
            "chrome": {
                "code": "merchant-header",
                "name": "Merchant header",
                "chrome_type": "HEADER"
            },
            "i18n": { "locales": { "en": {}, "ar": {} } },
            "template": { "html": "<div>hi</div>" }
        });
        let issues = normalize_and_check_chrome_spec(&mut spec);
        assert!(issues.is_empty(), "unexpected issues: {issues:?}");
        assert_eq!(spec["chrome"]["height_mm"], 22.0);
        assert_eq!(spec["chrome"]["border_style"], "THIN_RULE");
        assert_eq!(spec["template"]["scoped_css"], "");

        let mut bad = json!({
            "spec_kind": "REPORT_CHROME",
            "spec_version": REPORT_CHROME_SPEC_VERSION,
            "chrome": { "code": "Bad Code", "name": "x", "chrome_type": "SIDE" },
            "i18n": { "locales": { "en": {} } },
            "template": { "html": "" }
        });
        let issues = normalize_and_check_chrome_spec(&mut bad);
        assert!(issues
            .iter()
            .any(|issue| issue["path"] == json!(["chrome", "code"])));
        assert!(issues
            .iter()
            .any(|issue| issue["path"] == json!(["i18n", "locales"])));
    }

    #[test]
    fn sanitizer_rejects_scripts_event_handlers_and_external_urls() {
        let diagnostics = validate_safe_html_and_css(
            r#"<div onclick="steal()"><script>alert(1)</script><img src="https://evil.example/x.png"></div>"#,
            "@import url(https://evil.example/a.css);",
            "template",
        );
        let codes: Vec<&str> = diagnostics
            .iter()
            .map(|entry| entry.code.as_str())
            .collect();
        assert!(codes.contains(&"UNSAFE_HTML_TAG_FORBIDDEN"));
        assert!(codes.contains(&"UNSAFE_HTML_ATTRIBUTE_FORBIDDEN"));
        assert!(codes.contains(&"UNSAFE_EXTERNAL_URL_FORBIDDEN"));
        assert!(codes.contains(&"UNSAFE_CSS_CONSTRUCT_FORBIDDEN"));
    }

    #[test]
    fn sanitizer_accepts_asset_urls_and_fragments() {
        let diagnostics = validate_safe_html_and_css(
            r##"<div class="h"><img src="asset://logo" alt="logo"><svg><use href="#mark"/></svg></div>"##,
            ".h { color: #123456; } .x { fill: url(asset://logo); }",
            "template",
        );
        assert!(
            diagnostics.is_empty(),
            "unexpected diagnostics: {diagnostics:?}"
        );
    }

    #[test]
    fn verification_reports_invalid_json_and_skips_layers() {
        let report = verify_merchant_spec("{not json", 9, false, true, &BTreeMap::new());
        assert_eq!(report["valid"], false);
        assert_eq!(report["diagnostics"][0]["code"], "INVALID_JSON_SYNTAX");
        assert_eq!(report["layers"][1]["status"], "SKIPPED");
        assert_eq!(report["layers"][4]["status"], "SKIPPED");
        assert!(report["aiRepairPrompt"]
            .as_str()
            .is_some_and(|prompt| prompt.contains("INVALID_JSON_SYNTAX")));
    }

    #[test]
    fn verification_accepts_a_merchant_scoped_spec() {
        let raw = serde_json::to_string(&base_spec(1)).expect("json");
        let report = verify_merchant_spec(&raw, raw.len(), false, true, &BTreeMap::new());
        assert_eq!(
            report["valid"],
            Value::Bool(true),
            "diagnostics: {}",
            report["diagnostics"]
        );
        assert_eq!(
            report["authorityInference"]["queriedModels"][0],
            "payment_attempts"
        );
    }

    #[test]
    fn verification_rejects_a_non_merchant_audience() {
        let mut value = base_spec(1);
        value["report"]["audience_scope"] = json!("BACKOFFICE_INTERNAL");
        let raw = serde_json::to_string(&value).expect("json");
        let report = verify_merchant_spec(&raw, raw.len(), false, true, &BTreeMap::new());
        assert_eq!(report["valid"], false);
        let codes: Vec<&str> = report["diagnostics"]
            .as_array()
            .expect("diagnostics")
            .iter()
            .filter_map(|entry| entry["code"].as_str())
            .collect();
        assert!(codes.contains(&"MERCHANT_REPORT_AUDIENCE_INVALID"));
    }

    #[test]
    fn verification_runs_the_layer_four_section_sanitizer() {
        let mut value = base_spec(1);
        value["sections"] = json!([{
            "section_id": "note",
            "section_type": "HTML_TEMPLATE",
            "html_template": "<script>alert(1)</script>"
        }]);
        let raw = serde_json::to_string(&value).expect("json");
        let report = verify_merchant_spec(&raw, raw.len(), false, true, &BTreeMap::new());
        let codes: Vec<&str> = report["diagnostics"]
            .as_array()
            .expect("diagnostics")
            .iter()
            .filter_map(|entry| entry["code"].as_str())
            .collect();
        assert!(codes.contains(&"UNSAFE_HTML_TAG_FORBIDDEN"), "{codes:?}");
    }

    #[test]
    fn verification_honours_the_assets_policy() {
        let mut value = base_spec(1);
        value["required_assets"] = json!([{
            "asset_key": "logo",
            "file_name": "logo.png",
            "mime_type": "image/png",
            "purpose": "VISUAL_IMAGE"
        }]);
        let raw = serde_json::to_string(&value).expect("json");
        let report = verify_merchant_spec(&raw, raw.len(), false, false, &BTreeMap::new());
        let codes: Vec<&str> = report["diagnostics"]
            .as_array()
            .expect("diagnostics")
            .iter()
            .filter_map(|entry| entry["code"].as_str())
            .collect();
        assert!(codes.contains(&"MERCHANT_REPORT_ASSETS_DISABLED"));
    }

    #[test]
    fn verification_accepts_a_spec_with_a_supplied_png_bundle() {
        let mut value = base_spec(1);
        value["required_assets"] = json!([{
            "asset_key": "brand",
            "file_name": "logo.png",
            "mime_type": "image/png",
            "purpose": "VISUAL_IMAGE"
        }]);
        value["chrome"] = json!({ "header_mode": "NONE", "footer_mode": "NONE" });
        value["inputs"] = json!([{
            "key": "merchantId",
            "label_i18n_key": "title",
            "type": "entity_autocomplete",
            "autocomplete": { "source": "merchants" }
        }]);
        let mut files = BTreeMap::new();
        files.insert(
            "logo.png".to_owned(),
            vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4],
        );
        let raw = serde_json::to_string(&value).expect("json");
        let report = verify_merchant_spec(&raw, raw.len(), true, true, &files);
        assert_eq!(
            report["valid"],
            Value::Bool(true),
            "diagnostics: {}",
            report["diagnostics"]
        );
        assert_eq!(report["verifiedAssets"][0]["assetKey"], "brand");
        assert_eq!(report["verifiedAssets"][0]["mimeType"], "image/png");
    }

    #[test]
    fn routes_are_merchant_session_posts_with_the_report_limits() {
        let routes = routes();
        assert_eq!(routes.len(), 10);
        for route in &routes {
            assert_eq!(route.policy.method, "POST");
            assert_eq!(route.policy.channel, Channel::Merchant);
            assert_eq!(route.policy.authn, Authn::Session);
            assert_eq!(route.policy.merchant_scope, ScopeRule::Required);
            assert_eq!(
                route.policy.body,
                BodyRule::Json {
                    limit: REPORT_JSON_LIMIT
                }
            );
            assert!(route
                .policy
                .authorities
                .iter()
                .any(|authority| authority == "report_engine:author"
                    || authority == "report_engine:run"));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// DB-gated tests: merchant/staff asset bundles, reuse, binding and execution resolution.
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod db_tests {
    //! Real PostgreSQL + `FsBlobStore` + pgos1 keyring. Every test skips (`SKIP:` line) when
    //! `postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test` is unreachable or is
    //! not at schema 46. Fixtures use random ids and remove every row they create, including the
    //! storage objects, locks, access logs, audit rows and rate events.

    use std::sync::Arc;
    use std::time::Duration as StdDuration;

    use ntex::http::Method;
    use ntex::web::test;
    use ntex::web::types::Payload;
    use pg_domain_auth::{Channel, Principal, PrincipalKind};
    use pg_objstore::blob_store::FsBlobStore;
    use pg_objstore::pgos1::KekKeyring;
    use serde_json::{json, Value};
    use sqlx::postgres::PgPoolOptions;
    use uuid::Uuid;

    use super::*;
    use crate::config::CoreConfig;

    const TEST_DB: &str = "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";
    const MASTER: &str = "report-assets-db-test-master-key-0123456789";
    const KEK: &str = "v1:2222222222222222222222222222222222222222222222222222222222222222";
    // The schema the code requires (generated); a stale literal made these DB tests skip.
    const SCHEMA_VERSION: i32 = pg_types::generated::meta::REQUIRED_SCHEMA_VERSION as i32;

    fn database_url() -> String {
        std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| TEST_DB.to_owned())
    }

    async fn state_or_skip() -> Option<Arc<AppState>> {
        let strict = std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1");
        let url = database_url();
        let pool = match PgPoolOptions::new()
            .max_connections(2)
            .acquire_timeout(StdDuration::from_secs(2))
            .connect(&url)
            .await
        {
            Ok(pool) => pool,
            Err(error) => {
                if strict {
                    panic!("REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {url}: {error}");
                }
                eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
                return None;
            }
        };
        let version_result: Result<Option<i32>, sqlx::Error> =
            sqlx::query_scalar("SELECT version FROM schema_versions ORDER BY version DESC LIMIT 1")
                .fetch_optional(&pool)
                .await;
        let version = match version_result {
            Ok(version) => version,
            Err(error) => {
                pool.close().await;
                if strict {
                    panic!(
                        "REQUIRE_DB_TESTS=1 but the schema version query failed at {url}: {error}"
                    );
                }
                eprintln!("SKIP: schema version query failed at {url}: {error}");
                return None;
            }
        };
        pool.close().await;
        if version != Some(SCHEMA_VERSION) {
            if strict {
                panic!(
                    "REQUIRE_DB_TESTS=1 but test database schema version is {version:?}, expected {SCHEMA_VERSION}"
                );
            }
            eprintln!(
                "SKIP: test database schema version is {version:?}, expected {SCHEMA_VERSION}"
            );
            return None;
        }
        // The bundle dry run reads through the report read-only line, which falls back to the
        // process `DATABASE_URL`; give it the test database when the runner did not export one.
        if std::env::var("REPORT_READONLY_DATABASE_URL").is_err()
            && std::env::var("DATABASE_URL").is_err()
        {
            std::env::set_var("REPORT_READONLY_DATABASE_URL", &url);
        }
        match AppState::connect(CoreConfig::for_tests(&url, MASTER)).await {
            Ok(state) => Some(state),
            Err(error) => {
                if strict {
                    panic!("REQUIRE_DB_TESTS=1 but AppState::connect failed at {url}: {error}");
                }
                eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
                None
            }
        }
    }

    fn principal(user_id: Uuid, merchant_id: Uuid, role: &str, authorities: &[&str]) -> Principal {
        Principal {
            kind: PrincipalKind::Session,
            user_id: Some(user_id.to_string()),
            role: Some(role.to_owned()),
            merchant_id: Some(merchant_id.to_string()),
            application_id: None,
            authorities: authorities
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            scopes: Vec::new(),
            token_id: None,
            token_plane: None,
            session_jti: None,
            session_exp: None,
            session_channel: Some(Channel::Merchant),
            app_scope_ids: Vec::new(),
        }
    }

    async fn insert_user(state: &AppState) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (id, updated_at, email, role, authorities_map, is_maker, is_checker,
                                mfa_required, status)
             VALUES ($1, now(), $2, 'MERCHANT_ADMIN'::\"UserRole\", '[]'::jsonb, true, true, false,
                     'ACTIVE')",
        )
        .bind(id)
        .bind(format!("{id}@report-assets.local"))
        .execute(&state.pools.main)
        .await
        .expect("insert user");
        id
    }

    async fn insert_merchant(state: &AppState) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO merchants (id, updated_at, version, legal_name, trade_name, display_name,
                                    onboarding_channel, country, status, contact_email)
             VALUES ($1, now(), 1, 'Asset Test', 'Asset Test', 'Asset Test', 'SELF_SERVICE', 'LY',
                     'ACTIVE', $2)",
        )
        .bind(id)
        .bind(format!("{id}@report-assets.local"))
        .execute(&state.pools.main)
        .await
        .expect("insert merchant");
        id
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::{Cursor, Write};
        use zip::write::SimpleFileOptions;
        use zip::{CompressionMethod, ZipWriter};
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            writer
                .start_file(
                    *name,
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
                )
                .expect("start");
            writer.write_all(bytes).expect("write");
        }
        writer.finish().expect("finish").into_inner()
    }

    fn base64(bytes: &[u8]) -> String {
        pg_crypto::encode_output(bytes, pg_crypto::OutputEncoding::Base64)
    }

    fn asset_spec(code: &str) -> Value {
        json!({
            "spec_kind": "REPORT_DESCRIPTOR",
            "spec_version": REPORT_SPEC_VERSION,
            "report": {
                "code": code,
                "category": "MERCHANT_SETTLEMENT",
                "audience_scope": "MERCHANT_FACING",
                "merchant_scope_input_key": "merchantId"
            },
            "i18n": {
                "default_locale": "en",
                "locales": {
                    "en": { "title": "Asset report" },
                    "ar": { "title": "تقرير الأصول" }
                }
            },
            "chrome": { "header_mode": "NONE", "footer_mode": "NONE" },
            "inputs": [{
                "key": "merchantId",
                "label_i18n_key": "title",
                "type": "entity_autocomplete",
                "autocomplete": { "source": "merchants" }
            }],
            "required_assets": [{
                "asset_key": "brand",
                "file_name": "logo.png",
                "mime_type": "image/png",
                "purpose": "VISUAL_IMAGE"
            }],
            "datasets": [{
                "dataset_id": "dataset0",
                "description": "rows",
                // Not a large table: merchant reports refuse any sequential scan on
                // `payment_attempts`, which the planner always picks on the empty test table.
                "from_model": "wallets",
                "select": [{ "alias": "id", "column": "id" }],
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
                            "binding": {
                                "source": "LITERAL",
                                "value": ["2026-01-01", "2026-01-10"]
                            }
                        }
                    ]
                }
            }],
            "sections": [{
                "section_type": "DATA_TABLE",
                "section_id": "table",
                "title_i18n_key": "title",
                "dataset_id": "dataset0",
                "columns": [{ "field": "id", "header_i18n_key": "title" }]
            }]
        })
    }

    fn post_request(path: &str, body: &Value) -> (ntex::web::HttpRequest, Payload) {
        let (request, payload, ()) = test::TestRequest::default()
            .method(Method::POST)
            .uri(path)
            .header("content-type", "application/json")
            .payload(body.to_string())
            .to_http_parts();
        (request, Payload(payload))
    }

    async fn respond(response: Result<ntex::web::HttpResponse, ApiError>) -> (u16, Value) {
        match response {
            Ok(response) => {
                let status = response.status().as_u16();
                let bytes = test::read_body(response).await;
                (
                    status,
                    serde_json::from_slice(&bytes).unwrap_or(Value::Null),
                )
            }
            Err(error) => (
                error.status,
                json!({
                    "code": error.code,
                    "message": error.message,
                    "details": error.details,
                }),
            ),
        }
    }

    fn png() -> Vec<u8> {
        vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4]
    }

    async fn cleanup(
        state: &AppState,
        user: Uuid,
        merchant: Uuid,
        bundles: &[Uuid],
        staff_bundles: &[Uuid],
        objects: &[Uuid],
    ) {
        let _ = sqlx::query("DELETE FROM merchant_report_execution_audit WHERE merchant_id = $1")
            .bind(merchant)
            .execute(&state.pools.main)
            .await;
        let _ = sqlx::query("DELETE FROM merchant_report_rate_events WHERE merchant_id = $1")
            .bind(merchant)
            .execute(&state.pools.main)
            .await;
        let _ = sqlx::query("DELETE FROM merchant_report_specs WHERE merchant_id = $1")
            .bind(merchant)
            .execute(&state.pools.main)
            .await;
        for bundle in bundles {
            let _ = sqlx::query("DELETE FROM merchant_report_asset_bundles WHERE id = $1")
                .bind(bundle)
                .execute(&state.pools.main)
                .await;
        }
        for bundle in staff_bundles {
            let _ = sqlx::query("DELETE FROM report_asset_bundle_entries WHERE bundle_id = $1")
                .bind(bundle)
                .execute(&state.pools.main)
                .await;
            let _ = sqlx::query("DELETE FROM report_asset_bundles WHERE id = $1")
                .bind(bundle)
                .execute(&state.pools.main)
                .await;
        }
        for object in objects {
            let _ = sqlx::query("DELETE FROM storage_object_access_logs WHERE object_id = $1")
                .bind(object)
                .execute(&state.pools.main)
                .await;
            let _ = sqlx::query("DELETE FROM storage_object_locks WHERE object_id = $1")
                .bind(object)
                .execute(&state.pools.main)
                .await;
            let _ = sqlx::query("DELETE FROM storage_objects WHERE id = $1")
                .bind(object)
                .execute(&state.pools.main)
                .await;
        }
        if let Ok(mut connection) = state.pools.main.acquire().await {
            let _ = sqlx::query("SET pgw.audit_retention = 'on'")
                .execute(&mut *connection)
                .await;
            let _ = sqlx::query("DELETE FROM audit_log WHERE actor_id = $1")
                .bind(user)
                .execute(&mut *connection)
                .await;
        }
        let _ = sqlx::query("DELETE FROM merchants WHERE id = $1")
            .bind(merchant)
            .execute(&state.pools.main)
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user)
            .execute(&state.pools.main)
            .await;
    }

    #[tokio::test]
    async fn merchant_bundle_is_stored_reused_bound_and_available_to_execution() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let user = insert_user(&state).await;
        let merchant = insert_merchant(&state).await;
        let _storage_guard = crate::routes::admin_extras::tests::STORAGE_ENV_LOCK
            .lock()
            .await;
        let previous_root = std::env::var("OBJECT_STORAGE_ROOT_DIR").ok();
        let previous_keyring = std::env::var("OBJECT_STORAGE_KEK_KEYRING").ok();
        let previous_daemon = std::env::var("OBJECT_STORAGE_DAEMON_URL").ok();
        let root = std::env::temp_dir().join(format!("pg-report-assets-{}", Uuid::new_v4()));
        std::env::set_var("OBJECT_STORAGE_ROOT_DIR", &root);
        std::env::set_var("OBJECT_STORAGE_KEK_KEYRING", KEK);
        std::env::remove_var("OBJECT_STORAGE_DAEMON_URL");
        let code = format!("asset-report-{}", Uuid::new_v4().simple());
        let principal = principal(
            user,
            merchant,
            "MERCHANT_ADMIN",
            &["report_engine:author", "report_engine:run"],
        );
        let zip = zip_of(&[("logo.png", &png())]);
        let body = json!({
            "specJson": asset_spec(&code),
            "assetsZipBase64": base64(&zip),
        });
        let (request, payload) =
            post_request("/internal/merchant/report-engine/studio/specs", &body);
        let (status, response) =
            respond(studio_save_inner(&state, &request, Some(&principal), payload).await).await;
        assert_eq!(status, 201, "{response}");
        let spec_id: Uuid = response["id"]
            .as_str()
            .and_then(|v| Uuid::parse_str(v).ok())
            .expect("spec id");

        // Row shape: one merchant bundle, one encrypted object and one REPORT_ASSET_ENTRY lock.
        let bundle = sqlx::query(
            "SELECT b.id, b.storage_object_id, b.total_bytes, b.file_count, b.manifest_json, \
                    s.namespace::text AS namespace, s.status::text AS status, s.retain_until, \
                    s.staging_expires_at, s.uploaded_by_actor_type, s.owner_merchant_id \
               FROM merchant_report_asset_bundles b \
               JOIN storage_objects s ON s.id = b.storage_object_id \
              WHERE b.merchant_id = $1",
        )
        .bind(merchant)
        .fetch_all(&state.pools.main)
        .await
        .expect("bundle rows");
        assert_eq!(bundle.len(), 1);
        let bundle_row = &bundle[0];
        let bundle_id: Uuid = bundle_row.try_get("id").expect("bundle id");
        let object_id: Uuid = bundle_row.try_get("storage_object_id").expect("object id");
        assert_eq!(
            bundle_row.try_get::<String, _>("namespace").unwrap(),
            "REPORT_STUDIO_ASSETS"
        );
        assert_eq!(bundle_row.try_get::<String, _>("status").unwrap(), "ACTIVE");
        assert!(bundle_row
            .try_get::<Option<DateTime<Utc>>, _>("retain_until")
            .unwrap()
            .is_some());
        assert!(bundle_row
            .try_get::<Option<DateTime<Utc>>, _>("staging_expires_at")
            .unwrap()
            .is_some());
        assert_eq!(
            bundle_row
                .try_get::<String, _>("uploaded_by_actor_type")
                .unwrap(),
            "SYSTEM_WORKER"
        );
        assert_eq!(
            bundle_row
                .try_get::<Option<Uuid>, _>("owner_merchant_id")
                .unwrap(),
            Some(merchant)
        );
        assert_eq!(bundle_row.try_get::<i32, _>("file_count").unwrap(), 1);
        assert_eq!(
            bundle_row.try_get::<i32, _>("total_bytes").unwrap(),
            i32::try_from(png().len()).unwrap()
        );
        let manifest: Value = bundle_row.try_get("manifest_json").unwrap();
        assert_eq!(manifest[0]["fileName"], "logo.png");
        assert_eq!(manifest[0]["mimeType"], "image/png");
        assert!(manifest[0].get("assetKey").is_none());
        let lock: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM storage_object_locks \
              WHERE object_id = $1 AND holder_type = 'REPORT_ASSET_ENTRY' AND holder_id = $2 \
                AND released_at IS NULL",
        )
        .bind(object_id)
        .bind(bundle_id.to_string())
        .fetch_one(&state.pools.main)
        .await
        .expect("lock count");
        assert_eq!(lock, 1);
        let entries: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM report_asset_bundle_entries WHERE bundle_id = $1",
        )
        .bind(bundle_id)
        .fetch_one(&state.pools.main)
        .await
        .expect("entry count");
        assert_eq!(
            entries, 0,
            "merchant bundles keep the JSON manifest, not entry rows"
        );
        let spec_bundle: Option<Uuid> =
            sqlx::query_scalar("SELECT asset_bundle_id FROM merchant_report_specs WHERE id = $1")
                .bind(spec_id)
                .fetch_one(&state.pools.main)
                .await
                .expect("spec bundle");
        assert_eq!(spec_bundle, Some(bundle_id));

        // Reuse: the same content hashes to the same row, no second object.
        let (request, payload) =
            post_request("/internal/merchant/report-engine/studio/specs", &body);
        let (status, second) =
            respond(studio_save_inner(&state, &request, Some(&principal), payload).await).await;
        assert_eq!(status, 201, "{second}");
        let second_id: Uuid = second["id"]
            .as_str()
            .and_then(|v| Uuid::parse_str(v).ok())
            .expect("second id");
        let bundles: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM merchant_report_asset_bundles WHERE merchant_id = $1",
        )
        .bind(merchant)
        .fetch_one(&state.pools.main)
        .await
        .expect("bundle count");
        assert_eq!(bundles, 1);
        let objects: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM storage_objects WHERE owner_merchant_id = $1 \
              AND namespace = 'REPORT_STUDIO_ASSETS'",
        )
        .bind(merchant)
        .fetch_one(&state.pools.main)
        .await
        .expect("object count");
        assert_eq!(objects, 1);
        let second_bundle: Option<Uuid> =
            sqlx::query_scalar("SELECT asset_bundle_id FROM merchant_report_specs WHERE id = $1")
                .bind(second_id)
                .fetch_one(&state.pools.main)
                .await
                .expect("second spec bundle");
        assert_eq!(second_bundle, Some(bundle_id));

        // Publish re-verifies from the stored bundle and keeps the binding.
        let (request, payload) = post_request(
            &format!("/internal/merchant/report-engine/studio/specs/{second_id}/publish"),
            &json!({}),
        );
        let (status, published) =
            respond(studio_publish_inner(&state, &request, Some(&principal), payload).await).await;
        assert_eq!(status, 200, "{published}");
        assert_eq!(published["status"], "PUBLISHED");
        let published_bundle: Option<Uuid> =
            sqlx::query_scalar("SELECT asset_bundle_id FROM merchant_report_specs WHERE id = $1")
                .bind(second_id)
                .fetch_one(&state.pools.main)
                .await
                .expect("published bundle");
        assert_eq!(published_bundle, Some(bundle_id));

        // The stored archive decrypts and extracts (the publish/execute read path).
        let store = FsBlobStore::new(root.clone()).await.expect("fs store");
        store.ensure_layout().await.expect("layout");
        let access = host_assets::BlobAccess::Fs(Box::new(store));
        let keyring = KekKeyring::parse(KEK, Some(1)).expect("keyring");
        let files = host_assets::load_bundle_files_with(
            &state,
            bundle_id,
            Some(merchant),
            &access,
            &keyring,
        )
        .await
        .expect("stored files");
        assert_eq!(files.get("logo.png"), Some(&png()));

        // Execute resolves the bound bundle into `assetDataUrls`.
        let (request, payload) = post_request(
            &format!("/internal/merchant/report-engine/catalog/{code}/execute"),
            &json!({ "inputs": { "merchantId": merchant.to_string() } }),
        );
        let (status, executed) =
            respond(catalog_execute_inner(&state, &request, Some(&principal), payload).await).await;
        if status == 503 && executed["code"] == "REPORT_READONLY_UNAVAILABLE" {
            eprintln!("SKIP: the report read-only line is not configured for the execution leg");
        } else {
            assert_eq!(status, 200, "{executed}");
            let url = executed["assetDataUrls"]["brand"]
                .as_str()
                .unwrap_or_default();
            assert!(url.starts_with("data:image/png;base64,"), "{url}");
        }

        cleanup(&state, user, merchant, &[bundle_id], &[], &[object_id]).await;
        match previous_root {
            Some(value) => std::env::set_var("OBJECT_STORAGE_ROOT_DIR", value),
            None => std::env::remove_var("OBJECT_STORAGE_ROOT_DIR"),
        }
        match previous_keyring {
            Some(value) => std::env::set_var("OBJECT_STORAGE_KEK_KEYRING", value),
            None => std::env::remove_var("OBJECT_STORAGE_KEK_KEYRING"),
        }
        match previous_daemon {
            Some(value) => std::env::set_var("OBJECT_STORAGE_DAEMON_URL", value),
            None => std::env::remove_var("OBJECT_STORAGE_DAEMON_URL"),
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn staff_bundle_writes_entries_and_is_reused() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let user = insert_user(&state).await;
        let merchant = insert_merchant(&state).await;
        let root = std::env::temp_dir().join(format!("pg-report-staff-assets-{}", Uuid::new_v4()));
        let store = FsBlobStore::new(root).await.expect("fs store");
        store.ensure_layout().await.expect("layout");
        let access = host_assets::BlobAccess::Fs(Box::new(store));
        let keyring = KekKeyring::parse(KEK, Some(1)).expect("keyring");
        let required = vec![pg_report_engine::spec::RequiredAsset {
            asset_key: "brand".to_owned(),
            file_name: Some("logo.png".to_owned()),
            mime_type: Some("image/png".to_owned()),
            purpose: None,
        }];
        let zip = zip_of(&[
            ("logo.png", &png()),
            ("baseline.csv", b"code,value\nLYD,1\n"),
        ]);
        let staged = host_assets::stage_staff_assets_with(
            &state,
            user,
            Some(&zip),
            &required,
            &access,
            &keyring,
        )
        .await
        .expect("staff staging");
        let bundle_id = staged.asset_bundle_id.expect("bundle id");
        assert_eq!(staged.file_count, 2);
        assert_eq!(staged.manifest.len(), 2);
        let entries: Vec<(String, i32)> = sqlx::query_as(
            "SELECT relative_path, byte_size FROM report_asset_bundle_entries \
              WHERE bundle_id = $1 ORDER BY relative_path",
        )
        .bind(bundle_id)
        .fetch_all(&state.pools.main)
        .await
        .expect("entries");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "baseline.csv");
        let bundle_sha: String =
            sqlx::query_scalar("SELECT bundle_sha256 FROM report_asset_bundles WHERE id = $1")
                .bind(bundle_id)
                .fetch_one(&state.pools.main)
                .await
                .expect("bundle sha");
        assert_eq!(bundle_sha, pg_report_engine::sha256::digest_hex(&zip));

        let again = host_assets::stage_staff_assets_with(
            &state,
            user,
            Some(&zip),
            &required,
            &access,
            &keyring,
        )
        .await
        .expect("staff staging reuse");
        assert_eq!(again.asset_bundle_id, Some(bundle_id));
        let bundles: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM report_asset_bundles WHERE bundle_sha256 = $1",
        )
        .bind(bundle_sha.as_str())
        .fetch_one(&state.pools.main)
        .await
        .expect("bundle count");
        assert_eq!(bundles, 1);
        let files = host_assets::load_bundle_files_with(&state, bundle_id, None, &access, &keyring)
            .await
            .expect("staff files");
        assert_eq!(files.get("logo.png"), Some(&png()));
        let object_id: Uuid =
            sqlx::query_scalar("SELECT storage_object_id FROM report_asset_bundles WHERE id = $1")
                .bind(bundle_id)
                .fetch_one(&state.pools.main)
                .await
                .expect("staff object");

        cleanup(&state, user, merchant, &[], &[bundle_id], &[object_id]).await;
    }

    async fn merchant_execution_audit_count(
        state: &AppState,
        merchant_id: Uuid,
        code: &str,
    ) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM merchant_report_execution_audit \
              WHERE merchant_id = $1 AND report_code = $2",
        )
        .bind(merchant_id)
        .bind(code)
        .fetch_one(&state.pools.main)
        .await
        .expect("merchant report execution audit count")
    }

    #[tokio::test]
    async fn merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let user = insert_user(&state).await;
        let merchant = insert_merchant(&state).await;
        let code = format!("merchant-pdf-{}", Uuid::new_v4().simple());
        let mut spec = asset_spec(&code);
        spec.as_object_mut()
            .expect("asset_spec returns an object")
            .remove("required_assets");
        let spec_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO merchant_report_specs \
               (id, merchant_id, code, version, category, status, is_latest_published, \
                supported_locales, default_locale, spec_json, spec_sha256, \
                verification_report_json, created_by_user_id, published_by_user_id, \
                published_at, engine_version, spec_schema_version, \
                authoring_transcript_version, created_at, updated_at) \
             VALUES ($1, $2, $3, 1, 'MERCHANT_SETTLEMENT', \
                     'PUBLISHED'::\"ReportSpecStatus\", true, ARRAY['en'], 'en', $4, \
                     repeat('a', 64), '{\"valid\":true}'::jsonb, $5, $5, now(), \
                     '1.0.0', '1.0', '1.1', now(), now())",
        )
        .bind(spec_id)
        .bind(merchant)
        .bind(&code)
        .bind(&spec)
        .bind(user)
        .execute(&state.pools.main)
        .await
        .expect("insert merchant report spec");
        let before = merchant_execution_audit_count(&state, merchant, &code).await;
        let caller = principal(user, merchant, "MERCHANT_ADMIN", &["report_engine:run"]);
        let (request, payload) = post_request(
            &format!("/internal/merchant/report-engine/catalog/{code}/execute"),
            &json!({ "renderMode": "SERVER_PDF" }),
        );
        let (status, response) =
            respond(catalog_execute_inner(&state, &request, Some(&caller), payload).await).await;
        assert_eq!(status, 501, "{response}");
        assert_eq!(response["code"], "SERVER_PDF_NOT_CONFIGURED", "{response}");
        let after = merchant_execution_audit_count(&state, merchant, &code).await;
        assert_eq!(before, 0, "no prior execution audit row for the fixture");
        assert_eq!(
            after, before,
            "a rejected SERVER_PDF request must not insert a merchant report execution audit row"
        );
        sqlx::query("DELETE FROM merchant_report_specs WHERE id = $1")
            .bind(spec_id)
            .execute(&state.pools.main)
            .await
            .expect("delete merchant report spec");
        sqlx::query("DELETE FROM merchants WHERE id = $1")
            .bind(merchant)
            .execute(&state.pools.main)
            .await
            .expect("delete merchant");
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user)
            .execute(&state.pools.main)
            .await
            .expect("delete user");
    }
}

#[cfg(test)]
mod catalog_type_tests {
    //! The merchant catalog must carry each column's type, database name, enum and scale from
    //! `report_catalog.json`. Without them every bind was untyped text, so a merchant report that
    //! filtered a UUID or timestamp column failed verification with `uuid = text`.

    #[test]
    fn merchant_catalog_columns_are_typed_and_binds_are_cast() {
        let catalog = super::merchant_catalog();
        let attempts = catalog
            .models
            .get("payment_attempts")
            .expect("payment_attempts");
        let merchant = attempts.columns.get("merchant_id").expect("merchant_id");
        assert_eq!(merchant.column_type.as_deref(), Some("uuid"));
        assert!(catalog
            .models
            .values()
            .flat_map(|model| model.columns.values())
            .all(|column| column.column_type.is_some()));

        let dataset: pg_report_engine::DatasetSpec = serde_json::from_value(serde_json::json!({
            "dataset_id": "d", "from_model": "payment_attempts",
            "select": [{"alias": "id", "column": "id"}],
            "where": {"kind": "GROUP", "logic": "AND", "conditions": [
                {"kind": "PREDICATE", "column": "merchant_id", "op": "eq",
                 "binding": {"source": "INPUT", "input_key": "merchantId"}},
                {"kind": "PREDICATE", "column": "created_at", "op": "between",
                 "binding": {"source": "LITERAL", "value": ["2026-01-01", "2026-01-10"]}}
            ]}
        }))
        .expect("dataset");
        let inputs = serde_json::json!({"merchantId": "00000000-0000-4000-8000-000000000000"});
        let compiled = pg_report_engine::compile_dataset_query(
            &dataset,
            catalog,
            inputs.as_object().expect("object"),
            &pg_report_engine::CompilerOptions::new(),
        )
        .expect("compiles");
        assert!(
            compiled.sql.contains("\"merchant_id\" = $1::uuid"),
            "{}",
            compiled.sql
        );
        assert!(
            compiled
                .sql
                .contains("BETWEEN $2::timestamp AND $3::timestamp"),
            "{}",
            compiled.sql
        );
    }
}
