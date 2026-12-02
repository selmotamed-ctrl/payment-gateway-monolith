//! Command line surface (`clap` 4).
//!
//! Chapter 7 §3 command names (the retired `deploy/deploy.ts` flags were folded in). Commands
//! that need an environment the host cannot provide exit with the precondition code (3).
//!
//! ```text
//! pgctl version
//! pgctl config validate --file pgctl.toml
//! pgctl config import --env-file legacy-deploy.env --out pgctl.toml   # one-off migration
//! pgctl config schema
//! pgctl plan --file pgctl.toml [--json]
//! pgctl provision plan --file pgctl.toml --target postgres [--mode fresh|update]
//! pgctl db switchover|failover --file pgctl.toml --candidate <name> [--execute]
//! pgctl release build|sign|verify
//! pgctl deploy --config pgctl.toml --archive <archive> [--execute]
//! pgctl sandbox sync [--execute]
//! pgctl pki dev
//! pgctl local up|smoke
//! pgctl lab …
//! pgctl stress …
//! ```

#![forbid(unsafe_code)]

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::commands_cutover::CutoverCommand;

/// `pgctl` — declarative deploy engine for the payment gateway.
#[derive(Debug, Parser)]
#[command(
    name = "pgctl",
    version,
    about = "Declarative deploy engine for the payment gateway (Rust/ntex workspace)",
    long_about = None,
    propagate_version = true
)]
pub struct Cli {
    /// Emit machine-readable JSON where the command supports it.
    #[arg(long, global = true)]
    pub json: bool,
    /// Verbose diagnostics on stderr. Secret values are always redacted.
    #[arg(long, global = true)]
    pub verbose: bool,
    /// Default `pgctl.toml` for commands that accept a config.
    #[arg(long, global = true, value_name = "PATH")]
    pub config: Option<PathBuf>,
    /// The command.
    #[command(subcommand)]
    pub command: Command,
}

/// Top-level commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Print the version and the supported configuration schema.
    Version,
    /// Inspect, import and validate `pgctl.toml`.
    Config {
        /// `pgctl config <command>`.
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Print the desired-state plan (no remote changes).
    Plan(PlanArgs),
    /// Plan (and later apply) the storage provisioners (D5).
    Provision {
        /// `pgctl provision <command>`.
        #[command(subcommand)]
        command: ProvisionCommand,
    },
    /// PostgreSQL HA operations against a Patroni cluster (D5-T06).
    Db {
        /// `pgctl db <command>`.
        #[command(subcommand)]
        command: DbCommand,
    },
    /// Pin host keys and inspect SSH targets.
    Hosts {
        /// `pgctl hosts <command>`.
        #[command(subcommand)]
        command: HostsCommand,
    },
    /// Install, start and verify a Rust service unit.
    Service {
        /// `pgctl service <command>`.
        #[command(subcommand)]
        command: ServiceCommand,
    },
    /// Record a release locally and print the switch steps (local systemd handoff only with
    /// `--execute`).
    Deploy(DeployArgs),
    /// Switch back to a previous release from the local state.
    Rollback(RollbackArgs),
    /// Evaluate the post-deploy watch window and the rollback decision.
    Watch(WatchArgs),
    /// Render `route-table.json` from the plan.
    RouteTable(RouteTableArgs),
    /// Render the worker handover document.
    Workers {
        /// `pgctl workers <command>`.
        #[command(subcommand)]
        command: WorkersCommand,
    },
    /// Push a rendered artefact to its hosts (dry-run by default).
    Push(PushArgs),
    /// Render, apply and verify the nftables ruleset (D4-T03).
    Firewall {
        /// `pgctl firewall <command>`.
        #[command(subcommand)]
        command: FirewallCommand,
    },
    /// Build, sign and verify release artefacts.
    Release {
        /// `pgctl release <command>`.
        #[command(subcommand)]
        command: ReleaseCommand,
    },
    /// Issue, renew and inspect certificates.
    Pki {
        /// `pgctl pki <command>`.
        #[command(subcommand)]
        command: PkiCommand,
    },
    /// Manage the secrets store (D4-T04).
    Secrets {
        /// `pgctl secrets <command>`.
        #[command(subcommand)]
        command: SecretsCommand,
    },
    /// Local development stack.
    Local {
        /// `pgctl local <command>`.
        #[command(subcommand)]
        command: LocalCommand,
    },
    /// Lab harness (test-matrix port).
    Lab {
        /// `pgctl lab <command>`.
        #[command(subcommand)]
        command: LabCommand,
    },
    /// Historical TypeScript→Rust cutover. `apply`/`rollback` are retired and refused; `plan`,
    /// `preflight` and `status` remain read-only.
    Cutover {
        /// `pgctl cutover <command>`.
        #[command(subcommand)]
        command: CutoverCommand,
    },
    /// Deploy stress scenarios.
    Stress {
        /// `pgctl stress <command>`.
        #[command(subcommand)]
        command: StressCommand,
    },
    /// Sandbox environment operations (`E-F19`).
    Sandbox {
        /// `pgctl sandbox <command>`.
        #[command(subcommand)]
        command: SandboxCommand,
    },
    /// Operational maintenance commands.
    Ops {
        /// `pgctl ops <command>`.
        #[command(subcommand)]
        command: OpsCommand,
    },
}

