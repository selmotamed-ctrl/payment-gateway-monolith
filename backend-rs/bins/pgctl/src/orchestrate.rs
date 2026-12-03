//! End-to-end 16-stage `.env`-driven orchestrator (`pgctl up`), fleet `status`, `logs`,
//! and guarded `destroy` (V3-8).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use pg_deploy_config::{Environment, Host, ImplKind, KnownHostsPolicy, Role};
use pg_deploy_plan::bootstrap::{
    ensure_host_directories_script, fresh_emptiness_probe_script, package_install_script,
    parse_fresh_emptiness_probe, pre_wipe_backup_and_reset_script, read_remote_state_script,
    sysctl_conf, uat_studio_unit, write_remote_state_script, RemoteDeployState,
};
use pg_deploy_plan::diff::ServiceView;
use pg_deploy_plan::mode::resolve_modes;
use pg_deploy_plan::resources::ResourcePlan;
use pg_deploy_plan::systemd::supports_handoff;
use pg_deploy_plan::telemetry::HostTelemetry;
use pg_deploy_plan::{verification_checks, WorkerTarget};
use serde::{Deserialize, Serialize};

use crate::build::{
    build_frontends, build_rust_release, find_repo_root, host_arch, package_portal_dist_tarball,
    resolve_strategy, EffectiveBuildStrategy,
};
use crate::cli::{
    Cli, DestroyArgs, FirewallApplyArgs, FirewallCommand, LogsArgs, PkiCommand, PkiInitArgs,
    PkiIssueArgs, ProvisionApplyArgs, ProvisionCommand, ProvisionExecArgs, ServiceCommand,
    ServiceInstallArgs, StatusArgs, UpArgs, WatchArgs,
};
use crate::commands::{Report, EXIT_OK, EXIT_PRECONDITION, EXIT_USAGE};
use crate::commands_ops::default_known_hosts;
use crate::config_load::load_deployment_source;
use crate::pki::issue::PkiPaths;
use crate::preflight::{evaluate_preflight, PreflightSeverity};
use crate::release::handoff::{execute_remote_handoff, prune_old_releases_script, HandoffPlan};
use crate::release::{build as build_release, BuildOptions};
use crate::ssh::transport::shell_quote;
use crate::ssh::{is_local_host, KnownHosts, RemoteRunner, SshTarget};
use crate::state::{ReleaseRecord, ReleaseState};
use crate::util;
use crate::watch::WatchPolicy;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct UpCheckpoints {
    completed: BTreeSet<String>,
    release_dir: Option<String>,
    archive_path: Option<String>,
    manifest_path: Option<String>,
}

impl UpCheckpoints {
    fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize checkpoints: {e}"))?;
        util::write_atomic(path, json.as_bytes(), 0o600)
            .map_err(|e| format!("write checkpoints: {e}"))
    }
}

fn synthetic_cli(base: &Cli, effective_config: &Path, json: bool) -> Cli {
    Cli {
        json,
        verbose: base.verbose,
        config: Some(effective_config.to_path_buf()),
        env: None,
        command: crate::cli::Command::Version,
    }
}

fn connect_host(
    host: &Host,
    known_hosts: &mut KnownHosts,
    sudo_password: Option<String>,
    policy: KnownHostsPolicy,
) -> Result<RemoteRunner, String> {
    let mut target = SshTarget::from_host(host);
    if is_local_host(&target.address) && target.key_path.is_none() {
        target.address = format!("local://{}", target.address);
    }
    RemoteRunner::connect_with_policy(&target, known_hosts, policy, sudo_password, |_, _| {
        policy == KnownHostsPolicy::Tofu
    })
    .map_err(|err| format!("connect {}: {err}", host.name))
}

fn exec_args(
    args: &UpArgs,
    secrets_path: Option<&Path>,
    known_hosts_path: &Path,
    state_dir: &Path,
) -> ProvisionExecArgs {
    ProvisionExecArgs {
        secrets: secrets_path.map(Path::to_path_buf),
        known_hosts: Some(known_hosts_path.to_path_buf()),
        state_dir: Some(state_dir.to_path_buf()),
        sudo_password_env: args.sudo_password_env.clone(),
        timeout_seconds: 900,
    }
}

fn should_skip(cp: &UpCheckpoints, resume: bool, stage: &str) -> bool {
    resume && cp.completed.contains(stage)
}

fn mark_done(cp: &mut UpCheckpoints, cp_path: &Path, stage: &str) -> Result<(), String> {
    cp.completed.insert(stage.to_owned());
    cp.save(cp_path)
}

/// Filter helpers for `--only` tier subsets and `--nodes` host selection.
#[must_use]
pub fn want_tier(only: &[String], aliases: &[&str]) -> bool {
    if only.is_empty() {
        return true;
    }
    only.iter()
        .any(|req| aliases.iter().any(|a| req.trim().eq_ignore_ascii_case(a)))
}

#[must_use]
pub fn host_selected(nodes: &[String], host_name: &str) -> bool {
    nodes.is_empty() || nodes.iter().any(|n| n.trim() == host_name)
}

fn run_parallel_hosts<T, F>(hosts: &[&Host], max_parallel: usize, f: F) -> Result<Vec<T>, String>
where
    T: Send,
    F: Fn(&Host) -> Result<T, String> + Sync,
{
    let concurrency = max_parallel.max(1);
    let mut results = Vec::with_capacity(hosts.len());
    for chunk in hosts.chunks(concurrency) {
        let mut chunk_outcomes: Vec<Result<T, String>> = std::thread::scope(|s| {
            let handles: Vec<_> = chunk.iter().map(|h| s.spawn(|| f(h))).collect();
            handles
                .into_iter()
                .map(|handle| {
                    handle
                        .join()
                        .unwrap_or_else(|_| Err("worker thread panicked".to_owned()))
                })
                .collect()
        });
        for item in chunk_outcomes.drain(..) {
            results.push(item?);
        }
    }
    Ok(results)
}

fn service_matches_only(only: &[String], svc_name: &str) -> bool {
    if only.is_empty() {
        return true;
    }
    if svc_name.starts_with("pg-core-sandbox") {
        return want_tier(only, &["sandbox", "core-sandbox", "compute"]);
    }
    if svc_name.starts_with("pg-core") {
        return want_tier(only, &["core", "compute"]);
    }
    if svc_name.starts_with("pg-admin") {
        return want_tier(only, &["admin", "edges", "portals", "compute"]);
    }
    if svc_name.starts_with("pg-merchant") {
        return want_tier(only, &["merchant", "edges", "portals", "compute"]);
    }
    if svc_name.starts_with("pg-checkout") {
        return want_tier(only, &["checkout", "edges", "portals", "compute"]);
    }
    if svc_name.starts_with("pg-fake-rails") {
        return want_tier(only, &["fake-rails", "compute"]);
    }
    if svc_name.starts_with("pg-backup-daemon") {
        return want_tier(only, &["backup", "backup-daemon"]);
    }
    if svc_name.starts_with("pg-object-storage-daemon") {
        return want_tier(only, &["object-storage"]);
    }
    true
}

