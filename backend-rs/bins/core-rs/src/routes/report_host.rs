//! Report Studio host: catalogue, chrome registry, merchant guards and bundle execution.
//!
//! This module is the shared host side of the admin and merchant report-engine routes. It owns:
//!
//! - the committed staff schema snapshot (`admin_report_catalog.json`, generated from
//!   `buildSchemaCatalog()`: 123 models / 131 enums) and the released admin authoring transcripts
//!   (`transcript_admin.md`, `transcript_chrome_admin.md`, generated with
//!   `generatedAt = 1970-01-01T00:00:00.000Z` and stamped per request exactly like the committed
//!   merchant artefacts);
//! - `loadChromeRegistryState` / `loadMerchantChromeState`: published chrome plus compatibility
//!   health, newest version per code, a broken code never falls back to an older version
//!   (`engine/reportStudio/payreportChrome*` and `api/internal/{admin,merchant}ReportEngine.ts`);
//! - the merchant policy guards (`acquireMerchantExecutionSlot`, `merchantCacheKey`,
//!   `merchantIdentityVariables`, `merchantFallbackUsed`) and their in-process state, like the TS
//!   runtime;
//! - execution through the dedicated read-only line (`PostgresPoolConnector` +
//!   `PostgresReadOnlyExecutor`), the chrome resolution, report/chrome assets and the exact wire
//!   `ReportExecutionBundle` field set;
//! - the zip/asset helpers in [`assets`].
//!
//! Failure mapping follows `toReportExecutionError`: an input error is 400, access denial 403,
//! `57014`/statement timeout 408 `REPORT_QUERY_TIMEOUT`, `55P03` lock timeout 408
//! `REPORT_LOCK_TIMEOUT`, a compile error or any `42xxx` SQLSTATE 422 `REPORT_COMPILE_ERROR` with a
//! `reason`, and a merchant-scope violation 403 `MERCHANT_SCOPE_VIOLATION`.

#![forbid(unsafe_code)]

pub mod assets;
pub mod startup;
pub mod verify;

pub use assets::{stage_merchant_assets, stage_staff_assets};
pub use startup::reconcile_report_chrome_defaults_best_effort;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use sqlx::Row;
use tokio::sync::OnceCell;
use uuid::Uuid;

use pg_domain_auth::Principal;
use pg_report_engine::assets::StoredAsset;
use pg_report_engine::chrome::{
    chrome_asset_key_collisions, normalize_chrome_spec, resolve_chrome, ChromeHealth,
    ChromeRegistryEntry, ChromeRegistryState, ChromeScope, ChromeSelectionOverride, ChromeType,
    ResolvedChrome,
};
use pg_report_engine::executor::{
    ExecuteRequest, ExecutionError, ExecutionHost, ExecutionMode, ExecutionOptions, ReportActor,
    ReportExecutor,
};
use pg_report_engine::pg_driver::{PostgresPoolConnector, PostgresReadOnlyExecutor};
use pg_report_engine::runtime::PostgresReadOnlyOptions;
use pg_report_engine::spec::{ChromeMode, MerchantScope, ReportSpec};
use pg_report_engine::transform::TextMap;
use pg_report_engine::{HostSnapshot, CHROME_IMAGE_MIME_TYPES};

use crate::routes::common::database_error;
use crate::state::AppState;
use pg_http::ApiError;

/// `TEMPLATE_GENERATED_AT` — the placeholder timestamp in the committed transcripts.
pub const TEMPLATE_GENERATED_AT: &str = "1970-01-01T00:00:00.000Z";
/// `REPORT_TRANSCRIPT_VERSION`.
pub const REPORT_TRANSCRIPT_VERSION: &str = "1.1";
/// `REPORT_CHROME_TRANSCRIPT_VERSION`.
pub const REPORT_CHROME_TRANSCRIPT_VERSION: &str = "1.1";

const STAFF_CATALOG: &str = include_str!("admin_report_engine/admin_report_catalog.json");
const TRANSCRIPT_ADMIN: &str = include_str!("admin_report_engine/transcript_admin.md");
const TRANSCRIPT_CHROME_ADMIN: &str =
    include_str!("admin_report_engine/transcript_chrome_admin.md");

/// The tam. `CatalogModelDef` column order is not relevant (maps).
#[must_use]
pub fn host_snapshot() -> &'static HostSnapshot {
    static SNAPSHOT: OnceLock<HostSnapshot> = OnceLock::new();
    SNAPSHOT.get_or_init(|| HostSnapshot::parse(STAFF_CATALOG))
}

/// The staff catalogue.
#[must_use]
pub fn staff_catalog() -> &'static pg_report_engine::Catalog {
    &host_snapshot().catalog
}

/// The staff execution host.
#[must_use]
pub fn execution_host() -> &'static ExecutionHost {
    static HOST: OnceLock<ExecutionHost> = OnceLock::new();
    HOST.get_or_init(|| host_snapshot().execution_host())
}

/// The released admin report transcript, with the request timestamp stamped in.
#[must_use]
pub fn transcript_markdown() -> String {
    TRANSCRIPT_ADMIN.replace(TEMPLATE_GENERATED_AT, &now_iso())
}

/// The released admin chrome transcript, with the request timestamp stamped in.
#[must_use]
pub fn chrome_transcript_markdown() -> String {
    TRANSCRIPT_CHROME_ADMIN.replace(TEMPLATE_GENERATED_AT, &now_iso())
}

fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// `Buffer.from(value, "base64")`: ignores characters outside the alphabet and tolerates missing
/// padding, exactly like Node.
#[must_use]
pub fn decode_base64(value: &str) -> Vec<u8> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut lookup = [255u8; 256];
    for (index, byte) in ALPHABET.iter().enumerate() {
        lookup[usize::from(*byte)] = u8::try_from(index).unwrap_or(0);
    }
    let mut output = Vec::with_capacity(value.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0u32;
    for byte in value.bytes() {
        let value = lookup[usize::from(byte)];
        if value == 255 {
            continue;
        }
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            output.push(u8::try_from((buffer >> bits) & 0xff).unwrap_or(0));
        }
    }
    output
}

