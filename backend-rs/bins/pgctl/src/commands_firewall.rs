//! `pgctl firewall plan|apply|verify` — nftables with an auto-revert guard (D4-T03, S-SEC-17).
//!
//! `plan` renders the complete ruleset per host (pure). `apply --execute` loads it atomically with
//! `nft -f`, but first schedules a 60 s transient unit that restores the previous table (or deletes
//! ours) unless the operator's connection still proves the host reachable; the timer is cancelled
//! only after the ruleset is verified. `verify` re-reads the live table and compares the ports and
//! the `pgctl-managed` marker. Missing `nft` fails closed before anything is changed.

#![forbid(unsafe_code)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use pg_deploy_config::PgctlConfig;
use pg_deploy_plan::firewall::{
    plan_firewall, FirewallPlan, Proto, FIREWALL_TABLE, MANAGED_MARKER,
};
use pg_deploy_plan::storage::render::shell_quote;

use crate::cli::{
    Cli, FirewallApplyArgs, FirewallCommand, FirewallPlanArgs, FirewallVerifyArgs,
    ProvisionExecArgs,
};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK};
use crate::provision_exec::{Actuator, RemoteActuator};
use crate::ssh::{HostLock, KnownHosts, RemoteRunner, SshTarget};
use crate::util;

/// Where the ruleset and its guard live on the target host.
pub const FIREWALL_DIR: &str = "/etc/pgctl";
/// Transient unit that reverts a lock-out.
pub const REVERT_UNIT: &str = "pgctl-firewall-revert";
/// How long the guard waits before restoring the previous ruleset.
pub const REVERT_SECONDS: u64 = 60;
/// Bounded handshake timeout for the fresh post-load SSH probe (no retries, well under `REVERT_SECONDS`).
pub const FRESH_VERIFY_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Upper bound on each command run during the pre-check and fresh post-load verification.
pub const FRESH_VERIFY_COMMAND_TIMEOUT: Duration = Duration::from_secs(15);

/// `pgctl firewall …`.
#[must_use]
pub fn run(cli: &Cli, command: &FirewallCommand) -> Report {
    match command {
        FirewallCommand::Plan(args) => run_plan(cli, args),
        FirewallCommand::Apply(args) => run_apply(cli, args),
        FirewallCommand::Verify(args) => run_verify(cli, args),
    }
}

fn load(
    cli: &Cli,
    file: &Option<PathBuf>,
    secrets: Option<&Path>,
) -> Result<crate::config_load::LoadedDeployment, Report> {
    crate::config_load::load_deployment_source(cli, file.as_deref(), secrets)
        .map_err(|error| error.into_report())
}

fn run_plan(cli: &Cli, args: &FirewallPlanArgs) -> Report {
    let loaded = match load(cli, &args.file, None) {
        Ok(loaded) => loaded,
        Err(report) => return report,
    };
    let config = loaded.config;
    let plans = plan_firewall(&config);
    if let Some(out) = &args.out {
        let mut text = String::new();
        for plan in &plans {
            text.push_str(&format!("# host {}\n", plan.host));
            text.push_str(&plan.ruleset);
        }
        if let Err(error) = util::write_atomic(out, text.as_bytes(), 0o600) {
            return Report::failure(format!("{}: {error}", out.display()));
        }
    }
    if cli.json {
        return Report::ok(vec![serde_json::to_string_pretty(&serde_json::json!({
            "hosts": plans,
        }))
        .unwrap_or_else(|_| "{}".to_owned())]);
    }
    let mut lines = Vec::new();
    for plan in &plans {
        lines.push(format!(
            "{} ({}): {} rule(s)",
            plan.host,
            plan.address,
            plan.rules.len()
        ));
        for warning in &plan.warnings {
            lines.push(format!("  warning {warning}"));
        }
        for line in plan.ruleset.lines() {
            lines.push(format!("  {line}"));
        }
    }
    if let Some(out) = &args.out {
        lines.push(format!("wrote {}", out.display()));
    }
    Report::ok(lines)
}

fn run_apply(cli: &Cli, args: &FirewallApplyArgs) -> Report {
    let loaded = match load(cli, &args.file, args.exec.secrets.as_deref()) {
        Ok(loaded) => loaded,
        Err(report) => return report,
    };
    let path = loaded.source_path;
    let config = loaded.config;
    let plans = plan_firewall(&config);
    if !args.execute {
        let mut lines = vec![format!(
            "{}: {} host ruleset(s), dry run (pass --execute to load them)",
            path.display(),
            plans.len()
        )];
        for plan in &plans {
            lines.push(format!(
                "  {} ({}): {} rule(s); auto-revert in {REVERT_SECONDS}s",
                plan.host,
                plan.address,
                plan.rules.len()
            ));
            for warning in &plan.warnings {
                lines.push(format!("    warning {warning}"));
            }
        }
        return Report::ok(lines);
    }
    connect_and_apply(cli, &config, &loaded.secrets, &plans, &args.exec)
}