/// Entrypoint for `pgctl up` — 16-stage end-to-end deployment orchestrator.
#[must_use]
pub fn run_up(cli: &Cli, args: &UpArgs) -> Report {
    let started = Instant::now();
    let mut log_lines: Vec<String> = Vec::new();

    if args.rotate_certs && (!args.only.is_empty() || !args.nodes.is_empty()) {
        return Report::usage("--rotate-certs cannot be combined with --only or --nodes");
    }

    // -------------------------------------------------------------------------
    // Stage 1: Load & Validate source (.env or pgctl.toml)
    // -------------------------------------------------------------------------
    let loaded = match load_deployment_source(cli, args.file.as_deref(), args.secrets.as_deref()) {
        Ok(loaded) => loaded,
        Err(err) => return err.into_report(),
    };

    if loaded.problems.iter().any(|p| p.is_error()) {
        return Report {
            exit: EXIT_USAGE,
            stdout: Vec::new(),
            stderr: loaded
                .problems
                .iter()
                .map(|p| format!("[{}] {}", p.code, p.message))
                .collect(),
        };
    }

    if let Err(err) = loaded.persist_generated_secrets() {
        return Report::failure(format!("persist auto-generated secrets: {err}"));
    }
    if let Err(err) = loaded.materialize_state() {
        return Report::failure(format!("materialize state dir: {err}"));
    }

    let effective_config_path = if loaded.is_env_source {
        loaded.state_root.join("compiled.pgctl.toml")
    } else {
        loaded.source_path.clone()
    };
    let effective_secrets_path = args.secrets.clone().or_else(|| {
        let state_secrets = loaded.state_root.join("secrets.env");
        state_secrets.is_file().then_some(state_secrets)
    });
    let cp_path = loaded.state_root.join("checkpoints.json");
    let effective_resume = args.resume && !args.no_resume;
    let mut cp = if effective_resume {
        UpCheckpoints::load(&cp_path)
    } else {
        UpCheckpoints::default()
    };

    let known_hosts_path = args.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let mut known_hosts = match KnownHosts::load(&known_hosts_path) {
        Ok(kh) => kh,
        Err(err) => {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![err.to_string()],
            }
        }
    };
    let sudo_password = std::env::var(&args.sudo_password_env)
        .ok()
        .filter(|v| !v.is_empty());

    let effective_policy = if args.accept_new_host_keys {
        KnownHostsPolicy::Tofu
    } else {
        loaded.config.deployment.known_hosts_policy
    };
    let max_parallel = usize::from(
        args.parallel
            .unwrap_or(loaded.config.deployment.parallel)
            .max(1),
    );
    let sub_cli = synthetic_cli(cli, &effective_config_path, false);
    let plan_data = pg_deploy_plan::plan(&loaded.config);
    log_lines.push(format!(
        "[1/16] loaded {} deployment ({} host(s), {} planned service(s))",
        loaded.config.deployment.environment.as_str(),
        loaded.config.hosts.len(),
        plan_data.services.len()
    ));

    // Persist auditable plan.json beside state dir.
    if let Ok(plan_json) = serde_json::to_string_pretty(&plan_data) {
        let _ = util::write_atomic(
            &loaded.state_root.join("plan.json"),
            plan_json.as_bytes(),
            0o600,
        );
    }

    // -------------------------------------------------------------------------
    // Stage 2: Deep Preflight (SSH connectivity, hardware telemetry, ports, secrets)
    // -------------------------------------------------------------------------
    let preflight = if args.skip_preflight {
        evaluate_preflight(
            &loaded,
            false,
            args.stop_unmanaged,
            Some(&known_hosts_path),
            &args.sudo_password_env,
        )
    } else {
        evaluate_preflight(
            &loaded,
            !args.offline,
            args.stop_unmanaged,
            Some(&known_hosts_path),
            &args.sudo_password_env,
        )
    };
    if preflight.error_count() > 0 {
        let mut stderr: Vec<String> = preflight
            .findings
            .iter()
            .filter(|f| f.severity == PreflightSeverity::Error)
            .map(|f| format!("[{}] {}@{}: {}", f.phase, f.code, f.host, f.message))
            .collect();
        if stderr.is_empty() {
            stderr.push("preflight check failed".to_owned());
        }
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: log_lines,
            stderr,
        };
    }
    log_lines.push(format!(
        "[2/16] preflight passed ({} finding(s), mode={})",
        preflight.findings.len(),
        if args.offline || args.skip_preflight {
            "offline"
        } else {
            "live"
        }
    ));
    if args.preflight_only {
        return Report::ok(log_lines);
    }

    // -------------------------------------------------------------------------
    // Stage 3: Mode Detection & Hardware Resource Allocation
    // -------------------------------------------------------------------------
    if args.force_fresh
        && loaded.config.deployment.environment == Environment::Production
        && !args.i_know_what_i_am_doing
    {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: log_lines,
            stderr: vec![
                "--force-fresh is refused when environment=production (pass --i-know-what-i-am-doing if intentional)"
                    .to_owned(),
            ],
        };
    }
    let mut mode_plan = resolve_modes(&loaded.config, &preflight.telemetry);
    if args.force_fresh || args.fresh || args.mode.as_deref() == Some("fresh") {
        mode_plan.fleet_mode = pg_deploy_plan::mode::ResolvedDeployMode::Fresh;
    } else if args.update || args.mode.as_deref() == Some("update") {
        mode_plan.fleet_mode = pg_deploy_plan::mode::ResolvedDeployMode::Update;
    }
    let resource_plan = ResourcePlan::compute(&loaded.config, &preflight.telemetry);
    if let Ok(rp_json) = serde_json::to_string_pretty(&resource_plan) {
        let _ = util::write_atomic(
            &loaded.state_root.join("resource-plan.json"),
            rp_json.as_bytes(),
            0o600,
        );
    }
    let storage_mode_str = mode_plan.fleet_mode.provision_mode().as_str();
    log_lines.push(format!(
        "[3/16] resolved modes (fleet={}, storage={storage_mode_str}, {} host allocation(s))",
        mode_plan.fleet_mode.as_str(),
        resource_plan.hosts.len()
    ));

    // -------------------------------------------------------------------------
    // Stage 4: Build Artifacts (Rust + optional Portals / UAT)
    // -------------------------------------------------------------------------
    let repo_root = find_repo_root(args.repo_root.as_deref()).ok();
    let mut bin_dir = args.bin_dir.clone();
    let mut built_portals = false;
    let mut built_uat = false;

    if !args.skip_build && !args.dry_run && !should_skip(&cp, effective_resume, "build") {
        let Some(repo) = repo_root.as_ref() else {
            return Report::failure(
                "could not locate workspace root (`backend-rs/Cargo.toml`); pass --repo-root or --skip-build --bin-dir <PATH>",
            );
        };
        let tel_refs: Vec<&HostTelemetry> = preflight.telemetry.values().collect();
        let strategy = resolve_strategy(loaded.config.deployment.build_strategy, &tel_refs);
        match strategy {
            EffectiveBuildStrategy::Local => {
                match build_rust_release(repo, args.bin_dir.as_deref(), false, true) {
                    Ok((dir, _rebuilt)) => {
                        bin_dir = Some(dir);
                    }
                    Err(err) => return Report::failure(format!("rust release build: {err}")),
                }
                let want_portals = args.with_portals
                    || want_tier(&args.only, &["portals", "admin", "merchant", "checkout"]);
                let want_uat = args.with_uat
                    || loaded.config.uat_studio.enabled
                    || want_tier(&args.only, &["uat-studio"]);
                if want_portals || want_uat {
                    let portal_dirs = if want_portals {
                        &[
                            "admin-front",
                            "merchant-front",
                            "checkout-front",
                            "fake-rails-front",
                        ][..]
                    } else {
                        &[]
                    };
                    match build_frontends(
                        repo,
                        &loaded.state_root.join("build-cache"),
                        portal_dirs,
                        want_uat,
                        args.rebuild,
                        false,
                    ) {
                        Ok((p_list, uat)) => {
                            built_portals = want_portals && !p_list.is_empty();
                            built_uat = uat;
                        }
                        Err(err) => return Report::failure(format!("frontend build: {err}")),
                    }
                }
            }
            EffectiveBuildStrategy::Remote => {
                log_lines.push(
                    "[4/16] build strategy=remote (using pre-built bin_dir / remote binaries)"
                        .to_owned(),
                );
            }
            EffectiveBuildStrategy::Skip => {
                log_lines.push("[4/16] build skipped per [build].strategy".to_owned());
            }
        }
        let _ = mark_done(&mut cp, &cp_path, "build");
    } else {
        log_lines.push(format!(
            "[4/16] build {}",
            if args.dry_run {
                "(dry-run)"
            } else {
                "skipped/resumed"
            }
        ));
    }

    let resolved_bin_dir = bin_dir.unwrap_or_else(|| {
        repo_root
            .as_ref()
            .map(|r| r.join("backend-rs/target/release"))
            .unwrap_or_else(|| PathBuf::from("backend-rs/target/release"))
    });

    // -------------------------------------------------------------------------
    // Stage 5: Internal PKI (Root/Intermediate CA + Leaf Issuance / Rotation)
    // -------------------------------------------------------------------------
    let pki_dir = util::expand_tilde(Path::new(&loaded.config.tls.pki_dir));
    if !args.dry_run && (!should_skip(&cp, effective_resume, "pki") || args.rotate_certs) {
        let pki_paths = PkiPaths::new(&pki_dir);
        if args.rotate_certs
            || !pki_paths.root_cert().is_file()
            || !pki_paths.intermediate_cert().is_file()
        {
            let r = crate::pki::commands::run(
                &sub_cli,
                &PkiCommand::Init(PkiInitArgs {
                    dir: Some(pki_dir.clone()),
                    root_days: 3650,
                    intermediate_days: 1095,
                    rotate: args.rotate_certs,
                    now: None,
                }),
            );
            if r.exit != EXIT_OK {
                return Report {
                    exit: r.exit,
                    stdout: log_lines,
                    stderr: r.stderr,
                };
            }
        }
        let r = crate::pki::commands::run(
            &sub_cli,
            &PkiCommand::Issue(PkiIssueArgs {
                dir: Some(pki_dir.clone()),
                file: Some(effective_config_path.clone()),
                name: None,
                cn: None,
                dns: Vec::new(),
                ip: Vec::new(),
                kind: None,
                days: None,
                force: args.rotate_certs,
            }),
        );
        if r.exit != EXIT_OK {
            return Report {
                exit: r.exit,
                stdout: log_lines,
                stderr: r.stderr,
            };
        }
        let _ = mark_done(&mut cp, &cp_path, "pki");
    }
    log_lines.push(format!(
        "[5/16] internal PKI ready at {}",
        pki_dir.display()
    ));

    // -------------------------------------------------------------------------
    // Stage 6 (local package preparation): Release Package + Rendered Manifest/Portals
    // -------------------------------------------------------------------------
    let version = loaded
        .config
        .deployment
        .release
        .clone()
        .unwrap_or_else(|| format!("v{}", env!("CARGO_PKG_VERSION")));
    let commit = std::env::var("GIT_COMMIT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "local".to_owned());
    let release_id = format!("{version}-{commit}");
    let releases_out = loaded.state_root.join("releases").join(&release_id);
    let remote_release_root = format!("/opt/pg/releases/{release_id}");

    if !args.dry_run && !should_skip(&cp, effective_resume, "release") {
        let missing_bins: Vec<_> = crate::release::build::RELEASE_BINARIES
            .iter()
            .filter(|b| !resolved_bin_dir.join(b).is_file())
            .copied()
            .collect();
        if !missing_bins.is_empty() {
            return Report::failure(format!(
                "missing compiled release binaries in {}: {}",
                resolved_bin_dir.display(),
                missing_bins.join(", ")
            ));
        }
        match build_release(&BuildOptions {
            out_dir: releases_out.clone(),
            bin_dir: resolved_bin_dir.clone(),
            version: version.clone(),
            commit: commit.clone(),
            target: format!("{}-linux", host_arch()),
            built_at_unix: util::now_unix(),
            config: Some(loaded.config.clone()),
            workers_target: WorkerTarget::Rs,
        }) {
            Ok(built) => {
                cp.archive_path = Some(built.archive.display().to_string());
                cp.manifest_path = Some(built.manifest_path.display().to_string());
                cp.release_dir = Some(remote_release_root.clone());
                let _ = mark_done(&mut cp, &cp_path, "release");
            }
            Err(err) => return Report::failure(format!("release package: {err}")),
        }
    }
    log_lines.push(format!("[6/16] release artifact prepared ({release_id})"));

    if args.dry_run {
        log_lines
            .push("[7-16/16] dry-run mode enabled: stopping before remote mutations".to_owned());
        log_lines.push(format!(
            "ready to deploy {} to {} host(s)",
            release_id,
            loaded.config.hosts.len()
        ));
        return Report::ok(log_lines);
    }

    let selected_hosts: Vec<&Host> = loaded
        .config
        .hosts
        .iter()
        .filter(|h| host_selected(&args.nodes, &h.name))
        .collect();
    let run_id = format!("run-{}", util::now_unix());

    // -------------------------------------------------------------------------
    // Host OS Bootstrap, Sysctl Tuning, Remote State Ledger & Fresh Emptiness Guard
    // -------------------------------------------------------------------------
    if !should_skip(&cp, effective_resume, "bootstrap") {
        let cfg_ref = &loaded.config;
        let telemetry_ref = &preflight.telemetry;
        let kh_ref = &known_hosts;
        let spw_ref = &sudo_password;
        let force_fresh = args.force_fresh;
        let is_fresh_mode = storage_mode_str == "fresh";
        let release_id_ref = &release_id;
        let run_id_ref = &run_id;

        if let Err(err) = run_parallel_hosts(&selected_hosts, max_parallel, |host| {
            let mut local_kh = kh_ref.clone();
            let mut runner = connect_host(host, &mut local_kh, spw_ref.clone(), effective_policy)?;
            let distro = telemetry_ref
                .get(&host.name)
                .map_or("debian", |t| t.distro.as_str());
            let pkg_script = package_install_script(
                distro,
                host,
                cfg_ref.certbot.auto_issue,
                cfg_ref.uat_studio.enabled,
            );
            let pkg_out = runner
                .run_privileged(&pkg_script, Duration::from_secs(300))
                .map_err(|e| format!("bootstrap packages on {}: {e}", host.name))?;
            if !pkg_out.success() {
                return Err(format!(
                    "package bootstrap on {} failed: {}",
                    host.name,
                    String::from_utf8_lossy(&pkg_out.stderr)
                ));
            }
            let has_db = host.has_role(Role::PgPrimary)
                || host.has_role(Role::PgReplica)
                || host.has_role(Role::AuditDb)
                || host.has_role(Role::LogDb);
            let sysctl_body = sysctl_conf(has_db);
            let dir_script =
                ensure_host_directories_script(cfg_ref.resources.sysctl_tuning, &sysctl_body);
            runner
                .run_privileged_checked(&dir_script, Duration::from_secs(30))
                .map_err(|e| format!("host dirs/sysctl on {}: {e}", host.name))?;

            if is_fresh_mode {
                let probe_script = fresh_emptiness_probe_script(cfg_ref);
                if let Ok(out) = runner.run_privileged(&probe_script, Duration::from_secs(30)) {
                    let report = parse_fresh_emptiness_probe(
                        &host.name,
                        &String::from_utf8_lossy(&out.stdout),
                    );
                    if report.has_existing_data() {
                        if !force_fresh {
                            let _ = runner.close();
                            return Err(format!(
                                "fresh deploy refused on {} with existing data ({}); re-run with --force-fresh to back up and reset",
                                host.name,
                                report.summary()
                            ));
                        }
                        let wipe_script =
                            pre_wipe_backup_and_reset_script(cfg_ref, host, util::now_unix());
                        runner
                            .run_privileged_checked(&wipe_script, Duration::from_secs(300))
                            .map_err(|e| format!("pre-wipe reset on {}: {e}", host.name))?;
                    }
                }
            }

            let prev_state: RemoteDeployState = runner
                .run_privileged(&read_remote_state_script(), Duration::from_secs(15))
                .ok()
                .and_then(|o| serde_json::from_slice(&o.stdout).ok())
                .unwrap_or(RemoteDeployState {
                    schema: 1,
                    deploy_name: cfg_ref.deployment.name.clone(),
                    ..RemoteDeployState::default()
                });
            let next_state = RemoteDeployState {
                schema: 1,
                deploy_name: cfg_ref.deployment.name.clone(),
                last_plan_fingerprint: release_id_ref.clone(),
                current_release: prev_state.current_release.clone(),
                previous_release: prev_state.previous_release.clone(),
                bootstrapped_at_unix: if prev_state.bootstrapped_at_unix == 0 {
                    util::now_unix()
                } else {
                    prev_state.bootstrapped_at_unix
                },
                completed_stages: prev_state.completed_stages,
                in_progress_run_id: Some(run_id_ref.clone()),
            };
            if let Ok(w_script) = write_remote_state_script(&next_state) {
                let _ = runner.run_privileged(&w_script, Duration::from_secs(15));
            }
            let _ = runner.close();
            Ok(())
        }) {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: log_lines,
                stderr: vec![err],
            };
        }
        let _ = mark_done(&mut cp, &cp_path, "bootstrap");
    }

    // -------------------------------------------------------------------------
    // Stage 7: Firewall (nftables with 60s auto-revert guard)
    // -------------------------------------------------------------------------
    let pexec = exec_args(
        args,
        effective_secrets_path.as_deref(),
        &known_hosts_path,
        &loaded.state_root,
    );
    if want_tier(&args.only, &["firewall"]) && !should_skip(&cp, effective_resume, "firewall") {
        let r = crate::commands_firewall::run(
            &sub_cli,
            &FirewallCommand::Apply(FirewallApplyArgs {
                file: Some(effective_config_path.clone()),
                execute: true,
                exec: pexec.clone(),
            }),
        );
        if r.exit != EXIT_OK {
            return Report {
                exit: r.exit,
                stdout: log_lines,
                stderr: r.stderr,
            };
        }
        let _ = mark_done(&mut cp, &cp_path, "firewall");
    }
    log_lines.push("[7/16] host bootstrap, sysctl & nftables firewall stage checked".to_owned());

    // -------------------------------------------------------------------------
    // Stage 8: Storage Provisioners (`--target all`, resolved fresh/update mode)
    // -------------------------------------------------------------------------
    if want_tier(
        &args.only,
        &["storage", "postgres", "pgbouncer", "redis", "audit-log"],
    ) && !should_skip(&cp, effective_resume, "storage")
    {
        let target = if want_tier(&args.only, &["storage"]) || args.only.is_empty() {
            "all"
        } else if args.only.iter().any(|o| o == "postgres") {
            "postgres"
        } else if args.only.iter().any(|o| o == "pgbouncer") {
            "pgbouncer"
        } else if args.only.iter().any(|o| o == "redis") {
            "redis"
        } else {
            "audit-log"
        };
        let r = crate::commands_provision::run(
            &sub_cli,
            &ProvisionCommand::Apply(ProvisionApplyArgs {
                file: Some(effective_config_path.clone()),
                target: target.to_owned(),
                mode: storage_mode_str.to_owned(),
                out: None,
                exec: pexec.clone(),
            }),
        );
        if r.exit != EXIT_OK {
            return Report {
                exit: r.exit,
                stdout: log_lines,
                stderr: r.stderr,
            };
        }
        let _ = mark_done(&mut cp, &cp_path, "storage");
    }
    log_lines.push(format!(
        "[8/16] storage tier stage checked (mode={storage_mode_str})"
    ));

    // -------------------------------------------------------------------------
    // Stage 9: Auxiliary Services (MinIO, Object Storage, Backup Daemon, Observability)
    // -------------------------------------------------------------------------
    if want_tier(
        &args.only,
        &[
            "minio",
            "object-storage",
            "backup",
            "backup-daemon",
            "observability",
        ],
    ) && !should_skip(&cp, effective_resume, "auxiliary")
    {
        let mut aux_targets: Vec<&str> = Vec::new();
        if want_tier(&args.only, &["minio"])
            && pg_deploy_plan::minio::plan_minio(
                &loaded.config,
                pg_deploy_plan::storage::ProvisionMode::Update,
            )
            .settings
            .as_ref()
            .is_some_and(|s| s.mode == pg_deploy_plan::minio::MinioMode::Managed)
        {
            aux_targets.push("minio");
        }
        if want_tier(&args.only, &["object-storage"])
            && loaded.config.services.object_storage.enabled
        {
            aux_targets.push("object-storage");
        }
        if want_tier(&args.only, &["backup", "backup-daemon"])
            && loaded.config.services.backup.enabled
        {
            aux_targets.push("backup-daemon");
        }
        if want_tier(&args.only, &["observability"]) && loaded.config.observability.enabled {
            aux_targets.push("observability");
        }
        for target in aux_targets {
            let r = crate::commands_provision::run(
                &sub_cli,
                &ProvisionCommand::Apply(ProvisionApplyArgs {
                    file: Some(effective_config_path.clone()),
                    target: target.to_owned(),
                    mode: storage_mode_str.to_owned(),
                    out: None,
                    exec: pexec.clone(),
                }),
            );
            if r.exit != EXIT_OK {
                return Report {
                    exit: r.exit,
                    stdout: log_lines,
                    stderr: r.stderr,
                };
            }
        }
        let _ = mark_done(&mut cp, &cp_path, "auxiliary");
    }
    log_lines.push("[9/16] auxiliary tiers converged".to_owned());

    // -------------------------------------------------------------------------
    // Stage 10: Parallel Streaming Binaries, Portal `dist/` Bundles & UAT Studio Upload
    // -------------------------------------------------------------------------
    if !should_skip(&cp, effective_resume, "upload") {
        let mut portal_archives: BTreeMap<String, PathBuf> = BTreeMap::new();
        if let Some(repo) = repo_root.as_ref() {
            if built_portals {
                for (short, dir_name) in [
                    ("admin", "admin-front"),
                    ("merchant", "merchant-front"),
                    ("checkout", "checkout-front"),
                    ("fake-rails", "fake-rails-front"),
                ] {
                    let rt_cfg = releases_out
                        .join("rendered/portals")
                        .join(short)
                        .join("runtime-config.js");
                    let tar_out = loaded.state_root.join(format!("portal-{short}.tar.zst"));
                    if let Ok(true) = package_portal_dist_tarball(
                        repo,
                        dir_name,
                        rt_cfg.is_file().then_some(rt_cfg.as_path()),
                        &tar_out,
                    ) {
                        portal_archives.insert(short.to_owned(), tar_out);
                    }
                }
            }
        }

        let mut rs_services_by_host: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for s in &plan_data.services {
            if s.impl_ == ImplKind::Rs && service_matches_only(&args.only, &s.name) {
                if let Some(bin) = pg_deploy_plan::systemd::binary_for(&s.name) {
                    rs_services_by_host
                        .entry(s.host.clone())
                        .or_default()
                        .push(bin.to_owned());
                }
            }
        }

        let kh_ref = &known_hosts;
        let spw_ref = &sudo_password;
        let bins_map = &rs_services_by_host;
        let portal_map = &portal_archives;
        let rbin = &resolved_bin_dir;
        let rel_root = &remote_release_root;
        let rel_out = &releases_out;
        let rel_id_str = &release_id;
        let cfg_ref = &loaded.config;

        if let Err(err) = run_parallel_hosts(&selected_hosts, max_parallel, |host| {
            let bins = bins_map.get(&host.name).map(Vec::as_slice).unwrap_or(&[]);
            let has_portal_role = host.roles.iter().any(|r| {
                matches!(
                    r,
                    Role::Admin | Role::Merchant | Role::Checkout | Role::FakeRails
                )
            });
            if bins.is_empty() && !(built_portals && has_portal_role) && !built_uat {
                return Ok(());
            }
            let mut local_kh = kh_ref.clone();
            let mut runner = connect_host(host, &mut local_kh, spw_ref.clone(), effective_policy)?;
            let prep_script = format!(
                "install -d -m 0755 {} {}/bin {}/portals",
                shell_quote(rel_root),
                shell_quote(rel_root),
                shell_quote(rel_root)
            );
            runner
                .run_privileged_checked(&prep_script, Duration::from_secs(30))
                .map_err(|e| format!("prepare release dir on {}: {e}", host.name))?;

            let mut unique_bins: BTreeSet<&str> = bins.iter().map(String::as_str).collect();
            if host.roles.contains(&Role::PgPrimary) && rbin.join("core-rs").is_file() {
                unique_bins.insert("core-rs");
            }
            for bin in unique_bins {
                let local_bin = rbin.join(bin);
                if !local_bin.is_file() {
                    continue;
                }
                let remote_bin = format!("{rel_root}/bin/{bin}");
                runner
                    .upload_file_streamed(&local_bin, &remote_bin, 0o755, 8 * 1024 * 1024)
                    .map_err(|e| format!("stream {bin} -> {}: {e}", host.name))?;
            }

            if built_portals && has_portal_role {
                for (short, role) in [
                    ("admin", Role::Admin),
                    ("merchant", Role::Merchant),
                    ("checkout", Role::Checkout),
                    ("fake-rails", Role::FakeRails),
                ] {
                    if !host.has_role(role) {
                        continue;
                    }
                    if let Some(local_tar) = portal_map.get(short) {
                        let remote_tar = format!("{rel_root}/portals/{short}.tar.zst");
                        let unpack_dir =
                            format!("/var/www/pg-{short}/releases/{rel_id_str}/{short}-front/dist");
                        let current_link = format!("/var/www/pg-{short}/current");
                        runner
                            .upload_file_streamed(local_tar, &remote_tar, 0o644, 4 * 1024 * 1024)
                            .map_err(|e| format!("stream portal {short} -> {}: {e}", host.name))?;
                        let extract = format!(
                            "set -e\n\
                             install -d -m 0755 {} /var/www/{short}\n\
                             tar --zstd -xf {} -C {}\n\
                             ln -sfn {} {}\n\
                             ln -sfn {}/runtime-config.js /var/www/{short}/runtime-config.js\n",
                            shell_quote(&unpack_dir),
                            shell_quote(&remote_tar),
                            shell_quote(&unpack_dir),
                            shell_quote(&unpack_dir),
                            shell_quote(&current_link),
                            shell_quote(&unpack_dir),
                        );
                        runner
                            .run_privileged_checked(&extract, Duration::from_secs(60))
                            .map_err(|e| format!("unpack portal {short} on {}: {e}", host.name))?;
                    } else {
                        let rt_cfg = rel_out
                            .join("rendered/portals")
                            .join(short)
                            .join("runtime-config.js");
                        if rt_cfg.is_file() {
                            let remote_rt = format!("/var/www/{short}/runtime-config.js");
                            let _ = runner.run_privileged(
                                &format!("install -d -m 0755 /var/www/{short}"),
                                Duration::from_secs(15),
                            );
                            let _ = runner.upload_file_streamed(
                                &rt_cfg,
                                &remote_rt,
                                0o644,
                                4 * 1024 * 1024,
                            );
                        }
                    }
                }
            }

            if let Some(uat_unit) = uat_studio_unit(cfg_ref) {
                if cfg_ref.uat_studio.host.as_deref() == Some(host.name.as_str())
                    || host.has_role(Role::Core)
                {
                    let _ = runner.upload(
                        "/etc/systemd/system/pg-uat-studio.service",
                        0o644,
                        uat_unit.as_bytes(),
                    );
                    let _ = runner.run_privileged(
                        "id -u pguat >/dev/null 2>&1 || useradd --system --home-dir /nonexistent --shell /usr/sbin/nologin pguat",
                        Duration::from_secs(15),
                    );
                }
            }
            let _ = runner.close();
            Ok(())
        }) {
            return Report::failure(err);
        }
        let _ = mark_done(&mut cp, &cp_path, "upload");
    }
    log_lines.push(format!(
        "[10/16] streamed binaries & portal bundles in parallel to {} host(s)",
        selected_hosts.len()
    ));

    // -------------------------------------------------------------------------
    // Stage 11: Service Accounts, Non-Secret `config.env`, Systemd Units & `LoadCredential`
    // -------------------------------------------------------------------------
    if !should_skip(&cp, effective_resume, "services") {
        for svc in plan_data.services.iter().filter(|s| {
            s.impl_ == ImplKind::Rs
                && host_selected(&args.nodes, &s.host)
                && service_matches_only(&args.only, &s.name)
        }) {
            let r = crate::commands_ops::run_service(
                &sub_cli,
                &ServiceCommand::Install(ServiceInstallArgs {
                    file: Some(effective_config_path.clone()),
                    name: svc.name.clone(),
                    execute: true,
                    known_hosts: Some(known_hosts_path.clone()),
                    state_dir: Some(loaded.state_root.clone()),
                    sudo_password_env: args.sudo_password_env.clone(),
                    secrets: effective_secrets_path.clone(),
                }),
            );
            if r.exit != EXIT_OK {
                return Report {
                    exit: r.exit,
                    stdout: log_lines,
                    stderr: r.stderr,
                };
            }
        }
        let _ = mark_done(&mut cp, &cp_path, "services");
    }
    log_lines.push(
        "[11/16] service accounts, config.env, systemd units & credentials installed".to_owned(),
    );

    // -------------------------------------------------------------------------
    // Stage 12: Pre-Migration Safety Backup & Multi-DB `core-rs migrate deploy`
    // -------------------------------------------------------------------------
    if want_tier(&args.only, &["core", "storage", "migrate"])
        && !should_skip(&cp, effective_resume, "migrate")
    {
        if let Some(core_host) = loaded
            .config
            .hosts
            .iter()
            .find(|h| h.roles.contains(&Role::Core) && host_selected(&args.nodes, &h.name))
        {
            let mut runner = match connect_host(
                core_host,
                &mut known_hosts,
                sudo_password.clone(),
                effective_policy,
            ) {
                Ok(r) => r,
                Err(err) => return Report::failure(err),
            };
            // Pre-migration safety backup trigger when updating with backup-daemon enabled.
            if storage_mode_str == "update" && loaded.config.services.backup.enabled {
                let b_port = loaded.config.services.backup.port;
                let backup_trigger = format!(
                    "if [ -f /etc/pg/credentials/pg-core-back/internal-ca.crt ]; then \
                       curl -fsS --max-time 60 --cacert /etc/pg/credentials/pg-core-back/internal-ca.crt \
                       -X POST -H 'Idempotency-Key: pre-migrate-{}' https://127.0.0.1:{b_port}/v1/backups/trigger >/dev/null 2>&1 || true; \
                     fi",
                    util::now_unix()
                );
                let _ = runner.run_privileged(&backup_trigger, Duration::from_secs(70));
            }
            let audit_cmd = if !loaded.config.audit_database.name.trim().is_empty() {
                format!(
                    "; if [ -n \"${{AUDIT_DATABASE_URL:-}}\" ]; then {}/bin/core-rs migrate audit deploy; fi",
                    shell_quote(&remote_release_root)
                )
            } else {
                String::new()
            };
            let log_cmd = if !loaded.config.log_database.name.trim().is_empty() {
                format!(
                    "; if [ -n \"${{LOG_DATABASE_URL:-}}\" ]; then {}/bin/core-rs migrate log deploy; fi",
                    shell_quote(&remote_release_root)
                )
            } else {
                String::new()
            };
            let sandbox_cmd = if loaded.config.sandbox.enabled {
                format!(
                    "; if [ -f /etc/pg/pg-core-sandbox/config.env ]; then (set -a; . /etc/pg/pg-core-sandbox/config.env; set +a; {}/bin/core-rs migrate deploy && {}/bin/core-rs seed base); fi",
                    shell_quote(&remote_release_root),
                    shell_quote(&remote_release_root),
                )
            } else {
                String::new()
            };
            let script = format!(
                "set -e; set -a; [ -f /etc/pg/pg-core-back/config.env ] && . /etc/pg/pg-core-back/config.env; set +a; \
                 ln -sfn {} /opt/pg/current; \
                 {}/bin/core-rs migrate deploy{audit_cmd}{log_cmd}{sandbox_cmd}",
                shell_quote(&remote_release_root),
                shell_quote(&remote_release_root),
            );
            let out = match runner.run_privileged(&script, Duration::from_secs(300)) {
                Ok(out) => out,
                Err(err) => return Report::failure(format!("migrate deploy: {err}")),
            };
            if !out.success() {
                let _ = runner.close();
                let stderr = String::from_utf8_lossy(&out.stderr);
                return Report::failure(format!(
                    "core-rs migrate deploy failed on {}: {stderr}",
                    core_host.name
                ));
            }

            // Stage 13 (co-located idempotent data bootstrapping on primary core host):
            let mut bootstrap_cmds = Vec::new();
            if storage_mode_str == "fresh" || loaded.config.seed.run_base {
                bootstrap_cmds.push(format!(
                    "{}/bin/core-rs seed base || true",
                    shell_quote(&remote_release_root)
                ));
            }
            if storage_mode_str == "fresh" && loaded.config.communication.bootstrap_enabled {
                bootstrap_cmds.push(format!(
                    "{}/bin/core-rs comms bootstrap || true",
                    shell_quote(&remote_release_root)
                ));
            }
            if let Some(email) = loaded.config.admin_bootstrap.email.as_deref() {
                bootstrap_cmds.push(format!(
                    "{}/bin/core-rs admin create --email {} || true",
                    shell_quote(&remote_release_root),
                    shell_quote(email)
                ));
            }
            if loaded.config.admin_bootstrap.create_dev_users
                && loaded.config.deployment.environment != Environment::Production
            {
                bootstrap_cmds.push(format!(
                    "{}/bin/core-rs admin dev-users || true",
                    shell_quote(&remote_release_root)
                ));
            }
            if loaded.config.services.fake_rails.enabled && loaded.config.seed.fake_rails_blueprints
            {
                bootstrap_cmds.push(format!(
                    "{}/bin/core-rs seed fake-rails || true",
                    shell_quote(&remote_release_root)
                ));
            }
            if loaded.config.deployment.environment != Environment::Production
                && loaded.config.seed.run_synthetic
            {
                bootstrap_cmds.push(format!(
                    "{}/bin/core-rs seed synthetic || true",
                    shell_quote(&remote_release_root)
                ));
            }
            if !bootstrap_cmds.is_empty() {
                let bs_script = format!(
                    "set -a; [ -f /etc/pg/pg-core-back/config.env ] && . /etc/pg/pg-core-back/config.env; set +a; {}",
                    bootstrap_cmds.join("; ")
                );
                let _ = runner.run_privileged(&bs_script, Duration::from_secs(120));
            }
            if loaded.config.sandbox.enabled && loaded.config.sandbox.auto_sync_on_deploy {
                if let (Ok(live_url), Ok(sandbox_url)) = (
                    std::env::var("LIVE_DATABASE_URL").or_else(|_| std::env::var("DATABASE_URL")),
                    std::env::var("SANDBOX_DATABASE_URL"),
                ) {
                    if !live_url.trim().is_empty() && !sandbox_url.trim().is_empty() {
                        let plan = pg_config::plan_sandbox_sync(&[], false);
                        if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                        {
                            match rt.block_on(crate::sandbox_sync::execute(
                                &live_url,
                                &sandbox_url,
                                &plan,
                            )) {
                                Ok(sum) => {
                                    let rows: u64 = sum.tables.iter().map(|t| t.rows).sum();
                                    log_lines.push(format!(
                                        "  sandbox sync: merged {} rows across {} table(s)",
                                        rows,
                                        sum.tables.len()
                                    ));
                                }
                                Err(err) => {
                                    log_lines.push(format!("  sandbox sync skipped/warn: {err}"))
                                }
                            }
                        }
                    }
                }
            }
            let _ = runner.close();
        }
        let _ = mark_done(&mut cp, &cp_path, "migrate");
    }
    log_lines.push("[12/16] database migrations & idempotent data bootstrap applied".to_owned());

    // -------------------------------------------------------------------------
    // Stage 13: Nginx Edge Vhosts & ACME HTTP-01 TLS
    // -------------------------------------------------------------------------
    if want_tier(
        &args.only,
        &["nginx", "admin", "merchant", "checkout", "portals"],
    ) && !should_skip(&cp, effective_resume, "nginx")
        && loaded.config.hosts.iter().any(|h| {
            host_selected(&args.nodes, &h.name)
                && h.roles
                    .iter()
                    .any(|r| matches!(r, Role::Admin | Role::Merchant | Role::Checkout))
        })
    {
        let r = crate::commands_provision::run(
            &sub_cli,
            &ProvisionCommand::Apply(ProvisionApplyArgs {
                file: Some(effective_config_path.clone()),
                target: "nginx".to_owned(),
                mode: storage_mode_str.to_owned(),
                out: None,
                exec: pexec.clone(),
            }),
        );
        if r.exit != EXIT_OK {
            return Report {
                exit: r.exit,
                stdout: log_lines,
                stderr: r.stderr,
            };
        }
        let _ = mark_done(&mut cp, &cp_path, "nginx");
    }
    log_lines.push("[13/16] nginx reverse proxies & TLS certificates converged".to_owned());

    // -------------------------------------------------------------------------
    // Stage 14: Rolling Batch Remote `SO_REUSEPORT` Handoff, Release Pruning & State Update
    // -------------------------------------------------------------------------
    if !should_skip(&cp, effective_resume, "handoff") {
        let mut by_host: BTreeMap<String, Vec<HandoffPlan>> = BTreeMap::new();
        for svc in &plan_data.services {
            if svc.impl_ == ImplKind::Rs
                && supports_handoff(&svc.name)
                && host_selected(&args.nodes, &svc.host)
                && service_matches_only(&args.only, &svc.name)
            {
                let view = ServiceView {
                    name: svc.name.clone(),
                    host: svc.host.clone(),
                    port: svc.port,
                    implementation: svc.impl_,
                    replicas: svc.replicas,
                    systemd_unit: svc.systemd_unit.clone(),
                };
                match HandoffPlan::new(&view, &release_id, None, "up") {
                    Ok(hp) => by_host.entry(svc.host.clone()).or_default().push(hp),
                    Err(err) => {
                        return Report::failure(format!("handoff plan {}: {err}", svc.name))
                    }
                }
            }
        }
        let batch_size = usize::from(
            args.rolling_batch
                .unwrap_or(loaded.config.deployment.rolling_batch_size)
                .max(1),
        );
        let kh_ref = &known_hosts;
        let spw_ref = &sudo_password;
        let plans_map = &by_host;
        let keep = loaded.config.deployment.keep_releases.max(1);
        let cfg_ref = &loaded.config;
        let rel_id_ref = &release_id;

        if let Err(err) = run_parallel_hosts(&selected_hosts, batch_size, |host| {
            let mut local_kh = kh_ref.clone();
            let mut runner = connect_host(host, &mut local_kh, spw_ref.clone(), effective_policy)?;
            if let Some(plans) = plans_map.get(&host.name) {
                for hp in plans {
                    execute_remote_handoff(&mut runner, hp, "/opt/pg/releases", "/opt/pg/services")
                        .map_err(|err| format!("handoff {}@{}: {err}", hp.service, host.name))?;
                }
            }
            let prune_script =
                prune_old_releases_script("/opt/pg/releases", "/opt/pg/services", keep);
            let _ = runner.run_privileged(&prune_script, Duration::from_secs(30));

            let prev_state: RemoteDeployState = runner
                .run_privileged(&read_remote_state_script(), Duration::from_secs(15))
                .ok()
                .and_then(|o| serde_json::from_slice(&o.stdout).ok())
                .unwrap_or_default();
            let next_state = RemoteDeployState {
                schema: 1,
                deploy_name: cfg_ref.deployment.name.clone(),
                last_plan_fingerprint: rel_id_ref.clone(),
                previous_release: prev_state.current_release.clone(),
                current_release: Some(rel_id_ref.clone()),
                bootstrapped_at_unix: if prev_state.bootstrapped_at_unix == 0 {
                    util::now_unix()
                } else {
                    prev_state.bootstrapped_at_unix
                },
                completed_stages: vec![
                    "bootstrap".to_owned(),
                    "storage".to_owned(),
                    "migrate".to_owned(),
                    "services".to_owned(),
                    "handoff".to_owned(),
                ],
                in_progress_run_id: None,
            };
            if let Ok(w_script) = write_remote_state_script(&next_state) {
                let _ = runner.run_privileged(&w_script, Duration::from_secs(15));
            }
            let _ = runner.close();
            Ok(())
        }) {
            return Report::failure(err);
        }

        let state_path = ReleaseState::default_path();
        if let Ok(mut state) = ReleaseState::load(&state_path) {
            state.record(ReleaseRecord {
                version: version.clone(),
                commit: commit.clone(),
                archive: cp.archive_path.clone().unwrap_or_default(),
                manifest: cp.manifest_path.clone().unwrap_or_default(),
                installed_at_unix: util::now_unix(),
                schema_min: None,
                schema_max: None,
            });
            let _ = state.save(&state_path);
        }
        let _ = mark_done(&mut cp, &cp_path, "handoff");
    }
    log_lines.push(
        "[14/16] zero-downtime SO_REUSEPORT rolling handoff complete & old releases pruned"
            .to_owned(),
    );

    // -------------------------------------------------------------------------
    // Stage 15: Cross-Host Health & mTLS Verification
    // -------------------------------------------------------------------------
    if !args.skip_verify {
        let checks: Vec<_> = verification_checks(&plan_data)
            .into_iter()
            .filter(|c| host_selected(&args.nodes, &c.host))
            .collect();
        let verify_report = match crate::commands_verify::verify_fleet(
            &loaded.config,
            &plan_data,
            &checks,
            &mut known_hosts,
            &args.sudo_password_env,
            true,
        ) {
            Ok(report) => report,
            Err(err) => return Report::failure(format!("verify stage: {err}")),
        };
        if verify_report.failed > 0 {
            let mut stderr = vec![format!(
                "verification failed ({}/{} passed, {} failed)",
                verify_report.passed, verify_report.total, verify_report.failed
            )];
            for outcome in verify_report.outcomes.iter().filter(|o| !o.ok) {
                stderr.push(format!(
                    "  FAIL {}@{}: {}",
                    outcome.name, outcome.host, outcome.detail
                ));
            }
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: log_lines,
                stderr,
            };
        }
        log_lines.push(format!(
            "[15/16] fleet verify passed ({}/{} checks)",
            verify_report.passed, verify_report.total
        ));
    } else {
        log_lines.push("[15/16] fleet verify skipped (--skip-verify)".to_owned());
    }

    // -------------------------------------------------------------------------
    // Stage 16: Post-Deploy Live Watch Window + Auto-Rollback Gate (Exit 4/5)
    // -------------------------------------------------------------------------
    let watch_policy = WatchPolicy::from_settings(&loaded.config.deployment.watch);
    let should_watch = !args.skip_watch && (args.watch || watch_policy.window_seconds > 0);
    if should_watch {
        let watch_args = WatchArgs {
            file: Some(effective_config_path),
            samples: None,
            live: true,
            interval_secs: 10,
            state: None,
            known_hosts: Some(known_hosts_path),
            secrets: effective_secrets_path,
            sudo_password_env: args.sudo_password_env.clone(),
            now: None,
        };
        let wr = crate::commands_release::run_live_watch(
            &sub_cli,
            &watch_args,
            &loaded.config,
            &watch_policy,
        );
        if wr.exit != EXIT_OK {
            log_lines.extend(wr.stdout);
            return Report {
                exit: wr.exit,
                stdout: log_lines,
                stderr: wr.stderr,
            };
        }
        log_lines.push(format!(
            "[16/16] watch window passed ({} min cleanly observed)",
            loaded.config.deployment.watch.window_minutes
        ));
    } else {
        log_lines.push("[16/16] watch window skipped".to_owned());
    }

    let admin_domain = loaded
        .config
        .services
        .edges
        .admin
        .domain
        .as_deref()
        .or(loaded.config.services.edges.admin.public_host.as_deref())
        .unwrap_or("admin.local");
    let merchant_domain = loaded
        .config
        .services
        .edges
        .merchant
        .public_host
        .as_deref()
        .unwrap_or("merchant.local");
    let checkout_domain = loaded
        .config
        .services
        .edges
        .checkout
        .public_host
        .as_deref()
        .unwrap_or("checkout.local");

    log_lines.push(format!(
        "DONE: deployed {} ({}) across {} host(s) in {}s | admin=https://{} merchant=https://{} checkout=https://{}",
        release_id,
        mode_plan.fleet_mode.as_str(),
        selected_hosts.len(),
        started.elapsed().as_secs(),
        admin_domain,
        merchant_domain,
        checkout_domain,
    ));

    Report::ok(log_lines)
}