/// Decodes an `assetsZipBase64` body through the 15 MiB pre-check.
pub fn decode_asset_archive(value: Option<&str>) -> Result<Option<Vec<u8>>, ApiError> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_empty() {
        return Ok(None);
    }
    let decoded = decode_base64(value);
    let limit = host_snapshot().host.limits.max_asset_zip_bytes;
    if decoded.len() as u64 > limit {
        return Err(ApiError::new(
            413,
            "REPORT_ASSET_ZIP_TOO_LARGE",
            "The asset archive exceeds the maximum size",
        )
        .with_details(json!({
            "maxBytes": limit,
            "actualBytes": decoded.len(),
        })));
    }
    Ok(Some(decoded))
}

/// Extracts an archive with the staff limits (or the merchant tier when `merchant`).
#[must_use]
pub fn extract_archive(archive: Option<&[u8]>, merchant: bool) -> assets::Extraction {
    match archive {
        None => assets::Extraction::default(),
        Some(bytes) => assets::extract_zip_asset_files(
            bytes,
            if merchant {
                2 * 1024 * 1024
            } else {
                host_snapshot().host.limits.max_asset_zip_bytes
            },
            if merchant {
                1024 * 1024
            } else {
                host_snapshot().host.limits.max_single_asset_bytes
            },
        ),
    }
}

// ---------------------------------------------------------------------------------------------
// Chrome registry
// ---------------------------------------------------------------------------------------------

const STAFF_CHROME_COLUMNS: &str = "id, code, version, name, chrome_type::text AS chrome_type, \
     status::text AS status, is_default_global, default_revoked_at, supported_locales, spec_json, \
     asset_bundle_id, engine_version, spec_schema_version";

/// Validates a stored chrome document the way `safeParseStoredChromeSpec` does (schema plus
/// defaults). Returns the normalised document or `None` when it is not a runnable chrome spec.
#[must_use]
pub fn parse_stored_chrome(spec: &Value) -> Option<Value> {
    let mut document = spec.clone();
    if !document.is_object() {
        return None;
    }
    let issues = normalize_chrome_spec(&mut document);
    if issues.is_empty() {
        Some(document)
    } else {
        None
    }
}

/// One published chrome row as read by the registry loaders.
struct PublishedChromeRow {
    id: Uuid,
    code: String,
    version: i32,
    chrome_type: String,
    status: String,
    is_default_global: bool,
    is_default_for_merchant: bool,
    default_revoked_at: Option<DateTime<Utc>>,
    spec_json: Value,
    asset_bundle_id: Option<Uuid>,
    engine_version: Option<String>,
    spec_schema_version: Option<String>,
}

fn chrome_health(row: &PublishedChromeRow, reason_code: Option<String>) -> ChromeHealth {
    ChromeHealth {
        code: row.code.clone(),
        chrome_type: ChromeType::from_wire(&row.chrome_type),
        is_default_global: row.is_default_global,
        is_default_for_merchant: row.is_default_for_merchant,
        status: row.status.clone(),
        reason_code,
    }
}

fn registry_entry(
    row: &PublishedChromeRow,
    scope: ChromeScope,
    is_default_for_merchant: bool,
    merchant_id: Option<Uuid>,
    document: Value,
) -> ChromeRegistryEntry {
    ChromeRegistryEntry {
        spec: document,
        scope,
        is_default_global: row.is_default_global,
        is_default_for_merchant,
        merchant_id: merchant_id.map(|id| id.to_string()),
        status: row.status.clone(),
        version: Some(row.version),
        asset_bundle_id: row.asset_bundle_id.map(|id| id.to_string()),
    }
}

/// `loadChromeRegistryState`: published staff chrome plus the codes whose latest version is broken.
pub async fn load_staff_chrome_state(state: &AppState) -> Result<ChromeRegistryState, ApiError> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {STAFF_CHROME_COLUMNS} FROM report_chrome_specs \
          WHERE status::text = 'PUBLISHED' \
          ORDER BY chrome_type ASC, code ASC, version DESC"
    )))
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let parsed: Vec<PublishedChromeRow> = rows
        .iter()
        .map(|row| PublishedChromeRow {
            id: row.try_get("id").unwrap_or_else(|_| Uuid::nil()),
            code: row.try_get("code").unwrap_or_default(),
            version: row.try_get("version").unwrap_or(1),
            chrome_type: row.try_get("chrome_type").unwrap_or_default(),
            status: row.try_get("status").unwrap_or_default(),
            is_default_global: row.try_get("is_default_global").unwrap_or(false),
            is_default_for_merchant: false,
            default_revoked_at: row.try_get("default_revoked_at").unwrap_or(None),
            spec_json: row.try_get("spec_json").unwrap_or(Value::Null),
            asset_bundle_id: row.try_get("asset_bundle_id").unwrap_or(None),
            engine_version: row.try_get("engine_version").unwrap_or(None),
            spec_schema_version: row.try_get("spec_schema_version").unwrap_or(None),
        })
        .collect();
    let _ = parsed.first().map(|row| row.id);
    let default_codes: std::collections::BTreeSet<String> = parsed
        .iter()
        .filter(|row| row.is_default_global)
        .map(|row| row.code.clone())
        .collect();
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut entries = Vec::new();
    let mut broken_by_code = BTreeMap::new();
    for row in &parsed {
        if !seen.insert(row.code.clone()) {
            continue;
        }
        let compatibility = super::admin_report_engine::model::classify_chrome(
            &row.spec_json,
            row.engine_version.as_deref(),
            row.spec_schema_version.as_deref(),
        );
        if compatibility.status != "COMPATIBLE" {
            broken_by_code.insert(
                row.code.clone(),
                chrome_health(row, compatibility.reason_code.map(str::to_owned)),
            );
            continue;
        }
        let Some(document) = parse_stored_chrome(&row.spec_json) else {
            broken_by_code.insert(
                row.code.clone(),
                chrome_health(row, Some("INVALID".to_owned())),
            );
            continue;
        };
        entries.push(registry_entry(
            row,
            ChromeScope::Platform,
            false,
            None,
            document,
        ));
        let _ = default_codes.contains(&row.code);
    }
    Ok(ChromeRegistryState::new(entries, broken_by_code))
}

