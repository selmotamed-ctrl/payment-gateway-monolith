//! Scenario context: assertions, measurements, machine access and the deploy engine.
//!
//! Port of `deploy/stress/harness.ts`. A scenario only sees this type; everything that touches the
//! machine goes through the transport, so the same scenario code runs against the fake in tests.

#![forbid(unsafe_code)]
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use crate::ssh::transport::shell_quote;
use crate::util;

use super::env::with_overrides;
use super::report::{Check, Measure, StressRedactor};
use super::transport::{
    DbLoadSpec, LoadHandle, PaymentLoadHandle, PaymentLoadSpec, ProbeHandle, StressTransport,
};

/// The machine under test (ports and credentials derived from `deploy.env`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// PostgreSQL port (the primary, not the pooler).
    pub pg_port: u16,
    /// PgBouncer port (database load goes through it).
    pub pgbouncer_port: u16,
    /// Redis port.
    pub redis_port: u16,
    /// Redis password (never printed).
    pub redis_password: String,
    /// Application database.
    pub db_name: String,
    /// Application role.
    pub db_user: String,
    /// Application password (never printed).
    pub db_password: String,
}

impl Target {
    /// Derive the target from a parsed `deploy.env`.
    pub fn from_env(env: &BTreeMap<String, String>) -> Result<Self, String> {
        let db_name = env
            .get("PG_DB_NAME")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "PG_DB_NAME is not set in the document".to_owned())?;
        Ok(Self {
            pg_port: node_port(env.get("PG_PRIMARY_NODE"), 5432, "PG_PRIMARY_NODE")?,
            pgbouncer_port: parse_port(env.get("PGBOUNCER_PORT"), 6432, "PGBOUNCER_PORT")?,
            redis_port: node_port(env.get("REDIS_NODES"), 6379, "REDIS_NODES")?,
            redis_password: env.get("REDIS_PASSWORD").cloned().unwrap_or_default(),
            db_name,
            db_user: env
                .get("PG_DB_USER")
                .cloned()
                .unwrap_or_else(|| "postgres".to_owned()),
            db_password: env
                .get("PG_DB_PASSWORD")
                .cloned()
                .filter(|value| !value.is_empty())
                .or_else(|| database_url_password(env.get("DATABASE_URL")))
                .unwrap_or_default(),
        })
    }
}

fn parse_port(value: Option<&String>, fallback: u16, key: &str) -> Result<u16, String> {
    match value
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    {
        None => Ok(fallback),
        Some(value) => value
            .parse::<u16>()
            .map_err(|_| format!("{key} '{value}' is not a port")),
    }
}

fn node_port(value: Option<&String>, fallback: u16, key: &str) -> Result<u16, String> {
    let Some(value) = value
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    else {
        return Ok(fallback);
    };
    let first = value.split(',').next().unwrap_or(value).trim();
    let port = first
        .rsplit(':')
        .next()
        .and_then(|port| port.parse::<u16>().ok())
        .ok_or_else(|| format!("{key} '{first}' does not end in a service port"))?;
    Ok(port)
}

/// Extract the password from `postgresql://user:password@host/db` when the document carries only
/// the URL (the TS harness requires `PG_DB_PASSWORD`; the port accepts either).
fn database_url_password(value: Option<&String>) -> Option<String> {
    let value = value?.trim();
    let rest = value.split_once("://")?.1;
    let authority = rest.split('/').next()?;
    let (userinfo, _) = authority.rsplit_once('@')?;
    let (_, password) = userinfo.split_once(':')?;
    if password.is_empty() {
        None
    } else {
        Some(password.to_owned())
    }
}

/// Everything the context needs that does not change during a run.
#[derive(Debug, Clone)]
pub struct ContextOptions {
    /// Repository root (`deploy/deploy.ts` lives here).
    pub repo_root: PathBuf,
    /// Operator document (for messages only; never modified).
    pub env_path: PathBuf,
    /// Raw document.
    pub env_text: String,
    /// Parsed document.
    pub env: BTreeMap<String, String>,
    /// Machine under test.
    pub target: Target,
    /// Local directory for per-deploy logs (empty = no logs).
    pub work_dir: PathBuf,
    /// Remote directory for derived env files (0700).
    pub remote_dir: String,
    /// Budget multiplier.
    pub budget_factor: f64,
    /// Intensity multiplier.
    pub intensity: f64,
    /// Reproducible soak seed.
    pub seed: u64,
    /// Suppress progress output (JSON mode and tests).
    pub quiet: bool,
    /// Secret redactor.
    pub redactor: StressRedactor,
}

