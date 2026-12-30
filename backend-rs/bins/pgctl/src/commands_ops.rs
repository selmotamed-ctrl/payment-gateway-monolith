//! Host enrolment, service installation, route-table/worker rendering and pushing (D1-T02, D1-T03,
//! D2-T02).
//!
//! Everything that touches a host is a [`Step`] list first: `pgctl` prints the exact steps by
//! default and only opens SSH with `--execute`. Credentials are delivered by systemd
//! `LoadCredential=` (AD-13); the sudo password comes from an environment variable, never argv.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use pg_deploy_config::{Host, ImplKind, PgctlConfig};
use pg_deploy_plan::storage::{
    codes, db_nodes, patroni, plan_storage, HaMode, PatroniAction, ProvisionMode, ProvisionTarget,
    StorageSettings, Topology,
};
use pg_deploy_plan::{
    is_provisioner_managed, plan, route_table_json, workers_json, writable_path, PlannedService,
    WorkerTarget,
};

use crate::cli::{
    Cli, DbActionArgs, DbCommand, EnrolArgs, HostsCommand, PushArgs, ResetHostKeyArgs,
    RouteTableArgs, ServiceCommand, ServiceInstallArgs, WorkersCommand, WorkersHandoverArgs,
};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION};
use crate::ssh::{
    format_host_key_command, host_key_cli_program, reset_host_key_with, CommandOutput, HostKey,
    HostKeyHintContext, HostLock, KnownHosts, RemoteRunner, SshTarget, TransportError,
};
use crate::util;

/// One remote action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Upload `data` to `remote` with `mode`.
    Upload {
        /// Absolute remote path.
        remote: String,
        /// Mode bits.
        mode: u32,
        /// File content.
        data: Vec<u8>,
    },
    /// Run a bash script.
    Script {
        /// Run through sudo.
        privileged: bool,
        /// Script text.
        script: String,
    },
}

/// One installation/push step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// Stable step id.
    pub id: String,
    /// Human description.
    pub description: String,
    /// Action.
    pub action: Action,
}

impl Step {
    fn upload(
        id: &str,
        description: impl Into<String>,
        remote: String,
        mode: u32,
        data: Vec<u8>,
    ) -> Self {
        Self {
            id: id.to_owned(),
            description: description.into(),
            action: Action::Upload { remote, mode, data },
        }
    }

    fn script(id: &str, description: impl Into<String>, privileged: bool, script: String) -> Self {
        Self {
            id: id.to_owned(),
            description: description.into(),
            action: Action::Script { privileged, script },
        }
    }

    /// Dry-run rendering of the action.
    #[must_use]
    pub fn render(&self) -> String {
        match &self.action {
            Action::Upload { remote, mode, data } => {
                format!("upload {} ({} bytes, {:04o})", remote, data.len(), mode)
            }
            Action::Script { privileged, script } => {
                format!("{} {}", if *privileged { "sudo" } else { "bash" }, script)
            }
        }
    }
}

/// One host with its ordered steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostSteps {
    /// Host name from `hosts[]`.
    pub host: String,
    /// Ordered steps.
    pub steps: Vec<Step>,
}

/// One `LoadCredential` file the install step must write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialFile {
    /// File name under `/etc/pg/credentials/<service>/`.
    pub name: String,
    /// Mode (0400).
    pub mode: u32,
    /// Content (certificate, key or secret value). Never printed by `Step::render`.
    pub data: Vec<u8>,
}

/// Steps for installing one Rust service (test-only credential-free form).
#[cfg(test)]
#[must_use]
pub fn install_steps(service: &PlannedService, unit: &str) -> Vec<Step> {
    install_steps_with_credentials(service, unit, &[])
}

/// Steps for installing one Rust service, writing its `LoadCredential` files first.
///
/// systemd refuses to start a unit whose `LoadCredential=` path is missing, so the credentials are
/// uploaded (0400, root-owned) before `enable --now` and verified after. The caller resolves the
/// bytes from the PKI directory and the secrets store; [`install_steps`] is the credential-free
/// form used by the dry-run tests.
#[cfg(test)]
#[must_use]
pub fn install_steps_with_credentials(
    service: &PlannedService,
    unit: &str,
    credentials: &[CredentialFile],
) -> Vec<Step> {
    install_steps_for_service(service, unit, credentials, None, false, None)
}

/// Steps for installing one Rust service with the document's service account and extras.
///
/// `user` is the service account (`pgbackup`, or `postgres` for the WAL-G backup engine); `None`
/// keeps the runtime default. `s3` extends the backup-daemon launcher with the S3 exports when the
/// daemon is configured for an object store. `config` lets the backup daemon install write its
/// non-secret environment file and full state directory tree (the provision plan writes the same
/// files), so a fresh `pgctl service install` starts a working daemon.
#[must_use]
pub fn install_steps_for_service(
    service: &PlannedService,
    unit: &str,
    credentials: &[CredentialFile],
    user: Option<&str>,
    s3: bool,
    config: Option<&PgctlConfig>,
) -> Vec<Step> {
    let name = &service.name;
    let unit_path = format!("/etc/systemd/system/{}.service", service.systemd_unit);
    let mut steps = vec![
        Step::script(
            "create-config-dir",
            format!("create /etc/pg/{name}"),
            true,
            format!("install -d -m 0750 /etc/pg/{name}"),
        ),
        Step::script(
            "create-credentials-dir",
            format!("create /etc/pg/credentials/{name} (LoadCredential source)"),
            true,
            format!("install -d -m 0700 /etc/pg/credentials/{name}"),
        ),
    ];
    if let Some(cfg) = config {
        if let Some(user_script) = pg_deploy_plan::systemd::ensure_service_user_script(name, user) {
            steps.push(Step::script(
                "create-service-user",
                format!("ensure service user for {name}"),
                true,
                user_script,
            ));
        }
        if !is_backup_daemon(name) {
            let desired = plan(cfg);
            let resources = pg_deploy_plan::resources::ResourcePlan::compute(
                cfg,
                &std::collections::BTreeMap::new(),
            );
            let env_map = pg_deploy_plan::service_env::render_service_env_map(
                cfg,
                &desired,
                service,
                &resources,
                pg_deploy_plan::service_env::EnvTargetMode::RemoteSystemd,
                env!("CARGO_PKG_VERSION"),
                "unknown",
            );
            let env_text = pg_deploy_plan::service_env::render_config_env_text(&env_map);
            let env_path = format!("/etc/pg/{name}/config.env");
            steps.push(Step::upload(
                "upload-config-env",
                format!("upload {env_path} (non-secret runtime environment, 0640)"),
                env_path,
                0o640,
                env_text.into_bytes(),
            ));
        }
    }
    if is_backup_daemon(name) {
        steps.extend(backup_daemon_extra_steps(
            config,
            name,
            user,
            s3,
            service.port,
        ));
    }
    if let Some(writable) = writable_path(name) {
        let owner = user
            .map(|user| format!(" -o {user} -g {user}"))
            .unwrap_or_default();
        steps.push(Step::script(
            "create-state-dir",
            format!(
                "create {writable}{}",
                if user.is_some() {
                    " (service-owned)"
                } else {
                    ""
                }
            ),
            true,
            format!("install -d -m 0750{owner} {writable}"),
        ));
    }
    steps.push(Step::upload(
        "upload-unit",
        format!("upload {unit_path}"),
        unit_path,
        0o644,
        unit.as_bytes().to_vec(),
    ));
    for credential in credentials {
        let remote = format!("/etc/pg/credentials/{name}/{}", credential.name);
        steps.push(Step::upload(
            "upload-credential",
            format!("upload {remote} (LoadCredential {})", credential.name),
            remote,
            credential.mode,
            credential.data.clone(),
        ));
    }
    if !credentials.is_empty() {
        steps.push(Step::script(
            "verify-credentials",
            "verify every LoadCredential file exists, is root-owned and is not group/world readable",
            true,
            credential_check_script(name, credentials),
        ));
    }
    steps.push(Step::script(
        "daemon-reload",
        "systemctl daemon-reload",
        true,
        "systemctl daemon-reload".to_owned(),
    ));
    steps.push(Step::script(
        "enable-start",
        format!("systemctl enable --now {}", service.systemd_unit),
        true,
        format!("systemctl enable --now {}", service.systemd_unit),
    ));
    steps.push(Step::script(
        "is-active",
        format!("systemctl is-active --quiet {}", service.systemd_unit),
        true,
        format!("systemctl is-active --quiet {}", service.systemd_unit),
    ));
    steps.push(Step::script(
        "verify-state",
        "read ActiveState/NRestarts",
        true,
        format!(
            "systemctl show --property=ActiveState,NRestarts --value {}",
            service.systemd_unit
        ),
    ));
    steps
}

/// True for the backup daemon and any suffixed instance of it.
fn is_backup_daemon(service_name: &str) -> bool {
    service_name.starts_with(pg_deploy_plan::backup_daemon::SERVICE_NAME)
}

