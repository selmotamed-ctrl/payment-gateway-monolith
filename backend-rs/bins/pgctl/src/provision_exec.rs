//! D5 provisioner executor.
//!
//! Consumes the pure [`ProvisionPlan`] produced by `pgctl provision plan` and converges one host
//! at a time over the D1 runner (host-key pinning, sudo on stdin, hash-verified uploads,
//! timeouts, redaction). The contract the planner established (chapter 7 §9):
//!
//! - every step carries a stable `idempotency_check`; the executor stores it in a marker file
//!   beside the managed state and skips the step when the marker still matches, so a converged
//!   host reports "nothing to do";
//! - no secret value is ever part of a plan: file content carries `{{secret:<name>}}` and SQL
//!   uses psql variables (`:'name'`). The executor resolves them from a 0600 store read by the
//!   operator, injects SQL variables into the private script (never argv), and fails closed when
//!   a name is missing or a placeholder was left behind;
//! - every remote command is `bash -euo pipefail` (or `sudo -S` with the password on stdin);
//! - a failing step stops the host and the whole run: storage provisioning is ordered, and
//!   carrying on after a half-applied PostgreSQL step is worse than stopping.
//!
//! `StepKind::Probe` steps are advisory facts (memory, io_uring, existing cluster): their exit
//! status never blocks convergence and their value is reported. Reload/restart is encoded in the
//! plan's own `apply-<component>` scripts, which is why the executor never invents a service
//! action; `ProvisionStep::restart` is reported so an operator can see why a step existed.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::time::Duration;

use pg_deploy_plan::storage::render::shell_quote;
use pg_deploy_plan::storage::{
    ProvisionHost, ProvisionPlan, ProvisionStep, ProvisionTarget, RestartPolicy, StepApply,
    StepKind, UnitAction, VerifyExpect, VerifySpec,
};

use crate::ssh::{CommandOutput, RemoteRunner};
use crate::util;

/// Default per-step timeout (chapter 7 §5).
pub const DEFAULT_STEP_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Where convergence markers live on the target host.
pub const MARKER_ROOT: &str = "/var/lib/pgctl/state/provision";

/// How a run behaves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyOptions {
    /// Report what would change without touching the host.
    pub dry_run: bool,
    /// Per-command timeout.
    pub timeout: Duration,
}

impl Default for ApplyOptions {
    fn default() -> Self {
        Self {
            dry_run: false,
            timeout: DEFAULT_STEP_TIMEOUT,
        }
    }
}

/// What happened on one host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostReport {
    /// Node id.
    pub host: String,
    /// Steps applied in this run.
    pub changed: Vec<String>,
    /// Steps whose marker already matched.
    pub skipped: Vec<String>,
    /// Steps that would change (`dry_run`).
    pub would_change: Vec<String>,
    /// Advisory probe values (`probe-memory` -> `31`).
    pub facts: Vec<(String, String)>,
    /// Restart policies requested by the steps that changed, for the operator log.
    pub restarts: Vec<String>,
}

impl HostReport {
    /// True when nothing was written.
    #[must_use]
    pub fn is_converged(&self) -> bool {
        self.changed.is_empty() && self.would_change.is_empty()
    }
}

/// The precise step that failed. Messages name secrets, never echo values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepFailure {
    /// Node id.
    pub host: String,
    /// Step id.
    pub step: String,
    /// Redacted reason.
    pub message: String,
}

impl fmt::Display for StepFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} on {}: {}",
            self.step, self.host, self.message
        )
    }
}

impl std::error::Error for StepFailure {}

/// Failure to resolve or use a secret. Never carries a value.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SecretError {
    /// A referenced name is not in the store.
    Missing(String),
    /// Several referenced names are not in the store.
    MissingMany(Vec<String>),
    /// A `{{secret:` placeholder was not closed.
    MalformedPlaceholder,
    /// A value would break out of a psql `\set` line.
    UnsafeValue(String),
    /// The store is group/world readable.
    InsecurePermissions(String),
    /// The store could not be read or parsed.
    Store(String),
}

impl fmt::Display for SecretError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(name) => write!(
                formatter,
                "secret '{name}' is not in the secrets store; add it with `pgctl secrets set`"
            ),
            Self::MissingMany(names) => write!(
                formatter,
                "secrets are not in the store: {}",
                names.join(", ")
            ),
            Self::MalformedPlaceholder => {
                formatter.write_str("a {{secret:...}} placeholder is not closed")
            }
            Self::UnsafeValue(name) => write!(
                formatter,
                "secret '{name}' contains a newline and cannot be used in a psql variable"
            ),
            Self::InsecurePermissions(path) => write!(
                formatter,
                "{path} must be mode 0600 (not readable by group/others)"
            ),
            Self::Store(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for SecretError {}

/// Secret values, keyed case-insensitively (`PG_DB_PASSWORD` and `pg_db_password` are one name).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Secrets {
    values: BTreeMap<String, String>,
}

impl Secrets {
    /// Build from a parsed `NAME=value` map.
    #[must_use]
    pub fn from_map(map: &BTreeMap<String, String>) -> Self {
        let mut values = BTreeMap::new();
        for (name, value) in map {
            let key = name.trim().to_ascii_lowercase();
            if key.is_empty() || value.trim().is_empty() {
                continue;
            }
            values.insert(key, value.clone());
        }
        Self { values }
    }

    /// Read a `NAME=value` file. Refuses group/world-readable files.
    #[allow(dead_code)]
    pub fn load(path: &Path) -> Result<Self, SecretError> {
        let metadata = std::fs::metadata(path)
            .map_err(|error| SecretError::Store(format!("{}: {error}", path.display())))?;
        if !metadata.is_file() {
            return Err(SecretError::Store(format!(
                "{} is not a regular file",
                path.display()
            )));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o077 != 0 {
                return Err(SecretError::InsecurePermissions(path.display().to_string()));
            }
        }
        let map = pg_deploy_config::parse_env_file(path)
            .map_err(|error| SecretError::Store(format!("{}: {error}", path.display())))?;
        Ok(Self::from_map(&map))
    }

