//! Pure host OS bootstrap, sysctl tuning, remote state ledger (`/var/lib/pgctl/deploy-state.json`),
//! fresh-storage emptiness probe, `--force-fresh` pre-wipe safety backup, and optional
//! dev/staging UAT Studio + Mail Sink planners (v3).

#![forbid(unsafe_code)]

use pg_deploy_config::{FakeRailsStoreMode, Host, PgctlConfig, Role};
use serde::{Deserialize, Serialize};

use crate::storage::render::shell_quote;

/// Canonical path to the remote per-host deployment ledger (mode `0600`, root-owned).
pub const REMOTE_STATE_PATH: &str = "/var/lib/pgctl/deploy-state.json";
/// Pre-wipe backup directory used by `--force-fresh` (never deleted automatically).
pub const PRE_WIPE_BACKUP_DIR: &str = "/var/lib/pgctl/pre-wipe-backups";

/// Per-host persistent deployment ledger stored at [`REMOTE_STATE_PATH`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteDeployState {
    pub schema: u32,
    pub deploy_name: String,
    pub last_plan_fingerprint: String,
    pub current_release: Option<String>,
    pub previous_release: Option<String>,
    pub bootstrapped_at_unix: u64,
    pub completed_stages: Vec<String>,
    pub in_progress_run_id: Option<String>,
}

/// Counts of non-empty data discovered on a host before a `--fresh` / `--force-fresh` run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreshEmptinessReport {
    pub host: String,
    pub pg_databases: Vec<String>,
    pub pg_row_estimate: u64,
    pub redis_keys: u64,
    pub vault_files: u64,
}

impl FreshEmptinessReport {
    #[must_use]
    pub fn has_existing_data(&self) -> bool {
        !self.pg_databases.is_empty() || self.redis_keys > 0 || self.vault_files > 0
    }

    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "{}: pg_dbs=[{}] (~{} rows), redis_keys={}, vault_files={}",
            self.host,
            self.pg_databases.join(","),
            self.pg_row_estimate,
            self.redis_keys,
            self.vault_files
        )
    }
}

/// Render `/etc/sysctl.d/90-pgctl.conf` tuned for network throughput and DB/cache stability.
#[must_use]
pub fn sysctl_conf(has_db_role: bool) -> String {
    let swappiness = if has_db_role { 1 } else { 10 };
    let mut text = format!(
        "# managed by pgctl, do not edit\n\
         net.core.somaxconn = 8192\n\
         net.ipv4.tcp_max_syn_backlog = 8192\n\
         net.ipv4.tcp_tw_reuse = 1\n\
         net.ipv4.tcp_keepalive_time = 60\n\
         net.ipv4.tcp_keepalive_intvl = 10\n\
         net.ipv4.tcp_keepalive_probes = 6\n\
         fs.file-max = 2097152\n\
         vm.swappiness = {swappiness}\n"
    );
    if has_db_role {
        text.push_str("vm.dirty_background_ratio = 5\nvm.dirty_ratio = 15\n");
    }
    text
}

