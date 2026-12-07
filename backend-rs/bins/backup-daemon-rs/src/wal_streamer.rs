//! Supervised continuous WAL streaming. Port of the `WalStreamer` class in
//! `deploy/backup-daemon/src/walArchive.ts`.
//!
//! One `pg_receivewal --synchronous` process per cluster writes into a private 0700 spool the
//! moment PostgreSQL produces a segment. Finished segments are encrypted into the repository and
//! removed from the spool; the `.partial` file of the segment still being written stays, so a
//! disaster recovery can replay data that was committed but not yet archived.
//!
//! The supervisor restarts the child with capped exponential backoff (1 s after a run longer than
//! 30 s, otherwise doubling to 30 s) and `stop()` is interruptible, so shutdown never waits out a
//! backoff or a dead connection. This is the continuous, near-zero-RPO path; the independent
//! `archive_command` push remains the durable second path.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use tokio::process::Command;
use tokio::sync::Notify;

use crate::command_runner::CommandRunner;
use crate::config::Config;
use crate::pg_tools::{build_create_slot_command, build_receive_wal_command, run_tool, PgCluster};
use crate::wal_archive::{WalArchive, WalIngestError};
use crate::wal_names::{is_archivable_wal_file, WalTarget};

pub type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

/// Dependencies and identity of one supervised stream. Grouped so the constructor stays readable
/// and clippy-clean.
pub struct WalStreamerOptions {
    pub config: Arc<Config>,
    pub runner: Arc<dyn CommandRunner>,
    pub archive: Arc<WalArchive>,
    pub cluster: PgCluster,
    pub target: WalTarget,
    pub slot: String,
    pub spool_dir: PathBuf,
    pub clock: Clock,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WalStreamerStatus {
    pub target: String,
    pub running: bool,
    pub restarts: u64,
    pub started_at: Option<String>,
    pub last_exit_code: Option<i32>,
    pub last_error: Option<String>,
    pub swept: u64,
}

impl WalStreamerStatus {
    fn new(target: WalTarget) -> Self {
        Self {
            target: target.as_str().to_owned(),
            running: false,
            restarts: 0,
            started_at: None,
            last_exit_code: None,
            last_error: None,
            swept: 0,
        }
    }
}

pub struct WalStreamer {
    config: Arc<Config>,
    runner: Arc<dyn CommandRunner>,
    archive: Arc<WalArchive>,
    cluster: PgCluster,
    target: WalTarget,
    slot: String,
    spool_dir: PathBuf,
    status: Arc<Mutex<WalStreamerStatus>>,
    stopped: Arc<AtomicBool>,
    wake: Arc<Notify>,
    sweep_interval: Duration,
    clock: Clock,
    supervisor: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    sweeper: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl WalStreamer {
    #[must_use]
    pub fn new(options: WalStreamerOptions) -> Self {
        let WalStreamerOptions {
            config,
            runner,
            archive,
            cluster,
            target,
            slot,
            spool_dir,
            clock,
        } = options;
        Self {
            config,
            runner,
            archive,
            cluster,
            target,
            slot,
            spool_dir,
            status: Arc::new(Mutex::new(WalStreamerStatus::new(target))),
            stopped: Arc::new(AtomicBool::new(true)),
            wake: Arc::new(Notify::new()),
            sweep_interval: Duration::from_secs(5),
            clock,
            supervisor: tokio::sync::Mutex::new(None),
            sweeper: tokio::sync::Mutex::new(None),
        }
    }

    #[must_use]
    pub fn target(&self) -> WalTarget {
        self.target
    }

    #[must_use]
    pub fn cluster(&self) -> PgCluster {
        self.cluster
    }

    #[must_use]
    pub fn slot(&self) -> &str {
        &self.slot
    }

    #[must_use]
    pub fn status(&self) -> WalStreamerStatus {
        self.status
            .lock()
            .map(|status| status.clone())
            .unwrap_or_else(|poisoned| poisoned.into_inner().clone())
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn update_status(&self, update: impl FnOnce(&mut WalStreamerStatus)) {
        if let Ok(mut status) = self.status.lock() {
            update(&mut status);
        }
    }

    /// Starts the supervisor and the spool sweeper. Idempotent.
    ///
    /// # Errors
    /// When the private spool directory cannot be created.
    pub async fn start(&self) -> Result<(), String> {
        if !self.is_stopped() {
            return Ok(());
        }
        tokio::fs::create_dir_all(&self.spool_dir)
            .await
            .map_err(|error| {
                format!(
                    "cannot create the WAL spool {}: {error}",
                    self.spool_dir.display()
                )
            })?;
        tokio::fs::create_dir_all(self.spool_dir.join("conflicts"))
            .await
            .map_err(|error| {
                format!(
                    "cannot create the WAL conflict spool {}: {error}",
                    self.spool_dir.join("conflicts").display()
                )
            })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ =
                tokio::fs::set_permissions(&self.spool_dir, std::fs::Permissions::from_mode(0o700))
                    .await;
        }
        self.stopped.store(false, Ordering::Release);

        let mut sweeper = self.sweeper.lock().await;
        if sweeper.is_none() {
            let handle = self.clone_handle();
            *sweeper = Some(tokio::spawn(async move {
                let mut ticker = tokio::time::interval(handle.sweep_interval);
                loop {
                    ticker.tick().await;
                    if handle.is_stopped() {
                        break;
                    }
                    let _ = handle.sweep_once().await;
                }
            }));
        }
        drop(sweeper);

        let mut supervisor = self.supervisor.lock().await;
        if supervisor.is_none() {
            let handle = self.clone_handle();
            *supervisor = Some(tokio::spawn(async move {
                handle.supervise().await;
            }));
        }
        Ok(())
    }

    /// Stops the child, the supervisor and the sweeper. A final sweep moves finished segments.
    pub async fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.wake.notify_waiters();
        if let Some(handle) = self.sweeper.lock().await.take() {
            handle.abort();
        }
        if let Some(handle) = self.supervisor.lock().await.take() {
            if tokio::time::timeout(Duration::from_secs(10), handle)
                .await
                .is_err()
            {
                tracing::warn!(
                    target = self.target.as_str(),
                    "pg_receivewal supervisor did not stop within 10s"
                );
            }
        }
        self.update_status(|status| status.running = false);
        let _ = self.sweep_once().await;
    }

