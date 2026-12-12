//! The `barman` engine. Port of the `BarmanEngine` class in
//! `deploy/backup-daemon/src/backupEngine.ts`.
//!
//! Barman runs on its own backup server and owns retention (`retention_policy`), so the daemon only
//! drives it and never issues a destructive command of its own:
//!
//! * `barman check <server>` before every backup (configuration + SSH + WAL readiness);
//! * `barman backup [--incremental] <server>` for the base backup;
//! * `barman-cloud-backup --cloud-provider aws-s3 --endpoint-url <url> <bucket> <server>` for the
//!   S3 copy of that backup;
//! * `barman list-backup <server>` for `listBackups`, `reconstruct_runs` and the drill's pick;
//! * `barman recover <server> <backup> <dir> [--target-time <iso>]` for the restore drill.
//!
//! WAL transport in Barman mode is `barman-wal-archive`/`barman-wal-restore` in PostgreSQL's
//! `archive_command`/`restore_command`, owned by the deployment exactly as in TS; `recover` leaves
//! Barman's own recovery configuration in place and returns no generated `recovery.conf`.
//!
//! `barman-cloud-backup` receives the S3 credentials in its environment (the WAL-G variable set:
//! `AWS_*`), never on argv. `barman` itself authenticates through its own `~/.pgpass` and SSH keys,
//! exactly like the TS daemon (`barmanEnvironment` is empty).
//!
//! Deviation from TS: `Size: 1.5 GiB` in `barman list-backup` is converted with its unit; the TS
//! parser read only the number and stored `2` bytes.

use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::artifacts::{ArtifactRepository, StoreKind};
use crate::catalog::BackupRun;
use crate::command_runner::{CommandRunner, RunOptions};
use crate::config::{is_audit_dedicated_cluster, Config};
use crate::crypto::master_key_from_hex;
use crate::engine::alternate::{
    self, bounded_stdout, build_barman_backup_command, build_barman_check_command,
    build_barman_cloud_backup_command, build_barman_list_backups_command,
    build_barman_recover_command, failure_text, postgres_primary_target, trigger_redis_snapshot,
};
use crate::engine::{
    expand_targets, run_checked, wal_health_for, BackupEngine, BackupExecutionResult, BackupKind,
    BackupStorageTarget, BackupSummary, BackupTarget, EngineDeps, EngineError, EngineFuture,
    EngineHealth, RecoverLogicalRequest, RecoverRequest, RecoverResult,
};
use crate::logical_dump::{LogicalDumpDeps, LogicalDumper};

type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

pub struct BarmanEngine {
    config: Arc<Config>,
    runner: Arc<dyn CommandRunner>,
    repository: Arc<ArtifactRepository>,
    dumper: LogicalDumper,
    barman_bin: String,
    barman_cloud_bin: String,
}

impl BarmanEngine {
    /// Fails at boot when `BARMAN_BIN` or `BARMAN_CLOUD_BIN` cannot be resolved. Barman applies its
    /// own retention, so there is nothing to prune and no policy is consulted at runtime.
    pub fn new(
        config: Arc<Config>,
        runner: Arc<dyn CommandRunner>,
        repository: Arc<ArtifactRepository>,
        deps: EngineDeps,
    ) -> Result<Self, EngineError> {
        let barman_bin =
            crate::engine::require_program(&config.barman_bin, "BARMAN_BIN", "barman")?;
        let barman_cloud_bin =
            crate::engine::require_program(&config.barman_cloud_bin, "BARMAN_CLOUD_BIN", "barman")?;
        let master = master_key_from_hex(&config.encryption_key_hex)
            .map_err(|error| EngineError::Configuration(error.to_string()))?;
        let clock: Clock = deps.clock.unwrap_or_else(|| Arc::new(Utc::now));
        let dumper = LogicalDumper::new(LogicalDumpDeps {
            config: Arc::clone(&config),
            runner: Arc::clone(&runner),
            repository: Arc::clone(&repository),
            master,
            clock: {
                let clock = Arc::clone(&clock);
                Box::new(move || clock())
            },
        });
        Ok(Self {
            config,
            runner,
            repository,
            dumper,
            barman_bin,
            barman_cloud_bin,
        })
    }

