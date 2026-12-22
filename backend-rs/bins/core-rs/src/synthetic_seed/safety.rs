//! The five-layer pre-flight safety gate.
//!
//! Port of `core-back/prisma/syntheticSeeder/SeederSafetyGate.ts`, migrated from the retired
//! `IS_TEST_SERVER` / `FAKE_RAILS_ALLOW_IN_PRODUCTION` escape flags to the shared testing-server
//! and execution-plane policy. It refuses unless:
//!
//! 1. the deployment environment is not `production` and `TESTING_SERVER=true` (the legacy
//!    `IS_TEST_SERVER` alias is honoured only outside production and never unlocks production);
//! 2. the shared provider policy allows emulated providers (`EMULATED`) for the deployment
//!    environment and execution plane (`EXECUTION_PLANE`, default `LIVE`);
//! 3. `FAKE_RAILS_ENABLED=true` and a public base URL are set;
//! 4. every configured gateway environment points only at allowed Fake Rails hosts;
//! 5. a live handshake with the Fake Rails service succeeds.
//!
//! `NODE_ENV=production` is a build-mode flag and is no longer an escape hatch: the gate reads
//! `DEPLOYMENT_ENV`/`ENVIRONMENT` for the deployment profile (falling back to `NODE_ENV` when no
//! deployment env is provided). The legacy `FAKE_RAILS_ALLOW_IN_PRODUCTION` variable is ignored.
//!
//! The gate still does not inspect `DATABASE_URL`, the host name of the core database or the
//! presence of production data (the TypeScript gap is preserved; changing it is a product
//! decision, not a porting choice).

use sqlx::{PgPool, Row as SqlRow};
use url::Url;

use pg_provider_policy::{allowed_provider_classes, PolicyContext, ProviderClass};

use crate::synthetic_seed::config::SafetyConfig;
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::sync::{http_post_json, FakeRailsHealth};

/// The allowed Fake Rails hosts from the configuration (`FAKE_RAILS_ALLOWED_HOSTS`).
#[must_use]
pub fn allowed_hosts(config: &SafetyConfig) -> Vec<String> {
    config
        .fake_rails_allowed_hosts
        .iter()
        .map(|entry| entry.trim().to_ascii_lowercase())
        .filter(|entry| !entry.is_empty())
        .collect()
}

fn execution_plane_str(plane: pg_provider_policy::ExecutionPlane) -> &'static str {
    match plane {
        pg_provider_policy::ExecutionPlane::Live => "LIVE",
        pg_provider_policy::ExecutionPlane::Sandbox => "SANDBOX",
    }
}

/// Database-plane and testing-server flag check (defense in depth before any write).
///
/// Requires the connected database's `system_execution_plane.plane` to match the process
/// execution plane and, on Live, requires the owner-maintained `allow_fake_rails` flag to be true
/// (only an attested non-production testing-server deploy converges that flag).
pub async fn assert_database_plane(
    pool: &PgPool,
    config: &SafetyConfig,
) -> Result<(), SyntheticSeedError> {
    let expected = execution_plane_str(config.execution_plane);
    let row: Option<(String, bool)> = sqlx::query_as(
        "SELECT plane::text, allow_fake_rails FROM system_execution_plane WHERE id = 1",
    )
    .fetch_optional(pool)
    .await?;
    let Some((plane, allow_fake_rails)) = row else {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_DATABASE_PLANE: system_execution_plane row is missing; refusing to seed"
                .to_string(),
        ));
    };
    if plane != expected {
        return Err(SyntheticSeedError::Blocked(format!(
            "SEEDER_BLOCKED_DATABASE_PLANE: target database execution_plane={plane} does not match process EXECUTION_PLANE={expected}"
        )));
    }
    if expected == "LIVE" && !allow_fake_rails {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_DATABASE_PLANE_FLAGS: Live database system_execution_plane.allow_fake_rails is false; synthetic seeding requires an attested non-production testing server with the testing-Live emulator policy converged"
                .to_string(),
        ));
    }
    Ok(())
}

