//! Fast development deploy helpers (`pgctl up --fast`).
//!
//! This module owns the pieces that are specific to fast deploys and easy to unit test without a
//! live SSH host:
//!
//! - one batched remote probe (release/bin/migration/portal/unit/config hashes + state + CA);
//! - cached host telemetry (24 h) and a single-connection fast preflight;
//! - hard-link base tree creation, chunked delta binary unpack, and direct parallel activation;
//! - the explicit `.fast-deploy.json` marker surfaced by `pgctl status`;
//! - the fast PKI readiness check and the idempotent service-install hash.
//!
//! Safety: every script generated here is fail-closed (`set -eu`), unlinks a hard-linked binary
//! before replacing it, and switches the shared `/opt/pg/current` link only when the caller says
//! the selected tiers own it.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use pg_deploy_config::{Host, KnownHostsPolicy, PgctlConfig};
use pg_deploy_plan::bootstrap::{read_remote_state_script, RemoteDeployState};
use pg_deploy_plan::plan::Plan;
use pg_deploy_plan::systemd::credentials_for;
use pg_deploy_plan::telemetry::{
    parse_telemetry, probe_script as telemetry_probe_script, HostTelemetry,
};
use serde::{Deserialize, Serialize};

use crate::config_load::resolve_sudo_password;
use crate::pki::{inventory::inspect_certificate_file, issue::PkiPaths};
use crate::preflight::{
    check_pki_identity, evaluate_host_telemetry, PreflightFinding, PreflightReport,
    PreflightSeverity,
};
use crate::ssh::pool::HostSessionPool;
use crate::ssh::transport::shell_quote;
use crate::ssh::{is_local_host, KnownHosts, RemoteRunner, SshTarget};
use crate::util;

/// Name of the fast-release marker file inside the release directory.
pub const FAST_MARKER_FILE: &str = ".fast-deploy.json";
/// Schema of the marker and of `fast-deploy-state.json`.
pub const FAST_MARKER_SCHEMA: u32 = 1;
/// Cached telemetry is reused for this long.
pub const TELEMETRY_CACHE_MAX_AGE_SECS: u64 = 24 * 60 * 60;
/// A fast deploy only skips the PKI stage when every leaf has more than this many days left.
pub const FAST_PKI_MIN_DAYS: i64 = 7;

/// Marker written into every fast release for `pgctl status` and rollback forensics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FastDeployMarker {
    /// Schema.
    pub schema: u32,
    /// Always `fast-deploy`.
    pub profile: String,
    /// Release id.
    pub release: String,
    /// Git commit.
    pub commit: String,
    /// When it was activated (Unix seconds).
    pub deployed_at_unix: u64,
    /// Binaries uploaded by this run.
    #[serde(default)]
    pub changed_bins: Vec<String>,
    /// Portals uploaded by this run.
    #[serde(default)]
    pub changed_portals: Vec<String>,
}

impl FastDeployMarker {
    /// Serialize for the marker file.
    pub fn to_json(&self) -> Result<String, String> {
        util::json_pretty(self).map_err(|error| error.to_string())
    }
}

/// Result of the single batched remote probe.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FastHostProbe {
    /// `/var/lib/pgctl/state.json`, when present.
    pub state: Option<RemoteDeployState>,
    /// Current `/opt/pg/current` release (readlink).
    pub release: Option<String>,
    /// `.fast-deploy.json` present on the current release.
    pub fast_marker: bool,
    /// `bin/<name>` -> SHA-256.
    pub bin_hashes: BTreeMap<String, String>,
    /// `core`/`audit`/`log` -> SHA-256 of the shipped `migrations.sha256` file.
    pub migration_hashes: BTreeMap<String, String>,
    /// Portal short name -> `.source.sha256`/`.portal.sha256` value.
    pub portal_hashes: BTreeMap<String, String>,
    /// systemd unit file -> SHA-256.
    pub unit_hashes: BTreeMap<String, String>,
    /// Service name -> `/etc/pg/<name>/config.env` SHA-256.
    pub env_hashes: BTreeMap<String, String>,
    /// systemd unit -> active state.
    pub unit_active: BTreeMap<String, bool>,
}

