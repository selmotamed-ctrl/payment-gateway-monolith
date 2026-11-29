//! Admin Report Studio writes (P8-T02): spec publish/archive, Security Admin authority override,
//! confidential AML bypass decisions, chrome lifecycle, catalog execution and the merchant
//! reporting-line suspension.
//!
//! Port of the `POST` handlers of `core-back/api/internal/adminReportEngine.ts:847-2815` plus the
//! `GET /report-engine/transcript` mounted by the same router. Every route is mounted under
//! `/internal/admin/report-engine` on the admin channel with the exact TS authorities (OR
//! semantics, as `requireAuthorities`), the 24 MB report-engine JSON limit
//! (`REPORT_ENGINE_JSON_LIMIT`, chapter 2 §2) and the exact `ts_origin` line.
//!
//! | Rust handler | TS source | State |
//! | :--- | :--- | :--- |
//! | [`spec_publish`] | `:1393` | 404/409/compatibility gates ported; verification step deferred |
//! | [`spec_archive`] | `:1493` | complete |
//! | [`spec_authority_override`] | `:1586` | complete (including the 7-day AML bypass request) |
//! | [`aml_bypass_approve`] | `:1786` | complete |
//! | [`aml_bypass_reject`] | `:1857` | complete |
//! | [`catalog_execute`] | `:2017` | 404/409/403/compatibility gates ported; executor deferred |
//! | [`chrome_reconcile_defaults`] | `:2428` | complete |
//! | [`chrome_save`] | `:2468` | body shape + JSON syntax ported; chrome verifier deferred |
//! | [`chrome_archive`] | `:2587` | complete |
//! | [`chrome_set_default`] | `:2623` | complete |
//! | [`merchant_reports_suspend`] | `:2760` | complete |
//! | [`merchant_reports_resume`] | `:2792` | complete |
//! | [`transcript`] | `:847` | mounted; 501 until the released transcript artefact is committed |
//! | [`spec_verify`] | `:884` | body/zip limit ported; verification pipeline deferred |
//! | [`spec_preview`] | `:926` | body shape ported; verification + preview bundle deferred |
//! | [`spec_save`] | `:1072` | body shape + JSON syntax ported; verification + asset bundle deferred |
//!
//! # Deferred steps (never faked)
//!
//! Three released/server-side capabilities of the TS engine are not in the Rust tree yet. The
//! routes above validate their bodies and run every gate that does not need them, then answer the
//! shell's `501 NOT_IMPLEMENTED_ROUTE` from one adapter helper (`verification_unavailable` /
//! `execute_report_adapter`) so the coordinator can swap the implementation in one place:
//!
//! 1. **Authoring transcripts** (`ReportTranscriptBuilder` / `ChromeTranscriptBuilder`,
//!    `lib/reportEngineSdk/transcript/**`) are released artefacts generated from the live host
//!    catalog. Only the merchant snapshot is committed (`routes/merchant/transcript_*.md`); the
//!    admin catalogue snapshot does not exist in `backend-rs`, and the TS builder stamps
//!    `generatedAt` at request time. Never regenerating a different transcript is the parity rule
//!    (`project-design/parts/01-core-back/12-report-engine-sdk.md` §18.6), so [`transcript`]
//!    answers 501 with the missing artefact in `details`.
//! 2. **Verification** (`verifyDescriptor` / `verifyChrome`: schema, five layers, diagnostics,
//!    repair prompt, authority inference) needs the payment-gateway host catalog
//!    (`engine/reportStudio/schemaCatalog.ts`) plus the zod-equivalent report/chrome schemas. Only
//!    Layers 1-3 *rules* exist in `pg-report-engine`, and they require that catalog. [`spec_verify`],
//!    [`spec_preview`], [`spec_save`], [`spec_publish`] and [`chrome_save`] therefore stop before
//!    the verification call.
//! 3. **Read-only execution** (`PostgresReadOnlyReportExecutor` + `MockReportBundleBuilder` +
//!    asset-bundle zip extraction) is a parallel agent's `pg_report_engine::executor`/`query`
//!    module. It is not exported by the crate yet, and no zip/deflate crate is a workspace
//!    dependency (a base64 asset archive cannot be expanded in this file). [`catalog_execute`]
//!    calls [`execute_report_adapter`]; it never fabricates a bundle. [`spec_preview`] stops at
//!    verification, which needs the same missing host catalog.
//!
//! # Parity notes and deviations (DEV-076 pattern)
//!
//! - A malformed UUID path/body id answers `400 INVALID_BODY` (report/chrome routes) or the typed
//!   404, instead of the Prisma `P2023` `500 SERVER_ERROR`.
//! - `specs/:id/authority-override` reads the static host catalogues (`rolesCatalog`,
//!   `authoritiesCatalog`, `securityOverrideRoles`) copied verbatim from
//!   `engine/reportStudio/paymentGatewayHostConfig.ts`; the wildcard authority alone does not pass
//!   `canApplySecurityOverride`, exactly like `isActorAllowedByPolicy`'s caller.
//! - The audit actor is `write_support::AuditActor` (the `writeAudit` helper). The report-engine
//!   handlers call `auditBase(auditActor(request))`, which carries only the actor id and role, so
//!   `report_audit_actor` leaves `requestId`/`clientIp`/`userAgent`/`actorEmail`/`merchantId` null
//!   in the `audit_outbox` row exactly as TS does (the `audit_log` table has no such columns).
//! - `merchant-reports/:merchantId/suspend` and `/resume` keep the TS two-step shape: the upsert
//!   commits first, then a separate transaction writes the audit row.
//! - Nothing here logs a spec body, a chrome body, an asset archive or a sealed secret.

#![forbid(unsafe_code)]

use chrono::{NaiveDateTime, Utc};
use ntex::http::header::CONTENT_TYPE;
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_domain_auth::Principal;
use pg_http::limits::REPORT_ENGINE_JSON_LIMIT;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use pg_report_engine::chrome::{ChromeScope, ChromeSelectionOverride};
use pg_report_engine::{
    classify_stored_report_spec, normalize_spec, synthesize_default_inputs, Compatibility,
    ReportSpec, StoredSpecInput,
};

use crate::routes::report_host::{self, assets as host_assets, verify as host_verify};
use serde_json::{json, Map, Value};
use sqlx::Row;
use uuid::Uuid;

use super::common::{self, Query};
use super::model;
use crate::routes::write_support::{create_approval_on, write_audit_on, AuditActor};
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

// ---------------------------------------------------------------------------------------------
// Authorities and catalogues (copied verbatim from the TS handlers / host config)
// ---------------------------------------------------------------------------------------------

const TRANSCRIPT_AUTHORITIES: &[&str] = &["report:review", "report_engine:author", "gateway:write"];
const VERIFY_AUTHORITIES: &[&str] = &["report:review", "report_engine:author"];
const SPEC_AUTHOR_AUTHORITIES: &[&str] = &["report:approve", "report_engine:author"];
const PREVIEW_AUTHORITIES: &[&str] = &["report:approve", "report_engine:author", "report:review"];
const SPEC_ARCHIVE_AUTHORITIES: &[&str] =
    &["report:approve", "report_engine:author", "security:write"];
const SECURITY_OVERRIDE_AUTHORITIES: &[&str] = &["security:write"];
const AML_BYPASS_AUTHORITIES: &[&str] = &["security:write", "report:approve"];
const CHROME_WRITE_AUTHORITIES: &[&str] = &["report:approve", "security:write"];
const MERCHANT_STUDIO_AUTHORITIES: &[&str] = &["security:write"];

/// `host.rolesCatalog`.
const ROLES_CATALOG: &[&str] = &[
    "GATEWAY_ADMIN",
    "SECURITY_ADMIN",
    "FINANCE",
    "OPERATOR",
    "COMPLIANCE",
    "MLRO",
    "SUPPORT",
];

/// `host.authoritiesCatalog`.
const AUTHORITIES_CATALOG: &[&str] = &[
    "merchant:read",
    "merchant:write",
    "kyb:read",
    "compliance:read",
    "compliance:write",
    "aml:read",
    "aml:write",
    "report:review",
    "report:approve",
    "finance:read",
    "finance:write",
    "cashout:read",
    "commission:read",
    "velocity:read",
    "reconciliation:read",
    "gateway:read",
    "operator:read",
    "security:read",
    "security:write",
    "report_engine:author",
    "report_engine:run",
];

/// `host.securityOverrideRoles`.
const SECURITY_OVERRIDE_ROLES: &[&str] = &["SECURITY_ADMIN"];
/// `host.securityOverrideAuthority`.
const SECURITY_OVERRIDE_AUTHORITY: &str = "security:write";
/// `AML_BYPASS_CHECKER_ROLES`.
const AML_BYPASS_CHECKER_ROLES: &[&str] = &["MLRO", "SECURITY_ADMIN"];

/// `host.globalLimits.maxAssetZipBytes` (15 MiB).
const MAX_ASSET_ZIP_BYTES: u64 = 15 * 1024 * 1024;

const REPORT_RUN_CHECKLIST_KEYS: &[&str] = &[
    "REPORT_SCOPE_VERIFIED",
    "INPUTS_AND_PERIOD_REVIEWED",
    "CONFIDENTIALITY_ACKNOWLEDGED",
];
const PUBLISH_CHECKLIST_KEYS: &[&str] = &[
    "SPEC_VERIFIED",
    "AUTHORITIES_REVIEWED",
    "PREVIEW_REVIEWED",
    "PUBLISH_AUTHORITY_CONFIRMED",
];
const CHROME_CHECKLIST_KEYS: &[&str] = &[
    "CHROME_VERIFIED",
    "LAYOUT_PREVIEWED",
    "PUBLISH_AUTHORITY_CONFIRMED",
];
const RECONCILE_CHECKLIST_KEYS: &[&str] = &[
    "CHROME_SCOPE_VERIFIED",
    "IMPACTED_REPORTS_REVIEWED",
    "AUTHORITY_CONFIRMED",
];
const SUSPEND_CHECKLIST_KEYS: &[&str] = &[
    "MERCHANT_SCOPE_VERIFIED",
    "SUSPENSION_IMPACT_REVIEWED",
    "AUTHORITY_CONFIRMED",
];

const SPEC_PATH_PREFIX: &str = "/internal/admin/report-engine/specs/";
const CHROME_PATH_PREFIX: &str = "/internal/admin/report-engine/chrome/";
const AML_BYPASS_PATH_PREFIX: &str = "/internal/admin/report-engine/aml-bypass/";
const MERCHANT_REPORTS_PATH_PREFIX: &str = "/internal/admin/report-engine/merchant-reports/";
const CATALOG_PATH_PREFIX: &str = "/internal/admin/report-engine/catalog/";

const ORIGIN_TRANSCRIPT: &str = "core-back/api/internal/adminReportEngine.ts:847";
const ORIGIN_VERIFY: &str = "core-back/api/internal/adminReportEngine.ts:884";
const ORIGIN_PREVIEW: &str = "core-back/api/internal/adminReportEngine.ts:926";
const ORIGIN_SPEC_SAVE: &str = "core-back/api/internal/adminReportEngine.ts:1072";
const ORIGIN_PUBLISH: &str = "core-back/api/internal/adminReportEngine.ts:1393";
const ORIGIN_ARCHIVE: &str = "core-back/api/internal/adminReportEngine.ts:1493";
const ORIGIN_OVERRIDE: &str = "core-back/api/internal/adminReportEngine.ts:1586";
const ORIGIN_AML_APPROVE: &str = "core-back/api/internal/adminReportEngine.ts:1786";
const ORIGIN_AML_REJECT: &str = "core-back/api/internal/adminReportEngine.ts:1857";
const ORIGIN_EXECUTE: &str = "core-back/api/internal/adminReportEngine.ts:2017";
const ORIGIN_RECONCILE: &str = "core-back/api/internal/adminReportEngine.ts:2428";
const ORIGIN_CHROME_SAVE: &str = "core-back/api/internal/adminReportEngine.ts:2468";
const ORIGIN_CHROME_ARCHIVE: &str = "core-back/api/internal/adminReportEngine.ts:2587";
const ORIGIN_CHROME_DEFAULT: &str = "core-back/api/internal/adminReportEngine.ts:2623";
const ORIGIN_SUSPEND: &str = "core-back/api/internal/adminReportEngine.ts:2760";
const ORIGIN_RESUME: &str = "core-back/api/internal/adminReportEngine.ts:2792";

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        super::get(
            "/internal/admin/report-engine/transcript",
            ORIGIN_TRANSCRIPT,
            TRANSCRIPT_AUTHORITIES,
            transcript,
        ),
        post_route(
            "/internal/admin/report-engine/specs/verify",
            ORIGIN_VERIFY,
            VERIFY_AUTHORITIES,
            spec_verify,
        ),
        post_route(
            "/internal/admin/report-engine/specs/preview",
            ORIGIN_PREVIEW,
            PREVIEW_AUTHORITIES,
            spec_preview,
        ),
        post_route(
            "/internal/admin/report-engine/specs",
            ORIGIN_SPEC_SAVE,
            SPEC_AUTHOR_AUTHORITIES,
            spec_save,
        ),
        post_route(
            "/internal/admin/report-engine/specs/:id/publish",
            ORIGIN_PUBLISH,
            SPEC_AUTHOR_AUTHORITIES,
            spec_publish,
        ),
        post_route(
            "/internal/admin/report-engine/specs/:id/archive",
            ORIGIN_ARCHIVE,
            SPEC_ARCHIVE_AUTHORITIES,
            spec_archive,
        ),
        post_route(
            "/internal/admin/report-engine/specs/:id/authority-override",
            ORIGIN_OVERRIDE,
            SECURITY_OVERRIDE_AUTHORITIES,
            spec_authority_override,
        ),
        post_route(
            "/internal/admin/report-engine/aml-bypass/:id/approve",
            ORIGIN_AML_APPROVE,
            AML_BYPASS_AUTHORITIES,
            aml_bypass_approve,
        ),
        post_route(
            "/internal/admin/report-engine/aml-bypass/:id/reject",
            ORIGIN_AML_REJECT,
            AML_BYPASS_AUTHORITIES,
            aml_bypass_reject,
        ),
        post_route(
            "/internal/admin/report-engine/catalog/:code/execute",
            ORIGIN_EXECUTE,
            &[],
            catalog_execute,
        ),
        post_route(
            "/internal/admin/report-engine/chrome/reconcile-defaults",
            ORIGIN_RECONCILE,
            CHROME_WRITE_AUTHORITIES,
            chrome_reconcile_defaults,
        ),
        post_route(
            "/internal/admin/report-engine/chrome",
            ORIGIN_CHROME_SAVE,
            CHROME_WRITE_AUTHORITIES,
            chrome_save,
        ),
        post_route(
            "/internal/admin/report-engine/chrome/:id/archive",
            ORIGIN_CHROME_ARCHIVE,
            CHROME_WRITE_AUTHORITIES,
            chrome_archive,
        ),
        post_route(
            "/internal/admin/report-engine/chrome/:id/set-default",
            ORIGIN_CHROME_DEFAULT,
            CHROME_WRITE_AUTHORITIES,
            chrome_set_default,
        ),
        post_route(
            "/internal/admin/report-engine/merchant-reports/:merchantId/suspend",
            ORIGIN_SUSPEND,
            MERCHANT_STUDIO_AUTHORITIES,
            merchant_reports_suspend,
        ),
        post_route(
            "/internal/admin/report-engine/merchant-reports/:merchantId/resume",
            ORIGIN_RESUME,
            MERCHANT_STUDIO_AUTHORITIES,
            merchant_reports_resume,
        ),
    ]
}

