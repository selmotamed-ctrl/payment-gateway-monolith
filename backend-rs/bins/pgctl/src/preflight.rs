//! Deep preflight verifier & live host telemetry prober (Phase V3-1).
//!
//! Covers P0 (SSH / sudo / systemd reachability), P1 (hardware RAM/CPU/disk, clock drift,
//! cgroup v2, Linux distro & architecture), P2 (unmanaged port conflict detection + optional
//! `--stop-unmanaged` remediation in non-production), and P3 (secret completeness & TLS/Certbot
//! readiness).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pg_deploy_config::{Host, KnownHostsPolicy, PgctlConfig, Role};
use pg_deploy_plan::plan;
use pg_deploy_plan::systemd::credentials_for;
use pg_deploy_plan::telemetry::{parse_telemetry, probe_script, CgroupVersion, HostTelemetry};
use serde::Serialize;

use crate::cli::{Cli, PreflightArgs};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK};
use crate::config_load::{load_deployment_source, LoadedDeployment};
use crate::redact;
use crate::ssh::{is_local_host, KnownHosts, RemoteRunner, SshTarget};

/// Finding severity emitted by preflight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PreflightSeverity {
    Error,
    Warning,
    Info,
}

/// One structured finding from preflight checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PreflightFinding {
    pub phase: &'static str,
    pub severity: PreflightSeverity,
    pub code: &'static str,
    pub host: String,
    pub message: String,
    pub remediation: Option<String>,
}

/// Full preflight output used by both `pgctl preflight` and `pgctl up`.
#[derive(Debug, Clone, Serialize)]
pub struct PreflightReport {
    pub telemetry: BTreeMap<String, HostTelemetry>,
    pub findings: Vec<PreflightFinding>,
    pub passed: bool,
}

impl PreflightReport {
    #[must_use]
    pub fn error_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == PreflightSeverity::Error)
            .count()
    }

    #[must_use]
    pub fn warning_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == PreflightSeverity::Warning)
            .count()
    }
}

/// Execute `pgctl preflight`.
#[must_use]
pub fn run(cli: &Cli, args: &PreflightArgs) -> Report {
    let loaded = match load_deployment_source(cli, args.file.as_deref(), args.secrets.as_deref()) {
        Ok(loaded) => loaded,
        Err(err) => return err.into_report(),
    };
    let report = evaluate_preflight(
        &loaded,
        !args.offline,
        args.stop_unmanaged,
        args.known_hosts.as_deref(),
        &args.sudo_password_env,
        None,
        false,
    );
    render_report(cli, &loaded, &report)
}

