//! SSH runner: host-key pinning, sudo over stdin, uploads with SHA-256 verification, timeouts,
//! redaction and a per-host lock (chapter 7 §5, D1-T03).
//!
//! Real connections use russh; tests use a scripted transport. Local mode (`local://` or
//! `ssh_user = "local"`) runs through the same command shape, so nothing in the runner branches on
//! the transport.

#![forbid(unsafe_code)]
// The transport/runner surface is deliberately broader than the commands that use it today:
// D2/D3 reuse `read`, `server_key` and `run_checked`, and the tests exercise them directly.
#![allow(dead_code)]

pub mod local;
pub mod pool;
pub mod russh_client;
pub mod transport;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use pg_deploy_config::{Host, KnownHostsPolicy};
use sha2::{Digest, Sha256};

pub use local::LocalTransport;
pub use russh_client::RusshTransport;
pub use transport::{CommandOutput, CommandSpec, HostKey, Transport, TransportError};

use crate::util;
use transport::shell_quote;

/// True when `address` refers to this control host itself (loopback or a local NIC IP).
#[must_use]
pub fn is_local_host(address: &str) -> bool {
    let trimmed = address.trim();
    if trimmed.starts_with("local://") {
        return true;
    }
    let trimmed = trimmed.trim_matches(['[', ']']);
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        if ip.is_loopback() {
            return true;
        }
        return local_interface_ips().contains(&ip);
    }
    if let Ok(host_str) = std::fs::read_to_string("/etc/hostname") {
        let host_str = host_str.trim();
        if !host_str.is_empty() && host_str.eq_ignore_ascii_case(trimmed) {
            return true;
        }
    }
    false
}

fn local_interface_ips() -> BTreeSet<IpAddr> {
    let mut set = BTreeSet::new();
    if let Ok(addrs) = nix::ifaddrs::getifaddrs() {
        for ifaddr in addrs {
            if let Some(storage) = ifaddr.address {
                if let Some(v4) = storage.as_sockaddr_in() {
                    set.insert(IpAddr::V4(v4.ip()));
                } else if let Some(v6) = storage.as_sockaddr_in6() {
                    set.insert(IpAddr::V6(v6.ip()));
                }
            }
        }
    }
    set
}

/// A host `pgctl` can connect to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshTarget {
    /// Node id.
    pub name: String,
    /// SSH address, or `local://` for the local machine.
    pub address: String,
    /// SSH port.
    pub port: u16,
    /// SSH account.
    pub user: String,
    /// Private key path (never a key value).
    pub key_path: Option<PathBuf>,
    /// Reference to the sudo password (`secret:<name>`), resolved by the caller.
    pub sudo_reference: Option<String>,
}

impl SshTarget {
    /// Build from a `pgctl.toml` host.
    #[must_use]
    pub fn from_host(host: &Host) -> Self {
        Self {
            name: host.name.clone(),
            address: host.address.clone(),
            port: host.ssh_port,
            user: host.ssh_user.clone(),
            key_path: host.ssh_key.as_ref().map(PathBuf::from),
            sudo_reference: host.sudo_password.clone(),
        }
    }

    #[must_use]
    pub fn is_local(&self) -> bool {
        self.address.starts_with("local://") || self.user == "local"
    }

    /// Address without the `local://` scheme.
    #[must_use]
    pub fn connect_address(&self) -> &str {
        self.address
            .strip_prefix("local://")
            .unwrap_or(&self.address)
    }

    /// `host:port` key of the known-hosts file (`local:<name>` for the local machine).
    #[must_use]
    pub fn endpoint(&self) -> String {
        if self.is_local() {
            return format!("local:{}", self.name);
        }
        format!("{}:{}", self.connect_address(), self.port)
    }
}

/// Pinned host keys: one `host:port SHA256:...` line per host.
#[derive(Debug, Clone)]
pub struct KnownHosts {
    path: PathBuf,
    entries: BTreeMap<String, String>,
}

impl KnownHosts {
    /// Load a known-hosts file; a missing file is an empty store.
    pub fn load(path: &Path) -> Result<Self, TransportError> {
        let mut entries = BTreeMap::new();
        match std::fs::read_to_string(path) {
            Ok(text) => {
                for (index, line) in text.lines().enumerate() {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let mut parts = line.split_whitespace();
                    let (Some(endpoint), Some(fingerprint)) = (parts.next(), parts.next()) else {
                        return Err(TransportError::io(
                            format!("{}:{}", path.display(), index + 1),
                            std::io::Error::other("expected 'host:port SHA256:...'"),
                        ));
                    };
                    entries.insert(endpoint.to_owned(), fingerprint.to_owned());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(TransportError::io(path.display(), error)),
        }
        Ok(Self {
            path: path.to_path_buf(),
            entries,
        })
    }

    /// Pinned fingerprint of an endpoint.
    #[must_use]
    pub fn fingerprint(&self, endpoint: &str) -> Option<&str> {
        self.entries.get(endpoint).map(String::as_str)
    }

    /// Pin a fingerprint.
    pub fn insert(&mut self, endpoint: impl Into<String>, fingerprint: impl Into<String>) {
        self.entries.insert(endpoint.into(), fingerprint.into());
    }

    /// Remove a pinned fingerprint, returning the removed value if present.
    pub fn remove(&mut self, endpoint: &str) -> Option<String> {
        self.entries.remove(endpoint)
    }

    /// Save (0600, atomic). The header lists the format.
    pub fn save(&self) -> Result<(), TransportError> {
        let mut text = String::from("# pgctl known hosts: <host>:<port> <SHA256 fingerprint>\n");
        for (endpoint, fingerprint) in &self.entries {
            text.push_str(endpoint);
            text.push(' ');
            text.push_str(fingerprint);
            text.push('\n');
        }
        util::write_atomic(&self.path, text.as_bytes(), 0o600)
            .map_err(|error| TransportError::io(self.path.display(), error))
    }
}

/// Exclusive per-host lock (`flock`), released when dropped.
#[derive(Debug)]
pub struct HostLock {
    _lock: nix::fcntl::Flock<std::fs::File>,
}

impl HostLock {
    /// Acquire the lock or fail with [`TransportError::Locked`].
    pub fn acquire(directory: &Path, host: &str) -> Result<Self, TransportError> {
        std::fs::create_dir_all(directory)
            .map_err(|error| TransportError::io(directory.display(), error))?;
        let path = directory.join(format!("{}.lock", util::sanitize_component(host)));
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|error| TransportError::io(path.display(), error))?;
        let lock = nix::fcntl::Flock::lock(file, nix::fcntl::FlockArg::LockExclusiveNonblock)
            .map_err(|_| TransportError::Locked(host.to_owned()))?;
        Ok(Self { _lock: lock })
    }
}

/// Replaces registered secrets in any text that leaves the runner.
#[derive(Debug, Clone, Default)]
pub struct Redactor {
    secrets: Vec<String>,
}

impl Redactor {
    #[must_use]
    pub fn new<I: IntoIterator<Item = String>>(secrets: I) -> Self {
        let mut secrets: Vec<String> = secrets
            .into_iter()
            .filter(|secret| !secret.is_empty())
            .collect();
        // Longest first so a secret that contains another is fully masked.
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        secrets.dedup();
        Self { secrets }
    }