/// Layers 1-3: non-production `TESTING_SERVER`, shared provider policy and Fake Rails enabled.
pub fn assert_declared_test_server(config: &SafetyConfig) -> Result<(), SyntheticSeedError> {
    if config.deployment_environment.is_production() {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_PRODUCTION: Refusing to run synthetic seeder in a production deployment. \
             TESTING_SERVER is a non-production designation and no production override flag unlocks it."
                .to_string(),
        ));
    }
    if !config.testing_server {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_NOT_TEST_SERVER: Refusing to run synthetic seeder because TESTING_SERVER is not 'true'. \
             This seeder is strictly restricted to designated non-production testing servers."
                .to_string(),
        ));
    }
    let policy = PolicyContext::new(config.deployment_environment, config.execution_plane)
        .with_testing_server(config.testing_server);
    if !allowed_provider_classes(&policy).contains(&ProviderClass::EMULATED) {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_PROVIDER_POLICY: the shared provider policy does not allow emulated providers for this deployment environment and execution plane."
                .to_string(),
        ));
    }
    if !config.fake_rails_enabled || config.fake_rails_public_base_url.is_none() {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_FAKE_RAILS_DISABLED: FAKE_RAILS_ENABLED='true' and FAKE_RAILS_PUBLIC_BASE_URL are required."
                .to_string(),
        ));
    }
    Ok(())
}

/// Layer 4: every configured gateway environment must point at an allowed host.
pub async fn assert_gateway_hosts(
    pool: &PgPool,
    config: &SafetyConfig,
) -> Result<(), SyntheticSeedError> {
    let allowed = allowed_hosts(config);
    if allowed.is_empty() {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_NO_ALLOWED_HOSTS: FAKE_RAILS_ALLOWED_HOSTS is empty.".to_string(),
        ));
    }
    let rows = sqlx::query(
        r#"SELECT g.code AS gateway_code, e.base_urls
           FROM gateway_environments e
           JOIN gateway_versions gv ON gv.id = e.gateway_version_id
           JOIN gateways g ON g.id = gv.gateway_id
          WHERE g.provider_source = 'EMULATED_FAKE_RAILS'::"ProviderSource"
            AND g.provider_environment = 'EMULATOR'::"ProviderEnvironment""#,
    )
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_NO_EMULATED_PROVIDER_BASELINE: no emulated Fake Rails provider gateway/environment exists for this execution plane. On an attested non-production testing server Live database run `core-rs seed testing-live-providers` (or configure emulated providers through the admin integration flow); on a Sandbox database run `core-rs seed sandbox-providers`."
                .to_string(),
        ));
    }
    for row in &rows {
        let code: String = row.try_get("gateway_code")?;
        let base_urls: serde_json::Value = row.try_get("base_urls")?;
        let Some(object) = base_urls.as_object() else {
            continue;
        };
        for raw in object.values() {
            let Some(raw_url) = raw.as_str() else {
                continue;
            };
            let hostname = Url::parse(raw_url)
                .ok()
                .and_then(|url| url.host_str().map(str::to_ascii_lowercase));
            let Some(hostname) = hostname else {
                return Err(SyntheticSeedError::Blocked(format!(
                    "SEEDER_BLOCKED_INVALID_GATEWAY_URL: Gateway '{code}' has an invalid base URL '{raw_url}'."
                )));
            };
            if !allowed.iter().any(|entry| entry == &hostname) {
                return Err(SyntheticSeedError::Blocked(format!(
                    "SEEDER_BLOCKED_EXTERNAL_HOST_DETECTED: Gateway '{code}' points to '{hostname}', \
                     which is not in FAKE_RAILS_ALLOWED_HOSTS. Synthetic data can only be seeded against Fake Rails."
                )));
            }
        }
    }
    Ok(())
}