/// `pgctl config …`.
#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Validate a document and print every finding (`check` is an alias).
    #[command(alias = "check")]
    Validate(ValidateArgs),
    /// Convert a legacy `deploy.env` file into `pgctl.toml`.
    Import(ImportArgs),
    /// Print the JSON Schema.
    Schema,
}

/// `pgctl config validate`.
#[derive(Debug, Args)]
pub struct ValidateArgs {
    /// Path to `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub file: PathBuf,
}

/// `pgctl config import`.
#[derive(Debug, Args)]
pub struct ImportArgs {
    /// Path to the legacy `deploy.env`.
    #[arg(long, value_name = "PATH")]
    pub env_file: PathBuf,
    /// Where to write the generated `pgctl.toml` (mode 0600).
    #[arg(long, value_name = "PATH")]
    pub out: PathBuf,
    /// Write the extracted secret values to this file (mode 0600) instead of only naming them.
    ///
    /// Opt-in: without it no secret value is ever written. Move the file into the encrypted
    /// store (`secrets.age`) and delete it afterwards.
    #[arg(long, value_name = "PATH")]
    pub secrets_out: Option<PathBuf>,
}

/// `pgctl plan`.
#[derive(Debug, Args)]
pub struct PlanArgs {
    /// Path to `pgctl.toml`; defaults to the global `--config`.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
}

/// `pgctl provision …`.
#[derive(Debug, Subcommand)]
pub enum ProvisionCommand {
    /// Print the provision plan as JSON (no remote changes).
    Plan(ProvisionPlanArgs),
    /// Apply a provision plan (D5 executor; aliases `plan --execute`).
    Apply(ProvisionApplyArgs),
}

/// `pgctl provision plan`.
#[derive(Debug, Args)]
pub struct ProvisionPlanArgs {
    /// Path to `pgctl.toml` (may contain `[storage.*]`); defaults to the global `--config`.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Target: postgres, pgbouncer, redis, audit-log, clamav, object-storage, minio,
    /// backup-daemon, nginx, observability, or all (plan-only).
    #[arg(long, value_name = "TARGET")]
    pub target: String,
    /// fresh (install/clone) or update (converge); defaults to update.
    #[arg(long, value_name = "MODE", default_value = "update")]
    pub mode: String,
    /// Converge the hosts instead of only printing the plan (D5 executor).
    #[arg(long)]
    pub execute: bool,
    /// Write the JSON plan to this path as well.
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
    /// Connection and secret-store settings for `--execute`.
    #[command(flatten)]
    pub exec: ProvisionExecArgs,
}

/// `pgctl provision apply`.
#[derive(Debug, Args)]
pub struct ProvisionApplyArgs {
    /// Path to `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Target: postgres, pgbouncer, redis, audit-log, clamav, object-storage, minio,
    /// backup-daemon, nginx or observability.
    #[arg(long, value_name = "TARGET")]
    pub target: String,
    /// fresh or update.
    #[arg(long, value_name = "MODE", default_value = "update")]
    pub mode: String,
    /// Write the JSON plan to this path as well.
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
    /// Connection and secret-store settings.
    #[command(flatten)]
    pub exec: ProvisionExecArgs,
}

/// Connection settings shared by `provision plan --execute` and `provision apply`.
#[derive(Debug, Clone, Args)]
pub struct ProvisionExecArgs {
    /// Secrets store (`NAME=value`, mode 0600); every `secret:<name>` in the plan resolves here.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Pinned host keys file (`pgctl hosts enrol` writes it).
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Directory for the per-host lock files.
    #[arg(long, value_name = "PATH")]
    pub state_dir: Option<PathBuf>,
    /// Environment variable holding the sudo password (never an argv value).
    #[arg(long, value_name = "ENV", default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
    /// Per-step timeout in seconds.
    #[arg(long, value_name = "SECONDS", default_value_t = 900)]
    pub timeout_seconds: u64,
}

/// `pgctl db …` (D5-T06).
#[derive(Debug, Subcommand)]
pub enum DbCommand {
    /// Switch the Patroni leader to another member (dry-run by default).
    Switchover(DbActionArgs),
    /// Fail the Patroni leader over to another member (dry-run by default).
    Failover(DbActionArgs),
}

