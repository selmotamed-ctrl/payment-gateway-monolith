//! Gateway lifecycle (suspend/resume/retire) and gateway-level circuit-breaker overrides.
//!
//! Suspension and retirement are restrictive actions and take effect immediately with a reason and
//! an audit row. Resume and forcing the breaker back to `HEALTHY` loosen the control, so they go
//! through a `GATEWAY` maker-checker approval executed by `pg-gov-exec::gateway`. Forcing
//! `DEGRADED` / `OPEN_BREAKER`, or clearing an override that is not making the gateway healthier,
//! is immediate and audited, mirroring the route-health override rules.

#![forbid(unsafe_code)]

use chrono::{DateTime, Duration, Utc};
use ntex::http::{header::CONTENT_TYPE, StatusCode};
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::ApiError;
use pg_http::{Authn, BodyRule, Channel, Policy};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::routes::checkout::visible_rails;
use crate::routes::write_support::{create_approval_on, write_audit_on, AuditActor};
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

const JSON_LIMIT: u64 = MAX_JSON_BODY_BYTES_DEFAULT;
const SUSPEND_CHECKS: &[&str] = &[
    "IMPACT_REVIEWED",
    "REASON_DOCUMENTED",
    "ROUTE_FAILOVER_READY",
    "SUSPENSION_AUTHORITY_CONFIRMED",
];

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        mounted(
            "POST",
            "/internal/admin/gateways/:id/suspend",
            &["gateway:write"],
            "gateway lifecycle: suspend",
            suspend,
        ),
        mounted(
            "POST",
            "/internal/admin/gateways/:id/resume",
            &["gateway:write"],
            "gateway lifecycle: resume",
            resume,
        ),
        mounted(
            "POST",
            "/internal/admin/gateways/:id/retire",
            &["gateway:write"],
            "gateway lifecycle: retire",
            retire,
        ),
        mounted(
            "POST",
            "/internal/admin/gateways/:id/health/override",
            &["gateway:write"],
            "gateway lifecycle: health override",
            health_override,
        ),
        mounted(
            "POST",
            "/internal/admin/gateways/:id/health/override/clear",
            &["gateway:write"],
            "gateway lifecycle: health override clear",
            clear_health_override,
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
            principal: Option<&'a pg_domain_auth::Principal>,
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

fn audit_enabled(state: &AppState) -> bool {
    state.pools.audit.is_some()
}

fn gateway_id(request: &HttpRequest) -> Result<Uuid, ApiError> {
    let path = request.path().trim_end_matches('/');
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let Some(index) = segments.iter().position(|segment| *segment == "gateways") else {
        return Err(ApiError::new(
            400,
            "INVALID_BODY",
            "The gateway id is required",
        ));
    };
    let raw = segments
        .get(index + 1)
        .copied()
        .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "The gateway id is required"))?;
    Uuid::parse_str(raw)
        .map_err(|_| ApiError::new(400, "INVALID_BODY", "The gateway id must be a UUID"))
}

async fn read_json(
    request: &HttpRequest,
    payload: Payload,
) -> Result<Map<String, Value>, ApiError> {
    let content_type = request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    if !content_type.is_some_and(crate::http::is_json_content_type) {
        return Ok(Map::new());
    }
    let bytes = crate::http::read_payload(payload, JSON_LIMIT).await?;
    if bytes.is_empty() {
        return Ok(Map::new());
    }
    let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
    if !matches!(first, Some(&b'{')) {
        return Err(ApiError::malformed_json());
    }
    let value = crate::http::parse_json_body(bytes.as_ref())?;
    value
        .as_object()
        .cloned()
        .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "The request body must be an object"))
}

