//! `pgctl deploy` remote strategies (`local-build` default, `remote-build`).
//!
//! The verified single-host stack runs `pgctl local up` under a systemd unit from a checkout-like
//! directory. This module builds the release on the operator's machine by default, uploads one
//! compressed archive, and installs it into `<remote-dir>/backend-rs/target/release` plus
//! `share/db` (and optionally the SPA portals and the UAT Studio). The remote host therefore does
//! not need a Rust toolchain. `--strategy remote-build` uploads the `backend-rs` source and builds
//! there instead.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use pg_deploy_config::{ImplKind, PgctlConfig};
use pg_deploy_plan::{is_provisioner_managed, plan};

use crate::cli::{Cli, DeployArgs, DeployStrategy};
use crate::commands::{Report, EXIT_FAILURE};
use crate::ssh::transport::shell_quote;
use crate::ssh::{HostLock, KnownHosts, RemoteRunner, SshTarget};
use crate::util;

/// Binaries shipped by a backend release (same list as `release build`).
const BINARIES: &[&str] = &[
    "core-rs",
    "admin-edge",
    "merchant-edge",
    "checkout-edge",
    "fake-rails-rs",
    "backup-daemon-rs",
    "object-storage-daemon-rs",
    "pgctl",
    "wal-fetch",
];

const PORTALS: &[(&str, &str, &str)] = &[
    ("admin", "admin-front", "pg-local-admin-front"),
    ("merchant", "merchant-front", "pg-local-merchant-front"),
    ("checkout", "checkout-front", "pg-local-checkout-front"),
    (
        "fake-rails",
        "fake-rails-front",
        "pg-local-fake-rails-front",
    ),
];

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn default_known_hosts() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
        .join("pgctl/known_hosts")
}

fn default_state_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/state"))
        .join("pgctl")
}

fn discover_repo(explicit: &Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(path) = explicit {
        let path = util::expand_tilde(path);
        if path.join("backend-rs/Cargo.toml").is_file() {
            return Ok(path);
        }
        return Err(format!(
            "{} does not contain backend-rs/Cargo.toml",
            path.display()
        ));
    }
    if let Some(path) = std::env::var_os("PGCTL_REPO_ROOT") {
        let path = PathBuf::from(path);
        if path.join("backend-rs/Cargo.toml").is_file() {
            return Ok(path);
        }
    }
    let mut current = std::env::current_dir().map_err(|error| error.to_string())?;
    loop {
        if current.join("backend-rs/Cargo.toml").is_file() {
            return Ok(current);
        }
        if !current.pop() {
            break;
        }
    }
    Err("cannot find the repository root (pass --repo or run inside the checkout)".to_owned())
}

fn git_commit(repo: &Path) -> String {
    if let Ok(commit) = std::env::var("GIT_COMMIT") {
        if !commit.trim().is_empty() {
            return commit.trim().to_owned();
        }
    }
    let output = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(repo)
        .output();
    match output {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }
        _ => "unknown".to_owned(),
    }
}

fn release_id(repo: &Path) -> String {
    let commit = git_commit(repo);
    let stamp = time_stamp();
    format!("{stamp}-{commit}")
}

fn time_stamp() -> String {
    // UTC `YYYYMMDDHHMMSS` without pulling a time crate.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = now / 86_400;
    let seconds = now % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    format!(
        "{year:04}{month:02}{day:02}{:02}{:02}{:02}",
        seconds / 3600,
        (seconds % 3600) / 60,
        seconds % 60
    )
}

/// Howard Hinnant's `civil_from_days` (days since 1970-01-01).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

