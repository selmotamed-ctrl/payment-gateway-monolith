//! Asymmetric sessions and refresh-token rotation (`E-SEC-01`, `E-SEC-02`).
//!
//! | Route | Purpose |
//! | :--- | :--- |
//! | `POST /internal/admin/auth/refresh` | Rotate an admin refresh token or bootstrap a family |
//! | `POST /internal/merchant/auth/refresh` | Rotate a merchant refresh token or bootstrap a family |
//!
//! Both routes share one handler. The presented refresh token is the credential (the route is
//! `Authn::None`); an alternative bootstrap path accepts an already-authenticated session bearer
//! token when no refresh token exists yet. That is what lets the admin login response (owned by
//! `admin_writes/users.rs`) adopt refresh rotation without changing its DTO: the portal calls
//! `POST /internal/admin/auth/refresh` once with its session token and receives the first refresh
//! token. Merchant login responses return one directly.
//!
//! Security properties:
//!
//! - only a SHA-256 digest of each refresh token is stored (`refresh_token_families`), so a
//!   database reader cannot replay it;
//! - the family row is locked (`SELECT … FOR UPDATE`) and updated with an optimistic guard on the
//!   presented hash, so two concurrent rotations cannot both succeed;
//! - presenting any retired token revokes the whole family (`REFRESH_TOKEN_REUSED`);
//! - `allSessions: true` revokes every other family of the user ("log out other devices");
//! - the session is re-issued only for the channel of the route and only for an `ACTIVE` user of
//!   that channel, after `sessionsInvalidBefore`.
//!
//! ## MFA continuity
//!
//! `refresh_token_families.mfa_completed` records whether the issuing login completed MFA, so a
//! rotated session preserves the second factor instead of forcing an MFA account to sign in again.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use chrono::{DateTime, Duration, Utc};
use ntex::http::StatusCode;
use ntex::web::types::Payload;
use ntex::web::HttpRequest;
use pg_domain_auth::{
    generate_refresh_token, hash_refresh_token, is_api_token, parse_refresh_token, Channel,
    Principal, RefreshFamilyState, RefreshRotationOutcome,
};
use pg_http::limits::MAX_JSON_BODY_BYTES_DEFAULT;
use pg_http::{ApiError, Authn, BodyRule, Channel as HttpChannel, Policy, RateClass};
use serde_json::{json, Value};
use sqlx::Row;
use uuid::Uuid;

use crate::http;
use crate::routes::common::json_response;
use crate::routes::merchant::auth_writes::{
    actor_for_user, audit_standalone, body_object, build_admin_session, build_merchant_session,
    load_user_by_id, optional_bool, optional_string, read_body, reject_unknown, status_is_merchant,
    string_len, Issues,
};
use crate::routes::{CustomHandler, Handler, HandlerFuture, MountedRoute, PrincipalGuard};
use crate::state::AppState;

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    vec![
        mounted(
            "/internal/merchant/auth/refresh",
            HttpChannel::Merchant,
            "core-back/api/internal/merchant.ts (E-SEC-02)",
            refresh_merchant_handler,
        ),
        mounted(
            "/internal/admin/auth/refresh",
            HttpChannel::Admin,
            "core-back/api/internal/admin.ts (E-SEC-02)",
            refresh_admin_handler,
        ),
    ]
}

fn mounted(path: &str, channel: HttpChannel, origin: &str, handler: CustomHandler) -> MountedRoute {
    MountedRoute {
        policy: Policy::new("POST", path, channel, Authn::None, origin)
            .rate_class(RateClass::Auth)
            .body(BodyRule::Json {
                limit: MAX_JSON_BODY_BYTES_DEFAULT,
            }),
        handler: Handler::Custom(handler),
        guard: PrincipalGuard::None,
    }
}

/* ------------------------------------------------------------------- body */

#[derive(Debug, Default)]
struct RefreshBody {
    refresh_token: Option<String>,
    all_sessions: bool,
}