    #[must_use]
    pub fn redact(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for secret in &self.secrets {
            out = out.replace(secret.as_str(), "***");
        }
        crate::redact::redact_line(&out)
    }
}

/// A connected runner bound to one host.
pub struct RemoteRunner {
    transport: Box<dyn Transport>,
    redactor: Redactor,
    sudo_password: Option<String>,
    default_timeout: Duration,
}

impl RemoteRunner {
    /// Connect. The pinned fingerprint comes from `known_hosts`; an unknown host is refused unless
    /// `allow_unpinned` (enrolment only).
    pub fn connect(
        target: &SshTarget,
        known_hosts: &KnownHosts,
        sudo_password: Option<String>,
        allow_unpinned: bool,
    ) -> Result<Self, TransportError> {
        let transport: Box<dyn Transport> = if target.is_local() {
            Box::new(LocalTransport::new())
        } else {
            let expected = known_hosts
                .fingerprint(&target.endpoint())
                .map(str::to_owned);
            Box::new(RusshTransport::connect(target, expected, allow_unpinned)?)
        };
        let redactor = Redactor::new(sudo_password.clone());
        Ok(Self {
            transport,
            redactor,
            sudo_password,
            default_timeout: Duration::from_secs(15 * 60),
        })
    }

    /// Connect using a single bounded handshake attempt with strict host-key pinning and no retry
    /// backoff sleeps. Used to verify a new SSH session succeeds after a firewall change before
    /// cancelling the auto-revert timer.
    pub fn connect_once(
        target: &SshTarget,
        known_hosts: &KnownHosts,
        sudo_password: Option<String>,
        timeout: Duration,
    ) -> Result<Self, TransportError> {
        let transport: Box<dyn Transport> = if target.is_local() {
            Box::new(LocalTransport::new())
        } else {
            let expected = known_hosts
                .fingerprint(&target.endpoint())
                .map(str::to_owned);
            Box::new(RusshTransport::connect_once(
                target, expected, false, timeout,
            )?)
        };
        let redactor = Redactor::new(sudo_password.clone());
        Ok(Self {
            transport,
            redactor,
            sudo_password,
            default_timeout: Duration::from_secs(15 * 60),
        })
    }

    /// Connect using an explicit [`KnownHostsPolicy`] (`strict`, `prompt`, `tofu`).
    ///
    /// On `tofu` or accepted `prompt` for an unpinned host, the server fingerprint is written back to
    /// `known_hosts` with mode 0600. A mismatched fingerprint ALWAYS fails, regardless of policy.
    pub fn connect_with_policy<F>(
        target: &SshTarget,
        known_hosts: &mut KnownHosts,
        policy: KnownHostsPolicy,
        sudo_password: Option<String>,
        prompt_confirm: F,
    ) -> Result<Self, TransportError>
    where
        F: FnOnce(&HostKey, &str) -> bool,
    {
        if target.is_local() {
            return Self::connect(target, known_hosts, sudo_password, false);
        }
        let endpoint = target.endpoint();
        if known_hosts.fingerprint(&endpoint).is_some() || policy == KnownHostsPolicy::Strict {
            return Self::connect(target, known_hosts, sudo_password, false);
        }
        let mut runner = Self::connect(target, known_hosts, sudo_password, true)?;
        let key = runner.server_key()?;
        let accept = match policy {
            KnownHostsPolicy::Tofu => true,
            KnownHostsPolicy::Prompt => prompt_confirm(&key, &endpoint),
            KnownHostsPolicy::Strict => false,
        };
        if !accept {
            let _ = runner.close();
            return Err(TransportError::HostKeyUnknown {
                fingerprint: key.fingerprint,
            });
        }
        known_hosts.insert(endpoint, key.fingerprint);
        known_hosts.save()?;
        Ok(runner)
    }

    #[cfg(test)]
    pub(crate) fn from_transport(
        transport: Box<dyn Transport>,
        sudo_password: Option<String>,
    ) -> Self {
        let redactor = Redactor::new(sudo_password.clone());
        Self {
            transport,
            redactor,
            sudo_password,
            default_timeout: Duration::from_secs(60),
        }
    }