fn copy_tree(source: &Path, destination: &Path) -> Result<(), String> {
    if !source.is_dir() {
        return Err(format!("{} is not a directory", source.display()));
    }
    std::fs::create_dir_all(destination)
        .map_err(|error| format!("cannot create {}: {error}", destination.display()))?;
    for entry in std::fs::read_dir(source)
        .map_err(|error| format!("cannot read {}: {error}", source.display()))?
    {
        let entry = entry.map_err(|error| error.to_string())?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        if entry
            .file_type()
            .map_err(|error| error.to_string())?
            .is_dir()
        {
            copy_tree(&from, &to)?;
        } else {
            std::fs::copy(&from, &to).map_err(|error| {
                format!(
                    "cannot copy {} -> {}: {error}",
                    from.display(),
                    to.display()
                )
            })?;
        }
    }
    Ok(())
}

fn run_local(command: &mut Command, what: &str) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|error| format!("cannot run {what}: {error}"))?;
    if !status.success() {
        return Err(format!("{what} failed with {status}"));
    }
    Ok(())
}

fn stage_binaries(bin_dir: &Path, stage: &Path, strip: bool) -> Result<(), String> {
    let bin = stage.join("bin");
    std::fs::create_dir_all(&bin).map_err(|error| error.to_string())?;
    let mut missing = Vec::new();
    for name in BINARIES {
        let source = bin_dir.join(name);
        if !source.is_file() {
            missing.push((*name).to_owned());
            continue;
        }
        let target = bin.join(name);
        std::fs::copy(&source, &target).map_err(|error| {
            format!(
                "cannot copy {} -> {}: {error}",
                source.display(),
                target.display()
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))
                .map_err(|error| error.to_string())?;
        }
        if strip {
            // Best effort: a failed strip is not fatal (some toolchains/builds already strip).
            let _ = Command::new("strip")
                .args(["--strip-all", target.to_str().unwrap_or_default()])
                .status();
        }
    }
    if !missing.is_empty() {
        return Err(format!(
            "missing compiled binaries in {}: {} (run `cargo build --release --workspace`)",
            bin_dir.display(),
            missing.join(", ")
        ));
    }
    Ok(())
}

fn build_archive(repo: &Path, args: &DeployArgs, id: &str) -> Result<PathBuf, String> {
    let bin_dir = args
        .bin_dir
        .clone()
        .map(|path| util::expand_tilde(&path))
        .unwrap_or_else(|| repo.join("backend-rs/target/release"));
    let out_dir = repo.join(".local/pgctl/releases");
    std::fs::create_dir_all(&out_dir).map_err(|error| error.to_string())?;
    let stage = out_dir.join(format!(".stage-{id}-{}", std::process::id()));
    if stage.exists() {
        std::fs::remove_dir_all(&stage).map_err(|error| error.to_string())?;
    }
    std::fs::create_dir_all(&stage).map_err(|error| error.to_string())?;

    stage_binaries(&bin_dir, &stage, !args.no_strip)?;
    copy_tree(&repo.join("backend-rs/db"), &stage.join("share/db"))?;

    if args.with_portals {
        for (name, source, _) in PORTALS {
            let dist = repo.join(source).join("dist");
            if !dist.is_dir() {
                return Err(format!(
                    "{} is missing; run `bun run build` in {}",
                    dist.display(),
                    source
                ));
            }
            copy_tree(&dist, &stage.join("portals").join(name).join("dist"))?;
        }
    }
    if args.with_uat {
        let uat = repo.join("uat-studio");
        let target = stage.join("uat");
        std::fs::create_dir_all(&target).map_err(|error| error.to_string())?;
        for entry in ["dist", "server", "catalog"] {
            copy_tree(&uat.join(entry), &target.join(entry))?;
        }
        for entry in ["package.json", "bun.lock"] {
            let from = uat.join(entry);
            if from.is_file() {
                std::fs::copy(&from, target.join(entry)).map_err(|error| error.to_string())?;
            }
        }
        std::fs::create_dir_all(target.join("data")).map_err(|error| error.to_string())?;
    }

    let metadata = serde_json::json!({
        "release": id,
        "commit": git_commit(repo),
        "built_at_unix": util::now_unix(),
        "strategy": "local-build",
        "portals": args.with_portals,
        "uat": args.with_uat,
    });
    std::fs::write(
        stage.join("release.json"),
        format!(
            "{}\n",
            serde_json::to_string_pretty(&metadata).unwrap_or_default()
        ),
    )
    .map_err(|error| error.to_string())?;

    let archive = out_dir.join(format!("pg-release-{id}.tar.zst"));
    let _ = std::fs::remove_file(&archive);
    let mut command = Command::new("tar");
    command
        .arg("--zstd")
        .arg("-cf")
        .arg(&archive)
        .arg("-C")
        .arg(&stage)
        .arg(".");
    run_local(&mut command, "tar --zstd")?;
    let _ = std::fs::remove_dir_all(&stage);
    Ok(archive)
}

