//! Provider-policy egress matrix tests (AD-04/AD-07, CORE-A-02/09).
//!
//! Each case builds a StepExecutor with an explicit `OutboundPolicyOptions` and asserts both the
//! decision (error code, no packet sent on denial) and the destination rules (HTTPS/TLS, private
//! and metadata rejection, allowlists) for all provider classes × deployment environments ×
//! execution planes and host classes.

mod support;

use std::sync::Arc;

use pg_flow_engine::policy::OutboundPolicyOptions;
use pg_flow_engine::{
    FlowPhase, FlowStep, HttpMethod, StepContext, StepExecutor, StepExecutorOptions,
};
use pg_provider_policy::{
    DeploymentEnvironment, ExecutionPlane, PolicyContext, ProviderEnvironment, ProviderSource,
};
use serde_json::{json, Map, Value};
use support::*;

fn context() -> StepContext {
    StepContext::phase(FlowPhase::Submit, Map::new())
}

fn executor_with(egress: Arc<FakeEgress>, policy: OutboundPolicyOptions) -> StepExecutor {
    StepExecutor::new(
        egress,
        Arc::new(pg_flow_engine::FixedClock::at(1_700_000_000_000)),
        Arc::new(pg_flow_engine::CounterRng::new(1)),
    )
    .with_options(StepExecutorOptions::default())
    .with_outbound_policy(policy)
}

fn policy_context(environment: DeploymentEnvironment, plane: ExecutionPlane) -> PolicyContext {
    PolicyContext::new(environment, plane)
}

fn policy(
    context: PolicyContext,
    source: ProviderSource,
    environment: ProviderEnvironment,
) -> OutboundPolicyOptions {
    let mut options = OutboundPolicyOptions::new(context, source.as_str(), environment.as_str());
    options.emulator_extra_ports = vec![8444, 4003];
    options.allow_insecure_http_emulator = true;
    options
}

#[allow(clippy::result_large_err)]
async fn execute_url(
    egress: Arc<FakeEgress>,
    policy: OutboundPolicyOptions,
    url: &str,
) -> Result<pg_flow_engine::StepExecutionResult, pg_flow_engine::EngineError> {
    let step = FlowStep::json("call", HttpMethod::Get, url.to_owned());
    executor_with(egress, policy)
        .execute(&step, &mut context())
        .await
}

fn assert_denied(
    result: Result<pg_flow_engine::StepExecutionResult, pg_flow_engine::EngineError>,
    expected_code: &str,
    egress: &FakeEgress,
) {
    let error = match result {
        Err(error) => error,
        Ok(result) => panic!("expected denial {expected_code}, got {result:?}"),
    };
    assert_eq!(error.code, expected_code, "{error}");
    assert_eq!(
        egress.count(),
        0,
        "a denied destination must not send a request"
    );
}

#[tokio::test]
async fn official_production_live_allows_only_https_public_allowlisted_hosts() {
    let context = policy_context(DeploymentEnvironment::Production, ExecutionPlane::Live);
    let mut options = policy(
        context,
        ProviderSource::OfficialProvider,
        ProviderEnvironment::Production,
    );
    options.gateway_allowed_hosts = vec!["api.provider.example".to_owned()];

    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json("/pay", 200, json!({"status": "PAID"}));
    execute_url(
        egress.clone(),
        options.clone(),
        "https://api.provider.example/pay",
    )
    .await
    .expect("official live HTTPS");
    assert_eq!(egress.count(), 1);

    // Plain HTTP is refused before any packet.
    let egress = Arc::new(FakeEgress::new());
    assert_denied(
        execute_url(
            egress.clone(),
            options.clone(),
            "http://api.provider.example/pay",
        )
        .await,
        "DESTINATION_NOT_ALLOWED",
        &egress,
    );

    // A public IPv6 literal on the allowlist is a valid official destination.
    let mut ipv6_options = options.clone();
    ipv6_options.gateway_allowed_hosts = vec!["[2606:2800:220:1:248:1893:25c8:1946]".to_owned()];
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json("/pay", 200, json!({"ok": true}));
    execute_url(
        egress.clone(),
        ipv6_options,
        "https://[2606:2800:220:1:248:1893:25c8:1946]/pay",
    )
    .await
    .expect("official live IPv6 HTTPS");

    // A host outside the configured gateway allowlist is refused.
    let egress = Arc::new(FakeEgress::new());
    assert_denied(
        execute_url(
            egress.clone(),
            options.clone(),
            "https://other.provider.example/pay",
        )
        .await,
        "DESTINATION_NOT_ALLOWED",
        &egress,
    );

    // Private/loopback/metadata destinations are refused even if explicitly allowlisted.
    for host in [
        "127.0.0.1",
        "10.0.0.5",
        "169.254.169.254",
        "[::1]",
        "[fe80::1]",
        "[fd00:ec2::254]",
        "metadata.google.internal",
        "localhost",
    ] {
        let mut private_options = options.clone();
        private_options.gateway_allowed_hosts.push(host.to_owned());
        private_options
            .gateway_allowed_hosts
            .push(format!("{host}:443"));
        let egress = Arc::new(FakeEgress::new());
        let url = format!("https://{host}/pay");
        assert_denied(
            execute_url(egress.clone(), private_options, &url).await,
            "DESTINATION_NOT_ALLOWED",
            &egress,
        );
    }
}

