//! Deployment-side provider policy helpers shared by validation, planning and `pgctl`.
//!
//! The authoritative classification matrix lives in [`pg_provider_policy`]. This module maps the
//! declarative [`PgctlConfig`] onto a [`PolicyContext`] (deployment environment × execution plane
//! × testing-server attestation × official-sandbox-on-live policy) and exposes the pure
//! [`CoreProviderPolicy`] used by both remote service-env rendering and the local launcher so
//! there is exactly one source of truth for what each core plane receives.

#![forbid(unsafe_code)]

use pg_provider_policy::{
    allowed_provider_classes, validate_testing_server_designation, DeploymentEnvironment,
    ExecutionPlane, PolicyContext, PolicyDenial, ProviderClass,
};

use crate::model::{Environment, PgctlConfig, CONFIG_VERSION};
use crate::problem::{codes, ConfigProblem};

/// Canonical SHA-256 fingerprint of a deployment configuration.
///
/// The signed testing-server attestation binds this value (`config_fingerprint`) so a token
/// issued for one deployment configuration cannot be replayed against another. The encoding is
/// the serialized [`PgctlConfig`] with the explicit `config_version` marker; both deploy tooling
/// and core verification must use this single function.
pub fn config_fingerprint(config: &PgctlConfig) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut value = serde_json::to_value(config).map_err(|error| {
        format!("cannot encode deployment configuration for the attestation fingerprint: {error}")
    })?;
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "config_version".to_owned(),
            serde_json::Value::from(CONFIG_VERSION),
        );
    }
    let bytes = serde_json::to_vec(&value).map_err(|error| {
        format!("cannot encode deployment configuration for the attestation fingerprint: {error}")
    })?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

/// Map the deploy model environment onto the shared provider-policy environment.
#[must_use]
pub fn provider_environment(environment: Environment) -> DeploymentEnvironment {
    match environment {
        Environment::Development => DeploymentEnvironment::Development,
        Environment::Test => DeploymentEnvironment::Test,
        Environment::Staging => DeploymentEnvironment::Staging,
        Environment::Production => DeploymentEnvironment::Production,
    }
}

/// The shared policy context for one execution plane of this deployment.
///
/// `testing_server_attested` is only set for a non-production `testing_server` deployment; the
/// signed attestation itself is verified by core at boot, deploy validation refuses production.
#[must_use]
pub fn policy_context(config: &PgctlConfig, plane: ExecutionPlane) -> PolicyContext {
    let testing_server_active = config.is_testing_server();
    PolicyContext::new(provider_environment(config.deployment.environment), plane)
        .with_testing_server(testing_server_active)
        .with_official_sandbox_on_live(
            testing_server_active && config.deployment.allow_official_sandbox_on_live,
        )
}

/// Allowed provider classes for one plane of this deployment (sorted stable order).
#[must_use]
pub fn allowed_provider_classes_for(
    config: &PgctlConfig,
    plane: ExecutionPlane,
) -> Vec<ProviderClass> {
    allowed_provider_classes(&policy_context(config, plane))
}

/// Validate a deploy-level testing-server designation with the shared policy helper.
pub fn validate_testing_server_flag(config: &PgctlConfig) -> Result<(), PolicyDenial> {
    let environment = provider_environment(config.deployment.environment);
    validate_testing_server_designation(environment, config.testing_server_designated())
}

/// Validation findings for the testing-server and provider-policy fields.
///
/// - production refuses `deployment.testing_server` and the legacy `services.core.is_test_server`
///   alias with `TESTING_SERVER_PRODUCTION_FORBIDDEN`;
/// - the legacy alias on a non-production deployment maps to the new flag (or stays active via
///   [`PgctlConfig::is_testing_server`]) and emits a deprecation warning;
/// - `deployment.allow_official_sandbox_on_live` is only meaningful on a non-production testing
///   server and is refused otherwise (`PROVIDER_POLICY_VIOLATION`).
#[must_use]
pub fn validate_provider_policy(config: &PgctlConfig) -> Vec<ConfigProblem> {
    let mut problems = Vec::new();
    let environment = provider_environment(config.deployment.environment);
    if config.deployment.testing_server {
        if let Err(denial) = validate_testing_server_designation(environment, true) {
            problems.push(ConfigProblem::error(
                codes::TESTING_SERVER_PRODUCTION_FORBIDDEN,
                "deployment.testing_server",
                denial.message,
            ));
        }
    }
    if config.services.core.is_test_server {
        if config.is_production() {
            if let Err(denial) = validate_testing_server_designation(environment, true) {
                problems.push(ConfigProblem::error(
                    codes::TESTING_SERVER_PRODUCTION_FORBIDDEN,
                    "services.core.is_test_server",
                    format!(
                        "services.core.is_test_server (IS_TEST_SERVER) cannot be enabled in production: {}",
                        denial.message
                    ),
                ));
            } else {
                problems.push(ConfigProblem::error(
                    codes::TESTING_SERVER_PRODUCTION_FORBIDDEN,
                    "services.core.is_test_server",
                    "services.core.is_test_server (IS_TEST_SERVER) is refused when the deployment environment is production",
                ));
            }
        } else {
            problems.push(ConfigProblem::warning(
                codes::DEPRECATED_IS_TEST_SERVER,
                "services.core.is_test_server",
                "services.core.is_test_server (IS_TEST_SERVER) is deprecated; set deployment.testing_server = true (TESTING_SERVER) instead",
            ));
        }
    }
    if config.deployment.allow_official_sandbox_on_live {
        if config.is_production() {
            problems.push(ConfigProblem::error(
                codes::PROVIDER_POLICY_VIOLATION,
                "deployment.allow_official_sandbox_on_live",
                "official provider sandbox APIs on the Live plane are forbidden in a production deployment",
            ));
        } else if !config.is_testing_server() {
            problems.push(ConfigProblem::error(
                codes::PROVIDER_POLICY_VIOLATION,
                "deployment.allow_official_sandbox_on_live",
                "requires deployment.testing_server = true on a non-production deployment",
            ));
        }
    }
    problems
}