fn run_verify(cli: &Cli, args: &FirewallVerifyArgs) -> Report {
    let loaded = match load(cli, &args.file, args.exec.secrets.as_deref()) {
        Ok(loaded) => loaded,
        Err(report) => return report,
    };
    let config = loaded.config;
    let plans = plan_firewall(&config);
    let known_path = args
        .exec
        .known_hosts
        .clone()
        .unwrap_or_else(default_known_hosts);
    let mut known = match KnownHosts::load(&known_path) {
        Ok(known) => known,
        Err(error) => return Report::failure(format!("{}: {error}", known_path.display())),
    };
    let state = args
        .exec
        .state_dir
        .clone()
        .unwrap_or_else(default_state_dir);
    let timeout = Duration::from_secs(args.exec.timeout_seconds.max(1));
    let policy = config.deployment.known_hosts_policy;
    let mut lines = Vec::new();
    let mut failures = 0usize;
    for plan in &plans {
        let Some(host) = config.hosts.iter().find(|host| host.name == plan.host) else {
            return Report::failure(format!("host '{}' is not in hosts[]", plan.host));
        };
        let _lock = match HostLock::acquire(&state, &plan.host) {
            Ok(lock) => lock,
            Err(error) => return Report::failure(format!("{}: {error}", plan.host)),
        };
        let mut target = SshTarget::from_host(host);
        if crate::ssh::is_local_host(&target.address) && target.key_path.is_none() {
            target.address = format!("local://{}", target.address);
        }
        let sudo_password = crate::config_load::resolve_sudo_password(
            host,
            Some(&loaded.secrets),
            &args.exec.sudo_password_env,
        );
        let mut runner = match RemoteRunner::connect_with_policy(
            &target,
            &mut known,
            policy,
            sudo_password,
            |_, _| policy == pg_deploy_config::KnownHostsPolicy::Tofu,
        ) {
            Ok(runner) => runner,
            Err(error) => return Report::failure(format!("{}: {error}", plan.host)),
        };
        let result = {
            let mut actuator = RemoteActuator::new(&mut runner);
            verify_firewall(plan, &mut actuator, timeout)
        };
        let _ = runner.close();
        match result {
            Ok(()) => lines.push(format!("{}: ruleset present", plan.host)),
            Err(message) => {
                failures += 1;
                lines.push(format!("{}: {message}", plan.host));
            }
        }
    }
    Report {
        exit: if failures == 0 { EXIT_OK } else { EXIT_FAILURE },
        stdout: lines,
        stderr: if failures == 0 {
            Vec::new()
        } else {
            vec![format!(
                "{failures} host(s) do not match the rendered ruleset"
            )]
        },
    }
}