#[tokio::test]
async fn live_production_emulated_is_forbidden_and_cannot_target_fake_rails() {
    let context = policy_context(DeploymentEnvironment::Production, ExecutionPlane::Live);
    let mut options = policy(
        context,
        ProviderSource::EmulatedFakeRails,
        ProviderEnvironment::Emulator,
    );
    options.emulator_hosts = vec!["fake-rails.internal".to_owned()];
    let egress = Arc::new(FakeEgress::new());
    let error = execute_url(
        egress.clone(),
        options,
        "https://fake-rails.internal:8444/rails",
    )
    .await
    .expect_err("production Live forbids emulated providers");
    assert_eq!(error.code, "PROVIDER_POLICY_VIOLATION");
    assert_eq!(egress.count(), 0);
}

#[tokio::test]
async fn official_sandbox_never_targets_fake_rails_private_or_plain_http() {
    let context = policy_context(DeploymentEnvironment::Production, ExecutionPlane::Sandbox);
    let mut options = policy(
        context,
        ProviderSource::OfficialProvider,
        ProviderEnvironment::Sandbox,
    );
    options.gateway_allowed_hosts = vec![
        "sandbox.provider.example".to_owned(),
        "fake-rails.internal".to_owned(),
        "10.0.0.5".to_owned(),
    ];
    options.emulator_hosts = vec!["fake-rails.internal".to_owned()];
    options.emulator_extra_ports = vec![8444];

    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json("/pay", 200, json!({"ok": true}));
    execute_url(
        egress.clone(),
        options.clone(),
        "https://sandbox.provider.example/pay",
    )
    .await
    .expect("official sandbox HTTPS");
    assert_eq!(egress.count(), 1);
    assert!(!egress.requests()[0]
        .headers
        .contains_key("x-pg-environment"));

    for (url, code) in [
        (
            "http://sandbox.provider.example/pay",
            "DESTINATION_NOT_ALLOWED",
        ),
        ("https://fake-rails.internal/pay", "DESTINATION_NOT_ALLOWED"),
        (
            "https://fake-rails.internal:8444/pay",
            "DESTINATION_NOT_ALLOWED",
        ),
        ("https://10.0.0.5/pay", "DESTINATION_NOT_ALLOWED"),
        (
            "https://169.254.169.254/latest/meta-data",
            "DESTINATION_NOT_ALLOWED",
        ),
    ] {
        let egress = Arc::new(FakeEgress::new());
        assert_denied(
            execute_url(egress.clone(), options.clone(), url).await,
            code,
            &egress,
        );
    }
}

