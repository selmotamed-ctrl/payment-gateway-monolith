//! Admin operations writes: join requests, KYB documents, operator cases and incidents (P7-T05/T08).
//!
//! Port of the write handlers in `core-back/api/internal/admin.ts`:
//!
//! | Method | Path | TS origin | Authority (OR) |
//! | :--- | :--- | :--- | :--- |
//! | POST | `/internal/admin/join-requests/admin-assisted` | `admin.ts:2831` | `kyb:write`, `compliance:write` |
//! | PATCH | `/internal/admin/join-requests/:id/profile` | `admin.ts:3038` | `kyb:write`, `compliance:write` |
//! | POST | `/internal/admin/join-requests/:id/beneficial-owners` | `admin.ts:3077` | `kyb:write`, `compliance:write` |
//! | PATCH | `/internal/admin/join-requests/:id/beneficial-owners/:ownerId` | `admin.ts:3116` | `kyb:write`, `compliance:write` |
//! | DELETE | `/internal/admin/join-requests/:id/beneficial-owners/:ownerId` | `admin.ts:3181` | `kyb:write`, `compliance:write` |
//! | POST | `/internal/admin/join-requests/:id/kyb-documents` | `admin.ts:3231` | `kyb:write`, `compliance:write` (raw 25 MB) |
//! | DELETE | `/internal/admin/join-requests/:id/kyb-documents/:docId` | `admin.ts:3367` | `kyb:write`, `compliance:write` |
//! | POST | `/internal/admin/join-requests/:id/submit` | `admin.ts:3468` | `kyb:write`, `compliance:write` |
//! | POST | `/internal/admin/join-requests/:id/withdraw` | `admin.ts:3578` | `kyb:write`, `compliance:write` |
//! | PATCH | `/internal/admin/join-requests/:id/checklist` | `admin.ts:3624` | `kyb:write`, `compliance:write` |
//! | POST | `/internal/admin/join-requests/:id/screening/retry` | `admin.ts:3667` | `kyb:write`, `compliance:write` |
//! | POST | `/internal/admin/join-requests/:id/assign` | `admin.ts:3700` | `kyb:write`, `compliance:write` |
//! | POST | `/internal/admin/join-requests/:id/request-info` | `admin.ts:3715` | `kyb:write`, `compliance:write` |
//! | POST | `/internal/admin/join-requests/:id/decide` | `admin.ts:3760` | `kyb:write`, `compliance:write` |
//! | POST | `/internal/admin/kyb-documents/:id/review` | `admin.ts:4378` | `kyb:write`, `compliance:write` |
//! | POST | `/internal/admin/kyb-documents/:id/request-replacement` | `admin.ts:4511` | `kyb:write`, `compliance:write` |
//! | POST | `/internal/admin/kyb-documents/:id/request-revalidation` | `admin.ts:4595` | `kyb:write`, `compliance:write` |
//! | POST | `/internal/admin/operator-cases/bulk-inquire` | `admin.ts:12220` | `attempt:inquire`, `case:write`, `operator:write` |
//! | POST | `/internal/admin/operator-cases/bulk-assign` | `admin.ts:12343` | `case:write`, `operator:write` |
//! | POST | `/internal/admin/operator-cases/bulk-state` | `admin.ts:12433` | `case:write`, `operator:write` |
//! | PATCH | `/internal/admin/operator-cases/:id` | `admin.ts:12513` | `case:write`, `operator:write` |
//! | POST | `/internal/admin/operator-cases/:id/acknowledge` | `admin.ts:12595` | `case:write`, `operator:write`, `attempt:inquire` |
//! | POST | `/internal/admin/operator-cases/:id/resolve` | `admin.ts:12641` | `case:write`, `operator:write`, `attempt:inquire` |
//! | POST | `/internal/admin/incidents` | `admin.ts:21280` | compliance/MLRO reporting authority |
//! | PATCH | `/internal/admin/incidents/:id` | `admin.ts:21321` | reporting authority |
//! | POST | `/internal/admin/incidents/:id/transition` | `admin.ts:21351` | reporting authority |
//! | POST | `/internal/admin/incidents/:id/timeline` | `admin.ts:21404` | reporting authority |
//! | POST | `/internal/admin/incidents/:id/responders` | `admin.ts:21421` | reporting authority |
//! | PATCH | `/internal/admin/incidents/:id/responders/:responderId` | `admin.ts:21439` | reporting authority |
//! | POST | `/internal/admin/incidents/:id/actions` | `admin.ts:21460` | reporting authority |
//! | PATCH | `/internal/admin/incidents/:id/actions/:actionId` | `admin.ts:21475` | reporting authority |
//! | POST | `/internal/admin/incidents/:id/links` | `admin.ts:21497` | reporting authority |
//! | DELETE | `/internal/admin/incidents/:id/links/:linkId` | `admin.ts:21512` | reporting authority |
//! | POST | `/internal/admin/incidents/:id/communications` | `admin.ts:21524` | reporting authority |
//! | POST | `/internal/admin/incidents/:id/report` | `admin.ts:21546` | reporting authority |
//!
//! # Parity notes
//!
//! * The join-request state machine, the four-eyes policy and the readiness calculation are ported
//!   from `lib/joinRequestOnboarding.ts` and `api/internal/merchant.ts`. The onboarding screening
//!   (internal watch-list normalisation, similarity, persistence, AML case) is delegated to
//!   `pg_guard::merchant_screening` / `pg_guard::screening`, the shared port of
//!   `MerchantScreeningService.ts` and `InternalWatchlistProvider`, instead of duplicating it.
//! * KYB bytes go through `pg_objstore` (`pgos1`) exactly like the TS SDK: staging row, blob write,
//!   holder lock, namespace policy. The EICAR/active-content gate and magic-byte detection are local.
//! * Operator-case actions use the `pg-workers::cases` taxonomy for legacy rows; the action matrix is
//!   the `caseCatalog.ts` table. A resolution always goes through a maker-checker approval
//!   (`OPERATOR_CASE`), exactly like TS.
//! * Incidents use `pg_compliance::incidents` for the transition rules and the postmortem deadline.
//! * An incident regulatory report is drafted with the payload encrypted under the `reporting-payload`
//!   vault key and a `REGULATORY_REPORT` approval, matching `createRegulatoryReportViaApproval`.
//!
//! Every error envelope, status and code is the TS one; every write joins the caller-owned
//! transaction opened here, and the audit row is written in the same transaction
//! (`write_support::write_audit_on`).
//!
//! # Deliberate deviations (report to the coordinator for `DEVIATIONS.md`)
//!
//! * `pg-guard-screening`: the onboarding screening uses `pg_guard` (the module landed while this
//!   route module was written) with the same published `screening.watchlist` setting.
//! * `no-nfkc`: `payoutOwnerMismatch` folds case and removes non-letter separators without Unicode
//!   NFKC because no normalisation crate is in the pinned dependency set.
//! * `json-key-order`: the incident-report payload hash is computed over serde_json's sorted object
//!   keys, while TS `JSON.stringify` preserves insertion order. The hash is internal (approval
//!   binding) and the decrypted payload is structurally identical.
//! * `kyb-stage-cleanup`: a database failure after the pgos1 staging write leaves the object in
//!   `STAGING`; the object-storage GC retires it after the 30-minute staging TTL instead of the TS
//!   `discardStaged` best-effort call.
//! * `bad-path-id`: a malformed UUID path parameter answers `400 INVALID_BODY` instead of Prisma
//!   `P2023` → `500 SERVER_ERROR` (DEV-076 precedent).

#![forbid(unsafe_code)]
// Style-only lints that the TS-derived control flow makes noisy without changing behaviour.
#![allow(clippy::collapsible_if, clippy::too_many_arguments)]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, Utc};
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use pg_compliance::incidents::{
    validate_transition, IncidentCategory, IncidentResponder, IncidentSeverity, IncidentStatus,
    IncidentTransition,
};
use pg_domain_auth::{b64url, Principal};
use pg_domain_gov::ApprovalSubjectType;
use pg_objstore::{build_storage_key, seal_pgos1, BucketTier, KekKeyring, StorageNamespace};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde_json::{json, Map, Value};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use pg_crypto::{sha256_hex, Vault};
use pg_http::limits::RAW_KYB_DOCUMENT;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};

use crate::routes::common;
use crate::routes::write_support::{
    create_approval_on, write_audit_on, write_audit_with_approval_on, AuditActor,
};
use crate::routes::{Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

/// Wrap an async handler into the boxed future the dispatcher expects.
macro_rules! async_handler {
    ($name:ident => $inner:ident) => {
        fn $name<'a>(
            state: &'a AppState,
            request: &'a HttpRequest,
            principal: Option<&'a Principal>,
            payload: Payload,
        ) -> HandlerFuture<'a> {
            Box::pin(async move {
                match $inner(state, request, principal, payload).await {
                    Ok(response) => response,
                    Err(value) => error(request, value),
                }
            })
        }
    };
}

async_handler!(case_acknowledge => case_acknowledge_inner);
async_handler!(case_bulk_assign => case_bulk_assign_inner);
async_handler!(case_bulk_inquire => case_bulk_inquire_inner);
async_handler!(case_bulk_state => case_bulk_state_inner);
async_handler!(case_patch => case_patch_inner);
async_handler!(case_resolve => case_resolve_inner);
async_handler!(incident_action_create => incident_action_create_inner);
async_handler!(incident_action_patch => incident_action_patch_inner);
async_handler!(incident_communication_create => incident_communication_create_inner);
async_handler!(incident_create => incident_create_inner);
async_handler!(incident_link_create => incident_link_create_inner);
async_handler!(incident_link_delete => incident_link_delete_inner);
async_handler!(incident_patch => incident_patch_inner);
async_handler!(incident_report => incident_report_inner);
async_handler!(incident_responder_create => incident_responder_create_inner);
async_handler!(incident_responder_patch => incident_responder_patch_inner);
async_handler!(incident_timeline => incident_timeline_inner);
async_handler!(incident_transition => incident_transition_inner);
async_handler!(join_admin_assisted => join_admin_assisted_inner);
async_handler!(join_assign => join_assign_inner);
async_handler!(join_checklist => join_checklist_inner);
async_handler!(join_decide => join_decide_inner);
async_handler!(join_kyb_delete => join_kyb_delete_inner);
async_handler!(join_kyb_upload => join_kyb_upload_inner);
async_handler!(join_owner_create => join_owner_create_inner);
async_handler!(join_owner_delete => join_owner_delete_inner);
async_handler!(join_owner_update => join_owner_update_inner);
async_handler!(join_profile => join_profile_inner);
async_handler!(join_request_info => join_request_info_inner);
async_handler!(join_screening_retry => join_screening_retry_inner);
async_handler!(join_submit => join_submit_inner);
async_handler!(join_withdraw => join_withdraw_inner);
async_handler!(kyb_request_replacement => kyb_request_replacement_inner);
async_handler!(kyb_request_revalidation => kyb_request_revalidation_inner);
async_handler!(kyb_review => kyb_review_inner);

const KYB_WRITE: &[&str] = &["kyb:write", "compliance:write"];
const CASE_WRITE: &[&str] = &["case:write", "operator:write"];
const CASE_ACK: &[&str] = &["case:write", "operator:write", "attempt:inquire"];

/// `JOIN_REQUEST_CHECKLIST_KEYS` (`joinRequestOnboarding.ts:4`).
pub const JOIN_REQUEST_CHECKLIST_KEYS: &[&str] = &[
    "Identity Verified",
    "Business Existence Verified",
    "Beneficial Owners Identified",
    "Screening Result Reviewed",
    "Category And Volume Consistent",
    "Payout Account Ownership Verified",
    "Risk Tier Assigned",
];

/// `DEFAULT_REQUIRED_KYB_DOCUMENTS` (`joinRequestOnboarding.ts:13`).
pub const DEFAULT_REQUIRED_KYB_DOCUMENTS: &[&str] = &[
    "COMMERCIAL_REGISTRY",
    "TAX_CERTIFICATE",
    "BANK_LETTER",
    "PROOF_OF_ADDRESS",
];

/// `KYB_DOCUMENT_REJECTION_REASONS` (`kybReview.ts:4`).
pub const KYB_DOCUMENT_REJECTION_REASONS: &[&str] = &[
    "BLURRY_OR_UNREADABLE",
    "EXPIRED_DOCUMENT",
    "WRONG_DOCUMENT_TYPE",
    "NAME_MISMATCH",
    "INCOMPLETE_DOCUMENT",
    "DUPLICATE_REUSE",
    "REPLACEMENT_REQUESTED",
    "OTHER",
];

/// `KYB_DOCUMENT_TYPES`.
pub const KYB_DOCUMENT_TYPES: &[&str] = &[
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

/// `OPERATOR_CASE_ACTIONS` (`lib/operatorCases.ts:11`).
pub const OPERATOR_CASE_ACTIONS: &[&str] = &["MARK_SUCCEEDED", "MARK_FAILED", "CLOSE_CASE"];

/// `RESOLUTION_CODES` (`caseCatalog.ts:193`).
pub const RESOLUTION_CODES: &[&str] = &[
    "FIXED_AT_SOURCE",
    "FALSE_POSITIVE",
    "DUPLICATE",
    "ACCEPTED_RISK",
    "REFERRED",
    "NO_ACTION_REQUIRED",
    "SOURCE_CLEARED",
    "OTHER",
];

const INCIDENT_STATUSES: &[&str] = &[
    "DETECTED",
    "TRIAGED",
    "DECLARED",
    "CONTAINED",
    "MONITORING",
    "RESOLVED",
    "POSTMORTEM",
    "CLOSED",
];
const INCIDENT_SEVERITIES: &[&str] = &["SEV1", "SEV2", "SEV3", "SEV4"];
const INCIDENT_CATEGORIES: &[&str] = &[
    "AVAILABILITY",
    "DATA_INTEGRITY",
    "SECURITY",
    "FRAUD",
    "COMPLIANCE",
    "THIRD_PARTY",
    "PAYMENT_PROCESSING",
    "OTHER",
];
const INCIDENT_IMPACT_SCOPES: &[&str] =
    &["PLATFORM", "MERCHANT", "CHECKOUT", "ADMIN", "MULTI_TENANT"];
const INCIDENT_LINK_TYPES: &[&str] = &[
    "ATTEMPT", "MERCHANT", "RAIL", "GATEWAY", "REPORT", "CASE", "OTHER",
];
const INCIDENT_TIMELINE_TYPES: &[&str] = &[
    "DETECTED",
    "DECLARED",
    "STATUS_CHANGE",
    "NOTE",
    "ESCALATION",
    "COMMUNICATION",
    "ACTION",
    "REGULATORY",
];
const INCIDENT_ACTION_STATUSES: &[&str] = &["OPEN", "IN_PROGRESS", "BLOCKED", "DONE", "CANCELLED"];
const INCIDENT_COMMUNICATION_CHANNELS: &[&str] =
    &["STATUS_PAGE", "EMAIL", "SMS", "REGULATOR", "INTERNAL"];

/// The reporting roles of `assertReportingAuthority`.
const REPORTING_ROLES: &[&str] = &["COMPLIANCE", "MLRO"];
/// The reporting authorities of `assertReportingAuthority`.
const REPORTING_AUTHORITIES: &[&str] = &[
    "report:approve",
    "report:review",
    "aml:write",
    "compliance:write",
    "approval:check",
    "approval:write",
];

// ---------------------------------------------------------------- route table

fn route(
    method: &str,
    path: &str,
    origin: &str,
    authorities: &[&str],
    body: BodyRule,
    handler: crate::routes::CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Admin, Authn::Session, origin)
            .authorities(authorities)
            .body(body),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

fn json_route(
    method: &str,
    path: &str,
    origin: &str,
    authorities: &[&str],
    handler: crate::routes::CustomHandler,
) -> MountedRoute {
    route(
        method,
        path,
        origin,
        authorities,
        BodyRule::Json {
            limit: pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT,
        },
        handler,
    )
}

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        // Join requests
        json_route(
            "POST",
            "/internal/admin/join-requests/admin-assisted",
            "core-back/api/internal/admin.ts:2831",
            KYB_WRITE,
            join_admin_assisted,
        ),
        json_route(
            "PATCH",
            "/internal/admin/join-requests/:id/profile",
            "core-back/api/internal/admin.ts:3038",
            KYB_WRITE,
            join_profile,
        ),
        json_route(
            "POST",
            "/internal/admin/join-requests/:id/beneficial-owners",
            "core-back/api/internal/admin.ts:3077",
            KYB_WRITE,
            join_owner_create,
        ),
        json_route(
            "PATCH",
            "/internal/admin/join-requests/:id/beneficial-owners/:ownerId",
            "core-back/api/internal/admin.ts:3116",
            KYB_WRITE,
            join_owner_update,
        ),
        json_route(
            "DELETE",
            "/internal/admin/join-requests/:id/beneficial-owners/:ownerId",
            "core-back/api/internal/admin.ts:3181",
            KYB_WRITE,
            join_owner_delete,
        ),
        route(
            "POST",
            "/internal/admin/join-requests/:id/kyb-documents",
            "core-back/api/internal/admin.ts:3231",
            KYB_WRITE,
            BodyRule::Raw {
                limit: RAW_KYB_DOCUMENT,
            },
            join_kyb_upload,
        ),
        json_route(
            "DELETE",
            "/internal/admin/join-requests/:id/kyb-documents/:docId",
            "core-back/api/internal/admin.ts:3367",
            KYB_WRITE,
            join_kyb_delete,
        ),
        json_route(
            "POST",
            "/internal/admin/join-requests/:id/submit",
            "core-back/api/internal/admin.ts:3468",
            KYB_WRITE,
            join_submit,
        ),
        json_route(
            "POST",
            "/internal/admin/join-requests/:id/withdraw",
            "core-back/api/internal/admin.ts:3578",
            KYB_WRITE,
            join_withdraw,
        ),
        json_route(
            "PATCH",
            "/internal/admin/join-requests/:id/checklist",
            "core-back/api/internal/admin.ts:3624",
            KYB_WRITE,
            join_checklist,
        ),
        json_route(
            "POST",
            "/internal/admin/join-requests/:id/screening/retry",
            "core-back/api/internal/admin.ts:3667",
            KYB_WRITE,
            join_screening_retry,
        ),
        json_route(
            "POST",
            "/internal/admin/join-requests/:id/assign",
            "core-back/api/internal/admin.ts:3700",
            KYB_WRITE,
            join_assign,
        ),
        json_route(
            "POST",
            "/internal/admin/join-requests/:id/request-info",
            "core-back/api/internal/admin.ts:3715",
            KYB_WRITE,
            join_request_info,
        ),
        json_route(
            "POST",
            "/internal/admin/join-requests/:id/decide",
            "core-back/api/internal/admin.ts:3760",
            KYB_WRITE,
            join_decide,
        ),
        // KYB documents
        json_route(
            "POST",
            "/internal/admin/kyb-documents/:id/review",
            "core-back/api/internal/admin.ts:4378",
            KYB_WRITE,
            kyb_review,
        ),
        json_route(
            "POST",
            "/internal/admin/kyb-documents/:id/request-replacement",
            "core-back/api/internal/admin.ts:4511",
            KYB_WRITE,
            kyb_request_replacement,
        ),
        json_route(
            "POST",
            "/internal/admin/kyb-documents/:id/request-revalidation",
            "core-back/api/internal/admin.ts:4595",
            KYB_WRITE,
            kyb_request_revalidation,
        ),
        // Operator cases
        json_route(
            "POST",
            "/internal/admin/operator-cases/bulk-inquire",
            "core-back/api/internal/admin.ts:12220",
            &["attempt:inquire", "case:write", "operator:write"],
            case_bulk_inquire,
        ),
        json_route(
            "POST",
            "/internal/admin/operator-cases/bulk-assign",
            "core-back/api/internal/admin.ts:12343",
            CASE_WRITE,
            case_bulk_assign,
        ),
        json_route(
            "POST",
            "/internal/admin/operator-cases/bulk-state",
            "core-back/api/internal/admin.ts:12433",
            CASE_WRITE,
            case_bulk_state,
        ),
        json_route(
            "PATCH",
            "/internal/admin/operator-cases/:id",
            "core-back/api/internal/admin.ts:12513",
            CASE_WRITE,
            case_patch,
        ),
        json_route(
            "POST",
            "/internal/admin/operator-cases/:id/acknowledge",
            "core-back/api/internal/admin.ts:12595",
            CASE_ACK,
            case_acknowledge,
        ),
        json_route(
            "POST",
            "/internal/admin/operator-cases/:id/resolve",
            "core-back/api/internal/admin.ts:12641",
            CASE_ACK,
            case_resolve,
        ),
        // Incidents
        json_route(
            "POST",
            "/internal/admin/incidents",
            "core-back/api/internal/admin.ts:21280",
            &[],
            incident_create,
        ),
        json_route(
            "PATCH",
            "/internal/admin/incidents/:id",
            "core-back/api/internal/admin.ts:21321",
            &[],
            incident_patch,
        ),
        json_route(
            "POST",
            "/internal/admin/incidents/:id/transition",
            "core-back/api/internal/admin.ts:21351",
            &[],
            incident_transition,
        ),
        json_route(
            "POST",
            "/internal/admin/incidents/:id/timeline",
            "core-back/api/internal/admin.ts:21404",
            &[],
            incident_timeline,
        ),
        json_route(
            "POST",
            "/internal/admin/incidents/:id/responders",
            "core-back/api/internal/admin.ts:21421",
            &[],
            incident_responder_create,
        ),
        json_route(
            "PATCH",
            "/internal/admin/incidents/:id/responders/:responderId",
            "core-back/api/internal/admin.ts:21439",
            &[],
            incident_responder_patch,
        ),
        json_route(
            "POST",
            "/internal/admin/incidents/:id/actions",
            "core-back/api/internal/admin.ts:21460",
            &[],
            incident_action_create,
        ),
        json_route(
            "PATCH",
            "/internal/admin/incidents/:id/actions/:actionId",
            "core-back/api/internal/admin.ts:21475",
            &[],
            incident_action_patch,
        ),
        json_route(
            "POST",
            "/internal/admin/incidents/:id/links",
            "core-back/api/internal/admin.ts:21497",
            &[],
            incident_link_create,
        ),
        json_route(
            "DELETE",
            "/internal/admin/incidents/:id/links/:linkId",
            "core-back/api/internal/admin.ts:21512",
            &[],
            incident_link_delete,
        ),
        json_route(
            "POST",
            "/internal/admin/incidents/:id/communications",
            "core-back/api/internal/admin.ts:21524",
            &[],
            incident_communication_create,
        ),
        json_route(
            "POST",
            "/internal/admin/incidents/:id/report",
            "core-back/api/internal/admin.ts:21546",
            &[],
            incident_report,
        ),
    ]
}

// ---------------------------------------------------------------- generic helpers

fn error(request: &HttpRequest, value: ApiError) -> HttpResponse {
    crate::http::error_response(request, value)
}

async fn body_map(payload: Payload, request: &HttpRequest) -> Result<Value, ApiError> {
    let content_type = request
        .headers()
        .get(ntex::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let limit = crate::http::body_limit_for(request.path(), content_type)
        .limit()
        .unwrap_or(pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT);
    let bytes = crate::http::read_payload(payload, limit).await?;
    if bytes.is_empty() {
        return Ok(json!({}));
    }
    crate::http::parse_json_body(&bytes)
}

fn actor(request: &HttpRequest, principal: Option<&Principal>) -> Result<AuditActor, ApiError> {
    AuditActor::from_request(principal, request)
}

/// A UUID path parameter, counted from the end of the path.
///
/// `suffix = 0` is the last segment (`/:id`), `1` the one before a trailing action
/// (`/:id/submit`) and `2` the id in a two-parameter route (`/:id/owners/:ownerId`). The core
/// dispatcher matches templates without populating ntex captures, so the path itself is read.
fn require_uuid(request: &HttpRequest, suffix: usize) -> Result<Uuid, ApiError> {
    let path = request.path().trim_end_matches('/');
    let mut segments: Vec<&str> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    for _ in 0..suffix {
        segments.pop();
    }
    let raw = segments.pop().unwrap_or_default();
    Uuid::parse_str(raw).map_err(|_| ApiError::new(400, "INVALID_BODY", "Invalid request data"))
}

fn reject_unknown_keys(body: &Value, allowed: &[&str]) -> Result<(), ApiError> {
    let Some(map) = body.as_object() else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    let unknown: Vec<&str> = map
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .map(String::as_str)
        .collect();
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(ApiError::new(
            400,
            "INVALID_BODY",
            "Invalid request data",
        )
        .with_details(json!([{ "code": "unrecognized_keys", "path": [], "message": format!("Unrecognized key(s) in object: {}", unknown.join(", ")) }])))
    }
}

fn optional_text(
    body: &Value,
    key: &str,
    min: usize,
    max: usize,
) -> Result<Option<String>, ApiError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => {
            let length = value.chars().count();
            if length < min || length > max {
                return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
            }
            Ok(Some(value.clone()))
        }
        Some(_) => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

fn required_text(body: &Value, key: &str, min: usize, max: usize) -> Result<String, ApiError> {
    optional_text(body, key, min, max)?
        .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "Invalid request data"))
}

fn enum_field(
    body: &Value,
    key: &str,
    allowed: &[&str],
    required: bool,
) -> Result<Option<String>, ApiError> {
    let Some(value) = body.get(key) else {
        if required {
            return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
        }
        return Ok(None);
    };
    let Some(text) = value.as_str() else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    if !allowed.contains(&text) {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    }
    Ok(Some(text.to_owned()))
}

fn string_array(body: &Value, key: &str, max_items: usize) -> Result<Vec<String>, ApiError> {
    let Some(value) = body.get(key) else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    if items.len() > max_items {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    }
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "Invalid request data"))
        })
        .collect()
}

fn uuid_array(body: &Value, key: &str, max_items: usize) -> Result<Vec<Uuid>, ApiError> {
    string_array(body, key, max_items)?
        .iter()
        .map(|value| {
            Uuid::parse_str(value)
                .map_err(|_| ApiError::new(400, "INVALID_BODY", "Invalid request data"))
        })
        .collect()
}

/// `z.array(z.string().min(1).max(max_len)).max(max_items)`.
///
/// [`string_array`] only bounds the number of items; `affectedServices` also bounds each entry, and
/// the TS schema REJECTS an empty or over-long value. Dropping it silently would make an incident
/// record claim fewer affected services than the caller sent.
fn bounded_string_array(
    body: &Value,
    key: &str,
    max_items: usize,
    max_len: usize,
) -> Result<Vec<String>, ApiError> {
    let items = string_array(body, key, max_items)?;
    if items
        .iter()
        .any(|value| value.is_empty() || value.chars().count() > max_len)
    {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    }
    Ok(items)
}

/// `z.array(z.enum(allowed)).max(max_items)`.
///
/// The operator-case write bodies declare their checklist as a zod enum, so an unknown item is a
/// `400`. Filtering it out silently would accept a request TS rejects and drop evidence the
/// operator believed they submitted.
fn enum_string_array(
    body: &Value,
    key: &str,
    allowed: &[&str],
    max_items: usize,
) -> Result<Vec<String>, ApiError> {
    let items = string_array(body, key, max_items)?;
    if items.iter().any(|value| !allowed.contains(&value.as_str())) {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    }
    Ok(items)
}

fn optional_uuid(body: &Value, key: &str) -> Result<Option<Uuid>, ApiError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Uuid::parse_str(value)
            .map(Some)
            .map_err(|_| ApiError::new(400, "INVALID_BODY", "Invalid request data")),
        Some(_) => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

/// Parse a `z.string().datetime({ offset: true })` value into a UTC instant.
fn optional_instant(body: &Value, key: &str) -> Result<Option<DateTime<Utc>>, ApiError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => DateTime::parse_from_rfc3339(value)
            .map(|value| Some(value.with_timezone(&Utc)))
            .map_err(|_| ApiError::new(400, "INVALID_BODY", "Invalid request data")),
        Some(_) => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

fn optional_bool(body: &Value, key: &str) -> Result<Option<bool>, ApiError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

fn optional_object(body: &Value, key: &str) -> Result<Option<Map<String, Value>>, ApiError> {
    match body.get(key) {
        None => Ok(None),
        Some(Value::Object(map)) => Ok(Some(map.clone())),
        Some(_) => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

fn ts(instant: Option<DateTime<Utc>>) -> Value {
    instant.map_or(Value::Null, |value| {
        Value::String(value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
    })
}

fn ts_required(instant: DateTime<Utc>) -> Value {
    Value::String(instant.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

fn db_error(error: sqlx::Error) -> ApiError {
    crate::routes::common::database_error(error)
}

fn pool(state: &AppState) -> PgPool {
    state.pools.main.clone()
}

fn vault(state: &AppState) -> Result<Vault<pg_crypto::vault::EnvironmentKeyResolver>, ApiError> {
    let mut env = BTreeMap::new();
    // Vault v2 write/read settings are process configuration, not secrets; they must be visible to
    // this resolver or operations encrypted with v2 would be downgraded to v1.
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
    // `KMS_KEYS_JSON` is read from the process when the configuration did not capture it.
    if let Ok(value) = std::env::var("KMS_KEYS_JSON") {
        env.insert("KMS_KEYS_JSON".to_owned(), value);
    }
    Ok(Vault::new(
        pg_crypto::vault::EnvironmentKeyResolver::from_map(env),
    ))
}

fn secret(value: &str, key_id: &str, state: &AppState) -> Result<String, ApiError> {
    vault(state)?
        .encrypt_secret(value, key_id)
        .map_err(|_| ApiError::server_error())
}

fn role_of(principal: Option<&Principal>) -> String {
    principal
        .and_then(|principal| principal.role.clone())
        .unwrap_or_else(|| "SYSTEM".to_owned())
}

fn is_confidential(principal: Option<&Principal>) -> bool {
    let Some(principal) = principal else {
        return false;
    };
    let role = principal
        .role
        .as_deref()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if role == "COMPLIANCE" || role == "MLRO" {
        return true;
    }
    principal.authorities.iter().any(|authority| {
        authority == "*"
            || authority == "aml:read"
            || authority == "aml:write"
            || authority == "compliance:read"
    })
}

fn require_confidential(principal: Option<&Principal>) -> Result<(), ApiError> {
    if is_confidential(principal) {
        Ok(())
    } else {
        Err(ApiError::new(
            403,
            "AML_CONFIDENTIAL_ROLE_REQUIRED",
            "This resource is restricted to compliance roles",
        ))
    }
}

fn require_reporting(principal: Option<&Principal>) -> Result<(), ApiError> {
    require_confidential(principal)?;
    let role = role_of(principal);
    if REPORTING_ROLES.contains(&role.as_str()) {
        return Ok(());
    }
    let authorities: &[String] = principal.map(|p| p.authorities.as_slice()).unwrap_or(&[]);
    if authorities
        .iter()
        .any(|authority| authority == "*" || REPORTING_AUTHORITIES.contains(&authority.as_str()))
    {
        return Ok(());
    }
    Err(ApiError::new(
        403,
        "REPORTING_AUTHORITY_REQUIRED",
        "A reporting action requires an MLRO / compliance authority",
    ))
}

// ---------------------------------------------------------------- join request pure helpers

/// `normalizePhone` (`joinRequestOnboarding.ts:21`).
#[must_use]
pub fn normalize_phone(value: &str) -> String {
    let stripped: String = value
        .chars()
        .filter(|character| !matches!(character, ' ' | '\t' | '\n' | '\r' | '-' | '(' | ')' | '.'))
        .collect();
    match stripped.strip_prefix("218") {
        Some(rest) => format!("0{rest}"),
        None => stripped,
    }
}

/// `normalizeEmail`.
#[must_use]
pub fn normalize_email(value: &str) -> String {
    value.trim().to_lowercase()
}

/// `normalizeIdentity`.
#[must_use]
pub fn normalize_identity(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|character| !matches!(character, ' ' | '-' | '\t' | '\n' | '\r'))
        .collect::<String>()
        .to_uppercase()
}

/// `payoutAccountHash`.
#[must_use]
pub fn payout_account_hash(value: Option<&Value>) -> Option<String> {
    let object = value?.as_object()?;
    let account = ["iban", "accountNumber", "account", "account_number"]
        .iter()
        .find_map(|key| object.get(*key))
        .map(|value| match value {
            Value::String(text) => text.trim().to_owned(),
            Value::Number(number) => number.to_string(),
            _ => String::new(),
        })
        .unwrap_or_default();
    if account.is_empty() {
        return None;
    }
    let bank = ["bank", "bankName", "bank_name"]
        .iter()
        .find_map(|key| object.get(*key))
        .map(|value| match value {
            Value::String(text) => text.trim().to_owned(),
            Value::Number(number) => number.to_string(),
            _ => String::new(),
        })
        .unwrap_or_default();
    Some(sha256_hex(
        format!(
            "payout-account:{}:{}",
            normalize_identity(&bank),
            normalize_identity(&account)
        )
        .as_bytes(),
    ))
}

/// `nationalIdHash`.
#[must_use]
pub fn national_id_hash(value: Option<&str>) -> Option<String> {
    let normalized = normalize_identity(value.unwrap_or_default());
    if normalized.is_empty() {
        None
    } else {
        Some(sha256_hex(
            format!("kyb-national-id:{normalized}").as_bytes(),
        ))
    }
}

/// `profileInputOf` keys mapped into `profileJson` (`buildProfileJson`).
pub fn build_profile_json(body: &Value, existing: &Value) -> Value {
    let mut next = existing.as_object().cloned().unwrap_or_default();
    let mut set = |key: &str, value: Value| {
        next.insert(key.to_owned(), value);
    };
    if let Some(value) = body.get("legalName").and_then(Value::as_str) {
        set("legalName", Value::String(value.to_owned()));
    }
    if let Some(value) = body.get("tradeName").and_then(Value::as_str) {
        set("tradeName", Value::String(value.to_owned()));
    }
    if let Some(value) = body.get("country").and_then(Value::as_str) {
        set("country", Value::String(value.to_uppercase()));
    }
    if let Some(value) = body.get("businessCategory").and_then(Value::as_str) {
        set("businessCategory", Value::String(value.to_owned()));
    }
    if let Some(value) = body.get("registrationNumber").and_then(Value::as_str) {
        set("registrationNumber", Value::String(value.to_owned()));
    }
    if let Some(value) = body.get("taxId").and_then(Value::as_str) {
        set("taxId", Value::String(value.to_owned()));
    }
    if let Some(value) = body.get("registeredAddress").and_then(Value::as_str) {
        set("registeredAddress", Value::String(value.to_owned()));
    }
    if let Some(value) = body.get("websiteUrl").and_then(Value::as_str) {
        set("websiteUrl", Value::String(value.to_owned()));
    }
    if let Some(value) = body.get("contactPhone").and_then(Value::as_str) {
        set("contactPhone", Value::String(normalize_phone(value)));
    }
    if let Some(value) = body.get("contactEmail").and_then(Value::as_str) {
        set("contactEmail", Value::String(normalize_email(value)));
    }
    if let Some(value) = body.get("expectedMonthlyVolume").and_then(Value::as_str) {
        set("expectedMonthlyVolume", Value::String(value.to_owned()));
    }
    if let Some(value) = body.get("currency").and_then(Value::as_str) {
        set("currency", Value::String(value.to_uppercase()));
    }
    if let Some(value) = body.get("businessUseDescription").and_then(Value::as_str) {
        set("businessUseDescription", Value::String(value.to_owned()));
    }
    Value::Object(next)
}

/// `missingJoinRequestChecklistItems`.
#[must_use]
pub fn missing_join_request_checklist_items(saved: &Value) -> Vec<&'static str> {
    let record = saved.as_object();
    JOIN_REQUEST_CHECKLIST_KEYS
        .iter()
        .copied()
        .filter(|key| {
            record
                .and_then(|record| record.get(*key))
                .and_then(Value::as_bool)
                != Some(true)
        })
        .collect()
}

/// `mergeInfoRequestItems` (`kybReview.ts:147`).
#[must_use]
pub fn merge_info_request_items(current: &Value, items: &[(String, String)]) -> Vec<Value> {
    let mut merged: Vec<(String, Value)> = Vec::new();
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    if let Some(existing) = current.as_array() {
        for entry in existing {
            let Some(object) = entry.as_object() else {
                continue;
            };
            let field = object
                .get("field")
                .map(|value| value.as_str().unwrap_or_default().to_owned())
                .unwrap_or_default();
            if field.is_empty() {
                continue;
            }
            let message = object
                .get("message")
                .map(|value| value.as_str().unwrap_or_default().to_owned())
                .unwrap_or_default();
            let key = format!("{field}:{message}");
            if let std::collections::btree_map::Entry::Vacant(entry) = index.entry(key) {
                entry.insert(merged.len());
                let value = json!({ "field": field.clone(), "message": message });
                merged.push((field, value));
            }
        }
    }
    for (field, message) in items {
        let key = format!("{field}:{message}");
        let value = json!({ "field": field, "message": message });
        if let Some(existing) = index.get(&key) {
            merged[*existing].1 = value;
        } else {
            index.insert(key, merged.len());
            merged.push((field.clone(), value));
        }
    }
    merged.into_iter().map(|(_, value)| value).collect()
}

/// `secondsBetween`.
#[must_use]
pub fn seconds_between(from: DateTime<Utc>, to: DateTime<Utc>) -> i64 {
    let delta = (to - from).num_seconds();
    delta.max(0)
}

/// `daysUntilExpiry` over date-only values (UTC day difference).
#[must_use]
pub fn days_until_expiry(expires_on: Option<NaiveDate>, now: NaiveDate) -> Option<i64> {
    expires_on.map(|date| (date - now).num_days())
}

/// `expiryState`.
#[must_use]
pub fn expiry_state(expires_on: Option<NaiveDate>, now: NaiveDate) -> &'static str {
    match days_until_expiry(expires_on, now) {
        None => "NONE",
        Some(days) if days < 0 => "EXPIRED",
        Some(days) if days <= 30 => "DUE_SOON",
        Some(_) => "VALID",
    }
}

/// `isKybDocumentActionable`.
#[must_use]
pub fn is_kyb_document_actionable(
    status: &str,
    av_status: &str,
    expires_on: Option<NaiveDate>,
    now: NaiveDate,
) -> bool {
    status == "UPLOADED" && av_status == "CLEAN" && expiry_state(expires_on, now) != "EXPIRED"
}

/// `duplicateJustificationRequired`.
#[must_use]
pub fn duplicate_justification_required(
    decision: &str,
    duplicate_merchant_count: usize,
    justification: Option<&str>,
) -> bool {
    decision == "ACCEPTED"
        && duplicate_merchant_count > 0
        && justification.unwrap_or_default().trim().chars().count() < 10
}

/// `DEFAULT_KYB_REFRESH_POLICY`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KybRefreshPolicy {
    pub low_months: i64,
    pub standard_months: i64,
    pub high_months: i64,
    pub expiry_grace_days: i64,
    pub revalidation_due_days: i64,
    pub duplicate_aml_threshold: i64,
}

impl Default for KybRefreshPolicy {
    fn default() -> Self {
        Self {
            low_months: 36,
            standard_months: 24,
            high_months: 12,
            expiry_grace_days: 30,
            revalidation_due_days: 30,
            duplicate_aml_threshold: 3,
        }
    }
}

fn positive_i64(value: Option<&Value>, fallback: i64) -> i64 {
    value
        .and_then(|value| match value {
            Value::Number(number) => number
                .as_i64()
                .or_else(|| number.as_f64().map(|v| v as i64)),
            Value::String(text) => text.trim().parse::<i64>().ok(),
            _ => None,
        })
        .filter(|value| *value > 0)
        .unwrap_or(fallback)
}

/// `parseKybRefreshPolicy`.
#[must_use]
pub fn parse_kyb_refresh_policy(value: Option<&Value>) -> KybRefreshPolicy {
    let default = KybRefreshPolicy::default();
    let Some(Value::Object(source)) = value else {
        return default;
    };
    KybRefreshPolicy {
        low_months: positive_i64(
            source.get("lowMonths").or_else(|| source.get("low_months")),
            default.low_months,
        ),
        standard_months: positive_i64(
            source
                .get("standardMonths")
                .or_else(|| source.get("standard_months")),
            default.standard_months,
        ),
        high_months: positive_i64(
            source
                .get("highMonths")
                .or_else(|| source.get("high_months")),
            default.high_months,
        ),
        expiry_grace_days: positive_i64(
            source
                .get("expiryGraceDays")
                .or_else(|| source.get("expiry_grace_days")),
            default.expiry_grace_days,
        ),
        revalidation_due_days: positive_i64(
            source
                .get("revalidationDueDays")
                .or_else(|| source.get("revalidation_due_days")),
            default.revalidation_due_days,
        ),
        duplicate_aml_threshold: positive_i64(
            source
                .get("duplicateAmlThreshold")
                .or_else(|| source.get("duplicate_aml_threshold")),
            default.duplicate_aml_threshold,
        ),
    }
}

/// `nextKybReviewAt`: JS `setUTCMonth` semantics (a day overflow rolls into the next month).
#[must_use]
pub fn next_kyb_review_at(
    risk_tier: Option<&str>,
    from: DateTime<Utc>,
    policy: KybRefreshPolicy,
) -> DateTime<Utc> {
    let months = match risk_tier
        .unwrap_or("STANDARD")
        .to_ascii_uppercase()
        .as_str()
    {
        "HIGH" => policy.high_months,
        "LOW" => policy.low_months,
        _ => policy.standard_months,
    };
    let total = i64::from(from.year()) * 12 + i64::from(from.month0()) + months;
    let year = i32::try_from(total.div_euclid(12)).unwrap_or(1970);
    let month0 = u32::try_from(total.rem_euclid(12)).unwrap_or(0);
    let day = from.day();
    let first = NaiveDate::from_ymd_opt(year, month0 + 1, 1).unwrap_or(from.date_naive());
    let base = first + Duration::days(i64::from(day) - 1);
    DateTime::<Utc>::from_naive_utc_and_offset(base.and_time(from.time()), Utc)
}

// ---------------------------------------------------------------- four-eyes policy

/// `FourEyesPolicy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FourEyesPolicy {
    Always,
    RiskBased,
    Never,
}

