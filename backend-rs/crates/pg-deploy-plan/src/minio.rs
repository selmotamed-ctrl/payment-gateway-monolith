//! Managed MinIO object-store provisioning plan (D5-T04).
//!
//! Port of the MinIO object-store layer in `deploy/provisioners/backupEngineProvisioner.ts`
//! (`minioEnvFile`, `minioSystemdUnit`, `minioInstallScript`, `minioBucketScript`,
//! `ensureObjectStore`, `s3BucketName`) and `deploy/lib/configSchema.ts` (`resolveBackupS3Mode`,
//! `backupS3Configured`).
//!
//! The module is pure: it reads a [`PgctlConfig`] and returns deterministic plan data without
//! opening sockets, touching the filesystem, or reading secrets.
//!
//! Port improvements over the TypeScript provisioner (chapter 7 §8–§9, S-SEC-06, S-SEC-15):
//!
//! 1. dedicated unprivileged service account `minio` (instead of `minio-user`), with a hardened
//!    systemd unit (`NoNewPrivileges=yes`, `ProtectSystem=strict`, `ReadWritePaths`);
//! 2. internal-CA TLS certificates under `/etc/minio/certs/` (`certs/public.crt`,
//!    `certs/private.key`, `certs/CAs/ca.crt`) instead of plaintext HTTP;
//! 3. root credentials delivered via `{{secret:...}}` files under `/etc/pg/credentials/minio/`
//!    (mode `0400`, `root:root`) and loaded into the unit through systemd `LoadCredential=`
//!    (AD-13) — never written in plaintext to `/etc/minio/minio.env` or process `argv`;
//! 4. idempotent bucket creation plus S3 versioning and noncurrent-version lifecycle policy
//!    applied via a `umask 077` temporary curl config file (S-SEC-15).
//!
//! ```no_run
//! use pg_deploy_config::load_toml_file;
//! use pg_deploy_plan::minio::plan_minio;
//! use pg_deploy_plan::storage::ProvisionMode;
//!
//! let Ok(config) = load_toml_file(std::path::Path::new("pgctl.toml")) else {
//!     return;
//! };
//! let plan = plan_minio(&config, ProvisionMode::Update);
//! println!("{}", plan.to_json_pretty());
//! ```

#![forbid(unsafe_code)]

use serde::Serialize;

use pg_deploy_config::validate::{is_dedicated_data_dir, is_secret_reference};
use pg_deploy_config::{validate, ConfigProblem, PgctlConfig, Role, S3Mode, MINIO_CONSOLE_PORT};

use crate::storage::model::{
    ProvisionFinding, ProvisionHost, ProvisionMode, ProvisionPlan, ProvisionStep, ProvisionTarget,
    RestartPolicy, StepKind, VerifyExpect, PROVISION_PLAN_SCHEMA,
};
use crate::storage::render::{managed_header, secret_placeholder, shell_quote};
use crate::storage::sha256_hex;
use crate::storage::steps::{file_step, probe_step, script_step, verify_step};

/// JSON schema identifier of a rendered MinIO plan.
pub const MINIO_PLAN_SCHEMA: &str = "pgctl.minio-plan/v1";

/// Unprivileged service user.
pub const SERVICE_USER: &str = "minio";

/// Unprivileged service group.
pub const SERVICE_GROUP: &str = "minio";

/// State/home directory of the `minio` service account.
pub const STATE_DIR: &str = "/var/lib/minio";

/// Configuration directory for MinIO.
pub const CONFIG_DIR: &str = "/etc/minio";

/// Non-secret environment file loaded by the unit.
pub const ENV_PATH: &str = "/etc/minio/minio.env";

/// Root TLS directory passed to MinIO (`--certs-dir`).
pub const CERTS_DIR: &str = "/etc/minio/certs";

/// Server certificate path (`certs/public.crt`).
pub const CERT_PUBLIC_PATH: &str = "/etc/minio/certs/public.crt";

/// Server private key path (`certs/private.key`).
pub const CERT_PRIVATE_PATH: &str = "/etc/minio/certs/private.key";

/// Internal CA certificate path (`certs/CAs/ca.crt`).
pub const CERT_CA_PATH: &str = "/etc/minio/certs/CAs/ca.crt";

/// Directory of root-owned `0400` credential files consumed by `LoadCredential=`.
pub const CREDENTIALS_DIR: &str = "/etc/pg/credentials/minio";

/// Credential file carrying the root access key placeholder (`{{secret:...}}`).
pub const ROOT_USER_CREDENTIAL_PATH: &str = "/etc/pg/credentials/minio/minio_root_user";

/// Credential file carrying the root secret key placeholder (`{{secret:...}}`).
pub const ROOT_PASSWORD_CREDENTIAL_PATH: &str = "/etc/pg/credentials/minio/minio_root_password";

/// systemd unit name (without `.service`).
pub const UNIT_NAME: &str = "minio";

/// systemd unit path (port of TS `MINIO_UNIT_PATH`).
pub const UNIT_PATH: &str = "/etc/systemd/system/minio.service";

/// Wrapper script that exports `MINIO_ROOT_USER`/`MINIO_ROOT_PASSWORD` from `$CREDENTIALS_DIRECTORY`.
pub const LAUNCHER_PATH: &str = "/usr/local/libexec/pg-minio-start";

/// Installed MinIO server binary path.
pub const BINARY_PATH: &str = "/usr/local/bin/minio";

/// MinIO liveness probe path.
pub const HEALTH_PATH: &str = "/minio/health/live";

/// Default MinIO S3 API port when omitted from the endpoint URL.
pub const DEFAULT_API_PORT: u16 = 9000;

/// Default secret-store name for the MinIO root access key.
pub const DEFAULT_ACCESS_KEY_SECRET: &str = "backup_s3_access_key";

/// Default secret-store name for the MinIO root secret key.
pub const DEFAULT_SECRET_KEY_SECRET: &str = "backup_s3_secret_key";

/// Step id that converges the MinIO systemd service.
pub const SERVICE_STEP_ID: &str = "apply-minio";

/// Stable finding codes for the MinIO provisioner.
pub mod codes {
    /// MinIO is not managed (external store or local-repo-only setup).
    pub const DISABLED: &str = "PROVISION_MINIO_DISABLED";
    /// Endpoint URL is missing or malformed.
    pub const ENDPOINT_INVALID: &str = "PROVISION_MINIO_ENDPOINT";
    /// Bucket name is missing or invalid.
    pub const BUCKET_MISSING: &str = "PROVISION_MINIO_BUCKET";
    /// Bucket name is not a valid S3 bucket name.
    pub const BUCKET_INVALID: &str = "PROVISION_MINIO_BUCKET_INVALID";
    /// Operator-hosted binary URL is unsafe (embedded credentials or insecure scheme).
    pub const BINARY_URL_INVALID: &str = "PROVISION_MINIO_BINARY_URL";
    /// Data directory is a system path or not normalized.
    pub const DATA_DIR_UNSAFE: &str = "PROVISION_MINIO_DATA_DIR";
    /// API or console port is zero.
    pub const PORT_INVALID: &str = "PROVISION_MINIO_PORT";
    /// API and console ports collide.
    pub const PORT_COLLISION: &str = "PROVISION_MINIO_PORT_COLLISION";
    /// Root credential reference is missing or a literal secret instead of `secret:<name>`.
    pub const SECRET_INVALID: &str = "PROVISION_MINIO_SECRET";
    /// Plaintext HTTP requested for MinIO.
    pub const TLS_INSECURE: &str = "PROVISION_MINIO_TLS_INSECURE";
    /// Internal-CA certificate material must be issued before `apply`.
    pub const PKI_LEAF_REQUIRED: &str = "PROVISION_MINIO_PKI";
}

/// Effective MinIO management mode (port of `resolveBackupS3Mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MinioMode {
    /// `pgctl` installs, configures and verifies MinIO on the backup host.
    Managed,
    /// An external S3 store (R2, AWS, existing MinIO) is used; `pgctl` never mutates it.
    External,
    /// No S3 store is configured (local-repo-only `pg-native` or backup disabled).
    Disabled,
}

/// Source of a MinIO `LoadCredential=` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MinioCredentialSource {
    /// Root access key from the encrypted secret store.
    RootUserSecret,
    /// Root secret key from the encrypted secret store.
    RootPasswordSecret,
}

