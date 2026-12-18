//! Gateway wire-contract tests: canonical provider status mapping (Fake Rails / blueprint
//! robustness), required-output validation, path parameter validation and refund inputs/idempotency.

mod support;

use std::sync::Arc;
use std::time::Duration;

use pg_domain_flow::PaymentStatus;
use pg_egress::credentials::{GatewayAuthConfig, GatewayCredentials};
use pg_egress::executor::{EgressClient, EgressConfig};
use pg_egress::target::{EgressPolicy, HostAllowlist, SystemResolver};
use pg_egress::token_cache::TokenKey;
use pg_egress::{ApiConsumerAuth, AuthPlacement};
use pg_flow_engine::adapters::BoundEgress;
use pg_flow_engine::{
    AssertionOp, CanonicalStepStatus, ConfirmOptions, CredentialResolver, EgressPort, FlowPhase,
    FlowStep, HttpMethod, IdempotencyConfig, IdempotencyMode, InitiateOptions, OutputStore,
    ParameterPlace, ParameterSource, RetryPolicy, SideEffect, StatusRule, StepContext,
    StepExecutor, StepExecutorOptions, StepOutput, StepParameter, TrustedSuccessFacts,
};
use serde_json::{json, Map, Value};
use support::*;

fn executor(egress: Arc<FakeEgress>) -> StepExecutor {
    StepExecutor::new(
        egress,
        Arc::new(pg_flow_engine::FixedClock::at(1_700_000_000_000)),
        Arc::new(pg_flow_engine::CounterRng::new(1)),
    )
    .with_options(StepExecutorOptions {
        allowed_hosts: Some(vec![API_HOST.to_owned()]),
        ..StepExecutorOptions::default()
    })
}

fn step_context(phase: FlowPhase) -> StepContext {
    let attempt = default_attempt();
    let mut context = StepContext::phase(phase, attempt.context_map());
    context.credentials = FixedCredentials::moamalat().credentials(&attempt);
    context
}

#[tokio::test]
async fn canonical_paid_status_succeeds_without_matching_a_legacy_status_rule() {
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json(
        "/confirm",
        200,
        json!({
            "status": "PAID",
            "reference": "ORD-1",
            "transaction_id": "TX-1",
            "amount": "100.0000",
            "currency": "LYD",
            "environment": "LIVE"
        }),
    );
    let step = FlowStep::json(
        "confirm",
        HttpMethod::Post,
        format!("https://{API_HOST}/confirm"),
    )
    .side_effect(SideEffect::MovesMoney)
    .status_rules(vec![StatusRule::equals(
        "status",
        "SUCCESS",
        CanonicalStepStatus::Succeeded,
    )]);
    let mut context = step_context(FlowPhase::Submit);
    let result = executor(egress)
        .execute(&step, &mut context)
        .await
        .expect("step");
    assert_eq!(result.status, CanonicalStepStatus::Succeeded);
    assert_eq!(result.output.provider_reference.as_deref(), None);
}

#[tokio::test]
async fn canonical_wrong_otp_maps_to_retryable_otp_awaiting_customer() {
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json(
        "/confirm",
        200,
        json!({
            "reference": "ORD-1",
            "status": "AWAITING_CUSTOMER",
            "success": false,
            "error": "WRONG_OTP",
            "retryable": true
        }),
    );
    // The legacy blueprint only knows INVALID_OTP.
    let step = FlowStep::json(
        "confirm",
        HttpMethod::Post,
        format!("https://{API_HOST}/confirm"),
    )
    .side_effect(SideEffect::MovesMoney)
    .status_rules(vec![StatusRule::equals(
        "status",
        "INVALID_OTP",
        CanonicalStepStatus::AwaitingCustomer,
    )
    .with_error("RETRYABLE_OTP")]);
    let mut context = step_context(FlowPhase::Submit);
    let result = executor(egress)
        .execute(&step, &mut context)
        .await
        .expect("step");
    assert_eq!(result.status, CanonicalStepStatus::AwaitingCustomer);
    assert_eq!(result.canonical_error.as_deref(), Some("RETRYABLE_OTP"));
}