/// Pure per-plane core policy used by the remote `config.env` renderer and the local launcher.
///
/// Rules:
/// - the Sandbox core is mandatory and always gets the scoped Fake Rails emulator environment
///   (`FAKE_RAILS_ENABLED`, control/public URLs, host allowlist) and its credentials;
/// - the Live core gets **no** Fake Rails flags, control URL, seeder/control credentials or
///   client certificates. On an attested non-production testing server it gets only the
///   testing-server flag plus the signed attestation; emulator provider integrations on Live use
///   normal per-integration provider configuration and credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoreProviderPolicy {
    /// Execution plane of the core process.
    pub plane: ExecutionPlane,
    /// Effective non-production testing-server designation.
    pub testing_server: bool,
    /// Official-provider sandbox APIs are allowed on the Live testing server.
    pub allow_official_sandbox_on_live: bool,
    /// Fake Rails runtime environment (flags/URLs) is rendered for this core.
    pub fake_rails_env_enabled: bool,
    /// Fake Rails control/seeder credentials are delivered to this core (Sandbox only).
    pub fake_rails_credentials_enabled: bool,
    /// A signed testing-server attestation is delivered to this core.
    pub attestation_enabled: bool,
    /// Plain-HTTP Fake Rails egress is allowed for this core (non-production only).
    pub fake_rails_insecure_http_allowed: bool,
}