/// An admin JSON write route with the report-engine 24 MB body limit.
fn post_route(
    path: &str,
    ts_origin: &str,
    authorities: &[&str],
    handler: CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new("POST", path, Channel::Admin, Authn::Session, ts_origin)
            .authorities(authorities)
            .body(BodyRule::Json {
                limit: REPORT_ENGINE_JSON_LIMIT,
            }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

/// `auditActor(request)` reduced by `auditBase`: the report-engine handlers pass only the actor id
/// and role, so `requestId`/`clientIp`/`userAgent`/`actorEmail`/`merchantId` stay null in the
/// transactional audit outbox row (the `audit_log` table has no such columns).
fn report_audit_actor(
    principal: &Principal,
    request: &HttpRequest,
) -> Result<AuditActor, ApiError> {
    let mut actor = AuditActor::from_request(Some(principal), request)?;
    actor.email = None;
    actor.merchant_id = None;
    actor.request_id = None;
    actor.client_ip = None;
    actor.user_agent = None;
    Ok(actor)
}

/// The dispatcher's future type with a chosen success status.
fn respond_status<'a, F>(
    request: &'a HttpRequest,
    status: StatusCode,
    future: F,
) -> HandlerFuture<'a>
where
    F: std::future::Future<Output = Result<Value, ApiError>> + 'a,
{
    Box::pin(async move {
        match future.await {
            Ok(value) => common::json_response(status, &value),
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

/// `201 Created` for the save routes.
fn respond_created<'a, F>(request: &'a HttpRequest, future: F) -> HandlerFuture<'a>
where
    F: std::future::Future<Output = Result<Value, ApiError>> + 'a,
{
    respond_status(request, StatusCode::CREATED, future)
}

/// A response whose status the handler chooses (`200` vs the TS `202` approve-request branch).
fn respond_dynamic<'a, F>(request: &'a HttpRequest, future: F) -> HandlerFuture<'a>
where
    F: std::future::Future<Output = Result<(StatusCode, Value), ApiError>> + 'a,
{
    Box::pin(async move {
        match future.await {
            Ok((status, value)) => common::json_response(status, &value),
            Err(error) => crate::http::error_response(request, error),
        }
    })
}

// ---------------------------------------------------------------------------------------------
// Body parsing (Express JSON parser + zod-shaped validation)
// ---------------------------------------------------------------------------------------------

/// Read the JSON body the way `express.json({limit:"24mb"})` leaves it on `request.body`.
///
/// A request whose content type is not JSON has no parsed body (`request.body` is `{}` after
/// `?? {}`), exactly like the TS handler. A top-level scalar is refused by the strict parser.
async fn read_json_body(request: &HttpRequest, payload: Payload) -> Result<Value, ApiError> {
    let content_type = request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let Some(content_type) = content_type else {
        return Ok(Value::Object(Map::new()));
    };
    if !crate::http::is_json_content_type(content_type) {
        return Ok(Value::Object(Map::new()));
    }
    let bytes = crate::http::read_payload(payload, REPORT_ENGINE_JSON_LIMIT).await?;
    if bytes.is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    let first = bytes
        .iter()
        .copied()
        .find(|byte| !byte.is_ascii_whitespace());
    if !matches!(first, Some(b'{') | Some(b'[')) {
        return Err(ApiError::malformed_json());
    }
    crate::http::parse_json_body(&bytes)
}

/// The zod issue list (`{path, code, message}`) of one body.
#[derive(Debug, Default)]
struct Issues {
    items: Vec<Value>,
}

impl Issues {
    fn at(&mut self, path: &[&str], code: &str, message: impl Into<String>) {
        self.items.push(json!({
            "path": path
                .iter()
                .map(|segment| Value::String((*segment).to_owned()))
                .collect::<Vec<_>>(),
            "code": code,
            "message": message.into(),
        }));
    }

    fn at_index(&mut self, name: &str, index: usize, code: &str, message: impl Into<String>) {
        self.items.push(json!({
            "path": [Value::String(name.to_owned()), Value::Number(index.into())],
            "code": code,
            "message": message.into(),
        }));
    }

    fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn into_error(self) -> ApiError {
        ApiError::new(400, "INVALID_BODY", "Invalid request data")
            .with_details(Value::Array(self.items))
    }
}

/// `String.prototype.length` (UTF-16 code units), which zod's `min`/`max` count.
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

fn object_of<'a>(body: &'a Value, issues: &mut Issues) -> Option<&'a Map<String, Value>> {
    match body {
        Value::Object(map) => Some(map),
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

/// `z.union([z.string(), z.record(...)])` for `specJson` (required).
fn spec_json_field(map: &Map<String, Value>, issues: &mut Issues) -> Option<Value> {
    match map.get("specJson") {
        Some(Value::String(text)) => Some(Value::String(text.clone())),
        Some(value @ Value::Object(_)) => Some((*value).clone()),
        Some(other) => {
            issues.at(
                &["specJson"],
                "invalid_union",
                format!(
                    "Invalid input: expected string or object, received {}",
                    json_type(other)
                ),
            );
            None
        }
        None => {
            issues.at(
                &["specJson"],
                "invalid_type",
                "Invalid input: expected string or object, received undefined",
            );
            None
        }
    }
}

fn optional_string(
    map: &Map<String, Value>,
    name: &str,
    max: usize,
    nullable: bool,
    issues: &mut Issues,
) -> Option<String> {
    match map.get(name) {
        None => None,
        Some(Value::Null) if nullable => None,
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            if js_len(trimmed) > max {
                issues.at(
                    &[name],
                    "too_big",
                    format!("Too big: expected string to have <={max} characters"),
                );
                return None;
            }
            Some(trimmed.to_owned())
        }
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

fn required_trimmed_string(
    map: &Map<String, Value>,
    name: &str,
    min: usize,
    max: usize,
    issues: &mut Issues,
) -> Option<String> {
    let Some(value) = map.get(name) else {
        issues.at(
            &[name],
            "invalid_type",
            "Invalid input: expected string, received undefined",
        );
        return None;
    };
    let Value::String(value) = value else {
        issues.at(
            &[name],
            "invalid_type",
            format!(
                "Invalid input: expected string, received {}",
                json_type(value)
            ),
        );
        return None;
    };
    let trimmed = value.trim();
    let length = js_len(trimmed);
    if length < min {
        issues.at(
            &[name],
            "too_small",
            format!("Too small: expected string to have >={min} characters"),
        );
        return None;
    }
    if length > max {
        issues.at(
            &[name],
            "too_big",
            format!("Too big: expected string to have <={max} characters"),
        );
        return None;
    }
    Some(trimmed.to_owned())
}

fn optional_bool(map: &Map<String, Value>, name: &str, issues: &mut Issues) -> Option<bool> {
    match map.get(name) {
        None => None,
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

/// `z.array(z.string().max(item_max)).max(max_items)` when present.
fn optional_string_array(
    map: &Map<String, Value>,
    name: &str,
    max_items: usize,
    item_max: Option<usize>,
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
    let mut output = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        match item {
            Value::String(text) => {
                if let Some(max) = item_max {
                    if js_len(text) > max {
                        issues.at_index(
                            name,
                            index,
                            "too_big",
                            format!("Too big: expected string to have <={max} characters"),
                        );
                        continue;
                    }
                }
                output.push(text.clone());
            }
            other => issues.at_index(
                name,
                index,
                "invalid_type",
                format!(
                    "Invalid input: expected string, received {}",
                    json_type(other)
                ),
            ),
        }
    }
    Some(output)
}

/// `z.record(z.string(), z.unknown())` when present.
fn optional_object_field<'a>(
    map: &'a Map<String, Value>,
    name: &str,
    issues: &mut Issues,
) -> Option<&'a Value> {
    match map.get(name) {
        None => None,
        Some(value @ Value::Object(_)) => Some(value),
        Some(other) => {
            issues.at(
                &[name],
                "invalid_type",
                format!(
                    "Invalid input: expected record, received {}",
                    json_type(other)
                ),
            );
            None
        }
    }
}

/// Filter a parsed checklist against the action's allow-list (`never authorization`).
fn allowed_checklist(checklist: Vec<String>, allowed: &[&str]) -> Vec<String> {
    checklist
        .into_iter()
        .filter(|entry| allowed.contains(&entry.as_str()))
        .collect()
}

/// The decoded size of a Node `Buffer.from(value, "base64")` without materialising the bytes.
///
/// Node ignores characters outside the base64 alphabet and tolerates missing padding, so the size
/// is the decoded byte length of the complete 4-character groups plus the 2/3-character tail. A
/// dangling single character decodes to nothing.
fn base64_decoded_len(value: &str) -> u64 {
    let mut alphabet: u64 = 0;
    for byte in value.bytes() {
        if matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/') {
            alphabet = alphabet.saturating_add(1);
        }
    }
    let groups = alphabet / 4;
    let tail = match alphabet % 4 {
        2 => 1,
        3 => 2,
        _ => 0,
    };
    groups.saturating_mul(3).saturating_add(tail)
}

/// `decodeZip`: the 15 MiB archive limit before any extraction.
fn assert_asset_zip_size(zip_base64: Option<&str>) -> Result<(), ApiError> {
    let Some(zip_base64) = zip_base64 else {
        return Ok(());
    };
    let actual = base64_decoded_len(zip_base64);
    if actual > MAX_ASSET_ZIP_BYTES {
        return Err(ApiError::new(
            413,
            "REPORT_ASSET_ZIP_TOO_LARGE",
            "The asset archive exceeds the maximum size",
        )
        .with_details(json!({
            "maxBytes": MAX_ASSET_ZIP_BYTES,
            "actualBytes": actual,
        })));
    }
    Ok(())
}

/// `chromeOverrideSchema`: the runtime chrome selection body.
///
/// The individual fields are read by the deferred executor/adapter wiring; today only the
/// validation and the tests read them.
#[allow(dead_code)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ChromeOverride {
    header_mode: Option<String>,
    header_chrome_code: Option<String>,
    footer_mode: Option<String>,
    footer_chrome_code: Option<String>,
}

const CHROME_MODES: &[&str] = &[
    "GLOBAL_DEFAULT",
    "SPECIFIC_CHROME_CODE",
    "INLINE_SPEC",
    "NONE",
];

fn chrome_override_field(map: &Map<String, Value>, issues: &mut Issues) -> Option<ChromeOverride> {
    let header_mode = enum_field(map, "headerMode", CHROME_MODES, None, issues);
    let header_chrome_code = optional_string(map, "headerChromeCode", 64, true, issues);
    let footer_mode = enum_field(map, "footerMode", CHROME_MODES, None, issues);
    let footer_chrome_code = optional_string(map, "footerChromeCode", 64, true, issues);
    if header_mode.as_deref() == Some("SPECIFIC_CHROME_CODE")
        && header_chrome_code.as_deref().unwrap_or_default().is_empty()
    {
        issues.at(
            &["headerChromeCode"],
            "custom",
            "headerChromeCode is required when headerMode is SPECIFIC_CHROME_CODE",
        );
    }
    if footer_mode.as_deref() == Some("SPECIFIC_CHROME_CODE")
        && footer_chrome_code.as_deref().unwrap_or_default().is_empty()
    {
        issues.at(
            &["footerChromeCode"],
            "custom",
            "footerChromeCode is required when footerMode is SPECIFIC_CHROME_CODE",
        );
    }
    Some(ChromeOverride {
        header_mode,
        header_chrome_code,
        footer_mode,
        footer_chrome_code,
    })
}

// ---------------------------------------------------------------------------------------------
// Compatibility errors, chrome registry helpers
// ---------------------------------------------------------------------------------------------

/// `compatibilityApiError("REPORT", …)`.
fn report_compatibility_error(
    id: Uuid,
    compatibility: &pg_report_engine::ReportCompatibility,
) -> ApiError {
    let needs_migration = compatibility.status == Compatibility::NeedsMigration;
    let status = if needs_migration { 409 } else { 422 };
    let code = if needs_migration {
        "REPORT_NEEDS_MIGRATION"
    } else {
        "REPORT_SPEC_INVALID"
    };
    ApiError::new(status, code, compatibility.message.clone()).with_details(json!({
        "id": id,
        "subject": "REPORT",
        "compatibility": model::report_compatibility_json(compatibility),
        "promptAvailable": compatibility.prompt_available,
    }))
}

/// `compatibilityApiError("CHROME", …)`.
fn chrome_compatibility_error(id: Uuid, compatibility: &model::ChromeCompatibility) -> ApiError {
    let needs_migration = compatibility.status == "NEEDS_MIGRATION";
    let status = if needs_migration { 409 } else { 422 };
    let code = if needs_migration {
        "REPORT_CHROME_NEEDS_MIGRATION"
    } else {
        "REPORT_CHROME_SPEC_INVALID"
    };
    ApiError::new(status, code, compatibility.message.clone()).with_details(json!({
        "id": id,
        "subject": "CHROME",
        "compatibility": compatibility.to_json(),
        "promptAvailable": compatibility.prompt_available,
    }))
}

/// Load one chrome row or the TS `404 REPORT_CHROME_SPEC_NOT_FOUND`.
async fn load_chrome(state: &AppState, id: Uuid) -> Result<model::ChromeRow, ApiError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM report_chrome_specs WHERE id = $1",
        model::CHROME_COLUMNS
    )))
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(super::database)?;
    let Some(row) = row else {
        return Err(ApiError::new(
            404,
            "REPORT_CHROME_SPEC_NOT_FOUND",
            "The chrome spec does not exist",
        ));
    };
    super::decode(model::ChromeRow::from_row(&row))
}

/// One revoked chrome default (`reconcileReportChromeDefaults`).
struct RevokedDefault {
    value: Value,
    subject: &'static str,
}

