//! Lab bootstrap and teardown.
//!
//! `bootstrap` does, in this order:
//!
//! 1. optionally pins the SSH host keys (explicit opt-in);
//! 2. verifies key-based SSH and sudo on every machine;
//! 3. installs the disposable-lab marker, authorises the peer keys (restricted to the declared
//!    addresses), provisions the S3-compatible store and creates the vault directory;
//! 4. converges the real D5 storage provisioners (`pg_deploy_plan::storage::plan_storage` +
//!    `provision_exec::apply_host`) over SSH, in the TypeScript order PostgreSQL, PgBouncer, Redis,
//!    audit/log;
//! 5. when `release` is configured, verifies and stages the archive and installs the Rust units
//!    with the public `commands_ops` step builders.
//!
//! No step is invented here: provisioning is the same plan/executor the `pgctl provision` command
//! uses, and service installation is the same step list `pgctl service install` prints. Teardown is
//! marker-guarded and idempotent; it never touches a host the document does not declare.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use pg_deploy_config::{
    BackupEngine, DatabaseMode, Environment, Host, ImplKind, PgctlConfig, Role, S3Mode,
};
use pg_deploy_plan::storage::{
    plan_storage, ProvisionHost, ProvisionMode, ProvisionTarget, StorageOverrides,
};
use pg_deploy_plan::{is_provisioner_managed, plan, PlannedService};
use serde::Serialize;

use crate::commands_ops::{install_steps_for_service, resolve_credentials, Action};
use crate::lab::model::{ChaosFaultKind, LabDocument, LabError, LabMachine, LabRole};
use crate::lab::plan::{DerivedTopology, LabPlan};
use crate::lab::remote::LabRunner;
use crate::lab::secrets::LabSecrets;
use crate::provision_exec::{
    apply_host, Actuator, ApplyOptions, HostReport, Secrets, DEFAULT_STEP_TIMEOUT,
};
use crate::ssh::{transport::shell_quote, CommandOutput};
use crate::util;

/// The object-store image the TypeScript lab used.
pub const OBJECT_STORE_IMAGE: &str = "cgr.dev/chainguard/minio:latest";

/// Options for `bootstrap`.
#[derive(Debug, Clone)]
pub struct BootstrapOptions {
    /// Report what would happen without touching a host.
    pub dry_run: bool,
    /// Pin every machine's host key first.
    pub pin: bool,
    /// Only converge storage provisioners (skip the release rollout).
    pub storage_only: bool,
    /// Fresh install or convergence.
    pub mode: ProvisionMode,
    /// 0600 env file the release credential resolution reads, when a release is configured.
    pub secrets_env: Option<PathBuf>,
    /// Per-command timeout.
    pub timeout: Duration,
}

impl Default for BootstrapOptions {
    fn default() -> Self {
        Self {
            dry_run: false,
            pin: false,
            storage_only: false,
            mode: ProvisionMode::Update,
            secrets_env: None,
            timeout: DEFAULT_STEP_TIMEOUT,
        }
    }
}

/// SSH/sudo verification of one machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineCheck {
    /// Machine id.
    pub machine: String,
    /// Reachable with key-based SSH and sudo.
    pub ok: bool,
    /// `hostname=... sudo=ok`, or the reason.
    pub detail: String,
}

/// A pinned host key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinnedHost {
    /// Machine id.
    pub machine: String,
    /// `SHA256:...` fingerprint.
    pub fingerprint: String,
}

/// One converged provisioner host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvisionedHost {
    /// D5 target.
    pub target: String,
    /// Machine id.
    pub machine: String,
    /// Steps that changed.
    pub changed: Vec<String>,
    /// Steps whose convergence marker matched.
    pub skipped: Vec<String>,
    /// Advisory probe facts.
    pub facts: Vec<(String, String)>,
    /// Restart policies requested by the changed steps.
    pub restarts: Vec<String>,
}

/// Result of the optional release rollout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseReport {
    /// Manifest release id.
    pub release_id: String,
    /// Hosts that received the archive.
    pub hosts: Vec<String>,
    /// Services installed.
    pub installed: Vec<String>,
    /// Operator notes.
    pub notes: Vec<String>,
}

/// What bootstrap did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapReport {
    /// SSH/sudo checks.
    pub machines: Vec<MachineCheck>,
    /// Pinned host keys.
    pub pinned: Vec<PinnedHost>,
    /// Converged provisioner hosts.
    pub provisioned: Vec<ProvisionedHost>,
    /// Release rollout.
    pub release: Option<ReleaseReport>,
    /// Operator notes (never a secret).
    pub notes: Vec<String>,
}

/// What teardown removed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeardownReport {
    /// Machines cleaned.
    pub cleaned: Vec<String>,
    /// Machines refused because the disposable-lab marker is missing.
    pub refused: Vec<String>,
    /// Actions attempted (for the report).
    pub actions: Vec<String>,
}

/// Options for `teardown`.
#[derive(Debug, Clone)]
pub struct TeardownOptions {
    /// Remove release trees and database data.
    pub remove_data: bool,
    /// Stop every lab-owned service.
    pub stop_services: bool,
    /// Restrict to these machine ids (default: every declared machine).
    pub machines: Option<Vec<String>>,
}

impl Default for TeardownOptions {
    fn default() -> Self {
        Self {
            remove_data: true,
            stop_services: true,
            machines: None,
        }
    }
}