/// Entrypoint for `pgctl status` — fleet-wide systemd, symlink, and DB/Redis status.
#[must_use]
pub fn run_status(cli: &Cli, args: &StatusArgs) -> Report {
    let loaded = match load_deployment_source(cli, args.file.as_deref(), args.secrets.as_deref()) {
        Ok(loaded) => loaded,
        Err(err) => return err.into_report(),
    };
    let plan_data = pg_deploy_plan::plan(&loaded.config);
    let known_hosts_path = args.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let mut known_hosts = match KnownHosts::load(&known_hosts_path) {
        Ok(kh) => kh,
        Err(err) => return Report::failure(err.to_string()),
    };
    let sudo_password = std::env::var(&args.sudo_password_env)
        .ok()
        .filter(|v| !v.is_empty());
    let policy = loaded.config.deployment.known_hosts_policy;

    let mut host_rows = Vec::new();
    for host in &loaded.config.hosts {
        if args.host.as_deref().is_some_and(|h| h != host.name) {
            continue;
        }
        let units: Vec<String> = plan_data
            .services
            .iter()
            .filter(|s| s.host == host.name)
            .map(|s| s.systemd_unit.clone())
            .collect();
        let mut runner = match connect_host(host, &mut known_hosts, sudo_password.clone(), policy) {
            Ok(r) => r,
            Err(err) => {
                host_rows.push(serde_json::json!({
                    "host": host.name,
                    "reachable": false,
                    "error": err,
                }));
                continue;
            }
        };
        let unit_args = units
            .iter()
            .map(|u| shell_quote(u))
            .collect::<Vec<_>>()
            .join(" ");
        let script = format!(
            "echo \"RELEASE=$(readlink -f /opt/pg/current 2>/dev/null || echo none)\"; \
             for u in {unit_args}; do printf '%s=%s\\n' \"$u\" \"$(systemctl is-active \"$u\" 2>/dev/null || echo inactive)\"; done"
        );
        let out = runner.run_script(&script, Duration::from_secs(15));
        let _ = runner.close();
        match out {
            Ok(o) => {
                let stdout = String::from_utf8_lossy(&o.stdout);
                let mut current_release = "none".to_owned();
                let mut svc_states = BTreeMap::new();
                for line in stdout.lines() {
                    if let Some(rel) = line.strip_prefix("RELEASE=") {
                        current_release = rel.to_owned();
                    } else if let Some((u, st)) = line.split_once('=') {
                        svc_states.insert(u.to_owned(), st.to_owned());
                    }
                }
                host_rows.push(serde_json::json!({
                    "host": host.name,
                    "address": host.address,
                    "reachable": true,
                    "current_release": current_release,
                    "services": svc_states,
                }));
            }
            Err(err) => {
                host_rows.push(serde_json::json!({
                    "host": host.name,
                    "reachable": false,
                    "error": err.to_string(),
                }));
            }
        }
    }

    if cli.json {
        return Report::ok(vec![
            serde_json::to_string_pretty(&host_rows).unwrap_or_default()
        ]);
    }
    let mut lines = Vec::new();
    for row in &host_rows {
        let name = row["host"].as_str().unwrap_or("-");
        if row["reachable"].as_bool() != Some(true) {
            lines.push(format!("{name}: UNREACHABLE ({})", row["error"]));
            continue;
        }
        let rel = row["current_release"].as_str().unwrap_or("none");
        let mut active = 0usize;
        let mut total = 0usize;
        if let Some(map) = row["services"].as_object() {
            total = map.len();
            active = map
                .values()
                .filter(|v| v.as_str() == Some("active"))
                .count();
        }
        lines.push(format!(
            "{name}: active {active}/{total} units | current={rel}"
        ));
    }
    Report::ok(lines)
}

