//! Shared plumbing for the `wal-g` and `barman` adapters. Port of the helper half of
//! `deploy/backup-daemon/src/backupEngine.ts`: `walGS3Prefix`, `walGEnvironment`, the command
//! builders, `parseWalGBackupList`, `parseBarmanBackupList`, the Redis snapshot, the off-site
//! mirror and the optional target checks.
//!
//! Secrets never travel on argv. WAL-G and `barman-cloud-*` read their credentials from the
//! child's environment (`WALG_LIBSODIUM_KEY`, `AWS_SECRET_ACCESS_KEY`, ...), exactly like the TS
//! daemon; the restore command prefers `WALG_ENV_FILE` / `WALG_ENV_FILE_AUDIT` (a 0640 file) over
//! inlining values. Every builder returns a [`ToolCommand`] whose `args` are a plain argv array, so
//! no shell ever parses them.

use std::path::Path;

use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use serde_json::Value;
use tokio::fs;

use crate::command_runner::CommandRunner;
use crate::config::{Config, PgEndpoint};
use crate::engine::{
    build_psql_command, build_redis_ping_command, build_redis_rdb_command,
    build_redis_snapshot_command, check_target, ensure_redis_snapshot_ready, error_text,
    redis_timeout_hint, run_checked, BackupKind, BackupStorageTarget, BackupSummary, BackupTarget,
    EngineError, PolicyView,
};
use crate::pg_tools::ToolCommand;

/// Upper bound applied to a tool's stdout before it is parsed or embedded in an error.
///
/// `backup-list --json` is the only command whose output grows with history; 8 MiB holds tens of
/// thousands of rows, while a runaway process cannot make the daemon buffer an unbounded document.
pub const MAX_TOOL_STDOUT_BYTES: usize = 8 * 1024 * 1024;

/// Truncates a tool's stdout to [`MAX_TOOL_STDOUT_BYTES`] without splitting a UTF-8 character.
#[must_use]
pub fn bounded_stdout(stdout: &str) -> String {
    if stdout.len() <= MAX_TOOL_STDOUT_BYTES {
        return stdout.to_owned();
    }
    match stdout.get(..MAX_TOOL_STDOUT_BYTES) {
        Some(prefix) => prefix.to_owned(),
        None => stdout.chars().take(MAX_TOOL_STDOUT_BYTES).collect(),
    }
}

/// `value.replace(/\/+$/, "")`.
#[must_use]
pub fn trim_trailing_slash(value: &str) -> &str {
    value.trim_end_matches('/')
}

/// POSIX single-quote quoting (`'` -> `'\''`), used only where a shell command is unavoidable
/// (the WAL-G/`rclone` `restore_command`).
#[must_use]
pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// `0/1500000` style LSN, used to keep a log line from being stored as a start LSN.
#[must_use]
pub fn looks_like_lsn(value: &str) -> bool {
    let trimmed = value.trim();
    match trimmed.split_once('/') {
        Some((high, low)) => {
            !high.is_empty()
                && !low.is_empty()
                && high.len() <= 16
                && low.len() <= 16
                && high.bytes().all(|byte| byte.is_ascii_hexdigit())
                && low.bytes().all(|byte| byte.is_ascii_hexdigit())
                && !trimmed.contains(' ')
        }
        None => false,
    }
}

/// `walGS3Prefix`: the per-target S3 prefix (an `s3://bucket/prefix` URL).
#[must_use]
pub fn wal_g_s3_prefix(config: &Config, target: BackupTarget) -> String {
    let prefix = if target == BackupTarget::AuditDb {
        &config.audit_s3_prefix
    } else {
        &config.core_s3_prefix
    };
    trim_trailing_slash(prefix).to_owned()
}

/// `backupDataDir`: the cluster whose `PGDATA` a physical backup copies.
///
/// A dedicated audit cluster ALWAYS needs its own `PG_AUDIT_DATA_DIR`; falling back to the core
/// data directory would silently back up the wrong cluster.
pub fn backup_data_dir(config: &Config, target: BackupTarget) -> Result<String, EngineError> {
    if target == BackupTarget::AuditDb {
        return config
            .pg_audit_data_dir
            .as_ref()
            .filter(|directory| !directory.is_empty())
            .cloned()
            .ok_or_else(|| {
                EngineError::Configuration(
                    "PG_AUDIT_DATA_DIR is required for the audit_db WAL-G target; refusing to back \
                     up the core data directory"
                        .to_owned(),
                )
            });
    }
    Ok(config.pg_data_dir.clone())
}

/// `walGEnvironment`: everything WAL-G (and `barman-cloud-*`) reads. Secrets live here, never in
/// [`ToolCommand::args`].
#[must_use]
pub fn wal_g_environment(config: &Config, target: BackupTarget) -> Vec<(String, String)> {
    let port = if target == BackupTarget::AuditDb {
        config.pg_audit_port
    } else {
        config.pg_primary_port
    };
    let data_dir = if target == BackupTarget::AuditDb {
        config.pg_audit_data_dir.as_deref()
    } else {
        Some(config.pg_data_dir.as_str())
    };
    let mut env = vec![
        ("PGHOST".to_owned(), "/run/postgresql".to_owned()),
        ("PGPORT".to_owned(), port.to_string()),
        ("PGUSER".to_owned(), "postgres".to_owned()),
        ("WALG_S3_PREFIX".to_owned(), wal_g_s3_prefix(config, target)),
        (
            "AWS_ENDPOINT".to_owned(),
            config.primary_s3_endpoint.clone(),
        ),
        (
            "AWS_ENDPOINT_URL".to_owned(),
            config.primary_s3_endpoint.clone(),
        ),
        (
            "AWS_ENDPOINT_URL_S3".to_owned(),
            config.primary_s3_endpoint.clone(),
        ),
        ("AWS_S3_FORCE_PATH_STYLE".to_owned(), "true".to_owned()),
        ("AWS_REGION".to_owned(), config.primary_s3_region.clone()),
        (
            "WALG_COMPRESSION_METHOD".to_owned(),
            config.compression.clone(),
        ),
        (
            "WALG_LIBSODIUM_KEY".to_owned(),
            config.encryption_key_hex.clone(),
        ),
    ];
    if let Some(directory) = data_dir.filter(|value| !value.is_empty()) {
        env.push(("PGDATA".to_owned(), directory.to_owned()));
    }
    if !config.primary_s3_access_key.is_empty() {
        env.push((
            "AWS_ACCESS_KEY_ID".to_owned(),
            config.primary_s3_access_key.clone(),
        ));
    }
    if !config.primary_s3_secret_key.is_empty() {
        env.push((
            "AWS_SECRET_ACCESS_KEY".to_owned(),
            config.primary_s3_secret_key.clone(),
        ));
    }
    if !config.pg_primary_password.is_empty() {
        env.push(("PGPASSWORD".to_owned(), config.pg_primary_password.clone()));
    }
    env
}