/// `reconcileReportChromeDefaults()`: one transaction over both default tables.
async fn reconcile_defaults(state: &AppState) -> Result<Vec<RevokedDefault>, ApiError> {
    let mut tx = state.pools.main.begin().await.map_err(super::database)?;
    let mut revoked = Vec::new();
    let now = Utc::now();

    let platform = sqlx::query(
        "SELECT id, code, spec_json, engine_version, spec_schema_version \
           FROM report_chrome_specs WHERE is_default_global = true",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(super::database)?;
    for row in &platform {
        let id: Uuid = super::decode(row.try_get("id"))?;
        let code: String = super::decode(row.try_get("code"))?;
        let spec_json: Value = super::decode(row.try_get("spec_json"))?;
        let engine_version: String = super::decode(row.try_get("engine_version"))?;
        let spec_schema_version: String = super::decode(row.try_get("spec_schema_version"))?;
        let compatibility = model::classify_chrome(
            &spec_json,
            Some(engine_version.as_str()),
            Some(spec_schema_version.as_str()),
        );
        if !default_needs_revocation(compatibility.status) {
            continue;
        }
        let reason = compatibility
            .reason_code
            .map_or_else(|| compatibility.status.to_owned(), str::to_owned);
        sqlx::query(
            "UPDATE report_chrome_specs \
                SET is_default_global = false, default_revoked_at = $2, \
                    default_revoked_reason = $3, updated_at = $2 \
              WHERE id = $1",
        )
        .bind(id)
        .bind(now)
        .bind(reason.as_str())
        .execute(&mut *tx)
        .await
        .map_err(super::database)?;
        revoked.push(RevokedDefault {
            value: json!({
                "subject": "PLATFORM",
                "id": id,
                "code": code,
                "reason": reason,
            }),
            subject: "PLATFORM",
        });
    }

    let merchant = sqlx::query(
        "SELECT id, merchant_id, code, spec_json, engine_version, spec_schema_version \
           FROM merchant_report_chrome_specs WHERE is_default_for_merchant = true",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(super::database)?;
    for row in &merchant {
        let id: Uuid = super::decode(row.try_get("id"))?;
        let merchant_id: Uuid = super::decode(row.try_get("merchant_id"))?;
        let code: String = super::decode(row.try_get("code"))?;
        let spec_json: Value = super::decode(row.try_get("spec_json"))?;
        let engine_version: String = super::decode(row.try_get("engine_version"))?;
        let spec_schema_version: String = super::decode(row.try_get("spec_schema_version"))?;
        let compatibility = model::classify_chrome(
            &spec_json,
            Some(engine_version.as_str()),
            Some(spec_schema_version.as_str()),
        );
        if !default_needs_revocation(compatibility.status) {
            continue;
        }
        let reason = compatibility
            .reason_code
            .map_or_else(|| compatibility.status.to_owned(), str::to_owned);
        sqlx::query(
            "UPDATE merchant_report_chrome_specs \
                SET is_default_for_merchant = false, default_revoked_at = $2, \
                    default_revoked_reason = $3, updated_at = $2 \
              WHERE id = $1",
        )
        .bind(id)
        .bind(now)
        .bind(reason.as_str())
        .execute(&mut *tx)
        .await
        .map_err(super::database)?;
        revoked.push(RevokedDefault {
            value: json!({
                "subject": "MERCHANT",
                "id": id,
                "code": code,
                "merchantId": merchant_id,
                "reason": reason,
            }),
            subject: "MERCHANT",
        });
    }

    tx.commit().await.map_err(super::database)?;
    Ok(revoked)
}

// ---------------------------------------------------------------------------------------------
// Execution / verification adapters (never fabricate a result)
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Transcript
// ---------------------------------------------------------------------------------------------

/// `GET /report-engine/transcript`.
///
/// The two admin transcripts are released artefacts generated from the staff host catalogue and
/// committed beside this module (`transcript_admin.md`, `transcript_chrome_admin.md`) with the
/// `generatedAt` placeholder `1970-01-01T00:00:00.000Z`, exactly like the merchant artefacts. The
/// route stamps the request time; it never regenerates a different text.
///
/// The TS builder also accepts `domains`, `models` and `brief` filters. A filtered transcript would
/// have to be rebuilt from the live catalogue, so a filtered request is refused rather than answered
/// with an unfiltered document (`400 REPORT_TRANSCRIPT_FILTER_UNSUPPORTED`, DEV-093).
pub fn transcript<'a>(
    _state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, TRANSCRIPT_AUTHORITIES)?;
        let query = Query::parse(request.query_string());
        let kind = query.get("kind").unwrap_or("REPORT").to_ascii_uppercase();
        let filtered = ["domains", "models", "brief"]
            .iter()
            .any(|key| query.get(key).is_some_and(|value| !value.trim().is_empty()));
        if filtered {
            return Err(ApiError::new(
                400,
                "REPORT_TRANSCRIPT_FILTER_UNSUPPORTED",
                "Filtered authoring transcripts are not available in the Rust port; request the full transcript",
            )
            .with_details(json!({
                "supported": ["kind=REPORT", "kind=CHROME"],
                "missing": "the live catalogue transcript builder",
            })));
        }
        if kind == "CHROME" {
            Ok(json!({
                "filename": format!("chrome-engine-ai-transcript-v{}.md", report_host::REPORT_CHROME_TRANSCRIPT_VERSION),
                "contentType": "text/markdown",
                "markdown": report_host::chrome_transcript_markdown(),
                "specVersion": pg_report_engine::REPORT_CHROME_SPEC_VERSION,
                "engineVersion": pg_report_engine::REPORT_ENGINE_VERSION,
                "transcriptVersion": pg_report_engine::REPORT_CHROME_TRANSCRIPT_VERSION,
            }))
        } else {
            Ok(json!({
                "filename": format!("report-engine-ai-transcript-v{}.md", report_host::REPORT_TRANSCRIPT_VERSION),
                "contentType": "text/markdown",
                "markdown": report_host::transcript_markdown(),
                "specVersion": pg_report_engine::REPORT_SPEC_VERSION,
                "engineVersion": pg_report_engine::REPORT_ENGINE_VERSION,
                "transcriptVersion": report_host::REPORT_TRANSCRIPT_VERSION,
            }))
        }
    })
}

// ---------------------------------------------------------------------------------------------
// Spec verification / preview / save
// ---------------------------------------------------------------------------------------------

/// `verifyBodySchema`.
#[derive(Debug)]
struct VerifyBody {
    spec_json: Value,
    assets_zip_base64: Option<String>,
}

fn parse_verify_body(body: &Value) -> Result<VerifyBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_of(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(map, &["specJson", "assetsZipBase64"], &mut issues);
    let spec_json = spec_json_field(map, &mut issues);
    let assets_zip_base64 = optional_string(map, "assetsZipBase64", usize::MAX, false, &mut issues);
    if !issues.is_empty() {
        return Err(issues.into_error());
    }
    let Some(spec_json) = spec_json else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    Ok(VerifyBody {
        spec_json,
        assets_zip_base64,
    })
}

/// `POST /report-engine/specs/verify`.
pub fn spec_verify<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, VERIFY_AUTHORITIES)?;
        let body = parse_verify_body(&read_json_body(request, payload).await?)?;
        assert_asset_zip_size(body.assets_zip_base64.as_deref())?;
        let archive = report_host::decode_asset_archive(body.assets_zip_base64.as_deref())?;
        let extraction = report_host::extract_archive(archive.as_deref(), false);
        if extraction.has_errors() {
            return Ok(json!({
                "valid": false,
                "specVersion": null,
                "layers": [],
                "authorityInference": null,
                "verifiedAssets": [],
                "diagnostics": host_assets::diagnostics_json(&extraction.diagnostics),
            }));
        }
        let chrome_state = report_host::load_staff_chrome_state(state).await?;
        let codes: Vec<&str> = chrome_state
            .entries
            .iter()
            .map(|entry| entry.code())
            .collect();
        let raw_spec_json = match &body.spec_json {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        Ok(
            host_verify::verify_descriptor(&raw_spec_json, &extraction.files, Some(&codes), true)
                .await,
        )
    })
}

/// `previewBodySchema` and `POST /report-engine/specs/preview`.
#[derive(Debug)]
struct PreviewBody {
    spec_json: Value,
    assets_zip_base64: Option<String>,
    inputs: Option<Value>,
    locale: Option<String>,
    mode: String,
}

fn parse_preview_body(body: &Value) -> Result<PreviewBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_of(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(
        map,
        &["specJson", "assetsZipBase64", "inputs", "locale", "mode"],
        &mut issues,
    );
    let spec_json = spec_json_field(map, &mut issues);
    let assets_zip_base64 = optional_string(map, "assetsZipBase64", usize::MAX, false, &mut issues);
    let inputs = optional_object_field(map, "inputs", &mut issues).cloned();
    let locale = optional_string(map, "locale", 16, false, &mut issues);
    let mode =
        enum_field(map, "mode", &["MOCK", "LIVE"], Some("MOCK"), &mut issues).unwrap_or_default();
    if !issues.is_empty() {
        return Err(issues.into_error());
    }
    let Some(spec_json) = spec_json else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    Ok(PreviewBody {
        spec_json,
        assets_zip_base64,
        inputs,
        locale,
        mode,
    })
}

/// `previewAccessDecision`: a LIVE draft preview obeys the policy a published report would get.
fn preview_access_allowed(
    inference: &pg_report_engine::AuthorityInference,
    principal: &Principal,
) -> bool {
    let mode = match inference.effective_access_policy.mode {
        pg_report_engine::AuthorityMode::InferredStrict => "INFERRED_STRICT",
        pg_report_engine::AuthorityMode::SecurityAdminOverride => "SECURITY_ADMIN_OVERRIDE",
    };
    let actor = model::Actor {
        role: principal.role.as_deref().unwrap_or_default(),
        authorities: &principal.authorities,
    };
    model::actor_allowed(
        mode,
        &inference.inferred_natural_roles,
        &inference.inferred_required_authorities,
        &[],
        &[],
        actor,
    )
}

/// `POST /report-engine/specs/preview`: a read-only draft preview, nothing is persisted.
pub fn spec_preview<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, PREVIEW_AUTHORITIES)?;
        let body = parse_preview_body(&read_json_body(request, payload).await?)?;
        let parsed = match &body.spec_json {
            Value::String(text) => serde_json::from_str::<Value>(text).map_err(|error| {
                ApiError::new(
                    400,
                    "SCHEMA_VALIDATION_ERROR",
                    "The report spec is not valid",
                )
                .with_details(json!({ "reason": error.to_string() }))
            })?,
            other => other.clone(),
        };
        let spec: ReportSpec =
            serde_json::from_value(normalize_spec(parsed.clone())).map_err(|error| {
                ApiError::new(
                    400,
                    "SCHEMA_VALIDATION_ERROR",
                    "The report spec is not valid",
                )
                .with_details(json!({ "reason": error.to_string() }))
            })?;
        assert_asset_zip_size(body.assets_zip_base64.as_deref())?;
        let archive = report_host::decode_asset_archive(body.assets_zip_base64.as_deref())?;
        let extraction = report_host::extract_archive(archive.as_deref(), false);
        if extraction.has_errors() {
            return Err(ApiError::new(
                400,
                "REPORT_ASSET_BUNDLE_INVALID",
                "The asset archive is invalid",
            )
            .with_details(
                json!({ "diagnostics": host_assets::diagnostics_json(&extraction.diagnostics) }),
            ));
        }
        let chrome_state = report_host::load_staff_chrome_state(state).await?;
        let codes: Vec<&str> = chrome_state
            .entries
            .iter()
            .map(|entry| entry.code())
            .collect();
        let raw_spec_json = match &body.spec_json {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        let verification =
            host_verify::verify_descriptor(&raw_spec_json, &extraction.files, Some(&codes), true)
                .await;
        if !host_verify::is_valid(&verification) {
            return Err(ApiError::new(
                400,
                "REPORT_SPEC_VERIFICATION_FAILED",
                "The report spec failed verification",
            )
            .with_details(json!({ "verification": verification })));
        }
        let draft_compatibility = classify_stored_report_spec(StoredSpecInput {
            spec_json: &parsed,
            stored_engine_version: Some(pg_report_engine::REPORT_ENGINE_VERSION),
            stored_spec_version: Some(pg_report_engine::REPORT_SPEC_VERSION),
        });
        let incompatible = if draft_compatibility.status == Compatibility::Compatible {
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
            &chrome_state,
            ChromeScope::Platform,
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
        let inputs = body.inputs.clone().unwrap_or_else(|| {
            let synthesized =
                synthesize_default_inputs(&spec, pg_report_engine::time::now_epoch_ms());
            Value::Object(synthesized)
        });
        let inputs = inputs.as_object().cloned().unwrap_or_default();
        let actor = report_host::report_actor(principal);
        let mut chrome_variables = pg_report_engine::transform::TextMap::new();
        if let Some(locale) = body.locale.as_deref() {
            // `selectedLocale` is the chrome variable the TS preview fills from the request.
            chrome_variables.insert("selectedLocale".to_owned(), locale.to_owned());
        }
        let params = report_host::ExecuteParams {
            spec: &spec,
            inputs: &inputs,
            actor: &actor,
            chrome: &chrome_state,
            chrome_override: None,
            chrome_scope: ChromeScope::Platform,
            merchant_id: None,
            merchant_scope: None,
            asset_bundle_id: None,
            provided_files: extraction.files,
            allow_confidential_aml_bypass: false,
            chrome_variables,
            merchant_response: false,
            chrome_fallback_used: false,
        };
        if body.mode == "MOCK" {
            // A MOCK preview reads no stored data: authoring authority is enough and no audit row
            // is written for a read that did not happen.
            let (bundle, _) = report_host::preview_bundle(state, &params).await?;
            return Ok(json!({
                "verification": verification,
                "bundle": bundle,
                "mode": "MOCK",
            }));
        }
        let inference = verification
            .get("authorityInference")
            .cloned()
            .and_then(|value| {
                serde_json::from_value::<pg_report_engine::AuthorityInference>(value).ok()
            });
        let allowed = inference
            .as_ref()
            .is_some_and(|inference| preview_access_allowed(inference, principal));
        if !allowed {
            return Err(ApiError::new(
                403,
                "REPORT_ACCESS_DENIED",
                "You are not authorized to read the data this draft queries",
            )
            .with_details(json!({
                "queriedModels": inference.as_ref().map(|inference| inference.queried_models.clone()),
                "requiredAuthorities": inference.as_ref().map(|inference| inference.inferred_required_authorities.clone()),
            })));
        }
        let bundle = report_host::execute_report(state, &params).await?;
        let spec_sha256 = pg_report_engine::spec_hash(&parsed);
        let actor_audit = report_audit_actor(principal, request)?;
        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        write_audit_on(
            &mut tx,
            &actor_audit,
            state.pools.audit.is_some(),
            "REPORT_SPEC_PREVIEW_EXECUTED",
            "REPORT_SPEC_DRAFT",
            &spec_sha256,
            Value::Null,
            json!({
                "code": spec.report.as_ref().map(|report| report.code.clone()),
                "version": spec.report.as_ref().and_then(|report| report.version),
                "specSha256": spec_sha256,
                "queriedModels": inference.as_ref().map(|inference| inference.queried_models.clone()),
                "rowCountTotal": bundle.get("rowCountTotal").cloned().unwrap_or(Value::from(0)),
                "durationMs": bundle.get("durationMs").cloned().unwrap_or(Value::from(0)),
            }),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;
        Ok(json!({
            "verification": verification,
            "bundle": bundle,
            "mode": "LIVE",
        }))
    })
}

/// `specBodySchema`.
#[derive(Debug)]
struct SpecSaveBody {
    spec_json: Value,
    assets_zip_base64: Option<String>,
    publish: bool,
    checklist: Vec<String>,
}

