//! The request principal and the channel guards.
//!
//! Port of `core-back/api/middleware/authDoubleCheck.ts:12-33` (`Principal`), `:385-460`
//! (`isStaffPrincipal`, `isMerchantPrincipal`, `requireStaffPrincipal`, `requireMerchantPrincipal`,
//! `requireAuthorities`, `requireMerchantScope`).
//!
//! Two parity quirks are reproduced deliberately and documented where the fix lands
//! (S-SEC-02/S-SEC-04):
//!
//! 1. [`Principal::require_merchant_scope`] fails closed (403 `MERCHANT_SCOPE_REQUIRED`) for a
//!    merchant principal (a merchant session, a `MERCHANT_*` role or an API token) that carries no
//!    `merchantId`; a staff principal stays unscoped by design.
//! 2. The `mfa` claim is re-checked after login by the route guard in
//!    `core_rs::security::mfa` (S-SEC-04); the principal itself still carries no MFA state so no
//!    struct literal in a route module changes.

#![forbid(unsafe_code)]

use crate::api_token::{ApiToken, ExecutionPlane};
use crate::authorities::{self, MerchantPrincipal, PrincipalKind};
use crate::channel::Channel;
use crate::error::AuthError;
use crate::session::VerifiedSession;

/// The authenticated caller of a core request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub kind: PrincipalKind,
    pub user_id: Option<String>,
    pub role: Option<String>,
    pub merchant_id: Option<String>,
    pub application_id: Option<String>,
    /// Granted authorities, re-read from the database for sessions and the token scopes for API
    /// tokens (`parseAuthorities(user.authoritiesMap)`).
    pub authorities: Vec<String>,
    /// API-token scopes (equal to `authorities` for a token).
    pub scopes: Vec<String>,
    pub token_id: Option<String>,
    /// The execution plane an API token was minted for; `None` for sessions (the session audience
    /// names the channel instead).
    pub token_plane: Option<ExecutionPlane>,
    /// `jti` of a session (the revoke-list handle).
    pub session_jti: Option<String>,
    /// `exp` of a session.
    pub session_exp: Option<i64>,
    /// Channel the session audience belongs to.
    pub session_channel: Option<Channel>,
    /// `users.app_scope_ids`, read on every request so a change applies without a new login.
    pub app_scope_ids: Vec<String>,
}

/// Route-policy implications of a held authority (plan F1.2). `merchant:write` covers only the
/// documented read/link set; `payment:write`, `webhook:manage` and the report-engine authorities
/// are never implied at the policy layer. The role-aware session implications of
/// [`crate::authorities::effective_merchant_authorities`] still apply in the handlers.
fn authority_satisfies(held: &str, needed: &str) -> bool {
    if held == needed {
        return true;
    }
    match held {
        "merchant:write" => matches!(
            needed,
            "merchant:read"
                | "payment:read"
                | "link:write"
                | "link:read"
                | "event:read"
                | "report:read"
        ),
        "payment:write" => matches!(needed, "payment:read" | "link:write" | "link:read"),
        "link:write" => needed == "link:read",
        _ => false,
    }
}

impl Principal {
    /// Build the principal of a verified session.
    ///
    /// `authorities` and `app_scope_ids` come from the user row (not the token) for Live; the
    /// Sandbox mirror stores the signed claims, and either way the caller passes the effective list.
    #[must_use]
    pub fn from_session(
        session: &VerifiedSession,
        user_id: impl Into<String>,
        role: impl Into<String>,
        merchant_id: Option<String>,
        authorities: Vec<String>,
        app_scope_ids: Vec<String>,
    ) -> Self {
        Self {
            kind: PrincipalKind::Session,
            user_id: Some(user_id.into()),
            role: Some(role.into()),
            merchant_id,
            application_id: None,
            scopes: authorities.clone(),
            authorities,
            token_id: None,
            token_plane: None,
            session_jti: session.jti().map(str::to_owned),
            session_exp: session.expires_at(),
            session_channel: session.channel,
            app_scope_ids,
        }
    }

    /// Build the principal of a validated API token.
    #[must_use]
    pub fn from_api_token(
        token: &ApiToken,
        token_id: impl Into<String>,
        merchant_id: Option<String>,
        application_id: Option<String>,
        scopes: Vec<String>,
    ) -> Self {
        Self::from_validated_token_parts(
            token.plane(),
            token_id,
            merchant_id,
            application_id,
            scopes,
        )
    }