/// One `LoadCredential=` file delivered to the MinIO systemd unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MinioCredential {
    /// Credential id inside the unit (`minio-root-user`, `minio-root-password`).
    pub id: String,
    /// Absolute path on the host (root-owned, mode `0400`).
    pub path: String,
    /// File mode (`0o400`).
    pub mode: u32,
    /// Secret-store source kind.
    pub source: MinioCredentialSource,
    /// Secret name resolved by the executor; never a value.
    pub secret_name: String,
}

/// One internal-CA TLS file under `/etc/minio/certs/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MinioTlsFile {
    /// Relative path inside `/etc/minio` (`certs/public.crt`, `certs/private.key`, `certs/CAs/ca.crt`).
    pub relative_path: String,
    /// Absolute remote path on the host.
    pub remote_path: String,
    /// Leaf or CA file name inside `tls.pki_dir`.
    pub pki_source: String,
    /// Target POSIX file mode.
    pub mode: u32,
}

/// Parsed `scheme://host[:port]` components of an S3 endpoint URL.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedEndpoint {
    scheme: String,
    host: String,
    port: u16,
    normalized: String,
}

/// Resolved settings for a managed MinIO instance (pure data, zero secrets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MinioSettings {
    /// Effective S3 management mode.
    pub mode: MinioMode,
    /// Backup host id (`unassigned` when missing).
    pub host: String,
    /// SSH address of the host.
    pub address: String,
    /// Private IP used for binding and health checks.
    pub private_ip: String,
    /// Normalized S3 endpoint URL without trailing slash.
    pub endpoint: String,
    /// `https` (internal-CA TLS) or `http` (insecure development mode).
    pub scheme: String,
    /// Whether internal-CA TLS is active (`certs/public.crt`, `certs/private.key`, `certs/CAs/ca.crt`).
    pub tls_enabled: bool,
    /// S3 API listener port.
    pub api_port: u16,
    /// MinIO console listener port.
    pub console_port: u16,
    /// Bind address for the S3 API listener.
    pub bind_host: String,
    /// Bind address for the MinIO console listener (loopback when endpoint is loopback, else private IP).
    pub console_bind_host: String,
    /// S3 bucket name extracted from `backup.bucket`.
    pub bucket: String,
    /// Dedicated data directory (`backup.minio.data_dir`).
    pub data_dir: String,
    /// Service home/state directory (`/var/lib/minio`).
    pub state_dir: String,
    /// Configuration directory (`/etc/minio`).
    pub config_dir: String,
    /// TLS certificate directory (`/etc/minio/certs`).
    pub certs_dir: String,
    /// Environment file path (`/etc/minio/minio.env`).
    pub env_path: String,
    /// systemd unit name (`minio`).
    pub unit_name: String,
    /// systemd unit file path (`/etc/systemd/system/minio.service`).
    pub unit_path: String,
    /// Credential-loading launcher path (`/usr/local/libexec/pg-minio-start`).
    pub launcher_path: String,
    /// Installed MinIO binary path (`/usr/local/bin/minio`).
    pub binary_path: String,
    /// Optional operator-hosted binary URL (`backup.minio.binary_url`).
    pub binary_url: String,
    /// Pinned MinIO version tag (`backup.minio.version`).
    pub version: String,
    /// Service account (`minio`).
    pub service_user: String,
    /// Service group (`minio`).
    pub service_group: String,
    /// Lifecycle retention in days for noncurrent versions.
    pub retention_days: u32,
    /// Control-host PKI directory (`tls.pki_dir`).
    pub pki_dir: String,
    /// Raw access-key reference from config (never serialized).
    #[serde(skip)]
    pub access_key_ref: Option<String>,
    /// Raw secret-key reference from config (never serialized).
    #[serde(skip)]
    pub secret_key_ref: Option<String>,
}

impl MinioSettings {
    /// Resolve MinIO settings from a [`PgctlConfig`].
    #[must_use]
    pub fn resolve(config: &PgctlConfig) -> Self {
        let backup_host = config.first_host_with_role(Role::Backup);
        let host = backup_host
            .map(|candidate| candidate.name.clone())
            .unwrap_or_else(|| "unassigned".to_owned());
        let address = backup_host
            .map(|candidate| candidate.address.clone())
            .unwrap_or_default();
        let private_ip = backup_host
            .map(|candidate| candidate.peer_address().to_owned())
            .unwrap_or_default();

        let parsed = config
            .backup
            .endpoint
            .as_deref()
            .and_then(parse_endpoint_url);
        let mode = resolve_minio_mode(config, parsed.as_ref(), backup_host);

        let tls_enabled = match &parsed {
            Some(ep) => ep.scheme == "https",
            None => !config.backup.s3_allow_insecure_http,
        };
        let scheme = if tls_enabled { "https" } else { "http" }.to_owned();
        let api_port = parsed
            .as_ref()
            .map(|ep| ep.port)
            .unwrap_or(DEFAULT_API_PORT);
        let endpoint = parsed
            .as_ref()
            .map(|ep| ep.normalized.clone())
            .unwrap_or_else(|| {
                let host_part = if private_ip.is_empty() {
                    "127.0.0.1"
                } else {
                    &private_ip
                };
                format!("{scheme}://{}:{api_port}", bracketed(host_part))
            });

        let endpoint_is_loopback = parsed.as_ref().is_some_and(|ep| is_loopback_host(&ep.host));
        let bind_host = if endpoint_is_loopback {
            "127.0.0.1".to_owned()
        } else if !private_ip.is_empty() {
            private_ip.clone()
        } else {
            "0.0.0.0".to_owned()
        };
        let console_bind_host = if endpoint_is_loopback || private_ip.is_empty() {
            "127.0.0.1".to_owned()
        } else {
            private_ip.clone()
        };

        let bucket = config
            .backup
            .bucket
            .as_deref()
            .map(s3_bucket_name)
            .unwrap_or_default();
        let console_port = if config.backup.minio.console_port == 0 {
            MINIO_CONSOLE_PORT
        } else {
            config.backup.minio.console_port
        };
        let retention_days = config
            .backup
            .retention
            .wal_days
            .max(config.backup.retention.full_count.saturating_mul(7))
            .max(7);

        Self {
            mode,
            host,
            address,
            private_ip,
            endpoint,
            scheme,
            tls_enabled,
            api_port,
            console_port,
            bind_host,
            console_bind_host,
            bucket,
            data_dir: config.backup.minio.data_dir.clone(),
            state_dir: STATE_DIR.to_owned(),
            config_dir: CONFIG_DIR.to_owned(),
            certs_dir: CERTS_DIR.to_owned(),
            env_path: ENV_PATH.to_owned(),
            unit_name: UNIT_NAME.to_owned(),
            unit_path: UNIT_PATH.to_owned(),
            launcher_path: LAUNCHER_PATH.to_owned(),
            binary_path: BINARY_PATH.to_owned(),
            binary_url: sanitize_binary_url(&config.backup.minio.binary_url).unwrap_or_default(),
            version: if config.backup.minio.version.trim().is_empty() {
                "latest".to_owned()
            } else {
                config.backup.minio.version.trim().to_owned()
            },
            service_user: SERVICE_USER.to_owned(),
            service_group: SERVICE_GROUP.to_owned(),
            retention_days,
            pki_dir: config.tls.pki_dir.clone(),
            access_key_ref: config.backup.access_key.clone(),
            secret_key_ref: config.backup.secret_key.clone(),
        }
    }

    /// Full health-check URL (`<endpoint>/minio/health/live`).
    #[must_use]
    pub fn health_url(&self) -> String {
        format!("{}{}", self.endpoint.trim_end_matches('/'), HEALTH_PATH)
    }
}

/// Complete desired-state provisioning plan for managed MinIO.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MinioPlan {
    /// JSON schema id ([`MINIO_PLAN_SCHEMA`]).
    pub schema: &'static str,
    /// Generator and version.
    pub generator: &'static str,
    /// Deployment environment.
    pub environment: String,
    /// Fresh or update mode.
    pub mode: ProvisionMode,
    /// Deterministic SHA-256 fingerprint of this plan.
    pub fingerprint: String,
    /// Blocking and advisory findings.
    pub findings: Vec<ProvisionFinding>,
    /// Operator notes.
    pub notes: Vec<String>,
    /// Resolved settings.
    pub settings: Option<MinioSettings>,
    /// Planned host steps (`None` when disabled, external, or host is missing).
    pub host: Option<ProvisionHost>,
    /// `LoadCredential=` files placed on the host.
    pub credentials: Vec<MinioCredential>,
    /// Internal-CA TLS files under `/etc/minio/certs/`.
    pub tls_files: Vec<MinioTlsFile>,
}