/// Render idempotent shell snippet to install base OS packages for `host` according to `distro`.
#[must_use]
pub fn package_install_script(
    distro: &str,
    host: &Host,
    has_certbot: bool,
    has_uat: bool,
) -> String {
    let is_arch = matches!(
        distro.to_ascii_lowercase().as_str(),
        "arch" | "garuda" | "manjaro" | "endeavouros"
    );
    let has_edge = host
        .roles
        .iter()
        .any(|r| matches!(r, Role::Admin | Role::Merchant | Role::Checkout));

    let mut pkgs = vec![
        "curl".to_owned(),
        "tar".to_owned(),
        "zstd".to_owned(),
        "nftables".to_owned(),
        "ca-certificates".to_owned(),
    ];
    if has_edge {
        pkgs.push("nginx".to_owned());
        if has_certbot {
            pkgs.push("certbot".to_owned());
        }
    }
    if is_arch {
        pkgs.push("chrony".to_owned());
        // The pre-migration backup trigger parses the daemon JSON with python3.
        pkgs.push("python".to_owned());
        let joined = pkgs.join(" ");
        format!(
            "set -e\n\
             if command -v pacman >/dev/null 2>&1; then\n\
               missing=\"\"\n\
               for p in {joined}; do pacman -Qi \"$p\" >/dev/null 2>&1 || missing=\"$missing $p\"; done\n\
               if [ -n \"$missing\" ]; then pacman -Sy --noconfirm --needed $missing; fi\n\
             fi\n"
        )
    } else {
        pkgs.push("chrony".to_owned());
        // The pre-migration backup trigger parses the daemon JSON with python3.
        pkgs.push("python3".to_owned());
        if has_uat {
            pkgs.push("unzip".to_owned());
        }
        let joined = pkgs.join(" ");
        format!(
            "set -e\n\
             if command -v apt-get >/dev/null 2>&1; then\n\
               missing=\"\"\n\
               for p in {joined}; do dpkg -s \"$p\" >/dev/null 2>&1 || missing=\"$missing $p\"; done\n\
               if [ -n \"$missing\" ]; then DEBIAN_FRONTEND=noninteractive apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq $missing; fi\n\
             fi\n"
        )
    }
}

/// Ensure base `/opt/pg`, `/etc/pg`, and `/var/lib/pgctl` directories exist cleanly.
#[must_use]
pub fn ensure_host_directories_script(apply_sysctl: bool, sysctl_body: &str) -> String {
    let mut lines = vec![
        "set -e".to_owned(),
        format!(
            "install -d -m 0755 /opt/pg /opt/pg/releases /opt/pg/services /etc/pg /var/lib/pgctl {}",
            shell_quote(PRE_WIPE_BACKUP_DIR)
        ),
        "install -d -m 0710 /etc/pg/credentials".to_owned(),
    ];
    if apply_sysctl {
        lines.push(format!(
            "if [ -w /proc/sys/net/core/somaxconn ]; then\n\
             cat <<'PGCTL_SYSCTL' > /etc/sysctl.d/90-pgctl.conf\n{sysctl_body}PGCTL_SYSCTL\n\
             chmod 0644 /etc/sysctl.d/90-pgctl.conf\n\
             sysctl -p /etc/sysctl.d/90-pgctl.conf >/dev/null 2>&1 || true\n\
             fi"
        ));
    }
    lines.join("\n")
}

/// Shell command to read `/var/lib/pgctl/deploy-state.json` if it exists.
#[must_use]
pub fn read_remote_state_script() -> String {
    format!(
        "if [ -f {} ]; then cat {}; fi",
        shell_quote(REMOTE_STATE_PATH),
        shell_quote(REMOTE_STATE_PATH)
    )
}

/// Shell script to atomically write [`REMOTE_STATE_PATH`] with mode `0600`.
pub fn write_remote_state_script(state: &RemoteDeployState) -> Result<String, String> {
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| format!("serialize remote deploy state: {e}"))?;
    let path_q = shell_quote(REMOTE_STATE_PATH);
    let tmp_q = shell_quote(&format!("{REMOTE_STATE_PATH}.tmp"));
    Ok(format!(
        "set -e\n\
         install -d -m 0700 /var/lib/pgctl\n\
         cat <<'PGCTL_STATE' > {tmp_q}\n{json}\nPGCTL_STATE\n\
         chmod 0600 {tmp_q}\n\
         mv {tmp_q} {path_q}\n"
    ))
}

/// Data-bearing PostgreSQL databases a fresh deploy resets (Live, Sandbox, audit, log and the
/// dedicated Fake Rails PostgreSQL store). Stable order, deduplicated, empties omitted.
#[must_use]
pub fn pre_wipe_database_names(config: &PgctlConfig) -> Vec<String> {
    let mut names = vec![
        config.database.name.trim().to_owned(),
        config.sandbox.db_name.trim().to_owned(),
    ];
    if !config.audit_database.name.trim().is_empty() {
        names.push(config.audit_database.name.trim().to_owned());
    }
    if !config.log_database.name.trim().is_empty() {
        names.push(config.log_database.name.trim().to_owned());
    }
    if config.services.fake_rails.enabled
        && !config.services.fake_rails.database_name.trim().is_empty()
    {
        names.push(config.services.fake_rails.database_name.trim().to_owned());
    }
    let mut deduped: Vec<String> = Vec::new();
    for name in names {
        if !name.is_empty() && !deduped.iter().any(|existing| existing == &name) {
            deduped.push(name);
        }
    }
    deduped
}

