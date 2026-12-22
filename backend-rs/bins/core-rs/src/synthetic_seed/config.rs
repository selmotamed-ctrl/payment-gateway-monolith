//! Profiles, environment parsing and validated options.
//!
//! Port of `core-back/prisma/syntheticSeeder/config.ts` and the environment part of
//! `core-back/prisma/syntheticSeeder/index.ts`. Three differences are deliberate and documented in
//! the tracker:
//!
//! * the options are a value object ([`SyntheticSeedOptions`]) instead of reading `process.env`
//!   inside the generators, so tests and the CLI build the same configuration;
//! * [`SyntheticSeedOptions::from_env`] owns every variable name (`SYNTHETIC_*`, `FAKE_RAILS_*`,
//!   `TESTING_SERVER`, `DEPLOYMENT_ENV`, `EXECUTION_PLANE`, `NODE_ENV`) and keeps the shared
//!   provider-policy semantics;
//! * an unknown profile is a typed error, never a silent `STANDARD` (the 2026-11-04 fix).

use std::collections::BTreeMap;

use chrono::NaiveDateTime;

use crate::synthetic_seed::error::SyntheticSeedError;

/// The three scale profiles (`SeederProfile`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SyntheticProfile {
    /// Laptop / smoke profile.
    Compact,
    /// Shared test host (the deploy default in `deploy.env`).
    Standard,
    /// Long stress profile.
    Stress,
}

impl SyntheticProfile {
    /// Parses the wire/config name case-insensitively.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "COMPACT" => Some(Self::Compact),
            "STANDARD" => Some(Self::Standard),
            "STRESS" => Some(Self::Stress),
            _ => None,
        }
    }

    /// The canonical name (`COMPACT`, `STANDARD`, `STRESS`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "COMPACT",
            Self::Standard => "STANDARD",
            Self::Stress => "STRESS",
        }
    }

    /// The profile's volume table.
    #[must_use]
    pub fn volumes(self) -> ProfileVolumes {
        match self {
            Self::Compact => PROFILES.compact,
            Self::Standard => PROFILES.standard,
            Self::Stress => PROFILES.stress,
        }
    }
}