/// Verify key-based SSH and sudo on every machine.
pub fn verify_machines(doc: &LabDocument, runner: &mut dyn LabRunner) -> Vec<MachineCheck> {
    doc.machines
        .iter()
        .map(|machine| {
            let hostname = runner.capture(&machine.id, "hostname", false);
            let sudo = runner.capture(&machine.id, "echo SUDO_OK", true);
            match (hostname, sudo) {
                (Ok(hostname), Ok(sudo)) if sudo.contains("SUDO_OK") => MachineCheck {
                    machine: machine.id.clone(),
                    ok: true,
                    detail: format!("hostname={} sudo=ok", hostname.trim()),
                },
                (Ok(hostname), Ok(_)) => MachineCheck {
                    machine: machine.id.clone(),
                    ok: false,
                    detail: format!("hostname={} sudo=no-output", hostname.trim()),
                },
                (Ok(hostname), Err(error)) => MachineCheck {
                    machine: machine.id.clone(),
                    ok: false,
                    detail: format!("hostname={} sudo failed: {error}", hostname.trim()),
                },
                (Err(error), _) => MachineCheck {
                    machine: machine.id.clone(),
                    ok: false,
                    detail: format!(
                        "SSH failed: {error}; authorise the lab key once with ssh-copy-id -i {}.pub -p {} {}@{}",
                        doc.ssh.key_path,
                        doc.ssh_port(machine),
                        doc.ssh_user(machine),
                        machine.address
                    ),
                },
            }
        })
        .collect()
}

/// Pin the host key of every machine.
pub fn pin_machines(
    doc: &LabDocument,
    runner: &mut dyn LabRunner,
) -> Result<Vec<PinnedHost>, LabError> {
    let mut pinned = Vec::new();
    for machine in &doc.machines {
        let fingerprint = runner.pin(&machine.id)?;
        pinned.push(PinnedHost {
            machine: machine.id.clone(),
            fingerprint,
        });
    }
    Ok(pinned)
}

fn private_ips(doc: &LabDocument) -> String {
    doc.machines
        .iter()
        .map(|machine| machine.private_ip().to_owned())
        .collect::<Vec<_>>()
        .join(",")
}

fn peer_machines(doc: &LabDocument) -> Vec<&LabMachine> {
    doc.machines
        .iter()
        .filter(|machine| {
            machine.has_role(LabRole::Storage)
                || machine.has_role(LabRole::Backup)
                || machine.has_role(LabRole::Vault)
        })
        .collect()
}

/// Machine-to-machine keys for `pg_basebackup` and the SSH vault, authorised only from the
/// declared addresses.
fn ensure_peer_keys(
    doc: &LabDocument,
    runner: &mut dyn LabRunner,
    report: &mut BootstrapReport,
) -> Result<(), LabError> {
    let peers = peer_machines(doc);
    if peers.len() < 2 {
        return Ok(());
    }
    let from_list = private_ips(doc);
    let mut keys: BTreeMap<String, String> = BTreeMap::new();
    for machine in &peers {
        runner.capture(
            &machine.id,
            "mkdir -p ~/.ssh && chmod 700 ~/.ssh && (test -f ~/.ssh/id_ed25519_pg_peer || ssh-keygen -q -t ed25519 -N \"\" -f ~/.ssh/id_ed25519_pg_peer)",
            false,
        )?;
        let key = runner.capture(&machine.id, "cat ~/.ssh/id_ed25519_pg_peer.pub", false)?;
        keys.insert(machine.id.clone(), key.trim().to_owned());
        report
            .notes
            .push(format!("peer key ensured on {}", machine.id));
    }
    for machine in &peers {
        for (owner, key) in &keys {
            if owner == &machine.id || key.is_empty() {
                continue;
            }
            let body = key.split_whitespace().nth(1).unwrap_or(key.as_str());
            let entry = format!("from=\"{from_list}\" {key}");
            let script = format!(
                "mkdir -p ~/.ssh && touch ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys && (grep -qF {} ~/.ssh/authorized_keys || printf '%s\\n' {} >> ~/.ssh/authorized_keys)",
                shell_quote(body),
                shell_quote(&entry)
            );
            runner.capture(&machine.id, &script, false)?;
        }
    }
    Ok(())
}

fn ensure_marker(
    doc: &LabDocument,
    runner: &mut dyn LabRunner,
    report: &mut BootstrapReport,
) -> Result<(), LabError> {
    for machine in &doc.machines {
        runner.capture(
            &machine.id,
            &format!(
                "command -v ssh >/dev/null && command -v rsync >/dev/null && install -D -m 0644 /dev/null {}",
                shell_quote(&doc.lab.marker_file)
            ),
            true,
        )?;
        report.notes.push(format!(
            "marker {} present on {}",
            doc.lab.marker_file, machine.id
        ));
    }
    Ok(())
}

