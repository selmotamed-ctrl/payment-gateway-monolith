//! Access-role approval execution and the transactional effective-authority materializer.
//!
//! `access_roles` / `access_role_authorities` / `user_access_roles` are the composable layer;
//! `users.direct_authorities` and `users.denied_authorities` are per-user overrides;
//! `users.authorities_map` stays the materialized effective set read by every hot auth path:
//!
//! ```text
//! effective(u) = (union of ACTIVE assigned roles) ∪ direct(u) \ denied(u)
//! ```
//!
//! Every role/user change recomputes the map in the checker's transaction. When the recomputation
//! removes at least one authority, `users.sessions_invalid_before` moves to now so a session with
//! the old permissions is refused on its next request.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::common::{as_record, ExecutionInput, GovExecError, GovExecResult};
use crate::support::write_audit;

/// The outcome of one recomputation.
#[derive(Debug, Clone, Default)]
pub struct MaterializeOutcome {
    pub effective: Vec<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub sessions_invalidated: bool,
}

const ROLE_STATUSES: [&str; 2] = ["ACTIVE", "ARCHIVED"];

fn role_status(payload: &Map<String, Value>, default: &str) -> Result<String, GovExecError> {
    let status = string_field(payload, "status").unwrap_or_else(|| default.to_owned());
    if ROLE_STATUSES.contains(&status.as_str()) {
        Ok(status)
    } else {
        Err(GovExecError::conflict(
            "ROLE_INVALID",
            "'status' must be ACTIVE or ARCHIVED",
        ))
    }
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(database) if database.code().as_deref() == Some("23505"))
}

fn valid_role_slug(slug: &str) -> bool {
    let bytes = slug.as_bytes();
    (2..=64).contains(&bytes.len())
        && bytes
            .first()
            .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && bytes.iter().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(*byte, b'-' | b'_')
        })
}

fn approval_maker_uuid(input: &ExecutionInput<'_>) -> Result<Uuid, GovExecError> {
    Uuid::parse_str(&input.approval.maker_user_id).map_err(|_| {
        GovExecError::new(
            400,
            "APPROVAL_MAKER_MISSING",
            "The approval has no valid maker identity",
        )
    })
}

fn string_list(value: Option<Value>) -> Vec<String> {
    let mut keys: Vec<String> = match value {
        Some(Value::Array(items)) => items
            .into_iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect(),
        Some(Value::Object(map)) => map
            .into_iter()
            .filter(|(_, value)| value.as_bool() == Some(true))
            .map(|(key, _)| key)
            .collect(),
        _ => Vec::new(),
    };
    keys.sort();
    keys.dedup();
    keys
}

/// The role ids currently assigned to a user.
pub async fn assigned_role_ids(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<Uuid>, GovExecError> {
    let rows = sqlx::query(
        "SELECT role_id FROM user_access_roles WHERE user_id = $1::uuid ORDER BY role_id",
    )
    .bind(user_id)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows
        .iter()
        .map(|row| row.get::<Uuid, _>("role_id"))
        .collect())
}

/// Explicit direct grants and deny overrides of a user.
pub async fn direct_and_denied(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<(Vec<String>, Vec<String>), GovExecError> {
    let row =
        sqlx::query("SELECT direct_authorities, denied_authorities FROM users WHERE id = $1::uuid")
            .bind(user_id)
            .fetch_optional(&mut *connection)
            .await?
            .ok_or_else(|| GovExecError::not_found("USER_NOT_FOUND", "The user does not exist"))?;
    Ok((
        string_list(row.try_get("direct_authorities")?),
        string_list(row.try_get("denied_authorities")?),
    ))
}

/// The authorities a set of roles currently grants (`ACTIVE` roles only).
pub async fn authorities_of_roles(
    connection: &mut PgConnection,
    role_ids: &[Uuid],
) -> Result<Vec<String>, GovExecError> {
    if role_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        "SELECT DISTINCT ara.authority_key
           FROM access_role_authorities ara
           JOIN access_roles ar ON ar.id = ara.role_id
          WHERE ar.id = ANY($1::uuid[]) AND ar.status = 'ACTIVE'
          ORDER BY ara.authority_key",
    )
    .bind(role_ids)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows
        .iter()
        .map(|row| row.get::<String, _>("authority_key"))
        .collect())
}

