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

use clap::{Args, Parser, Subcommand, ValueEnum};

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
    /// Source `.env` file compiled in-memory as single source of truth (v3).
    #[arg(long, global = true, value_name = "PATH", env = "PGCTL_ENV_FILE")]
    pub env: Option<PathBuf>,
    /// The command.
    #[command(subcommand)]
    pub command: Command,
}

/// Top-level commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Print the version and the supported configuration schema.
    Version,
    /// Inspect, import and validate `pgctl.toml` or `.env`.
    Config {
        /// `pgctl config <command>`.
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Generate starter `.env` deployment templates (`single-server`, `staging`, `production-ha`).
    Env {
        /// `pgctl env <command>`.
        #[command(subcommand)]
        command: EnvCommand,
    },
    /// Print the desired-state plan (no remote changes).
    Plan(PlanArgs),
    /// Probe hosts (SSH, hardware, disk, ports, secrets) and report preflight readiness.
    Preflight(PreflightArgs),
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
    /// Build a release (local by default), copy it to the remote host and restart the stack, or
    /// deploy a pre-built archive with the local systemd handoff.
    Deploy(DeployArgs),
    /// Switch back to a previous release (state-only by default, or remote hosts with `--execute`).
    Rollback(RollbackArgs),
    /// Evaluate the post-deploy watch window (sample file or live `--live` metrics polling).
    Watch(WatchArgs),
    /// Verify service health, mTLS/TLS endpoints, DB connectivity, and metrics across all hosts.
    Verify(VerifyArgs),
    /// One-command end-to-end deployment orchestrator (`.env` -> live fleet).
    Up(UpArgs),
    /// Inspect fleet service states, current releases, and reachability across hosts.
    Status(StatusArgs),
    /// Fetch systemd journal logs for a planned service over SSH.
    Logs(LogsArgs),
    /// Teardown services and managed state in non-production environments.
    Destroy(DestroyArgs),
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
    /// Control-host deployment state backup, Google Drive mirror & disaster-recovery CLI.
    State {
        /// `pgctl state <command>`.
        #[command(subcommand)]
        command: StateCommand,
    },
}

/// `pgctl env …`.
#[derive(Debug, Subcommand)]
pub enum EnvCommand {
    /// Write a commented `.env` starter template (`single-server`, `staging`, `production-ha`).
    Init(EnvInitArgs),
}

/// `pgctl env init`.
#[derive(Debug, Args)]
pub struct EnvInitArgs {
    /// Preset: single-server, staging, or production-ha.
    #[arg(long, default_value = "single-server")]
    pub preset: String,
    /// Output `.env` path.
    #[arg(long, value_name = "PATH", default_value = "deploy.env")]
    pub out: PathBuf,
    /// Overwrite an existing file.
    #[arg(long)]
    pub force: bool,
}

/// `pgctl config …`.
#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Validate a document (`pgctl.toml` or `--env <PATH>`) and print every finding (`check` is an alias).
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
    /// Path to `pgctl.toml` (optional when global `--env` or `--config` is passed).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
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
    /// Probe SSH hosts to resolve live `auto` mode and hardware resource budgets.
    #[arg(long)]
    pub probe: bool,
    /// Secrets store (`NAME=value`, mode 0600) used when probing with sudo password.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Known-hosts file used with `--probe`.
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Environment variable holding the sudo password used with `--probe`.
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
}