    /// A cheap clone of the pieces the background tasks need (no channels or OS handles).
    fn clone_handle(&self) -> WalStreamerHandle {
        WalStreamerHandle {
            config: Arc::clone(&self.config),
            runner: Arc::clone(&self.runner),
            archive: Arc::clone(&self.archive),
            cluster: self.cluster,
            target: self.target,
            slot: self.slot.clone(),
            spool_dir: self.spool_dir.clone(),
            status: Arc::clone(&self.status),
            stopped: Arc::clone(&self.stopped),
            wake: Arc::clone(&self.wake),
            sweep_interval: self.sweep_interval,
            clock: Arc::clone(&self.clock),
        }
    }

    /// Moves every finished spool file into the repository. Exposed for tests and shutdown.
    pub async fn sweep_once(&self) -> usize {
        self.clone_handle().sweep_once().await
    }
}

/// The owned state used by the supervisor/sweeper tasks. Keeping it separate from `WalStreamer`
/// means `stop()` can abort the tasks without holding a borrow of the streamer.
struct WalStreamerHandle {
    config: Arc<Config>,
    runner: Arc<dyn CommandRunner>,
    archive: Arc<WalArchive>,
    cluster: PgCluster,
    target: WalTarget,
    slot: String,
    spool_dir: PathBuf,
    status: Arc<Mutex<WalStreamerStatus>>,
    stopped: Arc<AtomicBool>,
    wake: Arc<Notify>,
    sweep_interval: Duration,
    clock: Clock,
}

impl WalStreamerHandle {
    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn update_status(&self, update: impl FnOnce(&mut WalStreamerStatus)) {
        if let Ok(mut status) = self.status.lock() {
            update(&mut status);
        }
    }