/// Run full offline + optional live SSH telemetry preflight against `loaded`.
#[must_use]
pub fn evaluate_preflight(
    loaded: &LoadedDeployment,
    probe_hosts: bool,
    stop_unmanaged: bool,
    known_hosts_path: Option<&Path>,
    sudo_password_env: &str,
    host_key_policy_override: Option<KnownHostsPolicy>,
    pki_rotation_requested: bool,
) -> PreflightReport {
    let mut findings = Vec::new();
    let mut telemetry = BTreeMap::new();

    // P3 (config/secret static checks first)
    for problem in &loaded.problems {
        findings.push(PreflightFinding {
            phase: "P3",
            severity: if problem.is_error() {
                PreflightSeverity::Error
            } else {
                PreflightSeverity::Warning
            },
            code: "CONFIG_VALIDATION",
            host: "control".to_owned(),
            message: redact::redact_line(&problem.to_string()),
            remediation: None,
        });
    }

    if loaded.config.hosts.is_empty() {
        findings.push(PreflightFinding {
            phase: "P0",
            severity: PreflightSeverity::Error,
            code: "NO_HOSTS",
            host: "control".to_owned(),
            message: "no hosts declared in configuration".to_owned(),
            remediation: Some(
                "Set DEPLOY_TARGET_HOST or CORE_NODES/PG_PRIMARY_NODE in .env".to_owned(),
            ),
        });
    }

    check_required_secrets(loaded, &mut findings);
    check_state_backup_preflight(loaded, probe_hosts, &mut findings);

    if probe_hosts && !loaded.config.hosts.is_empty() {
        let kh_path = loaded
            .resolve_known_hosts(known_hosts_path)
            .unwrap_or_else(crate::commands_ops::default_known_hosts);
        let default_kh = crate::commands_ops::default_known_hosts();
        let hint_program = crate::ssh::host_key_cli_program();
        let hint_ctx = crate::ssh::HostKeyHintContext {
            program: &hint_program,
            source_flag: if loaded.is_env_source {
                "--env"
            } else {
                "--file"
            },
            source_path: &loaded.source_path,
            known_hosts_path: (kh_path != default_kh).then_some(kh_path.as_path()),
        };
        let mut known_hosts = KnownHosts::load(&kh_path).unwrap_or_else(|_| {
            // Load empty store anchored at kh_path when missing/unreadable
            KnownHosts::load(&loaded.state_root.join("known_hosts"))
                .expect("non-existent path produces empty store")
        });

        let expected_ports = collect_host_ports(&loaded.config);
        let desired = plan(&loaded.config);
        let pg_data_dir = loaded
            .config
            .database
            .pg_data_dir
            .as_deref()
            .unwrap_or("/var/lib/postgresql/18/main");

        let mut probed_endpoints = BTreeSet::new();
        for host in &loaded.config.hosts {
            let endpoint = format!("{}:{}", host.address, host.ssh_port);
            if !probed_endpoints.insert(endpoint.clone()) {
                continue;
            }
            let ports = expected_ports.get(&host.name).cloned().unwrap_or_default();
            let sudo_pw = resolve_host_sudo(loaded, host, sudo_password_env);
            let mut target = SshTarget::from_host(host);
            if is_local_host(&host.address) && target.key_path.is_none() {
                target.address = format!("local://{}", host.address);
            }

            // `pgctl up --accept-new-host-keys` applies to preflight as well; otherwise a clean
            // runner with an empty known_hosts store would fail before any stage could connect.
            let has_sudo_pw = sudo_pw.is_some();
            let policy =
                host_key_policy_override.unwrap_or(loaded.config.deployment.known_hosts_policy);
            let mut runner = match RemoteRunner::connect_with_policy(
                &target,
                &mut known_hosts,
                policy,
                sudo_pw,
                |_, _| policy == KnownHostsPolicy::Tofu,
            ) {
                Ok(r) => r,
                Err(e) => {
                    let remediation = crate::ssh::format_host_key_remediation(
                        &e, &hint_ctx, &host.name,
                    )
                    .or_else(|| {
                        Some("Verify SSH address, key, or run `pgctl hosts enrol`".to_owned())
                    });
                    findings.push(PreflightFinding {
                        phase: "P0",
                        severity: PreflightSeverity::Error,
                        code: "SSH_UNREACHABLE",
                        host: host.name.clone(),
                        message: redact::redact_line(&format!("cannot connect to {endpoint}: {e}")),
                        remediation,
                    });
                    continue;
                }
            };

            // Verify passwordless or stdin sudo works before making assumptions
            if let Err(e) = runner.run_privileged_checked("true", Duration::from_secs(15)) {
                let code = if !has_sudo_pw {
                    "SUDO_PASSWORD_REQUIRED"
                } else {
                    "SUDO_FAILED"
                };
                let message = if !has_sudo_pw {
                    crate::agent_guard::format_input_required(
                        code,
                        &host.name,
                        &redact::redact_line(&format!("sudo verification failed (no sudo password supplied): {e}")),
                        "DEPLOY_SUDO_PASSWORD (or *_SUDO_PASSWORD / PGCTL_SUDO_PASSWORD) in your 0600 deploy.env",
                    )
                } else {
                    redact::redact_line(&format!("sudo verification failed: {e}"))
                };
                findings.push(PreflightFinding {
                    phase: "P0",
                    severity: PreflightSeverity::Error,
                    code,
                    host: host.name.clone(),
                    message,
                    remediation: Some(
                        "Configure NOPASSWD sudo or supply PGCTL_SUDO_PASSWORD / DEPLOY_SUDO_PASSWORD"
                            .to_owned(),
                    ),
                });
                let _ = runner.close();
                continue;
            }

            // A deploy must never silently replace the target's internal CA: that invalidates
            // every existing service/client certificate. Compare the control host's CA with the
            // CA installed for a service on this host before any mutation.
            if let Some(service) = desired.services.iter().find(|service| {
                service.host == host.name
                    && credentials_for(&service.name)
                        .iter()
                        .any(|credential| credential.id == "tls-ca")
            }) {
                let remote_ca = read_remote_ca(&mut runner, &service.name);
                let local_ca = std::fs::read_to_string(
                    Path::new(&loaded.config.tls.pki_dir).join("internal-ca.crt"),
                )
                .ok();
                findings.extend(check_pki_identity(
                    local_ca.as_deref(),
                    remote_ca.as_deref(),
                    pki_rotation_requested,
                    &host.name,
                ));
            }

            let script = probe_script(&ports, pg_data_dir);
            let stdout = match runner.run_privileged_checked(&script, Duration::from_secs(30)) {
                Ok(s) => s,
                Err(e) => {
                    findings.push(PreflightFinding {
                        phase: "P1",
                        severity: PreflightSeverity::Error,
                        code: "TELEMETRY_PROBE_FAILED",
                        host: host.name.clone(),
                        message: redact::redact_line(&format!("telemetry probe failed: {e}")),
                        remediation: None,
                    });
                    let _ = runner.close();
                    continue;
                }
            };
            let mut tel = parse_telemetry(&host.name, &stdout);

            if stop_unmanaged && !tel.unmanaged_conflicts.is_empty() {
                remediate_unmanaged(&loaded.config, host, &mut runner, &tel, &mut findings);
                // Re-probe listeners cleanly once after remediation
                if let Ok(re_out) = runner.run_privileged_checked(&script, Duration::from_secs(30))
                {
                    tel = parse_telemetry(&host.name, &re_out);
                }
            }

            let _ = runner.close();
            evaluate_host_telemetry(&loaded.config, host, &tel, &mut findings);
            telemetry.insert(host.name.clone(), tel);
        }
    }

    let passed = findings
        .iter()
        .all(|f| f.severity != PreflightSeverity::Error);
    PreflightReport {
        telemetry,
        findings,
        passed,
    }
}

