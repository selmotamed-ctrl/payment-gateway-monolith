//! `backup-daemon-rs` — backup control plane, `pg-native` engine and restore drill.
//!
//! Routes and payloads are the TS daemon's contract (chapter 2 §8). mTLS runs in ntex/rustls with
//! the internal CA; the peer certificate is classified into the control or WAL plane before any
//! routing. `wal-fetch` is the `restore_command` helper that decrypts a segment out of the local
//! repository.

#![forbid(unsafe_code)]

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use clap::{Parser, Subcommand};
use tracing::{info, warn};

use backup_daemon::catalog::{
    create_default_policy, BackupCatalog, BackupRun, CatalogStore, CatalogStoreOptions,
};
use backup_daemon::command_runner::{CommandRunner, SpawnCommandRunner};
use backup_daemon::config::Config;
use backup_daemon::crypto::{master_key_from_hex, open_to_buffer};
use backup_daemon::drill::{DrillDependencies, DrillRunOptions, DrillRunner, RestoreDrillRunner};
use backup_daemon::engine::{create_backup_engine, BackupKind, BackupTarget, EngineDeps};
use backup_daemon::instance_lock::{acquire_instance_lock, InstanceLockDeps};
use backup_daemon::job_queue::JobQueue;
use backup_daemon::scheduler::BackupScheduler;
use backup_daemon::server::{BackupDaemonHandler, ServerOptions};
use backup_daemon::wal_names::{is_archivable_wal_file, WalTarget};
use backup_daemon::{artifacts, server};

#[derive(Parser, Debug)]
#[command(
    name = "backup-daemon-rs",
    version,
    about = "Backup control plane (Rust port)"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Run the mTLS/HTTP daemon.
    Serve,
    /// Enqueue one backup now and wait for it.
    Trigger {
        #[arg(long, default_value = "all")]
        target: String,
        #[arg(long, default_value = "full")]
        kind: String,
    },
    /// Run one restore drill now.
    Drill {
        #[arg(long)]
        latest: bool,
        #[arg(long)]
        target_time: Option<String>,
    },
    /// Print the catalog (runs, drills, policy) as JSON.
    Catalog,
    /// `restore_command` helper: decrypt one archived WAL file to a destination path.
    WalFetch {
        target: String,
        file: String,
        dest: PathBuf,
    },
    /// Restore one execution plane's encrypted vault objects from the backup repository into a
    /// target directory (verifies the plane manifest, escrow and every blob first).
    RestoreObjects {
        #[arg(long)]
        plane: String,
        #[arg(long)]
        target_dir: PathBuf,
    },
}

#[ntex::main(name = "backup-daemon-rs", signals = true)]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let cli = Cli::parse();
    match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => serve().await,
        Command::Trigger { target, kind } => trigger(&target, &kind).await,
        Command::Drill {
            latest,
            target_time,
        } => drill(latest, target_time.as_deref()).await,
        Command::Catalog => catalog().await,
        Command::WalFetch { target, file, dest } => wal_fetch(&target, &file, &dest).await,
        Command::RestoreObjects { plane, target_dir } => restore_objects(&plane, &target_dir).await,
    }
}

async fn restore_objects(plane: &str, target_dir: &Path) -> std::io::Result<()> {
    let config = Config::load_default().map_err(io_err)?;
    let runner: Arc<dyn CommandRunner> = Arc::new(SpawnCommandRunner::new(
        false,
        Some(config.command_timeout_ms),
    ));
    let repository = artifacts::build_repository(&config, Arc::clone(&runner)).map_err(io_err)?;
    let result = backup_daemon::object_storage::restore_object_storage_plane(
        &repository,
        plane,
        target_dir,
        &config.encryption_key_hex,
    )
    .await
    .map_err(io_err)?;
    println!("{}", serde_json::to_string(&result).unwrap_or_default());
    Ok(())
}

fn io_err(error: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(error.to_string())
}

fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn cli_clock() -> Arc<dyn Fn() -> DateTime<Utc> + Send + Sync> {
    Arc::new(Utc::now)
}

struct Runtime {
    config: Arc<Config>,
    catalog: Arc<CatalogStore>,
    engine: Arc<dyn backup_daemon::engine::BackupEngine>,
    drill_runner: Arc<RestoreDrillRunner>,
    clock: Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>,
    sync_object_storage: Option<backup_daemon::server::SyncObjectStorage>,
}

