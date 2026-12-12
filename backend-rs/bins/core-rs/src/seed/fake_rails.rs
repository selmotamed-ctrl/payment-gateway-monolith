//! Points every seeded gateway at the standalone Fake Payment Rails emulator.
//!
//! Port of `core-back/prisma/seedFakeRails.ts`. This is the bridge that makes a freshly seeded
//! stack work out of the box:
//!
//! * every `gateway_environments` row gets the Fake Rails base URL and an `allowed_hosts` entry
//!   (the scoped egress allowlist requires it);
//! * the Moamalat/MPGS widget definitions load the emulator SDK;
//! * the inbound-verify crypto secrets are derived from the shared seeder token, so signatures the
//!   emulator produces verify with real crypto and no check is bypassed;
//! * every `WEBHOOK` confirmation channel gets the deterministic `<gateway>-webhook` path token;
//! * a fresh `PLATFORM` credential set receives the demo manifest (`apiKey`, `token`, …) because
//!   real secrets are only ever written through the credential API;
//! * `server.environment_mode` becomes `TEST_SANDBOX` for the synthetic seeder's safety gate;
//! * an explicitly sandbox database is stamped `SANDBOX`, and a Live development database is
//!   allowed to run Fake Rails only with the documented opt-in.
//!
//! Secrets: the derived value is a SHA-256 HMAC of the seeder token, sealed with the Vault under
//! the `credential-set` key unless [`FakeRailsSeedOptions::plaintext`] is set for local
//! development. Neither the token nor a derived value is ever returned in the summary or logged.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde_json::{json, Map, Value};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::seed::{ensure_schema_version, SeedError};

/// Environment entries the `ApiConsumer` looks up (`DEMO_CREDENTIAL_KEYS`).
pub const DEMO_CREDENTIAL_KEYS: [&str; 7] = [
    "apiKey",
    "token",
    "username",
    "password",
    "secret",
    "clientId",
    "clientSecret",
];

/// `SDK_BY_GATEWAY`.
#[must_use]
pub fn sdk_for_gateway(code: &str) -> Option<&'static str> {
    match code {
        "moamalat" => Some("moamalat-lightbox.js"),
        "mpgs" => Some("mpgs-session.js"),
        _ => None,
    }
}

