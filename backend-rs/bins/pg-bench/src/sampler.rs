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
            'wal_bytes', (SELECT wal_bytes FROM pg_stat_wal),\
            'wal_records', (SELECT wal_records FROM pg_stat_wal)\
        );";
        let script = SAMPLER_SCRIPT.replace("__DB__", db).replace("__SQL__", sql);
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
                if let Some(sample) = parse_sample(&line) {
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
UNITS=$(systemctl list-units --type=service --state=running --no-legend --plain 2>/dev/null \
  | awk '{print $1}' | grep -E '^(pg-|postgresql|redis|valkey|pgbouncer)' | tr '\n' ' ' || true)
declare -A CG
for u in $UNITS; do
  cg=$(systemctl show -p ControlGroup --value "$u" 2>/dev/null || true)
  if [ -n "$cg" ] && [ -f "/sys/fs/cgroup$cg/cpu.stat" ]; then
    CG[$u]=$cg
  fi
done
CLK_TCK=$(getconf CLK_TCK 2>/dev/null || echo 100)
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
  svc="{"
  if [ ${#CG[@]} -gt 0 ]; then
    for u in "${!CG[@]}"; do
      cg=${CG[$u]}
      cpu_usec=$(awk '/^usage_usec/ {print $2}' "/sys/fs/cgroup$cg/cpu.stat" 2>/dev/null || true)
      mem_bytes=$(cat "/sys/fs/cgroup$cg/memory.current" 2>/dev/null || true)
      svc="$svc\"$u\":{\"cpu_usec\":${cpu_usec:-0},\"mem_bytes\":${mem_bytes:-0}},"
    done
  else
    declare -A PROC_CPU=()
    declare -A PROC_MEM=()
    for pid_dir in /proc/[0-9]*; do
      pid=${pid_dir#/proc/}
      comm=$(cat "$pid_dir/comm" 2>/dev/null || true)
      case "$comm" in
        core-rs|pg-core-back) key="pg-core-back" ;;
        admin-edge|pg-admin-edge) key="pg-admin-edge" ;;
        merchant-edge|pg-merchant-edge) key="pg-merchant-edge" ;;
        checkout-edge|pg-checkout-edge) key="pg-checkout-edge" ;;
        fake-rails-rs) key="fake-rails-rs" ;;
        postgres) key="postgres" ;;
        redis-server|valkey-server) key="redis" ;;
        pgbouncer) key="pgbouncer" ;;
        *) continue ;;
      esac
      ticks=$(awk -F') ' 'NF>=2 {split($2, a, " "); print a[12] + a[13]}' "$pid_dir/stat" 2>/dev/null || echo 0)
      mem_b=$(awk '/^Pss:/ {print $2 * 1024; found=1; exit} /^Rss:/ && !found {rss=$2 * 1024} END {if (!found) print rss + 0}' "$pid_dir/smaps_rollup" 2>/dev/null || echo 0)
      cpu_us=$(( ${ticks:-0} * 1000000 / CLK_TCK ))
      PROC_CPU[$key]=$(( ${PROC_CPU[$key]:-0} + cpu_us ))
      PROC_MEM[$key]=$(( ${PROC_MEM[$key]:-0} + ${mem_b:-0} ))
    done
    for key in "${!PROC_CPU[@]}"; do
      svc="$svc\"$key\":{\"cpu_usec\":${PROC_CPU[$key]},\"mem_bytes\":${PROC_MEM[$key]}},"
    done
    unset PROC_CPU PROC_MEM
  fi
  svc="${svc%,}}"
  if [ "$svc" = "{" ]; then svc="{}"; fi
  if [ -n "${DATABASE_URL:-}" ]; then
    pg=$(psql "$DATABASE_URL" -At -c "__SQL__" 2>/dev/null | tr -d '\n' || true)
  elif sudo -n -u postgres true 2>/dev/null; then
    pg=$(sudo -u postgres psql -d __DB__ -At -c "__SQL__" 2>/dev/null | tr -d '\n' || true)
  else
    pg=$(psql -d __DB__ -At -c "__SQL__" 2>/dev/null | tr -d '\n' || true)
  fi
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
    "$ts" "$load" "$mem_avail" "$swap_free" "$cpu_total" "$c_idle" "$c_iowait" \
    "$mem_total" "$ncpu" "$net_rx" "$net_tx" "$svc" "$pg"
  sleep 1
done
"#;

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
