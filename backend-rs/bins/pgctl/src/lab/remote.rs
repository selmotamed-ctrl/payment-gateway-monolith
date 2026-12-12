//! Host transport for the lab harness.
//!
//! [`SshLabRunner`] is the only type that opens a connection. It keys connections by machine id,
//! pins host keys through the same [`KnownHosts`] store as the rest of `pgctl`, resolves the sudo
//! password from the environment variable the document names (never from the document), and routes
//! every string that leaves the runner through [`Redactor`] — including the error paths, so a
//! failing remote command cannot echo a secret into a report.
//!
//! Gates and scenarios depend on the [`LabRunner`] trait, not on SSH, so the whole evaluation is
//! testable with a scripted transport and no network. `dry_run` returns synthetic success without
//! touching a host; the commands skip the destructive paths in that mode.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use crate::lab::model::{resolve_sudo_password, LabDocument, LabError, LabMachine};
use crate::ssh::{
    enrol_with, transport::shell_quote, CommandOutput, KnownHosts, Redactor, RemoteRunner,
    RusshTransport, SshTarget, Transport, TransportError,
};
use crate::util;

/// Default per-command timeout.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Options for a real runner.
#[derive(Debug, Clone)]
pub struct LabRunnerOptions {
    /// Pinned host keys (`~/.config/pgctl/known_hosts` by default).
    pub known_hosts: std::path::PathBuf,
    /// Per-host lock directory (`~/.local/state/pgctl` by default).
    pub state_dir: std::path::PathBuf,
    /// Report what would happen without touching a host.
    pub dry_run: bool,
    /// Accept an unpinned host key (only for the `pin` scenario / first bootstrap).
    pub allow_unpinned: bool,
    /// Secret values to redact (the caller adds the lab secrets and sudo passwords).
    pub secrets: Vec<String>,
    /// Resolved environment variables used by `sudo`/object-store references.
    pub environment: BTreeMap<String, String>,
    /// Per-command timeout.
    pub timeout: Duration,
}

impl Default for LabRunnerOptions {
    fn default() -> Self {
        Self {
            known_hosts: default_known_hosts(),
            state_dir: default_state_dir(),
            dry_run: false,
            allow_unpinned: false,
            secrets: Vec::new(),
            environment: BTreeMap::new(),
            timeout: DEFAULT_TIMEOUT,
        }
    }
}

/// `$XDG_CONFIG_HOME/pgctl/known_hosts` (or `~/.config/pgctl/known_hosts`).
#[must_use]
pub fn default_known_hosts() -> std::path::PathBuf {
    config_home().join("pgctl/known_hosts")
}

/// `$XDG_STATE_HOME/pgctl` (or `~/.local/state/pgctl`).
#[must_use]
pub fn default_state_dir() -> std::path::PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home().join(".local/state"))
        .join("pgctl")
}

fn home() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

fn config_home() -> std::path::PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
}

/// A command result with redacted output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabOutput {
    /// Exit status (`-1` when the transport did not report one).
    pub status: i32,
    /// Redacted stdout.
    pub stdout: String,
    /// Redacted stderr.
    pub stderr: String,
}

impl LabOutput {
    /// True for exit status 0.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.status == 0
    }

    fn from_output(output: CommandOutput, redactor: &Redactor) -> Self {
        Self {
            status: output.status,
            stdout: redactor.redact(&String::from_utf8_lossy(&output.stdout)),
            stderr: redactor.redact(&String::from_utf8_lossy(&output.stderr)),
        }
    }

    fn synthetic() -> Self {
        Self {
            status: 0,
            stdout: "[dry-run]".to_owned(),
            stderr: String::new(),
        }
    }
}

/// Everything the gates and scenarios need from a host.
pub trait LabRunner {
    /// Run one script and return the raw result (redacted).
    fn run(
        &mut self,
        machine: &str,
        script: &str,
        privileged: bool,
        timeout: Duration,
    ) -> Result<LabOutput, LabError>;

    /// Run one script and fail on a non-zero status.
    fn capture(
        &mut self,
        machine: &str,
        script: &str,
        privileged: bool,
    ) -> Result<String, LabError> {
        let output = self.run(machine, script, privileged, DEFAULT_TIMEOUT)?;
        if !output.ok() {
            return Err(LabError::Command {
                machine: machine.to_owned(),
                message: format!(
                    "status {}: {}",
                    output.status,
                    output.stderr.trim().lines().next().unwrap_or("")
                ),
            });
        }
        Ok(output.stdout.trim_end().to_owned())
    }

