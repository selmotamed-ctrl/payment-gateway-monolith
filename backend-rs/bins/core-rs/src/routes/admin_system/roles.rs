//! Access-role management routes: catalogue, role CRUD (maker-checker), reverse lookup.
//!
//! | Route | Authorities | Governance |
//! | :--- | :--- | :--- |
//! | `GET /internal/admin/roles/authority-catalog` | `role:read`, `security:read`, `user:read` | session |
//! | `GET /internal/admin/roles` | read floor | session |
//! | `GET /internal/admin/roles/summary` | read floor | session |
//! | `GET /internal/admin/roles/export` | read floor | session |
//! | `GET /internal/admin/roles/:id` | read floor | session |
//! | `POST /internal/admin/roles` | `role:write`, `security:write` | `ACCESS_ROLE` → 202 |
//! | `PATCH /internal/admin/roles/:id` | `role:write`, `security:write` | `ACCESS_ROLE` → 202 |
//! | `POST /internal/admin/roles/:id/archive` | `role:write`, `security:write` | `ACCESS_ROLE` → 202 |
//! | `DELETE /internal/admin/roles/:id` | `role:write`, `security:write` | `ACCESS_ROLE` → 202 |
//! | `GET /internal/admin/authorities/:key/holders` | read floor | session |

#![forbid(unsafe_code)]

use chrono::Utc;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_domain_auth::{
    Principal, ADMIN_AUTHORITY_CATALOGUE, ADMIN_AUTHORITY_GROUPS, ADMIN_SOD_RULES,
};
use pg_http::{ApiError, Authn, BodyRule, Channel, Policy};
use serde_json::{json, Map, Value};
use sqlx::Row;
use uuid::Uuid;

use crate::http::error_response;
use crate::routes::write_support::create_approval_on;
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

const READ_AUTHORITIES: &[&str] = &["role:read", "security:read", "user:read"];
const WRITE_AUTHORITIES: &[&str] = &["role:write", "security:write"];

const ROLE_STATUSES: [&str; 2] = ["ACTIVE", "ARCHIVED"];
const STAFF_TRACKS: [&str; 7] = [
    "GATEWAY_ADMIN",
    "SECURITY_ADMIN",
    "FINANCE",
    "OPERATOR",
    "COMPLIANCE",
    "MLRO",
    "SUPPORT",
];

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        mounted(
            "GET",
            "/internal/admin/roles/authority-catalog",
            READ_AUTHORITIES,
            BodyRule::None,
            authority_catalog_handler,
        ),
        mounted(
            "GET",
            "/internal/admin/roles",
            READ_AUTHORITIES,
            BodyRule::None,
            list_roles_handler,
        ),
        mounted(
            "GET",
            "/internal/admin/roles/summary",
            READ_AUTHORITIES,
            BodyRule::None,
            roles_summary_handler,
        ),
        mounted(
            "GET",
            "/internal/admin/roles/export",
            READ_AUTHORITIES,
            BodyRule::None,
            roles_export_handler,
        ),
        mounted(
            "GET",
            "/internal/admin/roles/:id",
            READ_AUTHORITIES,
            BodyRule::None,
            role_detail_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/roles",
            WRITE_AUTHORITIES,
            BodyRule::Json {
                limit: pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT,
            },
            create_role_handler,
        ),
        mounted(
            "PATCH",
            "/internal/admin/roles/:id",
            WRITE_AUTHORITIES,
            BodyRule::Json {
                limit: pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT,
            },
            patch_role_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/roles/:id/archive",
            WRITE_AUTHORITIES,
            BodyRule::Json {
                limit: pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT,
            },
            archive_role_handler,
        ),
        mounted(
            "DELETE",
            "/internal/admin/roles/:id",
            WRITE_AUTHORITIES,
            BodyRule::None,
            delete_role_handler,
        ),
        mounted(
            "GET",
            "/internal/admin/authorities/:key/holders",
            READ_AUTHORITIES,
            BodyRule::None,
            authority_holders_handler,
        ),
    ]
}

fn mounted(
    method: &str,
    path: &str,
    authorities: &[&str],
    body: BodyRule,
    handler: CustomHandler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(
            method,
            path,
            Channel::Admin,
            Authn::Session,
            "design/06-ui/role_and_authority_management_redesign_plan.md",
        )
        .authorities(authorities)
        .body(body),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::Staff,
    }
}

fn respond<'a, F>(request: &'a HttpRequest, future: F) -> HandlerFuture<'a>
where
    F: std::future::Future<Output = Result<ntex::web::HttpResponse, ApiError>> + 'a,
{
    Box::pin(async move {
        match future.await {
            Ok(response) => response,
            Err(error) => error_response(request, error),
        }
    })
}

fn ok(body: &Value) -> Result<ntex::web::HttpResponse, ApiError> {
    Ok(crate::routes::common::json_response(
        ntex::http::StatusCode::OK,
        body,
    ))
}

fn accepted(body: &Value) -> Result<ntex::web::HttpResponse, ApiError> {
    Ok(crate::routes::common::json_response(
        ntex::http::StatusCode::ACCEPTED,
        body,
    ))
}

fn path_uuid(path: &str, from_end: usize) -> Result<Uuid, ApiError> {
    let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
    let raw = segments
        .get(segments.len().saturating_sub(1 + from_end))
        .copied()
        .unwrap_or_default();
    Uuid::parse_str(raw)
        .map_err(|_| ApiError::new(400, "INVALID_BODY", "The role id must be a UUID"))
}

fn principal_uuid(principal: Option<&Principal>) -> Result<Uuid, ApiError> {
    principal
        .and_then(|principal| principal.user_id.as_deref())
        .and_then(|raw| Uuid::parse_str(raw).ok())
        .ok_or_else(|| {
            ApiError::new(
                403,
                "APPROVAL_PRINCIPAL_REQUIRED",
                "A human user principal is required for maker-checker operations",
            )
        })
}

fn decode_component(value: &str) -> String {
    url::form_urlencoded::parse(format!("v={value}").as_bytes())
        .next()
        .map(|(_, decoded)| decoded.into_owned())
        .unwrap_or_else(|| value.to_owned())
}