impl FourEyesPolicy {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Always => "ALWAYS",
            Self::RiskBased => "RISK_BASED",
            Self::Never => "NEVER",
        }
    }
}

/// `FourEyesPolicySetting`.
#[derive(Debug, Clone, PartialEq)]
pub struct FourEyesPolicySetting {
    pub policy: FourEyesPolicy,
    pub owner_threshold_percent: Decimal,
    pub high_risk_categories: Vec<String>,
}

/// `DEFAULT_OWNER_THRESHOLD_PERCENT`.
pub const DEFAULT_OWNER_THRESHOLD_PERCENT: i64 = 25;

/// `DEFAULT_HIGH_RISK_CATEGORIES`.
pub const DEFAULT_HIGH_RISK_CATEGORIES: &[&str] = &[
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

/// `parseFourEyesSetting`.
#[must_use]
pub fn parse_four_eyes_setting(
    value: &Value,
) -> (Option<FourEyesPolicy>, Option<Decimal>, Option<Vec<String>>) {
    let as_policy = |value: &Value| match value.as_str().map(str::to_ascii_uppercase).as_deref() {
        Some("ALWAYS") => Some(FourEyesPolicy::Always),
        Some("RISK_BASED") => Some(FourEyesPolicy::RiskBased),
        Some("NEVER") => Some(FourEyesPolicy::Never),
        _ => None,
    };
    if let Value::String(_) = value {
        return (as_policy(value), None, None);
    }
    let Some(record) = value.as_object() else {
        return (None, None, None);
    };
    let policy = record
        .get("policy")
        .or_else(|| record.get("fourEyesPolicy"))
        .or_else(|| record.get("value"))
        .and_then(as_policy);
    let threshold = record
        .get("ownerThresholdPercent")
        .or_else(|| record.get("owner_threshold_percent"))
        .and_then(|value| match value {
            Value::Number(number) => number.to_string().parse::<Decimal>().ok(),
            Value::String(text) if !text.trim().is_empty() => text.trim().parse::<Decimal>().ok(),
            _ => None,
        });
    let categories = record
        .get("highRiskCategories")
        .or_else(|| record.get("high_risk_categories"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_uppercase)
                .collect::<Vec<_>>()
        });
    (policy, threshold, categories)
}

/// `resolveFourEyesSetting`.
#[must_use]
pub fn resolve_four_eyes_setting(values: &[Value]) -> FourEyesPolicySetting {
    let parsed: Vec<_> = values.iter().map(parse_four_eyes_setting).collect();
    FourEyesPolicySetting {
        policy: parsed
            .iter()
            .find_map(|(policy, _, _)| *policy)
            .unwrap_or(FourEyesPolicy::RiskBased),
        owner_threshold_percent: parsed
            .iter()
            .find_map(|(_, threshold, _)| *threshold)
            .unwrap_or(Decimal::new(DEFAULT_OWNER_THRESHOLD_PERCENT, 0)),
        high_risk_categories: parsed
            .iter()
            .find_map(|(_, _, categories)| categories.clone())
            .unwrap_or_else(|| {
                DEFAULT_HIGH_RISK_CATEGORIES
                    .iter()
                    .map(|c| (*c).to_owned())
                    .collect()
            }),
    }
}

/// The subject of `computeFourEyesDecision`.
#[derive(Debug, Clone, Default)]
pub struct FourEyesSubject {
    pub risk_tier: Option<String>,
    pub screening_result: Option<String>,
    pub screening_list_types: Vec<String>,
    pub owners: Vec<FourEyesOwner>,
    pub business_category: Option<String>,
    pub previously_rejected: bool,
    pub expected_monthly_volume: Option<Decimal>,
    pub volume_threshold: Option<Decimal>,
    pub payout_owner_mismatch: bool,
    pub duplicate_or_related: bool,
}

/// One owner in the four-eyes subject.
#[derive(Debug, Clone)]
pub struct FourEyesOwner {
    pub ownership_percent: Option<Decimal>,
    pub pep_declared: bool,
    pub screening_status: String,
}

/// `FourEyesDecision`.
#[derive(Debug, Clone, PartialEq)]
pub struct FourEyesDecision {
    pub policy: FourEyesPolicy,
    pub required: bool,
    pub reasons: Vec<String>,
}

fn push_reason(reasons: &mut Vec<String>, reason: &str) {
    if !reasons.iter().any(|entry| entry == reason) {
        reasons.push(reason.to_owned());
    }
}

/// `computeFourEyesDecision` (`merchant.ts:452-548`).
#[must_use]
pub fn compute_four_eyes_decision(
    subject: &FourEyesSubject,
    setting: &FourEyesPolicySetting,
) -> FourEyesDecision {
    let mut reasons: Vec<String> = Vec::new();
    if setting.policy == FourEyesPolicy::Always {
        push_reason(&mut reasons, "POLICY_ALWAYS");
    } else if setting.policy != FourEyesPolicy::Never {
        if subject
            .risk_tier
            .as_deref()
            .unwrap_or_default()
            .eq_ignore_ascii_case("HIGH")
        {
            push_reason(&mut reasons, "RISK_TIER_HIGH");
        }
        let list_types: BTreeSet<String> = subject
            .screening_list_types
            .iter()
            .map(|entry| entry.to_ascii_uppercase())
            .collect();
        let screening_result = subject
            .screening_result
            .as_deref()
            .unwrap_or("CLEAR")
            .to_ascii_uppercase();
        let not_clear = screening_result != "CLEAR" && screening_result != "ERROR";
        if list_types.contains("SANCTIONS") {
            push_reason(&mut reasons, "SCREENING_SANCTIONS_MATCH");
        }
        if list_types.contains("PEP") {
            push_reason(&mut reasons, "SCREENING_PEP_MATCH");
        }
        if list_types.contains("ADVERSE_MEDIA") {
            push_reason(&mut reasons, "SCREENING_ADVERSE_MEDIA_MATCH");
        }
        if not_clear && list_types.is_empty() {
            push_reason(&mut reasons, "SCREENING_NOT_CLEAR");
        }
        for owner in &subject.owners {
            let detected_pep = owner.screening_status == "POTENTIAL_MATCH"
                || owner.screening_status == "CONFIRMED_MATCH";
            if owner.pep_declared || detected_pep {
                push_reason(&mut reasons, "PEP_BENEFICIAL_OWNER");
            }
            if owner
                .ownership_percent
                .is_some_and(|percent| percent >= setting.owner_threshold_percent)
            {
                push_reason(&mut reasons, "LARGE_OWNERSHIP_SHARE");
            }
        }
        let category = subject
            .business_category
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        if !category.is_empty()
            && setting
                .high_risk_categories
                .iter()
                .any(|entry| entry == &category)
        {
            push_reason(&mut reasons, "HIGH_RISK_CATEGORY");
        }
        if subject.previously_rejected {
            push_reason(&mut reasons, "PREVIOUSLY_REJECTED");
        }
        if subject.duplicate_or_related {
            push_reason(&mut reasons, "DUPLICATE_OR_RELATED");
        }
        if subject.payout_owner_mismatch {
            push_reason(&mut reasons, "PAYOUT_ACCOUNT_OWNERSHIP_MISMATCH");
        }
        if let (Some(threshold), Some(expected)) =
            (subject.volume_threshold, subject.expected_monthly_volume)
        {
            if threshold > Decimal::ZERO && expected > threshold {
                push_reason(&mut reasons, "VOLUME_ABOVE_THRESHOLD");
            }
        }
    }
    let required = match setting.policy {
        FourEyesPolicy::Always => true,
        FourEyesPolicy::Never => false,
        FourEyesPolicy::RiskBased => !reasons.is_empty(),
    };
    FourEyesDecision {
        policy: setting.policy,
        required,
        reasons,
    }
}

/// `applyFourEyesForDecision`: a stored decision is never weakened.
#[must_use]
pub fn apply_four_eyes_for_decision(
    stored_required: bool,
    stored_reasons: &Value,
    setting: &FourEyesPolicySetting,
    proposed_risk_tier: Option<&str>,
) -> FourEyesDecision {
    let mut reasons: Vec<String> = stored_reasons
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if setting.policy == FourEyesPolicy::Always {
        push_reason(&mut reasons, "POLICY_ALWAYS");
    }
    if proposed_risk_tier
        .unwrap_or_default()
        .eq_ignore_ascii_case("HIGH")
    {
        push_reason(&mut reasons, "RISK_TIER_HIGH");
    }
    let required = match setting.policy {
        FourEyesPolicy::Always => true,
        FourEyesPolicy::Never => stored_required,
        FourEyesPolicy::RiskBased => stored_required || !reasons.is_empty(),
    };
    FourEyesDecision {
        policy: setting.policy,
        required,
        reasons,
    }
}

/// `payoutOwnerMismatch`.
#[must_use]
pub fn payout_owner_mismatch(
    payout_bank_details: Option<&Value>,
    legal_name: Option<&str>,
    trade_name: Option<&str>,
) -> bool {
    // NFKC is not available without a new dependency; the compatibility fold that matters for
    // bank/merchant names (case + non-letter separators) is reproduced and recorded as DEV-087.
    let normalize = |value: &str| -> String {
        value
            .to_lowercase()
            .chars()
            .filter(|character| character.is_alphanumeric())
            .collect()
    };
    let Some(object) = payout_bank_details.and_then(Value::as_object) else {
        return false;
    };
    let holder = ["holder", "accountHolder", "account_holder"]
        .iter()
        .find_map(|key| object.get(*key))
        .map(|value| match value {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            _ => String::new(),
        })
        .unwrap_or_default();
    let holder = normalize(&holder);
    if holder.is_empty() {
        return false;
    }
    let legal = normalize(legal_name.unwrap_or_default());
    let trade = normalize(trade_name.unwrap_or_default());
    holder != legal && holder != trade
}

// ---------------------------------------------------------------- onboarding screening (pg-guard)

/// The HTTP envelope of a guard error.
fn guard_error(value: pg_guard::GuardError) -> ApiError {
    ApiError {
        status: value.status,
        code: value.code,
        message: value.message,
        reference: None,
        details: value.details,
    }
}

// ---------------------------------------------------------------- SQL documents

fn naive_utc(value: NaiveDateTime) -> DateTime<Utc> {
    DateTime::<Utc>::from_naive_utc_and_offset(value, Utc)
}