#[tokio::test]
async fn canonical_failed_status_maps_failed_with_the_provider_error() {
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json(
        "/confirm",
        200,
        json!({
            "status": "FAILED",
            "error": "INSUFFICIENT_FUNDS",
            "message": "Insufficient funds"
        }),
    );
    let step = FlowStep::json(
        "confirm",
        HttpMethod::Post,
        format!("https://{API_HOST}/confirm"),
    )
    .side_effect(SideEffect::MovesMoney);
    let mut context = step_context(FlowPhase::Submit);
    let result = executor(egress)
        .execute(&step, &mut context)
        .await
        .expect("step");
    assert_eq!(result.status, CanonicalStepStatus::Failed);
    assert_eq!(
        result.canonical_error.as_deref(),
        Some("INSUFFICIENT_FUNDS")
    );
}

#[tokio::test]
async fn an_unmatched_2xx_money_step_fails_closed_to_unknown() {
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json("/confirm", 200, json!({"ok": true}));
    let step = FlowStep::json(
        "confirm",
        HttpMethod::Post,
        format!("https://{API_HOST}/confirm"),
    )
    .side_effect(SideEffect::MovesMoney)
    .retry_policy(RetryPolicy::Never);
    let mut context = step_context(FlowPhase::Submit);
    let result = executor(egress.clone())
        .execute(&step, &mut context)
        .await
        .expect("step");
    assert_eq!(result.status, CanonicalStepStatus::Unknown);
    assert_eq!(
        result.canonical_error.as_deref(),
        Some("UNMATCHED_GATEWAY_RESPONSE")
    );
    assert_eq!(egress.count(), 1);
}

#[tokio::test]
async fn a_read_only_2xx_step_without_status_fields_still_succeeds() {
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json("/health", 200, json!({"ok": true}));
    let step = FlowStep::json(
        "check",
        HttpMethod::Get,
        format!("https://{API_HOST}/health"),
    );
    let mut context = step_context(FlowPhase::Verify);
    let result = executor(egress)
        .execute(&step, &mut context)
        .await
        .expect("step");
    assert_eq!(result.status, CanonicalStepStatus::Succeeded);
}

#[tokio::test]
async fn moamalat_pending_action_code_is_not_mapped_to_failed() {
    let step = FlowStep::json(
        "verify",
        HttpMethod::Get,
        format!("https://{API_HOST}/GetTransactionStatus"),
    )
    .status_rules(vec![
        StatusRule::equals("Approved", true, CanonicalStepStatus::Succeeded),
        StatusRule::equals("ActionCode", "00", CanonicalStepStatus::Succeeded),
        StatusRule {
            selector: "ActionCode".to_owned(),
            op: AssertionOp::NotEquals,
            value: Some(json!("00")),
            canonical_status: CanonicalStepStatus::Failed,
            canonical_substatus: None,
            canonical_error: Some("TERMINAL_DECLINE".to_owned()),
        },
    ]);

    // Pending ActionCode "09" must not be classified as FAILED by the NOT_EQUALS rule.
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json(
        "/GetTransactionStatus",
        200,
        json!({"Approved": false, "ActionCode": "09", "AmountTrxn": "100.0000"}),
    );
    let mut context = step_context(FlowPhase::Verify);
    let result = executor(egress)
        .execute(&step, &mut context)
        .await
        .expect("pending");
    assert_eq!(result.status, CanonicalStepStatus::Verifying);
    assert_eq!(result.canonical_error, None);

    // ActionCode "00" succeeds even when Approved is absent.
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json(
        "/GetTransactionStatus",
        200,
        json!({"ActionCode": "00", "TransactionId": "T-1"}),
    );
    let mut context = step_context(FlowPhase::Verify);
    let result = executor(egress)
        .execute(&step, &mut context)
        .await
        .expect("success");
    assert_eq!(result.status, CanonicalStepStatus::Succeeded);

    // A failure ActionCode still fails.
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json(
        "/GetTransactionStatus",
        200,
        json!({"Approved": false, "ActionCode": "05"}),
    );
    let mut context = step_context(FlowPhase::Verify);
    let result = executor(egress)
        .execute(&step, &mut context)
        .await
        .expect("decline");
    assert_eq!(result.status, CanonicalStepStatus::Failed);
    assert_eq!(result.canonical_error.as_deref(), Some("TERMINAL_DECLINE"));
}

