//! Staff user reads: `/users`, `/users/summary`, `/users/:id` and `/options/:kind`.
//!
//! Port of `core-back/api/internal/admin.ts:1552-1918`. The user endpoints never select
//! `password_hash`, `mfa_secret_ciphertext` or `invitation_token_hash`; the detail endpoint returns
//! the sanitised academy progress (`publicProgress`), never `_server`. Options are the shared
//! autocomplete sources (`OPTION_LIMIT = 100`).

#![forbid(unsafe_code)]

use chrono::{DateTime, NaiveDateTime, Utc};
use ntex::web::HttpRequest;
use pg_db::list_response;
use pg_domain_auth::Principal;
use pg_http::ApiError;
use serde_json::{json, Map, Value};
use sqlx::Row;
use uuid::Uuid;

use super::helpers::{
    iso, iso_or_null, iso_tz_or_null, js_json, js_limit, last_path_segment, raw_query,
    require_authorities, require_uuid, Params, STAFF_READ_AUTHORITIES,
};
use crate::http::error_response;
use crate::routes::common::json_ok;
use crate::state::AppState;

fn user_columns() -> pg_db::ColumnMap {
    pg_db::ColumnMap::new()
        .with("id", "u.id", pg_db::ColumnKind::Uuid)
        .with("email", "u.email", pg_db::ColumnKind::Text)
        .with("phone", "u.phone", pg_db::ColumnKind::Text)
        .with("role", "u.role::text", pg_db::ColumnKind::Text)
        .with("status", "u.status::text", pg_db::ColumnKind::Text)
        .with("merchantId", "u.merchant_id", pg_db::ColumnKind::Uuid)
        .with("createdAt", "u.created_at", pg_db::ColumnKind::Timestamp)
        .with("updatedAt", "u.updated_at", pg_db::ColumnKind::Timestamp)
}

fn user_spec() -> pg_db::ListSpec {
    pg_db::ListSpec::default()
        .with_search(&["email", "phone"])
        .with_in("status", "status")
        .with_equals("role", "role")
        .with_equals("merchantId", "merchantId")
        .with_date(pg_db::DateFilter::new("createdAt", "createdAt"))
        .with_sortable("email", "email")
        .with_sortable("role", "role")
        .with_sortable("status", "status")
        .with_sortable("createdAt", "createdAt")
        .with_default_sort("createdAt", pg_db::SortDirection::Desc)
}

const USER_SELECT: &[&str] = &[
    "u.id AS id",
    "u.email AS email",
    "u.phone AS phone",
    "u.role::text AS role",
    "u.merchant_id AS merchant_id",
    "u.authorities_map AS authorities_map",
    "u.status::text AS status",
    "u.is_maker AS is_maker",
    "u.is_checker AS is_checker",
    "u.mfa_required AS mfa_required",
    "(u.password_hash IS NOT NULL) AS password_set",
    "(u.password_hash IS NOT NULL AND u.invitation_token_hash IS NULL) AS invitation_accepted",
    "u.invitation_expires_at AS invitation_expires_at",
    "u.created_at AS created_at",
    "u.updated_at AS updated_at",
];

fn user_row(row: &sqlx::postgres::PgRow) -> Result<Value, ApiError> {
    let id: Uuid = row
        .try_get("id")
        .map_err(crate::routes::common::database_error)?;
    let email: String = row
        .try_get("email")
        .map_err(crate::routes::common::database_error)?;
    let phone: Option<String> = row
        .try_get("phone")
        .map_err(crate::routes::common::database_error)?;
    let role: String = row
        .try_get("role")
        .map_err(crate::routes::common::database_error)?;
    let merchant_id: Option<Uuid> = row
        .try_get("merchant_id")
        .map_err(crate::routes::common::database_error)?;
    let authorities_map: Value = row
        .try_get("authorities_map")
        .map_err(crate::routes::common::database_error)?;
    let status: String = row
        .try_get("status")
        .map_err(crate::routes::common::database_error)?;
    let is_maker: bool = row
        .try_get("is_maker")
        .map_err(crate::routes::common::database_error)?;
    let is_checker: bool = row
        .try_get("is_checker")
        .map_err(crate::routes::common::database_error)?;
    let mfa_required: bool = row
        .try_get("mfa_required")
        .map_err(crate::routes::common::database_error)?;
    let password_set: bool = row
        .try_get("password_set")
        .map_err(crate::routes::common::database_error)?;
    let invitation_accepted: bool = row
        .try_get("invitation_accepted")
        .map_err(crate::routes::common::database_error)?;
    let invitation_expires_at: Option<NaiveDateTime> = row
        .try_get("invitation_expires_at")
        .map_err(crate::routes::common::database_error)?;
    let created_at: NaiveDateTime = row
        .try_get("created_at")
        .map_err(crate::routes::common::database_error)?;
    let updated_at: NaiveDateTime = row
        .try_get("updated_at")
        .map_err(crate::routes::common::database_error)?;
    // Optimistic-concurrency token for USER edits (`baseVersion` on PATCH; `users` has no
    // version column, so this is a fingerprint of the governed state).
    let version = pg_gov_exec::commerce::user_state_version(
        &role,
        &status,
        &authorities_map,
        is_maker,
        is_checker,
        mfa_required,
    );
    Ok(json!({
        "id": id,
        "version": version,
        "email": email,
        "phone": phone,
        "role": role,
        "merchantId": merchant_id,
        "authoritiesMap": js_json(authorities_map),
        "status": status,
        "isMaker": is_maker,
        "isChecker": is_checker,
        "mfaRequired": mfa_required,
        "passwordSet": password_set,
        "invitationAccepted": invitation_accepted,
        "invitationExpiresAt": iso_or_null(invitation_expires_at),
        "createdAt": iso(created_at),
        "updatedAt": iso(updated_at),
    }))
}

/// `String(request.query.scope ?? "").trim().toLowerCase()`: the TS filter is case-insensitive.
fn normalize_scope(raw: Option<String>) -> Option<String> {
    raw.map(|scope| scope.to_ascii_lowercase())
}