/// How one deploy invocation is configured.
#[derive(Debug, Clone)]
pub struct DeployOptions {
    /// Name used in the env/log file names.
    pub name: String,
    /// Full replacement document (defaults to the base text).
    pub env_text: Option<String>,
    /// Key overrides applied on top of the document.
    pub overrides: BTreeMap<String, String>,
    /// Arguments after `deploy/deploy.ts`.
    pub args: Vec<String>,
    /// Add `--skip-build` (the TS harness skips builds unless the scenario needs them).
    pub skip_build: bool,
    /// Hard timeout.
    pub timeout: Duration,
    /// Process-level environment (never written to the document).
    pub extra_env: BTreeMap<String, String>,
}

impl DeployOptions {
    /// An `--update` deploy with the base document.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            env_text: None,
            overrides: BTreeMap::new(),
            args: vec!["--update".to_owned()],
            skip_build: true,
            timeout: Duration::from_secs(30 * 60),
            extra_env: BTreeMap::new(),
        }
    }

    /// Add an override.
    #[must_use]
    pub fn override_key(mut self, key: &str, value: impl Into<String>) -> Self {
        self.overrides.insert(key.to_owned(), value.into());
        self
    }

    /// Replace the arguments.
    #[must_use]
    pub fn with_args(mut self, args: &[&str]) -> Self {
        self.args = args.iter().map(|arg| (*arg).to_owned()).collect();
        self
    }
}

/// One deploy invocation's result.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeployRun {
    /// Scenario-local name.
    pub name: String,
    /// Exit 0 and the completion marker.
    pub ok: bool,
    /// Process exit code (`None` on a transport failure/timeout).
    pub code: Option<i32>,
    /// Wall time.
    pub ms: u64,
    /// Redacted combined output.
    pub output: String,
    /// Local log file, when logs are enabled.
    pub log_file: Option<PathBuf>,
    /// `service=outcome` pairs the provisioners reported.
    pub outcomes: Vec<(String, String)>,
    /// Services the deploy started or restarted.
    pub bounced: Vec<String>,
    /// Commands the runner flagged as slow.
    pub slow_commands: usize,
}

/// Identity of every managed service: a changed value means it was (re)started.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceSnapshot {
    /// PostgreSQL postmaster start time.
    pub pg_start: String,
    /// `pg_settings` rows with `pending_restart`.
    pub pg_pending_restart: String,
    /// Hash of `archive_command`.
    pub pg_archive_command: String,
    /// PgBouncer `MainPID:start`.
    pub pgbouncer: String,
    /// MinIO `MainPID:start`.
    pub minio: String,
    /// Backup daemon `MainPID:start`.
    pub backup_daemon: String,
    /// Nginx `MainPID:start`.
    pub nginx: String,
    /// Redis `run_id`.
    pub redis_run_id: String,
    /// PM2 `pg-*` apps and status.
    pub pg_apps: String,
}

/// Snapshot keys compared by [`StressContext::diff`].
pub const BOUNCE_KEYS: [&str; 5] = [
    "pg_start",
    "pgbouncer",
    "minio",
    "backup_daemon",
    "redis_run_id",
];

impl ServiceSnapshot {
    /// Values of the bounce keys, in [`BOUNCE_KEYS`] order.
    #[must_use]
    pub fn bounce_values(&self) -> [&str; 5] {
        [
            self.pg_start.as_str(),
            self.pgbouncer.as_str(),
            self.minio.as_str(),
            self.backup_daemon.as_str(),
            self.redis_run_id.as_str(),
        ]
    }
}

/// A command outcome that never throws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellResult {
    /// Exit 0.
    pub ok: bool,
    /// Redacted stdout (or the failure text).
    pub out: String,
}

enum Cleanup {
    RestoreBase,
    Script {
        script: String,
        privileged: bool,
        timeout: Duration,
    },
}

/// Scenario state and machine access.
pub struct StressContext<'a> {
    /// Immutable run configuration.
    pub options: ContextOptions,
    /// Machine under test.
    pub target: Target,
    /// Recorded assertions.
    pub checks: Vec<Check>,
    /// Recorded measurements.
    pub measures: Vec<Measure>,
    /// Recorded notes.
    pub notes: Vec<String>,
    transport: &'a mut dyn StressTransport,
    cleanups: Vec<Cleanup>,
    remote_env_files: Vec<String>,
    rng: u64,
    redactor: StressRedactor,
}