/// `barmanServerName`: `BARMAN_SERVER` (core) or `BARMAN_AUDIT_SERVER` (audit).
#[must_use]
pub fn barman_server_name(config: &Config, target: BackupTarget) -> String {
    if target == BackupTarget::AuditDb {
        config.barman_audit_server.clone()
    } else {
        config
            .barman_server
            .clone()
            .unwrap_or_else(|| config.pg_primary_host.clone())
    }
}

/// `retentionCount`: the retention policy is expressed in days; WAL-G keeps whole backups, so one
/// backup per week.
#[must_use]
pub fn retention_count(config: &Config, policy: Option<PolicyView>) -> u32 {
    policy.map_or(config.retention_full_count, |policy| {
        policy.full_retention_days.div_ceil(7).max(1)
    })
}

fn command(
    binary: &str,
    args: Vec<String>,
    env: Vec<(String, String)>,
    timeout_ms: u64,
) -> ToolCommand {
    ToolCommand {
        command: binary.to_owned(),
        args,
        env,
        timeout_ms,
    }
}

/// `wal-g backup-push [--delta] <PGDATA>`.
pub fn build_wal_g_backup_command(
    config: &Config,
    wal_g_bin: &str,
    target: BackupTarget,
    kind: BackupKind,
) -> Result<ToolCommand, EngineError> {
    let data_dir = backup_data_dir(config, target)?;
    let mut args = vec!["backup-push".to_owned()];
    if kind == BackupKind::Delta {
        args.push("--delta".to_owned());
    }
    args.push(data_dir);
    Ok(command(
        wal_g_bin,
        args,
        wal_g_environment(config, target),
        config.command_timeout_ms,
    ))
}

/// `wal-g backup-list --json`.
#[must_use]
pub fn build_wal_g_list_backups_command(
    config: &Config,
    wal_g_bin: &str,
    target: BackupTarget,
) -> ToolCommand {
    command(
        wal_g_bin,
        vec!["backup-list".to_owned(), "--json".to_owned()],
        wal_g_environment(config, target),
        config.command_timeout_ms,
    )
}

/// `wal-g st ls`: proves the bucket is reachable with the configured credentials.
#[must_use]
pub fn build_wal_g_verify_bucket_command(
    config: &Config,
    wal_g_bin: &str,
    target: BackupTarget,
) -> ToolCommand {
    command(
        wal_g_bin,
        vec!["st".to_owned(), "ls".to_owned()],
        wal_g_environment(config, target),
        config.command_timeout_ms,
    )
}

/// `wal-g backup-fetch <dir> LATEST` (the restore drill always fetches the newest base backup).
#[must_use]
pub fn build_wal_g_backup_fetch_command(
    config: &Config,
    wal_g_bin: &str,
    target: BackupTarget,
    target_dir: &Path,
) -> ToolCommand {
    command(
        wal_g_bin,
        vec![
            "backup-fetch".to_owned(),
            target_dir.to_string_lossy().into_owned(),
            "LATEST".to_owned(),
        ],
        wal_g_environment(config, target),
        config.command_timeout_ms,
    )
}

/// `wal-g wal-push <file>` — what a deployment puts in PostgreSQL's `archive_command`.
///
/// The daemon does not run it (PostgreSQL does), but the builder keeps the argv/env contract in one
/// place and lets a test prove no credential reaches argv.
#[must_use]
pub fn build_wal_g_wal_push_command(
    config: &Config,
    wal_g_bin: &str,
    target: BackupTarget,
    wal_file: &Path,
) -> ToolCommand {
    command(
        wal_g_bin,
        vec![
            "wal-push".to_owned(),
            wal_file.to_string_lossy().into_owned(),
        ],
        wal_g_environment(config, target),
        config.command_timeout_ms,
    )
}

/// `wal-g wal-fetch <file> <destination>` — the command behind `restore_command`.
#[must_use]
pub fn build_wal_g_wal_fetch_command(
    config: &Config,
    wal_g_bin: &str,
    target: BackupTarget,
    wal_file: &str,
    destination: &Path,
) -> ToolCommand {
    command(
        wal_g_bin,
        vec![
            "wal-fetch".to_owned(),
            wal_file.to_owned(),
            destination.to_string_lossy().into_owned(),
        ],
        wal_g_environment(config, target),
        config.command_timeout_ms,
    )
}

/// `wal-g delete retain FULL <count> --confirm`.
#[must_use]
pub fn build_wal_g_prune_command(
    config: &Config,
    wal_g_bin: &str,
    target: BackupTarget,
    policy: Option<PolicyView>,
) -> ToolCommand {
    command(
        wal_g_bin,
        vec![
            "delete".to_owned(),
            "retain".to_owned(),
            "FULL".to_owned(),
            retention_count(config, policy).to_string(),
            "--confirm".to_owned(),
        ],
        wal_g_environment(config, target),
        config.command_timeout_ms,
    )
}