fn scope_clause(built: &mut pg_db::BuiltListQuery, scope: Option<String>) {
    let clause = match scope.as_deref() {
        Some("admin") => Some("u.merchant_id IS NULL"),
        Some("merchant") => Some("u.merchant_id IS NOT NULL"),
        _ => None,
    };
    if let Some(clause) = clause {
        if built.where_sql.is_empty() {
            built.where_sql = format!("WHERE {clause}");
        } else {
            built.where_sql = format!("{} AND {clause}", built.where_sql);
        }
    }
}

fn source_rows(built: &pg_db::BuiltListQuery, rows: &[Value]) -> Vec<Vec<pg_db::CursorValue>> {
    let Some(plan) = &built.keyset else {
        return Vec::new();
    };
    if plan.fields.len() != 2 || plan.fields[0].path != "createdAt" || plan.fields[1].path != "id" {
        return Vec::new();
    }
    rows.iter()
        .filter_map(|row| {
            let created = row.get("createdAt")?.as_str()?;
            let id = row.get("id")?.as_str()?;
            Some(vec![
                pg_db::CursorValue::Date(created.to_owned()),
                pg_db::CursorValue::Text(id.to_owned()),
            ])
        })
        .collect()
}

fn append_where(built: &mut pg_db::BuiltListQuery, clause: &str) {
    if built.where_sql.is_empty() {
        built.where_sql = format!("WHERE {clause}");
    } else {
        built.where_sql = format!("{} AND {clause}", built.where_sql);
    }
}

fn role_id_clause(built: &mut pg_db::BuiltListQuery, raw: Option<&str>) -> Result<(), ApiError> {
    let Some(trimmed) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(());
    };
    let role_uuid = uuid::Uuid::parse_str(trimmed)
        .map_err(|_| ApiError::new(400, "INVALID_QUERY", "'roleId' must be a valid UUID"))?;
    let clause = format!(
        "EXISTS (SELECT 1 FROM user_access_roles uar WHERE uar.user_id = u.id AND uar.role_id = '{role_uuid}'::uuid)"
    );
    append_where(built, &clause);
    Ok(())
}