impl<'a> StressContext<'a> {
    /// Build a context around a connected (or fake) transport.
    #[must_use]
    pub fn new(options: ContextOptions, transport: &'a mut dyn StressTransport) -> Self {
        let target = options.target.clone();
        let redactor = options.redactor.clone();
        let rng = options.seed | 1;
        Self {
            options,
            target,
            checks: Vec::new(),
            measures: Vec::new(),
            notes: Vec::new(),
            transport,
            cleanups: Vec::new(),
            remote_env_files: Vec::new(),
            rng,
            redactor,
        }
    }

    // ---- assertions -------------------------------------------------------

    /// Record one assertion and print it unless quiet.
    pub fn check(&mut self, name: impl Into<String>, ok: bool, detail: Option<String>) -> bool {
        let name = name.into();
        let detail = detail.map(|detail| self.scrub(&detail));
        if !self.options.quiet {
            match (&detail, ok) {
                (Some(detail), false) => println!("    FAIL  {name}  -- {detail}"),
                _ => println!("    {}  {name}", if ok { "PASS" } else { "FAIL" }),
            }
        }
        self.checks.push(Check { name, ok, detail });
        ok
    }

    /// Record a measurement, rounded like the TypeScript harness.
    pub fn measure(&mut self, name: impl Into<String>, value: f64, unit: &str) {
        let name = name.into();
        let value = (value * 100.0).round() / 100.0;
        if !self.options.quiet {
            println!("    ....  {name}: {value} {unit}");
        }
        self.measures.push(Measure {
            name,
            value,
            unit: unit.to_owned(),
        });
    }

    /// Record a note.
    pub fn note(&mut self, message: impl Into<String>) {
        let message: String = message.into();
        let message = self.scrub(&message);
        if !self.options.quiet {
            println!("    note  {message}");
        }
        self.notes.push(message);
    }

    /// A scaled time budget.
    #[must_use]
    pub fn budget(&self, seconds: f64) -> Duration {
        Duration::from_secs_f64((seconds * self.options.budget_factor).max(0.0))
    }

    /// Scale a count by the intensity, never below 1.
    #[must_use]
    pub fn scale(&self, count: usize) -> usize {
        let scaled = (count as f64 * self.options.intensity).round();
        if scaled.is_finite() && scaled >= 1.0 {
            usize::try_from(scaled as u64).unwrap_or(1)
        } else {
            1
        }
    }

    /// Deterministic pseudo-random number in `[0, 1)`.
    pub fn random(&mut self) -> f64 {
        self.rng = self.rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Deterministic index in `[0, len)`.
    pub fn pick_index(&mut self, len: usize) -> usize {
        if len == 0 {
            return 0;
        }
        let value = self.random();
        let index = (value * len as f64).floor();
        if index.is_finite() && index >= 0.0 {
            (index as usize).min(len - 1)
        } else {
            0
        }
    }

    // ---- cleanup ----------------------------------------------------------

    /// Restore the operator's document when the scenario ends.
    pub fn on_cleanup_restore_base(&mut self) {
        self.cleanups.push(Cleanup::RestoreBase);
    }

    /// Run a script when the scenario ends.
    pub fn on_cleanup_script(&mut self, script: impl Into<String>, privileged: bool) {
        self.cleanups.push(Cleanup::Script {
            script: script.into(),
            privileged,
            timeout: Duration::from_secs(15 * 60),
        });
    }

    /// Run every cleanup in reverse order (always after a scenario), then remove derived env files.
    pub fn run_cleanups(&mut self) {
        while let Some(cleanup) = self.cleanups.pop() {
            match cleanup {
                Cleanup::RestoreBase => {
                    let run = self.restore_base();
                    if !run.ok {
                        self.note(format!(
                            "cleanup: restoring the base document failed ({})",
                            run.name
                        ));
                    } else {
                        self.note("cleanup: base document restored");
                    }
                }
                Cleanup::Script {
                    script,
                    privileged,
                    timeout,
                } => {
                    let result = self.try_shell(&script, privileged, timeout);
                    if !result.ok {
                        self.note("cleanup: a cleanup command failed");
                    }
                }
            }
        }
        let files = std::mem::take(&mut self.remote_env_files);
        for path in files {
            let _ = self.try_shell(
                &format!("rm -f {}", shell_quote(&path)),
                true,
                Duration::from_secs(60),
            );
        }
    }

    // ---- machine access ---------------------------------------------------

    /// Run a privileged script; fail on a non-zero exit.
    pub fn sh(
        &mut self,
        script: &str,
        privileged: bool,
        timeout: Duration,
    ) -> Result<String, String> {
        let result = self.transport.exec(script, privileged, timeout);
        match result {
            Ok(output) if output.success() => {
                Ok(self.scrub(String::from_utf8_lossy(&output.stdout).trim_end()))
            }
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let last = stderr.lines().rev().find(|line| !line.trim().is_empty());
                let message = match last {
                    Some(line) => format!(
                        "command failed with status {}: {}",
                        output.status,
                        line.trim()
                    ),
                    None => format!("command failed with status {}", output.status),
                };
                Err(self.scrub(&message))
            }
            Err(error) => Err(self.scrub(&error)),
        }
    }