    /// S3 reachability is proven with the daemon's own S3 client (write, read back, delete). It must
    /// never call WAL-G: a Barman-only host has no `wal-g` binary.
    async fn s3_target(&self) -> BackupStorageTarget {
        let store = self
            .repository
            .stores()
            .iter()
            .find(|store| store.kind() == StoreKind::S3);
        match store {
            Some(store) => {
                let health = store.health().await;
                BackupStorageTarget {
                    id: "primary-s3".to_owned(),
                    name: "Primary S3 Bucket".to_owned(),
                    kind: "s3".to_owned(),
                    healthy: health.healthy,
                    detail: health.detail,
                }
            }
            None => BackupStorageTarget {
                id: "primary-s3".to_owned(),
                name: "Primary S3 Bucket".to_owned(),
                kind: "s3".to_owned(),
                healthy: false,
                detail: "no S3 target is configured".to_owned(),
            },
        }
    }

    async fn backup_target(
        &self,
        target: BackupTarget,
        kind: BackupKind,
    ) -> Result<Vec<String>, EngineError> {
        if target == BackupTarget::Redis {
            return trigger_redis_snapshot(&self.config, self.runner.as_ref(), target, kind).await;
        }
        let check = build_barman_check_command(&self.config, &self.barman_bin, target);
        run_checked(self.runner.as_ref(), &check, target, kind).await?;
        let backup = build_barman_backup_command(&self.config, &self.barman_bin, kind, target);
        run_checked(self.runner.as_ref(), &backup, target, kind).await?;
        let cloud = build_barman_cloud_backup_command(&self.config, &self.barman_cloud_bin, target);
        run_checked(self.runner.as_ref(), &cloud, target, kind).await?;
        Ok(vec!["primary-s3".to_owned()])
    }
}

