//! Real PostgreSQL 18 PITR lab for `pg-native`.
//!
//! This is the proof the small smoke tests cannot give: a real `initdb` cluster, a real
//! `pg_basebackup` through the daemon's engine, real archived WAL ingested into the encrypted
//! repository, a real kill, and two restores — one to the latest WAL (all rows) and one to a
//! timestamp before the last batch (PITR boundary). It is `#[ignore]` because it needs the
//! PostgreSQL 18 server/client binaries and a non-root user; run it with:
//!
//! ```text
//! PG_BIN_DIR=/usr/lib/postgresql/18/bin \
//!   cargo test -p backup-daemon-rs --test live_pg18_pitr_test -- --ignored --nocapture
//! ```
//!
//! `PG_BIN_DIR`, `initdb`, `pg_ctl`, `pg_basebackup`, `psql` and a free local port are required.
//! The test refuses to run as root (`initdb` does) and skips loudly when a tool is missing.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use backup_daemon::artifacts::build_repository;
use backup_daemon::command_runner::{CommandRunner, SpawnCommandRunner};
use backup_daemon::config::Config;
use backup_daemon::engine::{
    create_backup_engine, BackupEngine, BackupKind, BackupTarget, EngineDeps, RecoverRequest,
    RecoveryTarget,
};
use chrono::Utc;
use pg_config::Env;

fn pg_bin_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("PG_BIN_DIR") {
        let path = PathBuf::from(dir);
        if path.join("initdb").exists() {
            return Some(path);
        }
    }
    for candidate in [
        "/usr/lib/postgresql/18/bin",
        "/usr/lib/postgresql/17/bin",
        "/usr/local/pgsql/bin",
    ] {
        let path = PathBuf::from(candidate);
        if path.join("initdb").exists() {
            return Some(path);
        }
    }
    let output = Command::new("pg_config").arg("--bindir").output().ok()?;
    if output.status.success() {
        let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
        if path.join("initdb").exists() {
            return Some(path);
        }
    }
    None
}

fn tool(bin: &Path, name: &str) -> PathBuf {
    bin.join(name)
}

fn run(command: &Path, args: &[String], envs: &[(&str, String)]) -> Result<String, String> {
    let mut process = Command::new(command);
    process.args(args);
    for (key, value) in envs {
        process.env(key, value);
    }
    let output = process
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("{}: {error}", command.display()))?;
    if !output.status.success() {
        return Err(format!(
            "{} {:?} failed: {}",
            command.display(),
            args,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn psql(bin: &Path, port: u16, sql: &str) -> Result<String, String> {
    run(
        &tool(bin, "psql"),
        &[
            "-h".to_owned(),
            "127.0.0.1".to_owned(),
            "-p".to_owned(),
            port.to_string(),
            "-U".to_owned(),
            "postgres".to_owned(),
            "-d".to_owned(),
            "postgres".to_owned(),
            "-X".to_owned(),
            "-A".to_owned(),
            "-t".to_owned(),
            "-v".to_owned(),
            "ON_ERROR_STOP=1".to_owned(),
            "-c".to_owned(),
            sql.to_owned(),
        ],
        &[],
    )
}

fn start_cluster(bin: &Path, data: &Path, port: u16, options: &str) -> Result<(), String> {
    run(
        &tool(bin, "pg_ctl"),
        &[
            "-D".to_owned(),
            data.to_string_lossy().into_owned(),
            "-l".to_owned(),
            data.join("server.log").to_string_lossy().into_owned(),
            "-o".to_owned(),
            format!("-p {port} -k {} {options}", data.to_string_lossy()),
            "-w".to_owned(),
            "start".to_owned(),
        ],
        &[],
    )
    .map(|_| ())
}

fn stop_cluster(bin: &Path, data: &Path) {
    let _ = run(
        &tool(bin, "pg_ctl"),
        &[
            "-D".to_owned(),
            data.to_string_lossy().into_owned(),
            "-m".to_owned(),
            "immediate".to_owned(),
            "stop".to_owned(),
        ],
        &[],
    );
}

fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("free port");
    listener.local_addr().expect("addr").port()
}

fn wait_for_archive(bin: &Path, port: u16, archive: &Path, minimum: usize) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let count = std::fs::read_dir(archive)
            .map(|entries| entries.flatten().count())
            .unwrap_or(0);
        if count >= minimum {
            // Give archive_command a moment to finish writing the last segment.
            std::thread::sleep(Duration::from_millis(200));
            return;
        }
        if Instant::now() > deadline {
            panic!(
                "WAL was not archived within 60 s ({count} files; last SQL: {:?})",
                psql(bin, port, "SELECT pg_current_wal_lsn()::text;")
            );
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn archived_files(archive: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(archive)
        .expect("archive dir")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| !name.contains('.'))
        })
        .collect();
    files.sort();
    files
}

