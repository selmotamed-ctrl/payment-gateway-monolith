//! Layer 2 and Layer 3 parity with the TypeScript verifier, plus the snapshot hash.
//!
//! The OTP gold-standard example is the transcript's own example, so these tests also prove that
//! the kit the admin downloads actually verifies and imports.

use pg_spec_importer::schema::{decode_integration_spec, snapshot_json};
use pg_spec_importer::validator::validate_spec_semantics;
use pg_spec_importer::{simulate_spec, SimulateOptions};
use serde_json::{json, Value};

fn otp_spec() -> Value {
    serde_json::from_str(include_str!("fixtures/otp-spec.json")).expect("otp spec fixture")
}

fn redirect_spec() -> Value {
    serde_json::from_str(include_str!("fixtures/redirect-spec.json"))
        .expect("redirect spec fixture")
}

fn without_vectors(mut value: Value) -> Value {
    value["test_vectors"] = json!([]);
    value
}

#[test]
fn the_otp_example_decodes_and_normalises_with_the_typescript_snapshot() {
    let spec = decode_integration_spec(&otp_spec()).expect("the gold-standard example is valid");
    let snapshot = snapshot_json(&spec);
    assert_eq!(
        snapshot.encode_utf16().count(),
        5449,
        "the normalised snapshot length must match JSON.stringify(parsed)"
    );
    assert_eq!(
        pg_crypto::sha256_hex(snapshot.as_bytes()),
        "1f343f5be0d1aee337c4469e4d4228eb4b8e97a4df5d9dfe29044960ef7ed88e",
        "the snapshot hash is the gateway-version contentHash"
    );
}

#[test]
fn defaults_are_applied_like_zod() {
    let spec = decode_integration_spec(&otp_spec()).expect("valid");
    assert_eq!(spec.gateway.country, "LY");
    assert_eq!(spec.gateway.risk_class, "NORMAL");
    assert_eq!(spec.gateway.aliases, vec!["acme"]);
    assert_eq!(spec.rail.currency, "LYD");
    assert_eq!(spec.rail_route.min_amount, "1.0000");
    assert_eq!(spec.rail_route.mismatch_policy.tolerance_amount, "0.0100");
    assert_eq!(spec.settings.timeout_ms, 15000);
    assert_eq!(spec.settings.max_response_bytes, 2_097_152);
    assert_eq!(spec.settings.gateway_timezone, "Africa/Tripoli");
    assert!(spec.environments[0].enabled);
    assert!(spec.confirmation_channels.is_empty());
    assert_eq!(spec.test_vectors[0].phase, "INITIATE");
    // The OTP example pins these.
    assert_eq!(spec.settings.amount_scale, 1000);
    assert_eq!(spec.settings.amount_format, "INTEGER_MINOR_UNITS");
}

#[test]
fn layer_two_warns_without_a_live_environment() {
    let mut value = otp_spec();
    value["environments"].as_array_mut().expect("array").pop();
    let spec = decode_integration_spec(&value).expect("still schema-valid");
    let result = validate_spec_semantics(&spec);
    assert!(result
        .warnings
        .iter()
        .any(|warning| warning.code == "MISSING_LIVE_ENVIRONMENT"));
}

#[test]
fn layer_two_rejects_private_hosts_and_unpinned_base_urls() {
    let mut value = otp_spec();
    value["environments"][0]["base_urls"]["api"] = json!("https://127.0.0.1");
    let spec = decode_integration_spec(&value).expect("schema-valid");
    let result = validate_spec_semantics(&spec);
    let codes: Vec<&str> = result
        .errors
        .iter()
        .map(|error| error.code.as_str())
        .collect();
    assert!(codes.contains(&"HOST_NOT_ALLOWED"));
    assert!(codes.contains(&"PRIVATE_HOST_BLOCKED"));
}

#[test]
fn layer_two_rejects_money_moving_verify_steps() {
    let mut value = otp_spec();
    value["flows"][0]["phase"] = json!("VERIFY");
    value["flows"][0]["steps"][0]["side_effect"] = json!("MOVES_MONEY");
    let spec = decode_integration_spec(&value).expect("schema-valid");
    let result = validate_spec_semantics(&spec);
    assert!(result
        .errors
        .iter()
        .any(|error| error.code == "VERIFY_MONEY_STEP_FORBIDDEN"));
}

