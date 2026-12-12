//! Admin Report Studio read routes (P4 `admin.ts`/P8 Report Studio slice).
//!
//! Port of the `GET` handlers of `core-back/api/internal/adminReportEngine.ts` that do not need
//! the authoring/transcript engine. Every route is mounted under `/internal/admin/report-engine`
//! on the admin channel with the exact TS authorities (OR semantics, as `requireAuthorities`).
//!
//! | Rust handler | TS source |
//! | :--- | :--- |
//! | [`catalog`] | `:1902` published catalog, audience filter, per-report policy |
//! | [`specs`] | `:1175` authoring version list |
//! | [`spec_detail`] | `:1351` one spec (body + verification) |
//! | [`specs_needs_migration`] | `:1215` staff + merchant migration status |
//! | [`executions`] | `:1559` execution audit |
//! | [`aml_bypass_pending`] | `:1756` pending REPORT_AML_BYPASS approvals |
//! | [`chrome_list`] | `:2213` header/footer list (published unless author) |
//! | [`chrome_detail`] | `:2458` one chrome (published unless author) |
//! | [`chrome_needs_migration`] | `:2258` chrome migration status and defaults |
//! | [`merchant_reports`] | `:2670` merchant reporting-line oversight |
//! | [`merchant_executions`] | `:2728` merchant execution audit |
//! | [`autocomplete_source`] | `:1992` host autocomplete source (allow-list) |
//! | [`spec_migration_prompt`] | `:1287` complete 404/409 gates + report migration prompt |
//! | [`merchant_migration_prompt`] | `:1317` complete 404/409 gates + merchant migration prompt |
//! | [`chrome_migration_prompt`] | `:2398` complete 404/409 gates + chrome migration prompt |
//!
//! The authoring transcripts are implemented: `GET /report-engine/transcript` (in
//! [`writes`]) renders `ReportTranscriptBuilder` / `ChromeTranscriptBuilder` from the committed
//! host catalogue plus `pg_report_engine::transcript::TranscriptCatalog` (P8-T01), and the three
//! `migration-prompt` routes embed the same request-time transcript through
//! `buildReportMigrationPrompt` / `buildChromeMigrationPrompt`. The 404 and "do not need migration"
//! 409 gates and the `REPORT_SPEC_NOT_FOUND` / `REPORT_CHROME_SPEC_NOT_FOUND` codes are the TS
//! ones; the merchant prompt reads `merchant_reports.policy` for `assetsEnabled` exactly like
//! `readMerchantReportPolicy()`.
//!
//! Other deviations of this slice:
//!
//! - `assetDataUrls` in the chrome views is `{}` until the shared object-storage asset port is
//!   wired (P8-T02). The bundle id is still returned; no asset bytes or paths are logged.
//! - The returned `spec` of a compatible stored row is the stored `spec_json`, not a
//!   zod-normalised copy (the Rust SDK view does not apply every schema default yet).
//! - Policy paths use TS placeholders (`:id`) for parameterised routes. The P3 dispatcher matches
//!   exact paths, so those handlers are exercised directly until the coordinator wires pattern
//!   matching into the shared router.
//! - Nothing in this module logs a report spec, a chrome body or a tenant identifier.

#![forbid(unsafe_code)]

pub(crate) mod audit;
mod autocomplete;
pub mod model;
pub(crate) mod writes;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_domain_auth::Principal;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use serde_json::{json, Value};
use sqlx::postgres::PgRow;
use sqlx::{QueryBuilder, Row};
use uuid::Uuid;

use super::common::{self, Query};
use super::report_host;
use super::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;
use model::{
    layout_selection, Actor, ChromeRegistry, ChromeRow, ReportRow, CHROME_COLUMNS, REPORT_COLUMNS,
};

/// `requireAuthorities` sets, copied from the TS handlers.
const SPEC_READ: &[&str] = &["report:review", "report_engine:author", "report:approve"];
const MIGRATION_READ: &[&str] = &[
    "report:review",
    "report_engine:author",
    "report:approve",
    "security:read",
    "security:write",
];
const EXECUTION_READ: &[&str] = &["report:review", "report:approve", "security:read"];
const AML_BYPASS_READ: &[&str] = &["security:write", "report:approve"];
const CHROME_AUTHOR_AUTHORITIES: &[&str] =
    &["report:approve", "report_engine:author", "security:write"];
const CHROME_MIGRATION_READ: &[&str] = &[
    "report:review",
    "report:approve",
    "report_engine:author",
    "security:read",
    "security:write",
];
const MERCHANT_OVERSIGHT: &[&str] = &[
    "report:review",
    "report:approve",
    "security:read",
    "security:write",
];
const SPEC_PROMPT_AUTHORITIES: &[&str] = &[
    "report:review",
    "report_engine:author",
    "report:approve",
    "security:write",
];
const MERCHANT_PROMPT_AUTHORITIES: &[&str] = &[
    "report:review",
    "report_engine:author",
    "report:approve",
    "security:read",
    "security:write",
];
const CHROME_PROMPT_AUTHORITIES: &[&str] = &[
    "report:review",
    "report:approve",
    "report_engine:author",
    "security:write",
];
const AML_BYPASS_CHECKER_ROLES: &[&str] = &["MLRO", "SECURITY_ADMIN"];

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    let mut routes = vec![
        get(
            "/internal/admin/report-engine/catalog",
            "core-back/api/internal/adminReportEngine.ts:1902",
            &[],
            catalog,
        ),
        get(
            "/internal/admin/report-engine/specs",
            "core-back/api/internal/adminReportEngine.ts:1175",
            SPEC_READ,
            specs,
        ),
        get(
            "/internal/admin/report-engine/specs/needs-migration",
            "core-back/api/internal/adminReportEngine.ts:1215",
            MIGRATION_READ,
            specs_needs_migration,
        ),
        get(
            "/internal/admin/report-engine/specs/:id",
            "core-back/api/internal/adminReportEngine.ts:1351",
            SPEC_READ,
            spec_detail,
        ),
        get(
            "/internal/admin/report-engine/specs/:id/migration-prompt",
            "core-back/api/internal/adminReportEngine.ts:1287",
            SPEC_PROMPT_AUTHORITIES,
            spec_migration_prompt,
        ),
        get(
            "/internal/admin/report-engine/executions",
            "core-back/api/internal/adminReportEngine.ts:1559",
            EXECUTION_READ,
            executions,
        ),
        get(
            "/internal/admin/report-engine/aml-bypass/pending",
            "core-back/api/internal/adminReportEngine.ts:1756",
            AML_BYPASS_READ,
            aml_bypass_pending,
        ),
        get(
            "/internal/admin/report-engine/chrome",
            "core-back/api/internal/adminReportEngine.ts:2213",
            &[],
            chrome_list,
        ),
        get(
            "/internal/admin/report-engine/chrome/needs-migration",
            "core-back/api/internal/adminReportEngine.ts:2258",
            CHROME_MIGRATION_READ,
            chrome_needs_migration,
        ),
        get(
            "/internal/admin/report-engine/chrome/:id",
            "core-back/api/internal/adminReportEngine.ts:2458",
            &[],
            chrome_detail,
        ),
        get(
            "/internal/admin/report-engine/chrome/:id/migration-prompt",
            "core-back/api/internal/adminReportEngine.ts:2398",
            CHROME_PROMPT_AUTHORITIES,
            chrome_migration_prompt,
        ),
        get(
            "/internal/admin/report-engine/autocomplete/:sourceKey",
            "core-back/api/internal/adminReportEngine.ts:1992",
            &[],
            autocomplete_source,
        ),
        get(
            "/internal/admin/report-engine/merchant-reports",
            "core-back/api/internal/adminReportEngine.ts:2670",
            MERCHANT_OVERSIGHT,
            merchant_reports,
        ),
        get(
            "/internal/admin/report-engine/merchant-reports/:id/migration-prompt",
            "core-back/api/internal/adminReportEngine.ts:1317",
            MERCHANT_PROMPT_AUTHORITIES,
            merchant_migration_prompt,
        ),
        get(
            "/internal/admin/report-engine/merchant-executions",
            "core-back/api/internal/adminReportEngine.ts:2728",
            MERCHANT_OVERSIGHT,
            merchant_executions,
        ),
    ];
    routes.extend(writes::routes());
    routes
}