    /// Run one script, reporting failure instead of returning it (for probes).
    fn try_capture(&mut self, machine: &str, script: &str, privileged: bool) -> LabOutput {
        match self.run(machine, script, privileged, DEFAULT_TIMEOUT) {
            Ok(output) => output,
            Err(error) => LabOutput {
                status: -1,
                stdout: String::new(),
                stderr: error.to_string(),
            },
        }
    }

    /// Upload a file with a mode.
    fn upload(
        &mut self,
        machine: &str,
        remote: &str,
        mode: u32,
        data: &[u8],
    ) -> Result<(), LabError>;

    /// Pin the machine's SSH host key and return the fingerprint.
    fn pin(&mut self, machine: &str) -> Result<String, LabError>;

    /// True when the disposable-lab marker exists on the machine.
    fn is_marked(&mut self, machine: &str, marker: &str) -> Result<bool, LabError> {
        let output = self.capture(
            machine,
            &format!("test -f {} && echo yes || true", shell_quote(marker)),
            false,
        )?;
        Ok(output.trim() == "yes")
    }

    /// Close every connection (idempotent).
    fn close(&mut self);
}

/// Build the SSH target of a machine (no secret value).
#[must_use]
pub fn ssh_target(doc: &LabDocument, machine: &LabMachine) -> SshTarget {
    SshTarget {
        name: machine.id.clone(),
        address: machine.address.clone(),
        port: doc.ssh_port(machine),
        user: doc.ssh_user(machine).to_owned(),
        key_path: Some(util::expand_tilde(Path::new(doc.ssh_key(machine)))),
        sudo_reference: None,
    }
}

/// SSH implementation of [`LabRunner`].
pub struct SshLabRunner {
    doc: LabDocument,
    options: LabRunnerOptions,
    known_hosts: KnownHosts,
    sudo: BTreeMap<String, Option<String>>,
    runners: BTreeMap<String, RemoteRunner>,
    redactor: Redactor,
}

impl std::fmt::Debug for SshLabRunner {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SshLabRunner")
            .field("machines", &self.doc.machines.len())
            .field("open_connections", &self.runners.len())
            .field("known_hosts", &self.known_hosts)
            .finish_non_exhaustive()
    }
}

impl SshLabRunner {
    /// Open the runner. Fails when a named sudo variable is unset.
    pub fn open(doc: &LabDocument, options: LabRunnerOptions) -> Result<Self, LabError> {
        let known = KnownHosts::load(&options.known_hosts).map_err(|error| LabError::Io {
            path: options.known_hosts.display().to_string(),
            message: error.to_string(),
        })?;
        let mut sudo = BTreeMap::new();
        for machine in &doc.machines {
            sudo.insert(
                machine.id.clone(),
                resolve_sudo_password(doc, machine, &options.environment)?,
            );
        }
        let mut secrets = options.secrets.clone();
        for value in sudo.values().flatten() {
            secrets.push(value.clone());
        }
        secrets.retain(|value| value.len() >= 6);
        let redactor = Redactor::new(secrets);
        Ok(Self {
            doc: doc.clone(),
            options,
            known_hosts: known,
            sudo,
            runners: BTreeMap::new(),
            redactor,
        })
    }

    /// The redactor, for callers that print their own diagnostics.
    #[must_use]
    pub fn redactor(&self) -> &Redactor {
        &self.redactor
    }

    fn target(&self, machine: &str) -> Result<SshTarget, LabError> {
        let resolved = self.doc.resolve_machine(machine)?;
        Ok(ssh_target(&self.doc, resolved))
    }

    fn connect(&mut self, machine: &str) -> Result<&mut RemoteRunner, LabError> {
        if !self.runners.contains_key(machine) {
            let target = self.target(machine)?;
            let sudo = self.sudo.get(machine).cloned().flatten();
            let redactor = self.redactor.clone();
            let runner = RemoteRunner::connect(
                &target,
                &self.known_hosts,
                sudo,
                self.options.allow_unpinned,
            )
            .map_err(|error| LabError::transport(machine, redactor.redact(&error.to_string())))?;
            self.runners.insert(machine.to_owned(), runner);
        }
        self.runners.get_mut(machine).ok_or_else(|| {
            LabError::transport(machine, "the SSH session disappeared after connect")
        })
    }
}