/// The merchant chrome state (`platform` + `combined`, plus the rows used by the fallback flag).
pub struct MerchantChromeState {
    /// Staff-only chrome.
    pub platform: ChromeRegistryState,
    /// Staff chrome plus this merchant's chrome.
    pub combined: ChromeRegistryState,
    /// The merchant's published rows (for `chromeFallbackUsed`).
    pub rows: Vec<MerchantChromeRow>,
}

/// The subset of a merchant chrome row the fallback rule reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MerchantChromeRow {
    /// `chromeType`.
    pub chrome_type: String,
    /// `isDefaultForMerchant`.
    pub is_default_for_merchant: bool,
    /// `defaultRevokedAt`.
    pub default_revoked_at: Option<DateTime<Utc>>,
}

/// `loadMerchantChromeState`.
pub async fn load_merchant_chrome_state(
    state: &AppState,
    merchant_id: Uuid,
) -> Result<MerchantChromeState, ApiError> {
    let platform = load_staff_chrome_state(state).await?;
    let rows = sqlx::query(
        "SELECT code, version, chrome_type::text AS chrome_type, status::text AS status, \
                is_default_for_merchant, default_revoked_at, spec_json, asset_bundle_id, \
                engine_version, spec_schema_version \
           FROM merchant_report_chrome_specs \
          WHERE merchant_id = $1 AND status::text = 'PUBLISHED' \
          ORDER BY chrome_type ASC, code ASC, version DESC",
    )
    .bind(merchant_id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(database_error)?;
    let parsed: Vec<PublishedChromeRow> = rows
        .iter()
        .map(|row| PublishedChromeRow {
            id: Uuid::nil(),
            code: row.try_get("code").unwrap_or_default(),
            version: row.try_get("version").unwrap_or(1),
            chrome_type: row.try_get("chrome_type").unwrap_or_default(),
            status: row.try_get("status").unwrap_or_default(),
            is_default_global: false,
            is_default_for_merchant: row.try_get("is_default_for_merchant").unwrap_or(false),
            default_revoked_at: row.try_get("default_revoked_at").unwrap_or(None),
            spec_json: row.try_get("spec_json").unwrap_or(Value::Null),
            asset_bundle_id: row.try_get("asset_bundle_id").unwrap_or(None),
            engine_version: row.try_get("engine_version").unwrap_or(None),
            spec_schema_version: row.try_get("spec_schema_version").unwrap_or(None),
        })
        .collect();
    let default_codes: std::collections::BTreeSet<String> = parsed
        .iter()
        .filter(|row| row.is_default_for_merchant)
        .map(|row| row.code.clone())
        .collect();
    let fallback_rows = parsed
        .iter()
        .map(|row| MerchantChromeRow {
            chrome_type: row.chrome_type.clone(),
            is_default_for_merchant: row.is_default_for_merchant,
            default_revoked_at: row.default_revoked_at,
        })
        .collect::<Vec<_>>();
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut entries = platform.entries.clone();
    let mut broken_by_code = platform.broken_by_code.clone();
    for row in &parsed {
        if !seen.insert(row.code.clone()) {
            continue;
        }
        let compatibility = super::admin_report_engine::model::classify_chrome(
            &row.spec_json,
            row.engine_version.as_deref(),
            row.spec_schema_version.as_deref(),
        );
        if compatibility.status != "COMPATIBLE" {
            broken_by_code.insert(
                row.code.clone(),
                chrome_health(row, compatibility.reason_code.map(str::to_owned)),
            );
            continue;
        }
        let Some(document) = parse_stored_chrome(&row.spec_json) else {
            broken_by_code.insert(
                row.code.clone(),
                chrome_health(row, Some("INVALID".to_owned())),
            );
            continue;
        };
        entries.push(registry_entry(
            row,
            ChromeScope::Merchant,
            default_codes.contains(&row.code),
            Some(merchant_id),
            document,
        ));
    }
    let combined = ChromeRegistryState::new(entries, broken_by_code);
    Ok(MerchantChromeState {
        platform,
        combined,
        rows: fallback_rows,
    })
}

/// `merchantFallbackUsed`: a revoked merchant default fell back to platform chrome.
#[must_use]
pub fn merchant_fallback_used(
    spec: &ReportSpec,
    rows: &[MerchantChromeRow],
    registry: &ChromeRegistryState,
) -> bool {
    let active_merchant_default = |chrome_type: ChromeType| {
        registry.entries.iter().any(|entry| {
            entry.scope == ChromeScope::Merchant
                && entry.chrome_type() == Some(chrome_type)
                && entry.is_default_for_merchant
        })
    };
    let platform_default = |chrome_type: ChromeType| {
        registry.entries.iter().any(|entry| {
            entry.scope == ChromeScope::Platform
                && entry.chrome_type() == Some(chrome_type)
                && entry.is_default_global
        })
    };
    let revoked_default = |chrome_type: ChromeType| {
        rows.iter().any(|row| {
            ChromeType::from_wire(&row.chrome_type) == Some(chrome_type)
                && ((row.default_revoked_at.is_some() && !row.is_default_for_merchant)
                    || (row.is_default_for_merchant && !active_merchant_default(chrome_type)))
        })
    };
    let needs_fallback = |chrome_type: ChromeType, mode: ChromeMode| {
        mode == ChromeMode::GlobalDefault
            && revoked_default(chrome_type)
            && !active_merchant_default(chrome_type)
            && platform_default(chrome_type)
    };
    let selection = spec.chrome_selection();
    needs_fallback(ChromeType::Header, selection.header_mode)
        || needs_fallback(ChromeType::Footer, selection.footer_mode)
}

/// `merchantIdentityVariables`.
pub async fn merchant_identity_variables(
    state: &AppState,
    merchant_id: Uuid,
) -> Result<TextMap, ApiError> {
    let row =
        sqlx::query("SELECT legal_name, trade_name, display_name FROM merchants WHERE id = $1")
            .bind(merchant_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(database_error)?;
    let mut variables = TextMap::new();
    if let Some(row) = row {
        let legal: String = row.try_get("legal_name").unwrap_or_default();
        let trade: String = row.try_get("trade_name").unwrap_or_default();
        let display: Option<String> = row.try_get("display_name").unwrap_or(None);
        let display = display
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| trade.clone());
        variables.insert("merchantTradeName".to_owned(), trade);
        variables.insert("merchantLegalName".to_owned(), legal);
        variables.insert("merchantDisplayName".to_owned(), display);
    }
    Ok(variables)
}

// ---------------------------------------------------------------------------------------------
// Read-only execution line
// ---------------------------------------------------------------------------------------------

type ReadOnlyLine = PostgresReadOnlyExecutor<PostgresPoolConnector>;

fn readonly_url() -> Result<String, ApiError> {
    if let Ok(url) = std::env::var("REPORT_READONLY_DATABASE_URL") {
        if !url.trim().is_empty() {
            return Ok(url);
        }
    }
    if let Ok(urls) = std::env::var("DATABASE_REPLICA_URLS") {
        if let Some(first) = urls
            .split(',')
            .map(str::trim)
            .find(|value| !value.is_empty())
        {
            return Ok(first.to_owned());
        }
    }
    std::env::var("DATABASE_URL").map_err(|_| {
        ApiError::new(
            503,
            "REPORT_READONLY_UNAVAILABLE",
            "The report read-only database line is not configured",
        )
    })
}

/// The TS deploy URLs use node-postgres' `sslmode=no-verify`; sqlx has no such spelling and rejects
/// the pool knobs, so they are normalised to `require` and dropped before the connector parses the
/// URL (chapter 2 §18).
#[must_use]
pub fn sqlx_safe_url(raw: &str) -> String {
    let Ok(mut url) = url::Url::parse(raw) else {
        return raw.to_owned();
    };
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| {
            !matches!(
                key.as_ref(),
                "connection_limit"
                    | "pool_max"
                    | "max_connections"
                    | "pool_connect_timeout_ms"
                    | "connect_timeout_ms"
                    | "statement_cache"
            )
        })
        .map(|(key, value)| {
            if key == "sslmode" && value == "no-verify" {
                ("sslmode".to_owned(), "require".to_owned())
            } else {
                (key.into_owned(), value.into_owned())
            }
        })
        .collect();
    url.query_pairs_mut().clear().extend_pairs(pairs);
    url.to_string()
}