#[tokio::test]
async fn required_outputs_treat_null_and_empty_values_as_absent() {
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json(
        "/confirm",
        200,
        json!({"status": "PAID", "transaction_id": null, "note": "", "missing": {"nested": null}}),
    );
    let step = FlowStep::json(
        "confirm",
        HttpMethod::Post,
        format!("https://{API_HOST}/confirm"),
    )
    .side_effect(SideEffect::MovesMoney)
    .outputs(vec![
        StepOutput::new(
            "transaction_id",
            Some("transaction_id"),
            OutputStore::ProviderRef,
            true,
        ),
        StepOutput::new("note", Some("note"), OutputStore::State, false),
        StepOutput::new("nested", Some("missing.nested"), OutputStore::Public, false),
    ]);
    let mut context = step_context(FlowPhase::Submit);
    let result = executor(egress)
        .execute(&step, &mut context)
        .await
        .expect("step");
    assert_eq!(result.status, CanonicalStepStatus::Unknown);
    assert!(result
        .canonical_error
        .as_deref()
        .is_some_and(|error| error.contains("MISSING_REQUIRED_OUTPUT: transaction_id")));
    // Absent optional outputs are not inserted as null/blank keys.
    assert!(!result.output.state.contains_key("note"));
    assert!(!result.output.public.contains_key("nested"));

    // A read-only step with a missing required output fails (not succeeds).
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json("/verify", 200, json!({"status": "SUCCESS"}));
    let step = FlowStep::json(
        "verify",
        HttpMethod::Get,
        format!("https://{API_HOST}/verify"),
    )
    .outputs(vec![StepOutput::state("status", "missing_field", true)]);
    let mut context = step_context(FlowPhase::Verify);
    let result = executor(egress)
        .execute(&step, &mut context)
        .await
        .expect("step");
    assert_eq!(result.status, CanonicalStepStatus::Failed);
    assert!(result
        .canonical_error
        .as_deref()
        .is_some_and(|error| error.contains("MISSING_REQUIRED_OUTPUT: status")));
}

#[tokio::test]
async fn path_parameters_reject_null_and_empty_values() {
    let step = FlowStep::json(
        "confirm",
        HttpMethod::Post,
        format!("https://{API_HOST}/pay/{{transfer_uuid}}/confirm"),
    )
    .parameters(vec![StepParameter::new(
        ParameterPlace::Path,
        "transfer_uuid",
        ParameterSource::State,
        Some("transfer_uuid"),
    )]);

    // Missing state value (null) is refused with a clear parameter error.
    let egress = Arc::new(FakeEgress::new());
    let mut context = step_context(FlowPhase::Submit);
    let error = executor(egress.clone())
        .execute(&step, &mut context)
        .await
        .expect_err("missing path parameter");
    assert_eq!(error.code, "MISSING_URL_PARAMETER");
    assert_eq!(egress.count(), 0);

    // Blank string is also refused, never substituted as an empty path segment.
    let mut context = step_context(FlowPhase::Submit);
    context
        .state
        .insert("transfer_uuid".to_owned(), json!("   "));
    let error = executor(egress.clone())
        .execute(&step, &mut context)
        .await
        .expect_err("empty path parameter");
    assert_eq!(error.code, "MISSING_URL_PARAMETER");
    assert_eq!(egress.count(), 0);

    // A present value renders normally.
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json("/pay/T-1/confirm", 200, json!({"status": "PAID"}));
    let mut context = step_context(FlowPhase::Submit);
    context
        .state
        .insert("transfer_uuid".to_owned(), json!("T-1"));
    executor(egress.clone())
        .execute(&step, &mut context)
        .await
        .expect("present parameter");
    assert_eq!(
        egress.requests()[0].url,
        format!("https://{API_HOST}/pay/T-1/confirm")
    );
}

async fn mock_gateway_server(body: &'static str) -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        let mut buffer = [0_u8; 8192];
        let _ = stream.read(&mut buffer).await;
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(response.as_bytes()).await;
        let _ = stream.shutdown().await;
    });
    port
}