/// `pgctl db switchover|failover`.
#[derive(Debug, Args)]
pub struct DbActionArgs {
    /// Path to `pgctl.toml` (may contain `[storage.*]`); defaults to the global `--config`.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Patroni member to promote (`hosts[].name`).
    #[arg(long)]
    pub candidate: String,
    /// Actually run `patronictl` over SSH (default: print the command).
    #[arg(long)]
    pub execute: bool,
    /// `patroni.yml` path on the database nodes (default: `storage.patroni.patroni_config_dir`).
    #[arg(long, value_name = "PATH")]
    pub config_path: Option<String>,
    /// Known-hosts file.
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Runtime directory for the per-host lock.
    #[arg(long, value_name = "PATH")]
    pub state_dir: Option<PathBuf>,
    /// Environment variable holding the sudo password (never argv).
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
}

/// `pgctl firewall …` (D4-T03).
#[derive(Debug, Subcommand)]
pub enum FirewallCommand {
    /// Render the ruleset for every host (no remote changes).
    Plan(FirewallPlanArgs),
    /// Load the ruleset with a 60 s auto-revert guard (dry-run by default).
    Apply(FirewallApplyArgs),
    /// Compare the live table with the rendered ruleset.
    Verify(FirewallVerifyArgs),
}

/// `pgctl firewall plan`.
#[derive(Debug, Args)]
pub struct FirewallPlanArgs {
    /// Configuration (or the global `--config`).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Write every host's ruleset to this file.
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
}

/// `pgctl firewall apply`.
#[derive(Debug, Args)]
pub struct FirewallApplyArgs {
    /// Configuration (or the global `--config`).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Actually load the ruleset (default: print the plan).
    #[arg(long)]
    pub execute: bool,
    /// SSH and sudo settings.
    #[command(flatten)]
    pub exec: ProvisionExecArgs,
}

/// `pgctl firewall verify`.
#[derive(Debug, Args)]
pub struct FirewallVerifyArgs {
    /// Configuration (or the global `--config`).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// SSH settings.
    #[command(flatten)]
    pub exec: ProvisionExecArgs,
}

/// `pgctl release …`.
#[derive(Debug, Subcommand)]
pub enum ReleaseCommand {
    /// Build `bin/`, rendered configuration, manifest, SBOM and the tar.zst archive.
    #[command(disable_version_flag = true)]
    Build(ReleaseBuildArgs),
    /// Sign an archive with minisign (`<archive>.minisig`).
    Sign(ReleaseSignArgs),
    /// Verify an archive signature with minisign.
    Verify(ReleaseVerifyArgs),
}

/// `pgctl release build`.
#[derive(Debug, Args)]
pub struct ReleaseBuildArgs {
    /// Output directory (archive, manifest and checksum).
    #[arg(long, value_name = "PATH")]
    pub out: PathBuf,
    /// Directory holding the compiled binaries.
    #[arg(long, value_name = "PATH")]
    pub bin_dir: Option<PathBuf>,
    /// Release version (default: crate version).
    #[arg(long)]
    pub version: Option<String>,
    /// Git commit (default: `GIT_COMMIT` or `git rev-parse --short HEAD`).
    #[arg(long)]
    pub commit: Option<String>,
    /// Target triple (default: `TARGET` or arch-os).
    #[arg(long)]
    pub target: Option<String>,
    /// Fixed build timestamp (default: `SOURCE_DATE_EPOCH` or now).
    #[arg(long)]
    pub epoch: Option<u64>,
    /// Worker owner rendered into `workers.json` (`ts` or `rs`).
    #[arg(long)]
    pub workers: Option<String>,
    /// Configuration rendered into the archive (defaults to the global `--config`).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
}

/// `pgctl release sign`.
#[derive(Debug, Args)]
pub struct ReleaseSignArgs {
    /// Archive to sign.
    #[arg(long, value_name = "PATH")]
    pub file: PathBuf,
    /// Secret key (`~/.minisign/minisign.key` by default). Password comes from `MINISIGN_PASSWORD`.
    #[arg(long, value_name = "PATH")]
    pub key: Option<PathBuf>,
    /// Trusted comment (default: `pgctl release <file name>`).
    #[arg(long)]
    pub trusted_comment: Option<String>,
}

/// `pgctl release verify`.
#[derive(Debug, Args)]
pub struct ReleaseVerifyArgs {
    /// Archive to verify.
    #[arg(long, value_name = "PATH")]
    pub file: PathBuf,
    /// Public key (`~/.minisign/minisign.pub` by default).
    #[arg(long, value_name = "PATH")]
    pub public_key: Option<PathBuf>,
}