/// Build the one-command probe. `services` is `(systemd unit, service name)` on this host.
#[must_use]
pub fn probe_script(services: &[(String, String)], ca_service: Option<&str>) -> String {
    let mut script = String::from("set -u\necho 'PGCTL_PROBE_BEGIN'\n");
    script.push_str(
        "echo \"PGCTL_RELEASE $(readlink -f /opt/pg/current 2>/dev/null || echo none)\"\n",
    );
    script.push_str(
        "if [ -f /opt/pg/current/.fast-deploy.json ]; then echo 'PGCTL_FAST true'; else echo 'PGCTL_FAST false'; fi\n",
    );
    script.push_str(
        "for f in /opt/pg/current/bin/*; do [ -e \"$f\" ] || continue; b=$(basename \"$f\"); h=$(sha256sum \"$f\" 2>/dev/null | awk '{print $1}'); printf 'BIN %s %s\\n' \"$b\" \"$h\"; done\n",
    );
    script.push_str(
        "for spec in core:/opt/pg/current/share/db/migrations.sha256 audit:/opt/pg/current/share/db/audit/migrations.sha256 log:/opt/pg/current/share/db/log/migrations.sha256; do key=${spec%%:*}; file=${spec#*:}; if [ -f \"$file\" ]; then printf 'MIG %s %s\\n' \"$key\" \"$(sha256sum \"$file\" | awk '{print $1}')\"; fi; done\n",
    );
    script.push_str(
        "for p in admin merchant checkout fake-rails; do d=\"/var/www/pg-$p/current\"; if [ -f \"$d/.source.sha256\" ]; then printf 'PORTAL %s %s\\n' \"$p\" \"$(cat \"$d/.source.sha256\" 2>/dev/null)\"; elif [ -f \"$d/.portal.sha256\" ]; then printf 'PORTAL %s %s\\n' \"$p\" \"$(cat \"$d/.portal.sha256\" 2>/dev/null)\"; fi; done\n",
    );
    for (unit, service) in services {
        script.push_str(&format!(
            "printf 'UNIT %s ' {unit}; sha256sum {unit_file} 2>/dev/null | awk '{{print $1}}' || true; \
             printf 'ENV %s ' {service}; sha256sum {env_file} 2>/dev/null | awk '{{print $1}}' || true; \
             printf 'ACTIVE %s %s\\n' {unit} \"$(systemctl is-active {unit} 2>/dev/null || true)\"\n",
            unit = shell_quote(unit),
            unit_file = shell_quote(&format!(
                "/etc/systemd/system/{}.service",
                unit.trim_end_matches(".service")
            )),
            service = shell_quote(service),
            env_file = shell_quote(&format!("/etc/pg/{service}/config.env")),
        ));
    }
    if let Some(service) = ca_service {
        script.push_str(&format!(
            "if [ -f {ca} ]; then echo 'PGCTL_CA_BEGIN'; cat {ca}; echo; echo 'PGCTL_CA_END'; fi\n",
            ca = shell_quote(&format!("/etc/pg/credentials/{service}/internal-ca.crt")),
        ));
    }
    script.push_str("echo 'PGCTL_STATE_BEGIN'\n");
    script.push_str(&read_remote_state_script());
    script.push_str("\necho; echo 'PGCTL_STATE_END'\necho 'PGCTL_PROBE_END'\n");
    script
}