    /// Look a name up (case-insensitive). Values are never logged by this type.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        let key = name.trim().to_ascii_lowercase();
        if let Some(value) = self.values.get(&key) {
            return Some(value.as_str());
        }
        // Registered cross-crate aliases (`pgw_owner_password` is the owner password stored as
        // `PG_DB_PASSWORD`, ...): the store keeps one value per secret, not one per spelling.
        pg_deploy_config::secrets_registry::aliases_for(&key)
            .iter()
            .find_map(|alias| self.values.get(&alias.to_ascii_lowercase()))
            .map(String::as_str)
    }

    /// Number of values (for the operator summary; names are not printed).
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// True when the store carries nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

/// Side effects the executor needs. Implemented by [`RemoteActuator`] over the SSH runner and by
/// the tests with an in-memory host.
pub trait Actuator {
    /// Read a marker file (empty when it does not exist).
    fn read_marker(&mut self, path: &str) -> Result<String, String>;
    /// Upload a file with a mode and verify its hash remotely.
    fn write_file(&mut self, path: &str, mode: u32, data: &[u8]) -> Result<(), String>;
    /// Run a bash script (`privileged` = through sudo).
    fn exec(
        &mut self,
        script: &str,
        privileged: bool,
        timeout: Duration,
    ) -> Result<CommandOutput, String>;

    /// Persist the convergence marker (a hash and a path, never a secret).
    fn write_marker(&mut self, path: &str, check: &str) -> Result<(), String> {
        let directory = path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("/tmp");
        let script = format!(
            "install -d -m 0755 {dir} && printf '%s\\n' {value} > {path}",
            dir = shell_quote(directory),
            value = shell_quote(check),
            path = shell_quote(path)
        );
        let output = self.exec(&script, true, Duration::from_secs(120))?;
        if output.success() {
            Ok(())
        } else {
            Err(format!(
                "cannot write convergence marker {path} (status {})",
                output.status
            ))
        }
    }
}

/// [`Actuator`] over the D1 SSH runner.
pub struct RemoteActuator<'a> {
    runner: &'a mut RemoteRunner,
}

impl<'a> RemoteActuator<'a> {
    /// Wrap a connected runner.
    #[must_use]
    pub fn new(runner: &'a mut RemoteRunner) -> Self {
        Self { runner }
    }
}

impl Actuator for RemoteActuator<'_> {
    fn read_marker(&mut self, path: &str) -> Result<String, String> {
        let script = format!("cat {path} 2>/dev/null || true", path = shell_quote(path));
        self.runner
            .run_privileged_checked(&script, Duration::from_secs(120))
            .map_err(|error| error.to_string())
    }

    fn write_file(&mut self, path: &str, mode: u32, data: &[u8]) -> Result<(), String> {
        self.runner
            .upload(path, mode, data)
            .map_err(|error| error.to_string())
    }

    fn exec(
        &mut self,
        script: &str,
        privileged: bool,
        timeout: Duration,
    ) -> Result<CommandOutput, String> {
        let result = if privileged {
            self.runner.run_privileged(script, timeout)
        } else {
            self.runner.run_script(script, timeout)
        };
        result.map_err(|error| error.to_string())
    }
}

/// Root-only directory for secret-bearing step scripts (tmpfs, removed after each run).
pub const SECRET_SCRIPT_DIR: &str = "/run/pgctl";

/// Marker path of one step on one host.
#[must_use]
pub fn marker_path(target: ProvisionTarget, host: &str, step: &str) -> String {
    format!(
        "{MARKER_ROOT}/{}/{}/{}.check",
        util::sanitize_component(target.as_str()),
        util::sanitize_component(host),
        util::sanitize_component(step)
    )
}