impl std::fmt::Display for SyntheticProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Port of `ProfileVolumes` (19 fields, `config.ts:3-23`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProfileVolumes {
    pub merchants: usize,
    pub join_requests: usize,
    pub kyb_documents: usize,
    pub beneficial_owners: usize,
    pub users: usize,
    pub wallets: usize,
    pub applications: usize,
    pub payment_links: usize,
    pub payment_attempts: usize,
    pub reconciliation_runs: usize,
    pub reconciliation_items: usize,
    pub disputes: usize,
    pub adjustments: usize,
    pub cashouts: usize,
    pub aml_screenings: usize,
    pub aml_cases: usize,
    pub operator_cases: usize,
    pub approval_requests: usize,
    pub years_span: f64,
}

/// The three profile volume sets; values are byte-identical to `PROFILES` in `config.ts`.
pub struct ProfileTable {
    pub compact: ProfileVolumes,
    pub standard: ProfileVolumes,
    pub stress: ProfileVolumes,
}

/// `PROFILES` (`config.ts:25-89`).
pub const PROFILES: ProfileTable = ProfileTable {
    compact: ProfileVolumes {
        merchants: 65,
        join_requests: 80,
        kyb_documents: 420,
        beneficial_owners: 150,
        users: 160,
        wallets: 95,
        applications: 130,
        payment_links: 8_500,
        payment_attempts: 15_000,
        reconciliation_runs: 180,
        reconciliation_items: 12_000,
        disputes: 120,
        adjustments: 230,
        cashouts: 160,
        aml_screenings: 600,
        aml_cases: 95,
        operator_cases: 450,
        approval_requests: 160,
        years_span: 3.5,
    },
    standard: ProfileVolumes {
        merchants: 250,
        join_requests: 310,
        kyb_documents: 1_650,
        beneficial_owners: 580,
        users: 640,
        wallets: 380,
        applications: 520,
        payment_links: 65_000,
        payment_attempts: 120_000,
        reconciliation_runs: 720,
        reconciliation_items: 95_000,
        disputes: 900,
        adjustments: 1_500,
        cashouts: 900,
        aml_screenings: 2_800,
        aml_cases: 420,
        operator_cases: 2_900,
        approval_requests: 900,
        years_span: 3.5,
    },
    stress: ProfileVolumes {
        merchants: 1_200,
        join_requests: 1_500,
        kyb_documents: 7_800,
        beneficial_owners: 2_800,
        users: 3_000,
        wallets: 1_800,
        applications: 2_500,
        payment_links: 280_000,
        payment_attempts: 500_000,
        reconciliation_runs: 1_460,
        reconciliation_items: 400_000,
        disputes: 4_000,
        adjustments: 6_000,
        cashouts: 3_500,
        aml_screenings: 12_000,
        aml_cases: 1_800,
        operator_cases: 11_500,
        approval_requests: 4_000,
        years_span: 4.0,
    },
};

/// The validated seed configuration (`SeederConfig`).
#[derive(Debug, Clone)]
pub struct SyntheticSeedConfig {
    pub profile: SyntheticProfile,
    pub seed_key: String,
    pub namespace: String,
    pub volumes: ProfileVolumes,
    pub now: NaiveDateTime,
}

impl SyntheticSeedConfig {
    /// Validates a configuration. Empty keys/namespaces and a non-positive span are refused.
    pub fn validate(mut self) -> Result<Self, SyntheticSeedError> {
        self.seed_key = self.seed_key.trim().to_string();
        self.namespace = self.namespace.trim().to_string();
        if self.seed_key.is_empty() {
            return Err(SyntheticSeedError::InvalidOptions(
                "SYNTHETIC_SEED_KEY must not be empty".to_string(),
            ));
        }
        if self.namespace.is_empty() {
            return Err(SyntheticSeedError::InvalidOptions(
                "SYNTHETIC_DATA_NAMESPACE must not be empty".to_string(),
            ));
        }
        if !self.volumes.years_span.is_finite()
            || self.volumes.years_span <= 0.0
            || self.volumes.years_span > 10.0
        {
            return Err(SyntheticSeedError::InvalidOptions(format!(
                "years span must be a number in (0, 10]; got {}",
                self.volumes.years_span
            )));
        }
        if self.volumes.merchants == 0 {
            return Err(SyntheticSeedError::InvalidOptions(
                "the merchants volume must be at least 1".to_string(),
            ));
        }
        Ok(self)
    }
}

/// Environment values the safety gate reads. Explicit so a test (or the deploy CLI) can pass them
/// without touching the process environment.
#[derive(Debug, Clone)]
pub struct SafetyConfig {
    /// Canonical non-production testing-server designation (`TESTING_SERVER`).
    pub testing_server: bool,
    pub fake_rails_enabled: bool,
    pub fake_rails_public_base_url: Option<String>,
    pub node_env_production: bool,
    /// Deployment profile (`DEPLOYMENT_ENV` / `ENVIRONMENT`; inferred from `NODE_ENV` when absent).
    pub deployment_environment: pg_provider_policy::DeploymentEnvironment,
    /// Execution plane (`EXECUTION_PLANE`, default `LIVE`).
    pub execution_plane: pg_provider_policy::ExecutionPlane,
    pub fake_rails_allowed_hosts: Vec<String>,
    pub fake_rails_seeder_token: Option<String>,
    /// Layer 5: perform the live `POST /portal-api/internal/seeder-handshake`.
    pub live_handshake: bool,
}

impl Default for SafetyConfig {
    fn default() -> Self {
        Self {
            testing_server: false,
            fake_rails_enabled: false,
            fake_rails_public_base_url: None,
            node_env_production: false,
            deployment_environment: pg_provider_policy::DeploymentEnvironment::Development,
            execution_plane: pg_provider_policy::ExecutionPlane::Live,
            fake_rails_allowed_hosts: Vec::new(),
            fake_rails_seeder_token: None,
            live_handshake: false,
        }
    }
}

impl SafetyConfig {
    /// Replaces the environment-declared safety fields with the verified `CoreConfig` policy
    /// context (signed testing-server attestation re-checked at run time, deployment environment
    /// and execution plane). Used by the real CLI; tests may keep explicit safety fixtures.
    pub fn apply_verified_policy(&mut self, policy: &pg_provider_policy::PolicyContext) {
        self.deployment_environment = policy.deployment_environment;
        self.execution_plane = policy.execution_plane;
        self.testing_server = policy.testing_server_active();
        self.node_env_production = policy.deployment_environment.is_production();
    }

    /// Reads the environment variables with the shared testing-server policy semantics.
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Reads the same variables through an explicit lookup.
    ///
    /// The CLI resolves every flag and environment fallback through one map, so a test can prove
    /// the safety gate refuses an undeclared host without mutating the process environment.
    #[must_use]
    pub fn from_lookup<F>(lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let env = |key: &str| lookup(key).filter(|value| !value.is_empty());
        let truthy = |value: Option<String>| {
            matches!(
                value.map(|raw| raw.trim().to_ascii_lowercase()).as_deref(),
                Some("1" | "true" | "yes" | "on")
            )
        };
        let node_env_production = env("NODE_ENV").as_deref() == Some("production");
        let deployment_environment = env("DEPLOYMENT_ENV")
            .or_else(|| env("ENVIRONMENT"))
            .and_then(|raw| pg_provider_policy::DeploymentEnvironment::parse(&raw))
            .unwrap_or(if node_env_production {
                pg_provider_policy::DeploymentEnvironment::Production
            } else {
                pg_provider_policy::DeploymentEnvironment::Development
            });
        let execution_plane = env("EXECUTION_PLANE")
            .and_then(|raw| pg_provider_policy::ExecutionPlane::parse(&raw))
            .unwrap_or(pg_provider_policy::ExecutionPlane::Live);
        let canonical = env("TESTING_SERVER").map(|value| truthy(Some(value)));
        let legacy = truthy(env("IS_TEST_SERVER"));
        // Canonical TESTING_SERVER wins when present. The legacy alias is only honoured outside
        // production, and never unlocks production.
        let testing_server = match canonical {
            Some(value) => value,
            None => legacy && !deployment_environment.is_production(),
        };
        Self {
            testing_server,
            fake_rails_enabled: truthy(env("FAKE_RAILS_ENABLED")),
            fake_rails_public_base_url: env("FAKE_RAILS_PUBLIC_BASE_URL"),
            node_env_production,
            deployment_environment,
            execution_plane,
            fake_rails_allowed_hosts: env("FAKE_RAILS_ALLOWED_HOSTS")
                .unwrap_or_default()
                .split(',')
                .map(|entry| entry.trim().to_ascii_lowercase())
                .filter(|entry| !entry.is_empty())
                .collect(),
            fake_rails_seeder_token: env("FAKE_RAILS_SEEDER_TOKEN"),
            live_handshake: true,
        }
    }
}

/// Everything [`crate::synthetic_seed::run`] needs.
#[derive(Debug, Clone)]
pub struct SyntheticSeedOptions {
    pub profile: SyntheticProfile,
    pub seed_key: String,
    pub namespace: String,
    /// `None` uses the profile's `yearsSpan`; a valid override replaces it.
    pub years_span: Option<f64>,
    /// A reduced volume table (tests, small environments). `None` uses the profile.
    pub volumes: Option<ProfileVolumes>,
    pub now: Option<NaiveDateTime>,
    pub safety: SafetyConfig,
    /// Skip the Fake Rails handshake and bulk sync (a pure database verification run).
    pub skip_fake_rails_sync: bool,
    /// Print per-table progress through `tracing` (`SYNTHETIC_SEED_VERBOSE`).
    pub verbose: bool,
    /// Store the derived sensitive columns as plain text instead of Vault ciphertext.
    ///
    /// Development/test only: the CLI refuses it when `NODE_ENV=production`, and the safety gate
    /// still requires `TESTING_SERVER=true` on a non-production deployment. The TypeScript seeder has no such switch; it exists so
    /// a lab run without a Vault key can still populate the ledger and exercise the audit.
    pub plaintext: bool,
    /// Delete the completed-run marker for `seed_key` before the skip check.
    ///
    /// This never touches generated rows: the marker records a completed run, so removing it makes
    /// the seeder try again (useful after an operator manually removed the rows). It is the
    /// documented "reset" counterpart of the idempotent "skip" marker.
    pub reset_marker: bool,
    /// When a previous run wrote rows but never recorded its completion marker, verify the
    /// database-level invariants, remove orphan attempt groups and record the marker instead of
    /// generating a second history (which would violate the link foreign key).
    pub finalize_existing: bool,
}

impl SyntheticSeedOptions {
    /// A named profile with production-grade defaults.
    #[must_use]
    pub fn new(profile: SyntheticProfile, seed_key: impl Into<String>) -> Self {
        Self {
            profile,
            seed_key: seed_key.into(),
            namespace: "synthv1".to_string(),
            years_span: None,
            volumes: None,
            now: None,
            safety: SafetyConfig::default(),
            skip_fake_rails_sync: false,
            verbose: false,
            plaintext: false,
            reset_marker: false,
            finalize_existing: false,
        }
    }

    /// Reads the full TypeScript environment (`loadSeederConfig` + `SeederSafetyGate` inputs).
    pub fn from_env() -> Result<Self, SyntheticSeedError> {
        let env = |key: &str| std::env::var(key).ok();
        let raw_profile = env("SYNTHETIC_SEED_PROFILE")
            .or_else(|| env("SYNTHETIC_DATA_PROFILE"))
            .unwrap_or_default();
        let profile = if raw_profile.trim().is_empty() {
            SyntheticProfile::Standard
        } else {
            SyntheticProfile::parse(&raw_profile).ok_or_else(|| {
                SyntheticSeedError::InvalidOptions(format!(
                    "Unknown synthetic seed profile \"{raw_profile}\"; expected COMPACT, STANDARD or STRESS"
                ))
            })?
        };
        let seed_key = env("SYNTHETIC_SEED_KEY")
            .or_else(|| env("SYNTHETIC_DATA_SEED"))
            .unwrap_or_else(|| "libya-pg-2023-2026".to_string());
        let namespace = env("SYNTHETIC_DATA_NAMESPACE").unwrap_or_else(|| "synthv1".to_string());
        // `deploy/lib/hostPlanner.ts` writes SYNTHETIC_SEED_YEARS_SPAN; every spelling is accepted,
        // first one set wins (the 2026-11-04 fix).
        let raw_years = env("SYNTHETIC_SEED_YEARS_SPAN")
            .or_else(|| env("SYNTHETIC_YEARS_SPAN"))
            .or_else(|| env("SYNTHETIC_DATA_YEARS"));
        let years_span = raw_years.and_then(|raw| raw.trim().parse::<f64>().ok());
        let plaintext = matches!(
            env("SYNTHETIC_SEED_PLAINTEXT")
                .or_else(|| env("SEED_PLAINTEXT_SECRETS"))
                .map(|value| value.trim().to_ascii_lowercase())
                .as_deref(),
            Some("1" | "true" | "yes" | "on")
        );
        Ok(Self {
            profile,
            seed_key,
            namespace,
            years_span,
            volumes: None,
            now: None,
            safety: SafetyConfig::from_env(),
            skip_fake_rails_sync: false,
            verbose: env("SYNTHETIC_SEED_VERBOSE").as_deref() == Some("true"),
            plaintext,
            reset_marker: false,
            finalize_existing: matches!(
                env("SYNTHETIC_SEED_FINALIZE_EXISTING")
                    .map(|value| value.trim().to_ascii_lowercase())
                    .as_deref(),
                Some("1" | "true" | "yes" | "on")
            ),
        })
    }

    /// Normalises into a validated [`SyntheticSeedConfig`].
    ///
    /// `now` defaults to the database clock when the runner opens the context (`None` here); the
    /// runner fills it so a long run uses one clock.
    pub fn into_config(
        self,
        now: NaiveDateTime,
    ) -> Result<SyntheticSeedConfig, SyntheticSeedError> {
        let base_volumes = self.profile.volumes();
        let mut volumes = self.volumes.unwrap_or(base_volumes);
        if let Some(years) = self.years_span {
            if years.is_finite() && years > 0.0 && years <= 10.0 {
                volumes.years_span = years;
            } else {
                return Err(SyntheticSeedError::InvalidOptions(format!(
                    "years span must be in (0, 10]; got {years}"
                )));
            }
        }
        SyntheticSeedConfig {
            profile: self.profile,
            seed_key: self.seed_key,
            namespace: self.namespace,
            volumes,
            now,
        }
        .validate()
    }
}

/// Reduces a volume table for tests without changing the profile semantics. The runner and the
/// database tests use it; production callers pass a full profile.
#[must_use]
pub fn scaled_volumes(base: ProfileVolumes, merchants: usize, attempts: usize) -> ProfileVolumes {
    ProfileVolumes {
        merchants,
        join_requests: merchants,
        kyb_documents: merchants.saturating_mul(4),
        beneficial_owners: merchants,
        users: merchants.saturating_mul(2).max(merchants),
        wallets: merchants,
        applications: merchants,
        payment_links: attempts.max(1),
        payment_attempts: attempts.max(1),
        reconciliation_runs: 1,
        reconciliation_items: 0,
        disputes: 0,
        adjustments: 0,
        cashouts: 0,
        aml_screenings: 0,
        aml_cases: 0,
        operator_cases: 0,
        approval_requests: 0,
        years_span: base.years_span.min(0.25),
    }
}

/// A stable, sorted view of the profile volumes for logs and the summary.
#[must_use]
pub fn volume_summary(volumes: &ProfileVolumes) -> BTreeMap<String, u64> {
    let mut map = BTreeMap::new();
    map.insert("merchants".to_string(), volumes.merchants as u64);
    map.insert("joinRequests".to_string(), volumes.join_requests as u64);
    map.insert("kybDocuments".to_string(), volumes.kyb_documents as u64);
    map.insert(
        "beneficialOwners".to_string(),
        volumes.beneficial_owners as u64,
    );
    map.insert("users".to_string(), volumes.users as u64);
    map.insert("wallets".to_string(), volumes.wallets as u64);
    map.insert("applications".to_string(), volumes.applications as u64);
    map.insert("paymentLinks".to_string(), volumes.payment_links as u64);
    map.insert(
        "paymentAttempts".to_string(),
        volumes.payment_attempts as u64,
    );
    map.insert(
        "reconciliationRuns".to_string(),
        volumes.reconciliation_runs as u64,
    );
    map.insert(
        "reconciliationItems".to_string(),
        volumes.reconciliation_items as u64,
    );
    map.insert("disputes".to_string(), volumes.disputes as u64);
    map.insert("adjustments".to_string(), volumes.adjustments as u64);
    map.insert("cashouts".to_string(), volumes.cashouts as u64);
    map.insert("amlScreenings".to_string(), volumes.aml_screenings as u64);
    map.insert("amlCases".to_string(), volumes.aml_cases as u64);
    map.insert("operatorCases".to_string(), volumes.operator_cases as u64);
    map.insert(
        "approvalRequests".to_string(),
        volumes.approval_requests as u64,
    );
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_table_matches_typescript() {
        assert_eq!(PROFILES.compact.merchants, 65);
        assert_eq!(PROFILES.compact.payment_attempts, 15_000);
        assert_eq!(PROFILES.standard.payment_links, 65_000);
        assert_eq!(PROFILES.stress.payment_attempts, 500_000);
        assert!((PROFILES.stress.years_span - 4.0).abs() < f64::EPSILON);
    }

    #[test]
    fn unknown_profile_is_refused() {
        assert_eq!(SyntheticProfile::parse("COMPAKT"), None);
        assert_eq!(
            SyntheticProfile::parse(" compact "),
            Some(SyntheticProfile::Compact)
        );
    }

    #[test]
    fn config_validation_refuses_empty_keys_and_bad_span() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("valid date in test");
        let mut options = SyntheticSeedOptions::new(SyntheticProfile::Compact, "  ");
        assert!(options.clone().into_config(now).is_err());
        options.seed_key = "seed".to_string();
        options.years_span = Some(11.0);
        assert!(options.clone().into_config(now).is_err());
        options.years_span = Some(0.5);
        let config = options.into_config(now).expect("valid config");
        assert!((config.volumes.years_span - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn scaled_volumes_is_internally_consistent() {
        let volumes = scaled_volumes(PROFILES.compact, 4, 20);
        assert_eq!(volumes.merchants, 4);
        assert_eq!(volumes.kyb_documents, 16);
        assert_eq!(volumes.payment_links, 20);
        assert_eq!(volumes.approval_requests, 0);
    }

    #[test]
    fn volume_summary_has_every_volume_field() {
        assert_eq!(volume_summary(&PROFILES.compact).len(), 18);
    }

    #[test]
    fn verified_policy_context_overrides_raw_safety_environment_flags() {
        let mut safety = SafetyConfig::from_lookup(|key| match key {
            "TESTING_SERVER" => Some("true".to_string()),
            "DEPLOYMENT_ENV" => Some("development".to_string()),
            "EXECUTION_PLANE" => Some("LIVE".to_string()),
            _ => None,
        });
        assert!(safety.testing_server);
        let unverified = pg_provider_policy::PolicyContext::new(
            pg_provider_policy::DeploymentEnvironment::Development,
            pg_provider_policy::ExecutionPlane::Live,
        );
        safety.apply_verified_policy(&unverified);
        assert!(!safety.testing_server);
        let attested = unverified.with_testing_server(true);
        safety.apply_verified_policy(&attested);
        assert!(safety.testing_server);
        assert!(!safety.node_env_production);
    }
}