/// Probe existing PG databases/rows, Redis keys, and Object Storage files without mutating anything.
#[must_use]
pub fn fresh_emptiness_probe_script(config: &PgctlConfig) -> String {
    let db_names = pre_wipe_database_names(config);
    let sql_list = db_names
        .iter()
        .map(|d| format!("'{}'", d.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(",");
    let redis_port = config.redis.port;
    let pg_port = config.database.port;
    let vault_dir = if config.object_storage.root.trim().is_empty() {
        "/var/lib/pg-object-storage"
    } else {
        config.object_storage.root.as_str()
    };

    format!(
        "set +e\n\
         if command -v psql >/dev/null 2>&1 && command -v pg_isready >/dev/null 2>&1 && su - postgres -c \"pg_isready -q -p {pg_port}\" 2>/dev/null; then\n\
           DBS=$(su - postgres -c \"psql -p {pg_port} -Atqc \\\"SELECT string_agg(datname, ',') FROM pg_database WHERE datname IN ({sql_list})\\\"\" 2>/dev/null || true)\n\
           ROWS=$(su - postgres -c \"psql -p {pg_port} -d {} -Atqc \\\"SELECT COALESCE(SUM(n_live_tup),0) FROM pg_stat_user_tables\\\"\" 2>/dev/null || echo 0)\n\
           printf 'PG_DBS=%s\\nPG_ROWS=%s\\n' \"$DBS\" \"$ROWS\"\n\
         else\n\
           printf 'PG_DBS=\\nPG_ROWS=0\\n'\n\
         fi\n\
         CLI=$(command -v redis-cli || command -v valkey-cli || true)\n\
         if [ -n \"$CLI\" ]; then\n\
           CA_ARG=\"\"\n\
           for c in /etc/pg-redis/tls/ca-chain.crt /etc/redis/tls/ca-chain.crt; do\n\
             if [ -f \"$c\" ]; then CA_ARG=\"--tls --cacert $c\"; break; fi\n\
           done\n\
           RKEYS=$($CLI $CA_ARG -p {redis_port} DBSIZE 2>/dev/null | grep -oE '[0-9]+' || $CLI -p {redis_port} DBSIZE 2>/dev/null | grep -oE '[0-9]+' || echo 0)\n\
           printf 'REDIS_KEYS=%s\\n' \"$RKEYS\"\n\
         else\n\
           printf 'REDIS_KEYS=0\\n'\n\
         fi\n\
         if [ -d {} ]; then\n\
           VCOUNT=$(find {} -type f 2>/dev/null | wc -l | tr -d ' ')\n\
           printf 'VAULT_FILES=%s\\n' \"${{VCOUNT:-0}}\"\n\
         else\n\
           printf 'VAULT_FILES=0\\n'\n\
         fi\n",
        shell_quote(&config.database.name),
        shell_quote(vault_dir),
        shell_quote(vault_dir),
    )
}

/// Parse output produced by [`fresh_emptiness_probe_script`].
#[must_use]
pub fn parse_fresh_emptiness_probe(host: &str, stdout: &str) -> FreshEmptinessReport {
    let mut report = FreshEmptinessReport {
        host: host.to_owned(),
        ..FreshEmptinessReport::default()
    };
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(dbs) = trimmed.strip_prefix("PG_DBS=") {
            report.pg_databases = dbs
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect();
        } else if let Some(rows) = trimmed.strip_prefix("PG_ROWS=") {
            report.pg_row_estimate = rows.trim().parse().unwrap_or(0);
        } else if let Some(keys) = trimmed.strip_prefix("REDIS_KEYS=") {
            report.redis_keys = keys.trim().parse().unwrap_or(0);
        } else if let Some(v) = trimmed.strip_prefix("VAULT_FILES=") {
            report.vault_files = v.trim().parse().unwrap_or(0);
        }
    }
    report
}

/// Safety pre-wipe backup + clean reset script for `--force-fresh` (never touches backup repos).
#[must_use]
pub fn pre_wipe_backup_and_reset_script(config: &PgctlConfig, host: &Host, epoch: u64) -> String {
    let dbs = pre_wipe_database_names(config);

    let mut script = format!(
        "set -e\ninstall -d -m 0700 {}\n\
         systemctl stop 'pg-core-*' 'pg-admin-*' 'pg-merchant-*' 'pg-checkout-*' 'pg-fake-rails-*' pg-backup-daemon pg-object-storage-daemon pg-uat-studio pg-mail-sink pgbouncer 2>/dev/null || true\n\
         for u in $(systemctl list-units --all --plain --no-legend 'pg-*@next.service' 2>/dev/null | awk '{{print $1}}'); do systemctl stop \"$u\" 2>/dev/null || true; done\n\
         systemctl reset-failed 'pg-*@next.service' 2>/dev/null || true\n",
        shell_quote(PRE_WIPE_BACKUP_DIR)
    );
    if host.has_role(Role::PgPrimary) || host.has_role(Role::AuditDb) || host.has_role(Role::LogDb)
    {
        let pg_port = config.database.port;
        let mut dump_script = String::new();
        let mut drop_sql = String::new();
        for db in &dbs {
            let ident = db.replace('"', "\"\"");
            let lit = db.replace('\'', "''");
            let dump_file = format!("{PRE_WIPE_BACKUP_DIR}/pre-wipe-{db}-{epoch}.dump");
            dump_script.push_str(&format!(
                "db_exists=$(su - postgres -c \"psql -p {pg_port} -tAc \\\"SELECT count(*) FROM pg_database WHERE datname = '{lit}'\\\"\" 2>/dev/null) || {{\n\
                   echo 'pre-wipe safety check failed: cannot inspect {db}; refusing to wipe' >&2; exit 1\n\
                 }}\n\
                 if [ \"${{db_exists:-0}}\" != '0' ]; then\n\
                   if ! su - postgres -c \"pg_dump -Fc -p {pg_port} -d '{lit}'\" > {dump_q} 2>/dev/null; then\n\
                     echo 'pre-wipe safety backup failed for {db}; refusing to drop databases' >&2; exit 1\n\
                   fi\n\
                   chmod 0600 {dump_q} 2>/dev/null || true\n\
                   echo \"pre-wipe safety backup: {dump_file}\"\n\
                 fi\n",
                dump_q = shell_quote(&dump_file),
            ));
            drop_sql.push_str(&format!(
                "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{lit}' AND pid <> pg_backend_pid();\n\
                 DROP DATABASE IF EXISTS \"{ident}\" WITH (FORCE);\n"
            ));
        }
        script.push_str(&format!(
            "if command -v pg_isready >/dev/null 2>&1; then\n\
               if su - postgres -c \"pg_isready -q -p {pg_port}\" 2>/dev/null; then\n\
                 if ! command -v pg_dump >/dev/null 2>&1; then\n\
                   echo 'pre-wipe safety backup refused: pg_dump is not installed' >&2; exit 1\n\
                 fi\n\
                 {dump_script}\
                 su - postgres -c \"psql -v ON_ERROR_STOP=1 -p {pg_port}\" <<'PGCTL_WIPE_SQL'\n\
{drop_sql}PGCTL_WIPE_SQL\n\
               elif find /var/lib/postgresql/18 -name PG_VERSION -print -quit 2>/dev/null | grep -q .; then\n\
                 echo 'pre-wipe safety check failed: a PostgreSQL data directory exists but the server is not reachable; refusing to wipe' >&2\n\
                 exit 1\n\
               fi\n\
             fi\n",
        ));
        if pg_port == 5432 {
            script.push_str(
                "if command -v pg_dropcluster >/dev/null 2>&1 && pg_lsclusters -h 2>/dev/null | awk '$1==\"18\" && $2==\"primary\"{found=1} END{exit !found}'; then\n\
                   pg_dropcluster --stop 18 primary 2>/dev/null || true\n\
                 fi\n",
            );
        }
    }
    if host.has_role(Role::Redis) {
        let port = config.redis.port;
        script.push_str(&format!(
            "CLI=$(command -v redis-cli || command -v valkey-cli || true)\n\
             if [ -n \"$CLI\" ]; then\n\
               CA_ARG=\"\"\n\
               for c in /etc/pg-redis/tls/ca-chain.crt /etc/redis/tls/ca-chain.crt; do\n\
                 if [ -f \"$c\" ]; then CA_ARG=\"--tls --cacert $c\"; break; fi\n\
               done\n\
               $CLI $CA_ARG -p {port} FLUSHALL >/dev/null 2>&1 || $CLI -p {port} FLUSHALL >/dev/null 2>&1 || true\n\
             fi\n\
             systemctl stop redis-server redis valkey 2>/dev/null || true\n\
             rm -f /var/lib/pg-redis/*.rdb /var/lib/pg-redis/*.aof /var/lib/redis/*.rdb /var/lib/redis/*.aof 2>/dev/null || true\n"
        ));
    }
    if host.has_role(Role::ObjectStorage) {
        let vault_dir = if config.object_storage.root.trim().is_empty() {
            "/var/lib/pg-object-storage"
        } else {
            config.object_storage.root.as_str()
        };
        let vault_archive = format!("{PRE_WIPE_BACKUP_DIR}/pre-wipe-vault-{epoch}.tgz");
        script.push_str(&format!(
            "if [ -d {vault} ]; then\n\
               tar -C {vault} -czf {archive} . 2>/dev/null || {{ echo 'pre-wipe vault snapshot failed; refusing to clear the vault' >&2; exit 1; }}\n\
             fi\n\
             rm -rf {vault}/* 2>/dev/null || true\n",
            vault = shell_quote(vault_dir),
            archive = shell_quote(&vault_archive),
        ));
    }
    if host.has_role(Role::FakeRails)
        && config.services.fake_rails.store_mode == FakeRailsStoreMode::Sqlite
    {
        // Explicit, non-deployed SQLite mode only (the primary Fake Rails store is the dedicated
        // PostgreSQL database above, dumped/dropped with the other databases). Scope the cleanup
        // to the embedded SQLite artifacts under the service directory.
        let fr_archive = format!("{PRE_WIPE_BACKUP_DIR}/pre-wipe-fake-rails-sqlite-{epoch}.tgz");
        script.push_str(&format!(
            "if [ -d /var/lib/pg-fake-rails ]; then\n\
               tar -C /var/lib/pg-fake-rails -czf {archive} . 2>/dev/null || {{ echo 'pre-wipe legacy Fake Rails SQLite snapshot failed; refusing to clear the emulator state' >&2; exit 1; }}\n\
             fi\n\
             rm -rf /var/lib/pg-fake-rails 2>/dev/null || true\n",
            archive = shell_quote(&fr_archive),
        ));
    }
    // `fresh` resets data, not the installed OS/package/TLS configuration. Keep the converged
    // package/config/TLS markers and re-run only the steps whose effect lived in the dropped
    // databases or whose unit was stopped by the wipe. Service-start markers are invalidated so
    // PgBouncer/Redis/object storage/backup definitely come back after the reset.
    script.push_str(
        "markers=/var/lib/pgctl/state/provision\n\
         rm -f $markers/postgres/*/roles-databases.check $markers/postgres/*/verify-*.check $markers/postgres/*/apply-cluster.check 2>/dev/null || true\n\
         rm -f $markers/pgbouncer/*/apply-pgbouncer.check $markers/pgbouncer/*/verify-*.check 2>/dev/null || true\n\
         rm -f $markers/redis/*/apply-redis.check $markers/redis/*/verify-ping.check 2>/dev/null || true\n\
         rm -f $markers/object-storage/*/apply-daemon.check $markers/object-storage/*/verify-*.check 2>/dev/null || true\n\
         rm -f $markers/backup-daemon/*/service.check $markers/backup-daemon/*/verify-*.check 2>/dev/null || true\n\
         rm -rf $markers/audit-log 2>/dev/null || true\n",
    );
    script
}

/// Optional systemd unit for non-production UAT Studio (`[uat_studio]`).
#[must_use]
pub fn uat_studio_unit(config: &PgctlConfig) -> Option<String> {
    if !config.uat_studio.enabled
        || config.deployment.environment == pg_deploy_config::Environment::Production
    {
        return None;
    }
    Some(format!(
        "# managed by pgctl\n\
         [Unit]\n\
         Description=Payment Gateway UAT Studio (non-production)\n\
         After=network-online.target\n\
         Wants=network-online.target\n\n\
         [Service]\n\
         Type=simple\n\
         User=pguat\n\
         Group=pguat\n\
         WorkingDirectory=/opt/pg/current/uat-studio\n\
         Environment=PORT={}\n\
         Environment=NODE_ENV={}\n\
         ExecStart=/usr/bin/env bun run server/index.ts\n\
         Restart=on-failure\n\
         RestartSec=3\n\
         NoNewPrivileges=true\n\
         PrivateTmp=true\n\
         ProtectSystem=strict\n\
         ProtectHome=true\n\n\
         [Install]\n\
         WantedBy=multi-user.target\n",
        config.uat_studio.port,
        config.deployment.environment.as_str(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pg_deploy_config::{Environment, Host, Role};

    #[test]
    fn sysctl_conf_differentiates_db_and_app_hosts() {
        let db = sysctl_conf(true);
        assert!(db.contains("vm.swappiness = 1"));
        assert!(db.contains("vm.dirty_ratio = 15"));
        assert!(db.contains("net.core.somaxconn = 8192"));

        let app = sysctl_conf(false);
        assert!(app.contains("vm.swappiness = 10"));
        assert!(!app.contains("vm.dirty_ratio"));
    }

    #[test]
    fn fresh_emptiness_probe_parses_and_never_deletes_backup_repo() {
        let mut cfg = PgctlConfig::new(Environment::Staging);
        cfg.hosts.push(Host {
            name: "app-1".to_owned(),
            address: "10.0.0.10".to_owned(),
            private_ip: "10.0.0.10".to_owned(),
            roles: vec![Role::PgPrimary, Role::Redis, Role::ObjectStorage],
            ..Host::default()
        });
        let report = parse_fresh_emptiness_probe(
            "app-1",
            "PG_DBS=payment_gateway_prod,pg_audit_db\nPG_ROWS=420\nREDIS_KEYS=19\nVAULT_FILES=4\n",
        );
        assert!(report.has_existing_data());
        assert_eq!(report.pg_databases.len(), 2);
        assert_eq!(report.pg_row_estimate, 420);
        assert_eq!(report.redis_keys, 19);
        assert_eq!(report.vault_files, 4);

        let probe = fresh_emptiness_probe_script(&cfg);
        assert!(probe.contains("pg_isready -q -p 5432"));
        assert!(!probe.contains("systemctl is-active --quiet postgresql"));

        let reset = pre_wipe_backup_and_reset_script(&cfg, &cfg.hosts[0], 1700000000);
        assert!(reset.contains("pg_dump -Fc -p 5432"));
        assert!(reset.contains("refusing to drop databases"));
        assert!(reset.contains("pg_isready -q -p 5432"));
        assert!(reset.contains("datname = 'payment_gateway_prod'"));
        assert!(reset.contains("pre-wipe-payment_gateway_prod-1700000000.dump"));
        assert!(reset.contains("pre-wipe-pg_audit_db-1700000000.dump"));
        assert!(reset.contains("pre-wipe-pg_logs_db-1700000000.dump"));
        assert!(
            reset.contains("pre-wipe-payment_gateway_fake_rails-1700000000.dump"),
            "the dedicated Fake Rails PostgreSQL store must be dumped before a force-fresh wipe: {reset}"
        );
        assert!(
            reset.contains("datname = 'payment_gateway_fake_rails'"),
            "the dedicated Fake Rails PostgreSQL store must be in the pre-wipe check/drop SQL: {reset}"
        );
        assert!(
            reset.contains("DROP DATABASE IF EXISTS \"payment_gateway_fake_rails\" WITH (FORCE);")
        );
        assert!(reset.contains("pre-wipe-vault-1700000000.tgz"));
        assert!(!reset.contains("'''"));
        assert!(reset.contains("WITH (FORCE);"));
        assert!(reset.contains("systemctl stop 'pg-core-*'"));
        assert!(!reset.contains("/var/lib/pg-backup"));
        assert!(reset.contains("roles-databases.check"));
        assert!(reset.contains("apply-pgbouncer.check"));
        assert!(reset.contains("apply-redis.check"));
        assert!(reset.contains("apply-daemon.check"));
        assert!(reset.contains("backup-daemon/*/service.check"));
        assert!(reset.contains("object-storage/*/apply-daemon.check"));
        assert!(!reset.contains("node-*/"));
        assert!(reset.contains("rm -rf $markers/audit-log"));
        assert!(!reset.contains("rm -rf /var/lib/pgctl/state/provision"));
    }

    #[test]
    fn pre_wipe_includes_the_dedicated_fake_rails_database_and_is_idempotent() {
        let mut cfg = PgctlConfig::new(Environment::Staging);
        cfg.hosts.push(Host {
            name: "app-1".to_owned(),
            address: "10.0.0.10".to_owned(),
            private_ip: "10.0.0.10".to_owned(),
            roles: vec![Role::PgPrimary, Role::AuditDb, Role::LogDb, Role::FakeRails],
            ..Host::default()
        });
        cfg.services.fake_rails.enabled = true;
        cfg.services.fake_rails.store_mode = FakeRailsStoreMode::Postgres;
        cfg.services.fake_rails.database_name = "payment_gateway_fake_rails".to_owned();
        let names = pre_wipe_database_names(&cfg);
        assert!(
            names
                .iter()
                .any(|name| name == "payment_gateway_fake_rails"),
            "{names:?}"
        );
        let first = pre_wipe_backup_and_reset_script(&cfg, &cfg.hosts[0], 1_700_000_000);
        let second = pre_wipe_backup_and_reset_script(&cfg, &cfg.hosts[0], 1_700_000_000);
        assert_eq!(
            first, second,
            "pre-wipe script rendering must be deterministic/idempotent"
        );
        assert_eq!(
            first
                .matches("DROP DATABASE IF EXISTS \"payment_gateway_fake_rails\"")
                .count(),
            1
        );
        let probe = fresh_emptiness_probe_script(&cfg);
        assert!(probe.contains("'payment_gateway_fake_rails'"), "{probe}");

        // SQLite mode keeps only scoped legacy cleanup and does not claim SQLite is the primary store.
        cfg.services.fake_rails.store_mode = FakeRailsStoreMode::Sqlite;
        let sqlite = pre_wipe_backup_and_reset_script(&cfg, &cfg.hosts[0], 1_700_000_000);
        assert!(sqlite.contains("pre-wipe-fake-rails-sqlite-1700000000.tgz"));
        assert!(!sqlite.contains("primary store is SQLite"));
    }

    #[test]
    fn uat_studio_unit_refused_in_production() {
        let mut cfg = PgctlConfig::new(Environment::Production);
        cfg.uat_studio.enabled = true;
        assert!(uat_studio_unit(&cfg).is_none());

        cfg.deployment.environment = Environment::Staging;
        let unit = uat_studio_unit(&cfg).expect("unit");
        assert!(unit.contains("User=pguat"));
    }

    #[test]
    fn base_packages_include_python_for_the_pre_migration_trigger() {
        let host = Host {
            name: "core-1".to_owned(),
            address: "10.0.0.10".to_owned(),
            private_ip: "10.0.0.10".to_owned(),
            roles: vec![Role::Core],
            ..Host::default()
        };
        assert!(package_install_script("ubuntu", &host, false, false).contains("python3"));
        assert!(package_install_script("arch", &host, false, false).contains("python"));
    }
}
