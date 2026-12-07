//! Local/remote Rust & SPA frontend cached builders with target architecture detection (Phase V3-5).

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use pg_deploy_config::BuildStrategyMode;
use pg_deploy_plan::telemetry::HostTelemetry;
use sha2::{Digest, Sha256};

/// Resolved build strategy after comparing control-host architecture vs target hosts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectiveBuildStrategy {
    Local,
    Remote,
    Skip,
}

/// Output paths produced or reused by [`run_build`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub struct BuildArtifacts {
    pub strategy: EffectiveBuildStrategy,
    pub target_triple: String,
    pub bin_dir: PathBuf,
    pub portals_built: Vec<String>,
    pub uat_built: bool,
    pub rust_rebuilt: bool,
}

/// Resolve the monorepo root (contains `backend-rs/Cargo.toml`).
pub fn find_repo_root(explicit: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(p) = explicit {
        if p.join("backend-rs/Cargo.toml").is_file() {
            return Ok(p.to_path_buf());
        }
        return Err(format!(
            "{} is not a payment-gateway monorepo root (missing backend-rs/Cargo.toml)",
            p.display()
        ));
    }
    let mut cur = std::env::current_dir().map_err(|e| format!("cwd: {e}"))?;
    loop {
        if cur.join("backend-rs/Cargo.toml").is_file() {
            return Ok(cur);
        }
        if !cur.pop() {
            break;
        }
    }
    Err(
        "cannot locate monorepo root containing backend-rs/Cargo.toml; pass --repo <PATH>"
            .to_owned(),
    )
}

/// Normalize Linux `uname -m` values onto canonical arch labels.
#[must_use]
pub fn canonical_arch(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" => "x86_64",
        "aarch64" | "arm64" => "aarch64",
        _ => "x86_64",
    }
}

/// Control-host CPU architecture.
#[must_use]
pub fn host_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x86_64"
    }
}

/// Choose `Local`, `Remote`, or `Skip` from operator preference and host telemetry.
#[must_use]
pub fn resolve_strategy(
    requested: BuildStrategyMode,
    telemetry: &[&HostTelemetry],
) -> EffectiveBuildStrategy {
    match requested {
        BuildStrategyMode::Local => EffectiveBuildStrategy::Local,
        BuildStrategyMode::Remote => EffectiveBuildStrategy::Remote,
        BuildStrategyMode::Skip => EffectiveBuildStrategy::Skip,
        BuildStrategyMode::Auto => {
            let local = host_arch();
            let mismatch = telemetry
                .iter()
                .filter(|t| !t.arch.is_empty())
                .any(|t| canonical_arch(&t.arch) != local);
            if mismatch {
                EffectiveBuildStrategy::Remote
            } else {
                EffectiveBuildStrategy::Local
            }
        }
    }
}

/// Available memory in KiB, from `/proc/meminfo` when present.
fn available_memory_kb() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    text.lines().find_map(|line| {
        line.strip_prefix("MemAvailable:")
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|value| value.parse().ok())
    })
}

/// All Rust packages shipped in a release (`pgctl` is control-plane only and never shipped).
const ALL_RELEASE_PACKAGES: &[&str] = &[
    "core-rs",
    "admin-edge",
    "merchant-edge",
    "checkout-edge",
    "fake-rails-rs",
    "backup-daemon-rs",
    "object-storage-daemon-rs",
    "wal-fetch",
];