fn parse_refresh_body(body: Option<&Value>) -> Result<RefreshBody, ApiError> {
    let mut issues = Issues::default();
    let map = body_object(body, &mut issues);
    let mut refresh_token = None;
    let mut all_sessions = false;
    if let Some(map) = map {
        reject_unknown(map, &["refreshToken", "allSessions"], &mut issues);
        refresh_token = optional_string(map, "refreshToken", &mut issues)
            .filter(|value| string_len(value, "refreshToken", Some(16), Some(512), &mut issues));
        all_sessions = optional_bool(map, "allSessions", false, &mut issues);
    }
    issues.finish()?;
    Ok(RefreshBody {
        refresh_token,
        all_sessions,
    })
}

/* ---------------------------------------------------------------- handlers */

fn refresh_merchant_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move { handle(state, request, payload, Channel::Merchant).await })
}

fn refresh_admin_handler<'a>(
    state: &'a AppState,
    request: &'a HttpRequest,
    _principal: Option<&'a Principal>,
    payload: Payload,
) -> HandlerFuture<'a> {
    Box::pin(async move { handle(state, request, payload, Channel::Admin).await })
}

async fn handle(
    state: &AppState,
    request: &HttpRequest,
    payload: Payload,
    channel: Channel,
) -> ntex::web::HttpResponse {
    let body = match read_body(request, payload).await {
        Ok(body) => body,
        Err(error) => return http::error_response(request, error),
    };
    match refresh(state, request, body, channel).await {
        Ok(value) => json_response(StatusCode::OK, &value),
        Err(error) => http::error_response(request, error),
    }
}

async fn refresh(
    state: &AppState,
    request: &HttpRequest,
    body: Option<Value>,
    channel: Channel,
) -> Result<Value, ApiError> {
    if !state.auth.refresh_tokens_enabled() {
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::refresh_disabled(),
        ));
    }
    let body = parse_refresh_body(body.as_ref())?;
    let now = Utc::now();
    match body.refresh_token {
        Some(token) => rotate_family(state, request, &token, channel, body.all_sessions, now).await,
        None => bootstrap_family(state, request, channel, now).await,
    }
}

/* ---------------------------------------------------------------- rotation */