fn connect_and_apply(
    cli: &Cli,
    config: &PgctlConfig,
    secrets: &crate::secrets::SecretMap,
    plans: &[FirewallPlan],
    exec: &ProvisionExecArgs,
) -> Report {
    let known_path = exec.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let mut known = match KnownHosts::load(&known_path) {
        Ok(known) => known,
        Err(error) => return Report::failure(format!("{}: {error}", known_path.display())),
    };
    let state = exec.state_dir.clone().unwrap_or_else(default_state_dir);
    let timeout = Duration::from_secs(exec.timeout_seconds.max(1));
    let policy = config.deployment.known_hosts_policy;
    let mut lines = Vec::new();
    for plan in plans {
        let Some(host) = config.hosts.iter().find(|host| host.name == plan.host) else {
            return Report::failure(format!("host '{}' is not in hosts[]", plan.host));
        };
        let _lock = match HostLock::acquire(&state, &plan.host) {
            Ok(lock) => lock,
            Err(error) => return Report::failure(format!("{}: {error}", plan.host)),
        };
        let mut target = SshTarget::from_host(host);
        if crate::ssh::is_local_host(&target.address) && target.key_path.is_none() {
            target.address = format!("local://{}", target.address);
        }
        let sudo_password =
            crate::config_load::resolve_sudo_password(host, Some(secrets), &exec.sudo_password_env);
        let fresh_sudo_password = sudo_password.clone();
        let mut runner = match RemoteRunner::connect_with_policy(
            &target,
            &mut known,
            policy,
            sudo_password,
            |_, _| policy == pg_deploy_config::KnownHostsPolicy::Tofu,
        ) {
            Ok(runner) => runner,
            Err(error) => return Report::failure(format!("{}: {error}", plan.host)),
        };
        let is_local = target.is_local();
        let result = {
            let mut actuator = RemoteActuator::new(&mut runner);
            if is_local {
                apply_firewall(plan, &mut actuator, timeout)
            } else {
                apply_firewall_with_fresh_verify(
                    plan,
                    &mut actuator,
                    timeout,
                    false,
                    |_original, fresh_plan, cancel_cmd, verify_timeout| {
                        let mut fresh = RemoteRunner::connect_once(
                            &target,
                            &known,
                            fresh_sudo_password,
                            FRESH_VERIFY_CONNECT_TIMEOUT,
                        )
                        .map_err(|error| {
                            format!("fresh SSH connection after loading firewall failed: {error}")
                        })?;
                        let outcome = (|| {
                            let mut fresh_actuator = RemoteActuator::new(&mut fresh);
                            verify_firewall(fresh_plan, &mut fresh_actuator, verify_timeout)?;
                            expect_success(
                                &mut fresh_actuator,
                                cancel_cmd,
                                true,
                                verify_timeout,
                                "cancel the auto-revert",
                            )?;
                            // Re-check after cancelling in case the revert timer raced with stop.
                            verify_firewall(fresh_plan, &mut fresh_actuator, verify_timeout)?;
                            Ok(())
                        })();
                        let _ = fresh.close();
                        outcome
                    },
                )
            }
        };
        let _ = runner.close();
        match result {
            Ok(steps) => {
                if cli.json {
                    lines.push(
                        serde_json::to_string(&serde_json::json!({
                            "host": plan.host,
                            "steps": steps,
                        }))
                        .unwrap_or_else(|_| "{}".to_owned()),
                    );
                } else {
                    lines.push(format!(
                        "{}: loaded {} rule(s) and verified the table",
                        plan.host,
                        plan.rules.len()
                    ));
                }
            }
            Err(message) => {
                lines.push(format!("{}: {message}", plan.host));
                return Report {
                    exit: EXIT_FAILURE,
                    stdout: lines,
                    stderr: vec![format!("{}: {message}", plan.host)],
                };
            }
        }
    }
    Report::ok(lines)
}

/// Load one local host's ruleset with the auto-revert guard. Returns the steps that ran.
///
/// Remote hosts must use [`apply_firewall_with_fresh_verify`] so the revert timer is only cancelled
/// after a brand-new SSH connection succeeds under the loaded ruleset.
pub fn apply_firewall(
    plan: &FirewallPlan,
    actuator: &mut dyn Actuator,
    timeout: Duration,
) -> Result<Vec<String>, String> {
    apply_firewall_with_fresh_verify(
        plan,
        actuator,
        timeout,
        true,
        |act, fresh_plan, cancel_cmd, verify_timeout| {
            verify_firewall(fresh_plan, act, verify_timeout)?;
            expect_success(
                act,
                cancel_cmd,
                true,
                verify_timeout,
                "cancel the auto-revert",
            )?;
            Ok(())
        },
    )
}