impl MinioPlan {
    /// True when any finding is a blocking error.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.findings.iter().any(ProvisionFinding::is_error)
    }

    /// Number of blocking findings.
    #[must_use]
    pub fn error_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|finding| finding.is_error())
            .count()
    }

    /// True when the plan has no blocking findings and may be applied.
    #[must_use]
    pub fn is_applicable(&self) -> bool {
        !self.has_errors()
    }

    /// Total planned steps on the target host.
    #[must_use]
    pub fn step_count(&self) -> usize {
        self.host.as_ref().map_or(0, |host| host.steps.len())
    }

    /// Pretty-printed redacted JSON representation.
    #[must_use]
    pub fn to_json_pretty(&self) -> String {
        let value = serde_json::to_value(self).unwrap_or(serde_json::Value::Null);
        let value = crate::storage::redact::redact_value(&value);
        serde_json::to_string_pretty(&value)
            .unwrap_or_else(|_| "{\"schema\":\"pgctl.minio-plan/v1\"}".to_owned())
    }

    /// Concise human-readable summary lines.
    #[must_use]
    pub fn summary_lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "{} minio plan ({}): {} step(s), {} error(s), {} warning(s)",
            self.environment,
            self.mode,
            self.step_count(),
            self.error_count(),
            self.findings.len().saturating_sub(self.error_count())
        )];
        if let Some(settings) = &self.settings {
            lines.push(format!(
                "  host {} ({}:{}) bucket {} user {} tls {}",
                settings.host,
                settings.bind_host,
                settings.api_port,
                if settings.bucket.is_empty() {
                    "(unset)"
                } else {
                    &settings.bucket
                },
                settings.service_user,
                if settings.tls_enabled { "on" } else { "off" }
            ));
        }
        for finding in &self.findings {
            lines.push(format!("  {finding}"));
        }
        for note in &self.notes {
            lines.push(format!("  note: {note}"));
        }
        lines.push(format!("  fingerprint {}", self.fingerprint));
        lines
    }

    /// Convert to the generic [`ProvisionPlan`] consumed by the D5 executor.
    ///
    /// The plan carries [`ProvisionTarget::Minio`], so the executor stores its convergence markers
    /// under `provision/minio/` and a MinIO plan can never share markers with the object vault or
    /// the backup daemon on the same host.
    #[must_use]
    pub fn to_provision_plan(&self) -> ProvisionPlan {
        ProvisionPlan {
            schema: PROVISION_PLAN_SCHEMA,
            generator: self.generator,
            environment: self.environment.clone(),
            target: ProvisionTarget::Minio,
            mode: self.mode,
            fingerprint: self.fingerprint.clone(),
            findings: self.findings.clone(),
            hosts: self.host.iter().cloned().collect(),
            notes: self.notes.clone(),
        }
    }
}

/// Build the pure, deterministic MinIO provisioning plan.
///
/// Port of `ensureObjectStore` (`deploy/provisioners/backupEngineProvisioner.ts`) upgraded for
/// internal-CA TLS, `LoadCredential=` root credentials, hardened systemd sandboxing, and bucket
/// versioning + lifecycle policy convergence.
#[must_use]
pub fn plan_minio(config: &PgctlConfig, mode: ProvisionMode) -> MinioPlan {
    let settings = MinioSettings::resolve(config);
    let mut plan = MinioPlan {
        schema: MINIO_PLAN_SCHEMA,
        generator: crate::storage::GENERATOR,
        environment: config.deployment.environment.as_str().to_owned(),
        mode,
        fingerprint: String::new(),
        findings: Vec::new(),
        notes: Vec::new(),
        settings: Some(settings.clone()),
        host: None,
        credentials: Vec::new(),
        tls_files: Vec::new(),
    };

    match settings.mode {
        MinioMode::Disabled => {
            plan.findings.push(ProvisionFinding::warning(
                codes::DISABLED,
                "backup.s3_mode",
                "no managed MinIO store is configured (local-repo-only or backup disabled); nothing is planned",
            ));
            plan.notes.push(
                "backup.s3_mode resolved to disabled: no MinIO instance is provisioned".to_owned(),
            );
            plan.fingerprint = fingerprint(&plan);
            return plan;
        }
        MinioMode::External => {
            plan.findings.push(ProvisionFinding::warning(
                codes::DISABLED,
                "backup.s3_mode",
                format!(
                    "S3 store {} is external: pgctl does not provision or mutate external object stores",
                    settings.endpoint
                ),
            ));
            plan.notes.push(format!(
                "external S3 endpoint {}: MinIO provisioning skipped",
                settings.endpoint
            ));
            plan.fingerprint = fingerprint(&plan);
            return plan;
        }
        MinioMode::Managed => {}
    }

    plan.findings = relevant_findings(config, &settings);

    if settings.host.is_empty() || settings.host == "unassigned" {
        plan.findings.push(ProvisionFinding::error(
            crate::storage::codes::HOST_MISSING,
            "hosts",
            "managed MinIO requires a host with role = \"backup\"",
        ));
        plan.fingerprint = fingerprint(&plan);
        return plan;
    }

    let (access_secret, secret_secret) =
        resolve_credential_names(config, &settings, &mut plan.findings);
    plan.credentials = vec![
        MinioCredential {
            id: "minio-root-user".to_owned(),
            path: ROOT_USER_CREDENTIAL_PATH.to_owned(),
            mode: 0o400,
            source: MinioCredentialSource::RootUserSecret,
            secret_name: access_secret.clone(),
        },
        MinioCredential {
            id: "minio-root-password".to_owned(),
            path: ROOT_PASSWORD_CREDENTIAL_PATH.to_owned(),
            mode: 0o400,
            source: MinioCredentialSource::RootPasswordSecret,
            secret_name: secret_secret.clone(),
        },
    ];

    if settings.tls_enabled {
        plan.tls_files = tls_files();
        plan.findings.push(ProvisionFinding::warning(
            codes::PKI_LEAF_REQUIRED,
            "tls.pki_dir",
            format!(
                "apply needs minio.crt, minio.key and internal-ca.crt in {} (run `pgctl pki issue` first)",
                settings.pki_dir
            ),
        ));
        plan.notes.push(
            "internal-CA TLS is active: MinIO loads certs/public.crt, certs/private.key and certs/CAs/ca.crt from /etc/minio/certs"
                .to_owned(),
        );
        plan.notes.push(
            "the tls-material step verifies (and fixes ownership of) those files; `pgctl provision apply --target minio` uploads minio.crt, minio.key and internal-ca.crt from tls.pki_dir, and applies fail closed when one is missing"
                .to_owned(),
        );
    } else {
        plan.notes.push(
            "plaintext HTTP endpoint configured (backup.s3_allow_insecure_http = true); use https:// with internal-CA TLS outside isolated development"
                .to_owned(),
        );
    }

    plan.notes.push(
        "root credentials are written as {{secret:...}} placeholders to /etc/pg/credentials/minio/ (0400) and delivered via systemd LoadCredential=; minio.env carries no secrets"
            .to_owned(),
    );
    plan.notes.push(
        "service account `minio` (deviating from TS `minio-user`) runs under ProtectSystem=strict and NoNewPrivileges=yes"
            .to_owned(),
    );
    if mode == ProvisionMode::Fresh {
        plan.notes.push(
            "fresh mode: MinIO binary, service account, directories, TLS tree and bucket versioning/lifecycle policy are converged; existing bucket data is never deleted"
                .to_owned(),
        );
    }

    plan.host = Some(ProvisionHost {
        id: settings.host.clone(),
        address: settings.address.clone(),
        role: "minio".to_owned(),
        service: "pg-minio".to_owned(),
        port: settings.api_port,
        cluster: None,
        steps: minio_steps(&settings, mode, &access_secret, &secret_secret),
    });
    plan.fingerprint = fingerprint(&plan);
    plan
}

