//! Changed-target auto-scoping for `pgctl up --fast` (Phase 4 / fast scope).
//!
//! A fast deploy should compile and restart only what the working tree actually changed. This
//! module maps dirty paths (committed since the last fast deploy plus uncommitted working-tree
//! changes) onto release binaries, portals, migration assets and infrastructure configuration.
//!
//! Safety rules:
//!
//! - an unreadable/unknown Rust crate change falls back to **every** release binary;
//! - `backend-rs/Cargo.toml`, `Cargo.lock` or `rust-toolchain.toml` rebuild everything;
//! - `packages/ui/**` rebuilds every enabled portal;
//! - `backend-rs/db/**` marks migrations dirty and includes `core-rs`;
//! - an absent baseline (first fast deploy after a regular deploy) selects every enabled role.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::release::build::RELEASE_BINARIES;
use crate::util;

/// Fast-deploy state schema.
pub const FAST_STATE_SCHEMA: u32 = 1;

/// Result of mapping the working tree onto fast-deploy targets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FastScope {
    /// Release binaries to compile/upload (`core-rs`, `admin-edge`, ...).
    pub rust_packages: Vec<String>,
    /// Portal directories to rebuild (`admin-front`, ...).
    pub portals: Vec<String>,
    /// Rebuild/deploy `uat-studio`.
    pub uat: bool,
    /// Database migration assets changed (`backend-rs/db/**`).
    pub migrations_dirty: bool,
    /// Deployment configuration changed (`deploy/**`, `pgctl.toml`).
    pub infra_config_dirty: bool,
    /// Files that produced the selection (bounded for logging).
    pub reasons: Vec<String>,
    /// Commit recorded by the previous fast deploy (used to diff).
    pub previous_commit: Option<String>,
    /// True when no previous fast-deploy state existed (all enabled roles selected).
    pub first_run: bool,
}

impl FastScope {
    /// Sandbox shares the `core-rs` binary; a core change must restart both units.
    #[must_use]
    pub fn restarts_sandbox(&self, sandbox_enabled: bool) -> bool {
        sandbox_enabled
            && self
                .rust_packages
                .iter()
                .any(|package| package == "core-rs")
    }

    /// True when nothing deployable changed (only docs/tests/tools).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rust_packages.is_empty()
            && self.portals.is_empty()
            && !self.uat
            && !self.migrations_dirty
            && !self.infra_config_dirty
    }

    /// Single concise summary line printed at Stage 4.
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "[4/16] fast auto-scope: rust=[{}] portals=[{}] migrations={} infra={}",
            self.rust_packages.join(","),
            self.portals.join(","),
            if self.migrations_dirty {
                "changed"
            } else {
                "unchanged"
            },
            if self.infra_config_dirty {
                "changed"
            } else {
                "unchanged"
            }
        )
    }
}

/// Persisted baseline so the next fast deploy can diff `last_sha..HEAD`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FastDeployState {
    /// Schema.
    pub schema: u32,
    /// Deployment name.
    pub deploy_name: String,
    /// Git commit deployed by this fast run.
    pub commit: String,
    /// When it ran (Unix seconds).
    pub recorded_at_unix: u64,
    /// Binaries that were uploaded.
    #[serde(default)]
    pub changed_bins: Vec<String>,
    /// Portals that were uploaded.
    #[serde(default)]
    pub changed_portals: Vec<String>,
    /// Migration assets were uploaded.
    #[serde(default)]
    pub migrations_dirty: bool,
    /// Per-host baseline commit (`host -> commit`), so a `--nodes` subset never advances another
    /// host's diff baseline silently.
    #[serde(default)]
    pub hosts: BTreeMap<String, String>,
}

/// `fast-deploy-state.json` path under the deployment state root.
#[must_use]
pub fn state_path(state_root: &Path) -> PathBuf {
    state_root.join("fast-deploy-state.json")
}

/// Load the previous fast-deploy baseline; a corrupt or older schema is ignored (first run).
#[must_use]
pub fn load_state(path: &Path) -> Option<FastDeployState> {
    let text = std::fs::read_to_string(path).ok()?;
    let state: FastDeployState = serde_json::from_str(&text).ok()?;
    (state.schema == FAST_STATE_SCHEMA).then_some(state)
}

