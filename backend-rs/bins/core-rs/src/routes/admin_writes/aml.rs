//! Admin AML / regulatory-reporting write routes (P7-T05, P8-T03).
//!
//! Port of the write half of the AML and reporting block of
//! `core-back/api/internal/admin.ts`:
//!
//! - AML screening match dispositions, the manual true-match escalation and the
//!   maker-checker case proposal.
//! - AML case evidence uploads through the shared object-storage vault.
//! - AML rules, reporting rules, rule→schema bindings and default schema bindings.
//! - The regulatory report schema registry (version, clone lineage, mapping hash, immutable
//!   after submission, XLSX template lifecycle).
//! - Regulatory report drafts, payload edits, output generation, approval, submission and
//!   acknowledgement.
//! - External filing adapters (maker-checker) and the filing dispatch.
//!
//! **Confidentiality contract.** The TypeScript core declares no per-route authority for these
//! handlers; each one calls `assertConfidential`, `assertAmlWrite` or `assertReportingAuthority`
//! itself. The route policies therefore keep an empty authority list (adding `aml:write` would
//! deny a role-only COMPLIANCE user and diverge from TS) and the gates are reproduced in
//! [`confidential`], [`aml_write`] and [`reporting_authority`]. AML data, evidence bytes, report
//! payloads, filing secrets and generated XML are never logged: only object/report ids appear in
//! an error log.
//!
//! **Authoring chain (implemented here, not a hand-off).**
//! The XSD compiler/blueprint validator, schema create/update/clone with a compiled XSD or a
//! staged XLSX template, XML/DOCX/XLSX validation previews with a `context`, XML/DOCX/XLSX
//! simulation (generated or template-backed), workbook preview, template upload/PUT/delete/
//! analysis (download is mounted by [`crate::routes::admin_aml`]), code-list preview and
//! `/generate-output` are all wired in this module.
//!
//! - `/report-schemas/:id/sample-context` supports every source: the stored `SCHEMA` sample and
//!   the derived `PAYMENT_ATTEMPT`/`AML_CASE`/`REGULATORY_REPORT` sources built by the sibling
//!   [`aml_context`] module (same canonical context as `/generate-output`). The actor, redacted
//!   field list and `REGULATORY_REPORT_SCHEMA_CONTEXT_SAMPLED` audit row match TS.
//! - Filing dispatch resolves the endpoint **once**, refuses every non-public answer and pins the
//!   HTTP client to the checked address (`pg-egress` + `reqwest::ClientBuilder::resolve`), so a
//!   re-resolving name cannot redirect the confidential report or the adapter secret to an
//!   internal host. Redirects are never followed and the answer is capped.
//! - Approval **execution** for `AML_RULE`, `REPORTING_RULE`, `REPORTING_RULE_SCHEMA_BINDING`,
//!   `REGULATORY_REPORT_SCHEMA`, `REGULATORY_REPORT` and `FILING_ADAPTER` belongs to
//!   `pg-gov-exec`; this module only proposes the requests and moves the subject state as the TS
//!   handlers do. `pg-gov-exec` currently executes only `AML_CASE` from this family.
//! - `write_support::create_approval_on` casts the mode/state parameters to `approval_mode` /
//!   `approval_state`, but the PostgreSQL enum types are `"ApprovalMode"` / `"ApprovalState"`.
//!   This module therefore carries its own [`create_approval_on`] with literal enum casts; the
//!   shared helper should be fixed by its owner.
//!
//! Everything that only needs SQL, the vault, approvals and the object-store control plane is
//! implemented exactly as TS: match dispositions, case proposal, evidence staging/binding, rule
//! and report lifecycle, filing-adapter maker-checker and the manual/HTTP submission record.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use futures_util::StreamExt;
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE, USER_AGENT};
use serde_json::{json, Map, Value};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row, Transaction};
use url::Url;
use uuid::Uuid;

use pg_domain_auth::Principal;
use pg_egress::{
    EgressError, EgressPolicy, HostAllowlist, ResolvedTarget, Resolver, SystemResolver,
};
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use pg_objstore::{
    build_storage_key, decrypt_pgos1, detect_mime, retention_until, seal_pgos1, validate_stage,
    BlobStore, BucketTier, DetectedKind, KekKeyring, ObjectCryptoMetadata, StorageNamespace,
};
use pg_types::DecimalJs;

use super::super::{write_support, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;
use pg_crypto::vault::{EnvironmentKeyResolver, Vault};

// The derived `sample-context` sources live in a sibling file; the `#[path]` keeps the module
// path stable without touching the `admin_writes` aggregator shared with other writers.
#[path = "aml_context.rs"]
mod aml_context;

/* --------------------------------------------------------------- constants */

/// Express `json({ limit: "1mb" })` for every JSON route in this module.
const JSON_LIMIT: u64 = 1_048_576;
/// `rawBody({ limit: "50mb" })` for the evidence upload.
const EVIDENCE_LIMIT: u64 = 52_428_800;
/// `MAX_AML_NOTE_CHARS` of the disposition / proposal bodies.
const MAX_NOTE_CHARS: usize = 2_000;
/// The filing response is stored up to this many characters (`RESPONSE_TEXT_CHARS`).
const FILING_RESPONSE_CHARS: usize = 4_000;
/// The default object-storage staging TTL (24 h, `OBJECT_STORAGE_STAGING_TTL_MS`).
const DEFAULT_STAGING_TTL_MS: i64 = 24 * 60 * 60 * 1000;
/// `MAX_COMPRESSED_BYTES`: a workbook template archive may not exceed 20 MB.
const XLSX_TEMPLATE_MAX_BYTES: usize = 20_000_000;
/// The claimed MIME type of a workbook template upload.
const XLSX_TEMPLATE_MIME: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

const AML_DISPOSITION_OPEN_CASE_STATUSES: [&str; 5] = [
    "OPEN",
    "IN_REVIEW",
    "PENDING_CHECKER",
    "FROZEN",
    "ESCALATED_STR",
];
const AML_RULE_TYPES: [&str; 7] = [
    "SINGLE_AMOUNT",
    "CUMULATIVE_WINDOW",
    "STRUCTURING",
    "RISK_TIER",
    "COUNTERPARTY_COUNTRY",
    "RAIL",
    "MERCHANT_DIRECT_AMOUNT",
];
const AML_RULE_ACTIONS: [&str; 4] = ["HOLD", "FLAG", "BLOCK", "CASE_ONLY"];
const AML_SEVERITIES: [&str; 4] = ["LOW", "MEDIUM", "HIGH", "CRITICAL"];
const REPORTING_TYPES: [&str; 4] = [
    "LARGE_TRANSACTION",
    "SUSPICIOUS_ACTIVITY",
    "PERIODIC_RETURN",
    "INCIDENT",
];
const REPORT_FORMATS: [&str; 3] = ["XML", "XLSX", "DOCX"];
const REPORTING_AUTHORITIES: [&str; 6] = [
    "report:approve",
    "report:review",
    "aml:write",
    "compliance:write",
    "approval:check",
    "approval:write",
];
const DISPOSITION_CHECKLIST: [&str; 4] = [
    "MATCH_DETAILS_REVIEWED",
    "IDENTITY_EVIDENCE_CHECKED",
    "DISPOSITION_RATIONALE_DOCUMENTED",
    "ESCALATION_PATH_CONFIRMED",
];
const CASE_PROPOSAL_CHECKLIST: [&str; 4] = [
    "EVIDENCE_REVIEWED",
    "SUBJECT_IDENTIFIED",
    "REGULATORY_OBLIGATION_ASSESSED",
    "CHECKER_INDEPENDENCE_CONFIRMED",
];
const AML_RULE_CHECKLIST: [&str; 4] = [
    "RULE_LOGIC_REVIEWED",
    "THRESHOLDS_VERIFIED",
    "REGULATORY_BASIS_DOCUMENTED",
    "CHECKER_INDEPENDENCE_CONFIRMED",
];
const REPORTING_PROMOTION_CHECKLIST: [&str; 4] = [
    "RULE_SCOPE_VERIFIED",
    "EFFECTIVE_DATE_VERIFIED",
    "APPROVAL_PATH_VERIFIED",
    "PROMOTION_ACKNOWLEDGED",
];
const SCHEMA_PROMOTION_CHECKLIST: [&str; 4] = [
    "SCHEMA_REVIEWED",
    "MAPPING_VALIDATED",
    "TEMPLATE_VERIFIED",
    "APPROVAL_PATH_CONFIRMED",
];
const SCHEMA_DEFAULT_CHECKLIST: [&str; 3] = [
    "SCHEMA_CONFIRMED",
    "BINDING_MATCH_VERIFIED",
    "APPROVAL_PATH_CONFIRMED",
];
const REPORT_SUBMIT_CHECKLIST: [&str; 4] = [
    "REPORT_APPROVED_VERIFIED",
    "AUTHORITY_REFERENCE_VERIFIED",
    "DEADLINE_VERIFIED",
    "PAYLOAD_DIGEST_VERIFIED",
];
const REPORT_ACK_CHECKLIST: [&str; 4] = [
    "AUTHORITY_RESPONSE_VERIFIED",
    "DECISION_RECORDED",
    "REJECTION_REASON_DOCUMENTED",
    "REPORT_CLOSURE_CONFIRMED",
];
const FILING_CREATE_CHECKLIST: [&str; 4] = [
    "ADAPTER_SCOPE_VERIFIED",
    "ENDPOINT_VERIFIED",
    "SECRET_HANDLING_CONFIRMED",
    "APPROVAL_PATH_CONFIRMED",
];
const FILING_UPDATE_CHECKLIST: [&str; 6] = [
    "ADAPTER_SCOPE_VERIFIED",
    "ENDPOINT_VERIFIED",
    "SECRET_HANDLING_CONFIRMED",
    "APPROVAL_PATH_CONFIRMED",
    "DISABLE_IMPACT_ACKNOWLEDGED",
    "REPORTING_CHANNEL_VERIFIED",
];
const REPORT_CREATE_CHECKLIST: [&str; 4] = [
    "REPORTING_RULE_VERIFIED",
    "PERIOD_VERIFIED",
    "CASE_LINKAGE_VERIFIED",
    "NOTES_REVIEWED",
];

/* --------------------------------------------------------------- route table */

fn route(
    method: &str,
    path: &str,
    ts_origin: &str,
    body: BodyRule,
    handler: super::super::CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Admin, Authn::Session, ts_origin).body(body),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

fn json_route(
    method: &str,
    path: &str,
    ts_origin: &str,
    handler: super::super::CustomHandler,
) -> MountedRoute {
    route(
        method,
        path,
        ts_origin,
        BodyRule::Json { limit: JSON_LIMIT },
        handler,
    )
}

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        /* AML cases and screening matches */
        json_route(
            "POST",
            "/internal/admin/aml/matches/:id/disposition",
            "core-back/api/internal/admin.ts:8014",
            match_disposition,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/cases/:id/propose",
            "core-back/api/internal/admin.ts:8431",
            case_propose,
        ),
        route(
            "POST",
            "/internal/admin/aml/cases/:id/evidence",
            "core-back/api/internal/admin.ts:8495",
            BodyRule::Raw {
                limit: EVIDENCE_LIMIT,
            },
            case_evidence_upload,
        ),
        /* AML and reporting rules */
        json_route(
            "POST",
            "/internal/admin/aml/rules",
            "core-back/api/internal/admin.ts:8755",
            rule_create,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/reporting-rules",
            "core-back/api/internal/admin.ts:8863",
            reporting_rule_create,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/reporting-rules/:id/promote",
            "core-back/api/internal/admin.ts:8918",
            reporting_rule_promote,
        ),
        json_route(
            "PUT",
            "/internal/admin/aml/reporting-rules/:id/schema-bindings",
            "core-back/api/internal/admin.ts:10017",
            rule_schema_bindings,
        ),
        json_route(
            "PUT",
            "/internal/admin/aml/report-schema-defaults",
            "core-back/api/internal/admin.ts:10137",
            schema_default_binding,
        ),
        /* regulatory report schema registry */
        json_route(
            "POST",
            "/internal/admin/aml/report-schemas",
            "core-back/api/internal/admin.ts:9776",
            schema_create,
        ),
        json_route(
            "PUT",
            "/internal/admin/aml/report-schemas/:id",
            "core-back/api/internal/admin.ts:9263",
            schema_update,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/report-schemas/:id/clone",
            "core-back/api/internal/admin.ts:9365",
            schema_clone,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/report-schemas/:id/code-lists/preview",
            "core-back/api/internal/admin.ts:9558",
            schema_code_lists,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/report-schemas/:id/compile",
            "core-back/api/internal/admin.ts:9875",
            schema_compile,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/report-schemas/:id/promote",
            "core-back/api/internal/admin.ts:9939",
            schema_promote,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/report-schemas/:id/sample-context",
            "core-back/api/internal/admin.ts:9500",
            schema_sample_context,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/report-schemas/:id/simulate",
            "core-back/api/internal/admin.ts:9906",
            schema_simulate,
        ),
        json_route(
            "PUT",
            "/internal/admin/aml/report-schemas/:id/template",
            "core-back/api/internal/admin.ts:9706",
            schema_template_put,
        ),
        json_route(
            "DELETE",
            "/internal/admin/aml/report-schemas/:id/template",
            "core-back/api/internal/admin.ts:9652",
            schema_template_delete,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/report-schemas/:id/template/analyze",
            "core-back/api/internal/admin.ts:9586",
            schema_template_analyze,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/report-schemas/:id/template/upload",
            "core-back/api/internal/admin.ts:9599",
            schema_template_upload,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/report-schemas/:id/validate",
            "core-back/api/internal/admin.ts:9469",
            schema_validate_one,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/report-schemas/:id/workbook/preview",
            "core-back/api/internal/admin.ts:9758",
            schema_workbook_preview,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/report-schemas/validate",
            "core-back/api/internal/admin.ts:9443",
            schema_validate,
        ),
        /* regulatory reports */
        json_route(
            "POST",
            "/internal/admin/aml/reports",
            "core-back/api/internal/admin.ts:10787",
            report_create,
        ),
        json_route(
            "PATCH",
            "/internal/admin/aml/reports/:id/payload",
            "core-back/api/internal/admin.ts:10250",
            report_payload_update,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/reports/:id/generate-output",
            "core-back/api/internal/admin.ts:10321",
            report_generate_output,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/reports/:id/request-approval",
            "core-back/api/internal/admin.ts:10442",
            report_request_approval,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/reports/:id/submit",
            "core-back/api/internal/admin.ts:10825",
            report_submit,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/reports/:id/acknowledge",
            "core-back/api/internal/admin.ts:10871",
            report_acknowledge,
        ),
        json_route(
            "POST",
            "/internal/admin/aml/reports/:id/file",
            "core-back/api/internal/admin.ts:20894",
            report_file,
        ),
        /* external filing adapters */
        json_route(
            "POST",
            "/internal/admin/aml/filing-adapters",
            "core-back/api/internal/admin.ts:20754",
            filing_adapter_create,
        ),
        json_route(
            "PATCH",
            "/internal/admin/aml/filing-adapters/:id",
            "core-back/api/internal/admin.ts:20816",
            filing_adapter_patch,
        ),
        json_route(
            "DELETE",
            "/internal/admin/aml/filing-adapters/:id",
            "core-back/api/internal/admin.ts:20861",
            filing_adapter_delete,
        ),
    ]
}

/* ------------------------------------------------------------ handler glue */

/// Wrap an async implementation that owns its payload read.
macro_rules! route_handler {
    ($wrapper:ident, $implementation:ident) => {
        fn $wrapper<'a>(
            state: &'a AppState,
            request: &'a HttpRequest,
            principal: Option<&'a Principal>,
            payload: Payload,
        ) -> HandlerFuture<'a> {
            Box::pin(async move {
                match $implementation(state, request, principal, payload).await {
                    Ok(response) => response,
                    Err(error) => crate::http::error_response(request, error),
                }
            })
        }
    };
}

route_handler!(match_disposition, match_disposition_impl);
route_handler!(case_propose, case_propose_impl);
route_handler!(case_evidence_upload, case_evidence_upload_impl);
route_handler!(rule_create, rule_create_impl);
route_handler!(reporting_rule_create, reporting_rule_create_impl);
route_handler!(reporting_rule_promote, reporting_rule_promote_impl);
route_handler!(rule_schema_bindings, rule_schema_bindings_impl);
route_handler!(schema_default_binding, schema_default_binding_impl);
route_handler!(schema_create, schema_create_impl);
route_handler!(schema_update, schema_update_impl);
route_handler!(schema_clone, schema_clone_impl);
route_handler!(schema_code_lists, schema_code_lists_impl);
route_handler!(schema_compile, schema_compile_impl);
route_handler!(schema_promote, schema_promote_impl);
route_handler!(schema_sample_context, schema_sample_context_impl);
route_handler!(schema_simulate, schema_simulate_impl);
route_handler!(schema_template_put, schema_template_put_impl);
route_handler!(schema_template_delete, schema_template_delete_impl);
route_handler!(schema_template_analyze, schema_template_analyze_impl);
route_handler!(schema_template_upload, schema_template_upload_impl);
route_handler!(schema_validate_one, schema_validate_one_impl);
route_handler!(schema_workbook_preview, schema_workbook_preview_impl);
route_handler!(schema_validate, schema_validate_impl);
route_handler!(report_create, report_create_impl);
route_handler!(report_payload_update, report_payload_update_impl);
route_handler!(report_generate_output, report_generate_output_impl);
route_handler!(report_request_approval, report_request_approval_impl);
route_handler!(report_submit, report_submit_impl);
route_handler!(report_acknowledge, report_acknowledge_impl);
route_handler!(report_file, report_file_impl);
route_handler!(filing_adapter_create, filing_adapter_create_impl);
route_handler!(filing_adapter_patch, filing_adapter_patch_impl);
route_handler!(filing_adapter_delete, filing_adapter_delete_impl);

/* ------------------------------------------------------------ auth gates */

fn principal_of(principal: Option<&Principal>) -> Result<&Principal, ApiError> {
    principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })
}

fn has_confidential_aml_access(principal: &Principal) -> bool {
    let role = principal
        .role
        .as_deref()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if role == "COMPLIANCE" || role == "MLRO" {
        return true;
    }
    principal
        .authorities
        .iter()
        .any(|authority| authority == "*" || authority == "aml:read" || authority == "aml:write")
}

/// `assertConfidential`.
fn confidential(principal: Option<&Principal>) -> Result<&Principal, ApiError> {
    let principal = principal_of(principal)?;
    if has_confidential_aml_access(principal) {
        Ok(principal)
    } else {
        Err(ApiError::new(
            403,
            "AML_CONFIDENTIAL_ROLE_REQUIRED",
            "This resource is restricted to compliance roles",
        ))
    }
}

/// `assertAmlWrite`: the confidential gate plus a write authority.
fn aml_write(principal: Option<&Principal>) -> Result<&Principal, ApiError> {
    let principal = confidential(principal)?;
    let role = principal
        .role
        .as_deref()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if role == "COMPLIANCE" || role == "MLRO" {
        return Ok(principal);
    }
    if principal.authorities.iter().any(|authority| {
        authority == "*" || authority == "aml:write" || authority == "compliance:write"
    }) {
        Ok(principal)
    } else {
        Err(ApiError::new(
            403,
            "AML_WRITE_AUTHORITY_REQUIRED",
            "Changing AML material requires a compliance write authority",
        ))
    }
}

/// `assertReportingAuthority`.
fn reporting_authority(principal: Option<&Principal>) -> Result<&Principal, ApiError> {
    let principal = confidential(principal)?;
    let role = principal
        .role
        .as_deref()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if role == "COMPLIANCE" || role == "MLRO" {
        return Ok(principal);
    }
    if principal.authorities.iter().any(|authority| {
        authority == "*"
            || REPORTING_AUTHORITIES
                .iter()
                .any(|allowed| authority == allowed)
    }) {
        Ok(principal)
    } else {
        Err(ApiError::new(
            403,
            "REPORTING_AUTHORITY_REQUIRED",
            "A reporting action requires an MLRO / compliance authority",
        ))
    }
}

/// `actorFromRequest`: a human staff principal that may be a maker.
fn actor_from_request(
    principal: &Principal,
    request: &HttpRequest,
) -> Result<write_support::AuditActor, ApiError> {
    let id = principal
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
    Ok(write_support::AuditActor {
        id,
        role,
        email: None,
        merchant_id: principal
            .merchant_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok()),
        request_id: crate::http::request_id(request),
        client_ip: write_support::client_ip(request),
        user_agent: request
            .headers()
            .get("x-client-user-agent")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
    })
}

fn audit_enabled(state: &AppState) -> bool {
    state.pools.audit.is_some()
}

/// `writeAudit` through the shared helper, in its own transaction.
async fn write_audit_only(
    state: &AppState,
    actor: &write_support::AuditActor,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before: Value,
    after: Value,
) -> Result<(), ApiError> {
    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    write_support::write_audit_on(
        &mut transaction,
        actor,
        audit_enabled(state),
        action,
        entity_type,
        entity_id,
        before,
        after,
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)
}

/// Insert a `PENDING_REVIEW` `STANDARD` approval request.
///
/// This is the `create_approval_on` shape of `write_support`, but the approval mode/state are
/// literals: `approval_requests.mode` and `.state` are PostgreSQL enum types, and every route in
/// this module only ever proposes a standard four-eyes review. `base_version` is always absent.
#[allow(clippy::too_many_arguments)]
async fn create_approval_on(
    connection: &mut sqlx::PgConnection,
    maker_user_id: Uuid,
    subject_type: &str,
    subject_id: &str,
    payload_diff_json: Value,
    maker_reason: Option<&str>,
    mode: &str,
    base_version: Option<i32>,
    expires_at: Option<DateTime<Utc>>,
    state: &str,
) -> Result<Uuid, ApiError> {
    if mode != "STANDARD" || state != "PENDING_REVIEW" {
        return Err(ApiError::server_error());
    }
    write_support::create_approval_on(
        connection,
        maker_user_id,
        subject_type,
        subject_id,
        payload_diff_json,
        maker_reason,
        mode,
        base_version,
        expires_at,
        state,
    )
    .await
}

/* -------------------------------------------------------- request helpers */

fn json_response(status: u16, value: &Value) -> HttpResponse {
    let status = ntex::http::StatusCode::from_u16(status).unwrap_or(ntex::http::StatusCode::OK);
    HttpResponse::builder(status)
        .content_type("application/json; charset=utf-8")
        .body(value.to_string())
}

fn ok(value: Value) -> Result<HttpResponse, ApiError> {
    Ok(super::super::common::json_ok(&value))
}

fn accepted(value: Value) -> Result<HttpResponse, ApiError> {
    Ok(json_response(202, &value))
}

fn created(value: Value) -> Result<HttpResponse, ApiError> {
    Ok(json_response(201, &value))
}

fn invalid_body(message: &str) -> ApiError {
    ApiError::new(400, "INVALID_BODY", message)
}

fn invalid_field(path: &str, code: &str, message: &str) -> ApiError {
    ApiError::new(400, "INVALID_BODY", message)
        .with_details(json!([{ "path": path, "code": code, "message": message }]))
}

fn not_found(code: &str, message: &str) -> ApiError {
    ApiError::new(404, code, message)
}

fn conflict(code: &str, message: &str) -> ApiError {
    ApiError::new(409, code, message)
}

fn now_naive() -> NaiveDateTime {
    Utc::now().naive_utc()
}

fn plus_days(days: i64) -> DateTime<Utc> {
    Utc::now() + chrono::Duration::days(days)
}

/// `Date#toISOString()` for a `timestamp(3)` column.
fn iso_naive(value: NaiveDateTime) -> String {
    value
        .and_utc()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn json_opt_date(value: Option<NaiveDateTime>) -> Value {
    value.map_or(Value::Null, |value| Value::String(iso_naive(value)))
}

fn decode_error(column: &str) -> ApiError {
    tracing::error!(column, "admin AML write row could not be decoded");
    ApiError::server_error()
}

fn get<'r, T>(row: &'r PgRow, name: &str) -> Result<T, ApiError>
where
    T: sqlx::Decode<'r, Postgres> + sqlx::Type<Postgres>,
{
    row.try_get(name).map_err(|_| decode_error(name))
}

fn opt_get<'r, T>(row: &'r PgRow, name: &str) -> Result<Option<T>, ApiError>
where
    T: sqlx::Decode<'r, Postgres> + sqlx::Type<Postgres>,
{
    get::<Option<T>>(row, name)
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(database) if database.code().as_deref() == Some("23505"))
}

/// Parse the JSON body; an absent body is `Null` (the callers that accept `?? {}` map it).
async fn read_json(payload: Payload) -> Result<Value, ApiError> {
    let bytes = crate::http::read_payload(payload, JSON_LIMIT).await?;
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    crate::http::parse_json_body(&bytes)
}

fn require_object(body: Value) -> Result<Map<String, Value>, ApiError> {
    match body {
        Value::Object(map) => Ok(map),
        Value::Null => Err(invalid_field("", "invalid_type", "Required")),
        _ => Err(invalid_field("", "invalid_type", "Expected object")),
    }
}

fn optional_object(body: &Value) -> Result<Map<String, Value>, ApiError> {
    match body {
        Value::Object(map) => Ok(map.clone()),
        Value::Null => Ok(Map::new()),
        _ => Err(invalid_field("", "invalid_type", "Expected object")),
    }
}

fn reject_unknown(map: &Map<String, Value>, allowed: &[&str]) -> Result<(), ApiError> {
    let unknown: Vec<&str> = map
        .keys()
        .map(String::as_str)
        .filter(|key| !allowed.contains(key))
        .collect();
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(
            ApiError::new(400, "INVALID_BODY", "Unrecognized key(s) in object").with_details(
                json!([{
                    "path": [],
                    "code": "unrecognized_keys",
                    "message": format!("Unrecognized key(s) in object: {}", unknown.join(", ")),
                }]),
            ),
        )
    }
}

fn require_str(
    map: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
) -> Result<String, ApiError> {
    let value = map
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_field(key, "invalid_type", "Required"))?;
    let length = value.chars().count();
    if length < min {
        return Err(invalid_field(
            key,
            "too_small",
            &format!("String must contain at least {min} character(s)"),
        ));
    }
    if length > max {
        return Err(invalid_field(
            key,
            "too_big",
            &format!("String must contain at most {max} character(s)"),
        ));
    }
    Ok(value.to_owned())
}

fn optional_str(
    map: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
) -> Result<Option<String>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::String(value)) => {
            let length = value.chars().count();
            if length < min {
                return Err(invalid_field(
                    key,
                    "too_small",
                    &format!("String must contain at least {min} character(s)"),
                ));
            }
            if length > max {
                return Err(invalid_field(
                    key,
                    "too_big",
                    &format!("String must contain at most {max} character(s)"),
                ));
            }
            Ok(Some(value.clone()))
        }
        Some(_) => Err(invalid_field(key, "invalid_type", "Expected string")),
    }
}

fn require_enum(map: &Map<String, Value>, key: &str, allowed: &[&str]) -> Result<String, ApiError> {
    let value = map
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_field(key, "invalid_type", "Required"))?;
    if allowed.contains(&value) {
        Ok(value.to_owned())
    } else {
        Err(invalid_field(
            key,
            "invalid_value",
            &format!(
                "Invalid enum value. Expected one of {}",
                allowed.join(" | ")
            ),
        ))
    }
}

fn optional_enum(
    map: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
) -> Result<Option<String>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::String(value)) if allowed.contains(&value.as_str()) => Ok(Some(value.clone())),
        Some(_) => Err(invalid_field(
            key,
            "invalid_value",
            &format!(
                "Invalid enum value. Expected one of {}",
                allowed.join(" | ")
            ),
        )),
    }
}

fn optional_bool(map: &Map<String, Value>, key: &str) -> Result<Option<bool>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(invalid_field(key, "invalid_type", "Expected boolean")),
    }
}

fn bool_default(map: &Map<String, Value>, key: &str, default: bool) -> Result<bool, ApiError> {
    Ok(optional_bool(map, key)?.unwrap_or(default))
}

fn optional_i64(
    map: &Map<String, Value>,
    key: &str,
    min: i64,
    max: i64,
) -> Result<Option<i64>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Number(number)) => {
            let value = number
                .as_i64()
                .ok_or_else(|| invalid_field(key, "invalid_type", "Expected integer"))?;
            if value < min {
                return Err(invalid_field(
                    key,
                    "too_small",
                    &format!("Number must be greater than or equal to {min}"),
                ));
            }
            if value > max {
                return Err(invalid_field(
                    key,
                    "too_big",
                    &format!("Number must be less than or equal to {max}"),
                ));
            }
            Ok(Some(value))
        }
        Some(_) => Err(invalid_field(key, "invalid_type", "Expected number")),
    }
}

fn optional_record(
    map: &Map<String, Value>,
    key: &str,
) -> Result<Option<Map<String, Value>>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Object(inner)) => {
            for (name, _) in inner {
                if name.chars().count() > 64 {
                    return Err(invalid_field(
                        key,
                        "too_big",
                        "Record keys must contain at most 64 characters",
                    ));
                }
            }
            Ok(Some(inner.clone()))
        }
        Some(_) => Err(invalid_field(key, "invalid_type", "Expected object")),
    }
}

fn optional_string_array(
    map: &Map<String, Value>,
    key: &str,
    max_items: usize,
    max_chars: usize,
) -> Result<Option<Vec<String>>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Array(items)) => {
            if items.len() > max_items {
                return Err(invalid_field(
                    key,
                    "too_big",
                    &format!("Array must contain at most {max_items} element(s)"),
                ));
            }
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                let text = item
                    .as_str()
                    .ok_or_else(|| invalid_field(key, "invalid_type", "Expected string"))?;
                if text.chars().count() > max_chars {
                    return Err(invalid_field(key, "too_big", "String is too long"));
                }
                values.push(text.to_owned());
            }
            Ok(Some(values))
        }
        Some(_) => Err(invalid_field(key, "invalid_type", "Expected array")),
    }
}

fn checklist(
    map: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
) -> Result<Vec<String>, ApiError> {
    let entries = optional_string_array(map, key, 10, 64)?.unwrap_or_default();
    Ok(entries
        .into_iter()
        .filter(|entry| allowed.contains(&entry.as_str()))
        .collect())
}

/// A `z.array(z.enum([...]))` checklist: an entry outside the enum is a validation error.
fn enum_checklist(
    map: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
) -> Result<Vec<String>, ApiError> {
    let entries = optional_string_array(map, key, 10, 64)?.unwrap_or_default();
    if entries
        .iter()
        .any(|entry| !allowed.contains(&entry.as_str()))
    {
        return Err(invalid_field(
            key,
            "invalid_value",
            "Invalid checklist entry",
        ));
    }
    Ok(entries)
}

fn tail_segments(request: &HttpRequest, prefix: &str) -> Result<Vec<String>, ApiError> {
    let path = request.path();
    let rest = path
        .strip_prefix(prefix)
        .ok_or_else(ApiError::server_error)?;
    let segments: Vec<String> = rest
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
        .collect();
    if segments.is_empty() {
        return Err(ApiError::server_error());
    }
    Ok(segments)
}

fn id_param(raw: &str) -> Result<Uuid, ApiError> {
    if raw.is_empty()
        || raw.len() > 64
        || !raw.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
    {
        return Err(invalid_body("The id parameter is invalid"));
    }
    Uuid::parse_str(raw).map_err(|_| invalid_body("The id parameter is not a UUID"))
}

fn path_id(request: &HttpRequest, prefix: &str, index: usize) -> Result<Uuid, ApiError> {
    let segments = tail_segments(request, prefix)?;
    let raw = segments.get(index).ok_or_else(ApiError::server_error)?;
    id_param(raw)
}

/* ------------------------------------------------------------- base64 */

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

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    let value_of = |byte: u8| -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut output = Vec::with_capacity(cleaned.len() * 3 / 4);
    for chunk in cleaned.chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        let a = value_of(chunk[0])?;
        let b = value_of(chunk[1])?;
        output.push((a << 2) | (b >> 4));
        if let Some(&third) = chunk.get(2) {
            if third != b'=' {
                let c = value_of(third)?;
                output.push(((b & 0x0f) << 4) | (c >> 2));
                if let Some(&fourth) = chunk.get(3) {
                    if fourth != b'=' {
                        let d = value_of(fourth)?;
                        output.push(((c & 0x03) << 6) | d);
                    }
                }
            }
        }
    }
    Some(output)
}

/// `Buffer.from(value, "base64url")`.
fn base64url_decode(text: &str) -> Option<Vec<u8>> {
    let normalised: String = text
        .chars()
        .map(|character| match character {
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .collect();
    let padded = match normalised.len() % 4 {
        0 => normalised,
        2 => format!("{normalised}=="),
        3 => format!("{normalised}="),
        _ => return None,
    };
    base64_decode(&padded)
}

/* ------------------------------------------------------------- vault */

fn vault() -> Vault<EnvironmentKeyResolver> {
    Vault::new(EnvironmentKeyResolver::from_process_env())
}

fn context_encrypt(key_id: &str, plaintext: &str) -> Result<String, ApiError> {
    vault().encrypt_secret(plaintext, key_id).map_err(|error| {
        tracing::error!(key = key_id, error = %error, "vault encryption failed");
        ApiError::server_error()
    })
}

fn context_decrypt(key_id: &str, payload: &str) -> Result<String, ApiError> {
    vault().decrypt_secret(payload).map_err(|error| {
        tracing::error!(key = key_id, error = %error, "vault decryption failed");
        ApiError::server_error()
    })
}

/// `readRegulatoryReportPayload`: a legacy plaintext JSON object, otherwise the encrypted form.
fn read_report_payload(ciphertext: Option<&str>) -> Result<Value, ApiError> {
    let Some(ciphertext) = ciphertext else {
        return Ok(json!({}));
    };
    if let Ok(value) = serde_json::from_str::<Value>(ciphertext) {
        if value.is_object() {
            return Ok(value);
        }
    }
    let plain = context_decrypt("reporting-payload", ciphertext).map_err(|_| {
        conflict(
            "REPORT_PAYLOAD_UNREADABLE",
            "The stored report payload cannot be read",
        )
    })?;
    let parsed = serde_json::from_str::<Value>(&plain).map_err(|_| {
        conflict(
            "REPORT_PAYLOAD_UNREADABLE",
            "The stored report payload cannot be read",
        )
    })?;
    if parsed.is_object() {
        Ok(parsed)
    } else {
        Err(conflict(
            "REPORT_PAYLOAD_UNREADABLE",
            "The stored report payload cannot be read",
        ))
    }
}

/* ------------------------------------------------------------- AML matches */

/// `CONFIRMED_MATCH_SEVERITY`.
fn confirmed_match_severity(list_type: &str) -> &'static str {
    match list_type {
        "SANCTIONS" => "CRITICAL",
        _ => "HIGH",
    }
}

/// `severitySlaHours`.
fn severity_sla_hours(severity: &str) -> i64 {
    match severity {
        "CRITICAL" => 4,
        "HIGH" => 24,
        "MEDIUM" => 72,
        _ => 120,
    }
}

async fn match_disposition_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    aml_write(principal)?;
    let id = path_id(request, "/internal/admin/aml/matches/", 0)?;
    let body = require_object(read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "disposition",
            "notes",
            "suppressFuture",
            "suppressUntil",
            "checklist",
        ],
    )?;
    let disposition = require_enum(
        &body,
        "disposition",
        &["FALSE_POSITIVE", "TRUE_MATCH", "ESCALATED"],
    )?;
    let notes = optional_str(&body, "notes", 0, MAX_NOTE_CHARS)?
        .unwrap_or_default()
        .trim()
        .to_owned();
    if notes.chars().count() < 3 {
        return Err(ApiError::new(
            400,
            "AML_DISPOSITION_REASON_REQUIRED",
            "A written rationale is required for every disposition",
        ));
    }
    let suppress_future = bool_default(&body, "suppressFuture", false)?;
    let suppress_until = match body.get("suppressUntil") {
        None => None,
        Some(Value::String(value)) => {
            if !is_iso_date(value) {
                return Err(invalid_field(
                    "suppressUntil",
                    "invalid_format",
                    "Invalid date",
                ));
            }
            Some(value.clone())
        }
        Some(_) => {
            return Err(invalid_field(
                "suppressUntil",
                "invalid_type",
                "Expected string",
            ))
        }
    };
    if suppress_future && disposition != "FALSE_POSITIVE" {
        return Err(ApiError::new(
            400,
            "AML_SUPPRESSION_NOT_ALLOWED",
            "Only a false positive can be suppressed",
        ));
    }
    if suppress_future && suppress_until.is_none() {
        return Err(ApiError::new(
            400,
            "AML_SUPPRESSION_EXPIRY_REQUIRED",
            "A suppression must have an expiry date",
        ));
    }
    let suppress_until_date = match suppress_until.as_deref() {
        None => None,
        Some(value) => {
            let date = NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .map_err(|_| invalid_field("suppressUntil", "invalid_format", "Invalid date"))?;
            let end_of_day = date
                .and_hms_opt(23, 59, 59)
                .ok_or_else(|| invalid_field("suppressUntil", "invalid_format", "Invalid date"))?
                .and_utc()
                + chrono::Duration::milliseconds(999);
            if end_of_day <= Utc::now() {
                return Err(ApiError::new(
                    400,
                    "AML_SUPPRESSION_EXPIRY_INVALID",
                    "The suppression expiry must be in the future",
                ));
            }
            Some(date)
        }
    };
    let checklist = enum_checklist(&body, "checklist", &DISPOSITION_CHECKLIST)?;
    let actor = actor_from_request(principal_of(principal)?, request)?;

    let match_row = sqlx::query(
        "SELECT m.id, m.screening_id, m.list_type::text AS list_type, m.matched_name, m.score, \
                m.disposition::text AS disposition, \
                s.subject_type::text AS subject_type, s.subject_id \
         FROM aml_screening_matches m JOIN aml_screenings s ON s.id = m.screening_id \
         WHERE m.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        not_found(
            "SCREENING_MATCH_NOT_FOUND",
            "The screening match does not exist",
        )
    })?;
    let screening_id: Uuid = get(&match_row, "screening_id")?;
    let list_type: String = get(&match_row, "list_type")?;
    let matched_name: String = get(&match_row, "matched_name")?;
    let score: rust_decimal::Decimal = get(&match_row, "score")?;
    let previous_disposition: String = get(&match_row, "disposition")?;
    let subject_type: String = get(&match_row, "subject_type")?;
    let subject_id: String = get(&match_row, "subject_id")?;
    let now = Utc::now();

    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let updated = sqlx::query(
        "UPDATE aml_screening_matches \
         SET disposition = $2::text::\"AmlMatchDisposition\", disposition_by = $3::uuid, \
             disposition_notes = $4, suppress_future = $5, suppress_until = $6::date, \
             updated_at = now() \
         WHERE id = $1 \
         RETURNING disposition::text AS disposition",
    )
    .bind(id)
    .bind(&disposition)
    .bind(actor.id)
    .bind(&notes)
    .bind(suppress_future)
    .bind(suppress_until_date)
    .fetch_one(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    let updated_disposition: String = get(&updated, "disposition")?;

    let aml_case_id = if disposition == "TRUE_MATCH" {
        Some(
            apply_manual_true_match(
                &mut transaction,
                ManualMatch {
                    match_id: id,
                    screening_id,
                    list_type: &list_type,
                    matched_name: &matched_name,
                    score,
                    subject_type: &subject_type,
                    subject_id: &subject_id,
                    notes: &notes,
                    actor: &actor,
                    audit_outbox_enabled: audit_enabled(state),
                    now,
                },
            )
            .await?,
        )
    } else {
        None
    };

    write_support::write_audit_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "AML_SCREENING_MATCH_DISPOSITIONED",
        "AML_SCREENING_MATCH",
        &id.to_string(),
        json!({ "disposition": previous_disposition }),
        json!({
            "disposition": updated_disposition,
            "notes": notes,
            "suppressFuture": suppress_future,
            "suppressUntil": suppress_until,
            "checklist": checklist,
            "amlCaseId": aml_case_id,
        }),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    ok(json!({
        "id": id,
        "disposition": updated_disposition,
        "amlCaseId": aml_case_id,
    }))
}