fn http_bound_egress(port: u16) -> Arc<dyn EgressPort> {
    let mut policy = EgressPolicy::new(HostAllowlist::new(&["127.0.0.1"]));
    policy.allow_insecure_http = true;
    policy.allow_private_hosts = true;
    policy.extra_ports = vec![port];
    let config = EgressConfig::new(policy, Arc::new(SystemResolver)).with_timeouts(
        Duration::from_millis(500),
        Duration::from_millis(2_000),
        Duration::from_millis(2_000),
    );
    let client = Arc::new(EgressClient::new(config).expect("egress client"));
    let mut auth = GatewayAuthConfig::new(ApiConsumerAuth::ApiKey {
        placement: AuthPlacement::Header,
    });
    auth.header_name = Some("X-API-KEY".to_owned());
    let credentials = GatewayCredentials::from_pairs([("apiKey", "secret-key")]);
    let bound = BoundEgress::new(
        client,
        auth,
        credentials,
        TokenKey::new("gateway-1", "credential-1", "LIVE"),
        5_000,
        "attempt-1",
    );
    Arc::new(bound)
}

#[tokio::test]
async fn canonical_paid_status_over_a_real_http_mock_gateway_succeeds() {
    use pg_flow_engine::policy::OutboundPolicyOptions;
    use pg_provider_policy::{DeploymentEnvironment, ExecutionPlane, PolicyContext};

    let port = mock_gateway_server(
        r#"{"status":"PAID","reference":"ORD-1","provider_reference":"TX-1","amount":"100.0000","currency":"LYD","environment":"LIVE"}"#,
    )
    .await;
    let policy = OutboundPolicyOptions {
        policy_context: PolicyContext::new(DeploymentEnvironment::Test, ExecutionPlane::Sandbox),
        provider_source: Some("EMULATED_FAKE_RAILS".to_owned()),
        provider_environment: Some("EMULATOR".to_owned()),
        endpoint_class: None,
        gateway_allowed_hosts: Vec::new(),
        emulator_hosts: vec!["127.0.0.1".to_owned()],
        emulator_extra_ports: vec![port],
        allow_insecure_http_emulator: true,
        official_extra_ports: Vec::new(),
    };
    let executor = StepExecutor::new(
        http_bound_egress(port),
        Arc::new(pg_flow_engine::FixedClock::at(1_700_000_000_000)),
        Arc::new(pg_flow_engine::CounterRng::new(1)),
    )
    .with_options(StepExecutorOptions::default())
    .with_outbound_policy(policy);
    let step = FlowStep::json(
        "confirm",
        HttpMethod::Post,
        format!("http://127.0.0.1:{port}/confirm"),
    )
    .side_effect(SideEffect::MovesMoney);
    let mut context = step_context(FlowPhase::Submit);
    let result = executor.execute(&step, &mut context).await.expect("step");
    assert_eq!(result.status, CanonicalStepStatus::Succeeded);
    assert_eq!(
        result.response.as_ref().and_then(|v| v["status"].as_str()),
        Some("PAID")
    );
}

fn state_refund_flow() -> StaticFlow {
    otp_flow().phase(
        FlowPhase::Refund,
        vec![FlowStep::json(
            "refund",
            HttpMethod::Post,
            format!("https://{API_HOST}/refund"),
        )
        .side_effect(SideEffect::MovesMoney)
        .retry_policy(RetryPolicy::Never)
        .point_of_no_return(true)
        .parameters(vec![
            StepParameter::new(
                ParameterPlace::Body,
                "amount",
                ParameterSource::State,
                Some("amount"),
            ),
            StepParameter::new(
                ParameterPlace::Body,
                "adjustment_id",
                ParameterSource::State,
                Some("adjustmentId"),
            ),
        ])
        .idempotency(IdempotencyConfig {
            mode: IdempotencyMode::Header,
            key_name: Some("Idempotency-Key".to_owned()),
            source_template: Some("{attempt.reference}".to_owned()),
        })
        .status_rules(vec![StatusRule::equals(
            "status",
            "DECLINED",
            CanonicalStepStatus::Failed,
        )
        .with_error("REFUND_DECLINED")])],
    )
}