/// The authority key in `/internal/admin/authorities/:key/holders` is the segment before the
/// literal `holders` tail, not the last segment itself.
fn authority_key_from_path(path: &str) -> String {
    let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
    segments
        .iter()
        .rev()
        .nth(1)
        .map(|raw| decode_component(raw))
        .unwrap_or_default()
}

async fn read_json(
    request: &HttpRequest,
    payload: Payload,
) -> Result<Map<String, Value>, ApiError> {
    let body = crate::routes::merchant::auth_writes::read_body(request, payload).await?;
    match body {
        Some(Value::Object(map)) => Ok(map),
        _ => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

fn string_field(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn bool_field(map: &Map<String, Value>, key: &str) -> Option<bool> {
    map.get(key).and_then(Value::as_bool)
}

fn string_list(map: &Map<String, Value>, key: &str) -> Result<Option<Vec<String>>, ApiError> {
    let Some(value) = map.get(key) else {
        return Ok(None);
    };
    let Value::Array(items) = value else {
        return Err(ApiError::new(
            400,
            "INVALID_BODY",
            format!("'{key}' must be an array of strings"),
        ));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str() else {
            return Err(ApiError::new(
                400,
                "INVALID_BODY",
                format!("'{key}' must be an array of strings"),
            ));
        };
        out.push(text.to_owned());
    }
    out.sort();
    out.dedup();
    Ok(Some(out))
}

fn require_checklist(map: &Map<String, Value>) -> Result<Vec<String>, ApiError> {
    let checklist = string_list(map, "checklist")?.unwrap_or_default();
    if checklist.is_empty() {
        return Err(ApiError::new(
            400,
            "CHECKLIST_REQUIRED",
            "A completed role-change checklist is required",
        ));
    }
    Ok(checklist)
}

fn require_reason(map: &Map<String, Value>) -> Result<String, ApiError> {
    let reason = string_field(map, "reason").ok_or_else(|| {
        ApiError::new(
            400,
            "INVALID_BODY",
            "A reason of at least 3 characters is required",
        )
    })?;
    if reason.chars().count() < 3 {
        return Err(ApiError::new(
            400,
            "INVALID_BODY",
            "A reason of at least 3 characters is required",
        ));
    }
    Ok(reason)
}

fn role_slug_ok(slug: &str) -> bool {
    let bytes = slug.as_bytes();
    if !(2..=64).contains(&bytes.len()) {
        return false;
    }
    let Some(first) = bytes.first() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes.iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(*byte, b'-' | b'_')
    })
}

/// Stabilise a display name into the slug shape the database CHECK enforces.
fn slugify_role_name(name: &str) -> String {
    let mut slug: String = name
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_lowercase() || character.is_ascii_digit() {
                character
            } else {
                '_'
            }
        })
        .collect();
    while slug.contains("__") {
        slug = slug.replace("__", "_");
    }
    slug = slug.trim_matches('_').to_owned();
    slug.chars().take(64).collect()
}

fn validated_role_status(map: &Map<String, Value>) -> Result<Option<String>, ApiError> {
    let Some(status) = string_field(map, "status") else {
        return Ok(None);
    };
    if ROLE_STATUSES.contains(&status.as_str()) {
        Ok(Some(status))
    } else {
        Err(ApiError::new(400, "INVALID_BODY", "Invalid role status"))
    }
}

fn validate_known_authorities(authorities: &[String]) -> Result<(), ApiError> {
    if let Some(unknown) = pg_domain_auth::unknown_admin_authorities(authorities)
        .into_iter()
        .next()
    {
        return Err(ApiError::new(
            400,
            "UNKNOWN_AUTHORITY",
            "The authority is not in the closed admin catalogue",
        )
        .with_details(json!({ "authority": unknown })));
    }
    Ok(())
}

fn validate_grantable_authorities(
    principal: &Principal,
    authorities: &[String],
) -> Result<(), ApiError> {
    let excess =
        pg_domain_auth::non_grantable_admin_authorities(&principal.authorities, authorities);
    if !excess.is_empty() {
        return Err(ApiError::new(
            403,
            "AUTHORITY_ESCALATION_FORBIDDEN",
            "You cannot grant authorities you do not hold",
        )
        .with_details(json!({ "authorities": excess })));
    }
    Ok(())
}

fn validate_authorities(principal: &Principal, authorities: &[String]) -> Result<(), ApiError> {
    validate_known_authorities(authorities)?;
    validate_grantable_authorities(principal, authorities)
}

fn validate_governance_track(value: Option<&String>) -> Result<(), ApiError> {
    if let Some(track) = value {
        if !STAFF_TRACKS.contains(&track.as_str()) {
            return Err(ApiError::new(
                400,
                "INVALID_BODY",
                "The governance track is not a staff track",
            ));
        }
    }
    Ok(())
}

/* ------------------------------------------------------------------ GET */

fn authority_catalog_handler<'a>(
    _state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = principal
            .ok_or_else(|| ApiError::new(401, "AUTH_REQUIRED", "A bearer token is required"))?;
        let wildcard = principal.authorities.iter().any(|key| key == "*");
        let grantable: Vec<&str> = ADMIN_AUTHORITY_CATALOGUE
            .iter()
            .map(|entry| entry.key)
            .filter(|key| wildcard || principal.authorities.iter().any(|held| held == key))
            .collect();
        let authorities: Vec<&pg_domain_auth::AdminAuthority> =
            ADMIN_AUTHORITY_CATALOGUE.iter().collect();
        ok(&json!({
            "groups": ADMIN_AUTHORITY_GROUPS,
            "authorities": authorities,
            "sodRules": ADMIN_SOD_RULES,
            "grantableKeys": grantable,
            "total": ADMIN_AUTHORITY_CATALOGUE.len(),
        }))
    })
}