/// The effective authority set of a user, computed from the two layers.
pub async fn effective_authorities(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<String>, GovExecError> {
    let roles = assigned_role_ids(connection, user_id).await?;
    let inherited = authorities_of_roles(connection, &roles).await?;
    let (direct, denied) = direct_and_denied(connection, user_id).await?;
    let mut effective: Vec<String> = inherited
        .into_iter()
        .chain(direct)
        .filter(|key| !denied.iter().any(|deny| deny == key))
        .collect();
    effective.sort();
    effective.dedup();
    Ok(effective)
}

/// Recompute and persist `users.authorities_map`; invalidate sessions when an authority is lost.
pub async fn materialize_user(
    connection: &mut PgConnection,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<MaterializeOutcome, GovExecError> {
    let current: Option<Value> =
        sqlx::query_scalar("SELECT authorities_map FROM users WHERE id = $1::uuid")
            .bind(user_id)
            .fetch_optional(&mut *connection)
            .await?
            .flatten();
    let Some(current) = current else {
        return Err(GovExecError::not_found(
            "USER_NOT_FOUND",
            "The user does not exist",
        ));
    };
    let before = string_list(Some(current));
    let effective = effective_authorities(connection, user_id).await?;
    let added: Vec<String> = effective
        .iter()
        .filter(|key| !before.iter().any(|old| old == *key))
        .cloned()
        .collect();
    let removed: Vec<String> = before
        .iter()
        .filter(|key| !effective.iter().any(|new| new == *key))
        .cloned()
        .collect();
    let invalidate = !removed.is_empty();
    if invalidate {
        sqlx::query(
            "UPDATE users
                SET authorities_map = $2::jsonb,
                    sessions_invalid_before = $3,
                    updated_at = $4
              WHERE id = $1::uuid",
        )
        .bind(user_id)
        .bind(json!(effective))
        .bind(now)
        .bind(now.naive_utc())
        .execute(&mut *connection)
        .await?;
        sqlx::query(
            "UPDATE refresh_token_families SET revoked = TRUE, updated_at = $2
              WHERE user_id = $1::uuid AND revoked = FALSE",
        )
        .bind(user_id)
        .bind(now.naive_utc())
        .execute(&mut *connection)
        .await?;
    } else if effective != before {
        sqlx::query(
            "UPDATE users SET authorities_map = $2::jsonb, updated_at = $3 WHERE id = $1::uuid",
        )
        .bind(user_id)
        .bind(json!(effective))
        .bind(now.naive_utc())
        .execute(&mut *connection)
        .await?;
    }
    Ok(MaterializeOutcome {
        effective,
        added,
        removed,
        sessions_invalidated: invalidate,
    })
}

/// Replace the role assignments of a user.
pub async fn replace_user_roles(
    connection: &mut PgConnection,
    user_id: Uuid,
    role_ids: &[Uuid],
    assigned_by: Option<Uuid>,
    now: DateTime<Utc>,
) -> Result<(), GovExecError> {
    sqlx::query("DELETE FROM user_access_roles WHERE user_id = $1::uuid")
        .bind(user_id)
        .execute(&mut *connection)
        .await?;
    for role_id in role_ids {
        let active: Option<String> = sqlx::query_scalar(
            "SELECT status FROM access_roles WHERE id = $1::uuid AND status = 'ACTIVE'",
        )
        .bind(role_id)
        .fetch_optional(&mut *connection)
        .await?;
        if active.is_none() {
            return Err(GovExecError::conflict(
                "ROLE_NOT_FOUND",
                "An assigned access role does not exist or is archived",
            )
            .with_details(json!({ "roleId": role_id })));
        }
        sqlx::query(
            "INSERT INTO user_access_roles (user_id, role_id, assigned_at, assigned_by)
             VALUES ($1::uuid, $2::uuid, $3, $4)
             ON CONFLICT (user_id, role_id) DO NOTHING",
        )
        .bind(user_id)
        .bind(role_id)
        .bind(now.naive_utc())
        .bind(assigned_by)
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

/// Set the direct grant / deny override lists (they must be disjoint).
pub async fn set_overrides(
    connection: &mut PgConnection,
    user_id: Uuid,
    direct: Option<&[String]>,
    denied: Option<&[String]>,
    now: DateTime<Utc>,
) -> Result<(), GovExecError> {
    let (existing_direct, existing_denied) = direct_and_denied(connection, user_id).await?;
    let next_direct = direct.map_or(existing_direct, <[String]>::to_vec);
    let next_denied = denied.map_or(existing_denied, <[String]>::to_vec);
    if let Some(overlap) = next_direct
        .iter()
        .find(|key| next_denied.iter().any(|deny| deny == *key))
    {
        return Err(GovExecError::conflict(
            "AUTHORITY_GRANT_DENY_OVERLAP",
            "A direct grant and a direct deny cannot name the same authority",
        )
        .with_details(json!({ "authority": overlap })));
    }
    if let Some(unknown) = pg_domain_auth::unknown_admin_authorities(&next_direct)
        .into_iter()
        .chain(pg_domain_auth::unknown_admin_authorities(&next_denied))
        .next()
    {
        return Err(GovExecError::conflict(
            "UNKNOWN_AUTHORITY",
            "The authority is not in the closed admin catalogue",
        )
        .with_details(json!({ "authority": unknown })));
    }
    let mut sorted_direct = next_direct;
    sorted_direct.sort();
    sorted_direct.dedup();
    let mut sorted_denied = next_denied;
    sorted_denied.sort();
    sorted_denied.dedup();
    sqlx::query(
        "UPDATE users
            SET direct_authorities = $2::jsonb, denied_authorities = $3::jsonb, updated_at = $4
          WHERE id = $1::uuid",
    )
    .bind(user_id)
    .bind(json!(sorted_direct))
    .bind(json!(sorted_denied))
    .bind(now.naive_utc())
    .execute(&mut *connection)
    .await?;
    Ok(())
}

fn string_field(payload: &Map<String, Value>, key: &str) -> Option<String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn bool_field(payload: &Map<String, Value>, key: &str) -> Option<bool> {
    payload.get(key).and_then(Value::as_bool)
}

fn authority_list(payload: &Map<String, Value>) -> Result<Option<Vec<String>>, GovExecError> {
    let Some(value) = payload.get("authorities") else {
        return Ok(None);
    };
    let Value::Array(items) = value else {
        return Err(GovExecError::conflict(
            "ROLE_INVALID",
            "'authorities' must be an array of catalogue keys",
        ));
    };
    let mut keys: Vec<String> = items
        .iter()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect();
    if keys.len() != items.len() {
        return Err(GovExecError::conflict(
            "ROLE_INVALID",
            "'authorities' must be an array of catalogue keys",
        ));
    }
    keys.sort();
    keys.dedup();
    if let Some(unknown) = pg_domain_auth::unknown_admin_authorities(&keys)
        .into_iter()
        .next()
    {
        return Err(GovExecError::conflict(
            "UNKNOWN_AUTHORITY",
            "The authority is not in the closed admin catalogue",
        )
        .with_details(json!({ "authority": unknown })));
    }
    Ok(Some(keys))
}

async fn role_authorities(
    connection: &mut PgConnection,
    role_id: Uuid,
) -> Result<Vec<String>, GovExecError> {
    let rows = sqlx::query(
        "SELECT authority_key FROM access_role_authorities
          WHERE role_id = $1::uuid ORDER BY authority_key",
    )
    .bind(role_id)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows
        .iter()
        .map(|row| row.get::<String, _>("authority_key"))
        .collect())
}

async fn role_snapshot(
    connection: &mut PgConnection,
    role_id: Uuid,
) -> Result<Option<Value>, GovExecError> {
    let row = sqlx::query(
        "SELECT id, slug, name, description, governance_track::text AS governance_track,
                default_is_maker, default_is_checker, is_system, status, version
           FROM access_roles WHERE id = $1::uuid",
    )
    .bind(role_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(json!({
        "id": row.try_get::<Uuid, _>("id")?,
        "slug": row.try_get::<String, _>("slug")?,
        "name": row.try_get::<String, _>("name")?,
        "description": row.try_get::<String, _>("description")?,
        "governanceTrack": row.try_get::<Option<String>, _>("governance_track")?,
        "defaultIsMaker": row.try_get::<bool, _>("default_is_maker")?,
        "defaultIsChecker": row.try_get::<bool, _>("default_is_checker")?,
        "isSystem": row.try_get::<bool, _>("is_system")?,
        "status": row.try_get::<String, _>("status")?,
        "version": row.try_get::<i32, _>("version")?,
        "authorities": role_authorities(connection, role_id).await?,
    })))
}

async fn materialize_role_users(
    connection: &mut PgConnection,
    role_id: Uuid,
    now: DateTime<Utc>,
) -> Result<u32, GovExecError> {
    let rows = sqlx::query("SELECT user_id FROM user_access_roles WHERE role_id = $1::uuid")
        .bind(role_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut affected = 0u32;
    for row in &rows {
        let user_id: Uuid = row.try_get("user_id")?;
        materialize_user(connection, user_id, now).await?;
        affected += 1;
    }
    Ok(affected)
}

/// Execute an approved `ACCESS_ROLE` subject.
pub async fn execute(
    connection: &mut PgConnection,
    input: &ExecutionInput<'_>,
    _subject_type: &str,
) -> Result<GovExecResult, GovExecError> {
    let role_id = Uuid::parse_str(&input.approval.subject_id)
        .map_err(|_| GovExecError::conflict("ROLE_INVALID", "The role id is not a UUID"))?;
    let payload = as_record(&input.approval.payload_diff_json);
    let action = string_field(payload, "action").unwrap_or_else(|| "UPDATE".to_owned());
    let before = role_snapshot(connection, role_id).await?;

    match action.as_str() {
        "CREATE" => {
            if before.is_some() {
                return Err(GovExecError::conflict(
                    "ROLE_ALREADY_EXISTS",
                    "The access role already exists",
                ));
            }
            let name = string_field(payload, "name")
                .ok_or_else(|| GovExecError::conflict("ROLE_INVALID", "'name' is required"))?;
            let mut slug = string_field(payload, "slug")
                .unwrap_or_else(|| name.to_ascii_lowercase().replace([' ', '.'], "_"));
            slug = slug
                .chars()
                .filter(|character| {
                    character.is_ascii_lowercase()
                        || character.is_ascii_digit()
                        || matches!(character, '-' | '_')
                })
                .collect();
            if slug.len() < 2 || slug.len() > 64 {
                return Err(GovExecError::conflict(
                    "ROLE_INVALID",
                    "'slug' must be 2-64 characters after normalisation",
                ));
            }
            let status = role_status(payload, "ACTIVE")?;
            let existing: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM access_roles WHERE slug = $1 OR lower(name) = lower($2)",
            )
            .bind(&slug)
            .bind(&name)
            .fetch_optional(&mut *connection)
            .await?;
            if let Some(existing) = existing {
                return Err(GovExecError::conflict(
                    "ROLE_ALREADY_EXISTS",
                    "A role with this name or slug already exists",
                )
                .with_details(json!({ "roleId": existing })));
            }
            let maker_id = approval_maker_uuid(input)?;
            let checker_id = input.checker_uuid()?;
            let authorities = authority_list(payload)?.unwrap_or_default();
            let governance: Option<String> = string_field(payload, "governanceTrack");
            sqlx::query(
                "INSERT INTO access_roles
                     (id, slug, name, description, governance_track, default_is_maker,
                      default_is_checker, is_system, status, version, created_by, updated_by,
                      created_at, updated_at)
                 VALUES ($1::uuid, $2, $3, $4, $5::\"UserRole\", $6, $7, false, $8, 1,
                         $9::uuid, $10::uuid, $11, $11)",
            )
            .bind(role_id)
            .bind(&slug)
            .bind(&name)
            .bind(string_field(payload, "description").unwrap_or_default())
            .bind(governance)
            .bind(bool_field(payload, "defaultIsMaker").unwrap_or(false))
            .bind(bool_field(payload, "defaultIsChecker").unwrap_or(false))
            .bind(&status)
            .bind(maker_id)
            .bind(checker_id)
            .bind(input.now.naive_utc())
            .execute(&mut *connection)
            .await
            .map_err(|error| {
                if is_unique_violation(&error) {
                    GovExecError::conflict(
                        "ROLE_ALREADY_EXISTS",
                        "A role with this name or slug already exists",
                    )
                } else {
                    error.into()
                }
            })?;
            for key in &authorities {
                sqlx::query(
                    "INSERT INTO access_role_authorities (role_id, authority_key, created_at)
                     VALUES ($1::uuid, $2, $3) ON CONFLICT DO NOTHING",
                )
                .bind(role_id)
                .bind(key)
                .bind(input.now.naive_utc())
                .execute(&mut *connection)
                .await?;
            }
            let after = role_snapshot(connection, role_id)
                .await?
                .unwrap_or(Value::Null);
            write_audit(
                connection,
                input,
                "ACCESS_ROLE_CREATED",
                "ACCESS_ROLE",
                &role_id.to_string(),
                Value::Null,
                after,
                Some(input.approval_id()),
            )
            .await?;
            Ok(GovExecResult::executed(role_id.to_string()).with_idempotent(false))
        }
        "UPDATE" => {
            let Some(before) = before else {
                return Err(GovExecError::not_found(
                    "ROLE_NOT_FOUND",
                    "The access role does not exist",
                ));
            };
            let current_version = before.get("version").and_then(Value::as_i64).unwrap_or(1);
            let expected = sqlx::query_scalar::<_, Option<i32>>(
                "SELECT base_version FROM approval_requests WHERE id = $1::uuid",
            )
            .bind(input.approval_id())
            .fetch_optional(&mut *connection)
            .await?
            .flatten();
            if let Some(expected) = expected {
                if i64::from(expected) != current_version {
                    return Err(GovExecError::conflict(
                        "ROLE_VERSION_CONFLICT",
                        "The role changed after this approval was proposed",
                    )
                    .with_details(json!({
                        "baseVersion": expected,
                        "currentVersion": current_version,
                    })));
                }
            }
            if let Some(slug) = string_field(payload, "slug") {
                if before.get("isSystem").and_then(Value::as_bool) == Some(true) {
                    return Err(GovExecError::conflict(
                        "SYSTEM_ROLE_IMMUTABLE",
                        "A system role slug is immutable",
                    ));
                }
                if !valid_role_slug(&slug) {
                    return Err(GovExecError::conflict(
                        "ROLE_INVALID",
                        "'slug' must match ^[a-z0-9][a-z0-9_-]{1,63}$",
                    ));
                }
                let clash: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM access_roles WHERE id <> $1::uuid AND slug = $2",
                )
                .bind(role_id)
                .bind(&slug)
                .fetch_optional(&mut *connection)
                .await?;
                if let Some(clash) = clash {
                    return Err(GovExecError::conflict(
                        "ROLE_ALREADY_EXISTS",
                        "A role with this slug already exists",
                    )
                    .with_details(json!({ "roleId": clash })));
                }
                sqlx::query("UPDATE access_roles SET slug = $2 WHERE id = $1::uuid")
                    .bind(role_id)
                    .bind(&slug)
                    .execute(&mut *connection)
                    .await
                    .map_err(|error| {
                        if is_unique_violation(&error) {
                            GovExecError::conflict(
                                "ROLE_ALREADY_EXISTS",
                                "A role with this slug already exists",
                            )
                        } else {
                            error.into()
                        }
                    })?;
            }
            if let Some(name) = string_field(payload, "name") {
                let clash: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM access_roles WHERE id <> $1::uuid AND lower(name) = lower($2)",
                )
                .bind(role_id)
                .bind(&name)
                .fetch_optional(&mut *connection)
                .await?;
                if let Some(clash) = clash {
                    return Err(GovExecError::conflict(
                        "ROLE_ALREADY_EXISTS",
                        "A role with this name already exists",
                    )
                    .with_details(json!({ "roleId": clash })));
                }
                sqlx::query("UPDATE access_roles SET name = $2 WHERE id = $1::uuid")
                    .bind(role_id)
                    .bind(name)
                    .execute(&mut *connection)
                    .await
                    .map_err(|error| {
                        if is_unique_violation(&error) {
                            GovExecError::conflict(
                                "ROLE_ALREADY_EXISTS",
                                "A role with this name already exists",
                            )
                        } else {
                            error.into()
                        }
                    })?;
            }
            if let Some(description) = payload.get("description").and_then(Value::as_str) {
                sqlx::query("UPDATE access_roles SET description = $2 WHERE id = $1::uuid")
                    .bind(role_id)
                    .bind(description)
                    .execute(&mut *connection)
                    .await?;
            }
            if payload.contains_key("governanceTrack") {
                let track = string_field(payload, "governanceTrack");
                sqlx::query(
                    "UPDATE access_roles SET governance_track = $2::\"UserRole\" WHERE id = $1::uuid",
                )
                .bind(role_id)
                .bind(track)
                .execute(&mut *connection)
                .await?;
            }
            if let Some(value) = bool_field(payload, "defaultIsMaker") {
                sqlx::query("UPDATE access_roles SET default_is_maker = $2 WHERE id = $1::uuid")
                    .bind(role_id)
                    .bind(value)
                    .execute(&mut *connection)
                    .await?;
            }
            if let Some(value) = bool_field(payload, "defaultIsChecker") {
                sqlx::query("UPDATE access_roles SET default_is_checker = $2 WHERE id = $1::uuid")
                    .bind(role_id)
                    .bind(value)
                    .execute(&mut *connection)
                    .await?;
            }
            if let Some(status) = string_field(payload, "status") {
                let status = role_status(payload, &status)?;
                if before.get("isSystem").and_then(Value::as_bool) == Some(true)
                    && status == "ARCHIVED"
                {
                    return Err(GovExecError::conflict(
                        "SYSTEM_ROLE_IMMUTABLE",
                        "A system role cannot be archived",
                    ));
                }
                sqlx::query("UPDATE access_roles SET status = $2 WHERE id = $1::uuid")
                    .bind(role_id)
                    .bind(status)
                    .execute(&mut *connection)
                    .await?;
            }
            if let Some(authorities) = authority_list(payload)? {
                sqlx::query("DELETE FROM access_role_authorities WHERE role_id = $1::uuid")
                    .bind(role_id)
                    .execute(&mut *connection)
                    .await?;
                for key in &authorities {
                    sqlx::query(
                        "INSERT INTO access_role_authorities (role_id, authority_key, created_at)
                         VALUES ($1::uuid, $2, $3) ON CONFLICT DO NOTHING",
                    )
                    .bind(role_id)
                    .bind(key)
                    .bind(input.now.naive_utc())
                    .execute(&mut *connection)
                    .await?;
                }
            }
            sqlx::query(
                "UPDATE access_roles
                    SET version = version + 1, updated_by = $2::uuid, updated_at = $3
                  WHERE id = $1::uuid",
            )
            .bind(role_id)
            .bind(input.checker_uuid()?)
            .bind(input.now.naive_utc())
            .execute(&mut *connection)
            .await?;
            let affected = materialize_role_users(connection, role_id, input.now).await?;
            let after = role_snapshot(connection, role_id)
                .await?
                .unwrap_or(Value::Null);
            write_audit(
                connection,
                input,
                "ACCESS_ROLE_UPDATED",
                "ACCESS_ROLE",
                &role_id.to_string(),
                before,
                json!({ "role": after, "affectedUserCount": affected }),
                Some(input.approval_id()),
            )
            .await?;
            Ok(GovExecResult::executed(role_id.to_string()).with_idempotent(false))
        }
        "ARCHIVE" | "UNARCHIVE" => {
            let Some(before) = before else {
                return Err(GovExecError::not_found(
                    "ROLE_NOT_FOUND",
                    "The access role does not exist",
                ));
            };
            if before.get("isSystem").and_then(Value::as_bool) == Some(true) {
                return Err(GovExecError::conflict(
                    "SYSTEM_ROLE_IMMUTABLE",
                    "A system role cannot be archived",
                ));
            }
            let status = if action == "ARCHIVE" {
                "ARCHIVED"
            } else {
                "ACTIVE"
            };
            sqlx::query(
                "UPDATE access_roles SET status = $2, version = version + 1,
                                        updated_by = $3::uuid, updated_at = $4
                  WHERE id = $1::uuid",
            )
            .bind(role_id)
            .bind(status)
            .bind(input.checker_uuid()?)
            .bind(input.now.naive_utc())
            .execute(&mut *connection)
            .await?;
            let affected = materialize_role_users(connection, role_id, input.now).await?;
            write_audit(
                connection,
                input,
                "ACCESS_ROLE_STATUS_CHANGED",
                "ACCESS_ROLE",
                &role_id.to_string(),
                before,
                json!({
                    "roleId": role_id,
                    "status": status,
                    "affectedUserCount": affected,
                }),
                Some(input.approval_id()),
            )
            .await?;
            Ok(GovExecResult::executed(role_id.to_string()).with_idempotent(false))
        }
        "DELETE" => {
            let Some(before) = before else {
                return Ok(GovExecResult::executed(role_id.to_string()).with_idempotent(true));
            };
            if before.get("isSystem").and_then(Value::as_bool) == Some(true) {
                return Err(GovExecError::conflict(
                    "SYSTEM_ROLE_IMMUTABLE",
                    "A system role cannot be deleted",
                ));
            }
            let assigned: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM user_access_roles WHERE role_id = $1::uuid",
            )
            .bind(role_id)
            .fetch_one(&mut *connection)
            .await?;
            if assigned > 0 {
                return Err(GovExecError::conflict(
                    "ROLE_IN_USE",
                    "The role is assigned to at least one user; archive it instead",
                )
                .with_details(json!({ "assignedUsers": assigned })));
            }
            sqlx::query("DELETE FROM access_roles WHERE id = $1::uuid")
                .bind(role_id)
                .execute(&mut *connection)
                .await?;
            write_audit(
                connection,
                input,
                "ACCESS_ROLE_DELETED",
                "ACCESS_ROLE",
                &role_id.to_string(),
                before,
                Value::Null,
                Some(input.approval_id()),
            )
            .await?;
            Ok(GovExecResult::executed(role_id.to_string()).with_idempotent(false))
        }
        other => Err(GovExecError::conflict(
            "ROLE_ACTION_INVALID",
            format!("Unknown access-role action '{other}'"),
        )),
    }
}