/// Map `--only` tier filters onto the subset of Rust release packages to compile.
///
/// Returns an empty vector when `--only` only names non-Rust tiers (such as `portals`, `nginx`,
/// `firewall`, `observability`, `uat-studio`, `redis`, `pgbouncer`, `audit-log`, `clamav`, `minio`).
#[must_use]
pub fn packages_for_only(only: &[String]) -> Vec<&'static str> {
    if only.is_empty() {
        return ALL_RELEASE_PACKAGES.to_vec();
    }
    let mut selected: Vec<&'static str> = Vec::new();
    let mut push_pkg = |pkg: &'static str| {
        if !selected.contains(&pkg) {
            selected.push(pkg);
        }
    };
    for raw in only {
        match raw.trim().to_ascii_lowercase().as_str() {
            "core" | "core-sandbox" | "sandbox" | "migrate" => push_pkg("core-rs"),
            "admin" => push_pkg("admin-edge"),
            "merchant" => push_pkg("merchant-edge"),
            "checkout" => push_pkg("checkout-edge"),
            "edges" => {
                push_pkg("admin-edge");
                push_pkg("merchant-edge");
                push_pkg("checkout-edge");
            }
            "fake-rails" => push_pkg("fake-rails-rs"),
            "compute" => {
                push_pkg("core-rs");
                push_pkg("admin-edge");
                push_pkg("merchant-edge");
                push_pkg("checkout-edge");
                push_pkg("fake-rails-rs");
            }
            "backup" | "backup-daemon" => {
                push_pkg("backup-daemon-rs");
                push_pkg("wal-fetch");
            }
            "object-storage" => push_pkg("object-storage-daemon-rs"),
            "postgres" | "storage" => {
                push_pkg("core-rs");
                push_pkg("wal-fetch");
            }
            _ => {}
        }
    }
    ALL_RELEASE_PACKAGES
        .iter()
        .copied()
        .filter(|pkg| selected.contains(pkg))
        .collect()
}