fn list_roles_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let mut query: std::collections::BTreeMap<String, String> =
            std::collections::BTreeMap::new();
        for (key, value) in url::form_urlencoded::parse(request.query_string().as_bytes()) {
            query.entry(key.into_owned()).or_insert(value.into_owned());
        }
        let search = query.get("search").map(|value| value.trim().to_lowercase());
        let status = query.get("status").map(|value| value.to_uppercase());
        let is_system = query.get("isSystem").and_then(|value| {
            match value.trim().to_ascii_lowercase().as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            }
        });
        let track = query.get("governanceTrack").cloned();
        let has_authority = query
            .get("hasAuthority")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let page = query
            .get("page")
            .and_then(|value| value.parse::<i64>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(1);
        let page_size = query
            .get("pageSize")
            .and_then(|value| value.parse::<i64>().ok())
            .filter(|value| *value > 0 && *value <= 200)
            .unwrap_or(25);
        let mut connection = state
            .pools
            .main
            .acquire()
            .await
            .map_err(crate::routes::common::database_error)?;
        let rows = sqlx::query(
            "SELECT ar.id, ar.slug, ar.name, ar.description,
                    ar.governance_track::text AS governance_track,
                    ar.default_is_maker, ar.default_is_checker, ar.is_system, ar.status,
                    ar.version, ar.updated_at,
                    count(DISTINCT ara.authority_key) AS authority_count,
                    coalesce(array_agg(DISTINCT ara.authority_key)
                             FILTER (WHERE ara.authority_key IS NOT NULL), '{}') AS authority_keys,
                    count(DISTINCT uar.user_id) AS assigned_user_count,
                    (SELECT a.id FROM approval_requests a
                      WHERE a.subject_type = 'ACCESS_ROLE' AND a.subject_id = ar.id::text
                        AND a.state IN ('PENDING_REVIEW','DRAFT','APPROVED')
                      ORDER BY a.created_at DESC LIMIT 1) AS pending_approval_id
               FROM access_roles ar
               LEFT JOIN access_role_authorities ara ON ara.role_id = ar.id
               LEFT JOIN user_access_roles uar ON uar.role_id = ar.id
              WHERE ($1::text IS NULL OR lower(ar.name) LIKE '%' || $1 || '%'
                     OR ar.slug LIKE '%' || $1 || '%'
                     OR lower(ar.description) LIKE '%' || $1 || '%')
                AND ($2::text IS NULL OR ar.status = $2)
                AND ($3::boolean IS NULL OR ar.is_system = $3)
                AND ($4::text IS NULL OR ar.governance_track::text = $4)
                AND ($5::text IS NULL OR EXISTS (
                    SELECT 1 FROM access_role_authorities ara2
                     WHERE ara2.role_id = ar.id AND ara2.authority_key = $5
                ))
              GROUP BY ar.id
              ORDER BY ar.is_system DESC, lower(ar.name)
              LIMIT $6 OFFSET $7",
        )
        .bind(search.clone())
        .bind(status.clone())
        .bind(is_system)
        .bind(track.clone())
        .bind(has_authority.clone())
        .bind(page_size)
        .bind((page - 1) * page_size)
        .fetch_all(&mut *connection)
        .await
        .map_err(crate::routes::common::database_error)?;
        let total: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM access_roles ar
              WHERE ($1::text IS NULL OR lower(ar.name) LIKE '%' || $1 || '%'
                     OR ar.slug LIKE '%' || $1 || '%'
                     OR lower(ar.description) LIKE '%' || $1 || '%')
                AND ($2::text IS NULL OR ar.status = $2)
                AND ($3::boolean IS NULL OR ar.is_system = $3)
                AND ($4::text IS NULL OR ar.governance_track::text = $4)
                AND ($5::text IS NULL OR EXISTS (
                    SELECT 1 FROM access_role_authorities ara2
                     WHERE ara2.role_id = ar.id AND ara2.authority_key = $5
                ))",
        )
        .bind(search.clone())
        .bind(status.clone())
        .bind(is_system)
        .bind(track.clone())
        .bind(has_authority)
        .fetch_one(&mut *connection)
        .await
        .map_err(crate::routes::common::database_error)?;
        let mut roles = Vec::with_capacity(rows.len());
        for row in &rows {
            roles.push(role_row(row)?);
        }
        ok(&json!({
            "roles": roles,
            "total": total,
            "page": page,
            "pageSize": page_size,
        }))
    })
}

fn role_row(row: &sqlx::postgres::PgRow) -> Result<Value, ApiError> {
    let updated_at: chrono::NaiveDateTime = row
        .try_get("updated_at")
        .map_err(crate::routes::common::database_error)?;
    Ok(json!({
        "id": row.try_get::<Uuid, _>("id").map_err(crate::routes::common::database_error)?,
        "slug": row.try_get::<String, _>("slug").map_err(crate::routes::common::database_error)?,
        "name": row.try_get::<String, _>("name").map_err(crate::routes::common::database_error)?,
        "description": row.try_get::<String, _>("description").map_err(crate::routes::common::database_error)?,
        "governanceTrack": row.try_get::<Option<String>, _>("governance_track").map_err(crate::routes::common::database_error)?,
        "defaultIsMaker": row.try_get::<bool, _>("default_is_maker").map_err(crate::routes::common::database_error)?,
        "defaultIsChecker": row.try_get::<bool, _>("default_is_checker").map_err(crate::routes::common::database_error)?,
        "isSystem": row.try_get::<bool, _>("is_system").map_err(crate::routes::common::database_error)?,
        "status": row.try_get::<String, _>("status").map_err(crate::routes::common::database_error)?,
        "version": row.try_get::<i32, _>("version").map_err(crate::routes::common::database_error)?,
        "authorityCount": row.try_get::<i64, _>("authority_count").map_err(crate::routes::common::database_error)?,
        "authorityKeys": row.try_get::<Vec<String>, _>("authority_keys").map_err(crate::routes::common::database_error)?,
        "assignedUserCount": row.try_get::<i64, _>("assigned_user_count").map_err(crate::routes::common::database_error)?,
        "pendingApprovalId": row.try_get::<Option<Uuid>, _>("pending_approval_id").map_err(crate::routes::common::database_error)?,
        "updatedAt": pg_types::JsDate(chrono::DateTime::<Utc>::from_naive_utc_and_offset(updated_at, Utc)).to_iso_string(),
    }))
}