struct ManualMatch<'a> {
    match_id: Uuid,
    screening_id: Uuid,
    list_type: &'a str,
    matched_name: &'a str,
    score: rust_decimal::Decimal,
    subject_type: &'a str,
    subject_id: &'a str,
    notes: &'a str,
    actor: &'a write_support::AuditActor,
    audit_outbox_enabled: bool,
    now: DateTime<Utc>,
}

/// `applyManualTrueMatch`: idempotent per screening, opens the case and suspends an active merchant.
async fn apply_manual_true_match(
    transaction: &mut Transaction<'_, Postgres>,
    input: ManualMatch<'_>,
) -> Result<Uuid, ApiError> {
    let existing = sqlx::query(
        "SELECT id FROM aml_cases WHERE screening_id = $1 \
         AND status::text = ANY($2::text[]) LIMIT 1",
    )
    .bind(input.screening_id)
    .bind(
        AML_DISPOSITION_OPEN_CASE_STATUSES
            .iter()
            .map(|value| (*value).to_owned())
            .collect::<Vec<String>>(),
    )
    .fetch_optional(&mut **transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(row) = existing {
        return get::<Uuid>(&row, "id");
    }
    let severity = confirmed_match_severity(input.list_type);
    let case_id = pg_types::new_v7();
    let sla_due_at = input.now.naive_utc() + chrono::Duration::hours(severity_sla_hours(severity));
    sqlx::query(
        "INSERT INTO aml_cases \
         (id, created_at, updated_at, subject_type, subject_id, trigger_reason, severity, \
          severity_inputs_json, screening_id, status, sla_due_at, confidential, reviewer_notes) \
         VALUES ($1::uuid, $2, $2, $3::text::\"AmlSubjectType\", $4, $5, $6::text::\"AmlSeverity\", \
                 $7::jsonb, $8::uuid, 'OPEN'::\"AmlCaseStatus\", $9, true, $10)",
    )
    .bind(case_id)
    .bind(now_naive())
    .bind(input.subject_type)
    .bind(input.subject_id)
    .bind(format!("MANUAL_TRUE_MATCH:{}", input.list_type))
    .bind(severity)
    .bind(json!({
        "matchId": input.match_id,
        "listType": input.list_type,
        "matchedName": input.matched_name,
        "score": DecimalJs(input.score).to_string(),
        "dispositionNotes": input.notes,
    }))
    .bind(input.screening_id)
    .bind(sla_due_at)
    .bind(input.notes)
    .execute(&mut **transaction)
    .await
    .map_err(crate::routes::common::database_error)?;

    if input.subject_type == "MERCHANT" {
        let merchant =
            sqlx::query("SELECT id, status::text AS status FROM merchants WHERE id = $1::uuid")
                .bind(input.subject_id)
                .fetch_optional(&mut **transaction)
                .await
                .map_err(crate::routes::common::database_error)?;
        if let Some(row) = merchant {
            let status: String = get(&row, "status")?;
            let merchant_id: Uuid = get(&row, "id")?;
            if status == "ACTIVE" {
                sqlx::query(
                    "UPDATE merchants SET status = 'SUSPENDED'::\"MerchantStatus\", \
                            suspended_at = $2, suspension_reason_code = 'AML', \
                            suspension_notes = 'A manually confirmed watch-list match was recorded.', \
                            updated_at = now() \
                     WHERE id = $1::uuid",
                )
                .bind(merchant_id)
                .bind(input.now.naive_utc())
                .execute(&mut **transaction)
                .await
                .map_err(crate::routes::common::database_error)?;
                write_support::write_audit_on(
                    transaction,
                    input.actor,
                    input.audit_outbox_enabled,
                    "MERCHANT_SUSPENDED",
                    "MERCHANT",
                    &merchant_id.to_string(),
                    json!({ "status": status }),
                    json!({ "status": "SUSPENDED", "reasonCode": "AML", "amlCaseId": case_id }),
                )
                .await?;
            }
        }
    } else if input.subject_type == "BENEFICIAL_OWNER" {
        sqlx::query(
            "UPDATE beneficial_owners SET screening_status = 'CONFIRMED_MATCH'::\"ScreeningStatus\", \
                    updated_at = now() WHERE id = $1::uuid",
        )
        .bind(input.subject_id)
        .execute(&mut **transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
    }

    write_support::write_audit_on(
        transaction,
        input.actor,
        input.audit_outbox_enabled,
        "AML_TRUE_MATCH_CASE_OPENED",
        "AML_CASE",
        &case_id.to_string(),
        json!({}),
        json!({
            "screeningId": input.screening_id,
            "matchId": input.match_id,
            "subjectType": input.subject_type,
            "subjectId": input.subject_id,
            "listType": input.list_type,
            "severity": severity,
        }),
    )
    .await?;
    Ok(case_id)
}

/* --------------------------------------------------------- AML case actions */

async fn case_propose_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = aml_write(principal)?;
    let id = path_id(request, "/internal/admin/aml/cases/", 0)?;
    let body = require_object(read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "action",
            "notes",
            "severity",
            "reportingRuleId",
            "checklist",
        ],
    )?;
    require_enum(&body, "action", &["HOLD", "RELEASE", "REJECT", "ESCALATE"])?;
    optional_str(&body, "notes", 0, MAX_NOTE_CHARS)?;
    let _ = enum_checklist(&body, "checklist", &CASE_PROPOSAL_CHECKLIST)?;
    let actor = actor_from_request(principal, request)?;

    let case_row = sqlx::query("SELECT id FROM aml_cases WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?
        .ok_or_else(|| not_found("AML_CASE_NOT_FOUND", "The AML case does not exist"))?;
    let case_id: Uuid = get(&case_row, "id")?;

    // `severity`/`reportingRuleId` have no `aml_cases` columns; they persist on the approval
    // payload so the checker sees the proposed escalation/report and the executor can consume them.
    let mut payload = Value::Object(body.clone());
    if let Some(map) = payload.as_object_mut() {
        if let Some(severity) = body.get("severity") {
            let allowed = ["LOW", "MEDIUM", "HIGH", "CRITICAL"];
            let Some(value) = severity.as_str() else {
                return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
            };
            if !allowed.contains(&value) {
                return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
            }
        }
        if let Some(value) = body.get("reportingRuleId") {
            let Some(rule) = value.as_str() else {
                return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
            };
            let rule_id = Uuid::parse_str(rule.trim())
                .map_err(|_| ApiError::new(400, "INVALID_BODY", "Invalid request data"))?;
            let exists: Option<Uuid> =
                sqlx::query_scalar("SELECT id FROM reporting_rules WHERE id = $1::uuid")
                    .bind(rule_id)
                    .fetch_optional(&state.pools.main)
                    .await
                    .map_err(crate::routes::common::database_error)?;
            if exists.is_none() {
                return Err(not_found(
                    "REPORTING_RULE_NOT_FOUND",
                    "The reporting rule does not exist",
                ));
            }
            map.insert(
                "reportingRuleId".to_owned(),
                Value::String(rule_id.to_string()),
            );
        }
    }

    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let approval_id = create_approval_on(
        &mut transaction,
        actor.id,
        "AML_CASE",
        &case_id.to_string(),
        payload,
        None,
        "STANDARD",
        None,
        Some(plus_days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    sqlx::query(
        "UPDATE aml_cases SET status = 'PENDING_CHECKER'::\"AmlCaseStatus\", updated_at = now() \
         WHERE id = $1",
    )
    .bind(case_id)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    accepted(json!({
        "status": "PENDING_CHECKER",
        "approvalRequestId": approval_id,
    }))
}

/* -------------------------------------------------------- evidence upload */

/// `Content-Type` detected like `detectMimeTypeFromMagicBytes(header, claimed, filename)`.
fn detected_mime(
    bytes: &[u8],
    claimed: Option<&str>,
    filename: Option<&str>,
) -> Result<String, ApiError> {
    let header = &bytes[..bytes.len().min(4096)];
    if header.is_empty() {
        return Err(ApiError::new(
            400,
            "STORAGE_EMPTY_PAYLOAD",
            "Cannot upload an empty 0-byte payload",
        ));
    }
    match detect_mime(header) {
        DetectedKind::Pdf => return Ok("application/pdf".to_owned()),
        DetectedKind::Png => return Ok("image/png".to_owned()),
        DetectedKind::Jpeg => return Ok("image/jpeg".to_owned()),
        DetectedKind::Webp => return Ok("image/webp".to_owned()),
        DetectedKind::Zip => return Ok("application/zip".to_owned()),
        DetectedKind::Executable => {
            return Err(ApiError::new(
                415,
                "STORAGE_MIME_FORBIDDEN",
                "Executable binary uploads are strictly forbidden",
            ))
        }
        DetectedKind::Svg => return Ok("image/svg+xml".to_owned()),
        DetectedKind::Json => return Ok("application/json".to_owned()),
        DetectedKind::Gif => return Ok("image/gif".to_owned()),
        DetectedKind::Text | DetectedKind::Unknown => {}
    }
    let sample = String::from_utf8_lossy(&header[..header.len().min(2048)]);
    let sample = sample.trim_start();
    if sample.starts_with("<?xml")
        || sample.starts_with("<Document")
        || sample.starts_with("<BkToCstmrStmt")
    {
        return Ok("application/xml".to_owned());
    }
    if sample.starts_with('{') || sample.starts_with('[') {
        return Ok("application/json".to_owned());
    }
    let binary = header.iter().take(512).any(|byte| *byte == 0);
    if !binary {
        let lower_name = filename.unwrap_or_default().to_ascii_lowercase();
        if claimed == Some("text/csv") || lower_name.ends_with(".csv") || sample.contains(',') {
            return Ok("text/csv".to_owned());
        }
        return Ok("text/plain".to_owned());
    }
    Ok("application/octet-stream".to_owned())
}

fn storage_keyring() -> Result<KekKeyring, ApiError> {
    let spec = std::env::var("OBJECT_STORAGE_KEK_KEYRING").map_err(|_| {
        ApiError::new(
            503,
            "STORAGE_OBJECT_UNAVAILABLE",
            "The storage vault is unavailable",
        )
    })?;
    let active = std::env::var("OBJECT_STORAGE_ACTIVE_KEK_VERSION")
        .ok()
        .and_then(|value| value.parse::<u32>().ok());
    KekKeyring::parse(&spec, active).map_err(|error| {
        tracing::error!(error = %error, "object-storage keyring is invalid");
        ApiError::new(
            503,
            "STORAGE_OBJECT_UNAVAILABLE",
            "The storage vault is unavailable",
        )
    })
}

/// `createBlobStoreFromEnv()`: the shared vault, a development-only local vault, or a refusal on a
/// production/multi-node core without a daemon URL (never a local-disk fallback).
async fn blob_store() -> Result<Arc<dyn BlobStore>, ApiError> {
    crate::routes::object_store::configured_blob_store()
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "object-storage store could not be selected");
            ApiError::new(
                503,
                "STORAGE_OBJECT_UNAVAILABLE",
                "The storage vault is unavailable",
            )
        })
}

fn staging_ttl_ms() -> i64 {
    std::env::var("OBJECT_STORAGE_STAGING_TTL_MS")
        .ok()
        .and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_STAGING_TTL_MS)
}

struct StagedObject {
    id: Uuid,
    detected_mime: String,
    sha256: String,
    byte_size: i64,
    status: String,
    av_scan_status: String,
    original_filename: Option<String>,
}

/// A staged object request. The AML evidence path and the regulatory-template/output paths share
/// the same seal → STAGING row → vault write sequence; only the namespace, actor and metadata
/// differ.
struct StageRequest<'a> {
    namespace: StorageNamespace,
    actor_type: &'a str,
    actor_id: &'a str,
    authorities: &'a [String],
    bytes: &'a [u8],
    filename: String,
    claimed_mime: Option<String>,
    owner_merchant_id: Option<Uuid>,
    metadata: Value,
}

/// `routeClient.stageUpload` / `workerClient.stageSystemGenerated`: validate, seal, insert STAGING,
/// then write the ciphertext to the vault (a blob failure leaves the row for the GC worker).
async fn stage_object(
    state: &AppState,
    request: StageRequest<'_>,
) -> Result<StagedObject, ApiError> {
    let StageRequest {
        namespace,
        actor_type,
        actor_id,
        authorities,
        bytes,
        filename,
        claimed_mime,
        owner_merchant_id,
        metadata,
    } = request;
    let policy = namespace.policy();
    let detected = detected_mime(bytes, claimed_mime.as_deref(), Some(filename.as_str()))?;
    validate_stage(namespace, &detected, bytes.len() as u64, authorities).map_err(|error| {
        match error {
            pg_objstore::StageError::EmptyPayload => ApiError::new(
                400,
                "STORAGE_EMPTY_PAYLOAD",
                "Cannot stage an empty 0-byte file",
            ),
            pg_objstore::StageError::TooLarge { size, max } => ApiError::new(
                413,
                "STORAGE_SIZE_EXCEEDED",
                format!(
                    "Payload size {size} exceeds max allowed {max} for namespace {}",
                    namespace.as_str()
                ),
            ),
            pg_objstore::StageError::MimeNotAllowed {
                detected,
                namespace,
            } => ApiError::new(
                415,
                "STORAGE_MIME_FORBIDDEN",
                format!(
                    "Detected MIME type \"{detected}\" is not permitted in namespace {namespace}"
                ),
            ),
            pg_objstore::StageError::AuthorityRequired(required) => ApiError::new(
                403,
                "STORAGE_ACCESS_DENIED",
                format!("Actor lacks required authority \"{required}\""),
            ),
        }
    })?;

    let keyring = storage_keyring()?;
    let object_id = pg_types::new_v7();
    let (sealed, crypto) = seal_pgos1(object_id, bytes, &keyring, None).map_err(|error| {
        tracing::error!(object = %object_id, error = %error, "object could not be sealed");
        ApiError::new(
            503,
            "STORAGE_OBJECT_UNAVAILABLE",
            "The storage vault is unavailable",
        )
    })?;
    let now = Utc::now();
    let bucket = policy.default_bucket;
    let storage_key = build_storage_key(namespace, owner_merchant_id, object_id, now);
    let staging_expires_at = now + chrono::Duration::milliseconds(staging_ttl_ms());
    let av_scan_status = if policy.requires_async_av_scan {
        "PENDING"
    } else {
        "NOT_REQUIRED"
    };
    let filename = filename.chars().take(255).collect::<String>();
    let wrapped_dek = base64_decode(&crypto.wrapped_dek).ok_or_else(ApiError::server_error)?;
    let dek_nonce = base64_decode(&crypto.dek_nonce).ok_or_else(ApiError::server_error)?;
    let stream_prefix = base64_decode(&crypto.stream_prefix).ok_or_else(ApiError::server_error)?;
    let chunk_count = i32::try_from(crypto.chunk_count).map_err(|_| ApiError::server_error())?;
    let chunk_size = i32::try_from(crypto.chunk_size).map_err(|_| ApiError::server_error())?;

    sqlx::query(
        "INSERT INTO storage_objects \
         (id, bucket, namespace, storage_key, status, sha256_hex, byte_size, chunk_size_bytes, \
          chunk_count, detected_mime_type, original_filename, kek_key_version, wrapped_dek, \
          dek_nonce, stream_nonce_prefix, owner_merchant_id, uploaded_by_actor_type, \
          uploaded_by_actor_id, required_authority, confidentiality_tier, retain_until, \
          av_scan_status, metadata, staging_expires_at, created_at, updated_at) \
         VALUES ($1::uuid, $2::text::\"StorageBucketTier\", $3::text::\"StorageNamespace\", $4, \
                 'STAGING'::\"StorageObjectStatus\", $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, \
                 $15::uuid, $16, $17, $18, $19, NULL, $20::text::\"StorageAvScanStatus\", \
                 $21::jsonb, $22, $22, $22)",
    )
    .bind(object_id)
    .bind(bucket.as_str())
    .bind(namespace.as_str())
    .bind(&storage_key)
    .bind(&crypto.plaintext_sha256)
    .bind(crypto.plaintext_size as i64)
    .bind(chunk_size)
    .bind(chunk_count)
    .bind(&detected)
    .bind(&filename)
    .bind(i32::try_from(crypto.kek_version).unwrap_or(1))
    .bind(&wrapped_dek)
    .bind(&dek_nonce)
    .bind(&stream_prefix)
    .bind(owner_merchant_id)
    .bind(actor_type)
    .bind(actor_id)
    .bind(policy.required_authority)
    .bind(confidentiality_tier(policy.confidentiality_tier))
    .bind(av_scan_status)
    .bind(metadata)
    .bind(staging_expires_at)
    .execute(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;

    let store = blob_store().await?;
    store
        .put(bucket, &storage_key, &sealed)
        .await
        .map_err(|error| {
            tracing::error!(object = %object_id, error = %error, "evidence blob write failed");
            ApiError::new(
                503,
                "STORAGE_OBJECT_UNAVAILABLE",
                "The storage vault is unavailable",
            )
        })?;

    Ok(StagedObject {
        id: object_id,
        detected_mime: detected,
        sha256: crypto.plaintext_sha256,
        byte_size: crypto.plaintext_size as i64,
        status: "STAGING".to_owned(),
        av_scan_status: av_scan_status.to_owned(),
        original_filename: Some(filename),
    })
}

/// `workerClient.stageSystemGenerated` holds `['*']`. `pg_objstore::validate_stage` compares the
/// held list against the namespace's required authorities literally, so expand the wildcard to
/// those authorities for a system actor.
fn system_stage_authorities(namespace: StorageNamespace) -> Vec<String> {
    namespace
        .policy()
        .required_authorities
        .iter()
        .map(|authority| (*authority).to_owned())
        .collect()
}

/// `routeClient.stageUpload` for the AML evidence namespace.
async fn stage_aml_evidence(
    state: &AppState,
    principal: &Principal,
    bytes: &[u8],
    filename: String,
    claimed_mime: Option<String>,
    owner_merchant_id: Option<Uuid>,
    metadata: Value,
) -> Result<StagedObject, ApiError> {
    let actor_id = principal
        .user_id
        .clone()
        .or_else(|| principal.token_id.clone())
        .unwrap_or_else(|| "anonymous".to_owned());
    stage_object(
        state,
        StageRequest {
            namespace: StorageNamespace::AmlCaseAttachments,
            actor_type: "ADMIN",
            actor_id: &actor_id,
            authorities: principal.authorities.as_slice(),
            bytes,
            filename,
            claimed_mime,
            owner_merchant_id,
            metadata,
        },
    )
    .await
}

fn confidentiality_tier(tier: pg_objstore::ConfidentialityTier) -> &'static str {
    match tier {
        pg_objstore::ConfidentialityTier::PublicBrand => "PUBLIC_BRAND",
        pg_objstore::ConfidentialityTier::Internal => "INTERNAL",
        pg_objstore::ConfidentialityTier::Confidential => "CONFIDENTIAL",
        pg_objstore::ConfidentialityTier::RestrictedPii => "RESTRICTED_PII",
    }
}

/// `routeClient.bind`: takes the object row lock, upserts the holder lock and promotes the object
/// when the namespace needs no AV scan (or the scan is already clean). With `auto_promote` false
/// (the AML evidence path) a staged object moves to the AV quarantine instead.
#[allow(clippy::too_many_arguments)]
async fn bind_object(
    transaction: &mut Transaction<'_, Postgres>,
    object_id: Uuid,
    holder_type: &str,
    holder_id: &str,
    actor_id: &str,
    reason: &str,
    auto_promote: bool,
) -> Result<(), ApiError> {
    let row = sqlx::query(
        "SELECT status::text AS status, namespace::text AS namespace, \
                av_scan_status::text AS av_scan_status, gc_claim_token, activated_at, retain_until \
         FROM storage_objects WHERE id = $1 FOR UPDATE",
    )
    .bind(object_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        not_found(
            "STORAGE_OBJECT_NOT_FOUND",
            &format!("StorageObject {object_id} not found"),
        )
    })?;
    let status: String = get(&row, "status")?;
    let namespace_text: String = get(&row, "namespace")?;
    let av_scan_status: String = get(&row, "av_scan_status")?;
    let gc_claim: Option<Uuid> = opt_get(&row, "gc_claim_token")?;
    let activated_at: Option<DateTime<Utc>> = opt_get(&row, "activated_at")?;
    let retain_until: Option<DateTime<Utc>> = opt_get(&row, "retain_until")?;
    if status == "PURGED" || status == "QUARANTINE_REJECTED" {
        return Err(conflict(
            "STORAGE_OBJECT_PURGED",
            &format!("Cannot bind lock to {status} object {object_id}"),
        ));
    }
    if gc_claim.is_some() {
        return Err(conflict(
            "STORAGE_OBJECT_GC_IN_PROGRESS",
            &format!("Cannot bind lock to object {object_id} while it is being collected"),
        ));
    }
    sqlx::query(
        "INSERT INTO storage_object_locks \
         (id, object_id, holder_type, holder_id, acquired_by_actor_id, acquired_reason, acquired_at) \
         VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6, now()) \
         ON CONFLICT (object_id, holder_type, holder_id) DO UPDATE SET \
           released_at = NULL, released_by_actor_id = NULL, release_reason = NULL, \
           acquired_by_actor_id = EXCLUDED.acquired_by_actor_id, \
           acquired_reason = EXCLUDED.acquired_reason, acquired_at = now()",
    )
    .bind(pg_types::new_v7())
    .bind(object_id)
    .bind(holder_type)
    .bind(holder_id)
    .bind(actor_id)
    .bind(reason)
    .execute(&mut **transaction)
    .await
    .map_err(crate::routes::common::database_error)?;

    let namespace = StorageNamespace::all()
        .into_iter()
        .find(|namespace| namespace.as_str() == namespace_text);
    let requires_av = namespace.is_none_or(|namespace| namespace.policy().requires_async_av_scan);
    let promote = auto_promote
        && (!requires_av || av_scan_status == "CLEAN" || av_scan_status == "NOT_REQUIRED");
    if promote {
        let now = Utc::now();
        let mut max_retain: Option<DateTime<Utc>> = if activated_at.is_some() {
            retain_until
        } else {
            namespace.map(|namespace| retention_until(now, namespace))
        };
        if let Some(retain) = retain_until {
            if max_retain.is_none_or(|current| retain > current) {
                max_retain = Some(retain);
            }
        }
        let floor: Option<DateTime<Utc>> = sqlx::query_scalar(
            "SELECT max(retention_floor_until) FROM storage_object_locks \
             WHERE object_id = $1 AND released_at IS NULL",
        )
        .bind(object_id)
        .fetch_one(&mut **transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
        if let Some(floor) = floor {
            if max_retain.is_none_or(|current| floor > current) {
                max_retain = Some(floor);
            }
        }
        sqlx::query(
            "UPDATE storage_objects SET status = 'ACTIVE'::\"StorageObjectStatus\", \
                    activated_at = COALESCE(activated_at, $2), retain_until = $3, \
                    gc_eligible_at = NULL, updated_at = now() WHERE id = $1",
        )
        .bind(object_id)
        .bind(now)
        .bind(max_retain)
        .execute(&mut **transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
    } else if status == "STAGING" {
        sqlx::query(
            "UPDATE storage_objects SET status = 'QUARANTINE_PENDING_AV'::\"StorageObjectStatus\", \
                    gc_eligible_at = NULL, updated_at = now() WHERE id = $1",
        )
        .bind(object_id)
        .execute(&mut **transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
    } else {
        sqlx::query(
            "UPDATE storage_objects SET gc_eligible_at = NULL, updated_at = now() WHERE id = $1",
        )
        .bind(object_id)
        .execute(&mut **transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
    }
    Ok(())
}

/// `routeClient.discardStaged`: claim and retire a staged object that no lock protects.
async fn discard_staged(pool: &PgPool, object_id: Uuid) {
    let row = sqlx::query(
        "SELECT bucket::text AS bucket, storage_key, status::text AS status, legal_hold, \
                gc_claim_token, (SELECT count(*) FROM storage_object_locks l \
                 WHERE l.object_id = storage_objects.id AND l.released_at IS NULL) AS active_locks \
         FROM storage_objects WHERE id = $1",
    )
    .bind(object_id)
    .fetch_optional(pool)
    .await;
    let Ok(Some(row)) = row else { return };
    let Ok(status) = get::<String>(&row, "status") else {
        return;
    };
    let Ok(active_locks) = get::<i64>(&row, "active_locks") else {
        return;
    };
    let Ok(legal_hold) = get::<bool>(&row, "legal_hold") else {
        return;
    };
    let Ok(gc_claim) = opt_get::<Uuid>(&row, "gc_claim_token") else {
        return;
    };
    if active_locks > 0
        || status == "ACTIVE"
        || status == "PURGED"
        || legal_hold
        || gc_claim.is_some()
    {
        return;
    }
    let claim = pg_types::new_v7();
    let claimed = sqlx::query(
        "UPDATE storage_objects SET gc_claim_token = $2::uuid, gc_claimed_at = now(), \
                updated_at = now() \
         WHERE id = $1 AND status::text = $3 AND gc_claim_token IS NULL AND legal_hold = false",
    )
    .bind(object_id)
    .bind(claim)
    .bind(&status)
    .execute(pool)
    .await;
    let Ok(claimed) = claimed else { return };
    if claimed.rows_affected() != 1 {
        return;
    }
    let bucket = get::<String>(&row, "bucket")
        .ok()
        .and_then(|value| BucketTier::parse(&value));
    let storage_key = get::<String>(&row, "storage_key").ok();
    if let (Some(bucket), Some(storage_key)) = (bucket, storage_key) {
        if let Ok(store) = blob_store().await {
            let _ = store.move_to_trash(bucket, &storage_key, None).await;
        }
    }
    let _ = sqlx::query(
        "UPDATE storage_objects SET status = 'PURGED'::\"StorageObjectStatus\", purged_at = now(), \
                updated_at = now() WHERE id = $1",
    )
    .bind(object_id)
    .execute(pool)
    .await;
}

fn upload_filename(request: &HttpRequest) -> String {
    request
        .headers()
        .get("x-upload-filename")
        .and_then(|value| value.to_str().ok())
        .map(uri_decode)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "evidence".to_owned())
}

fn uri_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                output.push(((high as u8) << 4) | low as u8);
                index += 3;
                continue;
            }
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&output).into_owned()
}

fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::String(value) => value.clone(),
        Value::Array(items) => items.iter().map(js_string).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

async fn case_evidence_upload_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = aml_write(principal)?;
    let id = path_id(request, "/internal/admin/aml/cases/", 0)?;
    let case_row = sqlx::query(
        "SELECT id, subject_type::text AS subject_type, subject_id FROM aml_cases WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| not_found("AML_CASE_NOT_FOUND", "The AML case does not exist"))?;
    let case_id: Uuid = get(&case_row, "id")?;
    let subject_type: String = get(&case_row, "subject_type")?;
    let subject_id: String = get(&case_row, "subject_id")?;

    let raw = crate::http::read_payload(payload, EVIDENCE_LIMIT).await?;
    if raw.is_empty() {
        return Err(ApiError::new(
            400,
            "UPLOAD_REQUIRED",
            "An evidence file is required",
        ));
    }
    let mut metadata = Map::new();
    if let Some(header) = request
        .headers()
        .get("x-upload-metadata")
        .and_then(|value| value.to_str().ok())
    {
        let decoded = base64url_decode(header).ok_or_else(|| {
            ApiError::new(
                400,
                "UPLOAD_METADATA_INVALID",
                "The upload metadata is not valid JSON",
            )
        })?;
        let parsed: Value = serde_json::from_slice(&decoded).map_err(|_| {
            ApiError::new(
                400,
                "UPLOAD_METADATA_INVALID",
                "The upload metadata is not valid JSON",
            )
        })?;
        metadata = match parsed {
            Value::Object(map) => map,
            _ => Map::new(),
        };
    }
    let actor = actor_from_request(principal, request)?;
    let filename = upload_filename(request);
    let evidence_type = metadata
        .get("evidenceType")
        .map(js_string)
        .unwrap_or_else(|| "DOCUMENT".to_owned())
        .chars()
        .take(64)
        .collect::<String>();
    let notes = metadata
        .get("notes")
        .and_then(Value::as_str)
        .map(|value| value.chars().take(4000).collect::<String>());
    let owner_merchant_id = if subject_type == "MERCHANT" {
        Uuid::parse_str(&subject_id).ok()
    } else {
        None
    };
    let claimed_mime = request
        .headers()
        .get("x-upload-content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let staged = stage_aml_evidence(
        state,
        principal,
        &raw,
        filename,
        claimed_mime,
        owner_merchant_id,
        json!({ "amlCaseId": case_id, "evidenceType": evidence_type }),
    )
    .await?;

    let write = async {
        let mut transaction = state
            .pools
            .main
            .begin()
            .await
            .map_err(crate::routes::common::database_error)?;
        let evidence_id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO aml_case_evidence \
             (id, aml_case_id, storage_object_id, evidence_type, notes, uploaded_by_id, created_at) \
             VALUES ($1::uuid, $2::uuid, $3::uuid, $4, $5, $6, now())",
        )
        .bind(evidence_id)
        .bind(case_id)
        .bind(staged.id)
        .bind(&evidence_type)
        .bind(&notes)
        .bind(actor.id.to_string())
        .execute(&mut *transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
        bind_object(
            &mut transaction,
            staged.id,
            "AML_CASE_EVIDENCE",
            &evidence_id.to_string(),
            &actor.id.to_string(),
            "AML_EVIDENCE_UPLOAD",
            false,
        )
        .await?;
        transaction
            .commit()
            .await
            .map_err(crate::routes::common::database_error)?;
        Ok::<Uuid, ApiError>(evidence_id)
    }
    .await;
    let evidence_id = match write {
        Ok(id) => id,
        Err(error) => {
            discard_staged(&state.pools.main, staged.id).await;
            return Err(error);
        }
    };

    created(json!({
        "evidence": {
            "id": evidence_id,
            "amlCaseId": case_id,
            "evidenceType": evidence_type,
            "notes": notes,
            "fileName": staged.original_filename,
            "mimeType": staged.detected_mime,
            "byteSize": staged.byte_size.to_string(),
            "sha256": staged.sha256,
            "status": staged.status,
            "avScanStatus": staged.av_scan_status,
        }
    }))
}

/* ------------------------------------------------------------- small utils */

fn is_iso_date(value: &str) -> bool {
    value.len() == 10
        && value.as_bytes()[4] == b'-'
        && value.as_bytes()[7] == b'-'
        && value
            .chars()
            .enumerate()
            .all(|(index, character)| index == 4 || index == 7 || character.is_ascii_digit())
        && NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok()
}

fn parse_money(value: &str) -> Option<rust_decimal::Decimal> {
    let mut parts = value.split('.');
    let whole = parts.next()?;
    let fraction = parts.next();
    if parts.next().is_some() {
        return None;
    }
    if whole.is_empty() || whole.len() > 14 || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if let Some(fraction) = fraction {
        if fraction.is_empty()
            || fraction.len() > 4
            || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
    }
    value.parse::<rust_decimal::Decimal>().ok()
}

fn parse_js_date(value: &str) -> Option<NaiveDateTime> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(parsed.naive_utc());
    }
    for format in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
    ] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(trimmed, format) {
            return Some(parsed);
        }
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return date.and_hms_opt(0, 0, 0);
    }
    None
}

/* ------------------------------------------------------------- AML rules */

async fn rule_create_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = aml_write(principal)?;
    let body = require_object(read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "code",
            "name",
            "ruleType",
            "scope",
            "params",
            "action",
            "baseSeverity",
            "effectiveFrom",
            "checklist",
        ],
    )?;
    let code = require_str(&body, "code", 2, 64)?;
    let name = require_str(&body, "name", 2, 160)?;
    let rule_type = require_enum(&body, "ruleType", &AML_RULE_TYPES)?;
    let scope = optional_record(&body, "scope")?.unwrap_or_default();
    let params = optional_record(&body, "params")?.unwrap_or_default();
    let action = require_enum(&body, "action", &AML_RULE_ACTIONS)?;
    let base_severity = require_enum(&body, "baseSeverity", &AML_SEVERITIES)?;
    let effective_from = match optional_str(&body, "effectiveFrom", 0, 64)? {
        None => now_naive(),
        Some(value) => parse_js_date(&value)
            .ok_or_else(|| invalid_field("effectiveFrom", "invalid_format", "Invalid date"))?,
    };
    let checklist = enum_checklist(&body, "checklist", &AML_RULE_CHECKLIST)?;
    let actor = actor_from_request(principal, request)?;
    let mut payload_diff = Map::new();
    payload_diff.insert("code".into(), Value::String(code.clone()));
    payload_diff.insert("name".into(), Value::String(name.clone()));
    payload_diff.insert("ruleType".into(), Value::String(rule_type.clone()));
    payload_diff.insert("scope".into(), Value::Object(scope.clone()));
    payload_diff.insert("params".into(), Value::Object(params.clone()));
    payload_diff.insert("action".into(), Value::String(action.clone()));
    payload_diff.insert("baseSeverity".into(), Value::String(base_severity.clone()));
    if let Some(effective_from) = body.get("effectiveFrom") {
        payload_diff.insert("effectiveFrom".into(), effective_from.clone());
    }
    if !checklist.is_empty() {
        payload_diff.insert(
            "checklist".into(),
            Value::Array(checklist.iter().cloned().map(Value::String).collect()),
        );
    }
    let payload_diff = Value::Object(payload_diff);

    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let rule_id = pg_types::new_v7();
    let insert = sqlx::query(
        "INSERT INTO aml_rules \
         (id, created_at, updated_at, code, name, rule_type, scope, params, action, \
          base_severity, active, version, effective_from) \
         VALUES ($1::uuid, $2, $2, $3, $4, $5::text::\"AmlRuleType\", $6::jsonb, $7::jsonb, \
                 $8::text::\"AmlRuleAction\", $9::text::\"AmlBaseSeverity\", false, 1, $10)",
    )
    .bind(rule_id)
    .bind(now_naive())
    .bind(&code)
    .bind(&name)
    .bind(&rule_type)
    .bind(Value::Object(scope))
    .bind(Value::Object(params))
    .bind(&action)
    .bind(&base_severity)
    .bind(effective_from)
    .execute(&mut *transaction)
    .await;
    if let Err(error) = insert {
        if is_unique_violation(&error) {
            return Err(conflict(
                "AML_RULE_CODE_EXISTS",
                "An AML rule with this code already exists",
            ));
        }
        return Err(crate::routes::common::database_error(error));
    }
    let approval_id = create_approval_on(
        &mut transaction,
        actor.id,
        "AML_RULE",
        &rule_id.to_string(),
        payload_diff,
        None,
        "STANDARD",
        None,
        Some(plus_days(7)),
        "PENDING_REVIEW",
    )
    .await?;
    write_support::write_audit_with_approval_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "AML_RULE_DRAFTED",
        "AML_RULE",
        &rule_id.to_string(),
        json!({}),
        json!({
            "code": code,
            "state": "PENDING_REVIEW",
            "approvalRequestId": approval_id,
            "checklist": checklist,
        }),
        Some(approval_id),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    accepted(json!({
        "status": "PENDING_REVIEW",
        "ruleId": rule_id,
        "approvalRequestId": approval_id,
    }))
}

/* ------------------------------------------------------- reporting rules */