#[test]
fn layer_two_rejects_unknown_placeholders_and_unsafe_retries() {
    let mut value = otp_spec();
    value["flows"][0]["steps"][0]["url_template"] = json!("{nope}/verify");
    value["flows"][1]["steps"][0]["retry_policy"] = json!("SAFE");
    let spec = decode_integration_spec(&value).expect("schema-valid");
    let result = validate_spec_semantics(&spec);
    let codes: Vec<&str> = result
        .errors
        .iter()
        .map(|error| error.code.as_str())
        .collect();
    assert!(codes.contains(&"UNKNOWN_URL_PLACEHOLDER"));
    assert!(codes.contains(&"MOVES_MONEY_RETRY_NOT_NEVER"));
}

#[test]
fn layer_two_requires_test_vectors_and_a_submit_flow_for_otp() {
    let mut value = without_vectors(otp_spec());
    value["flows"] = json!([{ "phase": "INITIATE", "steps": [{
        "id": "verify-phone", "type": "HTTP", "method": "POST",
        "url_template": "{api}/verify", "side_effect": "READ_ONLY"
    }]}]);
    let spec = decode_integration_spec(&value).expect("schema-valid");
    let result = validate_spec_semantics(&spec);
    let codes: Vec<&str> = result
        .errors
        .iter()
        .map(|error| error.code.as_str())
        .collect();
    assert!(codes.contains(&"SUBMIT_PHASE_MISSING"));
    assert!(codes.contains(&"TEST_VECTORS_MISSING"));
}

#[test]
fn layer_two_rejects_weak_channels_and_bad_crypto_references() {
    let mut value = otp_spec();
    value["confirmation_channels"] = json!([{
        "type": "WEBHOOK",
        "path_token": "acme-webhook-token",
        "crypto_profile": "missing-profile",
        "verify_method": "SHARED_TOKEN"
    }]);
    let spec = decode_integration_spec(&value).expect("schema-valid");
    let result = validate_spec_semantics(&spec);
    let codes: Vec<&str> = result
        .errors
        .iter()
        .map(|error| error.code.as_str())
        .collect();
    assert!(codes.contains(&"UNKNOWN_CRYPTO_PROFILE"));
    assert!(codes.contains(&"WEAK_VERIFICATION_REQUIRES_INQUIRY"));
}

#[test]
fn the_redirect_example_reports_the_transcript_base_url_gap() {
    // The TS transcript's redirect example lists a `return` base URL on another host but does not
    // add it to `allowed_hosts`; the faithful verifier refuses it. Recorded, not "fixed", so the
    // downloaded kit stays byte-identical.
    let spec = decode_integration_spec(&redirect_spec()).expect("schema-valid");
    let result = validate_spec_semantics(&spec);
    assert!(!result.valid);
    assert!(result
        .errors
        .iter()
        .any(|error| error.code == "HOST_NOT_ALLOWED"
            && error.path == "environments[0].base_urls.return"));
}

#[tokio::test]
async fn the_otp_example_passes_all_four_layers() {
    let report = simulate_spec(&otp_spec(), &SimulateOptions::default()).await;
    assert!(report.valid, "errors: {:?}", report.errors);
    assert_eq!(report.spec_version.as_deref(), Some("1.0"));
    assert_eq!(report.layers.len(), 4);
    assert!(report.layers.iter().all(|layer| layer.passed));
    assert_eq!(report.summary.gateway_code.as_deref(), Some("acme-otp"));
    assert_eq!(report.summary.collection_mode.as_deref(), Some("OTP_PULL"));
    assert_eq!(report.summary.vector_count, 2);
    assert_eq!(report.summary.passed_vectors, 2);
    assert_eq!(report.summary.flow_phases, vec!["INITIATE", "SUBMIT"]);
    assert_eq!(report.summary.error_count, 0);
    assert!(report.ai_repair_prompt.is_none());
    assert!(report.normalized_spec.is_some());
    assert_eq!(
        report.required_credentials[0].key, "MID",
        "the portal renders a field per declared credential"
    );

    let initiate = &report.vector_results[0];
    assert!(initiate.passed);
    assert_eq!(initiate.status.as_deref(), Some("AWAITING_CUSTOMER"));
    assert_eq!(initiate.extractions["process_id"], json!("PROC-1"));
    assert_eq!(initiate.requests.len(), 1);
    assert_eq!(initiate.requests[0].method, "POST");
    // The simulator merges every environment's base URLs in order (the LIVE entry wins), exactly
    // like the TS builder; the vector's transport is in-memory, so no host is contacted.
    assert_eq!(initiate.requests[0].url, "https://api.acme.ly/verify");
    assert!(
        initiate.requests[0].body.contains("Amount=100000"),
        "the amount pipeline must scale 100.0000 by 1000: {}",
        initiate.requests[0].body
    );
    assert!(initiate.requests[0].body.contains("MID="));
    assert!(initiate.requests[0].body.contains("SecureHash="));

    let submit = &report.vector_results[1];
    assert!(submit.passed);
    assert_eq!(submit.status.as_deref(), Some("SUCCEEDED"));
    assert_eq!(submit.extractions["settled_amount"], json!("100.0000"));
    assert_eq!(submit.extractions["transaction_id"], json!("TX-9"));
}