fn roles_summary_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let row = sqlx::query(
            "SELECT count(*) AS total,
                    count(*) FILTER (WHERE is_system) AS system_roles,
                    count(*) FILTER (WHERE NOT is_system) AS custom_roles,
                    count(*) FILTER (WHERE status = 'ACTIVE') AS active_roles,
                    count(*) FILTER (WHERE status = 'ARCHIVED') AS archived_roles
               FROM access_roles",
        )
        .fetch_one(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        let overrides: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM users
              WHERE merchant_id IS NULL
                AND (jsonb_array_length(direct_authorities) > 0
                     OR jsonb_array_length(denied_authorities) > 0)",
        )
        .fetch_one(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        let pending: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM approval_requests
              WHERE subject_type = 'ACCESS_ROLE'
                AND state IN ('PENDING_REVIEW','DRAFT','APPROVED')",
        )
        .fetch_one(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        ok(&json!({
            "summary": {
                "total": row.try_get::<i64, _>("total").map_err(crate::routes::common::database_error)?,
                "system": row.try_get::<i64, _>("system_roles").map_err(crate::routes::common::database_error)?,
                "custom": row.try_get::<i64, _>("custom_roles").map_err(crate::routes::common::database_error)?,
                "active": row.try_get::<i64, _>("active_roles").map_err(crate::routes::common::database_error)?,
                "archived": row.try_get::<i64, _>("archived_roles").map_err(crate::routes::common::database_error)?,
                "usersWithDirectOverrides": overrides,
                "pendingApprovals": pending,
            }
        }))
    })
}

fn roles_export_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let rows = sqlx::query(
            "SELECT ar.id, ar.slug, ar.name, ar.description,
                    ar.governance_track::text AS governance_track,
                    ar.is_system, ar.status, ar.version,
                    coalesce(array_agg(ara.authority_key ORDER BY ara.authority_key)
                             FILTER (WHERE ara.authority_key IS NOT NULL), '{}') AS authorities
               FROM access_roles ar
               LEFT JOIN access_role_authorities ara ON ara.role_id = ar.id
              GROUP BY ar.id
              ORDER BY ar.is_system DESC, lower(ar.name)",
        )
        .fetch_all(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            out.push(json!({
                "role": row.try_get::<String, _>("name").map_err(crate::routes::common::database_error)?,
                "slug": row.try_get::<String, _>("slug").map_err(crate::routes::common::database_error)?,
                "type": if row.try_get::<bool, _>("is_system").map_err(crate::routes::common::database_error)? { "System" } else { "Custom" },
                "governanceTrack": row.try_get::<Option<String>, _>("governance_track").map_err(crate::routes::common::database_error)?,
                "status": row.try_get::<String, _>("status").map_err(crate::routes::common::database_error)?,
                "version": row.try_get::<i32, _>("version").map_err(crate::routes::common::database_error)?,
                "description": row.try_get::<String, _>("description").map_err(crate::routes::common::database_error)?,
                "authorities": row.try_get::<Vec<String>, _>("authorities").map_err(crate::routes::common::database_error)?,
            }));
        }
        ok(&json!({ "rows": out }))
    })
}

fn role_detail_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let role_id = path_uuid(request.path(), 0)?;
        let mut connection = state
            .pools
            .main
            .acquire()
            .await
            .map_err(crate::routes::common::database_error)?;
        let row = sqlx::query(
            "SELECT ar.id, ar.slug, ar.name, ar.description,
                    ar.governance_track::text AS governance_track,
                    ar.default_is_maker, ar.default_is_checker, ar.is_system, ar.status,
                    ar.version, ar.updated_at,
                    count(DISTINCT ara.authority_key) AS authority_count,
                    coalesce(array_agg(DISTINCT ara.authority_key)
                             FILTER (WHERE ara.authority_key IS NOT NULL), '{}') AS authority_keys,
                    count(DISTINCT uar.user_id) AS assigned_user_count,
                    (SELECT a.id FROM approval_requests a
                      WHERE a.subject_type = 'ACCESS_ROLE' AND a.subject_id = ar.id::text
                        AND a.state IN ('PENDING_REVIEW','DRAFT','APPROVED')
                      ORDER BY a.created_at DESC LIMIT 1) AS pending_approval_id
               FROM access_roles ar
               LEFT JOIN access_role_authorities ara ON ara.role_id = ar.id
               LEFT JOIN user_access_roles uar ON uar.role_id = ar.id
              WHERE ar.id = $1::uuid
              GROUP BY ar.id",
        )
        .bind(role_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(crate::routes::common::database_error)?
        .ok_or_else(|| ApiError::new(404, "ROLE_NOT_FOUND", "The access role does not exist"))?;
        let mut role = role_row(&row)?;
        let authorities: Vec<String> = sqlx::query_scalar(
            "SELECT authority_key FROM access_role_authorities
              WHERE role_id = $1::uuid ORDER BY authority_key",
        )
        .bind(role_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(crate::routes::common::database_error)?;
        let effective = authorities.clone();
        let users = sqlx::query(
            "SELECT u.id, u.email, u.role::text AS role, u.status::text AS status
               FROM user_access_roles uar JOIN users u ON u.id = uar.user_id
              WHERE uar.role_id = $1::uuid
              ORDER BY lower(u.email) LIMIT 25",
        )
        .bind(role_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(crate::routes::common::database_error)?;
        let mut assigned = Vec::with_capacity(users.len());
        for user in &users {
            assigned.push(json!({
                "id": user.try_get::<Uuid, _>("id").map_err(crate::routes::common::database_error)?,
                "email": user.try_get::<String, _>("email").map_err(crate::routes::common::database_error)?,
                "role": user.try_get::<String, _>("role").map_err(crate::routes::common::database_error)?,
                "status": user.try_get::<String, _>("status").map_err(crate::routes::common::database_error)?,
            }));
        }
        let audit = sqlx::query(
            "SELECT id, created_at, actor_id, action, before_json, after_json
               FROM audit_log WHERE entity_type = 'ACCESS_ROLE' AND entity_id = $1
              ORDER BY created_at DESC, id DESC LIMIT 25",
        )
        .bind(role_id.to_string())
        .fetch_all(&mut *connection)
        .await
        .map_err(crate::routes::common::database_error)?;
        let mut audit_trail = Vec::with_capacity(audit.len());
        for entry in &audit {
            let created: chrono::NaiveDateTime = entry
                .try_get("created_at")
                .map_err(crate::routes::common::database_error)?;
            audit_trail.push(json!({
                "id": entry.try_get::<Uuid, _>("id").map_err(crate::routes::common::database_error)?,
                "createdAt": pg_types::JsDate(chrono::DateTime::<Utc>::from_naive_utc_and_offset(created, Utc)).to_iso_string(),
                "actorId": entry.try_get::<Uuid, _>("actor_id").map_err(crate::routes::common::database_error)?,
                "action": entry.try_get::<String, _>("action").map_err(crate::routes::common::database_error)?,
                "before": entry.try_get::<Option<Value>, _>("before_json").map_err(crate::routes::common::database_error)?.unwrap_or(Value::Null),
                "after": entry.try_get::<Option<Value>, _>("after_json").map_err(crate::routes::common::database_error)?.unwrap_or(Value::Null),
            }));
        }
        role["authorities"] = json!(authorities);
        role["sodWarnings"] = json!(pg_domain_auth::sod_warnings(&effective));
        role["assignedUsers"] = json!(assigned);
        role["auditTrail"] = json!(audit_trail);
        ok(&json!({ "role": role }))
    })
}