fn ensure_object_store(
    doc: &LabDocument,
    runner: &mut dyn LabRunner,
    secrets: &LabSecrets,
    report: &mut BootstrapReport,
) -> Result<(), LabError> {
    let Some(store) = &doc.services.object_store else {
        return Ok(());
    };
    if !store.provision {
        report.notes.push(format!(
            "object store is external ({}:{}); bootstrap only verifies it",
            store.machine, store.port
        ));
        return Ok(());
    }
    let env_file = "/etc/pg-lab-minio.env";
    let env = format!(
        "MINIO_ROOT_USER={}\nMINIO_ROOT_PASSWORD={}\nMC_HOST_lab=http://{}:{}@127.0.0.1:{}\n",
        secrets.value(crate::lab::secrets::OBJECT_STORE_ACCESS_KEY),
        secrets.value(crate::lab::secrets::OBJECT_STORE_SECRET_KEY),
        secrets.value(crate::lab::secrets::OBJECT_STORE_ACCESS_KEY),
        secrets.value(crate::lab::secrets::OBJECT_STORE_SECRET_KEY),
        store.port
    );
    runner.upload(&store.machine, env_file, 0o600, env.as_bytes())?;
    let port = store.port;
    let image = shell_quote(OBJECT_STORE_IMAGE);
    let script = format!(
        concat!(
            "command -v docker >/dev/null 2>&1 || (apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y docker.io)",
            " && systemctl enable --now docker",
            " && install -d -m 0750 /var/lib/pg-minio && chown -R 65532:65532 /var/lib/pg-minio",
            " && (docker rm -f pg-minio >/dev/null 2>&1 || true)",
            " && docker run -d --name pg-minio --restart unless-stopped -p {}:9000 --env-file {} -v /var/lib/pg-minio:/data {} server /data",
            " && for i in $(seq 1 30); do curl -fsS http://127.0.0.1:{}/minio/health/live >/dev/null && exit 0; sleep 1; done; exit 1"
        ),
        port,
        shell_quote(env_file),
        image,
        port
    );
    runner.capture(&store.machine, &script, true)?;
    let bucket = format!("lab/{}", store.bucket);
    let script = format!(
        "docker run --rm --network host --env-file {} -e MC_CONFIG_DIR=/tmp/.mc --entrypoint mc {} mb --ignore-existing {}",
        shell_quote(env_file),
        image,
        shell_quote(&bucket)
    );
    runner.capture(&store.machine, &script, true)?;
    report.notes.push(format!(
        "object store ready on {}:{} (bucket {})",
        store.machine, store.port, store.bucket
    ));
    Ok(())
}

fn ensure_vault(
    doc: &LabDocument,
    runner: &mut dyn LabRunner,
    report: &mut BootstrapReport,
) -> Result<(), LabError> {
    let Some(vault) = &doc.services.vault else {
        return Ok(());
    };
    let user = shell_quote(doc.ssh.user.as_str());
    let script = format!(
        "install -d -m 0750 -o {user} -g {user} {}",
        shell_quote(&vault.base_path)
    );
    runner.capture(&vault.machine, &script, true)?;
    report.notes.push(format!(
        "vault {} ready on {}",
        vault.base_path, vault.machine
    ));
    Ok(())
}

/// Build the `pgctl.toml` equivalent of one derived topology, for the D5 provisioners.
#[must_use]
pub fn lab_pgctl_config(doc: &LabDocument, topology: &DerivedTopology) -> PgctlConfig {
    let mut config = PgctlConfig::new(Environment::Test);
    config.deployment.name = format!("{}-{}", doc.lab.name, topology.slug.replace('@', "-"));
    config.deployment.environment = Environment::Test;
    let mut roles: BTreeMap<String, BTreeSet<Role>> = BTreeMap::new();
    let mut add = |machine_id: &str, role: Role| {
        roles.entry(machine_id.to_owned()).or_default().insert(role);
    };
    add(&topology.pg_primary.machine_id, Role::PgPrimary);
    add(&topology.pg_primary.machine_id, Role::Pgbouncer);
    for replica in &topology.pg_replicas {
        add(&replica.machine_id, Role::PgReplica);
    }
    for redis in &topology.redis {
        add(&redis.machine_id, Role::Redis);
    }
    add(&topology.audit_db.machine_id, Role::AuditDb);
    add(&topology.log_db.machine_id, Role::LogDb);
    add(&topology.backup.machine_id, Role::Backup);
    add(&topology.object_storage.machine_id, Role::ObjectStorage);
    for node in &topology.nodes.core {
        add(&node.machine_id, Role::Core);
    }
    for node in &topology.nodes.admin {
        add(&node.machine_id, Role::Admin);
    }
    for node in &topology.nodes.merchant {
        add(&node.machine_id, Role::Merchant);
    }
    for node in &topology.nodes.checkout {
        add(&node.machine_id, Role::Checkout);
    }
    add(&topology.fake_rails.machine_id, Role::FakeRails);
    config.hosts = roles
        .into_iter()
        .filter_map(|(machine_id, roles)| {
            doc.machine(&machine_id).map(|machine| Host {
                name: machine.id.clone(),
                address: machine.address.clone(),
                private_ip: machine.private_ip().to_owned(),
                ssh_port: doc.ssh_port(machine),
                ssh_user: doc.ssh_user(machine).to_owned(),
                ssh_key: Some(doc.ssh_key(machine).to_owned()),
                roles: roles.into_iter().collect(),
                ..Host::default()
            })
        })
        .collect();
    config.database.mode = DatabaseMode::Managed;
    config.database.owner_role = "core_user".to_owned();
    config.database.app_role = "pgw_app_login".to_owned();
    config.database.replication_role = "replicator".to_owned();
    config.database.host = doc
        .machine(&topology.pg_primary.machine_id)
        .map(|machine| machine.private_ip().to_owned());
    config.database.port = topology.pg_primary.port;
    config.database.pgbouncer = true;
    config.database.pgbouncer_port = 6432;
    config.database.tls = true;
    config.database.owner_password = Some("secret:pgw_owner_password".to_owned());
    config.database.app_password = Some("secret:pg_app_password".to_owned());
    config.database.replication_password = Some("secret:pg_replication_password".to_owned());
    config.redis.enabled = true;
    config.redis.host = topology
        .redis
        .first()
        .and_then(|node| doc.machine(&node.machine_id))
        .map(|machine| machine.private_ip().to_owned());
    config.redis.port = topology.redis.first().map(|node| node.port).unwrap_or(6379);
    config.redis.password = Some("secret:redis_password".to_owned());
    config.tls.pki_dir = doc.tls.pki_dir.clone();
    config.services.backup.enabled = true;
    config.services.backup.port = topology.backup.port;
    config.services.object_storage.enabled = true;
    config.services.object_storage.port = topology.object_storage.port;
    config.object_storage.kek = Some("secret:object_storage_kek_keyring".to_owned());
    if let Some(store) = &doc.services.object_store {
        config.backup.engine = BackupEngine::PgNative;
        config.backup.s3_mode = S3Mode::External;
        config.backup.endpoint = doc
            .machine(&store.machine)
            .map(|machine| format!("http://{}:{}", machine.private_ip(), store.port));
        config.backup.bucket = Some(format!("s3://{}", store.bucket));
        config.backup.access_key = Some("secret:object_store_access_key".to_owned());
        config.backup.secret_key = Some("secret:object_store_secret_key".to_owned());
        config.backup.s3_allow_insecure_http = true;
        config.backup.allow_insecure_http = false;
    }
    config.backup.secondary_ssh_target = topology
        .vault
        .as_ref()
        .and_then(|vault| {
            doc.machine(&vault.machine_id).map(|machine| {
                format!(
                    "{}@{}:{}",
                    doc.ssh_user(machine),
                    machine.address,
                    vault.path
                )
            })
        })
        .unwrap_or_default();
    config.services.core.storage_shard_count = topology.shard_count;
    config.services.core.is_test_server = true;
    config
}