/// Load one host's ruleset with a caller-IP pre-check and a post-load verification callback.
///
/// When `is_local` is `false`, this first checks `$SSH_CONNECTION` against the rendered ruleset
/// before modifying the host, then calls `verify_fresh` after `nft -f` so a remote operator can
/// prove a brand-new SSH connection passes the firewall (instead of riding `ct state established`)
/// before cancelling the auto-revert timer.
pub fn apply_firewall_with_fresh_verify<F>(
    plan: &FirewallPlan,
    actuator: &mut dyn Actuator,
    timeout: Duration,
    is_local: bool,
    verify_fresh: F,
) -> Result<Vec<String>, String>
where
    F: FnOnce(&mut dyn Actuator, &FirewallPlan, &str, Duration) -> Result<(), String>,
{
    let mut executed = Vec::new();
    let rules_path = format!("{FIREWALL_DIR}/firewall.nft");
    let revert_path = format!("{FIREWALL_DIR}/firewall-revert.sh");
    let previous_path = format!("{FIREWALL_DIR}/firewall.previous.nft");
    let fresh_timeout = timeout.min(FRESH_VERIFY_COMMAND_TIMEOUT);

    // `nft` must exist before anything else: a host without it is not a firewall target.
    let probe = actuator.exec("command -v nft >/dev/null 2>&1", true, timeout)?;
    if !probe.success() {
        return Err("nft is not installed; nothing was changed".to_owned());
    }
    executed.push("probe-nft".to_owned());

    // Fail closed before touching `/etc/pgctl` or `nftables` when OpenSSH reports a source IP or
    // destination port that the rendered ruleset would drop for new connections.
    if !is_local {
        let conn = actuator.exec("printf '%s' \"${SSH_CONNECTION:-}\"", false, fresh_timeout)?;
        if conn.success() {
            let raw = String::from_utf8_lossy(&conn.stdout);
            if let Some((client_ip, server_ip, server_port)) = parse_ssh_connection(&raw) {
                if !ssh_rule_allows_client(plan, server_port, client_ip, server_ip) {
                    return Err(format!(
                        "refusing to apply firewall on {}: current SSH connection from {client_ip} to port {server_port} is not allowed by the rendered ruleset (update SSH_ALLOWED_CIDRS / network.ssh_allowlist or hosts[].ssh_port first); nothing was changed",
                        plan.host
                    ));
                }
            }
        }
        executed.push("check-caller-ip".to_owned());
    }

    let prepare = format!("install -d -m 0700 {}", shell_quote(FIREWALL_DIR));
    expect_success(actuator, &prepare, true, timeout, "create /etc/pgctl")?;
    executed.push("prepare".to_owned());

    // Keep the live table (if any) and the revert script before the new ruleset can lock us out.
    let snapshot = format!(
        "nft list table inet pgctl > {} 2>/dev/null || true",
        shell_quote(&previous_path)
    );
    expect_success(
        actuator,
        &snapshot,
        true,
        timeout,
        "snapshot the live ruleset",
    )?;
    executed.push("snapshot".to_owned());

    let revert = format!(
        "#!/usr/bin/env bash\nset -euo pipefail\nnft delete table inet {FIREWALL_TABLE} 2>/dev/null || true\nif [ -s {previous} ]; then nft -f {previous}; fi\n",
        previous = shell_quote(&previous_path)
    );
    actuator.write_file(&revert_path, 0o700, revert.as_bytes())?;
    executed.push("write-revert".to_owned());

    actuator.write_file(&rules_path, 0o600, plan.ruleset.as_bytes())?;
    executed.push("write-ruleset".to_owned());

    // Syntax check before touching the live table.
    let check = format!("nft -c -f {}", shell_quote(&rules_path));
    expect_success(actuator, &check, true, timeout, "nft syntax check")?;
    executed.push("check".to_owned());

    let timer = shell_quote(&format!("{REVERT_UNIT}.timer"));
    let service = shell_quote(&format!("{REVERT_UNIT}.service"));
    let unit = shell_quote(REVERT_UNIT);
    let cancel = format!(
        "systemctl stop {timer} 2>/dev/null || true; systemctl reset-failed {service} 2>/dev/null || true"
    );
    let schedule = format!(
        "{cancel}; systemd-run --on-active={REVERT_SECONDS} --unit={unit} --collect {script}",
        script = shell_quote(&revert_path)
    );
    expect_success(
        actuator,
        &schedule,
        true,
        timeout,
        "schedule the auto-revert timer",
    )?;
    executed.push("schedule-revert".to_owned());

    let load = format!("nft -f {}", shell_quote(&rules_path));
    if let Err(message) = expect_success(actuator, &load, true, timeout, "load the ruleset") {
        return Err(revert_after_failure(
            actuator, &revert, &cancel, timeout, &message,
        ));
    }
    executed.push("load".to_owned());

    if let Err(message) = verify_fresh(actuator, plan, &cancel, fresh_timeout) {
        return Err(revert_after_failure(
            actuator, &revert, &cancel, timeout, &message,
        ));
    }
    executed.push(if is_local {
        "verify".to_owned()
    } else {
        "verify-fresh".to_owned()
    });
    executed.push("cancel-revert".to_owned());
    Ok(executed)
}

fn revert_after_failure(
    actuator: &mut dyn Actuator,
    revert: &str,
    cancel: &str,
    timeout: Duration,
    message: &str,
) -> String {
    let reverted = actuator
        .exec(revert, true, timeout)
        .is_ok_and(|out| out.success());
    if reverted {
        let _ = actuator.exec(cancel, true, timeout);
        format!("{message}; the previous ruleset was restored")
    } else {
        format!(
            "{message}; immediate revert failed, so the {REVERT_SECONDS}s auto-revert timer remains armed to restore the previous ruleset"
        )
    }
}

/// Parse OpenSSH `SSH_CONNECTION="<client_ip> <client_port> <server_ip> <server_port>"`.
fn parse_ssh_connection(raw: &str) -> Option<(IpAddr, IpAddr, u16)> {
    let mut parts = raw.split_whitespace();
    let client_ip = parts.next()?.parse::<IpAddr>().ok()?;
    let _client_port = parts.next()?;
    let server_ip = parts.next()?.parse::<IpAddr>().ok()?;
    let server_port = parts.next()?.parse::<u16>().ok()?;
    Some((client_ip, server_ip, server_port))
}

fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

