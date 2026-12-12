//! Restart reconciliation. Port of `deploy/backup-daemon/src/startup.ts`.
//!
//! 1. Runs that were QUEUED/RUNNING when the previous process stopped can never finish; they are
//!    marked FAILED instead of staying RUNNING forever.
//! 2. Idempotency keys are restored ONLY for jobs that genuinely completed. An interrupted job's
//!    key is dropped, so a client retry starts a fresh job rather than being handed the id of one
//!    that died with the old process.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::catalog::CatalogStore;
use crate::job_queue::JobQueue;

/// Default age after which a staging entry left by a crashed or failed backup run is swept.
pub const STAGING_MAX_AGE: Duration = Duration::from_secs(86_400);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StagingSweep {
    /// Files and directories removed.
    pub removed_entries: usize,
    /// Bytes reclaimed from removed regular files.
    pub removed_bytes: u64,
    /// Entries that could not be removed (reported, never fatal).
    pub failed: usize,
}

/// Removes staging entries (partial tars, `.zst`/`.plain` siblings, per-run working directories)
/// whose modification time is older than `max_age`.  A backup that crashed between staging and
/// cleanup otherwise leaves multi-GB files behind indefinitely.
pub fn sweep_stale_staging(staging: &Path, max_age: Duration, now: SystemTime) -> StagingSweep {
    let mut summary = StagingSweep::default();
    sweep_directory(staging, max_age, now, &mut summary, 0);
    summary
}

fn sweep_directory(
    directory: &Path,
    max_age: Duration,
    now: SystemTime,
    summary: &mut StagingSweep,
    depth: usize,
) {
    // Bound the walk so a symlink loop or an unexpectedly deep tree cannot hang startup.
    if depth > 8 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path: PathBuf = entry.path();
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.file_type().is_dir() {
            sweep_directory(&path, max_age, now, summary, depth + 1);
            // Only remove a directory once it is empty (children older ones already removed).
            if is_stale(&metadata, max_age, now) && std::fs::remove_dir(&path).is_ok() {
                summary.removed_entries += 1;
            }
            continue;
        }
        if !is_stale(&metadata, max_age, now) {
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                summary.removed_entries += 1;
                summary.removed_bytes += metadata.len();
            }
            Err(_) => summary.failed += 1,
        }
    }
}

fn is_stale(metadata: &std::fs::Metadata, max_age: Duration, now: SystemTime) -> bool {
    let Ok(modified) = metadata.modified() else {
        return false;
    };
    match now.duration_since(modified) {
        Ok(age) => age > max_age,
        Err(_) => false,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoredJobState {
    /// Runs that were QUEUED/RUNNING when the previous process stopped; now recorded as FAILED.
    pub interrupted: Vec<String>,
    /// Idempotency keys restored for jobs that really finished.
    pub restored_keys: usize,
}

pub async fn restore_job_state(catalog: &CatalogStore, jobs: &JobQueue) -> RestoredJobState {
    let interrupted = catalog
        .fail_interrupted_runs("interrupted: the daemon restarted before this job finished")
        .await;
    let interrupted_set: std::collections::BTreeSet<String> = interrupted.iter().cloned().collect();
    let restored_keys = jobs
        .load_keys(|id| !interrupted_set.contains(id) && catalog.has_finished_job(id))
        .await;
    RestoredJobState {
        interrupted,
        restored_keys,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweeps_only_entries_older_than_the_limit() {
        let directory = tempfile::tempdir().expect("tempdir");
        let fresh = directory.path().join("fresh.tar");
        let stale = directory.path().join("stale.tar");
        std::fs::write(&fresh, b"fresh").expect("fresh");
        std::fs::write(&stale, b"stale").expect("stale");
        let work = directory.path().join("bkp-work");
        std::fs::create_dir(&work).expect("dir");
        std::fs::write(work.join("inner.zst"), b"old data").expect("inner");

        let now = SystemTime::now();
        let sweep = sweep_stale_staging(directory.path(), Duration::from_secs(3600), now);
        assert_eq!(sweep.removed_entries, 0);
        assert!(fresh.exists() && stale.exists());

        let later = now + Duration::from_secs(7200);
        let sweep = sweep_stale_staging(directory.path(), Duration::from_secs(3600), later);
        assert_eq!(sweep.removed_entries, 4);
        assert_eq!(sweep.removed_bytes, 5 + 5 + 8);
        assert!(!fresh.exists() && !stale.exists() && !work.exists());
    }
}