    /// Like [`Self::sh`] but never fails.
    pub fn try_shell(&mut self, script: &str, privileged: bool, timeout: Duration) -> ShellResult {
        match self.sh(script, privileged, timeout) {
            Ok(out) => ShellResult { ok: true, out },
            Err(error) => ShellResult {
                ok: false,
                out: error,
            },
        }
    }

    /// Run SQL as `postgres` against the `postgres` database.
    pub fn psql(&mut self, sql: &str) -> Result<String, String> {
        self.psql_in(sql, "postgres")
    }

    /// Run SQL as `postgres` against one database.
    pub fn psql_in(&mut self, sql: &str, database: &str) -> Result<String, String> {
        let script = format!(
            "runuser -u postgres -- psql -X -q -A -t -p {} -d {} -Atc {}",
            self.target.pg_port,
            shell_quote(database),
            shell_quote(sql)
        );
        self.sh(&script, true, self.budget(120.0))
    }

    /// Run a Redis CLI command.
    pub fn redis(&mut self, args: &str) -> Result<String, String> {
        let script = format!(
            "REDISCLI_AUTH={} redis-cli -p {} {}",
            shell_quote(&self.target.redis_password),
            self.target.redis_port,
            args
        );
        self.sh(&script, true, self.budget(60.0))
    }

    /// True when a systemd unit is active.
    pub fn unit_active(&mut self, unit: &str) -> bool {
        self.try_shell(
            &format!("systemctl is-active --quiet {}", shell_quote(unit)),
            true,
            self.budget(30.0),
        )
        .ok
    }

    /// The systemd unit the managed Redis-compatible server runs under.
    pub fn redis_unit(&mut self) -> String {
        let output = self.try_shell(
            "for u in redis-server redis valkey; do for d in /etc/systemd/system /usr/lib/systemd/system /lib/systemd/system; do [ -f \"$d/$u.service\" ] && [ ! -L \"$d/$u.service\" ] && { echo $u; exit 0; }; done; done",
            true,
            self.budget(30.0),
        );
        if output.ok {
            let value = output.out.trim();
            if !value.is_empty() {
                return value.to_owned();
            }
        }
        "redis-server".to_owned()
    }

    /// PostgreSQL unit (overridable with `PG_UNIT`).
    #[must_use]
    pub fn pg_unit(&self) -> String {
        self.env_value("PG_UNIT")
            .unwrap_or_else(|| "postgresql@18-main".to_owned())
    }

    /// Snapshot every managed service.
    pub fn snapshot(&mut self) -> Result<ServiceSnapshot, String> {
        let script = snapshot_script(&self.target);
        let output = self.sh(&script, true, self.budget(60.0))?;
        let mut snapshot = parse_snapshot(&output);
        let pm2 = self.try_shell(&pm2_apps_script(), false, self.budget(30.0));
        snapshot.pg_apps = if pm2.ok {
            parse_pm2_apps(&pm2.out)
        } else {
            String::new()
        };
        Ok(snapshot)
    }

