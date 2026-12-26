//! Off-site vault tier: `ssh` + `rsync` with a remote SHA-256 verification, or `rclone`.
//! Port of the `VaultStore` class in `deploy/backup-daemon/src/artifactStore.ts`.
//!
//! The workspace has `russh` for the deploy tooling, but it is not a dependency of this binary.
//! The TS daemon already uses the system `ssh`, `rsync` and `rclone` clients for this tier, so
//! the Rust port keeps the same tools and the same post-transfer checksum proof. The vault is
//! append-only unless `BACKUP_SECONDARY_MIRROR_DELETE=true`.

use std::path::Path;
use std::sync::Arc;

use crate::artifacts::{
    assert_safe_key, ArtifactStore, StoreError, StoreFuture, StoreHealth, StoreKind,
};
use crate::command_runner::{CommandResult, CommandRunner, RunOptions};
use crate::util::sha256_file;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Rclone,
    Ssh,
}

pub struct SshVaultStore {
    runner: Arc<dyn CommandRunner>,
    mode: Mode,
    remote: String,
    host: String,
    base_path: String,
    allow_delete: bool,
    timeout_ms: u64,
    env: Vec<(String, String)>,
}

impl SshVaultStore {
    pub fn new(
        target: &str,
        runner: Arc<dyn CommandRunner>,
        allow_delete: bool,
        timeout_ms: u64,
    ) -> Result<Self, StoreError> {
        let target = target.trim();
        if target.is_empty() {
            return Err(StoreError::Other(
                "BACKUP_SECONDARY_SSH_TARGET is empty".to_owned(),
            ));
        }
        if target.starts_with("s3://") || target.starts_with("rclone:") {
            let remote = target
                .strip_prefix("rclone:")
                .unwrap_or(target)
                .trim_end_matches('/')
                .to_owned();
            return Ok(Self {
                runner,
                mode: Mode::Rclone,
                remote,
                host: String::new(),
                base_path: String::new(),
                allow_delete,
                timeout_ms,
                env: Vec::new(),
            });
        }
        let Some(split) = target.rfind(':') else {
            return Err(StoreError::Other(
                "BACKUP_SECONDARY_SSH_TARGET must look like user@host:/path, s3://... or rclone:remote:path"
                    .to_owned(),
            ));
        };
        let host = &target[..split];
        if host.is_empty()
            || host.starts_with('-')
            || host.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(StoreError::Other(
                "BACKUP_SECONDARY_SSH_TARGET has an invalid host".to_owned(),
            ));
        }
        Ok(Self {
            runner,
            mode: Mode::Ssh,
            remote: target.to_owned(),
            host: host.to_owned(),
            base_path: target[split + 1..].trim_end_matches('/').to_owned(),
            allow_delete,
            timeout_ms,
            env: Vec::new(),
        })
    }

    /// Credentials `rclone` reads from the environment (`AWS_*`); never argv.
    #[must_use]
    pub fn with_env(mut self, env: Vec<(String, String)>) -> Self {
        self.env = env;
        self
    }

    async fn run(
        &self,
        command: &str,
        args: &[String],
        input: Option<Vec<u8>>,
    ) -> Result<CommandResult, StoreError> {
        self.runner
            .run(
                command,
                args,
                RunOptions {
                    env: self.env.clone(),
                    input,
                    timeout_ms: Some(self.timeout_ms),
                },
            )
            .await
            .map_err(|error| StoreError::Other(format!("{command} failed: {error}")))
    }

    async fn ssh(&self, script: &str) -> Result<CommandResult, StoreError> {
        self.run(
            "ssh",
            &[
                "-o".to_owned(),
                "BatchMode=yes".to_owned(),
                "-o".to_owned(),
                "ConnectTimeout=10".to_owned(),
                "--".to_owned(),
                self.host.clone(),
                script.to_owned(),
            ],
            None,
        )
        .await
    }

    fn remote_path(&self, key: &str) -> Result<String, StoreError> {
        let key = assert_safe_key(key)?;
        Ok(format!("{}/{}", self.base_path.trim_end_matches('/'), key))
    }

    fn rclone_path(&self, key: &str) -> Result<String, StoreError> {
        let key = assert_safe_key(key)?;
        Ok(format!("{}/{}", self.remote.trim_end_matches('/'), key))
    }

    fn ssh_args() -> Vec<String> {
        vec![
            "-o".to_owned(),
            "BatchMode=yes".to_owned(),
            "-o".to_owned(),
            "ConnectTimeout=10".to_owned(),
        ]
    }

    async fn put_local(&self, key: &str, local_path: &Path) -> Result<(), StoreError> {
        assert_safe_key(key)?;
        if self.mode == Mode::Rclone {
            let destination = self.rclone_path(key)?;
            let result = self
                .run(
                    "rclone",
                    &[
                        "copyto".to_owned(),
                        local_path.to_string_lossy().into_owned(),
                        destination,
                    ],
                    None,
                )
                .await?;
            if result.code != 0 {
                return Err(StoreError::Other(format!(
                    "rclone copyto failed: {}",
                    result.stderr.trim().chars().take(300).collect::<String>()
                )));
            }
            return Ok(());
        }
        let remote_path = self.remote_path(key)?;
        let mkdir = self
            .ssh(&format!(
                "mkdir -p {}",
                shell_quote(&remote_dir(&remote_path))
            ))
            .await?;
        if mkdir.code != 0 {
            return Err(StoreError::Other(format!(
                "ssh mkdir failed: {}",
                mkdir.stderr.trim().chars().take(300).collect::<String>()
            )));
        }
        let ssh = Self::ssh_args().join(" ");
        let sync = self
            .run(
                "rsync",
                &[
                    "-a".to_owned(),
                    "--partial".to_owned(),
                    "-e".to_owned(),
                    format!("ssh {ssh}"),
                    local_path.to_string_lossy().into_owned(),
                    format!("{}:{remote_path}", self.host),
                ],
                None,
            )
            .await?;
        if sync.code != 0 {
            return Err(StoreError::Other(format!(
                "rsync failed: {}",
                sync.stderr.trim().chars().take(300).collect::<String>()
            )));
        }
        // Never trust the transfer: compare the remote SHA-256 with the local file.
        let expected = sha256_file(local_path)
            .await
            .map_err(|error| StoreError::Io(error.to_string()))?;
        let remote = self
            .ssh(&format!("sha256sum {}", shell_quote(&remote_path)))
            .await?;
        let actual = remote
            .stdout
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned();
        if remote.code != 0 || actual != expected {
            return Err(StoreError::Other(format!(
                "off-site checksum mismatch for {key} (expected {}, got {})",
                &expected[..expected.len().min(12)],
                &actual[..actual.len().min(12)]
            )));
        }
        Ok(())
    }

    async fn get_local(&self, key: &str, dest_path: &Path) -> Result<(), StoreError> {
        assert_safe_key(key)?;
        if let Some(parent) = dest_path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| StoreError::Io(error.to_string()))?;
        }
        let result = if self.mode == Mode::Rclone {
            self.run(
                "rclone",
                &[
                    "copyto".to_owned(),
                    self.rclone_path(key)?,
                    dest_path.to_string_lossy().into_owned(),
                ],
                None,
            )
            .await?
        } else {
            let ssh = Self::ssh_args().join(" ");
            self.run(
                "rsync",
                &[
                    "-a".to_owned(),
                    "-e".to_owned(),
                    format!("ssh {ssh}"),
                    format!("{}:{}", self.host, self.remote_path(key)?),
                    dest_path.to_string_lossy().into_owned(),
                ],
                None,
            )
            .await?
        };
        if result.code != 0 {
            return Err(StoreError::Other(format!(
                "off-site fetch failed: {}",
                result.stderr.trim().chars().take(300).collect::<String>()
            )));
        }
        Ok(())
    }
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn remote_dir(path: &str) -> String {
    path.rsplit_once('/')
        .map(|(parent, _)| parent.to_owned())
        .unwrap_or_else(|| ".".to_owned())
}