/// Launcher and `ExecStart` drop-in the backup daemon needs beside its unit.
///
/// `pgctl provision --target backup-daemon` writes both; a fresh `pgctl service install` must write
/// the same files or the daemon starts without `BACKUP_ENCRYPTION_KEY_HEX`, the TLS paths and the
/// S3 keys that live in `$CREDENTIALS_DIRECTORY`.
#[must_use]
pub fn backup_daemon_extra_steps(
    config: Option<&PgctlConfig>,
    _service_name: &str,
    user: Option<&str>,
    s3: bool,
    port: u16,
) -> Vec<Step> {
    use pg_deploy_plan::backup_daemon::{
        render_dirs_script, render_env_file, render_launcher_script_for_with_s3,
        render_launcher_script_with_s3, render_service_account_script_for, render_unit_dropin,
        ENV_PATH, LAUNCHER_PATH, SERVICE_USER, UNIT_DROPIN_DIR, UNIT_DROPIN_PATH,
    };
    let launcher_dir = LAUNCHER_PATH
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or("/usr/local/libexec");
    let user = user.unwrap_or(SERVICE_USER);
    let mut steps = vec![
        Step::script(
            "create-service-account",
            format!("create the {user} service account (idempotent)"),
            true,
            render_service_account_script_for(user, user),
        ),
        Step::script(
            "create-daemon-dirs",
            "create the daemon state, spool, scratch, env and launcher directories",
            true,
            match config {
                Some(config) => render_dirs_script(config),
                None => format!(
                    "set -eu\ninstall -d -m 0755 -o root -g root {} {}",
                    pg_deploy_plan::storage::render::shell_quote(UNIT_DROPIN_DIR),
                    pg_deploy_plan::storage::render::shell_quote(launcher_dir)
                ),
            },
        ),
    ];
    if let Some(config) = config {
        steps.push(Step::upload(
            "upload-env",
            format!("upload {ENV_PATH} (non-secret daemon environment, 0640)"),
            ENV_PATH.to_owned(),
            0o640,
            render_env_file(config, port).into_bytes(),
        ));
    }
    steps.push(Step::upload(
        "upload-launcher",
        format!("upload {LAUNCHER_PATH} (credential-loading launcher)"),
        LAUNCHER_PATH.to_owned(),
        0o755,
        match config {
            Some(config) => render_launcher_script_for_with_s3(config, s3),
            None => render_launcher_script_with_s3(s3),
        }
        .into_bytes(),
    ));
    steps.push(Step::upload(
        "upload-unit-dropin",
        format!("upload {UNIT_DROPIN_PATH} (ExecStart override)"),
        UNIT_DROPIN_PATH.to_owned(),
        0o644,
        render_unit_dropin().into_bytes(),
    ));
    steps
}

fn credential_check_script(service: &str, credentials: &[CredentialFile]) -> String {
    let mut script = String::from("set -euo pipefail\n");
    for credential in credentials {
        let path = format!("/etc/pg/credentials/{service}/{}", credential.name);
        script.push_str("test -s ");
        script.push_str(&pg_deploy_plan::storage::render::shell_quote(&path));
        script.push_str("\ntest \"$(stat -c '%U:%a' ");
        script.push_str(&pg_deploy_plan::storage::render::shell_quote(&path));
        script.push_str(")\" = \"root:");
        script.push_str(&format!("{:o}", credential.mode));
        script.push_str("\"\n");
    }
    script
}

/// Resolve every `LoadCredential` file of a service from the PKI directory and the secret store.
///
/// Fail closed: a missing certificate, an unmapped credential or an absent secret is an error, so
/// a unit is never installed with a `LoadCredential=` path that systemd cannot read. The list is
/// document-aware: the backup daemon gains its S3 key pair only when an object store is configured
/// ([`pg_deploy_plan::credentials_for_config`]).
pub fn resolve_credentials(
    config: &PgctlConfig,
    service: &str,
    secrets_path: Option<&Path>,
) -> Result<Vec<CredentialFile>, String> {
    let resolved = crate::credential_upload::resolve_service(config, service, secrets_path)?;
    Ok(resolved
        .into_iter()
        .map(|credential| CredentialFile {
            name: credential
                .path
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_owned(),
            mode: credential.mode,
            data: credential.data,
        })
        .collect())
}

/// Service account a planned service runs as, resolved against the document.
///
/// The backup daemon follows the engine (`postgres` for WAL-G, `pgbackup` otherwise); every other
/// Rust service keeps its static runtime account.
#[must_use]
pub fn service_account(config: &PgctlConfig, service: &str) -> Option<&'static str> {
    if service.starts_with(pg_deploy_plan::backup_daemon::SERVICE_NAME) {
        Some(pg_deploy_plan::backup_daemon::service_user(config))
    } else {
        pg_deploy_plan::service_user(service)
    }
}

/// Steps for pushing a rendered artefact to every host that consumes it.
pub fn push_steps(
    config: &PgctlConfig,
    artifact: &str,
    content: &[u8],
) -> Result<Vec<HostSteps>, String> {
    let desired = plan(config);
    let mut hosts: Vec<HostSteps> = Vec::new();
    {
        let mut push_for = |service: &PlannedService, file: &str| {
            let host = service.host.clone();
            let remote = format!("/etc/pg/{}/{file}", service.name);
            let mut steps = vec![Step::upload(
                "upload-artefact",
                format!("upload {remote}"),
                remote,
                0o644,
                content.to_vec(),
            )];
            if service.impl_ == ImplKind::Rs {
                steps.push(Step::script(
                    "reload",
                    format!("reload {}", service.systemd_unit),
                    true,
                    format!(
                        "systemctl reload {} || systemctl restart {}",
                        service.systemd_unit, service.systemd_unit
                    ),
                ));
            }
            match hosts.iter_mut().find(|entry| entry.host == host) {
                Some(entry) => entry.steps.extend(steps),
                None => hosts.push(HostSteps { host, steps }),
            }
        };

        match artifact {
            "route-table" => {
                for service in desired
                    .services
                    .iter()
                    .filter(|service| !service.upstreams.is_empty())
                {
                    push_for(service, "route-table.json");
                }
            }
            "workers" => {
                for service in desired.services.iter().filter(|service| {
                    service.name.starts_with("pg-core-back")
                        || service.name.starts_with("pg-core-sandbox")
                }) {
                    push_for(service, "workers.json");
                }
            }
            other => return Err(format!("unknown artefact '{other}' (route-table|workers)")),
        }
    }
    hosts.sort_by(|left, right| left.host.cmp(&right.host));
    Ok(hosts)
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
}

pub(crate) fn default_known_hosts() -> PathBuf {
    config_home().join("pgctl/known_hosts")
}

fn state_dir(explicit: &Option<PathBuf>) -> PathBuf {
    explicit.clone().unwrap_or_else(|| {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/state"))
            .join("pgctl")
    })
}

fn load_deployment(
    cli: &Cli,
    file: &Option<PathBuf>,
) -> Result<crate::config_load::LoadedDeployment, Report> {
    crate::config_load::load_deployment_source(cli, file.as_deref(), None)
        .map_err(|error| error.into_report())
}

fn load_config(cli: &Cli, file: &Option<PathBuf>) -> Result<PgctlConfig, Report> {
    load_deployment(cli, file).map(|loaded| loaded.config)
}

fn find_host<'a>(config: &'a PgctlConfig, name: &str) -> Result<&'a Host, Report> {
    config
        .hosts
        .iter()
        .find(|host| host.name == name)
        .ok_or_else(|| {
            let known: Vec<&str> = config.hosts.iter().map(|host| host.name.as_str()).collect();
            Report::failure(format!(
                "host '{name}' is not in hosts[] (known: {})",
                known.join(", ")
            ))
        })
}

fn connect(
    config: &PgctlConfig,
    secrets: Option<&crate::secrets::SecretMap>,
    host_name: &str,
    known_hosts: &Path,
    state: &Path,
    sudo_env: &str,
    allow_unpinned: bool,
) -> Result<(RemoteRunner, HostLock, Host), Report> {
    let host = find_host(config, host_name)?.clone();
    let lock =
        HostLock::acquire(state, host_name).map_err(|error| Report::failure(error.to_string()))?;
    let mut known =
        KnownHosts::load(known_hosts).map_err(|error| Report::failure(error.to_string()))?;
    let mut target = SshTarget::from_host(&host);
    if crate::ssh::is_local_host(&target.address) && target.key_path.is_none() {
        target.address = format!("local://{}", target.address);
    }
    let policy = config.deployment.known_hosts_policy;
    let sudo_password = crate::config_load::resolve_sudo_password(&host, secrets, sudo_env);
    let runner =
        RemoteRunner::connect_with_policy(&target, &mut known, policy, sudo_password, |_, _| {
            allow_unpinned || policy == pg_deploy_config::KnownHostsPolicy::Tofu
        })
        .map_err(|error| Report::failure(error.to_string()))?;
    Ok((runner, lock, host))
}

