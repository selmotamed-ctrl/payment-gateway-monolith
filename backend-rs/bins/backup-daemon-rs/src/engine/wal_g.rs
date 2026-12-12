//! The `wal-g` engine. Port of the `WalGEngine` class in
//! `deploy/backup-daemon/src/backupEngine.ts`.
//!
//! WAL-G owns the base backups and the WAL archive in the configured S3 prefix; the daemon drives
//! it as a subprocess and keeps the same result types the `pg-native` engine returns, so the job
//! queue, catalog, `/v1/overview` and drill runner do not care which engine is selected:
//!
//! * `wal-g backup-push [--delta] <PGDATA>` for a full/delta backup, followed by `wal-g st ls`
//!   (bucket reachability) and the optional `rclone`/`rsync` off-site mirror;
//! * `wal-g backup-list --json` for `listBackups`, `reconstruct_runs` and the drill's backup pick;
//! * `wal-g delete retain FULL <count> --confirm` for policy pruning;
//! * `wal-g backup-fetch <dir> LATEST` plus a generated `restore_command` that calls
//!   `wal-g wal-fetch %f %p`, for the restore drill.
//!
//! WAL *push* in WAL-G mode is PostgreSQL's `archive_command` (`wal-g wal-push %p`), owned by the
//! deployment exactly as in TS; the builder for it lives in `alternate` so the contract is
//! testable, but the daemon never substitutes itself for the archiver.
//!
//! Credentials travel only in the child's environment (`WALG_LIBSODIUM_KEY`, `AWS_*`,
//! `PGPASSWORD`) or in `WALG_ENV_FILE`/`WALG_ENV_FILE_AUDIT`, exactly like the TS daemon. Nothing in
//! this module ever puts a secret on argv; `restore_command` prefers the env file so the generated
//! `recovery.conf` does not have to carry one.
//!
//! Deviation from TS: `AWS_REGION` follows `BACKUP_PRIMARY_S3_REGION` (same default `us-east-1`)
//! instead of being hardcoded, so a non-default AWS region works for both the S3 tier and WAL-G.

use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::artifacts::ArtifactRepository;
use crate::catalog::BackupRun;
use crate::command_runner::{CommandRunner, RunOptions};
use crate::config::{is_audit_dedicated_cluster, Config};
use crate::crypto::master_key_from_hex;
use crate::engine::alternate::{
    self, bounded_stdout, build_wal_g_backup_command, build_wal_g_backup_fetch_command,
    build_wal_g_list_backups_command, build_wal_g_mirror_command, build_wal_g_prune_command,
    build_wal_g_verify_bucket_command, failure_text, postgres_primary_target,
    trigger_redis_snapshot, wal_g_environment, wal_g_s3_prefix,
};
use crate::engine::{
    expand_targets, parse_field_row, run_checked, wal_health_for, BackupEngine,
    BackupExecutionResult, BackupKind, BackupStorageTarget, BackupSummary, BackupTarget,
    EngineDeps, EngineError, EngineFuture, EngineHealth, PolicyView, RecoverLogicalRequest,
    RecoverRequest, RecoverResult,
};
use crate::logical_dump::{LogicalDumpDeps, LogicalDumper};
use crate::pg_tools::run_tool;
use crate::wal_names::pg_recovery_timestamp;

type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

pub struct WalGEngine {
    config: Arc<Config>,
    runner: Arc<dyn CommandRunner>,
    repository: Arc<ArtifactRepository>,
    dumper: LogicalDumper,
    policy: Option<Arc<dyn Fn() -> PolicyView + Send + Sync>>,
    wal_g_bin: String,
}

impl WalGEngine {
    /// Fails at boot when `WALG_BIN` cannot be resolved: a backup daemon that starts and only then
    /// discovers it has no WAL-G binary reports a successful deployment and fails its first backup.
    pub fn new(
        config: Arc<Config>,
        runner: Arc<dyn CommandRunner>,
        repository: Arc<ArtifactRepository>,
        deps: EngineDeps,
    ) -> Result<Self, EngineError> {
        let wal_g_bin = crate::engine::require_program(&config.walg_bin, "WALG_BIN", "wal-g")?;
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
            policy: deps.get_policy,
            wal_g_bin,
        })
    }

    async fn backup_target(
        &self,
        target: BackupTarget,
        kind: BackupKind,
    ) -> Result<(Vec<String>, Option<String>), EngineError> {
        let backup = build_wal_g_backup_command(&self.config, &self.wal_g_bin, target, kind)?;
        let result = match run_checked(self.runner.as_ref(), &backup, target, kind).await {
            Ok(result) => result,
            Err(error) => {
                if kind == BackupKind::Delta {
                    // WAL-G delta backups require a prior base backup; say so instead of silently
                    // turning the requested delta into a full backup.
                    return Err(EngineError::backup(
                        format!("{error} (delta backup may require a base backup)"),
                        target,
                        kind,
                    ));
                }
                return Err(error);
            }
        };
        let verify = build_wal_g_verify_bucket_command(&self.config, &self.wal_g_bin, target);
        run_checked(self.runner.as_ref(), &verify, target, kind).await?;

        let mut storage_targets = vec!["primary-s3".to_owned()];
        if let Some(mirror) = build_wal_g_mirror_command(&self.config, target) {
            // The off-site vault is optional: a primary WAL-G backup that already succeeded must
            // not be reported as failed because the mirror is unreachable.
            if run_checked(self.runner.as_ref(), &mirror, target, kind)
                .await
                .is_ok()
            {
                storage_targets.push("secondary-ssh".to_owned());
            }
        }
        let start_lsn = parse_field_row(&bounded_stdout(&result.stdout))
            .into_iter()
            .next()
            .filter(|value| alternate::looks_like_lsn(value));
        Ok((storage_targets, start_lsn))
    }
}