async fn rotate_family(
    state: &AppState,
    request: &HttpRequest,
    presented: &str,
    channel: Channel,
    all_sessions: bool,
    now: DateTime<Utc>,
) -> Result<Value, ApiError> {
    let family_id = parse_refresh_token(presented).map_err(crate::auth::api_error)?;
    let presented_hash = hash_refresh_token(presented);
    // Publish/refresh the signing key before the family row is touched; the process needs it only
    // to mint the replacement access token, but doing it before the transaction keeps the pooled
    // connection count at one while the row lock is held.
    state.auth.initialize_session_signing().await?;
    let mut tx = state
        .pools
        .main
        .begin()
        .await
        .map_err(crate::routes::common::database_error)?;
    let row = sqlx::query(
        "SELECT id, user_id, active_token_id, retired_token_ids, device_hash, revoked,
                expires_at, created_at, mfa_completed
           FROM refresh_token_families
          WHERE id = $1
          FOR UPDATE",
    )
    .bind(family_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    let Some(row) = row else {
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::refresh_token_invalid(),
        ));
    };
    let user_id: Uuid = row
        .try_get("user_id")
        .map_err(crate::routes::common::database_error)?;
    let active_token_id: String = row
        .try_get("active_token_id")
        .map_err(crate::routes::common::database_error)?;
    let retired: Value = row
        .try_get("retired_token_ids")
        .map_err(crate::routes::common::database_error)?;
    let device_hash: Option<String> = row
        .try_get("device_hash")
        .map_err(crate::routes::common::database_error)?;
    let revoked: bool = row
        .try_get("revoked")
        .map_err(crate::routes::common::database_error)?;
    let mfa_completed: bool = row
        .try_get("mfa_completed")
        .map_err(crate::routes::common::database_error)?;
    let expires_at: DateTime<Utc> = row
        .try_get("expires_at")
        .map_err(crate::routes::common::database_error)?;
    let created_at: DateTime<Utc> = row
        .try_get("created_at")
        .map_err(crate::routes::common::database_error)?;
    if revoked {
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::refresh_token_revoked(),
        ));
    }
    if now >= expires_at {
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::refresh_token_invalid(),
        ));
    }

    let mut family = RefreshFamilyState::start(
        family_id.to_string(),
        user_id.to_string(),
        active_token_id.clone(),
        device_hash,
        expires_at,
    );
    family.retired_token_ids = match retired {
        Value::Array(entries) => entries
            .into_iter()
            .filter_map(|entry| entry.as_str().map(str::to_owned))
            .collect::<BTreeSet<String>>(),
        _ => BTreeSet::new(),
    };

    let next_token = generate_refresh_token(&family_id.to_string());
    let next_hash = hash_refresh_token(&next_token);
    let outcome = match family.rotate(&presented_hash, next_hash.clone(), None, now) {
        Ok(outcome) => outcome,
        Err(error) => {
            // A revoked/expired family is a 401 with a stable code; other failures are "invalid".
            return Err(crate::auth::api_error(
                if error.code == pg_domain_auth::codes::SESSION_REVOKED {
                    pg_domain_auth::AuthError::refresh_token_revoked()
                } else {
                    pg_domain_auth::AuthError::refresh_token_invalid()
                },
            ));
        }
    };

    match outcome {
        RefreshRotationOutcome::ReuseDetectedRevokedFamily => {
            // Replaying a rotated token is treated as theft: the whole family dies.
            sqlx::query(
                "UPDATE refresh_token_families
                    SET revoked = TRUE, updated_at = $2
                  WHERE id = $1",
            )
            .bind(family_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
            tx.commit()
                .await
                .map_err(crate::routes::common::database_error)?;
            audit(
                state,
                request,
                user_id,
                "AUTH_REFRESH_TOKEN_REUSED",
                &family_id.to_string(),
                json!({ "outcome": "REUSE_DETECTED_FAMILY_REVOKED" }),
            )
            .await;
            return Err(crate::auth::api_error(
                pg_domain_auth::AuthError::refresh_token_reused(),
            ));
        }
        RefreshRotationOutcome::Rotated { .. } => {}
    }

    // Bound the retired list: reuse detection only needs the recent window, and a long-lived
    // sliding family must not grow its row without limit.
    let retired_json = json!(family
        .retired_token_ids
        .iter()
        .rev()
        .take(256)
        .cloned()
        .collect::<Vec<_>>());
    // Sliding refresh window: each rotation extends the family by the configured TTL, matching
    // the `refreshTokenExpiresInSeconds` returned to the client.
    let next_expiry = now + Duration::seconds(state.auth.refresh_ttl_seconds());
    let updated = sqlx::query(
        "UPDATE refresh_token_families
            SET active_token_id = $3, retired_token_ids = $4, updated_at = $5, expires_at = $6
          WHERE id = $1 AND active_token_id = $2 AND revoked = FALSE",
    )
    .bind(family_id)
    .bind(&active_token_id)
    .bind(&next_hash)
    .bind(&retired_json)
    .bind(now.naive_utc())
    .bind(next_expiry.naive_utc())
    .execute(&mut *tx)
    .await
    .map_err(crate::routes::common::database_error)?;
    if updated.rows_affected() != 1 {
        // A concurrent rotation won the row; the presented token is now retired.
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::refresh_token_reused(),
        ));
    }
    tx.commit()
        .await
        .map_err(crate::routes::common::database_error)?;

    // The user is read after the row is committed: an invalid user still burns the rotation, which
    // is safer than leaving a rotating family around while the account is suspended.
    let Some(user) = load_user_by_id(&state.pools.main, user_id).await? else {
        revoke_family(state, family_id, now).await?;
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::refresh_token_invalid(),
        ));
    };
    if let Err(error) = assert_channel_user(&user, channel) {
        revoke_family(state, family_id, now).await?;
        return Err(error);
    }
    if let Some(invalid_before) = user.sessions_invalid_before {
        if invalid_before > created_at {
            revoke_family(state, family_id, now).await?;
            return Err(crate::auth::api_error(
                pg_domain_auth::AuthError::refresh_token_revoked(),
            ));
        }
    }

    // The family records whether the login that created it completed MFA, so a rotated session
    // preserves the second factor instead of forcing an MFA account to sign in again.
    let mut session = match channel {
        Channel::Merchant => build_merchant_session(state, &user, mfa_completed)?,
        _ => build_admin_session(state, &user, mfa_completed)?,
    };
    if all_sessions {
        // Best effort: a failure here must not discard the token that was already rotated, else
        // the client would hold a retired token and be locked out.
        if let Err(error) = revoke_other_families(&state.pools.main, user.id, family_id, now).await
        {
            tracing::warn!(
                code = %error.code,
                "refresh rotation succeeded but revoking the other families failed"
            );
        }
    }
    append_refresh_token(&mut session, next_token, state.auth.refresh_ttl_seconds());
    audit(
        state,
        request,
        user_id,
        "AUTH_REFRESH_TOKEN_ROTATED",
        &family_id.to_string(),
        json!({ "allSessions": all_sessions }),
    )
    .await;
    Ok(session)
}

