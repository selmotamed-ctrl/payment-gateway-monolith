//! Local/remote Rust & SPA frontend cached builders with target architecture detection (Phase V3-5).
//!
//! Two Rust build profiles are supported besides the production release:
//!
//! - [`RustBuildProfile::FastRelease`] is the legacy `--fast-build` (`--release` with thin LTO,
//!   16 codegen units, no debuginfo). Existing CI/operator scripts keep working unchanged.
//! - [`RustBuildProfile::FastDeploy`] is `pgctl up --fast`: `[profile.fast-deploy]` under
//!   `target/fast-deploy/` (opt-level 0, no LTO, incremental), isolated from `target/release/`.
//!
//! Portal builds are cached by mode (`<dir>.fast.sha256` vs `<dir>.release.sha256`) so an
//! unminified `build:fast` bundle can never satisfy a regular minified release build.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use pg_deploy_config::BuildStrategyMode;
use pg_deploy_plan::telemetry::HostTelemetry;
use sha2::{Digest, Sha256};

use crate::ssh::transport::shell_quote;

/// Resolved build strategy after comparing control-host architecture vs target hosts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectiveBuildStrategy {
    Local,
    Remote,
    Skip,
}

/// Rust build profile selected by `pgctl up` / `--fast-build`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RustBuildProfile {
    /// Production release (`--release`, fat LTO, cgu=1, stripped).
    Release,
    /// Legacy `--fast-build` (`--release` with thin LTO, cgu=16, debug=0).
    FastRelease,
    /// Development fast deploy (`--profile fast-deploy`, opt-level=0, debug=0, lto=false,
    /// incremental=true).
    FastDeploy,
}

impl RustBuildProfile {
    /// Legacy `--fast-build` / `PGCTL_BUILD_FAST=1` keeps its thin-LTO release semantics.
    #[must_use]
    pub fn from_fast_build(fast_build: bool) -> Self {
        if fast_build {
            Self::FastRelease
        } else {
            Self::Release
        }
    }

    /// Target directory below `backend-rs/`.
    #[must_use]
    pub fn target_subdir(self) -> &'static str {
        match self {
            Self::Release | Self::FastRelease => "release",
            Self::FastDeploy => "fast-deploy",
        }
    }

    /// Profile flag appended to `cargo build`.
    #[must_use]
    pub fn cargo_profile_args(self) -> &'static [&'static str] {
        match self {
            Self::Release | Self::FastRelease => &["--release"],
            Self::FastDeploy => &["--profile", "fast-deploy"],
        }
    }

    /// The deploy strips release binaries; fast-deploy keeps them unstripped.
    #[must_use]
    pub fn strip_binaries(self) -> bool {
        !matches!(self, Self::FastDeploy)
    }

    #[must_use]
    pub fn is_fast_deploy(self) -> bool {
        matches!(self, Self::FastDeploy)
    }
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
/// A raw value that exactly names a release package (for example `core-rs`, used by `--fast`
/// auto-scoping) selects that package directly.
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
        let value = raw.trim().to_ascii_lowercase();
        if let Some(pkg) = ALL_RELEASE_PACKAGES
            .iter()
            .find(|pkg| pkg.eq_ignore_ascii_case(&value))
        {
            push_pkg(pkg);
            continue;
        }
        match value.as_str() {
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

/// Narrow the release package list to explicit binary/package names (used by `--fast` scope).
#[must_use]
pub fn packages_for_names(names: &[String]) -> Vec<&'static str> {
    ALL_RELEASE_PACKAGES
        .iter()
        .copied()
        .filter(|pkg| names.iter().any(|name| name.eq_ignore_ascii_case(pkg)))
        .collect()
}

/// Whether legacy fast-build mode is active via `--fast-build` or `PGCTL_BUILD_FAST=1`.
fn is_fast_build(fast_flag: bool) -> bool {
    fast_flag
        || std::env::var("PGCTL_BUILD_FAST")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// Resolve the effective Rust profile: `--fast` gives [`RustBuildProfile::FastDeploy`], otherwise
/// `--fast-build` / `PGCTL_BUILD_FAST=1` keeps the legacy thin-LTO release profile.
#[must_use]
pub fn resolve_rust_profile(fast_deploy: bool, fast_build_flag: bool) -> RustBuildProfile {
    if fast_deploy {
        RustBuildProfile::FastDeploy
    } else {
        RustBuildProfile::from_fast_build(is_fast_build(fast_build_flag))
    }
}

/// `RUSTC_WRAPPER=sccache` silently disables caching for `-C incremental` invocations, so the
/// fast-deploy profile switches incremental off when (and only when) sccache wraps rustc.
fn cargo_incremental_for_wrapper(
    profile: RustBuildProfile,
    wrapper: Option<&str>,
) -> Option<&'static str> {
    if !profile.is_fast_deploy() {
        return None;
    }
    if wrapper.is_some_and(|value| value.to_ascii_lowercase().contains("sccache")) {
        Some("0")
    } else {
        Some("1")
    }
}

