//! Shared object & asset storage daemon provisioning plan (P1-T04).
//!
//! Port of `deploy/provisioners/objectStorageProvisioner.ts` (service account, vault directories,
//! `object-storage.env`, systemd unit), the daemon half of `deploy/deploy.ts`
//! (`deployObjectStorageDaemon`: release binary, `daemon-reload`, enable/start/restart, readiness)
//! and the object-storage settings of `deploy/lib/configSchema.ts` + `deploy/lib/hostPlanner.ts`
//! (`objectStorageDaemonEnv`, `objectStorageCoreEnv`, the `object-storage` certificate bundle and
//! the firewall rule).
//!
//! The module is pure: it reads a [`PgctlConfig`] and returns data. Nothing here opens a socket,
//! reads a certificate or a secret, so `pgctl provision plan --target object-storage` is
//! deterministic and golden-comparable with the TypeScript provisioner (D0-T03).
//!
//! Port deviations (to be noted in historical compatibility notes by the coordinator):
//!
//! 1. the daemon is the Rust release binary `/opt/pg/current/bin/object-storage-daemon-rs serve`
//!    instead of a Bun checkout under `/opt/pg-object-storage-daemon`; the release switch stays the
//!    rollback mechanism for every Rust service (chapter 7 §10, the PM2 rollback trap);
//! 2. mTLS material is delivered through systemd `LoadCredential=` (AD-13) and read from
//!    `/run/credentials/<unit>/`, so the leaves and the key are never copied into the vault tree;
//! 3. the unit is `Type=notify` (the daemon calls `sd_notify`) and logs to the journal, so log
//!    rotation is a bounded journald drop-in instead of a file inside the vault;
//! 4. `object-storage.env` keeps the TypeScript path and keys, carries **no** secret, and only
//!    *names* the KEK keyring credential: the keyring itself is a `LoadCredential` file for the
//!    core nodes, never an environment value;
//! 5. the listener firewall rule is owned by `pgctl firewall` (the nftables plan of
//!    [`crate::firewall`]) — this plan reports it and refuses to apply when it is missing, instead
//!    of writing a second, conflicting ruleset.
//!
//! ```no_run
//! use pg_deploy_config::load_toml_file;
//! use pg_deploy_plan::object_storage::plan_object_storage;
//! use pg_deploy_plan::storage::ProvisionMode;
//!
//! let Ok(config) = load_toml_file(std::path::Path::new("pgctl.toml")) else {
//!     return;
//! };
//! let plan = plan_object_storage(&config, ProvisionMode::Update);
//! println!("{}", plan.to_json_pretty());
//! ```

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use pg_deploy_config::{validate, ConfigProblem, ImplKind, PgctlConfig};

use crate::storage::model::{
    ProvisionFinding, ProvisionHost, ProvisionMode, ProvisionPlan, ProvisionStep, ProvisionTarget,
    RestartPolicy, StepKind, VerifyExpect, PROVISION_PLAN_SCHEMA,
};
use crate::storage::render::shell_quote;
use crate::storage::sha256_hex;
use crate::storage::steps::{file_step, probe_step, script_step, verify_step};
use crate::systemd::{credentials_for, Credential};

/// JSON schema id of a rendered object-storage plan.
pub const OBJECT_STORAGE_PLAN_SCHEMA: &str = "pgctl.object-storage-plan/v1";

/// Unprivileged service account (TS `OBJECT_STORAGE_SERVICE_USER`).
pub const SERVICE_USER: &str = "pgobjstore";

/// Service group; the TS provisioner uses the user's own group.
pub const SERVICE_GROUP: &str = "pgobjstore";

/// State directory: `HOME`, the vault root and the trash/tmp trees live under it.
pub const STATE_DIR: &str = "/var/lib/pg-object-storage";

/// Vault sub-directories the daemon creates and needs writable.
pub const VAULT_SUBDIRS: [&str; 5] = ["hot", "cold", "quarantine", "tmp", ".trash"];
/// Per-plane subtrees (`<root>/live`, `<root>/sandbox`); the daemon isolates every plane.
pub const VAULT_PLANES: [&str; 2] = ["live", "sandbox"];

/// Directory of the environment file (TS `OBJECT_STORAGE_ENV_PATH`).
pub const ENV_DIR: &str = "/etc/pg-object-storage";

/// Environment file (TS `OBJECT_STORAGE_ENV_PATH` for the Bun daemon).
pub const ENV_PATH: &str = "/etc/pg-object-storage/object-storage.env";

/// systemd unit name (TS `OBJECT_STORAGE_UNIT_PATH` without `.service`).
pub const UNIT_NAME: &str = "pg-object-storage-daemon";

/// systemd unit path.
pub const UNIT_PATH: &str = "/etc/systemd/system/pg-object-storage-daemon.service";

/// Drop-in directory of the unit.
pub const UNIT_DROPIN_DIR: &str = "/etc/systemd/system/pg-object-storage-daemon.service.d";

/// Hardening/log-rate drop-in of the unit.
pub const UNIT_DROPIN_PATH: &str =
    "/etc/systemd/system/pg-object-storage-daemon.service.d/10-object-storage.conf";

/// Journald retention drop-in (log rotation for a journal-only daemon).
pub const JOURNALD_DROPIN_PATH: &str = "/etc/systemd/journald.conf.d/90-pg-object-storage.conf";

/// Release binary of the daemon (`pgctl release build` ships it).
pub const RELEASE_BINARY: &str = "/opt/pg/current/bin/object-storage-daemon-rs";

/// Health route of the daemon (`/v1/health`).
pub const HEALTH_PATH: &str = "/v1/health";

/// Credential directory root (`/etc/pg/credentials/<service>/`).
pub const CREDENTIALS_ROOT: &str = "/etc/pg/credentials";

/// Step id that installs the `LoadCredential` files (the executor uploads them here).
pub const CREDENTIALS_STEP_ID: &str = "install-credentials";

/// Step id of the service action (start/restart/readiness).
pub const SERVICE_STEP_ID: &str = "apply-daemon";

/// Stable finding codes. The `PROVISION_` prefix matches [`crate::storage::codes`].
pub mod codes {
    /// `services.object_storage.implementation` is not `rs`.
    pub const IMPL_NOT_RS: &str = "PROVISION_OBJECT_STORAGE_IMPL";
    /// `object_storage.bind` is neither empty, `0.0.0.0` nor the node's private IP.
    pub const BIND_INVALID: &str = "PROVISION_OBJECT_STORAGE_BIND";
    /// The listener port is zero.
    pub const PORT_INVALID: &str = "PROVISION_OBJECT_STORAGE_PORT";
    /// A per-plane KEK reference is missing (development) or not `secret:<name>`.
    pub const KEK_INVALID: &str = "PROVISION_OBJECT_STORAGE_KEK";
    /// A `LoadCredential` file has no known source (CA, server leaf, key or CRL).
    pub const CREDENTIAL_UNMAPPED: &str = "PROVISION_OBJECT_STORAGE_CREDENTIAL";
    /// The PKI leaves must be issued before `apply`.
    pub const PKI_LEAF_REQUIRED: &str = "PROVISION_OBJECT_STORAGE_PKI";
    /// `pgctl firewall` has no rule for the object-storage listener.
    pub const FIREWALL_RULE: &str = "PROVISION_OBJECT_STORAGE_FIREWALL";
    /// The no-op case: the tier is disabled and nothing is planned.
    pub const DISABLED: &str = "PROVISION_OBJECT_STORAGE_DISABLED";
    /// A rendered value cannot be written to an environment file portably.
    pub const ENV_VALUE: &str = "PROVISION_OBJECT_STORAGE_ENV_VALUE";
}

/// Where the bytes of one `LoadCredential` file come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CredentialSource {
    /// The internal CA certificate (`internal-ca.crt`).
    Ca,
    /// The daemon server certificate (`object-storage-daemon.crt`).
    ServerCert,
    /// The daemon server key (`object-storage-daemon.key`).
    ServerKey,
    /// The signed CRL (`crl.pem`) from the internal PKI.
    Crl,
}

/// Credential file carrying the LIVE per-plane KEK keyring.
pub const LIVE_KEK_FILE: &str = "object_storage_live_kek_keyring";
/// Credential file carrying the SANDBOX per-plane KEK keyring.
pub const SANDBOX_KEK_FILE: &str = "object_storage_sandbox_kek_keyring";
/// Compatibility alias file for the legacy shared keyring (non-production only).
pub const LEGACY_KEK_FILE: &str = "object_storage_kek_keyring";
/// Default secret-store name of the LIVE plane keyring.
pub const LIVE_KEK_SECRET: &str = "OBJECT_STORAGE_LIVE_KEK_KEYRING";
/// Default secret-store name of the SANDBOX plane keyring.
pub const SANDBOX_KEK_SECRET: &str = "OBJECT_STORAGE_SANDBOX_KEK_KEYRING";
/// Per-plane mTLS client CNs and the operator/backup identity ACL.
pub const CLIENT_PLANES: &str = "object-storage-live-client=LIVE;object-storage-sandbox-client=SANDBOX;object-storage-client=LIVE,SANDBOX;backup-client=LIVE,SANDBOX;backup-daemon=LIVE,SANDBOX";

/// One `LoadCredential` file the install step must place on the daemon host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CredentialPlacement {
    /// Credential id inside the unit (`tls-ca`, `kek`, ...).
    pub id: String,
    /// Absolute remote path (`/etc/pg/credentials/<service>/<file>`).
    pub path: String,
    /// File mode; always `0o400` (root-owned, read through the systemd credential store).
    pub mode: u32,
    /// Where the executor reads the bytes.
    pub source: CredentialSource,
    /// Secret-store name for a secret-backed placement; never a value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret_name: Option<String>,
}

/// Map a `LoadCredential` file name to its source.
#[must_use]
pub fn credential_source_for(file: &str) -> Option<CredentialSource> {
    match file {
        "internal-ca.crt" => Some(CredentialSource::Ca),
        "object-storage-daemon.crt" => Some(CredentialSource::ServerCert),
        "object-storage-daemon.key" => Some(CredentialSource::ServerKey),
        "crl.pem" => Some(CredentialSource::Crl),
        _ => None,
    }
}

/// Resolved settings of one object-storage daemon (pure data, safe to print).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ObjectStorageSettings {
    /// The tier is configured (`services.object_storage.enabled` or an `object-storage` host).
    pub enabled: bool,
    /// Planned service name (`pg-object-storage-daemon`, or a suffixed instance).
    pub service: String,
    /// systemd unit name.
    pub systemd_unit: String,
    /// Host id from `hosts[]` (`unassigned` when the role has no host).
    pub host: String,
    /// SSH address of the host.
    pub address: String,
    /// LAN address used for TLS SANs, firewall rules and the health probe.
    pub private_ip: String,
    /// Listener port.
    pub port: u16,
    /// Bind address written to `OBJECT_STORAGE_DAEMON_BIND_HOST`.
    pub bind_host: String,
    /// Vault root (`object_storage.root`).
    pub root_dir: String,
    /// Writable state directory (`HOME`).
    pub state_dir: String,
    /// Release binary the unit starts.
    pub binary_path: String,
    /// Environment file path.
    pub env_path: String,
    /// Unit path.
    pub unit_path: String,
    /// Unit drop-in path.
    pub unit_dropin_path: String,
    /// Journald drop-in path.
    pub journald_dropin_path: String,
    /// Service account.
    pub service_user: String,
    /// Service group.
    pub service_group: String,
    /// Certificate CNs/SANs allowed to call the daemon (`object_storage.allowed_client_cns`).
    pub allowed_client_cns: Vec<String>,
    /// mTLS is mandatory (always true outside `allow_insecure_http`).
    pub require_mtls: bool,
    /// Plaintext HTTP is allowed (development only; refused in production by validation).
    pub allow_insecure_http: bool,
    /// Active KEK version inside the keyring.
    pub active_kek_version: u32,
    /// Days a trashed object is kept (`OBJECT_STORAGE_TRASH_RETENTION_DAYS`).
    pub trash_retention_days: u32,
    /// Hours before an unreferenced object is collected (`OBJECT_STORAGE_GC_GRACE_HOURS`).
    pub gc_grace_hours: u32,
    /// Destructive orphan sweep; disabled while the sandbox plane shares the vault.
    pub orphan_sweep_enabled: bool,
    /// Core + backup private IPs the listener must accept.
    pub client_sources: Vec<String>,
    /// PKI directory used by the control-host health probe.
    pub pki_dir: String,
    /// `METRICS_BIND` (`127.0.0.1:9615`) when the observability stack is deployed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metrics_bind: Option<String>,
    /// Reference to the LIVE plane KEK keyring (`secret:<name>`), never the value.
    #[serde(skip)]
    pub live_kek_reference: Option<String>,
    /// Reference to the SANDBOX plane KEK keyring (`secret:<name>`), never the value.
    #[serde(skip)]
    pub sandbox_kek_reference: Option<String>,
}