/// Load the role/override summary used by the staff user projection.
pub async fn user_role_summary(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<(Vec<Value>, Vec<String>, Vec<String>), GovExecError> {
    let rows = sqlx::query(
        "SELECT ar.id, ar.slug, ar.name, ar.is_system, ar.status, ar.version,
                count(ara.authority_key) AS authority_count
           FROM user_access_roles uar
           JOIN access_roles ar ON ar.id = uar.role_id
           LEFT JOIN access_role_authorities ara ON ara.role_id = ar.id
          WHERE uar.user_id = $1::uuid
          GROUP BY ar.id, ar.slug, ar.name, ar.is_system, ar.status, ar.version
          ORDER BY ar.is_system DESC, lower(ar.name)",
    )
    .bind(user_id)
    .fetch_all(&mut *connection)
    .await?;
    let roles = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "slug": row.get::<String, _>("slug"),
                "name": row.get::<String, _>("name"),
                "isSystem": row.get::<bool, _>("is_system"),
                "status": row.get::<String, _>("status"),
                "version": row.get::<i32, _>("version"),
                "authorityCount": row.get::<i64, _>("authority_count"),
            })
        })
        .collect();
    let (direct, denied) = direct_and_denied(connection, user_id).await?;
    Ok((roles, direct, denied))
}