fn cargo_incremental_for(profile: RustBuildProfile) -> Option<&'static str> {
    cargo_incremental_for_wrapper(profile, std::env::var("RUSTC_WRAPPER").ok().as_deref())
}

/// Optional linker acceleration for the fast profile.
///
/// `PGCTL_FAST_LINKER=auto` picks `wild` then `mold` when present on `PATH`; an explicit value
/// (`lld`, `wild`, `mold`, or any linker name accepted by the C compiler) is used verbatim.
/// Unset/`none` keeps Rust's default `rust-lld`; nothing is ever injected for release builds.
fn fast_linker_choice() -> Option<String> {
    let configured = std::env::var("PGCTL_FAST_LINKER").ok()?;
    match configured.trim().to_ascii_lowercase().as_str() {
        "" | "none" | "off" => None,
        "auto" => {
            if which_ok("wild") {
                Some("wild".to_owned())
            } else if which_ok("mold") && which_ok("clang") {
                Some("mold".to_owned())
            } else {
                None
            }
        }
        other => Some(other.to_owned()),
    }
}

fn rustflags_with_fast_linker(profile: RustBuildProfile) -> Option<String> {
    if !profile.is_fast_deploy() {
        return None;
    }
    let linker = fast_linker_choice()?;
    let mut flags = std::env::var("RUSTFLAGS").unwrap_or_default();
    if !flags.trim().is_empty() {
        flags.push(' ');
    }
    flags.push_str("-C link-arg=-fuse-ld=");
    flags.push_str(&linker);
    Some(flags)
}