fn opt_naive(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<NaiveDateTime>, ApiError> {
    row.try_get(column).map_err(db_error)
}

fn opt_date(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<NaiveDate>, ApiError> {
    row.try_get(column).map_err(db_error)
}

fn text_of(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, ApiError> {
    row.try_get(column).map_err(db_error)
}

fn opt_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<String>, ApiError> {
    row.try_get(column).map_err(db_error)
}

fn uuid_of(row: &sqlx::postgres::PgRow, column: &str) -> Result<Uuid, ApiError> {
    row.try_get(column).map_err(db_error)
}

fn opt_uuid(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<Uuid>, ApiError> {
    row.try_get(column).map_err(db_error)
}

fn int_of(row: &sqlx::postgres::PgRow, column: &str) -> Result<i32, ApiError> {
    row.try_get(column).map_err(db_error)
}

fn opt_int(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<i32>, ApiError> {
    row.try_get(column).map_err(db_error)
}

fn bool_of(row: &sqlx::postgres::PgRow, column: &str) -> Result<bool, ApiError> {
    row.try_get(column).map_err(db_error)
}

fn json_of(row: &sqlx::postgres::PgRow, column: &str) -> Result<Value, ApiError> {
    row.try_get(column).map_err(db_error)
}

fn opt_json(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<Value>, ApiError> {
    row.try_get(column).map_err(db_error)
}

fn opt_decimal(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<Decimal>, ApiError> {
    row.try_get(column).map_err(db_error)
}

fn decimal_string(value: Option<Decimal>) -> Value {
    // decimal.js `toJSON` (Prisma Decimal) is its `toString`, which drops trailing zeros.
    value.map_or(Value::Null, |value| {
        Value::String(value.normalize().to_string())
    })
}

/// A join request plus its merchant state, read for the write handlers.
#[derive(Debug, Clone)]
pub struct JoinSnapshot {
    pub id: Uuid,
    pub merchant_id: Uuid,
    pub status: String,
    pub onboarding_channel: String,
    pub submitted_by_user_id: Uuid,
    pub sla_due_at: DateTime<Utc>,
    pub sla_paused_at: Option<DateTime<Utc>>,
    pub sla_remaining_seconds: Option<i32>,
    pub proposed_risk_tier: String,
    pub four_eyes_required: bool,
    pub four_eyes_reasons: Value,
    pub decision: Option<String>,
    pub decision_reason_code: Option<String>,
    pub decision_notes: Option<String>,
    pub info_request_json: Option<Value>,
    pub profile_json: Option<Value>,
    pub review_checklist_json: Option<Value>,
    pub duplicate_flags_json: Option<Value>,
    pub approval_request_id: Option<Uuid>,
    pub screening_id: Option<Uuid>,
    pub merchant: MerchantSnapshot,
}

/// The merchant fields the join-request handlers read.
#[derive(Debug, Clone)]
pub struct MerchantSnapshot {
    pub id: Uuid,
    pub legal_name: String,
    pub trade_name: String,
    pub status: String,
    pub kyb_status: String,
    pub risk_tier: String,
    pub business_category: Option<String>,
    pub contact_phone: Option<String>,
    pub contact_email: Option<String>,
    pub tax_id: Option<String>,
    pub registration_no: Option<String>,
    pub payout_bank_details_json: Option<Value>,
    pub payout_account_hash: Option<String>,
    pub version: i32,
}

async fn fetch_join(executor: &PgPool, id: Uuid) -> Result<Option<JoinSnapshot>, ApiError> {
    let row = sqlx::query(
        "SELECT jr.id, jr.merchant_id, jr.status::text AS status, jr.onboarding_channel::text AS onboarding_channel,
                jr.submitted_by_user_id, jr.sla_due_at, jr.sla_paused_at, jr.sla_remaining_seconds,
                jr.proposed_risk_tier::text AS proposed_risk_tier, jr.four_eyes_required,
                jr.four_eyes_reasons, jr.decision, jr.decision_reason_code, jr.decision_notes,
                jr.info_request_json, jr.profile_json, jr.review_checklist_json, jr.duplicate_flags_json,
                jr.approval_request_id, jr.screening_id,
                m.id AS merchant_id_2, m.legal_name, m.trade_name, m.status::text AS merchant_status,
                m.kyb_status::text AS kyb_status, m.risk_tier::text AS risk_tier, m.business_category,
                m.contact_phone, m.contact_email, m.tax_id, m.registration_no, m.payout_bank_details_json,
                m.payout_account_hash, m.version
         FROM join_requests jr JOIN merchants m ON m.id = jr.merchant_id
         WHERE jr.id = $1",
    )
    .bind(id)
    .fetch_optional(executor)
    .await
    .map_err(db_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(JoinSnapshot {
        id: uuid_of(&row, "id")?,
        merchant_id: uuid_of(&row, "merchant_id")?,
        status: text_of(&row, "status")?,
        onboarding_channel: text_of(&row, "onboarding_channel")?,
        submitted_by_user_id: uuid_of(&row, "submitted_by_user_id")?,
        sla_due_at: naive_utc(
            row.try_get::<NaiveDateTime, _>("sla_due_at")
                .map_err(db_error)?,
        ),
        sla_paused_at: opt_naive(&row, "sla_paused_at")?.map(naive_utc),
        sla_remaining_seconds: opt_int(&row, "sla_remaining_seconds")?,
        proposed_risk_tier: text_of(&row, "proposed_risk_tier")?,
        four_eyes_required: bool_of(&row, "four_eyes_required")?,
        four_eyes_reasons: opt_json(&row, "four_eyes_reasons")?.unwrap_or_else(|| json!([])),
        decision: opt_text(&row, "decision")?,
        decision_reason_code: opt_text(&row, "decision_reason_code")?,
        decision_notes: opt_text(&row, "decision_notes")?,
        info_request_json: opt_json(&row, "info_request_json")?,
        profile_json: opt_json(&row, "profile_json")?,
        review_checklist_json: opt_json(&row, "review_checklist_json")?,
        duplicate_flags_json: opt_json(&row, "duplicate_flags_json")?,
        approval_request_id: opt_uuid(&row, "approval_request_id")?,
        screening_id: opt_uuid(&row, "screening_id")?,
        merchant: MerchantSnapshot {
            id: uuid_of(&row, "merchant_id_2")?,
            legal_name: text_of(&row, "legal_name")?,
            trade_name: text_of(&row, "trade_name")?,
            status: text_of(&row, "merchant_status")?,
            kyb_status: text_of(&row, "kyb_status")?,
            risk_tier: text_of(&row, "risk_tier")?,
            business_category: opt_text(&row, "business_category")?,
            contact_phone: opt_text(&row, "contact_phone")?,
            contact_email: opt_text(&row, "contact_email")?,
            tax_id: opt_text(&row, "tax_id")?,
            registration_no: opt_text(&row, "registration_no")?,
            payout_bank_details_json: opt_json(&row, "payout_bank_details_json")?,
            payout_account_hash: opt_text(&row, "payout_account_hash")?,
            version: int_of(&row, "version")?,
        },
    }))
}

async fn read_setting_json(pool: &PgPool, key: &str) -> Result<Option<Value>, ApiError> {
    let row = sqlx::query(
        "SELECT value_json FROM platform_settings WHERE key = $1 ORDER BY version DESC LIMIT 1",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    .map_err(db_error)?;
    match row {
        Some(row) => Ok(Some(json_of(&row, "value_json")?)),
        None => Ok(None),
    }
}

/// The latest value of each requested `platform_settings` key, in one statement (a per-key
/// lookup used to run once per key on the readiness and four-eyes paths).
async fn read_settings(pool: &PgPool, keys: &[&str]) -> Result<HashMap<String, Value>, ApiError> {
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        "SELECT DISTINCT ON (key) key, value_json
           FROM platform_settings
          WHERE key = ANY($1::text[])
          ORDER BY key, version DESC",
    )
    .bind(keys.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>())
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut values = HashMap::with_capacity(rows.len());
    for row in &rows {
        values.insert(text_of(row, "key")?, json_of(row, "value_json")?);
    }
    Ok(values)
}

/// `requiredDocumentsFromSetting`.
#[must_use]
pub fn required_documents_from_setting(
    value: Option<&Value>,
    business_category: Option<&str>,
) -> Vec<String> {
    let defaults = || {
        DEFAULT_REQUIRED_KYB_DOCUMENTS
            .iter()
            .map(|value| (*value).to_owned())
            .collect::<Vec<_>>()
    };
    let Some(Value::Object(setting)) = value else {
        return defaults();
    };
    let category = business_category
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    if !category.is_empty() {
        if let Some(by_category) = setting
            .get("byCategory")
            .or_else(|| setting.get("by_category"))
            .and_then(Value::as_object)
        {
            if let Some(configured) = by_category.get(&category).and_then(Value::as_array) {
                return configured
                    .iter()
                    .map(|value| value.as_str().unwrap_or_default().to_owned())
                    .collect();
            }
        }
    }
    if let Some(default) = setting.get("default").and_then(Value::as_array) {
        return default
            .iter()
            .map(|value| value.as_str().unwrap_or_default().to_owned())
            .collect();
    }
    defaults()
}

/// The onboarding document policy and the four-eyes owner threshold in one statement (they were
/// two per-key platform-setting lookups at every readiness computation).
async fn read_readiness_settings(
    pool: &PgPool,
) -> Result<(Option<Value>, Option<Value>), ApiError> {
    let values = read_settings(
        pool,
        &[
            "onboarding.required_documents",
            "join_request.four_eyes_policy",
        ],
    )
    .await?;
    let mut values = values;
    Ok((
        values.remove("onboarding.required_documents"),
        values.remove("join_request.four_eyes_policy"),
    ))
}

pub(crate) async fn read_four_eyes_setting(
    pool: &PgPool,
) -> Result<FourEyesPolicySetting, ApiError> {
    let values = read_settings(pool, &["join_request.four_eyes_policy", "OD-2"]).await?;
    let ordered: Vec<Value> = ["join_request.four_eyes_policy", "OD-2"]
        .iter()
        .filter_map(|key| values.get(*key).cloned())
        .collect();
    Ok(resolve_four_eyes_setting(&ordered))
}

/// `readVolumeThreshold` over an already-fetched setting value.
fn volume_threshold_from_setting(value: Option<&Value>) -> Option<Decimal> {
    let raw = value.map(|value| {
        value
            .as_object()
            .and_then(|record| record.get("amount").or_else(|| record.get("value")))
            .unwrap_or(value)
    });
    let parsed = raw.and_then(|value| match value {
        Value::Number(number) => number.to_string().parse::<Decimal>().ok(),
        Value::String(text) => text.parse::<Decimal>().ok(),
        _ => None,
    });
    parsed.filter(|value| *value > Decimal::ZERO)
}

async fn read_kyb_refresh_policy(pool: &PgPool) -> Result<KybRefreshPolicy, ApiError> {
    Ok(parse_kyb_refresh_policy(
        read_setting_json(pool, "kyb.refresh_policy")
            .await?
            .as_ref(),
    ))
}

/// `computeJoinRequestReadiness` (`joinRequestOnboarding.ts:249`).
pub async fn compute_readiness(pool: &PgPool, join_request_id: Uuid) -> Result<Value, ApiError> {
    let join = fetch_join(pool, join_request_id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    let (documents_setting, four_eyes_setting) = read_readiness_settings(pool).await?;
    let required_documents = required_documents_from_setting(
        documents_setting.as_ref(),
        join.merchant.business_category.as_deref(),
    );
    let (_, threshold, _) = parse_four_eyes_setting(&four_eyes_setting.unwrap_or(Value::Null));
    let owner_threshold =
        threshold.unwrap_or_else(|| Decimal::new(DEFAULT_OWNER_THRESHOLD_PERCENT, 0));
    let now = Utc::now().date_naive();

    // One statement for the join's documents and the merchant's active owners; the `kind`
    // discriminant keeps the typed document columns and the owner columns aligned.
    let rows = sqlx::query(
        "SELECT 'document' AS kind, id, doc_type::text AS label, status::text AS status,
                expires_on, NULL::numeric AS ownership_percent
           FROM kyb_documents WHERE join_request_id = $1
         UNION ALL
         SELECT 'owner', NULL::uuid, role::text, screening_status::text,
                NULL::date, ownership_percent
           FROM beneficial_owners WHERE merchant_id = $2 AND active = true",
    )
    .bind(join_request_id)
    .bind(join.merchant_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut documents: Vec<(Uuid, String, String, Option<NaiveDate>)> = Vec::new();
    let mut owners_total = Decimal::ZERO;
    let mut owner_count = 0_usize;
    let mut has_controller = false;
    let mut owners_screened = true;
    for row in &rows {
        if text_of(row, "kind")? == "owner" {
            owner_count += 1;
            owners_total += opt_decimal(row, "ownership_percent")?.unwrap_or_default();
            if text_of(row, "label")? == "CONTROLLER" {
                has_controller = true;
            }
            let status = text_of(row, "status")?;
            if status != "CLEAR" && status != "POTENTIAL_MATCH" {
                owners_screened = false;
            }
        } else {
            documents.push((
                uuid_of(row, "id")?,
                text_of(row, "label")?,
                text_of(row, "status")?,
                opt_date(row, "expires_on")?,
            ));
        }
    }
    let mut accepted_types: BTreeSet<String> = BTreeSet::new();
    let mut expired_documents: Vec<Uuid> = Vec::new();
    for (_id, doc_type, status, expires_on) in &documents {
        if status == "ACCEPTED" && expires_on.is_none_or(|date| date >= now) {
            accepted_types.insert(doc_type.clone());
        }
    }
    for (id, doc_type, status, expires_on) in &documents {
        if matches!(status.as_str(), "ACCEPTED" | "EXPIRED")
            && expires_on.is_some_and(|date| date < now)
            && required_documents.contains(doc_type)
            && !accepted_types.contains(doc_type)
        {
            expired_documents.push(*id);
        }
    }
    let missing_documents: Vec<String> = required_documents
        .iter()
        .filter(|doc_type| !accepted_types.contains(*doc_type))
        .cloned()
        .collect();
    let owners_ready = owner_count > 0 && (has_controller || owners_total >= owner_threshold);

    // One statement for the screening verdict, its match/case counters and the approval state;
    // scalar subqueries keep the row present even when the join has no screening or approval.
    let verdicts = sqlx::query(
        "SELECT
            (SELECT s.result::text FROM aml_screenings s WHERE s.id = $1) AS result,
            (SELECT count(*)::bigint FROM aml_screening_matches m
              WHERE m.screening_id = $1 AND m.disposition = 'UNREVIEWED') AS pending_matches,
            (SELECT count(*)::bigint FROM aml_screening_matches m
              WHERE m.screening_id = $1 AND m.disposition = 'TRUE_MATCH') AS true_matches,
            (SELECT count(*)::bigint FROM aml_cases c
              WHERE c.screening_id = $1
                AND c.status::text NOT IN ('RELEASED','REJECTED_VOID')) AS open_cases,
            (SELECT a.state::text FROM approval_requests a WHERE a.id = $2)
                AS approval_state",
    )
    .bind(join.screening_id)
    .bind(join.approval_request_id)
    .fetch_one(pool)
    .await
    .map_err(db_error)?;
    let screening_result: Option<String> = opt_text(&verdicts, "result")?;
    let mut screening_blocked = true;
    if let Some(result) = &screening_result {
        let pending = int_of(&verdicts, "pending_matches")?;
        let true_matches = int_of(&verdicts, "true_matches")?;
        let open_cases = int_of(&verdicts, "open_cases")?;
        screening_blocked = result == "ERROR"
            || result == "CONFIRMED_MATCH"
            || true_matches > 0
            || (result == "POTENTIAL_MATCH" && pending > 0)
            || open_cases > 0
            || !owners_screened;
    }
    let checklist_complete = missing_join_request_checklist_items(
        &join
            .review_checklist_json
            .clone()
            .unwrap_or_else(|| json!({})),
    )
    .is_empty();
    let payout_bank_ready = join.merchant.payout_bank_details_json.is_some();
    let duplicate_flags = join
        .duplicate_flags_json
        .clone()
        .filter(Value::is_array)
        .unwrap_or_else(|| json!([]));

    let mut blockers: Vec<&str> = Vec::new();
    if !missing_documents.is_empty() {
        blockers.push("MISSING_REQUIRED_DOCUMENTS");
    }
    if !expired_documents.is_empty() {
        blockers.push("EXPIRED_REQUIRED_DOCUMENTS");
    }
    if !owners_ready {
        blockers.push("BENEFICIAL_OWNERS_NOT_READY");
    }
    if !owners_screened {
        blockers.push("BENEFICIAL_OWNER_SCREENING_INCOMPLETE");
    }
    if screening_blocked {
        blockers.push("SCREENING_NOT_CLEAR");
    }
    if !checklist_complete {
        blockers.push("REVIEW_CHECKLIST_INCOMPLETE");
    }
    if !payout_bank_ready {
        blockers.push("PAYOUT_BANK_MISSING");
    }
    let approval_pending =
        opt_text(&verdicts, "approval_state")?.is_some_and(|state| state == "PENDING_REVIEW");
    Ok(json!({
        "ready": blockers.is_empty(),
        "blockers": blockers,
        "checklistComplete": checklist_complete,
        "requiredDocuments": required_documents,
        "acceptedDocuments": accepted_types.into_iter().collect::<Vec<_>>(),
        "missingDocuments": missing_documents,
        "expiredDocuments": expired_documents,
        "ownersTotal": owners_total.to_f64().unwrap_or(0.0),
        "ownerThreshold": owner_threshold.to_f64().unwrap_or(0.0),
        "ownersReady": owners_ready,
        "screeningResult": screening_result,
        "screeningBlocked": screening_blocked,
        "duplicateFlags": duplicate_flags,
        "approvalPending": approval_pending,
        "payoutBankReady": payout_bank_ready,
    }))
}

/// `detectDuplicateFlags` + `refreshJoinDuplicateFlags` over the current merchant, owners and documents.
pub async fn refresh_duplicate_flags(
    pool: &PgPool,
    join_request_id: Uuid,
) -> Result<Vec<Value>, ApiError> {
    let join = fetch_join(pool, join_request_id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    // One statement for the owner and document hash lists (they were two per-table lookups).
    let hash_rows = sqlx::query(
        "SELECT 'owner' AS kind, national_id_hash AS hash
           FROM beneficial_owners
          WHERE merchant_id = $1 AND active = true AND national_id_hash IS NOT NULL
         UNION ALL
         SELECT 'document', sha256 FROM kyb_documents WHERE join_request_id = $2",
    )
    .bind(join.merchant_id)
    .bind(join_request_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut owner_hashes: Vec<String> = Vec::new();
    let mut document_hashes: Vec<String> = Vec::new();
    for row in &hash_rows {
        let hash = text_of(row, "hash")?;
        if row.try_get::<String, _>("kind").map_err(db_error)? == "owner" {
            owner_hashes.push(hash);
        } else {
            document_hashes.push(hash);
        }
    }

    let mut flags: Vec<Value> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut add = |flag: Value| {
        let key = format!(
            "{}:{}:{}:{}:{}",
            flag.get("type").and_then(Value::as_str).unwrap_or_default(),
            flag.get("field")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            flag.get("matchedMerchantId")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            flag.get("matchedDocumentId")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            flag.get("matchedOwnerId")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        if seen.insert(key) {
            flags.push(flag);
        }
    };

    let merchants = sqlx::query(
        "SELECT id, tax_id, registration_no, contact_phone, contact_email, payout_account_hash
         FROM merchants WHERE id <> $1 AND (
            ($2::text IS NOT NULL AND tax_id = $2) OR ($3::text IS NOT NULL AND registration_no = $3)
            OR ($4::text IS NOT NULL AND contact_phone = $4) OR ($5::text IS NOT NULL AND contact_email = $5)
            OR ($6::text IS NOT NULL AND payout_account_hash = $6))",
    )
    .bind(join.merchant_id)
    .bind(join.merchant.tax_id.as_deref())
    .bind(join.merchant.registration_no.as_deref())
    .bind(join.merchant.contact_phone.as_deref())
    .bind(join.merchant.contact_email.as_deref())
    .bind(join.merchant.payout_account_hash.as_deref())
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    for merchant in &merchants {
        let id = uuid_of(merchant, "id")?.to_string();
        let pairs = [
            (
                "taxId",
                opt_text(merchant, "tax_id")?,
                join.merchant.tax_id.clone(),
            ),
            (
                "registrationNo",
                opt_text(merchant, "registration_no")?,
                join.merchant.registration_no.clone(),
            ),
            (
                "contactPhone",
                opt_text(merchant, "contact_phone")?,
                join.merchant.contact_phone.clone(),
            ),
            (
                "contactEmail",
                opt_text(merchant, "contact_email")?,
                join.merchant.contact_email.clone(),
            ),
            (
                "payoutAccount",
                opt_text(merchant, "payout_account_hash")?,
                join.merchant.payout_account_hash.clone(),
            ),
        ];
        for (field, left, right) in pairs {
            if let (Some(left), Some(right)) = (left, right) {
                if left == right {
                    add(
                        json!({"type": "DUPLICATE_OR_RELATED", "field": field, "matchedMerchantId": id}),
                    );
                }
            }
        }
    }

    // One statement for the cross-merchant owner and document matches on the collected hashes.
    let matches = sqlx::query(
        "SELECT 'owner' AS kind, id, merchant_id, national_id_hash AS hash
           FROM beneficial_owners
          WHERE merchant_id <> $1 AND national_id_hash = ANY($2)
         UNION ALL
         SELECT 'document', id, merchant_id, sha256
           FROM kyb_documents
          WHERE merchant_id <> $1 AND sha256 = ANY($3)",
    )
    .bind(join.merchant_id)
    .bind(owner_hashes.as_slice())
    .bind(document_hashes.as_slice())
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    for matched in &matches {
        let matched_merchant = uuid_of(matched, "merchant_id")?.to_string();
        let matched_id = uuid_of(matched, "id")?.to_string();
        let hash = opt_text(matched, "hash")?;
        if text_of(matched, "kind")? == "owner" {
            add(json!({
                "type": "DUPLICATE_OR_RELATED",
                "field": "ownerNationalId",
                "matchedMerchantId": matched_merchant,
                "matchedOwnerId": matched_id,
                "valueHash": hash,
            }));
        } else {
            add(json!({
                "type": "DUPLICATE_DOCUMENT",
                "field": "documentSha256",
                "matchedMerchantId": matched_merchant,
                "matchedDocumentId": matched_id,
                "valueHash": hash,
            }));
        }
    }
    sqlx::query("UPDATE join_requests SET duplicate_flags_json = $2::jsonb, updated_at = now() WHERE id = $1")
        .bind(join_request_id)
        .bind(Value::Array(flags.clone()))
        .execute(pool)
        .await
        .map_err(db_error)?;
    Ok(flags)
}

// ---------------------------------------------------------------- audit / transaction helpers

async fn audit(
    tx: &mut Transaction<'_, Postgres>,
    state: &AppState,
    actor: &AuditActor,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before: Value,
    after: Value,
) -> Result<(), ApiError> {
    write_audit_on(
        &mut *tx,
        actor,
        state.pools.audit.is_some(),
        action,
        entity_type,
        entity_id,
        before,
        after,
    )
    .await
    .map(|_| ())
}

async fn audit_pool(
    pool: &PgPool,
    state: &AppState,
    actor: &AuditActor,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    before: Value,
    after: Value,
) -> Result<(), ApiError> {
    let mut tx = pool.begin().await.map_err(db_error)?;
    audit(
        &mut tx,
        state,
        actor,
        action,
        entity_type,
        entity_id,
        before,
        after,
    )
    .await?;
    tx.commit().await.map_err(db_error)
}

fn now_utc() -> DateTime<Utc> {
    Utc::now()
}

fn naive(instant: DateTime<Utc>) -> NaiveDateTime {
    instant.naive_utc()
}

fn iso_utc(instant: DateTime<Utc>) -> String {
    instant.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn parse_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

// ---------------------------------------------------------------- join request writes

/// `invalidatePendingJoinApproval` (`admin.ts:2496`).
async fn invalidate_pending_approval(
    tx: &mut Transaction<'_, Postgres>,
    join_request_id: Uuid,
    status: &str,
    approval_request_id: Option<Uuid>,
    reason: &str,
) -> Result<bool, ApiError> {
    let Some(approval_id) = approval_request_id else {
        return Ok(false);
    };
    if !matches!(status, "PENDING_CHECKER" | "IN_REVIEW" | "SUBMITTED") {
        return Ok(false);
    }
    sqlx::query(
        "UPDATE approval_requests SET state = 'REJECTED', rejection_reason = $2, updated_at = now() WHERE id = $1",
    )
    .bind(approval_id)
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "UPDATE join_requests SET status = 'IN_REVIEW', approval_request_id = NULL, updated_at = now() WHERE id = $1",
    )
    .bind(join_request_id)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(true)
}

/// `ownerCreateData` payload after vault encryption.
struct OwnerInput {
    full_name: String,
    full_name_en: Option<String>,
    identity_number: String,
    nationality: String,
    date_of_birth: NaiveDate,
    ownership_percent: Option<Decimal>,
    role: String,
    pep_declared: bool,
}

fn owner_input(body: &Value) -> Result<OwnerInput, ApiError> {
    reject_unknown_keys(
        body,
        &[
            "fullName",
            "fullNameEn",
            "identityType",
            "identityNumber",
            "nationality",
            "dateOfBirth",
            "ownershipPercent",
            "role",
            "pepDeclared",
            "position",
        ],
    )?;
    let full_name = required_text(body, "fullName", 2, 160)?;
    let full_name_en = optional_text(body, "fullNameEn", 2, 160)?;
    enum_field(body, "identityType", &["NATIONAL_ID", "PASSPORT"], true)?;
    let identity_number = required_text(body, "identityNumber", 4, 32)?;
    let nationality = optional_text(body, "nationality", 2, 2)?
        .map_or_else(|| "LY".to_owned(), |value| value.to_uppercase());
    let date_of_birth = optional_text(body, "dateOfBirth", 10, 10)?
        .and_then(|value| parse_date(&value))
        .unwrap_or_else(|| Utc::now().date_naive());
    let ownership_percent = optional_text(body, "ownershipPercent", 1, 6)?
        .map(|value| {
            Decimal::from_str_exact(&value)
                .map_err(|_| ApiError::new(400, "INVALID_BODY", "Invalid request data"))
        })
        .transpose()?;
    if let Some(percent) = ownership_percent {
        if percent > Decimal::new(100, 0) {
            return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
        }
    }
    let role = enum_field(
        body,
        "role",
        &["OWNER", "DIRECTOR", "SIGNATORY", "CONTROLLER"],
        false,
    )?
    .unwrap_or_else(|| "OWNER".to_owned());
    let pep_declared = optional_bool(body, "pepDeclared")?.unwrap_or(false);
    optional_text(body, "position", 2, 80)?;
    Ok(OwnerInput {
        full_name,
        full_name_en,
        identity_number,
        nationality,
        date_of_birth,
        ownership_percent,
        role,
        pep_declared,
    })
}

async fn owner_json(pool: &PgPool, owner_id: Uuid) -> Result<Value, ApiError> {
    let row = sqlx::query(
        "SELECT id, created_at, updated_at, merchant_id, full_name_ar, full_name_en, national_id_hash,
                date_of_birth, nationality, ownership_percent, role::text AS role, pep_declared,
                screening_status::text AS screening_status, active, valid_from, valid_to
         FROM beneficial_owners WHERE id = $1",
    )
    .bind(owner_id)
    .fetch_optional(pool)
    .await
    .map_err(db_error)?
    .ok_or_else(|| ApiError::new(404, "BENEFICIAL_OWNER_NOT_FOUND", "The beneficial owner does not exist"))?;
    Ok(json!({
        "id": uuid_of(&row, "id")?.to_string(),
        "createdAt": ts(opt_naive(&row, "created_at")?.map(naive_utc)),
        "updatedAt": ts(opt_naive(&row, "updated_at")?.map(naive_utc)),
        "merchantId": uuid_of(&row, "merchant_id")?.to_string(),
        "fullNameAr": text_of(&row, "full_name_ar")?,
        "fullNameEn": opt_text(&row, "full_name_en")?,
        "nationalIdHash": opt_text(&row, "national_id_hash")?,
        "dateOfBirth": opt_date(&row, "date_of_birth")?.map(|value| value.format("%Y-%m-%d").to_string()),
        "nationality": text_of(&row, "nationality")?,
        "ownershipPercent": decimal_string(opt_decimal(&row, "ownership_percent")?),
        "role": text_of(&row, "role")?,
        "pepDeclared": bool_of(&row, "pep_declared")?,
        "screeningStatus": text_of(&row, "screening_status")?,
        "active": bool_of(&row, "active")?,
        "validFrom": ts(opt_naive(&row, "valid_from")?.map(naive_utc)),
        "validTo": ts(opt_naive(&row, "valid_to")?.map(naive_utc)),
    }))
}

/// The fields `merchantDataOf` writes. A `None` means "not present in the body".
struct MerchantPatch {
    legal_name: Option<String>,
    trade_name: Option<String>,
    country: Option<String>,
    business_category: Option<String>,
    registration_no: Option<String>,
    tax_id: Option<String>,
    contact_phone: Option<String>,
    contact_email: Option<String>,
    payout: Option<(Value, Option<String>)>,
}

fn merchant_patch(body: &Value) -> Result<MerchantPatch, ApiError> {
    let payout = match body.get("payoutBankDetails") {
        None => None,
        Some(Value::Object(map)) => {
            let value = Value::Object(map.clone());
            let hash = payout_account_hash(Some(&value));
            Some((value, hash))
        }
        Some(_) => return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    };
    Ok(MerchantPatch {
        legal_name: optional_text(body, "legalName", 2, 200)?,
        trade_name: optional_text(body, "tradeName", 2, 200)?,
        country: optional_text(body, "country", 2, 2)?.map(|value| value.to_uppercase()),
        business_category: optional_text(body, "businessCategory", 2, 80)?,
        registration_no: optional_text(body, "registrationNumber", 0, 64)?,
        tax_id: optional_text(body, "taxId", 0, 64)?,
        contact_phone: optional_text(body, "contactPhone", 6, 40)?
            .map(|value| normalize_phone(&value)),
        contact_email: optional_text(body, "contactEmail", 3, 160)?
            .map(|value| normalize_email(&value)),
        payout,
    })
}

async fn apply_merchant_patch(
    tx: &mut Transaction<'_, Postgres>,
    merchant_id: Uuid,
    patch: &MerchantPatch,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE merchants SET
            legal_name = COALESCE($2, legal_name),
            trade_name = COALESCE($3, trade_name),
            country = COALESCE($4, country),
            business_category = COALESCE($5, business_category),
            registration_no = COALESCE($6, registration_no),
            tax_id = COALESCE($7, tax_id),
            contact_phone = COALESCE($8, contact_phone),
            contact_email = COALESCE($9, contact_email),
            payout_bank_details_json = CASE WHEN $10 THEN $11::jsonb ELSE payout_bank_details_json END,
            payout_account_hash = CASE WHEN $10 THEN $12::text ELSE payout_account_hash END,
            updated_at = now()
         WHERE id = $1",
    )
    .bind(merchant_id)
    .bind(patch.legal_name.as_deref())
    .bind(patch.trade_name.as_deref())
    .bind(patch.country.as_deref())
    .bind(patch.business_category.as_deref())
    .bind(patch.registration_no.as_deref())
    .bind(patch.tax_id.as_deref())
    .bind(patch.contact_phone.as_deref())
    .bind(patch.contact_email.as_deref())
    .bind(patch.payout.is_some())
    .bind(patch.payout.as_ref().map(|(value, _)| value.clone()))
    .bind(patch.payout.as_ref().and_then(|(_, hash)| hash.clone()))
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

fn join_profile_allowed_keys() -> &'static [&'static str] {
    &[
        "legalName",
        "tradeName",
        "country",
        "businessCategory",
        "registrationNumber",
        "taxId",
        "registeredAddress",
        "websiteUrl",
        "contactPhone",
        "contactEmail",
        "expectedMonthlyVolume",
        "currency",
        "businessUseDescription",
        "payoutBankDetails",
    ]
}

fn validate_profile_body(body: &Value) -> Result<(), ApiError> {
    optional_text(body, "legalName", 2, 200)?;
    optional_text(body, "tradeName", 2, 200)?;
    optional_text(body, "country", 2, 2)?;
    optional_text(body, "businessCategory", 2, 80)?;
    optional_text(body, "registrationNumber", 0, 64)?;
    optional_text(body, "taxId", 0, 64)?;
    optional_text(body, "registeredAddress", 0, 500)?;
    optional_text(body, "websiteUrl", 1, 300)?;
    optional_text(body, "contactPhone", 6, 40)?;
    optional_text(body, "contactEmail", 3, 160)?;
    if let Some(volume) = optional_text(body, "expectedMonthlyVolume", 1, 32)? {
        if Decimal::from_str_exact(&volume).is_err()
            || volume
                .split('.')
                .nth(1)
                .is_some_and(|fraction| fraction.len() > 4)
        {
            return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
        }
    }
    optional_text(body, "currency", 3, 3)?;
    optional_text(body, "businessUseDescription", 0, 2000)?;
    optional_object(body, "payoutBankDetails")?;
    Ok(())
}

/// `POST /join-requests/admin-assisted` (`admin.ts:2831`).
async fn join_admin_assisted_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let body = body_map(payload, request).await?;
    let mut allowed = join_profile_allowed_keys().to_vec();
    allowed.extend(["merchantId", "riskTier"]);
    reject_unknown_keys(&body, &allowed)?;
    validate_profile_body(&body)?;
    optional_text(&body, "merchantId", 1, 64)?;
    let risk_tier = enum_field(&body, "riskTier", &["LOW", "STANDARD", "HIGH"], false)?
        .unwrap_or_else(|| "STANDARD".to_owned());
    let merchant_id = optional_uuid(&body, "merchantId")?;
    if merchant_id.is_none()
        && !(body.get("legalName").is_some()
            && body.get("tradeName").is_some()
            && (body.get("contactPhone").is_some() || body.get("contactEmail").is_some()))
    {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    }
    let actor = actor(request, principal)?;
    let actor_role = role_of(principal);
    let pool = pool(state);
    let now = now_utc();
    let profile_json = build_profile_json(&body, &json!({}));
    let patch = merchant_patch(&body)?;
    let sla_due_at = now + Duration::days(5);

    if let Some(merchant_id) = merchant_id {
        let merchant = sqlx::query("SELECT status::text AS status FROM merchants WHERE id = $1")
            .bind(merchant_id)
            .fetch_optional(&pool)
            .await
            .map_err(db_error)?
            .ok_or_else(|| {
                ApiError::new(404, "MERCHANT_NOT_FOUND", "The merchant does not exist")
            })?;
        let status = text_of(&merchant, "status")?;
        if status != "PENDING" && status != "REJECTED" {
            return Err(ApiError::new(
                409,
                "MERCHANT_NOT_ONBOARDABLE",
                "Admin-assisted onboarding is only available for pending or rejected merchants",
            ));
        }
        let existing = sqlx::query(
            "SELECT id, status::text AS status FROM join_requests
             WHERE merchant_id = $1 AND status::text = ANY($2) ORDER BY created_at DESC LIMIT 1",
        )
        .bind(merchant_id)
        .bind(vec![
            "DRAFT".to_owned(),
            "SUBMITTED".to_owned(),
            "IN_REVIEW".to_owned(),
            "INFO_REQUESTED".to_owned(),
            "PENDING_CHECKER".to_owned(),
        ])
        .fetch_optional(&pool)
        .await
        .map_err(db_error)?;
        if let Some(existing) = existing {
            return Err(ApiError::new(
                409,
                "JOIN_REQUEST_ALREADY_OPEN",
                "The merchant already has an open join request",
            )
            .with_details(json!({
                "joinRequestId": uuid_of(&existing, "id")?.to_string(),
                "status": text_of(&existing, "status")?,
            })));
        }
        let mut tx = pool.begin().await.map_err(db_error)?;
        sqlx::query(
            "UPDATE merchants SET status = 'PENDING', kyb_status = 'PENDING', risk_tier = $2::\"RiskTier\",
                    onboarding_channel = 'ADMIN_ASSISTED', updated_at = now() WHERE id = $1",
        )
        .bind(merchant_id)
        .bind(&risk_tier)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        apply_merchant_patch(&mut tx, merchant_id, &patch).await?;
        let join_id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO join_requests (id, created_at, updated_at, merchant_id, submitted_by_user_id, status,
                onboarding_channel, sla_due_at, proposed_risk_tier, four_eyes_required, four_eyes_reasons, profile_json)
             VALUES ($1, $2, $2, $3, $4, 'DRAFT', 'ADMIN_ASSISTED', $5, $6::\"RiskTier\", false, '[]'::jsonb, $7::jsonb)",
        )
        .bind(join_id)
        .bind(naive(now))
        .bind(merchant_id)
        .bind(actor.id)
        .bind(naive(sla_due_at))
        .bind(&risk_tier)
        .bind(&profile_json)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        audit(
            &mut tx,
            state,
            &AuditActor {
                role: actor_role,
                ..actor.clone()
            },
            "JOIN_REQUEST_ADMIN_ASSISTED_CREATED",
            "JOIN_REQUEST",
            &join_id.to_string(),
            json!({}),
            json!({
                "merchantId": merchant_id.to_string(),
                "existingMerchant": true,
                "onboardingChannel": "ADMIN_ASSISTED",
            }),
        )
        .await?;
        tx.commit().await.map_err(db_error)?;
        let _ = refresh_duplicate_flags(&pool, join_id).await;
        return Ok(common::json_response(
            ntex::http::StatusCode::CREATED,
            &json!({
                "merchantId": merchant_id.to_string(),
                "joinRequestId": join_id.to_string(),
                "status": "DRAFT",
                "existingMerchant": true,
                "invited": false,
            }),
        ));
    }

    let phone = body
        .get("contactPhone")
        .and_then(Value::as_str)
        .map(normalize_phone);
    let email = body
        .get("contactEmail")
        .and_then(Value::as_str)
        .map(normalize_email);
    if let Some(phone) = &phone {
        if sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM user_identities WHERE kind = 'PHONE' AND identifier_normalized = $1",
        )
        .bind(phone)
        .fetch_one(&pool)
        .await
        .map_err(db_error)?
            > 0
        {
            return Err(ApiError::new(
                409,
                "IDENTITY_ALREADY_REGISTERED",
                "The phone number is already linked to an account",
            ));
        }
    }
    if let Some(email) = &email {
        if sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM user_identities WHERE kind = 'EMAIL' AND identifier_normalized = $1",
        )
        .bind(email)
        .fetch_one(&pool)
        .await
        .map_err(db_error)?
            > 0
        {
            return Err(ApiError::new(
                409,
                "IDENTITY_ALREADY_REGISTERED",
                "The email address is already linked to an account",
            ));
        }
        if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM users WHERE email = $1")
            .bind(email)
            .fetch_one(&pool)
            .await
            .map_err(db_error)?
            > 0
        {
            return Err(ApiError::new(
                409,
                "IDENTITY_ALREADY_REGISTERED",
                "The email address is already linked to an account",
            ));
        }
    }
    let mut token_bytes = Vec::with_capacity(24);
    token_bytes.extend_from_slice(&Uuid::new_v4().into_bytes()[..16]);
    token_bytes.extend_from_slice(&Uuid::new_v4().into_bytes()[..8]);
    let invitation_token = b64url::encode(&token_bytes);
    let invitation_expires_at = now + Duration::days(7);
    let user_email = email.clone().unwrap_or_else(|| {
        format!(
            "{}@invited.payment-gateway.local",
            phone.clone().unwrap_or_default()
        )
    });
    let legal_name = required_text(&body, "legalName", 2, 200)?;
    let trade_name = required_text(&body, "tradeName", 2, 200)?;
    let country = body
        .get("country")
        .and_then(Value::as_str)
        .map_or_else(|| "LY".to_owned(), |value| value.to_uppercase());

    let mut tx = pool.begin().await.map_err(db_error)?;
    let merchant_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO merchants (id, created_at, updated_at, legal_name, trade_name, country, business_category,
            registration_no, tax_id, contact_phone, contact_email, status, kyb_status, risk_tier,
            onboarding_channel, payout_bank_details_json, payout_account_hash)
         VALUES ($1, $2, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'PENDING', 'PENDING', $11::\"RiskTier\",
            'ADMIN_ASSISTED', $12::jsonb, $13)",
    )
    .bind(merchant_id)
    .bind(naive(now))
    .bind(&legal_name)
    .bind(&trade_name)
    .bind(&country)
    .bind(patch.business_category.as_deref())
    .bind(patch.registration_no.as_deref())
    .bind(patch.tax_id.as_deref())
    .bind(phone.as_deref())
    .bind(email.as_deref())
    .bind(&risk_tier)
    .bind(patch.payout.as_ref().map(|(value, _)| value.clone()))
    .bind(patch.payout.as_ref().and_then(|(_, hash)| hash.clone()))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    let user_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO users (id, created_at, updated_at, merchant_id, email, phone, role, authorities_map,
            is_maker, is_checker, mfa_required, status, invitation_token_hash, invitation_expires_at, invited_by)
         VALUES ($1, $2, $2, $3, $4, $5, 'MERCHANT_ADMIN', $6::jsonb, true, false, true, 'INVITED', $7, $8, $9)",
    )
    .bind(user_id)
    .bind(naive(now))
    .bind(merchant_id)
    .bind(&user_email)
    .bind(phone.as_deref())
    .bind(json!(["merchant:read", "merchant:write", "link:write", "payment:read"]))
    .bind(sha256_hex(invitation_token.as_bytes()))
    .bind(naive(invitation_expires_at))
    .bind(actor.id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    if let Some(phone) = &phone {
        sqlx::query(
            "INSERT INTO user_identities (id, created_at, updated_at, user_id, kind, identifier_normalized, is_primary)
             VALUES ($1, $2, $2, $3, 'PHONE', $4, true)",
        )
        .bind(pg_types::new_v7())
        .bind(naive(now))
        .bind(user_id)
        .bind(phone)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    }
    if let Some(email) = &email {
        sqlx::query(
            "INSERT INTO user_identities (id, created_at, updated_at, user_id, kind, identifier_normalized, is_primary)
             VALUES ($1, $2, $2, $3, 'EMAIL', $4, $5)",
        )
        .bind(pg_types::new_v7())
        .bind(naive(now))
        .bind(user_id)
        .bind(email)
        .bind(phone.is_none())
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    }
    let gl_account_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO gl_accounts (id, created_at, updated_at, account_type, owner_id, currency, shard_count)
         VALUES ($1, $2, $2, 'MERCHANT_WALLET', $3, 'LYD', 64)",
    )
    .bind(gl_account_id)
    .bind(naive(now))
    .bind(merchant_id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO wallets (id, created_at, updated_at, merchant_id, gl_account_id, currency, status)
         VALUES ($1, $2, $2, $3, $4, 'LYD', 'PENDING')",
    )
    .bind(pg_types::new_v7())
    .bind(naive(now))
    .bind(merchant_id)
    .bind(gl_account_id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    let join_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO join_requests (id, created_at, updated_at, merchant_id, submitted_by_user_id, status,
            onboarding_channel, sla_due_at, proposed_risk_tier, four_eyes_required, four_eyes_reasons, profile_json)
         VALUES ($1, $2, $2, $3, $4, 'DRAFT', 'ADMIN_ASSISTED', $5, $6::\"RiskTier\", false, '[]'::jsonb, $7::jsonb)",
    )
    .bind(join_id)
    .bind(naive(now))
    .bind(merchant_id)
    .bind(actor.id)
    .bind(naive(sla_due_at))
    .bind(&risk_tier)
    .bind(&profile_json)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &AuditActor {
            role: actor_role,
            ..actor.clone()
        },
        "JOIN_REQUEST_ADMIN_ASSISTED_CREATED",
        "JOIN_REQUEST",
        &join_id.to_string(),
        json!({}),
        json!({
            "merchantId": merchant_id.to_string(),
            "userId": user_id.to_string(),
            "existingMerchant": false,
            "onboardingChannel": "ADMIN_ASSISTED",
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let _ = refresh_duplicate_flags(&pool, join_id).await;
    Ok(common::json_response(
        ntex::http::StatusCode::CREATED,
        &json!({
            "merchantId": merchant_id.to_string(),
            "userId": user_id.to_string(),
            "joinRequestId": join_id.to_string(),
            "status": "DRAFT",
            "existingMerchant": false,
            "invited": true,
            "invitationToken": invitation_token,
            "invitationExpiresAt": iso_utc(invitation_expires_at),
        }),
    ))
}

/// `PATCH /join-requests/:id/profile` (`admin.ts:3038`).
async fn join_profile_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, join_profile_allowed_keys())?;
    validate_profile_body(&body)?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    if join.status != "DRAFT" && join.status != "INFO_REQUESTED" {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_NOT_EDITABLE",
            "The join request profile can no longer be edited",
        ));
    }
    let profile_json = build_profile_json(
        &body,
        &join.profile_json.clone().unwrap_or_else(|| json!({})),
    );
    let patch = merchant_patch(&body)?;
    let mut tx = pool.begin().await.map_err(db_error)?;
    if patch.legal_name.is_some()
        || patch.trade_name.is_some()
        || patch.country.is_some()
        || patch.business_category.is_some()
        || patch.registration_no.is_some()
        || patch.tax_id.is_some()
        || patch.contact_phone.is_some()
        || patch.contact_email.is_some()
        || patch.payout.is_some()
    {
        apply_merchant_patch(&mut tx, join.merchant_id, &patch).await?;
    }
    sqlx::query(
        "UPDATE join_requests SET profile_json = $2::jsonb, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&profile_json)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "JOIN_REQUEST_PROFILE_UPDATED",
        "JOIN_REQUEST",
        &id.to_string(),
        join.profile_json.clone().unwrap_or_else(|| json!({})),
        profile_json,
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let duplicate_flags = refresh_duplicate_flags(&pool, id).await?;
    let readiness = compute_readiness(&pool, id).await?;
    Ok(common::json_ok(&json!({
        "id": id.to_string(),
        "readiness": readiness,
        "duplicateFlags": duplicate_flags,
    })))
}

/// `POST /join-requests/:id/beneficial-owners` (`admin.ts:3077`).
async fn join_owner_create_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    let input = owner_input(&body)?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    if matches!(
        join.status.as_str(),
        "APPROVED" | "REJECTED" | "WITHDRAWN" | "EXPIRED"
    ) {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_NOT_EDITABLE",
            "The join request can no longer be edited",
        ));
    }
    let was_submitted = matches!(
        join.status.as_str(),
        "SUBMITTED" | "IN_REVIEW" | "PENDING_CHECKER"
    );
    let ciphertext = secret(&input.identity_number, "kyb-national-id", state)?;
    let hash = national_id_hash(Some(&input.identity_number));
    let now = now_utc();
    let owner_id = pg_types::new_v7();
    let mut tx = pool.begin().await.map_err(db_error)?;
    invalidate_pending_approval(
        &mut tx,
        id,
        &join.status,
        join.approval_request_id,
        "SUPERSEDED_BY_BENEFICIAL_OWNER_CHANGE",
    )
    .await?;
    sqlx::query(
        "INSERT INTO beneficial_owners (id, created_at, updated_at, merchant_id, full_name_ar, full_name_en,
            national_id_ciphertext, national_id_hash, date_of_birth, nationality, ownership_percent, role,
            pep_declared, active, valid_from)
         VALUES ($1, $2, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::\"BeneficialOwnerRole\", $12, true, $2)",
    )
    .bind(owner_id)
    .bind(naive(now))
    .bind(join.merchant_id)
    .bind(&input.full_name)
    .bind(input.full_name_en.as_deref())
    .bind(&ciphertext)
    .bind(hash.as_deref())
    .bind(input.date_of_birth)
    .bind(&input.nationality)
    .bind(input.ownership_percent)
    .bind(&input.role)
    .bind(input.pep_declared)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    if was_submitted {
        sqlx::query(
            "UPDATE join_requests SET status = 'IN_REVIEW', updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    }
    audit(
        &mut tx,
        state,
        &actor,
        "JOIN_REQUEST_BENEFICIAL_OWNER_ADDED",
        "JOIN_REQUEST",
        &id.to_string(),
        json!({}),
        json!({ "beneficialOwnerId": owner_id.to_string(), "ownershipPercent": input.ownership_percent.map(|value| value.to_string()) }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let duplicate_flags = refresh_duplicate_flags(&pool, id).await?;
    let screening = if was_submitted {
        refresh_join_screening(state, &pool, id).await?
    } else {
        json!({ "screeningResult": null, "screeningError": null })
    };
    let owner = owner_json(&pool, owner_id).await?;
    Ok(common::json_response(
        ntex::http::StatusCode::CREATED,
        &json!({ "owner": owner, "duplicateFlags": duplicate_flags, "screening": screening }),
    ))
}

/// `PATCH /join-requests/:id/beneficial-owners/:ownerId` (`admin.ts:3116`).
async fn join_owner_update_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 2)?;
    let owner_id = require_uuid(request, 0)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(
        &body,
        &[
            "fullName",
            "fullNameEn",
            "identityType",
            "identityNumber",
            "nationality",
            "dateOfBirth",
            "ownershipPercent",
            "role",
            "pepDeclared",
            "position",
        ],
    )?;
    if body.as_object().is_none_or(Map::is_empty) {
        return Err(ApiError::new(
            400,
            "BENEFICIAL_OWNER_UPDATE_REQUIRED",
            "At least one beneficial owner field is required",
        ));
    }
    let full_name = optional_text(&body, "fullName", 2, 160)?;
    let full_name_en = optional_text(&body, "fullNameEn", 2, 160)?;
    if body.get("identityType").is_some() {
        enum_field(&body, "identityType", &["NATIONAL_ID", "PASSPORT"], true)?;
    }
    let identity_number = optional_text(&body, "identityNumber", 4, 32)?;
    let nationality = optional_text(&body, "nationality", 2, 2)?.map(|value| value.to_uppercase());
    let date_of_birth = optional_text(&body, "dateOfBirth", 10, 10)?
        .map(|value| {
            parse_date(&value)
                .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "Invalid request data"))
        })
        .transpose()?;
    let ownership_percent = optional_text(&body, "ownershipPercent", 1, 6)?
        .map(|value| {
            Decimal::from_str_exact(&value)
                .map_err(|_| ApiError::new(400, "INVALID_BODY", "Invalid request data"))
        })
        .transpose()?;
    let role = enum_field(
        &body,
        "role",
        &["OWNER", "DIRECTOR", "SIGNATORY", "CONTROLLER"],
        false,
    )?;
    let pep_declared = optional_bool(&body, "pepDeclared")?;
    optional_text(&body, "position", 2, 80)?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    if matches!(
        join.status.as_str(),
        "APPROVED" | "REJECTED" | "WITHDRAWN" | "EXPIRED"
    ) {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_NOT_EDITABLE",
            "The join request can no longer be edited",
        ));
    }
    let owner = sqlx::query("SELECT id FROM beneficial_owners WHERE id = $1 AND merchant_id = $2")
        .bind(owner_id)
        .bind(join.merchant_id)
        .fetch_optional(&pool)
        .await
        .map_err(db_error)?
        .ok_or_else(|| {
            ApiError::new(
                404,
                "BENEFICIAL_OWNER_NOT_FOUND",
                "The beneficial owner does not exist",
            )
        })?;
    let _ = owner;
    let was_submitted = matches!(
        join.status.as_str(),
        "SUBMITTED" | "IN_REVIEW" | "PENDING_CHECKER"
    );
    let ciphertext = identity_number
        .as_deref()
        .map(|value| secret(value, "kyb-national-id", state))
        .transpose()?;
    let hash = identity_number
        .as_deref()
        .and_then(|value| national_id_hash(Some(value)));
    let mut tx = pool.begin().await.map_err(db_error)?;
    invalidate_pending_approval(
        &mut tx,
        id,
        &join.status,
        join.approval_request_id,
        "SUPERSEDED_BY_BENEFICIAL_OWNER_CHANGE",
    )
    .await?;
    sqlx::query(
        "UPDATE beneficial_owners SET
            full_name_ar = COALESCE($2, full_name_ar),
            full_name_en = COALESCE($3, full_name_en),
            national_id_ciphertext = COALESCE($4, national_id_ciphertext),
            national_id_hash = COALESCE($5, national_id_hash),
            nationality = COALESCE($6, nationality),
            date_of_birth = COALESCE($7, date_of_birth),
            ownership_percent = CASE WHEN $8 THEN $9 ELSE ownership_percent END,
            role = COALESCE($10::\"BeneficialOwnerRole\", role),
            pep_declared = COALESCE($11, pep_declared),
            updated_at = now()
         WHERE id = $1",
    )
    .bind(owner_id)
    .bind(full_name.as_deref())
    .bind(full_name_en.as_deref())
    .bind(ciphertext.as_deref())
    .bind(hash.as_deref())
    .bind(nationality.as_deref())
    .bind(date_of_birth)
    .bind(body.get("ownershipPercent").is_some())
    .bind(ownership_percent)
    .bind(role.as_deref())
    .bind(pep_declared)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    if was_submitted {
        sqlx::query(
            "UPDATE join_requests SET status = 'IN_REVIEW', updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    }
    audit(
        &mut tx,
        state,
        &actor,
        "JOIN_REQUEST_BENEFICIAL_OWNER_UPDATED",
        "JOIN_REQUEST",
        &id.to_string(),
        json!({ "beneficialOwnerId": owner_id.to_string() }),
        json!({ "beneficialOwnerId": owner_id.to_string() }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let duplicate_flags = refresh_duplicate_flags(&pool, id).await?;
    let screening = if was_submitted {
        refresh_join_screening(state, &pool, id).await?
    } else {
        json!({ "screeningResult": null, "screeningError": null })
    };
    let owner = owner_json(&pool, owner_id).await?;
    Ok(common::json_ok(&json!({
        "owner": owner,
        "duplicateFlags": duplicate_flags,
        "screening": screening,
    })))
}

/// `DELETE /join-requests/:id/beneficial-owners/:ownerId` (`admin.ts:3181`).
async fn join_owner_delete_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _ = payload;
    let id = require_uuid(request, 2)?;
    let owner_id = require_uuid(request, 0)?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    if matches!(
        join.status.as_str(),
        "APPROVED" | "REJECTED" | "WITHDRAWN" | "EXPIRED"
    ) {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_NOT_EDITABLE",
            "The join request can no longer be edited",
        ));
    }
    let owner = sqlx::query(
        "SELECT id FROM beneficial_owners WHERE id = $1 AND merchant_id = $2 AND active = true",
    )
    .bind(owner_id)
    .bind(join.merchant_id)
    .fetch_optional(&pool)
    .await
    .map_err(db_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "BENEFICIAL_OWNER_NOT_FOUND",
            "The beneficial owner does not exist",
        )
    })?;
    let _ = owner;
    let was_submitted = matches!(
        join.status.as_str(),
        "SUBMITTED" | "IN_REVIEW" | "PENDING_CHECKER"
    );
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    invalidate_pending_approval(
        &mut tx,
        id,
        &join.status,
        join.approval_request_id,
        "SUPERSEDED_BY_BENEFICIAL_OWNER_CHANGE",
    )
    .await?;
    sqlx::query(
        "UPDATE beneficial_owners SET active = false, valid_to = $2, updated_at = $2 WHERE id = $1",
    )
    .bind(owner_id)
    .bind(naive(now))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    if was_submitted {
        sqlx::query(
            "UPDATE join_requests SET status = 'IN_REVIEW', updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    }
    audit(
        &mut tx,
        state,
        &actor,
        "JOIN_REQUEST_BENEFICIAL_OWNER_REMOVED",
        "JOIN_REQUEST",
        &id.to_string(),
        json!({ "beneficialOwnerId": owner_id.to_string() }),
        json!({ "beneficialOwnerId": owner_id.to_string(), "active": false }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let duplicate_flags = refresh_duplicate_flags(&pool, id).await?;
    let screening = if was_submitted {
        refresh_join_screening(state, &pool, id).await?
    } else {
        json!({ "screeningResult": null, "screeningError": null })
    };
    Ok(common::json_ok(&json!({
        "id": owner_id.to_string(),
        "active": false,
        "duplicateFlags": duplicate_flags,
        "screening": screening,
    })))
}

// ---------------------------------------------------------------- onboarding screening (pg-guard)

/// A beneficial owner row read for screening plus the four-eyes inputs.
struct ScreeningOwner {
    facts: pg_guard::screening::BeneficialOwnerFacts,
    ciphertext: String,
    ownership_percent: Option<Decimal>,
    pep_declared: bool,
}

async fn screening_owners(
    tx: &mut Transaction<'_, Postgres>,
    merchant_id: Uuid,
) -> Result<Vec<ScreeningOwner>, ApiError> {
    let rows = sqlx::query(
        "SELECT id, full_name_ar, full_name_en, date_of_birth, nationality, active,
                screening_status::text AS screening_status, national_id_ciphertext,
                ownership_percent, pep_declared
         FROM beneficial_owners WHERE merchant_id = $1 AND active = true ORDER BY created_at ASC",
    )
    .bind(merchant_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    rows.iter()
        .map(|row| {
            Ok(ScreeningOwner {
                facts: pg_guard::screening::BeneficialOwnerFacts {
                    id: uuid_of(row, "id")?,
                    full_name_ar: text_of(row, "full_name_ar")?,
                    full_name_en: opt_text(row, "full_name_en")?,
                    date_of_birth: opt_date(row, "date_of_birth")?,
                    nationality: opt_text(row, "nationality")?,
                    active: bool_of(row, "active")?,
                    screening_status: text_of(row, "screening_status")?,
                },
                ciphertext: text_of(row, "national_id_ciphertext")?,
                ownership_percent: opt_decimal(row, "ownership_percent")?,
                pep_declared: bool_of(row, "pep_declared")?,
            })
        })
        .collect()
}

async fn read_watchlist_setting(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<Option<Value>, ApiError> {
    let row = sqlx::query(
        "SELECT value_json FROM platform_settings WHERE key = 'screening.watchlist' ORDER BY version DESC LIMIT 1",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    row.map(|row| json_of(&row, "value_json")).transpose()
}

/// The outcome of `runOnboardingScreening` in this module.
#[derive(Debug, Clone)]
pub struct OnboardingScreeningOutcome {
    pub screening_id: Option<Uuid>,
    pub result: String,
    pub blocked: bool,
    pub screening_unavailable: bool,
    pub aml_case_id: Option<Uuid>,
    pub join_request_status: String,
    pub list_types: Vec<String>,
}

/// `runOnboardingScreening` + `submitOnboarding` through `pg-guard`.
async fn run_onboarding_screening(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    merchant_id: Uuid,
    join_request_id: Uuid,
    now: DateTime<Utc>,
) -> Result<OnboardingScreeningOutcome, ApiError> {
    let merchant = sqlx::query(
        "SELECT id, legal_name, trade_name, registration_no, tax_id FROM merchants WHERE id = $1",
    )
    .bind(merchant_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(|| ApiError::new(404, "MERCHANT_NOT_FOUND", "The merchant does not exist"))?;
    let facts = pg_guard::screening::MerchantScreeningFacts {
        id: uuid_of(&merchant, "id")?,
        legal_name: text_of(&merchant, "legal_name")?,
        trade_name: opt_text(&merchant, "trade_name")?,
        tax_id: opt_text(&merchant, "tax_id")?,
        registration_no: opt_text(&merchant, "registration_no")?,
    };
    let owners = screening_owners(tx, merchant_id).await?;
    let vault = vault(state)?;
    let mut decrypted: BTreeMap<Uuid, String> = BTreeMap::new();
    for owner in &owners {
        if let Ok(value) = vault.decrypt_secret(&owner.ciphertext) {
            let value = value.trim().to_owned();
            if !value.is_empty() {
                decrypted.insert(owner.facts.id, value);
            }
        }
    }
    let mut provider = pg_guard::screening::InternalWatchlistProvider::default();
    if let Some(setting) = read_watchlist_setting(tx).await? {
        let _ = pg_guard::screening::publish_watchlist(&mut provider, &setting);
    }
    let owner_facts: Vec<pg_guard::screening::BeneficialOwnerFacts> =
        owners.iter().map(|owner| owner.facts.clone()).collect();
    let service = pg_guard::merchant_screening::MerchantScreeningService::new(&provider);
    let outcome = service
        .submit_onboarding(
            tx,
            &pg_guard::merchant_screening::OnboardingInput {
                merchant: &facts,
                join_request_id,
                owners: &owner_facts,
                decrypted_owner_identifiers: &decrypted,
            },
            naive(now),
        )
        .await
        .map_err(guard_error)?;
    let mut list_types: Vec<String> = Vec::new();
    for matched in outcome
        .report
        .confirmed_matches
        .iter()
        .chain(outcome.report.potential_matches.iter())
    {
        let value = matched.list_type.as_str().to_owned();
        if !list_types.contains(&value) {
            list_types.push(value);
        }
    }
    Ok(OnboardingScreeningOutcome {
        screening_id: outcome.screening_id,
        result: outcome.result.as_str().to_owned(),
        blocked: outcome.blocked,
        screening_unavailable: outcome.screening_unavailable,
        aml_case_id: outcome.aml_case_id,
        join_request_status: outcome.join_request_status,
        list_types,
    })
}

/// `refreshJoinScreening` (`admin.ts:2514`).
async fn refresh_join_screening(
    state: &AppState,
    pool: &PgPool,
    join_request_id: Uuid,
) -> Result<Value, ApiError> {
    let join = fetch_join(pool, join_request_id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    let outcome = match run_onboarding_screening(
        state,
        &mut tx,
        join.merchant_id,
        join_request_id,
        now,
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(_) => {
            sqlx::query(
                "UPDATE join_requests SET last_screened_at = $2, updated_at = now() WHERE id = $1",
            )
            .bind(join_request_id)
            .bind(naive(now))
            .execute(pool)
            .await
            .map_err(db_error)?;
            return Ok(json!({ "screeningResult": "ERROR", "screeningError": "Screening failed" }));
        }
    };
    let four_eyes = four_eyes_for_submission(state, &mut tx, &join, &outcome, now).await?;
    sqlx::query(
        "UPDATE join_requests SET screening_id = $2, last_screened_at = $3, four_eyes_required = $4,
            four_eyes_reasons = $5::jsonb, updated_at = now() WHERE id = $1",
    )
    .bind(join_request_id)
    .bind(outcome.screening_id)
    .bind(naive(now))
    .bind(four_eyes.required)
    .bind(Value::Array(four_eyes.reasons.iter().cloned().map(Value::String).collect()))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(json!({ "screeningResult": outcome.result, "screeningError": Value::Null }))
}

/// `resolveFourEyesForSubmission` (`merchant.ts:589`).
async fn four_eyes_for_submission(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    join: &JoinSnapshot,
    outcome: &OnboardingScreeningOutcome,
    _now: DateTime<Utc>,
) -> Result<FourEyesDecision, ApiError> {
    // One statement for the four-eyes keys and the volume threshold.
    let settings = read_settings(
        &state.pools.main,
        &[
            "join_request.four_eyes_policy",
            "OD-2",
            "join_request.volume_threshold",
        ],
    )
    .await?;
    let four_eyes_values: Vec<Value> = ["join_request.four_eyes_policy", "OD-2"]
        .iter()
        .filter_map(|key| settings.get(*key).cloned())
        .collect();
    let setting = resolve_four_eyes_setting(&four_eyes_values);
    let volume_threshold =
        volume_threshold_from_setting(settings.get("join_request.volume_threshold"));
    let merchant = sqlx::query(
        "SELECT risk_tier::text AS risk_tier, business_category, payout_bank_details_json, legal_name, trade_name
         FROM merchants WHERE id = $1",
    )
    .bind(join.merchant_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    let prior_rejection: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM join_requests WHERE merchant_id = $1 AND status = 'REJECTED'",
    )
    .bind(join.merchant_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    let owners = screening_owners(tx, join.merchant_id).await?;
    let original =
        sqlx::query("SELECT profile_json, duplicate_flags_json FROM join_requests WHERE id = $1")
            .bind(join.id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_error)?;
    let profile = original
        .as_ref()
        .and_then(|row| opt_json(row, "profile_json").ok().flatten())
        .unwrap_or(Value::Null);
    let duplicate_flags = original
        .as_ref()
        .and_then(|row| opt_json(row, "duplicate_flags_json").ok().flatten())
        .unwrap_or(Value::Null);
    let expected_volume = profile
        .get("expectedMonthlyVolume")
        .and_then(Value::as_str)
        .and_then(|value| value.parse::<Decimal>().ok());
    let payout_details = opt_json(&merchant, "payout_bank_details_json")?;
    let subject = FourEyesSubject {
        risk_tier: opt_text(&merchant, "risk_tier")?,
        screening_result: Some(outcome.result.clone()),
        screening_list_types: outcome.list_types.clone(),
        owners: owners
            .iter()
            .map(|owner| FourEyesOwner {
                ownership_percent: owner.ownership_percent,
                pep_declared: owner.pep_declared,
                screening_status: owner.facts.screening_status.clone(),
            })
            .collect(),
        business_category: opt_text(&merchant, "business_category")?,
        previously_rejected: prior_rejection > 0,
        expected_monthly_volume: expected_volume,
        volume_threshold,
        payout_owner_mismatch: payout_owner_mismatch(
            payout_details.as_ref(),
            opt_text(&merchant, "legal_name")?.as_deref(),
            opt_text(&merchant, "trade_name")?.as_deref(),
        ),
        duplicate_or_related: duplicate_flags
            .as_array()
            .is_some_and(|items| !items.is_empty()),
    };
    Ok(compute_four_eyes_decision(&subject, &setting))
}

/// `POST /join-requests/:id/submit` (`admin.ts:3468`).
async fn join_submit_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _ = payload;
    let id = require_uuid(request, 1)?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    if join.status != "DRAFT" && join.status != "INFO_REQUESTED" {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_NOT_SUBMITTABLE",
            "The join request is not in a submittable state",
        ));
    }
    let owners_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM beneficial_owners WHERE merchant_id = $1 AND active = true",
    )
    .bind(join.merchant_id)
    .fetch_one(&pool)
    .await
    .map_err(db_error)?;
    if join.merchant.legal_name.is_empty() || join.merchant.trade_name.is_empty() {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_PROFILE_INCOMPLETE",
            "The merchant legal and trade names are required",
        ));
    }
    if join.merchant.contact_phone.is_none() && join.merchant.contact_email.is_none() {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_PROFILE_INCOMPLETE",
            "A merchant phone or email is required",
        ));
    }
    if join.merchant.payout_bank_details_json.is_none() {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_PAYOUT_BANK_REQUIRED",
            "Payout bank details are required",
        ));
    }
    let payout_hash = join
        .merchant
        .payout_account_hash
        .clone()
        .or_else(|| payout_account_hash(join.merchant.payout_bank_details_json.as_ref()));
    let Some(payout_hash) = payout_hash else {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_PAYOUT_HASH_REQUIRED",
            "The payout bank details must include a bank and an account number or IBAN",
        ));
    };
    if join.merchant.payout_account_hash.is_none() {
        sqlx::query(
            "UPDATE merchants SET payout_account_hash = $2, updated_at = now() WHERE id = $1",
        )
        .bind(join.merchant_id)
        .bind(&payout_hash)
        .execute(&pool)
        .await
        .map_err(db_error)?;
    }
    if owners_count == 0 {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_OWNER_REQUIRED",
            "At least one beneficial owner is required",
        ));
    }
    let documents_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM kyb_documents WHERE join_request_id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .map_err(db_error)?;
    if documents_count == 0 {
        return Err(ApiError::new(
            409,
            "KIB_DOCUMENTS_REQUIRED",
            "At least one KYB document is required before submission",
        ));
    }

    let now = now_utc();
    let mut screening_tx = pool.begin().await.map_err(db_error)?;
    let outcome =
        run_onboarding_screening(state, &mut screening_tx, join.merchant_id, id, now).await?;
    let four_eyes =
        four_eyes_for_submission(state, &mut screening_tx, &join, &outcome, now).await?;
    screening_tx.commit().await.map_err(db_error)?;
    if outcome.result == "ERROR" {
        return Err(ApiError::new(
            503,
            "SCREENING_UNAVAILABLE",
            "The AML screening provider is unavailable",
        )
        .with_details(json!({ "screeningId": outcome.screening_id.map(|id| id.to_string()) })));
    }
    if outcome.blocked {
        return Err(ApiError::new(
            403,
            "AML_CONFIRMED_MATCH",
            "The onboarding screening produced a confirmed watch list match",
        )
        .with_details(json!({
            "screeningId": outcome.screening_id.map(|id| id.to_string()),
            "amlCaseId": outcome.aml_case_id.map(|id| id.to_string()),
        })));
    }
    let remaining_seconds = join
        .sla_remaining_seconds
        .map(i64::from)
        .unwrap_or_else(|| seconds_between(now, join.sla_due_at));
    let sla_due_at = if join.sla_paused_at.is_some() {
        now + Duration::seconds(remaining_seconds)
    } else {
        join.sla_due_at
    };
    let duplicate_flags = refresh_duplicate_flags(&pool, id).await?;
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query(
        "UPDATE join_requests SET status = $2::\"JoinRequestStatus\", submitted_at = $3, screening_id = $4,
            last_screened_at = $3, four_eyes_required = $5, four_eyes_reasons = $6::jsonb,
            duplicate_flags_json = $7::jsonb, sla_paused_at = NULL, sla_remaining_seconds = NULL,
            sla_due_at = $8, info_request_json = NULL, updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(&outcome.join_request_status)
    .bind(naive(now))
    .bind(outcome.screening_id)
    .bind(four_eyes.required)
    .bind(Value::Array(four_eyes.reasons.iter().cloned().map(Value::String).collect()))
    .bind(Value::Array(duplicate_flags.clone()))
    .bind(naive(sla_due_at))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "JOIN_REQUEST_ADMIN_ASSISTED_SUBMITTED",
        "JOIN_REQUEST",
        &id.to_string(),
        json!({ "status": join.status }),
        json!({
            "status": outcome.join_request_status.clone(),
            "screeningId": outcome.screening_id.map(|id| id.to_string()),
            "fourEyesRequired": four_eyes.required,
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let readiness = compute_readiness(&pool, id).await?;
    Ok(common::json_ok(&json!({
        "id": id.to_string(),
        "status": outcome.join_request_status,
        "screeningResult": outcome.result,
        "fourEyesRequired": four_eyes.required,
        "fourEyesReasons": four_eyes.reasons,
        "readiness": readiness,
    })))
}

/// `POST /join-requests/:id/withdraw` (`admin.ts:3578`).
async fn join_withdraw_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["reason", "checklist"])?;
    let reason = optional_text(&body, "reason", 3, 500)?
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let checklist: Vec<String> = string_array(&body, "checklist", 10)?
        .into_iter()
        .filter(|entry| {
            matches!(
                entry.as_str(),
                "REQUEST_SCOPE_VERIFIED" | "APPROVAL_CANCEL_UNDERSTOOD" | "AUTHORITY_CONFIRMED"
            )
        })
        .collect();
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    if matches!(
        join.status.as_str(),
        "APPROVED" | "REJECTED" | "WITHDRAWN" | "EXPIRED"
    ) {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_NOT_WITHDRAWABLE",
            "The join request is no longer open",
        ));
    }
    let withdrawal_reason = reason
        .clone()
        .unwrap_or_else(|| "SUPERSEDED_BY_WITHDRAWAL".to_owned());
    let mut tx = pool.begin().await.map_err(db_error)?;
    invalidate_pending_approval(
        &mut tx,
        id,
        &join.status,
        join.approval_request_id,
        &withdrawal_reason,
    )
    .await?;
    sqlx::query(
        "UPDATE join_requests SET status = 'WITHDRAWN', approval_request_id = NULL, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "JOIN_REQUEST_WITHDRAWN",
        "JOIN_REQUEST",
        &id.to_string(),
        json!({ "status": join.status }),
        json!({ "status": "WITHDRAWN", "reason": reason, "checklist": checklist }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_ok(
        &json!({ "id": id.to_string(), "status": "WITHDRAWN" }),
    ))
}