/// Adapter that lets the D5 executor use the lab transport without a second SSH stack.
struct LabActuator<'a> {
    runner: &'a mut dyn LabRunner,
    machine: String,
}

impl Actuator for LabActuator<'_> {
    fn read_marker(&mut self, path: &str) -> Result<String, String> {
        self.runner
            .capture(
                &self.machine,
                &format!("cat {} 2>/dev/null || true", shell_quote(path)),
                true,
            )
            .map_err(|error| error.to_string())
    }

    fn write_file(&mut self, path: &str, mode: u32, data: &[u8]) -> Result<(), String> {
        self.runner
            .upload(&self.machine, path, mode, data)
            .map_err(|error| error.to_string())
    }

    fn exec(
        &mut self,
        script: &str,
        privileged: bool,
        timeout: Duration,
    ) -> Result<CommandOutput, String> {
        let output = self
            .runner
            .run(&self.machine, script, privileged, timeout)
            .map_err(|error| error.to_string())?;
        Ok(CommandOutput {
            status: output.status,
            stdout: output.stdout.into_bytes(),
            stderr: output.stderr.into_bytes(),
        })
    }
}

fn provision_targets() -> [ProvisionTarget; 4] {
    [
        ProvisionTarget::Postgres,
        ProvisionTarget::Pgbouncer,
        ProvisionTarget::Redis,
        ProvisionTarget::AuditLog,
    ]
}

fn provision_topology(
    doc: &LabDocument,
    topology: &DerivedTopology,
    runner: &mut dyn LabRunner,
    secrets: &LabSecrets,
    options: &BootstrapOptions,
    seen: &mut BTreeSet<String>,
    report: &mut BootstrapReport,
) -> Result<(), LabError> {
    let config = lab_pgctl_config(doc, topology);
    let store = Secrets::from_map(&secrets.provisioner_map());
    let overrides = StorageOverrides::default();
    for target in provision_targets() {
        let plan = plan_storage(&config, &overrides, target, options.mode);
        if plan.error_count() > 0 {
            let reasons: Vec<String> = plan
                .findings
                .iter()
                .filter(|finding| finding.is_error())
                .map(|finding| finding.to_string())
                .collect();
            return Err(LabError::invalid(
                format!("provision:{}", target.as_str()),
                "LAB_PROVISION_PLAN",
                format!(
                    "{} has {} blocking finding(s): {}",
                    target.as_str(),
                    reasons.len(),
                    reasons.join("; ")
                ),
            ));
        }
        for host in &plan.hosts {
            let key = format!("{}:{}", target.as_str(), host.id);
            if !seen.insert(key) {
                continue;
            }
            if doc.machine(&host.id).is_none() {
                return Err(LabError::UnknownMachine {
                    machine: host.id.clone(),
                });
            }
            let host_report = apply_to_host(target, host, runner, &store, options)?;
            report.provisioned.push(ProvisionedHost {
                target: target.as_str().to_owned(),
                machine: host.id.clone(),
                changed: host_report.changed,
                skipped: host_report.skipped,
                facts: host_report.facts,
                restarts: host_report.restarts,
            });
        }
    }
    report.notes.push(format!(
        "storage provisioners converged for {}",
        topology.id
    ));
    Ok(())
}

fn apply_to_host(
    target: ProvisionTarget,
    host: &ProvisionHost,
    runner: &mut dyn LabRunner,
    secrets: &Secrets,
    options: &BootstrapOptions,
) -> Result<HostReport, LabError> {
    // `apply_host` only reads `plan.target` (the marker namespace), so one host is enough.
    let plan = single_host_plan(target, host);
    let mut actuator = LabActuator {
        runner,
        machine: host.id.clone(),
    };
    apply_host(
        &plan,
        host,
        &mut actuator,
        secrets,
        &ApplyOptions {
            dry_run: options.dry_run,
            timeout: options.timeout,
        },
    )
    .map_err(|failure| LabError::Command {
        machine: host.id.clone(),
        message: failure.to_string(),
    })
}