#[allow(clippy::too_many_arguments)]
async fn propose_reporting_rule_promotion(
    pool: &PgPool,
    audit_outbox_enabled: bool,
    rule_id: Uuid,
    actor: &write_support::AuditActor,
    checklist: &[String],
) -> Result<Uuid, ApiError> {
    let row = sqlx::query("SELECT id, status::text AS status FROM reporting_rules WHERE id = $1")
        .bind(rule_id)
        .fetch_optional(pool)
        .await
        .map_err(crate::routes::common::database_error)?
        .ok_or_else(|| {
            not_found(
                "REPORTING_RULE_NOT_FOUND",
                "The reporting rule does not exist",
            )
        })?;
    let status: String = get(&row, "status")?;
    if status == "CONFIRMED" {
        return Err(conflict(
            "REPORTING_RULE_ALREADY_CONFIRMED",
            "The reporting rule is already CONFIRMED",
        ));
    }
    let pending = sqlx::query(
        "SELECT id FROM approval_requests WHERE subject_type = 'REPORTING_RULE' \
         AND subject_id = $1 AND state::text = ANY($2::text[]) ORDER BY created_at DESC LIMIT 1",
    )
    .bind(rule_id.to_string())
    .bind(vec!["DRAFT".to_owned(), "PENDING_REVIEW".to_owned()])
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(pending) = pending {
        let approval_id: Uuid = get(&pending, "id")?;
        return Err(conflict(
            "REPORTING_RULE_PROMOTION_PENDING",
            "A promotion of this reporting rule is already pending",
        )
        .with_details(json!({ "approvalRequestId": approval_id })));
    }
    let mut transaction = pool
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let approval_id = create_approval_on(
        &mut transaction,
        actor.id,
        "REPORTING_RULE",
        &rule_id.to_string(),
        json!({ "from": status, "to": "CONFIRMED" }),
        None,
        "STANDARD",
        None,
        Some(plus_days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    sqlx::query(
        "UPDATE reporting_rules SET approval_request_id = $2::uuid, updated_at = now() WHERE id = $1",
    )
    .bind(rule_id)
    .bind(approval_id)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    write_support::write_audit_with_approval_on(
        &mut transaction,
        actor,
        audit_outbox_enabled,
        "REPORTING_RULE_PROMOTION_PROPOSED",
        "REPORTING_RULE",
        &rule_id.to_string(),
        json!({ "status": status }),
        json!({
            "status": status,
            "requestedStatus": "CONFIRMED",
            "checklist": checklist,
        }),
        Some(approval_id),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(approval_id)
}

async fn reporting_rule_create_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let body = require_object(read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "reportType",
            "thresholdAmount",
            "windowSeconds",
            "currency",
            "conditions",
            "sourceReference",
            "status",
            "requiredOutputFormats",
            "primaryOutputFormat",
        ],
    )?;
    let report_type = require_enum(&body, "reportType", &REPORTING_TYPES)?;
    let threshold =
        match optional_str(&body, "thresholdAmount", 0, 64)? {
            None => None,
            Some(value) => Some(parse_money(&value).ok_or_else(|| {
                invalid_field("thresholdAmount", "invalid_format", "Invalid amount")
            })?),
        };
    let window_seconds = optional_i64(&body, "windowSeconds", 1, 31_536_000)?
        .map(|value| i32::try_from(value).map_err(|_| ApiError::server_error()))
        .transpose()?;
    let currency = match body.get("currency") {
        None => "LYD".to_owned(),
        Some(Value::String(value)) if value.chars().count() == 3 => value.to_ascii_uppercase(),
        Some(_) => {
            return Err(invalid_field(
                "currency",
                "invalid_format",
                "String must contain exactly 3 character(s)",
            ))
        }
    };
    let conditions = optional_record(&body, "conditions")?.unwrap_or_default();
    let source_reference = require_str(&body, "sourceReference", 2, 200)?;
    let _ = optional_enum(&body, "status", &["PROVISIONAL", "CONFIRMED"])?;
    let formats = report_formats(&body, "requiredOutputFormats", 3)?;
    let primary = optional_enum(&body, "primaryOutputFormat", &REPORT_FORMATS)?;
    let actor = actor_from_request(principal, request)?;

    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let rule_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO reporting_rules \
         (id, created_at, updated_at, report_type, threshold_amount, window_seconds, currency, \
          conditions, source_reference, status, required_output_formats, primary_output_format, \
          effective_from) \
         VALUES ($1::uuid, $2, $2, $3::text::\"ReportingType\", $4, $5, $6, $7::jsonb, $8, \
                 'PROVISIONAL'::\"ReportingRuleStatus\", $9::text[]::\"ReportOutputFormat\"[], \
                 $10::text::\"ReportOutputFormat\", $2)",
    )
    .bind(rule_id)
    .bind(now_naive())
    .bind(&report_type)
    .bind(threshold)
    .bind(window_seconds)
    .bind(&currency)
    .bind(Value::Object(conditions))
    .bind(&source_reference)
    .bind(formats.clone().unwrap_or_default())
    .bind(primary)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    write_support::write_audit_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "REPORTING_RULE_CREATED",
        "REPORTING_RULE",
        &rule_id.to_string(),
        json!({}),
        json!({
            "reportType": report_type,
            "sourceReference": source_reference,
            "status": "PROVISIONAL",
            "requiredOutputFormats": formats.unwrap_or_default(),
        }),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    created(json!({ "id": rule_id, "status": "PROVISIONAL" }))
}

fn report_formats(
    map: &Map<String, Value>,
    key: &str,
    max_items: usize,
) -> Result<Option<Vec<String>>, ApiError> {
    let Some(items) = map.get(key) else {
        return Ok(None);
    };
    let Value::Array(items) = items else {
        return Err(invalid_field(key, "invalid_type", "Expected array"));
    };
    if items.len() > max_items {
        return Err(invalid_field(
            key,
            "too_big",
            &format!("Array must contain at most {max_items} element(s)"),
        ));
    }
    let mut formats = Vec::with_capacity(items.len());
    for item in items {
        let value = item
            .as_str()
            .ok_or_else(|| invalid_field(key, "invalid_type", "Expected string"))?;
        if !REPORT_FORMATS.contains(&value) {
            return Err(invalid_field(
                key,
                "invalid_value",
                "Invalid report output format",
            ));
        }
        formats.push(value.to_owned());
    }
    Ok(Some(formats))
}

async fn reporting_rule_promote_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/reporting-rules/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(&body, &["checklist"])?;
    let checklist = checklist(&body, "checklist", &REPORTING_PROMOTION_CHECKLIST)?;
    let actor = actor_from_request(principal, request)?;
    let approval_id = propose_reporting_rule_promotion(
        &state.pools.main,
        audit_enabled(state),
        id,
        &actor,
        &checklist,
    )
    .await?;
    accepted(json!({
        "approvalRequestId": approval_id,
        "status": "PENDING_REVIEW",
    }))
}

/* ------------------------------------------------ rule → schema bindings */

async fn rule_schema_bindings_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/reporting-rules/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(&body, &["bindings"])?;
    let bindings_value = body
        .get("bindings")
        .ok_or_else(|| invalid_field("bindings", "invalid_type", "Required"))?;
    let Value::Array(items) = bindings_value else {
        return Err(invalid_field("bindings", "invalid_type", "Expected array"));
    };
    if items.len() > 3 {
        return Err(invalid_field(
            "bindings",
            "too_big",
            "Array must contain at most 3 element(s)",
        ));
    }
    let mut bindings: Vec<(String, String)> = Vec::with_capacity(items.len());
    for item in items {
        let entry = item
            .as_object()
            .ok_or_else(|| invalid_field("bindings", "invalid_type", "Expected object"))?;
        reject_unknown(entry, &["format", "schemaId"])?;
        let format = require_enum(entry, "format", &REPORT_FORMATS)?;
        let schema_id = require_str(entry, "schemaId", 1, 64)?;
        bindings.push((format, schema_id));
    }

    let rule_row = sqlx::query(
        "SELECT id, authority, report_type::text AS report_type FROM reporting_rules WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        not_found(
            "REPORTING_RULE_NOT_FOUND",
            "The reporting rule does not exist",
        )
    })?;
    let rule_authority: String = get(&rule_row, "authority")?;
    let rule_report_type: String = get(&rule_row, "report_type")?;

    let schema_ids: Vec<Uuid> = bindings
        .iter()
        .filter_map(|(_, schema_id)| Uuid::parse_str(schema_id).ok())
        .collect();
    let schema_rows = if schema_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query(
            "SELECT id, authority, report_type::text AS report_type, format::text AS format, \
                    version, revision, definition_sha256, mapping_sha256, status::text AS status \
             FROM regulatory_report_schemas WHERE id = ANY($1::uuid[])",
        )
        .bind(&schema_ids)
        .fetch_all(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?
    };
    let mut schema_hashes = Vec::with_capacity(bindings.len());
    for (format, schema_id) in &bindings {
        let wanted = Uuid::parse_str(schema_id).ok();
        let row = schema_rows
            .iter()
            .find(|row| wanted.is_some() && get::<Uuid>(row, "id").ok() == wanted)
            .ok_or_else(|| {
                not_found(
                    "REPORT_SCHEMA_NOT_FOUND",
                    &format!("Schema '{schema_id}' does not exist"),
                )
            })?;
        let status: String = get(row, "status")?;
        if status != "CONFIRMED" {
            return Err(conflict(
                "REPORT_SCHEMA_NOT_CONFIRMED",
                "Only a confirmed schema can be bound",
            ));
        }
        let schema_format: String = get(row, "format")?;
        if &schema_format != format {
            return Err(conflict(
                "REPORT_SCHEMA_BINDING_MISMATCH",
                "The schema format does not match the binding format",
            ));
        }
        let authority: String = get(row, "authority")?;
        let report_type: String = get(row, "report_type")?;
        if authority != rule_authority || report_type != rule_report_type {
            return Err(conflict(
                "REPORT_SCHEMA_BINDING_MISMATCH",
                "The schema authority/report type does not match the rule",
            ));
        }
        schema_hashes.push(json!({
            "format": format,
            "schemaId": schema_id,
            "version": get::<i32>(row, "version")?,
            "revision": get::<i32>(row, "revision")?,
            "definitionSha256": opt_get::<String>(row, "definition_sha256")?,
            "mappingSha256": opt_get::<String>(row, "mapping_sha256")?,
        }));
    }

    let pending = sqlx::query(
        "SELECT id FROM approval_requests \
         WHERE subject_type = 'REPORTING_RULE_SCHEMA_BINDING' AND subject_id = $1 \
           AND state::text = ANY($2::text[]) ORDER BY created_at DESC LIMIT 1",
    )
    .bind(id.to_string())
    .bind(vec!["DRAFT".to_owned(), "PENDING_REVIEW".to_owned()])
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(pending) = pending {
        let approval_id: Uuid = get(&pending, "id")?;
        return Err(conflict(
            "REPORTING_RULE_SCHEMA_BINDING_PENDING",
            "A binding change is already pending",
        )
        .with_details(json!({ "approvalRequestId": approval_id })));
    }

    let actor = actor_from_request(principal, request)?;
    let bindings_json: Vec<Value> = bindings
        .iter()
        .map(|(format, schema_id)| json!({ "format": format, "schemaId": schema_id }))
        .collect();
    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let approval_id = create_approval_on(
        &mut transaction,
        actor.id,
        "REPORTING_RULE_SCHEMA_BINDING",
        &id.to_string(),
        json!({ "bindings": bindings_json.clone(), "schemaHashes": schema_hashes }),
        None,
        "STANDARD",
        None,
        Some(plus_days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    write_support::write_audit_with_approval_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "REPORTING_RULE_SCHEMA_BINDINGS_PROPOSED",
        "REPORTING_RULE",
        &id.to_string(),
        json!({}),
        json!({ "approvalRequestId": approval_id, "bindings": bindings_json }),
        Some(approval_id),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    accepted(json!({
        "approvalRequestId": approval_id,
        "status": "PENDING_REVIEW",
    }))
}

/* --------------------------------------------- regulatory schema defaults */

async fn schema_default_binding_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "authority",
            "reportType",
            "reportCode",
            "format",
            "schemaId",
            "checklist",
        ],
    )?;
    let authority = match body.get("authority") {
        None => "CBL".to_owned(),
        Some(_) => require_str(&body, "authority", 2, 64)?,
    };
    let report_type = require_enum(&body, "reportType", &REPORTING_TYPES)?;
    let report_code = match body.get("reportCode") {
        None => String::new(),
        Some(_) => optional_str(&body, "reportCode", 0, 40)?.unwrap_or_default(),
    };
    let format = require_enum(&body, "format", &REPORT_FORMATS)?;
    let schema_id = require_str(&body, "schemaId", 1, 64)?;
    let checklist = checklist(&body, "checklist", &SCHEMA_DEFAULT_CHECKLIST)?;
    let schema_uuid = Uuid::parse_str(&schema_id).map_err(|_| {
        not_found(
            "REPORT_SCHEMA_NOT_FOUND",
            "The reporting schema does not exist",
        )
    })?;
    let row = sqlx::query(
        "SELECT id, authority, report_type::text AS report_type, report_code, format::text AS format, \
                schema_code, version, revision, definition_sha256, mapping_sha256, status::text AS status \
         FROM regulatory_report_schemas WHERE id = $1",
    )
    .bind(schema_uuid)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        not_found(
            "REPORT_SCHEMA_NOT_FOUND",
            "The reporting schema does not exist",
        )
    })?;
    let status: String = get(&row, "status")?;
    if status != "CONFIRMED" {
        return Err(conflict(
            "REPORT_SCHEMA_NOT_CONFIRMED",
            "Only a confirmed schema can become the default",
        ));
    }
    let schema_authority: String = get(&row, "authority")?;
    let schema_type: String = get(&row, "report_type")?;
    let schema_code: String = get(&row, "report_code")?;
    let schema_format: String = get(&row, "format")?;
    if schema_authority != authority
        || schema_type != report_type
        || schema_code != report_code
        || schema_format != format
    {
        return Err(conflict(
            "REPORT_SCHEMA_BINDING_MISMATCH",
            "The schema does not match the default binding key",
        )
        .with_details(json!({
            "schema": {
                "authority": schema_authority.clone(),
                "reportType": schema_type.clone(),
                "reportCode": schema_code.clone(),
                "format": schema_format.clone(),
            },
            "binding": {
                "authority": authority.clone(),
                "reportType": report_type.clone(),
                "reportCode": report_code.clone(),
                "format": format.clone(),
            },
        })));
    }
    let pending = sqlx::query(
        "SELECT id FROM approval_requests WHERE subject_type = 'REGULATORY_REPORT_SCHEMA' \
         AND subject_id = $1 AND state::text = ANY($2::text[]) ORDER BY created_at DESC LIMIT 1",
    )
    .bind(schema_uuid.to_string())
    .bind(vec!["DRAFT".to_owned(), "PENDING_REVIEW".to_owned()])
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(pending) = pending {
        let approval_id: Uuid = get(&pending, "id")?;
        return Err(conflict(
            "REPORT_SCHEMA_DEFAULT_PENDING",
            "A default-binding request already exists",
        )
        .with_details(json!({ "approvalRequestId": approval_id })));
    }
    let actor = actor_from_request(principal, request)?;
    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let approval_id = create_approval_on(
        &mut transaction,
        actor.id,
        "REGULATORY_REPORT_SCHEMA",
        &schema_uuid.to_string(),
        json!({
            "schemaCode": get::<String>(&row, "schema_code")?,
            "version": get::<i32>(&row, "version")?,
            "revision": get::<i32>(&row, "revision")?,
            "definitionSha256": opt_get::<String>(&row, "definition_sha256")?,
            "mappingSha256": opt_get::<String>(&row, "mapping_sha256")?,
            "setAsDefault": true,
            "defaultBinding": {
                "authority": authority,
                "reportType": report_type,
                "reportCode": report_code,
                "format": format,
            },
        }),
        None,
        "STANDARD",
        None,
        Some(plus_days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    write_support::write_audit_with_approval_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "REGULATORY_REPORT_SCHEMA_DEFAULT_PROPOSED",
        "REGULATORY_REPORT_SCHEMA",
        &schema_uuid.to_string(),
        json!({}),
        json!({
            "approvalRequestId": approval_id,
            "authority": authority,
            "reportType": report_type,
            "reportCode": report_code,
            "format": format,
            "schemaId": schema_id,
            "checklist": checklist,
        }),
        Some(approval_id),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    accepted(json!({
        "approvalRequestId": approval_id,
        "status": "PENDING_REVIEW",
    }))
}

/* ------------------------------------------------- regulatory schema rows */

const SCHEMA_PROJECTION: &str = "id, authority, report_type::text AS report_type, report_code, \
    format::text AS format, schema_code, name, version, revision, status::text AS status, \
    definition_sha256, mapping_sha256, template_sha256, cloned_from_schema_id, \
    compiled_definition_json, mapping_blueprint_json, sample_context_json, notes, definition_text, \
    template_object_id, template_ciphertext, template_binding_json, approval_request_id, \
    approved_at, created_at, updated_at";

fn object_len(value: &Value, key: &str) -> usize {
    value
        .get(key)
        .and_then(Value::as_object)
        .map_or(0, Map::len)
}

/// `regulatorySchemaRow`.
fn schema_row(row: &PgRow) -> Result<Value, ApiError> {
    let compiled: Value = get(row, "compiled_definition_json")?;
    let root_element = compiled
        .get("rootElement")
        .and_then(|root| root.get("name"))
        .and_then(Value::as_str)
        .map_or(Value::Null, |name| Value::String(name.to_owned()));
    let paths = if compiled.is_object() {
        Value::from(object_len(&compiled, "paths"))
    } else {
        Value::Null
    };
    let code_lists = if compiled.is_object() {
        Value::from(object_len(&compiled, "codeLists"))
    } else {
        Value::Null
    };
    let approved_at: Option<NaiveDateTime> = opt_get(row, "approved_at")?;
    Ok(json!({
        "id": get::<Uuid>(row, "id")?,
        "authority": get::<String>(row, "authority")?,
        "reportType": get::<String>(row, "report_type")?,
        "format": get::<String>(row, "format")?,
        "schemaCode": get::<String>(row, "schema_code")?,
        "reportCode": get::<String>(row, "report_code")?,
        "name": get::<String>(row, "name")?,
        "version": get::<i32>(row, "version")?,
        "status": get::<String>(row, "status")?,
        "definitionSha256": opt_get::<String>(row, "definition_sha256")?,
        "mappingSha256": opt_get::<String>(row, "mapping_sha256")?,
        "templateSha256": opt_get::<String>(row, "template_sha256")?,
        "revision": get::<i32>(row, "revision")?,
        "clonedFromSchemaId": opt_get::<Uuid>(row, "cloned_from_schema_id")?,
        "rootElement": root_element,
        "paths": paths,
        "codeLists": code_lists,
        "approvedAt": approved_at.map(iso_naive),
        "approvalRequestId": opt_get::<Uuid>(row, "approval_request_id")?,
        "createdAt": iso_naive(get::<NaiveDateTime>(row, "created_at")?),
        "updatedAt": iso_naive(get::<NaiveDateTime>(row, "updated_at")?),
    }))
}

async fn load_schema_row(pool: &PgPool, id: Uuid) -> Result<PgRow, ApiError> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {SCHEMA_PROJECTION} FROM regulatory_report_schemas WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        not_found(
            "REPORT_SCHEMA_NOT_FOUND",
            "The reporting schema does not exist",
        )
    })
}

/* ------------------------------------------- schema definition compilers */

/// The DOCX narrative schema, normalised exactly like `parseDocxNarrativeSchema`.
fn parse_docx_schema(value: &Value) -> Result<Value, String> {
    const SHAPE: &str = "A DOCX schema requires schemaVersion 1, mode DOCX, a title and sections";
    let object = value.as_object().ok_or_else(|| SHAPE.to_owned())?;
    let valid = object.get("schemaVersion").and_then(Value::as_i64) == Some(1)
        && object.get("mode").and_then(Value::as_str) == Some("DOCX")
        && object.get("title").and_then(Value::as_str).is_some()
        && object.get("sections").map(Value::is_array) == Some(true);
    if !valid {
        return Err(SHAPE.to_owned());
    }
    let mut sections = Vec::new();
    for section in object
        .get("sections")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let entry = section
            .as_object()
            .ok_or_else(|| "Every DOCX section requires key and title".to_owned())?;
        let key = entry
            .get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| "Every DOCX section requires key and title".to_owned())?;
        let title = entry
            .get("title")
            .and_then(Value::as_str)
            .ok_or_else(|| "Every DOCX section requires key and title".to_owned())?;
        let heading_level: i64 = match entry.get("headingLevel").and_then(Value::as_i64) {
            Some(2) => 2,
            Some(3) => 3,
            _ => 1,
        };
        let mut shaped = Map::new();
        shaped.insert("key".into(), Value::String(key.to_owned()));
        shaped.insert("title".into(), Value::String(title.to_owned()));
        shaped.insert("headingLevel".into(), Value::from(heading_level));
        if let Some(context_path) = entry.get("contextPath").and_then(Value::as_str) {
            shaped.insert("contextPath".into(), Value::String(context_path.to_owned()));
        }
        if entry.get("required").and_then(Value::as_bool) == Some(true) {
            shaped.insert("required".into(), Value::Bool(true));
        }
        sections.push(Value::Object(shaped));
    }
    let mut tables = Vec::new();
    if let Some(entries) = object.get("tables").and_then(Value::as_array) {
        for table in entries {
            let entry = table.as_object().ok_or_else(|| {
                "Every DOCX table requires title, rowsPath and columns".to_owned()
            })?;
            let title = entry.get("title").and_then(Value::as_str).ok_or_else(|| {
                "Every DOCX table requires title, rowsPath and columns".to_owned()
            })?;
            let rows_path = entry
                .get("rowsPath")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    "Every DOCX table requires title, rowsPath and columns".to_owned()
                })?;
            let columns = entry
                .get("columns")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    "Every DOCX table requires title, rowsPath and columns".to_owned()
                })?;
            let mut shaped_columns = Vec::with_capacity(columns.len());
            for column in columns {
                let item = column
                    .as_object()
                    .ok_or_else(|| "Every DOCX table column requires key and header".to_owned())?;
                let key = item
                    .get("key")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "Every DOCX table column requires key and header".to_owned())?;
                let header = item
                    .get("header")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "Every DOCX table column requires key and header".to_owned())?;
                shaped_columns.push(json!({ "key": key, "header": header }));
            }
            tables.push(json!({
                "title": title,
                "rowsPath": rows_path,
                "columns": shaped_columns,
            }));
        }
    }
    let mut shaped = Map::new();
    shaped.insert("schemaVersion".into(), Value::from(1));
    shaped.insert("mode".into(), Value::String("DOCX".to_owned()));
    shaped.insert(
        "title".into(),
        Value::String(
            object
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        ),
    );
    if let Some(subtitle) = object.get("subtitle").and_then(Value::as_str) {
        shaped.insert("subtitle".into(), Value::String(subtitle.to_owned()));
    }
    shaped.insert("sections".into(), Value::Array(sections));
    shaped.insert("tables".into(), Value::Array(tables));
    Ok(Value::Object(shaped))
}

fn compile_docx_definition(definition_text: &str) -> Result<Value, ApiError> {
    let parsed: Value = serde_json::from_str(definition_text).map_err(|_| {
        ApiError::new(
            400,
            "REPORT_SCHEMA_INVALID_DOCX",
            "The DOCX narrative definition is not valid JSON",
        )
    })?;
    parse_docx_schema(&parsed)
        .map_err(|message| ApiError::new(400, "REPORT_SCHEMA_INVALID_DOCX", message))
}

fn compile_workbook(definition_text: &str) -> Result<Value, ApiError> {
    let workbook: Value = serde_json::from_str(definition_text).map_err(|_| {
        ApiError::new(
            400,
            "REPORT_SCHEMA_INVALID_JSON",
            "The XLSX workbook definition is not valid JSON",
        )
    })?;
    if !workbook.is_object() {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_INVALID_JSON",
            "The XLSX workbook definition must be an object",
        ));
    }
    Ok(workbook)
}

/// `compileXsdForAdmin`: the XSD compiler's own code is preserved (400).
fn compile_xml_definition(definition_text: &str) -> Result<Value, ApiError> {
    let compiled = pg_compliance::xml::compile_schema(definition_text)
        .map_err(|error| ApiError::new(400, error.code(), error.to_string()))?;
    serde_json::to_value(&compiled).map_err(|_| ApiError::server_error())
}

/// `assertXlsxTemplateSafe`: no VBA project anywhere in the archive and at most 20 MB.
fn assert_xlsx_template_safe(bytes: &[u8]) -> Result<(), ApiError> {
    if bytes
        .windows(b"vbaProject.bin".len())
        .any(|window| window == b"vbaProject.bin")
        || bytes
            .windows(b"xl/vbaProject.bin".len())
            .any(|window| window == b"xl/vbaProject.bin")
    {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_TEMPLATE_MACRO",
            "Macro-bearing workbooks are not allowed",
        ));
    }
    assert_xlsx_template_size(bytes.len())
}

/// The size half of `assertXlsxTemplateSafe` (the archive limit is checked before analysis).
fn assert_xlsx_template_size(len: usize) -> Result<(), ApiError> {
    if len > XLSX_TEMPLATE_MAX_BYTES {
        return Err(ApiError::new(
            413,
            "REPORT_SCHEMA_TEMPLATE_TOO_LARGE",
            "The workbook template exceeds 20 MB",
        ));
    }
    Ok(())
}

/// `assertWorkbookAnalysisSafe`: any analysis issue makes the template unsafe.
fn analyze_xlsx_template_safe(bytes: &[u8]) -> Result<pg_office::XlsxTemplateAnalysis, ApiError> {
    let analysis =
        pg_office::analyze_workbook_template(bytes).map_err(|_| ApiError::server_error())?;
    if !analysis.issues.is_empty() {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_TEMPLATE_UNSAFE",
            "The workbook template failed its validation",
        )
        .with_details(json!({ "issues": analysis.issues })));
    }
    Ok(analysis)
}

/// A staged workbook template: its object id, the plaintext digest and the analysis to return.
struct PreparedTemplate {
    object_id: Uuid,
    sha256: String,
    analysis: pg_office::XlsxTemplateAnalysis,
}

/// Decode, guard, analyse and stage a workbook template in the shared regulatory-report vault
/// (`stageXlsxTemplate` with `workerClient.stageSystemGenerated`).
async fn prepare_xlsx_template(
    state: &AppState,
    actor_id: Uuid,
    metadata: Value,
    template_base64: &str,
) -> Result<PreparedTemplate, ApiError> {
    let bytes = base64_decode(template_base64).ok_or_else(|| {
        ApiError::new(
            400,
            "REPORT_SCHEMA_TEMPLATE_INVALID_BASE64",
            "templateBase64 is not valid base64",
        )
    })?;
    assert_xlsx_template_safe(&bytes)?;
    let analysis = analyze_xlsx_template_safe(&bytes)?;
    let sha256 = pg_crypto::sha256_hex(&bytes);
    let system_authorities = system_stage_authorities(StorageNamespace::RegulatoryReports);
    let actor_id_text = actor_id.to_string();
    let staged = stage_object(
        state,
        StageRequest {
            namespace: StorageNamespace::RegulatoryReports,
            actor_type: "SYSTEM_WORKER",
            actor_id: &actor_id_text,
            authorities: system_authorities.as_slice(),
            bytes: &bytes,
            filename: "workbook-template.xlsx".to_owned(),
            claimed_mime: Some(XLSX_TEMPLATE_MIME.to_owned()),
            owner_merchant_id: None,
            metadata,
        },
    )
    .await?;
    Ok(PreparedTemplate {
        object_id: staged.id,
        sha256,
        analysis,
    })
}

/// `schemaTemplateBytes`: the stored object, otherwise the legacy encrypted column.
async fn stored_template_bytes(
    state: &AppState,
    object_id: Option<Uuid>,
    ciphertext: Option<&str>,
) -> Result<Option<Vec<u8>>, ApiError> {
    if let Some(object_id) = object_id {
        let bytes =
            crate::routes::admin_aml::read_schema_template_bytes(&state.pools.main, object_id)
                .await?;
        return Ok(Some(bytes));
    }
    let Some(ciphertext) = ciphertext else {
        return Ok(None);
    };
    let plain = context_decrypt("reporting-xlsx", ciphertext)?;
    Ok(base64_decode(&plain))
}

/// `buildSchemaValidation` without a rendered preview (test helper).
#[cfg(test)]
fn validate_schema_definition(
    format: &str,
    definition_text: &str,
    mapping: &Value,
) -> Result<Value, ApiError> {
    validate_schema_definition_with_preview(format, definition_text, mapping, None)
}

/// The preview issue shape of `buildSchemaValidation`: `{ severity, path, message }` (the raw
/// renderer's `rule` field is dropped at this layer, exactly like TypeScript).
fn preview_issue(path: &str, message: &str) -> Value {
    json!({ "severity": "error", "path": path, "message": message })
}

/// `buildSchemaValidation`: static definition checks plus, when a `context` is supplied, the
/// rendered preview and its issues.
///
/// The route projects a binary preview to `{ contentBase64 }` and an XML preview to
/// `{ content, validation }`; this function returns that projected shape (the internal
/// `{ buffer, issues }` object never reaches the wire in TypeScript).
fn validate_schema_definition_with_preview(
    format: &str,
    definition_text: &str,
    mapping: &Value,
    context: Option<&Value>,
) -> Result<Value, ApiError> {
    match format {
        "DOCX" => {
            let compiled = compile_docx_definition(definition_text)?;
            let sections = compiled
                .get("sections")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let tables = compiled
                .get("tables")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let mut issues: Vec<Value> = Vec::new();
            let mut valid = true;
            let mut preview = Value::Null;
            if let Some(context) = context {
                let schema: pg_office::DocxNarrativeSchema =
                    serde_json::from_value(compiled.clone())
                        .map_err(|_| ApiError::server_error())?;
                let render_context = docx_render_context(&schema, context);
                let (buffer, render_issues) =
                    pg_office::render_regulatory_docx(&schema, &render_context)
                        .map_err(|_| ApiError::server_error())?;
                issues.extend(
                    render_issues
                        .iter()
                        .map(|issue| preview_issue(&issue.path, &issue.message)),
                );
                valid = issues.is_empty();
                preview = json!({ "contentBase64": base64_encode(&buffer) });
            }
            Ok(json!({
                "valid": valid,
                "issues": issues,
                "compiled": compiled,
                "preview": preview,
                "summary": { "sections": sections, "tables": tables },
            }))
        }
        "XLSX" => {
            let compiled = compile_workbook(definition_text)?;
            let mut issues = validate_workbook_definition(&compiled);
            let has_error = issues
                .iter()
                .any(|issue| issue.get("severity").and_then(Value::as_str) == Some("error"));
            let sheets = compiled
                .get("sheets")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let mut valid = !has_error;
            let mut preview = Value::Null;
            if let Some(context) = context {
                let schema: pg_office::WorkbookSchema = serde_json::from_value(compiled.clone())
                    .map_err(|_| ApiError::server_error())?;
                let render_context = workbook_render_context(&schema, context);
                let (buffer, render_issues) =
                    pg_office::render_regulatory_workbook(&schema, &render_context, None, None)
                        .map_err(|_| ApiError::server_error())?;
                let mapped: Vec<Value> = render_issues
                    .iter()
                    .map(|issue| preview_issue(&issue.path, &issue.message))
                    .collect();
                valid = valid && mapped.is_empty();
                issues.extend(mapped);
                preview = json!({ "contentBase64": base64_encode(&buffer) });
            }
            Ok(json!({
                "valid": valid,
                "issues": issues,
                "compiled": compiled,
                "preview": preview,
                "summary": { "sheets": sheets },
            }))
        }
        "XML" => {
            let compiled_schema = pg_compliance::xml::compile_schema(definition_text)
                .map_err(|error| ApiError::new(400, error.code(), error.to_string()))?;
            let blueprint = pg_compliance::generator::Blueprint::from_value(mapping);
            let mut issues =
                pg_compliance::generator::validate_blueprint(&compiled_schema, &blueprint);
            let has_error = issues
                .iter()
                .any(|issue| issue.get("severity").and_then(Value::as_str) == Some("error"));
            let compiled =
                serde_json::to_value(&compiled_schema).map_err(|_| ApiError::server_error())?;
            let paths = compiled
                .get("paths")
                .and_then(Value::as_object)
                .map_or(0, serde_json::Map::len);
            let code_lists = compiled
                .get("codeLists")
                .and_then(Value::as_object)
                .map_or(0, serde_json::Map::len);
            let mut valid = !has_error;
            let mut preview = Value::Null;
            if let Some(context) = context {
                let content =
                    pg_compliance::generator::generate(&compiled_schema, &blueprint, context)
                        .map_err(|_| ApiError::server_error())?;
                let validation = pg_compliance::generator::validate_xml_with_blueprint(
                    &compiled_schema,
                    &blueprint,
                    &content,
                );
                issues.extend(
                    validation
                        .issues
                        .iter()
                        .map(|issue| preview_issue(&issue.path, &issue.message)),
                );
                valid = valid && validation.valid;
                let validation =
                    serde_json::to_value(&validation).map_err(|_| ApiError::server_error())?;
                preview = json!({ "content": content, "validation": validation });
            }
            Ok(json!({
                "valid": valid,
                "issues": issues,
                "compiled": compiled,
                "preview": preview,
                "summary": { "paths": paths, "codeLists": code_lists },
            }))
        }
        _ => Err(invalid_field(
            "format",
            "invalid_value",
            "Invalid report format",
        )),
    }
}

/// `validateWorkbookDefinitionForAdmin`.
fn validate_workbook_definition(workbook: &Value) -> Vec<Value> {
    let mut issues: Vec<Value> = Vec::new();
    let Some(object) = workbook.as_object() else {
        return vec![json!({
            "severity": "error",
            "path": "/",
            "message": "The workbook definition must be an object",
        })];
    };
    if object.get("schemaVersion").and_then(Value::as_i64) != Some(1) {
        issues.push(json!({
            "severity": "error",
            "path": "/schemaVersion",
            "message": "Only schemaVersion 1 is supported",
        }));
    }
    let sheets = object
        .get("sheets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut names: Vec<String> = Vec::new();
    for (index, sheet) in sheets.iter().enumerate() {
        let path = format!("/sheets/{index}");
        let Some(sheet) = sheet.as_object() else {
            issues.push(json!({
                "severity": "error",
                "path": path,
                "message": "Sheet must be an object",
            }));
            continue;
        };
        match sheet.get("name").and_then(Value::as_str) {
            Some(name) if !name.is_empty() && name.chars().count() <= 31 => {
                if names.iter().any(|existing| existing == name) {
                    issues.push(json!({
                        "severity": "error",
                        "path": format!("{path}/name"),
                        "message": "Duplicate sheet name",
                    }));
                } else {
                    names.push(name.to_owned());
                }
            }
            _ => issues.push(json!({
                "severity": "error",
                "path": format!("{path}/name"),
                "message": "Sheet name must be 1-31 characters",
            })),
        }
        let repeat_over = sheet
            .get("rows")
            .and_then(|rows| rows.get("repeatOver"))
            .and_then(Value::as_str);
        if repeat_over.is_none_or(str::is_empty) {
            issues.push(json!({
                "severity": "error",
                "path": format!("{path}/rows/repeatOver"),
                "message": "rows.repeatOver is required",
            }));
        }
        let columns = sheet
            .get("columns")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut keys: Vec<String> = Vec::new();
        for (column_index, column) in columns.iter().enumerate() {
            let column_path = format!("{path}/columns/{column_index}");
            let Some(column) = column.as_object() else {
                issues.push(json!({
                    "severity": "error",
                    "path": column_path,
                    "message": "Column key is required",
                }));
                continue;
            };
            match column.get("key").and_then(Value::as_str) {
                Some(key) if !key.is_empty() => {
                    if keys.iter().any(|existing| existing == key) {
                        issues.push(json!({
                            "severity": "error",
                            "path": column_path,
                            "message": "Duplicate column key",
                        }));
                    } else {
                        keys.push(key.to_owned());
                    }
                }
                _ => issues.push(json!({
                    "severity": "error",
                    "path": column_path,
                    "message": "Column key is required",
                })),
            }
            let kind = column
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !["string", "number", "date", "boolean", "list"].contains(&kind) {
                issues.push(json!({
                    "severity": "error",
                    "path": format!("{column_path}/type"),
                    "message": "Unsupported column type",
                }));
            }
            if kind == "list"
                && column
                    .get("list")
                    .and_then(Value::as_array)
                    .is_none_or(Vec::is_empty)
            {
                issues.push(json!({
                    "severity": "warning",
                    "path": format!("{column_path}/list"),
                    "message": "List column has no allowed values",
                }));
            }
        }
        for total in sheet
            .get("totals")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            let column = total.get("column").map(js_string).unwrap_or_default();
            if !keys.iter().any(|key| key == &column) {
                issues.push(json!({
                    "severity": "error",
                    "path": format!("{path}/totals"),
                    "message": format!("Unknown total column '{column}'"),
                }));
            }
        }
    }
    issues
}

/* ------------------------------------------------------- schema registry */

async fn schema_create_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "authority",
            "reportType",
            "reportCode",
            "format",
            "schemaCode",
            "name",
            "version",
            "definitionText",
            "mappingBlueprint",
            "sampleContext",
            "templateBase64",
            "notes",
        ],
    )?;
    let authority = match body.get("authority") {
        None => "CBL".to_owned(),
        Some(_) => require_str(&body, "authority", 2, 64)?,
    };
    let report_type = require_enum(&body, "reportType", &REPORTING_TYPES)?;
    let report_code = match body.get("reportCode") {
        None => String::new(),
        Some(_) => optional_str(&body, "reportCode", 0, 40)?.unwrap_or_default(),
    };
    let format = require_enum(&body, "format", &REPORT_FORMATS)?;
    let schema_code = require_str(&body, "schemaCode", 2, 120)?;
    let name = require_str(&body, "name", 2, 200)?;
    let version = optional_i64(&body, "version", 1, 10_000)?.unwrap_or(1);
    let version = i32::try_from(version).map_err(|_| invalid_body("Invalid version"))?;
    let definition_text = require_str(&body, "definitionText", 1, 2_000_000)?;
    let mapping = optional_record(&body, "mappingBlueprint")?.unwrap_or_default();
    let sample_context = optional_record(&body, "sampleContext")?;
    let template = optional_str(&body, "templateBase64", 0, 20_000_000)?;
    let notes = optional_str(&body, "notes", 0, 4000)?;
    let template_supplied = template.as_deref().is_some_and(|value| !value.is_empty());
    if template_supplied && format != "XLSX" {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_TEMPLATE_NOT_XLSX",
            "Only an XLSX schema can hold a workbook template",
        ));
    }
    let actor = actor_from_request(principal, request)?;
    let mapping_value = Value::Object(mapping.clone());
    let compiled = match format.as_str() {
        "DOCX" => compile_docx_definition(&definition_text)?,
        "XLSX" => compile_workbook(&definition_text)?,
        "XML" => compile_xml_definition(&definition_text)?,
        _ => {
            return Err(invalid_field(
                "format",
                "invalid_value",
                "Invalid report format",
            ))
        }
    };
    let definition_sha256 = pg_crypto::sha256_hex(definition_text.as_bytes());
    let mapping_sha256 =
        pg_crypto::sha256_hex(pg_types::js_object_order_string(&mapping_value).as_bytes());

    let existing = sqlx::query(
        "SELECT id FROM regulatory_report_schemas \
         WHERE authority = $1 AND schema_code = $2 AND version = $3",
    )
    .bind(&authority)
    .bind(&schema_code)
    .bind(version)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if existing.is_some() {
        return Err(conflict(
            "REPORT_SCHEMA_VERSION_EXISTS",
            "This schema code and version already exist",
        ));
    }

    // `stageXlsxTemplate` runs outside the transaction; a failed write discards the staged object.
    let prepared_template = match template.as_deref() {
        Some(template) if template_supplied => Some(
            prepare_xlsx_template(
                state,
                actor.id,
                json!({ "schemaCode": schema_code, "version": version }),
                template,
            )
            .await?,
        ),
        _ => None,
    };

    let write = async {
        let mut transaction = state
            .pools
            .main
            .begin()
            .await
            .map_err(crate::routes::common::database_error)?;
        let schema_id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO regulatory_report_schemas \
             (id, created_at, updated_at, authority, report_type, report_code, format, schema_code, \
              name, version, revision, status, definition_text, definition_sha256, mapping_sha256, \
              template_ciphertext, template_object_id, template_sha256, compiled_definition_json, \
              mapping_blueprint_json, sample_context_json, notes, created_by_user_id) \
             VALUES ($1::uuid, $2, $2, $3, $4::text::\"ReportingType\", $5, $6::text::\"ReportOutputFormat\", $7, \
                     $8, $9, 1, 'DRAFT'::\"RegulatorySchemaStatus\", $10, $11, $12, NULL, $13::uuid, $14, \
                     $15::jsonb, $16::jsonb, $17::jsonb, $18, $19::uuid)",
        )
        .bind(schema_id)
        .bind(now_naive())
        .bind(&authority)
        .bind(&report_type)
        .bind(&report_code)
        .bind(&format)
        .bind(&schema_code)
        .bind(&name)
        .bind(version)
        .bind(&definition_text)
        .bind(&definition_sha256)
        .bind(&mapping_sha256)
        .bind(prepared_template.as_ref().map(|template| template.object_id))
        .bind(prepared_template.as_ref().map(|template| template.sha256.clone()))
        .bind(&compiled)
        .bind(&mapping_value)
        .bind(sample_context.map(Value::Object))
        .bind(&notes)
        .bind(actor.id)
        .execute(&mut *transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
        write_support::write_audit_on(
            &mut transaction,
            &actor,
            audit_enabled(state),
            "REGULATORY_REPORT_SCHEMA_SAVED",
            "REGULATORY_REPORT_SCHEMA",
            &schema_id.to_string(),
            json!({}),
            json!({
                "schemaCode": schema_code,
                "reportCode": report_code,
                "version": version,
                "format": format,
                "definitionSha256": definition_sha256,
            }),
        )
        .await?;
        if let Some(template) = &prepared_template {
            bind_object(
                &mut transaction,
                template.object_id,
                "REG_REPORT_SCHEMA",
                &schema_id.to_string(),
                &actor.id.to_string(),
                "REGULATORY_REPORT_SCHEMA_TEMPLATE_UPLOADED",
                true,
            )
            .await?;
        }
        transaction
            .commit()
            .await
            .map_err(crate::routes::common::database_error)?;
        Ok::<Uuid, ApiError>(schema_id)
    }
    .await;
    let schema_id = match write {
        Ok(schema_id) => schema_id,
        Err(error) => {
            if let Some(template) = &prepared_template {
                discard_staged(&state.pools.main, template.object_id).await;
            }
            return Err(error);
        }
    };
    let row = load_schema_row(&state.pools.main, schema_id).await?;
    created(json!({ "schema": schema_row(&row)? }))
}