async fn build_runtime() -> std::io::Result<Runtime> {
    let config = Arc::new(Config::load_default().map_err(io_err)?);
    let runner: Arc<dyn CommandRunner> = Arc::new(SpawnCommandRunner::new(
        false,
        Some(config.command_timeout_ms),
    ));
    let repository =
        Arc::new(artifacts::build_repository(&config, Arc::clone(&runner)).map_err(io_err)?);
    let master = master_key_from_hex(&config.encryption_key_hex).map_err(io_err)?;
    let mirror: Option<Arc<dyn backup_daemon::catalog::CatalogMirror>> = Some(Arc::new(
        backup_daemon::catalog::RepositoryCatalogMirror::new(
            Arc::clone(&repository),
            master,
            config.staging_dir.clone(),
        ),
    ));
    let mut default_policy = create_default_policy();
    default_policy.full_cron = config.full_cron.clone();
    default_policy.delta_cron = config.delta_cron.clone();
    default_policy.drill_cron = config.drill_cron.clone();
    default_policy.full_retention_days = config.retention_full_count * 7;
    default_policy.wal_retention_days = config.retention_wal_days;
    default_policy.alert_lag_seconds = config.alert_lag_seconds;
    default_policy.updated_at = now_iso();
    let catalog = Arc::new(
        CatalogStore::load(CatalogStoreOptions {
            path: PathBuf::from(&config.catalog_path),
            default_policy,
            file_system: None,
            max_runs: None,
            max_drills: None,
            mirror,
            on_warning: Some(Box::new(|message| warn!("{message}"))),
        })
        .await,
    );
    if !catalog.is_persistent() {
        warn!(
            "catalog is running in memory only: {}",
            catalog
                .get_persistence_error()
                .unwrap_or_else(|| "unwritable path".to_owned())
        );
    }
    if catalog.is_recovered() {
        info!("catalog recovered from the signed copy on the storage tiers");
    }

    let clock = cli_clock();
    let engine = create_backup_engine(
        Arc::clone(&config),
        Arc::clone(&runner),
        EngineDeps {
            repository: Some(Arc::clone(&repository)),
            get_policy: Some({
                let catalog = Arc::clone(&catalog);
                Arc::new(move || {
                    let policy = catalog.get_policy();
                    backup_daemon::engine::PolicyView {
                        full_retention_days: policy.full_retention_days,
                        wal_retention_days: policy.wal_retention_days,
                    }
                })
            }),
            clock: Some(Arc::clone(&clock)),
        },
    )
    .map_err(io_err)?;

    // An empty catalog is a fresh host; a *recovered* catalog is a corrupt local file rebuilt from
    // the mirror and may be older than the repository. In both cases merge the manifests, which are
    // idempotent by run id, so a recent run that the mirror missed is not lost.
    if catalog.list_runs(1).is_empty() || catalog.was_recovered() {
        let rebuilt = engine.reconstruct_runs().await.unwrap_or_default();
        if !rebuilt.is_empty() {
            let count = catalog.import_runs(rebuilt).await;
            info!(
                recovered = catalog.was_recovered(),
                "rebuilt {count} backup run(s) from the repository manifests"
            );
        }
    }

    let drill_runner = Arc::new(RestoreDrillRunner::new(DrillDependencies {
        config: Arc::clone(&config),
        engine: Arc::clone(&engine),
        runner: Arc::clone(&runner),
        repository: Some(Arc::clone(&repository)),
        file_system: None,
        clock: Arc::clone(&clock),
        id_factory: None,
        sleep: None,
    }));
    let sync_object_storage = if backup_daemon::config::object_storage_backup_configured(&config) {
        let sync_config = Arc::clone(&config);
        let sync_repository = Arc::clone(&repository);
        let sync_runner = Arc::clone(&runner);
        let sync_clock = Arc::clone(&clock);
        let hook: backup_daemon::server::SyncObjectStorage = Arc::new(move || {
            let config = Arc::clone(&sync_config);
            let repository = Arc::clone(&sync_repository);
            let runner = Arc::clone(&sync_runner);
            let now = (sync_clock)();
            let future: backup_daemon::command_runner::BoxFuture<
                'static,
                Result<Vec<String>, String>,
            > = Box::pin(async move {
                let result = backup_daemon::object_storage::sync_object_storage(
                    &config,
                    &repository,
                    runner.as_ref(),
                    now,
                )
                .await?;
                if result.enabled {
                    tracing::info!(
                        copied = result.copied_blobs,
                        scanned = result.scanned_blobs,
                        active = result.active_objects,
                        "object-storage backup completed"
                    );
                    Ok(vec!["object-storage".to_owned()])
                } else {
                    if let Some(reason) = result.reason {
                        tracing::warn!(reason = reason.as_str(), "object-storage backup skipped");
                    }
                    Ok(Vec::new())
                }
            });
            future
        });
        Some(hook)
    } else {
        None
    };
    Ok(Runtime {
        config,
        catalog,
        engine,
        drill_runner,
        clock,
        sync_object_storage,
    })
}

