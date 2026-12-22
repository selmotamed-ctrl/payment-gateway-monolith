//! Cross-host health, mTLS, TLS, storage, and metrics verification (`pgctl verify`, V3-7).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use pg_deploy_config::{KnownHostsPolicy, PgctlConfig, Role};
use pg_deploy_plan::{verification_checks, CheckKind, Plan, VerificationCheck};
use serde::Serialize;

use crate::cli::{Cli, VerifyArgs};
use crate::commands::{EXIT_FAILURE, EXIT_OK, EXIT_PRECONDITION, EXIT_USAGE};
use crate::commands_ops::default_known_hosts;
use crate::config_load::load_deployment_source;
use crate::ssh::transport::shell_quote;
use crate::ssh::{is_local_host, KnownHosts, RemoteRunner, SshTarget};

const DEFAULT_VERIFY_TIMEOUT: Duration = Duration::from_secs(45);

/// Result of verifying a single planned check on its host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckOutcome {
    pub name: String,
    pub service: String,
    pub host: String,
    pub kind: String,
    pub target: String,
    pub ok: bool,
    pub detail: String,
}

/// Summary report emitted by `pgctl verify`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VerifyReport {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub outcomes: Vec<CheckOutcome>,
}

/// Entrypoint for `pgctl verify`.
#[must_use]
pub fn run(cli: &Cli, args: &VerifyArgs) -> crate::commands::Report {
    let loaded = match load_deployment_source(cli, args.file.as_deref(), args.secrets.as_deref()) {
        Ok(loaded) => loaded,
        Err(err) => return err.into_report(),
    };

    if loaded.problems.iter().any(|p| p.is_error()) {
        return crate::commands::Report {
            exit: EXIT_USAGE,
            stdout: Vec::new(),
            stderr: loaded
                .problems
                .iter()
                .map(|p| format!("[{}] {}", p.code, p.message))
                .collect(),
        };
    }

    let plan = pg_deploy_plan::plan(&loaded.config);
    // Mandatory services (Live core, Sandbox core, Fake Rails), core-plane placement and
    // production plane/TLS policy must hold before a green verification report is issued.
    let policy_problems =
        pg_deploy_plan::verify::verification_policy_problems(&loaded.config, &plan);
    if !policy_problems.is_empty() {
        return crate::commands::Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr: policy_problems,
        };
    }
    let checks: Vec<VerificationCheck> = verification_checks(&plan)
        .into_iter()
        .filter(|check| args.host.as_deref().is_none_or(|h| h == check.host))
        .collect();

    if args.plan_only {
        if cli.json {
            let payload = serde_json::to_string_pretty(&checks).unwrap_or_else(|_| "[]".to_owned());
            return crate::commands::Report::ok(vec![payload]);
        }
        let lines = checks
            .iter()
            .map(|c| {
                let target = c.url.as_deref().or(c.address.as_deref()).unwrap_or("-");
                format!(
                    "{:<32} {:<16} {:<14} {}",
                    c.name,
                    c.host,
                    c.kind.as_str(),
                    target
                )
            })
            .collect();
        return crate::commands::Report::ok(lines);
    }

    let known_hosts_path = args.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let mut known_hosts = match KnownHosts::load(&known_hosts_path) {
        Ok(kh) => kh,
        Err(err) => {
            return crate::commands::Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![err.to_string()],
            };
        }
    };

    let report = match verify_fleet_with_secrets(
        &loaded.config,
        &plan,
        &checks,
        &mut known_hosts,
        Some(&loaded.secrets),
        &args.sudo_password_env,
        args.probe_metrics,
    ) {
        Ok(report) => report,
        Err(err) => return crate::commands::Report::failure(err),
    };

    if cli.json {
        let payload = serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_owned());
        return crate::commands::Report {
            exit: if report.failed == 0 {
                EXIT_OK
            } else {
                EXIT_FAILURE
            },
            stdout: vec![payload],
            stderr: Vec::new(),
        };
    }

    let mut lines = vec![format!(
        "verify: {}/{} checks passed ({} failed)",
        report.passed, report.total, report.failed
    )];
    for outcome in &report.outcomes {
        let status = if outcome.ok { "OK" } else { "FAIL" };
        lines.push(format!(
            "  [{status}] {:<32} {:<14} {} ({})",
            outcome.name, outcome.host, outcome.target, outcome.detail
        ));
    }

    crate::commands::Report {
        exit: if report.failed == 0 {
            EXIT_OK
        } else {
            EXIT_FAILURE
        },
        stdout: lines,
        stderr: Vec::new(),
    }
}