/// Whether fast-build mode is active via `--fast-build` or `PGCTL_BUILD_FAST=1`.
fn is_fast_build(fast_flag: bool) -> bool {
    fast_flag
        || std::env::var("PGCTL_BUILD_FAST")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// Memory-safe Cargo settings for the current machine. The workspace release profile uses fat
/// LTO and one codegen unit, which can exhaust a small WSL/CI host; low-memory machines and
/// `--fast-build` / `PGCTL_BUILD_FAST=1` get thin LTO, 16 codegen units and `debug=0`.
/// Explicit operator settings always win.
fn adaptive_cargo_env(fast_build: bool) -> Vec<(&'static str, String)> {
    const GIB_KB: u64 = 1024 * 1024;
    let mem_kb = available_memory_kb().unwrap_or(4 * GIB_KB);
    let cpus = std::thread::available_parallelism().map_or(2, |value| value.get());
    let jobs = usize::try_from((mem_kb / (2 * GIB_KB)).max(1))
        .unwrap_or(1)
        .clamp(1, cpus.max(1));
    let mut env = Vec::new();
    if std::env::var_os("CARGO_BUILD_JOBS").is_none() {
        env.push(("CARGO_BUILD_JOBS", jobs.to_string()));
    }
    if fast_build || mem_kb < 12 * GIB_KB {
        if std::env::var_os("CARGO_PROFILE_RELEASE_LTO").is_none() {
            env.push(("CARGO_PROFILE_RELEASE_LTO", "thin".to_owned()));
        }
        if std::env::var_os("CARGO_PROFILE_RELEASE_CODEGEN_UNITS").is_none() {
            env.push(("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "16".to_owned()));
        }
        if std::env::var_os("CARGO_PROFILE_RELEASE_DEBUG").is_none() {
            env.push(("CARGO_PROFILE_RELEASE_DEBUG", "0".to_owned()));
        }
    }
    env
}

fn debug_is_zero(env_pairs: &[(&'static str, String)]) -> bool {
    env_pairs
        .iter()
        .any(|(k, v)| *k == "CARGO_PROFILE_RELEASE_DEBUG" && v == "0")
        || std::env::var("CARGO_PROFILE_RELEASE_DEBUG").as_deref() == Ok("0")
}

/// Build or reuse Rust release binaries locally, optionally stripping debug symbols.
pub fn build_rust_release(
    repo: &Path,
    bin_dir_override: Option<&Path>,
    skip_build: bool,
    strip: bool,
    only: &[String],
    fast_build: bool,
) -> Result<(PathBuf, bool), String> {
    let workspace = repo.join("backend-rs");
    let default_bin = workspace.join("target/release");
    let bin_dir = bin_dir_override
        .map(Path::to_path_buf)
        .unwrap_or(default_bin);

    let packages = packages_for_only(only);
    if packages.is_empty() {
        return Ok((bin_dir, false));
    }

    let all_present = packages.iter().all(|b| bin_dir.join(b).is_file());
    let fast = is_fast_build(fast_build);
    let cargo_env = adaptive_cargo_env(fast);
    let skip_strip = !strip || debug_is_zero(&cargo_env);
    let mut rebuilt = false;
    if !skip_build {
        let mut cargo = Command::new("cargo");
        cargo
            .current_dir(&workspace)
            .args(["build", "--release", "--bins", "--locked"]);
        for pkg in &packages {
            cargo.args(["--package", pkg]);
        }
        for (key, value) in &cargo_env {
            cargo.env(key, value);
        }
        let status = cargo
            .status()
            .map_err(|e| format!("failed to run cargo build --release: {e}"))?;
        if !status.success() {
            return Err(format!("cargo build --release exited with {status}"));
        }
        rebuilt = true;
    } else if !all_present {
        return Err(format!(
            "--no-build / BUILD_STRATEGY=skip passed, but compiled release binaries are missing under {}",
            bin_dir.display()
        ));
    }

    if !skip_strip && !skip_build {
        let strip_bin = if which_ok("strip") {
            Some("strip")
        } else {
            None
        };
        if let Some(strip_cmd) = strip_bin {
            let pid = std::process::id();
            for bin in &packages {
                let p = bin_dir.join(bin);
                if p.is_file() {
                    // Strip into a sibling temp file and rename atomically so stripping a
                    // currently running executable (e.g. `pgctl` itself) never hits ETXTBSY.
                    let tmp = bin_dir.join(format!(".{bin}.strip.{pid}"));
                    let status = Command::new(strip_cmd)
                        .arg("--strip-unneeded")
                        .arg("-o")
                        .arg(&tmp)
                        .arg(&p)
                        .status();
                    match status {
                        Ok(s) if s.success() => {
                            if std::fs::rename(&tmp, &p).is_err() {
                                let _ = std::fs::remove_file(&tmp);
                            }
                        }
                        _ => {
                            let _ = std::fs::remove_file(&tmp);
                        }
                    }
                }
            }
        }
    }

    Ok((bin_dir, rebuilt))
}

/// Hash a frontend directory (`src/`, `index.html`, `package.json`) + `packages/ui/src` for
/// deterministic Vite build caching.
pub fn frontend_source_hash(repo: &Path, app_dir: &str) -> Result<String, String> {
    let mut hasher = Sha256::new();
    let app = repo.join(app_dir);
    let mut paths = Vec::new();
    for root in [app.join("src"), repo.join("packages/ui/src")] {
        if root.is_dir() {
            for entry in walkdir::WalkDir::new(&root)
                .sort_by_file_name()
                .into_iter()
                .filter_map(Result::ok)
            {
                if entry.file_type().is_file() {
                    paths.push(entry.path().to_path_buf());
                }
            }
        }
    }
    for extra in [
        app.join("package.json"),
        app.join("index.html"),
        app.join("vite.config.ts"),
        repo.join("bun.lock"),
    ] {
        if extra.is_file() {
            paths.push(extra);
        }
    }
    paths.sort();
    for p in paths {
        if let Ok(rel) = p.strip_prefix(repo) {
            hasher.update(rel.to_string_lossy().as_bytes());
        }
        let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        hasher.update(bytes);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Build the requested SPA portals (`admin-front`, `merchant-front`, `checkout-front`,
/// `fake-rails-front`) and optional `uat-studio`, skipping any portal whose source hash matches the
/// cached `.sha256` marker and whose `dist/` already exists unless `force_rebuild` is set.
pub fn build_frontends(
    repo: &Path,
    cache_dir: &Path,
    portals: &[&str],
    with_uat: bool,
    force_rebuild: bool,
    skip_build: bool,
) -> Result<(Vec<String>, bool), String> {
    let mut built_portals = Vec::new();
    let mut uat_built = false;

    if skip_build {
        return Ok((built_portals, false));
    }
    if portals.is_empty() && !with_uat {
        return Ok((built_portals, false));
    }

    std::fs::create_dir_all(cache_dir)
        .map_err(|e| format!("cannot create build cache {}: {e}", cache_dir.display()))?;

    let mut targets: Vec<&str> = portals.to_vec();
    if with_uat {
        targets.push("uat-studio");
    }

    for dir_name in targets {
        let app_dir = repo.join(dir_name);
        if !app_dir.join("package.json").is_file() {
            continue;
        }
        let dist_dir = app_dir.join("dist");
        let digest = frontend_source_hash(repo, dir_name)?;
        let marker = cache_dir.join(format!("{dir_name}.sha256"));
        if !force_rebuild && dist_dir.is_dir() {
            if let Ok(prev) = std::fs::read_to_string(&marker) {
                if prev.trim() == digest {
                    if dir_name == "uat-studio" {
                        uat_built = true;
                    } else {
                        built_portals.push(dir_name.to_owned());
                    }
                    continue;
                }
            }
        }
        let status = Command::new("bun")
            .current_dir(&app_dir)
            .args(["run", "build"])
            .status()
            .map_err(|e| format!("failed to run `bun run build` in {dir_name}: {e}"))?;
        if !status.success() {
            return Err(format!(
                "`bun run build` failed in {dir_name} with {status}"
            ));
        }
        let _ = crate::util::write_atomic(&marker, digest.as_bytes(), 0o600);
        if dir_name == "uat-studio" {
            uat_built = true;
        } else {
            built_portals.push(dir_name.to_owned());
        }
    }

    Ok((built_portals, uat_built))
}

/// Package a built portal `dist/` directory plus its generated `runtime-config.js` into a
/// compressed `.tar.zst` archive ready for streaming upload.
pub fn package_portal_dist_tarball(
    repo: &Path,
    portal_dir: &str,
    runtime_config_js: Option<&Path>,
    out_archive: &Path,
) -> Result<bool, String> {
    let dist_dir = repo.join(portal_dir).join("dist");
    if !dist_dir.is_dir() {
        return Ok(false);
    }
    if let Some(rt) = runtime_config_js.filter(|p| p.is_file()) {
        let _ = std::fs::copy(rt, dist_dir.join("runtime-config.js"));
    }
    if let Some(parent) = out_archive.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let status = Command::new("tar")
        .arg("--zstd")
        .arg("-cf")
        .arg(out_archive)
        .arg("-C")
        .arg(&dist_dir)
        .arg(".")
        .status()
        .map_err(|e| format!("failed to package {portal_dir}: {e}"))?;
    if !status.success() {
        return Err(format!("`tar` failed packaging {portal_dir}: {status}"));
    }
    Ok(true)
}

fn which_ok(bin: &str) -> bool {
    Command::new("which")
        .arg(bin)
        .output()
        .is_ok_and(|o| o.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strategy_falls_back_to_remote_on_arch_mismatch() {
        let same = HostTelemetry {
            arch: host_arch().to_owned(),
            ..HostTelemetry::default()
        };
        assert_eq!(
            resolve_strategy(BuildStrategyMode::Auto, &[&same]),
            EffectiveBuildStrategy::Local
        );

        let other_arch = if host_arch() == "x86_64" {
            "aarch64"
        } else {
            "x86_64"
        };
        let other = HostTelemetry {
            arch: other_arch.to_owned(),
            ..HostTelemetry::default()
        };
        assert_eq!(
            resolve_strategy(BuildStrategyMode::Auto, &[&other]),
            EffectiveBuildStrategy::Remote
        );
        assert_eq!(
            resolve_strategy(BuildStrategyMode::Skip, &[&other]),
            EffectiveBuildStrategy::Skip
        );
    }

    #[test]
    fn packages_for_only_excludes_pgctl_and_scopes_tiers() {
        let all = packages_for_only(&[]);
        assert!(!all.contains(&"pgctl"));
        assert_eq!(all.len(), crate::release::build::RELEASE_BINARIES.len());

        assert_eq!(packages_for_only(&["core".to_owned()]), vec!["core-rs"]);
        assert_eq!(
            packages_for_only(&["edges".to_owned()]),
            vec!["admin-edge", "merchant-edge", "checkout-edge"]
        );
        assert_eq!(
            packages_for_only(&["backup".to_owned()]),
            vec!["backup-daemon-rs", "wal-fetch"]
        );
        assert!(packages_for_only(&["portals".to_owned()]).is_empty());
        assert!(packages_for_only(&["nginx".to_owned(), "uat-studio".to_owned()]).is_empty());
    }

    #[test]
    fn fast_build_sets_thin_lto_and_skips_strip() {
        let env = adaptive_cargo_env(true);
        assert!(env.contains(&("CARGO_PROFILE_RELEASE_LTO", "thin".to_owned())));
        assert!(env.contains(&("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "16".to_owned())));
        assert!(env.contains(&("CARGO_PROFILE_RELEASE_DEBUG", "0".to_owned())));
        assert!(debug_is_zero(&env));
    }
}
