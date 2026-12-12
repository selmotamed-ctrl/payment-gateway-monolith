//! Test-only helpers shared by the backup engine and storage tests.
//!
//! `RecordingRunner` captures every argv/env pair without spawning anything; `stub_program` writes
//! a real `/bin/sh` executable that records its own argv/env and then emits the canned TS-shaped
//! output, so the engine's command construction is exercised through the real `SpawnCommandRunner`
//! path as well.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use pg_config::Env;

use crate::command_runner::{BoxFuture, CommandError, CommandResult, CommandRunner, RunOptions};
use crate::config::Config;

pub const ENCRYPTION_KEY_HEX: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
pub const S3_ACCESS: &str = "AKIA-STUB-ACCESS";
pub const S3_SECRET: &str = "stub-s3-secret-value";
pub const PG_PASSWORD: &str = "stub-pg-password";

#[derive(Debug, Clone)]
pub struct RecordedCall {
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

type Responder = Box<dyn Fn(&str, &[String]) -> CommandResult + Send + Sync>;

pub struct RecordingRunner {
    calls: Mutex<Vec<RecordedCall>>,
    responder: Responder,
}

impl RecordingRunner {
    pub fn new(
        responder: impl Fn(&str, &[String]) -> CommandResult + Send + Sync + 'static,
    ) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            responder: Box::new(responder),
        }
    }

    pub fn ok() -> Self {
        Self::new(|_, _| CommandResult {
            code: 0,
            stdout: String::new(),
            stderr: String::new(),
        })
    }

    pub fn calls(&self) -> Vec<RecordedCall> {
        self.calls
            .lock()
            .map(|calls| calls.clone())
            .unwrap_or_default()
    }

    #[allow(dead_code)]
    pub fn commands(&self) -> Vec<String> {
        self.calls().into_iter().map(|call| call.command).collect()
    }
}

impl CommandRunner for RecordingRunner {
    fn run<'a>(
        &'a self,
        command: &'a str,
        args: &'a [String],
        options: RunOptions,
    ) -> BoxFuture<'a, Result<CommandResult, CommandError>> {
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(RecordedCall {
                command: command.to_owned(),
                args: args.to_vec(),
                env: options.env.clone(),
            });
        let result = (self.responder)(command, args);
        Box::pin(async move { Ok(result) })
    }
}

/// A deterministic configuration for one test's temporary directory.
pub fn config(directory: &Path, mode: &str, overrides: &[(&str, &str)]) -> Config {
    let repo = directory.join("repo").to_string_lossy().into_owned();
    let staging = directory.join("staging").to_string_lossy().into_owned();
    let catalog = directory
        .join("catalog.json")
        .to_string_lossy()
        .into_owned();
    let scratch = directory.join("scratch").to_string_lossy().into_owned();
    let mut env = Env::default()
        .with_value("BACKUP_ENGINE_MODE", mode)
        .with_value("BACKUP_ENCRYPTION_KEY_HEX", ENCRYPTION_KEY_HEX)
        .with_value("BACKUP_PRIMARY_S3_ENDPOINT", "https://s3.example.test")
        .with_value("BACKUP_PRIMARY_S3_BUCKET", "s3://test-bucket/prod")
        .with_value("BACKUP_PRIMARY_S3_ACCESS_KEY", S3_ACCESS)
        .with_value("BACKUP_PRIMARY_S3_SECRET_KEY", S3_SECRET)
        .with_value("PG_PRIMARY_PASSWORD", PG_PASSWORD)
        .with_value("BACKUP_LOCAL_REPO_DIR", repo.as_str())
        .with_value("BACKUP_STAGING_DIR", staging.as_str())
        .with_value("BACKUP_CATALOG_PATH", catalog.as_str())
        .with_value("BACKUP_SCRATCH_DIR", scratch.as_str());
    for (key, value) in overrides {
        env = env.with_value(*key, *value);
    }
    Config::from_env(&env).expect("test configuration")
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Writes an executable `/bin/sh` stub that appends its argv lines and full environment to the two
/// record files, then runs `body`. `body` may `cat` a JSON heredoc, print an LSN or exit non-zero.
pub fn stub_program(
    directory: &Path,
    name: &str,
    argv_file: &Path,
    env_file: &Path,
    body: &str,
) -> PathBuf {
    let path = directory.join(name);
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> {}\nenv >> {}\n{}",
        shell_quote(&argv_file.to_string_lossy()),
        shell_quote(&env_file.to_string_lossy()),
        body
    );
    // The executable must never be opened for writing by this (multi-threaded) test process: a
    // sibling test that forks while the write fd is open makes the child inherit it, and the later
    // exec fails with ETXTBSY ("Text file busy"). Write a non-executable source file here and let a
    // short-lived `install` child create the executable inode, so no writable fd to it can leak.
    let source = directory.join(format!(".{name}.src"));
    std::fs::write(&source, script).expect("stub script");
    let status = std::process::Command::new("install")
        .arg("-m")
        .arg("0755")
        .arg(&source)
        .arg(&path)
        .status()
        .expect("install stub");
    assert!(status.success(), "install stub {}", path.display());
    path
}

/// Every argv token the stub recorded, in call order (`printf '%s\n' "$@"`).
pub fn recorded_argv(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// The environment the stub recorded (`env`).
pub fn recorded_env(path: &Path) -> std::collections::BTreeMap<String, String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}