/// `PATCH /join-requests/:id/checklist` (`admin.ts:3624`).
async fn join_checklist_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["items"])?;
    let Some(items) = body.get("items").and_then(Value::as_object) else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    let mut updates: BTreeMap<String, bool> = BTreeMap::new();
    for (key, value) in items {
        let Some(value) = value.as_bool() else {
            return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
        };
        updates.insert(key.clone(), value);
    }
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    if join.status != "SUBMITTED" && join.status != "IN_REVIEW" {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_CHECKLIST_LOCKED",
            "The review checklist can no longer be edited",
        ));
    }
    let unknown: Vec<String> = updates
        .keys()
        .filter(|key| !JOIN_REQUEST_CHECKLIST_KEYS.contains(&key.as_str()))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        return Err(ApiError::new(
            400,
            "CHECKLIST_ITEM_UNKNOWN",
            "The review checklist contains unknown items",
        )
        .with_details(json!({ "unknownKeys": unknown })));
    }
    let mut checklist = join
        .review_checklist_json
        .clone()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    for (key, value) in updates {
        checklist.insert(key, Value::Bool(value));
    }
    let checklist_value = Value::Object(checklist.clone());
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query("UPDATE join_requests SET review_checklist_json = $2::jsonb, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(&checklist_value)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "JOIN_REQUEST_CHECKLIST_UPDATED",
        "JOIN_REQUEST",
        &id.to_string(),
        join.review_checklist_json
            .clone()
            .unwrap_or_else(|| json!({})),
        checklist_value,
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let readiness = compute_readiness(&pool, id).await?;
    Ok(common::json_ok(&json!({
        "id": id.to_string(),
        "checklist": checklist,
        "readiness": readiness,
    })))
}

/// `POST /join-requests/:id/screening/retry` (`admin.ts:3667`).
async fn join_screening_retry_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _ = payload;
    let id = require_uuid(request, 1)?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    if !matches!(
        join.status.as_str(),
        "SUBMITTED" | "IN_REVIEW" | "INFO_REQUESTED"
    ) {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_SCREENING_LOCKED",
            "Screening cannot be retried in this state",
        ));
    }
    let screening = refresh_join_screening(state, &pool, id).await?;
    if screening.get("screeningResult").and_then(Value::as_str) == Some("ERROR") {
        return Err(ApiError::new(
            503,
            "SCREENING_UNAVAILABLE",
            "The AML screening provider is unavailable",
        )
        .with_details(
            json!({ "reason": screening.get("screeningError").cloned().unwrap_or(Value::Null) }),
        ));
    }
    let duplicate_flags = refresh_duplicate_flags(&pool, id).await?;
    audit_pool(
        &pool,
        state,
        &actor,
        "JOIN_REQUEST_SCREENING_RETRIED",
        "JOIN_REQUEST",
        &id.to_string(),
        json!({}),
        json!({ "screeningResult": screening.get("screeningResult").cloned().unwrap_or(Value::Null) }),
    )
    .await?;
    let readiness = compute_readiness(&pool, id).await?;
    Ok(common::json_ok(&json!({
        "id": id.to_string(),
        "screeningResult": screening.get("screeningResult").cloned().unwrap_or(Value::Null),
        "duplicateFlags": duplicate_flags,
        "readiness": readiness,
    })))
}

/// `POST /join-requests/:id/assign` (`admin.ts:3700`).
async fn join_assign_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["reviewerId", "dueAt", "note"])?;
    let reviewer = required_text(&body, "reviewerId", 1, 64)?;
    let reviewer_id = Uuid::parse_str(&reviewer)
        .map_err(|_| ApiError::new(400, "INVALID_BODY", "Invalid request data"))?;
    let due_at = optional_instant(&body, "dueAt")?;
    let note = optional_text(&body, "note", 0, 1000)?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    let mut tx = pool.begin().await.map_err(db_error)?;
    let row = sqlx::query(
        "UPDATE join_requests
            SET assigned_reviewer_id = $2, status = 'IN_REVIEW',
                sla_due_at = COALESCE($3, sla_due_at), updated_at = now()
          WHERE id = $1
          RETURNING id, status::text AS status, assigned_reviewer_id, sla_due_at",
    )
    .bind(id)
    .bind(reviewer_id)
    .bind(due_at.map(naive))
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "JOIN_REQUEST_ASSIGNED",
        "JOIN_REQUEST",
        &id.to_string(),
        json!({ "status": join.status }),
        json!({
            "status": "IN_REVIEW",
            "assignedReviewerId": reviewer_id.to_string(),
            "slaDueAt": ts(due_at),
            "note": note,
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_ok(&json!({
        "id": uuid_of(&row, "id")?.to_string(),
        "status": text_of(&row, "status")?,
        "assignedReviewerId": opt_uuid(&row, "assigned_reviewer_id")?.map(|value| value.to_string()),
        "slaDueAt": ts(opt_naive(&row, "sla_due_at")?.map(naive_utc)),
    })))
}

/// `POST /join-requests/:id/request-info` (`admin.ts:3715`).
async fn join_request_info_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["items", "dueAt"])?;
    let Some(items) = body.get("items").and_then(Value::as_array) else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    if items.is_empty() {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    }
    let mut mapped = Vec::with_capacity(items.len());
    for item in items {
        reject_unknown_keys(item, &["field", "message"])?;
        let field = required_text(item, "field", 0, 80)?;
        let message = required_text(item, "message", 0, 500)?;
        mapped.push(json!({ "field": field, "message": message }));
    }
    let due_at = optional_instant(&body, "dueAt")?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    let now = now_utc();
    let remaining = join
        .sla_remaining_seconds
        .map(i64::from)
        .unwrap_or_else(|| seconds_between(now, join.sla_due_at));
    let paused_at = join.sla_paused_at.unwrap_or(now);
    let row = sqlx::query(
        "UPDATE join_requests SET status = 'INFO_REQUESTED', info_request_json = $2::jsonb,
            sla_paused_at = $3, sla_remaining_seconds = $4,
            sla_due_at = COALESCE($5, sla_due_at), updated_at = now()
         WHERE id = $1 RETURNING id, status::text AS status, sla_paused_at, sla_due_at",
    )
    .bind(id)
    .bind(Value::Array(mapped))
    .bind(naive(paused_at))
    .bind(i32::try_from(remaining).unwrap_or(i32::MAX))
    .bind(due_at.map(naive))
    .fetch_one(&pool)
    .await
    .map_err(db_error)?;
    let mut tx = pool.begin().await.map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "JOIN_REQUEST_INFO_REQUESTED",
        "JOIN_REQUEST",
        &id.to_string(),
        json!({ "status": join.status }),
        json!({
            "status": "INFO_REQUESTED",
            "items": items.len(),
            "dueAt": ts(due_at),
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_ok(&json!({
        "id": uuid_of(&row, "id")?.to_string(),
        "status": text_of(&row, "status")?,
        "slaPausedAt": ts(opt_naive(&row, "sla_paused_at")?.map(naive_utc)),
        "slaDueAt": ts(opt_naive(&row, "sla_due_at")?.map(naive_utc)),
    })))
}

/// `activateApprovedJoinRequest` (`GovernanceExecution.ts:654`).
async fn activate_join_request(
    tx: &mut Transaction<'_, Postgres>,
    state: &AppState,
    actor: &AuditActor,
    join: &JoinSnapshot,
    risk_tier: &str,
    reason_code: Option<&str>,
    notes: Option<&str>,
    approval_request_id: Option<Uuid>,
) -> Result<(), ApiError> {
    let now = now_utc();
    if join.status == "APPROVED" && join.merchant.status == "ACTIVE" {
        return Ok(());
    }
    let policy = read_kyb_refresh_policy(&state.pools.main).await?;
    let next_review = next_kyb_review_at(Some(risk_tier), now, policy);
    sqlx::query(
        "UPDATE join_requests SET status = 'APPROVED', decision = 'APPROVED', decision_reason_code = $2,
            decision_notes = $3, proposed_risk_tier = $4::\"RiskTier\", updated_at = now() WHERE id = $1",
    )
    .bind(join.id)
    .bind(reason_code)
    .bind(notes)
    .bind(risk_tier)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "UPDATE merchants SET status = 'ACTIVE', kyb_status = 'VERIFIED', risk_tier = $2::\"RiskTier\",
            activated_at = $3, next_kyb_review_at = $4, version = version + 1, updated_at = now() WHERE id = $1",
    )
    .bind(join.merchant_id)
    .bind(risk_tier)
    .bind(naive(now))
    .bind(naive(next_review))
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    let wallet_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM wallets WHERE merchant_id = $1")
            .bind(join.merchant_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?;
    if wallet_count == 0 {
        let gl_account_id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO gl_accounts (id, created_at, updated_at, account_type, owner_id, currency, shard_count)
             VALUES ($1, $2, $2, 'MERCHANT_WALLET', $3, 'LYD', 64)",
        )
        .bind(gl_account_id)
        .bind(naive(now))
        .bind(join.merchant_id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "INSERT INTO wallets (id, created_at, updated_at, merchant_id, gl_account_id, currency, status)
             VALUES ($1, $2, $2, $3, $4, 'LYD', 'PENDING')",
        )
        .bind(pg_types::new_v7())
        .bind(naive(now))
        .bind(join.merchant_id)
        .bind(gl_account_id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    }
    sqlx::query("UPDATE wallets SET status = 'ACTIVE', updated_at = now() WHERE merchant_id = $1")
        .bind(join.merchant_id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    sqlx::query(
        "UPDATE applications SET status = 'ACTIVE', updated_at = now() WHERE merchant_id = $1 AND status = 'PENDING'",
    )
    .bind(join.merchant_id)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    write_audit_with_approval_on(
        tx,
        actor,
        state.pools.audit.is_some(),
        "JOIN_REQUEST_APPROVED",
        "JOIN_REQUEST",
        &join.id.to_string(),
        json!({ "status": join.status, "merchantStatus": join.merchant.status }),
        json!({
            "status": "APPROVED",
            "merchantId": join.merchant_id.to_string(),
            "merchantStatus": "ACTIVE",
            "kybStatus": "VERIFIED",
            "riskTier": risk_tier,
            "activatedAt": iso_utc(now),
        }),
        approval_request_id,
    )
    .await?;
    Ok(())
}

/// `resolveFourEyesForDecision` (`merchant.ts:679`).
async fn four_eyes_for_decision(
    pool: &PgPool,
    join: &JoinSnapshot,
    proposed_risk_tier: Option<&str>,
) -> Result<FourEyesDecision, ApiError> {
    let setting = read_four_eyes_setting(pool).await?;
    Ok(apply_four_eyes_for_decision(
        join.four_eyes_required,
        &join.four_eyes_reasons,
        &setting,
        proposed_risk_tier,
    ))
}

/// `POST /join-requests/:id/decide` (`admin.ts:3760`).
async fn join_decide_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(
        &body,
        &[
            "decision",
            "reasonCode",
            "notes",
            "proposedRiskTier",
            "checklist",
            "baseVersion",
            "checkerUserId",
        ],
    )?;
    let decision = enum_field(&body, "decision", &["APPROVED", "REJECTED"], true)?
        .unwrap_or_else(|| "REJECTED".to_owned());
    let reason_code = optional_text(&body, "reasonCode", 0, 64)?;
    let notes = optional_text(&body, "notes", 0, 4000)?;
    let proposed_risk_tier = enum_field(
        &body,
        "proposedRiskTier",
        &["LOW", "STANDARD", "HIGH"],
        false,
    )?;
    let checklist: Vec<String> = string_array(&body, "checklist", 10)?
        .into_iter()
        .filter(|entry| JOIN_REQUEST_CHECKLIST_KEYS.contains(&entry.as_str()))
        .collect();
    let base_version = match body.get("baseVersion") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(
            number
                .as_i64()
                .filter(|value| *value >= 1)
                .and_then(|value| i32::try_from(value).ok())
                .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "Invalid request data"))?,
        ),
        Some(_) => {
            return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
        }
    };
    let checker_user_id = optional_text(&body, "checkerUserId", 0, 64)?;
    if decision == "REJECTED"
        && (reason_code.as_deref().unwrap_or_default().is_empty()
            || notes.as_deref().unwrap_or_default().trim().is_empty())
    {
        return Err(ApiError::new(
            400,
            "JOIN_REQUEST_REJECTION_REASON_REQUIRED",
            "A rejection needs a reason code and a written note",
        ));
    }
    let actor = actor(request, principal)?;
    if let Some(checker) = &checker_user_id {
        if checker != &actor.id.to_string() {
            return Err(ApiError::new(
                403,
                "JOIN_REQUEST_CHECKER_MISMATCH",
                "checkerUserId must match the authenticated checker",
            )
            .with_details(json!({ "checkerUserId": checker })));
        }
    }
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    if join.status == "PENDING_CHECKER" {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_AWAITING_CHECKER",
            "The join request is awaiting four-eyes review in the approvals queue",
        ));
    }
    if !matches!(
        join.status.as_str(),
        "IN_REVIEW" | "INFO_REQUESTED" | "SUBMITTED"
    ) {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_NOT_DECIDABLE",
            "The join request is not in a decidable state",
        ));
    }
    if join.onboarding_channel == "ADMIN_ASSISTED" && join.submitted_by_user_id == actor.id {
        return Err(ApiError::new(
            403,
            "JOIN_REQUEST_MAKER_CANNOT_DECIDE",
            "The operator who prepared an admin-assisted onboarding cannot decide it",
        ));
    }
    if decision == "APPROVED" {
        let missing = missing_join_request_checklist_items(
            &join
                .review_checklist_json
                .clone()
                .unwrap_or_else(|| json!({})),
        );
        if !missing.is_empty() {
            return Err(ApiError::new(
                409,
                "JOIN_REQUEST_CHECKLIST_INCOMPLETE",
                "The review checklist must be completed before approval",
            )
            .with_details(json!({ "missingChecklistItems": missing })));
        }
        let readiness = compute_readiness(&pool, id).await?;
        if readiness.get("ready").and_then(Value::as_bool) != Some(true) {
            return Err(ApiError::new(
                409,
                "JOIN_REQUEST_NOT_READY",
                "The join request is not ready for approval",
            )
            .with_details(json!({
                "blockers": readiness.get("blockers").cloned().unwrap_or_else(|| json!([])),
            })));
        }
        let blocking = sqlx::query(
            "SELECT id, severity::text AS severity FROM aml_cases
             WHERE subject_type = 'MERCHANT' AND subject_id = $1
               AND status::text IN ('OPEN','IN_REVIEW','PENDING_CHECKER','FROZEN','ESCALATED_STR')
               AND trigger_reason LIKE 'SCREENING_CONFIRMED_MATCH%'
             ORDER BY created_at ASC LIMIT 1",
        )
        .bind(join.merchant_id.to_string())
        .fetch_optional(&pool)
        .await
        .map_err(db_error)?;
        if let Some(blocking) = blocking {
            return Err(ApiError::new(
                409,
                "AML_CONFIRMED_MATCH",
                "The merchant has an open confirmed watch list match and cannot be activated",
            )
            .with_details(json!({
                "amlCaseId": uuid_of(&blocking, "id")?.to_string(),
                "severity": text_of(&blocking, "severity")?,
            })));
        }
    }

    let four_eyes = if decision == "APPROVED" {
        four_eyes_for_decision(&pool, &join, proposed_risk_tier.as_deref()).await?
    } else {
        FourEyesDecision {
            policy: FourEyesPolicy::RiskBased,
            required: join.four_eyes_required,
            reasons: Vec::new(),
        }
    };

    if four_eyes.required {
        let now = now_utc();
        let mut tx = pool.begin().await.map_err(db_error)?;
        let approval_id = create_approval_on(
            &mut tx,
            actor.id,
            ApprovalSubjectType::JoinRequest.as_str(),
            &join.id.to_string(),
            json!({
                "decision": decision.clone(),
                "reasonCode": reason_code.clone(),
                "notes": notes.clone(),
                "proposedRiskTier": proposed_risk_tier.clone(),
                "checklist": checklist.clone(),
                "baseVersion": base_version,
                "checkerUserId": checker_user_id.clone(),
                "fourEyesReasons": four_eyes.reasons.iter().map(|value| json!(value)).collect::<Vec<_>>(),
            }),
            None,
            "STANDARD",
            None,
            Some(now + Duration::days(3)),
            "PENDING_REVIEW",
        )
        .await?;
        sqlx::query(
            "UPDATE join_requests SET status = 'PENDING_CHECKER', approval_request_id = $2, updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(approval_id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        write_audit_with_approval_on(
            &mut tx,
            &actor,
            state.pools.audit.is_some(),
            if decision == "APPROVED" {
                "JOIN_REQUEST_APPROVAL_PROPOSED"
            } else {
                "JOIN_REQUEST_REJECTION_PROPOSED"
            },
            "JOIN_REQUEST",
            &id.to_string(),
            json!({ "status": join.status }),
            json!({
                "status": "PENDING_CHECKER",
                "decision": decision,
                "approvalRequestId": approval_id.to_string(),
                "baseVersion": base_version,
                "checkerUserId": checker_user_id,
                "checklist": checklist,
            }),
            Some(approval_id),
        )
        .await?;
        tx.commit().await.map_err(db_error)?;
        return Ok(common::json_response(
            ntex::http::StatusCode::ACCEPTED,
            &json!({
                "status": "PENDING_CHECKER",
                "approvalRequestId": approval_id.to_string(),
                "decision": decision,
            }),
        ));
    }

    if decision == "APPROVED" {
        let risk_tier = proposed_risk_tier
            .clone()
            .unwrap_or_else(|| join.proposed_risk_tier.clone());
        let mut tx = pool.begin().await.map_err(db_error)?;
        activate_join_request(
            &mut tx,
            state,
            &actor,
            &join,
            &risk_tier,
            reason_code.as_deref(),
            notes.as_deref(),
            join.approval_request_id,
        )
        .await?;
        tx.commit().await.map_err(db_error)?;
        return Ok(common::json_ok(&json!({
            "id": join.id.to_string(),
            "status": "APPROVED",
        })));
    }

    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query(
        "UPDATE join_requests SET status = 'REJECTED', decision = 'REJECTED', decision_reason_code = $2,
            decision_notes = $3, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(reason_code.as_deref())
    .bind(notes.as_deref())
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    if join.merchant.status == "PENDING" {
        sqlx::query(
            "UPDATE merchants SET status = 'REJECTED',
                kyb_status = CASE WHEN kyb_status::text IN ('PENDING','UNVERIFIED') THEN 'REJECTED'::\"KybStatus\" ELSE kyb_status END,
                version = version + 1, updated_at = now() WHERE id = $1",
        )
        .bind(join.merchant_id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    }
    audit(
        &mut tx,
        state,
        &actor,
        "JOIN_REQUEST_REJECTED",
        "JOIN_REQUEST",
        &id.to_string(),
        json!({ "status": join.status }),
        json!({ "status": "REJECTED", "reasonCode": reason_code }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_ok(&json!({
        "id": id.to_string(),
        "status": "REJECTED",
    })))
}

// ---------------------------------------------------------------- KYB upload gate

const KYB_UPLOAD_MIMES: &[&str] = &["image/png", "image/jpeg", "application/pdf"];
const EICAR_SIGNATURE: &[u8] = b"EICAR-STANDARD-ANTIVIRUS-TEST-FILE";

fn contains_ascii_case_insensitive(haystack: &[u8], needle: &str) -> bool {
    let needle = needle.as_bytes();
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|window| {
        window
            .iter()
            .zip(needle.iter())
            .all(|(left, right)| left.to_ascii_lowercase() == *right)
    })
}

/// `detectUploadMime` (`merchant.ts:120`).
#[must_use]
pub fn detect_upload_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"%PDF-") {
        return Some("application/pdf");
    }
    None
}

/// `assertUploadSignature` (`merchant.ts:132`).
pub fn assert_upload_signature(
    bytes: &[u8],
    declared: Option<&str>,
) -> Result<&'static str, ApiError> {
    let normalized = declared
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    if !KYB_UPLOAD_MIMES.contains(&normalized.as_str()) {
        return Err(ApiError::new(
            415,
            "UNSUPPORTED_UPLOAD_TYPE",
            "The uploaded document type is not accepted",
        )
        .with_details(json!({ "allowed": KYB_UPLOAD_MIMES, "received": normalized })));
    }
    let detected = detect_upload_mime(bytes).ok_or_else(|| {
        ApiError::new(
            415,
            "UPLOAD_SIGNATURE_MISMATCH",
            "The uploaded document is not a valid PNG, JPEG or PDF file",
        )
    })?;
    if detected != normalized {
        return Err(ApiError::new(
            415,
            "UPLOAD_SIGNATURE_MISMATCH",
            "The uploaded document content does not match its declared type",
        )
        .with_details(json!({ "declared": normalized, "detected": detected })));
    }
    Ok(detected)
}

/// `hasExecutableHeader`.
fn has_executable_header(bytes: &[u8]) -> bool {
    if bytes.len() >= 2 && bytes[0] == 0x4d && bytes[1] == 0x5a {
        return true;
    }
    if bytes.len() >= 4
        && bytes[0] == 0x7f
        && bytes[1] == 0x45
        && bytes[2] == 0x4c
        && bytes[3] == 0x46
    {
        return true;
    }
    if bytes.len() >= 2 && bytes[0] == b'#' && bytes[1] == b'!' {
        return true;
    }
    if bytes.len() >= 4 {
        let magic = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if [
            0xfeed_face,
            0xfeed_facf,
            0xcefa_edfe,
            0xcffa_edfe,
            0xcafe_babe,
        ]
        .contains(&magic)
        {
            return true;
        }
    }
    false
}

/// `containsActiveContent`.
#[must_use]
pub fn contains_active_content(bytes: &[u8]) -> bool {
    if has_executable_header(bytes) {
        return true;
    }
    let text: Vec<u8> = bytes.iter().map(u8::to_ascii_lowercase).collect();
    if bytes.starts_with(b"%PDF-") {
        for needle in [
            "/js",
            "/javascript",
            "/openaction",
            "/launch",
            "/richmedia",
            "/embeddedfile",
            "/xfa",
        ] {
            if contains_ascii_case_insensitive(&text, needle) {
                return true;
            }
        }
    }
    [
        "<script",
        "<html",
        "<!doctype html",
        "<svg",
        "<iframe",
        "<object",
        "<embed",
        "<?php",
        "javascript:",
        "onload=",
        "onerror=",
        "onclick=",
    ]
    .iter()
    .any(|needle| contains_ascii_case_insensitive(&text, needle))
}

/// `scanKybBytes` (`kybScan.ts:59`).
#[must_use]
pub fn scan_kyb_status(bytes: &[u8], mode: Option<&str>) -> &'static str {
    if bytes
        .windows(EICAR_SIGNATURE.len())
        .any(|window| window == EICAR_SIGNATURE)
        || contains_active_content(bytes)
    {
        return "INFECTED";
    }
    if mode == Some("eicar") {
        return "CLEAN";
    }
    "PENDING"
}

/// The configured scanner mode (`KYB_SCANNER_MODE`).
fn kyb_scanner_mode() -> Option<String> {
    std::env::var("KYB_SCANNER_MODE").ok()
}

// ---------------------------------------------------------------- object storage staging

struct StagedKyb {
    object_id: Uuid,
    storage_key: String,
    sha256: String,
    mime: String,
    size: i64,
}

fn keyring() -> Result<KekKeyring, ApiError> {
    let spec = std::env::var("OBJECT_STORAGE_KEK_KEYRING").map_err(|_| storage_unavailable())?;
    let active = std::env::var("OBJECT_STORAGE_ACTIVE_KEK_VERSION")
        .ok()
        .and_then(|value| value.parse::<u32>().ok());
    KekKeyring::parse(&spec, active).map_err(|_| storage_unavailable())
}

fn storage_unavailable() -> ApiError {
    ApiError::new(
        503,
        "STORAGE_OBJECT_UNAVAILABLE",
        "The storage vault is unavailable",
    )
}

async fn put_blob(bucket: BucketTier, key: &str, bytes: &[u8]) -> Result<(), ApiError> {
    // The shared selector refuses a production or multi-node core without a daemon URL instead of
    // writing KYB evidence to this node's disk.
    let store = crate::routes::object_store::configured_blob_store()
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "object-storage store could not be selected");
            storage_unavailable()
        })?;
    store
        .put(bucket, key, bytes)
        .await
        .map(|_| ())
        .map_err(|error| {
            tracing::error!(error = %error, "object-storage write failed");
            storage_unavailable()
        })
}

/// Stage the bytes exactly like `stageUploadInternal` (seal → STAGING row → blob).
async fn stage_kyb_object(
    pool: &PgPool,
    actor: &AuditActor,
    merchant_id: Uuid,
    join_request_id: Uuid,
    doc_type: &str,
    mime: &str,
    original_file_name: &str,
    bytes: &[u8],
    av_status: &str,
    now: DateTime<Utc>,
) -> Result<StagedKyb, ApiError> {
    let keyring = keyring()?;
    let object_id = pg_types::new_v7();
    let bucket = BucketTier::Hot;
    let storage_key = build_storage_key(
        StorageNamespace::KybDocuments,
        Some(merchant_id),
        object_id,
        now,
    );
    let (ciphertext, metadata) =
        seal_pgos1(object_id, bytes, &keyring, None).map_err(|_| storage_unavailable())?;
    let decode =
        |value: &str| pg_crypto::decode_base64_strict(value).map_err(|_| storage_unavailable());
    let wrapped = decode(&metadata.wrapped_dek)?;
    let dek_nonce = decode(&metadata.dek_nonce)?;
    let prefix = decode(&metadata.stream_prefix)?;
    let size = i64::try_from(bytes.len()).map_err(|_| storage_unavailable())?;
    let chunk_size = i32::try_from(metadata.chunk_size).map_err(|_| storage_unavailable())?;
    let chunk_count = i32::try_from(metadata.chunk_count).map_err(|_| storage_unavailable())?;
    let storage_file_name: String = original_file_name.chars().take(255).collect();
    let scan_status = if av_status == "INFECTED" {
        "NOT_REQUIRED"
    } else {
        "PENDING"
    };
    sqlx::query(
        "INSERT INTO storage_objects (id, bucket, namespace, storage_key, status, sha256_hex, byte_size,
            chunk_size_bytes, chunk_count, detected_mime_type, original_filename, kek_key_version,
            wrapped_dek, dek_nonce, stream_nonce_prefix, owner_merchant_id, uploaded_by_actor_type,
            uploaded_by_actor_id, required_authority, confidentiality_tier, av_scan_status, metadata,
            staging_expires_at, created_at, updated_at)
         VALUES ($1, 'HOT', 'KYB_DOCUMENTS', $2, 'STAGING', $3, $4, $5, $6, $7, $8, $9, $10, $11, $12,
            $13, 'ADMIN', $14, 'kyb:read', 'RESTRICTED_PII', $15::\"StorageAvScanStatus\", $16::jsonb, $17, $18, $18)",
    )
    .bind(object_id)
    .bind(&storage_key)
    .bind(&metadata.plaintext_sha256)
    .bind(size)
    .bind(chunk_size)
    .bind(chunk_count)
    .bind(mime)
    .bind(&storage_file_name)
    .bind(i32::try_from(metadata.kek_version).unwrap_or(1))
    .bind(&wrapped)
    .bind(&dek_nonce)
    .bind(&prefix)
    .bind(merchant_id)
    .bind(actor.id.to_string())
    .bind(scan_status)
    .bind(json!({ "merchantId": merchant_id.to_string(), "docType": doc_type, "joinRequestId": join_request_id.to_string() }))
    .bind(now + Duration::minutes(30))
    .bind(now)
    .execute(pool)
    .await
    .map_err(db_error)?;
    put_blob(bucket, &storage_key, &ciphertext).await?;
    Ok(StagedKyb {
        object_id,
        storage_key,
        sha256: metadata.plaintext_sha256,
        mime: mime.to_owned(),
        size,
    })
}

