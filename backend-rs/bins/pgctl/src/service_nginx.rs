//! `pgctl provision … --target nginx` — edge reverse-proxy vhosts, TLS and rate-limit
//! configuration (D5-T04).
//!
//! Port of `deploy/lib/hostPlanner.ts:buildNginx` and `deploy/deploy.ts:renderNginx` (plus the
//! certbot renewal units of `deploy/lib/certRenewal.ts`).
//!
//! The pure plan comes from [`pg_deploy_plan::nginx::plan_nginx`]; this module prints the
//! redacted plan JSON, writes optional `--out` snapshots (mode 0600), and converges hosts via
//! [`crate::commands_provision::execute_plan`] and [`crate::provision_exec`] when `--execute` or
//! `provision apply` is passed.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pg_deploy_config::PgctlConfig;
use pg_deploy_plan::nginx::{plan_nginx, NginxPlan, NginxSiteKind, FAKE_RAILS_CONTROL_DIR};
use pg_deploy_plan::storage::{load_storage_file, ProvisionMode, ProvisionPlan};

use crate::cli::{Cli, ProvisionExecArgs};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK};
use crate::credential_upload::{CredentialBinding, ResolvedCredential};
use crate::redact;
use crate::util;

fn load_config(cli: &Cli, file: &Option<PathBuf>) -> Result<PgctlConfig, Report> {
    let path = file.clone().or_else(|| cli.config.clone()).ok_or_else(|| {
        Report::usage("provision nginx requires --file <pgctl.toml> (or the global --config)")
    })?;
    load_storage_file(&path)
        .map(|loaded| loaded.config)
        .map_err(|error| Report::failure(redact::redact_line(&error.to_string())))
}

fn dry_run_summary(plan: &ProvisionPlan) -> String {
    let mut lines = crate::commands_provision::plan_summary_lines(plan, "nginx");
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

/// `pgctl provision plan|apply --target nginx`.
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

    let plan = plan_nginx(&config, mode);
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
            vec![json, dry_run_summary(&provision_plan)]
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
        stderr.push("the plan has no Nginx host (are the edge portals enabled and assigned?); nothing was changed".to_owned());
        return Report {
            exit: EXIT_FAILURE,
            stdout: vec![json],
            stderr,
        };
    }

    let bindings = match control_tls_bindings(&config, &plan) {
        Ok(bindings) => bindings,
        Err(message) => {
            return Report {
                exit: EXIT_FAILURE,
                stdout: vec![json],
                stderr: vec![
                    redact::redact_line(&message),
                    "nothing was changed".to_owned(),
                ],
            };
        }
    };
    crate::commands_provision::execute_plan_with_bindings(
        &provision_plan,
        &config,
        exec,
        cli,
        json,
        stderr,
        "nginx",
        &bindings,
    )
}