/// The per-user access projection used by the staff directory. One value per user, computed from
/// three set-based queries regardless of page size (the per-user helpers below stay for the
/// single-user paths).
#[derive(Debug, Clone, Default)]
pub struct UserAccessEnrichment {
    pub roles: Vec<Value>,
    pub role_ids: Vec<Uuid>,
    pub direct: Vec<String>,
    pub denied: Vec<String>,
    pub provenance: Map<String, Value>,
}

/// Batch counterpart of [`user_role_summary`] + [`authority_provenance`].
pub async fn enrich_users(
    connection: &mut PgConnection,
    user_ids: &[Uuid],
) -> Result<HashMap<Uuid, UserAccessEnrichment>, GovExecError> {
    let mut out: HashMap<Uuid, UserAccessEnrichment> = HashMap::new();
    if user_ids.is_empty() {
        return Ok(out);
    }
    for id in user_ids {
        out.insert(*id, UserAccessEnrichment::default());
    }
    let role_rows = sqlx::query(
        "SELECT uar.user_id, ar.id, ar.slug, ar.name, ar.is_system, ar.status, ar.version,
                count(ara.authority_key) AS authority_count
           FROM user_access_roles uar
           JOIN access_roles ar ON ar.id = uar.role_id
           LEFT JOIN access_role_authorities ara ON ara.role_id = ar.id
          WHERE uar.user_id = ANY($1::uuid[])
          GROUP BY uar.user_id, ar.id, ar.slug, ar.name, ar.is_system, ar.status, ar.version
          ORDER BY uar.user_id, ar.is_system DESC, lower(ar.name)",
    )
    .bind(user_ids)
    .fetch_all(&mut *connection)
    .await?;
    for row in &role_rows {
        let user_id: Uuid = row.get("user_id");
        let role_id: Uuid = row.get("id");
        let Some(entry) = out.get_mut(&user_id) else {
            continue;
        };
        entry.role_ids.push(role_id);
        entry.roles.push(json!({
            "id": role_id,
            "slug": row.get::<String, _>("slug"),
            "name": row.get::<String, _>("name"),
            "isSystem": row.get::<bool, _>("is_system"),
            "status": row.get::<String, _>("status"),
            "version": row.get::<i32, _>("version"),
            "authorityCount": row.get::<i64, _>("authority_count"),
        }));
    }
    for entry in out.values_mut() {
        entry.role_ids.sort_unstable();
    }
    let direct_rows = sqlx::query(
        "SELECT id, direct_authorities, denied_authorities FROM users WHERE id = ANY($1::uuid[])",
    )
    .bind(user_ids)
    .fetch_all(&mut *connection)
    .await?;
    for row in &direct_rows {
        let user_id: Uuid = row.get("id");
        let Some(entry) = out.get_mut(&user_id) else {
            continue;
        };
        entry.direct = string_list(Some(row.try_get("direct_authorities")?));
        entry.denied = string_list(Some(row.try_get("denied_authorities")?));
    }
    let authority_rows = sqlx::query(
        "SELECT uar.user_id, ara.authority_key, ar.name
           FROM user_access_roles uar
           JOIN access_roles ar ON ar.id = uar.role_id
           JOIN access_role_authorities ara ON ara.role_id = ar.id
          WHERE uar.user_id = ANY($1::uuid[]) AND ar.status = 'ACTIVE'
          ORDER BY uar.user_id, ar.name",
    )
    .bind(user_ids)
    .fetch_all(&mut *connection)
    .await?;
    for row in &authority_rows {
        let user_id: Uuid = row.get("user_id");
        let Some(entry) = out.get_mut(&user_id) else {
            continue;
        };
        let key: String = row.get("authority_key");
        let role_name: String = row.get("name");
        let slot = entry
            .provenance
            .entry(key)
            .or_insert_with(|| json!({ "state": "INHERITED", "roles": [] }));
        if let Some(list) = slot.get_mut("roles").and_then(Value::as_array_mut) {
            list.push(Value::String(role_name));
        }
    }
    for entry in out.values_mut() {
        let direct = entry.direct.clone();
        for key in &direct {
            let roles_for = entry
                .provenance
                .get(key)
                .and_then(|value| value.get("roles"))
                .cloned()
                .unwrap_or_else(|| json!([]));
            entry.provenance.insert(
                key.clone(),
                json!({ "state": "DIRECT_GRANT", "roles": roles_for }),
            );
        }
        let denied = entry.denied.clone();
        for key in &denied {
            let roles_for = entry
                .provenance
                .get(key)
                .and_then(|value| value.get("roles"))
                .cloned()
                .unwrap_or_else(|| json!([]));
            entry.provenance.insert(
                key.clone(),
                json!({ "state": "DIRECT_DENY", "roles": roles_for }),
            );
        }
    }
    Ok(out)
}

