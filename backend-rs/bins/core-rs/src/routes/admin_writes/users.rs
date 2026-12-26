//! Admin authentication and staff-user writes (P7-T06).
//!
//! Source of truth: `core-back/api/internal/admin.ts:870-1199` (auth), `:1888-2213` (staff users)
//! and the helpers `lib/auth/*`, `lib/staffInvitation.ts`, `lib/communication/*`.
//!
//! | Route | TS origin |
//! | :--- | :--- |
//! | `POST /internal/admin/auth/login` | `admin.ts:907` |
//! | `POST /internal/admin/auth/mfa` | `admin.ts:965` |
//! | `POST /internal/admin/auth/mfa/resend` | `admin.ts:1008` |
//! | `POST /internal/admin/auth/password/forgot` | `admin.ts:1069` |
//! | `POST /internal/admin/auth/password/reset` | `admin.ts:1075` |
//! | `POST /internal/admin/auth/logout` | `admin.ts:1196` |
//! | `POST /internal/admin/auth/accept-invitation` | `admin.ts:1126` |
//! | `POST /internal/admin/users` | `admin.ts:1919` |
//! | `POST /internal/admin/users/:id/invite` | `admin.ts:2009` |
//! | `PATCH /internal/admin/users` | `admin.ts:2081` |
//! | `PATCH /internal/admin/users/:id` | `admin.ts:2148` |
//!
//! The seven auth routes sit before `router.use(requireAuthentication)` (`admin.ts:1190`) and are
//! public at the core: the admin edge enforces mTLS/LAN access and the route policy records
//! `Authn::None`. Logout and every `/users` route need a staff session.
//!
//! Staff users are invited, never created with a credential: the maker proposes the user, the
//! invitee chooses their own password and optional phone, and activation stays a maker-checker
//! approval that is refused until the invitation is accepted. Authority/role/maker-checker/activation
//! changes go through `approval_requests`; only restrictive changes (suspend, disable, back to
//! invited) apply directly. Nobody changes their own record, and a maker can never hand out an
//! authority they do not hold.
//!
//! Path ids are not UUID-validated by zod (`z.string().min(1).max(64)`, `admin.ts:597`), so the TS
//! handlers reach Prisma with a malformed id and answer `500 SERVER_ERROR`. This module follows the
//! P4 convention recorded in historical compatibility notes and answers `404 USER_NOT_FOUND` instead.

#![forbid(unsafe_code)]

use chrono::{Duration, Utc};
use ntex::web::types::Payload;
use ntex::web::{HttpRequest, HttpResponse};
use pg_domain_auth::mfa::MfaPurpose;
use pg_domain_auth::Principal;
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::{
    ApiError, Authn, BodyRule, Channel as HttpChannel, Policy, RateClass as HttpRateClass,
};
use pg_redis::auth_state::ThrottlePolicy;
use serde_json::{json, Map, Value};
use sqlx::Row;
use uuid::Uuid;

use crate::http;
use crate::routes::common::json_response;
use crate::routes::merchant::auth_writes::{
    actor_for_user, assert_login_allowed, assert_mfa_allowed, assert_scope_not_throttled,
    audit_standalone, authorities_from_map, find_login_user, has_real_email, hash_password,
    is_email, is_invite_id, iso_naive, issue_admin_session, issue_login_challenge,
    issue_staff_invitation, load_user_by_id, mark_email_verified, normalize_email, optional_bool,
    optional_string, parse_email_only, parse_login, parse_mfa_resend, parse_mfa_verify,
    parse_password_reset, read_body, record_login_failure, record_login_success,
    record_mfa_failure, record_scope_failure, reject_unknown, request_password_reset,
    required_string, reset_password_with_code, status_is_merchant, string_array, string_len,
    verify_mfa_challenge, verify_password_or_dummy, AuthChannel, AuthUser, Issues,
};
use crate::routes::write_support::{create_approval_on, write_audit_on};
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

/// `STAFF_ROLES` (`admin.ts:1888`), in schema order.
const STAFF_ROLES: [&str; 7] = [
    "GATEWAY_ADMIN",
    "SECURITY_ADMIN",
    "FINANCE",
    "OPERATOR",
    "COMPLIANCE",
    "MLRO",
    "SUPPORT",
];

/// `STAFF_INVITE_IP_POLICY` (`admin.ts:1120`).
const STAFF_INVITE_IP_POLICY: ThrottlePolicy = ThrottlePolicy::new(10, 15 * 60_000, 15 * 60_000);

const USER_STATUSES: [&str; 4] = ["INVITED", "ACTIVE", "SUSPENDED", "DISABLED"];

const USER_CREATE_CHECKLIST: [&str; 4] = [
    "EMAIL_VERIFIED",
    "ROLE_SCOPE_CONFIRMED",
    "AUTHORITIES_REVIEWED",
    "MFA_REQUIREMENT_CONFIRMED",
];

const USER_PATCH_CHECKLIST: [&str; 4] = [
    "SELECTION_REVIEWED",
    "STATUS_IMPACT_REVIEWED",
    "NOTIFICATION_PLANNED",
    "AUTHORITY_CONFIRMED",
];

const USER_INVITE_CHECKLIST: [&str; 3] = [
    "IDENTITY_VERIFIED",
    "INVITATION_EXPIRY_REVIEWED",
    "DELIVERY_CHANNEL_CONFIRMED",
];

/* ------------------------------------------------------------------ routes */

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        mounted(
            "POST",
            "/internal/admin/auth/login",
            Authn::None,
            PrincipalGuard::None,
            HttpRateClass::Auth,
            None,
            "core-back/api/internal/admin.ts:907",
            login_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/auth/mfa",
            Authn::None,
            PrincipalGuard::None,
            HttpRateClass::Auth,
            None,
            "core-back/api/internal/admin.ts:965",
            mfa_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/auth/mfa/resend",
            Authn::None,
            PrincipalGuard::None,
            HttpRateClass::Auth,
            None,
            "core-back/api/internal/admin.ts:1008",
            mfa_resend_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/auth/password/forgot",
            Authn::None,
            PrincipalGuard::None,
            HttpRateClass::Auth,
            None,
            "core-back/api/internal/admin.ts:1069",
            password_forgot_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/auth/password/reset",
            Authn::None,
            PrincipalGuard::None,
            HttpRateClass::Auth,
            None,
            "core-back/api/internal/admin.ts:1075",
            password_reset_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/auth/logout",
            Authn::Session,
            PrincipalGuard::Staff,
            HttpRateClass::Auth,
            None,
            "core-back/api/internal/admin.ts:1196",
            logout_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/auth/change-password",
            Authn::Session,
            PrincipalGuard::Staff,
            HttpRateClass::Auth,
            None,
            "core-back/api/internal/admin.ts:1199",
            change_password_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/auth/accept-invitation",
            Authn::None,
            PrincipalGuard::None,
            HttpRateClass::Auth,
            None,
            "core-back/api/internal/admin.ts:1126",
            accept_invitation_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/users",
            Authn::Session,
            PrincipalGuard::Staff,
            HttpRateClass::Default,
            Some(&["user:write", "security:write"]),
            "core-back/api/internal/admin.ts:1919",
            create_user_handler,
        ),
        mounted(
            "POST",
            "/internal/admin/users/:id/invite",
            Authn::Session,
            PrincipalGuard::Staff,
            HttpRateClass::Default,
            Some(&["user:write", "security:write"]),
            "core-back/api/internal/admin.ts:2009",
            invite_user_handler,
        ),
        mounted(
            "PATCH",
            "/internal/admin/users",
            Authn::Session,
            PrincipalGuard::Staff,
            HttpRateClass::Default,
            Some(&["user:write", "security:write", "role:assign"]),
            "core-back/api/internal/admin.ts:2081",
            patch_user_handler,
        ),
        mounted(
            "PATCH",
            "/internal/admin/users/:id",
            Authn::Session,
            PrincipalGuard::Staff,
            HttpRateClass::Default,
            Some(&["user:write", "security:write", "role:assign"]),
            "core-back/api/internal/admin.ts:2148",
            patch_user_by_id_handler,
        ),
    ]
}

#[allow(clippy::too_many_arguments)]
fn mounted(
    method: &str,
    path: &str,
    authn: Authn,
    guard: PrincipalGuard,
    rate_class: HttpRateClass,
    authorities: Option<&[&str]>,
    origin: &str,
    handler: CustomHandler,
) -> MountedRoute {
    let mut policy = Policy::new(method, path, HttpChannel::Admin, authn, origin)
        .rate_class(rate_class)
        .body(BodyRule::Json {
            limit: MAX_JSON_BODY_BYTES_DEFAULT,
        });
    if let Some(authorities) = authorities {
        policy = policy.authorities(authorities);
    }
    if path.ends_with("/invite") {
        // The admin edge marks the re-invitation route with the maker-checker guard; the core
        // route itself only writes the audit + notification (the approval lives on the user PATCH).
        policy = policy.maker_checker("USER");
    }
    MountedRoute {
        policy,
        handler: Handler::Custom(handler),
        guard,
    }
}

/* ------------------------------------------------------------------- users */

/// `actorFromRequest` (`lib/.../makerCheckerGuard.ts:13-26`).
fn approval_actor(principal: &Principal) -> Result<(Uuid, String), ApiError> {
    let user_id = principal.user_id.as_deref().ok_or_else(|| {
        ApiError::new(
            403,
            "APPROVAL_PRINCIPAL_REQUIRED",
            "A human user principal is required for maker-checker operations",
        )
    })?;
    if principal.role.as_deref() == Some("SYSTEM_AUTOMATION") {
        return Err(ApiError::new(
            403,
            "AUTOMATION_CANNOT_ACT_AS_CHECKER",
            "System automation can never act as a checker",
        ));
    }
    let id = Uuid::parse_str(user_id).map_err(|_| {
        ApiError::new(
            403,
            "APPROVAL_PRINCIPAL_REQUIRED",
            "A human user principal is required for maker-checker operations",
        )
    })?;
    Ok((
        id,
        principal
            .role
            .clone()
            .unwrap_or_else(|| "SUPPORT".to_owned()),
    ))
}

/// `assertGrantableStaffRole`: only a security administrator can grant a role neither held by the
/// creator nor one of the unprivileged roles.
fn assert_grantable_staff_role(
    creator_role: Option<&str>,
    requested: &str,
) -> Result<(), ApiError> {
    if creator_role == Some("SECURITY_ADMIN") || creator_role == Some(requested) {
        return Ok(());
    }
    if requested == "SUPPORT" || requested == "OPERATOR" {
        return Ok(());
    }
    Err(ApiError::new(
        403,
        "ROLE_ESCALATION_FORBIDDEN",
        "Only a security administrator can grant this staff role",
    )
    .with_details(json!({ "role": requested })))
}

/// `assertGrantableAuthorities`: nobody grants an authority they do not hold; `*` needs `*`.
fn assert_grantable_authorities(held: &[String], requested: &[String]) -> Result<(), ApiError> {
    let holds_wildcard = held.iter().any(|authority| authority == "*");
    let excess: Vec<&String> = requested
        .iter()
        .filter(|authority| {
            if authority.as_str() == "*" {
                !holds_wildcard
            } else {
                !holds_wildcard && !held.iter().any(|entry| entry == *authority)
            }
        })
        .collect();
    if excess.is_empty() {
        return Ok(());
    }
    Err(ApiError::new(
        403,
        "AUTHORITY_ESCALATION_FORBIDDEN",
        "You cannot grant authorities you do not hold",
    )
    .with_details(json!({ "authorities": excess })))
}