/// The process-wide read-only line. Reusing one pool keeps the TS 8-connection contract.
pub async fn read_only_line() -> Result<&'static ReadOnlyLine, ApiError> {
    static LINE: OnceCell<Arc<ReadOnlyLine>> = OnceCell::const_new();
    let line = LINE
        .get_or_try_init(|| async {
            let url = readonly_url()?;
            let connector = PostgresPoolConnector::connect_with(
                &sqlx_safe_url(&url),
                8,
                pg_report_engine::REPORT_READONLY_APPLICATION_NAME,
            )
            .await
            .map_err(|error| {
                tracing::error!(error = %error, "report read-only pool could not be opened");
                ApiError::new(
                    503,
                    "REPORT_READONLY_UNAVAILABLE",
                    "The report read-only database line is unavailable",
                )
            })?;
            let served_by =
                if std::env::var("REPORT_READONLY_SERVED_BY").as_deref() == Ok("replica") {
                    "replica"
                } else {
                    "primary-readonly-tx"
                };
            Ok::<_, ApiError>(Arc::new(PostgresReadOnlyExecutor::with_options(
                connector,
                PostgresReadOnlyOptions::default().with_served_by(served_by),
            )))
        })
        .await?;
    Ok(line.as_ref())
}

/// `toReportExecutionError`.
#[must_use]
pub fn execution_api_error(error: &ExecutionError) -> ApiError {
    match error {
        ExecutionError::Input(input) => {
            ApiError::new(400, "REPORT_INPUT_VALIDATION_FAILED", input.message())
                .with_details(json!({ "issues": input.issues }))
        }
        ExecutionError::AccessDenied { code, message } => {
            ApiError::new(403, *code, message.clone())
        }
        ExecutionError::Database(database) => {
            if database.is_timeout() {
                ApiError::new(
                    408,
                    "REPORT_QUERY_TIMEOUT",
                    "The report query exceeded its time limit",
                )
            } else if database.is_lock_timeout() {
                ApiError::new(
                    408,
                    "REPORT_LOCK_TIMEOUT",
                    "The report query could not obtain a lock in time; retry shortly",
                )
            } else if database.is_read_only_violation() {
                ApiError::new(
                    422,
                    "REPORT_READONLY_VIOLATION",
                    "The report query attempted a write",
                )
            } else if database
                .sqlstate
                .as_deref()
                .is_some_and(|code| code.len() == 5 && code.starts_with("42"))
            {
                // TS `toReportExecutionError`: a `42xxx` SQLSTATE is a compile/undefined-object
                // failure, not a server fault.
                ApiError::new(
                    422,
                    "REPORT_COMPILE_ERROR",
                    "The report query could not be compiled for execution",
                )
                .with_details(json!({
                    "reason": format!("SQLSTATE_{}", database.sqlstate.as_deref().unwrap_or_default()),
                }))
            } else {
                ApiError::new(500, "REPORT_QUERY_FAILED", "The report query failed")
                    .with_details(json!({ "reason": database.to_string() }))
            }
        }
        ExecutionError::Compile(compile) => ApiError::new(
            422,
            "REPORT_COMPILE_ERROR",
            "The report query could not be compiled for execution",
        )
        .with_details(json!({ "reason": compile.to_string() })),
        ExecutionError::Transform(transform) => ApiError::new(
            422,
            "REPORT_TRANSFORM_FAILED",
            "The report transform pipeline failed",
        )
        .with_details(json!({ "reason": transform.to_string() })),
        ExecutionError::Asset(asset) => ApiError::new(
            500,
            "REPORT_ASSET_READ_FAILED",
            "A report asset could not be read",
        )
        .with_details(json!({ "reason": asset.to_string() })),
        ExecutionError::MerchantScopeViolation(violation) => {
            ApiError::new(403, "MERCHANT_SCOPE_VIOLATION", violation.message.clone()).with_details(
                json!({
                    "datasetId": violation.dataset_id,
                    "expectedMerchantId": violation.expected,
                    "receivedMerchantId": violation.received,
                }),
            )
        }
    }
}

