//! Golden vectors for API-token hashing, authority maps and IP allow-lists (`api-token.json`).
//!
//! Generated from `core-back/lib/auth/index.ts` and
//! `core-back/api/middleware/authDoubleCheck.ts`.

use pg_domain_auth::{hash_access_token, ip_allowed, ip_within_cidr, parse_authorities};
use serde::Deserialize;
use serde_json::Value;

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/api-token.json"
));

#[derive(Deserialize)]
struct File {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    id: String,
    kind: String,
    #[serde(default)]
    token: String,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    parsed: Vec<String>,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    cidr: String,
    #[serde(default)]
    within: bool,
    #[serde(default)]
    cidrs: Vec<String>,
    #[serde(default)]
    allowed: bool,
}

#[test]
fn token_hashes_match_sha256() {
    let file: File = serde_json::from_str(VECTOR).expect("api-token vectors");
    let mut count = 0;
    for case in &file.cases {
        if case.kind != "hash" {
            continue;
        }
        assert_eq!(hash_access_token(&case.token), case.sha256, "{}", case.id);
        count += 1;
    }
    assert_eq!(count, 7);
}

#[test]
fn authority_maps_parse_like_the_typescript_helper() {
    let file: File = serde_json::from_str(VECTOR).expect("api-token vectors");
    let mut count = 0;
    for case in &file.cases {
        if case.kind != "authorities" {
            continue;
        }
        assert_eq!(parse_authorities(&case.value), case.parsed, "{}", case.id);
        count += 1;
    }
    assert_eq!(count, 5);
}

#[test]
fn cidr_matching_matches_the_typescript_helper() {
    let file: File = serde_json::from_str(VECTOR).expect("api-token vectors");
    let mut within = 0;
    let mut allow = 0;
    for case in &file.cases {
        match case.kind.as_str() {
            "ip" => {
                assert_eq!(
                    ip_within_cidr(case.address.as_deref().unwrap_or_default(), &case.cidr),
                    case.within,
                    "{}",
                    case.id
                );
                within += 1;
            }
            "allow" => {
                assert_eq!(
                    ip_allowed(case.address.as_deref(), &case.cidrs),
                    case.allowed,
                    "{}",
                    case.id
                );
                allow += 1;
            }
            _ => {}
        }
    }
    assert_eq!(within, 8);
    assert_eq!(allow, 4);
}
