//! `pgctl release build`: staged release tree, manifest, SBOM and deterministic tar.zst.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use pg_deploy_config::{ImplKind, PgctlConfig};
use pg_deploy_plan::systemd::render_handoff_units_with_options;
use pg_deploy_plan::{
    is_provisioner_managed, plan, render_systemd_unit_with_options, route_table_json, workers_json,
    UnitOptions, WorkerTarget,
};

use crate::release::handoff::DeployPlan;
use crate::release::manifest::{sbom_for, validate_manifest, FileEntry, Manifest, MANIFEST_SCHEMA};
use crate::release::ReleaseError;
use crate::util;

/// Binaries shipped in every release (chapter 7 §10).
///
/// `pgctl` is deliberately **not** shipped: it is the control-plane CLI that runs on the operator
/// host, never a service process on a target. Keeping it out of the release keeps the archive
/// identity stable when only the deploy engine changes, so a slow link does not re-upload the
/// whole release for a control-CLI fix.
pub const RELEASE_BINARIES: &[&str] = &[
    "core-rs",
    "admin-edge",
    "merchant-edge",
    "checkout-edge",
    "fake-rails-rs",
    "backup-daemon-rs",
    "object-storage-daemon-rs",
    "wal-fetch",
];

/// Inputs of `release build`.
#[derive(Debug, Clone)]
pub struct BuildOptions {
    /// Output directory (archive, manifest, checksum).
    pub out_dir: PathBuf,
    /// Directory holding the compiled binaries (usually `target/release`).
    pub bin_dir: PathBuf,
    /// Release version.
    pub version: String,
    /// Git commit (short).
    pub commit: String,
    /// Target triple or `arch-os`.
    pub target: String,
    /// Build timestamp (SOURCE_DATE_EPOCH when set).
    pub built_at_unix: u64,
    /// Optional configuration used to render the plan, route table, workers and units.
    pub config: Option<PgctlConfig>,
    /// Which implementation owns the workers in the rendered handover document.
    pub workers_target: WorkerTarget,
}

/// Result of a build.
#[derive(Debug, Clone)]
pub struct BuildOutput {
    /// Archive path.
    pub archive: PathBuf,
    /// Manifest that was embedded.
    pub manifest: Manifest,
    /// Manifest copied next to the archive.
    pub manifest_path: PathBuf,
    /// SBOM copied next to the archive (needed when a release tree is assembled without the
    /// archive on a slow link).
    pub sbom_path: PathBuf,
    /// Archive SHA-256.
    pub checksum: String,
    /// `<archive>.sha256` path.
    pub checksum_path: PathBuf,
    /// `deploy-plan.json` written next to the manifest when the build had a configuration.
    pub deploy_plan_path: Option<PathBuf>,
}

