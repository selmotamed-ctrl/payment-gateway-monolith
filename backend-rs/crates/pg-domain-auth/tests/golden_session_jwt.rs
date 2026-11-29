//! Golden vectors for session JWTs (`session-jwt.json`).
//!
//! Generated from `core-back/lib/auth/index.ts`. The token bytes are fixed inputs; `verify_session`
//! is the real Rust port under test.

use chrono::{TimeZone, Utc};
use pg_domain_auth::{
    verify_session, verify_session_for_channel, AuthError, Channel, VerifiedSession,
};
use serde::Deserialize;

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/session-jwt.json"
));

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    master_key: String,
    session_key_hex: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    #[serde(default)]
    channel: Option<String>,
    token: String,
    #[serde(default)]
    expected: Option<Expected>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expected {
    sub: String,
    role: String,
    merchant_id: Option<String>,
    authorities: Vec<String>,
    app_scope_ids: Vec<String>,
    mfa: bool,
    jti: Option<String>,
    exp: Option<i64>,
    issued_at: Option<i64>,
    channel: Option<String>,
}

fn now() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 29, 0, 0, 0)
        .single()
        .expect("fixed instant")
}

fn channel_name(value: pg_domain_auth::Channel) -> &'static str {
    value.as_str()
}

/// Verify one vector case the way `verifySessionToken(token, channel?)` does.
///
/// The vector's `channel` field is a `SessionChannel` name (`"admin"`, `"merchant"`, …), not a JWT
/// audience (`"payment-gateway-admin"`). Mapping it through [`Channel`] is what applies the expected
/// channel; passing the raw name to `Audience::parse` would yield `None` and accept every audience.
fn verify_case(case: &Case, master_key: &str) -> Result<VerifiedSession, AuthError> {
    match case.channel.as_deref() {
        Some(name) => {
            let channel = Channel::parse(name)
                .unwrap_or_else(|| panic!("{}: unknown channel '{name}'", case.id));
            verify_session_for_channel(&case.token, master_key, channel, now())
        }
        None => verify_session(&case.token, master_key, None, now()),
    }
}

#[test]
fn the_session_key_matches_the_typescript_hkdf() {
    let file: File = serde_json::from_str(VECTOR).expect("session vectors");
    let key = pg_domain_auth::session_key(&file.master_key).expect("derived key");
    assert_eq!(
        pg_crypto::encode_output(&key, pg_crypto::OutputEncoding::HexLower),
        file.session_key_hex
    );
}

#[test]
fn valid_tokens_verify_with_the_expected_claims() {
    let file: File = serde_json::from_str(VECTOR).expect("session vectors");
    let mut verified = 0;
    for case in &file.cases {
        let Some(expected) = case.expected.as_ref() else {
            continue;
        };
        let session = verify_case(case, &file.master_key)
            .unwrap_or_else(|error| panic!("{}: {error:?}", case.id));
        let claims = &session.claims;
        assert_eq!(claims.sub, expected.sub, "{}", case.id);
        assert_eq!(claims.role, expected.role, "{}", case.id);
        assert_eq!(claims.merchant_id, expected.merchant_id, "{}", case.id);
        assert_eq!(claims.authorities, expected.authorities, "{}", case.id);
        assert_eq!(claims.app_scope_ids, expected.app_scope_ids, "{}", case.id);
        assert_eq!(claims.mfa, expected.mfa, "{}", case.id);
        assert_eq!(claims.jti, expected.jti, "{}", case.id);
        assert_eq!(claims.exp, expected.exp, "{}", case.id);
        assert_eq!(claims.iat, expected.issued_at, "{}", case.id);
        assert_eq!(
            session.channel.map(channel_name),
            expected.channel.as_deref(),
            "{}",
            case.id
        );
        verified += 1;
    }
    assert_eq!(
        verified, 4,
        "three channel tokens + the no-channel verification"
    );
}

#[test]
fn invalid_tokens_are_refused() {
    let file: File = serde_json::from_str(VECTOR).expect("session vectors");
    let mut refused = 0;
    for case in &file.cases {
        if case.error.is_none() {
            continue;
        }
        assert!(
            verify_case(case, &file.master_key).is_err(),
            "{} should be refused",
            case.id
        );
        refused += 1;
    }
    assert_eq!(refused, 6);
}
