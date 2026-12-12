//! One-hertz server-side sampler over the existing SSH transport.
//!
//! The host has no Prometheus listener enabled, so this reads `/proc`, cgroup v2, `psql` and
//! `pg_stat_*` directly. It is intentionally read-only and cheap enough to run beside the load.
//! CPU counters are cumulative; the report turns consecutive samples into busy/iowait percentages
//! and per-service CPU shares.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::task::JoinHandle;

use crate::ssh::SshTarget;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ServiceSample {
    pub cpu_usec: u64,
    pub mem_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Sample {
    pub ts: i64,
    pub load_1m: f64,
    pub mem_available_kb: u64,
    pub swap_free_kb: u64,
    #[serde(default)]
    pub cpu_total: u64,
    #[serde(default)]
    pub cpu_idle: u64,
    #[serde(default)]
    pub cpu_iowait: u64,
    #[serde(default)]
    pub mem_total_kb: u64,
    #[serde(default)]
    pub cpu_count: u32,
    #[serde(default)]
    pub net_rx_bytes: u64,
    #[serde(default)]
    pub net_tx_bytes: u64,
    #[serde(default)]
    pub services: BTreeMap<String, ServiceSample>,
    pub db: Option<Value>,
}

impl Sample {
    /// Busy and iowait percentages between two cumulative `/proc/stat` readings.
    #[must_use]
    pub fn cpu_delta(&self, next: &Sample) -> Option<(f64, f64)> {
        let total = next.cpu_total.checked_sub(self.cpu_total)?;
        if total == 0 {
            return None;
        }
        let idle = next.cpu_idle.saturating_sub(self.cpu_idle);
        let iowait = next.cpu_iowait.saturating_sub(self.cpu_iowait);
        let busy = total.saturating_sub(idle).saturating_sub(iowait);
        Some((
            busy as f64 * 100.0 / total as f64,
            iowait as f64 * 100.0 / total as f64,
        ))
    }

    #[must_use]
    pub fn db_u64(&self, key: &str) -> u64 {
        self.db
            .as_ref()
            .and_then(|db| db.get(key))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    }

    #[must_use]
    pub fn mem_used_pct(&self) -> f64 {
        if self.mem_total_kb == 0 || self.mem_available_kb > self.mem_total_kb {
            return 0.0;
        }
        (self.mem_total_kb - self.mem_available_kb) as f64 * 100.0 / self.mem_total_kb as f64
    }
}

pub struct Sampler {
    child: Child,
    task: JoinHandle<Vec<Sample>>,
}

impl Sampler {
    pub async fn start(target: &SshTarget, db: &str) -> Result<Self> {
        if !target.is_available() {
            bail!("SSH key {} is missing", target.key.display());
        }
        if !is_safe_identifier(db) {
            bail!("unsafe database name in sampler: {db}");
        }
        let sql = "SELECT json_build_object(\
            'backends', (SELECT count(*) FROM pg_stat_activity WHERE datname = current_database()),\
            'active_backends', (SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND state = 'active'),\
            'idle_in_transaction', (SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND state = 'idle in transaction'),\
            'locks_waiting', (SELECT count(*) FROM pg_locks WHERE NOT granted),\
            'max_connections', (SELECT setting::int FROM pg_settings WHERE name = 'max_connections'),\
            'xact_commit', (SELECT xact_commit FROM pg_stat_database WHERE datname = current_database()),\
            'xact_rollback', (SELECT xact_rollback FROM pg_stat_database WHERE datname = current_database()),\
            'blks_read', (SELECT blks_read FROM pg_stat_database WHERE datname = current_database()),\
            'blks_hit', (SELECT blks_hit FROM pg_stat_database WHERE datname = current_database()),\
            'temp_bytes', (SELECT temp_bytes FROM pg_stat_database WHERE datname = current_database()),\
            'deadlocks', (SELECT deadlocks FROM pg_stat_database WHERE datname = current_database()),\
            'tup_inserted', (SELECT tup_inserted FROM pg_stat_database WHERE datname = current_database()),\
            'db_size_bytes', pg_database_size(current_database()),\
            'observed_at_ms', (extract(epoch FROM statement_timestamp()) * 1000)::bigint,\
            'wal_bytes', wal.wal_bytes,\
            'wal_records', wal.wal_records,\
            'wal_fpi', wal.wal_fpi,\
            'wal_buffers_full', wal.wal_buffers_full,\
            'wal_stats_reset', wal.stats_reset,\
            'checkpoints_timed', checkpointer.num_timed,\
            'checkpoints_requested', checkpointer.num_requested,\
            'checkpointer_stats_reset', checkpointer.stats_reset,\
            'database_stats_reset', (SELECT stats_reset FROM pg_stat_database \
                WHERE datname = current_database()),\
            'slru', (SELECT json_object_agg(name, json_build_object(\
                'blks_hit', blks_hit, 'blks_read', blks_read, \
                'flushes', flushes, 'stats_reset', stats_reset)) FROM pg_stat_slru),\
            'table_updates', (SELECT json_object_agg(relname, json_build_object(\
                'relid', relid::bigint, 'updates', n_tup_upd, 'hot_updates', n_tup_hot_upd)) \
                FROM pg_stat_user_tables WHERE schemaname = 'public')\
        ) FROM pg_stat_wal AS wal CROSS JOIN pg_stat_checkpointer AS checkpointer;";
        let local_url = target
            .local
            .then_some(target.database_url.as_deref())
            .flatten();
        let database_url = local_url.map(str::to_owned);
        let mut database = if let Some(url) = database_url.as_deref() {
            match tokio::time::timeout(
                Duration::from_secs(5),
                <sqlx::PgConnection as sqlx::Connection>::connect(url),
            )
            .await
            {
                Ok(Ok(mut connection)) => {
                    let identity = tokio::time::timeout(
                        Duration::from_secs(5),
                        sqlx::query_scalar::<_, String>("SELECT current_database()::text")
                            .fetch_one(&mut connection),
                    )
                    .await
                    .ok()
                    .and_then(Result::ok);
                    if identity.as_deref() == Some(db) {
                        Some(connection)
                    } else {
                        eprintln!(
                            "sampler: configured database identity mismatch; PostgreSQL counters use the shell sampler"
                        );
                        None
                    }
                }
                Ok(Err(error)) => {
                    eprintln!(
                        "sampler: cannot connect to the sample database ({error}); PostgreSQL counters use the shell sampler"
                    );
                    None
                }
                Err(_) => {
                    eprintln!(
                        "sampler: timed out connecting to the sample database; PostgreSQL counters use the shell sampler"
                    );
                    None
                }
            }
        } else {
            None
        };
        let query_in_shell = if database.is_some() {
            "pg=''"
        } else {
            SHELL_DATABASE_SAMPLE
        };
        let script = SAMPLER_SCRIPT
            .replace("__DATABASE_SAMPLE__", query_in_shell)
            .replace("__DB__", db)
            .replace("__SQL__", sql);
        let mut child = if target.local {
            let mut command = Command::new("bash");
            command
                .arg("-s")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            let mut child = command.spawn().context("cannot start the local sampler")?;
            {
                let stdin = child.stdin.as_mut().context("sampler stdin")?;
                stdin.write_all(script.as_bytes()).await?;
                stdin.shutdown().await.ok();
            }
            child
        } else {
            let mut command = Command::new("ssh");
            command
                .arg("-i")
                .arg(&target.key)
                .arg("-p")
                .arg(target.port.to_string())
                .arg("-o")
                .arg("BatchMode=yes")
                .arg("-o")
                .arg("StrictHostKeyChecking=accept-new")
                .arg("-o")
                .arg("ConnectTimeout=10")
                .arg("-o")
                .arg("LogLevel=ERROR")
                .arg(format!("{}@{}", target.user, target.host))
                .arg("sudo -S -p '' bash -s")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            let mut child = command.spawn().context("cannot start the SSH sampler")?;
            {
                let stdin = child.stdin.as_mut().context("sampler stdin")?;
                let password = target
                    .sudo_password
                    .as_deref()
                    .context("the sampler needs DEPLOY_SUDO_PASSWORD")?;
                stdin.write_all(password.as_bytes()).await?;
                stdin.write_all(b"\n").await?;
                stdin.write_all(script.as_bytes()).await?;
                stdin.shutdown().await.ok();
            }
            child
        };
        let stdout = child.stdout.take().context("sampler stdout")?;
        let stderr = child.stderr.take();
        if let Some(stderr) = stderr {
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(_)) = lines.next_line().await {}
            });
        }
        let task = tokio::spawn(async move {
            let mut samples = Vec::new();
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(mut sample) = parse_sample(&line) {
                    if let Some(connection) = database.as_mut() {
                        let outcome = tokio::time::timeout(
                            Duration::from_secs(1),
                            sqlx::query_scalar::<_, sqlx::types::Json<Value>>(sql)
                                .fetch_one(connection),
                        )
                        .await;
                        sample.db = outcome.ok().and_then(Result::ok).map(|value| value.0);
                        if sample.db.is_none() {
                            if let Some(url) = database_url.as_deref() {
                                database = tokio::time::timeout(
                                    Duration::from_secs(5),
                                    <sqlx::PgConnection as sqlx::Connection>::connect(url),
                                )
                                .await
                                .ok()
                                .and_then(Result::ok);
                            }
                        }
                    }
                    samples.push(sample);
                }
            }
            samples
        });
        Ok(Self { child, task })
    }

    pub async fn stop(mut self) -> Vec<Sample> {
        let _ = self.child.kill().await;
        let _ = self.child.wait().await;
        tokio::time::timeout(Duration::from_secs(5), self.task)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    }
}