/// `POST /join-requests/:id/kyb-documents` (`admin.ts:3231`, raw 25 MB).
async fn join_kyb_upload_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 1)?;
    let bytes = crate::http::read_payload(payload, RAW_KYB_DOCUMENT).await?;
    if bytes.is_empty() {
        return Err(ApiError::new(
            400,
            "UPLOAD_REQUIRED",
            "A KYB document payload is required",
        ));
    }
    if bytes.len() > 10 * 1024 * 1024 {
        return Err(ApiError::new(
            413,
            "UPLOAD_TOO_LARGE",
            "KYB documents must be 10 MiB or smaller",
        ));
    }
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    if join.status != "DRAFT" && join.status != "INFO_REQUESTED" {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_NOT_EDITABLE",
            "Documents can no longer be edited for this join request",
        ));
    }
    let declared = request
        .headers()
        .get("x-upload-content-type")
        .and_then(|value| value.to_str().ok());
    let mime = assert_upload_signature(&bytes, declared)?;
    let mut metadata = Map::new();
    if let Some(header) = request
        .headers()
        .get("x-upload-metadata")
        .and_then(|value| value.to_str().ok())
    {
        let decoded = b64url::decode(header).ok_or_else(|| {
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
        metadata = parsed.as_object().cloned().ok_or_else(|| {
            ApiError::new(
                400,
                "UPLOAD_METADATA_INVALID",
                "The upload metadata is not valid JSON",
            )
        })?;
    }
    let doc_type = metadata
        .get("documentType")
        .map(|value| match value {
            Value::String(text) => text.clone(),
            _ => "OTHER".to_owned(),
        })
        .unwrap_or_else(|| "OTHER".to_owned())
        .to_uppercase()
        .replace(' ', "_");
    if !KYB_DOCUMENT_TYPES.contains(&doc_type.as_str()) {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    }
    let original_file_name: String = metadata
        .get("fileName")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or("document")
        .chars()
        .take(255)
        .collect();
    let expires_on = metadata
        .get("expiresOn")
        .and_then(Value::as_str)
        .and_then(parse_date);
    let mode = kyb_scanner_mode();
    let av_status = scan_kyb_status(&bytes, mode.as_deref());
    let now = now_utc();
    let staged = stage_kyb_object(
        &pool,
        &actor,
        join.merchant_id,
        id,
        &doc_type,
        mime,
        &original_file_name,
        &bytes,
        av_status,
        now,
    )
    .await?;
    let infected = av_status == "INFECTED";
    let document_id = pg_types::new_v7();
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query(
        "INSERT INTO kyb_documents (id, created_at, updated_at, merchant_id, join_request_id, subject_type,
            subject_id, doc_type, storage_key, original_file_name, storage_object_id, sha256, mime,
            size_bytes, av_status, status, uploaded_by, expires_on)
         VALUES ($1, $2, $2, $3, $4, 'MERCHANT', $5, $6::\"KybDocumentType\", $7, $8, $9, $10, $11, $12,
            $13::\"AvStatus\", $14::\"KybDocumentStatus\", $15, $16)",
    )
    .bind(document_id)
    .bind(naive(now))
    .bind(join.merchant_id)
    .bind(id)
    .bind(join.merchant_id.to_string())
    .bind(&doc_type)
    .bind(&staged.storage_key)
    .bind(&original_file_name)
    .bind(staged.object_id)
    .bind(&staged.sha256)
    .bind(&staged.mime)
    .bind(i32::try_from(staged.size).unwrap_or(i32::MAX))
    .bind(av_status)
    .bind(if infected { "REJECTED" } else { "UPLOADED" })
    .bind(actor.id)
    .bind(expires_on)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO storage_object_locks (id, object_id, holder_type, holder_id, acquired_by_actor_id,
            acquired_reason, acquired_at)
         VALUES ($1, $2, 'KYB_DOCUMENT', $3, $4, 'JOIN_REQUEST_KYB_DOCUMENT_UPLOAD', $5)
         ON CONFLICT (object_id, holder_type, holder_id) DO UPDATE SET
            released_at = NULL, released_by_actor_id = NULL, release_reason = NULL,
            acquired_by_actor_id = EXCLUDED.acquired_by_actor_id,
            acquired_reason = EXCLUDED.acquired_reason, acquired_at = EXCLUDED.acquired_at",
    )
    .bind(pg_types::new_v7())
    .bind(staged.object_id)
    .bind(document_id.to_string())
    .bind(actor.id.to_string())
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "UPDATE storage_objects SET status = $2::\"StorageObjectStatus\", av_scan_status = $3::\"StorageAvScanStatus\",
            av_signature = CASE WHEN $3 = 'INFECTED' THEN 'ACTIVE_CONTENT_AT_UPLOAD' ELSE av_signature END,
            updated_at = $4 WHERE id = $1",
    )
    .bind(staged.object_id)
    .bind(if infected {
        "QUARANTINE_REJECTED"
    } else {
        "QUARANTINE_PENDING_AV"
    })
    .bind(if infected { "INFECTED" } else { "PENDING" })
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "JOIN_REQUEST_KYB_DOCUMENT_UPLOADED",
        "KYB_DOCUMENT",
        &document_id.to_string(),
        json!({}),
        json!({ "joinRequestId": id.to_string(), "docType": doc_type.clone(), "avStatus": av_status, "sha256": staged.sha256.clone() }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let duplicate_flags = refresh_duplicate_flags(&pool, id).await?;
    let payload = json!({
        "id": document_id.to_string(),
        "docType": doc_type,
        "originalFileName": original_file_name,
        "status": if infected { "REJECTED" } else { "UPLOADED" },
        "avStatus": av_status,
        "sha256": staged.sha256,
        "duplicateFlags": duplicate_flags,
    });
    if infected {
        return Ok(common::json_response(
            ntex::http::StatusCode::UNPROCESSABLE_ENTITY,
            &json!({
                "code": "KIB_DOCUMENT_INFECTED",
                "message": "The uploaded document failed malware scanning",
                "details": payload,
            }),
        ));
    }
    Ok(common::json_response(
        ntex::http::StatusCode::CREATED,
        &payload,
    ))
}

/// `DELETE /join-requests/:id/kyb-documents/:docId` (`admin.ts:3367`).
async fn join_kyb_delete_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _ = payload;
    let id = require_uuid(request, 2)?;
    let doc_id = require_uuid(request, 0)?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let join = fetch_join(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "JOIN_REQUEST_NOT_FOUND",
            "The join request does not exist",
        )
    })?;
    if join.status != "DRAFT" && join.status != "INFO_REQUESTED" {
        return Err(ApiError::new(
            409,
            "JOIN_REQUEST_NOT_EDITABLE",
            "Documents can no longer be edited for this join request",
        ));
    }
    let document = sqlx::query(
        "SELECT id, doc_type::text AS doc_type, sha256, storage_object_id FROM kyb_documents
         WHERE id = $1 AND join_request_id = $2",
    )
    .bind(doc_id)
    .bind(id)
    .fetch_optional(&pool)
    .await
    .map_err(db_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "KIB_DOCUMENT_NOT_FOUND",
            "The KYB document does not exist",
        )
    })?;
    let doc_type = text_of(&document, "doc_type")?;
    let sha256 = text_of(&document, "sha256")?;
    let storage_object_id = opt_uuid(&document, "storage_object_id")?;
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query("DELETE FROM kyb_documents WHERE id = $1")
        .bind(doc_id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    if let Some(object_id) = storage_object_id {
        sqlx::query(
            "UPDATE storage_object_locks SET released_at = $4, released_by_actor_id = $3,
                release_reason = 'JOIN_REQUEST_KYB_DOCUMENT_DELETED'
             WHERE object_id = $1 AND holder_type = 'KYB_DOCUMENT' AND holder_id = $2 AND released_at IS NULL",
        )
        .bind(object_id)
        .bind(doc_id.to_string())
        .bind(actor.id.to_string())
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        let remaining: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM storage_object_locks WHERE object_id = $1 AND released_at IS NULL",
        )
        .bind(object_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        if remaining == 0 {
            let grace_hours = std::env::var("OBJECT_STORAGE_GC_GRACE_HOURS")
                .ok()
                .and_then(|value| value.parse::<i64>().ok())
                .unwrap_or(24);
            sqlx::query(
                "UPDATE storage_objects SET gc_eligible_at = $2, updated_at = $3 WHERE id = $1",
            )
            .bind(object_id)
            .bind(naive(now + Duration::hours(grace_hours)))
            .bind(naive(now))
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        }
    }
    audit(
        &mut tx,
        state,
        &actor,
        "JOIN_REQUEST_KYB_DOCUMENT_DELETED",
        "KYB_DOCUMENT",
        &doc_id.to_string(),
        json!({ "joinRequestId": id.to_string(), "docType": doc_type, "sha256": sha256 }),
        json!({}),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let duplicate_flags = refresh_duplicate_flags(&pool, id).await?;
    Ok(common::json_ok(&json!({
        "id": doc_id.to_string(),
        "deleted": true,
        "duplicateFlags": duplicate_flags,
    })))
}

// ---------------------------------------------------------------- KYB review

/// `recomputeMerchantKybStatus` (`kybReview.ts:173`).
async fn recompute_merchant_kyb_status(
    pool: &PgPool,
    merchant_id: Uuid,
    now: NaiveDate,
) -> Result<Option<String>, ApiError> {
    let merchant = sqlx::query(
        "SELECT status::text AS status, kyb_status::text AS kyb_status, business_category FROM merchants WHERE id = $1",
    )
    .bind(merchant_id)
    .fetch_optional(pool)
    .await
    .map_err(db_error)?;
    let Some(merchant) = merchant else {
        return Ok(None);
    };
    let current = text_of(&merchant, "kyb_status")?;
    if text_of(&merchant, "status")? != "ACTIVE" {
        return Ok(Some(current));
    }
    let (documents_setting, four_eyes_setting) = read_readiness_settings(pool).await?;
    let required = required_documents_from_setting(
        documents_setting.as_ref(),
        opt_text(&merchant, "business_category")?.as_deref(),
    );
    let (_, threshold, _) = parse_four_eyes_setting(&four_eyes_setting.unwrap_or(Value::Null));
    let threshold = threshold.unwrap_or_else(|| Decimal::new(DEFAULT_OWNER_THRESHOLD_PERCENT, 0));
    let documents = sqlx::query("SELECT doc_type::text AS doc_type, status::text AS status, expires_on FROM kyb_documents WHERE merchant_id = $1")
        .bind(merchant_id)
        .fetch_all(pool)
        .await
        .map_err(db_error)?;
    let mut accepted: BTreeSet<String> = BTreeSet::new();
    for document in &documents {
        let status = text_of(document, "status")?;
        let expires_on = opt_date(document, "expires_on")?;
        if status == "ACCEPTED" && expires_on.is_none_or(|date| date >= now) {
            accepted.insert(text_of(document, "doc_type")?);
        }
    }
    let documents_ready = required.iter().all(|doc_type| accepted.contains(doc_type));
    let owners = sqlx::query(
        "SELECT ownership_percent, role::text AS role, screening_status::text AS screening_status
         FROM beneficial_owners WHERE merchant_id = $1 AND active = true",
    )
    .bind(merchant_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut total = Decimal::ZERO;
    let mut has_controller = false;
    let mut owners_screened = true;
    for owner in &owners {
        total += opt_decimal(owner, "ownership_percent")?.unwrap_or_default();
        if text_of(owner, "role")? == "CONTROLLER" {
            has_controller = true;
        }
        let status = text_of(owner, "screening_status")?;
        if status == "NOT_SCREENED" || status == "CONFIRMED_MATCH" {
            owners_screened = false;
        }
    }
    let owners_ready =
        !owners.is_empty() && (has_controller || total >= threshold) && owners_screened;
    let next = if documents_ready && owners_ready {
        "VERIFIED"
    } else {
        "PENDING"
    };
    if current != next {
        sqlx::query("UPDATE merchants SET kyb_status = $2::\"KybStatus\", version = version + 1, updated_at = now() WHERE id = $1")
            .bind(merchant_id)
            .bind(next)
            .execute(pool)
            .await
            .map_err(db_error)?;
    }
    Ok(Some(next.to_owned()))
}

async fn distinct_duplicate_merchant_ids(
    pool: &PgPool,
    sha256: &str,
    excluding: Uuid,
) -> Result<Vec<Uuid>, ApiError> {
    let rows = sqlx::query(
        "SELECT DISTINCT merchant_id FROM kyb_documents WHERE sha256 = $1 AND merchant_id <> $2",
    )
    .bind(sha256)
    .bind(excluding)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    rows.iter().map(|row| uuid_of(row, "merchant_id")).collect()
}

/// `maybeRaiseDuplicateAmlCase` (`admin.ts:2312`).
async fn maybe_raise_duplicate_aml_case(
    state: &AppState,
    pool: &PgPool,
    actor: &AuditActor,
    document_id: Uuid,
    merchant_id: Uuid,
    sha256: &str,
    doc_type: &str,
    duplicate_merchant_ids: &[Uuid],
) -> Result<Option<Uuid>, ApiError> {
    let mut merchants: BTreeSet<Uuid> = BTreeSet::new();
    merchants.insert(merchant_id);
    merchants.extend(duplicate_merchant_ids.iter().copied());
    let policy = read_kyb_refresh_policy(pool).await?;
    if i64::try_from(merchants.len()).unwrap_or(i64::MAX) < policy.duplicate_aml_threshold {
        return Ok(None);
    }
    let trigger = format!("KYB_DOCUMENT_REUSE:{sha256}");
    if let Some(existing) = sqlx::query(
        "SELECT id FROM aml_cases WHERE subject_type = 'MERCHANT' AND subject_id = $1
           AND trigger_reason LIKE $2 AND status::text IN ('OPEN','IN_REVIEW','PENDING_CHECKER','FROZEN','ESCALATED_STR')
         ORDER BY created_at ASC LIMIT 1",
    )
    .bind(merchant_id.to_string())
    .bind(format!("{trigger}%"))
    .fetch_optional(pool)
    .await
    .map_err(db_error)?
    {
        return Ok(Some(uuid_of(&existing, "id")?));
    }
    let now = now_utc();
    let aml_case_id = pg_types::new_v7();
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query(
        "INSERT INTO aml_cases (id, created_at, updated_at, subject_type, subject_id, trigger_reason, severity,
            severity_inputs_json, status, sla_due_at, confidential, reviewer_notes)
         VALUES ($1, $2, $2, 'MERCHANT', $3, $4, 'HIGH', $5::jsonb, 'OPEN', $6, true,
            'The same KYB document hash was reused by multiple merchants and accepted with reviewer justification.')",
    )
    .bind(aml_case_id)
    .bind(naive(now))
    .bind(merchant_id.to_string())
    .bind(&trigger)
    .bind(json!({
        "documentId": document_id.to_string(),
        "documentType": doc_type,
        "sha256": sha256,
        "duplicateMerchantIds": duplicate_merchant_ids
            .iter()
            .filter(|id| **id != merchant_id)
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        "distinctMerchantCount": merchants.len(),
    }))
    .bind(naive(now + Duration::hours(24)))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        actor,
        "KYB_DOCUMENT_REUSE_AML_CASE_OPENED",
        "AML_CASE",
        &aml_case_id.to_string(),
        json!({}),
        json!({
            "documentId": document_id.to_string(),
            "merchantId": merchant_id.to_string(),
            "sha256": sha256,
            "distinctMerchantCount": merchants.len(),
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(Some(aml_case_id))
}

/// A real, deliverable e-mail (never an internal invited/pending placeholder).
fn real_email(value: Option<&str>) -> Option<&str> {
    value.filter(|value| {
        value.contains('@')
            && !value.ends_with("@pending.payment-gateway.local")
            && !value.ends_with("@invited.payment-gateway.local")
    })
}

/// `KYB refresh policy` notification queue (`queueKybNotification`).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn queue_kyb_notification(
    state: &AppState,
    pool: &PgPool,
    merchant_id: Uuid,
    code: &str,
    payload: Value,
    event_key: &str,
) -> Result<(), ApiError> {
    let merchant = sqlx::query("SELECT contact_email, contact_phone FROM merchants WHERE id = $1")
        .bind(merchant_id)
        .fetch_optional(pool)
        .await
        .map_err(db_error)?;
    let Some(merchant) = merchant else {
        return Ok(());
    };
    let recipient = sqlx::query(
        "SELECT id, email, phone FROM users WHERE merchant_id = $1 AND role = 'MERCHANT_ADMIN'
           AND status = 'ACTIVE' ORDER BY created_at ASC LIMIT 1",
    )
    .bind(merchant_id)
    .fetch_optional(pool)
    .await
    .map_err(db_error)?;
    let recipient_id = recipient
        .as_ref()
        .and_then(|row| opt_uuid(row, "id").ok().flatten());
    let recipient_email = recipient
        .as_ref()
        .and_then(|row| opt_text(row, "email").ok().flatten());
    let recipient_phone = recipient
        .as_ref()
        .and_then(|row| opt_text(row, "phone").ok().flatten());
    let merchant_email = opt_text(&merchant, "contact_email")?;
    let merchant_phone = opt_text(&merchant, "contact_phone")?;
    let address = recipient_email
        .clone()
        .or(recipient_phone.clone())
        .or(merchant_email.clone())
        .or(merchant_phone);
    let email =
        real_email(recipient_email.as_deref()).or_else(|| real_email(merchant_email.as_deref()));
    let masked = mask_address(address.as_deref());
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
        let ciphertext = if channel == "EMAIL" {
            secret(email.unwrap_or_default(), "notification-address", state)?
        } else {
            String::new()
        };
        rows.push(json!({
            "id": pg_types::new_v7(),
            "event_id": event_id,
            "recipient_user_id": recipient_id,
            "address_masked": masked,
            "address_ciphertext": ciphertext,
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
    .execute(pool)
    .await;
    Ok(())
}

fn mask_address(value: Option<&str>) -> String {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return "merchant-contact".to_owned();
    };
    if let Some((local, domain)) = value.split_once('@') {
        let prefix: String = local.chars().take(2).collect();
        return format!("{prefix}***@{domain}");
    }
    let suffix: String = value
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("*******{suffix}")
}

/// `openJoinRequestForDocument` (`admin.ts:2329`).
async fn open_join_request_for_document(
    pool: &PgPool,
    merchant_id: Uuid,
    join_request_id: Option<Uuid>,
) -> Result<Option<(Uuid, String)>, ApiError> {
    if let Some(join_request_id) = join_request_id {
        if let Some(row) =
            sqlx::query("SELECT id, status::text AS status FROM join_requests WHERE id = $1")
                .bind(join_request_id)
                .fetch_optional(pool)
                .await
                .map_err(db_error)?
        {
            let status = text_of(&row, "status")?;
            if matches!(
                status.as_str(),
                "SUBMITTED" | "IN_REVIEW" | "INFO_REQUESTED" | "PENDING_CHECKER"
            ) {
                return Ok(Some((uuid_of(&row, "id")?, status)));
            }
        }
    }
    let row = sqlx::query(
        "SELECT id, status::text AS status FROM join_requests
         WHERE merchant_id = $1 AND status::text IN ('SUBMITTED','IN_REVIEW','INFO_REQUESTED','PENDING_CHECKER')
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(merchant_id)
    .fetch_optional(pool)
    .await
    .map_err(db_error)?;
    row.map(|row| Ok((uuid_of(&row, "id")?, text_of(&row, "status")?)))
        .transpose()
}

/// The `kybDocument.update` of `POST /kyb-documents/:id/review` (`admin.ts:4450`).
///
/// `review_notes` and `duplicate_justification` are guarded by a presence flag (`$9`, `$10`)
/// because Prisma never writes an `undefined` field: a review that omits one of them keeps the
/// previous value. Binding NULL unconditionally would erase reviewer evidence.
const KYB_REVIEW_UPDATE_SQL: &str = "UPDATE kyb_documents SET status = $2::\"KybDocumentStatus\", reviewed_by = $3, reviewed_at = $4,
        status_changed_at = $4, rejection_reason_code = $5,
        review_notes = CASE WHEN $9::boolean THEN $6::text ELSE review_notes END,
        duplicate_justification = CASE WHEN $10::boolean THEN $7::text ELSE duplicate_justification END,
        expires_on = $8,
        expired_at = CASE WHEN $2::text = 'ACCEPTED' THEN NULL ELSE expired_at END, updated_at = $4
     WHERE id = $1 RETURNING id, status::text AS status, expires_on";

/// `POST /kyb-documents/:id/review` (`admin.ts:4378`).
async fn kyb_review_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 0)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(
        &body,
        &[
            "decision",
            "reasonCode",
            "notes",
            "duplicateJustification",
            "expiresOn",
            "checklist",
        ],
    )?;
    let decision = enum_field(&body, "decision", &["ACCEPTED", "REJECTED"], true)?
        .unwrap_or_else(|| "REJECTED".to_owned());
    let reason_code = optional_text(&body, "reasonCode", 0, 64)?;
    let notes = optional_text(&body, "notes", 0, 2000)?;
    let duplicate_justification = optional_text(&body, "duplicateJustification", 0, 4000)?;
    let requested_expiry = optional_text(&body, "expiresOn", 10, 10)?
        .map(|value| {
            parse_date(&value)
                .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "Invalid request data"))
        })
        .transpose()?;
    let checklist: Vec<String> = string_array(&body, "checklist", 50)?
        .into_iter()
        .filter(|entry| {
            matches!(
                entry.as_str(),
                "DOCUMENT_IDENTITY_VERIFIED"
                    | "FILE_INTEGRITY_REVIEWED"
                    | "EXPIRY_REVIEWED"
                    | "DECISION_AUTHORITY_CONFIRMED"
            )
        })
        .collect();
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let document = sqlx::query(
        "SELECT id, merchant_id, join_request_id, doc_type::text AS doc_type, sha256, status::text AS status,
                av_status::text AS av_status, expires_on
         FROM kyb_documents WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&pool)
    .await
    .map_err(db_error)?
    .ok_or_else(|| ApiError::new(404, "KYB_DOCUMENT_NOT_FOUND", "The KYB document does not exist"))?;
    let merchant_id = uuid_of(&document, "merchant_id")?;
    let doc_type = text_of(&document, "doc_type")?;
    let sha256 = text_of(&document, "sha256")?;
    let status = text_of(&document, "status")?;
    let av_status = text_of(&document, "av_status")?;
    let existing_expiry = opt_date(&document, "expires_on")?;
    let join_request_id = opt_uuid(&document, "join_request_id")?;
    if av_status != "CLEAN" {
        return Err(ApiError::new(
            409,
            "KYB_DOCUMENT_NOT_SCANNED",
            "The KYB document has not passed malware scanning",
        ));
    }
    let today = Utc::now().date_naive();
    if !is_kyb_document_actionable(&status, &av_status, existing_expiry, today) {
        return Err(ApiError::new(
            409,
            "KYB_DOCUMENT_NOT_ACTIONABLE",
            "Only an uploaded, clean and unexpired document can be reviewed",
        ));
    }
    let linked_join = match join_request_id {
        Some(join_request_id) => {
            let row = sqlx::query("SELECT id, status::text AS status, approval_request_id FROM join_requests WHERE id = $1")
                .bind(join_request_id)
                .fetch_optional(&pool)
                .await
                .map_err(db_error)?;
            match row {
                Some(row) => Some((
                    uuid_of(&row, "id")?,
                    text_of(&row, "status")?,
                    opt_uuid(&row, "approval_request_id")?,
                )),
                None => None,
            }
        }
        None => None,
    };
    if let Some((_, join_status, _)) = &linked_join {
        if matches!(
            join_status.as_str(),
            "APPROVED" | "REJECTED" | "WITHDRAWN" | "EXPIRED"
        ) {
            return Err(ApiError::new(
                409,
                "KYB_DOCUMENT_REVIEW_LOCKED",
                "The related join request is already closed",
            ));
        }
    }
    if decision == "REJECTED" {
        match reason_code.as_deref() {
            Some(reason) if KYB_DOCUMENT_REJECTION_REASONS.contains(&reason) => {}
            _ => {
                return Err(ApiError::new(
                    400,
                    "KYB_REJECTION_REASON_REQUIRED",
                    "A valid document rejection reason is required",
                ))
            }
        }
    }
    let expires_on = requested_expiry.or(existing_expiry);
    if decision == "ACCEPTED" && expiry_state(expires_on, today) == "EXPIRED" {
        return Err(ApiError::new(
            409,
            "KYB_DOCUMENT_EXPIRED",
            "An expired document cannot be accepted; request a replacement",
        ));
    }
    let duplicate_merchants = distinct_duplicate_merchant_ids(&pool, &sha256, merchant_id).await?;
    if duplicate_justification_required(
        &decision,
        duplicate_merchants.len(),
        duplicate_justification.as_deref(),
    ) {
        return Err(ApiError::new(
            422,
            "KYB_DUPLICATE_JUSTIFICATION_REQUIRED",
            "Accepting a document reused by another merchant requires a written justification",
        )
        .with_details(json!({
            "duplicateMerchantIds": duplicate_merchants.iter().map(ToString::to_string).collect::<Vec<_>>(),
        })));
    }
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    if let Some((join_id, join_status, approval_id)) = &linked_join {
        if join_status == "PENDING_CHECKER" {
            invalidate_pending_approval(
                &mut tx,
                *join_id,
                join_status,
                *approval_id,
                "SUPERSEDED_BY_KYB_DOCUMENT_REVIEW",
            )
            .await?;
        }
    }
    let row = sqlx::query(KYB_REVIEW_UPDATE_SQL)
        .bind(id)
        .bind(&decision)
        .bind(actor.id)
        .bind(naive(now))
        .bind(if decision == "REJECTED" {
            reason_code.as_deref()
        } else {
            None
        })
        .bind(notes.as_deref())
        .bind(duplicate_justification.as_deref())
        .bind(expires_on)
        // Prisma skips an `undefined` field, so a review that omits `notes` / `duplicateJustification`
        // must leave the stored value alone instead of clearing evidence (admin.ts:4458-4459).
        .bind(body.get("notes").is_some())
        .bind(body.get("duplicateJustification").is_some())
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        if decision == "ACCEPTED" {
            "KYB_DOCUMENT_ACCEPTED"
        } else {
            "KYB_DOCUMENT_REJECTED"
        },
        "KYB_DOCUMENT",
        &id.to_string(),
        json!({
            "status": status,
            "avStatus": av_status,
            "expiresOn": existing_expiry.map(|value| format!("{value}T00:00:00.000Z")),
        }),
        json!({
            "status": decision,
            "reasonCode": reason_code,
            "expiresOn": expires_on.map(|value| format!("{value}T00:00:00.000Z")),
            "duplicateMerchantIds": duplicate_merchants.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "checklist": checklist.clone(),
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let kyb_status = recompute_merchant_kyb_status(&pool, merchant_id, today).await?;
    let aml_case_id = if decision == "ACCEPTED" {
        maybe_raise_duplicate_aml_case(
            state,
            &pool,
            &actor,
            id,
            merchant_id,
            &sha256,
            &doc_type,
            &duplicate_merchants,
        )
        .await?
    } else {
        None
    };
    Ok(common::json_ok(&json!({
        "id": uuid_of(&row, "id")?.to_string(),
        "status": text_of(&row, "status")?,
        "expiresOn": opt_date(&row, "expires_on")?.map(|value| format!("{value}T00:00:00.000Z")),
        "kybStatus": kyb_status,
        "duplicateMerchantCount": duplicate_merchants.len(),
        "amlCaseId": aml_case_id.map(|id| id.to_string()),
    })))
}

/// `POST /kyb-documents/:id/request-replacement` (`admin.ts:4511`).
async fn kyb_request_replacement_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 0)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["reasonCode", "message"])?;
    let reason_code = optional_text(&body, "reasonCode", 0, 64)?
        .unwrap_or_else(|| "REPLACEMENT_REQUESTED".to_owned());
    let message = required_text(&body, "message", 5, 2000)?;
    if !KYB_DOCUMENT_REJECTION_REASONS.contains(&reason_code.as_str()) {
        return Err(ApiError::new(
            400,
            "KYB_REJECTION_REASON_REQUIRED",
            "A valid replacement reason is required",
        ));
    }
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let document = sqlx::query(
        "SELECT id, merchant_id, join_request_id, doc_type::text AS doc_type, status::text AS status
         FROM kyb_documents WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&pool)
    .await
    .map_err(db_error)?
    .ok_or_else(|| ApiError::new(404, "KYB_DOCUMENT_NOT_FOUND", "The KYB document does not exist"))?;
    let merchant_id = uuid_of(&document, "merchant_id")?;
    let doc_type = text_of(&document, "doc_type")?;
    let document_status = text_of(&document, "status")?;
    let join_request_id = opt_uuid(&document, "join_request_id")?;
    let join = open_join_request_for_document(&pool, merchant_id, join_request_id)
        .await?
        .ok_or_else(|| {
            ApiError::new(
                409,
                "KYB_REVALIDATION_REQUIRED",
                "The document has no open join request; use the active-merchant revalidation action",
            )
        })?;
    let now = now_utc();
    let join_row = sqlx::query(
        "SELECT sla_due_at, sla_paused_at, sla_remaining_seconds, info_request_json, approval_request_id
         FROM join_requests WHERE id = $1",
    )
    .bind(join.0)
    .fetch_one(&pool)
    .await
    .map_err(db_error)?;
    let due_at: NaiveDateTime = join_row.try_get("sla_due_at").map_err(db_error)?;
    let paused_at = opt_naive(&join_row, "sla_paused_at")?.map(naive_utc);
    let remaining = opt_int(&join_row, "sla_remaining_seconds")?
        .map(i64::from)
        .unwrap_or_else(|| seconds_between(now, naive_utc(due_at)));
    let info_request = opt_json(&join_row, "info_request_json")?.unwrap_or(Value::Null);
    let merged = merge_info_request_items(&info_request, &[(doc_type.clone(), message.clone())]);
    let approval_id = opt_uuid(&join_row, "approval_request_id")?;
    let mut tx = pool.begin().await.map_err(db_error)?;
    invalidate_pending_approval(
        &mut tx,
        join.0,
        &join.1,
        approval_id,
        "SUPERSEDED_BY_KYB_REPLACEMENT_REQUEST",
    )
    .await?;
    sqlx::query(
        "UPDATE kyb_documents SET status = 'REJECTED', reviewed_by = $2, reviewed_at = $3,
            status_changed_at = $3, rejection_reason_code = $4, review_notes = $5, updated_at = $3
         WHERE id = $1",
    )
    .bind(id)
    .bind(actor.id)
    .bind(naive(now))
    .bind(&reason_code)
    .bind(&message)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "UPDATE join_requests SET status = 'INFO_REQUESTED', info_request_json = $2::jsonb,
            sla_paused_at = $3, sla_remaining_seconds = $4, updated_at = now() WHERE id = $1",
    )
    .bind(join.0)
    .bind(Value::Array(merged))
    .bind(naive(paused_at.unwrap_or(now)))
    .bind(i32::try_from(remaining).unwrap_or(i32::MAX))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "KYB_DOCUMENT_REPLACEMENT_REQUESTED",
        "KYB_DOCUMENT",
        &id.to_string(),
        json!({ "status": document_status, "joinRequestStatus": join.1 }),
        json!({
            "status": "REJECTED",
            "joinRequestStatus": "INFO_REQUESTED",
            "reasonCode": reason_code,
            "docType": doc_type.clone(),
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    queue_kyb_notification(
        state,
        &pool,
        merchant_id,
        "KYB_DOCUMENT_REPLACEMENT_REQUESTED",
        json!({ "documentType": doc_type, "message": message }),
        &format!("replacement:{id}:{}", iso_utc(now)),
    )
    .await?;
    let today = now.date_naive();
    recompute_merchant_kyb_status(&pool, merchant_id, today).await?;
    Ok(common::json_ok(&json!({
        "id": id.to_string(),
        "status": "REJECTED",
        "joinRequestStatus": "INFO_REQUESTED",
    })))
}

/// `POST /kyb-documents/:id/request-revalidation` (`admin.ts:4595`).
async fn kyb_request_revalidation_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 0)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["reasonCode", "message", "dueAt"])?;
    let reason_code =
        optional_text(&body, "reasonCode", 0, 64)?.unwrap_or_else(|| "PERIODIC_REVIEW".to_owned());
    let message = required_text(&body, "message", 5, 2000)?;
    let requested_due = optional_instant(&body, "dueAt")?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let document = sqlx::query(
        "SELECT d.id, d.merchant_id, d.join_request_id, d.doc_type::text AS doc_type, d.status::text AS status,
                m.status::text AS merchant_status
         FROM kyb_documents d JOIN merchants m ON m.id = d.merchant_id WHERE d.id = $1",
    )
    .bind(id)
    .fetch_optional(&pool)
    .await
    .map_err(db_error)?
    .ok_or_else(|| ApiError::new(404, "KYB_DOCUMENT_NOT_FOUND", "The KYB document does not exist"))?;
    let merchant_id = uuid_of(&document, "merchant_id")?;
    let doc_type = text_of(&document, "doc_type")?;
    let document_status = text_of(&document, "status")?;
    if text_of(&document, "merchant_status")? == "CLOSED" {
        return Err(ApiError::new(
            409,
            "KYB_REVALIDATION_NOT_AVAILABLE",
            "A closed merchant cannot be asked for documents",
        ));
    }
    if document_status == "UPLOADED" {
        return Err(ApiError::new(
            409,
            "KYB_DOCUMENT_PENDING_REVIEW",
            "Review or decide the uploaded document before requesting re-verification",
        ));
    }
    let join_request_id = opt_uuid(&document, "join_request_id")?;
    if open_join_request_for_document(&pool, merchant_id, join_request_id)
        .await?
        .is_some()
    {
        return Err(ApiError::new(
            409,
            "KYB_REPLACEMENT_REQUIRED",
            "The document belongs to an open join request; request a replacement instead",
        ));
    }
    if let Some(existing) = sqlx::query(
        "SELECT id FROM kyb_revalidation_requests WHERE document_id = $1 AND status = 'OPEN' LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&pool)
    .await
    .map_err(db_error)?
    {
        return Err(ApiError::new(
            409,
            "KYB_REVALIDATION_ALREADY_OPEN",
            "A revalidation request is already open for this document",
        )
        .with_details(json!({ "revalidationRequestId": uuid_of(&existing, "id")?.to_string() })));
    }
    let policy = read_kyb_refresh_policy(&pool).await?;
    let now = now_utc();
    let due_at =
        requested_due.unwrap_or_else(|| now + Duration::days(policy.revalidation_due_days));
    let revalidation_id = pg_types::new_v7();
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query(
        "INSERT INTO kyb_revalidation_requests (id, created_at, updated_at, merchant_id, document_id,
            doc_type, reason_code, message, status, requested_by, requested_at, due_at)
         VALUES ($1, $2, $2, $3, $4, $5::\"KybDocumentType\", $6, $7, 'OPEN', $8, $2, $9)",
    )
    .bind(revalidation_id)
    .bind(naive(now))
    .bind(merchant_id)
    .bind(id)
    .bind(&doc_type)
    .bind(&reason_code)
    .bind(&message)
    .bind(actor.id)
    .bind(naive(due_at))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    sqlx::query("UPDATE merchants SET kyb_status = 'PENDING', updated_at = now() WHERE id = $1")
        .bind(merchant_id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "KYB_REVALIDATION_REQUESTED",
        "KYB_REVALIDATION_REQUEST",
        &revalidation_id.to_string(),
        json!({}),
        json!({
            "merchantId": merchant_id.to_string(),
            "documentId": id.to_string(),
            "docType": doc_type.clone(),
            "dueAt": iso_utc(due_at),
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    queue_kyb_notification(
        state,
        &pool,
        merchant_id,
        "KYB_REVALIDATION_DUE",
        json!({ "documentType": doc_type, "dueAt": iso_utc(due_at), "message": message }),
        &format!("revalidation:{revalidation_id}"),
    )
    .await?;
    Ok(common::json_response(
        ntex::http::StatusCode::CREATED,
        &json!({
            "id": revalidation_id.to_string(),
            "status": "OPEN",
            "dueAt": iso_utc(due_at),
        }),
    ))
}

// ---------------------------------------------------------------- operator cases

/// The action matrix of `caseCatalog.ts` (three distinct sets).
#[must_use]
pub fn case_actions(code: &str) -> &'static [&'static str] {
    match code {
        "ATTEMPT_UNKNOWN"
        | "ATTEMPT_CONFLICT"
        | "ATTEMPT_LATE_SUCCESS"
        | "ATTEMPT_HELD"
        | "ATTEMPT_MANUAL_REVIEW"
        | "ATTEMPT_INBOUND_FAILURE"
        | "ATTEMPT_SUSPENSE" => &[
            "ACKNOWLEDGE",
            "OPEN_SOURCE",
            "INQUIRE",
            "MARK_SUCCEEDED",
            "MARK_FAILED",
            "CLOSE_CASE",
        ],
        "LEGACY_UNCLASSIFIED" => &["ACKNOWLEDGE", "CLOSE_CASE"],
        _ => &["ACKNOWLEDGE", "OPEN_SOURCE", "CLOSE_CASE"],
    }
}

fn case_kind(value: &str) -> Option<pg_workers::cases::CaseKind> {
    use pg_workers::cases::CaseKind;
    match value {
        "UNKNOWN" => Some(CaseKind::Unknown),
        "HELD" => Some(CaseKind::Held),
        "CONFLICT" => Some(CaseKind::Conflict),
        "MISMATCH" => Some(CaseKind::Mismatch),
        "LATE_SUCCESS" => Some(CaseKind::LateSuccess),
        "MANUAL_REVIEW" => Some(CaseKind::ManualReview),
        "UNMATCHED_STATEMENT" => Some(CaseKind::UnmatchedStatement),
        _ => None,
    }
}

/// `caseReference` (`caseCatalog.ts:379`).
#[must_use]
pub fn case_reference(case_number: i32, created_at: DateTime<Utc>) -> String {
    format!("CASE-{}-{:05}", created_at.year(), case_number)
}

/// `operatorCaseInquiryEligibility` (`lib/operatorCases.ts:36`).
#[must_use]
pub fn inquiry_eligibility(
    case_state: Option<&str>,
    attempt_status: Option<&str>,
    terminal: bool,
    supports_status_check: bool,
) -> (&'static str, bool) {
    let case_state = case_state.unwrap_or_default().to_ascii_uppercase();
    if case_state == "RESOLVED" {
        return ("CASE_RESOLVED", false);
    }
    if case_state == "PENDING_CHECKER" {
        return ("CASE_PENDING_CHECKER", false);
    }
    let Some(attempt_status) = attempt_status else {
        return ("NO_ATTEMPT", false);
    };
    if terminal {
        return ("ATTEMPT_TERMINAL", false);
    }
    let status = attempt_status.to_ascii_uppercase();
    if status != "UNKNOWN" && status != "VERIFYING" {
        return ("ATTEMPT_NOT_INQUIRABLE", false);
    }
    if !supports_status_check {
        return ("GATEWAY_HAS_NO_STATUS_INQUIRY", false);
    }
    ("ELIGIBLE", true)
}

/// `operatorCaseInquirySkipMessage`.
#[must_use]
pub fn inquiry_skip_message(reason: &str) -> &'static str {
    match reason {
        "CASE_RESOLVED" => "The case is already resolved",
        "CASE_PENDING_CHECKER" => "A resolution is already waiting for a checker",
        "NO_ATTEMPT" => "The case has no linked payment attempt",
        "ATTEMPT_TERMINAL" => "The payment attempt is already in a terminal state",
        "ATTEMPT_NOT_INQUIRABLE" => "Only UNKNOWN or VERIFYING attempts can be inquired",
        "GATEWAY_HAS_NO_STATUS_INQUIRY" => {
            "The pinned gateway version does not support status inquiry"
        }
        "INQUIRY_ALREADY_RUNNING" => "An inquiry is already running for this attempt",
        "CASE_NOT_FOUND" => "The operator case does not exist",
        _ => "The inquiry could not be scheduled",
    }
}

/// `appendCaseEvent` (`caseService.ts:15`).
#[allow(clippy::too_many_arguments)]
async fn append_case_event(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
    event_type: &str,
    summary: &str,
    actor_type: &str,
    actor_user_id: Option<Uuid>,
    details: Option<Value>,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    let summary: String = summary.chars().take(8000).collect();
    sqlx::query(
        "INSERT INTO operator_case_events (id, case_id, created_at, event_type, actor_type, actor_user_id,
            actor_email, summary, details_json)
         VALUES ($1, $2, $3, $4, $5, $6, NULL, $7, $8::jsonb)",
    )
    .bind(pg_types::new_v7())
    .bind(case_id)
    .bind(naive(now))
    .bind(event_type)
    .bind(actor_type)
    .bind(actor_user_id)
    .bind(&summary)
    .bind(details)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

struct CaseRow {
    id: Uuid,
    case_number: i32,
    created_at: DateTime<Utc>,
    kind: String,
    case_type: Option<String>,
    attempt_id: Option<Uuid>,
    reconciliation_item_id: Option<Uuid>,
    subject_key: Option<String>,
    subject_label: Option<String>,
    state: String,
    assignee_user_id: Option<Uuid>,
}

async fn fetch_case(pool: &PgPool, id: Uuid) -> Result<Option<CaseRow>, ApiError> {
    let row = sqlx::query(
        "SELECT id, case_number, created_at, kind::text AS kind, case_type, attempt_id,
                reconciliation_item_id, subject_key, subject_label, state::text AS state, assignee_user_id
         FROM operator_cases WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(db_error)?;
    Ok(match row {
        Some(row) => Some(CaseRow {
            id: uuid_of(&row, "id")?,
            case_number: int_of(&row, "case_number")?,
            created_at: naive_utc(row.try_get("created_at").map_err(db_error)?),
            kind: text_of(&row, "kind")?,
            case_type: opt_text(&row, "case_type")?,
            attempt_id: opt_uuid(&row, "attempt_id")?,
            reconciliation_item_id: opt_uuid(&row, "reconciliation_item_id")?,
            subject_key: opt_text(&row, "subject_key")?,
            subject_label: opt_text(&row, "subject_label")?,
            state: text_of(&row, "state")?,
            assignee_user_id: opt_uuid(&row, "assignee_user_id")?,
        }),
        None => None,
    })
}

fn case_definition_code(case_row: &CaseRow) -> pg_workers::cases::CaseTypeDefinition {
    pg_workers::cases::case_type_for_subject(
        case_row.subject_key.as_deref().unwrap_or_default(),
        case_kind(&case_row.kind),
        case_row.attempt_id.is_some(),
        case_row.reconciliation_item_id.is_some(),
    )
}

fn case_code(case_row: &CaseRow) -> String {
    case_row
        .case_type
        .clone()
        .unwrap_or_else(|| case_definition_code(case_row).code.to_owned())
}

async fn valid_assignee(pool: &PgPool, user_id: Uuid) -> Result<(), ApiError> {
    let user = sqlx::query("SELECT status::text AS status, merchant_id FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(db_error)?;
    match user {
        Some(user)
            if text_of(&user, "status")? == "ACTIVE"
                && opt_uuid(&user, "merchant_id")?.is_none() =>
        {
            Ok(())
        }
        _ => Err(ApiError::new(
            400,
            "INVALID_ASSIGNEE",
            "The assignee must be an active platform user",
        )),
    }
}

/// `PATCH /operator-cases/:id` (`admin.ts:12513`).
async fn case_patch_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 0)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["assigneeUserId", "state"])?;
    let has_assignee = body.get("assigneeUserId").is_some();
    let next_state = enum_field(&body, "state", &["OPEN", "IN_PROGRESS"], false)?;
    if !has_assignee && next_state.is_none() {
        return Err(ApiError::new(
            400,
            "NO_CHANGES",
            "At least one of assigneeUserId or state is required",
        ));
    }
    let assignee = optional_uuid(&body, "assigneeUserId")?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let current = fetch_case(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "OPERATOR_CASE_NOT_FOUND",
            "The operator case does not exist",
        )
    })?;
    if current.state == "RESOLVED" || current.state == "PENDING_CHECKER" {
        return Err(ApiError::new(
            409,
            "OPERATOR_CASE_NOT_EDITABLE",
            format!(
                "The case is '{}' and cannot be reassigned or moved",
                current.state
            ),
        ));
    }
    if let Some(assignee) = assignee {
        valid_assignee(&pool, assignee).await?;
    }
    let state_next = next_state.clone().unwrap_or_else(|| current.state.clone());
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query(
        "UPDATE operator_cases SET
            assignee_user_id = CASE WHEN $2 THEN $3 ELSE assignee_user_id END,
            state = $4::\"OperatorCaseState\", updated_at = $5
         WHERE id = $1 RETURNING state::text AS state, assignee_user_id",
    )
    .bind(id)
    .bind(has_assignee)
    .bind(assignee)
    .bind(&state_next)
    .bind(naive(now))
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        if has_assignee {
            "OPERATOR_CASE_ASSIGNED"
        } else {
            "OPERATOR_CASE_STATE_CHANGED"
        },
        "OPERATOR_CASE",
        &id.to_string(),
        json!({ "state": current.state.clone(), "assigneeUserId": current.assignee_user_id.map(|id| id.to_string()) }),
        json!({ "state": state_next.clone(), "assigneeUserId": assignee.map(|id| id.to_string()) }),
    )
    .await?;
    if has_assignee {
        append_case_event(
            &mut tx,
            id,
            if assignee.is_some() {
                "ASSIGNED"
            } else {
                "UNASSIGNED"
            },
            &assignee.map_or_else(
                || "Assignment cleared".to_owned(),
                |assignee| format!("Assigned to {assignee}"),
            ),
            "USER",
            Some(actor.id),
            Some(json!({ "assigneeUserId": assignee.map(|id| id.to_string()) })),
            now,
        )
        .await?;
    }
    if let Some(requested) = &next_state {
        if requested != &current.state {
            append_case_event(
                &mut tx,
                id,
                if requested == "IN_PROGRESS" {
                    "ACKNOWLEDGED"
                } else {
                    "STATE_CHANGED"
                },
                &format!("State changed from {} to {}", current.state, requested),
                "USER",
                Some(actor.id),
                None,
                now,
            )
            .await?;
        }
    }
    tx.commit().await.map_err(db_error)?;
    let row = sqlx::query(
        "SELECT state::text AS state, assignee_user_id FROM operator_cases WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .map_err(db_error)?;
    Ok(common::json_ok(&json!({
        "id": id.to_string(),
        "state": text_of(&row, "state")?,
        "assigneeUserId": opt_uuid(&row, "assignee_user_id")?.map(|id| id.to_string()),
    })))
}