    /// Run a plain (non-sudo) bash script.
    pub fn run_script(
        &mut self,
        script: &str,
        timeout: Duration,
    ) -> Result<CommandOutput, TransportError> {
        let spec = CommandSpec::new(
            "bash",
            vec![
                "-euo".to_owned(),
                "pipefail".to_owned(),
                "-c".to_owned(),
                script.to_owned(),
            ],
            timeout,
        );
        self.transport.run(&spec)
    }

    /// Run a bash script through sudo. The password (when configured) is the first stdin line.
    pub fn run_privileged(
        &mut self,
        script: &str,
        timeout: Duration,
    ) -> Result<CommandOutput, TransportError> {
        self.run_privileged_with(script, timeout, &[])
    }

    /// Run a privileged script with extra bytes on stdin (after the sudo password), for values
    /// that must never appear in argv (connection strings, passwords).
    pub fn run_privileged_with_stdin(
        &mut self,
        script: &str,
        timeout: Duration,
        stdin: &[u8],
    ) -> Result<CommandOutput, TransportError> {
        self.run_privileged_with(script, timeout, stdin)
    }

    fn run_privileged_with(
        &mut self,
        script: &str,
        timeout: Duration,
        extra_stdin: &[u8],
    ) -> Result<CommandOutput, TransportError> {
        let mut stdin = Vec::new();
        let spec = if let Some(password) = &self.sudo_password {
            stdin.extend_from_slice(password.as_bytes());
            stdin.push(b'\n');
            CommandSpec::new(
                "sudo",
                vec![
                    // Force sudo to consume the password line from stdin even when a timestamp
                    // is cached for this user/session. Without `-k`, a cached sudo skips reading
                    // the password and the line is prepended to uploaded file content.
                    "-k".to_owned(),
                    "-S".to_owned(),
                    "-p".to_owned(),
                    String::new(),
                    "--".to_owned(),
                    "bash".to_owned(),
                    "-euo".to_owned(),
                    "pipefail".to_owned(),
                    "-c".to_owned(),
                    script.to_owned(),
                ],
                timeout,
            )
        } else {
            CommandSpec::new(
                "sudo",
                vec![
                    "-n".to_owned(),
                    "--".to_owned(),
                    "bash".to_owned(),
                    "-euo".to_owned(),
                    "pipefail".to_owned(),
                    "-c".to_owned(),
                    script.to_owned(),
                ],
                timeout,
            )
        };
        stdin.extend_from_slice(extra_stdin);
        let spec = if stdin.is_empty() {
            spec
        } else {
            spec.with_stdin(stdin)
        };
        self.transport.run(&spec)
    }

    /// Run a script and fail on a non-zero exit, returning redacted stdout.
    pub fn run_checked(
        &mut self,
        script: &str,
        timeout: Duration,
    ) -> Result<String, TransportError> {
        let output = self.run_script(script, timeout)?;
        self.checked(output)
    }

    /// Run a privileged script and fail on a non-zero exit, returning redacted stdout.
    pub fn run_privileged_checked(
        &mut self,
        script: &str,
        timeout: Duration,
    ) -> Result<String, TransportError> {
        let output = self.run_privileged(script, self.default_timeout.max(timeout))?;
        self.checked(output)
    }

    fn checked(&self, output: CommandOutput) -> Result<String, TransportError> {
        if !output.success() {
            return Err(TransportError::Command {
                status: output.status,
                stderr: self
                    .redactor
                    .redact(String::from_utf8_lossy(&output.stderr).trim_end()),
            });
        }
        Ok(self
            .redactor
            .redact(String::from_utf8_lossy(&output.stdout).trim_end()))
    }

    /// Upload bytes to a remote absolute path, automatically chunking large payloads (> 8 MiB)
    /// and verifying the remote SHA-256 digest.
    pub fn upload(&mut self, remote: &str, mode: u32, data: &[u8]) -> Result<(), TransportError> {
        const SINGLE_SHOT_CAP: usize = 8 * 1024 * 1024;
        if data.len() > SINGLE_SHOT_CAP {
            return self.upload_chunked_slice(remote, mode, data, SINGLE_SHOT_CAP);
        }
        let expected = util::sha256_bytes(data);
        let temp = format!("{remote}.pgctl-{}-tmp", std::process::id());
        let script = format!(
            "umask 077; mkdir -p -- \"$(dirname -- {remote_q})\" && install -m {mode:04o} /dev/stdin {temp_q} && mv {temp_q} {remote_q}",
            temp_q = shell_quote(&temp),
            remote_q = shell_quote(remote),
        );
        let output = self.run_privileged_with(&script, self.default_timeout, data)?;
        if !output.success() {
            return Err(TransportError::Command {
                status: output.status,
                stderr: self
                    .redactor
                    .redact(String::from_utf8_lossy(&output.stderr).trim_end()),
            });
        }
        self.verify_remote_sha256(remote, &expected)
    }

    fn upload_chunked_slice(
        &mut self,
        remote: &str,
        mode: u32,
        data: &[u8],
        chunk_bytes: usize,
    ) -> Result<(), TransportError> {
        let expected = util::sha256_bytes(data);
        let temp = format!("{remote}.pgctl-{}-tmp", std::process::id());
        let init_script = format!(
            "umask 077; mkdir -p -- \"$(dirname -- {remote_q})\" && install -m {mode:04o} /dev/null {temp_q}",
            temp_q = shell_quote(&temp),
            remote_q = shell_quote(remote),
        );
        self.run_privileged_checked(&init_script, Duration::from_secs(60))?;
        let chunk_size = chunk_bytes.max(64 * 1024);
        for chunk in data.chunks(chunk_size) {
            let append_script = format!("cat >> {}", shell_quote(&temp));
            let output = self.run_privileged_with(&append_script, self.default_timeout, chunk)?;
            if !output.success() {
                let _ = self.run_privileged(
                    &format!("rm -f -- {}", shell_quote(&temp)),
                    Duration::from_secs(30),
                );
                return Err(TransportError::Command {
                    status: output.status,
                    stderr: self
                        .redactor
                        .redact(String::from_utf8_lossy(&output.stderr).trim_end()),
                });
            }
        }
        let finalize = format!("mv {} {}", shell_quote(&temp), shell_quote(remote));
        self.run_privileged_checked(&finalize, Duration::from_secs(60))?;
        self.verify_remote_sha256(remote, &expected)
    }