const SAMPLER_SCRIPT: &str = r#"set -e
CLK_TCK=$(getconf CLK_TCK)
PAGE_SIZE=$(getconf PAGESIZE)
declare -A previous_ticks=() total_ticks=()

service_name() {
  case "$1" in
    core-rs|pg-core-back|pg-core-sandbox) key="pg-core-back" ;;
    admin-edge|pg-admin-edge|pg-admin-back) key="pg-admin-edge" ;;
    merchant-edge|pg-merchant-edge|pg-merchant-bac|pg-merchant-back) key="pg-merchant-edge" ;;
    checkout-edge|pg-checkout-edg|pg-checkout-edge|pg-checkout-bac|pg-checkout-back) key="pg-checkout-edge" ;;
    fake-rails-rs|pg-fake-rails-b|pg-fake-rails-back) key="fake-rails-rs" ;;
    postgres|postmaster) key="postgres" ;;
    redis-server|valkey-server) key="redis" ;;
    pgbouncer) key="pgbouncer" ;;
    backup-daemon-r|backup-daemon-rs) key="pg-backup-daemon" ;;
    object-storage-|object-storage-daemon-rs) key="pg-object-storage" ;;
    *) return 1 ;;
  esac
}

sample_services() {
  local proc_dir=$1 pid_dir stat_line fields comm key argv ticks rss identity prior
  local -a stat_fields
  local -A current_ticks=() memory=()
  for pid_dir in "$proc_dir"/[0-9]*; do
    IFS= read -r stat_line 2>/dev/null < "$pid_dir/stat" || continue
    fields=${stat_line##*) }
    comm=${stat_line%" $fields"}
    comm=${comm#*(}
    comm=${comm%)}
    if ! service_name "$comm"; then
      IFS= read -r -d '' argv 2>/dev/null < "$pid_dir/cmdline" || continue
      service_name "${argv##*/}" || continue
    fi
    # Fields below start at stat field 3 (state); identity includes starttime
    # so a recycled PID cannot contribute another process's CPU time.
    read -r -a stat_fields <<< "$fields"
    [ "${#stat_fields[@]}" -ge 22 ] || continue
    identity="${pid_dir##*/}:${stat_fields[19]}:$key"
    ticks=$((stat_fields[11] + stat_fields[12]))
    rss=${stat_fields[21]}
    prior=${previous_ticks[$identity]:-$ticks}
    current_ticks[$identity]=$ticks
    total_ticks[$key]=$(( ${total_ticks[$key]:-0} + (ticks >= prior ? ticks - prior : 0) ))
    memory[$key]=$(( ${memory[$key]:-0} + (rss > 0 ? rss : 0) * PAGE_SIZE ))
  done
  previous_ticks=()
  for identity in "${!current_ticks[@]}"; do
    previous_ticks[$identity]=${current_ticks[$identity]}
  done
  svc="{"
  for key in "${!total_ticks[@]}"; do
    svc="$svc\"$key\":{\"cpu_usec\":$((total_ticks[$key] * 1000000 / CLK_TCK)),\"mem_bytes\":${memory[$key]:-0}},"
  done
  svc="${svc%,}}"
  if [ "$svc" = "{" ]; then svc="{}"; fi
}

while true; do
  ts=$(date +%s)
  read -r _ c_user c_nice c_system c_idle c_iowait c_irq c_softirq c_steal _ < /proc/stat
  cpu_total=$((c_user + c_nice + c_system + c_idle + c_iowait + c_irq + c_softirq + c_steal))
  load=$(cut -d' ' -f1 /proc/loadavg)
  mem_total=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)
  mem_avail=$(awk '/^MemAvailable:/ {print $2}' /proc/meminfo)
  swap_free=$(awk '/^SwapFree:/ {print $2}' /proc/meminfo)
  ncpu=$(nproc)
  read -r net_rx net_tx < <(awk 'NR > 2 {gsub(":", "", $1); if ($1 != "lo") {rx += $2; tx += $10}} END {print rx + 0, tx + 0}' /proc/net/dev)
  sample_services /proc
  __DATABASE_SAMPLE__
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
    "$ts" "$load" "$mem_avail" "$swap_free" "$cpu_total" "$c_idle" "$c_iowait" \
    "$mem_total" "$ncpu" "$net_rx" "$net_tx" "$svc" "$pg"
  sleep 1