impl ObjectStorageSettings {
    /// Resolve the settings for a document.
    ///
    /// The service name and port come from [`crate::plan`], so a suffixed multi-node instance uses
    /// the same unit name as the deployment plan.
    #[must_use]
    pub fn resolve(config: &PgctlConfig) -> Self {
        let desired = crate::plan::plan(config);
        let service = desired
            .services
            .iter()
            .find(|service| service.name.starts_with(UNIT_NAME));
        let host = service
            .map(|service| service.host.clone())
            .or_else(|| {
                config
                    .hosts_with_role(pg_deploy_config::Role::ObjectStorage)
                    .first()
                    .map(|host| host.name.clone())
            })
            .unwrap_or_else(|| "unassigned".to_owned());
        let planned_host = desired.host(&host);
        let private_ip = planned_host
            .map(|host| host.private_ip.clone())
            .or_else(|| {
                config
                    .hosts
                    .iter()
                    .find(|candidate| candidate.name == host)
                    .map(|candidate| candidate.peer_address().to_owned())
            })
            .unwrap_or_default();
        let configured_bind = config.object_storage.bind.trim().to_owned();
        let bind_host = if configured_bind.is_empty() {
            if private_ip.is_empty() {
                "127.0.0.1".to_owned()
            } else {
                private_ip.clone()
            }
        } else {
            configured_bind
        };
        let unit = service
            .map(|service| service.systemd_unit.clone())
            .unwrap_or_else(|| UNIT_NAME.to_owned());
        let service_name = service
            .map(|service| service.name.clone())
            .unwrap_or_else(|| UNIT_NAME.to_owned());
        let port = service
            .map(|service| service.port)
            .unwrap_or(pg_deploy_config::OBJECT_STORAGE_PORT);
        let mut client_sources = client_sources(config);
        client_sources.sort();
        client_sources.dedup();
        Self {
            enabled: config.object_storage_active(),
            service: service_name,
            systemd_unit: unit.clone(),
            host,
            address: planned_host
                .map(|host| host.address.clone())
                .unwrap_or_default(),
            private_ip,
            port,
            bind_host,
            root_dir: config.object_storage.root.clone(),
            state_dir: STATE_DIR.to_owned(),
            binary_path: RELEASE_BINARY.to_owned(),
            env_path: ENV_PATH.to_owned(),
            unit_path: if unit == UNIT_NAME {
                UNIT_PATH.to_owned()
            } else {
                format!("/etc/systemd/system/{unit}.service")
            },
            unit_dropin_path: if unit == UNIT_NAME {
                UNIT_DROPIN_PATH.to_owned()
            } else {
                format!("/etc/systemd/system/{unit}.service.d/10-object-storage.conf")
            },
            journald_dropin_path: JOURNALD_DROPIN_PATH.to_owned(),
            service_user: SERVICE_USER.to_owned(),
            service_group: SERVICE_GROUP.to_owned(),
            allowed_client_cns: config.object_storage.allowed_client_cns.clone(),
            require_mtls: !config.object_storage.allow_insecure_http,
            allow_insecure_http: config.object_storage.allow_insecure_http,
            active_kek_version: config.object_storage.active_kek_version,
            trash_retention_days: config.object_storage.trash_retention_days,
            gc_grace_hours: config.object_storage.gc_grace_hours,
            // The vault is physically plane-scoped (`<root>/live` and `<root>/sandbox`) and the
            // daemon API is plane-prefixed, so the orphan sweep only lists the caller's plane.
            orphan_sweep_enabled: true,
            client_sources,
            pki_dir: config.tls.pki_dir.clone(),
            metrics_bind: crate::metrics::metrics_bind_for(config, UNIT_NAME),
            // Production never falls back to the legacy shared `kek`: each plane must carry its
            // own explicit reference (validation refuses a missing per-plane key).
            live_kek_reference: if config.is_production() {
                config.object_storage.live_kek.clone()
            } else {
                config
                    .object_storage
                    .live_kek_reference()
                    .map(str::to_owned)
            },
            sandbox_kek_reference: if config.is_production() {
                config.object_storage.sandbox_kek.clone()
            } else {
                config
                    .object_storage
                    .sandbox_kek_reference()
                    .map(str::to_owned)
            },
        }
    }

    /// `/run/credentials/<unit>` — the systemd credential directory the unit reads.
    #[must_use]
    pub fn credentials_dir(&self) -> String {
        // systemd names the directory after the full unit name (`<unit>.service`).
        if self.systemd_unit.ends_with(".service") {
            format!("/run/credentials/{}", self.systemd_unit)
        } else {
            format!("/run/credentials/{}.service", self.systemd_unit)
        }
    }

    /// URL of the health route.
    #[must_use]
    pub fn health_url(&self) -> String {
        let scheme = if self.allow_insecure_http {
            "http"
        } else {
            "https"
        };
        format!(
            "{scheme}://{}:{}{path}",
            bracketed(&self.private_ip),
            self.port,
            path = HEALTH_PATH
        )
    }
}

/// The listener firewall rule `pgctl firewall` must carry (reporting only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ObjectStorageFirewall {
    /// Listener port.
    pub port: u16,
    /// Allowed sources (core and backup private IPs).
    pub sources: Vec<String>,
    /// Rule comment rendered into the nftables plan.
    pub comment: String,
}

/// The complete plan for the daemon host plus the checks the control host runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ObjectStoragePlan {
    /// Schema id ([`OBJECT_STORAGE_PLAN_SCHEMA`]).
    pub schema: &'static str,
    /// Generator and version.
    pub generator: &'static str,
    /// Environment the plan was rendered for.
    pub environment: String,
    /// Fresh or update.
    pub mode: ProvisionMode,
    /// SHA-256 over the identity of the plan (without this field).
    pub fingerprint: String,
    /// Blocking and advisory findings.
    pub findings: Vec<ProvisionFinding>,
    /// Operator notes (deviations, deferred features).
    pub notes: Vec<String>,
    /// Resolved settings; `None` only when the document has no hosts at all.
    pub settings: Option<ObjectStorageSettings>,
    /// The single host that runs the daemon (`None` when nothing is planned).
    pub host: Option<ProvisionHost>,
    /// `LoadCredential` files the executor must place before starting the unit.
    pub credentials: Vec<CredentialPlacement>,
    /// Control-host mTLS health probe (also used by `pgctl` after `apply`).
    pub readiness: Option<HealthProbe>,
    /// Firewall rule the nftables plan must contain.
    pub firewall: Option<ObjectStorageFirewall>,
    /// Fragment the core nodes consume (the TypeScript `objectStorageCoreEnv`).
    pub core_env: BTreeMap<String, String>,
    /// The exact probe command an operator can paste (documented in the plan).
    pub readiness_command: Option<String>,
}

impl ObjectStoragePlan {
    /// Number of blocking findings.
    #[must_use]
    pub fn error_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|finding| finding.is_error())
            .count()
    }

    /// True when the plan may be applied.
    #[must_use]
    pub fn is_applicable(&self) -> bool {
        self.error_count() == 0
    }

    /// Total steps across the planned host.
    #[must_use]
    pub fn step_count(&self) -> usize {
        self.host.as_ref().map_or(0, |host| host.steps.len())
    }

    /// Redacted JSON representation (`pgctl provision plan --target object-storage`).
    #[must_use]
    pub fn to_json_pretty(&self) -> String {
        let value = serde_json::to_value(self).unwrap_or(serde_json::Value::Null);
        let value = crate::storage::redact::redact_value(&value);
        serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned())
    }

    /// Human summary lines for a terminal.
    #[must_use]
    pub fn summary_lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "{} object-storage plan ({}): {} step(s), {} error(s), {} warning(s)",
            self.environment,
            self.mode,
            self.step_count(),
            self.error_count(),
            self.findings.len().saturating_sub(self.error_count())
        )];
        if let Some(settings) = &self.settings {
            lines.push(format!(
                "  host {} ({}:{}) service {} user {}",
                settings.host,
                settings.private_ip,
                settings.port,
                settings.systemd_unit,
                settings.service_user
            ));
            lines.push(format!(
                "  vault {} mTLS {}{}",
                settings.root_dir,
                if settings.require_mtls { "on" } else { "off" },
                if settings.allow_insecure_http {
                    " (OBJECT_STORAGE_ALLOW_INSECURE_HTTP)"
                } else {
                    ""
                }
            ));
        }
        for finding in &self.findings {
            lines.push(format!("  {finding}"));
        }
        for note in &self.notes {
            lines.push(format!("  note: {note}"));
        }
        if let Some(command) = &self.readiness_command {
            lines.push(format!("  probe {command}"));
        }
        lines.push(format!("  fingerprint {}", self.fingerprint));
        lines
    }

    /// Convert to the generic provision plan so `pgctl provision plan|apply --target
    /// object-storage` uses the same D5 executor, markers and reporting as the storage targets.
    #[must_use]
    pub fn into_provision_plan(self) -> ProvisionPlan {
        ProvisionPlan {
            schema: PROVISION_PLAN_SCHEMA,
            generator: self.generator,
            environment: self.environment,
            target: ProvisionTarget::ObjectStorage,
            mode: self.mode,
            fingerprint: self.fingerprint,
            findings: self.findings,
            hosts: self.host.into_iter().collect(),
            notes: self.notes,
        }
    }
}

