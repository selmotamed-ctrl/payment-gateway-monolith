//! `pgctl firewall plan|apply|verify` — nftables with an auto-revert guard (D4-T03, S-SEC-17).
//!
//! `plan` renders the complete ruleset per host (pure). `apply --execute` loads it atomically with
//! `nft -f`, but first schedules a 60 s transient unit that restores the previous table (or deletes
//! ours) unless the operator's connection still proves the host reachable; the timer is cancelled
//! only after the ruleset is verified. `verify` re-reads the live table and compares the ports and
//! the `pgctl-managed` marker. Missing `nft` fails closed before anything is changed.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use pg_deploy_config::PgctlConfig;
use pg_deploy_plan::firewall::{plan_firewall, FirewallPlan, FIREWALL_TABLE, MANAGED_MARKER};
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
            apply_firewall(plan, &mut actuator, timeout)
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

/// Load one host's ruleset with the auto-revert guard. Returns the steps that ran.
pub fn apply_firewall(
    plan: &FirewallPlan,
    actuator: &mut dyn Actuator,
    timeout: Duration,
) -> Result<Vec<String>, String> {
    let mut executed = Vec::new();
    let rules_path = format!("{FIREWALL_DIR}/firewall.nft");
    let revert_path = format!("{FIREWALL_DIR}/firewall-revert.sh");
    let previous_path = format!("{FIREWALL_DIR}/firewall.previous.nft");

    // `nft` must exist before anything else: a host without it is not a firewall target.
    let probe = actuator.exec("command -v nft >/dev/null 2>&1", true, timeout)?;
    if !probe.success() {
        return Err("nft is not installed; nothing was changed".to_owned());
    }
    executed.push("probe-nft".to_owned());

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
    let schedule = format!(
        "systemctl stop {timer} 2>/dev/null || true; systemd-run --on-active={REVERT_SECONDS} --unit={unit} --collect {script}",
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
        let _ = actuator.exec(&revert, true, timeout);
        return Err(format!("{message}; the previous ruleset was restored"));
    }
    executed.push("load".to_owned());

    // The next command travelling over the same SSH connection proves we are still reachable.
    if let Err(message) = verify_firewall(plan, actuator, timeout) {
        let _ = actuator.exec(&revert, true, timeout);
        return Err(format!("{message}; the previous ruleset was restored"));
    }
    executed.push("verify".to_owned());

    let cancel = format!(
        "systemctl stop {timer} 2>/dev/null || true; systemctl reset-failed {service} 2>/dev/null || true"
    );
    expect_success(actuator, &cancel, true, timeout, "cancel the auto-revert")?;
    executed.push("cancel-revert".to_owned());
    Ok(executed)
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
            if (script.contains("command -v nft") && self.nft_missing)
                || (script.starts_with("nft -f ") && self.load_fails)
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