done
"#;

const SHELL_DATABASE_SAMPLE: &str = r#"if [ -n "${DATABASE_URL:-}" ]; then
    pg=$(psql "$DATABASE_URL" -Xw -At -c "__SQL__" 2>/dev/null | tr -d '\n' || true)
  elif sudo -n -u postgres true 2>/dev/null; then
    pg=$(sudo -u postgres psql -Xw -d __DB__ -At -c "__SQL__" 2>/dev/null | tr -d '\n' || true)
  else
    pg=$(psql -Xw -d __DB__ -At -c "__SQL__" 2>/dev/null | tr -d '\n' || true)
  fi"#;

fn parse_sample(line: &str) -> Option<Sample> {
    let mut parts = line.splitn(13, '\t');
    let ts = parts.next()?.trim().parse().ok()?;
    let load_1m = parts.next()?.trim().parse().ok()?;
    let mem_available_kb = parts.next()?.trim().parse().ok()?;
    let swap_free_kb = parts.next()?.trim().parse().ok()?;
    let cpu_total = parts.next()?.trim().parse().ok()?;
    let cpu_idle = parts.next()?.trim().parse().ok()?;
    let cpu_iowait = parts.next()?.trim().parse().ok()?;
    let mem_total_kb = parts.next()?.trim().parse().ok()?;
    let cpu_count = parts.next()?.trim().parse().ok()?;
    let net_rx_bytes = parts.next()?.trim().parse().ok()?;
    let net_tx_bytes = parts.next()?.trim().parse().ok()?;
    let services = parts
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| serde_json::from_str(value).ok())
        .unwrap_or_default();
    let db = parts
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| serde_json::from_str(value).ok());
    Some(Sample {
        ts,
        load_1m,
        mem_available_kb,
        swap_free_kb,
        cpu_total,
        cpu_idle,
        cpu_iowait,
        mem_total_kb,
        cpu_count,
        net_rx_bytes,
        net_tx_bytes,
        services,
        db,
    })
}