/// Register one `GET` policy and its handler.
fn get(path: &str, ts_origin: &str, authorities: &[&str], handler: CustomHandler) -> MountedRoute {
    MountedRoute {
        policy: Policy::new("GET", path, Channel::Admin, Authn::Session, ts_origin)
            .authorities(authorities)
            .body(BodyRule::None),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

/// The authenticated staff principal, or the TS refusal.
fn staff(principal: Option<&Principal>) -> Result<&Principal, ApiError> {
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    principal.require_staff().map_err(crate::auth::api_error)?;
    Ok(principal)
}

/// `requireAuthorities`: the handler-level copy of the policy check (the dispatcher already runs
/// the same list for a mounted request; tests call handlers directly).
fn require(principal: &Principal, authorities: &[&str]) -> Result<(), ApiError> {
    principal
        .require_authorities(authorities)
        .map_err(crate::auth::api_error)
}

/// `holdsAny(principal, list)` with the staff wildcard.
fn holds_any(principal: &Principal, authorities: &[&str]) -> bool {
    let wildcard = principal
        .authorities
        .iter()
        .any(|authority| authority == "*")
        && principal.is_staff();
    wildcard
        || authorities
            .iter()
            .any(|required| principal.authorities.iter().any(|held| held == required))
}

fn actor_of(principal: &Principal) -> Actor<'_> {
    Actor {
        role: principal.role.as_deref().unwrap_or("UNKNOWN"),
        authorities: &principal.authorities,
    }
}

/// TS `Number(value) || fallback` clamped to `[1, max]`.
fn positive(query: &Query, key: &str, fallback: u32, max: u32) -> u32 {
    match query.non_empty(key).and_then(|raw| raw.parse::<f64>().ok()) {
        Some(value) if value.is_finite() && value != 0.0 => {
            let clamped = value.max(1.0).min(f64::from(max));
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let result = clamped as u32;
            result.max(1)
        }
        _ => fallback,
    }
}

fn page_window(query: &Query, default_size: u32, max_size: u32) -> (usize, usize) {
    let page = positive(query, "page", 1, u32::MAX) as usize;
    let size = positive(query, "pageSize", default_size, max_size) as usize;
    (page.saturating_sub(1) * size, size)
}

fn slice_page<T>(items: Vec<T>, offset: usize, size: usize) -> Vec<T> {
    items.into_iter().skip(offset).take(size).collect()
}

fn sort_direction(query: &Query) -> &'static str {
    if query.get("sortDirection") == Some("asc") {
        "ASC"
    } else {
        "DESC"
    }
}

fn search_term(query: &Query) -> String {
    query
        .get("search")
        .map(str::trim)
        .unwrap_or_default()
        .to_owned()
}

/// Wrap an async handler body in the dispatcher's future type and error envelope.
fn respond<'a, F>(request: &'a HttpRequest, future: F) -> HandlerFuture<'a>
where
    F: std::future::Future<Output = Result<Value, ApiError>> + 'a,
{
    Box::pin(async move {
        match future.await {
            Ok(value) => common::json_ok(&value),
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

fn database(error: sqlx::Error) -> ApiError {
    common::database_error(error)
}

fn decode<T>(result: Result<T, sqlx::Error>) -> Result<T, ApiError> {
    result.map_err(database)
}

// ---------------------------------------------------------------------------------------------
// Catalog
// ---------------------------------------------------------------------------------------------

pub fn catalog<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        let query = Query::parse(request.query_string());
        let audience = query.get("audience").unwrap_or("ALL");
        let (offset, size) = page_window(&query, 20, 200);
        let search = search_term(&query);
        let sort_key = query.get("sortKey").unwrap_or_default().to_owned();
        let direction = sort_direction(&query);

        let mut builder = QueryBuilder::new(format!(
            "SELECT {REPORT_COLUMNS} FROM report_definition_specs \
             WHERE status::text = 'PUBLISHED' AND is_latest_published = true"
        ));
        match audience {
            "BACKOFFICE_INTERNAL" => {
                builder.push(" AND audience_scope::text IN ('BACKOFFICE_INTERNAL', 'BOTH')");
            }
            "MERCHANT_FACING" => {
                builder.push(" AND audience_scope::text IN ('MERCHANT_FACING', 'BOTH')");
            }
            _ => {}
        }
        if !search.is_empty() {
            builder
                .push(" AND (code ILIKE '%' || ")
                .push_bind(search.clone())
                .push(" || '%' OR category ILIKE '%' || ")
                .push_bind(search)
                .push(" || '%')");
        }
        builder.push(" ORDER BY ");
        builder.push(match sort_key.as_str() {
            "version" => "version",
            "category" => "category",
            "report" => "code",
            _ => "updated_at",
        });
        builder.push(" ");
        builder.push(direction);

        let rows = decode(builder.build().fetch_all(&state.pools.main).await)?;
        let specs = rows
            .iter()
            .map(ReportRow::from_row)
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?;
        let chrome = load_chrome_registry(state).await?;
        let actor = actor_of(principal);

        let mut allowed = Vec::new();
        let mut broken_report_specs = 0_u32;
        let mut blocked_by_chrome = 0_u32;
        for row in specs {
            if !row.allowed(actor) {
                continue;
            }
            let compatibility = row.compatibility();
            if compatibility.status.as_str() != "COMPATIBLE" {
                broken_report_specs += 1;
                continue;
            }
            if !chrome.dependency_ready(&row.spec_json) {
                blocked_by_chrome += 1;
                continue;
            }
            allowed.push(row.catalog_json());
        }
        let total = allowed.len();
        let reports = slice_page(allowed, offset, size);
        Ok(json!({
            "reports": reports,
            "total": total,
            "health": {
                "brokenReportSpecs": broken_report_specs,
                "brokenChromeSpecs": chrome.broken_by_code.len(),
                "reportsBlockedByChrome": blocked_by_chrome,
            },
        }))
    })
}

async fn load_chrome_registry(state: &AppState) -> Result<ChromeRegistry, ApiError> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {CHROME_COLUMNS} FROM report_chrome_specs \
         WHERE status::text = 'PUBLISHED' \
         ORDER BY chrome_type ASC, code ASC, version DESC"
    )))
    .fetch_all(&state.pools.main)
    .await
    .map_err(database)?;
    let chrome = rows
        .iter()
        .map(ChromeRow::from_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(database)?;
    Ok(ChromeRegistry::from_published(chrome))
}