    /// Build the principal of a validated v2 API token (`E-SEC-04`).
    #[must_use]
    pub fn from_api_token_v2(
        token: &crate::api_token::ApiTokenV2,
        token_id: impl Into<String>,
        merchant_id: Option<String>,
        application_id: Option<String>,
        scopes: Vec<String>,
    ) -> Self {
        Self::from_validated_token_parts(
            token.plane(),
            token_id,
            merchant_id,
            application_id,
            scopes,
        )
    }

    fn from_validated_token_parts(
        plane: crate::api_token::ExecutionPlane,
        token_id: impl Into<String>,
        merchant_id: Option<String>,
        application_id: Option<String>,
        scopes: Vec<String>,
    ) -> Self {
        Self {
            kind: PrincipalKind::ApiToken,
            user_id: None,
            role: Some("MERCHANT_API".to_owned()),
            merchant_id,
            application_id,
            authorities: scopes.clone(),
            scopes,
            token_id: Some(token_id.into()),
            token_plane: Some(plane),
            session_jti: None,
            session_exp: None,
            session_channel: None,
            app_scope_ids: Vec::new(),
        }
    }

    /// `isStaffPrincipal`: a session that is not bound to a merchant and does not hold a
    /// `MERCHANT_*` role.
    #[must_use]
    pub fn is_staff(&self) -> bool {
        self.kind == PrincipalKind::Session
            && self.merchant_id.is_none()
            && self
                .role
                .as_deref()
                .is_some_and(|role| !role.starts_with("MERCHANT_"))
    }

    /// `isMerchantPrincipal`: a merchant-bound session **with a merchant role**, or an API token.
    ///
    /// A session that carries a `merchantId` but a staff role (`COMPLIANCE`, `OPERATOR`, …) is not a
    /// merchant principal in `authDoubleCheck.ts:403-407`: it is only merchant-*shaped*, and the
    /// merchant guard refuses it with `MERCHANT_SCOPE_REQUIRED` instead of letting it through.
    #[must_use]
    pub fn is_merchant(&self) -> bool {
        self.merchant_id.is_some()
            && (self.kind == PrincipalKind::ApiToken
                || self
                    .role
                    .as_deref()
                    .is_some_and(|role| role.starts_with("MERCHANT_")))
    }

    /// A principal that claims the merchant channel but may not be a merchant principal.
    ///
    /// `is_merchant` requires a merchant role and a merchant id, so an unbound merchant session, a
    /// session with a staff role, or a token would otherwise be classified as "not merchant" and
    /// fall through to a different error. S-SEC-02 needs the explicit `MERCHANT_SCOPE_REQUIRED`
    /// refusal instead.
    #[must_use]
    pub fn is_merchant_shaped(&self) -> bool {
        self.kind == PrincipalKind::ApiToken
            || self.merchant_id.is_some()
            || self
                .role
                .as_deref()
                .is_some_and(|role| role.starts_with("MERCHANT_"))
    }

    /// `requireStaffPrincipal`: staff only, and the session must be an admin session.
    pub fn require_staff(&self) -> Result<(), AuthError> {
        if !self.is_staff() {
            return Err(AuthError::staff_principal_required());
        }
        if self.kind == PrincipalKind::Session && self.session_channel != Some(Channel::Admin) {
            return Err(Channel::Admin.audience_error());
        }
        Ok(())
    }

    /// `requireMerchantPrincipal`: merchant sessions and API tokens only.
    ///
    /// Fail closed (S-SEC-02), exactly like `authDoubleCheck.ts:429-438`: an unbound merchant-shaped
    /// principal is refused with `403 MERCHANT_SCOPE_REQUIRED`, and a session that carries a
    /// `merchantId` but a staff role is refused there too (it is shaped but not a merchant
    /// principal), never admitted by the audience check.
    pub fn require_merchant(&self) -> Result<(), AuthError> {
        if !self.is_merchant() {
            if self.is_merchant_shaped() {
                return Err(AuthError::merchant_scope_required());
            }
            return Err(AuthError::merchant_principal_required());
        }
        if self.kind == PrincipalKind::Session && self.session_channel != Some(Channel::Merchant) {
            return Err(Channel::Merchant.audience_error());
        }
        Ok(())
    }