fn body_text(
    map: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
    required: bool,
) -> Result<Option<String>, ApiError> {
    match map.get(key) {
        None | Some(Value::Null) => {
            if required {
                Err(ApiError::new(
                    400,
                    "VALIDATION_FAILED",
                    format!("{key} is required"),
                ))
            } else {
                Ok(None)
            }
        }
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            if trimmed.len() < min || trimmed.len() > max {
                return Err(ApiError::new(
                    400,
                    "VALIDATION_FAILED",
                    format!("{key} must be between {min} and {max} characters"),
                ));
            }
            Ok(Some(trimmed.to_owned()))
        }
        Some(_) => Err(ApiError::new(
            400,
            "VALIDATION_FAILED",
            format!("{key} must be a string"),
        )),
    }
}

fn checklist(map: &Map<String, Value>, allowed: &[&str]) -> Result<Vec<String>, ApiError> {
    let Some(value) = map.get("checklist") else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(ApiError::new(
            400,
            "VALIDATION_FAILED",
            "checklist must be an array of strings",
        ));
    };
    let mut result = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str() else {
            return Err(ApiError::new(
                400,
                "VALIDATION_FAILED",
                "checklist must be an array of strings",
            ));
        };
        if !allowed.contains(&text) {
            return Err(ApiError::new(
                400,
                "VALIDATION_FAILED",
                format!("Unknown checklist item '{text}'"),
            ));
        }
        result.push(text.to_owned());
    }
    Ok(result)
}

fn override_expiry(
    map: &Map<String, Value>,
    now: DateTime<Utc>,
) -> Result<DateTime<Utc>, ApiError> {
    let max = now + Duration::days(30);
    match map.get("expiresAt") {
        None | Some(Value::Null) => Ok(now + Duration::days(7)),
        Some(Value::String(raw)) => {
            let parsed = DateTime::parse_from_rfc3339(raw)
                .map_err(|_| {
                    ApiError::new(
                        400,
                        "VALIDATION_FAILED",
                        "expiresAt must be an ISO-8601 date-time",
                    )
                })?
                .with_timezone(&Utc);
            if parsed <= now || parsed > max {
                return Err(ApiError::new(
                    400,
                    "VALIDATION_FAILED",
                    "expiresAt must be in the future and at most 30 days away",
                ));
            }
            Ok(parsed)
        }
        Some(_) => Err(ApiError::new(
            400,
            "VALIDATION_FAILED",
            "expiresAt must be a string",
        )),
    }
}

