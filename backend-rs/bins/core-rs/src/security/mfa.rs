//! S-SEC-04: re-check the `mfa` claim after login.
//!
//! A session token carries `mfa` (whether the login completed the second factor). TS verified it
//! at login only. The rule is:
//!
//! - a **staff** session may use any staff route only when `users.mfaRequired` is false or the
//!   token says `mfa: true`;
//! - a **merchant** session may use a sensitive merchant route (cash-out, API tokens, webhooks,
//!   payout/bank details, user management) under the same rule;
//! - API tokens have no interactive second factor and are not affected (they cannot reach those
//!   merchant routes at all: only `/external/*` accepts them).
//!
//! The principal deliberately stays a plain value (no new fields) so the eight route-module test
//! literals keep compiling. The guard re-verifies the presented token (signature only, no second
//! DB session read) and reads `users.mfa_required` on demand.
//!
//! ## Wiring (coordinator)
//!
//! Add one call to the central authoriser in `bins/core-rs/src/routes/mod.rs`, after the
//! principal guards and before the handler:
//!
//! ```ignore
//! if let Some(principal) = &principal {
//!     crate::security::mfa::require_route_mfa(&state.auth, request, principal, chrono::Utc::now())
//!         .await?;
//! }
//! ```
//!
//! That single insertion covers every `PrincipalGuard::Staff` route and the merchant prefixes in
//! [`MERCHANT_SENSITIVE_PREFIXES`]; no per-route edit is needed.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use ntex::http::HeaderMap;
use pg_domain_auth::{Principal, PrincipalKind};
use pg_http::ApiError;

use crate::auth::{bearer_token, AuthService};

/// Five-second negative/positive cache of `users.mfa_required` (Campaign v2 R3).
///
/// The authenticated request already read the user row; the guard then read it again. The value
/// changes only through a staff security edit, so a hard 5 s TTL bounds the staleness while a
/// bounded 16k-`(user id)` map prevents unbounded growth. A failed lookup is never cached.
struct CachedMfaRequired {
    at: Instant,
    required: bool,
}

const MFA_CACHE_MAX: usize = 16_384;
static MFA_REQUIRED_CACHE: Mutex<Option<HashMap<uuid::Uuid, CachedMfaRequired>>> = Mutex::new(None);

fn mfa_cache_ttl_ms() -> u64 {
    std::env::var("AUTH_MFA_CACHE_TTL_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(5_000)
        .min(30_000)
}

/// Clears the MFA-required cache (tests and an explicit security edit).
pub fn reset_mfa_required_cache() {
    MFA_REQUIRED_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
}

/// Drop one user's cached `mfa_required` entry after a security edit or mirror refresh.
pub fn invalidate_mfa_required(user_id: uuid::Uuid) {
    if let Some(cache) = MFA_REQUIRED_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        cache.remove(&user_id);
    }
}

async fn mfa_required_cached(auth: &AuthService, principal: &Principal) -> Result<bool, ApiError> {
    let Some(user_id) = principal.user_id.as_deref() else {
        return Err(ApiError::new(
            401,
            "SESSION_USER_MISSING",
            "The session does not name a user",
        ));
    };
    let Ok(id) = uuid::Uuid::parse_str(user_id.trim()) else {
        return Err(ApiError::new(
            401,
            "SESSION_USER_MISSING",
            "The session does not name a user",
        ));
    };
    let ttl = mfa_cache_ttl_ms();
    if ttl > 0 {
        let mut guard = MFA_REQUIRED_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(cache) = guard.as_ref() {
            if let Some(entry) = cache.get(&id) {
                if entry.at.elapsed() < Duration::from_millis(ttl) {
                    return Ok(entry.required);
                }
            }
        }
        if let Some(cache) = guard.as_mut() {
            cache.retain(|_, entry| entry.at.elapsed() < Duration::from_millis(ttl));
        }
    }
    let required = auth.mfa_required_for(principal).await?;
    if ttl > 0 {
        let mut guard = MFA_REQUIRED_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let cache = guard.get_or_insert_with(HashMap::new);
        if cache.len() >= MFA_CACHE_MAX {
            cache.clear();
        }
        cache.insert(
            id,
            CachedMfaRequired {
                at: Instant::now(),
                required,
            },
        );
    }
    Ok(required)
}