/// `GET /internal/admin/users`.
pub async fn list_users(state: &AppState, request: &HttpRequest) -> Result<Value, ApiError> {
    let raw = raw_query(request);
    let mut built = pg_db::build_list_query(&raw, &user_spec(), &user_columns())
        .map_err(crate::auth::db_error)?;
    let params = Params::parse(request.query_string());
    scope_clause(&mut built, normalize_scope(params.string("scope")));
    role_id_clause(&mut built, params.string("roleId").as_deref())?;
    // The page carries its filtered total (`count(*) OVER ()`); the count statement is kept for
    // an empty offset page and for `include_total=false` callers.
    let mut columns: Vec<&str> = USER_SELECT.to_vec();
    columns.push("count(*) OVER () AS page_total");
    let sql = built.select_sql("users u", &columns);
    let rows = built
        .bind_rows(&sql)
        .fetch_all(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
    let page_total: Option<i64> = rows
        .first()
        .map(|row| {
            row.try_get("page_total")
                .map_err(crate::routes::common::database_error)
        })
        .transpose()?;
    let total: Option<i64> = if !built.include_total {
        None
    } else if page_total.is_none() && built.skip != 0 {
        pg_db::count_unless_skipped(&built, "users u", &state.pools.main)
            .await
            .map_err(crate::auth::db_error)?
    } else {
        Some(page_total.unwrap_or(0))
    };
    // One connection and three set-based queries for the whole page. The per-row variant ran
    // ~6 queries (role summary, assigned ids, direct/denied, provenance) for every user.
    let mut users = Vec::with_capacity(rows.len());
    let mut ids = Vec::with_capacity(rows.len());
    for row in &rows {
        let user = user_row(row)?;
        if let Some(id) = user
            .get("id")
            .and_then(Value::as_str)
            .and_then(|raw| Uuid::parse_str(raw).ok())
        {
            ids.push(id);
        }
        users.push(user);
    }
    if !ids.is_empty() {
        let mut connection = state
            .pools
            .main
            .acquire()
            .await
            .map_err(crate::routes::common::database_error)?;
        let mut access = pg_gov_exec::access_roles::enrich_users(&mut connection, &ids)
            .await
            .map_err(gov_error)?;
        drop(connection);
        for user in &mut users {
            let Some(id) = user
                .get("id")
                .and_then(Value::as_str)
                .and_then(|raw| Uuid::parse_str(raw).ok())
            else {
                continue;
            };
            if let Some(entry) = access.remove(&id) {
                let current = std::mem::take(user);
                *user = apply_user_access(current, &entry);
            }
        }
    }
    let source = source_rows(&built, &users);
    Ok(list_response(
        "users",
        Value::Array(users),
        total,
        &built,
        &source,
    ))
}

/// `GET /internal/admin/users/summary`.
pub async fn users_summary(state: &AppState, _request: &HttpRequest) -> Result<Value, ApiError> {
    let rows = sqlx::query(
        "SELECT role::text AS role, status::text AS status, is_maker, is_checker,
                (password_hash IS NOT NULL AND invitation_token_hash IS NULL) AS invitation_accepted
           FROM users
          WHERE merchant_id IS NULL",
    )
    .fetch_all(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    let mut by_role: Map<String, Value> = Map::new();
    let mut by_status: Map<String, Value> = Map::new();
    let mut makers = 0i64;
    let mut checkers = 0i64;
    let mut four_eyes = 0i64;
    let mut activation_pending = 0i64;
    for row in &rows {
        let role: String = row
            .try_get("role")
            .map_err(crate::routes::common::database_error)?;
        let status: String = row
            .try_get("status")
            .map_err(crate::routes::common::database_error)?;
        let is_maker: bool = row
            .try_get("is_maker")
            .map_err(crate::routes::common::database_error)?;
        let is_checker: bool = row
            .try_get("is_checker")
            .map_err(crate::routes::common::database_error)?;
        let invitation_accepted: bool = row
            .try_get("invitation_accepted")
            .map_err(crate::routes::common::database_error)?;
        if status == "INVITED" && invitation_accepted {
            activation_pending += 1;
        }
        let role_count = by_role.get(&role).and_then(Value::as_i64).unwrap_or(0) + 1;
        by_role.insert(role, json!(role_count));
        let status_count = by_status.get(&status).and_then(Value::as_i64).unwrap_or(0) + 1;
        by_status.insert(status, json!(status_count));
        if is_maker {
            makers += 1;
        }
        if is_checker {
            checkers += 1;
        }
        if is_maker && is_checker {
            four_eyes += 1;
        }
    }
    let count = |status: &str| by_status.get(status).and_then(Value::as_i64).unwrap_or(0);
    Ok(json!({
        "summary": {
            "total": rows.len(),
            "active": count("ACTIVE"),
            "invited": count("INVITED"),
            "activationPending": activation_pending,
            "suspended": count("SUSPENDED"),
            "disabled": count("DISABLED"),
            "makers": makers,
            "checkers": checkers,
            "fourEyes": four_eyes,
            "byRole": by_role,
            "byStatus": by_status,
        }
    }))
}

/// `publicProgress` subset: drops `_server` and any open exam that already expired. Catalog
/// validation of every entry is P8-T08 (`DEV` note in the module report); the user detail endpoint
/// must never expose `_server` regardless.
fn public_progress(raw: Option<Value>, now: NaiveDateTime) -> Value {
    let Some(Value::Object(mut progress)) = raw else {
        let now = iso(now);
        return json!({
            "schema": 1,
            "rev": 0,
            "startedAt": now,
            "updatedAt": now,
            "contentVersion": "1.0.0",
            "guideRead": {},
            "lessons": {},
            "labs": {},
            "exams": {},
            "badges": [],
        });
    };
    if progress.get("schema").and_then(Value::as_i64) != Some(1) {
        let now = iso(now);
        return json!({
            "schema": 1,
            "rev": 0,
            "startedAt": now,
            "updatedAt": now,
            "contentVersion": progress
                .get("contentVersion")
                .cloned()
                .unwrap_or_else(|| Value::String("1.0.0".to_owned())),
            "guideRead": {},
            "lessons": {},
            "labs": {},
            "exams": {},
            "badges": [],
        });
    }
    progress.remove("_server");
    if let Some(Value::Object(exams)) = progress.get_mut("exams") {
        for entry in exams.values_mut() {
            let expired = entry
                .get("open")
                .and_then(|open| open.get("expiresAt"))
                .and_then(Value::as_str)
                .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
                .is_some_and(|expires| expires.naive_utc() <= now);
            if expired {
                if let Value::Object(entry) = entry {
                    entry.remove("open");
                }
            }
        }
    }
    js_json(Value::Object(progress))
}

fn audit_entry_json(entry: &sqlx::postgres::PgRow) -> Result<Value, ApiError> {
    let audit_id: Uuid = entry
        .try_get("id")
        .map_err(crate::routes::common::database_error)?;
    let audit_created_at: NaiveDateTime = entry
        .try_get("created_at")
        .map_err(crate::routes::common::database_error)?;
    let action: String = entry
        .try_get("action")
        .map_err(crate::routes::common::database_error)?;
    let role: String = entry
        .try_get("role")
        .map_err(crate::routes::common::database_error)?;
    let entity_type: String = entry
        .try_get("entity_type")
        .map_err(crate::routes::common::database_error)?;
    let entity_id: String = entry
        .try_get("entity_id")
        .map_err(crate::routes::common::database_error)?;
    let before_json: Value = entry
        .try_get("before_json")
        .map_err(crate::routes::common::database_error)?;
    let after_json: Value = entry
        .try_get("after_json")
        .map_err(crate::routes::common::database_error)?;
    let approval_request_id: Option<Uuid> = entry
        .try_get("approval_request_id")
        .map_err(crate::routes::common::database_error)?;
    Ok(json!({
        "id": audit_id,
        "createdAt": iso(audit_created_at),
        "action": action,
        "role": role,
        "entityType": entity_type,
        "entityId": entity_id,
        "beforeJson": js_json(before_json),
        "afterJson": js_json(after_json),
        "approvalRequestId": approval_request_id,
    }))
}

/// IPv4 → `a.b.*.*`, IPv6 → first two groups, anything else hidden.
fn mask_ip(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return "—".to_owned();
    }
    if trimmed.contains(':') {
        let groups: Vec<&str> = trimmed
            .split(':')
            .filter(|group| !group.is_empty())
            .collect();
        return if groups.len() >= 2 {
            format!("{}:{}::", groups[0], groups[1])
        } else {
            "—".to_owned()
        };
    }
    let octets: Vec<&str> = trimmed.split('.').collect();
    if octets.len() == 4 {
        format!("{}.{}.*.*", octets[0], octets[1])
    } else {
        "—".to_owned()
    }
}

fn mfa_challenge_json(
    entry: &sqlx::postgres::PgRow,
    now: NaiveDateTime,
) -> Result<Value, ApiError> {
    let id: Uuid = entry
        .try_get("id")
        .map_err(crate::routes::common::database_error)?;
    let created_at: NaiveDateTime = entry
        .try_get("created_at")
        .map_err(crate::routes::common::database_error)?;
    let channel: String = entry
        .try_get("channel")
        .map_err(crate::routes::common::database_error)?;
    let purpose: String = entry
        .try_get("purpose")
        .map_err(crate::routes::common::database_error)?;
    let consumed_at: Option<NaiveDateTime> = entry
        .try_get("consumed_at")
        .map_err(crate::routes::common::database_error)?;
    let locked_at: Option<NaiveDateTime> = entry
        .try_get("locked_at")
        .map_err(crate::routes::common::database_error)?;
    let expires_at: NaiveDateTime = entry
        .try_get("expires_at")
        .map_err(crate::routes::common::database_error)?;
    let ip: Option<String> = entry
        .try_get("ip")
        .map_err(crate::routes::common::database_error)?;
    let status = if consumed_at.is_some() {
        "CONSUMED"
    } else if locked_at.is_some() {
        "LOCKED"
    } else if expires_at <= now {
        "EXPIRED"
    } else {
        "PENDING"
    };
    Ok(json!({
        "id": id,
        "createdAt": iso(created_at),
        "channel": channel,
        "purpose": purpose,
        "status": status,
        "consumedAt": iso_or_null(consumed_at),
        "lockedAt": iso_or_null(locked_at),
        "expiresAt": iso(expires_at),
        "ipMasked": ip.as_deref().map(mask_ip),
    }))
}

fn staff_capabilities(principal: Option<&Principal>) -> Value {
    let Some(principal) = principal else {
        return json!({
            "manageAccess": false,
            "manageSecurity": false,
            "viewSecurity": false,
            "viewApprovals": false,
            "assignRoles": false,
            "manageRoles": false,
        });
    };
    let has = |required: &[&str]| require_authorities(principal, required).is_ok();
    let manage_access = has(&["user:write", "security:write"]);
    let manage_security = has(&["security:write"]);
    let view_security = has(&["security:read", "security:write"]);
    let view_approvals = view_security || has(&["approval:read"]);
    json!({
        "manageAccess": manage_access,
        "manageSecurity": manage_security,
        "viewSecurity": view_security,
        "viewApprovals": view_approvals,
        "assignRoles": has(&["role:assign", "user:write", "security:write"]),
        "manageRoles": has(&["role:write", "security:write"]),
    })
}

fn gov_error(error: pg_gov_exec::GovExecError) -> ApiError {
    let mut api = ApiError::new(error.status, &error.code, &error.message);
    if let Some(details) = error.details {
        api = api.with_details(details);
    }
    api
}

/// Decorate a user projection with the access-role layer, direct overrides, provenance, SoD
/// warnings and the access-layer-aware optimistic version.
fn apply_user_access(
    mut user: Value,
    access: &pg_gov_exec::access_roles::UserAccessEnrichment,
) -> Value {
    let authorities_map = user.get("authoritiesMap").cloned().unwrap_or(Value::Null);
    let effective: Vec<String> = match &authorities_map {
        Value::Array(items) => items
            .iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect(),
        Value::Object(map) => map
            .iter()
            .filter(|(_, value)| value.as_bool() == Some(true))
            .map(|(key, _)| key.clone())
            .collect(),
        _ => access
            .provenance
            .iter()
            .filter(|(_, entry)| entry.get("state").and_then(Value::as_str) != Some("DIRECT_DENY"))
            .map(|(key, _)| key.clone())
            .collect(),
    };
    let role_ids: Vec<String> = access.role_ids.iter().map(Uuid::to_string).collect();
    if let Some(object) = user.as_object_mut() {
        let role = object
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let status = object
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("INVITED")
            .to_owned();
        object.insert(
            "assignedRoles".to_owned(),
            Value::Array(access.roles.clone()),
        );
        object.insert("directAuthorities".to_owned(), json!(access.direct));
        object.insert("deniedAuthorities".to_owned(), json!(access.denied));
        object.insert("effectiveAuthorities".to_owned(), json!(effective.clone()));
        object.insert(
            "authorityProvenance".to_owned(),
            Value::Object(access.provenance.clone()),
        );
        object.insert(
            "sodWarnings".to_owned(),
            Value::Array(pg_domain_auth::sod_warnings(&effective)),
        );
        let version = pg_gov_exec::commerce::user_state_version_with_roles(
            &role,
            &status,
            &authorities_map,
            object
                .get("isMaker")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            object
                .get("isChecker")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            object
                .get("mfaRequired")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            &role_ids,
            &access.direct,
            &access.denied,
        );
        object.insert("version".to_owned(), json!(version));
    }
    user
}

async fn enrich_user_access(state: &AppState, user: Value) -> Result<Value, ApiError> {
    let Some(id) = user
        .get("id")
        .and_then(Value::as_str)
        .and_then(|raw| Uuid::parse_str(raw).ok())
    else {
        return Ok(user);
    };
    let mut connection = state
        .pools
        .main
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    let mut access = pg_gov_exec::access_roles::enrich_users(&mut connection, &[id])
        .await
        .map_err(gov_error)?;
    drop(connection);
    let access = access.remove(&id).unwrap_or_default();
    Ok(apply_user_access(user, &access))
}

/// `GET /internal/admin/users/:id`.
pub async fn user_detail(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
) -> Result<Value, ApiError> {
    let id = require_uuid(last_path_segment(request.path()), "id")?;
    let capabilities = staff_capabilities(principal);
    let view_security = capabilities
        .get("viewSecurity")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let view_approvals = capabilities
        .get("viewApprovals")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let manage_access = capabilities
        .get("manageAccess")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let row = sqlx::query(
        "SELECT u.id, u.created_at, u.updated_at, u.merchant_id, u.email, u.phone,
                u.role::text AS role, u.authorities_map, u.app_scope_ids, u.is_maker,
                u.is_checker, u.mfa_required, (u.password_hash IS NOT NULL) AS password_set,
                (u.password_hash IS NOT NULL AND u.invitation_token_hash IS NULL) AS invitation_accepted,
                u.status::text AS status, u.invited_by, u.invitation_expires_at,
                u.academy_progress_json, u.last_activity_at, u.sessions_invalid_before,
                inviter.email AS invited_by_email
           FROM users u
           LEFT JOIN users inviter ON inviter.id = u.invited_by
          WHERE u.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?
    .ok_or_else(|| ApiError::new(404, "USER_NOT_FOUND", "The user does not exist"))?;

    let user_id: Uuid = row
        .try_get("id")
        .map_err(crate::routes::common::database_error)?;
    let created_at: NaiveDateTime = row
        .try_get("created_at")
        .map_err(crate::routes::common::database_error)?;
    let updated_at: NaiveDateTime = row
        .try_get("updated_at")
        .map_err(crate::routes::common::database_error)?;
    let merchant_id: Option<Uuid> = row
        .try_get("merchant_id")
        .map_err(crate::routes::common::database_error)?;
    let email: String = row
        .try_get("email")
        .map_err(crate::routes::common::database_error)?;
    let phone: Option<String> = row
        .try_get("phone")
        .map_err(crate::routes::common::database_error)?;
    let role: String = row
        .try_get("role")
        .map_err(crate::routes::common::database_error)?;
    let authorities_map: Value = row
        .try_get("authorities_map")
        .map_err(crate::routes::common::database_error)?;
    let app_scope_ids: Option<Value> = row
        .try_get("app_scope_ids")
        .map_err(crate::routes::common::database_error)?;
    let is_maker: bool = row
        .try_get("is_maker")
        .map_err(crate::routes::common::database_error)?;
    let is_checker: bool = row
        .try_get("is_checker")
        .map_err(crate::routes::common::database_error)?;
    let mfa_required: bool = row
        .try_get("mfa_required")
        .map_err(crate::routes::common::database_error)?;
    let password_set: bool = row
        .try_get("password_set")
        .map_err(crate::routes::common::database_error)?;
    let invitation_accepted: bool = row
        .try_get("invitation_accepted")
        .map_err(crate::routes::common::database_error)?;
    let status: String = row
        .try_get("status")
        .map_err(crate::routes::common::database_error)?;
    let invited_by: Option<Uuid> = row
        .try_get("invited_by")
        .map_err(crate::routes::common::database_error)?;
    let invitation_expires_at: Option<NaiveDateTime> = row
        .try_get("invitation_expires_at")
        .map_err(crate::routes::common::database_error)?;
    let academy_progress_json: Option<Value> = row
        .try_get("academy_progress_json")
        .map_err(crate::routes::common::database_error)?;
    let last_activity_at: Option<DateTime<Utc>> = row
        .try_get("last_activity_at")
        .map_err(crate::routes::common::database_error)?;
    let sessions_invalid_before: Option<DateTime<Utc>> = row
        .try_get("sessions_invalid_before")
        .map_err(crate::routes::common::database_error)?;
    let invited_by_email: Option<String> = row
        .try_get("invited_by_email")
        .map_err(crate::routes::common::database_error)?;
    let now = Utc::now().naive_utc();

    // One statement for the approval history (when the caller may view approvals) and the
    // pending activation request about this user (when the caller may view or manage access).
    let (approval_history, pending_approval) = if view_approvals || manage_access {
        let rows = sqlx::query(
            "SELECT 'history' AS kind, id, subject_type, subject_id, state, mode, maker_user_id,
                    checker_user_id, maker_reason, rejection_reason, created_at, updated_at,
                    expires_at, maker_email, checker_email
               FROM (
                 SELECT a.id, a.subject_type, a.subject_id, a.state::text AS state,
                        a.mode::text AS mode, a.maker_user_id, a.checker_user_id,
                        a.maker_reason, a.rejection_reason, a.created_at, a.updated_at,
                        a.expires_at, m.email AS maker_email, c.email AS checker_email
                   FROM approval_requests a
                   JOIN users m ON m.id = a.maker_user_id
                   LEFT JOIN users c ON c.id = a.checker_user_id
                  WHERE $3::boolean
                    AND (a.maker_user_id = $1 OR a.checker_user_id = $1)
                  ORDER BY a.created_at DESC, a.id DESC
                  LIMIT 25
               ) history
             UNION ALL
             SELECT 'pending', id, subject_type, subject_id, state, mode, maker_user_id,
                    NULL::uuid, maker_reason, NULL::text, created_at, NULL::timestamp,
                    expires_at, maker_email, NULL::text
               FROM (
                 SELECT a.id, a.subject_type, a.subject_id, a.state::text AS state,
                        a.mode::text AS mode, a.maker_user_id, a.maker_reason, a.created_at,
                        a.expires_at, m.email AS maker_email
                   FROM approval_requests a
                   JOIN users m ON m.id = a.maker_user_id
                  WHERE a.subject_type = 'USER' AND a.subject_id = $2
                    AND a.state IN ('PENDING_REVIEW', 'DRAFT')
                  ORDER BY a.created_at DESC, a.id DESC
                  LIMIT 1
               ) pending",
        )
        .bind(user_id)
        .bind(user_id.to_string())
        .bind(view_approvals)
        .fetch_all(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        let mut histories: Vec<&sqlx::postgres::PgRow> = Vec::new();
        let mut pending_row: Option<&sqlx::postgres::PgRow> = None;
        for row in &rows {
            let kind: String = row
                .try_get("kind")
                .map_err(crate::routes::common::database_error)?;
            if kind == "history" {
                histories.push(row);
            } else if pending_row.is_none() {
                pending_row = Some(row);
            }
        }
        let mut approval_history = Vec::with_capacity(histories.len());
        for entry in histories {
            let approval_id: Uuid = entry
                .try_get("id")
                .map_err(crate::routes::common::database_error)?;
            let subject_type: String = entry
                .try_get("subject_type")
                .map_err(crate::routes::common::database_error)?;
            let subject_id: String = entry
                .try_get("subject_id")
                .map_err(crate::routes::common::database_error)?;
            let state: String = entry
                .try_get("state")
                .map_err(crate::routes::common::database_error)?;
            let mode: String = entry
                .try_get("mode")
                .map_err(crate::routes::common::database_error)?;
            let maker_user_id: Uuid = entry
                .try_get("maker_user_id")
                .map_err(crate::routes::common::database_error)?;
            let checker_user_id: Option<Uuid> = entry
                .try_get("checker_user_id")
                .map_err(crate::routes::common::database_error)?;
            let maker_reason: Option<String> = entry
                .try_get("maker_reason")
                .map_err(crate::routes::common::database_error)?;
            let rejection_reason: Option<String> = entry
                .try_get("rejection_reason")
                .map_err(crate::routes::common::database_error)?;
            let approval_created_at: NaiveDateTime = entry
                .try_get("created_at")
                .map_err(crate::routes::common::database_error)?;
            let approval_updated_at: NaiveDateTime = entry
                .try_get("updated_at")
                .map_err(crate::routes::common::database_error)?;
            let expires_at: Option<NaiveDateTime> = entry
                .try_get("expires_at")
                .map_err(crate::routes::common::database_error)?;
            let maker_email: String = entry
                .try_get("maker_email")
                .map_err(crate::routes::common::database_error)?;
            let checker_email: Option<String> = entry
                .try_get("checker_email")
                .map_err(crate::routes::common::database_error)?;
            approval_history.push(json!({
                "id": approval_id,
                "subjectType": subject_type,
                "subjectId": subject_id,
                "state": state,
                "mode": mode,
                "makerUserId": maker_user_id,
                "checkerUserId": checker_user_id,
                "makerReason": maker_reason,
                "rejectionReason": rejection_reason,
                "createdAt": iso(approval_created_at),
                "updatedAt": iso(approval_updated_at),
                "expiresAt": iso_or_null(expires_at),
                "maker": { "id": maker_user_id, "email": maker_email },
                "checker": checker_user_id.map_or(Value::Null, |checker_id| json!({
                    "id": checker_id,
                    "email": checker_email.unwrap_or_default(),
                })),
            }));
        }
        let pending_approval = pending_row
            .map(|entry| {
                let id: Uuid = entry
                    .try_get("id")
                    .map_err(crate::routes::common::database_error)?;
                let state: String = entry
                    .try_get("state")
                    .map_err(crate::routes::common::database_error)?;
                let subject_type: String = entry
                    .try_get("subject_type")
                    .map_err(crate::routes::common::database_error)?;
                let subject_id: String = entry
                    .try_get("subject_id")
                    .map_err(crate::routes::common::database_error)?;
                let mode: String = entry
                    .try_get("mode")
                    .map_err(crate::routes::common::database_error)?;
                let maker_user_id: Uuid = entry
                    .try_get("maker_user_id")
                    .map_err(crate::routes::common::database_error)?;
                let maker_email: String = entry
                    .try_get("maker_email")
                    .map_err(crate::routes::common::database_error)?;
                let maker_reason: Option<String> = entry
                    .try_get("maker_reason")
                    .map_err(crate::routes::common::database_error)?;
                let created_at: NaiveDateTime = entry
                    .try_get("created_at")
                    .map_err(crate::routes::common::database_error)?;
                let expires_at: Option<NaiveDateTime> = entry
                    .try_get("expires_at")
                    .map_err(crate::routes::common::database_error)?;
                Ok::<Value, ApiError>(json!({
                    "id": id,
                    "subjectType": subject_type,
                    "subjectId": subject_id,
                    "state": state,
                    "mode": mode,
                    "makerUserId": maker_user_id,
                    "makerEmail": maker_email,
                    "makerReason": maker_reason,
                    "createdAt": iso(created_at),
                    "expiresAt": iso_or_null(expires_at),
                }))
            })
            .transpose()?;
        (approval_history, pending_approval)
    } else {
        (Vec::new(), None)
    };

    // One statement for the two audit trails (events by the user and events about the user);
    // each arm keeps its own ordering and limit.
    let (audit_trail, subject_audit_trail) = if view_security {
        let rows = sqlx::query(
            "SELECT 'actor' AS kind, id, created_at, action, role, entity_type, entity_id,
                    before_json, after_json, approval_request_id
               FROM (
                 SELECT id, created_at, action, role, entity_type, entity_id, before_json,
                        after_json, approval_request_id
                   FROM audit_log WHERE actor_id = $1
                  ORDER BY created_at DESC, id DESC LIMIT 50
               ) actor_log
             UNION ALL
             SELECT 'subject', id, created_at, action, role, entity_type, entity_id,
                    before_json, after_json, approval_request_id
               FROM (
                 SELECT id, created_at, action, role, entity_type, entity_id, before_json,
                        after_json, approval_request_id
                   FROM audit_log WHERE entity_type = 'USER' AND entity_id = $2
                  ORDER BY created_at DESC, id DESC LIMIT 50
               ) subject_log",
        )
        .bind(user_id)
        .bind(user_id.to_string())
        .fetch_all(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        let mut audit_trail = Vec::new();
        let mut subject_audit_trail = Vec::new();
        for row in &rows {
            let kind: String = row
                .try_get("kind")
                .map_err(crate::routes::common::database_error)?;
            let entry = audit_entry_json(row)?;
            if kind == "actor" {
                audit_trail.push(entry);
            } else {
                subject_audit_trail.push(entry);
            }
        }
        (audit_trail, subject_audit_trail)
    } else {
        (Vec::new(), Vec::new())
    };

    let mfa_challenges = if view_security {
        sqlx::query(
            "SELECT id, created_at, channel, purpose, consumed_at, locked_at, expires_at, ip
               FROM mfa_challenges
              WHERE user_id = $1
              ORDER BY created_at DESC, id DESC
              LIMIT 20",
        )
        .bind(user_id)
        .fetch_all(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?
    } else {
        Vec::new()
    };

    let mut authentication_events = Vec::with_capacity(mfa_challenges.len());
    for entry in &mfa_challenges {
        authentication_events.push(mfa_challenge_json(entry, now)?);
    }

    let version = pg_gov_exec::commerce::user_state_version(
        &role,
        &status,
        &authorities_map,
        is_maker,
        is_checker,
        mfa_required,
    );
    let mut user = json!({
        "id": user_id,
        "version": version,
        "createdAt": iso(created_at),
        "updatedAt": iso(updated_at),
        "merchantId": merchant_id,
        "email": email,
        "phone": phone,
        "role": role,
        "authoritiesMap": js_json(authorities_map),
        "appScopeIds": app_scope_ids.map(js_json),
        "isMaker": is_maker,
        "isChecker": is_checker,
        "mfaRequired": mfa_required,
        "passwordSet": password_set,
        "invitationAccepted": invitation_accepted,
        "status": status,
        "invitedById": invited_by,
        "invitedByEmail": invited_by_email,
        "invitationExpiresAt": iso_or_null(invitation_expires_at),
        "lastActivityAt": iso_tz_or_null(last_activity_at),
        "academyProgressJson": public_progress(academy_progress_json, now),
    });
    if view_security {
        user["sessionsInvalidBefore"] = iso_tz_or_null(sessions_invalid_before);
    }
    let user = enrich_user_access(state, user).await?;
    Ok(json!({
        "user": user,
        "capabilities": capabilities,
        "approvalHistory": approval_history,
        "pendingApproval": pending_approval,
        "auditTrail": audit_trail,
        "auditSubjectTrail": subject_audit_trail,
        "authenticationEvents": authentication_events,
    }))
}

/// `GET /internal/admin/options/:kind`.
pub async fn options(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
) -> Result<Value, ApiError> {
    let kind = last_path_segment(request.path()).to_owned();
    let params = Params::parse(request.query_string());
    let required: &[&str] = if kind == "users" {
        &["user:read", "security:read"]
    } else {
        STAFF_READ_AUTHORITIES
    };
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    require_authorities(principal, required)?;
    let search = params.string("search");
    let pattern = search.as_ref().map(|value| format!("%{value}%"));
    let limit = js_limit(params.get("limit"), 50.0, 1.0, 100.0);
    let owner_id = params.string("ownerId");
    let mut items: Vec<Value> = Vec::new();
    match kind.as_str() {
        "merchants" => {
            let rows = sqlx::query(
                "SELECT id, trade_name, legal_name
                   FROM merchants
                  WHERE $1::text IS NULL OR trade_name ILIKE $1 OR legal_name ILIKE $1
                  ORDER BY trade_name ASC
                  LIMIT $2",
            )
            .bind(&pattern)
            .bind(limit)
            .fetch_all(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
            for row in &rows {
                items.push(json!({
                    "value": row.try_get::<Uuid, _>("id").map_err(crate::routes::common::database_error)?,
                    "title": row.try_get::<String, _>("trade_name").map_err(crate::routes::common::database_error)?,
                    "subtitle": row.try_get::<String, _>("legal_name").map_err(crate::routes::common::database_error)?,
                }));
            }
        }
        "rails" => {
            let rows = sqlx::query(
                "SELECT id, code, name_en, name_ar
                   FROM rails
                  WHERE $1::text IS NULL OR code ILIKE $1 OR name_en ILIKE $1 OR name_ar ILIKE $1
                  ORDER BY code ASC
                  LIMIT $2",
            )
            .bind(&pattern)
            .bind(limit)
            .fetch_all(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
            for row in &rows {
                let id: Uuid = row
                    .try_get("id")
                    .map_err(crate::routes::common::database_error)?;
                let code: String = row
                    .try_get("code")
                    .map_err(crate::routes::common::database_error)?;
                let name_en: String = row
                    .try_get("name_en")
                    .map_err(crate::routes::common::database_error)?;
                let name_ar: String = row
                    .try_get("name_ar")
                    .map_err(crate::routes::common::database_error)?;
                items.push(json!({
                    "value": id,
                    "title": format!("{name_en} ({code})"),
                    "subtitle": name_ar,
                }));
            }
        }
        "gateways" => {
            let rows = sqlx::query(
                "SELECT id, code, name
                   FROM gateways
                  WHERE $1::text IS NULL OR code ILIKE $1 OR name ILIKE $1
                  ORDER BY code ASC
                  LIMIT $2",
            )
            .bind(&pattern)
            .bind(limit)
            .fetch_all(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
            for row in &rows {
                let id: Uuid = row
                    .try_get("id")
                    .map_err(crate::routes::common::database_error)?;
                let code: String = row
                    .try_get("code")
                    .map_err(crate::routes::common::database_error)?;
                let name: String = row
                    .try_get("name")
                    .map_err(crate::routes::common::database_error)?;
                items.push(json!({ "value": id, "title": format!("{name} ({code})") }));
            }
        }
        "users" => {
            let rows = sqlx::query(
                "SELECT id, email, role::text AS role
                   FROM users
                  WHERE $1::text IS NULL OR email ILIKE $1 OR phone ILIKE $1
                  ORDER BY email ASC
                  LIMIT $2",
            )
            .bind(&pattern)
            .bind(limit)
            .fetch_all(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
            for row in &rows {
                items.push(json!({
                    "value": row.try_get::<Uuid, _>("id").map_err(crate::routes::common::database_error)?,
                    "title": row.try_get::<String, _>("email").map_err(crate::routes::common::database_error)?,
                    "subtitle": row.try_get::<String, _>("role").map_err(crate::routes::common::database_error)?,
                }));
            }
        }
        "applications" => {
            let rows = sqlx::query(
                "SELECT a.id, a.name, m.trade_name
                   FROM applications a
                   LEFT JOIN merchants m ON m.id = a.merchant_id
                  WHERE $1::text IS NULL OR a.name ILIKE $1
                  ORDER BY a.name ASC
                  LIMIT $2",
            )
            .bind(&pattern)
            .bind(limit)
            .fetch_all(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
            for row in &rows {
                items.push(json!({
                    "value": row.try_get::<Uuid, _>("id").map_err(crate::routes::common::database_error)?,
                    "title": row.try_get::<String, _>("name").map_err(crate::routes::common::database_error)?,
                    "subtitle": row.try_get::<Option<String>, _>("trade_name").map_err(crate::routes::common::database_error)?,
                }));
            }
        }
        "wallets" => {
            let rows = sqlx::query(
                "SELECT w.id, w.currency, m.trade_name
                   FROM wallets w
                   LEFT JOIN merchants m ON m.id = w.merchant_id
                  WHERE $1::text IS NULL OR w.currency ILIKE $1
                  ORDER BY w.created_at DESC, w.id DESC
                  LIMIT $2",
            )
            .bind(&pattern)
            .bind(limit)
            .fetch_all(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
            for row in &rows {
                let id: Uuid = row
                    .try_get("id")
                    .map_err(crate::routes::common::database_error)?;
                let currency: String = row
                    .try_get("currency")
                    .map_err(crate::routes::common::database_error)?;
                let trade_name: Option<String> = row
                    .try_get("trade_name")
                    .map_err(crate::routes::common::database_error)?;
                let title = format!(
                    "{} · {currency}",
                    trade_name.unwrap_or_else(|| id.to_string())
                );
                items.push(json!({ "value": id, "title": title }));
            }
        }
        "credential-sets" => {
            let rows = sqlx::query(
                "SELECT c.id, c.external_merchant_id, c.env::text AS env, g.code
                   FROM credential_sets c
                   JOIN gateways g ON g.id = c.gateway_id
                  WHERE $1::text IS NULL OR c.external_merchant_id ILIKE $1
                  ORDER BY c.created_at DESC, c.id DESC
                  LIMIT $2",
            )
            .bind(&pattern)
            .bind(limit)
            .fetch_all(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
            for row in &rows {
                let id: Uuid = row
                    .try_get("id")
                    .map_err(crate::routes::common::database_error)?;
                let external: Option<String> = row
                    .try_get("external_merchant_id")
                    .map_err(crate::routes::common::database_error)?;
                let env: String = row
                    .try_get("env")
                    .map_err(crate::routes::common::database_error)?;
                let code: String = row
                    .try_get("code")
                    .map_err(crate::routes::common::database_error)?;
                items.push(json!({
                    "value": id,
                    "title": format!("{code} · {}", external.unwrap_or_else(|| id.to_string())),
                    "subtitle": env,
                }));
            }
        }
        "gl-accounts" => {
            let rows = sqlx::query(
                "SELECT id, account_type::text AS account_type, currency, owner_id
                   FROM gl_accounts
                  WHERE ($1::text IS NULL OR (owner_id = $1 AND account_type = 'MERCHANT_WALLET'))
                  ORDER BY account_type ASC, currency ASC, id ASC
                  LIMIT $2",
            )
            .bind(&owner_id)
            .bind(limit)
            .fetch_all(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
            for row in &rows {
                let id: Uuid = row
                    .try_get("id")
                    .map_err(crate::routes::common::database_error)?;
                let account_type: String = row
                    .try_get("account_type")
                    .map_err(crate::routes::common::database_error)?;
                let currency: String = row
                    .try_get("currency")
                    .map_err(crate::routes::common::database_error)?;
                let owner: Option<String> = row
                    .try_get("owner_id")
                    .map_err(crate::routes::common::database_error)?;
                let subtitle = owner
                    .map(|value| value.chars().take(12).collect::<String>())
                    .unwrap_or_else(|| id.to_string().chars().take(8).collect::<String>());
                items.push(json!({
                    "value": id,
                    "title": format!("{account_type} · {currency}"),
                    "subtitle": subtitle,
                }));
            }
        }
        _ => {
            return Err(ApiError::new(
                400,
                "UNKNOWN_OPTION_KIND",
                "Unknown option kind",
            ))
        }
    }
    let total = items.len();
    Ok(json!({ "items": items, "total": total }))
}

macro_rules! handler {
    ($name:ident, $target:path) => {
        pub fn $name<'a>(
            state: &'a AppState,
            request: &'a HttpRequest,
            _principal: Option<&'a Principal>,
            _payload: ntex::web::types::Payload,
        ) -> crate::routes::HandlerFuture<'a> {
            Box::pin(async move {
                match $target(state, request).await {
                    Ok(body) => json_ok(&body),
                    Err(error) => error_response(request, error),
                }
            })
        }
    };
}

handler!(list_users_handler, list_users);
handler!(users_summary_handler, users_summary);

/// The detail handler needs the principal to gate security history and management capabilities.
pub fn user_detail_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: ntex::web::types::Payload,
) -> crate::routes::HandlerFuture<'a> {
    Box::pin(async move {
        match user_detail(state, request, principal).await {
            Ok(body) => json_ok(&body),
            Err(error) => error_response(request, error),
        }
    })
}

/// The options handler needs the authenticated principal for the conditional `user:read` floor.
pub fn options_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: ntex::web::types::Payload,
) -> crate::routes::HandlerFuture<'a> {
    Box::pin(async move {
        match options(state, request, principal).await {
            Ok(body) => json_ok(&body),
            Err(error) => error_response(request, error),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_progress_drops_server_state_and_expired_sessions() {
        let now = NaiveDateTime::parse_from_str("2026-11-28T12:00:00", "%Y-%m-%dT%H:%M:%S")
            .expect("date");
        let raw = json!({
            "schema": 1,
            "rev": 2,
            "contentVersion": "1.0.0",
            "exams": {
                "m0": {
                    "attempts": [],
                    "v": "1.0.0",
                    "open": { "sessionId": "s", "startedAt": "2026-11-28T11:00:00.000Z", "expiresAt": "2026-11-28T11:30:00.000Z" }
                }
            },
            "_server": { "open": { "m0": {} } }
        });
        let sanitised = public_progress(Some(raw), now);
        assert!(sanitised.get("_server").is_none());
        assert!(sanitised["exams"]["m0"].get("open").is_none());
        assert_eq!(sanitised["rev"], 2);
    }

    #[test]
    fn public_progress_fills_a_fresh_record_for_null() {
        let now = NaiveDateTime::parse_from_str("2026-11-28T12:00:00", "%Y-%m-%dT%H:%M:%S")
            .expect("date");
        let sanitised = public_progress(None, now);
        assert_eq!(sanitised["schema"], 1);
        assert_eq!(sanitised["rev"], 0);
        assert_eq!(sanitised["contentVersion"], "1.0.0");
        assert!(sanitised["badges"].as_array().is_some_and(Vec::is_empty));
    }

    #[test]
    fn authentication_event_ips_are_masked() {
        assert_eq!(mask_ip("192.168.1.23"), "192.168.*.*");
        assert_eq!(mask_ip("2001:db8:85a3::8a2e:370:7334"), "2001:db8::");
        assert_eq!(mask_ip("unknown"), "—");
        assert_eq!(mask_ip(""), "—");
    }

    #[test]
    fn the_users_scope_filter_is_case_insensitive() {
        assert_eq!(
            normalize_scope(Some("ADMIN".to_owned())),
            Some("admin".to_owned())
        );
        assert_eq!(
            normalize_scope(Some("Merchant".to_owned())),
            Some("merchant".to_owned())
        );
        assert_eq!(
            normalize_scope(Some("other".to_owned())),
            Some("other".to_owned())
        );
        assert_eq!(normalize_scope(None), None);
    }
}
