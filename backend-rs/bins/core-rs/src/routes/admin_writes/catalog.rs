//! Admin catalogue writes: gateways, gateway versions, rails, routes, credential sets,
//! commission profiles, velocity rules, gateway inquiries and the AI spec importer (P7-T07).
//!
//! | Route | TypeScript |
//! | :--- | :--- |
//! | `POST /gateways`, `PATCH /gateways/:id` | `admin.ts:13266`, `:13298` |
//! | `POST /gateways/:id/versions`, `POST /gateways/:id/rollback` | `admin.ts:13346`, `:13699` |
//! | `POST /gateway-versions/:vid/clone` | `admin.ts:13396` |
//! | `PUT /gateway-versions/:vid/{environments,auth,settings,crypto-profiles,flows,channels,status-rules,error-maps}` | `admin.ts:14439`..`:14962` |
//! | `POST /gateway-versions/:vid/{dry-run,run-suite,submit-approval}` | `admin.ts:15018`, `:15079`, `:15129` |
//! | `PUT /gateway-versions/:vid/rollback-version` | `admin.ts:15823` |
//! | `POST /rails`, `PATCH /rails/:id`, `PUT /rails/:id/fields` | `admin.ts:16066`, `:16118`, `:16214` |
//! | `POST /routes`, `PATCH /routes/:id`, `POST /routes/:id/state` | `admin.ts:16477`, `:16519`, `:16806` |
//! | `POST /routes/:id/health/{probe,override,override/clear}` | `admin.ts:16638`, `:16702`, `:16755` |
//! | `POST/PUT /credential-sets{/:id}`, `revoke` | `admin.ts:13861`, `:13931`, `:14035` |
//! | `POST /commission-profiles`, `/commission-profiles/:id/expire` | `admin.ts:18808`, `:18895` |
//! | `POST /velocity-rules`, `/velocity-rules/:id/deactivate` | `admin.ts:19075`, `:18996` |
//! | `POST /gateway-inquiries/:id/{cancel,run-now,retry}` | `admin.ts:11998`, `:12051`, `:12097` |
//! | `GET /gateways/ai-transcript`, `POST /gateways/spec-{verify,import}` | `admin.ts:12889`, `:12932`, `:12939` (implemented in `admin_writes/spec_importer.rs` on top of `pg-spec-importer`) |
//!
//! Preserved contracts:
//!
//! - gateway versions are mutable only in `DRAFT` (`GATEWAY_VERSION_NOT_EDITABLE`), and a
//!   rollback target must have been live before (`GATEWAY_VERSION_NOT_ROLLBACKABLE`);
//! - the twelve go-live gates are evaluated against the persisted evidence record, exactly like
//!   `GoLiveGateValidator`; the evidence is collected from the database and from the scenario suite
//!   executed against the in-process mock gateway ([`mock_gateway`]), never from a constant;
//! - the dry run executes the stored flows of the version, phase by phase, through the flow
//!   engine with its outbound port pointed at the mock gateway; every step outcome, request and
//!   response is recorded with secrets and PANs redacted;
//! - credential entry values are sealed with the Vault under `credential-set`; the plaintext (and
//!   the ciphertext) never enters a response or an audit row;
//! - lifecycle changes of commission profiles and velocity rules are maker-checker (`202` with an
//!   `approvalRequestId`), while creates/deactivations are immediate as in TS;
//! - route-health overrides follow `applyRouteHealthOverride`/`clearRouteHealthOverride`: an
//!   override to `HEALTHY` and a clear that makes a route healthier both need a second checker;
//! - every money/percentage value is `rust_decimal::Decimal` parsed from the zod regex; the stored
//!   percentage is a fraction (`0.030000` = 3%) exactly as TS stores it.
//!
//! ## Implemented AI onboarding path
//!
//! `GET /gateways/ai-transcript`, `POST /gateways/spec-verify` and `POST /gateways/spec-import`
//! are implemented in `admin_writes/spec_importer.rs` on top of `pg-spec-importer`: the transcript
//! embeds the committed `z.toJSONSchema` artefact, verify runs the four layers, and import
//! re-verifies inside one transaction, writes the DRAFT/PAUSED rows, seals the credentials, runs
//! the post-commit credential probe and audits `GATEWAY_SPEC_IMPORTED`. They are not 501 stubs.
//!
//! Deviation candidates (also reported to the coordinator): validation returns the first zod issue
//! instead of the full issue list; a malformed UUID path segment is `400 INVALID_BODY` rather than
//! the Prisma 500 (the P4 convention, DEV-076); route-health override operator cases are opened
//! without the full case catalog metadata (`pg-workers` is not a dependency here); an unparseable
//! `effectiveFrom`/`effectiveTo` answers `400` where Prisma would raise a 500; the Redis
//! invalidation bus (`invalidateGateway`/`invalidateCredential`) is not published because the core
//! shell has no wired invalidation transport yet; the rail-logo object-storage lock bind/release is
//! reduced to the promote/GC paths, so the namespace retention policy is not re-stamped on bind;
//! the sandbox suite honours a non-empty `scenarios` list instead of always running all fifteen
//! (the TypeScript route echoes the list but runs every scenario), and the dry run accepts the
//! TypeScript fields only, while the admin wizard also posts `scenario`/`payload` (the strict zod
//! object rejects them in TypeScript too, so this is an existing UI/API mismatch, not a port gap).
//!
//! ## Dry run, suite, credential check and route probe
//!
//! [`mock_gateway`] is the port of `MockGatewayServer.ts` (see its module documentation). It is a
//! crate-level public module (`pub mod mock_gateway;` in `lib.rs`) and also provides the real
//! loopback HTTP server for the P8-T06 harness.
//!
//! - `POST /gateway-versions/:vid/dry-run` walks the eight engine phases, materialises the stored
//!   flow of each phase through `PgFlowProvider`, executes the steps with `StepExecutor` and the
//!   mock as its egress, and returns the per-step status/error/request/response. A phase without a
//!   stored flow is omitted; `executed` is false only when no step ran at all.
//! - `POST /gateway-versions/:vid/run-suite` executes the requested scenarios against one mock
//!   instance and persists `evidence_json` before evaluating the twelve gates.
//! - `POST /credential-sets/:id/verify` is `CredentialCheckService.verify`: the declared
//!   `CREDENTIAL_CHECK` flow when the version has one, otherwise the authenticated base-URL probe
//!   through `pg-egress`, with the verdict recorded on the credential set.
//! - `POST /routes/:id/health/probe` is `RouteHealthProbeService.probe` plus the route-health
//!   bookkeeping: a read-only probe row, the probe counters and the audit row. It never changes the
//!   computed health state.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_crypto::vault::{EnvironmentKeyResolver, Vault};
use pg_domain_auth::Principal;
use pg_flow_engine::adapters::PgFlowProvider;
use pg_flow_engine::{
    profile_from_parts, validate_transform_usage, Attempt, BuiltinComputeRegistry,
    CanonicalStepStatus, Clock, CryptoProfile, CryptoProfileResolver, EgressPort, EgressRequest,
    FlowPhase, FlowStep, HttpMethod, OsRng, RetryPolicy, SecretResolver, SideEffect, StepContext,
    StepExecutor, StepExecutorOptions, SystemClock, TransformPipe, TransformPipeline,
    TransformUsage,
};
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, PgPool, Row};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::routes::write_support::{
    checklist_from_body, create_approval_on, write_audit_on, write_audit_with_approval_on,
    AuditActor,
};
use crate::routes::{common, CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

/// The in-process mock gateway (`core-back/engine/mockGateway/MockGatewayServer.ts`).
///
/// The file lives at `bins/core-rs/src/mock_gateway.rs`. The coordinator registers
/// `pub mod mock_gateway;` in `lib.rs`; until then this `#[path]` declaration compiles the same
/// file as a submodule of this route module. Replace it with `use crate::mock_gateway;` once the
/// crate-level module exists (the file itself does not change).
use crate::mock_gateway::{
    decimal_of, round_amount, MockEgress, MockGateway, MockGatewayOptions, ScenarioOutcome,
    CANONICAL_SANDBOX_AMOUNT, MOCK_SCENARIOS,
};

const JSON_LIMIT: u64 = MAX_JSON_BODY_BYTES_DEFAULT;

/// The pluggable-credential sentinel of a platform-owned credential set (`PLATFORM`).
const PLATFORM_EXTERNAL_MERCHANT_ID: &str = "PLATFORM";
const CREDENTIAL_SET_KEY_ID: &str = "credential-set";
const ROLLBACK_ELIGIBLE_STATES: [&str; 3] = ["LIVE", "SUPERSEDED", "ROLLED_BACK"];

/// The deterministic secret the dry run signs with: the mock gateway never sees a real key, and
/// the dry run must not need a production credential set to exercise a signing step.
const DRY_RUN_SIGNING_SECRET: &str = "payment-gateway-dry-run-mock-secret";

/// The customer fields a dry run supplies (`CUSTOMER_FIELD` parameters read these). A card number
/// is deliberately absent: a dry run must not fabricate a PAN.
const DRY_RUN_CUSTOMER_FIELDS: [(&str, &str); 6] = [
    ("customer_mobile", "+218910000000"),
    ("phone", "+218910000000"),
    ("otp", "1234"),
    ("birth_year", "1990"),
    ("national_id", "123456789012"),
    ("customer_email", "sandbox@example.invalid"),
];

/// The phases a dry run walks, in execution order (`FlowPhase::has_executor` phases only; `CANCEL`
/// is kept because the mock initiates it into `CANCELLED`).
const DRY_RUN_PHASES: [FlowPhase; 8] = [
    FlowPhase::CredentialCheck,
    FlowPhase::PreInitiate,
    FlowPhase::Initiate,
    FlowPhase::Submit,
    FlowPhase::Verify,
    FlowPhase::Cancel,
    FlowPhase::Refund,
    FlowPhase::Void,
];

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        // Gateways and versions.
        mounted(
            "POST",
            "/internal/admin/gateways",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:13266",
            create_gateway,
        ),
        mounted(
            "PATCH",
            "/internal/admin/gateways/:id",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:13298",
            patch_gateway,
        ),
        mounted(
            "POST",
            "/internal/admin/gateways/:id/versions",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:13346",
            create_gateway_version,
        ),
        mounted(
            "POST",
            "/internal/admin/gateways/:id/rollback",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:13699",
            rollback_gateway,
        ),
        mounted(
            "POST",
            "/internal/admin/gateway-versions/:vid/clone",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:13396",
            clone_gateway_version,
        ),
        mounted(
            "PUT",
            "/internal/admin/gateway-versions/:vid/environments",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:14439",
            put_environment,
        ),
        mounted(
            "PUT",
            "/internal/admin/gateway-versions/:vid/auth",
            &["gateway:write", "credential:write"],
            "core-back/api/internal/admin.ts:14478",
            put_auth,
        ),
        mounted(
            "PUT",
            "/internal/admin/gateway-versions/:vid/settings",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:14522",
            put_settings,
        ),
        mounted(
            "PUT",
            "/internal/admin/gateway-versions/:vid/crypto-profiles",
            &["gateway:write", "security:write"],
            "core-back/api/internal/admin.ts:14559",
            put_crypto_profiles,
        ),
        mounted(
            "PUT",
            "/internal/admin/gateway-versions/:vid/flows",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:14823",
            put_flows,
        ),
        mounted(
            "PUT",
            "/internal/admin/gateway-versions/:vid/channels",
            &["gateway:write", "security:write"],
            "core-back/api/internal/admin.ts:14832",
            put_channels,
        ),
        mounted(
            "PUT",
            "/internal/admin/gateway-versions/:vid/status-rules",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:14909",
            put_status_rules,
        ),
        mounted(
            "PUT",
            "/internal/admin/gateway-versions/:vid/error-maps",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:14962",
            put_error_maps,
        ),
        mounted(
            "POST",
            "/internal/admin/gateway-versions/:vid/dry-run",
            &["gateway:test"],
            "core-back/api/internal/admin.ts:15018",
            dry_run,
        ),
        mounted(
            "POST",
            "/internal/admin/gateway-versions/:vid/run-suite",
            &["gateway:test"],
            "core-back/api/internal/admin.ts:15079",
            run_suite,
        ),
        mounted(
            "POST",
            "/internal/admin/gateway-versions/:vid/submit-approval",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:15129",
            submit_approval,
        ),
        mounted(
            "PUT",
            "/internal/admin/gateway-versions/:vid/rollback-version",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:15823",
            put_rollback_version,
        ),
        // Rails.
        mounted(
            "POST",
            "/internal/admin/rails",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:16066",
            create_rail,
        ),
        mounted(
            "PATCH",
            "/internal/admin/rails/:id",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:16118",
            patch_rail,
        ),
        mounted(
            "PUT",
            "/internal/admin/rails/:id/fields",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:16214",
            put_rail_fields,
        ),
        // Routes.
        mounted(
            "POST",
            "/internal/admin/routes",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:16477",
            create_route,
        ),
        mounted(
            "PATCH",
            "/internal/admin/routes/:id",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:16519",
            patch_route,
        ),
        mounted(
            "POST",
            "/internal/admin/routes/:id/health/probe",
            &["gateway:test", "gateway:write"],
            "core-back/api/internal/admin.ts:16638",
            probe_route,
        ),
        mounted(
            "POST",
            "/internal/admin/routes/:id/health/override",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:16702",
            override_route_health,
        ),
        mounted(
            "POST",
            "/internal/admin/routes/:id/health/override/clear",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:16755",
            clear_route_health_override,
        ),
        mounted(
            "POST",
            "/internal/admin/routes/:id/state",
            &["gateway:write"],
            "core-back/api/internal/admin.ts:16806",
            set_route_state,
        ),
        // Credential sets.
        mounted(
            "POST",
            "/internal/admin/credential-sets",
            &["credential:write", "gateway:write"],
            "core-back/api/internal/admin.ts:13861",
            create_credential_set,
        ),
        mounted(
            "PUT",
            "/internal/admin/credential-sets/:id",
            &["credential:write", "gateway:write"],
            "core-back/api/internal/admin.ts:13931",
            rotate_credential_set,
        ),
        mounted(
            "POST",
            "/internal/admin/credential-sets/:id/verify",
            &["credential:write", "gateway:write"],
            "core-back/api/internal/admin.ts:13991",
            verify_credential_set,
        ),
        mounted(
            "POST",
            "/internal/admin/credential-sets/:id/revoke",
            &["credential:write", "gateway:write"],
            "core-back/api/internal/admin.ts:14035",
            revoke_credential_set,
        ),
        // Commission and velocity.
        mounted(
            "POST",
            "/internal/admin/commission-profiles",
            &["commission:write"],
            "core-back/api/internal/admin.ts:18808",
            create_commission_profile,
        ),
        mounted(
            "POST",
            "/internal/admin/commission-profiles/:id/expire",
            &["commission:write"],
            "core-back/api/internal/admin.ts:18895",
            expire_commission_profile,
        ),
        mounted(
            "POST",
            "/internal/admin/velocity-rules",
            &["velocity:write", "compliance:write"],
            "core-back/api/internal/admin.ts:19075",
            create_velocity_rule,
        ),
        mounted(
            "POST",
            "/internal/admin/velocity-rules/:id/deactivate",
            &["velocity:write", "compliance:write"],
            "core-back/api/internal/admin.ts:18996",
            deactivate_velocity_rule,
        ),
        // Gateway inquiries.
        mounted(
            "POST",
            "/internal/admin/gateway-inquiries/:id/cancel",
            &["attempt:inquire", "case:write", "operator:write"],
            "core-back/api/internal/admin.ts:11998",
            cancel_inquiry,
        ),
        mounted(
            "POST",
            "/internal/admin/gateway-inquiries/:id/run-now",
            &["attempt:inquire", "case:write", "operator:write"],
            "core-back/api/internal/admin.ts:12051",
            run_inquiry_now,
        ),
        mounted(
            "POST",
            "/internal/admin/gateway-inquiries/:id/retry",
            &["attempt:inquire", "case:write", "operator:write"],
            "core-back/api/internal/admin.ts:12097",
            retry_inquiry,
        ),
    ]
}

fn mounted(
    method: &str,
    path: &str,
    authorities: &[&str],
    ts_origin: &str,
    handler: CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Admin, Authn::Session, ts_origin)
            .authorities(authorities)
            .body(BodyRule::Json { limit: JSON_LIMIT }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

macro_rules! json_handler {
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
                    Err(error) => crate::http::error_response(request, error),
                }
            })
        }
    };
}

// ---------------------------------------------------------------------------
// Request plumbing
// ---------------------------------------------------------------------------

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
        let bytes = crate::http::read_payload(payload, JSON_LIMIT).await?;
        if bytes.is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
        if !matches!(first, Some(&b'{') | Some(&b'[')) {
            return Err(ApiError::malformed_json());
        }
        return crate::http::parse_json_body(bytes.as_ref());
    }
    if crate::http::is_urlencoded_content_type(content_type) {
        let bytes = crate::http::read_payload(payload, JSON_LIMIT).await?;
        let mut map = Map::new();
        for (key, value) in url::form_urlencoded::parse(bytes.as_ref()) {
            map.insert(key.into_owned(), Value::String(value.into_owned()));
        }
        return Ok(Value::Object(map));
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

/// A route parameter by template suffix (`suffix = 0` is the last segment).
fn path_param(request: &HttpRequest, suffix: usize) -> Result<String, ApiError> {
    let path = request.path().trim_end_matches('/');
    let mut segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    for _ in 0..suffix {
        segments.pop();
    }
    segments
        .pop()
        .map(str::to_owned)
        .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "A path parameter is required"))
}

fn uuid_param(request: &HttpRequest, suffix: usize) -> Result<Uuid, ApiError> {
    let raw = path_param(request, suffix)?;
    Uuid::parse_str(&raw)
        .map_err(|_| ApiError::new(400, "INVALID_BODY", "The path parameter must be a UUID"))
}

fn body_object(body: &Value) -> Result<&Map<String, Value>, ApiError> {
    body.as_object()
        .ok_or_else(|| invalid(&[], "invalid_type", "Invalid input: expected object"))
}

// ---------------------------------------------------------------------------
// Zod-shaped validation helpers
// ---------------------------------------------------------------------------

fn invalid(path: &[&str], code: &str, message: impl Into<String>) -> ApiError {
    ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(json!([{
        "path": path
            .iter()
            .map(|segment| Value::String((*segment).to_owned()))
            .collect::<Vec<_>>(),
        "code": code,
        "message": message.into(),
    }]))
}

/// `String.prototype.length` (UTF-16 code units), which zod counts.
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn no_unknown(map: &Map<String, Value>, allowed: &[&str], path: &[&str]) -> Result<(), ApiError> {
    let unknown: Vec<Value> = map
        .keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .map(|key| Value::String(key.clone()))
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    let keys: Vec<String> = unknown
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let error = invalid(path, "unrecognized_keys", "Unrecognized key(s) in object");
    let mut details = error.details.clone().unwrap_or(Value::Array(Vec::new()));
    if let Some(issue) = details.get_mut(0).and_then(Value::as_object_mut) {
        issue.insert("keys".to_owned(), Value::Array(unknown));
    }
    tracing::debug!(keys = ?keys, "unrecognized body key refused");
    Err(error.with_details(details))
}

fn req_str(
    map: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
) -> Result<String, ApiError> {
    let value = map
        .get(key)
        .ok_or_else(|| invalid(&[key], "invalid_type", "Required"))?;
    let Some(text) = value.as_str() else {
        return Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected string",
        ));
    };
    let len = js_len(text);
    if len < min {
        return Err(invalid(
            &[key],
            "too_small",
            "String must contain at least the minimum number of characters",
        ));
    }
    if len > max {
        return Err(invalid(
            &[key],
            "too_big",
            "String must contain at most the maximum number of characters",
        ));
    }
    Ok(text.to_owned())
}

fn opt_str(
    map: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
) -> Result<Option<String>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Null) => Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected string",
        )),
        Some(_) => req_str(map, key, min, max).map(Some),
    }
}

fn req_enum(map: &Map<String, Value>, key: &str, allowed: &[&str]) -> Result<String, ApiError> {
    let text = req_str(map, key, 1, 64)?;
    if !allowed.contains(&text.as_str()) {
        return Err(invalid(&[key], "invalid_value", "Invalid option"));
    }
    Ok(text)
}

fn opt_enum(
    map: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
) -> Result<Option<String>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Null) => Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected string",
        )),
        Some(_) => req_enum(map, key, allowed).map(Some),
    }
}

fn req_bool(map: &Map<String, Value>, key: &str, default: bool) -> Result<bool, ApiError> {
    match map.get(key) {
        None => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected boolean",
        )),
    }
}

fn opt_bool(map: &Map<String, Value>, key: &str) -> Result<Option<bool>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected boolean",
        )),
    }
}

fn int_value(map: &Map<String, Value>, key: &str, min: i64, max: i64) -> Result<i64, ApiError> {
    let value = map
        .get(key)
        .ok_or_else(|| invalid(&[key], "invalid_type", "Required"))?;
    let number = match value {
        Value::Number(number) => number.as_i64(),
        _ => None,
    };
    let Some(number) = number else {
        return Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected integer",
        ));
    };
    if number < min {
        return Err(invalid(&[key], "too_small", "Number is too small"));
    }
    if number > max {
        return Err(invalid(&[key], "too_big", "Number is too big"));
    }
    Ok(number)
}

fn opt_int(
    map: &Map<String, Value>,
    key: &str,
    min: i64,
    max: i64,
) -> Result<Option<i64>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Null) => Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected integer",
        )),
        Some(_) => int_value(map, key, min, max).map(Some),
    }
}

fn int_or(
    map: &Map<String, Value>,
    key: &str,
    min: i64,
    max: i64,
    default: i64,
) -> Result<i64, ApiError> {
    match map.get(key) {
        None => Ok(default),
        Some(Value::Null) => Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected integer",
        )),
        Some(_) => int_value(map, key, min, max),
    }
}

/// The zod amount grammar: `^\d{1,14}(\.\d{1,4})?$`.
fn amount_syntax(text: &str) -> bool {
    let mut parts = text.split('.');
    let whole = parts.next().unwrap_or("");
    let fraction = parts.next();
    if parts.next().is_some() {
        return false;
    }
    if whole.is_empty() || whole.len() > 14 || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    match fraction {
        None => true,
        Some(fraction) => {
            !fraction.is_empty()
                && fraction.len() <= 4
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

/// The zod percentage grammar: `^\d{1,6}(\.\d{1,6})?$`.
fn percentage_syntax(text: &str) -> bool {
    let mut parts = text.split('.');
    let whole = parts.next().unwrap_or("");
    let fraction = parts.next();
    if parts.next().is_some() {
        return false;
    }
    if whole.is_empty() || whole.len() > 6 || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    match fraction {
        None => true,
        Some(fraction) => {
            !fraction.is_empty()
                && fraction.len() <= 6
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

fn parse_amount_text(text: &str, path: &[&str]) -> Result<Decimal, ApiError> {
    if !amount_syntax(text) {
        return Err(invalid(
            path,
            "invalid_string",
            "String must match the amount pattern",
        ));
    }
    Decimal::from_str(text)
        .map_err(|_| invalid(path, "custom", "The amount is not a valid decimal"))
}

fn req_amount(map: &Map<String, Value>, key: &str) -> Result<Decimal, ApiError> {
    let text = req_str(map, key, 1, 32)?;
    parse_amount_text(&text, &[key])
}

fn opt_amount(map: &Map<String, Value>, key: &str) -> Result<Option<Decimal>, ApiError> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Null) => Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected string",
        )),
        Some(_) => req_amount(map, key).map(Some),
    }
}

fn req_percentage(map: &Map<String, Value>, key: &str) -> Result<Decimal, ApiError> {
    let text = req_str(map, key, 1, 32)?;
    if !percentage_syntax(&text) {
        return Err(invalid(
            &[key],
            "invalid_string",
            "String must match the percentage pattern",
        ));
    }
    Decimal::from_str(&text)
        .map_err(|_| invalid(&[key], "custom", "The percentage is not a valid decimal"))
}

fn opt_string_list(
    map: &Map<String, Value>,
    key: &str,
    item_max: usize,
    max_items: usize,
) -> Result<Option<Vec<String>>, ApiError> {
    let Some(value) = map.get(key) else {
        return Ok(None);
    };
    let Some(items) = value.as_array() else {
        return Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected array",
        ));
    };
    if items.len() > max_items {
        return Err(invalid(&[key], "too_big", "Array must contain fewer items"));
    }
    let mut result = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let index_text = index.to_string();
        let Some(text) = item.as_str() else {
            return Err(invalid(
                &[key, index_text.as_str()],
                "invalid_type",
                "Invalid input: expected string",
            ));
        };
        if js_len(text) > item_max {
            return Err(invalid(
                &[key, index_text.as_str()],
                "too_big",
                "String must contain at most the maximum number of characters",
            ));
        }
        result.push(text.to_owned());
    }
    Ok(Some(result))
}

fn string_list_or_empty(
    map: &Map<String, Value>,
    key: &str,
    item_max: usize,
    max_items: usize,
) -> Result<Vec<String>, ApiError> {
    Ok(opt_string_list(map, key, item_max, max_items)?.unwrap_or_default())
}

fn req_string_list(
    map: &Map<String, Value>,
    key: &str,
    item_max: usize,
    max_items: usize,
) -> Result<Vec<String>, ApiError> {
    opt_string_list(map, key, item_max, max_items)?
        .ok_or_else(|| invalid(&[key], "invalid_type", "Required"))
}

fn opt_record(
    map: &Map<String, Value>,
    key: &str,
    key_max: usize,
) -> Result<Option<Map<String, Value>>, ApiError> {
    let Some(value) = map.get(key) else {
        return Ok(None);
    };
    let Some(record) = value.as_object() else {
        return Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected object",
        ));
    };
    if record.keys().any(|name| js_len(name) > key_max) {
        return Err(invalid(&[key], "too_big", "A record key is too long"));
    }
    Ok(Some(record.clone()))
}

fn req_record(
    map: &Map<String, Value>,
    key: &str,
    key_max: usize,
) -> Result<Map<String, Value>, ApiError> {
    opt_record(map, key, key_max)?.ok_or_else(|| invalid(&[key], "invalid_type", "Required"))
}

fn opt_object_array<'a>(
    map: &'a Map<String, Value>,
    key: &str,
    max_items: usize,
) -> Result<Option<Vec<&'a Map<String, Value>>>, ApiError> {
    let Some(value) = map.get(key) else {
        return Ok(None);
    };
    let Some(items) = value.as_array() else {
        return Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected array",
        ));
    };
    if items.len() > max_items {
        return Err(invalid(&[key], "too_big", "Array must contain fewer items"));
    }
    let mut result = Vec::with_capacity(items.len());
    for item in items {
        let Some(record) = item.as_object() else {
            return Err(invalid(
                &[key],
                "invalid_type",
                "Invalid input: expected object",
            ));
        };
        result.push(record);
    }
    Ok(Some(result))
}

fn req_object_array<'a>(
    map: &'a Map<String, Value>,
    key: &str,
    max_items: usize,
) -> Result<Vec<&'a Map<String, Value>>, ApiError> {
    opt_object_array(map, key, max_items)?
        .ok_or_else(|| invalid(&[key], "invalid_type", "Required"))
}

// ---------------------------------------------------------------------------
// Shared database helpers
// ---------------------------------------------------------------------------

fn db(error: sqlx::Error) -> ApiError {
    common::database_error(error)
}

fn iso_date(value: NaiveDateTime) -> String {
    pg_types::JsDate(value.and_utc()).to_iso_string()
}

fn iso(value: DateTime<Utc>) -> String {
    pg_types::JsDate(value).to_iso_string()
}

fn decimal_json(value: Decimal) -> Value {
    Value::String(pg_types::DecimalJs(value).to_string())
}

fn opt_decimal_json(value: Option<Decimal>) -> Value {
    value.map_or(Value::Null, decimal_json)
}

/// `String(prismaDecimal)`: decimal.js text, and the literal `"null"` for a null column.
fn ts_string_decimal(value: Option<Decimal>) -> Value {
    Value::String(value.map_or_else(
        || "null".to_owned(),
        |decimal| pg_types::DecimalJs(decimal).to_string(),
    ))
}

fn js_object(value: &Value) -> Value {
    pg_types::js_object_order(value)
}

fn not_found(code: &str, message: &str) -> ApiError {
    ApiError::new(404, code, message)
}

fn conflict(code: &str, message: impl Into<String>) -> ApiError {
    ApiError::new(409, code, message)
}

fn vault() -> Vault<EnvironmentKeyResolver> {
    Vault::new(EnvironmentKeyResolver::from_process_env())
}

/// `assertVersionEditable`: a version's configuration may only change while it is a `DRAFT`.
fn assert_editable_state(state: &str) -> Result<(), ApiError> {
    if state == "DRAFT" {
        return Ok(());
    }
    Err(conflict(
        "GATEWAY_VERSION_NOT_EDITABLE",
        "Only a DRAFT gateway version can be edited; clone it as a new version",
    )
    .with_details(json!({ "state": state })))
}

fn rollback_state_eligible(state: &str) -> bool {
    ROLLBACK_ELIGIBLE_STATES.contains(&state)
}

fn audit_enabled(state: &AppState) -> bool {
    state.pools.audit.is_some()
}

async fn load_gateway_version_state(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<Option<String>, ApiError> {
    let row = sqlx::query("SELECT state::text AS state FROM gateway_versions WHERE id = $1")
        .bind(version_id)
        .fetch_optional(pool)
        .await
        .map_err(db)?;
    let Some(row) = row else {
        return Ok(None);
    };
    row.try_get::<String, _>("state")
        .map(Some)
        .map_err(|_| ApiError::server_error())
}

async fn require_editable_version(pool: &PgPool, version_id: Uuid) -> Result<(), ApiError> {
    let state = load_gateway_version_state(pool, version_id)
        .await?
        .ok_or_else(|| {
            not_found(
                "GATEWAY_VERSION_NOT_FOUND",
                "The gateway version does not exist",
            )
        })?;
    assert_editable_state(&state)
}

/// The id-lookup of a route/rail/profile with a typed 404.
async fn require_row(
    pool: &PgPool,
    table: &str,
    id: Uuid,
    code: &str,
    message: &str,
) -> Result<(), ApiError> {
    // `table` is a compile-time literal at every call site, never request input.
    let sql = format!("SELECT id FROM {table} WHERE id = $1");
    // audited: static fragments only (all call sites pass a compile-time table name)
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(db)?;
    if row.is_none() {
        return Err(not_found(code, message));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Gateways
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct GatewayCreate {
    code: String,
    name: String,
    operator: String,
    country: String,
    aliases: Vec<String>,
    kind: String,
    verification_state: String,
    risk_class: String,
    provider_family: String,
    provider_source: String,
    provider_environment: String,
    provenance: String,
    contract_version: Option<String>,
    contract_hash: Option<String>,
}

fn parse_gateway_create(body: &Value) -> Result<GatewayCreate, ApiError> {
    let map = body_object(body)?;
    no_unknown(
        map,
        &[
            "code",
            "name",
            "operator",
            "country",
            "aliases",
            "kind",
            "verificationState",
            "riskClass",
            "providerFamily",
            "providerSource",
            "providerEnvironment",
            "provenance",
            "contractVersion",
            "contractHash",
        ],
        &[],
    )?;
    let code = req_str(map, "code", 2, 64)?;
    if !code.bytes().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
    }) {
        return Err(invalid(
            &["code"],
            "invalid_string",
            "String must match the code pattern",
        ));
    }
    let name = req_str(map, "name", 2, 160)?;
    let operator = req_str(map, "operator", 2, 160)?;
    let country = match map.get("country") {
        None => "LY".to_owned(),
        Some(_) => req_str(map, "country", 2, 2)?,
    };
    let aliases = match map.get("aliases") {
        None => Vec::new(),
        Some(_) => {
            let aliases = req_string_list(map, "aliases", 64, 20)?;
            if aliases.iter().any(String::is_empty) {
                return Err(invalid(
                    &["aliases"],
                    "too_small",
                    "String must contain at least one character",
                ));
            }
            aliases
        }
    };
    let kind = req_enum(
        map,
        "kind",
        &["DIRECT", "AGGREGATOR", "NATIVE_ADAPTER", "INTERNAL"],
    )?;
    let verification_state = opt_enum(map, "verificationState", &["VERIFIED", "UNVERIFIED"])?
        .unwrap_or_else(|| "UNVERIFIED".to_owned());
    let risk_class = opt_enum(map, "riskClass", &["NORMAL", "HIGH_RISK"])?
        .unwrap_or_else(|| "NORMAL".to_owned());
    let provider_family = opt_str(map, "providerFamily", 1, 64)?.unwrap_or_else(|| code.clone());
    let provider_source = opt_enum(
        map,
        "providerSource",
        &["EMULATED_FAKE_RAILS", "OFFICIAL_PROVIDER"],
    )?
    .unwrap_or_else(|| "OFFICIAL_PROVIDER".to_owned());
    let provider_environment = opt_enum(
        map,
        "providerEnvironment",
        &["EMULATOR", "SANDBOX", "PRODUCTION"],
    )?
    .unwrap_or_else(|| {
        if provider_source == "EMULATED_FAKE_RAILS" {
            "EMULATOR".to_owned()
        } else {
            "PRODUCTION".to_owned()
        }
    });
    let provenance = opt_str(map, "provenance", 1, 64)?.unwrap_or_else(|| "MANUAL".to_owned());
    let contract_version = opt_str(map, "contractVersion", 1, 64)?;
    let contract_hash = opt_str(map, "contractHash", 1, 128)?;
    Ok(GatewayCreate {
        code,
        name,
        operator,
        country: country.to_uppercase(),
        aliases,
        kind,
        verification_state,
        risk_class,
        provider_family,
        provider_source,
        provider_environment,
        provenance,
        contract_version,
        contract_hash,
    })
}

async fn create_gateway_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let mut parsed = parse_gateway_create(&body)?;
    // Legacy/client callers that omit classification get the plane's legal default; explicit
    // forbidden classes are still rejected below and by the database trigger.
    if body.get("providerSource").is_none() && body.get("providerEnvironment").is_none() {
        if matches!(
            state.config.execution_plane,
            pg_domain_auth::ExecutionPlane::Sandbox
        ) {
            parsed.provider_source = "EMULATED_FAKE_RAILS".to_owned();
            parsed.provider_environment = "EMULATOR".to_owned();
        } else {
            parsed.provider_source = "OFFICIAL_PROVIDER".to_owned();
            parsed.provider_environment = "PRODUCTION".to_owned();
        }
    }
    let source =
        pg_provider_policy::ProviderSource::parse(&parsed.provider_source).ok_or_else(|| {
            invalid(
                &["providerSource"],
                "invalid_value",
                "Invalid provider source",
            )
        })?;
    let environment = pg_provider_policy::ProviderEnvironment::parse(&parsed.provider_environment)
        .ok_or_else(|| {
            invalid(
                &["providerEnvironment"],
                "invalid_value",
                "Invalid provider environment",
            )
        })?;
    let context = pg_provider_policy::PolicyContext {
        deployment_environment: state.config.deployment_environment,
        testing_server_attested: state.config.testing_server_attested,
        allow_official_sandbox_on_live: state.config.allow_official_sandbox_on_live,
        execution_plane: match state.config.execution_plane {
            pg_domain_auth::ExecutionPlane::Live => pg_provider_policy::ExecutionPlane::Live,
            pg_domain_auth::ExecutionPlane::Sandbox => pg_provider_policy::ExecutionPlane::Sandbox,
        },
    };
    pg_provider_policy::validate_provider_classification(&context, source, environment)
        .map_err(|denial| {
            ApiError::new(400, denial.code, denial.message).with_details(json!([{
                "path": ["providerSource", "providerEnvironment"],
                "message": "Provider classification is forbidden for this deployment and execution plane"
            }]))
        })?;
    let id = pg_types::new_v7();
    let row = sqlx::query(
        "INSERT INTO gateways (id, created_at, updated_at, code, name, operator, country, aliases,
                               kind, status, verification_state, risk_class, provider_family,
                               provider_source, provider_environment, provenance,
                               contract_version, contract_hash)
         VALUES ($1, now(), now(), $2, $3, $4, $5, $6, $7::\"GatewayKind\", 'DRAFT',
                 $8::\"GatewayVerificationState\", $9::\"GatewayRiskClass\", $10,
                 $11::\"ProviderSource\", $12::\"ProviderEnvironment\", $13, $14, $15)
         RETURNING id, code, status::text AS status",
    )
    .bind(id)
    .bind(parsed.code.as_str())
    .bind(parsed.name.as_str())
    .bind(parsed.operator.as_str())
    .bind(parsed.country.as_str())
    .bind(Value::Array(
        parsed
            .aliases
            .iter()
            .map(|alias| Value::String(alias.clone()))
            .collect(),
    ))
    .bind(parsed.kind.as_str())
    .bind(parsed.verification_state.as_str())
    .bind(parsed.risk_class.as_str())
    .bind(parsed.provider_family.as_str())
    .bind(source.as_str())
    .bind(environment.as_str())
    .bind(parsed.provenance.as_str())
    .bind(parsed.contract_version.as_deref())
    .bind(parsed.contract_hash.as_deref())
    .fetch_one(&state.pools.main)
    .await
    .map_err(|error| {
        let message = error.to_string();
        if message.contains("PROVIDER_POLICY_VIOLATION")
            || message.contains("SANDBOX_FENCE_VIOLATION")
        {
            ApiError::new(
                400,
                "PROVIDER_POLICY_VIOLATION",
                "Provider policy rejected the gateway classification",
            )
        } else {
            db(error)
        }
    })?;
    let response = json!({
        "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "code": row.try_get::<String, _>("code").map_err(|_| ApiError::server_error())?,
        "status": row.try_get::<String, _>("status").map_err(|_| ApiError::server_error())?,
        "providerSource": parsed.provider_source,
        "providerEnvironment": parsed.provider_environment,
        "providerFamily": parsed.provider_family,
        "provenance": parsed.provenance,
    });
    Ok(common::json_response(StatusCode::CREATED, &response))
}

#[derive(Debug)]
struct GatewayPatch {
    code: Option<String>,
    name: Option<String>,
    operator: Option<String>,
    country: Option<String>,
    aliases: Option<Vec<String>>,
    kind: Option<String>,
    verification_state: Option<String>,
    risk_class: Option<String>,
    provider_source: Option<String>,
    provider_environment: Option<String>,
}

fn parse_gateway_patch(body: &Value) -> Result<GatewayPatch, ApiError> {
    let map = body_object(body)?;
    no_unknown(
        map,
        &[
            "code",
            "name",
            "operator",
            "country",
            "aliases",
            "kind",
            "verificationState",
            "riskClass",
            "reason",
            "checklist",
            "providerSource",
            "providerEnvironment",
            "providerFamily",
            "provenance",
            "contractVersion",
            "contractHash",
        ],
        &[],
    )?;
    let provider_source = opt_enum(
        map,
        "providerSource",
        &["EMULATED_FAKE_RAILS", "OFFICIAL_PROVIDER"],
    )?;
    let provider_environment = opt_enum(
        map,
        "providerEnvironment",
        &["EMULATOR", "SANDBOX", "PRODUCTION"],
    )?;
    let _reason = opt_str(map, "reason", 3, 500)?;
    let _checklist = opt_string_list(map, "checklist", 64, 10)?;
    let code = opt_str(map, "code", 2, 64)?;
    if let Some(code) = &code {
        if !code.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        }) {
            return Err(invalid(
                &["code"],
                "invalid_string",
                "String must match the code pattern",
            ));
        }
    }
    Ok(GatewayPatch {
        code,
        name: opt_str(map, "name", 2, 160)?,
        operator: opt_str(map, "operator", 2, 160)?,
        country: opt_str(map, "country", 2, 2)?.map(|value| value.to_uppercase()),
        aliases: {
            let aliases = opt_string_list(map, "aliases", 64, 20)?;
            if aliases
                .as_ref()
                .is_some_and(|items| items.iter().any(String::is_empty))
            {
                return Err(invalid(
                    &["aliases"],
                    "too_small",
                    "String must contain at least one character",
                ));
            }
            aliases
        },
        kind: opt_enum(
            map,
            "kind",
            &["DIRECT", "AGGREGATOR", "NATIVE_ADAPTER", "INTERNAL"],
        )?,
        verification_state: opt_enum(map, "verificationState", &["VERIFIED", "UNVERIFIED"])?,
        risk_class: opt_enum(map, "riskClass", &["NORMAL", "HIGH_RISK"])?,
        provider_source,
        provider_environment,
    })
}

async fn patch_gateway_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 0)?;
    let body = read_json_body(request, payload).await?;
    let parsed = parse_gateway_patch(&body)?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut tx = state.pools.main.begin().await.map_err(db)?;
    let before = sqlx::query(
        "SELECT code, name, operator, country::text AS country, aliases, kind::text AS kind,
                verification_state::text AS verification_state, risk_class::text AS risk_class,
                provider_source::text AS provider_source,
                provider_environment::text AS provider_environment,
                provider_family
           FROM gateways WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db)?
    .ok_or_else(|| not_found("GATEWAY_NOT_FOUND", "The gateway does not exist"))?;
    let current_source: String = before.try_get("provider_source").map_err(db)?;
    let current_environment: String = before.try_get("provider_environment").map_err(db)?;
    let current_family: String = before.try_get("provider_family").map_err(db)?;
    if parsed
        .provider_source
        .as_deref()
        .is_some_and(|value| value != current_source)
        || parsed
            .provider_environment
            .as_deref()
            .is_some_and(|value| value != current_environment)
        || body
            .get("providerFamily")
            .and_then(Value::as_str)
            .is_some_and(|value| value != current_family)
    {
        return Err(ApiError::new(
            400,
            "PROVIDER_POLICY_VIOLATION",
            "Provider classification is immutable; create a new integration to change source or environment",
        ));
    }
    let row = sqlx::query(
        "UPDATE gateways SET
            code = COALESCE($2, code),
            name = COALESCE($3, name),
            operator = COALESCE($4, operator),
            country = COALESCE($5, country),
            aliases = COALESCE($6, aliases),
            kind = COALESCE($7::\"GatewayKind\", kind),
            verification_state = COALESCE($8::\"GatewayVerificationState\", verification_state),
            risk_class = COALESCE($9::\"GatewayRiskClass\", risk_class),
            updated_at = now()
          WHERE id = $1
      RETURNING id, name, code, operator, country::text AS country, aliases, kind::text AS kind,
                verification_state::text AS verification_state, risk_class::text AS risk_class",
    )
    .bind(id)
    .bind(parsed.code.as_deref())
    .bind(parsed.name.as_deref())
    .bind(parsed.operator.as_deref())
    .bind(parsed.country.as_deref())
    .bind(parsed.aliases.as_ref().map(|aliases| {
        Value::Array(
            aliases
                .iter()
                .map(|alias| Value::String(alias.clone()))
                .collect(),
        )
    }))
    .bind(parsed.kind.as_deref())
    .bind(parsed.verification_state.as_deref())
    .bind(parsed.risk_class.as_deref())
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "GATEWAY_UPDATED",
        "GATEWAY",
        &id.to_string(),
        json!({
            "code": before.try_get::<String, _>("code").unwrap_or_default(),
            "name": before.try_get::<String, _>("name").unwrap_or_default(),
            "operator": before.try_get::<String, _>("operator").unwrap_or_default(),
            "country": before.try_get::<String, _>("country").unwrap_or_default(),
            "aliases": before.try_get::<Value, _>("aliases").unwrap_or(Value::Null),
            "kind": before.try_get::<String, _>("kind").unwrap_or_default(),
            "verificationState": before.try_get::<String, _>("verification_state").unwrap_or_default(),
            "riskClass": before.try_get::<String, _>("risk_class").unwrap_or_default(),
        }),
        json!({
            "code": row.try_get::<String, _>("code").unwrap_or_default(),
            "name": row.try_get::<String, _>("name").unwrap_or_default(),
            "operator": row.try_get::<String, _>("operator").unwrap_or_default(),
            "country": row.try_get::<String, _>("country").unwrap_or_default(),
            "aliases": row.try_get::<Value, _>("aliases").unwrap_or(Value::Null),
            "kind": row.try_get::<String, _>("kind").unwrap_or_default(),
            "verificationState": row.try_get::<String, _>("verification_state").unwrap_or_default(),
            "riskClass": row.try_get::<String, _>("risk_class").unwrap_or_default(),
            "reason": body.get("reason").and_then(Value::as_str),
            "checklist": checklist_from_body(&body, "checklist"),
        }),
    )
    .await?;
    tx.commit().await.map_err(db)?;
    Ok(common::json_ok(&json!({
        "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "name": row.try_get::<String, _>("name").map_err(|_| ApiError::server_error())?,
    })))
}

async fn create_gateway_version_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let gateway_id = uuid_param(request, 1)?;
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["changeNote", "snapshot"], &[])?;
    let change_note = opt_str(map, "changeNote", 0, 1000)?;
    let snapshot = match map.get("snapshot") {
        None => Value::Object(Map::new()),
        Some(value) => {
            let record = value.as_object().ok_or_else(|| {
                invalid(
                    &["snapshot"],
                    "invalid_type",
                    "Invalid input: expected object",
                )
            })?;
            if record.keys().any(|key| js_len(key) > 64) {
                return Err(invalid(
                    &["snapshot"],
                    "too_big",
                    "A record key is too long",
                ));
            }
            value.clone()
        }
    };
    require_row(
        &state.pools.main,
        "gateways",
        gateway_id,
        "GATEWAY_NOT_FOUND",
        "The gateway does not exist",
    )
    .await?;
    let actor = AuditActor::from_request(principal, request)?;
    let latest: Option<i32> = sqlx::query_scalar(
        "SELECT version_number FROM gateway_versions WHERE gateway_id = $1
          ORDER BY version_number DESC LIMIT 1",
    )
    .bind(gateway_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?;
    let next_version = latest.unwrap_or(0) + 1;
    let hash_input = json!({
        "gatewayId": gateway_id.to_string(),
        "versionNumber": next_version,
        "snapshot": js_object(&snapshot),
    });
    let content_hash = pg_crypto::sha256_hex(js_object(&hash_input).to_string().as_bytes());
    let id = pg_types::new_v7();
    let row = sqlx::query(
        "INSERT INTO gateway_versions (id, created_at, updated_at, gateway_id, version_number,
                                       snapshot_ciphertext, content_hash, state, created_by,
                                       change_note)
         VALUES ($1, now(), now(), $2, $3, $4, $5, 'DRAFT', $6, $7)
         RETURNING id, version_number, state::text AS state",
    )
    .bind(id)
    .bind(gateway_id)
    .bind(next_version)
    .bind(js_object(&snapshot).to_string())
    .bind(content_hash)
    .bind(actor.id)
    .bind(change_note.as_deref())
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    Ok(common::json_response(
        StatusCode::CREATED,
        &json!({
            "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
            "versionNumber": row.try_get::<i32, _>("version_number").map_err(|_| ApiError::server_error())?,
            "state": row.try_get::<String, _>("state").map_err(|_| ApiError::server_error())?,
        }),
    ))
}

// ---------------------------------------------------------------------------
// Gateway version clone
// ---------------------------------------------------------------------------

async fn clone_gateway_version_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let source_id = uuid_param(request, 1)?;
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["changelog"], &[])?;
    let changelog = opt_str(map, "changelog", 0, 1000)?;
    let actor = AuditActor::from_request(principal, request)?;
    let source = sqlx::query(
        "SELECT gateway_id, version_number, rollback_version_id
           FROM gateway_versions WHERE id = $1",
    )
    .bind(source_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?
    .ok_or_else(|| {
        not_found(
            "GATEWAY_VERSION_NOT_FOUND",
            "The gateway version does not exist",
        )
    })?;
    let gateway_id: Uuid = source
        .try_get("gateway_id")
        .map_err(|_| ApiError::server_error())?;
    let source_number: i32 = source
        .try_get("version_number")
        .map_err(|_| ApiError::server_error())?;
    let source_rollback: Option<Uuid> = source
        .try_get("rollback_version_id")
        .map_err(|_| ApiError::server_error())?;
    let latest: Option<i32> = sqlx::query_scalar(
        "SELECT version_number FROM gateway_versions WHERE gateway_id = $1
          ORDER BY version_number DESC LIMIT 1",
    )
    .bind(gateway_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?;
    let next_version = latest.unwrap_or(0) + 1;
    let now = Utc::now();
    let snapshot = json!({
        "clonedFromVersionId": source_id.to_string(),
        "clonedFromVersionNumber": source_number,
        "clonedAt": iso(now),
    });
    let random = Uuid::new_v4().simple().to_string();
    let content_hash =
        pg_crypto::sha256_hex(format!("{source_id}:{next_version}:{random}").as_bytes());
    let change_note = changelog.unwrap_or_else(|| format!("Cloned from v{source_number}"));
    let rollback_version_id = source_rollback.unwrap_or(source_id);

    let mut tx = state.pools.main.begin().await.map_err(db)?;
    let new_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO gateway_versions (id, created_at, updated_at, gateway_id, version_number,
                                       snapshot_ciphertext, content_hash, state, created_by,
                                       change_note, rollback_version_id)
         VALUES ($1, now(), now(), $2, $3, $4, $5, 'DRAFT', $6, $7, $8)",
    )
    .bind(new_id)
    .bind(gateway_id)
    .bind(next_version)
    .bind(snapshot.to_string())
    .bind(content_hash)
    .bind(actor.id)
    .bind(change_note.as_str())
    .bind(rollback_version_id)
    .execute(&mut *tx)
    .await
    .map_err(db)?;

    sqlx::query(
        "INSERT INTO gateway_environments (id, created_at, updated_at, gateway_version_id, env,
                                           base_urls, allowed_hosts, inbound_ip_allowlist,
                                           outbound_egress_ips, enabled)
         SELECT gen_random_uuid(), now(), now(), $1, env, base_urls, allowed_hosts,
                inbound_ip_allowlist, outbound_egress_ips, enabled
           FROM gateway_environments WHERE gateway_version_id = $2",
    )
    .bind(new_id)
    .bind(source_id)
    .execute(&mut *tx)
    .await
    .map_err(db)?;

    sqlx::query(
        "INSERT INTO gateway_auth (id, created_at, updated_at, gateway_version_id, env, method,
                                   auth_apply, refresh_config_json)
         SELECT gen_random_uuid(), now(), now(), $1, env, method, auth_apply, refresh_config_json
           FROM gateway_auth WHERE gateway_version_id = $2",
    )
    .bind(new_id)
    .bind(source_id)
    .execute(&mut *tx)
    .await
    .map_err(db)?;

    sqlx::query(
        "INSERT INTO gateway_settings (id, created_at, updated_at, gateway_version_id, amount_scale,
                                       amount_precision, amount_rounding, amount_format,
                                       reference_format, session_ttl_seconds, otp_ttl_seconds,
                                       otp_resend_cooldown_seconds, otp_resend_max_attempts,
                                       max_otp_attempts, supports_status_check,
                                       status_check_min_age_seconds, supports_idempotency_key,
                                       supports_cancel, rate_limit_per_second, concurrency_cap,
                                       timeout_ms, max_response_bytes, gateway_timezone)
         SELECT gen_random_uuid(), now(), now(), $1, amount_scale, amount_precision, amount_rounding,
                amount_format, reference_format, session_ttl_seconds, otp_ttl_seconds,
                otp_resend_cooldown_seconds, otp_resend_max_attempts, max_otp_attempts,
                supports_status_check, status_check_min_age_seconds, supports_idempotency_key,
                supports_cancel, rate_limit_per_second, concurrency_cap, timeout_ms,
                max_response_bytes, gateway_timezone
           FROM gateway_settings WHERE gateway_version_id = $2",
    )
    .bind(new_id)
    .bind(source_id)
    .execute(&mut *tx)
    .await
    .map_err(db)?;

    // Crypto profiles are copied one by one because a step parameter and a
    // confirmation channel reference the old profile id by UUID.
    let profiles = sqlx::query(
        "SELECT id, name, purpose::text AS purpose, algorithm::text AS algorithm,
                secret_key_ref, secret_key_encoding::text AS secret_key_encoding,
                canonicalization_mode::text AS canonicalization_mode, template_string,
                included_fields, excluded_fields, output_encoding::text AS output_encoding,
                tolerance_seconds
           FROM crypto_profiles WHERE gateway_version_id = $1 ORDER BY created_at, id",
    )
    .bind(source_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db)?;
    let mut profile_ids: std::collections::HashMap<Uuid, Uuid> = std::collections::HashMap::new();
    for profile in &profiles {
        let old_id: Uuid = profile
            .try_get("id")
            .map_err(|_| ApiError::server_error())?;
        let new_profile_id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO crypto_profiles (id, created_at, updated_at, gateway_version_id, name,
                                          purpose, algorithm, secret_key_ref, secret_key_encoding,
                                          canonicalization_mode, template_string, included_fields,
                                          excluded_fields, output_encoding, tolerance_seconds)
             VALUES ($1, now(), now(), $2, $3, $4::\"CryptoPurpose\", $5::\"CryptoAlgorithm\",
                     $6, $7::\"SecretKeyEncoding\", $8::\"CanonicalizationMode\", $9, $10, $11,
                     $12::\"OutputEncoding\", $13)",
        )
        .bind(new_profile_id)
        .bind(new_id)
        .bind(
            profile
                .try_get::<String, _>("name")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            profile
                .try_get::<String, _>("purpose")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            profile
                .try_get::<String, _>("algorithm")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            profile
                .try_get::<Option<String>, _>("secret_key_ref")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            profile
                .try_get::<String, _>("secret_key_encoding")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            profile
                .try_get::<String, _>("canonicalization_mode")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            profile
                .try_get::<Option<String>, _>("template_string")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            profile
                .try_get::<Value, _>("included_fields")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            profile
                .try_get::<Value, _>("excluded_fields")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            profile
                .try_get::<String, _>("output_encoding")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            profile
                .try_get::<i32, _>("tolerance_seconds")
                .map_err(|_| ApiError::server_error())?,
        )
        .execute(&mut *tx)
        .await
        .map_err(db)?;
        profile_ids.insert(old_id, new_profile_id);
    }

    let flows = sqlx::query(
        "SELECT id, rail_id, sub_mode, phase::text AS phase
           FROM flows WHERE gateway_version_id = $1 ORDER BY created_at, id",
    )
    .bind(source_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db)?;
    for flow in &flows {
        let old_flow_id: Uuid = flow.try_get("id").map_err(|_| ApiError::server_error())?;
        let new_flow_id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO flows (id, created_at, updated_at, gateway_version_id, rail_id, sub_mode, phase)
             VALUES ($1, now(), now(), $2, $3, $4, $5::\"FlowPhase\")",
        )
        .bind(new_flow_id)
        .bind(new_id)
        .bind(flow.try_get::<Option<Uuid>, _>("rail_id").map_err(|_| ApiError::server_error())?)
        .bind(flow.try_get::<Option<String>, _>("sub_mode").map_err(|_| ApiError::server_error())?)
        .bind(flow.try_get::<String, _>("phase").map_err(|_| ApiError::server_error())?)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
        let steps = sqlx::query(
            "SELECT id, order_index, type::text AS type, method, url_template,
                    content_type::text AS content_type, xml_template, timeout_ms, success_check,
                    side_effect::text AS side_effect, retry_policy::text AS retry_policy,
                    idempotency_config, point_of_no_return
               FROM flow_steps WHERE flow_id = $1 ORDER BY order_index",
        )
        .bind(old_flow_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db)?;
        for step in &steps {
            let old_step_id: Uuid = step.try_get("id").map_err(|_| ApiError::server_error())?;
            let new_step_id = pg_types::new_v7();
            sqlx::query(
                "INSERT INTO flow_steps (id, created_at, updated_at, flow_id, order_index, type,
                                         method, url_template, content_type, xml_template,
                                         timeout_ms, success_check, side_effect, retry_policy,
                                         idempotency_config, point_of_no_return)
                 VALUES ($1, now(), now(), $2, $3, $4::\"FlowStepType\", $5, $6,
                         $7::\"ContentType\", $8, $9, $10, $11::\"SideEffect\",
                         $12::\"RetryPolicy\", $13, $14)",
            )
            .bind(new_step_id)
            .bind(new_flow_id)
            .bind(
                step.try_get::<i32, _>("order_index")
                    .map_err(|_| ApiError::server_error())?,
            )
            .bind(
                step.try_get::<String, _>("type")
                    .map_err(|_| ApiError::server_error())?,
            )
            .bind(
                step.try_get::<Option<String>, _>("method")
                    .map_err(|_| ApiError::server_error())?,
            )
            .bind(
                step.try_get::<Option<String>, _>("url_template")
                    .map_err(|_| ApiError::server_error())?,
            )
            .bind(
                step.try_get::<Option<String>, _>("content_type")
                    .map_err(|_| ApiError::server_error())?,
            )
            .bind(
                step.try_get::<Option<String>, _>("xml_template")
                    .map_err(|_| ApiError::server_error())?,
            )
            .bind(
                step.try_get::<Option<i32>, _>("timeout_ms")
                    .map_err(|_| ApiError::server_error())?,
            )
            .bind(
                step.try_get::<Option<Value>, _>("success_check")
                    .map_err(|_| ApiError::server_error())?,
            )
            .bind(
                step.try_get::<String, _>("side_effect")
                    .map_err(|_| ApiError::server_error())?,
            )
            .bind(
                step.try_get::<String, _>("retry_policy")
                    .map_err(|_| ApiError::server_error())?,
            )
            .bind(
                step.try_get::<Value, _>("idempotency_config")
                    .map_err(|_| ApiError::server_error())?,
            )
            .bind(
                step.try_get::<bool, _>("point_of_no_return")
                    .map_err(|_| ApiError::server_error())?,
            )
            .execute(&mut *tx)
            .await
            .map_err(db)?;

            let parameters = sqlx::query(
                "SELECT place::text AS place, key, source::text AS source, selector,
                        constant_value, crypto_profile_id, transforms
                   FROM step_parameters WHERE step_id = $1 ORDER BY created_at, id",
            )
            .bind(old_step_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(db)?;
            for parameter in &parameters {
                let old_profile: Option<Uuid> = parameter
                    .try_get("crypto_profile_id")
                    .map_err(|_| ApiError::server_error())?;
                let new_profile = old_profile.and_then(|id| profile_ids.get(&id).copied());
                sqlx::query(
                    "INSERT INTO step_parameters (id, created_at, updated_at, step_id, place, key,
                                                  source, selector, constant_value, crypto_profile_id,
                                                  transforms)
                     VALUES ($1, now(), now(), $2, $3::\"StepParameterPlace\", $4,
                             $5::\"StepParameterSource\", $6, $7, $8, $9)",
                )
                .bind(pg_types::new_v7())
                .bind(new_step_id)
                .bind(parameter.try_get::<String, _>("place").map_err(|_| ApiError::server_error())?)
                .bind(parameter.try_get::<String, _>("key").map_err(|_| ApiError::server_error())?)
                .bind(parameter.try_get::<String, _>("source").map_err(|_| ApiError::server_error())?)
                .bind(parameter.try_get::<Option<String>, _>("selector").map_err(|_| ApiError::server_error())?)
                .bind(parameter.try_get::<Option<String>, _>("constant_value").map_err(|_| ApiError::server_error())?)
                .bind(new_profile)
                .bind(parameter.try_get::<Value, _>("transforms").map_err(|_| ApiError::server_error())?)
                .execute(&mut *tx)
                .await
                .map_err(db)?;
            }
            let outputs = sqlx::query(
                "SELECT name, selector, transforms, store_as::text AS store_as, required
                   FROM step_outputs WHERE step_id = $1 ORDER BY created_at, id",
            )
            .bind(old_step_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(db)?;
            for output in &outputs {
                sqlx::query(
                    "INSERT INTO step_outputs (id, created_at, updated_at, step_id, name, selector,
                                               transforms, store_as, required)
                     VALUES ($1, now(), now(), $2, $3, $4, $5, $6::\"StepOutputStoreAs\", $7)",
                )
                .bind(pg_types::new_v7())
                .bind(new_step_id)
                .bind(
                    output
                        .try_get::<String, _>("name")
                        .map_err(|_| ApiError::server_error())?,
                )
                .bind(
                    output
                        .try_get::<Option<String>, _>("selector")
                        .map_err(|_| ApiError::server_error())?,
                )
                .bind(
                    output
                        .try_get::<Value, _>("transforms")
                        .map_err(|_| ApiError::server_error())?,
                )
                .bind(
                    output
                        .try_get::<String, _>("store_as")
                        .map_err(|_| ApiError::server_error())?,
                )
                .bind(
                    output
                        .try_get::<bool, _>("required")
                        .map_err(|_| ApiError::server_error())?,
                )
                .execute(&mut *tx)
                .await
                .map_err(db)?;
            }
        }
    }

    sqlx::query(
        "INSERT INTO status_rules (id, created_at, updated_at, gateway_version_id, phase,
                                   order_index, selector, op, value_json, canonical_status,
                                   canonical_substatus, canonical_error)
         SELECT gen_random_uuid(), now(), now(), $1, phase, order_index, selector, op, value_json,
                canonical_status, canonical_substatus, canonical_error
           FROM status_rules WHERE gateway_version_id = $2",
    )
    .bind(new_id)
    .bind(source_id)
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    sqlx::query(
        "INSERT INTO error_maps (id, created_at, updated_at, gateway_version_id, gateway_code,
                                 canonical_error, classification, retryable, counts_toward_lockout,
                                 counts_toward_breaker, customer_message_ar, customer_message_en,
                                 operator_hint)
         SELECT gen_random_uuid(), now(), now(), $1, gateway_code, canonical_error, classification,
                retryable, counts_toward_lockout, counts_toward_breaker, customer_message_ar,
                customer_message_en, operator_hint
           FROM error_maps WHERE gateway_version_id = $2",
    )
    .bind(new_id)
    .bind(source_id)
    .execute(&mut *tx)
    .await
    .map_err(db)?;

    let channels = sqlx::query(
        "SELECT route_id, type::text AS type, crypto_profile_id, verify_method::text AS verify_method,
                signature_header, timestamp_selector, timestamp_tolerance_sec, ip_allowlist,
                body_format::text AS body_format, correlation_selector, dedupe_key_selector,
                event_map, must_inquire, ack_status, ack_body_template
           FROM confirmation_channels WHERE gateway_version_id = $1 ORDER BY created_at, id",
    )
    .bind(source_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db)?;
    for channel in &channels {
        let old_profile: Option<Uuid> = channel
            .try_get("crypto_profile_id")
            .map_err(|_| ApiError::server_error())?;
        let new_profile = old_profile.and_then(|id| profile_ids.get(&id).copied());
        sqlx::query(
            "INSERT INTO confirmation_channels (id, created_at, updated_at, gateway_version_id,
                                                route_id, type, path_token, crypto_profile_id,
                                                verify_method, signature_header,
                                                timestamp_selector, timestamp_tolerance_sec,
                                                ip_allowlist, body_format, correlation_selector,
                                                dedupe_key_selector, event_map, must_inquire,
                                                ack_status, ack_body_template)
             VALUES ($1, now(), now(), $2, $3, $4::\"ConfirmationChannelType\", $5, $6,
                     $7::\"VerifyMethod\", $8, $9, $10, $11, $12::\"BodyFormat\", $13, $14,
                     $15, $16, $17, $18)",
        )
        .bind(pg_types::new_v7())
        .bind(new_id)
        .bind(
            channel
                .try_get::<Option<Uuid>, _>("route_id")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            channel
                .try_get::<String, _>("type")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(Uuid::new_v4().simple().to_string())
        .bind(new_profile)
        .bind(
            channel
                .try_get::<String, _>("verify_method")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            channel
                .try_get::<Option<String>, _>("signature_header")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            channel
                .try_get::<Option<String>, _>("timestamp_selector")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            channel
                .try_get::<i32, _>("timestamp_tolerance_sec")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            channel
                .try_get::<Option<Value>, _>("ip_allowlist")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            channel
                .try_get::<String, _>("body_format")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            channel
                .try_get::<Option<String>, _>("correlation_selector")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            channel
                .try_get::<Option<String>, _>("dedupe_key_selector")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            channel
                .try_get::<Value, _>("event_map")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            channel
                .try_get::<bool, _>("must_inquire")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            channel
                .try_get::<i32, _>("ack_status")
                .map_err(|_| ApiError::server_error())?,
        )
        .bind(
            channel
                .try_get::<Option<String>, _>("ack_body_template")
                .map_err(|_| ApiError::server_error())?,
        )
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    }

    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "GATEWAY_VERSION_CLONED",
        "GATEWAY_VERSION",
        &new_id.to_string(),
        json!({
            "sourceVersionId": source_id.to_string(),
            "sourceVersionNumber": source_number,
        }),
        json!({ "versionNumber": next_version, "state": "DRAFT" }),
    )
    .await?;
    tx.commit().await.map_err(db)?;

    Ok(common::json_response(
        StatusCode::CREATED,
        &json!({
            "id": new_id.to_string(),
            "gatewayId": gateway_id.to_string(),
            "versionNumber": next_version,
            "state": "DRAFT",
            "clonedFromVersionId": source_id.to_string(),
        }),
    ))
}

/// `assertGatewayVersionGoLive`: the persisted evidence must pass all twelve gates.
///
/// The caller owns the transaction so the gate decision and the go-live state
/// change commit together (design §14).
async fn assert_go_live(
    connection: &mut PgConnection,
    version_id: Uuid,
    checker_user_id: &str,
) -> Result<Value, ApiError> {
    let version = sqlx::query(
        "SELECT id, created_by, rollback_version_id, approval_request_id
           FROM gateway_versions WHERE id = $1",
    )
    .bind(version_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(db)?
    .ok_or_else(|| {
        not_found(
            "GATEWAY_VERSION_NOT_FOUND",
            "The gateway version does not exist",
        )
    })?;
    let created_by: Uuid = version
        .try_get("created_by")
        .map_err(|_| ApiError::server_error())?;
    let version_rollback: Option<Uuid> = version
        .try_get("rollback_version_id")
        .map_err(|_| ApiError::server_error())?;
    let approval_id: Option<Uuid> = version
        .try_get("approval_request_id")
        .map_err(|_| ApiError::server_error())?;
    let approval_checker: Option<Uuid> = if let Some(approval_id) = approval_id {
        let row: Option<Option<Uuid>> =
            sqlx::query_scalar("SELECT checker_user_id FROM approval_requests WHERE id = $1")
                .bind(approval_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(db)?;
        row.flatten()
    } else {
        None
    };
    let evidence_row = sqlx::query(
        "SELECT evidence_json FROM gateway_version_evidence WHERE gateway_version_id = $1",
    )
    .bind(version_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(db)?;
    let Some(evidence_row) = evidence_row else {
        return Err(conflict(
            "GO_LIVE_EVIDENCE_MISSING",
            "The go-live evidence of the gateway version was never collected",
        )
        .with_details(json!({ "failedGateIds": ["SANDBOX_SCENARIO_SUITE"] })));
    };
    let evidence_value: Value = evidence_row
        .try_get("evidence_json")
        .map_err(|_| ApiError::server_error())?;
    let evidence: GoLiveEvidence = serde_json::from_value(evidence_value).unwrap_or_default();
    let checker = if checker_user_id.is_empty() {
        approval_checker
            .map(|id| id.to_string())
            .unwrap_or_default()
    } else {
        checker_user_id.to_owned()
    };
    let report = validate_go_live(
        &evidence,
        &created_by.to_string(),
        &checker,
        version_rollback,
    );
    if !report.passed {
        return Err(conflict(
            "GO_LIVE_GATES_FAILED",
            format!(
                "The gateway version does not pass the go-live gates: {}",
                report.failed_gate_ids.join(", ")
            ),
        )
        .with_details(json!({
            "failedGateIds": report.failed_gate_ids,
            "gates": report.gates,
        })));
    }
    Ok(serde_json::to_value(&report).unwrap_or(Value::Null))
}

// ---------------------------------------------------------------------------
// Gateway rollback
// ---------------------------------------------------------------------------

async fn rollback_gateway_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let gateway_id = uuid_param(request, 1)?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["versionId", "reason", "checklist"], &[])?;
    let version_text = req_str(map, "versionId", 1, 64)?;
    let reason = opt_str(map, "reason", 3, 500)?;
    let checklist = parse_checklist(
        map,
        &[
            "TARGET_VERSION_VERIFIED",
            "GATES_VERIFIED",
            "IMPACT_REVIEWED",
            "ROLLBACK_AUTHORITY_CONFIRMED",
        ],
    )?;
    let target_id = Uuid::parse_str(&version_text).map_err(|_| {
        not_found(
            "GATEWAY_VERSION_NOT_FOUND",
            "The gateway version does not exist",
        )
    })?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut tx = state.pools.main.begin().await.map_err(db)?;
    let target = sqlx::query(
        "SELECT id, state::text AS state FROM gateway_versions WHERE id = $1 AND gateway_id = $2",
    )
    .bind(target_id)
    .bind(gateway_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db)?
    .ok_or_else(|| {
        not_found(
            "GATEWAY_VERSION_NOT_FOUND",
            "The gateway version does not exist",
        )
    })?;
    let target_state: String = target
        .try_get("state")
        .map_err(|_| ApiError::server_error())?;
    if !rollback_state_eligible(&target_state) {
        return Err(conflict(
            "GATEWAY_VERSION_NOT_ROLLBACKABLE",
            format!(
                "The gateway version cannot be rolled back to because it has never been live (state '{target_state}')"
            ),
        )
        .with_details(json!({ "versionId": target_id.to_string(), "state": target_state })));
    }
    let gateway_status: String =
        sqlx::query_scalar("SELECT status::text FROM gateways WHERE id = $1 FOR UPDATE")
            .bind(gateway_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
    if matches!(gateway_status.as_str(), "SUSPENDED" | "RETIRED") {
        return Err(conflict(
            "GATEWAY_NOT_ACTIVE",
            format!(
                "The gateway is {gateway_status} and cannot be rolled back until it is resumed"
            ),
        ));
    }
    let checker_id = actor.id.to_string();
    assert_go_live(&mut tx, target_id, &checker_id).await?;
    sqlx::query(
        "UPDATE gateway_versions SET state = 'ROLLED_BACK', updated_at = now()
          WHERE gateway_id = $1 AND state = 'LIVE'",
    )
    .bind(gateway_id)
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    sqlx::query("UPDATE gateway_versions SET state = 'LIVE', updated_at = now() WHERE id = $1")
        .bind(target_id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    let gateway = sqlx::query(
        "UPDATE gateways SET active_version_id = $2, status = 'LIVE', updated_at = now()
          WHERE id = $1 RETURNING id, active_version_id",
    )
    .bind(gateway_id)
    .bind(target_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    if gateway_status != "LIVE" {
        sqlx::query(
            "INSERT INTO gateway_status_events
               (id, created_at, gateway_id, from_status, to_status, action, reason, actor_user_id)
             VALUES ($1, now(), $2, $3::\"GatewayStatus\", 'LIVE'::\"GatewayStatus\",
                     'ROLLBACK', $4, $5)",
        )
        .bind(pg_types::new_v7())
        .bind(gateway_id)
        .bind(&gateway_status)
        .bind(
            reason
                .clone()
                .unwrap_or_else(|| "Gateway rolled back".to_owned()),
        )
        .bind(actor.id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    }
    tx.commit().await.map_err(db)?;
    crate::routes::checkout::visible_rails::invalidate_metadata_cache();

    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    write_audit_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        "GATEWAY_VERSION_ROLLED_BACK",
        "GATEWAY",
        &gateway_id.to_string(),
        json!({}),
        json!({
            "targetVersionId": target_id.to_string(),
            "reason": reason,
            "checklist": checklist,
        }),
    )
    .await?;
    Ok(common::json_ok(&json!({
        "id": gateway.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "activeVersionId": gateway
            .try_get::<Option<Uuid>, _>("active_version_id")
            .map_err(|_| ApiError::server_error())?
            .map(|id| id.to_string()),
    })))
}

// ---------------------------------------------------------------------------
// Gateway version sub-resources
// ---------------------------------------------------------------------------

/// A strict checklist of one of the route's closed enums.
fn parse_checklist(map: &Map<String, Value>, allowed: &[&str]) -> Result<Vec<String>, ApiError> {
    let Some(value) = map.get("checklist") else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(invalid(
            &["checklist"],
            "invalid_type",
            "Invalid input: expected array",
        ));
    };
    if items.len() > 10 {
        return Err(invalid(
            &["checklist"],
            "too_big",
            "Array must contain fewer items",
        ));
    }
    let mut result = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let index_text = index.to_string();
        let Some(text) = item.as_str() else {
            return Err(invalid(
                &["checklist", index_text.as_str()],
                "invalid_type",
                "Invalid input: expected string",
            ));
        };
        if !allowed.contains(&text) {
            return Err(invalid(
                &["checklist", index_text.as_str()],
                "invalid_value",
                "Invalid option",
            ));
        }
        result.push(text.to_owned());
    }
    Ok(result)
}

/// The TS `z.array(z.string().max(64)).max(10).optional()` checklist that the handler filters.
fn raw_checklist(map: &Map<String, Value>) -> Result<Vec<String>, ApiError> {
    match map.get("checklist") {
        None => Ok(Vec::new()),
        Some(_) => req_string_list(map, "checklist", 64, 10),
    }
}

fn filtered(checklist: Vec<String>, allowed: &[&str]) -> Vec<String> {
    checklist
        .into_iter()
        .filter(|entry| allowed.contains(&entry.as_str()))
        .collect()
}

fn string_array_value(items: &[String]) -> Value {
    Value::Array(
        items
            .iter()
            .map(|item| Value::String(item.clone()))
            .collect(),
    )
}

async fn put_environment_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let vid = uuid_param(request, 1)?;
    require_editable_version(&state.pools.main, vid).await?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(
        map,
        &[
            "env",
            "baseUrls",
            "allowedHosts",
            "inboundIpAllowlist",
            "outboundEgressIps",
            "enabled",
        ],
        &[],
    )?;
    let env = req_enum(map, "env", &["SANDBOX", "LIVE"])?;
    if env != state.config.execution_plane.as_str() {
        return Err(ApiError::new(
            400,
            "PROVIDER_ENVIRONMENT_MISMATCH",
            format!(
                "Gateway environment '{}' does not match this core's execution plane '{}'",
                env,
                state.config.execution_plane.as_str()
            ),
        ));
    }
    let base_urls = req_record(map, "baseUrls", 40)?;
    for (key, value) in &base_urls {
        let Some(text) = value.as_str() else {
            return Err(invalid(
                &["baseUrls", key],
                "invalid_type",
                "Invalid input: expected string",
            ));
        };
        if js_len(text) > 500 {
            return Err(invalid(
                &["baseUrls", key],
                "too_big",
                "String must contain at most 500 characters",
            ));
        }
    }
    let allowed_hosts = req_string_list(map, "allowedHosts", 200, 20)?;
    let inbound = string_list_or_empty(map, "inboundIpAllowlist", 64, 50)?;
    let outbound = string_list_or_empty(map, "outboundEgressIps", 64, 50)?;
    let enabled = req_bool(map, "enabled", true)?;
    let row = sqlx::query(
        "INSERT INTO gateway_environments (id, created_at, updated_at, gateway_version_id, env,
                                           base_urls, allowed_hosts, inbound_ip_allowlist,
                                           outbound_egress_ips, enabled)
         VALUES ($1, now(), now(), $2, $3::\"GatewayEnvironmentType\", $4, $5, $6, $7, $8)
         ON CONFLICT (gateway_version_id, env) DO UPDATE SET
             base_urls = EXCLUDED.base_urls,
             allowed_hosts = EXCLUDED.allowed_hosts,
             inbound_ip_allowlist = EXCLUDED.inbound_ip_allowlist,
             outbound_egress_ips = EXCLUDED.outbound_egress_ips,
             enabled = EXCLUDED.enabled,
             updated_at = now()
         RETURNING id, env::text AS env",
    )
    .bind(pg_types::new_v7())
    .bind(vid)
    .bind(env.as_str())
    .bind(Value::Object(base_urls))
    .bind(string_array_value(&allowed_hosts))
    .bind(string_array_value(&inbound))
    .bind(string_array_value(&outbound))
    .bind(enabled)
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    Ok(common::json_ok(&json!({
        "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "env": row.try_get::<String, _>("env").map_err(|_| ApiError::server_error())?,
    })))
}

async fn put_auth_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let vid = uuid_param(request, 1)?;
    require_editable_version(&state.pools.main, vid).await?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(
        map,
        &["env", "method", "authApply", "refreshConfigJson"],
        &[],
    )?;
    let env = req_enum(map, "env", &["SANDBOX", "LIVE"])?;
    if env != state.config.execution_plane.as_str() {
        return Err(ApiError::new(
            400,
            "PROVIDER_ENVIRONMENT_MISMATCH",
            format!(
                "Gateway auth environment '{}' does not match this core's execution plane '{}'",
                env,
                state.config.execution_plane.as_str()
            ),
        ));
    }
    let method = req_enum(
        map,
        "method",
        &[
            "NONE",
            "API_KEY",
            "PERMANENT_TOKEN",
            "TOKEN_ENDPOINT",
            "REFRESH_TOKEN",
            "USERNAME_PASSWORD",
            "BASIC",
            "REQUEST_SIGNATURE",
            "OAUTH2_CLIENT_CREDENTIALS",
            "MUTUAL_TLS",
        ],
    )?;
    let auth_apply = req_enum(map, "authApply", &["HEADER", "QUERY", "BODY"])?;
    let incoming = opt_record(map, "refreshConfigJson", 64)?;
    // Merge with the stored document so fields the UI does not display (or a partial API
    // update) are never dropped.
    let existing_raw: Option<Value> = sqlx::query_scalar(
        "SELECT refresh_config_json FROM gateway_auth
          WHERE gateway_version_id = $1 AND env = $2",
    )
    .bind(vid)
    .bind(env.as_str())
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?;
    let mut merged = existing_raw
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    if let Some(record) = incoming {
        for (key, value) in record {
            merged.insert(key, value);
        }
    }
    canonicalize_auth_config(&mut merged, method.as_str());
    let refresh = Some(Value::Object(merged));
    let row = sqlx::query(
        "INSERT INTO gateway_auth (id, created_at, updated_at, gateway_version_id, env, method,
                                   auth_apply, refresh_config_json)
         VALUES ($1, now(), now(), $2, $3, $4::\"AuthMethod\", $5::\"AuthApply\", $6)
         ON CONFLICT (gateway_version_id, env) DO UPDATE SET
             method = EXCLUDED.method,
             auth_apply = EXCLUDED.auth_apply,
             refresh_config_json = EXCLUDED.refresh_config_json,
             updated_at = now()
         RETURNING id, method::text AS method",
    )
    .bind(pg_types::new_v7())
    .bind(vid)
    .bind(env.as_str())
    .bind(method.as_str())
    .bind(auth_apply.as_str())
    .bind(refresh)
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    Ok(common::json_ok(&json!({
        "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "method": row.try_get::<String, _>("method").map_err(|_| ApiError::server_error())?,
    })))
}

/// Keep the raw provider auth config lossless while maintaining both the snake_case keys
/// `pg-egress` reads (`header_name`, `token_endpoint`, `refresh_url`, `signature_header`, …) and
/// the camelCase aliases the admin wizard uses.
fn canonicalize_auth_config(map: &mut Map<String, Value>, method: &str) {
    let non_empty_string = |map: &Map<String, Value>, key: &str| {
        map.get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    for (snake, camel) in [
        ("header_name", "headerName"),
        ("query_name", "queryName"),
        ("body_name", "bodyName"),
        ("token_endpoint", "tokenEndpoint"),
        ("refresh_url", "refreshUrl"),
        ("refresh_period_ms", "refreshPeriodMs"),
        ("signature_header", "signatureHeader"),
        ("timestamp_header", "timestampHeader"),
        ("signature_algorithm", "signatureAlgorithm"),
    ] {
        if !map.contains_key(snake) {
            if let Some(value) = map.get(camel).cloned() {
                if !value.is_null() && value.as_str() != Some("") {
                    map.insert(snake.to_owned(), value);
                }
            }
        }
        if !map.contains_key(camel) {
            if let Some(value) = map.get(snake).cloned() {
                if !value.is_null() && value.as_str() != Some("") {
                    map.insert(camel.to_owned(), value);
                }
            }
        }
    }
    let token_source = non_empty_string(map, "tokenUrl")
        .or_else(|| non_empty_string(map, "tokenEndpoint"))
        .or_else(|| non_empty_string(map, "token_endpoint"))
        .or_else(|| non_empty_string(map, "refreshUrl"))
        .or_else(|| non_empty_string(map, "refresh_url"));
    if let Some(token) = token_source {
        map.entry("tokenUrl".to_owned())
            .or_insert_with(|| Value::String(token.clone()));
        if matches!(
            method,
            "TOKEN_ENDPOINT" | "OAUTH2_CLIENT_CREDENTIALS" | "REFRESH_TOKEN"
        ) {
            map.entry("token_endpoint".to_owned())
                .or_insert_with(|| Value::String(token.clone()));
        }
        if matches!(method, "REFRESH_TOKEN" | "OAUTH2_CLIENT_CREDENTIALS") {
            map.entry("refresh_url".to_owned())
                .or_insert_with(|| Value::String(token));
        }
    }
}

json_handler!(create_gateway, create_gateway_inner);
json_handler!(patch_gateway, patch_gateway_inner);
json_handler!(create_gateway_version, create_gateway_version_inner);
json_handler!(clone_gateway_version, clone_gateway_version_inner);
json_handler!(rollback_gateway, rollback_gateway_inner);
json_handler!(put_environment, put_environment_inner);
json_handler!(put_auth, put_auth_inner);

async fn put_settings_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let vid = uuid_param(request, 1)?;
    require_editable_version(&state.pools.main, vid).await?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(
        map,
        &[
            "amountScale",
            "amountPrecision",
            "amountRounding",
            "amountFormat",
            "referenceFormat",
            "sessionTtlSeconds",
            "otpTtlSeconds",
            "otpResendCooldownSeconds",
            "otpResendMaxAttempts",
            "maxOtpAttempts",
            "supportsStatusCheck",
            "statusCheckMinAgeSeconds",
            "supportsIdempotencyKey",
            "supportsCancel",
            "rateLimitPerSecond",
            "concurrencyCap",
            "timeoutMs",
            "maxResponseBytes",
            "gatewayTimezone",
        ],
        &[],
    )?;
    let amount_scale = int_value(map, "amountScale", 1, 1000)?;
    if ![1, 100, 1000].contains(&amount_scale) {
        return Err(invalid(&["amountScale"], "invalid_value", "Invalid option"));
    }
    let amount_precision = int_value(map, "amountPrecision", 0, 3)?;
    if ![0, 2, 3].contains(&amount_precision) {
        return Err(invalid(
            &["amountPrecision"],
            "invalid_value",
            "Invalid option",
        ));
    }
    let amount_rounding = req_enum(map, "amountRounding", &["NONE", "NEAREST", "UP", "DOWN"])?;
    let amount_format = req_enum(
        map,
        "amountFormat",
        &["STRING_DECIMAL", "INTEGER_MINOR_UNITS", "NUMBER"],
    )?;
    let reference_format = req_record(map, "referenceFormat", 40)?;
    let session_ttl = int_value(map, "sessionTtlSeconds", 30, 86_400)?;
    let otp_ttl = int_value(map, "otpTtlSeconds", 30, 3_600)?;
    let resend_cooldown = int_value(map, "otpResendCooldownSeconds", 0, 3_600)?;
    let resend_max_attempts = int_or(map, "otpResendMaxAttempts", 1, 20, 3)?;
    let max_otp_attempts = int_or(map, "maxOtpAttempts", 1, 10, 3)?;
    let supports_status_check = req_bool(map, "supportsStatusCheck", false)?;
    let status_check_min_age = opt_int(map, "statusCheckMinAgeSeconds", 0, 86_400)?;
    let supports_idempotency_key = req_bool(map, "supportsIdempotencyKey", false)?;
    let supports_cancel = req_bool(map, "supportsCancel", false)?;
    let rate_limit = opt_int(map, "rateLimitPerSecond", 1, 1_000)?;
    let concurrency_cap = opt_int(map, "concurrencyCap", 1, 1_000)?;
    let timeout_ms = int_or(map, "timeoutMs", 1_000, 120_000, 15_000)?;
    let max_response_bytes = int_or(map, "maxResponseBytes", 1_024, 10_485_760, 2_097_152)?;
    let gateway_timezone = match map.get("gatewayTimezone") {
        None => "Africa/Tripoli".to_owned(),
        Some(_) => req_str(map, "gatewayTimezone", 0, 64)?,
    };
    let row = sqlx::query(
        "INSERT INTO gateway_settings (id, created_at, updated_at, gateway_version_id, amount_scale,
                                       amount_precision, amount_rounding, amount_format,
                                       reference_format, session_ttl_seconds, otp_ttl_seconds,
                                       otp_resend_cooldown_seconds, otp_resend_max_attempts,
                                       max_otp_attempts, supports_status_check,
                                       status_check_min_age_seconds, supports_idempotency_key,
                                       supports_cancel, rate_limit_per_second, concurrency_cap,
                                       timeout_ms, max_response_bytes, gateway_timezone)
         VALUES ($1, now(), now(), $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14,
                 $15, $16, $17, $18, $19, $20, $21)
         ON CONFLICT (gateway_version_id) DO UPDATE SET
             amount_scale = EXCLUDED.amount_scale,
             amount_precision = EXCLUDED.amount_precision,
             amount_rounding = EXCLUDED.amount_rounding,
             amount_format = EXCLUDED.amount_format,
             reference_format = EXCLUDED.reference_format,
             session_ttl_seconds = EXCLUDED.session_ttl_seconds,
             otp_ttl_seconds = EXCLUDED.otp_ttl_seconds,
             otp_resend_cooldown_seconds = EXCLUDED.otp_resend_cooldown_seconds,
             otp_resend_max_attempts = EXCLUDED.otp_resend_max_attempts,
             max_otp_attempts = EXCLUDED.max_otp_attempts,
             supports_status_check = EXCLUDED.supports_status_check,
             status_check_min_age_seconds = EXCLUDED.status_check_min_age_seconds,
             supports_idempotency_key = EXCLUDED.supports_idempotency_key,
             supports_cancel = EXCLUDED.supports_cancel,
             rate_limit_per_second = EXCLUDED.rate_limit_per_second,
             concurrency_cap = EXCLUDED.concurrency_cap,
             timeout_ms = EXCLUDED.timeout_ms,
             max_response_bytes = EXCLUDED.max_response_bytes,
             gateway_timezone = EXCLUDED.gateway_timezone,
             updated_at = now()
         RETURNING id, amount_scale",
    )
    .bind(pg_types::new_v7())
    .bind(vid)
    .bind(i32::try_from(amount_scale).unwrap_or(1))
    .bind(i32::try_from(amount_precision).unwrap_or(0))
    .bind(amount_rounding.as_str())
    .bind(amount_format.as_str())
    .bind(Value::Object(reference_format))
    .bind(i32::try_from(session_ttl).unwrap_or(30))
    .bind(i32::try_from(otp_ttl).unwrap_or(30))
    .bind(i32::try_from(resend_cooldown).unwrap_or(0))
    .bind(i32::try_from(resend_max_attempts).unwrap_or(3))
    .bind(i32::try_from(max_otp_attempts).unwrap_or(3))
    .bind(supports_status_check)
    .bind(status_check_min_age.map(|value| i32::try_from(value).unwrap_or(0)))
    .bind(supports_idempotency_key)
    .bind(supports_cancel)
    .bind(rate_limit.map(|value| i32::try_from(value).unwrap_or(1)))
    .bind(concurrency_cap.map(|value| i32::try_from(value).unwrap_or(1)))
    .bind(i32::try_from(timeout_ms).unwrap_or(15_000))
    .bind(i32::try_from(max_response_bytes).unwrap_or(2_097_152))
    .bind(gateway_timezone.as_str())
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    Ok(common::json_ok(&json!({
        "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "amountScale": row.try_get::<i32, _>("amount_scale").map_err(|_| ApiError::server_error())?,
        "otpResendMaxAttempts": resend_max_attempts,
    })))
}

json_handler!(put_settings, put_settings_inner);

async fn put_crypto_profiles_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let vid = uuid_param(request, 1)?;
    require_editable_version(&state.pools.main, vid).await?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["profiles"], &[])?;
    let profiles = req_object_array(map, "profiles", 20)?;
    if profiles.is_empty() {
        return Err(invalid(
            &["profiles"],
            "too_small",
            "Array must contain at least one item",
        ));
    }
    // Validate every profile before anything is written: an invalid value must never
    // partially update the version.
    let mut parsed = Vec::with_capacity(profiles.len());
    for profile in &profiles {
        let id = match opt_str(profile, "id", 1, 64)? {
            Some(raw) => Some(Uuid::parse_str(&raw).map_err(|_| {
                invalid(&["profiles", "id"], "invalid_format", "id must be a UUID")
            })?),
            None => None,
        };
        let tolerance_seconds = if profile.contains_key("toleranceSeconds") {
            int_or(profile, "toleranceSeconds", 0, 86_400, 300)?
        } else if profile.contains_key("tolerance_seconds") {
            int_or(profile, "tolerance_seconds", 0, 86_400, 300)?
        } else {
            300
        };
        parsed.push((
            id,
            json!({
                "name": req_str(profile, "name", 1, 64)?,
                "purpose": req_enum(profile, "purpose", &["OUTBOUND_SIGN", "INBOUND_VERIFY"])?,
                "algorithm": req_enum(profile, "algorithm", &["HMAC_SHA256", "HMAC_SHA512", "RSA_SHA256", "SHA256"])?,
                "secretKeyRef": opt_str(profile, "secretKeyRef", 0, 120)?,
                "secretKeyEncoding": opt_enum(profile, "secretKeyEncoding", &["UTF8", "HEX", "BASE64"])?.unwrap_or_else(|| "UTF8".to_owned()),
                "canonicalizationMode": req_enum(profile, "canonicalizationMode", &[
                    "SORTED_KEY_VALUE_AMP", "SORTED_VALUES_HASH", "TEMPLATE_STRING", "JSON_CANONICAL",
                    "RAW_BODY", "TIMESTAMP_DOT_RAW_BODY",
                ])?,
                "templateString": opt_str(profile, "templateString", 0, 1000)?,
                "includedFields": string_list_or_empty(profile, "includedFields", 64, 100)?,
                "excludedFields": string_list_or_empty(profile, "excludedFields", 64, 100)?,
                "outputEncoding": opt_enum(profile, "outputEncoding", &["HEX_LOWER", "HEX_UPPER", "BASE64"])?.unwrap_or_else(|| "HEX_LOWER".to_owned()),
                "toleranceSeconds": tolerance_seconds,
            }),
        ));
    }
    let existing_rows =
        sqlx::query("SELECT id, name FROM crypto_profiles WHERE gateway_version_id = $1")
            .bind(vid)
            .fetch_all(&state.pools.main)
            .await
            .map_err(db)?;
    let existing_ids: Vec<Uuid> = existing_rows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect();
    let mut used: Vec<Uuid> = Vec::new();
    let mut created = Vec::with_capacity(parsed.len());
    for (requested_id, profile) in &parsed {
        let id = match requested_id {
            Some(id) => {
                if !existing_ids.contains(id) {
                    return Err(invalid(
                        &["profiles", "id"],
                        "invalid_value",
                        "The crypto profile does not belong to this gateway version",
                    ));
                }
                *id
            }
            None => {
                let name = profile["name"].as_str().unwrap_or_default();
                existing_rows
                    .iter()
                    .find(|row| {
                        row.try_get::<String, _>("name")
                            .map(|existing| existing == name)
                            .unwrap_or(false)
                    })
                    .and_then(|row| row.try_get::<Uuid, _>("id").ok())
                    .unwrap_or_else(pg_types::new_v7)
            }
        };
        if existing_ids.contains(&id) {
            sqlx::query(
                "UPDATE crypto_profiles SET updated_at = now(), name = $3,
                        purpose = $4::\"CryptoPurpose\", algorithm = $5::\"CryptoAlgorithm\",
                        secret_key_ref = $6, secret_key_encoding = $7::\"SecretKeyEncoding\",
                        canonicalization_mode = $8::\"CanonicalizationMode\", template_string = $9,
                        included_fields = $10, excluded_fields = $11,
                        output_encoding = $12::\"OutputEncoding\", tolerance_seconds = $13
                  WHERE id = $1 AND gateway_version_id = $2",
            )
            .bind(id)
            .bind(vid)
            .bind(profile["name"].as_str().unwrap_or_default())
            .bind(profile["purpose"].as_str().unwrap_or_default())
            .bind(profile["algorithm"].as_str().unwrap_or_default())
            .bind(profile["secretKeyRef"].as_str())
            .bind(profile["secretKeyEncoding"].as_str().unwrap_or("UTF8"))
            .bind(profile["canonicalizationMode"].as_str().unwrap_or_default())
            .bind(profile["templateString"].as_str())
            .bind(profile["includedFields"].clone())
            .bind(profile["excludedFields"].clone())
            .bind(profile["outputEncoding"].as_str().unwrap_or("HEX_LOWER"))
            .bind(
                profile["toleranceSeconds"]
                    .as_i64()
                    .and_then(|value| i32::try_from(value).ok())
                    .unwrap_or(300),
            )
            .execute(&state.pools.main)
            .await
            .map_err(db)?;
        } else {
            sqlx::query(
                "INSERT INTO crypto_profiles (id, created_at, updated_at, gateway_version_id, name,
                                              purpose, algorithm, secret_key_ref, secret_key_encoding,
                                              canonicalization_mode, template_string, included_fields,
                                              excluded_fields, output_encoding, tolerance_seconds)
                 VALUES ($1, now(), now(), $2, $3, $4::\"CryptoPurpose\", $5::\"CryptoAlgorithm\",
                         $6, $7::\"SecretKeyEncoding\", $8::\"CanonicalizationMode\", $9, $10, $11,
                         $12::\"OutputEncoding\", $13)",
            )
            .bind(id)
            .bind(vid)
            .bind(profile["name"].as_str().unwrap_or_default())
            .bind(profile["purpose"].as_str().unwrap_or_default())
            .bind(profile["algorithm"].as_str().unwrap_or_default())
            .bind(profile["secretKeyRef"].as_str())
            .bind(profile["secretKeyEncoding"].as_str().unwrap_or("UTF8"))
            .bind(profile["canonicalizationMode"].as_str().unwrap_or_default())
            .bind(profile["templateString"].as_str())
            .bind(profile["includedFields"].clone())
            .bind(profile["excludedFields"].clone())
            .bind(profile["outputEncoding"].as_str().unwrap_or("HEX_LOWER"))
            .bind(
                profile["toleranceSeconds"]
                    .as_i64()
                    .and_then(|value| i32::try_from(value).ok())
                    .unwrap_or(300),
            )
            .execute(&state.pools.main)
            .await
            .map_err(db)?;
        }
        used.push(id);
        created.push(json!({
            "id": id.to_string(),
            "name": profile["name"].clone(),
        }));
    }
    for id in existing_ids {
        if !used.contains(&id) {
            sqlx::query("DELETE FROM crypto_profiles WHERE id = $1 AND gateway_version_id = $2")
                .bind(id)
                .bind(vid)
                .execute(&state.pools.main)
                .await
                .map_err(db)?;
        }
    }
    Ok(common::json_ok(&json!({ "profiles": created })))
}

json_handler!(put_crypto_profiles, put_crypto_profiles_inner);

// ---- flows -----------------------------------------------------------------

struct FlowParameterInput {
    id: Option<String>,
    place: String,
    key: String,
    source: String,
    selector: Option<String>,
    constant_value: Option<String>,
    crypto_profile_id: Option<String>,
    transforms: Vec<TransformPipe>,
}

struct FlowOutputInput {
    id: Option<String>,
    name: String,
    selector: Option<String>,
    transforms: Vec<TransformPipe>,
    store_as: String,
    required: bool,
}

struct FlowStepInput {
    id: Option<String>,
    step_type: String,
    method: Option<String>,
    url_template: Option<String>,
    content_type: Option<String>,
    xml_template: Option<String>,
    success_check: Option<Value>,
    side_effect: String,
    retry_policy: String,
    point_of_no_return: bool,
    idempotency_config: Option<Value>,
    timeout_ms: Option<i32>,
    parameters: Option<Vec<FlowParameterInput>>,
    outputs: Option<Vec<FlowOutputInput>>,
}

struct FlowInput {
    id: Option<String>,
    rail_id: Option<String>,
    sub_mode: Option<String>,
    phase: String,
    steps: Vec<FlowStepInput>,
}

fn parse_transforms(value: Option<&Value>, path: &str) -> Result<Vec<TransformPipe>, ApiError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(invalid(
            &[path],
            "invalid_type",
            "Invalid input: expected array",
        ));
    };
    if items.len() > 20 {
        return Err(invalid(
            &[path],
            "too_big",
            "Array must contain fewer items",
        ));
    }
    let mut pipes = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let index = index.to_string();
        let pipe = item.as_object().ok_or_else(|| {
            invalid(
                &[path, index.as_str()],
                "invalid_type",
                "Invalid input: expected object",
            )
        })?;
        no_unknown(pipe, &["op", "args"], &[path, index.as_str()])?;
        let op = req_str(pipe, "op", 1, 40)?;
        let args = match pipe.get("args") {
            None => Vec::new(),
            Some(value) => {
                let Some(items) = value.as_array() else {
                    return Err(invalid(
                        &[path, index.as_str(), "args"],
                        "invalid_type",
                        "Invalid input: expected array",
                    ));
                };
                if items.len() > 10 {
                    return Err(invalid(
                        &[path, index.as_str(), "args"],
                        "too_big",
                        "Array must contain fewer items",
                    ));
                }
                items.clone()
            }
        };
        pipes.push(TransformPipe { op, args });
    }
    Ok(pipes)
}

fn parse_flows_body(body: &Value) -> Result<Vec<FlowInput>, ApiError> {
    let map = body_object(body)?;
    no_unknown(map, &["flows"], &[])?;
    let flows = req_object_array(map, "flows", 40)?;
    if flows.is_empty() {
        return Err(invalid(
            &["flows"],
            "too_small",
            "Array must contain at least one item",
        ));
    }
    let mut result = Vec::with_capacity(flows.len());
    for (flow_index, flow) in flows.iter().enumerate() {
        let prefix = format!("flows[{flow_index}]");
        let phase = req_enum(
            flow,
            "phase",
            &[
                "CREDENTIAL_CHECK",
                "PRE_INITIATE",
                "INITIATE",
                "SUBMIT",
                "VERIFY",
                "CANCEL",
                "REFUND",
                "VOID",
                "CAPTURE",
                "SETTLEMENT_FETCH",
            ],
        )?;
        let id = opt_str(flow, "id", 1, 64)?;
        let rail_id = opt_str(flow, "railId", 1, 64)?;
        let sub_mode = opt_str(flow, "subMode", 0, 64)?;
        let mut steps = Vec::new();
        if let Some(step_rows) = opt_object_array(flow, "steps", 50)? {
            for (step_index, step) in step_rows.iter().enumerate() {
                let step_prefix = format!("{prefix}.steps[{step_index}]");
                let step_type = req_enum(
                    step,
                    "type",
                    &["HTTP", "COMPUTE", "RENDER", "WAIT", "ASSERT", "BRANCH"],
                )?;
                let idempotency_config = match step.get("idempotencyConfig") {
                    None => None,
                    Some(value) if value.is_null() => None,
                    Some(value) => match value.as_object() {
                        Some(record) => Some(Value::Object(record.clone())),
                        None => {
                            if let Some(mode) = value.as_str() {
                                if mode.is_empty() {
                                    None
                                } else {
                                    Some(json!({ "mode": mode }))
                                }
                            } else {
                                return Err(invalid(
                                    &[step_prefix.as_str(), "idempotencyConfig"],
                                    "invalid_type",
                                    "Invalid input: expected object",
                                ));
                            }
                        }
                    },
                };
                let parameter_rows_present = step.get("parameters").is_some();
                let mut parameters = Vec::new();
                if let Some(parameter_rows) = opt_object_array(step, "parameters", 50)? {
                    for (parameter_index, parameter) in parameter_rows.iter().enumerate() {
                        let parameter_prefix =
                            format!("{step_prefix}.parameters[{parameter_index}]");
                        no_unknown(
                            parameter,
                            &[
                                "id",
                                "place",
                                "key",
                                "source",
                                "selector",
                                "constantValue",
                                "cryptoProfileId",
                                "transforms",
                            ],
                            &[parameter_prefix.as_str()],
                        )?;
                        parameters.push(FlowParameterInput {
                            id: opt_str(parameter, "id", 1, 64)?,
                            place: req_enum(
                                parameter,
                                "place",
                                &[
                                    "HEADERS",
                                    "QUERY",
                                    "PATH",
                                    "BODY",
                                    "FORM",
                                    "MULTIPART",
                                    "XML",
                                ],
                            )?,
                            key: req_str(parameter, "key", 1, 120)?,
                            source: req_enum(
                                parameter,
                                "source",
                                &[
                                    "GATEWAY_META",
                                    "ROUTE_META",
                                    "CREDENTIAL",
                                    "ATTEMPT",
                                    "CUSTOMER_FIELD",
                                    "STATE",
                                    "PREVIOUS_RESPONSE",
                                    "URLS",
                                    "CLIENT_CONTEXT",
                                    "CONSTANT",
                                    "NOW",
                                    "RANDOM",
                                    "COMPUTED",
                                    "CRYPTO_SIGNATURE",
                                ],
                            )?,
                            selector: opt_str(parameter, "selector", 0, 200)?,
                            constant_value: opt_str(parameter, "constantValue", 0, 2000)?,
                            crypto_profile_id: opt_str(parameter, "cryptoProfileId", 1, 64)?,
                            transforms: parse_transforms(
                                parameter.get("transforms"),
                                &format!("{parameter_prefix}.transforms"),
                            )?,
                        });
                    }
                }
                let output_rows_present = step.get("outputs").is_some();
                let mut outputs = Vec::new();
                if let Some(output_rows) = opt_object_array(step, "outputs", 50)? {
                    for (output_index, output) in output_rows.iter().enumerate() {
                        let output_prefix = format!("{step_prefix}.outputs[{output_index}]");
                        no_unknown(
                            output,
                            &[
                                "id",
                                "name",
                                "selector",
                                "transforms",
                                "storeAs",
                                "required",
                            ],
                            &[output_prefix.as_str()],
                        )?;
                        outputs.push(FlowOutputInput {
                            id: opt_str(output, "id", 1, 64)?,
                            name: req_str(output, "name", 1, 64)?,
                            selector: opt_str(output, "selector", 0, 200)?,
                            transforms: parse_transforms(
                                output.get("transforms"),
                                &format!("{output_prefix}.transforms"),
                            )?,
                            store_as: req_enum(
                                output,
                                "storeAs",
                                &[
                                    "STATE",
                                    "PUBLIC",
                                    "SETTLED_AMOUNT",
                                    "PROVIDER_FEE",
                                    "PROVIDER_REF",
                                    "NETWORK_REF",
                                ],
                            )?,
                            required: req_bool(output, "required", false)?,
                        });
                    }
                }
                let success_check = step
                    .get("successCheck")
                    .or_else(|| step.get("success_check"))
                    .or_else(|| step.get("assert"))
                    .filter(|value| !value.is_null())
                    .cloned();
                steps.push(FlowStepInput {
                    id: opt_str(step, "id", 1, 64)?,
                    step_type,
                    method: opt_str(step, "method", 0, 10)?,
                    url_template: opt_str(step, "urlTemplate", 0, 1000)?,
                    content_type: opt_str(step, "contentType", 0, 80)?,
                    xml_template: opt_str(step, "xmlTemplate", 0, 200_000)?,
                    success_check,
                    side_effect: req_enum(
                        step,
                        "sideEffect",
                        &["READ_ONLY", "SENDS_NOTIFICATION", "MOVES_MONEY"],
                    )?,
                    retry_policy: req_enum(
                        step,
                        "retryPolicy",
                        &["SAFE", "SAFE_WITH_COOLDOWN", "NEVER"],
                    )?,
                    point_of_no_return: req_bool(step, "pointOfNoReturn", false)?,
                    idempotency_config,
                    timeout_ms: opt_int(step, "timeoutMs", 1_000, 120_000)?
                        .map(|value| i32::try_from(value).unwrap_or(15_000)),
                    parameters: parameter_rows_present.then_some(parameters),
                    outputs: output_rows_present.then_some(outputs),
                });
            }
        }
        result.push(FlowInput {
            id,
            rail_id,
            sub_mode,
            phase,
            steps,
        });
    }
    Ok(result)
}

/// `contentTypeEnum`: the MIME string maps to the Prisma enum, an unknown one to `null`.
fn content_type_enum(value: Option<&str>) -> Option<&'static str> {
    match value.map(|text| text.trim().to_ascii_lowercase()) {
        Some(text) if text == "application/json" => Some("APPLICATION_JSON"),
        Some(text) if text == "application/x-www-form-urlencoded" => {
            Some("APPLICATION_FORM_URLENCODED")
        }
        Some(text) if text == "multipart/form-data" => Some("MULTIPART_FORM_DATA"),
        Some(text) if text == "application/xml" => Some("APPLICATION_XML"),
        Some(text) if text == "text/xml" => Some("TEXT_XML"),
        Some(text) if text == "text/plain" => Some("TEXT_PLAIN"),
        _ => None,
    }
}

/// The stored transform array, with the optional `args` omitted exactly like the zod output.
fn transforms_json(pipes: &[TransformPipe]) -> Value {
    Value::Array(
        pipes
            .iter()
            .map(|pipe| {
                if pipe.args.is_empty() {
                    json!({ "op": pipe.op })
                } else {
                    json!({ "op": pipe.op, "args": pipe.args })
                }
            })
            .collect(),
    )
}

fn validate_flow_transforms(flows: &[FlowInput]) -> Result<(), ApiError> {
    let pipeline = TransformPipeline::new(Arc::new(SystemClock), Arc::new(OsRng));
    let mut usages = Vec::new();
    for (flow_index, flow) in flows.iter().enumerate() {
        for (step_index, step) in flow.steps.iter().enumerate() {
            if let Some(parameters) = &step.parameters {
                for (parameter_index, parameter) in parameters.iter().enumerate() {
                    usages.push(TransformUsage {
                        path: format!(
                            "flows[{flow_index}].steps[{step_index}].parameters[{parameter_index}].transforms"
                        ),
                        pipes: parameter.transforms.clone(),
                        store_as: None,
                    });
                }
            }
            if let Some(outputs) = &step.outputs {
                for (output_index, output) in outputs.iter().enumerate() {
                    usages.push(TransformUsage {
                        path: format!(
                            "flows[{flow_index}].steps[{step_index}].outputs[{output_index}].transforms"
                        ),
                        pipes: output.transforms.clone(),
                        store_as: Some(output.store_as.clone()),
                    });
                }
            }
        }
    }
    let errors = validate_transform_usage(&pipeline, &usages);
    if errors.is_empty() {
        return Ok(());
    }
    let details: Vec<Value> = errors
        .iter()
        .map(|error| {
            json!({
                "path": error.path,
                "index": error.index,
                "op": error.op,
                "message": error.message,
            })
        })
        .collect();
    Err(ApiError::new(
        400,
        "INVALID_TRANSFORM_PIPE",
        "The transform pipeline is invalid",
    )
    .with_details(Value::Array(details)))
}

async fn put_flows_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let vid = uuid_param(request, 1)?;
    require_editable_version(&state.pools.main, vid).await?;
    let body = read_json_body(request, payload).await?;
    let flows = parse_flows_body(&body)?;
    validate_flow_transforms(&flows)?;
    let existing_flows = sqlx::query(
        "SELECT id, phase::text AS phase FROM flows
          WHERE gateway_version_id = $1
          ORDER BY created_at ASC, id ASC",
    )
    .bind(vid)
    .fetch_all(&state.pools.main)
    .await
    .map_err(db)?;
    let existing_flow_ids: Vec<Uuid> = existing_flows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect();
    let mut used_flow_ids: Vec<Uuid> = Vec::new();
    let mut created = Vec::with_capacity(flows.len());
    for flow in &flows {
        let requested_id = flow.id.as_deref().and_then(|raw| Uuid::parse_str(raw).ok());
        let flow_id = match requested_id {
            Some(id) if existing_flow_ids.contains(&id) => id,
            Some(_) => pg_types::new_v7(),
            None => existing_flows
                .iter()
                .find(|row| {
                    !used_flow_ids.contains(&row.try_get::<Uuid, _>("id").unwrap_or_default())
                        && row
                            .try_get::<String, _>("phase")
                            .map(|phase| phase == flow.phase)
                            .unwrap_or(false)
                })
                .and_then(|row| row.try_get::<Uuid, _>("id").ok())
                .unwrap_or_else(pg_types::new_v7),
        };
        let exists = existing_flow_ids.contains(&flow_id);
        if exists {
            sqlx::query(
                "UPDATE flows SET updated_at = now(), rail_id = $3::uuid, sub_mode = $4,
                        phase = $5::\"FlowPhase\"
                  WHERE id = $1 AND gateway_version_id = $2",
            )
            .bind(flow_id)
            .bind(vid)
            .bind(flow.rail_id.as_deref())
            .bind(flow.sub_mode.as_deref())
            .bind(flow.phase.as_str())
            .execute(&state.pools.main)
            .await
            .map_err(db)?;
        } else {
            sqlx::query(
                "INSERT INTO flows (id, created_at, updated_at, gateway_version_id, rail_id, sub_mode, phase)
                 VALUES ($1, now(), now(), $2, $3::uuid, $4, $5::\"FlowPhase\")",
            )
            .bind(flow_id)
            .bind(vid)
            .bind(flow.rail_id.as_deref())
            .bind(flow.sub_mode.as_deref())
            .bind(flow.phase.as_str())
            .execute(&state.pools.main)
            .await
            .map_err(db)?;
        }
        used_flow_ids.push(flow_id);
        let existing_steps = sqlx::query(
            "SELECT id FROM flow_steps WHERE flow_id = $1 ORDER BY order_index ASC, id ASC",
        )
        .bind(flow_id)
        .fetch_all(&state.pools.main)
        .await
        .map_err(db)?;
        let existing_step_ids: Vec<Uuid> = existing_steps
            .iter()
            .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
            .collect();
        let mut used_step_ids: Vec<Uuid> = Vec::new();
        for (index, step) in flow.steps.iter().enumerate() {
            let requested_step = step.id.as_deref().and_then(|raw| Uuid::parse_str(raw).ok());
            let step_id = match requested_step {
                Some(id) if existing_step_ids.contains(&id) => id,
                Some(_) => pg_types::new_v7(),
                None => existing_step_ids
                    .get(index)
                    .copied()
                    .filter(|id| !used_step_ids.contains(id))
                    .unwrap_or_else(pg_types::new_v7),
            };
            let step_exists = existing_step_ids.contains(&step_id);
            let order_index = i32::try_from(index).unwrap_or(0);
            let content_type = content_type_enum(step.content_type.as_deref());
            if step_exists {
                sqlx::query(
                    "UPDATE flow_steps SET updated_at = now(), order_index = $2,
                            type = $3::\"FlowStepType\", method = $4, url_template = $5,
                            content_type = $6::\"ContentType\", xml_template = $7,
                            timeout_ms = $8,
                            success_check = CASE WHEN $9::boolean THEN $10 ELSE success_check END,
                            side_effect = $11::\"SideEffect\", retry_policy = $12::\"RetryPolicy\",
                            point_of_no_return = $13,
                            idempotency_config = CASE WHEN $14::boolean THEN $15 ELSE idempotency_config END
                      WHERE id = $1 AND flow_id = $16",
                )
                .bind(step_id)
                .bind(order_index)
                .bind(step.step_type.as_str())
                .bind(step.method.as_deref())
                .bind(step.url_template.as_deref())
                .bind(content_type)
                .bind(step.xml_template.as_deref())
                .bind(step.timeout_ms)
                .bind(step.success_check.is_some())
                .bind(step.success_check.clone())
                .bind(step.side_effect.as_str())
                .bind(step.retry_policy.as_str())
                .bind(step.point_of_no_return)
                .bind(step.idempotency_config.is_some())
                .bind(step.idempotency_config.clone())
                .bind(flow_id)
                .execute(&state.pools.main)
                .await
                .map_err(db)?;
            } else {
                sqlx::query(
                    "INSERT INTO flow_steps (id, created_at, updated_at, flow_id, order_index, type,
                                             method, url_template, content_type, xml_template,
                                             timeout_ms, success_check, side_effect, retry_policy,
                                             point_of_no_return, idempotency_config)
                     VALUES ($1, now(), now(), $2, $3, $4::\"FlowStepType\", $5, $6,
                             $7::\"ContentType\", $8, $9, $10, $11::\"SideEffect\",
                             $12::\"RetryPolicy\", $13, $14)",
                )
                .bind(step_id)
                .bind(flow_id)
                .bind(order_index)
                .bind(step.step_type.as_str())
                .bind(step.method.as_deref())
                .bind(step.url_template.as_deref())
                .bind(content_type)
                .bind(step.xml_template.as_deref())
                .bind(step.timeout_ms)
                .bind(step.success_check.clone())
                .bind(step.side_effect.as_str())
                .bind(step.retry_policy.as_str())
                .bind(step.point_of_no_return)
                .bind(
                    step.idempotency_config
                        .clone()
                        .unwrap_or_else(|| json!({ "mode": "NONE" })),
                )
                .execute(&state.pools.main)
                .await
                .map_err(db)?;
            }
            used_step_ids.push(step_id);
            if let Some(parameters) = &step.parameters {
                let existing_rows =
                    sqlx::query("SELECT id FROM step_parameters WHERE step_id = $1")
                        .bind(step_id)
                        .fetch_all(&state.pools.main)
                        .await
                        .map_err(db)?;
                let existing_ids: Vec<Uuid> = existing_rows
                    .iter()
                    .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
                    .collect();
                let mut used_ids: Vec<Uuid> = Vec::new();
                for parameter in parameters {
                    let requested = parameter
                        .id
                        .as_deref()
                        .and_then(|raw| Uuid::parse_str(raw).ok());
                    let id = match requested {
                        Some(id) if existing_ids.contains(&id) => id,
                        Some(_) => pg_types::new_v7(),
                        None => pg_types::new_v7(),
                    };
                    let transforms = transforms_json(&parameter.transforms);
                    if existing_ids.contains(&id) {
                        sqlx::query(
                            "UPDATE step_parameters SET updated_at = now(),
                                    place = $2::\"StepParameterPlace\", key = $3,
                                    source = $4::\"StepParameterSource\", selector = $5,
                                    constant_value = $6, crypto_profile_id = $7::uuid,
                                    transforms = $8
                              WHERE id = $1 AND step_id = $9",
                        )
                        .bind(id)
                        .bind(parameter.place.as_str())
                        .bind(parameter.key.as_str())
                        .bind(parameter.source.as_str())
                        .bind(parameter.selector.as_deref())
                        .bind(parameter.constant_value.as_deref())
                        .bind(parameter.crypto_profile_id.as_deref())
                        .bind(transforms)
                        .bind(step_id)
                        .execute(&state.pools.main)
                        .await
                        .map_err(db)?;
                    } else {
                        sqlx::query(
                            "INSERT INTO step_parameters (id, created_at, updated_at, step_id, place, key,
                                                          source, selector, constant_value,
                                                          crypto_profile_id, transforms)
                             VALUES ($1, now(), now(), $2, $3::\"StepParameterPlace\", $4,
                                     $5::\"StepParameterSource\", $6, $7, $8::uuid, $9)",
                        )
                        .bind(id)
                        .bind(step_id)
                        .bind(parameter.place.as_str())
                        .bind(parameter.key.as_str())
                        .bind(parameter.source.as_str())
                        .bind(parameter.selector.as_deref())
                        .bind(parameter.constant_value.as_deref())
                        .bind(parameter.crypto_profile_id.as_deref())
                        .bind(transforms)
                        .execute(&state.pools.main)
                        .await
                        .map_err(db)?;
                    }
                    used_ids.push(id);
                }
                for id in existing_ids {
                    if !used_ids.contains(&id) {
                        sqlx::query("DELETE FROM step_parameters WHERE id = $1 AND step_id = $2")
                            .bind(id)
                            .bind(step_id)
                            .execute(&state.pools.main)
                            .await
                            .map_err(db)?;
                    }
                }
            }
            if let Some(outputs) = &step.outputs {
                let existing_rows = sqlx::query("SELECT id FROM step_outputs WHERE step_id = $1")
                    .bind(step_id)
                    .fetch_all(&state.pools.main)
                    .await
                    .map_err(db)?;
                let existing_ids: Vec<Uuid> = existing_rows
                    .iter()
                    .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
                    .collect();
                let mut used_ids: Vec<Uuid> = Vec::new();
                for output in outputs {
                    let requested = output
                        .id
                        .as_deref()
                        .and_then(|raw| Uuid::parse_str(raw).ok());
                    let id = match requested {
                        Some(id) if existing_ids.contains(&id) => id,
                        Some(_) => pg_types::new_v7(),
                        None => pg_types::new_v7(),
                    };
                    let transforms = transforms_json(&output.transforms);
                    if existing_ids.contains(&id) {
                        sqlx::query(
                            "UPDATE step_outputs SET updated_at = now(), name = $2,
                                    selector = $3, transforms = $4,
                                    store_as = $5::\"StepOutputStoreAs\", required = $6
                              WHERE id = $1 AND step_id = $7",
                        )
                        .bind(id)
                        .bind(output.name.as_str())
                        .bind(output.selector.as_deref())
                        .bind(transforms)
                        .bind(output.store_as.as_str())
                        .bind(output.required)
                        .bind(step_id)
                        .execute(&state.pools.main)
                        .await
                        .map_err(db)?;
                    } else {
                        sqlx::query(
                            "INSERT INTO step_outputs (id, created_at, updated_at, step_id, name,
                                                       selector, transforms, store_as, required)
                             VALUES ($1, now(), now(), $2, $3, $4, $5,
                                     $6::\"StepOutputStoreAs\", $7)",
                        )
                        .bind(id)
                        .bind(step_id)
                        .bind(output.name.as_str())
                        .bind(output.selector.as_deref())
                        .bind(transforms)
                        .bind(output.store_as.as_str())
                        .bind(output.required)
                        .execute(&state.pools.main)
                        .await
                        .map_err(db)?;
                    }
                    used_ids.push(id);
                }
                for id in existing_ids {
                    if !used_ids.contains(&id) {
                        sqlx::query("DELETE FROM step_outputs WHERE id = $1 AND step_id = $2")
                            .bind(id)
                            .bind(step_id)
                            .execute(&state.pools.main)
                            .await
                            .map_err(db)?;
                    }
                }
            }
        }
        for step_id in existing_step_ids {
            if !used_step_ids.contains(&step_id) {
                sqlx::query("DELETE FROM flow_steps WHERE id = $1 AND flow_id = $2")
                    .bind(step_id)
                    .bind(flow_id)
                    .execute(&state.pools.main)
                    .await
                    .map_err(db)?;
            }
        }
        created.push(json!({
            "id": flow_id.to_string(),
            "phase": flow.phase.clone(),
        }));
    }
    for flow_id in existing_flow_ids {
        if !used_flow_ids.contains(&flow_id) {
            sqlx::query("DELETE FROM flows WHERE id = $1 AND gateway_version_id = $2")
                .bind(flow_id)
                .bind(vid)
                .execute(&state.pools.main)
                .await
                .map_err(db)?;
        }
    }
    Ok(common::json_ok(&json!({ "flows": created })))
}

json_handler!(put_flows, put_flows_inner);

async fn put_channels_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let vid = uuid_param(request, 1)?;
    require_editable_version(&state.pools.main, vid).await?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["channels"], &[])?;
    let channels = req_object_array(map, "channels", 20)?;
    if channels.is_empty() {
        return Err(invalid(
            &["channels"],
            "too_small",
            "Array must contain at least one item",
        ));
    }
    let gateway_id: Uuid =
        sqlx::query_scalar("SELECT gateway_id FROM gateway_versions WHERE id = $1")
            .bind(vid)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(db)?
            .ok_or_else(|| {
                not_found(
                    "GATEWAY_VERSION_NOT_FOUND",
                    "The gateway version does not exist",
                )
            })?;

    struct ChannelInput {
        id: Option<Uuid>,
        route_id: Option<String>,
        channel_type: Option<String>,
        path_token: Option<String>,
        crypto_profile_id: Option<String>,
        verify_method: Option<String>,
        signature_header: Option<String>,
        timestamp_selector: Option<String>,
        timestamp_tolerance_sec: Option<i32>,
        ip_allowlist: Option<Value>,
        body_format: Option<String>,
        correlation_selector: Option<String>,
        dedupe_key_selector: Option<String>,
        event_map: Option<Value>,
        must_inquire: Option<bool>,
        ack_status: Option<i32>,
        ack_body_template: Option<String>,
    }

    let mut parsed = Vec::with_capacity(channels.len());
    for channel in &channels {
        let id = match opt_str(channel, "id", 1, 64)? {
            Some(raw) => Some(Uuid::parse_str(&raw).map_err(|_| {
                invalid(&["channels", "id"], "invalid_format", "id must be a UUID")
            })?),
            None => None,
        };
        let raw_type = opt_str(channel, "type", 1, 64)?
            .or_else(|| opt_str(channel, "kind", 1, 64).ok().flatten());
        let channel_type = match raw_type
            .as_deref()
            .map(|value| value.trim().to_ascii_uppercase())
        {
            Some(value) if value == "INQUIRY_POLL" || value == "POLL" => Some("POLL".to_owned()),
            Some(value) if value == "SYNC_RESPONSE" => Some("WEBHOOK".to_owned()),
            Some(value) => Some(req_enum_value(
                &value,
                &[
                    "WEBHOOK",
                    "RETURN_URL",
                    "BROWSER_CALLBACK",
                    "POLL",
                    "STATEMENT",
                    "OPERATOR",
                ],
                "type",
            )?),
            None => None,
        };
        let route_id = opt_str(channel, "routeId", 1, 64)?;
        if let Some(route_id) = &route_id {
            let exists: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM rail_routes WHERE id::text = $1 AND gateway_id = $2",
            )
            .bind(route_id)
            .bind(gateway_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(db)?;
            if exists.is_none() {
                return Err(invalid(
                    &["channels", "routeId"],
                    "invalid_value",
                    "routeId must identify a route of this gateway",
                ));
            }
        }
        let crypto_profile_id = opt_str(channel, "cryptoProfileId", 1, 64)?
            .or_else(|| opt_str(channel, "secretRef", 1, 64).ok().flatten());
        if let Some(profile_id) = &crypto_profile_id {
            let exists: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM crypto_profiles WHERE id::text = $1 AND gateway_version_id = $2",
            )
            .bind(profile_id)
            .bind(vid)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(db)?;
            if exists.is_none() {
                return Err(invalid(
                    &["channels", "cryptoProfileId"],
                    "invalid_value",
                    "cryptoProfileId must identify a crypto profile of this gateway version",
                ));
            }
        }
        let event_map = match channel.get("eventMap") {
            None => None,
            Some(Value::Null) => None,
            Some(Value::Object(object)) => Some(Value::Object(object.clone())),
            Some(Value::Array(items)) => {
                let mut mapped = Map::new();
                for item in items {
                    let entry = item.as_object().ok_or_else(|| {
                        invalid(
                            &["channels", "eventMap"],
                            "invalid_type",
                            "Invalid input: expected object",
                        )
                    })?;
                    let event = entry
                        .get("event")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let canonical = entry
                        .get("canonical")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    if !event.is_empty() {
                        mapped.insert(event, Value::String(canonical));
                    }
                }
                Some(Value::Object(mapped))
            }
            Some(_) => {
                return Err(invalid(
                    &["channels", "eventMap"],
                    "invalid_type",
                    "Invalid input: expected object or array",
                ))
            }
        };
        let verify_method = opt_enum(
            channel,
            "verifyMethod",
            &[
                "HMAC_BODY",
                "HASH_FIELDS",
                "SORTED_VALUES_HASH",
                "RSA",
                "SHARED_TOKEN",
                "IP_ONLY",
                "NONE_PLUS_INQUIRY",
            ],
        )?;
        let must_inquire = opt_bool(channel, "mustInquire")?;
        parsed.push(ChannelInput {
            id,
            route_id,
            channel_type,
            path_token: opt_str(channel, "pathToken", 1, 120)?,
            crypto_profile_id,
            verify_method,
            signature_header: opt_str(channel, "signatureHeader", 0, 120)?,
            timestamp_selector: opt_str(channel, "timestampSelector", 0, 160)?,
            timestamp_tolerance_sec: opt_int(channel, "timestampToleranceSec", 30, 86_400)?
                .map(|value| i32::try_from(value).unwrap_or(300)),
            ip_allowlist: opt_string_list(channel, "ipAllowlist", 64, 50)?
                .map(|items| string_array_value(&items)),
            body_format: opt_enum(channel, "bodyFormat", &["JSON", "FORM", "XML"])?,
            correlation_selector: opt_str(channel, "correlationSelector", 0, 160)?,
            dedupe_key_selector: opt_str(channel, "dedupeKeySelector", 0, 160)?,
            event_map,
            must_inquire,
            ack_status: opt_int(channel, "ackStatus", 200, 599)?
                .map(|value| i32::try_from(value).unwrap_or(200)),
            ack_body_template: opt_str(channel, "ackBodyTemplate", 0, 1000)?,
        });
    }

    let existing_rows = sqlx::query(
        "SELECT id, route_id, type::text AS type, path_token, crypto_profile_id,
                verify_method::text AS verify_method, signature_header, timestamp_selector,
                timestamp_tolerance_sec, ip_allowlist, body_format::text AS body_format,
                correlation_selector, dedupe_key_selector, event_map, must_inquire, ack_status,
                ack_body_template
           FROM confirmation_channels
          WHERE gateway_version_id = $1",
    )
    .bind(vid)
    .fetch_all(&state.pools.main)
    .await
    .map_err(db)?;
    let existing_ids: Vec<Uuid> = existing_rows
        .iter()
        .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
        .collect();
    let mut used_ids: Vec<Uuid> = Vec::new();
    let mut created = Vec::with_capacity(parsed.len());
    for channel in &parsed {
        let existing = match channel.id {
            Some(id) => {
                let row = existing_rows
                    .iter()
                    .find(|row| row.try_get::<Uuid, _>("id").ok() == Some(id))
                    .ok_or_else(|| {
                        invalid(
                            &["channels", "id"],
                            "invalid_value",
                            "The channel does not belong to this gateway version",
                        )
                    })?;
                Some(row)
            }
            None => None,
        };
        let id = channel.id.unwrap_or_else(pg_types::new_v7);
        let channel_type = channel
            .channel_type
            .clone()
            .or_else(|| existing.and_then(|row| row.try_get::<String, _>("type").ok()))
            .ok_or_else(|| invalid(&["channels", "type"], "invalid_value", "Invalid option"))?;
        let path_token = channel
            .path_token
            .clone()
            .or_else(|| existing.and_then(|row| row.try_get::<String, _>("path_token").ok()))
            .ok_or_else(|| {
                invalid(
                    &["channels", "pathToken"],
                    "invalid_string",
                    "pathToken is required",
                )
            })?;
        let verify_method = channel
            .verify_method
            .clone()
            .or_else(|| existing.and_then(|row| row.try_get::<String, _>("verify_method").ok()))
            .unwrap_or_else(|| {
                if channel_type == "POLL" || channel_type == "OPERATOR" {
                    "NONE_PLUS_INQUIRY".to_owned()
                } else {
                    "HMAC_BODY".to_owned()
                }
            });
        let must_inquire = channel.must_inquire.unwrap_or_else(|| {
            existing
                .and_then(|row| row.try_get::<bool, _>("must_inquire").ok())
                .unwrap_or(false)
        });
        if ["SHARED_TOKEN", "IP_ONLY", "RETURN_URL", "BROWSER_CALLBACK"]
            .contains(&verify_method.as_str())
            && !must_inquire
        {
            return Err(ApiError::new(
                400,
                "WEAK_CHANNEL_REQUIRES_INQUIRY",
                format!("Channel verification method '{verify_method}' must set must_inquire"),
            ));
        }
        let body_format = channel
            .body_format
            .clone()
            .or_else(|| existing.and_then(|row| row.try_get::<String, _>("body_format").ok()))
            .unwrap_or_else(|| "JSON".to_owned());
        let route_id = match &channel.route_id {
            Some(route_id) => Some(route_id.clone()),
            None => existing
                .and_then(|row| row.try_get::<Option<Uuid>, _>("route_id").ok().flatten())
                .map(|id| id.to_string()),
        };
        let crypto_profile_id = match &channel.crypto_profile_id {
            Some(profile_id) => Some(profile_id.clone()),
            None => existing
                .and_then(|row| {
                    row.try_get::<Option<Uuid>, _>("crypto_profile_id")
                        .ok()
                        .flatten()
                })
                .map(|id| id.to_string()),
        };
        let signature_header = channel.signature_header.clone().or_else(|| {
            existing.and_then(|row| {
                row.try_get::<Option<String>, _>("signature_header")
                    .ok()
                    .flatten()
            })
        });
        let timestamp_selector = channel.timestamp_selector.clone().or_else(|| {
            existing.and_then(|row| {
                row.try_get::<Option<String>, _>("timestamp_selector")
                    .ok()
                    .flatten()
            })
        });
        let tolerance = channel
            .timestamp_tolerance_sec
            .or_else(|| {
                existing.map(|row| {
                    row.try_get::<i32, _>("timestamp_tolerance_sec")
                        .unwrap_or(300)
                })
            })
            .unwrap_or(300);
        let ip_allowlist = channel
            .ip_allowlist
            .clone()
            .or_else(|| {
                existing.and_then(|row| {
                    row.try_get::<Option<Value>, _>("ip_allowlist")
                        .ok()
                        .flatten()
                })
            })
            .unwrap_or_else(|| Value::Array(Vec::new()));
        let correlation_selector = channel.correlation_selector.clone().or_else(|| {
            existing.and_then(|row| {
                row.try_get::<Option<String>, _>("correlation_selector")
                    .ok()
                    .flatten()
            })
        });
        let dedupe_key_selector = channel.dedupe_key_selector.clone().or_else(|| {
            existing.and_then(|row| {
                row.try_get::<Option<String>, _>("dedupe_key_selector")
                    .ok()
                    .flatten()
            })
        });
        let event_map = channel
            .event_map
            .clone()
            .or_else(|| {
                existing.and_then(|row| row.try_get::<Option<Value>, _>("event_map").ok().flatten())
            })
            .unwrap_or_else(|| Value::Object(Map::new()));
        let ack_status = channel
            .ack_status
            .or_else(|| existing.map(|row| row.try_get::<i32, _>("ack_status").unwrap_or(200)))
            .unwrap_or(200);
        let ack_body_template = channel.ack_body_template.clone().or_else(|| {
            existing.and_then(|row| {
                row.try_get::<Option<String>, _>("ack_body_template")
                    .ok()
                    .flatten()
            })
        });
        if existing.is_some() {
            sqlx::query(
                "UPDATE confirmation_channels SET updated_at = now(), route_id = $2::uuid,
                        type = $3::\"ConfirmationChannelType\", path_token = $4,
                        crypto_profile_id = $5::uuid, verify_method = $6::\"VerifyMethod\",
                        signature_header = $7, timestamp_selector = $8,
                        timestamp_tolerance_sec = $9, ip_allowlist = $10,
                        body_format = $11::\"BodyFormat\", correlation_selector = $12,
                        dedupe_key_selector = $13, event_map = $14, must_inquire = $15,
                        ack_status = $16, ack_body_template = $17
                  WHERE id = $1 AND gateway_version_id = $18",
            )
            .bind(id)
            .bind(route_id.as_deref())
            .bind(channel_type.as_str())
            .bind(path_token.as_str())
            .bind(crypto_profile_id.as_deref())
            .bind(verify_method.as_str())
            .bind(signature_header.as_deref())
            .bind(timestamp_selector.as_deref())
            .bind(tolerance)
            .bind(ip_allowlist)
            .bind(body_format.as_str())
            .bind(correlation_selector.as_deref())
            .bind(dedupe_key_selector.as_deref())
            .bind(event_map)
            .bind(must_inquire)
            .bind(ack_status)
            .bind(ack_body_template.as_deref())
            .bind(vid)
            .execute(&state.pools.main)
            .await
            .map_err(db)?;
        } else {
            sqlx::query(
                "INSERT INTO confirmation_channels (id, created_at, updated_at, gateway_version_id,
                                                     route_id, type, path_token, crypto_profile_id,
                                                     verify_method, signature_header, timestamp_selector,
                                                     timestamp_tolerance_sec, ip_allowlist, body_format,
                                                     correlation_selector, dedupe_key_selector, event_map,
                                                     must_inquire, ack_status, ack_body_template,
                                                     execution_plane)
                 VALUES ($1, now(), now(), $2, $3::uuid, $4::\"ConfirmationChannelType\", $5,
                         $6::uuid, $7::\"VerifyMethod\", $8, $9, $10, $11, $12::\"BodyFormat\",
                         $13, $14, $15, $16, $17, $18, $19::\"GatewayEnvironmentType\")",
            )
            .bind(id)
            .bind(vid)
            .bind(route_id.as_deref())
            .bind(channel_type.as_str())
            .bind(path_token.as_str())
            .bind(crypto_profile_id.as_deref())
            .bind(verify_method.as_str())
            .bind(signature_header.as_deref())
            .bind(timestamp_selector.as_deref())
            .bind(tolerance)
            .bind(ip_allowlist)
            .bind(body_format.as_str())
            .bind(correlation_selector.as_deref())
            .bind(dedupe_key_selector.as_deref())
            .bind(event_map)
            .bind(must_inquire)
            .bind(ack_status)
            .bind(ack_body_template.as_deref())
            .bind(state.config.execution_plane.as_str())
            .execute(&state.pools.main)
            .await
            .map_err(db)?;
        }
        used_ids.push(id);
        created.push(json!({
            "id": id.to_string(),
            "pathToken": path_token,
        }));
    }
    for id in existing_ids {
        if used_ids.contains(&id) {
            continue;
        }
        let referenced: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM inbound_events WHERE channel_id = $1)")
                .bind(id)
                .fetch_one(&state.pools.main)
                .await
                .map_err(db)?;
        if !referenced {
            sqlx::query(
                "DELETE FROM confirmation_channels WHERE id = $1 AND gateway_version_id = $2",
            )
            .bind(id)
            .bind(vid)
            .execute(&state.pools.main)
            .await
            .map_err(db)?;
        }
    }
    Ok(common::json_ok(&json!({ "channels": created })))
}

fn req_enum_value(value: &str, allowed: &[&'static str], field: &str) -> Result<String, ApiError> {
    allowed
        .iter()
        .find(|entry| entry.eq_ignore_ascii_case(value))
        .map(|entry| (*entry).to_owned())
        .ok_or_else(|| invalid(&[field], "invalid_value", "Invalid option"))
}

json_handler!(put_channels, put_channels_inner);

async fn put_status_rules_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let vid = uuid_param(request, 1)?;
    require_editable_version(&state.pools.main, vid).await?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["rules", "checklist"], &[])?;
    let _ = parse_checklist(
        map,
        &[
            "KEY_SCOPE_VERIFIED",
            "VALUE_SCHEMA_REVIEWED",
            "EFFECTIVE_DATE_REVIEWED",
            "IMMUTABLE_VERSION_ACKNOWLEDGED",
        ],
    )?;
    let rules = req_object_array(map, "rules", 50)?;
    if rules.is_empty() {
        return Err(invalid(
            &["rules"],
            "too_small",
            "Array must contain at least one item",
        ));
    }
    struct RuleInput {
        phase: String,
        selector: String,
        op: String,
        value: Value,
        canonical_status: String,
        canonical_substatus: Option<String>,
        canonical_error: Option<String>,
    }
    let mut parsed = Vec::with_capacity(rules.len());
    for rule in &rules {
        parsed.push(RuleInput {
            phase: req_str(rule, "phase", 0, 40)?,
            selector: req_str(rule, "selector", 0, 160)?,
            op: req_enum(
                rule,
                "op",
                &["equals", "not_equals", "in", "exists", "matches"],
            )?
            .to_uppercase(),
            value: rule.get("value").cloned().unwrap_or(Value::Null),
            canonical_status: req_enum(
                rule,
                "canonicalStatus",
                &[
                    "AWAITING_CUSTOMER",
                    "VERIFYING",
                    "SUCCEEDED",
                    "FAILED",
                    "UNKNOWN",
                ],
            )?,
            canonical_substatus: opt_str(rule, "canonicalSubstatus", 0, 80)?,
            canonical_error: opt_str(rule, "canonicalError", 0, 80)?,
        });
    }
    sqlx::query("DELETE FROM status_rules WHERE gateway_version_id = $1")
        .bind(vid)
        .execute(&state.pools.main)
        .await
        .map_err(db)?;
    let mut created = Vec::with_capacity(parsed.len());
    for (index, rule) in parsed.iter().enumerate() {
        let id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO status_rules (id, created_at, updated_at, gateway_version_id, phase,
                                       order_index, selector, op, value_json, canonical_status,
                                       canonical_substatus, canonical_error)
             VALUES ($1, now(), now(), $2, $3, $4, $5, $6::\"StatusRuleOp\", $7,
                     $8::\"CanonicalStatus\", $9, $10)",
        )
        .bind(id)
        .bind(vid)
        .bind(rule.phase.as_str())
        .bind(i32::try_from(index).unwrap_or(0))
        .bind(rule.selector.as_str())
        .bind(rule.op.as_str())
        .bind(js_object(&rule.value))
        .bind(rule.canonical_status.as_str())
        .bind(rule.canonical_substatus.as_deref())
        .bind(rule.canonical_error.as_deref())
        .execute(&state.pools.main)
        .await
        .map_err(db)?;
        created.push(json!({ "id": id.to_string() }));
    }
    Ok(common::json_ok(&json!({ "rules": created })))
}

json_handler!(put_status_rules, put_status_rules_inner);

async fn put_error_maps_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let vid = uuid_param(request, 1)?;
    require_editable_version(&state.pools.main, vid).await?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["maps"], &[])?;
    let maps = req_object_array(map, "maps", 100)?;
    if maps.is_empty() {
        return Err(invalid(
            &["maps"],
            "too_small",
            "Array must contain at least one item",
        ));
    }
    struct MapInput {
        gateway_code: String,
        canonical_error: String,
        classification: String,
        retryable: bool,
        counts_toward_lockout: bool,
        counts_toward_breaker: bool,
        customer_message_ar: Option<String>,
        customer_message_en: Option<String>,
        operator_hint: Option<String>,
    }
    let mut parsed = Vec::with_capacity(maps.len());
    for entry in &maps {
        parsed.push(MapInput {
            gateway_code: req_str(entry, "gatewayCode", 1, 80)?,
            canonical_error: req_str(entry, "canonicalError", 1, 80)?,
            classification: req_enum(
                entry,
                "classification",
                &[
                    "RETRYABLE_OTP",
                    "TERMINAL_DECLINE",
                    "LIMIT_EXCEEDED",
                    "GATEWAY_FAULT",
                    "AMBIGUOUS",
                ],
            )?,
            retryable: req_bool(entry, "retryable", false)?,
            counts_toward_lockout: req_bool(entry, "countsTowardLockout", false)?,
            counts_toward_breaker: req_bool(entry, "countsTowardBreaker", false)?,
            customer_message_ar: opt_str(entry, "customerMessageAr", 0, 500)?,
            customer_message_en: opt_str(entry, "customerMessageEn", 0, 500)?,
            operator_hint: opt_str(entry, "operatorHint", 0, 500)?,
        });
    }
    sqlx::query("DELETE FROM error_maps WHERE gateway_version_id = $1")
        .bind(vid)
        .execute(&state.pools.main)
        .await
        .map_err(db)?;
    let mut created = Vec::with_capacity(parsed.len());
    for entry in &parsed {
        let id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO error_maps (id, created_at, updated_at, gateway_version_id, gateway_code,
                                     canonical_error, classification, retryable,
                                     counts_toward_lockout, counts_toward_breaker,
                                     customer_message_ar, customer_message_en, operator_hint)
             VALUES ($1, now(), now(), $2, $3, $4, $5::\"ErrorClassification\", $6, $7, $8, $9,
                     $10, $11)",
        )
        .bind(id)
        .bind(vid)
        .bind(entry.gateway_code.as_str())
        .bind(entry.canonical_error.as_str())
        .bind(entry.classification.as_str())
        .bind(entry.retryable)
        .bind(entry.counts_toward_lockout)
        .bind(entry.counts_toward_breaker)
        .bind(entry.customer_message_ar.as_deref())
        .bind(entry.customer_message_en.as_deref())
        .bind(entry.operator_hint.as_deref())
        .execute(&state.pools.main)
        .await
        .map_err(db)?;
        created.push(json!({ "id": id.to_string() }));
    }
    Ok(common::json_ok(&json!({ "maps": created })))
}

json_handler!(put_error_maps, put_error_maps_inner);

// ---- dry run and the go-live evidence --------------------------------------

/// One executed step of a dry run.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DryRunStep {
    order_index: i32,
    #[serde(rename = "type")]
    step_type: String,
    side_effect: String,
    retry_policy: String,
    point_of_no_return: bool,
    executed: bool,
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    canonical_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    http_status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    request: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    response: Option<Value>,
}

/// One phase of a dry run with its step outcomes.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DryRunPhase {
    phase: String,
    executed: bool,
    status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    canonical_error: Option<String>,
    steps: Vec<DryRunStep>,
}

/// A dry-run failure, for the operator panel.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DryRunFailure {
    phase: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    step_id: Option<String>,
    code: String,
    message: String,
}

/// A clock that never sleeps: a `WAIT` step is recorded but does not delay the dry run.
struct DryRunClock;

#[async_trait]
impl Clock for DryRunClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }

    async fn sleep_ms(&self, _milliseconds: u64) {}
}

/// The deterministic dry-run signing secret. A dry run never touches a production key.
struct DryRunSecrets;

impl SecretResolver for DryRunSecrets {
    fn resolve_secret(&self, _reference: &str) -> Result<Vec<u8>, String> {
        Ok(DRY_RUN_SIGNING_SECRET.as_bytes().to_vec())
    }
}

/// The crypto profiles of the version, materialised for the dry run.
struct DryRunProfiles {
    profiles: HashMap<String, CryptoProfile>,
}

impl CryptoProfileResolver for DryRunProfiles {
    fn resolve(&self, id: &str) -> Option<CryptoProfile> {
        self.profiles.get(id).cloned()
    }
}

impl DryRunProfiles {
    async fn load(pool: &PgPool, version_id: Uuid) -> Result<Self, ApiError> {
        let rows = sqlx::query(
            "SELECT id, algorithm::text AS algorithm,
                    canonicalization_mode::text AS canonicalization_mode,
                    secret_key_ref, secret_key_encoding::text AS secret_key_encoding,
                    output_encoding::text AS output_encoding, included_fields, excluded_fields,
                    template_string
               FROM crypto_profiles
              WHERE gateway_version_id = $1
              ORDER BY created_at, id",
        )
        .bind(version_id)
        .fetch_all(pool)
        .await
        .map_err(db)?;
        let mut profiles = HashMap::new();
        for row in &rows {
            let id: Uuid = row.try_get("id").map_err(|_| ApiError::server_error())?;
            let included: Value = row.try_get("included_fields").unwrap_or(Value::Null);
            let excluded: Value = row.try_get("excluded_fields").unwrap_or(Value::Null);
            let profile = profile_from_parts(
                &row.try_get::<String, _>("algorithm")
                    .map_err(|_| ApiError::server_error())?,
                &row.try_get::<String, _>("canonicalization_mode")
                    .map_err(|_| ApiError::server_error())?,
                row.try_get::<Option<String>, _>("secret_key_ref")
                    .unwrap_or(None)
                    .as_deref(),
                row.try_get::<Option<String>, _>("secret_key_encoding")
                    .unwrap_or(None)
                    .as_deref(),
                row.try_get::<Option<String>, _>("output_encoding")
                    .unwrap_or(None)
                    .as_deref(),
                &json_string_list(&included),
                &json_string_list(&excluded),
                row.try_get::<Option<String>, _>("template_string")
                    .unwrap_or(None)
                    .as_deref(),
            );
            // An invalid stored profile is skipped: the step that references it reports the missing
            // profile, which is a truthful dry-run finding instead of a 500.
            if let Ok(profile) = profile {
                profiles.insert(id.to_string(), profile);
            }
        }
        Ok(Self { profiles })
    }
}

fn json_string_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The dry-run step executor policy: no network, no host restriction (the egress never leaves the
/// process), the platform PAN field names and a bounded response.
fn dry_run_executor_options() -> StepExecutorOptions {
    StepExecutorOptions {
        allowed_hosts: None,
        allow_any_host: true,
        allow_insecure_http: true,
        fake_rails_hosts: Vec::new(),
        literal_secrets: vec![DRY_RUN_SIGNING_SECRET.to_owned()],
        pan_field_names: vec![
            "cardNumber".to_owned(),
            "pan".to_owned(),
            "card_number".to_owned(),
            "cvv".to_owned(),
            "cvc".to_owned(),
        ],
        max_response_bytes: 2 * 1024 * 1024,
        max_json_depth: 64,
        default_timeout_ms: 5_000,
        egress_policy: None,
        resolver: None,
        sandbox_plane_pinned: false,
        provider_source: None,
        provider_environment: None,
    }
}

fn dry_run_step_record(step: &FlowStep, index: i32) -> DryRunStep {
    DryRunStep {
        order_index: index,
        step_type: step.step_type.as_str().to_owned(),
        side_effect: step.side_effect.as_str().to_owned(),
        retry_policy: step.retry_policy.as_str().to_owned(),
        point_of_no_return: step.point_of_no_return,
        executed: false,
        status: "NOT_EXECUTED".to_owned(),
        canonical_error: None,
        http_status: None,
        request: None,
        response: None,
    }
}

/// `base_urls` of the version's sandbox environment, as the `{{urls.api}}` template root.
async fn dry_run_base_urls(
    pool: &PgPool,
    version_id: Uuid,
) -> Result<Map<String, Value>, ApiError> {
    let row = sqlx::query(
        "SELECT base_urls FROM gateway_environments
          WHERE gateway_version_id = $1 AND env = 'SANDBOX'
          ORDER BY created_at, id LIMIT 1",
    )
    .bind(version_id)
    .fetch_optional(pool)
    .await
    .map_err(db)?;
    Ok(row
        .and_then(|row| row.try_get::<Value, _>("base_urls").ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default())
}

async fn dry_run_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let vid = uuid_param(request, 1)?;
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(
        map,
        &[
            "railCode",
            "amount",
            "currency",
            "checklist",
            "phase",
            "scenario",
        ],
        &[],
    )?;
    let requested_phase_raw = opt_str(map, "phase", 0, 64)?;
    let _requested_scenario = opt_str(map, "scenario", 0, 64)?;
    let requested_phase = match requested_phase_raw
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None => None,
        Some(raw) => {
            let upper = raw.to_ascii_uppercase();
            Some(FlowPhase::parse(&upper).ok_or_else(|| {
                invalid(
                    &["phase"],
                    "invalid_value",
                    "Invalid option: expected one of \"PRE_INITIATE\"|\"INITIATE\"|\"SUBMIT\"|\"VERIFY\"|\"CANCEL\"|\"REFUND\"|\"VOID\"|\"CAPTURE\"|\"SETTLEMENT_FETCH\"|\"CREDENTIAL_CHECK\"",
                )
            })?)
        }
    };
    let rail_code = opt_str(map, "railCode", 0, 64)?;
    let amount = match map.get("amount") {
        None => None,
        Some(_) => {
            let text = req_str(map, "amount", 1, 32)?;
            if !amount_syntax(&text) {
                return Err(invalid(
                    &["amount"],
                    "invalid_string",
                    "String must match the amount pattern",
                ));
            }
            Some(text)
        }
    };
    let currency = match map.get("currency") {
        None => None,
        Some(_) => Some(req_str(map, "currency", 3, 3)?),
    };
    let checklist = parse_checklist(
        map,
        &[
            "CREDENTIAL_REFS_VERIFIED",
            "ENVIRONMENT_MATCH_REVIEWED",
            "SECRET_STORAGE_VERIFIED",
            "CREDENTIAL_CHECK_APPROVED",
            "PHASE_SELECTED",
            "SAMPLE_PAYLOAD_REVIEWED",
            "CREDENTIAL_CONTEXT_READY",
            "RESULT_INTERPRETATION_REVIEWED",
        ],
    )?;
    let version =
        sqlx::query("SELECT id, version_number, gateway_id FROM gateway_versions WHERE id = $1")
            .bind(vid)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(db)?
            .ok_or_else(|| {
                not_found(
                    "GATEWAY_VERSION_NOT_FOUND",
                    "The gateway version does not exist",
                )
            })?;
    let version_number: i32 = version
        .try_get("version_number")
        .map_err(|_| ApiError::server_error())?;
    let gateway_id: Uuid = version
        .try_get("gateway_id")
        .map_err(|_| ApiError::server_error())?;
    // An unknown rail code is not an error: the run falls back to the version's generic flows,
    // exactly as `selectFlow` prefers a rail-bound flow and otherwise takes the generic one.
    let rail_id: Option<Uuid> = match rail_code.as_deref() {
        Some(code) => sqlx::query_scalar("SELECT id FROM rails WHERE code = $1")
            .bind(code)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(db)?,
        None => None,
    };
    let effective_amount = amount
        .clone()
        .unwrap_or_else(|| CANONICAL_SANDBOX_AMOUNT.to_owned());
    let effective_currency = currency
        .clone()
        .unwrap_or_else(|| "LYD".to_owned())
        .to_ascii_uppercase();
    let mut attempt = Attempt::new(
        format!("sandbox-dry-run-{vid}"),
        format!(
            "PA-DRY-RUN-{}",
            vid.simple().to_string()[..8].to_uppercase()
        ),
        decimal_of(&effective_amount),
        &effective_currency,
    );
    attempt.gateway_id = Some(gateway_id.to_string());
    attempt.gateway_version_id = Some(vid.to_string());
    attempt.rail_id = rail_id.map(|id| id.to_string());
    attempt.env = pg_flow_engine::Environment::Sandbox;
    attempt.context = Map::from_iter([(
        "scenario".to_owned(),
        Value::String("HAPPY_PATH".to_owned()),
    )]);
    let stored_phases: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT phase::text FROM flows
          WHERE gateway_version_id = $1 AND (rail_id IS NULL OR rail_id = $2)",
    )
    .bind(vid)
    .bind(rail_id)
    .fetch_all(&state.pools.main)
    .await
    .map_err(db)?;
    let provider = PgFlowProvider::new(state.pools.main.clone()).without_cache();
    let profiles = Arc::new(DryRunProfiles::load(&state.pools.main, vid).await?);
    let clock = Arc::new(DryRunClock);
    let rng = Arc::new(OsRng);
    let compute = Arc::new(BuiltinComputeRegistry::new(clock.clone(), rng.clone()));
    let gateway = Arc::new(Mutex::new(MockGateway::new(MockGatewayOptions::default())));
    let urls = dry_run_base_urls(&state.pools.main, vid).await?;
    let customer_fields: Map<String, Value> = DRY_RUN_CUSTOMER_FIELDS
        .iter()
        .map(|(key, value)| ((*key).to_owned(), Value::String((*value).to_owned())))
        .collect();
    let attempt_map = attempt.context_map();
    let mut flow_state: Map<String, Value> = Map::new();
    let mut previous_response: Option<Value> = None;
    let mut phases: Vec<DryRunPhase> = Vec::new();
    let mut failures: Vec<DryRunFailure> = Vec::new();
    let mut last_status: Option<String> = None;
    let mut any_executed = false;
    let phases_to_run: Vec<FlowPhase> = match requested_phase {
        Some(phase) => vec![phase],
        None => DRY_RUN_PHASES.to_vec(),
    };
    for phase in phases_to_run {
        let loaded = provider.load_steps(phase, &attempt).await;
        let steps = match loaded {
            Ok(steps) => steps,
            Err(error) => {
                failures.push(DryRunFailure {
                    phase: phase.as_str().to_owned(),
                    step_id: None,
                    code: error.code.clone(),
                    message: error.message.clone(),
                });
                phases.push(DryRunPhase {
                    phase: phase.as_str().to_owned(),
                    executed: false,
                    status: Some("FAILED".to_owned()),
                    canonical_error: Some(error.code.clone()),
                    steps: Vec::new(),
                });
                continue;
            }
        };
        if steps.is_empty() && !stored_phases.iter().any(|entry| entry == phase.as_str()) {
            continue;
        }
        let egress = Arc::new(MockEgress::shared(gateway.clone(), phase, Vec::new()));
        let executor = StepExecutor::new(egress, clock.clone(), rng.clone())
            .with_options(dry_run_executor_options())
            .with_compute(compute.clone())
            .with_crypto_profiles(profiles.clone())
            .with_secrets(Arc::new(DryRunSecrets));
        let mut context = StepContext {
            phase: Some(phase),
            credentials: Map::new(),
            attempt: attempt_map.clone(),
            customer_fields: customer_fields.clone(),
            state: flow_state.clone(),
            previous_response: previous_response.clone(),
            urls: urls.clone(),
            template_values: customer_fields.clone(),
            pan_field_names: vec!["card_number".to_owned(), "pan".to_owned()],
            ..StepContext::default()
        };
        let mut records = Vec::with_capacity(steps.len());
        let mut phase_status: Option<String> = None;
        let mut phase_error: Option<String> = None;
        let mut stopped = false;
        for (index, step) in steps.iter().enumerate() {
            if stopped {
                records.push(dry_run_step_record(
                    step,
                    i32::try_from(index).unwrap_or(i32::MAX),
                ));
                continue;
            }
            let mut record = dry_run_step_record(step, i32::try_from(index).unwrap_or(i32::MAX));
            match executor.execute(step, &mut context).await {
                Ok(result) => {
                    record.executed = true;
                    any_executed = true;
                    record.status = result.status.as_str().to_owned();
                    record.canonical_error = result.canonical_error.clone();
                    if let Some(log) = result.logs.last() {
                        record.http_status = log.http_status;
                        record.request = log.request.clone();
                        record.response = log.response.clone();
                    }
                    if record.response.is_none() {
                        record.response = result.response.clone();
                    }
                    for (key, value) in &result.output.state {
                        flow_state.insert(key.clone(), value.clone());
                    }
                    if result.response.is_some() {
                        previous_response = result.response.clone();
                    }
                    last_status = Some(record.status.clone());
                    phase_status = Some(record.status.clone());
                    if result.status != CanonicalStepStatus::Succeeded {
                        stopped = true;
                        phase_error = record.canonical_error.clone();
                        failures.push(DryRunFailure {
                            phase: phase.as_str().to_owned(),
                            step_id: Some(step.id.clone()),
                            code: record
                                .canonical_error
                                .clone()
                                .unwrap_or_else(|| result.status.as_str().to_owned()),
                            message: format!(
                                "Step '{}' ended in {}",
                                step.id,
                                result.status.as_str()
                            ),
                        });
                    }
                }
                Err(error) => {
                    any_executed = true;
                    record.status = "FAILED".to_owned();
                    record.canonical_error = Some(error.code.clone());
                    last_status = Some("FAILED".to_owned());
                    phase_status = Some("FAILED".to_owned());
                    phase_error = Some(error.message.clone());
                    stopped = true;
                    failures.push(DryRunFailure {
                        phase: phase.as_str().to_owned(),
                        step_id: Some(step.id.clone()),
                        code: error.code.clone(),
                        message: error.message.clone(),
                    });
                }
            }
            records.push(record);
        }
        phases.push(DryRunPhase {
            phase: phase.as_str().to_owned(),
            executed: records.iter().any(|record| record.executed),
            status: phase_status,
            canonical_error: phase_error,
            steps: records,
        });
    }
    let credential_checklist = checklist.iter().any(|entry| {
        entry.starts_with("CREDENTIAL_")
            || entry == "ENVIRONMENT_MATCH_REVIEWED"
            || entry == "SECRET_STORAGE_VERIFIED"
    });
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    write_audit_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        if credential_checklist {
            "GATEWAY_CREDENTIAL_CHECK"
        } else {
            "GATEWAY_VERSION_DRY_RUN"
        },
        "GATEWAY_VERSION",
        &vid.to_string(),
        json!({}),
        json!({
            "checklist": checklist,
            "railCode": rail_code,
            "phase": requested_phase.map(FlowPhase::as_str),
            "executed": any_executed,
            "status": last_status,
            "failures": failures,
        }),
    )
    .await?;
    Ok(common::json_ok(&json!({
        "gatewayVersionId": vid.to_string(),
        "versionNumber": version_number,
        "railCode": rail_code,
        "amount": amount.unwrap_or_else(|| effective_amount.clone()),
        "currency": currency.unwrap_or_else(|| effective_currency.clone()),
        "scenario": "HAPPY_PATH",
        "phases": phases,
        "executed": any_executed,
        "status": last_status,
        "errors": failures,
        "reason": if any_executed {
            Value::Null
        } else {
            Value::String("The gateway version has no flow step to execute".to_owned())
        },
        "offlineSimulator": Value::Bool(true),
        "simulated": Value::Bool(true),
        "message": Value::String(
            "Offline flow simulator completed against the built-in mock gateway. No provider credential was used or verified; run Credential Check on a saved credential set for a live verification.".to_owned(),
        ),
    })))
}

json_handler!(dry_run, dry_run_inner);

// ---- Go-live evidence and the twelve gates ---------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ScenarioResult {
    #[serde(default)]
    scenario: String,
    #[serde(default)]
    passed: bool,
    #[serde(default)]
    details: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ChannelEvidence {
    #[serde(rename = "type", default)]
    channel_type: String,
    #[serde(default)]
    verification_method: String,
    #[serde(default)]
    must_inquire: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct GoLiveEvidence {
    #[serde(default)]
    scenario_results: Vec<ScenarioResult>,
    #[serde(default)]
    amount_pipeline_contract_passed: bool,
    #[serde(default)]
    reference_format_contract_passed: bool,
    #[serde(default)]
    cryptographic_signature_contract_passed: bool,
    #[serde(default)]
    channels: Vec<ChannelEvidence>,
    #[serde(default)]
    rollback_version_id: Option<String>,
    #[serde(default)]
    route_limits_previewed: bool,
    #[serde(default)]
    commission_profile_previewed: bool,
    #[serde(default)]
    statement_parser_previewed: bool,
    #[serde(default)]
    evidence_level: String,
    #[serde(default)]
    internal_contract_suite_passed: bool,
    #[serde(default)]
    high_risk_executive_acceptance_signed: bool,
    #[serde(default)]
    pan_field_count: i64,
    #[serde(default)]
    pci_scope_review_passed: bool,
    #[serde(default)]
    canary_traffic_plan_configured: bool,
    #[serde(default)]
    route_alerts_configured: bool,
    #[serde(default)]
    runbooks_configured: bool,
    #[serde(default)]
    contract_details: std::collections::BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
struct GateResult {
    id: String,
    number: u8,
    passed: bool,
    reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct GateReport {
    passed: bool,
    gates: Vec<GateResult>,
    failed_gate_ids: Vec<String>,
}

fn gate(number: u8, id: &str, reasons: Vec<String>) -> GateResult {
    GateResult {
        id: id.to_owned(),
        number,
        passed: reasons.is_empty(),
        reasons,
    }
}

/// `GoLiveGateValidator.validate`: the same twelve gates, in order.
fn validate_go_live(
    evidence: &GoLiveEvidence,
    maker_user_id: &str,
    checker_user_id: &str,
    version_rollback: Option<Uuid>,
) -> GateReport {
    let mut gates = Vec::with_capacity(12);

    let mut reasons = Vec::new();
    if maker_user_id.is_empty() || checker_user_id.is_empty() {
        reasons.push("Maker and checker are required".to_owned());
    }
    if maker_user_id == checker_user_id {
        reasons.push("Checker must differ from maker".to_owned());
    }
    if checker_user_id == "SYSTEM_AUTOMATION" {
        reasons.push("SYSTEM_AUTOMATION cannot be a checker".to_owned());
    }
    gates.push(gate(1, "MAKER_CHECKER_APPROVAL", reasons));

    let passed_scenarios: std::collections::BTreeSet<&str> = evidence
        .scenario_results
        .iter()
        .filter(|result| result.passed)
        .map(|result| result.scenario.as_str())
        .collect();
    let reasons: Vec<String> = MOCK_SCENARIOS
        .iter()
        .filter(|scenario| !passed_scenarios.contains(**scenario))
        .map(|scenario| format!("Scenario '{scenario}' has not passed"))
        .collect();
    gates.push(gate(2, "SANDBOX_SCENARIO_SUITE", reasons));

    gates.push(gate(
        3,
        "AMOUNT_PIPELINE_CONTRACT",
        if evidence.amount_pipeline_contract_passed {
            Vec::new()
        } else {
            vec!["Amount pipeline contract test is not green".to_owned()]
        },
    ));
    gates.push(gate(
        4,
        "REFERENCE_FORMAT_CONTRACT",
        if evidence.reference_format_contract_passed {
            Vec::new()
        } else {
            vec!["Reference format contract test is not green".to_owned()]
        },
    ));
    gates.push(gate(
        5,
        "CRYPTO_SIGNATURE_CONTRACT",
        if evidence.cryptographic_signature_contract_passed {
            Vec::new()
        } else {
            vec!["Cryptographic signature contract test is not green".to_owned()]
        },
    ));

    let mut reasons: Vec<String> = evidence
        .channels
        .iter()
        .filter(|channel| {
            ["SHARED_TOKEN", "IP_ONLY"].contains(&channel.verification_method.as_str())
                && !channel.must_inquire
        })
        .map(|channel| format!("Channel '{}' must require inquiry", channel.channel_type))
        .collect();
    if evidence.channels.is_empty() {
        reasons.push("At least one confirmation channel is required".to_owned());
    }
    gates.push(gate(6, "CHANNEL_VERIFICATION_STRENGTH", reasons));

    let rollback = evidence
        .rollback_version_id
        .as_deref()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| version_rollback.map(|id| id.to_string()));
    gates.push(gate(
        7,
        "ROLLBACK_VERSION",
        if rollback.is_some() {
            Vec::new()
        } else {
            vec!["Named rollback version is not configured".to_owned()]
        },
    ));

    let mut reasons = Vec::new();
    if !evidence.route_limits_previewed {
        reasons.push("Route limits have not been previewed".to_owned());
    }
    if !evidence.commission_profile_previewed {
        reasons.push("Commission profile has not been previewed".to_owned());
    }
    if !evidence.statement_parser_previewed {
        reasons.push("Statement parser has not been previewed".to_owned());
    }
    gates.push(gate(8, "ROUTE_LIMITS_AND_PREVIEWS", reasons));

    let reasons = match evidence.evidence_level.as_str() {
        "VERIFIED" => Vec::new(),
        "INTERNAL" => {
            if evidence.internal_contract_suite_passed {
                Vec::new()
            } else {
                vec!["Internal rail contract suite is not green".to_owned()]
            }
        }
        "HIGH_RISK" => {
            if evidence.high_risk_executive_acceptance_signed {
                Vec::new()
            } else {
                vec!["High-risk executive acceptance is not signed".to_owned()]
            }
        }
        level => vec![format!(
            "Evidence level '{level}' is insufficient for go-live"
        )],
    };
    gates.push(gate(9, "EVIDENCE_LEVEL", reasons));

    let reasons = if evidence.pan_field_count == 0 || evidence.pci_scope_review_passed {
        Vec::new()
    } else {
        vec!["PCI scope review is required for PAN fields".to_owned()]
    };
    gates.push(gate(10, "PCI_SCOPE_REVIEW", reasons));

    gates.push(gate(
        11,
        "CANARY_TRAFFIC_PLAN",
        if evidence.canary_traffic_plan_configured {
            Vec::new()
        } else {
            vec!["Canary traffic plan is not configured".to_owned()]
        },
    ));

    let mut reasons = Vec::new();
    if !evidence.route_alerts_configured {
        reasons.push("Route alerts are not configured".to_owned());
    }
    if !evidence.runbooks_configured {
        reasons.push("Operational runbooks are not wired".to_owned());
    }
    gates.push(gate(12, "ALERTS_AND_RUNBOOKS", reasons));

    let failed_gate_ids: Vec<String> = gates
        .iter()
        .filter(|gate| !gate.passed)
        .map(|gate| gate.id.clone())
        .collect();
    GateReport {
        passed: failed_gate_ids.is_empty(),
        gates,
        failed_gate_ids,
    }
}

#[derive(Debug, Clone, Default)]
struct ContractResult {
    passed: bool,
    details: Vec<String>,
}

const AMOUNT_SCALES: [i64; 3] = [1, 100, 1000];
const AMOUNT_PRECISIONS: [i64; 5] = [0, 1, 2, 3, 4];
const AMOUNT_ROUNDINGS: [&str; 4] = ["NONE", "NEAREST", "UP", "DOWN"];
const AMOUNT_FORMATS: [&str; 3] = ["STRING_DECIMAL", "INTEGER_MINOR_UNITS", "NUMBER"];
const PLATFORM_MONEY_PRECISION: i64 = 4;
const CANONICAL_AMOUNT: &str = "100.0000";
const CANONICAL_REFERENCE: &str = "PA-CONTRACT-0001";

#[derive(Debug, Clone, Default)]
struct AmountSetting {
    amount_scale: i64,
    amount_precision: i64,
    amount_rounding: String,
    amount_format: String,
}

fn run_amount_pipeline_contract(setting: Option<&AmountSetting>) -> ContractResult {
    let mut details = Vec::new();
    let Some(setting) = setting else {
        return ContractResult {
            passed: false,
            details: vec!["The gateway version has no settings".to_owned()],
        };
    };
    if !AMOUNT_SCALES.contains(&setting.amount_scale) {
        details.push(format!(
            "The amount scale '{}' is not one of {}",
            setting.amount_scale,
            AMOUNT_SCALES
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !AMOUNT_PRECISIONS.contains(&setting.amount_precision) {
        details.push(format!(
            "The amount precision '{}' is not a number of decimals",
            setting.amount_precision
        ));
    }
    if setting.amount_precision > PLATFORM_MONEY_PRECISION {
        details.push(format!(
            "The gateway asks for {} decimals while the platform stores {}",
            setting.amount_precision, PLATFORM_MONEY_PRECISION
        ));
    }
    let rounding = setting.amount_rounding.to_uppercase();
    if !AMOUNT_ROUNDINGS.contains(&rounding.as_str()) {
        details.push(format!(
            "The amount rounding '{}' is not one of {}",
            setting.amount_rounding,
            AMOUNT_ROUNDINGS.join(", ")
        ));
    }
    let format = setting.amount_format.to_uppercase();
    if !AMOUNT_FORMATS.contains(&format.as_str()) {
        details.push(format!(
            "The amount format '{}' is not one of {}",
            setting.amount_format,
            AMOUNT_FORMATS.join(", ")
        ));
    }
    if !details.is_empty() {
        return ContractResult {
            passed: false,
            details,
        };
    }
    let precision = u32::try_from(setting.amount_precision).unwrap_or(0);
    let scale = Decimal::from(setting.amount_scale);
    for canonical in [CANONICAL_AMOUNT, "10.5000", "0.0100"] {
        let Ok(value) = Decimal::from_str(canonical) else {
            details.push(format!("The canonical amount {canonical} is not a decimal"));
            continue;
        };
        let rounded = round_amount(value, precision, &rounding);
        if rounding == "NONE" && rounded != value {
            details.push(format!(
                "The amount {canonical} is not representable with {precision} decimals and the rounding is NONE"
            ));
            continue;
        }
        let minor_units = rounded * scale;
        if !minor_units.fract().is_zero() {
            details.push(format!(
                "The scaled amount of {canonical} is not a whole number of minor units"
            ));
            continue;
        }
        if minor_units / scale != rounded {
            details.push(format!(
                "The amount pipeline is not reversible for {canonical}"
            ));
            continue;
        }
        if format == "INTEGER_MINOR_UNITS" && !minor_units.fract().is_zero() {
            details.push(format!(
                "The amount {canonical} cannot be sent as integer minor units"
            ));
        }
    }
    ContractResult {
        passed: details.is_empty(),
        details,
    }
}

fn render_reference(template: &str, prefix: &str, reference: &str) -> String {
    let rendered = template
        .replace("{attempt.reference}", reference)
        .replace("{reference}", reference);
    if rendered.starts_with(prefix) {
        rendered
    } else {
        format!("{prefix}{rendered}")
    }
}

fn run_reference_format_contract(reference_format: Option<&Value>) -> ContractResult {
    let mut details = Vec::new();
    let Some(value) = reference_format else {
        return ContractResult {
            passed: false,
            details: vec!["The gateway version has no settings".to_owned()],
        };
    };
    let format = value.as_object();
    let prefix = format
        .and_then(|record| record.get("prefix"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let template = format
        .and_then(|record| record.get("template"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let pattern = format
        .and_then(|record| record.get("pattern"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if prefix.is_empty() {
        details.push("The reference format has no prefix".to_owned());
    }
    if template.is_empty() {
        details.push("The reference format has no template".to_owned());
    }
    if pattern.is_empty() {
        details.push("The reference format has no pattern".to_owned());
    }
    if !details.is_empty() {
        return ContractResult {
            passed: false,
            details,
        };
    }
    let rendered = render_reference(template, prefix, CANONICAL_REFERENCE);
    if !rendered.starts_with(prefix) {
        details.push(format!(
            "The rendered reference '{rendered}' does not start with the prefix '{prefix}'"
        ));
    }
    match pg_flow_engine::JsRegex::new(pattern) {
        Ok(regex) => {
            if !regex.is_match(&rendered) {
                details.push(format!(
                    "The rendered reference '{rendered}' does not match '{pattern}'"
                ));
            }
        }
        Err(_) => details.push(format!(
            "The reference pattern '{pattern}' is not a valid regular expression"
        )),
    }
    ContractResult {
        passed: details.is_empty(),
        details,
    }
}

const CRYPTO_ALGORITHMS: [&str; 4] = ["HMAC_SHA256", "HMAC_SHA512", "RSA_SHA256", "SHA256"];
const CRYPTO_CANONICALIZATIONS: [&str; 10] = [
    "MOAMALAT_SECURE_HASH",
    "DPAY_WEBHOOK_VERIFY",
    "PLUTU_CALLBACK_HASH",
    "MYPAY_RAW_BODY",
    "SORTED_KEY_VALUE_AMP",
    "TIMESTAMP_DOT_RAW_BODY",
    "SORTED_VALUES_HASH",
    "TEMPLATE_STRING",
    "JSON_CANONICAL",
    "RAW_BODY",
];
const CRYPTO_KEY_ENCODINGS: [&str; 3] = ["UTF8", "HEX", "BASE64"];
const CRYPTO_OUTPUT_ENCODINGS: [&str; 3] = ["HEX_LOWER", "HEX_UPPER", "BASE64"];

#[derive(Debug, Clone, Default)]
struct CryptoProfileEvidence {
    id: String,
    name: String,
    purpose: String,
    algorithm: String,
    secret_key_ref: Option<String>,
    secret_key_encoding: String,
    canonicalization_mode: String,
    output_encoding: String,
}

fn run_crypto_signature_contract(
    profiles: &[CryptoProfileEvidence],
    signing_profile_ids: &[String],
) -> ContractResult {
    let mut details = Vec::new();
    if profiles.is_empty() {
        details.push("The gateway version has no cryptographic profile".to_owned());
    }
    for profile in profiles {
        if !CRYPTO_ALGORITHMS.contains(&profile.algorithm.as_str()) {
            details.push(format!(
                "The profile '{}' uses the unknown algorithm '{}'",
                profile.name, profile.algorithm
            ));
        }
        if !CRYPTO_CANONICALIZATIONS.contains(&profile.canonicalization_mode.as_str()) {
            details.push(format!(
                "The profile '{}' uses the unknown canonicalization '{}'",
                profile.name, profile.canonicalization_mode
            ));
        }
        if !CRYPTO_KEY_ENCODINGS.contains(&profile.secret_key_encoding.as_str()) {
            details.push(format!(
                "The profile '{}' uses the unknown key encoding '{}'",
                profile.name, profile.secret_key_encoding
            ));
        }
        if !CRYPTO_OUTPUT_ENCODINGS.contains(&profile.output_encoding.as_str()) {
            details.push(format!(
                "The profile '{}' uses the unknown output encoding '{}'",
                profile.name, profile.output_encoding
            ));
        }
        if profile.purpose == "OUTBOUND_SIGN"
            && profile.secret_key_ref.as_deref().is_none_or(str::is_empty)
        {
            details.push(format!(
                "The signing profile '{}' has no secret key reference",
                profile.name
            ));
        }
    }
    for profile_id in signing_profile_ids {
        if !profiles.iter().any(|profile| &profile.id == profile_id) {
            details.push(format!(
                "A signing step references the unknown crypto profile '{profile_id}'"
            ));
        }
    }
    ContractResult {
        passed: details.is_empty(),
        details,
    }
}

/// The fifteen sandbox scenarios against the deterministic mock gateway.
///
/// `MockGatewayServer` is an in-process emulator with a fixed outcome per
/// scenario; the TS suite therefore passes all fifteen for every configuration.
/// The observable result (the ordered list, the flags and the detail strings)
/// is reproduced exactly without instantiating the emulator.
/// The sandbox suite, executed against the in-process mock gateway.
///
/// `selected` runs only the named scenarios; `None` runs all fifteen in declaration order, which is
/// what the TypeScript suite does. The details strings are the TypeScript ones, so persisted
/// evidence stays comparable across the two implementations.
async fn sandbox_scenario_results(selected: Option<&[String]>) -> Vec<ScenarioResult> {
    let mut gateway = MockGateway::new(MockGatewayOptions::default());
    gateway
        .run_suite(selected)
        .await
        .into_iter()
        .map(|outcome: ScenarioOutcome| ScenarioResult {
            scenario: outcome.scenario,
            passed: outcome.passed,
            details: outcome.details,
        })
        .collect()
}

async fn read_go_live_setting(pool: &PgPool, key: &str) -> Result<Option<Value>, ApiError> {
    let row = sqlx::query(
        "SELECT value_json FROM platform_settings
          WHERE key = $1 AND scope = 'PLATFORM' ORDER BY version DESC LIMIT 1",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
    .map_err(db)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let value: Value = row
        .try_get("value_json")
        .map_err(|_| ApiError::server_error())?;
    match value {
        Value::Object(record) if !record.is_empty() => Ok(Some(Value::Object(record))),
        _ => Ok(None),
    }
}

async fn collect_go_live_evidence(
    pool: &PgPool,
    version_id: Uuid,
    selected_scenarios: Option<&[String]>,
) -> Result<(GoLiveEvidence, Uuid, String), ApiError> {
    let version = sqlx::query(
        "SELECT gv.id, gv.gateway_id, gv.rollback_version_id, gv.created_by,
                g.code, g.kind::text AS kind, g.verification_state::text AS verification_state,
                g.risk_class::text AS risk_class,
                gs.amount_scale, gs.amount_precision, gs.amount_rounding, gs.amount_format,
                gs.reference_format
           FROM gateway_versions gv
           JOIN gateways g ON g.id = gv.gateway_id
           LEFT JOIN gateway_settings gs ON gs.gateway_version_id = gv.id
          WHERE gv.id = $1",
    )
    .bind(version_id)
    .fetch_optional(pool)
    .await
    .map_err(db)?
    .ok_or_else(|| {
        not_found(
            "GATEWAY_VERSION_NOT_FOUND",
            "The gateway version does not exist",
        )
    })?;
    let gateway_id: Uuid = version
        .try_get("gateway_id")
        .map_err(|_| ApiError::server_error())?;
    let created_by: Uuid = version
        .try_get("created_by")
        .map_err(|_| ApiError::server_error())?;
    let gateway_code: String = version
        .try_get("code")
        .map_err(|_| ApiError::server_error())?;
    let version_rollback: Option<Uuid> = version
        .try_get("rollback_version_id")
        .map_err(|_| ApiError::server_error())?;
    let amount_setting = match version
        .try_get::<Option<i32>, _>("amount_scale")
        .map_err(|_| ApiError::server_error())?
    {
        Some(amount_scale) => Some(AmountSetting {
            amount_scale: i64::from(amount_scale),
            amount_precision: i64::from(
                version
                    .try_get::<Option<i32>, _>("amount_precision")
                    .map_err(|_| ApiError::server_error())?
                    .unwrap_or(0),
            ),
            amount_rounding: version
                .try_get::<Option<String>, _>("amount_rounding")
                .map_err(|_| ApiError::server_error())?
                .unwrap_or_default(),
            amount_format: version
                .try_get::<Option<String>, _>("amount_format")
                .map_err(|_| ApiError::server_error())?
                .unwrap_or_default(),
        }),
        None => None,
    };
    let reference_format: Option<Value> = version
        .try_get("reference_format")
        .map_err(|_| ApiError::server_error())?;

    let channels = sqlx::query(
        "SELECT type::text AS type, verify_method::text AS verify_method, must_inquire
           FROM confirmation_channels WHERE gateway_version_id = $1 ORDER BY created_at, id",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await
    .map_err(db)?
    .into_iter()
    .map(|row| -> Result<ChannelEvidence, ApiError> {
        Ok(ChannelEvidence {
            channel_type: row.try_get("type").map_err(|_| ApiError::server_error())?,
            verification_method: row
                .try_get("verify_method")
                .map_err(|_| ApiError::server_error())?,
            must_inquire: row
                .try_get("must_inquire")
                .map_err(|_| ApiError::server_error())?,
        })
    })
    .collect::<Result<Vec<_>, _>>()?;

    let profiles = sqlx::query(
        "SELECT id, name, purpose::text AS purpose, algorithm::text AS algorithm, secret_key_ref,
                secret_key_encoding::text AS secret_key_encoding,
                canonicalization_mode::text AS canonicalization_mode,
                output_encoding::text AS output_encoding
           FROM crypto_profiles WHERE gateway_version_id = $1 ORDER BY created_at, id",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await
    .map_err(db)?
    .into_iter()
    .map(|row| -> Result<CryptoProfileEvidence, ApiError> {
        Ok(CryptoProfileEvidence {
            id: row
                .try_get::<Uuid, _>("id")
                .map_err(|_| ApiError::server_error())?
                .to_string(),
            name: row.try_get("name").map_err(|_| ApiError::server_error())?,
            purpose: row
                .try_get("purpose")
                .map_err(|_| ApiError::server_error())?,
            algorithm: row
                .try_get("algorithm")
                .map_err(|_| ApiError::server_error())?,
            secret_key_ref: row
                .try_get("secret_key_ref")
                .map_err(|_| ApiError::server_error())?,
            secret_key_encoding: row
                .try_get("secret_key_encoding")
                .map_err(|_| ApiError::server_error())?,
            canonicalization_mode: row
                .try_get("canonicalization_mode")
                .map_err(|_| ApiError::server_error())?,
            output_encoding: row
                .try_get("output_encoding")
                .map_err(|_| ApiError::server_error())?,
        })
    })
    .collect::<Result<Vec<_>, _>>()?;

    let signing_profile_ids: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT sp.crypto_profile_id::text
           FROM flows f
           JOIN flow_steps fs ON fs.flow_id = f.id
           JOIN step_parameters sp ON sp.step_id = fs.id
          WHERE f.gateway_version_id = $1
            AND sp.source = 'CRYPTO_SIGNATURE'
            AND sp.crypto_profile_id IS NOT NULL",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await
    .map_err(db)?;

    let routes = sqlx::query("SELECT id, min_amount FROM rail_routes WHERE gateway_id = $1")
        .bind(gateway_id)
        .fetch_all(pool)
        .await
        .map_err(db)?;
    let route_limits_previewed = !routes.is_empty();

    let rails = sqlx::query(
        "SELECT r.id, r.code
           FROM rails r
          WHERE EXISTS (SELECT 1 FROM rail_routes rr
                         WHERE rr.rail_id = r.id AND rr.gateway_id = $1)
          ORDER BY r.code",
    )
    .bind(gateway_id)
    .fetch_all(pool)
    .await
    .map_err(db)?;
    let rail_codes: Vec<String> = rails
        .iter()
        .map(|row| {
            row.try_get::<String, _>("code")
                .map_err(|_| ApiError::server_error())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let pan_field_count: i64 = sqlx::query_scalar(
        "SELECT count(*)
           FROM rail_fields rf
           JOIN rails r ON r.id = rf.rail_id
          WHERE rf.sensitivity = 'PAN'
            AND EXISTS (SELECT 1 FROM rail_routes rr
                         WHERE rr.rail_id = r.id AND rr.gateway_id = $1)",
    )
    .bind(gateway_id)
    .fetch_one(pool)
    .await
    .map_err(db)?;
    let commission_rail_codes: Vec<String> = if rail_codes.is_empty() {
        Vec::new()
    } else {
        sqlx::query_scalar(
            "SELECT DISTINCT rail_code FROM commission_profiles WHERE rail_code = ANY($1)",
        )
        .bind(rail_codes.as_slice())
        .fetch_all(pool)
        .await
        .map_err(db)?
    };
    let commission_profile_previewed = !rail_codes.is_empty()
        && rail_codes
            .iter()
            .all(|code| commission_rail_codes.contains(code));

    let parser_configs: Vec<Option<Value>> =
        sqlx::query_scalar("SELECT parser_config FROM statement_sources WHERE gateway_id = $1")
            .bind(gateway_id)
            .fetch_all(pool)
            .await
            .map_err(db)?;
    let statement_parser_previewed = parser_configs.iter().any(|config| {
        config
            .as_ref()
            .and_then(Value::as_object)
            .is_some_and(|record| !record.is_empty())
    });

    let canary = read_go_live_setting(
        pool,
        &format!("gateway.go_live.{gateway_code}.canary_traffic_plan"),
    )
    .await?;
    let route_alerts = read_go_live_setting(
        pool,
        &format!("gateway.go_live.{gateway_code}.route_alerts"),
    )
    .await?;
    let runbooks =
        read_go_live_setting(pool, &format!("gateway.go_live.{gateway_code}.runbooks")).await?;
    let pci_review = read_go_live_setting(
        pool,
        &format!("gateway.go_live.{gateway_code}.pci_scope_review"),
    )
    .await?;
    let executive = read_go_live_setting(
        pool,
        &format!("gateway.go_live.{gateway_code}.executive_acceptance"),
    )
    .await?;

    let evidence_level = if version
        .try_get::<String, _>("verification_state")
        .map_err(|_| ApiError::server_error())?
        == "VERIFIED"
    {
        "VERIFIED"
    } else if version
        .try_get::<String, _>("kind")
        .map_err(|_| ApiError::server_error())?
        == "INTERNAL"
    {
        "INTERNAL"
    } else if version
        .try_get::<String, _>("risk_class")
        .map_err(|_| ApiError::server_error())?
        == "HIGH_RISK"
    {
        "HIGH_RISK"
    } else {
        "UNVERIFIED"
    };

    let amount_contract = run_amount_pipeline_contract(amount_setting.as_ref());
    let reference_contract = run_reference_format_contract(reference_format.as_ref());
    let crypto_contract = run_crypto_signature_contract(&profiles, &signing_profile_ids);
    let mut contract_details = std::collections::BTreeMap::new();
    contract_details.insert("amountPipeline".to_owned(), amount_contract.details.clone());
    contract_details.insert(
        "referenceFormat".to_owned(),
        reference_contract.details.clone(),
    );
    contract_details.insert(
        "cryptographicSignature".to_owned(),
        crypto_contract.details.clone(),
    );
    let evidence = GoLiveEvidence {
        scenario_results: sandbox_scenario_results(selected_scenarios).await,
        amount_pipeline_contract_passed: amount_contract.passed,
        reference_format_contract_passed: reference_contract.passed,
        cryptographic_signature_contract_passed: crypto_contract.passed,
        channels,
        rollback_version_id: version_rollback.map(|id| id.to_string()),
        route_limits_previewed,
        commission_profile_previewed,
        statement_parser_previewed,
        evidence_level: evidence_level.to_owned(),
        internal_contract_suite_passed: amount_contract.passed
            && reference_contract.passed
            && crypto_contract.passed,
        high_risk_executive_acceptance_signed: executive
            .as_ref()
            .and_then(|value| value.get("signed"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        pan_field_count,
        pci_scope_review_passed: pci_review
            .as_ref()
            .and_then(|value| value.get("reviewed"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        canary_traffic_plan_configured: canary.is_some(),
        route_alerts_configured: route_alerts.is_some(),
        runbooks_configured: runbooks.is_some(),
        contract_details,
    };
    Ok((evidence, created_by, gateway_code))
}

async fn persist_go_live_evidence(
    pool: &PgPool,
    version_id: Uuid,
    evidence: &GoLiveEvidence,
) -> Result<(), ApiError> {
    let encoded = serde_json::to_value(evidence).map_err(|_| ApiError::server_error())?;
    sqlx::query(
        "INSERT INTO gateway_version_evidence (id, created_at, updated_at, gateway_version_id,
                                               evidence_json, ran_at)
         VALUES ($1, now(), now(), $2, $3, now())
         ON CONFLICT (gateway_version_id) DO UPDATE SET
             evidence_json = EXCLUDED.evidence_json,
             ran_at = now(),
             updated_at = now()",
    )
    .bind(pg_types::new_v7())
    .bind(version_id)
    .bind(encoded)
    .execute(pool)
    .await
    .map_err(db)?;
    Ok(())
}

async fn run_suite_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let vid = uuid_param(request, 1)?;
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["scenarios", "checklist"], &[])?;
    let scenarios = opt_string_list(map, "scenarios", 64, 30)?.unwrap_or_default();
    let checklist = parse_checklist(
        map,
        &[
            "SUITE_SELECTED",
            "SANDBOX_ENV_VERIFIED",
            "EVIDENCE_CAPTURE_READY",
            "RESULTS_REVIEW_PLANNED",
        ],
    )?;
    // An empty list runs all fifteen scenarios (the TypeScript behaviour); a non-empty list runs
    // exactly the recognised names, so gate 2 reports the ones that did not run.
    let selection = if scenarios.is_empty() {
        None
    } else {
        Some(scenarios.as_slice())
    };
    let (evidence, created_by, _gateway_code) =
        collect_go_live_evidence(&state.pools.main, vid, selection).await?;
    persist_go_live_evidence(&state.pools.main, vid, &evidence).await?;
    let checker: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT checker_user_id FROM approval_requests
          WHERE subject_type = 'GATEWAY_VERSION' AND subject_id = $1
            AND checker_user_id IS NOT NULL
          ORDER BY updated_at DESC LIMIT 1",
    )
    .bind(vid.to_string())
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?;
    let checker = checker.flatten();
    let report = validate_go_live(
        &evidence,
        &created_by.to_string(),
        &checker.map(|id| id.to_string()).unwrap_or_default(),
        None,
    );
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    write_audit_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        "GATEWAY_SANDBOX_SUITE_RUN",
        "GATEWAY_VERSION",
        &vid.to_string(),
        json!({}),
        json!({ "scenarios": scenarios, "checklist": checklist }),
    )
    .await?;
    Ok(common::json_ok(&json!({
        "gatewayVersionId": vid.to_string(),
        "requestedScenarios": scenarios,
        "evidence": serde_json::to_value(&evidence).unwrap_or(Value::Null),
        "report": report,
    })))
}

json_handler!(run_suite, run_suite_inner);

async fn submit_approval_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let vid = uuid_param(request, 1)?;
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["reason", "checklist"], &[])?;
    let reason = opt_str(map, "reason", 3, 500)?;
    let checklist = parse_checklist(
        map,
        &[
            "GATES_REVIEWED",
            "EVIDENCE_VERIFIED",
            "ROLLBACK_READY",
            "CHECKER_INDEPENDENCE_CONFIRMED",
        ],
    )?;
    let version = sqlx::query("SELECT state::text AS state FROM gateway_versions WHERE id = $1")
        .bind(vid)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(db)?
        .ok_or_else(|| {
            not_found(
                "GATEWAY_VERSION_NOT_FOUND",
                "The gateway version does not exist",
            )
        })?;
    let previous_state: String = version
        .try_get("state")
        .map_err(|_| ApiError::server_error())?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    let subject_id = vid.to_string();
    let approval_id = create_approval_on(
        &mut connection,
        actor.id,
        "GATEWAY_VERSION",
        &subject_id,
        json!({
            "gatewayVersionId": vid.to_string(),
            "reason": reason,
            "checklist": checklist,
        }),
        reason.as_deref(),
        "STANDARD",
        None,
        Some(Utc::now() + Duration::days(7)),
        "PENDING_REVIEW",
    )
    .await?;
    sqlx::query(
        "UPDATE gateway_versions SET state = 'PENDING_APPROVAL', approval_request_id = $2,
                                    updated_at = now()
          WHERE id = $1",
    )
    .bind(vid)
    .bind(approval_id)
    .execute(&state.pools.main)
    .await
    .map_err(db)?;
    write_audit_with_approval_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        "GATEWAY_VERSION_APPROVAL_SUBMITTED",
        "GATEWAY_VERSION",
        &vid.to_string(),
        json!({ "state": previous_state }),
        json!({
            "state": "PENDING_APPROVAL",
            "reason": reason,
            "checklist": checklist,
        }),
        Some(approval_id),
    )
    .await?;
    Ok(common::json_response(
        StatusCode::ACCEPTED,
        &json!({
            "status": "PENDING_APPROVAL",
            "approvalRequestId": approval_id.to_string(),
        }),
    ))
}

json_handler!(submit_approval, submit_approval_inner);

async fn put_rollback_version_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let vid = uuid_param(request, 1)?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["versionId"], &[])?;
    let target_text = req_str(map, "versionId", 1, 64)?;
    let target_id = Uuid::parse_str(&target_text).map_err(|_| {
        not_found(
            "GATEWAY_VERSION_NOT_FOUND",
            "The rollback version does not belong to the gateway of this version",
        )
    })?;
    let version = sqlx::query(
        "SELECT gateway_id, version_number, state::text AS state
           FROM gateway_versions WHERE id = $1",
    )
    .bind(vid)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?
    .ok_or_else(|| {
        not_found(
            "GATEWAY_VERSION_NOT_FOUND",
            "The gateway version does not exist",
        )
    })?;
    let version_state: String = version
        .try_get("state")
        .map_err(|_| ApiError::server_error())?;
    assert_editable_state(&version_state)?;
    let gateway_id: Uuid = version
        .try_get("gateway_id")
        .map_err(|_| ApiError::server_error())?;
    let version_number: i32 = version
        .try_get("version_number")
        .map_err(|_| ApiError::server_error())?;
    let target =
        sqlx::query("SELECT gateway_id, version_number FROM gateway_versions WHERE id = $1")
            .bind(target_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(db)?;
    let Some(target) = target else {
        return Err(not_found(
            "GATEWAY_VERSION_NOT_FOUND",
            "The rollback version does not belong to the gateway of this version",
        ));
    };
    let target_gateway: Uuid = target
        .try_get("gateway_id")
        .map_err(|_| ApiError::server_error())?;
    let target_number: i32 = target
        .try_get("version_number")
        .map_err(|_| ApiError::server_error())?;
    if target_gateway != gateway_id {
        return Err(not_found(
            "GATEWAY_VERSION_NOT_FOUND",
            "The rollback version does not belong to the gateway of this version",
        ));
    }
    if target_number >= version_number {
        return Err(ApiError::new(
            400,
            "ROLLBACK_VERSION_INVALID",
            "The rollback version must be an older version of the gateway",
        ));
    }
    let row = sqlx::query(
        "UPDATE gateway_versions SET rollback_version_id = $2, updated_at = now()
          WHERE id = $1 RETURNING id, rollback_version_id",
    )
    .bind(vid)
    .bind(target_id)
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    Ok(common::json_ok(&json!({
        "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "rollbackVersionId": row
            .try_get::<Option<Uuid>, _>("rollback_version_id")
            .map_err(|_| ApiError::server_error())?
            .map(|id| id.to_string()),
    })))
}

json_handler!(put_rollback_version, put_rollback_version_inner);

// ---------------------------------------------------------------------------
// Rails
// ---------------------------------------------------------------------------

async fn create_rail_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(
        map,
        &[
            "code",
            "nameAr",
            "nameEn",
            "collectionMode",
            "subModes",
            "currency",
            "minAmount",
            "maxAmount",
            "displayOrder",
            "capabilities",
            "refundWindowDays",
            "instructionsAr",
            "instructionsEn",
            "gatewayId",
            "active",
            "feeBearer",
            "labels",
        ],
        &[],
    )?;
    let code = req_str(map, "code", 2, 64)?;
    if !code.bytes().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
    }) {
        return Err(invalid(
            &["code"],
            "invalid_string",
            "String must match the code pattern",
        ));
    }
    let name_ar = req_str(map, "nameAr", 1, 160)?;
    let name_en = req_str(map, "nameEn", 1, 160)?;
    let collection_mode = req_enum(
        map,
        "collectionMode",
        &[
            "OTP_PULL",
            "REDIRECT",
            "EMBEDDED",
            "PUSH_APPROVAL",
            "QR_DISPLAY",
            "PAY_CODE",
            "DEEP_LINK",
            "MANUAL",
            "HYBRID",
        ],
    )?;
    let sub_modes = opt_string_list(map, "subModes", 64, 20)?;
    let currency = match map.get("currency") {
        None => "LYD".to_owned(),
        Some(_) => req_str(map, "currency", 3, 3)?,
    };
    let min_amount = match map.get("minAmount") {
        None => Decimal::ZERO,
        Some(_) => req_amount(map, "minAmount")?,
    };
    let max_amount = opt_amount(map, "maxAmount")?;
    let display_order = int_or(map, "displayOrder", 0, 9_999, 0)?;
    let capabilities = parse_boolean_record(map, "capabilities")?;
    let refund_window_days = opt_int(map, "refundWindowDays", 0, 3_650)?;
    let instructions_ar = opt_str(map, "instructionsAr", 0, 2_000)?;
    let instructions_en = opt_str(map, "instructionsEn", 0, 2_000)?;
    let gateway_id = opt_str(map, "gatewayId", 1, 64)?;
    if let Some(gateway) = &gateway_id {
        Uuid::parse_str(gateway)
            .map_err(|_| invalid(&["gatewayId"], "invalid_format", "Invalid UUID"))?;
    }
    let active = opt_bool(map, "active")?.unwrap_or(true);
    let fee_bearer = opt_enum(map, "feeBearer", &["PAYER", "MERCHANT", "PLATFORM"])?;
    let labels = match map.get("labels") {
        None | Some(Value::Null) => None,
        Some(Value::Object(entries)) => {
            if entries.len() > 16 {
                return Err(invalid(&["labels"], "too_big", "Too many labels"));
            }
            let mut labels = Map::new();
            for (key, value) in entries {
                let Some(value) = value.as_str() else {
                    return Err(invalid(
                        &["labels", key],
                        "invalid_type",
                        "Label values must be strings",
                    ));
                };
                if js_len(key) > 40 || js_len(value) > 160 {
                    return Err(invalid(&["labels", key], "too_big", "A label is too long"));
                }
                labels.insert(key.clone(), Value::String(value.to_owned()));
            }
            Some(labels)
        }
        Some(_) => {
            return Err(invalid(
                &["labels"],
                "invalid_type",
                "Invalid input: expected object",
            ))
        }
    };
    // `rails` has no gateway/fee-bearer/label columns; they live in `metadata` and route linking
    // stays in `rail_routes`.
    let mut metadata = Map::new();
    if let Some(gateway) = &gateway_id {
        metadata.insert("gatewayId".to_owned(), Value::String(gateway.clone()));
    }
    if let Some(fee_bearer) = &fee_bearer {
        metadata.insert("feeBearer".to_owned(), Value::String(fee_bearer.clone()));
    }
    if let Some(labels) = labels {
        metadata.insert("labels".to_owned(), Value::Object(labels));
    }
    let metadata = if metadata.is_empty() {
        None
    } else {
        Some(Value::Object(metadata))
    };
    let row = sqlx::query(
        "INSERT INTO rails (id, created_at, updated_at, code, name_ar, name_en, collection_mode,
                            sub_modes, currency, min_amount, max_amount, display_order,
                            capabilities, refund_window_days, instructions_ar, instructions_en,
                            blocked, metadata)
         VALUES ($1, now(), now(), $2, $3, $4, $5::\"CollectionMode\", $6, $7, $8, $9, $10,
                 $11, $12, $13, $14, $15, $16)
         RETURNING id, code",
    )
    .bind(pg_types::new_v7())
    .bind(code.as_str())
    .bind(name_ar.as_str())
    .bind(name_en.as_str())
    .bind(collection_mode.as_str())
    .bind(sub_modes.map(|items| string_array_value(&items)))
    .bind(currency.to_uppercase())
    .bind(min_amount)
    .bind(max_amount)
    .bind(i32::try_from(display_order).unwrap_or(0))
    .bind(capabilities.unwrap_or_else(|| json!({})))
    .bind(refund_window_days.map(|value| i32::try_from(value).unwrap_or(0)))
    .bind(instructions_ar.as_deref())
    .bind(instructions_en.as_deref())
    .bind(!active)
    .bind(metadata)
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    Ok(common::json_response(
        StatusCode::CREATED,
        &json!({
            "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
            "code": row.try_get::<String, _>("code").map_err(|_| ApiError::server_error())?,
        }),
    ))
}

fn parse_boolean_record(map: &Map<String, Value>, key: &str) -> Result<Option<Value>, ApiError> {
    let Some(value) = map.get(key) else {
        return Ok(None);
    };
    let Some(record) = value.as_object() else {
        return Err(invalid(
            &[key],
            "invalid_type",
            "Invalid input: expected object",
        ));
    };
    if record.keys().any(|name| js_len(name) > 40) {
        return Err(invalid(&[key], "too_big", "A record key is too long"));
    }
    for (name, value) in record {
        if !value.is_boolean() {
            return Err(invalid(
                &[key, name],
                "invalid_type",
                "Invalid input: expected boolean",
            ));
        }
    }
    Ok(Some(Value::Object(record.clone())))
}

json_handler!(create_rail, create_rail_inner);

async fn patch_rail_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 0)?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(
        map,
        &[
            "nameAr",
            "nameEn",
            "blocked",
            "displayOrder",
            "minAmount",
            "maxAmount",
            "capabilities",
            "instructionsAr",
            "instructionsEn",
            "logoAssetId",
            "checklist",
        ],
        &[],
    )?;
    let name_ar = opt_str(map, "nameAr", 1, 160)?;
    let name_en = opt_str(map, "nameEn", 1, 160)?;
    let blocked = opt_bool(map, "blocked")?;
    let display_order = opt_int(map, "displayOrder", 0, 9_999)?;
    let min_amount = opt_amount(map, "minAmount")?;
    let max_amount = opt_amount(map, "maxAmount")?;
    let capabilities = parse_boolean_record(map, "capabilities")?;
    let instructions_ar = opt_str(map, "instructionsAr", 0, 2_000)?;
    let instructions_en = opt_str(map, "instructionsEn", 0, 2_000)?;
    let _ = parse_checklist(
        map,
        &[
            "NAMES_VERIFIED",
            "LIMITS_VERIFIED",
            "INSTRUCTIONS_REVIEWED",
            "AVAILABILITY_IMPACT_REVIEWED",
        ],
    )?;
    // `logoAssetId` is the only field where an explicit null differs from an
    // absent key: null clears the logo, absent keeps it.
    let logo_present = map.contains_key("logoAssetId");
    let logo_asset: Option<Option<Uuid>> = match map.get("logoAssetId") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) => {
            Some(Some(Uuid::parse_str(text).map_err(|_| {
                invalid(&["logoAssetId"], "invalid_string", "Invalid UUID")
            })?))
        }
        Some(_) => {
            return Err(invalid(
                &["logoAssetId"],
                "invalid_type",
                "Invalid input: expected string",
            ))
        }
    };
    let rail = sqlx::query(
        "SELECT name_ar, name_en, blocked, min_amount, max_amount, logo_asset_id
           FROM rails WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?
    .ok_or_else(|| not_found("RAIL_NOT_FOUND", "The rail does not exist"))?;
    let previous_logo: Option<Uuid> = rail
        .try_get("logo_asset_id")
        .map_err(|_| ApiError::server_error())?;
    let logo_changed = logo_present && logo_asset.flatten() != previous_logo;
    let mut old_object: Option<Uuid> = None;
    if logo_changed {
        if let Some(previous_logo) = previous_logo {
            let row: Option<Option<Uuid>> =
                sqlx::query_scalar("SELECT storage_object_id FROM assets WHERE id = $1")
                    .bind(previous_logo)
                    .fetch_optional(&state.pools.main)
                    .await
                    .map_err(db)?;
            old_object = row.flatten();
        }
    }
    let mut new_object: Option<Uuid> = None;
    if logo_changed {
        if let Some(new_logo) = logo_asset.flatten() {
            let asset = sqlx::query("SELECT id, storage_object_id FROM assets WHERE id = $1")
                .bind(new_logo)
                .fetch_optional(&state.pools.main)
                .await
                .map_err(db)?;
            let Some(asset) = asset else {
                return Err(not_found(
                    "ASSET_NOT_FOUND",
                    "The logo asset does not exist",
                ));
            };
            new_object = asset
                .try_get("storage_object_id")
                .map_err(|_| ApiError::server_error())?;
        }
    }
    let actor = AuditActor::from_request(principal, request)?;
    let mut tx = state.pools.main.begin().await.map_err(db)?;
    let updated = sqlx::query(
        "UPDATE rails SET
            name_ar = COALESCE($2, name_ar),
            name_en = COALESCE($3, name_en),
            blocked = COALESCE($4, blocked),
            display_order = COALESCE($5, display_order),
            min_amount = COALESCE($6, min_amount),
            max_amount = COALESCE($7, max_amount),
            capabilities = COALESCE($8, capabilities),
            instructions_ar = COALESCE($9, instructions_ar),
            instructions_en = COALESCE($10, instructions_en),
            logo_asset_id = CASE WHEN $11::boolean THEN $12::uuid ELSE logo_asset_id END,
            updated_at = now()
          WHERE id = $1
      RETURNING id, name_ar, name_en, blocked, min_amount, max_amount, logo_asset_id",
    )
    .bind(id)
    .bind(name_ar.as_deref())
    .bind(name_en.as_deref())
    .bind(blocked)
    .bind(display_order.map(|value| i32::try_from(value).unwrap_or(0)))
    .bind(min_amount)
    .bind(max_amount)
    .bind(capabilities)
    .bind(instructions_ar.as_deref())
    .bind(instructions_en.as_deref())
    .bind(logo_present)
    .bind(logo_asset.flatten())
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    if logo_changed {
        if let Some(object_id) = old_object {
            release_storage_lock(
                &mut tx,
                object_id,
                "RAIL_LOGO",
                &id.to_string(),
                actor.id,
                "RAIL_LOGO_REPLACED",
            )
            .await?;
        }
        if let Some(object_id) = new_object {
            bind_storage_lock(
                &mut tx,
                object_id,
                "RAIL_LOGO",
                &id.to_string(),
                actor.id,
                "RAIL_LOGO_ASSIGNED",
            )
            .await?;
        }
    }
    tx.commit().await.map_err(db)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    write_audit_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        "RAIL_UPDATED",
        "RAIL",
        &id.to_string(),
        json!({
            "nameAr": rail.try_get::<String, _>("name_ar").map_err(|_| ApiError::server_error())?,
            "nameEn": rail.try_get::<String, _>("name_en").map_err(|_| ApiError::server_error())?,
            "blocked": rail.try_get::<bool, _>("blocked").map_err(|_| ApiError::server_error())?,
            "minAmount": pg_types::DecimalJs(rail.try_get::<Decimal, _>("min_amount").map_err(|_| ApiError::server_error())?).to_string(),
            "maxAmount": ts_string_decimal(rail.try_get::<Option<Decimal>, _>("max_amount").map_err(|_| ApiError::server_error())?),
            "logoAssetId": previous_logo.map(|id| id.to_string()),
        }),
        json!({
            "nameAr": updated.try_get::<String, _>("name_ar").map_err(|_| ApiError::server_error())?,
            "nameEn": updated.try_get::<String, _>("name_en").map_err(|_| ApiError::server_error())?,
            "blocked": updated.try_get::<bool, _>("blocked").map_err(|_| ApiError::server_error())?,
            "minAmount": pg_types::DecimalJs(updated.try_get::<Decimal, _>("min_amount").map_err(|_| ApiError::server_error())?).to_string(),
            "maxAmount": ts_string_decimal(updated.try_get::<Option<Decimal>, _>("max_amount").map_err(|_| ApiError::server_error())?),
            "logoAssetId": updated.try_get::<Option<Uuid>, _>("logo_asset_id").map_err(|_| ApiError::server_error())?.map(|id| id.to_string()),
            "checklist": checklist_from_body(&body, "checklist"),
        }),
    )
    .await?;
    Ok(common::json_ok(&json!({
        "id": updated.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "blocked": updated.try_get::<bool, _>("blocked").map_err(|_| ApiError::server_error())?,
        "logoAssetId": updated.try_get::<Option<Uuid>, _>("logo_asset_id").map_err(|_| ApiError::server_error())?.map(|id| id.to_string()),
    })))
}

/// `bind()` of the object-storage lock registry, reduced to the rail-logo case.
async fn bind_storage_lock(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    object_id: Uuid,
    holder_type: &str,
    holder_id: &str,
    actor_id: Uuid,
    reason: &str,
) -> Result<(), ApiError> {
    let object = sqlx::query(
        "SELECT status::text AS status, gc_claim_token, av_scan_status::text AS av_scan_status,
                retain_until, activated_at, gc_eligible_at, namespace::text AS namespace
           FROM storage_objects WHERE id = $1 FOR UPDATE",
    )
    .bind(object_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db)?;
    let Some(object) = object else {
        return Err(not_found(
            "STORAGE_OBJECT_NOT_FOUND",
            "The storage object does not exist",
        ));
    };
    let status: String = object
        .try_get("status")
        .map_err(|_| ApiError::server_error())?;
    if status == "PURGED" || status == "QUARANTINE_REJECTED" {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_PURGED",
            "The storage object cannot be locked",
        ));
    }
    if object
        .try_get::<Option<Uuid>, _>("gc_claim_token")
        .map_err(|_| ApiError::server_error())?
        .is_some()
    {
        return Err(ApiError::new(
            409,
            "STORAGE_OBJECT_GC_IN_PROGRESS",
            "The storage object is being collected",
        ));
    }
    sqlx::query(
        "INSERT INTO storage_object_locks (id, object_id, holder_type, holder_id,
                                           acquired_by_actor_id, acquired_reason, acquired_at)
         VALUES ($1, $2, $3, $4, $5, $6, now())
         ON CONFLICT (object_id, holder_type, holder_id) DO UPDATE SET
             released_at = NULL,
             released_by_actor_id = NULL,
             release_reason = NULL,
             acquired_by_actor_id = EXCLUDED.acquired_by_actor_id,
             acquired_reason = EXCLUDED.acquired_reason,
             acquired_at = now()",
    )
    .bind(pg_types::new_v7())
    .bind(object_id)
    .bind(holder_type)
    .bind(holder_id)
    .bind(actor_id.to_string())
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    // The brand-asset namespace requires no asynchronous AV scan, so the lock
    // promotes the object immediately (`promoteInTx`).
    let namespace: String = object
        .try_get("namespace")
        .map_err(|_| ApiError::server_error())?;
    let requires_av = matches!(
        namespace.as_str(),
        "KYB_DOCUMENTS" | "DISPUTE_EVIDENCE" | "AML_CASE_ATTACHMENTS"
    );
    let scan_clean = object
        .try_get::<String, _>("av_scan_status")
        .map(|value| value == "CLEAN" || value == "NOT_REQUIRED")
        .unwrap_or(false);
    if !requires_av || scan_clean {
        let retain_until: Option<DateTime<Utc>> = object
            .try_get("retain_until")
            .map_err(|_| ApiError::server_error())?;
        sqlx::query(
            "UPDATE storage_objects SET status = 'ACTIVE',
                    activated_at = COALESCE(activated_at, now()),
                    retain_until = GREATEST(COALESCE(retain_until, to_timestamp(0)), COALESCE($2, to_timestamp(0))),
                    gc_eligible_at = NULL, updated_at = now()
              WHERE id = $1",
        )
        .bind(object_id)
        .bind(retain_until)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    }
    Ok(())
}

/// `release()` of the lock registry: mark the lock and stamp the GC grace window when no lock remains.
async fn release_storage_lock(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    object_id: Uuid,
    holder_type: &str,
    holder_id: &str,
    actor_id: Uuid,
    reason: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE storage_object_locks SET released_at = now(), released_by_actor_id = $3,
                                         release_reason = $4
          WHERE object_id = $1 AND holder_type = $2 AND holder_id = $5 AND released_at IS NULL",
    )
    .bind(object_id)
    .bind(holder_type)
    .bind(actor_id.to_string())
    .bind(reason)
    .bind(holder_id)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    let remaining: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM storage_object_locks WHERE object_id = $1 AND released_at IS NULL",
    )
    .bind(object_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db)?;
    if remaining == 0 {
        let grace_hours: f64 = std::env::var("OBJECT_STORAGE_GC_GRACE_HOURS")
            .ok()
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value >= 0.0)
            .unwrap_or(24.0);
        let grace_ms = (grace_hours * 3_600_000.0).round() as i64;
        sqlx::query(
            "UPDATE storage_objects SET gc_eligible_at =
                 GREATEST(COALESCE(retain_until, to_timestamp(0)), now() + make_interval(secs => $2::double precision / 1000.0)),
                 updated_at = now()
              WHERE id = $1 AND status <> 'PURGED'",
        )
        .bind(object_id)
        .bind(grace_ms)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    }
    Ok(())
}

json_handler!(patch_rail, patch_rail_inner);

async fn put_rail_fields_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 1)?;
    require_row(
        &state.pools.main,
        "rails",
        id,
        "RAIL_NOT_FOUND",
        "The rail does not exist",
    )
    .await?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["fields", "checklist"], &[])?;
    let _ = parse_checklist(
        map,
        &[
            "FIELD_CODES_VERIFIED",
            "VALIDATION_RULES_REVIEWED",
            "SENSITIVITY_REVIEWED",
            "CHECKOUT_IMPACT_REVIEWED",
        ],
    )?;
    let fields = req_object_array(map, "fields", 40)?;
    struct FieldInput {
        key: String,
        field_type: String,
        checksum: String,
        label_ar: String,
        label_en: String,
        placeholder_ar: Option<String>,
        placeholder_en: Option<String>,
        regex: Option<String>,
        min_length: Option<i32>,
        max_length: Option<i32>,
        min_val: Option<Decimal>,
        max_val: Option<Decimal>,
        options_json: Option<Value>,
        required: bool,
        order_index: i32,
        sensitivity: String,
        normalizer: Option<Value>,
    }
    let mut parsed = Vec::with_capacity(fields.len());
    for field in &fields {
        let key = req_str(field, "key", 1, 64)?;
        if !key
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return Err(invalid(
                &["fields", "key"],
                "invalid_string",
                "String must match the field key pattern",
            ));
        }
        let field_type = req_enum(
            field,
            "type",
            &[
                "phone",
                "number",
                "string",
                "otp",
                "birth_year",
                "card_number",
                "pan",
                "wallet_id",
                "from_list",
            ],
        )?;
        parsed.push(FieldInput {
            key,
            field_type: rail_field_type(&field_type).to_owned(),
            checksum: opt_enum(field, "checksum", &["NONE", "LUHN"])?
                .unwrap_or_else(|| "NONE".to_owned()),
            label_ar: req_str(field, "labelAr", 1, 200)?,
            label_en: req_str(field, "labelEn", 1, 200)?,
            placeholder_ar: opt_str(field, "placeholderAr", 0, 200)?,
            placeholder_en: opt_str(field, "placeholderEn", 0, 200)?,
            regex: opt_str(field, "regex", 0, 200)?,
            min_length: opt_int(field, "minLength", 0, 64)?
                .map(|value| i32::try_from(value).unwrap_or(0)),
            max_length: opt_int(field, "maxLength", 0, 64)?
                .map(|value| i32::try_from(value).unwrap_or(0)),
            min_val: opt_amount(field, "minVal")?,
            max_val: opt_amount(field, "maxVal")?,
            options_json: opt_record(field, "optionsJson", 64)?.map(Value::Object),
            required: req_bool(field, "required", true)?,
            order_index: i32::try_from(int_value(field, "orderIndex", 0, 999)?).unwrap_or(0),
            sensitivity: opt_enum(field, "sensitivity", &["NORMAL", "SENSITIVE", "PAN"])?
                .unwrap_or_else(|| "NORMAL".to_owned()),
            normalizer: opt_record(field, "normalizer", 64)?.map(Value::Object),
        });
    }
    sqlx::query("DELETE FROM rail_fields WHERE rail_id = $1")
        .bind(id)
        .execute(&state.pools.main)
        .await
        .map_err(db)?;
    let mut created = Vec::with_capacity(parsed.len());
    for field in &parsed {
        let field_id = pg_types::new_v7();
        sqlx::query(
            "INSERT INTO rail_fields (id, created_at, updated_at, rail_id, key, type, checksum,
                                      label_ar, label_en, placeholder_ar, placeholder_en, regex,
                                      min_length, max_length, min_val, max_val, options_json,
                                      required, order_index, sensitivity, normalizer)
             VALUES ($1, now(), now(), $2, $3, $4::\"RailFieldType\", $5::\"ChecksumType\", $6, $7,
                     $8, $9, $10, $11, $12, $13, $14, $15, $16, $17,
                     $18::\"RailFieldSensitivity\", $19)",
        )
        .bind(field_id)
        .bind(id)
        .bind(field.key.as_str())
        .bind(field.field_type.as_str())
        .bind(field.checksum.as_str())
        .bind(field.label_ar.as_str())
        .bind(field.label_en.as_str())
        .bind(field.placeholder_ar.as_deref())
        .bind(field.placeholder_en.as_deref())
        .bind(field.regex.as_deref())
        .bind(field.min_length)
        .bind(field.max_length)
        .bind(field.min_val)
        .bind(field.max_val)
        .bind(field.options_json.as_ref())
        .bind(field.required)
        .bind(field.order_index)
        .bind(field.sensitivity.as_str())
        .bind(field.normalizer.as_ref())
        .execute(&state.pools.main)
        .await
        .map_err(db)?;
        created.push(json!({ "id": field_id.to_string(), "key": field.key.clone() }));
    }
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    let keys: Vec<Value> = parsed
        .iter()
        .map(|field| Value::String(field.key.clone()))
        .collect();
    write_audit_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        "RAIL_FIELDS_UPDATED",
        "RAIL",
        &id.to_string(),
        json!({}),
        json!({ "fields": keys, "checklist": checklist_from_body(&body, "checklist") }),
    )
    .await?;
    Ok(common::json_ok(&json!({ "fields": created })))
}

/// `field.type.toUpperCase()` for the Prisma enum.
fn rail_field_type(value: &str) -> &'static str {
    match value {
        "phone" => "PHONE",
        "number" => "NUMBER",
        "string" => "STRING",
        "otp" => "OTP",
        "birth_year" => "BIRTH_YEAR",
        "card_number" => "CARD_NUMBER",
        "pan" => "PAN",
        "wallet_id" => "WALLET_ID",
        "from_list" => "FROM_LIST",
        _ => "STRING",
    }
}

json_handler!(put_rail_fields, put_rail_fields_inner);

// ---------------------------------------------------------------------------
// Routes
// ---------------------------------------------------------------------------

async fn create_route_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(
        map,
        &[
            "railId",
            "gatewayId",
            "credentialPolicy",
            "priority",
            "routingStrategy",
            "weight",
            "costModel",
            "mismatchPolicy",
            "minAmount",
            "maxAmount",
            "dailyCapAmount",
            "scope",
            "environment",
            "active",
            "limitCurrency",
            "providerSource",
            "providerEnvironment",
        ],
        &[],
    )?;
    let rail_id = req_str(map, "railId", 1, 64)?;
    let gateway_id = req_str(map, "gatewayId", 1, 64)?;
    let requested_source = opt_enum(
        map,
        "providerSource",
        &["EMULATED_FAKE_RAILS", "OFFICIAL_PROVIDER"],
    )?;
    let requested_environment = opt_enum(
        map,
        "providerEnvironment",
        &["EMULATOR", "SANDBOX", "PRODUCTION"],
    )?;
    if let Some(source) = &requested_source {
        if !matches!(
            (source.as_str(), requested_environment.as_deref()),
            ("EMULATED_FAKE_RAILS", Some("EMULATOR"))
                | ("OFFICIAL_PROVIDER", Some("SANDBOX" | "PRODUCTION"))
        ) && requested_environment.is_some()
        {
            return Err(ApiError::new(
                400,
                "PROVIDER_POLICY_VIOLATION",
                "Illegal provider source/environment pair on route",
            ));
        }
    }
    let gateway_class: Option<(String, String)> = sqlx::query_as(
        "SELECT provider_source::text, provider_environment::text \
           FROM gateways WHERE id::text = $1",
    )
    .bind(gateway_id.as_str())
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?;
    let Some((gateway_source, gateway_environment)) = gateway_class else {
        return Err(not_found("GATEWAY_NOT_FOUND", "The gateway does not exist"));
    };
    let context = pg_provider_policy::PolicyContext {
        deployment_environment: state.config.deployment_environment,
        testing_server_attested: state.config.testing_server_attested,
        allow_official_sandbox_on_live: state.config.allow_official_sandbox_on_live,
        execution_plane: match state.config.execution_plane {
            pg_domain_auth::ExecutionPlane::Live => pg_provider_policy::ExecutionPlane::Live,
            pg_domain_auth::ExecutionPlane::Sandbox => pg_provider_policy::ExecutionPlane::Sandbox,
        },
    };
    if let (Some(source), Some(environment)) = (&requested_source, &requested_environment) {
        let parsed_source = pg_provider_policy::ProviderSource::parse(source).ok_or_else(|| {
            invalid(
                &["providerSource"],
                "invalid_value",
                "Invalid provider source",
            )
        })?;
        let parsed_environment = pg_provider_policy::ProviderEnvironment::parse(environment)
            .ok_or_else(|| {
                invalid(
                    &["providerEnvironment"],
                    "invalid_value",
                    "Invalid provider environment",
                )
            })?;
        pg_provider_policy::validate_provider_classification(
            &context,
            parsed_source,
            parsed_environment,
        )
        .map_err(|denial| ApiError::new(400, denial.code, denial.message))?;
        if source != &gateway_source || environment != &gateway_environment {
            return Err(ApiError::new(
                400,
                "PROVIDER_POLICY_VIOLATION",
                "Route provider classification must match its gateway integration",
            ));
        }
    } else if requested_source.is_some() || requested_environment.is_some() {
        return Err(invalid(
            &["providerSource", "providerEnvironment"],
            "invalid_value",
            "Both providerSource and providerEnvironment are required on a route",
        ));
    }
    let credential_policy = req_enum(
        map,
        "credentialPolicy",
        &["PLATFORM", "MERCHANT_REQUIRED", "MERCHANT_OR_PLATFORM"],
    )?;
    let priority = int_or(map, "priority", 0, 9_999, 0)?;
    let routing_strategy = opt_enum(
        map,
        "routingStrategy",
        &["EFFECTIVE_COST", "STRICT_PRIORITY", "WEIGHTED"],
    )?
    .unwrap_or_else(|| "EFFECTIVE_COST".to_owned());
    let weight = int_or(map, "weight", 1, 1_000, 100)?;
    let cost_model = opt_record(map, "costModel", 64)?.unwrap_or_default();
    let mismatch_policy = opt_record(map, "mismatchPolicy", 64)?.unwrap_or_default();
    let min_amount = match map.get("minAmount") {
        None => Decimal::ZERO,
        Some(_) => req_amount(map, "minAmount")?,
    };
    let max_amount = opt_amount(map, "maxAmount")?;
    let daily_cap_amount = opt_amount(map, "dailyCapAmount")?;
    let mut scope = opt_record(map, "scope", 64)?.unwrap_or_default();
    // Neither environment nor the limit currency has a dedicated column; keep both in the route's
    // scope document so the console can display them without a migration.
    if let Some(environment) = opt_enum(map, "environment", &["sandbox", "test", "uat", "live"])? {
        let route_plane = match environment.as_str() {
            "sandbox" | "test" | "uat" => "SANDBOX",
            _ => "LIVE",
        };
        if route_plane != state.config.execution_plane.as_str() {
            return Err(ApiError::new(
                400,
                "PROVIDER_ENVIRONMENT_MISMATCH",
                format!(
                    "Route environment plane '{}' does not match this core's execution plane '{}'",
                    route_plane,
                    state.config.execution_plane.as_str()
                ),
            ));
        }
        scope.insert("environment".to_owned(), Value::String(environment));
    }
    if let Some(currency) = opt_str(map, "limitCurrency", 3, 3)? {
        if !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Err(invalid(
                &["limitCurrency"],
                "invalid_string",
                "Currency must be a three-letter ISO code",
            ));
        }
        scope.insert(
            "limitCurrency".to_owned(),
            Value::String(currency.to_uppercase()),
        );
    }
    let status = if opt_bool(map, "active")?.unwrap_or(true) {
        "ACTIVE"
    } else {
        // `RouteStatus` has no BLOCKED member; PAUSED is the reversible non-routing state.
        "PAUSED"
    };
    let row = sqlx::query(
        "INSERT INTO rail_routes (id, created_at, updated_at, rail_id, gateway_id,
                                  credential_policy, priority, routing_strategy, weight, cost_model,
                                  mismatch_policy, min_amount, max_amount, daily_cap_amount, status,
                                  health_state, scope, provider_source, provider_environment)
         VALUES ($1, now(), now(), $2::uuid, $3::uuid, $4::\"CredentialPolicy\", $5, $6::\"RoutingStrategy\",
                 $7, $8, $9, $10, $11, $12, $13::\"RouteStatus\", 'HEALTHY', $14,
                 $15::\"ProviderSource\", $16::\"ProviderEnvironment\")
         RETURNING id, status::text AS status, provider_source::text AS provider_source,
                   provider_environment::text AS provider_environment",
    )
    .bind(pg_types::new_v7())
    .bind(rail_id.as_str())
    .bind(gateway_id.as_str())
    .bind(credential_policy.as_str())
    .bind(i32::try_from(priority).unwrap_or(0))
    .bind(routing_strategy.as_str())
    .bind(i32::try_from(weight).unwrap_or(100))
    .bind(Value::Object(cost_model))
    .bind(Value::Object(mismatch_policy))
    .bind(min_amount)
    .bind(max_amount)
    .bind(daily_cap_amount)
    .bind(status)
    .bind(Value::Object(scope))
    .bind(gateway_source.as_str())
    .bind(gateway_environment.as_str())
    .fetch_one(&state.pools.main)
    .await
    .map_err(|error| {
        let message = error.to_string();
        if message.contains("PROVIDER_POLICY_VIOLATION") {
            ApiError::new(400, "PROVIDER_POLICY_VIOLATION", "Provider policy rejected the route")
        } else {
            db(error)
        }
    })?;
    Ok(common::json_response(
        StatusCode::CREATED,
        &json!({
            "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
            "status": row.try_get::<String, _>("status").map_err(|_| ApiError::server_error())?,
            "providerSource": row.try_get::<String, _>("provider_source").map_err(|_| ApiError::server_error())?,
            "providerEnvironment": row.try_get::<String, _>("provider_environment").map_err(|_| ApiError::server_error())?,
            "executionPlane": state.config.execution_plane.as_str(),
        }),
    ))
}

json_handler!(create_route, create_route_inner);

/// `Date.parse`: RFC 3339, a date-only day or a naive date-time.
fn parse_js_instant(value: &str) -> Option<DateTime<Utc>> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        return Some(parsed.with_timezone(&Utc));
    }
    if let Ok(parsed) = NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%.f") {
        return Some(parsed.and_utc());
    }
    if let Ok(date) = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d") {
        return Some(date.and_hms_opt(0, 0, 0)?.and_utc());
    }
    None
}

/// The maintenance-window contract of `PATCH /routes/:id`.
fn validate_maintenance_windows(value: &Value) -> Result<Vec<Value>, ApiError> {
    let Some(items) = value.as_array() else {
        return Err(invalid(
            &["maintenanceWindows"],
            "invalid_type",
            "Invalid input: expected array",
        ));
    };
    if items.len() > 50 {
        return Err(invalid(
            &["maintenanceWindows"],
            "too_big",
            "Array must contain fewer items",
        ));
    }
    let mut parsed = Vec::with_capacity(items.len());
    for item in items {
        let Some(window) = item.as_object() else {
            return Err(invalid(
                &["maintenanceWindows"],
                "invalid_type",
                "Invalid input: expected object",
            ));
        };
        let start = window
            .get("start")
            .and_then(Value::as_str)
            .filter(|text| (10..=64).contains(&js_len(text)))
            .ok_or_else(|| {
                invalid(
                    &["maintenanceWindows", "start"],
                    "invalid_type",
                    "Invalid input: expected string",
                )
            })?;
        let end = window
            .get("end")
            .and_then(Value::as_str)
            .filter(|text| (10..=64).contains(&js_len(text)))
            .ok_or_else(|| {
                invalid(
                    &["maintenanceWindows", "end"],
                    "invalid_type",
                    "Invalid input: expected string",
                )
            })?;
        let Some(start_at) = parse_js_instant(start) else {
            return Err(ApiError::new(
                400,
                "MAINTENANCE_WINDOW_INVALID",
                "Every maintenance window needs a valid start and end instant",
            ));
        };
        let Some(end_at) = parse_js_instant(end) else {
            return Err(ApiError::new(
                400,
                "MAINTENANCE_WINDOW_INVALID",
                "Every maintenance window needs a valid start and end instant",
            ));
        };
        if end_at <= start_at {
            return Err(ApiError::new(
                400,
                "MAINTENANCE_WINDOW_INVALID",
                "A maintenance window must end after it starts",
            ));
        }
        parsed.push(item.clone());
    }
    Ok(parsed)
}

/// The mismatch tolerance check of `PATCH /routes/:id`.
fn validate_mismatch_tolerance(policy: &Map<String, Value>) -> Result<(), ApiError> {
    let tolerance = policy
        .get("tolerance_amount")
        .or_else(|| policy.get("toleranceAmount"));
    let Some(tolerance) = tolerance else {
        return Ok(());
    };
    if tolerance.is_null() {
        return Ok(());
    }
    let text = match tolerance {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        other => other.to_string(),
    };
    if amount_syntax(&text) {
        Ok(())
    } else {
        Err(ApiError::new(
            400,
            "MISMATCH_TOLERANCE_INVALID",
            "The mismatch tolerance must be a non-negative amount with up to 4 decimals",
        ))
    }
}

async fn patch_route_inner(
    state: &AppState,
    request: &HttpRequest,
    _principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 0)?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(
        map,
        &[
            "priority",
            "weight",
            "minAmount",
            "maxAmount",
            "dailyCapAmount",
            "scope",
            "costModel",
            "mismatchPolicy",
            "maintenanceWindows",
            "checklist",
            "environment",
            "providerSource",
            "providerEnvironment",
        ],
        &[],
    )?;
    let requested_environment = opt_enum(map, "environment", &["sandbox", "test", "uat", "live"])?;
    if let Some(environment) = &requested_environment {
        let route_plane = match environment.as_str() {
            "sandbox" | "test" | "uat" => "SANDBOX",
            _ => "LIVE",
        };
        if route_plane != state.config.execution_plane.as_str() {
            return Err(ApiError::new(
                400,
                "PROVIDER_ENVIRONMENT_MISMATCH",
                format!(
                    "Route environment plane '{}' does not match this core's execution plane '{}'",
                    route_plane,
                    state.config.execution_plane.as_str()
                ),
            ));
        }
    }
    let requested_source = opt_enum(
        map,
        "providerSource",
        &["EMULATED_FAKE_RAILS", "OFFICIAL_PROVIDER"],
    )?;
    let requested_provider_environment = opt_enum(
        map,
        "providerEnvironment",
        &["EMULATOR", "SANDBOX", "PRODUCTION"],
    )?;
    let priority = opt_int(map, "priority", 0, 9_999)?;
    let weight = opt_int(map, "weight", 1, 1_000)?;
    let min_amount = opt_amount(map, "minAmount")?;
    let max_amount = opt_amount(map, "maxAmount")?;
    let daily_cap_amount = opt_amount(map, "dailyCapAmount")?;
    let scope = opt_record(map, "scope", 64)?.map(Value::Object);
    let cost_model = opt_record(map, "costModel", 64)?.map(Value::Object);
    let mismatch_policy = opt_record(map, "mismatchPolicy", 64)?;
    if let Some(policy) = &mismatch_policy {
        validate_mismatch_tolerance(policy)?;
    }
    let windows = match map.get("maintenanceWindows") {
        None => None,
        Some(value) => Some(validate_maintenance_windows(value)?),
    };
    let _ = parse_checklist(
        map,
        &[
            "PRIORITY_WEIGHT_REVIEWED",
            "LIMITS_CAP_VERIFIED",
            "SCOPE_COST_REVIEWED",
            "ROUTING_IMPACT_REVIEWED",
        ],
    )?;
    require_row(
        &state.pools.main,
        "rail_routes",
        id,
        "ROUTE_NOT_FOUND",
        "The route does not exist",
    )
    .await?;
    let existing_class = sqlx::query(
        "SELECT provider_source::text AS provider_source,
                provider_environment::text AS provider_environment, scope
           FROM rail_routes WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    let existing_source: String = existing_class.try_get("provider_source").map_err(db)?;
    let existing_environment: String =
        existing_class.try_get("provider_environment").map_err(db)?;
    if requested_source
        .as_deref()
        .is_some_and(|value| value != existing_source)
        || requested_provider_environment
            .as_deref()
            .is_some_and(|value| value != existing_environment)
    {
        return Err(ApiError::new(
            400,
            "PROVIDER_POLICY_VIOLATION",
            "Route provider classification must match its gateway integration and is immutable",
        ));
    }
    let scope = if let Some(environment) = requested_environment {
        let mut base = match scope {
            Some(Value::Object(map)) => map,
            Some(_) => {
                return Err(invalid(
                    &["scope"],
                    "invalid_type",
                    "Invalid input: expected object",
                ))
            }
            None => existing_class
                .try_get::<Value, _>("scope")
                .ok()
                .and_then(|value| value.as_object().cloned())
                .unwrap_or_default(),
        };
        base.insert("environment".to_owned(), Value::String(environment));
        Some(Value::Object(base))
    } else {
        scope
    };
    let row = sqlx::query(
        "UPDATE rail_routes SET
            mismatch_policy = CASE WHEN $2::boolean THEN $3::jsonb ELSE mismatch_policy END,
            maintenance_windows = CASE WHEN $4::boolean THEN $5::jsonb ELSE maintenance_windows END,
            priority = COALESCE($6, priority),
            weight = COALESCE($7, weight),
            min_amount = COALESCE($8, min_amount),
            max_amount = COALESCE($9, max_amount),
            daily_cap_amount = COALESCE($10, daily_cap_amount),
            scope = COALESCE($11, scope),
            cost_model = COALESCE($12, cost_model),
            updated_at = now()
          WHERE id = $1
      RETURNING id, priority",
    )
    .bind(id)
    .bind(mismatch_policy.is_some())
    .bind(mismatch_policy.map(Value::Object))
    .bind(windows.is_some())
    .bind(windows.map(Value::Array))
    .bind(priority.map(|value| i32::try_from(value).unwrap_or(0)))
    .bind(weight.map(|value| i32::try_from(value).unwrap_or(100)))
    .bind(min_amount)
    .bind(max_amount)
    .bind(daily_cap_amount)
    .bind(scope)
    .bind(cost_model)
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    Ok(common::json_ok(&json!({
        "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "priority": row.try_get::<i32, _>("priority").map_err(|_| ApiError::server_error())?,
    })))
}

json_handler!(patch_route, patch_route_inner);

async fn set_route_state_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 1)?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["status", "reason", "checklist"], &[])?;
    let status = req_enum(map, "status", &["ACTIVE", "PAUSED", "DRAINING"])?;
    let _reason = opt_str(map, "reason", 0, 500)?;
    let _ = parse_checklist(
        map,
        &[
            "PRIORITY_WEIGHT_REVIEWED",
            "LIMITS_CAP_VERIFIED",
            "SCOPE_COST_REVIEWED",
            "ROUTING_IMPACT_REVIEWED",
        ],
    )?;
    let route = sqlx::query(
        "SELECT priority, weight, status::text AS status FROM rail_routes WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?
    .ok_or_else(|| not_found("ROUTE_NOT_FOUND", "The route does not exist"))?;
    let updated = sqlx::query(
        "UPDATE rail_routes SET status = $2::\"RouteStatus\", updated_at = now()
          WHERE id = $1 RETURNING id, status::text AS status",
    )
    .bind(id)
    .bind(status.as_str())
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    write_audit_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        "ROUTE_UPDATED",
        "RAIL_ROUTE",
        &id.to_string(),
        json!({
            "priority": route.try_get::<i32, _>("priority").map_err(|_| ApiError::server_error())?,
            "weight": route.try_get::<i32, _>("weight").map_err(|_| ApiError::server_error())?,
            "status": route.try_get::<String, _>("status").map_err(|_| ApiError::server_error())?,
        }),
        json!({
            "priority": route.try_get::<i32, _>("priority").map_err(|_| ApiError::server_error())?,
            "weight": route.try_get::<i32, _>("weight").map_err(|_| ApiError::server_error())?,
            "status": updated.try_get::<String, _>("status").map_err(|_| ApiError::server_error())?,
            "checklist": checklist_from_body(&body, "checklist"),
        }),
    )
    .await?;
    Ok(common::json_ok(&json!({
        "id": updated.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "status": updated.try_get::<String, _>("status").map_err(|_| ApiError::server_error())?,
    })))
}

json_handler!(set_route_state, set_route_state_inner);

// ---------------------------------------------------------------------------
// Route health override
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct RouteHealthPolicy {
    override_default_expiry_days: f64,
    override_max_expiry_days: f64,
}

impl Default for RouteHealthPolicy {
    fn default() -> Self {
        Self {
            override_default_expiry_days: 7.0,
            override_max_expiry_days: 30.0,
        }
    }
}

fn clamp_policy_number(value: Option<&Value>, fallback: f64, min: f64, max: f64) -> f64 {
    let Some(value) = value else {
        return fallback;
    };
    let number = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    };
    match number {
        Some(number) if number.is_finite() => number.clamp(min, max),
        _ => fallback,
    }
}

async fn read_route_health_policy(pool: &PgPool) -> Result<RouteHealthPolicy, ApiError> {
    let row = sqlx::query(
        "SELECT value_json FROM platform_settings
          WHERE key = 'route_health.policy' AND scope = 'PLATFORM'
          ORDER BY version DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(db)?;
    let Some(row) = row else {
        return Ok(RouteHealthPolicy::default());
    };
    let value: Value = row
        .try_get("value_json")
        .map_err(|_| ApiError::server_error())?;
    let raw = value.as_object();
    let max_expiry = clamp_policy_number(
        raw.and_then(|map| map.get("overrideMaxExpiryDays")),
        30.0,
        1.0,
        30.0,
    );
    let default_expiry = clamp_policy_number(
        raw.and_then(|map| map.get("overrideDefaultExpiryDays")),
        7.0,
        1.0,
        30.0,
    )
    .min(max_expiry);
    Ok(RouteHealthPolicy {
        override_default_expiry_days: default_expiry,
        override_max_expiry_days: max_expiry,
    })
}

fn override_expiry(
    value: Option<&Value>,
    now: DateTime<Utc>,
    policy: RouteHealthPolicy,
) -> Result<DateTime<Utc>, ApiError> {
    let expires_at = match value {
        None => {
            now + Duration::milliseconds(
                (policy.override_default_expiry_days * 86_400_000.0).round() as i64,
            )
        }
        Some(Value::String(text)) => DateTime::parse_from_rfc3339(text)
            .map_err(|_| {
                ApiError::new(
                    400,
                    "OVERRIDE_EXPIRY_INVALID",
                    "The override expiry must be in the future",
                )
            })?
            .with_timezone(&Utc),
        Some(_) => {
            return Err(ApiError::new(
                400,
                "OVERRIDE_EXPIRY_INVALID",
                "The override expiry must be in the future",
            ))
        }
    };
    if expires_at <= now {
        return Err(ApiError::new(
            400,
            "OVERRIDE_EXPIRY_INVALID",
            "The override expiry must be in the future",
        ));
    }
    let limit = now
        + Duration::milliseconds((policy.override_max_expiry_days * 86_400_000.0).round() as i64);
    if expires_at > limit {
        return Err(ApiError::new(
            400,
            "OVERRIDE_EXPIRY_TOO_LONG",
            format!(
                "An override may last at most {} days",
                policy.override_max_expiry_days
            ),
        ));
    }
    Ok(expires_at)
}

fn route_health_rank(state: &str) -> i32 {
    match state {
        "HEALTHY" => 2,
        "DEGRADED" => 1,
        _ => 0,
    }
}

/// `openKeyedOperatorCase` for the route-health cases, without the case catalog metadata.
async fn open_keyed_case(
    pool: &PgPool,
    subject_key: &str,
    priority: &str,
    notes: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO operator_cases
             (id, created_at, updated_at, kind, priority, state, subject_key, resolution_notes,
              sla_due_at, case_type, source, domain, confidentiality)
         SELECT $1, now(), now(), 'MANUAL_REVIEW', $2::\"OperatorCasePriority\", 'OPEN', $3,
                left($4, 1000), now() + interval '24 hours', 'MANUAL_REVIEW', 'AUTOMATION',
                'GATEWAY', 'NORMAL'
          WHERE NOT EXISTS (
              SELECT 1 FROM operator_cases
               WHERE kind = 'MANUAL_REVIEW' AND subject_key = $3 AND state <> 'RESOLVED'
          )
          ON CONFLICT DO NOTHING",
    )
    .bind(pg_types::new_v7())
    .bind(priority)
    .bind(subject_key)
    .bind(notes)
    .execute(pool)
    .await
    .map_err(db)?;
    Ok(())
}

async fn clear_keyed_case(pool: &PgPool, subject_key: &str, detail: &str) -> Result<(), ApiError> {
    let row = sqlx::query(
        "SELECT id FROM operator_cases
          WHERE kind = 'MANUAL_REVIEW' AND subject_key = $1 AND state <> 'RESOLVED'
          ORDER BY created_at LIMIT 1",
    )
    .bind(subject_key)
    .fetch_optional(pool)
    .await
    .map_err(db)?;
    let Some(row) = row else {
        return Ok(());
    };
    let case_id: Uuid = row.try_get("id").map_err(|_| ApiError::server_error())?;
    sqlx::query(
        "UPDATE operator_cases SET state = 'RESOLVED', resolved_at = now(), resolved_by_user_id = NULL,
                resolution_code = 'SOURCE_CLEARED', resolution_summary = left($2, 2000), updated_at = now()
          WHERE id = $1",
    )
    .bind(case_id)
    .bind(detail)
    .execute(pool)
    .await
    .map_err(db)?;
    sqlx::query(
        "INSERT INTO operator_case_events (id, case_id, created_at, event_type, actor_type, summary)
         VALUES ($1, $2, now(), 'SOURCE_CLEARED', 'SYSTEM', left($3, 8000))",
    )
    .bind(pg_types::new_v7())
    .bind(case_id)
    .bind(detail)
    .execute(pool)
    .await
    .map_err(db)?;
    Ok(())
}

async fn override_route_health_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 2)?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["state", "reason", "expiresAt", "evidence"], &[])?;
    let override_state = req_enum(map, "state", &["HEALTHY", "DEGRADED", "OPEN_BREAKER"])?;
    let reason = match map.get("reason").and_then(Value::as_str) {
        Some(text) => {
            let trimmed = text.trim();
            if !(10..=500).contains(&js_len(trimmed)) {
                return Err(invalid(
                    &["reason"],
                    "too_small",
                    "The override reason must be between 10 and 500 characters",
                ));
            }
            trimmed.to_owned()
        }
        None => {
            return Err(invalid(&["reason"], "invalid_type", "Required"));
        }
    };
    if let Some(value) = map.get("expiresAt") {
        let Some(text) = value.as_str() else {
            return Err(invalid(
                &["expiresAt"],
                "invalid_type",
                "Invalid input: expected string",
            ));
        };
        if DateTime::parse_from_rfc3339(text).is_err() {
            return Err(invalid(
                &["expiresAt"],
                "invalid_string",
                "Invalid datetime",
            ));
        }
    }
    let evidence = map.get("evidence").cloned().unwrap_or(Value::Null);
    let route = sqlx::query(
        "SELECT id, health_override_state::text AS override_state FROM rail_routes WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?
    .ok_or_else(|| not_found("ROUTE_NOT_FOUND", "The route does not exist"))?;
    let expected_override: Option<String> = route
        .try_get("override_state")
        .map_err(|_| ApiError::server_error())?;
    let now = Utc::now();
    let policy = read_route_health_policy(&state.pools.main).await?;
    let expires_at = override_expiry(map.get("expiresAt"), now, policy)?;
    let actor = AuditActor::from_request(principal, request)?;

    if override_state != "HEALTHY" {
        let mut tx = state.pools.main.begin().await.map_err(db)?;
        let locked = sqlx::query(
            "SELECT health_state::text AS health_state, health_computed_state::text AS computed_state,
                    health_override_state::text AS override_state
               FROM rail_routes WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db)?;
        let current_override: Option<String> = locked
            .try_get("override_state")
            .map_err(|_| ApiError::server_error())?;
        if current_override != expected_override {
            return Err(conflict(
                "OVERRIDE_CHANGED",
                "The route override changed after the approval request was created",
            ));
        }
        let health_state: String = locked
            .try_get("health_state")
            .map_err(|_| ApiError::server_error())?;
        let computed_state: String = locked
            .try_get("computed_state")
            .map_err(|_| ApiError::server_error())?;
        sqlx::query(
            "UPDATE rail_routes SET
                health_override_state = $2::\"HealthState\",
                health_override_reason = $3,
                health_override_set_at = $4,
                health_override_set_by = $5,
                health_override_expires_at = $6,
                health_override_approval_id = NULL,
                health_state = $2::\"HealthState\",
                health_reason = $7,
                health_changed_at = CASE WHEN health_state <> $2::\"HealthState\" THEN $4 ELSE health_changed_at END,
                health_next_probe_at = CASE WHEN $2::text = 'HEALTHY' AND $8::text = 'HEALTHY' THEN NULL ELSE $4 END,
                updated_at = now()
              WHERE id = $1",
        )
        .bind(id)
        .bind(override_state.as_str())
        .bind(reason.as_str())
        .bind(now.naive_utc())
        .bind(actor.id)
        .bind(expires_at.naive_utc())
        .bind(format!("ADMIN_OVERRIDE_{override_state}"))
        .bind(computed_state.as_str())
        .execute(&mut *tx)
        .await
        .map_err(db)?;
        sqlx::query(
            "INSERT INTO route_health_events
                 (id, created_at, route_id, from_state, to_state, source, reason, evidence_json,
                  actor_user_id, approval_request_id)
             VALUES ($1, now(), $2, $3::\"HealthState\", $4::\"HealthState\", 'OVERRIDE', $5, $6,
                     $7, NULL)",
        )
        .bind(pg_types::new_v7())
        .bind(id)
        .bind(health_state.as_str())
        .bind(override_state.as_str())
        .bind(reason.as_str())
        .bind(json!({
            "reason": reason,
            "expiresAt": iso(expires_at),
            "evidence": evidence,
        }))
        .bind(actor.id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
        write_audit_on(
            &mut tx,
            &actor,
            audit_enabled(state),
            "ROUTE_HEALTH_OVERRIDDEN",
            "RAIL_ROUTE",
            &id.to_string(),
            json!({ "state": health_state, "computed": computed_state }),
            json!({ "state": override_state, "reason": reason, "expiresAt": iso(expires_at) }),
        )
        .await?;
        tx.commit().await.map_err(db)?;

        open_keyed_case(
            &state.pools.main,
            &format!("route.health.override:{id}"),
            if override_state == "HEALTHY" {
                "P2"
            } else {
                "P1"
            },
            &format!(
                "Route {id} was forced to {override_state}. Reason: {reason}. Expires: {}.",
                iso(expires_at)
            ),
        )
        .await?;
        clear_keyed_case(
            &state.pools.main,
            &format!("route.health.override_review:{id}"),
            "A new override was applied.",
        )
        .await?;
        if computed_state != override_state {
            open_keyed_case(
                &state.pools.main,
                &format!("route.health.override_conflict:{id}"),
                "P2",
                &format!(
                    "Route {id} is forced to {override_state}, but automation computes {computed_state}."
                ),
            )
            .await?;
        }
        return Ok(common::json_ok(&json!({
            "routeId": id.to_string(),
            "effectiveState": override_state,
            "computedState": computed_state,
            "expiresAt": iso(expires_at),
        })));
    }

    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    let subject_id = id.to_string();
    let approval_id = create_approval_on(
        &mut connection,
        actor.id,
        "ROUTE_HEALTH_OVERRIDE",
        &subject_id,
        json!({
            "action": "SET",
            "state": override_state,
            "reason": reason,
            "expiresAt": iso(expires_at),
            "evidence": evidence,
            "expectedOverrideState": expected_override,
        }),
        Some(reason.as_str()),
        "STANDARD",
        None,
        Some(
            now + Duration::milliseconds(
                (policy.override_default_expiry_days * 86_400_000.0).round() as i64,
            ),
        ),
        "PENDING_REVIEW",
    )
    .await?;
    Ok(common::json_response(
        StatusCode::ACCEPTED,
        &json!({
            "status": "PENDING_REVIEW",
            "approvalRequestId": approval_id.to_string(),
            "expiresAt": iso(expires_at),
        }),
    ))
}

json_handler!(override_route_health, override_route_health_inner);

async fn clear_route_health_override_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 3)?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["reason"], &[])?;
    let reason = match map.get("reason").and_then(Value::as_str) {
        Some(text) => {
            let trimmed = text.trim();
            if !(10..=500).contains(&js_len(trimmed)) {
                return Err(invalid(
                    &["reason"],
                    "too_small",
                    "The override reason must be between 10 and 500 characters",
                ));
            }
            trimmed.to_owned()
        }
        None => return Err(invalid(&["reason"], "invalid_type", "Required")),
    };
    let now = Utc::now();
    let actor = AuditActor::from_request(principal, request)?;
    let route = sqlx::query(
        "SELECT health_state::text AS health_state, health_computed_state::text AS computed_state,
                health_override_state::text AS override_state, health_override_expires_at
           FROM rail_routes WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?
    .ok_or_else(|| not_found("ROUTE_NOT_FOUND", "The route does not exist"))?;
    let override_state: Option<String> = route
        .try_get("override_state")
        .map_err(|_| ApiError::server_error())?;
    let Some(override_state_value) = override_state.clone() else {
        return Err(conflict(
            "OVERRIDE_NOT_ACTIVE",
            "The route has no active override",
        ));
    };
    let health_state: String = route
        .try_get("health_state")
        .map_err(|_| ApiError::server_error())?;
    let computed_state: String = route
        .try_get("computed_state")
        .map_err(|_| ApiError::server_error())?;
    let override_expires: Option<NaiveDateTime> = route
        .try_get("health_override_expires_at")
        .map_err(|_| ApiError::server_error())?;
    let override_expired = override_expires
        .map(|value| value.and_utc() <= now)
        .unwrap_or(false);
    let current_effective = if override_expired {
        computed_state.as_str()
    } else {
        health_state.as_str()
    };
    let healthier = !override_expired
        && route_health_rank(&computed_state) > route_health_rank(current_effective);
    if healthier {
        let mut connection = state.pools.main.acquire().await.map_err(db)?;
        let subject_id = id.to_string();
        let approval_id = create_approval_on(
            &mut connection,
            actor.id,
            "ROUTE_HEALTH_OVERRIDE",
            &subject_id,
            json!({
                "action": "CLEAR",
                "reason": reason,
                "expectedOverrideState": override_state_value,
            }),
            Some(reason.as_str()),
            "STANDARD",
            None,
            Some(now + Duration::days(7)),
            "PENDING_REVIEW",
        )
        .await?;
        return Ok(common::json_response(
            StatusCode::ACCEPTED,
            &json!({
                "status": "PENDING_REVIEW",
                "approvalRequestId": approval_id.to_string(),
            }),
        ));
    }

    let mut tx = state.pools.main.begin().await.map_err(db)?;
    let locked = sqlx::query(
        "SELECT health_state::text AS health_state, health_computed_state::text AS computed_state,
                health_override_state::text AS override_state, health_override_expires_at
           FROM rail_routes WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    let current_override: Option<String> = locked
        .try_get("override_state")
        .map_err(|_| ApiError::server_error())?;
    if current_override != override_state {
        return Err(conflict(
            "OVERRIDE_CHANGED",
            "The route override changed after the approval request was created",
        ));
    }
    let effective = locked
        .try_get::<String, _>("computed_state")
        .map_err(|_| ApiError::server_error())?;
    let locked_health: String = locked
        .try_get("health_state")
        .map_err(|_| ApiError::server_error())?;
    sqlx::query(
        "UPDATE rail_routes SET
            health_override_state = NULL, health_override_reason = NULL, health_override_set_at = NULL,
            health_override_set_by = NULL, health_override_expires_at = NULL,
            health_override_approval_id = NULL,
            health_state = $2::\"HealthState\", health_reason = $3,
            health_changed_at = CASE WHEN health_state <> $2::\"HealthState\" THEN $4 ELSE health_changed_at END,
            health_probe_successes = 0, health_probe_failures = 0,
            health_next_probe_at = CASE WHEN $2::text = 'HEALTHY' THEN NULL ELSE $4 END,
            updated_at = now()
          WHERE id = $1",
    )
    .bind(id)
    .bind(effective.as_str())
    .bind(format!("OVERRIDE_CLEARED:{effective}"))
    .bind(now.naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    sqlx::query(
        "INSERT INTO route_health_events
             (id, created_at, route_id, from_state, to_state, source, reason, evidence_json,
              actor_user_id, approval_request_id)
         VALUES ($1, now(), $2, $3::\"HealthState\", $4::\"HealthState\", 'OVERRIDE', $5, $6,
                 $7, NULL)",
    )
    .bind(pg_types::new_v7())
    .bind(id)
    .bind(locked_health.as_str())
    .bind(effective.as_str())
    .bind(reason.as_str())
    .bind(json!({ "reason": reason, "clearedOverride": override_state_value }))
    .bind(actor.id)
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "ROUTE_HEALTH_OVERRIDE_CLEARED",
        "RAIL_ROUTE",
        &id.to_string(),
        json!({ "override": override_state_value, "state": locked_health }),
        json!({ "state": effective, "reason": reason }),
    )
    .await?;
    tx.commit().await.map_err(db)?;

    for subject_key in [
        format!("route.health.override:{id}"),
        format!("route.health.override_conflict:{id}"),
        format!("route.health.override_review:{id}"),
    ] {
        clear_keyed_case(&state.pools.main, &subject_key, &reason).await?;
    }
    Ok(common::json_ok(&json!({
        "routeId": id.to_string(),
        "effectiveState": effective,
        "computedState": computed_state,
        "expiresAt": iso(now),
    })))
}

json_handler!(
    clear_route_health_override,
    clear_route_health_override_inner
);

// ---------------------------------------------------------------------------
// Credential check and route-health probe
// ---------------------------------------------------------------------------

/// A credential-check verdict (`CredentialCheckResult` of `platform.ts:436`). The status/method
/// strings are the ones the API and the audit row carry.
#[derive(Debug, Clone)]
struct CredentialVerdict {
    status: &'static str,
    method: &'static str,
    reason: Option<String>,
    http_status: Option<u16>,
}

impl CredentialVerdict {
    fn failing(method: &'static str, reason: impl Into<String>) -> Self {
        Self {
            status: "FAILING",
            method,
            reason: Some(reason.into()),
            http_status: None,
        }
    }

    fn failing_at(
        method: &'static str,
        reason: impl Into<String>,
        http_status: Option<u16>,
    ) -> Self {
        Self {
            http_status,
            ..Self::failing(method, reason)
        }
    }

    fn verified(method: &'static str, reason: impl Into<String>, http_status: Option<u16>) -> Self {
        Self {
            status: "VERIFIED",
            method,
            reason: Some(reason.into()),
            http_status,
        }
    }
}

/// `pg-egress` options of a credential check: the deployment switches of `CheckoutPorts`.
fn credential_executor_options(
    provider_source: Option<String>,
    provider_environment: Option<String>,
) -> StepExecutorOptions {
    StepExecutorOptions {
        allowed_hosts: None,
        allow_any_host: false,
        allow_insecure_http: std::env::var("FAKE_RAILS_ALLOW_INSECURE_HTTP")
            .ok()
            .is_some_and(|value| env_truthy(&value)),
        fake_rails_hosts: std::env::var("FAKE_RAILS_ALLOWED_HOSTS")
            .or_else(|_| std::env::var("ALLOW_FAKE_RAILS_HOSTS"))
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|entry| !entry.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        literal_secrets: Vec::new(),
        pan_field_names: vec![
            "cardNumber".to_owned(),
            "pan".to_owned(),
            "card_number".to_owned(),
            "cvv".to_owned(),
            "cvc".to_owned(),
        ],
        max_response_bytes: 2 * 1024 * 1024,
        max_json_depth: 64,
        default_timeout_ms: 15_000,
        egress_policy: None,
        resolver: None,
        sandbox_plane_pinned: crate::routes::checkout::sandbox_plane_pinned(),
        provider_source,
        provider_environment,
    }
}

fn env_truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

/// `loadConsumerConfig`'s base URL choice: `api`, then `checkout`, then the first declared value.
fn credential_base_url(base_urls: &Value) -> Option<String> {
    let map = base_urls.as_object()?;
    for key in ["api", "checkout"] {
        if let Some(url) = map.get(key).and_then(Value::as_str) {
            return Some(url.to_owned());
        }
    }
    map.values()
        .find_map(|value| value.as_str().map(str::to_owned))
}

/// `CredentialCheckService.resolveGatewayVersion`: the pinned version, else the gateway's active
/// version, else its newest `LIVE` version.
async fn resolve_check_version(
    pool: &PgPool,
    gateway_id: Uuid,
    pinned: Option<&str>,
) -> Result<Option<Uuid>, ApiError> {
    if let Some(pinned) = pinned {
        let id = Uuid::parse_str(pinned).map_err(|_| {
            not_found(
                "GATEWAY_VERSION_NOT_FOUND",
                "The gateway version does not exist",
            )
        })?;
        let exists: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM gateway_versions WHERE id = $1")
                .bind(id)
                .fetch_optional(pool)
                .await
                .map_err(db)?;
        return Ok(exists);
    }
    let gateway = sqlx::query("SELECT active_version_id FROM gateways WHERE id = $1")
        .bind(gateway_id)
        .fetch_optional(pool)
        .await
        .map_err(db)?;
    if let Some(active) = gateway
        .as_ref()
        .and_then(|row| row.try_get::<Option<Uuid>, _>("active_version_id").ok())
        .flatten()
    {
        let exists: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM gateway_versions WHERE id = $1")
                .bind(active)
                .fetch_optional(pool)
                .await
                .map_err(db)?;
        if exists.is_some() {
            return Ok(exists);
        }
    }
    let live: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM gateway_versions WHERE gateway_id = $1 AND state = 'LIVE'
          ORDER BY version_number DESC LIMIT 1",
    )
    .bind(gateway_id)
    .fetch_optional(pool)
    .await
    .map_err(db)?;
    Ok(live)
}

/// `CredentialCheckService.verify` without the persistence step.
///
/// A version that declares `CREDENTIAL_CHECK` steps runs them through the engine and the pinned
/// credentials; every other version is probed against the environment base URL with the same
/// credentials, so a wrong secret or a wrong authentication method is detected.
async fn credential_verdict(
    state: &AppState,
    credential_set_id: Uuid,
    gateway_id: Uuid,
    env: &str,
    pinned_version: Option<&str>,
) -> Result<CredentialVerdict, ApiError> {
    let version = resolve_check_version(&state.pools.main, gateway_id, pinned_version).await?;
    let Some(version_id) = version else {
        return Ok(CredentialVerdict::failing(
            "PROBE",
            "The gateway has no configuration version to verify the credentials against",
        ));
    };
    let mut attempt = Attempt::new(
        format!("credential-check:{credential_set_id}"),
        format!("CREDENTIAL-CHECK:{credential_set_id}"),
        Decimal::ZERO,
        "LYD",
    );
    attempt.gateway_id = Some(gateway_id.to_string());
    attempt.gateway_version_id = Some(version_id.to_string());
    attempt.credential_set_id = Some(credential_set_id.to_string());
    attempt.env = if env.eq_ignore_ascii_case("SANDBOX") {
        pg_flow_engine::Environment::Sandbox
    } else {
        pg_flow_engine::Environment::Live
    };
    let provider = PgFlowProvider::new(state.pools.main.clone()).without_cache();
    let steps = match provider
        .load_steps(FlowPhase::CredentialCheck, &attempt)
        .await
    {
        Ok(steps) => steps,
        Err(error) => return Ok(CredentialVerdict::failing("FLOW", error.message)),
    };
    if steps.is_empty() {
        return run_probe_check(state, &attempt, version_id, env).await;
    }
    run_flow_check(state, &attempt, &steps).await
}

/// The `CREDENTIAL_CHECK` steps of the pinned version, through the real egress.
async fn run_flow_check(
    state: &AppState,
    attempt: &Attempt,
    steps: &[FlowStep],
) -> Result<CredentialVerdict, ApiError> {
    let bound = match state.checkout.egress.bind(attempt).await {
        Ok(bound) => bound,
        Err(error) => return Ok(CredentialVerdict::failing("FLOW", error.message)),
    };
    let credentials = pg_flow_engine::CredentialResolver::credentials(&bound, attempt);
    let (provider_source, provider_environment) = match attempt.gateway_version_id.as_deref() {
        Some(version_id) => {
            let row: Result<Option<(String, String)>, _> = sqlx::query_as(
                "SELECT g.provider_source::text, g.provider_environment::text \
                   FROM gateway_versions v JOIN gateways g ON g.id = v.gateway_id \
                  WHERE v.id::text = $1",
            )
            .bind(version_id)
            .fetch_optional(&state.pools.main)
            .await;
            match row {
                Ok(Some((source, environment))) => (Some(source), Some(environment)),
                _ => (None, None),
            }
        }
        None => (None, None),
    };
    let executor =
        StepExecutor::new(Arc::new(bound), Arc::new(SystemClock), Arc::new(OsRng)).with_options(
            credential_executor_options(provider_source, provider_environment),
        );
    let mut context = StepContext {
        phase: Some(FlowPhase::CredentialCheck),
        credentials,
        attempt: attempt.context_map(),
        ..StepContext::default()
    };
    for step in steps {
        match executor.execute(step, &mut context).await {
            Ok(result) if result.status != CanonicalStepStatus::Succeeded => {
                return Ok(CredentialVerdict::failing(
                    "FLOW",
                    result.canonical_error.clone().unwrap_or_else(|| {
                        format!("The credential check step '{}' failed", step.id)
                    }),
                ))
            }
            Ok(result) => {
                for (key, value) in &result.output.state {
                    context.state.insert(key.clone(), value.clone());
                }
            }
            Err(error) => return Ok(CredentialVerdict::failing("FLOW", error.message)),
        }
    }
    Ok(CredentialVerdict::verified(
        "FLOW",
        "The credential check flow of the gateway version succeeded",
        None,
    ))
}

/// The authenticated base-URL probe (`runProbeCheck`).
async fn run_probe_check(
    state: &AppState,
    attempt: &Attempt,
    version_id: Uuid,
    env: &str,
) -> Result<CredentialVerdict, ApiError> {
    let bound = match state.checkout.egress.bind(attempt).await {
        Ok(bound) => bound,
        Err(error) => return Ok(CredentialVerdict::failing("PROBE", error.message)),
    };
    let environment = sqlx::query(
        "SELECT base_urls FROM gateway_environments
          WHERE gateway_version_id = $1 AND env::text = $2
          ORDER BY created_at, id LIMIT 1",
    )
    .bind(version_id)
    .bind(env)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?;
    let base_url = environment
        .and_then(|row| row.try_get::<Value, _>("base_urls").ok())
        .and_then(|value| credential_base_url(&value));
    let Some(base_url) = base_url.filter(|value| !value.trim().is_empty()) else {
        return Ok(CredentialVerdict::failing(
            "PROBE",
            "The gateway environment has no base URL to probe",
        ));
    };
    let request = EgressRequest {
        method: HttpMethod::Get,
        url: base_url,
        headers: BTreeMap::new(),
        body: None,
        timeout_ms: 15_000,
        side_effect: SideEffect::ReadOnly,
        retry_policy: RetryPolicy::Never,
        point_of_no_return: false,
    };
    match bound.send(request).await {
        Ok(response) if response.status == 401 || response.status == 403 => {
            Ok(CredentialVerdict::failing_at(
                "PROBE",
                format!(
                    "The gateway rejected the credentials with HTTP {}",
                    response.status
                ),
                Some(response.status),
            ))
        }
        Ok(response) if response.status >= 500 => Ok(CredentialVerdict::failing_at(
            "PROBE",
            format!("The gateway answered with HTTP {}", response.status),
            Some(response.status),
        )),
        Ok(response) => Ok(CredentialVerdict::verified(
            "PROBE",
            "The gateway accepted the credentials",
            Some(response.status),
        )),
        Err(error) => Ok(CredentialVerdict::failing_at(
            "PROBE",
            error.message,
            error.status,
        )),
    }
}

/// Records the verdict on the credential set (`CredentialCheckService.record`).
async fn record_credential_verdict(
    pool: &PgPool,
    credential_set_id: Uuid,
    verdict: &CredentialVerdict,
) -> Result<(), ApiError> {
    let now = Utc::now().naive_utc();
    if verdict.status == "VERIFIED" {
        sqlx::query(
            "UPDATE credential_sets
                SET status = $2::\"CredentialStatus\", last_verified_at = $3, updated_at = $3
              WHERE id = $1",
        )
        .bind(credential_set_id)
        .bind(verdict.status)
        .bind(now)
        .execute(pool)
        .await
        .map_err(db)?;
    } else {
        sqlx::query(
            "UPDATE credential_sets
                SET status = $2::\"CredentialStatus\", updated_at = $3
              WHERE id = $1",
        )
        .bind(credential_set_id)
        .bind(verdict.status)
        .bind(now)
        .execute(pool)
        .await
        .map_err(db)?;
    }
    Ok(())
}

/// Runs the post-import credential probe and returns the TS `credentialCheck` body.
///
/// The TS import route calls `platform.credentialCheck.verify(..., { gatewayVersionId })` after the
/// draft is committed and catches every failure as `{status: "FAILING", reason}`. This helper does
/// the same: the draft is never lost, the verdict is recorded on the credential set, and the HTTP
/// response stays `201`.
pub(crate) async fn probe_credential_set_for_import(
    state: &AppState,
    credential_set_id: Uuid,
    gateway_id: Uuid,
    gateway_version_id: Uuid,
) -> Value {
    let env: Option<String> =
        match sqlx::query_scalar("SELECT env::text FROM credential_sets WHERE id = $1")
            .bind(credential_set_id)
            .fetch_optional(&state.pools.main)
            .await
        {
            Ok(env) => env,
            Err(error) => {
                return json!({
                    "status": "FAILING",
                    "reason": format!("The credential set could not be loaded: {error}"),
                })
            }
        };
    let Some(env) = env else {
        return json!({
            "status": "FAILING",
            "reason": "The credential set does not exist",
        });
    };
    let verdict = match credential_verdict(
        state,
        credential_set_id,
        gateway_id,
        &env,
        Some(&gateway_version_id.to_string()),
    )
    .await
    {
        Ok(verdict) => verdict,
        Err(error) => {
            return json!({ "status": "FAILING", "reason": error.message });
        }
    };
    if let Err(error) =
        record_credential_verdict(&state.pools.main, credential_set_id, &verdict).await
    {
        return json!({ "status": "FAILING", "reason": error.message });
    }
    match &verdict.reason {
        Some(reason) => json!({
            "status": verdict.status,
            "method": verdict.method,
            "reason": reason,
        }),
        None => json!({
            "status": verdict.status,
            "method": verdict.method,
        }),
    }
}

/// One route-health probe (`RouteHealthProbeResult`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RouteProbeResult {
    route_id: String,
    credential_set_id: Option<String>,
    gateway_version_id: Option<String>,
    method: &'static str,
    status: &'static str,
    reason: Option<String>,
    http_status: Option<u16>,
    latency_ms: i64,
}

impl RouteProbeResult {
    fn skipped(route_id: &str, reason: &str) -> Self {
        Self {
            route_id: route_id.to_owned(),
            credential_set_id: None,
            gateway_version_id: None,
            method: "NONE",
            status: "SKIPPED",
            reason: Some(reason.to_owned()),
            http_status: None,
            latency_ms: 0,
        }
    }

    fn from_verdict(
        route_id: &str,
        credential_set_id: Uuid,
        gateway_version_id: Option<Uuid>,
        verdict: &CredentialVerdict,
        latency_ms: i64,
    ) -> Self {
        Self {
            route_id: route_id.to_owned(),
            credential_set_id: Some(credential_set_id.to_string()),
            gateway_version_id: gateway_version_id.map(|id| id.to_string()),
            method: if verdict.method == "FLOW" {
                "CREDENTIAL_CHECK"
            } else {
                "BASE_URL"
            },
            status: if verdict.status == "VERIFIED" {
                "PASSED"
            } else {
                "FAILED"
            },
            reason: verdict
                .reason
                .as_ref()
                .map(|reason| reason.chars().take(1000).collect::<String>()),
            http_status: verdict.http_status,
            latency_ms,
        }
    }
}

/// `RouteHealthProbeService.probe`: read-only, never records a credential verdict.
async fn route_health_probe(
    state: &AppState,
    route_id: Uuid,
    gateway_id: Uuid,
    credential_policy: &str,
) -> Result<RouteProbeResult, ApiError> {
    let started = std::time::Instant::now();
    let elapsed = |started: std::time::Instant| {
        i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX)
    };
    if credential_policy == "MERCHANT_REQUIRED" {
        let mut result =
            RouteProbeResult::skipped(&route_id.to_string(), "MERCHANT_CREDENTIAL_REQUIRED");
        result.latency_ms = elapsed(started);
        return Ok(result);
    }
    let env = state.config.execution_plane.as_str();
    let credential_set: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM credential_sets
          WHERE gateway_id = $1 AND env::text = $2 AND status = 'VERIFIED'
            AND owner_type = 'PLATFORM'
            AND (expires_at IS NULL OR expires_at > now())
          ORDER BY last_verified_at DESC, updated_at DESC
          LIMIT 1",
    )
    .bind(gateway_id)
    .bind(env)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?;
    let Some(credential_set) = credential_set else {
        let mut result = RouteProbeResult::skipped(&route_id.to_string(), "NO_VERIFIED_CREDENTIAL");
        result.latency_ms = elapsed(started);
        return Ok(result);
    };
    let active_version: Option<Uuid> =
        sqlx::query_scalar("SELECT active_version_id FROM gateways WHERE id = $1")
            .bind(gateway_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(db)?
            .flatten();
    let verdict = credential_verdict(
        state,
        credential_set,
        gateway_id,
        env,
        active_version.map(|id| id.to_string()).as_deref(),
    )
    .await?;
    let mut result = RouteProbeResult::from_verdict(
        &route_id.to_string(),
        credential_set,
        active_version,
        &verdict,
        elapsed(started),
    );
    result.latency_ms = elapsed(started);
    Ok(result)
}

async fn probe_route_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    _payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let route_id = uuid_param(request, 2)?;
    let route = sqlx::query(
        "SELECT id, gateway_id, credential_policy::text AS credential_policy,
                health_computed_state::text AS health_computed_state,
                health_override_state::text AS health_override_state,
                health_override_expires_at
           FROM rail_routes WHERE id = $1",
    )
    .bind(route_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?
    .ok_or_else(|| not_found("ROUTE_NOT_FOUND", "The route does not exist"))?;
    let gateway_id: Uuid = route
        .try_get("gateway_id")
        .map_err(|_| ApiError::server_error())?;
    let gateway_status: Option<String> =
        sqlx::query_scalar("SELECT status::text FROM gateways WHERE id = $1")
            .bind(gateway_id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(db)?;
    if gateway_status.as_deref() != Some("LIVE") {
        return Err(ApiError::new(
            409,
            "GATEWAY_NOT_ACTIVE",
            "Probes are only available while the gateway is LIVE",
        ));
    }
    let credential_policy: String = route
        .try_get("credential_policy")
        .map_err(|_| ApiError::server_error())?;
    let computed_state: String = route
        .try_get("health_computed_state")
        .map_err(|_| ApiError::server_error())?;
    let override_state: Option<String> = route.try_get("health_override_state").unwrap_or(None);
    let override_expires: Option<NaiveDateTime> =
        route.try_get("health_override_expires_at").unwrap_or(None);
    let result = route_health_probe(state, route_id, gateway_id, &credential_policy).await?;
    let now = Utc::now();
    let override_active = override_state.is_some()
        && override_expires.is_none_or(|expires| expires > now.naive_utc());
    let next_probe_at = if computed_state == "HEALTHY" && !override_active {
        None
    } else {
        Some(now.naive_utc())
    };
    let actor = AuditActor::from_request(principal, request)?;
    let mut tx = state.pools.main.begin().await.map_err(db)?;
    sqlx::query(
        "INSERT INTO route_health_probes
           (id, created_at, route_id, credential_set_id, gateway_version_id, method, status,
            reason, http_status, latency_ms)
         VALUES ($1, now(), $2, $3, $4, $5::\"RouteHealthProbeMethod\",
                 $6::\"RouteHealthProbeStatus\", $7, $8, $9)",
    )
    .bind(pg_types::new_v7())
    .bind(route_id)
    .bind(
        result
            .credential_set_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok()),
    )
    .bind(
        result
            .gateway_version_id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value).ok()),
    )
    .bind(result.method)
    .bind(result.status)
    .bind(result.reason.as_deref())
    .bind(result.http_status.map(i32::from))
    .bind(i32::try_from(result.latency_ms).unwrap_or(i32::MAX))
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    sqlx::query(
        "UPDATE rail_routes
            SET health_last_probe_at = now(),
                health_next_probe_at = $2,
                health_probe_successes = CASE
                    WHEN $3::text = 'PASSED' THEN health_probe_successes + 1
                    WHEN $3::text = 'FAILED' THEN 0
                    ELSE health_probe_successes END,
                health_probe_failures = CASE
                    WHEN $3::text = 'FAILED' THEN health_probe_failures + 1
                    WHEN $3::text = 'PASSED' THEN 0
                    ELSE health_probe_failures END,
                updated_at = now()
          WHERE id = $1",
    )
    .bind(route_id)
    .bind(next_probe_at)
    .bind(result.status)
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "ROUTE_HEALTH_PROBE_RUN",
        "RAIL_ROUTE",
        &route_id.to_string(),
        json!({}),
        json!({
            "status": result.status,
            "method": result.method,
            "reason": result.reason,
            "httpStatus": result.http_status,
        }),
    )
    .await?;
    tx.commit().await.map_err(db)?;
    Ok(common::json_ok(
        &serde_json::to_value(&result).unwrap_or(Value::Null),
    ))
}

json_handler!(probe_route, probe_route_inner);

// ---------------------------------------------------------------------------
// Credential sets
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct CredentialEntryInput {
    key: String,
    entry_type: String,
    value: String,
    is_secret: bool,
}

fn parse_credential_entry(entry: &Map<String, Value>) -> Result<CredentialEntryInput, ApiError> {
    Ok(CredentialEntryInput {
        key: req_str(entry, "key", 1, 64)?,
        entry_type: req_enum(entry, "type", &["HEADER", "QUERY", "BODY", "CERTIFICATE"])?,
        value: req_str(entry, "value", 0, 4096)?,
        is_secret: req_bool(entry, "isSecret", true)?,
    })
}

fn seal_credential_entries(
    entries: &[CredentialEntryInput],
    secret_version: i64,
) -> Result<Value, ApiError> {
    let vault = vault();
    let mut sealed = Vec::with_capacity(entries.len());
    for entry in entries {
        let value = if entry.is_secret {
            vault
                .encrypt_secret(&entry.value, CREDENTIAL_SET_KEY_ID)
                .map_err(|error| {
                    // Never log the plaintext or the ciphertext.
                    tracing::error!(error = %error, "credential entry could not be sealed");
                    ApiError::server_error()
                })?
        } else {
            entry.value.clone()
        };
        sealed.push(json!({
            "key": entry.key,
            "type": entry.entry_type,
            "value": value,
            "isSecret": entry.is_secret,
            "secretVersion": secret_version,
        }));
    }
    Ok(Value::Array(sealed))
}

struct CredentialCreate {
    gateway_code: String,
    env: String,
    owner_type: String,
    owner_merchant_id: Option<String>,
    external_merchant_id: Option<String>,
    settlement_target: String,
    provider_source: Option<String>,
    provider_environment: Option<String>,
    entries: Vec<CredentialEntryInput>,
}

fn parse_credential_create(body: &Value) -> Result<CredentialCreate, ApiError> {
    let map = body_object(body)?;
    no_unknown(
        map,
        &[
            "gatewayCode",
            "env",
            "ownerType",
            "ownerMerchantId",
            "externalMerchantId",
            "settlementTarget",
            "entries",
            "checklist",
            "providerSource",
            "providerEnvironment",
            "executionPlane",
        ],
        &[],
    )?;
    let provider_source = opt_enum(
        map,
        "providerSource",
        &["EMULATED_FAKE_RAILS", "OFFICIAL_PROVIDER"],
    )?;
    let provider_environment = opt_enum(
        map,
        "providerEnvironment",
        &["EMULATOR", "SANDBOX", "PRODUCTION"],
    )?;
    if provider_source.is_some() != provider_environment.is_some() {
        return Err(invalid(
            &["providerSource", "providerEnvironment"],
            "invalid_value",
            "Both providerSource and providerEnvironment are required on a credential set",
        ));
    }
    let _ = raw_checklist(map)?;
    let entries_raw = req_object_array(map, "entries", 40)?;
    if entries_raw.is_empty() {
        return Err(invalid(
            &["entries"],
            "too_small",
            "Array must contain at least one item",
        ));
    }
    let entries = entries_raw
        .iter()
        .map(|entry| parse_credential_entry(entry))
        .collect::<Result<Vec<_>, _>>()?;
    let owner_merchant_id = opt_str(map, "ownerMerchantId", 1, 64)?;
    if let Some(owner) = &owner_merchant_id {
        if Uuid::parse_str(owner).is_err() {
            return Err(invalid(
                &["ownerMerchantId"],
                "invalid_format",
                "ownerMerchantId must be a UUID",
            ));
        }
    }
    Ok(CredentialCreate {
        gateway_code: req_str(map, "gatewayCode", 2, 64)?,
        env: req_enum(map, "env", &["SANDBOX", "LIVE"])?,
        owner_type: req_enum(map, "ownerType", &["PLATFORM", "MERCHANT"])?,
        owner_merchant_id,
        external_merchant_id: opt_str(map, "externalMerchantId", 2, 120)?,
        settlement_target: req_enum(
            map,
            "settlementTarget",
            &["PLATFORM_CLEARING", "MERCHANT_DIRECT", "PROVIDER_HELD"],
        )?,
        provider_source,
        provider_environment,
        entries,
    })
}

async fn create_credential_set_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let parsed = parse_credential_create(&body)?;
    if parsed.env != state.config.execution_plane.as_str() {
        return Err(ApiError::new(
            400,
            "CREDENTIAL_ENV_MISMATCH",
            format!(
                "Credential set environment '{}' does not match this core's execution plane '{}'",
                parsed.env,
                state.config.execution_plane.as_str()
            ),
        ));
    }
    let checklist = filtered(
        raw_checklist(body_object(&body)?)?,
        &[
            "CREDENTIAL_SET_SCOPE_VERIFIED",
            "SECRET_HANDLING_CONFIRMED",
            "ENVIRONMENT_AND_OWNER_REVIEWED",
            "AUTHORITY_CONFIRMED",
        ],
    );
    let gateway = sqlx::query(
        "SELECT id, provider_source::text AS provider_source,
                provider_environment::text AS provider_environment,
                provider_family
           FROM gateways WHERE code = $1",
    )
    .bind(parsed.gateway_code.as_str())
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?
    .ok_or_else(|| not_found("GATEWAY_NOT_FOUND", "The gateway does not exist"))?;
    let gateway_id: Uuid = gateway
        .try_get("id")
        .map_err(|_| ApiError::server_error())?;
    let gateway_source: String = gateway.try_get("provider_source").map_err(db)?;
    let gateway_environment: String = gateway.try_get("provider_environment").map_err(db)?;
    if let (Some(source), Some(environment)) = (
        parsed.provider_source.as_deref(),
        parsed.provider_environment.as_deref(),
    ) {
        if source != gateway_source || environment != gateway_environment {
            return Err(ApiError::new(
                400,
                "PROVIDER_POLICY_VIOLATION",
                "Credential set provider classification must match its gateway integration",
            ));
        }
    }
    if parsed.owner_type == "MERCHANT" && parsed.owner_merchant_id.is_none() {
        return Err(ApiError::new(
            400,
            "CREDENTIAL_SET_OWNER_REQUIRED",
            "A merchant owned credential set requires the merchant that owns it",
        ));
    }
    let external_merchant_id = if parsed.owner_type == "PLATFORM" {
        parsed
            .external_merchant_id
            .clone()
            .unwrap_or_else(|| PLATFORM_EXTERNAL_MERCHANT_ID.to_owned())
    } else {
        parsed
            .external_merchant_id
            .clone()
            .or_else(|| parsed.owner_merchant_id.clone())
            .unwrap_or_default()
    };
    let sealed = seal_credential_entries(&parsed.entries, 1)?;
    let id = pg_types::new_v7();
    let row = sqlx::query(
        "INSERT INTO credential_sets (id, created_at, updated_at, gateway_id, env, owner_type,
                                      owner_merchant_id, external_merchant_id, settlement_target,
                                      entries_ciphertext, status)
         VALUES ($1, now(), now(), $2, $3::\"GatewayEnvironmentType\", $4::\"CredentialOwnerType\",
                 $5::uuid, $6, $7::\"SettlementTarget\", $8, 'UNTESTED')
         RETURNING id, status::text AS status",
    )
    .bind(id)
    .bind(gateway_id)
    .bind(parsed.env.as_str())
    .bind(parsed.owner_type.as_str())
    .bind(
        (parsed.owner_type == "MERCHANT")
            .then(|| parsed.owner_merchant_id.clone())
            .flatten(),
    )
    .bind(external_merchant_id.as_str())
    .bind(parsed.settlement_target.as_str())
    .bind(sealed)
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    let entry_keys: Vec<Value> = parsed
        .entries
        .iter()
        .map(|entry| Value::String(entry.key.clone()))
        .collect();
    write_audit_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        "CREDENTIAL_SET_CREATED",
        "CREDENTIAL_SET",
        &id.to_string(),
        json!({}),
        json!({
            "gatewayCode": parsed.gateway_code,
            "env": parsed.env,
            "ownerType": parsed.owner_type,
            "ownerMerchantId": (parsed.owner_type == "MERCHANT").then(|| parsed.owner_merchant_id.clone()).flatten(),
            "settlementTarget": parsed.settlement_target,
            "entryKeys": entry_keys,
            "checklist": checklist,
        }),
    )
    .await?;
    Ok(common::json_response(
        StatusCode::CREATED,
        &json!({
            "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
            "status": row.try_get::<String, _>("status").map_err(|_| ApiError::server_error())?,
        }),
    ))
}

json_handler!(create_credential_set, create_credential_set_inner);

async fn rotate_credential_set_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 0)?;
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["entries", "checklist"], &[])?;
    let entries_raw = req_object_array(map, "entries", 40)?;
    if entries_raw.is_empty() {
        return Err(invalid(
            &["entries"],
            "too_small",
            "Array must contain at least one item",
        ));
    }
    let entries = entries_raw
        .iter()
        .map(|entry| parse_credential_entry(entry))
        .collect::<Result<Vec<_>, _>>()?;
    let checklist = filtered(
        raw_checklist(map)?,
        &[
            "CREDENTIAL_SET_SCOPE_VERIFIED",
            "SECRET_HANDLING_CONFIRMED",
            "ENVIRONMENT_AND_OWNER_REVIEWED",
            "AUTHORITY_CONFIRMED",
        ],
    );
    let existing =
        sqlx::query("SELECT id, status::text AS status FROM credential_sets WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(db)?
            .ok_or_else(|| {
                not_found(
                    "CREDENTIAL_SET_NOT_FOUND",
                    "The credential set does not exist",
                )
            })?;
    let previous_status: String = existing
        .try_get("status")
        .map_err(|_| ApiError::server_error())?;
    let sealed = seal_credential_entries(&entries, 2)?;
    let row = sqlx::query(
        "UPDATE credential_sets SET entries_ciphertext = $2, status = 'UNTESTED',
                                    last_verified_at = NULL, updated_at = now()
          WHERE id = $1 RETURNING id, status::text AS status",
    )
    .bind(id)
    .bind(sealed)
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    let entry_keys: Vec<Value> = entries
        .iter()
        .map(|entry| Value::String(entry.key.clone()))
        .collect();
    write_audit_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        "CREDENTIAL_SET_ROTATED",
        "CREDENTIAL_SET",
        &id.to_string(),
        json!({ "status": previous_status }),
        json!({
            "status": row.try_get::<String, _>("status").map_err(|_| ApiError::server_error())?,
            "entryKeys": entry_keys,
            "secretVersion": 2,
            "checklist": checklist,
        }),
    )
    .await?;
    Ok(common::json_ok(&json!({
        "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "status": row.try_get::<String, _>("status").map_err(|_| ApiError::server_error())?,
    })))
}

json_handler!(rotate_credential_set, rotate_credential_set_inner);

async fn revoke_credential_set_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 1)?;
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["reason", "checklist"], &[])?;
    let reason = opt_str(map, "reason", 2, 500)?;
    let checklist = filtered(
        raw_checklist(map)?,
        &[
            "CREDENTIAL_SET_SCOPE_VERIFIED",
            "SECRET_HANDLING_CONFIRMED",
            "ENVIRONMENT_AND_OWNER_REVIEWED",
            "AUTHORITY_CONFIRMED",
        ],
    );
    let existing =
        sqlx::query("SELECT id, status::text AS status FROM credential_sets WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(db)?
            .ok_or_else(|| {
                not_found(
                    "CREDENTIAL_SET_NOT_FOUND",
                    "The credential set does not exist",
                )
            })?;
    let previous_status: String = existing
        .try_get("status")
        .map_err(|_| ApiError::server_error())?;
    let row = sqlx::query(
        "UPDATE credential_sets SET status = 'REVOKED', updated_at = now()
          WHERE id = $1 RETURNING id, status::text AS status",
    )
    .bind(id)
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    write_audit_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        "CREDENTIAL_SET_REVOKED",
        "CREDENTIAL_SET",
        &id.to_string(),
        json!({ "status": previous_status }),
        json!({
            "status": row.try_get::<String, _>("status").map_err(|_| ApiError::server_error())?,
            "reason": reason,
            "checklist": checklist,
        }),
    )
    .await?;
    Ok(common::json_ok(&json!({
        "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "status": row.try_get::<String, _>("status").map_err(|_| ApiError::server_error())?,
    })))
}

json_handler!(revoke_credential_set, revoke_credential_set_inner);

async fn verify_credential_set_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 1)?;
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["gatewayVersionId"], &[])?;
    let pinned_version = opt_str(map, "gatewayVersionId", 1, 64)?;
    let credential_set =
        sqlx::query("SELECT id, gateway_id, env::text AS env FROM credential_sets WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(db)?
            .ok_or_else(|| {
                not_found(
                    "CREDENTIAL_SET_NOT_FOUND",
                    "The credential set does not exist",
                )
            })?;
    let gateway_id: Uuid = credential_set
        .try_get("gateway_id")
        .map_err(|_| ApiError::server_error())?;
    let env: String = credential_set
        .try_get("env")
        .map_err(|_| ApiError::server_error())?;
    let verdict =
        credential_verdict(state, id, gateway_id, &env, pinned_version.as_deref()).await?;
    record_credential_verdict(&state.pools.main, id, &verdict).await?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    write_audit_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        "CREDENTIAL_SET_VERIFIED",
        "CREDENTIAL_SET",
        &id.to_string(),
        json!({}),
        json!({ "status": verdict.status, "method": verdict.method }),
    )
    .await?;
    if verdict.status != "VERIFIED" {
        return Err(ApiError::new(
            502,
            "CREDENTIAL_VERIFICATION_FAILED",
            verdict.reason.clone().unwrap_or_else(|| {
                "The credentials of the gateway could not be verified".to_owned()
            }),
        )
        .with_details(json!({
            "credentialSetId": id.to_string(),
            "method": verdict.method,
            "httpStatus": verdict.http_status,
        })));
    }
    Ok(common::json_ok(&json!({
        "id": id.to_string(),
        "status": verdict.status,
        "method": verdict.method,
        "lastVerifiedAt": Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    })))
}

json_handler!(verify_credential_set, verify_credential_set_inner);

// ---------------------------------------------------------------------------
// Commission profiles and velocity rules
// ---------------------------------------------------------------------------

/// The `tiersJson` union: an ordered array of records (max 20) or the legacy keyed object.
fn validate_tiers(value: &Value) -> Result<(), ApiError> {
    match value {
        Value::Array(items) => {
            if items.len() > 20 {
                return Err(invalid(
                    &["tiersJson"],
                    "too_big",
                    "Array must contain fewer items",
                ));
            }
            if items.iter().any(|item| !item.is_object()) {
                return Err(invalid(
                    &["tiersJson"],
                    "invalid_type",
                    "Invalid input: expected object",
                ));
            }
        }
        Value::Object(_) => {}
        _ => {
            return Err(invalid(
                &["tiersJson"],
                "invalid_type",
                "Invalid input: expected array or object",
            ))
        }
    }
    Ok(())
}

async fn create_commission_profile_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(
        map,
        &[
            "merchantId",
            "applicationId",
            "railCode",
            "calcType",
            "flatFee",
            "percentageRate",
            "tiersJson",
            "minFee",
            "maxFee",
            "feeBearerDefault",
            "roundingMode",
            "effectiveFrom",
            "proposeApproval",
            "checklist",
        ],
        &[],
    )?;
    let merchant_id = opt_str(map, "merchantId", 0, 64)?;
    let application_id = opt_str(map, "applicationId", 0, 64)?;
    let rail_code = req_str(map, "railCode", 1, 64)?;
    let calc_type = req_enum(map, "calcType", &["FLAT", "PERCENTAGE", "TIERED", "HYBRID"])?;
    let flat_fee = match map.get("flatFee") {
        None => Decimal::ZERO,
        Some(_) => req_amount(map, "flatFee")?,
    };
    let percentage_rate = match map.get("percentageRate") {
        None => Decimal::ZERO,
        Some(_) => req_percentage(map, "percentageRate")?,
    };
    let tiers = match map.get("tiersJson") {
        None => None,
        Some(value) => {
            validate_tiers(value)?;
            Some(value.clone())
        }
    };
    let min_fee = match map.get("minFee") {
        None => Decimal::ZERO,
        Some(_) => req_amount(map, "minFee")?,
    };
    let max_fee = opt_amount(map, "maxFee")?;
    let fee_bearer = opt_enum(
        map,
        "feeBearerDefault",
        &["MERCHANT_ABSORBS", "PAYER_SURCHARGE", "SPLIT"],
    )?
    .unwrap_or_else(|| "MERCHANT_ABSORBS".to_owned());
    let rounding_mode = match map.get("roundingMode") {
        None => "HALF_UP".to_owned(),
        Some(_) => req_str(map, "roundingMode", 0, 32)?,
    };
    let effective_from = match opt_str(map, "effectiveFrom", 0, 64)? {
        None => Utc::now(),
        Some(text) => parse_js_instant(&text).ok_or_else(|| {
            invalid(
                &["effectiveFrom"],
                "custom",
                "effectiveFrom must be a valid date",
            )
        })?,
    };
    let checklist = filtered(
        raw_checklist(map)?,
        &[
            "PRICING_SCOPE_VERIFIED",
            "FEE_OR_THRESHOLD_REVIEWED",
            "SCOPE_IMPACT_REVIEWED",
            "AUTHORITY_CONFIRMED",
        ],
    );
    if opt_bool(map, "proposeApproval")?.unwrap_or(false) {
        let actor = AuditActor::from_request(principal, request)?;
        let id = pg_types::new_v7();
        let now = Utc::now();
        let mut connection = state.pools.main.acquire().await.map_err(db)?;
        let approval_id = create_approval_on(
            &mut connection,
            actor.id,
            "COMMISSION_PROFILE",
            &id.to_string(),
            json!({
                "kind": "CREATE",
                "merchantId": merchant_id.clone(),
                "applicationId": application_id.clone(),
                "railCode": rail_code.clone(),
                "calcType": calc_type.clone(),
                "flatFee": flat_fee.to_string(),
                "percentageRate": percentage_rate.to_string(),
                "tiersJson": tiers.clone(),
                "minFee": min_fee.to_string(),
                "maxFee": max_fee.map(|value| value.to_string()),
                "feeBearerDefault": fee_bearer.clone(),
                "roundingMode": rounding_mode.clone(),
                "effectiveFrom": effective_from.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                "checklist": checklist.clone(),
            }),
            None,
            "STANDARD",
            None,
            Some(now + Duration::days(7)),
            "PENDING_REVIEW",
        )
        .await?;
        return Ok(common::json_response(
            StatusCode::ACCEPTED,
            &json!({
                "pendingApproval": true,
                "status": "PENDING_REVIEW",
                "approvalRequestId": approval_id.to_string(),
                "id": id.to_string(),
            }),
        ));
    }
    let id = pg_types::new_v7();
    let row = sqlx::query(
        "INSERT INTO commission_profiles (id, created_at, updated_at, merchant_id, application_id,
                                          rail_code, calc_type, flat_fee, percentage_rate,
                                          tiers_json, min_fee, max_fee, fee_bearer_default,
                                          rounding_mode, effective_from)
         VALUES ($1, now(), now(), $2::uuid, $3::uuid, $4, $5::\"CommissionCalcType\", $6, $7,
                 $8, $9, $10, $11::\"FeeBearer\", $12, $13)
         RETURNING id, version",
    )
    .bind(id)
    .bind(merchant_id.as_deref())
    .bind(application_id.as_deref())
    .bind(rail_code.as_str())
    .bind(calc_type.as_str())
    .bind(flat_fee)
    .bind(percentage_rate)
    .bind(tiers)
    .bind(min_fee)
    .bind(max_fee)
    .bind(fee_bearer.as_str())
    .bind(rounding_mode.as_str())
    .bind(effective_from.naive_utc())
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    write_audit_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        "COMMISSION_PROFILE_CREATED",
        "COMMISSION_PROFILE",
        &id.to_string(),
        json!({}),
        json!({
            "railCode": rail_code,
            "calcType": calc_type,
            "merchantId": merchant_id,
            "applicationId": application_id,
            "version": row.try_get::<i32, _>("version").map_err(|_| ApiError::server_error())?,
            "checklist": checklist,
        }),
    )
    .await?;
    Ok(common::json_response(
        StatusCode::CREATED,
        &json!({
            "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
            "version": row.try_get::<i32, _>("version").map_err(|_| ApiError::server_error())?,
        }),
    ))
}

json_handler!(create_commission_profile, create_commission_profile_inner);

async fn expire_commission_profile_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 1)?;
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["effectiveTo", "reason", "checklist"], &[])?;
    let effective_to_text = opt_str(map, "effectiveTo", 0, 64)?;
    let reason = opt_str(map, "reason", 0, 500)?;
    let checklist = filtered(
        raw_checklist(map)?,
        &[
            "LIFECYCLE_SCOPE_REVIEWED",
            "EFFECTIVE_DATE_REVIEWED",
            "APPROVAL_PATH_CONFIRMED",
        ],
    );
    let profile = sqlx::query("SELECT id, effective_to FROM commission_profiles WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(db)?
        .ok_or_else(|| {
            not_found(
                "COMMISSION_PROFILE_NOT_FOUND",
                "The commission profile does not exist",
            )
        })?;
    let now = Utc::now();
    let current_effective_to: Option<NaiveDateTime> = profile
        .try_get("effective_to")
        .map_err(|_| ApiError::server_error())?;
    if current_effective_to.is_some_and(|value| value.and_utc() <= now) {
        return Err(conflict(
            "COMMISSION_PROFILE_ALREADY_EXPIRED",
            "The commission profile is already expired",
        ));
    }
    let pending = sqlx::query(
        "SELECT id FROM approval_requests
          WHERE subject_type = 'COMMISSION_PROFILE' AND subject_id = $1
            AND state IN ('DRAFT', 'PENDING_REVIEW')
          ORDER BY created_at LIMIT 1",
    )
    .bind(id.to_string())
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?;
    if let Some(pending) = pending {
        let approval_id: Uuid = pending
            .try_get("id")
            .map_err(|_| ApiError::server_error())?;
        return Err(conflict(
            "COMMISSION_PROFILE_PENDING_CHECKER",
            "A lifecycle change is already awaiting a checker",
        )
        .with_details(json!({ "approvalRequestId": approval_id.to_string() })));
    }
    let effective_to = match effective_to_text {
        None => now,
        Some(text) => parse_js_instant(&text).ok_or_else(|| {
            ApiError::new(
                400,
                "INVALID_EFFECTIVE_TO",
                "effectiveTo must be a valid date",
            )
        })?,
    };
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    let subject_id = id.to_string();
    let approval_id = create_approval_on(
        &mut connection,
        actor.id,
        "COMMISSION_PROFILE",
        &subject_id,
        json!({
            "action": "EXPIRE",
            "effectiveTo": iso(effective_to),
            "reason": reason,
            "checklist": checklist,
        }),
        reason.as_deref(),
        "STANDARD",
        None,
        Some(now + Duration::days(7)),
        "PENDING_REVIEW",
    )
    .await?;
    Ok(common::json_response(
        StatusCode::ACCEPTED,
        &json!({
            "status": "PENDING_REVIEW",
            "approvalRequestId": approval_id.to_string(),
        }),
    ))
}

json_handler!(expire_commission_profile, expire_commission_profile_inner);

async fn create_velocity_rule_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let body = read_json_body(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(
        map,
        &[
            "scopeType",
            "scopeValue",
            "windowSeconds",
            "maxCount",
            "maxAmount",
            "action",
            "proposeApproval",
            "checklist",
        ],
        &[],
    )?;
    let scope_type = req_enum(
        map,
        "scopeType",
        &[
            "END_CLIENT_IP",
            "END_CLIENT_PHONE",
            "END_CLIENT_CARD",
            "MERCHANT",
            "APPLICATION",
            "RAIL",
            "LINK",
        ],
    )?;
    let scope_value = opt_str(map, "scopeValue", 0, 160)?;
    let window_seconds = int_value(map, "windowSeconds", 1, 31_536_000)?;
    let max_count = int_value(map, "maxCount", 1, 1_000_000)?;
    let max_amount = opt_amount(map, "maxAmount")?;
    let action = req_enum(map, "action", &["REJECT", "FLAG"])?;
    let checklist = filtered(
        raw_checklist(map)?,
        &[
            "PRICING_SCOPE_VERIFIED",
            "FEE_OR_THRESHOLD_REVIEWED",
            "SCOPE_IMPACT_REVIEWED",
            "AUTHORITY_CONFIRMED",
        ],
    );
    if opt_bool(map, "proposeApproval")?.unwrap_or(false) {
        let actor = AuditActor::from_request(principal, request)?;
        let id = pg_types::new_v7();
        let now = Utc::now();
        let mut connection = state.pools.main.acquire().await.map_err(db)?;
        let approval_id = create_approval_on(
            &mut connection,
            actor.id,
            "VELOCITY_RULE",
            &id.to_string(),
            json!({
                "kind": "CREATE",
                "ruleAction": action.clone(),
                "scopeType": scope_type.clone(),
                "scopeValue": scope_value.clone(),
                "windowSeconds": window_seconds,
                "maxCount": max_count,
                "maxAmount": max_amount.map(|value| value.to_string()),
                "checklist": checklist.clone(),
            }),
            None,
            "STANDARD",
            None,
            Some(now + Duration::days(7)),
            "PENDING_REVIEW",
        )
        .await?;
        return Ok(common::json_response(
            StatusCode::ACCEPTED,
            &json!({
                "pendingApproval": true,
                "status": "PENDING_REVIEW",
                "approvalRequestId": approval_id.to_string(),
                "id": id.to_string(),
            }),
        ));
    }
    let id = pg_types::new_v7();
    let row = sqlx::query(
        "INSERT INTO velocity_rules (id, created_at, updated_at, scope_type, scope_value,
                                     window_seconds, max_count, max_amount, action, effective_from)
         VALUES ($1, now(), now(), $2::\"VelocityScopeType\", $3, $4, $5, $6,
                 $7::\"VelocityAction\", now())
         RETURNING id, version",
    )
    .bind(id)
    .bind(scope_type.as_str())
    .bind(scope_value.as_deref())
    .bind(i32::try_from(window_seconds).unwrap_or(1))
    .bind(i32::try_from(max_count).unwrap_or(1))
    .bind(max_amount)
    .bind(action.as_str())
    .fetch_one(&state.pools.main)
    .await
    .map_err(db)?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    write_audit_on(
        &mut connection,
        &actor,
        audit_enabled(state),
        "VELOCITY_RULE_CREATED",
        "VELOCITY_RULE",
        &id.to_string(),
        json!({}),
        json!({
            "scopeType": scope_type,
            "action": action,
            "windowSeconds": window_seconds,
            "maxCount": max_count,
            "version": row.try_get::<i32, _>("version").map_err(|_| ApiError::server_error())?,
            "checklist": checklist,
        }),
    )
    .await?;
    Ok(common::json_response(
        StatusCode::CREATED,
        &json!({
            "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
            "version": row.try_get::<i32, _>("version").map_err(|_| ApiError::server_error())?,
        }),
    ))
}

json_handler!(create_velocity_rule, create_velocity_rule_inner);

async fn deactivate_velocity_rule_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 1)?;
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["reason", "checklist"], &[])?;
    let reason = opt_str(map, "reason", 0, 500)?;
    let checklist = filtered(
        raw_checklist(map)?,
        &[
            "LIFECYCLE_SCOPE_REVIEWED",
            "EFFECTIVE_DATE_REVIEWED",
            "APPROVAL_PATH_CONFIRMED",
        ],
    );
    let rule = sqlx::query("SELECT id, active FROM velocity_rules WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(db)?
        .ok_or_else(|| {
            not_found(
                "VELOCITY_RULE_NOT_FOUND",
                "The velocity rule does not exist",
            )
        })?;
    let active: bool = rule
        .try_get("active")
        .map_err(|_| ApiError::server_error())?;
    if !active {
        return Err(conflict(
            "VELOCITY_RULE_ALREADY_INACTIVE",
            "The velocity rule is already inactive",
        ));
    }
    let pending = sqlx::query(
        "SELECT id FROM approval_requests
          WHERE subject_type = 'VELOCITY_RULE' AND subject_id = $1
            AND state IN ('DRAFT', 'PENDING_REVIEW')
          ORDER BY created_at LIMIT 1",
    )
    .bind(id.to_string())
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?;
    if let Some(pending) = pending {
        let approval_id: Uuid = pending
            .try_get("id")
            .map_err(|_| ApiError::server_error())?;
        return Err(conflict(
            "VELOCITY_RULE_PENDING_CHECKER",
            "A lifecycle change is already awaiting a checker",
        )
        .with_details(json!({ "approvalRequestId": approval_id.to_string() })));
    }
    let actor = AuditActor::from_request(principal, request)?;
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    let subject_id = id.to_string();
    let approval_id = create_approval_on(
        &mut connection,
        actor.id,
        "VELOCITY_RULE",
        &subject_id,
        json!({
            "action": "DEACTIVATE",
            "reason": reason,
            "checklist": checklist,
        }),
        reason.as_deref(),
        "STANDARD",
        None,
        Some(Utc::now() + Duration::days(7)),
        "PENDING_REVIEW",
    )
    .await?;
    Ok(common::json_response(
        StatusCode::ACCEPTED,
        &json!({
            "status": "PENDING_REVIEW",
            "approvalRequestId": approval_id.to_string(),
        }),
    ))
}

json_handler!(deactivate_velocity_rule, deactivate_velocity_rule_inner);

// ---------------------------------------------------------------------------
// Gateway inquiry schedules
// ---------------------------------------------------------------------------

fn opt_col_text(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<String>, _>(column).ok().flatten()
}

fn opt_col_uuid(row: &sqlx::postgres::PgRow, column: &str) -> Option<Uuid> {
    row.try_get::<Option<Uuid>, _>(column).ok().flatten()
}

fn opt_col_ts(row: &sqlx::postgres::PgRow, column: &str) -> Option<NaiveDateTime> {
    row.try_get::<Option<NaiveDateTime>, _>(column)
        .ok()
        .flatten()
}

fn opt_col_bool(row: &sqlx::postgres::PgRow, column: &str) -> Option<bool> {
    row.try_get::<Option<bool>, _>(column).ok().flatten()
}

fn inquiry_checklist(map: &Map<String, Value>) -> Result<Vec<String>, ApiError> {
    let items = opt_string_list(map, "checklist", 64, 10)?.unwrap_or_default();
    if items.iter().any(String::is_empty) {
        return Err(invalid(
            &["checklist"],
            "too_small",
            "String must contain at least one character",
        ));
    }
    Ok(items)
}

/// `flattenGatewayInquiry`: the joined list/detail document.
async fn flatten_inquiry(pool: &PgPool, id: Uuid) -> Result<Option<Value>, ApiError> {
    let row = sqlx::query(
        "SELECT gis.id, gis.status::text AS status, gis.source::text AS source,
                gis.operator_case_id, gis.created_at, gis.previous_next_check_at,
                gis.window_started_at, gis.next_run_at, gis.last_run_at, gis.attempts,
                gis.last_result, gis.last_error, gis.completed_at, gis.cancelled_at,
                gis.cancel_reason, gis.attempt_id,
                oc.state::text AS case_state, oc.priority::text AS case_priority,
                oc.kind::text AS case_kind,
                oc_attempt.reference AS case_attempt_reference,
                ri.our_reference AS case_our_reference,
                ri.provider_reference AS case_provider_reference,
                sb.email AS scheduled_by_email, cb.email AS cancelled_by_email,
                pa.reference AS attempt_reference, pa.status::text AS attempt_status,
                pa.substatus AS attempt_substatus, pa.terminal_at, pa.total_charged_amount,
                pa.currency AS attempt_currency, pa.provider_reference AS attempt_provider_reference,
                m.id AS merchant_id, m.trade_name, m.legal_name,
                r.code AS rail_code, r.name_en AS rail_name,
                g.id AS gateway_id, g.code AS gateway_code, g.name AS gateway_name,
                gs.supports_status_check
           FROM gateway_inquiry_schedules gis
           JOIN payment_attempts pa ON pa.id = gis.attempt_id
           LEFT JOIN operator_cases oc ON oc.id = gis.operator_case_id
           LEFT JOIN payment_attempts oc_attempt ON oc_attempt.id = oc.attempt_id
           LEFT JOIN reconciliation_items ri ON ri.id = oc.reconciliation_item_id
           LEFT JOIN users sb ON sb.id = gis.scheduled_by_user_id
           LEFT JOIN users cb ON cb.id = gis.cancelled_by_user_id
           LEFT JOIN merchants m ON m.id = pa.merchant_id
           LEFT JOIN rails r ON r.id = pa.rail_id
           LEFT JOIN rail_routes rr ON rr.id = pa.route_id
           LEFT JOIN gateways g ON g.id = rr.gateway_id
           LEFT JOIN gateway_versions gv ON gv.id = pa.gateway_version_id
           LEFT JOIN gateway_settings gs ON gs.gateway_version_id = gv.id
          WHERE gis.id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(db)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let status = row
        .try_get::<String, _>("status")
        .map_err(|_| ApiError::server_error())?;
    let active = ["SCHEDULED", "RUNNING", "RETRYING"].contains(&status.as_str());
    let attempt_status = opt_col_text(&row, "attempt_status").unwrap_or_default();
    let attempt_terminal = opt_col_ts(&row, "terminal_at").is_some()
        || ["SUCCEEDED", "FAILED", "EXPIRED", "CANCELLED", "BLOCKED"]
            .contains(&attempt_status.as_str());
    let next_run_at = opt_col_ts(&row, "next_run_at");
    let is_overdue = active && next_run_at.is_some_and(|value| value.and_utc() <= Utc::now());
    let can_cancel = ["SCHEDULED", "RETRYING"].contains(&status.as_str()) && !attempt_terminal;
    let can_retry =
        ["FAILED", "EXPIRED", "CANCELLED"].contains(&status.as_str()) && !attempt_terminal;
    let case_ref = opt_col_text(&row, "case_attempt_reference")
        .or_else(|| opt_col_text(&row, "case_our_reference"))
        .or_else(|| opt_col_text(&row, "case_provider_reference"))
        .or_else(|| opt_col_uuid(&row, "operator_case_id").map(|id| id.to_string()));
    let merchant_name = opt_col_text(&row, "trade_name")
        .filter(|value| !value.is_empty())
        .or_else(|| opt_col_text(&row, "legal_name"))
        .unwrap_or_default();
    let amount = row
        .try_get::<Option<Decimal>, _>("total_charged_amount")
        .ok()
        .flatten();
    Ok(Some(json!({
        "id": row.try_get::<Uuid, _>("id").map_err(|_| ApiError::server_error())?.to_string(),
        "status": status,
        "source": row.try_get::<String, _>("source").map_err(|_| ApiError::server_error())?,
        "operatorCaseId": opt_col_uuid(&row, "operator_case_id").map(|id| id.to_string()),
        "caseRef": case_ref,
        "caseState": opt_col_text(&row, "case_state"),
        "casePriority": opt_col_text(&row, "case_priority"),
        "caseType": opt_col_text(&row, "case_kind"),
        "attemptId": row.try_get::<Uuid, _>("attempt_id").map_err(|_| ApiError::server_error())?.to_string(),
        "attemptReference": opt_col_text(&row, "attempt_reference"),
        "attemptStatus": if attempt_status.is_empty() { Value::Null } else { Value::String(attempt_status) },
        "attemptSubstatus": opt_col_text(&row, "attempt_substatus"),
        "attemptTerminal": attempt_terminal,
        "merchantId": opt_col_uuid(&row, "merchant_id").map(|id| id.to_string()),
        "merchantName": merchant_name,
        "railCode": opt_col_text(&row, "rail_code"),
        "railName": opt_col_text(&row, "rail_name"),
        "gatewayId": opt_col_uuid(&row, "gateway_id").map(|id| id.to_string()),
        "gatewayCode": opt_col_text(&row, "gateway_code"),
        "gatewayName": opt_col_text(&row, "gateway_name"),
        "gatewaySupportsStatusCheck": opt_col_bool(&row, "supports_status_check").unwrap_or(false),
        "amount": opt_decimal_json(amount),
        "currency": opt_col_text(&row, "attempt_currency"),
        "providerReference": opt_col_text(&row, "attempt_provider_reference"),
        "scheduledByEmail": opt_col_text(&row, "scheduled_by_email"),
        "scheduledAt": opt_col_ts(&row, "created_at").map(iso_date),
        "previousNextCheckAt": opt_col_ts(&row, "previous_next_check_at").map(iso_date),
        "windowStartedAt": opt_col_ts(&row, "window_started_at").map(iso_date),
        "nextRunAt": next_run_at.map(iso_date),
        "lastRunAt": opt_col_ts(&row, "last_run_at").map(iso_date),
        "attempts": row.try_get::<i32, _>("attempts").map_err(|_| ApiError::server_error())?,
        "lastResult": opt_col_text(&row, "last_result"),
        "lastError": opt_col_text(&row, "last_error"),
        "completedAt": opt_col_ts(&row, "completed_at").map(iso_date),
        "cancelledAt": opt_col_ts(&row, "cancelled_at").map(iso_date),
        "cancelledByEmail": opt_col_text(&row, "cancelled_by_email"),
        "cancelReason": opt_col_text(&row, "cancel_reason"),
        "isOverdue": is_overdue,
        "canCancel": can_cancel,
        "canRunNow": can_cancel,
        "canRetry": can_retry,
    })))
}

async fn write_inquiry_audit(
    state: &AppState,
    actor: &AuditActor,
    schedule_id: Uuid,
    action: &str,
    before_json: Value,
    after_json: Value,
) -> Result<(), ApiError> {
    let mut connection = state.pools.main.acquire().await.map_err(db)?;
    let entity_id = schedule_id.to_string();
    write_audit_on(
        &mut connection,
        actor,
        audit_enabled(state),
        action,
        "GATEWAY_INQUIRY",
        &entity_id,
        before_json,
        after_json,
    )
    .await?;
    Ok(())
}

async fn cancel_inquiry_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 1)?;
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["reason", "checklist"], &[])?;
    let reason = match map.get("reason").and_then(Value::as_str) {
        Some(text) => {
            let trimmed = text.trim();
            if !(3..=500).contains(&js_len(trimmed)) {
                return Err(invalid(
                    &["reason"],
                    "too_small",
                    "The reason must be between 3 and 500 characters",
                ));
            }
            trimmed.to_owned()
        }
        None => return Err(invalid(&["reason"], "invalid_type", "Required")),
    };
    let checklist = inquiry_checklist(map)?;
    let schedule = sqlx::query(
        "SELECT gis.id, gis.status::text AS status, gis.next_run_at, gis.previous_next_check_at,
                gis.attempt_id, pa.status::text AS attempt_status, pa.terminal_at
           FROM gateway_inquiry_schedules gis
           JOIN payment_attempts pa ON pa.id = gis.attempt_id
          WHERE gis.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?
    .ok_or_else(|| {
        not_found(
            "GATEWAY_INQUIRY_NOT_FOUND",
            "The gateway inquiry schedule does not exist",
        )
    })?;
    let status: String = schedule
        .try_get("status")
        .map_err(|_| ApiError::server_error())?;
    if !["SCHEDULED", "RETRYING"].contains(&status.as_str()) {
        return Err(conflict(
            "INQUIRY_NOT_CANCELLABLE",
            "Only a scheduled or retrying inquiry can be cancelled",
        ));
    }
    let attempt_id: Uuid = schedule
        .try_get("attempt_id")
        .map_err(|_| ApiError::server_error())?;
    let attempt_status: String = schedule
        .try_get("attempt_status")
        .map_err(|_| ApiError::server_error())?;
    let terminal_at: Option<NaiveDateTime> = schedule
        .try_get("terminal_at")
        .map_err(|_| ApiError::server_error())?;
    let previous_next: Option<NaiveDateTime> = schedule
        .try_get("previous_next_check_at")
        .map_err(|_| ApiError::server_error())?;
    let next_run_at: NaiveDateTime = schedule
        .try_get("next_run_at")
        .map_err(|_| ApiError::server_error())?;
    let actor = AuditActor::from_request(principal, request)?;
    let now = Utc::now();
    let mut tx = state.pools.main.begin().await.map_err(db)?;
    let updated = sqlx::query(
        "UPDATE gateway_inquiry_schedules
            SET status = 'CANCELLED', cancelled_at = $2, cancelled_by_user_id = $3,
                cancel_reason = $4, updated_at = now()
          WHERE id = $1 AND status IN ('SCHEDULED', 'RETRYING')",
    )
    .bind(id)
    .bind(now.naive_utc())
    .bind(actor.id)
    .bind(reason.as_str())
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    if updated.rows_affected() == 0 {
        return Err(conflict(
            "INQUIRY_NOT_CANCELLABLE",
            "The inquiry changed state before it could be cancelled",
        ));
    }
    if terminal_at.is_none() && ["UNKNOWN", "VERIFYING"].contains(&attempt_status.as_str()) {
        sqlx::query(
            "UPDATE payment_attempts SET next_check_at = $2, updated_at = now()
              WHERE id = $1 AND terminal_at IS NULL",
        )
        .bind(attempt_id)
        .bind(previous_next)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    }
    tx.commit().await.map_err(db)?;
    write_inquiry_audit(
        state,
        &actor,
        id,
        "GATEWAY_INQUIRY_CANCELLED",
        json!({ "status": status, "nextRunAt": iso_date(next_run_at) }),
        json!({ "status": "CANCELLED", "reason": reason, "checklist": checklist }),
    )
    .await?;
    Ok(common::json_ok(&json!({
        "schedule": flatten_inquiry(&state.pools.main, id).await?,
    })))
}

json_handler!(cancel_inquiry, cancel_inquiry_inner);

async fn run_inquiry_now_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 1)?;
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["reason", "checklist"], &[])?;
    let reason = opt_str(map, "reason", 0, 500)?;
    let checklist = inquiry_checklist(map)?;
    let schedule = sqlx::query(
        "SELECT gis.id, gis.status::text AS status, gis.next_run_at, gis.attempt_id,
                pa.status::text AS attempt_status, pa.terminal_at
           FROM gateway_inquiry_schedules gis
           JOIN payment_attempts pa ON pa.id = gis.attempt_id
          WHERE gis.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?
    .ok_or_else(|| {
        not_found(
            "GATEWAY_INQUIRY_NOT_FOUND",
            "The gateway inquiry schedule does not exist",
        )
    })?;
    let status: String = schedule
        .try_get("status")
        .map_err(|_| ApiError::server_error())?;
    if !["SCHEDULED", "RETRYING"].contains(&status.as_str()) {
        return Err(conflict(
            "INQUIRY_NOT_RUNNABLE",
            "Only a scheduled or retrying inquiry can run now",
        ));
    }
    let attempt_status: String = schedule
        .try_get("attempt_status")
        .map_err(|_| ApiError::server_error())?;
    let terminal_at: Option<NaiveDateTime> = schedule
        .try_get("terminal_at")
        .map_err(|_| ApiError::server_error())?;
    if terminal_at.is_some() || !["UNKNOWN", "VERIFYING"].contains(&attempt_status.as_str()) {
        return Err(conflict(
            "ATTEMPT_NOT_INQUIRABLE",
            "The payment attempt is no longer inquirable",
        ));
    }
    let attempt_id: Uuid = schedule
        .try_get("attempt_id")
        .map_err(|_| ApiError::server_error())?;
    let previous_next: NaiveDateTime = schedule
        .try_get("next_run_at")
        .map_err(|_| ApiError::server_error())?;
    let actor = AuditActor::from_request(principal, request)?;
    let now = Utc::now();
    let mut tx = state.pools.main.begin().await.map_err(db)?;
    sqlx::query(
        "UPDATE gateway_inquiry_schedules
            SET status = 'SCHEDULED', window_started_at = $2, next_run_at = $2, last_error = NULL,
                updated_at = now()
          WHERE id = $1",
    )
    .bind(id)
    .bind(now.naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    sqlx::query(
        "UPDATE payment_attempts SET status = 'VERIFYING', next_check_at = $2, updated_at = now()
          WHERE id = $1",
    )
    .bind(attempt_id)
    .bind(now.naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    tx.commit().await.map_err(db)?;
    write_inquiry_audit(
        state,
        &actor,
        id,
        "GATEWAY_INQUIRY_RUN_NOW",
        json!({ "status": status, "nextRunAt": iso_date(previous_next) }),
        json!({
            "status": "SCHEDULED",
            "nextRunAt": iso(now),
            "reason": reason,
            "checklist": checklist,
        }),
    )
    .await?;
    Ok(common::json_ok(&json!({
        "schedule": flatten_inquiry(&state.pools.main, id).await?,
    })))
}

json_handler!(run_inquiry_now, run_inquiry_now_inner);

async fn retry_inquiry_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = uuid_param(request, 1)?;
    let body = read_body_or_empty(request, payload).await?;
    let map = body_object(&body)?;
    no_unknown(map, &["reason", "checklist"], &[])?;
    let reason = opt_str(map, "reason", 0, 500)?;
    let checklist = inquiry_checklist(map)?;
    let schedule = sqlx::query(
        "SELECT gis.id, gis.status::text AS status, gis.next_run_at, gis.attempt_id,
                pa.status::text AS attempt_status, pa.terminal_at
           FROM gateway_inquiry_schedules gis
           JOIN payment_attempts pa ON pa.id = gis.attempt_id
          WHERE gis.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(db)?
    .ok_or_else(|| {
        not_found(
            "GATEWAY_INQUIRY_NOT_FOUND",
            "The gateway inquiry schedule does not exist",
        )
    })?;
    let status: String = schedule
        .try_get("status")
        .map_err(|_| ApiError::server_error())?;
    if !["FAILED", "EXPIRED", "CANCELLED"].contains(&status.as_str()) {
        return Err(conflict(
            "INQUIRY_NOT_RETRYABLE",
            "Only a failed, expired or cancelled inquiry can be retried",
        ));
    }
    let attempt_status: String = schedule
        .try_get("attempt_status")
        .map_err(|_| ApiError::server_error())?;
    let terminal_at: Option<NaiveDateTime> = schedule
        .try_get("terminal_at")
        .map_err(|_| ApiError::server_error())?;
    if terminal_at.is_some() || !["UNKNOWN", "VERIFYING"].contains(&attempt_status.as_str()) {
        return Err(conflict(
            "ATTEMPT_NOT_INQUIRABLE",
            "The payment attempt is no longer inquirable",
        ));
    }
    let attempt_id: Uuid = schedule
        .try_get("attempt_id")
        .map_err(|_| ApiError::server_error())?;
    let previous_next: NaiveDateTime = schedule
        .try_get("next_run_at")
        .map_err(|_| ApiError::server_error())?;
    let actor = AuditActor::from_request(principal, request)?;
    let now = Utc::now();
    let mut tx = state.pools.main.begin().await.map_err(db)?;
    sqlx::query(
        "UPDATE gateway_inquiry_schedules
            SET status = 'SCHEDULED', window_started_at = $2, next_run_at = $2, attempts = 0,
                last_error = NULL, last_result = NULL, completed_at = NULL, cancelled_at = NULL,
                cancelled_by_user_id = NULL, cancel_reason = NULL, updated_at = now()
          WHERE id = $1",
    )
    .bind(id)
    .bind(now.naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    sqlx::query(
        "UPDATE payment_attempts SET status = 'VERIFYING', next_check_at = $2, updated_at = now()
          WHERE id = $1",
    )
    .bind(attempt_id)
    .bind(now.naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    tx.commit().await.map_err(db)?;
    write_inquiry_audit(
        state,
        &actor,
        id,
        "GATEWAY_INQUIRY_RETRIED",
        json!({ "status": status, "nextRunAt": iso_date(previous_next) }),
        json!({
            "status": "SCHEDULED",
            "nextRunAt": iso(now),
            "reason": reason,
            "checklist": checklist,
        }),
    )
    .await?;
    Ok(common::json_ok(&json!({
        "schedule": flatten_inquiry(&state.pools.main, id).await?,
    })))
}

json_handler!(retry_inquiry, retry_inquiry_inner);

// ---------------------------------------------------------------------------
// Pure-helper tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn object_of(value: &str) -> Value {
        serde_json::from_str(value).expect("valid JSON fixture")
    }

    #[test]
    fn only_a_draft_version_is_editable() {
        assert!(assert_editable_state("DRAFT").is_ok());
        let error = assert_editable_state("LIVE").expect_err("LIVE is immutable");
        assert_eq!(error.status, 409);
        assert_eq!(error.code, "GATEWAY_VERSION_NOT_EDITABLE");
        assert_eq!(
            error.details.as_ref().and_then(|value| value.get("state")),
            Some(&Value::String("LIVE".to_owned()))
        );
    }

    #[test]
    fn rollback_targets_must_have_been_live() {
        assert!(rollback_state_eligible("LIVE"));
        assert!(rollback_state_eligible("SUPERSEDED"));
        assert!(rollback_state_eligible("ROLLED_BACK"));
        assert!(!rollback_state_eligible("DRAFT"));
        assert!(!rollback_state_eligible("PENDING_APPROVAL"));
        assert!(!rollback_state_eligible("SANDBOX_VERIFIED"));
    }

    #[test]
    fn amount_grammar_matches_the_zod_regex() {
        for valid in ["0", "0.0000", "100.0000", "12345678901234.1234", "10.5"] {
            assert!(amount_syntax(valid), "{valid}");
        }
        for invalid in [
            "",
            "-1",
            "1.",
            ".5",
            "1.23456",
            "123456789012345",
            "1e3",
            " 1",
            "1,0",
            "+1",
        ] {
            assert!(!amount_syntax(invalid), "{invalid}");
        }
        assert_eq!(
            parse_amount_text("100.5000", &["amount"]).expect("decimal"),
            Decimal::from_str("100.5").expect("decimal")
        );
    }

    #[test]
    fn percentage_grammar_keeps_six_decimals() {
        assert!(percentage_syntax("0.030000"));
        assert!(percentage_syntax("100"));
        assert!(!percentage_syntax("0.0300000"));
        assert!(!percentage_syntax("-0.03"));
        assert_eq!(
            parse_amount_text("0.0300", &["rate"]).expect("decimal"),
            Decimal::from_str("0.03").expect("decimal")
        );
    }

    #[test]
    fn rail_field_types_upper_case_to_the_prisma_enum() {
        assert_eq!(rail_field_type("phone"), "PHONE");
        assert_eq!(rail_field_type("number"), "NUMBER");
        assert_eq!(rail_field_type("card_number"), "CARD_NUMBER");
        assert_eq!(rail_field_type("birth_year"), "BIRTH_YEAR");
        assert_eq!(rail_field_type("from_list"), "FROM_LIST");
        assert_eq!(rail_field_type("wallet_id"), "WALLET_ID");
    }

    #[test]
    fn content_type_mapping_matches_the_ts_table() {
        assert_eq!(
            content_type_enum(Some(" Application/JSON ")),
            Some("APPLICATION_JSON")
        );
        assert_eq!(
            content_type_enum(Some("application/x-www-form-urlencoded")),
            Some("APPLICATION_FORM_URLENCODED")
        );
        assert_eq!(content_type_enum(Some("text/plain")), Some("TEXT_PLAIN"));
        assert_eq!(content_type_enum(Some("application/octet-stream")), None);
        assert_eq!(content_type_enum(None), None);
    }

    #[test]
    fn credential_entries_validate_and_default_the_secret_flag() {
        let body = object_of(r#"{"key":"MID","type":"HEADER","value":"123"}"#);
        let map = body.as_object().expect("object");
        let entry = parse_credential_entry(map).expect("entry");
        assert!(entry.is_secret, "isSecret defaults to true");
        assert_eq!(entry.key, "MID");

        let body = object_of(r#"{"key":"MID","type":"COOKIE","value":"x","isSecret":false}"#);
        let error = parse_credential_entry(body.as_object().expect("object"))
            .expect_err("COOKIE is not a credential type");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "INVALID_BODY");
    }

    #[test]
    fn commission_tiers_accept_an_array_or_the_legacy_object() {
        assert!(validate_tiers(&object_of(r#"[{"upto":"100","fee":"1"}]"#)).is_ok());
        assert!(validate_tiers(&object_of(r#"{"0":{"upto":"100"}}"#)).is_ok());
        assert!(validate_tiers(&object_of(r#"[]"#)).is_ok());
        assert!(validate_tiers(&object_of(r#""tiers""#)).is_err());
        assert!(validate_tiers(&object_of(r#"[1,2]"#)).is_err());
    }

    #[test]
    fn maintenance_windows_require_an_ordered_pair() {
        let windows = object_of(
            r#"[{"start":"2026-12-01T00:00:00Z","end":"2026-12-01T02:00:00Z","note":"upgrade"}]"#,
        );
        let parsed = validate_maintenance_windows(&windows).expect("valid window");
        assert_eq!(parsed.len(), 1);
        assert_eq!(
            parsed[0].get("note"),
            Some(&Value::String("upgrade".to_owned())),
            "unknown keys are kept as stored"
        );

        let backwards =
            object_of(r#"[{"start":"2026-12-01T02:00:00Z","end":"2026-12-01T01:00:00Z"}]"#);
        let error = validate_maintenance_windows(&backwards).expect_err("end before start");
        assert_eq!(error.code, "MAINTENANCE_WINDOW_INVALID");

        let invalid = object_of(r#"[{"start":"not-a-date","end":"2026-12-01T01:00:00Z"}]"#);
        assert_eq!(
            validate_maintenance_windows(&invalid)
                .expect_err("invalid instant")
                .code,
            "MAINTENANCE_WINDOW_INVALID"
        );
    }

    #[test]
    fn mismatch_tolerance_must_be_an_amount() {
        let valid = object_of(r#"{"tolerance_amount":"0.25"}"#);
        assert!(validate_mismatch_tolerance(valid.as_object().expect("object")).is_ok());
        let legacy = object_of(r#"{"toleranceAmount":0.25}"#);
        assert!(validate_mismatch_tolerance(legacy.as_object().expect("object")).is_ok());
        let invalid = object_of(r#"{"tolerance_amount":"0.25555"}"#);
        assert_eq!(
            validate_mismatch_tolerance(invalid.as_object().expect("object"))
                .expect_err("too many decimals")
                .code,
            "MISMATCH_TOLERANCE_INVALID"
        );
    }

    #[test]
    fn js_instants_accept_iso_date_only_and_naive_forms() {
        assert!(parse_js_instant("2026-12-01T10:00:00Z").is_some());
        assert!(parse_js_instant("2026-12-01T10:00:00.123+02:00").is_some());
        assert!(parse_js_instant("2026-12-01T10:00:00").is_some());
        assert!(parse_js_instant("2026-12-01").is_some());
        assert!(parse_js_instant("01/12/2026").is_none());
    }

    #[test]
    fn amount_pipeline_contract_is_exact() {
        let good = AmountSetting {
            amount_scale: 1000,
            amount_precision: 4,
            amount_rounding: "NONE".to_owned(),
            amount_format: "STRING_DECIMAL".to_owned(),
        };
        assert!(run_amount_pipeline_contract(Some(&good)).passed);
        let too_precise = AmountSetting {
            amount_precision: 5,
            ..good.clone()
        };
        assert!(!run_amount_pipeline_contract(Some(&too_precise)).passed);
        let bad_scale = AmountSetting {
            amount_scale: 10,
            ..good.clone()
        };
        assert!(!run_amount_pipeline_contract(Some(&bad_scale)).passed);
        assert!(!run_amount_pipeline_contract(None).passed);
        let nearest = AmountSetting {
            amount_rounding: "NEAREST".to_owned(),
            amount_precision: 2,
            ..good
        };
        assert!(run_amount_pipeline_contract(Some(&nearest)).passed);
    }

    #[test]
    fn reference_contract_checks_prefix_template_and_pattern() {
        let good =
            object_of(r#"{"prefix":"PA-","template":"{reference}","pattern":"^PA-[A-Z0-9-]+$"}"#);
        assert!(run_reference_format_contract(Some(&good)).passed);
        let bad_pattern = object_of(r#"{"prefix":"PA-","template":"{reference}","pattern":"^XX"}"#);
        assert!(!run_reference_format_contract(Some(&bad_pattern)).passed);
        let missing_template = object_of(r#"{"prefix":"PA-","pattern":"^PA-"}"#);
        assert!(!run_reference_format_contract(Some(&missing_template)).passed);
        assert!(!run_reference_format_contract(None).passed);
    }

    #[tokio::test]
    async fn go_live_gates_pass_only_with_complete_evidence() {
        let mut evidence = GoLiveEvidence {
            scenario_results: sandbox_scenario_results(None).await,
            amount_pipeline_contract_passed: true,
            reference_format_contract_passed: true,
            cryptographic_signature_contract_passed: true,
            channels: vec![ChannelEvidence {
                channel_type: "WEBHOOK".to_owned(),
                verification_method: "HMAC_BODY".to_owned(),
                must_inquire: false,
            }],
            rollback_version_id: Some("v1".to_owned()),
            route_limits_previewed: true,
            commission_profile_previewed: true,
            statement_parser_previewed: true,
            evidence_level: "VERIFIED".to_owned(),
            pan_field_count: 0,
            canary_traffic_plan_configured: true,
            route_alerts_configured: true,
            runbooks_configured: true,
            ..GoLiveEvidence::default()
        };
        let report = validate_go_live(&evidence, "maker", "checker", None);
        assert!(report.passed, "{:?}", report.failed_gate_ids);
        assert_eq!(report.gates.len(), 12);

        let same_user = validate_go_live(&evidence, "maker", "maker", None);
        assert!(!same_user.passed);
        assert!(same_user
            .failed_gate_ids
            .contains(&"MAKER_CHECKER_APPROVAL".to_owned()));

        evidence.rollback_version_id = None;
        let no_rollback = validate_go_live(&evidence, "maker", "checker", None);
        assert!(no_rollback
            .failed_gate_ids
            .contains(&"ROLLBACK_VERSION".to_owned()));
        let fallback = validate_go_live(&evidence, "maker", "checker", Some(Uuid::nil()));
        assert!(!fallback
            .failed_gate_ids
            .contains(&"ROLLBACK_VERSION".to_owned()));

        evidence.pan_field_count = 2;
        assert!(validate_go_live(&evidence, "maker", "checker", None)
            .failed_gate_ids
            .contains(&"PCI_SCOPE_REVIEW".to_owned()));
    }

    #[tokio::test]
    async fn weak_channels_and_high_risk_need_their_evidence() {
        let mut evidence = GoLiveEvidence {
            scenario_results: sandbox_scenario_results(None).await,
            amount_pipeline_contract_passed: true,
            reference_format_contract_passed: true,
            cryptographic_signature_contract_passed: true,
            channels: vec![ChannelEvidence {
                channel_type: "WEBHOOK".to_owned(),
                verification_method: "SHARED_TOKEN".to_owned(),
                must_inquire: false,
            }],
            rollback_version_id: Some("v1".to_owned()),
            route_limits_previewed: true,
            commission_profile_previewed: true,
            statement_parser_previewed: true,
            evidence_level: "HIGH_RISK".to_owned(),
            canary_traffic_plan_configured: true,
            route_alerts_configured: true,
            runbooks_configured: true,
            ..GoLiveEvidence::default()
        };
        let report = validate_go_live(&evidence, "maker", "checker", None);
        assert!(report
            .failed_gate_ids
            .contains(&"CHANNEL_VERIFICATION_STRENGTH".to_owned()));
        assert!(report
            .failed_gate_ids
            .contains(&"EVIDENCE_LEVEL".to_owned()));

        evidence.high_risk_executive_acceptance_signed = true;
        assert!(!validate_go_live(&evidence, "maker", "checker", None)
            .failed_gate_ids
            .contains(&"EVIDENCE_LEVEL".to_owned()));

        evidence.channels.clear();
        let empty = validate_go_live(&evidence, "maker", "checker", None);
        assert!(empty
            .failed_gate_ids
            .contains(&"CHANNEL_VERIFICATION_STRENGTH".to_owned()));
    }

    #[tokio::test]
    async fn sandbox_scenarios_are_the_fifteen_ts_names() {
        let results = sandbox_scenario_results(None).await;
        assert_eq!(results.len(), 15);
        for (index, scenario) in MOCK_SCENARIOS.iter().enumerate() {
            assert_eq!(results[index].scenario, *scenario);
            assert!(results[index].passed, "{}", results[index].details);
        }
        assert_eq!(results[0].scenario, "HAPPY_PATH");
        assert_eq!(results[14].scenario, "CROSS_ENVIRONMENT_WEBHOOK");
        assert_eq!(
            results[0].details,
            "the payment succeeded with the charged amount"
        );
        // A selected subset runs only the named scenarios.
        let subset = sandbox_scenario_results(Some(&["CANCEL".to_owned()])).await;
        assert_eq!(subset.len(), 1);
        assert_eq!(subset[0].scenario, "CANCEL");
    }

    #[test]
    fn gateway_create_validates_code_and_defaults() {
        let body =
            object_of(r#"{"code":"acme-otp","name":"Acme","operator":"Acme Ltd","kind":"DIRECT"}"#);
        let parsed = parse_gateway_create(&body).expect("gateway");
        assert_eq!(parsed.country, "LY");
        assert!(parsed.aliases.is_empty());
        assert_eq!(parsed.verification_state, "UNVERIFIED");
        assert_eq!(parsed.risk_class, "NORMAL");

        let bad_code =
            object_of(r#"{"code":"Acme OTP","name":"Acme","operator":"Acme Ltd","kind":"DIRECT"}"#);
        assert_eq!(
            parse_gateway_create(&bad_code)
                .expect_err("uppercase/space refused")
                .code,
            "INVALID_BODY"
        );
        let extra = object_of(
            r#"{"code":"acme","name":"Acme","operator":"Acme Ltd","kind":"DIRECT","x":1}"#,
        );
        assert_eq!(
            parse_gateway_create(&extra).expect_err("strict").code,
            "INVALID_BODY"
        );
    }

    #[test]
    fn gateway_patch_uppercases_the_country() {
        let body = object_of(r#"{"country":"ly"}"#);
        let parsed = parse_gateway_patch(&body).expect("patch");
        assert_eq!(parsed.country.as_deref(), Some("LY"));
        let empty = object_of("{}");
        let parsed = parse_gateway_patch(&empty).expect("empty patch");
        assert!(parsed.code.is_none());
        assert!(parsed.country.is_none());
        let with_audit = object_of(
            r#"{"name":"Renamed","reason":"Clarify the gateway name","checklist":["IMPACT_REVIEWED"]}"#,
        );
        let parsed = parse_gateway_patch(&with_audit).expect("audited patch");
        assert_eq!(parsed.name.as_deref(), Some("Renamed"));
        let bad_checklist = object_of(r#"{"checklist":[42]}"#);
        assert_eq!(
            parse_gateway_patch(&bad_checklist)
                .expect_err("checklist items must be strings")
                .code,
            "INVALID_BODY"
        );
    }

    #[test]
    fn strict_checklists_reject_unknown_entries() {
        let body = object_of(r#"{"reason":"a good reason","checklist":["GATES_REVIEWED"]}"#);
        let map = body.as_object().expect("object");
        let checklist = parse_checklist(map, &["GATES_REVIEWED"]).expect("allowed");
        assert_eq!(checklist, vec!["GATES_REVIEWED".to_owned()]);

        let body = object_of(r#"{"checklist":["NOT_ALLOWED"]}"#);
        let map = body.as_object().expect("object");
        assert_eq!(
            parse_checklist(map, &["GATES_REVIEWED"])
                .expect_err("unknown entry")
                .code,
            "INVALID_BODY"
        );
    }

    #[test]
    fn flow_transform_usages_are_validated_before_the_delete() {
        let body = object_of(
            r#"{
              "flows": [{
                "phase": "INITIATE",
                "steps": [{
                  "type": "HTTP",
                  "sideEffect": "READ_ONLY",
                  "retryPolicy": "SAFE",
                  "parameters": [{
                    "place": "BODY",
                    "key": "amount",
                    "source": "ATTEMPT",
                    "transforms": [{"op": "scale", "args": [1000]}]
                  }],
                  "outputs": []
                }]
              }]
            }"#,
        );
        let flows = parse_flows_body(&body).expect("flows");
        assert!(validate_flow_transforms(&flows).is_ok());

        let body = object_of(
            r#"{
              "flows": [{
                "phase": "INITIATE",
                "steps": [{
                  "type": "HTTP",
                  "sideEffect": "READ_ONLY",
                  "retryPolicy": "SAFE",
                  "parameters": [{
                    "place": "BODY",
                    "key": "amount",
                    "source": "ATTEMPT",
                    "transforms": [{"op": "not_a_real_transform"}]
                  }],
                  "outputs": []
                }]
              }]
            }"#,
        );
        let flows = parse_flows_body(&body).expect("flows");
        assert_eq!(
            validate_flow_transforms(&flows)
                .expect_err("unknown op")
                .code,
            "INVALID_TRANSFORM_PIPE"
        );
    }

    #[test]
    fn flow_content_type_is_a_mime_not_the_enum_name() {
        let body = object_of(
            r#"{
              "flows": [{
                "phase": "INITIATE",
                "steps": [{
                  "type": "HTTP",
                  "contentType": "application/json",
                  "sideEffect": "READ_ONLY",
                  "retryPolicy": "SAFE"
                }]
              }]
            }"#,
        );
        let flows = parse_flows_body(&body).expect("flows");
        assert_eq!(
            content_type_enum(flows[0].steps[0].content_type.as_deref()),
            Some("APPLICATION_JSON")
        );
        assert!(flows[0].steps[0].idempotency_config.is_none());
    }

    #[test]
    fn invalid_credentials_reference_is_not_silently_accepted() {
        // A credential entry with an oversized value is refused before sealing.
        let oversized = format!(
            r#"{{"key":"MID","type":"HEADER","value":"{}"}}"#,
            "x".repeat(4097)
        );
        let body = object_of(&oversized);
        let error =
            parse_credential_entry(body.as_object().expect("object")).expect_err("value too long");
        assert_eq!(error.status, 400);
    }
}