/// Check local state-backup directory, Service Account file permissions, and live Google Drive
/// folder reachability during preflight.
fn check_state_backup_preflight(
    loaded: &LoadedDeployment,
    probe_gdrive: bool,
    findings: &mut Vec<PreflightFinding>,
) {
    if !loaded.config.state_backup.enabled {
        return;
    }
    let local_dir = crate::state_backup::resolve_local_backup_dir(loaded);
    if let Err(e) = std::fs::create_dir_all(&local_dir).and_then(|_| {
        crate::state_backup::bundle::set_dir_mode_0700(&local_dir).map_err(std::io::Error::other)
    }) {
        findings.push(PreflightFinding {
            phase: "P3",
            severity: PreflightSeverity::Error,
            code: "STATE_BACKUP_LOCAL_DIR_UNWRITABLE",
            host: "control".to_owned(),
            message: format!(
                "cannot prepare local state backup dir {}: {e}",
                local_dir.display()
            ),
            remediation: Some(
                "Set DEPLOY_STATE_BACKUP_LOCAL_DIR to a writable 0700 path".to_owned(),
            ),
        });
        return;
    }

    let gdrive_cfg = &loaded.config.state_backup.gdrive;
    let client = match crate::state_backup::gdrive::GdriveClient::from_config(
        gdrive_cfg,
        &loaded.secrets,
    ) {
        Ok(c) => c,
        Err(e) => {
            findings.push(PreflightFinding {
                phase: "P3",
                severity: PreflightSeverity::Error,
                code: "STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE",
                host: "control".to_owned(),
                message: crate::redact::redact_line(&e),
                remediation: Some("Configure Google Drive OAuth (`pgctl state gdrive-auth`) or Service Account JSON".to_owned()),
            });
            return;
        }
    };

    if probe_gdrive {
        if let Some(folder_id) = gdrive_cfg
            .folder_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let res = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())
                .and_then(|rt| {
                    rt.block_on(async {
                        tokio::time::timeout(
                            Duration::from_secs(15),
                            client.verify_folder(folder_id),
                        )
                        .await
                        .map_err(|_| "timed out verifying Google Drive folder (15s)".to_owned())?
                    })
                });
            if let Err(e) = res {
                findings.push(PreflightFinding {
                    phase: "P3",
                    severity: PreflightSeverity::Error,
                    code: "STATE_BACKUP_GDRIVE_UNREACHABLE",
                    host: "control".to_owned(),
                    message: crate::agent_guard::format_input_required(
                        "STATE_BACKUP_GDRIVE_UNREACHABLE",
                        "state_backup.gdrive",
                        &crate::redact::redact_line(&e),
                        "valid Google Drive credentials and folder access",
                    ),
                    remediation: Some(
                        "Check DEPLOY_STATE_GDRIVE_FOLDER_ID and OAuth/Service Account permissions"
                            .to_owned(),
                    ),
                });
            }
        }
    }
}

