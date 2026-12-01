//! `pgctl provision … --target minio` — managed MinIO S3-compatible backup storage tier
//! (D5-T08).
//!
//! Port of the MinIO layer in `deploy/provisioners/backupEngineProvisioner.ts` and the MinIO
//! bootstrap steps of `deploy/deploy.ts`.
//!
//! The pure plan comes from [`pg_deploy_plan::minio::plan_minio`]; this module prints the
//! redacted plan JSON, writes optional `--out` snapshots (mode 0600), resolves the root
//! credentials and internal-CA TLS files on the control host, and converges the backup host via
//! [`crate::commands_provision::execute_plan_with_bindings`] when `--execute` or `provision
//! apply` is passed.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pg_deploy_config::PgctlConfig;
use pg_deploy_plan::minio::{plan_minio, MinioCredentialSource, MinioPlan};
use pg_deploy_plan::storage::{load_storage_file, ProvisionMode, ProvisionPlan};

use crate::cli::{Cli, ProvisionExecArgs};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION};
use crate::credential_upload::{
    self, CredentialBinding, CredentialSource, CredentialSpec, ResolvedCredential,
};
use crate::redact;
use crate::util;

/// Step ids that verify/consume the MinIO root credentials.
const ROOT_CREDENTIAL_STEPS: [&str; 3] = [
    "credential-root-user",
    "credential-root-password",
    "apply-minio",
];

/// Step id that verifies the internal-CA TLS files.
const TLS_STEP: &str = "tls-material";

/// Every `LoadCredential`/TLS file a MinIO plan expects, with its control-host source.
fn credential_specs(plan: &MinioPlan) -> Vec<CredentialSpec> {
    let mut specs = Vec::with_capacity(plan.credentials.len() + plan.tls_files.len());
    for credential in &plan.credentials {
        let source = match credential.source {
            MinioCredentialSource::RootUserSecret | MinioCredentialSource::RootPasswordSecret => {
                CredentialSource::Secret(credential.secret_name.clone())
            }
        };
        specs.push(CredentialSpec {
            id: credential.id.clone(),
            path: credential.path.clone(),
            mode: credential.mode,
            source,
        });
    }
    for file in &plan.tls_files {
        specs.push(CredentialSpec {
            id: file.relative_path.clone(),
            path: file.remote_path.clone(),
            mode: file.mode,
            source: CredentialSource::PkiFile(file.pki_source.clone()),
        });
    }
    specs
}

/// Bind the resolved files to the steps that verify them; any change re-runs `apply-minio`.
///
/// Root credentials are also written by their own `WriteFile` steps (secret placeholders); the
/// binding re-uploads them and adds their digest, while the TLS files have no plan step that
/// carries bytes and must be uploaded by the executor.
fn bindings(plan: &MinioPlan, resolved: &[ResolvedCredential]) -> Vec<CredentialBinding> {
    let mut root = Vec::new();
    let mut tls = Vec::new();
    for spec in credential_specs(plan) {
        let Some(credential) = resolved
            .iter()
            .find(|candidate| candidate.path == spec.path)
            .cloned()
        else {
            continue;
        };
        if spec
            .path
            .starts_with(pg_deploy_plan::minio::CREDENTIALS_DIR)
        {
            root.push(credential);
        } else {
            tls.push(credential);
        }
    }
    let mut bindings = Vec::new();
    if !root.is_empty() {
        bindings.push(CredentialBinding::new(&ROOT_CREDENTIAL_STEPS, root));
    }
    if !tls.is_empty() {
        // `tls-material` chowns the certificate to `minio:minio`; re-uploading it as root just
        // before the restart would undo that, so the service step only hashes the bytes.
        bindings.push(CredentialBinding::new(&[TLS_STEP], tls.clone()));
        bindings.push(CredentialBinding::digest_only(&["apply-minio"], tls));
    }
    bindings
}

fn load_config(cli: &Cli, file: &Option<PathBuf>) -> Result<PgctlConfig, Report> {
    let path = file.clone().or_else(|| cli.config.clone()).ok_or_else(|| {
        Report::usage("provision minio requires --file <pgctl.toml> (or the global --config)")
    })?;
    load_storage_file(&path)
        .map(|loaded| loaded.config)
        .map_err(|error| Report::failure(redact::redact_line(&error.to_string())))
}

fn dry_run_summary(plan: &ProvisionPlan) -> String {
    let mut lines = crate::commands_provision::plan_summary_lines(plan, "minio");
    for host in &plan.hosts {
        lines.push(format!(
            "  {} step(s) on {} ({}), dry run",
            host.steps.len(),
            host.id,
            host.address
        ));
        for step in &host.steps {
            lines.push(format!("    {:<24} {}", step.id, step.description));
        }
    }
    lines.join("\n")
}