fn apply(runner: &mut RemoteRunner, steps: &[Step]) -> Result<Vec<CommandOutput>, Report> {
    let mut outputs = Vec::new();
    for step in steps {
        match &step.action {
            Action::Upload { remote, mode, data } => runner
                .upload(remote, *mode, data)
                .map_err(|error| Report::failure(format!("{}: {error}", step.description)))?,
            Action::Script { privileged, script } => {
                let output = if *privileged {
                    runner.run_privileged(script, std::time::Duration::from_secs(15 * 60))
                } else {
                    runner.run_script(script, std::time::Duration::from_secs(15 * 60))
                }
                .map_err(|error| Report::failure(format!("{}: {error}", step.description)))?;
                if !output.success() {
                    return Err(Report::failure(format!(
                        "{} failed (status {})",
                        step.description, output.status
                    )));
                }
                outputs.push(output);
            }
        }
    }
    Ok(outputs)
}

/// `pgctl hosts …`.
#[must_use]
pub fn run_hosts(cli: &Cli, command: &HostsCommand) -> Report {
    match command {
        HostsCommand::Enrol(args) => run_enrol(cli, args),
        HostsCommand::Reset(args) => run_reset_host_key(cli, args),
    }
}

fn probe_target_key(target: &SshTarget) -> Result<HostKey, TransportError> {
    if target.is_local() {
        Ok(HostKey::local())
    } else {
        crate::ssh::RusshTransport::probe_server_key(target)
    }
}

fn host_key_hint_source<'a>(
    loaded: &'a crate::config_load::LoadedDeployment,
    known_path: &'a Path,
    default_known: &Path,
    program: &'a str,
) -> HostKeyHintContext<'a> {
    HostKeyHintContext {
        program,
        source_flag: if loaded.is_env_source {
            "--env"
        } else {
            "--file"
        },
        source_path: &loaded.source_path,
        known_hosts_path: (known_path != default_known).then_some(known_path),
    }
}

fn load_state_known_hosts(
    loaded: &crate::config_load::LoadedDeployment,
    explicit_known_hosts: Option<&Path>,
    primary_known_path: &Path,
) -> Result<Option<(PathBuf, KnownHosts)>, Report> {
    if explicit_known_hosts.is_some() {
        return Ok(None);
    }
    let state_path = loaded.state_root.join("known_hosts");
    if state_path == primary_known_path || !state_path.is_file() {
        return Ok(None);
    }
    let store =
        KnownHosts::load(&state_path).map_err(|error| Report::failure(error.to_string()))?;
    Ok(Some((state_path, store)))
}

fn run_enrol(cli: &Cli, args: &EnrolArgs) -> Report {
    let loaded = match load_deployment(cli, &args.file) {
        Ok(loaded) => loaded,
        Err(report) => return report,
    };
    let host = match find_host(&loaded.config, &args.host) {
        Ok(host) => host,
        Err(report) => return report,
    };
    let default_known = default_known_hosts();
    let known_path = args
        .known_hosts
        .clone()
        .unwrap_or_else(|| default_known.clone());
    let mut known = match KnownHosts::load(&known_path) {
        Ok(known) => known,
        Err(error) => return Report::failure(error.to_string()),
    };
    let target = SshTarget::from_host(host);
    let server_key = match probe_target_key(&target) {
        Ok(key) => key,
        Err(error) => return Report::failure(error.to_string()),
    };
    let program = host_key_cli_program();
    let ctx = host_key_hint_source(&loaded, &known_path, &default_known, &program);
    match reset_host_key_with(
        &server_key,
        &mut known,
        &target.endpoint(),
        args.fingerprint.as_deref(),
        args.yes,
    ) {
        Ok((previous, key)) => {
            if cli.json {
                return Report::ok(vec![serde_json::json!({
                    "host": target.name,
                    "endpoint": target.endpoint(),
                    "algorithm": key.algorithm,
                    "previous_fingerprint": previous,
                    "fingerprint": key.fingerprint,
                    "known_hosts": [known_path.display().to_string()],
                    "confirmed": true,
                })
                .to_string()]);
            }
            Report::ok(vec![
                format!("{} ({})", target.name, target.endpoint()),
                format!("algorithm   {}", key.algorithm),
                format!("fingerprint {}", key.fingerprint),
                format!("pinned in   {}", known_path.display()),
            ])
        }
        Err(TransportError::HostKeyUnknown { fingerprint }) => {
            let cmd =
                format_host_key_command("enrol", &ctx, &target.name, &["--fingerprint", &fingerprint]);
            let mut report = Report {
                exit: EXIT_PRECONDITION,
                stdout: vec![format!("fingerprint {fingerprint}")],
                stderr: vec![format!(
                    "compare this fingerprint with the host console (ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub), then run: {cmd}"
                )],
            };
            if cli.json {
                report.stdout = vec![serde_json::json!({
                    "host": target.name,
                    "endpoint": target.endpoint(),
                    "fingerprint": fingerprint,
                    "confirmed": false,
                    "command": cmd,
                })
                .to_string()];
            }
            report
        }
        Err(TransportError::HostKeyMismatch { expected, actual }) => Report::failure(format!(
            "expected fingerprint {expected}, but server presented {actual}; known_hosts was not modified. Verify the host fingerprint out of band before pinning."
        )),
        Err(error) => Report::failure(error.to_string()),
    }
}

fn run_reset_host_key(cli: &Cli, args: &ResetHostKeyArgs) -> Report {
    let loaded = match load_deployment(cli, &args.file) {
        Ok(loaded) => loaded,
        Err(report) => return report,
    };
    let host = match find_host(&loaded.config, &args.host) {
        Ok(host) => host,
        Err(report) => return report,
    };
    let default_known = default_known_hosts();
    let known_path = args
        .known_hosts
        .clone()
        .unwrap_or_else(|| default_known.clone());
    let mut known = match KnownHosts::load(&known_path) {
        Ok(known) => known,
        Err(error) => return Report::failure(error.to_string()),
    };
    let mut state_known =
        match load_state_known_hosts(&loaded, args.known_hosts.as_deref(), &known_path) {
            Ok(store) => store,
            Err(report) => return report,
        };
    let target = SshTarget::from_host(host);
    let endpoint = target.endpoint();
    let program = host_key_cli_program();
    let ctx = host_key_hint_source(&loaded, &known_path, &default_known, &program);

    if args.remove_only {
        return run_reset_remove_only(
            cli,
            args,
            &target,
            &endpoint,
            &known_path,
            &mut known,
            state_known.as_mut(),
            &ctx,
        );
    }

    let server_key = match probe_target_key(&target) {
        Ok(key) => key,
        Err(error) => return Report::failure(error.to_string()),
    };
    let previous_state = state_known
        .as_ref()
        .and_then(|(_, store)| store.fingerprint(&endpoint).map(str::to_owned));
    let previous = known
        .fingerprint(&endpoint)
        .map(str::to_owned)
        .or(previous_state);

    match reset_host_key_with(
        &server_key,
        &mut known,
        &endpoint,
        args.fingerprint.as_deref(),
        args.yes,
    ) {
        Ok((primary_previous, key)) => {
            let mut updated = vec![known_path.display().to_string()];
            if let Some((state_path, state_store)) = state_known.as_mut() {
                if state_store.fingerprint(&endpoint).is_some() {
                    state_store.insert(endpoint.clone(), key.fingerprint.clone());
                    if let Err(error) = state_store.save() {
                        return Report::failure(format!(
                            "updated {} but failed to sync {}: {error}",
                            known_path.display(),
                            state_path.display()
                        ));
                    }
                    updated.push(state_path.display().to_string());
                }
            }
            let effective_previous = primary_previous.or(previous);
            if cli.json {
                return Report::ok(vec![serde_json::json!({
                    "host": target.name,
                    "endpoint": endpoint,
                    "algorithm": key.algorithm,
                    "previous_fingerprint": effective_previous,
                    "fingerprint": key.fingerprint,
                    "known_hosts": updated,
                    "confirmed": true,
                })
                .to_string()]);
            }
            let mut lines = vec![format!("{} ({endpoint})", target.name)];
            if let Some(old) = effective_previous {
                lines.push(format!("previous    {old}"));
            }
            lines.push(format!("algorithm   {}", key.algorithm));
            lines.push(format!("fingerprint {}", key.fingerprint));
            for path in updated {
                lines.push(format!("pinned in   {path}"));
            }
            Report::ok(lines)
        }
        Err(TransportError::HostKeyUnknown { fingerprint }) => {
            let cmd =
                format_host_key_command("reset", &ctx, &target.name, &["--fingerprint", &fingerprint]);
            let mut stdout = Vec::new();
            if let Some(old) = &previous {
                stdout.push(format!("previous    {old}"));
            }
            stdout.push(format!("algorithm   {}", server_key.algorithm));
            stdout.push(format!("fingerprint {fingerprint}"));
            let mut report = Report {
                exit: EXIT_PRECONDITION,
                stdout,
                stderr: vec![format!(
                    "compare {fingerprint} with the host console (ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub), then run: {cmd}"
                )],
            };
            if cli.json {
                report.stdout = vec![serde_json::json!({
                    "host": target.name,
                    "endpoint": endpoint,
                    "algorithm": server_key.algorithm,
                    "previous_fingerprint": previous,
                    "fingerprint": fingerprint,
                    "confirmed": false,
                    "command": cmd,
                })
                .to_string()];
            }
            report
        }
        Err(TransportError::HostKeyMismatch { expected, actual }) => Report::failure(format!(
            "expected fingerprint {expected}, but server presented {actual}; known_hosts was not modified. Verify the host fingerprint out of band before re-running."
        )),
        Err(error) => Report::failure(error.to_string()),
    }
}