impl BackupEngine for WalGEngine {
    fn overview_health(&self) -> EngineFuture<'_, EngineHealth> {
        Box::pin(async move {
            let mut targets: Vec<BackupStorageTarget> = vec![
                super::check_target(
                    self.runner.as_ref(),
                    "primary-s3",
                    "Primary S3 Bucket",
                    "s3",
                    &build_wal_g_verify_bucket_command(
                        &self.config,
                        &self.wal_g_bin,
                        BackupTarget::PostgresCore,
                    ),
                )
                .await,
                postgres_primary_target(&self.config, self.runner.as_ref()).await,
            ];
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
            let mut start_lsn: Option<String> = None;
            for requested_target in requested {
                if requested_target == BackupTarget::Redis {
                    let mut targets = trigger_redis_snapshot(
                        &self.config,
                        self.runner.as_ref(),
                        requested_target,
                        kind,
                    )
                    .await?;
                    storage_targets.append(&mut targets);
                    continue;
                }
                if requested_target == BackupTarget::AuditDb
                    && !is_audit_dedicated_cluster(&self.config)
                {
                    // Shared cluster: the audit database is inside the core physical backup; take a
                    // standalone logical dump so it stays independently restorable.
                    let (targets, _bytes, _skipped) = self
                        .dumper
                        .backup_shared_audit("wal-g", target == BackupTarget::All)
                        .await
                        .map_err(|error| EngineError::backup(error, target, kind))?;
                    storage_targets.extend(targets);
                    continue;
                }
                let (targets, lsn) = self.backup_target(requested_target, kind).await?;
                storage_targets.extend(targets);
                if requested_target == BackupTarget::PostgresCore || start_lsn.is_none() {
                    start_lsn = lsn;
                }
            }
            storage_targets.sort();
            storage_targets.dedup();
            Ok(BackupExecutionResult {
                // WAL-G does not report an artifact size; the list command does.
                size_bytes: None,
                start_lsn,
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
            let command = build_wal_g_list_backups_command(&self.config, &self.wal_g_bin, target);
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
                        format!("backup-list failed: {error}"),
                        target,
                        BackupKind::Full,
                    )
                })?;
            if result.code != 0 {
                return Err(EngineError::backup(
                    failure_text("backup-list", &result),
                    target,
                    BackupKind::Full,
                ));
            }
            Ok(
                alternate::parse_wal_g_backup_list(&bounded_stdout(&result.stdout))
                    .into_iter()
                    .take(limit)
                    .collect(),
            )
        })
    }

    fn recover(&self, request: RecoverRequest) -> EngineFuture<'_, RecoverResult> {
        Box::pin(async move {
            let target = request.target.as_backup_target();
            let fetch = build_wal_g_backup_fetch_command(
                &self.config,
                &self.wal_g_bin,
                target,
                &request.target_dir,
            );
            run_tool(self.runner.as_ref(), &fetch, "backup-fetch")
                .await
                .map_err(|message| EngineError::backup(message, target, BackupKind::Full))?;

            let prefix = wal_g_s3_prefix(&self.config, target);
            let env_file = if target == BackupTarget::AuditDb {
                self.config
                    .walg_env_file_audit
                    .as_deref()
                    .or(self.config.walg_env_file.as_deref())
            } else {
                self.config.walg_env_file.as_deref()
            };
            // restore_command is a postgresql.conf single-quoted literal: every inner quote must be
            // doubled. With WALG_ENV_FILE configured the secrets stay in that 0640 file and only the
            // (non-secret) prefix is on the line.
            let wal_fetch = match env_file {
                Some(file) => format!(
                    "WALG_S3_PREFIX={} sh -c {}",
                    alternate::shell_quote(&prefix),
                    alternate::shell_quote(&format!(
                        "set -a; . {}; exec {} wal-fetch %f %p",
                        alternate::shell_quote(file),
                        alternate::shell_quote(&self.wal_g_bin)
                    ))
                ),
                None => {
                    let assignments: Vec<String> = wal_g_environment(&self.config, target)
                        .into_iter()
                        .filter(|(key, _)| key.starts_with("WALG_") || key.starts_with("AWS_"))
                        .map(|(key, value)| format!("{key}={}", alternate::shell_quote(&value)))
                        .collect();
                    format!(
                        "{} {} wal-fetch %f %p",
                        assignments.join(" "),
                        alternate::shell_quote(&self.wal_g_bin)
                    )
                }
            };
            let restore_command = wal_fetch.replace('\'', "''");
            let recovery_conf = format!(
                "restore_command = '{}'\n{}",
                restore_command,
                if request.latest {
                    String::new()
                } else {
                    format!(
                        "recovery_target_time = '{}'\nrecovery_target_action = 'promote'\n",
                        pg_recovery_timestamp(request.target_time)
                    )
                }
            );
            Ok(RecoverResult {
                replayed_lsn: None,
                recovery_conf: Some(recovery_conf),
                initialized_empty_dir: false,
            })
        })
    }

    fn restore_logical(&self, request: RecoverLogicalRequest) -> EngineFuture<'_, (bool, String)> {
        Box::pin(async move { Ok(self.dumper.restore_latest(&request).await) })
    }

    fn prune(&self, target: BackupTarget, kind: Option<BackupKind>) -> EngineFuture<'_, ()> {
        Box::pin(async move {
            if kind.unwrap_or(BackupKind::Full) != BackupKind::Full {
                return Ok(());
            }
            let policy = self.policy.as_ref().map(|get| get());
            let wants_audit = is_audit_dedicated_cluster(&self.config);
            // The shared audit database has no WAL-G backup set of its own to prune.
            let targets: Vec<BackupTarget> = match target {
                BackupTarget::All => {
                    let mut targets = vec![BackupTarget::PostgresCore];
                    if wants_audit {
                        targets.push(BackupTarget::AuditDb);
                    }
                    targets
                }
                BackupTarget::Redis => Vec::new(),
                BackupTarget::AuditDb if !wants_audit => Vec::new(),
                other => vec![other],
            };
            for prune_target in targets {
                let command =
                    build_wal_g_prune_command(&self.config, &self.wal_g_bin, prune_target, policy);
                run_checked(
                    self.runner.as_ref(),
                    &command,
                    prune_target,
                    BackupKind::Full,
                )
                .await?;
            }
            Ok(())
        })
    }

    fn reconstruct_runs(&self) -> EngineFuture<'_, Vec<BackupRun>> {
        Box::pin(async move {
            let command = build_wal_g_list_backups_command(
                &self.config,
                &self.wal_g_bin,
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
                alternate::parse_wal_g_backup_list(&bounded_stdout(&result.stdout))
                    .into_iter()
                    .map(|summary| {
                        let started = DateTime::parse_from_rfc3339(&summary.started_at)
                            .map(|value| value.timestamp_millis())
                            .unwrap_or_default();
                        let completed = summary
                            .completed_at
                            .as_deref()
                            .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                            .map(|value| value.timestamp_millis());
                        BackupRun {
                            id: summary.backup_id,
                            target: "postgres_core".to_owned(),
                            kind: "full".to_owned(),
                            engine: "wal-g".to_owned(),
                            status: "PASSED".to_owned(),
                            started_at: summary.started_at,
                            completed_at: summary.completed_at,
                            duration_ms: completed
                                .map(|completed| completed.saturating_sub(started).max(0) as u64),
                            size_bytes: summary.size_bytes,
                            start_lsn: summary.start_lsn,
                            end_lsn: summary.end_lsn,
                            storage_targets: vec!["primary-s3".to_owned()],
                            error_message: None,
                        }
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
    use crate::engine::test_support::{self, RecordingRunner};
    use crate::engine::{create_backup_engine, BackupTarget, RecoveryTarget};

    fn repository() -> Arc<ArtifactRepository> {
        Arc::new(ArtifactRepository::new(vec![Arc::new(
            crate::artifacts::MemoryArtifactStore::new(
                "primary-s3",
                "Primary S3 Bucket",
                crate::artifacts::StoreKind::S3,
            ),
        )]))
    }

    fn spawn_runner() -> Arc<dyn CommandRunner> {
        Arc::new(SpawnCommandRunner::new(false, None))
    }

    fn stub_text(path: &std::path::Path) -> String {
        path.to_string_lossy().into_owned()
    }

    fn engine(config: std::sync::Arc<Config>, runner: Arc<dyn CommandRunner>) -> WalGEngine {
        WalGEngine::new(config, runner, repository(), EngineDeps::default()).expect("wal-g engine")
    }

    #[tokio::test]
    async fn a_full_backup_keeps_secrets_in_the_environment_and_reports_the_lsn() {
        let directory = tempfile::tempdir().expect("tempdir");
        let argv = directory.path().join("wal-g.argv");
        let env = directory.path().join("wal-g.env");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &argv,
            &env,
            "case \"$1\" in\n  backup-push) printf '0/1500000\\n' ;;\n  st) exit 0 ;;\n  *) exit 0 ;;\nesac\nexit 0\n",
        );
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("WALG_BIN", stub_text(&stub).as_str()),
                ("PG_DATA_DIR", "/var/lib/postgresql/18/main"),
            ],
        ));
        let engine = engine(Arc::clone(&config), spawn_runner());
        let result = engine
            .trigger_backup(BackupTarget::PostgresCore, BackupKind::Full)
            .await
            .expect("backup");
        assert_eq!(result.storage_targets, vec!["primary-s3".to_owned()]);
        assert_eq!(result.start_lsn.as_deref(), Some("0/1500000"));
        assert_eq!(result.size_bytes, None);

        let calls = test_support::recorded_argv(&argv);
        assert!(calls.contains(&"backup-push".to_owned()), "{calls:?}");
        assert!(
            calls.contains(&"/var/lib/postgresql/18/main".to_owned()),
            "{calls:?}"
        );
        // `wal-g st ls` proves the bucket before the run is considered successful.
        assert!(calls.contains(&"st".to_owned()), "{calls:?}");
        // No credential ever reaches argv.
        for call in &calls {
            assert!(!call.contains(test_support::S3_SECRET), "{call}");
            assert!(!call.contains(test_support::ENCRYPTION_KEY_HEX), "{call}");
        }
        let recorded = test_support::recorded_env(&env);
        assert_eq!(
            recorded.get("WALG_S3_PREFIX").map(String::as_str),
            Some("s3://test-bucket/prod/postgres_core")
        );
        assert_eq!(
            recorded.get("WALG_LIBSODIUM_KEY").map(String::as_str),
            Some(test_support::ENCRYPTION_KEY_HEX)
        );
        assert_eq!(
            recorded.get("AWS_SECRET_ACCESS_KEY").map(String::as_str),
            Some(test_support::S3_SECRET)
        );
    }

    #[tokio::test]
    async fn a_delta_failure_explains_the_missing_base_backup() {
        let directory = tempfile::tempdir().expect("tempdir");
        let argv = directory.path().join("wal-g.argv");
        let env = directory.path().join("wal-g.env");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &argv,
            &env,
            "case \"$1\" in\n  backup-push) echo 'ERROR: no base backup' >&2; exit 1 ;;\n  *) exit 0 ;;\nesac\n",
        );
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[("WALG_BIN", stub_text(&stub).as_str())],
        ));
        let engine = engine(config, spawn_runner());
        let error = engine
            .trigger_backup(BackupTarget::PostgresCore, BackupKind::Delta)
            .await
            .expect_err("delta");
        assert!(
            error
                .to_string()
                .contains("(delta backup may require a base backup)"),
            "{error}"
        );
        assert!(error.to_string().contains("no base backup"), "{error}");
    }

    #[tokio::test]
    async fn the_off_site_mirror_is_reported_and_its_failure_is_best_effort() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "exit 0\n",
        );
        let runner = Arc::new(RecordingRunner::ok());
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("WALG_BIN", stub_text(&stub).as_str()),
                ("BACKUP_SECONDARY_SSH_TARGET", "rclone:offsite:pg"),
            ],
        ));
        let engine = WalGEngine::new(config, runner.clone(), repository(), EngineDeps::default())
            .expect("engine");
        let result = engine
            .trigger_backup(BackupTarget::PostgresCore, BackupKind::Full)
            .await
            .expect("backup");
        assert_eq!(
            result.storage_targets,
            vec!["primary-s3".to_owned(), "secondary-ssh".to_owned()]
        );
        let calls = runner.calls();
        let mirror = calls
            .iter()
            .find(|call| call.command == "rclone")
            .expect("mirror");
        assert_eq!(mirror.args[0], "copy");
        assert!(mirror.args.contains(&"offsite:pg".to_owned()));
        assert!(mirror
            .args
            .contains(&"s3://test-bucket/prod/postgres_core".to_owned()));
        assert!(
            mirror
                .env
                .iter()
                .any(|(key, value)| key == "AWS_SECRET_ACCESS_KEY"
                    && value == test_support::S3_SECRET)
        );
        for argument in &mirror.args {
            assert!(!argument.contains(test_support::S3_SECRET), "{argument}");
        }
    }

    #[tokio::test]
    async fn a_failing_mirror_does_not_fail_a_good_backup() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "exit 0\n",
        );
        let runner = Arc::new(RecordingRunner::new(|command, _args| {
            if command == "rclone" {
                crate::command_runner::CommandResult {
                    code: 1,
                    stdout: String::new(),
                    stderr: "link down".to_owned(),
                }
            } else {
                crate::command_runner::CommandResult {
                    code: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                }
            }
        }));
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("WALG_BIN", stub_text(&stub).as_str()),
                ("BACKUP_SECONDARY_SSH_TARGET", "rclone:offsite:pg"),
            ],
        ));
        let engine =
            WalGEngine::new(config, runner, repository(), EngineDeps::default()).expect("engine");
        let result = engine
            .trigger_backup(BackupTarget::PostgresCore, BackupKind::Full)
            .await
            .expect("backup");
        assert_eq!(result.storage_targets, vec!["primary-s3".to_owned()]);
    }

    #[tokio::test]
    async fn list_backups_parses_the_json_document() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "case \"$1\" in\n  backup-list) cat <<'JSON'\n[{\"backup_name\":\"base_0001\",\"time\":\"2026-11-01T00:00:00Z\",\"start_lsn\":\"0/1000000\",\"end_lsn\":\"0/2000000\",\"size\":1048576}]\nJSON\n  ;;\n  *) exit 0 ;;\nesac\nexit 0\n",
        );
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[("WALG_BIN", stub_text(&stub).as_str())],
        ));
        let engine = engine(config, spawn_runner());
        let backups = engine
            .list_backups(10, Some(BackupTarget::PostgresCore))
            .await
            .expect("list");
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].backup_id, "base_0001");
        assert_eq!(backups[0].started_at, "2026-11-01T00:00:00.000Z");
        assert_eq!(backups[0].size_bytes, Some(1_048_576));
        assert_eq!(backups[0].start_lsn.as_deref(), Some("0/1000000"));
        // The limit is applied after parsing.
        assert!(engine
            .list_backups(0, Some(BackupTarget::PostgresCore))
            .await
            .expect("list")
            .is_empty());
    }

    #[tokio::test]
    async fn list_backups_reports_a_failed_command_without_leaking_secrets() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "echo 'bucket unreachable' >&2\nexit 5\n",
        );
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[("WALG_BIN", stub_text(&stub).as_str())],
        ));
        let engine = engine(config, spawn_runner());
        let error = engine
            .list_backups(10, Some(BackupTarget::PostgresCore))
            .await
            .expect_err("list");
        assert!(error.to_string().contains("backup-list failed"), "{error}");
        assert!(error.to_string().contains("bucket unreachable"), "{error}");
        assert!(!error.to_string().contains(test_support::S3_SECRET));
    }

    #[tokio::test]
    async fn recover_prefers_the_env_file_so_the_conf_carries_no_secret() {
        let directory = tempfile::tempdir().expect("tempdir");
        let env_file = directory.path().join("walg.env");
        std::fs::write(
            &env_file,
            format!(
                "AWS_SECRET_ACCESS_KEY={}\nWALG_LIBSODIUM_KEY={}\n",
                test_support::S3_SECRET,
                test_support::ENCRYPTION_KEY_HEX
            ),
        )
        .expect("env file");
        let argv = directory.path().join("wal-g.argv");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &argv,
            &directory.path().join("wal-g.env"),
            "exit 0\n",
        );
        let env_file_value = env_file.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("WALG_BIN", stub_text(&stub).as_str()),
                ("WALG_ENV_FILE", env_file_value.as_str()),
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
        let conf = result.recovery_conf.expect("recovery conf");
        assert!(conf.contains("wal-fetch %f %p"), "{conf}");
        let env_file_text = env_file.to_string_lossy().into_owned();
        assert!(conf.contains(env_file_text.as_str()), "{conf}");
        assert!(conf.contains("recovery_target_time"), "{conf}");
        assert!(!conf.contains(test_support::S3_SECRET), "{conf}");
        assert!(!conf.contains(test_support::ENCRYPTION_KEY_HEX), "{conf}");
        let calls = test_support::recorded_argv(&argv);
        assert!(calls.contains(&"backup-fetch".to_owned()), "{calls:?}");
        assert!(calls.contains(&"LATEST".to_owned()), "{calls:?}");
        assert!(
            calls.contains(&target_dir.to_string_lossy().to_string()),
            "{calls:?}"
        );
    }

    #[tokio::test]
    async fn recover_without_an_env_file_quotes_the_values_for_postgresql_conf() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "exit 0\n",
        );
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[("WALG_BIN", stub_text(&stub).as_str())],
        ));
        let engine = engine(config, spawn_runner());
        let result = engine
            .recover(RecoverRequest {
                target: RecoveryTarget::PostgresCore,
                target_time: Utc::now(),
                latest: true,
                target_dir: directory.path().join("restore"),
                port: 55432,
            })
            .await
            .expect("recover");
        let conf = result.recovery_conf.expect("recovery conf");
        assert!(conf.contains("WALG_S3_PREFIX="), "{conf}");
        assert!(
            conf.contains("''"),
            "postgresql.conf quoting missing: {conf}"
        );
        assert!(conf.contains("wal-fetch %f %p"), "{conf}");
        // `latest` replays everything and must not stop at a time.
        assert!(!conf.contains("recovery_target_time"), "{conf}");
    }

    #[tokio::test]
    async fn a_redis_target_snapshots_and_uploads_to_the_core_prefix() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "exit 0\n",
        );
        let runner = Arc::new(RecordingRunner::ok());
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("WALG_BIN", stub_text(&stub).as_str()),
                ("REDIS_URL", "redis://127.0.0.1:6379"),
            ],
        ));
        let engine = WalGEngine::new(config, runner.clone(), repository(), EngineDeps::default())
            .expect("engine");
        let result = engine
            .trigger_backup(BackupTarget::Redis, BackupKind::Full)
            .await
            .expect("redis backup");
        assert_eq!(
            result.storage_targets,
            vec!["primary-s3".to_owned(), "redis".to_owned()]
        );
        let calls = runner.calls();
        // The advisory `INFO persistence` preflight runs first, then
        // `redis-cli -h <host> -p <port> BGSAVE`, exactly like `buildRedisSnapshotCommand` in TS.
        let probe = calls
            .iter()
            .find(|call| call.command == "redis-cli" && call.args.contains(&"INFO".to_owned()))
            .expect("redis INFO persistence preflight");
        assert_eq!(
            probe.args,
            vec![
                "-h".to_owned(),
                "127.0.0.1".to_owned(),
                "-p".to_owned(),
                "6379".to_owned(),
                "INFO".to_owned(),
                "persistence".to_owned(),
            ]
        );
        let snapshot = calls
            .iter()
            .find(|call| call.command == "redis-cli" && call.args.contains(&"BGSAVE".to_owned()))
            .expect("redis-cli snapshot");
        assert_eq!(
            snapshot.args,
            vec![
                "-h".to_owned(),
                "127.0.0.1".to_owned(),
                "-p".to_owned(),
                "6379".to_owned(),
                "BGSAVE".to_owned(),
            ]
        );
        let upload = calls
            .iter()
            .find(|call| call.command == "rclone")
            .expect("upload");
        assert_eq!(upload.args[0], "copyto");
        assert!(
            upload.args[2].ends_with("/redis/dump.rdb"),
            "{:?}",
            upload.args
        );
        assert!(
            upload
                .env
                .iter()
                .any(|(key, value)| key == "AWS_SECRET_ACCESS_KEY"
                    && value == test_support::S3_SECRET)
        );
        for argument in &upload.args {
            assert!(!argument.contains(test_support::S3_SECRET), "{argument}");
        }
    }

    #[tokio::test]
    async fn a_redis_upload_failure_names_rclone_and_the_prefix() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "exit 0\n",
        );
        let runner = Arc::new(RecordingRunner::new(|command, _args| {
            if command == "rclone" {
                crate::command_runner::CommandResult {
                    code: 1,
                    stdout: String::new(),
                    stderr: "no such bucket".to_owned(),
                }
            } else {
                crate::command_runner::CommandResult {
                    code: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                }
            }
        }));
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("WALG_BIN", stub_text(&stub).as_str()),
                ("REDIS_URL", "redis://127.0.0.1:6379"),
            ],
        ));
        let engine =
            WalGEngine::new(config, runner, repository(), EngineDeps::default()).expect("engine");
        let error = engine
            .trigger_backup(BackupTarget::Redis, BackupKind::Full)
            .await
            .expect_err("upload");
        assert!(
            error
                .to_string()
                .contains("Redis snapshot upload requires rclone"),
            "{error}"
        );
        assert!(error.to_string().contains("no such bucket"), "{error}");
    }

    #[tokio::test]
    async fn the_factory_wires_the_wal_g_engine() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "exit 0\n",
        );
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[("WALG_BIN", stub_text(&stub).as_str())],
        ));
        let engine = create_backup_engine(config, spawn_runner(), EngineDeps::default())
            .expect("factory wires wal-g");
        assert!(engine.repository().is_some());
        let result = engine
            .trigger_backup(BackupTarget::PostgresCore, BackupKind::Full)
            .await
            .expect("backup");
        assert_eq!(result.storage_targets, vec!["primary-s3".to_owned()]);
    }

    #[test]
    fn a_missing_binary_is_a_boot_precondition_error_not_a_panic() {
        let directory = tempfile::tempdir().expect("tempdir");
        let missing = directory
            .path()
            .join("does-not-exist")
            .to_string_lossy()
            .to_string();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[("WALG_BIN", missing.as_str())],
        ));
        let runner: Arc<dyn CommandRunner> = Arc::new(RecordingRunner::ok());
        let error = match create_backup_engine(config, runner, EngineDeps::default()) {
            Ok(_) => panic!("missing wal-g must fail at boot"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("WALG_BIN"), "{error}");
        assert!(error.to_string().contains("was not found"), "{error}");
        assert!(error.to_string().contains("wal-g"), "{error}");
    }

    #[tokio::test]
    async fn prune_uses_the_policy_retention_and_skips_a_shared_audit_target() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "exit 0\n",
        );
        let runner = Arc::new(RecordingRunner::ok());
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[("WALG_BIN", stub_text(&stub).as_str())],
        ));
        let engine = WalGEngine::new(
            config,
            runner.clone(),
            repository(),
            EngineDeps {
                get_policy: Some(Arc::new(|| PolicyView {
                    full_retention_days: 8,
                    wal_retention_days: 14,
                })),
                ..EngineDeps::default()
            },
        )
        .expect("engine");
        engine
            .prune(BackupTarget::All, Some(BackupKind::Full))
            .await
            .expect("prune");
        let calls = runner.calls();
        // 8 days rounds up to two weekly WAL-G backups; the shared audit database has no WAL-G
        // backup set of its own, so only the core prefix is pruned.
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert_eq!(
            calls[0].args,
            vec![
                "delete".to_owned(),
                "retain".to_owned(),
                "FULL".to_owned(),
                "2".to_owned(),
                "--confirm".to_owned(),
            ]
        );
        assert!(calls[0]
            .env
            .iter()
            .any(|(key, value)| key == "WALG_S3_PREFIX"
                && value == "s3://test-bucket/prod/postgres_core"));
        // A delta prune is a no-op (WAL-G keeps whole backups).
        engine
            .prune(BackupTarget::PostgresCore, Some(BackupKind::Delta))
            .await
            .expect("noop");
        assert_eq!(runner.calls().len(), 1);
    }

    #[test]
    fn a_relative_binary_name_is_resolved_through_path() {
        // `sh` exists on every POSIX host; the resolution returns an absolute path.
        let resolved = crate::engine::resolve_program("sh").expect("sh on PATH");
        assert!(resolved.is_absolute(), "{}", resolved.display());
        assert!(crate::engine::resolve_program("this-binary-does-not-exist-4242").is_none());
    }

    #[tokio::test]
    async fn a_dedicated_audit_target_needs_its_own_data_directory() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "exit 0\n",
        );
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("WALG_BIN", stub_text(&stub).as_str()),
                ("PG_AUDIT_HOST", "10.0.0.9"),
            ],
        ));
        let engine = engine(config, spawn_runner());
        let error = engine
            .trigger_backup(BackupTarget::AuditDb, BackupKind::Full)
            .await
            .expect_err("audit data dir");
        assert!(error.to_string().contains("PG_AUDIT_DATA_DIR"), "{error}");
    }

    #[test]
    fn backup_data_dir_is_reachable_from_the_module_contract() {
        let directory = tempfile::tempdir().expect("tempdir");
        let config = test_support::config(directory.path(), "wal-g", &[]);
        assert!(alternate::backup_data_dir(&config, BackupTarget::PostgresCore).is_ok());
    }

    #[tokio::test]
    async fn an_audit_backup_uses_the_audit_data_directory_and_prefix() {
        let directory = tempfile::tempdir().expect("tempdir");
        let argv = directory.path().join("wal-g.argv");
        let env = directory.path().join("wal-g.env");
        let stub = test_support::stub_program(directory.path(), "wal-g", &argv, &env, "exit 0\n");
        let stub_value = stub.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("WALG_BIN", stub_value.as_str()),
                ("PG_AUDIT_DATA_DIR", "/var/lib/postgresql/18/audit"),
            ],
        ));
        let engine = engine(config, spawn_runner());
        let result = engine
            .trigger_backup(BackupTarget::AuditDb, BackupKind::Full)
            .await
            .expect("audit backup");
        assert_eq!(result.storage_targets, vec!["primary-s3".to_owned()]);
        let calls = test_support::recorded_argv(&argv);
        assert!(calls.contains(&"backup-push".to_owned()), "{calls:?}");
        assert!(
            calls.contains(&"/var/lib/postgresql/18/audit".to_owned()),
            "{calls:?}"
        );
        let recorded = test_support::recorded_env(&env);
        assert_eq!(
            recorded.get("WALG_S3_PREFIX").map(String::as_str),
            Some("s3://test-bucket/prod/audit_db")
        );
        assert_eq!(
            recorded.get("PGDATA").map(String::as_str),
            Some("/var/lib/postgresql/18/audit")
        );
    }

    #[tokio::test]
    async fn recover_for_the_audit_target_prefers_the_audit_env_file() {
        let directory = tempfile::tempdir().expect("tempdir");
        let core_env = directory.path().join("walg.env");
        let audit_env = directory.path().join("walg-audit.env");
        std::fs::write(&core_env, "AWS_SECRET_ACCESS_KEY=core-secret\n").expect("core env");
        std::fs::write(&audit_env, "AWS_SECRET_ACCESS_KEY=audit-secret\n").expect("audit env");
        let argv = directory.path().join("wal-g.argv");
        let env = directory.path().join("wal-g.env");
        let stub = test_support::stub_program(directory.path(), "wal-g", &argv, &env, "exit 0\n");
        let stub_value = stub.to_string_lossy().into_owned();
        let core_env_value = core_env.to_string_lossy().into_owned();
        let audit_env_value = audit_env.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("WALG_BIN", stub_value.as_str()),
                ("WALG_ENV_FILE", core_env_value.as_str()),
                ("WALG_ENV_FILE_AUDIT", audit_env_value.as_str()),
            ],
        ));
        let engine = engine(config, spawn_runner());
        let result = engine
            .recover(RecoverRequest {
                target: RecoveryTarget::AuditDb,
                target_time: Utc::now(),
                latest: true,
                target_dir: directory.path().join("restore-audit"),
                port: 55433,
            })
            .await
            .expect("audit recover");
        let conf = result.recovery_conf.expect("recovery conf");
        assert!(conf.contains(audit_env_value.as_str()), "{conf}");
        assert!(!conf.contains(core_env_value.as_str()), "{conf}");
        assert!(!conf.contains("audit-secret"), "{conf}");
        assert!(!conf.contains("core-secret"), "{conf}");
        let recorded = test_support::recorded_env(&env);
        assert_eq!(
            recorded.get("WALG_S3_PREFIX").map(String::as_str),
            Some("s3://test-bucket/prod/audit_db")
        );
    }

    #[tokio::test]
    async fn a_failed_backup_fetch_is_a_backup_error_and_never_a_recovery_conf() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "echo 'ERROR: no such base backup' >&2\nexit 2\n",
        );
        let stub_value = stub.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[("WALG_BIN", stub_value.as_str())],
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
            .expect_err("fetch failure");
        assert!(error.to_string().contains("backup-fetch failed"), "{error}");
        assert!(error.to_string().contains("no such base backup"), "{error}");
        assert!(!error.to_string().contains(test_support::S3_SECRET));
    }

    #[tokio::test]
    async fn reconstruct_runs_imports_the_wal_g_history_as_passed_runs() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "cat <<'JSON'\n[{\"backup_name\":\"base_0001\",\"time\":\"2026-11-01T02:00:00Z\",\"finish_time\":\"2026-11-01T02:10:00Z\",\"size\":2048,\"start_lsn\":\"0/1000000\",\"end_lsn\":\"0/2000000\"}]\nJSON\n",
        );
        let stub_value = stub.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[("WALG_BIN", stub_value.as_str())],
        ));
        let engine = engine(config, spawn_runner());
        let runs = engine.reconstruct_runs().await.expect("history");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].id, "base_0001");
        assert_eq!(runs[0].engine, "wal-g");
        assert_eq!(runs[0].status, "PASSED");
        assert_eq!(runs[0].kind, "full");
        assert_eq!(runs[0].duration_ms, Some(600_000));
        assert_eq!(runs[0].size_bytes, Some(2048));
        assert_eq!(runs[0].start_lsn.as_deref(), Some("0/1000000"));
    }

    #[tokio::test]
    async fn reconstruct_runs_is_empty_and_quiet_when_wal_g_is_unreachable() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "echo 'bucket unreachable' >&2\nexit 1\n",
        );
        let stub_value = stub.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[("WALG_BIN", stub_value.as_str())],
        ));
        let engine = engine(config, spawn_runner());
        assert!(engine
            .reconstruct_runs()
            .await
            .expect("best effort")
            .is_empty());
    }

    #[tokio::test]
    async fn overview_health_reports_the_wal_g_targets() {
        let directory = tempfile::tempdir().expect("tempdir");
        let stub = test_support::stub_program(
            directory.path(),
            "wal-g",
            &directory.path().join("wal-g.argv"),
            &directory.path().join("wal-g.env"),
            "exit 0\n",
        );
        let runner = Arc::new(RecordingRunner::ok());
        let stub_value = stub.to_string_lossy().into_owned();
        let config = std::sync::Arc::new(test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("WALG_BIN", stub_value.as_str()),
                ("REDIS_URL", "redis://127.0.0.1:6379"),
            ],
        ));
        let engine_runner: Arc<dyn crate::command_runner::CommandRunner> = runner.clone();
        let engine = WalGEngine::new(config, engine_runner, repository(), EngineDeps::default())
            .expect("engine");
        let health = engine.overview_health().await.expect("health");
        let ids: Vec<&str> = health
            .targets
            .iter()
            .map(|target| target.id.as_str())
            .collect();
        assert_eq!(ids, vec!["primary-s3", "postgres-primary", "redis"]);
        assert!(health.targets.iter().all(|target| target.healthy));
        assert!(health.healthy);
        assert_eq!(health.wal.archive_lag_seconds, 0);
    }
}