/// Build a release archive.
pub fn build(options: &BuildOptions) -> Result<BuildOutput, ReleaseError> {
    std::fs::create_dir_all(&options.out_dir)
        .map_err(|error| ReleaseError::io(options.out_dir.display(), error))?;
    let staging = tempfile::Builder::new()
        .prefix("pgctl-release-")
        .tempdir()
        .map_err(|error| ReleaseError::io("temporary staging directory", error))?;

    // 1. Binaries.
    let bin_dir = staging.path().join("bin");
    std::fs::create_dir_all(&bin_dir)
        .map_err(|error| ReleaseError::io(bin_dir.display(), error))?;
    for name in RELEASE_BINARIES {
        let source = options.bin_dir.join(name);
        if !source.is_file() {
            return Err(ReleaseError::MissingBinary((*name).to_owned()));
        }
        let target = bin_dir.join(name);
        std::fs::copy(&source, &target)
            .map_err(|error| ReleaseError::io(source.display(), error))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))
                .map_err(|error| ReleaseError::io(target.display(), error))?;
        }
    }

    // 2. Database migrations and SQL allowlist assets (`share/db/`).
    copy_shipped_db_assets(staging.path(), &options.bin_dir)?;

    // 3. Rendered configuration (optional).
    if let Some(config) = &options.config {
        render_configuration(config, staging.path(), options.workers_target)?;
    }

    // 3. SBOM.
    let sbom_path = staging.path().join("sbom.json");
    // Binaries are collected first so the SBOM can list their hashes.
    let binaries = collect_entries(staging.path(), "bin")?;
    let sbom = sbom_for(&options.version, &options.commit, &binaries);
    let sbom_text = util::json_pretty(&sbom)?;
    util::write_atomic(&sbom_path, sbom_text.as_bytes(), 0o644)
        .map_err(|error| ReleaseError::io(sbom_path.display(), error))?;

    // 4. Manifest (with schema_min/schema_max derived from shipped migrations).
    let (schema_min, schema_max) =
        derive_schema_bounds(&staging.path().join("share/db/migrations"));
    let files = collect_entries(staging.path(), "")?;
    let manifest = Manifest {
        schema: MANIFEST_SCHEMA,
        name: "pg-release".to_owned(),
        version: options.version.clone(),
        commit: options.commit.clone(),
        target: options.target.clone(),
        built_at_unix: options.built_at_unix,
        binaries,
        files,
        sbom: "sbom.json".to_owned(),
        schema_min,
        schema_max,
    };
    validate_manifest(&manifest).map_err(ReleaseError::Manifest)?;
    let manifest_text = util::json_pretty(&manifest)?;
    util::write_atomic(
        &staging.path().join("manifest.json"),
        manifest_text.as_bytes(),
        0o644,
    )
    .map_err(|error| ReleaseError::io("manifest.json", error))?;

    // 5. Deploy sidecar next to the manifest: the diff `pgctl deploy` needs. It is deliberately
    // outside the archive (the archive already carries the full `rendered/plan.json`).
    let deploy_plan_path = if let Some(config) = &options.config {
        let desired = plan(config);
        let sidecar = DeployPlan::from_plan(&desired, Some(manifest.release_id()));
        let path = options.out_dir.join("deploy-plan.json");
        sidecar.write(&path).map_err(ReleaseError::DeployPlan)?;
        Some(path)
    } else {
        None
    };

    // 6. Archive.
    #[cfg(unix)]
    make_release_tree_readable(staging.path())?;
    let archive = options.out_dir.join(manifest.archive_name());
    create_archive(staging.path(), &archive, options.built_at_unix)?;

    // 7. Manifest and checksum next to the archive (used by `deploy` and `rollback`).
    let manifest_path = options.out_dir.join("manifest.json");
    std::fs::write(&manifest_path, manifest_text.as_bytes())
        .map_err(|error| ReleaseError::io(manifest_path.display(), error))?;
    // Keep the SBOM beside the manifest too: a slow link may assemble the release tree from
    // already-present files and only upload the manifest + SBOM, without the archive.
    let public_sbom_path = options.out_dir.join("sbom.json");
    util::write_atomic(&public_sbom_path, sbom_text.as_bytes(), 0o644)
        .map_err(|error| ReleaseError::io(public_sbom_path.display(), error))?;
    let checksum =
        util::sha256_file(&archive).map_err(|error| ReleaseError::io(archive.display(), error))?;
    let checksum_path = PathBuf::from(format!("{}.sha256", archive.display()));
    let checksum_text = format!(
        "{checksum}  {}\n",
        archive
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    );
    util::write_atomic(&checksum_path, checksum_text.as_bytes(), 0o644)
        .map_err(|error| ReleaseError::io(checksum_path.display(), error))?;

    Ok(BuildOutput {
        archive,
        manifest,
        manifest_path,
        sbom_path: public_sbom_path,
        checksum,
        checksum_path,
        deploy_plan_path,
    })
}