/// Memory-safe Cargo settings for the current machine.
///
/// Release builds keep the existing 2 GiB-per-job budget and low-memory thin-LTO degradation.
/// `FastDeploy` uses the named profile (no LTO) at ~1 GiB per job, doubling safe parallelism on
/// 4-8 GiB laptops, and never overrides `CARGO_PROFILE_RELEASE_*` (Cargo ignores those for a
/// named profile anyway). Explicit operator settings always win.
fn adaptive_cargo_env(profile: RustBuildProfile) -> Vec<(&'static str, String)> {
    const GIB_KB: u64 = 1024 * 1024;
    const HALF_GIB_KB: u64 = 1536 * 1024;
    let mem_kb = available_memory_kb().unwrap_or(4 * GIB_KB);
    let cpus = std::thread::available_parallelism().map_or(2, |value| value.get());
    let degrade_lto = !profile.is_fast_deploy()
        && (profile == RustBuildProfile::FastRelease || mem_kb < 16 * GIB_KB);
    let per_job_kb = if profile.is_fast_deploy() {
        GIB_KB
    } else if mem_kb < 4 * GIB_KB {
        2 * GIB_KB
    } else if degrade_lto {
        HALF_GIB_KB
    } else {
        2 * GIB_KB
    };
    let jobs = usize::try_from((mem_kb / per_job_kb).max(1))
        .unwrap_or(1)
        .clamp(1, cpus.max(1));
    let mut env = Vec::new();
    if std::env::var_os("CARGO_BUILD_JOBS").is_none() {
        env.push(("CARGO_BUILD_JOBS", jobs.to_string()));
    }
    if profile.is_fast_deploy() {
        if let Some(value) = cargo_incremental_for(profile) {
            if std::env::var_os("CARGO_INCREMENTAL").is_none() {
                env.push(("CARGO_INCREMENTAL", value.to_owned()));
            }
        }
    } else if degrade_lto {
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

/// Default output directory for a profile below `backend-rs/`.
#[must_use]
pub fn default_bin_dir(workspace: &Path, profile: RustBuildProfile) -> PathBuf {
    workspace.join("target").join(profile.target_subdir())
}

/// Cargo argument vector for a profile/package selection (pure, unit-tested).
#[must_use]
pub fn cargo_build_args(profile: RustBuildProfile, packages: &[&str]) -> Vec<String> {
    let mut args = vec!["build".to_owned()];
    args.extend(profile.cargo_profile_args().iter().map(|a| (*a).to_owned()));
    args.push("--bins".to_owned());
    args.push("--locked".to_owned());
    for pkg in packages {
        args.push("--package".to_owned());
        args.push((*pkg).to_owned());
    }
    args
}

/// Build or reuse Rust binaries locally.
///
/// `profile` selects production release, legacy fast release, or fast-deploy. `packages_override`
/// narrows the compiled packages (used by `--fast` auto-scoping); `None` derives them from
/// `--only`.
pub fn build_rust_release(
    repo: &Path,
    bin_dir_override: Option<&Path>,
    skip_build: bool,
    strip: bool,
    only: &[String],
    profile: RustBuildProfile,
    packages_override: Option<&[String]>,
) -> Result<(PathBuf, bool), String> {
    let workspace = repo.join("backend-rs");
    let default_bin = default_bin_dir(&workspace, profile);
    let bin_dir = bin_dir_override
        .map(Path::to_path_buf)
        .unwrap_or(default_bin);

    let packages = match packages_override {
        Some(names) => packages_for_names(names),
        None => packages_for_only(only),
    };
    if packages.is_empty() {
        return Ok((bin_dir, false));
    }

    let all_present = packages.iter().all(|b| bin_dir.join(b).is_file());
    let cargo_env = adaptive_cargo_env(profile);
    let skip_strip = !strip || !profile.strip_binaries() || debug_is_zero(&cargo_env);
    let mut rebuilt = false;
    if !skip_build {
        let mut cargo = Command::new("cargo");
        cargo
            .current_dir(&workspace)
            .args(cargo_build_args(profile, &packages));
        for (key, value) in &cargo_env {
            cargo.env(key, value);
        }
        if let Some(flags) = rustflags_with_fast_linker(profile) {
            cargo.env("RUSTFLAGS", flags);
        }
        let status = cargo
            .status()
            .map_err(|e| format!("failed to run cargo build: {e}"))?;
        if !status.success() {
            return Err(format!("cargo build exited with {status}"));
        }
        rebuilt = true;
    } else if !all_present {
        return Err(format!(
            "--no-build / BUILD_STRATEGY=skip passed, but compiled binaries are missing under {}",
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

/// Cache marker path for a portal build mode. A fast marker never satisfies a release build.
#[must_use]
pub fn frontend_cache_marker(cache_dir: &Path, dir_name: &str, fast: bool) -> PathBuf {
    cache_dir.join(format!(
        "{dir_name}.{}.sha256",
        if fast { "fast" } else { "release" }
    ))
}

/// Bounded portal build parallelism (`PGCTL_PORTAL_BUILD_PARALLEL`, else memory-derived).
#[must_use]
pub fn portal_build_parallel(target_count: usize) -> usize {
    let configured = std::env::var("PGCTL_PORTAL_BUILD_PARALLEL")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|value| *value > 0);
    portal_build_parallel_for(target_count, configured, available_memory_kb())
}

fn portal_build_parallel_for(
    target_count: usize,
    configured: Option<usize>,
    mem_kb: Option<u64>,
) -> usize {
    let configured = configured.unwrap_or_else(|| {
        let mem_kb = mem_kb.unwrap_or(4 * 1024 * 1024);
        usize::try_from((mem_kb / (3 * 1024 * 1024)).max(1)).unwrap_or(1)
    });
    configured.clamp(1, target_count.max(1)).min(6)
}

/// Build the requested SPA portals (`admin-front`, `merchant-front`, `checkout-front`,
/// `fake-rails-front`) and optional `uat-studio`, skipping any target whose mode-specific source
/// hash matches its cached marker and whose `dist/` already exists unless `force_rebuild` is set.
///
/// `fast` runs `bun run build:fast` (no `vue-tsc`, unminified Vite) for the portals and caches
/// under `<dir>.fast.sha256`. Portals are built in parallel using
/// [`portal_build_parallel`]; a failure in one target does not leave the others half-built
/// silently — the first error is returned after the scope joins.
pub fn build_frontends(
    repo: &Path,
    cache_dir: &Path,
    portals: &[&str],
    with_uat: bool,
    force_rebuild: bool,
    skip_build: bool,
    fast: bool,
) -> Result<(Vec<String>, bool), String> {
    if skip_build {
        return Ok((Vec::new(), false));
    }
    let mut targets: Vec<&str> = portals.to_vec();
    if with_uat {
        targets.push("uat-studio");
    }
    if targets.is_empty() {
        return Ok((Vec::new(), false));
    }

    std::fs::create_dir_all(cache_dir)
        .map_err(|e| format!("cannot create build cache {}: {e}", cache_dir.display()))?;

    let workers = portal_build_parallel(targets.len());
    let next = AtomicUsize::new(0);
    type PortalOutcome = Result<(String, bool), String>;
    let outcomes: Mutex<Vec<Option<PortalOutcome>>> =
        Mutex::new((0..targets.len()).map(|_| None).collect());

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::SeqCst);
                if index >= targets.len() {
                    break;
                }
                let dir_name = targets[index];
                let outcome = build_one_frontend(repo, cache_dir, dir_name, force_rebuild, fast);
                if let Ok(mut guard) = outcomes.lock() {
                    guard[index] = Some(outcome);
                }
            });
        }
    });

    let mut built_portals = Vec::new();
    let mut uat_built = false;
    let mut outcomes = outcomes
        .into_inner()
        .map_err(|_| "portal build results were poisoned".to_owned())?;
    for outcome in outcomes.drain(..) {
        match outcome {
            Some(Ok((dir_name, is_uat))) => {
                if is_uat {
                    uat_built = true;
                } else {
                    built_portals.push(dir_name);
                }
            }
            Some(Err(error)) => return Err(error),
            None => return Err("a portal build worker did not report a result".to_owned()),
        }
    }
    // Preserve the caller's portal order regardless of worker completion order.
    built_portals.sort_by_key(|dir| {
        portals
            .iter()
            .position(|candidate| candidate == dir)
            .unwrap_or(usize::MAX)
    });

    Ok((built_portals, uat_built))
}