/// Build the object-storage plan.
///
/// Never panics and never fails: an invalid document still produces a plan with every blocking
/// reason attached, so `pgctl provision plan` cannot hide a problem behind an empty step list.
#[must_use]
pub fn plan_object_storage(config: &PgctlConfig, mode: ProvisionMode) -> ObjectStoragePlan {
    let settings = ObjectStorageSettings::resolve(config);
    let mut plan = ObjectStoragePlan {
        schema: OBJECT_STORAGE_PLAN_SCHEMA,
        generator: crate::storage::GENERATOR,
        environment: config.deployment.environment.as_str().to_owned(),
        mode,
        fingerprint: String::new(),
        findings: Vec::new(),
        notes: Vec::new(),
        settings: Some(settings.clone()),
        host: None,
        credentials: Vec::new(),
        readiness: None,
        firewall: None,
        core_env: BTreeMap::new(),
        readiness_command: None,
    };
    plan.findings = relevant_findings(config, &settings);

    if !settings.enabled {
        plan.notes.push(
            "services.object_storage.enabled = false and no host carries role \"object-storage\": \
             nothing is planned"
                .to_owned(),
        );
        plan.fingerprint = fingerprint(&plan);
        return plan;
    }
    if settings.host.is_empty() || settings.host == "unassigned" {
        plan.findings.push(ProvisionFinding::error(
            crate::storage::codes::HOST_MISSING,
            "hosts",
            "the object-storage daemon needs one host with role = \"object-storage\"",
        ));
        plan.fingerprint = fingerprint(&plan);
        return plan;
    }

    plan.notes.push(
        "the daemon runs the release binary (/opt/pg/current/bin/object-storage-daemon-rs): \
         switching the release is the rollback, as for every Rust service"
            .to_owned(),
    );
    plan.notes.push(
        "mTLS material is delivered through systemd LoadCredential and read from \
         /run/credentials/<unit>/; no certificate or key is copied into the vault tree"
            .to_owned(),
    );
    plan.notes.push(
        "the daemon logs to the journal; rotation is the bounded journald drop-in \
         /etc/systemd/journald.conf.d/90-pg-object-storage.conf"
            .to_owned(),
    );
    plan.notes.push(
        "the vault daemon only stores/streams ciphertext and does not receive a KEK keyring; \
         the per-plane keyrings are delivered directly to the matching core and to the backup daemon"
            .to_owned(),
    );
    plan.notes.push(
        "the listener firewall rule belongs to `pgctl firewall` (nftables); this plan reports it \
         and refuses to apply when it is missing instead of writing a second ruleset"
            .to_owned(),
    );
    if !settings.orphan_sweep_enabled {
        plan.notes.push(
            "SANDBOX_ENABLED shares this vault with the Live plane: the destructive orphan sweep is \
             disabled (OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED=false), per-row GC and scrub stay on"
                .to_owned(),
        );
    }
    if mode == ProvisionMode::Fresh {
        plan.notes.push(
            "fresh mode: the service account, the vault tree and the unit are created; an existing \
             vault is never deleted"
                .to_owned(),
        );
    }

    let credentials = match credential_placements(&settings, &mut plan.findings) {
        Some(credentials) => credentials,
        None => {
            plan.fingerprint = fingerprint(&plan);
            return plan;
        }
    };
    plan.credentials = credentials;
    plan.firewall = Some(ObjectStorageFirewall {
        port: settings.port,
        sources: settings.client_sources.clone(),
        comment: "object-storage-daemon mTLS from core + backup nodes".to_owned(),
    });
    check_firewall_rule(config, &settings, &mut plan.findings);
    check_pki_reference(&settings, &mut plan.findings);
    plan.core_env = render_core_env(&settings);

    let probe = HealthProbe::from_settings(&settings);
    plan.readiness_command = Some(probe.command());
    plan.readiness = Some(probe);

    plan.host = Some(ProvisionHost {
        id: settings.host.clone(),
        address: settings.address.clone(),
        role: "object-storage".to_owned(),
        service: settings.service.clone(),
        port: settings.port,
        cluster: None,
        steps: daemon_steps(&settings, &plan.credentials),
    });
    plan.fingerprint = fingerprint(&plan);
    plan
}

/// Validation findings that belong to the object-storage tier, plus plan-only checks.
fn relevant_findings(
    config: &PgctlConfig,
    settings: &ObjectStorageSettings,
) -> Vec<ProvisionFinding> {
    let mut findings: Vec<ProvisionFinding> = validate(config)
        .into_iter()
        .filter(is_object_storage_problem)
        .map(|problem| ProvisionFinding {
            code: problem.code.to_owned(),
            path: problem.path,
            message: problem.message,
            severity: problem.severity,
        })
        .collect();
    if !settings.enabled {
        findings.push(ProvisionFinding::warning(
            codes::DISABLED,
            "services.object_storage.enabled",
            "the object-storage tier is not configured; nothing is planned",
        ));
        return findings;
    }
    if config.services.object_storage.implementation != ImplKind::Rs {
        findings.push(ProvisionFinding::error(
            codes::IMPL_NOT_RS,
            "services.object_storage.implementation",
            "set implementation = \"rs\": pgctl ships object-storage-daemon-rs, not the Bun daemon",
        ));
    }
    if settings.port == 0 {
        findings.push(ProvisionFinding::error(
            codes::PORT_INVALID,
            "services.object_storage.port",
            "the listener port must be between 1 and 65535",
        ));
    }
    let configured_bind = settings.bind_host.ne(&settings.private_ip)
        && settings.bind_host != "0.0.0.0"
        && !settings.bind_host.is_empty();
    if configured_bind {
        findings.push(ProvisionFinding::error(
            codes::BIND_INVALID,
            "object_storage.bind",
            format!(
                "must be empty, 0.0.0.0 or the node private IP ({}), not {}",
                settings.private_ip, settings.bind_host
            ),
        ));
    }
    for (plane, path, reference, expected_secret) in [
        (
            "LIVE",
            "object_storage.live_kek",
            settings.live_kek_reference.as_deref(),
            LIVE_KEK_SECRET,
        ),
        (
            "SANDBOX",
            "object_storage.sandbox_kek",
            settings.sandbox_kek_reference.as_deref(),
            SANDBOX_KEK_SECRET,
        ),
    ] {
        match reference {
            Some(reference)
                if reference.starts_with("secret:") && reference.len() > "secret:".len() =>
            {
                let name = reference.trim_start_matches("secret:");
                if !name.eq_ignore_ascii_case(expected_secret) {
                    findings.push(ProvisionFinding::warning(
                        codes::KEK_INVALID,
                        path,
                        format!(
                            "the {plane} keyring is delivered from secret:{name}; the default is {} (the credential file name is fixed)",
                            expected_secret
                        ),
                    ));
                }
            }
            Some(_) => findings.push(ProvisionFinding::error(
                codes::KEK_INVALID,
                path,
                "must be a reference (secret:<name>): key material never belongs in pgctl.toml",
            )),
            None => findings.push(ProvisionFinding::warning(
                codes::KEK_INVALID,
                path,
                format!(
                    "no {plane} KEK reference: the {plane} core cannot seal objects; required in production"
                ),
            )),
        }
    }
    if settings.allowed_client_cns.is_empty() {
        findings.push(ProvisionFinding::error(
            codes::CREDENTIAL_UNMAPPED,
            "object_storage.allowed_client_cns",
            "at least one client CN or SAN must be allowed",
        ));
    }
    findings
}

fn is_object_storage_problem(problem: &ConfigProblem) -> bool {
    problem.code.starts_with("OBJECT_STORAGE")
        || problem.code == pg_deploy_config::codes::MULTI_NODE_SHARED_STORAGE_REQUIRED
        || problem.path.starts_with("object_storage")
        || problem.path.starts_with("services.object_storage")
}

/// Core hosts plus the backup host are the only sources allowed to reach the vault.
fn client_sources(config: &PgctlConfig) -> Vec<String> {
    let mut sources: Vec<String> = config
        .hosts_with_role(pg_deploy_config::Role::Core)
        .into_iter()
        .map(|host| host.peer_address().to_owned())
        .collect();
    if let Some(backup) = config.first_host_with_role(pg_deploy_config::Role::Backup) {
        let address = backup.peer_address().to_owned();
        if !sources.contains(&address) {
            sources.push(address);
        }
    }
    sources
}

fn check_firewall_rule(
    config: &PgctlConfig,
    settings: &ObjectStorageSettings,
    findings: &mut Vec<ProvisionFinding>,
) {
    let plans = crate::firewall::plan_firewall(config);
    let Some(plan) = plans.iter().find(|plan| plan.host == settings.host) else {
        findings.push(ProvisionFinding::error(
            codes::FIREWALL_RULE,
            "network.lan_allowlist",
            format!(
                "no firewall plan for host {}; run `pgctl firewall plan` before applying",
                settings.host
            ),
        ));
        return;
    };
    let rule = plan
        .rules
        .iter()
        .find(|rule| rule.port == settings.port && rule.comment.contains("object storage"));
    match rule {
        Some(rule) if rule.from.is_empty() => findings.push(ProvisionFinding::error(
            codes::FIREWALL_RULE,
            "network.lan_allowlist",
            "the object-storage listener rule allows any source; restrict it to the core/backup hosts",
        )),
        Some(rule) => {
            for source in &settings.client_sources {
                if !rule.from.iter().any(|cidr| cidr.starts_with(source)) {
                    findings.push(ProvisionFinding::error(
                        codes::FIREWALL_RULE,
                        "network.lan_allowlist",
                        format!("the object-storage rule does not allow {source}"),
                    ));
                }
            }
        }
        None => findings.push(ProvisionFinding::error(
            codes::FIREWALL_RULE,
            "hosts",
            format!(
                "no nftables rule allows port {} from the core/backup hosts; run `pgctl firewall plan`",
                settings.port
            ),
        )),
    }
}

fn check_pki_reference(settings: &ObjectStorageSettings, findings: &mut Vec<ProvisionFinding>) {
    if settings.allow_insecure_http {
        findings.push(ProvisionFinding::warning(
            codes::PKI_LEAF_REQUIRED,
            "object_storage.allow_insecure_http",
            "plaintext HTTP is allowed on this host; only for an isolated development deployment",
        ));
        return;
    }
    findings.push(ProvisionFinding::warning(
        codes::PKI_LEAF_REQUIRED,
        "tls.pki_dir",
        format!(
            "apply needs object-storage-daemon, object-storage-live-client, object-storage-sandbox-client and object-storage-client leaves in {} (run `pgctl pki issue` first)",
            settings.pki_dir
        ),
    ));
}

/// Map every `LoadCredential` file of the daemon to a placement, or fail closed.
fn credential_placements(
    settings: &ObjectStorageSettings,
    findings: &mut Vec<ProvisionFinding>,
) -> Option<Vec<CredentialPlacement>> {
    let credentials = credentials_for(&settings.service);
    if credentials.is_empty() {
        findings.push(ProvisionFinding::error(
            codes::CREDENTIAL_UNMAPPED,
            "services.object_storage",
            "the unit declares no LoadCredential files for this service name",
        ));
        return None;
    }
    let mut placements = Vec::with_capacity(credentials.len());
    for credential in &credentials {
        let file = credential.path.rsplit('/').next().unwrap_or_default();
        let Some(source) = credential_source_for(file) else {
            findings.push(ProvisionFinding::error(
                codes::CREDENTIAL_UNMAPPED,
                "services.object_storage",
                format!("LoadCredential {file} has no known source (CA, server leaf, key or CRL)"),
            ));
            return None;
        };
        placements.push(CredentialPlacement {
            id: credential.id.clone(),
            path: credential.path.clone(),
            mode: 0o400,
            source,
            secret_name: None,
        });
    }
    Some(placements)
}

/// Ordered environment pairs of `object-storage.env`.
///
/// The first nine pairs are the TypeScript `objectStorageDaemonEnv` contract (the daemon reads
/// them); the rest are the core-side policy keys the operator debugs with, echoed here so one file
/// documents the whole tier. No pair ever carries a secret value.
#[must_use]
pub fn env_pairs(settings: &ObjectStorageSettings) -> Vec<(String, String)> {
    let credentials = settings.credentials_dir();
    // systemd places each `LoadCredential=<id>:<source>` file under `$CREDENTIALS_DIRECTORY/<id>`,
    // so the paths name the credential ids of `systemd::credentials_for`, not the source files.
    let tls = |file: &str| {
        if settings.allow_insecure_http {
            String::new()
        } else {
            format!("{credentials}/{file}")
        }
    };
    let mut pairs = vec![
        ("NODE_ENV".to_owned(), "production".to_owned()),
        (
            "OBJECT_STORAGE_DAEMON_BIND_HOST".to_owned(),
            settings.bind_host.clone(),
        ),
        (
            "OBJECT_STORAGE_DAEMON_PORT".to_owned(),
            settings.port.to_string(),
        ),
        (
            "OBJECT_STORAGE_ROOT_DIR".to_owned(),
            settings.root_dir.clone(),
        ),
        (
            "OBJECT_STORAGE_DAEMON_TLS_CA_PATH".to_owned(),
            tls("tls-ca"),
        ),
        (
            "OBJECT_STORAGE_DAEMON_TLS_CERT_PATH".to_owned(),
            tls("tls-server-cert"),
        ),
        (
            "OBJECT_STORAGE_DAEMON_TLS_KEY_PATH".to_owned(),
            tls("tls-server-key"),
        ),
        (
            "OBJECT_STORAGE_ALLOWED_CLIENT_CNS".to_owned(),
            settings.allowed_client_cns.join(","),
        ),
        (
            "OBJECT_STORAGE_REQUIRE_MTLS".to_owned(),
            if settings.require_mtls {
                "true"
            } else {
                "false"
            }
            .to_owned(),
        ),
        // One shared daemon serves physically isolated per-plane stores (`<root>/live` and
        // `<root>/sandbox`). New pgos2 envelopes bind their plane in the AAD and derive an
        // independent KEK via HKDF; the daemon enforces the client identity ACL per plane.
        (
            "OBJECT_STORAGE_PLANES".to_owned(),
            "LIVE,SANDBOX".to_owned(),
        ),
        (
            "OBJECT_STORAGE_CLIENT_PLANES".to_owned(),
            CLIENT_PLANES.to_owned(),
        ),
        // Core-side policy, echoed for operators; the daemon ignores these keys.
        (
            "OBJECT_STORAGE_ALLOW_INSECURE_HTTP".to_owned(),
            if settings.allow_insecure_http {
                "true"
            } else {
                "false"
            }
            .to_owned(),
        ),
        (
            "OBJECT_STORAGE_ACTIVE_KEK_VERSION".to_owned(),
            settings.active_kek_version.to_string(),
        ),
        (
            "OBJECT_STORAGE_TRASH_RETENTION_DAYS".to_owned(),
            settings.trash_retention_days.to_string(),
        ),
        (
            "OBJECT_STORAGE_GC_GRACE_HOURS".to_owned(),
            settings.gc_grace_hours.to_string(),
        ),
        (
            "OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED".to_owned(),
            if settings.orphan_sweep_enabled {
                "true"
            } else {
                "false"
            }
            .to_owned(),
        ),
    ];
    if let Some(bind) = &settings.metrics_bind {
        pairs.push((crate::metrics::METRICS_BIND_ENV.to_owned(), bind.clone()));
    }
    pairs
}