/// `pgctl preflight`.
#[derive(Debug, Args)]
pub struct PreflightArgs {
    /// Configuration (`pgctl.toml` or `.env`); defaults to global `--env`/`--config`.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Skip live SSH host telemetry probing (validate config and secrets offline only).
    #[arg(long)]
    pub offline: bool,
    /// Terminate non-pgctl processes occupying planned ports (refused in production).
    #[arg(long)]
    pub stop_unmanaged: bool,
    /// Secrets store (`NAME=value`, mode 0600) when using `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Known-hosts file.
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Environment variable holding the sudo password.
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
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
    /// Restrict execution to comma-separated host IDs.
    #[arg(long, value_delimiter = ',', value_name = "NODES")]
    pub nodes: Vec<String>,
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
    /// Replace or remove a pinned SSH host key (for reinstalled hosts).
    Reset(ResetHostKeyArgs),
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

/// `pgctl hosts reset`.
#[derive(Debug, Args)]
pub struct ResetHostKeyArgs {
    /// Configuration (`pgctl.toml` or `.env`); defaults to global `--env`/`--config`.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Host name from `hosts[]`.
    #[arg(long)]
    pub host: String,
    /// Confirmed SHA-256 fingerprint (must match the server key, or the pinned key with `--remove-only`).
    #[arg(long)]
    pub fingerprint: Option<String>,
    /// Confirm replacing or removing the pinned key after verifying out of band.
    #[arg(long)]
    pub yes: bool,
    /// Remove the pinned entry without contacting the host or pinning a new key.
    #[arg(long)]
    pub remove_only: bool,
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

/// Where a release comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DeployStrategy {
    /// Build on this machine (default), copy the binaries/portals to the remote host, then restart
    /// the local stack unit. The deployment host does not need a Rust toolchain.
    #[value(name = "local-build")]
    LocalBuild,
    /// Copy the source tree to the remote host and run the release build there. The host needs the
    /// Rust toolchain (and Bun for `--with-portals`/`--with-uat`).
    #[value(name = "remote-build")]
    RemoteBuild,
    /// Deploy a pre-built release archive with the local systemd handoff (`--archive`).
    #[value(name = "archive")]
    Archive,
}

/// `pgctl deploy`.
#[derive(Debug, Args)]
pub struct DeployArgs {
    /// Deployment strategy (default `local-build`). Passing `--archive` selects `archive`.
    #[arg(long, value_enum, default_value = "local-build")]
    pub strategy: DeployStrategy,
    /// Release archive (required by `--strategy archive`).
    #[arg(long, value_name = "PATH")]
    pub archive: Option<PathBuf>,
    /// Manifest (default: `manifest.json` next to the archive).
    #[arg(long, value_name = "PATH")]
    pub manifest: Option<PathBuf>,
    /// State file (default: XDG state directory).
    #[arg(long, value_name = "PATH")]
    pub state: Option<PathBuf>,
    /// Print the plan without building, uploading, recording or executing.
    #[arg(long)]
    pub dry_run: bool,
    /// Actually upload/install/restart (or run the local handoff for `archive`). Also enabled by
    /// `PGCTL_DEPLOY_EXECUTE=1`.
    #[arg(long)]
    pub execute: bool,
    /// `pgctl.toml` describing the desired services when no `deploy-plan.json` sits next to the
    /// manifest. The global `pgctl --config <PATH>` (also accepted after `deploy`, e.g.
    /// `pgctl deploy --config pgctl.toml --archive ...`) is the fallback.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Repository root used by the `local-build`/`remote-build` strategies (default: the current
    /// directory, walking up to the directory that holds `backend-rs/`).
    #[arg(long, value_name = "PATH")]
    pub repo: Option<PathBuf>,
    /// Remote application directory holding `backend-rs/target/release`, the portals and UAT.
    #[arg(long, value_name = "PATH", default_value = "/opt/pg/app")]
    pub remote_dir: PathBuf,
    /// systemd unit that supervises the Rust services on the remote host.
    #[arg(long, default_value = "pg-local-stack")]
    pub stack_unit: String,
    /// Skip the local/remote compilation step and use the binaries already in `--bin-dir`.
    #[arg(long)]
    pub no_build: bool,
    /// Directory holding the compiled binaries (default `<repo>/backend-rs/target/release`).
    #[arg(long, value_name = "PATH")]
    pub bin_dir: Option<PathBuf>,
    /// Keep debug symbols in the uploaded binaries (default: strip them).
    #[arg(long)]
    pub no_strip: bool,
    /// Also build and copy the four SPA portals.
    #[arg(long)]
    pub with_portals: bool,
    /// Also build and copy the UAT Studio.
    #[arg(long)]
    pub with_uat: bool,
    /// Keep the staged release archive instead of deleting it.
    #[arg(long)]
    pub keep_archive: bool,
    /// Copy the release without stopping/starting the stack (first-run migrations and seeds).
    #[arg(long)]
    pub no_restart: bool,
    /// Known-hosts file (default XDG data directory).
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Runtime directory for the per-host lock.
    #[arg(long, value_name = "PATH")]
    pub state_dir: Option<PathBuf>,
    /// Environment variable holding the sudo password (never argv).
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
}

/// `pgctl rollback`.
#[derive(Debug, Args)]
pub struct RollbackArgs {
    /// Configuration (`pgctl.toml` or `.env`); optional for state-only rollback, required with `--execute`.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Release version or `version-commit` (default: previous release).
    #[arg(long)]
    pub to: Option<String>,
    /// State file.
    #[arg(long, value_name = "PATH")]
    pub state: Option<PathBuf>,
    /// Execute remote SO_REUSEPORT reverse handoff across hosts.
    #[arg(long)]
    pub execute: bool,
    /// Print the steps without changing the state.
    #[arg(long)]
    pub dry_run: bool,
    /// Current database schema version, checked against the target manifest.
    #[arg(long)]
    pub current_schema: Option<u32>,
    /// Restrict rollback to one host.
    #[arg(long)]
    pub host: Option<String>,
    /// Known-hosts file.
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Secrets store when using `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Environment variable holding the sudo password.
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
}

/// `pgctl watch`.
#[derive(Debug, Args)]
pub struct WatchArgs {
    /// Configuration with `[deployment.watch]`.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// JSON array of samples (`at_unix`, `requests`, `errors`, `p95_ms`, `worker_errors`).
    #[arg(long, value_name = "PATH")]
    pub samples: Option<PathBuf>,
    /// Poll live host `/metrics` over SSH instead of reading `--samples`.
    #[arg(long)]
    pub live: bool,
    /// Polling interval in seconds for `--live`.
    #[arg(long, default_value_t = 10)]
    pub interval_secs: u64,
    /// State file used when `--live` triggers automatic rollback.
    #[arg(long, value_name = "PATH")]
    pub state: Option<PathBuf>,
    /// Known-hosts file used with `--live`.
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Secrets store when using `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Environment variable holding the sudo password.
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
    /// Evaluation instant (Unix seconds); defaults to the newest sample.
    #[arg(long)]
    pub now: Option<u64>,
}

/// `pgctl verify`.
#[derive(Debug, Args)]
pub struct VerifyArgs {
    /// Configuration (`pgctl.toml` or `.env`); defaults to global `--env`/`--config`.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Print planned checks without connecting to hosts.
    #[arg(long)]
    pub plan_only: bool,
    /// Restrict verification to one host.
    #[arg(long)]
    pub host: Option<String>,
    /// Also verify loopback Prometheus `/metrics` endpoints on each host.
    #[arg(long)]
    pub probe_metrics: bool,
    /// Known-hosts file.
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Secrets store when using `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Environment variable holding the sudo password.
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
}

/// `pgctl up`.
#[derive(Debug, Default, Args)]
pub struct UpArgs {
    /// Configuration (`pgctl.toml` or `.env`); defaults to global `--env`/`--config`.
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Override mode (`auto`, `fresh`, `update`).
    #[arg(long, value_name = "MODE")]
    pub mode: Option<String>,
    /// Shorthand for `--mode fresh`.
    #[arg(long)]
    pub fresh: bool,
    /// Shorthand for `--mode update`.
    #[arg(long)]
    pub update: bool,
    /// Skip SSH live probes during preflight (offline config check only).
    #[arg(long)]
    pub offline: bool,
    /// Run stages 1-6 locally without mutating remote hosts.
    #[arg(long)]
    pub dry_run: bool,
    /// Run P0-P3 preflight checks and exit (`0` pass, `3` blocked).
    #[arg(long)]
    pub preflight_only: bool,
    /// Skip live SSH preflight probes (never skips schema/config validation).
    #[arg(long)]
    pub skip_preflight: bool,
    /// Skip the nftables firewall stage. Use when the host kernel has no conntrack/netlink
    /// support or the firewall is managed outside pgctl. Refused in production without
    /// --i-know-what-i-am-doing.
    #[arg(long)]
    pub skip_firewall: bool,
    /// Terminate non-pgctl processes occupying planned ports (non-production only).
    #[arg(long)]
    pub stop_unmanaged: bool,
    /// Force `fresh` storage provisioning + pre-wipe safety backup (refused in production unless `--i-know-what-i-am-doing`).
    #[arg(long)]
    pub force_fresh: bool,
    /// Explicit safety acknowledgement required for destructive overrides in production.
    #[arg(long)]
    pub i_know_what_i_am_doing: bool,
    /// Continue to migrations when the pre-migration backup cannot be verified. Refused in
    /// production without `--i-know-what-i-am-doing`; the override is logged.
    #[arg(long)]
    pub allow_migration_without_backup: bool,
    /// Restrict rollout to comma-separated tiers/roles (`storage`, `postgres`, `pgbouncer`, `redis`, `audit-log`, `core`, `admin`, `merchant`, `checkout`, `portals`, `nginx`, `firewall`, ...).
    #[arg(long, value_delimiter = ',', value_name = "ROLES")]
    pub only: Vec<String>,
    /// Restrict rollout to comma-separated host IDs.
    #[arg(long, value_delimiter = ',', value_name = "NODES")]
    pub nodes: Vec<String>,
    /// Compute nodes upgraded concurrently per batch during rolling handoffs.
    #[arg(long)]
    pub rolling_batch: Option<u16>,
    /// Resume from saved stage checkpoints under `.pgctl-state/<name>/checkpoints.json`.
    #[arg(long)]
    pub resume: bool,
    /// Ignore saved checkpoints and re-evaluate all stages cleanly.
    #[arg(long)]
    pub no_resume: bool,
    /// Skip building Rust binaries and portals locally; reuse `--bin-dir`.
    #[arg(long)]
    pub skip_build: bool,
    /// Ignore Rust & SPA SHA-256 build caches and force rebuilds.
    #[arg(long)]
    pub rebuild: bool,
    /// Use fast release build settings (thin LTO, 16 codegen units, no debuginfo/strip).
    #[arg(long)]
    pub fast_build: bool,
    /// Fast development deploy: uses `[profile.fast-deploy]`, unminified parallel portal builds,
    /// changed-target auto-scoping, delta `zstd -1` upload, parallel direct restarts, and fast
    /// smoke verification. Hard-refused on production environments and `--fresh`/`--rotate-certs`.
    #[arg(long)]
    pub fast: bool,
    /// With `--fast`, disable git/hash changed-target auto-scoping and build/deploy all enabled tiers.
    #[arg(long, requires = "fast")]
    pub no_auto_scope: bool,
    /// With `--fast`, still run infrastructure/storage/firewall/nginx convergence stages.
    #[arg(long, requires = "fast")]
    pub fast_include_infra: bool,
    /// With `--fast`, run idempotent database/Fake Rails seeding even when skipped by default.
    #[arg(long, requires = "fast")]
    pub with_seed: bool,
    /// Explicit repository root containing `backend-rs/Cargo.toml`.
    #[arg(long, value_name = "PATH")]
    pub repo_root: Option<PathBuf>,
    /// Directory containing compiled release binaries when `--skip-build` is set.
    #[arg(long, value_name = "PATH")]
    pub bin_dir: Option<PathBuf>,
    /// Also build and deploy the four SPA portals + `runtime-config.js`.
    #[arg(long)]
    pub with_portals: bool,
    /// Also build UAT Studio when deploying portals.
    #[arg(long)]
    pub with_uat: bool,
    /// Explicit attested testing-server Live opt-in: provision the 20 emulated Fake Rails
    /// provider integrations into the Live database before synthetic seeding/UAT. Refused in
    /// production and requires deployment.testing_server=true.
    #[arg(long)]
    pub with_testing_live_emulator: bool,
    /// Rotate the intermediate/leaf PKI chain before deploying (refused with `--only`/`--nodes`).
    #[arg(long)]
    pub rotate_certs: bool,
    /// Trust unseen SSH host keys automatically (rejects changed keys).
    #[arg(long)]
    pub accept_new_host_keys: bool,
    /// Skip Stage 15 cross-host verification.
    #[arg(long)]
    pub skip_verify: bool,
    /// Force-enable the post-deploy live `/metrics` watch window.
    #[arg(long)]
    pub watch: bool,
    /// Skip the post-deploy live watch window (`--no-watch` alias).
    #[arg(long, alias = "no-watch")]
    pub skip_watch: bool,
    /// Max concurrent SSH host operations during independent phases.
    #[arg(long)]
    pub parallel: Option<u16>,
    /// Non-interactive mode for CI/automation.
    #[arg(long)]
    pub yes: bool,
    /// Known-hosts file.
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Secrets store when using `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Environment variable holding the sudo password.
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
    /// Break-glass (NON-PRODUCTION ONLY): skip the control-host local + Google Drive state backup
    /// and bundle restore drill for an offline/throwaway development run. Hard-refused in production
    /// even with `--i-know-what-i-am-doing`.
    #[arg(long)]
    pub skip_state_backup: bool,
    /// Break-glass (NON-PRODUCTION ONLY): skip the pre-deploy live server `backup-daemon-rs`
    /// scratch restore drill on `update` runs. Hard-refused in production.
    #[arg(long)]
    pub skip_pre_deploy_drill: bool,
    /// Explicit human-provided reason when authorizing a non-production bypass flag inside an AI
    /// agent session (never bypasses production requirements).
    #[arg(long, value_name = "REASON")]
    pub human_approved_override: Option<String>,
}

/// `pgctl status`.
#[derive(Debug, Args)]
pub struct StatusArgs {
    /// Configuration (`pgctl.toml` or `.env`).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Filter to one host.
    #[arg(long)]
    pub host: Option<String>,
    /// Known-hosts file.
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Secrets store when using `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Environment variable holding the sudo password.
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
}

/// `pgctl logs`.
#[derive(Debug, Args)]
pub struct LogsArgs {
    /// Systemd service unit name (`pg-core-back`, `pg-admin-back`, ...).
    pub service: String,
    /// Configuration (`pgctl.toml` or `.env`).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Host name (defaults to first host matching topology).
    #[arg(long)]
    pub host: Option<String>,
    /// Number of journal lines to fetch.
    #[arg(long, default_value_t = 100)]
    pub lines: u32,
    /// Known-hosts file.
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Secrets store when using `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Environment variable holding the sudo password.
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
}

/// `pgctl destroy`.
#[derive(Debug, Args)]
pub struct DestroyArgs {
    /// Configuration (`pgctl.toml` or `.env`).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Must match `[deployment].name` to proceed (always refused in production).
    #[arg(long)]
    pub confirm_destroy: Option<String>,
    /// Known-hosts file.
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Secrets store when using `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Environment variable holding the sudo password.
    #[arg(long, default_value = "PGCTL_SUDO_PASSWORD")]
    pub sudo_password_env: String,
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

/// `pgctl state …` (D-22).
#[derive(Debug, Subcommand)]
pub enum StateCommand {
    /// Run one-time OAuth 2.0 + PKCE setup for personal Google Drive and write credentials to `.env`.
    GdriveAuth(StateGdriveAuthArgs),
    /// Create the encrypted local + Google Drive state bundle and run the 8-point restore drill.
    Backup(StateBackupArgs),
    /// Download a bundle from Google Drive (or read `--bundle`) and run the 8-point scratch restore drill.
    Drill(StateDrillArgs),
    /// List encrypted state bundles in the local backup directory and Google Drive.
    List(StateListArgs),
    /// Restore `deploy.env`, `pki/`, `.pgctl-state/<name>/`, and `known_hosts` onto a clean control host.
    Restore(StateRestoreArgs),
}

#[derive(Debug, Args)]
pub struct StateGdriveAuthArgs {
    /// `.env` file to update with `DEPLOY_STATE_GDRIVE_*` (mode 0600).
    #[arg(long, value_name = "PATH")]
    pub out_env: Option<PathBuf>,
    /// OAuth 2.0 Client ID.
    #[arg(long, value_name = "ID")]
    pub client_id: Option<String>,
    /// Read OAuth 2.0 Client Secret from stdin (never argv).
    #[arg(long)]
    pub client_secret_stdin: bool,
    /// Create a new Google Drive folder with this name (default: `pgctl-state-backups`).
    #[arg(long, value_name = "NAME", default_value = "pgctl-state-backups")]
    pub create_folder: String,
    /// Use an existing Google Drive folder ID instead of creating one.
    #[arg(long, value_name = "ID")]
    pub existing_folder_id: Option<String>,
}

#[derive(Debug, Args)]
pub struct StateBackupArgs {
    /// Configuration (`pgctl.toml` or `.env`).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Secrets store when using `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Write the local `.tar.zst.age` bundle only without uploading to Google Drive (refused in production).
    #[arg(long)]
    pub local_only: bool,
    /// SSH known_hosts file to seal (defaults to the deployment-local or pgctl host-key file).
    #[arg(long, value_name = "PATH")]
    pub known_hosts: Option<PathBuf>,
    /// Seal a bundle even when the control-host internal PKI is absent (refused in production).
    #[arg(long)]
    pub allow_missing_pki: bool,
}

#[derive(Debug, Args)]
pub struct StateDrillArgs {
    /// Configuration (`pgctl.toml` or `.env`).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Secrets store when using `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Specific Google Drive file ID to download and drill (defaults to latest).
    #[arg(long, value_name = "ID")]
    pub gdrive_file_id: Option<String>,
    /// Drill a local `.tar.zst.age` bundle path instead of downloading from Google Drive.
    #[arg(long, value_name = "PATH")]
    pub bundle: Option<PathBuf>,
    /// Read the state backup passphrase from stdin.
    #[arg(long)]
    pub passphrase_stdin: bool,
}

#[derive(Debug, Args)]
pub struct StateListArgs {
    /// Configuration (`pgctl.toml` or `.env`).
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Secrets store when using `pgctl.toml`.
    #[arg(long, value_name = "PATH")]
    pub secrets: Option<PathBuf>,
    /// Google Drive folder ID (when no `deploy.env` is present).
    #[arg(long, value_name = "ID")]
    pub folder_id: Option<String>,
    /// Filter by deployment name (`DEPLOY_NAME`).
    #[arg(long, value_name = "NAME")]
    pub deploy_name: Option<String>,
    /// Maximum number of entries to print.
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
}

#[derive(Debug, Args)]
pub struct StateRestoreArgs {
    /// Download and restore from Google Drive.
    #[arg(long)]
    pub from_gdrive: bool,
    /// Specific Google Drive file ID to restore.
    #[arg(long, value_name = "ID")]
    pub file_id: Option<String>,
    /// Select the latest bundle in Google Drive matching `--deploy-name`.
    #[arg(long)]
    pub latest: bool,
    /// Restore from a local (or browser-downloaded) `.tar.zst.age` bundle file.
    #[arg(long, value_name = "PATH")]
    pub bundle: Option<PathBuf>,
    /// Target directory where `deploy.env`, `pki/`, `.pgctl-state/`, and `known_hosts` are restored.
    #[arg(long, value_name = "DIR")]
    pub out_dir: PathBuf,
    /// Deployment name filter when using `--latest`.
    #[arg(long, value_name = "NAME")]
    pub deploy_name: Option<String>,
    /// Restore a bundle whose deployment name/environment differs from the expected one.
    #[arg(long)]
    pub any_deploy_name: bool,
    /// Google Drive folder ID when using `--from-gdrive` on a fresh machine.
    #[arg(long, value_name = "ID")]
    pub folder_id: Option<String>,
    /// Path to a `0600` Service Account JSON key when restoring on a fresh machine.
    #[arg(long, value_name = "PATH")]
    pub service_account_path: Option<PathBuf>,
    /// Path to a `0600` recovery `.env` containing `DEPLOY_STATE_GDRIVE_*` credentials.
    #[arg(long, value_name = "PATH")]
    pub gdrive_creds: Option<PathBuf>,
    /// Read the state backup passphrase from stdin (or use `PGCTL_STATE_BACKUP_PASSPHRASE` / TTY prompt).
    #[arg(long)]
    pub passphrase_stdin: bool,
    /// Promote `deploy.hydrated.env` (with `AUTO_GENERATE_MISSING_SECRETS=false` and all secrets inlined) as `deploy.env`.
    #[arg(long)]
    pub use_hydrated_env: bool,
    /// Overwrite existing files in `--out-dir`.
    #[arg(long)]
    pub force: bool,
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
