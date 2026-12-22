//! `LoadCredential`/TLS material resolution and upload for the provision targets.
//!
//! `pgctl provision apply` never writes secret or certificate bytes through a plan: the plan names
//! a file and the executor has to place it. The object-storage target already did that in its own
//! module; this module is the shared form the MinIO, backup-daemon, object-storage and
//! `pgctl service install` paths use.
//!
//! # Contract
//!
//! - A [`CredentialSpec`] says *where the bytes come from*: a file under `tls.pki_dir` (leaf, key,
//!   CA, CRL) or a value in the 0600/age secret store. A spec never carries a value.
//! - [`resolve_specs`] reads every byte on the control host and fails closed: a missing
//!   certificate or secret stops the run **before** the first SSH connection, so a unit is never
//!   installed with a `LoadCredential=` path that systemd cannot read.
//! - [`apply_host_with_credentials`] uploads the resolved bytes immediately before the step that
//!   verifies them (mode `0400`, root-owned; the target's own step may chown a certificate to its
//!   daemon) and appends a digest of the bytes to that step's convergence marker. Rotating a leaf
//!   or a secret therefore re-uploads it and re-runs the service step instead of being skipped as
//!   "unchanged".
//! - No value is ever printed: [`ResolvedCredential`]'s `Debug` shows the path, the mode and the
//!   length only, and the marker carries a SHA-256 digest.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pg_deploy_config::PgctlConfig;
use pg_deploy_plan::storage::{
    ProvisionHost, ProvisionStep, ProvisionTarget, RestartPolicy, StepApply, StepKind,
};

use crate::provision_exec::{
    marker_path, run_step, Actuator, ApplyOptions, HostReport, Secrets, StepFailure,
};
use crate::util;

/// File names that always come from the internal PKI directory.
fn is_pki_file(file: &str) -> bool {
    file.ends_with(".crt") || file.ends_with(".key") || file.ends_with(".pem") || file == "crl.pem"
}

/// Where the bytes of one credential come from. Never a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredentialSource {
    /// A file under `[tls].pki_dir` (`minio.crt`, `backup-daemon.key`, `internal-ca.crt`, ...).
    PkiFile(String),
    /// A value in the secret store under this name.
    Secret(String),
    /// A connection string composed from `pgctl.toml` and the store (`DATABASE_URL`, ...),
    /// keyed by the environment name ([`crate::db_urls::runtime_credentials`]).
    Composed(String),
}

/// One credential file a plan expects on a host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialSpec {
    /// Credential id inside the unit (`tls-ca`, `backup-key`, `backup-s3-access-key`).
    pub id: String,
    /// Absolute remote path (`/etc/pg/credentials/<service>/<file>`).
    pub path: String,
    /// File mode; `0400` for every `LoadCredential` file.
    pub mode: u32,
    /// Where the bytes come from.
    pub source: CredentialSource,
}

/// Bytes resolved on the control host. `Debug` never prints them.
#[derive(Clone, PartialEq, Eq)]
pub struct ResolvedCredential {
    /// Credential id inside the unit.
    pub id: String,
    /// Absolute remote path.
    pub path: String,
    /// File mode.
    pub mode: u32,
    /// File bytes.
    pub data: Vec<u8>,
}

impl std::fmt::Debug for ResolvedCredential {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ResolvedCredential")
            .field("id", &self.id)
            .field("path", &self.path)
            .field("mode", &format_args!("{:04o}", self.mode))
            .field("bytes", &self.data.len())
            .finish()
    }
}

/// Credentials uploaded immediately before (and hashed into) specific plan steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialBinding {
    /// Step ids that need these bytes uploaded before they run and whose markers include them.
    pub step_ids: Vec<String>,
    /// Resolved bytes.
    pub credentials: Vec<ResolvedCredential>,
    /// False for a digest-only binding: the step already owns the bytes (for example a
    /// certificate the previous step chowned to its daemon), and only its marker must change.
    pub upload: bool,
}

impl CredentialBinding {
    /// Build an uploading binding for one or more step ids.
    #[must_use]
    pub fn new(step_ids: &[&str], credentials: Vec<ResolvedCredential>) -> Self {
        Self {
            step_ids: step_ids.iter().map(|id| (*id).to_owned()).collect(),
            credentials,
            upload: true,
        }
    }

    /// Build a digest-only binding: the marker changes with the bytes, but nothing is rewritten.
    #[must_use]
    pub fn digest_only(step_ids: &[&str], credentials: Vec<ResolvedCredential>) -> Self {
        Self {
            step_ids: step_ids.iter().map(|id| (*id).to_owned()).collect(),
            credentials,
            upload: false,
        }
    }
}