/// True when `value` can be written to an `EnvironmentFile` that bash also sources.
///
/// `envAssign` of the TypeScript engine rejects NUL, CR/LF and a single quote for the same reason:
/// systemd's parser has no escape for the bash `'\''` idiom.
#[must_use]
pub fn env_value_is_portable(value: &str) -> bool {
    !value.contains('\'') && !value.contains('\n') && !value.contains('\r') && !value.contains('\0')
}

/// Render `object-storage.env` (`KEY='value'`, one pair per line).
///
/// Fails closed on a value systemd and bash cannot agree on, so a broken file is never written.
pub fn render_env_file(settings: &ObjectStorageSettings) -> Result<String, String> {
    let mut text = format!(
        "# managed by pgctl {}, do not edit\n# component: object-storage-daemon\n\
         # The KEK keyring is a LoadCredential file for the core nodes; only its credential name \
         appears below.\n",
        crate::storage::GENERATOR_VERSION
    );
    for (key, value) in env_pairs(settings) {
        if !env_value_is_portable(&value) {
            return Err(format!(
                "{key} cannot be written to an environment file (NUL, newline or single quote)"
            ));
        }
        text.push_str(&format!("{key}='{value}'\n"));
    }
    Ok(text)
}

/// Fragment the core nodes consume (TypeScript `objectStorageCoreEnv`).
///
/// The KEK value is never part of it: the core receives the keyring as a credential and this map
/// names the secret reference only.
#[must_use]
pub fn render_core_env(settings: &ObjectStorageSettings) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    env.insert(
        "OBJECT_STORAGE_ROOT_DIR".to_owned(),
        settings.root_dir.clone(),
    );
    env.insert(
        "OBJECT_STORAGE_ACTIVE_KEK_VERSION".to_owned(),
        settings.active_kek_version.to_string(),
    );
    env.insert(
        "OBJECT_STORAGE_TRASH_RETENTION_DAYS".to_owned(),
        settings.trash_retention_days.to_string(),
    );
    env.insert(
        "OBJECT_STORAGE_GC_GRACE_HOURS".to_owned(),
        settings.gc_grace_hours.to_string(),
    );
    env.insert(
        "OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED".to_owned(),
        if settings.orphan_sweep_enabled {
            "true"
        } else {
            "false"
        }
        .to_owned(),
    );
    env.insert(
        "OBJECT_STORAGE_ALLOW_INSECURE_HTTP".to_owned(),
        if settings.allow_insecure_http {
            "true"
        } else {
            "false"
        }
        .to_owned(),
    );
    if let Some(reference) = settings.live_kek_reference.as_deref() {
        let name = reference.strip_prefix("secret:").unwrap_or(LIVE_KEK_SECRET);
        env.insert(
            "OBJECT_STORAGE_LIVE_KEK_REFERENCE".to_owned(),
            name.to_owned(),
        );
    }
    if let Some(reference) = settings.sandbox_kek_reference.as_deref() {
        let name = reference
            .strip_prefix("secret:")
            .unwrap_or(SANDBOX_KEK_SECRET);
        env.insert(
            "OBJECT_STORAGE_SANDBOX_KEK_REFERENCE".to_owned(),
            name.to_owned(),
        );
    }
    // Every core gets the shared vault URL: a production core with no daemon URL now fails
    // closed (the Rust `createBlobStore` parity guard), so omitting it for a plaintext test vault
    // would 503 every storage route. TS emits http/https by the same flag (`hostPlanner.ts`).
    let scheme = if settings.allow_insecure_http {
        "http"
    } else {
        "https"
    };
    env.insert(
        "OBJECT_STORAGE_DAEMON_URL".to_owned(),
        format!(
            "{scheme}://{}:{}",
            bracketed(&settings.private_ip),
            settings.port
        ),
    );
    if settings.require_mtls {
        env.insert(
            "OBJECT_STORAGE_TLS_CA_PATH".to_owned(),
            "shared/certs/internal-ca.crt".to_owned(),
        );
        env.insert(
            "OBJECT_STORAGE_TLS_CLIENT_CERT_PATH".to_owned(),
            "shared/certs/object-storage-live-client.crt".to_owned(),
        );
        env.insert(
            "OBJECT_STORAGE_TLS_CLIENT_KEY_PATH".to_owned(),
            "shared/certs/object-storage-live-client.key".to_owned(),
        );
    }
    env
}

/// Core environment fragment for one execution plane (`LIVE` or `SANDBOX`).
///
/// The client certificate paths differ per plane; the actual deployed core units deliver them as
/// systemd `LoadCredential` secrets (only the matching plane leaf is placed on each core).
#[must_use]
pub fn render_core_env_for_plane(
    settings: &ObjectStorageSettings,
    plane: &str,
) -> BTreeMap<String, String> {
    let mut env = render_core_env(settings);
    if settings.require_mtls {
        let leaf = if plane.trim().eq_ignore_ascii_case("SANDBOX") {
            "object-storage-sandbox-client"
        } else {
            "object-storage-live-client"
        };
        env.insert(
            "OBJECT_STORAGE_TLS_CLIENT_CERT_PATH".to_owned(),
            format!("shared/certs/{leaf}.crt"),
        );
        env.insert(
            "OBJECT_STORAGE_TLS_CLIENT_KEY_PATH".to_owned(),
            format!("shared/certs/{leaf}.key"),
        );
    }
    env
}

/// Render the daemon unit (hardened, `Type=notify`, release binary).
#[must_use]
pub fn render_unit(settings: &ObjectStorageSettings, credentials: &[Credential]) -> String {
    let mut credential_lines = String::new();
    for credential in credentials {
        credential_lines.push_str(&format!(
            "LoadCredential={}:{}\n",
            credential.id, credential.path
        ));
    }
    let credential_dir = format!("{}/{}", CREDENTIALS_ROOT, settings.service);
    format!(
        "\
# managed by pgctl, do not edit
# shared object vault: mTLS only, state in {state}, binary from the release
[Unit]
Description={unit} (shared object storage, {impl_} implementation, port {port})
Documentation=file:/opt/pg/releases/current/manifest.json
After=network-online.target
Wants=network-online.target
StartLimitIntervalSec=0

[Service]
Type=notify
User={user}
Group={group}
EnvironmentFile={env}
Environment=HOME={state}
{metrics}ExecStart={binary} serve
{credentials}Restart=always
RestartSec=3
TimeoutStopSec=30
LimitNOFILE=1048576
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
ProtectClock=yes
ProtectHostname=yes
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6
RestrictNamespaces=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
CapabilityBoundingSet=
AmbientCapabilities=
SystemCallFilter=@system-service
SystemCallErrorNumber=EPERM
UMask=0027
ReadWritePaths={state}
ReadWritePaths={root}
# credentials: {credential_dir} is delivered through LoadCredential by pgctl

[Install]
WantedBy=multi-user.target
",
        unit = settings.systemd_unit,
        impl_ = "rs",
        port = settings.port,
        user = settings.service_user,
        group = settings.service_group,
        env = settings.env_path,
        state = settings.state_dir,
        root = settings.root_dir,
        binary = settings.binary_path,
        metrics = match &settings.metrics_bind {
            Some(bind) => format!("Environment={}\n", crate::metrics::metrics_env_line(bind)),
            None => String::new(),
        },
        credential_dir = credential_dir,
        credentials = credential_lines,
    )
}

/// Render the unit drop-in: log rate limits, journal-only output and the doc directory contract.
#[must_use]
pub fn render_unit_dropin(settings: &ObjectStorageSettings) -> String {
    format!(
        "\
# managed by pgctl, do not edit
# object-storage-daemon: journal-only logging with a bounded rate, and a longer drain for
# in-flight uploads (the daemon streams up to 1.2 GB per request).
[Service]
StandardOutput=journal
StandardError=journal
SyslogIdentifier={unit}
LogRateLimitIntervalSec=30s
LogRateLimitBurst=2000
Restart=always
RestartSec=3
TimeoutStopSec=30
LimitNOFILE=1048576
ReadWritePaths={state}
ReadWritePaths={root}
",
        unit = settings.systemd_unit,
        state = settings.state_dir,
        root = settings.root_dir,
    )
}

/// Render the journald retention drop-in (log rotation without a file in the vault).
///
/// The cap is host-wide, which is why the object-storage node is a dedicated node: it bounds the
/// journal so a noisy client cannot fill the vault disk.
#[must_use]
pub fn render_journald_dropin(settings: &ObjectStorageSettings) -> String {
    let days = settings.trash_retention_days.max(7);
    format!(
        "\
# managed by pgctl, do not edit
# host-wide journald cap for the shared object vault node: {days} days, rate-limited clients
[Journal]
MaxRetentionSec={days}day
SystemMaxUse=2G
SystemMaxFileSize=256M
RateLimitIntervalSec=30s
RateLimitBurst=2000
"
    )
}

/// Script that creates the service account and the state directory (TS `userSetupCmd`).
#[must_use]
pub fn render_service_account_script(settings: &ObjectStorageSettings) -> String {
    let user = shell_quote(&settings.service_user);
    let group = shell_quote(&settings.service_group);
    let home = shell_quote(&settings.state_dir);
    format!(
        "set -eu
command -v useradd >/dev/null 2>&1 || {{ echo 'useradd is required (shadow-utils)' >&2; exit 1; }}
getent group {group} >/dev/null 2>&1 || groupadd --system {group}
id -u {user} >/dev/null 2>&1 || useradd --system --gid {group} --home {home} --shell /usr/sbin/nologin {user}
install -d -m 0750 -o {user} -g {group} {home}"
    )
}

/// Script that creates the vault tree (TS `install -d` line of the provisioner).
#[must_use]
pub fn render_state_dirs_script(settings: &ObjectStorageSettings) -> String {
    let user = shell_quote(&settings.service_user);
    let group = shell_quote(&settings.service_group);
    let root = shell_quote(&settings.root_dir);
    let mut dirs = vec![root.clone()];
    for plane in VAULT_PLANES {
        let plane_root = format!("{}/{}", settings.root_dir, plane);
        dirs.push(shell_quote(&plane_root));
        for sub in VAULT_SUBDIRS {
            dirs.push(shell_quote(&format!("{plane_root}/{sub}")));
        }
    }
    format!(
        "set -eu\ninstall -d -m 0750 -o {user} -g {group} {dirs}",
        dirs = dirs.join(" ")
    )
}

