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
    actor_for_user, audit_standalone, body_object, build_admin_session_for_family,
    build_merchant_session_for_family, load_user_by_id, optional_bool, optional_string, read_body,
    reject_unknown, status_is_merchant, string_len, Issues,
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
    device_hash: Option<String>,
}

fn parse_refresh_body(body: Option<&Value>) -> Result<RefreshBody, ApiError> {
    let mut issues = Issues::default();
    let map = body_object(body, &mut issues);
    let mut refresh_token = None;
    let mut all_sessions = false;
    let mut device_hash = None;
    if let Some(map) = map {
        reject_unknown(
            map,
            &["refreshToken", "allSessions", "deviceHash"],
            &mut issues,
        );
        refresh_token = optional_string(map, "refreshToken", &mut issues)
            .filter(|value| string_len(value, "refreshToken", Some(16), Some(512), &mut issues));
        all_sessions = optional_bool(map, "allSessions", false, &mut issues);
        device_hash = optional_string(map, "deviceHash", &mut issues)
            .filter(|value| string_len(value, "deviceHash", Some(16), Some(256), &mut issues));
    }
    issues.finish()?;
    Ok(RefreshBody {
        refresh_token,
        all_sessions,
        device_hash,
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
        Some(token) => {
            rotate_family(
                state,
                request,
                &token,
                channel,
                body.all_sessions,
                body.device_hash.as_deref(),
                now,
            )
            .await
        }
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
    presented_device_hash: Option<&str>,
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
                expires_at, updated_at, mfa_completed, created_at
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
    let updated_at: DateTime<Utc> = row
        .try_get("updated_at")
        .map_err(crate::routes::common::database_error)?;
    let family_created_at: DateTime<Utc> = row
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
    let outcome = match family.rotate(
        &presented_hash,
        next_hash.clone(),
        presented_device_hash,
        now,
    ) {
        Ok(outcome) => outcome,
        Err(error) => {
            if error.code == pg_domain_auth::codes::SESSION_REVOKED {
                // Device-binding mismatch revoked the family in memory; persist it before the
                // transaction rolls back so the stolen refresh token cannot be retried.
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
                return Err(crate::auth::api_error(
                    pg_domain_auth::AuthError::refresh_token_revoked(),
                ));
            }
            // An expired family is a 401 with a stable code; other failures are "invalid".
            return Err(crate::auth::api_error(
                pg_domain_auth::AuthError::refresh_token_invalid(),
            ));
        }
    };

    match outcome {
        RefreshRotationOutcome::ReuseDetectedRevokedFamily => {
            // Replaying a rotated token is treated as theft: the whole family dies, every other
            // refresh family of the user is revoked and every existing access session is cut off.
            sqlx::query(
                "UPDATE refresh_token_families
                    SET revoked = TRUE, updated_at = $2
                  WHERE user_id = $1",
            )
            .bind(user_id)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
            sqlx::query(
                "UPDATE users SET sessions_invalid_before = $2, updated_at = $3 WHERE id = $1",
            )
            .bind(user_id)
            .bind(now)
            .bind(now.naive_utc())
            .execute(&mut *tx)
            .await
            .map_err(crate::routes::common::database_error)?;
            tx.commit()
                .await
                .map_err(crate::routes::common::database_error)?;
            // Publish the new cutoff synchronously so a Sandbox mirror cannot keep accepting the
            // stolen family's access sessions from a stale shared snapshot.
            state.auth.publish_user_context(user_id, now).await;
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
    if all_sessions {
        // "Log out other devices" is part of the rotation transaction: if cutting off the other
        // sessions or revoking their refresh families fails, the whole rotation rolls back and no
        // replacement session is issued (never fail open while claiming all sessions were cut off).
        // Truncate to the millisecond precision of the timestamp(3) columns so the stored cutoff,
        // family `updated_at` and replacement token issue time compare consistently.
        let cutoff = DateTime::<Utc>::from_timestamp_millis(now.timestamp_millis()).unwrap_or(now);
        let cutoff_update = sqlx::query(
            "UPDATE users
                SET sessions_invalid_before = GREATEST(COALESCE(sessions_invalid_before, $2), $2),
                    updated_at = $3
              WHERE id = $1",
        )
        .bind(user_id)
        .bind(cutoff)
        .bind(cutoff.naive_utc())
        .execute(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
        if cutoff_update.rows_affected() != 1 {
            return Err(crate::auth::api_error(
                pg_domain_auth::AuthError::session_user_missing(),
            ));
        }
        sqlx::query(
            "UPDATE refresh_token_families
                SET revoked = TRUE, updated_at = $2
              WHERE user_id = $1 AND id <> $3 AND revoked = FALSE",
        )
        .bind(user_id)
        .bind(cutoff.naive_utc())
        .bind(family_id)
        .execute(&mut *tx)
        .await
        .map_err(crate::routes::common::database_error)?;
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
    if channel == Channel::Merchant {
        let Some(merchant_id) = user.merchant_id else {
            revoke_all_families(&state.pools.main, user.id, now).await?;
            state.auth.publish_user_context(user.id, now).await;
            return Err(crate::auth::api_error(
                pg_domain_auth::AuthError::merchant_not_active("MISSING"),
            ));
        };
        let merchant_status = pg_db::merchant_status(&state.pools.main, merchant_id)
            .await
            .map_err(crate::auth::db_error)?;
        if merchant_status.as_deref() != Some("ACTIVE") {
            // A suspended or closed merchant must not keep a refresh family alive across
            // reinstatement: revocation is persisted now and the rotation is refused.
            revoke_all_families(&state.pools.main, user.id, now).await?;
            state.auth.publish_user_context(user.id, now).await;
            return Err(crate::auth::api_error(
                pg_domain_auth::AuthError::merchant_not_active(
                    merchant_status.as_deref().unwrap_or("MISSING"),
                ),
            ));
        }
    }
    // Idle timeout applies to refresh rotation as well: an attacker holding a stolen refresh
    // token cannot revive a session that has been idle beyond the channel policy. A family also
    // has a hard absolute lifetime so sliding rotation can never extend a session forever.
    let refresh_policy = pg_domain_auth::SessionLifecyclePolicy::for_channel(channel);
    let last_activity_at: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_activity_at FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&state.pools.main)
            .await
            .map_err(crate::routes::common::database_error)?;
    let last_activity = last_activity_at.unwrap_or(updated_at);
    if (now - last_activity).num_seconds() > refresh_policy.idle_timeout_seconds {
        revoke_family(state, family_id, now).await?;
        state.auth.publish_user_context(user.id, now).await;
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::session_revoked(
                "The session expired after inactivity; sign in again",
            ),
        ));
    }
    const REFRESH_ABSOLUTE_LIFETIME_SECONDS: i64 = 90 * 24 * 60 * 60;
    if (now - family_created_at).num_seconds() > REFRESH_ABSOLUTE_LIFETIME_SECONDS {
        revoke_family(state, family_id, now).await?;
        state.auth.publish_user_context(user.id, now).await;
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::session_revoked(
                "The refresh session reached its absolute lifetime; sign in again",
            ),
        ));
    }
    if let Some(invalid_before) = user.sessions_invalid_before {
        // `updated_at` advances on every rotation: a family rotated at/after a logout-everywhere
        // cutoff (the replacement session) stays valid, while a family untouched since a password
        // reset or a cutoff elsewhere is revoked. For an allSessions rotation this family was just
        // stamped at `now` in the same transaction as the new cutoff, so compare against `now`.
        let comparison = if all_sessions { now } else { updated_at };
        if invalid_before.timestamp_millis() > comparison.timestamp_millis() {
            revoke_family(state, family_id, now).await?;
            return Err(crate::auth::api_error(
                pg_domain_auth::AuthError::refresh_token_revoked(),
            ));
        }
    }

    let mut user = user;
    if all_sessions {
        // Reload after the committed cutoff so the replacement session/snapshot reflects the new
        // cutoff, then publish it synchronously before returning the new session.
        user = load_user_by_id(&state.pools.main, user_id)
            .await?
            .ok_or_else(|| {
                crate::auth::api_error(pg_domain_auth::AuthError::session_user_missing())
            })?;
        state.auth.publish_user_context(user.id, now).await;
    }
    // The family records whether the login that created it completed MFA, so a rotated session
    // preserves the second factor instead of forcing an MFA account to sign in again.
    let mut session = match channel {
        Channel::Merchant => {
            build_merchant_session_for_family(state, &user, mfa_completed, Some(family_id))?
        }
        _ => build_admin_session_for_family(state, &user, mfa_completed, Some(family_id))?,
    };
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
    // Refresh extends the session window: republish the authoritative Live auth context so the
    // Sandbox mirror snapshot stays fresh for the new access token lifetime.
    state.auth.publish_user_context(user.id, now).await;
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
    let verified = match crate::auth::verified_session_from_request(request) {
        Some(verified) => verified,
        None => state
            .auth
            .verify_session_claims(&token, now)
            .map_err(|_| crate::auth::api_error(pg_domain_auth::AuthError::session_invalid()))?,
    };
    let Some(user) = load_user_by_id(&state.pools.main, user_id).await? else {
        return Err(crate::auth::api_error(
            pg_domain_auth::AuthError::session_user_missing(),
        ));
    };
    assert_channel_user(&user, channel)?;
    if channel == Channel::Merchant {
        let Some(merchant_id) = user.merchant_id else {
            return Err(crate::auth::api_error(
                pg_domain_auth::AuthError::merchant_not_active("MISSING"),
            ));
        };
        let status = pg_db::merchant_status(&state.pools.main, merchant_id)
            .await
            .map_err(crate::auth::db_error)?;
        if status.as_deref() != Some("ACTIVE") {
            return Err(crate::auth::api_error(
                pg_domain_auth::AuthError::merchant_not_active(
                    status.as_deref().unwrap_or("MISSING"),
                ),
            ));
        }
    }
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
    use std::sync::Arc;
    use std::time::Instant;

    use pg_domain_auth::ExecutionPlane;
    use pg_redis::auth_state::MemoryAuthStateStore;

    use crate::auth::AuthService;
    use crate::config::CoreConfig;
    use crate::state::{AppState, LeaderProbe, Pools};
    use crate::workers::WorkerRegistry;

    const TEST_MASTER: &str = "auth-v2-test-master-key-0123456789";

    async fn test_state() -> Option<(AppState, sqlx::PgPool)> {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| {
                "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test".to_owned()
            });
        let pool = match sqlx::postgres::PgPoolOptions::new()
            .max_connections(4)
            .connect(&url)
            .await
        {
            Ok(pool) => pool,
            Err(error) => {
                if std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1") {
                    panic!("REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {url}: {error}");
                }
                eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
                return None;
            }
        };
        let state = AppState {
            config: Arc::new(CoreConfig::for_tests(&url, TEST_MASTER)),
            pools: Pools {
                main: pool.clone(),
                worker: None,
                audit: None,
                log: None,
                leader: None,
            },
            auth: AuthService::with_auth_state(
                pool.clone(),
                TEST_MASTER.to_owned(),
                ExecutionPlane::Live,
                Arc::new(MemoryAuthStateStore::default()),
            ),
            leader: None,
            leader_probe: parking_lot::RwLock::new(LeaderProbe::default()),
            workers: WorkerRegistry::new(),
            log_sink: None,
            checkout: crate::routes::checkout::service::CheckoutPorts::new(pool.clone()),
            started_at: Instant::now(),
        };
        Some((state, pool))
    }

    fn make_state(
        pool: &sqlx::PgPool,
        plane: ExecutionPlane,
        store: Arc<dyn pg_redis::auth_state::AuthStateStore>,
    ) -> AppState {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| {
                "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test".to_owned()
            });
        AppState {
            config: Arc::new(CoreConfig::for_tests(&url, TEST_MASTER)),
            pools: Pools {
                main: pool.clone(),
                worker: None,
                audit: None,
                log: None,
                leader: None,
            },
            auth: AuthService::with_auth_state(pool.clone(), TEST_MASTER.to_owned(), plane, store),
            leader: None,
            leader_probe: parking_lot::RwLock::new(LeaderProbe::default()),
            workers: WorkerRegistry::new(),
            log_sink: None,
            checkout: crate::routes::checkout::service::CheckoutPorts::new(pool.clone()),
            started_at: Instant::now(),
        }
    }

    #[derive(Default)]
    struct SharedValueStore {
        flags: std::sync::Mutex<std::collections::HashMap<String, u64>>,
        values: std::sync::Mutex<std::collections::HashMap<String, String>>,
    }

    #[async_trait::async_trait]
    impl pg_redis::auth_state::AuthStateStore for SharedValueStore {
        async fn incr_window(
            &self,
            _key: &str,
            _window_ms: u64,
        ) -> Result<u64, pg_redis::auth_state::AuthStateError> {
            Ok(1)
        }

        async fn set_flag(
            &self,
            key: &str,
            ttl_ms: u64,
        ) -> Result<(), pg_redis::auth_state::AuthStateError> {
            self.flags
                .lock()
                .expect("flags lock")
                .insert(key.to_owned(), ttl_ms.max(1));
            Ok(())
        }

        async fn flag_remaining_ms(
            &self,
            key: &str,
        ) -> Result<u64, pg_redis::auth_state::AuthStateError> {
            Ok(self
                .flags
                .lock()
                .expect("flags lock")
                .get(key)
                .copied()
                .unwrap_or_default())
        }

        async fn del(&self, keys: &[String]) -> Result<(), pg_redis::auth_state::AuthStateError> {
            let mut flags = self.flags.lock().expect("flags lock");
            let mut values = self.values.lock().expect("values lock");
            for key in keys {
                flags.remove(key);
                values.remove(key);
            }
            Ok(())
        }

        async fn clear(&self) -> Result<(), pg_redis::auth_state::AuthStateError> {
            self.flags.lock().expect("flags lock").clear();
            self.values.lock().expect("values lock").clear();
            Ok(())
        }

        async fn set_value(
            &self,
            key: &str,
            value: &str,
            _ttl_ms: u64,
        ) -> Result<(), pg_redis::auth_state::AuthStateError> {
            self.values
                .lock()
                .expect("values lock")
                .insert(key.to_owned(), value.to_owned());
            Ok(())
        }

        async fn get_value(
            &self,
            key: &str,
        ) -> Result<Option<String>, pg_redis::auth_state::AuthStateError> {
            Ok(self.values.lock().expect("values lock").get(key).cloned())
        }

        fn supports_values(&self) -> bool {
            true
        }
    }

    fn bearer_headers(token: &str) -> ntex::http::HeaderMap {
        let mut headers = ntex::http::HeaderMap::new();
        headers.insert(
            ntex::http::header::AUTHORIZATION,
            ntex::http::header::HeaderValue::from_str(&format!("Bearer {token}")).expect("header"),
        );
        headers
    }

    async fn insert_merchant_user(pool: &sqlx::PgPool, merchant_id: Uuid) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (id, email, role, merchant_id, authorities_map, status, mfa_required)
             VALUES ($1, $2, 'MERCHANT_ADMIN'::\"UserRole\", $3, '[\"merchant:read\"]'::jsonb,
                     'ACTIVE'::\"UserStatus\", FALSE)",
        )
        .bind(id)
        .bind(format!("auth-v2-merchant-{id}@example.test"))
        .bind(merchant_id)
        .execute(pool)
        .await
        .expect("insert merchant user");
        id
    }

    async fn insert_user(pool: &sqlx::PgPool) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (id, email, role, authorities_map, status, mfa_required)
             VALUES ($1, $2, 'COMPLIANCE'::\"UserRole\", '[\"*\"]'::jsonb,
                     'ACTIVE'::\"UserStatus\", FALSE)",
        )
        .bind(id)
        .bind(format!("auth-v2-test-{id}@example.test"))
        .execute(pool)
        .await
        .expect("insert user");
        id
    }

    async fn insert_family(pool: &sqlx::PgPool, user: Uuid, now: DateTime<Utc>) -> (Uuid, String) {
        let family_id = Uuid::new_v4();
        let token = pg_domain_auth::generate_refresh_token(&family_id.to_string());
        sqlx::query(
            "INSERT INTO refresh_token_families
               (id, user_id, active_token_id, retired_token_ids, revoked, expires_at,
                created_at, updated_at, mfa_completed)
             VALUES ($1, $2, $3, '[]'::jsonb, FALSE, $4, $5, $5, FALSE)",
        )
        .bind(family_id)
        .bind(user)
        .bind(pg_domain_auth::hash_refresh_token(&token))
        .bind(now + chrono::Duration::days(1))
        .bind(now.naive_utc())
        .execute(pool)
        .await
        .expect("insert family");
        (family_id, token)
    }

    fn test_request() -> HttpRequest {
        ntex::web::test::TestRequest::default()
            .uri("/internal/admin/auth/refresh")
            .header("user-agent", "auth-v2-test")
            .to_http_request()
    }

    fn signed_access(state: &AppState, user: Uuid, family: Uuid) -> String {
        let mut claims = pg_domain_auth::SessionClaims::new(user.to_string(), "COMPLIANCE")
            .with_authorities(["*"])
            .with_channel(Channel::Admin)
            .expect("channel")
            .with_family_id(family.to_string());
        let issued_ms = Utc::now().timestamp_millis() - 5_000;
        claims.iat = Some(issued_ms / 1000);
        claims.issued_at_ms = Some(issued_ms);
        claims.exp = Some(issued_ms / 1000 + pg_domain_auth::SESSION_TTL_SECONDS);
        state.auth.sign_session(&claims).expect("sign")
    }

    async fn cleanup(pool: &sqlx::PgPool, user: Uuid) {
        let _ = sqlx::query("DELETE FROM refresh_token_families WHERE user_id = $1")
            .bind(user)
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user)
            .execute(pool)
            .await;
    }

    #[tokio::test]
    async fn logout_blocks_refresh_and_reuse_revokes_existing_access_sessions() {
        let Some((state, pool)) = test_state().await else {
            return;
        };
        let now = Utc::now();
        let user = insert_user(&pool).await;
        let (family, refresh_token) = insert_family(&pool, user, now).await;
        let access = signed_access(&state, user, family);

        // Logout revokes the access jti and its linked refresh family.
        let headers = {
            let mut headers = ntex::http::HeaderMap::new();
            headers.insert(
                ntex::http::header::AUTHORIZATION,
                ntex::http::header::HeaderValue::from_str(&format!("Bearer {access}"))
                    .expect("header"),
            );
            headers
        };
        let principal = state
            .auth
            .authenticate(&headers, now)
            .await
            .expect("authenticate");
        crate::auth::revoke_principal_session_with_token(
            &state.auth,
            &principal,
            Some(&access),
            now,
        )
        .await
        .expect("logout");
        let error = rotate_family(
            &state,
            &test_request(),
            &refresh_token,
            Channel::Admin,
            false,
            None,
            now,
        )
        .await
        .expect_err("refresh after logout fails");
        assert_eq!(error.code, "REFRESH_TOKEN_REVOKED");

        // Reuse detection on a rotated token revokes all families and cuts off access sessions.
        let (family2, refresh2) = insert_family(&pool, user, now).await;
        let rotated = rotate_family(
            &state,
            &test_request(),
            &refresh2,
            Channel::Admin,
            false,
            None,
            now,
        )
        .await
        .expect("rotate");
        let next_refresh = rotated["refreshToken"]
            .as_str()
            .expect("rotated token")
            .to_owned();
        let access2 = signed_access(&state, user, family2);
        let reuse_now = now + chrono::Duration::seconds(2);
        let reuse = rotate_family(
            &state,
            &test_request(),
            &refresh2,
            Channel::Admin,
            false,
            None,
            reuse_now,
        )
        .await
        .expect_err("reuse detected");
        assert_eq!(reuse.code, "REFRESH_TOKEN_REUSED");
        let revoked: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM refresh_token_families WHERE user_id = $1 AND revoked = FALSE",
        )
        .bind(user)
        .fetch_one(&pool)
        .await
        .expect("count");
        assert_eq!(revoked, 0, "all families revoked on reuse");
        let error = rotate_family(
            &state,
            &test_request(),
            &next_refresh,
            Channel::Admin,
            false,
            None,
            now,
        )
        .await
        .expect_err("revoked family");
        assert_eq!(error.code, "REFRESH_TOKEN_REVOKED");
        let headers = {
            let mut headers = ntex::http::HeaderMap::new();
            headers.insert(
                ntex::http::header::AUTHORIZATION,
                ntex::http::header::HeaderValue::from_str(&format!("Bearer {access2}"))
                    .expect("header"),
            );
            headers
        };
        let error = state
            .auth
            .authenticate(&headers, reuse_now + chrono::Duration::seconds(1))
            .await
            .expect_err("access session cut off by reuse detection");
        assert_eq!(error.code, "SESSION_REVOKED");
        cleanup(&pool, user).await;
    }

    #[tokio::test]
    async fn merchant_refresh_refuses_suspended_or_closed_merchant_and_revokes_families() {
        let Some((state, pool)) = test_state().await else {
            return;
        };
        let now = Utc::now();
        let merchant_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO merchants (id, legal_name, trade_name, status, onboarding_channel, country)
             VALUES ($1, 'refresh-test-legal', 'refresh-test-trade', 'ACTIVE'::\"MerchantStatus\",
                     'TEST', 'LY')",
        )
        .bind(merchant_id)
        .execute(&pool)
        .await
        .expect("merchant");
        let user = insert_merchant_user(&pool, merchant_id).await;
        for status in ["SUSPENDED", "CLOSED"] {
            sqlx::query("UPDATE merchants SET status = $2::\"MerchantStatus\" WHERE id = $1")
                .bind(merchant_id)
                .bind(status)
                .execute(&pool)
                .await
                .expect("merchant status");
            let (_family, refresh) = insert_family(&pool, user, now).await;
            let error = rotate_family(
                &state,
                &test_request(),
                &refresh,
                Channel::Merchant,
                false,
                None,
                now,
            )
            .await
            .expect_err("inactive merchant refresh refused");
            assert_eq!(error.code, "MERCHANT_NOT_ACTIVE");
            let active_families: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM refresh_token_families WHERE user_id = $1 AND revoked = FALSE",
            )
            .bind(user)
            .fetch_one(&pool)
            .await
            .expect("families");
            assert_eq!(
                active_families, 0,
                "merchant {status} must revoke every refresh family of the user"
            );
        }
        cleanup(&pool, user).await;
        let _ = sqlx::query("DELETE FROM merchants WHERE id = $1")
            .bind(merchant_id)
            .execute(&pool)
            .await;
    }

    #[tokio::test]
    async fn refresh_reuse_publishes_snapshot_and_invalidates_sandbox_access_sessions() {
        let Some((_, pool)) = test_state().await else {
            return;
        };
        let shared: Arc<dyn pg_redis::auth_state::AuthStateStore> =
            Arc::new(SharedValueStore::default());
        let live = make_state(&pool, ExecutionPlane::Live, shared.clone());
        let sandbox = make_state(&pool, ExecutionPlane::Sandbox, shared);
        let now = Utc::now();
        let user = insert_user(&pool).await;
        let (family, refresh) = insert_family(&pool, user, now).await;
        let access = signed_access(&live, user, family);
        let headers = bearer_headers(&access);

        // First rotation publishes a fresh authoritative snapshot; the Sandbox mirror accepts the
        // Live-signed access session from it.
        let rotated = rotate_family(
            &live,
            &test_request(),
            &refresh,
            Channel::Admin,
            false,
            None,
            now,
        )
        .await
        .expect("rotate");
        let next_refresh = rotated["refreshToken"]
            .as_str()
            .expect("rotated token")
            .to_owned();
        let principal = sandbox
            .auth
            .authenticate(&headers, now + chrono::Duration::seconds(1))
            .await
            .expect("sandbox accepts fresh shared snapshot before reuse");
        assert_eq!(
            principal.user_id.as_deref(),
            Some(user.to_string().as_str())
        );

        // Reusing the retired refresh token commits a sessions cutoff and synchronously publishes
        // the snapshot before returning; the Sandbox access session is immediately invalidated.
        let reuse_now = now + chrono::Duration::seconds(2);
        let error = rotate_family(
            &live,
            &test_request(),
            &refresh,
            Channel::Admin,
            false,
            None,
            reuse_now,
        )
        .await
        .expect_err("reuse detection");
        assert_eq!(error.code, "REFRESH_TOKEN_REUSED");
        let error = sandbox
            .auth
            .authenticate(&headers, reuse_now + chrono::Duration::seconds(1))
            .await
            .expect_err("sandbox sees the reuse cutoff via the published snapshot");
        assert_eq!(error.code, "SESSION_REVOKED");
        let error = rotate_family(
            &live,
            &test_request(),
            &next_refresh,
            Channel::Admin,
            false,
            None,
            reuse_now + chrono::Duration::seconds(1),
        )
        .await
        .expect_err("family revoked by reuse detection");
        assert_eq!(error.code, "REFRESH_TOKEN_REVOKED");
        cleanup(&pool, user).await;
    }

    #[tokio::test]
    async fn all_sessions_rotation_publishes_cutoff_to_sandbox_snapshot() {
        let Some((_, pool)) = test_state().await else {
            return;
        };
        let shared: Arc<dyn pg_redis::auth_state::AuthStateStore> =
            Arc::new(SharedValueStore::default());
        let live = make_state(&pool, ExecutionPlane::Live, shared.clone());
        let sandbox = make_state(&pool, ExecutionPlane::Sandbox, shared);
        let now = Utc::now();
        let user = insert_user(&pool).await;
        let (family, refresh) = insert_family(&pool, user, now).await;
        let access = signed_access(&live, user, family);
        let headers = bearer_headers(&access);
        // Establish a fresh snapshot before rotation so the only change is the cutoff.
        live.auth.publish_user_context(user, now).await;
        sandbox
            .auth
            .authenticate(&headers, now + chrono::Duration::seconds(1))
            .await
            .expect("accepted before allSessions rotation");
        let rotation_now = now + chrono::Duration::seconds(2);
        rotate_family(
            &live,
            &test_request(),
            &refresh,
            Channel::Admin,
            true,
            None,
            rotation_now,
        )
        .await
        .expect("allSessions rotation");
        let error = sandbox
            .auth
            .authenticate(&headers, rotation_now + chrono::Duration::seconds(1))
            .await
            .expect_err("old access token cut off on Sandbox");
        assert_eq!(error.code, "SESSION_REVOKED");
        cleanup(&pool, user).await;
    }

    #[tokio::test]
    async fn refresh_device_binding_mismatch_revokes_the_family() {
        let Some((state, pool)) = test_state().await else {
            return;
        };
        let now = Utc::now();
        let user = insert_user(&pool).await;
        let (family, refresh) = insert_family(&pool, user, now).await;
        sqlx::query("UPDATE refresh_token_families SET device_hash = $2 WHERE id = $1")
            .bind(family)
            .bind("device-fingerprint-expected")
            .execute(&pool)
            .await
            .expect("set device hash");
        let error = rotate_family(
            &state,
            &test_request(),
            &refresh,
            Channel::Admin,
            false,
            Some("device-fingerprint-attacker"),
            now,
        )
        .await
        .expect_err("device mismatch");
        assert_eq!(error.code, "REFRESH_TOKEN_REVOKED");
        let revoked: bool =
            sqlx::query_scalar("SELECT revoked FROM refresh_token_families WHERE id = $1")
                .bind(family)
                .fetch_one(&pool)
                .await
                .expect("family row");
        assert!(revoked, "device mismatch must persist the revoked family");
        cleanup(&pool, user).await;
    }

    #[tokio::test]
    async fn refresh_rotation_enforces_the_idle_timeout() {
        let Some((state, pool)) = test_state().await else {
            return;
        };
        let now = Utc::now();
        let user = insert_user(&pool).await;
        let (family, refresh) = insert_family(&pool, user, now).await;
        let idle = pg_domain_auth::SessionLifecyclePolicy::for_channel(Channel::Admin)
            .idle_timeout_seconds;
        sqlx::query("UPDATE users SET last_activity_at = $2 WHERE id = $1")
            .bind(user)
            .bind(now - chrono::Duration::seconds(idle + 60))
            .execute(&pool)
            .await
            .expect("set stale activity");
        let error = rotate_family(
            &state,
            &test_request(),
            &refresh,
            Channel::Admin,
            false,
            None,
            now,
        )
        .await
        .expect_err("idle refresh refused");
        assert_eq!(error.status, 401);
        assert_eq!(error.code, "SESSION_REVOKED");
        let revoked: bool =
            sqlx::query_scalar("SELECT revoked FROM refresh_token_families WHERE id = $1")
                .bind(family)
                .fetch_one(&pool)
                .await
                .expect("family row");
        assert!(revoked, "idle timeout revokes the refresh family");
        cleanup(&pool, user).await;
    }

    #[tokio::test]
    async fn refresh_rotation_enforces_the_absolute_lifetime() {
        let Some((state, pool)) = test_state().await else {
            return;
        };
        let now = Utc::now();
        let user = insert_user(&pool).await;
        let (family, refresh) = insert_family(&pool, user, now).await;
        sqlx::query("UPDATE refresh_token_families SET created_at = $2 WHERE id = $1")
            .bind(family)
            .bind(now - chrono::Duration::days(91))
            .execute(&pool)
            .await
            .expect("age the family");
        sqlx::query("UPDATE users SET last_activity_at = $2 WHERE id = $1")
            .bind(user)
            .bind(now)
            .execute(&pool)
            .await
            .expect("recent activity");
        let error = rotate_family(
            &state,
            &test_request(),
            &refresh,
            Channel::Admin,
            false,
            None,
            now,
        )
        .await
        .expect_err("absolute lifetime refresh refused");
        assert_eq!(error.status, 401);
        assert_eq!(error.code, "SESSION_REVOKED");
        let revoked: bool =
            sqlx::query_scalar("SELECT revoked FROM refresh_token_families WHERE id = $1")
                .bind(family)
                .fetch_one(&pool)
                .await
                .expect("family row");
        assert!(revoked, "absolute lifetime cap revokes the refresh family");
        cleanup(&pool, user).await;
    }

    #[tokio::test]
    async fn all_sessions_rotation_revokes_old_access_and_other_families() {
        let Some((state, pool)) = test_state().await else {
            return;
        };
        let now = Utc::now();
        let user = insert_user(&pool).await;
        let (family1, refresh1) = insert_family(&pool, user, now).await;
        let (family2, refresh2) = insert_family(&pool, user, now).await;
        let old_access = signed_access(&state, user, family2);
        let rotation_now = Utc::now();
        let rotated = rotate_family(
            &state,
            &test_request(),
            &refresh1,
            Channel::Admin,
            true,
            None,
            rotation_now,
        )
        .await
        .expect("allSessions rotate");
        let next_refresh = rotated["refreshToken"]
            .as_str()
            .expect("next refresh")
            .to_owned();
        let old_headers = {
            let mut headers = ntex::http::HeaderMap::new();
            headers.insert(
                ntex::http::header::AUTHORIZATION,
                ntex::http::header::HeaderValue::from_str(&format!("Bearer {old_access}"))
                    .expect("header"),
            );
            headers
        };
        let error = state
            .auth
            .authenticate(&old_headers, rotation_now + chrono::Duration::seconds(1))
            .await
            .expect_err("old access session invalid");
        assert_eq!(error.code, "SESSION_REVOKED");
        let error = rotate_family(
            &state,
            &test_request(),
            &refresh2,
            Channel::Admin,
            false,
            None,
            rotation_now + chrono::Duration::seconds(1),
        )
        .await
        .expect_err("other family revoked");
        assert_eq!(error.code, "REFRESH_TOKEN_REVOKED");
        // The replacement family keeps rotating (its updated_at == cutoff).
        rotate_family(
            &state,
            &test_request(),
            &next_refresh,
            Channel::Admin,
            false,
            None,
            rotation_now + chrono::Duration::seconds(1),
        )
        .await
        .expect("replacement refresh works");
        let _ = family1;
        cleanup(&pool, user).await;
    }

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

        let with_device = parse_refresh_body(Some(&json!({
            "refreshToken": "rt_0190a4c2-7d6a-7d5e-9c1f-3c0f0e2b7a11_abcdefghijklmnopqrstuvwx",
            "deviceHash": "device-fingerprint-0123456789abcdef"
        })))
        .expect("device-bound refresh");
        assert_eq!(
            with_device.device_hash.as_deref(),
            Some("device-fingerprint-0123456789abcdef")
        );
        // Unknown keys and an empty token are refused like every zod schema.
        assert!(parse_refresh_body(Some(&json!({ "token": "x" }))).is_err());
        assert!(parse_refresh_body(Some(&json!({ "refreshToken": "short" }))).is_err());
        assert!(parse_refresh_body(Some(&json!({ "deviceHash": "short" }))).is_err());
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