/// Verify all checks in a plan against real hosts, resolving secret-backed
/// `host.sudo_password` entries when `secrets` is provided.
/// Connect a verification runner to one host with the deployment's pinned policy and sudo source.
fn connect_verify_host(
    config: &PgctlConfig,
    host_cfg: &pg_deploy_config::Host,
    known_hosts: &mut KnownHosts,
    secrets: Option<&crate::secrets::SecretMap>,
    sudo_password_env: &str,
) -> Result<RemoteRunner, String> {
    let mut target = SshTarget::from_host(host_cfg);
    if is_local_host(&target.address) && target.key_path.is_none() {
        target.address = format!("local://{}", target.address);
    }
    let sudo_password =
        crate::config_load::resolve_sudo_password(host_cfg, secrets, sudo_password_env);
    let policy = config.deployment.known_hosts_policy;
    RemoteRunner::connect_with_policy(&target, known_hosts, policy, sudo_password, |_, _| {
        policy == KnownHostsPolicy::Tofu
    })
    .map_err(|err| format!("connect host {}: {err}", host_cfg.name))
}

pub fn verify_fleet_with_secrets(
    config: &PgctlConfig,
    plan: &Plan,
    checks: &[VerificationCheck],
    known_hosts: &mut KnownHosts,
    secrets: Option<&crate::secrets::SecretMap>,
    sudo_password_env: &str,
    probe_metrics: bool,
) -> Result<VerifyReport, String> {
    verify_fleet_with_secrets_timeout(
        config,
        plan,
        checks,
        known_hosts,
        secrets,
        sudo_password_env,
        probe_metrics,
        DEFAULT_VERIFY_TIMEOUT,
    )
}

/// Same as [`verify_fleet_with_secrets`] with an explicit per-check timeout. `--fast` uses a
/// shorter 10 s smoke timeout.
#[allow(clippy::too_many_arguments)]
pub fn verify_fleet_with_secrets_timeout(
    config: &PgctlConfig,
    plan: &Plan,
    checks: &[VerificationCheck],
    known_hosts: &mut KnownHosts,
    secrets: Option<&crate::secrets::SecretMap>,
    sudo_password_env: &str,
    probe_metrics: bool,
    timeout: Duration,
) -> Result<VerifyReport, String> {
    let mut by_host: BTreeMap<String, Vec<&VerificationCheck>> = BTreeMap::new();
    for check in checks {
        by_host.entry(check.host.clone()).or_default().push(check);
    }

    let mut outcomes = Vec::new();
    for (host_name, host_checks) in by_host {
        let Some(host_cfg) = config.hosts.iter().find(|h| h.name == host_name) else {
            continue;
        };
        let mut runner =
            connect_verify_host(config, host_cfg, known_hosts, secrets, sudo_password_env)?;
        let (host_outcomes, transport_failed) = verify_host_with_runner_mode(
            &mut runner,
            config,
            plan,
            &host_name,
            &host_checks,
            probe_metrics,
            true,
            timeout,
        );
        if transport_failed {
            // A dropped/slow SSH session is not a service failure. Reconnect once and retry the
            // whole host; the first partial pass is discarded.
            let _ = runner.close();
            std::thread::sleep(Duration::from_secs(3));
            let mut retry =
                connect_verify_host(config, host_cfg, known_hosts, secrets, sudo_password_env)?;
            let (retry_outcomes, _) = verify_host_with_runner_mode(
                &mut retry,
                config,
                plan,
                &host_name,
                &host_checks,
                probe_metrics,
                false,
                timeout,
            );
            let _ = retry.close();
            outcomes.extend(retry_outcomes);
        } else {
            outcomes.extend(host_outcomes);
        }
        let _ = runner.close();
    }

    let passed = outcomes.iter().filter(|o| o.ok).count();
    let failed = outcomes.len().saturating_sub(passed);
    Ok(VerifyReport {
        total: outcomes.len(),
        passed,
        failed,
        outcomes,
    })
}

/// Run verification checks on an already-connected [`RemoteRunner`].
#[cfg(test)]
pub fn verify_host_with_runner(
    runner: &mut RemoteRunner,
    config: &PgctlConfig,
    plan: &Plan,
    host_name: &str,
    host_checks: &[&VerificationCheck],
    probe_metrics: bool,
) -> Vec<CheckOutcome> {
    verify_host_with_runner_mode(
        runner,
        config,
        plan,
        host_name,
        host_checks,
        probe_metrics,
        false,
        DEFAULT_VERIFY_TIMEOUT,
    )
    .0
}