    /// Stream a local file in `chunk_bytes` pieces, skipping the transfer completely when the
    /// remote path already exists with a matching SHA-256 digest.
    ///
    /// Returns `Ok(true)` if the file was uploaded, or `Ok(false)` if already present and identical.
    pub fn upload_file_streamed(
        &mut self,
        local_path: &Path,
        remote: &str,
        mode: u32,
        chunk_bytes: usize,
    ) -> Result<bool, TransportError> {
        let mut file = std::fs::File::open(local_path)
            .map_err(|e| TransportError::io(local_path.display(), e))?;
        let mut hasher = Sha256::new();
        let mut hash_buf = vec![0u8; 256 * 1024];
        loop {
            let n = file
                .read(&mut hash_buf)
                .map_err(|e| TransportError::io(local_path.display(), e))?;
            if n == 0 {
                break;
            }
            hasher.update(&hash_buf[..n]);
        }
        let expected: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        // Check whether remote already matches expected SHA-256.
        let check_script = format!(
            "if [ -f {r} ]; then sha256sum -- {r}; fi",
            r = shell_quote(remote)
        );
        if let Ok(out) = self.run_privileged(&check_script, Duration::from_secs(30)) {
            if out.success() {
                let actual = String::from_utf8_lossy(&out.stdout);
                if actual.split_whitespace().next() == Some(expected.as_str()) {
                    return Ok(false);
                }
            }
        }

        drop(file);
        let chunk_size = chunk_bytes.max(64 * 1024);
        let mut chunk = vec![0u8; chunk_size];
        let chunk_timeout = self.default_timeout.max(Duration::from_secs(900));
        let mut last_error: Option<TransportError> = None;
        // A slow link can time out one chunk. Uploads are idempotent (the remote SHA is verified at
        // the end), so restart from a fresh temp file rather than appending a partially delivered
        // chunk twice. A fresh temp per attempt keeps a still-running `cat` from interleaving.
        for attempt in 0..3u8 {
            let temp = format!("{remote}.pgctl-{}-{attempt}-tmp", std::process::id());
            let init_script = format!(
                "umask 077; mkdir -p -- \"$(dirname -- {remote_q})\" && install -m {mode:04o} /dev/null {temp_q}",
                temp_q = shell_quote(&temp),
                remote_q = shell_quote(remote),
            );
            if let Err(error) = self.run_privileged_checked(&init_script, Duration::from_secs(60)) {
                last_error = Some(error);
                continue;
            }
            let mut file = std::fs::File::open(local_path)
                .map_err(|e| TransportError::io(local_path.display(), e))?;
            let mut failed = false;
            loop {
                let n = read_full_chunk(&mut file, &mut chunk)
                    .map_err(|e| TransportError::io(local_path.display(), e))?;
                if n == 0 {
                    break;
                }
                let append_script = format!("cat >> {}", shell_quote(&temp));
                match self.run_privileged_with(&append_script, chunk_timeout, &chunk[..n]) {
                    Ok(output) if output.success() => {}
                    Ok(output) => {
                        last_error = Some(TransportError::Command {
                            status: output.status,
                            stderr: self
                                .redactor
                                .redact(String::from_utf8_lossy(&output.stderr).trim_end()),
                        });
                        failed = true;
                        break;
                    }
                    Err(error) => {
                        last_error = Some(error);
                        failed = true;
                        break;
                    }
                }
            }
            if failed {
                let _ = self.run_privileged(
                    &format!("rm -f -- {}", shell_quote(&temp)),
                    Duration::from_secs(30),
                );
                continue;
            }
            let finalize = format!("mv {} {}", shell_quote(&temp), shell_quote(remote));
            if let Err(error) = self.run_privileged_checked(&finalize, Duration::from_secs(60)) {
                last_error = Some(error);
                continue;
            }
            match self.verify_remote_sha256(remote, &expected) {
                Ok(()) => return Ok(true),
                Err(error) => {
                    last_error = Some(error);
                    let _ = self.run_privileged(
                        &format!("rm -f -- {}", shell_quote(remote)),
                        Duration::from_secs(30),
                    );
                    continue;
                }
            }
        }
        Err(last_error.unwrap_or_else(|| TransportError::Command {
            status: -1,
            stderr: "upload failed after retries".to_owned(),
        }))
    }

    fn verify_remote_sha256(&mut self, remote: &str, expected: &str) -> Result<(), TransportError> {
        let remote_hash = self.run_privileged_checked(
            &format!("sha256sum -- {}", shell_quote(remote)),
            Duration::from_secs(120),
        )?;
        let actual = remote_hash.split_whitespace().next().unwrap_or_default();
        if actual != expected {
            return Err(TransportError::Command {
                status: 0,
                stderr: format!("upload hash mismatch for {remote}"),
            });
        }
        Ok(())
    }

    /// Read a remote file with a size cap.
    pub fn read(&mut self, remote: &str, max_bytes: usize) -> Result<Vec<u8>, TransportError> {
        self.transport.download(remote, max_bytes)
    }

    /// The server key (used by `hosts enrol`).
    pub fn server_key(&mut self) -> Result<HostKey, TransportError> {
        self.transport.server_key()
    }