    fn set_error(&self, message: impl Into<String>) {
        let message: String = message.into();
        self.update_status(|status| status.last_error = Some(message.chars().take(300).collect()));
    }

    async fn supervise(&self) {
        let mut backoff = 1_000_u64;
        while !self.is_stopped() {
            if let Err(error) = self.ensure_slot().await {
                tracing::warn!(
                    target = self.target.as_str(),
                    error = error.as_str(),
                    "WAL streaming could not ensure the replication slot"
                );
                self.set_error(error);
                self.wait_backoff(backoff).await;
                backoff = (backoff * 2).min(30_000);
                continue;
            }
            let (code, stderr, ran_for_ms) = self.run_once().await;
            self.update_status(|status| {
                status.running = false;
                status.last_exit_code = code;
                if !self.is_stopped() {
                    status.last_error = Some(stderr_tail(&stderr));
                }
            });
            if !self.is_stopped() {
                tracing::warn!(
                    target = self.target.as_str(),
                    code = code.unwrap_or(-1),
                    error = stderr.trim(),
                    "pg_receivewal exited; restarting with backoff"
                );
            }
            if self.is_stopped() {
                break;
            }
            backoff = if ran_for_ms > 30_000 {
                1_000
            } else {
                (backoff * 2).min(30_000)
            };
            self.update_status(|status| status.restarts += 1);
            self.wait_backoff(backoff).await;
        }
    }

    async fn wait_backoff(&self, backoff_ms: u64) {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
            _ = self.wake.notified() => {}
        }
    }

    async fn ensure_slot(&self) -> Result<(), String> {
        let command = build_create_slot_command(&self.config, self.cluster, &self.slot);
        run_tool(
            self.runner.as_ref(),
            &command,
            "pg_receivewal --create-slot",
        )
        .await
        .map(|_| ())
    }

    async fn run_once(&self) -> (Option<i32>, String, u64) {
        let command =
            build_receive_wal_command(&self.config, self.cluster, &self.spool_dir, &self.slot);
        let stderr_path = self
            .spool_dir
            .join(format!(".stderr-{}.log", uuid::Uuid::new_v4()));
        let stderr_file = match tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&stderr_path)
            .await
        {
            Ok(file) => file.into_std().await,
            Err(error) => {
                self.set_error(format!("cannot create the pg_receivewal log: {error}"));
                return (None, String::new(), 0);
            }
        };
        let mut process = Command::new(&command.command);
        process.args(&command.args);
        process.envs(
            command
                .env
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str())),
        );
        process.stdin(std::process::Stdio::null());
        process.stdout(std::process::Stdio::null());
        process.stderr(std::process::Stdio::from(stderr_file));
        process.kill_on_drop(true);
        self.update_status(|status| {
            status.running = true;
            status.started_at = Some((self.clock)().to_rfc3339_opts(SecondsFormat::Millis, true));
        });
        let mut child = match process.spawn() {
            Ok(child) => child,
            Err(error) => {
                let _ = tokio::fs::remove_file(&stderr_path).await;
                return (None, format!("pg_receivewal could not start: {error}"), 0);
            }
        };
        let started = std::time::Instant::now();
        let mut exit: Option<std::io::Result<std::process::ExitStatus>> = None;
        let mut interrupted = false;
        {
            let wait = child.wait();
            tokio::pin!(wait);
            tokio::select! {
                _ = self.wake.notified() => {
                    interrupted = true;
                }
                result = &mut wait => {
                    exit = Some(result);
                }
            }
        }
        if interrupted {
            let _ = child.kill().await;
        }
        let ran_for_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let stderr = tokio::fs::read_to_string(&stderr_path)
            .await
            .unwrap_or_default();
        let _ = tokio::fs::remove_file(&stderr_path).await;
        let code = match exit {
            Some(Ok(status)) => status.code(),
            Some(Err(error)) => {
                self.set_error(format!("pg_receivewal wait failed: {error}"));
                None
            }
            None => None,
        };
        (code, stderr, ran_for_ms)
    }

    async fn sweep_once(&self) -> usize {
        let mut entries = match tokio::fs::read_dir(&self.spool_dir).await {
            Ok(entries) => entries,
            Err(_) => return 0,
        };
        let mut names = Vec::new();
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry
                .file_type()
                .await
                .map(|kind| kind.is_file())
                .unwrap_or(false)
            {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        names.sort();
        let mut moved = 0usize;
        for name in names {
            if !is_archivable_wal_file(&name) {
                continue;
            }
            let path = self.spool_dir.join(&name);
            match self.archive.ingest_file(self.target, &name, &path).await {
                Ok(_) => {
                    if let Err(error) = tokio::fs::remove_file(&path).await {
                        self.set_error(format!("cannot remove swept WAL {name}: {error}"));
                        continue;
                    }
                    moved += 1;
                    self.update_status(|status| status.swept += 1);
                }
                Err(WalIngestError { status: 409, .. }) => {
                    // The archive already holds a different version of this segment; keep ours
                    // aside for forensics instead of overwriting either copy.
                    let conflict = self.spool_dir.join("conflicts").join(&name);
                    if let Err(move_error) = tokio::fs::rename(&path, &conflict).await {
                        self.set_error(format!(
                            "WAL conflict for {name} could not be quarantined: {move_error}"
                        ));
                    }
                }
                Err(WalIngestError { message, .. }) => {
                    self.set_error(message);
                }
            }
        }
        moved
    }
}