impl ArtifactStore for SshVaultStore {
    fn id(&self) -> &str {
        "secondary-ssh"
    }

    fn name(&self) -> &str {
        "Secondary Off-site Target"
    }

    fn kind(&self) -> StoreKind {
        StoreKind::Ssh
    }

    fn allow_delete(&self) -> bool {
        self.allow_delete
    }

    fn put_file<'a>(
        &'a self,
        key: &'a str,
        local_path: &'a Path,
    ) -> StoreFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            assert_safe_key(key)?;
            if self.mode == Mode::Rclone {
                let destination = self.rclone_path(key)?;
                let result = self
                    .run(
                        "rclone",
                        &[
                            "copyto".to_owned(),
                            local_path.to_string_lossy().into_owned(),
                            destination,
                        ],
                        None,
                    )
                    .await?;
                if result.code != 0 {
                    return Err(StoreError::Other(format!(
                        "rclone copyto failed: {}",
                        result.stderr.trim().chars().take(300).collect::<String>()
                    )));
                }
                return Ok(());
            }
            let remote_path = self.remote_path(key)?;
            let mkdir = self
                .ssh(&format!(
                    "mkdir -p {}",
                    shell_quote(&remote_dir(&remote_path))
                ))
                .await?;
            if mkdir.code != 0 {
                return Err(StoreError::Other(format!(
                    "ssh mkdir failed: {}",
                    mkdir.stderr.trim().chars().take(300).collect::<String>()
                )));
            }
            let ssh = Self::ssh_args().join(" ");
            let sync = self
                .run(
                    "rsync",
                    &[
                        "-a".to_owned(),
                        "--partial".to_owned(),
                        "-e".to_owned(),
                        format!("ssh {ssh}"),
                        local_path.to_string_lossy().into_owned(),
                        format!("{}:{remote_path}", self.host),
                    ],
                    None,
                )
                .await?;
            if sync.code != 0 {
                return Err(StoreError::Other(format!(
                    "rsync failed: {}",
                    sync.stderr.trim().chars().take(300).collect::<String>()
                )));
            }
            // Never trust the transfer: compare the remote SHA-256 with the local file.
            let expected = sha256_file(local_path)
                .await
                .map_err(|error| StoreError::Io(error.to_string()))?;
            let remote = self
                .ssh(&format!("sha256sum {}", shell_quote(&remote_path)))
                .await?;
            let actual = remote
                .stdout
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned();
            if remote.code != 0 || actual != expected {
                return Err(StoreError::Other(format!(
                    "off-site checksum mismatch for {key} (expected {}, got {})",
                    &expected[..expected.len().min(12)],
                    &actual[..actual.len().min(12)]
                )));
            }
            Ok(())
        })
    }

    fn put_buffer<'a>(
        &'a self,
        key: &'a str,
        data: &'a [u8],
    ) -> StoreFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            assert_safe_key(key)?;
            let temp = tempfile::NamedTempFile::new()
                .map_err(|error| StoreError::Io(error.to_string()))?;
            tokio::fs::write(temp.path(), data)
                .await
                .map_err(|error| StoreError::Io(error.to_string()))?;
            self.put_local(key, temp.path()).await
        })
    }

    fn get_file<'a>(
        &'a self,
        key: &'a str,
        dest_path: &'a Path,
    ) -> StoreFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            assert_safe_key(key)?;
            if let Some(parent) = dest_path.parent() {
                tokio::fs::create_dir_all(parent)
                    .await
                    .map_err(|error| StoreError::Io(error.to_string()))?;
            }
            let result = if self.mode == Mode::Rclone {
                self.run(
                    "rclone",
                    &[
                        "copyto".to_owned(),
                        self.rclone_path(key)?,
                        dest_path.to_string_lossy().into_owned(),
                    ],
                    None,
                )
                .await?
            } else {
                let ssh = Self::ssh_args().join(" ");
                self.run(
                    "rsync",
                    &[
                        "-a".to_owned(),
                        "-e".to_owned(),
                        format!("ssh {ssh}"),
                        format!("{}:{}", self.host, self.remote_path(key)?),
                        dest_path.to_string_lossy().into_owned(),
                    ],
                    None,
                )
                .await?
            };
            if result.code != 0 {
                return Err(StoreError::Other(format!(
                    "off-site fetch failed: {}",
                    result.stderr.trim().chars().take(300).collect::<String>()
                )));
            }
            Ok(())
        })
    }

    fn get_buffer<'a>(
        &'a self,
        key: &'a str,
    ) -> StoreFuture<'a, Result<Option<Vec<u8>>, StoreError>> {
        Box::pin(async move {
            if !self.exists(key).await? {
                return Ok(None);
            }
            let temp = tempfile::NamedTempFile::new()
                .map_err(|error| StoreError::Io(error.to_string()))?;
            self.get_local(key, temp.path()).await?;
            tokio::fs::read(temp.path())
                .await
                .map(Some)
                .map_err(|error| StoreError::Io(error.to_string()))
        })
    }

    fn exists<'a>(&'a self, key: &'a str) -> StoreFuture<'a, Result<bool, StoreError>> {
        Box::pin(async move {
            assert_safe_key(key)?;
            let result = if self.mode == Mode::Rclone {
                self.run("rclone", &["lsf".to_owned(), self.rclone_path(key)?], None)
                    .await?
            } else {
                self.ssh(&format!("test -f {}", shell_quote(&self.remote_path(key)?)))
                    .await?
            };
            Ok(result.code == 0 && (self.mode == Mode::Ssh || !result.stdout.trim().is_empty()))
        })
    }

    fn list<'a>(&'a self, prefix: &'a str) -> StoreFuture<'a, Result<Vec<String>, StoreError>> {
        Box::pin(async move {
            let clean = prefix.trim_end_matches('/');
            if !clean.is_empty() {
                assert_safe_key(clean)?;
            }
            if self.mode == Mode::Rclone {
                let target = format!(
                    "{}{}",
                    self.remote.trim_end_matches('/'),
                    if clean.is_empty() {
                        String::new()
                    } else {
                        format!("/{clean}")
                    }
                );
                let result = self
                    .run(
                        "rclone",
                        &[
                            "lsf".to_owned(),
                            "-R".to_owned(),
                            "--files-only".to_owned(),
                            target,
                        ],
                        None,
                    )
                    .await?;
                if result.code != 0 {
                    return Ok(Vec::new());
                }
                let mut keys: Vec<String> = result
                    .stdout
                    .lines()
                    .filter(|line| !line.is_empty())
                    .map(|entry| {
                        if clean.is_empty() {
                            entry.to_owned()
                        } else {
                            format!("{clean}/{entry}")
                        }
                    })
                    .collect();
                keys.sort();
                return Ok(keys);
            }
            let base = if clean.is_empty() {
                self.base_path.clone()
            } else {
                format!("{}/{}", self.base_path.trim_end_matches('/'), clean)
            };
            let script = format!(
                "[ -d {} ] && cd {} && find {} -type f -not -name '.*.tmp' | sed 's|^\\./||'",
                shell_quote(&base),
                shell_quote(&self.base_path),
                shell_quote(if clean.is_empty() { "." } else { clean })
            );
            let result = self.ssh(&script).await?;
            if result.code != 0 {
                return Ok(Vec::new());
            }
            let mut keys: Vec<String> = result
                .stdout
                .lines()
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect();
            keys.sort();
            Ok(keys)
        })
    }

    fn delete<'a>(&'a self, key: &'a str) -> StoreFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            if !self.allow_delete {
                return Ok(());
            }
            assert_safe_key(key)?;
            let result = if self.mode == Mode::Rclone {
                self.run(
                    "rclone",
                    &["deletefile".to_owned(), self.rclone_path(key)?],
                    None,
                )
                .await?
            } else {
                self.ssh(&format!("rm -f {}", shell_quote(&self.remote_path(key)?)))
                    .await?
            };
            if result.code != 0 {
                return Err(StoreError::Other(format!(
                    "off-site delete failed: {}",
                    result.stderr.trim().chars().take(300).collect::<String>()
                )));
            }
            Ok(())
        })
    }

    fn health(&self) -> StoreFuture<'_, StoreHealth> {
        Box::pin(async move {
            let result = if self.mode == Mode::Rclone {
                self.run("rclone", &["lsd".to_owned(), self.remote.clone()], None)
                    .await
            } else {
                self.ssh(&format!(
                    "mkdir -p {} && test -w {}",
                    shell_quote(&self.base_path),
                    shell_quote(&self.base_path)
                ))
                .await
            };
            match result {
                Ok(result) if result.code == 0 => StoreHealth {
                    healthy: true,
                    detail: "reachable".to_owned(),
                },
                Ok(result) => StoreHealth {
                    healthy: false,
                    detail: if !result.stderr.trim().is_empty() {
                        result.stderr.trim().chars().take(300).collect()
                    } else if !result.stdout.trim().is_empty() {
                        result.stdout.trim().chars().take(300).collect()
                    } else {
                        format!("exit code {}", result.code)
                    },
                },
                Err(error) => StoreHealth {
                    healthy: false,
                    detail: error.to_string().chars().take(300).collect(),
                },
            }
        })
    }
}