/// The off-site mirror of the WAL-G prefix: `rclone copy|sync` for object remotes, `rsync -a` for
/// an `ssh` path. `copy` never deletes at the destination unless the explicit opt-in is set.
#[must_use]
pub fn build_wal_g_mirror_command(config: &Config, target: BackupTarget) -> Option<ToolCommand> {
    let destination = config.secondary_ssh_target.as_ref()?;
    let source = wal_g_s3_prefix(config, target);
    if source.starts_with("s3://")
        || destination.starts_with("s3://")
        || destination.starts_with("rclone:")
    {
        // `rclone:` is the vault's own URL scheme; rclone itself takes `remote:path`.
        let remote = destination
            .strip_prefix("rclone:")
            .unwrap_or(destination.as_str())
            .to_owned();
        return Some(command(
            "rclone",
            vec![
                if config.secondary_mirror_delete {
                    "sync".to_owned()
                } else {
                    "copy".to_owned()
                },
                source,
                remote,
            ],
            wal_g_environment(config, target),
            config.command_timeout_ms,
        ));
    }
    let mut args = vec!["-a".to_owned()];
    if config.secondary_mirror_delete {
        args.push("--delete".to_owned());
    }
    args.push(format!("{}/", trim_trailing_slash(&source)));
    args.push(format!("{}/", trim_trailing_slash(destination)));
    Some(command(
        "rsync",
        args,
        Vec::new(),
        config.command_timeout_ms,
    ))
}

/// `buildSecondaryTargetCheckCommand`: `rclone lsd` for a remote, `ssh <host> true` for a path.
#[must_use]
pub fn build_secondary_target_check_command(config: &Config) -> Option<ToolCommand> {
    let target = config.secondary_ssh_target.as_ref()?;
    if target.starts_with("s3://") || target.starts_with("rclone:") {
        let remote = target.strip_prefix("rclone:").unwrap_or(target.as_str());
        return Some(command(
            "rclone",
            vec!["lsd".to_owned(), remote.to_owned()],
            wal_g_environment(config, BackupTarget::PostgresCore),
            config.command_timeout_ms,
        ));
    }
    let host = match target.rfind(':') {
        Some(index) if index > 0 => &target[..index],
        _ => target.as_str(),
    };
    if host.is_empty()
        || host.starts_with('-')
        || host.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    Some(command(
        "ssh",
        vec![
            "-o".to_owned(),
            "BatchMode=yes".to_owned(),
            "-o".to_owned(),
            "ConnectTimeout=10".to_owned(),
            "--".to_owned(),
            host.to_owned(),
            "true".to_owned(),
        ],
        Vec::new(),
        config.command_timeout_ms,
    ))
}

/// `rclone copyto <dump> <core prefix>/redis/dump.rdb`.
#[must_use]
pub fn build_redis_upload_command(config: &Config, source_path: &Path) -> ToolCommand {
    command(
        "rclone",
        vec![
            "copyto".to_owned(),
            source_path.to_string_lossy().into_owned(),
            format!(
                "{}/redis/dump.rdb",
                wal_g_s3_prefix(config, BackupTarget::PostgresCore)
            ),
        ],
        wal_g_environment(config, BackupTarget::PostgresCore),
        config.command_timeout_ms,
    )
}

/// `barman check <server>`.
#[must_use]
pub fn build_barman_check_command(
    config: &Config,
    barman_bin: &str,
    target: BackupTarget,
) -> ToolCommand {
    command(
        barman_bin,
        vec!["check".to_owned(), barman_server_name(config, target)],
        Vec::new(),
        config.command_timeout_ms,
    )
}

/// `barman backup [--incremental] <server>`.
#[must_use]
pub fn build_barman_backup_command(
    config: &Config,
    barman_bin: &str,
    kind: BackupKind,
    target: BackupTarget,
) -> ToolCommand {
    let mut args = vec!["backup".to_owned()];
    if kind == BackupKind::Delta {
        args.push("--incremental".to_owned());
    }
    args.push(barman_server_name(config, target));
    command(barman_bin, args, Vec::new(), config.command_timeout_ms)
}

/// `barman list-backup <server>`.
#[must_use]
pub fn build_barman_list_backups_command(
    config: &Config,
    barman_bin: &str,
    target: BackupTarget,
) -> ToolCommand {
    command(
        barman_bin,
        vec!["list-backup".to_owned(), barman_server_name(config, target)],
        Vec::new(),
        config.command_timeout_ms,
    )
}

/// `barman recover <server> <backup> <dir> [--target-time <iso>]`.
#[must_use]
pub fn build_barman_recover_command(
    config: &Config,
    barman_bin: &str,
    backup_id: &str,
    target_dir: &Path,
    target_time: DateTime<Utc>,
    target: BackupTarget,
    latest: bool,
) -> ToolCommand {
    let mut args = vec![
        "recover".to_owned(),
        barman_server_name(config, target),
        backup_id.to_owned(),
        target_dir.to_string_lossy().into_owned(),
    ];
    if !latest {
        args.push("--target-time".to_owned());
        args.push(target_time.to_rfc3339_opts(SecondsFormat::Millis, true));
    }
    command(barman_bin, args, Vec::new(), config.command_timeout_ms)
}

/// `barman-cloud-backup --cloud-provider aws-s3 --endpoint-url <url> <bucket> <server>`.
#[must_use]
pub fn build_barman_cloud_backup_command(
    config: &Config,
    barman_cloud_bin: &str,
    target: BackupTarget,
) -> ToolCommand {
    command(
        barman_cloud_bin,
        vec![
            "--cloud-provider".to_owned(),
            "aws-s3".to_owned(),
            "--endpoint-url".to_owned(),
            config.primary_s3_endpoint.clone(),
            config.primary_s3_bucket.clone(),
            barman_server_name(config, target),
        ],
        wal_g_environment(config, target),
        config.command_timeout_ms,
    )
}

// ---------------------------------------------------------------------------
// list-backup parsers
// ---------------------------------------------------------------------------

fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