#[allow(clippy::too_many_arguments)]
async fn insert_status_event(
    conn: &mut PgConnection,
    gateway_id: Uuid,
    from_status: Option<&str>,
    to_status: &str,
    action: &str,
    reason_code: Option<&str>,
    reason: Option<&str>,
    actor_id: Uuid,
    approval_id: Option<Uuid>,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO gateway_status_events
           (id, created_at, gateway_id, from_status, to_status, action, reason_code, reason,
            actor_user_id, approval_request_id)
         VALUES ($1, now(), $2, $3::\"GatewayStatus\", $4::\"GatewayStatus\", $5, $6, $7, $8, $9)",
    )
    .bind(pg_types::new_v7())
    .bind(gateway_id)
    .bind(from_status)
    .bind(to_status)
    .bind(action)
    .bind(reason_code)
    .bind(reason)
    .bind(actor_id)
    .bind(approval_id)
    .execute(&mut *conn)
    .await
    .map_err(|_| ApiError::server_error())?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn insert_health_event(
    conn: &mut PgConnection,
    gateway_id: Uuid,
    from_state: Option<&str>,
    to_state: &str,
    source: &str,
    reason: &str,
    evidence: Value,
    actor_id: Uuid,
    approval_id: Option<Uuid>,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO gateway_health_events
           (id, created_at, gateway_id, from_state, to_state, source, reason, evidence_json,
            actor_user_id, approval_request_id)
         VALUES ($1, now(), $2, $3::\"HealthState\", $4::\"HealthState\",
                 $5::\"RouteHealthEventSource\", $6, $7::jsonb, $8, $9)",
    )
    .bind(pg_types::new_v7())
    .bind(gateway_id)
    .bind(from_state)
    .bind(to_state)
    .bind(source)
    .bind(reason)
    .bind(evidence)
    .bind(actor_id)
    .bind(approval_id)
    .execute(&mut *conn)
    .await
    .map_err(|_| ApiError::server_error())?;
    Ok(())
}

fn health_severity(value: &str) -> u8 {
    match value {
        "OPEN_BREAKER" => 2,
        "DEGRADED" => 1,
        _ => 0,
    }
}

/// Clearing an override loosens the breaker when the override is more severe than the computed
/// state (for example clearing a forced `HEALTHY` on an actually open breaker, or clearing an
/// `OPEN_BREAKER` override back to a healthy route set). Equal or stricter states are immediate.
fn clear_loosens(override_state: &str, computed_state: &str) -> bool {
    health_severity(override_state) > health_severity(computed_state)
}

json_handler!(suspend, suspend_inner);
async fn suspend_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&pg_domain_auth::Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = gateway_id(request)?;
    let map = read_json(request, payload).await?;
    let reason = body_text(&map, "reason", 10, 500, true)?.unwrap_or_default();
    let reason_code = body_text(&map, "reasonCode", 1, 64, false)?;
    let checks = checklist(&map, SUSPEND_CHECKS)?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(|_| ApiError::server_error())?;
    let row = sqlx::query("SELECT status::text AS status FROM gateways WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::server_error())?
        .ok_or_else(|| ApiError::new(404, "GATEWAY_NOT_FOUND", "The gateway does not exist"))?;
    let current: String = row
        .try_get("status")
        .map_err(|_| ApiError::server_error())?;
    if current == "SUSPENDED" {
        tx.rollback().await.ok();
        return Ok(crate::routes::common::json_ok(&json!({
            "id": id.to_string(),
            "status": "SUSPENDED",
        })));
    }
    if current != "LIVE" {
        return Err(ApiError::new(
            409,
            "GATEWAY_NOT_LIVE",
            format!("Only a LIVE gateway can be suspended (current status: {current})"),
        )
        .with_details(json!({ "status": current })));
    }
    sqlx::query("UPDATE gateways SET status = 'SUSPENDED', updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::server_error())?;
    insert_status_event(
        &mut tx,
        id,
        Some(&current),
        "SUSPENDED",
        "SUSPEND",
        reason_code.as_deref(),
        Some(&reason),
        actor.id,
        None,
    )
    .await?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "GATEWAY_SUSPENDED",
        "GATEWAY",
        &id.to_string(),
        json!({ "status": current }),
        json!({ "status": "SUSPENDED", "reason": reason, "reasonCode": reason_code, "checklist": checks }),
    )
    .await?;
    tx.commit().await.map_err(|_| ApiError::server_error())?;
    visible_rails::invalidate_metadata_cache();
    Ok(crate::routes::common::json_ok(&json!({
        "id": id.to_string(),
        "status": "SUSPENDED",
    })))
}

json_handler!(resume, resume_inner);
async fn resume_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&pg_domain_auth::Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = gateway_id(request)?;
    let map = read_json(request, payload).await?;
    let reason = body_text(&map, "reason", 10, 500, true)?.unwrap_or_default();
    let checks = checklist(&map, SUSPEND_CHECKS)?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(|_| ApiError::server_error())?;
    let row = sqlx::query(
        "SELECT status::text AS status, active_version_id
           FROM gateways WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::server_error())?
    .ok_or_else(|| ApiError::new(404, "GATEWAY_NOT_FOUND", "The gateway does not exist"))?;
    let current: String = row
        .try_get("status")
        .map_err(|_| ApiError::server_error())?;
    if current != "SUSPENDED" {
        return Err(ApiError::new(
            409,
            "GATEWAY_NOT_SUSPENDED",
            format!("Only a SUSPENDED gateway can be resumed (current status: {current})"),
        ));
    }
    let active_version: Option<Uuid> = row
        .try_get("active_version_id")
        .map_err(|_| ApiError::server_error())?;
    let Some(version_id) = active_version else {
        return Err(ApiError::new(
            409,
            "GATEWAY_VERSION_NOT_LIVE",
            "The gateway has no live configuration version to restore",
        ));
    };
    let version_state: Option<String> =
        sqlx::query_scalar("SELECT state::text FROM gateway_versions WHERE id = $1")
            .bind(version_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::server_error())?;
    if version_state.as_deref() != Some("LIVE") {
        return Err(ApiError::new(
            409,
            "GATEWAY_VERSION_NOT_LIVE",
            "The gateway active version is not LIVE",
        ));
    }
    let approval_id = create_approval_on(
        &mut tx,
        actor.id,
        "GATEWAY",
        &id.to_string(),
        json!({
            "action": "RESUME",
            "reason": reason,
            "checklist": checks,
        }),
        Some(reason.as_str()),
        "STANDARD",
        None,
        Some(Utc::now() + Duration::days(7)),
        "PENDING_REVIEW",
    )
    .await?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "GATEWAY_RESUME_REQUESTED",
        "GATEWAY",
        &id.to_string(),
        json!({ "status": "SUSPENDED" }),
        json!({ "status": "SUSPENDED", "reason": reason, "approvalRequestId": approval_id.to_string() }),
    )
    .await?;
    tx.commit().await.map_err(|_| ApiError::server_error())?;
    Ok(crate::routes::common::json_response(
        StatusCode::ACCEPTED,
        &json!({
            "status": "PENDING_REVIEW",
            "approvalRequestId": approval_id.to_string(),
        }),
    ))
}