fn load_deployment(
    cli: &Cli,
    args: &DeployArgs,
) -> Result<crate::config_load::LoadedDeployment, Report> {
    crate::config_load::load_deployment_source(cli, args.file.as_deref(), None)
        .map_err(|error| error.into_report())
}

/// Unique remote hosts that run Rust services, deduplicated by SSH endpoint.
fn remote_hosts(config: &PgctlConfig) -> Vec<pg_deploy_config::Host> {
    let desired = plan(config);
    let mut names: Vec<String> = desired
        .services
        .iter()
        .filter(|service| service.impl_ == ImplKind::Rs && !is_provisioner_managed(&service.name))
        .map(|service| service.host.clone())
        .collect();
    names.sort();
    names.dedup();
    let mut seen = std::collections::BTreeSet::new();
    let mut hosts = Vec::new();
    for name in names {
        if let Some(host) = config.hosts.iter().find(|host| host.name == name) {
            let key = format!("{}:{}:{}", host.address, host.ssh_port, host.ssh_user);
            if seen.insert(key) {
                hosts.push(host.clone());
            }
        }
    }
    hosts
}

fn remote_finish_script(args: &DeployArgs, id: &str) -> String {
    let remote = args.remote_dir.display().to_string();
    let remote_q = shell_quote(&remote);
    let unit_q = shell_quote(&args.stack_unit);
    let mut restart = vec![args.stack_unit.clone()];
    if args.with_portals {
        restart.extend(PORTALS.iter().map(|(_, _, unit)| (*unit).to_owned()));
    }
    if args.with_uat {
        restart.push("pg-local-uat-studio".to_owned());
    }
    let restart_list = restart
        .iter()
        .map(|unit| shell_quote(unit))
        .collect::<Vec<_>>()
        .join(" ");
    let restart_block = if args.no_restart {
        format!(
            "systemctl is-active --quiet {unit_q} || true\nsystemctl show --property=ActiveState,NRestarts --value {unit_q} || true\n"
        )
    } else {
        format!(
            "systemctl stop {unit_q} || true\nsystemctl start {unit_q}\nsystemctl is-active --quiet {unit_q}\nfor unit in {restart_list}; do if systemctl list-unit-files --no-legend \"$unit.service\" | grep -q .; then systemctl is-active --quiet \"$unit\" || systemctl restart \"$unit\"; systemctl is-active --quiet \"$unit\"; fi; done\nsystemctl show --property=ActiveState,NRestarts --value {unit_q}\n"
        )
    };
    let release_prefix_q = shell_quote(&format!(
        "{{\"release\":{},\"installed_at_unix\":",
        serde_json::to_string(id).unwrap_or_else(|_| "\"unknown\"".to_owned())
    ));
    format!(
        "set -euo pipefail\n\
cd {remote_q}\n\
install -d -m 0750 .local/pgctl-local\n\
printf '%s%s}}\\n' {release_prefix_q} \"$(date +%s)\" > .local/pgctl-local/release.json\n\
{restart_block}",
    )
}