fn parse_spec_save_body(body: &Value) -> Result<SpecSaveBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_of(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(
        map,
        &["specJson", "assetsZipBase64", "publish", "checklist"],
        &mut issues,
    );
    let spec_json = spec_json_field(map, &mut issues);
    let assets_zip_base64 = optional_string(map, "assetsZipBase64", usize::MAX, false, &mut issues);
    let publish = optional_bool(map, "publish", &mut issues).unwrap_or(false);
    let checklist =
        optional_string_array(map, "checklist", 10, Some(64), &mut issues).unwrap_or_default();
    if !issues.is_empty() {
        return Err(issues.into_error());
    }
    let Some(spec_json) = spec_json else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    Ok(SpecSaveBody {
        spec_json,
        assets_zip_base64,
        publish,
        checklist: allowed_checklist(checklist, PUBLISH_CHECKLIST_KEYS),
    })
}

/// `POST /report-engine/specs`: persist a verified draft, optionally publish it.
pub fn spec_save<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond_created(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, SPEC_AUTHOR_AUTHORITIES)?;
        let body = parse_spec_save_body(&read_json_body(request, payload).await?)?;
        let parsed = match &body.spec_json {
            Value::String(text) => serde_json::from_str::<Value>(text).map_err(|_| {
                ApiError::new(400, "INVALID_JSON_SYNTAX", "The spec is not valid JSON")
            })?,
            other => other.clone(),
        };
        let spec: ReportSpec =
            serde_json::from_value(normalize_spec(parsed.clone())).map_err(|error| {
                ApiError::new(
                    400,
                    "SCHEMA_VALIDATION_ERROR",
                    "The spec does not match the required schema",
                )
                .with_details(json!({ "reason": error.to_string() }))
            })?;
        assert_asset_zip_size(body.assets_zip_base64.as_deref())?;
        let archive = report_host::decode_asset_archive(body.assets_zip_base64.as_deref())?;
        let extraction = report_host::extract_archive(archive.as_deref(), false);
        if extraction.has_errors() {
            return Err(ApiError::new(
                400,
                "REPORT_ASSET_BUNDLE_INVALID",
                "The asset archive is invalid",
            )
            .with_details(
                json!({ "diagnostics": host_assets::diagnostics_json(&extraction.diagnostics) }),
            ));
        }
        let chrome_state = report_host::load_staff_chrome_state(state).await?;
        let codes: Vec<&str> = chrome_state
            .entries
            .iter()
            .map(|entry| entry.code())
            .collect();
        let raw_spec_json = match &body.spec_json {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        let verification =
            host_verify::verify_descriptor(&raw_spec_json, &extraction.files, Some(&codes), true)
                .await;
        if !host_verify::is_valid(&verification) {
            return Err(ApiError::new(
                400,
                "REPORT_SPEC_VERIFICATION_FAILED",
                "The report spec failed verification",
            )
            .with_details(json!({ "verification": verification })));
        }
        let actor = report_audit_actor(principal, request)?;
        let staged = report_host::stage_staff_assets(
            state,
            actor.id,
            archive.as_deref(),
            &spec.required_assets(),
        )
        .await?;
        let inference = verification
            .get("authorityInference")
            .cloned()
            .and_then(|value| {
                serde_json::from_value::<pg_report_engine::AuthorityInference>(value).ok()
            });
        let publish = body.publish;
        let now = Utc::now();
        let code = spec
            .report
            .as_ref()
            .map(|report| report.code.clone())
            .unwrap_or_default();
        let requested_version = i64::from(
            spec.report
                .as_ref()
                .and_then(|report| report.version)
                .unwrap_or(1),
        );
        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        let previous: Option<i64> = sqlx::query_scalar(
            "SELECT MAX(version)::bigint FROM report_definition_specs WHERE code = $1",
        )
        .bind(code.as_str())
        .fetch_one(&mut *tx)
        .await
        .map_err(super::database)?;
        let version = requested_version.max(previous.unwrap_or(0) + 1);
        let mut persisted = parsed.clone();
        if let Some(report) = persisted.get_mut("report").and_then(Value::as_object_mut) {
            report.insert("version".to_owned(), json!(version));
        }
        let spec_sha256 = pg_report_engine::spec_hash(&persisted);
        if publish {
            sqlx::query(
                "UPDATE report_definition_specs SET is_latest_published = false, updated_at = $2 \
                  WHERE code = $1 AND is_latest_published = true",
            )
            .bind(code.as_str())
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(super::database)?;
        }
        let row = sqlx::query(
            "INSERT INTO report_definition_specs \
                (id, code, version, category, audience_scope, status, is_latest_published, \
                 supported_locales, default_locale, engine_version, spec_schema_version, \
                 authoring_transcript_version, spec_json, spec_sha256, verification_report_json, \
                 asset_bundle_id, authority_mode, inferred_roles, inferred_authorities, \
                 conflict_status, requires_confidential_aml, created_by_user_id, \
                 published_by_user_id, published_at, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5::\"ReportAudienceScope\", $6::\"ReportSpecStatus\", $7, \
                     $8::text[], $9, $10, $11, $12, $13::jsonb, $14, $15::jsonb, $16::uuid, \
                     $17::\"ReportAuthorityMode\", $18::text[], $19::text[], $20, $21, $22, \
                     $23::uuid, $24, $25, $25) \
             RETURNING id, code, version, status::text AS status",
        )
        .bind(pg_types::new_v7())
        .bind(code.as_str())
        .bind(i32::try_from(version).unwrap_or(i32::MAX))
        .bind(
            spec.report
                .as_ref()
                .and_then(|report| report.category.clone())
                .unwrap_or_default(),
        )
        .bind(
            spec.report
                .as_ref()
                .map_or("BACKOFFICE_INTERNAL", |report| {
                    report.audience_scope.as_wire()
                }),
        )
        .bind(if publish { "PUBLISHED" } else { "VERIFIED" })
        .bind(publish)
        .bind(
            crate::routes::merchant::report_writes::locales_of(&spec)
                .keys()
                .cloned()
                .collect::<Vec<String>>(),
        )
        .bind(crate::routes::merchant::report_writes::default_locale_of(
            &parsed,
        ))
        .bind(pg_report_engine::REPORT_ENGINE_VERSION)
        .bind(pg_report_engine::REPORT_SPEC_VERSION)
        .bind(report_host::REPORT_TRANSCRIPT_VERSION)
        .bind(&persisted)
        .bind(spec_sha256.as_str())
        .bind(&verification)
        .bind(staged.asset_bundle_id)
        .bind(inference.as_ref().map_or("INFERRED_STRICT", |inference| {
            match inference.effective_access_policy.mode {
                pg_report_engine::AuthorityMode::InferredStrict => "INFERRED_STRICT",
                pg_report_engine::AuthorityMode::SecurityAdminOverride => "SECURITY_ADMIN_OVERRIDE",
            }
        }))
        .bind(
            inference
                .as_ref()
                .map(|inference| inference.inferred_natural_roles.clone())
                .unwrap_or_default(),
        )
        .bind(
            inference
                .as_ref()
                .map(|inference| inference.inferred_required_authorities.clone())
                .unwrap_or_default(),
        )
        .bind(inference.as_ref().map_or("NONE".to_owned(), |inference| {
            inference.conflict_status.as_str().to_owned()
        }))
        .bind(
            inference
                .as_ref()
                .is_some_and(|inference| inference.requires_confidential_aml_access),
        )
        .bind(actor.id)
        .bind(if publish { Some(actor.id) } else { None })
        .bind(if publish { Some(now) } else { None })
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(super::database)?;
        let id: Uuid = super::decode(row.try_get("id"))?;
        let status: String = super::decode(row.try_get("status"))?;
        write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            if publish {
                "REPORT_SPEC_PUBLISHED"
            } else {
                "REPORT_SPEC_VERIFIED"
            },
            "REPORT_SPEC",
            &id.to_string(),
            Value::Null,
            json!({
                "code": code,
                "version": version,
                "status": status,
                "specSha256": spec_sha256,
                "assetBundleId": staged.asset_bundle_id,
                "checklist": body.checklist,
            }),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;
        Ok(json!({
            "id": id,
            "code": code,
            "version": version,
            "status": status,
            "verification": verification,
        }))
    })
}

// ---------------------------------------------------------------------------------------------
// Spec publish / archive
// ---------------------------------------------------------------------------------------------

/// A publish/archive body (`{ checklist?: string[] }`).
fn parse_checklist_only_body(body: &Value, allowed: &[&str]) -> Result<Vec<String>, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_of(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(map, &["checklist"], &mut issues);
    let checklist =
        optional_string_array(map, "checklist", 10, Some(64), &mut issues).unwrap_or_default();
    if !issues.is_empty() {
        return Err(issues.into_error());
    }
    Ok(allowed_checklist(checklist, allowed))
}

/// `POST /report-engine/specs/:id/publish`: publish an existing VERIFIED version.
pub fn spec_publish<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, SPEC_AUTHOR_AUTHORITIES)?;
        let checklist = parse_checklist_only_body(
            &read_json_body(request, payload).await?,
            PUBLISH_CHECKLIST_KEYS,
        )?;
        let id = super::path_param(request.path(), SPEC_PATH_PREFIX)?;
        let existing = super::load_report(state, id).await?;
        if existing.status != "VERIFIED" {
            return Err(ApiError::new(
                409,
                "REPORT_SPEC_NOT_VERIFIED",
                "Only a VERIFIED report version can be published",
            )
            .with_details(json!({ "status": existing.status })));
        }
        let compatibility = existing.compatibility();
        if compatibility.status != Compatibility::Compatible {
            return Err(report_compatibility_error(existing.id, &compatibility));
        }
        let _spec: ReportSpec = serde_json::from_value(normalize_spec(existing.spec_json.clone()))
            .map_err(|_| report_compatibility_error(existing.id, &compatibility))?;
        let files = match existing.asset_bundle_id {
            Some(bundle_id) => host_assets::load_bundle_files(state, bundle_id, None).await?,
            None => std::collections::BTreeMap::new(),
        };
        let chrome_state = report_host::load_staff_chrome_state(state).await?;
        let codes: Vec<&str> = chrome_state
            .entries
            .iter()
            .map(|entry| entry.code())
            .collect();
        let verification = host_verify::verify_descriptor(
            &existing.spec_json.to_string(),
            &files,
            Some(&codes),
            true,
        )
        .await;
        if !host_verify::is_valid(&verification) {
            return Err(ApiError::new(
                400,
                "REPORT_SPEC_VERIFICATION_FAILED",
                "The report spec no longer passes verification",
            )
            .with_details(json!({ "verification": verification })));
        }
        let actor = report_audit_actor(principal, request)?;
        let now = Utc::now();
        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        let newer = sqlx::query(
            "SELECT id, version FROM report_definition_specs \
              WHERE code = $1 AND status::text = 'PUBLISHED' AND version > $2 \
              ORDER BY version DESC LIMIT 1",
        )
        .bind(existing.code.as_str())
        .bind(existing.version)
        .fetch_optional(&mut *tx)
        .await
        .map_err(super::database)?;
        if let Some(newer) = newer {
            return Err(ApiError::new(
                409,
                "REPORT_SPEC_NEWER_VERSION_PUBLISHED",
                "A newer version of this report is already published",
            )
            .with_details(json!({
                "publishedVersion": super::decode(newer.try_get::<i32, _>("version"))?,
            })));
        }
        let previous_latest = sqlx::query(
            "SELECT id, version FROM report_definition_specs \
              WHERE code = $1 AND is_latest_published = true AND id <> $2 \
              ORDER BY version DESC LIMIT 1",
        )
        .bind(existing.code.as_str())
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(super::database)?;
        let previous_latest_id: Option<Uuid> = previous_latest
            .as_ref()
            .and_then(|row| row.try_get("id").ok());
        let previous_latest_version: Option<i32> = previous_latest
            .as_ref()
            .and_then(|row| row.try_get("version").ok());
        sqlx::query(
            "UPDATE report_definition_specs SET is_latest_published = false, updated_at = $3 \
              WHERE code = $1 AND is_latest_published = true AND id <> $2",
        )
        .bind(existing.code.as_str())
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(super::database)?;
        let claimed = sqlx::query(
            "UPDATE report_definition_specs \
                SET status = 'PUBLISHED'::\"ReportSpecStatus\", is_latest_published = true, \
                    published_by_user_id = $2, published_at = $3, \
                    verification_report_json = $4::jsonb, updated_at = $3 \
              WHERE id = $1 AND status::text = 'VERIFIED'",
        )
        .bind(id)
        .bind(actor.id)
        .bind(now)
        .bind(&verification)
        .execute(&mut *tx)
        .await
        .map_err(super::database)?;
        if claimed.rows_affected() != 1 {
            return Err(ApiError::new(
                409,
                "REPORT_SPEC_NOT_VERIFIED",
                "Only a VERIFIED report version can be published",
            ));
        }
        write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "REPORT_SPEC_PUBLISHED",
            "REPORT_SPEC",
            &id.to_string(),
            json!({
                "status": "VERIFIED",
                "isLatestPublished": existing.is_latest_published,
            }),
            json!({
                "code": existing.code,
                "version": existing.version,
                "status": "PUBLISHED",
                "isLatestPublished": true,
                "specSha256": existing.spec_sha256,
                "authorityMode": existing.authority_mode,
                "previousLatestSpecId": previous_latest_id,
                "previousLatestVersion": previous_latest_version,
                "checklist": checklist,
            }),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;
        Ok(json!({
            "id": id,
            "code": existing.code,
            "version": existing.version,
            "status": "PUBLISHED",
            "verification": verification,
        }))
    })
}

/// `POST /report-engine/specs/:id/archive`: archive a version and promote the previous published
/// compatible one so the report stays runnable.
pub fn spec_archive<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, SPEC_ARCHIVE_AUTHORITIES)?;
        let id = super::path_param(request.path(), SPEC_PATH_PREFIX)?;
        let existing = super::load_report(state, id).await?;
        if existing.status == "ARCHIVED" {
            return Ok(json!({
                "id": id,
                "status": "ARCHIVED",
                "isLatestPublished": false,
                "promotedSpecId": null,
                "promotedVersion": null,
            }));
        }
        let actor = report_audit_actor(principal, request)?;
        let now = Utc::now();
        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        let updated = sqlx::query(
            "UPDATE report_definition_specs \
                SET status = $2::\"ReportSpecStatus\", is_latest_published = false, updated_at = $3 \
              WHERE id = $1 \
              RETURNING id, status::text AS status, is_latest_published",
        )
        .bind(id)
        .bind("ARCHIVED")
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(super::database)?;
        let updated_status: String = super::decode(updated.try_get("status"))?;
        let updated_latest: bool = super::decode(updated.try_get("is_latest_published"))?;

        let mut promoted: Option<(Uuid, i32)> = None;
        if existing.is_latest_published {
            let candidates = sqlx::query(
                "SELECT id, version, spec_json, engine_version, spec_schema_version \
                   FROM report_definition_specs \
                  WHERE code = $1 AND status::text = 'PUBLISHED' AND id <> $2 \
                  ORDER BY version DESC",
            )
            .bind(existing.code.as_str())
            .bind(id)
            .fetch_all(&mut *tx)
            .await
            .map_err(super::database)?;
            for candidate in &candidates {
                let candidate_id: Uuid = super::decode(candidate.try_get("id"))?;
                let candidate_version: i32 = super::decode(candidate.try_get("version"))?;
                let spec_json: Value = super::decode(candidate.try_get("spec_json"))?;
                let engine_version: String = super::decode(candidate.try_get("engine_version"))?;
                let spec_schema_version: String =
                    super::decode(candidate.try_get("spec_schema_version"))?;
                let compatibility = classify_stored_report_spec(StoredSpecInput {
                    spec_json: &spec_json,
                    stored_engine_version: Some(engine_version.as_str()),
                    stored_spec_version: Some(spec_schema_version.as_str()),
                });
                if compatibility.status == Compatibility::Compatible {
                    promoted = Some((candidate_id, candidate_version));
                    break;
                }
            }
            if let Some((promoted_id, _)) = promoted {
                sqlx::query(
                    "UPDATE report_definition_specs \
                        SET is_latest_published = true, updated_at = $2 \
                      WHERE id = $1",
                )
                .bind(promoted_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(super::database)?;
            }
        }

        write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "REPORT_SPEC_ARCHIVED",
            "REPORT_SPEC",
            &id.to_string(),
            json!({
                "status": existing.status,
                "isLatestPublished": existing.is_latest_published,
            }),
            json!({
                "status": "ARCHIVED",
                "isLatestPublished": false,
                "promotedSpecId": promoted.map(|entry| entry.0),
                "promotedVersion": promoted.map(|entry| entry.1),
            }),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;

        Ok(json!({
            "id": id,
            "status": updated_status,
            "isLatestPublished": updated_latest,
            "promotedSpecId": promoted.map(|entry| entry.0),
            "promotedVersion": promoted.map(|entry| entry.1),
        }))
    })
}