#[tokio::test]
async fn emulated_sandbox_allows_only_the_configured_emulator_allowlist() {
    let context = policy_context(DeploymentEnvironment::Test, ExecutionPlane::Sandbox);
    let mut options = policy(
        context,
        ProviderSource::EmulatedFakeRails,
        ProviderEnvironment::Emulator,
    );
    options.emulator_hosts = vec!["fake-rails.internal".to_owned(), "127.0.0.1".to_owned()];
    options.gateway_allowed_hosts = vec!["sandbox.provider.example".to_owned()];

    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json("/rails/edfali", 200, json!({"ok": true}));
    execute_url(
        egress.clone(),
        options.clone(),
        "http://fake-rails.internal:8444/rails/edfali",
    )
    .await
    .expect("emulated HTTP allowlisted host");
    assert_eq!(
        egress.requests()[0].url,
        "http://fake-rails.internal:8444/rails/edfali"
    );
    assert!(!egress.requests()[0]
        .headers
        .contains_key("x-pg-merchant-id"));

    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json("/rails", 200, json!({"ok": true}));
    execute_url(
        egress.clone(),
        options.clone(),
        "http://127.0.0.1:8444/rails",
    )
    .await
    .expect("emulated loopback allowlisted host");

    for (url, code) in [
        // Emulated classification must never target an official provider host.
        (
            "https://sandbox.provider.example/pay",
            "DESTINATION_NOT_ALLOWED",
        ),
        // Unknown host.
        ("http://evil.internal:8444/rails", "DESTINATION_NOT_ALLOWED"),
        // Port not configured.
        (
            "http://fake-rails.internal:9000/rails",
            "DESTINATION_NOT_ALLOWED",
        ),
        // Metadata is refused even though emulated allows private networks.
        (
            "http://169.254.169.254/latest/meta-data",
            "DESTINATION_NOT_ALLOWED",
        ),
        (
            "http://metadata.google.internal/",
            "DESTINATION_NOT_ALLOWED",
        ),
        ("http://[fd00:ec2::254]/latest", "DESTINATION_NOT_ALLOWED"),
    ] {
        let egress = Arc::new(FakeEgress::new());
        assert_denied(
            execute_url(egress.clone(), options.clone(), url).await,
            code,
            &egress,
        );
    }

    // Missing emulator allowlist fails closed.
    let mut empty = policy(
        context,
        ProviderSource::EmulatedFakeRails,
        ProviderEnvironment::Emulator,
    );
    empty.emulator_hosts = Vec::new();
    let egress = Arc::new(FakeEgress::new());
    assert_denied(
        execute_url(
            egress.clone(),
            empty,
            "http://fake-rails.internal:8444/rails",
        )
        .await,
        "HOST_ALLOWLIST_EMPTY",
        &egress,
    );
}

#[tokio::test]
async fn production_sandbox_emulated_requires_https() {
    let context = policy_context(DeploymentEnvironment::Production, ExecutionPlane::Sandbox);
    let mut options = policy(
        context,
        ProviderSource::EmulatedFakeRails,
        ProviderEnvironment::Emulator,
    );
    options.emulator_hosts = vec!["fake-rails.internal".to_owned()];
    let egress = Arc::new(FakeEgress::new());
    assert_denied(
        execute_url(
            egress.clone(),
            options,
            "http://fake-rails.internal:8444/rails",
        )
        .await,
        "DESTINATION_NOT_ALLOWED",
        &egress,
    );
}

#[tokio::test]
async fn testing_server_live_emulated_requires_attestation_and_configured_host() {
    let unattested = policy_context(DeploymentEnvironment::Test, ExecutionPlane::Live);
    let mut options = policy(
        unattested,
        ProviderSource::EmulatedFakeRails,
        ProviderEnvironment::Emulator,
    );
    options.emulator_hosts = vec!["fake-rails.internal".to_owned()];
    let egress = Arc::new(FakeEgress::new());
    let error = execute_url(
        egress.clone(),
        options.clone(),
        "http://fake-rails.internal:8444/rails",
    )
    .await
    .expect_err("unattested testing Live forbids emulated");
    assert_eq!(error.code, "PROVIDER_POLICY_VIOLATION");
    assert_eq!(egress.count(), 0);

    let attested =
        policy_context(DeploymentEnvironment::Test, ExecutionPlane::Live).with_testing_server(true);
    let mut context_options = policy(
        attested,
        ProviderSource::EmulatedFakeRails,
        ProviderEnvironment::Emulator,
    );
    context_options.emulator_hosts = vec!["fake-rails.internal".to_owned()];
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json("/rails", 200, json!({"ok": true}));
    execute_url(
        egress.clone(),
        context_options.clone(),
        "http://fake-rails.internal:8444/rails",
    )
    .await
    .expect("attested testing Live emulated allowlisted host");
    assert_eq!(egress.count(), 1);

    let egress = Arc::new(FakeEgress::new());
    assert_denied(
        execute_url(
            egress.clone(),
            context_options.clone(),
            "http://other.internal:8444/rails",
        )
        .await,
        "DESTINATION_NOT_ALLOWED",
        &egress,
    );

    // Forged attestation in production never activates testing-server Live emulation.
    let production = policy_context(DeploymentEnvironment::Production, ExecutionPlane::Live)
        .with_testing_server(true);
    assert!(!production.testing_server_active());
    let egress = Arc::new(FakeEgress::new());
    let mut production_options = policy(
        production,
        ProviderSource::EmulatedFakeRails,
        ProviderEnvironment::Emulator,
    );
    production_options.emulator_hosts = vec!["fake-rails.internal".to_owned()];
    assert_denied(
        execute_url(
            egress.clone(),
            production_options,
            "http://fake-rails.internal:8444/rails",
        )
        .await,
        "PROVIDER_POLICY_VIOLATION",
        &egress,
    );
}