fn authority_holders_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let key = authority_key_from_path(request.path());
        if !pg_domain_auth::is_known_admin_authority(&key) {
            return Err(ApiError::new(
                404,
                "UNKNOWN_AUTHORITY",
                "The authority is not in the closed admin catalogue",
            ));
        }
        let roles = sqlx::query(
            "SELECT ar.id, ar.name, ar.slug, ar.is_system
               FROM access_role_authorities ara
               JOIN access_roles ar ON ar.id = ara.role_id
              WHERE ara.authority_key = $1
              ORDER BY ar.is_system DESC, lower(ar.name)",
        )
        .bind(&key)
        .fetch_all(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        let mut role_list = Vec::with_capacity(roles.len());
        for row in &roles {
            role_list.push(json!({
                "id": row.try_get::<Uuid, _>("id").map_err(crate::routes::common::database_error)?,
                "name": row.try_get::<String, _>("name").map_err(crate::routes::common::database_error)?,
                "slug": row.try_get::<String, _>("slug").map_err(crate::routes::common::database_error)?,
                "isSystem": row.try_get::<bool, _>("is_system").map_err(crate::routes::common::database_error)?,
            }));
        }
        let users = sqlx::query(
            "SELECT u.id, u.email, u.role::text AS role, u.status::text AS status,
                    u.direct_authorities, u.denied_authorities,
                    coalesce(array_agg(ar.name ORDER BY ar.name)
                             FILTER (WHERE ar.name IS NOT NULL), '{}') AS via_roles
               FROM users u
               LEFT JOIN user_access_roles uar ON uar.user_id = u.id
               LEFT JOIN access_role_authorities ara ON ara.role_id = uar.role_id
                      AND ara.authority_key = $1
               LEFT JOIN access_roles ar ON ar.id = ara.role_id AND ar.status = 'ACTIVE'
              WHERE u.merchant_id IS NULL AND u.status = 'ACTIVE'
                AND (jsonb_exists(u.authorities_map, $1)
                     OR jsonb_exists(u.direct_authorities, $1))
                AND NOT jsonb_exists(u.denied_authorities, $1)
              GROUP BY u.id
              ORDER BY lower(u.email) LIMIT 500",
        )
        .bind(&key)
        .fetch_all(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        let mut user_list = Vec::with_capacity(users.len());
        for row in &users {
            let direct: Value = row
                .try_get::<Option<Value>, _>("direct_authorities")
                .map_err(crate::routes::common::database_error)?
                .unwrap_or(json!([]));
            let denied: Value = row
                .try_get::<Option<Value>, _>("denied_authorities")
                .map_err(crate::routes::common::database_error)?
                .unwrap_or(json!([]));
            let is_direct = direct
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(key.as_str())));
            let is_denied = denied
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(key.as_str())));
            user_list.push(json!({
                "id": row.try_get::<Uuid, _>("id").map_err(crate::routes::common::database_error)?,
                "email": row.try_get::<String, _>("email").map_err(crate::routes::common::database_error)?,
                "role": row.try_get::<String, _>("role").map_err(crate::routes::common::database_error)?,
                "status": row.try_get::<String, _>("status").map_err(crate::routes::common::database_error)?,
                "isDirect": is_direct,
                "isDenied": is_denied,
                "viaRoles": row.try_get::<Vec<String>, _>("via_roles").map_err(crate::routes::common::database_error)?,
            }));
        }
        ok(&json!({
            "key": key,
            "roles": role_list,
            "users": user_list,
        }))
    })
}

/* ----------------------------------------------------------------- writes */

async fn role_version(
    state: &AppState,
    role_id: Uuid,
) -> Result<(i32, bool, Option<Uuid>), ApiError> {
    let row = sqlx::query(
        "SELECT version, is_system, (SELECT a.id FROM approval_requests a
                                     WHERE a.subject_type = 'ACCESS_ROLE' AND a.subject_id = $1::text
                                       AND a.state IN ('PENDING_REVIEW','DRAFT','APPROVED')
                                     ORDER BY a.created_at DESC LIMIT 1) AS pending
           FROM access_roles WHERE id = $1::uuid",
    )
    .bind(role_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| ApiError::new(404, "ROLE_NOT_FOUND", "The access role does not exist"))?;
    Ok((
        row.try_get("version")
            .map_err(crate::routes::common::database_error)?,
        row.try_get("is_system")
            .map_err(crate::routes::common::database_error)?,
        row.try_get("pending")
            .map_err(crate::routes::common::database_error)?,
    ))
}