// ---------------------------------------------------------------------------------------------
// Security Admin authority override
// ---------------------------------------------------------------------------------------------

/// `overrideBodySchema`.
#[derive(Debug)]
struct OverrideBody {
    allowed_roles: Vec<String>,
    allowed_authorities: Vec<String>,
    justification: String,
    allow_confidential_aml_bypass: bool,
    clear: bool,
}

fn parse_override_body(body: &Value) -> Result<OverrideBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_of(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(
        map,
        &[
            "allowedRoles",
            "allowedAuthorities",
            "justification",
            "allowConfidentialAmlBypass",
            "clear",
        ],
        &mut issues,
    );
    let allowed_roles =
        optional_string_array(map, "allowedRoles", 20, None, &mut issues).unwrap_or_default();
    let allowed_authorities =
        optional_string_array(map, "allowedAuthorities", 40, None, &mut issues).unwrap_or_default();
    let justification = required_trimmed_string(map, "justification", 15, 1000, &mut issues);
    let allow_confidential_aml_bypass =
        optional_bool(map, "allowConfidentialAmlBypass", &mut issues).unwrap_or(false);
    let clear = optional_bool(map, "clear", &mut issues).unwrap_or(false);
    if !issues.is_empty() {
        return Err(issues.into_error());
    }
    let Some(justification) = justification else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    Ok(OverrideBody {
        allowed_roles,
        allowed_authorities,
        justification,
        allow_confidential_aml_bypass,
        clear,
    })
}

/// `canApplySecurityOverride`: the Security Admin role *and* the explicit authority (a wildcard
/// alone does not pass, exactly like the TS helper).
fn can_apply_security_override(principal: &Principal) -> bool {
    let role = principal.role.as_deref().unwrap_or_default();
    SECURITY_OVERRIDE_ROLES.contains(&role)
        && principal
            .authorities
            .iter()
            .any(|authority| authority.as_str() == SECURITY_OVERRIDE_AUTHORITY)
}

/// `POST /report-engine/specs/:id/authority-override`.
pub fn spec_authority_override<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond_dynamic(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, SECURITY_OVERRIDE_AUTHORITIES)?;
        if !can_apply_security_override(principal) {
            return Err(ApiError::new(
                403,
                "SECURITY_OVERRIDE_AUTHORITY_REQUIRED",
                "Only a Security Admin may override report authorities",
            ));
        }
        let body = parse_override_body(&read_json_body(request, payload).await?)?;
        let id = super::path_param(request.path(), SPEC_PATH_PREFIX)?;
        let existing = super::load_report(state, id).await?;
        let actor = report_audit_actor(principal, request)?;
        let now = Utc::now();

        if body.clear {
            let mut tx = state.pools.main.begin().await.map_err(super::database)?;
            sqlx::query(
                "UPDATE report_definition_specs \
                    SET authority_mode = 'INFERRED_STRICT'::\"ReportAuthorityMode\", \
                        override_allowed_roles = ARRAY[]::text[], \
                        override_allowed_authorities = ARRAY[]::text[], \
                        override_justification = NULL, \
                        allow_confidential_aml_bypass = false, \
                        overridden_by_user_id = NULL, overridden_at = NULL, updated_at = $2 \
                  WHERE id = $1",
            )
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(super::database)?;
            write_audit_on(
                &mut tx,
                &actor,
                state.pools.audit.is_some(),
                "REPORT_AUTHORITY_OVERRIDE_CLEARED",
                "REPORT_SPEC",
                &id.to_string(),
                json!({
                    "authorityMode": existing.authority_mode,
                    "overrideAllowedRoles": existing.override_allowed_roles,
                    "overrideAllowedAuthorities": existing.override_allowed_authorities,
                    "allowConfidentialAmlBypass": existing.allow_confidential_aml_bypass,
                }),
                json!({ "authorityMode": "INFERRED_STRICT" }),
            )
            .await?;
            tx.commit().await.map_err(super::database)?;
            return Ok((
                StatusCode::OK,
                json!({
                    "id": id,
                    "authorityMode": "INFERRED_STRICT",
                    "cleared": true,
                }),
            ));
        }

        let unknown_roles: Vec<&String> = body
            .allowed_roles
            .iter()
            .filter(|role| !ROLES_CATALOG.contains(&role.as_str()))
            .collect();
        let unknown_authorities: Vec<&String> = body
            .allowed_authorities
            .iter()
            .filter(|authority| !AUTHORITIES_CATALOG.contains(&authority.as_str()))
            .collect();
        if !unknown_roles.is_empty() || !unknown_authorities.is_empty() {
            return Err(ApiError::new(
                400,
                "UNKNOWN_OVERRIDE_VALUE",
                "The override contains unknown roles or authorities",
            )
            .with_details(json!({
                "unknownRoles": unknown_roles,
                "unknownAuthorities": unknown_authorities,
            })));
        }
        if body.allow_confidential_aml_bypass && !existing.requires_confidential_aml {
            return Err(ApiError::new(
                400,
                "AML_BYPASS_NOT_APPLICABLE",
                "This report does not require confidential AML access",
            ));
        }
        if body.allow_confidential_aml_bypass {
            let maker = actor.id;
            let payload_diff = json!({
                "reportSpecId": id,
                "reportCode": existing.code,
                "allowedRoles": body.allowed_roles,
                "allowedAuthorities": body.allowed_authorities,
                "justification": body.justification,
                "allowConfidentialAmlBypass": true,
            });
            let mut tx = state.pools.main.begin().await.map_err(super::database)?;
            let approval_id = create_approval_on(
                &mut tx,
                maker,
                "REPORT_AML_BYPASS",
                &id.to_string(),
                payload_diff,
                Some(body.justification.as_str()),
                "STANDARD",
                None,
                Some(now + chrono::Duration::days(7)),
                "PENDING_REVIEW",
            )
            .await?;
            write_audit_with_approval(
                &mut tx,
                &actor,
                state,
                "REPORT_AML_BYPASS_REQUESTED",
                "REPORT_SPEC",
                &id.to_string(),
                Value::Null,
                json!({
                    "approvalRequestId": approval_id,
                    "allowedRoles": body.allowed_roles,
                    "allowedAuthorities": body.allowed_authorities,
                    "justification": body.justification,
                }),
                None,
            )
            .await?;
            tx.commit().await.map_err(super::database)?;
            return Ok((
                StatusCode::ACCEPTED,
                json!({
                    "id": id,
                    "approvalRequestId": approval_id,
                    "status": "PENDING_REVIEW",
                    "message": "A different MLRO or Security Admin must approve the confidential AML bypass",
                }),
            ));
        }

        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        sqlx::query(
            "UPDATE report_definition_specs \
                SET authority_mode = 'SECURITY_ADMIN_OVERRIDE'::\"ReportAuthorityMode\", \
                    override_allowed_roles = $2::text[], \
                    override_allowed_authorities = $3::text[], \
                    override_justification = $4, \
                    allow_confidential_aml_bypass = false, \
                    overridden_by_user_id = $5, overridden_at = $6, updated_at = $6 \
              WHERE id = $1",
        )
        .bind(id)
        .bind(&body.allowed_roles)
        .bind(&body.allowed_authorities)
        .bind(body.justification.as_str())
        .bind(actor.id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(super::database)?;
        write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "REPORT_AUTHORITY_OVERRIDE",
            "REPORT_SPEC",
            &id.to_string(),
            json!({
                "authorityMode": existing.authority_mode,
                "overrideAllowedRoles": existing.override_allowed_roles,
                "overrideAllowedAuthorities": existing.override_allowed_authorities,
            }),
            json!({
                "authorityMode": "SECURITY_ADMIN_OVERRIDE",
                "allowedRoles": body.allowed_roles,
                "allowedAuthorities": body.allowed_authorities,
                "justification": body.justification,
            }),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;
        Ok((
            StatusCode::OK,
            json!({ "id": id, "authorityMode": "SECURITY_ADMIN_OVERRIDE" }),
        ))
    })
}

/// `writeAudit(tx, { approvalRequestId })`: the audit row bound to an approval request.
#[allow(clippy::too_many_arguments)]
async fn write_audit_with_approval(
    tx: &mut sqlx::PgConnection,
    actor: &AuditActor,
    state: &AppState,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before: Value,
    after: Value,
    approval_request_id: Option<Uuid>,
) -> Result<(), ApiError> {
    crate::routes::write_support::write_audit_with_approval_on(
        tx,
        actor,
        state.pools.audit.is_some(),
        action,
        entity_type,
        entity_id,
        before,
        after,
        approval_request_id,
    )
    .await
    .map(|_| ())
}

// ---------------------------------------------------------------------------------------------
// Confidential AML bypass (four eyes)
// ---------------------------------------------------------------------------------------------

/// One pending `REPORT_AML_BYPASS` approval.
struct PendingBypass {
    subject_id: String,
    payload: Value,
    maker_user_id: Uuid,
    expires_at: Option<NaiveDateTime>,
}

/// `loadPendingBypass`: existence, subject type, state and maker ≠ checker.
async fn load_pending_bypass(
    state: &AppState,
    id: Uuid,
    checker_user_id: Uuid,
) -> Result<PendingBypass, ApiError> {
    let row = sqlx::query(
        "SELECT subject_type, subject_id, payload_diff_json, maker_user_id, \
                state::text AS state, expires_at \
           FROM approval_requests WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(super::database)?;
    let Some(row) = row else {
        return Err(bypass_not_found());
    };
    let subject_type: String = super::decode(row.try_get("subject_type"))?;
    if subject_type != "REPORT_AML_BYPASS" {
        return Err(bypass_not_found());
    }
    let approval_state: String = super::decode(row.try_get("state"))?;
    if approval_state != "PENDING_REVIEW" {
        return Err(ApiError::new(
            409,
            "AML_BYPASS_NOT_PENDING",
            "The AML bypass approval is not pending",
        )
        .with_details(json!({ "state": approval_state })));
    }
    let maker_user_id: Uuid = super::decode(row.try_get("maker_user_id"))?;
    if maker_user_id == checker_user_id {
        return Err(ApiError::new(
            409,
            "APPROVAL_MAKER_EQUALS_CHECKER",
            "The maker and the checker must be different users",
        ));
    }
    Ok(PendingBypass {
        subject_id: super::decode(row.try_get("subject_id"))?,
        payload: super::decode(row.try_get("payload_diff_json"))?,
        maker_user_id,
        expires_at: super::decode(row.try_get("expires_at"))?,
    })
}

fn bypass_not_found() -> ApiError {
    ApiError::new(
        404,
        "AML_BYPASS_APPROVAL_NOT_FOUND",
        "The AML bypass approval does not exist",
    )
}

/// The checker gate shared by approve/reject: authority (policy), role, and a named user.
fn aml_checker(principal: &Principal, action: &str) -> Result<Uuid, ApiError> {
    let role = principal.role.as_deref().unwrap_or_default();
    if !AML_BYPASS_CHECKER_ROLES.contains(&role) {
        return Err(ApiError::new(
            403,
            "AML_BYPASS_CHECKER_REQUIRED",
            format!("Only an MLRO or Security Admin may {action} an AML bypass"),
        ));
    }
    let Some(user_id) = principal.user_id.as_deref() else {
        return Err(ApiError::new(
            403,
            "AML_BYPASS_CHECKER_REQUIRED",
            "A named checker is required",
        ));
    };
    Uuid::parse_str(user_id).map_err(|_| {
        ApiError::new(
            403,
            "AML_BYPASS_CHECKER_REQUIRED",
            "A named checker is required",
        )
    })
}

fn payload_string_list(payload: &Value, key: &str) -> Vec<String> {
    payload
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// `POST /report-engine/aml-bypass/:id/approve`.
pub fn aml_bypass_approve<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, AML_BYPASS_AUTHORITIES)?;
        let checker_user_id = aml_checker(principal, "approve")?;
        let id = super::path_param(request.path(), AML_BYPASS_PATH_PREFIX)?;
        let now = Utc::now();
        let approval = load_pending_bypass(state, id, checker_user_id).await?;
        if approval
            .expires_at
            .is_some_and(|expires_at| expires_at <= now.naive_utc())
        {
            return Err(ApiError::new(
                409,
                "AML_BYPASS_EXPIRED",
                "The AML bypass approval has expired; the maker must request it again",
            ));
        }
        let report_spec_id = approval
            .payload
            .get("reportSpecId")
            .and_then(Value::as_str)
            .unwrap_or(approval.subject_id.as_str())
            .to_owned();
        let report_spec_id = Uuid::parse_str(&report_spec_id).map_err(|_| {
            ApiError::new(
                404,
                "REPORT_SPEC_NOT_FOUND",
                "The report spec does not exist",
            )
        })?;
        let allowed_roles = payload_string_list(&approval.payload, "allowedRoles");
        let allowed_authorities = payload_string_list(&approval.payload, "allowedAuthorities");
        let justification = approval
            .payload
            .get("justification")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let actor = report_audit_actor(principal, request)?;

        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        let claimed = sqlx::query(
            "UPDATE approval_requests \
                SET checker_user_id = $2, state = 'APPROVED'::approval_state, updated_at = $3 \
              WHERE id = $1 AND subject_type = 'REPORT_AML_BYPASS' \
                AND state = 'PENDING_REVIEW'::approval_state AND maker_user_id <> $2 \
                AND (expires_at IS NULL OR expires_at > $3)",
        )
        .bind(id)
        .bind(checker_user_id)
        .bind(now.naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(super::database)?;
        if claimed.rows_affected() != 1 {
            return Err(ApiError::new(
                409,
                "AML_BYPASS_NOT_PENDING",
                "The AML bypass approval is not pending",
            ));
        }
        let spec = sqlx::query(
            "SELECT status::text AS status, requires_confidential_aml \
               FROM report_definition_specs WHERE id = $1",
        )
        .bind(report_spec_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(super::database)?;
        let Some(spec) = spec else {
            return Err(ApiError::new(
                404,
                "REPORT_SPEC_NOT_FOUND",
                "The report spec does not exist",
            ));
        };
        let spec_status: String = super::decode(spec.try_get("status"))?;
        let requires_confidential_aml: bool =
            super::decode(spec.try_get("requires_confidential_aml"))?;
        if spec_status == "ARCHIVED" {
            return Err(ApiError::new(
                409,
                "REPORT_SPEC_ARCHIVED",
                "The report spec was archived after the bypass was requested",
            ));
        }
        if !requires_confidential_aml {
            return Err(ApiError::new(
                409,
                "AML_BYPASS_NOT_APPLICABLE",
                "The report no longer requires confidential AML access",
            ));
        }
        sqlx::query(
            "UPDATE report_definition_specs \
                SET authority_mode = 'SECURITY_ADMIN_OVERRIDE'::\"ReportAuthorityMode\", \
                    override_allowed_roles = $2::text[], \
                    override_allowed_authorities = $3::text[], \
                    override_justification = $4, \
                    allow_confidential_aml_bypass = true, \
                    overridden_by_user_id = $5, overridden_at = $6, updated_at = $6 \
              WHERE id = $1",
        )
        .bind(report_spec_id)
        .bind(&allowed_roles)
        .bind(&allowed_authorities)
        .bind(justification.as_str())
        .bind(approval.maker_user_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(super::database)?;
        write_audit_with_approval(
            &mut tx,
            &actor,
            state,
            "REPORT_AML_BYPASS_APPROVED",
            "REPORT_SPEC",
            &report_spec_id.to_string(),
            json!({ "approvalRequestId": id, "state": "PENDING_REVIEW" }),
            json!({ "state": "APPROVED", "checkerUserId": checker_user_id }),
            Some(id),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;

        Ok(json!({
            "id": report_spec_id,
            "approvalRequestId": id,
            "state": "APPROVED",
            "allowConfidentialAmlBypass": true,
        }))
    })
}

/// `amlBypassDecisionSchema`.
fn parse_bypass_decision(body: &Value) -> Result<Option<String>, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_of(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(map, &["notes"], &mut issues);
    let notes = optional_string(map, "notes", 2000, false, &mut issues);
    if !issues.is_empty() {
        return Err(issues.into_error());
    }
    Ok(notes)
}

/// `POST /report-engine/aml-bypass/:id/reject`.
pub fn aml_bypass_reject<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, AML_BYPASS_AUTHORITIES)?;
        let checker_user_id = aml_checker(principal, "reject")?;
        let id = super::path_param(request.path(), AML_BYPASS_PATH_PREFIX)?;
        let notes = parse_bypass_decision(&read_json_body(request, payload).await?)?;
        let now = Utc::now();
        let approval = load_pending_bypass(state, id, checker_user_id).await?;
        let rejection = notes
            .clone()
            .unwrap_or_else(|| "Rejected by MLRO/Security Admin".to_owned());
        let actor = report_audit_actor(principal, request)?;

        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        let claimed = sqlx::query(
            "UPDATE approval_requests \
                SET checker_user_id = $2, state = 'REJECTED'::approval_state, \
                    rejection_reason = $3, updated_at = $4 \
              WHERE id = $1 AND subject_type = 'REPORT_AML_BYPASS' \
                AND state = 'PENDING_REVIEW'::approval_state AND maker_user_id <> $2",
        )
        .bind(id)
        .bind(checker_user_id)
        .bind(rejection.as_str())
        .bind(now.naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(super::database)?;
        if claimed.rows_affected() != 1 {
            return Err(ApiError::new(
                409,
                "AML_BYPASS_NOT_PENDING",
                "The AML bypass approval is not pending",
            ));
        }
        write_audit_with_approval(
            &mut tx,
            &actor,
            state,
            "REPORT_AML_BYPASS_REJECTED",
            "REPORT_SPEC",
            &approval.subject_id,
            json!({ "approvalRequestId": id, "state": "PENDING_REVIEW" }),
            json!({ "state": "REJECTED", "checkerUserId": checker_user_id, "notes": notes }),
            Some(id),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;
        Ok(json!({ "id": id, "state": "REJECTED" }))
    })
}