fn single_host_plan(
    target: ProvisionTarget,
    host: &ProvisionHost,
) -> pg_deploy_plan::storage::ProvisionPlan {
    pg_deploy_plan::storage::ProvisionPlan {
        target,
        hosts: vec![host.clone()],
        ..pg_deploy_plan::storage::ProvisionPlan::default()
    }
}

fn ordered_services(services: &[PlannedService]) -> Vec<PlannedService> {
    let names: BTreeSet<String> = services
        .iter()
        .map(|service| service.name.clone())
        .collect();
    let mut remaining: Vec<PlannedService> = services.to_vec();
    let mut installed: BTreeSet<String> = BTreeSet::new();
    let mut ordered: Vec<PlannedService> = Vec::new();
    while !remaining.is_empty() {
        let mut progressed = false;
        let mut index = 0;
        while index < remaining.len() {
            let ready = remaining[index]
                .depends_on
                .iter()
                .all(|dependency| installed.contains(dependency) || !names.contains(dependency));
            if ready {
                let service = remaining.remove(index);
                installed.insert(service.name.clone());
                ordered.push(service);
                progressed = true;
            } else {
                index += 1;
            }
        }
        if !progressed {
            ordered.append(&mut remaining);
        }
    }
    ordered
}

fn install_release(
    doc: &LabDocument,
    topology: &DerivedTopology,
    runner: &mut dyn LabRunner,
    options: &BootstrapOptions,
) -> Result<Option<ReleaseReport>, LabError> {
    let Some(release) = &doc.release else {
        return Ok(None);
    };
    let manifest = crate::release::load_manifest(Path::new(&release.manifest))
        .map_err(|error| LabError::config(&release.manifest, error))?;
    let archive = Path::new(&release.archive);
    if !archive.is_file() {
        return Err(LabError::Io {
            path: release.archive.clone(),
            message: "release archive does not exist".to_owned(),
        });
    }
    let sidecar = PathBuf::from(format!("{}.sha256", release.archive));
    if sidecar.is_file() {
        let expected = std::fs::read_to_string(&sidecar)
            .ok()
            .and_then(|text| text.split_whitespace().next().map(str::to_owned));
        let actual = util::sha256_file(archive).map_err(|error| LabError::Io {
            path: release.archive.clone(),
            message: error.to_string(),
        })?;
        if let Some(expected) = expected {
            if expected != actual {
                return Err(LabError::precondition(format!(
                    "{}: archive sha256 does not match {}",
                    release.archive,
                    sidecar.display()
                )));
            }
        }
    }
    let bytes = std::fs::read(archive).map_err(|error| LabError::Io {
        path: release.archive.clone(),
        message: error.to_string(),
    })?;
    let config = lab_pgctl_config(doc, topology);
    let desired = plan(&config);
    let services: Vec<PlannedService> = desired
        .services
        .iter()
        .filter(|service| service.impl_ == ImplKind::Rs)
        .filter(|service| !is_provisioner_managed(&service.name))
        .cloned()
        .collect();
    if services.is_empty() {
        return Ok(Some(ReleaseReport {
            release_id: manifest.release_id(),
            hosts: Vec::new(),
            installed: Vec::new(),
            notes: vec!["the plan has no Rust service to install".to_owned()],
        }));
    }
    let release_id = manifest.release_id();
    let mut hosts: BTreeSet<String> = BTreeSet::new();
    for service in &services {
        hosts.insert(service.host.clone());
    }
    for host in &hosts {
        let remote = format!("/var/lib/pgctl/releases/{release_id}/release.tar.zst");
        runner.upload(host, &remote, 0o600, &bytes)?;
        let directory = format!("/opt/pg/releases/{release_id}");
        runner.capture(
            host,
            &format!(
                "install -d -m 0755 {} && tar --zstd -xf {} -C {}",
                shell_quote(&directory),
                shell_quote(&remote),
                shell_quote(&directory)
            ),
            true,
        )?;
    }
    let mut installed = Vec::new();
    let mut notes = Vec::new();
    for service in ordered_services(&services) {
        let user = crate::commands_ops::service_account(&config, &service.name);
        let unit_credentials = pg_deploy_plan::credentials_for_config(&config, &service.name);
        let metrics_bind = pg_deploy_plan::metrics_bind_for(&config, &service.name);
        let unit = pg_deploy_plan::render_systemd_unit_with_options(
            &service,
            &pg_deploy_plan::UnitOptions {
                user,
                group: user,
                credentials: Some(unit_credentials.as_slice()),
                metrics_bind: metrics_bind.as_deref(),
                ..pg_deploy_plan::UnitOptions::default()
            },
        );
        let credentials =
            match resolve_credentials(&config, &service.name, options.secrets_env.as_deref()) {
                Ok(credentials) => credentials,
                Err(message) => {
                    notes.push(format!(
                        "{}: credentials not installed: {message}",
                        service.name
                    ));
                    continue;
                }
            };
        let s3 = pg_deploy_plan::backup_daemon::s3_credentials_enabled(&config);
        let state_user = if service.name.starts_with("pg-backup-daemon") {
            user
        } else {
            None
        };
        let steps =
            install_steps_for_service(&service, &unit, &credentials, state_user, s3, Some(&config));
        let mut ok = true;
        for step in &steps {
            let result = match &step.action {
                Action::Upload { remote, mode, data } => {
                    runner.upload(&service.host, remote, *mode, data)
                }
                Action::Script { privileged, script } => runner
                    .capture(&service.host, script, *privileged)
                    .map(|_| ()),
            };
            if let Err(error) = result {
                notes.push(format!("{}: {} failed: {error}", service.name, step.id));
                ok = false;
                break;
            }
        }
        if ok {
            installed.push(service.name.clone());
        }
    }
    Ok(Some(ReleaseReport {
        release_id,
        hosts: hosts.into_iter().collect(),
        installed,
        notes,
    }))
}