/// Parse [`probe_script`] output. Unknown lines are ignored; a malformed state segment yields
/// `state = None` (the caller refuses fast deploys without a bootstrapped state).
#[must_use]
pub fn parse_probe(stdout: &str) -> FastHostProbe {
    let mut probe = FastHostProbe::default();
    let mut state_lines: Option<Vec<&str>> = None;
    for line in stdout.lines() {
        let line = line.trim_end();
        if line == "PGCTL_STATE_BEGIN" {
            state_lines = Some(Vec::new());
            continue;
        }
        if line == "PGCTL_STATE_END" {
            if let Some(lines) = state_lines.take() {
                let joined = lines.join("\n");
                if let Ok(state) = serde_json::from_str::<RemoteDeployState>(joined.trim()) {
                    probe.state = Some(state);
                }
            }
            continue;
        }
        if let Some(lines) = state_lines.as_mut() {
            lines.push(line);
            continue;
        }
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("PGCTL_RELEASE") => {
                if let Some(value) = parts.next() {
                    if value != "none" && !value.is_empty() {
                        probe.release = Some(value.to_owned());
                    }
                }
            }
            Some("PGCTL_FAST") => probe.fast_marker = parts.next() == Some("true"),
            Some("BIN") => {
                if let (Some(name), Some(hash)) = (parts.next(), parts.next()) {
                    probe.bin_hashes.insert(name.to_owned(), hash.to_owned());
                }
            }
            Some("MIG") => {
                if let (Some(key), Some(hash)) = (parts.next(), parts.next()) {
                    probe
                        .migration_hashes
                        .insert(key.to_owned(), hash.to_owned());
                }
            }
            Some("PORTAL") => {
                if let (Some(name), Some(hash)) = (parts.next(), parts.next()) {
                    probe.portal_hashes.insert(name.to_owned(), hash.to_owned());
                }
            }
            Some("UNIT") => {
                if let (Some(name), Some(hash)) = (parts.next(), parts.next()) {
                    probe.unit_hashes.insert(name.to_owned(), hash.to_owned());
                }
            }
            Some("ENV") => {
                if let (Some(name), Some(hash)) = (parts.next(), parts.next()) {
                    probe.env_hashes.insert(name.to_owned(), hash.to_owned());
                }
            }
            Some("ACTIVE") => {
                if let (Some(name), Some(state)) = (parts.next(), parts.next()) {
                    probe.unit_active.insert(name.to_owned(), state == "active");
                }
            }
            _ => {}
        }
    }
    probe
}

/// Extract the CA PEM between the probe markers.
fn parse_probe_ca(stdout: &str) -> Option<String> {
    let begin = stdout.find("PGCTL_CA_BEGIN")?;
    let rest = &stdout[begin + "PGCTL_CA_BEGIN".len()..];
    let end = rest.find("PGCTL_CA_END")?;
    let pem = rest[..end].trim();
    (!pem.is_empty()).then(|| pem.to_owned())
}

/// Fast preflight outcome consumed by the orchestrator.
#[derive(Debug, Clone)]
pub struct FastPreflightOutcome {
    /// Cached or freshly probed telemetry.
    pub report: PreflightReport,
    /// Parsed remote state per host (used for first-time detection and infra skips).
    pub probes: BTreeMap<String, FastHostProbe>,
}