fn remote_script(args: &DeployArgs, id: &str, archive_remote: &str) -> String {
    let remote = args.remote_dir.display().to_string();
    let remote_q = shell_quote(&remote);
    let archive_q = shell_quote(archive_remote);
    let unit_q = shell_quote(&args.stack_unit);
    let portal_copy = if args.with_portals {
        PORTALS
            .iter()
            .map(|(name, directory, _)| {
                let dst_q = shell_quote(&format!("{remote}/{directory}/dist/"));
                format!(
                    "  if [ -d .incoming/portals/{name}/dist ]; then rsync -a --delete --chown=pgdeploy:pgdeploy .incoming/portals/{name}/dist/ {dst_q}; fi\n"
                )
            })
            .collect::<String>()
    } else {
        String::new()
    };
    let uat_copy = if args.with_uat {
        let dst_q = shell_quote(&format!("{remote}/uat-studio/"));
        format!(
            "  if [ -d .incoming/uat ]; then rsync -a --delete --chown=pgdeploy:pgdeploy .incoming/uat/ {dst_q}; fi\n"
        )
    } else {
        String::new()
    };
    let portal_dirs = PORTALS
        .iter()
        .map(|(_, directory, _)| shell_quote(&format!("{remote}/{directory}")))
        .collect::<Vec<_>>()
        .join(" ");
    let uat_dir_q = shell_quote(&format!("{remote}/uat-studio"));
    let unpack = format!(
        "set -euo pipefail\n\
cd {remote_q}\n\
rm -rf .incoming\n\
install -d -m 0750 .incoming\n\
tar --zstd -xf {archive_q} -C .incoming\n\
# stop the supervised stack before replacing binaries that are currently mapped\n\
systemctl stop {unit_q} || true\n\
trap 'systemctl start {unit_q} || true' ERR\n\
install -d -m 0755 backend-rs/target/release backend-rs/target/share {portal_dirs} {uat_dir_q}\n\
rsync -a --delete --chown=pgdeploy:pgdeploy .incoming/bin/ backend-rs/target/release/\n\
chmod 0755 backend-rs/target/release/*\n\
rsync -a --delete --chown=pgdeploy:pgdeploy .incoming/share/db/ backend-rs/target/share/db/\n\
{portal_copy}{uat_copy}\
rm -rf .incoming\n",
    );
    format!("{unpack}{}", remote_finish_script(args, id))
}

fn build_remote_source(repo: &Path, host: &str, id: &str) -> Result<PathBuf, String> {
    let out = repo.join(".local/pgctl/releases");
    std::fs::create_dir_all(&out).map_err(|error| error.to_string())?;
    let archive = out.join(format!("pg-source-{id}.tar.zst"));
    let _ = std::fs::remove_file(&archive);
    let mut command = Command::new("tar");
    command
        .arg("--zstd")
        .arg("-cf")
        .arg(&archive)
        .arg("--exclude=backend-rs/target")
        .arg("-C")
        .arg(repo)
        .arg("backend-rs");
    run_local(&mut command, &format!("source tar for {host}"))?;
    Ok(archive)
}