/// `pgctl hosts …`.
#[derive(Debug, Subcommand)]
pub enum HostsCommand {
    /// Connect, show the server key fingerprint and pin it after confirmation.
    Enrol(EnrolArgs),
}

/// `pgctl hosts enrol`.
#[derive(Debug, Args)]
pub struct EnrolArgs {
    /// Configuration.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Host name from `hosts[]`.
    #[arg(long)]
    pub host: String,
    /// Expected SHA-256 fingerprint; must match the server key.
    #[arg(long)]
    pub fingerprint: Option<String>,
    /// Pin without a fingerprint after the operator compared it out of band.
    #[arg(long)]
    pub yes: bool,
    /// Known-hosts file (default: `~/.config/pgctl/known_hosts`).
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
}

/// `pgctl service …`.
#[derive(Debug, Subcommand)]
pub enum ServiceCommand {
    /// Install, enable and verify a Rust service unit on its host.
    Install(ServiceInstallArgs),
}

/// `pgctl service install`.
#[derive(Debug, Args)]
pub struct ServiceInstallArgs {
    /// Configuration.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Planned service name (`pg-object-storage-daemon`).
    pub name: String,
    /// Actually connect and apply (default: print the steps).
    #[arg(long)]
    pub execute: bool,
    /// Known-hosts file.
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Runtime directory for the per-host lock.
    #[arg(long, value_name = "PATH")]
    pub state_dir: Option<PathBuf>,
    /// Environment variable holding the sudo password (never argv).
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
    /// Secrets store used for the `LoadCredential` files (default: `$PGCTL_SECRETS_FILE`).
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
}

/// `pgctl deploy`.
#[derive(Debug, Args)]
pub struct DeployArgs {
    /// Release archive.
    #[arg(long, value_name = "PATH")]
    pub archive: PathBuf,
    /// Manifest (default: `manifest.json` next to the archive).
    #[arg(long, value_name = "PATH")]
    pub manifest: Option<PathBuf>,
    /// State file (default: XDG state directory).
    #[arg(long, value_name = "PATH")]
    pub state: Option<PathBuf>,
    /// Print the steps without recording the release.
    #[arg(long)]
    pub dry_run: bool,
    /// Execute local systemd unit installation/reload on this host (or `PGCTL_DEPLOY_EXECUTE=1`).
    #[arg(long)]
    pub execute: bool,
    /// `pgctl.toml` describing the desired services when no `deploy-plan.json` sits next to the
    /// manifest. The global `pgctl --config <PATH>` (also accepted after `deploy`, e.g.
    /// `pgctl deploy --config pgctl.toml --archive ...`) is the fallback.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
}

/// `pgctl rollback`.
#[derive(Debug, Args)]
pub struct RollbackArgs {
    /// Release version or `version-commit` (default: previous release).
    #[arg(long)]
    pub to: Option<String>,
    /// State file.
    #[arg(long, value_name = "PATH")]
    pub state: Option<PathBuf>,
    /// Print the steps without changing the state.
    #[arg(long)]
    pub dry_run: bool,
    /// Current database schema version, checked against the target manifest.
    #[arg(long)]
    pub current_schema: Option<u32>,
}

/// `pgctl watch`.
#[derive(Debug, Args)]
pub struct WatchArgs {
    /// Configuration with `[deployment.watch]`.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// JSON array of samples (`at_unix`, `requests`, `errors`, `p95_ms`, `worker_errors`).
    #[arg(long, value_name = "PATH")]
    pub samples: PathBuf,
    /// Evaluation instant (Unix seconds); defaults to the newest sample.
    #[arg(long)]
    pub now: Option<u64>,
}

/// `pgctl route-table`.
#[derive(Debug, Args)]
pub struct RouteTableArgs {
    /// Configuration.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Directory for `route-table.json` (default: current directory).
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
}

/// `pgctl workers …`.
#[derive(Debug, Subcommand)]
pub enum WorkersCommand {
    /// Hand the listed workers (default: all) to one implementation.
    Handover(WorkersHandoverArgs),
}

/// `pgctl workers handover`.
#[derive(Debug, Args)]
pub struct WorkersHandoverArgs {
    /// Configuration.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Target implementation (`ts` or `rs`).
    #[arg(long)]
    pub to: String,
    /// Restrict the handover to these worker names (repeatable).
    #[arg(long = "worker")]
    pub workers: Vec<String>,
    /// Directory for `workers.json` (default: current directory).
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
}