async fn create_role_approval(
    state: &AppState,
    actor_id: Uuid,
    role_id: Uuid,
    payload: Value,
    reason: &str,
    base_version: Option<i32>,
) -> Result<Uuid, ApiError> {
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let approval = create_approval_on(
        &mut tx,
        actor_id,
        "ACCESS_ROLE",
        &role_id.to_string(),
        payload,
        Some(reason),
        "STANDARD",
        base_version,
        Some(Utc::now() + chrono::Duration::days(7)),
        "PENDING_REVIEW",
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(approval)
}

fn create_role_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = principal
            .ok_or_else(|| ApiError::new(401, "AUTH_REQUIRED", "A bearer token is required"))?;
        let map = read_json(request, payload).await?;
        let name = string_field(&map, "name")
            .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "'name' is required"))?;
        if name.chars().count() < 2 || name.chars().count() > 120 {
            return Err(ApiError::new(
                400,
                "INVALID_BODY",
                "'name' must be 2-120 characters",
            ));
        }
        let slug = string_field(&map, "slug").unwrap_or_else(|| slugify_role_name(&name));
        if !role_slug_ok(&slug) {
            return Err(ApiError::new(
                400,
                "INVALID_BODY",
                "'slug' must match ^[a-z0-9][a-z0-9_-]{1,63}$",
            ));
        }
        let status = validated_role_status(&map)?.unwrap_or_else(|| "ACTIVE".to_owned());
        let authorities = string_list(&map, "authorities")?.unwrap_or_default();
        validate_authorities(principal, &authorities)?;
        let track = string_field(&map, "governanceTrack");
        validate_governance_track(track.as_ref())?;
        let reason = require_reason(&map)?;
        let checklist = require_checklist(&map)?;
        let exists: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM access_roles WHERE slug = $1 OR lower(name) = lower($2)",
        )
        .bind(&slug)
        .bind(&name)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        if let Some(existing) = exists {
            return Err(ApiError::new(
                409,
                "ROLE_ALREADY_EXISTS",
                "A role with this name or slug already exists",
            )
            .with_details(json!({ "roleId": existing })));
        }
        let pending_clash: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM approval_requests
              WHERE subject_type = 'ACCESS_ROLE'
                AND state IN ('PENDING_REVIEW','DRAFT','APPROVED')
                AND (payload_diff_json->>'slug' = $1
                     OR lower(payload_diff_json->>'name') = lower($2))
              LIMIT 1",
        )
        .bind(&slug)
        .bind(&name)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        if let Some(existing) = pending_clash {
            return Err(ApiError::new(
                409,
                "APPROVAL_ALREADY_PENDING",
                "Another role with this name or slug is already proposed",
            )
            .with_details(json!({ "approvalRequestId": existing })));
        }
        let actor_id = principal_uuid(Some(principal))?;
        let role_id = pg_types::new_v7();
        let sod_warnings = pg_domain_auth::sod_warnings(&authorities);
        let payload = json!({
            "action": "CREATE",
            "roleId": role_id,
            "name": name,
            "slug": slug,
            "description": string_field(&map, "description").unwrap_or_default(),
            "governanceTrack": track,
            "defaultIsMaker": bool_field(&map, "defaultIsMaker").unwrap_or(false),
            "defaultIsChecker": bool_field(&map, "defaultIsChecker").unwrap_or(false),
            "status": status,
            "authorities": authorities,
            "sodWarnings": sod_warnings,
            "checklist": checklist,
        });
        let approval =
            create_role_approval(state, actor_id, role_id, payload, &reason, None).await?;
        accepted(&json!({
            "status": "PENDING_REVIEW",
            "approvalRequestId": approval,
            "roleId": role_id,
        }))
    })
}