json_handler!(retire, retire_inner);
async fn retire_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&pg_domain_auth::Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = gateway_id(request)?;
    let map = read_json(request, payload).await?;
    let reason = body_text(&map, "reason", 10, 500, true)?.unwrap_or_default();
    let checks = checklist(&map, SUSPEND_CHECKS)?;
    let actor = AuditActor::from_request(principal, request)?;
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(|_| ApiError::server_error())?;
    let row = sqlx::query("SELECT status::text AS status FROM gateways WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::server_error())?
        .ok_or_else(|| ApiError::new(404, "GATEWAY_NOT_FOUND", "The gateway does not exist"))?;
    let current: String = row
        .try_get("status")
        .map_err(|_| ApiError::server_error())?;
    if current == "RETIRED" {
        tx.rollback().await.ok();
        return Ok(crate::routes::common::json_ok(&json!({
            "id": id.to_string(),
            "status": "RETIRED",
        })));
    }
    if current != "LIVE" && current != "SUSPENDED" {
        return Err(ApiError::new(
            409,
            "GATEWAY_NOT_RETIRABLE",
            format!("Only a LIVE or SUSPENDED gateway can be retired (current status: {current})"),
        ));
    }
    sqlx::query("UPDATE gateways SET status = 'RETIRED', updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::server_error())?;
    insert_status_event(
        &mut tx,
        id,
        Some(&current),
        "RETIRED",
        "RETIRE",
        None,
        Some(&reason),
        actor.id,
        None,
    )
    .await?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "GATEWAY_RETIRED",
        "GATEWAY",
        &id.to_string(),
        json!({ "status": current }),
        json!({ "status": "RETIRED", "reason": reason, "checklist": checks }),
    )
    .await?;
    tx.commit().await.map_err(|_| ApiError::server_error())?;
    visible_rails::invalidate_metadata_cache();
    Ok(crate::routes::common::json_ok(&json!({
        "id": id.to_string(),
        "status": "RETIRED",
    })))
}

