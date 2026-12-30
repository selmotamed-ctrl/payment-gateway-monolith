//! End-to-end 16-stage `.env`-driven orchestrator (`pgctl up`), fleet `status`, `logs`,
//! and guarded `destroy` (V3-8).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use pg_deploy_config::{Environment, Host, ImplKind, KnownHostsPolicy, PgctlConfig, Role};
use pg_deploy_plan::bootstrap::{
    ensure_host_directories_script, fresh_emptiness_probe_script, package_install_script,
    parse_fresh_emptiness_probe, pre_wipe_backup_and_reset_script, read_remote_state_script,
    sysctl_conf, write_remote_state_script, RemoteDeployState,
};
use pg_deploy_plan::diff::ServiceView;
use pg_deploy_plan::mode::resolve_modes;
use pg_deploy_plan::plan::Plan;
use pg_deploy_plan::resources::ResourcePlan;
use pg_deploy_plan::systemd::{credentials_for, supports_handoff};
use pg_deploy_plan::telemetry::HostTelemetry;
use pg_deploy_plan::{verification_checks, WorkerTarget};
use serde::{Deserialize, Serialize};

use crate::build::{
    build_frontends, build_rust_release, default_bin_dir, find_repo_root, host_arch,
    package_portal_dist_tarball, packages_for_only, resolve_rust_profile, resolve_strategy,
    EffectiveBuildStrategy,
};
use crate::cli::{
    Cli, DestroyArgs, FirewallApplyArgs, FirewallCommand, LogsArgs, PkiCommand, PkiInitArgs,
    PkiIssueArgs, ProvisionApplyArgs, ProvisionCommand, ProvisionExecArgs, ServiceCommand,
    ServiceInstallArgs, StatusArgs, UpArgs, WatchArgs,
};
use crate::commands::{Report, EXIT_OK, EXIT_PRECONDITION, EXIT_USAGE};
use crate::commands_ops::default_known_hosts;
use crate::config_load::{load_deployment_source, LoadedDeployment};
use crate::fast_deploy;
use crate::fast_deploy::FastDeployMarker;
use crate::fast_scope::{self, CrateImpact, FastDeployState};
use crate::pki::issue::PkiPaths;
use crate::preflight::{evaluate_preflight, PreflightSeverity};
use crate::release::handoff::{execute_remote_handoff, prune_old_releases_script, HandoffPlan};
use crate::release::manifest::{load_manifest, FileEntry, Manifest};
use crate::release::{build as build_release, BuildOptions};
use crate::ssh::pool::HostSessionPool;
use crate::ssh::transport::shell_quote;
use crate::ssh::{is_local_host, KnownHosts, RemoteRunner, SshTarget};
use crate::state::{ReleaseRecord, ReleaseState};
use crate::util;
use crate::watch::WatchPolicy;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct UpCheckpoints {
    completed: BTreeSet<String>,
    #[serde(default)]
    fingerprint: Option<String>,
    release_dir: Option<String>,
    archive_path: Option<String>,
    manifest_path: Option<String>,
    #[serde(default)]
    sbom_path: Option<String>,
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

/// Fingerprint of everything that makes a completed checkpoint safe to reuse: the effective
/// config, the selection, PKI rotation and the deployment source. `--resume` must never reuse a
/// stage after any of these change.
fn run_fingerprint(config: &PgctlConfig, source_sha256: Option<&str>, args: &UpArgs) -> String {
    let payload = serde_json::json!({
        "config": config,
        "source_sha256": source_sha256,
        "only": args.only,
        "nodes": args.nodes,
        "rotate_certs": args.rotate_certs,
        "with_portals": args.with_portals,
        "with_uat": args.with_uat,
        "with_testing_live_emulator": args.with_testing_live_emulator,
        "fast": args.fast,
        "fast_no_auto_scope": args.no_auto_scope,
        "fast_include_infra": args.fast_include_infra,
        "fast_with_seed": args.with_seed,
        "skip_state_backup": args.skip_state_backup,
        "skip_pre_deploy_drill": args.skip_pre_deploy_drill,
    });
    util::sha256_bytes(payload.to_string().as_bytes())
}

/// Apply a fingerprint to loaded checkpoints. A mismatch (or a file written before fingerprints
/// existed) discards every completed stage; the returned checkpoint always carries the new
/// fingerprint.
fn apply_fingerprint(mut cp: UpCheckpoints, fingerprint: &str) -> UpCheckpoints {
    if cp.fingerprint.as_deref() != Some(fingerprint) {
        cp = UpCheckpoints::default();
    }
    cp.fingerprint = Some(fingerprint.to_owned());
    cp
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
    secrets: Option<&crate::secrets::SecretMap>,
    sudo_password_env: &str,
    policy: KnownHostsPolicy,
) -> Result<RemoteRunner, String> {
    let mut target = SshTarget::from_host(host);
    if is_local_host(&target.address) && target.key_path.is_none() {
        target.address = format!("local://{}", target.address);
    }
    let sudo_password = crate::config_load::resolve_sudo_password(host, secrets, sudo_password_env);
    RemoteRunner::connect_with_policy(&target, known_hosts, policy, sudo_password, |_, _| {
        policy == KnownHostsPolicy::Tofu
    })
    .map_err(|err| format!("connect {}: {err}", host.name))
}

/// Guard the PKI stage when preflight could not compare the control and target CAs.
///
/// `--skip-preflight` intentionally skips the live checks; without this second gate a stale or
/// missing control-host PKI would silently replace every certificate on the target and only fail
/// later during migrations. Returning a non-empty list is a precondition failure.
fn pki_identity_errors(
    loaded: &LoadedDeployment,
    desired: &pg_deploy_plan::plan::Plan,
    known_hosts: &mut KnownHosts,
    secrets: Option<&crate::secrets::SecretMap>,
    sudo_password_env: &str,
    policy: KnownHostsPolicy,
) -> Vec<String> {
    let local_ca =
        std::fs::read_to_string(Path::new(&loaded.config.tls.pki_dir).join("internal-ca.crt")).ok();
    let mut errors = Vec::new();
    let mut checked_hosts = BTreeSet::new();
    for service in &desired.services {
        if !credentials_for(&service.name)
            .iter()
            .any(|credential| credential.id == "tls-ca")
        {
            continue;
        }
        if !checked_hosts.insert(service.host.clone()) {
            continue;
        }
        let Some(host) = loaded
            .config
            .hosts
            .iter()
            .find(|host| host.name == service.host)
        else {
            continue;
        };
        let mut runner = match connect_host(host, known_hosts, secrets, sudo_password_env, policy) {
            Ok(runner) => runner,
            Err(error) => {
                errors.push(format!("[PKI_CHECK] {}: {error}", host.name));
                continue;
            }
        };
        let remote_ca = crate::preflight::read_remote_ca(&mut runner, &service.name);
        let _ = runner.close();
        for finding in crate::preflight::check_pki_identity(
            local_ca.as_deref(),
            remote_ca.as_deref(),
            false,
            &host.name,
        ) {
            if finding.severity == PreflightSeverity::Error {
                errors.push(format!(
                    "[{}] {}@{}: {}{}",
                    finding.phase,
                    finding.code,
                    finding.host,
                    finding.message,
                    finding
                        .remediation
                        .as_deref()
                        .map(|value| format!(" ({value})"))
                        .unwrap_or_default()
                ));
            }
        }
    }
    errors
}

/// Adopt an already-extracted remote release tree when every deployed file matches the local
/// manifest, uploading only the small manifest and SBOM.
///
/// This is the safe slow-link path: nothing is trusted by name; every file hash is read back with
/// one `sha256sum` command, and the two files that changed (`manifest.json`, `sbom.json`) are
/// content-verified by [`RemoteRunner::upload`]. Any mismatch or error returns `false` and the
/// caller falls back to the full signed archive.
fn adopt_existing_release(
    runner: &mut RemoteRunner,
    rel_root: &str,
    manifest: Option<&Manifest>,
    manifest_path: Option<&Path>,
    sbom_path: Option<&Path>,
) -> bool {
    let (Some(manifest), Some(manifest_path), Some(sbom_path)) =
        (manifest, manifest_path, sbom_path)
    else {
        return false;
    };
    // `manifest.json` is outside the archive and `sbom.json` is uploaded below.
    let deployed: Vec<&FileEntry> = manifest
        .files
        .iter()
        .filter(|entry| entry.path != manifest.sbom)
        .collect();
    if deployed.is_empty() {
        return false;
    }
    let mut script = format!("set -e\ncd {}\nsha256sum --", shell_quote(rel_root));
    for entry in &deployed {
        script.push(' ');
        script.push_str(&shell_quote(&entry.path));
    }
    script.push('\n');
    let Ok(output) = runner.run_privileged_checked(&script, Duration::from_secs(180)) else {
        return false;
    };
    let mut actual = BTreeMap::new();
    for line in output.lines() {
        let mut fields = line.split_whitespace();
        let (Some(hash), Some(path)) = (fields.next(), fields.next()) else {
            continue;
        };
        actual.insert(path.to_owned(), hash.to_owned());
    }
    if deployed
        .iter()
        .any(|entry| actual.get(&entry.path) != Some(&entry.sha256))
    {
        return false;
    }
    let Ok(manifest_bytes) = std::fs::read(manifest_path) else {
        return false;
    };
    let Ok(sbom_bytes) = std::fs::read(sbom_path) else {
        return false;
    };
    let manifest_remote = format!("{rel_root}/manifest.json");
    let sbom_remote = format!("{rel_root}/{}", manifest.sbom);
    runner
        .upload(&manifest_remote, 0o644, &manifest_bytes)
        .is_ok()
        && runner.upload(&sbom_remote, 0o644, &sbom_bytes).is_ok()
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

fn fail_with_subreport(mut log_lines: Vec<String>, r: Report) -> Report {
    for line in r.stdout {
        if !line.trim().is_empty() {
            log_lines.push(line);
        }
    }
    Report {
        exit: r.exit,
        stdout: log_lines,
        stderr: r.stderr,
    }
}

/// Wall-clock timestamp prefix for live verbose progress lines.
fn progress_timestamp() -> String {
    chrono::Local::now().format("%H:%M:%S%.3f").to_string()
}

/// Compact human-readable duration for progress lines and stage timings.
fn format_duration(duration: Duration) -> String {
    let millis = duration.as_millis();
    if millis < 1000 {
        format!("{millis}ms")
    } else if duration.as_secs() < 60 {
        format!("{:.2}s", duration.as_secs_f64())
    } else {
        let total = duration.as_secs();
        format!("{}m{:02}s", total / 60, total % 60)
    }
}

/// Verbose-only live progress line (stderr, timestamped). Kept out of `log_lines` so the
/// compact non-verbose report is unchanged while `--verbose` gives clear live stage tracing.
fn verbose_progress(verbose: bool, message: impl AsRef<str>) {
    if verbose {
        eprintln!("[{}] {}", progress_timestamp(), message.as_ref());
    }
}

/// Append an orchestration log line and stream it immediately in verbose mode.
macro_rules! push_log {
    ($log_lines:expr, $verbose:expr, $value:expr $(,)?) => {{
        let line = $value;
        if $verbose {
            eprintln!("[{}] {line}", progress_timestamp());
        }
        $log_lines.push(line);
    }};
}

/// Stream a subcommand report in verbose mode. The subcommand has already redacted secrets.
/// Large rendered JSON blobs are truncated so verbose logs stay readable.
fn print_subreport(verbose: bool, label: &str, report: &Report) {
    if !verbose {
        return;
    }
    let stamp = progress_timestamp();
    for line in report.stdout.iter().chain(report.stderr.iter()) {
        if line.trim().is_empty() {
            continue;
        }
        if line.len() > 1200 {
            let preview: String = line.chars().take(300).collect();
            eprintln!(
                "[{stamp}] [{label}] {preview}... [truncated {} chars]",
                line.chars().count().saturating_sub(300)
            );
        } else {
            eprintln!("[{stamp}] [{label}] {line}");
        }
    }
}

/// Short portal key used by the upload loop and the fast marker (`admin`, `merchant`,
/// `checkout`, `fake-rails`). Auto-scope stores the directory names (`admin-front`, ...).
fn portal_short_name(dir: &str) -> &str {
    match dir {
        "admin-front" => "admin",
        "merchant-front" => "merchant",
        "checkout-front" => "checkout",
        "fake-rails-front" => "fake-rails",
        other => other,
    }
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

/// Whether the always-run Stage 13d `seed-uat` selection applies to this deployment/selection.
///
/// Deliberately independent of `--fast`, `resumed` and the `"uat"` checkpoint marker: the remote
/// command is idempotent and cheap, and runs after Stage 13c on every deploy. The `"seed-uat"`
/// marker is recorded after success for observability only.
#[must_use]
pub fn seed_uat_stage_requested(config: &pg_deploy_config::PgctlConfig, only: &[String]) -> bool {
    crate::service_uat::enabled(config)
        && want_tier(
            only,
            &[
                "core",
                "storage",
                "postgres",
                "migrate",
                "seed",
                "seed-uat",
                "uat-studio",
                "uat",
            ],
        )
}

/// The shared `/opt/pg/current` link is consumed by migrations, `wal-fetch` and non-handoff
/// daemons. A UI-only or edge-only partial deploy must not move it to a release whose
/// core/database binaries were neither migrated nor verified.
fn switch_global_release(only: &[String]) -> bool {
    only.is_empty()
        || want_tier(
            only,
            &[
                "core",
                "storage",
                "migrate",
                "backup",
                "backup-daemon",
                "object-storage",
                "postgres",
                "pgbouncer",
                "redis",
                "audit-log",
            ],
        )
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

/// Per-host fast upload: one batched probe, hard-link base tree, delta `zstd -1` binaries and
/// changed portal bundles, then return the fresh probe for the service-install/activation stages.
#[allow(clippy::too_many_arguments)]
fn fast_upload_host(
    host: &Host,
    config: &PgctlConfig,
    plan: &Plan,
    known_hosts: &mut KnownHosts,
    secrets: Option<&crate::secrets::SecretMap>,
    sudo_env: &str,
    policy: KnownHostsPolicy,
    release_root: &str,
    release_id: &str,
    bin_dir: &Path,
    changed_bins: &BTreeSet<String>,
    changed_portals: &BTreeSet<String>,
    portal_archives: &BTreeMap<String, PathBuf>,
    db_archive: Option<&Path>,
    flip_global_early: bool,
    state_root: &Path,
    keep_releases: usize,
    pool: &HostSessionPool,
) -> Result<fast_deploy::FastHostProbe, String> {
    if changed_bins.is_empty() && changed_portals.is_empty() && db_archive.is_none() {
        return Ok(fast_deploy::FastHostProbe::default());
    }
    let pooled = pool.take(&host.name);
    let from_pool = pooled.is_some();
    let mut runner = match pooled {
        Some(runner) => runner,
        None => connect_host(host, known_hosts, secrets, sudo_env, policy)?,
    };
    let probe_services: Vec<(String, String)> = plan
        .services
        .iter()
        .filter(|service| {
            service.host == host.name
                && service.impl_ == ImplKind::Rs
                && !pg_deploy_plan::systemd::is_provisioner_managed(&service.name)
                && !service.name.starts_with("pg-backup-daemon")
                && !service.name.starts_with("pg-object-storage-daemon")
        })
        .map(|service| (service.systemd_unit.clone(), service.name.clone()))
        .collect();
    let ca_service = plan
        .services
        .iter()
        .find(|service| {
            service.host == host.name
                && pg_deploy_plan::systemd::credentials_for(&service.name)
                    .iter()
                    .any(|credential| credential.id == "tls-ca")
        })
        .map(|service| service.name.clone());
    let script = fast_deploy::probe_script(&probe_services, ca_service.as_deref());
    let mut probe_result = runner.run_privileged_checked(&script, Duration::from_secs(60));
    if probe_result.is_err() && from_pool {
        // A pooled session may have been closed by the server between stages; reconnect once.
        let _ = runner.close();
        runner = connect_host(host, known_hosts, secrets, sudo_env, policy)?;
        probe_result = runner.run_privileged_checked(&script, Duration::from_secs(60));
    }
    let stdout = probe_result.map_err(|error| format!("fast probe on {}: {error}", host.name))?;
    let probe = fast_deploy::parse_probe(&stdout);
    if !probe
        .state
        .as_ref()
        .is_some_and(|state| state.bootstrapped_at_unix > 0)
    {
        let _ = runner.close();
        return Err(format!(
            "{} is not bootstrapped (no /var/lib/pgctl/state.json); run a regular deploy first",
            host.name
        ));
    }

    let prep = fast_deploy::hardlink_base_script(release_root);
    runner
        .run_privileged_checked(&prep, Duration::from_secs(60))
        .map_err(|error| format!("prepare fast release on {}: {error}", host.name))?;

    // Binaries this host needs (planned Rust services plus the shared helpers).
    let mut host_bins: BTreeSet<String> = plan
        .services
        .iter()
        .filter(|service| service.host == host.name && service.impl_ == ImplKind::Rs)
        .filter_map(|service| pg_deploy_plan::systemd::binary_for(&service.name).map(str::to_owned))
        .collect();
    if host.roles.contains(&Role::PgPrimary) {
        host_bins.insert("core-rs".to_owned());
    }
    if host.roles.contains(&Role::Backup) || host.roles.contains(&Role::PgPrimary) {
        host_bins.insert("wal-fetch".to_owned());
    }
    let mut upload_bins: Vec<String> = changed_bins
        .iter()
        .filter(|bin| host_bins.contains(*bin))
        .cloned()
        .collect();
    // Self-heal a missing hard-link/base binary: if the previous release lacks it on this host,
    // upload the local copy even though it is not in the changed set.
    for bin in &host_bins {
        if !probe.bin_hashes.contains_key(bin) && !upload_bins.contains(bin) {
            upload_bins.push(bin.clone());
        }
    }
    upload_bins.sort();
    upload_bins.dedup();

    let zstd = fast_deploy::zstd_available();
    let mut compressed: Vec<String> = Vec::new();
    for bin in &upload_bins {
        let local_bin = bin_dir.join(bin);
        if !local_bin.is_file() {
            let _ = runner.close();
            return Err(format!(
                "changed binary {bin} is missing under {}",
                bin_dir.display()
            ));
        }
        let local_sha = util::sha256_file(&local_bin)
            .map_err(|error| format!("{}: {error}", local_bin.display()))?;
        if probe.bin_hashes.get(bin) == Some(&local_sha) {
            continue;
        }
        if zstd {
            let staged = state_root
                .join("fast-tmp")
                .join(release_id)
                .join(format!("{bin}.zst"));
            fast_deploy::compress_zstd(&local_bin, &staged)?;
            let remote = format!("{release_root}/.upload/{bin}.zst");
            runner
                .upload_file_streamed(&staged, &remote, 0o600, 1024 * 1024)
                .map_err(|error| format!("stream {bin}.zst -> {}: {error}", host.name))?;
            compressed.push(bin.clone());
        } else {
            let remote = format!("{release_root}/bin/{bin}");
            runner
                .upload_file_streamed(&local_bin, &remote, 0o755, 1024 * 1024)
                .map_err(|error| format!("stream {bin} -> {}: {error}", host.name))?;
        }
    }
    if !compressed.is_empty() {
        let unpack = fast_deploy::binary_unpack_script(release_root, &compressed);
        let mut unpack_result = runner.run_privileged_checked(&unpack, Duration::from_secs(300));
        if unpack_result.is_err() {
            // Retry once on a fresh session; if the remote host has no zstd, fall back to raw
            // streaming so a missing tool never leaves the release half-unpacked.
            let _ = runner.close();
            runner = connect_host(host, known_hosts, secrets, sudo_env, policy)?;
            unpack_result = runner.run_privileged_checked(&unpack, Duration::from_secs(300));
        }
        if unpack_result.is_err() {
            let mut fallback_error = None;
            for bin in &compressed {
                let local_bin = bin_dir.join(bin);
                let remote = format!("{release_root}/bin/{bin}");
                if let Err(error) =
                    runner.upload_file_streamed(&local_bin, &remote, 0o755, 1024 * 1024)
                {
                    fallback_error = Some(error.to_string());
                    break;
                }
            }
            if let Some(error) = fallback_error {
                let _ = runner.close();
                return Err(format!("unpack fast binaries on {}: {error}", host.name));
            }
        }
    }

    // New `core-rs`/migration history: refresh the packaged `share/db` tree before Stage 12 so
    // the binary's migration loader never reads a stale hard-linked history.
    if host.roles.contains(&Role::Core) {
        if let Some(archive) = db_archive {
            let remote_tar = format!("{release_root}/share/db.tar.zst");
            runner
                .upload_file_streamed(archive, &remote_tar, 0o600, 1024 * 1024)
                .map_err(|error| format!("stream db assets -> {}: {error}", host.name))?;
            let script = format!(
                "set -e\n\
                 rm -rf {db}\n\
                 install -d -m 0755 {db}\n\
                 tar --zstd -xf {tar} -C {db}\n\
                 rm -f {tar}\n\
                 chown -R root:root {share}\n\
                 chmod -R go-w {share}\n",
                db = shell_quote(&format!("{release_root}/share/db")),
                tar = shell_quote(&remote_tar),
                share = shell_quote(&format!("{release_root}/share")),
            );
            runner
                .run_privileged_checked(&script, Duration::from_secs(300))
                .map_err(|error| format!("unpack db assets on {}: {error}", host.name))?;
        }
    }

    // Changed portals only; unchanged current symlinks keep pointing at their previous release.
    for (short, role) in [
        ("admin", Role::Admin),
        ("merchant", Role::Merchant),
        ("checkout", Role::Checkout),
        ("fake-rails", Role::FakeRails),
    ] {
        if !changed_portals.contains(short) || !host.has_role(role) {
            continue;
        }
        let Some(local_tar) = portal_archives.get(short) else {
            let _ = runner.close();
            return Err(format!(
                "changed portal {short} has no packaged dist archive; run `bun run build:fast` (or remove the portal change from scope)"
            ));
        };
        let local_sha = util::sha256_file(local_tar).ok();
        if probe.portal_hashes.get(short).map(String::as_str) == local_sha.as_deref() {
            continue;
        }
        let remote_dir = match short {
            "admin" => config.services.edges.admin.remote_dir.trim_end_matches('/'),
            "merchant" => config
                .services
                .edges
                .merchant
                .remote_dir
                .trim_end_matches('/'),
            "checkout" => config
                .services
                .edges
                .checkout
                .remote_dir
                .trim_end_matches('/'),
            _ => config.services.fake_rails.remote_dir.trim_end_matches('/'),
        };
        let multi = config.hosts_with_role(role).len() > 1;
        let current_link = if multi {
            format!("{remote_dir}/current-{}", pg_deploy_plan::slug(&host.name))
        } else {
            format!("{remote_dir}/current")
        };
        let remote_tar = format!("{release_root}/portals/{short}.tar.zst");
        runner
            .upload_file_streamed(local_tar, &remote_tar, 0o644, 1024 * 1024)
            .map_err(|error| format!("stream portal {short} -> {}: {error}", host.name))?;
        let release_dir = format!("{remote_dir}/releases/{release_id}");
        let unpack_dir = format!("{release_dir}/{short}-front/dist");
        let script = fast_deploy::portal_unpack_script(
            &release_dir,
            &unpack_dir,
            &remote_tar,
            local_sha.as_deref(),
            &current_link,
            &format!("{remote_dir}/releases"),
            keep_releases.saturating_add(1),
        );
        runner
            .run_privileged_checked(&script, Duration::from_secs(180))
            .map_err(|error| format!("unpack portal {short} on {}: {error}", host.name))?;
    }

    // Aux daemons (backup/object storage) execute from `/opt/pg/current` and are converged in
    // Stage 9, before Stage 14. Flip the shared link now when their binaries (or core) changed so
    // the provisioner restarts the new binary; Stage 14 flips again idempotently.
    if flip_global_early {
        runner
            .run_privileged_checked(
                &format!("ln -sfn {} /opt/pg/current", shell_quote(release_root)),
                Duration::from_secs(30),
            )
            .map_err(|error| format!("switch /opt/pg/current on {}: {error}", host.name))?;
    }

    pool.put(&host.name, runner);
    Ok(probe)
}

fn is_loopback_http_url(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
    else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or(rest);
    let host = if let Some(after) = host.strip_prefix('[') {
        after.split(']').next().unwrap_or(after)
    } else {
        host.split(':').next().unwrap_or(host)
    };
    host == "localhost" || host == "::1" || host == "127.0.0.1" || host.starts_with("127.")
}

/// Remote Fake Rails host (different from the primary core host) when one exists.
fn remote_fake_rails_host<'a>(
    config: &'a PgctlConfig,
    core_host: &str,
) -> Option<&'a pg_deploy_config::Host> {
    config
        .hosts
        .iter()
        .find(|host| host.has_role(Role::FakeRails) && host.name != core_host)
        .or_else(|| {
            if config
                .hosts
                .iter()
                .any(|host| host.has_role(Role::FakeRails))
            {
                None
            } else {
                config
                    .first_core_host()
                    .filter(|host| host.name != core_host)
            }
        })
}

/// Base URL stored in the Sandbox provider configuration (reachable through the Fake Rails
/// provider vhost). A remote Fake Rails host with a loopback/default URL uses its peer vhost.
fn fake_rails_provider_base(config: &PgctlConfig, core_host: &str) -> String {
    let fake_rails = &config.services.fake_rails;
    let configured = fake_rails.public_base_url.trim().trim_end_matches('/');
    let remote = remote_fake_rails_host(config, core_host);
    if let Some(host) = remote {
        if !configured.is_empty() && !is_loopback_http_url(configured) {
            return configured.to_owned();
        }
        let scheme = if fake_rails.ssl { "https" } else { "http" };
        return format!(
            "{scheme}://{}:{}",
            host.peer_address(),
            fake_rails.nginx_port
        );
    }
    if !configured.is_empty() {
        configured.to_owned()
    } else {
        format!("http://127.0.0.1:{}", fake_rails.nginx_port)
    }
}

/// Base URL the pre-nginx synthetic seeder talks to: on a co-located host the Fake Rails
/// backend loopback listener is already up after service install; a remote Fake Rails host is
/// reached through its provider vhost.
fn fake_rails_effective_base(config: &PgctlConfig, core_host: &str) -> String {
    let fake_rails = &config.services.fake_rails;
    if remote_fake_rails_host(config, core_host).is_some() {
        fake_rails_provider_base(config, core_host)
    } else {
        format!("http://127.0.0.1:{}", fake_rails.port)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EmulatorSeedTarget {
    Sandbox,
    TestingLive,
}

impl EmulatorSeedTarget {
    fn service_prefix(self) -> &'static str {
        match self {
            Self::Sandbox => "pg-core-sandbox",
            Self::TestingLive => "pg-core-back",
        }
    }

    fn command(self) -> &'static str {
        match self {
            Self::Sandbox => "sandbox-providers",
            Self::TestingLive => "testing-live-providers",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Sandbox => "sandbox emulated provider bootstrap",
            Self::TestingLive => "testing-server Live emulated provider bootstrap",
        }
    }

    fn is_sandbox(self) -> bool {
        self == Self::Sandbox
    }

    fn db_name_env(self) -> &'static str {
        match self {
            Self::Sandbox => "SANDBOX_DB_NAME",
            Self::TestingLive => "TESTING_LIVE_DB_NAME",
        }
    }
}

/// Run the mandatory emulated-provider bootstrap against the Sandbox database or the explicit
/// attested testing-server Live database from the core host. Called after Stage 11 has started
/// Fake Rails and Stage 13 has installed the Nginx `/control/` proxy (needed for a remote Fake
/// Rails host).
#[allow(clippy::too_many_arguments)]
fn run_emulator_provider_seed(
    config: &PgctlConfig,
    plan: &Plan,
    resources: &pg_deploy_plan::resources::ResourcePlan,
    core_host: &Host,
    remote_release_root: &str,
    release_id: &str,
    commit: &str,
    secret_map: &BTreeMap<String, String>,
    runner: &mut crate::ssh::RemoteRunner,
    log_lines: &mut Vec<String>,
    verbose: bool,
    target: EmulatorSeedTarget,
) -> Result<(), String> {
    let target_svc = plan
        .services
        .iter()
        .filter(|service| service.name.starts_with(target.service_prefix()))
        .find(|service| service.host == core_host.name)
        .or_else(|| {
            plan.services
                .iter()
                .find(|service| service.name.starts_with(target.service_prefix()))
        })
        .ok_or_else(|| {
            format!(
                "{} core service is not in the deployment plan",
                target.label()
            )
        })?;
    let lookup = |reference: Option<&String>| {
        reference.and_then(|value| crate::db_urls::SecretLookup::value(secret_map, value))
    };
    let lookup_name =
        |name: &str| crate::db_urls::SecretLookup::value(secret_map, &format!("secret:{name}"));
    let mut env: Vec<(String, String)> = pg_deploy_plan::service_env::render_service_env_map(
        config,
        plan,
        target_svc,
        resources,
        pg_deploy_plan::service_env::EnvTargetMode::RemoteSystemd,
        release_id,
        commit,
    )
    .into_iter()
    .filter(|(_, value)| !value.contains("%d/") && !value.contains('\n'))
    .collect();
    env.extend(crate::db_urls::migration_env(
        config,
        &core_host.name,
        target.is_sandbox(),
        secret_map,
    )?);
    if let Some(kms) = lookup(config.services.core.kms_master_key.as_ref()) {
        env.push(("KMS_MASTER_KEY".to_owned(), kms));
    }
    if let Some(keys) = lookup(config.services.core.kms_keys_json.as_ref()) {
        env.push(("KMS_KEYS_JSON".to_owned(), keys));
    }
    // A testing-server deployment must satisfy the same core config gate for this offline CLI.
    if config.is_testing_server() && !config.is_production() {
        for key in [
            "TESTING_SERVER_ATTESTATION",
            "TESTING_SERVER_ATTESTATION_PUBKEY",
            "TESTING_SERVER_ATTESTATION_PUBKEYS",
            "TESTING_SERVER_ATTESTATION_KEY_IDS",
            "TESTING_SERVER_CONFIG_FINGERPRINT",
        ] {
            if let Some(value) = lookup_name(key) {
                env.retain(|(existing, _)| existing != key);
                env.push((key.to_owned(), value));
            }
        }
    }
    let fr = &config.services.fake_rails;
    let fr_base = fake_rails_provider_base(config, &core_host.name);
    env.retain(|(key, _)| {
        !matches!(
            key.as_str(),
            "FAKE_RAILS_PUBLIC_BASE_URL"
                | "FAKE_RAILS_BROWSER_BASE_URL"
                | "FAKE_RAILS_CONTROL_TOKEN"
                | "FAKE_RAILS_SEEDER_TOKEN"
                | "FAKE_RAILS_PROVIDER_API_KEY"
                | "FAKE_RAILS_PROVIDER_API_SECRET"
                | "FAKE_RAILS_REQUIRE_PROVIDER_AUTH"
                | "FAKE_RAILS_ALLOWED_HOSTS"
        )
    });
    env.push(("FAKE_RAILS_ENABLED".to_owned(), "true".to_owned()));
    env.push(("ALLOW_FAKE_RAILS_HOSTS".to_owned(), "true".to_owned()));
    env.push(("FAKE_RAILS_PUBLIC_BASE_URL".to_owned(), fr_base.clone()));
    env.push(("FAKE_RAILS_BROWSER_BASE_URL".to_owned(), fr_base));
    env.push((
        "EXECUTION_PLANE".to_owned(),
        if target.is_sandbox() {
            "SANDBOX".to_owned()
        } else {
            "LIVE".to_owned()
        },
    ));
    env.push((
        target.db_name_env().to_owned(),
        if target.is_sandbox() {
            config.sandbox.db_name.trim().to_owned()
        } else {
            config.database.name.trim().to_owned()
        },
    ));
    if let Some(token) = lookup(fr.control_token.as_ref()) {
        env.push(("FAKE_RAILS_CONTROL_TOKEN".to_owned(), token));
    }
    if let Some(token) = lookup(fr.seeder_token.as_ref()) {
        env.push(("FAKE_RAILS_SEEDER_TOKEN".to_owned(), token));
    }
    if let Some(key) = lookup(fr.provider_api_key.as_ref()) {
        env.push(("FAKE_RAILS_PROVIDER_API_KEY".to_owned(), key));
    }
    if let Some(secret) = lookup(fr.provider_api_secret.as_ref()) {
        env.push(("FAKE_RAILS_PROVIDER_API_SECRET".to_owned(), secret));
    }
    env.push((
        "FAKE_RAILS_REQUIRE_PROVIDER_AUTH".to_owned(),
        "true".to_owned(),
    ));
    let allowed_hosts = pg_deploy_plan::service_env::render_service_env_map(
        config,
        plan,
        target_svc,
        resources,
        pg_deploy_plan::service_env::EnvTargetMode::RemoteSystemd,
        release_id,
        commit,
    )
    .into_iter()
    .find(|(key, _)| key == "FAKE_RAILS_ALLOWED_HOSTS")
    .map(|(_, value)| value);
    if let Some(hosts) = allowed_hosts {
        env.retain(|(key, _)| key != "FAKE_RAILS_ALLOWED_HOSTS");
        env.push(("FAKE_RAILS_ALLOWED_HOSTS".to_owned(), hosts));
    } else if !fr.allowed_hosts.is_empty() {
        env.push((
            "FAKE_RAILS_ALLOWED_HOSTS".to_owned(),
            fr.allowed_hosts.join(","),
        ));
    }
    let seed_control_dir = prepare_seed_fake_rails_control(config, core_host, &mut env, runner)?;
    let bin = format!(
        "{}/bin/core-rs",
        shell_quote(remote_release_root.trim_end_matches('/'))
    );
    let stdin = crate::db_urls::stdin_env_block(&env)?;
    let command = target.command();
    let script = format!(
        "set -eu
         unset MTLS_CA_CERT_PATH MTLS_SERVER_CERT_PATH MTLS_SERVER_KEY_PATH MTLS_CRL_PATH          OBJECT_STORAGE_TLS_CA_PATH OBJECT_STORAGE_TLS_CLIENT_CERT_PATH OBJECT_STORAGE_TLS_CLIENT_KEY_PATH
         {prelude}{bin} seed {command}
",
        prelude = crate::db_urls::STDIN_ENV_PRELUDE,
    );
    let out = runner.run_privileged_with_stdin(&script, Duration::from_secs(900), &stdin);
    if let Some(dir) = &seed_control_dir {
        let _ = runner.run_privileged(
            &format!("rm -rf -- {}", shell_quote(dir)),
            Duration::from_secs(15),
        );
    }
    let out = out.map_err(|error| format!("seed {command}: {error}"))?;
    if !out.success() {
        let detail = String::from_utf8_lossy(&out.stderr);
        let detail = detail.lines().rev().take(5).collect::<Vec<_>>();
        return Err(format!(
            "seed {command} failed on {} (status {}): {}",
            core_host.name,
            out.status,
            detail.into_iter().rev().collect::<Vec<_>>().join(" | ")
        ));
    }
    push_log!(log_lines, verbose, format!("  seed {command}: ok"));
    Ok(())
}

/// Fake Rails control URL the Sandbox provider seed uses when it runs from `core_host`.
///
/// `render_service_env_map("pg-core-sandbox")` describes the Sandbox core process, which may live
/// on a different host than the Live core host running the migration/seed stage. The seed must
/// use loopback only when Fake Rails is co-located on the seed execution host; otherwise it uses
/// the internal-TLS `/control/` vhost of the remote Fake Rails host.
fn fake_rails_seed_control_url(config: &PgctlConfig, core_host: &Host) -> String {
    let fake = &config.services.fake_rails;
    if let Some(remote) = remote_fake_rails_host(config, &core_host.name) {
        let peer = remote.peer_address();
        format!(
            "https://{peer}:{}",
            pg_deploy_plan::fake_rails_control_port(config)
        )
    } else {
        format!("http://127.0.0.1:{}", fake.port)
    }
}

/// Decide the seed execution host's Fake Rails control endpoint and, for a remote Fake Rails
/// host, upload the short-lived internal-TLS client material the seed command needs. Returns the
/// temporary directory to remove after the seed completes.
fn prepare_seed_fake_rails_control(
    config: &PgctlConfig,
    core_host: &Host,
    sandbox_env: &mut Vec<(String, String)>,
    runner: &mut crate::ssh::RemoteRunner,
) -> Result<Option<String>, String> {
    sandbox_env.retain(|(key, _)| {
        !matches!(
            key.as_str(),
            "FAKE_RAILS_CONTROL_URL"
                | "FAKE_RAILS_CONTROL_CA_PATH"
                | "FAKE_RAILS_CONTROL_CLIENT_CERT_PATH"
                | "FAKE_RAILS_CONTROL_CLIENT_KEY_PATH"
        )
    });
    let control_url = fake_rails_seed_control_url(config, core_host);
    sandbox_env.push(("FAKE_RAILS_CONTROL_URL".to_owned(), control_url));
    let remote = remote_fake_rails_host(config, &core_host.name).is_some();
    let pki = crate::util::expand_tilde(Path::new(&config.tls.pki_dir));
    let directory = format!("/run/pgctl-emulator-seed-{}", std::process::id());
    // The provider credential check talks HTTPS to `FAKE_RAILS_PUBLIC_BASE_URL` even when the
    // control API is the co-located loopback listener, so the internal CA must always be
    // available to the seed process. A remote Fake Rails host also needs the `/control/` client
    // certificate; a co-located seed does not.
    let mut uploads: Vec<(&str, &str, &str)> =
        vec![("internal-ca.crt", "ca.crt", "FAKE_RAILS_CONTROL_CA_PATH")];
    let mut synth_aliases: Vec<(String, String)> = Vec::new();
    if remote {
        uploads.push((
            "fake-rails-client.crt",
            "client.crt",
            "FAKE_RAILS_CONTROL_CLIENT_CERT_PATH",
        ));
        uploads.push((
            "fake-rails-client.key",
            "client.key",
            "FAKE_RAILS_CONTROL_CLIENT_KEY_PATH",
        ));
    }
    for (source_file, remote_file, env_key) in uploads {
        let source = pki.join(source_file);
        let bytes = std::fs::read(&source).map_err(|error| {
            format!(
                "Sandbox provider seed needs internal PKI file {}: {error}",
                source.display()
            )
        })?;
        let remote_path = format!("{directory}/{remote_file}");
        runner
            .upload(&remote_path, 0o400, &bytes)
            .map_err(|error| {
                format!(
                    "upload seed control credential on {}: {error}",
                    core_host.name
                )
            })?;
        if env_key == "FAKE_RAILS_CONTROL_CA_PATH" {
            synth_aliases.push(("FAKE_RAILS_CA_CERT_PATH".to_owned(), remote_path.clone()));
        }
        sandbox_env.push((env_key.to_owned(), remote_path));
    }
    sandbox_env.extend(synth_aliases);
    Ok(Some(directory))
}

/// Converge the owner-maintained `system_execution_plane` testing-server flags for one database.
///
/// The deploy must set these flags to the signed deployment policy on every migrate:
/// - production / ordinary Live: `allow_fake_rails=false`, `allow_official_sandbox_on_live=false`;
/// - attested non-production testing server Live: `allow_fake_rails=true` and
///   `allow_official_sandbox_on_live` from the explicit policy flag;
/// - Sandbox database: `plane='SANDBOX'` with both Live-only flags false.
///
/// The runtime app role is deliberately forbidden from changing the row, so the deploy runs this
/// SQL as the local `postgres` superuser on the database host (managed clusters), idempotently.
#[allow(clippy::too_many_arguments)]
fn converge_execution_plane_policy(
    config: &PgctlConfig,
    core_host: &Host,
    db_name: &str,
    plane: &str,
    allow_fake_rails: bool,
    allow_official_sandbox_on_live: bool,
    known_hosts: &mut KnownHosts,
    secrets: Option<&crate::secrets::SecretMap>,
    sudo_password_env: &str,
    policy: KnownHostsPolicy,
    bin: &str,
    migration_env: &[(String, String)],
) -> Result<(), String> {
    if !config.database.is_managed() {
        // External/operator-managed PostgreSQL: converge the owner policy through the deployed
        // core-rs binary using the migrated owner DSN (the schema owner owns the table and the
        // guard trigger allows the owner). No local postgres superuser/psql is required (POL-05).
        let mut runner = connect_host(core_host, known_hosts, secrets, sudo_password_env, policy)?;
        let stdin = crate::db_urls::stdin_env_block(migration_env)?;
        let mut flags = String::new();
        if allow_fake_rails {
            flags.push_str(" --allow-fake-rails");
        }
        if allow_official_sandbox_on_live {
            flags.push_str(" --allow-official-sandbox-on-live");
        }
        let script = format!(
            "set -eu\n\
             unset MTLS_CA_CERT_PATH MTLS_SERVER_CERT_PATH MTLS_SERVER_KEY_PATH MTLS_CRL_PATH \\
               OBJECT_STORAGE_TLS_CA_PATH OBJECT_STORAGE_TLS_CLIENT_CERT_PATH OBJECT_STORAGE_TLS_CLIENT_KEY_PATH\n\
             {prelude}{bin} migrate plane-policy --plane {plane}{flags}\n",
            prelude = crate::db_urls::STDIN_ENV_PRELUDE,
            bin = bin,
            plane = shell_quote(plane),
            flags = flags,
        );
        let out = runner
            .run_privileged_with_stdin(&script, Duration::from_secs(120), &stdin)
            .map_err(|error| {
                format!(
                    "converge external execution-plane policy on {} ({db_name}): {error}",
                    core_host.name
                )
            })?;
        let _ = runner.close();
        if !out.success() {
            return Err(format!(
                "converge external execution-plane policy on {} ({db_name}) failed: {}",
                core_host.name,
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        return Ok(());
    }
    let db_host = config
        .hosts
        .iter()
        .find(|host| {
            host.has_role(Role::PgPrimary)
                || host.has_role(Role::Db)
                || host.has_role(Role::AuditDb)
                || host.has_role(Role::LogDb)
        })
        .unwrap_or(core_host);
    let port = config.database.port;
    let db_ident = db_name.replace('"', "\"\"");
    let plane = plane.to_ascii_uppercase();
    if !matches!(plane.as_str(), "LIVE" | "SANDBOX") {
        return Err(format!("invalid execution plane '{plane}'"));
    }
    let sql = format!(
        "INSERT INTO system_execution_plane (id, plane, allow_fake_rails, allow_official_sandbox_on_live, updated_at)          VALUES (1, '{plane}', {fake}, {official}, now())          ON CONFLICT (id) DO UPDATE SET plane = EXCLUDED.plane,            allow_fake_rails = EXCLUDED.allow_fake_rails,            allow_official_sandbox_on_live = EXCLUDED.allow_official_sandbox_on_live,            updated_at = now();",
        fake = if allow_fake_rails { "true" } else { "false" },
        official = if allow_official_sandbox_on_live {
            "true"
        } else {
            "false"
        },
    );
    let script = format!(
        "set -eu\n         su - postgres -c \"psql -v ON_ERROR_STOP=1 -p {port} -d \\\"{db_ident}\\\" -c {sql_q}\"\n",
        sql_q = shell_quote(&format!(
            "{}; SELECT count(*) FROM system_execution_plane WHERE id = 1 AND plane = '{}' AND allow_fake_rails = {} AND allow_official_sandbox_on_live = {};",
            sql,
            plane,
            if allow_fake_rails { "true" } else { "false" },
            if allow_official_sandbox_on_live {
                "true"
            } else {
                "false"
            }
        ))
    );
    let mut runner = connect_host(db_host, known_hosts, secrets, sudo_password_env, policy)?;
    let out = runner
        .run_privileged(&script, Duration::from_secs(60))
        .map_err(|error| {
            format!(
                "converge execution-plane flags on {}: {error}",
                db_host.name
            )
        })?;
    let _ = runner.close();
    if !out.success() {
        return Err(format!(
            "converge execution-plane flags on {} ({db_name}) failed: {}",
            db_host.name,
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

fn service_matches_only(only: &[String], svc_name: &str) -> bool {
    if only.is_empty() {
        return true;
    }
    if svc_name.ends_with("-nginx") && want_tier(only, &["nginx"]) {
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
    if svc_name.starts_with("pg-postgres") || svc_name.starts_with("postgresql") {
        return want_tier(only, &["postgres", "storage"]);
    }
    if svc_name.starts_with("pg-pgbouncer") {
        return want_tier(only, &["pgbouncer", "storage"]);
    }
    if svc_name.starts_with("pg-redis") {
        return want_tier(only, &["redis", "storage"]);
    }
    if svc_name.starts_with("pg-audit-log") {
        return want_tier(only, &["audit-log", "storage"]);
    }
    if svc_name.starts_with("pg-clamav") {
        return want_tier(only, &["clamav", "storage"]);
    }
    if svc_name.starts_with("pg-minio") {
        return want_tier(only, &["minio", "storage"]);
    }
    if svc_name.starts_with("pg-observability")
        || svc_name.starts_with("prometheus")
        || svc_name.starts_with("grafana")
    {
        return want_tier(only, &["observability"]);
    }
    if svc_name.starts_with("pg-uat-studio") {
        return want_tier(only, &["uat-studio"]);
    }
    true
}

/// Entrypoint for `pgctl up` — 16-stage end-to-end deployment orchestrator.
#[must_use]
pub fn run_up(cli: &Cli, args: &UpArgs) -> Report {
    let started = Instant::now();
    let mut log_lines: Vec<String> = Vec::new();
    let mut stage_timings: Vec<(&'static str, Duration)> = Vec::new();
    let mut stage_mark = Instant::now();
    macro_rules! stage_done {
        ($name:expr) => {{
            let elapsed = stage_mark.elapsed();
            stage_timings.push(($name, elapsed));
            if cli.verbose {
                verbose_progress(
                    true,
                    format!("stage '{}' finished in {}", $name, format_duration(elapsed)),
                );
            }
            stage_mark = Instant::now();
        }};
    }
    macro_rules! progress_log {
        ($($arg:tt)*) => {{
            verbose_progress(cli.verbose, format!($($arg)*));
        }};
    }

    if args.rotate_certs && (!args.only.is_empty() || !args.nodes.is_empty()) {
        return Report::usage("--rotate-certs cannot be combined with --only or --nodes");
    }
    if args.fast
        && (args.fresh
            || args.force_fresh
            || args.rotate_certs
            || args.mode.as_deref() == Some("fresh"))
    {
        return Report::usage(
            "--fast cannot be combined with --fresh, --force-fresh, --rotate-certs or --mode=fresh; initial provisioning and PKI rotation must run the regular pipeline",
        );
    }
    if args.fast && args.offline && !args.dry_run {
        return Report::usage(
            "--fast requires the live batched preflight (remote state + CA fingerprint); remove --offline or use --dry-run",
        );
    }

    // -------------------------------------------------------------------------
    // Stage 1: Load & Validate source (.env or pgctl.toml)
    // -------------------------------------------------------------------------
    let mut loaded =
        match load_deployment_source(cli, args.file.as_deref(), args.secrets.as_deref()) {
            Ok(loaded) => loaded,
            Err(err) => return err.into_report(),
        };

    if args.with_testing_live_emulator {
        if loaded.config.is_production() {
            return Report {
                exit: EXIT_USAGE,
                stdout: Vec::new(),
                stderr: vec![
                    "[TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN] --with-testing-live-emulator is strictly forbidden in production; production Live accepts only official production providers".to_owned(),
                ],
            };
        }
        if !loaded.config.is_testing_server() {
            return Report {
                exit: EXIT_USAGE,
                stdout: Vec::new(),
                stderr: vec![
                    "[TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER] --with-testing-live-emulator requires deployment.testing_server = true (TESTING_SERVER) on a non-production attested testing server".to_owned(),
                ],
            };
        }
        loaded.config.seed.testing_live_emulators = true;
    }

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

    // Hard production refusal: `--fast`, `--skip-state-backup`, and `--skip-pre-deploy-drill`
    // are strictly forbidden in production (no `--i-know-what-i-am-doing` bypass).
    if args.fast && loaded.config.deployment.environment.is_production() {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr: vec![
                "--fast deploy is strictly forbidden for production environments; run a regular deploy instead"
                    .to_owned(),
            ],
        };
    }
    if loaded.config.is_production()
        && (args.skip_state_backup || !loaded.config.state_backup.enabled)
    {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr: vec![
                "--skip-state-backup / DEPLOY_STATE_BACKUP_ENABLED=false is strictly forbidden for production environments; a verified local + Google Drive state backup and restore drill is mandatory before every production deploy"
                    .to_owned(),
            ],
        };
    }
    if loaded.config.is_production() && args.skip_pre_deploy_drill {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr: vec![
                "--skip-pre-deploy-drill is strictly forbidden for production environments"
                    .to_owned(),
            ],
        };
    }
    if let Err(err) =
        crate::agent_guard::check_agent_bypass_flags(args, loaded.config.is_production())
    {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr: vec![err],
        };
    }
    if args.skip_state_backup {
        loaded.config.state_backup.enabled = false;
        push_log!(
            log_lines,
            cli.verbose,
            "  WARN [STATE_BACKUP_SKIPPED_NON_PROD] state backup and bundle restore drill skipped via --skip-state-backup".to_owned()
        );
    }

    // Testing-server attestation (P4-T02): production is refused by validation above; a
    // non-production testing server gets a deploy-signed Ed25519 token bound to deployment
    // name/environment/config fingerprint/expiry. The signing key is persisted in the control
    // host state and never rendered as plaintext config.env.
    let attestation_now = i64::try_from(crate::util::now_unix()).unwrap_or(i64::MAX);
    if let Err(err) = crate::attestation::prepare_loaded(&mut loaded, attestation_now) {
        return Report::failure(format!("testing-server attestation: {err}"));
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
    // `materialize_state` writes the merged map (explicit secrets, compiled `.env` secrets and
    // derived attestation material) to the state `secrets.env`; credential resolution must see
    // those derived values even when the operator passed `--secrets`.
    let effective_secrets_path = {
        let state_secrets = loaded.state_root.join("secrets.env");
        if state_secrets.is_file() {
            Some(state_secrets)
        } else {
            args.secrets.clone()
        }
    };
    let cp_path = loaded.state_root.join("checkpoints.json");
    let effective_resume = args.resume && !args.no_resume && !args.fresh && !args.force_fresh;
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
            };
        }
    };
    // Fast deploys keep one authenticated SSH session per host across preflight/upload/activation.
    // The pool closes every session when `run_up` returns (Drop).
    let host_pool = HostSessionPool::new();
    let secrets_ref = &loaded.secrets;
    let sudo_env_ref = &args.sudo_password_env;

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
    push_log!(
        log_lines,
        cli.verbose,
        format!(
            "[1/16] loaded {} deployment ({} host(s), {} planned service(s))",
            loaded.config.deployment.environment.as_str(),
            loaded.config.hosts.len(),
            plan_data.services.len()
        )
    );
    stage_done!("load & validate");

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
    // `--fast` reuses 24 h telemetry and performs one batched probe per host (connectivity,
    // remote deploy state, CA fingerprint, unit/env/portal hashes) instead of the full P0-P3
    // hardware/port scan. The CA identity check always runs; a stale local CA can never silently
    // replace the target's CA.
    let mut fast_host_probes: BTreeMap<String, fast_deploy::FastHostProbe> = BTreeMap::new();
    progress_log!(
        "[2/16] preflight starting (fast={}, offline={}, skip_preflight={}, stop_unmanaged={})",
        args.fast,
        args.offline,
        args.skip_preflight,
        args.stop_unmanaged
    );
    let preflight = if args.fast && !args.offline && !args.dry_run {
        let default_kh = default_known_hosts();
        let hint_program = crate::ssh::host_key_cli_program();
        let hint_ctx = crate::ssh::HostKeyHintContext {
            program: &hint_program,
            source_flag: if loaded.is_env_source {
                "--env"
            } else {
                "--file"
            },
            source_path: &loaded.source_path,
            known_hosts_path: (known_hosts_path != default_kh)
                .then_some(known_hosts_path.as_path()),
        };
        let outcome = fast_deploy::fast_preflight(
            &loaded.config,
            &plan_data,
            &loaded.state_root,
            &mut known_hosts,
            Some(secrets_ref),
            sudo_env_ref,
            effective_policy,
            &host_pool,
            &hint_ctx,
        );
        fast_host_probes = outcome.probes;
        outcome.report
    } else {
        let report = if args.skip_preflight {
            evaluate_preflight(
                &loaded,
                false,
                args.stop_unmanaged,
                Some(&known_hosts_path),
                &args.sudo_password_env,
                Some(effective_policy),
                args.rotate_certs,
            )
        } else {
            evaluate_preflight(
                &loaded,
                !args.offline,
                args.stop_unmanaged,
                Some(&known_hosts_path),
                &args.sudo_password_env,
                Some(effective_policy),
                args.rotate_certs,
            )
        };
        // Warm the fast-deploy telemetry cache after a regular live preflight so the first fast
        // deploy does not pay for a full telemetry probe.
        if !args.offline && !args.skip_preflight && !args.dry_run {
            for (host_name, telemetry) in &report.telemetry {
                let path = fast_deploy::telemetry_cache_path(&loaded.state_root, host_name);
                let _ = fast_deploy::write_telemetry_cache(&path, telemetry);
            }
        }
        report
    };
    if preflight.error_count() > 0 {
        let mut stderr = Vec::new();
        for f in preflight
            .findings
            .iter()
            .filter(|f| f.severity == PreflightSeverity::Error)
        {
            stderr.push(format!(
                "[{}] {}@{}: {}",
                f.phase, f.code, f.host, f.message
            ));
            if let Some(hint) = &f.remediation {
                stderr.push(format!("  hint: {hint}"));
            }
        }
        if stderr.is_empty() {
            stderr.push("preflight check failed".to_owned());
        }
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: log_lines,
            stderr,
        };
    }
    for finding in preflight
        .findings
        .iter()
        .filter(|finding| finding.severity != PreflightSeverity::Error)
    {
        push_log!(
            log_lines,
            cli.verbose,
            format!(
                "  WARN [{}] {}@{}: {}",
                finding.phase, finding.code, finding.host, finding.message
            )
        );
    }
    // First-time host detection: fast deploys never provision a bare host. The remote state
    // ledger must show at least one completed bootstrap (a regular deploy).
    if args.fast && !args.offline && !args.dry_run {
        for host in loaded
            .config
            .hosts
            .iter()
            .filter(|host| host_selected(&args.nodes, &host.name))
        {
            let bootstrapped = fast_host_probes
                .get(&host.name)
                .and_then(|probe| probe.state.as_ref())
                .is_some_and(|state| state.bootstrapped_at_unix > 0);
            if !bootstrapped {
                return Report {
                    exit: EXIT_PRECONDITION,
                    stdout: log_lines,
                    stderr: vec![format!(
                        "[FAST_HOST_NOT_BOOTSTRAPPED] {}: /var/lib/pgctl/state.json is missing or was never bootstrapped; run a regular deploy before using --fast",
                        host.name
                    )],
                };
            }
        }
    }
    push_log!(
        log_lines,
        cli.verbose,
        format!(
            "[2/16] preflight passed ({} finding(s), mode={})",
            preflight.findings.len(),
            if args.fast {
                "fast"
            } else if args.offline || args.skip_preflight {
                "offline"
            } else {
                "live"
            }
        )
    );
    stage_done!("preflight");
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
    if args.allow_migration_without_backup
        && loaded.config.is_production()
        && !args.i_know_what_i_am_doing
    {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: log_lines,
            stderr: vec![
                "--allow-migration-without-backup is refused in production without --i-know-what-i-am-doing"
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
    if args.fast && mode_plan.fleet_mode == pg_deploy_plan::mode::ResolvedDeployMode::Fresh {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: log_lines,
            stderr: vec![
                "fast deploy resolved to fresh mode; run a regular deploy to provision the host first"
                    .to_owned(),
            ],
        };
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
    push_log!(
        log_lines,
        cli.verbose,
        format!(
            "[3/16] resolved modes (fleet={}, storage={storage_mode_str}, {} host allocation(s))",
            mode_plan.fleet_mode.as_str(),
            resource_plan.hosts.len()
        )
    );
    stage_done!("mode & resource plan");

    // Checkpoints are only reusable for exactly the same config, selection and PKI rotation.
    // `--fresh`/`--force-fresh` always start from an empty checkpoint.
    let fingerprint = run_fingerprint(&loaded.config, loaded.source_sha256.as_deref(), args);
    if args.fresh || args.force_fresh || storage_mode_str == "fresh" {
        cp = UpCheckpoints {
            fingerprint: Some(fingerprint.clone()),
            ..UpCheckpoints::default()
        };
    } else {
        cp = apply_fingerprint(cp, &fingerprint);
    }
    if let Err(err) = cp.save(&cp_path) {
        return Report::failure(format!("save checkpoints: {err}"));
    }

    // A fresh pre-wipe drops every data-bearing database. Refuse an --only selection that neither
    // owns that data nor runs the migrations that recreate it *before* the build/PKI/release
    // stages: a refused run must not mint certificates or poison the next deploy.
    if (args.fresh || args.force_fresh || storage_mode_str == "fresh") && !args.only.is_empty() {
        let includes_storage = want_tier(
            &args.only,
            &["storage", "postgres", "pgbouncer", "redis", "audit-log"],
        );
        let includes_migrate = want_tier(&args.only, &["core", "migrate"]);
        if !includes_storage || !includes_migrate {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: log_lines,
                stderr: vec![
                    "fresh/force-fresh would wipe the databases, but --only excludes the storage \
                     and/or migration tiers; include them or use --update"
                        .to_owned(),
                ],
            };
        }
    }

    // -------------------------------------------------------------------------
    // Stage 4: Build Artifacts (Rust + enabled Portals / UAT)
    // -------------------------------------------------------------------------
    let repo_root = find_repo_root(args.repo_root.as_deref()).ok();
    let rust_profile = resolve_rust_profile(args.fast, args.fast_build);
    let mut bin_dir = args.bin_dir.clone();
    let mut built_portals = false;
    let mut built_uat = false;

    // Every enabled portal (derived from the planned host roles), in a stable order.
    let enabled_portals: Vec<&str> = [
        ("admin-front", Role::Admin),
        ("merchant-front", Role::Merchant),
        ("checkout-front", Role::Checkout),
        ("fake-rails-front", Role::FakeRails),
    ]
    .iter()
    .filter(|(_, role)| !loaded.config.hosts_with_role(*role).is_empty())
    .map(|(dir, _)| *dir)
    .collect();
    let uat_enabled = crate::service_uat::enabled(&loaded.config);

    // Changed-target auto-scoping (`--fast` without `--only`/`--no-auto-scope`).
    // The baseline is the last successful fast deploy; uncommitted working-tree changes are
    // always included, which is exactly what `/quick` iteration needs.
    let mut fast_scope_state: Option<fast_scope::FastScope> = None;
    if args.fast && !args.no_auto_scope && args.only.is_empty() {
        if let Some(repo) = repo_root.as_ref() {
            let baseline_path = fast_scope::state_path(&loaded.state_root);
            let previous = fast_scope::load_state(&baseline_path);
            // A single scope covers every host. Use the baseline only when every selected host
            // records the same commit; otherwise (mixed baselines) rebuild every enabled role so
            // a `--nodes` subset can never silently skip another host's changes.
            let selected_names: Vec<String> = loaded
                .config
                .hosts
                .iter()
                .filter(|host| host_selected(&args.nodes, &host.name))
                .map(|host| host.name.clone())
                .collect();
            let baseline_commit: Option<String> = previous.as_ref().and_then(|state| {
                let commits: BTreeSet<String> = selected_names
                    .iter()
                    .map(|host| {
                        state
                            .hosts
                            .get(host)
                            .cloned()
                            .unwrap_or_else(|| state.commit.clone())
                    })
                    .collect();
                (commits.len() == 1).then(|| commits.into_iter().next().unwrap_or_default())
            });
            let previous_commit = baseline_commit.clone();
            let mut scope = if let (Some(_), Some(baseline)) =
                (previous.as_ref(), baseline_commit.as_deref())
            {
                match fast_scope::collect_dirty_paths(repo, Some(baseline)) {
                    Ok(paths) => match CrateImpact::from_cargo_metadata(repo) {
                        Some(impact) => fast_scope::selection_from_paths(
                            &paths,
                            &impact,
                            &enabled_portals,
                            uat_enabled,
                            previous_commit.clone(),
                        ),
                        None => {
                            push_log!(
                                log_lines,
                                cli.verbose,
                                "  WARN fast auto-scope: cargo metadata unavailable; selecting every enabled role"
                                    .to_owned()
                            );
                            fast_scope::initial_scope(
                                &enabled_portals,
                                uat_enabled,
                                previous_commit.clone(),
                            )
                        }
                    },
                    Err(error) => {
                        push_log!(
                            log_lines,
                            cli.verbose,
                            format!(
                                "  WARN fast auto-scope: {error}; selecting every enabled role"
                            )
                        );
                        fast_scope::initial_scope(
                            &enabled_portals,
                            uat_enabled,
                            previous_commit.clone(),
                        )
                    }
                }
            } else {
                fast_scope::initial_scope(&enabled_portals, uat_enabled, previous_commit)
            };
            // An explicit `--with-portals` is a force flag: keep every enabled portal in scope.
            if args.with_portals {
                scope.portals = enabled_portals.iter().map(|p| (*p).to_owned()).collect();
            }
            if scope.is_empty() {
                push_log!(
                    log_lines,
                    cli.verbose,
                    "  fast auto-scope: no deployable changes in the working tree".to_owned()
                );
            }
            push_log!(log_lines, cli.verbose, scope.summary());
            fast_scope_state = Some(scope);
        }
    }

    // The single `.env` is the source of truth: whenever an edge/fake-rails role is part of
    // the deployment, its portal is built and rolled out automatically. `--only` still scopes
    // the run, and `--with-portals` remains a force flag.
    let portal_roles_enabled = !enabled_portals.is_empty();
    let want_portals = if let Some(scope) = fast_scope_state.as_ref() {
        !scope.portals.is_empty()
    } else {
        args.with_portals
            || if args.only.is_empty() {
                portal_roles_enabled
            } else {
                want_tier(
                    &args.only,
                    &["portals", "admin", "merchant", "checkout", "fake-rails"],
                )
            }
    };
    let want_uat = if let Some(scope) = fast_scope_state.as_ref() {
        args.with_uat || scope.uat
    } else {
        args.with_uat || uat_enabled || want_tier(&args.only, &["uat-studio"])
    };
    let portal_dirs: Vec<String> = if let Some(scope) = fast_scope_state.as_ref() {
        scope.portals.clone()
    } else if want_portals {
        enabled_portals
            .iter()
            .map(|dir| (*dir).to_owned())
            .collect()
    } else {
        Vec::new()
    };
    let rust_packages_override: Option<Vec<String>> = fast_scope_state
        .as_ref()
        .map(|scope| scope.rust_packages.clone());

    if !args.skip_build && !args.dry_run && !should_skip(&cp, effective_resume, "build") {
        progress_log!(
            "[4/16] build starting (profile={:?}, rust_packages={}, portals={:?}, uat={}, rebuild={})",
            rust_profile,
            rust_packages_override
                .as_ref()
                .map_or_else(|| packages_for_only(&args.only).len().to_string(), |p| format!("{} scoped", p.len())),
            portal_dirs,
            want_uat,
            args.rebuild
        );
        let Some(repo) = repo_root.as_ref() else {
            return Report::failure(
                "could not locate workspace root (`backend-rs/Cargo.toml`); pass --repo-root or --skip-build --bin-dir <PATH>",
            );
        };
        let tel_refs: Vec<&HostTelemetry> = preflight.telemetry.values().collect();
        let strategy = resolve_strategy(loaded.config.deployment.build_strategy, &tel_refs);
        match strategy {
            EffectiveBuildStrategy::Local => {
                let concurrent = std::env::var("PGCTL_BUILD_CONCURRENT").as_deref() == Ok("1")
                    && match rust_packages_override.as_ref() {
                        Some(packages) => !packages.is_empty(),
                        None => !packages_for_only(&args.only).is_empty(),
                    }
                    && !portal_dirs.is_empty();
                let build_rust = || {
                    build_rust_release(
                        repo,
                        args.bin_dir.as_deref(),
                        false,
                        true,
                        &args.only,
                        rust_profile,
                        rust_packages_override.as_deref(),
                    )
                };
                let build_portals = || {
                    let refs: Vec<&str> = portal_dirs.iter().map(String::as_str).collect();
                    build_frontends(
                        repo,
                        &loaded.state_root.join("build-cache"),
                        &refs,
                        want_uat,
                        args.rebuild,
                        false,
                        args.fast,
                    )
                };
                let (rust_result, portal_result) = if concurrent {
                    std::thread::scope(|scope| {
                        let rust = scope.spawn(build_rust);
                        let portals = scope.spawn(build_portals);
                        let rust = rust
                            .join()
                            .unwrap_or_else(|_| Err("rust build worker panicked".to_owned()));
                        let portals = portals
                            .join()
                            .unwrap_or_else(|_| Err("portal build worker panicked".to_owned()));
                        (rust, portals)
                    })
                } else {
                    (build_rust(), build_portals())
                };
                match rust_result {
                    Ok((dir, _rebuilt)) => {
                        bin_dir = Some(dir);
                    }
                    Err(err) => return Report::failure(format!("rust release build: {err}")),
                }
                match portal_result {
                    Ok((p_list, uat)) => {
                        built_portals = !portal_dirs.is_empty() && !p_list.is_empty();
                        built_uat = uat;
                    }
                    Err(err) => return Report::failure(format!("frontend build: {err}")),
                }
            }
            EffectiveBuildStrategy::Remote => {
                push_log!(
                    log_lines,
                    cli.verbose,
                    "[4/16] build strategy=remote (using pre-built bin_dir / remote binaries)"
                        .to_owned(),
                );
            }
            EffectiveBuildStrategy::Skip => {
                push_log!(
                    log_lines,
                    cli.verbose,
                    "[4/16] build skipped per [build].strategy".to_owned()
                );
            }
        }
        let _ = mark_done(&mut cp, &cp_path, "build");
    } else {
        push_log!(
            log_lines,
            cli.verbose,
            format!(
                "[4/16] build {}",
                if args.dry_run {
                    "(dry-run)"
                } else {
                    "skipped/resumed"
                }
            )
        );
        stage_done!("build");
    }

    // A resumed/`--skip-build` run must still publish portals that were built earlier: the
    // dist directories and hashes are on disk, so treat them as built instead of silently
    // leaving the previous release online.
    if want_portals && !built_portals && !args.dry_run {
        if let Some(repo) = repo_root.as_ref() {
            let dists_ready = if portal_dirs.is_empty() {
                false
            } else {
                portal_dirs
                    .iter()
                    .all(|dir| repo.join(dir).join("dist").is_dir())
            };
            if dists_ready {
                built_portals = true;
            } else if !args.skip_build {
                return Report::failure(
                    "portal sources are enabled but no dist/ bundles were produced; remove --skip-build or run `bun run build` in each *-front directory",
                );
            }
        }
    }

    let resolved_bin_dir = bin_dir.unwrap_or_else(|| {
        repo_root
            .as_ref()
            .map(|r| {
                if args.fast {
                    default_bin_dir(&r.join("backend-rs"), rust_profile)
                } else {
                    r.join("backend-rs/target/release")
                }
            })
            .unwrap_or_else(|| PathBuf::from("backend-rs/target/release"))
    });

    // -------------------------------------------------------------------------
    // Stage 5: Internal PKI (Root/Intermediate CA + Leaf Issuance / Rotation)
    // -------------------------------------------------------------------------
    let pki_dir = util::expand_tilde(Path::new(&loaded.config.tls.pki_dir));
    // Preflight normally checks the target CA; when the operator skips it, repeat the check here
    // before any certificate is generated or uploaded. A stale/missing control-host PKI must not
    // silently rotate the target's CA.
    if !args.dry_run && args.skip_preflight && !args.offline && !args.rotate_certs {
        let pki_errors = pki_identity_errors(
            &loaded,
            &plan_data,
            &mut known_hosts,
            Some(secrets_ref),
            sudo_env_ref,
            effective_policy,
        );
        if !pki_errors.is_empty() {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: log_lines,
                stderr: pki_errors,
            };
        }
    }
    let pki_present =
        pki_dir.join("internal-ca.crt").is_file() && pki_dir.join("internal-ca.key").is_file();
    if !args.dry_run
        && pki_stage_required(
            should_skip(&cp, effective_resume, "pki"),
            args.rotate_certs,
            pki_present,
        )
    {
        progress_log!(
            "[5/16] internal PKI starting (dir={}, rotate_certs={}, rotate={})",
            pki_dir.display(),
            args.rotate_certs,
            args.rotate_certs
        );
        let pki_paths = PkiPaths::new(&pki_dir);
        let fast_pki_ready = args.fast && fast_deploy::pki_ready_for_fast(&pki_dir);
        if fast_pki_ready {
            push_log!(
                log_lines,
                cli.verbose,
                "[5/16] internal PKI valid > 7 days (fast skip)".to_owned()
            );
            let _ = mark_done(&mut cp, &cp_path, "pki");
        } else {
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
                return fail_with_subreport(log_lines, r);
            }
            let _ = mark_done(&mut cp, &cp_path, "pki");
        }
    }
    push_log!(
        log_lines,
        cli.verbose,
        format!("[5/16] internal PKI ready at {}", pki_dir.display())
    );
    stage_done!("internal PKI");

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
        .or_else(|| {
            repo_root
                .as_ref()
                .and_then(|repo| fast_scope::current_commit(repo))
        })
        .unwrap_or_else(|| "local".to_owned());
    let release_id = if args.fast {
        format!("fast-{commit}-{}-{}", util::now_unix(), std::process::id())
    } else {
        format!("{version}-{commit}")
    };
    let releases_out = loaded.state_root.join("releases").join(&release_id);
    let remote_release_root = format!("/opt/pg/releases/{release_id}");

    // Fast deploys bypass the monolithic archive/SBOM entirely: binaries are compressed and
    // streamed individually and unchanged ones are hard-linked on the target.
    if !args.dry_run && !args.fast && !should_skip(&cp, effective_resume, "release") {
        progress_log!(
            "[6/16] release package starting (release={}, bin_dir={})",
            release_id,
            resolved_bin_dir.display()
        );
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
                cp.sbom_path = Some(built.sbom_path.display().to_string());
                cp.release_dir = Some(remote_release_root.clone());
                let _ = mark_done(&mut cp, &cp_path, "release");
            }
            Err(err) => return Report::failure(format!("release package: {err}")),
        }
    }
    if args.fast {
        push_log!(
            log_lines,
            cli.verbose,
            format!("[6/16] fast release prepared ({release_id}; archive/SBOM bypassed)")
        );
    } else {
        push_log!(
            log_lines,
            cli.verbose,
            format!("[6/16] release artifact prepared ({release_id})")
        );
    }
    stage_done!("release package");

    // -------------------------------------------------------------------------
    // Stage 6b: Control-Host State Backup, Google Drive Mirror & Bundle Drill
    // -------------------------------------------------------------------------
    if loaded.config.state_backup.enabled {
        progress_log!(
            "[6b/16] control-host state backup & Google Drive round-trip drill starting (release={}, dry_run={}, fast_reuse={})",
            release_id, args.dry_run, args.fast
        );
        if let Err(err) = run_stage_6b_state_backup(
            &loaded,
            &known_hosts_path,
            &release_id,
            &commit,
            args.fast,
            args.dry_run,
            cli.verbose,
            &mut log_lines,
        ) {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: log_lines,
                stderr: vec![err],
            };
        }
    }
    stage_done!("state backup & bundle drill");

    if args.dry_run {
        log_lines
            .push("[7-16/16] dry-run mode enabled: stopping before remote mutations".to_owned());
        push_log!(
            log_lines,
            cli.verbose,
            format!(
                "ready to deploy {} to {} host(s)",
                release_id,
                loaded.config.hosts.len()
            )
        );
        return Report::ok(log_lines);
    }

    // -------------------------------------------------------------------------
    // Stage 6c: Pre-Deploy Live Server Backup & Scratch Restore Drill (update)
    // -------------------------------------------------------------------------
    let mut pre_deploy_backup_passed = false;
    if storage_mode_str == "update"
        && loaded.config.services.backup.enabled
        && loaded.config.state_backup.require_server_drill_on_update
        && !args.fast
        && !args.skip_pre_deploy_drill
    {
        if let Some(backup_host) = loaded
            .config
            .hosts
            .iter()
            .find(|h| h.roles.contains(&Role::Backup) && host_selected(&args.nodes, &h.name))
        {
            progress_log!(
                "[6c/16] pre-deploy server backup & restore drill starting (backup_host={}, backup_engine={}, poll=1s, probe_timeout=5s, max_psql_failures=5)",
                backup_host.name,
                loaded.config.backup.engine.as_str()
            );
            let mut b_runner = match connect_host(
                backup_host,
                &mut known_hosts,
                Some(secrets_ref),
                sudo_env_ref,
                effective_policy,
            ) {
                Ok(r) => r,
                Err(err) => {
                    return Report {
                        exit: EXIT_PRECONDITION,
                        stdout: log_lines,
                        stderr: vec![format!("Stage 6c backup-host connect: {err}")],
                    };
                }
            };
            if crate::state_backup::server_drill::is_daemon_active(&mut b_runner) {
                let backup_addr = if backup_host.private_ip.trim().is_empty() {
                    backup_host.address.trim()
                } else {
                    backup_host.private_ip.trim()
                };
                let drill_started = Instant::now();
                let outcome = crate::state_backup::server_drill::run_full_backup_and_drill(
                    &mut b_runner,
                    &loaded.config,
                    &plan_data,
                    backup_addr,
                    &format!("pre-deploy-{}", util::sanitize_component(&release_id)),
                );
                let _ = b_runner.close();
                match outcome {
                    Ok(ok) => {
                        pre_deploy_backup_passed = true;
                        progress_log!(
                            "[6c/16] pre-deploy backup {} + restore drill {} passed in {}",
                            ok.backup_job_id,
                            ok.drill_id,
                            format_duration(drill_started.elapsed())
                        );
                        push_log!(
                            log_lines,
                            cli.verbose,
                            format!(
                                "[6c/16] pre-deploy server full backup ({}) & scratch restore drill ({}) PASSED",
                                ok.backup_job_id, ok.drill_id
                            )
                        );
                    }
                    Err(err) => {
                        return Report {
                            exit: EXIT_PRECONDITION,
                            stdout: log_lines,
                            stderr: vec![err],
                        };
                    }
                }
            } else {
                let _ = b_runner.close();
                if loaded.config.is_production() {
                    return Report {
                        exit: EXIT_PRECONDITION,
                        stdout: log_lines,
                        stderr: vec![
                            "[PRE_DEPLOY_BACKUP_DAEMON_UNHEALTHY] pg-backup-daemon is not active on the backup host during a production update; restore daemon health before deploying"
                                .to_owned(),
                        ],
                    };
                }
                push_log!(
                    log_lines,
                    cli.verbose,
                    "[6c/16] pg-backup-daemon not yet active (non-prod); server drill deferred until Stage 12".to_owned()
                );
            }
        }
    }
    stage_done!("pre-deploy server drill");

    let selected_hosts: Vec<&Host> = loaded
        .config
        .hosts
        .iter()
        .filter(|h| host_selected(&args.nodes, &h.name))
        .collect();
    let run_id = format!("run-{}", util::now_unix());

    // Infra convergence hash: bootstrap/sysctl/firewall/storage/aux/nginx are skipped by
    // `--fast` when the serialized config and deployment source are unchanged since the last
    // successful deploy. They are never skipped for production (fast is refused there), for an
    // explicit `--only`, or with `--fast-include-infra`.
    let infra_hash_path = loaded.state_root.join("infra.sha256");
    // The engine binary itself renders units/env/nginx/storage; include its hash so a rebuilt
    // `pgctl` (even `--no-auto-scope`, or a clean tree) re-converges infrastructure.
    let pgctl_identity = std::env::current_exe()
        .ok()
        .and_then(|path| util::sha256_file(&path).ok())
        .unwrap_or_default();
    let infra_hash = util::sha256_bytes(
        format!(
            "{}|{}|{}",
            loaded.source_sha256.clone().unwrap_or_default(),
            serde_json::to_string(&loaded.config).unwrap_or_default(),
            pgctl_identity
        )
        .as_bytes(),
    );
    let previous_infra_hash = std::fs::read_to_string(&infra_hash_path)
        .ok()
        .map(|value| value.trim().to_owned());
    let infra_unchanged = args.fast
        && !args.fast_include_infra
        && args.only.is_empty()
        && !fast_scope_state
            .as_ref()
            .is_some_and(|scope| scope.infra_config_dirty)
        && previous_infra_hash.as_deref() == Some(infra_hash.as_str());
    if infra_unchanged {
        push_log!(
            log_lines,
            cli.verbose,
            "  fast: infrastructure/storage/firewall/nginx config unchanged; convergence stages will be skipped"
                .to_owned()
        );
    }

    // -------------------------------------------------------------------------
    // Host OS Bootstrap, Sysctl Tuning, Remote State Ledger & Fresh Emptiness Guard
    // -------------------------------------------------------------------------
    if !should_skip(&cp, effective_resume, "bootstrap") && !infra_unchanged {
        progress_log!(
            "[7/16] host bootstrap, sysctl, pre-wipe guard starting on {} host(s) (storage_mode={}, force_fresh={})",
            selected_hosts.len(),
            storage_mode_str,
            args.force_fresh
        );
        let cfg_ref = &loaded.config;
        let telemetry_ref = &preflight.telemetry;
        let kh_ref = &known_hosts;
        let force_fresh = args.force_fresh;
        let is_fresh_mode = storage_mode_str == "fresh";
        let release_id_ref = &release_id;
        let run_id_ref = &run_id;

        if let Err(err) = run_parallel_hosts(&selected_hosts, max_parallel, |host| {
            let mut local_kh = kh_ref.clone();
            let mut runner = connect_host(
                host,
                &mut local_kh,
                Some(secrets_ref),
                sudo_env_ref,
                effective_policy,
            )?;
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
                let need_wipe = if let Ok(out) =
                    runner.run_privileged(&probe_script, Duration::from_secs(30))
                {
                    let report = parse_fresh_emptiness_probe(
                        &host.name,
                        &String::from_utf8_lossy(&out.stdout),
                    );
                    if report.has_existing_data() && !force_fresh {
                        let _ = runner.close();
                        return Err(format!(
                            "fresh deploy refused on {} with existing data ({}); re-run with --force-fresh to back up and reset",
                            host.name,
                            report.summary()
                        ));
                    }
                    report.has_existing_data() || force_fresh
                } else {
                    force_fresh
                };
                if need_wipe {
                    let wipe_script =
                        pre_wipe_backup_and_reset_script(cfg_ref, host, util::now_unix());
                    runner
                        .run_privileged_checked(&wipe_script, Duration::from_secs(3600))
                        .map_err(|e| format!("pre-wipe reset on {}: {e}", host.name))?;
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
    let firewall_disabled = args.skip_firewall || !loaded.config.network.firewall_enabled;
    if firewall_disabled && loaded.config.is_production() && !args.i_know_what_i_am_doing {
        return Report::failure(
            "skipping the firewall is refused in production without --i-know-what-i-am-doing"
                .to_owned(),
        );
    }
    // Re-apply even on a resumed run: nftables state does not survive a host reboot, while the
    // checkpoint file does. The rendered ruleset is idempotent (delete + recreate) and applying
    // it keeps the network guard present without weakening resume semantics elsewhere.
    if !args.skip_firewall
        && loaded.config.network.firewall_enabled
        && want_tier(&args.only, &["firewall"])
        && !infra_unchanged
    {
        progress_log!(
            "[7/16] applying nftables firewall ruleset on selected hosts (firewall_enabled=true)"
        );
        let r = crate::commands_firewall::run(
            &sub_cli,
            &FirewallCommand::Apply(FirewallApplyArgs {
                file: Some(effective_config_path.clone()),
                execute: true,
                exec: pexec.clone(),
            }),
        );
        print_subreport(cli.verbose, "firewall", &r);
        if r.exit != EXIT_OK {
            return fail_with_subreport(log_lines, r);
        }
        let _ = mark_done(&mut cp, &cp_path, "firewall");
    }
    push_log!(
        log_lines,
        cli.verbose,
        if args.skip_firewall || !loaded.config.network.firewall_enabled {
            "[7/16] host bootstrap & sysctl checked (firewall disabled)".to_owned()
        } else {
            "[7/16] host bootstrap, sysctl & nftables firewall stage checked".to_owned()
        }
    );
    stage_done!("bootstrap & pre-wipe");

    // -------------------------------------------------------------------------
    // Stage 8: Storage Provisioners (`--target all`, resolved fresh/update mode)
    // -------------------------------------------------------------------------
    if want_tier(
        &args.only,
        &["storage", "postgres", "pgbouncer", "redis", "audit-log"],
    ) && !should_skip(&cp, effective_resume, "storage")
        && !infra_unchanged
    {
        let target = if want_tier(&args.only, &["storage"]) || args.only.is_empty() {
            // Data tiers only: the object-storage/backup daemons run release binaries and are
            // provisioned after the upload stage; Nginx has its own stage.
            "storage-tiers"
        } else if args.only.iter().any(|o| o == "postgres") {
            "postgres"
        } else if args.only.iter().any(|o| o == "pgbouncer") {
            "pgbouncer"
        } else if args.only.iter().any(|o| o == "redis") {
            "redis"
        } else {
            "audit-log"
        };
        progress_log!(
            "[8/16] storage provisioning starting (target={}, mode={})",
            target,
            storage_mode_str
        );
        let r = crate::commands_provision::run(
            &sub_cli,
            &ProvisionCommand::Apply(ProvisionApplyArgs {
                file: Some(effective_config_path.clone()),
                target: target.to_owned(),
                mode: storage_mode_str.to_owned(),
                out: None,
                nodes: args.nodes.clone(),
                exec: pexec.clone(),
            }),
        );
        print_subreport(cli.verbose, "storage", &r);
        if r.exit != EXIT_OK {
            return fail_with_subreport(log_lines, r);
        }
        let _ = mark_done(&mut cp, &cp_path, "storage");
    }
    push_log!(
        log_lines,
        cli.verbose,
        format!("[8/16] storage tier stage checked (mode={storage_mode_str})")
    );
    stage_done!("storage provisioning");

    // -------------------------------------------------------------------------
    // Stage 10: Parallel Streaming Binaries, Portal `dist/` Bundles & UAT Studio Upload
    // -------------------------------------------------------------------------
    if !should_skip(&cp, effective_resume, "upload") {
        progress_log!(
            "[10/16] release upload starting (hosts={}, fast={}, portals={:?}, uat={})",
            selected_hosts.len(),
            args.fast,
            portal_dirs,
            built_uat
        );
        let mut portal_archives: BTreeMap<String, PathBuf> = BTreeMap::new();
        if let Some(repo) = repo_root.as_ref() {
            if built_portals || args.skip_build {
                // Regular deploys package every enabled portal. Fast deploys package only the
                // portals selected by auto-scope so an unchanged portal is never re-uploaded.
                let portals_to_package: BTreeSet<&str> = if args.fast {
                    match fast_scope_state.as_ref() {
                        Some(scope) => scope
                            .portals
                            .iter()
                            .map(|portal| portal_short_name(portal))
                            .collect(),
                        None => enabled_portals
                            .iter()
                            .map(|portal| portal_short_name(portal))
                            .collect(),
                    }
                } else {
                    enabled_portals
                        .iter()
                        .map(|portal| portal_short_name(portal))
                        .collect()
                };
                for (short, dir_name, kind) in [
                    (
                        "admin",
                        "admin-front",
                        pg_deploy_plan::portal::PortalKind::Admin,
                    ),
                    (
                        "merchant",
                        "merchant-front",
                        pg_deploy_plan::portal::PortalKind::Merchant,
                    ),
                    (
                        "checkout",
                        "checkout-front",
                        pg_deploy_plan::portal::PortalKind::Checkout,
                    ),
                    (
                        "fake-rails",
                        "fake-rails-front",
                        pg_deploy_plan::portal::PortalKind::FakeRails,
                    ),
                ] {
                    let rt_cfg = loaded
                        .state_root
                        .join(format!("portal-{short}-runtime-config.js"));
                    let js = pg_deploy_plan::portal::render_runtime_config_js(
                        &loaded.config,
                        &plan_data,
                        kind,
                    );
                    let rt_opt = util::write_atomic(&rt_cfg, js.as_bytes(), 0o644)
                        .ok()
                        .map(|()| rt_cfg);
                    if !portals_to_package.contains(short) {
                        continue;
                    }
                    let tar_out = loaded.state_root.join(format!("portal-{short}.tar.zst"));
                    if let Ok(true) = package_portal_dist_tarball(
                        repo,
                        dir_name,
                        rt_opt.as_deref(),
                        &tar_out,
                        args.fast,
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

        if args.fast {
            // Delta fast path: one probe per host, hard-link unchanged bins, stream only changed
            // `zstd -1` binaries and portals. No monolithic archive, no manifest adoption.
            let changed_bins: BTreeSet<String> = match fast_scope_state.as_ref() {
                Some(scope) => scope.rust_packages.iter().cloned().collect(),
                None => packages_for_only(&args.only)
                    .iter()
                    .map(|package| (*package).to_owned())
                    .collect(),
            };
            let changed_portals: BTreeSet<String> = match fast_scope_state.as_ref() {
                Some(scope) => scope
                    .portals
                    .iter()
                    .map(|portal| portal_short_name(portal).to_owned())
                    .collect(),
                None => portal_dirs
                    .iter()
                    .map(|portal| portal_short_name(portal).to_owned())
                    .collect(),
            };
            let core_probe_missing_db_assets = loaded.config.hosts.iter().any(|host| {
                host.roles.contains(&Role::Core)
                    && host_selected(&args.nodes, &host.name)
                    && fast_host_probes
                        .get(&host.name)
                        .is_some_and(|probe| probe.migration_hashes.is_empty())
            });
            let need_db_assets = changed_bins.contains("core-rs")
                || core_probe_missing_db_assets
                || fast_scope_state
                    .as_ref()
                    .is_some_and(|scope| scope.migrations_dirty);
            let db_archive: Option<PathBuf> = if need_db_assets {
                match repo_root.as_ref() {
                    Some(repo) => {
                        let archive = loaded.state_root.join("fast-db.tar.zst");
                        if let Err(error) = fast_deploy::package_directory_zstd(
                            &repo.join("backend-rs/db"),
                            &archive,
                        ) {
                            return Report::failure(format!("package db assets: {error}"));
                        }
                        Some(archive)
                    }
                    None => None,
                }
            } else {
                None
            };
            let db_archive_ref = db_archive.as_deref();
            let aux_daemons_changed = changed_bins.iter().any(|package| {
                package == "backup-daemon-rs"
                    || package == "object-storage-daemon-rs"
                    || package == "wal-fetch"
            });
            let flip_global_early = (!changed_bins.is_empty() && switch_global_release(&args.only))
                || aux_daemons_changed
                // Fake Rails is non-handoff and its unit executes `/opt/pg/current/bin`; flip the
                // shared link before Stage 11 so a service install/restart already runs the new
                // binary instead of the previous release.
                || changed_bins.contains("fake-rails-rs");
            let kh_ref = &known_hosts;
            let bins_ref = &changed_bins;
            let portals_ref = &changed_portals;
            let archives_ref = &portal_archives;
            let rbin = &resolved_bin_dir;
            let rel_root = &remote_release_root;
            let rel_id_str = &release_id;
            let keep = usize::try_from(loaded.config.deployment.keep_releases.max(1)).unwrap_or(1);
            let state_root_ref = &loaded.state_root;
            let outcome = run_parallel_hosts(&selected_hosts, max_parallel, |host| {
                let mut local_kh = kh_ref.clone();
                fast_upload_host(
                    host,
                    &loaded.config,
                    &plan_data,
                    &mut local_kh,
                    Some(secrets_ref),
                    sudo_env_ref,
                    effective_policy,
                    rel_root,
                    rel_id_str,
                    rbin,
                    bins_ref,
                    portals_ref,
                    archives_ref,
                    db_archive_ref,
                    flip_global_early,
                    state_root_ref,
                    keep,
                    &host_pool,
                )
                .map(|probe| (host.name.clone(), probe))
            });
            match outcome {
                Ok(probes) => {
                    for (host_name, probe) in probes {
                        if probe.state.is_some()
                            || !probe.bin_hashes.is_empty()
                            || !probe.portal_hashes.is_empty()
                        {
                            fast_host_probes.insert(host_name, probe);
                        }
                    }
                }
                Err(err) => return Report::failure(err),
            }
        } else {
            let kh_ref = &known_hosts;
            let cfg_ref = &loaded.config;
            let bins_map = &rs_services_by_host;
            let portal_map = &portal_archives;
            let rbin = &resolved_bin_dir;
            let rel_root = &remote_release_root;
            let rel_id_str = &release_id;
            let keep_portal_releases = loaded.config.deployment.keep_releases.max(1);
            let multi_portal_hosts: BTreeMap<&str, bool> = [
                ("admin", cfg_ref.hosts_with_role(Role::Admin).len() > 1),
                (
                    "merchant",
                    cfg_ref.hosts_with_role(Role::Merchant).len() > 1,
                ),
                (
                    "checkout",
                    cfg_ref.hosts_with_role(Role::Checkout).len() > 1,
                ),
                ("fake-rails", false),
            ]
            .into_iter()
            .collect();
            // The signed release archive (`bin/`, `share/db` migrations + SQL assets, rendered
            // units, SBOM) is the unit of delivery; per-binary streaming is only a fallback.
            let release_archive: Option<PathBuf> = cp
                .archive_path
                .as_deref()
                .map(PathBuf::from)
                .filter(|path| path.is_file());
            let archive_ref = &release_archive;
            // Content-addressed release reuse: a re-run with the same manifest (same release id and
            // archive bytes) does not re-upload 45+ MB over a slow link. The marker is written only
            // after a successful extraction.
            let archive_sha = release_archive
                .as_ref()
                .and_then(|path| util::sha256_file(path).ok());
            let archive_sha_ref = &archive_sha;
            // The extracted manifest identifies the release as strongly as the archive bytes. Older
            // releases (extracted before the `.archive.sha256` marker existed) can therefore be reused
            // without re-uploading the archive.
            let manifest_sha = cp
                .manifest_path
                .as_deref()
                .and_then(|path| util::sha256_file(Path::new(path)).ok());
            let manifest_sha_ref = &manifest_sha;
            let local_manifest = cp
                .manifest_path
                .as_deref()
                .and_then(|path| load_manifest(Path::new(path)).ok());
            let local_manifest_ref = &local_manifest;
            let local_manifest_path = cp.manifest_path.clone().map(PathBuf::from);
            let local_manifest_path_ref = &local_manifest_path;
            let local_sbom_path = cp
                .sbom_path
                .clone()
                .map(PathBuf::from)
                .filter(|path| path.is_file());
            let local_sbom_path_ref = &local_sbom_path;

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
                let mut runner = connect_host(
                    host,
                    &mut local_kh,
                    Some(secrets_ref),
                    sudo_env_ref,
                    effective_policy,
                )?;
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
                // The standalone WAL helper is verified by the backup provisioner
                // (`/opt/pg/current/bin/wal-fetch`) on backup and PostgreSQL hosts.
                if (host.roles.contains(&Role::Backup) || host.roles.contains(&Role::PgPrimary))
                    && rbin.join("wal-fetch").is_file()
                {
                    unique_bins.insert("wal-fetch");
                }
                let needs_release = !unique_bins.is_empty();
                let archive_present =
                    if let (true, Some(sha)) = (needs_release, archive_sha_ref.as_ref()) {
                        runner
                            .run_privileged(
                                &format!(
                                    "cat {}/.archive.sha256 2>/dev/null || true",
                                    shell_quote(rel_root)
                                ),
                                Duration::from_secs(15),
                            )
                            .ok()
                            .map(|out| String::from_utf8_lossy(&out.stdout).trim() == sha)
                            .unwrap_or(false)
                    } else {
                        false
                    };
                let manifest_present = if needs_release && !archive_present {
                    if let Some(sha) = manifest_sha_ref.as_ref() {
                        runner
                            .run_privileged(
                                &format!(
                                    "sha256sum {}/manifest.json 2>/dev/null | awk '{{print $1}}'",
                                    shell_quote(rel_root)
                                ),
                                Duration::from_secs(15),
                            )
                            .ok()
                            .map(|out| String::from_utf8_lossy(&out.stdout).trim() == sha)
                            .unwrap_or(false)
                    } else {
                        false
                    }
                } else {
                    false
                };
                if archive_present || manifest_present {
                    unique_bins.clear();
                }
                let adopted = if needs_release && !archive_present && !manifest_present {
                    adopt_existing_release(
                        &mut runner,
                        rel_root,
                        local_manifest_ref.as_ref(),
                        local_manifest_path_ref.as_deref(),
                        local_sbom_path_ref.as_deref(),
                    )
                } else {
                    false
                };
                if adopted {
                    unique_bins.clear();
                }
                if let (true, Some(archive)) = (
                    needs_release && !archive_present && !manifest_present && !adopted,
                    archive_ref.as_ref(),
                ) {
                    let remote_tar = format!("{rel_root}.tar.zst");
                    runner
                        .upload_file_streamed(archive, &remote_tar, 0o600, 1024 * 1024)
                        .map_err(|e| format!("stream release archive -> {}: {e}", host.name))?;
                    let marker_script = match archive_sha_ref.as_deref() {
                        Some(sha) => format!(
                            "\nprintf '%s\\n' {} > {}/.archive.sha256",
                            shell_quote(sha),
                            shell_quote(rel_root)
                        ),
                        None => String::new(),
                    };
                    runner
                    .run_privileged_checked(
                        &format!(
                            "set -e\ntar --zstd -xf {tar} -C {dir}\nrm -f {tar}\nchown -R root:root {dir}\nchmod -R go-w {dir}{marker}",
                            tar = shell_quote(&remote_tar),
                            dir = shell_quote(rel_root),
                            marker = marker_script,
                        ),
                        Duration::from_secs(300),
                    )
                    .map_err(|e| format!("unpack release archive on {}: {e}", host.name))?;
                    unique_bins.clear();
                }
                for bin in unique_bins {
                    let local_bin = rbin.join(bin);
                    if !local_bin.is_file() {
                        continue;
                    }
                    let remote_bin = format!("{rel_root}/bin/{bin}");
                    runner
                        .upload_file_streamed(&local_bin, &remote_bin, 0o755, 1024 * 1024)
                        .map_err(|e| format!("stream {bin} -> {}: {e}", host.name))?;
                }
                // Daemons provisioned right after this stage (object storage, backup) and `wal-fetch` on
                // dedicated DB primary hosts run from `/opt/pg/current/bin`. A partial edge/portal
                // deploy must not move the shared link to an unmigrated release.
                if needs_release && switch_global_release(&args.only) {
                    runner
                        .run_privileged_checked(
                            &format!("ln -sfn {} /opt/pg/current", shell_quote(rel_root)),
                            Duration::from_secs(30),
                        )
                        .map_err(|e| format!("switch /opt/pg/current on {}: {e}", host.name))?;
                }

                if built_portals && has_portal_role {
                    let portal_remote_dirs = [
                        (
                            "admin",
                            Role::Admin,
                            cfg_ref.services.edges.admin.remote_dir.as_str(),
                        ),
                        (
                            "merchant",
                            Role::Merchant,
                            cfg_ref.services.edges.merchant.remote_dir.as_str(),
                        ),
                        (
                            "checkout",
                            Role::Checkout,
                            cfg_ref.services.edges.checkout.remote_dir.as_str(),
                        ),
                        (
                            "fake-rails",
                            Role::FakeRails,
                            cfg_ref.services.fake_rails.remote_dir.as_str(),
                        ),
                    ];
                    for (short, role, raw_remote_dir) in portal_remote_dirs {
                        if !host.has_role(role) {
                            continue;
                        }
                        let remote_dir = raw_remote_dir.trim_end_matches('/');
                        let multi = multi_portal_hosts.get(short).copied().unwrap_or(false);
                        let current_link = if multi {
                            format!("{remote_dir}/current-{}", pg_deploy_plan::slug(&host.name))
                        } else {
                            format!("{remote_dir}/current")
                        };
                        let release_dir = format!("{remote_dir}/releases/{rel_id_str}");
                        let unpack_dir = format!("{release_dir}/{short}-front/dist");
                        if let Some(local_tar) = portal_map.get(short) {
                            let local_sha = util::sha256_file(local_tar).ok();
                            let marker = format!("{release_dir}/.portal.sha256");
                            let already_deployed = local_sha
                                .as_deref()
                                .map(|sha| {
                                    runner
                                        .run_privileged(
                                            &format!(
                                                "cat {} 2>/dev/null || true",
                                                shell_quote(&marker)
                                            ),
                                            Duration::from_secs(15),
                                        )
                                        .ok()
                                        .map(|out| {
                                            String::from_utf8_lossy(&out.stdout).trim() == sha
                                        })
                                        .unwrap_or(false)
                                })
                                .unwrap_or(false);
                            let mut script = String::from("set -e\n");
                            if !already_deployed {
                                let remote_tar = format!("{rel_root}/portals/{short}.tar.zst");
                                runner
                                    .upload_file_streamed(
                                        local_tar,
                                        &remote_tar,
                                        0o644,
                                        1024 * 1024,
                                    )
                                    .map_err(|e| {
                                        format!("stream portal {short} -> {}: {e}", host.name)
                                    })?;
                                script.push_str(&format!(
                                    "rm -rf {unpack}\n\
                                 install -d -m 0755 {unpack}\n\
                                 tar --zstd -xf {tar} -C {unpack}\n\
                                 rm -f {tar}\n",
                                    unpack = shell_quote(&unpack_dir),
                                    tar = shell_quote(&remote_tar),
                                ));
                                if let Some(sha) = local_sha.as_deref() {
                                    script.push_str(&format!(
                                        "printf '%s\\n' {} > {}\n",
                                        shell_quote(sha),
                                        shell_quote(&marker)
                                    ));
                                }
                            }
                            script.push_str(&format!(
                            "if [ -d {cur} ] && [ ! -L {cur} ]; then rm -rf {cur}; fi\n\
                             ln -sfn {rel_dir} {cur}\n\
                             ls -1dt {remote_dir}/releases/*/ 2>/dev/null | tail -n +{prune_from} | xargs -r rm -rf\n",
                            cur = shell_quote(&current_link),
                            rel_dir = shell_quote(&release_dir),
                            remote_dir = shell_quote(remote_dir),
                            prune_from = keep_portal_releases.saturating_add(1),
                        ));
                            runner
                                .run_privileged_checked(&script, Duration::from_secs(120))
                                .map_err(|e| {
                                    format!("unpack portal {short} on {}: {e}", host.name)
                                })?;
                        }
                    }
                }

                let _ = runner.close();
                Ok(())
            }) {
                return Report::failure(err);
            }
        }
        let _ = mark_done(&mut cp, &cp_path, "upload");
    }
    push_log!(
        log_lines,
        cli.verbose,
        if args.fast {
            format!(
                "[10/16] fast delta upload (zstd -1) & changed portal bundles applied to {} host(s)",
                selected_hosts.len()
            )
        } else {
            format!(
                "[10/16] streamed binaries & portal bundles in parallel to {} host(s)",
                selected_hosts.len()
            )
        }
    );
    stage_done!("release & portal upload");

    // -------------------------------------------------------------------------
    // Stage 9 (after the upload): Auxiliary Services (MinIO, Object Storage, Backup Daemon, Observability)
    // -------------------------------------------------------------------------
    let aux_bins_changed =
        fast_scope_state.as_ref().is_some_and(|scope| {
            scope.rust_packages.iter().any(|package| {
                package == "backup-daemon-rs"
                    || package == "object-storage-daemon-rs"
                    || package == "wal-fetch"
            })
        }) || want_tier(&args.only, &["backup", "backup-daemon", "object-storage"]);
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
        && (!infra_unchanged || aux_bins_changed)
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
        progress_log!(
            "[9/16] auxiliary services starting (targets={:?})",
            aux_targets
        );
        for target in aux_targets {
            progress_log!("[9/16] auxiliary target '{}' starting", target);
            let r = crate::commands_provision::run(
                &sub_cli,
                &ProvisionCommand::Apply(ProvisionApplyArgs {
                    file: Some(effective_config_path.clone()),
                    target: target.to_owned(),
                    mode: storage_mode_str.to_owned(),
                    out: None,
                    nodes: args.nodes.clone(),
                    exec: pexec.clone(),
                }),
            );
            print_subreport(cli.verbose, "auxiliary", &r);
            if r.exit != EXIT_OK {
                return fail_with_subreport(log_lines, r);
            }
        }
        let _ = mark_done(&mut cp, &cp_path, "auxiliary");
    }
    push_log!(
        log_lines,
        cli.verbose,
        "[9/16] auxiliary tiers converged".to_owned()
    );
    stage_done!("auxiliary services");

    // -------------------------------------------------------------------------
    // Stage 12 (before service install: core refuses to start on an unmigrated schema):
    // Pre-Migration Safety Backup & Multi-DB `core-rs migrate deploy`
    // -------------------------------------------------------------------------
    // A fast deploy skips the entire stage when every shipped migration manifest still matches
    // the deployed release. `--with-seed` forces the idempotent bootstrap (without a backup;
    // fast is non-production by construction).
    let fast_migrations_match = if args.fast {
        let core_host = loaded.config.hosts.iter().find(|host| {
            host.roles.contains(&Role::Core) && host_selected(&args.nodes, &host.name)
        });
        match (
            repo_root.as_ref(),
            core_host.and_then(|host| fast_host_probes.get(&host.name)),
        ) {
            (Some(repo), Some(probe)) => [
                ("core", repo.join("backend-rs/db/migrations.sha256")),
                ("audit", repo.join("backend-rs/db/audit/migrations.sha256")),
                ("log", repo.join("backend-rs/db/log/migrations.sha256")),
            ]
            .iter()
            .all(|(key, path)| {
                util::sha256_file(path)
                    .ok()
                    .is_some_and(|local| probe.migration_hashes.get(*key) == Some(&local))
            }),
            _ => false,
        }
    } else {
        false
    };
    let fast_migrate_skip = args.fast && fast_migrations_match && !args.with_seed;
    progress_log!(
        "[12/16] migrations & bootstrap seeds starting (fast_migrate_skip={}, storage_mode={})",
        fast_migrate_skip,
        storage_mode_str
    );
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
                Some(secrets_ref),
                sudo_env_ref,
                effective_policy,
            ) {
                Ok(r) => r,
                Err(err) => return Report::failure(err),
            };
            // Pre-migration safety backup trigger on the backup host when updating. A non-
            // production `--fast` deploy deliberately skips it (the plan's fast path), and the
            // engine refuses fast on production.
            if storage_mode_str == "update"
                && loaded.config.services.backup.enabled
                && !args.fast
                && !pre_deploy_backup_passed
            {
                if let Some(backup_host) = loaded
                    .config
                    .hosts
                    .iter()
                    .find(|h| h.roles.contains(&Role::Backup))
                {
                    let b_port = plan_data
                        .services
                        .iter()
                        .find(|service| service.name == "pg-backup-daemon")
                        .map(|service| service.port)
                        .unwrap_or(loaded.config.services.backup.port);
                    let mut backup_addr =
                        pg_deploy_plan::backup_daemon::daemon_bind_host(&loaded.config);
                    if backup_addr == "0.0.0.0" || backup_addr == "::" {
                        backup_addr = if backup_host.private_ip.trim().is_empty() {
                            backup_host.address.trim().to_owned()
                        } else {
                            backup_host.private_ip.trim().to_owned()
                        };
                    }
                    let scheme = if loaded.config.backup.allow_insecure_http {
                        "http"
                    } else {
                        "https"
                    };
                    let backup_url_host = if backup_addr.contains(':') {
                        format!("[{backup_addr}]")
                    } else {
                        backup_addr
                    };
                    let tls_setup = if loaded.config.backup.allow_insecure_http {
                        "AUTH=();".to_owned()
                    } else {
                        "CA=/etc/pg/credentials/pg-backup-daemon/internal-ca.crt; \
                         CERT=/etc/pg/credentials/pg-backup-daemon/backup-client.crt; \
                         KEY=/etc/pg/credentials/pg-backup-daemon/backup-client.key; \
                         if [ ! -s \"$CERT\" ] || [ ! -s \"$KEY\" ]; then \
                           CERT=/var/lib/pg-backup/shared/certs/backup-client.crt; \
                           KEY=/var/lib/pg-backup/shared/certs/backup-client.key; \
                         fi; \
                         test -s \"$CA\" && test -s \"$CERT\" && test -s \"$KEY\" || { echo 'pre-migration backup refused: backup-daemon mTLS material is missing' >&2; exit 1; }; \
                         AUTH=(--cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\");"
                            .to_owned()
                    };
                    // The trigger returns 202 immediately; poll the catalog until the run finishes.
                    // Migrations must not start on an unverified backup, so a missing daemon,
                    // rejected trigger, FAILED run or timeout aborts the deploy.
                    let poll_seconds = 1800u64;
                    let backup_trigger = format!(
                        "set -eu; \
                         {tls_setup} \
                         API=\"{scheme}://{backup_url_host}:{b_port}\"; \
                         response=$(curl -fsS --max-time 60 \"${{AUTH[@]}}\" -H 'Content-Type: application/json' \
                           -H 'Idempotency-Key: pre-migrate-{epoch}' \
                           -d '{{\"target\":\"all\",\"kind\":\"full\",\"requestedBy\":\"pgctl-pre-migrate\"}}' \
                           \"$API/v1/backups/trigger\"); \
                         job=$(printf '%s' \"$response\" | python3 -c 'import json,sys; print(json.load(sys.stdin).get(\"backupJobId\",\"\"))'); \
                         test -n \"$job\" || {{ echo 'pre-migration backup refused: the daemon returned no job id' >&2; exit 1; }}; \
                         echo \"pre-migration backup queued: $job\"; \
                         JOB=\"$job\" deadline=$((SECONDS + {poll_seconds})); \
                         while [ \"$SECONDS\" -lt \"$deadline\" ]; do \
                           runs=$(curl -fsS --max-time 30 \"${{AUTH[@]}}\" \"$API/v1/runs?limit=50\"); \
                           status=$(printf '%s' \"$runs\" | JOB=\"$JOB\" python3 -c 'import json,os,sys; d=json.load(sys.stdin); print(next((r[\"status\"] for r in d.get(\"runs\",[]) if r.get(\"id\")==os.environ[\"JOB\"]),\"\"))'); \
                           case \"$status\" in \
                             PASSED) echo \"pre-migration backup PASSED: $job\"; exit 0;; \
                             FAILED|CANCELLED) echo \"pre-migration backup $status: $job\" >&2; exit 1;; \
                           esac; \
                           sleep 5; \
                         done; \
                         echo \"pre-migration backup timed out after {poll_seconds}s: $job\" >&2; exit 1",
                        epoch = util::now_unix()
                    );
                    let trigger_timeout = Duration::from_secs(poll_seconds + 120);
                    let trigger_result: Result<crate::ssh::CommandOutput, String> =
                        if backup_host.name == core_host.name {
                            runner
                                .run_privileged(&backup_trigger, trigger_timeout)
                                .map_err(|error| error.to_string())
                        } else if let Ok(mut b_runner) = connect_host(
                            backup_host,
                            &mut known_hosts,
                            Some(secrets_ref),
                            sudo_env_ref,
                            effective_policy,
                        ) {
                            let result = b_runner
                                .run_privileged(&backup_trigger, trigger_timeout)
                                .map_err(|error| error.to_string());
                            let _ = b_runner.close();
                            result
                        } else {
                            Err("cannot connect to the backup host".to_owned())
                        };
                    match trigger_result {
                        Ok(out) if out.success() => push_log!(
                            log_lines,
                            cli.verbose,
                            "  pre-migration backup: PASSED".to_owned()
                        ),
                        Ok(out) => {
                            let detail = String::from_utf8_lossy(&out.stderr);
                            let message = format!(
                                "pre-migration backup failed; refusing to migrate: {}",
                                detail.lines().rev().take(5).collect::<Vec<_>>().join(" | ")
                            );
                            if args.allow_migration_without_backup {
                                push_log!(
                                    log_lines,
                                    cli.verbose,
                                    format!(
                                        "  WARN {message} (continuing because --allow-migration-without-backup is set)"
                                    )
                                );
                            } else {
                                return Report::failure(message);
                            }
                        }
                        Err(err) => {
                            if args.allow_migration_without_backup {
                                push_log!(
                                    log_lines,
                                    cli.verbose,
                                    format!(
                                        "  WARN pre-migration backup could not run: {err} (continuing because --allow-migration-without-backup is set)"
                                    )
                                );
                            } else {
                                return Report::failure(format!(
                                    "pre-migration backup could not run; refusing to migrate: {err}"
                                ));
                            }
                        }
                    }
                }
            }
            // Ensure `/etc/pg/credentials/pg-client/` exists on `core_host` even when DB/PgBouncer
            // run on a separate host or PgBouncer is disabled.
            if loaded.config.database.effective_tls_mode()
                == pg_deploy_config::DatabaseTlsMode::Managed
            {
                let role_creds = crate::commands_provision::db_role_client_credentials(
                    &loaded.config,
                    &loaded.config.tls.pki_dir,
                );
                if !role_creds.is_empty() {
                    let _ = runner.run_privileged(
                        &format!(
                            "install -d -m 0750 {}",
                            shell_quote(crate::db_urls::DB_ROLE_CLIENT_DIR)
                        ),
                        Duration::from_secs(15),
                    );
                    for cred in role_creds {
                        runner
                            .upload(&cred.path, cred.mode, &cred.data)
                            .map_err(|e| format!("upload {} -> {}: {e}", cred.path, core_host.name))
                            .unwrap_or_else(|e| {
                                push_log!(log_lines, cli.verbose, format!("  WARNING {e}"));
                            });
                    }
                }
            }
            // Owner-role connection strings and seed inputs go to the remote shell on stdin
            // (never argv, never a file): see `db_urls::STDIN_ENV_PRELUDE`.
            let secret_map = match effective_secrets_path
                .as_deref()
                .map(crate::secrets::load_secret_map_at)
                .transpose()
            {
                Ok(map) => map.unwrap_or_default(),
                Err(err) => return Report::failure(format!("load secrets for migrations: {err}")),
            };
            // The non-secret service environment (execution plane, currency, KYB, SMTP, seed
            // profile, ...) is rendered fresh here: never source stale `/etc/pg/*/config.env`
            // from disk because systemd `%d/` placeholders would leak into CLI tools.
            let service_env = |prefix: &str| -> Vec<(String, String)> {
                // Prefer the instance planned on the primary core host (multi-node Live core);
                // for the single Sandbox service a dedicated Sandbox host is still the source of
                // its plane environment when migrations/seeds are launched from the Live host.
                let mut matching = plan_data
                    .services
                    .iter()
                    .filter(|svc| svc.name.starts_with(prefix));
                let selected = matching
                    .clone()
                    .find(|svc| svc.host == core_host.name)
                    .or_else(|| matching.next());
                selected
                    .map(|svc| {
                        pg_deploy_plan::service_env::render_service_env_map(
                            &loaded.config,
                            &plan_data,
                            svc,
                            &resource_plan,
                            pg_deploy_plan::service_env::EnvTargetMode::RemoteSystemd,
                            &release_id,
                            &commit,
                        )
                        .into_iter()
                        .filter(|(_, value)| !value.contains("%d/") && !value.contains('\n'))
                        .collect()
                    })
                    .unwrap_or_default()
            };
            let inject_testing_attestation = |env: &mut Vec<(String, String)>| {
                if loaded.config.is_testing_server() && !loaded.config.is_production() {
                    for key in [
                        "TESTING_SERVER_ATTESTATION",
                        "TESTING_SERVER_ATTESTATION_PUBKEY",
                        "TESTING_SERVER_ATTESTATION_PUBKEYS",
                        "TESTING_SERVER_ATTESTATION_KEY_IDS",
                    ] {
                        let reference = format!("secret:{key}");
                        if let Some(value) =
                            crate::db_urls::SecretLookup::value(&secret_map, &reference)
                        {
                            env.retain(|(existing, _)| existing != key);
                            env.push((key.to_owned(), value));
                        }
                    }
                }
            };
            let mut live_env = match crate::db_urls::migration_env(
                &loaded.config,
                &core_host.name,
                false,
                &secret_map,
            ) {
                Ok(env) => {
                    let mut all = service_env("pg-core-back");
                    all.extend(env);
                    all
                }
                Err(err) => return Report::failure(format!("migration environment: {err}")),
            };
            inject_testing_attestation(&mut live_env);
            let release_q = shell_quote(&remote_release_root);
            let bin = format!("{release_q}/bin/core-rs");
            let run_remote = |runner: &mut crate::ssh::RemoteRunner,
                              env: &[(String, String)],
                              body: &str,
                              timeout: Duration|
             -> Result<crate::ssh::CommandOutput, String> {
                let stdin = crate::db_urls::stdin_env_block(env)?;
                let script = format!(
                    "set -eu\n\
                     unset MTLS_CA_CERT_PATH MTLS_SERVER_CERT_PATH MTLS_SERVER_KEY_PATH MTLS_CRL_PATH \
                     OBJECT_STORAGE_TLS_CA_PATH OBJECT_STORAGE_TLS_CLIENT_CERT_PATH OBJECT_STORAGE_TLS_CLIENT_KEY_PATH\n\
                     {prelude}{body}\n",
                    prelude = crate::db_urls::STDIN_ENV_PRELUDE,
                );
                runner
                    .run_privileged_with_stdin(&script, timeout, &stdin)
                    .map_err(|err| err.to_string())
            };

            let mut migrate = if fast_migrate_skip {
                format!("ln -sfn {release_q} /opt/pg/current\n")
            } else {
                format!("ln -sfn {release_q} /opt/pg/current\n{bin} migrate deploy\n")
            };
            if !fast_migrate_skip && live_env.iter().any(|(key, _)| key == "AUDIT_DATABASE_URL") {
                migrate.push_str(&format!("{bin} migrate audit deploy\n"));
            }
            if !fast_migrate_skip && live_env.iter().any(|(key, _)| key == "LOG_DATABASE_URL") {
                migrate.push_str(&format!("{bin} migrate log deploy\n"));
            }
            let out = match run_remote(&mut runner, &live_env, &migrate, Duration::from_secs(900)) {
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
            // Converge the owner-maintained provider-policy flags on the Live database before
            // any seeded/test-server provider rows or service starts rely on them.
            let testing_server_live =
                loaded.config.is_testing_server() && !loaded.config.is_production();
            if let Err(error) = converge_execution_plane_policy(
                &loaded.config,
                core_host,
                &loaded.config.database.name,
                "LIVE",
                testing_server_live,
                testing_server_live && loaded.config.deployment.allow_official_sandbox_on_live,
                &mut known_hosts,
                Some(secrets_ref),
                sudo_env_ref,
                effective_policy,
                &bin,
                &live_env,
            ) {
                let _ = runner.close();
                return Report::failure(error);
            }
            let secret = |reference: Option<&String>| -> Option<String> {
                reference.and_then(|value| crate::db_urls::SecretLookup::value(&secret_map, value))
            };
            // The Sandbox plane is mandatory in every environment: its separate database is
            // always migrated and base-seeded on the primary core host, and the emulated Sandbox
            // provider integrations are provisioned into that database (Sandbox only) from the
            // Fake Rails public base URL.
            let mut sandbox_env = match crate::db_urls::migration_env(
                &loaded.config,
                &core_host.name,
                true,
                &secret_map,
            ) {
                Ok(env) => {
                    let mut all = service_env("pg-core-sandbox");
                    all.extend(env);
                    all
                }
                Err(err) => {
                    return Report::failure(format!("sandbox migration environment: {err}"));
                }
            };
            if let Some(kms) = secret(loaded.config.services.core.kms_master_key.as_ref()) {
                sandbox_env.push(("KMS_MASTER_KEY".to_owned(), kms));
            }
            if let Some(keys) = secret(loaded.config.services.core.kms_keys_json.as_ref()) {
                sandbox_env.push(("KMS_KEYS_JSON".to_owned(), keys));
            }
            inject_testing_attestation(&mut sandbox_env);
            // Only migrate + base-seed the Sandbox database here. Fake Rails is installed and
            // started in Stage 11 and its internal `/control` proxy in Stage 13, so the provider
            // seed runs after Stage 13 (Stage 13a).
            let sandbox_commands = if fast_migrate_skip {
                String::new()
            } else {
                format!("{bin} migrate deploy\n{bin} seed base\n")
            };
            if !sandbox_commands.is_empty() {
                let out = match run_remote(
                    &mut runner,
                    &sandbox_env,
                    &sandbox_commands,
                    Duration::from_secs(900),
                ) {
                    Ok(out) => out,
                    Err(err) => return Report::failure(format!("sandbox migrate: {err}")),
                };
                if !out.success() {
                    let _ = runner.close();
                    return Report::failure(format!(
                        "sandbox migrate/base-seed failed on {}: {}",
                        core_host.name,
                        String::from_utf8_lossy(&out.stderr)
                    ));
                }
            }
            if let Err(error) = converge_execution_plane_policy(
                &loaded.config,
                core_host,
                &loaded.config.sandbox.db_name,
                "SANDBOX",
                false,
                false,
                &mut known_hosts,
                Some(secrets_ref),
                sudo_env_ref,
                effective_policy,
                &bin,
                &sandbox_env,
            ) {
                let _ = runner.close();
                return Report::failure(error);
            }

            // Stage 13 (co-located idempotent data bootstrapping on the primary core host).
            // Each command is reported on failure; the required ones stop the deploy.
            let mut seed_env = live_env.clone();
            inject_testing_attestation(&mut seed_env);
            if let Some(kms) = secret(loaded.config.services.core.kms_master_key.as_ref()) {
                seed_env.push(("KMS_MASTER_KEY".to_owned(), kms));
            }
            if let Some(keys) = secret(loaded.config.services.core.kms_keys_json.as_ref()) {
                seed_env.push(("KMS_KEYS_JSON".to_owned(), keys));
            }
            let mut bootstrap: Vec<(&str, String, bool)> = Vec::new();
            if (storage_mode_str == "fresh" || loaded.config.seed.run_base)
                && (!args.fast || args.with_seed)
            {
                bootstrap.push(("seed base", format!("{bin} seed base"), true));
            }
            if loaded.config.communication.bootstrap_enabled {
                // Idempotent and never overwrites an ADMIN value, so it is safe (and useful) to
                // converge the ENV_BOOTSTRAP communication settings on updates too.
                bootstrap.push(("comms bootstrap", format!("{bin} comms bootstrap"), false));
            }
            let boot = &loaded.config.admin_bootstrap;
            if let Some(email) = boot
                .email
                .as_deref()
                .filter(|_| !args.fast || args.with_seed)
            {
                if let Some(password) = secret(boot.password.as_ref()) {
                    seed_env.push(("ADMIN_PASSWORD".to_owned(), password));
                    bootstrap.push((
                        "admin create",
                        format!("{bin} admin create --email {}", shell_quote(email)),
                        true,
                    ));
                } else {
                    push_log!(
                        log_lines,
                        cli.verbose,
                        format!(
                            "  admin bootstrap skipped: admin_bootstrap.password is not in the store ({email})"
                        )
                    );
                }
            }
            if boot.create_dev_users
                && loaded.config.deployment.environment != Environment::Production
                && (!args.fast || args.with_seed)
            {
                match secret(boot.dev_password.as_ref()) {
                    Some(password) => {
                        seed_env.push(("DEV_PASSWORD".to_owned(), password));
                        for (key, value) in [
                            ("DEV_ADMIN_EMAIL", boot.dev_admin_email.clone()),
                            ("DEV_CHECKER_EMAIL", boot.dev_checker_email.clone()),
                            ("DEV_MERCHANT_EMAIL", boot.dev_merchant_email.clone()),
                            (
                                "DEV_EXTRA_ADMIN_EMAILS",
                                (!boot.dev_extra_admins.is_empty())
                                    .then(|| boot.dev_extra_admins.join(",")),
                            ),
                        ] {
                            if let Some(value) = value {
                                seed_env.push((key.to_owned(), value));
                            }
                        }
                        if boot.dev_merchant_unscoped {
                            seed_env.push(("DEV_MERCHANT_UNSCOPED".to_owned(), "true".to_owned()));
                        }
                        bootstrap.push((
                            "admin dev-users",
                            format!("{bin} admin dev-users --allow-production"),
                            true,
                        ));
                    }
                    None => {
                        return Report::failure(
                            "admin_bootstrap.create_dev_users needs admin_bootstrap.dev_password in the secret store",
                        );
                    }
                }
            }
            for (label, command, required) in &bootstrap {
                match run_remote(&mut runner, &seed_env, command, Duration::from_secs(3600)) {
                    Ok(out) if out.success() => {
                        push_log!(log_lines, cli.verbose, format!("  {label}: ok"))
                    }
                    Ok(out) => {
                        let detail = String::from_utf8_lossy(&out.stderr);
                        let detail = detail.lines().rev().take(5).collect::<Vec<_>>();
                        let message = format!(
                            "{label} failed (status {}): {}",
                            out.status,
                            detail.into_iter().rev().collect::<Vec<_>>().join(" | ")
                        );
                        if *required {
                            let _ = runner.close();
                            return Report::failure(message);
                        }
                        push_log!(log_lines, cli.verbose, format!("  WARNING {message}"));
                    }
                    Err(err) => {
                        if *required {
                            let _ = runner.close();
                            return Report::failure(format!("{label}: {err}"));
                        }
                        push_log!(log_lines, cli.verbose, format!("  WARNING {label}: {err}"));
                    }
                }
            }
            if loaded.config.sandbox.auto_sync_on_deploy {
                // Auto sync is explicitly configured: any missing URL or failed sync is a fatal
                // deploy error (never a silent warning). The owner migration URLs are already
                // available from the two plane environments; environment overrides are accepted
                // only when they parse as PostgreSQL URLs.
                let from_env = |env: &[(String, String)],
                                key: &str,
                                env_key: &str|
                 -> Result<String, String> {
                    env.iter()
                        .find(|(name, _)| name == key)
                        .map(|(_, value)| value.clone())
                        .filter(|value| value.starts_with("postgres://") || value.starts_with("postgresql://"))
                        .or_else(|| {
                            std::env::var(env_key)
                                .ok()
                                .filter(|value| value.starts_with("postgres://") || value.starts_with("postgresql://"))
                        })
                        .ok_or_else(|| format!("sandbox auto_sync_on_deploy: {key} is not a PostgreSQL URL (set {env_key})"))
                };
                let live_url = match from_env(&live_env, "DATABASE_URL", "LIVE_DATABASE_URL") {
                    Ok(url) => url,
                    Err(err) => {
                        let _ = runner.close();
                        return Report::failure(err);
                    }
                };
                let sandbox_url =
                    match from_env(&sandbox_env, "DATABASE_URL", "SANDBOX_DATABASE_URL") {
                        Ok(url) => url,
                        Err(err) => {
                            let _ = runner.close();
                            return Report::failure(err);
                        }
                    };
                let plan = pg_config::plan_sandbox_sync(&[], false);
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(err) => {
                        let _ = runner.close();
                        return Report::failure(format!(
                            "sandbox auto_sync_on_deploy runtime: {err}"
                        ));
                    }
                };
                match rt.block_on(crate::sandbox_sync::execute(&live_url, &sandbox_url, &plan)) {
                    Ok(sum) => {
                        let rows: u64 = sum.tables.iter().map(|t| t.rows).sum();
                        push_log!(
                            log_lines,
                            cli.verbose,
                            format!(
                                "  sandbox sync: merged {} rows across {} table(s)",
                                rows,
                                sum.tables.len()
                            )
                        );
                    }
                    Err(err) => {
                        let _ = runner.close();
                        return Report::failure(format!(
                            "sandbox auto_sync_on_deploy failed: {err}"
                        ));
                    }
                }
            }
            let _ = runner.close();
        }
        let _ = mark_done(&mut cp, &cp_path, "migrate");
    }
    push_log!(
        log_lines,
        cli.verbose,
        "[12/16] database migrations & idempotent data bootstrap applied".to_owned()
    );
    stage_done!("migrations & base seed");

    // -------------------------------------------------------------------------
    // Stage 11: Service Accounts, Non-Secret `config.env`, Systemd Units & `LoadCredential`
    // -------------------------------------------------------------------------
    let mut installed_services: BTreeSet<String> = BTreeSet::new();
    if !should_skip(&cp, effective_resume, "services") {
        progress_log!(
            "[11/16] service install starting (planned_services={}, selected_hosts={})",
            plan_data.services.len(),
            selected_hosts.len()
        );
        let install_hash_path = fast_deploy::install_hash_cache_path(&loaded.state_root);
        let mut install_hashes = if args.fast {
            fast_deploy::load_install_hashes(&install_hash_path)
        } else {
            BTreeMap::new()
        };
        for svc in plan_data.services.iter().filter(|s| {
            s.impl_ == ImplKind::Rs
                // PostgreSQL, PgBouncer, Redis, Nginx and the daemons converged in stages 8/9/13
                // own their units; `service install` refuses them by design.
                && !pg_deploy_plan::systemd::is_provisioner_managed(&s.name)
                // Stage 9 provisioners own these units (credentials, env file, hardening).
                && !s.name.starts_with("pg-backup-daemon")
                && !s.name.starts_with("pg-object-storage-daemon")
                && host_selected(&args.nodes, &s.host)
                && service_matches_only(&args.only, &s.name)
        }) {
            // Fast deploys skip unchanged units: the fingerprint covers the rendered unit, the
            // non-secret config.env, the credential ids, the service account and cgroup quota.
            // The decision also requires the *remote* unit/config hashes to match, so a lost or
            // manually edited unit is always repaired.
            let mut fast_hash: Option<String> = None;
            if args.fast {
                let credentials = pg_deploy_plan::credentials_for_config(&loaded.config, &svc.name);
                let credential_ids: Vec<String> = credentials
                    .iter()
                    .map(|credential| credential.id.clone())
                    .collect();
                let user = crate::commands_ops::service_account(&loaded.config, &svc.name);
                let metrics_bind = pg_deploy_plan::metrics_bind_for(&loaded.config, &svc.name);
                let quota = if loaded.config.resources.cgroup_limits {
                    resource_plan.hosts.get(&svc.host).and_then(|host| {
                        host.service_quotas
                            .iter()
                            .find(|quota| quota.unit_name == svc.name)
                    })
                } else {
                    None
                };
                let unit = pg_deploy_plan::render_systemd_unit_with_options(
                    svc,
                    &pg_deploy_plan::UnitOptions {
                        user,
                        group: user,
                        credentials: Some(credentials.as_slice()),
                        metrics_bind: metrics_bind.as_deref(),
                        memory_high_mb: quota.map(|quota| quota.memory_high_mb),
                        memory_max_mb: quota.map(|quota| quota.memory_max_mb),
                        cpu_weight: quota.map(|quota| quota.cpu_weight),
                    },
                );
                let env_map = pg_deploy_plan::service_env::render_service_env_map(
                    &loaded.config,
                    &plan_data,
                    svc,
                    &resource_plan,
                    pg_deploy_plan::service_env::EnvTargetMode::RemoteSystemd,
                    env!("CARGO_PKG_VERSION"),
                    "unknown",
                );
                let env_text = pg_deploy_plan::service_env::render_config_env_text(&env_map);
                // Include the actual credential bytes: a renewed leaf or changed secret must
                // reinstall the unit even when the rendered unit/config.env are unchanged.
                if let Ok(resolved) = crate::credential_upload::resolve_service(
                    &loaded.config,
                    &svc.name,
                    effective_secrets_path.as_deref(),
                ) {
                    let credentials_digest = crate::credential_upload::digest(&resolved);
                    let hash = fast_deploy::install_hash(
                        &unit,
                        &env_text,
                        &credential_ids,
                        &credentials_digest,
                        user,
                        metrics_bind.as_deref(),
                    );
                    let unit_sha = util::sha256_bytes(unit.as_bytes());
                    let env_sha = util::sha256_bytes(env_text.as_bytes());
                    let remote_matches = fast_host_probes.get(&svc.host).is_some_and(|probe| {
                        probe.unit_hashes.get(&svc.systemd_unit) == Some(&unit_sha)
                            && probe.env_hashes.get(&svc.name) == Some(&env_sha)
                            && probe.unit_active.get(&svc.systemd_unit) == Some(&true)
                    });
                    if install_hashes.get(&svc.name) == Some(&hash) && remote_matches {
                        push_log!(
                            log_lines,
                            cli.verbose,
                            format!("  service {}: unchanged (fast skip)", svc.name)
                        );
                        continue;
                    }
                    fast_hash = Some(hash);
                }
                // Credential resolution failed: never skip; the real install reports the error.
            }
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
            print_subreport(cli.verbose, "service", &r);
            if r.exit != EXIT_OK {
                return Report {
                    exit: r.exit,
                    stdout: log_lines,
                    stderr: r.stderr,
                };
            }
            installed_services.insert(svc.name.clone());
            if let Some(hash) = fast_hash {
                install_hashes.insert(svc.name.clone(), hash);
            }
        }
        if args.fast {
            let _ = fast_deploy::save_install_hashes(&install_hash_path, &install_hashes);
        }
        let _ = mark_done(&mut cp, &cp_path, "services");
    }
    push_log!(
        log_lines,
        cli.verbose,
        "[11/16] service accounts, config.env, systemd units & credentials installed".to_owned(),
    );
    stage_done!("service install");

    // -------------------------------------------------------------------------
    // Stage 13: Nginx Edge Vhosts & ACME HTTP-01 TLS
    // -------------------------------------------------------------------------
    if want_tier(
        &args.only,
        &[
            "nginx",
            "admin",
            "merchant",
            "checkout",
            "portals",
            "fake-rails",
        ],
    ) && !should_skip(&cp, effective_resume, "nginx")
        && !infra_unchanged
        && loaded.config.hosts.iter().any(|h| {
            host_selected(&args.nodes, &h.name)
                && h.roles.iter().any(|r| {
                    matches!(
                        r,
                        Role::Admin | Role::Merchant | Role::Checkout | Role::FakeRails
                    )
                })
        })
    {
        progress_log!("[13/16] nginx reverse proxies & TLS config apply starting");
        let r = crate::commands_provision::run(
            &sub_cli,
            &ProvisionCommand::Apply(ProvisionApplyArgs {
                file: Some(effective_config_path.clone()),
                target: "nginx".to_owned(),
                mode: storage_mode_str.to_owned(),
                out: None,
                nodes: args.nodes.clone(),
                exec: pexec.clone(),
            }),
        );
        print_subreport(cli.verbose, "nginx", &r);
        if r.exit != EXIT_OK {
            return fail_with_subreport(log_lines, r);
        }
        let _ = mark_done(&mut cp, &cp_path, "nginx");
    }
    push_log!(
        log_lines,
        cli.verbose,
        "[13/16] nginx reverse proxies & TLS certificates converged".to_owned()
    );
    stage_done!("nginx & public TLS");

    // -------------------------------------------------------------------------
    // Stage 13a: Sandbox emulated provider bootstrap (after service install + Nginx)
    // -------------------------------------------------------------------------
    if (want_tier(&args.only, &["core", "storage", "migrate", "seed"]) || args.fast)
        && !should_skip(&cp, effective_resume, "seed-sandbox-providers")
    {
        if let Some(core_host) =
            loaded.config.hosts.iter().find(|host| {
                host.roles.contains(&Role::Core) && host_selected(&args.nodes, &host.name)
            })
        {
            let secret_map = match crate::secrets::load_secret_map_at(
                effective_secrets_path
                    .as_deref()
                    .unwrap_or(loaded.state_root.join("secrets.env").as_path()),
            ) {
                Ok(map) => map,
                Err(err) => {
                    return Report::failure(format!("load secrets for sandbox seed: {err}"));
                }
            };
            let mut runner = match connect_host(
                core_host,
                &mut known_hosts,
                Some(secrets_ref),
                sudo_env_ref,
                effective_policy,
            ) {
                Ok(runner) => runner,
                Err(err) => return Report::failure(err),
            };
            progress_log!(
                "[13a/16] sandbox emulated provider bootstrap starting (core_host={}, providers=20)",
                core_host.name
            );
            let provider_seed_started = Instant::now();
            match run_emulator_provider_seed(
                &loaded.config,
                &plan_data,
                &resource_plan,
                core_host,
                &remote_release_root,
                &release_id,
                &commit,
                &secret_map,
                &mut runner,
                &mut log_lines,
                cli.verbose,
                EmulatorSeedTarget::Sandbox,
            ) {
                Ok(()) => {
                    let _ = runner.close();
                    progress_log!(
                        "[13a/16] sandbox emulated provider bootstrap finished in {}",
                        format_duration(provider_seed_started.elapsed())
                    );
                    let _ = mark_done(&mut cp, &cp_path, "seed-sandbox-providers");
                }
                Err(err) => {
                    let _ = runner.close();
                    return Report::failure(err);
                }
            }
        }
    }
    push_log!(
        log_lines,
        cli.verbose,
        "[13a/16] sandbox emulated provider integrations provisioned".to_owned()
    );
    stage_done!("sandbox provider seed");

    // -------------------------------------------------------------------------
    // Stage 13b: Testing-server Live emulated provider bootstrap (explicit opt-in)
    // -------------------------------------------------------------------------
    if loaded.config.seed.testing_live_emulators
        && loaded.config.deployment.environment != Environment::Production
        && (want_tier(&args.only, &["core", "storage", "migrate", "seed"]) || args.fast)
        && !should_skip(&cp, effective_resume, "seed-testing-live-providers")
    {
        if !loaded.config.is_testing_server() {
            return Report::failure(
                "TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER: testing-server Live emulator provider bootstrap requires TESTING_SERVER=true on a non-production deployment".to_owned(),
            );
        }
        if let Some(core_host) = loaded
            .config
            .hosts
            .iter()
            .find(|h| h.roles.contains(&Role::Core) && host_selected(&args.nodes, &h.name))
        {
            let secret_map = match crate::secrets::load_secret_map_at(
                effective_secrets_path
                    .as_deref()
                    .unwrap_or(loaded.state_root.join("secrets.env").as_path()),
            ) {
                Ok(map) => map,
                Err(err) => {
                    return Report::failure(format!(
                        "load secrets for testing-live provider seed: {err}"
                    ));
                }
            };
            let mut runner = match connect_host(
                core_host,
                &mut known_hosts,
                Some(secrets_ref),
                sudo_env_ref,
                effective_policy,
            ) {
                Ok(runner) => runner,
                Err(err) => return Report::failure(err),
            };
            progress_log!(
                "[13b/16] testing-server Live emulated provider bootstrap starting (core_host={}, providers=20)",
                core_host.name
            );
            let provider_seed_started = Instant::now();
            match run_emulator_provider_seed(
                &loaded.config,
                &plan_data,
                &resource_plan,
                core_host,
                &remote_release_root,
                &release_id,
                &commit,
                &secret_map,
                &mut runner,
                &mut log_lines,
                cli.verbose,
                EmulatorSeedTarget::TestingLive,
            ) {
                Ok(()) => {
                    let _ = runner.close();
                    progress_log!(
                        "[13b/16] testing-server Live emulated provider bootstrap finished in {}",
                        format_duration(provider_seed_started.elapsed())
                    );
                    let _ = mark_done(&mut cp, &cp_path, "seed-testing-live-providers");
                }
                Err(err) => {
                    let _ = runner.close();
                    return Report::failure(err);
                }
            }
        }
    }
    push_log!(
        log_lines,
        cli.verbose,
        "[13b/16] testing-server Live emulated provider integrations converged".to_owned()
    );
    stage_done!("testing-live provider seed");

    // -------------------------------------------------------------------------
    // Stage 13c: Synthetic history seeding (after Nginx + emulator provider bootstrap)
    // -------------------------------------------------------------------------
    if loaded.config.deployment.environment != Environment::Production
        && loaded.config.seed.run_synthetic
        && want_tier(&args.only, &["core", "storage", "migrate", "seed"])
        && (!args.fast || args.with_seed)
        && !should_skip(&cp, effective_resume, "seed-synthetic")
    {
        if let Some(core_host) = loaded
            .config
            .hosts
            .iter()
            .find(|h| h.roles.contains(&Role::Core) && host_selected(&args.nodes, &h.name))
        {
            let secret_map = match effective_secrets_path
                .as_deref()
                .map(crate::secrets::load_secret_map_at)
                .transpose()
            {
                Ok(map) => map.unwrap_or_default(),
                Err(err) => {
                    return Report::failure(format!("load secrets for synthetic seed: {err}"));
                }
            };
            let mut synth_env = match crate::db_urls::migration_env(
                &loaded.config,
                &core_host.name,
                false,
                &secret_map,
            ) {
                Ok(env) => {
                    let mut all: Vec<(String, String)> = plan_data
                        .services
                        .iter()
                        .find(|svc| {
                            svc.name.starts_with("pg-core-back") && svc.host == core_host.name
                        })
                        .map(|svc| {
                            pg_deploy_plan::service_env::render_service_env_map(
                                &loaded.config,
                                &plan_data,
                                svc,
                                &resource_plan,
                                pg_deploy_plan::service_env::EnvTargetMode::RemoteSystemd,
                                &release_id,
                                &commit,
                            )
                            .into_iter()
                            .filter(|(_, value)| !value.contains("%d/") && !value.contains('\n'))
                            .collect()
                        })
                        .unwrap_or_default();
                    all.extend(env);
                    all
                }
                Err(err) => return Report::failure(format!("synthetic seed env: {err}")),
            };
            if let Some(kms) = loaded
                .config
                .services
                .core
                .kms_master_key
                .as_ref()
                .and_then(|r| crate::db_urls::SecretLookup::value(&secret_map, r))
            {
                synth_env.push(("KMS_MASTER_KEY".to_owned(), kms));
            }
            if let Some(keys) = loaded
                .config
                .services
                .core
                .kms_keys_json
                .as_ref()
                .and_then(|r| crate::db_urls::SecretLookup::value(&secret_map, r))
            {
                synth_env.push(("KMS_KEYS_JSON".to_owned(), keys));
            }
            // The synthetic seeder encrypts KYB/evidence rows through the shared object-storage
            // SDK and therefore needs the LIVE plane KEK exactly like the Live core. The service
            // env map intentionally drops `%d/` credential paths, so resolve the secret
            // explicitly. The seeder runs against the LIVE database; production validation has
            // already refused a missing per-plane key.
            let live_kek_reference = if loaded.config.is_production() {
                loaded.config.object_storage.live_kek.as_deref()
            } else {
                loaded.config.object_storage.live_kek_reference()
            };
            if let Some(kek) =
                live_kek_reference.and_then(|r| crate::db_urls::SecretLookup::value(&secret_map, r))
            {
                synth_env.push(("OBJECT_STORAGE_LIVE_KEK_KEYRING".to_owned(), kek.clone()));
                // Direct route/worker readers use the legacy generic env name; it is populated
                // with the LIVE plane key material only.
                synth_env.push(("OBJECT_STORAGE_KEK_KEYRING".to_owned(), kek));
            }
            // The service env deliberately drops `%d/` credential paths; point the seeder at the
            // root-owned files `service install` placed for the core unit so it can reach the
            // mTLS object-storage daemon exactly like the running Live service.
            if loaded.config.services.object_storage.enabled
                && !loaded.config.object_storage.allow_insecure_http
            {
                let creds = "/etc/pg/credentials/pg-core-back";
                synth_env.push((
                    "OBJECT_STORAGE_TLS_CA_PATH".to_owned(),
                    format!("{creds}/internal-ca.crt"),
                ));
                synth_env.push((
                    "OBJECT_STORAGE_TLS_CLIENT_CERT_PATH".to_owned(),
                    format!("{creds}/object-storage-live-client.crt"),
                ));
                synth_env.push((
                    "OBJECT_STORAGE_TLS_CLIENT_KEY_PATH".to_owned(),
                    format!("{creds}/object-storage-live-client.key"),
                ));
            }
            // The synthetic seeder loads CoreConfig and re-verifies the signed testing-server
            // attestation; deliver the signed envelope/public keys/fingerprint to the offline CLI.
            if loaded.config.is_testing_server() && !loaded.config.is_production() {
                for key in [
                    "TESTING_SERVER_ATTESTATION",
                    "TESTING_SERVER_ATTESTATION_PUBKEY",
                    "TESTING_SERVER_ATTESTATION_PUBKEYS",
                    "TESTING_SERVER_ATTESTATION_KEY_IDS",
                    "TESTING_SERVER_CONFIG_FINGERPRINT",
                ] {
                    if let Some(value) =
                        crate::db_urls::SecretLookup::value(&secret_map, &format!("secret:{key}"))
                    {
                        synth_env.retain(|(existing, _)| existing != key);
                        synth_env.push((key.to_owned(), value));
                    }
                }
            }
            // Internal CA proves the HTTPS Fake Rails provider vhost when the emulator is remote.
            // The core host's credential file is the same internal CA used by the PKI.
            let internal_ca = "/etc/pg/credentials/pg-core-back/internal-ca.crt";
            synth_env.push(("FAKE_RAILS_CA_CERT_PATH".to_owned(), internal_ca.to_owned()));
            synth_env.push((
                "FAKE_RAILS_CONTROL_CA_PATH".to_owned(),
                internal_ca.to_owned(),
            ));
            {
                let fr = &loaded.config.services.fake_rails;
                if !fr.public_base_url.trim().is_empty() {
                    synth_env.push((
                        "FAKE_RAILS_PUBLIC_BASE_URL".to_owned(),
                        fr.public_base_url.clone(),
                    ));
                }
                if !fr.allowed_hosts.is_empty() {
                    synth_env.push((
                        "FAKE_RAILS_ALLOWED_HOSTS".to_owned(),
                        fr.allowed_hosts.join(","),
                    ));
                }
                // The synthetic-seed CLI is a testing-server operator command (not the running
                // Live core): it receives the Fake Rails gate flags explicitly and, for the
                // existing core seeder compatibility, the legacy production NODE_ENV flag.
                synth_env.push(("FAKE_RAILS_ENABLED".to_owned(), "true".to_owned()));
                synth_env.push(("ALLOW_FAKE_RAILS_HOSTS".to_owned(), "true".to_owned()));
                if loaded.config.is_testing_server() {
                    synth_env.push(("TESTING_SERVER".to_owned(), "true".to_owned()));
                    synth_env.push((
                        "ALLOW_OFFICIAL_SANDBOX_ON_LIVE".to_owned(),
                        if loaded.config.deployment.allow_official_sandbox_on_live {
                            "true".to_owned()
                        } else {
                            "false".to_owned()
                        },
                    ));
                    if let Ok(fingerprint) = pg_deploy_config::config_fingerprint(&loaded.config) {
                        synth_env
                            .push(("TESTING_SERVER_CONFIG_FINGERPRINT".to_owned(), fingerprint));
                    }
                }
                if let Some(token) = fr
                    .seeder_token
                    .as_ref()
                    .and_then(|r| crate::db_urls::SecretLookup::value(&secret_map, r))
                {
                    synth_env.push(("FAKE_RAILS_SEEDER_TOKEN".to_owned(), token));
                }
            }
            let mut runner = match connect_host(
                core_host,
                &mut known_hosts,
                Some(secrets_ref),
                sudo_env_ref,
                effective_policy,
            ) {
                Ok(r) => r,
                Err(err) => return Report::failure(err),
            };
            let release_q = shell_quote(&remote_release_root);
            let bin = format!("{release_q}/bin/core-rs");
            let seed = &loaded.config.seed;
            let mut command = format!(
                "{bin} seed synthetic --profile {}",
                shell_quote(seed.profile.as_str())
            );
            if !seed.key.trim().is_empty() {
                command.push_str(&format!(" --seed-key {}", shell_quote(seed.key.trim())));
            }
            if !seed.years_span.trim().is_empty() {
                command.push_str(&format!(
                    " --years-span {}",
                    shell_quote(seed.years_span.trim())
                ));
            }
            if seed.finalize_existing {
                command.push_str(" --finalize-existing");
            }
            let effective_fr_base = fake_rails_effective_base(&loaded.config, &core_host.name);
            if !effective_fr_base.is_empty() {
                synth_env.push((
                    "FAKE_RAILS_PUBLIC_BASE_URL".to_owned(),
                    effective_fr_base.clone(),
                ));
            }
            let wait_fr = if !effective_fr_base.is_empty() {
                format!(
                    "for i in $(seq 1 20); do curl -fsSk --max-time 2 {}/health >/dev/null 2>&1 && break; sleep 1; done\n",
                    shell_quote(effective_fr_base.trim_end_matches('/'))
                )
            } else {
                String::new()
            };
            let stdin = match crate::db_urls::stdin_env_block(&synth_env) {
                Ok(s) => s,
                Err(err) => return Report::failure(format!("synthetic seed env: {err}")),
            };
            let script = format!(
                "set -eu\n\
                 unset MTLS_CA_CERT_PATH MTLS_SERVER_CERT_PATH MTLS_SERVER_KEY_PATH MTLS_CRL_PATH \
                 OBJECT_STORAGE_TLS_CA_PATH OBJECT_STORAGE_TLS_CLIENT_CERT_PATH OBJECT_STORAGE_TLS_CLIENT_KEY_PATH\n\
                 {wait_fr}{prelude}{command}\n",
                prelude = crate::db_urls::STDIN_ENV_PRELUDE,
            );
            progress_log!(
                "  seed synthetic: starting profile={} host={} timeout=3600s",
                loaded.config.seed.profile.as_str(),
                core_host.name
            );
            let seed_started = Instant::now();
            match runner.run_privileged_with_stdin(&script, Duration::from_secs(3600), &stdin) {
                Ok(out) if out.success() => {
                    progress_log!(
                        "  seed synthetic: finished in {}",
                        format_duration(seed_started.elapsed())
                    );
                    push_log!(log_lines, cli.verbose, "  seed synthetic: ok".to_owned())
                }
                Ok(out) => {
                    let detail = String::from_utf8_lossy(&out.stderr);
                    let detail = detail.lines().rev().take(8).collect::<Vec<_>>();
                    let message = format!(
                        "seed synthetic failed (status {}): {}",
                        out.status,
                        detail.into_iter().rev().collect::<Vec<_>>().join(" | ")
                    );
                    let _ = runner.close();
                    return Report::failure(message);
                }
                Err(err) => {
                    let _ = runner.close();
                    return Report::failure(format!("seed synthetic: {err}"));
                }
            }
            let _ = runner.close();
        }
        let _ = mark_done(&mut cp, &cp_path, "seed-synthetic");
    }

    // -------------------------------------------------------------------------
    // Stage 13d: UAT fixture accounts (always runs after 13c; idempotent, cheap)
    // -------------------------------------------------------------------------
    if seed_uat_stage_requested(&loaded.config, &args.only) {
        if let Some(core_host) = loaded
            .config
            .hosts
            .iter()
            .find(|h| h.roles.contains(&Role::Core) && host_selected(&args.nodes, &h.name))
        {
            let secret_map = match effective_secrets_path
                .as_deref()
                .map(crate::secrets::load_secret_map_at)
                .transpose()
            {
                Ok(map) => map.unwrap_or_default(),
                Err(err) => return Report::failure(format!("load secrets for seed-uat: {err}")),
            };
            let passwords =
                match crate::service_uat::resolve_uat_passwords(&loaded.config, &secret_map) {
                    Ok(passwords) => passwords,
                    Err(err) => return Report::failure(err),
                };
            let mut seed_uat_env: Vec<(String, String)> = plan_data
                .services
                .iter()
                .find(|svc| svc.name.starts_with("pg-core-back") && svc.host == core_host.name)
                .map(|svc| {
                    pg_deploy_plan::service_env::render_service_env_map(
                        &loaded.config,
                        &plan_data,
                        svc,
                        &resource_plan,
                        pg_deploy_plan::service_env::EnvTargetMode::RemoteSystemd,
                        &release_id,
                        &commit,
                    )
                    .into_iter()
                    .filter(|(_, value)| !value.contains("%d/") && !value.contains('\n'))
                    .collect()
                })
                .unwrap_or_default();
            match crate::db_urls::migration_env(&loaded.config, &core_host.name, false, &secret_map)
            {
                Ok(env) => seed_uat_env.extend(env),
                Err(err) => return Report::failure(format!("seed-uat env: {err}")),
            }
            if let Some(kms) = loaded
                .config
                .services
                .core
                .kms_master_key
                .as_ref()
                .and_then(|reference| crate::db_urls::SecretLookup::value(&secret_map, reference))
            {
                seed_uat_env.push(("KMS_MASTER_KEY".to_owned(), kms));
            }
            if let Some(keys) = loaded
                .config
                .services
                .core
                .kms_keys_json
                .as_ref()
                .and_then(|reference| crate::db_urls::SecretLookup::value(&secret_map, reference))
            {
                seed_uat_env.push(("KMS_KEYS_JSON".to_owned(), keys));
            }
            // The service env drops `%d/` credential paths, so the offline `admin seed-uat`
            // CLI does not receive the testing-server attestation files; deliver the signed
            // envelope, verifying keys and fingerprint inline exactly like the synthetic seed.
            if loaded.config.is_testing_server() && !loaded.config.is_production() {
                for key in [
                    "TESTING_SERVER_ATTESTATION",
                    "TESTING_SERVER_ATTESTATION_PUBKEY",
                    "TESTING_SERVER_ATTESTATION_PUBKEYS",
                    "TESTING_SERVER_ATTESTATION_KEY_IDS",
                    "TESTING_SERVER_CONFIG_FINGERPRINT",
                ] {
                    if let Some(value) =
                        crate::db_urls::SecretLookup::value(&secret_map, &format!("secret:{key}"))
                    {
                        seed_uat_env.retain(|(existing, _)| existing != key);
                        seed_uat_env.push((key.to_owned(), value));
                    }
                }
            }
            seed_uat_env.push((
                "UAT_DATA_LAB_PASSWORD".to_owned(),
                passwords.data_lab.clone(),
            ));
            seed_uat_env.push((
                "UAT_OPERATOR_PASSWORD".to_owned(),
                passwords.operator.clone(),
            ));
            seed_uat_env.push((
                "UAT_VERIFIER_PASSWORD".to_owned(),
                passwords.verifier.clone(),
            ));
            seed_uat_env.push((
                "UAT_CASE_B_OWNER_PASSWORD".to_owned(),
                passwords.case_b_owner.clone(),
            ));
            let stdin = match crate::db_urls::stdin_env_block(&seed_uat_env) {
                Ok(block) => block,
                Err(err) => return Report::failure(format!("seed-uat env: {err}")),
            };
            let mut runner = match connect_host(
                core_host,
                &mut known_hosts,
                Some(secrets_ref),
                sudo_env_ref,
                effective_policy,
            ) {
                Ok(runner) => runner,
                Err(err) => return Report::failure(err),
            };
            let release_q = shell_quote(&remote_release_root);
            let bin = format!("{release_q}/bin/core-rs");
            let script = format!(
                "set -eu\n\
                 unset MTLS_CA_CERT_PATH MTLS_SERVER_CERT_PATH MTLS_SERVER_KEY_PATH MTLS_CRL_PATH \
                 OBJECT_STORAGE_TLS_CA_PATH OBJECT_STORAGE_TLS_CLIENT_CERT_PATH OBJECT_STORAGE_TLS_CLIENT_KEY_PATH\n\
                 {prelude}{bin} admin seed-uat\n",
                prelude = crate::db_urls::STDIN_ENV_PRELUDE,
            );
            progress_log!(
                "[13d/16] UAT fixture accounts seed starting (core_host={})",
                core_host.name
            );
            let started = Instant::now();
            match runner.run_privileged_with_stdin(&script, Duration::from_secs(600), &stdin) {
                Ok(out) if out.success() => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    for line in stdout
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                    {
                        push_log!(log_lines, cli.verbose, format!("  seed-uat: {line}"));
                    }
                    if stdout.trim().is_empty() {
                        push_log!(log_lines, cli.verbose, "  seed-uat: exit 0".to_owned());
                    }
                    progress_log!(
                        "[13d/16] UAT fixture accounts seed finished in {}",
                        format_duration(started.elapsed())
                    );
                    let _ = mark_done(&mut cp, &cp_path, "seed-uat");
                }
                Ok(out) => {
                    let _ = runner.close();
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let detail = stderr.lines().rev().take(8).collect::<Vec<_>>();
                    return Report::failure(format!(
                        "seed-uat failed (status {}): {}",
                        out.status,
                        detail.into_iter().rev().collect::<Vec<_>>().join(" | ")
                    ));
                }
                Err(err) => {
                    let _ = runner.close();
                    return Report::failure(format!("seed-uat: {err}"));
                }
            }
            let _ = runner.close();
        }
    }
    stage_done!("UAT fixture accounts");

    // -------------------------------------------------------------------------
    // Stage 13e: UAT Studio + test mail sink (non-production only; no tracks API)
    // -------------------------------------------------------------------------
    if crate::service_uat::enabled(&loaded.config)
        && want_tier(&args.only, &["uat-studio", "uat"])
        && (!args.fast || want_uat || args.skip_build)
        && !should_skip(&cp, effective_resume, "uat")
    {
        let Some(repo) = repo_root.as_ref() else {
            return Report::failure("UAT Studio needs the repository checkout (--repo-root)");
        };
        let Some(host_name) = crate::service_uat::uat_host(&loaded.config) else {
            return Report::failure("uat_studio.enabled but no host carries the core role");
        };
        if let Some(host) = loaded
            .config
            .hosts
            .iter()
            .find(|h| h.name == host_name && host_selected(&args.nodes, &h.name))
        {
            progress_log!(
                "[13e/16] packaging and deploying UAT Studio + test mail sink to {}",
                host.name
            );
            let bundle = match crate::service_uat::package_bundle(
                repo,
                &loaded.state_root.join("uat-studio.tar.zst"),
            ) {
                Ok(bundle) => bundle,
                Err(err) => return Report::failure(format!("UAT bundle: {err}")),
            };
            let secret_map = match effective_secrets_path
                .as_deref()
                .map(crate::secrets::load_secret_map_at)
                .transpose()
            {
                Ok(map) => map.unwrap_or_default(),
                Err(err) => return Report::failure(format!("load secrets for UAT: {err}")),
            };
            let passwords =
                match crate::service_uat::resolve_uat_passwords(&loaded.config, &secret_map) {
                    Ok(passwords) => passwords,
                    Err(err) => return Report::failure(err),
                };
            let runner_urls =
                match crate::db_urls::uat_runner_urls(&loaded.config, &host.name, &secret_map) {
                    Ok(urls) => urls,
                    Err(err) => return Report::failure(format!("UAT runner URLs: {err}")),
                };
            let password = match loaded.config.uat_studio.basic_auth_password.as_deref() {
                Some(reference) => {
                    match crate::db_urls::SecretLookup::value(&secret_map, reference) {
                        Some(value) => Some(value),
                        None => {
                            return Report::failure(format!(
                            "uat_studio.basic_auth_password: {reference} is not in the secret store"
                        ));
                        }
                    }
                }
                None => None,
            };
            let mut runner = match connect_host(
                host,
                &mut known_hosts,
                Some(secrets_ref),
                sudo_env_ref,
                effective_policy,
            ) {
                Ok(r) => r,
                Err(err) => return Report::failure(err),
            };
            match crate::service_uat::deploy(
                &mut runner,
                &loaded.config,
                &bundle,
                &release_id,
                password.as_deref(),
                &passwords,
                &runner_urls,
                &host.name,
            ) {
                Ok(lines) => log_lines.extend(lines),
                Err(err) => {
                    let _ = runner.close();
                    return Report::failure(format!("UAT Studio: {err}"));
                }
            }
            let _ = runner.close();
        }
        let _ = mark_done(&mut cp, &cp_path, "uat");
    }
    stage_done!("uat studio & mail sink");

    // -------------------------------------------------------------------------
    // Stage 14: Rolling Batch Remote `SO_REUSEPORT` Handoff, Release Pruning & State Update
    // -------------------------------------------------------------------------
    let mut fast_restarted_services: BTreeSet<String> = BTreeSet::new();
    if !should_skip(&cp, effective_resume, "handoff") {
        progress_log!(
            "[14/16] service activation starting (fast={}, hosts={})",
            args.fast,
            selected_hosts.len()
        );
        if args.fast {
            // Direct parallel activation: no SO_REUSEPORT double-start, no readiness/drain waits.
            // Per-service and (when the selection owns it) the global current link are flipped,
            // the fast marker is written, then all changed units are restarted in one systemd
            // invocation per host.
            let changed_bins: BTreeSet<String> = match fast_scope_state.as_ref() {
                Some(scope) => scope.rust_packages.iter().cloned().collect(),
                None => packages_for_only(&args.only)
                    .iter()
                    .map(|package| (*package).to_owned())
                    .collect(),
            };
            let changed_portals: BTreeSet<String> = match fast_scope_state.as_ref() {
                Some(scope) => scope
                    .portals
                    .iter()
                    .map(|portal| portal_short_name(portal).to_owned())
                    .collect(),
                None => portal_dirs
                    .iter()
                    .map(|portal| portal_short_name(portal).to_owned())
                    .collect(),
            };
            let core_changed = changed_bins.contains("core-rs");
            // The Sandbox core is mandatory and shares the core-rs binary.
            let sandbox_core_changed = match fast_scope_state.as_ref() {
                Some(scope) => scope.restarts_sandbox(true),
                None => core_changed,
            };
            let mut changed_services_by_host: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for svc in &plan_data.services {
                if svc.impl_ != ImplKind::Rs
                    || !host_selected(&args.nodes, &svc.host)
                    || pg_deploy_plan::systemd::is_provisioner_managed(&svc.name)
                    || svc.name.starts_with("pg-backup-daemon")
                    || svc.name.starts_with("pg-object-storage-daemon")
                {
                    continue;
                }
                let sandbox_co_restart =
                    sandbox_core_changed && svc.name.starts_with("pg-core-sandbox");
                if !sandbox_co_restart && !service_matches_only(&args.only, &svc.name) {
                    continue;
                }
                let binary_changed = pg_deploy_plan::systemd::binary_for(&svc.name)
                    .is_some_and(|binary| changed_bins.contains(binary));
                if binary_changed || installed_services.contains(&svc.name) || sandbox_co_restart {
                    changed_services_by_host
                        .entry(svc.host.clone())
                        .or_default()
                        .push(svc.name.clone());
                    fast_restarted_services.insert(svc.name.clone());
                }
            }
            let marker = FastDeployMarker {
                schema: fast_deploy::FAST_MARKER_SCHEMA,
                profile: "fast-deploy".to_owned(),
                release: release_id.clone(),
                commit: commit.clone(),
                deployed_at_unix: util::now_unix(),
                changed_bins: changed_bins.iter().cloned().collect(),
                changed_portals: changed_portals.iter().cloned().collect(),
            };
            let marker_json = match marker.to_json() {
                Ok(json) => json,
                Err(error) => return Report::failure(format!("fast marker: {error}")),
            };
            let aux_changed_any = changed_bins.iter().any(|package| {
                package == "backup-daemon-rs"
                    || package == "object-storage-daemon-rs"
                    || package == "wal-fetch"
            });
            if changed_services_by_host.is_empty() && changed_portals.is_empty() && !aux_changed_any
            {
                push_log!(
                    log_lines,
                    cli.verbose,
                    "[14/16] fast no-op: no binaries, portals or service configuration changed"
                        .to_owned()
                );
            } else {
                // A non-handoff unit (Fake Rails) executes `/opt/pg/current/bin/...`; restarting
                // it without moving the shared link would run the old binary.
                let non_handoff_changed = changed_services_by_host
                    .values()
                    .flatten()
                    .any(|name| !pg_deploy_plan::systemd::supports_handoff(name));
                let switch_global = switch_global_release(&args.only) || non_handoff_changed;
                let keep = loaded.config.deployment.keep_releases.max(1);
                let kh_ref = &known_hosts;
                let release_root = &remote_release_root;
                let rel_id = &release_id;
                let services_map = &changed_services_by_host;
                let portals_ref = &changed_portals;
                let bins_ref = &changed_bins;
                let marker_ref = &marker_json;
                let probes_ref = &fast_host_probes;
                let outcome = run_parallel_hosts(&selected_hosts, max_parallel, |host| {
                    let services = services_map.get(&host.name).cloned().unwrap_or_default();
                    let host_has_portal_change = [
                        ("admin", Role::Admin),
                        ("merchant", Role::Merchant),
                        ("checkout", Role::Checkout),
                        ("fake-rails", Role::FakeRails),
                    ]
                    .iter()
                    .any(|(short, role)| portals_ref.contains(*short) && host.has_role(*role));
                    // Aux daemons (backup/object/wal-fetch) are restarted by their Stage 9
                    // provisioners; still write the fast marker and state on their hosts.
                    let host_has_aux_change = (bins_ref.contains("backup-daemon-rs")
                        && host.has_role(Role::Backup))
                        || (bins_ref.contains("object-storage-daemon-rs")
                            && host.has_role(Role::ObjectStorage))
                        || (bins_ref.contains("wal-fetch") && host.has_role(Role::PgPrimary));
                    if services.is_empty() && !host_has_portal_change && !host_has_aux_change {
                        return Ok(());
                    }
                    let mut local_kh = kh_ref.clone();
                    let pooled = host_pool.take(&host.name);
                    let from_pool = pooled.is_some();
                    let mut runner = match pooled {
                        Some(runner) => runner,
                        None => connect_host(
                            host,
                            &mut local_kh,
                            Some(secrets_ref),
                            sudo_env_ref,
                            effective_policy,
                        )?,
                    };
                    let restart_units: Vec<String> = services
                        .iter()
                        .map(|name| {
                            let unit = plan_data
                                .service(name)
                                .map(|service| service.systemd_unit.clone())
                                .unwrap_or_else(|| name.clone());
                            pg_deploy_plan::systemd::unit_name(&unit)
                        })
                        .collect();
                    let script = fast_deploy::activation_script(
                        release_root,
                        &services,
                        switch_global,
                        &restart_units,
                        marker_ref,
                    );
                    let mut activation =
                        runner.run_privileged_checked(&script, Duration::from_secs(120));
                    if activation.is_err() && from_pool {
                        // Retry once on a fresh session; activation is idempotent.
                        let _ = runner.close();
                        let mut fresh_kh = kh_ref.clone();
                        runner = connect_host(
                            host,
                            &mut fresh_kh,
                            Some(secrets_ref),
                            sudo_env_ref,
                            effective_policy,
                        )?;
                        activation =
                            runner.run_privileged_checked(&script, Duration::from_secs(120));
                    }
                    activation
                        .map_err(|error| format!("fast activation on {}: {error}", host.name))?;
                    let prune_script =
                        prune_old_releases_script("/opt/pg/releases", "/opt/pg/services", keep);
                    let _ = runner.run_privileged(&prune_script, Duration::from_secs(30));
                    let previous_release = probes_ref
                        .get(&host.name)
                        .and_then(|probe| probe.state.as_ref())
                        .and_then(|state| state.current_release.clone());
                    let next_state = RemoteDeployState {
                        schema: 1,
                        deploy_name: loaded.config.deployment.name.clone(),
                        last_plan_fingerprint: rel_id.clone(),
                        previous_release,
                        current_release: Some(rel_id.clone()),
                        bootstrapped_at_unix: probes_ref
                            .get(&host.name)
                            .and_then(|probe| probe.state.as_ref())
                            .map(|state| state.bootstrapped_at_unix)
                            .filter(|value| *value > 0)
                            .unwrap_or_else(util::now_unix),
                        completed_stages: vec![
                            "bootstrap".to_owned(),
                            "storage".to_owned(),
                            "migrate".to_owned(),
                            "services".to_owned(),
                            "handoff".to_owned(),
                        ],
                        in_progress_run_id: None,
                    };
                    if let Ok(write) = write_remote_state_script(&next_state) {
                        let _ = runner.run_privileged(&write, Duration::from_secs(15));
                    }
                    host_pool.put(&host.name, runner);
                    Ok(())
                });
                if let Err(error) = outcome {
                    return Report::failure(error);
                }
                // Record the fast release locally so `pgctl rollback` works identically.
                let state_path = ReleaseState::default_path();
                if let Ok(mut state) = ReleaseState::load(&state_path) {
                    state.record(ReleaseRecord {
                        version: format!("fast-{commit}"),
                        commit: commit.clone(),
                        archive: String::new(),
                        manifest: String::new(),
                        installed_at_unix: util::now_unix(),
                        schema_min: None,
                        schema_max: None,
                    });
                    let _ = state.save(&state_path);
                }
            }
            let _ = mark_done(&mut cp, &cp_path, "handoff");
        } else {
            let mut by_host: BTreeMap<String, Vec<HandoffPlan>> = BTreeMap::new();
            let mut restart_units_by_host: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for svc in &plan_data.services {
                if svc.impl_ == ImplKind::Rs
                    && host_selected(&args.nodes, &svc.host)
                    && service_matches_only(&args.only, &svc.name)
                {
                    if supports_handoff(&svc.name) {
                        let view = ServiceView {
                            name: svc.name.clone(),
                            host: svc.host.clone(),
                            port: svc.port,
                            implementation: svc.impl_,
                            replicas: svc.replicas,
                            systemd_unit: svc.systemd_unit.clone(),
                        };
                        let creds =
                            pg_deploy_plan::credentials_for_config(&loaded.config, &svc.name);
                        let user = crate::commands_ops::service_account(&loaded.config, &svc.name);
                        let metrics_bind =
                            pg_deploy_plan::metrics_bind_for(&loaded.config, &svc.name);
                        let quota = if loaded.config.resources.cgroup_limits {
                            resource_plan.hosts.get(&svc.host).and_then(|h| {
                                h.service_quotas.iter().find(|q| q.unit_name == svc.name)
                            })
                        } else {
                            None
                        };
                        let unit_options = pg_deploy_plan::UnitOptions {
                            user,
                            group: user,
                            credentials: Some(creds.as_slice()),
                            metrics_bind: metrics_bind.as_deref(),
                            memory_high_mb: quota.map(|q| q.memory_high_mb),
                            memory_max_mb: quota.map(|q| q.memory_max_mb),
                            cpu_weight: quota.map(|q| q.cpu_weight),
                        };
                        match HandoffPlan::new_with_options(
                            &view,
                            &release_id,
                            None,
                            "up",
                            Some(&unit_options),
                        ) {
                            Ok(hp) => by_host.entry(svc.host.clone()).or_default().push(hp),
                            Err(err) => {
                                return Report::failure(format!(
                                    "handoff plan {}: {err}",
                                    svc.name
                                ));
                            }
                        }
                    } else if !pg_deploy_plan::systemd::is_provisioner_managed(&svc.name)
                        && !svc.name.starts_with("pg-backup-daemon")
                        && !svc.name.starts_with("pg-object-storage-daemon")
                    {
                        restart_units_by_host
                            .entry(svc.host.clone())
                            .or_default()
                            .push(pg_deploy_plan::systemd::unit_name(&svc.systemd_unit));
                    }
                }
            }
            let batch_size = usize::from(
                args.rolling_batch
                    .unwrap_or(loaded.config.deployment.rolling_batch_size)
                    .max(1),
            );
            let kh_ref = &known_hosts;
            let plans_map = &by_host;
            let restarts_map = &restart_units_by_host;
            let keep = loaded.config.deployment.keep_releases.max(1);
            let cfg_ref = &loaded.config;
            let rel_id_ref = &release_id;

            if let Err(err) = run_parallel_hosts(&selected_hosts, batch_size, |host| {
                let mut local_kh = kh_ref.clone();
                let mut runner = connect_host(
                    host,
                    &mut local_kh,
                    Some(secrets_ref),
                    sudo_env_ref,
                    effective_policy,
                )?;
                if let Some(plans) = plans_map.get(&host.name) {
                    for hp in plans {
                        execute_remote_handoff(
                            &mut runner,
                            hp,
                            "/opt/pg/releases",
                            "/opt/pg/services",
                        )
                        .map_err(|err| format!("handoff {}@{}: {err}", hp.service, host.name))?;
                    }
                }
                if let Some(units) = restarts_map.get(&host.name) {
                    for unit in units {
                        runner
                            .run_privileged_checked(
                                &format!("systemctl restart {}", shell_quote(unit)),
                                Duration::from_secs(60),
                            )
                            .map_err(|err| format!("restart {unit}@{}: {err}", host.name))?;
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
    }
    push_log!(
        log_lines,
        cli.verbose,
        if args.fast {
            "[14/16] fast direct parallel activation complete; unchanged releases pruned".to_owned()
        } else {
            "[14/16] zero-downtime SO_REUSEPORT rolling handoff complete & old releases pruned"
                .to_owned()
        },
    );
    stage_done!("rolling handoff");

    // -------------------------------------------------------------------------
    // Stage 15: Cross-Host Health & mTLS Verification
    // -------------------------------------------------------------------------
    if !args.skip_verify {
        progress_log!(
            "[15/16] fleet verification starting (fast_smoke={})",
            args.fast
        );
        let policy_problems =
            pg_deploy_plan::verify::verification_policy_problems(&loaded.config, &plan_data);
        if !policy_problems.is_empty() {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: log_lines,
                stderr: policy_problems,
            };
        }
        let mut checks: Vec<_> = verification_checks(&plan_data)
            .into_iter()
            .filter(|c| {
                host_selected(&args.nodes, &c.host)
                    && (service_matches_only(&args.only, &c.service)
                        || (args.fast
                            && pg_deploy_plan::verify::is_critical_verification_service(
                                &c.service,
                            )))
            })
            .collect();
        if args.fast {
            // Fast smoke always covers the mandatory isolation checks (Live core, Sandbox core,
            // Fake Rails, primary database policy/seed rows) plus every service restarted in
            // this run. It never becomes a skipped no-op when nothing restarted.
            checks.retain(|check| {
                fast_restarted_services.contains(&check.service)
                    || pg_deploy_plan::verify::is_critical_verification_service(&check.service)
            });
            if checks.is_empty() {
                return Report {
                    exit: EXIT_PRECONDITION,
                    stdout: log_lines,
                    stderr: vec![
                        "[FAST_SMOKE_PLAN_EMPTY] fast deploy produced no critical verification checks; refusing a green verification".to_owned(),
                    ],
                };
            }
        }
        let verify_report = if args.fast {
            match crate::commands_verify::verify_fleet_with_secrets_timeout(
                &loaded.config,
                &plan_data,
                &checks,
                &mut known_hosts,
                Some(&loaded.secrets),
                &args.sudo_password_env,
                false,
                Duration::from_secs(10),
            ) {
                Ok(report) => report,
                Err(err) => return Report::failure(format!("verify stage: {err}")),
            }
        } else {
            match crate::commands_verify::verify_fleet_with_secrets(
                &loaded.config,
                &plan_data,
                &checks,
                &mut known_hosts,
                Some(&loaded.secrets),
                &args.sudo_password_env,
                true,
            ) {
                Ok(report) => report,
                Err(err) => return Report::failure(format!("verify stage: {err}")),
            }
        };
        if cli.verbose {
            for outcome in &verify_report.outcomes {
                eprintln!(
                    "[verify] {} {}@{}: {}",
                    if outcome.ok { "ok" } else { "FAIL" },
                    outcome.name,
                    outcome.host,
                    outcome.detail
                );
            }
        }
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
        push_log!(
            log_lines,
            cli.verbose,
            format!(
                "[15/16] {} passed ({}/{} checks)",
                if args.fast {
                    "fast smoke"
                } else {
                    "fleet verify"
                },
                verify_report.passed,
                verify_report.total
            )
        );
    } else {
        push_log!(
            log_lines,
            cli.verbose,
            "[15/16] fleet verify skipped (--skip-verify)".to_owned()
        );
    }
    stage_done!("fleet verify");

    // -------------------------------------------------------------------------
    // Stage 16: Post-Deploy Live Watch Window + Auto-Rollback Gate (Exit 4/5)
    // -------------------------------------------------------------------------
    let watch_policy = WatchPolicy::from_settings(&loaded.config.deployment.watch);
    // A fresh deploy has no previous release on this runner (hosted runners keep no state), so an
    // automatic rollback could not run. Verification is the gate; watch only runs when the
    // operator explicitly asks for it.
    let fresh_run = args.fresh || args.force_fresh;
    // Fast deploys never wait through the multi-minute watch window; verification is the gate.
    let should_watch = !args.fast
        && !args.skip_watch
        && (args.watch
            || (!fresh_run
                && loaded.config.deployment.watch.enabled
                && watch_policy.window_seconds > 0));
    if should_watch {
        progress_log!(
            "[16/16] post-deploy live watch window starting (duration={}s, interval=10s)",
            watch_policy.window_seconds
        );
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
        print_subreport(cli.verbose, "watch", &wr);
        if wr.exit != EXIT_OK {
            return fail_with_subreport(log_lines, wr);
        }
        push_log!(
            log_lines,
            cli.verbose,
            format!(
                "[16/16] watch window passed ({} min cleanly observed)",
                loaded.config.deployment.watch.window_minutes
            )
        );
    } else {
        push_log!(
            log_lines,
            cli.verbose,
            if args.fast {
                "[16/16] watch window skipped (fast deploy)".to_owned()
            } else {
                "[16/16] watch window skipped".to_owned()
            }
        );
    }
    stage_done!("watch window");
    let _ = stage_mark.elapsed();

    // Persist convergence/baseline state only after the whole pipeline (including verification)
    // succeeded, so a failed run always re-runs infrastructure next time.
    if let Err(error) = util::write_atomic(&infra_hash_path, infra_hash.as_bytes(), 0o600) {
        push_log!(
            log_lines,
            cli.verbose,
            format!("  WARN could not persist infra hash: {error}")
        );
    }
    if args.fast {
        let state_bins: Vec<String> = match fast_scope_state.as_ref() {
            Some(scope) => scope.rust_packages.clone(),
            None => packages_for_only(&args.only)
                .iter()
                .map(|package| (*package).to_owned())
                .collect(),
        };
        let state_portals: Vec<String> = match fast_scope_state.as_ref() {
            Some(scope) => scope.portals.clone(),
            None => portal_dirs.clone(),
        };
        let path = fast_scope::state_path(&loaded.state_root);
        let mut hosts = fast_scope::load_state(&path)
            .map(|state| state.hosts)
            .unwrap_or_default();
        for host in &selected_hosts {
            hosts.insert(host.name.clone(), commit.clone());
        }
        let fast_state = FastDeployState {
            schema: fast_scope::FAST_STATE_SCHEMA,
            deploy_name: loaded.config.deployment.name.clone(),
            commit: commit.clone(),
            recorded_at_unix: util::now_unix(),
            changed_bins: state_bins,
            changed_portals: state_portals,
            migrations_dirty: !fast_migrations_match,
            hosts,
        };
        if let Err(error) = fast_scope::save_state(&path, &fast_state) {
            push_log!(
                log_lines,
                cli.verbose,
                format!("  WARN could not persist fast-deploy baseline: {error}")
            );
        }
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

    push_log!(
        log_lines,
        cli.verbose,
        "stage timings (finished stages; watch window is a configured wait, not work):".to_owned()
    );
    for (stage, duration) in &stage_timings {
        push_log!(
            log_lines,
            cli.verbose,
            format!("  {:>8}  {stage}", format_duration(*duration))
        );
    }
    push_log!(
        log_lines,
        cli.verbose,
        format!(
            "DONE: deployed {} ({}) across {} host(s) in {}s | admin=https://{} merchant=https://{} checkout=https://{}",
            release_id,
            mode_plan.fleet_mode.as_str(),
            selected_hosts.len(),
            started.elapsed().as_secs(),
            admin_domain,
            merchant_domain,
            checkout_domain,
        )
    );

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
    let secrets_ref = &loaded.secrets;
    let sudo_env_ref = &args.sudo_password_env;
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
        let mut runner = match connect_host(
            host,
            &mut known_hosts,
            Some(secrets_ref),
            sudo_env_ref,
            policy,
        ) {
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
            "echo \"RELEASE=$(readlink -f /opt/pg/current 2>/dev/null || echo none)\" ; \
             if [ -f /opt/pg/current/.fast-deploy.json ] || ls /opt/pg/services/*/current/.fast-deploy.json >/dev/null 2>&1; then echo 'FAST=true'; else echo 'FAST=false'; fi ; \
             for u in {unit_args}; do printf '%s=%s\\n' \"$u\" \"$(systemctl is-active \"$u\" 2>/dev/null || echo inactive)\"; done"
        );
        let out = runner.run_script(&script, Duration::from_secs(15));
        let _ = runner.close();
        match out {
            Ok(o) => {
                let stdout = String::from_utf8_lossy(&o.stdout);
                let mut current_release = "none".to_owned();
                let mut fast_deploy = false;
                let mut svc_states = BTreeMap::new();
                for line in stdout.lines() {
                    if let Some(rel) = line.strip_prefix("RELEASE=") {
                        current_release = rel.to_owned();
                    } else if let Some(value) = line.strip_prefix("FAST=") {
                        fast_deploy = value.trim() == "true";
                    } else if let Some((u, st)) = line.split_once('=') {
                        svc_states.insert(u.to_owned(), st.to_owned());
                    }
                }
                host_rows.push(serde_json::json!({
                    "host": host.name,
                    "address": host.address,
                    "reachable": true,
                    "current_release": current_release,
                    "fast_deploy": fast_deploy,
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
        let badge = if row["fast_deploy"].as_bool() == Some(true) {
            " [FAST-DEV]"
        } else {
            ""
        };
        lines.push(format!(
            "{name}: active {active}/{total} units | current={rel}{badge}"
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
    let secrets_ref = &loaded.secrets;
    let sudo_env_ref = &args.sudo_password_env;
    let mut runner = match connect_host(
        host,
        &mut known_hosts,
        Some(secrets_ref),
        sudo_env_ref,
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
    let secrets_ref = &loaded.secrets;
    let sudo_env_ref = &args.sudo_password_env;
    let policy = loaded.config.deployment.known_hosts_policy;

    let mut lines = Vec::new();
    for host in &loaded.config.hosts {
        let mut runner = match connect_host(
            host,
            &mut known_hosts,
            Some(secrets_ref),
            sudo_env_ref,
            policy,
        ) {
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

/// A resume checkpoint can claim the PKI stage is done while the directory was deleted by hand.
/// Never skip issuance then: later stages (including the state backup) would otherwise run against
/// a missing CA and seal a recovery bundle that cannot restore mTLS.
fn pki_stage_required(checkpoint_skips: bool, _rotate: bool, pki_present: bool) -> bool {
    // A completed PKI checkpoint means this run already rotated/issued the certificates. Re-running
    // `--resume --rotate-certs` must not mint a newer CA: subsequent stages are skipped by the
    // same checkpoint and the target would keep the certificates from the interrupted run.
    !checkpoint_skips || !pki_present
}

#[allow(clippy::too_many_arguments)]
fn run_stage_6b_state_backup(
    loaded: &LoadedDeployment,
    known_hosts_path: &Path,
    release_id: &str,
    commit: &str,
    is_fast: bool,
    dry_run: bool,
    verbose: bool,
    log_lines: &mut Vec<String>,
) -> Result<(), String> {
    let state_fp = crate::state_backup::compute_state_fingerprint(loaded, known_hosts_path);
    let stage_started = Instant::now();
    verbose_progress(
        verbose,
        format!(
            "[6b/16] state backup: starting (deploy={}, fingerprint={}, fast_reuse_eligible={})",
            loaded.config.deployment.name,
            state_fp,
            is_fast && !dry_run
        ),
    );
    if is_fast && !dry_run {
        if let Some(receipt) =
            crate::state_backup::try_reuse_fast_receipt(loaded, &state_fp, util::now_unix())
        {
            if verbose {
                let msg = format!(
                    "[6b/16] state backup receipt valid & unchanged (fast reuse: gdrive={})",
                    receipt.gdrive_file_id
                );
                eprintln!("{msg}");
                log_lines.push(msg);
            } else {
                log_lines.push(format!(
                    "[6b/16] state backup receipt valid & unchanged (fast reuse: gdrive={})",
                    receipt.gdrive_file_id
                ));
            }
            return Ok(());
        }
    }

    let pki_dir = util::expand_tilde(Path::new(&loaded.config.tls.pki_dir));
    let pki_missing =
        !pki_dir.join("internal-ca.crt").is_file() || !pki_dir.join("internal-ca.key").is_file();
    if pki_missing {
        if dry_run {
            let msg = format!(
                "[6b/16] WARN [STATE_BACKUP_PKI_MISSING] {} has no internal-ca.crt/internal-ca.key; a real run would refuse to seal a PKI-less recovery bundle",
                pki_dir.display()
            );
            if verbose {
                eprintln!("{msg}");
            }
            log_lines.push(msg);
        } else {
            return Err(format!(
                "[STATE_BACKUP_PKI_MISSING] control-host PKI is missing at {} (expected internal-ca.crt and internal-ca.key); refusing to seal a PKI-less recovery bundle. Recover the PKI before the state backup.",
                pki_dir.display()
            ));
        }
    }

    if !known_hosts_path.is_file() {
        if dry_run {
            let msg = format!(
                "[6b/16] WARN [STATE_BACKUP_KNOWN_HOSTS_MISSING] {} does not exist; a real run would refuse a bundle without SSH host-key trust",
                known_hosts_path.display()
            );
            if verbose {
                eprintln!("{msg}");
            }
            log_lines.push(msg);
        } else {
            return Err(format!(
                "[STATE_BACKUP_KNOWN_HOSTS_MISSING] {} does not exist; refusing a recovery bundle without SSH host-key trust. Run the preflight (or pass --known-hosts) first.",
                known_hosts_path.display()
            ));
        }
    }

    let passphrase = crate::state_backup::resolve_passphrase(loaded)?;
    verbose_progress(
        verbose,
        format!(
            "[6b/16] state backup: packing control-host state and sealing with age::scrypt (work factor {})",
            crate::state_backup::bundle::DEFAULT_SCRYPT_WORK_FACTOR
        ),
    );
    let seal_started = Instant::now();
    let sealed = crate::state_backup::bundle::build_and_seal_bundle(
        loaded,
        known_hosts_path,
        &passphrase,
        &crate::state_backup::bundle::BundleBuildOptions {
            release_id: release_id.to_owned(),
            git_commit: commit.to_owned(),
            git_tag: None,
            git_dirty: false,
            scrypt_work_factor: crate::state_backup::bundle::DEFAULT_SCRYPT_WORK_FACTOR,
        },
    )?;
    verbose_progress(
        verbose,
        format!(
            "[6b/16] state backup: sealed bundle {} ({} bytes) in {}",
            sealed.manifest.bundle_id,
            sealed.ciphertext.len(),
            format_duration(seal_started.elapsed())
        ),
    );

    if dry_run {
        verbose_progress(
            verbose,
            "[6b/16] state backup: running local bundle decryption + restore drill (dry-run; Google Drive skipped)",
        );
        let drill_started = Instant::now();
        let drill = crate::state_backup::drill::run_bundle_restore_drill(
            &sealed.ciphertext,
            Some(&sealed.bundle_sha256),
            &passphrase,
            Some(loaded),
        )?;
        verbose_progress(
            verbose,
            format!(
                "[6b/16] state backup: local restore drill passed ({} checks) in {}",
                drill.checks.len(),
                format_duration(drill_started.elapsed())
            ),
        );
        let msg = format!(
            "[6b/16] dry-run state backup & local restore drill PASSED ({} checks; Google Drive upload skipped)",
            drill.checks.len()
        );
        if verbose {
            eprintln!("{msg}");
        }
        log_lines.push(msg);
        return Ok(());
    }

    let local_dir = crate::state_backup::resolve_local_backup_dir(loaded);
    verbose_progress(
        verbose,
        format!(
            "[6b/16] state backup: writing local encrypted bundle to {}",
            local_dir.display()
        ),
    );
    std::fs::create_dir_all(&local_dir)
        .and_then(|_| {
            crate::state_backup::bundle::set_dir_mode_0700(&local_dir)
                .map_err(std::io::Error::other)
        })
        .map_err(|e| {
            format!(
                "prepare local state backup dir {}: {e}",
                local_dir.display()
            )
        })?;
    let bundle_filename = format!("{}.tar.zst.age", sealed.manifest.bundle_id);
    let local_path = local_dir.join(&bundle_filename);
    util::write_atomic(&local_path, &sealed.ciphertext, 0o600)
        .map_err(|e| format!("write {}: {e}", local_path.display()))?;

    let folder_id = loaded
        .config
        .state_backup
        .gdrive
        .folder_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            crate::agent_guard::format_input_required(
                "STATE_BACKUP_GDRIVE_FOLDER_REQUIRED",
                "state_backup.gdrive.folder_id",
                "DEPLOY_STATE_GDRIVE_FOLDER_ID is missing",
                "DEPLOY_STATE_GDRIVE_FOLDER_ID in deploy.env",
            )
        })?;
    verbose_progress(
        verbose,
        format!(
            "[6b/16] state backup: preparing Google Drive client (folder_id={})",
            folder_id
        ),
    );
    let gdrive_started = Instant::now();
    let gdrive = crate::state_backup::gdrive::GdriveClient::from_config(
        &loaded.config.state_backup.gdrive,
        &loaded.secrets,
    )?;
    verbose_progress(
        verbose,
        format!(
            "[6b/16] state backup: Google Drive client ready in {}",
            format_duration(gdrive_started.elapsed())
        ),
    );

    let mut props = BTreeMap::new();
    props.insert("pgctl_bundle".to_owned(), "1".to_owned());
    props.insert("format_version".to_owned(), "1".to_owned());
    props.insert(
        "deploy_name".to_owned(),
        loaded.config.deployment.name.clone(),
    );
    props.insert(
        "environment".to_owned(),
        loaded.config.deployment.environment.as_str().to_owned(),
    );
    props.insert("git_commit".to_owned(), commit.to_owned());

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("create async runtime: {e}"))?;
    verbose_progress(
        verbose,
        format!(
            "[6b/16] state backup: uploading encrypted bundle {} ({} bytes) to Google Drive",
            bundle_filename,
            sealed.ciphertext.len()
        ),
    );
    let upload_started = Instant::now();
    let uploaded = rt.block_on(gdrive.upload_bundle(
        folder_id,
        &bundle_filename,
        &sealed.ciphertext,
        &sealed.bundle_sha256,
        &props,
    ))?;
    verbose_progress(
        verbose,
        format!(
            "[6b/16] state backup: Google Drive upload complete (file_id={}) in {}; downloading it back for round-trip drill",
            uploaded.id,
            format_duration(upload_started.elapsed())
        ),
    );
    let download_started = Instant::now();
    let downloaded = rt.block_on(gdrive.download_bundle(&uploaded.id))?;
    verbose_progress(
        verbose,
        format!(
            "[6b/16] state backup: Google Drive round-trip download complete ({} bytes) in {}; verifying SHA-256 and decrypting",
            downloaded.len(),
            format_duration(download_started.elapsed())
        ),
    );
    let drill_started = Instant::now();
    let drill = crate::state_backup::drill::run_bundle_restore_drill(
        &downloaded,
        Some(&sealed.bundle_sha256),
        &passphrase,
        Some(loaded),
    )?;
    verbose_progress(
        verbose,
        format!(
            "[6b/16] state backup: downloaded bundle SHA-256 verified and restore drill passed ({} checks) in {}",
            drill.checks.len(),
            format_duration(drill_started.elapsed())
        ),
    );

    let receipt = crate::state_backup::StateBackupReceipt {
        format_version: 1,
        bundle_id: sealed.manifest.bundle_id.clone(),
        deployment_name: loaded.config.deployment.name.clone(),
        environment: loaded.config.deployment.environment.as_str().to_owned(),
        drilled_at_unix: util::now_unix(),
        state_fingerprint_sha256: state_fp,
        bundle_sha256: sealed.bundle_sha256.clone(),
        size_bytes: sealed.ciphertext.len() as u64,
        local_bundle_path: local_path.display().to_string(),
        gdrive_file_id: uploaded.id.clone(),
        gdrive_folder_id: folder_id.to_owned(),
        drill_passed: drill.passed,
        pki_ca_sha256: drill.restored_pki_ca_sha256.clone(),
    };
    verbose_progress(
        verbose,
        "[6b/16] state backup: saving receipt and pruning old local/Drive bundles",
    );
    crate::state_backup::save_receipt(loaded, &local_dir, &receipt)?;
    crate::state_backup::prune_local_bundles(
        &local_dir,
        loaded.config.state_backup.local_retention_count as usize,
        &sealed.manifest.bundle_id,
    );
    let _ = rt.block_on(gdrive.prune_old_bundles(
        folder_id,
        &loaded.config.deployment.name,
        loaded.config.state_backup.gdrive.retention_count as usize,
        &uploaded.id,
    ));
    verbose_progress(
        verbose,
        format!(
            "[6b/16] state backup: phase complete in {} (upload+download+drill dominated the stage)",
            format_duration(stage_started.elapsed())
        ),
    );

    let msg = format!(
        "[6b/16] state backup & Google Drive round-trip drill PASSED (bundle={}, gdrive={}, {} checks)",
        sealed.manifest.bundle_id,
        uploaded.id,
        drill.checks.len()
    );
    if verbose {
        eprintln!("{msg}");
    }
    log_lines.push(msg);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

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
    fn up_with_testing_live_emulator_requires_a_non_production_testing_server() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env_path = dir.path().join("deploy.env");
        std::fs::write(
            &env_path,
            "DEPLOY_NAME=demo-box\nDEPLOY_ENV=staging\nDEPLOY_TARGET_HOST=127.0.0.1\nDEPLOY_SSH_USER=root\nMERCHANT_SSL_MODE=self_signed\nCHECKOUT_SSL_MODE=self_signed\nTESTING_SERVER=false\n",
        )
        .expect("write env");
        let cli = Cli {
            json: false,
            verbose: false,
            config: None,
            env: Some(env_path),
            command: crate::cli::Command::Version,
        };
        let report = run_up(
            &cli,
            &UpArgs {
                offline: true,
                preflight_only: true,
                with_testing_live_emulator: true,
                ..UpArgs::default()
            },
        );
        assert_eq!(report.exit, EXIT_USAGE, "{report:?}");
        assert!(
            report
                .stderr
                .join(" ")
                .contains("TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER"),
            "{report:?}"
        );

        let prod_env = dir.path().join("prod.env");
        std::fs::write(
            &prod_env,
            "DEPLOY_NAME=demo-prod\nDEPLOY_ENV=production\nDEPLOY_TARGET_HOST=127.0.0.1\nDEPLOY_SSH_USER=root\nMERCHANT_SSL_MODE=self_signed\nCHECKOUT_SSL_MODE=self_signed\nTESTING_SERVER=false\n",
        )
        .expect("write prod env");
        let prod_cli = Cli {
            json: false,
            verbose: false,
            config: None,
            env: Some(prod_env),
            command: crate::cli::Command::Version,
        };
        let report = run_up(
            &prod_cli,
            &UpArgs {
                offline: true,
                preflight_only: true,
                with_testing_live_emulator: true,
                ..UpArgs::default()
            },
        );
        assert_eq!(report.exit, EXIT_USAGE, "{report:?}");
        assert!(
            report
                .stderr
                .join(" ")
                .contains("TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN"),
            "{report:?}"
        );
    }

    #[test]
    fn up_preflight_only_and_force_fresh_prod_guard_work() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env_path = dir.path().join("deploy.env");
        std::fs::write(
            &env_path,
            "DEPLOY_NAME=demo-box\nDEPLOY_ENV=staging\nDEPLOY_TARGET_HOST=127.0.0.1\nDEPLOY_SSH_USER=root\nMERCHANT_SSL_MODE=self_signed\nCHECKOUT_SSL_MODE=self_signed\nAUTO_GENERATE_MISSING_SECRETS=true\nDEPLOY_STATE_BACKUP_ENABLED=false\n",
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
             OBJECT_STORAGE_LIVE_KEK_KEYRING=v1:a4c9e2f71b83d6059e3f4a7c8b2d1e6f0a5c8b7d9e3f2a1c4b6d8e0f1a2c3b4d\n\
             OBJECT_STORAGE_SANDBOX_KEK_KEYRING=v1:b5d8f3e82c94e716af405b8d9c3e2f170b6d9c8ea4f302bd5c7e9f1a2b3d4c5e\n\
             BACKUP_ENCRYPTION_KEY_HEX=7d3e9a1c5b8f2046e7d3c9a1b5f802461a9c3e7d5b2f8046c3e1a9d7f5b20486\n\
             DEPLOY_STATE_BACKUP_PASSPHRASE=strong-memorable-passphrase-1234\n\
             DEPLOY_STATE_GDRIVE_FOLDER_ID=1AbCdEfGhIjKlMnOpQrStUvWxYz012345\n\
             DEPLOY_STATE_GDRIVE_AUTH_MODE=service_account\n\
             DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_JSON='{\"type\":\"service_account\",\"client_email\":\"a@b.iam.gserviceaccount.com\",\"private_key\":\"unused\"}'\n\
             TESTING_SERVER=false\n\
             SANDBOX_ENABLED=true\n\
             FAKE_RAILS_ENABLED=true\n\
             FAKE_RAILS_SSL=true\n\
             FAKE_RAILS_DOMAIN=fakerails.example.com\n\
             FAKE_RAILS_PUBLIC_BASE_URL=https://fakerails.example.com:8444\n\
             FAKE_RAILS_ALLOWED_CIDRS=10.10.0.0/24\n\
             FAKE_RAILS_ADMIN_PASSWORD=T7!qZ2#vL9@wR4$xK8&mN3\n\
             FAKE_RAILS_JWT_SECRET=f3a8c2e19d7b6504a1e8c3f72b9d605e\n\
             FAKE_RAILS_SEEDER_TOKEN=7b3e9d1c6a4f80e25d9c2b7a1f603e84\n\
             FAKE_RAILS_CONTROL_TOKEN=c4f8e2a9b7d1635f0a1c9e7d2b4865f3\n\
             FAKE_RAILS_DB_PASSWORD=N6#vB2!qM9@xK4$pT7&wR3\n\
             FAKE_RAILS_PROVIDER_API_KEY=fk_uat_8c2e4a7f1b9d6053e2a8c4f1b7d9e605\n\
             FAKE_RAILS_PROVIDER_API_SECRET=S8!dF2@hJ5#kL9$mN4%pQ\n",
        );
        let webhook_key = pg_deploy_config::encode_fake_rails_webhook_rsa_key(
            &pg_deploy_config::generate_fake_rails_webhook_rsa_key_pem().expect("webhook key"),
        );
        prod_body.push_str(&format!(
            "FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY={webhook_key}\n"
        ));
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
                offline: true,
                force_fresh: true,
                dry_run: true,
                ..UpArgs::default()
            },
        );
        assert_eq!(ff_report.exit, EXIT_PRECONDITION, "{ff_report:?}");
        assert!(
            ff_report.stderr[0].contains("--i-know-what-i-am-doing")
                || ff_report.stderr[0].contains("AGENT_BYPASS_FORBIDDEN"),
            "{ff_report:?}"
        );

        // Production without a verified backup needs the explicit safety acknowledgement.
        let backup_report = run_up(
            &prod_cli,
            &UpArgs {
                offline: true,
                allow_migration_without_backup: true,
                dry_run: true,
                ..UpArgs::default()
            },
        );
        assert_eq!(backup_report.exit, EXIT_PRECONDITION, "{backup_report:?}");
        assert!(
            backup_report.stderr[0].contains("--allow-migration-without-backup"),
            "{backup_report:?}"
        );

        // --fresh with an --only that omits storage/migrate is refused before build/PKI.
        let only_report = run_up(
            &cli,
            &UpArgs {
                offline: true,
                fresh: true,
                dry_run: true,
                only: vec!["admin".to_owned()],
                ..UpArgs::default()
            },
        );
        assert_eq!(only_report.exit, EXIT_PRECONDITION, "{only_report:?}");
        assert!(only_report.stderr[0].contains("fresh/force-fresh"));
    }

    #[test]
    fn portal_scope_names_normalise_to_upload_keys() {
        assert_eq!(portal_short_name("admin-front"), "admin");
        assert_eq!(portal_short_name("merchant-front"), "merchant");
        assert_eq!(portal_short_name("checkout-front"), "checkout");
        assert_eq!(portal_short_name("fake-rails-front"), "fake-rails");
        assert_eq!(portal_short_name("admin"), "admin");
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
        assert!(service_matches_only(
            &["nginx".to_owned()],
            "pg-admin-nginx"
        ));
        assert!(!service_matches_only(&["core".to_owned()], "pg-postgres"));
        assert!(service_matches_only(
            &["postgres".to_owned()],
            "pg-postgres"
        ));
        assert!(host_selected(&["app-1".to_owned()], "app-1"));
        assert!(!host_selected(&["app-1".to_owned()], "db-1"));

        assert!(switch_global_release(&[]));
        assert!(!switch_global_release(&["admin".to_owned()]));
        assert!(!switch_global_release(&["merchant".to_owned()]));
        assert!(!switch_global_release(&["fake-rails".to_owned()]));
        assert!(switch_global_release(&["core".to_owned()]));
        assert!(switch_global_release(&["backup".to_owned()]));
        assert!(switch_global_release(&["storage".to_owned()]));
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

        let mut fingerprinted = reloaded.clone();
        fingerprinted.fingerprint = Some("config-a".to_owned());
        let same = apply_fingerprint(fingerprinted.clone(), "config-a");
        assert!(same.completed.contains("preflight"));
        let reset = apply_fingerprint(fingerprinted, "config-b");
        assert!(
            reset.completed.is_empty(),
            "a changed fingerprint must reset"
        );
        assert_eq!(reset.fingerprint.as_deref(), Some("config-b"));
    }

    #[test]
    fn checkpoint_fingerprint_covers_selection() {
        let config = PgctlConfig::default();
        let first = run_fingerprint(&config, None, &UpArgs::default());
        let selected = UpArgs {
            only: vec!["core".to_owned()],
            ..UpArgs::default()
        };
        assert_ne!(first, run_fingerprint(&config, None, &selected));
        assert_eq!(
            first,
            run_fingerprint(&config, None, &UpArgs::default()),
            "the same config/selection must be stable"
        );
    }

    #[test]
    fn fast_deploy_refuses_fresh_and_rotation_before_config_load() {
        let cli = Cli {
            json: false,
            verbose: false,
            config: None,
            env: None,
            command: crate::cli::Command::Version,
        };
        for args in [
            UpArgs {
                fast: true,
                fresh: true,
                ..UpArgs::default()
            },
            UpArgs {
                fast: true,
                force_fresh: true,
                ..UpArgs::default()
            },
            UpArgs {
                fast: true,
                rotate_certs: true,
                ..UpArgs::default()
            },
            UpArgs {
                fast: true,
                mode: Some("fresh".to_owned()),
                ..UpArgs::default()
            },
            UpArgs {
                fast: true,
                offline: true,
                ..UpArgs::default()
            },
        ] {
            let report = run_up(&cli, &args);
            assert_eq!(report.exit, EXIT_USAGE, "{report:?}");
            assert!(report.stderr[0].contains("--fast"), "{report:?}");
        }
    }

    #[test]
    fn fast_deploy_refused_on_production_even_with_override_flag() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env_path = dir.path().join("prod-fast.env");
        let mut body =
            pg_deploy_config::generate_env_template(pg_deploy_config::EnvPreset::ProductionHa);
        body.push_str(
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
             OBJECT_STORAGE_LIVE_KEK_KEYRING=v1:a4c9e2f71b83d6059e3f4a7c8b2d1e6f0a5c8b7d9e3f2a1c4b6d8e0f1a2c3b4d\n\
             OBJECT_STORAGE_SANDBOX_KEK_KEYRING=v1:b5d8f3e82c94e716af405b8d9c3e2f170b6d9c8ea4f302bd5c7e9f1a2b3d4c5e\n\
             BACKUP_ENCRYPTION_KEY_HEX=7d3e9a1c5b8f2046e7d3c9a1b5f802461a9c3e7d5b2f8046c3e1a9d7f5b20486\n\
             DEPLOY_STATE_BACKUP_PASSPHRASE=strong-memorable-passphrase-1234\n\
             DEPLOY_STATE_GDRIVE_FOLDER_ID=1AbCdEfGhIjKlMnOpQrStUvWxYz012345\n\
             DEPLOY_STATE_GDRIVE_AUTH_MODE=service_account\n\
             DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_JSON='{\"type\":\"service_account\",\"client_email\":\"a@b.iam.gserviceaccount.com\",\"private_key\":\"unused\"}'\n\
             TESTING_SERVER=false\n\
             SANDBOX_ENABLED=true\n\
             FAKE_RAILS_ENABLED=true\n\
             FAKE_RAILS_SSL=true\n\
             FAKE_RAILS_DOMAIN=fakerails.example.com\n\
             FAKE_RAILS_PUBLIC_BASE_URL=https://fakerails.example.com:8444\n\
             FAKE_RAILS_ALLOWED_CIDRS=10.10.0.0/24\n\
             FAKE_RAILS_ADMIN_PASSWORD=T7!qZ2#vL9@wR4$xK8&mN3\n\
             FAKE_RAILS_JWT_SECRET=f3a8c2e19d7b6504a1e8c3f72b9d605e\n\
             FAKE_RAILS_SEEDER_TOKEN=7b3e9d1c6a4f80e25d9c2b7a1f603e84\n\
             FAKE_RAILS_CONTROL_TOKEN=c4f8e2a9b7d1635f0a1c9e7d2b4865f3\n\
             FAKE_RAILS_DB_PASSWORD=N6#vB2!qM9@xK4$pT7&wR3\n\
             FAKE_RAILS_PROVIDER_API_KEY=fk_uat_8c2e4a7f1b9d6053e2a8c4f1b7d9e605\n\
             FAKE_RAILS_PROVIDER_API_SECRET=S8!dF2@hJ5#kL9$mN4%pQ\n",
        );
        let webhook_key = pg_deploy_config::encode_fake_rails_webhook_rsa_key(
            &pg_deploy_config::generate_fake_rails_webhook_rsa_key_pem().expect("webhook key"),
        );
        body.push_str(&format!(
            "FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY={webhook_key}\n"
        ));
        std::fs::write(&env_path, body).expect("write prod env");
        let cli = Cli {
            json: false,
            verbose: false,
            config: None,
            env: Some(env_path),
            command: crate::cli::Command::Version,
        };
        let report = run_up(
            &cli,
            &UpArgs {
                fast: true,
                i_know_what_i_am_doing: true,
                skip_preflight: true,
                dry_run: true,
                ..UpArgs::default()
            },
        );
        assert_eq!(report.exit, EXIT_PRECONDITION, "{report:?}");
        assert!(
            report.stderr[0].contains("--fast deploy is strictly forbidden"),
            "{report:?}"
        );
    }

    #[test]
    fn fake_rails_seed_bases_use_backend_loopback_colocated_and_vhost_when_remote() {
        let host = |name: &str, address: &str, roles: Vec<Role>| pg_deploy_config::Host {
            name: name.to_owned(),
            address: address.to_owned(),
            private_ip: address.to_owned(),
            roles,
            ..pg_deploy_config::Host::default()
        };
        let mut colocated = PgctlConfig::new(Environment::Development);
        colocated.hosts = vec![host(
            "core-1",
            "10.0.0.11",
            vec![Role::Core, Role::FakeRails],
        )];
        assert_eq!(
            fake_rails_effective_base(&colocated, "core-1"),
            "http://127.0.0.1:4104"
        );
        assert_eq!(
            fake_rails_provider_base(&colocated, "core-1"),
            "http://127.0.0.1:8444"
        );

        let mut remote = PgctlConfig::new(Environment::Staging);
        remote.hosts = vec![
            host("core-1", "10.0.0.11", vec![Role::Core]),
            host("rails-1", "10.0.0.20", vec![Role::FakeRails]),
        ];
        remote.services.fake_rails.ssl = true;
        // The default loopback URL is never used for a remote Fake Rails host.
        assert_eq!(
            fake_rails_effective_base(&remote, "core-1"),
            "https://10.0.0.20:8444"
        );
        assert_eq!(
            fake_rails_provider_base(&remote, "core-1"),
            "https://10.0.0.20:8444"
        );
        remote.services.fake_rails.public_base_url =
            "https://fakerails.example.test:8444/".to_owned();
        assert_eq!(
            fake_rails_provider_base(&remote, "core-1"),
            "https://fakerails.example.test:8444"
        );
    }

    #[test]
    fn checkpoint_fingerprint_covers_fast_mode() {
        let config = PgctlConfig::default();
        let regular = run_fingerprint(&config, None, &UpArgs::default());
        let fast = run_fingerprint(
            &config,
            None,
            &UpArgs {
                fast: true,
                ..UpArgs::default()
            },
        );
        let fast_no_scope = run_fingerprint(
            &config,
            None,
            &UpArgs {
                fast: true,
                no_auto_scope: true,
                ..UpArgs::default()
            },
        );
        let fast_seed = run_fingerprint(
            &config,
            None,
            &UpArgs {
                fast: true,
                with_seed: true,
                ..UpArgs::default()
            },
        );
        assert_ne!(regular, fast);
        assert_ne!(fast, fast_no_scope);
        assert_ne!(fast, fast_seed);
    }

    #[test]
    fn production_refuses_skip_state_backup_and_skip_pre_deploy_drill_even_with_override() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env_path = dir.path().join("deploy.env");
        let mut body =
            pg_deploy_config::generate_env_template(pg_deploy_config::EnvPreset::ProductionHa);
        body.push_str(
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
             OBJECT_STORAGE_LIVE_KEK_KEYRING=v1:a4c9e2f71b83d6059e3f4a7c8b2d1e6f0a5c8b7d9e3f2a1c4b6d8e0f1a2c3b4d\n\
             OBJECT_STORAGE_SANDBOX_KEK_KEYRING=v1:b5d8f3e82c94e716af405b8d9c3e2f170b6d9c8ea4f302bd5c7e9f1a2b3d4c5e\n\
             BACKUP_ENCRYPTION_KEY_HEX=7d3e9a1c5b8f2046e7d3c9a1b5f802461a9c3e7d5b2f8046c3e1a9d7f5b20486\n\
             DEPLOY_STATE_BACKUP_PASSPHRASE=strong-memorable-passphrase-1234\n\
             DEPLOY_STATE_GDRIVE_FOLDER_ID=1AbCdEfGhIjKlMnOpQrStUvWxYz012345\n\
             DEPLOY_STATE_GDRIVE_AUTH_MODE=service_account\n\
             DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_JSON='{\"type\":\"service_account\",\"client_email\":\"a@b.iam.gserviceaccount.com\",\"private_key\":\"unused\"}'\n\
             TESTING_SERVER=false\n\
             SANDBOX_ENABLED=true\n\
             FAKE_RAILS_ENABLED=true\n\
             FAKE_RAILS_SSL=true\n\
             FAKE_RAILS_DOMAIN=fakerails.example.com\n\
             FAKE_RAILS_PUBLIC_BASE_URL=https://fakerails.example.com:8444\n\
             FAKE_RAILS_ALLOWED_CIDRS=10.10.0.0/24\n\
             FAKE_RAILS_ADMIN_PASSWORD=T7!qZ2#vL9@wR4$xK8&mN3\n\
             FAKE_RAILS_JWT_SECRET=f3a8c2e19d7b6504a1e8c3f72b9d605e\n\
             FAKE_RAILS_SEEDER_TOKEN=7b3e9d1c6a4f80e25d9c2b7a1f603e84\n\
             FAKE_RAILS_CONTROL_TOKEN=c4f8e2a9b7d1635f0a1c9e7d2b4865f3\n\
             FAKE_RAILS_DB_PASSWORD=N6#vB2!qM9@xK4$pT7&wR3\n\
             FAKE_RAILS_PROVIDER_API_KEY=fk_uat_8c2e4a7f1b9d6053e2a8c4f1b7d9e605\n\
             FAKE_RAILS_PROVIDER_API_SECRET=S8!dF2@hJ5#kL9$mN4%pQ\n",
        );
        let webhook_key = pg_deploy_config::encode_fake_rails_webhook_rsa_key(
            &pg_deploy_config::generate_fake_rails_webhook_rsa_key_pem().expect("webhook key"),
        );
        body.push_str(&format!(
            "FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY={webhook_key}\n"
        ));
        std::fs::write(&env_path, body).expect("write env");

        let cli = Cli::try_parse_from(["pgctl", "--env", env_path.to_str().unwrap(), "version"])
            .expect("cli");
        let r1 = run_up(
            &cli,
            &UpArgs {
                skip_state_backup: true,
                i_know_what_i_am_doing: true,
                human_approved_override: Some("override".to_owned()),
                ..UpArgs::default()
            },
        );
        assert_eq!(r1.exit, EXIT_PRECONDITION);

        let r2 = run_up(
            &cli,
            &UpArgs {
                skip_pre_deploy_drill: true,
                i_know_what_i_am_doing: true,
                human_approved_override: Some("override".to_owned()),
                ..UpArgs::default()
            },
        );
        assert_eq!(r2.exit, EXIT_PRECONDITION);
    }
}

#[cfg(test)]
mod pki_stage_tests {
    use super::pki_stage_required;

    #[test]
    fn a_deleted_pki_is_reissued_even_when_the_checkpoint_says_it_is_done() {
        assert!(
            pki_stage_required(true, false, false),
            "a stale pki checkpoint must not skip a missing CA"
        );
        assert!(!pki_stage_required(true, false, true));
        assert!(
            !pki_stage_required(true, true, true),
            "a resumed run whose PKI checkpoint completed must not rotate the CA again"
        );
        assert!(pki_stage_required(false, false, true));
    }
}

#[cfg(test)]
mod seed_uat_stage_tests {
    use super::seed_uat_stage_requested;
    use pg_deploy_config::{Environment, PgctlConfig};

    fn config(environment: Environment, enabled: bool) -> PgctlConfig {
        let mut config = PgctlConfig::new(environment);
        config.uat_studio.enabled = enabled;
        config
    }

    #[test]
    fn seed_uat_runs_for_core_seed_and_uat_tiers_only_when_enabled() {
        let dev = config(Environment::Development, true);
        for alias in [
            "core",
            "storage",
            "postgres",
            "migrate",
            "seed",
            "seed-uat",
            "uat-studio",
            "uat",
        ] {
            assert!(
                seed_uat_stage_requested(&dev, &[alias.to_owned()]),
                "{alias} must select Stage 13d"
            );
        }
        assert!(
            seed_uat_stage_requested(&dev, &[]),
            "full deploy selects it"
        );
        for alias in ["admin", "merchant", "checkout", "fake-rails", "backup"] {
            assert!(
                !seed_uat_stage_requested(&dev, &[alias.to_owned()]),
                "{alias} must not run seed-uat"
            );
        }
        assert!(!seed_uat_stage_requested(
            &config(Environment::Development, false),
            &[]
        ));
        assert!(!seed_uat_stage_requested(
            &config(Environment::Production, true),
            &[]
        ));
    }
}