#[tokio::test]
async fn testing_server_live_official_sandbox_requires_the_opt_in_flag() {
    let attested =
        policy_context(DeploymentEnvironment::Test, ExecutionPlane::Live).with_testing_server(true);
    let mut options = policy(
        attested,
        ProviderSource::OfficialProvider,
        ProviderEnvironment::Sandbox,
    );
    options.gateway_allowed_hosts = vec!["sandbox.provider.example".to_owned()];
    let egress = Arc::new(FakeEgress::new());
    let error = execute_url(
        egress.clone(),
        options.clone(),
        "https://sandbox.provider.example/pay",
    )
    .await
    .expect_err("official sandbox on Live requires opt-in");
    assert_eq!(error.code, "PROVIDER_POLICY_VIOLATION");
    assert_eq!(egress.count(), 0);

    let opted_in = attested.with_official_sandbox_on_live(true);
    let mut options = policy(
        opted_in,
        ProviderSource::OfficialProvider,
        ProviderEnvironment::Sandbox,
    );
    options.gateway_allowed_hosts = vec!["sandbox.provider.example".to_owned()];
    let egress = Arc::new(FakeEgress::new());
    egress.enqueue_json("/pay", 200, json!({"ok": true}));
    execute_url(
        egress.clone(),
        options,
        "https://sandbox.provider.example/pay",
    )
    .await
    .expect("opted-in official sandbox on testing Live");
    assert_eq!(egress.count(), 1);
}

#[tokio::test]
async fn missing_or_unknown_classification_fails_closed() {
    let context = policy_context(DeploymentEnvironment::Test, ExecutionPlane::Sandbox);
    for (source, environment, expected_code) in [
        (None, Some("EMULATOR"), "PROVIDER_POLICY_UNRESOLVED"),
        (
            Some("EMULATED_FAKE_RAILS"),
            None,
            "PROVIDER_POLICY_UNRESOLVED",
        ),
        (
            Some("UNKNOWN_SOURCE"),
            Some("EMULATOR"),
            "PROVIDER_POLICY_UNRESOLVED",
        ),
        (
            Some("EMULATED_FAKE_RAILS"),
            Some("SANDBOX"),
            "PROVIDER_POLICY_VIOLATION",
        ),
        (
            Some("OFFICIAL_PROVIDER"),
            Some("EMULATOR"),
            "PROVIDER_POLICY_VIOLATION",
        ),
    ] {
        let mut options = policy(
            context,
            ProviderSource::OfficialProvider,
            ProviderEnvironment::Sandbox,
        );
        options.provider_source = source.map(str::to_owned);
        options.provider_environment = environment.map(str::to_owned);
        options.gateway_allowed_hosts = vec!["sandbox.provider.example".to_owned()];
        let egress = Arc::new(FakeEgress::new());
        assert_denied(
            execute_url(
                egress.clone(),
                options,
                "https://sandbox.provider.example/pay",
            )
            .await,
            expected_code,
            &egress,
        );
    }
}

#[tokio::test]
async fn explicit_endpoint_class_must_match_the_provider_class() {
    let context = policy_context(DeploymentEnvironment::Test, ExecutionPlane::Sandbox);
    let mut options = policy(
        context,
        ProviderSource::OfficialProvider,
        ProviderEnvironment::Sandbox,
    );
    options.gateway_allowed_hosts = vec!["sandbox.provider.example".to_owned()];
    options.endpoint_class = Some("OFFICIAL_PRODUCTION_API".to_owned());
    let egress = Arc::new(FakeEgress::new());
    assert_denied(
        execute_url(
            egress.clone(),
            options,
            "https://sandbox.provider.example/pay",
        )
        .await,
        "DESTINATION_NOT_ALLOWED",
        &egress,
    );

    let mut emulator_control = policy(
        context,
        ProviderSource::EmulatedFakeRails,
        ProviderEnvironment::Emulator,
    );
    emulator_control.emulator_hosts = vec!["fake-rails.internal".to_owned()];
    emulator_control.endpoint_class = Some("EMULATOR_CONTROL_API".to_owned());
    let egress = Arc::new(FakeEgress::new());
    assert_denied(
        execute_url(
            egress.clone(),
            emulator_control,
            "http://fake-rails.internal:8444/rails",
        )
        .await,
        "DESTINATION_NOT_ALLOWED",
        &egress,
    );
}