async fn schema_update_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/report-schemas/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "name",
            "definitionText",
            "mappingBlueprint",
            "sampleContext",
            "templateBase64",
            "notes",
            "baseRevision",
        ],
    )?;
    let row = load_schema_row(&state.pools.main, id).await?;
    let status: String = get(&row, "status")?;
    if status != "DRAFT" {
        return Err(conflict(
            "REPORT_SCHEMA_NOT_EDITABLE",
            "Only a DRAFT schema can be edited; clone it as a new version",
        ));
    }
    let revision: i32 = get(&row, "revision")?;
    let base_revision = optional_i64(&body, "baseRevision", 1, i32::MAX as i64)?;
    if base_revision.is_some_and(|value| value != i64::from(revision)) {
        return Err(conflict(
            "REPORT_SCHEMA_STALE",
            "The schema changed in another session",
        )
        .with_details(json!({ "expected": base_revision, "actual": revision })));
    }
    let format: String = get(&row, "format")?;
    let name = optional_str(&body, "name", 2, 200)?;
    let definition_text = match optional_str(&body, "definitionText", 1, 2_000_000)? {
        Some(value) => value,
        None => opt_get::<String>(&row, "definition_text")?.unwrap_or_default(),
    };
    let mapping = match optional_record(&body, "mappingBlueprint")? {
        Some(mapping) => Value::Object(mapping),
        None => get::<Value>(&row, "mapping_blueprint_json")?,
    };
    let sample_context = optional_record(&body, "sampleContext")?.map(Value::Object);
    let notes = optional_str(&body, "notes", 0, 4000)?;
    let template = optional_str(&body, "templateBase64", 0, 20_000_000)?;
    if format != "XLSX" && template.is_some() {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_TEMPLATE_NOT_XLSX",
            "Only an XLSX schema can hold a workbook template",
        ));
    }
    let compiled = match format.as_str() {
        "DOCX" => compile_docx_definition(&definition_text)?,
        "XLSX" => compile_workbook(&definition_text)?,
        "XML" => compile_xml_definition(&definition_text)?,
        _ => {
            return Err(invalid_field(
                "format",
                "invalid_value",
                "Invalid report format",
            ))
        }
    };
    let definition_sha256 = pg_crypto::sha256_hex(definition_text.as_bytes());
    let mapping_sha256 =
        pg_crypto::sha256_hex(pg_types::js_object_order_string(&mapping).as_bytes());
    let actor = actor_from_request(principal, request)?;
    let template_supplied = template.is_some();
    let old_template_object_id: Option<Uuid> = opt_get(&row, "template_object_id")?;
    let prepared_template = match template.as_deref() {
        Some(value) if !value.is_empty() => Some(
            prepare_xlsx_template(
                state,
                actor.id,
                json!({ "schemaId": id, "revision": revision.saturating_add(1) }),
                value,
            )
            .await?,
        ),
        _ => None,
    };

    let new_object_id = prepared_template
        .as_ref()
        .map(|template| template.object_id);
    let new_sha256 = prepared_template
        .as_ref()
        .map(|template| template.sha256.clone());
    let write = async {
        let mut transaction = state
            .pools
            .main
            .begin()
            .await
            .map_err(crate::routes::common::database_error)?;
        let updated = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE regulatory_report_schemas SET \
               name = COALESCE($2, name), definition_text = $3, definition_sha256 = $4, \
               mapping_sha256 = $5, mapping_blueprint_json = $6::jsonb, \
               compiled_definition_json = $7::jsonb, compiled_from_sha256 = $4, \
               revision = revision + 1, \
               sample_context_json = COALESCE($8::jsonb, sample_context_json), \
               notes = COALESCE($9, notes), template_ciphertext = NULL, \
               template_object_id = CASE WHEN $10 THEN $11::uuid ELSE template_object_id END, \
               template_sha256 = CASE WHEN $10 THEN $12 ELSE template_sha256 END, \
               template_binding_json = CASE WHEN $10 THEN 'null'::jsonb ELSE template_binding_json END, \
               updated_at = now() \
             WHERE id = $1 \
             RETURNING {SCHEMA_PROJECTION}"
        )))
        .bind(id)
        .bind(name)
        .bind(&definition_text)
        .bind(&definition_sha256)
        .bind(&mapping_sha256)
        .bind(&mapping)
        .bind(&compiled)
        .bind(sample_context)
        .bind(notes)
        .bind(template_supplied)
        .bind(new_object_id)
        .bind(new_sha256)
        .fetch_one(&mut *transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
        if prepared_template.is_some() || (template_supplied && old_template_object_id.is_some()) {
            if let Some(object_id) = old_template_object_id {
                release_object_on(
                    &mut transaction,
                    object_id,
                    "REG_REPORT_SCHEMA",
                    &id.to_string(),
                    &actor.id.to_string(),
                    "REGULATORY_REPORT_SCHEMA_TEMPLATE_REPLACED",
                )
                .await?;
            }
        }
        if let Some(template) = &prepared_template {
            bind_object(
                &mut transaction,
                template.object_id,
                "REG_REPORT_SCHEMA",
                &id.to_string(),
                &actor.id.to_string(),
                "REGULATORY_REPORT_SCHEMA_TEMPLATE_UPLOADED",
                true,
            )
            .await?;
        }
        write_support::write_audit_on(
            &mut transaction,
            &actor,
            audit_enabled(state),
            "REGULATORY_REPORT_SCHEMA_UPDATED",
            "REGULATORY_REPORT_SCHEMA",
            &id.to_string(),
            json!({
                "revision": revision,
                "definitionSha256": opt_get::<String>(&row, "definition_sha256")?,
                "mappingSha256": opt_get::<String>(&row, "mapping_sha256")?,
            }),
            json!({
                "revision": get::<i32>(&updated, "revision")?,
                "definitionSha256": definition_sha256,
                "mappingSha256": mapping_sha256,
            }),
        )
        .await?;
        transaction
            .commit()
            .await
            .map_err(crate::routes::common::database_error)?;
        Ok::<PgRow, ApiError>(updated)
    }
    .await;
    let updated = match write {
        Ok(updated) => updated,
        Err(error) => {
            if let Some(template) = &prepared_template {
                discard_staged(&state.pools.main, template.object_id).await;
            }
            return Err(error);
        }
    };
    ok(json!({ "schema": schema_row(&updated)? }))
}

async fn schema_clone_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/report-schemas/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(&body, &["version", "name", "notes", "copySample"])?;
    let requested_version = optional_i64(&body, "version", 1, 10_000)?;
    let name = optional_str(&body, "name", 2, 200)?;
    let notes = optional_str(&body, "notes", 0, 4000)?;
    let copy_sample = bool_default(&body, "copySample", false)?;
    let source = load_schema_row(&state.pools.main, id).await?;
    let authority: String = get(&source, "authority")?;
    let schema_code: String = get(&source, "schema_code")?;
    let latest = sqlx::query(
        "SELECT version FROM regulatory_report_schemas \
         WHERE authority = $1 AND schema_code = $2 ORDER BY version DESC LIMIT 1",
    )
    .bind(&authority)
    .bind(&schema_code)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    let source_version: i32 = get(&source, "version")?;
    let version = match requested_version {
        Some(value) => i32::try_from(value).map_err(|_| invalid_body("Invalid version"))?,
        None => latest
            .as_ref()
            .and_then(|row| get::<i32>(row, "version").ok())
            .unwrap_or(source_version)
            .saturating_add(1),
    };
    let exists = sqlx::query(
        "SELECT id FROM regulatory_report_schemas \
         WHERE authority = $1 AND schema_code = $2 AND version = $3",
    )
    .bind(&authority)
    .bind(&schema_code)
    .bind(version)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if exists.is_some() {
        return Err(conflict(
            "REPORT_SCHEMA_VERSION_EXISTS",
            "This schema version already exists",
        ));
    }
    let actor = actor_from_request(principal, request)?;
    let sample_source: Option<Value> = if copy_sample {
        opt_get::<Value>(&source, "sample_context_json")?
    } else {
        None
    };
    let template_object_id: Option<Uuid> = opt_get(&source, "template_object_id")?;
    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let created_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO regulatory_report_schemas \
         (id, created_at, updated_at, authority, report_type, report_code, format, schema_code, \
          name, version, revision, cloned_from_schema_id, status, definition_text, \
          definition_sha256, mapping_sha256, template_ciphertext, template_object_id, \
          template_sha256, template_binding_json, compiled_definition_json, \
          mapping_blueprint_json, sample_context_json, notes, created_by_user_id) \
         VALUES ($1::uuid, $2, $2, $3, $4::text::\"ReportingType\", $5, $6::text::\"ReportOutputFormat\", $7, \
                 COALESCE($8, $9), $10, 1, $11::uuid, 'DRAFT'::\"RegulatorySchemaStatus\", $12, \
                 $13, $14, NULL, $15::uuid, $16, $17::jsonb, $18::jsonb, $19::jsonb, $20::jsonb, \
                 COALESCE($21, $22), $23::uuid)",
    )
    .bind(created_id)
    .bind(now_naive())
    .bind(&authority)
    .bind(get::<String>(&source, "report_type")?)
    .bind(get::<String>(&source, "report_code")?)
    .bind(get::<String>(&source, "format")?)
    .bind(&schema_code)
    .bind(name)
    .bind(get::<String>(&source, "name")?)
    .bind(version)
    .bind(id)
    .bind(opt_get::<String>(&source, "definition_text")?)
    .bind(opt_get::<String>(&source, "definition_sha256")?)
    .bind(opt_get::<String>(&source, "mapping_sha256")?)
    .bind(template_object_id)
    .bind(opt_get::<String>(&source, "template_sha256")?)
    .bind(opt_get::<Value>(&source, "template_binding_json")?.unwrap_or(Value::Null))
    .bind(get::<Value>(&source, "compiled_definition_json")?)
    .bind(get::<Value>(&source, "mapping_blueprint_json")?)
    .bind(sample_source)
    .bind(notes)
    .bind(opt_get::<String>(&source, "notes")?)
    .bind(actor.id)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(object_id) = template_object_id {
        bind_object(
            &mut transaction,
            object_id,
            "REG_REPORT_SCHEMA",
            &created_id.to_string(),
            &actor.id.to_string(),
            "REGULATORY_REPORT_SCHEMA_TEMPLATE_CLONED",
            true,
        )
        .await?;
    }
    write_support::write_audit_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "REGULATORY_REPORT_SCHEMA_CLONED",
        "REGULATORY_REPORT_SCHEMA",
        &created_id.to_string(),
        json!({ "sourceId": id, "sourceVersion": source_version }),
        json!({
            "schemaCode": schema_code,
            "version": version,
            "clonedFromSchemaId": id,
        }),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    let row = load_schema_row(&state.pools.main, created_id).await?;
    created(json!({ "schema": schema_row(&row)? }))
}

/* ---------------------------------------------------- schema authoring aids */

async fn schema_validate_impl(
    state: &AppState,
    _request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _ = reporting_authority(principal)?;
    let _ = state;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "definitionText",
            "mappingBlueprint",
            "sampleContext",
            "context",
            "format",
        ],
    )?;
    let format = optional_enum(&body, "format", &REPORT_FORMATS)?;
    let definition_text = optional_str(&body, "definitionText", 1, 2_000_000)?;
    let (Some(format), Some(definition_text)) = (format, definition_text) else {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_VALIDATION_INPUT_REQUIRED",
            "format and definitionText are required",
        ));
    };
    let mapping = optional_record(&body, "mappingBlueprint")?
        .map(Value::Object)
        .unwrap_or_else(|| json!({}));
    let _ = optional_record(&body, "sampleContext")?;
    let context = optional_record(&body, "context")?.map(Value::Object);
    let result = validate_schema_definition_with_preview(
        &format,
        &definition_text,
        &mapping,
        context.as_ref(),
    )?;
    ok(result)
}

async fn schema_validate_one_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _ = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/report-schemas/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "definitionText",
            "mappingBlueprint",
            "sampleContext",
            "context",
            "format",
        ],
    )?;
    let row = load_schema_row(&state.pools.main, id).await?;
    let format = optional_enum(&body, "format", &REPORT_FORMATS)?
        .unwrap_or_else(|| get::<String>(&row, "format").unwrap_or_default());
    let definition_text = optional_str(&body, "definitionText", 1, 2_000_000)?
        .or_else(|| get::<String>(&row, "definition_text").ok())
        .unwrap_or_default();
    let mapping = optional_record(&body, "mappingBlueprint")?
        .map(Value::Object)
        .unwrap_or_else(|| {
            get::<Value>(&row, "mapping_blueprint_json").unwrap_or_else(|_| json!({}))
        });
    let _ = optional_record(&body, "sampleContext")?;
    if definition_text.is_empty() {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_VALIDATION_INPUT_REQUIRED",
            "format and definitionText are required",
        ));
    }
    let context = optional_record(&body, "context")?.map(Value::Object);
    let result = validate_schema_definition_with_preview(
        &format,
        &definition_text,
        &mapping,
        context.as_ref(),
    )?;
    ok(result)
}

async fn schema_compile_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    _payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/report-schemas/", 0)?;
    let row = load_schema_row(&state.pools.main, id).await?;
    let status: String = get(&row, "status")?;
    if status != "DRAFT" {
        return Err(conflict(
            "REPORT_SCHEMA_NOT_EDITABLE",
            "Only a DRAFT schema can be recompiled; clone it as a new version",
        ));
    }
    let format: String = get(&row, "format")?;
    if format != "XML" {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_NOT_XML",
            "Only XML schemas can be compiled as XSD",
        ));
    }
    let definition_text: String = opt_get(&row, "definition_text")?.unwrap_or_default();
    if definition_text.is_empty() {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_NOT_XML",
            "Only XML schemas can be compiled as XSD",
        ));
    }
    let definition_sha256: String = get(&row, "definition_sha256")?;
    let compiled = pg_compliance::xml::compile_schema(&definition_text)
        .map_err(|error| ApiError::new(400, error.code(), error.to_string()))?;
    let compiled_value = serde_json::to_value(&compiled).map_err(|_| ApiError::server_error())?;
    let actor = actor_from_request(principal, request)?;
    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "UPDATE regulatory_report_schemas \
         SET compiled_definition_json = $1::jsonb, compiled_from_sha256 = $2, updated_at = $3 \
         WHERE id = $4::uuid",
    )
    .bind(&compiled_value)
    .bind(&definition_sha256)
    .bind(now_naive())
    .bind(id)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    write_support::write_audit_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "REGULATORY_REPORT_SCHEMA_COMPILED",
        "REGULATORY_REPORT_SCHEMA",
        &id.to_string(),
        json!({}),
        json!({
            "paths": compiled.paths.len(),
            "codeLists": compiled.code_lists.len(),
        }),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    let row = load_schema_row(&state.pools.main, id).await?;
    ok(json!({ "schema": schema_row(&row)?, "compiled": compiled_value }))
}

async fn schema_simulate_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _ = confidential(principal)?;
    let id = path_id(request, "/internal/admin/aml/report-schemas/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(&body, &["context"])?;
    let Some(context) = optional_record(&body, "context")? else {
        return Err(invalid_field("context", "invalid_type", "Required"));
    };
    let context = Value::Object(context);
    let row = load_schema_row(&state.pools.main, id).await?;
    let format: String = get(&row, "format")?;
    let compiled: Value = get(&row, "compiled_definition_json")?;
    let mapping: Value = get(&row, "mapping_blueprint_json")?;
    match format.as_str() {
        "XML" => {
            let schema: pg_compliance::xml::CompiledSchema = serde_json::from_value(compiled)
                .map_err(|_| {
                    ApiError::new(
                        409,
                        "REPORT_SCHEMA_NOT_COMPILED",
                        "The XSD schema has not been compiled yet",
                    )
                })?;
            let blueprint = pg_compliance::generator::Blueprint::from_value(&mapping);
            let content = pg_compliance::generator::generate(&schema, &blueprint, &context)
                .map_err(|_| ApiError::server_error())?;
            let validation = pg_compliance::generator::validate_xml_with_blueprint(
                &schema, &blueprint, &content,
            );
            ok(json!({ "format": "XML", "content": content, "validation": validation }))
        }
        "DOCX" => {
            let schema: pg_office::DocxNarrativeSchema =
                serde_json::from_value(compiled).map_err(|_| {
                    ApiError::new(
                        409,
                        "REPORT_SCHEMA_NOT_COMPILED",
                        "The DOCX schema has not been compiled yet",
                    )
                })?;
            let render_context = docx_render_context(&schema, &context);
            let (buffer, issues) = pg_office::render_regulatory_docx(&schema, &render_context)
                .map_err(|_| ApiError::server_error())?;
            let issues: Vec<Value> = issues
                .into_iter()
                .map(|issue| {
                    json!({
                        "severity": "error",
                        "path": issue.path,
                        "message": issue.message,
                    })
                })
                .collect();
            ok(json!({
                "format": "DOCX",
                "contentBase64": pg_crypto::encode_output(&buffer, pg_crypto::OutputEncoding::Base64),
                "validation": { "valid": issues.is_empty(), "issues": issues },
            }))
        }
        _ => {
            let (buffer, issues) = render_xlsx_schema(state, &row, &context).await?;
            ok(json!({
                "format": "XLSX",
                "contentBase64": pg_crypto::encode_output(&buffer, pg_crypto::OutputEncoding::Base64),
                "validation": { "valid": issues.is_empty(), "issues": issues },
            }))
        }
    }
}

/// Builds [`pg_office::WorkbookRenderContext`] from the raw report context (`renderRegulatoryWorkbook`).
fn workbook_render_context(
    schema: &pg_office::WorkbookSchema,
    context: &Value,
) -> pg_office::WorkbookRenderContext {
    use pg_office::{CellInput, WorkbookRenderContext};
    let mut render = WorkbookRenderContext::default();
    for sheet in &schema.sheets {
        let Some(Value::Array(rows)) =
            pg_compliance::generator::resolve_path(context, Some(&sheet.rows.repeat_over)).cloned()
        else {
            continue;
        };
        let rows: Vec<std::collections::BTreeMap<String, CellInput>> = rows
            .iter()
            .map(|row| {
                sheet
                    .columns
                    .iter()
                    .filter_map(|column| {
                        let value = pg_compliance::generator::resolve_path(row, Some(&column.key))?;
                        let cell = match value {
                            Value::String(text) => CellInput::Text(text.clone()),
                            Value::Number(number) => CellInput::Number(number.as_f64()?),
                            Value::Bool(flag) => CellInput::Boolean(*flag),
                            _ => return None,
                        };
                        Some((column.key.clone(), cell))
                    })
                    .collect()
            })
            .collect();
        render.rows.insert(sheet.rows.repeat_over.clone(), rows);
    }
    let narrative = context.get("narrative");
    for section in &schema.narrative_sections {
        let Some(value) = narrative.and_then(|narrative| narrative.get(&section.key)) else {
            continue;
        };
        let text = match value {
            Value::String(text) => text.clone(),
            other if !other.is_null() => other.to_string(),
            _ => String::new(),
        };
        if !text.trim().is_empty() {
            render.narrative.insert(section.key.clone(), text);
        }
    }
    for validation in &schema.validations {
        match validation.kind.as_str() {
            "TOTAL_MATCH" => {
                if let Some(Value::Number(number)) = validation
                    .context_path
                    .as_deref()
                    .and_then(|path| pg_compliance::generator::resolve_path(context, Some(path)))
                {
                    if let Some(value) = number.as_f64() {
                        render
                            .validation_values
                            .insert(validation.id.clone(), value);
                    }
                }
            }
            "REQUIRED_SECTION" => {
                let present = match validation.value.as_ref() {
                    Some(pg_office::ValidationValue::Text(key)) => narrative
                        .and_then(|narrative| narrative.get(key))
                        .is_some_and(|value| !value.to_string().trim().is_empty()),
                    _ => validation
                        .context_path
                        .as_deref()
                        .and_then(|path| {
                            pg_compliance::generator::resolve_path(context, Some(path))
                        })
                        .is_some_and(|value| !value.to_string().trim().is_empty()),
                };
                render
                    .validation_present
                    .insert(validation.id.clone(), present);
            }
            _ => {}
        }
    }
    render
}
/// Reads the stored XLSX template for a schema row (`schemaTemplateBytes`, object or legacy
/// ciphertext).
async fn schema_template_bytes(state: &AppState, row: &PgRow) -> Result<Option<Vec<u8>>, ApiError> {
    let object_id: Option<Uuid> = opt_get(row, "template_object_id")?;
    let ciphertext: Option<String> = opt_get(row, "template_ciphertext")?;
    stored_template_bytes(state, object_id, ciphertext.as_deref()).await
}

/// Renders a compiled XLSX schema, using its stored template when one is bound.
async fn render_xlsx_schema(
    state: &AppState,
    row: &PgRow,
    context: &Value,
) -> Result<(Vec<u8>, Vec<Value>), ApiError> {
    let compiled: Value = get(row, "compiled_definition_json")?;
    let schema: pg_office::WorkbookSchema = serde_json::from_value(compiled).map_err(|_| {
        ApiError::new(
            409,
            "REPORT_SCHEMA_NOT_COMPILED",
            "The XLSX schema has not been compiled yet",
        )
    })?;
    let render_context = workbook_render_context(&schema, context);
    let (buffer, issues) = if let Some(bytes) = schema_template_bytes(state, row).await? {
        let template = pg_office::WorkbookTemplate::parse(&bytes).map_err(|_| {
            ApiError::new(
                409,
                "REPORT_SCHEMA_TEMPLATE_UNREADABLE",
                "The workbook template cannot be read",
            )
        })?;
        let binding_value = opt_get::<Value>(row, "template_binding_json")?.unwrap_or(Value::Null);
        let binding: Option<pg_office::XlsxTemplateBinding> = if binding_value.is_null() {
            None
        } else {
            Some(serde_json::from_value(binding_value).map_err(|_| {
                ApiError::new(
                    409,
                    "REPORT_SCHEMA_TEMPLATE_BINDING_INVALID",
                    "The workbook template binding is invalid",
                )
            })?)
        };
        pg_office::render_regulatory_workbook(
            &schema,
            &render_context,
            Some(&template),
            binding.as_ref(),
        )
    } else {
        pg_office::render_generated_workbook(&schema, &render_context)
    }
    .map_err(|_| ApiError::server_error())?;
    let issues = issues
        .into_iter()
        .map(|issue| {
            json!({
                "severity": "error",
                "path": issue.path,
                "message": issue.message,
            })
        })
        .collect();
    Ok((buffer, issues))
}

/// Builds [`pg_office::DocxRenderContext`] from the raw report context (`documentXml` in TS).
fn docx_render_context(
    schema: &pg_office::DocxNarrativeSchema,
    context: &Value,
) -> pg_office::DocxRenderContext {
    use pg_office::DocxRenderContext;
    let mut render = DocxRenderContext::default();
    for section in &schema.sections {
        let value = match section.context_path.as_deref() {
            Some(path) => pg_compliance::generator::resolve_path(context, Some(path)),
            None => context
                .get("narrative")
                .and_then(|narrative| narrative.get(&section.key)),
        };
        if let Some(value) = value {
            let text = match value {
                Value::String(text) => text.clone(),
                other if !other.is_null() => other.to_string(),
                _ => String::new(),
            };
            if !text.trim().is_empty() {
                render.sections.insert(section.key.clone(), text);
            }
        }
    }
    for table in &schema.tables {
        let Some(Value::Array(rows)) =
            pg_compliance::generator::resolve_path(context, Some(&table.rows_path)).cloned()
        else {
            continue;
        };
        let rows: Vec<std::collections::BTreeMap<String, String>> = rows
            .iter()
            .map(|row| {
                table
                    .columns
                    .iter()
                    .map(|column| {
                        let value = pg_compliance::generator::resolve_path(row, Some(&column.key));
                        let text = match value {
                            Some(Value::String(text)) => text.clone(),
                            Some(other) if !other.is_null() => other.to_string(),
                            _ => String::new(),
                        };
                        (column.key.clone(), text)
                    })
                    .collect()
            })
            .collect();
        if !rows.is_empty() {
            render.tables.insert(table.rows_path.clone(), rows);
        }
    }
    render
}

async fn schema_workbook_preview_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _ = confidential(principal)?;
    let id = path_id(request, "/internal/admin/aml/report-schemas/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(&body, &["context"])?;
    let Some(context) = optional_record(&body, "context")? else {
        return Err(invalid_field("context", "invalid_type", "Required"));
    };
    let row = load_schema_row(&state.pools.main, id).await?;
    let format: String = get(&row, "format")?;
    if format == "XML" {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_NOT_XLSX",
            "This schema is not an XLSX workbook",
        ));
    }
    let context = Value::Object(context);
    let compiled: Value = get(&row, "compiled_definition_json")?;
    if format == "DOCX" {
        let schema: pg_office::DocxNarrativeSchema =
            serde_json::from_value(compiled).map_err(|_| {
                ApiError::new(
                    409,
                    "REPORT_SCHEMA_NOT_COMPILED",
                    "The DOCX schema has not been compiled yet",
                )
            })?;
        let render_context = docx_render_context(&schema, &context);
        let (buffer, issues) = pg_office::render_regulatory_docx(&schema, &render_context)
            .map_err(|_| ApiError::server_error())?;
        let issues: Vec<Value> = issues
            .into_iter()
            .map(|issue| {
                json!({
                    "severity": "error",
                    "path": issue.path,
                    "message": issue.message,
                })
            })
            .collect();
        return ok(json!({
            "contentBase64": pg_crypto::encode_output(&buffer, pg_crypto::OutputEncoding::Base64),
            "validation": { "valid": issues.is_empty(), "issues": issues },
        }));
    }
    let (buffer, issues) = render_xlsx_schema(state, &row, &context).await?;
    ok(json!({
        "contentBase64": pg_crypto::encode_output(&buffer, pg_crypto::OutputEncoding::Base64),
        "validation": { "valid": issues.is_empty(), "issues": issues },
    }))
}

async fn schema_template_analyze_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _ = confidential(principal)?;
    let id = path_id(request, "/internal/admin/aml/report-schemas/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(&body, &["templateBase64"])?;
    let template = optional_str(&body, "templateBase64", 0, 20_000_000)?;
    let row = load_schema_row(&state.pools.main, id).await?;
    let format: String = get(&row, "format")?;
    if format != "XLSX" {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_TEMPLATE_NOT_XLSX",
            "Only an XLSX schema can hold a workbook template",
        ));
    }
    let bytes = match template {
        Some(template) => base64::engine::general_purpose::STANDARD
            .decode(template.as_bytes())
            .map_err(|_| {
                ApiError::new(
                    400,
                    "REPORT_SCHEMA_TEMPLATE_INVALID_BASE64",
                    "templateBase64 is not valid base64",
                )
            })?,
        None => schema_template_bytes(state, &row).await?.ok_or_else(|| {
            not_found(
                "REPORT_SCHEMA_TEMPLATE_NOT_FOUND",
                "This schema has no workbook template",
            )
        })?,
    };
    let analysis =
        pg_office::analyze_workbook_template(&bytes).map_err(|_| ApiError::server_error())?;
    ok(json!({ "analysis": analysis }))
}

/// Which template write called the shared implementation (`POST /template/upload` or
/// `PUT /template`). They differ only in the audit action and whether the analysis is returned.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TemplateWriteKind {
    Upload,
    Put,
}

async fn schema_template_upload_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    schema_template_write_impl(
        state,
        request,
        principal,
        payload,
        TemplateWriteKind::Upload,
    )
    .await
}

async fn schema_template_put_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    schema_template_write_impl(state, request, principal, payload, TemplateWriteKind::Put).await
}

/// `POST /report-schemas/:id/template/upload` and `PUT /report-schemas/:id/template`: stage a
/// safe workbook, bind it to the schema and release the previous object.
async fn schema_template_write_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
    kind: TemplateWriteKind,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/report-schemas/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(&body, &["templateBase64", "templateBinding"])?;
    let template_base64 = require_str(&body, "templateBase64", 0, 20_000_000)?;
    let binding = optional_record(&body, "templateBinding")?;
    let row = load_schema_row(&state.pools.main, id).await?;
    let format: String = get(&row, "format")?;
    if format != "XLSX" {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_TEMPLATE_NOT_XLSX",
            "Only an XLSX schema can hold a workbook template",
        ));
    }
    let status: String = get(&row, "status")?;
    if status != "DRAFT" {
        return Err(conflict(
            "REPORT_SCHEMA_NOT_EDITABLE",
            "Only a DRAFT schema can change its template",
        ));
    }
    let revision: i32 = get(&row, "revision")?;
    let previous_sha256: Option<String> = opt_get(&row, "template_sha256")?;
    let previous_object_id: Option<Uuid> = opt_get(&row, "template_object_id")?;
    let actor = actor_from_request(principal, request)?;
    let prepared = prepare_xlsx_template(
        state,
        actor.id,
        json!({ "schemaId": id, "revision": revision.saturating_add(1) }),
        &template_base64,
    )
    .await?;

    let write = async {
        let mut transaction = state
            .pools
            .main
            .begin()
            .await
            .map_err(crate::routes::common::database_error)?;
        let updated = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE regulatory_report_schemas SET template_ciphertext = NULL, \
               template_object_id = $2::uuid, template_sha256 = $3, \
               template_binding_json = $4::jsonb, revision = revision + 1, updated_at = now() \
             WHERE id = $1 RETURNING {SCHEMA_PROJECTION}"
        )))
        .bind(id)
        .bind(prepared.object_id)
        .bind(&prepared.sha256)
        .bind(Some(binding.map(Value::Object).unwrap_or(Value::Null)))
        .fetch_one(&mut *transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
        if let Some(object_id) = previous_object_id {
            release_object_on(
                &mut transaction,
                object_id,
                "REG_REPORT_SCHEMA",
                &id.to_string(),
                &actor.id.to_string(),
                "REGULATORY_REPORT_SCHEMA_TEMPLATE_REPLACED",
            )
            .await?;
        }
        bind_object(
            &mut transaction,
            prepared.object_id,
            "REG_REPORT_SCHEMA",
            &id.to_string(),
            &actor.id.to_string(),
            "REGULATORY_REPORT_SCHEMA_TEMPLATE_UPLOADED",
            true,
        )
        .await?;
        transaction
            .commit()
            .await
            .map_err(crate::routes::common::database_error)?;
        Ok::<PgRow, ApiError>(updated)
    }
    .await;
    let updated = match write {
        Ok(updated) => updated,
        Err(error) => {
            discard_staged(&state.pools.main, prepared.object_id).await;
            return Err(error);
        }
    };

    let (action, after) = match kind {
        TemplateWriteKind::Upload => (
            "REGULATORY_REPORT_SCHEMA_TEMPLATE_UPLOADED",
            json!({
                "templateSha256": prepared.sha256,
                "analysis": {
                    "sheets": prepared.analysis.sheets.len(),
                    "namedRanges": prepared.analysis.named_ranges.len(),
                    "issues": prepared.analysis.issues.len(),
                },
            }),
        ),
        TemplateWriteKind::Put => (
            "REGULATORY_REPORT_SCHEMA_TEMPLATE_UPDATED",
            json!({ "templateSha256": prepared.sha256 }),
        ),
    };
    write_audit_only(
        state,
        &actor,
        action,
        "REGULATORY_REPORT_SCHEMA",
        &id.to_string(),
        json!({ "templateSha256": previous_sha256 }),
        after,
    )
    .await?;

    match kind {
        TemplateWriteKind::Upload => ok(json!({
            "schema": schema_row(&updated)?,
            "analysis": prepared.analysis,
        })),
        TemplateWriteKind::Put => ok(json!({ "schema": schema_row(&updated)? })),
    }
}

async fn schema_template_delete_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    _payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/report-schemas/", 0)?;
    let row = load_schema_row(&state.pools.main, id).await?;
    let format: String = get(&row, "format")?;
    if format != "XLSX" {
        return Err(ApiError::new(
            400,
            "REPORT_SCHEMA_TEMPLATE_NOT_XLSX",
            "Only an XLSX schema can hold a workbook template",
        ));
    }
    let status: String = get(&row, "status")?;
    if status != "DRAFT" {
        return Err(conflict(
            "REPORT_SCHEMA_NOT_EDITABLE",
            "Only a DRAFT schema can change its template",
        ));
    }
    let template_sha256: Option<String> = opt_get(&row, "template_sha256")?;
    let template_object_id: Option<Uuid> = opt_get(&row, "template_object_id")?;
    let actor = actor_from_request(principal, request)?;
    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let updated = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE regulatory_report_schemas SET template_ciphertext = NULL, \
           template_object_id = NULL, template_sha256 = NULL, \
           template_binding_json = 'null'::jsonb, revision = revision + 1, updated_at = now() \
         WHERE id = $1 RETURNING {SCHEMA_PROJECTION}"
    )))
    .bind(id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(object_id) = template_object_id {
        release_object_on(
            &mut transaction,
            object_id,
            "REG_REPORT_SCHEMA",
            &id.to_string(),
            &actor.id.to_string(),
            "REGULATORY_REPORT_SCHEMA_TEMPLATE_REMOVED",
        )
        .await?;
    }
    write_support::write_audit_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "REGULATORY_REPORT_SCHEMA_TEMPLATE_REMOVED",
        "REGULATORY_REPORT_SCHEMA",
        &id.to_string(),
        json!({ "templateSha256": template_sha256 }),
        json!({}),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    ok(json!({ "schema": schema_row(&updated)? }))
}

/// `routeClient.release`: releases the holder lock and stamps `gc_eligible_at` when no lock remains.
async fn release_object_on(
    transaction: &mut Transaction<'_, Postgres>,
    object_id: Uuid,
    holder_type: &str,
    holder_id: &str,
    actor_id: &str,
    reason: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE storage_object_locks SET released_at = now(), released_by_actor_id = $4, \
                release_reason = $5 \
         WHERE object_id = $1 AND holder_type = $2 AND holder_id = $3 AND released_at IS NULL",
    )
    .bind(object_id)
    .bind(holder_type)
    .bind(holder_id)
    .bind(actor_id)
    .bind(reason)
    .execute(&mut **transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    let remaining: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM storage_object_locks \
         WHERE object_id = $1 AND released_at IS NULL",
    )
    .bind(object_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    if remaining == 0 {
        let row = sqlx::query(
            "SELECT status::text AS status, retain_until FROM storage_objects WHERE id = $1",
        )
        .bind(object_id)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
        if let Some(row) = row {
            let status: String = get(&row, "status")?;
            if status != "PURGED" {
                let retain_until: Option<DateTime<Utc>> = opt_get(&row, "retain_until")?;
                let grace = Utc::now() + chrono::Duration::milliseconds(gc_grace_ms());
                let gc_eligible_at = retain_until.filter(|value| *value > grace).unwrap_or(grace);
                sqlx::query(
                    "UPDATE storage_objects SET gc_eligible_at = $2, updated_at = now() WHERE id = $1",
                )
                .bind(object_id)
                .bind(gc_eligible_at)
                .execute(&mut **transaction)
                .await
                .map_err(crate::routes::common::database_error)?;
            }
        }
    }
    Ok(())
}

fn gc_grace_ms() -> i64 {
    std::env::var("OBJECT_STORAGE_GC_GRACE_MS")
        .ok()
        .and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(24 * 60 * 60 * 1000)
}

async fn schema_sample_context_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = confidential(principal)?;
    let id = path_id(request, "/internal/admin/aml/report-schemas/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(&body, &["sourceType", "sourceId", "includePii"])?;
    let source_type = optional_enum(
        &body,
        "sourceType",
        &["SCHEMA", "PAYMENT_ATTEMPT", "AML_CASE", "REGULATORY_REPORT"],
    )?
    .unwrap_or_else(|| "SCHEMA".to_owned());
    let source_id = optional_str(&body, "sourceId", 1, 64)?;
    let include_pii = bool_default(&body, "includePii", false)?;
    let row = load_schema_row(&state.pools.main, id).await?;
    let Some(source_id) = source_id.filter(|_| source_type != "SCHEMA") else {
        let sample: Value = opt_get::<Value>(&row, "sample_context_json")?
            .filter(|value| !value.is_null())
            .unwrap_or_else(|| json!({}));
        return Ok(HttpResponse::Ok()
            .content_type("application/json; charset=utf-8")
            .header("Cache-Control", "no-store")
            .body(
                json!({
                    "context": sample,
                    "source": { "type": "SCHEMA", "id": id },
                    "redactedFields": [],
                })
                .to_string(),
            ));
    };
    let source = match source_type.as_str() {
        "PAYMENT_ATTEMPT" => aml_context::SampleSource::PaymentAttempt(source_id.as_str()),
        "AML_CASE" => aml_context::SampleSource::AmlCase(source_id.as_str()),
        "REGULATORY_REPORT" => aml_context::SampleSource::RegulatoryReport(source_id.as_str()),
        _ => return Err(ApiError::server_error()),
    };
    let schema = aml_context::SchemaIdentity {
        report_type: get(&row, "report_type")?,
        report_code: get(&row, "report_code")?,
        authority: get(&row, "authority")?,
    };
    let sample =
        aml_context::build_sample_context(&state.pools.main, &schema, source, include_pii).await?;
    let actor = actor_from_request(principal, request)?;
    let redacted_fields = sample.redacted_fields.clone();
    write_audit_only(
        state,
        &actor,
        "REGULATORY_REPORT_SCHEMA_CONTEXT_SAMPLED",
        "REGULATORY_REPORT_SCHEMA",
        &id.to_string(),
        json!({}),
        json!({
            "sourceType": source_type,
            "sourceId": source_id,
            "includePii": include_pii,
            "redactedFields": redacted_fields,
        }),
    )
    .await?;
    Ok(HttpResponse::Ok()
        .content_type("application/json; charset=utf-8")
        .header("Cache-Control", "no-store")
        .body(
            json!({
                "context": sample.context,
                "source": { "type": source_type, "id": source_id },
                "redactedFields": sample.redacted_fields,
            })
            .to_string(),
        ))
}