/// `hasConfidentialAmlAccess` is the executor's; this builds the SDK actor from a principal.
#[must_use]
pub fn report_actor(principal: &Principal) -> ReportActor {
    let user_id = principal
        .user_id
        .clone()
        .unwrap_or_else(|| Uuid::nil().to_string());
    ReportActor::new(user_id, principal.role.clone().unwrap_or_default())
        .with_authorities(principal.authorities.iter().cloned())
}

// ---------------------------------------------------------------------------------------------
// Execution
// ---------------------------------------------------------------------------------------------

/// Everything one execution needs. The route has already loaded the chrome state (it needs the
/// dependency check first) and the spec.
pub struct ExecuteParams<'a> {
    /// The parsed descriptor.
    pub spec: &'a ReportSpec,
    /// The caller's inputs.
    pub inputs: &'a Map<String, Value>,
    /// The authenticated actor.
    pub actor: &'a ReportActor,
    /// The loaded chrome registry.
    pub chrome: &'a ChromeRegistryState,
    /// Runtime chrome selection (`chromeOverride`).
    pub chrome_override: Option<&'a ChromeSelectionOverride>,
    /// `PLATFORM` for staff/template reports, `MERCHANT` for the merchant's own reports.
    pub chrome_scope: ChromeScope,
    /// The scoped merchant (merchant line only).
    pub merchant_id: Option<Uuid>,
    /// Engine-injected merchant scope.
    pub merchant_scope: Option<MerchantScope>,
    /// The report's stored asset bundle.
    pub asset_bundle_id: Option<Uuid>,
    /// Already-extracted archive files (the preview path).
    pub provided_files: BTreeMap<String, Vec<u8>>,
    /// The two-eyes AML bypass on the stored row.
    pub allow_confidential_aml_bypass: bool,
    /// Server-resolved chrome variables (merchant identity).
    pub chrome_variables: TextMap,
    /// Merchant line: add `chromeFallbackUsed` and return the merchant-safe spec.
    pub merchant_response: bool,
    /// `chromeFallbackUsed` value (`merchant_fallback_used`).
    pub chrome_fallback_used: bool,
}

fn collision_error(keys: &[String]) -> ApiError {
    ApiError::new(
        409,
        "REPORT_ASSET_KEY_COLLISION",
        "Report and header/footer asset keys must be unique",
    )
    .with_details(json!({ "assetKeys": keys }))
}

/// Merges the report's stored assets into the caller's asset map (a supplied buffer wins).
async fn preload_assets(
    state: &AppState,
    spec: &ReportSpec,
    merchant_id: Option<Uuid>,
    bundle_id: Option<Uuid>,
    mut assets: BTreeMap<String, StoredAsset>,
) -> Result<BTreeMap<String, StoredAsset>, ApiError> {
    if let Some(bundle_id) = bundle_id {
        let required = spec.required_assets();
        let stored =
            assets::bundle_assets_by_key(state, Some(bundle_id), merchant_id, &required).await?;
        for (key, asset) in stored {
            assets.entry(key).or_insert(asset);
        }
    }
    Ok(assets)
}

/// Resolves chrome and executes the report on the read-only line.
pub async fn execute_report(
    state: &AppState,
    params: &ExecuteParams<'_>,
) -> Result<Value, ApiError> {
    let resolved = resolve_chrome(
        params.spec,
        params.chrome,
        params.chrome_override,
        params.chrome_scope,
    );
    let collisions = chrome_asset_key_collisions(
        params.spec,
        &[resolved.header.as_ref(), resolved.footer.as_ref()],
    );
    if !collisions.is_empty() {
        return Err(collision_error(&collisions));
    }
    let assets = preload_assets(
        state,
        params.spec,
        params.merchant_id,
        params.asset_bundle_id,
        assets::assets_by_key(&params.spec.required_assets(), &params.provided_files),
    )
    .await?;
    let options = ExecutionOptions {
        merchant_scope: params.merchant_scope.clone(),
        allow_confidential_aml_bypass: params.allow_confidential_aml_bypass,
        assets,
        asset_bundle_id: None,
        header_chrome: resolved.header_descriptor(),
        footer_chrome: resolved.footer_descriptor(),
        chrome_variables: params.chrome_variables.clone(),
        chrome_placeholder_assets: Vec::new(),
    };
    let executor = ReportExecutor::new(staff_catalog(), execution_host());
    let request = ExecuteRequest::new(params.spec, params.inputs, params.actor)
        .with_options(options)
        .with_mode(ExecutionMode::Live);
    let line = read_only_line().await?;
    let result = executor
        .execute(&request, line)
        .await
        .map_err(|error| execution_api_error(&error))?;
    let mut chrome_asset_urls = assets::chrome_asset_data_urls(
        state,
        &[resolved.header.as_ref(), resolved.footer.as_ref()],
        params.merchant_id,
    )
    .await?;
    for entry in [resolved.header.as_ref(), resolved.footer.as_ref()]
        .into_iter()
        .flatten()
    {
        for asset in entry.required_assets() {
            if let Some(asset_buffer) = params.provided_files.get(&asset.file_name) {
                chrome_asset_urls.entry(asset.asset_key).or_insert_with(|| {
                    Value::String(pg_report_engine::assets::data_url(
                        &asset.mime_type,
                        asset_buffer,
                    ))
                });
            }
        }
    }
    Ok(wire_bundle(
        &result,
        &resolved,
        chrome_asset_urls,
        params.merchant_response,
        params.chrome_fallback_used,
    ))
}