impl BackupEngine for BarmanEngine {
    fn overview_health(&self) -> EngineFuture<'_, EngineHealth> {
        Box::pin(async move {
            let mut targets: Vec<BackupStorageTarget> = vec![
                super::check_target(
                    self.runner.as_ref(),
                    "barman",
                    "Barman Backup Server",
                    "ssh",
                    &build_barman_check_command(
                        &self.config,
                        &self.barman_bin,
                        BackupTarget::PostgresCore,
                    ),
                )
                .await,
            ];
            if is_audit_dedicated_cluster(&self.config) {
                targets.push(
                    super::check_target(
                        self.runner.as_ref(),
                        "barman-audit",
                        "Barman Audit Server",
                        "ssh",
                        &build_barman_check_command(
                            &self.config,
                            &self.barman_bin,
                            BackupTarget::AuditDb,
                        ),
                    )
                    .await,
                );
            }
            targets.push(self.s3_target().await);
            targets.push(postgres_primary_target(&self.config, self.runner.as_ref()).await);
            targets.extend(
                alternate::optional_target_checks(&self.config, self.runner.as_ref()).await,
            );

            let wal = wal_health_for(&self.config, self.runner.as_ref()).await;
            let healthy = targets.iter().all(|target| target.healthy)
                && wal.archive_lag_seconds <= u64::from(self.config.alert_lag_seconds);
            Ok(EngineHealth {
                healthy,
                wal,
                targets,
            })
        })
    }

    fn trigger_backup(
        &self,
        target: BackupTarget,
        kind: BackupKind,
    ) -> EngineFuture<'_, BackupExecutionResult> {
        Box::pin(async move {
            let requested = expand_targets(&self.config, target);
            let mut storage_targets: Vec<String> = Vec::new();
            for requested_target in requested {
                if requested_target == BackupTarget::AuditDb
                    && !is_audit_dedicated_cluster(&self.config)
                {
                    let (targets, _bytes, _skipped) = self
                        .dumper
                        .backup_shared_audit("barman", target == BackupTarget::All)
                        .await
                        .map_err(|error| EngineError::backup(error, target, kind))?;
                    storage_targets.extend(targets);
                    continue;
                }
                storage_targets.extend(self.backup_target(requested_target, kind).await?);
            }
            storage_targets.sort();
            storage_targets.dedup();
            Ok(BackupExecutionResult {
                // Barman does not report an artifact size; `list-backup` does.
                size_bytes: None,
                start_lsn: None,
                end_lsn: None,
                storage_targets,
            })
        })
    }

    fn list_backups(
        &self,
        limit: usize,
        target: Option<BackupTarget>,
    ) -> EngineFuture<'_, Vec<BackupSummary>> {
        Box::pin(async move {
            let target = match target {
                None | Some(BackupTarget::All) => BackupTarget::PostgresCore,
                Some(target) => target,
            };
            let command = build_barman_list_backups_command(&self.config, &self.barman_bin, target);
            let result = self
                .runner
                .run(
                    &command.command,
                    &command.args,
                    RunOptions {
                        env: command.env.clone(),
                        input: None,
                        timeout_ms: Some(command.timeout_ms),
                    },
                )
                .await
                .map_err(|error| {
                    EngineError::backup(
                        format!("list-backup failed: {error}"),
                        target,
                        BackupKind::Full,
                    )
                })?;
            if result.code != 0 {
                return Err(EngineError::backup(
                    failure_text("list-backup", &result),
                    target,
                    BackupKind::Full,
                ));
            }
            Ok(
                alternate::parse_barman_backup_list(&bounded_stdout(&result.stdout))
                    .into_iter()
                    .take(limit)
                    .collect(),
            )
        })
    }

    fn recover(&self, request: RecoverRequest) -> EngineFuture<'_, RecoverResult> {
        Box::pin(async move {
            let target = request.target.as_backup_target();
            let backups = self.list_backups(1, Some(target)).await?;
            let backup_id = backups
                .first()
                .map_or_else(|| "latest".to_owned(), |entry| entry.backup_id.clone());
            let command = build_barman_recover_command(
                &self.config,
                &self.barman_bin,
                &backup_id,
                &request.target_dir,
                request.target_time,
                target,
                request.latest,
            );
            let result = self
                .runner
                .run(
                    &command.command,
                    &command.args,
                    RunOptions {
                        env: command.env.clone(),
                        input: None,
                        timeout_ms: Some(command.timeout_ms),
                    },
                )
                .await
                .map_err(|error| {
                    EngineError::backup(
                        format!("barman recover failed: {error}"),
                        target,
                        BackupKind::Full,
                    )
                })?;
            if result.code != 0 {
                return Err(EngineError::backup(
                    failure_text("barman recover", &result),
                    target,
                    BackupKind::Full,
                ));
            }
            // Barman leaves a ready-to-start data directory and writes its own recovery settings;
            // the drill starts the cluster without a generated recovery.conf.
            Ok(RecoverResult::default())
        })
    }

    fn restore_logical(&self, request: RecoverLogicalRequest) -> EngineFuture<'_, (bool, String)> {
        Box::pin(async move { Ok(self.dumper.restore_latest(&request).await) })
    }

    fn reconstruct_runs(&self) -> EngineFuture<'_, Vec<BackupRun>> {
        Box::pin(async move {
            let command = build_barman_list_backups_command(
                &self.config,
                &self.barman_bin,
                BackupTarget::PostgresCore,
            );
            let result = match self
                .runner
                .run(
                    &command.command,
                    &command.args,
                    RunOptions {
                        env: command.env.clone(),
                        input: None,
                        // Startup reconstruction is best effort: never let an unreachable tool hold
                        // boot for the full command timeout.
                        timeout_ms: Some(command.timeout_ms.min(60_000)),
                    },
                )
                .await
            {
                Ok(result) if result.code == 0 => result,
                _ => return Ok(Vec::new()),
            };
            Ok(
                alternate::parse_barman_backup_list(&bounded_stdout(&result.stdout))
                    .into_iter()
                    .map(|summary| BackupRun {
                        id: summary.backup_id,
                        target: "postgres_core".to_owned(),
                        kind: "full".to_owned(),
                        engine: "barman".to_owned(),
                        status: "PASSED".to_owned(),
                        started_at: summary.started_at,
                        completed_at: summary.completed_at,
                        duration_ms: Some(0),
                        size_bytes: summary.size_bytes,
                        start_lsn: None,
                        end_lsn: None,
                        storage_targets: vec!["primary-s3".to_owned()],
                        error_message: None,
                    })
                    .collect(),
            )
        })
    }

    fn repository(&self) -> Option<Arc<ArtifactRepository>> {
        Some(Arc::clone(&self.repository))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_runner::SpawnCommandRunner;
    use crate::engine::test_support;
    use crate::engine::{create_backup_engine, BackupTarget, EngineDeps, RecoveryTarget};

    fn repository() -> Arc<ArtifactRepository> {
        Arc::new(ArtifactRepository::new(vec![Arc::new(
            crate::artifacts::MemoryArtifactStore::new(
                "primary-s3",
                "Primary S3 Bucket",
                StoreKind::S3,
            ),
        )]))
    }

    fn spawn_runner() -> Arc<dyn CommandRunner> {
        Arc::new(SpawnCommandRunner::new(false, None))
    }

    fn engine(config: std::sync::Arc<Config>, runner: Arc<dyn CommandRunner>) -> BarmanEngine {
        BarmanEngine::new(config, runner, repository(), EngineDeps::default())
            .expect("barman engine")
    }

    #[tokio::test]
    async fn a_full_backup_checks_then_backs_up_then_copies_to_s3() {
        let directory = tempfile::tempdir().expect("tempdir");
        let barman_argv = directory.path().join("barman.argv");
        let barman_env = directory.path().join("barman.env");
        let cloud_argv = directory.path().join("cloud.argv");
        let cloud_env = directory.path().join("cloud.env");
        let barman_bin = test_support::stub_program(
            directory.path(),
            "barman",
            &barman_argv,
            &barman_env,
            "case \"$1\" in\n  list-backup) echo 'pg-core 20260101T030000 - Fri Jan 01 03:00:00 2026 - Size: 42' ;;\n  *) exit 0 ;;\nesac\nexit 0\n",
        );
        let cloud_bin = test_support::stub_program(
            directory.path(),
            "barman-cloud-backup",
            &cloud_argv,
            &cloud_env,
            "exit 0\n",
        );
        let barman_value = barman_bin.to_string_lossy().into_owned();
        let cloud_value = cloud_bin.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
                ("BARMAN_SERVER", "pg-core"),
            ],
        ));
        let engine = engine(Arc::clone(&config), spawn_runner());
        let result = engine
            .trigger_backup(BackupTarget::PostgresCore, BackupKind::Full)
            .await
            .expect("backup");
        assert_eq!(result.storage_targets, vec!["primary-s3".to_owned()]);
        assert_eq!(result.size_bytes, None);

        let calls = test_support::recorded_argv(&barman_argv);
        assert!(calls.contains(&"check".to_owned()), "{calls:?}");
        assert!(calls.contains(&"backup".to_owned()), "{calls:?}");
        assert!(calls.contains(&"pg-core".to_owned()), "{calls:?}");
        assert!(!calls.contains(&"--incremental".to_owned()), "{calls:?}");

        let cloud_args = test_support::recorded_argv(&cloud_argv);
        assert!(
            cloud_args.contains(&"--cloud-provider".to_owned()),
            "{cloud_args:?}"
        );
        assert!(cloud_args.contains(&"aws-s3".to_owned()), "{cloud_args:?}");
        assert!(
            cloud_args.contains(&"--endpoint-url".to_owned()),
            "{cloud_args:?}"
        );
        assert!(
            cloud_args.contains(&"s3://test-bucket/prod".to_owned()),
            "{cloud_args:?}"
        );
        assert!(cloud_args.contains(&"pg-core".to_owned()), "{cloud_args:?}");
        for call in &cloud_args {
            assert!(!call.contains(test_support::S3_SECRET), "{call}");
        }
        let env = test_support::recorded_env(&cloud_env);
        assert_eq!(
            env.get("AWS_SECRET_ACCESS_KEY").map(String::as_str),
            Some(test_support::S3_SECRET)
        );
        assert_eq!(
            env.get("WALG_S3_PREFIX").map(String::as_str),
            Some("s3://test-bucket/prod/postgres_core")
        );
    }

    #[tokio::test]
    async fn a_delta_backup_uses_the_incremental_flag() {
        let directory = tempfile::tempdir().expect("tempdir");
        let argv = directory.path().join("barman.argv");
        let barman_bin = test_support::stub_program(
            directory.path(),
            "barman",
            &argv,
            &directory.path().join("barman.env"),
            "exit 0\n",
        );
        let cloud_bin = test_support::stub_program(
            directory.path(),
            "barman-cloud-backup",
            &directory.path().join("cloud.argv"),
            &directory.path().join("cloud.env"),
            "exit 0\n",
        );
        let barman_value = barman_bin.to_string_lossy().into_owned();
        let cloud_value = cloud_bin.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
            ],
        ));
        let engine = engine(config, spawn_runner());
        engine
            .trigger_backup(BackupTarget::PostgresCore, BackupKind::Delta)
            .await
            .expect("backup");
        let calls = test_support::recorded_argv(&argv);
        assert!(calls.contains(&"--incremental".to_owned()), "{calls:?}");
    }

    #[tokio::test]
    async fn list_backups_parses_the_barman_lines() {
        let directory = tempfile::tempdir().expect("tempdir");
        let barman_bin = test_support::stub_program(
            directory.path(),
            "barman",
            &directory.path().join("barman.argv"),
            &directory.path().join("barman.env"),
            "printf 'pg-core 20260101T030000 - Fri Jan 01 03:00:00 2026 - Size: 1.5 GiB\\npg-core 20260102T030000 - Sat Jan 02 03:00:00 2026 - Size: 42\\n'\n",
        );
        let cloud_bin = test_support::stub_program(
            directory.path(),
            "barman-cloud-backup",
            &directory.path().join("cloud.argv"),
            &directory.path().join("cloud.env"),
            "exit 0\n",
        );
        let barman_value = barman_bin.to_string_lossy().into_owned();
        let cloud_value = cloud_bin.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
            ],
        ));
        let engine = engine(config, spawn_runner());
        let backups = engine
            .list_backups(1, Some(BackupTarget::PostgresCore))
            .await
            .expect("list");
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].backup_id, "20260101T030000");
        assert_eq!(backups[0].size_bytes, Some(1_610_612_736));
    }

    #[tokio::test]
    async fn list_backups_reports_a_failed_command() {
        let directory = tempfile::tempdir().expect("tempdir");
        let barman_bin = test_support::stub_program(
            directory.path(),
            "barman",
            &directory.path().join("barman.argv"),
            &directory.path().join("barman.env"),
            "echo 'server not reachable' >&2\nexit 3\n",
        );
        let cloud_bin = test_support::stub_program(
            directory.path(),
            "barman-cloud-backup",
            &directory.path().join("cloud.argv"),
            &directory.path().join("cloud.env"),
            "exit 0\n",
        );
        let barman_value = barman_bin.to_string_lossy().into_owned();
        let cloud_value = cloud_bin.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
            ],
        ));
        let engine = engine(config, spawn_runner());
        let error = engine
            .list_backups(10, Some(BackupTarget::PostgresCore))
            .await
            .expect_err("list");
        assert!(error.to_string().contains("list-backup failed"), "{error}");
        assert!(
            error.to_string().contains("server not reachable"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn recover_picks_the_newest_backup_and_passes_the_target_time() {
        let directory = tempfile::tempdir().expect("tempdir");
        let argv = directory.path().join("barman.argv");
        let barman_bin = test_support::stub_program(
            directory.path(),
            "barman",
            &argv,
            &directory.path().join("barman.env"),
            "case \"$1\" in\n  list-backup) echo 'pg-core 20260101T030000 - Fri Jan 01 03:00:00 2026 - Size: 42' ;;\n  *) exit 0 ;;\nesac\nexit 0\n",
        );
        let cloud_bin = test_support::stub_program(
            directory.path(),
            "barman-cloud-backup",
            &directory.path().join("cloud.argv"),
            &directory.path().join("cloud.env"),
            "exit 0\n",
        );
        let barman_value = barman_bin.to_string_lossy().into_owned();
        let cloud_value = cloud_bin.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
            ],
        ));
        let engine = engine(config, spawn_runner());
        let target_dir = directory.path().join("restore");
        let result = engine
            .recover(RecoverRequest {
                target: RecoveryTarget::PostgresCore,
                target_time: DateTime::parse_from_rfc3339("2026-11-03T09:55:00.000Z")
                    .expect("date")
                    .with_timezone(&Utc),
                latest: false,
                target_dir: target_dir.clone(),
                port: 55432,
            })
            .await
            .expect("recover");
        // Barman writes its own recovery settings; the drill starts the cluster as-is.
        assert!(result.recovery_conf.is_none());
        let calls = test_support::recorded_argv(&argv);
        assert!(calls.contains(&"recover".to_owned()), "{calls:?}");
        assert!(calls.contains(&"20260101T030000".to_owned()), "{calls:?}");
        assert!(
            calls.contains(&target_dir.to_string_lossy().to_string()),
            "{calls:?}"
        );
        assert!(calls.contains(&"--target-time".to_owned()), "{calls:?}");
        assert!(
            calls.contains(&"2026-11-03T09:55:00.000Z".to_owned()),
            "{calls:?}"
        );
    }

    #[tokio::test]
    async fn a_latest_recovery_does_not_pass_a_target_time() {
        let directory = tempfile::tempdir().expect("tempdir");
        let argv = directory.path().join("barman.argv");
        let barman_bin = test_support::stub_program(
            directory.path(),
            "barman",
            &argv,
            &directory.path().join("barman.env"),
            "case \"$1\" in\n  list-backup) echo 'pg-core 20260101T030000 - Fri Jan 01 03:00:00 2026 - Size: 42' ;;\n  *) exit 0 ;;\nesac\nexit 0\n",
        );
        let cloud_bin = test_support::stub_program(
            directory.path(),
            "barman-cloud-backup",
            &directory.path().join("cloud.argv"),
            &directory.path().join("cloud.env"),
            "exit 0\n",
        );
        let barman_value = barman_bin.to_string_lossy().into_owned();
        let cloud_value = cloud_bin.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
            ],
        ));
        let engine = engine(config, spawn_runner());
        engine
            .recover(RecoverRequest {
                target: RecoveryTarget::PostgresCore,
                target_time: Utc::now(),
                latest: true,
                target_dir: directory.path().join("restore"),
                port: 55432,
            })
            .await
            .expect("recover");
        let calls = test_support::recorded_argv(&argv);
        assert!(!calls.contains(&"--target-time".to_owned()), "{calls:?}");
    }

    #[test]
    fn a_missing_barman_binary_is_a_boot_precondition_error() {
        let directory = tempfile::tempdir().expect("tempdir");
        let missing = directory
            .path()
            .join("missing-barman")
            .to_string_lossy()
            .into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[("BARMAN_BIN", missing.as_str())],
        ));
        let runner: Arc<dyn CommandRunner> = Arc::new(test_support::RecordingRunner::ok());
        let error = match create_backup_engine(config, runner, EngineDeps::default()) {
            Ok(_) => panic!("missing barman must fail at boot"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("BARMAN_BIN"), "{error}");
        assert!(error.to_string().contains("was not found"), "{error}");
    }

    #[test]
    fn a_missing_barman_cloud_binary_is_a_boot_precondition_error() {
        let directory = tempfile::tempdir().expect("tempdir");
        let barman_bin = test_support::stub_program(
            directory.path(),
            "barman",
            &directory.path().join("barman.argv"),
            &directory.path().join("barman.env"),
            "exit 0\n",
        );
        let barman_value = barman_bin.to_string_lossy().into_owned();
        let missing = directory
            .path()
            .join("missing-cloud")
            .to_string_lossy()
            .into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", missing.as_str()),
            ],
        ));
        let runner: Arc<dyn CommandRunner> = Arc::new(test_support::RecordingRunner::ok());
        let error = match create_backup_engine(config, runner, EngineDeps::default()) {
            Ok(_) => panic!("missing barman-cloud must fail at boot"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("BARMAN_CLOUD_BIN"), "{error}");
    }

    #[tokio::test]
    async fn health_never_calls_wal_g_and_adds_the_audit_server_only_when_dedicated() {
        let directory = tempfile::tempdir().expect("tempdir");
        let barman = test_support::stub_program(
            directory.path(),
            "barman",
            &directory.path().join("barman.argv"),
            &directory.path().join("barman.env"),
            "exit 0\n",
        );
        let cloud = test_support::stub_program(
            directory.path(),
            "barman-cloud",
            &directory.path().join("cloud.argv"),
            &directory.path().join("cloud.env"),
            "exit 0\n",
        );
        let barman_value = barman.to_string_lossy().into_owned();
        let cloud_value = cloud.to_string_lossy().into_owned();
        let shared = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
            ],
        ));
        let runner = Arc::new(test_support::RecordingRunner::ok());
        let engine_runner: Arc<dyn CommandRunner> = runner.clone();
        let engine = BarmanEngine::new(shared, engine_runner, repository(), EngineDeps::default())
            .expect("engine");
        let health = engine.overview_health().await.expect("health");
        let ids: Vec<&str> = health
            .targets
            .iter()
            .map(|target| target.id.as_str())
            .collect();
        assert_eq!(ids, vec!["barman", "primary-s3", "postgres-primary"]);
        assert!(health.targets.iter().all(|target| target.healthy));
        assert!(health.healthy);
        // A Barman-only host has no wal-g binary: the object-store proof must come from the
        // daemon's own S3 client, never from `wal-g st ls`.
        assert!(
            !runner
                .calls()
                .iter()
                .any(|call| call.command.contains("wal-g")),
            "{:?}",
            runner.commands()
        );

        let dedicated = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
                ("PG_AUDIT_DATA_DIR", "/var/lib/postgresql/18/audit"),
                ("BARMAN_AUDIT_SERVER", "audit-primary"),
            ],
        ));
        let engine = BarmanEngine::new(
            dedicated,
            Arc::new(test_support::RecordingRunner::ok()),
            repository(),
            EngineDeps::default(),
        )
        .expect("engine");
        let health = engine.overview_health().await.expect("health");
        assert!(health
            .targets
            .iter()
            .any(|target| target.id.as_str() == "barman-audit"));
    }

    #[tokio::test]
    async fn recover_without_a_listed_backup_asks_barman_for_latest() {
        let directory = tempfile::tempdir().expect("tempdir");
        let argv = directory.path().join("barman.argv");
        let barman = test_support::stub_program(
            directory.path(),
            "barman",
            &argv,
            &directory.path().join("barman.env"),
            "exit 0\n",
        );
        let cloud = test_support::stub_program(
            directory.path(),
            "barman-cloud",
            &directory.path().join("cloud.argv"),
            &directory.path().join("cloud.env"),
            "exit 0\n",
        );
        let barman_value = barman.to_string_lossy().into_owned();
        let cloud_value = cloud.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
            ],
        ));
        let engine = engine(config, spawn_runner());
        engine
            .recover(RecoverRequest {
                target: RecoveryTarget::PostgresCore,
                target_time: Utc::now(),
                latest: true,
                target_dir: directory.path().join("restore"),
                port: 55432,
            })
            .await
            .expect("recover");
        let calls = test_support::recorded_argv(&argv);
        let recover_position = calls
            .iter()
            .position(|value| value == "recover")
            .expect("recover");
        assert_eq!(
            calls.get(recover_position + 2).map(String::as_str),
            Some("latest")
        );
        assert!(!calls.contains(&"--target-time".to_owned()));
    }

    #[tokio::test]
    async fn a_failed_recover_is_a_backup_error_naming_barman() {
        let directory = tempfile::tempdir().expect("tempdir");
        let barman = test_support::stub_program(
            directory.path(),
            "barman",
            &directory.path().join("barman.argv"),
            &directory.path().join("barman.env"),
            "case \"$1\" in\n  list-backup) echo 'pg-core 20260101T030000 - Fri Jan 01 03:00:00 2026 - Size: 42' ;;\n  recover) echo 'ERROR: backup not found' >&2; exit 3 ;;\n  *) exit 0 ;;\nesac\nexit 0\n",
        );
        let cloud = test_support::stub_program(
            directory.path(),
            "barman-cloud",
            &directory.path().join("cloud.argv"),
            &directory.path().join("cloud.env"),
            "exit 0\n",
        );
        let barman_value = barman.to_string_lossy().into_owned();
        let cloud_value = cloud.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
            ],
        ));
        let engine = engine(config, spawn_runner());
        let error = engine
            .recover(RecoverRequest {
                target: RecoveryTarget::PostgresCore,
                target_time: Utc::now(),
                latest: false,
                target_dir: directory.path().join("restore"),
                port: 55432,
            })
            .await
            .expect_err("recover failure");
        assert!(
            error.to_string().contains("barman recover failed"),
            "{error}"
        );
        assert!(error.to_string().contains("backup not found"), "{error}");
    }

    #[tokio::test]
    async fn reconstruct_runs_imports_the_barman_history() {
        let directory = tempfile::tempdir().expect("tempdir");
        let barman = test_support::stub_program(
            directory.path(),
            "barman",
            &directory.path().join("barman.argv"),
            &directory.path().join("barman.env"),
            "printf 'pg-core 20260101T030000 - Fri Jan 01 03:00:00 2026 - Size: 1.5 GiB\\n'\n",
        );
        let cloud = test_support::stub_program(
            directory.path(),
            "barman-cloud",
            &directory.path().join("cloud.argv"),
            &directory.path().join("cloud.env"),
            "exit 0\n",
        );
        let barman_value = barman.to_string_lossy().into_owned();
        let cloud_value = cloud.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
            ],
        ));
        let engine = engine(config, spawn_runner());
        let runs = engine.reconstruct_runs().await.expect("history");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].id, "20260101T030000");
        assert_eq!(runs[0].engine, "barman");
        assert_eq!(runs[0].status, "PASSED");
        assert_eq!(runs[0].size_bytes, Some(1_610_612_736));
    }

    #[tokio::test]
    async fn an_audit_recovery_uses_the_audit_server_name() {
        let directory = tempfile::tempdir().expect("tempdir");
        let argv = directory.path().join("barman.argv");
        let barman = test_support::stub_program(
            directory.path(),
            "barman",
            &argv,
            &directory.path().join("barman.env"),
            "case \"$1\" in\n  list-backup) echo 'pg-audit 20260101T030000 - Fri Jan 01 03:00:00 2026 - Size: 42' ;;\n  *) exit 0 ;;\nesac\nexit 0\n",
        );
        let cloud = test_support::stub_program(
            directory.path(),
            "barman-cloud",
            &directory.path().join("cloud.argv"),
            &directory.path().join("cloud.env"),
            "exit 0\n",
        );
        let barman_value = barman.to_string_lossy().into_owned();
        let cloud_value = cloud.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
                ("PG_AUDIT_DATA_DIR", "/var/lib/postgresql/18/audit"),
                ("BARMAN_AUDIT_SERVER", "audit-primary"),
            ],
        ));
        let engine = engine(config, spawn_runner());
        engine
            .recover(RecoverRequest {
                target: RecoveryTarget::AuditDb,
                target_time: Utc::now(),
                latest: false,
                target_dir: directory.path().join("restore-audit"),
                port: 55433,
            })
            .await
            .expect("recover");
        let calls = test_support::recorded_argv(&argv);
        assert!(calls.contains(&"audit-primary".to_owned()), "{calls:?}");
        assert!(!calls.contains(&"pg-audit".to_owned()), "{calls:?}");
        assert!(!calls.contains(&"127.0.0.1".to_owned()), "{calls:?}");
    }

    #[tokio::test]
    async fn prune_is_a_no_op_because_barman_owns_retention() {
        let directory = tempfile::tempdir().expect("tempdir");
        let barman = test_support::stub_program(
            directory.path(),
            "barman",
            &directory.path().join("barman.argv"),
            &directory.path().join("barman.env"),
            "exit 0\n",
        );
        let cloud = test_support::stub_program(
            directory.path(),
            "barman-cloud",
            &directory.path().join("cloud.argv"),
            &directory.path().join("cloud.env"),
            "exit 0\n",
        );
        let barman_value = barman.to_string_lossy().into_owned();
        let cloud_value = cloud.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "barman",
            &[
                ("BARMAN_BIN", barman_value.as_str()),
                ("BARMAN_CLOUD_BIN", cloud_value.as_str()),
            ],
        ));
        let runner = Arc::new(test_support::RecordingRunner::ok());
        let engine_runner: Arc<dyn CommandRunner> = runner.clone();
        let engine = BarmanEngine::new(config, engine_runner, repository(), EngineDeps::default())
            .expect("engine");
        engine
            .prune(BackupTarget::All, Some(BackupKind::Full))
            .await
            .expect("prune");
        assert!(runner.calls().is_empty(), "{:?}", runner.commands());
    }
}