impl LabRunner for SshLabRunner {
    fn run(
        &mut self,
        machine: &str,
        script: &str,
        privileged: bool,
        timeout: Duration,
    ) -> Result<LabOutput, LabError> {
        if self.options.dry_run {
            return Ok(LabOutput::synthetic());
        }
        let redactor = self.redactor.clone();
        let timeout = if timeout.is_zero() {
            self.options.timeout
        } else {
            timeout.min(self.options.timeout)
        };
        let output = {
            let runner = self.connect(machine)?;
            if privileged {
                runner.run_privileged(script, timeout)
            } else {
                runner.run_script(script, timeout)
            }
        }
        .map_err(|error: TransportError| {
            LabError::transport(machine, redactor.redact(&error.to_string()))
        })?;
        Ok(LabOutput::from_output(output, &redactor))
    }

    fn upload(
        &mut self,
        machine: &str,
        remote: &str,
        mode: u32,
        data: &[u8],
    ) -> Result<(), LabError> {
        if self.options.dry_run {
            return Ok(());
        }
        let redactor = self.redactor.clone();
        self.connect(machine)?
            .upload(remote, mode, data)
            .map_err(|error| LabError::transport(machine, redactor.redact(&error.to_string())))
    }

    fn pin(&mut self, machine: &str) -> Result<String, LabError> {
        if self.options.dry_run {
            return Ok("SHA256:dry-run".to_owned());
        }
        let target = self.target(machine)?;
        if target.is_local() {
            return Ok("SHA256:local".to_owned());
        }
        let redactor = self.redactor.clone();
        let mut transport = RusshTransport::connect(&target, None, true)
            .map_err(|error| LabError::transport(machine, redactor.redact(&error.to_string())))?;
        let key = transport
            .server_key()
            .map_err(|error| LabError::transport(machine, redactor.redact(&error.to_string())))?;
        let mut known = self.known_hosts.clone();
        enrol_with(
            &mut transport,
            &mut known,
            &target.endpoint(),
            Some(key.fingerprint.as_str()),
            false,
        )
        .map_err(|error| LabError::transport(machine, redactor.redact(&error.to_string())))?;
        let _ = transport.close();
        self.known_hosts = known;
        Ok(key.fingerprint)
    }

    fn close(&mut self) {
        for runner in self.runners.values_mut() {
            let _ = runner.close();
        }
        self.runners.clear();
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use std::collections::BTreeMap;

    /// One recorded call.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct FakeCall {
        /// Machine id.
        pub machine: String,
        /// Script text.
        pub script: String,
        /// Ran through sudo.
        pub privileged: bool,
    }

    /// Scripted transport: the first response whose needle is contained in the script wins.
    #[derive(Debug, Default)]
    pub(crate) struct FakeLabRunner {
        responses: Vec<(String, LabOutput)>,
        calls: Vec<FakeCall>,
        uploads: Vec<(String, String, usize)>,
        marked: BTreeMap<String, bool>,
        pins: Vec<String>,
    }

    impl FakeLabRunner {
        /// An empty runner: every unspecific command succeeds with empty stdout.
        pub(crate) fn new() -> Self {
            Self::default()
        }

        /// Respond to any script containing `needle` with `stdout` and status 0.
        pub(crate) fn respond(mut self, needle: &str, stdout: &str) -> Self {
            // Later responses win: tests override a healthy default with a failure or a
            // different measurement without rebuilding the runner.
            self.responses.insert(
                0,
                (
                    needle.to_owned(),
                    LabOutput {
                        status: 0,
                        stdout: stdout.to_owned(),
                        stderr: String::new(),
                    },
                ),
            );
            self
        }

        /// Respond to any script containing `needle` with a failure status.
        pub(crate) fn fail(mut self, needle: &str, status: i32, stderr: &str) -> Self {
            self.responses.insert(
                0,
                (
                    needle.to_owned(),
                    LabOutput {
                        status,
                        stdout: String::new(),
                        stderr: stderr.to_owned(),
                    },
                ),
            );
            self
        }

        /// Mark a machine as disposable lab hardware.
        pub(crate) fn mark(mut self, machine: &str) -> Self {
            self.marked.insert(machine.to_owned(), true);
            self
        }

        /// Every recorded call.
        pub(crate) fn calls(&self) -> &[FakeCall] {
            &self.calls
        }

        /// Every script recorded, in order.
        pub(crate) fn scripts(&self) -> Vec<String> {
            self.calls.iter().map(|call| call.script.clone()).collect()
        }

        /// Every upload recorded.
        pub(crate) fn uploads(&self) -> &[(String, String, usize)] {
            &self.uploads
        }

        /// Every pinned machine.
        pub(crate) fn pins(&self) -> &[String] {
            &self.pins
        }
    }