async fn schema_code_lists_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _ = confidential(principal)?;
    let id = path_id(request, "/internal/admin/aml/report-schemas/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(&body, &["mappingBlueprint", "codeMapKey", "values"])?;
    let row = load_schema_row(&state.pools.main, id).await?;
    let compiled: Value = get(&row, "compiled_definition_json")?;
    let mapping = optional_record(&body, "mappingBlueprint")?
        .map(Value::Object)
        .unwrap_or_else(|| {
            get::<Value>(&row, "mapping_blueprint_json").unwrap_or_else(|_| json!({}))
        });
    let code_map_key = optional_str(&body, "codeMapKey", 0, 120)?;
    let values = optional_string_array(&body, "values", 500, 4096)?;
    let lists = code_list_preview(
        &compiled,
        &mapping,
        code_map_key.as_deref(),
        values.as_deref(),
    );
    ok(json!({ "codeLists": pg_types::js_object_order(&Value::Array(lists)) }))
}

/// `code-lists/preview` over a stored compiled AST and mapping blueprint.
#[allow(clippy::too_many_arguments)]
fn code_list_preview(
    compiled: &Value,
    mapping: &Value,
    code_map_key: Option<&str>,
    values: Option<&[String]>,
) -> Vec<Value> {
    let code_lists = compiled
        .get("codeLists")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let maps = mapping.get("codeMaps").and_then(Value::as_object);
    let mut output = Vec::with_capacity(code_lists.len());
    for (key, list) in &code_lists {
        let map = match code_map_key {
            Some(requested) => maps.and_then(|maps| maps.get(requested)),
            None => maps.and_then(|maps| maps.get(key)),
        };
        let mappings = map
            .and_then(|map| map.get("mappings"))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let fallback = map
            .and_then(|map| map.get("defaultFallback"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let allowed: Vec<String> = list
            .get("allowedValues")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let inputs: Vec<String> = match values {
            Some(values) => values.to_vec(),
            None => mappings.keys().cloned().collect(),
        };
        let rows: Vec<Value> = inputs
            .iter()
            .map(|input| {
                let mapped = mappings.get(input).and_then(Value::as_str);
                let mapped_value = mapped.or(fallback.as_deref());
                let outcome = if mapped.is_some() {
                    "MAPPED"
                } else if fallback.is_some() {
                    "FALLBACK"
                } else {
                    "UNMAPPED"
                };
                json!({
                    "input": input,
                    "mapped": mapped_value.map_or(Value::Null, |value| Value::String(value.to_owned())),
                    "outcome": outcome,
                })
            })
            .collect();
        let coverage = if allowed.is_empty() {
            Value::from(1)
        } else {
            let hits = mappings
                .values()
                .filter(|value| {
                    value
                        .as_str()
                        .is_some_and(|value| allowed.iter().any(|allowed| allowed == value))
                })
                .count();
            let ratio = hits as f64 / allowed.len() as f64;
            serde_json::Number::from_f64(ratio).map_or(Value::Null, Value::Number)
        };
        output.push(json!({
            "key": key,
            "allowedValues": allowed,
            "usedByPaths": list.get("usedByPaths").cloned().unwrap_or_else(|| json!([])),
            "mappings": Value::Object(mappings),
            "defaultFallback": fallback,
            "coverage": coverage,
            "rows": rows,
        }));
    }
    output
}

async fn schema_promote_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/report-schemas/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(&body, &["setAsDefault", "checklist"])?;
    let set_as_default = bool_default(&body, "setAsDefault", true)?;
    let checklist = checklist(&body, "checklist", &SCHEMA_PROMOTION_CHECKLIST)?;
    let row = load_schema_row(&state.pools.main, id).await?;
    let status: String = get(&row, "status")?;
    if status == "CONFIRMED" {
        return Err(conflict(
            "REPORT_SCHEMA_ALREADY_CONFIRMED",
            "The reporting schema is already confirmed",
        ));
    }
    if status == "PENDING_APPROVAL" {
        return Err(conflict(
            "REPORT_SCHEMA_PROMOTION_PENDING",
            "The reporting schema promotion is already pending",
        ));
    }
    let actor = actor_from_request(principal, request)?;
    let schema_code: String = get(&row, "schema_code")?;
    let version: i32 = get(&row, "version")?;
    let revision: i32 = get(&row, "revision")?;
    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let approval_id = create_approval_on(
        &mut transaction,
        actor.id,
        "REGULATORY_REPORT_SCHEMA",
        &id.to_string(),
        json!({
            "schemaCode": schema_code,
            "version": version,
            "revision": revision,
            "definitionSha256": opt_get::<String>(&row, "definition_sha256")?,
            "mappingSha256": opt_get::<String>(&row, "mapping_sha256")?,
            "setAsDefault": set_as_default,
        }),
        None,
        "STANDARD",
        None,
        Some(plus_days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    sqlx::query(
        "UPDATE regulatory_report_schemas SET status = 'PENDING_APPROVAL'::\"RegulatorySchemaStatus\", \
                approval_request_id = $2::uuid, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(approval_id)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    write_support::write_audit_with_approval_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "REGULATORY_REPORT_SCHEMA_PROMOTION_PROPOSED",
        "REGULATORY_REPORT_SCHEMA",
        &id.to_string(),
        json!({ "status": status }),
        json!({
            "status": "PENDING_APPROVAL",
            "approvalRequestId": approval_id,
            "setAsDefault": set_as_default,
            "checklist": checklist,
        }),
        Some(approval_id),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    accepted(json!({
        "approvalRequestId": approval_id,
        "status": "PENDING_APPROVAL",
    }))
}

/* --------------------------------------------------------- regulatory reports */

/// The columns the lifecycle handlers need. The remaining projection fields keep the row shape
/// identical to `RegulatoryReport`, so an operator reading a debug log sees the Prisma row.
#[allow(dead_code)]
#[derive(Debug, Clone)]
struct ReportDb {
    id: Uuid,
    report_type: String,
    authority: String,
    subject_type: String,
    subject_id: String,
    aml_case_id: Option<Uuid>,
    period_start: Option<NaiveDateTime>,
    period_end: Option<NaiveDateTime>,
    period_key: Option<String>,
    due_at: Option<NaiveDateTime>,
    required_output_formats: Vec<String>,
    status: String,
    payload_ciphertext: String,
    payload_sha256: String,
    submission_ref: Option<String>,
    submitted_at: Option<NaiveDateTime>,
    approval_request_id: Option<Uuid>,
    report_code: Option<String>,
    corrected_from_report_id: Option<Uuid>,
}

const REPORT_PROJECTION: &str = "id, report_type::text AS report_type, authority, subject_type, \
    subject_id, aml_case_id, period_start, period_end, period_key, due_at, \
    required_output_formats::text[] AS required_output_formats, status::text AS status, \
    payload_ciphertext, payload_sha256, submission_ref, submitted_at, approval_request_id, \
    report_code, corrected_from_report_id";

fn report_from_row(row: &PgRow) -> Result<ReportDb, ApiError> {
    Ok(ReportDb {
        id: get(row, "id")?,
        report_type: get(row, "report_type")?,
        authority: get(row, "authority")?,
        subject_type: get(row, "subject_type")?,
        subject_id: get(row, "subject_id")?,
        aml_case_id: opt_get(row, "aml_case_id")?,
        period_start: opt_get(row, "period_start")?,
        period_end: opt_get(row, "period_end")?,
        period_key: opt_get(row, "period_key")?,
        due_at: opt_get(row, "due_at")?,
        required_output_formats: get(row, "required_output_formats")?,
        status: get(row, "status")?,
        payload_ciphertext: get(row, "payload_ciphertext")?,
        payload_sha256: get(row, "payload_sha256")?,
        submission_ref: opt_get(row, "submission_ref")?,
        submitted_at: opt_get(row, "submitted_at")?,
        approval_request_id: opt_get(row, "approval_request_id")?,
        report_code: opt_get(row, "report_code")?,
        corrected_from_report_id: opt_get(row, "corrected_from_report_id")?,
    })
}

async fn load_report(pool: &PgPool, id: Uuid) -> Result<ReportDb, ApiError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {REPORT_PROJECTION} FROM regulatory_reports WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        not_found(
            "REGULATORY_REPORT_NOT_FOUND",
            "The regulatory report does not exist",
        )
    })?;
    report_from_row(&row)
}

struct ReportInput {
    report_type: String,
    authority: String,
    subject_type: String,
    subject_id: String,
    aml_case_id: Option<Uuid>,
    corrected_from_report_id: Option<Uuid>,
    payload: Value,
    checklist: Vec<String>,
}

/// `createRegulatoryReportViaApproval`.
async fn create_report_via_approval(
    pool: &PgPool,
    audit_outbox_enabled: bool,
    input: ReportInput,
    actor: &write_support::AuditActor,
) -> Result<(Uuid, Uuid, String), ApiError> {
    let payload_json = pg_types::js_object_order_string(&input.payload);
    let payload_sha256 = pg_crypto::sha256_hex(payload_json.as_bytes());
    let payload_ciphertext = context_encrypt("reporting-payload", &payload_json)?;
    let period_start = input
        .payload
        .get("periodStart")
        .and_then(Value::as_str)
        .and_then(parse_js_date);
    let period_end = input
        .payload
        .get("periodEnd")
        .and_then(Value::as_str)
        .and_then(parse_js_date);
    let report_code = match input.payload.get("returnCode").and_then(Value::as_str) {
        Some(value) => Some(value.to_owned()),
        None => match input.payload.get("reportCode").and_then(Value::as_str) {
            Some(value) => Some(value.to_owned()),
            None => match input.report_type.as_str() {
                "SUSPICIOUS_ACTIVITY" => Some("STR".to_owned()),
                "LARGE_TRANSACTION" => Some("LTR".to_owned()),
                "INCIDENT" => Some("INC".to_owned()),
                _ => None,
            },
        },
    };
    let period_key = input
        .payload
        .get("periodKey")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let due_at = input
        .payload
        .get("dueAt")
        .and_then(Value::as_str)
        .and_then(parse_js_date);
    let required_output_formats: Vec<String> = match input.payload.get("requiredOutputFormats") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .filter(|value| REPORT_FORMATS.contains(value))
            .map(str::to_owned)
            .collect(),
        _ => match report_code.as_deref() {
            Some("STR") => vec!["XML".to_owned()],
            Some("LTR") => vec!["XML".to_owned(), "XLSX".to_owned()],
            _ => match input.report_type.as_str() {
                "INCIDENT" => vec!["DOCX".to_owned()],
                "PERIODIC_RETURN" => vec!["XLSX".to_owned()],
                _ => Vec::new(),
            },
        },
    };
    let report_id = pg_types::new_v7();
    let mut transaction = pool
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "INSERT INTO regulatory_reports \
         (id, created_at, updated_at, report_type, authority, subject_type, subject_id, \
          aml_case_id, period_start, period_end, payload_ciphertext, payload_sha256, status, \
          confidential, report_code, period_key, due_at, required_output_formats, corrected_from_report_id) \
         VALUES ($1::uuid, $2, $2, $3::text::\"ReportingType\", $4, $5, $6, $7::uuid, $8, $9, $10, \
                 $11, 'PENDING_CHECKER'::\"RegulatoryReportStatus\", true, $12, $13, $14, \
                 $15::text[]::\"ReportOutputFormat\"[], $16::uuid)",
    )
    .bind(report_id)
    .bind(now_naive())
    .bind(&input.report_type)
    .bind(&input.authority)
    .bind(&input.subject_type)
    .bind(&input.subject_id)
    .bind(input.aml_case_id)
    .bind(period_start)
    .bind(period_end)
    .bind(&payload_ciphertext)
    .bind(&payload_sha256)
    .bind(&report_code)
    .bind(&period_key)
    .bind(due_at)
    .bind(&required_output_formats)
    .bind(input.corrected_from_report_id)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    let approval_id = create_approval_on(
        &mut transaction,
        actor.id,
        "REGULATORY_REPORT",
        &report_id.to_string(),
        json!({
            "reportType": input.report_type,
            "authority": input.authority,
            "subjectType": input.subject_type,
            "subjectId": input.subject_id,
            "ruleId": input.payload.get("ruleId").cloned().unwrap_or(Value::Null),
            "payloadSha256": payload_sha256,
            "checklist": input.checklist,
        }),
        None,
        "STANDARD",
        None,
        Some(plus_days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    sqlx::query(
        "UPDATE regulatory_reports SET approval_request_id = $2::uuid, updated_at = now() \
         WHERE id = $1",
    )
    .bind(report_id)
    .bind(approval_id)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    write_support::write_audit_with_approval_on(
        &mut transaction,
        actor,
        audit_outbox_enabled,
        "REGULATORY_REPORT_DRAFTED",
        "REGULATORY_REPORT",
        &report_id.to_string(),
        json!({}),
        json!({
            "reportType": input.report_type.clone(),
            "authority": input.authority.clone(),
            "approvalRequestId": approval_id,
            "checklist": input.checklist.clone(),
        }),
        Some(approval_id),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok((report_id, approval_id, "PENDING_CHECKER".to_owned()))
}

struct ReportOutputRow {
    format: String,
    validation_status: String,
    schema_status: Option<String>,
    payload_sha256: Option<String>,
}

async fn load_output_states(
    pool: &PgPool,
    report_id: Uuid,
) -> Result<Vec<ReportOutputRow>, ApiError> {
    let rows = sqlx::query(
        "SELECT o.format::text AS format, o.validation_status::text AS validation_status, \
                o.payload_sha256, s.status::text AS schema_status \
         FROM regulatory_report_outputs o \
         LEFT JOIN regulatory_report_schemas s ON s.id = o.schema_id \
         WHERE o.report_id = $1 AND o.superseded_at IS NULL",
    )
    .bind(report_id)
    .fetch_all(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    rows.iter()
        .map(|row| {
            Ok(ReportOutputRow {
                format: get(row, "format")?,
                validation_status: get(row, "validation_status")?,
                schema_status: opt_get(row, "schema_status")?,
                payload_sha256: opt_get(row, "payload_sha256")?,
            })
        })
        .collect()
}

/// `assertReportSubmitter`: the maker of the report approval cannot submit it.
async fn assert_report_submitter(
    pool: &PgPool,
    report: &ReportDb,
    actor_id: Uuid,
) -> Result<(), ApiError> {
    let Some(approval_id) = report.approval_request_id else {
        return Ok(());
    };
    let row = sqlx::query("SELECT maker_user_id FROM approval_requests WHERE id = $1")
        .bind(approval_id)
        .fetch_optional(pool)
        .await
        .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else { return Ok(()) };
    let maker: Uuid = get(&row, "maker_user_id")?;
    if maker == actor_id {
        return Err(conflict(
            "APPROVAL_MAKER_EQUALS_CHECKER",
            "The maker and the checker must be different users",
        ));
    }
    Ok(())
}

/// `validateRegulatoryReportForSubmission`: approved status, submitter, confirmed rule, outputs.
async fn validate_report_for_submission(
    pool: &PgPool,
    report_id: Uuid,
    actor_id: Uuid,
) -> Result<(ReportDb, Option<String>), ApiError> {
    let report = load_report(pool, report_id).await?;
    if report.status != "APPROVED" {
        return Err(conflict(
            "REGULATORY_REPORT_NOT_APPROVED",
            &format!(
                "The regulatory report is '{}' and cannot be submitted",
                report.status
            ),
        )
        .with_details(json!({ "reportId": report.id, "status": report.status })));
    }
    assert_report_submitter(pool, &report, actor_id).await?;
    let payload = read_report_payload(Some(report.payload_ciphertext.as_str()))?;
    let subject_rule = if report.subject_type == "REPORTING_RULE" {
        Some(report.subject_id.clone())
    } else {
        None
    };
    let rule_id = subject_rule
        .or_else(|| {
            payload
                .get("reportingRuleId")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .or_else(|| {
            payload
                .get("ruleId")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    if let Some(rule_id) = &rule_id {
        let rule =
            sqlx::query("SELECT id, status::text AS status FROM reporting_rules WHERE id = $1")
                .bind(Uuid::parse_str(rule_id).ok())
                .fetch_optional(pool)
                .await
                .map_err(crate::routes::common::database_error)?;
        let Some(rule) = rule else {
            return Err(conflict(
                "REPORTING_RULE_NOT_FOUND",
                "The reporting rule for this report does not exist",
            )
            .with_details(json!({ "reportId": report.id, "ruleId": rule_id })));
        };
        let status: String = get(&rule, "status")?;
        if status != "CONFIRMED" {
            return Err(conflict(
                "REPORTING_RULE_PROVISIONAL",
                "A PROVISIONAL reporting rule can never produce a live regulatory filing",
            )
            .with_details(json!({
                "reportId": report.id,
                "ruleId": rule_id,
                "ruleStatus": status,
            })));
        }
    }
    let required = report.required_output_formats.clone();
    if required.is_empty() && rule_id.is_none() {
        return Err(conflict(
            "REPORT_OUTPUTS_REQUIRED",
            "A live filing needs a confirmed reporting rule or at least one confirmed output format",
        )
        .with_details(json!({ "reportId": report.id })));
    }
    let outputs = load_output_states(pool, report.id).await?;
    let mut errors: Vec<Value> = Vec::new();
    for format in &required {
        let Some(output) = outputs.iter().find(|output| &output.format == format) else {
            errors.push(json!({
                "format": format,
                "reason": "NOT_GENERATED",
                "message": format!("The {format} output has not been generated"),
            }));
            continue;
        };
        if output.validation_status != "VALIDATED" {
            errors.push(json!({
                "format": format,
                "reason": output.validation_status,
                "message": format!("The {format} output is '{}'", output.validation_status),
            }));
            continue;
        }
        if output.schema_status.as_deref() != Some("CONFIRMED") {
            errors.push(json!({
                "format": format,
                "reason": "SCHEMA_NOT_CONFIRMED",
                "message": format!("The {format} schema is not CONFIRMED"),
            }));
        }
        if output
            .payload_sha256
            .as_deref()
            .is_some_and(|sha| sha != report.payload_sha256)
        {
            errors.push(json!({
                "format": format,
                "reason": "OUTPUT_STALE",
                "message": format!("The {format} output was generated from an older report payload"),
            }));
        }
    }
    if !errors.is_empty() {
        return Err(conflict(
            "REPORT_OUTPUT_NOT_READY",
            "One or more required report outputs are not ready for filing",
        )
        .with_details(json!({ "reportId": report.id, "errors": errors })));
    }
    Ok((report, rule_id))
}

struct SubmitInput<'a> {
    report_id: Uuid,
    submission_ref: &'a str,
    submitted_at: Option<NaiveDateTime>,
    filing_channel: Option<&'a str>,
    record_manual: bool,
    actor: &'a write_support::AuditActor,
}

/// `submitRegulatoryReport`.
async fn submit_report(
    pool: &PgPool,
    audit_outbox_enabled: bool,
    input: SubmitInput<'_>,
) -> Result<Value, ApiError> {
    let (report, rule_id) =
        validate_report_for_submission(pool, input.report_id, input.actor.id).await?;
    let submitted_at = input.submitted_at.unwrap_or_else(now_naive);
    let mut transaction = pool
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let current = sqlx::query(
        "SELECT status::text AS status, authority, report_code, period_key \
         FROM regulatory_reports WHERE id = $1 FOR UPDATE",
    )
    .bind(report.id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        not_found(
            "REGULATORY_REPORT_NOT_FOUND",
            "The regulatory report does not exist",
        )
    })?;
    let current_status: String = get(&current, "status")?;
    if current_status != "APPROVED" {
        return Err(conflict(
            "REGULATORY_REPORT_NOT_APPROVED",
            &format!("The regulatory report is '{current_status}' and cannot be submitted"),
        )
        .with_details(json!({ "reportId": report.id, "status": current_status })));
    }
    sqlx::query(
        "UPDATE regulatory_reports SET status = 'SUBMITTED'::\"RegulatoryReportStatus\", \
                submission_ref = $2, submitted_at = $3, \
                filing_channel = COALESCE($4, filing_channel), updated_at = now() \
         WHERE id = $1",
    )
    .bind(report.id)
    .bind(input.submission_ref)
    .bind(submitted_at)
    .bind(input.filing_channel)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "UPDATE regulatory_report_outputs SET submitted_at = $2, updated_at = now() \
         WHERE report_id = $1 AND superseded_at IS NULL",
    )
    .bind(report.id)
    .bind(submitted_at)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    let authority: String = get(&current, "authority")?;
    if input.record_manual {
        let adapter = sqlx::query(
            "INSERT INTO external_filing_adapters \
             (id, created_at, updated_at, name, authority, kind, status, timeout_seconds) \
             VALUES ($1::uuid, $2, $2, $3, $4, 'MANUAL'::\"FilingAdapterKind\", \
                     'ACTIVE'::\"FilingAdapterStatus\", 30) \
             ON CONFLICT (name) DO UPDATE SET updated_at = now() \
             RETURNING id",
        )
        .bind(pg_types::new_v7())
        .bind(now_naive())
        .bind(format!("Manual filing ({authority})"))
        .bind(&authority)
        .fetch_one(&mut *transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
        let adapter_id: Uuid = get(&adapter, "id")?;
        sqlx::query(
            "INSERT INTO external_submissions \
             (id, created_at, updated_at, report_id, adapter_id, status, request_sha256, \
              external_ref, submitted_at) \
             VALUES ($1::uuid, $2, $2, $3::uuid, $4::uuid, 'SUBMITTED'::\"ExternalSubmissionStatus\", \
                     $5, $6, $7)",
        )
        .bind(pg_types::new_v7())
        .bind(submitted_at)
        .bind(report.id)
        .bind(adapter_id)
        .bind(pg_crypto::sha256_hex(input.submission_ref.as_bytes()))
        .bind(input.submission_ref)
        .bind(submitted_at)
        .execute(&mut *transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
    }
    write_support::write_audit_with_approval_on(
        &mut transaction,
        input.actor,
        audit_outbox_enabled,
        "REGULATORY_REPORT_SUBMITTED",
        "REGULATORY_REPORT",
        &report.id.to_string(),
        json!({ "status": "APPROVED" }),
        json!({
            "status": "SUBMITTED",
            "submissionRef": input.submission_ref,
            "submittedAt": iso_naive(submitted_at),
            "filingChannel": input.filing_channel,
            "ruleId": rule_id,
        }),
        report.approval_request_id,
    )
    .await?;
    let label = opt_get::<String>(&current, "report_code")?
        .or(opt_get::<String>(&current, "period_key")?)
        .unwrap_or_else(|| report.id.to_string());
    clear_report_deadline_case(
        &mut transaction,
        report.id,
        &format!(
            "Regulatory report {label} was submitted ({}).",
            input.submission_ref
        ),
        input.actor.id,
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(json!({
        "id": report.id,
        "status": "SUBMITTED",
        "submissionRef": input.submission_ref,
        "submittedAt": iso_naive(submitted_at),
    }))
}

/// `clearKeyedCase` for the scheduled-return deadline case (`report.overdue:<id>`).
async fn clear_report_deadline_case(
    transaction: &mut Transaction<'_, Postgres>,
    report_id: Uuid,
    detail: &str,
    actor_id: Uuid,
) -> Result<(), ApiError> {
    let open = sqlx::query(
        "SELECT id FROM operator_cases \
         WHERE kind = 'MANUAL_REVIEW'::\"OperatorCaseKind\" AND subject_key = $1 \
           AND state::text <> 'RESOLVED' ORDER BY created_at ASC LIMIT 1",
    )
    .bind(format!("report.overdue:{report_id}"))
    .fetch_optional(&mut **transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(open) = open else {
        return Ok(());
    };
    let case_id: Uuid = get(&open, "id")?;
    let now = now_naive();
    sqlx::query(
        "UPDATE operator_cases SET state = 'RESOLVED'::\"OperatorCaseState\", resolved_at = $2, \
                resolved_by_user_id = $3::uuid, resolution_code = 'SOURCE_CLEARED', \
                resolution_summary = $4, updated_at = now() \
         WHERE id = $1",
    )
    .bind(case_id)
    .bind(now)
    .bind(actor_id)
    .bind(detail.chars().take(2000).collect::<String>())
    .execute(&mut **transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "INSERT INTO operator_case_events \
         (id, case_id, created_at, event_type, actor_type, actor_user_id, summary) \
         VALUES ($1::uuid, $2::uuid, $3, 'SOURCE_CLEARED', 'USER', $4::uuid, $5)",
    )
    .bind(pg_types::new_v7())
    .bind(case_id)
    .bind(now)
    .bind(actor_id)
    .bind(detail.chars().take(8000).collect::<String>())
    .execute(&mut **transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    Ok(())
}

async fn report_create_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = confidential(principal)?;
    let body = require_object(read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "reportType",
            "authority",
            "subjectType",
            "subjectId",
            "amlCaseId",
            "correctedFromReportId",
            "payload",
            "checklist",
        ],
    )?;
    let report_type = require_enum(&body, "reportType", &REPORTING_TYPES)?;
    let authority = match body.get("authority") {
        None => "CBL".to_owned(),
        Some(_) => require_str(&body, "authority", 2, 64)?,
    };
    let subject_type = require_str(&body, "subjectType", 2, 40)?;
    let subject_id = require_str(&body, "subjectId", 1, 64)?;
    let aml_case_id = match optional_str(&body, "amlCaseId", 1, 64)? {
        None => None,
        Some(value) => Some(
            Uuid::parse_str(&value)
                .map_err(|_| invalid_field("amlCaseId", "invalid_format", "Invalid UUID"))?,
        ),
    };
    let corrected_from_report_id = match optional_str(&body, "correctedFromReportId", 1, 64)? {
        None => None,
        Some(value) => Some(Uuid::parse_str(&value).map_err(|_| {
            invalid_field("correctedFromReportId", "invalid_format", "Invalid UUID")
        })?),
    };
    let report_payload = body
        .get("payload")
        .filter(|value| value.is_object())
        .cloned()
        .ok_or_else(|| invalid_field("payload", "invalid_type", "Expected object"))?;
    let checklist = enum_checklist(&body, "checklist", &REPORT_CREATE_CHECKLIST)?;
    let actor = actor_from_request(principal, request)?;
    let (report_id, approval_id, status) = create_report_via_approval(
        &state.pools.main,
        audit_enabled(state),
        ReportInput {
            report_type,
            authority,
            subject_type,
            subject_id,
            aml_case_id,
            corrected_from_report_id,
            payload: report_payload,
            checklist,
        },
        &actor,
    )
    .await?;
    created(json!({
        "reportId": report_id,
        "approvalRequestId": approval_id,
        "status": status,
    }))
}

async fn report_payload_update_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/reports/", 0)?;
    let body = require_object(read_json(payload).await?)?;
    reject_unknown(&body, &["narrative", "basePayloadSha256"])?;
    let narrative = match body.get("narrative") {
        Some(Value::Object(narrative)) => {
            let mut shaped = Map::new();
            for (key, value) in narrative {
                if key.chars().count() > 80 {
                    return Err(invalid_field(
                        "narrative",
                        "too_big",
                        "Narrative keys must contain at most 80 characters",
                    ));
                }
                let text = value
                    .as_str()
                    .ok_or_else(|| invalid_field("narrative", "invalid_type", "Expected string"))?;
                if text.chars().count() > 20_000 {
                    return Err(invalid_field(
                        "narrative",
                        "too_big",
                        "Narrative values must contain at most 20000 characters",
                    ));
                }
                shaped.insert(key.clone(), Value::String(text.to_owned()));
            }
            shaped
        }
        _ => return Err(invalid_field("narrative", "invalid_type", "Required")),
    };
    let base_payload_sha256 = match body.get("basePayloadSha256") {
        None => None,
        Some(Value::String(value)) if value.len() == 64 => Some(value.clone()),
        Some(_) => {
            return Err(invalid_field(
                "basePayloadSha256",
                "invalid_format",
                "String must contain exactly 64 character(s)",
            ))
        }
    };
    let report = load_report(&state.pools.main, id).await?;
    if report.status != "DRAFT" && report.status != "PENDING_CHECKER" {
        return Err(conflict(
            "REPORT_NOT_EDITABLE",
            "The report payload can only be edited while it is a draft or pending approval",
        ));
    }
    if base_payload_sha256
        .as_deref()
        .is_some_and(|expected| expected != report.payload_sha256)
    {
        return Err(conflict(
            "REPORT_PAYLOAD_STALE",
            "The report payload changed in another session",
        )
        .with_details(json!({
            "reportId": report.id,
            "expected": base_payload_sha256,
            "actual": report.payload_sha256,
        })));
    }
    let existing = read_report_payload(Some(report.payload_ciphertext.as_str()))?;
    let mut updated_payload = existing.as_object().cloned().unwrap_or_default();
    let mut merged = updated_payload
        .get("narrative")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (key, value) in &narrative {
        merged.insert(key.clone(), value.clone());
    }
    updated_payload.insert("narrative".into(), Value::Object(merged));
    let plaintext = pg_types::js_object_order_string(&Value::Object(updated_payload));
    let payload_sha256 = pg_crypto::sha256_hex(plaintext.as_bytes());
    let ciphertext = context_encrypt("reporting-payload", &plaintext)?;
    let actor = actor_from_request(principal, request)?;

    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "UPDATE regulatory_reports SET payload_ciphertext = $2, payload_sha256 = $3, \
                updated_at = now() WHERE id = $1",
    )
    .bind(report.id)
    .bind(&ciphertext)
    .bind(&payload_sha256)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    let outputs = sqlx::query(
        "SELECT id, storage_object_id FROM regulatory_report_outputs \
         WHERE report_id = $1 AND superseded_at IS NULL",
    )
    .bind(report.id)
    .fetch_all(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    for output in &outputs {
        let output_id: Uuid = get(output, "id")?;
        let object_id: Option<Uuid> = opt_get(output, "storage_object_id")?;
        if let Some(object_id) = object_id {
            release_object_on(
                &mut transaction,
                object_id,
                "REG_REPORT_OUTPUT",
                &output_id.to_string(),
                &actor.id.to_string(),
                "REGULATORY_REPORT_PAYLOAD_UPDATED",
            )
            .await?;
        }
    }
    sqlx::query(
        "UPDATE regulatory_report_outputs SET superseded_at = $2, updated_at = now() \
         WHERE report_id = $1 AND superseded_at IS NULL",
    )
    .bind(report.id)
    .bind(now_naive())
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    write_support::write_audit_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "REGULATORY_REPORT_PAYLOAD_UPDATED",
        "REGULATORY_REPORT",
        &report.id.to_string(),
        json!({ "payloadSha256": report.payload_sha256 }),
        json!({
            "payloadSha256": payload_sha256,
            "narrativeKeys": narrative.keys().cloned().collect::<Vec<String>>(),
        }),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    ok(json!({
        "reportId": report.id,
        "payloadSha256": payload_sha256,
        "narrative": Value::Object(narrative),
    }))
}

/* --------------------------------------------- regulatory output generation */

/// A schema row resolved for one output format (rule binding first, then the default binding).
struct GenerationSchema {
    id: Uuid,
    status: String,
    version: i32,
    compiled: Value,
    mapping: Value,
    template_object_id: Option<Uuid>,
    template_ciphertext: Option<String>,
    template_binding: Option<Value>,
}

/// One generated artefact before it is stored.
struct GeneratedOutput {
    format: String,
    text: Option<String>,
    bytes: Vec<u8>,
    sha256: String,
    validation_status: String,
    errors: Vec<Value>,
    schema_id: Option<Uuid>,
    schema_version: Option<i32>,
}

/// `validationStatus(schemaStatus, valid)`.
fn output_validation_status(schema_status: &str, valid: bool) -> &'static str {
    if !valid {
        "INVALID"
    } else if schema_status == "CONFIRMED" {
        "VALIDATED"
    } else {
        "PROVISIONAL_SCHEMA"
    }
}

fn generation_extension(format: &str) -> &'static str {
    match format {
        "XML" => "xml",
        "DOCX" => "docx",
        _ => "xlsx",
    }
}

fn generation_content_type(format: &str) -> &'static str {
    match format {
        "XML" => "application/xml",
        "DOCX" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        _ => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    }
}

fn generation_cipher_key(format: &str) -> &'static str {
    match format {
        "XML" => "reporting-xml",
        "DOCX" => "reporting-docx",
        _ => "reporting-xlsx",
    }
}

/// `ensureBaselineReportingSchemas`: every provisional CBL baseline exists and has a default
/// binding. The inserts are idempotent and serialised by an advisory lock (see the body).
///
/// The TypeScript `ensureBaselineReportingSchemas` is called by the schema list, the default
/// bindings list and the output generator; [`crate::routes::admin_aml`] calls this helper from the
/// two read handlers so a fresh database has the baselines before the first Studio use.
pub(crate) async fn ensure_baseline_reporting_schemas(pool: &PgPool) -> Result<(), ApiError> {
    // The Reporting Studio loads the schema list and the default bindings in parallel, and both
    // call this helper. Without serialisation the two first-use inserts race: `ON CONFLICT` only
    // absorbs the arbiter index, so the loser failed on the `(authority, schema_code, version)`
    // unique index with a 500. A transaction-scoped advisory lock makes concurrent callers run one
    // after the other (every core node shares the database, so this also covers multi-node).
    let mut tx = pool
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('pg:ensure_baseline_reporting_schemas', 0))",
    )
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    // One lookup for every baseline seed instead of one per seed; the steady-state path (already
    // seeded) is a single statement inside the existing advisory lock.
    let seeds = pg_compliance::baseline_schemas::seeds();
    let seed_keys: Vec<String> = seeds.iter().map(|seed| seed.seed_key.clone()).collect();
    let existing_rows = sqlx::query(
        "SELECT seed_key, id FROM regulatory_report_schemas WHERE seed_key = ANY($1::text[])",
    )
    .bind(&seed_keys)
    .fetch_all(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    let mut existing: Vec<(String, Uuid)> = Vec::with_capacity(existing_rows.len());
    for row in &existing_rows {
        let seed_key: String = row
            .try_get("seed_key")
            .map_err(crate::routes::common::database_error)?;
        let id: Uuid = row
            .try_get("id")
            .map_err(crate::routes::common::database_error)?;
        existing.push((seed_key, id));
    }
    // Missing seeds are inserted with one statement and their default bindings with another;
    // the returned ids feed the bindings, and a seed lost to a concurrent caller is read back.
    let now = now_naive();
    let missing: Vec<&pg_compliance::baseline_schemas::BaselineSchemaSeed> = seeds
        .iter()
        .filter(|seed| !existing.iter().any(|(key, _)| key == &seed.seed_key))
        .collect();
    if !missing.is_empty() {
        let rows: Vec<Value> = missing
            .iter()
            .map(|seed| {
                json!({
                    "id": pg_types::new_v7().to_string(),
                    "authority": seed.authority,
                    "report_type": seed.report_type,
                    "report_code": seed.report_code,
                    "format": seed.format,
                    "schema_code": seed.schema_code,
                    "name": seed.name,
                    "version": seed.version,
                    "status": seed.status,
                    "definition_text": seed.definition_text,
                    "definition_sha256": pg_crypto::sha256_hex(seed.definition_text.as_bytes()),
                    "mapping_sha256": pg_crypto::sha256_hex(
                        pg_types::js_object_order_string(&seed.mapping).as_bytes(),
                    ),
                    "compiled_definition_json": seed.compiled,
                    "mapping_blueprint_json": seed.mapping,
                    "seed_key": seed.seed_key,
                })
            })
            .collect();
        let inserted = sqlx::query(
            "INSERT INTO regulatory_report_schemas \
             (id, created_at, updated_at, authority, report_type, report_code, format, \
              schema_code, name, version, revision, status, definition_text, \
              definition_sha256, mapping_sha256, compiled_definition_json, \
              mapping_blueprint_json, seed_key) \
             SELECT x.id::uuid, $1, $1, x.authority, x.report_type::text::\"ReportingType\", \
                    x.report_code, x.format::text::\"ReportOutputFormat\", x.schema_code, x.name, \
                    x.version, 1, x.status::text::\"RegulatorySchemaStatus\", x.definition_text, \
                    x.definition_sha256, x.mapping_sha256, x.compiled_definition_json, \
                    x.mapping_blueprint_json, x.seed_key \
               FROM jsonb_to_recordset($2::jsonb) AS x( \
                    id text, authority text, report_type text, report_code text, format text, \
                    schema_code text, name text, version integer, status text, \
                    definition_text text, definition_sha256 text, mapping_sha256 text, \
                    compiled_definition_json jsonb, mapping_blueprint_json jsonb, seed_key text) \
             ON CONFLICT DO NOTHING RETURNING id, seed_key",
        )
        .bind(now)
        .bind(Value::Array(rows))
        .fetch_all(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
        for row in &inserted {
            let seed_key: String = row
                .try_get("seed_key")
                .map_err(crate::routes::common::database_error)?;
            let id: Uuid = row
                .try_get("id")
                .map_err(crate::routes::common::database_error)?;
            existing.push((seed_key, id));
        }
    }
    for seed in &seeds {
        if existing.iter().any(|(key, _)| key == &seed.seed_key) {
            continue;
        }
        // A concurrent caller won the insert: read its row back (the advisory lock makes this
        // unreachable within one cluster, but the fallback keeps the contract)
        let found: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM regulatory_report_schemas WHERE seed_key = $1")
                .bind(&seed.seed_key)
                .fetch_optional(&mut *tx)
                .await
                .map_err(crate::routes::common::database_error)?;
        let Some(found) = found else {
            return Err(ApiError::server_error());
        };
        existing.push((seed.seed_key.clone(), found));
    }
    let bindings: Vec<Value> = seeds
        .iter()
        .filter_map(|seed| {
            let schema_id = existing
                .iter()
                .find(|(key, _)| key == &seed.seed_key)
                .map(|(_, id)| *id)?;
            Some(json!({
                "id": pg_types::new_v7().to_string(),
                "authority": seed.authority,
                "report_type": seed.report_type,
                "report_code": seed.report_code,
                "format": seed.format,
                "schema_id": schema_id.to_string(),
            }))
        })
        .collect();
    if !bindings.is_empty() {
        sqlx::query(
            "INSERT INTO regulatory_schema_default_bindings \
             (id, created_at, updated_at, authority, report_type, report_code, format, schema_id) \
             SELECT x.id::uuid, $1, $1, x.authority, x.report_type::text::\"ReportingType\", \
                    x.report_code, x.format::text::\"ReportOutputFormat\", x.schema_id::uuid \
               FROM jsonb_to_recordset($2::jsonb) AS x( \
                    id text, authority text, report_type text, report_code text, format text, \
                    schema_id text) \
             ON CONFLICT (authority, report_type, report_code, format) DO NOTHING",
        )
        .bind(now)
        .bind(Value::Array(bindings))
        .execute(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
    }
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(())
}

/// A schema row resolved by `schemaFor`: the rule binding wins over the authority default.
async fn load_generation_schema(
    pool: &PgPool,
    report: &ReportDb,
    format: &str,
    rule_id: Option<&str>,
) -> Result<Option<GenerationSchema>, ApiError> {
    let row = if let Some(rule_id) = rule_id.and_then(|value| Uuid::parse_str(value).ok()) {
        sqlx::query(
            "SELECT s.id, s.status::text AS status, s.version, s.compiled_definition_json, \
                    s.mapping_blueprint_json, s.template_object_id, s.template_ciphertext, \
                    s.template_binding_json \
             FROM regulatory_rule_schema_bindings b \
             JOIN regulatory_report_schemas s ON s.id = b.schema_id \
             WHERE b.rule_id = $1::uuid AND b.format::text = $2 \
             LIMIT 1",
        )
        .bind(rule_id)
        .bind(format)
        .fetch_optional(pool)
        .await
        .map_err(crate::routes::common::database_error)?
    } else {
        None
    };
    let row = match row {
        Some(row) => Some(row),
        None => sqlx::query(
            "SELECT s.id, s.status::text AS status, s.version, s.compiled_definition_json, \
                    s.mapping_blueprint_json, s.template_object_id, s.template_ciphertext, \
                    s.template_binding_json \
             FROM regulatory_schema_default_bindings b \
             JOIN regulatory_report_schemas s ON s.id = b.schema_id \
             WHERE b.authority = $1 AND b.report_type::text = $2 AND b.report_code = $3 \
               AND b.format::text = $4 \
             LIMIT 1",
        )
        .bind(&report.authority)
        .bind(&report.report_type)
        .bind(report.report_code.clone().unwrap_or_default())
        .bind(format)
        .fetch_optional(pool)
        .await
        .map_err(crate::routes::common::database_error)?,
    };
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(GenerationSchema {
        id: get(&row, "id")?,
        status: get(&row, "status")?,
        version: get(&row, "version")?,
        compiled: get(&row, "compiled_definition_json")?,
        mapping: get(&row, "mapping_blueprint_json")?,
        template_object_id: opt_get(&row, "template_object_id")?,
        template_ciphertext: opt_get(&row, "template_ciphertext")?,
        template_binding: opt_get(&row, "template_binding_json")?,
    }))
}

fn row_text(row: &PgRow, name: &str) -> Result<Value, ApiError> {
    Ok(opt_get::<String>(row, name)?.map_or(Value::Null, Value::String))
}

fn row_uuid_text(row: &PgRow, name: &str) -> Result<Value, ApiError> {
    Ok(opt_get::<Uuid>(row, name)?.map_or(Value::Null, |value| Value::String(value.to_string())))
}

fn row_timestamp(row: &PgRow, name: &str) -> Result<Value, ApiError> {
    Ok(opt_get::<NaiveDateTime>(row, name)?
        .map_or(Value::Null, |value| Value::String(iso_naive(value))))
}

/// `String(prisma.Decimal)` (decimal.js trims trailing fractional zeros).
fn row_decimal_js(row: &PgRow, name: &str) -> Result<Value, ApiError> {
    Ok(
        opt_get::<rust_decimal::Decimal>(row, name)?.map_or(Value::Null, |value| {
            Value::String(DecimalJs(value).to_string())
        }),
    )
}

/// `loadSettings`: the latest effective goAML platform settings.
async fn load_report_settings(pool: &PgPool) -> Result<Map<String, Value>, ApiError> {
    let keys = [
        "goaml.rentity_id",
        "goaml.rentity_branch",
        "goaml.submission_code",
        "goaml.local_currency_code",
        "goaml.reporting_person_name",
        "goaml.reporting_person_email",
    ];
    let rows = sqlx::query(
        "SELECT DISTINCT ON (key) key, value_json FROM platform_settings \
         WHERE key = ANY($1::text[]) \
         ORDER BY key, effective_from DESC, version DESC",
    )
    .bind(
        keys.iter()
            .map(|key| (*key).to_owned())
            .collect::<Vec<String>>(),
    )
    .fetch_all(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let mut settings = Map::new();
    for row in &rows {
        let key: String = get(row, "key")?;
        settings.insert(
            key,
            opt_get::<Value>(row, "value_json")?.unwrap_or(Value::Null),
        );
    }
    Ok(settings)
}

/// `loadAttempt`: the joined payment attempt/customer/merchant/rail/gateway row.
async fn load_attempt_context(pool: &PgPool, attempt_id: &str) -> Result<Option<Value>, ApiError> {
    let Ok(attempt_id) = Uuid::parse_str(attempt_id) else {
        return Ok(None);
    };
    let row = sqlx::query(
        "SELECT a.id, a.reference, a.created_at, a.status::text AS status, a.substatus, \
                a.requested_amount, a.total_charged_amount, a.settled_amount, a.currency, \
                a.provider_reference, a.gateway_reference, a.network_reference, \
                a.merchant_id, \
                m.legal_name, m.trade_name, m.registration_no, m.tax_id, m.business_category, \
                m.country, m.status::text AS merchant_status, m.kyb_status::text AS kyb_status, \
                m.risk_tier::text AS risk_tier, m.contact_phone, m.contact_email, \
                r.code AS rail_code, r.name_en AS rail_name, \
                r.collection_mode::text AS collection_mode, \
                g.code AS gateway_code, g.name AS gateway_name \
         FROM payment_attempts a \
         JOIN merchants m ON m.id = a.merchant_id \
         JOIN rails r ON r.id = a.rail_id \
         JOIN rail_routes rr ON rr.id = a.route_id \
         JOIN gateways g ON g.id = rr.gateway_id \
         WHERE a.id = $1::uuid",
    )
    .bind(attempt_id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(json!({
        "id": get::<Uuid>(&row, "id")?.to_string(),
        "reference": row_text(&row, "reference")?,
        "createdAt": row_timestamp(&row, "created_at")?,
        "status": row_text(&row, "status")?,
        "substatus": row_text(&row, "substatus")?,
        "requestedAmount": row_decimal_js(&row, "requested_amount")?,
        "totalChargedAmount": row_decimal_js(&row, "total_charged_amount")?,
        "settledAmount": row_decimal_js(&row, "settled_amount")?,
        "currency": row_text(&row, "currency")?,
        "providerReference": row_text(&row, "provider_reference")?,
        "gatewayReference": row_text(&row, "gateway_reference")?,
        "networkReference": row_text(&row, "network_reference")?,
        "merchantId": row_uuid_text(&row, "merchant_id")?,
        "payerPhone": Value::Null,
        "payerName": Value::Null,
        "merchantStatus": row_text(&row, "merchant_status")?,
        "kybStatus": row_text(&row, "kyb_status")?,
        "riskTier": row_text(&row, "risk_tier")?,
        "contactPhone": row_text(&row, "contact_phone")?,
        "contactEmail": row_text(&row, "contact_email")?,
        "railCode": row_text(&row, "rail_code")?,
        "railName": row_text(&row, "rail_name")?,
        "collectionMode": row_text(&row, "collection_mode")?,
        "gatewayCode": row_text(&row, "gateway_code")?,
        "gatewayName": row_text(&row, "gateway_name")?,
    })))
}

/// `loadMerchant`.
async fn load_merchant_context(
    pool: &PgPool,
    merchant_id: &str,
) -> Result<Option<Value>, ApiError> {
    let Ok(merchant_id) = Uuid::parse_str(merchant_id) else {
        return Ok(None);
    };
    let row = sqlx::query(
        "SELECT id, legal_name, trade_name, registration_no, tax_id, business_category, country, \
                status::text AS status, kyb_status::text AS kyb_status, \
                risk_tier::text AS risk_tier, contact_phone, contact_email, \
                payout_bank_details_json \
         FROM merchants WHERE id = $1::uuid",
    )
    .bind(merchant_id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(json!({
        "id": get::<Uuid>(&row, "id")?.to_string(),
        "legalName": row_text(&row, "legal_name")?,
        "tradeName": row_text(&row, "trade_name")?,
        "registrationNo": row_text(&row, "registration_no")?,
        "taxId": row_text(&row, "tax_id")?,
        "businessCategory": row_text(&row, "business_category")?,
        "country": row_text(&row, "country")?,
        "status": row_text(&row, "status")?,
        "kybStatus": row_text(&row, "kyb_status")?,
        "riskTier": row_text(&row, "risk_tier")?,
        "contactPhone": row_text(&row, "contact_phone")?,
        "contactEmail": row_text(&row, "contact_email")?,
        "payoutBankDetailsJson": opt_get::<Value>(&row, "payout_bank_details_json")?
            .unwrap_or(Value::Null),
    })))
}

/// `loadWallet`.
async fn load_wallet_context(
    pool: &PgPool,
    merchant_id: &str,
    currency: &str,
) -> Result<Option<Value>, ApiError> {
    let Ok(merchant_id) = Uuid::parse_str(merchant_id) else {
        return Ok(None);
    };
    let row = sqlx::query(
        "SELECT id, currency, status::text AS status FROM wallets \
         WHERE merchant_id = $1::uuid AND currency = $2 \
         ORDER BY created_at ASC LIMIT 1",
    )
    .bind(merchant_id)
    .bind(currency)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(json!({
        "id": get::<Uuid>(&row, "id")?.to_string(),
        "currency": row_text(&row, "currency")?,
        "status": row_text(&row, "status")?,
    })))
}

/// `loadAmlCase`.
async fn load_aml_case_context(pool: &PgPool, case_id: Uuid) -> Result<Option<Value>, ApiError> {
    let row = sqlx::query(
        "SELECT id, subject_type::text AS subject_type, subject_id, trigger_reason, \
                severity::text AS severity, status::text AS status, resolution_notes \
         FROM aml_cases WHERE id = $1::uuid",
    )
    .bind(case_id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(json!({
        "id": get::<Uuid>(&row, "id")?.to_string(),
        "subjectType": row_text(&row, "subject_type")?,
        "subjectId": row_text(&row, "subject_id")?,
        "triggerReason": row_text(&row, "trigger_reason")?,
        "severity": row_text(&row, "severity")?,
        "status": row_text(&row, "status")?,
        "resolutionNotes": row_text(&row, "resolution_notes")?,
    })))
}

/// `buildCanonicalReportContext` with the database rows the write module owns.
async fn build_generation_context(
    state: &AppState,
    report: &ReportDb,
    payload: &Value,
) -> Result<Value, ApiError> {
    let pool = &state.pools.main;
    let settings = load_report_settings(pool).await?;
    let attempt = if report.subject_type == "PAYMENT_ATTEMPT" {
        load_attempt_context(pool, &report.subject_id).await?
    } else {
        None
    };
    let merchant_id = attempt
        .as_ref()
        .and_then(|attempt| attempt.get("merchantId"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            payload
                .get("merchantId")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    let merchant = match &merchant_id {
        Some(merchant_id) => load_merchant_context(pool, merchant_id).await?,
        None => None,
    };
    let currency = attempt
        .as_ref()
        .and_then(|attempt| attempt.get("currency"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            payload
                .get("currency")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "LYD".to_owned());
    let wallet = match merchant
        .as_ref()
        .and_then(|merchant| merchant.get("id"))
        .and_then(Value::as_str)
    {
        Some(merchant_id) => load_wallet_context(pool, merchant_id, &currency).await?,
        None => None,
    };
    let aml_case = match report.aml_case_id {
        Some(case_id) => load_aml_case_context(pool, case_id).await?,
        None => None,
    };
    let report_context = pg_compliance::context::ReportContextReport {
        id: report.id.to_string(),
        report_type: report.report_type.clone(),
        report_code: report.report_code.clone(),
        authority: report.authority.clone(),
        period_start: report.period_start.map(iso_naive),
        period_end: report.period_end.map(iso_naive),
        period_key: report.period_key.clone(),
        due_at: report.due_at.map(iso_naive),
        required_output_formats: report.required_output_formats.clone(),
    };
    Ok(pg_compliance::context::build_canonical_value(
        &report_context,
        payload,
        &settings,
        attempt.as_ref(),
        merchant.as_ref(),
        wallet.as_ref(),
        aml_case.as_ref(),
    ))
}

/// Render one output from the stored schema. The canonical context is built by the caller.
async fn generate_output_one(
    state: &AppState,
    schema: Option<&GenerationSchema>,
    format: &str,
    context: &Value,
) -> Result<GeneratedOutput, ApiError> {
    let Some(schema) = schema else {
        let empty: Vec<u8> = Vec::new();
        let sha256 = pg_crypto::sha256_hex(&empty);
        return Ok(GeneratedOutput {
            format: format.to_owned(),
            text: (format == "XML").then(String::new),
            sha256,
            bytes: empty,
            validation_status: "NOT_GENERATED".to_owned(),
            errors: vec![json!({
                "path": "/",
                "rule": "schema",
                "message": format!("No {format} schema is configured for this report"),
            })],
            schema_id: None,
            schema_version: None,
        });
    };
    match format {
        "XML" => {
            let compiled: pg_compliance::xml::CompiledSchema =
                serde_json::from_value(schema.compiled.clone()).map_err(|_| {
                    ApiError::new(
                        409,
                        "REPORT_SCHEMA_NOT_COMPILED",
                        "The XSD schema has not been compiled yet",
                    )
                })?;
            let blueprint = pg_compliance::generator::Blueprint::from_value(&schema.mapping);
            let text = pg_compliance::generator::generate(&compiled, &blueprint, context)
                .map_err(|_| ApiError::server_error())?;
            let validation =
                pg_compliance::generator::validate_xml_with_blueprint(&compiled, &blueprint, &text);
            let errors =
                serde_json::to_value(&validation.issues).map_err(|_| ApiError::server_error())?;
            let bytes = text.as_bytes().to_vec();
            let sha256 = pg_crypto::sha256_hex(&bytes);
            Ok(GeneratedOutput {
                format: format.to_owned(),
                text: Some(text),
                sha256,
                bytes,
                validation_status: output_validation_status(&schema.status, validation.valid)
                    .to_owned(),
                errors: errors.as_array().cloned().unwrap_or_default(),
                schema_id: Some(schema.id),
                schema_version: Some(schema.version),
            })
        }
        "DOCX" => {
            let narrative: pg_office::DocxNarrativeSchema =
                serde_json::from_value(schema.compiled.clone()).map_err(|_| {
                    ApiError::new(
                        409,
                        "REPORT_SCHEMA_NOT_COMPILED",
                        "The DOCX schema has not been compiled yet",
                    )
                })?;
            let render_context = docx_render_context(&narrative, context);
            let (bytes, issues) = pg_office::render_regulatory_docx(&narrative, &render_context)
                .map_err(|_| ApiError::server_error())?;
            let errors = serde_json::to_value(&issues).map_err(|_| ApiError::server_error())?;
            let sha256 = pg_crypto::sha256_hex(&bytes);
            Ok(GeneratedOutput {
                format: format.to_owned(),
                text: None,
                bytes,
                sha256,
                validation_status: output_validation_status(&schema.status, issues.is_empty())
                    .to_owned(),
                errors: errors.as_array().cloned().unwrap_or_default(),
                schema_id: Some(schema.id),
                schema_version: Some(schema.version),
            })
        }
        _ => {
            let workbook: pg_office::WorkbookSchema =
                serde_json::from_value(schema.compiled.clone()).map_err(|_| {
                    ApiError::new(
                        409,
                        "REPORT_SCHEMA_NOT_COMPILED",
                        "The XLSX schema has not been compiled yet",
                    )
                })?;
            let render_context = workbook_render_context(&workbook, context);
            let template = stored_template_bytes(
                state,
                schema.template_object_id,
                schema.template_ciphertext.as_deref(),
            )
            .await?;
            let (bytes, issues) = if let Some(template_bytes) = template {
                let template =
                    pg_office::WorkbookTemplate::parse(&template_bytes).map_err(|_| {
                        ApiError::new(
                            409,
                            "REPORT_SCHEMA_TEMPLATE_UNREADABLE",
                            "The workbook template cannot be read",
                        )
                    })?;
                let binding: Option<pg_office::XlsxTemplateBinding> = match &schema.template_binding
                {
                    None | Some(Value::Null) => None,
                    Some(value) => Some(serde_json::from_value(value.clone()).map_err(|_| {
                        ApiError::new(
                            409,
                            "REPORT_SCHEMA_TEMPLATE_BINDING_INVALID",
                            "The workbook template binding is invalid",
                        )
                    })?),
                };
                pg_office::render_regulatory_workbook(
                    &workbook,
                    &render_context,
                    Some(&template),
                    binding.as_ref(),
                )
            } else {
                pg_office::render_regulatory_workbook(&workbook, &render_context, None, None)
            }
            .map_err(|_| ApiError::server_error())?;
            let errors = serde_json::to_value(&issues).map_err(|_| ApiError::server_error())?;
            let sha256 = pg_crypto::sha256_hex(&bytes);
            Ok(GeneratedOutput {
                format: format.to_owned(),
                text: None,
                bytes,
                sha256,
                validation_status: output_validation_status(&schema.status, issues.is_empty())
                    .to_owned(),
                errors: errors.as_array().cloned().unwrap_or_default(),
                schema_id: Some(schema.id),
                schema_version: Some(schema.version),
            })
        }
    }
}

/// True when the shared vault is configured; otherwise outputs use the legacy encrypted column
/// exactly like `ReportGenerationService` without an `objectStorage` dependency.
fn object_storage_configured() -> bool {
    std::env::var("OBJECT_STORAGE_KEK_KEYRING")
        .ok()
        .is_some_and(|value| !value.trim().is_empty())
}

/// `ReportGenerationService.store`: stage, lock the current revision and write/replace/supersede.
async fn store_generated_output(
    state: &AppState,
    report_id: Uuid,
    payload_sha256: &str,
    output: &GeneratedOutput,
    allow_regenerate: bool,
) -> Result<(), ApiError> {
    let is_xml = output.format == "XML";
    let payload = if is_xml {
        output.text.clone().unwrap_or_default()
    } else {
        base64_encode(&output.bytes)
    };
    let current = sqlx::query(
        "SELECT id, validation_status::text AS validation_status, storage_object_id \
         FROM regulatory_report_outputs \
         WHERE report_id = $1 AND format = $2::text::\"ReportOutputFormat\" \
           AND superseded_at IS NULL \
         ORDER BY revision DESC LIMIT 1",
    )
    .bind(report_id)
    .bind(&output.format)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(current) = &current {
        let validation_status: String = get(current, "validation_status")?;
        if !allow_regenerate && validation_status == "VALIDATED" {
            return Ok(());
        }
    }

    let has_content = output.validation_status != "NOT_GENERATED" && !output.bytes.is_empty();
    let staged = if has_content && object_storage_configured() {
        let system_authorities = system_stage_authorities(StorageNamespace::RegulatoryReports);
        Some(
            stage_object(
                state,
                StageRequest {
                    namespace: StorageNamespace::RegulatoryReports,
                    actor_type: "SYSTEM_WORKER",
                    actor_id: "report-generation-service",
                    authorities: system_authorities.as_slice(),
                    bytes: &output.bytes,
                    filename: format!(
                        "report-{report_id}.{}",
                        generation_extension(&output.format)
                    ),
                    claimed_mime: Some(generation_content_type(&output.format).to_owned()),
                    owner_merchant_id: None,
                    metadata: json!({
                        "reportId": report_id,
                        "format": output.format.clone(),
                        "sha256": output.sha256.clone(),
                    }),
                },
            )
            .await?,
        )
    } else {
        None
    };
    let content_ciphertext = if staged.is_none() {
        Some(context_encrypt(
            generation_cipher_key(&output.format),
            &payload,
        )?)
    } else {
        None
    };
    let validation_errors = if output.errors.is_empty() {
        None
    } else {
        Some(Value::Array(output.errors.clone()))
    };
    let now = now_naive();

    let write = async {
        let mut transaction = state
            .pools
            .main
            .begin()
            .await
            .map_err(crate::routes::common::database_error)?;
        let locked = sqlx::query(
            "SELECT id, validation_status::text AS validation_status, storage_object_id \
             FROM regulatory_report_outputs \
             WHERE report_id = $1 AND format = $2::text::\"ReportOutputFormat\" \
               AND superseded_at IS NULL \
             ORDER BY revision DESC LIMIT 1 FOR UPDATE",
        )
        .bind(report_id)
        .bind(&output.format)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(crate::routes::common::database_error)?;
        let mut target_id: Option<Uuid> = None;
        if let Some(current) = locked {
            let current_id: Uuid = get(&current, "id")?;
            let current_status: String = get(&current, "validation_status")?;
            if !allow_regenerate && current_status == "VALIDATED" {
                return Ok::<bool, ApiError>(false);
            }
            let current_object: Option<Uuid> = opt_get(&current, "storage_object_id")?;
            if let Some(object_id) = current_object {
                release_object_on(
                    &mut transaction,
                    object_id,
                    "REG_REPORT_OUTPUT",
                    &current_id.to_string(),
                    "report-generation-service",
                    if allow_regenerate {
                        "REGULATORY_REPORT_OUTPUT_REGENERATED"
                    } else {
                        "REGULATORY_REPORT_OUTPUT_REPLACED"
                    },
                )
                .await?;
            }
            if allow_regenerate {
                sqlx::query(
                    "UPDATE regulatory_report_outputs SET superseded_at = $2, updated_at = now() \
                     WHERE id = $1",
                )
                .bind(current_id)
                .bind(now)
                .execute(&mut *transaction)
                .await
                .map_err(crate::routes::common::database_error)?;
            } else {
                sqlx::query(
                    "UPDATE regulatory_report_outputs SET schema_id = $2::uuid, \
                            schema_version = $3, content_ciphertext = $4, \
                            storage_object_id = $5::uuid, content_sha256 = $6, \
                            payload_sha256 = $7, \
                            validation_status = $8::text::\"ReportOutputValidationStatus\", \
                            validation_errors_json = $9::jsonb, generated_at = $10, \
                            updated_at = now() \
                     WHERE id = $1",
                )
                .bind(current_id)
                .bind(output.schema_id)
                .bind(output.schema_version)
                .bind(&content_ciphertext)
                .bind(staged.as_ref().map(|object| object.id))
                .bind(&output.sha256)
                .bind(payload_sha256)
                .bind(&output.validation_status)
                .bind(validation_errors.clone())
                .bind(now)
                .execute(&mut *transaction)
                .await
                .map_err(crate::routes::common::database_error)?;
                target_id = Some(current_id);
            }
        }
        if target_id.is_none() {
            let latest: Option<i32> = sqlx::query_scalar(
                "SELECT revision FROM regulatory_report_outputs \
                 WHERE report_id = $1 AND format = $2::text::\"ReportOutputFormat\" \
                 ORDER BY revision DESC LIMIT 1",
            )
            .bind(report_id)
            .bind(&output.format)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(crate::routes::common::database_error)?;
            let revision = latest.unwrap_or(0).saturating_add(1);
            let created_id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO regulatory_report_outputs \
                 (id, created_at, updated_at, report_id, format, revision, schema_id, \
                  schema_version, content_ciphertext, content_sha256, payload_sha256, \
                  validation_status, validation_errors_json, generated_at, storage_object_id) \
                 VALUES ($1::uuid, $2, $2, $3::uuid, $4::text::\"ReportOutputFormat\", $5, \
                         $6::uuid, $7, $8, $9, $10, \
                         $11::text::\"ReportOutputValidationStatus\", $12::jsonb, $13, $14::uuid)",
            )
            .bind(created_id)
            .bind(now)
            .bind(report_id)
            .bind(&output.format)
            .bind(revision)
            .bind(output.schema_id)
            .bind(output.schema_version)
            .bind(&content_ciphertext)
            .bind(&output.sha256)
            .bind(payload_sha256)
            .bind(&output.validation_status)
            .bind(validation_errors)
            .bind(now)
            .bind(staged.as_ref().map(|object| object.id))
            .execute(&mut *transaction)
            .await
            .map_err(crate::routes::common::database_error)?;
            target_id = Some(created_id);
        }
        if let (Some(object), Some(target_id)) = (&staged, target_id) {
            bind_object(
                &mut transaction,
                object.id,
                "REG_REPORT_OUTPUT",
                &target_id.to_string(),
                "report-generation-service",
                "REGULATORY_REPORT_OUTPUT_GENERATED",
                true,
            )
            .await?;
        }
        transaction
            .commit()
            .await
            .map_err(crate::routes::common::database_error)?;
        Ok::<bool, ApiError>(true)
    }
    .await;
    match write {
        Ok(true) => Ok(()),
        Ok(false) => {
            if let Some(object) = &staged {
                discard_staged(&state.pools.main, object.id).await;
            }
            Ok(())
        }
        Err(error) => {
            if let Some(object) = &staged {
                discard_staged(&state.pools.main, object.id).await;
            }
            Err(error)
        }
    }
}

async fn report_generate_output_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/reports/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(&body, &["formats", "allowRegenerate"])?;
    let requested_formats = report_formats(&body, "formats", 3)?;
    if requested_formats
        .as_ref()
        .is_some_and(|formats| formats.is_empty())
    {
        return Err(invalid_field(
            "formats",
            "too_small",
            "Array must contain at least 1 element(s)",
        ));
    }
    let allow_regenerate = bool_default(&body, "allowRegenerate", false)?;
    let report = load_report(&state.pools.main, id).await?;
    if report.status != "DRAFT" && report.status != "PENDING_CHECKER" {
        return Err(conflict(
            "REPORT_NOT_EDITABLE",
            "Outputs can only be generated for a draft or pending report",
        ));
    }
    let payload_value = read_report_payload(Some(report.payload_ciphertext.as_str()))?;
    ensure_baseline_reporting_schemas(&state.pools.main).await?;
    let rule_id = if report.subject_type == "REPORTING_RULE" {
        Some(report.subject_id.clone())
    } else {
        payload_value
            .get("ruleId")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let formats = requested_formats.unwrap_or_else(|| report.required_output_formats.clone());
    let context = build_generation_context(state, &report, &payload_value).await?;
    let payload_sha256 =
        pg_crypto::sha256_hex(pg_types::js_object_order_string(&payload_value).as_bytes());
    let mut results = Vec::with_capacity(formats.len());
    let mut audit_entries = Vec::with_capacity(formats.len());
    for format in &formats {
        let schema =
            load_generation_schema(&state.pools.main, &report, format, rule_id.as_deref()).await?;
        let output = generate_output_one(state, schema.as_ref(), format, &context).await?;
        store_generated_output(state, report.id, &payload_sha256, &output, allow_regenerate)
            .await?;
        audit_entries.push(json!({
            "format": output.format.clone(),
            "validationStatus": output.validation_status.clone(),
            "sha256": output.sha256.clone(),
        }));
        results.push(json!({
            "format": output.format,
            "validationStatus": output.validation_status,
            "sha256": output.sha256,
            "errors": output.errors,
        }));
    }
    let actor = actor_from_request(principal, request)?;
    write_audit_only(
        state,
        &actor,
        "REGULATORY_REPORT_OUTPUT_GENERATED",
        "REGULATORY_REPORT",
        &report.id.to_string(),
        json!({}),
        Value::Array(audit_entries),
    )
    .await?;
    ok(json!({ "outputs": results }))
}

async fn report_request_approval_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    _payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/reports/", 0)?;
    let report = load_report(&state.pools.main, id).await?;
    if report.status != "DRAFT" {
        return Err(conflict(
            "REPORT_NOT_DRAFT",
            "Only a draft report can be submitted for approval",
        ));
    }
    let pending = sqlx::query(
        "SELECT id FROM approval_requests WHERE subject_type = 'REGULATORY_REPORT' \
         AND subject_id = $1 AND state::text = ANY($2::text[]) ORDER BY created_at DESC LIMIT 1",
    )
    .bind(report.id.to_string())
    .bind(vec!["DRAFT".to_owned(), "PENDING_REVIEW".to_owned()])
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(pending) = pending {
        let approval_id: Uuid = get(&pending, "id")?;
        return Err(conflict(
            "REPORT_APPROVAL_PENDING",
            "This report already has a pending approval",
        )
        .with_details(json!({ "approvalRequestId": approval_id })));
    }
    let actor = actor_from_request(principal, request)?;
    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let approval_id = create_approval_on(
        &mut transaction,
        actor.id,
        "REGULATORY_REPORT",
        &report.id.to_string(),
        json!({
            "reportType": report.report_type,
            "reportCode": report.report_code,
            "periodKey": report.period_key,
            "requiredOutputFormats": report.required_output_formats,
            "payloadSha256": report.payload_sha256,
        }),
        None,
        "STANDARD",
        None,
        Some(plus_days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    sqlx::query(
        "UPDATE regulatory_reports SET status = 'PENDING_CHECKER'::\"RegulatoryReportStatus\", \
                approval_request_id = $2::uuid, updated_at = now() WHERE id = $1",
    )
    .bind(report.id)
    .bind(approval_id)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    write_support::write_audit_with_approval_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "REGULATORY_REPORT_APPROVAL_REQUESTED",
        "REGULATORY_REPORT",
        &report.id.to_string(),
        json!({ "status": "DRAFT" }),
        json!({ "status": "PENDING_CHECKER", "approvalRequestId": approval_id }),
        Some(approval_id),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    accepted(json!({
        "approvalRequestId": approval_id,
        "status": "PENDING_CHECKER",
    }))
}

async fn report_submit_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/reports/", 0)?;
    let body = require_object(read_json(payload).await?)?;
    reject_unknown(
        &body,
        &["submissionRef", "submittedAt", "filingChannel", "checklist"],
    )?;
    let submission_ref = require_str(&body, "submissionRef", 1, 200)?;
    let submitted_at = match optional_str(&body, "submittedAt", 0, 64)? {
        None => None,
        Some(value) => Some(parse_js_date(&value).ok_or_else(|| {
            ApiError::new(
                400,
                "INVALID_SUBMITTED_AT",
                "The submission time is not a valid date",
            )
        })?),
    };
    let filing_channel = optional_str(&body, "filingChannel", 2, 80)?;
    let checklist = enum_checklist(&body, "checklist", &REPORT_SUBMIT_CHECKLIST)?;
    let actor = actor_from_request(principal, request)?;
    let report = submit_report(
        &state.pools.main,
        audit_enabled(state),
        SubmitInput {
            report_id: id,
            submission_ref: &submission_ref,
            submitted_at,
            filing_channel: filing_channel.as_deref(),
            record_manual: true,
            actor: &actor,
        },
    )
    .await?;
    write_audit_only(
        state,
        &actor,
        "REGULATORY_REPORT_SUBMISSION_CHECKLIST",
        "REGULATORY_REPORT",
        &id.to_string(),
        json!({}),
        json!({ "submissionRef": submission_ref, "checklist": checklist }),
    )
    .await?;
    ok(report)
}

async fn report_acknowledge_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/reports/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "status",
            "outcome",
            "decision",
            "accepted",
            "acknowledged",
            "rejected",
            "reason",
            "rejectionReason",
            "checklist",
        ],
    )?;
    let decisions = ["ACKNOWLEDGED", "REJECTED_BY_AUTHORITY"];
    let explicit = match optional_enum(&body, "status", &decisions)? {
        Some(value) => Some(value),
        None => match optional_enum(&body, "outcome", &decisions)? {
            Some(value) => Some(value),
            None => optional_enum(&body, "decision", &decisions)?,
        },
    };
    let accepted = optional_bool(&body, "accepted")?;
    let acknowledged = optional_bool(&body, "acknowledged")?;
    let rejected = optional_bool(&body, "rejected")?;
    let reason = match optional_str(&body, "reason", 0, 2000)? {
        Some(value) => Some(value),
        None => optional_str(&body, "rejectionReason", 0, 2000)?,
    };
    let checklist = enum_checklist(&body, "checklist", &REPORT_ACK_CHECKLIST)?;
    let implicit_rejection = accepted == Some(false)
        || rejected == Some(true)
        || (acknowledged != Some(true) && accepted != Some(true) && reason.is_some());
    let status = explicit.unwrap_or_else(|| {
        if implicit_rejection {
            "REJECTED_BY_AUTHORITY".to_owned()
        } else {
            "ACKNOWLEDGED".to_owned()
        }
    });
    let report = load_report(&state.pools.main, id).await?;
    if report.status != "SUBMITTED" {
        return Err(conflict(
            "REGULATORY_REPORT_NOT_SUBMITTED",
            &format!(
                "The regulatory report is '{}' and cannot be acknowledged",
                report.status
            ),
        )
        .with_details(json!({ "reportId": report.id, "status": report.status })));
    }
    let reason = reason
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    if status == "REJECTED_BY_AUTHORITY" && reason.is_none() {
        return Err(ApiError::new(
            400,
            "REJECTION_REASON_REQUIRED",
            "A rejection by the authority must carry a reason",
        ));
    }
    let actor = actor_from_request(principal, request)?;
    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let current = sqlx::query(
        "SELECT status::text AS status FROM regulatory_reports WHERE id = $1 FOR UPDATE",
    )
    .bind(report.id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        not_found(
            "REGULATORY_REPORT_NOT_FOUND",
            "The regulatory report does not exist",
        )
    })?;
    let current_status: String = get(&current, "status")?;
    if current_status != "SUBMITTED" {
        return Err(conflict(
            "REGULATORY_REPORT_NOT_SUBMITTED",
            &format!("The regulatory report is '{current_status}' and cannot be acknowledged"),
        )
        .with_details(json!({ "reportId": report.id, "status": current_status })));
    }
    sqlx::query(
        "UPDATE regulatory_reports SET status = $2::text::\"RegulatoryReportStatus\", \
                acknowledged_at = CASE WHEN $2 = 'ACKNOWLEDGED' THEN $3 ELSE acknowledged_at END, \
                rejection_reason = CASE WHEN $2 = 'REJECTED_BY_AUTHORITY' THEN $4 \
                                        ELSE rejection_reason END, \
                updated_at = now() \
         WHERE id = $1",
    )
    .bind(report.id)
    .bind(&status)
    .bind(now_naive())
    .bind(&reason)
    .execute(&mut *transaction)
    .await
    .map_err(crate::routes::common::database_error)?;
    write_support::write_audit_with_approval_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        if status == "ACKNOWLEDGED" {
            "REGULATORY_REPORT_ACKNOWLEDGED"
        } else {
            "REGULATORY_REPORT_REJECTED_BY_AUTHORITY"
        },
        "REGULATORY_REPORT",
        &report.id.to_string(),
        json!({ "status": "SUBMITTED" }),
        json!({ "status": status.clone(), "reason": reason.clone(), "checklist": checklist }),
        report.approval_request_id,
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    ok(json!({
        "id": report.id,
        "status": status,
        "reason": reason,
    }))
}

/* ------------------------------------------------------ external filing adapters */

const ADAPTER_PROJECTION: &str =
    "id, created_at, updated_at, name, authority, kind::text AS kind, \
    status::text AS status, endpoint_url, auth_header_name, auth_secret_ciphertext, \
    timeout_seconds, config_json, last_used_at";

fn is_secret_config_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    const NEEDLES: [&str; 5] = ["secret", "token", "password", "authorization", "credential"];
    if NEEDLES.iter().any(|needle| lower.contains(needle)) {
        return true;
    }
    let compact: String = lower
        .chars()
        .filter(|character| *character != '_' && *character != '-')
        .collect();
    compact.contains("apikey") || compact.contains("privatekey")
}