/// The Studio `MOCK` preview: generated rows, real transforms and chrome, no database read.
pub async fn preview_bundle(
    state: &AppState,
    params: &ExecuteParams<'_>,
) -> Result<(Value, ResolvedChrome), ApiError> {
    let resolved = resolve_chrome(
        params.spec,
        params.chrome,
        params.chrome_override,
        params.chrome_scope,
    );
    let collisions = chrome_asset_key_collisions(
        params.spec,
        &[resolved.header.as_ref(), resolved.footer.as_ref()],
    );
    if !collisions.is_empty() {
        return Err(collision_error(&collisions));
    }
    let mut provided_urls = TextMap::new();
    for required in params.spec.required_assets() {
        if let Some(buffer) = required
            .file_name
            .as_deref()
            .and_then(|name| assets::find_file(&params.provided_files, name))
        {
            if required
                .mime_type
                .as_deref()
                .is_some_and(|mime| mime.starts_with("image/"))
            {
                provided_urls.insert(
                    required.asset_key.clone(),
                    pg_report_engine::assets::data_url(
                        required.mime_type.as_deref().unwrap_or("image/png"),
                        buffer,
                    ),
                );
            }
        }
    }
    let mut chrome_placeholders: Vec<(String, String)> = Vec::new();
    for entry in [resolved.header.as_ref(), resolved.footer.as_ref()]
        .into_iter()
        .flatten()
    {
        for asset in entry.required_assets() {
            chrome_placeholders.push((asset.asset_key, asset.file_name));
        }
    }
    let options = ExecutionOptions {
        merchant_scope: params.merchant_scope.clone(),
        allow_confidential_aml_bypass: params.allow_confidential_aml_bypass,
        assets: assets::assets_by_key(&params.spec.required_assets(), &params.provided_files),
        asset_bundle_id: None,
        header_chrome: resolved.header_descriptor(),
        footer_chrome: resolved.footer_descriptor(),
        chrome_variables: params.chrome_variables.clone(),
        chrome_placeholder_assets: chrome_placeholders,
    };
    let executor = ReportExecutor::new(staff_catalog(), execution_host());
    let request = ExecuteRequest::new(params.spec, params.inputs, params.actor)
        .with_options(options)
        .with_mode(ExecutionMode::Mock);
    let mut result = executor
        .preview(&request)
        .map_err(|error| execution_api_error(&error))?;
    let mut chrome_asset_urls = assets::chrome_asset_data_urls(
        state,
        &[resolved.header.as_ref(), resolved.footer.as_ref()],
        params.merchant_id,
    )
    .await?;
    for (key, url) in provided_urls.iter() {
        if !result.asset_data_urls.contains_key(key) {
            result.asset_data_urls.insert(key.to_owned(), url.clone());
        }
    }
    for (key, url) in chrome_asset_urls.iter() {
        if !result.asset_data_urls.contains_key(key) {
            result
                .asset_data_urls
                .insert(key.to_owned(), url.as_str().unwrap_or_default().to_owned());
        }
    }
    // Placeholder assets for chrome images without a stored bundle (mock only).
    for entry in [resolved.header.as_ref(), resolved.footer.as_ref()]
        .into_iter()
        .flatten()
    {
        for asset in entry.required_assets() {
            if !result.asset_data_urls.contains_key(&asset.asset_key) {
                result.asset_data_urls.insert(
                    asset.asset_key.clone(),
                    pg_report_engine::assets::placeholder_asset_data_url(
                        &asset.asset_key,
                        &asset.file_name,
                    ),
                );
            }
        }
    }
    chrome_asset_urls.clear();
    Ok((
        wire_bundle(
            &result,
            &resolved,
            Map::new(),
            params.merchant_response,
            params.chrome_fallback_used,
        ),
        resolved,
    ))
}

/// `ReportExecutionBundle` in the exact TS field order.
#[must_use]
pub fn wire_bundle(
    result: &pg_report_engine::ExecutionResult,
    resolved: &ResolvedChrome,
    extra_asset_urls: Map<String, Value>,
    merchant_response: bool,
    chrome_fallback_used: bool,
) -> Value {
    let mut asset_data_urls = Map::new();
    for (key, url) in result.asset_data_urls.iter() {
        asset_data_urls.insert(key.to_owned(), Value::String(url.clone()));
    }
    for (key, url) in extra_asset_urls {
        asset_data_urls.entry(key).or_insert(url);
    }
    let datasets = serde_json::to_value(&result.datasets).unwrap_or_else(|_| json!({}));
    let dataset_truncated =
        serde_json::to_value(&result.dataset_truncated).unwrap_or_else(|_| json!({}));
    let chrome_variables =
        serde_json::to_value(&result.chrome_variables).unwrap_or_else(|_| json!({}));
    let mut bundle = Map::new();
    bundle.insert(
        "executionId".to_owned(),
        Value::String(result.execution_id.clone()),
    );
    bundle.insert(
        "executedAtIso".to_owned(),
        Value::String(result.executed_at_iso.clone()),
    );
    bundle.insert(
        "verificationSha256".to_owned(),
        Value::String(result.verification_sha256.clone()),
    );
    bundle.insert(
        "spec".to_owned(),
        if merchant_response {
            pg_report_engine::merchant_safe_spec(
                &serde_json::to_value(&result.spec).unwrap_or(Value::Null),
            )
        } else {
            serde_json::to_value(&result.spec).unwrap_or(Value::Null)
        },
    );
    bundle.insert("resolvedHeaderChrome".to_owned(), resolved.header_json());
    bundle.insert("resolvedFooterChrome".to_owned(), resolved.footer_json());
    bundle.insert(
        "resolvedHeaderChromeScope".to_owned(),
        resolved.header_scope.map_or(Value::Null, |scope| {
            Value::String(scope.as_str().to_owned())
        }),
    );
    bundle.insert(
        "resolvedFooterChromeScope".to_owned(),
        resolved.footer_scope.map_or(Value::Null, |scope| {
            Value::String(scope.as_str().to_owned())
        }),
    );
    if merchant_response {
        bundle.insert(
            "chromeFallbackUsed".to_owned(),
            Value::Bool(chrome_fallback_used),
        );
    }
    bundle.insert(
        "engineVersion".to_owned(),
        Value::String(result.engine_version.clone()),
    );
    bundle.insert(
        "reportSpecVersion".to_owned(),
        Value::String(result.report_spec_version.clone()),
    );
    bundle.insert("datasets".to_owned(), datasets);
    bundle.insert("datasetTruncated".to_owned(), dataset_truncated);
    bundle.insert("assetDataUrls".to_owned(), Value::Object(asset_data_urls));
    bundle.insert(
        "actor".to_owned(),
        json!({
            "name": result.actor.name,
            "email": result.actor.email,
            "role": result.actor.role,
        }),
    );
    bundle.insert(
        "institutionName".to_owned(),
        Value::String(result.institution_name.clone()),
    );
    bundle.insert(
        "currency".to_owned(),
        Value::String(result.currency.clone()),
    );
    bundle.insert("chromeVariables".to_owned(), chrome_variables);
    bundle.insert(
        "inputsUsed".to_owned(),
        Value::Object(result.inputs_used.clone()),
    );
    bundle.insert(
        "rowCountTotal".to_owned(),
        Value::from(result.row_count_total),
    );
    bundle.insert("durationMs".to_owned(), Value::from(result.duration_ms));
    bundle.insert(
        "servedByNode".to_owned(),
        Value::String(result.served_by_node.clone()),
    );
    Value::Object(bundle)
}