/// Entrypoint for `pgctl logs` — fetch/tail systemd journal logs over SSH.
#[must_use]
pub fn run_logs(cli: &Cli, args: &LogsArgs) -> Report {
    let loaded = match load_deployment_source(cli, args.file.as_deref(), args.secrets.as_deref()) {
        Ok(loaded) => loaded,
        Err(err) => return err.into_report(),
    };
    let host = match &args.host {
        Some(h) => loaded.config.hosts.iter().find(|x| &x.name == h),
        None => loaded.config.hosts.first(),
    };
    let Some(host) = host else {
        return Report::failure("matching host not found in configuration");
    };
    let known_hosts_path = args.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let mut known_hosts = match KnownHosts::load(&known_hosts_path) {
        Ok(kh) => kh,
        Err(err) => return Report::failure(err.to_string()),
    };
    let sudo_password = std::env::var(&args.sudo_password_env)
        .ok()
        .filter(|v| !v.is_empty());
    let mut runner = match connect_host(
        host,
        &mut known_hosts,
        sudo_password,
        loaded.config.deployment.known_hosts_policy,
    ) {
        Ok(r) => r,
        Err(err) => return Report::failure(err),
    };
    let cmd_str = format!(
        "journalctl -u {} -n {} --no-pager",
        shell_quote(&args.service),
        args.lines
    );
    let out = runner.run_privileged(&cmd_str, Duration::from_secs(20));
    let _ = runner.close();
    match out {
        Ok(o) if o.success() => Report::ok(
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(ToOwned::to_owned)
                .collect(),
        ),
        Ok(o) => Report::failure(String::from_utf8_lossy(&o.stderr).into_owned()),
        Err(err) => Report::failure(err.to_string()),
    }
}