    /// `requireAuthorities`: OR semantics, deny by default, and `*` only for staff.
    pub fn require_authorities(&self, required: &[&str]) -> Result<(), AuthError> {
        if required.is_empty() {
            return Ok(());
        }
        let wildcard = self.authorities.iter().any(|authority| authority == "*") && self.is_staff();
        if wildcard
            || required.iter().any(|authority| {
                self.authorities
                    .iter()
                    .any(|held| authority_satisfies(held, authority))
            })
        {
            Ok(())
        } else {
            Err(AuthError::authority_required(required))
        }
    }

    /// `requireMerchantScope`.
    ///
    /// Fail closed (S-SEC-02). The TS helper returned the principal unchecked when the requested
    /// merchant id was missing; a merchant principal without a `merchantId` must now be refused
    /// with `403 MERCHANT_SCOPE_REQUIRED`, and the same applies when a resource id is present but
    /// the principal is unbound.
    ///
    /// A staff principal has no merchant by design: `None` stays allowed and a requested resource
    /// id is not cross-checked (the handler's own authority is the control).
    pub fn require_merchant_scope(&self, merchant_id: Option<&str>) -> Result<(), AuthError> {
        let Some(merchant_id) = merchant_id else {
            return if self.is_merchant_shaped() {
                Err(AuthError::merchant_scope_required())
            } else {
                Ok(())
            };
        };
        match (self.kind, self.merchant_id.as_deref()) {
            (PrincipalKind::ApiToken, Some(bound)) if bound == merchant_id => Ok(()),
            (PrincipalKind::ApiToken, Some(_)) => Err(AuthError::token_merchant_scope_violation()),
            (PrincipalKind::ApiToken, None) => Err(AuthError::merchant_scope_required()),
            (_, Some(bound)) if bound == merchant_id => Ok(()),
            (_, Some(_)) => Err(AuthError::principal_merchant_scope_violation()),
            (_, None) if self.is_merchant_shaped() => Err(AuthError::merchant_scope_required()),
            (_, None) => Ok(()),
        }
    }

    /// Refuse when `application_id` is set and the principal is restricted to other applications
    /// (`app_scope_ids`). An empty scope list means "the whole merchant" and an API token is bound
    /// by `applicationId` instead.
    pub fn require_application_scope(&self, application_id: Option<&str>) -> Result<(), AuthError> {
        let Some(application_id) = application_id else {
            return Ok(());
        };
        if self.app_scope_ids.is_empty() {
            return Ok(());
        }
        if self
            .app_scope_ids
            .iter()
            .any(|scope| scope == application_id)
        {
            Ok(())
        } else {
            Err(AuthError::new(
                403,
                "APP_SCOPE_VIOLATION",
                "The principal is restricted to other applications",
            ))
        }
    }

    /// The merchant view of this principal, for the catalogue helpers in
    /// [`crate::authorities`].
    #[must_use]
    pub fn as_merchant_principal(&self) -> MerchantPrincipal {
        MerchantPrincipal {
            kind: self.kind,
            role: self.role.clone().unwrap_or_default(),
            authorities: self.authorities.clone(),
        }
    }