/// Extract the bucket name from `s3://bucket/prefix` or `bucket/prefix` (port of TS `s3BucketName`).
#[must_use]
pub fn s3_bucket_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_scheme = trimmed.strip_prefix("s3://").unwrap_or(trimmed);
    without_scheme
        .split('/')
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// Validate an S3/MinIO bucket name (lowercase DNS-style, 3-63 characters, no `..`).
#[must_use]
pub fn is_valid_bucket_name(bucket: &str) -> bool {
    let length = bucket.len();
    if !(3..=63).contains(&length) || bucket.contains("..") {
        return false;
    }
    if bucket.parse::<std::net::Ipv4Addr>().is_ok() {
        return false;
    }
    let mut chars = bucket.chars();
    let first = chars.next().unwrap_or_default();
    let last = bucket.chars().next_back().unwrap_or_default();
    if !first.is_ascii_alphanumeric() || !last.is_ascii_alphanumeric() {
        return false;
    }
    bucket
        .chars()
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '.' | '-'))
}

/// Accept only an https/http/file URL without embedded credentials.
///
/// Returns `None` when the URL must be refused; the caller keeps it out of the rendered plan so a
/// `https://user:token@host/minio` value can never reach stdout, a file or a shell command.
#[must_use]
pub fn sanitize_binary_url(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Some(String::new());
    }
    if raw.starts_with("file://") {
        return Some(raw.to_owned());
    }
    let rest = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))?;
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(raw.to_owned())
}

/// Render `/etc/minio/minio.env` (no secrets — credentials arrive through `LoadCredential=`).
///
/// Port of `minioEnvFile` (`deploy/provisioners/backupEngineProvisioner.ts`) with root credentials
/// moved out of the environment file into systemd credentials (AD-13).
#[must_use]
pub fn render_env_file(settings: &MinioSettings) -> String {
    let api_addr = format!("{}:{}", bracketed(&settings.bind_host), settings.api_port);
    let console_addr = format!(
        "{}:{}",
        bracketed(&settings.console_bind_host),
        settings.console_port
    );
    let opts = if settings.tls_enabled {
        format!(
            "--address {api_addr} --console-address {console_addr} --certs-dir {}",
            settings.certs_dir
        )
    } else {
        format!("--address {api_addr} --console-address {console_addr}")
    };
    let mut text = managed_header("minio");
    text.push_str(
        "# Root credentials are delivered via systemd LoadCredential= (never stored in this file).\n",
    );
    text.push_str(&format!("MINIO_VOLUMES='{}'\n", settings.data_dir));
    text.push_str(&format!("MINIO_OPTS='{opts}'\n"));
    if settings.tls_enabled {
        text.push_str(&format!("MINIO_CERTS_DIR='{}'\n", settings.certs_dir));
    }
    text.push_str("MINIO_REGION_NAME='us-east-1'\n");
    text
}

/// Render the wrapper script that loads `MINIO_ROOT_USER` and `MINIO_ROOT_PASSWORD` from
/// `$CREDENTIALS_DIRECTORY` before `exec`ing `/usr/local/bin/minio server`.
#[must_use]
pub fn render_launcher_script(settings: &MinioSettings) -> String {
    let binary = shell_quote(&settings.binary_path);
    format!(
        "#!/usr/bin/env bash\n\
# managed by pgctl {}, do not edit\n\
set -euo pipefail\n\
if [ -z \"${{CREDENTIALS_DIRECTORY:-}}\" ]; then\n\
  echo 'CREDENTIALS_DIRECTORY is not set; start minio through systemd' >&2\n\
  exit 1\n\
fi\n\
export MINIO_ROOT_USER=\"$(cat \"$CREDENTIALS_DIRECTORY/minio-root-user\")\"\n\
export MINIO_ROOT_PASSWORD=\"$(cat \"$CREDENTIALS_DIRECTORY/minio-root-password\")\"\n\
# shellcheck disable=SC2086\n\
exec {binary} server $MINIO_OPTS \"$MINIO_VOLUMES\"\n",
        crate::storage::GENERATOR_VERSION
    )
}

/// Render `/etc/systemd/system/minio.service` (hardened, `LoadCredential=`, `ReadWritePaths`).
///
/// Port of `minioSystemdUnit` (`deploy/provisioners/backupEngineProvisioner.ts`) hardened to match
/// chapter 7 §10.
#[must_use]
pub fn render_unit(settings: &MinioSettings) -> String {
    let mut rw_paths = vec![settings.state_dir.clone()];
    if !rw_paths.contains(&settings.data_dir) {
        rw_paths.push(settings.data_dir.clone());
    }
    let rw_joined = rw_paths.join(" ");
    format!(
        "\
# managed by pgctl, do not edit
# MinIO object store: hardened systemd unit with LoadCredential root secrets
[Unit]
Description=MinIO object store (Payment Gateway backup target, port {port})
Documentation=https://min.io/docs/minio/linux/index.html
After=network-online.target
Wants=network-online.target
StartLimitIntervalSec=0

[Service]
Type=simple
User={user}
Group={group}
EnvironmentFile={env}
Environment=HOME={state}
ExecStart={launcher}
LoadCredential=minio-root-user:{root_user_cred}
LoadCredential=minio-root-password:{root_pass_cred}
Restart=always
RestartSec=3
TimeoutStopSec=30
LimitNOFILE=65536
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
ReadWritePaths={rw_joined}

[Install]
WantedBy=multi-user.target
",
        port = settings.api_port,
        user = settings.service_user,
        group = settings.service_group,
        env = settings.env_path,
        state = settings.state_dir,
        launcher = settings.launcher_path,
        root_user_cred = ROOT_USER_CREDENTIAL_PATH,
        root_pass_cred = ROOT_PASSWORD_CREDENTIAL_PATH,
        rw_joined = rw_joined,
    )
}

/// Render the idempotent MinIO binary installation script (port of TS `minioInstallScript`).
#[must_use]
pub fn render_install_script(settings: &MinioSettings, mode: ProvisionMode) -> String {
    let binary = shell_quote(&settings.binary_path);
    if mode == ProvisionMode::Update {
        return format!(
            "set -eu\n\
if [ -x {binary} ]; then exit 0; fi\n\
if command -v minio >/dev/null 2>&1; then ln -sf \"$(command -v minio)\" {binary}; exit 0; fi\n\
echo 'MinIO binary missing at {path}: run `pgctl provision apply --target minio --mode fresh` or pre-install minio' >&2\n\
exit 1",
            path = settings.binary_path,
        );
    }
    let version = shell_quote(&settings.version);
    if !settings.binary_url.is_empty() {
        let url = shell_quote(&settings.binary_url);
        format!(
            "set -eu\n\
MINIO_BIN={binary}\n\
if [ -x \"$MINIO_BIN\" ]; then exit 0; fi\n\
if command -v minio >/dev/null 2>&1; then ln -sf \"$(command -v minio)\" \"$MINIO_BIN\"; exit 0; fi\n\
curl -fsSL {url} -o \"$MINIO_BIN.tmp\" || {{ rm -f \"$MINIO_BIN.tmp\"; exit 1; }}\n\
chmod 0755 \"$MINIO_BIN.tmp\" && mv \"$MINIO_BIN.tmp\" \"$MINIO_BIN\"\n\
test -x \"$MINIO_BIN\""
        )
    } else {
        format!(
            "set -eu\n\
MINIO_BIN={binary}\n\
if [ -x \"$MINIO_BIN\" ]; then exit 0; fi\n\
if command -v minio >/dev/null 2>&1; then ln -sf \"$(command -v minio)\" \"$MINIO_BIN\"; exit 0; fi\n\
if ! command -v go >/dev/null 2>&1; then\n\
  echo 'MinIO is not installed and Go is unavailable: install minio, install Go, or set backup.minio.binary_url' >&2\n\
  exit 1\n\
fi\n\
tmp_gopath=$(mktemp -d) && trap 'rm -rf \"$tmp_gopath\"' EXIT\n\
GOBIN=/usr/local/bin GOPATH=\"$tmp_gopath\" GOFLAGS=-mod=mod go install \"github.com/minio/minio@\"$(printf '%s' {version})\n\
test -x \"$MINIO_BIN\""
        )
    }
}

