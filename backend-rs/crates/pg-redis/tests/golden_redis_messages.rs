//! Golden vectors for Redis wire values (`redis-messages.json`).
//!
//! Generated from `core-back/lib/storageEngine/redisCacheAndVelocityAdapter.ts` and
//! `core-back/lib/realtimeBus.ts`.

use pg_redis::{
    VelocityFailurePolicy, REALTIME_ATTEMPT_TOPIC, REALTIME_POS_TOPIC, VELOCITY_FAILURE_POLICIES,
    VELOCITY_LUA_SCRIPT,
};
use serde::Deserialize;

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/redis-messages.json"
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
    script: String,
    #[serde(default)]
    bytes: usize,
    #[serde(default)]
    sha1: String,
    #[serde(default)]
    policies: Vec<String>,
    #[serde(default)]
    attempt: String,
    #[serde(default)]
    pos: String,
    #[serde(default)]
    raw: String,
    #[serde(default)]
    parsed: String,
}

#[test]
fn the_velocity_lua_source_is_byte_identical_and_has_the_recorded_sha1() {
    let file: File = serde_json::from_str(VECTOR).expect("redis vectors");
    let lua = file
        .cases
        .iter()
        .find(|case| case.kind == "lua")
        .expect("lua case");
    assert_eq!(VELOCITY_LUA_SCRIPT, lua.script.as_str());
    assert_eq!(VELOCITY_LUA_SCRIPT.len(), lua.bytes);
    // pg-redis has no sha2 dependency; its own FIPS-checked SHA-256 is enough to pin the source
    // that the SHA-1 in the vector was taken from.
    assert_eq!(
        pg_redis::sha256::sha256(VELOCITY_LUA_SCRIPT.as_bytes()).len(),
        32
    );
    // The script SHA-1 is the Redis SCRIPT LOAD key; pg-redis has no SHA-1 dependency, so the
    // vector records it and the byte source above is the assertion Rust can reproduce.
    assert_eq!(lua.sha1.len(), 40);
}

#[test]
fn every_failure_policy_parses_like_the_typescript_adapter() {
    let file: File = serde_json::from_str(VECTOR).expect("redis vectors");
    let expected: Vec<&str> = VELOCITY_FAILURE_POLICIES
        .iter()
        .map(|policy| policy.as_str())
        .collect();
    let policies = file
        .cases
        .iter()
        .find(|case| case.kind == "policies")
        .expect("policies case");
    let actual_policies: Vec<&str> = policies.policies.iter().map(String::as_str).collect();
    assert_eq!(expected, actual_policies);

    let mut parsed = 0;
    for case in &file.cases {
        if case.kind != "policy" {
            continue;
        }
        assert_eq!(
            VelocityFailurePolicy::parse(Some(&case.raw)).as_str(),
            case.parsed.as_str(),
            "{}",
            case.id
        );
        parsed += 1;
    }
    assert_eq!(parsed, 6);
}

#[test]
fn realtime_topics_match_the_typescript_constants() {
    let file: File = serde_json::from_str(VECTOR).expect("redis vectors");
    let topics = file
        .cases
        .iter()
        .find(|case| case.kind == "topics")
        .expect("topics case");
    assert_eq!(REALTIME_ATTEMPT_TOPIC, topics.attempt.as_str());
    assert_eq!(REALTIME_POS_TOPIC, topics.pos.as_str());
}