fn patch_role_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = principal
            .ok_or_else(|| ApiError::new(401, "AUTH_REQUIRED", "A bearer token is required"))?;
        let role_id = path_uuid(request.path(), 0)?;
        let map = read_json(request, payload).await?;
        let (version, is_system, pending) = role_version(state, role_id).await?;
        if let Some(pending) = pending {
            return Err(ApiError::new(
                409,
                "APPROVAL_ALREADY_PENDING",
                "This role already has a pending approval request",
            )
            .with_details(json!({ "approvalRequestId": pending })));
        }
        let base_version = map
            .get("baseVersion")
            .and_then(Value::as_i64)
            .and_then(|value| i32::try_from(value).ok());
        if let Some(expected) = base_version {
            if expected != version {
                return Err(ApiError::new(
                    409,
                    "ROLE_VERSION_CONFLICT",
                    "The role changed after this form was opened",
                )
                .with_details(json!({ "baseVersion": expected, "currentVersion": version })));
            }
        }
        let name = string_field(&map, "name");
        let slug = string_field(&map, "slug");
        if is_system && slug.is_some() {
            return Err(ApiError::new(
                403,
                "SYSTEM_ROLE_IMMUTABLE",
                "A system role slug is immutable",
            ));
        }
        if let Some(slug) = &slug {
            if !role_slug_ok(slug) {
                return Err(ApiError::new(
                    400,
                    "INVALID_BODY",
                    "'slug' must match ^[a-z0-9][a-z0-9_-]{1,63}$",
                ));
            }
            let clash: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM access_roles WHERE id <> $1::uuid AND slug = $2",
            )
            .bind(role_id)
            .bind(slug)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
            if let Some(clash) = clash {
                return Err(ApiError::new(
                    409,
                    "ROLE_ALREADY_EXISTS",
                    "A role with this slug already exists",
                )
                .with_details(json!({ "roleId": clash })));
            }
        }
        let status = validated_role_status(&map)?;
        if is_system && status.as_deref() == Some("ARCHIVED") {
            return Err(ApiError::new(
                403,
                "SYSTEM_ROLE_IMMUTABLE",
                "A system role cannot be archived",
            ));
        }
        if let Some(name) = &name {
            let clash: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM access_roles WHERE id <> $1::uuid AND lower(name) = lower($2)",
            )
            .bind(role_id)
            .bind(name)
            .fetch_optional(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
            if let Some(clash) = clash {
                return Err(ApiError::new(
                    409,
                    "ROLE_ALREADY_EXISTS",
                    "A role with this name already exists",
                )
                .with_details(json!({ "roleId": clash })));
            }
        }
        let authorities = string_list(&map, "authorities")?;
        if let Some(authorities) = &authorities {
            validate_known_authorities(authorities)?;
        }
        let track = string_field(&map, "governanceTrack");
        validate_governance_track(track.as_ref())?;
        let reason = require_reason(&map)?;
        let checklist = require_checklist(&map)?;
        let affected: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM user_access_roles uar
               JOIN users u ON u.id = uar.user_id
              WHERE uar.role_id = $1::uuid AND u.status = 'ACTIVE'",
        )
        .bind(role_id)
        .fetch_one(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        let old_authorities: Vec<String> = sqlx::query_scalar(
            "SELECT authority_key FROM access_role_authorities
              WHERE role_id = $1::uuid ORDER BY authority_key",
        )
        .bind(role_id)
        .fetch_all(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        let new_authorities = authorities
            .clone()
            .unwrap_or_else(|| old_authorities.clone());
        let (added, removed) =
            pg_domain_auth::admin_authority_diff_keys(&old_authorities, &new_authorities);
        // Anti-escalation applies to the authorities this change *adds*. Keeping an authority the
        // role already had is not a new grant, so a security administrator can still rename or
        // describe a Finance/Compliance/MLRO role without holding every authority in it.
        validate_grantable_authorities(principal, &added)?;
        let current = sqlx::query(
            "SELECT name, slug, description, coalesce(governance_track::text, '') AS governance_track,
                    default_is_maker, default_is_checker, status
               FROM access_roles WHERE id = $1::uuid",
        )
        .bind(role_id)
        .fetch_optional(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?
        .ok_or_else(|| ApiError::new(404, "ROLE_NOT_FOUND", "The access role does not exist"))?;
        let current_name: String = current
            .try_get("name")
            .map_err(crate::routes::common::database_error)?;
        let current_slug: String = current
            .try_get("slug")
            .map_err(crate::routes::common::database_error)?;
        let current_description: String = current
            .try_get("description")
            .map_err(crate::routes::common::database_error)?;
        let current_track: String = current
            .try_get("governance_track")
            .map_err(crate::routes::common::database_error)?;
        let current_maker: bool = current
            .try_get("default_is_maker")
            .map_err(crate::routes::common::database_error)?;
        let current_checker: bool = current
            .try_get("default_is_checker")
            .map_err(crate::routes::common::database_error)?;
        let current_status: String = current
            .try_get("status")
            .map_err(crate::routes::common::database_error)?;
        let description_changed = map
            .get("description")
            .and_then(Value::as_str)
            .is_some_and(|value| value != current_description);
        let track_changed = map.contains_key("governanceTrack")
            && track.as_deref().unwrap_or_default() != current_track;
        let maker_changed =
            bool_field(&map, "defaultIsMaker").is_some_and(|value| value != current_maker);
        let checker_changed =
            bool_field(&map, "defaultIsChecker").is_some_and(|value| value != current_checker);
        let name_changed = name.as_deref().is_some_and(|value| value != current_name);
        let slug_changed = slug.as_deref().is_some_and(|value| value != current_slug);
        let status_changed = status
            .as_deref()
            .is_some_and(|value| value != current_status);
        if !description_changed
            && !track_changed
            && !maker_changed
            && !checker_changed
            && !name_changed
            && !slug_changed
            && !status_changed
            && added.is_empty()
            && removed.is_empty()
        {
            return Err(ApiError::new(
                409,
                "ROLE_NO_CHANGES",
                "The requested role state is already in effect",
            ));
        }
        let mut payload_map = Map::new();
        payload_map.insert("action".to_owned(), json!("UPDATE"));
        payload_map.insert("roleId".to_owned(), json!(role_id));
        if let Some(name) = name {
            payload_map.insert("name".to_owned(), json!(name));
        }
        if let Some(slug) = slug {
            payload_map.insert("slug".to_owned(), json!(slug));
        }
        if let Some(description) = map.get("description").and_then(Value::as_str) {
            payload_map.insert("description".to_owned(), json!(description));
        }
        if map.contains_key("governanceTrack") {
            payload_map.insert("governanceTrack".to_owned(), json!(track));
        }
        if let Some(value) = bool_field(&map, "defaultIsMaker") {
            payload_map.insert("defaultIsMaker".to_owned(), json!(value));
        }
        if let Some(value) = bool_field(&map, "defaultIsChecker") {
            payload_map.insert("defaultIsChecker".to_owned(), json!(value));
        }
        if let Some(status) = status {
            payload_map.insert("status".to_owned(), json!(status));
        }
        if authorities.is_some() {
            payload_map.insert("authorities".to_owned(), json!(new_authorities));
        }
        payload_map.insert("addedAuthorities".to_owned(), json!(added));
        payload_map.insert("removedAuthorities".to_owned(), json!(removed));
        payload_map.insert(
            "sodWarnings".to_owned(),
            json!(pg_domain_auth::sod_warnings(&new_authorities)),
        );
        payload_map.insert("affectedUserCount".to_owned(), json!(affected));
        payload_map.insert("checklist".to_owned(), json!(checklist));
        let actor_id = principal_uuid(Some(principal))?;
        let approval = create_role_approval(
            state,
            actor_id,
            role_id,
            Value::Object(payload_map),
            &reason,
            Some(version),
        )
        .await?;
        accepted(&json!({
            "status": "PENDING_REVIEW",
            "approvalRequestId": approval,
            "affectedUserCount": affected,
        }))
    })
}