// ---------------------------------------------------------------------------------------------
// Merchant execution guards (in-process, exactly like the TS maps)
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct SlotState {
    running_per_merchant: HashMap<Uuid, u32>,
    global_running: usize,
}

static SLOTS: OnceLock<Mutex<SlotState>> = OnceLock::new();
const MAX_GLOBAL_MERCHANT_RUNS: usize = 4;

/// The guard released by dropping it (`acquireMerchantExecutionSlot`).
#[derive(Debug)]
pub struct MerchantSlot {
    merchant_id: Uuid,
}

impl MerchantSlot {
    /// The merchant the slot belongs to.
    #[must_use]
    pub fn merchant_id(&self) -> Uuid {
        self.merchant_id
    }
}

impl Drop for MerchantSlot {
    fn drop(&mut self) {
        let mut state = SLOTS.get_or_init(Default::default).lock();
        state.running_per_merchant.remove(&self.merchant_id);
        state.global_running = state.global_running.saturating_sub(1);
    }
}

/// `acquireMerchantExecutionSlot`: one run per merchant and four platform-wide.
pub fn acquire_merchant_slot(merchant_id: Uuid) -> Result<MerchantSlot, ApiError> {
    let mut state = SLOTS.get_or_init(Default::default).lock();
    if state.running_per_merchant.contains_key(&merchant_id) {
        return Err(ApiError::new(
            429,
            "MERCHANT_REPORT_BUSY",
            "Another report of this merchant is still running",
        ));
    }
    if state.global_running >= MAX_GLOBAL_MERCHANT_RUNS {
        return Err(ApiError::new(
            429,
            "MERCHANT_REPORT_BUSY",
            "The merchant reporting line is busy; retry shortly",
        ));
    }
    state.running_per_merchant.insert(merchant_id, 1);
    state.global_running += 1;
    Ok(MerchantSlot { merchant_id })
}

struct CacheEntry {
    expires_at: Instant,
    value: Value,
}

static RESULT_CACHE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
const CACHE_TTL: StdDuration = StdDuration::from_secs(60);
const CACHE_MAX: usize = 500;

/// `merchantCacheKey`: sha256 of the merchant, spec, forced inputs, application scope and chrome
/// fingerprint.
#[must_use]
pub fn merchant_cache_key(
    merchant_id: Uuid,
    spec: &Value,
    inputs: &Value,
    application_ids: Option<&[Uuid]>,
    chrome_fingerprint: &str,
) -> String {
    let application_ids = application_ids.map(|ids| {
        let mut sorted: Vec<String> = ids.iter().map(Uuid::to_string).collect();
        sorted.sort();
        sorted
    });
    let payload = json!({
        "merchantId": merchant_id,
        "spec": spec,
        "inputs": inputs,
        "applicationIds": application_ids,
        "chromeFingerprint": chrome_fingerprint,
    });
    pg_report_engine::sha256::digest_hex(payload.to_string().as_bytes())
}

/// `readMerchantCache`.
pub fn merchant_cache_read(key: &str) -> Option<Value> {
    let cache = RESULT_CACHE.get_or_init(Default::default);
    let mut cache = cache.lock();
    let entry = cache.get(key)?;
    if entry.expires_at <= Instant::now() {
        cache.remove(key);
        return None;
    }
    Some(entry.value.clone())
}

/// `writeMerchantCache` (60 s, 500 entries, prune expired first).
pub fn merchant_cache_write(key: String, value: Value) {
    let cache = RESULT_CACHE.get_or_init(Default::default);
    let mut cache = cache.lock();
    cache.insert(
        key,
        CacheEntry {
            expires_at: Instant::now() + CACHE_TTL,
            value,
        },
    );
    if cache.len() > CACHE_MAX {
        let now = Instant::now();
        cache.retain(|_, entry| entry.expires_at > now);
        while cache.len() > CACHE_MAX {
            let Some(key) = cache.keys().next().cloned() else {
                break;
            };
            cache.remove(&key);
        }
    }
}

/// `chromeFingerprint`: the sorted scope/type/code/version/default tuple list.
#[must_use]
pub fn chrome_fingerprint(entries: &[ChromeRegistryEntry]) -> String {
    let mut parts: Vec<String> = entries
        .iter()
        .map(|entry| {
            format!(
                "{}:{}:{}:v{}:{}{}",
                entry.scope.as_str(),
                entry.chrome_type().map_or("UNKNOWN", ChromeType::as_str),
                entry.code(),
                entry.version.unwrap_or(0),
                u8::from(entry.is_default_global),
                u8::from(entry.is_default_for_merchant),
            )
        })
        .collect();
    parts.sort();
    parts.join("|")
}