// ---------------------------------------------------------------------------------------------
// Specs
// ---------------------------------------------------------------------------------------------

pub fn specs<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        require(principal, SPEC_READ)?;
        let query = Query::parse(request.query_string());
        let mut builder = QueryBuilder::new(format!(
            "SELECT {REPORT_COLUMNS} FROM report_definition_specs WHERE true"
        ));
        if let Some(code) = query.non_empty("code") {
            builder.push(" AND code = ").push_bind(code.to_owned());
        }
        if let Some(status) = query.non_empty("status") {
            builder
                .push(" AND status::text = ")
                .push_bind(status.to_owned());
        }
        builder.push(" ORDER BY code ASC, version DESC LIMIT 200");
        let rows = decode(builder.build().fetch_all(&state.pools.main).await)?;
        let specs = rows
            .iter()
            .map(ReportRow::from_row)
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?
            .iter()
            .map(ReportRow::list_json)
            .collect::<Vec<_>>();
        Ok(json!({ "specs": specs }))
    })
}

pub fn spec_detail<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        require(principal, SPEC_READ)?;
        let id = path_param(request.path(), "/internal/admin/report-engine/specs/")?;
        let row = load_report(state, id).await?;
        Ok(row.detail_json())
    })
}

fn path_param(path: &str, prefix: &str) -> Result<Uuid, ApiError> {
    let raw = path.strip_prefix(prefix).unwrap_or_default();
    let raw = raw.split('/').next().unwrap_or_default();
    Uuid::parse_str(raw)
        .map_err(|_| ApiError::new(400, "INVALID_BODY", "The path identifier must be a UUID"))
}

async fn load_report(state: &AppState, id: Uuid) -> Result<ReportRow, ApiError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {REPORT_COLUMNS} FROM report_definition_specs WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database)?;
    row.as_ref()
        .map(ReportRow::from_row)
        .transpose()
        .map_err(database)?
        .ok_or_else(|| {
            ApiError::new(
                404,
                "REPORT_SPEC_NOT_FOUND",
                "The report spec does not exist",
            )
        })
}

/// `readMerchantReportPolicy()`: the `assetsEnabled` flag of `merchant_reports.policy`
/// (default `true`; `false` or the string `"false"` disables merchant assets).
async fn merchant_assets_enabled(state: &AppState) -> Result<bool, ApiError> {
    let row = sqlx::query(
        "SELECT value_json FROM platform_settings \
          WHERE key = 'merchant_reports.policy' AND scope = 'PLATFORM' \
          ORDER BY version DESC LIMIT 1",
    )
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database)?;
    let value = row
        .and_then(|row| row.try_get::<Value, _>("value_json").ok())
        .filter(Value::is_object)
        .unwrap_or(Value::Null);
    let raw = value
        .get("assetsEnabled")
        .or_else(|| value.get("assets_enabled"));
    let disabled = match raw {
        Some(Value::Bool(false)) => true,
        Some(Value::String(text)) => text == "false",
        _ => false,
    };
    Ok(!disabled)
}

/// `GET /report-engine/specs/:id/migration-prompt`.
pub fn spec_migration_prompt<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        require(principal, SPEC_PROMPT_AUTHORITIES)?;
        let id = path_param(request.path(), "/internal/admin/report-engine/specs/")?;
        let row = load_report(state, id).await?;
        let compatibility = row.compatibility();
        if compatibility.is_compatible() {
            return Err(ApiError::new(
                409,
                "REPORT_SPEC_NOT_MIGRATABLE",
                "This report spec does not need migration",
            ));
        }
        let compatibility = model::report_compatibility_json(&compatibility);
        let snapshot = report_host::host_snapshot();
        let transcript = pg_report_engine::transcript::build_report_authoring_transcript(
            &snapshot.host,
            &snapshot.catalog,
            pg_report_engine::transcript::TranscriptCatalog::released(),
            &pg_report_engine::transcript::ReportTranscriptOptions::default(),
        );
        let prompt = pg_report_engine::transcript::build_report_migration_prompt(
            &pg_report_engine::transcript::MigrationPromptInput {
                code: &row.code,
                version: row.version,
                old_spec: &row.spec_json,
                compatibility: pg_report_engine::transcript::MigrationCompatibility::from_json(
                    &compatibility,
                ),
                target_transcript: &transcript.markdown,
                target_transcript_version: transcript.transcript_version,
                merchant_mode: false,
            },
        );
        Ok(json!({
            "filename": format!(
                "migrate-{}-v{}-to-engine-{}.md",
                row.code,
                row.version,
                pg_report_engine::REPORT_ENGINE_VERSION
            ),
            "prompt": prompt,
            "compatibility": compatibility,
            "target": {
                "engineVersion": pg_report_engine::REPORT_ENGINE_VERSION,
                "specVersion": pg_report_engine::REPORT_SPEC_VERSION,
                "transcriptVersion": transcript.transcript_version,
            },
        }))
    })
}