#[cfg(unix)]
fn make_release_tree_readable(root: &std::path::Path) -> Result<(), ReleaseError> {
    use std::os::unix::fs::PermissionsExt;
    for entry in std::fs::read_dir(root).map_err(|error| ReleaseError::io(root.display(), error))? {
        let entry = entry.map_err(|error| ReleaseError::io(root.display(), error))?;
        let path = entry.path();
        let metadata = entry
            .metadata()
            .map_err(|error| ReleaseError::io(path.display(), error))?;
        if metadata.is_dir() {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .map_err(|error| ReleaseError::io(path.display(), error))?;
            make_release_tree_readable(&path)?;
        } else if metadata.is_file() {
            let mode = metadata.permissions().mode() | 0o444;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))
                .map_err(|error| ReleaseError::io(path.display(), error))?;
        }
    }
    Ok(())
}

fn render_configuration(
    config: &PgctlConfig,
    staging: &Path,
    workers_target: WorkerTarget,
) -> Result<(), ReleaseError> {
    let rendered = staging.join("rendered");
    std::fs::create_dir_all(&rendered)
        .map_err(|error| ReleaseError::io(rendered.display(), error))?;
    let desired = plan(config);

    let plan_text = util::json_pretty(&desired)?;
    util::write_atomic(&rendered.join("plan.json"), plan_text.as_bytes(), 0o644)
        .map_err(|error| ReleaseError::io("rendered/plan.json", error))?;

    let routes = route_table_json(config, &desired)?;
    util::write_atomic(&rendered.join("route-table.json"), routes.as_bytes(), 0o644)
        .map_err(|error| ReleaseError::io("rendered/route-table.json", error))?;

    let workers = workers_json(config, workers_target)?;
    util::write_atomic(&rendered.join("workers.json"), workers.as_bytes(), 0o644)
        .map_err(|error| ReleaseError::io("rendered/workers.json", error))?;

    let resource_plan = pg_deploy_plan::resources::ResourcePlan::compute(
        config,
        &std::collections::BTreeMap::new(),
    );
    let resource_text = util::json_pretty(&resource_plan)?;
    util::write_atomic(
        &rendered.join("resource-plan.json"),
        resource_text.as_bytes(),
        0o644,
    )
    .map_err(|error| ReleaseError::io("rendered/resource-plan.json", error))?;

    let portals_dir = rendered.join("portals");
    std::fs::create_dir_all(&portals_dir)
        .map_err(|error| ReleaseError::io(portals_dir.display(), error))?;
    for portal in [
        pg_deploy_plan::portal::PortalKind::Admin,
        pg_deploy_plan::portal::PortalKind::Merchant,
        pg_deploy_plan::portal::PortalKind::Checkout,
        pg_deploy_plan::portal::PortalKind::FakeRails,
    ] {
        let sub = portals_dir.join(portal.as_str());
        std::fs::create_dir_all(&sub).map_err(|error| ReleaseError::io(sub.display(), error))?;
        let js = pg_deploy_plan::portal::render_runtime_config_js(config, &desired, portal);
        util::write_atomic(&sub.join("runtime-config.js"), js.as_bytes(), 0o644)
            .map_err(|error| ReleaseError::io("runtime-config.js", error))?;
    }

    let units = rendered.join("units");
    std::fs::create_dir_all(&units).map_err(|error| ReleaseError::io(units.display(), error))?;
    for service in desired
        .services
        .iter()
        .filter(|service| service.impl_ == ImplKind::Rs && !is_provisioner_managed(&service.name))
    {
        let credentials = pg_deploy_plan::credentials_for_config(config, &service.name);
        let user = crate::commands_ops::service_account(config, &service.name);
        let metrics_bind = pg_deploy_plan::metrics_bind_for(config, &service.name);
        let unit_options = UnitOptions {
            user,
            group: user,
            credentials: Some(credentials.as_slice()),
            metrics_bind: metrics_bind.as_deref(),
            ..UnitOptions::default()
        };
        let unit = render_systemd_unit_with_options(service, &unit_options);
        let path = units.join(format!("{}.service", service.systemd_unit));
        util::write_atomic(&path, unit.as_bytes(), 0o644)
            .map_err(|error| ReleaseError::io(path.display(), error))?;
        for handoff in render_handoff_units_with_options(service, &unit_options) {
            let path = units.join(handoff.path.as_str());
            util::write_atomic(&path, handoff.content.as_bytes(), 0o644)
                .map_err(|error| ReleaseError::io(path.display(), error))?;
        }
    }
    Ok(())
}