/// Shared pure policy for a core plane (`sandbox = true` is the Sandbox core).
#[must_use]
pub fn core_provider_policy(config: &PgctlConfig, sandbox: bool) -> CoreProviderPolicy {
    let plane = if sandbox {
        ExecutionPlane::Sandbox
    } else {
        ExecutionPlane::Live
    };
    let testing_server = config.is_testing_server();
    CoreProviderPolicy {
        plane,
        testing_server,
        allow_official_sandbox_on_live: testing_server
            && config.deployment.allow_official_sandbox_on_live,
        fake_rails_env_enabled: sandbox,
        fake_rails_credentials_enabled: sandbox,
        attestation_enabled: testing_server,
        // Plain-HTTP Fake Rails egress is limited to non-production Sandbox cores and an
        // attested non-production testing-server Live core (which executes emulated providers on
        // the Live plane through normal integration paths, finding POL-04).
        fake_rails_insecure_http_allowed: (sandbox || testing_server)
            && !config.is_production()
            && config
                .services
                .fake_rails
                .public_base_url
                .trim_start()
                .starts_with("http://"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_mapping_matches_the_shared_policy_crate() {
        assert_eq!(
            provider_environment(Environment::Development),
            DeploymentEnvironment::Development
        );
        assert_eq!(
            provider_environment(Environment::Test),
            DeploymentEnvironment::Test
        );
        assert_eq!(
            provider_environment(Environment::Staging),
            DeploymentEnvironment::Staging
        );
        assert_eq!(
            provider_environment(Environment::Production),
            DeploymentEnvironment::Production
        );
    }

    #[test]
    fn testing_server_validation_matrix_is_exhaustive() {
        for environment in [
            Environment::Development,
            Environment::Test,
            Environment::Staging,
            Environment::Production,
        ] {
            for testing_server in [false, true] {
                let mut config = PgctlConfig::new(environment);
                config.deployment.testing_server = testing_server;
                let findings = validate_provider_policy(&config);
                let forbidden = findings
                    .iter()
                    .any(|finding| finding.code == codes::TESTING_SERVER_PRODUCTION_FORBIDDEN);
                assert_eq!(
                    forbidden,
                    environment.is_production() && testing_server,
                    "env={environment:?} testing_server={testing_server}"
                );

                let live = allowed_provider_classes_for(&config, ExecutionPlane::Live);
                let sandbox = allowed_provider_classes_for(&config, ExecutionPlane::Sandbox);
                assert!(
                    sandbox.contains(&ProviderClass::EMULATED),
                    "Sandbox always allows emulated providers"
                );
                match (environment.is_production(), testing_server) {
                    (true, _) => {
                        assert!(!live.contains(&ProviderClass::EMULATED));
                        assert!(!live.contains(&ProviderClass::OFFICIAL_SANDBOX));
                        assert!(live.contains(&ProviderClass::OFFICIAL_PRODUCTION));
                        assert!(sandbox.contains(&ProviderClass::OFFICIAL_SANDBOX));
                    }
                    (false, true) => {
                        assert!(live.contains(&ProviderClass::EMULATED));
                        assert!(live.contains(&ProviderClass::OFFICIAL_PRODUCTION));
                        assert!(
                            !live.contains(&ProviderClass::OFFICIAL_SANDBOX),
                            "allow_official_sandbox_on_live defaults false"
                        );
                    }
                    (false, false) => {
                        assert!(!live.contains(&ProviderClass::EMULATED));
                        assert!(!live.contains(&ProviderClass::OFFICIAL_SANDBOX));
                        assert!(live.contains(&ProviderClass::OFFICIAL_PRODUCTION));
                    }
                }
            }
        }
    }

    #[test]
    fn official_sandbox_on_live_requires_testing_server_non_production() {
        let mut dev = PgctlConfig::new(Environment::Development);
        dev.deployment.allow_official_sandbox_on_live = true;
        assert!(validate_provider_policy(&dev)
            .iter()
            .any(|finding| finding.code == codes::PROVIDER_POLICY_VIOLATION));

        dev.deployment.testing_server = true;
        assert!(validate_provider_policy(&dev).is_empty());
        assert!(allowed_provider_classes_for(&dev, ExecutionPlane::Live)
            .contains(&ProviderClass::OFFICIAL_SANDBOX));

        let mut production = PgctlConfig::new(Environment::Production);
        production.deployment.testing_server = true;
        production.deployment.allow_official_sandbox_on_live = true;
        let found: Vec<&str> = validate_provider_policy(&production)
            .iter()
            .map(|finding| finding.code)
            .collect();
        assert!(found.contains(&codes::TESTING_SERVER_PRODUCTION_FORBIDDEN));
        assert!(found.contains(&codes::PROVIDER_POLICY_VIOLATION));
        assert!(
            !allowed_provider_classes_for(&production, ExecutionPlane::Live)
                .contains(&ProviderClass::OFFICIAL_SANDBOX)
        );
    }

    #[test]
    fn legacy_is_test_server_is_deprecated_non_production_and_forbidden_in_production() {
        let mut dev = PgctlConfig::new(Environment::Development);
        dev.services.core.is_test_server = true;
        let findings = validate_provider_policy(&dev);
        assert!(
            findings
                .iter()
                .any(|finding| finding.code == codes::DEPRECATED_IS_TEST_SERVER
                    && !finding.is_error())
        );
        assert!(dev.is_testing_server());
        assert!(allowed_provider_classes_for(&dev, ExecutionPlane::Live)
            .contains(&ProviderClass::EMULATED));

        let mut production = PgctlConfig::new(Environment::Production);
        production.services.core.is_test_server = true;
        let findings = validate_provider_policy(&production);
        assert!(findings.iter().any(|finding| {
            finding.code == codes::TESTING_SERVER_PRODUCTION_FORBIDDEN && finding.is_error()
        }));
        assert!(!production.is_testing_server());
    }

    #[test]
    fn core_plane_policy_scopes_fake_rails_to_the_sandbox_core() {
        let config = PgctlConfig::new(Environment::Production);
        let live = core_provider_policy(&config, false);
        assert!(!live.fake_rails_env_enabled);
        assert!(!live.fake_rails_credentials_enabled);
        assert!(!live.attestation_enabled);
        let sandbox = core_provider_policy(&config, true);
        assert!(sandbox.fake_rails_env_enabled);
        assert!(sandbox.fake_rails_credentials_enabled);
        assert!(!sandbox.fake_rails_insecure_http_allowed);

        let mut testing = PgctlConfig::new(Environment::Test);
        testing.deployment.testing_server = true;
        testing.services.fake_rails.public_base_url = "http://127.0.0.1:8444".to_owned();
        let live = core_provider_policy(&testing, false);
        assert!(live.attestation_enabled);
        assert!(!live.fake_rails_env_enabled);
        assert!(!live.fake_rails_credentials_enabled);
        assert!(live.fake_rails_insecure_http_allowed);
        let plain_test = PgctlConfig::new(Environment::Test);
        assert!(!core_provider_policy(&plain_test, false).fake_rails_insecure_http_allowed);
        let sandbox = core_provider_policy(&testing, true);
        assert!(sandbox.fake_rails_insecure_http_allowed);
    }
}