/// Bootstrap the lab (machines, object store, vault and storage provisioners).
pub fn bootstrap(
    doc: &LabDocument,
    plan: &LabPlan,
    runner: &mut dyn LabRunner,
    secrets: &LabSecrets,
    options: &BootstrapOptions,
) -> Result<BootstrapReport, LabError> {
    let mut report = BootstrapReport::default();
    if options.pin {
        report.pinned = pin_machines(doc, runner)?;
    }
    let machines = verify_machines(doc, runner);
    if !options.dry_run {
        let failed: Vec<&MachineCheck> = machines.iter().filter(|check| !check.ok).collect();
        if !failed.is_empty() {
            let reasons: Vec<String> = failed
                .iter()
                .map(|check| format!("{}: {}", check.machine, check.detail))
                .collect();
            return Err(LabError::precondition(format!(
                "bootstrap stopped: {}/{} machine(s) not ready: {}",
                failed.len(),
                machines.len(),
                reasons.join("; ")
            )));
        }
    }
    report.machines = machines;
    ensure_marker(doc, runner, &mut report)?;
    ensure_peer_keys(doc, runner, &mut report)?;
    ensure_object_store(doc, runner, secrets, &mut report)?;
    ensure_vault(doc, runner, &mut report)?;
    let Some(topology) = plan.topologies.first() else {
        report
            .notes
            .push("no topology selected; nothing provisioned".to_owned());
        return Ok(report);
    };
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for topology in &plan.topologies {
        provision_topology(
            doc,
            topology,
            runner,
            secrets,
            options,
            &mut seen,
            &mut report,
        )?;
    }
    if !options.storage_only {
        match install_release(doc, topology, runner, options)? {
            Some(release) => report.release = Some(release),
            None => report
                .notes
                .push("release rollout not configured (lab.release is absent)".to_owned()),
        }
    }
    Ok(report)
}

/// Stop every lab-owned service and remove lab state, guarded by the marker file.
pub fn teardown(
    doc: &LabDocument,
    runner: &mut dyn LabRunner,
    options: &TeardownOptions,
) -> Result<TeardownReport, LabError> {
    let mut report = TeardownReport::default();
    let targets: Vec<&LabMachine> = doc
        .machines
        .iter()
        .filter(|machine| {
            options
                .machines
                .as_ref()
                .is_none_or(|ids| ids.contains(&machine.id))
        })
        .collect();
    for machine in targets {
        if !runner.is_marked(&machine.id, &doc.lab.marker_file)? {
            report.refused.push(machine.id.clone());
            continue;
        }
        let host = machine.id.as_str();
        if options.stop_services {
            let units = [
                doc.units.core.as_str(),
                doc.units.pgbouncer.as_str(),
                doc.units.redis.as_str(),
                doc.units.backup.as_str(),
                doc.units.object_storage.as_str(),
            ];
            for unit in units {
                let script = format!("systemctl stop {} 2>/dev/null || true", shell_quote(unit));
                let _ = runner.try_capture(host, &script, true);
                report
                    .actions
                    .push(format!("stop {unit} on {}", machine.id));
            }
            let _ = runner.try_capture(
                host,
                "rm -f /etc/nginx/sites-enabled/pg-* /etc/nginx/sites-available/pg-* || true",
                true,
            );
            let _ = runner.try_capture(
                host,
                "nginx -t >/dev/null 2>&1 && systemctl reload nginx || true",
                true,
            );
            report
                .actions
                .push(format!("remove nginx vhosts on {}", machine.id));
        }
        if options.remove_data {
            let _ = runner.try_capture(
                host,
                "rm -rf /var/www/pg-core /var/www/pg-admin /var/www/pg-merchant /var/www/pg-checkout /var/www/pg-fake-rails /opt/pg/releases /opt/pg-backup-daemon /etc/pg-backup /var/lib/pg-backup /var/log/pg-backup /var/lib/pg-object-storage || true",
                true,
            );
            report
                .actions
                .push(format!("remove release trees on {}", machine.id));
            if machine.has_role(LabRole::Storage) {
                let script = concat!(
                    "if command -v pg_lsclusters >/dev/null 2>&1; then ",
                    "for cluster in $(pg_lsclusters -h 2>/dev/null | awk '$1==\"18\"{print $2}'); do ",
                    "pg_ctlcluster 18 \"$cluster\" stop --force 2>/dev/null || true; ",
                    "systemctl disable \"postgresql@18-$cluster\" 2>/dev/null || true; ",
                    "pg_dropcluster 18 \"$cluster\" --stop 2>/dev/null || true; ",
                    "done; ",
                    "else ",
                    "systemctl stop 'postgresql@18-*' 2>/dev/null || true; ",
                    "systemctl disable 'postgresql@18-*' 2>/dev/null || true; ",
                    "rm -rf /var/lib/postgresql/18/* /etc/postgresql/18/* 2>/dev/null || true; ",
                    "fi"
                );
                let _ = runner.try_capture(host, script, true);
                report
                    .actions
                    .push(format!("remove PostgreSQL clusters on {}", machine.id));
            }
            if machine.has_role(LabRole::Logs) {
                let _ = runner.try_capture(host, "rm -rf /var/lib/pg-lab-log/* || true", true);
                report
                    .actions
                    .push(format!("remove log database data on {}", machine.id));
            }
            if machine.has_role(LabRole::Cache) {
                let script = "systemctl stop redis-server 2>/dev/null || systemctl stop valkey 2>/dev/null || true";
                let _ = runner.try_capture(host, script, true);
                report.actions.push(format!("stop Redis on {}", machine.id));
            }
        }
        report.cleaned.push(machine.id.clone());
    }
    Ok(report)
}