fn derive_schema_bounds(migrations_dir: &Path) -> (Option<u32>, Option<u32>) {
    if !migrations_dir.is_dir() {
        return (None, None);
    }
    let mut versions = Vec::new();
    if let Ok(entries) = std::fs::read_dir(migrations_dir) {
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if !s.ends_with(".sql") {
                continue;
            }
            let prefix: String = s.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(ver) = prefix.parse::<u32>() {
                versions.push(ver);
            }
        }
    }
    versions.sort_unstable();
    match (versions.first().copied(), versions.last().copied()) {
        (Some(min), Some(max)) => (Some(min), Some(max)),
        _ => (None, None),
    }
}

fn find_db_source_dir(bin_dir: &Path) -> Option<PathBuf> {
    for ancestor in bin_dir.ancestors() {
        let direct = ancestor.join("db");
        if direct.join("migrations").is_dir() {
            return Some(direct);
        }
        let nested = ancestor.join("backend-rs/db");
        if nested.join("migrations").is_dir() {
            return Some(nested);
        }
    }
    let fallback = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../db");
    if fallback.join("migrations").is_dir() {
        Some(fallback)
    } else {
        None
    }
}

fn copy_shipped_db_assets(staging: &Path, bin_dir: &Path) -> Result<(), ReleaseError> {
    let Some(db_root) = find_db_source_dir(bin_dir) else {
        return Ok(());
    };
    let dest_root = staging.join("share/db");
    for rel_dir in ["migrations", "audit/migrations", "log/migrations"] {
        let src_dir = db_root.join(rel_dir);
        if !src_dir.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(&src_dir)
            .sort_by_file_name()
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let rel = entry
                .path()
                .strip_prefix(&db_root)
                .map_err(|_| ReleaseError::Manifest("db asset outside db root".to_owned()))?;
            let target = dest_root.join(rel);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| ReleaseError::io(parent.display(), error))?;
            }
            std::fs::copy(entry.path(), &target)
                .map_err(|error| ReleaseError::io(entry.path().display(), error))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644))
                    .map_err(|error| ReleaseError::io(target.display(), error))?;
            }
        }
    }
    for rel_file in [
        "migrations.sha256",
        "lint-baseline.json",
        "sql-only-objects.allowlist.json",
        "schema-snapshot.sql",
        "audit/migrations.sha256",
        "audit/lint-baseline.json",
        "log/migrations.sha256",
        "log/lint-baseline.json",
    ] {
        let src_file = db_root.join(rel_file);
        if !src_file.is_file() {
            continue;
        }
        let target = dest_root.join(rel_file);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| ReleaseError::io(parent.display(), error))?;
        }
        std::fs::copy(&src_file, &target)
            .map_err(|error| ReleaseError::io(src_file.display(), error))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644))
                .map_err(|error| ReleaseError::io(target.display(), error))?;
        }
    }
    Ok(())
}

fn collect_entries(root: &Path, prefix: &str) -> Result<Vec<FileEntry>, ReleaseError> {
    let base = if prefix.is_empty() {
        root.to_path_buf()
    } else {
        root.join(prefix)
    };
    let mut entries = Vec::new();
    if !base.is_dir() {
        return Ok(entries);
    }
    for entry in walkdir::WalkDir::new(&base)
        .sort_by_file_name()
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path().to_path_buf();
        let relative = path
            .strip_prefix(root)
            .map_err(|_| {
                ReleaseError::Manifest(format!("{} is outside the staging tree", path.display()))
            })?
            .to_string_lossy()
            .replace('\\', "/");
        let metadata =
            std::fs::metadata(&path).map_err(|error| ReleaseError::io(path.display(), error))?;
        #[cfg(unix)]
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            metadata.permissions().mode() & 0o777
        };
        #[cfg(not(unix))]
        let mode = 0o644;
        entries.push(FileEntry {
            path: relative,
            sha256: util::sha256_file(&path)
                .map_err(|error| ReleaseError::io(path.display(), error))?,
            size: metadata.len(),
            mode,
        });
    }
    entries.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(entries)
}