/// `GET /report-engine/merchant-reports/:id/migration-prompt`.
pub fn merchant_migration_prompt<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        require(principal, MERCHANT_PROMPT_AUTHORITIES)?;
        let id = path_param(
            request.path(),
            "/internal/admin/report-engine/merchant-reports/",
        )?;
        let row = load_merchant_spec(state, id).await?;
        let compatibility = row.compatibility();
        if compatibility.is_compatible() {
            return Err(ApiError::new(
                409,
                "REPORT_SPEC_NOT_MIGRATABLE",
                "This report spec does not need migration",
            ));
        }
        let compatibility = model::report_compatibility_json(&compatibility);
        let assets_enabled = merchant_assets_enabled(state).await?;
        let transcript =
            pg_report_engine::transcript::build_released_merchant_report_authoring_transcript(
                &pg_report_engine::transcript::ReportTranscriptOptions {
                    merchant_assets_enabled: assets_enabled,
                    ..pg_report_engine::transcript::ReportTranscriptOptions::default()
                },
            );
        let prompt = pg_report_engine::transcript::build_report_migration_prompt(
            &pg_report_engine::transcript::MigrationPromptInput {
                code: &row.code,
                version: row.version,
                old_spec: &row.spec_json,
                compatibility: pg_report_engine::transcript::MigrationCompatibility::from_json(
                    &compatibility,
                ),
                target_transcript: &transcript.markdown,
                target_transcript_version: transcript.transcript_version,
                merchant_mode: true,
            },
        );
        Ok(json!({
            "filename": format!(
                "migrate-{}-v{}-to-engine-{}.md",
                row.code,
                row.version,
                pg_report_engine::REPORT_ENGINE_VERSION
            ),
            "prompt": prompt,
            "compatibility": compatibility,
            "target": {
                "engineVersion": pg_report_engine::REPORT_ENGINE_VERSION,
                "specVersion": pg_report_engine::REPORT_SPEC_VERSION,
                "transcriptVersion": transcript.transcript_version,
            },
        }))
    })
}

/// `(tradeName, legalName)` of one merchant.
type MerchantName = (Option<String>, Option<String>);

struct MerchantSpecRow {
    id: Uuid,
    merchant_id: Uuid,
    code: String,
    version: i32,
    category: String,
    status: String,
    is_latest_published: bool,
    spec_json: Value,
    engine_version: String,
    spec_schema_version: String,
    created_at: DateTime<Utc>,
    published_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
}

impl MerchantSpecRow {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            merchant_id: row.try_get("merchant_id")?,
            code: row.try_get("code")?,
            version: row.try_get("version")?,
            category: row.try_get("category")?,
            status: row.try_get("status")?,
            is_latest_published: row.try_get("is_latest_published")?,
            spec_json: row.try_get("spec_json")?,
            engine_version: row.try_get("engine_version")?,
            spec_schema_version: row.try_get("spec_schema_version")?,
            created_at: row.try_get("created_at")?,
            published_at: row.try_get("published_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }

    fn compatibility(&self) -> pg_report_engine::ReportCompatibility {
        pg_report_engine::classify_stored_report_spec(pg_report_engine::StoredSpecInput {
            spec_json: &self.spec_json,
            stored_engine_version: Some(self.engine_version.as_str()),
            stored_spec_version: Some(self.spec_schema_version.as_str()),
        })
    }
}

/// Load one merchant report spec (`GET /merchant-reports/:id/migration-prompt`).
async fn load_merchant_spec(state: &AppState, id: Uuid) -> Result<MerchantSpecRow, ApiError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {MERCHANT_SPEC_COLUMNS} FROM merchant_report_specs WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(database)?;
    row.as_ref()
        .map(MerchantSpecRow::from_row)
        .transpose()
        .map_err(database)?
        .ok_or_else(|| {
            ApiError::new(
                404,
                "MERCHANT_REPORT_SPEC_NOT_FOUND",
                "The merchant report spec does not exist",
            )
        })
}

const MERCHANT_SPEC_COLUMNS: &str = "id, merchant_id, code, version, category, \
     status::text AS status, is_latest_published, spec_json, engine_version, spec_schema_version, \
     created_at, published_at, updated_at";

pub fn specs_needs_migration<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        require(principal, MIGRATION_READ)?;
        let query = Query::parse(request.query_string());
        let source = query.get("source").unwrap_or("ALL").to_ascii_uppercase();
        let search = query
            .get("search")
            .map(str::trim)
            .unwrap_or_default()
            .to_lowercase();
        let (offset, size) = page_window(&query, 20, 200);

        let staff_rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {REPORT_COLUMNS} FROM report_definition_specs \
             WHERE status::text <> 'ARCHIVED' ORDER BY code ASC, version DESC"
        )))
        .fetch_all(&state.pools.main)
        .await
        .map_err(database)?;
        let staff_rows = staff_rows
            .iter()
            .map(ReportRow::from_row)
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?;
        let mut staff_latest: BTreeMap<String, ReportRow> = BTreeMap::new();
        for row in staff_rows {
            let replace = match staff_latest.get(&row.code) {
                None => true,
                Some(existing) => row.is_latest_published && !existing.is_latest_published,
            };
            if replace {
                staff_latest.insert(row.code.clone(), row);
            }
        }

        let merchant_rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {MERCHANT_SPEC_COLUMNS} FROM merchant_report_specs \
             WHERE status::text <> 'ARCHIVED' \
             ORDER BY merchant_id ASC, code ASC, version DESC"
        )))
        .fetch_all(&state.pools.main)
        .await
        .map_err(database)?;
        let merchant_rows = merchant_rows
            .iter()
            .map(MerchantSpecRow::from_row)
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?;
        let mut merchant_latest: BTreeMap<(Uuid, String), MerchantSpecRow> = BTreeMap::new();
        for row in merchant_rows {
            let key = (row.merchant_id, row.code.clone());
            let replace = match merchant_latest.get(&key) {
                None => true,
                Some(existing) => row.is_latest_published && !existing.is_latest_published,
            };
            if replace {
                merchant_latest.insert(key, row);
            }
        }

        let mut items: Vec<(DateTime<Utc>, Value)> = Vec::new();
        if source == "ALL" || source == "STAFF" {
            for row in staff_latest.values() {
                let compatibility = row.compatibility();
                if compatibility.status.as_str() == "COMPATIBLE" {
                    continue;
                }
                if !search.is_empty()
                    && !format!("{} {}", row.code, row.category)
                        .to_lowercase()
                        .contains(&search)
                {
                    continue;
                }
                items.push((
                    row.updated_at,
                    json!({
                        "id": row.id,
                        "source": "STAFF",
                        "code": row.code,
                        "version": row.version,
                        "category": row.category,
                        "audienceScope": row.audience_scope,
                        "status": row.status,
                        "isLatestPublished": row.is_latest_published,
                        "compatibility": model::report_compatibility_json(&compatibility),
                        "updatedAt": model::iso(row.updated_at),
                        "promptAvailable": true,
                    }),
                ));
            }
        }
        if source == "ALL" || source == "MERCHANT" {
            for row in merchant_latest.values() {
                let compatibility = row.compatibility();
                if compatibility.status.as_str() == "COMPATIBLE" {
                    continue;
                }
                if !search.is_empty()
                    && !format!("{} {}", row.code, row.category)
                        .to_lowercase()
                        .contains(&search)
                {
                    continue;
                }
                items.push((
                    row.updated_at,
                    json!({
                        "id": row.id,
                        "source": "MERCHANT",
                        "merchantId": row.merchant_id,
                        "code": row.code,
                        "version": row.version,
                        "category": row.category,
                        "audienceScope": "MERCHANT_FACING",
                        "status": row.status,
                        "isLatestPublished": row.is_latest_published,
                        "compatibility": model::report_compatibility_json(&compatibility),
                        "updatedAt": model::iso(row.updated_at),
                        "promptAvailable": true,
                    }),
                ));
            }
        }
        items.sort_by_key(|entry| std::cmp::Reverse(entry.0));
        let total = items.len();
        let specs = slice_page(
            items.into_iter().map(|(_, value)| value).collect(),
            offset,
            size,
        );
        Ok(json!({ "specs": specs, "total": total }))
    })
}

