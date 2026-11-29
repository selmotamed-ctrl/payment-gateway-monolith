//! `pgctl local status|smoke` — loopback listener probe for the local stack (D6-T03).
//!
//! `local up` needs the per-service environment (the planner renders units but not `config.env`
//! yet) and a process supervisor for TS/Rust coexistence; that is a separate subsystem, so this
//! build refuses it with a precise reason instead of pretending to start a stack. `status` and
//! `smoke` are real: they read the document, plan the services, and connect to every listener
//! that is placed on a loopback address. `smoke` fails when one listener is down; `status` only
//! reports, so it is safe to run at any time.

#![forbid(unsafe_code)]

use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::Duration;

use pg_deploy_config::load_toml_file;
use pg_deploy_plan::plan;

use crate::cli::{Cli, LocalCommand};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION};
use crate::redact;

/// Probe result of one listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    /// Planned service name.
    pub service: String,
    /// Host address used for the connection.
    pub address: String,
    /// Listener port.
    pub port: u16,
    /// `Ok(())` when a TCP connection was accepted.
    pub result: Result<(), String>,
}

/// True when a planned host address is the local machine.
#[must_use]
pub fn is_loopback(address: &str) -> bool {
    let address = address.strip_prefix("local://").unwrap_or(address);
    matches!(address, "127.0.0.1" | "localhost" | "::1" | "[::1]" | "")
        || address.starts_with("127.")
}

/// Connect to one listener with a bounded timeout.
pub fn probe_listener(address: &str, port: u16, timeout: Duration) -> Result<(), String> {
    let address = address.strip_prefix("local://").unwrap_or(address);
    let address = if address.is_empty() || address == "localhost" {
        "127.0.0.1"
    } else {
        address.trim_start_matches('[').trim_end_matches(']')
    };
    let socket = match address.parse::<IpAddr>() {
        Ok(ip) => SocketAddr::new(ip, port),
        Err(_) => {
            let mut resolved = (address, port)
                .to_socket_addrs()
                .map_err(|error| format!("{address}:{port}: {error}"))?;
            resolved
                .next()
                .ok_or_else(|| format!("{address}:{port} did not resolve"))?
        }
    };
    TcpStream::connect_timeout(&socket, timeout)
        .map(|_| ())
        .map_err(|error| format!("{socket}: {error}"))
}

/// Probe every loopback service of a planned document.
pub fn probe_plan(config: &pg_deploy_config::PgctlConfig, timeout: Duration) -> Vec<Probe> {
    let desired = plan(config);
    let mut probes = Vec::new();
    for service in &desired.services {
        let Some(host) = desired.host(&service.host) else {
            continue;
        };
        if !is_loopback(&host.address) {
            continue;
        }
        probes.push(Probe {
            service: service.name.clone(),
            address: host.address.clone(),
            port: service.port,
            result: probe_listener(&host.address, service.port, timeout),
        });
    }
    probes.sort_by(|left, right| left.service.cmp(&right.service));
    probes
}

/// `pgctl local …`.
#[must_use]
pub fn run(cli: &Cli, command: &LocalCommand) -> Report {
    match command {
        LocalCommand::Up { profile } => {
            let profile = profile.as_deref().unwrap_or("core");
            Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![
                    format!(
                        "pgctl local up --profile {profile} is not implemented in this build: the planner does not render per-service config.env yet and a supervisor for TS/Rust coexistence is missing"
                    ),
                    "use `pgctl local smoke --file pgctl.toml` against a stack started by scripts/codespaces-start.sh, or `pgctl deploy` for a real host"
                        .to_owned(),
                ],
            }
        }
        LocalCommand::Smoke { file, timeout_ms } => run_probe(cli, file, *timeout_ms, true),
        LocalCommand::Status { file, timeout_ms } => run_probe(cli, file, *timeout_ms, false),
    }
}

