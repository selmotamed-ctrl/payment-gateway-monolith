//! Pure hardware, OS, kernel, and runtime-service telemetry probe generator & parser (Phase V3-1).
//!
//! `pg-deploy-plan` never performs I/O; it generates the single lightweight shell probe script
//! executed by `pgctl` over SSH/local transport and parses the structured output into
//! [`HostTelemetry`] for preflight checks, auto mode detection, and hardware resource sizing.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

use crate::storage::IoMethod;

/// Underlying block storage medium backing PostgreSQL data directories.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiskType {
    Nvme,
    Ssd,
    Hdd,
    #[default]
    Unknown,
}

/// Control group hierarchy available on the host.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CgroupVersion {
    V2,
    V1,
    None,
    #[default]
    Unknown,
}

/// Runtime state of a system package / systemd unit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServiceRuntimeState {
    Active,
    Inactive,
    Failed,
    #[default]
    NotInstalled,
}

/// A listening TCP socket owned by a process outside pgctl's managed service list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnmanagedConflict {
    pub port: u16,
    pub process: String,
    pub pid: Option<u32>,
}

/// Probed capabilities and runtime state for a single fleet host.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostTelemetry {
    pub host: String,
    pub distro: String,
    pub distro_version: String,
    pub arch: String,
    pub cpu_cores: u16,
    pub ram_total_mb: u64,
    pub ram_available_mb: u64,
    pub swap_mb: u64,
    pub kernel_release: String,
    pub kernel_major: u32,
    pub kernel_minor: u32,
    pub liburing_present: bool,
    pub disk_free_mb: u64,
    pub disk_type: DiskType,
    pub cgroup_version: CgroupVersion,
    pub systemd_running: bool,
    pub pg18_installed: bool,
    pub pg_service_state: ServiceRuntimeState,
    pub pg_data_exists: bool,
    pub redis_installed: bool,
    pub redis_service_state: ServiceRuntimeState,
    pub nginx_installed: bool,
    pub certbot_installed: bool,
    pub nft_installed: bool,
    pub clamd_installed: bool,
    pub pgctl_current_release: Option<String>,
    pub clock_unix: Option<i64>,
    pub unmanaged_conflicts: Vec<UnmanagedConflict>,
}

impl HostTelemetry {
    /// Resolve PostgreSQL 18 `io_method` (`io_uring` when kernel >= 5.6, liburing present, and not HDD).
    #[must_use]
    pub fn resolved_pg_io_method(&self, requested: IoMethod) -> IoMethod {
        match requested {
            IoMethod::Auto => {
                let kernel_ok =
                    self.kernel_major > 5 || (self.kernel_major == 5 && self.kernel_minor >= 6);
                let disk_ok = !matches!(self.disk_type, DiskType::Hdd);
                if kernel_ok && self.liburing_present && disk_ok {
                    IoMethod::IoUring
                } else {
                    IoMethod::Worker
                }
            }
            explicit => explicit,
        }
    }

    /// Total host RAM rounded down in GiB (minimum 1 GiB when total >= 512 MiB).
    #[must_use]
    pub fn ram_gb(&self) -> u32 {
        u32::try_from((self.ram_total_mb / 1024).max(1)).unwrap_or(1)
    }

    /// True when PostgreSQL data or service already exists (indicates `update` rather than `fresh`).
    #[must_use]
    pub fn has_existing_pg_state(&self) -> bool {
        self.pg_data_exists
            || matches!(
                self.pg_service_state,
                ServiceRuntimeState::Active
                    | ServiceRuntimeState::Inactive
                    | ServiceRuntimeState::Failed
            )
    }
}