    impl LabRunner for FakeLabRunner {
        fn run(
            &mut self,
            machine: &str,
            script: &str,
            privileged: bool,
            _timeout: Duration,
        ) -> Result<LabOutput, LabError> {
            self.calls.push(FakeCall {
                machine: machine.to_owned(),
                script: script.to_owned(),
                privileged,
            });
            for (needle, output) in &self.responses {
                if script.contains(needle.as_str()) {
                    return Ok(output.clone());
                }
            }
            Ok(LabOutput {
                status: 0,
                stdout: String::new(),
                stderr: String::new(),
            })
        }

        fn upload(
            &mut self,
            machine: &str,
            remote: &str,
            mode: u32,
            data: &[u8],
        ) -> Result<(), LabError> {
            self.uploads
                .push((machine.to_owned(), remote.to_owned(), mode as usize));
            self.calls.push(FakeCall {
                machine: machine.to_owned(),
                script: format!("upload {remote} {} bytes", data.len()),
                privileged: true,
            });
            Ok(())
        }

        fn pin(&mut self, machine: &str) -> Result<String, LabError> {
            self.pins.push(machine.to_owned());
            Ok(format!("SHA256:{machine}"))
        }

        fn is_marked(&mut self, machine: &str, _marker: &str) -> Result<bool, LabError> {
            Ok(self.marked.get(machine).copied().unwrap_or(false))
        }

        fn close(&mut self) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::model::parse_lab_document;
    use crate::lab::remote::fake::FakeLabRunner;

    const DOC: &str = r#"
    {
      "version": 1,
      "lab": { "name": "transport-lab" },
      "ssh": { "user": "lab", "port": 2222, "keyPath": "~/.ssh/lab" },
      "machines": [
        { "id": "vm1", "address": "10.0.0.31", "privateIp": "10.0.0.131",
          "roles": ["core", "storage", "cache", "logs", "backup", "object"] }
      ],
      "services": { "objectStore": { "machine": "vm1" } }
    }
    "#;

    #[test]
    fn ssh_targets_follow_the_document_overrides() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let machine = doc.machines.first().expect("machine");
        let target = ssh_target(&doc, machine);
        assert_eq!(target.name, "vm1");
        assert_eq!(target.address, "10.0.0.31");
        assert_eq!(target.port, 2222);
        assert_eq!(target.user, "lab");
        assert!(target.key_path.is_some());
        assert!(!target.is_local());
        assert_eq!(target.endpoint(), "10.0.0.31:2222");
    }

    #[test]
    fn opening_the_runner_fails_closed_on_a_missing_sudo_variable() {
        let mut doc = parse_lab_document(DOC, "test", false).expect("doc");
        doc.ssh.sudo = crate::lab::model::SudoMode::Password {
            password_env: "MISSING_SUDO".to_owned(),
        };
        let options = LabRunnerOptions::default();
        let error = SshLabRunner::open(&doc, options).expect_err("missing sudo");
        assert_eq!(error.code(), "LAB_PRECONDITION");
    }

    #[test]
    fn the_fake_runner_scripts_responses_and_records_calls() {
        let mut runner = FakeLabRunner::new()
            .respond("SELECT 1", "1")
            .fail("systemctl is-active", 3, "inactive")
            .mark("vm1");
        assert_eq!(
            runner
                .capture("vm1", "psql -c 'SELECT 1'", false)
                .expect("capture"),
            "1"
        );
        let error = runner
            .capture("vm1", "systemctl is-active redis", false)
            .expect_err("inactive");
        assert_eq!(error.code(), "LAB_COMMAND");
        let probe = runner.try_capture("vm1", "systemctl is-active redis", false);
        assert!(!probe.ok());
        assert!(runner
            .is_marked("vm1", "/etc/pg-lab-matrix")
            .expect("marked"));
        assert_eq!(runner.calls().len(), 3);
        assert_eq!(runner.scripts()[0], "psql -c 'SELECT 1'");
    }

    #[test]
    fn the_dry_run_transport_never_connects() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let options = LabRunnerOptions {
            dry_run: true,
            known_hosts: std::env::temp_dir().join(format!(
                "pgctl-lab-known-{}-{}",
                std::process::id(),
                util::now_unix()
            )),
            ..LabRunnerOptions::default()
        };
        let mut runner = SshLabRunner::open(&doc, options).expect("open");
        let output = runner
            .run("vm1", "hostname", false, Duration::from_secs(1))
            .expect("dry run");
        assert!(output.ok());
        assert_eq!(output.stdout, "[dry-run]");
        assert_eq!(runner.pin("vm1").expect("pin"), "SHA256:dry-run");
        runner.close();
    }
}