/// Run checks, optionally stopping at the first transport error so the caller can reconnect.
#[allow(clippy::too_many_arguments)]
fn verify_host_with_runner_mode(
    runner: &mut RemoteRunner,
    config: &PgctlConfig,
    plan: &Plan,
    host_name: &str,
    host_checks: &[&VerificationCheck],
    probe_metrics: bool,
    fail_fast_on_transport: bool,
    timeout: Duration,
) -> (Vec<CheckOutcome>, bool) {
    let mut outcomes = Vec::new();
    let mut transport_failed = false;
    for check in host_checks {
        let script = build_check_script(config, plan, check);
        let target_label = check
            .url
            .clone()
            .or_else(|| check.address.clone())
            .unwrap_or_else(|| check.service.clone());
        let needs_privilege = matches!(check.kind, CheckKind::MtlsHealth)
            || (matches!(check.kind, CheckKind::TcpConnect) && is_postgres_service(&check.service))
            // The Fake Rails health probe reads root-only LoadCredential files
            // (`/etc/pg/credentials/pg-fake-rails-back/*`, mode 0700/0400) to authenticate
            // `/control/` and verify the webhook key; it must run through sudo, never downgrade.
            || (matches!(check.kind, CheckKind::HttpHealth)
                && check.service.starts_with("pg-fake-rails-back"));
        let cmd_result = if needs_privilege {
            runner.run_privileged(&script, timeout)
        } else {
            runner.run_script(&script, timeout)
        };
        let outcome = match cmd_result {
            Ok(out) if out.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                CheckOutcome {
                    name: check.name.clone(),
                    service: check.service.clone(),
                    host: host_name.to_owned(),
                    kind: check.kind.as_str().to_owned(),
                    target: target_label,
                    ok: true,
                    detail: first_line(&stdout).unwrap_or_else(|| "ok".to_owned()),
                }
            }
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                CheckOutcome {
                    name: check.name.clone(),
                    service: check.service.clone(),
                    host: host_name.to_owned(),
                    kind: check.kind.as_str().to_owned(),
                    target: target_label,
                    ok: false,
                    detail: non_empty_detail(&stderr, &stdout)
                        .unwrap_or_else(|| format!("exit {}", out.status)),
                }
            }
            Err(err) => {
                transport_failed = true;
                let outcome = CheckOutcome {
                    name: check.name.clone(),
                    service: check.service.clone(),
                    host: host_name.to_owned(),
                    kind: check.kind.as_str().to_owned(),
                    target: target_label,
                    ok: false,
                    detail: err.to_string(),
                };
                outcomes.push(outcome);
                if fail_fast_on_transport {
                    return (outcomes, true);
                }
                continue;
            }
        };
        outcomes.push(outcome);
    }

    if probe_metrics {
        for svc in plan
            .services
            .iter()
            .filter(|s| s.host == host_name && s.impl_ == pg_deploy_config::ImplKind::Rs)
        {
            if let Some(bind) = pg_deploy_plan::metrics_bind_for(config, &svc.name) {
                let metrics_url = format!("http://{bind}/metrics");
                let script = format!(
                    "curl -fsS --max-time 5 {} | head -n 5",
                    shell_quote(&metrics_url)
                );
                let outcome = match runner.run_script(&script, timeout) {
                    Ok(out) if out.success() => CheckOutcome {
                        name: format!("{}.metrics", svc.name),
                        service: svc.name.clone(),
                        host: host_name.to_owned(),
                        kind: "metrics".to_owned(),
                        target: metrics_url,
                        ok: true,
                        detail: "prometheus metrics answering".to_owned(),
                    },
                    Ok(out) => {
                        let stdout = String::from_utf8_lossy(&out.stdout);
                        let stderr = String::from_utf8_lossy(&out.stderr);
                        CheckOutcome {
                            name: format!("{}.metrics", svc.name),
                            service: svc.name.clone(),
                            host: host_name.to_owned(),
                            kind: "metrics".to_owned(),
                            target: metrics_url,
                            ok: false,
                            detail: non_empty_detail(&stderr, &stdout)
                                .unwrap_or_else(|| format!("exit {}", out.status)),
                        }
                    }
                    Err(err) => {
                        transport_failed = true;
                        let outcome = CheckOutcome {
                            name: format!("{}.metrics", svc.name),
                            service: svc.name.clone(),
                            host: host_name.to_owned(),
                            kind: "metrics".to_owned(),
                            target: metrics_url,
                            ok: false,
                            detail: err.to_string(),
                        };
                        outcomes.push(outcome);
                        if fail_fast_on_transport {
                            return (outcomes, true);
                        }
                        continue;
                    }
                };
                outcomes.push(outcome);
            }
        }
    }

    (outcomes, transport_failed)
}