/// `POST /operator-cases/:id/acknowledge` (`admin.ts:12595`).
async fn case_acknowledge_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["notes", "reason"])?;
    let notes = optional_text(&body, "notes", 0, 2000)?;
    let reason = optional_text(&body, "reason", 0, 500)?;
    let pool = pool(state);
    let current = fetch_case(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "OPERATOR_CASE_NOT_FOUND",
            "The operator case does not exist",
        )
    })?;
    if current.state == "RESOLVED" {
        return Err(ApiError::new(
            409,
            "OPERATOR_CASE_ALREADY_RESOLVED",
            "The operator case is already resolved",
        ));
    }
    if current.state == "PENDING_CHECKER" {
        return Err(ApiError::new(
            409,
            "OPERATOR_CASE_APPROVAL_PENDING",
            "A resolution for this case is waiting for a checker",
        ));
    }
    if current.state == "IN_PROGRESS" {
        return Ok(common::json_ok(&json!({
            "id": id.to_string(),
            "state": "IN_PROGRESS",
        })));
    }
    let actor = actor(request, principal)?;
    let mut note = [reason.as_deref(), notes.as_deref()]
        .into_iter()
        .flatten()
        .filter(|value| !value.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" — ");
    note = note.chars().take(2000).collect();
    if note.is_empty() {
        note = "Case acknowledged".to_owned();
    }
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query("UPDATE operator_cases SET state = 'IN_PROGRESS', updated_at = $2 WHERE id = $1")
        .bind(id)
        .bind(naive(now))
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    append_case_event(
        &mut tx,
        id,
        "ACKNOWLEDGED",
        &note,
        "USER",
        Some(actor.id),
        Some(json!({ "reason": reason.clone(), "notes": notes.clone() })),
        now,
    )
    .await?;
    audit(
        &mut tx,
        state,
        &actor,
        "OPERATOR_CASE_ACKNOWLEDGED",
        "OPERATOR_CASE",
        &id.to_string(),
        json!({ "state": current.state }),
        json!({ "state": "IN_PROGRESS", "reason": reason, "notes": notes }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_ok(&json!({
        "id": id.to_string(),
        "state": "IN_PROGRESS",
    })))
}

/// `POST /operator-cases/:id/resolve` (`admin.ts:12641`).
async fn case_resolve_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(
        &body,
        &[
            "action",
            "reason",
            "notes",
            "providerReference",
            "settledAmount",
            "resolutionCode",
            "reference",
            "checklist",
        ],
    )?;
    let action = enum_field(&body, "action", OPERATOR_CASE_ACTIONS, true)?
        .unwrap_or_else(|| "CLOSE_CASE".to_owned());
    let reason = required_text(&body, "reason", 3, 500)?;
    let notes = optional_text(&body, "notes", 0, 2000)?;
    let provider_reference = optional_text(&body, "providerReference", 1, 191)?;
    let settled_amount = optional_text(&body, "settledAmount", 1, 20)?;
    if let Some(amount) = &settled_amount {
        if Decimal::from_str_exact(amount).is_err() {
            return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
        }
    }
    let resolution_code = enum_field(&body, "resolutionCode", RESOLUTION_CODES, false)?;
    let reference = optional_text(&body, "reference", 1, 191)?;
    let checklist: Vec<String> = enum_string_array(
        &body,
        "checklist",
        &[
            "EVIDENCE_REVIEWED",
            "ATTEMPT_STATUS_VERIFIED",
            "OUTCOME_DOCUMENTED",
            "CHECKER_REQUIREMENT_CONFIRMED",
        ],
        10,
    )?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let case_row = fetch_case(&pool, id).await?.ok_or_else(|| {
        ApiError::new(
            404,
            "OPERATOR_CASE_NOT_FOUND",
            "The operator case does not exist",
        )
    })?;
    if case_row.state == "RESOLVED" {
        return Err(ApiError::new(
            409,
            "OPERATOR_CASE_ALREADY_RESOLVED",
            "The operator case is already resolved",
        ));
    }
    if let Some(pending) = sqlx::query(
        "SELECT id FROM approval_requests WHERE subject_type = 'OPERATOR_CASE' AND subject_id = $1
           AND state = 'PENDING_REVIEW' LIMIT 1",
    )
    .bind(id.to_string())
    .fetch_optional(&pool)
    .await
    .map_err(db_error)?
    {
        return Err(ApiError::new(
            409,
            "OPERATOR_CASE_APPROVAL_PENDING",
            "A resolution for this case is already waiting for a checker",
        )
        .with_details(json!({ "approvalRequestId": uuid_of(&pending, "id")?.to_string() })));
    }
    let code = case_code(&case_row);
    if !case_actions(&code).contains(&action.as_str()) {
        return Err(ApiError::new(
            409,
            "CASE_ACTION_NOT_ALLOWED",
            format!("The '{code}' case does not allow '{action}'"),
        )
        .with_details(json!({ "allowedActions": case_actions(&code) })));
    }
    let attempt = sqlx::query(
        "SELECT a.id, a.reference, a.status::text AS status, a.terminal_at
         FROM payment_attempts a WHERE a.id = (SELECT attempt_id FROM operator_cases WHERE id = $1)",
    )
    .bind(id)
    .fetch_optional(&pool)
    .await
    .map_err(db_error)?;
    let attempt_terminal = attempt
        .as_ref()
        .map(|row| opt_naive(row, "terminal_at").map(|value| value.is_some()))
        .transpose()?
        .unwrap_or(false);
    if action != "CLOSE_CASE" && attempt.is_none() {
        return Err(ApiError::new(
            409,
            "CASE_HAS_NO_ATTEMPT",
            "This action requires a linked payment attempt",
        ));
    }
    if action == "CLOSE_CASE" && attempt.is_none() && resolution_code.is_none() {
        return Err(ApiError::new(
            400,
            "RESOLUTION_CODE_REQUIRED",
            "Closing a non-payment case requires a resolution code",
        ));
    }
    if action == "MARK_SUCCEEDED" && provider_reference.is_none() {
        return Err(ApiError::new(
            400,
            "PROVIDER_REFERENCE_REQUIRED",
            "A provider reference is required to resolve a case as succeeded",
        ));
    }
    if action == "CLOSE_CASE" && attempt.is_some() && !attempt_terminal {
        return Err(ApiError::new(
            409,
            "ATTEMPT_OUTCOME_REQUIRED",
            "The linked attempt is still open; resolve it as succeeded or failed instead of closing the case",
        ));
    }
    let case_ref = case_reference(case_row.case_number, case_row.created_at);
    let subject_reference = {
        let attempt_reference = attempt
            .as_ref()
            .and_then(|row| opt_text(row, "reference").ok().flatten());
        let recon = sqlx::query(
            "SELECT ri.our_reference, ri.provider_reference FROM reconciliation_items ri
             WHERE ri.id = (SELECT reconciliation_item_id FROM operator_cases WHERE id = $1)",
        )
        .bind(id)
        .fetch_optional(&pool)
        .await
        .map_err(db_error)?;
        attempt_reference
            .or_else(|| {
                recon
                    .as_ref()
                    .and_then(|row| opt_text(row, "our_reference").ok().flatten())
            })
            .or_else(|| {
                recon
                    .as_ref()
                    .and_then(|row| opt_text(row, "provider_reference").ok().flatten())
            })
            .unwrap_or_else(|| id.to_string())
    };
    let payload_diff = json!({
        "action": action.clone(),
        "caseType": code.clone(),
        "reason": reason.clone(),
        "notes": notes.clone(),
        "providerReference": provider_reference.clone(),
        "settledAmount": settled_amount.clone(),
        "resolutionCode": resolution_code.clone().or_else(|| {
            if action == "CLOSE_CASE" && attempt.is_none() {
                Some("FIXED_AT_SOURCE".to_owned())
            } else {
                None
            }
        }),
        "reference": reference.clone(),
        "caseId": case_row.id.to_string(),
        "caseRef": case_ref,
        "subjectRef": subject_reference,
        "subjectLabel": case_row
            .subject_label
            .clone()
            .unwrap_or_else(|| format!("operatorCase.type.{code}")),
        "attemptId": attempt.as_ref().and_then(|row| opt_uuid(row, "id").ok().flatten()).map(|id| id.to_string()),
        "attemptReference": attempt.as_ref().and_then(|row| opt_text(row, "reference").ok().flatten()),
        "proposedAt": iso_utc(now_utc()),
        "checklist": checklist.clone(),
    });
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    let approval_id = create_approval_on(
        &mut tx,
        actor.id,
        ApprovalSubjectType::OperatorCase.as_str(),
        &case_row.id.to_string(),
        payload_diff.clone(),
        None,
        "STANDARD",
        None,
        Some(now + Duration::days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    sqlx::query(
        "UPDATE operator_cases SET state = 'PENDING_CHECKER', approval_request_id = $2, updated_at = $3 WHERE id = $1",
    )
    .bind(id)
    .bind(approval_id)
    .bind(naive(now))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    write_audit_with_approval_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "OPERATOR_CASE_RESOLUTION_PROPOSED",
        "OPERATOR_CASE",
        &id.to_string(),
        json!({ "state": case_row.state }),
        json!({
            "state": "PENDING_CHECKER",
            "approvalRequestId": approval_id.to_string(),
            "action": action,
            "checklist": payload_diff.get("checklist").cloned().unwrap_or_else(|| json!([])),
        }),
        Some(approval_id),
    )
    .await?;
    append_case_event(
        &mut tx,
        id,
        "RESOLUTION_PROPOSED",
        &format!("{action} proposed: {reason}"),
        "USER",
        Some(actor.id),
        Some(json!({
            "action": action.clone(),
            "resolutionCode": payload_diff.get("resolutionCode").cloned().unwrap_or(Value::Null),
            "approvalRequestId": approval_id.to_string(),
        })),
        now,
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_response(
        ntex::http::StatusCode::ACCEPTED,
        &json!({
            "status": "PENDING_CHECKER",
            "caseId": id.to_string(),
            "approvalRequestId": approval_id.to_string(),
        }),
    ))
}

/// `POST /operator-cases/bulk-state` (`admin.ts:12433`).
async fn case_ids(body: &Value) -> Result<Vec<Uuid>, ApiError> {
    let values = string_array(body, "caseIds", 200)?;
    if values.is_empty() {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    }
    let mut seen = BTreeSet::new();
    let mut output = Vec::new();
    for value in values {
        let id = Uuid::parse_str(&value)
            .map_err(|_| ApiError::new(400, "INVALID_BODY", "Invalid request data"))?;
        if seen.insert(id) {
            output.push(id);
        }
    }
    Ok(output)
}

pub(crate) async fn case_bulk_state_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["caseIds", "state", "reason", "checklist"])?;
    let ids = case_ids(&body).await?;
    let state_next = enum_field(&body, "state", &["OPEN", "IN_PROGRESS"], true)?
        .unwrap_or_else(|| "IN_PROGRESS".to_owned());
    let reason = optional_text(&body, "reason", 0, 500)?;
    let checklist: Vec<String> = enum_string_array(
        &body,
        "checklist",
        &[
            "CASE_SCOPE_CONFIRMED",
            "STATE_IMPACT_REVIEWED",
            "SLA_IMPACT_REVIEWED",
            "NOTIFICATION_PLANNED",
        ],
        10,
    )?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let rows = sqlx::query(
        "SELECT id, state::text AS state, assignee_user_id FROM operator_cases WHERE id = ANY($1)",
    )
    .bind(ids.as_slice())
    .fetch_all(&pool)
    .await
    .map_err(db_error)?;
    let mut found: BTreeMap<Uuid, (String, Option<Uuid>)> = BTreeMap::new();
    for row in &rows {
        found.insert(
            uuid_of(row, "id")?,
            (text_of(row, "state")?, opt_uuid(row, "assignee_user_id")?),
        );
    }
    let mut results = Vec::new();
    let mut updated = 0_i64;
    let mut skipped = 0_i64;
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    // Validate the whole request first, then change every eligible case with one statement; the
    // audit row and timeline event stay per case (they carry the from/to values).
    let mut eligible: Vec<(Uuid, String, Option<Uuid>)> = Vec::new();
    for id in &ids {
        let Some((current, assignee)) = found.get(id) else {
            skipped += 1;
            results.push(json!({"caseId": id.to_string(), "status": "SKIPPED", "reason": "OPERATOR_CASE_NOT_FOUND"}));
            continue;
        };
        if current == "RESOLVED" || current == "PENDING_CHECKER" {
            skipped += 1;
            results.push(json!({"caseId": id.to_string(), "status": "SKIPPED", "reason": "OPERATOR_CASE_NOT_EDITABLE"}));
            continue;
        }
        if current == &state_next {
            skipped += 1;
            results.push(json!({"caseId": id.to_string(), "status": "SKIPPED", "reason": "ALREADY_IN_STATE"}));
            continue;
        }
        eligible.push((*id, current.clone(), *assignee));
        results.push(json!({"caseId": id.to_string(), "status": "UPDATED"}));
    }
    if !eligible.is_empty() {
        sqlx::query(
            "UPDATE operator_cases SET state = $2::\"OperatorCaseState\", updated_at = $3
              WHERE id = ANY($1)",
        )
        .bind(eligible.iter().map(|(id, _, _)| *id).collect::<Vec<_>>())
        .bind(&state_next)
        .bind(naive(now))
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    }
    for (id, current, assignee) in &eligible {
        audit(
            &mut tx,
            state,
            &actor,
            "OPERATOR_CASE_STATE_CHANGED",
            "OPERATOR_CASE",
            &id.to_string(),
            json!({ "state": current, "assigneeUserId": assignee.map(|value| value.to_string()) }),
            json!({ "state": state_next.clone(), "assigneeUserId": assignee.map(|value| value.to_string()), "reason": reason.clone(), "checklist": checklist.clone() }),
        )
        .await?;
        append_case_event(
            &mut tx,
            *id,
            if state_next == "IN_PROGRESS" {
                "ACKNOWLEDGED"
            } else {
                "STATE_CHANGED"
            },
            &format!("State changed from {current} to {state_next}"),
            "USER",
            Some(actor.id),
            Some(json!({ "from": current, "to": state_next, "reason": reason.clone() })),
            now,
        )
        .await?;
        updated += 1;
    }
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_ok(&json!({
        "requested": ids.len(),
        "updated": updated,
        "skipped": skipped,
        "results": results,
    })))
}

/// `POST /operator-cases/bulk-assign` (`admin.ts:12343`).
pub(crate) async fn case_bulk_assign_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["caseIds", "assigneeUserId", "reason", "checklist"])?;
    if !body
        .as_object()
        .is_some_and(|map| map.contains_key("assigneeUserId"))
    {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    }
    let ids = case_ids(&body).await?;
    let assignee = optional_uuid(&body, "assigneeUserId")?;
    let reason = optional_text(&body, "reason", 0, 500)?;
    let checklist: Vec<String> = enum_string_array(
        &body,
        "checklist",
        &[
            "ASSIGNEE_VERIFIED",
            "WORKLOAD_REVIEWED",
            "NOTIFICATION_PLANNED",
            "CASE_SCOPE_CONFIRMED",
        ],
        10,
    )?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    if let Some(assignee) = assignee {
        valid_assignee(&pool, assignee).await?;
    }
    let rows = sqlx::query(
        "SELECT id, state::text AS state, assignee_user_id FROM operator_cases WHERE id = ANY($1)",
    )
    .bind(ids.as_slice())
    .fetch_all(&pool)
    .await
    .map_err(db_error)?;
    let mut found: BTreeMap<Uuid, (String, Option<Uuid>)> = BTreeMap::new();
    for row in &rows {
        found.insert(
            uuid_of(row, "id")?,
            (text_of(row, "state")?, opt_uuid(row, "assignee_user_id")?),
        );
    }
    let mut results = Vec::new();
    let mut assigned = 0_i64;
    let mut skipped = 0_i64;
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    // Validate the whole request, assign every eligible case with one statement, then keep the
    // audit row and timeline event per case (they carry the previous assignee).
    let mut eligible: Vec<(Uuid, String, Option<Uuid>)> = Vec::new();
    for id in &ids {
        let Some((current, current_assignee)) = found.get(id) else {
            skipped += 1;
            results.push(json!({"caseId": id.to_string(), "status": "SKIPPED", "reason": "OPERATOR_CASE_NOT_FOUND"}));
            continue;
        };
        if current == "RESOLVED" || current == "PENDING_CHECKER" {
            skipped += 1;
            results.push(json!({"caseId": id.to_string(), "status": "SKIPPED", "reason": "OPERATOR_CASE_NOT_EDITABLE"}));
            continue;
        }
        eligible.push((*id, current.clone(), *current_assignee));
        results.push(json!({"caseId": id.to_string(), "status": "ASSIGNED"}));
    }
    if !eligible.is_empty() {
        sqlx::query(
            "UPDATE operator_cases SET assignee_user_id = $2, updated_at = $3
              WHERE id = ANY($1)",
        )
        .bind(eligible.iter().map(|(id, _, _)| *id).collect::<Vec<_>>())
        .bind(assignee)
        .bind(naive(now))
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    }
    for (id, current, current_assignee) in &eligible {
        audit(
            &mut tx,
            state,
            &actor,
            "OPERATOR_CASE_ASSIGNED",
            "OPERATOR_CASE",
            &id.to_string(),
            json!({ "state": current, "assigneeUserId": current_assignee.map(|value| value.to_string()) }),
            json!({ "state": current, "assigneeUserId": assignee.map(|value| value.to_string()), "reason": reason.clone(), "checklist": checklist.clone() }),
        )
        .await?;
        append_case_event(
            &mut tx,
            *id,
            if assignee.is_some() { "ASSIGNED" } else { "UNASSIGNED" },
            &assignee.map_or_else(
                || "Assignment cleared".to_owned(),
                |assignee| format!("Assigned to {assignee}"),
            ),
            "USER",
            Some(actor.id),
            Some(json!({ "assigneeUserId": assignee.map(|value| value.to_string()), "reason": reason.clone() })),
            now,
        )
        .await?;
        assigned += 1;
    }
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_ok(&json!({
        "requested": ids.len(),
        "assigned": assigned,
        "skipped": skipped,
        "results": results,
    })))
}

/// `POST /operator-cases/bulk-inquire` (`admin.ts:12220`).
async fn case_bulk_inquire_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["caseIds", "reason", "checklist"])?;
    let ids = case_ids(&body).await?;
    let reason = optional_text(&body, "reason", 0, 500)?;
    let checklist: Vec<String> = enum_string_array(
        &body,
        "checklist",
        &[
            "ELIGIBILITY_REVIEWED",
            "ATTEMPT_STATUS_VERIFIED",
            "GATEWAY_SUPPORT_CONFIRMED",
            "INQUIRY_SCOPE_CONFIRMED",
        ],
        10,
    )?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let rows = sqlx::query(
        "SELECT c.id, c.state::text AS state, c.attempt_id, a.reference AS attempt_reference,
                a.status::text AS attempt_status, a.terminal_at, a.next_check_at,
                COALESCE(gs.supports_status_check, false) AS supports_status_check,
                ri.our_reference AS recon_our_reference, ri.provider_reference AS recon_provider_reference
         FROM operator_cases c
         LEFT JOIN payment_attempts a ON a.id = c.attempt_id
         LEFT JOIN gateway_settings gs ON gs.gateway_version_id = a.gateway_version_id
         LEFT JOIN reconciliation_items ri ON ri.id = c.reconciliation_item_id
         WHERE c.id = ANY($1)",
    )
    .bind(ids.as_slice())
    .fetch_all(&pool)
    .await
    .map_err(db_error)?;
    let mut by_id: BTreeMap<Uuid, &sqlx::postgres::PgRow> = BTreeMap::new();
    for row in &rows {
        by_id.insert(uuid_of(row, "id")?, row);
    }
    let mut results = Vec::new();
    let mut scheduled = 0_i64;
    let mut skipped = 0_i64;
    for id in &ids {
        let Some(row) = by_id.get(id) else {
            skipped += 1;
            results.push(json!({
                "caseId": id.to_string(),
                "status": "SKIPPED",
                "reason": "CASE_NOT_FOUND",
                "message": inquiry_skip_message("CASE_NOT_FOUND"),
            }));
            continue;
        };
        let attempt_id = opt_uuid(row, "attempt_id")?;
        let attempt_reference = opt_text(row, "attempt_reference")?;
        let attempt_status = opt_text(row, "attempt_status")?;
        let terminal = opt_naive(row, "terminal_at")?.is_some();
        let supports = bool_of(row, "supports_status_check")?;
        let case_state = text_of(row, "state")?;
        let case_ref = attempt_reference
            .clone()
            .or_else(|| opt_text(row, "recon_our_reference").ok().flatten())
            .or_else(|| opt_text(row, "recon_provider_reference").ok().flatten())
            .unwrap_or_else(|| id.to_string());
        let (reason_code, eligible) = inquiry_eligibility(
            Some(&case_state),
            attempt_status.as_deref(),
            terminal,
            supports,
        );
        if !eligible {
            skipped += 1;
            results.push(json!({
                "caseId": id.to_string(),
                "caseRef": case_ref,
                "attemptId": attempt_id.map(|value| value.to_string()),
                "attemptReference": attempt_reference,
                "status": "SKIPPED",
                "reason": reason_code,
                "message": inquiry_skip_message(reason_code),
            }));
            continue;
        }
        match schedule_case_inquiry(
            state,
            &pool,
            *id,
            attempt_id.unwrap_or_default(),
            &case_state,
            opt_naive(row, "next_check_at")?.map(naive_utc),
            &actor,
            reason.as_deref(),
            &checklist,
        )
        .await
        {
            Ok(schedule_id) => {
                scheduled += 1;
                results.push(json!({
                    "caseId": id.to_string(),
                    "caseRef": case_ref,
                    "attemptId": attempt_id.map(|value| value.to_string()),
                    "attemptReference": attempt_reference,
                    "scheduleId": schedule_id.to_string(),
                    "status": "SCHEDULED",
                    "reason": "ELIGIBLE",
                    "message": "Gateway inquiry scheduled",
                }));
            }
            Err(value) => {
                skipped += 1;
                results.push(json!({
                    "caseId": id.to_string(),
                    "caseRef": case_ref,
                    "attemptId": attempt_id.map(|value| value.to_string()),
                    "attemptReference": attempt_reference,
                    "status": "SKIPPED",
                    "reason": value.code,
                    "message": value.message,
                }));
            }
        }
    }
    audit_pool(
        &pool,
        state,
        &actor,
        "OPERATOR_CASE_BULK_INQUIRY",
        "OPERATOR_CASE",
        "bulk-inquiry",
        json!({}),
        json!({ "requested": ids.len(), "scheduled": scheduled, "skipped": skipped, "checklist": checklist }),
    )
    .await?;
    Ok(common::json_ok(&json!({
        "requested": ids.len(),
        "scheduled": scheduled,
        "skipped": skipped,
        "results": results,
    })))
}