/// Stable error code of a refused session.
pub const MFA_REQUIRED: &str = "MFA_REQUIRED";

/// Merchant route families that need a session that completed MFA.
///
/// Matched on path prefixes; a route below any of them is sensitive. The last entry covers the
/// payout/bank-details and KYB surfaces, which expose the merchant's bank data.
pub const MERCHANT_SENSITIVE_PREFIXES: &[&str] = &[
    "/internal/merchant/cashouts",
    "/internal/merchant/tokens",
    "/internal/merchant/webhooks",
    "/internal/merchant/users",
    "/internal/merchant/onboarding",
];

/// The decision table, pure so it can be tested without a database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MfaDecision {
    /// API token: no interactive second factor.
    NotApplicable,
    /// The session may proceed.
    Allowed,
    /// The user requires MFA and the session did not complete it.
    Required,
}

/// Decide whether a request must be refused.
#[must_use]
pub fn decide(kind: PrincipalKind, token_mfa: bool, user_mfa_required: bool) -> MfaDecision {
    if kind == PrincipalKind::ApiToken {
        return MfaDecision::NotApplicable;
    }
    if !user_mfa_required || token_mfa {
        MfaDecision::Allowed
    } else {
        MfaDecision::Required
    }
}

/// True when the merchant path is one of the sensitive families.
#[must_use]
pub fn merchant_sensitive_path(path: &str) -> bool {
    MERCHANT_SENSITIVE_PREFIXES.iter().any(|prefix| {
        path == *prefix
            || path
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

/// Routes a session may still use before it completes the second factor.
///
/// The MFA challenge endpoints are already `Authn::None`; these two are session routes. Blocking
/// them would strand a user who abandoned the challenge: `logout` must revoke the pre-MFA session,
/// and `auth/me` is the capability document the portal needs to render the MFA prompt. They expose
/// no business data (`auth/me` returns the caller's own capability set).
pub const PRE_MFA_ALLOWED_PATHS: &[&str] = &[
    "/internal/admin/auth/logout",
    "/internal/admin/auth/me",
    "/internal/merchant/auth/logout",
];

/// True when the path may be used with a pre-MFA session.
#[must_use]
pub fn pre_mfa_allowed(path: &str) -> bool {
    PRE_MFA_ALLOWED_PATHS.contains(&path)
}

/// True when this principal + path combination must present an MFA-completed session.
#[must_use]
pub fn route_requires_mfa(principal: &Principal, path: &str) -> bool {
    if principal.kind == PrincipalKind::ApiToken {
        return false;
    }
    if pre_mfa_allowed(path) {
        return false;
    }
    principal.is_staff() || merchant_sensitive_path(path)
}

/// The principal and the token must name the same user.
///
/// Compares parsed UUIDs, not their text: `users.id::text` is always the canonical lowercase
/// hyphenated form while a valid token may carry the same UUID in upper case or simple (unhyphenated)
/// form. A text comparison would authenticate such a session in [`AuthService::authenticate`] and
/// then reject it on every staff/MFA-gated route with `401 SESSION_INVALID`.
#[must_use]
pub fn same_subject(principal_user_id: Option<&str>, token_sub: &str) -> bool {
    let Ok(token_user) = uuid::Uuid::parse_str(token_sub.trim()) else {
        return false;
    };
    principal_user_id
        .and_then(|value| uuid::Uuid::parse_str(value.trim()).ok())
        .is_some_and(|principal_user| principal_user == token_user)
}

/// The route guard: `403 MFA_REQUIRED` when the user requires MFA and this session did not
/// complete it.
///
/// # Errors
/// `403 MFA_REQUIRED` on a stale pre-MFA session, `401 AUTH_REQUIRED` when the token disappeared
/// between authentication and this check, `401 SESSION_INVALID` for a token that is not a session,
/// and the usual `500 SERVER_ERROR` when the user lookup fails.
pub async fn require_mfa(
    auth: &AuthService,
    headers: &HeaderMap,
    principal: &Principal,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    if principal.kind == PrincipalKind::ApiToken {
        return Ok(());
    }
    let token = bearer_token(headers).ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })?;
    let session = auth.verify_session_claims(&token, now)?;
    if !same_subject(principal.user_id.as_deref(), &session.claims.sub) {
        // The authenticated principal and the token must be the same identity; otherwise fail
        // closed rather than deciding MFA for a different user.
        return Err(ApiError::new(
            401,
            "SESSION_INVALID",
            "The session token is invalid or expired",
        ));
    }
    let required = mfa_required_cached(auth, principal).await?;
    match decide(principal.kind, session.claims.mfa, required) {
        MfaDecision::Required => Err(ApiError::new(
            403,
            MFA_REQUIRED,
            "This action requires a session that completed multi-factor authentication",
        )),
        MfaDecision::Allowed | MfaDecision::NotApplicable => Ok(()),
    }
}

/// Central check: only staff routes and merchant-sensitive routes are inspected, so ordinary
/// payment reads with a pre-MFA token keep working exactly as before.
///
/// # Errors
/// As [`require_mfa`].
pub async fn require_route_mfa(
    auth: &AuthService,
    request: &ntex::web::HttpRequest,
    principal: &Principal,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    if !route_requires_mfa(principal, request.path()) {
        return Ok(());
    }
    require_mfa(auth, request.headers(), principal, now).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merchant_principal(merchant_id: Option<&str>, role: &str) -> Principal {
        Principal {
            kind: PrincipalKind::Session,
            user_id: Some("00000000-0000-4000-8000-000000000001".to_owned()),
            role: Some(role.to_owned()),
            merchant_id: merchant_id.map(str::to_owned),
            application_id: None,
            authorities: Vec::new(),
            scopes: Vec::new(),
            token_id: None,
            token_plane: None,
            session_jti: None,
            session_exp: None,
            session_channel: Some(pg_domain_auth::Channel::Merchant),
            app_scope_ids: Vec::new(),
        }
    }

    fn staff_principal() -> Principal {
        Principal {
            kind: PrincipalKind::Session,
            user_id: Some("00000000-0000-4000-8000-000000000002".to_owned()),
            role: Some("COMPLIANCE".to_owned()),
            merchant_id: None,
            application_id: None,
            authorities: vec!["*".to_owned()],
            scopes: Vec::new(),
            token_id: None,
            token_plane: None,
            session_jti: None,
            session_exp: None,
            session_channel: Some(pg_domain_auth::Channel::Admin),
            app_scope_ids: Vec::new(),
        }
    }

    fn token_principal() -> Principal {
        Principal {
            kind: PrincipalKind::ApiToken,
            user_id: None,
            role: Some("MERCHANT_API".to_owned()),
            merchant_id: Some("00000000-0000-4000-8000-000000000003".to_owned()),
            application_id: None,
            authorities: vec!["link:write".to_owned()],
            scopes: vec!["link:write".to_owned()],
            token_id: Some("00000000-0000-4000-8000-000000000004".to_owned()),
            token_plane: None,
            session_jti: None,
            session_exp: None,
            session_channel: None,
            app_scope_ids: Vec::new(),
        }
    }

    #[test]
    fn the_mfa_subject_comparison_is_uuid_aware() {
        assert!(same_subject(
            Some("00000000-0000-4000-8000-00000000000a"),
            "00000000-0000-4000-8000-00000000000A"
        ));
        assert!(same_subject(
            Some("00000000-0000-4000-8000-00000000000a"),
            "0000000000004000800000000000000a"
        ));
        assert!(!same_subject(
            Some("00000000-0000-4000-8000-00000000000a"),
            "00000000-0000-4000-8000-00000000000b"
        ));
        // A malformed token subject or a token principal never matches.
        assert!(!same_subject(
            Some("00000000-0000-4000-8000-00000000000a"),
            "not-a-uuid"
        ));
        assert!(!same_subject(None, "00000000-0000-4000-8000-00000000000a"));
    }

    #[test]
    fn the_decision_table_is_fail_closed() {
        assert_eq!(
            decide(PrincipalKind::Session, false, true),
            MfaDecision::Required
        );
        assert_eq!(
            decide(PrincipalKind::Session, true, true),
            MfaDecision::Allowed
        );
        assert_eq!(
            decide(PrincipalKind::Session, false, false),
            MfaDecision::Allowed
        );
        assert_eq!(
            decide(PrincipalKind::ApiToken, false, true),
            MfaDecision::NotApplicable
        );
    }

    #[test]
    fn merchant_sensitive_prefixes_match_whole_segments_only() {
        for path in [
            "/internal/merchant/cashouts",
            "/internal/merchant/cashouts/abc",
            "/internal/merchant/tokens/abc/ips",
            "/internal/merchant/webhooks/endpoints",
            "/internal/merchant/users/abc",
            "/internal/merchant/onboarding/join-request",
        ] {
            assert!(merchant_sensitive_path(path), "{path} must be sensitive");
        }
        for path in [
            "/internal/merchant/payments",
            "/internal/merchant/cashouts-archive",
            "/internal/merchant/webhooksextra",
            "/internal/merchant/wallets/abc",
        ] {
            assert!(!merchant_sensitive_path(path), "{path} must not match");
        }
    }

    #[test]
    fn staff_routes_always_need_the_check_and_merchant_routes_only_when_sensitive() {
        assert!(route_requires_mfa(
            &staff_principal(),
            "/internal/admin/merchants"
        ));
        assert!(route_requires_mfa(
            &merchant_principal(Some("m1"), "MERCHANT_ADMIN"),
            "/internal/merchant/cashouts"
        ));
        assert!(!route_requires_mfa(
            &merchant_principal(Some("m1"), "MERCHANT_ADMIN"),
            "/internal/merchant/payments"
        ));
        assert!(!route_requires_mfa(
            &token_principal(),
            "/internal/merchant/webhooks/endpoints"
        ));
    }

    #[test]
    fn a_pre_mfa_session_may_still_log_out_and_read_its_capabilities() {
        let staff = staff_principal();
        assert!(!route_requires_mfa(&staff, "/internal/admin/auth/logout"));
        assert!(!route_requires_mfa(&staff, "/internal/admin/auth/me"));
        // Any data route still needs the second factor.
        assert!(route_requires_mfa(&staff, "/internal/admin/merchants"));
        // Only the exact paths are exempt.
        assert!(route_requires_mfa(&staff, "/internal/admin/auth/me/extra"));
        assert!(!route_requires_mfa(
            &merchant_principal(Some("m1"), "MERCHANT_ADMIN"),
            "/internal/merchant/auth/logout"
        ));
        assert!(route_requires_mfa(
            &merchant_principal(Some("m1"), "MERCHANT_ADMIN"),
            "/internal/merchant/cashouts"
        ));
    }

    #[tokio::test]
    async fn a_database_failure_in_the_mfa_lookup_fails_closed() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(std::time::Duration::from_millis(100))
            .connect_lazy("postgresql://postgres@127.0.0.1:1/unreachable")
            .expect("lazy pool");
        let auth = AuthService::new(
            pool,
            "0123456789abcdef0123456789abcdef".to_owned(),
            pg_domain_auth::ExecutionPlane::Live,
            None,
        );
        let error = auth
            .mfa_required_for(&staff_principal())
            .await
            .expect_err("database failure must deny");
        assert_eq!(error.status, 500);
        assert_eq!(error.code, "SERVER_ERROR");
    }

    #[tokio::test]
    async fn an_api_token_never_needs_a_second_factor() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy("postgresql://postgres@127.0.0.1:55432/unreachable")
            .expect("lazy pool");
        let auth = AuthService::new(
            pool,
            "0123456789abcdef0123456789abcdef".to_owned(),
            pg_domain_auth::ExecutionPlane::Live,
            None,
        );
        let headers = HeaderMap::new();
        require_mfa(&auth, &headers, &token_principal(), Utc::now())
            .await
            .expect("tokens are not MFA-gated");
    }

    #[tokio::test]
    async fn a_session_without_a_token_fails_closed_before_any_lookup() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy("postgresql://postgres@127.0.0.1:55432/unreachable")
            .expect("lazy pool");
        let auth = AuthService::new(
            pool,
            "0123456789abcdef0123456789abcdef".to_owned(),
            pg_domain_auth::ExecutionPlane::Live,
            None,
        );
        let error = require_mfa(&auth, &HeaderMap::new(), &staff_principal(), Utc::now())
            .await
            .expect_err("no token");
        assert_eq!(error.status, 401);
        assert_eq!(error.code, "AUTH_REQUIRED");
    }
}