    /// Bounce keys that changed between two snapshots.
    #[must_use]
    pub fn diff(&self, before: &ServiceSnapshot, after: &ServiceSnapshot) -> Vec<&'static str> {
        diff_snapshots(before, after)
    }

    // ---- document ---------------------------------------------------------

    /// A value from the document.
    #[must_use]
    pub fn env_value(&self, key: &str) -> Option<String> {
        self.options
            .env
            .get(key)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }

    /// A value from the document or a default.
    #[must_use]
    pub fn env_or(&self, key: &str, default: &str) -> String {
        self.env_value(key).unwrap_or_else(|| default.to_owned())
    }

    /// A required value from the document.
    pub fn env_required(&self, key: &str) -> Result<String, String> {
        self.env_value(key)
            .ok_or_else(|| format!("{key} is not set in {}", self.options.env_path.display()))
    }

    /// Scrub one string.
    #[must_use]
    pub fn scrub(&self, text: &str) -> String {
        self.redactor.scrub(text)
    }

    /// Start `workers` long-lived database sessions through PgBouncer.
    pub fn start_db_load(&mut self, workers: usize) -> Result<Box<dyn LoadHandle>, String> {
        let spec = db_load_spec(&self.target, workers);
        self.transport.start_db_load(&spec)
    }

    /// Probe URLs at an interval.
    pub fn start_http_probe(
        &mut self,
        urls: &[String],
        interval: Duration,
    ) -> Result<Box<dyn ProbeHandle>, String> {
        self.transport.start_http_probe(urls, interval)
    }

    /// Start payment traffic.
    pub fn start_payment_load(
        &mut self,
        spec: &PaymentLoadSpec,
    ) -> Result<Box<dyn PaymentLoadHandle>, String> {
        self.transport.start_payment_load(spec)
    }

    /// Sleep (the fake transport makes this a no-op in tests).
    pub fn sleep(&mut self, duration: Duration) {
        self.transport.sleep(duration);
    }

    // ---- the deploy engine ------------------------------------------------

    /// Run the real `deploy/deploy.ts` against this machine.
    pub fn deploy(&mut self, options: DeployOptions) -> DeployRun {
        let started = std::time::Instant::now();
        let base = options
            .env_text
            .clone()
            .unwrap_or_else(|| self.options.env_text.clone());
        let text = match with_overrides(&base, &options.overrides) {
            Ok(text) => text,
            Err(error) => {
                return DeployRun {
                    name: options.name,
                    output: self.scrub(&error),
                    ..DeployRun::default()
                }
            }
        };
        let name = util::sanitize_component(&options.name);
        let remote = format!("{}/deploy.{name}.env", self.options.remote_dir);
        if let Err(error) = self.ensure_remote_dir() {
            return DeployRun {
                name: options.name,
                output: error,
                ..DeployRun::default()
            };
        }
        let upload = self.transport.upload(&remote, 0o600, text.as_bytes());
        if let Err(error) = upload {
            return DeployRun {
                name: options.name,
                output: self.scrub(&error),
                ..DeployRun::default()
            };
        }
        self.remote_env_files.push(remote.clone());

        let bun = self.env_or("BUN_BIN", "bun");
        let mut script = format!(
            "cd {} && ",
            shell_quote(&self.options.repo_root.display().to_string())
        );
        if !options.extra_env.is_empty() {
            script.push_str("env ");
            for (key, value) in &options.extra_env {
                script.push_str(key);
                script.push('=');
                script.push_str(&shell_quote(value));
                script.push(' ');
            }
        }
        script.push_str(&shell_quote(&bun));
        script.push_str(" deploy/deploy.ts --env=");
        script.push_str(&shell_quote(&remote));
        for arg in &options.args {
            script.push(' ');
            script.push_str(&shell_quote(arg));
        }
        if options.skip_build
            && !options
                .args
                .iter()
                .any(|arg| arg.as_str() == "--skip-build")
        {
            script.push_str(" --skip-build");
        }
        if !self.options.quiet {
            println!(
                "    run   deploy {}  ({})",
                options.args.join(" "),
                options.name
            );
        }
        let result = self.transport.exec(&script, false, options.timeout);
        let (code, output) = match result {
            Ok(output) => {
                let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
                combined.push_str(&String::from_utf8_lossy(&output.stderr));
                (Some(output.status), self.scrub(&combined))
            }
            Err(error) => (None, self.scrub(&error)),
        };
        let log_file = self.write_deploy_log(&name, &output);
        let slow_commands = output.matches("! slow command").count();
        let outcomes = parse_outcomes(&output);
        let mut bounced: Vec<String> = outcomes
            .iter()
            .filter(|(_, outcome)| outcome == "started" || outcome == "restarted")
            .map(|(service, _)| service.clone())
            .collect();
        if let Some(daemon) = parse_daemon_outcome(&output) {
            if daemon == "started" || daemon == "restarted" {
                bounced.push("pg-backup-daemon".to_owned());
            }
        }
        DeployRun {
            name: options.name,
            ok: code == Some(0) && output.contains("Deployment complete."),
            code,
            ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            output,
            log_file,
            outcomes,
            bounced,
            slow_commands,
        }
    }

    /// Re-deploy the operator's own document.
    pub fn restore_base(&mut self) -> DeployRun {
        self.deploy(DeployOptions::new("restore-base").with_args(&["--update", "--only=storage"]))
    }

    fn ensure_remote_dir(&mut self) -> Result<(), String> {
        let script = format!(
            "install -d -m 0700 {}",
            shell_quote(&self.options.remote_dir)
        );
        self.sh(&script, true, self.budget(60.0)).map(|_| ())
    }

    fn write_deploy_log(&self, name: &str, output: &str) -> Option<PathBuf> {
        if self.options.work_dir.as_os_str().is_empty() {
            return None;
        }
        let path = self.options.work_dir.join(format!("deploy.{name}.log"));
        util::write_atomic(&path, output.as_bytes(), 0o600).ok()?;
        Some(path)
    }
}