/// `scheduleOperatorCaseInquiry` (`admin.ts:11528`).
#[allow(clippy::too_many_arguments)]
async fn schedule_case_inquiry(
    state: &AppState,
    pool: &PgPool,
    case_id: Uuid,
    attempt_id: Uuid,
    case_state: &str,
    previous_next_check_at: Option<DateTime<Utc>>,
    actor: &AuditActor,
    reason: Option<&str>,
    checklist: &[String],
) -> Result<Uuid, ApiError> {
    let existing = sqlx::query(
        "SELECT id, status::text AS status, reason, checklist FROM gateway_inquiry_schedules
         WHERE attempt_id = $1 AND status::text IN ('SCHEDULED','RUNNING','RETRYING')
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(attempt_id)
    .fetch_optional(pool)
    .await
    .map_err(db_error)?;
    if let Some(existing) = &existing {
        if text_of(existing, "status")? == "RUNNING" {
            return Err(ApiError::new(
                409,
                "INQUIRY_ALREADY_RUNNING",
                "An inquiry is already running for this attempt",
            ));
        }
    }
    let now = now_utc();
    let next_check_at = now + Duration::seconds(1);
    let mut tx = pool.begin().await.map_err(db_error)?;
    let changed = sqlx::query(
        "UPDATE payment_attempts SET status = 'VERIFYING', next_check_at = $2, updated_at = $3
         WHERE id = $1 AND terminal_at IS NULL AND status::text IN ('UNKNOWN','VERIFYING')",
    )
    .bind(attempt_id)
    .bind(naive(next_check_at))
    .bind(naive(now))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    if changed.rows_affected() == 0 {
        return Err(ApiError::new(
            409,
            "ATTEMPT_NOT_INQUIRABLE",
            "The payment attempt changed state before the inquiry could be scheduled",
        ));
    }
    sqlx::query("UPDATE operator_cases SET state = 'IN_PROGRESS', updated_at = $2 WHERE id = $1 AND state::text IN ('OPEN','IN_PROGRESS')")
        .bind(case_id)
        .bind(naive(now))
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    let schedule_id = match &existing {
        Some(existing) => {
            let id = uuid_of(existing, "id")?;
            let existing_reason = opt_text(existing, "reason")?;
            let existing_checklist = opt_json(existing, "checklist")?;
            sqlx::query(
                "UPDATE gateway_inquiry_schedules SET operator_case_id = $2, status = 'SCHEDULED',
                    scheduled_by_user_id = $3, reason = $4, checklist = $5::jsonb, window_started_at = $6,
                    next_run_at = $6, last_error = NULL, updated_at = $6 WHERE id = $1",
            )
            .bind(id)
            .bind(case_id)
            .bind(actor.id)
            .bind(reason.or(existing_reason.as_deref()))
            .bind(if checklist.is_empty() {
                existing_checklist
            } else {
                Some(Value::Array(checklist.iter().cloned().map(Value::String).collect()))
            })
            .bind(naive(next_check_at))
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
            id
        }
        None => {
            let id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO gateway_inquiry_schedules (id, created_at, updated_at, attempt_id, operator_case_id,
                    source, status, scheduled_by_user_id, reason, checklist, previous_next_check_at,
                    window_started_at, next_run_at)
                 VALUES ($1, $2, $2, $3, $4, 'OPERATOR_CASE', 'SCHEDULED', $5, $6, $7::jsonb, $8, $2, $2)",
            )
            .bind(id)
            .bind(naive(now))
            .bind(attempt_id)
            .bind(case_id)
            .bind(actor.id)
            .bind(reason)
            .bind(Value::Array(checklist.iter().cloned().map(Value::String).collect()))
            .bind(previous_next_check_at.map(naive))
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
            id
        }
    };
    audit(
        &mut tx,
        state,
        actor,
        "OPERATOR_CASE_INQUIRY_SCHEDULED",
        "OPERATOR_CASE",
        &case_id.to_string(),
        json!({ "state": case_state }),
        json!({
            "state": "IN_PROGRESS",
            "attemptId": attempt_id.to_string(),
            "scheduleId": schedule_id.to_string(),
            "nextCheckAt": iso_utc(next_check_at),
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(schedule_id)
}

// ---------------------------------------------------------------- incidents

const INCIDENT_PROJECTION: &str = "i.id, i.created_at, i.updated_at, i.reference, i.title, i.summary,
    i.category::text AS category, i.severity::text AS severity, i.status::text AS status,
    i.impact_scope::text AS impact_scope, i.detected_at, i.declared_at, i.contained_at, i.resolved_at,
    i.closed_at, i.commander_user_id, i.reporter_user_id, to_jsonb(i.affected_services) AS affected_services,
    to_jsonb(i.affected_merchant_ids) AS affected_merchant_ids, to_jsonb(i.affected_attempt_ids) AS affected_attempt_ids,
    i.regulators_notified, i.regulatory_report_id, i.postmortem_required, i.postmortem_due_at,
    i.root_cause, i.postmortem_summary, i.postmortem_json, i.closed_by_user_id";

fn status_of(value: &str) -> Result<IncidentStatus, ApiError> {
    match value {
        "DETECTED" => Ok(IncidentStatus::Detected),
        "TRIAGED" => Ok(IncidentStatus::Triaged),
        "DECLARED" => Ok(IncidentStatus::Declared),
        "CONTAINED" => Ok(IncidentStatus::Contained),
        "MONITORING" => Ok(IncidentStatus::Monitoring),
        "RESOLVED" => Ok(IncidentStatus::Resolved),
        "POSTMORTEM" => Ok(IncidentStatus::Postmortem),
        "CLOSED" => Ok(IncidentStatus::Closed),
        _ => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

fn severity_of(value: &str) -> Result<IncidentSeverity, ApiError> {
    match value {
        "SEV1" => Ok(IncidentSeverity::Sev1),
        "SEV2" => Ok(IncidentSeverity::Sev2),
        "SEV3" => Ok(IncidentSeverity::Sev3),
        "SEV4" => Ok(IncidentSeverity::Sev4),
        _ => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

fn category_of(value: &str) -> Result<IncidentCategory, ApiError> {
    match value {
        "AVAILABILITY" => Ok(IncidentCategory::Availability),
        "DATA_INTEGRITY" => Ok(IncidentCategory::DataIntegrity),
        "SECURITY" => Ok(IncidentCategory::Security),
        "FRAUD" => Ok(IncidentCategory::Fraud),
        "COMPLIANCE" => Ok(IncidentCategory::Compliance),
        "THIRD_PARTY" => Ok(IncidentCategory::ThirdParty),
        "PAYMENT_PROCESSING" => Ok(IncidentCategory::PaymentProcessing),
        _ => Ok(IncidentCategory::Other),
    }
}

/// `incidentRef`.
fn incident_ref() -> String {
    let random = Uuid::new_v4().into_bytes();
    format!(
        "INC-{}-{:02X}{:02X}{:02X}",
        Utc::now().format("%Y%m%d"),
        random[0],
        random[1],
        random[2]
    )
}

fn incident_error(value: pg_compliance::incidents::IncidentError) -> ApiError {
    ApiError::new(value.status(), value.code(), value.to_string())
}

fn ts_column(row: &sqlx::postgres::PgRow, column: &str) -> Result<Value, ApiError> {
    Ok(ts(opt_naive(row, column)?.map(naive_utc)))
}

fn incident_base(row: &sqlx::postgres::PgRow) -> Result<Value, ApiError> {
    Ok(json!({
        "id": uuid_of(row, "id")?.to_string(),
        "createdAt": ts_column(row, "created_at")?,
        "updatedAt": ts_column(row, "updated_at")?,
        "reference": text_of(row, "reference")?,
        "title": text_of(row, "title")?,
        "summary": opt_text(row, "summary")?,
        "category": text_of(row, "category")?,
        "severity": text_of(row, "severity")?,
        "status": text_of(row, "status")?,
        "impactScope": text_of(row, "impact_scope")?,
        "detectedAt": ts_column(row, "detected_at")?,
        "declaredAt": ts_column(row, "declared_at")?,
        "containedAt": ts_column(row, "contained_at")?,
        "resolvedAt": ts_column(row, "resolved_at")?,
        "closedAt": ts_column(row, "closed_at")?,
        "commanderUserId": opt_uuid(row, "commander_user_id")?.map(|value| value.to_string()),
        "reporterUserId": opt_uuid(row, "reporter_user_id")?.map(|value| value.to_string()),
        "affectedServices": json_of(row, "affected_services")?,
        "affectedMerchantIds": json_of(row, "affected_merchant_ids")?,
        "affectedAttemptIds": json_of(row, "affected_attempt_ids")?,
        "regulatorsNotified": bool_of(row, "regulators_notified")?,
        "regulatoryReportId": opt_uuid(row, "regulatory_report_id")?.map(|value| value.to_string()),
        "postmortemRequired": bool_of(row, "postmortem_required")?,
        "postmortemDueAt": ts_column(row, "postmortem_due_at")?,
        "rootCause": opt_text(row, "root_cause")?,
        "postmortemSummary": opt_text(row, "postmortem_summary")?,
        "postmortemJson": opt_json(row, "postmortem_json")?,
        "closedByUserId": opt_uuid(row, "closed_by_user_id")?.map(|value| value.to_string()),
    }))
}

async fn incident_user_labels(
    pool: &PgPool,
    ids: &BTreeSet<Uuid>,
) -> Result<BTreeMap<Uuid, (String, String)>, ApiError> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let values: Vec<Uuid> = ids.iter().copied().collect();
    let rows =
        sqlx::query("SELECT id, email, phone, role::text AS role FROM users WHERE id = ANY($1)")
            .bind(values.as_slice())
            .fetch_all(pool)
            .await
            .map_err(db_error)?;
    let mut map = BTreeMap::new();
    for row in &rows {
        let id = uuid_of(row, "id")?;
        let email = opt_text(row, "email")?;
        let phone = opt_text(row, "phone")?;
        let label = email.clone().or(phone).unwrap_or_else(|| id.to_string());
        map.insert(id, (label, text_of(row, "role")?));
    }
    Ok(map)
}

fn label_of(labels: &BTreeMap<Uuid, (String, String)>, id: Option<Uuid>) -> Value {
    match id {
        Some(id) => Value::String(
            labels
                .get(&id)
                .map(|(label, _)| label.clone())
                .unwrap_or_else(|| id.to_string()),
        ),
        None => Value::Null,
    }
}

async fn incident_timeline_json(
    pool: &PgPool,
    incident_id: Uuid,
) -> Result<(Vec<Value>, BTreeSet<Uuid>), ApiError> {
    let rows = sqlx::query(
        "SELECT id, created_at, incident_id, occurred_at, type::text AS type, actor_user_id, actor_name,
                summary, detail_json
         FROM incident_timeline_entries WHERE incident_id = $1 ORDER BY occurred_at DESC LIMIT 500",
    )
    .bind(incident_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut ids = BTreeSet::new();
    let mut output = Vec::with_capacity(rows.len());
    for row in &rows {
        let actor_user_id = opt_uuid(row, "actor_user_id")?;
        if let Some(id) = actor_user_id {
            ids.insert(id);
        }
        output.push(json!({
            "id": uuid_of(row, "id")?.to_string(),
            "createdAt": ts_column(row, "created_at")?,
            "incidentId": uuid_of(row, "incident_id")?.to_string(),
            "occurredAt": ts_column(row, "occurred_at")?,
            "type": text_of(row, "type")?,
            "actorUserId": actor_user_id.map(|value| value.to_string()),
            "actorName": opt_text(row, "actor_name")?,
            "summary": text_of(row, "summary")?,
            "detailJson": opt_json(row, "detail_json")?,
        }));
    }
    Ok((output, ids))
}

async fn incident_responders_json(
    pool: &PgPool,
    incident_id: Uuid,
) -> Result<(Vec<Value>, BTreeSet<Uuid>), ApiError> {
    let rows = sqlx::query(
        "SELECT id, created_at, incident_id, user_id, name, role, is_commander, paged_at, acknowledged_at, released_at
         FROM incident_responders WHERE incident_id = $1 ORDER BY created_at ASC",
    )
    .bind(incident_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut ids = BTreeSet::new();
    let mut output = Vec::with_capacity(rows.len());
    for row in &rows {
        let user_id = opt_uuid(row, "user_id")?;
        if let Some(id) = user_id {
            ids.insert(id);
        }
        output.push(json!({
            "id": uuid_of(row, "id")?.to_string(),
            "createdAt": ts_column(row, "created_at")?,
            "incidentId": uuid_of(row, "incident_id")?.to_string(),
            "userId": user_id.map(|value| value.to_string()),
            "name": text_of(row, "name")?,
            "role": text_of(row, "role")?,
            "isCommander": bool_of(row, "is_commander")?,
            "pagedAt": ts_column(row, "paged_at")?,
            "acknowledgedAt": ts_column(row, "acknowledged_at")?,
            "releasedAt": ts_column(row, "released_at")?,
        }));
    }
    Ok((output, ids))
}

async fn incident_actions_json(
    pool: &PgPool,
    incident_id: Uuid,
) -> Result<(Vec<Value>, BTreeSet<Uuid>), ApiError> {
    let rows = sqlx::query(
        "SELECT id, created_at, updated_at, incident_id, title, owner_user_id, priority, status::text AS status,
                due_at, completed_at, notes
         FROM incident_action_items WHERE incident_id = $1
         ORDER BY status ASC, due_at ASC NULLS LAST",
    )
    .bind(incident_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut ids = BTreeSet::new();
    let mut output = Vec::with_capacity(rows.len());
    for row in &rows {
        let owner = opt_uuid(row, "owner_user_id")?;
        if let Some(id) = owner {
            ids.insert(id);
        }
        output.push(json!({
            "id": uuid_of(row, "id")?.to_string(),
            "createdAt": ts_column(row, "created_at")?,
            "updatedAt": ts_column(row, "updated_at")?,
            "incidentId": uuid_of(row, "incident_id")?.to_string(),
            "title": text_of(row, "title")?,
            "ownerUserId": owner.map(|value| value.to_string()),
            "priority": int_of(row, "priority")?,
            "status": text_of(row, "status")?,
            "dueAt": ts_column(row, "due_at")?,
            "completedAt": ts_column(row, "completed_at")?,
            "notes": opt_text(row, "notes")?,
        }));
    }
    Ok((output, ids))
}

async fn incident_links_json(pool: &PgPool, incident_id: Uuid) -> Result<Vec<Value>, ApiError> {
    let rows = sqlx::query(
        "SELECT id, created_at, incident_id, link_type::text AS link_type, target_id, label
         FROM incident_links WHERE incident_id = $1 ORDER BY created_at ASC",
    )
    .bind(incident_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    rows.iter()
        .map(|row| {
            Ok(json!({
                "id": uuid_of(row, "id")?.to_string(),
                "createdAt": ts_column(row, "created_at")?,
                "incidentId": uuid_of(row, "incident_id")?.to_string(),
                "linkType": text_of(row, "link_type")?,
                "targetId": text_of(row, "target_id")?,
                "label": opt_text(row, "label")?,
            }))
        })
        .collect()
}

async fn incident_communications_json(
    pool: &PgPool,
    incident_id: Uuid,
) -> Result<(Vec<Value>, BTreeSet<Uuid>), ApiError> {
    let rows = sqlx::query(
        "SELECT id, created_at, incident_id, channel::text AS channel, audience, subject, body, sent_at,
                sent_by_user_id, external_ref
         FROM incident_communications WHERE incident_id = $1 ORDER BY created_at DESC LIMIT 200",
    )
    .bind(incident_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut ids = BTreeSet::new();
    let mut output = Vec::with_capacity(rows.len());
    for row in &rows {
        let sender = opt_uuid(row, "sent_by_user_id")?;
        if let Some(id) = sender {
            ids.insert(id);
        }
        output.push(json!({
            "id": uuid_of(row, "id")?.to_string(),
            "createdAt": ts_column(row, "created_at")?,
            "incidentId": uuid_of(row, "incident_id")?.to_string(),
            "channel": text_of(row, "channel")?,
            "audience": text_of(row, "audience")?,
            "subject": text_of(row, "subject")?,
            "body": text_of(row, "body")?,
            "sentAt": ts_column(row, "sent_at")?,
            "sentByUserId": sender.map(|value| value.to_string()),
            "externalRef": opt_text(row, "external_ref")?,
        }));
    }
    Ok((output, ids))
}

/// The full detail view of `incidentViews([incident], true)`.
async fn incident_detail_json(pool: &PgPool, incident_id: Uuid) -> Result<Value, ApiError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {INCIDENT_PROJECTION} FROM incidents i WHERE i.id = $1"
    )))
    .bind(incident_id)
    .fetch_optional(pool)
    .await
    .map_err(db_error)?
    .ok_or_else(|| ApiError::new(404, "INCIDENT_NOT_FOUND", "The incident does not exist"))?;
    let mut base = incident_base(&row)?;
    let (timeline, mut ids) = incident_timeline_json(pool, incident_id).await?;
    let (responders, responder_ids) = incident_responders_json(pool, incident_id).await?;
    let (actions, action_ids) = incident_actions_json(pool, incident_id).await?;
    let links = incident_links_json(pool, incident_id).await?;
    let (communications, sender_ids) = incident_communications_json(pool, incident_id).await?;
    ids.extend(responder_ids);
    ids.extend(action_ids);
    ids.extend(sender_ids);
    for key in ["commanderUserId", "reporterUserId", "closedByUserId"] {
        if let Some(value) = base
            .get(key)
            .and_then(Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok())
        {
            ids.insert(value);
        }
    }
    let labels = incident_user_labels(pool, &ids).await?;
    let id_of = |value: Option<&Value>| -> Option<Uuid> {
        value
            .and_then(Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok())
    };
    let commander_name = label_of(&labels, id_of(base.get("commanderUserId")));
    let reporter_name = label_of(&labels, id_of(base.get("reporterUserId")));
    let closed_by_name = label_of(&labels, id_of(base.get("closedByUserId")));
    if let Some(map) = base.as_object_mut() {
        map.insert("commanderName".to_owned(), commander_name);
        map.insert("reporterName".to_owned(), reporter_name);
        map.insert("closedByName".to_owned(), closed_by_name);
        map.insert(
            "timeline".to_owned(),
            Value::Array(
                timeline
                    .into_iter()
                    .map(|mut entry| {
                        let actor = id_of(entry.get("actorUserId"));
                        if let Some(object) = entry.as_object_mut() {
                            if object.get("actorName").is_none_or(Value::is_null) {
                                object.insert("actorName".to_owned(), label_of(&labels, actor));
                            }
                        }
                        entry
                    })
                    .collect(),
            ),
        );
        map.insert(
            "responders".to_owned(),
            Value::Array(
                responders
                    .into_iter()
                    .map(|mut entry| {
                        let user = id_of(entry.get("userId"));
                        if let Some(object) = entry.as_object_mut() {
                            object.insert("userName".to_owned(), label_of(&labels, user));
                        }
                        entry
                    })
                    .collect(),
            ),
        );
        map.insert(
            "actions".to_owned(),
            Value::Array(
                actions
                    .into_iter()
                    .map(|mut entry| {
                        let owner = id_of(entry.get("ownerUserId"));
                        if let Some(object) = entry.as_object_mut() {
                            object.insert("ownerName".to_owned(), label_of(&labels, owner));
                        }
                        entry
                    })
                    .collect(),
            ),
        );
        map.insert("links".to_owned(), Value::Array(links));
        map.insert(
            "communications".to_owned(),
            Value::Array(
                communications
                    .into_iter()
                    .map(|mut entry| {
                        let sender = id_of(entry.get("sentByUserId"));
                        if let Some(object) = entry.as_object_mut() {
                            object.insert("sentByName".to_owned(), label_of(&labels, sender));
                        }
                        entry
                    })
                    .collect(),
            ),
        );
    }
    Ok(base)
}

/// `POST /incidents` (`admin.ts:21280`).
async fn incident_create_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    require_reporting(principal)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(
        &body,
        &[
            "title",
            "summary",
            "category",
            "severity",
            "impactScope",
            "detectedAt",
            "commanderUserId",
            "affectedServices",
            "affectedMerchantIds",
            "affectedAttemptIds",
            "regulatorsNotified",
        ],
    )?;
    let title = required_text(&body, "title", 3, 300)?;
    let summary = optional_text(&body, "summary", 0, 20_000)?;
    let category = enum_field(&body, "category", INCIDENT_CATEGORIES, false)?
        .unwrap_or_else(|| "OTHER".to_owned());
    let severity = enum_field(&body, "severity", INCIDENT_SEVERITIES, false)?
        .unwrap_or_else(|| "SEV3".to_owned());
    let impact_scope = enum_field(&body, "impactScope", INCIDENT_IMPACT_SCOPES, false)?
        .unwrap_or_else(|| "PLATFORM".to_owned());
    let detected_at = optional_instant(&body, "detectedAt")?.unwrap_or_else(now_utc);
    let commander = optional_uuid(&body, "commanderUserId")?;
    let services: Vec<String> = bounded_string_array(&body, "affectedServices", 100, 120)?;
    let merchant_ids = uuid_array(&body, "affectedMerchantIds", 500)?;
    let attempt_ids = uuid_array(&body, "affectedAttemptIds", 500)?;
    let regulators_notified = optional_bool(&body, "regulatorsNotified")?.unwrap_or(false);
    let postmortem_required = pg_compliance::incidents::incident_requires_postmortem(
        severity_of(&severity)?,
        category_of(&category)?,
    );
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let now = now_utc();
    let incident_id = pg_types::new_v7();
    let mut reference = incident_ref();
    for _ in 0..5 {
        let exists: i64 = sqlx::query_scalar("SELECT count(*) FROM incidents WHERE reference = $1")
            .bind(&reference)
            .fetch_one(&pool)
            .await
            .map_err(db_error)?;
        if exists == 0 {
            break;
        }
        reference = incident_ref();
    }
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query(
        "INSERT INTO incidents (id, created_at, updated_at, reference, title, summary, category, severity,
            status, impact_scope, detected_at, commander_user_id, reporter_user_id, affected_services,
            affected_merchant_ids, affected_attempt_ids, regulators_notified, postmortem_required)
         VALUES ($1, $2, $2, $3, $4, $5, $6::\"IncidentCategory\", $7::\"IncidentSeverity\", 'DETECTED',
            $8::\"IncidentImpactScope\", $9, $10, $11, $12, $13, $14, $15, $16)",
    )
    .bind(incident_id)
    .bind(naive(now))
    .bind(&reference)
    .bind(&title)
    .bind(summary.as_deref())
    .bind(&category)
    .bind(&severity)
    .bind(&impact_scope)
    .bind(naive(detected_at))
    .bind(commander)
    .bind(actor.id)
    .bind(services.as_slice())
    .bind(merchant_ids.as_slice())
    .bind(attempt_ids.as_slice())
    .bind(regulators_notified)
    .bind(postmortem_required)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO incident_timeline_entries (id, created_at, incident_id, occurred_at, type, actor_user_id, summary)
         VALUES ($1, $2, $3, $4, 'DETECTED', $5, $6)",
    )
    .bind(pg_types::new_v7())
    .bind(naive(now))
    .bind(incident_id)
    .bind(naive(detected_at))
    .bind(actor.id)
    .bind(summary.clone().unwrap_or_else(|| title.clone()))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "INCIDENT_OPENED",
        "INCIDENT",
        &incident_id.to_string(),
        json!({}),
        json!({ "reference": reference, "severity": severity, "category": category }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let incident = incident_detail_json(&pool, incident_id).await?;
    Ok(common::json_response(
        ntex::http::StatusCode::CREATED,
        &json!({ "incident": incident }),
    ))
}

/// `PATCH /incidents/:id` (`admin.ts:21321`).
async fn incident_patch_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    require_reporting(principal)?;
    let id = require_uuid(request, 0)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(
        &body,
        &[
            "title",
            "summary",
            "category",
            "severity",
            "impactScope",
            "commanderUserId",
            "affectedServices",
            "affectedMerchantIds",
            "affectedAttemptIds",
            "regulatorsNotified",
            "rootCause",
            "postmortemSummary",
            "postmortemJson",
        ],
    )?;
    let title = optional_text(&body, "title", 3, 300)?;
    let summary = optional_text(&body, "summary", 0, 20_000)?;
    let category = enum_field(&body, "category", INCIDENT_CATEGORIES, false)?;
    let severity = enum_field(&body, "severity", INCIDENT_SEVERITIES, false)?;
    let impact_scope = enum_field(&body, "impactScope", INCIDENT_IMPACT_SCOPES, false)?;
    let commander: Option<Option<Uuid>> = if body.get("commanderUserId").is_some() {
        Some(optional_uuid(&body, "commanderUserId")?)
    } else {
        None
    };
    let services = if body.get("affectedServices").is_some() {
        Some(bounded_string_array(&body, "affectedServices", 100, 120)?)
    } else {
        None
    };
    let merchant_ids = if body.get("affectedMerchantIds").is_some() {
        Some(uuid_array(&body, "affectedMerchantIds", 500)?)
    } else {
        None
    };
    let attempt_ids = if body.get("affectedAttemptIds").is_some() {
        Some(uuid_array(&body, "affectedAttemptIds", 500)?)
    } else {
        None
    };
    let regulators = optional_bool(&body, "regulatorsNotified")?;
    let root_cause = optional_text(&body, "rootCause", 0, 20_000)?;
    let postmortem_summary = optional_text(&body, "postmortemSummary", 0, 50_000)?;
    let postmortem_json: Option<Value> = match body.get("postmortemJson") {
        None => None,
        Some(Value::Null) => Some(Value::Null),
        Some(Value::Object(map)) => Some(Value::Object(map.clone())),
        Some(_) => return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    };
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    let existing = sqlx::query(
        "SELECT title, category::text AS category, severity::text AS severity, status::text AS status
         FROM incidents WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?
    .ok_or_else(|| ApiError::new(404, "INCIDENT_NOT_FOUND", "The incident does not exist"))?;
    let existing_status = text_of(&existing, "status")?;
    if existing_status == "CLOSED" {
        return Err(ApiError::new(
            409,
            "INCIDENT_CLOSED",
            "A closed incident cannot be changed",
        ));
    }
    let next_severity = severity.clone().unwrap_or(text_of(&existing, "severity")?);
    let next_category = category.clone().unwrap_or(text_of(&existing, "category")?);
    let requires_postmortem = pg_compliance::incidents::incident_requires_postmortem(
        severity_of(&next_severity)?,
        category_of(&next_category)?,
    );
    let row = sqlx::query(
        "UPDATE incidents SET
            title = COALESCE($2, title),
            summary = CASE WHEN $3 THEN $4 ELSE summary END,
            category = COALESCE($5::\"IncidentCategory\", category),
            severity = COALESCE($6::\"IncidentSeverity\", severity),
            impact_scope = COALESCE($7::\"IncidentImpactScope\", impact_scope),
            commander_user_id = CASE WHEN $8 THEN $9 ELSE commander_user_id END,
            affected_services = COALESCE($10, affected_services),
            affected_merchant_ids = COALESCE($11, affected_merchant_ids),
            affected_attempt_ids = COALESCE($12, affected_attempt_ids),
            regulators_notified = COALESCE($13, regulators_notified),
            root_cause = CASE WHEN $14 THEN $15 ELSE root_cause END,
            postmortem_summary = CASE WHEN $16 THEN $17 ELSE postmortem_summary END,
            postmortem_json = CASE WHEN $18 THEN $19::jsonb ELSE postmortem_json END,
            postmortem_required = $20,
            updated_at = $21
         WHERE id = $1 RETURNING title, category::text AS category, severity::text AS severity",
    )
    .bind(id)
    .bind(title.as_deref())
    .bind(body.get("summary").is_some())
    .bind(summary.as_deref())
    .bind(category.as_deref())
    .bind(severity.as_deref())
    .bind(impact_scope.as_deref())
    .bind(commander.is_some())
    .bind(commander.flatten())
    .bind(services.as_deref())
    .bind(merchant_ids.as_deref())
    .bind(attempt_ids.as_deref())
    .bind(regulators)
    .bind(body.get("rootCause").is_some())
    .bind(root_cause.as_deref())
    .bind(body.get("postmortemSummary").is_some())
    .bind(postmortem_summary.as_deref())
    .bind(postmortem_json.is_some())
    .bind(postmortem_json)
    .bind(requires_postmortem)
    .bind(naive(now))
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "INCIDENT_UPDATED",
        "INCIDENT",
        &id.to_string(),
        json!({
            "severity": text_of(&existing, "severity")?,
            "category": text_of(&existing, "category")?,
            "title": text_of(&existing, "title")?,
        }),
        json!({
            "severity": text_of(&row, "severity")?,
            "category": text_of(&row, "category")?,
            "title": text_of(&row, "title")?,
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let incident = incident_detail_json(&pool, id).await?;
    Ok(common::json_ok(&json!({ "incident": incident })))
}

/// `POST /incidents/:id/transition` (`admin.ts:21351`).
async fn incident_transition_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    require_reporting(principal)?;
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["status", "note", "checklist"])?;
    let requested = enum_field(&body, "status", INCIDENT_STATUSES, true)?
        .unwrap_or_else(|| "DETECTED".to_owned());
    let note = optional_text(&body, "note", 0, 5000)?;
    let checklist: Vec<String> = string_array(&body, "checklist", 10)?
        .into_iter()
        .filter(|entry| {
            matches!(
                entry.as_str(),
                "INCIDENT_STATE_VERIFIED"
                    | "IMPACT_REVIEWED"
                    | "COMMUNICATIONS_REVIEWED"
                    | "AUTHORITY_CONFIRMED"
            )
        })
        .collect();
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    let existing = sqlx::query(
        "SELECT status::text AS status, severity::text AS severity, category::text AS category,
                postmortem_required, postmortem_summary, root_cause, postmortem_due_at
         FROM incidents WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?
    .ok_or_else(|| ApiError::new(404, "INCIDENT_NOT_FOUND", "The incident does not exist"))?;
    let from = status_of(&text_of(&existing, "status")?)?;
    let to = status_of(&requested)?;
    let severity = severity_of(&text_of(&existing, "severity")?)?;
    let category = category_of(&text_of(&existing, "category")?)?;
    let root_cause = opt_text(&existing, "root_cause")?;
    let postmortem_summary = opt_text(&existing, "postmortem_summary")?;
    let plan = validate_transition(&IncidentTransition {
        from,
        to,
        severity,
        category,
        root_cause: root_cause.as_deref(),
        postmortem_summary: postmortem_summary.as_deref(),
        at: now,
    })
    .map_err(incident_error)?;
    let requires = pg_compliance::incidents::incident_requires_postmortem(severity, category);
    let due_at = if to == IncidentStatus::Resolved && requires {
        Some(plan.postmortem_due_at.unwrap_or(now))
    } else {
        opt_naive(&existing, "postmortem_due_at")?.map(naive_utc)
    };
    let summary_note = note
        .clone()
        .unwrap_or_else(|| format!("Status changed from {} to {}", from.as_str(), to.as_str()));
    sqlx::query(
        "UPDATE incidents SET status = $2::\"IncidentStatus\",
            declared_at = CASE WHEN $2::text = 'DECLARED' THEN $3 ELSE declared_at END,
            contained_at = CASE WHEN $2::text = 'CONTAINED' THEN $3 ELSE contained_at END,
            resolved_at = CASE WHEN $2::text = 'RESOLVED' THEN $3 ELSE resolved_at END,
            closed_at = CASE WHEN $2::text = 'CLOSED' THEN $3 ELSE closed_at END,
            postmortem_required = CASE WHEN $2::text = 'RESOLVED' THEN $4 ELSE postmortem_required END,
            postmortem_due_at = CASE WHEN $2::text = 'RESOLVED' THEN $5 ELSE postmortem_due_at END,
            closed_by_user_id = CASE WHEN $2::text = 'CLOSED' THEN $6 ELSE closed_by_user_id END,
            updated_at = $3
         WHERE id = $1",
    )
    .bind(id)
    .bind(&requested)
    .bind(naive(now))
    .bind(requires)
    .bind(due_at.map(naive))
    .bind(actor.id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO incident_timeline_entries (id, created_at, incident_id, occurred_at, type, actor_user_id,
            summary, detail_json)
         VALUES ($1, $2, $3, $2, 'STATUS_CHANGE', $4, $5, $6::jsonb)",
    )
    .bind(pg_types::new_v7())
    .bind(naive(now))
    .bind(id)
    .bind(actor.id)
    .bind(&summary_note)
    .bind(json!({ "from": from.as_str(), "to": to.as_str(), "checklist": checklist.clone() }))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "INCIDENT_STATUS_CHANGED",
        "INCIDENT",
        &id.to_string(),
        json!({ "status": from.as_str() }),
        json!({ "status": to.as_str(), "note": note, "checklist": checklist }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let incident = incident_detail_json(&pool, id).await?;
    Ok(common::json_ok(&json!({ "incident": incident })))
}

/// `POST /incidents/:id/timeline` (`admin.ts:21404`).
async fn incident_timeline_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    require_reporting(principal)?;
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["type", "summary", "detailJson", "occurredAt"])?;
    let entry_type = enum_field(&body, "type", INCIDENT_TIMELINE_TYPES, false)?
        .unwrap_or_else(|| "NOTE".to_owned());
    let summary = required_text(&body, "summary", 1, 5000)?;
    let detail = optional_object(&body, "detailJson")?.map(Value::Object);
    let occurred_at = optional_instant(&body, "occurredAt")?.unwrap_or_else(now_utc);
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let now = now_utc();
    let entry_id = pg_types::new_v7();
    let mut tx = pool.begin().await.map_err(db_error)?;
    let exists: i64 = sqlx::query_scalar("SELECT count(*) FROM incidents WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
    if exists == 0 {
        return Err(ApiError::new(
            404,
            "INCIDENT_NOT_FOUND",
            "The incident does not exist",
        ));
    }
    sqlx::query(
        "INSERT INTO incident_timeline_entries (id, created_at, incident_id, occurred_at, type, actor_user_id,
            summary, detail_json)
         VALUES ($1, $2, $3, $4, $5::\"IncidentTimelineType\", $6, $7, $8::jsonb)",
    )
    .bind(entry_id)
    .bind(naive(now))
    .bind(id)
    .bind(naive(occurred_at))
    .bind(&entry_type)
    .bind(actor.id)
    .bind(&summary)
    .bind(detail)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "INCIDENT_TIMELINE_ADDED",
        "INCIDENT",
        &id.to_string(),
        json!({}),
        json!({ "entryId": entry_id.to_string(), "type": entry_type }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let row = sqlx::query(
        "SELECT id, created_at, incident_id, occurred_at, type::text AS type, actor_user_id, actor_name,
                summary, detail_json
         FROM incident_timeline_entries WHERE id = $1",
    )
    .bind(entry_id)
    .fetch_one(&pool)
    .await
    .map_err(db_error)?;
    Ok(common::json_response(
        ntex::http::StatusCode::CREATED,
        &json!({
            "entry": {
                "id": uuid_of(&row, "id")?.to_string(),
                "createdAt": ts_column(&row, "created_at")?,
                "incidentId": uuid_of(&row, "incident_id")?.to_string(),
                "occurredAt": ts_column(&row, "occurred_at")?,
                "type": text_of(&row, "type")?,
                "actorUserId": opt_uuid(&row, "actor_user_id")?.map(|value| value.to_string()),
                "actorName": opt_text(&row, "actor_name")?,
                "summary": text_of(&row, "summary")?,
                "detailJson": opt_json(&row, "detail_json")?,
            }
        }),
    ))
}

/// `POST /incidents/:id/responders` (`admin.ts:21421`).
async fn incident_responder_create_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    require_reporting(principal)?;
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["userId", "name", "role", "isCommander"])?;
    let user_id = optional_uuid(&body, "userId")?;
    let name = required_text(&body, "name", 1, 200)?;
    let role = required_text(&body, "role", 1, 120)?;
    IncidentResponder::new(name.clone(), role.clone()).map_err(incident_error)?;
    let is_commander = optional_bool(&body, "isCommander")?.unwrap_or(false);
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let now = now_utc();
    let responder_id = pg_types::new_v7();
    let mut tx = pool.begin().await.map_err(db_error)?;
    let incident = sqlx::query("SELECT commander_user_id FROM incidents WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or_else(|| ApiError::new(404, "INCIDENT_NOT_FOUND", "The incident does not exist"))?;
    sqlx::query(
        "INSERT INTO incident_responders (id, created_at, incident_id, user_id, name, role, is_commander, paged_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $2)",
    )
    .bind(responder_id)
    .bind(naive(now))
    .bind(id)
    .bind(user_id)
    .bind(&name)
    .bind(&role)
    .bind(is_commander)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    if is_commander && opt_uuid(&incident, "commander_user_id")?.is_none() {
        if let Some(user_id) = user_id {
            sqlx::query(
                "UPDATE incidents SET commander_user_id = $2, updated_at = $3 WHERE id = $1",
            )
            .bind(id)
            .bind(user_id)
            .bind(naive(now))
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        }
    }
    audit(
        &mut tx,
        state,
        &actor,
        "INCIDENT_RESPONDER_ADDED",
        "INCIDENT",
        &id.to_string(),
        json!({}),
        json!({ "responderId": responder_id.to_string(), "role": role, "isCommander": is_commander }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_response(
        ntex::http::StatusCode::CREATED,
        &json!({
            "responder": incident_responder_json(&pool, responder_id).await?,
        }),
    ))
}

async fn incident_responder_json(pool: &PgPool, responder_id: Uuid) -> Result<Value, ApiError> {
    let row = sqlx::query(
        "SELECT id, created_at, incident_id, user_id, name, role, is_commander, paged_at, acknowledged_at, released_at
         FROM incident_responders WHERE id = $1",
    )
    .bind(responder_id)
    .fetch_one(pool)
    .await
    .map_err(db_error)?;
    Ok(json!({
        "id": uuid_of(&row, "id")?.to_string(),
        "createdAt": ts_column(&row, "created_at")?,
        "incidentId": uuid_of(&row, "incident_id")?.to_string(),
        "userId": opt_uuid(&row, "user_id")?.map(|value| value.to_string()),
        "name": text_of(&row, "name")?,
        "role": text_of(&row, "role")?,
        "isCommander": bool_of(&row, "is_commander")?,
        "pagedAt": ts_column(&row, "paged_at")?,
        "acknowledgedAt": ts_column(&row, "acknowledged_at")?,
        "releasedAt": ts_column(&row, "released_at")?,
    }))
}

/// `PATCH /incidents/:id/responders/:responderId` (`admin.ts:21439`).
async fn incident_responder_patch_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    require_reporting(principal)?;
    let id = require_uuid(request, 2)?;
    let responder_id = require_uuid(request, 0)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["acknowledged", "released"])?;
    let acknowledged = optional_bool(&body, "acknowledged")?.unwrap_or(false);
    let released = optional_bool(&body, "released")?.unwrap_or(false);
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    let responder = sqlx::query(
        "SELECT acknowledged_at, released_at FROM incident_responders WHERE id = $1 AND incident_id = $2",
    )
    .bind(responder_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "INCIDENT_RESPONDER_NOT_FOUND",
            "The responder does not exist on this incident",
        )
    })?;
    sqlx::query(
        "UPDATE incident_responders SET
            acknowledged_at = CASE WHEN $2 THEN $4 ELSE acknowledged_at END,
            released_at = CASE WHEN $3 THEN $4 ELSE released_at END
         WHERE id = $1",
    )
    .bind(responder_id)
    .bind(acknowledged)
    .bind(released)
    .bind(naive(now))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "INCIDENT_RESPONDER_UPDATED",
        "INCIDENT",
        &id.to_string(),
        json!({
            "responderId": responder_id.to_string(),
            "acknowledgedAt": ts_column(&responder, "acknowledged_at")?,
            "releasedAt": ts_column(&responder, "released_at")?,
        }),
        json!({
            "responderId": responder_id.to_string(),
            "acknowledgedAt": if acknowledged { ts_required(now) } else { ts_column(&responder, "acknowledged_at")? },
            "releasedAt": if released { ts_required(now) } else { ts_column(&responder, "released_at")? },
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_ok(&json!({
        "responder": incident_responder_json(&pool, responder_id).await?,
    })))
}

/// `POST /incidents/:id/actions` (`admin.ts:21460`).
fn priority_of(body: &Value) -> Result<i32, ApiError> {
    match body.get("priority") {
        None => Ok(3),
        Some(Value::Number(number)) => {
            let value = number
                .as_i64()
                .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "Invalid request data"))?;
            if !(1..=4).contains(&value) {
                return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
            }
            i32::try_from(value)
                .map_err(|_| ApiError::new(400, "INVALID_BODY", "Invalid request data"))
        }
        Some(_) => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

async fn incident_action_create_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    require_reporting(principal)?;
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(
        &body,
        &["title", "ownerUserId", "priority", "dueAt", "notes"],
    )?;
    let title = required_text(&body, "title", 1, 500)?;
    let owner = optional_uuid(&body, "ownerUserId")?;
    let priority = priority_of(&body)?;
    let due_at = optional_instant(&body, "dueAt")?;
    let notes = optional_text(&body, "notes", 0, 5000)?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let now = now_utc();
    let action_id = pg_types::new_v7();
    let mut tx = pool.begin().await.map_err(db_error)?;
    let exists: i64 = sqlx::query_scalar("SELECT count(*) FROM incidents WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
    if exists == 0 {
        return Err(ApiError::new(
            404,
            "INCIDENT_NOT_FOUND",
            "The incident does not exist",
        ));
    }
    sqlx::query(
        "INSERT INTO incident_action_items (id, created_at, updated_at, incident_id, title, owner_user_id,
            priority, status, due_at, notes)
         VALUES ($1, $2, $2, $3, $4, $5, $6, 'OPEN', $7, $8)",
    )
    .bind(action_id)
    .bind(naive(now))
    .bind(id)
    .bind(&title)
    .bind(owner)
    .bind(priority)
    .bind(due_at.map(naive))
    .bind(notes.as_deref())
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "INCIDENT_ACTION_ADDED",
        "INCIDENT",
        &id.to_string(),
        json!({}),
        json!({ "actionId": action_id.to_string(), "title": title }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_response(
        ntex::http::StatusCode::CREATED,
        &json!({ "action": incident_action_json(&pool, action_id).await? }),
    ))
}

fn incident_action_from_row(row: &sqlx::postgres::PgRow) -> Result<Value, ApiError> {
    Ok(json!({
        "id": uuid_of(row, "id")?.to_string(),
        "createdAt": ts_column(row, "created_at")?,
        "updatedAt": ts_column(row, "updated_at")?,
        "incidentId": uuid_of(row, "incident_id")?.to_string(),
        "title": text_of(row, "title")?,
        "ownerUserId": opt_uuid(row, "owner_user_id")?.map(|value| value.to_string()),
        "priority": int_of(row, "priority")?,
        "status": text_of(row, "status")?,
        "dueAt": ts_column(row, "due_at")?,
        "completedAt": ts_column(row, "completed_at")?,
        "notes": opt_text(row, "notes")?,
    }))
}

async fn incident_action_json(pool: &PgPool, action_id: Uuid) -> Result<Value, ApiError> {
    let row = sqlx::query(
        "SELECT id, created_at, updated_at, incident_id, title, owner_user_id, priority, status::text AS status,
                due_at, completed_at, notes
         FROM incident_action_items WHERE id = $1",
    )
    .bind(action_id)
    .fetch_one(pool)
    .await
    .map_err(db_error)?;
    incident_action_from_row(&row)
}

/// `PATCH /incidents/:id/actions/:actionId` (`admin.ts:21475`).
async fn incident_action_patch_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    require_reporting(principal)?;
    let id = require_uuid(request, 2)?;
    let action_id = require_uuid(request, 0)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(
        &body,
        &[
            "title",
            "ownerUserId",
            "priority",
            "status",
            "dueAt",
            "notes",
        ],
    )?;
    let title = optional_text(&body, "title", 1, 500)?;
    let owner: Option<Option<Uuid>> = if body.get("ownerUserId").is_some() {
        Some(optional_uuid(&body, "ownerUserId")?)
    } else {
        None
    };
    let priority: Option<i32> = if body.get("priority").is_some() {
        Some(priority_of(&body)?)
    } else {
        None
    };
    let status = enum_field(&body, "status", INCIDENT_ACTION_STATUSES, false)?;
    let due_at: Option<Option<DateTime<Utc>>> = if body.get("dueAt").is_some() {
        Some(optional_instant(&body, "dueAt")?)
    } else {
        None
    };
    let notes: Option<Option<String>> = if body.get("notes").is_some() {
        Some(optional_text(&body, "notes", 0, 5000)?)
    } else {
        None
    };
    let notes_bind = notes.clone().flatten();
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    let action = sqlx::query(
        "SELECT status::text AS status, title FROM incident_action_items WHERE id = $1 AND incident_id = $2",
    )
    .bind(action_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?
    .ok_or_else(|| {
        ApiError::new(
            404,
            "INCIDENT_ACTION_NOT_FOUND",
            "The action item does not exist on this incident",
        )
    })?;
    let completing = status.as_deref() == Some("DONE");
    let resetting = status.is_some() && !completing;
    sqlx::query(
        "UPDATE incident_action_items SET
            title = COALESCE($2, title),
            owner_user_id = CASE WHEN $3 THEN $4 ELSE owner_user_id END,
            priority = COALESCE($5, priority),
            status = COALESCE($6::\"IncidentActionStatus\", status),
            due_at = CASE WHEN $7 THEN $8 ELSE due_at END,
            notes = CASE WHEN $9 THEN $10 ELSE notes END,
            completed_at = CASE WHEN $11 THEN $12 WHEN $13 THEN NULL ELSE completed_at END,
            updated_at = $12
         WHERE id = $1",
    )
    .bind(action_id)
    .bind(title.as_deref())
    .bind(owner.is_some())
    .bind(owner.flatten())
    .bind(priority)
    .bind(status.as_deref())
    .bind(due_at.is_some())
    .bind(due_at.flatten().map(naive))
    .bind(notes.is_some())
    .bind(notes_bind.as_deref())
    .bind(completing)
    .bind(naive(now))
    .bind(resetting)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    let updated_row = sqlx::query(
        "SELECT id, created_at, updated_at, incident_id, title, owner_user_id, priority, status::text AS status,
                due_at, completed_at, notes
         FROM incident_action_items WHERE id = $1",
    )
    .bind(action_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    let next = incident_action_from_row(&updated_row)?;
    audit(
        &mut tx,
        state,
        &actor,
        "INCIDENT_ACTION_UPDATED",
        "INCIDENT",
        &id.to_string(),
        json!({ "actionId": action_id.to_string(), "status": text_of(&action, "status")?, "title": text_of(&action, "title")? }),
        json!({ "actionId": action_id.to_string(), "status": next.get("status").cloned().unwrap_or(Value::Null), "title": next.get("title").cloned().unwrap_or(Value::Null) }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_ok(&json!({ "action": next })))
}

/// `POST /incidents/:id/links` (`admin.ts:21497`).
async fn incident_link_create_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    require_reporting(principal)?;
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(&body, &["linkType", "targetId", "label"])?;
    let link_type = enum_field(&body, "linkType", INCIDENT_LINK_TYPES, true)?
        .unwrap_or_else(|| "OTHER".to_owned());
    let target_id = required_text(&body, "targetId", 1, 200)?;
    let label = optional_text(&body, "label", 0, 300)?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let now = now_utc();
    let link_id = pg_types::new_v7();
    let mut tx = pool.begin().await.map_err(db_error)?;
    let exists: i64 = sqlx::query_scalar("SELECT count(*) FROM incidents WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
    if exists == 0 {
        return Err(ApiError::new(
            404,
            "INCIDENT_NOT_FOUND",
            "The incident does not exist",
        ));
    }
    sqlx::query(
        "INSERT INTO incident_links (id, created_at, incident_id, link_type, target_id, label)
         VALUES ($1, $2, $3, $4::\"IncidentLinkType\", $5, $6)",
    )
    .bind(link_id)
    .bind(naive(now))
    .bind(id)
    .bind(&link_type)
    .bind(&target_id)
    .bind(label.as_deref())
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "INCIDENT_LINK_ADDED",
        "INCIDENT",
        &id.to_string(),
        json!({}),
        json!({ "linkId": link_id.to_string(), "linkType": link_type.clone(), "targetId": target_id.clone() }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_response(
        ntex::http::StatusCode::CREATED,
        &json!({
            "link": {
                "id": link_id.to_string(),
                "createdAt": ts_required(now),
                "incidentId": id.to_string(),
                "linkType": link_type,
                "targetId": target_id,
                "label": label,
            }
        }),
    ))
}

/// `DELETE /incidents/:id/links/:linkId` (`admin.ts:21512`).
async fn incident_link_delete_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _ = payload;
    require_reporting(principal)?;
    let id = require_uuid(request, 2)?;
    let link_id = require_uuid(request, 0)?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let mut tx = pool.begin().await.map_err(db_error)?;
    let deleted = sqlx::query("DELETE FROM incident_links WHERE id = $1 AND incident_id = $2")
        .bind(link_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::new(
            404,
            "INCIDENT_LINK_NOT_FOUND",
            "The link does not exist on this incident",
        ));
    }
    audit(
        &mut tx,
        state,
        &actor,
        "INCIDENT_LINK_REMOVED",
        "INCIDENT",
        &id.to_string(),
        json!({ "linkId": link_id.to_string() }),
        json!({}),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::no_content())
}

/// `POST /incidents/:id/communications` (`admin.ts:21524`).
async fn incident_communication_create_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    require_reporting(principal)?;
    let id = require_uuid(request, 1)?;
    let body = body_map(payload, request).await?;
    reject_unknown_keys(
        &body,
        &["channel", "audience", "subject", "body", "checklist"],
    )?;
    let channel = enum_field(&body, "channel", INCIDENT_COMMUNICATION_CHANNELS, true)?
        .unwrap_or_else(|| "INTERNAL".to_owned());
    let audience = required_text(&body, "audience", 1, 500)?;
    let subject = required_text(&body, "subject", 1, 500)?;
    let message = required_text(&body, "body", 1, 50_000)?;
    let checklist: Vec<String> = string_array(&body, "checklist", 10)?
        .into_iter()
        .filter(|entry| {
            matches!(
                entry.as_str(),
                "COMMUNICATION_SCOPE_VERIFIED"
                    | "AUDIENCE_AND_CHANNEL_REVIEWED"
                    | "AUTHORITY_CONFIRMED"
            )
        })
        .collect();
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let now = now_utc();
    let communication_id = pg_types::new_v7();
    let mut tx = pool.begin().await.map_err(db_error)?;
    let exists: i64 = sqlx::query_scalar("SELECT count(*) FROM incidents WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
    if exists == 0 {
        return Err(ApiError::new(
            404,
            "INCIDENT_NOT_FOUND",
            "The incident does not exist",
        ));
    }
    sqlx::query(
        "INSERT INTO incident_communications (id, created_at, incident_id, channel, audience, subject, body,
            sent_at, sent_by_user_id)
         VALUES ($1, $2, $3, $4::\"IncidentCommunicationChannel\", $5, $6, $7, $2, $8)",
    )
    .bind(communication_id)
    .bind(naive(now))
    .bind(id)
    .bind(&channel)
    .bind(&audience)
    .bind(&subject)
    .bind(&message)
    .bind(actor.id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO incident_timeline_entries (id, created_at, incident_id, occurred_at, type, actor_user_id, summary)
         VALUES ($1, $2, $3, $2, 'COMMUNICATION', $4, $5)",
    )
    .bind(pg_types::new_v7())
    .bind(naive(now))
    .bind(id)
    .bind(actor.id)
    .bind(format!("Communication sent via {channel}"))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        state,
        &actor,
        "INCIDENT_COMMUNICATION_RECORDED",
        "INCIDENT",
        &id.to_string(),
        json!({}),
        json!({
            "communicationId": communication_id.to_string(),
            "channel": channel.clone(),
            "audience": audience.clone(),
            "checklist": checklist,
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_response(
        ntex::http::StatusCode::CREATED,
        &json!({
            "communication": {
                "id": communication_id.to_string(),
                "createdAt": ts_required(now),
                "incidentId": id.to_string(),
                "channel": channel,
                "audience": audience,
                "subject": subject,
                "body": message,
                "sentAt": ts_required(now),
                "sentByUserId": actor.id.to_string(),
                "externalRef": Value::Null,
            }
        }),
    ))
}

/// `incidentReportPayload` (`engine/compliance/incidents.ts:43`).
#[must_use]
pub fn incident_report_payload(
    incident: &Value,
    timeline: &[Value],
    actions: &[Value],
    communications: &[Value],
    generated_at: DateTime<Utc>,
) -> Value {
    let text = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let services = incident
        .get("affectedServices")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "none recorded".to_owned());
    let response = timeline
        .iter()
        .map(|entry| format!("{} — {}", text(entry, "occurredAt"), text(entry, "summary")))
        .collect::<Vec<_>>()
        .join("\n\n");
    let remediation = if actions.is_empty() {
        "No corrective actions have been recorded yet.".to_owned()
    } else {
        actions
            .iter()
            .map(|action| format!("{} ({})", text(action, "title"), text(action, "status")))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let root = text(incident, "rootCause");
    let root_cause = if root.is_empty() {
        "Under investigation".to_owned()
    } else {
        root
    };
    json!({
        "reportType": "INCIDENT",
        "returnCode": "INC",
        "generatedAt": iso_utc(generated_at),
        "incident": incident,
        "narrative": {
            "summary": format!("{}: {}", text(incident, "title"), text(incident, "summary")).trim().to_owned(),
            "impact": format!("Impact scope: {}. Affected services: {services}.", text(incident, "impactScope")),
            "rootCause": root_cause,
            "response": response,
            "remediation": remediation,
        },
        "timeline": timeline,
        "correctiveActions": actions,
        "communications": communications,
    })
}

/// `POST /incidents/:id/report` (`admin.ts:21546`).
async fn incident_report_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<HttpResponse, ApiError> {
    let _ = payload;
    require_reporting(principal)?;
    let id = require_uuid(request, 1)?;
    let actor = actor(request, principal)?;
    let pool = pool(state);
    let now = now_utc();
    let mut tx = pool.begin().await.map_err(db_error)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
        .bind(format!("incident-report:{id}"))
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    let incident = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {INCIDENT_PROJECTION} FROM incidents i WHERE i.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?
    .ok_or_else(|| ApiError::new(404, "INCIDENT_NOT_FOUND", "The incident does not exist"))?;
    if opt_uuid(&incident, "regulatory_report_id")?.is_some() {
        return Err(ApiError::new(
            409,
            "INCIDENT_REPORT_EXISTS",
            "This incident already has a regulatory report",
        ));
    }
    let base = incident_base(&incident)?;
    let (timeline, _) = incident_timeline_json(&pool, id).await?;
    let (actions, _) = incident_actions_json(&pool, id).await?;
    let (communications, _) = incident_communications_json(&pool, id).await?;
    let incident_value = json!({
        "reference": base.get("reference").cloned().unwrap_or(Value::Null),
        "title": base.get("title").cloned().unwrap_or(Value::Null),
        "summary": base.get("summary").cloned().unwrap_or(Value::Null),
        "category": base.get("category").cloned().unwrap_or(Value::Null),
        "severity": base.get("severity").cloned().unwrap_or(Value::Null),
        "impactScope": base.get("impactScope").cloned().unwrap_or(Value::Null),
        "detectedAt": base.get("detectedAt").cloned().unwrap_or(Value::Null),
        "declaredAt": base.get("declaredAt").cloned().unwrap_or(Value::Null),
        "containedAt": base.get("containedAt").cloned().unwrap_or(Value::Null),
        "resolvedAt": base.get("resolvedAt").cloned().unwrap_or(Value::Null),
        "affectedServices": base.get("affectedServices").cloned().unwrap_or_else(|| json!([])),
        "rootCause": base.get("rootCause").cloned().unwrap_or(Value::Null),
        "postmortemSummary": base.get("postmortemSummary").cloned().unwrap_or(Value::Null),
    });
    let timeline_values: Vec<Value> = timeline
        .iter()
        .map(|entry| {
            json!({
                "type": entry.get("type").cloned().unwrap_or(Value::Null),
                "occurredAt": entry.get("occurredAt").cloned().unwrap_or(Value::Null),
                "summary": entry.get("summary").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let action_values: Vec<Value> = actions
        .iter()
        .map(|action| {
            json!({
                "title": action.get("title").cloned().unwrap_or(Value::Null),
                "status": action.get("status").cloned().unwrap_or(Value::Null),
                "dueAt": action.get("dueAt").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let communication_values: Vec<Value> = communications
        .iter()
        .map(|communication| {
            json!({
                "channel": communication.get("channel").cloned().unwrap_or(Value::Null),
                "audience": communication.get("audience").cloned().unwrap_or(Value::Null),
                "subject": communication.get("subject").cloned().unwrap_or(Value::Null),
                "sentAt": communication.get("sentAt").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let report_payload = incident_report_payload(
        &incident_value,
        &timeline_values,
        &action_values,
        &communication_values,
        now,
    );
    let payload_json = report_payload.to_string();
    let payload_sha = sha256_hex(payload_json.as_bytes());
    let ciphertext = secret(&payload_json, "reporting-payload", state)?;
    let report_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO regulatory_reports (id, created_at, updated_at, report_type, authority, subject_type,
            subject_id, aml_case_id, period_start, period_end, status, payload_ciphertext, payload_sha256,
            confidential, due_at, report_code, period_key, required_output_formats)
         VALUES ($1, $2, $2, 'INCIDENT', 'CBL', 'INCIDENT', $3, NULL, NULL, NULL, 'PENDING_CHECKER', $4, $5,
            true, NULL, 'INC', NULL, ARRAY['DOCX']::\"ReportOutputFormat\"[])",
    )
    .bind(report_id)
    .bind(naive(now))
    .bind(id.to_string())
    .bind(&ciphertext)
    .bind(&payload_sha)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    let approval_id = create_approval_on(
        &mut tx,
        actor.id,
        ApprovalSubjectType::RegulatoryReport.as_str(),
        &report_id.to_string(),
        json!({
            "reportType": "INCIDENT",
            "authority": "CBL",
            "subjectType": "INCIDENT",
            "subjectId": id.to_string(),
            "ruleId": Value::Null,
            "payloadSha256": payload_sha,
            "checklist": ["incident facts confirmed", "impact assessed", "regulator notification decision recorded"],
        }),
        None,
        "STANDARD",
        None,
        Some(now + Duration::days(3)),
        "PENDING_REVIEW",
    )
    .await?;
    sqlx::query(
        "UPDATE regulatory_reports SET approval_request_id = $2, updated_at = $3 WHERE id = $1",
    )
    .bind(report_id)
    .bind(approval_id)
    .bind(naive(now))
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    write_audit_with_approval_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "REGULATORY_REPORT_DRAFTED",
        "REGULATORY_REPORT",
        &report_id.to_string(),
        json!({}),
        json!({
            "reportType": "INCIDENT",
            "authority": "CBL",
            "approvalRequestId": approval_id.to_string(),
            "checklist": ["incident facts confirmed", "impact assessed", "regulator notification decision recorded"],
        }),
        Some(approval_id),
    )
    .await?;
    sqlx::query("UPDATE incidents SET regulatory_report_id = $2, updated_at = $3 WHERE id = $1")
        .bind(id)
        .bind(report_id)
        .bind(naive(now))
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO incident_timeline_entries (id, created_at, incident_id, occurred_at, type, actor_user_id, summary)
         VALUES ($1, $2, $3, $2, 'REGULATORY', $4, 'Regulatory incident report drafted')",
    )
    .bind(pg_types::new_v7())
    .bind(naive(now))
    .bind(id)
    .bind(actor.id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    write_audit_with_approval_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "INCIDENT_REGULATORY_REPORT_DRAFTED",
        "INCIDENT",
        &id.to_string(),
        json!({}),
        json!({ "reportId": report_id.to_string(), "approvalRequestId": approval_id.to_string() }),
        Some(approval_id),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(common::json_response(
        ntex::http::StatusCode::ACCEPTED,
        &json!({
            "reportId": report_id.to_string(),
            "approvalRequestId": approval_id.to_string(),
            "status": "PENDING_CHECKER",
        }),
    ))
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn at(value: &str) -> DateTime<Utc> {
        match DateTime::parse_from_rfc3339(value) {
            Ok(value) => value.with_timezone(&Utc),
            Err(error) => panic!("invalid test instant: {error}"),
        }
    }

    #[test]
    fn phone_and_email_are_normalised_like_ts() {
        assert_eq!(normalize_phone("+218 91-123 4567"), "+218911234567");
        assert_eq!(normalize_phone("218911234567"), "0911234567");
        assert_eq!(normalize_phone("091 123 4567"), "0911234567");
        assert_eq!(normalize_email("  User@Example.COM "), "user@example.com");
        assert_eq!(normalize_identity(" ab-12 3 "), "AB123");
        assert_eq!(
            national_id_hash(Some("ab-12")),
            national_id_hash(Some(" AB12 "))
        );
        assert_eq!(national_id_hash(Some("  ")), None);
    }

    #[test]
    fn payout_hash_uses_bank_and_account() {
        let value = json!({ "bank": "Bank of Commerce", "accountNumber": "123-456" });
        let hash = payout_account_hash(Some(&value));
        assert!(hash.as_deref().is_some_and(|hash| hash.len() == 64));
        assert_eq!(
            hash,
            payout_account_hash(Some(
                &json!({"iban": "123456", "bankName": "bank of commerce"})
            ))
        );
        assert_eq!(payout_account_hash(Some(&json!({"bank": "B"}))), None);
        assert_eq!(payout_account_hash(None), None);
    }

    #[test]
    fn profile_json_merges_only_present_fields() {
        let existing = json!({ "legalName": "Old", "country": "LY", "keep": 1 });
        let body = json!({
            "tradeName": "New",
            "country": "ly",
            "contactPhone": "218 91 000",
            "contactEmail": " A@B.CO ",
            "payoutBankDetails": { "bank": "B" }
        });
        let merged = build_profile_json(&body, &existing);
        assert_eq!(merged.get("legalName"), Some(&json!("Old")));
        assert_eq!(merged.get("tradeName"), Some(&json!("New")));
        assert_eq!(merged.get("country"), Some(&json!("LY")));
        assert_eq!(merged.get("contactPhone"), Some(&json!("091000")));
        assert_eq!(merged.get("contactEmail"), Some(&json!("a@b.co")));
        assert_eq!(merged.get("keep"), Some(&json!(1)));
        assert!(merged.get("payoutBankDetails").is_none());
    }

    #[test]
    fn join_checklist_requires_every_key_true() {
        let mut checklist = Map::new();
        for key in JOIN_REQUEST_CHECKLIST_KEYS {
            checklist.insert((*key).to_owned(), Value::Bool(true));
        }
        assert!(missing_join_request_checklist_items(&Value::Object(checklist.clone())).is_empty());
        checklist.insert("Identity Verified".to_owned(), Value::Bool(false));
        let missing = missing_join_request_checklist_items(&Value::Object(checklist));
        assert_eq!(missing, vec!["Identity Verified"]);
    }

    #[test]
    fn info_request_items_merge_by_field_and_message() {
        let existing = json!([
            { "field": "A", "message": "first" },
            { "field": "", "message": "dropped" }
        ]);
        let merged = merge_info_request_items(
            &existing,
            &[
                ("A".to_owned(), "first".to_owned()),
                ("B".to_owned(), "second".to_owned()),
            ],
        );
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].get("field"), Some(&json!("A")));
        assert_eq!(merged[1].get("message"), Some(&json!("second")));
    }

    #[test]
    fn kyb_expiry_and_actionability_follow_utc_days() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 28).expect("date");
        assert_eq!(expiry_state(None, today), "NONE");
        assert_eq!(
            expiry_state(
                Some(NaiveDate::from_ymd_opt(2026, 11, 27).expect("date")),
                today
            ),
            "EXPIRED"
        );
        assert_eq!(
            expiry_state(
                Some(NaiveDate::from_ymd_opt(2026, 12, 28).expect("date")),
                today
            ),
            "DUE_SOON"
        );
        assert_eq!(
            expiry_state(
                Some(NaiveDate::from_ymd_opt(2027, 1, 1).expect("date")),
                today
            ),
            "VALID"
        );
        assert!(is_kyb_document_actionable("UPLOADED", "CLEAN", None, today));
        assert!(!is_kyb_document_actionable(
            "ACCEPTED", "CLEAN", None, today
        ));
        assert!(!is_kyb_document_actionable(
            "UPLOADED", "PENDING", None, today
        ));
        assert!(!is_kyb_document_actionable(
            "UPLOADED",
            "CLEAN",
            Some(NaiveDate::from_ymd_opt(2026, 11, 1).expect("date")),
            today
        ));
        assert!(duplicate_justification_required(
            "ACCEPTED",
            2,
            Some("short")
        ));
        assert!(!duplicate_justification_required(
            "ACCEPTED",
            2,
            Some("long enough reason")
        ));
        assert!(!duplicate_justification_required("REJECTED", 2, None));
        assert!(!duplicate_justification_required("ACCEPTED", 0, None));
    }

    #[test]
    fn kyb_refresh_policy_defaults_and_rolls_over_months() {
        let default = parse_kyb_refresh_policy(None);
        assert_eq!(default.standard_months, 24);
        assert_eq!(default.revalidation_due_days, 30);
        let custom = parse_kyb_refresh_policy(Some(&json!({
            "low_months": "48", "standardMonths": 18, "highMonths": 6, "duplicate_aml_threshold": 5
        })));
        assert_eq!(custom.low_months, 48);
        assert_eq!(custom.standard_months, 18);
        assert_eq!(custom.high_months, 6);
        assert_eq!(custom.duplicate_aml_threshold, 5);
        // 31 January + 1 month is 3 March (JS `setUTCMonth` overflow).
        let start = at("2026-01-31T10:00:00Z");
        assert_eq!(
            next_kyb_review_at(
                Some("HIGH"),
                start,
                KybRefreshPolicy {
                    high_months: 1,
                    ..default
                }
            ),
            at("2026-03-03T10:00:00Z")
        );
        assert_eq!(
            next_kyb_review_at(Some("LOW"), at("2026-11-28T00:00:00Z"), default),
            at("2029-11-28T00:00:00Z")
        );
    }

    #[test]
    fn four_eyes_setting_prefers_the_canonical_key() {
        let values = vec![
            json!({ "policy": "ALWAYS", "ownerThresholdPercent": 30, "highRiskCategories": ["GAMBLING"] }),
            json!({ "policy": "NEVER", "owner_threshold_percent": "10" }),
        ];
        let setting = resolve_four_eyes_setting(&values);
        assert_eq!(setting.policy, FourEyesPolicy::Always);
        assert_eq!(setting.owner_threshold_percent, Decimal::new(30, 0));
        assert_eq!(setting.high_risk_categories, vec!["GAMBLING".to_owned()]);
        let defaults = resolve_four_eyes_setting(&[]);
        assert_eq!(defaults.policy, FourEyesPolicy::RiskBased);
        assert_eq!(defaults.owner_threshold_percent, Decimal::new(25, 0));
        assert!(defaults.high_risk_categories.contains(&"CRYPTO".to_owned()));
    }

    #[test]
    fn four_eyes_decision_matches_the_risk_rules() {
        let setting = FourEyesPolicySetting {
            policy: FourEyesPolicy::RiskBased,
            owner_threshold_percent: Decimal::new(25, 0),
            high_risk_categories: vec!["GAMBLING".to_owned()],
        };
        let clean = FourEyesSubject {
            risk_tier: Some("STANDARD".to_owned()),
            screening_result: Some("CLEAR".to_owned()),
            owners: vec![FourEyesOwner {
                ownership_percent: Some(Decimal::new(10, 0)),
                pep_declared: false,
                screening_status: "CLEAR".to_owned(),
            }],
            ..FourEyesSubject::default()
        };
        assert!(!compute_four_eyes_decision(&clean, &setting).required);

        let risky = FourEyesSubject {
            risk_tier: Some("high".to_owned()),
            screening_list_types: vec!["SANCTIONS".to_owned(), "PEP".to_owned()],
            business_category: Some("gambling".to_owned()),
            previously_rejected: true,
            duplicate_or_related: true,
            payout_owner_mismatch: true,
            owners: vec![FourEyesOwner {
                ownership_percent: Some(Decimal::new(30, 0)),
                pep_declared: true,
                screening_status: "POTENTIAL_MATCH".to_owned(),
            }],
            expected_monthly_volume: Some(Decimal::new(200_000, 0)),
            volume_threshold: Some(Decimal::new(100_000, 0)),
            ..FourEyesSubject::default()
        };
        let decision = compute_four_eyes_decision(&risky, &setting);
        assert!(decision.required);
        for reason in [
            "RISK_TIER_HIGH",
            "SCREENING_SANCTIONS_MATCH",
            "SCREENING_PEP_MATCH",
            "PEP_BENEFICIAL_OWNER",
            "LARGE_OWNERSHIP_SHARE",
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

        let always = FourEyesPolicySetting {
            policy: FourEyesPolicy::Always,
            ..setting.clone()
        };
        let never = FourEyesPolicySetting {
            policy: FourEyesPolicy::Never,
            ..setting
        };
        assert!(compute_four_eyes_decision(&clean, &always).required);
        assert!(!compute_four_eyes_decision(&risky, &never).required);
    }

    #[test]
    fn decision_time_four_eyes_never_weakens_a_stored_decision() {
        let setting = FourEyesPolicySetting {
            policy: FourEyesPolicy::RiskBased,
            owner_threshold_percent: Decimal::new(25, 0),
            high_risk_categories: vec![],
        };
        let kept =
            apply_four_eyes_for_decision(true, &json!(["PREVIOUSLY_REJECTED"]), &setting, None);
        assert!(kept.required);
        assert_eq!(kept.reasons, vec!["PREVIOUSLY_REJECTED".to_owned()]);
        let added = apply_four_eyes_for_decision(false, &json!([]), &setting, Some("HIGH"));
        assert!(added.required);
        assert_eq!(added.reasons, vec!["RISK_TIER_HIGH".to_owned()]);
        let never = FourEyesPolicySetting {
            policy: FourEyesPolicy::Never,
            ..setting
        };
        assert!(apply_four_eyes_for_decision(true, &json!([]), &never, Some("HIGH")).required);
    }

    #[test]
    fn payout_owner_mismatch_compares_holder_to_legal_and_trade_name() {
        let details = json!({ "accountHolder": "Acme  Trading" });
        assert!(!payout_owner_mismatch(
            Some(&details),
            Some("ACME TRADING"),
            None
        ));
        assert!(!payout_owner_mismatch(
            Some(&details),
            None,
            Some("acme-trading")
        ));
        assert!(payout_owner_mismatch(
            Some(&details),
            Some("Other Ltd"),
            None
        ));
        assert!(!payout_owner_mismatch(None, Some("Other Ltd"), None));
    }

    #[test]
    fn required_documents_honour_the_category_setting() {
        let setting = json!({
            "default": ["COMMERCIAL_REGISTRY"],
            "by_category": { "GAMBLING": ["COMMERCIAL_REGISTRY", "SECTOR_LICENSE"] }
        });
        assert_eq!(
            required_documents_from_setting(Some(&setting), Some("gambling")),
            vec!["COMMERCIAL_REGISTRY", "SECTOR_LICENSE"]
        );
        assert_eq!(
            required_documents_from_setting(Some(&setting), Some("RETAIL")),
            vec!["COMMERCIAL_REGISTRY"]
        );
        assert_eq!(
            required_documents_from_setting(None, None),
            DEFAULT_REQUIRED_KYB_DOCUMENTS
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn kyb_upload_gate_detects_type_and_active_content() {
        let pdf = b"%PDF-1.7\nhello";
        assert_eq!(detect_upload_mime(pdf), Some("application/pdf"));
        assert!(assert_upload_signature(pdf, Some("application/pdf")).is_ok());
        assert!(assert_upload_signature(pdf, Some("image/png")).is_err());
        assert!(assert_upload_signature(b"plain", Some("application/pdf")).is_err());
        assert_eq!(
            detect_upload_mime(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]),
            Some("image/png")
        );
        assert_eq!(
            detect_upload_mime(&[0xff, 0xd8, 0xff, 0xe0]),
            Some("image/jpeg")
        );
        assert_eq!(detect_upload_mime(b"GIF89a"), None);
        assert!(!contains_active_content(pdf));
        assert!(contains_active_content(b"%PDF-1.7 /JavaScript alert"));
        assert!(contains_active_content(b"<html><script>x</script>"));
        assert!(contains_active_content(&[0x7f, b'E', b'L', b'F', 2]));
        assert!(contains_active_content(b"#!/bin/sh"));
        assert_eq!(scan_kyb_status(pdf, Some("eicar")), "CLEAN");
        assert_eq!(scan_kyb_status(pdf, None), "PENDING");
        assert_eq!(
            scan_kyb_status(b"%PDF EICAR-STANDARD-ANTIVIRUS-TEST-FILE", Some("eicar")),
            "INFECTED"
        );
        assert_eq!(scan_kyb_status(b"<svg></svg>", None), "INFECTED");
    }

    #[test]
    fn case_actions_and_references_match_the_catalog() {
        assert!(case_actions("ATTEMPT_UNKNOWN").contains(&"INQUIRE"));
        assert!(case_actions("ATTEMPT_HELD").contains(&"MARK_SUCCEEDED"));
        assert_eq!(
            case_actions("RECON_AMOUNT_MISMATCH").to_vec(),
            vec!["ACKNOWLEDGE", "OPEN_SOURCE", "CLOSE_CASE"]
        );
        assert_eq!(
            case_actions("LEGACY_UNCLASSIFIED").to_vec(),
            vec!["ACKNOWLEDGE", "CLOSE_CASE"]
        );
        assert_eq!(
            case_actions("SOMETHING_NEW").to_vec(),
            vec!["ACKNOWLEDGE", "OPEN_SOURCE", "CLOSE_CASE"]
        );
        assert_eq!(
            case_reference(42, at("2026-01-02T03:04:05Z")),
            "CASE-2026-00042"
        );
    }

    #[test]
    fn inquiry_eligibility_is_safety_preserving() {
        assert_eq!(
            inquiry_eligibility(Some("OPEN"), Some("UNKNOWN"), false, true),
            ("ELIGIBLE", true)
        );
        assert_eq!(
            inquiry_eligibility(Some("IN_PROGRESS"), Some("VERIFYING"), false, true),
            ("ELIGIBLE", true)
        );
        assert_eq!(
            inquiry_eligibility(Some("RESOLVED"), Some("UNKNOWN"), false, true),
            ("CASE_RESOLVED", false)
        );
        assert_eq!(
            inquiry_eligibility(Some("PENDING_CHECKER"), Some("UNKNOWN"), false, true),
            ("CASE_PENDING_CHECKER", false)
        );
        assert_eq!(
            inquiry_eligibility(Some("OPEN"), None, false, true),
            ("NO_ATTEMPT", false)
        );
        assert_eq!(
            inquiry_eligibility(Some("OPEN"), Some("UNKNOWN"), true, true),
            ("ATTEMPT_TERMINAL", false)
        );
        assert_eq!(
            inquiry_eligibility(Some("OPEN"), Some("SUCCEEDED"), false, true),
            ("ATTEMPT_NOT_INQUIRABLE", false)
        );
        assert_eq!(
            inquiry_eligibility(Some("OPEN"), Some("UNKNOWN"), false, false),
            ("GATEWAY_HAS_NO_STATUS_INQUIRY", false)
        );
        assert_eq!(
            inquiry_skip_message("CASE_RESOLVED"),
            "The case is already resolved"
        );
        assert_eq!(
            inquiry_skip_message("WHAT"),
            "The inquiry could not be scheduled"
        );
    }

    #[test]
    fn incident_report_payload_matches_the_ts_shape() {
        let incident = json!({
            "title": "Outage",
            "summary": "Checkout down",
            "impactScope": "PLATFORM",
            "affectedServices": ["checkout", "core"],
            "rootCause": null,
        });
        let timeline =
            vec![json!({ "occurredAt": "2026-11-28T09:00:00.000Z", "summary": "Detected" })];
        let actions = vec![json!({ "title": "Rollback", "status": "OPEN" })];
        let payload = incident_report_payload(
            &incident,
            &timeline,
            &actions,
            &[],
            at("2026-11-28T10:00:00Z"),
        );
        assert_eq!(payload.get("reportType"), Some(&json!("INCIDENT")));
        assert_eq!(payload.get("returnCode"), Some(&json!("INC")));
        assert_eq!(
            payload.pointer("/narrative/impact"),
            Some(&json!(
                "Impact scope: PLATFORM. Affected services: checkout, core."
            ))
        );
        assert_eq!(
            payload.pointer("/narrative/rootCause"),
            Some(&json!("Under investigation"))
        );
        assert_eq!(
            payload.pointer("/narrative/remediation"),
            Some(&json!("Rollback (OPEN)"))
        );
    }

    #[test]
    fn incident_status_mapping_rejects_unknown_values() {
        assert_eq!(
            status_of("RESOLVED").map(IncidentStatus::as_str),
            Ok("RESOLVED")
        );
        assert!(status_of("SOMETHING").is_err());
        assert_eq!(
            severity_of("SEV1").map(IncidentSeverity::as_str),
            Ok("SEV1")
        );
        assert_eq!(
            category_of("SOMETHING").map(IncidentCategory::as_str),
            Ok("OTHER")
        );
    }

    #[test]
    fn affected_services_are_validated_not_silently_dropped() {
        // `z.array(z.string().min(1).max(120)).max(100)`: an absent key is `[]`.
        assert_eq!(
            bounded_string_array(&json!({}), "affectedServices", 100, 120).ok(),
            Some(Vec::new())
        );
        assert_eq!(
            bounded_string_array(
                &json!({ "affectedServices": ["checkout", "core"] }),
                "affectedServices",
                100,
                120,
            )
            .ok(),
            Some(vec!["checkout".to_owned(), "core".to_owned()])
        );
        // An empty or over-long entry is a 400 in TS; filtering it out would record fewer
        // affected services than the caller sent.
        assert!(bounded_string_array(
            &json!({ "affectedServices": [""] }),
            "affectedServices",
            100,
            120,
        )
        .is_err());
        let boundary = "a".repeat(120);
        assert!(bounded_string_array(
            &json!({ "affectedServices": [boundary] }),
            "affectedServices",
            100,
            120,
        )
        .is_ok());
        let over_long = "a".repeat(121);
        assert!(bounded_string_array(
            &json!({ "affectedServices": [over_long] }),
            "affectedServices",
            100,
            120,
        )
        .is_err());
        // The item count bound is still enforced.
        let too_many = vec!["svc"; 101];
        assert!(bounded_string_array(
            &json!({ "affectedServices": too_many }),
            "affectedServices",
            100,
            120,
        )
        .is_err());
    }

    #[test]
    fn operator_case_checklists_reject_unknown_items_like_the_ts_enum() {
        let allowed = ["EVIDENCE_REVIEWED", "ATTEMPT_STATUS_VERIFIED"];
        assert_eq!(
            enum_string_array(
                &json!({ "checklist": ["EVIDENCE_REVIEWED"] }),
                "checklist",
                &allowed,
                10,
            )
            .ok(),
            Some(vec!["EVIDENCE_REVIEWED".to_owned()])
        );
        // `z.array(z.enum(...))` answers 400; dropping the typo silently would let a caller think
        // the evidence was recorded.
        assert!(enum_string_array(
            &json!({ "checklist": ["EVIDENCE_REVIEWED", "TYPO"] }),
            "checklist",
            &allowed,
            10,
        )
        .is_err());
        assert_eq!(
            enum_string_array(&json!({}), "checklist", &allowed, 10).ok(),
            Some(Vec::new())
        );
        // `json!` has no `[expr; n]` repeat form; build the array first.
        let too_many_items = vec!["EVIDENCE_REVIEWED"; 11];
        assert!(enum_string_array(
            &json!({ "checklist": too_many_items }),
            "checklist",
            &allowed,
            10,
        )
        .is_err());
    }

    #[test]
    fn kyb_review_keeps_evidence_columns_the_body_omits() {
        // Prisma skips an `undefined` field (`admin.ts:4458-4459`), so the update must keep the
        // stored note and duplicate justification instead of binding NULL over them.
        assert!(KYB_REVIEW_UPDATE_SQL.contains("review_notes = CASE WHEN $9::boolean"));
        assert!(KYB_REVIEW_UPDATE_SQL.contains("duplicate_justification = CASE WHEN $10::boolean"));
        assert!(!KYB_REVIEW_UPDATE_SQL.contains("review_notes = $6"));
        assert!(!KYB_REVIEW_UPDATE_SQL.contains("duplicate_justification = $7"));
    }
}
