//! S-SEC-03: `GET /internal/admin/auth/me` requires authentication.
//!
//! The Rust dispatcher already refuses `Handler::AuthMe` without a principal (`app.rs`), and the
//! mounted policy is a staff session; this module makes both facts a tested contract instead of a
//! comment. The TS route was public because it is declared before `router.use(requireAuthentication)`
//! in `api/internal/admin.ts`; `core-back/index.ts` now mounts `requireAuthentication` on the path.
//!
//! ## Wiring (coordinator)
//!
//! `src/app.rs` may use the shared helper instead of its inline `ApiError`:
//!
//! ```ignore
//! Handler::AuthMe => {
//!     let principal = match crate::security::authz::require_authenticated(principal.as_ref()) {
//!         Ok(principal) => principal,
//!         Err(error) => return http::error_response(request, error),
//!     };
//!     routes::auth::me(state, principal)
//! }
//! ```

#![forbid(unsafe_code)]

use pg_domain_auth::Principal;
use pg_http::ApiError;

/// The authenticated principal, or the canonical `401 AUTH_REQUIRED` envelope.
///
/// # Errors
/// `401 AUTH_REQUIRED` when the route ran without a principal.
pub fn require_authenticated(principal: Option<&Principal>) -> Result<&Principal, ApiError> {
    principal.ok_or_else(|| {
        ApiError::new(
            401,
            "AUTH_REQUIRED",
            "A bearer token is required for this endpoint",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_domain_auth::{Channel, PrincipalKind};
    use pg_http::policy::Authn;

    fn staff() -> Principal {
        Principal {
            kind: PrincipalKind::Session,
            user_id: Some("00000000-0000-4000-8000-000000000001".to_owned()),
            role: Some("COMPLIANCE".to_owned()),
            merchant_id: None,
            application_id: None,
            authorities: vec!["*".to_owned()],
            scopes: Vec::new(),
            token_id: None,
            token_plane: None,
            session_jti: None,
            session_exp: None,
            session_channel: Some(Channel::Admin),
            app_scope_ids: Vec::new(),
        }
    }

    #[test]
    fn an_unauthenticated_probe_answers_401() {
        let error = require_authenticated(None).expect_err("no principal");
        assert_eq!(error.status, 401);
        assert_eq!(error.code, "AUTH_REQUIRED");
    }

    #[test]
    fn an_authenticated_probe_passes() {
        let principal = staff();
        assert!(require_authenticated(Some(&principal)).is_ok());
    }

    #[test]
    fn the_mounted_admin_auth_me_policy_is_authenticated() {
        let route = crate::routes::find("GET", "/internal/admin/auth/me")
            .expect("GET /internal/admin/auth/me is mounted");
        assert_eq!(route.policy.authn, Authn::Session);
        assert_eq!(route.guard, crate::routes::PrincipalGuard::Staff);
    }
}