/// `requiresUserApproval` plus the security controls added to the console: disabling MFA is a
/// loosening change and always needs a different checker. Enabling MFA is a strengthening change
/// and applies immediately (still audited).
fn requires_user_approval(
    authorities_map: bool,
    rbac: bool,
    role: bool,
    is_maker: bool,
    is_checker: bool,
    status_active: bool,
    mfa_disabled: bool,
) -> bool {
    authorities_map || rbac || role || is_maker || is_checker || status_active || mfa_disabled
}

/// `assertStaffInvitationCompleted`: activation needs a password and a deliverable e-mail.
fn assert_staff_invitation_completed(user: &AuthUser) -> Result<(), ApiError> {
    let has_password = user
        .password_hash
        .as_deref()
        .is_some_and(|value| !value.is_empty());
    if !has_password || (user.mfa_required && !has_real_email(Some(&user.email))) {
        return Err(ApiError::new(
            409,
            "USER_INVITATION_PENDING",
            "The invitee has not accepted the invitation yet (no password or deliverable e-mail set by the user)",
        ));
    }
    Ok(())
}

/// A PATCH that proposes the state the user already has is not an approval request. This is the
/// common duplicate-activation case: an earlier checker already activated the account, or a second
/// maker clicks **Request activation** after the first request was submitted.
fn user_patch_changes_anything(user: &AuthUser, body: &UserPatchBody) -> bool {
    if has_rbac_fields(
        &body.role_ids,
        &body.direct_authorities,
        &body.denied_authorities,
    ) {
        return true;
    }
    if let Some(role) = &body.role {
        if role != &user.role {
            return true;
        }
    }
    if let Some(status) = &body.status {
        if status != &user.status {
            return true;
        }
    }
    if body
        .mfa_required
        .is_some_and(|value| value != user.mfa_required)
    {
        return true;
    }
    if body.is_maker.is_some_and(|value| value != user.is_maker) {
        return true;
    }
    if body
        .is_checker
        .is_some_and(|value| value != user.is_checker)
    {
        return true;
    }
    if let Some(requested) = &body.authorities_map {
        let mut requested = requested.clone();
        requested.sort();
        requested.dedup();
        let mut current = user
            .authorities_map
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default();
        current.sort();
        current.dedup();
        if requested != current {
            return true;
        }
    }
    false
}

