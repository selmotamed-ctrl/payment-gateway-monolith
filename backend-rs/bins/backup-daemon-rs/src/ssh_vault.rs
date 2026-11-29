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
            });
        }
        let Some(split) = target.rfind(':') else {
            return Err(StoreError::Other(
                "BACKUP_SECONDARY_SSH_TARGET must look like user@host:/path, s3://... or rclone:remote:path"
                    .to_owned(),
            ));
        };
        if split == 0 {
            return Err(StoreError::Other(
                "BACKUP_SECONDARY_SSH_TARGET has no host".to_owned(),
            ));
        }
        Ok(Self {
            runner,
            mode: Mode::Ssh,
            remote: target.to_owned(),
            host: target[..split].to_owned(),
            base_path: target[split + 1..].trim_end_matches('/').to_owned(),
            allow_delete,
            timeout_ms,
        })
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
                    input,
                    timeout_ms: Some(self.timeout_ms),
                    ..RunOptions::default()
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
}