#[allow(clippy::too_many_arguments)]
fn run_reset_remove_only(
    cli: &Cli,
    args: &ResetHostKeyArgs,
    target: &SshTarget,
    endpoint: &str,
    known_path: &Path,
    known: &mut KnownHosts,
    state_known: Option<&mut (PathBuf, KnownHosts)>,
    ctx: &HostKeyHintContext<'_>,
) -> Report {
    let mut present: Vec<(String, String)> = Vec::new();
    if let Some(fp) = known.fingerprint(endpoint) {
        present.push((known_path.display().to_string(), fp.to_owned()));
    }
    if let Some((state_path, state_store)) = state_known.as_ref() {
        if let Some(fp) = state_store.fingerprint(endpoint) {
            present.push((state_path.display().to_string(), fp.to_owned()));
        }
    }
    if present.is_empty() {
        if cli.json {
            return Report::ok(vec![serde_json::json!({
                "host": target.name,
                "endpoint": endpoint,
                "removed": false,
                "known_hosts": [],
            })
            .to_string()]);
        }
        return Report::ok(vec![format!(
            "no pinned host key for {} ({endpoint})",
            target.name
        )]);
    }
    if let Some(expected) = args.fingerprint.as_deref() {
        if let Some((path, actual)) = present.iter().find(|(_, fp)| fp != expected) {
            return Report::failure(format!(
                "expected pinned fingerprint {expected} in {path}, found {actual}; nothing was removed"
            ));
        }
    } else if !args.yes {
        let cmd = format_host_key_command("reset", ctx, &target.name, &["--remove-only", "--yes"]);
        let mut stdout: Vec<String> = present
            .iter()
            .map(|(path, fp)| format!("pinned      {fp} ({path})"))
            .collect();
        if cli.json {
            stdout = vec![serde_json::json!({
                "host": target.name,
                "endpoint": endpoint,
                "pinned": present.iter().map(|(path, fp)| serde_json::json!({
                    "path": path,
                    "fingerprint": fp,
                })).collect::<Vec<_>>(),
                "removed": false,
                "command": cmd,
            })
            .to_string()];
        }
        return Report {
            exit: EXIT_PRECONDITION,
            stdout,
            stderr: vec![format!(
                "pass --remove-only --fingerprint <OLD> or confirm removal by running: {cmd}"
            )],
        };
    }

    let mut updated = Vec::new();
    let mut removed_fps = Vec::new();
    if let Some(old) = known.remove(endpoint) {
        if let Err(error) = known.save() {
            return Report::failure(error.to_string());
        }
        updated.push(known_path.display().to_string());
        removed_fps.push(old);
    }
    if let Some((state_path, state_store)) = state_known {
        if let Some(old) = state_store.remove(endpoint) {
            if let Err(error) = state_store.save() {
                return Report::failure(format!(
                    "failed to update {}: {error}",
                    state_path.display()
                ));
            }
            updated.push(state_path.display().to_string());
            if !removed_fps.contains(&old) {
                removed_fps.push(old);
            }
        }
    }
    if cli.json {
        return Report::ok(vec![serde_json::json!({
            "host": target.name,
            "endpoint": endpoint,
            "removed": true,
            "removed_fingerprints": removed_fps,
            "known_hosts": updated,
        })
        .to_string()]);
    }
    let mut lines = vec![format!("{} ({endpoint})", target.name)];
    for fp in removed_fps {
        lines.push(format!("removed     {fp}"));
    }
    for path in updated {
        lines.push(format!("updated     {path}"));
    }
    Report::ok(lines)
}

/// `pgctl service …`.
#[must_use]
pub fn run_service(cli: &Cli, command: &ServiceCommand) -> Report {
    match command {
        ServiceCommand::Install(args) => run_service_install(cli, args),
    }
}

fn run_service_install(cli: &Cli, args: &ServiceInstallArgs) -> Report {
    let mut loaded = match crate::config_load::load_deployment_source(
        cli,
        args.file.as_deref(),
        args.secrets.as_deref(),
    ) {
        Ok(loaded) => loaded,
        Err(report) => return report.into_report(),
    };
    let attestation_now = i64::try_from(crate::util::now_unix()).unwrap_or(i64::MAX);
    if let Err(err) = crate::attestation::prepare_loaded(&mut loaded, attestation_now) {
        return Report::failure(crate::redact::redact_line(&format!(
            "testing-server attestation: {err}"
        )));
    }
    let config = loaded.config.clone();
    if !loaded.secrets.is_empty() {
        if let Err(err) = loaded.materialize_state() {
            return Report::failure(crate::redact::redact_line(&err));
        }
    }
    let effective_secrets_path = {
        let state_secrets = loaded.state_root.join("secrets.env");
        if state_secrets.is_file() {
            Some(state_secrets)
        } else {
            args.secrets.clone()
        }
    };
    let desired = plan(&config);
    let Some(service) = desired.service(&args.name) else {
        let names: Vec<&str> = desired
            .services
            .iter()
            .map(|service| service.name.as_str())
            .collect();
        return Report::failure(format!(
            "service '{}' is not in the plan (known: {})",
            args.name,
            names.join(", ")
        ));
    };
    if service.impl_ != ImplKind::Rs {
        return Report::failure(format!(
            "service '{}' is planned as {}; set impl = \"rs\" before installing a Rust unit",
            args.name,
            service.impl_.as_str()
        ));
    }
    if is_provisioner_managed(&args.name) {
        return Report::failure(format!(
            "service '{}' is provisioner-managed; pgctl does not render its unit",
            args.name
        ));
    }
    let unit_credentials =
        match resolve_credentials(&config, &args.name, effective_secrets_path.as_deref()) {
            Ok(credentials) => credentials,
            Err(message) => return Report::failure(message),
        };
    // Fail closed before any connection: systemd refuses a unit whose LoadCredential is missing,
    // so the certificate/secret files are resolved (and refused when absent) here.
    let plan_credentials: Vec<pg_deploy_plan::Credential> =
        pg_deploy_plan::credentials_for_config(&config, &args.name);
    let user = service_account(&config, &args.name);
    let metrics_bind = pg_deploy_plan::metrics_bind_for(&config, &args.name);
    let resources = pg_deploy_plan::resources::ResourcePlan::compute(
        &config,
        &std::collections::BTreeMap::new(),
    );
    let quota = if config.resources.cgroup_limits {
        resources.hosts.get(&service.host).and_then(|h| {
            h.service_quotas
                .iter()
                .find(|q| q.unit_name == service.name)
        })
    } else {
        None
    };
    let unit = pg_deploy_plan::render_systemd_unit_with_options(
        service,
        &pg_deploy_plan::UnitOptions {
            user,
            group: user,
            credentials: Some(plan_credentials.as_slice()),
            metrics_bind: metrics_bind.as_deref(),
            memory_high_mb: quota.map(|q| q.memory_high_mb),
            memory_max_mb: quota.map(|q| q.memory_max_mb),
            cpu_weight: quota.map(|q| q.cpu_weight),
        },
    );
    let s3 = pg_deploy_plan::backup_daemon::s3_credentials_enabled(&config);
    // Every Rust service that declares a writable state directory owns it: Fake Rails writes its
    // SQLite database there, core uses it for runtime state, and the daemons own their folders.
    // Passing the account here also makes `install -d -o <user>` repair a directory left
    // root-owned by an older release.
    let state_user = user;
    let steps = install_steps_for_service(
        service,
        &unit,
        &unit_credentials,
        state_user,
        s3,
        Some(&config),
    );
    let host = service.host.clone();
    if !args.execute {
        let mut lines = vec![format!(
            "install {} on {} ({} steps, {} credential file(s), user {}, dry run)",
            args.name,
            host,
            steps.len(),
            unit_credentials.len(),
            user.unwrap_or("runtime default")
        )];
        for step in &steps {
            lines.push(format!("  {:<20} {}", step.id, step.description));
            lines.push(format!("  {:<20} {}", "", step.render()));
        }
        for credential in &unit_credentials {
            lines.push(format!(
                "  {:<20} /etc/pg/credentials/{}/{} ({:04o}, {} bytes)",
                "credential",
                args.name,
                credential.name,
                credential.mode,
                credential.data.len()
            ));
        }
        return Report::ok(lines);
    }
    let known = args.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let state = state_dir(&args.state_dir);
    let (mut runner, _lock, _host) = match connect(
        &config,
        Some(&loaded.secrets),
        &host,
        &known,
        &state,
        &args.sudo_password_env,
        false,
    ) {
        Ok(connection) => connection,
        Err(report) => return report,
    };
    let result = apply(&mut runner, &steps);
    let result = match result {
        Ok(outputs) => Ok(outputs),
        Err(report) => {
            // Surface why a unit did not become active instead of only "is-active failed".
            let diag = format!(
                "systemctl status {} --no-pager -l 2>&1 | tail -n 30; \
                 journalctl -u {} -n 40 --no-pager 2>&1 | tail -n 40",
                service.systemd_unit, service.systemd_unit
            );
            let mut report = report;
            if let Ok(out) = runner.run_privileged(&diag, std::time::Duration::from_secs(30)) {
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                for line in text.lines().filter(|line| !line.trim().is_empty()) {
                    report.stderr.push(format!("  {line}"));
                }
            }
            Err(report)
        }
    };
    let _ = runner.close();
    match result {
        Ok(outputs) => {
            let verify = outputs
                .last()
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
                .unwrap_or_default();
            if cli.json {
                Report::ok(vec![serde_json::json!({
                    "service": args.name,
                    "host": host,
                    "steps": steps.len(),
                    "verify": verify,
                    "ok": true,
                })
                .to_string()])
            } else {
                Report::ok(vec![
                    format!("installed {} on {}", args.name, host),
                    format!("verify {verify}"),
                ])
            }
        }
        Err(report) => report,
    }
}