// ---------------------------------------------------------------------------------------------
// Catalog execution
// ---------------------------------------------------------------------------------------------

/// `executeBodySchema`.
#[derive(Debug)]
struct ExecuteBody {
    inputs: Value,
    locale: Option<String>,
    chrome_override: Option<ChromeOverride>,
    render_mode: Option<String>,
    checklist: Vec<String>,
}

fn parse_execute_body(body: &Value) -> Result<ExecuteBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_of(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(
        map,
        &[
            "inputs",
            "locale",
            "chromeOverride",
            "renderMode",
            "checklist",
        ],
        &mut issues,
    );
    let inputs = optional_object_field(map, "inputs", &mut issues)
        .cloned()
        .unwrap_or_else(|| json!({}));
    let locale = optional_string(map, "locale", 16, false, &mut issues);
    let chrome_override = match map.get("chromeOverride") {
        None => None,
        Some(value @ Value::Object(_)) => {
            let Some(override_map) = value.as_object() else {
                return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
            };
            reject_unknown(
                override_map,
                &[
                    "headerMode",
                    "headerChromeCode",
                    "footerMode",
                    "footerChromeCode",
                ],
                &mut issues,
            );
            chrome_override_field(override_map, &mut issues)
        }
        Some(other) => {
            issues.at(
                &["chromeOverride"],
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    json_type(other)
                ),
            );
            None
        }
    };
    let render_mode = enum_field(
        map,
        "renderMode",
        &["CLIENT_PAGED_VECTOR", "SERVER_PDF"],
        None,
        &mut issues,
    );
    let checklist =
        optional_string_array(map, "checklist", 10, Some(64), &mut issues).unwrap_or_default();
    if !issues.is_empty() {
        return Err(issues.into_error());
    }
    Ok(ExecuteBody {
        inputs,
        locale,
        chrome_override,
        render_mode,
        checklist: allowed_checklist(checklist, REPORT_RUN_CHECKLIST_KEYS),
    })
}

/// `POST /report-engine/catalog/:code/execute`: run the published latest version.
pub fn catalog_execute<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        let body = parse_execute_body(&read_json_body(request, payload).await?)?;
        let code = path_segment(request.path(), CATALOG_PATH_PREFIX);
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {} FROM report_definition_specs \
              WHERE code = $1 AND status::text = 'PUBLISHED' AND is_latest_published = true \
              ORDER BY version DESC LIMIT 1",
            model::REPORT_COLUMNS
        )))
        .bind(code.as_str())
        .fetch_optional(&state.pools.main)
        .await
        .map_err(super::database)?;
        let Some(row) = row else {
            let existing = sqlx::query(
                "SELECT status::text AS status, version, is_latest_published \
                   FROM report_definition_specs WHERE code = $1 \
                  ORDER BY version DESC LIMIT 1",
            )
            .bind(code.as_str())
            .fetch_optional(&state.pools.main)
            .await
            .map_err(super::database)?;
            let Some(existing) = existing else {
                return Err(ApiError::new(
                    404,
                    "REPORT_NOT_FOUND",
                    format!("The report \"{code}\" does not exist"),
                ));
            };
            return Err(ApiError::new(
                409,
                "REPORT_NOT_PUBLISHED",
                format!("The report \"{code}\" exists but is not the published latest version"),
            )
            .with_details(json!({
                "status": super::decode(existing.try_get::<String, _>("status"))?,
                "version": super::decode(existing.try_get::<i32, _>("version"))?,
                "isLatestPublished": super::decode(existing.try_get::<bool, _>("is_latest_published"))?,
            })));
        };
        let row = super::decode(model::ReportRow::from_row(&row))?;
        let actor = super::actor_of(principal);
        if !row.allowed(actor) {
            return Err(ApiError::new(
                403,
                "REPORT_ACCESS_DENIED",
                "You are not authorized to run this report",
            ));
        }
        let compatibility = row.compatibility();
        if compatibility.status != Compatibility::Compatible {
            return Err(report_compatibility_error(row.id, &compatibility));
        }
        let spec: ReportSpec = serde_json::from_value(normalize_spec(row.spec_json.clone()))
            .map_err(|_| report_compatibility_error(row.id, &compatibility))?;
        if let Some(locale) = body.locale.as_deref() {
            let locales = crate::routes::merchant::report_writes::locales_of(&spec);
            if !locales.contains_key(locale) {
                return Err(ApiError::new(
                    400,
                    "REPORT_LOCALE_NOT_SUPPORTED",
                    format!("The report does not provide locale \"{locale}\""),
                ));
            }
        }
        let runtime_allowed = spec
            .page_layout()
            .and_then(|layout| layout.get("allow_runtime_chrome_selection"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if body.chrome_override.is_some() && !runtime_allowed {
            return Err(ApiError::new(
                403,
                "RUNTIME_CHROME_SELECTION_DISABLED",
                "This report does not allow runtime chrome selection",
            ));
        }
        if body.render_mode.as_deref() == Some("SERVER_PDF") {
            return Err(ApiError::new(
                501,
                "SERVER_PDF_NOT_CONFIGURED",
                "The optional server-side PDF renderer is not configured; use the client-side vector renderer",
            ));
        }
        if matches!(
            spec.audience(),
            pg_report_engine::AudienceScope::MerchantFacing | pg_report_engine::AudienceScope::Both
        ) {
            let scope_diagnostics =
                pg_report_engine::validate_merchant_scope(&spec, report_host::staff_catalog());
            if scope_diagnostics
                .iter()
                .any(|diagnostic| diagnostic.severity == pg_report_engine::Severity::Error)
            {
                return Err(ApiError::new(
                    409,
                    "MERCHANT_REPORT_SCOPE_INVALID",
                    "The merchant-facing report is not safely scoped",
                )
                .with_details(
                    json!({ "diagnostics": host_assets::diagnostics_json(&scope_diagnostics) }),
                ));
            }
        }
        let chrome_state = report_host::load_staff_chrome_state(state).await?;
        let dependency = pg_report_engine::report_chrome_dependency(
            &spec,
            &chrome_state,
            ChromeScope::Platform,
            None,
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
                    .unwrap_or_else(|| "The requested header/footer is not available".to_owned()),
            )
            .with_details(json!({
                "chromeCode": dependency.broken_chrome_code,
                "dependency": dependency.to_json(),
            })));
        }
        let override_selection =
            body.chrome_override
                .as_ref()
                .map(|selection| ChromeSelectionOverride {
                    header_mode: selection
                        .header_mode
                        .as_deref()
                        .map(pg_report_engine::ChromeMode::from_wire),
                    header_chrome_code: selection.header_chrome_code.clone(),
                    footer_mode: selection
                        .footer_mode
                        .as_deref()
                        .map(pg_report_engine::ChromeMode::from_wire),
                    footer_chrome_code: selection.footer_chrome_code.clone(),
                });
        if let Some(selection) = &override_selection {
            let override_dependency =
                pg_report_engine::chrome_override_dependency(&chrome_state, selection);
            if !override_dependency.ready {
                return Err(ApiError::new(
                    409,
                    override_dependency
                        .reason_code
                        .as_deref()
                        .unwrap_or("REPORT_CHROME_UNAVAILABLE"),
                    override_dependency.message.clone().unwrap_or_else(|| {
                        "The requested runtime header/footer is not available".to_owned()
                    }),
                )
                .with_details(json!({
                    "chromeCode": override_dependency.broken_chrome_code,
                    "dependency": override_dependency.to_json(),
                })));
            }
            for (chrome_type, mode, code) in [
                (
                    pg_report_engine::ChromeType::Header,
                    selection.header_mode,
                    selection.header_chrome_code.as_deref(),
                ),
                (
                    pg_report_engine::ChromeType::Footer,
                    selection.footer_mode,
                    selection.footer_chrome_code.as_deref(),
                ),
            ] {
                if mode != Some(pg_report_engine::ChromeMode::SpecificChromeCode) {
                    continue;
                }
                let Some(code) = code else { continue };
                let found = chrome_state
                    .entries
                    .iter()
                    .any(|entry| entry.chrome_type() == Some(chrome_type) && entry.code() == code);
                if !found {
                    return Err(ApiError::new(
                        404,
                        "REPORT_CHROME_NOT_FOUND",
                        format!(
                            "The requested {} chrome is not published",
                            chrome_type.as_str().to_lowercase()
                        ),
                    ));
                }
            }
        }
        let actor_user_id = principal
            .user_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok())
            .unwrap_or(Uuid::nil());
        let report_actor = report_host::report_actor(principal);
        let execute_inputs = body.inputs.as_object().cloned().unwrap_or_default();
        let params = report_host::ExecuteParams {
            spec: &spec,
            inputs: &execute_inputs,
            actor: &report_actor,
            chrome: &chrome_state,
            chrome_override: override_selection.as_ref(),
            chrome_scope: ChromeScope::Platform,
            merchant_id: None,
            merchant_scope: None,
            asset_bundle_id: row.asset_bundle_id,
            provided_files: std::collections::BTreeMap::new(),
            allow_confidential_aml_bypass: row.allow_confidential_aml_bypass,
            chrome_variables: pg_report_engine::transform::TextMap::new(),
            merchant_response: false,
            chrome_fallback_used: false,
        };
        let bundle = report_host::execute_report(state, &params).await?;
        let inputs_used = bundle
            .get("inputsUsed")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let scoped_merchant_id = spec
            .merchant_scope_input_key()
            .and_then(|key| inputs_used.get(key))
            .and_then(Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok());
        let selected_locale = body
            .locale
            .clone()
            .unwrap_or_else(|| row.default_locale.clone());
        sqlx::query(
            "INSERT INTO report_execution_audit \
                (id, report_spec_id, report_code, report_version, engine_version, \
                 spec_schema_version, actor_user_id, actor_role, selected_locale, \
                 scoped_merchant_id, inputs_redacted_json, row_count_total, duration_ms, \
                 served_by_node, verification_sha256, checklist_json, render_target) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::jsonb, $12, $13, $14, $15, \
                     $16::jsonb, $17)",
        )
        .bind(pg_types::new_v7())
        .bind(row.id)
        .bind(row.code.as_str())
        .bind(row.version)
        .bind(pg_report_engine::REPORT_ENGINE_VERSION)
        .bind(pg_report_engine::REPORT_SPEC_VERSION)
        .bind(actor_user_id)
        .bind(actor.role)
        .bind(selected_locale.as_str())
        .bind(scoped_merchant_id)
        .bind(redact_inputs(&inputs_used))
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
        .bind(json!(body.checklist))
        .bind("CLIENT_PAGED_VECTOR")
        .execute(&state.pools.main)
        .await
        .map_err(super::database)?;
        Ok(bundle)
    })
}

/// The first path segment after `prefix` (empty when the path does not start with it).
fn path_segment(path: &str, prefix: &str) -> String {
    path.strip_prefix(prefix)
        .unwrap_or_default()
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned()
}