/// Build an idempotent shell verification script for a single check on its target host.
#[must_use]
pub fn build_check_script(config: &PgctlConfig, plan: &Plan, check: &VerificationCheck) -> String {
    let systemd_unit = systemd_unit_for(&check.service, plan);
    match check.kind {
        CheckKind::MtlsHealth => {
            let url = check.url.as_deref().unwrap_or("https://127.0.0.1/health");
            let cred_dir = format!("/etc/pg/credentials/{}", check.service);
            let ca = format!("{cred_dir}/internal-ca.crt");
            let port = url
                .rsplit(':')
                .next()
                .and_then(|s| s.split('/').next())
                .unwrap_or("4000");
            let candidates: &[(&str, &str)] = match check.service.as_str() {
                "pg-backup-daemon" => &[
                    (
                        "/var/lib/pg-backup/shared/certs/backup-client.crt",
                        "/var/lib/pg-backup/shared/certs/backup-client.key",
                    ),
                    (
                        "/etc/pg/credentials/pg-backup-daemon/backup-client.crt",
                        "/etc/pg/credentials/pg-backup-daemon/backup-client.key",
                    ),
                ],
                "pg-object-storage-daemon" => &[
                    (
                        "/etc/pg/credentials/pg-core-back/object-storage-live-client.crt",
                        "/etc/pg/credentials/pg-core-back/object-storage-live-client.key",
                    ),
                    (
                        "/etc/pg/credentials/pg-core-sandbox/object-storage-sandbox-client.crt",
                        "/etc/pg/credentials/pg-core-sandbox/object-storage-sandbox-client.key",
                    ),
                    (
                        "/var/lib/pg-object-storage/shared/certs/object-storage-client.crt",
                        "/var/lib/pg-object-storage/shared/certs/object-storage-client.key",
                    ),
                ],
                _ => &[
                    (
                        "/etc/pg/credentials/pg-admin-back/admin-back-client.crt",
                        "/etc/pg/credentials/pg-admin-back/admin-back-client.key",
                    ),
                    (
                        "/etc/pg/credentials/pg-merchant-back/merchant-back-client.crt",
                        "/etc/pg/credentials/pg-merchant-back/merchant-back-client.key",
                    ),
                    (
                        "/etc/pg/credentials/pg-checkout-back/checkout-back-client.crt",
                        "/etc/pg/credentials/pg-checkout-back/checkout-back-client.key",
                    ),
                ],
            };
            let mut probe = String::new();
            for (idx, (cert, key)) in candidates.iter().enumerate() {
                let branch = if idx == 0 { "if" } else { "elif" };
                probe.push_str(&format!(
                    "{branch} [ -f {cert} ] && [ -f {key} ]; then\n  \
                       body=$(curl -fsS --max-time 10 --cacert \"$CA\" --cert {cert} --key {key} {url})\n  \
                       printf '%s\\n' \"$body\"\n  \
                       if printf '%s' \"$body\" | grep -q '\"attestationValid\":false'; then\n    \
                         echo 'core health reports an invalid/expired testing-server attestation' >&2; exit 1\n  \
                       fi\n",
                    cert = shell_quote(cert),
                    key = shell_quote(key),
                    url = shell_quote(url),
                ));
            }
            // Production requires the mTLS handshake itself: a bare listener check must never
            // turn a missing client certificate into a passing verification.
            let fallback = if config.is_production() {
                format!(
                    "echo 'mTLS client certificate missing for port {port}; listener-only fallback is refused in production' >&2\n  exit 3"
                )
            } else {
                format!(
                    "ss -ltn | grep -qE ':{port}([[:space:]]|$)' && echo 'mtls-listener-active'"
                )
            };
            format!(
                "set -e\n\
                 systemctl is-active --quiet {unit}\n\
                 CA={ca}\n\
                 if [ ! -f \"$CA\" ] && [ -f /etc/pg/pki/internal-ca.crt ]; then CA=/etc/pg/pki/internal-ca.crt; fi\n\
                 {probe}\
                 else\n  \
                   {fallback}\n\
                 fi",
                unit = shell_quote(&systemd_unit),
                ca = shell_quote(&ca),
                probe = probe,
                fallback = fallback,
            )
        }
        CheckKind::HttpHealth => {
            let url = check.url.as_deref().unwrap_or("http://127.0.0.1/health");
            // A Fake Rails health check also proves the control plane is authenticated: the
            // mandatory control token delivered to the service must be accepted on `/control/`.
            // (An unauthenticated request is expected to return 401 when the token is set.)
            let control_probe = if check.service.starts_with("pg-fake-rails-back") {
                let token_file = format!(
                    "/etc/pg/credentials/{}/fake_rails_control_token",
                    check.service
                );
                let webhook_key_file = format!(
                    "/etc/pg/credentials/{}/{}",
                    check.service,
                    pg_deploy_config::FAKE_RAILS_WEBHOOK_RSA_KEY_FILE
                );
                let base = url.trim_end_matches("/health").trim_end_matches('/');
                let control_url = format!("{base}/control/accounts?limit=1");
                let ready_url = format!("{base}/ready");
                let expected_store = config.services.fake_rails.store_mode.as_str();
                let latest_schema = fake_rails_rs::migrations::LATEST_POSTGRES_VERSION;
                format!(
                    "if [ ! -s {token_file} ]; then\n  \
                       echo 'FAKE_RAILS control token credential is missing; control verification is fail-closed' >&2; exit 1\n\
                     fi\n\
                     if [ ! -s {webhook_key_file} ]; then\n  \
                       echo 'FAKE_RAILS webhook RSA key credential is missing; verification is fail-closed' >&2; exit 1\n\
                     fi\n\
                     ready=$(curl -fsS --max-time 10 {ready_url})\n\
                     printf '%s' \"$ready\" | grep -q '\"ready\":true' || {{ echo 'Fake Rails /ready is not ready' >&2; exit 1; }}\n\
                     printf '%s' \"$ready\" | grep -q '\"storeMode\":\"{expected_store}\"' || {{ echo 'Fake Rails /ready storeMode does not match the configured store' >&2; exit 1; }}\n\
                     if [ {expected_store} = postgres ]; then\n  \
                       printf '%s' \"$ready\" | grep -q '\"schemaVersion\":{latest_schema}' || {{ echo 'Fake Rails PostgreSQL schema is not migrated to the latest version' >&2; exit 1; }}\n  \
                       printf '%s' \"$ready\" | grep -q '\"catalog\"' || {{ echo 'Fake Rails /ready catalog missing' >&2; exit 1; }}\n\
                     fi\n\
                     printf '%s' \"$ready\" | grep -q '\"queues\"' || {{ echo 'Fake Rails /ready queues missing' >&2; exit 1; }}\n\
                     TOKEN=$(cat {token_file})\n\
                     curl -fsS --max-time 10 -H \"x-fake-rails-control-token: $TOKEN\" {control_url} >/dev/null\n",
                    token_file = shell_quote(&token_file),
                    webhook_key_file = shell_quote(&webhook_key_file),
                    ready_url = shell_quote(&ready_url),
                    expected_store = expected_store,
                    latest_schema = latest_schema,
                    control_url = shell_quote(&control_url),
                )
            } else {
                String::new()
            };
            format!(
                "set -e\nsystemctl is-active --quiet {unit}\ncurl -fsS --max-time 10 {url}\n{control_probe}",
                unit = shell_quote(&systemd_unit),
                url = shell_quote(url),
                control_probe = control_probe,
            )
        }
        CheckKind::HttpsHealth => {
            let url = check.url.as_deref().unwrap_or("https://127.0.0.1/health");
            let host_header = domain_for_nginx(&check.service, config);
            format!(
                "set -e\nsystemctl is-active --quiet {unit}\ncurl -fsSk --max-time 10 -H {hdr} {url}",
                unit = shell_quote(&systemd_unit),
                hdr = shell_quote(&format!("Host: {host_header}")),
                url = shell_quote(url),
            )
        }
        CheckKind::TcpConnect => {
            let addr = check.address.as_deref().unwrap_or("127.0.0.1:5432");
            let port = addr.rsplit(':').next().unwrap_or("5432");
            if is_postgres_service(&check.service) {
                let mut script = format!(
                    "set -e\n\
                     systemctl is-active --quiet 'postgresql@18-main' || systemctl is-active --quiet postgresql || \
                     systemctl list-units --state=active --plain --no-legend 'postgresql@*.service' | grep -q .\n\
                     su - postgres -c 'psql -p {port} -Atqc \"SELECT 1\"' | grep -qx 1\n",
                    port = port,
                );
                if check.service == "pg-postgres-primary" {
                    let expected_plane = "LIVE";
                    let testing_server_live = config.is_testing_server() && !config.is_production();
                    let expected_fake = if testing_server_live { "true" } else { "false" };
                    let expected_official = if testing_server_live
                        && config.deployment.allow_official_sandbox_on_live
                    {
                        "true"
                    } else {
                        "false"
                    };
                    let flag_query = |db: &str, plane: &str, fake: &str, official: &str| {
                        let sql = "SELECT plane || '|' || CASE WHEN allow_fake_rails THEN 'true' ELSE 'false' END || '|' || CASE WHEN allow_official_sandbox_on_live THEN 'true' ELSE 'false' END FROM system_execution_plane WHERE id = 1".to_owned();
                        let cmd = format!(
                            "psql -p {port} -d {db} -Atqc \"{}\"",
                            sql.replace('"', "\\\"")
                        );
                        format!(
                            "out=$(su - postgres -c {cmd})\n\
                             if [ \"$out\" != {expected} ]; then echo {label} >&2; echo \"  expected {expected} on {db}, got: $out\" >&2; exit 1; fi\n",
                            cmd = shell_quote(&cmd),
                            expected = shell_quote(&format!("{plane}|{fake}|{official}")),
                            label =
                                shell_quote(&format!("execution-plane policy mismatch on {db}")),
                            db = db,
                        )
                    };
                    script.push_str(&flag_query(
                        &config.database.name,
                        expected_plane,
                        expected_fake,
                        expected_official,
                    ));
                    script.push_str(&flag_query(
                        &config.sandbox.db_name,
                        "SANDBOX",
                        "false",
                        "false",
                    ));
                    // Fake Rails database/role presence and schema migration version.
                    let fake_db = &config.services.fake_rails.database_name;
                    let fake_role = &config.services.fake_rails.database_user;
                    if config.services.fake_rails.store_mode
                        == pg_deploy_config::FakeRailsStoreMode::Postgres
                    {
                        let exists_sql = format!(
                            "SELECT count(*) FROM pg_database WHERE datname = '{}'",
                            fake_db.replace('\'', "''")
                        );
                        let role_sql = format!(
                            "SELECT count(*) FROM pg_roles WHERE rolname = '{}'",
                            fake_role.replace('\'', "''")
                        );
                        let latest_schema = fake_rails_rs::migrations::LATEST_POSTGRES_VERSION;
                        script.push_str(&format!(
                            "out=$(su - postgres -c {cmd})\n\
                             if [ \"$out\" != '1' ]; then echo 'Fake Rails database {fake_db} is missing' >&2; exit 1; fi\n\
                             out=$(su - postgres -c {role_cmd})\n\
                             if [ \"$out\" != '1' ]; then echo 'Fake Rails database role {fake_role} is missing' >&2; exit 1; fi\n\
                             schema=$(su - postgres -c {schema_cmd})\n\
                             if [ -z \"$schema\" ] || [ \"$schema\" -ne {latest_schema} ] 2>/dev/null; then echo 'Fake Rails PostgreSQL schema is not at the latest supported version {latest_schema}' >&2; exit 1; fi\n",
                            cmd = shell_quote(&format!(
                                "psql -p {port} -d postgres -Atqc \"{}\"",
                                exists_sql
                            )),
                            role_cmd = shell_quote(&format!(
                                "psql -p {port} -d postgres -Atqc \"{}\"",
                                role_sql
                            )),
                            schema_cmd = shell_quote(&format!(
                                "psql -p {port} -d {} -Atqc \"SELECT COALESCE(MAX(version),0) FROM fake_schema_version\"",
                                fake_db
                            )),
                            fake_db = fake_db,
                            fake_role = fake_role,
                        ));
                    }
                    // Sandbox provider seed presence: emulated gateways, their routes and credential
                    // sets must exist on the Sandbox database (never on Live).
                    for (label, sql) in [
                        (
                            "emulated provider gateways",
                            "SELECT count(*) FROM gateways WHERE provider_source = 'EMULATED_FAKE_RAILS' AND provider_environment = 'EMULATOR'",
                        ),
                        (
                            "emulated provider rail routes",
                            "SELECT count(*) FROM rail_routes r JOIN gateways g ON g.id = r.gateway_id WHERE g.provider_source = 'EMULATED_FAKE_RAILS'",
                        ),
                        (
                            "emulated provider credential sets",
                            "SELECT count(*) FROM credential_sets c JOIN gateways g ON g.id = c.gateway_id WHERE g.provider_source = 'EMULATED_FAKE_RAILS' AND c.env::text = 'SANDBOX'",
                        ),
                    ] {
                        let cmd = format!(
                            "psql -p {port} -d {} -Atqc \"{}\"",
                            config.sandbox.db_name,
                            sql.replace('"', "\\\"")
                        );
                        script.push_str(&format!(
                            "count=$(su - postgres -c {cmd})\n\
                             if [ -z \"$count\" ] || [ \"$count\" -lt 1 ] 2>/dev/null; then echo 'Sandbox provider seed is missing: {label}' >&2; exit 1; fi\n",
                            cmd = shell_quote(&cmd),
                        ));
                    }
                    // The Live database must contain no emulated provider rows unless the
                    // operator explicitly opted into the attested testing-server Live emulator
                    // bootstrap (`SEED_TESTING_LIVE_EMULATORS=true` / `--with-testing-live-emulator`).
                    let testing_live_emulators = config.seed.testing_live_emulators
                        && config.is_testing_server()
                        && !config.is_production();
                    if testing_live_emulators {
                        for (label, sql) in [
                            (
                                "testing-live emulated provider gateways",
                                "SELECT count(*) FROM gateways WHERE provider_source = 'EMULATED_FAKE_RAILS' AND provider_environment = 'EMULATOR'",
                            ),
                            (
                                "testing-live emulated provider rail routes",
                                "SELECT count(*) FROM rail_routes r JOIN gateways g ON g.id = r.gateway_id WHERE g.provider_source = 'EMULATED_FAKE_RAILS'",
                            ),
                            (
                                "testing-live emulated provider credential sets",
                                "SELECT count(*) FROM credential_sets c JOIN gateways g ON g.id = c.gateway_id WHERE g.provider_source = 'EMULATED_FAKE_RAILS' AND c.env::text = 'LIVE'",
                            ),
                        ] {
                            let cmd = format!(
                                "psql -p {port} -d {} -Atqc \"{}\"",
                                config.database.name,
                                sql.replace('"', "\\\"")
                            );
                            script.push_str(&format!(
                                "count=$(su - postgres -c {cmd})\n\
                                 if [ -z \"$count\" ] || [ \"$count\" -lt 20 ] 2>/dev/null; then echo 'Testing-live emulator provider seed is incomplete (expected 20): {label}' >&2; exit 1; fi\n",
                                cmd = shell_quote(&cmd),
                            ));
                        }
                    } else {
                        let live_emulated_sql = "SELECT count(*) FROM gateways WHERE provider_source = 'EMULATED_FAKE_RAILS'";
                        let live_emulated_cmd = format!(
                            "psql -p {port} -d {} -Atqc \"{}\"",
                            config.database.name, live_emulated_sql
                        );
                        script.push_str(&format!(
                            "live_emulated=$(su - postgres -c {cmd})\n\
                             if [ \"$live_emulated\" != '0' ]; then echo 'Live database contains emulated provider rows (plane isolation violation)' >&2; exit 1; fi\n",
                            cmd = shell_quote(&live_emulated_cmd),
                        ));
                    }
                }
                script.push_str("echo 'postgres-ready'");
                script
            } else if matches!(check.service.as_str(), "pgbouncer" | "pg-pgbouncer") {
                format!(
                    "set -e\n\
                     systemctl is-active --quiet {unit}\n\
                     ss -ltn | grep -q ':{port} '\n\
                     echo 'pgbouncer-ready'",
                    unit = shell_quote(&systemd_unit),
                    port = shell_quote(port),
                )
            } else if matches!(check.service.as_str(), "redis" | "pg-redis") {
                format!(
                    "set -e\n\
                     systemctl is-active --quiet {unit} || systemctl is-active --quiet valkey || systemctl is-active --quiet redis-server\n\
                     ss -ltn | grep -q ':{port} '\n\
                     echo 'redis-ready'",
                    unit = shell_quote(&systemd_unit),
                    port = shell_quote(port),
                )
            } else {
                format!(
                    "set -e\nss -ltn | grep -q ':{port} '\necho 'tcp-ready'",
                    port = shell_quote(port),
                )
            }
        }
    }
}