// ---------------------------------------------------------------------------------------------
// Executions
// ---------------------------------------------------------------------------------------------

pub fn executions<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        require(principal, EXECUTION_READ)?;
        let query = Query::parse(request.query_string());
        let limit = positive(&query, "limit", 50, 200) as i64;
        let rows = sqlx::query(
            "SELECT id, report_spec_id, report_code, report_version, actor_user_id, actor_role, \
                    selected_locale, scoped_merchant_id, row_count_total, duration_ms, \
                    served_by_node, verification_sha256, render_target, created_at \
               FROM report_execution_audit ORDER BY created_at DESC LIMIT $1",
        )
        .bind(limit)
        .fetch_all(&state.pools.main)
        .await
        .map_err(database)?;
        let executions = rows
            .iter()
            .map(|row| -> Result<Value, sqlx::Error> {
                Ok(json!({
                    "id": row.try_get::<Uuid, _>("id")?,
                    "reportSpecId": row.try_get::<Uuid, _>("report_spec_id")?,
                    "reportCode": row.try_get::<String, _>("report_code")?,
                    "reportVersion": row.try_get::<i32, _>("report_version")?,
                    "actorUserId": row.try_get::<Uuid, _>("actor_user_id")?,
                    "actorRole": row.try_get::<String, _>("actor_role")?,
                    "selectedLocale": row.try_get::<String, _>("selected_locale")?,
                    "scopedMerchantId": row.try_get::<Option<Uuid>, _>("scoped_merchant_id")?,
                    "rowCountTotal": row.try_get::<i32, _>("row_count_total")?,
                    "durationMs": row.try_get::<i32, _>("duration_ms")?,
                    "servedByNode": row.try_get::<String, _>("served_by_node")?,
                    "verificationSha256": row.try_get::<String, _>("verification_sha256")?,
                    "renderTarget": row.try_get::<String, _>("render_target")?,
                    "createdAt": row.try_get::<DateTime<Utc>, _>("created_at").map(model::iso)?,
                }))
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?;
        Ok(json!({ "executions": executions }))
    })
}

// ---------------------------------------------------------------------------------------------
// AML bypass approvals
// ---------------------------------------------------------------------------------------------

pub fn aml_bypass_pending<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        require(principal, AML_BYPASS_READ)?;
        let role = principal.role.as_deref().unwrap_or_default();
        if !AML_BYPASS_CHECKER_ROLES.contains(&role) {
            return Err(ApiError::new(
                403,
                "AML_BYPASS_CHECKER_REQUIRED",
                "Only an MLRO or Security Admin may review AML bypasses",
            ));
        }
        let rows = sqlx::query(
            "SELECT a.id, a.subject_id, a.payload_diff_json, a.maker_user_id, a.created_at, \
                    a.expires_at, u.email AS maker_email \
               FROM approval_requests a LEFT JOIN users u ON u.id = a.maker_user_id \
              WHERE a.subject_type = 'REPORT_AML_BYPASS' AND a.state::text = 'PENDING_REVIEW' \
                AND (a.expires_at IS NULL OR a.expires_at > now()) \
              ORDER BY a.created_at DESC",
        )
        .fetch_all(&state.pools.main)
        .await
        .map_err(database)?;
        let principal_id = principal.user_id.as_deref();
        let approvals = rows
            .iter()
            .map(|row| -> Result<Value, sqlx::Error> {
                let payload: Value = row.try_get("payload_diff_json")?;
                let array = |key: &str| payload.get(key).cloned().filter(Value::is_array).unwrap_or_else(|| json!([]));
                let maker_user_id: Option<Uuid> = row.try_get("maker_user_id")?;
                Ok(json!({
                    "id": row.try_get::<Uuid, _>("id")?,
                    "reportSpecId": row.try_get::<String, _>("subject_id")?,
                    "reportCode": payload.get("reportCode").and_then(Value::as_str).unwrap_or_default(),
                    "allowedRoles": array("allowedRoles"),
                    "allowedAuthorities": array("allowedAuthorities"),
                    "justification": payload.get("justification").and_then(Value::as_str).unwrap_or_default(),
                    "makerEmail": row.try_get::<Option<String>, _>("maker_email")?.unwrap_or_default(),
                    "createdAt": model::iso_naive(row.try_get::<chrono::NaiveDateTime, _>("created_at")?),
                    "expiresAt": row
                        .try_get::<Option<chrono::NaiveDateTime>, _>("expires_at")?
                        .map(model::iso_naive),
                    "canDecide": maker_user_id.map(|id| id.to_string()).as_deref() != principal_id,
                }))
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?;
        Ok(json!({ "approvals": approvals }))
    })
}

// ---------------------------------------------------------------------------------------------
// Chrome
// ---------------------------------------------------------------------------------------------

pub fn chrome_list<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        let query = Query::parse(request.query_string());
        let is_author = holds_any(principal, CHROME_AUTHOR_AUTHORITIES);
        let include_archived = truthy(query.non_empty("includeArchived"));
        let include_incompatible = truthy(query.non_empty("includeIncompatible"));
        let (offset, size) = page_window(&query, 200, 200);
        let search = search_term(&query);
        let sort_key = query.get("sortKey").unwrap_or_default().to_owned();
        let direction = sort_direction(&query);

        let mut builder = QueryBuilder::new(format!(
            "SELECT {CHROME_COLUMNS} FROM report_chrome_specs WHERE true"
        ));
        if let Some(chrome_type @ ("HEADER" | "FOOTER")) = query.get("type") {
            builder
                .push(" AND chrome_type::text = ")
                .push_bind(chrome_type.to_owned());
        }
        if !is_author {
            builder.push(" AND status::text = 'PUBLISHED'");
        } else if !include_archived {
            builder.push(" AND status::text <> 'ARCHIVED'");
        }
        if !search.is_empty() {
            builder
                .push(" AND (code ILIKE '%' || ")
                .push_bind(search.clone())
                .push(" || '%' OR name ILIKE '%' || ")
                .push_bind(search)
                .push(" || '%')");
        }
        builder.push(" ORDER BY ");
        match sort_key.as_str() {
            "name" => {
                builder.push("name ");
                builder.push(direction);
                builder.push(", code ASC");
            }
            "type" => {
                builder.push("chrome_type ");
                builder.push(direction);
                builder.push(", code ASC");
            }
            "status" => {
                builder.push("status ");
                builder.push(direction);
                builder.push(", code ASC");
            }
            "version" => {
                builder.push("version ");
                builder.push(direction);
            }
            _ => {
                builder.push("chrome_type ASC, code ASC, version DESC");
            }
        }

        let rows = decode(builder.build().fetch_all(&state.pools.main).await)?;
        let views = rows
            .iter()
            .map(ChromeRow::from_row)
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?
            .iter()
            .map(ChromeRow::view_json)
            .filter(|view| {
                include_incompatible
                    || view["compatibility"]["status"].as_str() == Some("COMPATIBLE")
            })
            .collect::<Vec<_>>();
        let total = views.len();
        let specs = slice_page(views, offset, size);
        Ok(json!({ "specs": specs, "total": total }))
    })
}