// ---------------------------------------------------------------------------------------------
// Header / footer chrome
// ---------------------------------------------------------------------------------------------

/// `POST /report-engine/chrome/reconcile-defaults`.
pub fn chrome_reconcile_defaults<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, CHROME_WRITE_AUTHORITIES)?;
        let checklist = parse_checklist_only_body(
            &read_json_body(request, payload).await?,
            RECONCILE_CHECKLIST_KEYS,
        )?;
        let actor = report_audit_actor(principal, request)?;
        let revoked = reconcile_defaults(state).await?;
        let revoked_values: Vec<Value> = revoked.iter().map(|entry| entry.value.clone()).collect();
        let platform_revoked = revoked
            .iter()
            .filter(|entry| entry.subject == "PLATFORM")
            .count();
        let merchant_revoked = revoked
            .iter()
            .filter(|entry| entry.subject == "MERCHANT")
            .count();

        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "REPORT_CHROME_DEFAULTS_RECONCILED",
            "REPORT_CHROME_DEFAULT",
            &actor.id.to_string(),
            Value::Null,
            json!({
                "revoked": revoked_values.clone(),
                "checklist": checklist,
            }),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;

        Ok(json!({
            "platformRevoked": platform_revoked,
            "merchantRevoked": merchant_revoked,
            "revoked": revoked_values,
        }))
    })
}

/// `chromeBodySchema`.
#[derive(Debug)]
struct ChromeSaveBody {
    spec_json: Value,
    assets_zip_base64: Option<String>,
    publish: bool,
    make_default: bool,
    checklist: Vec<String>,
}

fn parse_chrome_save_body(body: &Value) -> Result<ChromeSaveBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_of(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(
        map,
        &[
            "specJson",
            "assetsZipBase64",
            "publish",
            "makeDefault",
            "checklist",
        ],
        &mut issues,
    );
    let spec_json = spec_json_field(map, &mut issues);
    let assets_zip_base64 = optional_string(map, "assetsZipBase64", usize::MAX, false, &mut issues);
    let publish = optional_bool(map, "publish", &mut issues).unwrap_or(false);
    let make_default = optional_bool(map, "makeDefault", &mut issues).unwrap_or(false);
    let checklist =
        optional_string_array(map, "checklist", 10, Some(64), &mut issues).unwrap_or_default();
    if !issues.is_empty() {
        return Err(issues.into_error());
    }
    let Some(spec_json) = spec_json else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    Ok(ChromeSaveBody {
        spec_json,
        assets_zip_base64,
        publish,
        make_default,
        checklist: allowed_checklist(checklist, CHROME_CHECKLIST_KEYS),
    })
}

/// `POST /report-engine/chrome`: save a header/footer version.
pub fn chrome_save<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond_created(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, CHROME_WRITE_AUTHORITIES)?;
        let body = parse_chrome_save_body(&read_json_body(request, payload).await?)?;
        let raw_spec_json = match &body.spec_json {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        assert_asset_zip_size(body.assets_zip_base64.as_deref())?;
        let archive = report_host::decode_asset_archive(body.assets_zip_base64.as_deref())?;
        let extraction = report_host::extract_archive(archive.as_deref(), false);
        if extraction.has_errors() {
            return Err(ApiError::new(
                400,
                "REPORT_ASSET_BUNDLE_INVALID",
                "The asset archive is invalid",
            )
            .with_details(
                json!({ "diagnostics": host_assets::diagnostics_json(&extraction.diagnostics) }),
            ));
        }
        let verification = host_verify::verify_chrome(&raw_spec_json, &extraction.files);
        if !host_verify::is_valid(&verification) {
            return Err(ApiError::new(
                400,
                "REPORT_CHROME_VERIFICATION_FAILED",
                "The chrome spec failed verification",
            )
            .with_details(json!({ "verification": verification })));
        }
        let document = verification.get("spec").cloned().unwrap_or(Value::Null);
        let chrome = document.get("chrome").cloned().unwrap_or(Value::Null);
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
        let supported_locales: Vec<String> = document
            .get("i18n")
            .and_then(|i18n| i18n.get("locales"))
            .and_then(Value::as_object)
            .map(|locales| locales.keys().cloned().collect())
            .unwrap_or_default();
        let actor = report_audit_actor(principal, request)?;
        let staged = match report_host::stage_staff_assets(
            state,
            actor.id,
            archive.as_deref(),
            &pg_report_engine::chrome::chrome_required_assets(&document),
        )
        .await
        {
            Ok(staged) => staged,
            Err(error) => {
                tracing::error!(
                    request_id = %crate::http::request_id(request).unwrap_or_default(),
                    error = ?error,
                    "report chrome asset storage failed"
                );
                return Err(ApiError::new(
                    500,
                    "REPORT_CHROME_ASSET_SAVE_FAILED",
                    "The header/footer asset bundle could not be stored",
                )
                .with_details(json!({ "reason": error.code })));
            }
        };
        let spec_sha256 = pg_report_engine::sha256::digest_hex(raw_spec_json.as_bytes());
        let publish = body.publish;
        let now = Utc::now();
        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        let previous: Option<i32> =
            sqlx::query_scalar("SELECT MAX(version) FROM report_chrome_specs WHERE code = $1")
                .bind(code.as_str())
                .fetch_one(&mut *tx)
                .await
                .map_err(super::database)?;
        let version = previous.map_or(1, |value| value.saturating_add(1)).max(1);
        let mut superseded: Vec<Value> = Vec::new();
        if publish {
            let rows = sqlx::query(
                "SELECT id, version, is_default_global FROM report_chrome_specs \
                  WHERE code = $1 AND status::text = 'PUBLISHED'",
            )
            .bind(code.as_str())
            .fetch_all(&mut *tx)
            .await
            .map_err(super::database)?;
            for row in &rows {
                superseded.push(json!({
                    "id": super::decode(row.try_get::<Uuid, _>("id"))?,
                    "version": super::decode(row.try_get::<i32, _>("version"))?,
                    "isDefaultGlobal": super::decode(row.try_get::<bool, _>("is_default_global"))?,
                }));
            }
            if !superseded.is_empty() {
                sqlx::query(
                    "UPDATE report_chrome_specs \
                        SET status = 'ARCHIVED'::\"ReportSpecStatus\", \
                            is_default_global = false, updated_at = $2 \
                      WHERE code = $1 AND status::text = 'PUBLISHED'",
                )
                .bind(code.as_str())
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(super::database)?;
            }
        }
        let had_default = superseded
            .iter()
            .any(|row| row.get("isDefaultGlobal").and_then(Value::as_bool) == Some(true));
        let make_default = publish && (body.make_default || had_default);
        if make_default {
            sqlx::query(
                "UPDATE report_chrome_specs SET is_default_global = false, updated_at = $2 \
                  WHERE chrome_type = $1::\"ReportChromeType\" AND is_default_global = true",
            )
            .bind(chrome_type.as_str())
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(super::database)?;
        }
        let row = sqlx::query(
            "INSERT INTO report_chrome_specs \
                (id, code, version, name, chrome_type, status, is_default_global, \
                 supported_locales, spec_json, spec_sha256, asset_bundle_id, engine_version, \
                 spec_schema_version, authoring_transcript_version, created_by_user_id, \
                 published_by_user_id, published_at, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5::\"ReportChromeType\", $6::\"ReportSpecStatus\", $7, \
                     $8::text[], $9::jsonb, $10, $11::uuid, $12, $13, $14, $15, $16::uuid, $17, \
                     $18, $18) \
             RETURNING id, code, version, status::text AS status, is_default_global",
        )
        .bind(pg_types::new_v7())
        .bind(code.as_str())
        .bind(version)
        .bind(name.as_str())
        .bind(chrome_type.as_str())
        .bind(if publish { "PUBLISHED" } else { "VERIFIED" })
        .bind(make_default)
        .bind(supported_locales)
        .bind(&document)
        .bind(spec_sha256.as_str())
        .bind(staged.asset_bundle_id)
        .bind(pg_report_engine::REPORT_ENGINE_VERSION)
        .bind(pg_report_engine::REPORT_CHROME_SPEC_VERSION)
        .bind(report_host::REPORT_CHROME_TRANSCRIPT_VERSION)
        .bind(actor.id)
        .bind(if publish { Some(actor.id) } else { None })
        .bind(if publish { Some(now) } else { None })
        .fetch_one(&mut *tx)
        .await
        .map_err(super::database)?;
        let id: Uuid = super::decode(row.try_get("id"))?;
        let status: String = super::decode(row.try_get("status"))?;
        let is_default: bool = super::decode(row.try_get("is_default_global"))?;
        write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "REPORT_CHROME_SPEC_SAVED",
            "REPORT_CHROME_SPEC",
            &id.to_string(),
            if superseded.is_empty() {
                Value::Null
            } else {
                json!({ "superseded": superseded })
            },
            json!({
                "code": code,
                "version": version,
                "chromeType": chrome_type,
                "status": status,
                "isDefaultGlobal": is_default,
                "specSha256": spec_sha256,
                "checklist": body.checklist,
            }),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;
        Ok(json!({
            "id": id,
            "code": code,
            "version": version,
            "status": status,
            "isDefaultGlobal": is_default,
            "supersededIds": superseded
                .iter()
                .filter_map(|row| row.get("id").cloned())
                .collect::<Vec<Value>>(),
            "verification": verification,
        }))
    })
}

/// `POST /report-engine/chrome/:id/archive`.
pub fn chrome_archive<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, CHROME_WRITE_AUTHORITIES)?;
        let id = super::path_param(request.path(), CHROME_PATH_PREFIX)?;
        let existing = load_chrome(state, id).await?;
        if existing.status == "ARCHIVED" {
            return Ok(json!({
                "id": id,
                "status": "ARCHIVED",
                "isDefaultGlobal": false,
                "archived": true,
            }));
        }
        let actor = report_audit_actor(principal, request)?;
        let now = Utc::now();
        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        let updated = if existing.is_default_global {
            sqlx::query(
                "UPDATE report_chrome_specs \
                    SET status = $2::\"ReportSpecStatus\", is_default_global = false, \
                        default_revoked_at = $3, default_revoked_reason = 'ARCHIVED', \
                        updated_at = $3 \
                  WHERE id = $1 \
                  RETURNING id, status::text AS status, is_default_global",
            )
            .bind(id)
            .bind("ARCHIVED")
            .bind(now)
            .fetch_one(&mut *tx)
            .await
            .map_err(super::database)?
        } else {
            sqlx::query(
                "UPDATE report_chrome_specs \
                    SET status = $2::\"ReportSpecStatus\", is_default_global = false, updated_at = $3 \
                  WHERE id = $1 \
                  RETURNING id, status::text AS status, is_default_global",
            )
            .bind(id)
            .bind("ARCHIVED")
            .bind(now)
            .fetch_one(&mut *tx)
            .await
            .map_err(super::database)?
        };
        let status: String = super::decode(updated.try_get("status"))?;
        let is_default: bool = super::decode(updated.try_get("is_default_global"))?;
        write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "REPORT_CHROME_SPEC_ARCHIVED",
            "REPORT_CHROME_SPEC",
            &id.to_string(),
            json!({
                "status": existing.status,
                "isDefaultGlobal": existing.is_default_global,
            }),
            json!({ "status": "ARCHIVED", "isDefaultGlobal": false }),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;
        Ok(json!({
            "id": id,
            "status": status,
            "isDefaultGlobal": is_default,
            "archived": true,
        }))
    })
}

/// `setDefaultBodySchema`.
#[derive(Debug)]
struct SetDefaultBody {
    is_default: bool,
    checklist: Vec<String>,
}

fn parse_set_default_body(body: &Value) -> Result<SetDefaultBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_of(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(map, &["isDefault", "checklist"], &mut issues);
    let is_default = optional_bool(map, "isDefault", &mut issues);
    let checklist =
        optional_string_array(map, "checklist", 10, Some(64), &mut issues).unwrap_or_default();
    if !issues.is_empty() {
        return Err(issues.into_error());
    }
    let Some(is_default) = is_default else {
        issues.at(
            &["isDefault"],
            "invalid_type",
            "Invalid input: expected boolean, received undefined",
        );
        return Err(issues.into_error());
    };
    Ok(SetDefaultBody {
        is_default,
        checklist: allowed_checklist(checklist, CHROME_CHECKLIST_KEYS),
    })
}

/// `POST /report-engine/chrome/:id/set-default`.
pub fn chrome_set_default<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, CHROME_WRITE_AUTHORITIES)?;
        let body = parse_set_default_body(&read_json_body(request, payload).await?)?;
        let id = super::path_param(request.path(), CHROME_PATH_PREFIX)?;
        let existing = load_chrome(state, id).await?;
        if existing.status != "PUBLISHED" && body.is_default {
            return Err(ApiError::new(
                409,
                "REPORT_CHROME_NOT_PUBLISHED",
                "Only a published chrome spec can be the global default",
            ));
        }
        let compatibility = existing.compatibility();
        if body.is_default && compatibility.status != "COMPATIBLE" {
            return Err(chrome_compatibility_error(existing.id, &compatibility));
        }
        let actor = report_audit_actor(principal, request)?;
        let now = Utc::now();
        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        if body.is_default {
            sqlx::query(
                "UPDATE report_chrome_specs \
                    SET is_default_global = false, updated_at = $2 \
                  WHERE chrome_type = $1::\"ReportChromeType\" AND is_default_global = true",
            )
            .bind(existing.chrome_type.as_str())
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(super::database)?;
            sqlx::query(
                "UPDATE report_chrome_specs \
                    SET is_default_global = true, default_revoked_at = NULL, \
                        default_revoked_reason = NULL, updated_at = $2 \
                  WHERE id = $1",
            )
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(super::database)?;
        } else {
            sqlx::query(
                "UPDATE report_chrome_specs \
                    SET is_default_global = false, updated_at = $2 \
                  WHERE id = $1",
            )
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(super::database)?;
        }
        write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "REPORT_CHROME_DEFAULT_CHANGED",
            "REPORT_CHROME_SPEC",
            &id.to_string(),
            json!({ "isDefaultGlobal": existing.is_default_global }),
            json!({
                "isDefaultGlobal": body.is_default,
                "chromeType": existing.chrome_type,
                "checklist": body.checklist,
            }),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;
        Ok(json!({ "id": id, "isDefaultGlobal": body.is_default }))
    })
}

// ---------------------------------------------------------------------------------------------
// Merchant reporting line oversight
// ---------------------------------------------------------------------------------------------

/// `merchantStudioDecisionSchema` (suspend).
#[derive(Debug)]
struct SuspendBody {
    reason: String,
    checklist: Vec<String>,
}

fn parse_suspend_body(body: &Value) -> Result<SuspendBody, ApiError> {
    let mut issues = Issues::default();
    let Some(map) = object_of(body, &mut issues) else {
        return Err(issues.into_error());
    };
    reject_unknown(map, &["reason", "checklist"], &mut issues);
    let reason = required_trimmed_string(map, "reason", 5, 500, &mut issues);
    let checklist =
        optional_string_array(map, "checklist", 10, Some(64), &mut issues).unwrap_or_default();
    if !issues.is_empty() {
        return Err(issues.into_error());
    }
    let Some(reason) = reason else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    Ok(SuspendBody {
        reason,
        checklist: allowed_checklist(checklist, SUSPEND_CHECKLIST_KEYS),
    })
}