fn value_bytes(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_f64().map(round_bytes),
        Value::String(text) => text.trim().parse::<f64>().ok().map(round_bytes),
        _ => None,
    }
}

fn round_bytes(value: f64) -> u64 {
    if value.is_finite() && value > 0.0 {
        value.round() as u64
    } else {
        0
    }
}

/// `new Date(value).toISOString()` with the epoch standing in for an unparsable value.
#[must_use]
pub fn normalise_timestamp(value: &str) -> String {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value.trim()) {
        return parsed
            .with_timezone(&Utc)
            .to_rfc3339_opts(SecondsFormat::Millis, true);
    }
    for format in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(value.trim(), format) {
            return naive.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true);
        }
    }
    "1970-01-01T00:00:00.000Z".to_owned()
}

/// `parseWalGBackupList`: `wal-g backup-list --json` rows. An unreadable document is an empty list
/// (the TS daemon behaves the same), a row without a name is dropped, and an invalid timestamp is
/// the epoch rather than a thrown `RangeError`.
#[must_use]
pub fn parse_wal_g_backup_list(stdout: &str) -> Vec<BackupSummary> {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let Ok(parsed) = serde_json::from_str::<Value>(trimmed) else {
        return Vec::new();
    };
    let Some(rows) = parsed.as_array() else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let record = row.as_object()?;
            let backup_id = ["backup_name", "backupName", "name"]
                .iter()
                .find_map(|key| record.get(*key).and_then(value_text))?;
            if backup_id.is_empty() {
                return None;
            }
            let started_at = ["time", "start_time", "startTime"]
                .iter()
                .find_map(|key| record.get(*key).and_then(value_text))
                .map_or_else(
                    || "1970-01-01T00:00:00.000Z".to_owned(),
                    |value| normalise_timestamp(&value),
                );
            let completed_at = ["finish_time", "finishTime"]
                .iter()
                .find_map(|key| record.get(*key).and_then(value_text))
                .map(|value| normalise_timestamp(&value));
            let size_bytes = ["size", "size_bytes", "sizeBytes"]
                .iter()
                .find_map(|key| record.get(*key).and_then(value_bytes));
            let start_lsn = ["start_lsn", "startLsn"]
                .iter()
                .find_map(|key| record.get(*key).and_then(value_text));
            let end_lsn = ["end_lsn", "endLsn"]
                .iter()
                .find_map(|key| record.get(*key).and_then(value_text));
            Some(BackupSummary {
                backup_id,
                started_at,
                completed_at,
                size_bytes,
                start_lsn,
                end_lsn,
            })
        })
        .collect()
}

fn barman_stamp(line: &str) -> Option<&str> {
    line.split_whitespace().find(|token| {
        let bytes = token.as_bytes();
        // `YYYYMMDDTHHMMSS` is 15 bytes: 8 date digits, `T`, 6 time digits.
        bytes.len() == 15
            && bytes[..8].iter().all(|byte| byte.is_ascii_digit())
            && bytes[8] == b'T'
            && bytes[9..].iter().all(|byte| byte.is_ascii_digit())
    })
}

fn barman_stamp_iso(stamp: &str) -> String {
    format!(
        "{}-{}-{}T{}:{}:{}Z",
        &stamp[0..4],
        &stamp[4..6],
        &stamp[6..8],
        &stamp[9..11],
        &stamp[11..13],
        &stamp[13..15]
    )
}

/// `Size: 1.5 GiB` -> bytes. The TS parser reads the number and drops the unit (so `1.5 GiB`
/// became `2` bytes); this port scales by the unit, binary (`GiB`) or decimal (`GB`).
#[must_use]
pub fn parse_barman_size(line: &str) -> Option<u64> {
    let lower = line.to_ascii_lowercase();
    let index = lower.find("size:")?;
    let rest = line[index + "size:".len()..].trim_start();
    let digits: String = rest
        .chars()
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    if digits.is_empty() {
        return None;
    }
    let value = digits.parse::<f64>().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    let unit: String = rest[digits.len()..]
        .trim_start()
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .collect::<String>()
        .to_ascii_lowercase();
    let multiplier = match unit.as_str() {
        "kib" => 1024.0,
        "mib" => 1024.0_f64.powi(2),
        "gib" => 1024.0_f64.powi(3),
        "tib" => 1024.0_f64.powi(4),
        "kb" => 1000.0,
        "mb" => 1000.0_f64.powi(2),
        "gb" => 1000.0_f64.powi(3),
        "tb" => 1000.0_f64.powi(4),
        _ => 1.0,
    };
    Some((value * multiplier).round() as u64)
}