/// Replace every `{{secret:<name>}}` in a rendered file with the stored value.
///
/// Fails closed: an unknown name or an unclosed placeholder is an error, so a plan can never be
/// applied with a placeholder written to disk.
///
/// `{{scram:<name>}}` renders the deterministic SCRAM-SHA-256 verifier of that secret
/// ([`crate::scram::verifier`]), the same string the role SQL stores in `pg_authid`, so PgBouncer
/// can pass SCRAM logins through.
pub fn resolve_placeholders(text: &str, secrets: &Secrets) -> Result<String, SecretError> {
    const SECRET: &str = "{{secret:";
    const SCRAM: &str = "{{scram:";
    const CLOSE: &str = "}}";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let next_secret = rest.find(SECRET).map(|index| (index, SECRET, false));
        let next_scram = rest.find(SCRAM).map(|index| (index, SCRAM, true));
        let next = match (next_secret, next_scram) {
            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
            (a, b) => a.or(b),
        };
        let Some((start, open, scram)) = next else {
            break;
        };
        out.push_str(&rest[..start]);
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(CLOSE) else {
            return Err(SecretError::MalformedPlaceholder);
        };
        let name = after[..end].trim();
        match secrets.get(name) {
            Some(value) if scram => out.push_str(&crate::scram::verifier(value, name)),
            Some(value) => out.push_str(value),
            None => return Err(SecretError::Missing(name.to_owned())),
        }
        rest = &after[end + CLOSE.len()..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Verify that every referenced name exists before any remote work starts.
pub fn ensure_secrets(names: &[String], secrets: &Secrets) -> Result<(), SecretError> {
    let mut missing: Vec<String> = names
        .iter()
        .filter(|name| secrets.get(name).is_none())
        .cloned()
        .collect();
    missing.sort();
    missing.dedup();
    match missing.len() {
        0 => Ok(()),
        1 => Err(SecretError::Missing(missing.remove(0))),
        _ => Err(SecretError::MissingMany(missing)),
    }
}

/// Every secret a plan needs, deduplicated.
#[must_use]
pub fn plan_secret_refs(plan: &ProvisionPlan) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for host in &plan.hosts {
        for step in &host.steps {
            let refs = match &step.apply {
                StepApply::WriteFile(file) => &file.secret_refs,
                StepApply::RunScript(script) => &script.secret_refs,
                StepApply::Sql(sql) => &sql.secret_refs,
                _ => continue,
            };
            names.extend(refs.iter().cloned());
        }
    }
    names.sort();
    names.dedup();
    names
}

/// Reload/restart bookkeeping shared by both executors.
///
/// A daemon apply step (`Service` with a restart policy: `apply-cluster`, `apply-pgbouncer`,
/// `apply-redis`, `apply-nginx`) must run whenever one of the input steps before it (config file,
/// TLS material, unit) has a different desired state than when the daemon was last applied, even if
/// that input was written by an earlier, interrupted run. Its marker therefore also hashes the
/// desired state of those inputs. Helper `Service` steps (daemon-reload, ownership) re-run whenever
/// an input changed in this run.
#[derive(Debug, Default)]
pub(crate) struct ApplyInputs {
    digest: String,
    changed_this_run: bool,
}

pub(crate) fn is_daemon_apply(step: &ProvisionStep) -> bool {
    step.kind == StepKind::Service && step.restart != RestartPolicy::None
}

impl ApplyInputs {
    /// The marker value a step must match to be skipped.
    pub(crate) fn expected(&self, step: &ProvisionStep, base: String) -> String {
        if is_daemon_apply(step) {
            format!(
                "{base}:inputs={}",
                util::sha256_bytes(self.digest.as_bytes())
            )
        } else {
            base
        }
    }

    /// Whether a `Service` helper step must run although its marker is current.
    pub(crate) fn forced(&self, step: &ProvisionStep) -> bool {
        self.changed_this_run && step.kind == StepKind::Service
    }

    /// Record a step after it ran (`ran = true`) or was skipped.
    ///
    /// `credential_bound` marks a step whose effective marker includes uploaded credential bytes
    /// (for example the Fake Rails TLS verify step). Its marker must feed the dependent daemon's
    /// input digest even when the step itself has `RestartPolicy::None`, otherwise rotated TLS
    /// certificates would be written to disk but Nginx would never reload them.
    pub(crate) fn observe(
        &mut self,
        step: &ProvisionStep,
        expected: &str,
        ran: bool,
        credential_bound: bool,
    ) {
        if is_daemon_apply(step) {
            self.digest.clear();
            if ran {
                self.changed_this_run = false;
            }
        } else if (step.restart != RestartPolicy::None && step.kind != StepKind::Service)
            || credential_bound
        {
            self.digest.push_str(expected);
            self.digest.push('\n');
            if ran {
                self.changed_this_run = true;
            }
        }
    }
}

/// Apply one host's plan.
pub fn apply_host(
    plan: &ProvisionPlan,
    host: &ProvisionHost,
    actuator: &mut dyn Actuator,
    secrets: &Secrets,
    options: &ApplyOptions,
) -> Result<HostReport, StepFailure> {
    let mut report = HostReport {
        host: host.id.clone(),
        ..HostReport::default()
    };
    let mut inputs = crate::provision_exec::ApplyInputs::default();
    for step in &host.steps {
        let marker = marker_path(plan.target, &host.id, &step.id);
        let expected =
            marker_check(step, secrets).map_err(|message| failure(host, step, message))?;
        let expected = inputs.expected(step, expected);
        let current = actuator
            .read_marker(&marker)
            .map_err(|message| failure(host, step, message))?;
        let forced = inputs.forced(step);
        if current.trim() == expected && !forced {
            inputs.observe(step, &expected, false, false);
            report.skipped.push(step.id.clone());
            continue;
        }
        // A probe is a read-only fact: it never blocks convergence and is re-read every run.
        if step.kind == StepKind::Probe {
            if let StepApply::Verify(spec) = &step.apply {
                if !options.dry_run {
                    let output = actuator
                        .exec(&spec.command, true, options.timeout)
                        .map_err(|message| failure(host, step, message))?;
                    let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                    report.facts.push((step.id.clone(), value));
                }
            }
            continue;
        }
        if options.dry_run {
            report.would_change.push(step.id.clone());
            continue;
        }
        run_step(host, step, actuator, secrets, options)
            .map_err(|message| failure(host, step, message))?;
        actuator
            .write_marker(&marker, &expected)
            .map_err(|message| failure(host, step, message))?;
        if step.restart != RestartPolicy::None {
            report
                .restarts
                .push(format!("{}: {}", step.id, restart_label(step.restart)));
        }
        inputs.observe(step, &expected, true, false);
        report.changed.push(step.id.clone());
    }
    Ok(report)
}

/// Every secret a step references (sorted and deduplicated).
fn step_secret_refs(step: &ProvisionStep) -> Vec<String> {
    let mut names: Vec<String> = match &step.apply {
        StepApply::WriteFile(file) => file.secret_refs.clone(),
        StepApply::RunScript(script) => script.secret_refs.clone(),
        StepApply::Sql(sql) => sql.secret_refs.clone(),
        _ => Vec::new(),
    };
    names.sort();
    names.dedup();
    names
}

/// The convergence marker value of a step.
///
/// A step that references secrets hashes the resolved values into its marker: changing a password,
/// a KMS key or an S3 key re-runs the step (and re-writes the file) instead of leaving a stale
/// secret on the host. Only a SHA-256 digest is stored; a value is never written to a marker.
pub(crate) fn marker_check(step: &ProvisionStep, secrets: &Secrets) -> Result<String, String> {
    let refs = step_secret_refs(step);
    if refs.is_empty() {
        return Ok(step.idempotency_check.clone());
    }
    let mut material = step.idempotency_check.clone();
    // Bump when placeholder resolution or apply semantics change what lands on disk (v2: `{{scram:}}`
    // verifiers and
    // the `<name>_scram` psql variables; v3: dependent daemon reloads), so hosts converged by an
    // older pgctl re-apply the step.
    material.push_str("\0resolver=v3");
    for name in &refs {
        let value = secrets
            .get(name)
            .ok_or_else(|| SecretError::Missing(name.clone()).to_string())?;
        material.push('\0');
        material.push_str(name);
        material.push('\0');
        material.push_str(value);
    }
    Ok(format!(
        "{}:{}",
        step.idempotency_check,
        util::sha256_bytes(material.as_bytes())
    ))
}

fn failure(host: &ProvisionHost, step: &ProvisionStep, message: impl Into<String>) -> StepFailure {
    StepFailure {
        host: host.id.clone(),
        step: step.id.clone(),
        message: message.into(),
    }
}

fn restart_label(policy: RestartPolicy) -> &'static str {
    match policy {
        RestartPolicy::None => "nothing",
        RestartPolicy::Reload => "reload",
        RestartPolicy::RestartIfChanged => "restart if changed",
        RestartPolicy::Restart => "restart",
    }
}

