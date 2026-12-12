//! The five-layer pre-flight safety gate.
//!
//! Port of `core-back/prisma/syntheticSeeder/SeederSafetyGate.ts`. A test server may legitimately
//! run with `NODE_ENV=production` to match the production build, so the gate never relies on
//! `NODE_ENV` alone. It refuses unless:
//!
//! 1. `IS_TEST_SERVER=true`;
//! 2. `FAKE_RAILS_ENABLED=true` and a public base URL are set;
//! 3. in production, `FAKE_RAILS_ALLOW_IN_PRODUCTION=true`;
//! 4. every configured gateway environment points only at allowed Fake Rails hosts;
//! 5. a live handshake with the Fake Rails service succeeds.
//!
//! The gate still does not inspect `DATABASE_URL`, the host name of the core database or the
//! presence of production data (the TypeScript gap is preserved; changing it is a product
//! decision, not a porting choice).

use sqlx::{PgPool, Row as SqlRow};
use url::Url;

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

/// Layers 1-3: the declared test server, Fake Rails enabled and the production override.
pub fn assert_declared_test_server(config: &SafetyConfig) -> Result<(), SyntheticSeedError> {
    if !config.is_test_server {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_NOT_TEST_SERVER: Refusing to run synthetic seeder because IS_TEST_SERVER is not 'true'. \
             This seeder is strictly restricted to designated test/sandbox servers."
                .to_string(),
        ));
    }
    if !config.fake_rails_enabled || config.fake_rails_public_base_url.is_none() {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_FAKE_RAILS_DISABLED: FAKE_RAILS_ENABLED='true' and FAKE_RAILS_PUBLIC_BASE_URL are required."
                .to_string(),
        ));
    }
    if config.node_env_production && !config.fake_rails_allow_in_production {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_PROD_GUARD: NODE_ENV is 'production' but FAKE_RAILS_ALLOW_IN_PRODUCTION is not 'true'."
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
           JOIN gateways g ON g.id = gv.gateway_id"#,
    )
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Err(SyntheticSeedError::Blocked(
            "SEEDER_BLOCKED_NO_FAKE_RAILS_SEEDED: Run seedFakeRails.ts first so fake gateways exist."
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
    let url = format!(
        "{}/portal-api/internal/seeder-handshake",
        base.trim_end_matches('/')
    );
    let body = serde_json::json!({"check": "PRE_FLIGHT_SEEDER_SYNC"});
    let response = http_post_json(
        &url,
        config.fake_rails_seeder_token.as_deref(),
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
    let parsed: FakeRailsHealth = serde_json::from_slice(&response.body).unwrap_or_default();
    Ok(parsed)
}

/// The full gate (`assertSafeToSeedSyntheticData`).
pub async fn assert_safe_to_seed(
    pool: &PgPool,
    config: &SafetyConfig,
) -> Result<FakeRailsHealth, SyntheticSeedError> {
    assert_declared_test_server(config)?;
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
            is_test_server: true,
            fake_rails_enabled: true,
            fake_rails_public_base_url: Some("http://127.0.0.1:8444".to_string()),
            node_env_production: false,
            fake_rails_allow_in_production: false,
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
        blocked.is_test_server = false;
        assert!(matches!(
            assert_declared_test_server(&blocked),
            Err(SyntheticSeedError::Blocked(_))
        ));
        let mut disabled = base.clone();
        disabled.fake_rails_enabled = false;
        assert!(assert_declared_test_server(&disabled).is_err());
        let mut production = base;
        production.node_env_production = true;
        assert!(assert_declared_test_server(&production).is_err());
        production.fake_rails_allow_in_production = true;
        assert!(assert_declared_test_server(&production).is_ok());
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