/// Upload the internal-TLS material of the Fake Rails `/control/` vhost before `nginx -t`.
///
/// The plan is pure and never carries certificate bytes. One binding per Fake Rails host writes
/// the server leaf, key, internal CA and the client leaf used by the readiness probe and by the
/// core. A missing local leaf fails closed before the first SSH connection.
fn control_tls_bindings(
    config: &PgctlConfig,
    plan: &NginxPlan,
) -> Result<BTreeMap<String, Vec<CredentialBinding>>, String> {
    let hosts: Vec<&str> = {
        let mut names: Vec<&str> = plan
            .sites
            .iter()
            .filter(|site| site.site == NginxSiteKind::FakeRailsControl)
            .map(|site| site.host.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    };
    if hosts.is_empty() {
        return Ok(BTreeMap::new());
    }
    let pki = util::expand_tilde(Path::new(&config.tls.pki_dir));
    let mut bindings = BTreeMap::new();
    for host in hosts {
        let credentials = vec![
            read_control_material(&pki, "server.crt", "fake-rails.crt", 0o644)?,
            read_control_material(&pki, "server.key", "fake-rails.key", 0o400)?,
            read_control_material(&pki, "ca.crt", "internal-ca.crt", 0o644)?,
            read_control_material(&pki, "client.crt", "fake-rails-client.crt", 0o644)?,
            read_control_material(&pki, "client.key", "fake-rails-client.key", 0o400)?,
        ];
        bindings.insert(
            host.to_owned(),
            vec![CredentialBinding::new(
                &["fake-rails-control-tls"],
                credentials,
            )],
        );
    }
    Ok(bindings)
}

fn read_control_material(
    pki: &Path,
    remote_name: &str,
    local_name: &str,
    mode: u32,
) -> Result<ResolvedCredential, String> {
    let path = pki.join(local_name);
    let data = std::fs::read(&path).map_err(|error| {
        format!(
            "Fake Rails /control needs {}: {error} (run `pgctl pki issue` first)",
            path.display()
        )
    })?;
    Ok(ResolvedCredential {
        id: remote_name.to_owned(),
        path: format!("{FAKE_RAILS_CONTROL_DIR}/{remote_name}"),
        mode,
        data,
    })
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
        let c = cli(&["pgctl", "provision", "plan", "--target", "nginx"]);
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
        let out = dir.path().join("nginx-plan.json");

        let mut config = PgctlConfig::new(Environment::Development);
        config.hosts.push(Host {
            name: "edge-1".to_owned(),
            address: "10.0.0.30".to_owned(),
            private_ip: "10.0.0.30".to_owned(),
            roles: vec![Role::Admin, Role::Merchant, Role::Checkout],
            ..Host::default()
        });
        std::fs::write(&path, toml::to_string_pretty(&config).expect("toml")).expect("write");

        let c = cli(&["pgctl", "--json", "provision", "plan", "--target", "nginx"]);
        let report = run(&c, Some(path), "update", false, Some(&out), &exec_args());
        assert_eq!(report.stdout.len(), 1);
        let parsed: serde_json::Value =
            serde_json::from_str(&report.stdout[0]).expect("plan is valid JSON");
        assert!(parsed.is_object());
        let written = std::fs::read_to_string(&out).expect("plan written");
        assert_eq!(written.trim(), report.stdout[0].trim());
    }

    #[test]
    fn a_remote_fake_rails_host_gets_the_control_tls_binding() {
        let dir = tempfile::tempdir().expect("tempdir");
        let pki = dir.path().join("pki");
        std::fs::create_dir_all(&pki).expect("pki");
        for (name, bytes) in [
            ("fake-rails.crt", b"server-cert".as_slice()),
            ("fake-rails.key", b"server-key".as_slice()),
            ("internal-ca.crt", b"internal-ca".as_slice()),
            ("fake-rails-client.crt", b"client-cert".as_slice()),
            ("fake-rails-client.key", b"client-key".as_slice()),
        ] {
            std::fs::write(pki.join(name), bytes).expect("material");
        }

        let mut config = PgctlConfig::new(Environment::Development);
        config.tls.pki_dir = pki.display().to_string();
        config.services.edges.enabled = false;
        config.services.fake_rails.enabled = true;
        config.services.fake_rails.allow_in_production = true;
        config.hosts.push(Host {
            name: "core-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            private_ip: "10.0.0.11".to_owned(),
            roles: vec![Role::Core],
            ..Host::default()
        });
        config.hosts.push(Host {
            name: "rails-1".to_owned(),
            address: "10.0.0.12".to_owned(),
            private_ip: "10.0.0.12".to_owned(),
            roles: vec![Role::FakeRails],
            ..Host::default()
        });

        let plan = plan_nginx(&config, ProvisionMode::Update);
        assert!(
            plan.sites
                .iter()
                .any(|site| site.site == NginxSiteKind::FakeRailsControl),
            "the remote core must get the /control vhost"
        );
        let bindings = control_tls_bindings(&config, &plan).expect("bindings");
        let host = bindings.get("rails-1").expect("rails host binding");
        assert_eq!(host[0].credentials.len(), 5);
        assert_eq!(host[0].step_ids, vec!["fake-rails-control-tls"]);
        assert!(host[0]
            .credentials
            .iter()
            .any(|credential| credential.path == "/etc/pg/fake-rails-control/ca.crt"));
        assert!(host[0].credentials.iter().any(|credential| credential.path
            == "/etc/pg/fake-rails-control/client.key"
            && credential.mode == 0o400
            && credential.data == b"client-key"));
    }

    #[test]
    fn a_remote_plan_dry_run_renders_the_control_site() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        let mut config = PgctlConfig::new(Environment::Development);
        config.services.edges.enabled = false;
        config.services.fake_rails.enabled = true;
        config.services.fake_rails.allow_in_production = true;
        config.hosts.push(Host {
            name: "core-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            private_ip: "10.0.0.11".to_owned(),
            roles: vec![Role::Core],
            ..Host::default()
        });
        config.hosts.push(Host {
            name: "rails-1".to_owned(),
            address: "10.0.0.12".to_owned(),
            private_ip: "10.0.0.12".to_owned(),
            roles: vec![Role::FakeRails],
            ..Host::default()
        });
        std::fs::write(&path, toml::to_string_pretty(&config).expect("toml")).expect("write");
        let c = cli(&["pgctl", "--json", "provision", "plan", "--target", "nginx"]);
        let report = run(&c, Some(path), "update", false, None, &exec_args());
        assert_eq!(report.exit, crate::commands::EXIT_OK, "{:?}", report.stderr);
        assert!(report.stdout[0].contains("fake-rails-control"));
        assert!(report.stdout[0].contains("ssl_verify_client on"));
        assert!(report.stdout[0].contains("fake-rails-control-tls"));
    }

    #[test]
    fn missing_control_material_fails_closed_before_any_connection() {
        let dir = tempfile::tempdir().expect("tempdir");
        let pki = dir.path().join("pki");
        std::fs::create_dir_all(&pki).expect("pki");
        // Only some material exists: the client key is deliberately absent.
        for name in [
            "fake-rails.crt",
            "fake-rails.key",
            "internal-ca.crt",
            "fake-rails-client.crt",
        ] {
            std::fs::write(pki.join(name), b"material").expect("material");
        }
        let mut config = PgctlConfig::new(Environment::Development);
        config.tls.pki_dir = pki.display().to_string();
        config.services.edges.enabled = false;
        config.services.fake_rails.enabled = true;
        config.services.fake_rails.allow_in_production = true;
        config.hosts.push(Host {
            name: "core-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            private_ip: "10.0.0.11".to_owned(),
            roles: vec![Role::Core],
            ..Host::default()
        });
        config.hosts.push(Host {
            name: "rails-1".to_owned(),
            address: "10.0.0.12".to_owned(),
            private_ip: "10.0.0.12".to_owned(),
            roles: vec![Role::FakeRails],
            ..Host::default()
        });
        let plan = plan_nginx(&config, ProvisionMode::Update);
        let error = control_tls_bindings(&config, &plan).expect_err("missing leaf");
        assert!(error.contains("fake-rails-client.key"), "{error}");
        assert!(error.contains("pgctl pki issue"), "{error}");
    }

    #[test]
    fn a_colocated_fake_rails_host_gets_no_control_vhost_or_binding() {
        let mut config = PgctlConfig::new(Environment::Development);
        config.services.edges.enabled = false;
        config.services.fake_rails.enabled = true;
        config.services.fake_rails.allow_in_production = true;
        config.hosts.push(Host {
            name: "app-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            private_ip: "10.0.0.11".to_owned(),
            roles: vec![Role::Core, Role::FakeRails],
            ..Host::default()
        });
        let plan = plan_nginx(&config, ProvisionMode::Update);
        assert!(!plan
            .sites
            .iter()
            .any(|site| site.site == NginxSiteKind::FakeRailsControl));
        assert!(control_tls_bindings(&config, &plan)
            .expect("bindings")
            .is_empty());
    }

    #[test]
    fn execute_with_a_disabled_mandatory_service_fails_before_any_connection() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        let mut config = PgctlConfig::new(Environment::Development);
        config.services.edges.enabled = false;
        config.services.fake_rails.enabled = false;
        std::fs::write(&path, toml::to_string_pretty(&config).expect("toml")).expect("write");

        let c = cli(&["pgctl", "provision", "apply", "--target", "nginx"]);
        let report = run(&c, Some(path), "update", true, None, &exec_args());
        assert_eq!(report.exit, crate::commands::EXIT_FAILURE);
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("blocking findings")));
        assert!(report
            .stderr
            .iter()
            .any(|line| line.contains("FAKE_RAILS_MANDATORY")));
    }
}