/// `pgctl push`.
#[derive(Debug, Args)]
pub struct PushArgs {
    /// Configuration.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Artefact: `route-table` or `workers`.
    #[arg(long)]
    pub artifact: String,
    /// Directory holding the rendered artefact (default: current directory).
    #[arg(long, value_name = "PATH")]
    pub source_dir: Option<PathBuf>,
    /// Actually connect and apply (default: print the steps).
    #[arg(long)]
    pub execute: bool,
    /// Known-hosts file.
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Runtime directory for the per-host lock.
    #[arg(long, value_name = "PATH")]
    pub state_dir: Option<PathBuf>,
    /// Environment variable holding the sudo password (never argv).
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
}

/// `pgctl pki …`.
#[derive(Debug, Subcommand)]
pub enum PkiCommand {
    /// Create the root CA and the per-environment intermediate CA.
    Init(PkiInitArgs),
    /// Issue leaves for the configured topology, or one custom leaf.
    Issue(PkiIssueArgs),
    /// Re-issue leaves inside the renewal window, keeping the same CA.
    Renew(PkiRenewArgs),
    /// Revoke a certificate and regenerate the signed CRL.
    Revoke(PkiRevokeArgs),
    /// Print the certificate inventory (serial, fingerprint, expiry, roles).
    Inventory(PkiInventoryArgs),
    /// Check the chain, expiry, SANs, revocation and file modes; exit 1 with precise problems.
    Verify(PkiVerifyArgs),
    /// Create a complete local development PKI (repo checkout only).
    Dev(PkiDevArgs),
    /// Print the storage TLS plan section for PostgreSQL, PgBouncer and Redis.
    Storage(PkiStorageArgs),
}

/// `pgctl pki init`.
#[derive(Debug, Args)]
pub struct PkiInitArgs {
    /// PKI directory (default: `[tls].pki_dir` from the global `--config`, else `/etc/pg/pki`).
    #[arg(long, value_name = "PATH")]
    pub dir: Option<PathBuf>,
    /// Root CA lifetime in days.
    #[arg(long, default_value_t = 3650)]
    pub root_days: u16,
    /// Intermediate CA lifetime in days.
    #[arg(long, default_value_t = 1095)]
    pub intermediate_days: u16,
    /// Replace the CA and re-issue every non-revoked leaf (invalidates the old chain).
    #[arg(long)]
    pub rotate: bool,
    /// Evaluate as if the clock were this Unix instant.
    #[arg(long)]
    pub now: Option<i64>,
}

/// `pgctl pki issue`.
#[derive(Debug, Args)]
pub struct PkiIssueArgs {
    /// PKI directory (default: `[tls].pki_dir` from `--file`/`--config`).
    #[arg(long, value_name = "PATH")]
    pub dir: Option<PathBuf>,
    /// `pgctl.toml` (the whole topology catalogue).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Issue only this catalogue entry (or name the custom leaf).
    #[arg(long)]
    pub name: Option<String>,
    /// Common name for a custom leaf.
    #[arg(long)]
    pub cn: Option<String>,
    /// DNS SAN for a custom leaf (repeatable).
    #[arg(long = "dns", value_name = "NAME")]
    pub dns: Vec<String>,
    /// IP SAN for a custom leaf (repeatable).
    #[arg(long = "ip", value_name = "ADDR")]
    pub ip: Vec<String>,
    /// `server`, `client` or `server-client`.
    #[arg(long)]
    pub kind: Option<String>,
    /// Lifetime in days (default: `[tls].leaf_days`, else 90).
    #[arg(long)]
    pub days: Option<u16>,
    /// Re-issue even when the existing certificate is outside the renewal window.
    #[arg(long)]
    pub force: bool,
}

/// `pgctl pki renew`.
#[derive(Debug, Args)]
pub struct PkiRenewArgs {
    /// PKI directory.
    #[arg(long, value_name = "PATH")]
    pub dir: Option<PathBuf>,
    /// Renewal window in days (default: `[tls].renew_within_days`, else 30; 0 disables).
    #[arg(long)]
    pub within_days: Option<u16>,
    /// Evaluate as if the clock were this Unix instant (tests and reproducible checks).
    #[arg(long)]
    pub now: Option<i64>,
}

/// `pgctl pki revoke`.
#[derive(Debug, Args)]
pub struct PkiRevokeArgs {
    /// PKI directory.
    #[arg(long, value_name = "PATH")]
    pub dir: Option<PathBuf>,
    /// File stem of the certificate to revoke.
    #[arg(long)]
    pub name: Option<String>,
    /// Hex serial of the certificate to revoke (colons allowed).
    #[arg(long)]
    pub serial: Option<String>,
    /// Reason code (unspecified, key-compromise, ca-compromise, affiliation-changed, superseded,
    /// cessation-of-operation, certificate-hold, privilege-withdrawn, aa-compromise).
    #[arg(long, default_value = "unspecified")]
    pub reason: String,
    /// Evaluate as if the clock were this Unix instant.
    #[arg(long)]
    pub now: Option<i64>,
}

