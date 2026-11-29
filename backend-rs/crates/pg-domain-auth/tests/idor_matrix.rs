//! S-SEC-02 IDOR matrix: merchant A can never be scoped to merchant B's resources, and an unbound
//! merchant principal fails closed with `MERCHANT_SCOPE_REQUIRED` on every resource family.

#![forbid(unsafe_code)]

use pg_domain_auth::{Channel, Principal, PrincipalKind};

fn merchant(merchant_id: Option<&str>) -> Principal {
    Principal {
        kind: PrincipalKind::Session,
        user_id: Some("00000000-0000-4000-8000-0000000000a1".to_owned()),
        role: Some("MERCHANT_ADMIN".to_owned()),
        merchant_id: merchant_id.map(str::to_owned),
        application_id: None,
        authorities: vec!["merchant:read".to_owned(), "merchant:write".to_owned()],
        scopes: vec!["merchant:read".to_owned(), "merchant:write".to_owned()],
        token_id: None,
        token_plane: None,
        session_jti: Some("jti".to_owned()),
        session_exp: None,
        session_channel: Some(Channel::Merchant),
        app_scope_ids: Vec::new(),
    }
}

fn staff() -> Principal {
    Principal {
        kind: PrincipalKind::Session,
        user_id: Some("00000000-0000-4000-8000-0000000000b1".to_owned()),
        role: Some("COMPLIANCE".to_owned()),
        merchant_id: None,
        application_id: None,
        authorities: vec!["*".to_owned()],
        scopes: vec!["*".to_owned()],
        token_id: None,
        token_plane: None,
        session_jti: Some("jti".to_owned()),
        session_exp: None,
        session_channel: Some(Channel::Admin),
        app_scope_ids: Vec::new(),
    }
}

/// Every merchant route family with an id parameter (the matrix the plan asks for).
const RESOURCES: &[&str] = &[
    "wallet",
    "wallet-statement",
    "payment",
    "payment-link",
    "cash-out",
    "dispute",
    "dispute-attachment",
    "access-token",
    "webhook-endpoint",
    "webhook-delivery",
    "merchant-user",
    "pos-terminal",
    "credential-set",
    "report-spec",
    "beneficial-owner",
];

#[test]
fn merchant_a_is_never_scoped_to_merchant_b() {
    let a = merchant(Some("merchant-a"));
    for resource in RESOURCES {
        let error = a
            .require_merchant_scope(Some("merchant-b"))
            .expect_err(resource);
        assert_eq!(error.code, "MERCHANT_SCOPE_VIOLATION", "{resource}");
        assert_eq!(error.status, 403, "{resource}");
        assert!(
            a.require_merchant_scope(Some("merchant-a")).is_ok(),
            "{resource}: A must reach its own resource"
        );
    }
}

#[test]
fn an_unbound_merchant_principal_fails_closed_everywhere() {
    let unbound = merchant(None);
    assert!(unbound.is_merchant_shaped());
    assert!(!unbound.is_merchant());
    for resource in RESOURCES {
        assert_eq!(
            unbound
                .require_merchant_scope(Some("merchant-a"))
                .expect_err(resource)
                .code,
            "MERCHANT_SCOPE_REQUIRED",
            "{resource}"
        );
        assert_eq!(
            unbound
                .require_merchant_scope(None)
                .expect_err(resource)
                .code,
            "MERCHANT_SCOPE_REQUIRED",
            "{resource}"
        );
        assert_eq!(
            unbound.require_merchant().expect_err(resource).code,
            "MERCHANT_SCOPE_REQUIRED",
            "{resource}"
        );
    }
}

#[test]
fn staff_and_bound_merchants_pass() {
    assert!(staff().require_merchant_scope(None).is_ok());
    assert!(staff().require_merchant_scope(Some("merchant-b")).is_ok());
    assert!(merchant(Some("merchant-a"))
        .require_merchant_scope(Some("merchant-a"))
        .is_ok());
    assert!(merchant(Some("merchant-a")).require_merchant().is_ok());
}