async fn serve() -> std::io::Result<()> {
    let runtime = build_runtime().await?;
    let config = Arc::clone(&runtime.config);
    let listener_options = pg_http::net::listener_options_from_env().map_err(io_err)?;
    server::validate_listener_options(&config, listener_options).map_err(io_err)?;
    let readiness_release = release();
    let state_dir = Path::new(&config.catalog_path)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let lock = acquire_instance_lock(&state_dir.join("daemon.lock"), InstanceLockDeps::new())
        .await
        .map_err(io_err)?;

    let jobs = Arc::new(JobQueue::new(
        25,
        Some(state_dir.join("idempotency-keys.json")),
        {
            let clock = Arc::clone(&runtime.clock);
            Box::new(move || clock())
        },
    ));
    let restored = backup_daemon::startup::restore_job_state(&runtime.catalog, &jobs).await;
    if !restored.interrupted.is_empty() {
        warn!(
            "marked {} interrupted run(s) FAILED after the restart",
            restored.interrupted.len()
        );
    }
    info!(
        "restored {} idempotency key(s) for finished jobs",
        restored.restored_keys
    );
    let sweep = backup_daemon::startup::sweep_stale_staging(
        Path::new(&config.staging_dir),
        backup_daemon::startup::STAGING_MAX_AGE,
        std::time::SystemTime::now(),
    );
    if sweep.removed_entries > 0 || sweep.failed > 0 {
        info!(
            removed = sweep.removed_entries,
            bytes = sweep.removed_bytes,
            failed = sweep.failed,
            "swept stale backup staging entries"
        );
    }

    let scheduler = Arc::new(BackupScheduler::new(
        Arc::clone(&config),
        Arc::clone(&runtime.catalog),
        Arc::clone(&runtime.engine),
        Arc::clone(&runtime.drill_runner) as Arc<dyn backup_daemon::drill::DrillRunner>,
        Arc::clone(&jobs),
        Arc::clone(&runtime.clock),
        None,
        runtime.sync_object_storage.clone(),
    ));
    let mut options = ServerOptions::new(
        Arc::clone(&config),
        Arc::clone(&runtime.engine),
        Arc::clone(&runtime.drill_runner) as Arc<dyn backup_daemon::drill::DrillRunner>,
        Arc::clone(&runtime.catalog),
        Arc::clone(&jobs),
        Arc::clone(&runtime.clock),
    );
    options.scheduler = Some(Arc::clone(&scheduler));
    options.sync_object_storage = runtime.sync_object_storage.clone();
    let handler = BackupDaemonHandler::new(options);
    let state = handler.state();

    runtime.engine.start().await.map_err(io_err)?;
    scheduler.start();
    info!(
        "scheduler {} (tick={}ms)",
        if config.scheduler_enabled {
            "enabled"
        } else {
            "disabled"
        },
        config.scheduler_tick_ms
    );

    let result = server::serve_with_options(state, listener_options, readiness_release).await;
    scheduler.stop();
    let _ = runtime.engine.stop().await;
    runtime.catalog.when_mirrored().await;
    jobs.when_persisted().await;
    lock.release().await;
    result
}

fn release() -> String {
    std::env::var("APP_RELEASE")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "dev".to_owned())
}