/// Parse `services: a=started, b=unchanged` lines.
#[must_use]
pub fn parse_outcomes(output: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix("services:") else {
            continue;
        };
        for pair in rest.split(',') {
            let mut parts = pair.trim().split('=');
            if let (Some(service), Some(outcome)) = (parts.next(), parts.next()) {
                if !service.is_empty() && !outcome.is_empty() {
                    found.push((service.trim().to_owned(), outcome.trim().to_owned()));
                }
            }
        }
    }
    found
}

/// `backup daemon started|restarted -> ...`.
#[must_use]
pub fn parse_daemon_outcome(output: &str) -> Option<String> {
    let marker = "backup daemon ";
    let start = output.find(marker)? + marker.len();
    let rest = &output[start..];
    let word: String = rest
        .chars()
        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .collect();
    if word.is_empty() {
        None
    } else {
        Some(word)
    }
}

/// Parse a `key=value` snapshot.
#[must_use]
pub fn parse_snapshot(output: &str) -> ServiceSnapshot {
    let mut map = BTreeMap::new();
    for line in output.lines() {
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            if !key.is_empty() {
                map.insert(key.to_owned(), value.trim().to_owned());
            }
        }
    }
    let get = |key: &str| -> String { map.get(key).cloned().unwrap_or_default() };
    ServiceSnapshot {
        pg_start: get("pg_start"),
        pg_pending_restart: get("pg_pending_restart"),
        pg_archive_command: get("pg_archive_command"),
        pgbouncer: get("pgbouncer"),
        minio: get("minio"),
        backup_daemon: get("pg-backup-daemon"),
        nginx: get("nginx"),
        redis_run_id: get("redis_run_id"),
        pg_apps: get("pg_apps"),
    }
}

/// Compare the bounce keys.
#[must_use]
pub fn diff_snapshots(before: &ServiceSnapshot, after: &ServiceSnapshot) -> Vec<&'static str> {
    let pairs = [
        ("pg_start", &before.pg_start, &after.pg_start),
        ("pgbouncer", &before.pgbouncer, &after.pgbouncer),
        ("minio", &before.minio, &after.minio),
        ("backup_daemon", &before.backup_daemon, &after.backup_daemon),
        ("redis_run_id", &before.redis_run_id, &after.redis_run_id),
    ];
    pairs
        .iter()
        .filter(|(_, left, right)| left != right)
        .map(|(name, _, _)| *name)
        .collect()
}

/// One sudo round-trip that prints `key=value` lines for every service.
#[must_use]
pub fn snapshot_script(target: &Target) -> String {
    format!(
        r#"psql() {{ runuser -u postgres -- psql -p {pg_port} -d postgres -Atc "$1" 2>/dev/null; }}
echo "pg_start=$(psql "select extract(epoch from pg_postmaster_start_time())::bigint")"
echo "pg_pending_restart=$(psql "select count(*) from pg_settings where pending_restart")"
echo "pg_archive_command=$(psql "show archive_command" | sha256sum | cut -c1-16)"
for unit in pgbouncer minio pg-backup-daemon nginx; do
  echo "$unit=$(systemctl show "$unit" -p MainPID --value 2>/dev/null):$(systemctl show "$unit" -p ExecMainStartTimestampMonotonic --value 2>/dev/null)"
done
echo "redis_run_id=$(REDISCLI_AUTH={redis_password} redis-cli -p {redis_port} INFO server 2>/dev/null | awk -F: '/^run_id/{{print $2}}' | tr -d '\r')"
"#,
        pg_port = target.pg_port,
        redis_password = shell_quote(&target.redis_password),
        redis_port = target.redis_port,
    )
}

/// PM2 apps and their status. PM2 belongs to the deploy user, so this runs without sudo.
#[must_use]
pub fn pm2_apps_script() -> String {
    r#"if command -v pm2 >/dev/null 2>&1; then pm2 jlist 2>/dev/null; elif [ -x "$HOME/.bun/bin/pm2" ]; then "$HOME/.bun/bin/pm2" jlist 2>/dev/null; fi"#.to_owned()
}