fn precondition(message: impl Into<String>) -> Report {
    Report {
        exit: EXIT_PRECONDITION,
        stdout: Vec::new(),
        stderr: vec![message.into()],
    }
}

/// Findings that block a Patroni switchover/failover.
///
/// The storage plan also validates Redis, ClamAV and the audit/log tiers; those are unrelated to
/// the HA action, so they are reported by `provision plan` but do not block `pgctl db`.
const DB_BLOCKING_CODES: &[&str] = &[
    codes::PORT_COLLISION,
    codes::PORT_RANGE,
    codes::POSTGRES_VERSION,
    codes::POSTGRES_RAM,
    codes::POSTGRES_MAX_CONNECTIONS,
    codes::POSTGRES_ROLE,
    codes::POSTGRES_ROLE_DUPLICATE,
    codes::POSTGRES_SLOTS,
    codes::PGBOUNCER_BUDGET,
    codes::INVALID_ADDRESS,
];

fn db_blocking(finding: &pg_deploy_plan::storage::ProvisionFinding) -> bool {
    if !finding.is_error() {
        return false;
    }
    let code = finding.code.as_str();
    code.starts_with("PROVISION_PATRONI_")
        || DB_BLOCKING_CODES.contains(&code)
        || (code == codes::POSTGRES_SECRET_MISSING
            && (finding.path.starts_with("database.")
                || finding.path.starts_with("storage.postgres.")
                || finding.path.starts_with("storage.patroni.")))
        || (code == codes::CONFIG_INVALID
            && (finding.path == "database"
                || finding.path.starts_with("database.")
                || finding.path == "hosts"
                || finding.path.starts_with("hosts[")
                || finding.path.starts_with("tls.pki_")
                || finding.path == "tls.rotate"
                || finding.path == "tls.leaf_days"
                || finding.path == "tls.renew_within_days"))
}

/// `pgctl db …` (D5-T06).
#[must_use]
pub fn run_db(cli: &Cli, command: &DbCommand) -> Report {
    match command {
        DbCommand::Switchover(args) => run_db_action(cli, args, PatroniAction::Switchover),
        DbCommand::Failover(args) => run_db_action(cli, args, PatroniAction::Failover),
    }
}

fn run_db_action(cli: &Cli, args: &DbActionArgs, action: PatroniAction) -> Report {
    let deployment = match load_deployment(cli, &args.file) {
        Ok(deployment) => deployment,
        Err(report) => return report,
    };
    let loaded = deployment.storage_file();
    let settings = StorageSettings::resolve(&loaded.config, &loaded.overrides);
    let topology = Topology::from_config(&loaded.config);
    if settings.postgres.ha != HaMode::Patroni {
        return precondition(format!(
            "db {} requires storage.postgres.ha = \"patroni\" (this document has \"{}\")",
            action.as_str(),
            settings.postgres.ha.as_str()
        ));
    }
    let nodes = db_nodes(&topology);
    if nodes.is_empty() {
        return Report::failure("no database node is planned; add a host with the pg-primary role");
    }
    let requested = patroni::member_name(&args.candidate);
    let Some(candidate) = nodes
        .iter()
        .find(|node| node.id == args.candidate || patroni::member_name(&node.id) == requested)
        .copied()
    else {
        let known = nodes
            .iter()
            .map(|node| node.id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Report::failure(format!(
            "candidate '{}' is not a database node (known: {known})",
            args.candidate
        ));
    };
    let planned_primary_candidate = topology
        .primary
        .as_ref()
        .is_some_and(|primary| primary.id == candidate.id);
    let plan = plan_storage(
        &loaded.config,
        &loaded.overrides,
        ProvisionTarget::Postgres,
        ProvisionMode::Update,
    );
    let errors: Vec<&pg_deploy_plan::storage::ProvisionFinding> = plan
        .findings
        .iter()
        .filter(|finding| db_blocking(finding))
        .collect();
    if !errors.is_empty() {
        let mut report = Report {
            exit: EXIT_FAILURE,
            stdout: Vec::new(),
            stderr: Vec::new(),
        };
        for finding in errors {
            report.stderr.push(finding.to_string());
        }
        report
            .stderr
            .push("the Patroni plan has blocking findings; nothing was changed".to_owned());
        return report;
    }
    let config_path = args
        .config_path
        .clone()
        .unwrap_or_else(|| settings.patroni.patroni_yml());
    let member = patroni::member_name(&candidate.id);
    let command = patroni::patronictl_command(action, &config_path, &member);
    let run_on = match action {
        PatroniAction::Switchover => topology.primary.as_ref().unwrap_or(candidate),
        PatroniAction::Failover => candidate,
    };
    let planned_primary = topology
        .primary
        .as_ref()
        .map_or_else(|| "unknown".to_owned(), |primary| primary.id.clone());
    if !args.execute {
        if cli.json {
            return Report::ok(vec![serde_json::json!({
                "action": action.as_str(),
                "candidate": candidate.id.clone(),
                "member": member,
                "planned_primary": planned_primary,
                "planned_primary_candidate": planned_primary_candidate,
                "host": run_on.id.clone(),
                "command": command,
                "config": config_path,
                "execute": false,
            })
            .to_string()]);
        }
        let preflight = match action {
            PatroniAction::Switchover => {
                "one leader, candidate running, no stopped members (enforced by --execute)"
            }
            PatroniAction::Failover => {
                "candidate running/streaming; the failed leader may be absent (enforced by --execute)"
            }
        };
        let mut lines = vec![
            format!("{} -> {} (dry run)", action.as_str(), candidate.id),
            format!("  planned primary  {planned_primary}"),
            format!(
                "  candidate        {} (member {member}, {})",
                candidate.id, candidate.private_ip
            ),
            format!("  run on           {} ({})", run_on.id, run_on.private_ip),
            format!("  command          {command}"),
            format!("  preflight        {preflight}"),
            "  after            patronictl list (the resulting leader is printed)".to_owned(),
            "  note             no password is printed or passed in argv".to_owned(),
        ];
        if planned_primary_candidate {
            lines.push(
                "  note             candidate is the planned primary; the execute preflight refuses only if it is the current leader"
                    .to_owned(),
            );
        }
        return Report::ok(lines);
    }
    let script = patroni::patronictl_script(action, &config_path, &member);
    let known = args.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let state = state_dir(&args.state_dir);
    let (mut runner, _lock, _host) = match connect(
        &loaded.config,
        Some(&deployment.secrets),
        &run_on.id,
        &known,
        &state,
        &args.sudo_password_env,
        false,
    ) {
        Ok(connection) => connection,
        Err(report) => return report,
    };
    let output = runner.run_privileged(&script, std::time::Duration::from_secs(300));
    let _ = runner.close();
    let output = match output {
        Ok(output) => output,
        Err(error) => {
            return Report::failure(format!(
                "patronictl {} on {}: {error}",
                action.as_str(),
                run_on.id
            ));
        }
    };
    if !output.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let detail = if stderr.is_empty() { stdout } else { stderr };
        return Report::failure(format!(
            "patronictl {} on {} failed (status {}): {detail}",
            action.as_str(),
            run_on.id,
            output.status
        ));
    }
    let mut lines: Vec<String> = Vec::new();
    let mut leader: Option<String> = None;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(value) = trimmed.strip_prefix("leader:") {
            leader = Some(value.trim().to_owned());
        }
        lines.push(trimmed.to_owned());
    }
    if cli.json {
        return Report::ok(vec![serde_json::json!({
            "action": action.as_str(),
            "candidate": candidate.id.clone(),
            "member": member,
            "leader": leader,
            "host": run_on.id.clone(),
            "execute": true,
            "output": lines,
        })
        .to_string()]);
    }
    let mut report = Report::ok(lines);
    if let Some(leader) = leader {
        report.stdout.push(format!("resulting leader: {leader}"));
    }
    report
}