/// Save the fast-deploy baseline atomically (0600).
pub fn save_state(path: &Path, state: &FastDeployState) -> Result<(), String> {
    let text = util::json_pretty(state).map_err(|error| error.to_string())?;
    util::write_atomic(path, text.as_bytes(), 0o600)
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Reverse workspace dependency index, built from `cargo metadata` (or explicit test pairs).
#[derive(Debug, Clone, Default)]
pub struct CrateImpact {
    /// workspace crate name -> workspace crates that depend on it (direct edges).
    dependents: BTreeMap<String, BTreeSet<String>>,
    /// workspace package name -> shipped binary names.
    package_bins: BTreeMap<String, BTreeSet<String>>,
    /// Every workspace package name (lets an unknown path fall back safely).
    known: BTreeSet<String>,
}

impl CrateImpact {
    /// Explicit mapping used by deterministic tests (`crate -> release binaries`).
    #[cfg(test)]
    #[must_use]
    pub fn from_pairs(pairs: &[(&str, &[&str])]) -> Self {
        let mut impact = Self::default();
        for (crate_name, bins) in pairs {
            impact.known.insert((*crate_name).to_owned());
            let entry = impact
                .package_bins
                .entry((*crate_name).to_owned())
                .or_default();
            for bin in *bins {
                entry.insert((*bin).to_owned());
            }
        }
        impact
    }

    /// Build the reverse dependency index from `cargo metadata --no-deps`.
    #[must_use]
    pub fn from_cargo_metadata(repo: &Path) -> Option<Self> {
        let manifest = repo.join("backend-rs/Cargo.toml");
        if !manifest.is_file() {
            return None;
        }
        let output = Command::new("cargo")
            .args([
                "metadata",
                "--no-deps",
                "--format-version",
                "1",
                "--manifest-path",
            ])
            .arg(&manifest)
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
        let packages = value.get("packages")?.as_array()?;
        let mut impact = Self::default();
        for package in packages {
            let Some(name) = package.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            impact.known.insert(name.to_owned());
            if let Some(targets) = package.get("targets").and_then(|v| v.as_array()) {
                for target in targets {
                    let is_bin = target
                        .get("kind")
                        .and_then(|v| v.as_array())
                        .is_some_and(|kinds| kinds.iter().any(|kind| kind.as_str() == Some("bin")));
                    if !is_bin {
                        continue;
                    }
                    let Some(bin) = target.get("name").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    if RELEASE_BINARIES.contains(&bin) {
                        impact
                            .package_bins
                            .entry(name.to_owned())
                            .or_default()
                            .insert(bin.to_owned());
                    }
                }
            }
        }
        for package in packages {
            let Some(name) = package.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            if let Some(dependencies) = package.get("dependencies").and_then(|v| v.as_array()) {
                for dependency in dependencies {
                    // A renamed dependency carries the real package name in `package`.
                    let dep_name = dependency
                        .get("package")
                        .and_then(|v| v.as_str())
                        .or_else(|| dependency.get("name").and_then(|v| v.as_str()));
                    let Some(dep_name) = dep_name else {
                        continue;
                    };
                    if impact.known.contains(dep_name) {
                        impact
                            .dependents
                            .entry(dep_name.to_owned())
                            .or_default()
                            .insert(name.to_owned());
                    }
                }
            }
        }
        if impact.package_bins.is_empty() {
            return None;
        }
        Some(impact)
    }

    /// All shipped binaries that transitively depend on `crate_name`.
    #[must_use]
    pub fn packages_for(&self, crate_name: &str) -> Vec<String> {
        let mut bins = BTreeSet::new();
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::from([crate_name.to_owned()]);
        while let Some(current) = queue.pop_front() {
            if !visited.insert(current.clone()) {
                continue;
            }
            if let Some(found) = self.package_bins.get(&current) {
                bins.extend(found.iter().cloned());
            }
            if let Some(dependents) = self.dependents.get(&current) {
                for dependent in dependents {
                    queue.push_back(dependent.clone());
                }
            }
        }
        bins.into_iter().collect()
    }

    /// Known workspace crate with no shipped binary (for example `pg-deploy-plan`).
    #[must_use]
    pub fn is_known(&self, crate_name: &str) -> bool {
        self.known.contains(crate_name)
    }
}

/// Fresh baseline selection (first fast deploy): every enabled role.
#[must_use]
pub fn initial_scope(
    enabled_portals: &[&str],
    uat_enabled: bool,
    previous_commit: Option<String>,
) -> FastScope {
    FastScope {
        rust_packages: RELEASE_BINARIES.iter().map(|b| (*b).to_owned()).collect(),
        portals: enabled_portals.iter().map(|p| (*p).to_owned()).collect(),
        uat: uat_enabled,
        migrations_dirty: true,
        infra_config_dirty: true,
        reasons: vec!["no previous fast-deploy baseline: deploying every enabled role".to_owned()],
        previous_commit,
        first_run: true,
    }
}

fn insert_rust(rust: &mut BTreeSet<String>, name: &str) {
    if RELEASE_BINARIES.contains(&name) {
        rust.insert(name.to_owned());
    }
}

fn insert_all_rust(rust: &mut BTreeSet<String>) {
    for bin in RELEASE_BINARIES {
        rust.insert((*bin).to_owned());
    }
}

/// Map dirty paths onto a [`FastScope`]. Pure and deterministic (unit-tested).
#[must_use]
pub fn selection_from_paths(
    paths: &[String],
    impact: &CrateImpact,
    enabled_portals: &[&str],
    uat_enabled: bool,
    previous_commit: Option<String>,
) -> FastScope {
    let mut rust = BTreeSet::new();
    let mut portals = BTreeSet::new();
    let mut uat = false;
    let mut migrations_dirty = false;
    let mut infra_config_dirty = false;
    let mut reasons = Vec::new();
    let portal_dirs = [
        "admin-front",
        "merchant-front",
        "checkout-front",
        "fake-rails-front",
    ];

    for raw in paths {
        let normalized = raw.trim().replace('\\', "/");
        let path = normalized.trim_start_matches("./");
        if path.is_empty() {
            continue;
        }
        reasons.push(path.to_owned());
        if matches!(
            path,
            "backend-rs/Cargo.toml" | "backend-rs/Cargo.lock" | "backend-rs/rust-toolchain.toml"
        ) {
            insert_all_rust(&mut rust);
            continue;
        }
        if path.starts_with("backend-rs/bins/pgctl/") {
            // The control-plane engine itself renders units/env/nginx/runtime-config; a change
            // must re-converge infrastructure and refresh portals even though no service binary
            // is rebuilt.
            infra_config_dirty = true;
            for portal in enabled_portals {
                portals.insert((*portal).to_owned());
            }
            continue;
        }
        if let Some(rest) = path.strip_prefix("backend-rs/bins/") {
            if let Some(bin) = rest.split('/').next() {
                if RELEASE_BINARIES.contains(&bin) {
                    insert_rust(&mut rust, bin);
                }
            }
            continue;
        }
        if let Some(rest) = path.strip_prefix("backend-rs/crates/") {
            let Some(crate_name) = rest.split('/').next() else {
                continue;
            };
            // These crates render units, service env, nginx vhosts and storage plans at deploy
            // time; a change can alter infrastructure without changing any service binary.
            if matches!(crate_name, "pg-deploy-plan" | "pg-deploy-config") {
                infra_config_dirty = true;
                for portal in enabled_portals {
                    portals.insert((*portal).to_owned());
                }
            }
            let selected = impact.packages_for(crate_name);
            if selected.is_empty() {
                if !impact.is_known(crate_name) {
                    // Unknown crate: never under-scope an unfamiliar change.
                    insert_all_rust(&mut rust);
                }
            } else {
                for bin in selected {
                    insert_rust(&mut rust, &bin);
                }
            }
            continue;
        }
        if path.starts_with("backend-rs/db/") {
            migrations_dirty = true;
            insert_rust(&mut rust, "core-rs");
            continue;
        }
        if path.starts_with("deploy/")
            || path == "pgctl.toml"
            || (path.ends_with(".env") && !path.contains('/'))
        {
            infra_config_dirty = true;
            // `runtime-config.js` is rendered per portal from the deployment document, so a
            // config change must refresh every enabled portal bundle as well.
            for portal in enabled_portals {
                portals.insert((*portal).to_owned());
            }
            continue;
        }
        if path == "bun.lock" || path == "package.json" {
            for portal in enabled_portals {
                portals.insert((*portal).to_owned());
            }
            continue;
        }
        if path.starts_with("packages/ui/") || path.starts_with("packages/") {
            for portal in enabled_portals {
                portals.insert((*portal).to_owned());
            }
            continue;
        }
        if path.starts_with("uat-studio/") {
            uat = true;
            continue;
        }
        if let Some(portal) = portal_dirs
            .iter()
            .find(|portal| path.starts_with(&format!("{portal}/")))
        {
            if enabled_portals.contains(portal) {
                portals.insert((*portal).to_owned());
            }
            continue;
        }
        // `backend-rs/bins/pgctl`, `backend-rs/bins/pg-bench`, tools, tests, docs and
        // companion content do not affect a deployed service release.
    }

    FastScope {
        rust_packages: rust.into_iter().collect(),
        portals: portals.into_iter().collect(),
        // Never build UAT for a UAT-disabled deployment just because its sources changed.
        uat: uat && uat_enabled,
        migrations_dirty,
        infra_config_dirty,
        reasons: reasons.into_iter().take(40).collect(),
        previous_commit,
        first_run: false,
    }
}

/// Current `HEAD` short SHA, when git is available.
#[must_use]
pub fn current_commit(repo: &Path) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-parse", "--short=8", "HEAD"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let sha = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!sha.is_empty()).then_some(sha)
}
/// Only these paths can affect a deployed tier. Limiting `git diff`/`git status` keeps the
/// command fast in repositories that also contain unrelated/untracked material and avoids
/// mapping documentation or local scratch files onto a release.
const DEPLOYABLE_PATHSPECS: &[&str] = &[
    "backend-rs",
    "admin-front",
    "merchant-front",
    "checkout-front",
    "fake-rails-front",
    "packages",
    "uat-studio",
    "deploy",
    "pgctl.toml",
    "bun.lock",
    "package.json",
    ":(top,glob)*.env",
];

