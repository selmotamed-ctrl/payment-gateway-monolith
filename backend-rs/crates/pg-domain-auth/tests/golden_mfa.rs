//! Golden vectors for MFA code hashes and limits (`mfa.json`).
//!
//! Generated from `core-back/lib/auth/index.ts` and `core-back/lib/auth/mfaChallenges.ts`.

use pg_domain_auth::{
    hash_mfa_code, mfa_key, verify_mfa_code, MFA_MAX_ATTEMPTS, MFA_MAX_ISSUES_PER_WINDOW,
    MFA_TTL_MS,
};
use serde::Deserialize;

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/mfa.json"
));

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    master_key: String,
    mfa_key_hex: String,
    max_attempts: u32,
    ttl_ms: i64,
    max_issues_per_window: u32,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    user_id: String,
    code: String,
    hash: String,
    verifies: bool,
}

#[test]
fn the_mfa_key_and_limits_match_the_typescript_constants() {
    let file: File = serde_json::from_str(VECTOR).expect("mfa vectors");
    let key = mfa_key(&file.master_key).expect("derived mfa key");
    assert_eq!(
        pg_crypto::encode_output(&key, pg_crypto::OutputEncoding::HexLower),
        file.mfa_key_hex
    );
    assert_eq!(file.max_attempts, MFA_MAX_ATTEMPTS);
    assert_eq!(file.ttl_ms, MFA_TTL_MS);
    assert_eq!(
        usize::try_from(file.max_issues_per_window).expect("max issues fits usize"),
        MFA_MAX_ISSUES_PER_WINDOW
    );
}

#[test]
fn every_code_hash_matches_and_verifies() {
    let file: File = serde_json::from_str(VECTOR).expect("mfa vectors");
    let key = mfa_key(&file.master_key).expect("derived mfa key");
    assert_eq!(file.cases.len(), 20);
    for case in &file.cases {
        let hash = hash_mfa_code(&key, &case.user_id, &case.code);
        assert_eq!(hash, case.hash, "{}", case.id);
        assert_eq!(
            verify_mfa_code(&key, &case.user_id, &case.code, &case.hash),
            case.verifies,
            "{}",
            case.id
        );
        let wrong = if case.code == "999999" {
            "000000"
        } else {
            "999999"
        };
        assert!(
            !verify_mfa_code(&key, &case.user_id, wrong, &case.hash),
            "{} accepted a wrong code",
            case.id
        );
    }
}