/// `pgctl provision plan|apply --target minio`.
#[must_use]
pub fn run(
    cli: &Cli,
    file: Option<PathBuf>,
    mode: &str,
    execute: bool,
    out: Option<&Path>,
    exec: &ProvisionExecArgs,
) -> Report {
    let Some(mode) = ProvisionMode::parse(mode) else {
        return Report::usage("--mode must be fresh or update");
    };
    let config = match load_config(cli, &file) {
        Ok(config) => config,
        Err(report) => return report,
    };

    let plan = plan_minio(&config, mode);
    let has_errors = plan.has_errors();
    let json = crate::commands_provision::redact_plan_json(&plan.to_json_pretty());
    let provision_plan = plan.to_provision_plan();

    let mut stderr: Vec<String> = provision_plan
        .findings
        .iter()
        .map(|finding| redact::redact_line(&finding.to_string()))
        .collect();

    if let Some(out) = out {
        let payload = format!("{json}\n");
        if let Err(error) = util::write_atomic(out, payload.as_bytes(), 0o600) {
            return Report::failure(format!("{}: {error}", out.display()));
        }
        stderr.push(format!("wrote {}", out.display()));
    }

    let blocking = has_errors || !provision_plan.is_applicable();
    if !execute {
        let exit = if blocking { EXIT_FAILURE } else { EXIT_OK };
        let stdout = if cli.json {
            vec![json]
        } else {
            let mut text = dry_run_summary(&provision_plan);
            text.push_str(&format!(
                "\n  {} credential/TLS file(s) resolved on the control host and uploaded with --execute",
                credential_specs(&plan).len()
            ));
            vec![json, text]
        };
        return Report {
            exit,
            stdout,
            stderr,
        };
    }

    if blocking {
        stderr.push("the plan has blocking findings; nothing was changed".to_owned());
        return Report {
            exit: EXIT_FAILURE,
            stdout: vec![json],
            stderr,
        };
    }

    if provision_plan.hosts.is_empty() {
        stderr.push("the plan has no host (is managed MinIO configured for a backup host?); nothing was changed".to_owned());
        return Report {
            exit: EXIT_FAILURE,
            stdout: vec![json],
            stderr,
        };
    }

    // Fail closed before any connection: a missing TLS file or root credential would only be
    // discovered by MinIO (or systemd) after the unit is installed.
    let specs = credential_specs(&plan);
    let resolved = match credential_upload::resolve_specs(&config, &specs, exec.secrets.as_deref())
    {
        Ok(resolved) => resolved,
        Err(message) => {
            stderr.push(redact::redact_line(&message));
            stderr.push("nothing was changed".to_owned());
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: vec![json],
                stderr,
            };
        }
    };
    if let Err(message) = credential_upload::ensure_complete(&specs, &resolved) {
        stderr.push(redact::redact_line(&message));
        stderr.push("nothing was changed".to_owned());
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: vec![json],
            stderr,
        };
    }
    let mut bindings_by_host = BTreeMap::new();
    if let Some(host) = provision_plan.hosts.first() {
        bindings_by_host.insert(host.id.clone(), bindings(&plan, &resolved));
    }

    crate::commands_provision::execute_plan_with_bindings(
        &provision_plan,
        &config,
        exec,
        cli,
        json,
        stderr,
        "minio",
        &bindings_by_host,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use pg_deploy_config::{Environment, Host, Role};

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn exec_args() -> ProvisionExecArgs {
        ProvisionExecArgs {
            secrets: None,
            known_hosts: None,
            state_dir: None,
            sudo_password_env: "PGCTL_SUDO_PASSWORD".to_owned(),
            timeout_seconds: 60,
        }
    }

    #[test]
    fn usage_and_mode_errors_fail_without_connecting() {
        let c = cli(&["pgctl", "provision", "plan", "--target", "minio"]);
        let missing_file = run(&c, None, "update", false, None, &exec_args());
        assert_eq!(missing_file.exit, crate::commands::EXIT_USAGE);

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        std::fs::write(&path, "").expect("config");
        let bad_mode = run(&c, Some(path), "sideways", false, None, &exec_args());
        assert_eq!(bad_mode.exit, crate::commands::EXIT_USAGE);
    }

    #[test]
    fn dry_run_prints_valid_json_and_writes_out() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        let out = dir.path().join("minio-plan.json");

        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts.push(Host {
            name: "backup-1".to_owned(),
            address: "10.0.0.60".to_owned(),
            private_ip: "10.0.0.60".to_owned(),
            roles: vec![Role::Backup],
            ..Host::default()
        });
        std::fs::write(&path, toml::to_string_pretty(&config).expect("toml")).expect("write");

        let c = cli(&["pgctl", "--json", "provision", "plan", "--target", "minio"]);
        let report = run(&c, Some(path), "update", false, Some(&out), &exec_args());
        assert_eq!(report.stdout.len(), 1);
        let parsed: serde_json::Value =
            serde_json::from_str(&report.stdout[0]).expect("plan is valid JSON");
        assert!(parsed.is_object());
        let written = std::fs::read_to_string(&out).expect("plan written");
        assert_eq!(written.trim(), report.stdout[0].trim());
    }

    #[test]
    fn execute_without_a_managed_store_is_refused_before_connecting() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        let config = PgctlConfig::new(Environment::Development);
        std::fs::write(&path, toml::to_string_pretty(&config).expect("toml")).expect("write");

        let c = cli(&["pgctl", "provision", "apply", "--target", "minio"]);
        let report = run(&c, Some(path), "update", true, None, &exec_args());
        assert_eq!(report.exit, crate::commands::EXIT_FAILURE);
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("no host") || line.contains("blocking")));
    }

    fn managed_config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts.push(Host {
            name: "backup-1".to_owned(),
            address: "10.0.0.60".to_owned(),
            private_ip: "10.0.0.60".to_owned(),
            roles: vec![Role::Backup],
            ..Host::default()
        });
        config.services.backup.enabled = true;
        config.backup.s3_mode = pg_deploy_config::S3Mode::ManagedMinio;
        config.backup.endpoint = Some("https://10.0.0.60:9000".to_owned());
        config.backup.bucket = Some("s3://pg-backups/prod".to_owned());
        config.backup.access_key = Some("secret:backup_s3_access_key".to_owned());
        config.backup.secret_key = Some("secret:backup_s3_secret_key".to_owned());
        config
    }

    #[test]
    fn the_tls_and_root_files_are_resolved_from_pki_and_the_secret_store() {
        let plan = plan_minio(&managed_config(), ProvisionMode::Update);
        let specs = credential_specs(&plan);
        assert_eq!(specs.len(), 5, "{specs:?}");
        let root: Vec<&CredentialSpec> = specs
            .iter()
            .filter(|spec| {
                spec.path
                    .starts_with(pg_deploy_plan::minio::CREDENTIALS_DIR)
            })
            .collect();
        assert_eq!(root.len(), 2);
        assert!(root.iter().all(|spec| spec.mode == 0o400));
        assert!(
            root.iter()
                .any(|spec| spec.source
                    == CredentialSource::Secret("backup_s3_access_key".to_owned()))
        );
        let tls: Vec<&CredentialSpec> = specs
            .iter()
            .filter(|spec| spec.path.starts_with(pg_deploy_plan::minio::CERTS_DIR))
            .collect();
        assert_eq!(tls.len(), 3);
        assert!(tls
            .iter()
            .any(|spec| spec.source == CredentialSource::PkiFile("minio.crt".to_owned())));
        assert!(tls
            .iter()
            .any(|spec| spec.source == CredentialSource::PkiFile("minio.key".to_owned())));
        assert!(tls
            .iter()
            .any(|spec| spec.source == CredentialSource::PkiFile("internal-ca.crt".to_owned())));
    }

    #[test]
    fn bindings_attach_credentials_to_the_steps_that_verify_them() {
        let plan = plan_minio(&managed_config(), ProvisionMode::Update);
        let specs = credential_specs(&plan);
        let resolved: Vec<ResolvedCredential> = specs
            .iter()
            .map(|spec| ResolvedCredential {
                id: spec.id.clone(),
                path: spec.path.clone(),
                mode: spec.mode,
                data: format!("fixture-{}", spec.id).into_bytes(),
            })
            .collect();
        let bindings = bindings(&plan, &resolved);
        assert_eq!(bindings.len(), 3);
        let root = bindings
            .iter()
            .find(|binding| {
                binding
                    .step_ids
                    .contains(&"credential-root-user".to_owned())
            })
            .expect("root binding");
        assert!(
            root.upload,
            "root credential files are rewritten before the file step"
        );
        assert_eq!(root.credentials.len(), 2);
        let tls = bindings
            .iter()
            .find(|binding| binding.step_ids.contains(&TLS_STEP.to_owned()))
            .expect("tls binding");
        assert!(tls.upload, "the TLS bytes are uploaded before tls-material");
        assert_eq!(tls.credentials.len(), 3);
        let service = bindings
            .iter()
            .find(|binding| {
                binding.step_ids == vec!["apply-minio".to_owned()] && binding.credentials.len() == 3
            })
            .expect("service digest binding");
        assert!(
            !service.upload,
            "the service step must not re-upload a chowned certificate"
        );
        assert_eq!(service.credentials.len(), 3);
    }

    #[test]
    fn plaintext_development_mode_has_no_tls_files() {
        let mut config = managed_config();
        config.backup.endpoint = Some("http://10.0.0.60:9000".to_owned());
        config.backup.s3_allow_insecure_http = true;
        let plan = plan_minio(&config, ProvisionMode::Update);
        let specs = credential_specs(&plan);
        assert!(
            specs
                .iter()
                .all(|spec| !spec.path.starts_with(pg_deploy_plan::minio::CERTS_DIR)),
            "{specs:?}"
        );
    }
}