    pub fn close(&mut self) -> Result<(), TransportError> {
        self.transport.close()
    }
}

/// Enrolment needs an out-of-band confirmation: `yes` (or a matching `expected`) pins the key.
pub fn enrol_with(
    transport: &mut dyn Transport,
    known_hosts: &mut KnownHosts,
    endpoint: &str,
    expected: Option<&str>,
    yes: bool,
) -> Result<HostKey, TransportError> {
    let key = transport.server_key()?;
    let (_, pinned) = reset_host_key_with(&key, known_hosts, endpoint, expected, yes)?;
    Ok(pinned)
}

/// Replace or pin an endpoint's host key after out-of-band confirmation (`--fingerprint` or `--yes`).
///
/// Returns `(previous_fingerprint, pinned_key)`.
pub fn reset_host_key_with(
    server_key: &HostKey,
    known_hosts: &mut KnownHosts,
    endpoint: &str,
    expected: Option<&str>,
    yes: bool,
) -> Result<(Option<String>, HostKey), TransportError> {
    let previous = known_hosts.fingerprint(endpoint).map(str::to_owned);
    if let Some(expected) = expected {
        if expected != server_key.fingerprint {
            return Err(TransportError::HostKeyMismatch {
                expected: expected.to_owned(),
                actual: server_key.fingerprint.clone(),
            });
        }
    } else if !yes {
        return Err(TransportError::HostKeyUnknown {
            fingerprint: server_key.fingerprint.clone(),
        });
    }
    known_hosts.insert(endpoint.to_owned(), server_key.fingerprint.clone());
    known_hosts.save()?;
    Ok((previous, server_key.clone()))
}

/// Context used to render copy-pasteable `pgctl hosts enrol|reset` remediation commands.
#[derive(Debug, Clone, Copy)]
pub struct HostKeyHintContext<'a> {
    /// Executable invocation string (e.g. `pgctl` or the invoked binary path).
    pub program: &'a str,
    /// `--env` or `--file`.
    pub source_flag: &'a str,
    /// Deployment `.env` or `pgctl.toml` path.
    pub source_path: &'a Path,
    /// Explicit/non-default `--known-hosts` path to include in the hint, when needed.
    pub known_hosts_path: Option<&'a Path>,
}

/// Return a copy-pasteable CLI program string matching the current `pgctl` invocation.
#[must_use]
pub fn host_key_cli_program() -> String {
    if let Some(arg0) = std::env::args().next() {
        let name = Path::new(&arg0)
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if name == "pgctl" {
            return arg0;
        }
    }
    "pgctl".to_owned()
}

/// Quote a CLI token only when it contains characters outside safe shell literals.
#[must_use]
pub fn format_cli_arg(value: &str) -> String {
    if !value.is_empty()
        && value.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/' | b':' | b'@' | b'=')
        })
    {
        value.to_owned()
    } else {
        shell_quote(value)
    }
}

/// Build the exact `pgctl hosts enrol|reset` command for a host-key error.
#[must_use]
pub fn format_host_key_command(
    subcommand: &str,
    ctx: &HostKeyHintContext<'_>,
    host_name: &str,
    extra_args: &[&str],
) -> String {
    let mut parts = vec![
        format_cli_arg(ctx.program),
        "hosts".to_owned(),
        subcommand.to_owned(),
        ctx.source_flag.to_owned(),
        format_cli_arg(&ctx.source_path.display().to_string()),
        "--host".to_owned(),
        format_cli_arg(host_name),
    ];
    if let Some(kh) = ctx.known_hosts_path {
        parts.push("--known-hosts".to_owned());
        parts.push(format_cli_arg(&kh.display().to_string()));
    }
    for arg in extra_args {
        parts.push(format_cli_arg(arg));
    }
    parts.join(" ")
}

/// Format an actionable out-of-band verification + exact command hint for host-key errors.
#[must_use]
pub fn format_host_key_remediation(
    error: &TransportError,
    ctx: &HostKeyHintContext<'_>,
    host_name: &str,
) -> Option<String> {
    match error {
        TransportError::HostKeyUnknown { fingerprint } => {
            let cmd =
                format_host_key_command("enrol", ctx, host_name, &["--fingerprint", fingerprint]);
            Some(format!(
                "confirm {fingerprint} on the host console (ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub), then run: {cmd}"
            ))
        }
        TransportError::HostKeyMismatch { actual, .. } => {
            let cmd = format_host_key_command("reset", ctx, host_name, &["--fingerprint", actual]);
            Some(format!(
                "if this host was reinstalled, confirm {actual} on the host console (ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub), then run: {cmd}"
            ))
        }
        _ => None,
    }
}