json_handler!(health_override, health_override_inner);
async fn health_override_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&pg_domain_auth::Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = gateway_id(request)?;
    let map = read_json(request, payload).await?;
    let override_state = body_text(&map, "state", 1, 32, true)?
        .unwrap_or_default()
        .to_ascii_uppercase();
    if !["HEALTHY", "DEGRADED", "OPEN_BREAKER"].contains(&override_state.as_str()) {
        return Err(ApiError::new(
            400,
            "VALIDATION_FAILED",
            "state must be HEALTHY, DEGRADED or OPEN_BREAKER",
        ));
    }
    let reason = body_text(&map, "reason", 10, 500, true)?.unwrap_or_default();
    let now = Utc::now();
    let expires_at = override_expiry(&map, now)?;
    let evidence = map.get("evidence").cloned().unwrap_or(Value::Null);
    let actor = AuditActor::from_request(principal, request)?;
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(|_| ApiError::server_error())?;
    let row = sqlx::query(
        "SELECT status::text AS status, health_state::text AS health_state,
                health_computed_state::text AS computed_state,
                health_override_state::text AS override_state
           FROM gateways WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::server_error())?
    .ok_or_else(|| ApiError::new(404, "GATEWAY_NOT_FOUND", "The gateway does not exist"))?;
    let status: String = row
        .try_get("status")
        .map_err(|_| ApiError::server_error())?;
    if !matches!(status.as_str(), "LIVE" | "SUSPENDED") {
        return Err(ApiError::new(
            409,
            "GATEWAY_NOT_ACTIVE",
            format!("A {status} gateway cannot have its circuit breaker changed"),
        ));
    }
    let current_health: String = row
        .try_get("health_state")
        .map_err(|_| ApiError::server_error())?;
    let computed_state: String = row
        .try_get("computed_state")
        .map_err(|_| ApiError::server_error())?;
    let current_override: Option<String> = row
        .try_get("override_state")
        .map_err(|_| ApiError::server_error())?;
    if override_state != "HEALTHY" {
        sqlx::query(
            "UPDATE gateways SET
                health_override_state = $2::\"HealthState\",
                health_override_reason = $3,
                health_override_set_at = $4,
                health_override_set_by = $5,
                health_override_expires_at = $6,
                health_override_approval_id = NULL,
                health_state = $2::\"HealthState\",
                health_reason = $7,
                health_changed_at = CASE WHEN health_state <> $2::\"HealthState\" THEN $4 ELSE health_changed_at END,
                updated_at = now()
              WHERE id = $1",
        )
        .bind(id)
        .bind(&override_state)
        .bind(&reason)
        .bind(now.naive_utc())
        .bind(actor.id)
        .bind(expires_at.naive_utc())
        .bind(format!("ADMIN_OVERRIDE_{override_state}"))
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::server_error())?;
        insert_health_event(
            &mut tx,
            id,
            Some(&current_health),
            &override_state,
            "OVERRIDE",
            &reason,
            json!({ "reason": reason, "expiresAt": expires_at.to_rfc3339(), "evidence": evidence }),
            actor.id,
            None,
        )
        .await?;
        write_audit_on(
            &mut tx,
            &actor,
            audit_enabled(state),
            "GATEWAY_HEALTH_OVERRIDDEN",
            "GATEWAY",
            &id.to_string(),
            json!({ "state": current_health, "computed": computed_state }),
            json!({ "state": override_state, "reason": reason, "expiresAt": expires_at.to_rfc3339() }),
        )
        .await?;
        tx.commit().await.map_err(|_| ApiError::server_error())?;
        visible_rails::invalidate_metadata_cache();
        return Ok(crate::routes::common::json_ok(&json!({
            "gatewayId": id.to_string(),
            "effectiveState": override_state,
            "computedState": computed_state,
            "expiresAt": expires_at.to_rfc3339(),
        })));
    }
    // Forcing HEALTHY loosens the breaker, so it needs a second checker.
    let approval_id = create_approval_on(
        &mut tx,
        actor.id,
        "GATEWAY",
        &id.to_string(),
        json!({
            "action": "HEALTH_OVERRIDE",
            "state": override_state,
            "reason": reason,
            "expiresAt": expires_at.to_rfc3339(),
            "evidence": evidence,
            "expectedOverrideState": current_override,
        }),
        Some(reason.as_str()),
        "STANDARD",
        None,
        Some(now + Duration::days(7)),
        "PENDING_REVIEW",
    )
    .await?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "GATEWAY_HEALTH_OVERRIDE_REQUESTED",
        "GATEWAY",
        &id.to_string(),
        json!({ "state": current_health }),
        json!({ "state": override_state, "reason": reason, "approvalRequestId": approval_id.to_string() }),
    )
    .await?;
    tx.commit().await.map_err(|_| ApiError::server_error())?;
    Ok(crate::routes::common::json_response(
        StatusCode::ACCEPTED,
        &json!({
            "status": "PENDING_REVIEW",
            "approvalRequestId": approval_id.to_string(),
            "expiresAt": expires_at.to_rfc3339(),
        }),
    ))
}