#[tokio::test]
async fn refund_reads_state_amount_and_adjustment_and_uses_a_unique_key() {
    let mut attempt = default_attempt();
    attempt.status = PaymentStatus::Succeeded;
    attempt.settled_amount = Some(dec("100.0000"));
    let harness = HarnessBuilder::new(attempt)
        .static_flow(state_refund_flow())
        .build();
    harness
        .egress
        .enqueue_json("/refund", 200, json!({"status": "PARTIALLY_REFUNDED"}));
    harness
        .egress
        .enqueue_json("/refund", 200, json!({"status": "REFUNDED"}));

    let partial = harness
        .engine
        .refund("attempt-1", dec("40.0000"), "adjustment-1")
        .await
        .expect("partial refund");
    assert_eq!(partial.status, PaymentStatus::PartiallyRefunded);
    let first = harness.egress.requests()[0].clone();
    let first_body: Value =
        serde_json::from_str(&body_text(&first).expect("body")).expect("json body");
    assert_eq!(first_body["amount"], json!("40.0000"));
    assert_eq!(first_body["adjustment_id"], json!("adjustment-1"));
    assert_eq!(
        first.headers.get("idempotency-key").map(String::as_str),
        Some("ORD-1:adjustment-1")
    );

    let full = harness
        .engine
        .refund("attempt-1", dec("100.0000"), "adjustment-2")
        .await
        .expect("second refund");
    assert_eq!(full.status, PaymentStatus::Refunded);
    let second = harness.egress.requests()[1].clone();
    let second_body: Value =
        serde_json::from_str(&body_text(&second).expect("body")).expect("json body");
    assert_eq!(second_body["amount"], json!("100.0000"));
    assert_eq!(second_body["adjustment_id"], json!("adjustment-2"));
    assert_eq!(
        second.headers.get("idempotency-key").map(String::as_str),
        Some("ORD-1:adjustment-2")
    );
    assert_ne!(
        first.headers.get("idempotency-key"),
        second.headers.get("idempotency-key"),
        "each refund adjustment must use a distinct idempotency key"
    );
}

#[tokio::test]
async fn fake_rails_canonical_paid_response_finalizes_through_trusted_facts() {
    let harness = HarnessBuilder::default_attempt()
        .static_flow(otp_flow())
        .build();
    harness.egress.enqueue_json(
        "/verify",
        200,
        json!({"result": {"status": "OTP_SENT", "process_id": "P-1"}}),
    );
    harness.egress.enqueue_json(
        "/confirm",
        200,
        json!({
            "reference": "ORD-1",
            "our_reference": "ORD-1",
            "provider_reference": "TX-1",
            "transaction_id": "TX-1",
            "status": "PAID",
            "amount": "100.0000",
            "currency": "LYD",
            "env": "LIVE",
            "environment": "LIVE",
            "success": true
        }),
    );
    harness
        .engine
        .initiate(
            "attempt-1",
            &form(&[("customer_mobile", json!("0912345678"))]),
            InitiateOptions::default(),
        )
        .await
        .expect("initiate");
    let confirmed = harness
        .engine
        .confirm("attempt-1", &otp("123456"), ConfirmOptions::default())
        .await
        .expect("confirm");
    assert_eq!(confirmed.status, PaymentStatus::Succeeded);
    assert_eq!(harness.ledger.confirmations().len(), 1);
}

#[test]
fn trusted_success_facts_accept_canonical_paid_and_reject_untrusted_statuses() {
    let mut attempt = default_attempt();
    attempt.total_charged_amount = dec("100.0000");
    attempt.env = pg_flow_engine::Environment::Live;
    let mut evidence = Map::new();
    evidence.insert("status".to_owned(), json!("PAID"));
    evidence.insert("reference".to_owned(), json!("ORD-1"));
    evidence.insert("amount".to_owned(), json!("100.0000"));
    evidence.insert("currency".to_owned(), json!("LYD"));
    evidence.insert("environment".to_owned(), json!("LIVE"));
    let trusted = pg_flow_engine::verify_trusted_success_facts(&evidence, &attempt);
    assert!(trusted.trusted, "{trusted:?}");
    assert_eq!(
        trusted.facts,
        TrustedSuccessFacts {
            status: true,
            reference: true,
            amount: true,
            currency: true,
            environment: true
        }
    );

    let mut pending = evidence.clone();
    pending.insert("status".to_owned(), json!("AWAITING_CUSTOMER"));
    assert!(!pg_flow_engine::verify_trusted_success_facts(&pending, &attempt).trusted);
}