/// Script that restarts journald only when its drop-in changed.
#[must_use]
pub fn render_journald_apply_script() -> String {
    "set -u
systemctl daemon-reload
systemctl try-restart systemd-journald >/dev/null 2>&1 || true
echo __PG_APPLY__=journald"
        .to_owned()
}

/// Script that starts or restarts the daemon and waits for the unit to become active.
///
/// The step only runs when one of its inputs changed (its idempotency check hashes the env file,
/// the unit, the drop-in and the binary path), so `changed = 1` is correct here: a run means
/// "converge the service to the files just written".
#[must_use]
pub fn render_apply_script(settings: &ObjectStorageSettings, command_timeout_secs: u32) -> String {
    let unit = shell_quote(&settings.systemd_unit);
    let binary = shell_quote(&settings.binary_path);
    let ready = (command_timeout_secs / 2).clamp(30, 300);
    format!(
        "set -u
if [ ! -x {binary} ]; then echo 'the release binary is missing: run `pgctl deploy` (or `pgctl release build`+switch) first' >&2; exit 1; fi
systemctl daemon-reload
systemctl enable {unit} >/dev/null 2>&1 || true
if ! systemctl is-active --quiet {unit}; then
  systemctl start {unit}
  echo __PG_APPLY__=started
else
  systemctl restart {unit}
  echo __PG_APPLY__=restarted
fi
for i in $(seq 1 {ready}); do
  systemctl is-active --quiet {unit} && exit 0
  sleep 1
done
echo 'the object-storage daemon did not become active within {ready}s; see journalctl -u {unit}' >&2
journalctl -u {unit} -n 20 --no-pager -q >&2 || true
exit 1"
    )
}

/// The on-host verification script of the `LoadCredential` placement.
#[must_use]
pub fn render_credential_check_script(credentials: &[CredentialPlacement]) -> String {
    let mut script = String::from("set -euo pipefail\n");
    for credential in credentials {
        let path = shell_quote(&credential.path);
        script.push_str(&format!("test -s {path}\n"));
        script.push_str(&format!(
            "test \"$(stat -c '%U:%G %a' {path})\" = \"root:root {:o}\"\n",
            credential.mode
        ));
    }
    script
}

/// Verify that the daemon refuses a TLS client without a certificate (mTLS is enforced).
///
/// Uses `curl --cacert` against `/v1/health` rather than `openssl s_client </dev/null` because in
/// TLS 1.3 (rustls) the server sends its `certificate_required` alert after the client's
/// `Finished` flight; `s_client -no_ign_eof </dev/null` closes on stdin EOF and exits 0 before
/// reading the server's alert.
#[must_use]
pub fn render_mtls_refusal_check(settings: &ObjectStorageSettings) -> String {
    let ca = shell_quote(&format!("{}/tls-ca", settings.credentials_dir()));
    let port = settings.port;
    format!(
        "set -u
ca={ca}
if [ ! -s \"$ca\" ]; then echo 'the credential directory is not populated; start the unit once through systemd' >&2; exit 1; fi
if curl -sf --max-time 10 --cacert \"$ca\" 'https://127.0.0.1:{port}/v1/health' >/dev/null 2>&1; then
  echo 'the daemon accepted a TLS client without a certificate; mTLS is not enforced' >&2
  exit 1
fi
exit 0"
    )
}

/// Verify the plaintext listener answers `/v1/health` with `"ok":true` (development only).
#[must_use]
pub fn render_plaintext_health_check(settings: &ObjectStorageSettings) -> String {
    let host = settings
        .bind_host
        .trim_start_matches('[')
        .trim_end_matches(']');
    let host = if host == "0.0.0.0" { "127.0.0.1" } else { host };
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n",
        HEALTH_PATH
    );
    format!(
        "set -u\ntimeout 15 bash -c {script} | grep -q '\"ok\":true'",
        script = shell_quote(&format!(
            "exec 3<>/dev/tcp/{host}/{port} && printf '%b' {request} >&3 && cat <&3",
            port = settings.port,
            request = shell_quote(&request)
        ))
    )
}

/// Check that the listener is bound (the daemon is accepting connections).
#[must_use]
pub fn render_listener_check(settings: &ObjectStorageSettings) -> String {
    let port = settings.port;
    format!(
        "set -u
if command -v ss >/dev/null 2>&1; then
  ss -ltn | awk '{{print $4}}' | grep -Eq '[:.]{port}$' && exit 0
elif command -v netstat >/dev/null 2>&1; then
  netstat -ltn | awk '{{print $4}}' | grep -Eq '[:.]{port}$' && exit 0
else
  echo 'neither ss nor netstat is installed' >&2; exit 1
fi
echo 'port {port} is not listening' >&2
exit 1"
    )
}

/// The ordered steps of the daemon host.
#[must_use]
pub fn daemon_steps(
    settings: &ObjectStorageSettings,
    credentials: &[CredentialPlacement],
) -> Vec<ProvisionStep> {
    let mut steps = vec![
        probe_step(
            "probe-service-account",
            format!(
                "read whether the service account {} already exists",
                settings.service_user
            ),
            format!(
                "id -u {} >/dev/null 2>&1 && echo present || echo absent",
                shell_quote(&settings.service_user)
            ),
        ),
        probe_step(
            "probe-vault-bytes",
            format!("read the current vault size of {}", settings.root_dir),
            format!(
                "du -sb {} 2>/dev/null | cut -f1 || true",
                shell_quote(&settings.root_dir)
            ),
        ),
        script_step(
            "service-account",
            format!(
                "create the {} group/account and {}",
                settings.service_user, settings.state_dir
            ),
            StepKind::ConfigFile,
            true,
            render_service_account_script(settings),
            RestartPolicy::None,
            Vec::new(),
        ),
        script_step(
            "state-dirs",
            format!(
                "create the vault tree under {} (0750, daemon-owned)",
                settings.root_dir
            ),
            StepKind::ConfigFile,
            true,
            render_state_dirs_script(settings),
            RestartPolicy::None,
            Vec::new(),
        ),
        script_step(
            "credentials-dir",
            format!(
                "create {}/{} (0700, LoadCredential source)",
                CREDENTIALS_ROOT, settings.service
            ),
            StepKind::TlsMaterial,
            true,
            format!(
                "install -d -m 0700 -o root -g root {}",
                shell_quote(&format!("{}/{}", CREDENTIALS_ROOT, settings.service))
            ),
            RestartPolicy::None,
            Vec::new(),
        ),
        script_step(
            CREDENTIALS_STEP_ID,
            "place the CA, server leaf/key and the KEK credential and verify owner/mode".to_owned(),
            StepKind::TlsMaterial,
            true,
            render_credential_check_script(credentials),
            RestartPolicy::None,
            Vec::new(),
        ),
    ];

    // `relevant_findings` already refused an unportable value; keep the step list buildable.
    let env = render_env_file(settings).unwrap_or_default();
    steps.push(file_step(
        "env-file",
        format!(
            "write {} (root:{}, 0640)",
            settings.env_path, settings.service_group
        ),
        StepKind::ConfigFile,
        settings.env_path.clone(),
        0o640,
        "root",
        settings.service_group.clone(),
        env.clone(),
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    ));

    let unit_credentials = credentials_for(&settings.service);
    steps.push(file_step(
        "unit-file",
        format!("write {}", settings.unit_path),
        StepKind::Unit,
        settings.unit_path.clone(),
        0o644,
        "root",
        "root",
        render_unit(settings, &unit_credentials),
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    ));
    steps.push(file_step(
        "unit-dropin",
        format!(
            "write {} (journal logging, log rate, drain)",
            settings.unit_dropin_path
        ),
        StepKind::Unit,
        settings.unit_dropin_path.clone(),
        0o644,
        "root",
        "root",
        render_unit_dropin(settings),
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    ));
    let journald = render_journald_dropin(settings);
    steps.push(file_step(
        "journald-dropin",
        format!(
            "write {} (bounded journal retention for the vault node)",
            settings.journald_dropin_path
        ),
        StepKind::ConfigFile,
        settings.journald_dropin_path.clone(),
        0o644,
        "root",
        "root",
        journald.clone(),
        RestartPolicy::None,
        Vec::new(),
    ));
    steps.push(service_step(
        "journald-apply",
        "reload journald so the retention drop-in applies",
        "systemd-journald",
        render_journald_apply_script(),
        &journald,
        settings,
    ));

    let service_script = render_apply_script(settings, 120);
    let env_fingerprint = render_env_file(settings).unwrap_or_default();
    let unit = render_unit(settings, &unit_credentials);
    let dropin = render_unit_dropin(settings);
    steps.push(service_step(
        SERVICE_STEP_ID,
        format!(
            "converge {} (start or restart, then wait for the unit and its listener)",
            settings.systemd_unit
        ),
        &settings.systemd_unit,
        service_script,
        &format!(
            "{env_fingerprint}\n{unit}\n{dropin}\n{journald}\n{}\n{}",
            settings.binary_path, settings.port
        ),
        settings,
    ));

    steps.push(verify_step(
        "verify-unit-active",
        format!("{} is active", settings.systemd_unit),
        format!(
            "systemctl is-active --quiet {}",
            shell_quote(&settings.systemd_unit)
        ),
        VerifyExpect::ExitZero,
    ));
    steps.push(verify_step(
        "verify-env-mode",
        format!(
            "{} is root:{} 0640",
            settings.env_path, settings.service_group
        ),
        format!("stat -c '%U:%G %a' {}", shell_quote(&settings.env_path)),
        VerifyExpect::Equals {
            value: format!("root:{} 640", settings.service_group),
        },
    ));
    steps.push(verify_step(
        "verify-unit-mode",
        format!("{} is 0644", settings.unit_path),
        format!("stat -c '%a' {}", shell_quote(&settings.unit_path)),
        VerifyExpect::Equals {
            value: "644".to_owned(),
        },
    ));
    steps.push(verify_step(
        "verify-listener",
        format!("the daemon listens on port {}", settings.port),
        render_listener_check(settings),
        VerifyExpect::ExitZero,
    ));
    steps.push(verify_step(
        "verify-vault-writable",
        format!("{} can write the vault tree", settings.service_user),
        format!(
            "sudo -u {} test -w {} && sudo -u {} test -w {}/live/hot && sudo -u {} test -w {}/sandbox/hot",
            shell_quote(&settings.service_user),
            shell_quote(&settings.root_dir),
            shell_quote(&settings.service_user),
            shell_quote(&settings.root_dir),
            shell_quote(&settings.service_user),
            shell_quote(&settings.root_dir)
        ),
        VerifyExpect::ExitZero,
    ));
    if settings.require_mtls {
        steps.push(verify_step(
            "verify-mtls-required",
            "the daemon refuses a TLS client without a certificate",
            render_mtls_refusal_check(settings),
            VerifyExpect::ExitZero,
        ));
    } else {
        steps.push(verify_step(
            "verify-plaintext-health",
            format!("{} answers /v1/health", settings.health_url()),
            render_plaintext_health_check(settings),
            VerifyExpect::ExitZero,
        ));
    }
    steps.push(verify_step(
        "verify-no-restart-loop",
        format!(
            "{} did not restart more than three times",
            settings.systemd_unit
        ),
        format!(
            "test \"$(systemctl show -p NRestarts --value {})\" -le 3",
            shell_quote(&settings.systemd_unit)
        ),
        VerifyExpect::ExitZero,
    ));
    steps
}

/// A service step whose idempotency check is derived from the files it consumes.
fn service_step(
    id: &str,
    description: impl Into<String>,
    unit: &str,
    script: String,
    inputs: &str,
    settings: &ObjectStorageSettings,
) -> ProvisionStep {
    let mut step = script_step(
        id,
        description,
        StepKind::Service,
        true,
        script,
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    );
    step.idempotency_check = format!(
        "service:{}:{}:{}:{}",
        sha256_hex(inputs.as_bytes()),
        unit,
        settings.port,
        settings.mode_label()
    );
    step
}