/// `pgctl route-table`.
#[must_use]
pub fn run_route_table(cli: &Cli, args: &RouteTableArgs) -> Report {
    let config = match load_config(cli, &args.file) {
        Ok(config) => config,
        Err(report) => return report,
    };
    let desired = plan(&config);
    let text = match route_table_json(&config, &desired) {
        Ok(text) => text,
        Err(error) => return Report::failure(error.to_string()),
    };
    let out_dir = args.out.clone().unwrap_or_else(|| PathBuf::from("."));
    let path = out_dir.join("route-table.json");
    match util::write_atomic(&path, text.as_bytes(), 0o644) {
        Ok(()) => {
            if cli.json {
                Report::ok(vec![serde_json::json!({
                    "path": path.display().to_string(),
                    "edges": desired.services.iter().filter(|service| !service.upstreams.is_empty()).count(),
                    "pools": desired.core_pools.len(),
                })
                .to_string()])
            } else {
                Report::ok(vec![format!(
                    "wrote {} ({} edge pool(s))",
                    path.display(),
                    desired
                        .services
                        .iter()
                        .filter(|service| !service.upstreams.is_empty())
                        .count()
                )])
            }
        }
        Err(error) => Report::failure(format!("{}: {error}", path.display())),
    }
}

/// `pgctl workers …`.
#[must_use]
pub fn run_workers(cli: &Cli, command: &WorkersCommand) -> Report {
    match command {
        WorkersCommand::Handover(args) => run_workers_handover(cli, args),
    }
}

fn run_workers_handover(cli: &Cli, args: &WorkersHandoverArgs) -> Report {
    let config = match load_config(cli, &args.file) {
        Ok(config) => config,
        Err(report) => return report,
    };
    let Some(target) = WorkerTarget::parse(&args.to) else {
        return Report::usage("--to must be ts or rs");
    };
    let mut scoped = config.clone();
    if !args.workers.is_empty() {
        for worker in &args.workers {
            if !scoped
                .services
                .core
                .workers
                .iter()
                .any(|name| name == worker)
            {
                return Report::failure(format!(
                    "worker '{worker}' is not in services.core.workers"
                ));
            }
        }
        scoped.services.core.workers = args.workers.clone();
    }
    let text = match workers_json(&scoped, target) {
        Ok(text) => text,
        Err(error) => return Report::failure(error.to_string()),
    };
    let out_dir = args.out.clone().unwrap_or_else(|| PathBuf::from("."));
    let path = out_dir.join("workers.json");
    match util::write_atomic(&path, text.as_bytes(), 0o644) {
        Ok(()) => {
            if cli.json {
                Report::ok(vec![serde_json::json!({
                    "path": path.display().to_string(),
                    "target": target.as_str(),
                    "workers": scoped.services.core.workers.len(),
                })
                .to_string()])
            } else {
                Report::ok(vec![format!(
                    "wrote {} ({} worker(s) -> {})",
                    path.display(),
                    scoped.services.core.workers.len(),
                    target.as_str()
                )])
            }
        }
        Err(error) => Report::failure(format!("{}: {error}", path.display())),
    }
}