/// Render the script that creates the `minio` service account and `/var/lib/minio`.
#[must_use]
pub fn render_service_account_script(settings: &MinioSettings) -> String {
    let user = shell_quote(&settings.service_user);
    let group = shell_quote(&settings.service_group);
    let state = shell_quote(&settings.state_dir);
    format!(
        "set -eu\n\
command -v useradd >/dev/null 2>&1 || {{ echo 'useradd is required (shadow-utils)' >&2; exit 1; }}\n\
getent group {group} >/dev/null 2>&1 || groupadd --system {group}\n\
id -u {user} >/dev/null 2>&1 || useradd --system --gid {group} --home {state} --shell /usr/sbin/nologin {user}\n\
install -d -m 0750 -o {user} -g {group} {state}"
    )
}

/// Render the script that creates the MinIO data, config, certs and credentials directories.
#[must_use]
pub fn render_dirs_script(settings: &MinioSettings) -> String {
    let user = shell_quote(&settings.service_user);
    let group = shell_quote(&settings.service_group);
    let data = shell_quote(&settings.data_dir);
    let config_dir = shell_quote(&settings.config_dir);
    let certs = shell_quote(&settings.certs_dir);
    let cas = shell_quote(&format!("{}/CAs", settings.certs_dir));
    let creds = shell_quote(CREDENTIALS_DIR);
    let launcher_dir = settings
        .launcher_path
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or("/usr/local/libexec");
    let launcher_dir = shell_quote(launcher_dir);
    format!(
        "set -eu\n\
install -d -m 0750 -o {user} -g {group} {data}\n\
install -d -m 0750 -o root -g {group} {config_dir}\n\
install -d -m 0750 -o {user} -g {group} {certs} {cas}\n\
install -d -m 0700 -o root -g root {creds}\n\
install -d -m 0755 -o root -g root {launcher_dir}"
    )
}

/// Render the internal-CA TLS material verification and permission-convergence script.
#[must_use]
pub fn render_tls_script(settings: &MinioSettings) -> String {
    let user = shell_quote(&settings.service_user);
    let group = shell_quote(&settings.service_group);
    let public = shell_quote(CERT_PUBLIC_PATH);
    let private = shell_quote(CERT_PRIVATE_PATH);
    let ca = shell_quote(CERT_CA_PATH);
    format!(
        "set -euo pipefail\n\
for f in {public} {private} {ca}; do\n\
  test -s \"$f\" || {{ echo \"missing MinIO internal-CA TLS file: $f\" >&2; exit 1; }}\n\
done\n\
chown {user}:{group} {public} {private} {ca}\n\
chmod 0640 {public}\n\
chmod 0600 {private}\n\
chmod 0644 {ca}"
    )
}

/// Render the service convergence script (start/restart and wait for `/minio/health/live`).
#[must_use]
pub fn render_apply_script(settings: &MinioSettings) -> String {
    let unit = shell_quote(&settings.unit_name);
    let health = shell_quote(&settings.health_url());
    let ca_flag = if settings.tls_enabled {
        format!("--cacert {} ", shell_quote(CERT_CA_PATH))
    } else {
        String::new()
    };
    format!(
        "set -u\n\
systemctl daemon-reload\n\
systemctl enable {unit} >/dev/null 2>&1 || true\n\
if ! systemctl is-active --quiet {unit}; then\n\
  systemctl start {unit}\n\
  echo __PG_APPLY__=started\n\
else\n\
  systemctl restart {unit}\n\
  echo __PG_APPLY__=restarted\n\
fi\n\
for i in $(seq 1 60); do\n\
  curl -fsS --max-time 3 {ca_flag}{health} >/dev/null 2>&1 && exit 0\n\
  sleep 1\n\
done\n\
echo 'MinIO did not become healthy at {raw_health} within 60s' >&2\n\
journalctl -u {unit} -n 30 --no-pager -q >&2 || true\n\
exit 1",
        raw_health = settings.health_url(),
    )
}

/// Render the idempotent bucket creation, versioning, and lifecycle policy script.
///
/// Port of `minioBucketScript` (`deploy/provisioners/backupEngineProvisioner.ts`) hardened to
/// read root credentials from `/etc/pg/credentials/minio/*` into a `umask 077` temporary curl
/// config (never passing credentials in `argv`, S-SEC-15) and extended with bucket versioning and
/// noncurrent-version lifecycle expiration.
#[must_use]
pub fn render_bucket_policy_script(settings: &MinioSettings) -> String {
    let bucket = shell_quote(&settings.bucket);
    let bucket_url = shell_quote(&format!(
        "{}/{}",
        settings.endpoint.trim_end_matches('/'),
        settings.bucket
    ));
    let versioning_url = shell_quote(&format!(
        "{}/{}?versioning",
        settings.endpoint.trim_end_matches('/'),
        settings.bucket
    ));
    let lifecycle_url = shell_quote(&format!(
        "{}/{}?lifecycle",
        settings.endpoint.trim_end_matches('/'),
        settings.bucket
    ));
    let ca_flag = if settings.tls_enabled {
        format!("--cacert {} ", shell_quote(CERT_CA_PATH))
    } else {
        String::new()
    };
    let user_file = shell_quote(ROOT_USER_CREDENTIAL_PATH);
    let pass_file = shell_quote(ROOT_PASSWORD_CREDENTIAL_PATH);
    let retention_days = settings.retention_days;
    format!(
        "set -euo pipefail\n\
d=$(umask 077 && mktemp -d) && trap 'rm -rf \"$d\"' EXIT\n\
test -s {user_file} && test -s {pass_file}\n\
printf 'user = \"%s:%s\"\\n' \"$(cat {user_file})\" \"$(cat {pass_file})\" > \"$d/curl.cfg\"\n\
chmod 0600 \"$d/curl.cfg\"\n\
code=\"$(curl -sS --max-time 20 {ca_flag}--config \"$d/curl.cfg\" -o /dev/null -w '%{{http_code}}' -X PUT --aws-sigv4 'aws:amz:us-east-1:s3' {bucket_url})\"\n\
case \"$code\" in\n\
  200|409) echo \"bucket {raw_bucket} ready (HTTP $code)\" ;;\n\
  *) echo \"creating bucket {raw_bucket} failed (HTTP $code)\" >&2; exit 1 ;;\n\
esac\n\
cat <<'EOF' > \"$d/versioning.xml\"\n\
<VersioningConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><Status>Enabled</Status></VersioningConfiguration>\n\
EOF\n\
curl -fsS --max-time 20 {ca_flag}--config \"$d/curl.cfg\" -X PUT --aws-sigv4 'aws:amz:us-east-1:s3' -H 'content-type: application/xml' --data-binary @\"$d/versioning.xml\" {versioning_url} >/dev/null\n\
cat <<'EOF' > \"$d/lifecycle.xml\"\n\
<LifecycleConfiguration><Rule><ID>pg-backup-retention</ID><Status>Enabled</Status><Filter><Prefix></Prefix></Filter><NoncurrentVersionExpiration><NoncurrentDays>{retention_days}</NoncurrentDays></NoncurrentVersionExpiration><AbortIncompleteMultipartUpload><DaysAfterInitiation>7</DaysAfterInitiation></AbortIncompleteMultipartUpload></Rule></LifecycleConfiguration>\n\
EOF\n\
md5=\"$(openssl dgst -md5 -binary \"$d/lifecycle.xml\" | openssl base64 -A)\"\n\
curl -fsS --max-time 20 {ca_flag}--config \"$d/curl.cfg\" -X PUT --aws-sigv4 'aws:amz:us-east-1:s3' -H 'content-type: application/xml' -H \"Content-MD5: $md5\" --data-binary @\"$d/lifecycle.xml\" {lifecycle_url} >/dev/null\n\
echo \"bucket {raw_bucket} versioning=Enabled lifecycle={retention_days}d\" >/dev/null\n\
test -n {bucket}",
        raw_bucket = settings.bucket,
    )
}

/// Render the `/minio/health/live` verification command.
#[must_use]
pub fn render_health_check_command(settings: &MinioSettings) -> String {
    let health = shell_quote(&settings.health_url());
    if settings.tls_enabled {
        format!(
            "curl -fsS --max-time 10 --cacert {} {health}",
            shell_quote(CERT_CA_PATH)
        )
    } else {
        format!("curl -fsS --max-time 10 {health}")
    }
}

