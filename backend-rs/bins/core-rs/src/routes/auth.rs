//! The P3 authenticated sample: `GET /internal/admin/auth/me`.
//!
//! TS shape (`core-back/api/internal/admin.ts:1104`): `{platformName, version, suspended,
//! communication}` where `communication` is the boolean-only `publicCommunicationStatus`
//! projection (`null` when the settings read fails, exactly like the TS `try/catch`).
//!
//! S-SEC-03/the historical compatibility note: the route stays authenticated (Staff policy) in both stacks. The dispatcher
//! calls [`me_authenticated`], which adds the read-only public communication status; [`me`] is the
//! legacy synchronous form kept for the probe/unit tests and embedders.
//!
//! The authenticated principal is added under `principal` so the double check is observable. This
//! route is a P3 probe (see `bins/core-rs/README.md`): the real admin auth module lands in P7-T02
//! and keeps the S-SEC-03 Staff policy (historical compatibility note); it is never public.

#![forbid(unsafe_code)]

use ntex::web::HttpRequest;
use ntex::web::HttpResponse;
use pg_domain_auth::{Principal, PrincipalKind};
use serde_json::{json, Value};

use crate::routes::common;
use crate::state::AppState;

/// Split apparatus: keep the TS version derivation in one place (`GIT_COMMIT.slice(0, 12)`).
#[must_use]
pub fn version_label(commit: Option<&str>) -> String {
    match commit.filter(|value| !value.is_empty()) {
        Some(commit) => commit.chars().take(12).collect(),
        None => "dev".to_owned(),
    }
}

/// The principal view exposed by the probe (never includes the token or the raw claims).
#[must_use]
pub fn principal_json(principal: &Principal) -> serde_json::Value {
    json!({
        "kind": match principal.kind {
            PrincipalKind::Session => "session",
            PrincipalKind::ApiToken => "apiToken",
        },
        "userId": principal.user_id,
        "role": principal.role,
        "merchantId": principal.merchant_id,
        "applicationId": principal.application_id,
        "authorities": principal.authorities,
        "scopes": principal.scopes,
        "appScopeIds": principal.app_scope_ids,
        "sessionChannel": principal.session_channel.map(pg_domain_auth::Channel::as_str),
    })
}

/// The response body shared by the sync and async forms.
fn me_body(commit: Option<&str>, principal: &Principal, communication: Value) -> Value {
    json!({
        "platformName": "Payment Gateway",
        "version": version_label(commit),
        "suspended": false,
        "communication": communication,
        "principal": principal_json(principal),
    })
}

/// `GET /internal/admin/auth/me` (legacy synchronous form; `communication` is `null`).
///
/// The HTTP dispatcher uses [`me_authenticated`]. This form stays for probe/unit tests and
/// embedders that cannot await the settings read.
#[must_use]
pub fn me(state: &AppState, principal: &Principal) -> HttpResponse {
    common::json_ok(&me_body(
        state.config.commit.as_deref(),
        principal,
        Value::Null,
    ))
}

/// `GET /internal/admin/auth/me` with the read-only public communication status.
///
/// This is the TS-equivalent form and the one the dispatcher calls:
/// `Handler::AuthMe => routes::auth::me_authenticated(state, principal).await`.
pub async fn me_authenticated(state: &AppState, principal: &Principal) -> HttpResponse {
    let communication = common::authenticated_communication_status(state).await;
    common::json_ok(&me_body(
        state.config.commit.as_deref(),
        principal,
        communication,
    ))
}

/// Keep the request parameter available for future headers without an unused-import warning.
pub fn has_request_id(request: &HttpRequest) -> bool {
    request.headers().contains_key("x-request-id")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn principal(kind: PrincipalKind, role: &str, merchant_id: Option<&str>) -> Principal {
        Principal {
            kind,
            user_id: Some("00000000-0000-4000-8000-000000000001".to_owned()),
            role: Some(role.to_owned()),
            merchant_id: merchant_id.map(str::to_owned),
            application_id: None,
            authorities: vec!["merchant:read".to_owned()],
            scopes: Vec::new(),
            token_id: None,
            token_plane: None,
            session_jti: None,
            session_exp: None,
            session_channel: Some(pg_domain_auth::Channel::Admin),
            app_scope_ids: Vec::new(),
        }
    }

    #[test]
    fn version_is_the_first_twelve_commit_characters() {
        assert_eq!(version_label(Some("0123456789abcdef")), "0123456789ab");
        assert_eq!(version_label(Some("abc")), "abc");
        assert_eq!(version_label(None), "dev");
        assert_eq!(version_label(Some("")), "dev");
    }

    #[test]
    fn the_authenticated_body_embeds_the_communication_status() {
        let principal = principal(PrincipalKind::Session, "COMPLIANCE", None);
        let body = me_body(
            Some("0123456789abcdef"),
            &principal,
            json!({ "emailConfigured": true, "maintenance": Value::Null }),
        );
        assert_eq!(body["platformName"], "Payment Gateway");
        assert_eq!(body["version"], "0123456789ab");
        assert_eq!(body["suspended"], false);
        assert_eq!(body["communication"]["emailConfigured"], true);
        assert_eq!(body["communication"]["maintenance"], Value::Null);
        assert_eq!(body["principal"]["kind"], "session");
        assert_eq!(body["principal"]["role"], "COMPLIANCE");
        assert_eq!(
            body["principal"]["sessionChannel"],
            serde_json::json!("admin")
        );
    }

    #[test]
    fn the_sync_form_keeps_the_legacy_null_projection() {
        let principal = principal(PrincipalKind::Session, "COMPLIANCE", None);
        let body = me_body(None, &principal, Value::Null);
        assert_eq!(body["communication"], Value::Null);
        assert_eq!(body["version"], "dev");
    }
}