/// Run the fast preflight: cached telemetry when fresh, one pooled SSH session per host that
/// probes state + CA + telemetry, and no P0–P3 port/hardware deep scan.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn fast_preflight(
    config: &PgctlConfig,
    plan: &Plan,
    state_root: &Path,
    known_hosts: &mut KnownHosts,
    secrets: Option<&crate::secrets::SecretMap>,
    sudo_password_env: &str,
    policy: KnownHostsPolicy,
    pool: &HostSessionPool,
    hint_ctx: &crate::ssh::HostKeyHintContext<'_>,
) -> FastPreflightOutcome {
    let mut findings = Vec::new();
    let mut telemetry = BTreeMap::new();
    let mut probes = BTreeMap::new();
    let now = util::now_unix();
    let local_ca =
        std::fs::read_to_string(Path::new(&config.tls.pki_dir).join("internal-ca.crt")).ok();
    let pg_data_dir = config
        .database
        .pg_data_dir
        .as_deref()
        .unwrap_or("/var/lib/postgresql/18/main");

    for host in &config.hosts {
        let services: Vec<(String, String)> = plan
            .services
            .iter()
            .filter(|service| service.host == host.name)
            .filter(|service| {
                !service.name.starts_with("pg-postgres")
                    && !service.name.starts_with("pg-pgbouncer")
                    && !service.name.starts_with("pg-redis")
                    && !service.name.starts_with("pg-audit-log")
                    && !service.name.starts_with("pg-minio")
                    && !service.name.starts_with("pg-clamav")
            })
            .map(|service| (service.systemd_unit.clone(), service.name.clone()))
            .collect();
        let ca_service = plan
            .services
            .iter()
            .find(|service| {
                service.host == host.name
                    && credentials_for(&service.name)
                        .iter()
                        .any(|credential| credential.id == "tls-ca")
            })
            .map(|service| service.name.clone());

        let mut local_kh = known_hosts.clone();
        let mut runner = match pool.take(&host.name) {
            Some(runner) => runner,
            None => {
                match connect_fast_host(host, &mut local_kh, secrets, sudo_password_env, policy) {
                    Ok(runner) => runner,
                    Err(error) => {
                        let endpoint = format!("{}:{}", host.address, host.ssh_port);
                        let remediation =
                            crate::ssh::format_host_key_remediation(&error, hint_ctx, &host.name);
                        findings.push(PreflightFinding {
                            phase: "P0",
                            severity: PreflightSeverity::Error,
                            code: "SSH_UNREACHABLE",
                            host: host.name.clone(),
                            message: crate::redact::redact_line(&format!(
                                "cannot connect to {endpoint}: {error}"
                            )),
                            remediation,
                        });
                        continue;
                    }
                }
            }
        };
        let script = probe_script(&services, ca_service.as_deref());
        let stdout = match runner.run_privileged_checked(&script, Duration::from_secs(60)) {
            Ok(stdout) => stdout,
            Err(error) => {
                let _ = runner.close();
                findings.push(finding(
                    "P0",
                    "FAST_PROBE_FAILED",
                    &host.name,
                    format!("fast preflight probe failed: {error}"),
                ));
                continue;
            }
        };
        let probe = parse_probe(&stdout);
        let bootstrapped = probe
            .state
            .as_ref()
            .is_some_and(|state| state.bootstrapped_at_unix > 0);
        if !bootstrapped {
            findings.push(finding(
                "P0",
                "FAST_HOST_NOT_BOOTSTRAPPED",
                &host.name,
                "remote /var/lib/pgctl/state.json is missing or was never bootstrapped; run a regular deploy once before using --fast".to_owned(),
            ));
        }
        findings.extend(check_pki_identity(
            local_ca.as_deref(),
            parse_probe_ca(&stdout).as_deref(),
            false,
            &host.name,
        ));

        let cache = telemetry_cache_path(state_root, &host.name);
        let tel = match load_cached_telemetry(&cache, now) {
            Some(tel) => tel,
            None => {
                let script = telemetry_probe_script(&[], pg_data_dir);
                match runner.run_privileged_checked(&script, Duration::from_secs(45)) {
                    Ok(output) => {
                        let tel = parse_telemetry(&host.name, &output);
                        let _ = write_telemetry_cache(&cache, &tel);
                        tel
                    }
                    Err(error) => {
                        let _ = runner.close();
                        findings.push(finding(
                            "P1",
                            "TELEMETRY_PROBE_FAILED",
                            &host.name,
                            format!("telemetry probe failed: {error}"),
                        ));
                        continue;
                    }
                }
            }
        };
        evaluate_host_telemetry(config, host, &tel, &mut findings);
        telemetry.insert(host.name.clone(), tel);
        probes.insert(host.name.clone(), probe);
        // Keep the authenticated session for the upload/activation stages of this fast run.
        pool.put(&host.name, runner);
    }

    let passed = findings
        .iter()
        .all(|finding| finding.severity != PreflightSeverity::Error);
    FastPreflightOutcome {
        report: PreflightReport {
            telemetry,
            findings,
            passed,
        },
        probes,
    }
}

fn finding(
    phase: &'static str,
    code: &'static str,
    host: &str,
    message: String,
) -> PreflightFinding {
    PreflightFinding {
        phase,
        severity: PreflightSeverity::Error,
        code,
        host: host.to_owned(),
        message: crate::redact::redact_line(&message),
        remediation: None,
    }
}

fn connect_fast_host(
    host: &Host,
    known_hosts: &mut KnownHosts,
    secrets: Option<&crate::secrets::SecretMap>,
    sudo_password_env: &str,
    policy: KnownHostsPolicy,
) -> Result<RemoteRunner, crate::ssh::TransportError> {
    let mut target = SshTarget::from_host(host);
    if is_local_host(&target.address) && target.key_path.is_none() {
        target.address = format!("local://{}", target.address);
    }
    let sudo_password = resolve_sudo_password(host, secrets, sudo_password_env);
    RemoteRunner::connect_with_policy(&target, known_hosts, policy, sudo_password, |_, _| {
        policy == KnownHostsPolicy::Tofu
    })
}