fn truthy(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}

pub fn chrome_detail<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        let id = path_param(request.path(), "/internal/admin/report-engine/chrome/")?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {CHROME_COLUMNS} FROM report_chrome_specs WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database)?;
        let Some(row) = row else {
            return Err(ApiError::new(
                404,
                "REPORT_CHROME_SPEC_NOT_FOUND",
                "The chrome spec does not exist",
            ));
        };
        let row = decode(ChromeRow::from_row(&row))?;
        if row.status != "PUBLISHED" && !holds_any(principal, CHROME_AUTHOR_AUTHORITIES) {
            return Err(ApiError::new(
                404,
                "REPORT_CHROME_SPEC_NOT_FOUND",
                "The chrome spec does not exist",
            ));
        }
        Ok(row.view_json())
    })
}

/// `GET /report-engine/chrome/:id/migration-prompt`.
pub fn chrome_migration_prompt<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        require(principal, CHROME_PROMPT_AUTHORITIES)?;
        let id = path_param(request.path(), "/internal/admin/report-engine/chrome/")?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {CHROME_COLUMNS} FROM report_chrome_specs WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(database)?;
        let Some(row) = row else {
            return Err(ApiError::new(
                404,
                "REPORT_CHROME_SPEC_NOT_FOUND",
                "The chrome spec does not exist",
            ));
        };
        let row = decode(ChromeRow::from_row(&row))?;
        let compatibility = row.compatibility();
        if compatibility.status == "COMPATIBLE" {
            return Err(ApiError::new(
                409,
                "REPORT_CHROME_NOT_MIGRATABLE",
                "This header/footer does not need migration",
            ));
        }
        let compatibility = compatibility.to_json();
        let transcript = pg_report_engine::transcript::build_chrome_authoring_transcript(
            &report_host::host_snapshot().host,
            &pg_report_engine::transcript::ChromeTranscriptOptions::default(),
        );
        let prompt = pg_report_engine::transcript::build_chrome_migration_prompt(
            &pg_report_engine::transcript::MigrationPromptInput {
                code: &row.code,
                version: row.version,
                old_spec: &row.spec_json,
                compatibility: pg_report_engine::transcript::MigrationCompatibility::from_json(
                    &compatibility,
                ),
                target_transcript: &transcript.markdown,
                target_transcript_version: transcript.transcript_version,
                merchant_mode: false,
            },
        );
        Ok(json!({
            "filename": format!(
                "migrate-{}-v{}-to-engine-{}.md",
                row.code,
                row.version,
                pg_report_engine::REPORT_ENGINE_VERSION
            ),
            "prompt": prompt,
            "compatibility": compatibility,
            "target": {
                "engineVersion": pg_report_engine::REPORT_ENGINE_VERSION,
                "specVersion": pg_report_engine::REPORT_CHROME_SPEC_VERSION,
                "transcriptVersion": transcript.transcript_version,
            },
        }))
    })
}

/// `GET /report-engine/autocomplete/:sourceKey`.
pub fn autocomplete_source<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        let source_key = request
            .path()
            .strip_prefix("/internal/admin/report-engine/autocomplete/")
            .unwrap_or_default();
        let Some(provider) = autocomplete::provider(source_key) else {
            return Err(ApiError::new(
                404,
                "AUTOCOMPLETE_SOURCE_NOT_FOUND",
                "The autocomplete source does not exist",
            ));
        };
        let actor = actor_of(principal);
        if !actor.has(provider.required_authority) && !actor.has("security:write") {
            return Err(ApiError::new(
                403,
                "AUTHORITY_REQUIRED",
                format!(
                    "The autocomplete source requires {}",
                    provider.required_authority
                ),
            ));
        }
        let query = Query::parse(request.query_string());
        let dependent = autocomplete::Dependent::parse(query.get("dependent"))?;
        let items = autocomplete::search(
            &state.pools.main,
            provider,
            query.get("q").unwrap_or_default(),
            autocomplete::limit_of(query.get("limit")),
            &dependent,
            actor,
        )
        .await?;
        Ok(json!({ "items": items }))
    })
}

