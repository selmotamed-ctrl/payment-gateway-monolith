//! Engine contract, target expansion, psql/WAL health helpers and engine selection.
//! Port of `deploy/backup-daemon/src/backupEngine.ts`.
//!
//! All three engines the TS daemon supports are implemented: `pg-native` (see [`pg_native`]),
//! `wal-g` (see [`wal_g`]) and `barman` (see [`barman`]). The alternate engines resolve their
//! binaries at boot and refuse to start when one is missing; an unknown mode is refused too.

pub mod alternate;
pub mod barman;
pub mod pg_native;
pub mod wal_g;

#[cfg(test)]
pub(crate) mod test_support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::artifacts::ArtifactRepository;
use crate::command_runner::{BoxFuture, CommandResult, CommandRunner, RunOptions};
use crate::config::{is_audit_configured, Config, PgEndpoint};
use crate::pg_tools::{connection_env, pg_bin, run_tool, ToolCommand};
use crate::wal_names::{parse_wal_archive_status, WalArchiveStatus, DEFAULT_WAL_SEGMENT_BYTES};

pub const RECOVERY_TARGETS: [&str; 2] = ["postgres_core", "audit_db"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupTarget {
    All,
    PostgresCore,
    AuditDb,
    Redis,
}

impl BackupTarget {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::PostgresCore => "postgres_core",
            Self::AuditDb => "audit_db",
            Self::Redis => "redis",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "all" => Some(Self::All),
            "postgres_core" => Some(Self::PostgresCore),
            "audit_db" => Some(Self::AuditDb),
            "redis" => Some(Self::Redis),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryTarget {
    PostgresCore,
    AuditDb,
}

impl RecoveryTarget {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PostgresCore => "postgres_core",
            Self::AuditDb => "audit_db",
        }
    }

    #[must_use]
    pub fn as_backup_target(self) -> BackupTarget {
        match self {
            Self::PostgresCore => BackupTarget::PostgresCore,
            Self::AuditDb => BackupTarget::AuditDb,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupKind {
    Full,
    Delta,
}

impl BackupKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Delta => "delta",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "full" => Some(Self::Full),
            "delta" => Some(Self::Delta),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupStorageTarget {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub healthy: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WalHealth {
    pub archive_lag_seconds: u64,
    pub current_lsn: String,
    pub last_archived_lsn: String,
    pub lag_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EngineHealth {
    pub healthy: bool,
    pub wal: WalHealth,
    pub targets: Vec<BackupStorageTarget>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupExecutionResult {
    pub size_bytes: Option<u64>,
    pub start_lsn: Option<String>,
    pub end_lsn: Option<String>,
    pub storage_targets: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupSummary {
    pub backup_id: String,
    pub started_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_lsn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_lsn: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RecoverRequest {
    pub target: RecoveryTarget,
    /// Recovery target. Ignored when `latest` is set.
    pub target_time: DateTime<Utc>,
    /// Disaster recovery: replay everything available instead of stopping at a time.
    pub latest: bool,
    pub target_dir: PathBuf,
    pub port: u16,
}

#[derive(Debug, Clone, Default)]
pub struct RecoverResult {
    pub replayed_lsn: Option<String>,
    pub recovery_conf: Option<String>,
    /// Set only when the engine deliberately prepared an empty, initialized data dir.
    pub initialized_empty_dir: bool,
}

#[derive(Debug, Clone)]
pub struct RecoverLogicalRequest {
    pub database: String,
    pub host: String,
    pub port: u16,
    pub user: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalIngestOutcome {
    pub status: String,
    pub key: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolicyView {
    pub full_retention_days: u32,
    pub wal_retention_days: u32,
}

#[derive(Debug, Clone)]
pub enum EngineError {
    Backup {
        message: String,
        target: String,
        kind: String,
    },
    Wal(crate::wal_archive::WalIngestError),
    Store(String),
    Configuration(String),
    Unsupported(String),
    Other(String),
}

impl EngineError {
    #[must_use]
    pub fn backup(message: impl Into<String>, target: BackupTarget, kind: BackupKind) -> Self {
        Self::Backup {
            message: message.into(),
            target: target.as_str().to_owned(),
            kind: kind.as_str().to_owned(),
        }
    }
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Backup { message, .. } => formatter.write_str(message),
            Self::Wal(error) => formatter.write_str(&error.message),
            Self::Store(message) | Self::Configuration(message) | Self::Other(message) => {
                formatter.write_str(message)
            }
            Self::Unsupported(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for EngineError {}

pub type EngineFuture<'a, T> = BoxFuture<'a, Result<T, EngineError>>;

pub trait BackupEngine: Send + Sync {
    fn overview_health(&self) -> EngineFuture<'_, EngineHealth>;

    fn trigger_backup(
        &self,
        target: BackupTarget,
        kind: BackupKind,
    ) -> EngineFuture<'_, BackupExecutionResult>;

    fn list_backups(
        &self,
        limit: usize,
        target: Option<BackupTarget>,
    ) -> EngineFuture<'_, Vec<BackupSummary>>;

    fn ingest_wal(
        &self,
        _target: &str,
        _file: &str,
        _body: Vec<u8>,
        _declared_length: Option<u64>,
    ) -> EngineFuture<'_, WalIngestOutcome> {
        Box::pin(async move {
            Err(EngineError::Unsupported(
                "wal_push_not_supported: this engine does not accept WAL uploads".to_owned(),
            ))
        })
    }

    fn recover(&self, _request: RecoverRequest) -> EngineFuture<'_, RecoverResult> {
        Box::pin(async move {
            Err(EngineError::Unsupported(
                "this engine does not implement recover()".to_owned(),
            ))
        })
    }

    fn restore_logical(&self, _request: RecoverLogicalRequest) -> EngineFuture<'_, (bool, String)> {
        Box::pin(async move {
            Err(EngineError::Unsupported(
                "this engine does not implement restoreLogical()".to_owned(),
            ))
        })
    }

    fn prune(&self, _target: BackupTarget, _kind: Option<BackupKind>) -> EngineFuture<'_, ()> {
        Box::pin(async { Ok(()) })
    }

    fn reconstruct_runs(&self) -> EngineFuture<'_, Vec<crate::catalog::BackupRun>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn wal_status(&self) -> Option<Value> {
        None
    }

    fn repository(&self) -> Option<Arc<ArtifactRepository>> {
        None
    }

    fn start(&self) -> EngineFuture<'_, ()> {
        Box::pin(async { Ok(()) })
    }

    fn stop(&self) -> EngineFuture<'_, ()> {
        Box::pin(async { Ok(()) })
    }

    fn supports_wal_ingest(&self) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// psql helpers
// ---------------------------------------------------------------------------

pub const WAL_LAG_QUERY: &str =
    "SELECT COALESCE(pg_last_wal_replay_lsn(), pg_last_wal_receive_lsn())::text AS last_replayed_lsn, pg_current_wal_lsn()::text AS current_lsn;";

/// `last_archived_wal` is a segment FILE NAME, so it is returned as text and the byte lag is
/// computed from segment numbers in code; it is never fed to `pg_wal_lsn_diff()`.
pub const WAL_ARCHIVE_STATUS_QUERY: &str = "SELECT COALESCE(last_archived_wal, '') AS last_archived_wal, CASE WHEN last_archived_time IS NULL THEN 0 ELSE GREATEST(0, ROUND(EXTRACT(EPOCH FROM (now() - last_archived_time))))::bigint END::text AS lag_seconds, COALESCE(archived_count, 0)::text AS archived_count, COALESCE(failed_count, 0)::text AS failed_count, pg_current_wal_lsn()::text AS current_lsn, pg_walfile_name(pg_current_wal_lsn()) AS current_wal_file, (last_failed_time IS NOT NULL AND (last_archived_time IS NULL OR last_failed_time > last_archived_time))::text AS failing FROM pg_stat_archiver;";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplicaEndpoint {
    pub id: String,
    pub host: String,
    pub port: u16,
}

/// Parses `nodeId@sshHost:sshPort:privateIp:servicePort` as well as `host` / `host:port` entries.
#[must_use]
pub fn parse_replica_nodes(value: &str) -> Vec<ReplicaEndpoint> {
    let mut entries = Vec::new();
    for raw in value.split(',') {
        let entry = raw.trim();
        if entry.is_empty() {
            continue;
        }
        let (id, without_node_id) = match entry.split_once('@') {
            Some((id, rest)) => (id.to_owned(), rest),
            None => (entry.to_owned(), entry),
        };
        // Bracketed IPv6 (`[2001:db8::1]:5433`) must be parsed before the generic colon split;
        // otherwise the address is split into many pieces and misread.
        if let Some(rest) = without_node_id.strip_prefix('[') {
            if let Some((host, tail)) = rest.split_once(']') {
                if !host.is_empty() {
                    entries.push(ReplicaEndpoint {
                        id,
                        host: host.to_owned(),
                        port: tail
                            .strip_prefix(':')
                            .and_then(|value| value.parse().ok())
                            .unwrap_or(5432),
                    });
                }
                continue;
            }
        }
        let pieces: Vec<&str> = without_node_id.split(':').collect();
        if pieces.len() >= 4 {
            let host = pieces[2].to_owned();
            if !host.is_empty() {
                entries.push(ReplicaEndpoint {
                    id,
                    host,
                    port: pieces[3].parse().unwrap_or(5432),
                });
            }
        } else if pieces.len() >= 2 {
            let host = pieces[0].to_owned();
            if !host.is_empty() {
                entries.push(ReplicaEndpoint {
                    id,
                    host,
                    port: pieces[1].parse().unwrap_or(5432),
                });
            }
        } else if let Some(host) = pieces.first() {
            if !host.is_empty() {
                entries.push(ReplicaEndpoint {
                    id: id.clone(),
                    host: (*host).to_owned(),
                    port: 5432,
                });
            }
        }
    }
    entries
}

#[must_use]
pub fn build_psql_command(
    config: &Config,
    query: &str,
    database: &str,
    endpoint: &PgEndpoint,
    user: &str,
) -> ToolCommand {
    ToolCommand {
        command: pg_bin(config, "psql"),
        args: vec![
            "-h".to_owned(),
            endpoint.host.clone(),
            "-p".to_owned(),
            endpoint.port.to_string(),
            "-U".to_owned(),
            user.to_owned(),
            "-d".to_owned(),
            database.to_owned(),
            "-X".to_owned(),
            "-A".to_owned(),
            "-t".to_owned(),
            "-v".to_owned(),
            "ON_ERROR_STOP=1".to_owned(),
            "-c".to_owned(),
            query.to_owned(),
        ],
        env: connection_env(config, &endpoint.password, &config.pg_sslmode),
        timeout_ms: config.command_timeout_ms,
    }
}

#[must_use]
pub fn build_wal_lag_query_command(config: &Config) -> ToolCommand {
    let replica = parse_replica_nodes(&config.pg_replica_nodes)
        .into_iter()
        .next()
        .unwrap_or(ReplicaEndpoint {
            id: "primary".to_owned(),
            host: config.pg_primary_host.clone(),
            port: config.pg_primary_port,
        });
    build_psql_command(
        config,
        WAL_LAG_QUERY,
        &config.pg_primary_db_name,
        &PgEndpoint {
            host: replica.host,
            port: replica.port,
            user: config.pg_primary_user.clone(),
            password: config.pg_primary_password.clone(),
        },
        &config.pg_primary_user,
    )
}

#[must_use]
pub fn build_wal_archive_status_command(config: &Config) -> ToolCommand {
    build_psql_command(
        config,
        WAL_ARCHIVE_STATUS_QUERY,
        &config.pg_primary_db_name,
        &PgEndpoint {
            host: config.pg_primary_host.clone(),
            port: config.pg_primary_port,
            user: config.pg_primary_user.clone(),
            password: config.pg_primary_password.clone(),
        },
        &config.pg_primary_user,
    )
}

#[must_use]
pub fn parse_field_row(stdout: &str) -> Vec<String> {
    stdout
        .trim()
        .split('\n')
        .next()
        .map(|row| {
            row.split('|')
                .map(|value| value.trim().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[must_use]
pub fn error_text(result: &CommandResult) -> String {
    let text = if !result.stderr.is_empty() {
        &result.stderr
    } else if !result.stdout.is_empty() {
        &result.stdout
    } else {
        return format!("exit code {}", result.code);
    };
    text.trim().chars().take(500).collect()
}

pub async fn run_checked(
    runner: &dyn CommandRunner,
    command: &ToolCommand,
    target: BackupTarget,
    kind: BackupKind,
) -> Result<CommandResult, EngineError> {
    match run_tool(runner, command, &command.command).await {
        Ok(result) => Ok(result),
        Err(message) => Err(EngineError::backup(message, target, kind)),
    }
}

/// What `target = "all"` means for this deployment.
#[must_use]
pub fn expand_targets(config: &Config, target: BackupTarget) -> Vec<BackupTarget> {
    if target != BackupTarget::All {
        return vec![target];
    }
    let mut targets = vec![BackupTarget::PostgresCore];
    if is_audit_configured(config) {
        targets.push(BackupTarget::AuditDb);
    }
    if config.redis_url.is_some() {
        targets.push(BackupTarget::Redis);
    }
    targets
}

pub fn wal_health_for<'a>(
    config: &'a Config,
    runner: &'a dyn CommandRunner,
) -> BoxFuture<'a, WalHealth> {
    Box::pin(async move {
        let mut health = WalHealth::default();
        let lag_command = build_wal_lag_query_command(config);
        if let Ok(result) = runner
            .run(
                &lag_command.command,
                &lag_command.args,
                RunOptions {
                    env: lag_command.env.clone(),
                    input: None,
                    timeout_ms: Some(lag_command.timeout_ms),
                },
            )
            .await
        {
            if result.code == 0 {
                let fields = parse_field_row(&result.stdout);
                health.last_archived_lsn = fields.first().cloned().unwrap_or_default();
                health.current_lsn = fields.get(1).cloned().unwrap_or_default();
            }
        }
        let archive_command = build_wal_archive_status_command(config);
        if let Ok(result) = runner
            .run(
                &archive_command.command,
                &archive_command.args,
                RunOptions {
                    env: archive_command.env.clone(),
                    input: None,
                    timeout_ms: Some(archive_command.timeout_ms),
                },
            )
            .await
        {
            if result.code == 0 {
                let status: WalArchiveStatus =
                    parse_wal_archive_status(&result.stdout, DEFAULT_WAL_SEGMENT_BYTES);
                if !status.last_archived_wal.is_empty() {
                    health.last_archived_lsn = status.last_archived_wal.clone();
                }
                if !status.current_lsn.is_empty() {
                    health.current_lsn = status.current_lsn.clone();
                }
                health.archive_lag_seconds = status.lag_seconds;
                health.lag_bytes = status.lag_bytes;
            }
        }
        health
    })
}

pub async fn check_target(
    runner: &dyn CommandRunner,
    id: &str,
    name: &str,
    kind: &str,
    command: &ToolCommand,
) -> BackupStorageTarget {
    match runner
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
    {
        Ok(result) => BackupStorageTarget {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: kind.to_owned(),
            healthy: result.code == 0,
            detail: if result.code == 0 {
                "reachable".to_owned()
            } else {
                error_text(&result)
            },
        },
        Err(error) => BackupStorageTarget {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: kind.to_owned(),
            healthy: false,
            detail: error.to_string(),
        },
    }
}

type RedisCliConnection = (Vec<String>, Vec<(String, String)>);

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// `decodeURIComponent` for a Redis userinfo password.
///
/// A malformed `%` escape (or a decoded byte sequence that is not UTF-8) is left exactly as
/// configured: the TS daemon drops the Redis target in that case, which would silently skip the
/// snapshot; sending the configured bytes fails loudly instead.
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0_usize;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) =
                (hex_nibble(bytes[index + 1]), hex_nibble(bytes[index + 2]))
            {
                output.push(high * 16 + low);
                index += 3;
                continue;
            }
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(output).unwrap_or_else(|_| value.to_owned())
}

/// `redisCliConnection`: `-h`/`-p` argv plus `REDISCLI_AUTH` in the environment (never argv).
///
/// A URL without a `scheme://` prefix or without a host is treated as unconfigured, matching the
/// TS daemon's `new URL()` failure path. The password is percent-decoded exactly like `url.password`.
fn redis_cli_connection(config: &Config) -> Option<RedisCliConnection> {
    let url = config.redis_url.as_ref()?;
    let (scheme, stripped) = url.split_once("://")?;
    if scheme.is_empty() || stripped.is_empty() {
        return None;
    }
    let (authority, _path) = stripped.split_once('/').unwrap_or((stripped, ""));
    let (auth, host_port) = match authority.rsplit_once('@') {
        Some((auth, host_port)) => (Some(auth), host_port),
        None => (None, authority),
    };
    // Bracketed IPv6 (`[::1]`, `[::1]:6379`) must not be split on one of its own colons.
    let (host, port): (String, &str) = match host_port.strip_prefix('[') {
        Some(rest) => {
            let (address, tail) = rest.split_once(']').unwrap_or((rest, ""));
            (
                format!("[{address}]"),
                tail.strip_prefix(':')
                    .filter(|value| !value.is_empty())
                    .unwrap_or("6379"),
            )
        }
        None => match host_port.rsplit_once(':') {
            Some((host, port)) => (host.to_owned(), port),
            None => (host_port.to_owned(), "6379"),
        },
    };
    if host.is_empty()
        || port.is_empty()
        || !port.bytes().all(|byte| byte.is_ascii_digit())
        || port.parse::<u16>().is_err()
    {
        return None;
    }
    let mut args = vec!["-h".to_owned(), host, "-p".to_owned(), port.to_owned()];
    let mut env = Vec::new();
    if let Some(auth) = auth {
        // `url.password` is the part after the user separator; `redis://user@host` has no password.
        if let Some((_user, password)) = auth.split_once(':') {
            if !password.is_empty() {
                env.push(("REDISCLI_AUTH".to_owned(), percent_decode(password)));
            }
        }
    }
    args.shrink_to_fit();
    Some((args, env))
}

#[must_use]
pub fn build_redis_snapshot_command(config: &Config) -> Option<ToolCommand> {
    let (mut args, env) = redis_cli_connection(config)?;
    args.push("BGSAVE".to_owned());
    Some(ToolCommand {
        command: config.redis_cli_bin.clone(),
        args,
        env,
        timeout_ms: config.redis_timeout_ms,
    })
}

#[must_use]
pub fn build_redis_rdb_command(config: &Config, path: &std::path::Path) -> Option<ToolCommand> {
    let (mut args, env) = redis_cli_connection(config)?;
    args.push("--rdb".to_owned());
    args.push(path.to_string_lossy().into_owned());
    Some(ToolCommand {
        command: config.redis_cli_bin.clone(),
        args,
        env,
        timeout_ms: config.redis_timeout_ms,
    })
}

/// `INFO persistence`, used as an advisory preflight before a snapshot.
#[must_use]
pub fn build_redis_persistence_command(config: &Config) -> Option<ToolCommand> {
    let (mut args, env) = redis_cli_connection(config)?;
    args.push("INFO".to_owned());
    args.push("persistence".to_owned());
    Some(ToolCommand {
        command: config.redis_cli_bin.clone(),
        args,
        env,
        // The probe itself is tiny; never let a wedged server hold a worker for the full deadline.
        timeout_ms: config.redis_timeout_ms.min(15_000),
    })
}

#[must_use]
pub fn build_redis_ping_command(config: &Config) -> Option<ToolCommand> {
    let (mut args, env) = redis_cli_connection(config)?;
    args.push("PING".to_owned());
    Some(ToolCommand {
        command: config.redis_cli_bin.clone(),
        args,
        env,
        timeout_ms: config.redis_timeout_ms.min(15_000),
    })
}

/// Inspect `INFO persistence` and describe why a snapshot would block, if it would.
///
/// A failed or long-running BGSAVE makes `redis-cli --rdb` wait for the in-progress save. Turning
/// that into a fast, actionable error is the difference between a 20-second failure and a
/// 30-minute hang on an unattended backup.
#[must_use]
pub fn redis_snapshot_blocker(info: &str, stuck_after_secs: u64) -> Option<String> {
    fn field<'a>(info: &'a str, name: &str) -> Option<&'a str> {
        info.lines().find_map(|line| {
            let line = line.trim_end_matches('\r');
            line.strip_prefix(name)
                .and_then(|rest| rest.strip_prefix(':'))
        })
    }

    if field(info, "loading") == Some("1") || field(info, "async_loading") == Some("1") {
        return Some(
            "Redis is still loading its dataset; retry the backup after loading finishes"
                .to_owned(),
        );
    }
    if field(info, "rdb_last_bgsave_status") == Some("err") {
        return Some(
            "the last Redis background save failed (rdb_last_bgsave_status:err); check the Redis log and that its data directory is writable before retrying"
                .to_owned(),
        );
    }
    if field(info, "rdb_bgsave_in_progress") == Some("1") {
        let running = field(info, "rdb_current_bgsave_time_sec")
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        if running >= stuck_after_secs {
            return Some(format!(
                "a Redis background save has been running for {running}s (stuck threshold {stuck_after_secs}s), so the snapshot would block; restart Redis or free its data directory, then retry"
            ));
        }
    }
    None
}

/// Fail before `BGSAVE`/`--rdb` when Redis reports a stuck or failed persistence state.
///
/// The probe is advisory: an older Redis without `INFO persistence` (or with the command renamed)
/// must not take backups down, so a failed probe is ignored and the bounded command deadline still
/// protects the worker.
pub async fn ensure_redis_snapshot_ready(
    runner: &dyn CommandRunner,
    config: &Config,
    target: BackupTarget,
    kind: BackupKind,
) -> Result<(), EngineError> {
    let Some(probe) = build_redis_persistence_command(config) else {
        return Ok(());
    };
    match run_tool(runner, &probe, "redis INFO persistence").await {
        Ok(result) if result.code == 0 => {
            match redis_snapshot_blocker(&result.stdout, config.redis_bgsave_stuck_seconds) {
                Some(reason) => Err(EngineError::backup(reason, target, kind)),
                None => Ok(()),
            }
        }
        _ => Ok(()),
    }
}

/// Append the operator hint when a `redis-cli` command hit its deadline.
#[must_use]
pub fn redis_timeout_hint(message: String, timeout_ms: u64) -> String {
    if message.contains("timed out") {
        format!(
            "{message}; Redis did not finish within {}s — this usually means a stuck BGSAVE or an unwritable Redis data directory",
            timeout_ms / 1000
        )
    } else {
        message
    }
}

/// Engine dependencies, shared with the scheduler (live retention policy) and the drill runner
/// (the artifact repository for object-storage parity).
#[derive(Clone, Default)]
pub struct EngineDeps {
    pub repository: Option<Arc<ArtifactRepository>>,
    pub get_policy: Option<Arc<dyn Fn() -> PolicyView + Send + Sync>>,
    pub clock: Option<Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>>,
}

/// Resolves an executable from an absolute/relative path or from `PATH`.
#[must_use]
pub fn resolve_program(binary: &str) -> Option<PathBuf> {
    let trimmed = binary.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = Path::new(trimmed);
    if trimmed.contains('/') || trimmed.contains('\\') || candidate.is_absolute() {
        if is_executable_file(candidate) {
            return Some(candidate.to_path_buf());
        }
        return None;
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(trimmed))
        .find(|candidate| is_executable_file(candidate))
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    true
}

/// Resolves a configured tool, or returns the boot-time precondition error.
///
/// The message names the configuration key and the mode so a failed deployment says which binary to
/// install; nothing is spawned and nothing panics.
pub fn require_program(binary: &str, config_key: &str, mode: &str) -> Result<String, EngineError> {
    resolve_program(binary)
        .map(|path| path.to_string_lossy().into_owned())
        .ok_or_else(|| {
            EngineError::Configuration(format!(
                "BACKUP_ENGINE_MODE={mode}: {config_key}='{binary}' was not found on PATH or as an \
                 executable file; install the {mode} tool or point {config_key} at it"
            ))
        })
}

/// Repository for an engine: the injected one (tests/drills) or the configured tiers.
fn engine_repository(
    config: &Arc<Config>,
    runner: &Arc<dyn CommandRunner>,
    deps: &EngineDeps,
) -> Result<Arc<ArtifactRepository>, EngineError> {
    match &deps.repository {
        Some(repository) => Ok(Arc::clone(repository)),
        None => crate::artifacts::build_repository(config, Arc::clone(runner))
            .map(Arc::new)
            .map_err(|error| EngineError::Configuration(error.to_string())),
    }
}

/// Builds the configured engine (all three TS modes are ported).
pub fn create_backup_engine(
    config: Arc<Config>,
    runner: Arc<dyn CommandRunner>,
    deps: EngineDeps,
) -> Result<Arc<dyn BackupEngine>, EngineError> {
    match config.engine_mode.as_str() {
        "pg-native" => {
            let repository = engine_repository(&config, &runner, &deps)?;
            Ok(Arc::new(pg_native::PgNativeEngine::new(
                config, runner, repository, deps,
            )?))
        }
        "wal-g" => {
            let repository = engine_repository(&config, &runner, &deps)?;
            Ok(Arc::new(wal_g::WalGEngine::new(
                config, runner, repository, deps,
            )?))
        }
        "barman" => {
            let repository = engine_repository(&config, &runner, &deps)?;
            Ok(Arc::new(barman::BarmanEngine::new(
                config, runner, repository, deps,
            )?))
        }
        other => Err(EngineError::Configuration(format!(
            "BACKUP_ENGINE_MODE={other} is not implemented by backup-daemon-rs; supported modes \
             are pg-native, wal-g and barman"
        ))),
    }
}

/// Overview fallback when the engine cannot be asked at all.
#[must_use]
pub fn engine_failure_health(message: &str) -> EngineHealth {
    EngineHealth {
        healthy: false,
        wal: WalHealth::default(),
        targets: vec![BackupStorageTarget {
            id: "engine".to_owned(),
            name: "Backup Engine".to_owned(),
            kind: "database".to_owned(),
            healthy: false,
            detail: message.to_owned(),
        }],
    }
}

/// Empty WAL health used by the overview fallback.
#[must_use]
pub fn empty_wal_health() -> WalHealth {
    WalHealth::default()
}

/// Small helper used by `wal_status` JSON assembly.
#[must_use]
pub fn wal_stream_health_target(
    target: &str,
    running: bool,
    started_at: Option<&str>,
    last_error: Option<&str>,
    lag_bytes: Option<u64>,
    alert_bytes: u64,
) -> BackupStorageTarget {
    let lag = match lag_bytes {
        Some(bytes) => format!(
            "{:.1} MiB behind the primary",
            bytes as f64 / (1024.0 * 1024.0)
        ),
        None => "lag unknown".to_owned(),
    };
    let too_far = lag_bytes.is_some_and(|bytes| bytes > alert_bytes);
    BackupStorageTarget {
        id: format!("wal-stream-{target}"),
        name: format!("WAL Stream ({target})"),
        kind: "database".to_owned(),
        healthy: running && !too_far,
        detail: if !running {
            last_error
                .unwrap_or("pg_receivewal is not running")
                .to_owned()
        } else if too_far {
            format!(
                "streaming but {lag} (alert above {} MiB)",
                alert_bytes / (1024 * 1024)
            )
        } else {
            format!("streaming since {}, {lag}", started_at.unwrap_or("unknown"))
        },
    }
}

#[must_use]
pub fn minimal_targets_json(targets: &[BackupStorageTarget]) -> Value {
    serde_json::to_value(targets).unwrap_or_else(|_| json!([]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_config::Env;

    fn config() -> Config {
        Config::from_env(
            &Env::default()
                .with_value("BACKUP_ENGINE_MODE", "pg-native")
                .with_value(
                    "BACKUP_ENCRYPTION_KEY_HEX",
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                ),
        )
        .expect("config")
    }

    #[test]
    fn redis_preflight_flags_a_stuck_or_failed_background_save() {
        let healthy =
            "loading:0\r\nasync_loading:0\r\nrdb_bgsave_in_progress:0\r\nrdb_last_bgsave_status:ok\r\n";
        assert_eq!(redis_snapshot_blocker(healthy, 60), None);

        let running =
            "loading:0\r\nrdb_bgsave_in_progress:1\r\nrdb_current_bgsave_time_sec:12\r\nrdb_last_bgsave_status:ok\r\n";
        assert_eq!(redis_snapshot_blocker(running, 60), None);

        let stuck =
            "loading:0\r\nrdb_bgsave_in_progress:1\r\nrdb_current_bgsave_time_sec:666\r\nrdb_last_bgsave_status:ok\r\n";
        let reason = redis_snapshot_blocker(stuck, 60).expect("stuck");
        assert!(reason.contains("666s"), "{reason}");

        let failed = "rdb_last_bgsave_status:err\r\n";
        assert!(redis_snapshot_blocker(failed, 60)
            .expect("failed")
            .contains("background save failed"));

        let loading = "loading:1\r\n";
        assert!(redis_snapshot_blocker(loading, 60)
            .expect("loading")
            .contains("loading"));

        let hint = redis_timeout_hint(
            "command timed out after 120000ms: redis-cli".to_owned(),
            120_000,
        );
        assert!(hint.contains("stuck BGSAVE"), "{hint}");
    }

    #[test]
    fn expand_targets_follows_the_topology() {
        let config = config();
        assert_eq!(
            expand_targets(&config, BackupTarget::All),
            vec![BackupTarget::PostgresCore, BackupTarget::AuditDb]
        );
        let with_redis = Config::from_env(
            &Env::default()
                .with_value("BACKUP_ENGINE_MODE", "pg-native")
                .with_value(
                    "BACKUP_ENCRYPTION_KEY_HEX",
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                )
                .with_value("REDIS_URL", "redis://127.0.0.1:6379"),
        )
        .expect("config");
        assert!(expand_targets(&with_redis, BackupTarget::All).contains(&BackupTarget::Redis));
        assert_eq!(
            expand_targets(&config, BackupTarget::AuditDb),
            vec![BackupTarget::AuditDb]
        );
    }

    #[test]
    fn replica_nodes_parse_both_forms() {
        let nodes = parse_replica_nodes("node1@10.0.0.1:22:10.0.0.1:5432,db2:5433,plain");
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[0].host, "10.0.0.1");
        assert_eq!(nodes[1].port, 5433);
        assert_eq!(nodes[2].host, "plain");

        let ipv6 = parse_replica_nodes("node1@[2001:db8::1]:6543");
        assert_eq!(ipv6.len(), 1);
        assert_eq!(ipv6[0].host, "2001:db8::1");
        assert_eq!(ipv6[0].port, 6543);
    }

    fn config_with_redis(url: &str) -> Config {
        Config::from_env(
            &Env::default()
                .with_value("BACKUP_ENGINE_MODE", "pg-native")
                .with_value(
                    "BACKUP_ENCRYPTION_KEY_HEX",
                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                )
                .with_value("REDIS_URL", url),
        )
        .expect("config")
    }

    #[test]
    fn redis_commands_match_the_ts_builders() {
        let config = config_with_redis("redis://:p%40ss@127.0.0.1:6380/2");
        let snapshot = build_redis_snapshot_command(&config).expect("snapshot");
        assert_eq!(snapshot.command, "redis-cli");
        assert_eq!(
            snapshot.args,
            vec!["-h", "127.0.0.1", "-p", "6380", "BGSAVE"]
        );
        // `url.password` is percent-decoded and travels in the environment, never argv.
        assert_eq!(
            snapshot.env,
            vec![("REDISCLI_AUTH".to_owned(), "p@ss".to_owned())]
        );
        assert!(!snapshot.args.join(" ").contains("p@ss"));

        let rdb =
            build_redis_rdb_command(&config, std::path::Path::new("/tmp/dump.rdb")).expect("rdb");
        assert_eq!(
            rdb.args,
            vec!["-h", "127.0.0.1", "-p", "6380", "--rdb", "/tmp/dump.rdb"]
        );
        // Redis commands use the dedicated snapshot deadline, not the generic 30-minute one.
        assert_eq!(snapshot.timeout_ms, config.redis_timeout_ms);
        assert_eq!(rdb.timeout_ms, config.redis_timeout_ms);
        let persistence = build_redis_persistence_command(&config).expect("persistence");
        assert_eq!(
            persistence.args,
            vec!["-h", "127.0.0.1", "-p", "6380", "INFO", "persistence"]
        );
        assert_eq!(persistence.timeout_ms, config.redis_timeout_ms.min(15_000));
        let ping = build_redis_ping_command(&config).expect("ping");
        assert_eq!(ping.args, vec!["-h", "127.0.0.1", "-p", "6380", "PING"]);

        // Default port, no auth.
        let plain = config_with_redis("redis://cache.internal");
        let ping = build_redis_ping_command(&plain).expect("ping");
        assert_eq!(
            ping.args,
            vec!["-h", "cache.internal", "-p", "6379", "PING"]
        );
        assert!(ping.env.is_empty());

        // Bracketed IPv6 keeps its colons and defaults the port.
        let ipv6 = config_with_redis("redis://[::1]:6390");
        let ping = build_redis_ping_command(&ipv6).expect("ipv6 ping");
        assert_eq!(ping.args, vec!["-h", "[::1]", "-p", "6390", "PING"]);
        let ipv6_default = config_with_redis("redis://[::1]");
        let ping = build_redis_ping_command(&ipv6_default).expect("ipv6 ping");
        assert_eq!(ping.args, vec!["-h", "[::1]", "-p", "6379", "PING"]);

        // A username without a colon is not a password.
        let username_only = config_with_redis("redis://cache-user@cache.internal:6379");
        let ping = build_redis_ping_command(&username_only).expect("ping");
        assert!(ping.env.is_empty());

        // No URL / a URL without a scheme / an empty host / a non-numeric port is "not configured".
        assert!(build_redis_snapshot_command(&self::config()).is_none());
        for invalid in [
            "127.0.0.1:6379",
            "redis://",
            "redis://:secret@",
            "redis://cache.internal:not-a-port",
            "redis://cache.internal:70000",
        ] {
            assert!(
                build_redis_snapshot_command(&config_with_redis(invalid)).is_none(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn a_malformed_percent_escape_is_sent_as_written() {
        assert_eq!(percent_decode("plain"), "plain");
        assert_eq!(percent_decode("p%40ss"), "p@ss");
        assert_eq!(percent_decode("p%2Fss"), "p/ss");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("bad%zz"), "bad%zz");
    }

    #[tokio::test]
    async fn the_factory_selects_each_engine_and_refuses_an_unknown_mode() {
        let directory = tempfile::tempdir().expect("tempdir");
        use crate::engine::test_support;

        // pg-native needs no external binary.
        let native = Arc::new(test_support::config(directory.path(), "pg-native", &[]));
        let engine = create_backup_engine(
            Arc::clone(&native),
            Arc::new(crate::command_runner::SpawnCommandRunner::new(true, None)),
            EngineDeps::default(),
        )
        .expect("pg-native factory");
        assert!(engine.repository().is_some());
        assert!(
            engine.wal_status().is_some(),
            "pg-native exposes WAL status"
        );

        // wal-g and barman are selected when their binaries resolve, and the call they make proves
        // which adapter was built.
        for (mode, binary_key, expected_args) in [
            ("wal-g", "WALG_BIN", vec!["backup-list", "--json"]),
            ("barman", "BARMAN_BIN", vec!["list-backup", "127.0.0.1"]),
        ] {
            let stub = test_support::stub_program(
                directory.path(),
                &format!("{mode}-stub"),
                &directory.path().join(format!("{mode}.argv")),
                &directory.path().join(format!("{mode}.env")),
                "exit 0\n",
            );
            let mut overrides = vec![(binary_key, stub.to_string_lossy().into_owned())];
            if mode == "barman" {
                let cloud = test_support::stub_program(
                    directory.path(),
                    "barman-cloud-stub",
                    &directory.path().join("cloud.argv"),
                    &directory.path().join("cloud.env"),
                    "exit 0\n",
                );
                overrides.push(("BARMAN_CLOUD_BIN", cloud.to_string_lossy().into_owned()));
                // Barman must not require the WAL-G binary: a Barman-only host may not have it.
                let missing_wal_g = directory.path().join("missing-wal-g");
                overrides.push(("WALG_BIN", missing_wal_g.to_string_lossy().into_owned()));
            }
            let borrowed: Vec<(&str, &str)> = overrides
                .iter()
                .map(|(key, value)| (*key, value.as_str()))
                .collect();
            let config = Arc::new(test_support::config(directory.path(), mode, &borrowed));
            let runner = Arc::new(test_support::RecordingRunner::ok());
            let engine_runner: Arc<dyn CommandRunner> = runner.clone();
            let engine = create_backup_engine(config, engine_runner, EngineDeps::default())
                .expect("alternate factory");
            let _ = engine
                .list_backups(1, Some(BackupTarget::PostgresCore))
                .await;
            let calls = runner.calls();
            let first = calls.first().expect("one list command");
            let expected: Vec<String> = expected_args
                .iter()
                .map(|value| (*value).to_owned())
                .collect();
            assert_eq!(first.args, expected, "{mode}");
            assert!(first.command.contains(mode), "{}", first.command);
        }

        // An unknown mode cannot reach a Config built from the environment, but a caller that
        // constructs one by hand must get a configuration error rather than a silent Barman engine.
        let mut config = test_support::config(directory.path(), "pg-native", &[]);
        config.engine_mode = "auto".to_owned();
        let error = match create_backup_engine(
            Arc::new(config),
            Arc::new(test_support::RecordingRunner::ok()),
            EngineDeps::default(),
        ) {
            Ok(_) => panic!("an unknown mode must be refused"),
            Err(error) => error,
        };
        assert!(
            error.to_string().contains("BACKUP_ENGINE_MODE=auto"),
            "{error}"
        );
        assert!(
            error.to_string().contains("pg-native, wal-g and barman"),
            "{error}"
        );
    }

    #[test]
    fn require_program_names_the_key_and_mode_and_refuses_non_executables() {
        let directory = tempfile::tempdir().expect("tempdir");
        let script = crate::engine::test_support::stub_program(
            directory.path(),
            "tool",
            &directory.path().join("argv"),
            &directory.path().join("env"),
            "exit 0\n",
        );
        let script_value = script.to_string_lossy().into_owned();
        assert!(require_program(&script_value, "TOOL_BIN", "wal-g").is_ok());

        // A directory is not executable, even with the executable bit set.
        let directory_value = directory.path().to_string_lossy().into_owned();
        let error = require_program(&directory_value, "TOOL_BIN", "wal-g").expect_err("directory");
        assert!(error.to_string().contains("TOOL_BIN"), "{error}");
        assert!(error.to_string().contains("wal-g"), "{error}");
        assert!(error.to_string().contains("was not found"), "{error}");

        let missing = directory.path().join("missing");
        let missing_value = missing.to_string_lossy().into_owned();
        assert!(require_program(&missing_value, "WALG_BIN", "wal-g").is_err());
        assert!(require_program("", "WALG_BIN", "wal-g").is_err());
    }
}