async fn trigger(target: &str, kind: &str) -> std::io::Result<()> {
    let runtime = build_runtime().await?;
    let target = BackupTarget::parse(target)
        .ok_or_else(|| io_err("--target must be one of all, postgres_core, audit_db, redis"))?;
    let kind = BackupKind::parse(kind).ok_or_else(|| io_err("--kind must be full or delta"))?;
    let id = format!("cli-{}", Utc::now().timestamp_millis());
    runtime
        .catalog
        .add_run(BackupRun {
            id: id.clone(),
            target: target.as_str().to_owned(),
            kind: kind.as_str().to_owned(),
            engine: runtime.config.engine_mode.clone(),
            status: "RUNNING".to_owned(),
            started_at: now_iso(),
            completed_at: None,
            duration_ms: None,
            size_bytes: None,
            start_lsn: None,
            end_lsn: None,
            storage_targets: Vec::new(),
            error_message: None,
        })
        .await;
    match runtime.engine.trigger_backup(target, kind).await {
        Ok(result) => {
            runtime
                .catalog
                .update_run(
                    &id,
                    backup_daemon::catalog::RunPatch {
                        status: Some("PASSED".to_owned()),
                        completed_at: Some(now_iso()),
                        size_bytes: result.size_bytes,
                        start_lsn: result.start_lsn.clone(),
                        end_lsn: result.end_lsn.clone(),
                        storage_targets: Some(result.storage_targets.clone()),
                        ..backup_daemon::catalog::RunPatch::default()
                    },
                )
                .await;
            println!(
                "{}",
                serde_json::json!({
                    "status": "PASSED",
                    "sizeBytes": result.size_bytes,
                    "startLsn": result.start_lsn,
                    "endLsn": result.end_lsn,
                    "storageTargets": result.storage_targets,
                })
            );
            Ok(())
        }
        Err(error) => {
            // A tool can echo a credential in its stderr; the catalog and the CLI must not keep it.
            let message = backup_daemon::config::redact_text(
                &error.to_string(),
                &runtime.config.secret_values(),
            );
            runtime
                .catalog
                .update_run(
                    &id,
                    backup_daemon::catalog::RunPatch {
                        status: Some("FAILED".to_owned()),
                        completed_at: Some(now_iso()),
                        error_message: Some(message.clone()),
                        ..backup_daemon::catalog::RunPatch::default()
                    },
                )
                .await;
            Err(io_err(message))
        }
    }
}

async fn drill(latest: bool, target_time: Option<&str>) -> std::io::Result<()> {
    let runtime = build_runtime().await?;
    let target_time = match target_time {
        Some(value) => Some(
            DateTime::parse_from_rfc3339(value)
                .map_err(|_| io_err("--target-time must be an ISO-8601 timestamp"))?
                .with_timezone(&Utc),
        ),
        None => None,
    };
    let report = runtime
        .drill_runner
        .run(DrillRunOptions {
            id: None,
            requested_by: Some("cli".to_owned()),
            target_time,
            latest,
        })
        .await
        .map_err(io_err)?;
    let _ = runtime.catalog.add_drill(report.clone()).await;
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_owned())
    );
    if report.status == "PASSED" {
        Ok(())
    } else {
        Err(io_err(report.error_message.unwrap_or_else(|| {
            "restore drill failed a check".to_owned()
        })))
    }
}

async fn catalog() -> std::io::Result<()> {
    let runtime = build_runtime().await?;
    let snapshot: BackupCatalog = runtime.catalog.snapshot();
    println!(
        "{}",
        serde_json::to_string_pretty(&snapshot).unwrap_or_else(|_| "{}".to_owned())
    );
    Ok(())
}

async fn wal_fetch(target: &str, file: &str, destination: &Path) -> std::io::Result<()> {
    if !is_archivable_wal_file(file) {
        return Err(io_err(format!("refusing unsafe WAL file name: {file}")));
    }
    let config = Config::load_default().map_err(io_err)?;
    let runner: Arc<dyn CommandRunner> = Arc::new(SpawnCommandRunner::new(
        false,
        Some(config.command_timeout_ms),
    ));
    let repository = artifacts::build_repository(&config, Arc::clone(&runner)).map_err(io_err)?;
    let master = master_key_from_hex(&config.encryption_key_hex).map_err(io_err)?;
    let target = WalTarget::parse(target)
        .ok_or_else(|| io_err("WAL target must be postgres_core or audit_db"))?;
    let key = backup_daemon::wal_archive::wal_key(target, file);
    let sealed = tempfile::NamedTempFile::new().map_err(io_err)?;
    repository
        .get_file(&key, sealed.path())
        .await
        .map_err(io_err)?;
    let plain = open_to_buffer(
        sealed.path(),
        &master,
        &format!("wal:{}", target.as_str()),
        &format!("wal/{file}"),
        true,
    )
    .await
    .map_err(io_err)?;
    let len = plain.len() as u64;
    write_file_atomic_0600(destination, &plain)?;
    eprintln!("wal-fetch: restored {file} ({len} bytes)");
    Ok(())
}

/// Write decrypted WAL bytes to a `0600` temp sibling, fsync, and atomically rename into `destination`.
fn write_file_atomic_0600(destination: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;

    let parent = match destination.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temp.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    temp.as_file_mut().write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(destination).map_err(|error| error.error)?;
    Ok(())
}