fn cidr_contains(cidr: &str, ip: IpAddr) -> bool {
    let trimmed = cidr.trim();
    if trimmed.is_empty() {
        return false;
    }
    let normalized = normalize_ip(ip);
    let Some((addr_str, prefix_str)) = trimmed.split_once('/') else {
        return trimmed
            .parse::<IpAddr>()
            .ok()
            .is_some_and(|candidate| candidate == ip || normalize_ip(candidate) == normalized);
    };
    let Ok(prefix) = prefix_str.parse::<u8>() else {
        return false;
    };
    if let (Ok(net), IpAddr::V4(addr)) = (addr_str.parse::<Ipv4Addr>(), normalized) {
        if prefix > 32 {
            return false;
        }
        if prefix == 0 {
            return true;
        }
        let mask = (!0u32) << (32 - prefix);
        return (u32::from(addr) & mask) == (u32::from(net) & mask);
    }
    if let Ok(net) = addr_str.parse::<Ipv6Addr>() {
        if prefix > 128 {
            return false;
        }
        if let IpAddr::V6(addr) = ip {
            if prefix == 0 {
                return true;
            }
            let mask = (!0u128) << (128 - prefix);
            return (u128::from(addr) & mask) == (u128::from(net) & mask);
        }
    }
    false
}

/// True when the rendered firewall plan accepts a new TCP connection from `client_ip` to
/// `server_port` (matching either loopback rules or a TCP rule for `server_port`).
fn ssh_rule_allows_client(
    plan: &FirewallPlan,
    server_port: u16,
    client_ip: IpAddr,
    server_ip: IpAddr,
) -> bool {
    if normalize_ip(client_ip).is_loopback() && normalize_ip(server_ip).is_loopback() {
        return true;
    }
    plan.rules.iter().any(|rule| {
        rule.proto == Proto::Tcp
            && rule.port == server_port
            && (rule.from.is_empty() || rule.from.iter().any(|cidr| cidr_contains(cidr, client_ip)))
    })
}

/// Read the live table and compare it with the rendered plan.
pub fn verify_firewall(
    plan: &FirewallPlan,
    actuator: &mut dyn Actuator,
    timeout: Duration,
) -> Result<(), String> {
    let listing = actuator.exec("nft list table inet pgctl", true, timeout)?;
    if !listing.success() {
        return Err("table inet pgctl is not loaded".to_owned());
    }
    let text = String::from_utf8_lossy(&listing.stdout);
    if !text.contains(MANAGED_MARKER) {
        return Err("the live table is not pgctl-managed".to_owned());
    }
    let live = pg_deploy_plan::firewall::parse_rule_ports(&text);
    for rule in &plan.rules {
        if !live.contains(&(rule.proto, rule.port)) {
            return Err(format!(
                "{} dport {} is missing from the live table",
                rule.proto.as_str(),
                rule.port
            ));
        }
    }
    Ok(())
}