/// Telemetry cache path for one host.
#[must_use]
pub fn telemetry_cache_path(state_root: &Path, host: &str) -> PathBuf {
    state_root
        .join("telemetry-cache")
        .join(format!("{}.json", util::sanitize_component(host)))
}

/// Load cached telemetry newer than [`TELEMETRY_CACHE_MAX_AGE_SECS`].
#[must_use]
pub fn load_cached_telemetry(path: &Path, now: u64) -> Option<HostTelemetry> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata.modified().ok()?;
    let modified_unix = modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    if now.saturating_sub(modified_unix) > TELEMETRY_CACHE_MAX_AGE_SECS {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Persist host telemetry for the next fast run.
pub fn write_telemetry_cache(path: &Path, telemetry: &HostTelemetry) -> Result<(), String> {
    let text = util::json_pretty(telemetry).map_err(|error| error.to_string())?;
    util::write_atomic(path, text.as_bytes(), 0o600)
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// True when the local PKI has a CA and every inventory leaf is valid for more than seven days.
#[must_use]
pub fn pki_ready_for_fast(pki_dir: &Path) -> bool {
    let paths = PkiPaths::new(pki_dir);
    if !paths.root_cert().is_file() || !paths.intermediate_cert().is_file() {
        return false;
    }
    let Ok(Some(inventory)) = crate::pki::inventory::read_inventory(&paths) else {
        return false;
    };
    let now = i64::try_from(util::now_unix()).unwrap_or(i64::MAX);
    for entry in &inventory.certificates {
        if entry.revoked {
            continue;
        }
        let cert = paths.cert_path(&entry.name);
        let Ok(status) = inspect_certificate_file(&cert, &entry.name) else {
            return false;
        };
        if status.days_remaining(now) <= FAST_PKI_MIN_DAYS {
            return false;
        }
    }
    true
}

/// True when a `zstd` binary is available locally.
#[must_use]
pub fn zstd_available() -> bool {
    std::process::Command::new("zstd")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Compress one local file with `zstd -1 -T0` for delta upload.
pub fn compress_zstd(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let status = std::process::Command::new("zstd")
        .args(["-q", "-1", "-T0", "-f"])
        .arg(src)
        .arg("-o")
        .arg(dst)
        .status()
        .map_err(|error| format!("run zstd: {error}"))?;
    if !status.success() {
        return Err(format!("zstd exited with {status}"));
    }
    Ok(())
}

/// Package a local directory into a `zstd -1` tarball (fast migration-asset upload).
pub fn package_directory_zstd(dir: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let script = format!(
        "set -o pipefail; tar -C {dir} -cf - . | zstd -1 -T0 -q -f -o {out}",
        dir = shell_quote(&dir.to_string_lossy()),
        out = shell_quote(&dst.to_string_lossy()),
    );
    let status = std::process::Command::new("bash")
        .arg("-c")
        .arg(script)
        .status()
        .map_err(|error| format!("run tar/zstd: {error}"))?;
    if !status.success() {
        return Err(format!("tar/zstd exited with {status}"));
    }
    Ok(())
}

/// Hard-link unchanged binaries and `share/` from the current release into a fresh fast release.
#[must_use]
pub fn hardlink_base_script(release_root: &str) -> String {
    let rel = shell_quote(release_root);
    format!(
        "set -e\n\
         if [ ! -d {rel} ]; then\n  \
           install -d -m 0755 {rel} {rel}/bin {rel}/portals\n  \
           if [ -d /opt/pg/current/bin ]; then cp -aln /opt/pg/current/bin/. {rel}/bin/ 2>/dev/null || true; fi\n  \
           if [ -d /opt/pg/current/share ]; then cp -aln /opt/pg/current/share {rel}/share 2>/dev/null || true; fi\n\
         fi\n",
        rel = rel
    )
}

/// Remote unpack script for changed `.zst` binaries.
///
/// It **must** unlink the hard-linked target first: decompressing over the hard link would
/// mutate the inode shared with the previous (possibly running) release.
#[must_use]
pub fn binary_unpack_script(release_root: &str, binaries: &[String]) -> String {
    let mut script = String::from("set -e\n");
    for bin in binaries {
        let path = shell_quote(&format!("{release_root}/bin/{bin}"));
        let upload = shell_quote(&format!("{release_root}/.upload/{bin}.zst"));
        script.push_str(&format!(
            "rm -f {path}\n\
             zstd -d -f --rm {upload} -o {path}\n\
             chmod 0755 {path}\n\
             chown root:root {path}\n",
        ));
    }
    script.push_str(&format!(
        "rmdir {} 2>/dev/null || true\n",
        shell_quote(&format!("{release_root}/.upload"))
    ));
    script
}

/// Direct parallel activation: flip per-service and optionally the global current link, write the
/// fast marker, then restart all changed units in one systemd invocation per host.
#[must_use]
pub fn activation_script(
    release_root: &str,
    service_links: &[String],
    switch_global: bool,
    restart_units: &[String],
    marker_json: &str,
) -> String {
    let rel = shell_quote(release_root);
    let mut script = String::from("set -e\n");
    for service in service_links {
        let dir = shell_quote(&format!("/opt/pg/services/{service}"));
        let link = shell_quote(&format!("/opt/pg/services/{service}/current"));
        script.push_str(&format!("install -d -m 0755 {dir}\nln -sfn {rel} {link}\n",));
    }
    if switch_global {
        script.push_str(&format!("ln -sfn {rel} /opt/pg/current\n"));
    }
    script.push_str(&format!(
        "cat <<'PGCTL_FAST_MARKER' > {rel}/{marker}\n{json}\nPGCTL_FAST_MARKER\nchmod 0644 {rel}/{marker}\n",
        rel = rel,
        marker = FAST_MARKER_FILE,
        json = marker_json.trim_end(),
    ));
    if !restart_units.is_empty() {
        let units = restart_units
            .iter()
            .map(|unit| shell_quote(unit))
            .collect::<Vec<_>>()
            .join(" ");
        script.push_str(&format!("systemctl restart {units}\n"));
    }
    script
}

/// Idempotent service-install fingerprint (unit + non-secret env + credential ids + account).
#[must_use]
pub fn install_hash(
    unit: &str,
    config_env: &str,
    credential_ids: &[String],
    credentials_digest: &str,
    user: Option<&str>,
    metrics_bind: Option<&str>,
) -> String {
    let payload = serde_json::json!({
        "unit": unit,
        "config_env": config_env,
        "credentials": credential_ids,
        "credentials_digest": credentials_digest,
        "user": user,
        "metrics_bind": metrics_bind,
    });
    util::sha256_bytes(payload.to_string().as_bytes())
}

/// Path of the service-install hash cache.
#[must_use]
pub fn install_hash_cache_path(state_root: &Path) -> PathBuf {
    state_root.join("service-install-hashes.json")
}

/// Load `service -> fingerprint`.
#[must_use]
pub fn load_install_hashes(path: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Save `service -> fingerprint` atomically (0600).
pub fn save_install_hashes(path: &Path, hashes: &BTreeMap<String, String>) -> Result<(), String> {
    let text = util::json_pretty(hashes).map_err(|error| error.to_string())?;
    util::write_atomic(path, text.as_bytes(), 0o600)
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Remote portal unpack + symlink flip script.
#[must_use]
pub fn portal_unpack_script(
    release_dir: &str,
    unpack_dir: &str,
    remote_tar: &str,
    archive_sha256: Option<&str>,
    current_link: &str,
    prune_dir: &str,
    prune_from: usize,
) -> String {
    let mut script = format!(
        "set -e\n\
         rm -rf {unpack}\n\
         install -d -m 0755 {unpack}\n\
         tar --zstd -xf {tar} -C {unpack}\n\
         rm -f {tar}\n",
        unpack = shell_quote(unpack_dir),
        tar = shell_quote(remote_tar),
    );
    if let Some(sha) = archive_sha256 {
        script.push_str(&format!(
            "printf '%s\\n' {sha} > {marker}\n\
             printf '%s\\n' {sha} > {legacy}\n",
            sha = shell_quote(sha),
            marker = shell_quote(&format!("{release_dir}/.source.sha256")),
            legacy = shell_quote(&format!("{release_dir}/.portal.sha256")),
        ));
    }
    script.push_str(&format!(
        "if [ -d {cur} ] && [ ! -L {cur} ]; then rm -rf {cur}; fi\n\
         ln -sfn {rel_dir} {cur}\n\
         ls -1dt {dir}/*/ 2>/dev/null | tail -n +{prune_from} | xargs -r rm -rf\n",
        cur = shell_quote(current_link),
        rel_dir = shell_quote(release_dir),
        dir = shell_quote(prune_dir),
    ));
    script
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_parse_reads_every_section() {
        let stdout = "PGCTL_PROBE_BEGIN\n\
PGCTL_RELEASE /opt/pg/releases/v1-abc\n\
PGCTL_FAST true\n\
BIN core-rs deadbeef\n\
BIN admin-edge cafebabe\n\
MIG core aaaa\n\
MIG audit bbbb\n\
PORTAL admin cccc\n\
UNIT pg-core-back dddd\n\
ENV pg-core-back eeee\n\
ACTIVE pg-core-back active\n\
PGCTL_STATE_BEGIN\n{\n  \"schema\": 1,\n  \"deploy_name\": \"dev\",\n  \"last_plan_fingerprint\": \"v1\",\n  \"current_release\": \"v1\",\n  \"previous_release\": null,\n  \"bootstrapped_at_unix\": 123,\n  \"completed_stages\": [],\n  \"in_progress_run_id\": null\n}\nPGCTL_STATE_END\nPGCTL_PROBE_END\n";
        let probe = parse_probe(stdout);
        assert_eq!(probe.release.as_deref(), Some("/opt/pg/releases/v1-abc"));
        assert_eq!(probe.unit_active.get("pg-core-back"), Some(&true));
        assert!(probe.fast_marker);
        assert_eq!(
            probe.bin_hashes.get("core-rs").map(String::as_str),
            Some("deadbeef")
        );
        assert_eq!(
            probe.migration_hashes.get("audit").map(String::as_str),
            Some("bbbb")
        );
        assert_eq!(
            probe.portal_hashes.get("admin").map(String::as_str),
            Some("cccc")
        );
        assert_eq!(
            probe.unit_hashes.get("pg-core-back").map(String::as_str),
            Some("dddd")
        );
        assert_eq!(
            probe.env_hashes.get("pg-core-back").map(String::as_str),
            Some("eeee")
        );
        assert_eq!(
            probe.state.as_ref().map(|s| s.bootstrapped_at_unix),
            Some(123)
        );
    }

    #[test]
    fn probe_parse_tolerates_missing_pieces() {
        let probe = parse_probe(
            "PGCTL_PROBE_BEGIN\nPGCTL_RELEASE none\nPGCTL_FAST false\nPGCTL_PROBE_END\n",
        );
        assert!(probe.state.is_none());
        assert!(probe.release.is_none());
        assert!(!probe.fast_marker);
        assert!(probe.bin_hashes.is_empty());
    }

    #[test]
    fn probe_script_embeds_quoted_units_and_ca() {
        let script = probe_script(
            &[("pg-core-back".to_owned(), "pg-core-back".to_owned())],
            Some("pg-core-back"),
        );
        assert!(script.contains("sha256sum"));
        assert!(script.contains("/etc/systemd/system/pg-core-back.service"));
        assert!(script.contains("/etc/pg/pg-core-back/config.env"));
        assert!(script.contains("/etc/pg/credentials/pg-core-back/internal-ca.crt"));
        assert!(script.contains("PGCTL_STATE_BEGIN"));
    }

    #[test]
    fn probe_ca_extracts_pem() {
        let stdout = "PGCTL_CA_BEGIN\n-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\nPGCTL_CA_END\n";
        assert_eq!(
            parse_probe_ca(stdout).as_deref(),
            Some("-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----")
        );
        assert!(parse_probe_ca("no ca here").is_none());
    }

    #[test]
    fn hardlink_script_copies_shared_trees_only_once() {
        let script = hardlink_base_script("/opt/pg/releases/fast-abc-1");
        assert!(script.contains("cp -aln /opt/pg/current/bin/."));
        assert!(script.contains("cp -aln /opt/pg/current/share"));
        assert!(script.contains("if [ ! -d"));
    }

    #[test]
    fn unpack_script_unlinks_before_decompressing() {
        let script = binary_unpack_script(
            "/opt/pg/releases/fast-abc-1",
            &["core-rs".to_owned(), "admin-edge".to_owned()],
        );
        let core_unlink = script
            .find("rm -f '/opt/pg/releases/fast-abc-1/bin/core-rs'")
            .expect("unlink");
        let core_unpack = script.find("zstd -d").expect("unpack");
        assert!(core_unlink < core_unpack);
        assert!(script.contains("rmdir '/opt/pg/releases/fast-abc-1/.upload'"));
    }

    #[test]
    fn activation_switches_global_only_when_requested() {
        let marker = "{\"schema\":1}";
        let with_global = activation_script(
            "/opt/pg/releases/fast-abc-1",
            &["pg-core-back".to_owned()],
            true,
            &["pg-core-back".to_owned()],
            marker,
        );
        assert!(with_global.contains("ln -sfn '/opt/pg/releases/fast-abc-1' /opt/pg/current"));
        assert!(with_global.contains("systemctl restart 'pg-core-back'"));
        assert!(with_global.contains(".fast-deploy.json"));

        let edge_only = activation_script(
            "/opt/pg/releases/fast-abc-1",
            &["pg-admin-back".to_owned()],
            false,
            &["pg-admin-back".to_owned()],
            marker,
        );
        assert!(!edge_only.contains("/opt/pg/current'"));
        assert!(edge_only.contains("/opt/pg/services/pg-admin-back/current"));
    }

    #[test]
    fn activation_with_no_units_still_writes_the_marker() {
        let script = activation_script("/r", &[], false, &[], "{}");
        assert!(script.contains("PGCTL_FAST_MARKER"));
        assert!(!script.contains("systemctl restart"));
    }

    #[test]
    fn install_hash_is_stable_and_sensitive() {
        let a = install_hash(
            "unit",
            "A=1",
            &["tls-ca".to_owned()],
            "digest",
            Some("user"),
            None,
        );
        let b = install_hash(
            "unit",
            "A=1",
            &["tls-ca".to_owned()],
            "digest",
            Some("user"),
            None,
        );
        let c = install_hash(
            "unit",
            "A=2",
            &["tls-ca".to_owned()],
            "digest",
            Some("user"),
            None,
        );
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn portal_unpack_script_writes_source_sha_and_flips_current() {
        let script = portal_unpack_script(
            "/var/www/pg-admin/releases/fast-abc-1",
            "/var/www/pg-admin/releases/fast-abc-1/admin-front/dist",
            "/opt/pg/releases/fast-abc-1/portals/admin.tar.zst",
            Some("abc123"),
            "/var/www/pg-admin/current",
            "/var/www/pg-admin/releases",
            3,
        );
        assert!(script.contains("tar --zstd -xf"));
        assert!(script.contains("/var/www/pg-admin/releases/fast-abc-1/admin-front/dist"));
        assert!(script.contains(".source.sha256"));
        assert!(script.contains("abc123"));
        assert!(script.contains(
            "ln -sfn '/var/www/pg-admin/releases/fast-abc-1' '/var/www/pg-admin/current'"
        ));
        assert!(script.contains("'/var/www/pg-admin/releases'/*/"));
        assert!(!script.contains("releases/*/'"));
        assert!(script.contains("tail -n +3"));
    }

    #[test]
    fn telemetry_cache_round_trips_and_expires() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = telemetry_cache_path(dir.path(), "app-1");
        let tel = HostTelemetry {
            host: "app-1".to_owned(),
            arch: "x86_64".to_owned(),
            ..HostTelemetry::default()
        };
        write_telemetry_cache(&path, &tel).expect("write");
        assert_eq!(load_cached_telemetry(&path, util::now_unix()), Some(tel));
        assert!(
            load_cached_telemetry(&path, util::now_unix() + TELEMETRY_CACHE_MAX_AGE_SECS + 1)
                .is_none()
        );
    }

    #[test]
    fn pki_readiness_requires_material() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(!pki_ready_for_fast(dir.path()));
    }

    #[test]
    fn install_hash_cache_round_trips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = install_hash_cache_path(dir.path());
        let mut hashes = BTreeMap::new();
        hashes.insert("pg-core-back".to_owned(), "abc".to_owned());
        save_install_hashes(&path, &hashes).expect("save");
        assert_eq!(load_install_hashes(&path), hashes);
        assert!(load_install_hashes(&dir.path().join("missing")).is_empty());
    }
}
