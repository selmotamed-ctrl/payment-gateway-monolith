//! `core-rs seed synthetic` — the CLI surface of the synthetic operational-history seeder.
//!
//! Ports the environment surface of `core-back/prisma/syntheticSeeder/{config,index}.ts`:
//!
//! | TypeScript variable | Flag / fallback |
//! | :--- | :--- |
//! | `SYNTHETIC_SEED_PROFILE` (or `SYNTHETIC_DATA_PROFILE`) | `--profile` |
//! | `SYNTHETIC_SEED_KEY` (or `SYNTHETIC_DATA_SEED`) | `--seed-key` |
//! | `SYNTHETIC_DATA_NAMESPACE` | `--namespace` |
//! | `SYNTHETIC_SEED_YEARS_SPAN` / `SYNTHETIC_YEARS_SPAN` / `SYNTHETIC_DATA_YEARS` | `--years-span` |
//! | `SYNTHETIC_SEED_VERBOSE` | `--verbose` |
//! | `SEED_PLAINTEXT_SECRETS` / `SYNTHETIC_SEED_PLAINTEXT` | `--plaintext` |
//!
//! The TypeScript seeder had no flags: every knob was an environment variable. The flags are
//! additive and the environment stays the default, so `bun run seed-synthetic-history` and
//! `core-rs seed synthetic` read the same configuration. Volume overrides (`--merchants`,
//! `--payment-attempts`, …) are a Rust addition for labs; the profile table is unchanged.
//!
//! # Safety
//!
//! `TESTING_SERVER`, `FAKE_RAILS_*`, `DEPLOYMENT_ENV` and `NODE_ENV` are **never** flags. A command line must not be
//! able to declare a production host a test server, so the five-layer gate still reads the deploy
//! environment only (see [`crate::synthetic_seed::safety`]). `--skip-fake-rails-sync` skips only
//! layer 5 and the bulk sync; layers 1-4 stay mandatory.
//!
//! # Idempotency
//!
//! A completed run writes a `SYNTHETIC_SEED` marker keyed by the seed key; a second run is a no-op
//! and prints the same "already seeded successfully" phrase the deploy step greps for.
//! `--reset-marker` deletes only that marker row before the check (never generated data) so an
//! operator can retry after manually cleaning the rows. `--dry-run` validates options, the schema
//! version, the marker and safety layers 1-4 and writes nothing.

#![forbid(unsafe_code)]

use chrono::NaiveDateTime;
use clap::Args;
use sqlx::PgPool;

use crate::synthetic_seed::config::{
    ProfileVolumes, SafetyConfig, SyntheticProfile, SyntheticSeedOptions,
};
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::runner::{self, SyntheticSeedPlan, SyntheticSeedSummary};

/// The `seedRunKey` default (`config.ts:120`).
const DEFAULT_SEED_KEY: &str = "libya-pg-2023-2026";
/// `SYNTHETIC_DATA_NAMESPACE` default (`config.ts:121`).
const DEFAULT_NAMESPACE: &str = "synthv1";

/// `core-rs seed synthetic`.
#[derive(Debug, Clone, Default, Args)]
#[command(about = "Seed the multi-year synthetic operational history")]
pub struct SyntheticArgs {
    /// Profile to generate: COMPACT, STANDARD or STRESS.
    #[arg(long, value_name = "PROFILE")]
    pub profile: Option<String>,
    /// Seed key used by the idempotency marker.
    #[arg(long, value_name = "KEY")]
    pub seed_key: Option<String>,
    /// Data namespace (keys the generated ids).
    #[arg(long, value_name = "NAMESPACE")]
    pub namespace: Option<String>,
    /// Simulated history span in years, in (0, 10].
    #[arg(long, value_name = "YEARS")]
    pub years_span: Option<f64>,
    /// Deterministic clock (RFC 3339 or `YYYY-MM-DDTHH:MM:SS`); testing only.
    #[arg(long, value_name = "TIMESTAMP")]
    pub now: Option<String>,
    /// Print per-table write counts.
    #[arg(long)]
    pub verbose: bool,
    /// Store sensitive columns in clear text instead of Vault ciphertext (development only).
    #[arg(long)]
    pub plaintext: bool,
    /// Print the plan and validate the target; write nothing.
    #[arg(long, conflicts_with = "reset_marker")]
    pub dry_run: bool,
    /// Delete the completed-run marker for the seed key, then run.
    #[arg(long)]
    pub reset_marker: bool,
    /// Verify an interrupted existing history, remove orphan attempt groups and record its
    /// completion marker instead of generating a second history.
    #[arg(long)]
    pub finalize_existing: bool,
    /// Skip the Fake Rails handshake (layer 5) and bulk sync.
    #[arg(long)]
    pub skip_fake_rails_sync: bool,
    #[command(flatten)]
    pub volumes: VolumeArgs,
}