fn stderr_tail(stderr: &str) -> String {
    let mut tail: String = stderr
        .chars()
        .rev()
        .take(300)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if tail.trim().is_empty() {
        tail = "pg_receivewal exited".to_owned();
    }
    tail
}

/// True when a spool entry is a finished WAL segment (not the `.partial` file).
#[must_use]
pub fn is_sweepable_spool_file(name: &str) -> bool {
    is_archivable_wal_file(name) && !name.ends_with(".partial")
}

/// Lists finished segments in a spool directory without following symlinks.
///
/// # Errors
/// Filesystem failures other than a missing spool.
pub async fn finished_spool_files(spool: &Path) -> Result<BTreeSet<String>, String> {
    let mut entries = match tokio::fs::read_dir(spool).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", spool.display())),
    };
    let mut names = BTreeSet::new();
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|error| error.to_string())?
    {
        let is_file = entry
            .file_type()
            .await
            .map(|kind| kind.is_file())
            .unwrap_or(false);
        if !is_file {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_sweepable_spool_file(&name) {
            names.insert(name);
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_files_are_never_swept() {
        assert!(is_sweepable_spool_file("000000010000000000000001"));
        assert!(is_sweepable_spool_file("00000002.history"));
        assert!(!is_sweepable_spool_file("000000010000000000000001.partial"));
        assert!(!is_sweepable_spool_file(".stderr-1.log"));
        assert!(!is_sweepable_spool_file("conflicts"));
    }

    #[test]
    fn the_status_shape_matches_the_ts_streamer() {
        let status = WalStreamerStatus::new(WalTarget::PostgresCore);
        let value = serde_json::to_value(&status).expect("json");
        assert_eq!(value["target"], "postgres_core");
        assert_eq!(value["running"], serde_json::json!(false));
        assert_eq!(value["restarts"], 0);
        assert!(value.get("swept").is_some());
        assert!(value.get("lastExitCode").is_some());
    }

    #[tokio::test]
    async fn a_finished_segment_is_listed_and_a_partial_is_not() {
        let dir = tempfile::tempdir().expect("tempdir");
        tokio::fs::write(dir.path().join("000000010000000000000001"), b"x")
            .await
            .expect("segment");
        tokio::fs::write(dir.path().join("000000010000000000000001.partial"), b"x")
            .await
            .expect("partial");
        let names = finished_spool_files(dir.path()).await.expect("list");
        assert_eq!(names.len(), 1);
        assert!(names.contains("000000010000000000000001"));
    }
}