fn minio_steps(
    settings: &MinioSettings,
    mode: ProvisionMode,
    access_secret: &str,
    secret_secret: &str,
) -> Vec<ProvisionStep> {
    let mut steps = vec![
        probe_step(
            "probe-service-account",
            format!(
                "check whether the {} service account exists",
                settings.service_user
            ),
            format!(
                "id -u {} >/dev/null 2>&1 && echo present || echo absent",
                shell_quote(&settings.service_user)
            ),
        ),
        probe_step(
            "probe-minio-binary",
            format!("check whether {} is installed", settings.binary_path),
            format!(
                "test -x {} && {} --version | head -n1 || echo absent",
                shell_quote(&settings.binary_path),
                shell_quote(&settings.binary_path)
            ),
        ),
        script_step(
            "install-minio",
            match mode {
                ProvisionMode::Fresh => format!("install MinIO binary at {}", settings.binary_path),
                ProvisionMode::Update => {
                    format!(
                        "verify MinIO binary is installed at {}",
                        settings.binary_path
                    )
                }
            },
            StepKind::Packages,
            true,
            render_install_script(settings, mode),
            RestartPolicy::None,
            Vec::new(),
        ),
        script_step(
            "service-account",
            format!(
                "create system group/user {} and {}",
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
                "create data ({}), config ({}), certs ({}) and credentials directories",
                settings.data_dir, settings.config_dir, settings.certs_dir
            ),
            StepKind::ConfigFile,
            true,
            render_dirs_script(settings),
            RestartPolicy::None,
            Vec::new(),
        ),
    ];

    if settings.tls_enabled {
        steps.push(script_step(
            "tls-material",
            "verify and converge internal-CA certs/public.crt, certs/private.key and certs/CAs/ca.crt",
            StepKind::TlsMaterial,
            true,
            render_tls_script(settings),
            RestartPolicy::RestartIfChanged,
            Vec::new(),
        ));
    }

    steps.push(file_step(
        "credential-root-user",
        format!(
            "write {} (root:root, 0400, LoadCredential source)",
            ROOT_USER_CREDENTIAL_PATH
        ),
        StepKind::ConfigFile,
        ROOT_USER_CREDENTIAL_PATH,
        0o400,
        "root",
        "root",
        secret_placeholder(access_secret),
        RestartPolicy::RestartIfChanged,
        vec![access_secret.to_owned()],
    ));
    steps.push(file_step(
        "credential-root-password",
        format!(
            "write {} (root:root, 0400, LoadCredential source)",
            ROOT_PASSWORD_CREDENTIAL_PATH
        ),
        StepKind::ConfigFile,
        ROOT_PASSWORD_CREDENTIAL_PATH,
        0o400,
        "root",
        "root",
        secret_placeholder(secret_secret),
        RestartPolicy::RestartIfChanged,
        vec![secret_secret.to_owned()],
    ));

    let env = render_env_file(settings);
    steps.push(file_step(
        "env-file",
        format!(
            "write {} (root:{}, 0640, no secrets)",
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

    let launcher = render_launcher_script(settings);
    steps.push(file_step(
        "launcher-script",
        format!(
            "write {} (root:root, 0755, loads credentials from $CREDENTIALS_DIRECTORY)",
            settings.launcher_path
        ),
        StepKind::ConfigFile,
        settings.launcher_path.clone(),
        0o755,
        "root",
        "root",
        launcher.clone(),
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    ));

    let unit = render_unit(settings);
    steps.push(file_step(
        "unit-file",
        format!("write {} (hardened, LoadCredential)", settings.unit_path),
        StepKind::Unit,
        settings.unit_path.clone(),
        0o644,
        "root",
        "root",
        unit.clone(),
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    ));

    let mut service_step = script_step(
        SERVICE_STEP_ID,
        format!(
            "converge {} service and wait for {}",
            settings.unit_name,
            settings.health_url()
        ),
        StepKind::Service,
        true,
        render_apply_script(settings),
        RestartPolicy::RestartIfChanged,
        Vec::new(),
    );
    service_step.idempotency_check = format!(
        "service:{}:{}:{}",
        sha256_hex(format!("{env}\n{launcher}\n{unit}\n{}", settings.api_port).as_bytes()),
        settings.unit_name,
        settings.api_port
    );
    steps.push(service_step);

    if !settings.bucket.is_empty() {
        steps.push(script_step(
            "bucket-policy",
            format!(
                "create bucket {} and enable versioning + {}d lifecycle policy",
                settings.bucket, settings.retention_days
            ),
            StepKind::ConfigFile,
            true,
            render_bucket_policy_script(settings),
            RestartPolicy::None,
            Vec::new(),
        ));
    }

    steps.push(verify_step(
        "verify-unit-active",
        format!("{} service is active", settings.unit_name),
        format!(
            "systemctl is-active --quiet {}",
            shell_quote(&settings.unit_name)
        ),
        VerifyExpect::ExitZero,
    ));
    steps.push(verify_step(
        "verify-data-dir-writable",
        format!("{} can write {}", settings.service_user, settings.data_dir),
        format!(
            "sudo -u {} test -w {}",
            shell_quote(&settings.service_user),
            shell_quote(&settings.data_dir)
        ),
        VerifyExpect::ExitZero,
    ));
    if settings.tls_enabled {
        steps.push(verify_step(
            "verify-tls-certs",
            "internal-CA certs/public.crt, certs/private.key (0600) and certs/CAs/ca.crt are present",
            format!(
                "test -s {} && test -s {} && test -s {} && test \"$(stat -c '%a' {})\" = \"600\"",
                shell_quote(CERT_PUBLIC_PATH),
                shell_quote(CERT_PRIVATE_PATH),
                shell_quote(CERT_CA_PATH),
                shell_quote(CERT_PRIVATE_PATH),
            ),
            VerifyExpect::ExitZero,
        ));
    }
    steps.push(verify_step(
        "verify-minio-health",
        format!("MinIO answers {}", settings.health_url()),
        render_health_check_command(settings),
        VerifyExpect::ExitZero,
    ));

    steps
}

fn tls_files() -> Vec<MinioTlsFile> {
    vec![
        MinioTlsFile {
            relative_path: "certs/public.crt".to_owned(),
            remote_path: CERT_PUBLIC_PATH.to_owned(),
            pki_source: "minio.crt".to_owned(),
            mode: 0o640,
        },
        MinioTlsFile {
            relative_path: "certs/private.key".to_owned(),
            remote_path: CERT_PRIVATE_PATH.to_owned(),
            pki_source: "minio.key".to_owned(),
            mode: 0o600,
        },
        MinioTlsFile {
            relative_path: "certs/CAs/ca.crt".to_owned(),
            remote_path: CERT_CA_PATH.to_owned(),
            pki_source: "internal-ca.crt".to_owned(),
            mode: 0o644,
        },
    ]
}

fn resolve_minio_mode(
    config: &PgctlConfig,
    parsed: Option<&ParsedEndpoint>,
    backup_host: Option<&pg_deploy_config::Host>,
) -> MinioMode {
    match config.backup.s3_mode {
        S3Mode::ManagedMinio => MinioMode::Managed,
        S3Mode::External => MinioMode::External,
        S3Mode::Auto => {
            let Some(ep) = parsed else {
                return MinioMode::Disabled;
            };
            let Some(host) = backup_host else {
                return MinioMode::External;
            };
            let lower = ep.host.to_ascii_lowercase();
            if is_loopback_host(&lower)
                || lower == host.peer_address().to_ascii_lowercase()
                || lower == host.address.to_ascii_lowercase()
            {
                MinioMode::Managed
            } else {
                MinioMode::External
            }
        }
    }
}

fn relevant_findings(config: &PgctlConfig, settings: &MinioSettings) -> Vec<ProvisionFinding> {
    let mut findings: Vec<ProvisionFinding> = validate(config)
        .into_iter()
        .filter(is_minio_problem)
        .map(|problem| ProvisionFinding {
            code: problem.code.to_owned(),
            path: problem.path,
            message: problem.message,
            severity: problem.severity,
        })
        .collect();

    if let Some(raw_endpoint) = config.backup.endpoint.as_deref() {
        if parse_endpoint_url(raw_endpoint).is_none() {
            findings.push(ProvisionFinding::error(
                codes::ENDPOINT_INVALID,
                "backup.endpoint",
                "must be an absolute http(s)://host[:port] URL",
            ));
        }
    }
    if settings.bucket.is_empty() {
        findings.push(ProvisionFinding::error(
            codes::BUCKET_MISSING,
            "backup.bucket",
            "managed MinIO requires a non-empty bucket name (e.g. s3://pg-backups)",
        ));
    } else if !is_valid_bucket_name(&settings.bucket) {
        findings.push(ProvisionFinding::error(
            codes::BUCKET_INVALID,
            "backup.bucket",
            format!(
                "'{}' is not a valid S3 bucket name (3-63 lowercase letters, digits, '.' or '-', starting and ending with a letter or digit)",
                settings.bucket
            ),
        ));
    }
    let raw_binary_url = config.backup.minio.binary_url.trim();
    if !raw_binary_url.is_empty() && sanitize_binary_url(raw_binary_url).is_none() {
        findings.push(ProvisionFinding::error(
            codes::BINARY_URL_INVALID,
            "backup.minio.binary_url",
            "must be an https:// or file:// URL without embedded credentials",
        ));
    } else if raw_binary_url.starts_with("http://") && config.is_production() {
        findings.push(ProvisionFinding::error(
            codes::BINARY_URL_INVALID,
            "backup.minio.binary_url",
            "plaintext http:// binary downloads are refused in production; use https:// or file://",
        ));
    }
    if !is_dedicated_data_dir(&settings.data_dir) {
        findings.push(ProvisionFinding::error(
            codes::DATA_DIR_UNSAFE,
            "backup.minio.data_dir",
            "must be a dedicated data directory, not a system path",
        ));
    }
    if settings.api_port == 0 {
        findings.push(ProvisionFinding::error(
            codes::PORT_INVALID,
            "backup.endpoint",
            "MinIO API port must be between 1 and 65535",
        ));
    }
    if settings.console_port == 0 {
        findings.push(ProvisionFinding::error(
            codes::PORT_INVALID,
            "backup.minio.console_port",
            "MinIO console port must be between 1 and 65535",
        ));
    }
    if settings.api_port == settings.console_port {
        findings.push(ProvisionFinding::error(
            codes::PORT_COLLISION,
            "backup.minio.console_port",
            "MinIO console port must differ from the S3 API port",
        ));
    }
    if !settings.tls_enabled {
        if config.is_production() {
            findings.push(ProvisionFinding::error(
                codes::TLS_INSECURE,
                "backup.endpoint",
                "managed MinIO must use https:// with internal-CA TLS in production",
            ));
        } else {
            findings.push(ProvisionFinding::warning(
                codes::TLS_INSECURE,
                "backup.endpoint",
                "plaintext http:// endpoint configured for MinIO; use https:// outside isolated development",
            ));
        }
    }
    findings
}

fn is_minio_problem(problem: &ConfigProblem) -> bool {
    // Rust pgctl provisions managed MinIO with internal-CA TLS, superseding the legacy TS-only
    // rule that rejected https:// for ManagedMinio.
    if problem.code == pg_deploy_config::codes::BACKUP_S3_INCOMPLETE
        && problem.message.contains("installed without TLS")
    {
        return false;
    }
    problem.path.starts_with("backup.minio")
        || problem.path == "backup.endpoint"
        || problem.path == "backup.bucket"
        || problem.path == "backup.access_key"
        || problem.path == "backup.secret_key"
        || problem.path == "backup.s3_allow_insecure_http"
}

fn resolve_credential_names(
    config: &PgctlConfig,
    settings: &MinioSettings,
    findings: &mut Vec<ProvisionFinding>,
) -> (String, String) {
    let access = resolve_one_secret(
        config,
        settings.access_key_ref.as_deref(),
        "backup.access_key",
        DEFAULT_ACCESS_KEY_SECRET,
        findings,
    );
    let secret = resolve_one_secret(
        config,
        settings.secret_key_ref.as_deref(),
        "backup.secret_key",
        DEFAULT_SECRET_KEY_SECRET,
        findings,
    );
    (access, secret)
}

fn resolve_one_secret(
    config: &PgctlConfig,
    reference: Option<&str>,
    path: &str,
    default_name: &str,
    findings: &mut Vec<ProvisionFinding>,
) -> String {
    match reference {
        Some(raw) if is_secret_reference(raw) => raw
            .strip_prefix("secret:")
            .unwrap_or(default_name)
            .to_owned(),
        Some(_) => {
            findings.push(ProvisionFinding::error(
                codes::SECRET_INVALID,
                path,
                "must be a secret:<name> reference: plaintext credentials never belong in pgctl.toml or a plan",
            ));
            default_name.to_owned()
        }
        None => {
            if config.is_production() {
                findings.push(ProvisionFinding::error(
                    codes::SECRET_INVALID,
                    path,
                    format!("is required in production (expected secret:{default_name})"),
                ));
            } else {
                findings.push(ProvisionFinding::warning(
                    codes::SECRET_INVALID,
                    path,
                    format!("unset; defaulting LoadCredential source to secret:{default_name}"),
                ));
            }
            default_name.to_owned()
        }
    }
}

fn parse_endpoint_url(raw: &str) -> Option<ParsedEndpoint> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let (scheme, rest) = match trimmed.strip_prefix("https://") {
        Some(rest) => ("https", rest),
        None => ("http", trimmed.strip_prefix("http://")?),
    };
    let authority = rest.split('/').next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let (ipv6, tail) = after_open.split_once(']')?;
        if ipv6.is_empty() {
            return None;
        }
        let port = if tail.is_empty() {
            default_port
        } else {
            let port_str = tail.strip_prefix(':')?;
            let parsed = port_str.parse::<u16>().ok()?;
            if parsed == 0 {
                return None;
            }
            parsed
        };
        (ipv6.to_owned(), port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        if h.is_empty() {
            return None;
        }
        let parsed = p.parse::<u16>().ok()?;
        if parsed == 0 {
            return None;
        }
        (h.to_owned(), parsed)
    } else {
        (authority.to_owned(), default_port)
    };
    if host.is_empty() {
        return None;
    }
    let normalized = format!("{scheme}://{}:{port}", bracketed(&host));
    Some(ParsedEndpoint {
        scheme: scheme.to_owned(),
        host,
        port,
        normalized,
    })
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]")
}

fn bracketed(value: &str) -> String {
    if value.contains(':') && !value.starts_with('[') {
        format!("[{value}]")
    } else {
        value.to_owned()
    }
}

fn fingerprint(plan: &MinioPlan) -> String {
    let mut identity = plan.clone();
    identity.fingerprint = String::new();
    let bytes = serde_json::to_vec(&identity).unwrap_or_default();
    sha256_hex(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::{Environment, Host, PgctlConfig, Role, S3Mode};

    fn host(name: &str, role: Role, address: &str) -> Host {
        Host {
            name: name.to_owned(),
            address: address.to_owned(),
            private_ip: address.to_owned(),
            roles: vec![role],
            ..Host::default()
        }
    }

    fn managed_config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts = vec![
            host("db-1", Role::PgPrimary, "10.0.0.21"),
            host("core-1", Role::Core, "10.0.0.11"),
            host("backup-1", Role::Backup, "10.0.0.60"),
        ];
        config.services.backup.enabled = true;
        config.backup.s3_mode = S3Mode::ManagedMinio;
        config.backup.endpoint = Some("https://10.0.0.60:9000".to_owned());
        config.backup.bucket = Some("s3://pg-backups/prod".to_owned());
        config.backup.access_key = Some("secret:backup_s3_access_key".to_owned());
        config.backup.secret_key = Some("secret:backup_s3_secret_key".to_owned());
        config
    }

    #[test]
    fn plan_is_deterministic_and_has_expected_schema() {
        let config = managed_config();
        let one = plan_minio(&config, ProvisionMode::Update);
        let two = plan_minio(&config, ProvisionMode::Update);
        assert_eq!(one, two);
        assert_eq!(one.schema, MINIO_PLAN_SCHEMA);
        assert_eq!(one.schema, "pgctl.minio-plan/v1");
        assert!(!one.has_errors(), "{:?}", one.findings);
        assert!(one.is_applicable());
        assert_eq!(one.to_json_pretty(), two.to_json_pretty());
        assert_eq!(one.fingerprint.len(), "sha256:".len() + 64);

        let fresh = plan_minio(&config, ProvisionMode::Fresh);
        assert_ne!(fresh.fingerprint, one.fingerprint);
        assert!(!fresh.has_errors(), "{:?}", fresh.findings);
    }

    #[test]
    fn plan_includes_minio_user_tls_credentials_unit_bucket_policy_and_health_check() {
        let plan = plan_minio(&managed_config(), ProvisionMode::Fresh);
        assert!(!plan.has_errors(), "{:?}", plan.findings);
        let host = plan.host.as_ref().expect("planned host");
        assert_eq!(host.id, "backup-1");
        assert_eq!(host.port, 9000);

        let tls_paths: Vec<&str> = plan
            .tls_files
            .iter()
            .map(|f| f.relative_path.as_str())
            .collect();
        assert_eq!(
            tls_paths,
            vec!["certs/public.crt", "certs/private.key", "certs/CAs/ca.crt"]
        );

        let json = plan.to_json_pretty();
        assert!(json.contains("User=minio"));
        assert!(json.contains("Group=minio"));
        assert!(json.contains("NoNewPrivileges=yes"));
        assert!(json.contains("ProtectSystem=strict"));
        assert!(json.contains("ReadWritePaths=/var/lib/minio /var/lib/minio/data"));
        assert!(json
            .contains("LoadCredential=minio-root-user:/etc/pg/credentials/minio/minio_root_user"));
        assert!(json.contains(
            "LoadCredential=minio-root-password:/etc/pg/credentials/minio/minio_root_password"
        ));
        assert!(json.contains("{{secret:backup_s3_access_key}}"));
        assert!(json.contains("{{secret:backup_s3_secret_key}}"));
        assert!(json.contains("/etc/minio/certs/public.crt"));
        assert!(json.contains("/etc/minio/certs/private.key"));
        assert!(json.contains("/etc/minio/certs/CAs/ca.crt"));
        assert!(json.contains("VersioningConfiguration"));
        assert!(json.contains("LifecycleConfiguration"));
        assert!(json.contains("/minio/health/live"));
    }

    #[test]
    fn literal_secrets_are_rejected_and_never_leak_into_plan() {
        let mut config = managed_config();
        config.backup.access_key = Some("SUPER_LITERAL_ACCESS_KEY_999".to_owned());
        config.backup.secret_key = Some("SUPER_LITERAL_SECRET_KEY_888".to_owned());

        let plan = plan_minio(&config, ProvisionMode::Update);
        assert!(plan.has_errors());
        assert!(plan
            .findings
            .iter()
            .any(|f| f.code == codes::SECRET_INVALID && f.is_error()));

        let raw_json = serde_json::to_string(&plan).expect("serialize");
        let pretty_json = plan.to_json_pretty();
        for text in [&raw_json, &pretty_json] {
            assert!(!text.contains("SUPER_LITERAL_ACCESS_KEY_999"), "{text}");
            assert!(!text.contains("SUPER_LITERAL_SECRET_KEY_888"), "{text}");
        }
        // Env file must never carry secret placeholders or credentials.
        let settings = plan.settings.as_ref().expect("settings");
        let env = render_env_file(settings);
        assert!(!env.contains("MINIO_ROOT_USER="));
        assert!(!env.contains("MINIO_ROOT_PASSWORD="));
        assert!(!env.contains("secret:"));
    }

    #[test]
    fn missing_backup_host_produces_blocking_finding() {
        let mut config = managed_config();
        config.hosts.retain(|h| !h.has_role(Role::Backup));

        let plan = plan_minio(&config, ProvisionMode::Update);
        assert!(plan.has_errors());
        assert!(plan.host.is_none());
        assert!(plan
            .findings
            .iter()
            .any(|f| f.code == crate::storage::codes::HOST_MISSING && f.is_error()));
    }

    #[test]
    fn auto_mode_distinguishes_local_minio_from_external_s3() {
        let mut local = managed_config();
        local.backup.s3_mode = S3Mode::Auto;
        local.backup.endpoint = Some("https://10.0.0.60:9000".to_owned());
        let local_plan = plan_minio(&local, ProvisionMode::Update);
        assert!(!local_plan.has_errors(), "{:?}", local_plan.findings);
        assert!(local_plan.host.is_some());

        let mut external = managed_config();
        external.backup.s3_mode = S3Mode::Auto;
        external.backup.endpoint = Some("https://s3.eu-central-1.amazonaws.com".to_owned());
        let external_plan = plan_minio(&external, ProvisionMode::Update);
        assert!(!external_plan.has_errors());
        assert!(external_plan.host.is_none());
        assert_eq!(external_plan.step_count(), 0);
    }

    #[test]
    fn to_provision_plan_preserves_hosts_steps_findings_and_fingerprint() {
        let plan = plan_minio(&managed_config(), ProvisionMode::Update);
        let generic = plan.to_provision_plan();
        assert_eq!(generic.schema, PROVISION_PLAN_SCHEMA);
        assert_eq!(generic.target, ProvisionTarget::Minio);
        assert_eq!(generic.environment, plan.environment);
        assert_eq!(generic.mode, plan.mode);
        assert_eq!(generic.fingerprint, plan.fingerprint);
        assert_eq!(generic.hosts.len(), 1);
        assert_eq!(generic.step_count(), plan.step_count());
        assert_eq!(generic.findings, plan.findings);
        assert!(generic.is_applicable());
    }

    #[test]
    fn dirs_script_creates_the_launcher_directory() {
        let plan = plan_minio(&managed_config(), ProvisionMode::Update);
        let settings = plan.settings.as_ref().expect("settings");
        let script = render_dirs_script(settings);
        assert!(script.contains("/usr/local/libexec"));
        assert!(script.contains(CREDENTIALS_DIR));
    }

    #[test]
    fn bucket_name_strips_scheme_and_prefix() {
        assert_eq!(s3_bucket_name("s3://pg-backups/prod/core"), "pg-backups");
        assert_eq!(s3_bucket_name("pg-backups"), "pg-backups");
        assert_eq!(s3_bucket_name("  s3://vault-1  "), "vault-1");
        assert!(is_valid_bucket_name("pg-backups"));
        assert!(is_valid_bucket_name("backup.vault-1"));
        assert!(!is_valid_bucket_name("PG-BACKUPS"));
        assert!(!is_valid_bucket_name("pg_backups"));
        assert!(!is_valid_bucket_name("-pg-backups"));
        assert!(!is_valid_bucket_name("pg-backups..old"));
        assert!(!is_valid_bucket_name("10.0.0.60"));
        assert!(!is_valid_bucket_name("ab"));
    }

    #[test]
    fn invalid_bucket_name_is_blocking() {
        let mut config = managed_config();
        config.backup.bucket = Some("s3://PG_BACKUPS/prod".to_owned());
        let plan = plan_minio(&config, ProvisionMode::Update);
        assert!(plan.has_errors());
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::BUCKET_INVALID && finding.is_error()));
    }

    #[test]
    fn a_binary_url_with_embedded_credentials_is_refused_and_never_rendered() {
        let mut config = managed_config();
        config.backup.minio.binary_url =
            "https://operator:SUPER_SECRET_TOKEN@downloads.example.ly/minio".to_owned();
        let plan = plan_minio(&config, ProvisionMode::Update);
        assert!(plan.has_errors());
        assert!(plan
            .findings
            .iter()
            .any(|finding| finding.code == codes::BINARY_URL_INVALID && finding.is_error()));
        let json = plan.to_json_pretty();
        assert!(!json.contains("SUPER_SECRET_TOKEN"), "{json}");
        assert!(!json.contains("operator:"), "{json}");
        assert_eq!(
            plan.settings
                .as_ref()
                .map(|settings| settings.binary_url.clone()),
            Some(String::new())
        );
    }

    #[test]
    fn every_rendered_minio_file_is_secret_free() {
        let config = managed_config();
        let plan = plan_minio(&config, ProvisionMode::Fresh);
        let settings = plan.settings.as_ref().expect("settings");
        // The rendered unit/launcher/env never carry a credential placeholder: only the two
        // LoadCredential file steps do, resolved at apply time.
        for text in [
            render_env_file(settings),
            render_launcher_script(settings),
            render_unit(settings),
            render_apply_script(settings),
            render_bucket_policy_script(settings),
        ] {
            assert!(!text.contains("{{secret:"), "{text}");
        }
    }

    #[test]
    fn port_collision_between_api_and_console_is_blocked() {
        let mut config = managed_config();
        config.backup.endpoint = Some("https://10.0.0.60:9001".to_owned());
        config.backup.minio.console_port = 9001;
        let plan = plan_minio(&config, ProvisionMode::Update);
        assert!(plan.has_errors());
        assert!(plan
            .findings
            .iter()
            .any(|f| f.code == codes::PORT_COLLISION && f.is_error()));
    }
}