/// `pgctl push`.
#[must_use]
pub fn run_push(cli: &Cli, args: &PushArgs) -> Report {
    let loaded = match load_deployment(cli, &args.file) {
        Ok(loaded) => loaded,
        Err(report) => return report,
    };
    let config = loaded.config;
    let source_dir = args
        .source_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from("."));
    let file_name = format!("{}.json", args.artifact);
    let path = source_dir.join(&file_name);
    let content = match std::fs::read(&path) {
        Ok(content) => content,
        Err(error) => return Report::failure(format!("{}: {error}", path.display())),
    };
    let hosts = match push_steps(&config, &args.artifact, &content) {
        Ok(hosts) => hosts,
        Err(message) => return Report::failure(message),
    };
    if hosts.is_empty() {
        return Report::failure(format!(
            "{} has no target services for this plan",
            args.artifact
        ));
    }
    if !args.execute {
        let mut lines = vec![format!(
            "push {} to {} host(s) (dry run)",
            args.artifact,
            hosts.len()
        )];
        for host in &hosts {
            lines.push(format!("  {}", host.host));
            for step in &host.steps {
                lines.push(format!("    {:<16} {}", step.id, step.description));
            }
        }
        return Report::ok(lines);
    }
    let known = args.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let state = state_dir(&args.state_dir);
    let mut lines = Vec::new();
    for host in &hosts {
        let (mut runner, _lock, _host) = match connect(
            &config,
            Some(&loaded.secrets),
            &host.host,
            &known,
            &state,
            &args.sudo_password_env,
            false,
        ) {
            Ok(connection) => connection,
            Err(report) => return report,
        };
        let result = apply(&mut runner, &host.steps);
        let _ = runner.close();
        match result {
            Ok(_) => lines.push(format!(
                "{}: {} step(s) applied",
                host.host,
                host.steps.len()
            )),
            Err(report) => return report,
        }
    }
    Report {
        exit: EXIT_OK,
        stdout: lines,
        stderr: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::Parser;
    use pg_deploy_config::{Environment, Host, Role};
    use pg_deploy_plan::render_systemd_unit;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn host(name: &str, role: Role, address: &str) -> Host {
        Host {
            name: name.to_owned(),
            address: address.to_owned(),
            roles: vec![role],
            private_ip: address.to_owned(),
            ssh_user: "deploy".to_owned(),
            ssh_key: Some("~/.ssh/id_ed25519".to_owned()),
            ..Host::default()
        }
    }

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            host("core-1", Role::Core, "10.0.0.11"),
            host("admin-1", Role::Admin, "10.0.0.30"),
            host("merchant-1", Role::Merchant, "10.0.0.40"),
            host("checkout-1", Role::Checkout, "10.0.0.50"),
        ];
        config.services.core.implementation = ImplKind::Both;
        config.services.object_storage.enabled = true;
        config
    }

    #[test]
    fn install_steps_cover_unit_credentials_and_verification() {
        let config = config();
        let desired = plan(&config);
        let service = desired.service("pg-core-back-rs").expect("rust core");
        let unit = render_systemd_unit(service);
        let steps = install_steps(service, &unit);
        let ids: Vec<&str> = steps.iter().map(|step| step.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "create-config-dir",
                "create-credentials-dir",
                "create-state-dir",
                "upload-unit",
                "daemon-reload",
                "enable-start",
                "is-active",
                "verify-state"
            ]
        );
        assert!(unit
            .contains("LoadCredential=tls-ca:/etc/pg/credentials/pg-core-back-rs/internal-ca.crt"));
        assert!(unit.contains("LoadCredential=KMS_MASTER_KEY"));
        let upload = steps
            .iter()
            .find(|step| step.id == "upload-unit")
            .expect("upload");
        assert!(
            matches!(&upload.action, Action::Upload { remote, mode, .. } if remote == "/etc/systemd/system/pg-core-back-rs.service" && *mode == 0o644)
        );
        assert!(steps.iter().any(|step| {
            step.render()
                .contains("systemctl enable --now pg-core-back-rs")
        }));
    }

    #[test]
    fn push_steps_target_the_right_hosts_and_are_deterministic() {
        let config = config();
        let routes = push_steps(&config, "route-table", b"{}").expect("routes");
        assert_eq!(routes.len(), 3);
        assert!(routes.iter().all(|host| host.host != "core-1"));
        let workers = push_steps(&config, "workers", b"{}").expect("workers");
        assert_eq!(workers.len(), 1);
        assert_eq!(workers[0].host, "core-1");
        // Both Live core impls get a reload in coexistence plus the mandatory Sandbox core
        // (upload + reload each for Rust; TS core gets an upload only).
        assert_eq!(
            workers[0].steps.len(),
            6,
            "TS upload + Rust upload/reload + Sandbox upload/reload"
        );
        let again = push_steps(&config, "route-table", b"{}").expect("routes");
        assert_eq!(routes, again);
        assert!(push_steps(&config, "nope", b"{}").is_err());
    }

    #[test]
    fn push_rejects_an_unknown_plan_target() {
        let mut config = config();
        config.hosts.clear();
        assert!(push_steps(&config, "route-table", b"{}")
            .expect("steps")
            .is_empty());
        assert!(push_steps(&config, "nope", b"{}").is_err());
    }

    #[test]
    fn route_table_and_workers_commands_write_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config_path = dir.path().join("pgctl.toml");
        std::fs::write(
            &config_path,
            toml::to_string_pretty(&config()).expect("toml"),
        )
        .expect("config");
        let out = dir.path().join("out");
        std::fs::create_dir_all(&out).expect("out");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "route-table",
            "--file",
            config_path.to_str().unwrap_or_default(),
            "--out",
            out.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, 0, "{report:?}");
        let routes = std::fs::read_to_string(out.join("route-table.json")).expect("routes");
        assert!(routes.contains("pg-admin-back"));

        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "workers",
            "handover",
            "--file",
            config_path.to_str().unwrap_or_default(),
            "--to",
            "rs",
            "--out",
            out.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, 0, "{report:?}");
        let workers = std::fs::read_to_string(out.join("workers.json")).expect("workers");
        assert!(workers.contains("\"target\": \"rs\""));
    }

    #[test]
    fn push_is_a_dry_run_and_names_the_edge_hosts() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config_path = dir.path().join("pgctl.toml");
        std::fs::write(
            &config_path,
            toml::to_string_pretty(&config()).expect("toml"),
        )
        .expect("config");
        std::fs::write(dir.path().join("route-table.json"), "{}").expect("artefact");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "push",
            "--file",
            config_path.to_str().unwrap_or_default(),
            "--artifact",
            "route-table",
            "--source-dir",
            dir.path().to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, 0, "{report:?}");
        let text = report.stdout.join("\n");
        assert!(text.contains("admin-1"));
        assert!(text.contains("merchant-1"));
        assert!(text.contains("checkout-1"));
        assert!(!text.contains("core-1"));
    }

    #[test]
    fn service_install_prints_steps_without_connecting() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = config();
        config.services.object_storage.implementation = ImplKind::Rs;
        config
            .hosts
            .push(host("obj-1", Role::ObjectStorage, "10.0.0.60"));
        // The install resolves the LoadCredential files before it prints anything.
        let pki = dir.path().join("pki");
        std::fs::create_dir_all(&pki).expect("pki");
        for file in [
            "internal-ca.crt",
            "object-storage-daemon.crt",
            "object-storage-daemon.key",
            "crl.pem",
        ] {
            std::fs::write(pki.join(file), format!("fixture {file}")).expect("pki file");
        }
        config.tls.pki_dir = pki.display().to_string();
        let secrets = dir.path().join("secrets.env");
        crate::util::write_atomic(
            &secrets,
            b"OBJECT_STORAGE_KEK_KEYRING=fixture-kek-Qm7vR2xL9pT4\n",
            0o600,
        )
        .expect("secrets");
        let config_path = dir.path().join("pgctl.toml");
        std::fs::write(&config_path, toml::to_string_pretty(&config).expect("toml"))
            .expect("config");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "service",
            "install",
            "--file",
            config_path.to_str().unwrap_or_default(),
            "pg-object-storage-daemon",
            "--secrets",
            secrets.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, 0, "{report:?}");
        let text = report.stdout.join("\n");
        assert!(text.contains("create-credentials-dir"));
        assert!(text.contains("upload-credential"));
        assert!(text.contains("LoadCredential"));
        assert!(text.contains("systemctl enable --now pg-object-storage-daemon"));
        assert!(text.contains("dry run"));
        // Values never appear, only names and sizes.
        assert!(!text.contains("fixture-kek"));
    }

    #[test]
    fn service_install_fails_closed_without_credentials() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = config();
        config.services.object_storage.implementation = ImplKind::Rs;
        config
            .hosts
            .push(host("obj-1", Role::ObjectStorage, "10.0.0.60"));
        config.tls.pki_dir = dir.path().join("missing-pki").display().to_string();
        let config_path = dir.path().join("pgctl.toml");
        std::fs::write(&config_path, toml::to_string_pretty(&config).expect("toml"))
            .expect("config");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "service",
            "install",
            "--file",
            config_path.to_str().unwrap_or_default(),
            "pg-object-storage-daemon",
            "--execute",
        ]));
        assert_eq!(report.exit, 1, "{report:?}");
        assert!(report.stderr.join("\n").contains("pgctl pki issue"));
    }

    #[test]
    fn service_install_refuses_a_typescript_service() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config_path = dir.path().join("pgctl.toml");
        let mut cfg = config();
        cfg.services.edges.implementation = pg_deploy_config::ImplKind::Ts;
        std::fs::write(&config_path, toml::to_string_pretty(&cfg).expect("toml")).expect("config");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "service",
            "install",
            "--file",
            config_path.to_str().unwrap_or_default(),
            "pg-admin-back",
        ]));
        assert_eq!(report.exit, 1);
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("impl = \"rs\"")));
    }

    #[test]
    fn backup_daemon_service_install_writes_the_launcher_and_dropin() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = PgctlConfig::new(Environment::Development);
        config
            .hosts
            .push(host("backup-1", Role::Backup, "10.0.0.60"));
        config.services.backup.enabled = true;
        config.services.backup.implementation = ImplKind::Rs;
        config.backup.encryption_key = Some("secret:backup_encryption_key".to_owned());

        let pki = dir.path().join("pki");
        std::fs::create_dir_all(&pki).expect("pki");
        for file in [
            "internal-ca.crt",
            "backup-daemon.crt",
            "backup-daemon.key",
            "backup-client.crt",
            "backup-client.key",
            "crl.pem",
        ] {
            std::fs::write(pki.join(file), format!("fixture {file}")).expect("pki file");
        }
        config.tls.pki_dir = pki.display().to_string();
        let secrets = dir.path().join("secrets.env");
        crate::util::write_atomic(
            &secrets,
            b"BACKUP_ENCRYPTION_KEY_HEX=fixture-backup-key-Qm7vR2xL9pT4\n",
            0o600,
        )
        .expect("secrets");

        let desired = plan(&config);
        let service = desired.service("pg-backup-daemon").expect("backup daemon");
        let user = service_account(&config, "pg-backup-daemon");
        assert_eq!(user, Some("pgbackup"));
        let credentials =
            resolve_credentials(&config, "pg-backup-daemon", Some(&secrets)).expect("credentials");
        let unit = render_systemd_unit(service);
        let steps =
            install_steps_for_service(service, &unit, &credentials, user, false, Some(&config));
        let ids: Vec<&str> = steps.iter().map(|step| step.id.as_str()).collect();
        for expected in [
            "create-service-account",
            "create-daemon-dirs",
            "upload-launcher",
            "upload-unit-dropin",
            "upload-unit",
            "upload-credential",
            "verify-credentials",
            "daemon-reload",
            "enable-start",
        ] {
            assert!(ids.contains(&expected), "missing {expected}: {ids:?}");
        }
        let launcher = steps
            .iter()
            .find(|step| step.id == "upload-launcher")
            .and_then(|step| match &step.action {
                Action::Upload { remote, data, .. } => Some((remote.clone(), data.clone())),
                _ => None,
            })
            .expect("launcher upload");
        assert!(launcher.0.ends_with("pg-backup-daemon-start"));
        let text = String::from_utf8_lossy(&launcher.1);
        assert!(text.contains("CREDENTIALS_DIRECTORY"));
        assert!(!text.contains("fixture-backup-key"));

        let state = steps
            .iter()
            .find(|step| step.id == "create-state-dir")
            .and_then(|step| match &step.action {
                Action::Script { script, .. } => Some(script.clone()),
                _ => None,
            })
            .expect("state dir");
        assert!(state.contains("-o pgbackup -g pgbackup"), "{state}");
    }

    #[test]
    fn wal_g_service_install_uses_the_postgres_account_and_s3_launcher() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = PgctlConfig::new(Environment::Development);
        config
            .hosts
            .push(host("db-1", Role::PgPrimary, "10.0.0.21"));
        config.hosts[0].roles.push(Role::Backup);
        config.services.backup.enabled = true;
        config.services.backup.implementation = ImplKind::Rs;
        config.backup.engine = pg_deploy_config::BackupEngine::WalG;
        config.backup.walg_sha256 = Some("00".repeat(32));
        config.backup.encryption_key = Some("secret:backup_encryption_key".to_owned());
        config.backup.endpoint = Some("https://10.0.0.21:9000".to_owned());
        config.backup.bucket = Some("s3://pg-backups/prod".to_owned());
        config.backup.access_key = Some("secret:backup_s3_access_key".to_owned());
        config.backup.secret_key = Some("secret:backup_s3_secret_key".to_owned());
        let pki = dir.path().join("pki");
        std::fs::create_dir_all(&pki).expect("pki");
        for file in [
            "internal-ca.crt",
            "backup-daemon.crt",
            "backup-daemon.key",
            "backup-client.crt",
            "backup-client.key",
            "crl.pem",
        ] {
            std::fs::write(pki.join(file), "fixture").expect("pki file");
        }
        config.tls.pki_dir = pki.display().to_string();
        let secrets = dir.path().join("secrets.env");
        crate::util::write_atomic(
            &secrets,
            b"BACKUP_ENCRYPTION_KEY_HEX=key\nBACKUP_S3_ACCESS_KEY=access\nBACKUP_S3_SECRET_KEY=secret-value\n",
            0o600,
        )
        .expect("secrets");

        assert_eq!(
            service_account(&config, "pg-backup-daemon"),
            Some("postgres")
        );
        let credentials =
            resolve_credentials(&config, "pg-backup-daemon", Some(&secrets)).expect("credentials");
        assert!(credentials
            .iter()
            .any(|credential| credential.name == "backup_s3_access_key"));
        assert!(credentials
            .iter()
            .any(|credential| credential.name == "backup_s3_secret_key"));

        let desired = plan(&config);
        let service = desired.service("pg-backup-daemon").expect("backup daemon");
        let plan_credentials = pg_deploy_plan::credentials_for_config(&config, "pg-backup-daemon");
        let unit = pg_deploy_plan::render_systemd_unit_with_options(
            service,
            &pg_deploy_plan::UnitOptions {
                user: Some("postgres"),
                group: Some("postgres"),
                credentials: Some(plan_credentials.as_slice()),
                metrics_bind: None,
                ..pg_deploy_plan::UnitOptions::default()
            },
        );
        assert!(unit.contains("User=postgres"), "{unit}");
        assert!(
            unit.contains("LoadCredential=backup-s3-access-key:"),
            "{unit}"
        );
        let steps = install_steps_for_service(
            service,
            &unit,
            &credentials,
            Some("postgres"),
            true,
            Some(&config),
        );
        let launcher = steps
            .iter()
            .find(|step| step.id == "upload-launcher")
            .and_then(|step| match &step.action {
                Action::Upload { data, .. } => Some(String::from_utf8_lossy(data).into_owned()),
                _ => None,
            })
            .expect("launcher");
        assert!(launcher.contains("BACKUP_PRIMARY_S3_ACCESS_KEY=\"$(cat"));
        assert!(!launcher.contains("access\n"));
        assert!(!launcher.contains("secret-value"));
    }

    #[test]
    fn the_default_paths_are_xdg_compatible() {
        let known = default_known_hosts();
        assert!(known.ends_with("pgctl/known_hosts"));
        let state = state_dir(&None);
        assert!(state.ends_with("pgctl"));
    }

    fn patroni_document(ha: &str) -> String {
        format!(
            r#"
version = 1
[deployment]
environment = "test"
[[hosts]]
name = "db-1"
address = "10.0.0.21"
private_ip = "10.0.0.21"
roles = ["pg-primary", "pgbouncer"]
[[hosts]]
name = "db-2"
address = "10.0.0.22"
private_ip = "10.0.0.22"
roles = ["pg-replica"]
[[hosts]]
name = "db-3"
address = "10.0.0.23"
private_ip = "10.0.0.23"
roles = ["pg-replica"]
[[hosts]]
name = "core-1"
address = "10.0.0.11"
private_ip = "10.0.0.11"
roles = ["core"]
[database]
mode = "managed"
host = "10.0.0.21"
owner_password = "secret:pg_db_password"
app_password = "secret:pg_app_password"
replication_password = "secret:pg_replication_password"
pgbouncer = true
tls = true
[storage.postgres]
ha = "{ha}"
[storage.pgbouncer]
listen_addr = "10.0.0.21"
"#
        )
    }

    fn patroni_file(ha: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("pgctl.toml"), patroni_document(ha)).expect("document");
        dir
    }

    #[test]
    fn db_switchover_parses_and_dispatches() {
        let parsed = cli(&["pgctl", "db", "switchover", "--candidate", "db-2"]);
        match parsed.command {
            crate::cli::Command::Db {
                command: crate::cli::DbCommand::Switchover(args),
            } => assert_eq!(args.candidate, "db-2"),
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn db_switchover_is_a_dry_run_by_default() {
        let dir = patroni_file("patroni");
        let path = dir.path().join("pgctl.toml");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "db",
            "switchover",
            "--file",
            path.to_str().unwrap_or_default(),
            "--candidate",
            "db-2",
        ]));
        assert_eq!(report.exit, 0, "{report:?}");
        let text = report.stdout.join("\n");
        assert!(text.contains("switchover -> db-2 (dry run)"), "{text}");
        assert!(text.contains("patronictl"));
        assert!(text.contains("switchover --leader '<current>' --candidate 'db-2' --force"));
        assert!(text.contains("one leader"));
        assert!(!text.contains("secret:"));
        assert!(!text.contains("password:"));
    }

    #[test]
    fn db_failover_json_reports_the_candidate_and_command() {
        let dir = patroni_file("patroni");
        let path = dir.path().join("pgctl.toml");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "--json",
            "db",
            "failover",
            "--file",
            path.to_str().unwrap_or_default(),
            "--candidate",
            "db-3",
        ]));
        assert_eq!(report.exit, 0, "{report:?}");
        let json: serde_json::Value = serde_json::from_str(&report.stdout[0]).expect("json report");
        assert_eq!(json["action"], "failover");
        assert_eq!(json["candidate"], "db-3");
        assert!(json["execute"] == serde_json::json!(false));
        assert!(json["command"]
            .as_str()
            .is_some_and(|command| command.contains("failover --candidate 'db-3' --force")));
    }

    #[test]
    fn db_switchover_rejects_an_unknown_candidate_and_notes_the_primary() {
        let dir = patroni_file("patroni");
        let path = dir.path().join("pgctl.toml");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "db",
            "switchover",
            "--file",
            path.to_str().unwrap_or_default(),
            "--candidate",
            "db-9",
            "--execute",
        ]));
        assert_eq!(report.exit, 1, "{report:?}");
        let text = report.stderr.join("\n");
        assert!(text.contains("db-9"));
        assert!(text.contains("db-1, db-2, db-3"));

        // The planned primary may be a standby after an earlier switchover: the static check only
        // warns, and the execute preflight refuses when it really is the current leader.
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "db",
            "switchover",
            "--file",
            path.to_str().unwrap_or_default(),
            "--candidate",
            "db-1",
        ]));
        assert_eq!(report.exit, 0, "{report:?}");
        assert!(report
            .stdout
            .join("\n")
            .contains("candidate is the planned primary"));
    }

    #[test]
    fn db_requires_patroni_ha() {
        let dir = patroni_file("none");
        let path = dir.path().join("pgctl.toml");
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "db",
            "switchover",
            "--file",
            path.to_str().unwrap_or_default(),
            "--candidate",
            "db-2",
        ]));
        assert_eq!(
            report.exit,
            crate::commands::EXIT_PRECONDITION,
            "{report:?}"
        );
        assert!(report.stderr.join("\n").contains("patroni"));
    }

    #[test]
    fn hosts_reset_remove_only_requires_confirmation_and_removes_pin() {
        let dir = patroni_file("none");
        let config_path = dir.path().join("pgctl.toml");
        let known_path = dir.path().join("known_hosts");
        let mut known = KnownHosts::load(&known_path).expect("load");
        known.insert("10.0.0.21:22", "SHA256:oldpin");
        known.save().expect("save");

        let unconfirmed = crate::commands::execute(&cli(&[
            "pgctl",
            "hosts",
            "reset",
            "--file",
            config_path.to_str().unwrap_or_default(),
            "--host",
            "db-1",
            "--known-hosts",
            known_path.to_str().unwrap_or_default(),
            "--remove-only",
        ]));
        assert_eq!(unconfirmed.exit, EXIT_PRECONDITION, "{unconfirmed:?}");
        let hint = unconfirmed.stderr.join("\n");
        assert!(hint.contains("hosts reset --file"), "{hint}");
        assert!(hint.contains("--host db-1"), "{hint}");
        assert!(hint.contains("--known-hosts"), "{hint}");
        assert!(hint.contains("--remove-only --yes"), "{hint}");
        assert_eq!(
            KnownHosts::load(&known_path)
                .expect("reload")
                .fingerprint("10.0.0.21:22"),
            Some("SHA256:oldpin")
        );

        let wrong_fp = crate::commands::execute(&cli(&[
            "pgctl",
            "hosts",
            "reset",
            "--file",
            config_path.to_str().unwrap_or_default(),
            "--host",
            "db-1",
            "--known-hosts",
            known_path.to_str().unwrap_or_default(),
            "--remove-only",
            "--fingerprint",
            "SHA256:other",
        ]));
        assert_eq!(wrong_fp.exit, EXIT_FAILURE, "{wrong_fp:?}");
        assert_eq!(
            KnownHosts::load(&known_path)
                .expect("reload")
                .fingerprint("10.0.0.21:22"),
            Some("SHA256:oldpin")
        );

        let removed = crate::commands::execute(&cli(&[
            "pgctl",
            "hosts",
            "reset",
            "--file",
            config_path.to_str().unwrap_or_default(),
            "--host",
            "db-1",
            "--known-hosts",
            known_path.to_str().unwrap_or_default(),
            "--remove-only",
            "--fingerprint",
            "SHA256:oldpin",
        ]));
        assert_eq!(removed.exit, EXIT_OK, "{removed:?}");
        assert!(KnownHosts::load(&known_path)
            .expect("reload")
            .fingerprint("10.0.0.21:22")
            .is_none());

        let already_absent = crate::commands::execute(&cli(&[
            "pgctl",
            "hosts",
            "reset",
            "--file",
            config_path.to_str().unwrap_or_default(),
            "--host",
            "db-1",
            "--known-hosts",
            known_path.to_str().unwrap_or_default(),
            "--remove-only",
        ]));
        assert_eq!(already_absent.exit, EXIT_OK, "{already_absent:?}");
    }
}