pub fn chrome_needs_migration<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        require(principal, CHROME_MIGRATION_READ)?;
        let query = Query::parse(request.query_string());
        let (offset, size) = page_window(&query, 20, 200);
        let search = query
            .get("search")
            .map(str::trim)
            .unwrap_or_default()
            .to_lowercase();

        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {CHROME_COLUMNS} FROM report_chrome_specs \
             WHERE status::text <> 'ARCHIVED' \
             ORDER BY chrome_type ASC, code ASC, version DESC"
        )))
        .fetch_all(&state.pools.main)
        .await
        .map_err(database)?;
        let rows = rows
            .iter()
            .map(ChromeRow::from_row)
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?;
        let mut latest: BTreeMap<String, ChromeRow> = BTreeMap::new();
        for row in &rows {
            latest
                .entry(row.code.clone())
                .or_insert_with(|| row.clone());
        }

        let staff_reports = sqlx::query(
            "SELECT code, spec_json FROM report_definition_specs \
             WHERE status::text = 'PUBLISHED' AND is_latest_published = true",
        )
        .fetch_all(&state.pools.main)
        .await
        .map_err(database)?;
        let staff_layouts: Vec<(String, model::LayoutSelection)> = staff_reports
            .iter()
            .map(
                |row| -> Result<(String, model::LayoutSelection), sqlx::Error> {
                    let spec: Value = row.try_get("spec_json")?;
                    Ok((row.try_get("code")?, layout_selection(&spec)))
                },
            )
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?;

        let merchant_reports = sqlx::query(
            "SELECT merchant_id, code, spec_json FROM merchant_report_specs \
             WHERE status::text = 'PUBLISHED' AND is_latest_published = true",
        )
        .fetch_all(&state.pools.main)
        .await
        .map_err(database)?;
        let merchant_layouts: Vec<(Uuid, String, model::LayoutSelection)> = merchant_reports
            .iter()
            .map(
                |row| -> Result<(Uuid, String, model::LayoutSelection), sqlx::Error> {
                    let spec: Value = row.try_get("spec_json")?;
                    Ok((
                        row.try_get("merchant_id")?,
                        row.try_get("code")?,
                        layout_selection(&spec),
                    ))
                },
            )
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?;

        let merchant_defaults = sqlx::query(
            "SELECT merchant_id, chrome_type::text AS chrome_type \
               FROM merchant_report_chrome_specs \
              WHERE status::text = 'PUBLISHED' AND is_default_for_merchant = true",
        )
        .fetch_all(&state.pools.main)
        .await
        .map_err(database)?;
        let merchant_default_types: std::collections::BTreeSet<(Uuid, String)> = merchant_defaults
            .iter()
            .map(|row| -> Result<(Uuid, String), sqlx::Error> {
                Ok((row.try_get("merchant_id")?, row.try_get("chrome_type")?))
            })
            .collect::<Result<_, _>>()
            .map_err(database)?;

        let mut items = Vec::new();
        for row in latest.values() {
            let compatibility = row.compatibility();
            if compatibility.status == "COMPATIBLE" {
                continue;
            }
            if !search.is_empty()
                && !format!("{} {}", row.code, row.name)
                    .to_lowercase()
                    .contains(&search)
            {
                continue;
            }
            let mut impacted_codes = std::collections::BTreeSet::new();
            let mut impacted_keys = std::collections::BTreeSet::new();
            for (code, layout) in &staff_layouts {
                let is_impacted = if row.chrome_type == "HEADER" {
                    (layout.header_mode == "SPECIFIC_CHROME_CODE"
                        && layout.header_code.as_deref() == Some(row.code.as_str()))
                        || (layout.header_mode == "GLOBAL_DEFAULT"
                            && (row.is_default_global || row.default_revoked_at.is_some()))
                } else {
                    (layout.footer_mode == "SPECIFIC_CHROME_CODE"
                        && layout.footer_code.as_deref() == Some(row.code.as_str()))
                        || (layout.footer_mode == "GLOBAL_DEFAULT"
                            && (row.is_default_global || row.default_revoked_at.is_some()))
                };
                if is_impacted {
                    impacted_codes.insert(code.clone());
                    impacted_keys.insert(format!("staff:{code}"));
                }
            }
            for (merchant_id, code, layout) in &merchant_layouts {
                let has_own_default =
                    merchant_default_types.contains(&(*merchant_id, row.chrome_type.clone()));
                let uses_platform_default =
                    !has_own_default && (row.is_default_global || row.default_revoked_at.is_some());
                let is_impacted = if row.chrome_type == "HEADER" {
                    (layout.header_mode == "SPECIFIC_CHROME_CODE"
                        && layout.header_code.as_deref() == Some(row.code.as_str()))
                        || (layout.header_mode == "GLOBAL_DEFAULT" && uses_platform_default)
                } else {
                    (layout.footer_mode == "SPECIFIC_CHROME_CODE"
                        && layout.footer_code.as_deref() == Some(row.code.as_str()))
                        || (layout.footer_mode == "GLOBAL_DEFAULT" && uses_platform_default)
                };
                if is_impacted {
                    impacted_codes.insert(code.clone());
                    impacted_keys.insert(format!("merchant:{merchant_id}:{code}"));
                }
            }
            let default_state = if row.is_default_global {
                "ACTIVE"
            } else if row.default_revoked_at.is_some() {
                "REVOKED"
            } else {
                "NONE"
            };
            items.push(json!({
                "id": row.id,
                "code": row.code,
                "version": row.version,
                "name": row.name,
                "chromeType": row.chrome_type,
                "status": row.status,
                "isDefaultGlobal": row.is_default_global,
                "defaultRevokedAt": model::iso_opt(row.default_revoked_at),
                "defaultRevokedReason": row.default_revoked_reason,
                "defaultState": default_state,
                "compatibility": compatibility.to_json(),
                "impactedReportCount": impacted_keys.len(),
                "impactedReportCodes": impacted_codes.iter().take(10).collect::<Vec<_>>(),
            }));
        }
        let total = items.len();
        let specs = slice_page(items, offset, size);
        let default_state = |chrome_type: &str| -> &'static str {
            let candidates: Vec<&ChromeRow> = rows
                .iter()
                .filter(|row| row.chrome_type == chrome_type)
                .collect();
            let active = candidates.iter().any(|row| {
                row.status == "PUBLISHED"
                    && row.is_default_global
                    && row.compatibility().status == "COMPATIBLE"
            });
            if active {
                return "ACTIVE";
            }
            let revoked = candidates.iter().any(|row| {
                row.status == "PUBLISHED"
                    && (row.is_default_global || row.default_revoked_at.is_some())
                    && row.compatibility().status != "COMPATIBLE"
            });
            if revoked {
                "REVOKED"
            } else {
                "MISSING"
            }
        };
        Ok(json!({
            "specs": specs,
            "total": total,
            "defaults": {
                "header": default_state("HEADER"),
                "footer": default_state("FOOTER"),
            },
        }))
    })
}

// ---------------------------------------------------------------------------------------------
// Merchant reporting line
// ---------------------------------------------------------------------------------------------