/// Turn `pm2 jlist` into `name:status` pairs sorted by name.
#[must_use]
pub fn parse_pm2_apps(output: &str) -> String {
    let start = match output.find('[') {
        Some(index) => index,
        None => return String::new(),
    };
    let end = match output.rfind(']') {
        Some(index) if index >= start => index,
        _ => return String::new(),
    };
    let value: serde_json::Value = match serde_json::from_str(&output[start..=end]) {
        Ok(value) => value,
        Err(_) => return String::new(),
    };
    let mut apps: Vec<String> = value
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let name = entry.get("name")?.as_str()?;
                    if !name.starts_with("pg-") {
                        return None;
                    }
                    let status = entry
                        .get("pm2_env")
                        .and_then(|env| env.get("status"))
                        .and_then(|status| status.as_str())
                        .unwrap_or("unknown");
                    Some(format!("{name}:{status}"))
                })
                .collect()
        })
        .unwrap_or_default();
    apps.sort();
    apps.join(",")
}

/// Build a database-load spec for this target.
#[must_use]
pub fn db_load_spec(target: &Target, workers: usize) -> DbLoadSpec {
    DbLoadSpec {
        host: "127.0.0.1".to_owned(),
        port: target.pgbouncer_port,
        user: target.db_user.clone(),
        password: target.db_password.clone(),
        database: target.db_name.clone(),
        workers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stress::transport::FakeTransport;

    const ENV: &str = r#"
DEPLOY_ENV="development"
PG_DB_NAME="payment_gateway_prod"
PG_DB_USER="gw_core_user"
PG_DB_PASSWORD="S3cretDbPass!"
PG_PRIMARY_NODE="db-1@127.0.0.1:22:127.0.0.1:5432"
PGBOUNCER_PORT="6432"
REDIS_NODES="redis-1@127.0.0.1:22:127.0.0.1:6379"
REDIS_PASSWORD="S3cretRedisPass!"
"#;

    fn options() -> ContextOptions {
        let env = crate::stress::env::parse_env(ENV);
        ContextOptions {
            repo_root: PathBuf::from("/repo"),
            env_path: PathBuf::from("/repo/deploy/deploy.env"),
            env_text: ENV.to_owned(),
            target: Target::from_env(&env).expect("target"),
            env,
            work_dir: PathBuf::new(),
            remote_dir: "/tmp/pgctl-stress-test".to_owned(),
            budget_factor: 1.0,
            intensity: 1.0,
            seed: 7,
            quiet: true,
            redactor: StressRedactor::new(vec!["S3cretDbPass!".to_owned()]),
        }
    }

    #[test]
    fn the_target_is_derived_from_the_document() {
        let env = crate::stress::env::parse_env(ENV);
        let target = Target::from_env(&env).expect("target");
        assert_eq!(target.pg_port, 5432);
        assert_eq!(target.pgbouncer_port, 6432);
        assert_eq!(target.redis_port, 6379);
        assert_eq!(target.db_name, "payment_gateway_prod");
        assert_eq!(target.db_password, "S3cretDbPass!");
        let mut bad = env.clone();
        bad.remove("PG_DB_NAME");
        assert!(Target::from_env(&bad).is_err());
        bad.insert("PG_DB_NAME".to_owned(), "db".to_owned());
        bad.insert("PGBOUNCER_PORT".to_owned(), "nope".to_owned());
        assert!(Target::from_env(&bad).is_err());
    }

    #[test]
    fn a_database_url_password_is_accepted_when_the_key_is_absent() {
        let env = crate::stress::env::parse_env(
            "PG_DB_NAME=\"db\"\nDATABASE_URL=\"postgresql://user:p%40ss@127.0.0.1:6432/db\"\n",
        );
        let target = Target::from_env(&env).expect("target");
        assert_eq!(target.db_password, "p%40ss");
    }

    #[test]
    fn outcomes_and_daemon_lines_are_parsed() {
        let output = "x\nservices: pg-core-back=started, pgbouncer=reloaded, redis=unchanged\nbackup daemon started -> /run\n";
        assert_eq!(
            parse_outcomes(output),
            vec![
                ("pg-core-back".to_owned(), "started".to_owned()),
                ("pgbouncer".to_owned(), "reloaded".to_owned()),
                ("redis".to_owned(), "unchanged".to_owned()),
            ]
        );
        assert_eq!(parse_daemon_outcome(output), Some("started".to_owned()));
        assert_eq!(parse_daemon_outcome("nothing"), None);
        assert_eq!(parse_outcomes("nothing"), Vec::new());
    }

    #[test]
    fn snapshots_compare_only_the_bounce_keys() {
        let before = parse_snapshot(
            "pg_start=1\npg_pending_restart=0\npgbouncer=a\nminio=b\npg-backup-daemon=c\nnginx=d\nredis_run_id=r\n",
        );
        let mut after = before.clone();
        after.pg_start = "2".to_owned();
        after.nginx = "changed".to_owned();
        assert_eq!(diff_snapshots(&before, &after), vec!["pg_start"]);
        assert!(diff_snapshots(&before, &before).is_empty());
        assert_eq!(before.backup_daemon, "c");
        assert_eq!(before.bounce_values().len(), 5);
    }

    #[test]
    fn pm2_output_is_reduced_to_pg_apps() {
        let output = r#"banner
[{"name":"pg-core-back","pm2_env":{"status":"online"}},{"name":"other","pm2_env":{"status":"online"}},{"name":"pg-admin-back","pm2_env":{"status":"stopped"}}]
"#;
        assert_eq!(
            parse_pm2_apps(output),
            "pg-admin-back:stopped,pg-core-back:online"
        );
        assert_eq!(parse_pm2_apps("no json"), "");
    }

    #[test]
    fn intensity_budgets_and_randomness_are_deterministic() {
        let mut opts = options();
        opts.intensity = 2.0;
        opts.budget_factor = 1.5;
        let mut transport = FakeTransport::clean_noop();
        let mut ctx = StressContext::new(opts, &mut transport);
        assert_eq!(ctx.scale(3), 6);
        assert_eq!(ctx.scale(0), 1);
        assert_eq!(ctx.budget(10.0), Duration::from_secs(15));
        let first = ctx.random();
        let mut second_transport = FakeTransport::clean_noop();
        let mut again = StressContext::new(options(), &mut second_transport);
        assert_eq!(first, again.random());
        assert!(ctx.pick_index(3) < 3);
        assert_eq!(ctx.pick_index(0), 0);
    }

    #[test]
    fn a_deploy_upload_parses_outcomes_and_writes_a_redacted_log() {
        let dir = std::env::temp_dir().join(format!(
            "pgctl-stress-context-{}-{}",
            std::process::id(),
            crate::util::now_unix()
        ));
        let mut opts = options();
        opts.work_dir = dir.clone();
        let mut transport = FakeTransport::clean_noop();
        let uploads = transport.uploads();
        let mut ctx = StressContext::new(opts, &mut transport);
        let run = ctx.deploy(DeployOptions::new("noop-1"));
        assert!(run.ok, "{run:?}");
        assert_eq!(run.outcomes.len(), 4);
        assert!(run.bounced.is_empty());
        assert_eq!(run.slow_commands, 0);
        assert!(run.log_file.is_some());
        let uploads = uploads.lock().expect("uploads");
        assert_eq!(uploads.len(), 1);
        assert!(uploads[0].0.ends_with("noop-1.env"));
        let log = std::fs::read_to_string(run.log_file.expect("log")).expect("log");
        assert!(log.contains("Deployment complete."));
        assert!(!log.contains("S3cretDbPass!"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_transport_failure_is_a_failed_deploy_not_a_panic() {
        struct Broken;
        impl StressTransport for Broken {
            fn exec(
                &mut self,
                _script: &str,
                _privileged: bool,
                _timeout: Duration,
            ) -> Result<crate::ssh::CommandOutput, String> {
                Err("ssh connection lost S3cretDbPass!".to_owned())
            }
            fn upload(&mut self, _remote: &str, _mode: u32, _data: &[u8]) -> Result<(), String> {
                Err("upload failed".to_owned())
            }
            fn start_db_load(
                &mut self,
                _spec: &DbLoadSpec,
            ) -> Result<Box<dyn crate::stress::LoadHandle>, String> {
                Err("no load".to_owned())
            }
            fn start_http_probe(
                &mut self,
                _urls: &[String],
                _interval: Duration,
            ) -> Result<Box<dyn crate::stress::transport::ProbeHandle>, String> {
                Err("no probe".to_owned())
            }
            fn start_payment_load(
                &mut self,
                _spec: &crate::stress::PaymentLoadSpec,
            ) -> Result<Box<dyn crate::stress::PaymentLoadHandle>, String> {
                Err("no payments".to_owned())
            }
        }
        let mut transport = Broken;
        let mut ctx = StressContext::new(options(), &mut transport);
        let run = ctx.deploy(DeployOptions::new("broken"));
        assert!(!run.ok);
        assert_eq!(run.code, None);
        assert!(run.output.contains("***"), "{}", run.output);
        assert!(!run.output.contains("S3cretDbPass!"));
    }
}
