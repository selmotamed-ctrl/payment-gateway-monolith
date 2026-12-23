//! Typed errors of the synthetic seeder.
//!
//! The seeder never panics: a bad option, a blocked safety gate, a generator inconsistency, a
//! failed invariant or a database error all surface as a [`SyntheticSeedError`]. The runner
//! converts a missing marker and a failed audit into the same typed refusal so a deploy step can
//! fail loudly without aborting the process.

use rust_decimal::Decimal;

/// Everything that can stop a synthetic seed run.
#[derive(Debug, thiserror::Error)]
pub enum SyntheticSeedError {
    /// The caller passed an option the seeder cannot accept (unknown profile, empty key, ...).
    #[error("invalid synthetic seed options: {0}")]
    InvalidOptions(String),

    /// The five-layer safety gate refused the run.
    #[error("synthetic seeder blocked: {0}")]
    Blocked(String),

    /// A database statement failed. The caller decides whether to retry.
    #[error("synthetic seeder database error: {0}")]
    Database(#[from] sqlx::Error),

    /// The Vault refused a plaintext, key id or payload.
    #[error("synthetic seeder vault error: {0}")]
    Vault(String),

    /// A generator could not build a consistent graph row (resolution failure, duplicate key...).
    #[error("synthetic seeder generation error: {0}")]
    Generation(String),

    /// The in-memory or post-seed invariant suite found a violation.
    #[error("synthetic seeder invariant failed: {0}")]
    Invariant(String),

    /// The post-seed database comparison or SQL ledger proof failed.
    #[error("synthetic seeder audit failed: {0}")]
    Audit(String),

    /// Fake Rails could not be reached, refused the handshake or rejected a bulk batch.
    #[error("synthetic seeder Fake Rails error: {0}")]
    FakeRails(String),

    /// A port that needs a dependency this crate does not carry (noted in historical compatibility notes).
    #[error("synthetic seeder unsupported: {0}")]
    Unsupported(String),
}

impl SyntheticSeedError {
    /// A generation error with a formatted message.
    #[must_use]
    pub fn generation(message: impl Into<String>) -> Self {
        Self::Generation(message.into())
    }

    /// An invariant failure with a formatted message.
    #[must_use]
    pub fn invariant(message: impl Into<String>) -> Self {
        Self::Invariant(message.into())
    }

    /// An audit failure with a formatted message.
    #[must_use]
    pub fn audit(message: impl Into<String>) -> Self {
        Self::Audit(message.into())
    }

    /// Stable machine-readable code, used by the CLI and the deploy step.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidOptions(_) => "SYNTHETIC_SEED_INVALID_OPTIONS",
            Self::Blocked(_) => "SYNTHETIC_SEED_BLOCKED",
            Self::Database(_) => "SYNTHETIC_SEED_DATABASE_ERROR",
            Self::Vault(_) => "SYNTHETIC_SEED_VAULT_ERROR",
            Self::Generation(_) => "SYNTHETIC_SEED_GENERATION_FAILED",
            Self::Invariant(_) => "SYNTHETIC_SEED_INVARIANT_FAILED",
            Self::Audit(_) => "SYNTHETIC_SEED_AUDIT_FAILED",
            Self::FakeRails(_) => "SYNTHETIC_SEED_FAKE_RAILS_FAILED",
            Self::Unsupported(_) => "SYNTHETIC_SEED_UNSUPPORTED",
        }
    }
}

impl From<pg_crypto::VaultError> for SyntheticSeedError {
    fn from(error: pg_crypto::VaultError) -> Self {
        Self::Vault(error.to_string())
    }
}

/// Formats a decimal exactly like the TypeScript `toFixed(4)` used for every money string.
#[must_use]
pub fn money_text(value: Decimal) -> String {
    crate::synthetic_seed::money::money(value)
}