/// Layer 5: the live `POST /portal-api/internal/seeder-handshake`.
pub async fn assert_fake_rails_handshake(
    config: &SafetyConfig,
) -> Result<FakeRailsHealth, SyntheticSeedError> {
    let base = config
        .fake_rails_public_base_url
        .as_deref()
        .ok_or_else(|| {
            SyntheticSeedError::Blocked(
                "FAKE_RAILS_PUBLIC_BASE_URL is required for the seeder handshake".to_string(),
            )
        })?;
    let plane = execution_plane_str(config.execution_plane);
    let url = format!(
        "{}/portal-api/internal/seeder-handshake",
        base.trim_end_matches('/')
    );
    let body = serde_json::json!({
        "check": "PRE_FLIGHT_SEEDER_SYNC",
        "executionPlane": plane,
        "plane": plane
    });
    let response = http_post_json(
        &url,
        config.fake_rails_seeder_token.as_deref(),
        plane,
        &body,
        10_000,
    )
    .await?;
    if !response.ok {
        return Err(SyntheticSeedError::FakeRails(format!(
            "SEEDER_BLOCKED_FAKE_RAILS_UNREACHABLE: Fake Rails handshake failed with HTTP {}",
            response.status
        )));
    }
    let parsed: FakeRailsHealth = serde_json::from_slice(&response.body).map_err(|error| {
        SyntheticSeedError::FakeRails(format!(
            "Fake Rails handshake returned invalid JSON: {error}"
        ))
    })?;
    if !parsed.ok || parsed.ready != Some(true) {
        return Err(SyntheticSeedError::FakeRails(
            "SEEDER_BLOCKED_FAKE_RAILS_NOT_READY: Fake Rails handshake did not report ok=true and ready=true"
                .to_string(),
        ));
    }
    if parsed.execution_plane.as_deref() != Some(plane) {
        return Err(SyntheticSeedError::FakeRails(format!(
            "SEEDER_BLOCKED_FAKE_RAILS_PLANE_MISMATCH: handshake reported executionPlane={:?}, expected {plane}",
            parsed.execution_plane
        )));
    }
    Ok(parsed)
}

/// The full gate (`assertSafeToSeedSyntheticData`).
pub async fn assert_safe_to_seed(
    pool: &PgPool,
    config: &SafetyConfig,
) -> Result<FakeRailsHealth, SyntheticSeedError> {
    assert_declared_test_server(config)?;
    assert_database_plane(pool, config).await?;
    assert_gateway_hosts(pool, config).await?;
    if config.live_handshake {
        assert_fake_rails_handshake(config).await
    } else {
        Ok(FakeRailsHealth::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn safety() -> SafetyConfig {
        SafetyConfig {
            testing_server: true,
            fake_rails_enabled: true,
            fake_rails_public_base_url: Some("http://127.0.0.1:8444".to_string()),
            node_env_production: false,
            deployment_environment: pg_provider_policy::DeploymentEnvironment::Test,
            execution_plane: pg_provider_policy::ExecutionPlane::Live,
            fake_rails_allowed_hosts: vec!["127.0.0.1".to_string()],
            fake_rails_seeder_token: Some("token".to_string()),
            live_handshake: false,
        }
    }

    #[test]
    fn layers_one_to_three_fail_closed() {
        let base = safety();
        assert!(assert_declared_test_server(&base).is_ok());
        let mut blocked = base.clone();
        blocked.testing_server = false;
        assert!(matches!(
            assert_declared_test_server(&blocked),
            Err(SyntheticSeedError::Blocked(_))
        ));
        let mut disabled = base.clone();
        disabled.fake_rails_enabled = false;
        assert!(assert_declared_test_server(&disabled).is_err());
        let mut production = base;
        production.deployment_environment = pg_provider_policy::DeploymentEnvironment::Production;
        assert!(assert_declared_test_server(&production).is_err());
        // No legacy production unlock exists: even with testing_server kept true, production is
        // refused by the deployment-environment check.
        production.node_env_production = true;
        assert!(assert_declared_test_server(&production).is_err());
    }

    #[test]
    fn legacy_is_test_server_alias_only_applies_outside_production() {
        let non_prod = SafetyConfig::from_lookup(|key| match key {
            "IS_TEST_SERVER" => Some("true".to_string()),
            "DEPLOYMENT_ENV" => Some("test".to_string()),
            _ => None,
        });
        assert!(non_prod.testing_server);

        let production = SafetyConfig::from_lookup(|key| match key {
            "IS_TEST_SERVER" => Some("true".to_string()),
            "TESTING_SERVER" => Some("false".to_string()),
            "DEPLOYMENT_ENV" => Some("production".to_string()),
            _ => None,
        });
        assert!(!production.testing_server);

        let production_by_node_env = SafetyConfig::from_lookup(|key| match key {
            "IS_TEST_SERVER" => Some("true".to_string()),
            "NODE_ENV" => Some("production".to_string()),
            _ => None,
        });
        assert!(!production_by_node_env.testing_server);
        assert!(production_by_node_env
            .deployment_environment
            .is_production());
    }

    #[test]
    fn allowed_hosts_are_normalised() {
        let mut config = safety();
        config.fake_rails_allowed_hosts = vec![
            " 127.0.0.1 ".to_string(),
            String::new(),
            "LOCALHOST".to_string(),
        ];
        assert_eq!(allowed_hosts(&config), vec!["127.0.0.1", "localhost"]);
    }
}