pub(crate) fn run_step(
    host: &ProvisionHost,
    step: &ProvisionStep,
    actuator: &mut dyn Actuator,
    secrets: &Secrets,
    options: &ApplyOptions,
) -> Result<(), String> {
    match &step.apply {
        StepApply::Packages { debian, arch } => {
            let script = packages_script(debian, arch);
            run_checked(actuator, &script, true, options).map(|_| ())
        }
        StepApply::WriteFile(file) => {
            ensure_secrets(&file.secret_refs, secrets).map_err(|error| error.to_string())?;
            let content =
                resolve_placeholders(&file.content, secrets).map_err(|error| error.to_string())?;
            actuator.write_file(&file.path, file.mode, content.as_bytes())?;
            let script = ownership_script(file);
            run_checked(actuator, &script, true, options).map(|_| ())
        }
        StepApply::RunScript(script) => {
            ensure_secrets(&script.secret_refs, secrets).map_err(|error| error.to_string())?;
            let text =
                resolve_placeholders(&script.script, secrets).map_err(|error| error.to_string())?;
            if script.secret_refs.is_empty() {
                return run_checked(actuator, &text, script.privileged, options).map(|_| ());
            }
            // A resolved secret must never be an argv element (`bash -c <script>` is visible in
            // `ps` to every local user): ship the script as a root-only file over stdin, run it
            // and remove it. Secret-bearing scripts therefore always run privileged.
            let path = format!(
                "{SECRET_SCRIPT_DIR}/{}-{}.sh",
                util::sanitize_component(&step.id),
                &util::sha256_bytes(text.as_bytes())[..16]
            );
            actuator.write_file(&path, 0o700, text.as_bytes())?;
            let quoted = shell_quote(&path);
            let wrapper = format!("rc=0\nbash {quoted} || rc=$?\nrm -f {quoted}\nexit $rc");
            run_checked(actuator, &wrapper, true, options).map(|_| ())
        }
        StepApply::Sql(sql) => {
            ensure_secrets(&sql.secret_refs, secrets).map_err(|error| error.to_string())?;
            run_sql(host, sql, actuator, secrets, options)
        }
        StepApply::Systemd { unit, action } => {
            let command = systemd_command(unit, *action);
            run_checked(actuator, &command, true, options).map(|_| ())
        }
        StepApply::Verify(spec) => run_verify(actuator, spec, options),
    }
}