/// Map a credential file name to its secret-store name, when it is not a PKI file.
///
/// The names are the environment keys the services read, normalised to the store's upper-case
/// convention; `pgctl service install` and `secrets set` share this mapping.
#[must_use]
pub fn secret_name_for_file(file: &str) -> Option<&'static str> {
    match file {
        "kms_master_key" => Some("KMS_MASTER_KEY"),
        "kms_keys_json" => Some("KMS_KEYS_JSON"),
        "session_signing_ed25519_seed" => Some("SESSION_SIGNING_ED25519_SEED"),
        "backup_encryption_key" => Some("BACKUP_ENCRYPTION_KEY_HEX"),
        "backup_s3_access_key" => Some("BACKUP_S3_ACCESS_KEY"),
        "backup_s3_secret_key" => Some("BACKUP_S3_SECRET_KEY"),
        "fake_rails_admin_password" => Some("FAKE_RAILS_ADMIN_PASSWORD"),
        "fake_rails_jwt_secret" => Some("FAKE_RAILS_JWT_SECRET"),
        "fake_rails_seeder_token" => Some("FAKE_RAILS_SEEDER_TOKEN"),
        "fake_rails_control_token" => Some("FAKE_RAILS_CONTROL_TOKEN"),
        "fake_rails_provider_api_key" => Some("FAKE_RAILS_PROVIDER_API_KEY"),
        "fake_rails_provider_api_secret" => Some("FAKE_RAILS_PROVIDER_API_SECRET"),
        "fake_rails_webhook_rsa_private_key" => Some("FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY"),
        "testing_server_attestation" => Some("TESTING_SERVER_ATTESTATION"),
        "testing_server_attestation_pubkey" => Some("TESTING_SERVER_ATTESTATION_PUBKEY"),
        "testing_server_attestation_pubkeys" => Some("TESTING_SERVER_ATTESTATION_PUBKEYS"),
        "testing_server_attestation_key_ids" => Some("TESTING_SERVER_ATTESTATION_KEY_IDS"),
        "object_storage_kek_keyring" => Some("OBJECT_STORAGE_KEK_KEYRING"),
        "object_storage_live_kek_keyring" => Some("OBJECT_STORAGE_LIVE_KEK_KEYRING"),
        "object_storage_sandbox_kek_keyring" => Some("OBJECT_STORAGE_SANDBOX_KEK_KEYRING"),
        "smtp_password" => Some("SMTP_PASSWORD"),
        "sms_webhook_secret" => Some("SMS_WEBHOOK_SECRET"),
        "google_client_secret" => Some("GOOGLE_CLIENT_SECRET"),
        _ => None,
    }
}

fn object_storage_kek_secret_name(reference: Option<&str>, default: &str) -> String {
    reference
        .map(str::trim)
        .and_then(|value| value.strip_prefix("secret:"))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(default)
        .to_ascii_uppercase()
}

/// Credential specs for one service, resolved against the document.
///
/// The backup daemon's S3 files take their store names from `backup.access_key` /
/// `backup.secret_key` (so `secret:<name>` is honoured); every other secret file uses the fixed
/// environment-key mapping. Fail closed on a file with no known source.
pub fn service_specs(config: &PgctlConfig, service: &str) -> Result<Vec<CredentialSpec>, String> {
    let credentials = pg_deploy_plan::credentials_for_config(config, service);
    let (s3_access, s3_secret) = pg_deploy_plan::backup_daemon::s3_secret_names(config);
    let mut specs = Vec::with_capacity(credentials.len());
    for credential in credentials {
        let file = credential
            .path
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_owned();
        let source = if matches!(
            credential.id.as_str(),
            "DATABASE_URL"
                | "LEADER_ELECTION_DATABASE_URL"
                | "AUDIT_DATABASE_URL"
                | "LOG_DATABASE_URL"
                | "REDIS_URL"
                | "FAKE_RAILS_DATABASE_URL"
        ) {
            CredentialSource::Composed(credential.id.clone())
        } else if is_pki_file(&file) {
            CredentialSource::PkiFile(file.clone())
        } else if service.starts_with("pg-backup-daemon") && file == "backup_s3_access_key" {
            CredentialSource::Secret(s3_access.clone())
        } else if service.starts_with("pg-backup-daemon") && file == "backup_s3_secret_key" {
            CredentialSource::Secret(s3_secret.clone())
        } else if service.starts_with("pg-backup-daemon") && file == "pg_primary_password" {
            CredentialSource::Secret(pg_deploy_plan::backup_daemon::pg_secret_names(config).0)
        } else if service.starts_with("pg-backup-daemon") && file == "pg_replication_password" {
            CredentialSource::Secret(
                pg_deploy_plan::backup_daemon::pg_secret_names(config)
                    .1
                    .ok_or_else(|| {
                        "pg_replication_password credential has no database.replication_password"
                            .to_owned()
                    })?,
            )
        } else if service.starts_with("pg-backup-daemon") && file == "pg_audit_password" {
            CredentialSource::Secret(
                pg_deploy_plan::backup_daemon::pg_secret_names(config)
                    .2
                    .ok_or_else(|| {
                        "pg_audit_password credential has no audit_database.password".to_owned()
                    })?,
            )
        } else if file == "object_storage_live_kek_keyring" {
            let reference = if config.is_production() {
                config.object_storage.live_kek.as_deref()
            } else {
                config.object_storage.live_kek_reference()
            };
            if config.is_production() && reference.is_none() {
                return Err(
                    "object_storage.live_kek is required in production; the legacy shared KEK fallback is disabled"
                        .to_owned(),
                );
            }
            CredentialSource::Secret(object_storage_kek_secret_name(
                reference,
                "OBJECT_STORAGE_LIVE_KEK_KEYRING",
            ))
        } else if file == "object_storage_sandbox_kek_keyring" {
            let reference = if config.is_production() {
                config.object_storage.sandbox_kek.as_deref()
            } else {
                config.object_storage.sandbox_kek_reference()
            };
            if config.is_production() && reference.is_none() {
                return Err(
                    "object_storage.sandbox_kek is required in production; the legacy shared KEK fallback is disabled"
                        .to_owned(),
                );
            }
            CredentialSource::Secret(object_storage_kek_secret_name(
                reference,
                "OBJECT_STORAGE_SANDBOX_KEK_KEYRING",
            ))
        } else if file == "object_storage_kek_keyring" {
            CredentialSource::Secret(object_storage_kek_secret_name(
                config.object_storage.kek.as_deref(),
                "OBJECT_STORAGE_KEK_KEYRING",
            ))
        } else if file == pg_deploy_config::FAKE_RAILS_WEBHOOK_RSA_KEY_FILE {
            let reference = if config.is_production() {
                config
                    .services
                    .fake_rails
                    .webhook_rsa_private_key
                    .as_deref()
            } else {
                config
                    .services
                    .fake_rails
                    .webhook_rsa_private_key
                    .as_deref()
                    .or(Some("secret:FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY"))
            };
            if config.is_production() && reference.is_none() {
                return Err(
                    "services.fake_rails.webhook_rsa_private_key is required in production; the Fake Rails webhook RSA signing key must be a secret reference"
                        .to_owned(),
                );
            }
            CredentialSource::Secret(
                reference
                    .and_then(|value| value.trim().strip_prefix("secret:"))
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .unwrap_or("FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY")
                    .to_ascii_uppercase(),
            )
        } else {
            match secret_name_for_file(&file) {
                Some(name) => CredentialSource::Secret(name.to_owned()),
                None => {
                    return Err(format!(
                        "credential {} ({file}) has no known source (PKI file or secret-store name)",
                        credential.id
                    ));
                }
            }
        };
        specs.push(CredentialSpec {
            id: credential.id,
            path: credential.path,
            mode: 0o400,
            source,
        });
    }
    Ok(specs)
}