#[tokio::test]
async fn all_matrix_combinations_are_denied_or_allowed_consistently() {
    // Exhaustive deployment × plane × source × environment check at the executor boundary:
    // a forbidden provider class must never send a request, even to an allowlisted host.
    let deployments = [
        DeploymentEnvironment::Development,
        DeploymentEnvironment::Test,
        DeploymentEnvironment::Staging,
        DeploymentEnvironment::Production,
    ];
    let planes = [ExecutionPlane::Live, ExecutionPlane::Sandbox];
    let classes = [
        (
            ProviderSource::EmulatedFakeRails,
            ProviderEnvironment::Emulator,
        ),
        (
            ProviderSource::OfficialProvider,
            ProviderEnvironment::Sandbox,
        ),
        (
            ProviderSource::OfficialProvider,
            ProviderEnvironment::Production,
        ),
    ];
    for deployment in deployments {
        for plane in planes {
            for attested in [false, true] {
                for allow_sb in [false, true] {
                    let context = PolicyContext {
                        deployment_environment: deployment,
                        testing_server_attested: attested,
                        allow_official_sandbox_on_live: allow_sb,
                        execution_plane: plane,
                    };
                    for (source, environment) in classes {
                        let allowed_by_policy =
                            pg_provider_policy::validate_provider_classification(
                                &context,
                                source,
                                environment,
                            )
                            .is_ok();
                        let mut options = policy(context, source, environment);
                        options.emulator_hosts = vec!["fake-rails.internal".to_owned()];
                        options.gateway_allowed_hosts = vec!["sandbox.provider.example".to_owned()];
                        let url = match (source, environment) {
                            (ProviderSource::EmulatedFakeRails, ProviderEnvironment::Emulator) => {
                                if deployment.is_production() {
                                    "https://fake-rails.internal:8444/rails"
                                } else {
                                    "http://fake-rails.internal:8444/rails"
                                }
                            }
                            _ => "https://sandbox.provider.example/pay",
                        };
                        let egress = Arc::new(FakeEgress::new());
                        egress.enqueue_json("/pay", 200, json!({"status": "PAID"}));
                        egress.enqueue_json("/rails", 200, json!({"status": "PAID"}));
                        let result = execute_url(egress.clone(), options, url).await;
                        if !allowed_by_policy {
                            match result {
                                Err(error) => {
                                    assert!(
                                        matches!(
                                            error.code.as_str(),
                                            "PROVIDER_POLICY_VIOLATION" | "DESTINATION_NOT_ALLOWED"
                                        ),
                                        "deployment={deployment:?} plane={plane:?} attested={attested} allow_sb={allow_sb} class=({source:?},{environment:?}) unexpected error {error:?}"
                                    );
                                    assert_eq!(egress.count(), 0);
                                }
                                Ok(value) => panic!(
                                    "forbidden class sent a request: deployment={deployment:?} plane={plane:?} attested={attested} allow_sb={allow_sb} class=({source:?},{environment:?}) result={value:?}"
                                ),
                            }
                        } else {
                            assert!(
                                result.is_ok(),
                                "allowed class refused: deployment={deployment:?} plane={plane:?} attested={attested} allow_sb={allow_sb} class=({source:?},{environment:?}) error={result:?}"
                            );
                            assert_eq!(egress.count(), 1);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn metadata_and_private_detection_covers_ipv4_and_ipv6() {
    assert!(pg_flow_engine::policy::is_metadata_destination(
        "169.254.169.254"
    ));
    assert!(pg_flow_engine::policy::is_metadata_destination(
        "fd00:ec2::254"
    ));
    assert!(pg_flow_engine::policy::is_metadata_destination(
        "[::ffff:169.254.169.254]"
    ));
    assert!(!pg_flow_engine::policy::is_metadata_destination(
        "api.provider.example"
    ));
    assert!(pg_flow_engine::policy::is_private_or_local_host(
        "127.0.0.1"
    ));
    assert!(pg_flow_engine::policy::is_private_or_local_host("::1"));
    assert!(pg_flow_engine::policy::is_private_or_local_host("10.1.2.3"));
    assert!(pg_flow_engine::policy::is_private_or_local_host(
        "service.local"
    ));
    assert!(!pg_flow_engine::policy::is_private_or_local_host(
        "api.provider.example"
    ));
    let _ = json!(null);
    let _: Map<String, Value> = Map::new();
}