fn create_archive(staging: &Path, archive: &Path, mtime: u64) -> Result<(), ReleaseError> {
    let mtime_arg = format!("--mtime=@{mtime}");
    let mut tar = Command::new("tar")
        .args([
            "--sort=name",
            mtime_arg.as_str(),
            "--owner=0",
            "--group=0",
            "--numeric-owner",
            "--format=gnu",
            "-C",
        ])
        .arg(staging)
        .args(["-cf", "-", "."])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => ReleaseError::ToolMissing("tar"),
            _ => ReleaseError::io("tar", error),
        })?;
    let stdout = tar
        .stdout
        .take()
        .ok_or_else(|| ReleaseError::CommandFailed {
            program: "tar".to_owned(),
            status: None,
            stderr: "no stdout pipe".to_owned(),
        })?;
    // Level -19 on the 280 MB binary payload took ~2 minutes on the 12-vCPU dev host and
    // dominated every regular update; level 6 keeps most of the size benefit at a few seconds.
    // Keep one compression worker so byte-identical archives remain reproducible across hosts.
    let level = std::env::var("PGCTL_RELEASE_ZSTD_LEVEL")
        .ok()
        .and_then(|value| value.trim().parse::<u8>().ok())
        .filter(|value| (1..=19).contains(value))
        .unwrap_or(6);
    let level_flag = format!("-{level}");
    let zstd_status = Command::new("zstd")
        .args([
            "-q",
            level_flag.as_str(),
            "-T1",
            "-f",
            "--no-progress",
            "-o",
        ])
        .arg(archive)
        .stdin(Stdio::from(stdout))
        .status()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => ReleaseError::ToolMissing("zstd"),
            _ => ReleaseError::io("zstd", error),
        })?;
    let tar_output = tar
        .wait_with_output()
        .map_err(|error| ReleaseError::io("tar", error))?;
    if !tar_output.status.success() {
        let _ = std::fs::remove_file(archive);
        let stderr = String::from_utf8_lossy(&tar_output.stderr);
        return Err(ReleaseError::CommandFailed {
            program: "tar".to_owned(),
            status: tar_output.status.code(),
            stderr: redact_tail(&stderr),
        });
    }
    if !zstd_status.success() {
        return Err(ReleaseError::CommandFailed {
            program: "zstd".to_owned(),
            status: zstd_status.code(),
            stderr: String::new(),
        });
    }
    Ok(())
}