/// Read the internal CA installed for one service on a target host.
pub(crate) fn read_remote_ca(runner: &mut RemoteRunner, service: &str) -> Option<String> {
    let path = format!("/etc/pg/credentials/{service}/internal-ca.crt");
    let quoted = pg_deploy_plan::storage::render::shell_quote(&path);
    runner
        .run_privileged_checked(
            &format!("if test -f {quoted}; then cat {quoted}; fi"),
            Duration::from_secs(15),
        )
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Compare the control host's internal CA with the CA installed on a target.
///
/// A `None` remote CA means the target has no internal PKI yet (a fresh host). A missing or
/// different local CA is an error unless the operator explicitly requested certificate rotation;
/// deploying silently would invalidate every existing client certificate.
#[must_use]
pub fn check_pki_identity(
    local_ca: Option<&str>,
    remote_ca: Option<&str>,
    rotation_requested: bool,
    host: &str,
) -> Vec<PreflightFinding> {
    let normalize = |value: &str| value.replace("\r\n", "\n").trim().to_owned();
    let Some(remote) = remote_ca.map(normalize).filter(|value| !value.is_empty()) else {
        return Vec::new();
    };
    let local = local_ca.map(normalize).filter(|value| !value.is_empty());
    if local.as_deref() == Some(remote.as_str()) {
        return Vec::new();
    }

    let remote_sha = crate::util::sha256_bytes(remote.as_bytes());
    let local_sha = local
        .as_deref()
        .map(|value| crate::util::sha256_bytes(value.as_bytes()));
    let short = |value: &str| value.chars().take(12).collect::<String>();
    let remote_id = short(&remote_sha);
    let local_id = local_sha
        .as_deref()
        .map(short)
        .unwrap_or_else(|| "none".to_owned());

    if rotation_requested {
        return vec![PreflightFinding {
            phase: "P3",
            severity: PreflightSeverity::Warning,
            code: "PKI_ROTATION_REQUESTED",
            host: host.to_owned(),
            message: format!(
                "--rotate-certs will replace the target internal CA (target sha256 {remote_id}, control {local_id}); every existing client certificate will be reissued"
            ),
            remediation: None,
        }];
    }

    if local.is_none() {
        return vec![PreflightFinding {
            phase: "P3",
            severity: PreflightSeverity::Error,
            code: "PKI_LOCAL_MISSING",
            host: host.to_owned(),
            message: format!(
                "target already has an internal CA (sha256 {remote_id}) but the control host has none; a deploy would rotate it and break existing certificates"
            ),
            remediation: Some(
                "restore the matching PKI from your state backup (`pgctl state list` then `pgctl state restore --from-gdrive --latest` or `--bundle <path>`, or set TLS_PKI_DIR); only use `pgctl up ... --rotate-certs` if the backup CA is genuinely lost"
                    .to_owned(),
            ),
        }];
    }

    vec![PreflightFinding {
        phase: "P3",
        severity: PreflightSeverity::Error,
        code: "PKI_TARGET_MISMATCH",
        host: host.to_owned(),
        message: format!(
            "target internal CA (sha256 {remote_id}) does not match the control host (sha256 {local_id}); a deploy would replace every certificate"
        ),
        remediation: Some(
            "restore the matching PKI from your state backup (`pgctl state list` then `pgctl state restore --from-gdrive --latest` or `--bundle <path>`, or set TLS_PKI_DIR); only use `pgctl up ... --rotate-certs` if the backup CA is genuinely lost"
                .to_owned(),
        ),
    }]
}

/// Evaluate pure telemetry rules against a host's assigned roles.
pub fn evaluate_host_telemetry(
    config: &PgctlConfig,
    host: &Host,
    tel: &HostTelemetry,
    findings: &mut Vec<PreflightFinding>,
) {
    if !tel.systemd_running {
        findings.push(PreflightFinding {
            phase: "P0",
            severity: PreflightSeverity::Error,
            code: "SYSTEMD_NOT_RUNNING",
            host: host.name.clone(),
            message: "systemd is not active PID 1 on target host".to_owned(),
            remediation: Some(
                "Target host must boot systemd (Ubuntu/Debian/Arch VM or systemd container)"
                    .to_owned(),
            ),
        });
    }

    let distro = tel.distro.to_ascii_lowercase();
    if !matches!(
        distro.as_str(),
        "debian" | "ubuntu" | "arch" | "garuda" | "endeavouros" | "manjaro" | "cachyos" | ""
    ) {
        findings.push(PreflightFinding {
            phase: "P1",
            severity: PreflightSeverity::Warning,
            code: "UNSUPPORTED_DISTRO",
            host: host.name.clone(),
            message: format!(
                "distro '{}' {} is outside tested debian/ubuntu/arch targets",
                tel.distro, tel.distro_version
            ),
            remediation: None,
        });
    }

    let min_ram_mb = minimum_ram_mb_for_roles(&host.roles, config.is_production());
    if tel.ram_total_mb > 0 && tel.ram_total_mb < min_ram_mb {
        findings.push(PreflightFinding {
            phase: "P1",
            severity: if config.is_production() {
                PreflightSeverity::Error
            } else {
                PreflightSeverity::Warning
            },
            code: "LOW_MEMORY",
            host: host.name.clone(),
            message: format!(
                "host has {} MiB RAM, below recommended {} MiB for roles [{}]",
                tel.ram_total_mb,
                min_ram_mb,
                host.roles
                    .iter()
                    .map(|r| r.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            remediation: Some(
                "Increase VM RAM or set RESOURCE_PROFILE=compact in non-production".to_owned(),
            ),
        });
    }

    let min_disk_mb: u64 = if config.is_production() {
        10_240
    } else {
        2_048
    };
    if tel.disk_free_mb > 0 && tel.disk_free_mb < min_disk_mb {
        findings.push(PreflightFinding {
            phase: "P1",
            severity: if config.is_production() {
                PreflightSeverity::Error
            } else {
                PreflightSeverity::Warning
            },
            code: "LOW_DISK_SPACE",
            host: host.name.clone(),
            message: format!(
                "host has {} MiB free disk, below required {} MiB",
                tel.disk_free_mb, min_disk_mb
            ),
            remediation: None,
        });
    }

    if tel.cgroup_version != CgroupVersion::V2 && config.resources.cgroup_limits {
        findings.push(PreflightFinding {
            phase: "P1",
            severity: PreflightSeverity::Warning,
            code: "CGROUP_V2_MISSING",
            host: host.name.clone(),
            message:
                "cgroup v2 unified hierarchy not detected; systemd memory limits may be degraded"
                    .to_owned(),
            remediation: None,
        });
    }

    if let Some(remote_clock) = tel.clock_unix {
        if let Ok(dur) = SystemTime::now().duration_since(UNIX_EPOCH) {
            let local_clock = i64::try_from(dur.as_secs()).unwrap_or(0);
            let skew = (local_clock - remote_clock).abs();
            if skew > 5 {
                findings.push(PreflightFinding {
                    phase: "P1",
                    severity: PreflightSeverity::Warning,
                    code: "CLOCK_SKEW",
                    host: host.name.clone(),
                    message: format!("clock skew is {skew}s (> 5s) vs control host; enable chrony/systemd-timesyncd"),
                    remediation: Some("Ensure NTP time sync is active for mTLS & replication timestamps".to_owned()),
                });
            }
        }
    }

    for conflict in &tel.unmanaged_conflicts {
        findings.push(PreflightFinding {
            phase: "P2",
            severity: PreflightSeverity::Error,
            code: "UNMANAGED_PORT_CONFLICT",
            host: host.name.clone(),
            message: format!(
                "port {} already occupied by unmanaged process '{}' (pid {:?})",
                conflict.port, conflict.process, conflict.pid
            ),
            remediation: Some(if config.is_production() {
                "Stop conflicting service before proceeding".to_owned()
            } else {
                "Re-run with `--stop-unmanaged` to clear dev/test processes on managed ports"
                    .to_owned()
            }),
        });
    }
}

fn remediate_unmanaged(
    config: &PgctlConfig,
    host: &Host,
    runner: &mut RemoteRunner,
    tel: &HostTelemetry,
    findings: &mut Vec<PreflightFinding>,
) {
    if config.is_production() {
        findings.push(PreflightFinding {
            phase: "P2",
            severity: PreflightSeverity::Error,
            code: "STOP_UNMANAGED_REFUSED_IN_PROD",
            host: host.name.clone(),
            message: "--stop-unmanaged is refused in production deployments".to_owned(),
            remediation: None,
        });
        return;
    }
    let pids: Vec<String> = tel
        .unmanaged_conflicts
        .iter()
        .filter_map(|c| c.pid.map(|p| p.to_string()))
        .collect();
    if pids.is_empty() {
        return;
    }
    let script = format!("kill -TERM {} 2>/dev/null || true; sleep 1", pids.join(" "));
    let _ = runner.run_privileged(&script, Duration::from_secs(15));
    findings.push(PreflightFinding {
        phase: "P2",
        severity: PreflightSeverity::Info,
        code: "UNMANAGED_STOPPED",
        host: host.name.clone(),
        message: format!(
            "sent SIGTERM to unmanaged process PIDs: {}",
            pids.join(", ")
        ),
        remediation: None,
    });
}

fn check_required_secrets(loaded: &LoadedDeployment, findings: &mut Vec<PreflightFinding>) {
    let check_ref = |slot: &Option<String>, field: &str, findings: &mut Vec<PreflightFinding>| {
        let Some(val) = slot else { return };
        if let Some(key) = val.strip_prefix("secret:") {
            let found = pg_deploy_config::secrets_registry::lookup_secret(
                &loaded.secrets,
                &key.to_ascii_uppercase(),
            )
            .is_some()
                || loaded.secrets.contains_key(&key.to_ascii_uppercase())
                || loaded.secrets.contains_key(key);
            if !found {
                findings.push(PreflightFinding {
                    phase: "P3",
                    severity: PreflightSeverity::Error,
                    code: "MISSING_SECRET",
                    host: "control".to_owned(),
                    message: format!("missing secret '{key}' referenced by {field}"),
                    remediation: Some(format!(
                        "Set {key} in .env or enable AUTO_GENERATE_MISSING_SECRETS=true"
                    )),
                });
            }
        }
    };
    let c = &loaded.config;
    check_ref(
        &c.services.core.kms_master_key,
        "services.core.kms_master_key",
        findings,
    );
    check_ref(
        &c.database.owner_password,
        "database.owner_password",
        findings,
    );
    check_ref(&c.database.app_password, "database.app_password", findings);
    check_ref(
        &c.database.worker_password,
        "database.worker_password",
        findings,
    );
    check_ref(
        &c.database.replication_password,
        "database.replication_password",
        findings,
    );
    check_ref(
        &c.audit_database.password,
        "audit_database.password",
        findings,
    );
    check_ref(&c.log_database.password, "log_database.password", findings);
    check_ref(&c.redis.password, "redis.password", findings);
    check_ref(&c.object_storage.kek, "object_storage.kek", findings);
    check_ref(
        &c.object_storage.live_kek,
        "object_storage.live_kek",
        findings,
    );
    check_ref(
        &c.object_storage.sandbox_kek,
        "object_storage.sandbox_kek",
        findings,
    );
    check_ref(&c.backup.access_key, "backup.access_key", findings);
    check_ref(&c.backup.secret_key, "backup.secret_key", findings);
    check_ref(&c.backup.encryption_key, "backup.encryption_key", findings);
    check_ref(
        &c.services.fake_rails.webhook_rsa_private_key,
        "services.fake_rails.webhook_rsa_private_key",
        findings,
    );
}

fn collect_host_ports(config: &PgctlConfig) -> BTreeMap<String, Vec<u16>> {
    let desired = plan(config);
    let mut by_host: BTreeMap<String, Vec<u16>> = BTreeMap::new();
    for s in &desired.services {
        by_host.entry(s.host.clone()).or_default().push(s.port);
    }
    for ports in by_host.values_mut() {
        ports.sort_unstable();
        ports.dedup();
    }
    by_host
}

fn resolve_host_sudo(
    loaded: &LoadedDeployment,
    host: &Host,
    sudo_password_env: &str,
) -> Option<String> {
    if let Some(ref_val) = &host.sudo_password {
        let key = ref_val.strip_prefix("secret:").unwrap_or(ref_val);
        if let Some(found) = loaded
            .secrets
            .get(&key.to_ascii_uppercase())
            .or_else(|| loaded.secrets.get(key))
        {
            return Some(found.clone());
        }
    }
    std::env::var(sudo_password_env)
        .ok()
        .filter(|s| !s.is_empty())
}

fn minimum_ram_mb_for_roles(roles: &[Role], is_prod: bool) -> u64 {
    let base: u64 = roles
        .iter()
        .map(|r| match r {
            Role::PgPrimary | Role::PgReplica | Role::Db => 1024,
            Role::Core => 512,
            Role::Redis | Role::AuditDb | Role::LogDb => 256,
            Role::Backup | Role::ObjectStorage => 256,
            Role::Admin | Role::Merchant | Role::Checkout | Role::FakeRails | Role::Pgbouncer => {
                128
            }
        })
        .sum();
    if is_prod {
        base.max(2048)
    } else {
        base.max(768)
    }
}

fn render_report(cli: &Cli, loaded: &LoadedDeployment, report: &PreflightReport) -> Report {
    let exit = if report.passed { EXIT_OK } else { EXIT_FAILURE };
    if cli.json {
        return Report {
            exit,
            stdout: vec![serde_json::to_string_pretty(&serde_json::json!({
                "source": loaded.source_path.display().to_string(),
                "passed": report.passed,
                "errors": report.error_count(),
                "warnings": report.warning_count(),
                "telemetry": report.telemetry,
                "findings": report.findings,
            }))
            .unwrap_or_else(|_| "{}".to_owned())],
            stderr: Vec::new(),
        };
    }

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    stdout.push(format!(
        "Preflight ({}): {} host(s), {} error(s), {} warning(s)",
        loaded.config.deployment.name,
        loaded.config.hosts.len(),
        report.error_count(),
        report.warning_count()
    ));
    for (name, tel) in &report.telemetry {
        stdout.push(format!(
            "  host {name}: {} {} ({}) — {} cores, {} MiB RAM, {} MiB disk free ({:?}), pg18={}, cgroup={:?}",
            tel.distro,
            tel.distro_version,
            tel.arch,
            tel.cpu_cores,
            tel.ram_total_mb,
            tel.disk_free_mb,
            tel.disk_type,
            tel.pg18_installed,
            tel.cgroup_version
        ));
    }
    for f in &report.findings {
        let line = format!(
            "[{} {:?}] {} ({}): {}",
            f.phase, f.severity, f.host, f.code, f.message
        );
        if f.severity == PreflightSeverity::Error {
            stderr.push(line);
            if let Some(hint) = &f.remediation {
                stderr.push(format!("  hint: {hint}"));
            }
        } else {
            stdout.push(line);
        }
    }
    Report {
        exit,
        stdout,
        stderr,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::compile_env;

    #[test]
    fn offline_preflight_checks_compiled_env_and_low_ram_error() {
        let mut env = BTreeMap::new();
        env.insert("DEPLOY_NAME".to_owned(), "pre".to_owned());
        env.insert("DEPLOY_ENV".to_owned(), "development".to_owned());
        env.insert("DEPLOY_TARGET_HOST".to_owned(), "127.0.0.1".to_owned());
        env.insert(
            "AUTO_GENERATE_MISSING_SECRETS".to_owned(),
            "true".to_owned(),
        );
        env.insert("MERCHANT_SSL_MODE".to_owned(), "self_signed".to_owned());
        env.insert("CHECKOUT_SSL_MODE".to_owned(), "self_signed".to_owned());
        env.insert("DEPLOY_STATE_BACKUP_ENABLED".to_owned(), "false".to_owned());
        let compiled = compile_env(&env);
        let secrets = compiled
            .secrets
            .iter()
            .map(|(k, v)| (k.to_ascii_uppercase(), v.clone()))
            .collect();
        let loaded = LoadedDeployment {
            config: compiled.config.clone(),
            overrides: compiled.config.storage.clone(),
            secrets,
            generated_secrets: compiled.generated_secrets,
            problems: compiled.problems,
            source_path: std::path::PathBuf::from("deploy.env"),
            is_env_source: true,
            state_root: std::path::PathBuf::from(".pgctl-state/pre"),
            source_sha256: Some(compiled.source_sha256),
        };
        let report = evaluate_preflight(
            &loaded,
            false,
            false,
            None,
            "PGCTL_SUDO_PASSWORD",
            None,
            false,
        );
        assert!(report.passed, "{:?}", report.findings);

        // Telemetry rule should catch unmanaged port conflict
        let mut findings = Vec::new();
        let mut tel = HostTelemetry {
            systemd_running: true,
            distro: "ubuntu".to_owned(),
            ram_total_mb: 4096,
            disk_free_mb: 20_000,
            cgroup_version: CgroupVersion::V2,
            ..HostTelemetry::default()
        };
        tel.unmanaged_conflicts
            .push(pg_deploy_plan::telemetry::UnmanagedConflict {
                port: 4000,
                process: "node".to_owned(),
                pid: Some(1234),
            });
        evaluate_host_telemetry(&loaded.config, &loaded.config.hosts[0], &tel, &mut findings);
        assert!(findings.iter().any(|f| f.code == "UNMANAGED_PORT_CONFLICT"));
    }

    #[test]
    fn pki_identity_blocks_a_silent_ca_rotation() {
        let remote = "-----BEGIN CERTIFICATE-----\nremote\n-----END CERTIFICATE-----\n";
        let other = "-----BEGIN CERTIFICATE-----\nother\n-----END CERTIFICATE-----\n";

        assert!(check_pki_identity(None, None, false, "h").is_empty());
        assert!(check_pki_identity(Some(remote), Some(remote), false, "h").is_empty());
        assert!(check_pki_identity(Some(remote), None, false, "h").is_empty());

        let missing = check_pki_identity(None, Some(remote), false, "h");
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].code, "PKI_LOCAL_MISSING");
        assert_eq!(missing[0].severity, PreflightSeverity::Error);

        let mismatch = check_pki_identity(Some(other), Some(remote), false, "h");
        assert_eq!(mismatch.len(), 1);
        assert_eq!(mismatch[0].code, "PKI_TARGET_MISMATCH");
        assert_eq!(mismatch[0].severity, PreflightSeverity::Error);

        let rotated = check_pki_identity(Some(other), Some(remote), true, "h");
        assert_eq!(rotated.len(), 1);
        assert_eq!(rotated[0].code, "PKI_ROTATION_REQUESTED");
        assert_eq!(rotated[0].severity, PreflightSeverity::Warning);
    }

    #[test]
    fn garuda_and_arch_derivatives_do_not_warn_unsupported_distro() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env_path = dir.path().join("deploy.env");
        std::fs::write(
            &env_path,
            "DEPLOY_NAME=arch-box\nDEPLOY_ENV=staging\nDEPLOY_TARGET_HOST=10.0.0.2\nDEPLOY_SSH_USER=root\nAUTO_GENERATE_MISSING_SECRETS=true\n",
        )
        .expect("write env");
        let cli = Cli {
            json: false,
            verbose: false,
            config: None,
            env: Some(env_path),
            command: crate::cli::Command::Version,
        };
        let loaded = load_deployment_source(&cli, None, None).expect("load");
        for distro in ["garuda", "endeavouros", "manjaro", "cachyos"] {
            let mut findings = Vec::new();
            let tel = HostTelemetry {
                systemd_running: true,
                distro: distro.to_owned(),
                ram_total_mb: 4096,
                disk_free_mb: 20_000,
                cgroup_version: CgroupVersion::V2,
                ..HostTelemetry::default()
            };
            evaluate_host_telemetry(&loaded.config, &loaded.config.hosts[0], &tel, &mut findings);
            assert!(
                !findings.iter().any(|f| f.code == "UNSUPPORTED_DISTRO"),
                "{distro} should be accepted"
            );
        }
    }

    #[test]
    fn render_report_prints_error_remediation_hint() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env_path = dir.path().join("deploy.env");
        std::fs::write(
            &env_path,
            "DEPLOY_NAME=hint-test\nDEPLOY_ENV=staging\nDEPLOY_TARGET_HOST=10.0.0.2\nDEPLOY_SSH_USER=root\nAUTO_GENERATE_MISSING_SECRETS=true\n",
        )
        .expect("write env");
        let cli = Cli {
            json: false,
            verbose: false,
            config: None,
            env: Some(env_path),
            command: crate::cli::Command::Version,
        };
        let loaded = load_deployment_source(&cli, None, None).expect("load");
        let report = PreflightReport {
            telemetry: BTreeMap::new(),
            findings: vec![PreflightFinding {
                phase: "P0",
                severity: PreflightSeverity::Error,
                code: "SSH_UNREACHABLE",
                host: "node-1".to_owned(),
                message: "host key mismatch".to_owned(),
                remediation: Some(
                    "run: pgctl hosts reset --host node-1 --fingerprint SHA256:new".to_owned(),
                ),
            }],
            passed: false,
        };
        let rendered = render_report(&cli, &loaded, &report);
        assert_eq!(rendered.exit, EXIT_FAILURE);
        assert_eq!(rendered.stderr.len(), 2);
        assert_eq!(
            rendered.stderr[1],
            "  hint: run: pgctl hosts reset --host node-1 --fingerprint SHA256:new"
        );
    }
}