/// `parseBarmanBackupList`: `barman list-backup <server>` lines carry a `YYYYMMDDTHHMMSS` stamp and
/// an optional `Size:` field.
#[must_use]
pub fn parse_barman_backup_list(stdout: &str) -> Vec<BackupSummary> {
    stdout
        .lines()
        .filter_map(|line| {
            let stamp = barman_stamp(line)?;
            let iso = barman_stamp_iso(stamp);
            Some(BackupSummary {
                backup_id: stamp.to_owned(),
                started_at: iso.clone(),
                completed_at: Some(iso),
                size_bytes: parse_barman_size(line),
                start_lsn: None,
                end_lsn: None,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// target checks
// ---------------------------------------------------------------------------

/// `checkTarget("postgres-primary", "SELECT 1;")` for both alternate engines.
pub async fn postgres_primary_target(
    config: &Config,
    runner: &dyn CommandRunner,
) -> BackupStorageTarget {
    let endpoint = PgEndpoint {
        host: config.pg_primary_host.clone(),
        port: config.pg_primary_port,
        user: config.pg_primary_user.clone(),
        password: config.pg_primary_password.clone(),
    };
    let command = build_psql_command(
        config,
        "SELECT 1;",
        &config.pg_primary_db_name,
        &endpoint,
        &config.pg_primary_user,
    );
    check_target(
        runner,
        "postgres-primary",
        "PostgreSQL Primary",
        "database",
        &command,
    )
    .await
}

/// `optionalTargetChecks`: the best-effort secondary vault and Redis probes.
pub async fn optional_target_checks(
    config: &Config,
    runner: &dyn CommandRunner,
) -> Vec<BackupStorageTarget> {
    let mut targets = Vec::new();
    if let Some(command) = build_secondary_target_check_command(config) {
        targets.push(
            check_target(
                runner,
                "secondary-ssh",
                "Secondary Off-site Target",
                "ssh",
                &command,
            )
            .await,
        );
    }
    if let Some(command) = build_redis_ping_command(config) {
        targets.push(check_target(runner, "redis", "Redis Snapshots", "redis", &command).await);
    }
    targets
}

// ---------------------------------------------------------------------------
// Redis snapshot
// ---------------------------------------------------------------------------

/// Make a `redis-cli` deadline failure actionable instead of a bare "command timed out".
fn redis_snapshot_failure(
    error: EngineError,
    config: &Config,
    target: BackupTarget,
    kind: BackupKind,
) -> EngineError {
    match error {
        EngineError::Backup { message, .. } => EngineError::backup(
            redis_timeout_hint(message, config.redis_timeout_ms),
            target,
            kind,
        ),
        other => other,
    }
}

/// `triggerRedisSnapshot`: `BGSAVE`, dump the RDB to a temp file, upload it to the core S3 prefix.
/// Both alternate engines use it and report `redis` + `primary-s3`.
pub async fn trigger_redis_snapshot(
    config: &Config,
    runner: &dyn CommandRunner,
    target: BackupTarget,
    kind: BackupKind,
) -> Result<Vec<String>, EngineError> {
    ensure_redis_snapshot_ready(runner, config, target, kind).await?;
    let snapshot = build_redis_snapshot_command(config)
        .ok_or_else(|| EngineError::backup("REDIS_URL is not configured", target, kind))?;
    run_checked(runner, &snapshot, target, kind)
        .await
        .map_err(|error| redis_snapshot_failure(error, config, target, kind))?;
    let dump_path =
        std::env::temp_dir().join(format!("pg-backup-redis-{}.rdb", uuid::Uuid::new_v4()));
    let outcome: Result<Vec<String>, EngineError> = async {
        let rdb = build_redis_rdb_command(config, &dump_path)
            .ok_or_else(|| EngineError::backup("REDIS_URL is not configured", target, kind))?;
        run_checked(runner, &rdb, target, kind)
            .await
            .map_err(|error| redis_snapshot_failure(error, config, target, kind))?;
        let upload = build_redis_upload_command(config, &dump_path);
        match run_checked(runner, &upload, target, kind).await {
            Ok(_) => Ok(vec!["redis".to_owned(), "primary-s3".to_owned()]),
            Err(error) => Err(EngineError::backup(
                format!(
                    "Redis snapshot upload requires rclone and a reachable core S3 prefix: {error}"
                ),
                target,
                kind,
            )),
        }
    }
    .await;
    let _ = fs::remove_file(&dump_path).await;
    outcome
}

// ---------------------------------------------------------------------------
// misc
// ---------------------------------------------------------------------------

/// `errorText` for a command that must succeed but does not go through the shared run helper.
#[must_use]
pub fn failure_text(label: &str, result: &crate::command_runner::CommandResult) -> String {
    format!("{label} failed: {}", error_text(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::test_support;
    use crate::engine::BackupTarget;
    use crate::pg_tools::ToolCommand;

    fn config() -> Config {
        Config::from_env(
            &pg_config::Env::default()
                .with_value("BACKUP_ENGINE_MODE", "wal-g")
                .with_value(
                    "BACKUP_ENCRYPTION_KEY_HEX",
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                )
                .with_value("BACKUP_PRIMARY_S3_ENDPOINT", "https://s3.example.test")
                .with_value("BACKUP_PRIMARY_S3_BUCKET", "s3://bucket/prod")
                .with_value("BACKUP_PRIMARY_S3_ACCESS_KEY", "AKIA-STUB")
                .with_value("BACKUP_PRIMARY_S3_SECRET_KEY", "stub-secret")
                .with_value("PG_PRIMARY_PASSWORD", "pg-secret")
                .with_value("PG_DATA_DIR", "/var/lib/postgresql/18/main"),
        )
        .expect("config")
    }

    #[test]
    fn the_wal_g_environment_matches_the_ts_daemon() {
        let config = config();
        let env = wal_g_environment(&config, BackupTarget::PostgresCore);
        let value = |key: &str| {
            env.iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(value("PGHOST"), Some("/run/postgresql"));
        assert_eq!(value("PGUSER"), Some("postgres"));
        assert_eq!(value("PGDATA"), Some("/var/lib/postgresql/18/main"));
        assert_eq!(
            value("WALG_S3_PREFIX"),
            Some("s3://bucket/prod/postgres_core")
        );
        assert_eq!(value("WALG_COMPRESSION_METHOD"), Some("zstd"));
        assert_eq!(
            value("WALG_LIBSODIUM_KEY"),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(value("AWS_SECRET_ACCESS_KEY"), Some("stub-secret"));
        assert_eq!(value("PGPASSWORD"), Some("pg-secret"));
        // The audit prefix and data dir are selected per target.
        let audit = wal_g_environment(
            &Config::from_env(
                &pg_config::Env::default()
                    .with_value("BACKUP_ENGINE_MODE", "wal-g")
                    .with_value(
                        "BACKUP_ENCRYPTION_KEY_HEX",
                        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                    )
                    .with_value("BACKUP_PRIMARY_S3_ENDPOINT", "https://s3.example.test")
                    .with_value("BACKUP_PRIMARY_S3_BUCKET", "s3://bucket/prod")
                    .with_value("PG_AUDIT_DATA_DIR", "/var/lib/postgresql/18/audit"),
            )
            .expect("config"),
            BackupTarget::AuditDb,
        );
        assert!(audit
            .iter()
            .any(|(key, value)| key == "PGDATA" && value == "/var/lib/postgresql/18/audit"));
        assert!(audit
            .iter()
            .any(|(key, value)| key == "WALG_S3_PREFIX" && value == "s3://bucket/prod/audit_db"));
    }

    #[test]
    fn a_physical_backup_never_falls_back_to_the_core_data_directory() {
        assert_eq!(
            backup_data_dir(&config(), BackupTarget::AuditDb)
                .expect_err("audit data dir")
                .to_string(),
            "PG_AUDIT_DATA_DIR is required for the audit_db WAL-G target; refusing to back up the \
             core data directory"
        );
        assert_eq!(
            backup_data_dir(&config(), BackupTarget::PostgresCore).expect("data dir"),
            "/var/lib/postgresql/18/main"
        );
    }

    #[test]
    fn wal_g_list_parses_rows_aliases_and_garbage() {
        let rows = parse_wal_g_backup_list(
            r#"[{"backup_name":"base_1","time":"2026-11-01T00:00:00Z","start_lsn":"0/1000000","end_lsn":"0/2000000","size":1048576},
                {"backupName":"base_2","startTime":"2026-11-02T00:00:00.000Z","size_bytes":"2048","finishTime":"2026-11-02T01:00:00Z"},
                {"name":"base_3","time":"not a date"},
                {"time":"2026-11-03T00:00:00Z"}]"#,
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].backup_id, "base_1");
        assert_eq!(rows[0].started_at, "2026-11-01T00:00:00.000Z");
        assert_eq!(rows[0].size_bytes, Some(1_048_576));
        assert_eq!(rows[0].start_lsn.as_deref(), Some("0/1000000"));
        assert_eq!(rows[1].backup_id, "base_2");
        assert_eq!(rows[1].size_bytes, Some(2048));
        assert_eq!(
            rows[1].completed_at.as_deref(),
            Some("2026-11-02T01:00:00.000Z")
        );
        assert_eq!(rows[2].backup_id, "base_3");
        assert_eq!(rows[2].started_at, "1970-01-01T00:00:00.000Z");
        assert_eq!(rows[2].completed_at, None);
        assert!(parse_wal_g_backup_list("").is_empty());
        assert!(parse_wal_g_backup_list("not json").is_empty());
        assert!(parse_wal_g_backup_list("{}").is_empty());
    }

    #[test]
    fn barman_list_parses_the_stamp_and_scales_the_unit() {
        let rows = parse_barman_backup_list(
            "pg-core 20260101T030000 - Fri Jan 01 03:00:00 2026 - Size: 1.5 GiB - WAL Size: 10 MiB\n\
             pg-core 20260102T030000 - Sat Jan 02 03:00:00 2026 - Size: 42\n\
             no backup here\n",
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].backup_id, "20260101T030000");
        assert_eq!(rows[0].started_at, "2026-01-01T03:00:00Z");
        assert_eq!(
            rows[0].completed_at.as_deref(),
            Some("2026-01-01T03:00:00Z")
        );
        assert_eq!(rows[0].size_bytes, Some(1_610_612_736));
        assert_eq!(rows[1].size_bytes, Some(42));
        assert_eq!(parse_barman_size("Size: 1.5 GiB"), Some(1_610_612_736));
        assert_eq!(parse_barman_size("Size: 2 GB"), Some(2_000_000_000));
        assert_eq!(parse_barman_size("nothing"), None);
    }

    #[test]
    fn retention_count_rounds_days_up_to_weekly_backups() {
        let config = config();
        assert_eq!(retention_count(&config, None), 8);
        assert_eq!(
            retention_count(
                &config,
                Some(PolicyView {
                    full_retention_days: 8,
                    wal_retention_days: 14,
                })
            ),
            2
        );
        assert_eq!(
            retention_count(
                &config,
                Some(PolicyView {
                    full_retention_days: 1,
                    wal_retention_days: 14,
                })
            ),
            1
        );
        assert_eq!(
            retention_count(
                &config,
                Some(PolicyView {
                    full_retention_days: 0,
                    wal_retention_days: 14,
                })
            ),
            1
        );
    }

    #[test]
    fn wal_push_fetch_and_backup_fetch_share_the_same_environment() {
        let config = config();
        let push = build_wal_g_wal_push_command(
            &config,
            "wal-g",
            BackupTarget::PostgresCore,
            Path::new("/var/lib/postgresql/18/main/pg_wal/00000001000000000000000A"),
        );
        assert_eq!(push.args[0], "wal-push");
        assert!(push.args[1].ends_with("00000001000000000000000A"));
        assert!(push.env.iter().any(|(key, _)| key == "WALG_S3_PREFIX"));

        let fetch = build_wal_g_wal_fetch_command(
            &config,
            "wal-g",
            BackupTarget::PostgresCore,
            "%f",
            Path::new("%p"),
        );
        assert_eq!(fetch.args, vec!["wal-fetch", "%f", "%p"]);

        let backup_fetch = build_wal_g_backup_fetch_command(
            &config,
            "wal-g",
            BackupTarget::PostgresCore,
            Path::new("/var/lib/pg-backup/scratch"),
        );
        assert_eq!(
            backup_fetch.args,
            vec!["backup-fetch", "/var/lib/pg-backup/scratch", "LATEST"]
        );
    }

    #[test]
    fn commands_never_put_a_secret_on_argv() {
        let config = config();
        let commands = [
            build_wal_g_backup_command(
                &config,
                "wal-g",
                BackupTarget::PostgresCore,
                BackupKind::Full,
            )
            .expect("backup"),
            build_wal_g_list_backups_command(&config, "wal-g", BackupTarget::PostgresCore),
            build_wal_g_verify_bucket_command(&config, "wal-g", BackupTarget::PostgresCore),
            build_wal_g_prune_command(&config, "wal-g", BackupTarget::PostgresCore, None),
            build_wal_g_backup_fetch_command(
                &config,
                "wal-g",
                BackupTarget::PostgresCore,
                Path::new("/tmp/restore"),
            ),
            build_wal_g_wal_push_command(
                &config,
                "wal-g",
                BackupTarget::PostgresCore,
                Path::new("/tmp/000000010000000000000001"),
            ),
            build_wal_g_wal_fetch_command(
                &config,
                "wal-g",
                BackupTarget::PostgresCore,
                "%f",
                Path::new("%p"),
            ),
            build_barman_check_command(&config, "barman", BackupTarget::PostgresCore),
            build_barman_backup_command(
                &config,
                "barman",
                BackupKind::Delta,
                BackupTarget::PostgresCore,
            ),
            build_barman_list_backups_command(&config, "barman", BackupTarget::PostgresCore),
            build_barman_cloud_backup_command(
                &config,
                "barman-cloud-backup",
                BackupTarget::PostgresCore,
            ),
        ];
        for command in commands {
            let argv = command.args.join(" ");
            assert!(!argv.contains("stub-secret"), "{argv}");
            assert!(!argv.contains("pg-secret"), "{argv}");
            assert!(!argv.contains(&config.encryption_key_hex), "{argv}");
        }
    }

    #[test]
    fn stdout_capture_is_bounded() {
        assert_eq!(bounded_stdout("short"), "short");
        let large = "x".repeat(MAX_TOOL_STDOUT_BYTES + 16);
        assert_eq!(bounded_stdout(&large).len(), MAX_TOOL_STDOUT_BYTES);
    }

    #[test]
    fn only_an_lsn_shaped_field_is_accepted_as_a_start_lsn() {
        assert!(looks_like_lsn("0/1500000"));
        assert!(looks_like_lsn("1/ABC0"));
        assert!(!looks_like_lsn(""));
        assert!(!looks_like_lsn("INFO backup pushed"));
        assert!(!looks_like_lsn("0/"));
        assert!(!looks_like_lsn("/1500000"));
        assert!(!looks_like_lsn("0/15 00000"));
        assert!(!looks_like_lsn("0/ZZZ"));
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn delta_argv_places_the_flag_before_the_data_directory() {
        let config = config();
        let full = build_wal_g_backup_command(
            &config,
            "wal-g",
            BackupTarget::PostgresCore,
            BackupKind::Full,
        )
        .expect("full");
        assert_eq!(
            full.args,
            strings(&["backup-push", "/var/lib/postgresql/18/main"])
        );
        let delta = build_wal_g_backup_command(
            &config,
            "wal-g",
            BackupTarget::PostgresCore,
            BackupKind::Delta,
        )
        .expect("delta");
        assert_eq!(
            delta.args,
            strings(&["backup-push", "--delta", "/var/lib/postgresql/18/main"])
        );
        assert!(build_wal_g_backup_command(
            &config,
            "wal-g",
            BackupTarget::AuditDb,
            BackupKind::Delta
        )
        .is_err());
    }

    #[test]
    fn the_off_site_mirror_routes_rclone_and_rsync_with_the_opt_in_delete() {
        let directory = tempfile::tempdir().expect("tempdir");
        let rclone_target = test_support::config(
            directory.path(),
            "wal-g",
            &[("BACKUP_SECONDARY_SSH_TARGET", "rclone:offsite:pg")],
        );
        let mirror =
            build_wal_g_mirror_command(&rclone_target, BackupTarget::PostgresCore).expect("mirror");
        assert_eq!(mirror.command, "rclone");
        assert_eq!(
            mirror.args,
            strings(&["copy", "s3://test-bucket/prod/postgres_core", "offsite:pg"])
        );
        assert!(
            mirror
                .env
                .iter()
                .any(|(key, value)| key == "AWS_SECRET_ACCESS_KEY"
                    && value == test_support::S3_SECRET)
        );

        let mirrored = test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("BACKUP_SECONDARY_SSH_TARGET", "rclone:offsite:pg"),
                ("BACKUP_SECONDARY_MIRROR_DELETE", "true"),
            ],
        );
        let mirror =
            build_wal_g_mirror_command(&mirrored, BackupTarget::PostgresCore).expect("mirror");
        assert_eq!(mirror.args[0], "sync");

        // A prefix that is not an object URL uses rsync (with `--delete` only on the opt-in).
        let local = test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("BACKUP_CORE_S3_PREFIX", "/srv/pg-backups/postgres_core"),
                ("BACKUP_SECONDARY_SSH_TARGET", "vault@host:/mnt/vault/"),
            ],
        );
        let mirror = build_wal_g_mirror_command(&local, BackupTarget::PostgresCore).expect("rsync");
        assert_eq!(mirror.command, "rsync");
        assert_eq!(
            mirror.args,
            strings(&[
                "-a",
                "/srv/pg-backups/postgres_core/",
                "vault@host:/mnt/vault/"
            ])
        );
        assert!(mirror.env.is_empty());
        assert!(!mirror.args.contains(&"--delete".to_owned()));

        let deleting = test_support::config(
            directory.path(),
            "wal-g",
            &[
                ("BACKUP_CORE_S3_PREFIX", "/srv/pg-backups/postgres_core"),
                ("BACKUP_SECONDARY_SSH_TARGET", "vault@host:/mnt/vault/"),
                ("BACKUP_SECONDARY_MIRROR_DELETE", "true"),
            ],
        );
        let mirror =
            build_wal_g_mirror_command(&deleting, BackupTarget::PostgresCore).expect("rsync");
        assert!(mirror.args.contains(&"--delete".to_owned()));

        assert!(build_wal_g_mirror_command(&config(), BackupTarget::PostgresCore).is_none());
    }

    #[test]
    fn a_secondary_target_check_uses_rclone_for_a_remote_and_ssh_for_a_path() {
        let directory = tempfile::tempdir().expect("tempdir");
        let remote = test_support::config(
            directory.path(),
            "wal-g",
            &[("BACKUP_SECONDARY_SSH_TARGET", "rclone:offsite:pg")],
        );
        let check = build_secondary_target_check_command(&remote).expect("rclone check");
        assert_eq!(check.command, "rclone");
        assert_eq!(check.args, strings(&["lsd", "offsite:pg"]));

        let ssh = test_support::config(
            directory.path(),
            "wal-g",
            &[(
                "BACKUP_SECONDARY_SSH_TARGET",
                "vault@198.51.100.9:/mnt/vault",
            )],
        );
        let check = build_secondary_target_check_command(&ssh).expect("ssh check");
        assert_eq!(check.command, "ssh");
        assert_eq!(
            check.args,
            strings(&[
                "-o",
                "BatchMode=yes",
                "-o",
                "ConnectTimeout=10",
                "--",
                "vault@198.51.100.9",
                "true"
            ])
        );
        let injected = test_support::config(
            directory.path(),
            "wal-g",
            &[(
                "BACKUP_SECONDARY_SSH_TARGET",
                "-oProxyCommand=id:/mnt/vault",
            )],
        );
        assert!(build_secondary_target_check_command(&injected).is_none());
        assert!(build_secondary_target_check_command(&config()).is_none());
    }

    #[test]
    fn barman_server_names_and_prefixes_follow_the_target() {
        let directory = tempfile::tempdir().expect("tempdir");
        let config = test_support::config(
            directory.path(),
            "barman",
            &[("PG_PRIMARY_HOST", "db.internal")],
        );
        assert_eq!(
            barman_server_name(&config, BackupTarget::PostgresCore),
            "db.internal"
        );
        assert_eq!(
            barman_server_name(&config, BackupTarget::AuditDb),
            "pg_audit_db"
        );
        assert_eq!(
            wal_g_s3_prefix(&config, BackupTarget::AuditDb),
            "s3://test-bucket/prod/audit_db"
        );

        let named = test_support::config(
            directory.path(),
            "barman",
            &[
                ("PG_PRIMARY_HOST", "db.internal"),
                ("BARMAN_SERVER", "primary"),
                ("BARMAN_AUDIT_SERVER", "audit-primary"),
            ],
        );
        assert_eq!(
            barman_server_name(&named, BackupTarget::PostgresCore),
            "primary"
        );
        assert_eq!(
            barman_server_name(&named, BackupTarget::AuditDb),
            "audit-primary"
        );
        assert_eq!(
            build_barman_check_command(&named, "barman", BackupTarget::AuditDb).args,
            strings(&["check", "audit-primary"])
        );
        assert_eq!(
            build_barman_list_backups_command(&named, "barman", BackupTarget::PostgresCore).args,
            strings(&["list-backup", "primary"])
        );
        let recover = build_barman_recover_command(
            &named,
            "barman",
            "20260101T030000",
            Path::new("/scratch"),
            DateTime::parse_from_rfc3339("2026-11-03T09:55:00.000Z")
                .expect("date")
                .with_timezone(&Utc),
            BackupTarget::AuditDb,
            false,
        );
        assert_eq!(
            recover.args,
            strings(&[
                "recover",
                "audit-primary",
                "20260101T030000",
                "/scratch",
                "--target-time",
                "2026-11-03T09:55:00.000Z"
            ])
        );
        let latest = build_barman_recover_command(
            &named,
            "barman",
            "20260101T030000",
            Path::new("/scratch"),
            Utc::now(),
            BackupTarget::PostgresCore,
            true,
        );
        assert!(!latest.args.contains(&"--target-time".to_owned()));
    }

    #[tokio::test]
    async fn a_non_zero_exit_becomes_a_backup_error_with_the_tool_stderr() {
        let config = config();
        let command =
            build_wal_g_list_backups_command(&config, "wal-g", BackupTarget::PostgresCore);
        let runner = crate::engine::test_support::RecordingRunner::new(|_, _| {
            crate::command_runner::CommandResult {
                code: 2,
                stdout: String::new(),
                stderr: "ERROR: bucket not found (secret=stub-s3-secret-value)".to_owned(),
            }
        });
        let error = run_checked(
            &runner,
            &command,
            BackupTarget::PostgresCore,
            BackupKind::Full,
        )
        .await
        .expect_err("non-zero exit");
        match &error {
            EngineError::Backup {
                message,
                target,
                kind,
            } => {
                assert_eq!(target.as_str(), "postgres_core");
                assert_eq!(kind.as_str(), "full");
                assert!(message.contains("wal-g failed"), "{message}");
                assert!(message.contains("bucket not found"), "{message}");
                assert!(message.chars().count() <= 520, "{message}");
            }
            other => panic!("expected a backup error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_tool_that_cannot_start_is_a_backup_error_not_a_panic() {
        let command = ToolCommand {
            command: "/nonexistent/backup-tool-4242".to_owned(),
            args: vec!["backup-list".to_owned()],
            env: Vec::new(),
            timeout_ms: 1_000,
        };
        let runner = crate::command_runner::SpawnCommandRunner::new(false, None);
        let error = run_checked(
            &runner,
            &command,
            BackupTarget::PostgresCore,
            BackupKind::Full,
        )
        .await
        .expect_err("spawn failure");
        assert!(matches!(&error, EngineError::Backup { .. }), "{error:?}");
        assert!(error.to_string().contains("could not start"), "{error}");
        assert!(!error.to_string().contains(test_support::S3_SECRET));
    }

    #[test]
    fn the_default_prune_count_is_the_configured_retention() {
        let config = config();
        let prune = build_wal_g_prune_command(&config, "wal-g", BackupTarget::PostgresCore, None);
        assert_eq!(
            prune.args,
            strings(&["delete", "retain", "FULL", "8", "--confirm"])
        );
        let audit = build_wal_g_prune_command(&config, "wal-g", BackupTarget::AuditDb, None);
        assert!(audit
            .env
            .iter()
            .any(|(key, value)| key == "WALG_S3_PREFIX" && value == "s3://bucket/prod/audit_db"));
    }
}