/// Generate a single shell script probing hardware, OS, storage, and port state.
#[must_use]
pub fn probe_script(expected_ports: &[u16], pg_data_dir: &str) -> String {
    let ports_csv = expected_ports
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    let safe_data_dir = pg_data_dir.replace('\'', "'\"'\"'");
    format!(
        r#"set +e
echo "ARCH=$(uname -m 2>/dev/null || echo unknown)"
echo "KERNEL=$(uname -r 2>/dev/null || echo 0.0.0)"
echo "CPU_CORES=$(nproc 2>/dev/null || echo 1)"
if [ -r /etc/os-release ]; then
  . /etc/os-release
  echo "DISTRO=${{ID:-unknown}}"
  echo "DISTRO_VERSION=${{VERSION_ID:-0}}"
else
  echo "DISTRO=unknown"
  echo "DISTRO_VERSION=0"
fi
MEM_TOTAL_KB=$(awk '/^MemTotal:/ {{print $2}}' /proc/meminfo 2>/dev/null || echo 0)
MEM_AVAIL_KB=$(awk '/^MemAvailable:/ {{print $2}}' /proc/meminfo 2>/dev/null || echo 0)
SWAP_TOTAL_KB=$(awk '/^SwapTotal:/ {{print $2}}' /proc/meminfo 2>/dev/null || echo 0)
echo "RAM_TOTAL_MB=$(( ${{MEM_TOTAL_KB:-0}} / 1024 ))"
echo "RAM_AVAIL_MB=$(( ${{MEM_AVAIL_KB:-0}} / 1024 ))"
echo "SWAP_MB=$(( ${{SWAP_TOTAL_KB:-0}} / 1024 ))"
DF_PATH="{safe_data_dir}"
while [ ! -d "$DF_PATH" ] && [ "$DF_PATH" != "/" ]; do DF_PATH=$(dirname "$DF_PATH"); done
DISK_FREE_MB=$(df -Pm "$DF_PATH" 2>/dev/null | awk 'NR==2 {{print $4}}')
echo "DISK_FREE_MB=${{DISK_FREE_MB:-0}}"
DISK_TYPE=unknown
BLK_SRC=$(df -P "$DF_PATH" 2>/dev/null | awk 'NR==2 {{print $1}}')
BLK_BASE=$(basename "$BLK_SRC" 2>/dev/null | sed 's/[0-9p]*$//' | sed 's/^mapper\///')
if echo "$BLK_SRC" | grep -q nvme; then
  DISK_TYPE=nvme
elif [ -n "$BLK_BASE" ] && [ -r "/sys/block/$BLK_BASE/queue/rotational" ]; then
  ROT=$(cat "/sys/block/$BLK_BASE/queue/rotational" 2>/dev/null)
  if [ "$ROT" = "0" ]; then DISK_TYPE=ssd; elif [ "$ROT" = "1" ]; then DISK_TYPE=hdd; fi
fi
echo "DISK_TYPE=$DISK_TYPE"
if [ -e /sys/fs/cgroup/cgroup.controllers ]; then
  echo "CGROUP=v2"
elif [ -d /sys/fs/cgroup/memory ]; then
  echo "CGROUP=v1"
else
  echo "CGROUP=none"
fi
systemctl is-system-running >/dev/null 2>&1; SC=$?
if [ $SC -eq 0 ] || [ $SC -eq 1 ]; then echo "SYSTEMD=1"; else echo "SYSTEMD=0"; fi
if ldconfig -p 2>/dev/null | grep -q liburing; then echo "LIBURING=1"; else echo "LIBURING=0"; fi
if command -v psql >/dev/null 2>&1 && psql --version 2>/dev/null | grep -q " 18"; then echo "PG18=1"; else echo "PG18=0"; fi
PG_STATE=not-installed
if command -v pg_lsclusters >/dev/null 2>&1 && pg_lsclusters -h 2>/dev/null | grep -q .; then
  PG_STATE=$(systemctl list-units 'postgresql@*.service' --no-legend --plain 2>/dev/null | awk '$3=="active"{{found=1}} END{{print found?"active":"inactive"}}')
elif systemctl list-unit-files postgresql.service 2>/dev/null | grep -q postgresql.service; then
  PG_STATE=$(systemctl is-active postgresql 2>/dev/null || echo inactive)
fi
echo "PG_STATE=$PG_STATE"
if [ -d "{safe_data_dir}/PG_VERSION" ] || [ -f "{safe_data_dir}/PG_VERSION" ] || [ -d /var/lib/postgresql/18/main ]; then echo "PG_DATA=1"; else echo "PG_DATA=0"; fi
if command -v redis-server >/dev/null 2>&1 || command -v valkey-server >/dev/null 2>&1; then echo "REDIS_BIN=1"; else echo "REDIS_BIN=0"; fi
REDIS_STATE=not-installed
for u in redis-server redis valkey; do
  if systemctl list-unit-files "$u.service" 2>/dev/null | grep -q "$u.service"; then
    REDIS_STATE=$(systemctl is-active "$u" 2>/dev/null || echo inactive)
    break
  fi
done
echo "REDIS_STATE=$REDIS_STATE"
command -v nginx >/dev/null 2>&1 && echo "NGINX=1" || echo "NGINX=0"
command -v certbot >/dev/null 2>&1 && echo "CERTBOT=1" || echo "CERTBOT=0"
command -v nft >/dev/null 2>&1 && echo "NFT=1" || echo "NFT=0"
command -v clamd >/dev/null 2>&1 && echo "CLAMD=1" || echo "CLAMD=0"
REL=""
if [ -L /opt/pg/services/pg-core-back/current ]; then
  REL=$(basename "$(readlink -f /opt/pg/services/pg-core-back/current)" 2>/dev/null)
fi
echo "CURRENT_RELEASE=$REL"
echo "CLOCK_UNIX=$(date -u +%s 2>/dev/null || echo 0)"
if command -v ss >/dev/null 2>&1; then
  for p in {ports_csv}; do
    ss -ltnp "sport = :$p" 2>/dev/null | awk -v port="$p" 'NR>1 {{print "LISTEN=" port ":" $0}}'
  done
fi
"#
    )
}