/// Explicit volume overrides on top of the profile table.
///
/// Every field defaults to the profile value. Setting any field makes the whole table explicit, so
/// an operator can ask for a tiny lab run without editing the profile constants.
#[derive(Debug, Clone, Default, Args)]
#[command(next_help_heading = "Volume overrides")]
pub struct VolumeArgs {
    #[arg(long, value_name = "N")]
    pub merchants: Option<usize>,
    #[arg(long, value_name = "N")]
    pub join_requests: Option<usize>,
    #[arg(long, value_name = "N")]
    pub kyb_documents: Option<usize>,
    #[arg(long, value_name = "N")]
    pub beneficial_owners: Option<usize>,
    #[arg(long, value_name = "N")]
    pub users: Option<usize>,
    #[arg(long, value_name = "N")]
    pub wallets: Option<usize>,
    #[arg(long, value_name = "N")]
    pub applications: Option<usize>,
    #[arg(long, value_name = "N")]
    pub payment_links: Option<usize>,
    /// Payment attempts (alias `--attempts`).
    #[arg(long, value_name = "N", visible_alias = "attempts")]
    pub payment_attempts: Option<usize>,
    #[arg(long, value_name = "N")]
    pub reconciliation_runs: Option<usize>,
    #[arg(long, value_name = "N")]
    pub reconciliation_items: Option<usize>,
    #[arg(long, value_name = "N")]
    pub disputes: Option<usize>,
    #[arg(long, value_name = "N")]
    pub adjustments: Option<usize>,
    #[arg(long, value_name = "N")]
    pub cashouts: Option<usize>,
    #[arg(long, value_name = "N")]
    pub aml_screenings: Option<usize>,
    #[arg(long, value_name = "N")]
    pub aml_cases: Option<usize>,
    #[arg(long, value_name = "N")]
    pub operator_cases: Option<usize>,
    #[arg(long, value_name = "N")]
    pub approval_requests: Option<usize>,
}

impl VolumeArgs {
    /// True when at least one volume was overridden.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.merchants.is_none()
            && self.join_requests.is_none()
            && self.kyb_documents.is_none()
            && self.beneficial_owners.is_none()
            && self.users.is_none()
            && self.wallets.is_none()
            && self.applications.is_none()
            && self.payment_links.is_none()
            && self.payment_attempts.is_none()
            && self.reconciliation_runs.is_none()
            && self.reconciliation_items.is_none()
            && self.disputes.is_none()
            && self.adjustments.is_none()
            && self.cashouts.is_none()
            && self.aml_screenings.is_none()
            && self.aml_cases.is_none()
            && self.operator_cases.is_none()
            && self.approval_requests.is_none()
    }

    /// Applies the overrides to a profile table.
    #[must_use]
    pub fn apply(&self, base: ProfileVolumes) -> ProfileVolumes {
        let mut volumes = base;
        if let Some(value) = self.merchants {
            volumes.merchants = value;
        }
        if let Some(value) = self.join_requests {
            volumes.join_requests = value;
        }
        if let Some(value) = self.kyb_documents {
            volumes.kyb_documents = value;
        }
        if let Some(value) = self.beneficial_owners {
            volumes.beneficial_owners = value;
        }
        if let Some(value) = self.users {
            volumes.users = value;
        }
        if let Some(value) = self.wallets {
            volumes.wallets = value;
        }
        if let Some(value) = self.applications {
            volumes.applications = value;
        }
        if let Some(value) = self.payment_links {
            volumes.payment_links = value;
        }
        if let Some(value) = self.payment_attempts {
            volumes.payment_attempts = value;
        }
        if let Some(value) = self.reconciliation_runs {
            volumes.reconciliation_runs = value;
        }
        if let Some(value) = self.reconciliation_items {
            volumes.reconciliation_items = value;
        }
        if let Some(value) = self.disputes {
            volumes.disputes = value;
        }
        if let Some(value) = self.adjustments {
            volumes.adjustments = value;
        }
        if let Some(value) = self.cashouts {
            volumes.cashouts = value;
        }
        if let Some(value) = self.aml_screenings {
            volumes.aml_screenings = value;
        }
        if let Some(value) = self.aml_cases {
            volumes.aml_cases = value;
        }
        if let Some(value) = self.operator_cases {
            volumes.operator_cases = value;
        }
        if let Some(value) = self.approval_requests {
            volumes.approval_requests = value;
        }
        volumes
    }
}