/// Query the live schema migration version on the database host using `psql`.
pub fn query_live_schema_version(
    config: &PgctlConfig,
    known_hosts: &mut KnownHosts,
    sudo_password_env: &str,
) -> Result<Option<u32>, String> {
    let db_host = config
        .hosts
        .iter()
        .find(|h| h.roles.contains(&Role::PgPrimary))
        .or_else(|| config.hosts.iter().find(|h| h.roles.contains(&Role::Core)))
        .ok_or_else(|| "no database host configured in topology".to_owned())?;

    let mut target = SshTarget::from_host(db_host);
    if is_local_host(&target.address) && target.key_path.is_none() {
        target.address = format!("local://{}", target.address);
    }
    let sudo_password = crate::config_load::resolve_sudo_password(db_host, None, sudo_password_env);
    let policy = config.deployment.known_hosts_policy;

    let mut runner =
        RemoteRunner::connect_with_policy(&target, known_hosts, policy, sudo_password, |_, _| {
            policy == KnownHostsPolicy::Tofu
        })
        .map_err(|err| format!("connect db host {}: {err}", db_host.name))?;
    let db_name = Path::new(&config.database.name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("payment_gateway_prod");
    let script = format!(
        "su - postgres -c \"psql -d {db} -Atqc \\\"SELECT COALESCE(MAX(version::bigint), 0) FROM _sqlx_migrations WHERE success = true\\\"\" 2>/dev/null || \
         su - postgres -c \"psql -d {db} -Atqc \\\"SELECT COALESCE(COUNT(*), 0) FROM _prisma_migrations WHERE finished_at IS NOT NULL\\\"\" 2>/dev/null || echo ''",
        db = db_name.replace('"', "")
    );
    let out = runner
        .run_privileged(&script, DEFAULT_VERIFY_TIMEOUT)
        .map_err(|err| err.to_string())?;
    let _ = runner.close();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Ok(trimmed.parse::<u32>().ok())
}

fn is_postgres_service(service: &str) -> bool {
    service.starts_with("pg-postgres")
        || matches!(
            service,
            "postgresql" | "patroni" | "pg-audit-db" | "pg-log-db"
        )
}

fn systemd_unit_for(service: &str, plan: &Plan) -> String {
    if let Some(svc) = plan.service(service) {
        return svc.systemd_unit.clone();
    }
    match service {
        "postgresql" | "patroni" => "postgresql".to_owned(),
        "pgbouncer" | "pg-pgbouncer" => "pgbouncer".to_owned(),
        "redis" | "pg-redis" => "pg-redis".to_owned(),
        s if s.ends_with("-nginx") => "nginx".to_owned(),
        other => other.to_owned(),
    }
}

fn domain_for_nginx(service: &str, config: &PgctlConfig) -> String {
    if service.contains("admin") {
        config
            .services
            .edges
            .admin
            .domain
            .clone()
            .or_else(|| config.services.edges.admin.public_host.clone())
            .unwrap_or_else(|| "localhost".to_owned())
    } else if service.contains("merchant") {
        config
            .services
            .edges
            .merchant
            .public_host
            .clone()
            .unwrap_or_else(|| "localhost".to_owned())
    } else if service.contains("checkout") {
        config
            .services
            .edges
            .checkout
            .public_host
            .clone()
            .unwrap_or_else(|| "localhost".to_owned())
    } else {
        "localhost".to_owned()
    }
}

fn first_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(ToOwned::to_owned)
}