fn redact_tail(text: &str) -> String {
    crate::redact::redact_line(text.lines().last().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::Environment;

    fn tool(name: &str) -> bool {
        Command::new(name)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    fn fake_bin_dir(root: &Path) {
        std::fs::create_dir_all(root).expect("bin dir");
        for name in RELEASE_BINARIES {
            std::fs::write(root.join(name), format!("#!/bin/true\n# {name}\n")).expect("binary");
        }
    }

    fn options(root: &Path, out: &Path, config: Option<PgctlConfig>) -> BuildOptions {
        BuildOptions {
            out_dir: out.to_path_buf(),
            bin_dir: root.join("bin"),
            version: "2026.11.28".to_owned(),
            commit: "abc1234".to_owned(),
            target: "x86_64-unknown-linux-gnu".to_owned(),
            built_at_unix: 0,
            config,
            workers_target: WorkerTarget::Rs,
        }
    }

    fn demo_config() -> PgctlConfig {
        let mut config = PgctlConfig::new(Environment::Development);
        config.deployment.name = "release-test".to_owned();
        config.services.core.implementation = ImplKind::Both;
        config.hosts.push(pg_deploy_config::Host {
            name: "core-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            roles: vec![pg_deploy_config::Role::Core],
            private_ip: "10.0.0.11".to_owned(),
            ..pg_deploy_config::Host::default()
        });
        config
    }

    #[test]
    fn a_release_without_config_has_binaries_sbom_and_manifest() {
        let dir = tempfile::tempdir().expect("tempdir");
        fake_bin_dir(&dir.path().join("bin"));
        let out = dir.path().join("out");
        let output = build(&options(dir.path(), &out, None)).expect("build");
        assert!(output.archive.is_file());
        assert!(output.manifest_path.is_file());
        assert!(output.checksum_path.is_file());
        assert_eq!(output.manifest.binaries.len(), RELEASE_BINARIES.len());
        assert!(output.manifest.file("bin/core-rs").is_some());
        assert!(output.manifest.file("sbom.json").is_some());
        assert!(output.manifest.file("rendered/plan.json").is_none());
        assert!(
            output.deploy_plan_path.is_none(),
            "a release without a config has no deploy sidecar"
        );
        assert_eq!(output.manifest.built_at_unix, 0);
        validate_manifest(&output.manifest).expect("valid manifest");
        assert_eq!(
            std::fs::read_to_string(&output.checksum_path)
                .expect("checksum")
                .split_whitespace()
                .next(),
            Some(output.checksum.as_str())
        );
    }

    #[test]
    fn a_release_with_config_renders_plan_routes_workers_and_units() {
        let dir = tempfile::tempdir().expect("tempdir");
        fake_bin_dir(&dir.path().join("bin"));
        let out = dir.path().join("out");
        let output = build(&options(dir.path(), &out, Some(demo_config()))).expect("build");
        for path in [
            "rendered/plan.json",
            "rendered/route-table.json",
            "rendered/workers.json",
            "rendered/units/pg-core-back-rs.service",
            "rendered/units/pg-core-back-rs@.service",
            "rendered/units/pg-core-back-rs@next.service.d/handoff.conf",
            "rendered/units/pg-core-back-rs.service.d/handoff.conf",
        ] {
            assert!(output.manifest.file(path).is_some(), "{path} is missing");
        }
        // The TypeScript core has no Rust unit; only `impl = rs` services get one.
        assert!(output
            .manifest
            .file("rendered/units/pg-core-back.service")
            .is_none());
        let sidecar_path = output.deploy_plan_path.as_ref().expect("deploy sidecar");
        let sidecar = DeployPlan::load(sidecar_path).expect("load sidecar");
        assert_eq!(sidecar.release.as_deref(), Some("2026.11.28-abc1234"));
        assert!(sidecar
            .services
            .iter()
            .any(|service| service.name == "pg-core-back-rs"));
    }

    #[test]
    fn archives_are_byte_identical_for_the_same_epoch() {
        if !tool("tar") || !tool("zstd") {
            eprintln!("tar/zstd not installed; archive determinism test skipped");
            return;
        }
        let dir = tempfile::tempdir().expect("tempdir");
        fake_bin_dir(&dir.path().join("bin"));
        let first = build(&options(
            dir.path(),
            &dir.path().join("a"),
            Some(demo_config()),
        ))
        .expect("first");
        let second = build(&options(
            dir.path(),
            &dir.path().join("b"),
            Some(demo_config()),
        ))
        .expect("second");
        assert_eq!(first.checksum, second.checksum, "archives differ");
        assert_eq!(first.manifest.files, second.manifest.files);
    }

    #[test]
    fn a_missing_binary_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        fake_bin_dir(&dir.path().join("bin"));
        std::fs::remove_file(dir.path().join("bin/core-rs")).expect("remove");
        let error =
            build(&options(dir.path(), &dir.path().join("out"), None)).expect_err("missing binary");
        assert!(matches!(error, ReleaseError::MissingBinary(name) if name == "core-rs"));
    }
}