fn run_probe(cli: &Cli, file: &Option<PathBuf>, timeout_ms: u64, fail_on_down: bool) -> Report {
    let Some(path) = file.clone().or_else(|| cli.config.clone()) else {
        return Report::usage("local smoke requires --file <pgctl.toml> (or the global --config)");
    };
    let config = match load_toml_file(&path) {
        Ok(config) => config,
        Err(error) => return Report::failure(redact::redact_line(&error.to_string())),
    };
    let timeout = Duration::from_millis(timeout_ms.max(1));
    let probes = probe_plan(&config, timeout);
    if probes.is_empty() {
        return Report::failure(format!(
            "{} plans no service on a loopback address; nothing to probe",
            path.display()
        ));
    }
    let down: Vec<&Probe> = probes
        .iter()
        .filter(|probe| probe.result.is_err())
        .collect();
    if cli.json {
        let entries: Vec<serde_json::Value> = probes
            .iter()
            .map(|probe| {
                serde_json::json!({
                    "service": probe.service,
                    "address": probe.address,
                    "port": probe.port,
                    "up": probe.result.is_ok(),
                    "error": probe.result.as_ref().err(),
                })
            })
            .collect();
        let mut stdout = vec![serde_json::to_string_pretty(&serde_json::json!({
            "file": path.display().to_string(),
            "services": entries,
            "down": down.len(),
        }))
        .unwrap_or_else(|_| "{}".to_owned())];
        if fail_on_down && !down.is_empty() {
            stdout.push(format!("{} listener(s) are down", down.len()));
        }
        return Report {
            exit: if fail_on_down && !down.is_empty() {
                EXIT_FAILURE
            } else {
                EXIT_OK
            },
            stdout,
            stderr: Vec::new(),
        };
    }
    let mut lines = vec![format!(
        "{}: {} loopback listener(s), {} down",
        path.display(),
        probes.len(),
        down.len()
    )];
    for probe in &probes {
        match &probe.result {
            Ok(()) => lines.push(format!(
                "  UP   {:<28} {}:{}",
                probe.service, probe.address, probe.port
            )),
            Err(error) => lines.push(format!(
                "  DOWN {:<28} {}:{} ({error})",
                probe.service, probe.address, probe.port
            )),
        }
    }
    if fail_on_down && !down.is_empty() {
        return Report {
            exit: EXIT_FAILURE,
            stdout: lines,
            stderr: vec![format!("{} listener(s) are down", down.len())],
        };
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
    use pg_deploy_config::{Environment, Host, PgctlConfig, Role};
    use std::net::TcpListener;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn host(name: &str, role: Role, address: &str, port: Option<u16>) -> Host {
        Host {
            name: name.to_owned(),
            address: address.to_owned(),
            roles: vec![role],
            private_ip: address.to_owned(),
            service_port: port,
            ..Host::default()
        }
    }

    #[test]
    fn a_listening_port_passes_and_a_closed_one_fails() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        assert!(probe_listener("127.0.0.1", port, Duration::from_millis(500)).is_ok());
        assert!(probe_listener("local://127.0.0.1", port, Duration::from_millis(500)).is_ok());
        drop(listener);
        assert!(probe_listener("127.0.0.1", port, Duration::from_millis(200)).is_err());
    }

    #[test]
    fn only_loopback_services_are_probed() {
        let mut config = PgctlConfig::new(Environment::Development);
        config
            .hosts
            .push(host("core-1", Role::Core, "127.0.0.1", Some(4000)));
        config
            .hosts
            .push(host("admin-1", Role::Admin, "10.0.0.30", Some(4101)));
        let probes = probe_plan(&config, Duration::from_millis(200));
        assert!(probes.iter().any(|probe| probe.service == "pg-core-back"));
        assert!(!probes.iter().any(|probe| probe.service == "pg-admin-back"));
    }

    #[test]
    fn smoke_fails_when_a_listener_is_down_and_status_does_not() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        // Find a free port, then close it so the probe is deterministic.
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        drop(listener);
        let text = format!(
            r#"
version = 1
[deployment]
environment = "development"
[[hosts]]
name = "core-1"
address = "127.0.0.1"
private_ip = "127.0.0.1"
roles = ["core"]
service_port = {port}
[services.core]
port = {port}
"#
        );
        std::fs::write(&path, text).expect("write");
        let file = path.display().to_string();

        let smoke = crate::commands::execute(&cli(&[
            "pgctl",
            "local",
            "smoke",
            "--file",
            &file,
            "--timeout-ms",
            "200",
        ]));
        assert_eq!(smoke.exit, EXIT_FAILURE);
        assert!(smoke.stdout.join("\n").contains("DOWN"));

        let status = crate::commands::execute(&cli(&[
            "pgctl",
            "local",
            "status",
            "--file",
            &file,
            "--timeout-ms",
            "200",
        ]));
        assert_eq!(status.exit, EXIT_OK);
        assert!(status.stdout.join("\n").contains("DOWN"));
    }

    #[test]
    fn local_up_reports_the_exact_blocker() {
        let report = crate::commands::execute(&cli(&["pgctl", "local", "up"]));
        assert_eq!(report.exit, EXIT_PRECONDITION);
        assert!(report.stderr.join("\n").contains("config.env"));
        assert!(report.stderr.join("\n").contains("supervisor"));
    }
}