/// `pgctl pki inventory`.
#[derive(Debug, Args)]
pub struct PkiInventoryArgs {
    /// PKI directory.
    #[arg(long, value_name = "PATH")]
    pub dir: Option<PathBuf>,
    /// Also rewrite `inventory.json` (the file is always deterministic).
    #[arg(long)]
    pub write: bool,
}

/// `pgctl pki verify`.
#[derive(Debug, Args)]
pub struct PkiVerifyArgs {
    /// PKI directory.
    #[arg(long, value_name = "PATH")]
    pub dir: Option<PathBuf>,
    /// `pgctl.toml`: verify every certificate the topology requires (CN/SAN drift fails).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Renewal window in days (default: `[tls].renew_within_days`, else 30).
    #[arg(long)]
    pub within_days: Option<u16>,
    /// Evaluate as if the clock were this Unix instant.
    #[arg(long)]
    pub now: Option<i64>,
}

/// `pgctl pki dev`.
#[derive(Debug, Args)]
pub struct PkiDevArgs {
    /// Output directory (default: `<repo>/.local/certs`).
    #[arg(long, value_name = "PATH")]
    pub dir: Option<PathBuf>,
    /// Leaf lifetime in days (default 825, matching `generate-mtls-certs`).
    #[arg(long)]
    pub days: Option<u16>,
    /// Replace the dev CA and re-issue every leaf.
    #[arg(long)]
    pub rotate: bool,
    /// Re-issue leaves even when they are still valid.
    #[arg(long)]
    pub force: bool,
    /// Evaluate as if the clock were this Unix instant.
    #[arg(long)]
    pub now: Option<i64>,
}

/// `pgctl pki storage`.
#[derive(Debug, Args)]
pub struct PkiStorageArgs {
    /// Override the PKI directory used in the printed paths.
    #[arg(long, value_name = "PATH")]
    pub dir: Option<PathBuf>,
    /// `pgctl.toml` (or the global `--config`).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
}

/// `pgctl local …`.
#[derive(Debug, Subcommand)]
pub enum LocalCommand {
    /// Start and supervise the planned local Rust services.
    Up {
        /// Profile (`core`, `merchant-demo`, `full`).
        #[arg(long, value_name = "PROFILE")]
        profile: Option<String>,
    },
    /// Probe every loopback service listener and exit non-zero when one is down.
    Smoke {
        /// `pgctl.toml` (or the global `--config`).
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
        /// Per-listener connect timeout in milliseconds.
        #[arg(long, value_name = "MS", default_value_t = 1500)]
        timeout_ms: u64,
    },
    /// Print the loopback listener table without failing.
    Status {
        /// `pgctl.toml` (or the global `--config`).
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
        /// Per-listener connect timeout in milliseconds.
        #[arg(long, value_name = "MS", default_value_t = 1500)]
        timeout_ms: u64,
    },
    /// Stop all locally supervised Rust services recorded under `.local/pgctl/run.json`.
    Down,
}

/// `pgctl secrets …` (D4-T04).
#[derive(Debug, Subcommand)]
pub enum SecretsCommand {
    /// Create an empty 0600 store (or keep the existing one).
    Init(SecretsInitArgs),
    /// Encrypt the plaintext staging file (or re-encrypt to the current recipients).
    Encrypt(SecretsStoreArgs),
    /// Decrypt to fingerprints, or write 0600 plaintext with `--store <PATH>`.
    Decrypt(SecretsStoreArgs),
    /// List names and fingerprints; never values.
    List(SecretsStoreArgs),
    /// Store a value read from stdin (never argv).
    Set(SecretsSetArgs),
    /// Print a fingerprint, or the value with `--reveal`.
    Get(SecretsGetArgs),
    /// Generate and store a new value.
    Rotate(SecretsRotateArgs),
    /// Validate permissions and report weak values.
    Check(SecretsStoreArgs),
    /// Verify the encrypted store, modes, recipients and plaintext drift.
    Status(SecretsStoreArgs),
    /// Alias of `status`.
    Verify(SecretsStoreArgs),
}

/// A command that only needs the store path.
#[derive(Debug, Args)]
pub struct SecretsStoreArgs {
    /// Store file (default: `$PGCTL_SECRETS_FILE` or `~/.config/pgctl/secrets.env`).
    #[arg(long, value_name = "PATH")]
    pub store: Option<PathBuf>,
}

/// `pgctl secrets init`.
#[derive(Debug, Args)]
pub struct SecretsInitArgs {
    /// Store file (default: `$PGCTL_SECRETS_FILE` or `~/.config/pgctl/secrets.env`).
    #[arg(long, value_name = "PATH")]
    pub store: Option<PathBuf>,
    /// Replace an existing store (destroys its values).
    #[arg(long)]
    pub force: bool,
}