fn expect_success(
    actuator: &mut dyn Actuator,
    script: &str,
    privileged: bool,
    timeout: Duration,
    what: &str,
) -> Result<(), String> {
    let output = actuator.exec(script, privileged, timeout)?;
    if output.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let last = stderr.lines().last().unwrap_or("").trim();
    if last.is_empty() {
        Err(format!("{what} failed with status {}", output.status))
    } else {
        Err(format!(
            "{what} failed with status {}: {last}",
            output.status
        ))
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn default_known_hosts() -> PathBuf {
    std::env::var_os("PGCTL_KNOWN_HOSTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config/pgctl/known_hosts"))
}

fn default_state_dir() -> PathBuf {
    std::env::var_os("PGCTL_STATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/state/pgctl"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use pg_deploy_config::{Environment, Host, Role};
    use pg_deploy_plan::firewall::plan_firewall;
    use std::collections::BTreeMap;

    /// An in-memory host that answers nft/systemd commands deterministically.
    #[derive(Default)]
    struct FakeFirewall {
        files: BTreeMap<String, Vec<u8>>,
        commands: Vec<String>,
        nft_missing: bool,
        load_fails: bool,
        revert_fails: bool,
        ssh_connection: String,
        live: String,
    }

    impl Actuator for FakeFirewall {
        fn read_marker(&mut self, _path: &str) -> Result<String, String> {
            Ok(String::new())
        }

        fn write_file(&mut self, path: &str, _mode: u32, data: &[u8]) -> Result<(), String> {
            self.files.insert(path.to_owned(), data.to_vec());
            Ok(())
        }

        fn exec(
            &mut self,
            script: &str,
            _privileged: bool,
            _timeout: Duration,
        ) -> Result<crate::ssh::CommandOutput, String> {
            self.commands.push(script.to_owned());
            let mut status = 0;
            let mut stdout = Vec::new();
            if script.contains("SSH_CONNECTION") {
                stdout = self.ssh_connection.clone().into_bytes();
            } else if (script.contains("command -v nft") && self.nft_missing)
                || (script.starts_with("nft -f ") && self.load_fails)
                || (script.contains("firewall-revert.sh")
                    && !script.contains("systemd-run")
                    && self.revert_fails)
                || (script.starts_with("#!/usr/bin/env bash") && self.revert_fails)
            {
                status = 1;
            } else if script.starts_with("nft list table") {
                if self.live.is_empty() {
                    status = 1;
                } else {
                    stdout = self.live.clone().into_bytes();
                }
            }
            Ok(crate::ssh::CommandOutput {
                status,
                stdout,
                stderr: Vec::new(),
            })
        }
    }

    fn config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Test);
        config.hosts = vec![Host {
            name: "core-1".to_owned(),
            address: "127.0.0.1".to_owned(),
            roles: vec![Role::Core],
            private_ip: "10.0.0.11".to_owned(),
            ..Host::default()
        }];
        config.network.lan_allowlist = vec!["10.0.0.0/24".to_owned()];
        config
    }

    fn loaded(plan: &FirewallPlan) -> FakeFirewall {
        FakeFirewall {
            live: plan.ruleset.clone(),
            ..FakeFirewall::default()
        }
    }

    #[test]
    fn a_lockout_guard_is_scheduled_before_the_ruleset_is_loaded_verified_and_cancelled() {
        let plan = &plan_firewall(&config())[0];
        let mut host = loaded(plan);
        let steps = apply_firewall(plan, &mut host, Duration::from_secs(5)).expect("apply");
        assert_eq!(
            steps,
            vec![
                "probe-nft",
                "prepare",
                "snapshot",
                "write-revert",
                "write-ruleset",
                "check",
                "schedule-revert",
                "load",
                "verify",
                "cancel-revert"
            ]
        );
        let scheduled = host
            .commands
            .iter()
            .position(|command| command.contains("systemd-run"))
            .expect("systemd-run");
        let loaded_at = host
            .commands
            .iter()
            .position(|command| command.starts_with("nft -f "))
            .expect("nft -f");
        assert!(
            scheduled < loaded_at,
            "the guard must exist before the load"
        );
        assert!(host.files.contains_key("/etc/pgctl/firewall.nft"));
        let revert = String::from_utf8_lossy(
            host.files
                .get("/etc/pgctl/firewall-revert.sh")
                .expect("revert script"),
        );
        assert!(
            revert.starts_with("#!/usr/bin/env bash\n"),
            "revert script must start with a bash shebang for systemd-run: {revert}"
        );
        assert!(
            revert.contains("nft delete table inet pgctl"),
            "revert must replace (not append to) the live table: {revert}"
        );
        let ruleset =
            String::from_utf8_lossy(host.files.get("/etc/pgctl/firewall.nft").expect("ruleset"));
        assert!(
            ruleset.starts_with("table inet pgctl\ndelete table inet pgctl\n"),
            "load must be idempotent"
        );
    }

    #[test]
    fn a_missing_nft_fails_closed() {
        let plan = &plan_firewall(&config())[0];
        let mut host = FakeFirewall {
            nft_missing: true,
            ..FakeFirewall::default()
        };
        let error = apply_firewall(plan, &mut host, Duration::from_secs(5)).expect_err("refused");
        assert!(error.contains("nft is not installed"));
        assert!(host.files.is_empty());
        assert!(!host
            .commands
            .iter()
            .any(|command| command.starts_with("nft -f ")));
    }

    #[test]
    fn a_failed_load_runs_the_revert() {
        let plan = &plan_firewall(&config())[0];
        let mut host = FakeFirewall {
            load_fails: true,
            live: plan.ruleset.clone(),
            ..FakeFirewall::default()
        };
        let error = apply_firewall(plan, &mut host, Duration::from_secs(5)).expect_err("load");
        assert!(error.contains("previous ruleset was restored"), "{error}");
        assert!(
            host.commands
                .iter()
                .filter(|command| command.contains("firewall.previous.nft"))
                .count()
                >= 2
        );
    }

    #[test]
    fn verification_requires_the_marker_and_every_port() {
        let plan = &plan_firewall(&config())[0];
        let mut host = loaded(plan);
        verify_firewall(plan, &mut host, Duration::from_secs(5)).expect("verified");

        let mut missing = FakeFirewall {
            live: plan.ruleset.replace("tcp dport 22", "tcp dport 2222"),
            ..FakeFirewall::default()
        };
        let error =
            verify_firewall(plan, &mut missing, Duration::from_secs(5)).expect_err("missing");
        assert!(error.contains("dport 22"), "{error}");

        let mut unmanaged = FakeFirewall {
            live: "table inet pgctl {\n}\n".to_owned(),
            ..FakeFirewall::default()
        };
        let error =
            verify_firewall(plan, &mut unmanaged, Duration::from_secs(5)).expect_err("unmanaged");
        assert!(error.contains("not pgctl-managed"), "{error}");
    }

    #[test]
    fn remote_caller_ip_mismatch_fails_before_touching_the_host() {
        let mut cfg = config();
        cfg.network.ssh_allowlist = vec!["41.208.98.186/32".to_owned()];
        let plan = &plan_firewall(&cfg)[0];
        let mut host = FakeFirewall {
            ssh_connection: "102.38.0.134 54321 102.203.203.96 22".to_owned(),
            live: plan.ruleset.clone(),
            ..FakeFirewall::default()
        };
        let error = apply_firewall_with_fresh_verify(
            plan,
            &mut host,
            Duration::from_secs(5),
            false,
            |_act, _plan, _cancel, _timeout| panic!("must not reach fresh verification"),
        )
        .expect_err("must refuse mismatched caller IP");
        assert!(error.contains("102.38.0.134"), "{error}");
        assert!(error.contains("port 22"), "{error}");
        assert!(host.files.is_empty(), "must not write files on refusal");
        assert!(!host.commands.iter().any(|c| c.starts_with("nft -f ")));
        assert!(!host.commands.iter().any(|c| c.contains("systemd-run")));
    }

    #[test]
    fn remote_wrong_ssh_server_port_fails_before_touching_the_host() {
        let plan = &plan_firewall(&config())[0];
        let mut host = FakeFirewall {
            ssh_connection: "10.0.0.5 54321 10.0.0.11 2222".to_owned(),
            live: plan.ruleset.clone(),
            ..FakeFirewall::default()
        };
        let error = apply_firewall_with_fresh_verify(
            plan,
            &mut host,
            Duration::from_secs(5),
            false,
            |_act, _plan, _cancel, _timeout| panic!("must not reach fresh verification"),
        )
        .expect_err("must refuse uncovered SSH port");
        assert!(error.contains("port 2222"), "{error}");
        assert!(host.files.is_empty());
    }

    #[test]
    fn remote_apply_verifies_fresh_before_cancelling_revert() {
        let mut cfg = config();
        cfg.network.ssh_allowlist = vec!["41.208.98.186/32".to_owned()];
        let plan = &plan_firewall(&cfg)[0];
        let mut host = FakeFirewall {
            ssh_connection: "41.208.98.186 54321 102.203.203.96 22".to_owned(),
            live: plan.ruleset.clone(),
            ..FakeFirewall::default()
        };
        let mut fresh_called = false;
        let steps = apply_firewall_with_fresh_verify(
            plan,
            &mut host,
            Duration::from_secs(5),
            false,
            |act, p, cancel_cmd, timeout| {
                fresh_called = true;
                verify_firewall(p, act, timeout)?;
                expect_success(act, cancel_cmd, true, timeout, "cancel the auto-revert")?;
                verify_firewall(p, act, timeout)?;
                Ok(())
            },
        )
        .expect("remote apply");
        assert!(fresh_called);
        assert_eq!(
            steps,
            vec![
                "probe-nft",
                "check-caller-ip",
                "prepare",
                "snapshot",
                "write-revert",
                "write-ruleset",
                "check",
                "schedule-revert",
                "load",
                "verify-fresh",
                "cancel-revert"
            ]
        );
    }

    #[test]
    fn failed_fresh_verification_reverts_and_preserves_timer_when_revert_fails() {
        let mut cfg = config();
        cfg.network.ssh_allowlist = vec!["41.208.98.186/32".to_owned()];
        let plan = &plan_firewall(&cfg)[0];

        // Case A: immediate revert over original session succeeds -> restores and cancels timer.
        let mut restored = FakeFirewall {
            ssh_connection: "41.208.98.186 54321 102.203.203.96 22".to_owned(),
            live: plan.ruleset.clone(),
            ..FakeFirewall::default()
        };
        let error = apply_firewall_with_fresh_verify(
            plan,
            &mut restored,
            Duration::from_secs(5),
            false,
            |_act, _p, _cancel, _timeout| {
                Err("fresh SSH connection after loading firewall failed: timeout".to_owned())
            },
        )
        .expect_err("must fail when fresh SSH fails");
        assert!(error.contains("previous ruleset was restored"), "{error}");
        let load_idx = restored
            .commands
            .iter()
            .position(|c| c.starts_with("nft -f "))
            .expect("load");
        assert!(
            restored.commands[load_idx + 1..]
                .iter()
                .any(|c| c.starts_with("#!/usr/bin/env bash") && c.contains("nft delete table")),
            "must run revert after failed fresh verification"
        );
        assert!(
            restored.commands[load_idx + 1..]
                .iter()
                .any(|c| c.starts_with("systemctl stop") && !c.contains("systemd-run")),
            "must cancel timer after immediate revert succeeds"
        );

        // Case B: immediate revert also fails -> timer MUST stay armed.
        let mut stuck = FakeFirewall {
            ssh_connection: "41.208.98.186 54321 102.203.203.96 22".to_owned(),
            live: plan.ruleset.clone(),
            revert_fails: true,
            ..FakeFirewall::default()
        };
        let error = apply_firewall_with_fresh_verify(
            plan,
            &mut stuck,
            Duration::from_secs(5),
            false,
            |_act, _p, _cancel, _timeout| {
                Err("fresh SSH connection after loading firewall failed: timeout".to_owned())
            },
        )
        .expect_err("must fail when fresh SSH fails");
        assert!(error.contains("auto-revert timer remains armed"), "{error}");
        let load_idx = stuck
            .commands
            .iter()
            .position(|c| c.starts_with("nft -f "))
            .expect("load");
        assert!(
            !stuck.commands[load_idx + 1..]
                .iter()
                .any(|c| c.starts_with("systemctl stop") && !c.contains("systemd-run")),
            "must NOT cancel the revert timer if immediate revert failed"
        );
    }

    #[test]
    fn ssh_connection_and_cidr_matching_cover_ipv4_ipv6_and_mapped() {
        let mut cfg = config();
        cfg.network.ssh_allowlist = vec![
            "41.208.98.186/32".to_owned(),
            "2001:db8::/32".to_owned(),
            "10.20.0.0/16".to_owned(),
        ];
        let plan = &plan_firewall(&cfg)[0];
        let (ip, sip, port) =
            parse_ssh_connection("41.208.98.186 55000 102.203.203.96 22").expect("v4");
        assert!(ssh_rule_allows_client(plan, port, ip, sip));
        let (ip, sip, port) =
            parse_ssh_connection("::ffff:41.208.98.186 55000 ::ffff:102.203.203.96 22")
                .expect("mapped");
        assert!(ssh_rule_allows_client(plan, port, ip, sip));
        let (ip, sip, port) =
            parse_ssh_connection("102.38.0.134 55000 102.203.203.96 22").expect("blocked");
        assert!(!ssh_rule_allows_client(plan, port, ip, sip));
        let (ip, sip, port) =
            parse_ssh_connection("2001:db8::42 55000 2001:db8::1 22").expect("v6");
        assert!(ssh_rule_allows_client(plan, port, ip, sip));
        let (ip, sip, port) =
            parse_ssh_connection("2001:db9::1 55000 2001:db8::1 22").expect("v6 blocked");
        assert!(!ssh_rule_allows_client(plan, port, ip, sip));
        let (ip, sip, port) =
            parse_ssh_connection("127.0.0.1 55000 127.0.0.1 22").expect("loopback");
        assert!(ssh_rule_allows_client(plan, port, ip, sip));
        assert!(parse_ssh_connection("").is_none());
        assert!(parse_ssh_connection("not-an-ip 1 2 3").is_none());
        assert!(cidr_contains(
            "0.0.0.0/0",
            "102.38.0.134".parse().expect("ip")
        ));
        assert!(cidr_contains("::/0", "2001:db9::1".parse().expect("ip")));
        assert!(cidr_contains(
            "41.208.98.186",
            "41.208.98.186".parse().expect("ip")
        ));
        assert!(!cidr_contains(
            "41.208.98.186/33",
            "41.208.98.186".parse().expect("ip")
        ));
        assert!(!cidr_contains(
            "2001:db8::/129",
            "2001:db8::1".parse().expect("ip")
        ));
    }

    #[test]
    fn plan_output_is_json_and_deterministic() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.toml");
        std::fs::write(&path, toml::to_string_pretty(&config()).expect("toml")).expect("write");
        let first = crate::commands::execute(
            &crate::cli::Cli::try_parse_from([
                "pgctl",
                "firewall",
                "plan",
                "--file",
                path.to_str().unwrap_or_default(),
                "--json",
            ])
            .expect("cli"),
        );
        assert_eq!(first.exit, EXIT_OK, "{first:?}");
        assert!(first.stdout[0].contains("table inet pgctl"));
        let second = crate::commands::execute(
            &crate::cli::Cli::try_parse_from([
                "pgctl",
                "firewall",
                "plan",
                "--file",
                path.to_str().unwrap_or_default(),
                "--json",
            ])
            .expect("cli"),
        );
        assert_eq!(first.stdout, second.stdout);
    }
}
