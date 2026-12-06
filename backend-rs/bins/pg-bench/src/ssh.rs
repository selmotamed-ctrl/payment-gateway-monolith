//! Minimal SSH transport for preflight, fixtures and the server sampler.
//!
//! The benchmark deliberately shells out to the operator's `ssh` rather than carrying a second
//! SSH stack. The key path and sudo password come from the deployment env; the password is
//! written to the remote stdin, never placed in argv or the process environment.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::config::BenchConfig;

#[derive(Debug, Clone)]
pub struct SshTarget {
    pub host: String,
    pub user: String,
    pub port: u16,
    pub key: PathBuf,
    pub sudo_password: Option<String>,
}

impl SshTarget {
    #[must_use]
    pub fn from_config(config: &BenchConfig) -> Self {
        Self {
            host: config.target_host.clone(),
            user: config.ssh_user.clone(),
            port: config.ssh_port,
            key: config.ssh_key.clone(),
            sudo_password: config.sudo_password.clone(),
        }
    }

    /// True when a local private key exists. Missing SSH is a warning for `plan`/`preflight`,
    /// not a panic.
    #[must_use]
    pub fn key_exists(&self) -> bool {
        self.key.exists()
    }

    /// Run a shell script remotely. `privileged` wraps it in `sudo -S -p '' bash -s`.
    pub async fn run_script(
        &self,
        script: &str,
        privileged: bool,
        timeout: Duration,
    ) -> Result<String> {
        if !self.key_exists() {
            bail!(
                "SSH private key {} does not exist (set PG_BENCH_SSH_KEY or --ssh-key)",
                self.key.display()
            );
        }
        let remote_command = if privileged {
            "sudo -S -p '' bash -s"
        } else {
            "bash -s"
        };
        let mut command = Command::new("ssh");
        command
            .arg("-i")
            .arg(&self.key)
            .arg("-p")
            .arg(self.port.to_string())
            .arg("-o")
            .arg("BatchMode=yes")
            .arg("-o")
            .arg("StrictHostKeyChecking=accept-new")
            .arg("-o")
            .arg("ConnectTimeout=10")
            .arg("-o")
            .arg("LogLevel=ERROR")
            .arg(format!("{}@{}", self.user, self.host))
            .arg(remote_command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .with_context(|| format!("cannot start ssh to {}@{}", self.user, self.host))?;
        {
            let stdin = child.stdin.as_mut().context("ssh stdin was not captured")?;
            if privileged {
                let password = self
                    .sudo_password
                    .as_deref()
                    .context("a privileged SSH command needs DEPLOY_SUDO_PASSWORD")?;
                stdin.write_all(password.as_bytes()).await?;
                stdin.write_all(b"\n").await?;
            }
            stdin.write_all(script.as_bytes()).await?;
            if !script.ends_with('\n') {
                stdin.write_all(b"\n").await?;
            }
            stdin.shutdown().await.ok();
        }
        let output = tokio::time::timeout(timeout, child.wait_with_output())
            .await
            .context("remote command timed out")?
            .context("remote command failed")?;
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        if !output.status.success() {
            bail!(
                "remote command exited with {}: {}",
                output.status,
                if stderr.is_empty() {
                    stdout.trim()
                } else {
                    &stderr
                }
            );
        }
        Ok(stdout)
    }

    /// Query PostgreSQL through the host's peer-authenticated `postgres` account.
    pub async fn psql(&self, db: &str, sql: &str) -> Result<String> {
        if !is_safe_identifier(db) {
            bail!("unsafe database name in SSH query: {db}");
        }
        let script = format!(
            "sudo -u postgres psql -d {db} -At -F $'\\t' <<'PG_BENCH_SQL'\n{sql}\nPG_BENCH_SQL\n"
        );
        self.run_script(&script, true, Duration::from_secs(60))
            .await
    }

    /// Read a non-secret service env file as root.
    pub async fn read_root_file(&self, path: &str) -> Result<String> {
        if !path.starts_with("/etc/pg/") {
            bail!("refusing to read an unexpected root path: {path}");
        }
        self.run_script(&format!("cat {path}"), true, Duration::from_secs(30))
            .await
    }
}

fn is_safe_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 63
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_strict() {
        assert!(is_safe_identifier("payment_gateway"));
        assert!(!is_safe_identifier("payment-gateway"));
        assert!(!is_safe_identifier(""));
    }
}