    /// Convenience: the merchant authority check of [`crate::authorities::assert_authority`].
    pub fn require_merchant_authority(&self, required: &[&str]) -> Result<(), AuthError> {
        authorities::assert_authority(&self.as_merchant_principal(), required)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api_token::{api_token_from_bytes, ApiToken, ExecutionPlane};
    use crate::channel::Audience;
    use crate::session::{sign_session, SessionClaims, VerifiedSession};
    use chrono::Utc;

    const MASTER: &str = "golden-master-key";

    fn session(
        channel: Channel,
        role: &str,
        merchant: Option<&str>,
        authorities: &[&str],
    ) -> VerifiedSession {
        let mut claims =
            SessionClaims::new("user-1", role).with_authorities(authorities.iter().copied());
        if let Some(merchant) = merchant {
            claims = claims.with_merchant(merchant);
        }
        let claims = claims.with_channel(channel).expect("channel");
        let token = sign_session(&claims, MASTER).expect("sign");
        crate::session::verify_session(
            &token,
            MASTER,
            Some(Audience::parse(channel.audience().expect("audience")).expect("audience")),
            Utc::now(),
        )
        .expect("verify")
    }

    fn staff() -> Principal {
        let verified = session(Channel::Admin, "COMPLIANCE", None, &["merchant:read", "*"]);
        Principal::from_session(
            &verified,
            "user-1",
            "COMPLIANCE",
            None,
            vec!["merchant:read".to_owned(), "*".to_owned()],
            vec![],
        )
    }

    fn merchant_user() -> Principal {
        let verified = session(
            Channel::Merchant,
            "MERCHANT_ADMIN",
            Some("merchant-1"),
            &["merchant:write"],
        );
        Principal::from_session(
            &verified,
            "user-2",
            "MERCHANT_ADMIN",
            Some("merchant-1".to_owned()),
            vec!["merchant:write".to_owned()],
            vec!["app-1".to_owned()],
        )
    }

    fn token_principal() -> Principal {
        let token = ApiToken::parse(&api_token_from_bytes(ExecutionPlane::Live, &[9_u8; 32]))
            .expect("token");
        Principal::from_api_token(
            &token,
            "token-1",
            Some("merchant-1".to_owned()),
            Some("app-1".to_owned()),
            vec!["link:write".to_owned()],
        )
    }

    #[test]
    fn staff_classification() {
        assert!(staff().is_staff());
        assert!(!staff().is_merchant());
        assert!(!merchant_user().is_staff());
        assert!(merchant_user().is_merchant());
        assert!(!token_principal().is_staff());
        assert!(token_principal().is_merchant());
        assert_eq!(
            merchant_user().require_staff().expect_err("merchant").code,
            "STAFF_PRINCIPAL_REQUIRED"
        );
        assert_eq!(
            staff().require_merchant().expect_err("staff").code,
            "MERCHANT_PRINCIPAL_REQUIRED"
        );
    }

    #[test]
    fn channel_guards_require_the_matching_audience() {
        // A merchant session presented as staff: staff guard first.
        assert!(merchant_user().require_merchant().is_ok());
        // An admin session cannot pass the merchant guard even without a merchant.
        assert_eq!(
            staff().require_merchant().expect_err("staff").code,
            "MERCHANT_PRINCIPAL_REQUIRED"
        );
        // A merchant-bound session on the wrong channel is refused with the audience error.
        let wrong_channel = session(
            Channel::Admin,
            "MERCHANT_ADMIN",
            Some("merchant-1"),
            &["merchant:write"],
        );
        let principal = Principal::from_session(
            &wrong_channel,
            "user-3",
            "MERCHANT_ADMIN",
            Some("merchant-1".to_owned()),
            vec!["merchant:write".to_owned()],
            vec![],
        );
        // Staff guard passes classification but refuses the admin guard's audience? The role starts
        // with MERCHANT_, so it is not staff at all.
        assert!(!principal.is_staff());
        assert_eq!(
            principal.require_merchant().expect_err("audience").code,
            "SESSION_AUDIENCE_INVALID"
        );

        // A session with a merchant id but a staff role is merchant-shaped, not a merchant
        // principal (`isMerchantPrincipal` is false in `authDoubleCheck.ts:403-407`). The merchant
        // guard must refuse it with MERCHANT_SCOPE_REQUIRED instead of admitting it because it is
        // bound to a merchant.
        let staff_role_on_merchant_channel = session(
            Channel::Merchant,
            "COMPLIANCE",
            Some("merchant-1"),
            &["merchant:read"],
        );
        let principal = Principal::from_session(
            &staff_role_on_merchant_channel,
            "user-4",
            "COMPLIANCE",
            Some("merchant-1".to_owned()),
            vec!["merchant:read".to_owned()],
            vec![],
        );
        assert!(!principal.is_merchant());
        assert!(principal.is_merchant_shaped());
        assert_eq!(
            principal.require_merchant().expect_err("staff role").code,
            "MERCHANT_SCOPE_REQUIRED"
        );
    }

    #[test]
    fn wildcard_is_staff_only() {
        assert!(staff().require_authorities(&["anything:write"]).is_ok());
        let merchant_with_wildcard = Principal {
            authorities: vec!["*".to_owned()],
            ..merchant_user()
        };
        assert_eq!(
            merchant_with_wildcard
                .require_authorities(&["link:write"])
                .expect_err("wildcard is staff only")
                .code,
            "AUTHORITY_REQUIRED"
        );
        // An empty requirement is always satisfied (parity).
        assert!(merchant_user().require_authorities(&[]).is_ok());
        assert!(merchant_user()
            .require_authorities(&["merchant:write", "user:manage"])
            .is_ok());
        assert_eq!(
            merchant_user()
                .require_authorities(&["token:manage"])
                .expect_err("missing")
                .code,
            "AUTHORITY_REQUIRED"
        );
    }

    #[test]
    fn merchant_scope_matches_the_ts_rules() {
        assert!(merchant_user()
            .require_merchant_scope(Some("merchant-1"))
            .is_ok());
        assert_eq!(
            merchant_user()
                .require_merchant_scope(Some("merchant-2"))
                .expect_err("scope")
                .code,
            "MERCHANT_SCOPE_VIOLATION"
        );
        assert_eq!(
            merchant_user()
                .require_merchant_scope(Some("merchant-2"))
                .expect_err("scope")
                .message,
            "The principal is not bound to this merchant"
        );
        // API tokens use the token wording.
        assert_eq!(
            token_principal()
                .require_merchant_scope(Some("merchant-2"))
                .expect_err("scope")
                .message,
            "The token is not bound to this merchant"
        );
        assert!(token_principal()
            .require_merchant_scope(Some("merchant-1"))
            .is_ok());
        // S-SEC-02: a missing merchant id now fails closed for a merchant principal.
        assert_eq!(
            token_principal()
                .require_merchant_scope(None)
                .expect_err("unbound token")
                .code,
            "MERCHANT_SCOPE_REQUIRED"
        );
        assert!(staff().require_merchant_scope(None).is_ok());
        // PARITY: a staff principal has no merchant, so a requested merchant is not cross-checked
        // either (`principal.merchantId && …` is falsy in `authDoubleCheck.ts:456`).
        assert!(staff().require_merchant_scope(Some("merchant-1")).is_ok());
    }

    #[test]
    fn unbound_merchant_principals_fail_closed() {
        let unbound_session = Principal {
            merchant_id: None,
            ..merchant_user()
        };
        assert!(unbound_session.is_merchant_shaped());
        assert!(!unbound_session.is_merchant());
        assert_eq!(
            unbound_session
                .require_merchant()
                .expect_err("unbound")
                .code,
            "MERCHANT_SCOPE_REQUIRED"
        );
        assert_eq!(
            unbound_session
                .require_merchant_scope(None)
                .expect_err("unbound scope")
                .code,
            "MERCHANT_SCOPE_REQUIRED"
        );
        assert_eq!(
            unbound_session
                .require_merchant_scope(Some("merchant-1"))
                .expect_err("unbound resource scope")
                .code,
            "MERCHANT_SCOPE_REQUIRED"
        );

        let unbound_token = Principal {
            merchant_id: None,
            ..token_principal()
        };
        assert!(unbound_token.is_merchant_shaped());
        assert_eq!(
            unbound_token.require_merchant().expect_err("unbound").code,
            "MERCHANT_SCOPE_REQUIRED"
        );
    }

    #[test]
    fn application_scope_restricts_scoped_users() {
        assert!(merchant_user()
            .require_application_scope(Some("app-1"))
            .is_ok());
        assert_eq!(
            merchant_user()
                .require_application_scope(Some("app-2"))
                .expect_err("scope")
                .code,
            "APP_SCOPE_VIOLATION"
        );
        assert!(merchant_user().require_application_scope(None).is_ok());
        // Unscoped principal: the whole merchant.
        let unscoped = Principal {
            app_scope_ids: vec![],
            ..merchant_user()
        };
        assert!(unscoped.require_application_scope(Some("app-9")).is_ok());
    }

    #[test]
    fn merchant_write_policy_implications_are_the_documented_set() {
        for needed in [
            "merchant:read",
            "payment:read",
            "link:write",
            "link:read",
            "event:read",
            "report:read",
        ] {
            assert!(authority_satisfies("merchant:write", needed), "{needed}");
        }
        for needed in [
            "payment:write",
            "webhook:manage",
            "report_engine:run",
            "user:manage",
        ] {
            assert!(!authority_satisfies("merchant:write", needed), "{needed}");
        }
        assert!(authority_satisfies("payment:write", "link:read"));
        assert!(!authority_satisfies("merchant:read", "merchant:write"));
    }

    #[test]
    fn merchant_authority_helpers_use_the_implications() {
        // `merchant:write` implies `link:write` and (as MERCHANT_ADMIN) `user:manage`.
        assert!(merchant_user()
            .require_merchant_authority(&["link:write"])
            .is_ok());
        assert!(merchant_user()
            .require_merchant_authority(&["user:manage"])
            .is_ok());
        // `report_engine:author` is implied for a MERCHANT_ADMIN too.
        assert!(merchant_user()
            .require_merchant_authority(&["report_engine:author"])
            .is_ok());
        assert_eq!(
            merchant_user()
                .require_merchant_authority(&["merchant:approve", "system:write"])
                .expect_err("denied")
                .code,
            "AUTHORITY_REQUIRED"
        );
    }
}