#[tokio::test]
async fn a_vector_mismatch_produces_the_repair_prompt() {
    let mut value = otp_spec();
    value["test_vectors"][1]["expect"]["status"] = json!("FAILED");
    value["test_vectors"][1]["expect"]["extractions"] = json!({ "settled_amount": "999.0000" });
    let report = simulate_spec(&value, &SimulateOptions::default()).await;
    assert!(!report.valid);
    assert!(report.layers[2].error_count >= 2);
    let prompt = report.ai_repair_prompt.expect("the AI repair prompt");
    assert!(prompt
        .starts_with("The integration-spec.json you produced failed the platform's verification."));
    assert!(prompt.contains("[VECTOR_STATUS_MISMATCH] at test_vectors[1].expect.status"));
    assert!(prompt.contains(
        "[VECTOR_EXTRACTION_MISMATCH] at test_vectors[1].expect.extractions.settled_amount"
    ));
    assert!(prompt.contains("spec_version must stay \"1.0\"."));
}

#[tokio::test]
async fn a_schema_failure_short_circuits_with_layer_one() {
    let mut value = otp_spec();
    value["gateway"]["code"] = json!("Acme");
    let report = simulate_spec(&value, &SimulateOptions::default()).await;
    assert!(!report.valid);
    assert!(!report.layers[0].passed || report.spec_version.is_none());
    assert_eq!(report.errors[0].code, "SCHEMA_INVALID");
    assert_eq!(report.errors[0].path, "gateway.code");
    assert!(report.errors[0]
        .ai_fix_hint
        .contains("must be a lowercase slug"));
    assert!(report.normalized_spec.is_none());
    assert!(report.ai_repair_prompt.is_some());
}

#[tokio::test]
async fn the_collision_checker_reports_the_taken_codes() {
    struct Taken;
    #[async_trait::async_trait]
    impl pg_spec_importer::CollisionChecker for Taken {
        async fn check(
            &self,
            spec: &pg_spec_importer::IntegrationSpec,
        ) -> Result<pg_spec_importer::CollisionResult, String> {
            assert_eq!(spec.gateway.code, "acme-otp");
            Ok(pg_spec_importer::CollisionResult {
                gateway_exists: true,
                rail_code_exists: false,
                version_count: 3,
            })
        }
    }
    let checker = Taken;
    let options = SimulateOptions {
        collision_checker: Some(&checker),
        ..SimulateOptions::default()
    };
    let report = simulate_spec(&otp_spec(), &options).await;
    assert!(report.valid);
    let collision = report.collision.expect("collision");
    assert!(collision.gateway_exists);
    assert_eq!(collision.version_count, 3);
    assert!(report.layers[3].passed);
}

#[tokio::test]
async fn a_failed_collision_check_never_reports_a_layer_four_pass() {
    struct Broken;
    #[async_trait::async_trait]
    impl pg_spec_importer::CollisionChecker for Broken {
        async fn check(
            &self,
            _spec: &pg_spec_importer::IntegrationSpec,
        ) -> Result<pg_spec_importer::CollisionResult, String> {
            Err("database unavailable".to_owned())
        }
    }
    let checker = Broken;
    let options = SimulateOptions {
        collision_checker: Some(&checker),
        ..SimulateOptions::default()
    };
    let report = simulate_spec(&otp_spec(), &options).await;
    assert!(!report.valid);
    assert!(!report.layers[3].passed);
    assert_eq!(report.layers[3].error_count, 1);
    assert!(report.collision.is_none());
    assert_eq!(
        report.errors.last().map(|error| error.code.as_str()),
        Some("COLLISION_CHECK_FAILED")
    );
    assert!(report.ai_repair_prompt.is_some());
}