fn redact_config_json(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(redact_config_json).collect()),
        Value::Object(map) => {
            let mut output = Map::new();
            for (key, entry) in map {
                if is_secret_config_key(key) {
                    output.insert(key.clone(), Value::String("[redacted]".to_owned()));
                } else {
                    output.insert(key.clone(), redact_config_json(entry));
                }
            }
            Value::Object(output)
        }
        other => other.clone(),
    }
}

/// `assertSafeAdapterConfig`: a plaintext secret anywhere in `configJson` is refused.
fn assert_safe_adapter_config(value: &Value, path: &str) -> Result<(), ApiError> {
    match value {
        Value::Array(items) => {
            for (index, entry) in items.iter().enumerate() {
                assert_safe_adapter_config(entry, &format!("{path}[{index}]"))?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for (key, entry) in map {
                if is_secret_config_key(key) {
                    return Err(ApiError::new(
                        400,
                        "FILING_ADAPTER_CONFIG_SECRET",
                        format!(
                            "The adapter configuration must not contain a plaintext secret at {path}.{key}"
                        ),
                    ));
                }
                assert_safe_adapter_config(entry, &format!("{path}.{key}"))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn filing_adapter_view(row: &PgRow) -> Result<Value, ApiError> {
    let secret: Option<String> = opt_get(row, "auth_secret_ciphertext")?;
    let config: Option<Value> = opt_get(row, "config_json")?;
    Ok(json!({
        "id": get::<Uuid>(row, "id")?,
        "name": get::<String>(row, "name")?,
        "authority": get::<String>(row, "authority")?,
        "kind": get::<String>(row, "kind")?,
        "status": get::<String>(row, "status")?,
        "endpointUrl": opt_get::<String>(row, "endpoint_url")?,
        "authHeaderName": opt_get::<String>(row, "auth_header_name")?,
        "hasSecret": secret.is_some(),
        "timeoutSeconds": get::<i32>(row, "timeout_seconds")?,
        "configJson": config.map_or(Value::Null, |config| redact_config_json(&config)),
        "lastUsedAt": opt_get::<NaiveDateTime>(row, "last_used_at")?.map(iso_naive),
        "createdAt": iso_naive(get::<NaiveDateTime>(row, "created_at")?),
        "updatedAt": iso_naive(get::<NaiveDateTime>(row, "updated_at")?),
    }))
}

async fn load_filing_adapter(pool: &PgPool, id: Uuid) -> Result<PgRow, ApiError> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {ADAPTER_PROJECTION} FROM external_filing_adapters WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        not_found(
            "FILING_ADAPTER_NOT_FOUND",
            "The filing adapter does not exist",
        )
    })
}

async fn pending_adapter_approval(
    pool: &PgPool,
    adapter_id: Uuid,
) -> Result<Option<Uuid>, ApiError> {
    let row = sqlx::query(
        "SELECT id FROM approval_requests WHERE subject_type = 'FILING_ADAPTER' \
         AND subject_id = $1 AND state::text = ANY($2::text[]) ORDER BY created_at DESC LIMIT 1",
    )
    .bind(adapter_id.to_string())
    .bind(vec!["DRAFT".to_owned(), "PENDING_REVIEW".to_owned()])
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    row.map(|row| get::<Uuid>(&row, "id")).transpose()
}

fn assert_adapter_auth_header(name: Option<&str>) -> Result<(), ApiError> {
    let Some(name) = name else { return Ok(()) };
    let valid = !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    if !valid {
        return Err(ApiError::new(
            400,
            "FILING_ADAPTER_HEADER_INVALID",
            "The auth header name is not valid",
        ));
    }
    const FORBIDDEN: [&str; 4] = ["host", "content-length", "transfer-encoding", "connection"];
    if FORBIDDEN.contains(&name.to_ascii_lowercase().as_str()) {
        return Err(ApiError::new(
            400,
            "FILING_ADAPTER_HEADER_FORBIDDEN",
            "The auth header name is reserved",
        ));
    }
    Ok(())
}

/// `z.string().url()` on an adapter endpoint: any scheme parses, the HTTPS rule is separate.
fn assert_endpoint_syntax(endpoint: Option<&str>) -> Result<(), ApiError> {
    if let Some(value) = endpoint {
        if Url::parse(value).is_err() {
            return Err(invalid_field(
                "endpointUrl",
                "invalid_format",
                "Invalid url",
            ));
        }
    }
    Ok(())
}

fn assert_adapter_endpoint(kind: &str, endpoint: Option<&str>) -> Result<(), ApiError> {
    if kind != "HTTP" {
        return Ok(());
    }
    let Some(endpoint) = endpoint else {
        return Err(ApiError::new(
            400,
            "FILING_ENDPOINT_REQUIRED",
            "An HTTP filing adapter requires an endpoint",
        ));
    };
    assert_filing_endpoint(endpoint)
        .map_err(|message| ApiError::new(400, "FILING_ENDPOINT_INVALID", message))?;
    Ok(())
}

fn adapter_body_str(
    map: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
) -> Result<Option<Option<String>>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(value)) => {
            let length = value.chars().count();
            if length < min || length > max {
                return Err(invalid_field(
                    key,
                    if length < min { "too_small" } else { "too_big" },
                    "String length is out of range",
                ));
            }
            Ok(Some(Some(value.clone())))
        }
        Some(_) => Err(invalid_field(key, "invalid_type", "Expected string")),
    }
}