/// Load the secret map once from `--secrets`/`PGCTL_SECRETS_FILE`.
fn load_store(secrets_path: Option<&Path>) -> Result<BTreeMap<String, String>, String> {
    let path = secrets_path
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("PGCTL_SECRETS_FILE").map(PathBuf::from))
        .ok_or_else(|| {
            "this plan needs secret material; pass --secrets <PATH> with a 0600 NAME=value file or an age-encrypted store".to_owned()
        })?;
    crate::secrets::load_secret_map_at(&path)
}

fn store_value<'a>(store: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
    store
        .get(&name.trim().to_ascii_uppercase())
        .or_else(|| store.get(name))
        .map(String::as_str)
}

/// Resolve every spec on the control host.
pub fn resolve_specs(
    config: &PgctlConfig,
    specs: &[CredentialSpec],
    secrets_path: Option<&Path>,
) -> Result<Vec<ResolvedCredential>, String> {
    if specs.is_empty() {
        return Ok(Vec::new());
    }
    let pki_dir = util::expand_tilde(Path::new(&config.tls.pki_dir));
    let mut store: Option<BTreeMap<String, String>> = None;
    let mut composed: Option<BTreeMap<String, String>> = None;
    let mut resolved = Vec::with_capacity(specs.len());
    for spec in specs {
        let data = match &spec.source {
            CredentialSource::Composed(key) => {
                if composed.is_none() {
                    if store.is_none() {
                        store = Some(load_store(secrets_path)?);
                    }
                    let values = store
                        .as_ref()
                        .ok_or_else(|| "secret store failed to load".to_owned())?;
                    let (service, host) = composed_target(config, &spec.path)?;
                    composed = Some(crate::db_urls::runtime_credentials(
                        config, &service, &host, values,
                    )?);
                }
                composed
                    .as_ref()
                    .and_then(|values| values.get(key))
                    .ok_or_else(|| {
                        format!(
                            "credential {} could not be composed from pgctl.toml",
                            spec.id
                        )
                    })?
                    .as_bytes()
                    .to_vec()
            }
            CredentialSource::PkiFile(file) => {
                let path = pki_dir.join(file);
                std::fs::read(&path).map_err(|error| {
                    format!(
                        "credential {} needs {}: {error} (run `pgctl pki issue` first)",
                        spec.id,
                        path.display()
                    )
                })?
            }
            CredentialSource::Secret(name) => {
                if store.is_none() {
                    store = Some(load_store(secrets_path)?);
                }
                let values = store
                    .as_ref()
                    .ok_or_else(|| "secret store failed to load".to_owned())?;
                let value = store_value(values, name).ok_or_else(|| {
                    format!(
                        "credential {} needs secret {name}, which is not in the store",
                        spec.id
                    )
                })?;
                if spec.path.ends_with(&format!(
                    "/{}",
                    pg_deploy_config::FAKE_RAILS_WEBHOOK_RSA_KEY_FILE
                )) {
                    pg_deploy_config::decode_fake_rails_webhook_rsa_key(value)
                        .map_err(|reason| {
                            format!(
                                "credential {} secret {name}: Fake Rails webhook RSA key {reason}",
                                spec.id
                            )
                        })?
                        .into_bytes()
                } else {
                    value.as_bytes().to_vec()
                }
            }
        };
        resolved.push(ResolvedCredential {
            id: spec.id.clone(),
            path: spec.path.clone(),
            mode: spec.mode,
            data,
        });
    }
    Ok(resolved)
}