fn deploy_one(
    host: &pg_deploy_config::Host,
    policy: pg_deploy_config::KnownHostsPolicy,
    secrets: &crate::secrets::SecretMap,
    args: &DeployArgs,
    archive: &Path,
    id: &str,
    strategy: DeployStrategy,
) -> Result<String, Report> {
    let known_path = args.known_hosts.clone().unwrap_or_else(default_known_hosts);
    let state = args.state_dir.clone().unwrap_or_else(default_state_dir);
    let lock = HostLock::acquire(&state, &host.name)
        .map_err(|error| Report::failure(error.to_string()))?;
    let mut known =
        KnownHosts::load(&known_path).map_err(|error| Report::failure(error.to_string()))?;
    let mut target = SshTarget::from_host(host);
    if crate::ssh::is_local_host(&host.address) && target.key_path.is_none() {
        target.address = format!("local://{}", host.address);
    }
    let sudo =
        crate::config_load::resolve_sudo_password(host, Some(secrets), &args.sudo_password_env);
    let mut runner =
        RemoteRunner::connect_with_policy(&target, &mut known, policy, sudo, |_, _| {
            policy == pg_deploy_config::KnownHostsPolicy::Tofu
        })
        .map_err(|error| Report::failure(error.to_string()))?;

    let output = if strategy == DeployStrategy::LocalBuild {
        let remote_archive = format!("/tmp/pg-release-{id}-{}.tar.zst", std::process::id());
        runner
            .upload_file_streamed(archive, &remote_archive, 0o600, 1024 * 1024)
            .map_err(|error| Report::failure(format!("upload {}: {error}", archive.display())))?;
        let script = remote_script(args, id, &remote_archive);
        let output = runner
            .run_privileged_checked(&script, Duration::from_secs(1800))
            .map_err(|error| Report::failure(format!("install {}: {error}", host.name)))?;
        let _ = runner.run_privileged_checked(
            &format!("rm -f -- {}", shell_quote(&remote_archive)),
            Duration::from_secs(60),
        );
        output
    } else {
        // `remote-build`: upload the source archive cleanly with streaming chunks, compile on
        // the host, copy binaries + share/db, and run the finish/restart step without referencing
        // any local-build release tarball.
        let source = archive;
        let source_remote = format!("/tmp/pg-source-{id}.tar.zst");
        let source_q = shell_quote(&source_remote);
        let remote_str = args.remote_dir.display().to_string();
        let remote_q = shell_quote(&remote_str);
        let unit_q = shell_quote(&args.stack_unit);
        runner
            .upload_file_streamed(source, &source_remote, 0o600, 1024 * 1024)
            .map_err(|error| Report::failure(format!("upload source: {error}")))?;
        let build = format!(
            "set -euo pipefail\nrm -rf /opt/pg/build-src\ninstall -d -m 0750 /opt/pg/build-src\ntar --zstd -xf {source_q} -C /opt/pg/build-src\ncd /opt/pg/build-src/backend-rs\ncargo build --release --workspace\n"
        );
        runner
            .run_privileged_checked(&build, Duration::from_secs(3600))
            .map_err(|error| Report::failure(format!("remote cargo build: {error}")))?;
        let binaries_q = BINARIES
            .iter()
            .map(|bin| shell_quote(bin))
            .collect::<Vec<_>>()
            .join(" ");
        let copy = format!(
            "set -euo pipefail\n\
systemctl stop {unit_q} || true\n\
trap 'systemctl start {unit_q} || true' ERR\n\
install -d -m 0755 {remote_q}/backend-rs/target/release {remote_q}/backend-rs/target/share/db\n\
for b in {binaries_q}; do install -m 0755 /opt/pg/build-src/backend-rs/target/release/\"$b\" {remote_q}/backend-rs/target/release/\"$b\"; done\n\
rsync -a --delete --chown=pgdeploy:pgdeploy /opt/pg/build-src/backend-rs/db/ {remote_q}/backend-rs/target/share/db/\n"
        );
        runner
            .run_privileged_checked(&copy, Duration::from_secs(300))
            .map_err(|error| Report::failure(format!("install remote binaries: {error}")))?;
        let _ =
            runner.run_privileged_checked(&format!("rm -f -- {source_q}"), Duration::from_secs(60));
        runner
            .run_privileged_checked(&remote_finish_script(args, id), Duration::from_secs(1800))
            .map_err(|error| Report::failure(format!("finish {}: {error}", host.name)))?
    };
    let _ = runner.close();
    drop(lock);
    Ok(format!(
        "{} ({}): {}",
        host.name,
        host.address,
        output.trim()
    ))
}