/// Every path changed since `baseline` plus uncommitted/untracked working-tree changes.
pub fn collect_dirty_paths(repo: &Path, baseline: Option<&str>) -> Result<Vec<String>, String> {
    let mut paths = BTreeSet::new();
    if let Some(baseline) = baseline.filter(|value| !value.trim().is_empty()) {
        let output = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["diff", "--name-only", &format!("{baseline}..HEAD"), "--"])
            .args(DEPLOYABLE_PATHSPECS)
            .output()
            .map_err(|error| format!("git diff: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "git diff {baseline}..HEAD failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            if !line.trim().is_empty() {
                paths.insert(line.trim().to_owned());
            }
        }
    }
    let status = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["status", "--porcelain", "-uall", "--"])
        .args(DEPLOYABLE_PATHSPECS)
        .output()
        .map_err(|error| format!("git status: {error}"))?;
    if !status.status.success() {
        return Err(format!(
            "git status failed: {}",
            String::from_utf8_lossy(&status.stderr).trim()
        ));
    }
    for line in String::from_utf8_lossy(&status.stdout).lines() {
        if line.len() < 4 {
            continue;
        }
        // `XY path` or `R  old -> new`: the path (or destination of a rename) starts at byte 3.
        let raw = &line[3..];
        let path = raw.rsplit(" -> ").next().unwrap_or(raw).trim();
        if !path.is_empty() {
            paths.insert(path.to_owned());
        }
    }
    Ok(paths.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn impact() -> CrateImpact {
        CrateImpact::from_pairs(&[
            ("pg-ledger", &["core-rs"]),
            (
                "pg-mtls",
                &["core-rs", "admin-edge", "merchant-edge", "checkout-edge"],
            ),
            ("core-rs", &["core-rs"]),
            ("pg-deploy-plan", &[]),
        ])
    }

    #[test]
    fn editing_a_ledger_crate_selects_core_and_sandbox_co_restart() {
        let scope = selection_from_paths(
            &["backend-rs/crates/pg-ledger/src/lib.rs".to_owned()],
            &impact(),
            &["admin-front", "merchant-front"],
            false,
            None,
        );
        assert_eq!(scope.rust_packages, vec!["core-rs"]);
        assert!(scope.portals.is_empty());
        assert!(scope.restarts_sandbox(true));
        assert!(!scope.restarts_sandbox(false));
    }

    #[test]
    fn editing_a_portal_selects_zero_rust_and_one_portal() {
        let scope = selection_from_paths(
            &["admin-front/src/pages/foo.tsx".to_owned()],
            &impact(),
            &["admin-front", "merchant-front"],
            false,
            None,
        );
        assert!(scope.rust_packages.is_empty());
        assert_eq!(scope.portals, vec!["admin-front"]);
    }

    #[test]
    fn editing_shared_ui_selects_every_enabled_portal_only() {
        let scope = selection_from_paths(
            &["packages/ui/src/PgButton.tsx".to_owned()],
            &impact(),
            &["admin-front", "merchant-front", "checkout-front"],
            false,
            None,
        );
        assert!(scope.rust_packages.is_empty());
        assert_eq!(
            scope.portals,
            vec!["admin-front", "checkout-front", "merchant-front"]
        );
        assert!(!scope.migrations_dirty);
    }

    #[test]
    fn editing_migrations_marks_dirty_and_selects_core() {
        let scope = selection_from_paths(
            &["backend-rs/db/migrations/20261210000000_test/migration.sql".to_owned()],
            &impact(),
            &[],
            false,
            None,
        );
        assert!(scope.migrations_dirty);
        assert_eq!(scope.rust_packages, vec!["core-rs"]);
    }

    #[test]
    fn workspace_manifest_change_rebuilds_every_release_binary() {
        let scope = selection_from_paths(
            &["backend-rs/Cargo.lock".to_owned()],
            &impact(),
            &[],
            false,
            None,
        );
        assert_eq!(scope.rust_packages.len(), RELEASE_BINARIES.len());
    }

    #[test]
    fn deploy_config_change_marks_infra_dirty_and_refreshes_portals() {
        let scope = selection_from_paths(
            &["deploy/deploy.env".to_owned()],
            &impact(),
            &["admin-front"],
            false,
            None,
        );
        assert!(scope.infra_config_dirty);
        assert!(scope.rust_packages.is_empty());
        assert_eq!(scope.portals, vec!["admin-front"]);
    }

    #[test]
    fn unknown_crate_falls_back_to_all_binaries() {
        let scope = selection_from_paths(
            &["backend-rs/crates/pg-new-thing/src/lib.rs".to_owned()],
            &impact(),
            &[],
            false,
            None,
        );
        assert_eq!(scope.rust_packages.len(), RELEASE_BINARIES.len());
    }

    #[test]
    fn control_plane_crate_does_not_rebuild_services_but_refreshes_infra() {
        let scope = selection_from_paths(
            &["backend-rs/crates/pg-deploy-plan/src/lib.rs".to_owned()],
            &impact(),
            &[],
            false,
            None,
        );
        assert!(scope.rust_packages.is_empty());
        assert!(scope.infra_config_dirty);
    }

    #[test]
    fn uat_is_only_selected_when_enabled() {
        let paths = ["uat-studio/app/page.ts".to_owned()];
        assert!(!selection_from_paths(&paths, &impact(), &[], false, None).uat);
        assert!(selection_from_paths(&paths, &impact(), &[], true, None).uat);
    }

    #[test]
    fn initial_scope_covers_every_enabled_role() {
        let scope = initial_scope(&["admin-front"], true, Some("abc12345".to_owned()));
        assert!(scope.first_run);
        assert_eq!(scope.rust_packages.len(), RELEASE_BINARIES.len());
        assert_eq!(scope.portals, vec!["admin-front"]);
        assert!(scope.uat);
        assert!(scope.migrations_dirty && scope.infra_config_dirty);
    }

    #[test]
    fn state_round_trips_and_rejects_an_old_schema() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = state_path(dir.path());
        assert!(load_state(&path).is_none());
        let state = FastDeployState {
            schema: FAST_STATE_SCHEMA,
            deploy_name: "dev".to_owned(),
            commit: "abc12345".to_owned(),
            recorded_at_unix: 1,
            changed_bins: vec!["core-rs".to_owned()],
            changed_portals: vec!["admin-front".to_owned()],
            migrations_dirty: false,
            hosts: BTreeMap::from([("app-1".to_owned(), "abc12345".to_owned())]),
        };
        save_state(&path, &state).expect("save");
        assert_eq!(load_state(&path), Some(state));
        std::fs::write(
            &path,
            r#"{"schema":99,"deploy_name":"dev","commit":"x","recorded_at_unix":1}"#,
        )
        .expect("write");
        assert!(load_state(&path).is_none());
    }

    #[test]
    fn collect_dirty_paths_reads_commits_and_working_tree() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = dir.path();
        let run = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(repo)
                .args(args)
                .status()
                .expect("git");
            assert!(status.success(), "git {args:?}");
        };
        run(&["init", "-q"]);
        run(&["config", "user.email", "test@example.com"]);
        run(&["config", "user.name", "Test"]);
        std::fs::create_dir_all(repo.join("backend-rs")).expect("mkdir");
        std::fs::write(repo.join("backend-rs/Cargo.toml"), "[workspace]\n").expect("write");
        run(&["add", "."]);
        run(&["commit", "-q", "-m", "first"]);
        let first = current_commit(repo).expect("first commit");
        std::fs::write(repo.join("backend-rs/changed.txt"), "one\n").expect("write");
        run(&["add", "."]);
        run(&["commit", "-q", "-m", "second"]);
        // Working-tree change outside the committed history, plus an unrelated ignored dir.
        std::fs::create_dir_all(repo.join("admin-front")).expect("mkdir");
        std::fs::write(repo.join("admin-front/foo.tsx"), "x\n").expect("write");
        std::fs::create_dir_all(repo.join("unrelated")).expect("mkdir");
        std::fs::write(repo.join("unrelated/ignored.txt"), "x\n").expect("write");
        let paths = collect_dirty_paths(repo, Some(&first)).expect("paths");
        assert!(paths.iter().any(|path| path == "backend-rs/changed.txt"));
        assert!(paths.iter().any(|path| path == "admin-front/foo.tsx"));
        assert!(!paths.iter().any(|path| path.starts_with("unrelated/")));
    }

    #[test]
    fn cargo_metadata_resolves_reverse_dependencies_to_shipped_binaries() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = dir.path();
        let backend = repo.join("backend-rs");
        std::fs::create_dir_all(backend.join("crates/pg-ledger/src")).expect("mkdir");
        std::fs::create_dir_all(backend.join("bins/core-rs/src")).expect("mkdir");
        std::fs::create_dir_all(backend.join("bins/admin-edge/src")).expect("mkdir");
        std::fs::write(
            backend.join("Cargo.toml"),
            r#"[workspace]
resolver = "2"
members = ["crates/pg-ledger", "bins/core-rs", "bins/admin-edge"]
"#,
        )
        .expect("workspace");
        std::fs::write(
            backend.join("crates/pg-ledger/Cargo.toml"),
            r#"[package]
name = "pg-ledger"
version = "0.1.0"
edition = "2021"
"#,
        )
        .expect("crate");
        std::fs::write(backend.join("crates/pg-ledger/src/lib.rs"), "").expect("lib");
        std::fs::write(
            backend.join("bins/core-rs/Cargo.toml"),
            r#"[package]
name = "core-rs"
version = "0.1.0"
edition = "2021"

[dependencies]
pg-ledger = { path = "../../crates/pg-ledger" }
"#,
        )
        .expect("core");
        std::fs::write(backend.join("bins/core-rs/src/main.rs"), "fn main() {}\n")
            .expect("core main");
        std::fs::write(
            backend.join("bins/admin-edge/Cargo.toml"),
            r#"[package]
name = "admin-edge"
version = "0.1.0"
edition = "2021"
"#,
        )
        .expect("edge");
        std::fs::write(
            backend.join("bins/admin-edge/src/main.rs"),
            "fn main() {}\n",
        )
        .expect("edge main");

        let impact = CrateImpact::from_cargo_metadata(repo).expect("metadata");
        assert_eq!(impact.packages_for("pg-ledger"), vec!["core-rs"]);
        assert!(impact
            .packages_for("admin-edge")
            .contains(&"admin-edge".to_owned()));
        assert!(impact.is_known("pg-ledger"));
    }

    #[test]
    fn summary_reports_the_selected_targets() {
        let scope = FastScope {
            rust_packages: vec!["core-rs".to_owned()],
            portals: vec!["admin-front".to_owned()],
            ..FastScope::default()
        };
        assert_eq!(
            scope.summary(),
            "[4/16] fast auto-scope: rust=[core-rs] portals=[admin-front] migrations=unchanged infra=unchanged"
        );
    }
}