/// Service name and host of a `/etc/pg/credentials/<service>/<file>` credential path.
fn composed_target(config: &PgctlConfig, path: &str) -> Result<(String, String), String> {
    let service = path
        .strip_prefix("/etc/pg/credentials/")
        .and_then(|rest| rest.split('/').next())
        .ok_or_else(|| format!("{path}: not a service credential path"))?
        .to_owned();
    let plan = pg_deploy_plan::plan(config);
    let host = plan
        .services
        .iter()
        .find(|planned| planned.name == service)
        .map(|planned| planned.host.clone())
        .ok_or_else(|| format!("{service}: not in the plan"))?;
    Ok((service, host))
}

/// Resolve every credential a service needs (see [`service_specs`]).
pub fn resolve_service(
    config: &PgctlConfig,
    service: &str,
    secrets_path: Option<&Path>,
) -> Result<Vec<ResolvedCredential>, String> {
    let specs = service_specs(config, service)?;
    resolve_specs(config, &specs, secrets_path)
}

/// Fail closed when a resolved set is missing a credential the plan expects.
pub fn ensure_complete(
    expected: &[CredentialSpec],
    resolved: &[ResolvedCredential],
) -> Result<(), String> {
    let missing: Vec<&str> = expected
        .iter()
        .filter(|spec| !resolved.iter().any(|candidate| candidate.path == spec.path))
        .map(|spec| spec.path.as_str())
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "credential(s) not resolved ({}); nothing after the credential step was applied",
            missing.join(", ")
        ))
    }
}

/// Digest of resolved bytes (paths, modes and values) for the convergence marker.
#[must_use]
pub fn digest(credentials: &[ResolvedCredential]) -> String {
    let mut buffer: Vec<u8> = Vec::new();
    for credential in credentials {
        buffer.extend_from_slice(credential.path.as_bytes());
        buffer.push(0);
        buffer.extend_from_slice(&credential.mode.to_le_bytes());
        buffer.push(0);
        buffer.extend_from_slice(&credential.data);
        buffer.push(0);
    }
    util::sha256_bytes(&buffer)
}

/// Credentials bound to a step, in binding order.
fn bound_credentials<'a>(
    bindings: &'a [CredentialBinding],
    step_id: &str,
) -> Vec<&'a ResolvedCredential> {
    let mut credentials = Vec::new();
    for binding in bindings {
        if binding.step_ids.iter().any(|id| id == step_id) {
            credentials.extend(binding.credentials.iter());
        }
    }
    credentials
}

/// Marker value of a step: the plan's check (including any resolved secret digest) plus the digest
/// of its bound credentials.
fn effective_check(
    step: &ProvisionStep,
    bindings: &[CredentialBinding],
    secrets: &Secrets,
) -> Result<String, String> {
    let base = crate::provision_exec::marker_check(step, secrets)?;
    let credentials = bound_credentials(bindings, &step.id);
    if credentials.is_empty() {
        return Ok(base);
    }
    let owned: Vec<ResolvedCredential> = credentials.into_iter().cloned().collect();
    Ok(format!("{base}:{}", digest(&owned)))
}

/// Converge one host, uploading bound credentials before their steps.
///
/// Mirrors [`crate::provision_exec::apply_host`] (probes are advisory, the first failure stops the
/// host) and adds the credential uploads and their marker digests. Files with
/// `{{secret:<name>}}` placeholders are resolved from `secrets`, exactly like the storage executor.
pub fn apply_host_with_credentials(
    target: ProvisionTarget,
    host: &ProvisionHost,
    bindings: &[CredentialBinding],
    secrets: &Secrets,
    actuator: &mut dyn Actuator,
    options: &ApplyOptions,
) -> Result<HostReport, StepFailure> {
    let mut report = HostReport {
        host: host.id.clone(),
        ..HostReport::default()
    };
    let mut inputs = crate::provision_exec::ApplyInputs::default();
    for step in &host.steps {
        let marker = marker_path(target, &host.id, &step.id);
        let expected = effective_check(step, bindings, secrets)
            .map_err(|message| failure(host, step, message))?;
        let credential_bound = bindings.iter().any(|binding| {
            !binding.credentials.is_empty() && binding.step_ids.iter().any(|id| id == &step.id)
        });
        let expected = inputs.expected(step, expected);
        let current = actuator
            .read_marker(&marker)
            .map_err(|message| failure(host, step, message))?;
        let forced = inputs.forced(step);
        if current.trim() == expected && !forced {
            inputs.observe(step, &expected, false, credential_bound);
            report.skipped.push(step.id.clone());
            continue;
        }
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
        for binding in bindings {
            if !binding.upload || !binding.step_ids.iter().any(|id| id == &step.id) {
                continue;
            }
            for credential in &binding.credentials {
                actuator
                    .write_file(&credential.path, credential.mode, &credential.data)
                    .map_err(|error| {
                        failure(
                            host,
                            step,
                            format!("cannot upload credential {}: {error}", credential.id),
                        )
                    })?;
            }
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
        inputs.observe(step, &expected, true, credential_bound);
        report.changed.push(step.id.clone());
    }
    Ok(report)
}

fn restart_label(policy: RestartPolicy) -> &'static str {
    match policy {
        RestartPolicy::None => "nothing",
        RestartPolicy::Reload => "reload",
        RestartPolicy::RestartIfChanged => "restart if changed",
        RestartPolicy::Restart => "restart",
    }
}