fn adapter_body_enum(
    map: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
) -> Result<Option<String>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Null) => Err(invalid_field(key, "invalid_type", "Expected string")),
        Some(Value::String(value)) if allowed.contains(&value.as_str()) => Ok(Some(value.clone())),
        Some(_) => Err(invalid_field(key, "invalid_value", "Invalid enum value")),
    }
}

/// `configJson` is `nullable().optional()` on an adapter body: an explicit `null` is meaningful.
fn adapter_config(map: &Map<String, Value>) -> Result<Option<Value>, ApiError> {
    match map.get("configJson") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(Value::Null)),
        Some(Value::Object(_)) => {
            let config = optional_record(map, "configJson")?;
            Ok(config.map(Value::Object))
        }
        Some(_) => Err(invalid_field(
            "configJson",
            "invalid_type",
            "Expected object",
        )),
    }
}

async fn filing_adapter_create_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "name",
            "authority",
            "kind",
            "status",
            "endpointUrl",
            "authHeaderName",
            "authSecret",
            "timeoutSeconds",
            "configJson",
            "checklist",
        ],
    )?;
    let name = require_str(&body, "name", 2, 120)?;
    let authority = match body.get("authority") {
        None => "CBL".to_owned(),
        Some(_) => require_str(&body, "authority", 2, 64)?,
    };
    let kind = adapter_body_enum(&body, "kind", &["MANUAL", "HTTP"])?
        .unwrap_or_else(|| "MANUAL".to_owned());
    let status = adapter_body_enum(&body, "status", &["ACTIVE", "DISABLED"])?
        .unwrap_or_else(|| "ACTIVE".to_owned());
    let endpoint_url = adapter_body_str(&body, "endpointUrl", 0, 500)?;
    let auth_header = adapter_body_str(&body, "authHeaderName", 2, 80)?;
    let auth_secret = adapter_body_str(&body, "authSecret", 4, 4000)?;
    let timeout_seconds = optional_i64(&body, "timeoutSeconds", 5, 120)?.unwrap_or(30);
    let timeout_seconds = i32::try_from(timeout_seconds).map_err(|_| ApiError::server_error())?;
    let config = adapter_config(&body)?.filter(|value| !value.is_null());
    let checklist = checklist(&body, "checklist", &FILING_CREATE_CHECKLIST)?;
    let endpoint_value = endpoint_url.as_ref().and_then(|value| value.as_deref());
    assert_endpoint_syntax(endpoint_value)?;
    assert_adapter_endpoint(&kind, endpoint_value)?;
    assert_adapter_auth_header(auth_header.as_ref().and_then(|value| value.as_deref()))?;
    if let Some(config) = &config {
        assert_safe_adapter_config(config, "configJson")?;
    }
    let actor = actor_from_request(principal, request)?;
    let secret_ciphertext = match auth_secret.as_ref().and_then(|value| value.as_deref()) {
        None => None,
        Some(secret) => Some(context_encrypt("filing-adapter-secret", secret)?),
    };
    let endpoint_value = endpoint_url.clone().flatten();
    let header_value = auth_header.clone().flatten();

    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let adapter_id = pg_types::new_v7();
    let insert = sqlx::query(
        "INSERT INTO external_filing_adapters \
         (id, created_at, updated_at, name, authority, kind, status, endpoint_url, \
          auth_header_name, auth_secret_ciphertext, timeout_seconds, config_json, \
          created_by_user_id) \
         VALUES ($1::uuid, $2, $2, $3, $4, $5::text::\"FilingAdapterKind\", \
                 'DISABLED'::\"FilingAdapterStatus\", $6, $7, NULL, $8, $9::jsonb, $10::uuid)",
    )
    .bind(adapter_id)
    .bind(now_naive())
    .bind(&name)
    .bind(&authority)
    .bind(&kind)
    .bind(&endpoint_value)
    .bind(&header_value)
    .bind(timeout_seconds)
    .bind(&config)
    .bind(actor.id)
    .execute(&mut *transaction)
    .await;
    if let Err(error) = insert {
        if is_unique_violation(&error) {
            return Err(conflict(
                "FILING_ADAPTER_NAME_EXISTS",
                "A filing adapter with this name already exists",
            ));
        }
        return Err(crate::routes::common::database_error(error));
    }
    let approval_id = create_approval_on(
        &mut transaction,
        actor.id,
        "FILING_ADAPTER",
        &adapter_id.to_string(),
        json!({
            "operation": "CREATE",
            "changes": {
                "name": name.clone(),
                "authority": authority.clone(),
                "kind": kind.clone(),
                "status": status,
                "endpointUrl": endpoint_value,
                "authHeaderName": header_value,
                "authSecretCiphertext": secret_ciphertext,
                "timeoutSeconds": timeout_seconds,
                "configJson": config,
            },
            "checklist": checklist.clone(),
        }),
        Some("Filing adapter configuration requires a second person"),
        "STANDARD",
        None,
        Some(plus_days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    write_support::write_audit_with_approval_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "FILING_ADAPTER_PROPOSED",
        "EXTERNAL_FILING_ADAPTER",
        &adapter_id.to_string(),
        json!({}),
        json!({
            "approvalRequestId": approval_id,
            "name": name,
            "authority": authority,
            "kind": kind,
            "checklist": checklist,
        }),
        Some(approval_id),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    let row = load_filing_adapter(&state.pools.main, adapter_id).await?;
    accepted(json!({
        "adapter": filing_adapter_view(&row)?,
        "approvalRequestId": approval_id,
        "status": "PENDING_REVIEW",
    }))
}

async fn filing_adapter_patch_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/filing-adapters/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(
        &body,
        &[
            "name",
            "authority",
            "kind",
            "status",
            "endpointUrl",
            "authHeaderName",
            "authSecret",
            "timeoutSeconds",
            "configJson",
            "checklist",
        ],
    )?;
    let existing = load_filing_adapter(&state.pools.main, id).await?;
    if let Some(approval_id) = pending_adapter_approval(&state.pools.main, id).await? {
        return Err(conflict(
            "FILING_ADAPTER_APPROVAL_PENDING",
            "A filing adapter change is already pending",
        )
        .with_details(json!({ "approvalRequestId": approval_id })));
    }
    let existing_kind: String = get(&existing, "kind")?;
    let existing_endpoint: Option<String> = opt_get(&existing, "endpoint_url")?;
    let existing_header: Option<String> = opt_get(&existing, "auth_header_name")?;
    let kind_update = adapter_body_enum(&body, "kind", &["MANUAL", "HTTP"])?;
    let endpoint_update = adapter_body_str(&body, "endpointUrl", 0, 500)?;
    let header_update = adapter_body_str(&body, "authHeaderName", 2, 80)?;
    let kind = kind_update.clone().unwrap_or(existing_kind);
    let endpoint = match &endpoint_update {
        Some(value) => value.clone(),
        None => existing_endpoint,
    };
    let header = match &header_update {
        Some(value) => value.clone(),
        None => existing_header,
    };
    assert_endpoint_syntax(endpoint.as_deref())?;
    assert_adapter_endpoint(&kind, endpoint.as_deref())?;
    assert_adapter_auth_header(header.as_deref())?;
    let config_update = adapter_config(&body)?;
    if let Some(config) = config_update.as_ref().filter(|value| !value.is_null()) {
        assert_safe_adapter_config(config, "configJson")?;
    }
    let secret_update = adapter_body_str(&body, "authSecret", 4, 4000)?;
    let actor = actor_from_request(principal, request)?;
    let secret_ciphertext = match secret_update.as_ref() {
        None => None,
        Some(None) => Some(Value::Null),
        Some(Some(secret)) => Some(Value::String(context_encrypt(
            "filing-adapter-secret",
            secret,
        )?)),
    };
    let mut changes = Map::new();
    if let Some(name) = optional_str(&body, "name", 2, 120)? {
        changes.insert("name".into(), Value::String(name));
    }
    if let Some(authority) = optional_str(&body, "authority", 2, 64)? {
        changes.insert("authority".into(), Value::String(authority));
    }
    if let Some(kind) = kind_update {
        changes.insert("kind".into(), Value::String(kind));
    }
    if let Some(status) = adapter_body_enum(&body, "status", &["ACTIVE", "DISABLED"])? {
        changes.insert("status".into(), Value::String(status));
    }
    if let Some(endpoint) = endpoint_update {
        changes.insert(
            "endpointUrl".into(),
            endpoint.map_or(Value::Null, Value::String),
        );
    }
    if let Some(header) = header_update {
        changes.insert(
            "authHeaderName".into(),
            header.map_or(Value::Null, Value::String),
        );
    }
    if let Some(secret) = secret_ciphertext {
        changes.insert("authSecretCiphertext".into(), secret);
    }
    if let Some(timeout) = optional_i64(&body, "timeoutSeconds", 5, 120)? {
        changes.insert("timeoutSeconds".into(), Value::from(timeout));
    }
    if let Some(config) = config_update {
        changes.insert("configJson".into(), config);
    }
    let checklist = checklist(&body, "checklist", &FILING_UPDATE_CHECKLIST)?;
    let change_keys: Vec<String> = changes.keys().cloned().collect();

    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let approval_id = create_approval_on(
        &mut transaction,
        actor.id,
        "FILING_ADAPTER",
        &id.to_string(),
        json!({ "operation": "UPDATE", "changes": Value::Object(changes) }),
        Some("Filing adapter configuration requires a second person"),
        "STANDARD",
        None,
        Some(plus_days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    write_support::write_audit_with_approval_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "FILING_ADAPTER_CHANGE_PROPOSED",
        "EXTERNAL_FILING_ADAPTER",
        &id.to_string(),
        json!({
            "name": get::<String>(&existing, "name")?,
            "status": get::<String>(&existing, "status")?,
        }),
        json!({
            "approvalRequestId": approval_id,
            "changes": change_keys,
            "checklist": checklist,
        }),
        Some(approval_id),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    accepted(json!({
        "adapter": filing_adapter_view(&existing)?,
        "approvalRequestId": approval_id,
        "status": "PENDING_REVIEW",
    }))
}

async fn filing_adapter_delete_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    _payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/filing-adapters/", 0)?;
    let existing = load_filing_adapter(&state.pools.main, id).await?;
    if let Some(approval_id) = pending_adapter_approval(&state.pools.main, id).await? {
        return Err(conflict(
            "FILING_ADAPTER_APPROVAL_PENDING",
            "A filing adapter change is already pending",
        )
        .with_details(json!({ "approvalRequestId": approval_id })));
    }
    let actor = actor_from_request(principal, request)?;
    let mut transaction = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let approval_id = create_approval_on(
        &mut transaction,
        actor.id,
        "FILING_ADAPTER",
        &id.to_string(),
        json!({ "operation": "DISABLE", "changes": { "status": "DISABLED" } }),
        Some("Disabling a filing adapter requires a second person"),
        "STANDARD",
        None,
        Some(plus_days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    write_support::write_audit_with_approval_on(
        &mut transaction,
        &actor,
        audit_enabled(state),
        "FILING_ADAPTER_DISABLE_PROPOSED",
        "EXTERNAL_FILING_ADAPTER",
        &id.to_string(),
        json!({ "status": get::<String>(&existing, "status")? }),
        json!({ "approvalRequestId": approval_id }),
        Some(approval_id),
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    accepted(json!({
        "adapter": filing_adapter_view(&existing)?,
        "approvalRequestId": approval_id,
        "status": "PENDING_REVIEW",
    }))
}

/* --------------------------------------------------------------- filing */

fn is_public_ip(address: std::net::IpAddr) -> bool {
    match address {
        std::net::IpAddr::V4(ipv4) => {
            let octets = ipv4.octets();
            !(octets[0] == 0
                || octets[0] == 10
                || (octets[0] == 100 && (64..=127).contains(&octets[1]))
                || octets[0] == 127
                || (octets[0] == 169 && octets[1] == 254)
                || (octets[0] == 172 && (16..=31).contains(&octets[1]))
                || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
                || (octets[0] == 192 && octets[1] == 0 && octets[2] == 2)
                || (octets[0] == 192 && octets[1] == 168)
                || (octets[0] == 198 && (octets[1] == 18 || octets[1] == 19))
                || (octets[0] == 198 && octets[1] == 51 && octets[2] == 100)
                || (octets[0] == 203 && octets[1] == 0 && octets[2] == 113)
                || (224..=239).contains(&octets[0])
                || octets[0] >= 240)
        }
        std::net::IpAddr::V6(ipv6) => {
            let segments = ipv6.segments();
            if ipv6.is_loopback() || ipv6.is_unspecified() {
                return false;
            }
            if let Some(mapped) = ipv6.to_ipv4_mapped() {
                return is_public_ip(std::net::IpAddr::V4(mapped));
            }
            let compatible = segments[..6].iter().all(|segment| *segment == 0);
            if compatible {
                let embedded = std::net::Ipv4Addr::new(
                    (segments[6] >> 8) as u8,
                    (segments[6] & 0xff) as u8,
                    (segments[7] >> 8) as u8,
                    (segments[7] & 0xff) as u8,
                );
                return is_public_ip(std::net::IpAddr::V4(embedded));
            }
            !((segments[0] & 0xfe00) == 0xfc00
                || (segments[0] & 0xffc0) == 0xfe80
                || (segments[0] & 0xff00) == 0xff00
                || (segments[0] == 0x0064 && segments[1] == 0xff9b)
                || segments[0] == 0x0100
                || (segments[0] == 0x2001 && segments[1] == 0)
                || (segments[0] == 0x2001 && segments[1] == 0x0db8)
                || segments[0] == 0x2002)
        }
    }
}

fn filing_error_message(message: &str, code: &str) -> String {
    match code {
        "INSECURE_URL" => "A filing endpoint must use HTTPS".to_owned(),
        "URL_USERINFO" => {
            "A filing endpoint must have a host and no embedded credentials".to_owned()
        }
        "PRIVATE_HOST" => "A filing endpoint must be a public HTTPS address".to_owned(),
        _ => format!("A filing endpoint is not acceptable: {message}"),
    }
}

/// `assertFilingEndpoint`: syntax and literal-host checks (dispatch also resolves the host).
fn assert_filing_endpoint(value: &str) -> Result<Url, String> {
    if value.is_empty() || value.len() > 2_000 {
        return Err(filing_error_message(
            "The URL is empty or too long",
            "INVALID_URL",
        ));
    }
    if value
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(filing_error_message(
            "The URL contains whitespace or control characters",
            "INVALID_URL",
        ));
    }
    let url = Url::parse(value)
        .map_err(|_| filing_error_message("The URL is not valid", "INVALID_URL"))?;
    if url.scheme() != "https" {
        return Err(filing_error_message(
            "Only HTTPS endpoints are allowed",
            "INSECURE_URL",
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(filing_error_message(
            "URL credentials are not allowed",
            "URL_USERINFO",
        ));
    }
    if url.fragment().is_some() {
        return Err(filing_error_message(
            "URL fragments are not allowed",
            "URL_FRAGMENT",
        ));
    }
    let host = url
        .host_str()
        .ok_or_else(|| "A filing endpoint must have a host and no embedded credentials".to_owned())?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host.is_empty() {
        return Err("A filing endpoint must have a host and no embedded credentials".to_owned());
    }
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return Err(filing_error_message(
            "Local host names are not allowed",
            "PRIVATE_HOST",
        ));
    }
    if host
        .parse::<std::net::IpAddr>()
        .is_ok_and(|address| !is_public_ip(address))
    {
        return Err(filing_error_message(
            "Private, loopback and link-local addresses are not allowed",
            "PRIVATE_HOST",
        ));
    }
    Ok(url)
}

struct FilingResult {
    status: &'static str,
    external_ref: Option<String>,
    response_code: Option<i32>,
    response_body: Option<String>,
    error_message: Option<String>,
}

fn filing_failed(message: impl Into<String>) -> FilingResult {
    FilingResult {
        status: "FAILED",
        external_ref: None,
        response_code: None,
        response_body: None,
        error_message: Some(message.into()),
    }
}

/// The filing egress policy: any operator-configured public host, the endpoint's own port and
/// HTTPS only (`assertFilingEndpoint` never sets the TypeScript `allowInsecure` option).
fn filing_policy(endpoint: &Url) -> EgressPolicy {
    let mut policy = EgressPolicy::new(HostAllowlist::new(&[]).with_allow_any());
    if let Some(port) = endpoint.port() {
        policy = policy.with_port(port);
    }
    policy
}

/// `validateWebhookUrl` + `resolvePinnedAddress` at dispatch: the name is resolved exactly once,
/// every answer must be public and the first address is pinned. The HTTP client is then built with
/// `reqwest::ClientBuilder::resolve`, so the TCP peer is that address while `Host` and TLS SNI
/// remain the endpoint host name: a name that re-resolves between this check and the connect
/// cannot redirect the filing (DNS rebinding).
fn filing_target(endpoint: &Url, resolver: &dyn Resolver) -> Result<ResolvedTarget, String> {
    pg_egress::validate_target_with(endpoint.as_str(), &filing_policy(endpoint), resolver)
        .map_err(|error| filing_error_message(&error.to_string(), error.code()))
}

/// Resolve off the async worker thread: [`Resolver::resolve`] is a blocking `getaddrinfo`.
async fn resolve_filing_target(endpoint: &Url) -> Result<ResolvedTarget, String> {
    let endpoint = endpoint.clone();
    tokio::task::spawn_blocking(move || filing_target(&endpoint, &SystemResolver))
        .await
        .map_err(|error| {
            filing_error_message(
                &format!("The address check could not complete: {error}"),
                "NETWORK",
            )
        })?
}

/// The request URL keeps the endpoint host name; a trailing root dot is normalised so the pinned
/// client dials the exact name it registered (an IP literal is never rewritten).
fn filing_request_url(target: &ResolvedTarget) -> Result<Url, String> {
    let mut url = target.url.clone();
    if target.tls_server_name().is_some() && url.host_str() != Some(target.host.as_str()) {
        url.set_host(Some(target.host.as_str())).map_err(|_| {
            filing_error_message("The filing endpoint host is not valid", "INVALID_URL")
        })?;
    }
    Ok(url)
}

/// A client pinned to the checked address of one filing target.
fn build_filing_client(
    target: &ResolvedTarget,
    timeout: Duration,
) -> Result<reqwest::Client, String> {
    pg_mtls::install_crypto_provider();
    reqwest::Client::builder()
        // No redirect: the only acceptable answer is the endpoint's own response.
        .redirect(reqwest::redirect::Policy::none())
        // Never route a filing through an ambient HTTP proxy.
        .no_proxy()
        .https_only(target.secure)
        .connect_timeout(timeout)
        .read_timeout(timeout)
        // The hard deadline covers the response body too (the TypeScript `deadlineMs`).
        .timeout(timeout)
        .pool_max_idle_per_host(0)
        // The pin: this host always connects to the address that passed validation.
        .resolve(target.host.as_str(), target.pinned_socket_addr())
        .build()
        .map_err(|error| {
            filing_error_message(
                &format!("The HTTP client could not be built: {error}"),
                "NETWORK",
            )
        })
}

/// The adapter auth header. A bad name or value is refused without echoing the secret.
fn filing_auth_header(name: &str, secret: &str) -> Result<(HeaderName, HeaderValue), String> {
    let header = HeaderName::from_bytes(name.trim().as_bytes()).map_err(|_| {
        filing_error_message(
            "The adapter auth header name is not a valid HTTP header",
            "INVALID_ADAPTER",
        )
    })?;
    let value = HeaderValue::from_str(secret).map_err(|_| {
        filing_error_message(
            "The adapter secret cannot be sent as an HTTP header",
            "INVALID_ADAPTER",
        )
    })?;
    Ok((header, value))
}

/// A transport failure as the TypeScript `postPinned` / `toFilingError` message: a timeout is
/// `TIMEOUT`, everything else `NETWORK`. The URL is stripped (it can carry a query secret) and the
/// adapter secret is never part of a client error.
fn filing_transport_message(error: reqwest::Error) -> String {
    if error.is_timeout() {
        return filing_error_message(&EgressError::Timeout.to_string(), "TIMEOUT");
    }
    filing_error_message(
        &EgressError::network(format!("Connection failed: {}", error.without_url())).to_string(),
        "NETWORK",
    )
}

/// The answer is kept to `RESPONSE_TEXT_CHARS * 4` bytes (`postPinned` `maxResponseBytes`), and no
/// more than that is ever buffered.
async fn read_filing_body(response: reqwest::Response) -> Result<String, String> {
    let limit = FILING_RESPONSE_CHARS.saturating_mul(4);
    let mut collected: Vec<u8> = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(error) => return Err(filing_transport_message(error)),
        };
        let remaining = limit.saturating_sub(collected.len());
        if remaining == 0 {
            break;
        }
        let keep = chunk.len().min(remaining);
        collected.extend_from_slice(&chunk[..keep]);
        if keep < chunk.len() {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&collected)
        .chars()
        .take(FILING_RESPONSE_CHARS)
        .collect())
}

/// `dispatchFiling`: HTTPS-only, no redirects, a name resolved once and pinned, capped answer,
/// optional auth header.
async fn dispatch_filing(
    kind: &str,
    endpoint_url: Option<&str>,
    auth_header_name: Option<&str>,
    secret: Option<&str>,
    timeout_seconds: i32,
    request_body: &Value,
) -> FilingResult {
    if kind == "MANUAL" {
        return filing_failed(
            "The manual adapter does not dispatch; record the authority reference",
        );
    }
    let Some(endpoint_url) = endpoint_url else {
        return filing_failed("The adapter has no endpoint");
    };
    let endpoint = match assert_filing_endpoint(endpoint_url) {
        Ok(url) => url,
        Err(message) => return filing_failed(message),
    };
    // Resolve once and pin. The HTTP client is built with `reqwest::ClientBuilder::resolve`, so it
    // never consults DNS again: the socket peer is the checked address.
    let target = match resolve_filing_target(&endpoint).await {
        Ok(target) => target,
        Err(message) => return filing_failed(message),
    };
    let request_url = match filing_request_url(&target) {
        Ok(url) => url,
        Err(message) => return filing_failed(message),
    };
    let timeout_seconds = timeout_seconds.clamp(5, 120);
    let timeout_ms = u64::try_from(timeout_seconds).unwrap_or(120) * 1_000;
    let timeout = Duration::from_millis(timeout_ms);
    let client = match build_filing_client(&target, timeout) {
        Ok(client) => client,
        Err(message) => return filing_failed(message),
    };
    let body = match serde_json::to_string(request_body) {
        Ok(body) => body,
        Err(_) => return filing_failed("The filing request could not be serialised"),
    };
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(
        USER_AGENT,
        HeaderValue::from_static("PaymentGateway-Filing/1"),
    );
    if let (Some(name), Some(secret)) = (auth_header_name, secret) {
        match filing_auth_header(name, secret) {
            Ok((name, value)) => {
                headers.insert(name, value);
            }
            Err(message) => return filing_failed(message),
        }
    }
    let response = match client
        .post(request_url)
        .headers(headers)
        .body(body)
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) => return filing_failed(filing_transport_message(error)),
    };
    // `postPinned` never follows a redirect; a 3xx answer is refused instead of being stored.
    if let Err(error) = pg_egress::ensure_not_redirect(response.status().as_u16()) {
        return filing_failed(filing_error_message(&error.to_string(), error.code()));
    }
    let status = i32::from(response.status().as_u16());
    let body = match read_filing_body(response).await {
        Ok(body) => body,
        Err(message) => return filing_failed(message),
    };
    let external_ref = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|parsed| {
            ["reference", "submissionRef", "id"]
                .iter()
                .find_map(|key| parsed.get(*key).and_then(Value::as_str).map(str::to_owned))
        });
    if (200..300).contains(&status) {
        let fallback = format!("HTTP-{}", Utc::now().timestamp_millis());
        FilingResult {
            status: "SUBMITTED",
            external_ref: Some(external_ref.unwrap_or(fallback)),
            response_code: Some(status),
            response_body: Some(body),
            error_message: None,
        }
    } else {
        FilingResult {
            status: "FAILED",
            external_ref,
            response_code: Some(status),
            response_body: Some(body),
            error_message: Some(format!("The filing endpoint returned HTTP {status}")),
        }
    }
}

/* -------------------------------------------- authorized object reads */

#[derive(Debug, Clone)]
struct StorageObjectDb {
    id: Uuid,
    bucket: String,
    namespace: String,
    storage_key: String,
    status: String,
    sha256_hex: String,
    byte_size: i64,
    chunk_size_bytes: i32,
    chunk_count: i32,
    detected_mime_type: String,
    original_filename: Option<String>,
    kek_key_version: i32,
    wrapped_dek: Vec<u8>,
    dek_nonce: Vec<u8>,
    stream_nonce_prefix: Vec<u8>,
    owner_merchant_id: Option<Uuid>,
    required_authority: String,
    confidentiality_tier: String,
    gc_claim_token: Option<Uuid>,
}

fn storage_object_from_row(row: &PgRow) -> Result<StorageObjectDb, ApiError> {
    Ok(StorageObjectDb {
        id: get(row, "id")?,
        bucket: get(row, "bucket")?,
        namespace: get(row, "namespace")?,
        storage_key: get(row, "storage_key")?,
        status: get(row, "status")?,
        sha256_hex: get(row, "sha256_hex")?,
        byte_size: get(row, "byte_size")?,
        chunk_size_bytes: get(row, "chunk_size_bytes")?,
        chunk_count: get(row, "chunk_count")?,
        detected_mime_type: get(row, "detected_mime_type")?,
        original_filename: opt_get(row, "original_filename")?,
        kek_key_version: get(row, "kek_key_version")?,
        wrapped_dek: get(row, "wrapped_dek")?,
        dek_nonce: get(row, "dek_nonce")?,
        stream_nonce_prefix: get(row, "stream_nonce_prefix")?,
        owner_merchant_id: opt_get(row, "owner_merchant_id")?,
        required_authority: get(row, "required_authority")?,
        confidentiality_tier: get(row, "confidentiality_tier")?,
        gc_claim_token: opt_get(row, "gc_claim_token")?,
    })
}

#[allow(clippy::too_many_arguments)]
async fn write_access_log(
    pool: &PgPool,
    object_id: Uuid,
    actor_id: &str,
    action: &str,
    allowed: bool,
    denial_reason: Option<&str>,
    holder_type: &str,
    holder_id: &str,
    ip_address: Option<&str>,
    bytes_served: Option<i64>,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO storage_object_access_logs \
         (object_id, actor_type, actor_id, action, allowed, denial_reason, holder_type, holder_id, \
          ip_address, bytes_served) \
         VALUES ($1::uuid, 'ADMIN', $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(object_id)
    .bind(actor_id)
    .bind(action)
    .bind(allowed)
    .bind(denial_reason)
    .bind(holder_type)
    .bind(holder_id)
    .bind(ip_address)
    .bind(bytes_served)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(crate::routes::common::database_error)
}

/// `routeClient.readAuthorized`: status gates, holder lock, tenant/authority and pgos1.
async fn read_authorized_object(
    pool: &PgPool,
    principal: &Principal,
    object_id: Uuid,
    holder_type: &str,
    holder_id: &str,
    ip_address: Option<&str>,
) -> Result<(Vec<u8>, String, Option<String>), ApiError> {
    let row = sqlx::query(
        "SELECT id, bucket::text AS bucket, namespace::text AS namespace, storage_key, \
                status::text AS status, sha256_hex, byte_size, chunk_size_bytes, chunk_count, \
                detected_mime_type, original_filename, kek_key_version, wrapped_dek, dek_nonce, \
                stream_nonce_prefix, owner_merchant_id, required_authority, \
                confidentiality_tier, gc_claim_token, \
                (SELECT count(*) FROM storage_object_locks l WHERE l.object_id = storage_objects.id \
                 AND l.released_at IS NULL AND l.holder_type = $2 AND l.holder_id = $3) AS matching_locks \
         FROM storage_objects WHERE id = $1",
    )
    .bind(object_id)
    .bind(holder_type)
    .bind(holder_id)
    .fetch_optional(pool)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        not_found(
            "STORAGE_OBJECT_NOT_FOUND",
            &format!("Object {object_id} not found"),
        )
    })?;
    let object = storage_object_from_row(&row)?;
    let matching_locks: i64 = get(&row, "matching_locks")?;
    let actor_id = principal
        .user_id
        .clone()
        .or_else(|| principal.token_id.clone())
        .unwrap_or_else(|| "anonymous".to_owned());
    let deny = |status: u16, code: &'static str, message: String, reason: String| {
        let pool = pool.clone();
        let actor_id = actor_id.clone();
        let holder_type = holder_type.to_owned();
        let holder_id = holder_id.to_owned();
        let ip = ip_address.map(str::to_owned);
        async move {
            let _ = write_access_log(
                &pool,
                object_id,
                &actor_id,
                "READ_DENIED",
                false,
                Some(reason.as_str()),
                &holder_type,
                &holder_id,
                ip.as_deref(),
                None,
            )
            .await;
            ApiError::new(status, code, message)
        }
    };
    match object.status.as_str() {
        "ACTIVE" => {}
        "QUARANTINE_PENDING_AV" | "QUARANTINE_REJECTED" => {
            return Err(deny(
                423,
                "STORAGE_OBJECT_QUARANTINED",
                format!(
                    "Object {} cannot be downloaded while in {} state",
                    object.id, object.status
                ),
                format!("Object status is {}", object.status),
            )
            .await)
        }
        "PURGED" => {
            return Err(deny(
                409,
                "STORAGE_OBJECT_PURGED",
                format!("Object {} is in {} state", object.id, object.status),
                format!("Object status is {}", object.status),
            )
            .await)
        }
        _ => {
            return Err(deny(
                409,
                "STORAGE_OBJECT_STAGING_NOT_READY",
                format!("Object {} is in {} state", object.id, object.status),
                format!("Object status is {}", object.status),
            )
            .await)
        }
    }
    if object.gc_claim_token.is_some() {
        return Err(deny(
            409,
            "STORAGE_OBJECT_GC_IN_PROGRESS",
            format!("Object {} is being collected", object.id),
            "Object is being collected".to_owned(),
        )
        .await);
    }
    if matching_locks == 0 {
        return Err(deny(
            403,
            "STORAGE_ACCESS_DENIED",
            "Requested object is not bound to the specified domain record".to_owned(),
            format!(
                "Object {} is not locked by {holder_type}:{holder_id}",
                object.id
            ),
        )
        .await);
    }
    if let Some(owner) = object.owner_merchant_id {
        let cross_tenant = principal
            .merchant_id
            .as_deref()
            .is_some_and(|merchant| merchant != owner.to_string());
        if cross_tenant {
            return Err(deny(
                403,
                "STORAGE_TENANT_MISMATCH",
                "Cross-tenant access to storage object is forbidden".to_owned(),
                format!("Actor merchant != object owner {owner}"),
            )
            .await);
        }
    }
    let has_super_admin = principal
        .authorities
        .iter()
        .any(|authority| authority == "*" || authority == "system:storage:admin");
    let accepted: Vec<String> = StorageNamespace::all()
        .into_iter()
        .find(|namespace| namespace.as_str() == object.namespace)
        .map(|namespace| {
            namespace
                .policy()
                .required_authorities
                .iter()
                .map(|value| (*value).to_owned())
                .collect()
        })
        .unwrap_or_default();
    let has_authority = has_super_admin
        || object.confidentiality_tier == "PUBLIC_BRAND"
        || accepted
            .iter()
            .any(|authority| principal.authorities.iter().any(|held| held == authority))
        || principal
            .authorities
            .iter()
            .any(|held| held == &object.required_authority);
    if !has_authority {
        return Err(deny(
            403,
            "STORAGE_ACCESS_DENIED",
            format!(
                "Actor lacks required authority \"{}\" to read object {}",
                object.required_authority, object.id
            ),
            format!("Missing required authority: {}", object.required_authority),
        )
        .await);
    }
    let bytes = read_blob_bytes(&object).await.map_err(|error| {
        tracing::error!(object = %object.id, error = %error, "object-storage read failed");
        ApiError::new(
            503,
            "STORAGE_OBJECT_UNAVAILABLE",
            "The storage vault is unavailable",
        )
    })?;
    let served = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
    let _ = write_access_log(
        pool,
        object.id,
        &actor_id,
        "READ_AUTHORIZED",
        true,
        None,
        holder_type,
        holder_id,
        ip_address,
        Some(served),
    )
    .await;
    Ok((bytes, object.detected_mime_type, object.original_filename))
}

async fn read_blob_bytes(object: &StorageObjectDb) -> Result<Vec<u8>, String> {
    let bucket = BucketTier::parse(&object.bucket)
        .ok_or_else(|| format!("invalid bucket {}", object.bucket))?;
    let store = blob_store()
        .await
        .map_err(|error| format!("blob store unavailable: {}", error.message))?;
    let stream = store
        .read_bytes(bucket, &object.storage_key)
        .await
        .map_err(|error| error.to_string())?;
    let keyring_spec = std::env::var("OBJECT_STORAGE_KEK_KEYRING")
        .map_err(|_| "OBJECT_STORAGE_KEK_KEYRING is not configured".to_owned())?;
    let active = std::env::var("OBJECT_STORAGE_ACTIVE_KEK_VERSION")
        .ok()
        .and_then(|value| value.parse::<u32>().ok());
    let keyring = KekKeyring::parse(&keyring_spec, active).map_err(|error| error.to_string())?;
    let metadata = ObjectCryptoMetadata {
        kek_version: u32::try_from(object.kek_key_version).map_err(|error| error.to_string())?,
        wrapped_dek: base64_encode(&object.wrapped_dek),
        dek_nonce: base64_encode(&object.dek_nonce),
        stream_prefix: base64_encode(&object.stream_nonce_prefix),
        chunk_size: u64::try_from(object.chunk_size_bytes).map_err(|error| error.to_string())?,
        chunk_count: u64::try_from(object.chunk_count).map_err(|error| error.to_string())?,
        plaintext_sha256: object.sha256_hex.clone(),
        plaintext_size: u64::try_from(object.byte_size).map_err(|error| error.to_string())?,
    };
    decrypt_pgos1(object.id, &stream, &keyring, &metadata).map_err(|error| error.to_string())
}

struct ReportOutputContent {
    id: Uuid,
    format: String,
    storage_object_id: Option<Uuid>,
    content_ciphertext: Option<String>,
    content_sha256: String,
}

async fn report_output_content(
    state: &AppState,
    report: &ReportDb,
    principal: &Principal,
    format: &str,
    client_ip: Option<&str>,
) -> Result<Vec<u8>, ApiError> {
    let row = sqlx::query(
        "SELECT id, format::text AS format, storage_object_id, content_ciphertext, content_sha256 \
         FROM regulatory_report_outputs \
         WHERE report_id = $1 AND format::text = $2 AND superseded_at IS NULL \
         ORDER BY revision DESC LIMIT 1",
    )
    .bind(report.id)
    .bind(format)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| {
        conflict(
            "REPORT_OUTPUT_NOT_READY",
            &format!("The {format} output has not been generated"),
        )
        .with_details(json!({ "format": format, "reason": "NOT_GENERATED" }))
    })?;
    let output = ReportOutputContent {
        id: get(&row, "id")?,
        format: get(&row, "format")?,
        storage_object_id: opt_get(&row, "storage_object_id")?,
        content_ciphertext: opt_get(&row, "content_ciphertext")?,
        content_sha256: get(&row, "content_sha256")?,
    };
    let content = if let Some(object_id) = output.storage_object_id {
        read_authorized_object(
            &state.pools.main,
            principal,
            object_id,
            "REG_REPORT_OUTPUT",
            &output.id.to_string(),
            client_ip,
        )
        .await?
        .0
    } else if let Some(ciphertext) = output.content_ciphertext.as_deref() {
        let key_id = match output.format.as_str() {
            "XML" => "reporting-xml",
            "DOCX" => "reporting-docx",
            _ => "reporting-xlsx",
        };
        let plain = context_decrypt(key_id, ciphertext)?;
        if output.format == "XML" {
            plain.into_bytes()
        } else {
            base64_decode(&plain).ok_or_else(|| {
                ApiError::new(
                    409,
                    "REPORT_OUTPUT_NOT_READY",
                    "The stored report output has no content",
                )
            })?
        }
    } else {
        return Err(conflict(
            "REPORT_OUTPUT_NOT_READY",
            &format!("The {} output has no content", output.format),
        )
        .with_details(json!({ "format": output.format, "reason": "NOT_GENERATED" })));
    };
    if pg_crypto::sha256_hex(&content) != output.content_sha256 {
        return Err(conflict(
            "REPORT_OUTPUT_HASH_MISMATCH",
            "The stored report output failed its integrity check",
        ));
    }
    Ok(content)
}