/// Only one open approval may exist per staff account. Without this guard, two security
/// administrators (or the same administrator twice) each create an activation request for the same
/// invitee, and the queue shows several identical pending rows. The user row lock serialises
/// concurrent makers, so the second request loses even when both read the queue at the same time.
async fn create_user_approval_once(
    state: &AppState,
    user_id: Uuid,
    actor_id: Uuid,
    payload_diff_json: Value,
    maker_reason: Option<&str>,
    base_version: Option<i32>,
    expires_at: chrono::DateTime<Utc>,
) -> Result<Uuid, ApiError> {
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    sqlx::query("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM approval_requests
          WHERE subject_type = 'USER' AND subject_id = $1
            AND state IN ('PENDING_REVIEW', 'DRAFT', 'APPROVED')
          ORDER BY created_at DESC, id DESC
          LIMIT 1",
    )
    .bind(user_id.to_string())
    .fetch_optional(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    if let Some(existing) = existing {
        return Err(ApiError::new(
            409,
            "APPROVAL_ALREADY_PENDING",
            "This staff account already has a pending approval request",
        )
        .with_details(json!({ "approvalRequestId": existing })));
    }
    let approval_id = create_approval_on(
        &mut tx,
        actor_id,
        "USER",
        &user_id.to_string(),
        payload_diff_json,
        maker_reason,
        "STANDARD",
        base_version,
        Some(expires_at),
        "PENDING_REVIEW",
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(approval_id)
}

/// `loadManagedStaffUser`: a staff-only target that is not the caller.
async fn load_managed_staff_user(
    state: &AppState,
    principal: &Principal,
    raw_id: &str,
) -> Result<AuthUser, ApiError> {
    let id = Uuid::parse_str(raw_id)
        .map_err(|_| ApiError::new(404, "USER_NOT_FOUND", "The user does not exist"))?;
    let user = load_user_by_id(&state.pools.main, id)
        .await?
        .ok_or_else(|| ApiError::new(404, "USER_NOT_FOUND", "The user does not exist"))?;
    if user.merchant_id.is_some() || status_is_merchant(&user.role) {
        return Err(ApiError::new(
            404,
            "USER_NOT_FOUND",
            "The user does not exist",
        ));
    }
    if principal
        .user_id
        .as_deref()
        .and_then(|value| Uuid::parse_str(value).ok())
        == Some(user.id)
    {
        return Err(ApiError::new(
            403,
            "SELF_MODIFICATION_FORBIDDEN",
            "You cannot change your own account",
        ));
    }
    Ok(user)
}

/* ------------------------------------------------------------- body parsers */

fn enum_array(
    map: &Map<String, Value>,
    name: &str,
    options: &[&str],
    max_items: usize,
    issues: &mut Issues,
) -> Option<Vec<String>> {
    let value = map.get(name)?;
    let Value::Array(items) = value else {
        issues.at(
            &[name],
            "invalid_type",
            "Invalid input: expected array, received unknown",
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
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        match item {
            Value::String(text) if options.contains(&text.as_str()) => out.push(text.clone()),
            _ => {
                issues.at(
                    &[name, &index.to_string()],
                    "invalid_value",
                    format!(
                        "Invalid option: expected one of {}",
                        options
                            .iter()
                            .map(|option| format!("\"{option}\""))
                            .collect::<Vec<_>>()
                            .join("|")
                    ),
                );
            }
        }
    }
    Some(out)
}

#[derive(Debug, Clone)]
struct UserCreateBody {
    email: String,
    role: String,
    authorities_map: Vec<String>,
    role_ids: Vec<String>,
    direct_authorities: Vec<String>,
    denied_authorities: Vec<String>,
    is_maker: bool,
    is_checker: bool,
    checklist: Vec<String>,
    /// Display name and UI locale of the invitee. `users` has no profile columns yet, so both
    /// are validated and recorded on the `INTERNAL_USER_INVITED` audit row only.
    full_name: Option<String>,
    locale: Option<String>,
}

/// `locale`: the two UI locales the admin console ships.
const USER_LOCALES: [&str; 2] = ["ar", "en"];

fn optional_locale(map: &Map<String, Value>, issues: &mut Issues) -> Option<String> {
    match map.get("locale") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if USER_LOCALES.contains(&value.as_str()) => Some(value.clone()),
        _ => {
            issues.at(
                &["locale"],
                "invalid_value",
                "Invalid option: expected one of \"ar\"|\"en\"",
            );
            None
        }
    }
}

/// `baseVersion`: a positive 32-bit integer (the `version` the admin user projection returns).
fn optional_base_version(map: &Map<String, Value>, issues: &mut Issues) -> Option<i32> {
    match map.get("baseVersion") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => match number.as_i64().and_then(|v| i32::try_from(v).ok()) {
            Some(value) if value >= 1 => Some(value),
            _ => {
                issues.at(
                    &["baseVersion"],
                    "too_small",
                    "baseVersion must be a positive integer",
                );
                None
            }
        },
        Some(_) => {
            issues.at(
                &["baseVersion"],
                "invalid_type",
                "Invalid input: expected number",
            );
            None
        }
    }
}

/// True when the request carries any access-role or direct override field.
fn has_rbac_fields(
    role_ids: &Option<Vec<String>>,
    direct: &Option<Vec<String>>,
    denied: &Option<Vec<String>>,
) -> bool {
    role_ids.is_some() || direct.is_some() || denied.is_some()
}

/// The authorities a proposed role set would grant, for the anti-escalation check.
async fn role_set_authorities(
    state: &AppState,
    role_ids: &[String],
) -> Result<Vec<String>, ApiError> {
    let parsed = parse_role_ids(role_ids)?;
    role_authorities_for_ids(state, &parsed).await
}

fn parse_role_ids(role_ids: &[String]) -> Result<Vec<Uuid>, ApiError> {
    let mut parsed = Vec::with_capacity(role_ids.len());
    for role_id in role_ids {
        parsed.push(Uuid::parse_str(role_id).map_err(|_| {
            ApiError::new(400, "INVALID_BODY", "Every role id must be a UUID")
                .with_details(json!([{ "path": ["roleIds"], "code": "invalid_format",
                                      "message": "Invalid UUID" }]))
        })?);
    }
    Ok(parsed)
}

async fn role_authorities_for_ids(
    state: &AppState,
    role_ids: &[Uuid],
) -> Result<Vec<String>, ApiError> {
    if role_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        "SELECT DISTINCT ara.authority_key
           FROM access_role_authorities ara
           JOIN access_roles ar ON ar.id = ara.role_id
          WHERE ar.id = ANY($1::uuid[]) AND ar.status = 'ACTIVE'",
    )
    .bind(role_ids)
    .fetch_all(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    rows.iter()
        .map(|row| row.try_get::<String, _>("authority_key"))
        .collect::<Result<Vec<_>, _>>()
        .map_err(crate::routes::common::database_error)
}

async fn role_names_for_ids(state: &AppState, role_ids: &[Uuid]) -> Result<Vec<Value>, ApiError> {
    if role_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        "SELECT id, name, slug, status FROM access_roles
          WHERE id = ANY($1::uuid[]) ORDER BY lower(name)",
    )
    .bind(role_ids)
    .fetch_all(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    let mut roles = Vec::with_capacity(rows.len());
    for row in &rows {
        roles.push(json!({
            "id": row.try_get::<Uuid, _>("id").map_err(crate::routes::common::database_error)?,
            "name": row.try_get::<String, _>("name").map_err(crate::routes::common::database_error)?,
            "slug": row.try_get::<String, _>("slug").map_err(crate::routes::common::database_error)?,
            "status": row.try_get::<String, _>("status").map_err(crate::routes::common::database_error)?,
        }));
    }
    Ok(roles)
}

/// Attach the exact before/after access-role and effective-authority sets to a USER approval so
/// an approvals checker sees a truthful diff instead of a raw JSON payload.
async fn user_approval_payload(
    state: &AppState,
    user: &AuthUser,
    body: &UserPatchBody,
) -> Result<Value, ApiError> {
    let mut payload = body.payload.clone();
    if !has_rbac_fields(
        &body.role_ids,
        &body.direct_authorities,
        &body.denied_authorities,
    ) {
        return Ok(Value::Object(payload));
    }
    let mut connection = state
        .pools
        .main
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    let current_roles = pg_gov_exec::access_roles::assigned_role_ids(&mut connection, user.id)
        .await
        .map_err(gov_error)?;
    let (current_direct, current_denied) =
        pg_gov_exec::access_roles::direct_and_denied(&mut connection, user.id)
            .await
            .map_err(gov_error)?;
    drop(connection);
    let after_roles = match &body.role_ids {
        Some(ids) => parse_role_ids(ids)?,
        None => current_roles.clone(),
    };
    let after_direct = body.direct_authorities.clone().unwrap_or(current_direct);
    let after_denied = body.denied_authorities.clone().unwrap_or(current_denied);
    let grants = role_authorities_for_ids(state, &after_roles).await?;
    let mut after_effective: Vec<String> = grants
        .into_iter()
        .chain(after_direct.iter().cloned())
        .filter(|key| !after_denied.iter().any(|denied| denied == key))
        .collect();
    after_effective.sort();
    after_effective.dedup();
    payload.insert(
        "rolesBefore".to_owned(),
        Value::Array(role_names_for_ids(state, &current_roles).await?),
    );
    payload.insert(
        "rolesAfter".to_owned(),
        Value::Array(role_names_for_ids(state, &after_roles).await?),
    );
    payload.insert(
        "effectiveAuthoritiesBefore".to_owned(),
        json!(authorities_from_map(&user.authorities_map)),
    );
    let after_sod = pg_domain_auth::sod_warnings(&after_effective);
    payload.insert(
        "effectiveAuthoritiesAfter".to_owned(),
        json!(after_effective),
    );
    payload.insert(
        "sodWarnings".to_owned(),
        serde_json::Value::Array(after_sod),
    );
    Ok(Value::Object(payload))
}

/// Current role ids, role-derived authorities, direct grants and denies for a staff user.
async fn current_access_layers(
    state: &AppState,
    user_id: Uuid,
) -> Result<(Vec<Uuid>, Vec<String>, Vec<String>, Vec<String>), ApiError> {
    let mut connection = state
        .pools
        .main
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    let roles = pg_gov_exec::access_roles::assigned_role_ids(&mut connection, user_id)
        .await
        .map_err(gov_error)?;
    let (direct, denied) = pg_gov_exec::access_roles::direct_and_denied(&mut connection, user_id)
        .await
        .map_err(gov_error)?;
    drop(connection);
    let grants = role_authorities_for_ids(state, &roles).await?;
    Ok((roles, grants, direct, denied))
}

fn sorted_unique(mut keys: Vec<String>) -> Vec<String> {
    keys.sort();
    keys.dedup();
    keys
}

/// Anti-escalation compares the **requested effective set** with the current effective set and
/// requires the maker to hold only the authorities this change adds. Keeping existing high-impact
/// grants that the maker does not personally hold is not escalation; removing them is allowed.
async fn assert_user_access_not_escalated(
    state: &AppState,
    principal: &Principal,
    user: &AuthUser,
    body: &UserPatchBody,
) -> Result<(), ApiError> {
    let current_effective = sorted_unique(authorities_from_map(&user.authorities_map));
    let requested_effective: Vec<String> = if has_rbac_fields(
        &body.role_ids,
        &body.direct_authorities,
        &body.denied_authorities,
    ) {
        let (current_roles, _current_grants, current_direct, current_denied) =
            current_access_layers(state, user.id).await?;
        let requested_roles = match &body.role_ids {
            Some(ids) => parse_role_ids(ids)?,
            None => current_roles,
        };
        if body.role_ids.is_some() {
            let active: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM access_roles
                  WHERE id = ANY($1::uuid[]) AND status = 'ACTIVE'",
            )
            .bind(&requested_roles)
            .fetch_one(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
            if active as usize != requested_roles.len() {
                return Err(ApiError::new(
                    409,
                    "ROLE_NOT_FOUND",
                    "An assigned access role does not exist or is archived",
                ));
            }
        }
        let grants = role_authorities_for_ids(state, &requested_roles).await?;
        let direct = body.direct_authorities.clone().unwrap_or(current_direct);
        let denied = body.denied_authorities.clone().unwrap_or(current_denied);
        sorted_unique(
            grants
                .into_iter()
                .chain(direct)
                .filter(|key| !denied.iter().any(|deny| deny == key))
                .collect(),
        )
    } else if let Some(map) = &body.authorities_map {
        sorted_unique(map.clone())
    } else {
        current_effective.clone()
    };
    let added: Vec<String> = requested_effective
        .into_iter()
        .filter(|key| !current_effective.iter().any(|current| current == key))
        .collect();
    assert_grantable_authorities(&principal.authorities, &added)
}

fn assert_no_grant_deny_overlap(
    direct: &Option<Vec<String>>,
    denied: &Option<Vec<String>>,
) -> Result<(), ApiError> {
    let (Some(direct), Some(denied)) = (direct, denied) else {
        return Ok(());
    };
    if let Some(overlap) = direct
        .iter()
        .find(|key| denied.iter().any(|deny| deny == *key))
    {
        return Err(ApiError::new(
            400,
            "AUTHORITY_GRANT_DENY_OVERLAP",
            "A direct grant and a direct deny cannot name the same authority",
        )
        .with_details(json!({ "authority": overlap })));
    }
    Ok(())
}

/// The optimistic-concurrency version of a staff user (see `pg_gov_exec::commerce`).
#[cfg(test)]
pub(crate) fn staff_user_version(user: &AuthUser) -> i32 {
    pg_gov_exec::commerce::user_state_version(
        &user.role,
        &user.status,
        &user.authorities_map,
        user.is_maker,
        user.is_checker,
        user.mfa_required,
    )
}

/// The same fingerprint including the access-role and direct override layers.
pub(crate) async fn staff_user_version_async(
    state: &AppState,
    user: &AuthUser,
) -> Result<i32, ApiError> {
    let mut connection = state
        .pools
        .main
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    let roles = pg_gov_exec::access_roles::assigned_role_ids(&mut connection, user.id)
        .await
        .map_err(gov_error)?;
    let (direct, denied) = pg_gov_exec::access_roles::direct_and_denied(&mut connection, user.id)
        .await
        .map_err(gov_error)?;
    drop(connection);
    let role_ids: Vec<String> = roles.iter().map(Uuid::to_string).collect();
    Ok(pg_gov_exec::commerce::user_state_version_with_roles(
        &user.role,
        &user.status,
        &user.authorities_map,
        user.is_maker,
        user.is_checker,
        user.mfa_required,
        &role_ids,
        &direct,
        &denied,
    ))
}

fn gov_error(error: pg_gov_exec::GovExecError) -> ApiError {
    let mut api = ApiError::new(error.status, &error.code, &error.message);
    if let Some(details) = error.details {
        api = api.with_details(details);
    }
    api
}

/// `409 USER_VERSION_CONFLICT` when the form was opened on an older version of the user.
fn assert_staff_user_version_value(
    current: i32,
    base_version: Option<i32>,
) -> Result<(), ApiError> {
    let Some(expected) = base_version else {
        return Ok(());
    };
    if expected != current {
        return Err(ApiError::new(
            409,
            "USER_VERSION_CONFLICT",
            "The user changed after this form was opened",
        )
        .with_details(json!({ "baseVersion": expected, "currentVersion": current })));
    }
    Ok(())
}

/// Legacy synchronous version check (fields outside the two access layers).
#[cfg(test)]
fn assert_staff_user_version(user: &AuthUser, base_version: Option<i32>) -> Result<(), ApiError> {
    assert_staff_user_version_value(staff_user_version(user), base_version)
}

fn parse_user_create(body: Option<&Value>) -> Result<UserCreateBody, ApiError> {
    let mut issues = Issues::default();
    let mut email = None;
    let mut role = None;
    let mut authorities_map = Vec::new();
    let mut role_ids = Vec::new();
    let mut direct_authorities = Vec::new();
    let mut denied_authorities = Vec::new();
    let mut is_maker = false;
    let mut is_checker = false;
    let mut checklist = Vec::new();
    let mut full_name = None;
    let mut locale = None;
    if let Some(map) = body_object(body, &mut issues) {
        reject_unknown(
            map,
            &[
                "email",
                "role",
                "authoritiesMap",
                "roleIds",
                "directAuthorities",
                "deniedAuthorities",
                "isMaker",
                "isChecker",
                "checklist",
                "fullName",
                "locale",
            ],
            &mut issues,
        );
        full_name = optional_string(map, "fullName", &mut issues)
            .map(|value| value.trim().to_owned())
            .filter(|value| string_len(value, "fullName", Some(2), Some(120), &mut issues));
        locale = optional_locale(map, &mut issues);
        email = required_string(map, "email", &mut issues).filter(|value| {
            if is_email(value) {
                true
            } else {
                issues.invalid_email(&["email"]);
                false
            }
        });
        role = map.get("role").and_then(Value::as_str).map(str::to_owned);
        match map.get("role") {
            None => issues.at(
                &["role"],
                "invalid_type",
                "Invalid input: expected string, received undefined",
            ),
            Some(Value::String(value)) if STAFF_ROLES.contains(&value.as_str()) => {}
            _ => issues.at(
                &["role"],
                "invalid_value",
                "Invalid option: expected one of \"GATEWAY_ADMIN\"|\"SECURITY_ADMIN\"|\"FINANCE\"|\"OPERATOR\"|\"COMPLIANCE\"|\"MLRO\"|\"SUPPORT\"",
            ),
        }
        authorities_map = string_array(map, "authoritiesMap", 80, &mut issues).unwrap_or_default();
        role_ids = string_array(map, "roleIds", 20, &mut issues).unwrap_or_default();
        direct_authorities =
            string_array(map, "directAuthorities", 80, &mut issues).unwrap_or_default();
        denied_authorities =
            string_array(map, "deniedAuthorities", 80, &mut issues).unwrap_or_default();
        for (name, list) in [
            ("authoritiesMap", &authorities_map),
            ("directAuthorities", &direct_authorities),
            ("deniedAuthorities", &denied_authorities),
        ] {
            for unknown in pg_domain_auth::unknown_admin_authorities(list) {
                issues.at(
                    &[name],
                    "invalid_value",
                    format!("'{unknown}' is not in the closed admin authority catalogue"),
                );
            }
        }
        is_maker = optional_bool(map, "isMaker", false, &mut issues);
        is_checker = optional_bool(map, "isChecker", false, &mut issues);
        checklist = enum_array(map, "checklist", &USER_CREATE_CHECKLIST, 10, &mut issues)
            .unwrap_or_default();
    }
    issues.finish()?;
    match (email, role) {
        (Some(email), Some(role)) if STAFF_ROLES.contains(&role.as_str()) => Ok(UserCreateBody {
            email,
            role,
            authorities_map,
            role_ids,
            direct_authorities,
            denied_authorities,
            is_maker,
            is_checker,
            checklist,
            full_name,
            locale,
        }),
        _ => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

struct UserInviteBody {
    checklist: Vec<String>,
}

fn parse_user_invite(body: Option<&Value>) -> Result<UserInviteBody, ApiError> {
    let mut issues = Issues::default();
    let mut checklist = Vec::new();
    match body {
        None | Some(Value::Null) => {}
        Some(Value::Object(map)) => {
            reject_unknown(map, &["checklist"], &mut issues);
            checklist = enum_array(map, "checklist", &USER_INVITE_CHECKLIST, 10, &mut issues)
                .unwrap_or_default();
        }
        Some(other) => {
            issues.at(
                &[],
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    json_type(other)
                ),
            );
        }
    }
    issues.finish()?;
    Ok(UserInviteBody { checklist })
}

struct UserPatchBody {
    id: Option<String>,
    authorities_map: Option<Vec<String>>,
    role_ids: Option<Vec<String>>,
    direct_authorities: Option<Vec<String>>,
    denied_authorities: Option<Vec<String>>,
    role: Option<String>,
    status: Option<String>,
    is_maker: Option<bool>,
    is_checker: Option<bool>,
    mfa_required: Option<bool>,
    checklist: Vec<String>,
    /// The maker's reason, stored as `approval_requests.maker_reason`.
    reason: Option<String>,
    /// The `version` the form was opened on (optimistic concurrency, `409` on mismatch).
    base_version: Option<i32>,
    /// The ordered `payloadDiffJson` for an approval (`{...body}` in TS).
    payload: Map<String, Value>,
}

fn parse_user_patch(
    body: Option<&Value>,
    with_id: bool,
    with_flags: bool,
) -> Result<UserPatchBody, ApiError> {
    let mut issues = Issues::default();
    let mut id = None;
    let mut authorities_map = None;
    let mut role_ids = None;
    let mut direct_authorities = None;
    let mut denied_authorities = None;
    let mut role = None;
    let mut status = None;
    let mut is_maker = None;
    let mut is_checker = None;
    let mut mfa_required = None;
    let mut checklist = Vec::new();
    let mut checklist_present = false;
    let mut reason = None;
    let mut base_version = None;
    if let Some(map) = body_object(body, &mut issues) {
        checklist_present = map.contains_key("checklist");
        let mut allowed = vec![
            "authoritiesMap",
            "roleIds",
            "directAuthorities",
            "deniedAuthorities",
            "role",
            "status",
            "checklist",
            "reason",
            "baseVersion",
        ];
        if with_id {
            allowed.push("id");
        }
        if with_flags {
            allowed.push("isMaker");
            allowed.push("isChecker");
            allowed.push("mfaRequired");
        }
        reject_unknown(map, &allowed, &mut issues);
        if with_id {
            id = required_string(map, "id", &mut issues)
                .filter(|value| string_len(value, "id", Some(1), Some(64), &mut issues));
        }
        authorities_map = string_array(map, "authoritiesMap", 80, &mut issues);
        role_ids = string_array(map, "roleIds", 20, &mut issues);
        direct_authorities = string_array(map, "directAuthorities", 80, &mut issues);
        denied_authorities = string_array(map, "deniedAuthorities", 80, &mut issues);
        for (name, list) in [
            ("authoritiesMap", authorities_map.as_deref().unwrap_or(&[])),
            (
                "directAuthorities",
                direct_authorities.as_deref().unwrap_or(&[]),
            ),
            (
                "deniedAuthorities",
                denied_authorities.as_deref().unwrap_or(&[]),
            ),
        ] {
            for unknown in pg_domain_auth::unknown_admin_authorities(list) {
                issues.at(
                    &[name],
                    "invalid_value",
                    format!("'{unknown}' is not in the closed admin authority catalogue"),
                );
            }
        }
        role = map.get("role").and_then(Value::as_str).map(str::to_owned);
        match map.get("role") {
            None => {}
            Some(Value::String(value)) if STAFF_ROLES.contains(&value.as_str()) => {}
            _ => issues.at(
                &["role"],
                "invalid_value",
                "Invalid option: expected one of \"GATEWAY_ADMIN\"|\"SECURITY_ADMIN\"|\"FINANCE\"|\"OPERATOR\"|\"COMPLIANCE\"|\"MLRO\"|\"SUPPORT\"",
            ),
        }
        status = map.get("status").and_then(Value::as_str).map(str::to_owned);
        match map.get("status") {
            None => {}
            Some(Value::String(value)) if USER_STATUSES.contains(&value.as_str()) => {}
            _ => issues.at(
                &["status"],
                "invalid_value",
                "Invalid option: expected one of \"INVITED\"|\"ACTIVE\"|\"SUSPENDED\"|\"DISABLED\"",
            ),
        }
        if with_flags {
            is_maker = map
                .get("isMaker")
                .map(|_| optional_bool(map, "isMaker", false, &mut issues));
            is_checker = map
                .get("isChecker")
                .map(|_| optional_bool(map, "isChecker", false, &mut issues));
            mfa_required = map
                .get("mfaRequired")
                .map(|_| optional_bool(map, "mfaRequired", false, &mut issues));
        }
        checklist = enum_array(map, "checklist", &USER_PATCH_CHECKLIST, 10, &mut issues)
            .unwrap_or_default();
        reason = optional_string(map, "reason", &mut issues)
            .map(|value| value.trim().to_owned())
            .filter(|value| string_len(value, "reason", Some(3), Some(500), &mut issues));
        base_version = optional_base_version(map, &mut issues);
    }
    issues.finish()?;

    // `payloadDiffJson` for the approval. Every changed governed field travels with the
    // approval so the checker sees exactly what will be applied; a restrictive status change on
    // its own never reaches this path (it is applied directly).
    let mut payload = Map::new();
    if with_id {
        if let Some(id) = &id {
            payload.insert("id".to_owned(), Value::String(id.clone()));
        }
    }
    if let Some(authorities) = &authorities_map {
        payload.insert("authoritiesMap".to_owned(), json!(authorities));
    }
    if let Some(role_ids) = &role_ids {
        payload.insert("roleIds".to_owned(), json!(role_ids));
    }
    if let Some(direct) = &direct_authorities {
        payload.insert("directAuthorities".to_owned(), json!(direct));
    }
    if let Some(denied) = &denied_authorities {
        payload.insert("deniedAuthorities".to_owned(), json!(denied));
    }
    if let Some(role) = &role {
        payload.insert("role".to_owned(), Value::String(role.clone()));
    }
    if let Some(status) = &status {
        payload.insert("status".to_owned(), Value::String(status.clone()));
    }
    if with_flags {
        if let Some(value) = is_maker {
            payload.insert("isMaker".to_owned(), Value::Bool(value));
        }
        if let Some(value) = is_checker {
            payload.insert("isChecker".to_owned(), Value::Bool(value));
        }
        if let Some(value) = mfa_required {
            payload.insert("mfaRequired".to_owned(), Value::Bool(value));
        }
    }
    if !with_id || checklist_present {
        payload.insert(
            "checklist".to_owned(),
            Value::Array(
                checklist
                    .iter()
                    .map(|item| Value::String(item.clone()))
                    .collect(),
            ),
        );
    }

    Ok(UserPatchBody {
        id,
        authorities_map,
        role_ids,
        direct_authorities,
        denied_authorities,
        role,
        status,
        is_maker,
        is_checker,
        mfa_required,
        checklist,
        reason,
        base_version,
        payload,
    })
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

/// `body_object` is private to the auth module; this small mirror keeps the paths identical.
fn body_object<'a>(body: Option<&'a Value>, issues: &mut Issues) -> Option<&'a Map<String, Value>> {
    match body {
        Some(Value::Object(map)) => Some(map),
        Some(other) => {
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
        None => {
            issues.at(
                &[],
                "invalid_type",
                "Invalid input: expected object, received undefined",
            );
            None
        }
    }
}

struct AdminAcceptInvitationBody {
    token: String,
    password: String,
    phone: Option<String>,
}

fn parse_admin_accept_invitation(
    body: Option<&Value>,
) -> Result<AdminAcceptInvitationBody, ApiError> {
    let mut issues = Issues::default();
    let mut token = None;
    let mut password = None;
    let mut phone = None;
    if let Some(map) = body_object(body, &mut issues) {
        reject_unknown(map, &["token", "password", "phone"], &mut issues);
        token = required_string(map, "token", &mut issues)
            .filter(|value| string_len(value, "token", Some(16), Some(256), &mut issues));
        password = required_string(map, "password", &mut issues)
            .filter(|value| string_len(value, "password", Some(12), Some(128), &mut issues));
        if let Some(value) = optional_string(map, "phone", &mut issues) {
            let trimmed = value.trim();
            if !phone_shape(trimmed) {
                issues.at(
                    &["phone"],
                    "invalid_format",
                    "Invalid string: must match pattern /^\\+?[0-9 ()-]{6,20}$/",
                );
            } else {
                phone = Some(trimmed.to_owned());
            }
        }
    }
    issues.finish()?;
    match (token, password) {
        (Some(token), Some(password)) => Ok(AdminAcceptInvitationBody {
            token,
            password,
            phone,
        }),
        _ => Err(ApiError::new(400, "INVALID_BODY", "Invalid request data")),
    }
}

/// `^\+?[0-9 ()-]{6,20}$`.
fn phone_shape(value: &str) -> bool {
    let body = value.strip_prefix('+').unwrap_or(value);
    (6..=20).contains(&body.chars().count())
        && body.chars().all(|character| {
            character.is_ascii_digit() || matches!(character, ' ' | '(' | ')' | '-')
        })
}

/// `phone.replace(/[\s()-]/g, "")` (the admin variant keeps dots).
fn normalize_admin_phone(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_whitespace() && !matches!(character, '(' | ')' | '-'))
        .collect()
}

/* -------------------------------------------------------------- auth routes */

fn login_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match login(state, request, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn login(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
) -> Result<Value, ApiError> {
    let body = parse_login(body.as_ref())?;
    let is_email = body.identifier.contains('@');
    let identifier = if is_email {
        body.identifier.trim().to_lowercase()
    } else {
        body.identifier.trim().to_owned()
    };
    let ip = http::client_ip(request);
    assert_login_allowed(state.auth.auth_state(), &identifier, ip.as_deref()).await?;
    let found = find_login_user(&state.pools.main, &identifier, is_email, false).await?;
    let staff_user =
        found.filter(|user| user.merchant_id.is_none() && !status_is_merchant(&user.role));
    let password_ok = verify_password_or_dummy(
        &body.password,
        staff_user
            .as_ref()
            .and_then(|user| user.password_hash.as_deref()),
    )
    .await;
    let Some(user) = staff_user.filter(|_| password_ok) else {
        record_login_failure(state.auth.auth_state(), &identifier, ip.as_deref()).await?;
        return Err(ApiError::new(
            401,
            "INVALID_CREDENTIALS",
            "The supplied credentials are not valid",
        ));
    };
    if user.status != "ACTIVE" {
        return Err(ApiError::new(
            403,
            "ACCOUNT_NOT_ACTIVE",
            "The account is not active",
        ));
    }
    record_login_success(state.auth.auth_state(), &identifier, ip.as_deref()).await?;
    if user.mfa_required {
        let now = Utc::now();
        let mut connection = state
            .pools
            .main
            .acquire()
            .await
            .map_err(crate::routes::common::database_error)?;
        let issued = issue_login_challenge(
            &mut connection,
            &state.pools.main,
            &user,
            ip,
            AuthChannel::Admin,
            now,
        )
        .await?;
        return Ok(issued.to_json());
    }
    issue_admin_session(state, &user, false).await
}

fn mfa_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match mfa(state, request, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn mfa(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
) -> Result<Value, ApiError> {
    let body = parse_mfa_verify(body.as_ref(), true)?;
    let Some(challenge_id) = body.challenge_id else {
        return Err(ApiError::new(400, "INVALID_BODY", "Invalid request data"));
    };
    let ip = http::client_ip(request);
    assert_mfa_allowed(state.auth.auth_state(), ip.as_deref()).await?;
    let now = Utc::now();
    let mut connection = state
        .pools
        .main
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    let verified = verify_mfa_challenge(
        &mut connection,
        &challenge_id,
        &body.code,
        AuthChannel::Admin,
        MfaPurpose::LoginMfa,
        now,
    )
    .await;
    let user_id = match verified {
        Ok(user_id) => user_id,
        Err(error) => {
            record_mfa_failure(state.auth.auth_state(), ip.as_deref()).await?;
            return Err(error);
        }
    };
    let user = load_user_by_id(&state.pools.main, user_id).await?;
    let user = user
        .filter(|user| {
            user.status == "ACTIVE" && user.merchant_id.is_none() && !status_is_merchant(&user.role)
        })
        .ok_or_else(|| ApiError::new(403, "ACCOUNT_NOT_ACTIVE", "The account is not active"))?;
    issue_admin_session(state, &user, true).await
}

fn mfa_resend_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match mfa_resend(state, request, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn mfa_resend(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
) -> Result<Value, ApiError> {
    let challenge_id = parse_mfa_resend(body.as_ref())?;
    let ip = http::client_ip(request);
    assert_mfa_allowed(state.auth.auth_state(), ip.as_deref()).await?;
    let invalid = || {
        ApiError::new(
            400,
            "MFA_CHALLENGE_INVALID",
            "The verification challenge is no longer valid. Sign in again",
        )
    };
    let row = sqlx::query(
        "SELECT id, user_id, channel, purpose, consumed_at, expires_at
           FROM mfa_challenges WHERE id = $1",
    )
    .bind(challenge_id)
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        record_mfa_failure(state.auth.auth_state(), ip.as_deref()).await?;
        return Err(invalid());
    };
    let id: Uuid = row
        .try_get("id")
        .map_err(crate::routes::common::database_error)?;
    let user_id: Uuid = row
        .try_get("user_id")
        .map_err(crate::routes::common::database_error)?;
    let channel: String = row
        .try_get("channel")
        .map_err(crate::routes::common::database_error)?;
    let purpose: String = row
        .try_get("purpose")
        .map_err(crate::routes::common::database_error)?;
    let consumed_at: Option<chrono::NaiveDateTime> = row
        .try_get("consumed_at")
        .map_err(crate::routes::common::database_error)?;
    let expires_at: chrono::NaiveDateTime = row
        .try_get("expires_at")
        .map_err(crate::routes::common::database_error)?;
    let now = Utc::now();
    if channel != "ADMIN" || purpose != "LOGIN_MFA" || consumed_at.is_some() {
        record_mfa_failure(state.auth.auth_state(), ip.as_deref()).await?;
        return Err(invalid());
    }
    if expires_at <= now.naive_utc() {
        record_mfa_failure(state.auth.auth_state(), ip.as_deref()).await?;
        return Err(invalid());
    }
    let user = load_user_by_id(&state.pools.main, user_id).await?;
    let Some(user) = user else {
        record_mfa_failure(state.auth.auth_state(), ip.as_deref()).await?;
        return Err(invalid());
    };
    if !user.mfa_required
        || user.status != "ACTIVE"
        || user.merchant_id.is_some()
        || status_is_merchant(&user.role)
    {
        record_mfa_failure(state.auth.auth_state(), ip.as_deref()).await?;
        return Err(invalid());
    }
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    sqlx::query("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(user.id)
        .execute(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
    let issued = issue_login_challenge(
        &mut tx,
        &state.pools.main,
        &user,
        ip.clone(),
        AuthChannel::Admin,
        now,
    )
    .await?;
    let actor = actor_for_user(user.id, &user.role, None);
    write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "ADMIN_MFA_CHALLENGE_RESENT",
        "USER",
        &user.id.to_string(),
        json!({ "challengeId": id }),
        json!({ "challengeId": issued.challenge_id, "ip": ip }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(issued.to_json())
}

fn password_forgot_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match password_forgot(state, request, body).await {
            Ok(()) => json_response(
                ntex::http::StatusCode::ACCEPTED,
                &json!({ "accepted": true }),
            ),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn password_forgot(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
) -> Result<(), ApiError> {
    let email = parse_email_only(body.as_ref())?;
    request_password_reset(
        &state.pools.main,
        &email,
        AuthChannel::Admin,
        http::client_ip(request),
        Utc::now(),
    )
    .await
}

fn password_reset_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match password_reset(state, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn password_reset(state: &AppState, body: Option<Value>) -> Result<Value, ApiError> {
    let body = parse_password_reset(body.as_ref(), 12)?;
    let (user_id, user_role) = reset_password_with_code(
        &state.pools.main,
        &body.email,
        &body.code,
        &body.new_password,
        AuthChannel::Admin,
        Utc::now(),
    )
    .await?;
    state.auth.publish_user_context(user_id, Utc::now()).await;
    let actor = actor_for_user(user_id, &user_role, None);
    audit_standalone(
        state,
        &actor,
        "ADMIN_PASSWORD_RESET",
        "USER",
        &user_id.to_string(),
        json!({}),
        json!({ "sessionsInvalidated": true }),
    )
    .await?;
    Ok(json!({ "reset": true, "loginRequired": true }))
}

fn logout_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    _payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let Some(principal) = principal else {
            return http::error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let token = crate::auth::bearer_token(request.headers());
        match crate::auth::revoke_principal_session_with_token(
            &state.auth,
            principal,
            token.as_deref(),
            Utc::now(),
        )
        .await
        {
            Ok(()) => json_response(ntex::http::StatusCode::OK, &json!({ "revoked": true })),
            Err(error) => http::error_response(request, error),
        }
    })
}

fn change_password_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let Some(principal) = principal else {
            return http::error_response(
                request,
                ApiError::new(
                    401,
                    "AUTH_REQUIRED",
                    "A bearer token is required for this endpoint",
                ),
            );
        };
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match change_password(state, request, principal, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn change_password(
    state: &AppState,
    request: &HttpRequest,
    principal: &Principal,
    body: Option<Value>,
) -> Result<Value, ApiError> {
    let mut issues = Issues::default();
    let mut current_password = None;
    let mut new_password = None;
    if let Some(map) = body_object(body.as_ref(), &mut issues) {
        reject_unknown(map, &["currentPassword", "newPassword"], &mut issues);
        current_password = required_string(map, "currentPassword", &mut issues)
            .filter(|value| string_len(value, "currentPassword", Some(1), Some(128), &mut issues));
        new_password = required_string(map, "newPassword", &mut issues)
            .filter(|value| string_len(value, "newPassword", Some(12), Some(128), &mut issues));
    }
    issues.finish()?;
    let current_password = current_password.unwrap_or_default();
    let new_password = new_password.unwrap_or_default();
    if current_password == new_password {
        return Err(ApiError::new(
            400,
            "PASSWORD_UNCHANGED",
            "New password must differ from current password",
        ));
    }

    let actor = crate::routes::write_support::AuditActor::from_request(Some(principal), request)?;
    let user = load_user_by_id(&state.pools.main, actor.id)
        .await?
        .ok_or_else(|| {
            ApiError::new(401, "AUTH_REQUIRED", "Authenticated user no longer exists")
        })?;
    if !verify_password_or_dummy(&current_password, user.password_hash.as_deref()).await {
        return Err(ApiError::new(
            401,
            "INVALID_CREDENTIALS",
            "Current password is incorrect",
        ));
    }
    let now = Utc::now();
    let new_hash = hash_password(&new_password).await?;
    let mut conn = state
        .pools
        .main
        .acquire()
        .await
        .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "UPDATE users SET password_hash = $2, sessions_invalid_before = $3, updated_at = $4
          WHERE id = $1::uuid",
    )
    .bind(user.id)
    .bind(&new_hash)
    .bind(now)
    .bind(now.naive_utc())
    .execute(&mut *conn)
    .await
    .map_err(crate::routes::common::database_error)?;
    sqlx::query(
        "UPDATE refresh_token_families SET revoked = TRUE, updated_at = $2
          WHERE user_id = $1 AND revoked = FALSE",
    )
    .bind(user.id)
    .bind(now.naive_utc())
    .execute(&mut *conn)
    .await
    .map_err(crate::routes::common::database_error)?;
    let _ = crate::routes::merchant::auth_writes::queue_password_changed_notice(
        &mut conn,
        &state.pools.main,
        &user,
        AuthChannel::Admin,
        now,
    )
    .await;
    drop(conn);
    state.auth.publish_user_context(user.id, now).await;

    audit_standalone(
        state,
        &actor,
        "ADMIN_PASSWORD_CHANGED",
        "USER",
        &user.id.to_string(),
        json!({}),
        json!({ "sessionsInvalidated": true }),
    )
    .await?;

    Ok(json!({ "changed": true, "loginRequired": true }))
}

fn accept_invitation_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match accept_invitation(state, request, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn accept_invitation(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
) -> Result<Value, ApiError> {
    let body = parse_admin_accept_invitation(body.as_ref())?;
    let ip = http::client_ip(request).unwrap_or_else(|| "unknown".to_owned());
    assert_scope_not_throttled(state.auth.auth_state(), "staff-invite-ip", &ip).await?;
    let token_hash = crate::routes::merchant::auth_writes::hash_invitation_token(&body.token);
    let now = Utc::now();
    let row = sqlx::query(
        "SELECT id, email, role::text AS role FROM users
          WHERE invitation_token_hash = $1 AND status = 'INVITED'::\"UserStatus\"
            AND invitation_expires_at > $2 AND merchant_id IS NULL
          ORDER BY created_at ASC, id ASC LIMIT 1",
    )
    .bind(&token_hash)
    .bind(now.naive_utc())
    .fetch_optional(&state.pools.main)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        record_scope_failure(
            state.auth.auth_state(),
            "staff-invite-ip",
            &ip,
            STAFF_INVITE_IP_POLICY,
        )
        .await?;
        return Err(ApiError::new(
            400,
            "INVITATION_INVALID",
            "The invitation is invalid or has expired",
        ));
    };
    let user_id: Uuid = row
        .try_get("id")
        .map_err(crate::routes::common::database_error)?;
    let email: String = row
        .try_get("email")
        .map_err(crate::routes::common::database_error)?;
    let role: String = row
        .try_get("role")
        .map_err(crate::routes::common::database_error)?;
    if status_is_merchant(&role) {
        record_scope_failure(
            state.auth.auth_state(),
            "staff-invite-ip",
            &ip,
            STAFF_INVITE_IP_POLICY,
        )
        .await?;
        return Err(ApiError::new(
            400,
            "INVITATION_INVALID",
            "The invitation is invalid or has expired",
        ));
    }
    let phone = body.phone.as_deref().map(normalize_admin_phone);
    if let Some(phone) = &phone {
        let taken: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM users WHERE phone = $1 AND id <> $2 LIMIT 1")
                .bind(phone)
                .bind(user_id)
                .fetch_optional(&state.pools.main)
                .await
                .map_err(crate::routes::common::database_error)?;
        if taken.is_some() {
            return Err(ApiError::new(
                409,
                "PHONE_UNAVAILABLE",
                "This phone number cannot be used for sign-in codes",
            ));
        }
    }
    let password_hash = hash_password(&body.password).await?;
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let consumed = sqlx::query(
        "UPDATE users SET password_hash = $2, phone = $3, invitation_token_hash = NULL,
                invitation_expires_at = NULL, updated_at = $4
          WHERE id = $1 AND invitation_token_hash = $5 AND status = 'INVITED'::\"UserStatus\"",
    )
    .bind(user_id)
    .bind(&password_hash)
    .bind(phone.as_deref())
    .bind(now.naive_utc())
    .bind(&token_hash)
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    if consumed.rows_affected() != 1 {
        return Err(ApiError::new(
            400,
            "INVITATION_INVALID",
            "The invitation is invalid or has expired",
        ));
    }
    if let Some(phone) = &phone {
        let identity: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM user_identities
              WHERE user_id = $1 AND kind = 'PHONE'::\"IdentityKind\" AND identifier_normalized = $2
              LIMIT 1",
        )
        .bind(user_id)
        .bind(phone)
        .fetch_optional(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
        if identity.is_none() {
            sqlx::query(
                "INSERT INTO user_identities
                   (id, created_at, updated_at, user_id, kind, identifier_normalized, verified_at, is_primary)
                 VALUES ($1, $2, $2, $3, 'PHONE'::\"IdentityKind\", $4, $2, FALSE)",
            )
            .bind(pg_types::new_v7())
            .bind(now.naive_utc())
            .bind(user_id)
            .bind(phone)
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
        }
    }
    mark_email_verified(&mut tx, user_id, &email, now).await?;
    let actor = actor_for_user(user_id, &role, None);
    write_audit_on(
        &mut tx,
        &actor,
        state.pools.audit.is_some(),
        "INTERNAL_USER_INVITATION_ACCEPTED",
        "USER",
        &user_id.to_string(),
        json!({ "credentialsSet": false }),
        json!({
            "credentialsSet": true,
            "emailVerified": true,
            "phoneLast4": phone.as_deref().map(|value| {
                value.chars().rev().take(4).collect::<Vec<char>>().into_iter().rev().collect::<String>()
            }),
        }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(json!({ "status": "INVITED", "activationPending": true }))
}

/* ------------------------------------------------------------ user routes */

fn create_user_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match create_user(state, request, principal, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::CREATED, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn create_user(
    state: &AppState,
    _request: &HttpRequest,
    principal: Option<&Principal>,
    body: Option<Value>,
) -> Result<Value, ApiError> {
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    let body = parse_user_create(body.as_ref())?;
    assert_grantable_staff_role(principal.role.as_deref(), &body.role)?;
    assert_grantable_authorities(&principal.authorities, &body.authorities_map)?;
    assert_grantable_authorities(&principal.authorities, &body.direct_authorities)?;
    assert_no_grant_deny_overlap(
        &Some(body.direct_authorities.clone()),
        &Some(body.denied_authorities.clone()),
    )?;
    let role_grants = role_set_authorities(state, &body.role_ids).await?;
    assert_grantable_authorities(&principal.authorities, &role_grants)?;
    let has_rbac = !body.role_ids.is_empty()
        || !body.direct_authorities.is_empty()
        || !body.denied_authorities.is_empty();
    let effective_authorities: Vec<String> = if has_rbac {
        let mut effective: Vec<String> = role_grants
            .iter()
            .chain(body.direct_authorities.iter())
            .filter(|key| !body.denied_authorities.iter().any(|deny| deny == *key))
            .cloned()
            .collect();
        effective.sort();
        effective.dedup();
        effective
    } else {
        body.authorities_map.clone()
    };
    let (actor_id, actor_role) = approval_actor(principal)?;
    let email = normalize_email(&body.email);
    let now = Utc::now();
    let wants_flags = body.is_maker || body.is_checker;
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let user_id = pg_types::new_v7();
    sqlx::query(
        "INSERT INTO users
           (id, created_at, updated_at, merchant_id, email, phone, password_hash, role,
            authorities_map, app_scope_ids, is_maker, is_checker, mfa_required, status, invited_by)
         VALUES ($1, $2, $2, NULL, $3, NULL, NULL, $4::\"UserRole\", $5::jsonb, NULL, FALSE, FALSE,
                 TRUE, 'INVITED'::\"UserStatus\", $6)",
    )
    .bind(user_id)
    .bind(now.naive_utc())
    .bind(&email)
    .bind(&body.role)
    .bind(json!(effective_authorities))
    .bind(actor_id)
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    if has_rbac {
        let mut parsed_roles = Vec::with_capacity(body.role_ids.len());
        for role_id in &body.role_ids {
            parsed_roles.push(
                Uuid::parse_str(role_id).map_err(|_| {
                    ApiError::new(400, "INVALID_BODY", "Every role id must be a UUID")
                })?,
            );
        }
        pg_gov_exec::access_roles::replace_user_roles(
            &mut tx,
            user_id,
            &parsed_roles,
            Some(actor_id),
            now,
        )
        .await
        .map_err(gov_error)?;
        pg_gov_exec::access_roles::set_overrides(
            &mut tx,
            user_id,
            Some(&body.direct_authorities),
            Some(&body.denied_authorities),
            now,
        )
        .await
        .map_err(gov_error)?;
        pg_gov_exec::access_roles::materialize_user(&mut tx, user_id, now)
            .await
            .map_err(gov_error)?;
    }
    issue_staff_invitation(&mut tx, user_id, &email, now).await?;
    let mut approval_id = None;
    if wants_flags {
        let approval = create_approval_on(
            &mut tx,
            actor_id,
            "USER",
            &user_id.to_string(),
            json!({
                "isMaker": body.is_maker,
                "isChecker": body.is_checker,
                "checklist": body.checklist,
            }),
            None,
            "STANDARD",
            Some(pg_gov_exec::commerce::user_state_version_with_roles(
                &body.role,
                "INVITED",
                &json!(effective_authorities),
                false,
                false,
                true,
                &body.role_ids,
                &body.direct_authorities,
                &body.denied_authorities,
            )),
            Some(now + Duration::days(7)),
            "PENDING_REVIEW",
        )
        .await?;
        approval_id = Some(approval);
    }
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    let audit_actor = actor_for_user(actor_id, &actor_role, None);
    audit_standalone(
        state,
        &audit_actor,
        "INTERNAL_USER_INVITED",
        "USER",
        &user_id.to_string(),
        json!({}),
        json!({
            "email": email,
            "role": body.role,
            "fullName": body.full_name,
            "locale": body.locale,
            "checklist": body.checklist,
        }),
    )
    .await?;

    let mut response = json!({
        "id": user_id,
        "email": email,
        "role": body.role,
        "status": "INVITED",
        "fullName": body.full_name,
        "locale": body.locale,
        "invitationSent": true,
    });
    if let Some(approval_id) = approval_id {
        if let Some(object) = response.as_object_mut() {
            object.insert("approvalRequestId".to_owned(), json!(approval_id));
            object.insert("approvalStatus".to_owned(), json!("PENDING_REVIEW"));
        }
    }
    Ok(response)
}

fn invite_user_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match invite_user(state, request, principal, body).await {
            Ok(value) => json_response(ntex::http::StatusCode::OK, &value),
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn invite_user(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    body: Option<Value>,
) -> Result<Value, ApiError> {
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    let body = parse_user_invite(body.as_ref())?;
    let raw_id = last_path_parameter(request.path(), 1);
    if !is_invite_id(&raw_id) {
        return Err(
            ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(
                json!([{ "path": ["id"], "code": "invalid_format", "message": "Invalid string" }]),
            ),
        );
    }
    let user = load_managed_staff_user(state, principal, &raw_id).await?;
    if user.status != "INVITED" {
        return Err(ApiError::new(
            409,
            "USER_NOT_INVITED",
            "Only a user that has not been activated can be invited again",
        ));
    }
    let (actor_id, actor_role) = approval_actor(principal)?;
    let now = Utc::now();
    let credentials_set = user
        .password_hash
        .as_deref()
        .is_some_and(|value| !value.is_empty());
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let expires_at = issue_staff_invitation(&mut tx, user.id, &user.email, now).await?;
    let audit_actor = actor_for_user(actor_id, &actor_role, None);
    write_audit_on(
        &mut tx,
        &audit_actor,
        state.pools.audit.is_some(),
        "INTERNAL_USER_REINVITED",
        "USER",
        &user.id.to_string(),
        json!({ "credentialsSet": credentials_set }),
        json!({
            "invitationExpiresAt": iso_naive(expires_at.naive_utc()),
            "checklist": body.checklist,
        }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(json!({
        "id": user.id,
        "status": user.status,
        "invitationSent": true,
        "invitationExpiresAt": iso_naive(expires_at.naive_utc()),
    }))
}

/// MFA enforcement and the maker/checker flags are security posture, not ordinary user edits.
/// Only a security administrator (or the wildcard) may change them.
fn assert_security_controls_authority(
    principal: &Principal,
    body: &UserPatchBody,
) -> Result<(), ApiError> {
    if body.mfa_required.is_none() && body.is_maker.is_none() && body.is_checker.is_none() {
        return Ok(());
    }
    let allowed = principal
        .authorities
        .iter()
        .any(|authority| authority == "security:write" || authority == "*");
    if allowed {
        Ok(())
    } else {
        Err(ApiError::new(
            403,
            "SECURITY_WRITE_REQUIRED",
            "Only a security administrator can change MFA enforcement, maker or checker flags",
        ))
    }
}

/// `role:assign` may change roles and direct overrides, but every other PATCH field still needs
/// `user:write`/`security:write`. Otherwise a custom role with only `role:assign` would inherit the
/// whole user-patch surface (status, governance track, legacy authority map).
fn assert_role_assign_field_scope(
    principal: &Principal,
    body: &UserPatchBody,
) -> Result<(), ApiError> {
    let broad = principal
        .authorities
        .iter()
        .any(|authority| matches!(authority.as_str(), "user:write" | "security:write" | "*"));
    if broad {
        return Ok(());
    }
    let touches_non_role_fields = body.authorities_map.is_some()
        || body.role.is_some()
        || body.status.is_some()
        || body.is_maker.is_some()
        || body.is_checker.is_some()
        || body.mfa_required.is_some();
    if touches_non_role_fields {
        return Err(ApiError::new(
            403,
            "USER_WRITE_REQUIRED",
            "role:assign may only change assigned roles and direct authority overrides",
        ));
    }
    Ok(())
}

fn patch_user_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match patch_user(state, request, principal, body).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn patch_user(
    state: &AppState,
    _request: &HttpRequest,
    principal: Option<&Principal>,
    body: Option<Value>,
) -> Result<HttpResponse, ApiError> {
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    let body = parse_user_patch(body.as_ref(), true, true)?;
    let raw_id = body
        .id
        .clone()
        .ok_or_else(|| ApiError::new(400, "INVALID_BODY", "Invalid request data"))?;
    let user = load_managed_staff_user(state, principal, &raw_id).await?;
    let current_version = staff_user_version_async(state, &user).await?;
    assert_staff_user_version_value(current_version, body.base_version)?;
    assert_security_controls_authority(principal, &body)?;
    assert_role_assign_field_scope(principal, &body)?;
    let (actor_id, actor_role) = approval_actor(principal)?;
    assert_user_access_not_escalated(state, principal, &user, &body).await?;
    assert_no_grant_deny_overlap(&body.direct_authorities, &body.denied_authorities)?;
    let is_active = body.status.as_deref() == Some("ACTIVE");
    let rbac = has_rbac_fields(
        &body.role_ids,
        &body.direct_authorities,
        &body.denied_authorities,
    );
    if is_active {
        assert_staff_invitation_completed(&user)?;
    }
    if !user_patch_changes_anything(&user, &body) {
        return Err(ApiError::new(
            409,
            "USER_NO_CHANGES",
            "The requested access state is already in effect",
        )
        .with_details(json!({ "status": user.status, "role": user.role })));
    }
    if requires_user_approval(
        body.authorities_map.is_some(),
        rbac,
        body.role.is_some(),
        body.is_maker.is_some(),
        body.is_checker.is_some(),
        is_active,
        body.mfa_required == Some(false),
    ) {
        let approval_id = create_user_approval_once(
            state,
            user.id,
            actor_id,
            user_approval_payload(state, &user, &body).await?,
            body.reason.as_deref(),
            Some(current_version),
            Utc::now() + Duration::days(7),
        )
        .await?;
        return Ok(json_response(
            ntex::http::StatusCode::ACCEPTED,
            &json!({
                "status": "PENDING_REVIEW",
                "approvalRequestId": approval_id,
            }),
        ));
    }
    let updated = apply_user_update(state, &user, &body).await?;
    if body.status.is_some() {
        let audit_actor = actor_for_user(actor_id, &actor_role, None);
        audit_standalone(
            state,
            &audit_actor,
            "ADMIN_USER_STATUS_UPDATED",
            "USER",
            &user.id.to_string(),
            json!({ "status": user.status }),
            json!({ "status": updated.0, "reason": body.reason, "checklist": body.checklist }),
        )
        .await?;
    }
    audit_mfa_requirement_change(state, actor_id, &actor_role, &user, &body).await?;
    Ok(json_response(
        ntex::http::StatusCode::OK,
        &json!({
            "id": user.id,
            "role": updated.1,
            "status": updated.0,
            "mfaRequired": body.mfa_required.unwrap_or(user.mfa_required),
        }),
    ))
}

fn patch_user_by_id_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move {
        let body = match read_body(request, payload).await {
            Ok(body) => body,
            Err(error) => return http::error_response(request, error),
        };
        match patch_user_by_id(state, request, principal, body).await {
            Ok(response) => response,
            Err(error) => http::error_response(request, error),
        }
    })
}

async fn patch_user_by_id(
    state: &AppState,
    request: &HttpRequest,
    principal: Option<&Principal>,
    body: Option<Value>,
) -> Result<HttpResponse, ApiError> {
    let principal = principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    let body = parse_user_patch(body.as_ref(), false, true)?;
    let raw_id = last_path_parameter(request.path(), 0);
    if !is_invite_id(&raw_id) {
        return Err(
            ApiError::new(400, "INVALID_BODY", "Invalid request data").with_details(
                json!([{ "path": ["id"], "code": "invalid_format", "message": "Invalid string" }]),
            ),
        );
    }
    let user = load_managed_staff_user(state, principal, &raw_id).await?;
    let current_version = staff_user_version_async(state, &user).await?;
    assert_staff_user_version_value(current_version, body.base_version)?;
    assert_security_controls_authority(principal, &body)?;
    assert_role_assign_field_scope(principal, &body)?;
    let (actor_id, actor_role) = approval_actor(principal)?;
    assert_user_access_not_escalated(state, principal, &user, &body).await?;
    assert_no_grant_deny_overlap(&body.direct_authorities, &body.denied_authorities)?;
    let is_active = body.status.as_deref() == Some("ACTIVE");
    let rbac = has_rbac_fields(
        &body.role_ids,
        &body.direct_authorities,
        &body.denied_authorities,
    );
    if is_active {
        assert_staff_invitation_completed(&user)?;
    }
    if !user_patch_changes_anything(&user, &body) {
        return Err(ApiError::new(
            409,
            "USER_NO_CHANGES",
            "The requested access state is already in effect",
        )
        .with_details(json!({ "status": user.status, "role": user.role })));
    }
    if requires_user_approval(
        body.authorities_map.is_some(),
        rbac,
        body.role.is_some(),
        body.is_maker.is_some(),
        body.is_checker.is_some(),
        is_active,
        body.mfa_required == Some(false),
    ) {
        let approval_id = create_user_approval_once(
            state,
            user.id,
            actor_id,
            user_approval_payload(state, &user, &body).await?,
            body.reason.as_deref(),
            Some(current_version),
            Utc::now() + Duration::days(7),
        )
        .await?;
        return Ok(json_response(
            ntex::http::StatusCode::ACCEPTED,
            &json!({
                "status": "PENDING_REVIEW",
                "approvalRequestId": approval_id,
            }),
        ));
    }
    let updated = apply_user_update(state, &user, &body).await?;
    if body.status.is_some() {
        let audit_actor = actor_for_user(actor_id, &actor_role, None);
        audit_standalone(
            state,
            &audit_actor,
            "ADMIN_USER_STATUS_UPDATED",
            "USER",
            &user.id.to_string(),
            json!({ "status": user.status }),
            json!({ "status": updated.0, "reason": body.reason, "checklist": body.checklist }),
        )
        .await?;
    }
    audit_mfa_requirement_change(state, actor_id, &actor_role, &user, &body).await?;
    Ok(json_response(
        ntex::http::StatusCode::OK,
        &json!({
            "id": user.id,
            "role": updated.1,
            "status": updated.0,
            "mfaRequired": body.mfa_required.unwrap_or(user.mfa_required),
        }),
    ))
}

async fn audit_mfa_requirement_change(
    state: &AppState,
    actor_id: Uuid,
    actor_role: &str,
    user: &AuthUser,
    body: &UserPatchBody,
) -> Result<(), ApiError> {
    let Some(mfa_required) = body.mfa_required else {
        return Ok(());
    };
    let audit_actor = actor_for_user(actor_id, actor_role, None);
    audit_standalone(
        state,
        &audit_actor,
        "ADMIN_USER_MFA_REQUIREMENT_UPDATED",
        "USER",
        &user.id.to_string(),
        json!({ "mfaRequired": user.mfa_required }),
        json!({
            "mfaRequired": mfa_required,
            "reason": body.reason,
            "checklist": body.checklist,
        }),
    )
    .await?;
    Ok(())
}

/// The direct (restrictive) update: only the fields the approval gate did not catch, plus the
/// `@updatedAt` bump. Returns `(status, role)` of the updated row.
async fn apply_user_update(
    state: &AppState,
    user: &AuthUser,
    body: &UserPatchBody,
) -> Result<(String, String), ApiError> {
    let now = Utc::now();
    let security_change = body.authorities_map.is_some()
        || body.role.is_some()
        || body.status.is_some()
        || body.is_maker.is_some()
        || body.is_checker.is_some()
        || body.mfa_required.is_some();
    let mut builder: sqlx::QueryBuilder<sqlx::Postgres> =
        sqlx::QueryBuilder::new("UPDATE users SET updated_at = ");
    builder.push_bind(now.naive_utc());
    if let Some(authorities) = &body.authorities_map {
        builder.push(", authorities_map = ");
        builder.push_bind(json!(authorities));
    }
    if let Some(role) = &body.role {
        builder.push(", role = ");
        builder.push_bind(role.clone());
        builder.push("::\"UserRole\"");
    }
    if let Some(status) = &body.status {
        builder.push(", status = ");
        builder.push_bind(status.clone());
        builder.push("::\"UserStatus\"");
    }
    if let Some(is_maker) = body.is_maker {
        builder.push(", is_maker = ");
        builder.push_bind(is_maker);
    }
    if let Some(is_checker) = body.is_checker {
        builder.push(", is_checker = ");
        builder.push_bind(is_checker);
    }
    if let Some(mfa_required) = body.mfa_required {
        builder.push(", mfa_required = ");
        builder.push_bind(mfa_required);
    }
    if security_change {
        builder.push(", sessions_invalid_before = ");
        builder.push_bind(now);
    }
    builder.push(" WHERE id = ");
    builder.push_bind(user.id);
    builder.push(" RETURNING status::text AS status, role::text AS role");
    let row = builder
        .build()
        .fetch_one(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
    if security_change {
        sqlx::query(
            "UPDATE refresh_token_families SET revoked = TRUE, updated_at = $2
              WHERE user_id = $1 AND revoked = FALSE",
        )
        .bind(user.id)
        .bind(now.naive_utc())
        .execute(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
        crate::security::mfa::invalidate_mfa_required(user.id);
        state.auth.publish_user_context(user.id, now).await;
    }
    Ok((
        row.try_get("status")
            .map_err(crate::routes::common::database_error)?,
        row.try_get("role")
            .map_err(crate::routes::common::database_error)?,
    ))
}

/// The last `offset`-th path segment (`/users/<id>/invite` → 2, `/users/<id>` → 1).
fn last_path_parameter(path: &str, offset: usize) -> String {
    let segments: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    let index = segments.len().saturating_sub(1 + offset);
    segments.get(index).copied().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::merchant::auth_writes::{
        admin_user_info, app_scope_ids_from_value, authorities_from_map,
        build_admin_ui_authorities_map,
    };

    #[test]
    fn staff_roles_are_the_seven_ts_values() {
        assert_eq!(STAFF_ROLES.len(), 7);
        assert_eq!(STAFF_ROLES[0], "GATEWAY_ADMIN");
        assert_eq!(STAFF_ROLES[6], "SUPPORT");
    }

    #[test]
    fn role_escalation_rules_match_the_ts_guard() {
        assert!(assert_grantable_staff_role(Some("SECURITY_ADMIN"), "FINANCE").is_ok());
        assert!(assert_grantable_staff_role(Some("FINANCE"), "FINANCE").is_ok());
        assert!(assert_grantable_staff_role(Some("COMPLIANCE"), "SUPPORT").is_ok());
        assert!(assert_grantable_staff_role(Some("COMPLIANCE"), "OPERATOR").is_ok());
        let error = assert_grantable_staff_role(Some("COMPLIANCE"), "FINANCE").expect_err("denied");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "ROLE_ESCALATION_FORBIDDEN");
        assert_eq!(
            error
                .details
                .as_ref()
                .and_then(|details| details.get("role")),
            Some(&json!("FINANCE"))
        );
    }

    #[test]
    fn authority_escalation_rules_match_the_ts_guard() {
        let held = vec!["user:write".to_owned(), "merchant:read".to_owned()];
        assert!(assert_grantable_authorities(&held, &["user:write".to_owned()]).is_ok());
        let error = assert_grantable_authorities(
            &held,
            &["user:write".to_owned(), "finance:write".to_owned()],
        )
        .expect_err("denied");
        assert_eq!(error.code, "AUTHORITY_ESCALATION_FORBIDDEN");
        assert_eq!(
            error
                .details
                .as_ref()
                .and_then(|details| details.get("authorities")),
            Some(&json!(["finance:write"]))
        );
        // `*` needs `*`.
        assert!(assert_grantable_authorities(&held, &["*".to_owned()]).is_err());
        let wildcard = vec!["*".to_owned()];
        assert!(assert_grantable_authorities(&wildcard, &["finance:write".to_owned()]).is_ok());
        assert!(assert_grantable_authorities(&wildcard, &["*".to_owned()]).is_ok());
    }

    #[test]
    fn activation_and_mfa_disable_are_maker_checker_changes() {
        assert!(!requires_user_approval(
            false, false, false, false, false, false, false
        ));
        assert!(requires_user_approval(
            true, false, false, false, false, false, false
        ));
        assert!(requires_user_approval(
            false, true, false, false, false, false, false
        ));
        assert!(requires_user_approval(
            false, false, true, false, false, false, false
        ));
        assert!(requires_user_approval(
            false, false, false, true, false, false, false
        ));
        assert!(requires_user_approval(
            false, false, false, false, true, false, false
        ));
        assert!(requires_user_approval(
            false, false, false, false, false, true, false
        ));
        assert!(requires_user_approval(
            false, false, false, false, false, false, true
        ));
        // A restrictive status change is applied directly.
        assert!(!requires_user_approval(
            false, false, false, false, false, false, false
        ));
    }

    #[test]
    fn user_create_body_is_strict_and_defaults_the_arrays() {
        let body = parse_user_create(Some(&json!({
            "email": "staff@example.com",
            "role": "COMPLIANCE",
        })))
        .expect("valid");
        assert_eq!(body.authorities_map, Vec::<String>::new());
        assert!(!body.is_maker);
        assert!(body.checklist.is_empty());

        let error = parse_user_create(Some(&json!({
            "email": "staff@example.com",
            "role": "COMPLIANCE",
            "authoritiesMap": ["merchant:read"],
            "phone": "0910001234",
        })))
        .expect_err("strict");
        assert_eq!(error.code, "INVALID_BODY");
        let codes: Vec<String> = error
            .details
            .as_ref()
            .and_then(Value::as_array)
            .map(|issues| {
                issues
                    .iter()
                    .filter_map(|issue| issue.get("code").and_then(Value::as_str))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        assert!(codes.contains(&"unrecognized_keys".to_owned()));

        assert!(parse_user_create(Some(&json!({
            "email": "not-an-email",
            "role": "COMPLIANCE",
        })))
        .is_err());
        assert!(parse_user_create(Some(&json!({
            "email": "staff@example.com",
            "role": "MERCHANT_ADMIN",
        })))
        .is_err());
        assert!(parse_user_create(Some(&json!({
            "email": "staff@example.com",
            "role": "COMPLIANCE",
            "checklist": ["NOT_A_CHECK"],
        })))
        .is_err());
    }

    #[test]
    fn profile_reason_and_base_version_are_validated() {
        let body = parse_user_create(Some(&json!({
            "email": "staff@example.com",
            "role": "COMPLIANCE",
            "fullName": "  Staff Member ",
            "locale": "ar",
        })))
        .expect("valid");
        assert_eq!(body.full_name.as_deref(), Some("Staff Member"));
        assert_eq!(body.locale.as_deref(), Some("ar"));
        assert!(parse_user_create(Some(&json!({
            "email": "staff@example.com",
            "role": "COMPLIANCE",
            "locale": "fr",
        })))
        .is_err());

        let patch = parse_user_patch(
            Some(&json!({"role": "OPERATOR", "reason": "rotation", "baseVersion": 7})),
            false,
            false,
        )
        .expect("valid");
        assert_eq!(patch.reason.as_deref(), Some("rotation"));
        assert_eq!(patch.base_version, Some(7));
        // Neither travels inside the executed payload.
        assert!(patch.payload.get("reason").is_none());
        assert!(patch.payload.get("baseVersion").is_none());
        assert!(parse_user_patch(Some(&json!({"baseVersion": 0})), false, false).is_err());
        assert!(parse_user_patch(Some(&json!({"baseVersion": "3"})), false, false).is_err());
        assert!(parse_user_patch(Some(&json!({"reason": "x"})), false, false).is_err());

        let user = AuthUser {
            id: Uuid::nil(),
            email: "staff@example.com".to_owned(),
            phone: None,
            status: "ACTIVE".to_owned(),
            role: "OPERATOR".to_owned(),
            merchant_id: None,
            password_hash: None,
            authorities_map: json!(["merchant:read"]),
            app_scope_ids: None,
            is_maker: false,
            is_checker: true,
            mfa_required: true,
            sessions_invalid_before: None,
        };
        let current = staff_user_version(&user);
        assert!(assert_staff_user_version(&user, None).is_ok());
        assert!(assert_staff_user_version(&user, Some(current)).is_ok());
        assert_eq!(
            assert_staff_user_version(&user, Some(current.wrapping_add(1)))
                .expect_err("stale")
                .status,
            409
        );
    }

    #[test]
    fn patch_payloads_carry_every_governed_field() {
        let whole = parse_user_patch(
            Some(&json!({
                "id": "abc",
                "role": "OPERATOR",
                "status": "ACTIVE",
                "isMaker": true,
                "isChecker": false,
                "mfaRequired": false,
                "checklist": ["SELECTION_REVIEWED"],
            })),
            true,
            true,
        )
        .expect("valid");
        assert_eq!(whole.payload.get("id"), Some(&json!("abc")));
        assert_eq!(whole.payload.get("isMaker"), Some(&json!(true)));
        assert_eq!(whole.payload.get("isChecker"), Some(&json!(false)));
        assert_eq!(whole.payload.get("mfaRequired"), Some(&json!(false)));
        assert_eq!(whole.payload.get("status"), Some(&json!("ACTIVE")));
        assert_eq!(whole.mfa_required, Some(false));

        // Without a checklist key the approval payload omits it.
        let bare = parse_user_patch(
            Some(&json!({"id": "abc", "status": "SUSPENDED"})),
            true,
            true,
        )
        .expect("valid");
        assert!(bare.payload.get("checklist").is_none());
        assert_eq!(bare.payload.get("status"), Some(&json!("SUSPENDED")));

        // PATCH /users/:id carries the same fields; the id still comes from the path.
        let filtered = parse_user_patch(
            Some(&json!({
                "role": "OPERATOR",
                "status": "SUSPENDED",
                "isMaker": true,
                "mfaRequired": true,
                "checklist": [],
            })),
            false,
            true,
        )
        .expect("valid");
        assert!(filtered.payload.get("id").is_none());
        assert_eq!(filtered.payload.get("isMaker"), Some(&json!(true)));
        assert_eq!(filtered.payload.get("mfaRequired"), Some(&json!(true)));
        assert_eq!(filtered.payload.get("status"), Some(&json!("SUSPENDED")));
        assert_eq!(filtered.payload.get("role"), Some(&json!("OPERATOR")));

        // A malformed MFA value is a validation error.
        assert!(parse_user_patch(Some(&json!({"mfaRequired": "yes"})), false, true).is_err());
        // Security fields are not accepted on the ungated shape.
        assert!(parse_user_patch(Some(&json!({"mfaRequired": false})), false, false).is_err());

        // The invite body defaults to no checklist.
        assert!(parse_user_invite(None).expect("empty").checklist.is_empty());
        assert!(parse_user_invite(Some(&json!({}))).is_ok());
        assert!(parse_user_invite(Some(&json!({"extra": 1}))).is_err());
    }

    #[test]
    fn the_by_id_patch_reads_the_id_from_the_last_path_segment() {
        assert_eq!(last_path_parameter("/internal/admin/users/abc", 0), "abc");
        assert_eq!(
            last_path_parameter("/internal/admin/users/abc/invite", 1),
            "abc"
        );
    }

    #[test]
    fn admin_accept_invitation_requires_twelve_characters_and_a_valid_phone() {
        let body = parse_admin_accept_invitation(Some(&json!({
            "token": "0123456789abcdef",
            "password": "012345678901",
            "phone": "+218 91-000-1234",
        })))
        .expect("valid");
        assert_eq!(body.phone.as_deref(), Some("+218 91-000-1234"));
        assert_eq!(normalize_admin_phone("+218 91-000-1234"), "+218910001234");
        assert!(parse_admin_accept_invitation(Some(&json!({
            "token": "0123456789abcdef",
            "password": "short",
        })))
        .is_err());
        assert!(parse_admin_accept_invitation(Some(&json!({
            "token": "0123456789abcdef",
            "password": "012345678901",
            "phone": "abc",
        })))
        .is_err());
        assert!(phone_shape("0910001234"));
        assert!(!phone_shape("12345"));
    }

    #[test]
    fn admin_projection_includes_ui_keys() {
        let map = build_admin_ui_authorities_map(&["user:write".to_owned()]);
        assert_eq!(map.get("user:write"), Some(&json!(true)));
        assert_eq!(map.get("users_admin.propose"), Some(&json!(true)));
        let user = AuthUser {
            id: Uuid::nil(),
            email: "alice@example.com".to_owned(),
            phone: None,
            status: "ACTIVE".to_owned(),
            role: "COMPLIANCE".to_owned(),
            merchant_id: None,
            password_hash: Some("hash".to_owned()),
            authorities_map: json!(["user:write"]),
            app_scope_ids: None,
            is_maker: true,
            is_checker: false,
            mfa_required: true,
            sessions_invalid_before: None,
        };
        let info = admin_user_info(&user, &authorities_from_map(&user.authorities_map));
        assert_eq!(info["name"], "alice");
        assert_eq!(info["username"], "alice@example.com");
        assert_eq!(info["authoritiesMap"]["users_admin.propose"], json!(true));
        assert!(app_scope_ids_from_value(user.app_scope_ids.as_ref()).is_empty());
    }

    #[test]
    fn path_parameter_extraction_matches_the_templates() {
        assert_eq!(
            last_path_parameter("/internal/admin/users/abc/invite", 1),
            "abc"
        );
        assert_eq!(last_path_parameter("/internal/admin/users/abc", 0), "abc");
        assert_eq!(last_path_parameter("/internal/admin/users", 3), "");
        assert!(is_invite_id("abc-123"));
        assert!(!is_invite_id("abc/123"));
    }

    #[test]
    fn invitation_completion_requires_a_password() {
        let mut user = AuthUser {
            id: Uuid::nil(),
            email: "alice@example.com".to_owned(),
            phone: None,
            status: "INVITED".to_owned(),
            role: "COMPLIANCE".to_owned(),
            merchant_id: None,
            password_hash: None,
            authorities_map: json!([]),
            app_scope_ids: None,
            is_maker: false,
            is_checker: false,
            mfa_required: true,
            sessions_invalid_before: None,
        };
        assert_eq!(
            assert_staff_invitation_completed(&user)
                .expect_err("pending")
                .code,
            "USER_INVITATION_PENDING"
        );
        user.password_hash = Some("$2b$12$x".to_owned());
        assert!(assert_staff_invitation_completed(&user).is_ok());
        user.email = "alice@pending.payment-gateway.local".to_owned();
        assert!(assert_staff_invitation_completed(&user).is_err());
        user.mfa_required = false;
        assert!(assert_staff_invitation_completed(&user).is_ok());
    }

    #[test]
    fn invite_uses_the_shared_optional_helpers() {
        assert!(!optional_bool(
            &Map::new(),
            "isMaker",
            false,
            &mut Issues::default()
        ));
        let mut issues = Issues::default();
        let values = string_array(
            &json!({"authoritiesMap": ["a", "b"]})
                .as_object()
                .cloned()
                .unwrap_or_default(),
            "authoritiesMap",
            60,
            &mut issues,
        )
        .unwrap_or_default();
        assert_eq!(values, vec!["a".to_owned(), "b".to_owned()]);
        assert!(issues.finish().is_ok());
        // `iso_naive` keeps the JS three-digit milliseconds.
        assert_eq!(
            iso_naive(
                chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
                    .and_then(|date| date.and_hms_milli_opt(1, 2, 3, 45))
                    .expect("date")
            ),
            "2026-11-28T01:02:03.045Z"
        );
    }

    #[test]
    fn a_repeated_activation_request_is_not_a_change() {
        let user = AuthUser {
            id: Uuid::nil(),
            email: "o@pg.dev".to_owned(),
            phone: None,
            status: "INVITED".to_owned(),
            role: "OPERATOR".to_owned(),
            merchant_id: None,
            password_hash: Some("$2b$12$x".to_owned()),
            authorities_map: json!(["user:read", "merchant:read"]),
            app_scope_ids: None,
            is_maker: false,
            is_checker: false,
            mfa_required: true,
            sessions_invalid_before: None,
        };
        let activation = parse_user_patch(
            Some(&json!({"status": "ACTIVE", "checklist": ["SELECTION_REVIEWED"]})),
            false,
            true,
        )
        .expect("valid");
        assert!(user_patch_changes_anything(&user, &activation));

        let already_active = AuthUser {
            status: "ACTIVE".to_owned(),
            ..user.clone()
        };
        assert!(!user_patch_changes_anything(&already_active, &activation));

        let same_access = parse_user_patch(
            Some(&json!({
                "role": "OPERATOR",
                "isMaker": false,
                "isChecker": false,
                "mfaRequired": true,
                "authoritiesMap": ["merchant:read", "user:read"]
            })),
            false,
            true,
        )
        .expect("valid");
        assert!(!user_patch_changes_anything(&user, &same_access));

        let different_authorities = parse_user_patch(
            Some(&json!({"authoritiesMap": ["user:read", "finance:write"]})),
            false,
            true,
        )
        .expect("valid");
        assert!(user_patch_changes_anything(&user, &different_authorities));
    }
}