/// Parses a target for tests without spawning a process.
#[must_use]
pub fn classify_target(target: &str) -> (&'static str, String, String) {
    let target = target.trim();
    if target.starts_with("rclone:") {
        return (
            "rclone",
            target.trim_start_matches("rclone:").to_owned(),
            String::new(),
        );
    }
    if target.starts_with("s3://") {
        return ("rclone", target.to_owned(), String::new());
    }
    match target.rfind(':') {
        Some(split) if split > 0 => (
            "ssh",
            target[..split].to_owned(),
            target[split + 1..].trim_end_matches('/').to_owned(),
        ),
        _ => ("invalid", String::new(), String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;

    use crate::command_runner::CommandResult;
    use crate::engine::test_support::RecordingRunner;

    #[test]
    fn targets_are_classified_like_the_ts_vault() {
        assert_eq!(
            classify_target("vault@198.51.100.99:/mnt/offsite"),
            (
                "ssh",
                "vault@198.51.100.99".to_owned(),
                "/mnt/offsite".to_owned()
            )
        );
        assert_eq!(
            classify_target("rclone:remote:path"),
            ("rclone", "remote:path".to_owned(), String::new())
        );
        assert_eq!(
            classify_target("s3://bucket/prefix"),
            ("rclone", "s3://bucket/prefix".to_owned(), String::new())
        );
        assert_eq!(
            classify_target("no-colon"),
            ("invalid", String::new(), String::new())
        );
    }

    #[test]
    fn shell_quoting_cannot_break_out() {
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
        assert_eq!(remote_dir("/mnt/offsite/a/b"), "/mnt/offsite/a");
    }

    fn ok() -> CommandResult {
        CommandResult {
            code: 0,
            stdout: String::new(),
            stderr: String::new(),
        }
    }

    #[tokio::test]
    async fn rclone_puts_carry_credentials_in_the_environment_only() {
        let runner = Arc::new(RecordingRunner::ok());
        let store = SshVaultStore::new("rclone:offsite:pg", runner.clone(), true, 1_000)
            .expect("store")
            .with_env(vec![(
                "AWS_SECRET_ACCESS_KEY".to_owned(),
                "vault-secret".to_owned(),
            )]);
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("artifact");
        tokio::fs::write(&source, b"payload").await.expect("write");
        store
            .put_file("backups/core/a.enc", &source)
            .await
            .expect("put");
        let calls = runner.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].command, "rclone");
        assert_eq!(
            calls[0].args,
            vec![
                "copyto".to_owned(),
                source.to_string_lossy().into_owned(),
                "offsite:pg/backups/core/a.enc".to_owned(),
            ]
        );
        assert!(calls[0]
            .env
            .iter()
            .any(|(key, value)| key == "AWS_SECRET_ACCESS_KEY" && value == "vault-secret"));
        for argument in &calls[0].args {
            assert!(!argument.contains("vault-secret"), "{argument}");
        }
    }

    #[tokio::test]
    async fn rclone_failures_keep_the_tool_detail_bounded() {
        let runner = Arc::new(RecordingRunner::new(|_command, _args| CommandResult {
            code: 1,
            stdout: String::new(),
            stderr: "permission denied".to_owned(),
        }));
        let store = SshVaultStore::new("rclone:offsite:pg", runner, true, 1_000).expect("store");
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("artifact");
        tokio::fs::write(&source, b"payload").await.expect("write");
        let error = store
            .put_file("backups/core/a.enc", &source)
            .await
            .expect_err("denied");
        assert!(error.to_string().contains("rclone copyto failed"));
        assert!(error.to_string().contains("permission denied"));
    }

    #[tokio::test]
    async fn the_ssh_path_mkdirs_rsyncs_and_proves_the_remote_checksum() {
        let expected = hex::encode(sha2::Sha256::digest(b"payload"));
        let runner = Arc::new(RecordingRunner::new(move |command, args| {
            if command == "ssh" {
                if let Some(script) = args.last() {
                    if script.starts_with("sha256sum") {
                        return CommandResult {
                            code: 0,
                            stdout: format!("{expected}  /mnt/offsite/backups/core/a.enc\n"),
                            stderr: String::new(),
                        };
                    }
                }
            }
            ok()
        }));
        let store = SshVaultStore::new(
            "vault@198.51.100.9:/mnt/offsite",
            runner.clone(),
            true,
            1_000,
        )
        .expect("store");
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("artifact");
        tokio::fs::write(&source, b"payload").await.expect("write");
        store
            .put_file("backups/core/a.enc", &source)
            .await
            .expect("put");
        let calls = runner.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].command, "ssh");
        assert!(calls[0]
            .args
            .windows(2)
            .any(|w| w == ["--", "vault@198.51.100.9"]));
        assert!(calls[0]
            .args
            .last()
            .expect("script")
            .starts_with("mkdir -p"));
        assert_eq!(calls[1].command, "rsync");
        assert!(calls[1].args.iter().any(|arg| arg == "--partial"));
        assert_eq!(calls[2].command, "ssh");
        assert!(calls[2]
            .args
            .last()
            .expect("script")
            .starts_with("sha256sum"));
    }

    #[tokio::test]
    async fn a_checksum_mismatch_fails_the_off_site_copy() {
        let runner = Arc::new(RecordingRunner::new(|command, args| {
            if command == "ssh"
                && args
                    .last()
                    .is_some_and(|script| script.starts_with("sha256sum"))
            {
                return CommandResult {
                    code: 0,
                    stdout: format!("{}  /mnt/offsite/backups/core/a.enc\n", "0".repeat(64)),
                    stderr: String::new(),
                };
            }
            ok()
        }));
        let store = SshVaultStore::new("vault@198.51.100.9:/mnt/offsite", runner, true, 1_000)
            .expect("store");
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("artifact");
        tokio::fs::write(&source, b"payload").await.expect("write");
        let error = store
            .put_file("backups/core/a.enc", &source)
            .await
            .expect_err("mismatch");
        assert!(error.to_string().contains("off-site checksum mismatch"));
    }

    #[tokio::test]
    async fn an_append_only_vault_never_deletes_and_a_deletable_one_does() {
        let append_only = Arc::new(RecordingRunner::ok());
        let store = SshVaultStore::new("rclone:offsite:pg", append_only.clone(), false, 1_000)
            .expect("store");
        store.delete("backups/core/a.enc").await.expect("noop");
        assert!(append_only.calls().is_empty());

        let deletable = Arc::new(RecordingRunner::ok());
        let store =
            SshVaultStore::new("rclone:offsite:pg", deletable.clone(), true, 1_000).expect("store");
        store.delete("backups/core/a.enc").await.expect("delete");
        let calls = deletable.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].args,
            vec![
                "deletefile".to_owned(),
                "offsite:pg/backups/core/a.enc".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn health_reports_the_remote_listing_result() {
        let healthy = Arc::new(RecordingRunner::ok());
        let store =
            SshVaultStore::new("rclone:offsite:pg", healthy.clone(), true, 1_000).expect("store");
        assert!(store.health().await.healthy);
        assert_eq!(healthy.calls()[0].command, "rclone");
        assert_eq!(
            healthy.calls()[0].args,
            vec!["lsd".to_owned(), "offsite:pg".to_owned()]
        );

        let broken = Arc::new(RecordingRunner::new(|_command, _args| CommandResult {
            code: 1,
            stdout: String::new(),
            stderr: "no such remote".to_owned(),
        }));
        let store = SshVaultStore::new("rclone:offsite:pg", broken, true, 1_000).expect("store");
        let health = store.health().await;
        assert!(!health.healthy);
        assert!(health.detail.contains("no such remote"));
    }

    #[test]
    fn ssh_target_rejects_option_injection_and_whitespace() {
        let runner = Arc::new(RecordingRunner::ok());
        for bad in [
            "-oProxyCommand=id:/mnt/offsite",
            "vault@host name:/mnt/offsite",
            "vault@host\n:/mnt/offsite",
            ":/mnt/offsite",
        ] {
            assert!(
                SshVaultStore::new(bad, runner.clone(), false, 1_000).is_err(),
                "expected rejection for {bad:?}"
            );
        }
    }
}