fn build_one_frontend(
    repo: &Path,
    cache_dir: &Path,
    dir_name: &str,
    force_rebuild: bool,
    fast: bool,
) -> Result<(String, bool), String> {
    let is_uat = dir_name == "uat-studio";
    let app_dir = repo.join(dir_name);
    if !app_dir.join("package.json").is_file() {
        return Ok((dir_name.to_owned(), is_uat));
    }
    let dist_dir = app_dir.join("dist");
    let digest = frontend_source_hash(repo, dir_name)?;
    let marker = frontend_cache_marker(cache_dir, dir_name, fast);
    if !force_rebuild && dist_dir.is_dir() {
        if let Ok(prev) = std::fs::read_to_string(&marker) {
            if prev.trim() == digest {
                return Ok((dir_name.to_owned(), is_uat));
            }
        }
    }
    let script = if fast && !is_uat {
        "build:fast"
    } else {
        "build"
    };
    // Vite empties `dist/` at the start of a build. Invalidate both mode markers first so a
    // failed/partial build can never be adopted by a later deploy of either mode.
    let _ = std::fs::remove_file(frontend_cache_marker(cache_dir, dir_name, !fast));
    let _ = std::fs::remove_file(&marker);
    let status = Command::new("bun")
        .current_dir(&app_dir)
        .args(["run", script])
        .status()
        .map_err(|e| format!("failed to run `bun run {script}` in {dir_name}: {e}"))?;
    if !status.success() {
        return Err(format!(
            "`bun run {script}` failed in {dir_name} with {status}"
        ));
    }
    // `dist/` now holds this mode's bundle. The other mode's marker was already removed, so a
    // later regular deploy can never adopt an unminified fast bundle (or vice versa) by hash.
    let _ = crate::util::write_atomic(&marker, digest.as_bytes(), 0o600);
    Ok((dir_name.to_owned(), is_uat))
}