/// `POST /report-engine/merchant-reports/:merchantId/suspend`.
pub fn merchant_reports_suspend<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, MERCHANT_STUDIO_AUTHORITIES)?;
        let merchant_id = super::path_param(request.path(), MERCHANT_REPORTS_PATH_PREFIX)?;
        let body = parse_suspend_body(&read_json_body(request, payload).await?)?;
        let actor = report_audit_actor(principal, request)?;
        let now = Utc::now();
        let row = sqlx::query(
            "INSERT INTO merchant_report_studio_status \
                (merchant_id, suspended_at, suspended_by_user_id, reason, updated_at) \
             VALUES ($1, $2, $3, $4, $2) \
             ON CONFLICT (merchant_id) DO UPDATE \
                SET suspended_at = EXCLUDED.suspended_at, \
                    suspended_by_user_id = EXCLUDED.suspended_by_user_id, \
                    reason = EXCLUDED.reason, updated_at = EXCLUDED.updated_at \
             RETURNING reason",
        )
        .bind(merchant_id)
        .bind(now)
        .bind(actor.id)
        .bind(body.reason.as_str())
        .fetch_one(&state.pools.main)
        .await
        .map_err(super::database)?;
        let reason: Option<String> = super::decode(row.try_get("reason"))?;

        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "MERCHANT_REPORT_STUDIO_SUSPENDED",
            "MERCHANT",
            &merchant_id.to_string(),
            Value::Null,
            json!({ "reason": body.reason, "checklist": body.checklist }),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;

        Ok(json!({
            "merchantId": merchant_id,
            "suspended": true,
            "reason": reason.unwrap_or_default(),
        }))
    })
}

/// `POST /report-engine/merchant-reports/:merchantId/resume`.
pub fn merchant_reports_resume<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    super::respond(request, async move {
        let principal = super::staff(principal)?;
        super::require(principal, MERCHANT_STUDIO_AUTHORITIES)?;
        let merchant_id = super::path_param(request.path(), MERCHANT_REPORTS_PATH_PREFIX)?;
        let actor = report_audit_actor(principal, request)?;
        let now = Utc::now();
        sqlx::query(
            "INSERT INTO merchant_report_studio_status \
                (merchant_id, suspended_at, suspended_by_user_id, reason, updated_at) \
             VALUES ($1, NULL, NULL, NULL, $2) \
             ON CONFLICT (merchant_id) DO UPDATE \
                SET suspended_at = NULL, suspended_by_user_id = NULL, reason = NULL, \
                    updated_at = EXCLUDED.updated_at",
        )
        .bind(merchant_id)
        .bind(now)
        .execute(&state.pools.main)
        .await
        .map_err(super::database)?;

        let mut tx = state.pools.main.begin().await.map_err(super::database)?;
        write_audit_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            "MERCHANT_REPORT_STUDIO_RESUMED",
            "MERCHANT",
            &merchant_id.to_string(),
            Value::Null,
            json!({ "resumedBy": actor.id }),
        )
        .await?;
        tx.commit().await.map_err(super::database)?;

        Ok(json!({ "merchantId": merchant_id, "suspended": false }))
    })
}

// ---------------------------------------------------------------------------------------------
// Pure helpers (input redaction, spec/chrome versions, default reconciliation)
// ---------------------------------------------------------------------------------------------

/// `SENSITIVE_INPUT_WORDS`.
const SENSITIVE_INPUT_WORDS: &[&str] = &[
    "pin",
    "password",
    "passwd",
    "passcode",
    "passphrase",
    "secret",
    "otp",
    "totp",
    "cvv",
    "cvc",
    "cvv2",
    "pan",
    "token",
    "apikey",
    "privatekey",
    "secretkey",
    "accesstoken",
    "refreshtoken",
    "clientsecret",
    "cardnumber",
    "mfacode",
    "credential",
    "credentials",
];

/// Split `camelCase` / `snake_case` / `kebab-case` into lowercase alphanumeric words, like the TS
/// `isSensitiveInputKey` replacements.
fn input_key_words(key: &str) -> Vec<String> {
    let first: Vec<char> = key.chars().collect();
    let mut spaced = String::with_capacity(key.len() + 4);
    for (index, character) in first.iter().enumerate() {
        if index > 0
            && (first[index - 1].is_ascii_lowercase() || first[index - 1].is_ascii_digit())
            && character.is_ascii_uppercase()
        {
            spaced.push(' ');
        }
        spaced.push(*character);
    }
    let second: Vec<char> = spaced.chars().collect();
    let mut split = String::with_capacity(spaced.len() + 4);
    for (index, character) in second.iter().enumerate() {
        if index > 0
            && index + 1 < second.len()
            && second[index - 1].is_ascii_uppercase()
            && character.is_ascii_uppercase()
            && second[index + 1].is_ascii_lowercase()
        {
            split.push(' ');
        }
        split.push(*character);
    }
    split
        .to_lowercase()
        .split(|character: char| !character.is_ascii_lowercase() && !character.is_ascii_digit())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `isSensitiveInputKey`: the whole key or any word/pair of words is a sensitive word.
fn is_sensitive_input_key(key: &str) -> bool {
    let words = input_key_words(key);
    if SENSITIVE_INPUT_WORDS.contains(&words.join("").as_str()) {
        return true;
    }
    for index in 0..words.len() {
        if SENSITIVE_INPUT_WORDS.contains(&words[index].as_str()) {
            return true;
        }
        if index + 1 < words.len()
            && SENSITIVE_INPUT_WORDS
                .contains(&format!("{}{}", words[index], words[index + 1]).as_str())
        {
            return true;
        }
    }
    false
}

/// `redactInputs`: the execution-audit input copy (sensitive values become `[REDACTED]`).
pub(crate) fn redact_inputs(inputs: &Value) -> Value {
    let Some(map) = inputs.as_object() else {
        return inputs.clone();
    };
    let mut output = Map::new();
    for (key, value) in map {
        if is_sensitive_input_key(key) {
            output.insert(key.clone(), Value::String("[REDACTED]".to_owned()));
        } else {
            output.insert(key.clone(), value.clone());
        }
    }
    Value::Object(output)
}

/// `Math.max(spec.report.version, (previous?.version ?? 0) + 1)` for a report save.
///
/// The deferred save transaction is its only caller once the verifier lands; unit-tested now.
#[allow(dead_code)]
fn next_report_version(requested: i32, previous: Option<i32>) -> i32 {
    let previous = previous.unwrap_or(0);
    requested.max(previous.saturating_add(1))
}

/// `Math.max(1, (previous?.version ?? 0) + 1)` for a chrome save.
///
/// The deferred chrome-save transaction is its only caller once the verifier lands; tested now.
#[allow(dead_code)]
fn next_chrome_version(previous: Option<i32>) -> i32 {
    previous.unwrap_or(0).saturating_add(1).max(1)
}

/// `reconcileReportChromeDefaults` revokes a default unless it is COMPATIBLE.
fn default_needs_revocation(compatibility_status: &str) -> bool {
    compatibility_status != "COMPATIBLE"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_table_matches_the_ts_router() {
        let routes = routes();
        assert_eq!(routes.len(), 16, "the TS adminReportEngine router writes");
        assert!(routes.iter().all(|route| route
            .policy
            .ts_origin
            .starts_with("core-back/api/internal/adminReportEngine.ts")));
        let execute = routes
            .iter()
            .find(|route| route.policy.path.ends_with("/catalog/:code/execute"))
            .expect("execute route");
        assert!(execute.policy.authorities.is_empty());
        assert_eq!(
            execute.policy.body,
            BodyRule::Json {
                limit: REPORT_ENGINE_JSON_LIMIT
            }
        );
    }

    #[test]
    fn report_and_chrome_versions_are_monotonic() {
        assert_eq!(next_report_version(7, None), 7);
        assert_eq!(next_report_version(1, Some(7)), 8);
        assert_eq!(next_report_version(9, Some(7)), 9);
        assert_eq!(next_chrome_version(None), 1);
        assert_eq!(next_chrome_version(Some(3)), 4);
        assert_eq!(next_chrome_version(Some(0)), 1);
    }

    #[test]
    fn compatibility_decides_default_revocation() {
        assert!(!default_needs_revocation("COMPATIBLE"));
        assert!(default_needs_revocation("NEEDS_MIGRATION"));
        assert!(default_needs_revocation("INVALID"));
    }

    #[test]
    fn sensitive_input_keys_follow_the_ts_word_rules() {
        for key in [
            "pinCode",
            "card_pin",
            "apiKey",
            "access_token",
            "merchantOTP",
            "cardNumber",
            "clientSecret",
            "credentials",
        ] {
            assert!(is_sensitive_input_key(key), "{key} should be redacted");
        }
        for key in [
            "spinCount",
            "merchantKeyName",
            "status",
            "period",
            "environment",
        ] {
            assert!(!is_sensitive_input_key(key), "{key} should survive");
        }
        let redacted = redact_inputs(&json!({
            "period": "2026-11-01..2026-11-30",
            "pinCode": "1234",
            "apiKey": "secret",
        }));
        assert_eq!(redacted["period"], "2026-11-01..2026-11-30");
        assert_eq!(redacted["pinCode"], "[REDACTED]");
        assert_eq!(redacted["apiKey"], "[REDACTED]");
    }

    #[test]
    fn checklists_are_filtered_by_the_action_allow_list() {
        let parsed = vec![
            "SPEC_VERIFIED".to_owned(),
            "NOT_A_KEY".to_owned(),
            "PUBLISH_AUTHORITY_CONFIRMED".to_owned(),
        ];
        assert_eq!(
            allowed_checklist(parsed.clone(), PUBLISH_CHECKLIST_KEYS),
            vec![
                "SPEC_VERIFIED".to_owned(),
                "PUBLISH_AUTHORITY_CONFIRMED".to_owned()
            ]
        );
        assert!(allowed_checklist(parsed, RECONCILE_CHECKLIST_KEYS).is_empty());
    }

    #[test]
    fn strict_bodies_reject_unknown_keys_and_bad_union_types() {
        let error =
            parse_verify_body(&json!({ "specJson": {}, "extra": 1 })).expect_err("unknown key");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_BODY");
        let details = error.details.expect("details");
        assert_eq!(details[0]["code"], "unrecognized_keys");

        let error = parse_verify_body(&json!({ "specJson": 5 })).expect_err("union");
        assert_eq!(error.details.expect("details")[0]["code"], "invalid_union");

        let error = parse_verify_body(&json!({})).expect_err("required");
        assert_eq!(error.details.expect("details")[0]["code"], "invalid_type");
    }

    #[test]
    fn chrome_override_requires_a_code_for_specific_mode() {
        let error = parse_execute_body(&json!({
            "chromeOverride": { "headerMode": "SPECIFIC_CHROME_CODE" }
        }))
        .expect_err("missing header code");
        let details = error.details.expect("details");
        assert_eq!(details[0]["code"], "custom");
        assert_eq!(details[0]["path"][0], "headerChromeCode");

        let error = parse_execute_body(&json!({
            "chromeOverride": { "headerMode": "SIDEWAYS" }
        }))
        .expect_err("invalid enum");
        assert_eq!(error.details.expect("details")[0]["code"], "invalid_value");

        let parsed = parse_execute_body(&json!({
            "locale": "ar",
            "chromeOverride": {
                "headerMode": "SPECIFIC_CHROME_CODE",
                "headerChromeCode": " platform-header-v1 ",
                "footerMode": "NONE"
            }
        }))
        .expect("valid override");
        assert_eq!(parsed.locale.as_deref(), Some("ar"));
        let chrome = parsed.chrome_override.expect("override");
        assert_eq!(
            chrome.header_chrome_code.as_deref(),
            Some("platform-header-v1")
        );
        assert_eq!(chrome.footer_mode.as_deref(), Some("NONE"));
    }

    #[test]
    fn justification_is_trimmed_before_length_checks() {
        let parsed = parse_override_body(&json!({
            "justification": "   a justified override  ",
            "allowedRoles": ["FINANCE"]
        }))
        .expect("trimmed reason");
        assert_eq!(parsed.justification, "a justified override");

        let error = parse_override_body(&json!({ "justification": "     short     " }))
            .expect_err("too short after trim");
        let details = error.details.expect("details");
        assert_eq!(details[0]["code"], "too_small");
    }

    #[test]
    fn base64_archive_size_matches_node_decoding() {
        // 4 alphabet characters decode to 3 bytes; whitespace and invalid characters are ignored.
        assert_eq!(base64_decoded_len("QUJD"), 3);
        assert_eq!(base64_decoded_len("QUJD\nRA=="), 4);
        assert_eq!(base64_decoded_len(""), 0);
        let oversized = "A".repeat(((MAX_ASSET_ZIP_BYTES + 8) / 3 * 4) as usize);
        let error = assert_asset_zip_size(Some(oversized.as_str())).expect_err("too large");
        assert_eq!(error.status, 413);
        assert_eq!(error.code, "REPORT_ASSET_ZIP_TOO_LARGE");
        assert!(assert_asset_zip_size(None).is_ok());
    }

    #[test]
    fn suspend_reason_requires_five_characters() {
        assert!(parse_suspend_body(&json!({ "reason": "abuse" })).is_ok());
        let error = parse_suspend_body(&json!({ "reason": "    bad    " })).expect_err("short");
        assert_eq!(error.details.expect("details")[0]["code"], "too_small");
    }

    #[test]
    fn chrome_save_body_defaults_and_strictness() {
        let parsed = parse_chrome_save_body(&json!({
            "specJson": {"spec_kind": "REPORT_CHROME"},
            "publish": true
        }))
        .expect("chrome body");
        assert!(parsed.publish);
        assert!(!parsed.make_default);
        assert!(parsed.assets_zip_base64.is_none());

        let error = parse_chrome_save_body(&json!({
            "specJson": {},
            "makeDefault": "yes"
        }))
        .expect_err("non-boolean makeDefault");
        assert_eq!(error.details.expect("details")[0]["code"], "invalid_type");
    }

    #[test]
    fn publish_body_filters_the_checklist_and_rejects_unknown_keys() {
        let checklist = parse_checklist_only_body(
            &json!({ "checklist": ["SPEC_VERIFIED", "CHROME_VERIFIED"] }),
            PUBLISH_CHECKLIST_KEYS,
        )
        .expect("checklist body");
        assert_eq!(checklist, vec!["SPEC_VERIFIED".to_owned()]);

        let error = parse_checklist_only_body(&json!({ "reason": "x" }), PUBLISH_CHECKLIST_KEYS)
            .expect_err("unknown key");
        assert_eq!(
            error.details.expect("details")[0]["code"],
            "unrecognized_keys"
        );
    }

    #[test]
    fn path_segment_reads_the_route_parameter() {
        assert_eq!(
            path_segment(
                "/internal/admin/report-engine/catalog/daily-volume/execute",
                CATALOG_PATH_PREFIX
            ),
            "daily-volume"
        );
        assert_eq!(path_segment("/elsewhere", CATALOG_PATH_PREFIX), "");
    }
}