/* --------------------------------------------------------------- bootstrap */

/// Start a refresh-token family from an already-authenticated session bearer token.
///
/// This is the documented adoption path for the admin portal (whose login response is owned by a
/// different module) and a recovery path for a client that lost its refresh token but still holds
/// a valid session.
async fn bootstrap_family(
    state: &AppState,
    request: &HttpRequest,
    channel: Channel,
    now: DateTime<Utc>,
) -> Result<Value, ApiError> {
    let token = crate::auth::bearer_token(request.headers())
        .ok_or_else(|| crate::auth::api_error(pg_domain_auth::AuthError::auth_required()))?;
    if is_api_token(&token) {
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::auth_required(),
        ));
    }
    let principal = state.auth.authenticate_request(request, now).await?;
    let Some(user_id) = principal
        .user_id
        .as_deref()
        .and_then(|value| Uuid::parse_str(value).ok())
    else {
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::auth_required(),
        ));
    };
    let verified = state
        .auth
        .verify_session_claims(&token, now)
        .map_err(|_| crate::auth::api_error(pg_domain_auth::AuthError::session_invalid()))?;
    let Some(user) = load_user_by_id(&state.pools.main, user_id).await? else {
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::session_user_missing(),
        ));
    };
    assert_channel_user(&user, channel)?;
    if !verified.channel.is_some_and(|minted| minted == channel) {
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::session_audience_invalid(
                "The session token was not issued for this channel",
            ),
        ));
    }
    let session = match channel {
        Channel::Merchant => {
            crate::routes::merchant::auth_writes::issue_merchant_session(
                state,
                &user,
                verified.claims.mfa,
            )
            .await?
        }
        _ => {
            crate::routes::merchant::auth_writes::issue_admin_session(
                state,
                &user,
                verified.claims.mfa,
            )
            .await?
        }
    };
    audit(
        state,
        request,
        user_id,
        "AUTH_REFRESH_FAMILY_BOOTSTRAPPED",
        &user_id.to_string(),
        json!({ "channel": channel_name(channel) }),
    )
    .await;
    Ok(session)
}

/* ----------------------------------------------------------------- helpers */

fn channel_name(channel: Channel) -> &'static str {
    match channel {
        Channel::Admin => "ADMIN",
        Channel::Merchant => "MERCHANT",
        Channel::Checkout => "CHECKOUT",
        Channel::Sandbox => "SANDBOX",
    }
}

fn assert_channel_user(
    user: &crate::routes::merchant::auth_writes::AuthUser,
    channel: Channel,
) -> Result<(), ApiError> {
    if user.status != "ACTIVE" {
        return Err(ApiError::new(
            403,
            "ACCOUNT_NOT_ACTIVE",
            "The account is not active",
        ));
    }
    let merchant_user = user.merchant_id.is_some() && status_is_merchant(&user.role);
    match channel {
        Channel::Merchant if merchant_user => Ok(()),
        Channel::Merchant => Err(crate::auth::api_error(
            pg_domain_auth::AuthError::merchant_principal_required(),
        )),
        Channel::Admin if user.merchant_id.is_none() && !status_is_merchant(&user.role) => Ok(()),
        Channel::Admin => Err(crate::auth::api_error(
            pg_domain_auth::AuthError::staff_principal_required(),
        )),
        _ => Err(crate::auth::api_error(
            pg_domain_auth::AuthError::session_audience_invalid(
                "Refresh tokens are only issued for the admin and merchant channels",
            ),
        )),
    }
}

fn append_refresh_token(session: &mut Value, token: String, ttl_seconds: i64) {
    if let Value::Object(map) = session {
        map.insert("refreshToken".to_owned(), Value::String(token));
        map.insert(
            "refreshTokenExpiresInSeconds".to_owned(),
            json!(ttl_seconds),
        );
        map.insert("refreshTokenRotated".to_owned(), Value::Bool(true));
    }
}