fn non_empty_detail(stderr: &str, stdout: &str) -> Option<String> {
    first_line(stderr).or_else(|| first_line(stdout))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::transport::{CommandOutput, CommandSpec, HostKey, Transport, TransportError};
    use pg_deploy_config::{Environment, Host, Role};
    use std::collections::VecDeque;

    struct QueueTransport {
        responses: VecDeque<CommandOutput>,
    }

    impl Transport for QueueTransport {
        fn run(&mut self, _command: &CommandSpec) -> Result<CommandOutput, TransportError> {
            Ok(self.responses.pop_front().unwrap_or(CommandOutput {
                status: 0,
                stdout: Vec::new(),
                stderr: Vec::new(),
            }))
        }

        fn download(
            &mut self,
            _remote: &str,
            _max_bytes: usize,
        ) -> Result<Vec<u8>, TransportError> {
            Ok(Vec::new())
        }

        fn server_key(&mut self) -> Result<HostKey, TransportError> {
            Ok(HostKey {
                algorithm: "ssh-ed25519".to_owned(),
                fingerprint: "SHA256:test".to_owned(),
            })
        }

        fn close(&mut self) -> Result<(), TransportError> {
            Ok(())
        }
    }

    fn single_host_config() -> PgctlConfig {
        let mut cfg = PgctlConfig::new(Environment::Development);
        cfg.hosts.push(Host {
            name: "app-1".to_owned(),
            address: "10.0.0.10".to_owned(),
            private_ip: "10.0.0.10".to_owned(),
            roles: vec![Role::PgPrimary, Role::Redis, Role::Core, Role::Admin],
            ..Host::default()
        });
        cfg
    }

    #[test]
    fn build_check_script_handles_every_check_kind() {
        let cfg = single_host_config();
        let plan = pg_deploy_plan::plan(&cfg);
        let checks = verification_checks(&plan);
        assert!(checks.iter().any(|c| c.service == "pg-core-back"));
        assert!(checks.iter().any(|c| c.service.contains("postgres")));
        for check in &checks {
            let script = build_check_script(&cfg, &plan, check);
            assert!(script.contains("set -e"));
            if check.service.starts_with("pg-fake-rails-back") {
                assert!(
                    script.contains("x-fake-rails-control-token")
                        && script.contains("/control/accounts?limit=1")
                        && script.contains("/etc/pg/credentials/")
                        && script.contains("/fake_rails_control_token")
                        && script.contains("/fake_rails_webhook_rsa_private_key")
                        && script.contains("/ready")
                        && script.contains("\"storeMode\":\"postgres\"")
                        && script.contains(&format!(
                            "\"schemaVersion\":{}",
                            fake_rails_rs::migrations::LATEST_POSTGRES_VERSION
                        )),
                    "Fake Rails verification must prove authenticated control access and readiness: {script}"
                );
            }
            if check.service == "pg-postgres-primary" {
                assert!(
                    script.contains("system_execution_plane")
                        && script.contains("fake_schema_version")
                        && script.contains("payment_gateway_fake_rails")
                        && script.contains("provider_source")
                        && script.contains("EMULATED_FAKE_RAILS")
                        && script.contains("Live database contains emulated provider rows"),
                    "PostgreSQL verification must prove plane policy, Fake Rails DB and Sandbox seed: {script}"
                );
            }
        }
    }

    #[test]
    fn testing_live_emulator_verify_requires_live_emulated_provider_seed() {
        let mut cfg = single_host_config();
        cfg.deployment.environment = Environment::Development;
        cfg.deployment.testing_server = true;
        cfg.seed.testing_live_emulators = true;
        let plan = pg_deploy_plan::plan(&cfg);
        let check = verification_checks(&plan)
            .into_iter()
            .find(|check| check.service == "pg-postgres-primary")
            .expect("postgres check");
        let script = build_check_script(&cfg, &plan, &check);
        assert!(
            script.contains("testing-live emulated provider gateways")
                && script.contains("c.env::text")
                && script.contains("LIVE")
                && script.contains("-lt 20")
                && !script.contains("Live database contains emulated provider rows"),
            "{script}"
        );

        cfg.deployment.testing_server = false;
        let script = build_check_script(&cfg, &plan, &check);
        assert!(
            script.contains("Live database contains emulated provider rows"),
            "{script}"
        );
    }

    #[test]
    fn production_mtls_verification_refuses_the_listener_only_fallback() {
        let cfg = single_host_config();
        let plan = pg_deploy_plan::plan(&cfg);
        let core_check = verification_checks(&plan)
            .into_iter()
            .find(|check| check.name == "pg-core-back.health")
            .expect("core check");
        let dev_script = build_check_script(&cfg, &plan, &core_check);
        assert!(dev_script.contains("mtls-listener-active"));
        assert!(!dev_script.contains("listener-only fallback is refused in production"));

        let mut production = cfg;
        production.deployment.environment = Environment::Production;
        let production_script = build_check_script(&production, &plan, &core_check);
        assert!(production_script.contains("listener-only fallback is refused in production"));
        assert!(!production_script.contains("mtls-listener-active"));
        assert!(production_script.contains("exit 3"));
    }

    #[test]
    fn verify_host_with_runner_collects_pass_and_fail() {
        let cfg = single_host_config();
        let plan = pg_deploy_plan::plan(&cfg);
        let checks = verification_checks(&plan);
        let refs: Vec<&VerificationCheck> = checks.iter().take(2).collect();

        let mut responses = VecDeque::new();
        responses.push_back(CommandOutput {
            status: 0,
            stdout: b"ok\n".to_vec(),
            stderr: Vec::new(),
        });
        responses.push_back(CommandOutput {
            status: 3,
            stdout: Vec::new(),
            stderr: b"connection refused\n".to_vec(),
        });

        let mut runner = RemoteRunner::from_transport(Box::new(QueueTransport { responses }), None);
        let outcomes = verify_host_with_runner(&mut runner, &cfg, &plan, "app-1", &refs, false);
        assert_eq!(outcomes.len(), 2);
        assert!(outcomes[0].ok);
        assert!(!outcomes[1].ok);
        assert!(outcomes[1].detail.contains("connection refused"));
    }
}