fn is_safe_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 63
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sampler_line_parses_the_cpu_and_service_fields() {
        let sample = parse_sample(
            "1\t0.25\t123\t456\t1000\t700\t50\t2048\t2\t10\t20\t\
             {\"pg-core-back\":{\"cpu_usec\":5,\"mem_bytes\":6}}\t{\"backends\":2}",
        )
        .expect("sample");
        assert_eq!(sample.load_1m, 0.25);
        assert_eq!(sample.cpu_count, 2);
        assert_eq!(sample.cpu_total, 1000);
        assert_eq!(sample.services["pg-core-back"].cpu_usec, 5);
        assert_eq!(
            sample.db.as_ref().and_then(|value| value.get("backends")),
            Some(&serde_json::json!(2))
        );
        assert!(parse_sample("bad").is_none());
    }

    #[test]
    fn a_sampler_line_without_database_json_still_parses() {
        let sample =
            parse_sample("1\t0.25\t123\t456\t1000\t700\t50\t2048\t2\t10\t20\t{}").expect("sample");
        assert!(sample.db.is_none());
        assert!(sample.services.is_empty());
    }

    #[test]
    fn proc_attribution_handles_truncation_fallback_and_pid_reuse() {
        let setup = SAMPLER_SCRIPT.split_once("\nwhile true; do").unwrap().0;
        let output = std::process::Command::new("bash")
            .arg("-c")
            .arg(format!(
                r#"{setup}
proc_dir=$(mktemp -d)
trap 'rm -rf -- "$proc_dir"' EXIT
mkdir "$proc_dir"/{{1,2,3}}
CLK_TCK=100
PAGE_SIZE=4096
process() {{
  printf '%s (%s) S 0 0 0 0 0 0 0 0 0 0 %s 0 0 0 0 0 0 0 %s 0 2\n' \
    "$1" "$2" "$3" "$4" > "$proc_dir/$1/stat"
}}
process 1 pg-checkout-bac 20 1
process 2 'custom ) name' 30 2
printf '/opt/bin/fake-rails-rs\0other_arg\0' > "$proc_dir/2/cmdline"
process 3 postgres 40 3
sample_services "$proc_dir"
process 1 pg-checkout-bac 25 1
process 2 'custom ) name' 32 2
process 3 postgres 500 4
sample_services "$proc_dir"
printf '%s\n' "$svc"
"#
            ))
            .output()
            .expect("bash sampler fixture");
        assert!(output.status.success(), "{:?}", output);
        let sample: BTreeMap<String, ServiceSample> =
            serde_json::from_slice(&output.stdout).expect("service samples");
        assert_eq!(sample["pg-checkout-edge"].cpu_usec, 50_000);
        assert_eq!(sample["fake-rails-rs"].cpu_usec, 20_000);
        assert_eq!(sample["fake-rails-rs"].mem_bytes, 8192);
        assert_eq!(sample["postgres"].cpu_usec, 0);
    }

    #[test]
    fn cpu_delta_reports_busy_and_iowait_percentages() {
        let before = Sample {
            cpu_total: 1_000,
            cpu_idle: 800,
            cpu_iowait: 100,
            ..Sample::default()
        };
        let after = Sample {
            cpu_total: 1_200,
            cpu_idle: 850,
            cpu_iowait: 130,
            ..Sample::default()
        };
        let (busy, iowait) = before.cpu_delta(&after).expect("delta");
        assert!((busy - 60.0).abs() < 0.001);
        assert!((iowait - 15.0).abs() < 0.001);
    }
}