/// Entrypoint for `pgctl destroy` — teardown in development/staging (ALWAYS refused in production).
#[must_use]
pub fn run_destroy(cli: &Cli, args: &DestroyArgs) -> Report {
    let loaded = match load_deployment_source(cli, args.file.as_deref(), args.secrets.as_deref()) {
        Ok(loaded) => loaded,
        Err(err) => return err.into_report(),
    };
    if loaded.config.deployment.environment == Environment::Production {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr: vec![
                "pgctl destroy is permanently refused when environment = \"production\"".to_owned(),
            ],
        };
    }
    if args.confirm_destroy.as_deref() != Some(loaded.config.deployment.name.as_str()) {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr: vec![format!(
                "destroy refused: pass --confirm-destroy {} to confirm teardown",
                loaded.config.deployment.name
            )],
        };
    }

    let known_hosts_path = args.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let mut known_hosts = match KnownHosts::load(&known_hosts_path) {
        Ok(kh) => kh,
        Err(err) => return Report::failure(err.to_string()),
    };
    let sudo_password = std::env::var(&args.sudo_password_env)
        .ok()
        .filter(|v| !v.is_empty());
    let policy = loaded.config.deployment.known_hosts_policy;

    let mut lines = Vec::new();
    for host in &loaded.config.hosts {
        let mut runner = match connect_host(host, &mut known_hosts, sudo_password.clone(), policy) {
            Ok(r) => r,
            Err(err) => return Report::failure(err),
        };
        let teardown = "set -u\n\
            for u in $(systemctl list-units 'pg-*' --all --no-legend | awk '{print $1}'); do systemctl disable --now \"$u\" 2>/dev/null || true; done\n\
            rm -rf /opt/pg /etc/pg /etc/systemd/system/pg-*.service /etc/systemd/system/pg-*.d /etc/nginx/sites-enabled/pg-* /etc/nginx/sites-available/pg-*\n\
            systemctl daemon-reload\n\
            systemctl reload nginx 2>/dev/null || true\n";
        let out = runner.run_privileged(teardown, Duration::from_secs(60));
        let _ = runner.close();
        match out {
            Ok(o) if o.success() => {
                lines.push(format!("destroyed services/files on {}", host.name))
            }
            Ok(o) => {
                let stderr = String::from_utf8_lossy(&o.stderr);
                return Report::failure(format!("destroy on {}: {stderr}", host.name));
            }
            Err(err) => return Report::failure(format!("destroy on {}: {err}", host.name)),
        }
    }
    Report::ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destroy_is_refused_in_production_before_ssh() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cfg_path = dir.path().join("prod.toml");
        std::fs::write(
            &cfg_path,
            "version = 1\n[deployment]\nname = \"prod-gw\"\nenvironment = \"production\"\n[tls]\nmode = \"certbot\"\n[[hosts]]\nname = \"app-1\"\naddress = \"10.0.0.10\"\nroles = [\"core\"]\nprivate_ip = \"10.0.0.10\"\n",
        )
        .expect("write");

        let cli = Cli {
            json: false,
            verbose: false,
            config: Some(cfg_path),
            env: None,
            command: crate::cli::Command::Version,
        };
        let args = DestroyArgs {
            file: None,
            confirm_destroy: Some("prod-gw".to_owned()),
            known_hosts: None,
            secrets: None,
            sudo_password_env: "PGCTL_SUDO_PASSWORD".to_owned(),
        };
        let report = run_destroy(&cli, &args);
        assert_eq!(report.exit, EXIT_PRECONDITION);
        assert!(report.stderr[0].contains("production"));
    }

    #[test]
    fn destroy_requires_exact_deployment_name_confirmation() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cfg_path = dir.path().join("dev.toml");
        std::fs::write(
            &cfg_path,
            "version = 1\n[deployment]\nname = \"dev-gw\"\nenvironment = \"development\"\n[[hosts]]\nname = \"app-1\"\naddress = \"10.0.0.10\"\nroles = [\"core\"]\nprivate_ip = \"10.0.0.10\"\n",
        )
        .expect("write");

        let cli = Cli {
            json: false,
            verbose: false,
            config: Some(cfg_path),
            env: None,
            command: crate::cli::Command::Version,
        };
        let args = DestroyArgs {
            file: None,
            confirm_destroy: Some("wrong-name".to_owned()),
            known_hosts: None,
            secrets: None,
            sudo_password_env: "PGCTL_SUDO_PASSWORD".to_owned(),
        };
        let report = run_destroy(&cli, &args);
        assert_eq!(report.exit, EXIT_PRECONDITION);
        assert!(report.stderr[0].contains("dev-gw"));
    }

    #[test]
    fn up_refuses_rotate_certs_with_only_or_nodes() {
        let cli = Cli {
            json: false,
            verbose: false,
            config: None,
            env: None,
            command: crate::cli::Command::Version,
        };
        let args = UpArgs {
            rotate_certs: true,
            only: vec!["core".to_owned()],
            ..UpArgs::default()
        };
        let report = run_up(&cli, &args);
        assert_eq!(report.exit, EXIT_USAGE);
        assert!(report.stderr[0].contains("--rotate-certs"));
    }

    #[test]
    fn up_preflight_only_and_force_fresh_prod_guard_work() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env_path = dir.path().join("deploy.env");
        std::fs::write(
            &env_path,
            "DEPLOY_NAME=demo-box\nDEPLOY_ENV=staging\nDEPLOY_TARGET_HOST=127.0.0.1\nDEPLOY_SSH_USER=root\nMERCHANT_SSL_MODE=self_signed\nCHECKOUT_SSL_MODE=self_signed\nAUTO_GENERATE_MISSING_SECRETS=true\n",
        )
        .expect("write env");

        let cli = Cli {
            json: false,
            verbose: false,
            config: None,
            env: Some(env_path.clone()),
            command: crate::cli::Command::Version,
        };
        let args = UpArgs {
            offline: true,
            preflight_only: true,
            ..UpArgs::default()
        };
        let report = run_up(&cli, &args);
        assert_eq!(report.exit, EXIT_OK, "{report:?}");
        assert!(dir
            .path()
            .join(".pgctl-state/demo-box/secrets.age")
            .is_file());
        assert!(dir.path().join(".pgctl-state/demo-box/plan.json").is_file());

        // Production force-fresh refused unless --i-know-what-i-am-doing is set.
        let prod_env = dir.path().join("prod.env");
        let mut prod_body =
            pg_deploy_config::generate_env_template(pg_deploy_config::EnvPreset::ProductionHa);
        prod_body.push_str(
            "\nADMIN_DOMAIN=admin.example.com\n\
             OBSERVABILITY_ENABLED=false\n\
             PG_DB_PASSWORD=V9#kL2!mQ8xR4$pW7nZ\n\
             PG_APP_PASSWORD=B7$tY5!hN9cK2@vM4qX\n\
             PG_WORKER_PASSWORD=D4@wE8#rT6uJ3%fH9sA\n\
             PG_REPLICATION_PASSWORD=G2%jP9*lZ5nX7^cV4bM\n\
             AUDIT_DB_PASSWORD=H8^nB3&kM6vC2!xQ9zW\n\
             LOG_DB_PASSWORD=J5!mN7@pL4kR8#sT2wE\n\
             REDIS_PASSWORD=K9#vF4$gH7jD3!aS6qP\n\
             KMS_MASTER_KEY=9f8e7d6c5b4a392817263544536271808a9bacbdcedfe0f1a2b3c4d5e6f70819\n\
             OBJECT_STORAGE_KEK_KEYRING=v1:a4c9e2f71b83d6059e3f4a7c8b2d1e6f0a5c8b7d9e3f2a1c4b6d8e0f1a2c3b4d\n\
             BACKUP_ENCRYPTION_KEY_HEX=7d3e9a1c5b8f2046e7d3c9a1b5f802461a9c3e7d5b2f8046c3e1a9d7f5b20486\n",
        );
        std::fs::write(&prod_env, prod_body).expect("write prod env");
        let prod_cli = Cli {
            json: false,
            verbose: false,
            config: None,
            env: Some(prod_env),
            command: crate::cli::Command::Version,
        };
        let ff_report = run_up(
            &prod_cli,
            &UpArgs {
                skip_preflight: true,
                force_fresh: true,
                dry_run: true,
                ..UpArgs::default()
            },
        );
        assert_eq!(ff_report.exit, EXIT_PRECONDITION, "{ff_report:?}");
        assert!(ff_report.stderr[0].contains("--i-know-what-i-am-doing"));
    }

    #[test]
    fn only_and_nodes_filters_behave_accurately() {
        assert!(want_tier(&[], &["core"]));
        assert!(want_tier(
            &["postgres".to_owned()],
            &["storage", "postgres"]
        ));
        assert!(!want_tier(&["postgres".to_owned()], &["firewall"]));
        assert!(service_matches_only(
            &["merchant".to_owned()],
            "pg-merchant-back"
        ));
        assert!(!service_matches_only(
            &["merchant".to_owned()],
            "pg-core-back"
        ));
        assert!(host_selected(&["app-1".to_owned()], "app-1"));
        assert!(!host_selected(&["app-1".to_owned()], "db-1"));
    }

    #[test]
    fn checkpoint_load_resume_and_save_roundtrips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cp_path = dir.path().join("checkpoints/latest.json");
        let mut cp = UpCheckpoints::default();
        mark_done(&mut cp, &cp_path, "preflight").expect("save checkpoint");
        assert!(should_skip(&cp, true, "preflight"));
        assert!(!should_skip(&cp, true, "build"));

        let reloaded = UpCheckpoints::load(&cp_path);
        assert!(should_skip(&reloaded, true, "preflight"));
        assert!(!should_skip(&reloaded, false, "preflight"));
        assert_eq!(crate::commands::EXIT_ROLLBACK_OK, 4);
        assert_eq!(crate::commands::EXIT_ROLLBACK_FAILED, 5);
    }
}