/// Run the `local-build` / `remote-build` deployment strategies.
pub fn run(cli: &Cli, args: &DeployArgs, execute: bool) -> Report {
    let loaded = match load_deployment(cli, args) {
        Ok(loaded) => loaded,
        Err(report) => return report,
    };
    let config = &loaded.config;
    let repo = match discover_repo(&args.repo) {
        Ok(repo) => repo,
        Err(message) => return Report::failure(message),
    };
    let hosts = remote_hosts(config);
    if hosts.is_empty() {
        return Report::failure("the plan has no host running a Rust service");
    }
    if args.dry_run {
        return Report::ok(vec![
            format!(
                "strategy {:?}; repo {}; {} host(s): {}",
                args.strategy,
                repo.display(),
                hosts.len(),
                hosts
                    .iter()
                    .map(|host| format!("{}@{}", host.name, host.address))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            format!(
                "would {}build, stage {} binaries + share/db{}{}, upload and restart {}",
                if args.no_build { "not " } else { "" },
                BINARIES.len(),
                if args.with_portals { " + portals" } else { "" },
                if args.with_uat { " + UAT" } else { "" },
                args.stack_unit
            ),
        ]);
    }

    let id = release_id(&repo);
    let (archive, strategy) = match args.strategy {
        DeployStrategy::LocalBuild => {
            if !args.no_build {
                let mut command = Command::new("cargo");
                command
                    .args(["build", "--release", "--workspace"])
                    .env("CARGO_PROFILE_RELEASE_DEBUG", "0")
                    .current_dir(repo.join("backend-rs"));
                if let Err(message) = run_local(&mut command, "cargo build --release --workspace") {
                    return Report::failure(message);
                }
            }
            if args.with_portals {
                for (_, directory, _) in PORTALS {
                    let mut command = Command::new("bun");
                    command
                        .arg("run")
                        .arg("build")
                        .current_dir(repo.join(directory));
                    if let Err(message) =
                        run_local(&mut command, &format!("bun build in {directory}"))
                    {
                        return Report::failure(message);
                    }
                }
            }
            if args.with_uat {
                let mut command = Command::new("bun");
                command
                    .arg("run")
                    .arg("build")
                    .current_dir(repo.join("uat-studio"));
                if let Err(message) = run_local(&mut command, "bun build in uat-studio") {
                    return Report::failure(message);
                }
            }
            let archive = match build_archive(&repo, args, &id) {
                Ok(archive) => archive,
                Err(message) => return Report::failure(message),
            };
            (archive, DeployStrategy::LocalBuild)
        }
        DeployStrategy::RemoteBuild => {
            if args.with_portals || args.with_uat {
                return Report::failure(
                    "--with-portals/--with-uat are only supported with --strategy local-build",
                );
            }
            match build_remote_source(&repo, "remote-build", &id) {
                Ok(archive) => (archive, DeployStrategy::RemoteBuild),
                Err(message) => return Report::failure(message),
            }
        }
        DeployStrategy::Archive => unreachable!("handled by run_deploy"),
    };

    if !execute {
        let size = std::fs::metadata(&archive)
            .map(|meta| meta.len())
            .unwrap_or(0);
        let mut lines = vec![
            format!(
                "prepared release {id} ({strategy:?}) at {} ({size} bytes)",
                archive.display()
            ),
            format!("{} host(s) would receive it", hosts.len()),
        ];
        for host in &hosts {
            lines.push(format!("  {}@{}", host.name, host.address));
        }
        lines.push(format!(
            "re-run with --execute to upload, install and restart {}",
            args.stack_unit
        ));
        return Report::ok(lines);
    }

    let mut failures = Vec::new();
    let mut lines = vec![format!(
        "deploying release {id} ({strategy:?}) to {} host(s)",
        hosts.len()
    )];
    for host in &hosts {
        match deploy_one(
            host,
            config.deployment.known_hosts_policy,
            &loaded.secrets,
            args,
            &archive,
            &id,
            strategy,
        ) {
            Ok(line) => lines.push(line),
            Err(report) => {
                failures.push(format!("{}: {}", host.name, report.stderr.join("; ")));
            }
        }
    }
    if !args.keep_archive {
        let _ = std::fs::remove_file(&archive);
    }
    if !failures.is_empty() {
        lines.extend(failures);
        let mut report = Report {
            exit: EXIT_FAILURE,
            stdout: lines,
            stderr: Vec::new(),
        };
        report.stderr.push("one or more hosts failed".to_owned());
        report
    } else {
        Report::ok(lines)
    }
}