/// The chaos fault the scenario injects (first configured, else a core restart).
#[must_use]
pub fn chaos_fault(doc: &LabDocument) -> ChaosFaultKind {
    doc.intensity
        .overrides
        .chaos
        .as_ref()
        .and_then(|chaos| chaos.faults.as_ref())
        .and_then(|faults| faults.first().copied())
        .unwrap_or(ChaosFaultKind::CoreRestart)
}

/// The provisioner target list, for the plan and the report.
#[must_use]
pub fn provision_target_names() -> Vec<&'static str> {
    provision_targets()
        .iter()
        .map(|target| target.as_str())
        .collect()
}

/// The `deploy.env` projection of a plan, written 0600 under `directory` (one file per topology).
pub fn write_env_files(
    _doc: &LabDocument,
    plan: &LabPlan,
    directory: &Path,
) -> Result<Vec<PathBuf>, LabError> {
    std::fs::create_dir_all(directory).map_err(|error| LabError::Io {
        path: directory.display().to_string(),
        message: error.to_string(),
    })?;
    let mut paths = Vec::new();
    for (id, env) in &plan.deploy_env {
        let name = format!("deploy.{}.env", id.replace(['@', '/'], "-"));
        let path = directory.join(util::sanitize_component(&name));
        let mut text = String::new();
        for (key, value) in env {
            text.push_str(key);
            text.push('=');
            text.push_str(value);
            text.push('\n');
        }
        util::write_atomic(&path, text.as_bytes(), 0o600).map_err(|error| LabError::Io {
            path: path.display().to_string(),
            message: error.to_string(),
        })?;
        paths.push(path);
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::model::parse_lab_document;
    use crate::lab::plan::build_plan;
    use crate::lab::remote::fake::FakeLabRunner;
    use crate::lab::secrets::LabSecrets;

    const DOC: &str = r#"
    {
      "version": 1,
      "lab": { "name": "bootstrap-lab" },
      "ssh": { "user": "lab", "keyPath": "~/.ssh/lab" },
      "machines": [
        { "id": "a", "address": "10.0.0.41",
          "roles": ["controller", "core", "edge", "storage", "cache", "logs", "backup", "fake-rails"] },
        { "id": "b", "address": "10.0.0.42",
          "roles": ["storage", "cache", "logs", "backup", "object", "vault"] }
      ],
      "services": { "objectStore": { "machine": "b", "provision": false, "accessKeyEnv": "LAB_S3_KEY", "secretKeyEnv": "LAB_S3_SECRET" }, "vault": { "machine": "b" } }
    }
    "#;

    fn document() -> LabDocument {
        parse_lab_document(DOC, "test", false).expect("doc")
    }

    fn secrets() -> LabSecrets {
        LabSecrets::from_map(BTreeMap::from([
            (
                crate::lab::secrets::KMS_MASTER_KEY_HEX.to_owned(),
                "aa".repeat(32),
            ),
            (
                crate::lab::secrets::PG_DB_PASSWORD.to_owned(),
                "bb".repeat(24),
            ),
            ("pg_app_password".to_owned(), "app-pass-123456".to_owned()),
            (
                "pgw_owner_password".to_owned(),
                "owner-pass-123456".to_owned(),
            ),
            (
                crate::lab::secrets::PG_REPLICATION_PASSWORD.to_owned(),
                "repl-pass-123456".to_owned(),
            ),
            (
                crate::lab::secrets::REDIS_PASSWORD.to_owned(),
                "redis-pass-123456".to_owned(),
            ),
            (
                crate::lab::secrets::AUDIT_DB_PASSWORD.to_owned(),
                "audit-pass-123456".to_owned(),
            ),
            (
                crate::lab::secrets::LOG_DB_PASSWORD.to_owned(),
                "log-pass-123456".to_owned(),
            ),
            (
                crate::lab::secrets::FAKE_RAILS_ADMIN_PASSWORD.to_owned(),
                "fake-pass-123456".to_owned(),
            ),
            (
                "object_storage_kek_keyring".to_owned(),
                "kek-version-1:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned(),
            ),
            (
                crate::lab::secrets::OBJECT_STORE_ACCESS_KEY.to_owned(),
                "key-123456".to_owned(),
            ),
            (
                crate::lab::secrets::OBJECT_STORE_SECRET_KEY.to_owned(),
                "secret-123456".to_owned(),
            ),
        ]))
    }

    #[test]
    fn verification_records_every_machine() {
        let doc = document();
        let mut runner = FakeLabRunner::new()
            .respond("hostname", "vm-a\n")
            .respond("SUDO_OK", "SUDO_OK\n");
        let checks = verify_machines(&doc, &mut runner);
        assert_eq!(checks.len(), 2);
        assert!(checks.iter().all(|check| check.ok));
        assert!(checks[0].detail.contains("hostname=vm-a"));
    }

    #[test]
    fn an_unreachable_machine_explains_the_fix() {
        let doc = document();
        let mut runner = FakeLabRunner::new().fail("hostname", 255, "connection refused");
        let checks = verify_machines(&doc, &mut runner);
        assert!(!checks[0].ok);
        assert!(checks[0].detail.contains("ssh-copy-id"));
    }

    #[test]
    fn bootstrap_verifies_marks_and_never_touches_unmarked_hosts() {
        let doc = document();
        let plan = build_plan(&doc, &[]).expect("plan");
        let mut runner = FakeLabRunner::new()
            .respond("hostname", "vm\n")
            .respond("SUDO_OK", "SUDO_OK\n")
            .mark("a")
            .mark("b");
        let report = bootstrap(
            &doc,
            &plan,
            &mut runner,
            &secrets(),
            &BootstrapOptions {
                dry_run: true,
                pin: true,
                ..BootstrapOptions::default()
            },
        )
        .expect("bootstrap");
        assert_eq!(report.pinned.len(), 2);
        assert_eq!(report.machines.len(), 2);
        assert!(report
            .notes
            .iter()
            .any(|note| note.contains("object store is external")));
        assert!(report.notes.iter().any(|note| note.contains("vault")));
        assert!(!report.provisioned.is_empty());
        assert!(report
            .provisioned
            .iter()
            .all(|host| host.changed.is_empty()));
        assert!(report.release.is_none());
    }

    #[test]
    fn teardown_refuses_a_host_without_the_marker_and_is_idempotent() {
        let doc = document();
        let mut runner = FakeLabRunner::new().mark("a");
        let report = teardown(&doc, &mut runner, &TeardownOptions::default()).expect("teardown");
        assert_eq!(report.cleaned, vec!["a".to_owned()]);
        assert_eq!(report.refused, vec!["b".to_owned()]);
        let again = teardown(&doc, &mut runner, &TeardownOptions::default()).expect("teardown");
        assert_eq!(again.cleaned, vec!["a".to_owned()]);
    }

    #[test]
    fn the_pgctl_config_projection_maps_roles_and_storage() {
        let doc = document();
        let plan = build_plan(&doc, &[]).expect("plan");
        let topology = plan
            .topologies
            .iter()
            .find(|topology| topology.family == crate::lab::model::TopologyFamily::Split)
            .expect("split");
        let config = lab_pgctl_config(&doc, topology);
        assert_eq!(config.deployment.environment, Environment::Test);
        assert_eq!(config.database.mode, DatabaseMode::Managed);
        assert!(config.database.pgbouncer);
        assert!(config.database.tls);
        assert!(config.redis.enabled);
        assert!(config.services.backup.enabled);
        assert!(config.services.object_storage.enabled);
        let primary = config
            .hosts_with_role(Role::PgPrimary)
            .first()
            .map(|host| host.name.clone());
        assert_eq!(primary, Some("b".to_owned()));
        assert!(config
            .hosts_with_role(Role::Core)
            .iter()
            .any(|host| host.name == "a"));
        assert_eq!(
            config.services.core.storage_shard_count,
            topology.shard_count
        );
    }

    #[test]
    fn services_are_ordered_by_dependency() {
        let services = vec![
            PlannedService {
                name: "edge".to_owned(),
                host: "a".to_owned(),
                impl_: ImplKind::Rs,
                port: 4101,
                systemd_unit: "pg-edge".to_owned(),
                depends_on: vec!["core".to_owned()],
                replicas: 1,
                upstreams: Vec::new(),
                sandbox_upstreams: Vec::new(),
                tls: false,
            },
            PlannedService {
                name: "core".to_owned(),
                host: "a".to_owned(),
                impl_: ImplKind::Rs,
                port: 4000,
                systemd_unit: "pg-core".to_owned(),
                depends_on: Vec::new(),
                replicas: 1,
                upstreams: Vec::new(),
                sandbox_upstreams: Vec::new(),
                tls: false,
            },
        ];
        let ordered = ordered_services(&services);
        assert_eq!(
            ordered
                .iter()
                .map(|service| service.name.as_str())
                .collect::<Vec<_>>(),
            vec!["core", "edge"]
        );
    }

    #[test]
    fn the_chaos_fault_defaults_to_a_core_restart() {
        let doc = document();
        assert_eq!(chaos_fault(&doc), ChaosFaultKind::CoreRestart);
    }

    #[test]
    fn env_files_are_written_0600_without_secret_values() {
        let doc = document();
        let plan = build_plan(&doc, &[]).expect("plan");
        let dir = std::env::temp_dir().join(format!(
            "pgctl-lab-env-{}-{}",
            std::process::id(),
            util::now_unix()
        ));
        let paths = write_env_files(&doc, &plan, &dir).expect("write");
        assert!(!paths.is_empty());
        for path in &paths {
            let text = std::fs::read_to_string(path).expect("read");
            assert!(text.contains("PG_DB_PASSWORD=***"));
            assert!(!text.contains(secrets().value(crate::lab::secrets::PG_DB_PASSWORD)));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