async fn revoke_family(
    state: &AppState,
    family_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    sqlx::query("UPDATE refresh_token_families SET revoked = TRUE, updated_at = $2 WHERE id = $1")
        .bind(family_id)
        .bind(now.naive_utc())
        .execute(&state.pools.main)
        .await
        .map_err(crate::routes::common::database_error)?;
    Ok(())
}

/// "Log out other devices": revoke every other family of `user_id`.
pub(crate) async fn revoke_other_families(
    pool: &sqlx::PgPool,
    user_id: Uuid,
    keep_family: Uuid,
    now: DateTime<Utc>,
) -> Result<u64, ApiError> {
    let result = sqlx::query(
        "UPDATE refresh_token_families
            SET revoked = TRUE, updated_at = $2
          WHERE user_id = $1 AND id <> $3 AND revoked = FALSE",
    )
    .bind(user_id)
    .bind(now.naive_utc())
    .bind(keep_family)
    .execute(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    Ok(result.rows_affected())
}

/// Revoke every refresh family of a user (the durable half of `logout everywhere`).
///
/// The logout route keeps working without this; it is exported so a future `logout?allDevices=true`
/// handler can call it instead of duplicating the SQL.
#[allow(dead_code)]
pub(crate) async fn revoke_all_families(
    pool: &sqlx::PgPool,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<u64, ApiError> {
    let result = sqlx::query(
        "UPDATE refresh_token_families
            SET revoked = TRUE, updated_at = $2
          WHERE user_id = $1 AND revoked = FALSE",
    )
    .bind(user_id)
    .bind(now.naive_utc())
    .execute(pool)
    .await
    .map_err(crate::routes::common::database_error)?;
    Ok(result.rows_affected())
}

async fn audit(
    state: &AppState,
    request: &HttpRequest,
    user_id: Uuid,
    action: &str,
    entity_id: &str,
    after: Value,
) {
    let Some(user) = load_user_by_id(&state.pools.main, user_id)
        .await
        .ok()
        .flatten()
    else {
        return;
    };
    let mut actor = actor_for_user(user.id, &user.role, Some(user.email.as_str()));
    actor.merchant_id = user.merchant_id;
    actor.client_ip = crate::http::client_ip(request);
    actor.user_agent = request
        .headers()
        .get("user-agent")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    if let Err(error) = audit_standalone(
        state,
        &actor,
        action,
        "refresh_token_family",
        entity_id,
        Value::Null,
        after,
    )
    .await
    {
        tracing::warn!(code = %error.code, "refresh-token audit write failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_body_is_strict_and_accepts_a_bootstrap_request() {
        let body = json!({ "refreshToken": "rt_0190a4c2-7d6a-7d5e-9c1f-3c0f0e2b7a11_abcdefghijklmnopqrstuvwx" });
        let parsed = parse_refresh_body(Some(&body)).expect("token body");
        assert!(parsed.refresh_token.is_some());
        assert!(!parsed.all_sessions);

        let parsed =
            parse_refresh_body(Some(&json!({ "allSessions": true }))).expect("bootstrap body");
        assert!(parsed.refresh_token.is_none());
        assert!(parsed.all_sessions);

        // Unknown keys and an empty token are refused like every zod schema.
        assert!(parse_refresh_body(Some(&json!({ "token": "x" }))).is_err());
        assert!(parse_refresh_body(Some(&json!({ "refreshToken": "short" }))).is_err());
        // An empty object is the bootstrap request; it is only useful with a bearer token.
        assert!(parse_refresh_body(Some(&json!({}))).is_ok());
        assert!(parse_refresh_body(None).is_err());
    }

    #[test]
    fn a_rotated_response_carries_the_new_token_and_ttl() {
        let mut session = json!({ "token": "jwt", "expiresInSeconds": 43_200 });
        append_refresh_token(&mut session, "rt_family_secret".to_owned(), 2_592_000);
        assert_eq!(session["refreshToken"].as_str(), Some("rt_family_secret"));
        assert_eq!(
            session["refreshTokenExpiresInSeconds"].as_i64(),
            Some(2_592_000)
        );
        assert_eq!(session["refreshTokenRotated"].as_bool(), Some(true));
        assert_eq!(session["token"].as_str(), Some("jwt"));
    }
}