/// `pgctl secrets set`.
#[derive(Debug, Args)]
pub struct SecretsSetArgs {
    /// Store file.
    #[arg(long, value_name = "PATH")]
    pub store: Option<PathBuf>,
    /// Secret name (`DB_PASSWORD`).
    #[arg(value_name = "NAME")]
    pub name: String,
}

/// `pgctl secrets get`.
#[derive(Debug, Args)]
pub struct SecretsGetArgs {
    /// Store file.
    #[arg(long, value_name = "PATH")]
    pub store: Option<PathBuf>,
    /// Secret name.
    #[arg(value_name = "NAME")]
    pub name: String,
    /// Print the value itself (explicit opt-in; it may end up in a shell history).
    #[arg(long)]
    pub reveal: bool,
}

/// `pgctl secrets rotate`.
#[derive(Debug, Args)]
pub struct SecretsRotateArgs {
    /// Store file.
    #[arg(long, value_name = "PATH")]
    pub store: Option<PathBuf>,
    /// Secret name.
    #[arg(value_name = "NAME")]
    pub name: String,
}

/// `pgctl lab …`.
#[derive(Debug, Subcommand)]
pub enum LabCommand {
    /// Validate a lab description.
    Validate,
    /// Print the lab plan.
    Plan,
    /// Bootstrap the lab hosts.
    Bootstrap,
    /// Run the gates.
    Run,
    /// Tear the lab down.
    Teardown,
}

/// `pgctl stress …`.
#[derive(Debug, Subcommand)]
pub enum StressCommand {
    /// Run one scenario.
    Run {
        /// Scenario name.
        #[arg(long, value_name = "NAME")]
        scenario: String,
        /// Allow the destructive scenarios (fresh database/restore).
        #[arg(long)]
        destructive: bool,
        /// `deploy.env`-style document (default: `<repo>/stress.env`).
        #[arg(long, value_name = "PATH")]
        env: Option<PathBuf>,
        /// Output directory for the redacted report.
        #[arg(long, value_name = "PATH")]
        out: Option<PathBuf>,
        /// Load/intensity multiplier for the scenario.
        #[arg(long, default_value_t = 1.0)]
        intensity: f64,
        /// Multiplier applied to every scenario budget.
        #[arg(long, default_value_t = 1.0)]
        budget_factor: f64,
        /// Deterministic PRNG seed (default: random).
        #[arg(long)]
        seed: Option<u64>,
        /// Pinned host keys file.
        #[arg(long, value_name = "PATH")]
        known_hosts: Option<PathBuf>,
        /// Environment variable holding the sudo password (never an argv value).
        #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
        sudo_password_env: String,
    },
    /// List the scenarios.
    List,
}

/// `pgctl sandbox …`.
#[derive(Debug, Subcommand)]
pub enum SandboxCommand {
    /// Upsert reference data from LIVE into SANDBOX. The default is a dry-run plan; `--execute`
    /// copies the allowlisted tables with `INSERT … ON CONFLICT DO UPDATE` (never `TRUNCATE`),
    /// writes a `sandbox_sync_audits` row and bumps `system_execution_plane.live_sync_revision`.
    /// The command refuses PII/ledger tables and a target that is not stamped `SANDBOX`.
    Sync {
        /// Optional comma-separated list of tables to include (defaults to full safe catalog).
        #[arg(long, value_delimiter = ',')]
        tables: Vec<String>,
        /// Execute the sync instead of dry-run planning.
        #[arg(long)]
        execute: bool,
        /// Source LIVE PostgreSQL URL (defaults to LIVE_DATABASE_URL or DATABASE_URL when
        /// `--execute` is set; required for a real sync).
        #[arg(long, value_name = "URL")]
        live_url: Option<String>,
        /// Target SANDBOX PostgreSQL URL (defaults to SANDBOX_DATABASE_URL when `--execute` is
        /// set; required for a real sync).
        #[arg(long, value_name = "URL")]
        sandbox_url: Option<String>,
    },
}

/// `pgctl ops …`.
#[derive(Debug, Subcommand)]
pub enum OpsCommand {
    /// Rewrap stored Vault ciphertext to the active key versions (batched `VaultV2::rewrap_batch`).
    #[command(name = "vault-rewrap")]
    VaultRewrap(VaultRewrapArgs),
}