fn parse_unit_state(raw: &str) -> ServiceRuntimeState {
    match raw.trim().to_ascii_lowercase().as_str() {
        "active" | "reloading" => ServiceRuntimeState::Active,
        "failed" => ServiceRuntimeState::Failed,
        "inactive" | "deactivating" => ServiceRuntimeState::Inactive,
        _ => ServiceRuntimeState::NotInstalled,
    }
}

fn parse_kernel_pair(release: &str) -> (u32, u32) {
    let mut parts = release.split(['.', '-', '+']);
    let major = parts
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let minor = parts
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    (major, minor)
}

/// Parse stdout returned by [`probe_script`] into structured [`HostTelemetry`].
#[must_use]
pub fn parse_telemetry(host: &str, stdout: &str) -> HostTelemetry {
    let mut t = HostTelemetry {
        host: host.to_owned(),
        cpu_cores: 1,
        ..HostTelemetry::default()
    };
    let mut seen_ports = std::collections::BTreeSet::new();

    for line in stdout.lines() {
        let Some((k, v)) = line.trim().split_once('=') else {
            continue;
        };
        let val = v.trim();
        match k {
            "ARCH" => t.arch = val.to_owned(),
            "KERNEL" => {
                t.kernel_release = val.to_owned();
                let (maj, min) = parse_kernel_pair(val);
                t.kernel_major = maj;
                t.kernel_minor = min;
            }
            "CPU_CORES" => t.cpu_cores = val.parse::<u16>().unwrap_or(1).max(1),
            "DISTRO" => t.distro = val.to_owned(),
            "DISTRO_VERSION" => t.distro_version = val.to_owned(),
            "RAM_TOTAL_MB" => t.ram_total_mb = val.parse().unwrap_or(0),
            "RAM_AVAIL_MB" => t.ram_available_mb = val.parse().unwrap_or(0),
            "SWAP_MB" => t.swap_mb = val.parse().unwrap_or(0),
            "DISK_FREE_MB" => t.disk_free_mb = val.parse().unwrap_or(0),
            "DISK_TYPE" => {
                t.disk_type = match val {
                    "nvme" => DiskType::Nvme,
                    "ssd" => DiskType::Ssd,
                    "hdd" => DiskType::Hdd,
                    _ => DiskType::Unknown,
                };
            }
            "CGROUP" => {
                t.cgroup_version = match val {
                    "v2" => CgroupVersion::V2,
                    "v1" => CgroupVersion::V1,
                    "none" => CgroupVersion::None,
                    _ => CgroupVersion::Unknown,
                };
            }
            "SYSTEMD" => t.systemd_running = val == "1",
            "LIBURING" => t.liburing_present = val == "1",
            "PG18" => t.pg18_installed = val == "1",
            "PG_STATE" => t.pg_service_state = parse_unit_state(val),
            "PG_DATA" => t.pg_data_exists = val == "1",
            "REDIS_BIN" => t.redis_installed = val == "1",
            "REDIS_STATE" => t.redis_service_state = parse_unit_state(val),
            "NGINX" => t.nginx_installed = val == "1",
            "CERTBOT" => t.certbot_installed = val == "1",
            "NFT" => t.nft_installed = val == "1",
            "CLAMD" => t.clamd_installed = val == "1",
            "CURRENT_RELEASE" => {
                if !val.is_empty() {
                    t.pgctl_current_release = Some(val.to_owned());
                }
            }
            "CLOCK_UNIX" => {
                t.clock_unix = val.parse::<i64>().ok().filter(|&x| x > 0);
            }
            "LISTEN" => {
                if let Some((port_str, raw_line)) = val.split_once(':') {
                    if let Ok(port) = port_str.parse::<u16>() {
                        if seen_ports.insert(port) {
                            let proc_name = extract_ss_process(raw_line);
                            let pid = extract_ss_pid(raw_line);
                            if !is_pgctl_managed_process(&proc_name) {
                                t.unmanaged_conflicts.push(UnmanagedConflict {
                                    port,
                                    process: proc_name,
                                    pid,
                                });
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    t
}

fn extract_ss_process(raw: &str) -> String {
    if let Some(start) = raw.find("users:((\"") {
        let rest = &raw[start + 9..];
        if let Some(end) = rest.find('"') {
            return rest[..end].to_owned();
        }
    }
    "unknown".to_owned()
}

fn extract_ss_pid(raw: &str) -> Option<u32> {
    let idx = raw.find("pid=")?;
    let rest = &raw[idx + 4..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

fn is_pgctl_managed_process(process: &str) -> bool {
    matches!(
        process,
        "core-rs"
            | "admin-edge"
            | "merchant-edge"
            | "checkout-edge"
            | "fake-rails-rs"
            | "backup-daemon-r"
            | "backup-daemon-rs"
            | "object-storage-"
            | "object-storage-daemon-rs"
            | "postgres"
            | "patroni"
            | "etcd"
            | "pgbouncer"
            | "redis-server"
            | "valkey-server"
            | "nginx"
            | "minio"
            | "clamd"
            | "prometheus"
            | "alertmanager"
            | "grafana-server"
            | "node_exporter"
            | "postgres_export"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_realistic_debian_telemetry_and_resolves_io_method() {
        let sample = "\
ARCH=x86_64
KERNEL=6.8.0-45-generic
CPU_CORES=8
DISTRO=debian
DISTRO_VERSION=12
RAM_TOTAL_MB=16384
RAM_AVAIL_MB=12000
SWAP_MB=2048
DISK_FREE_MB=85000
DISK_TYPE=nvme
CGROUP=v2
SYSTEMD=1
LIBURING=1
PG18=1
PG_STATE=active
PG_DATA=1
REDIS_BIN=1
REDIS_STATE=active
NGINX=1
CERTBOT=1
NFT=1
CLAMD=0
CURRENT_RELEASE=0.1.0-abc1234
CLOCK_UNIX=1735689600
LISTEN=4000:LISTEN 0 511 127.0.0.1:4000 0.0.0.0:* users:((\"node\",pid=9123,fd=19))
LISTEN=5432:LISTEN 0 128 127.0.0.1:5432 0.0.0.0:* users:((\"postgres\",pid=1042,fd=7))
";
        let tel = parse_telemetry("node-1", sample);
        assert_eq!(tel.cpu_cores, 8);
        assert_eq!(tel.ram_gb(), 16);
        assert_eq!(tel.disk_type, DiskType::Nvme);
        assert_eq!(tel.cgroup_version, CgroupVersion::V2);
        assert!(tel.systemd_running);
        assert!(tel.pg18_installed);
        assert!(tel.has_existing_pg_state());
        assert_eq!(tel.pgctl_current_release.as_deref(), Some("0.1.0-abc1234"));
        assert_eq!(tel.resolved_pg_io_method(IoMethod::Auto), IoMethod::IoUring);
        assert_eq!(tel.unmanaged_conflicts.len(), 1);
        assert_eq!(tel.unmanaged_conflicts[0].port, 4000);
        assert_eq!(tel.unmanaged_conflicts[0].process, "node");
        assert_eq!(tel.unmanaged_conflicts[0].pid, Some(9123));
    }

    #[test]
    fn hdd_or_old_kernel_falls_back_to_worker_io_method() {
        let mut tel = HostTelemetry {
            kernel_major: 6,
            kernel_minor: 1,
            liburing_present: true,
            disk_type: DiskType::Hdd,
            ..HostTelemetry::default()
        };
        assert_eq!(tel.resolved_pg_io_method(IoMethod::Auto), IoMethod::Worker);
        tel.disk_type = DiskType::Ssd;
        tel.kernel_major = 5;
        tel.kernel_minor = 4;
        assert_eq!(tel.resolved_pg_io_method(IoMethod::Auto), IoMethod::Worker);
    }
}