fn filing_content_type(format: &str) -> &'static str {
    match format {
        "XML" => "application/xml",
        "DOCX" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        _ => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    }
}

fn filing_extension(format: &str) -> &'static str {
    match format {
        "XML" => "xml",
        "DOCX" => "docx",
        _ => "xlsx",
    }
}

async fn report_file_impl(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let principal = reporting_authority(principal)?;
    let id = path_id(request, "/internal/admin/aml/reports/", 0)?;
    let body = optional_object(&read_json(payload).await?)?;
    reject_unknown(&body, &["adapterId", "checklist"])?;
    let adapter_id = require_str(&body, "adapterId", 1, 64)?;
    let checklist = enum_checklist(&body, "checklist", &REPORT_SUBMIT_CHECKLIST)?;
    let actor = actor_from_request(principal, request)?;
    let report = load_report(&state.pools.main, id).await?;
    if report.status != "APPROVED" {
        return Err(conflict(
            "REGULATORY_REPORT_NOT_APPROVED",
            "Only an approved report can be filed",
        ));
    }
    let adapter_uuid = Uuid::parse_str(&adapter_id).map_err(|_| {
        not_found(
            "FILING_ADAPTER_NOT_FOUND",
            "The filing adapter does not exist",
        )
    })?;
    let adapter = load_filing_adapter(&state.pools.main, adapter_uuid).await?;
    let adapter_status: String = get(&adapter, "status")?;
    if adapter_status != "ACTIVE" {
        return Err(conflict(
            "FILING_ADAPTER_DISABLED",
            "The filing adapter is disabled",
        ));
    }
    let adapter_authority: String = get(&adapter, "authority")?;
    if adapter_authority != report.authority {
        return Err(conflict(
            "FILING_ADAPTER_AUTHORITY_MISMATCH",
            "The adapter authority does not match the report",
        ));
    }
    assert_report_submitter(&state.pools.main, &report, actor.id).await?;
    // The output readiness gate runs twice in TS: once here and once inside the submission
    // validator. Keep both so a race reports the same first error.
    let output_states = load_output_states(&state.pools.main, report.id).await?;
    for format in &report.required_output_formats {
        let Some(output) = output_states.iter().find(|output| &output.format == format) else {
            return Err(conflict(
                "REPORT_OUTPUT_NOT_READY",
                &format!("The {format} output has not been generated"),
            )
            .with_details(json!({ "format": format, "reason": "NOT_GENERATED" })));
        };
        if output.validation_status != "VALIDATED" {
            return Err(conflict(
                "REPORT_OUTPUT_NOT_READY",
                &format!("The {format} output is '{}'", output.validation_status),
            )
            .with_details(json!({ "format": format, "reason": output.validation_status })));
        }
        if output.schema_status.as_deref() != Some("CONFIRMED") {
            return Err(conflict(
                "REPORT_OUTPUT_NOT_READY",
                &format!("The {format} schema is not CONFIRMED"),
            )
            .with_details(json!({ "format": format, "reason": "SCHEMA_NOT_CONFIRMED" })));
        }
        if output
            .payload_sha256
            .as_deref()
            .is_some_and(|sha| sha != report.payload_sha256)
        {
            return Err(conflict(
                "REPORT_OUTPUT_NOT_READY",
                &format!("The {format} output is stale"),
            )
            .with_details(json!({ "format": format, "reason": "OUTPUT_STALE" })));
        }
    }
    let (_validated, _rule) =
        validate_report_for_submission(&state.pools.main, report.id, actor.id).await?;

    let mut artifacts = Vec::with_capacity(report.required_output_formats.len());
    for format in &report.required_output_formats {
        let client_ip = write_support::client_ip(request);
        let content =
            report_output_content(state, &report, principal, format, client_ip.as_deref()).await?;
        artifacts.push(json!({
            "format": format,
            "filename": format!("report-{}.{}", report.id, filing_extension(format)),
            "contentType": filing_content_type(format),
            "base64": base64_encode(&content),
        }));
    }
    let request_body = json!({
        "report": {
            "id": report.id,
            "reportCode": report.report_code,
            "reportType": report.report_type,
            "authority": report.authority,
            "periodKey": report.period_key,
            "payloadSha256": report.payload_sha256,
        },
        "artifacts": artifacts,
    });
    let request_sha256 =
        pg_crypto::sha256_hex(pg_types::js_object_order_string(&request_body).as_bytes());
    let existing = sqlx::query(
        "SELECT id, status::text AS status, created_at FROM external_submissions \
         WHERE report_id = $1 AND adapter_id = $2 AND status::text IN ('PENDING','SUBMITTED','ACKNOWLEDGED') \
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(report.id)
    .bind(adapter_uuid)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(existing) = existing {
        let submission_id: Uuid = get(&existing, "id")?;
        let status: String = get(&existing, "status")?;
        let created_at: NaiveDateTime = get(&existing, "created_at")?;
        let stale_pending = status == "PENDING"
            && (Utc::now().naive_utc() - created_at) > chrono::Duration::minutes(15);
        if !stale_pending {
            return Err(conflict(
                "REPORT_ALREADY_FILING",
                "This report is already being filed through this adapter",
            )
            .with_details(json!({ "submissionId": submission_id, "status": status })));
        }
        sqlx::query(
            "UPDATE external_submissions SET status = 'FAILED'::\"ExternalSubmissionStatus\", \
                    error_message = 'Stale pending filing lease expired', updated_at = now() \
             WHERE id = $1",
        )
        .bind(submission_id)
        .execute(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
    }
    let submission_id = pg_types::new_v7();
    let insert = sqlx::query(
        "INSERT INTO external_submissions \
         (id, created_at, updated_at, report_id, adapter_id, status, request_sha256) \
         VALUES ($1::uuid, $2, $2, $3::uuid, $4::uuid, 'PENDING'::\"ExternalSubmissionStatus\", $5)",
    )
    .bind(submission_id)
    .bind(now_naive())
    .bind(report.id)
    .bind(adapter_uuid)
    .bind(&request_sha256)
    .execute(&state.pools.main)
    .await;
    if let Err(error) = insert {
        if is_unique_violation(&error) {
            return Err(conflict(
                "REPORT_ALREADY_FILING",
                "This report is already being filed through this adapter",
            ));
        }
        return Err(crate::routes::common::database_error(error));
    }

    let secret_ciphertext: Option<String> = opt_get(&adapter, "auth_secret_ciphertext")?;
    let secret = match secret_ciphertext.as_deref() {
        None => None,
        Some(ciphertext) => Some(context_decrypt("filing-adapter-secret", ciphertext)?),
    };
    let kind: String = get(&adapter, "kind")?;
    let endpoint_url: Option<String> = opt_get(&adapter, "endpoint_url")?;
    let auth_header: Option<String> = opt_get(&adapter, "auth_header_name")?;
    let timeout_seconds: i32 = get(&adapter, "timeout_seconds")?;
    let result = dispatch_filing(
        &kind,
        endpoint_url.as_deref(),
        auth_header.as_deref(),
        secret.as_deref(),
        timeout_seconds,
        &request_body,
    )
    .await;
    if result.status != "SUBMITTED" {
        sqlx::query(
            "UPDATE external_submissions SET status = 'FAILED'::\"ExternalSubmissionStatus\", \
                    external_ref = $2, response_code = $3, response_body = $4, \
                    error_message = $5, updated_at = now() \
             WHERE id = $1",
        )
        .bind(submission_id)
        .bind(&result.external_ref)
        .bind(result.response_code)
        .bind(&result.response_body)
        .bind(&result.error_message)
        .execute(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        write_audit_only(
            state,
            &actor,
            "REGULATORY_REPORT_FILING_FAILED",
            "REGULATORY_REPORT",
            &report.id.to_string(),
            json!({}),
            json!({
                "submissionId": submission_id,
                "adapterId": adapter_uuid,
                "responseCode": result.response_code,
                "error": result.error_message,
            }),
        )
        .await?;
        return Err(ApiError::new(
            502,
            "FILING_DISPATCH_FAILED",
            result
                .error_message
                .unwrap_or_else(|| "The filing adapter failed".to_owned()),
        )
        .with_details(json!({ "submissionId": submission_id })));
    }
    let submitted_at = now_naive();
    sqlx::query(
        "UPDATE external_submissions SET status = 'SUBMITTED'::\"ExternalSubmissionStatus\", \
                external_ref = $2, response_code = $3, response_body = $4, submitted_at = $5, \
                updated_at = now() \
         WHERE id = $1",
    )
    .bind(submission_id)
    .bind(&result.external_ref)
    .bind(result.response_code)
    .bind(&result.response_body)
    .bind(submitted_at)
    .execute(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "UPDATE external_filing_adapters SET last_used_at = $2, updated_at = now() WHERE id = $1",
    )
    .bind(adapter_uuid)
    .bind(submitted_at)
    .execute(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    let adapter_name: String = get(&adapter, "name")?;
    let submission_ref = result
        .external_ref
        .clone()
        .unwrap_or_else(|| format!("ADAPTER-{submission_id}"));
    let submitted = match submit_report(
        &state.pools.main,
        audit_enabled(state),
        SubmitInput {
            report_id: report.id,
            submission_ref: &submission_ref,
            submitted_at: Some(submitted_at),
            filing_channel: Some(adapter_name.as_str()),
            record_manual: false,
            actor: &actor,
        },
    )
    .await
    {
        Ok(submitted) => submitted,
        Err(error) => {
            write_audit_only(
                state,
                &actor,
                "REGULATORY_REPORT_FILING_RECONCILE_REQUIRED",
                "REGULATORY_REPORT",
                &report.id.to_string(),
                json!({}),
                json!({
                    "submissionId": submission_id,
                    "adapterId": adapter_uuid,
                    "externalRef": result.external_ref,
                    "error": error.message,
                }),
            )
            .await?;
            return Err(error);
        }
    };
    write_audit_only(
        state,
        &actor,
        "REGULATORY_REPORT_FILED",
        "REGULATORY_REPORT",
        &report.id.to_string(),
        json!({}),
        json!({
            "submissionId": submission_id,
            "adapterId": adapter_uuid,
            "externalRef": result.external_ref,
            "checklist": checklist,
        }),
    )
    .await?;
    let submission_row = sqlx::query(
        "SELECT id, created_at, updated_at, report_id, adapter_id, status::text AS status, \
                request_sha256, external_ref, response_code, response_body, submitted_at, \
                error_message \
         FROM external_submissions WHERE id = $1",
    )
    .bind(submission_id)
    .fetch_one(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    ok(json!({
        "submission": {
            "id": get::<Uuid>(&submission_row, "id")?,
            "createdAt": iso_naive(get::<NaiveDateTime>(&submission_row, "created_at")?),
            "updatedAt": iso_naive(get::<NaiveDateTime>(&submission_row, "updated_at")?),
            "reportId": get::<Uuid>(&submission_row, "report_id")?,
            "adapterId": get::<Uuid>(&submission_row, "adapter_id")?,
            "status": get::<String>(&submission_row, "status")?,
            "requestSha256": get::<String>(&submission_row, "request_sha256")?,
            "externalRef": opt_get::<String>(&submission_row, "external_ref")?,
            "responseCode": opt_get::<i32>(&submission_row, "response_code")?,
            "responseBody": opt_get::<String>(&submission_row, "response_body")?,
            "submittedAt": json_opt_date(opt_get::<NaiveDateTime>(&submission_row, "submitted_at")?),
            "errorMessage": opt_get::<String>(&submission_row, "error_message")?,
        },
        "report": submitted,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn xml_schema_validation_compiles_the_xsd_and_reports_paths() {
        let xsd = r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" elementFormDefault="qualified"><xs:element name="Report"><xs:complexType><xs:sequence><xs:element name="Amount" type="xs:decimal"/></xs:sequence></xs:complexType></xs:element></xs:schema>"#;
        let result = validate_schema_definition("XML", xsd, &json!({})).expect("valid");
        assert_eq!(result["valid"], true);
        assert!(result["summary"]["paths"].as_u64().unwrap_or(0) >= 2);
        assert_eq!(result["preview"], Value::Null);
        assert_eq!(result["compiled"]["rootElement"]["name"], "Report");

        let unknown_path = json!({
            "fieldBindings": [{
                "xsdPath": "/NotThere",
                "sourceKind": "CONSTANT",
                "constantValue": "x"
            }]
        });
        let invalid = validate_schema_definition("XML", xsd, &unknown_path).expect("analysis");
        assert_eq!(invalid["valid"], false);
        assert!(invalid["issues"]
            .as_array()
            .is_some_and(|issues| issues.iter().any(|issue| issue["path"] == "/NotThere")));

        let broken = validate_schema_definition("XML", "<not-xsd/>", &json!({}))
            .expect_err("invalid XSD is refused");
        assert_eq!(broken.status, 400);
        assert_eq!(broken.code, "XSD_ROOT_INVALID");
    }

    #[test]
    fn xml_validation_with_a_context_renders_and_validates_the_preview() {
        let xsd = r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" elementFormDefault="qualified"><xs:element name="Report"><xs:complexType><xs:sequence><xs:element name="Amount" type="xs:decimal"/></xs:sequence></xs:complexType></xs:element></xs:schema>"#;
        let mapping = json!({
            "fieldBindings": [{
                "xsdPath": "/Report/Amount",
                "sourceKind": "CONSTANT",
                "constantValue": "12.5"
            }]
        });
        let context = json!({});
        let result = validate_schema_definition_with_preview("XML", xsd, &mapping, Some(&context))
            .expect("preview");
        assert_eq!(result["preview"]["validation"]["valid"], true, "{result}");
        assert!(result["issues"].as_array().is_some_and(Vec::is_empty));
        assert_eq!(result["valid"], true, "{result}");
        let content = result["preview"]["content"].as_str().expect("content");
        assert!(content.contains("<Amount>12.5</Amount>"), "{content}");
    }

    #[test]
    fn docx_validation_with_a_context_reports_render_issues_and_the_preview() {
        let definition = json!({
            "schemaVersion": 1,
            "mode": "DOCX",
            "title": "Incident",
            "sections": [{ "key": "summary", "title": "Summary", "required": true }]
        });
        let result = validate_schema_definition_with_preview(
            "DOCX",
            &definition.to_string(),
            &json!({}),
            Some(&json!({ "narrative": {} })),
        )
        .expect("preview");
        assert_eq!(result["valid"], false);
        assert!(result["preview"]["contentBase64"]
            .as_str()
            .is_some_and(|value| !value.is_empty()));
        let issues = result["issues"].as_array().expect("issues");
        let issue = issues
            .iter()
            .find(|issue| issue["path"] == "/narrative/summary");
        assert!(issue.is_some_and(|issue| issue["severity"] == "error"));
    }

    #[test]
    fn xlsx_validation_with_a_context_renders_the_generated_workbook() {
        let definition = json!({
            "schemaVersion": 1,
            "mode": "GENERATED",
            "sheets": [{
                "name": "Payments",
                "order": 1,
                "columns": [{ "key": "reference", "header": "Reference", "type": "string" }],
                "rows": { "repeatOver": "transactions" }
            }]
        });
        let result = validate_schema_definition_with_preview(
            "XLSX",
            &definition.to_string(),
            &json!({}),
            Some(&json!({ "transactions": [{ "reference": "T-1" }] })),
        )
        .expect("preview");
        assert_eq!(result["valid"], true);
        assert!(result["preview"]["contentBase64"]
            .as_str()
            .is_some_and(|value| !value.is_empty()));
        assert_eq!(result["summary"]["sheets"], 1);
    }

    #[test]
    fn xlsx_template_guards_match_the_typescript_checks() {
        let macro_error =
            assert_xlsx_template_safe(b"PK\x03\x04vbaProject.bin").expect_err("macro");
        assert_eq!(macro_error.status, 400);
        assert_eq!(macro_error.code, "REPORT_SCHEMA_TEMPLATE_MACRO");
        assert!(assert_xlsx_template_safe(b"PK\x03\x04sheet").is_ok());
        let oversize_error =
            assert_xlsx_template_size(XLSX_TEMPLATE_MAX_BYTES + 1).expect_err("size");
        assert_eq!(oversize_error.status, 413);
        assert_eq!(oversize_error.code, "REPORT_SCHEMA_TEMPLATE_TOO_LARGE");
        let unsafe_template = analyze_xlsx_template_safe(b"not a workbook").expect_err("unsafe");
        assert_eq!(unsafe_template.status, 400);
        assert_eq!(unsafe_template.code, "REPORT_SCHEMA_TEMPLATE_UNSAFE");
    }

    #[test]
    fn system_stage_authorities_satisfy_the_regulatory_namespace_policy() {
        let authorities = system_stage_authorities(StorageNamespace::RegulatoryReports);
        assert!(authorities.contains(&"compliance:reports:read".to_owned()));
        assert!(pg_objstore::validate_stage(
            StorageNamespace::RegulatoryReports,
            "application/zip",
            10,
            &authorities
        )
        .is_ok());
    }

    #[test]
    fn output_validation_status_matches_the_generation_service() {
        assert_eq!(output_validation_status("CONFIRMED", true), "VALIDATED");
        assert_eq!(
            output_validation_status("PROVISIONAL", true),
            "PROVISIONAL_SCHEMA"
        );
        assert_eq!(output_validation_status("CONFIRMED", false), "INVALID");
    }

    #[test]
    fn docx_render_context_resolves_narrative_paths_and_table_rows() {
        let schema: pg_office::DocxNarrativeSchema = serde_json::from_value(json!({
            "schemaVersion": 1,
            "mode": "DOCX",
            "title": "Incident",
            "sections": [
                { "key": "summary", "title": "Summary", "headingLevel": 1 },
                { "key": "reference", "title": "Reference", "headingLevel": 2, "contextPath": "report.id" }
            ],
            "tables": [{
                "title": "Timeline",
                "rowsPath": "timeline",
                "columns": [
                    { "key": "at", "header": "Time" },
                    { "key": "event", "header": "Event" }
                ]
            }]
        }))
        .expect("schema");
        let context = json!({
            "narrative": { "summary": "A short summary" },
            "report": { "id": "RPT-1" },
            "timeline": [{ "at": "10:00", "event": "detected" }, { "at": "10:05", "event": "contained" }]
        });
        let render = docx_render_context(&schema, &context);
        assert_eq!(
            render.sections.get("summary").map(String::as_str),
            Some("A short summary")
        );
        assert_eq!(
            render.sections.get("reference").map(String::as_str),
            Some("RPT-1")
        );
        let rows = render.tables.get("timeline").expect("timeline rows");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].get("event").map(String::as_str), Some("contained"));
    }

    #[test]
    fn workbook_render_context_resolves_rows_narrative_and_validations() {
        let schema: pg_office::WorkbookSchema = serde_json::from_value(json!({
            "schemaVersion": 1,
            "mode": "GENERATED",
            "sheets": [{
                "name": "Transactions",
                "order": 1,
                "columns": [
                    { "key": "reference", "header": "Reference", "type": "string", "required": true },
                    { "key": "amount", "header": "Amount", "type": "number", "required": true }
                ],
                "rows": { "repeatOver": "transactions" },
                "totals": [{ "column": "amount", "function": "sum" }]
            }],
            "narrativeSections": [{ "key": "risk", "title": "Risk", "required": true }],
            "validations": [
                { "id": "total", "type": "TOTAL_MATCH", "contextPath": "aggregate.total", "column": "amount" },
                { "id": "risk-present", "type": "REQUIRED_SECTION", "value": "risk" }
            ]
        }))
        .expect("workbook schema");
        let context = json!({
            "transactions": [
                { "reference": "T-1", "amount": 12.5 },
                { "reference": "T-2", "amount": "7.5" }
            ],
            "narrative": { "risk": "Low" },
            "aggregate": { "total": 20 }
        });
        let render = workbook_render_context(&schema, &context);
        let rows = render.rows.get("transactions").expect("rows");
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0].get("reference"),
            Some(&pg_office::CellInput::Text("T-1".to_owned()))
        );
        assert_eq!(
            rows[1].get("amount"),
            Some(&pg_office::CellInput::Text("7.5".to_owned()))
        );
        assert_eq!(
            render.narrative.get("risk").map(String::as_str),
            Some("Low")
        );
        assert_eq!(render.validation_values.get("total"), Some(&20.0));
        assert_eq!(render.validation_present.get("risk-present"), Some(&true));
    }

    #[test]
    fn mime_detector_matches_the_typescript_fallbacks() {
        assert_eq!(
            detected_mime(b"%PDF-1.7\n", None, None).expect("pdf"),
            "application/pdf"
        );
        assert_eq!(
            detected_mime(b"a,b\n1,2\n", Some("text/csv"), Some("rows.csv")).expect("csv"),
            "text/csv"
        );
        assert_eq!(
            detected_mime(b"{\"a\":1}", None, None).expect("json"),
            "application/json"
        );
        assert_eq!(
            detected_mime(b"<?xml version=\"1.0\"?><Document/>", None, None).expect("xml"),
            "application/xml"
        );
        assert!(detected_mime(b"", None, None).is_err());
        assert!(detected_mime(b"\x7fELF\x01", None, None).is_err());
    }

    #[test]
    fn money_regex_rejects_overflow_and_extra_decimals() {
        assert!(parse_money("1").is_some());
        assert!(parse_money("12345678901234.1234").is_some());
        assert!(parse_money("123456789012345").is_none());
        assert!(parse_money("1.12345").is_none());
        assert!(parse_money("1.").is_none());
        assert!(parse_money("-1").is_none());
        assert!(parse_money("1,5").is_none());
    }

    #[test]
    fn filing_endpoint_refuses_insecure_and_private_targets() {
        assert!(assert_filing_endpoint("https://fiu.gov.ly/reports").is_ok());
        assert_eq!(
            assert_filing_endpoint("http://fiu.gov.ly/reports").expect_err("http"),
            "A filing endpoint must use HTTPS"
        );
        assert_eq!(
            assert_filing_endpoint("https://user:pass@fiu.gov.ly/x").expect_err("userinfo"),
            "A filing endpoint must have a host and no embedded credentials"
        );
        assert_eq!(
            assert_filing_endpoint("https://127.0.0.1/x").expect_err("loopback"),
            "A filing endpoint must be a public HTTPS address"
        );
        assert_eq!(
            assert_filing_endpoint("https://localhost/x").expect_err("localhost"),
            "A filing endpoint must be a public HTTPS address"
        );
        assert!(assert_filing_endpoint("https://[::1]/x").is_err());
        assert!(assert_filing_endpoint("https://fiu.gov.ly/x#fragment").is_err());
        assert!(assert_filing_endpoint("not a url").is_err());
    }

    const FILING_PUBLIC_V4: &str = "93.184.216.34";
    const FILING_PUBLIC_V6: &str = "2606:2800:220:1:248:1893:25c8:1946";

    fn filing_url(raw: &str) -> Url {
        assert_filing_endpoint(raw).expect("a valid filing endpoint")
    }

    #[test]
    fn a_filing_target_is_pinned_to_the_first_public_address() {
        let endpoint = filing_url("https://fiu.gov.ly/reports");
        let resolver = pg_egress::StaticResolver::new()
            .with("fiu.gov.ly", &[FILING_PUBLIC_V4, FILING_PUBLIC_V6]);
        let target = filing_target(&endpoint, &resolver).expect("target");
        assert_eq!(target.host, "fiu.gov.ly");
        assert!(target.secure);
        assert_eq!(target.port, 443);
        assert_eq!(target.addresses.len(), 2);
        assert_eq!(
            target.pinned,
            FILING_PUBLIC_V4.parse::<std::net::IpAddr>().expect("ip")
        );
        assert_eq!(target.host_header(), "fiu.gov.ly");
        assert_eq!(target.tls_server_name(), Some("fiu.gov.ly"));
        assert_eq!(
            target.pinned_socket_addr(),
            "93.184.216.34:443".parse().expect("socket")
        );
        // The request URL keeps the original host name; only the socket peer is pinned.
        assert_eq!(target.url.host_str(), Some("fiu.gov.ly"));
        assert_eq!(
            filing_request_url(&target).expect("request url").host_str(),
            Some("fiu.gov.ly")
        );
        assert!(build_filing_client(&target, Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn a_trailing_root_dot_is_normalised_so_the_pin_matches_the_dialled_name() {
        let endpoint = filing_url("https://fiu.gov.ly./reports");
        let resolver = pg_egress::StaticResolver::new().with("fiu.gov.ly", &[FILING_PUBLIC_V4]);
        let target = filing_target(&endpoint, &resolver).expect("target");
        assert_eq!(target.host, "fiu.gov.ly");
        let url = filing_request_url(&target).expect("request url");
        assert_eq!(url.host_str(), Some("fiu.gov.ly"));
        assert_eq!(url.path(), "/reports");
    }

    #[test]
    fn a_rebound_private_or_metadata_answer_is_refused() {
        let endpoint = filing_url("https://fiu.gov.ly/reports");
        for answer in [
            "127.0.0.1",
            "169.254.169.254",
            "10.0.0.5",
            "172.16.4.4",
            "::1",
            "fe80::1",
            "fd00::1",
        ] {
            let resolver = pg_egress::StaticResolver::new().with("fiu.gov.ly", &[answer]);
            assert_eq!(
                filing_target(&endpoint, &resolver).expect_err(answer),
                "A filing endpoint must be a public HTTPS address",
                "{answer}"
            );
        }
        // One non-public answer refuses the whole name.
        let resolver =
            pg_egress::StaticResolver::new().with("fiu.gov.ly", &[FILING_PUBLIC_V4, "127.0.0.1"]);
        assert_eq!(
            filing_target(&endpoint, &resolver).expect_err("mixed answer"),
            "A filing endpoint must be a public HTTPS address"
        );
    }

    #[test]
    fn the_name_is_resolved_once_so_a_later_rebinding_cannot_change_the_peer() {
        struct RebindingResolver {
            calls: AtomicUsize,
        }
        impl Resolver for RebindingResolver {
            fn resolve(&self, _host: &str) -> Result<Vec<std::net::IpAddr>, EgressError> {
                let call = self.calls.fetch_add(1, Ordering::SeqCst);
                let address = if call == 0 {
                    FILING_PUBLIC_V4
                        .parse::<std::net::IpAddr>()
                        .expect("public")
                } else {
                    "127.0.0.1".parse().expect("loopback")
                };
                Ok(vec![address])
            }
        }
        let resolver = RebindingResolver {
            calls: AtomicUsize::new(0),
        };
        let endpoint = filing_url("https://fiu.gov.ly/reports");
        let target = filing_target(&endpoint, &resolver).expect("target");
        assert_eq!(resolver.calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            target.pinned,
            FILING_PUBLIC_V4
                .parse::<std::net::IpAddr>()
                .expect("public")
        );
    }

    #[test]
    fn http_and_private_literals_are_refused_before_any_resolution() {
        struct CountingResolver {
            calls: AtomicUsize,
        }
        impl Resolver for CountingResolver {
            fn resolve(&self, _host: &str) -> Result<Vec<std::net::IpAddr>, EgressError> {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(vec![FILING_PUBLIC_V4
                    .parse::<std::net::IpAddr>()
                    .expect("public")])
            }
        }
        let resolver = CountingResolver {
            calls: AtomicUsize::new(0),
        };
        assert_eq!(
            assert_filing_endpoint("http://fiu.gov.ly/reports").expect_err("http"),
            "A filing endpoint must use HTTPS"
        );
        let http = Url::parse("http://fiu.gov.ly/reports").expect("url");
        assert_eq!(
            filing_target(&http, &resolver).expect_err("http"),
            "A filing endpoint must use HTTPS"
        );
        for literal in ["https://127.0.0.1/x", "https://169.254.169.254/x"] {
            let endpoint = Url::parse(literal).expect("url");
            assert_eq!(
                filing_target(&endpoint, &resolver).expect_err(literal),
                "A filing endpoint must be a public HTTPS address"
            );
        }
        assert_eq!(resolver.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_redirect_answer_is_refused_not_followed() {
        for status in [300_u16, 301, 302, 303, 307, 308] {
            let error = pg_egress::ensure_not_redirect(status).expect_err("redirect");
            assert_eq!(error.code(), "REDIRECT_FORBIDDEN");
            assert_eq!(
                filing_error_message(&error.to_string(), error.code()),
                "A filing endpoint is not acceptable: Gateway redirects are forbidden"
            );
        }
        assert!(pg_egress::ensure_not_redirect(200).is_ok());
    }

    #[test]
    fn the_adapter_secret_is_never_echoed_in_an_error() {
        let secret = "super-secret-adapter-token";
        let (name, value) = filing_auth_header("authorization", secret).expect("header");
        assert_eq!(name.as_str(), "authorization");
        assert_eq!(value.to_str().expect("text"), secret);

        let bad_name = filing_auth_header("bad header name", secret).expect_err("name");
        assert!(!bad_name.contains(secret));
        let bad_value = filing_auth_header("authorization", "line\r\nbreak").expect_err("value");
        assert!(!bad_value.contains(secret));
        assert!(!bad_value.contains("line"));
        // A transport failure never carries a request header.
        let message = filing_error_message("Connection failed: dns error", "NETWORK");
        assert!(!message.contains(secret));
    }

    #[test]
    fn public_address_classification_matches_the_blocked_ranges() {
        for blocked in [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.1.1",
            "172.16.0.1",
            "192.168.1.1",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
        ] {
            assert!(
                !is_public_ip(blocked.parse().expect("ipv4")),
                "{blocked} must be blocked"
            );
        }
        for allowed in ["8.8.8.8", "102.203.203.96", "203.0.114.1"] {
            assert!(
                is_public_ip(allowed.parse().expect("ipv4")),
                "{allowed} must be public"
            );
        }
        assert!(!is_public_ip("::1".parse().expect("ipv6")));
        assert!(!is_public_ip("fc00::1".parse().expect("ipv6")));
        assert!(!is_public_ip("fe80::1".parse().expect("ipv6")));
        assert!(!is_public_ip("::ffff:127.0.0.1".parse().expect("ipv6")));
        assert!(is_public_ip("2001:4860:4860::8888".parse().expect("ipv6")));
    }

    #[test]
    fn adapter_config_secrets_are_refused_and_redacted() {
        let unsafe_config = json!({ "headers": { "apiKey": "abc" } });
        assert!(assert_safe_adapter_config(&unsafe_config, "configJson").is_err());
        let safe = json!({ "scheme": "bearer", "retry": { "count": 2 } });
        assert!(assert_safe_adapter_config(&safe, "configJson").is_ok());
        let redacted = redact_config_json(&json!({
            "authorizationMode": "header",
            "clientSecret": "shh",
            "nested": { "access_token": "t" },
        }));
        assert_eq!(redacted["clientSecret"], "[redacted]");
        assert_eq!(redacted["nested"]["access_token"], "[redacted]");
        assert_eq!(redacted["authorizationMode"], "[redacted]");
    }

    #[test]
    fn auth_header_names_are_validated() {
        assert!(assert_adapter_auth_header(Some("x-api-key")).is_ok());
        assert!(assert_adapter_auth_header(None).is_ok());
        assert!(assert_adapter_auth_header(Some("x api key")).is_err());
        assert!(assert_adapter_auth_header(Some("Host")).is_err());
        assert!(assert_adapter_auth_header(Some("content-length")).is_err());
    }

    #[test]
    fn workbook_definition_validation_reports_the_same_paths() {
        let issues = validate_workbook_definition(&json!({
            "schemaVersion": 2,
            "sheets": [
                { "name": "", "rows": {}, "columns": [
                    { "key": "a", "type": "nope" },
                    { "key": "a", "type": "list", "list": [] }
                ], "totals": [{ "column": "missing" }] }
            ]
        }));
        let paths: Vec<&str> = issues
            .iter()
            .filter_map(|issue| issue.get("path").and_then(Value::as_str))
            .collect();
        assert!(paths.contains(&"/schemaVersion"));
        assert!(paths.contains(&"/sheets/0/name"));
        assert!(paths.contains(&"/sheets/0/rows/repeatOver"));
        assert!(paths.contains(&"/sheets/0/columns/1"));
        assert!(paths.contains(&"/sheets/0/columns/0/type"));
        assert!(paths.contains(&"/sheets/0/columns/1/list"));
        assert!(paths.contains(&"/sheets/0/totals"));
        assert_eq!(
            validate_workbook_definition(&json!({ "schemaVersion": 1, "sheets": [] })),
            Vec::<Value>::new()
        );
    }

    #[test]
    fn docx_definition_is_normalised_like_typescript() {
        let compiled = parse_docx_schema(&json!({
            "schemaVersion": 1,
            "mode": "DOCX",
            "title": "Incident",
            "sections": [
                { "key": "summary", "title": "Summary", "required": true, "headingLevel": 9 },
                { "key": "impact", "title": "Impact", "contextPath": "incident.impact" }
            ],
            "tables": [
                { "title": "Rows", "rowsPath": "rows", "columns": [{ "key": "a", "header": "A" }] }
            ]
        }))
        .expect("docx");
        assert_eq!(compiled["sections"][0]["headingLevel"], 1);
        assert_eq!(compiled["sections"][0]["required"], true);
        assert_eq!(compiled["sections"][1]["contextPath"], "incident.impact");
        assert_eq!(compiled["tables"][0]["columns"][0]["header"], "A");
        assert!(parse_docx_schema(&json!({ "schemaVersion": 2 })).is_err());
    }

    #[test]
    fn code_list_preview_reports_mapped_fallback_and_coverage() {
        let compiled = json!({
            "codeLists": {
                "currency": { "allowedValues": ["LYD", "USD"], "usedByPaths": ["/r/cur"] }
            }
        });
        let mapping = json!({
            "codeMaps": {
                "currency": {
                    "mappings": { "1": "LYD", "9": "GBP" },
                    "defaultFallback": "USD"
                }
            }
        });
        let lists = code_list_preview(&compiled, &mapping, None, None);
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0]["rows"][0]["outcome"], "MAPPED");
        assert_eq!(lists[0]["rows"][1]["outcome"], "MAPPED");
        assert_eq!(lists[0]["coverage"], 0.5);
        let fallback = code_list_preview(
            &compiled,
            &mapping,
            Some("currency"),
            Some(&["7".to_owned()][..]),
        );
        assert_eq!(fallback[0]["rows"][0]["outcome"], "FALLBACK");
        assert_eq!(fallback[0]["rows"][0]["mapped"], "USD");
        let unmapped = code_list_preview(
            &json!({ "codeLists": { "c": { "allowedValues": ["A"], "usedByPaths": [] } } }),
            &json!({ "codeMaps": { "c": { "mappings": {} } } }),
            None,
            Some(&["x".to_owned()][..]),
        );
        assert_eq!(unmapped[0]["rows"][0]["outcome"], "UNMAPPED");
    }

    #[test]
    fn base64_helpers_match_the_node_decoder() {
        assert_eq!(base64_encode(b"hello"), "aGVsbG8=");
        assert_eq!(
            base64_decode("aGVsbG8=").expect("decode"),
            b"hello".to_vec()
        );
        assert_eq!(
            base64url_decode("aGVsbG8").expect("url decode"),
            b"hello".to_vec()
        );
        assert_eq!(
            base64url_decode("-_8").expect("url alphabet"),
            vec![0xfb, 0xff]
        );
        assert!(base64_decode("!!!!").is_none());
    }

    #[test]
    fn severity_mapping_and_sla_match_the_screening_service() {
        assert_eq!(confirmed_match_severity("SANCTIONS"), "CRITICAL");
        assert_eq!(confirmed_match_severity("PEP"), "HIGH");
        assert_eq!(confirmed_match_severity("UNKNOWN"), "HIGH");
        assert_eq!(severity_sla_hours("CRITICAL"), 4);
        assert_eq!(severity_sla_hours("HIGH"), 24);
        assert_eq!(severity_sla_hours("MEDIUM"), 72);
        assert_eq!(severity_sla_hours("LOW"), 120);
    }

    #[test]
    fn iso_date_validation_is_strict() {
        assert!(is_iso_date("2026-11-28"));
        assert!(!is_iso_date("2026-11-28T00:00:00Z"));
        assert!(!is_iso_date("2026-13-01"));
        assert!(!is_iso_date("28-11-2026"));
    }

    #[test]
    fn js_string_matches_implicit_string_coercion() {
        assert_eq!(js_string(&json!("x")), "x");
        assert_eq!(js_string(&json!(3)), "3");
        assert_eq!(js_string(&json!(true)), "true");
        assert_eq!(js_string(&json!(["a", 1])), "a,1");
        assert_eq!(js_string(&json!({ "a": 1 })), "[object Object]");
        assert_eq!(js_string(&Value::Null), "null");
    }
}

#[cfg(test)]
mod baseline_race_tests {
    //! The Reporting Studio's parallel first load: concurrent `ensure_baseline_reporting_schemas`
    //! calls on a database without baselines must all succeed and seed each baseline once.
    //! Runs on a throwaway migrated database (the shared test database already has baselines).

    use sqlx::AssertSqlSafe;

    const DEFAULT_URL: &str = "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

    fn with_database(base: &str, database: &str) -> String {
        let mut parsed = url::Url::parse(base).expect("test database URL");
        parsed.set_path(&format!("/{database}"));
        parsed.to_string()
    }

    #[tokio::test]
    async fn concurrent_first_use_seeds_each_baseline_once_without_errors() {
        let base = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| DEFAULT_URL.to_owned());
        let Ok(admin) = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&base)
            .await
        else {
            eprintln!("SKIP: PostgreSQL is unreachable at {base}");
            return;
        };
        let name = format!(
            "pgw_baseline_race_{}",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        );
        if let Err(error) = sqlx::query(AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
            .execute(&admin)
            .await
        {
            eprintln!("SKIP: cannot create a scratch database: {error}");
            return;
        }
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(10)
            .connect(&with_database(&base, &name))
            .await
            .expect("scratch pool");
        let history = crate::migrate::MigrationHistory::load_default().expect("history");
        crate::migrate::Migrator::new(history)
            .deploy(&pool)
            .await
            .expect("migrate scratch database");

        let calls = (0..8).map(|_| super::ensure_baseline_reporting_schemas(&pool));
        let results = futures_util::future::join_all(calls).await;
        let seeds = pg_compliance::baseline_schemas::seeds();
        let schemas: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM regulatory_report_schemas WHERE seed_key IS NOT NULL",
        )
        .fetch_one(&pool)
        .await
        .expect("count schemas");
        let bindings: i64 =
            sqlx::query_scalar("SELECT count(*) FROM regulatory_schema_default_bindings")
                .fetch_one(&pool)
                .await
                .expect("count bindings");

        pool.close().await;
        let _ = sqlx::query(AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)"
        )))
        .execute(&admin)
        .await;

        for result in results {
            assert!(result.is_ok(), "a concurrent first-use call failed");
        }
        assert_eq!(schemas, i64::try_from(seeds.len()).expect("len"));
        assert_eq!(bindings, i64::try_from(seeds.len()).expect("len"));
    }
}