impl ObjectStorageSettings {
    /// Stable label of the execution mode used in idempotency checks.
    fn mode_label(&self) -> &'static str {
        if self.require_mtls {
            "mtls"
        } else {
            "plaintext"
        }
    }
}

/// SHA-256 identity of a plan, excluding the fingerprint field itself.
fn fingerprint(plan: &ObjectStoragePlan) -> String {
    let mut identity = plan.clone();
    identity.fingerprint = String::new();
    identity.readiness_command = None;
    let bytes = serde_json::to_vec(&identity).unwrap_or_default();
    sha256_hex(&bytes)
}

fn bracketed(value: &str) -> String {
    if value.contains(':') && !value.starts_with('[') {
        format!("[{value}]")
    } else {
        value.to_owned()
    }
}

/// TLS/HTTP health probe of the daemon (`GET /v1/health`), run from the control host.
///
/// The probe uses the operator's PKI material (`internal-ca.crt`, `object-storage-client.crt` and
/// `object-storage-client.key`), so it exercises the same certificate, CN allow-list and firewall
/// path the core nodes use. It needs a network route to the private IP — the same assumption the
/// TypeScript health verifier makes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HealthProbe {
    /// Full URL of the health route.
    pub url: String,
    /// Connect/verify address (private IP or DNS name).
    pub host: String,
    /// Listener port.
    pub port: u16,
    /// Plaintext HTTP (development only).
    pub insecure_http: bool,
    /// CA file the client trusts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ca_path: Option<String>,
    /// Client certificate (CN `object-storage-client`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_cert_path: Option<String>,
    /// Client key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_key_path: Option<String>,
    /// Command timeout in seconds.
    pub timeout_secs: u32,
}

impl HealthProbe {
    /// Build the probe for a resolved daemon.
    #[must_use]
    pub fn from_settings(settings: &ObjectStorageSettings) -> Self {
        let pki = settings.pki_dir.trim_end_matches('/');
        let (ca, cert, key) = if settings.allow_insecure_http {
            (None, None, None)
        } else {
            (
                Some(format!("{pki}/internal-ca.crt")),
                Some(format!("{pki}/object-storage-client.crt")),
                Some(format!("{pki}/object-storage-client.key")),
            )
        };
        Self {
            url: settings.health_url(),
            host: settings.private_ip.clone(),
            port: settings.port,
            insecure_http: settings.allow_insecure_http,
            ca_path: ca,
            client_cert_path: cert,
            client_key_path: key,
            timeout_secs: 30,
        }
    }

    /// Files that must exist locally before the probe can run (empty for plaintext HTTP).
    #[must_use]
    pub fn material_paths(&self) -> Vec<&str> {
        let mut paths = Vec::new();
        for path in [
            self.ca_path.as_deref(),
            self.client_cert_path.as_deref(),
            self.client_key_path.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            paths.push(path);
        }
        paths
    }

    /// The shell command of the probe (stdout carries the HTTP response, stderr the TLS log).
    #[must_use]
    pub fn command(&self) -> String {
        let host = self.host.trim_start_matches('[').trim_end_matches(']');
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n",
            HEALTH_PATH
        );
        if self.insecure_http {
            let inner = format!(
                "exec 3<>/dev/tcp/{host}/{port} && printf '%b' {request} >&3 && cat <&3",
                port = self.port,
                request = shell_quote(&request)
            );
            return format!(
                "timeout {timeout} bash -c {script}",
                timeout = self.timeout_secs,
                script = shell_quote(&inner)
            );
        }
        let mut args: Vec<String> = vec![
            "openssl".to_owned(),
            "s_client".to_owned(),
            "-quiet".to_owned(),
            // Keep reading after the request is written: the daemon closes the stream (Connection:
            // close) after the response; `-no_ign_eof` would quit on stdin EOF before it arrives.
            "-ign_eof".to_owned(),
            "-verify_return_error".to_owned(),
        ];
        if host.parse::<std::net::IpAddr>().is_ok() {
            args.push("-verify_ip".to_owned());
            args.push(shell_quote(host));
        } else {
            args.push("-verify_hostname".to_owned());
            args.push(shell_quote(host));
            args.push("-servername".to_owned());
            args.push(shell_quote(host));
        }
        for (flag, path) in [
            ("-CAfile", self.ca_path.as_deref()),
            ("-cert", self.client_cert_path.as_deref()),
            ("-key", self.client_key_path.as_deref()),
        ] {
            if let Some(path) = path {
                args.push(flag.to_owned());
                args.push(shell_quote(path));
            }
        }
        args.push("-connect".to_owned());
        args.push(shell_quote(&format!("{host}:{}", self.port)));
        format!(
            "printf '%b' {request} | timeout {timeout} {command}",
            request = shell_quote(&request),
            timeout = self.timeout_secs,
            command = args.join(" ")
        )
    }
}

/// Successful health answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HealthBody {
    /// `ok` of the daemon report.
    pub ok: bool,
    /// Free bytes on the vault filesystem.
    pub free_bytes: u64,
    /// Storage mode reported by the daemon (`FS_LOCAL`, `REMOTE_MTLS`).
    pub mode: String,
}

/// Why a probe failed. Messages never carry a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HealthProbeError {
    /// The probe produced no HTTP response and could not connect.
    Connect(String),
    /// The TLS handshake or certificate verification failed.
    TlsVerification(String),
    /// The client certificate was missing or not in the allow-list (HTTP 401/403).
    ClientCertificateRejected,
    /// Any other non-2xx answer.
    HttpStatus(u16),
    /// The daemon answered `ok:false`.
    Unhealthy(String),
    /// The response was not HTTP or not the expected JSON.
    Malformed(String),
    /// `timeout` killed the probe.
    TimedOut,
    /// `openssl`/`bash` is not installed on the control host.
    MissingTool(String),
    /// Certificate or key material the probe needs is not present on the control host.
    MissingMaterial(Vec<String>),
}

impl std::fmt::Display for HealthProbeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect(message) => write!(formatter, "cannot connect: {message}"),
            Self::TlsVerification(message) => write!(formatter, "TLS verification failed: {message}"),
            Self::ClientCertificateRejected => formatter.write_str(
                "the daemon rejected the client certificate (not in OBJECT_STORAGE_ALLOWED_CLIENT_CNS)",
            ),
            Self::HttpStatus(status) => write!(formatter, "HTTP {status}"),
            Self::Unhealthy(message) => write!(formatter, "the daemon reports a failure: {message}"),
            Self::Malformed(message) => write!(formatter, "unexpected health response: {message}"),
            Self::TimedOut => formatter.write_str("the probe timed out"),
            Self::MissingTool(tool) => write!(formatter, "{tool} is not installed"),
            Self::MissingMaterial(paths) => {
                write!(formatter, "the probe material is missing: {}", paths.join(", "))
            }
        }
    }
}

impl std::error::Error for HealthProbeError {}

/// Parse `GET /v1/health` (raw HTTP response) into [`HealthBody`].
pub fn parse_health_response(raw: &str) -> Result<HealthBody, HealthProbeError> {
    let (head, body) = split_http(raw)
        .ok_or_else(|| HealthProbeError::Malformed("no HTTP header terminator".to_owned()))?;
    let status_line = head
        .lines()
        .next()
        .ok_or_else(|| HealthProbeError::Malformed("empty status line".to_owned()))?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| HealthProbeError::Malformed(format!("bad status line: {status_line}")))?;
    match status {
        200..=299 => parse_health_body(body),
        401 | 403 => Err(HealthProbeError::ClientCertificateRejected),
        503 => match parse_health_body(body) {
            // `ok:false` carries the reason; a 503 with `ok:true` is a bare status failure.
            Err(error @ HealthProbeError::Unhealthy(_)) => Err(error),
            _ => Err(HealthProbeError::HttpStatus(status)),
        },
        other => Err(HealthProbeError::HttpStatus(other)),
    }
}

fn parse_health_body(body: &str) -> Result<HealthBody, HealthProbeError> {
    #[derive(Deserialize)]
    struct RawHealth {
        ok: Option<bool>,
        mode: Option<String>,
        #[serde(rename = "freeBytes")]
        free_bytes: Option<u64>,
        error: Option<String>,
    }
    let raw: RawHealth = serde_json::from_str(body.trim()).map_err(|error| {
        HealthProbeError::Malformed(format!("body is not the daemon health JSON: {error}"))
    })?;
    let ok = raw
        .ok
        .ok_or_else(|| HealthProbeError::Malformed("the body has no \"ok\" field".to_owned()))?;
    if !ok {
        return Err(HealthProbeError::Unhealthy(
            raw.error.unwrap_or_else(|| "no reason reported".to_owned()),
        ));
    }
    Ok(HealthBody {
        ok,
        free_bytes: raw.free_bytes.unwrap_or(0),
        mode: raw.mode.unwrap_or_default(),
    })
}

fn split_http(raw: &str) -> Option<(&str, &str)> {
    if let Some(index) = raw.find("\r\n\r\n") {
        return Some((&raw[..index], &raw[index + 4..]));
    }
    raw.find("\n\n")
        .map(|index| (&raw[..index], &raw[index + 2..]))
}

/// Classify the outcome of a probe command (exit status, stdout, stderr).
pub fn classify_probe(
    exit_code: i32,
    stdout: &str,
    stderr: &str,
) -> Result<HealthBody, HealthProbeError> {
    if stdout.contains("HTTP/") {
        return parse_health_response(stdout);
    }
    match exit_code {
        0 => {}
        124 => return Err(HealthProbeError::TimedOut),
        127 => return Err(HealthProbeError::MissingTool("openssl".to_owned())),
        _ => {}
    }
    if let Some(error) = classify_stderr(stderr) {
        return Err(error);
    }
    if exit_code != 0 {
        let detail = last_line(stderr);
        return Err(HealthProbeError::Connect(if detail.is_empty() {
            format!("probe exited with status {exit_code}")
        } else {
            detail
        }));
    }
    Err(HealthProbeError::Malformed(
        "the probe produced no HTTP response".to_owned(),
    ))
}

fn classify_stderr(stderr: &str) -> Option<HealthProbeError> {
    let lower = stderr.to_ascii_lowercase();
    let detail = last_line(stderr);
    for needle in [
        "connection refused",
        "no route to host",
        "network is unreachable",
        "connect:errno",
        "name or service not known",
    ] {
        if lower.contains(needle) {
            return Some(HealthProbeError::Connect(if detail.is_empty() {
                needle.to_owned()
            } else {
                detail
            }));
        }
    }
    for needle in [
        "alert certificate required",
        "certificate required",
        "tlsv13 alert certificate required",
    ] {
        if lower.contains(needle) {
            return Some(HealthProbeError::ClientCertificateRejected);
        }
    }
    for needle in [
        "certificate verify failed",
        "verify error",
        "unable to get local issuer",
        "unable to verify the first certificate",
        "self-signed certificate",
        "certificate has expired",
        "hostname mismatch",
        "ip address mismatch",
        "handshake failure",
    ] {
        if lower.contains(needle) {
            return Some(HealthProbeError::TlsVerification(if detail.is_empty() {
                needle.to_owned()
            } else {
                detail
            }));
        }
    }
    None
}