/// Resolves a trimmed environment value.
fn env_trim(lookup: &impl Fn(&str) -> Option<String>, key: &str) -> Option<String> {
    lookup(key)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Reads the loose boolean spellings the deploy already writes (`1`, `true`, `yes`, `on`).
fn env_bool(lookup: &impl Fn(&str) -> Option<String>, key: &str) -> bool {
    matches!(
        env_trim(lookup, key)
            .map(|value| value.to_ascii_lowercase())
            .as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

/// Parses `--now` (RFC 3339 with an offset, or a naive UTC timestamp).
fn parse_now(raw: &str) -> Option<NaiveDateTime> {
    let raw = raw.trim();
    if let Ok(value) = chrono::DateTime::parse_from_rfc3339(raw) {
        return Some(value.naive_utc());
    }
    for format in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(value) = NaiveDateTime::parse_from_str(raw, format) {
            return Some(value);
        }
    }
    None
}

impl SyntheticArgs {
    /// Resolves the flags and their TypeScript environment fallbacks.
    ///
    /// # Errors
    /// Returns [`SyntheticSeedError::InvalidOptions`] for an unknown profile, a malformed clock or
    /// an option combination the seeder cannot run.
    pub fn resolve(&self) -> Result<SyntheticSeedOptions, SyntheticSeedError> {
        self.resolve_with(|key| std::env::var(key).ok())
    }

    /// Resolves against an explicit lookup (tests pass a map instead of the process environment).
    ///
    /// # Errors
    /// Same as [`SyntheticArgs::resolve`].
    pub(crate) fn resolve_with<F>(
        &self,
        lookup: F,
    ) -> Result<SyntheticSeedOptions, SyntheticSeedError>
    where
        F: Fn(&str) -> Option<String>,
    {
        if self.dry_run && self.reset_marker {
            return Err(SyntheticSeedError::InvalidOptions(
                "--dry-run cannot be combined with --reset-marker: a dry run writes nothing"
                    .to_string(),
            ));
        }

        let raw_profile = self
            .profile
            .clone()
            .or_else(|| env_trim(&lookup, "SYNTHETIC_SEED_PROFILE"))
            .or_else(|| env_trim(&lookup, "SYNTHETIC_DATA_PROFILE"));
        let profile = match raw_profile {
            None => SyntheticProfile::Standard,
            Some(raw) => SyntheticProfile::parse(&raw).ok_or_else(|| {
                SyntheticSeedError::InvalidOptions(format!(
                    "Unknown synthetic seed profile \"{raw}\"; expected COMPACT, STANDARD or STRESS"
                ))
            })?,
        };

        let seed_key = self
            .seed_key
            .clone()
            .or_else(|| env_trim(&lookup, "SYNTHETIC_SEED_KEY"))
            .or_else(|| env_trim(&lookup, "SYNTHETIC_DATA_SEED"))
            .unwrap_or_else(|| DEFAULT_SEED_KEY.to_string());
        let namespace = self
            .namespace
            .clone()
            .or_else(|| env_trim(&lookup, "SYNTHETIC_DATA_NAMESPACE"))
            .unwrap_or_else(|| DEFAULT_NAMESPACE.to_string());

        let years_span = match self.years_span {
            Some(value) => Some(value),
            None => env_trim(&lookup, "SYNTHETIC_SEED_YEARS_SPAN")
                .or_else(|| env_trim(&lookup, "SYNTHETIC_YEARS_SPAN"))
                .or_else(|| env_trim(&lookup, "SYNTHETIC_DATA_YEARS"))
                .and_then(|raw| raw.parse::<f64>().ok()),
        };

        let now = match &self.now {
            None => None,
            Some(raw) => Some(parse_now(raw).ok_or_else(|| {
                SyntheticSeedError::InvalidOptions(format!(
                    "--now expects an RFC 3339 timestamp or YYYY-MM-DDTHH:MM:SS; got '{raw}'"
                ))
            })?),
        };

        let volumes = if self.volumes.is_empty() {
            None
        } else {
            Some(self.volumes.apply(profile.volumes()))
        };

        Ok(SyntheticSeedOptions {
            profile,
            seed_key,
            namespace,
            years_span,
            volumes,
            now,
            safety: SafetyConfig::from_lookup(&lookup),
            skip_fake_rails_sync: self.skip_fake_rails_sync,
            verbose: self.verbose || env_bool(&lookup, "SYNTHETIC_SEED_VERBOSE"),
            plaintext: self.plaintext
                || env_bool(&lookup, "SYNTHETIC_SEED_PLAINTEXT")
                || env_bool(&lookup, "SEED_PLAINTEXT_SECRETS"),
            reset_marker: self.reset_marker,
            finalize_existing: self.finalize_existing,
        })
    }
}

/// Runs `core-rs seed synthetic`.
///
/// # Errors
/// Propagates every typed refusal (invalid options, safety gate, generation, invariant, audit,
/// Fake Rails). The binary maps it to exit code 1.
pub async fn execute(pool: &PgPool, args: SyntheticArgs) -> Result<(), SyntheticSeedError> {
    let started = std::time::Instant::now();
    let options = args.resolve()?;
    execute_with_options(pool, args.dry_run, options, started).await
}

/// Runs the synthetic seeder with the verified runtime configuration from [`CoreConfig`].
///
/// The signed testing-server attestation is re-verified on every call (signature, keyring,
/// deployment binding, expiry) and the policy context is derived from the process execution
/// plane/deployment environment. Raw `TESTING_SERVER=true` in an unverified environment cannot
/// unlock Live emulated seeding.
pub async fn execute_verified(
    pool: &PgPool,
    args: SyntheticArgs,
    config: &crate::config::CoreConfig,
) -> Result<(), SyntheticSeedError> {
    let started = std::time::Instant::now();
    let mut options = args.resolve()?;
    let now = chrono::Utc::now().timestamp();
    let policy = config.runtime_policy_context(now);
    options.safety.apply_verified_policy(&policy);
    execute_with_options(pool, args.dry_run, options, started).await
}

async fn execute_with_options(
    pool: &PgPool,
    dry_run: bool,
    options: SyntheticSeedOptions,
    started: std::time::Instant,
) -> Result<(), SyntheticSeedError> {
    if dry_run {
        let plan = runner::dry_run(pool, &options).await?;
        print_plan(&plan);
        return Ok(());
    }
    let summary = runner::run(pool, &options).await?;
    print_summary(&summary, options.verbose, started);
    Ok(())
}

/// Prints the dry-run plan (stable key=value lines a deploy log can grep).
pub fn print_plan(plan: &SyntheticSeedPlan) {
    println!(
        "[synthetic-seeder] dry run: profile={} seed={} namespace={} span={}y",
        plan.profile, plan.seed_key, plan.namespace, plan.years_span
    );
    let volumes = plan
        .volumes
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join(" ");
    println!("[synthetic-seeder] dry run: volumes {volumes}");
    println!(
        "[synthetic-seeder] dry run: schema version {} (required {})",
        plan.schema_version, plan.required_schema_version
    );
    if plan.marker_would_be_reset {
        println!(
            "[synthetic-seeder] dry run: --reset-marker would delete the completed marker (present={})",
            plan.marker_present
        );
    }
    if plan.safety_evaluated {
        println!("[synthetic-seeder] dry run: safety layers 1-4 OK (handshake not attempted)");
    } else {
        println!("[synthetic-seeder] dry run: safety gate not evaluated (marker skips the run)");
    }
    if let Some(reason) = &plan.skip_reason {
        println!("[synthetic-seeder] dry run: would skip: {reason}");
    } else if plan.would_seed() {
        println!(
            "[synthetic-seeder] dry run: would seed (skipFakeRailsSync={} plaintext={} verbose={}); nothing written",
            plan.skip_fake_rails_sync, plan.plaintext, plan.verbose
        );
    }
}

/// Prints the run result: counts, audit result, drift and the idempotency outcome.
pub fn print_summary(summary: &SyntheticSeedSummary, verbose: bool, started: std::time::Instant) {
    let elapsed = started.elapsed().as_secs_f64();
    if summary.skipped {
        if let Some(reason) = &summary.skip_reason {
            println!("[synthetic-seeder] {reason}; skipping.");
            println!(
                "[synthetic-seeder] set a new seed key (or --reset-marker after cleaning the rows) to generate a fresh history"
            );
        }
        println!(
            "[synthetic-seeder] done in {elapsed:.1}s · {} attempts · {} journal lines · drift {} LYD (unchanged)",
            summary.attempts, summary.journal_lines, summary.ledger_drift
        );
        return;
    }
    println!(
        "[synthetic-seeder] wrote {} rows across {} tables",
        summary.rows_written,
        summary.tables.len()
    );
    for line in summary.report_lines(verbose) {
        println!("[synthetic-seeder] {line}");
    }
    println!(
        "[synthetic-seeder] done in {elapsed:.1}s · {} attempts · {} journal lines · drift {} LYD",
        summary.attempts, summary.journal_lines, summary.ledger_drift
    );
}

#[cfg(test)]
mod tests {
    use clap::{Parser, Subcommand};

    use super::*;
    use crate::synthetic_seed::safety::assert_declared_test_server;

    #[derive(Debug, Parser)]
    struct Harness {
        #[command(subcommand)]
        command: HarnessCommand,
    }

    #[derive(Debug, Subcommand)]
    enum HarnessCommand {
        Synthetic(SyntheticArgs),
    }

    fn parse(args: &[&str]) -> SyntheticArgs {
        let harness = Harness::try_parse_from(args).expect("valid CLI arguments");
        match harness.command {
            HarnessCommand::Synthetic(synthetic) => synthetic,
        }
    }

    fn no_env(_: &str) -> Option<String> {
        None
    }

    fn test_env(key: &str) -> Option<String> {
        match key {
            "TESTING_SERVER" | "FAKE_RAILS_ENABLED" => Some("true".to_string()),
            "DEPLOYMENT_ENV" => Some("test".to_string()),
            "FAKE_RAILS_PUBLIC_BASE_URL" => Some("http://127.0.0.1:8444".to_string()),
            "FAKE_RAILS_ALLOWED_HOSTS" => Some("127.0.0.1".to_string()),
            "FAKE_RAILS_SEEDER_TOKEN" => Some("token".to_string()),
            _ => None,
        }
    }

    #[test]
    fn defaults_match_the_typescript_config() {
        let options = parse(&["harness", "synthetic"])
            .resolve_with(no_env)
            .expect("defaults resolve");
        assert_eq!(options.profile, SyntheticProfile::Standard);
        assert_eq!(options.seed_key, "libya-pg-2023-2026");
        assert_eq!(options.namespace, "synthv1");
        assert!(!options.skip_fake_rails_sync);
        assert!(!options.plaintext);
        assert!(!options.reset_marker);
        let volumes = options.profile.volumes();
        assert_eq!(volumes.payment_attempts, 120_000);
    }

    #[test]
    fn flags_override_every_option() {
        let options = parse(&[
            "harness",
            "synthetic",
            "--profile",
            "compact",
            "--seed-key",
            "lab-1",
            "--namespace",
            "lab1",
            "--years-span",
            "0.5",
            "--merchants",
            "4",
            "--attempts",
            "20",
            "--disputes",
            "2",
            "--skip-fake-rails-sync",
            "--plaintext",
            "--verbose",
            "--reset-marker",
        ])
        .resolve_with(no_env)
        .expect("explicit options resolve");
        assert_eq!(options.profile, SyntheticProfile::Compact);
        assert_eq!(options.seed_key, "lab-1");
        assert_eq!(options.namespace, "lab1");
        assert_eq!(options.years_span, Some(0.5));
        assert!(options.skip_fake_rails_sync);
        assert!(options.plaintext);
        assert!(options.verbose);
        assert!(options.reset_marker);
        let volumes = options.volumes.expect("volume overrides");
        assert_eq!(volumes.merchants, 4);
        assert_eq!(volumes.payment_attempts, 20);
        assert_eq!(volumes.disputes, 2);
        // Untouched fields stay at the COMPACT profile.
        assert_eq!(volumes.kyb_documents, 420);
    }

    #[test]
    fn environment_is_the_typescript_fallback() {
        let env = |key: &str| match key {
            "SYNTHETIC_DATA_PROFILE" => Some("COMPACT".to_string()),
            "SYNTHETIC_DATA_SEED" => Some("env-seed".to_string()),
            "SYNTHETIC_DATA_NAMESPACE" => Some("envns".to_string()),
            "SYNTHETIC_YEARS_SPAN" => Some("0.25".to_string()),
            "SYNTHETIC_SEED_VERBOSE" => Some("true".to_string()),
            "SEED_PLAINTEXT_SECRETS" => Some("1".to_string()),
            _ => None,
        };
        let options = parse(&["harness", "synthetic"])
            .resolve_with(env)
            .expect("environment fallbacks resolve");
        assert_eq!(options.profile, SyntheticProfile::Compact);
        assert_eq!(options.seed_key, "env-seed");
        assert_eq!(options.namespace, "envns");
        assert_eq!(options.years_span, Some(0.25));
        assert!(options.verbose);
        assert!(options.plaintext);
    }

    #[test]
    fn explicit_flags_beat_environment_values() {
        let env = |key: &str| match key {
            "SYNTHETIC_SEED_PROFILE" => Some("STRESS".to_string()),
            "SYNTHETIC_SEED_KEY" => Some("env-seed".to_string()),
            _ => None,
        };
        let options = parse(&[
            "harness",
            "synthetic",
            "--profile",
            "COMPACT",
            "--seed-key",
            "flag",
        ])
        .resolve_with(env)
        .expect("flags resolve");
        assert_eq!(options.profile, SyntheticProfile::Compact);
        assert_eq!(options.seed_key, "flag");
    }

    #[test]
    fn unknown_profile_is_refused() {
        let error = parse(&["harness", "synthetic", "--profile", "COMPAKT"])
            .resolve_with(no_env)
            .expect_err("unknown profile");
        assert!(error.to_string().contains("COMPAKT"), "{error}");
    }

    #[test]
    fn invalid_years_and_clock_are_refused_before_the_database() {
        let bad_years = parse(&["harness", "synthetic", "--years-span", "11"])
            .resolve_with(no_env)
            .and_then(|options| options.clone().into_config(test_now()))
            .expect_err("years span must be refused");
        assert!(bad_years.to_string().contains("years span"), "{bad_years}");
        let bad_now = parse(&["harness", "synthetic", "--now", "yesterday"])
            .resolve_with(no_env)
            .expect_err("invalid --now");
        assert!(bad_now.to_string().contains("--now"), "{bad_now}");
    }

    #[test]
    fn dry_run_cannot_reset_the_marker() {
        let error =
            Harness::try_parse_from(["harness", "synthetic", "--dry-run", "--reset-marker"])
                .expect_err("clap refuses the combination");
        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[test]
    fn safety_gate_refuses_an_undeclared_target() {
        let options = parse(&["harness", "synthetic"])
            .resolve_with(no_env)
            .expect("options resolve");
        let error = assert_declared_test_server(&options.safety)
            .expect_err("an undeclared host must be refused");
        assert!(error.to_string().contains("TESTING_SERVER"), "{error}");

        let safe = parse(&["harness", "synthetic"])
            .resolve_with(test_env)
            .expect("safe options");
        assert_declared_test_server(&safe.safety).expect("declared test server passes layers 1-3");
    }

    #[test]
    fn safety_declaration_is_not_a_flag() {
        Harness::try_parse_from(["harness", "synthetic", "--is-test-server", "true"])
            .expect_err("the CLI must not expose the test-server declaration");
    }

    #[test]
    fn now_accepts_rfc3339_and_naive_timestamps() {
        assert_eq!(parse_now("2026-11-28T12:00:00Z"), Some(test_now()));
        assert_eq!(parse_now("2026-11-28T14:00:00+02:00"), Some(test_now()));
        assert_eq!(parse_now("2026-11-28T12:00:00"), Some(test_now()));
        assert_eq!(parse_now("2026-11-28 12:00:00"), Some(test_now()));
        assert_eq!(parse_now("not a date"), None);
    }

    fn test_now() -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("valid test date")
    }

    // -------------------------------------------------------------------------------------
    // Database-gated smoke tests
    // -------------------------------------------------------------------------------------

    fn database_url() -> Option<String> {
        if std::env::var("SYNTHETIC_SEED_DB_TESTS").ok().as_deref() != Some("1") {
            return None;
        }
        std::env::var("SYNTHETIC_SEED_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|value| !value.trim().is_empty())
    }

    fn db_env(key: &str) -> Option<String> {
        match key {
            "TESTING_SERVER" | "FAKE_RAILS_ENABLED" => Some("true".to_string()),
            "DEPLOYMENT_ENV" => Some("test".to_string()),
            "FAKE_RAILS_PUBLIC_BASE_URL" => Some("http://127.0.0.1:8444".to_string()),
            "FAKE_RAILS_ALLOWED_HOSTS" => Some("127.0.0.1".to_string()),
            "FAKE_RAILS_SEEDER_TOKEN" => Some("token".to_string()),
            _ => None,
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn db_gated_dry_run_marker_skip_and_reset() {
        let Some(url) = database_url() else {
            eprintln!(
                "SKIP: synthetic CLI DB test needs SYNTHETIC_SEED_DB_TESTS=1 and DATABASE_URL/SYNTHETIC_SEED_DATABASE_URL"
            );
            return;
        };
        let pool = sqlx::PgPool::connect(&url)
            .await
            .expect("connect to the synthetic CLI test database");
        crate::synthetic_seed::db_tests::ensure_fixture(&pool)
            .await
            .expect("baseline fixture");

        let args = parse(&[
            "harness",
            "synthetic",
            "--profile",
            "COMPACT",
            "--seed-key",
            "cli-smoke-seed",
            "--namespace",
            "clismoke",
            "--now",
            "2026-11-28T12:00:00",
            "--skip-fake-rails-sync",
            "--plaintext",
            "--merchants",
            "2",
            "--attempts",
            "4",
            "--reconciliation-runs",
            "0",
            "--kyb-documents",
            "0",
        ]);
        let mut options = args.resolve_with(db_env).expect("CLI options resolve");

        // Start from a clean marker for this key only (never delete another test's marker).
        crate::synthetic_seed::registry::reset_completed_seed_run(&pool, &options.seed_key)
            .await
            .expect("reset own marker");

        let plan = runner::dry_run(&pool, &options).await.expect("dry run");
        assert!(!plan.skipped);
        assert!(plan.safety_evaluated);
        assert_eq!(plan.volumes.get("merchants"), Some(&2));
        assert_eq!(plan.volumes.get("paymentAttempts"), Some(&4));

        // A completed marker makes the same key a no-op without writing anything.
        let config = options
            .clone()
            .into_config(options.now.expect("fixed clock"))
            .expect("config");
        crate::synthetic_seed::registry::record_completed_seed_run(
            &pool, &config, 12, 34, "0.0000",
        )
        .await
        .expect("record marker");
        let summary = runner::run(&pool, &options)
            .await
            .expect("marker skip is not an error");
        assert!(summary.skipped);
        assert_eq!(summary.attempts, 12);
        assert_eq!(summary.journal_lines, 34);
        assert!(summary
            .skip_reason
            .as_deref()
            .unwrap_or_default()
            .contains("was already seeded successfully"));

        let skipped_plan = runner::dry_run(&pool, &options).await.expect("dry run 2");
        assert!(skipped_plan.skipped);
        assert!(!skipped_plan.safety_evaluated);

        // --reset-marker deletes the marker (dry run reports it without writing).
        let reset =
            crate::synthetic_seed::registry::reset_completed_seed_run(&pool, "cli-smoke-seed")
                .await
                .expect("reset marker");
        assert!(reset);
        let after = runner::dry_run(&pool, &options).await.expect("dry run 3");
        assert!(!after.skipped);

        // The safety gate still refuses a target that is not declared a test server.
        options.safety.testing_server = false;
        let blocked = runner::run(&pool, &options)
            .await
            .expect_err("undeclared target");
        assert!(blocked.to_string().contains("TESTING_SERVER"), "{blocked}");

        pool.close().await;
    }
}