/// `pgctl ops vault-rewrap`.
#[derive(Debug, Args)]
pub struct VaultRewrapArgs {
    /// Actually rewrite rows (default: print the plan and the exact call to run).
    #[arg(long)]
    pub execute: bool,
    /// Batch size for the rewrap loop (default 500).
    #[arg(long, default_value_t = 500)]
    pub batch_size: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_command_tree_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn documented_commands_parse() {
        let cases: &[&[&str]] = &[
            &["pgctl", "version"],
            &["pgctl", "config", "validate", "--file", "pgctl.toml"],
            &[
                "pgctl",
                "config",
                "import",
                "--env-file",
                "deploy.env",
                "--out",
                "pgctl.toml",
            ],
            &["pgctl", "config", "schema"],
            &["pgctl", "plan", "--file", "pgctl.toml", "--json"],
            &["pgctl", "--config", "pgctl.toml", "plan"],
            &[
                "pgctl",
                "release",
                "build",
                "--out",
                "/tmp/release",
                "--bin-dir",
                "target/release",
                "--version",
                "1.2.3",
                "--commit",
                "abc1234",
                "--epoch",
                "0",
            ],
            &["pgctl", "release", "sign", "--file", "release.tar.zst"],
            &["pgctl", "release", "verify", "--file", "release.tar.zst"],
            &[
                "pgctl",
                "hosts",
                "enrol",
                "--file",
                "pgctl.toml",
                "--host",
                "core-1",
                "--yes",
            ],
            &[
                "pgctl",
                "service",
                "install",
                "--file",
                "pgctl.toml",
                "pg-object-storage-daemon",
                "--execute",
            ],
            &[
                "pgctl",
                "deploy",
                "--archive",
                "pg-release-1-abc.tar.zst",
                "--dry-run",
            ],
            &["pgctl", "rollback", "--to", "1-abc", "--dry-run"],
            &[
                "pgctl",
                "watch",
                "--file",
                "pgctl.toml",
                "--samples",
                "samples.json",
            ],
            &[
                "pgctl",
                "route-table",
                "--file",
                "pgctl.toml",
                "--out",
                "/tmp",
            ],
            &[
                "pgctl",
                "workers",
                "handover",
                "--file",
                "pgctl.toml",
                "--to",
                "rs",
            ],
            &[
                "pgctl",
                "push",
                "--file",
                "pgctl.toml",
                "--artifact",
                "route-table",
            ],
            &["pgctl", "pki", "init", "--dir", "/tmp/pki"],
            &["pgctl", "pki", "init", "--dir", "/tmp/pki", "--rotate"],
            &["pgctl", "pki", "issue", "--file", "pgctl.toml"],
            &[
                "pgctl",
                "pki",
                "issue",
                "--name",
                "core-back",
                "--cn",
                "core-back.internal",
                "--dns",
                "core-back.internal",
                "--ip",
                "127.0.0.1",
                "--kind",
                "server",
                "--days",
                "90",
                "--force",
            ],
            &[
                "pgctl",
                "pki",
                "renew",
                "--dir",
                "/tmp/pki",
                "--within-days",
                "30",
                "--now",
                "1800000000",
            ],
            &[
                "pgctl",
                "pki",
                "revoke",
                "--name",
                "admin-back-client",
                "--reason",
                "key-compromise",
            ],
            &["pgctl", "pki", "inventory", "--dir", "/tmp/pki", "--json"],
            &["pgctl", "pki", "verify", "--file", "pgctl.toml"],
            &["pgctl", "pki", "dev", "--dir", "/tmp/pki"],
            &["pgctl", "pki", "storage", "--file", "pgctl.toml"],
            &[
                "pgctl",
                "db",
                "switchover",
                "--file",
                "pgctl.toml",
                "--candidate",
                "db-2",
            ],
            &[
                "pgctl",
                "db",
                "failover",
                "--file",
                "pgctl.toml",
                "--candidate",
                "db-3",
                "--execute",
            ],
            &["pgctl", "local", "up", "--profile", "merchant-demo"],
            &["pgctl", "local", "smoke"],
            &["pgctl", "lab", "run"],
            &["pgctl", "stress", "run", "--scenario", "noop-redeploy"],
            &["pgctl", "stress", "list"],
            &["pgctl", "sandbox", "sync"],
            &[
                "pgctl",
                "sandbox",
                "sync",
                "--tables",
                "currencies,feature_flags",
                "--execute",
            ],
            &["pgctl", "ops", "vault-rewrap"],
            &[
                "pgctl",
                "ops",
                "vault-rewrap",
                "--execute",
                "--batch-size",
                "100",
            ],
        ];
        for args in cases {
            Cli::try_parse_from(*args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
        }
    }

    #[test]
    fn a_missing_subcommand_is_a_usage_error() {
        let error = Cli::try_parse_from(["pgctl"]).expect_err("no subcommand");
        assert_eq!(error.exit_code(), 2);
    }
}