json_handler!(clear_health_override, clear_health_override_inner);
async fn clear_health_override_inner(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&pg_domain_auth::Principal>,
    payload: Payload,
) -> Result<ntex::web::HttpResponse, ApiError> {
    let id = gateway_id(request)?;
    let map = read_json(request, payload).await?;
    let reason = body_text(&map, "reason", 10, 500, true)?.unwrap_or_default();
    let actor = AuditActor::from_request(principal, request)?;
    let now = Utc::now();
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(|_| ApiError::server_error())?;
    let row = sqlx::query(
        "SELECT status::text AS status, health_state::text AS health_state,
                health_computed_state::text AS computed_state,
                health_override_state::text AS override_state, health_override_expires_at
           FROM gateways WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::server_error())?
    .ok_or_else(|| ApiError::new(404, "GATEWAY_NOT_FOUND", "The gateway does not exist"))?;
    let status: String = row
        .try_get("status")
        .map_err(|_| ApiError::server_error())?;
    if status == "RETIRED" {
        return Err(ApiError::new(
            409,
            "GATEWAY_RETIRED",
            "A retired gateway cannot have its breaker changed",
        ));
    }
    let health_state: String = row
        .try_get("health_state")
        .map_err(|_| ApiError::server_error())?;
    let computed_state: String = row
        .try_get("computed_state")
        .map_err(|_| ApiError::server_error())?;
    let override_state: Option<String> = row
        .try_get("override_state")
        .map_err(|_| ApiError::server_error())?;
    let override_expires: Option<chrono::NaiveDateTime> = row
        .try_get("health_override_expires_at")
        .map_err(|_| ApiError::server_error())?;
    let active_override =
        override_state.filter(|_| override_expires.is_none_or(|expires| expires > now.naive_utc()));
    let Some(override_state) = active_override else {
        return Err(ApiError::new(
            409,
            "OVERRIDE_NOT_ACTIVE",
            "The gateway has no active breaker override",
        ));
    };
    if clear_loosens(&override_state, &computed_state) {
        let approval_id = create_approval_on(
            &mut tx,
            actor.id,
            "GATEWAY",
            &id.to_string(),
            json!({
                "action": "HEALTH_CLEAR",
                "reason": reason,
                "expectedOverrideState": override_state,
            }),
            Some(reason.as_str()),
            "STANDARD",
            None,
            Some(now + Duration::days(7)),
            "PENDING_REVIEW",
        )
        .await?;
        write_audit_on(
            &mut tx,
            &actor,
            audit_enabled(state),
            "GATEWAY_HEALTH_OVERRIDE_CLEAR_REQUESTED",
            "GATEWAY",
            &id.to_string(),
            json!({ "overrideState": override_state, "computedState": computed_state }),
            json!({ "reason": reason, "approvalRequestId": approval_id.to_string() }),
        )
        .await?;
        tx.commit().await.map_err(|_| ApiError::server_error())?;
        return Ok(crate::routes::common::json_response(
            StatusCode::ACCEPTED,
            &json!({
                "status": "PENDING_REVIEW",
                "approvalRequestId": approval_id.to_string(),
            }),
        ));
    }
    sqlx::query(
        "UPDATE gateways SET
            health_override_state = NULL, health_override_reason = NULL,
            health_override_set_at = NULL, health_override_set_by = NULL,
            health_override_expires_at = NULL, health_override_approval_id = NULL,
            health_state = $2::\"HealthState\", health_reason = $3,
            health_changed_at = CASE WHEN health_state <> $2::\"HealthState\" THEN $4
                                     ELSE health_changed_at END,
            updated_at = now()
          WHERE id = $1",
    )
    .bind(id)
    .bind(&computed_state)
    .bind(format!("OVERRIDE_CLEARED:{computed_state}"))
    .bind(now.naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::server_error())?;
    insert_health_event(
        &mut tx,
        id,
        Some(&health_state),
        &computed_state,
        "OVERRIDE",
        &reason,
        json!({ "reason": reason, "clearedOverride": override_state }),
        actor.id,
        None,
    )
    .await?;
    write_audit_on(
        &mut tx,
        &actor,
        audit_enabled(state),
        "GATEWAY_HEALTH_OVERRIDE_CLEARED",
        "GATEWAY",
        &id.to_string(),
        json!({ "override": override_state, "state": health_state }),
        json!({ "state": computed_state, "reason": reason }),
    )
    .await?;
    tx.commit().await.map_err(|_| ApiError::server_error())?;
    visible_rails::invalidate_metadata_cache();
    Ok(crate::routes::common::json_ok(&json!({
        "gatewayId": id.to_string(),
        "effectiveState": computed_state,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_an_override_only_needs_approval_when_it_loosens_the_breaker() {
        assert!(!clear_loosens("HEALTHY", "OPEN_BREAKER"));
        assert!(!clear_loosens("DEGRADED", "OPEN_BREAKER"));
        assert!(clear_loosens("OPEN_BREAKER", "DEGRADED"));
        assert!(!clear_loosens("OPEN_BREAKER", "OPEN_BREAKER"));
        assert!(clear_loosens("DEGRADED", "HEALTHY"));
        assert!(clear_loosens("OPEN_BREAKER", "HEALTHY"));
        assert!(!clear_loosens("HEALTHY", "HEALTHY"));
    }

    #[test]
    fn override_expiry_defaults_to_seven_days_and_enforces_the_window() {
        let now = DateTime::parse_from_rfc3339("2026-12-16T10:00:00Z")
            .expect("date")
            .with_timezone(&Utc);
        let default = override_expiry(&Map::new(), now).expect("default");
        assert_eq!(default, now + Duration::days(7));
        let custom = Map::from_iter([(
            "expiresAt".to_owned(),
            Value::String((now + Duration::days(10)).to_rfc3339()),
        )]);
        assert_eq!(
            override_expiry(&custom, now).expect("custom"),
            now + Duration::days(10)
        );
        let past = Map::from_iter([(
            "expiresAt".to_owned(),
            Value::String((now - Duration::minutes(1)).to_rfc3339()),
        )]);
        assert!(override_expiry(&past, now).is_err());
        let too_far = Map::from_iter([(
            "expiresAt".to_owned(),
            Value::String((now + Duration::days(31)).to_rfc3339()),
        )]);
        assert!(override_expiry(&too_far, now).is_err());
    }

    #[test]
    fn checklists_only_accept_known_entries() {
        let valid = json!({ "checklist": ["IMPACT_REVIEWED", "REASON_DOCUMENTED"] });
        let accepted =
            checklist(valid.as_object().expect("object"), SUSPEND_CHECKS).expect("valid");
        assert_eq!(accepted.len(), 2);
        let invalid = json!({ "checklist": ["NOT_A_REAL_ITEM"] });
        assert!(checklist(invalid.as_object().expect("object"), SUSPEND_CHECKS).is_err());
    }
}