/// `deriveFakeRailsSecret`: `hex(HMAC-SHA256(seederToken, "fake-rails:<gateway>:<purpose>"))`.
#[must_use]
pub fn derive_fake_rails_secret(seeder_token: &str, gateway_code: &str, purpose: &str) -> String {
    let mac = pg_crypto::hmac_sha256(
        seeder_token.as_bytes(),
        format!("fake-rails:{gateway_code}:{purpose}").as_bytes(),
    );
    let mut out = String::with_capacity(mac.len() * 2);
    for byte in mac {
        // Writing to a String cannot fail.
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// The base URL of one gateway under the emulator (`gatewayBaseUrl`).
#[must_use]
pub fn gateway_base_url(public_base_url: &str, gateway_code: &str) -> String {
    // The TS code is `base.replace(/\/$/, "") + "/rails/<code>"`: exactly one trailing slash.
    let base = public_base_url.strip_suffix('/').unwrap_or(public_base_url);
    format!("{base}/rails/{gateway_code}")
}

/// Exactly one trailing slash removed (`String.replace(/\/$/, "")`).
#[must_use]
pub fn strip_one_trailing_slash(value: &str) -> &str {
    value.strip_suffix('/').unwrap_or(value)
}

/// `allowedHosts`: the emulator host, the configured extra hosts, loopback names (deduplicated,
/// insertion order preserved).
#[must_use]
pub fn allowed_hosts_for(public_base_url: &str, extra: &[String]) -> Vec<String> {
    let host = url::Url::parse(public_base_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| "127.0.0.1".to_owned());
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for candidate in std::iter::once(host)
        .chain(extra.iter().cloned())
        .chain(["127.0.0.1".to_owned(), "localhost".to_owned()])
    {
        let trimmed = candidate.trim().to_owned();
        if trimmed.is_empty() || !seen.insert(trimmed.clone()) {
            continue;
        }
        out.push(trimmed);
    }
    out
}

/// Inputs of [`seed_fake_rails`]. Mirrors the environment variables the TS script reads.
#[derive(Debug, Clone)]
pub struct FakeRailsSeedOptions {
    /// `FAKE_RAILS_PUBLIC_BASE_URL` (default `http://127.0.0.1:8444`).
    pub public_base_url: String,
    /// `FAKE_RAILS_BROWSER_BASE_URL`; defaults to the public base URL.
    pub browser_base_url: Option<String>,
    /// `FAKE_RAILS_SEEDER_TOKEN` (required).
    pub seeder_token: String,
    /// `FAKE_RAILS_ALLOWED_HOSTS` (comma-separated in the environment).
    pub allowed_hosts: Vec<String>,
    /// Local development only: write derived demo secrets as plain `isSecret: false` entries
    /// instead of Vault ciphertext.
    pub plaintext: bool,
    /// `EXECUTION_PLANE`.
    pub execution_plane: Option<String>,
    /// `SANDBOX_DB_NAME`: the only database name this seeder may stamp `SANDBOX`.
    pub sandbox_db_name: Option<String>,
    /// `NODE_ENV == "production"` in the TS check.
    pub node_env_production: bool,
    /// `PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE`.
    pub plane_fence_allow_fake_rails_on_live: bool,
}

impl Default for FakeRailsSeedOptions {
    fn default() -> Self {
        Self {
            public_base_url: "http://127.0.0.1:8444".to_owned(),
            browser_base_url: None,
            seeder_token: String::new(),
            allowed_hosts: Vec::new(),
            plaintext: false,
            execution_plane: None,
            sandbox_db_name: None,
            node_env_production: false,
            plane_fence_allow_fake_rails_on_live: false,
        }
    }
}

impl FakeRailsSeedOptions {
    /// Reads the same environment variables as `prisma/seedFakeRails.ts`.
    #[must_use]
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let public_base_url =
            var("FAKE_RAILS_PUBLIC_BASE_URL").unwrap_or_else(|| "http://127.0.0.1:8444".to_owned());
        let browser_base_url = var("FAKE_RAILS_BROWSER_BASE_URL");
        let allowed_hosts = var("FAKE_RAILS_ALLOWED_HOSTS")
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|entry| !entry.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let fence = var("PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE")
            .map(|value| value.trim().eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        Self {
            public_base_url,
            browser_base_url,
            seeder_token: var("FAKE_RAILS_SEEDER_TOKEN").unwrap_or_default(),
            allowed_hosts,
            plaintext: false,
            execution_plane: var("EXECUTION_PLANE"),
            sandbox_db_name: var("SANDBOX_DB_NAME"),
            node_env_production: var("NODE_ENV").as_deref() == Some("production"),
            plane_fence_allow_fake_rails_on_live: fence,
        }
    }

    fn browser_base(&self) -> String {
        match &self.browser_base_url {
            Some(value) if !value.trim().is_empty() => value.trim().to_owned(),
            _ => self.public_base_url.clone(),
        }
    }
}

/// A redacted summary of one Fake Rails seed run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FakeRailsSeedSummary {
    pub environments: u64,
    pub widgets: u64,
    pub webhook_channels: u64,
    pub credential_sets: u64,
    pub base_url: String,
    pub allowed_hosts: Vec<String>,
}

impl FakeRailsSeedSummary {
    /// One redacted log line (no token, no ciphertext, no derived secret).
    #[must_use]
    pub fn summary_line(&self) -> String {
        format!(
            "Fake Rails blueprints seeded: {} environment(s), {} widget(s), {} webhook channel(s), {} credential set(s). Base URL: {}. Allowed hosts: {}",
            self.environments,
            self.widgets,
            self.webhook_channels,
            self.credential_sets,
            self.base_url,
            self.allowed_hosts.join(", ")
        )
    }
}

fn string_array(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn json_text(value: &Value) -> Result<String, SeedError> {
    serde_json::to_string(value).map_err(|error| SeedError::Data(format!("json value: {error}")))
}

/// Seeds the Fake Rails bridge.
///
/// # Errors
/// Returns [`SeedError::Config`] when the seeder token is empty, [`SeedError::Database`] on a
/// rejected statement and [`SeedError::Vault`] when a demo secret cannot be sealed.
pub async fn seed_fake_rails(
    pool: &PgPool,
    options: &FakeRailsSeedOptions,
) -> Result<FakeRailsSeedSummary, SeedError> {
    ensure_schema_version(pool).await?;
    if options.seeder_token.is_empty() {
        return Err(SeedError::Config(
            "FAKE_RAILS_SEEDER_TOKEN is required to seed the Fake Rails blueprints".to_owned(),
        ));
    }
    let allowed_hosts = allowed_hosts_for(&options.public_base_url, &options.allowed_hosts);
    let mut summary = FakeRailsSeedSummary {
        base_url: options.public_base_url.clone(),
        allowed_hosts: allowed_hosts.clone(),
        ..FakeRailsSeedSummary::default()
    };

    // The v38 migration stamps a fresh database LIVE unless the session carries
    // app.execution_plane=SANDBOX. The deploy sets that on the sandbox owner URL, but an existing
    // sandbox database may still carry the migration default. Stamp it only when the connected
    // database name is explicitly the configured SANDBOX_DB_NAME, so this can never flip Live.
    if options.execution_plane.as_deref() == Some("SANDBOX") {
        if let Some(sandbox_db_name) = &options.sandbox_db_name {
            let database: String = sqlx::query_scalar("SELECT current_database()")
                .fetch_one(pool)
                .await?;
            if &database == sandbox_db_name {
                sqlx::query(
                    r#"INSERT INTO system_execution_plane
                         (id, plane, allow_fake_rails, updated_at)
                       VALUES (1, 'SANDBOX', true, now())
                       ON CONFLICT (id) DO UPDATE SET
                         plane = 'SANDBOX',
                         allow_fake_rails = true,
                         updated_at = now()"#,
                )
                .execute(pool)
                .await?;
            }
        }
    }

    // Pointing seeded gateways at Fake Rails is a development activity. The LIVE fence refuses it
    // unless the deployment explicitly opted in.
    let allow_on_live =
        !options.node_env_production || options.plane_fence_allow_fake_rails_on_live;
    if allow_on_live {
        sqlx::query(
            "UPDATE system_execution_plane SET allow_fake_rails = true, updated_at = now() \
             WHERE id = 1 AND plane = 'LIVE'",
        )
        .execute(pool)
        .await?;
    }

    summary.environments = update_environments(pool, options, &allowed_hosts).await?;
    summary.widgets = update_widgets(pool, options).await?;
    summary.webhook_channels = update_webhook_channels(pool).await?;
    summary.credential_sets = update_credential_secrets(pool, options).await?;
    ensure_environment_setting(pool).await?;

    Ok(summary)
}

async fn update_environments(
    pool: &PgPool,
    options: &FakeRailsSeedOptions,
    allowed_hosts: &[String],
) -> Result<u64, SeedError> {
    let rows = sqlx::query(
        "SELECT e.id, e.base_urls, e.allowed_hosts, g.code \
         FROM gateway_environments e \
         JOIN gateway_versions v ON v.id = e.gateway_version_id \
         JOIN gateways g ON g.id = v.gateway_id \
         ORDER BY e.created_at, e.id",
    )
    .fetch_all(pool)
    .await?;
    let mut updated = 0_u64;
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let code: String = row.try_get("code")?;
        let existing: Value = row.try_get("base_urls")?;
        let existing_hosts: Value = row.try_get("allowed_hosts")?;
        let base_url = gateway_base_url(&options.public_base_url, &code);
        let keys: Vec<String> = match existing.as_object() {
            Some(map) if !map.is_empty() => map.keys().cloned().collect(),
            _ => vec!["api".to_owned()],
        };
        let mut base_urls = Map::new();
        for key in keys {
            base_urls.insert(key, Value::String(base_url.clone()));
        }
        let mut hosts = allowed_hosts.to_vec();
        let mut seen: BTreeSet<String> = hosts.iter().cloned().collect();
        for host in string_array(&existing_hosts) {
            if seen.insert(host.clone()) {
                hosts.push(host);
            }
        }
        sqlx::query(
            "UPDATE gateway_environments SET base_urls = $2::jsonb, allowed_hosts = $3::jsonb, \
             enabled = true, updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(json_text(&Value::Object(base_urls))?)
        .bind(json_text(&serde_json::to_value(&hosts).map_err(
            |error| SeedError::Data(format!("allowed hosts: {error}")),
        )?)?)
        .execute(pool)
        .await?;
        updated += 1;
    }
    Ok(updated)
}

async fn update_widgets(pool: &PgPool, options: &FakeRailsSeedOptions) -> Result<u64, SeedError> {
    let rows = sqlx::query(
        "SELECT w.id, g.code \
         FROM widget_definitions w \
         JOIN rail_routes r ON r.id = w.route_id \
         JOIN gateways g ON g.id = r.gateway_id \
         ORDER BY w.created_at, w.id",
    )
    .fetch_all(pool)
    .await?;
    let browser = options.browser_base();
    let origin = strip_one_trailing_slash(&browser).to_owned();
    let mut updated = 0_u64;
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let code: String = row.try_get("code")?;
        let Some(script) = sdk_for_gateway(&code) else {
            continue;
        };
        let script_url = format!("{origin}/sdk/{script}");
        sqlx::query(
            "UPDATE widget_definitions SET script_urls = $2::jsonb, script_sri_hashes = '[]'::jsonb, \
             allowed_origins = $3::jsonb, updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(json_text(&json!([script_url]))?)
        .bind(json_text(&json!([origin]))?)
        .execute(pool)
        .await?;
        updated += 1;
    }
    Ok(updated)
}

async fn update_webhook_channels(pool: &PgPool) -> Result<u64, SeedError> {
    let rows = sqlx::query(
        "SELECT c.id, g.code \
         FROM confirmation_channels c \
         JOIN gateway_versions v ON v.id = c.gateway_version_id \
         JOIN gateways g ON g.id = v.gateway_id \
         WHERE c.type = 'WEBHOOK' \
         ORDER BY c.created_at, c.id",
    )
    .fetch_all(pool)
    .await?;
    let mut claimed: BTreeSet<String> = BTreeSet::new();
    let mut updated = 0_u64;
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        let code: String = row.try_get("code")?;
        let token = format!("{code}-webhook");
        if !claimed.insert(token.clone()) {
            continue;
        }
        match sqlx::query(
            "UPDATE confirmation_channels SET path_token = $2, updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(&token)
        .execute(pool)
        .await
        {
            Ok(_) => updated += 1,
            // Another version already owns the token; the existing channel is used. TS swallows
            // every error here; we only tolerate the unique violation and surface real failures.
            Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23505") => {}
            Err(error) => return Err(SeedError::Database(error)),
        }
    }
    Ok(updated)
}

struct CryptoRef {
    key: String,
    inbound: bool,
}

struct CredentialEntry {
    value: Map<String, Value>,
}

async fn update_credential_secrets(
    pool: &PgPool,
    options: &FakeRailsSeedOptions,
) -> Result<u64, SeedError> {
    if options.seeder_token.is_empty() {
        return Ok(0);
    }
    let vault = if options.plaintext {
        None
    } else {
        Some(pg_crypto::Vault::new(
            pg_crypto::vault::EnvironmentKeyResolver::from_process_env(),
        ))
    };
    let seal = |plaintext: &str| -> Result<String, SeedError> {
        match &vault {
            Some(vault) => vault
                .encrypt_secret(plaintext, "credential-set")
                .map_err(|error| SeedError::Vault(error.to_string())),
            None => Ok(plaintext.to_owned()),
        }
    };

    let versions = sqlx::query(
        "SELECT v.id AS version_id, v.gateway_id, g.code \
         FROM gateway_versions v JOIN gateways g ON g.id = v.gateway_id \
         ORDER BY v.created_at, v.id",
    )
    .fetch_all(pool)
    .await?;
    let mut updated = 0_u64;

    for version in versions {
        let version_id: Uuid = version.try_get("version_id")?;
        let gateway_id: Uuid = version.try_get("gateway_id")?;
        let code: String = version.try_get("code")?;

        let profiles = sqlx::query(
            "SELECT secret_key_ref, purpose::text AS purpose FROM crypto_profiles \
             WHERE gateway_version_id = $1 AND secret_key_ref IS NOT NULL",
        )
        .bind(version_id)
        .fetch_all(pool)
        .await?;
        let mut refs: Vec<CryptoRef> = Vec::new();
        for profile in profiles {
            let key: String = profile.try_get("secret_key_ref")?;
            let purpose: String = profile.try_get("purpose")?;
            if let Some(existing) = refs.iter_mut().find(|entry| entry.key == key) {
                existing.inbound |= purpose == "INBOUND_VERIFY";
            } else {
                refs.push(CryptoRef {
                    key,
                    inbound: purpose == "INBOUND_VERIFY",
                });
            }
        }

        let sets = sqlx::query(
            "SELECT id, env::text AS env, status::text AS status, entries_ciphertext \
             FROM credential_sets WHERE gateway_id = $1 AND owner_type = 'PLATFORM' \
             ORDER BY created_at, id",
        )
        .bind(gateway_id)
        .fetch_all(pool)
        .await?;

        for set in sets {
            let set_id: Uuid = set.try_get("id")?;
            let env: String = set.try_get("env")?;
            let status: String = set.try_get("status")?;
            let entries_value: Value = set.try_get("entries_ciphertext")?;
            let entries: Vec<Map<String, Value>> = entries_value
                .as_array()
                .map(|items| items.iter().filter_map(Value::as_object).cloned().collect())
                .unwrap_or_default();

            // MUTUAL_TLS needs a client certificate, which this demo manifest cannot invent.
            let auth_method: Option<String> = sqlx::query_scalar(
                "SELECT method::text FROM gateway_auth \
                 WHERE gateway_version_id = $1 AND env = $2 \
                 ORDER BY created_at LIMIT 1",
            )
            .bind(version_id)
            .bind(&env)
            .fetch_optional(pool)
            .await?;
            let auth_method = match auth_method {
                Some(method) => Some(method),
                None => {
                    sqlx::query_scalar(
                        "SELECT method::text FROM gateway_auth WHERE gateway_version_id = $1 \
                         ORDER BY created_at LIMIT 1",
                    )
                    .bind(version_id)
                    .fetch_optional(pool)
                    .await?
                }
            };
            let requires_mtls = auth_method.as_deref() == Some("MUTUAL_TLS");

            let mut next: Vec<CredentialEntry> = Vec::with_capacity(entries.len() + 7);
            let mut changed = false;

            if !requires_mtls
                && entries.is_empty()
                && matches!(status.as_str(), "VERIFIED" | "UNTESTED")
            {
                let mut demo_keys: BTreeSet<&str> = DEMO_CREDENTIAL_KEYS.iter().copied().collect();
                for key in DEMO_CREDENTIAL_KEYS {
                    let value = seal(&derive_fake_rails_secret(
                        &options.seeder_token,
                        &code,
                        &format!("demo:{key}"),
                    ))?;
                    let mut entry = Map::new();
                    entry.insert("key".to_owned(), Value::String(key.to_owned()));
                    entry.insert("type".to_owned(), Value::String("HEADER".to_owned()));
                    entry.insert("value".to_owned(), Value::String(value));
                    entry.insert("isSecret".to_owned(), Value::Bool(!options.plaintext));
                    entry.insert("secretVersion".to_owned(), Value::from(1));
                    next.push(CredentialEntry { value: entry });
                }
                for crypto_ref in &refs {
                    if demo_keys.contains(crypto_ref.key.as_str()) {
                        continue;
                    }
                    demo_keys.insert(crypto_ref.key.as_str());
                    let purpose = if crypto_ref.inbound {
                        "webhook"
                    } else {
                        "sign"
                    };
                    let value = seal(&derive_fake_rails_secret(
                        &options.seeder_token,
                        &code,
                        purpose,
                    ))?;
                    let mut entry = Map::new();
                    entry.insert("key".to_owned(), Value::String(crypto_ref.key.clone()));
                    entry.insert("type".to_owned(), Value::String("HEADER".to_owned()));
                    entry.insert("value".to_owned(), Value::String(value));
                    entry.insert("isSecret".to_owned(), Value::Bool(!options.plaintext));
                    entry.insert("secretVersion".to_owned(), Value::from(1));
                    next.push(CredentialEntry { value: entry });
                }
                changed = true;
            }

            for entry in &entries {
                let key = entry
                    .get("key")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let Some(crypto_ref) = refs.iter().find(|candidate| candidate.key == key) else {
                    next.push(CredentialEntry {
                        value: entry.clone(),
                    });
                    continue;
                };
                let purpose = if crypto_ref.inbound {
                    "webhook"
                } else {
                    "sign"
                };
                let secret = derive_fake_rails_secret(&options.seeder_token, &code, purpose);
                let encrypted = seal(&secret)?;
                let current_version = entry
                    .get("secretVersion")
                    .and_then(Value::as_i64)
                    .unwrap_or(1);
                let mut merged = entry.clone();
                merged.insert("value".to_owned(), Value::String(encrypted));
                merged.insert("isSecret".to_owned(), Value::Bool(true));
                merged.insert(
                    "secretVersion".to_owned(),
                    Value::from(current_version.saturating_add(1)),
                );
                next.push(CredentialEntry { value: merged });
                changed = true;
            }

            if changed {
                let entries = next
                    .into_iter()
                    .map(|entry| Value::Object(entry.value))
                    .collect::<Vec<_>>();
                sqlx::query(
                    "UPDATE credential_sets SET entries_ciphertext = $2::jsonb, \
                     status = 'VERIFIED'::\"CredentialStatus\", last_verified_at = now(), \
                     updated_at = now() WHERE id = $1",
                )
                .bind(set_id)
                .bind(json_text(&Value::Array(entries))?)
                .execute(pool)
                .await?;
                updated += 1;
            }
        }
    }
    Ok(updated)
}

async fn ensure_environment_setting(pool: &PgPool) -> Result<(), SeedError> {
    sqlx::query(
        r#"INSERT INTO platform_settings
             (id, updated_at, key, scope, value_json, version, effective_from)
           VALUES ($1, now(), 'server.environment_mode', 'PLATFORM', '{"mode":"TEST_SANDBOX"}'::jsonb,
                   1, now())
           ON CONFLICT (key, scope, version) DO UPDATE SET
             value_json = EXCLUDED.value_json,
             effective_from = EXCLUDED.effective_from,
             updated_at = now()"#,
    )
    .bind(Uuid::now_v7())
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derived_secrets_are_stable_hex_hmac_sha256() {
        let token = "test-seeder-token";
        let value = derive_fake_rails_secret(token, "edfali", "demo:apiKey");
        assert_eq!(value.len(), 64);
        assert!(value.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(
            value,
            derive_fake_rails_secret(token, "edfali", "demo:apiKey")
        );
        assert_ne!(
            value,
            derive_fake_rails_secret(token, "edfali", "demo:token")
        );
        assert_ne!(
            value,
            derive_fake_rails_secret("other-token", "edfali", "demo:apiKey")
        );
        // Vectors generated with Node:
        //   createHmac("sha256", token).update(`fake-rails:${gateway}:${purpose}`).digest("hex")
        assert_eq!(
            value,
            "2dc18fa8f350de0f3b8c8b990d210487d47f6e41599599b4678a987844ee4974"
        );
        assert_eq!(
            derive_fake_rails_secret("test-seeder-token", "edfali", "webhook"),
            "97cb7fe2c8577d023e916af2ae13b1826ea567f4402d9de7803cc1599ee675dd"
        );
        assert_eq!(
            derive_fake_rails_secret("abc", "mpgs", "sign"),
            "2237ab1a55ecfe67995cd181f4cd6aab7d0d154474d8cf4c752800a6646b8103"
        );
    }

    #[test]
    fn gateway_base_url_trims_one_trailing_slash() {
        assert_eq!(
            gateway_base_url("http://127.0.0.1:8444/", "edfali"),
            "http://127.0.0.1:8444/rails/edfali"
        );
        assert_eq!(
            gateway_base_url("https://rails.example", "mpgs"),
            "https://rails.example/rails/mpgs"
        );
    }

    #[test]
    fn allowed_hosts_are_deduplicated_and_keep_loopback() {
        let hosts = allowed_hosts_for(
            "http://rails.example:8444",
            &["extra.example".to_owned(), "127.0.0.1".to_owned()],
        );
        assert_eq!(
            hosts,
            ["rails.example", "extra.example", "127.0.0.1", "localhost"]
        );
        let fallback = allowed_hosts_for("not a url", &[]);
        assert_eq!(fallback, ["127.0.0.1", "localhost"]);
    }

    #[test]
    fn the_sdk_map_is_exactly_the_two_widget_gateways() {
        assert_eq!(sdk_for_gateway("moamalat"), Some("moamalat-lightbox.js"));
        assert_eq!(sdk_for_gateway("mpgs"), Some("mpgs-session.js"));
        assert_eq!(sdk_for_gateway("edfali"), None);
    }
}