/// The application allow-list of a restricted merchant principal (`app_scope_ids`).
#[must_use]
pub fn application_scope(principal: &Principal) -> Option<Vec<Uuid>> {
    if principal
        .authorities
        .iter()
        .any(|authority| authority == "*")
    {
        return None;
    }
    if principal.app_scope_ids.is_empty() {
        return None;
    }
    let ids: Vec<Uuid> = principal
        .app_scope_ids
        .iter()
        .filter_map(|id| Uuid::parse_str(id).ok())
        .collect();
    if ids.is_empty() {
        None
    } else {
        Some(ids)
    }
}

/// The maximum asset size for a chrome document (limits from the host view).
#[must_use]
pub fn max_single_asset_bytes() -> u64 {
    host_snapshot().host.limits.max_single_asset_bytes
}

/// The chrome image MIME list (re-exported where the routes need it).
#[must_use]
pub fn chrome_image_mimes() -> &'static [&'static str] {
    &CHROME_IMAGE_MIME_TYPES
}

/// An `Instant`-free clock for the merchant cache (tests).
pub fn clear_merchant_runtime_for_tests() {
    if let Some(cache) = RESULT_CACHE.get() {
        cache.lock().clear();
    }
    if let Some(slots) = SLOTS.get() {
        *slots.lock() = SlotState::default();
    }
}

/// A `Counter` used by the request tests to assert the slot is shared per process.
static CONCURRENT_RUNS: AtomicUsize = AtomicUsize::new(0);

/// Increments the shared counter (used by the guard tests).
#[must_use]
pub fn enter_run_for_tests() -> usize {
    CONCURRENT_RUNS.fetch_add(1, Ordering::SeqCst) + 1
}

/// The number of in-process runs the tests started.
#[must_use]
pub fn runs_for_tests() -> usize {
    CONCURRENT_RUNS.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec_with(value: Value) -> ReportSpec {
        serde_json::from_value(value).expect("spec")
    }

    #[test]
    fn sqlx_urls_normalise_the_deploy_spelling() {
        let url = sqlx_safe_url(
            "postgresql://u:p@h:6432/db?sslmode=no-verify&connection_limit=12&options=-c%20timezone%3DUTC",
        );
        assert!(url.contains("sslmode=require"), "{url}");
        assert!(!url.contains("connection_limit"), "{url}");
        assert_eq!(sqlx_safe_url("not a url"), "not a url");
    }

    #[test]
    fn cache_keys_are_stable_and_scope_sensitive() {
        let spec = json!({"report": {"code": "x"}});
        let inputs = json!({"merchantId": "m1"});
        let a = merchant_cache_key(
            Uuid::nil(),
            &spec,
            &inputs,
            Some(&[Uuid::nil()]),
            "PLATFORM:HEADER:h:v1:10",
        );
        let b = merchant_cache_key(
            Uuid::nil(),
            &spec,
            &inputs,
            Some(&[Uuid::nil()]),
            "PLATFORM:HEADER:h:v1:10",
        );
        let c = merchant_cache_key(Uuid::nil(), &spec, &inputs, None, "PLATFORM:HEADER:h:v1:10");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn a_merchant_slot_is_exclusive_until_dropped() {
        clear_merchant_runtime_for_tests();
        let merchant = pg_types::new_v7();
        let slot = acquire_merchant_slot(merchant).expect("first");
        assert_eq!(slot.merchant_id(), merchant);
        let error = acquire_merchant_slot(merchant).expect_err("second");
        assert_eq!(error.code, "MERCHANT_REPORT_BUSY");
        drop(slot);
        acquire_merchant_slot(merchant).expect("after release");
    }

    #[test]
    fn wire_bundles_keep_the_ts_field_set() {
        let spec = spec_with(json!({
            "spec_kind": "REPORT_DESCRIPTOR",
            "report": {"code": "x", "version": 1},
            "datasets": [{"dataset_id": "ds", "from_model": "m", "select": [{"alias": "a"}]}],
            "sections": []
        }));
        let host = ExecutionHost::new("Bank", "LYD");
        let inputs = Map::new();
        let actor = ReportActor::new("u", "OPERATOR");
        let request = ExecuteRequest::new(&spec, &inputs, &actor);
        let catalog = pg_report_engine::Catalog::new();
        let executor = ReportExecutor::new(&catalog, &host);
        let result = executor.preview(&request).expect("preview");
        let resolved = ResolvedChrome::default();
        let bundle = wire_bundle(&result, &resolved, Map::new(), false, false);
        for key in [
            "executionId",
            "executedAtIso",
            "verificationSha256",
            "spec",
            "resolvedHeaderChrome",
            "resolvedFooterChrome",
            "resolvedHeaderChromeScope",
            "resolvedFooterChromeScope",
            "engineVersion",
            "reportSpecVersion",
            "datasets",
            "datasetTruncated",
            "assetDataUrls",
            "actor",
            "institutionName",
            "currency",
            "chromeVariables",
            "inputsUsed",
            "rowCountTotal",
            "durationMs",
            "servedByNode",
        ] {
            assert!(bundle.get(key).is_some(), "missing {key}");
        }
        assert!(bundle.get("chromeFallbackUsed").is_none());
        let merchant_bundle = wire_bundle(&result, &resolved, Map::new(), true, true);
        assert_eq!(merchant_bundle["chromeFallbackUsed"], true);
        assert!(merchant_bundle["spec"].get("datasets").is_some());
        assert!(merchant_bundle["spec"]["datasets"][0]
            .get("from_model")
            .is_none());
    }

    #[test]
    fn execution_errors_map_to_the_ts_status_and_codes() {
        let input = ExecutionError::Input(pg_report_engine::InputError::new("bad"));
        assert_eq!(execution_api_error(&input).status, 400);
        let denied = ExecutionError::AccessDenied {
            code: "CONFIDENTIAL_AML_ACCESS_REQUIRED",
            message: "nope".to_owned(),
        };
        let error = execution_api_error(&denied);
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "CONFIDENTIAL_AML_ACCESS_REQUIRED");
        let compile = ExecutionError::Compile(pg_report_engine::CompileError::new(
            "REPORT_COMPILE_ERROR: bad column",
        ));
        let error = execution_api_error(&compile);
        assert_eq!(error.status, 422);
        assert_eq!(error.code, "REPORT_COMPILE_ERROR");
    }
}