fn failure(host: &ProvisionHost, step: &ProvisionStep, message: impl Into<String>) -> StepFailure {
    StepFailure {
        host: host.id.clone(),
        step: step.id.clone(),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::time::Duration;

    use pg_deploy_config::{Environment, Host, Role};
    use pg_deploy_plan::storage::VerifyExpect;

    use crate::ssh::CommandOutput;

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts.push(Host {
            name: "backup-1".to_owned(),
            address: "10.0.0.60".to_owned(),
            private_ip: "10.0.0.60".to_owned(),
            roles: vec![Role::Backup],
            ..Host::default()
        });
        config
    }

    #[test]
    fn the_secret_mapping_matches_the_environment_keys() {
        assert_eq!(
            secret_name_for_file("kms_master_key"),
            Some("KMS_MASTER_KEY")
        );
        assert_eq!(
            secret_name_for_file("kms_keys_json"),
            Some("KMS_KEYS_JSON"),
            "the explicit key ring is a LoadCredential named after the env key"
        );
        assert_eq!(
            secret_name_for_file("backup_encryption_key"),
            Some("BACKUP_ENCRYPTION_KEY_HEX")
        );
        assert_eq!(
            secret_name_for_file("backup_s3_access_key"),
            Some("BACKUP_S3_ACCESS_KEY")
        );
        assert_eq!(
            secret_name_for_file("object_storage_kek_keyring"),
            Some("OBJECT_STORAGE_KEK_KEYRING")
        );
        assert_eq!(
            secret_name_for_file("object_storage_live_kek_keyring"),
            Some("OBJECT_STORAGE_LIVE_KEK_KEYRING")
        );
        assert_eq!(
            secret_name_for_file("object_storage_sandbox_kek_keyring"),
            Some("OBJECT_STORAGE_SANDBOX_KEK_KEYRING")
        );
        assert_eq!(
            secret_name_for_file("fake_rails_webhook_rsa_private_key"),
            Some("FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY")
        );
        assert_eq!(secret_name_for_file("unknown_file"), None);
        assert!(is_pki_file("crl.pem"));
        assert!(is_pki_file("internal-ca.crt"));
        assert!(is_pki_file("backup-daemon.key"));
        assert!(!is_pki_file("backup_encryption_key"));
    }

    #[test]
    fn fake_rails_webhook_rsa_key_is_decoded_from_the_secret_store() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("internal-ca.crt"), "fixture-ca").expect("ca");
        let pem = pg_deploy_config::generate_fake_rails_webhook_rsa_key_pem().expect("key");
        let encoded = pg_deploy_config::encode_fake_rails_webhook_rsa_key(&pem);
        let store = dir.path().join("secrets.env");
        std::fs::write(
            &store,
            format!(
                "FAKE_RAILS_ADMIN_PASSWORD=T7!qZ2#vL9@wR4$x\nFAKE_RAILS_JWT_SECRET=f3a8c2e19d7b6504a1e8c3f72b9d605e\nFAKE_RAILS_SEEDER_TOKEN=7b3e9d1c6a4f80e25d9c2b7a1f603e84\nFAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY={encoded}\n"
            ),
        )
        .expect("store");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o600)).expect("mode");
        }
        let mut config = config();
        config.tls.pki_dir = dir.path().display().to_string();
        config.services.fake_rails.store_mode = pg_deploy_config::FakeRailsStoreMode::Sqlite;
        config.services.fake_rails.webhook_rsa_private_key =
            Some("secret:FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY".to_owned());
        let specs = service_specs(&config, "pg-fake-rails-back").expect("specs");
        let webhook = specs
            .iter()
            .find(|spec| spec.id == "FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY")
            .expect("webhook key spec");
        assert_eq!(
            webhook.source,
            CredentialSource::Secret("FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY".to_owned())
        );
        assert!(webhook
            .path
            .ends_with("/fake_rails_webhook_rsa_private_key"));
        let resolved = resolve_specs(&config, &specs, Some(&store)).expect("resolve");
        let key = resolved
            .iter()
            .find(|credential| credential.id == "FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY")
            .expect("resolved key");
        assert_eq!(key.data, pem.as_bytes());
        assert!(!format!("{resolved:?}").contains("BEGIN PRIVATE KEY"));
    }

    #[test]
    fn backup_daemon_specs_include_the_s3_pair_only_when_configured() {
        let base = service_specs(&config(), "pg-backup-daemon").expect("specs");
        assert!(
            !base
                .iter()
                .any(|spec| spec.source
                    == CredentialSource::Secret("BACKUP_S3_ACCESS_KEY".to_owned()))
        );

        let mut with_s3 = config();
        with_s3.backup.engine = pg_deploy_config::BackupEngine::WalG;
        with_s3.backup.walg_sha256 = Some("00".repeat(32));
        with_s3.backup.endpoint = Some("https://10.0.0.60:9000".to_owned());
        with_s3.backup.bucket = Some("s3://pg-backups/prod".to_owned());
        with_s3.backup.access_key = Some("secret:custom_access".to_owned());
        with_s3.backup.secret_key = Some("secret:custom_secret".to_owned());
        let specs = service_specs(&with_s3, "pg-backup-daemon").expect("specs");
        let access = specs
            .iter()
            .find(|spec| spec.id == pg_deploy_plan::backup_daemon::S3_ACCESS_KEY_CREDENTIAL_ID)
            .expect("s3 access spec");
        assert_eq!(
            access.source,
            CredentialSource::Secret("custom_access".to_owned())
        );
        let secret = specs
            .iter()
            .find(|spec| spec.id == pg_deploy_plan::backup_daemon::S3_SECRET_KEY_CREDENTIAL_ID)
            .expect("s3 secret spec");
        assert_eq!(
            secret.source,
            CredentialSource::Secret("custom_secret".to_owned())
        );
        for spec in &specs {
            assert_eq!(spec.mode, 0o400);
            assert!(spec
                .path
                .starts_with("/etc/pg/credentials/pg-backup-daemon/"));
        }
    }

    #[test]
    fn resolve_fails_closed_on_a_missing_pki_file_without_printing_a_value() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut config = config();
        config.tls.pki_dir = dir.path().display().to_string();
        let specs = service_specs(&config, "pg-backup-daemon").expect("specs");
        let error = resolve_specs(&config, &specs, None).expect_err("missing pki");
        assert!(error.contains("pgctl pki issue"), "{error}");
        assert!(error.contains("internal-ca.crt"), "{error}");
        // No value can appear: nothing was read.
        let debug = format!("{:?}", specs);
        assert!(!debug.contains("BEGIN CERTIFICATE"));
    }

    #[test]
    fn resolve_reads_pki_files_and_secret_values_from_the_store() {
        let dir = tempfile::tempdir().expect("tempdir");
        for name in [
            "internal-ca.crt",
            "backup-daemon.crt",
            "backup-daemon.key",
            "backup-client.crt",
            "backup-client.key",
            "crl.pem",
        ] {
            std::fs::write(dir.path().join(name), format!("fixture-{name}")).expect("write");
        }
        let store = dir.path().join("secrets.env");
        std::fs::write(
            &store,
            "BACKUP_ENCRYPTION_KEY_HEX=fixture-key\nKMS_MASTER_KEY=fixture-kms\n",
        )
        .expect("store");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o600)).expect("mode");
        }
        let mut config = config();
        config.tls.pki_dir = dir.path().display().to_string();
        let specs = service_specs(&config, "pg-backup-daemon").expect("specs");
        let resolved = resolve_specs(&config, &specs, Some(&store)).expect("resolve");
        assert_eq!(resolved.len(), specs.len());
        let key = resolved
            .iter()
            .find(|credential| credential.id == "backup-key")
            .expect("backup key");
        assert_eq!(key.data, b"fixture-key".to_vec());
        assert!(!format!("{resolved:?}").contains("fixture-key"));
    }

    #[test]
    fn a_missing_secret_is_an_error_that_names_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        for name in [
            "internal-ca.crt",
            "backup-daemon.crt",
            "backup-daemon.key",
            "backup-client.crt",
            "backup-client.key",
            "crl.pem",
        ] {
            std::fs::write(dir.path().join(name), "fixture").expect("write");
        }
        let store = dir.path().join("secrets.env");
        std::fs::write(&store, "OTHER=value\n").expect("store");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o600)).expect("mode");
        }
        let mut config = config();
        config.tls.pki_dir = dir.path().display().to_string();
        let specs = service_specs(&config, "pg-backup-daemon").expect("specs");
        let error = resolve_specs(&config, &specs, Some(&store)).expect_err("missing secret");
        assert!(error.contains("BACKUP_ENCRYPTION_KEY_HEX"), "{error}");
    }

    #[test]
    fn ensure_complete_names_every_missing_path() {
        let specs = vec![
            CredentialSpec {
                id: "a".to_owned(),
                path: "/etc/pg/credentials/x/a".to_owned(),
                mode: 0o400,
                source: CredentialSource::Secret("A".to_owned()),
            },
            CredentialSpec {
                id: "b".to_owned(),
                path: "/etc/pg/credentials/x/b".to_owned(),
                mode: 0o400,
                source: CredentialSource::PkiFile("b.crt".to_owned()),
            },
        ];
        let resolved = vec![ResolvedCredential {
            id: "a".to_owned(),
            path: "/etc/pg/credentials/x/a".to_owned(),
            mode: 0o400,
            data: b"value".to_vec(),
        }];
        let error = ensure_complete(&specs, &resolved).expect_err("missing b");
        assert!(error.contains("/etc/pg/credentials/x/b"), "{error}");
        assert!(!error.contains("value"));
    }

    /// In-memory host: markers, uploaded files and executed scripts.
    #[derive(Default)]
    struct FakeHost {
        markers: BTreeMap<String, String>,
        files: BTreeMap<String, (u32, Vec<u8>)>,
        scripts: Vec<String>,
    }

    impl Actuator for FakeHost {
        fn read_marker(&mut self, path: &str) -> Result<String, String> {
            Ok(self.markers.get(path).cloned().unwrap_or_default())
        }

        fn write_marker(&mut self, path: &str, check: &str) -> Result<(), String> {
            self.markers.insert(path.to_owned(), check.to_owned());
            Ok(())
        }

        fn write_file(&mut self, path: &str, mode: u32, data: &[u8]) -> Result<(), String> {
            self.files.insert(path.to_owned(), (mode, data.to_vec()));
            Ok(())
        }

        fn exec(
            &mut self,
            script: &str,
            _privileged: bool,
            _timeout: Duration,
        ) -> Result<CommandOutput, String> {
            self.scripts.push(script.to_owned());
            Ok(CommandOutput {
                status: 0,
                stdout: b"active\n".to_vec(),
                stderr: Vec::new(),
            })
        }
    }

    fn host() -> ProvisionHost {
        ProvisionHost {
            id: "backup-1".to_owned(),
            address: "10.0.0.60".to_owned(),
            role: "backup".to_owned(),
            service: "pg-backup-daemon".to_owned(),
            port: 4090,
            cluster: None,
            steps: vec![
                ProvisionStep {
                    id: "credentials".to_owned(),
                    description: "verify credentials".to_owned(),
                    kind: StepKind::TlsMaterial,
                    sensitive: true,
                    restart: RestartPolicy::RestartIfChanged,
                    idempotency_check: "credentials-check".to_owned(),
                    apply: StepApply::Verify(pg_deploy_plan::storage::VerifySpec {
                        command: "true".to_owned(),
                        expect: VerifyExpect::ExitZero,
                    }),
                },
                ProvisionStep {
                    id: "service".to_owned(),
                    description: "start".to_owned(),
                    kind: StepKind::Service,
                    sensitive: false,
                    restart: RestartPolicy::RestartIfChanged,
                    idempotency_check: "service-check".to_owned(),
                    apply: StepApply::RunScript(pg_deploy_plan::storage::ScriptSpec {
                        privileged: true,
                        script: "systemctl restart pg-backup-daemon".to_owned(),
                        secret_refs: Vec::new(),
                    }),
                },
            ],
        }
    }

    fn credential(value: &[u8]) -> ResolvedCredential {
        ResolvedCredential {
            id: "backup-key".to_owned(),
            path: "/etc/pg/credentials/pg-backup-daemon/backup_encryption_key".to_owned(),
            mode: 0o400,
            data: value.to_vec(),
        }
    }

    #[test]
    fn bound_credentials_are_uploaded_and_hashed_into_their_steps() {
        let host = host();
        let binding =
            CredentialBinding::new(&["credentials", "service"], vec![credential(b"first-key")]);
        let mut actuator = FakeHost::default();
        let first = apply_host_with_credentials(
            ProvisionTarget::BackupDaemon,
            &host,
            std::slice::from_ref(&binding),
            &Secrets::default(),
            &mut actuator,
            &ApplyOptions::default(),
        )
        .expect("first");
        assert_eq!(
            first.changed,
            vec!["credentials".to_owned(), "service".to_owned()]
        );
        assert_eq!(
            actuator.files[&binding.credentials[0].path],
            (0o400, b"first-key".to_vec())
        );
        let marker = marker_path(ProvisionTarget::BackupDaemon, "backup-1", "service");
        assert_ne!(actuator.markers[&marker], "service-check");

        // A converged host is a no-op.
        let second = apply_host_with_credentials(
            ProvisionTarget::BackupDaemon,
            &host,
            std::slice::from_ref(&binding),
            &Secrets::default(),
            &mut actuator,
            &ApplyOptions::default(),
        )
        .expect("second");
        assert!(second.changed.is_empty(), "{second:?}");
        assert_eq!(second.skipped.len(), host.steps.len());

        // Rotating the value re-uploads it and re-runs both bound steps.
        let rotated =
            CredentialBinding::new(&["credentials", "service"], vec![credential(b"rotated")]);
        let third = apply_host_with_credentials(
            ProvisionTarget::BackupDaemon,
            &host,
            std::slice::from_ref(&rotated),
            &Secrets::default(),
            &mut actuator,
            &ApplyOptions::default(),
        )
        .expect("third");
        assert!(third.changed.contains(&"credentials".to_owned()));
        assert!(third.changed.contains(&"service".to_owned()));
        assert_eq!(
            actuator.files[&rotated.credentials[0].path].1,
            b"rotated".to_vec()
        );
    }

    #[test]
    fn rotating_credentials_on_a_no_restart_step_invalidates_the_following_daemon_apply() {
        let mut host = host();
        host.steps.insert(
            1,
            ProvisionStep {
                id: "fake-rails-tls".to_owned(),
                description: "verify TLS material".to_owned(),
                kind: StepKind::Verify,
                sensitive: false,
                restart: RestartPolicy::None,
                idempotency_check: "tls-check".to_owned(),
                apply: StepApply::Verify(pg_deploy_plan::storage::VerifySpec {
                    command: "test -s /fake-rails.crt".to_owned(),
                    expect: VerifyExpect::ExitZero,
                }),
            },
        );
        let binding = CredentialBinding::new(&["fake-rails-tls"], vec![credential(b"first")]);
        let mut actuator = FakeHost::default();
        let first = apply_host_with_credentials(
            ProvisionTarget::BackupDaemon,
            &host,
            std::slice::from_ref(&binding),
            &Secrets::default(),
            &mut actuator,
            &ApplyOptions::default(),
        )
        .expect("first");
        assert!(first.changed.contains(&"fake-rails-tls".to_owned()));
        assert!(first.changed.contains(&"service".to_owned()));

        let second = apply_host_with_credentials(
            ProvisionTarget::BackupDaemon,
            &host,
            std::slice::from_ref(&binding),
            &Secrets::default(),
            &mut actuator,
            &ApplyOptions::default(),
        )
        .expect("second");
        assert!(second.changed.is_empty(), "{second:?}");

        let rotated =
            CredentialBinding::new(&["fake-rails-tls"], vec![credential(b"rotated-cert")]);
        let third = apply_host_with_credentials(
            ProvisionTarget::BackupDaemon,
            &host,
            std::slice::from_ref(&rotated),
            &Secrets::default(),
            &mut actuator,
            &ApplyOptions::default(),
        )
        .expect("third");
        assert!(third.changed.contains(&"fake-rails-tls".to_owned()));
        assert!(
            third.changed.contains(&"service".to_owned()),
            "rotating TLS credentials must reload the daemon: {third:?}"
        );
        assert_eq!(
            actuator.files[&rotated.credentials[0].path].1,
            b"rotated-cert".to_vec()
        );
    }

    #[test]
    fn a_dry_run_uploads_nothing() {
        let host = host();
        let binding = CredentialBinding::new(&["credentials"], vec![credential(b"secret")]);
        let mut actuator = FakeHost::default();
        let report = apply_host_with_credentials(
            ProvisionTarget::BackupDaemon,
            &host,
            &[binding],
            &Secrets::default(),
            &mut actuator,
            &ApplyOptions {
                dry_run: true,
                ..ApplyOptions::default()
            },
        )
        .expect("dry run");
        assert_eq!(report.would_change.len(), host.steps.len());
        assert!(actuator.files.is_empty());
        assert!(actuator.markers.is_empty());
    }

    #[test]
    fn a_digest_only_binding_changes_the_marker_without_rewriting_the_file() {
        let host = host();
        let binding = CredentialBinding::digest_only(&["service"], vec![credential(b"first")]);
        let mut actuator = FakeHost::default();
        apply_host_with_credentials(
            ProvisionTarget::BackupDaemon,
            &host,
            std::slice::from_ref(&binding),
            &Secrets::default(),
            &mut actuator,
            &ApplyOptions::default(),
        )
        .expect("first");
        assert!(
            actuator.files.is_empty(),
            "a digest-only binding never writes a file"
        );
        let marker = marker_path(ProvisionTarget::BackupDaemon, "backup-1", "service");
        let first = actuator.markers[&marker].clone();

        let rotated = CredentialBinding::digest_only(&["service"], vec![credential(b"second")]);
        let second = apply_host_with_credentials(
            ProvisionTarget::BackupDaemon,
            &host,
            std::slice::from_ref(&rotated),
            &Secrets::default(),
            &mut actuator,
            &ApplyOptions::default(),
        )
        .expect("second");
        assert!(second.changed.contains(&"service".to_owned()));
        assert_ne!(actuator.markers[&marker], first);
        assert!(actuator.files.is_empty());
    }

    #[test]
    fn markers_use_the_target_so_two_targets_never_share_one() {
        let host = host();
        let binding = CredentialBinding::new(&["service"], vec![credential(b"k")]);
        let mut actuator = FakeHost::default();
        apply_host_with_credentials(
            ProvisionTarget::Minio,
            &host,
            &[binding],
            &Secrets::default(),
            &mut actuator,
            &ApplyOptions::default(),
        )
        .expect("apply");
        assert!(actuator
            .markers
            .keys()
            .all(|path| path.starts_with("/var/lib/pgctl/state/provision/minio/")));
    }
}