/// Package a built portal `dist/` directory plus its generated `runtime-config.js` into a
/// compressed `.tar.zst` archive ready for streaming upload.
///
/// `fast` uses single-threaded `zstd -1 -T0` instead of the regular `tar --zstd` default. The
/// `runtime-config.js` is copied into `dist/` first. `.source.sha256` is excluded so the archive
/// hash is stable; the deploy writes that marker on the remote side after unpacking.
pub fn package_portal_dist_tarball(
    repo: &Path,
    portal_dir: &str,
    runtime_config_js: Option<&Path>,
    out_archive: &Path,
    fast: bool,
) -> Result<bool, String> {
    let dist_dir = repo.join(portal_dir).join("dist");
    if !dist_dir.is_dir() {
        return Ok(false);
    }
    if let Some(rt) = runtime_config_js.filter(|p| p.is_file()) {
        let _ = std::fs::copy(rt, dist_dir.join("runtime-config.js"));
    }
    let _ = std::fs::remove_file(dist_dir.join(".source.sha256"));
    if let Some(parent) = out_archive.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let status = if fast && which_ok("zstd") {
        let script = format!(
            "set -o pipefail; tar -C {dist} -cf - --exclude=./.source.sha256 . | zstd -1 -T0 -q -f -o {out}",
            dist = shell_quote(&dist_dir.to_string_lossy()),
            out = shell_quote(&out_archive.to_string_lossy()),
        );
        Command::new("bash")
            .arg("-c")
            .arg(script)
            .status()
    } else {
        Command::new("tar")
            .arg("--zstd")
            .arg("-cf")
            .arg(out_archive)
            .arg("-C")
            .arg(&dist_dir)
            .arg("--exclude=./.source.sha256")
            .arg(".")
            .status()
    }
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
    fn packages_for_only_accepts_explicit_release_package_names() {
        assert_eq!(
            packages_for_only(&["core-rs".to_owned(), "admin-edge".to_owned()]),
            vec!["core-rs", "admin-edge"]
        );
        assert_eq!(
            packages_for_names(&["core-rs".to_owned(), "not-a-package".to_owned()]),
            vec!["core-rs"]
        );
    }

    #[test]
    fn fast_build_sets_thin_lto_and_skips_strip() {
        let env = adaptive_cargo_env(RustBuildProfile::FastRelease);
        // A low-memory host always degrades; a large host only when PGCTL_BUILD_FAST is set.
        if env
            .iter()
            .any(|(key, _)| *key == "CARGO_PROFILE_RELEASE_LTO")
        {
            assert!(env.contains(&("CARGO_PROFILE_RELEASE_LTO", "thin".to_owned())));
            assert!(env.contains(&("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "16".to_owned())));
            assert!(env.contains(&("CARGO_PROFILE_RELEASE_DEBUG", "0".to_owned())));
            assert!(debug_is_zero(&env));
        }
    }

    #[test]
    fn fast_deploy_profile_targets_isolated_directory_and_skips_strip() {
        let workspace = Path::new("/repo/backend-rs");
        assert_eq!(
            default_bin_dir(workspace, RustBuildProfile::FastDeploy),
            PathBuf::from("/repo/backend-rs/target/fast-deploy")
        );
        assert_eq!(
            default_bin_dir(workspace, RustBuildProfile::Release),
            PathBuf::from("/repo/backend-rs/target/release")
        );
        assert!(!RustBuildProfile::FastDeploy.strip_binaries());
        assert!(RustBuildProfile::Release.strip_binaries());
        let args = cargo_build_args(RustBuildProfile::FastDeploy, &["core-rs"]);
        assert!(args.windows(2).any(|p| p == ["--profile", "fast-deploy"]));
        assert!(!args.iter().any(|a| a == "--release"));
        assert!(args.contains(&"--package".to_owned()));
    }

    #[test]
    fn fast_deploy_incremental_switches_off_only_for_sccache() {
        assert_eq!(
            cargo_incremental_for_wrapper(RustBuildProfile::FastDeploy, None),
            Some("1")
        );
        assert_eq!(
            cargo_incremental_for_wrapper(RustBuildProfile::FastDeploy, Some("sccache")),
            Some("0")
        );
        assert_eq!(
            cargo_incremental_for_wrapper(RustBuildProfile::FastDeploy, Some("/usr/bin/sccache")),
            Some("0")
        );
        assert_eq!(
            cargo_incremental_for_wrapper(RustBuildProfile::Release, None),
            None
        );
    }

    #[test]
    fn resolve_rust_profile_prefers_fast_deploy() {
        assert_eq!(
            resolve_rust_profile(true, false),
            RustBuildProfile::FastDeploy
        );
        assert_eq!(
            resolve_rust_profile(true, true),
            RustBuildProfile::FastDeploy
        );
        assert!(RustBuildProfile::FastDeploy.is_fast_deploy());
    }

    #[test]
    fn portal_cache_markers_are_mode_isolated() {
        let dir = Path::new("/cache");
        let fast = frontend_cache_marker(dir, "admin-front", true);
        let release = frontend_cache_marker(dir, "admin-front", false);
        assert_ne!(fast, release);
        assert!(fast.to_string_lossy().contains("admin-front.fast.sha256"));
        assert!(release
            .to_string_lossy()
            .contains("admin-front.release.sha256"));
    }

    #[test]
    fn portal_build_parallel_is_bounded() {
        assert_eq!(portal_build_parallel_for(4, Some(2), None), 2);
        assert_eq!(portal_build_parallel_for(1, Some(2), None), 1);
        assert_eq!(portal_build_parallel_for(4, Some(99), None), 4);
        assert_eq!(
            portal_build_parallel_for(8, None, Some(24 * 1024 * 1024)),
            6
        );
        assert_eq!(portal_build_parallel_for(0, None, None), 1);
    }
}