fn append(path: &Path, text: &str) {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .expect("append");
    file.write_all(text.as_bytes()).expect("write");
}

#[tokio::test]
#[ignore = "real PostgreSQL 18 lab; run with --ignored and PG_BIN_DIR"]
async fn full_backup_archived_wal_and_two_real_restores() {
    if current_uid() == 0 {
        eprintln!("skipping the PITR lab: initdb refuses to run as root");
        return;
    }
    let Some(bin) = pg_bin_dir() else {
        eprintln!("skipping the PITR lab: PostgreSQL server/client binaries are not installed");
        return;
    };
    for required in [
        "initdb",
        "pg_ctl",
        "pg_basebackup",
        "pg_dump",
        "pg_restore",
        "psql",
        "pg_verifybackup",
    ] {
        if !tool(&bin, required).exists() {
            eprintln!(
                "skipping the PITR lab: {} is missing",
                tool(&bin, required).display()
            );
            return;
        }
    }
    for external in ["zstd", "tar"] {
        if Command::new(external).arg("--version").output().is_err() {
            eprintln!("skipping the PITR lab: {external} is missing");
            return;
        }
    }
    let root = tempfile::tempdir().expect("tempdir");
    let data = root.path().join("primary");
    let archive = root.path().join("archive");
    let repo = root.path().join("repo");
    let staging = root.path().join("staging");
    let scratch = root.path().join("scratch");
    std::fs::create_dir_all(&archive).expect("archive");
    std::fs::create_dir_all(&repo).expect("repo");
    std::fs::create_dir_all(&staging).expect("staging");
    std::fs::create_dir_all(&scratch).expect("scratch");

    let port = free_port();
    run(
        &tool(&bin, "initdb"),
        &[
            "-D".to_owned(),
            data.to_string_lossy().into_owned(),
            "-U".to_owned(),
            "postgres".to_owned(),
            "--auth=trust".to_owned(),
            "--no-sync".to_owned(),
        ],
        &[],
    )
    .expect("initdb");
    append(
        &data.join("postgresql.conf"),
        &format!(
            "\nwal_level = replica\nmax_wal_senders = 10\narchive_mode = on\narchive_timeout = 5\narchive_command = 'cp %p {}/%f'\n",
            archive.to_string_lossy()
        ),
    );
    start_cluster(&bin, &data, port, "").expect("start primary");
    psql(
        &bin,
        port,
        "CREATE TABLE pitr_rows (id integer PRIMARY KEY, note text NOT NULL);\
         INSERT INTO pitr_rows SELECT g, 'before-backup' FROM generate_series(1, 100) g;",
    )
    .expect("seed table");

    // The daemon's real engine and environment. Local repository only so the test proves the
    // backup/WAL/restore path without an S3 or vault dependency.
    let env = Env::default()
        .with_value("BACKUP_ENGINE_MODE", "pg-native")
        .with_value(
            "BACKUP_ENCRYPTION_KEY_HEX",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .with_value("BACKUP_LOCAL_REPO_DIR", repo.to_string_lossy())
        .with_value("BACKUP_STAGING_DIR", staging.to_string_lossy())
        .with_value("BACKUP_SCRATCH_DIR", scratch.to_string_lossy())
        .with_value(
            "BACKUP_CATALOG_PATH",
            root.path().join("catalog.json").to_string_lossy(),
        )
        .with_value(
            "BACKUP_WAL_SPOOL_DIR",
            root.path().join("wal_spool").to_string_lossy(),
        )
        .with_value("BACKUP_WAL_STREAMING_ENABLED", "false")
        .with_value("PG_PRIMARY_HOST", "127.0.0.1")
        .with_value("PG_PRIMARY_PORT", port.to_string())
        .with_value("PG_PRIMARY_USER", "postgres")
        .with_value("PG_PRIMARY_DB_NAME", "postgres")
        .with_value("PG_SSLMODE", "disable")
        .with_value("PG_BIN_DIR", bin.to_string_lossy())
        .with_value("BACKUP_ALLOW_INSECURE_HTTP", "true");
    let config = Arc::new(Config::from_env(&env).expect("config"));
    let runner: Arc<dyn CommandRunner> = Arc::new(SpawnCommandRunner::new(
        false,
        Some(config.command_timeout_ms),
    ));
    let repository = Arc::new(build_repository(&config, Arc::clone(&runner)).expect("repository"));
    let engine: Arc<dyn BackupEngine> = create_backup_engine(
        Arc::clone(&config),
        Arc::clone(&runner),
        EngineDeps {
            repository: Some(Arc::clone(&repository)),
            get_policy: None,
            clock: None,
        },
    )
    .expect("engine");
    engine.start().await.expect("engine start");

    let full = engine
        .trigger_backup(BackupTarget::PostgresCore, BackupKind::Full)
        .await
        .expect("full backup");
    assert!(full.size_bytes.unwrap_or(0) > 0);

    psql(
        &bin,
        port,
        "INSERT INTO pitr_rows SELECT g, 'after-backup' FROM generate_series(101, 200) g;\
         SELECT pg_switch_wal();",
    )
    .expect("second batch");
    wait_for_archive(&bin, port, &archive, 1);
    let target_time = Utc::now();
    std::thread::sleep(Duration::from_millis(1100));
    psql(
        &bin,
        port,
        "INSERT INTO pitr_rows SELECT g, 'after-target' FROM generate_series(201, 300) g;\
         SELECT pg_switch_wal();",
    )
    .expect("third batch");
    wait_for_archive(&bin, port, &archive, 2);

    // Stop the primary before restoring, exactly like a host loss.
    stop_cluster(&bin, &data);
    for segment in archived_files(&archive) {
        let name = segment
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        let bytes = std::fs::read(&segment).expect("segment");
        engine
            .ingest_wal("postgres_core", &name, bytes, None)
            .await
            .expect("WAL ingest");
    }

    let restore_latest = root.path().join("restore_latest");
    let latest = engine
        .recover(RecoverRequest {
            target: RecoveryTarget::PostgresCore,
            target_time: Utc::now(),
            latest: true,
            target_dir: restore_latest.clone(),
            port: 0,
        })
        .await
        .expect("recover latest");
    let recovery_conf = latest.recovery_conf.expect("recovery_conf");
    append(&restore_latest.join("postgresql.auto.conf"), &recovery_conf);
    append(
        &restore_latest.join("postgresql.auto.conf"),
        "\narchive_mode = off\n",
    );
    std::fs::write(restore_latest.join("recovery.signal"), b"").expect("recovery.signal");
    let latest_port = free_port();
    // The restore_command invokes this binary's `wal-fetch` subcommand, which reads the same
    // environment (repository + encryption key).
    let binary = env!("CARGO_BIN_EXE_backup-daemon-rs");
    std::env::set_var("WAL_FETCH_BIN", binary);
    std::env::set_var("BACKUP_ENGINE_MODE", "pg-native");
    std::env::set_var("BACKUP_LOCAL_REPO_DIR", repo.to_string_lossy().to_string());
    std::env::set_var(
        "BACKUP_ENCRYPTION_KEY_HEX",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    );
    std::env::set_var("BACKUP_STAGING_DIR", staging.to_string_lossy().to_string());
    std::env::set_var(
        "BACKUP_WAL_SPOOL_DIR",
        root.path().join("wal_spool").to_string_lossy().to_string(),
    );
    start_cluster(&bin, &restore_latest, latest_port, "").expect("start latest restore");
    let all: i64 = psql(&bin, latest_port, "SELECT count(*) FROM pitr_rows;")
        .expect("count latest")
        .trim()
        .parse()
        .expect("count");
    assert_eq!(all, 300, "latest recovery must replay every committed row");
    stop_cluster(&bin, &restore_latest);

    let restore_pitr = root.path().join("restore_pitr");
    let pitr = engine
        .recover(RecoverRequest {
            target: RecoveryTarget::PostgresCore,
            target_time,
            latest: false,
            target_dir: restore_pitr.clone(),
            port: 0,
        })
        .await
        .expect("recover pitr");
    append(
        &restore_pitr.join("postgresql.auto.conf"),
        &pitr.recovery_conf.expect("recovery_conf"),
    );
    append(
        &restore_pitr.join("postgresql.auto.conf"),
        "\narchive_mode = off\n",
    );
    std::fs::write(restore_pitr.join("recovery.signal"), b"").expect("recovery.signal");
    let pitr_port = free_port();
    start_cluster(&bin, &restore_pitr, pitr_port, "").expect("start PITR restore");
    let before: i64 = psql(&bin, pitr_port, "SELECT count(*) FROM pitr_rows;")
        .expect("count pitr")
        .trim()
        .parse()
        .expect("count");
    assert_eq!(
        before, 200,
        "PITR must stop before the after-target batch (101..200 only)"
    );
    let after: i64 = psql(
        &bin,
        pitr_port,
        "SELECT count(*) FROM pitr_rows WHERE note = 'after-target';",
    )
    .expect("count after target")
    .trim()
    .parse()
    .expect("count");
    assert_eq!(after, 0, "the after-target rows must not exist");
    stop_cluster(&bin, &restore_pitr);
    let _ = engine.stop().await;
}

/// `geteuid` without a libc dependency (the lab is Linux-only).
fn current_uid() -> u32 {
    std::process::Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|output| String::from_utf8_lossy(&output.stdout).trim().parse().ok())
        .unwrap_or(1)
}
