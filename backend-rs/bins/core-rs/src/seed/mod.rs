//! Database seeders (P9-T05/T06).
//!
//! Ports the TypeScript seeders byte-for-byte where the values matter:
//!
//! | Module | TypeScript source |
//! | :--- | :--- |
//! | [`base`] | `prisma/seed.ts`, `prisma/seedGlAccounts.ts`, `prisma/seedGuides.ts` |
//! | [`blueprints`] | `prisma/seedBlueprints.ts` (the seven production blueprints) |
//! | [`chrome`] | `engine/reportStudio/seedDefaultChromeSpecs.ts`, `reconcileChromeDefaults.ts` |
//! | [`sandbox_providers`] | `P1-T04` Sandbox emulated provider bootstrap (all 20 manifest families) |
//! | [`fake_rails`] | deprecated compatibility alias for [`sandbox_providers`] |
//! | [`platform_settings`] | `prisma/platformSettingsSeed.ts` |
//!
//! The bulk data (blueprint catalogue, platform settings, guide copy, chrome specs) lives in
//! `src/seed/data/*.json`. Those files are generated from the TypeScript modules by
//! `backend-rs/tools/seed-snapshot/gen.ts` and committed, so the Rust seeder can never drift from
//! the contract by a transcription error. [`data`] exposes the embedded bytes and their checksums.
//!
//! Every seeder is idempotent: a second run updates the same rows through the same unique keys as
//! the Prisma `upsert`/`createMany({skipDuplicates})` calls and creates nothing new. Secrets are
//! only handled by [`sandbox_providers`], are sealed by the Vault, and are never returned by a
//! summary or written to a log; no credential is derived from the Fake Rails seeder token.

#![forbid(unsafe_code)]

pub mod base;
pub mod blueprints;
pub mod chrome;
pub mod data;
pub mod fake_rails;
pub mod platform_settings;
pub mod sandbox_providers;

use thiserror::Error;

pub use base::{seed_base, SeedOptions, SeedSummary};
pub use blueprints::seed_platform_credential_sets;
pub use fake_rails::{
    allowed_hosts_for, gateway_base_url, provider_base_url, seed_fake_rails, FakeRailsSeedOptions,
    FakeRailsSeedSummary,
};
pub use sandbox_providers::{
    fixture_catalog, seed_sandbox_providers, seed_testing_live_providers,
    EmulatorCredentialProvisioner, EmulatorProviderSeedOptions, EmulatorProviderSeedSummary,
    FakeRailsControlProvisioner, IssuedEmulatorCredential, ProviderSeedPlane,
    SandboxProviderSeedOptions, SandboxProviderSeedSummary,
};

/// A seed failure. Every variant is safe to log: no secret or ciphertext is formatted.
#[derive(Debug, Error)]
pub enum SeedError {
    /// The database rejected a statement.
    #[error("seed database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The committed snapshot/artefact is malformed or inconsistent.
    #[error("seed data error: {0}")]
    Data(String),
    /// The database schema version is not the one this seeder was built for.
    #[error("database schema version {found} does not match required version {required}")]
    SchemaVersion { found: String, required: u32 },
    /// A Vault operation failed (key missing or ciphertext rejected).
    #[error("seed vault error: {0}")]
    Vault(String),
    /// A required input is missing or invalid.
    #[error("seed configuration error: {0}")]
    Config(String),
}

impl SeedError {
    /// Builds a [`SeedError::Data`] from a message.
    ///
    /// # Errors
    /// Never returns; the `Result` shape keeps `?` ergonomic at call sites.
    pub fn data(message: impl Into<String>) -> Self {
        Self::Data(message.into())
    }
}

/// `ensureSchemaVersion` (`prisma/client/index.ts`): the seeder refuses a database built for
/// another schema. The Rust binaries expose the same value through `pg_db::REQUIRED_SCHEMA_VERSION`.
///
/// # Errors
/// Returns [`SeedError::SchemaVersion`] when `schema_versions` is missing or differs.
pub async fn ensure_schema_version(pool: &sqlx::PgPool) -> Result<(), SeedError> {
    let version: Option<i64> =
        sqlx::query_scalar("SELECT version::bigint FROM schema_versions WHERE id = 1")
            .fetch_optional(pool)
            .await?;
    if version != Some(i64::from(pg_db::REQUIRED_SCHEMA_VERSION)) {
        return Err(SeedError::SchemaVersion {
            found: version.map_or_else(|| "missing".to_owned(), |value| value.to_string()),
            required: pg_db::REQUIRED_SCHEMA_VERSION,
        });
    }
    Ok(())
}

/// Truncates a database identifier for a redacted log line (never a secret: the seeder prints the
/// database name only in the CLI, not here).
#[must_use]
pub fn redacted_target(database_url: &str) -> String {
    pg_db::url::parse_database_url(database_url, pg_db::ApplicationName::Core).map_or_else(
        |_| "<unparseable database url>".to_owned(),
        |url| {
            format!(
                "{}@{}:{}/{}",
                url.username, url.host, url.port, url.database
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_version_error_message_is_explicit() {
        let error = SeedError::SchemaVersion {
            found: "41".to_owned(),
            required: 46,
        };
        assert_eq!(
            error.to_string(),
            "database schema version 41 does not match required version 46"
        );
        let missing = SeedError::SchemaVersion {
            found: "missing".to_owned(),
            required: 46,
        };
        assert_eq!(
            missing.to_string(),
            "database schema version missing does not match required version 46"
        );
    }

    #[test]
    fn redacted_target_never_contains_the_password() {
        let target = redacted_target(
            "postgresql://pgw_app:super-secret@127.0.0.1:6432/payment_gateway?sslmode=no-verify",
        );
        assert!(!target.contains("super-secret"), "{target}");
        assert_eq!(target, "pgw_app@127.0.0.1:6432/payment_gateway");
    }
}