pub fn merchant_reports<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        require(principal, MERCHANT_OVERSIGHT)?;
        let query = Query::parse(request.query_string());
        let (offset, size) = page_window(&query, 20, 200);
        let search = search_term(&query);
        let sort_key = query.get("sortKey").unwrap_or_default().to_owned();
        let direction = sort_direction(&query);
        let merchant_id = query.uuid("merchantId")?;

        let mut count_builder =
            QueryBuilder::new("SELECT count(*) AS total FROM merchant_report_specs WHERE true");
        let mut rows_builder = QueryBuilder::new(format!(
            "SELECT {MERCHANT_SPEC_COLUMNS} FROM merchant_report_specs WHERE true"
        ));
        if let Some(id) = merchant_id {
            count_builder.push(" AND merchant_id = ").push_bind(id);
            rows_builder.push(" AND merchant_id = ").push_bind(id);
        }
        if !search.is_empty() {
            for builder in [&mut count_builder, &mut rows_builder] {
                builder
                    .push(" AND (code ILIKE '%' || ")
                    .push_bind(search.clone())
                    .push(" || '%' OR category ILIKE '%' || ")
                    .push_bind(search.clone())
                    .push(" || '%')");
            }
        }
        // Keyset pagination on the default `updated_at, id` order (`cursor` = last row token).
        let keyset_order = !matches!(sort_key.as_str(), "code" | "category");
        let cursor = match query.get("cursor") {
            Some(token) if keyset_order => Some(
                decode_spec_cursor(token)
                    .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "Invalid cursor"))?,
            ),
            _ => None,
        };
        if let Some((ts, id)) = cursor {
            rows_builder
                .push(if direction == "ASC" {
                    " AND (updated_at, id) > ("
                } else {
                    " AND (updated_at, id) < ("
                })
                .push_bind(ts)
                .push(", ")
                .push_bind(id)
                .push(")");
        }
        rows_builder.push(" ORDER BY ");
        rows_builder.push(match sort_key.as_str() {
            "code" => "code",
            "category" => "category",
            _ => "updated_at",
        });
        rows_builder.push(" ");
        rows_builder.push(direction);
        rows_builder.push(", id ");
        rows_builder.push(direction);
        rows_builder
            .push(" LIMIT ")
            .push_bind(i64::try_from(size).unwrap_or(200))
            .push(" OFFSET ")
            .push_bind(if cursor.is_some() {
                0
            } else {
                i64::try_from(offset).unwrap_or(0)
            });

        let total: i64 = decode(
            count_builder
                .build_query_scalar::<i64>()
                .fetch_one(&state.pools.main)
                .await,
        )?;
        let rows = decode(rows_builder.build().fetch_all(&state.pools.main).await)?;
        let next_cursor = if keyset_order && rows.len() >= size {
            rows.last().and_then(encode_spec_cursor)
        } else {
            None
        };
        let rows = rows
            .iter()
            .map(MerchantSpecRow::from_row)
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?;
        let merchant_ids: Vec<Uuid> = rows
            .iter()
            .map(|row| row.merchant_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let merchants =
            sqlx::query("SELECT id, trade_name, legal_name FROM merchants WHERE id = ANY($1)")
                .bind(&merchant_ids)
                .fetch_all(&state.pools.main)
                .await
                .map_err(database)?;
        let merchant_by_id: BTreeMap<Uuid, MerchantName> = merchants
            .iter()
            .map(|row| -> Result<(Uuid, MerchantName), sqlx::Error> {
                Ok((
                    row.try_get("id")?,
                    (row.try_get("trade_name")?, row.try_get("legal_name")?),
                ))
            })
            .collect::<Result<_, _>>()
            .map_err(database)?;
        let suspensions = sqlx::query(
            "SELECT merchant_id, suspended_at FROM merchant_report_studio_status \
              WHERE merchant_id = ANY($1)",
        )
        .bind(&merchant_ids)
        .fetch_all(&state.pools.main)
        .await
        .map_err(database)?;
        let suspended: BTreeMap<Uuid, bool> = suspensions
            .iter()
            .map(|row| -> Result<(Uuid, bool), sqlx::Error> {
                Ok((
                    row.try_get("merchant_id")?,
                    row.try_get::<Option<DateTime<Utc>>, _>("suspended_at")?
                        .is_some(),
                ))
            })
            .collect::<Result<_, _>>()
            .map_err(database)?;

        let reports = rows
            .iter()
            .map(|row| {
                let (trade, legal) = merchant_by_id
                    .get(&row.merchant_id)
                    .cloned()
                    .unwrap_or((None, None));
                let merchant_name = trade
                    .or(legal)
                    .unwrap_or_else(|| row.merchant_id.to_string());
                json!({
                    "id": row.id,
                    "merchantId": row.merchant_id,
                    "merchantName": merchant_name,
                    "code": row.code,
                    "version": row.version,
                    "category": row.category,
                    "status": row.status,
                    "isLatestPublished": row.is_latest_published,
                    "createdAt": model::iso(row.created_at),
                    "publishedAt": model::iso_opt(row.published_at),
                    "studioSuspended": suspended.get(&row.merchant_id).copied().unwrap_or(false),
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({ "total": total, "reports": reports, "nextCursor": next_cursor }))
    })
}

/// Opaque keyset token over `(updated_at, id)`: base64url of `<rfc3339>|<uuid>`.
fn encode_spec_cursor(row: &PgRow) -> Option<String> {
    use base64::Engine as _;
    let ts: DateTime<Utc> = row.try_get("updated_at").ok()?;
    let id: Uuid = row.try_get("id").ok()?;
    let raw = format!(
        "{}|{id}",
        ts.to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
    );
    Some(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw.as_bytes()))
}

fn decode_spec_cursor(token: &str) -> Option<(DateTime<Utc>, Uuid)> {
    use base64::Engine as _;
    if token.len() > 256 {
        return None;
    }
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(token.as_bytes())
        .ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let (ts, id) = text.split_once('|')?;
    let ts = DateTime::parse_from_rfc3339(ts).ok()?.with_timezone(&Utc);
    Some((ts, Uuid::parse_str(id).ok()?))
}

pub fn merchant_executions<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = staff(principal)?;
        require(principal, MERCHANT_OVERSIGHT)?;
        let query = Query::parse(request.query_string());
        let limit = positive(&query, "limit", 100, 500) as i64;
        let merchant_id = query.uuid("merchantId")?;
        let mut builder = QueryBuilder::new(
            "SELECT id, merchant_id, merchant_spec_id, report_code, report_version, actor_user_id, \
                    actor_role, selected_locale, row_count_total, duration_ms, served_by_node, \
                    verification_sha256, render_target, created_at \
               FROM merchant_report_execution_audit WHERE true",
        );
        if let Some(merchant_id) = merchant_id {
            builder.push(" AND merchant_id = ").push_bind(merchant_id);
        }
        builder.push(" ORDER BY created_at DESC LIMIT ");
        builder.push_bind(limit);
        let rows = decode(builder.build().fetch_all(&state.pools.main).await)?;
        let executions = rows
            .iter()
            .map(|row| -> Result<Value, sqlx::Error> {
                Ok(json!({
                    "id": row.try_get::<Uuid, _>("id")?,
                    "merchantId": row.try_get::<Uuid, _>("merchant_id")?,
                    "merchantSpecId": row.try_get::<Option<Uuid>, _>("merchant_spec_id")?,
                    "reportCode": row.try_get::<String, _>("report_code")?,
                    "reportVersion": row.try_get::<i32, _>("report_version")?,
                    "actorUserId": row.try_get::<Uuid, _>("actor_user_id")?,
                    "actorRole": row.try_get::<String, _>("actor_role")?,
                    "selectedLocale": row.try_get::<String, _>("selected_locale")?,
                    "rowCountTotal": row.try_get::<i32, _>("row_count_total")?,
                    "durationMs": row.try_get::<i32, _>("duration_ms")?,
                    "verificationSha256": row.try_get::<String, _>("verification_sha256")?,
                    "createdAt": row.try_get::<DateTime<Utc>, _>("created_at").map(model::iso)?,
                }))
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(database)?;
        Ok(json!({ "executions": executions }))
    })
}