fn last_line(text: &str) -> String {
    text.lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::{Environment, Host, PgctlConfig, Role};

    fn host(name: &str, role: Role, address: &str) -> Host {
        Host {
            name: name.to_owned(),
            address: address.to_owned(),
            roles: vec![role],
            private_ip: address.to_owned(),
            ..Host::default()
        }
    }

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            host("db-1", Role::PgPrimary, "10.0.0.21"),
            host("core-1", Role::Core, "10.0.0.11"),
            host("obj-1", Role::ObjectStorage, "10.0.0.50"),
        ];
        config.database.mode = pg_deploy_config::DatabaseMode::Managed;
        config.database.host = Some("10.0.0.21".to_owned());
        config.database.tls = true;
        config.services.object_storage.enabled = true;
        config.services.object_storage.implementation = ImplKind::Rs;
        config.object_storage.kek = Some("secret:object_storage_kek_keyring".to_owned());
        config
    }

    fn settings() -> ObjectStorageSettings {
        ObjectStorageSettings::resolve(&config())
    }

    fn step<'a>(plan: &'a ObjectStoragePlan, id: &str) -> &'a ProvisionStep {
        plan.host
            .as_ref()
            .and_then(|host| host.steps.iter().find(|step| step.id == id))
            .unwrap_or_else(|| panic!("step {id} is missing"))
    }

    #[test]
    fn the_env_file_is_the_ts_contract_and_carries_no_secret() {
        let text = render_env_file(&settings()).expect("env");
        for expected in [
            "NODE_ENV='production'",
            "OBJECT_STORAGE_DAEMON_BIND_HOST='10.0.0.50'",
            "OBJECT_STORAGE_DAEMON_PORT='4095'",
            "OBJECT_STORAGE_ROOT_DIR='/var/lib/pg-object-storage/vault'",
            "OBJECT_STORAGE_DAEMON_TLS_CA_PATH='/run/credentials/pg-object-storage-daemon.service/tls-ca'",
            "OBJECT_STORAGE_DAEMON_TLS_CERT_PATH='/run/credentials/pg-object-storage-daemon.service/tls-server-cert'",
            "OBJECT_STORAGE_DAEMON_TLS_KEY_PATH='/run/credentials/pg-object-storage-daemon.service/tls-server-key'",
            "OBJECT_STORAGE_ALLOWED_CLIENT_CNS='object-storage-live-client,object-storage-sandbox-client,object-storage-client,backup-client,backup-daemon'",
            "OBJECT_STORAGE_REQUIRE_MTLS='true'",
            "OBJECT_STORAGE_TRASH_RETENTION_DAYS='7'",
            "OBJECT_STORAGE_GC_GRACE_HOURS='24'",
        ] {
            assert!(text.contains(expected), "{expected} missing from {text}");
        }
        // The keyring value itself is never written anywhere in the plan or the env file.
        assert!(!text.contains("secret:"));
        assert!(!text.contains("object_storage_kek_keyring"));
        assert!(text.ends_with('\n'));
    }

    #[test]
    fn insecure_http_blanks_the_tls_paths_and_relaxes_mtls() {
        let mut config = config();
        config.object_storage.allow_insecure_http = true;
        let settings = ObjectStorageSettings::resolve(&config);
        let text = render_env_file(&settings).expect("env");
        assert!(text.contains("OBJECT_STORAGE_REQUIRE_MTLS='false'"));
        assert!(text.contains("OBJECT_STORAGE_PLANES='LIVE,SANDBOX'"));
        assert!(text.contains(&format!("OBJECT_STORAGE_CLIENT_PLANES='{}'", CLIENT_PLANES)));
        assert!(text.contains("OBJECT_STORAGE_DAEMON_TLS_CA_PATH=''"));
        assert!(text.contains("OBJECT_STORAGE_DAEMON_TLS_CERT_PATH=''"));
        assert!(text.contains("OBJECT_STORAGE_DAEMON_TLS_KEY_PATH=''"));
        assert!(text.contains("OBJECT_STORAGE_ALLOW_INSECURE_HTTP='true'"));
        assert_eq!(settings.health_url(), "http://10.0.0.50:4095/v1/health");
    }

    #[test]
    fn an_unportable_env_value_is_refused() {
        assert!(env_value_is_portable("plain value"));
        assert!(!env_value_is_portable("it's"));
        assert!(!env_value_is_portable("two\nlines"));
        let mut settings = settings();
        settings.allowed_client_cns = vec!["bad'cn".to_owned()];
        assert!(render_env_file(&settings).is_err());
    }

    #[test]
    fn the_unit_is_hardened_and_starts_the_release_binary() {
        let settings = settings();
        let unit = render_unit(&settings, &credentials_for(&settings.service));
        assert!(unit.contains("ExecStart=/opt/pg/current/bin/object-storage-daemon-rs serve"));
        assert!(unit.contains("EnvironmentFile=/etc/pg-object-storage/object-storage.env"));
        assert!(unit.contains("User=pgobjstore"));
        assert!(unit.contains("Group=pgobjstore"));
        assert!(unit.contains("Type=notify"));
        assert!(unit.contains("NoNewPrivileges=yes"));
        assert!(unit.contains("ProtectSystem=strict"));
        assert!(unit.contains("PrivateDevices=yes"));
        assert!(unit.contains("MemoryDenyWriteExecute=yes"));
        assert!(unit.contains("ReadWritePaths=/var/lib/pg-object-storage"));
        assert!(unit.contains("ReadWritePaths=/var/lib/pg-object-storage/vault"));
        assert!(unit.contains("LoadCredential=tls-ca:"));
        assert!(!unit.contains("LoadCredential=kek:"));
        assert!(unit.contains("TimeoutStopSec=30"));
        assert!(!unit.contains('{'), "no placeholder may survive: {unit}");
        assert!(unit.ends_with('\n'));
    }

    #[test]
    fn the_dropins_bound_the_log_and_are_deterministic() {
        let settings = settings();
        let first = render_unit_dropin(&settings);
        assert_eq!(first, render_unit_dropin(&settings));
        assert!(first.contains("StandardOutput=journal"));
        assert!(first.contains("LogRateLimitBurst=2000"));
        assert!(first.contains("SyslogIdentifier=pg-object-storage-daemon"));
        let journald = render_journald_dropin(&settings);
        assert!(journald.contains("MaxRetentionSec=7day"));
        assert!(journald.contains("SystemMaxUse=2G"));
        assert!(journald.contains("RateLimitBurst=2000"));
    }

    #[test]
    fn credential_placements_map_every_unit_credential() {
        let mut findings = Vec::new();
        let placements = credential_placements(&settings(), &mut findings).expect("placements");
        assert!(findings.is_empty(), "{findings:?}");
        let ids: Vec<&str> = placements.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["tls-ca", "tls-server-cert", "tls-server-key", "tls-crl"]
        );
        assert!(placements.iter().all(|p| p.mode == 0o400));
        assert!(
            placements.iter().all(|p| !p.path.contains("kek_keyring")),
            "the ciphertext-only vault daemon must not receive a KEK keyring"
        );
    }

    #[test]
    fn the_plan_orders_the_steps_and_has_stable_checks() {
        let plan = plan_object_storage(&config(), ProvisionMode::Update);
        assert_eq!(plan.error_count(), 0, "{:?}", plan.findings);
        let host = plan.host.as_ref().expect("planned host");
        assert_eq!(host.role, "object-storage");
        assert_eq!(host.port, 4095);
        let ids: Vec<&str> = host.steps.iter().map(|step| step.id.as_str()).collect();
        let expected_prefix = [
            "probe-service-account",
            "probe-vault-bytes",
            "service-account",
            "state-dirs",
            "credentials-dir",
            CREDENTIALS_STEP_ID,
            "env-file",
            "unit-file",
            "unit-dropin",
            "journald-dropin",
            "journald-apply",
            SERVICE_STEP_ID,
            "verify-unit-active",
            "verify-env-mode",
            "verify-unit-mode",
            "verify-listener",
            "verify-vault-writable",
            "verify-mtls-required",
            "verify-no-restart-loop",
        ];
        assert_eq!(ids, expected_prefix.to_vec());
        // The service step's check depends on the files it starts, not on its own text.
        let again = plan_object_storage(&config(), ProvisionMode::Update);
        let service = step(&plan, SERVICE_STEP_ID);
        assert_eq!(
            service.idempotency_check,
            step(&again, SERVICE_STEP_ID).idempotency_check
        );
        let mut changed = config();
        changed.object_storage.allowed_client_cns = vec![
            "object-storage-client".to_owned(),
            "backup-daemon".to_owned(),
        ];
        let changed_plan = plan_object_storage(&changed, ProvisionMode::Update);
        assert_ne!(
            service.idempotency_check,
            step(&changed_plan, SERVICE_STEP_ID).idempotency_check,
            "an env change must restart the daemon"
        );
        assert_ne!(plan.fingerprint, changed_plan.fingerprint);
        assert_eq!(plan.fingerprint, again.fingerprint);
    }

    #[test]
    fn the_plan_reports_the_firewall_rule_and_the_readiness_probe() {
        let plan = plan_object_storage(&config(), ProvisionMode::Update);
        let firewall = plan.firewall.as_ref().expect("firewall");
        assert_eq!(firewall.port, 4095);
        assert_eq!(firewall.sources, vec!["10.0.0.11".to_owned()]);
        let readiness = plan.readiness.as_ref().expect("readiness");
        assert_eq!(readiness.url, "https://10.0.0.50:4095/v1/health");
        assert_eq!(
            readiness.client_cert_path.as_deref(),
            Some("/etc/pg/pki/object-storage-client.crt")
        );
        let command = plan.readiness_command.as_ref().expect("command");
        assert!(command.contains("openssl s_client"));
        assert!(command.contains("-verify_ip '10.0.0.50'"));
        assert!(command.contains("-CAfile '/etc/pg/pki/internal-ca.crt'"));
        assert!(command.contains("-connect '10.0.0.50:4095'"));
        assert!(!command.contains("secret"));
    }

    #[test]
    fn the_core_fragment_names_the_kek_reference_only() {
        let env = render_core_env(&settings());
        assert_eq!(
            env.get("OBJECT_STORAGE_DAEMON_URL").map(String::as_str),
            Some("https://10.0.0.50:4095")
        );
        assert_eq!(
            env.get("OBJECT_STORAGE_TLS_CLIENT_CERT_PATH")
                .map(String::as_str),
            Some("shared/certs/object-storage-live-client.crt")
        );
        assert_eq!(
            env.get("OBJECT_STORAGE_LIVE_KEK_REFERENCE")
                .map(String::as_str),
            Some("object_storage_kek_keyring")
        );
        assert_eq!(
            env.get("OBJECT_STORAGE_SANDBOX_KEK_REFERENCE")
                .map(String::as_str),
            Some("object_storage_kek_keyring")
        );
        let sandbox_env = render_core_env_for_plane(&settings(), "SANDBOX");
        assert_eq!(
            sandbox_env
                .get("OBJECT_STORAGE_TLS_CLIENT_CERT_PATH")
                .map(String::as_str),
            Some("shared/certs/object-storage-sandbox-client.crt")
        );
        assert_eq!(
            env.get("OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED")
                .map(String::as_str),
            Some("true")
        );
        assert!(!env.values().any(|value| value.contains("secret:")));
    }

    #[test]
    fn a_plaintext_vault_still_gives_every_core_the_daemon_url() {
        let mut config = config();
        config.object_storage.allow_insecure_http = true;
        let settings = ObjectStorageSettings::resolve(&config);
        let env = render_core_env(&settings);
        assert_eq!(
            env.get("OBJECT_STORAGE_DAEMON_URL").map(String::as_str),
            Some("http://10.0.0.50:4095")
        );
        // The TLS material is not mounted when mTLS is off.
        assert!(!env.contains_key("OBJECT_STORAGE_TLS_CA_PATH"));
        assert!(!env.contains_key("OBJECT_STORAGE_TLS_CLIENT_CERT_PATH"));
        assert_eq!(
            env.get("OBJECT_STORAGE_ALLOW_INSECURE_HTTP")
                .map(String::as_str),
            Some("true")
        );
    }

    #[test]
    fn a_ts_implementation_is_refused() {
        let mut config = config();
        config.services.object_storage.implementation = ImplKind::Ts;
        let plan = plan_object_storage(&config, ProvisionMode::Update);
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::IMPL_NOT_RS && finding.is_error()));
        assert!(!plan.is_applicable());
    }

    #[test]
    fn a_foreign_bind_address_is_refused() {
        let mut document = config();
        document.object_storage.bind = "0.0.0.1".to_owned();
        let plan = plan_object_storage(&document, ProvisionMode::Update);
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::BIND_INVALID));
        // 0.0.0.0 and the node private IP are both accepted.
        for accepted in ["0.0.0.0", "10.0.0.50"] {
            let mut config = config();
            config.object_storage.bind = accepted.to_owned();
            let plan = plan_object_storage(&config, ProvisionMode::Update);
            assert!(
                !plan
                    .findings
                    .iter()
                    .any(|finding| finding.code == codes::BIND_INVALID),
                "{accepted}"
            );
        }
    }

    #[test]
    fn a_disabled_tier_plans_nothing_but_explains_why() {
        let mut config = config();
        config.services.object_storage.enabled = false;
        config
            .hosts
            .retain(|host| !host.roles.contains(&Role::ObjectStorage));
        let plan = plan_object_storage(&config, ProvisionMode::Update);
        assert!(plan.host.is_none());
        assert_eq!(plan.step_count(), 0);
        assert!(plan
            .notes
            .iter()
            .any(|note| note.contains("nothing is planned")));
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::DISABLED));
        // A disabled tier must not block apply: the warning is advisory.
        assert!(plan.is_applicable());
    }

    #[test]
    fn production_without_a_kek_is_blocked_by_validation() {
        let mut config = config();
        config.deployment.environment = Environment::Production;
        config.object_storage.kek = None;
        let plan = plan_object_storage(&config, ProvisionMode::Update);
        assert!(plan.findings.iter().any(|finding| {
            finding.code == pg_deploy_config::codes::OBJECT_STORAGE_KEK_REQUIRED
        }));
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::KEK_INVALID));
        assert!(!plan.is_applicable());
    }

    #[test]
    fn the_daemon_acl_maps_each_plane_client_cn_to_its_own_plane() {
        let mut config = config();
        config.object_storage.allowed_client_cns = vec![
            "object-storage-live-client".to_owned(),
            "object-storage-sandbox-client".to_owned(),
            "object-storage-client".to_owned(),
            "backup-client".to_owned(),
            "backup-daemon".to_owned(),
        ];
        let settings = ObjectStorageSettings::resolve(&config);
        let text = render_env_file(&settings).expect("env");
        assert!(text.contains(
            "OBJECT_STORAGE_ALLOWED_CLIENT_CNS='object-storage-live-client,object-storage-sandbox-client,object-storage-client,backup-client,backup-daemon'"
        ));
        let acl = env_pairs(&settings)
            .into_iter()
            .find(|(key, _)| key == "OBJECT_STORAGE_CLIENT_PLANES")
            .map(|(_, value)| value)
            .expect("client planes acl");
        let entries: std::collections::BTreeMap<&str, &str> = acl
            .split(';')
            .filter_map(|entry| entry.split_once('='))
            .collect();
        assert_eq!(entries.get("object-storage-live-client"), Some(&"LIVE"));
        assert_eq!(
            entries.get("object-storage-sandbox-client"),
            Some(&"SANDBOX")
        );
        assert_eq!(entries.get("object-storage-client"), Some(&"LIVE,SANDBOX"));
        assert_eq!(entries.get("backup-client"), Some(&"LIVE,SANDBOX"));
        assert_eq!(entries.get("backup-daemon"), Some(&"LIVE,SANDBOX"));
    }

    #[test]
    fn plane_scoped_orphan_sweep_is_enabled_on_the_shared_vault() {
        let mut config = config();
        config.sandbox.enabled = true;
        let plan = plan_object_storage(&config, ProvisionMode::Update);
        let settings = plan.settings.as_ref().expect("settings");
        assert!(settings.orphan_sweep_enabled);
        let text = render_env_file(settings).expect("env");
        assert!(text.contains("OBJECT_STORAGE_PLANES='LIVE,SANDBOX'"));
        assert!(text.contains("OBJECT_STORAGE_CLIENT_PLANES='object-storage-live-client=LIVE;object-storage-sandbox-client=SANDBOX"));
        assert!(text.contains("OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED='true'"));
    }

    #[test]
    fn the_service_scripts_start_once_and_restart_after_a_change() {
        let settings = settings();
        let script = render_apply_script(&settings, 120);
        assert!(script.contains("systemctl is-active --quiet"));
        assert!(script.contains("__PG_APPLY__=started"));
        assert!(script.contains("__PG_APPLY__=restarted"));
        assert!(script.contains("journalctl -u"));
        assert!(script.contains("the release binary is missing"));
        let listener = render_listener_check(&settings);
        assert!(listener.contains("[:.]4095$"));
        let refusal = render_mtls_refusal_check(&settings);
        assert!(refusal.contains("curl -sf"));
        assert!(refusal.contains("https://127.0.0.1:4095/v1/health"));
        assert!(refusal.contains("/run/credentials/pg-object-storage-daemon.service/tls-ca"));
        let plaintext = render_plaintext_health_check(&settings);
        assert!(plaintext.contains("\"ok\":true"));
        assert!(plaintext.contains("/dev/tcp/10.0.0.50/4095"));
    }

    #[test]
    fn the_state_tree_is_created_under_the_vault_root() {
        let script = render_state_dirs_script(&settings());
        for part in [
            "'/var/lib/pg-object-storage/vault/live'",
            "'/var/lib/pg-object-storage/vault/live/hot'",
            "'/var/lib/pg-object-storage/vault/live/cold'",
            "'/var/lib/pg-object-storage/vault/live/quarantine'",
            "'/var/lib/pg-object-storage/vault/live/tmp'",
            "'/var/lib/pg-object-storage/vault/live/.trash'",
            "'/var/lib/pg-object-storage/vault/sandbox'",
            "'/var/lib/pg-object-storage/vault/sandbox/hot'",
        ] {
            assert!(script.contains(part), "{part} missing from {script}");
        }
        assert!(script.contains("-m 0750 -o 'pgobjstore' -g 'pgobjstore'"));
        let account = render_service_account_script(&settings());
        assert!(account.contains("useradd --system"));
        assert!(account.contains("--shell /usr/sbin/nologin"));
        assert!(account.contains("groupadd --system"));
    }

    #[test]
    fn health_responses_map_to_typed_outcomes() {
        let ok = parse_health_response(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\r\n\
             {\"ok\":true,\"mode\":\"FS_LOCAL\",\"rootDirOrUrl\":\"/v\",\"freeBytes\":42,\"latencyMs\":0.4}",
        )
        .expect("healthy");
        assert_eq!(
            ok,
            HealthBody {
                ok: true,
                free_bytes: 42,
                mode: "FS_LOCAL".to_owned()
            }
        );
        assert_eq!(
            parse_health_response(
                "HTTP/1.1 403 Forbidden\r\nconnection: close\r\n\r\n{\"error\":{\"code\":\"forbidden\"}}"
            )
            .expect_err("403"),
            HealthProbeError::ClientCertificateRejected
        );
        assert_eq!(
            parse_health_response(
                "HTTP/1.1 503 Service Unavailable\r\n\r\n{\"ok\":false,\"error\":\"no space\"}"
            )
            .expect_err("503"),
            HealthProbeError::Unhealthy("no space".to_owned())
        );
        assert!(matches!(
            parse_health_response("not http"),
            Err(HealthProbeError::Malformed(_))
        ));
        assert!(matches!(
            parse_health_response("HTTP/1.1 200 OK\r\n\r\n{}"),
            Err(HealthProbeError::Malformed(_))
        ));
    }

    #[test]
    fn probe_exit_codes_and_stderr_are_classified() {
        assert_eq!(
            classify_probe(124, "", "").expect_err("timeout"),
            HealthProbeError::TimedOut
        );
        assert_eq!(
            classify_probe(127, "", "bash: openssl: command not found").expect_err("tool"),
            HealthProbeError::MissingTool("openssl".to_owned())
        );
        assert!(matches!(
            classify_probe(1, "", "connect:errno=111 Connection refused"),
            Err(HealthProbeError::Connect(_))
        ));
        assert!(matches!(
            classify_probe(
                1,
                "",
                "certificate verify failed: unable to get local issuer certificate"
            ),
            Err(HealthProbeError::TlsVerification(_))
        ));
        assert_eq!(
            classify_probe(1, "", "tlsv13 alert certificate required").expect_err("mTLS"),
            HealthProbeError::ClientCertificateRejected
        );
        assert_eq!(
            classify_probe(
                0,
                "HTTP/1.1 200 OK\r\n\r\n{\"ok\":true,\"freeBytes\":7}",
                ""
            )
            .expect("healthy"),
            HealthBody {
                ok: true,
                free_bytes: 7,
                mode: String::new()
            }
        );
        assert!(matches!(
            classify_probe(0, "", ""),
            Err(HealthProbeError::Malformed(_))
        ));
    }

    #[test]
    fn the_fingerprint_covers_the_plan_but_not_itself() {
        let plan = plan_object_storage(&config(), ProvisionMode::Update);
        assert_eq!(plan.fingerprint.len(), 7 + 64);
        let mut copy = plan.clone();
        copy.fingerprint = "stale".to_owned();
        assert_eq!(fingerprint(&copy), plan.fingerprint);
        let fresh = plan_object_storage(&config(), ProvisionMode::Fresh);
        assert_ne!(fresh.fingerprint, plan.fingerprint);
        let json = plan.to_json_pretty();
        assert!(json.contains("\"schema\": \"pgctl.object-storage-plan/v1\""));
        assert!(!json.contains("BEGIN PRIVATE KEY"));
        assert!(!json.contains("BEGIN RSA PRIVATE KEY"));
    }

    #[test]
    fn the_plan_summary_names_the_host_and_the_probe() {
        let lines = plan_object_storage(&config(), ProvisionMode::Update).summary_lines();
        let text = lines.join("\n");
        assert!(text.contains("object-storage plan"));
        assert!(text.contains("obj-1 (10.0.0.50:4095)"));
        assert!(text.contains("probe "));
        assert!(text.contains("fingerprint sha256:"));
    }

    #[test]
    fn an_enabled_tier_without_a_host_is_an_error() {
        let mut config = PgctlConfig::default();
        config.services.object_storage.enabled = true;
        let plan = plan_object_storage(&config, ProvisionMode::Update);
        assert!(plan.error_count() > 0);
        assert!(!plan.is_applicable());
        assert!(plan.findings.iter().any(|finding| {
            finding.code == pg_deploy_config::codes::OBJECT_STORAGE_HOST_REQUIRED
                || finding.code == crate::storage::codes::HOST_MISSING
        }));
        assert!(plan.host.is_none());

        // A document that disables the tier plans nothing and stays applicable.
        let disabled = plan_object_storage(&PgctlConfig::default(), ProvisionMode::Update);
        assert!(disabled.is_applicable());
        assert_eq!(disabled.step_count(), 0);
    }

    #[test]
    fn observability_adds_the_loopback_metrics_listener_to_env_and_unit() {
        let mut config = config();
        config.observability.enabled = true;
        config.observability.prometheus.core_metrics_port = 9600;
        let plan = plan_object_storage(&config, ProvisionMode::Update);
        let settings = plan.settings.as_ref().expect("settings");
        assert_eq!(
            settings.metrics_bind.as_deref(),
            Some("127.0.0.1:9615"),
            "object-storage-daemon-rs maps to base + 15"
        );
        let env = render_env_file(settings).expect("env");
        assert!(env.contains("METRICS_BIND='127.0.0.1:9615'"), "{env}");
        let unit = render_unit(settings, &credentials_for(&settings.service));
        assert!(
            unit.contains("Environment=METRICS_BIND=127.0.0.1:9615"),
            "{unit}"
        );

        // Disabled stack: no listener and no extra environment key.
        let disabled = plan_object_storage(&self::config(), ProvisionMode::Update);
        let settings = disabled.settings.as_ref().expect("settings");
        assert!(settings.metrics_bind.is_none());
        assert!(!render_env_file(settings)
            .expect("env")
            .contains("METRICS_BIND"));
    }
}