fn run_checked(
    actuator: &mut dyn Actuator,
    script: &str,
    privileged: bool,
    options: &ApplyOptions,
) -> Result<String, String> {
    // Provisioning steps are idempotent (files, packages, role SQL, service actions), so a
    // transient SSH/sudo hiccup must not abort a whole deployment. Retry only the known
    // transient signatures, never a real command failure.
    let mut attempt = 0u8;
    loop {
        match actuator.exec(script, privileged, options.timeout) {
            Ok(output) if output.success() => {
                return Ok(String::from_utf8_lossy(&output.stdout)
                    .trim_end()
                    .to_owned());
            }
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                if attempt < 2 && transient_failure(&stderr) {
                    attempt += 1;
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
                let last = stderr.lines().last().unwrap_or("").trim();
                return if last.is_empty() {
                    Err(format!("command failed with status {}", output.status))
                } else {
                    Err(format!(
                        "command failed with status {}: {}",
                        output.status, last
                    ))
                };
            }
            Err(message) => {
                if attempt < 2 && transient_failure(&message) {
                    attempt += 1;
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
                return Err(message);
            }
        }
    }
}

/// Transient SSH/sudo symptoms that are safe to retry for an idempotent step.
fn transient_failure(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("sudo: timed out")
        || lower.contains("connection reset")
        || lower.contains("broken pipe")
        || lower.contains("connection closed")
        || lower.contains("session closed")
}

fn packages_script(debian: &[String], arch: &[String]) -> String {
    let mut script = String::from("set -euo pipefail\n");
    let debian_list = debian.join(" ");
    let arch_list = arch.join(" ");
    script.push_str("if command -v dpkg >/dev/null 2>&1; then\n");
    if debian.is_empty() {
        script.push_str("  :\n");
    } else {
        script.push_str("  missing=\"\"\n");
        script.push_str("  for p in ");
        script.push_str(&debian_list);
        script.push_str("; do dpkg -s \"$p\" >/dev/null 2>&1 || missing=\"$missing $p\"; done\n");
        script.push_str("  if [ -n \"$missing\" ]; then\n");
        script.push_str("    DEBIAN_FRONTEND=noninteractive apt-get update -qq\n");
        script.push_str("    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends $missing\n");
        script.push_str("  fi\n");
    }
    script.push_str("elif command -v pacman >/dev/null 2>&1; then\n");
    if arch.is_empty() {
        script.push_str("  :\n");
    } else {
        script.push_str("  missing=\"\"\n");
        script.push_str("  for p in ");
        script.push_str(&arch_list);
        script.push_str("; do pacman -Q \"$p\" >/dev/null 2>&1 || missing=\"$missing $p\"; done\n");
        script.push_str("  if [ -n \"$missing\" ]; then\n");
        script.push_str("    pacman -Sy --noconfirm --needed $missing\n");
        script.push_str("  fi\n");
    }
    script
        .push_str("else\n  echo 'no supported package manager (dpkg/pacman)' >&2\n  exit 3\nfi\n");
    script
}

fn ownership_script(file: &pg_deploy_plan::storage::FileSpec) -> String {
    let owner = format!("{}:{}", file.owner, file.group);
    let mode = format!("{:o}", file.mode);
    let mut script = String::from("set -euo pipefail\n");
    script.push_str("chown ");
    script.push_str(&shell_quote(&owner));
    script.push(' ');
    script.push_str(&shell_quote(&file.path));
    script.push('\n');
    script.push_str("chmod ");
    script.push_str(&mode);
    script.push(' ');
    script.push_str(&shell_quote(&file.path));
    script.push('\n');
    script.push_str("test \"$(stat -c '%a' ");
    script.push_str(&shell_quote(&file.path));
    script.push_str(")\" = ");
    script.push_str(&shell_quote(&mode));
    script.push('\n');
    script
}

fn systemd_command(unit: &str, action: UnitAction) -> String {
    match action {
        UnitAction::DaemonReload => "systemctl daemon-reload".to_owned(),
        UnitAction::EnableNow => format!("systemctl enable --now {}", shell_quote(unit)),
        UnitAction::Start => format!("systemctl start {}", shell_quote(unit)),
        UnitAction::Reload => format!("systemctl reload {}", shell_quote(unit)),
        UnitAction::Restart => format!("systemctl restart {}", shell_quote(unit)),
        UnitAction::DisableNow => format!("systemctl disable --now {}", shell_quote(unit)),
    }
}

fn run_verify(
    actuator: &mut dyn Actuator,
    spec: &VerifySpec,
    options: &ApplyOptions,
) -> Result<(), String> {
    let output = actuator.exec(&spec.command, true, options.timeout)?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    match &spec.expect {
        VerifyExpect::ExitZero => {
            if output.status == 0 {
                Ok(())
            } else {
                Err(format!("verification failed with status {}", output.status))
            }
        }
        VerifyExpect::Equals { value } => {
            if stdout.trim() == value.trim() {
                Ok(())
            } else {
                Err(format!(
                    "expected {:?}, got {:?}",
                    value.trim(),
                    stdout.trim()
                ))
            }
        }
        VerifyExpect::Contains { value } => {
            if stdout.contains(value) {
                Ok(())
            } else {
                Err(format!("output does not contain {:?}", value))
            }
        }
    }
}

fn run_sql(
    host: &ProvisionHost,
    sql: &pg_deploy_plan::storage::SqlSpec,
    actuator: &mut dyn Actuator,
    secrets: &Secrets,
    options: &ApplyOptions,
) -> Result<(), String> {
    // `\set` lines keep every value out of argv and out of the plan: only the file carries them.
    let mut script_text = String::from(
        "\\set ON_ERROR_STOP on\n-- managed by pgctl: values injected from the secret store\n",
    );
    for name in &sql.secret_refs {
        let value = secrets
            .get(name)
            .ok_or_else(|| SecretError::Missing(name.clone()).to_string())?;
        if value.contains('\n') || value.contains('\r') {
            return Err(SecretError::UnsafeValue(name.clone()).to_string());
        }
        script_text.push_str("\\set ");
        script_text.push_str(name);
        script_text.push(' ');
        script_text.push_str(&psql_literal(value));
        script_text.push('\n');
        // `<name>_scram`: the deterministic verifier login roles store, identical to the
        // PgBouncer userlist entry (`{{scram:<name>}}`).
        script_text.push_str("\\set ");
        script_text.push_str(name);
        script_text.push_str("_scram ");
        script_text.push_str(&psql_literal(&crate::scram::verifier(value, name)));
        script_text.push('\n');
    }
    script_text.push_str(&sql.content);

    let parent = sql
        .path
        .rsplit_once('/')
        .map(|(dir, _)| dir.to_owned())
        .unwrap_or_else(|| "/tmp".to_owned());
    let prepare = format!(
        "install -d -m 0700 -o postgres -g postgres {dir}",
        dir = shell_quote(&parent)
    );
    run_checked(actuator, &prepare, true, options)?;
    actuator.write_file(&sql.path, sql.mode, script_text.as_bytes())?;

    let mut run = String::from("set -euo pipefail\ntrap ");
    run.push_str(&shell_quote(&format!("rm -f {}", sql.path)));
    run.push_str(" EXIT\nchown postgres:postgres ");
    run.push_str(&shell_quote(&sql.path));
    run.push('\n');
    run.push_str("sudo -u postgres psql -X -q -v ON_ERROR_STOP=1 -h /var/run/postgresql -p ");
    run.push_str(&host.port.to_string());
    run.push_str(" -d ");
    run.push_str(&shell_quote(&sql.database));
    run.push_str(" -f ");
    run.push_str(&shell_quote(&sql.path));
    run.push('\n');
    run_checked(actuator, &run, true, options).map(|_| ())
}

/// psql single-quoted literal for a `\set` value (quotes and backslashes escaped, no newlines).
fn psql_literal(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('\'', "''");
    format!("'{escaped}'")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_plan::storage::{
        load_storage_file, plan_storage, ProvisionMode, ProvisionPlan, ProvisionTarget,
    };

    /// An in-memory host: markers, uploaded files and every command are recorded.
    #[derive(Default)]
    struct FakeHost {
        markers: BTreeMap<String, String>,
        files: BTreeMap<String, Vec<u8>>,
        commands: Vec<(String, bool)>,
        failing: Option<String>,
    }

    impl Actuator for FakeHost {
        fn read_marker(&mut self, path: &str) -> Result<String, String> {
            Ok(self.markers.get(path).cloned().unwrap_or_default())
        }

        fn write_marker(&mut self, path: &str, check: &str) -> Result<(), String> {
            self.markers.insert(path.to_owned(), check.to_owned());
            Ok(())
        }

        fn write_file(&mut self, path: &str, _mode: u32, data: &[u8]) -> Result<(), String> {
            self.files.insert(path.to_owned(), data.to_vec());
            Ok(())
        }

        fn exec(
            &mut self,
            script: &str,
            privileged: bool,
            _timeout: Duration,
        ) -> Result<CommandOutput, String> {
            self.commands.push((script.to_owned(), privileged));
            if let Some(marker) = &self.failing {
                if script.contains(marker.as_str()) {
                    return Ok(CommandOutput {
                        status: 1,
                        stdout: Vec::new(),
                        stderr: b"boom".to_vec(),
                    });
                }
            }
            // The plan's verification steps read psql output (`SHOW ssl`, `SHOW io_method`);
            // answer them like a healthy cluster so the test exercises convergence, not psql.
            let stdout = if script.contains("SHOW ssl") {
                b"on\n".to_vec()
            } else if script.contains("SHOW io_method") {
                b"worker\n".to_vec()
            } else if script.contains("SHOW data_checksums") {
                b"on\n".to_vec()
            } else if script.contains("pg_controldata") {
                b"1\n".to_vec()
            } else if script.contains("pg_roles") {
                // owner + runtime login + group + replication role.
                b"4\n".to_vec()
            } else {
                Vec::new()
            };
            Ok(CommandOutput {
                status: 0,
                stdout,
                stderr: Vec::new(),
            })
        }
    }

    const DOCUMENT: &str = r#"
version = 1
[deployment]
environment = "test"
[[hosts]]
name = "db-1"
address = "10.0.0.21"
private_ip = "10.0.0.21"
roles = ["pg-primary", "pgbouncer", "audit-db", "log-db"]
[database]
mode = "managed"
host = "10.0.0.21"
owner_password = "secret:pg_db_password"
app_password = "secret:pg_app_password"
replication_password = "secret:pg_replication_password"
pgbouncer = true
tls = true
[storage.postgres]
ram_gb = 16
[storage.audit]
owner_password = "secret:pgw_owner_password"
writer_password = "secret:audit_writer_password"
[storage.log]
owner_password = "secret:pgw_owner_password"
writer_password = "secret:log_writer_password"
"#;

    fn plan(target: ProvisionTarget) -> ProvisionPlan {
        let loaded = load_storage_file_from(DOCUMENT).expect("document");
        plan_storage(&loaded.0, &loaded.1, target, ProvisionMode::Update)
    }

    fn load_storage_file_from(
        text: &str,
    ) -> Result<
        (
            pg_deploy_config::PgctlConfig,
            pg_deploy_plan::storage::StorageOverrides,
        ),
        String,
    > {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        let path = dir.path().join("pgctl.toml");
        std::fs::write(&path, text).map_err(|error| error.to_string())?;
        let loaded = load_storage_file(&path).map_err(|error| error.to_string())?;
        Ok((loaded.config, loaded.overrides))
    }

    fn secrets() -> Secrets {
        let mut map = BTreeMap::new();
        for name in [
            "pg_db_password",
            "pg_app_password",
            "pg_replication_password",
            "pgw_owner_password",
            "audit_writer_password",
            "log_writer_password",
            "redis_core_password",
            "redis_password",
        ] {
            map.insert(name.to_owned(), format!("value-of-{name}"));
        }
        Secrets::from_map(&map)
    }

    #[test]
    fn the_postgres_plan_converges_then_reports_nothing_to_do() {
        let plan = plan(ProvisionTarget::Postgres);
        assert_eq!(plan.error_count(), 0, "{:?}", plan.findings);
        let host = &plan.hosts[0];
        let mut host_actuator = FakeHost::default();
        let options = ApplyOptions::default();

        let first =
            apply_host(&plan, host, &mut host_actuator, &secrets(), &options).expect("first apply");
        assert!(!first.changed.is_empty(), "{first:?}");
        assert!(first.skipped.is_empty());
        assert_eq!(host_actuator.markers.len(), first.changed.len());

        let second = apply_host(&plan, host, &mut host_actuator, &secrets(), &options)
            .expect("second apply");
        let probes = host
            .steps
            .iter()
            .filter(|step| step.kind == StepKind::Probe)
            .count();
        assert!(second.changed.is_empty(), "{second:?}");
        assert_eq!(second.skipped.len(), host.steps.len() - probes);

        // Files never keep a placeholder, and a rendered config keeps its owner/mode contract.
        for (path, bytes) in &host_actuator.files {
            let text = String::from_utf8_lossy(bytes);
            assert!(!text.contains("{{secret:"), "{path} kept a placeholder");
        }
        assert!(host_actuator
            .commands
            .iter()
            .any(|(script, _)| script.contains("chown")));
    }

    #[test]
    fn a_missing_secret_fails_closed_before_any_upload() {
        let plan = plan(ProvisionTarget::Postgres);
        let host = &plan.hosts[0];
        let mut host_actuator = FakeHost::default();
        let failure = apply_host(
            &plan,
            host,
            &mut host_actuator,
            &Secrets::default(),
            &ApplyOptions::default(),
        )
        .expect_err("missing secrets must stop the run");
        assert!(
            failure.message.contains("pg_db_password")
                || failure.message.contains("pg_replication_password")
                || failure.message.contains("pg_app_password"),
            "{failure}"
        );
        assert!(
            !host_actuator
                .files
                .keys()
                .any(|path| path.ends_with("bootstrap.sql")),
            "the SQL step must not upload without its secrets"
        );
    }

    #[test]
    fn a_failing_step_names_the_host_and_step_and_stops() {
        let plan = plan(ProvisionTarget::Postgres);
        let host = &plan.hosts[0];
        let mut host_actuator = FakeHost {
            failing: Some("apt-get install".to_owned()),
            ..FakeHost::default()
        };
        let failure = apply_host(
            &plan,
            host,
            &mut host_actuator,
            &secrets(),
            &ApplyOptions::default(),
        )
        .expect_err("failure must stop");
        assert_eq!(failure.host, "db-1");
        assert!(failure.message.contains("status 1"), "{failure}");
        // The failing step never records a marker, and nothing after it runs.
        let failed_marker = marker_path(plan.target, &host.id, &failure.step);
        assert!(!host_actuator.markers.contains_key(&failed_marker));
    }

    #[test]
    fn dry_run_touches_nothing() {
        let plan = plan(ProvisionTarget::Postgres);
        let host = &plan.hosts[0];
        let mut host_actuator = FakeHost::default();
        let options = ApplyOptions {
            dry_run: true,
            ..ApplyOptions::default()
        };
        let report =
            apply_host(&plan, host, &mut host_actuator, &secrets(), &options).expect("dry run");
        let probes = host
            .steps
            .iter()
            .filter(|step| step.kind == StepKind::Probe)
            .count();
        assert!(report.changed.is_empty());
        assert_eq!(report.would_change.len(), host.steps.len() - probes);
        assert!(host_actuator.markers.is_empty());
        assert!(host_actuator.files.is_empty());
        assert!(host_actuator.commands.is_empty());
    }

    #[test]
    fn sql_values_become_psql_variables_not_argv() {
        let plan = plan(ProvisionTarget::Postgres);
        let host = &plan.hosts[0];
        let mut host_actuator = FakeHost::default();
        apply_host(
            &plan,
            host,
            &mut host_actuator,
            &secrets(),
            &ApplyOptions::default(),
        )
        .expect("apply");
        let sql_path = host_actuator
            .files
            .keys()
            .find(|path| path.ends_with("bootstrap.sql"))
            .expect("bootstrap sql uploaded");
        let text = String::from_utf8_lossy(&host_actuator.files[sql_path]);
        assert!(text.contains("\\set pg_db_password 'value-of-pg_db_password'"));
        assert!(text.contains("\\set pg_db_password_scram 'SCRAM-SHA-256$4096:"));
        assert!(text.contains(":'pg_db_password_scram'"));
        assert!(!text.contains("value-of-pg_db_password'\n\\set pg_db_password_scram 'value"));
        // psql is invoked with `-f <path>`: the value is never an argv element. Probe commands
        // (`SHOW ssl`, etc.) also contain `psql`, so select the bootstrap run specifically.
        let run = host_actuator
            .commands
            .iter()
            .find(|(script, _)| script.contains("psql") && script.contains(" -f "))
            .expect("bootstrap psql runs");
        assert!(run.0.contains(" -f "));
        assert!(!run.0.contains("value-of-pg_db_password"));
        assert!(host_actuator
            .commands
            .iter()
            .all(|(script, _)| !script.contains("value-of-pg_db_password")));
    }

    #[test]
    fn plan_secret_refs_are_the_union_of_step_requirements() {
        let plan = plan(ProvisionTarget::Postgres);
        let refs = plan_secret_refs(&plan);
        assert!(refs.contains(&"pg_db_password".to_owned()));
        assert!(refs.contains(&"pg_replication_password".to_owned()));
        // `pgw_owner_password` belongs to the audit/log plan, not the PostgreSQL plan.
        assert!(!refs.contains(&"pgw_owner_password".to_owned()));
    }

    #[test]
    fn placeholder_resolution_is_strict() {
        let mut map = BTreeMap::new();
        map.insert("token".to_owned(), "abc".to_owned());
        let secrets = Secrets::from_map(&map);
        assert_eq!(
            resolve_placeholders("a {{secret:token}} b", &secrets).expect("resolve"),
            "a abc b"
        );
        assert_eq!(
            resolve_placeholders("plain", &secrets).expect("resolve"),
            "plain"
        );
        assert_eq!(
            resolve_placeholders("{{secret:token", &secrets).expect_err("unclosed"),
            SecretError::MalformedPlaceholder
        );
        assert_eq!(
            resolve_placeholders("{{secret:nope}}", &secrets).expect_err("missing"),
            SecretError::Missing("nope".to_owned())
        );
    }

    #[test]
    fn a_secrets_file_must_not_be_group_readable() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("secrets.env");
        std::fs::write(&path, "pg_db_password=abc\n").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("mode");
            let error = Secrets::load(&path).expect_err("world readable");
            assert!(matches!(error, SecretError::InsecurePermissions(_)));
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("mode");
        }
        let secrets = Secrets::load(&path).expect("load");
        assert_eq!(secrets.get("PG_DB_PASSWORD"), Some("abc"));
        assert_eq!(secrets.get("pg_db_password"), Some("abc"));
    }

    #[test]
    fn marker_paths_are_stable_and_safe() {
        assert_eq!(
            marker_path(ProvisionTarget::Postgres, "db-1", "postgresql-conf"),
            "/var/lib/pgctl/state/provision/postgres/db-1/postgresql-conf.check"
        );
        let hostile = marker_path(ProvisionTarget::AuditLog, "../etc", "a b");
        assert!(hostile.starts_with("/var/lib/pgctl/state/provision/audit-log/"));
        assert!(!hostile.contains("/etc/"), "{hostile}");
        assert!(hostile.ends_with("/a-b.check"), "{hostile}");
    }

    #[test]
    fn secret_bearing_scripts_never_reach_argv() {
        let plan = plan(ProvisionTarget::Pgbouncer);
        let host = &plan.hosts[0];
        let mut host_actuator = FakeHost::default();
        apply_host(
            &plan,
            host,
            &mut host_actuator,
            &secrets(),
            &ApplyOptions::default(),
        )
        .expect("apply");
        for (command, _) in &host_actuator.commands {
            assert!(
                !command.contains("value-of-"),
                "a resolved secret reached a command line: {command}"
            );
        }
        assert!(host_actuator
            .files
            .keys()
            .any(|path| path.starts_with(SECRET_SCRIPT_DIR)));
    }

    #[test]
    fn a_daemon_apply_step_reruns_when_an_input_drifted_in_an_earlier_run() {
        let plan = plan(ProvisionTarget::Postgres);
        let host = &plan.hosts[0];
        let mut host_actuator = FakeHost::default();
        let options = ApplyOptions::default();
        apply_host(&plan, host, &mut host_actuator, &secrets(), &options).expect("first");
        let apply = host
            .steps
            .iter()
            .find(|step| is_daemon_apply(step))
            .expect("apply step")
            .id
            .clone();

        // An interrupted older run wrote the new config but never applied the daemon: the apply
        // marker still carries the previous inputs digest.
        let apply_marker = marker_path(plan.target, &host.id, &apply);
        host_actuator
            .markers
            .insert(apply_marker, "sha256:older:inputs=stale".to_owned());
        let second =
            apply_host(&plan, host, &mut host_actuator, &secrets(), &options).expect("second");
        assert_eq!(second.changed, vec![apply]);

        // Converged: nothing runs.
        let third =
            apply_host(&plan, host, &mut host_actuator, &secrets(), &options).expect("third");
        assert!(third.changed.is_empty(), "{:?}", third.changed);
    }

    #[test]
    fn a_changed_render_reruns_only_that_step() {
        let plan = plan(ProvisionTarget::Postgres);
        let host = &plan.hosts[0];
        let mut host_actuator = FakeHost::default();
        let options = ApplyOptions::default();
        apply_host(&plan, host, &mut host_actuator, &secrets(), &options).expect("first");

        // Divergence: the postgresql.conf marker no longer matches (someone edited the file).
        let path = marker_path(plan.target, &host.id, "postgresql-conf");
        host_actuator
            .markers
            .insert(path, "sha256:stale:/etc/x".to_owned());
        let second =
            apply_host(&plan, host, &mut host_actuator, &secrets(), &options).expect("second");
        // The changed config re-runs, and so does the daemon apply step that must reload it.
        assert_eq!(
            second.changed.first().map(String::as_str),
            Some("postgresql-conf")
        );
        for id in second.changed.iter().skip(1) {
            let step = host.steps.iter().find(|step| &step.id == id).expect("step");
            assert_eq!(
                step.kind,
                StepKind::Service,
                "{id} re-ran without a pending change"
            );
        }
        assert!(second.skipped.len() + 6 >= host.steps.len());
    }

    #[test]
    fn a_rotated_secret_reruns_its_step_and_never_reaches_the_marker() {
        let plan = plan(ProvisionTarget::Postgres);
        let host = &plan.hosts[0];
        let mut host_actuator = FakeHost::default();
        let options = ApplyOptions::default();
        let first =
            apply_host(&plan, host, &mut host_actuator, &secrets(), &options).expect("first");
        assert!(!first.changed.is_empty());

        // Same document, new password value: the SQL step that carries `pg_db_password` re-runs.
        let mut rotated = BTreeMap::new();
        for name in [
            "pg_db_password",
            "pg_app_password",
            "pg_replication_password",
            "pgw_owner_password",
            "audit_writer_password",
            "log_writer_password",
            "redis_core_password",
            "redis_password",
        ] {
            let value = if name == "pg_db_password" {
                "rotated-pg-db-password".to_owned()
            } else {
                format!("value-of-{name}")
            };
            rotated.insert(name.to_owned(), value);
        }
        let second = apply_host(
            &plan,
            host,
            &mut host_actuator,
            &Secrets::from_map(&rotated),
            &options,
        )
        .expect("second");
        assert!(
            second.changed.contains(&"roles-databases".to_owned()),
            "{second:?}"
        );
        assert!(!second.changed.contains(&"postgresql-conf".to_owned()));
        // Markers carry a digest, never the value.
        for check in host_actuator.markers.values() {
            assert!(
                !check.contains("rotated-pg-db-password"),
                "a secret value reached a marker"
            );
        }
    }

    #[test]
    fn packages_script_batches_missing_pacman_packages_once() {
        let script = packages_script(
            &["nginx".to_owned()],
            &["nginx".to_owned(), "certbot".to_owned()],
        );
        assert!(script.contains("missing=\"\""));
        assert!(script.contains("pacman -Q \"$p\" >/dev/null 2>&1 || missing=\"$missing $p\""));
        assert!(script.contains(
            "if [ -n \"$missing\" ]; then\n    pacman -Sy --noconfirm --needed $missing\n  fi"
        ));
    }
}