/// The `authorityProvenance` map for a staff user projection.
pub async fn authority_provenance(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<(Vec<Value>, Map<String, Value>, Vec<String>), GovExecError> {
    let (roles, direct, denied) = user_role_summary(connection, user_id).await?;
    let role_ids = assigned_role_ids(connection, user_id).await?;
    let rows = sqlx::query(
        "SELECT ara.authority_key, ar.name
           FROM access_role_authorities ara
           JOIN access_roles ar ON ar.id = ara.role_id
          WHERE ar.id = ANY($1::uuid[]) AND ar.status = 'ACTIVE'
          ORDER BY ar.name",
    )
    .bind(&role_ids)
    .fetch_all(&mut *connection)
    .await?;
    let mut provenance: Map<String, Value> = Map::new();
    for row in &rows {
        let key: String = row.get("authority_key");
        let role_name: String = row.get("name");
        let entry = provenance
            .entry(key)
            .or_insert_with(|| json!({ "state": "INHERITED", "roles": [] }));
        if let Some(list) = entry.get_mut("roles").and_then(Value::as_array_mut) {
            list.push(Value::String(role_name));
        }
    }
    for key in &direct {
        let roles_for = provenance
            .get(key)
            .and_then(|entry| entry.get("roles"))
            .cloned()
            .unwrap_or_else(|| json!([]));
        provenance.insert(
            key.clone(),
            json!({ "state": "DIRECT_GRANT", "roles": roles_for }),
        );
    }
    for key in &denied {
        let roles_for = provenance
            .get(key)
            .and_then(|entry| entry.get("roles"))
            .cloned()
            .unwrap_or_else(|| json!([]));
        provenance.insert(
            key.clone(),
            json!({ "state": "DIRECT_DENY", "roles": roles_for }),
        );
    }
    Ok((roles, provenance, denied))
}