fn archive_role_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = principal
            .ok_or_else(|| ApiError::new(401, "AUTH_REQUIRED", "A bearer token is required"))?;
        let role_id = path_uuid(request.path(), 1)?;
        let map = read_json(request, payload).await?;
        let (_version, is_system, pending) = role_version(state, role_id).await?;
        if is_system {
            return Err(ApiError::new(
                403,
                "SYSTEM_ROLE_IMMUTABLE",
                "A system role cannot be archived",
            ));
        }
        if let Some(pending) = pending {
            return Err(ApiError::new(
                409,
                "APPROVAL_ALREADY_PENDING",
                "This role already has a pending approval request",
            )
            .with_details(json!({ "approvalRequestId": pending })));
        }
        let reason = require_reason(&map)?;
        let checklist = require_checklist(&map)?;
        let action = string_field(&map, "action").unwrap_or_else(|| "ARCHIVE".to_owned());
        let normalized_action = if action == "UNARCHIVE" {
            "UNARCHIVE"
        } else {
            "ARCHIVE"
        };
        let target_status = if normalized_action == "UNARCHIVE" {
            "ACTIVE"
        } else {
            "ARCHIVED"
        };
        let meta = sqlx::query(
            "SELECT ar.name, ar.slug, ar.status, count(uar.user_id) AS affected_users
               FROM access_roles ar
               LEFT JOIN user_access_roles uar ON uar.role_id = ar.id
              WHERE ar.id = $1::uuid
              GROUP BY ar.id",
        )
        .bind(role_id)
        .fetch_one(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        let role_name: String = meta
            .try_get("name")
            .map_err(crate::routes::common::database_error)?;
        let role_slug: String = meta
            .try_get("slug")
            .map_err(crate::routes::common::database_error)?;
        let current_status: String = meta
            .try_get("status")
            .map_err(crate::routes::common::database_error)?;
        let affected_user_count: i64 = meta
            .try_get("affected_users")
            .map_err(crate::routes::common::database_error)?;
        if current_status == target_status {
            return Err(ApiError::new(
                409,
                "ROLE_STATUS_UNCHANGED",
                format!("Role is already {target_status}"),
            ));
        }
        let actor_id = principal_uuid(Some(principal))?;
        let approval = create_role_approval(
            state,
            actor_id,
            role_id,
            json!({
                "action": normalized_action,
                "roleId": role_id,
                "name": role_name,
                "slug": role_slug,
                "previousStatus": current_status,
                "status": target_status,
                "affectedUserCount": affected_user_count,
                "checklist": checklist,
            }),
            &reason,
            None,
        )
        .await?;
        accepted(&json!({ "status": "PENDING_REVIEW", "approvalRequestId": approval }))
    })
}

fn delete_role_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    respond(request, async move {
        let principal = principal
            .ok_or_else(|| ApiError::new(401, "AUTH_REQUIRED", "A bearer token is required"))?;
        let role_id = path_uuid(request.path(), 0)?;
        let (_version, is_system, pending) = role_version(state, role_id).await?;
        if is_system {
            return Err(ApiError::new(
                403,
                "SYSTEM_ROLE_IMMUTABLE",
                "A system role cannot be deleted",
            ));
        }
        if let Some(pending) = pending {
            return Err(ApiError::new(
                409,
                "APPROVAL_ALREADY_PENDING",
                "This role already has a pending approval request",
            )
            .with_details(json!({ "approvalRequestId": pending })));
        }
        let assigned: i64 =
            sqlx::query_scalar("SELECT count(*) FROM user_access_roles WHERE role_id = $1::uuid")
                .bind(role_id)
                .fetch_one(&state.pools.main)
                .await
                .map_err(crate::routes::common::database_error)?;
        if assigned > 0 {
            return Err(ApiError::new(
                409,
                "ROLE_IN_USE",
                "The role is assigned to at least one user; archive it instead",
            )
            .with_details(json!({ "assignedUsers": assigned })));
        }
        let meta = sqlx::query(
            "SELECT ar.name, ar.slug,
                    coalesce(array_agg(ara.authority_key ORDER BY ara.authority_key)
                             FILTER (WHERE ara.authority_key IS NOT NULL), '{}') AS authorities
               FROM access_roles ar
               LEFT JOIN access_role_authorities ara ON ara.role_id = ar.id
              WHERE ar.id = $1::uuid
              GROUP BY ar.id",
        )
        .bind(role_id)
        .fetch_one(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        let role_name: String = meta
            .try_get("name")
            .map_err(crate::routes::common::database_error)?;
        let role_slug: String = meta
            .try_get("slug")
            .map_err(crate::routes::common::database_error)?;
        let authorities: Vec<String> = meta
            .try_get("authorities")
            .map_err(crate::routes::common::database_error)?;
        let actor_id = principal_uuid(Some(principal))?;
        let approval = create_role_approval(
            state,
            actor_id,
            role_id,
            json!({
                "action": "DELETE",
                "roleId": role_id,
                "name": role_name,
                "slug": role_slug,
                "authorities": authorities,
                "removedAuthorities": authorities,
            }),
            "Delete unused access role",
            None,
        )
        .await?;
        accepted(&json!({ "status": "PENDING_REVIEW", "approvalRequestId": approval }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holder_route_reads_the_key_before_the_holders_tail() {
        assert_eq!(
            authority_key_from_path("/internal/admin/authorities/finance:write/holders"),
            "finance:write"
        );
        assert_eq!(
            authority_key_from_path("/internal/admin/authorities/role%3Aassign/holders"),
            "role:assign"
        );
        assert_eq!(
            authority_key_from_path("/internal/admin/authorities/*/holders"),
            "*"
        );
    }

    #[test]
    fn slug_normalisation_and_validation_agree() {
        assert_eq!(slugify_role_name("KYB Reviewer"), "kyb_reviewer");
        assert_eq!(slugify_role_name("Finance & Ops"), "finance_ops");
        assert_eq!(slugify_role_name("  --Report Studio-- "), "report_studio");
        assert!(role_slug_ok(&slugify_role_name("KYB Reviewer")));
        assert!(!role_slug_ok(" "));
        assert!(!role_slug_ok("UPPER"));
    }
}