fn read_full_chunk(file: &mut std::fs::File, buf: &mut [u8]) -> Result<usize, std::io::Error> {
    let mut filled = 0usize;
    while filled < buf.len() {
        let n = file.read(&mut buf[filled..])?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    type CommandLog = std::sync::Arc<std::sync::Mutex<Vec<CommandSpec>>>;

    struct ScriptedTransport {
        outputs: VecDeque<CommandOutput>,
        log: CommandLog,
        key: Option<HostKey>,
    }

    impl ScriptedTransport {
        fn with_outputs(outputs: Vec<CommandOutput>, log: CommandLog) -> Self {
            Self {
                outputs: outputs.into(),
                log,
                key: Some(HostKey {
                    algorithm: "ssh-ed25519".to_owned(),
                    fingerprint: "SHA256:test".to_owned(),
                }),
            }
        }

        fn push(&mut self, status: i32, stdout: &str) {
            self.outputs.push_back(CommandOutput {
                status,
                stdout: stdout.as_bytes().to_vec(),
                stderr: Vec::new(),
            });
        }
    }

    impl Transport for ScriptedTransport {
        fn run(&mut self, command: &CommandSpec) -> Result<CommandOutput, TransportError> {
            if let Ok(mut log) = self.log.lock() {
                log.push(command.clone());
            }
            Ok(self.outputs.pop_front().unwrap_or(CommandOutput {
                status: 0,
                stdout: Vec::new(),
                stderr: Vec::new(),
            }))
        }

        fn download(
            &mut self,
            _remote: &str,
            _max_bytes: usize,
        ) -> Result<Vec<u8>, TransportError> {
            Ok(b"remote".to_vec())
        }

        fn server_key(&mut self) -> Result<HostKey, TransportError> {
            self.key
                .clone()
                .ok_or_else(|| TransportError::HostKeyUnknown {
                    fingerprint: "none".to_owned(),
                })
        }

        fn close(&mut self) -> Result<(), TransportError> {
            Ok(())
        }
    }

    fn scripted_runner(
        transport: ScriptedTransport,
        sudo: Option<&str>,
    ) -> (RemoteRunner, SshTarget) {
        let target = SshTarget {
            name: "core-1".to_owned(),
            address: "10.0.0.11".to_owned(),
            port: 22,
            user: "deploy".to_owned(),
            key_path: Some(PathBuf::from("/home/deploy/.ssh/id_ed25519")),
            sudo_reference: Some("secret:core_sudo".to_owned()),
        };
        let runner = RemoteRunner {
            transport: Box::new(transport),
            redactor: Redactor::new(sudo.map(str::to_owned)),
            sudo_password: sudo.map(str::to_owned),
            default_timeout: Duration::from_secs(5),
        };
        (runner, target)
    }

    #[test]
    fn sudo_password_goes_to_stdin_never_argv() {
        let log: CommandLog = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut transport =
            ScriptedTransport::with_outputs(Vec::new(), std::sync::Arc::clone(&log));
        transport.push(0, "ok");
        let (mut runner, _) = scripted_runner(transport, Some("S3cret!"));
        runner
            .run_privileged("systemctl is-active pg-core-back", Duration::from_secs(5))
            .expect("run");
        let commands = log.lock().expect("log");
        let command = &commands[0];
        assert_eq!(command.program, "sudo");
        assert!(command.args.contains(&"-S".to_owned()));
        assert!(!command.args.iter().any(|arg| arg.contains("S3cret")));
        assert_eq!(command.stdin.as_deref(), Some(b"S3cret!\n".as_slice()));
    }

    #[test]
    fn upload_verifies_the_remote_hash_and_masks_the_password() {
        let log: CommandLog = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut transport =
            ScriptedTransport::with_outputs(Vec::new(), std::sync::Arc::clone(&log));
        transport.push(0, "");
        transport.push(0, "abc123  /etc/pg/x\n");
        let (mut runner, _) = scripted_runner(transport, Some("pw"));
        // Wrong hash for the data: the runner must reject it.
        let error = runner
            .upload("/etc/pg/x", 0o600, b"payload")
            .expect_err("hash mismatch");
        assert!(matches!(error, TransportError::Command { .. }));
        assert!(error.to_string().contains("hash mismatch"));

        let log: CommandLog = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut transport =
            ScriptedTransport::with_outputs(Vec::new(), std::sync::Arc::clone(&log));
        let expected = util::sha256_bytes(b"payload");
        transport.push(0, "");
        transport.push(0, &format!("{expected}  /etc/pg/x\n"));
        let (mut runner, _) = scripted_runner(transport, Some("pw"));
        runner
            .upload("/etc/pg/x", 0o600, b"payload")
            .expect("upload");
        let commands = log.lock().expect("log");
        assert_eq!(commands.len(), 2);
        assert!(commands[0]
            .stdin
            .as_deref()
            .is_some_and(|stdin| stdin.starts_with(b"pw\n")));
        assert!(commands[0]
            .stdin
            .as_deref()
            .is_some_and(|stdin| stdin.ends_with(b"payload")));
        assert!(commands[0]
            .args
            .iter()
            .any(|arg| arg.contains("install -m 0600")));
        assert!(!commands[0].args.iter().any(|arg| arg.contains("pw\n")));
    }

    #[test]
    fn command_failures_are_redacted() {
        let log: CommandLog = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut transport = ScriptedTransport::with_outputs(Vec::new(), log);
        transport.push(1, "");
        // stderr carries the secret; the runner must mask it.
        transport.outputs[0].stderr = b"failed with S3cret!".to_vec();
        let (mut runner, _) = scripted_runner(transport, Some("S3cret!"));
        let error = runner
            .run_checked("true", Duration::from_secs(5))
            .expect_err("failure");
        let text = error.to_string();
        assert!(text.contains("***"), "{text}");
        assert!(!text.contains("S3cret!"), "{text}");
    }

    #[test]
    fn known_hosts_round_trip_and_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pgctl.known_hosts");
        let mut hosts = KnownHosts::load(&path).expect("load");
        assert!(hosts.fingerprint("10.0.0.11:22").is_none());
        hosts.insert("10.0.0.11:22", "SHA256:abc");
        hosts.save().expect("save");
        let loaded = KnownHosts::load(&path).expect("reload");
        assert_eq!(loaded.fingerprint("10.0.0.11:22"), Some("SHA256:abc"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn enrolment_requires_confirmation_or_a_matching_fingerprint() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("known_hosts");
        let mut hosts = KnownHosts::load(&path).expect("load");
        let log: CommandLog = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut transport = ScriptedTransport::with_outputs(Vec::new(), log);
        let error =
            enrol_with(&mut transport, &mut hosts, "h:22", None, false).expect_err("confirm");
        assert!(matches!(error, TransportError::HostKeyUnknown { .. }));
        assert!(hosts.fingerprint("h:22").is_none());

        let error = enrol_with(
            &mut transport,
            &mut hosts,
            "h:22",
            Some("SHA256:other"),
            true,
        )
        .expect_err("mismatch");
        assert!(matches!(error, TransportError::HostKeyMismatch { .. }));

        let key = enrol_with(&mut transport, &mut hosts, "h:22", None, true).expect("enrol");
        assert_eq!(key.fingerprint, "SHA256:test");
        assert_eq!(hosts.fingerprint("h:22"), Some("SHA256:test"));
        assert!(path.is_file());
    }

    #[test]
    fn known_hosts_remove_and_reset_require_confirmation() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("known_hosts");
        let mut hosts = KnownHosts::load(&path).expect("load");
        hosts.insert("10.0.0.5:22", "SHA256:old");
        hosts.save().expect("save");

        let new_key = HostKey {
            algorithm: "ssh-ed25519".to_owned(),
            fingerprint: "SHA256:new".to_owned(),
        };
        let err = reset_host_key_with(&new_key, &mut hosts, "10.0.0.5:22", None, false)
            .expect_err("must require confirmation");
        assert!(matches!(err, TransportError::HostKeyUnknown { .. }));
        assert_eq!(hosts.fingerprint("10.0.0.5:22"), Some("SHA256:old"));

        let err = reset_host_key_with(
            &new_key,
            &mut hosts,
            "10.0.0.5:22",
            Some("SHA256:wrong"),
            true,
        )
        .expect_err("wrong fingerprint must fail");
        assert!(matches!(err, TransportError::HostKeyMismatch { .. }));
        assert_eq!(hosts.fingerprint("10.0.0.5:22"), Some("SHA256:old"));

        let (prev, pinned) = reset_host_key_with(
            &new_key,
            &mut hosts,
            "10.0.0.5:22",
            Some("SHA256:new"),
            false,
        )
        .expect("matching fingerprint replaces pin");
        assert_eq!(prev.as_deref(), Some("SHA256:old"));
        assert_eq!(pinned.fingerprint, "SHA256:new");
        assert_eq!(
            KnownHosts::load(&path)
                .expect("reload")
                .fingerprint("10.0.0.5:22"),
            Some("SHA256:new")
        );

        assert_eq!(hosts.remove("10.0.0.5:22").as_deref(), Some("SHA256:new"));
        assert!(hosts.remove("10.0.0.5:22").is_none());
        hosts.save().expect("save after remove");
        assert!(KnownHosts::load(&path)
            .expect("reload")
            .fingerprint("10.0.0.5:22")
            .is_none());
    }

    #[test]
    fn host_key_remediation_formats_full_enrol_and_reset_commands() {
        let env_path = Path::new("./deploy/deploy.102-203-203-96.env");
        let custom_kh = Path::new("/tmp/my state/known_hosts");
        let ctx = HostKeyHintContext {
            program: "/opt/bin/pgctl",
            source_flag: "--env",
            source_path: env_path,
            known_hosts_path: Some(custom_kh),
        };
        let unknown = TransportError::HostKeyUnknown {
            fingerprint: "SHA256:abc".to_owned(),
        };
        let unknown_hint = format_host_key_remediation(&unknown, &ctx, "node-1").expect("hint");
        assert!(unknown_hint.contains(
            "/opt/bin/pgctl hosts enrol --env ./deploy/deploy.102-203-203-96.env --host node-1 --known-hosts '/tmp/my state/known_hosts' --fingerprint SHA256:abc"
        ));

        let mismatch = TransportError::HostKeyMismatch {
            expected: "SHA256:old".to_owned(),
            actual: "SHA256:new".to_owned(),
        };
        let default_ctx = HostKeyHintContext {
            program: "pgctl",
            source_flag: "--file",
            source_path: Path::new("pgctl.toml"),
            known_hosts_path: None,
        };
        let mismatch_hint =
            format_host_key_remediation(&mismatch, &default_ctx, "node-1").expect("hint");
        assert!(mismatch_hint.contains(
            "pgctl hosts reset --file pgctl.toml --host node-1 --fingerprint SHA256:new"
        ));

        assert!(format_host_key_remediation(
            &TransportError::Authentication("rejected".to_owned()),
            &default_ctx,
            "node-1"
        )
        .is_none());
    }

    #[test]
    fn the_per_host_lock_is_exclusive() {
        let dir = tempfile::tempdir().expect("tempdir");
        let first = HostLock::acquire(dir.path(), "core-1").expect("first");
        let error = HostLock::acquire(dir.path(), "core-1").expect_err("second");
        assert!(matches!(error, TransportError::Locked(_)));
        drop(first);
        let _third = HostLock::acquire(dir.path(), "core-1").expect("third");
        assert!(dir.path().join("core-1.lock").is_file());
    }

    /// A real `sshd` on loopback: key pinning, authentication and command execution through the
    /// russh transport (D1-T03, the historical compatibility note). No container is required; a CI container can set the
    /// same variable and run the test unchanged.
    ///
    /// Enable with `PGCTL_LAB_SSHD=1 cargo test --bin pgctl ssh::tests::a_real_sshd -- --nocapture`.
    /// It is skipped (not failed) when the flag, `sshd` or `ssh-keygen` is absent, so the regular
    /// suite stays hermetic.
    #[test]
    fn a_real_sshd_pins_its_key_and_runs_a_command() {
        if std::env::var("PGCTL_LAB_SSHD").as_deref() != Ok("1") {
            eprintln!("PGCTL_LAB_SSHD=1 not set; skipping the sshd lab");
            return;
        }
        let sshd = std::process::Command::new("sshd").arg("-h").output();
        if sshd.is_err() {
            eprintln!("sshd is not installed; skipping the sshd lab");
            return;
        }
        let keygen = std::process::Command::new("ssh-keygen").arg("-?").output();
        if keygen.is_err() {
            eprintln!("ssh-keygen is not installed; skipping the sshd lab");
            return;
        }
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .unwrap_or_else(|_| "pgctl".to_owned());
        let dir = tempfile::tempdir().expect("tempdir");
        let host_key = dir.path().join("host_ed25519");
        let client_key = dir.path().join("client_ed25519");
        for key in [&host_key, &client_key] {
            let status = std::process::Command::new("ssh-keygen")
                .args(["-t", "ed25519", "-N", "", "-q", "-f"])
                .arg(key)
                .status()
                .expect("ssh-keygen");
            assert!(status.success(), "ssh-keygen failed for {}", key.display());
        }
        let authorized = dir.path().join("authorized_keys");
        std::fs::copy(client_key.with_extension("pub"), &authorized).expect("authorized_keys");
        // A free port: bind, read, drop. The window is acceptable for a lab test.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("port");
        let port = listener.local_addr().expect("addr").port();
        drop(listener);
        let config = dir.path().join("sshd_config");
        std::fs::write(
            &config,
            format!(
                "Port {port}\nListenAddress 127.0.0.1\nHostKey {host}\nPidFile {pid}\nAuthorizedKeysFile {authorized}\nStrictModes no\nUsePAM no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nPubkeyAuthentication yes\nPermitRootLogin no\nAllowUsers {user}\nLogLevel ERROR\n",
                host = host_key.display(),
                pid = dir.path().join("sshd.pid").display(),
                authorized = authorized.display(),
            ),
        )
        .expect("sshd_config");
        let mut child = std::process::Command::new("sshd")
            .args(["-D", "-e", "-f"])
            .arg(&config)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::inherit())
            .spawn()
            .expect("start sshd");
        // Wait for the listener (up to ~5 s); do not sleep blindly for long.
        let mut ready = false;
        for _ in 0..50 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                ready = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if !ready {
            let _ = child.kill();
            let _ = child.wait();
            panic!("sshd did not start on 127.0.0.1:{port}");
        }
        let target = SshTarget {
            name: "sshd-lab".to_owned(),
            address: "127.0.0.1".to_owned(),
            port,
            user: user.clone(),
            key_path: Some(client_key),
            sudo_reference: None,
        };
        let run = || {
            let mut transport =
                RusshTransport::connect(&target, None, true).expect("unpinned connect");
            let key = transport.server_key().expect("server key");
            assert!(key.fingerprint.starts_with("SHA256:"));
            let output = transport
                .run(&CommandSpec::new(
                    "bash",
                    vec![
                        "-euo".to_owned(),
                        "pipefail".to_owned(),
                        "-c".to_owned(),
                        "echo pgctl-sshd-lab".to_owned(),
                    ],
                    Duration::from_secs(20),
                ))
                .expect("run");
            assert!(output.success());
            assert!(String::from_utf8_lossy(&output.stdout).contains("pgctl-sshd-lab"));
            let mismatch = RusshTransport::connect(
                &target,
                Some("SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_owned()),
                false,
            );
            assert!(
                mismatch.is_err(),
                "a wrong pinned fingerprint must refuse the host"
            );
            let mut pinned = RusshTransport::connect(&target, Some(key.fingerprint), false)
                .expect("pinned connect");
            assert!(pinned
                .run(&CommandSpec::new(
                    "bash",
                    vec!["-c".to_owned(), "true".to_owned()],
                    Duration::from_secs(20),
                ))
                .expect("pinned run")
                .success());
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
        let _ = child.kill();
        let _ = child.wait();
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    }

    #[test]
    fn is_local_host_detects_loopback_and_rejects_remote() {
        assert!(is_local_host("127.0.0.1"));
        assert!(is_local_host("::1"));
        assert!(is_local_host("localhost"));
        assert!(is_local_host("local://node-1"));
        assert!(!is_local_host("203.0.113.250"));
    }

    #[test]
    fn upload_file_streamed_skips_matching_hash_and_streams_chunks() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("artifact.bin");
        let payload = vec![b'A'; 150_000];
        std::fs::write(&path, &payload).expect("write");
        let digest = util::sha256_bytes(&payload);

        // 1) Matching remote hash -> skip without streaming chunks.
        let log: CommandLog = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut transport =
            ScriptedTransport::with_outputs(Vec::new(), std::sync::Arc::clone(&log));
        transport.push(0, &format!("{digest}  /opt/pg/artifact.bin\n"));
        let (mut runner, _) = scripted_runner(transport, None);
        let uploaded = runner
            .upload_file_streamed(&path, "/opt/pg/artifact.bin", 0o755, 65_536)
            .expect("skip check");
        assert!(!uploaded);
        assert_eq!(log.lock().expect("log").len(), 1);

        // 2) Missing remote file -> streams 3 chunks (64 KiB + 64 KiB + ~19 KiB) + init + mv + verify.
        let log: CommandLog = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut transport =
            ScriptedTransport::with_outputs(Vec::new(), std::sync::Arc::clone(&log));
        transport.push(0, ""); // initial sha check returns empty
        transport.push(0, ""); // init /dev/null
        transport.push(0, ""); // chunk 1
        transport.push(0, ""); // chunk 2
        transport.push(0, ""); // chunk 3
        transport.push(0, ""); // mv
        transport.push(0, &format!("{digest}  /opt/pg/artifact.bin\n")); // verify
        let (mut runner, _) = scripted_runner(transport, None);
        let uploaded = runner
            .upload_file_streamed(&path, "/opt/pg/artifact.bin", 0o755, 65_536)
            .expect("streamed upload");
        assert!(uploaded);
        assert_eq!(log.lock().expect("log").len(), 7);
    }
}
