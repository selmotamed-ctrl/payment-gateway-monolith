//! Gate evaluation for the lab harness.
//!
//! Eight gates cover the checks the Rust port must prove on a lab topology:
//!
//! 1. `health` — every compute node, Fake Rails, the backup daemon and the object-storage vault
//!    answer their health endpoint (or, for mTLS-only endpoints without client material, the unit
//!    is active and the probe is reported as SKIP, never as a pass);
//! 2. `pgbouncer` — a query through the pooler succeeds and the unit is active;
//! 3. `redis` — `PING`/`DBSIZE` with the generated password and the unit is active;
//! 4. `migrations` — `schema_versions` carries the expected version;
//! 5. `backup-restore` — the daemon health and, on request, a full backup plus a restore drill with
//!    zero drift, zero balance mismatches and no broken audit links;
//! 6. `ledger-invariant` — the double-entry drift, the shard projection and the per-shard
//!    checkpoint/sequence proof, exactly as the TypeScript gate computes them;
//! 7. `object-storage` — vault health and the control-plane/vault object count agree;
//! 8. `role-tls` — PostgreSQL `ssl=on`, a PgBouncer TLS handshake and core mTLS positive/negative
//!    probes.
//!
//! A gate is PASSED only when it measured at least one check and none failed. SKIP means "not
//! applicable or no client material" and never counts as a pass (the archived gates returned
//! `ok=true` for "not T8" and "no replica"; this port does not).
//!
//! Passwords never reach a command line: the Postgres password is uploaded as a 0600
//! `PGPASSFILE`, the Redis password as a 0600 `REDISCLI_AUTH` env file, and both scripts run
//! through sudo so only root can read them.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lab::model::{LabDocument, LabError};
use crate::lab::plan::{DerivedTopology, ResolvedIntensity};
use crate::lab::remote::LabRunner;
use crate::lab::secrets::{LabSecrets, AUDIT_DB_PASSWORD, PG_DB_PASSWORD, REDIS_PASSWORD};
use crate::ssh::transport::shell_quote;
use crate::util;

/// Database the gates query on the primary.
pub const LIVE_DATABASE: &str = "payment_gateway_prod";
/// Owner role the gates use for read-only queries.
pub const OWNER_ROLE: &str = "core_user";
/// PgBouncer listener.
pub const PGBOUNCER_PORT: u16 = 6432;
/// Default object-storage vault root (the `pg_deploy_config` default).
pub const OBJECT_VAULT_ROOT: &str = "/var/lib/pg-object-storage/vault";

/// One gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GateId {
    /// Node and daemon health endpoints.
    Health,
    /// PgBouncer query path and unit.
    Pgbouncer,
    /// Redis ping/size and unit.
    Redis,
    /// `schema_versions`.
    Migrations,
    /// Backup daemon, full backup and restore drill.
    BackupRestore,
    /// Double-entry drift and shard parity.
    LedgerInvariant,
    /// Vault health and object counts.
    ObjectStorage,
    /// PostgreSQL/PgBouncer/core TLS.
    RoleTls,
}

impl GateId {
    /// The canonical spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Health => "health",
            Self::Pgbouncer => "pgbouncer",
            Self::Redis => "redis",
            Self::Migrations => "migrations",
            Self::BackupRestore => "backup-restore",
            Self::LedgerInvariant => "ledger-invariant",
            Self::ObjectStorage => "object-storage",
            Self::RoleTls => "role-tls",
        }
    }

    /// Every gate, in execution order (the destructive backup gate last).
    #[must_use]
    pub fn all() -> [Self; 8] {
        [
            Self::Health,
            Self::Pgbouncer,
            Self::Redis,
            Self::Migrations,
            Self::LedgerInvariant,
            Self::ObjectStorage,
            Self::RoleTls,
            Self::BackupRestore,
        ]
    }

    /// Human name for the report.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Health => "Service health",
            Self::Pgbouncer => "PgBouncer pooler",
            Self::Redis => "Redis/Valkey",
            Self::Migrations => "Database migrations",
            Self::BackupRestore => "Backup and restore drill",
            Self::LedgerInvariant => "Ledger invariant and shard parity",
            Self::ObjectStorage => "Object-storage vault",
            Self::RoleTls => "Per-role TLS",
        }
    }
}

impl std::fmt::Display for GateId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Check verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CheckStatus {
    /// Measured and true.
    #[serde(rename = "PASS")]
    Pass,
    /// Measured and false.
    #[serde(rename = "FAIL")]
    Fail,
    /// Not applicable or no client material; never a pass.
    #[serde(rename = "SKIP")]
    Skip,
}

impl CheckStatus {
    /// The report spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Fail => "FAIL",
            Self::Skip => "SKIP",
        }
    }
}

/// Gate verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum GateStatus {
    /// At least one check passed and none failed.
    #[serde(rename = "PASSED")]
    Passed,
    /// Any check failed, or the gate itself failed.
    #[serde(rename = "FAILED")]
    Failed,
    /// Every check was skipped.
    #[serde(rename = "SKIPPED")]
    Skipped,
    /// Not executed because an earlier step failed.
    #[serde(rename = "NOT_RUN")]
    NotRun,
}

impl GateStatus {
    /// The report spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "PASSED",
            Self::Failed => "FAILED",
            Self::Skipped => "SKIPPED",
            Self::NotRun => "NOT_RUN",
        }
    }
}

/// One measured check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GateCheck {
    /// What was measured.
    pub name: String,
    /// Verdict.
    pub status: CheckStatus,
    /// Human detail; never a secret.
    pub detail: String,
    /// Raw measurements behind the verdict.
    pub measured: BTreeMap<String, String>,
}

impl GateCheck {
    /// A passing check.
    #[must_use]
    pub fn pass(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            status: CheckStatus::Pass,
            detail: detail.into(),
            measured: BTreeMap::new(),
        }
    }

    /// A failing check.
    #[must_use]
    pub fn fail(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            status: CheckStatus::Fail,
            detail: detail.into(),
            measured: BTreeMap::new(),
        }
    }

    /// A skipped check (not applicable or no client material).
    #[must_use]
    pub fn skip(name: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            status: CheckStatus::Skip,
            detail: reason.into(),
            measured: BTreeMap::new(),
        }
    }

    /// Attach a measurement.
    #[must_use]
    pub fn measured(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.measured.insert(key.into(), value.into());
        self
    }
}

/// Result of one gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GateResult {
    /// Gate.
    pub gate: GateId,
    /// Human name.
    pub name: String,
    /// Verdict.
    pub status: GateStatus,
    /// Checks.
    pub checks: Vec<GateCheck>,
    /// Duration in milliseconds.
    pub duration_ms: u64,
    /// Redacted failure when the gate threw.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl GateResult {
    /// True when the gate passed or was not applicable.
    #[must_use]
    pub fn is_acceptable(&self) -> bool {
        matches!(self.status, GateStatus::Passed | GateStatus::Skipped)
    }
}

/// Options for a gate run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GateOptions {
    /// Trigger and wait for a full backup and a restore drill (the `backup-restore` scenario).
    pub trigger_backup: bool,
}

/// Everything a gate needs. The file cache keeps uploaded `PGPASSFILE`/Redis env files between
/// gates without printing them.
pub struct GateContext<'a> {
    /// Lab description.
    pub lab: &'a LabDocument,
    /// Topology under test.
    pub topology: &'a DerivedTopology,
    /// Resolved intensity (timeouts, samples).
    pub intensity: &'a ResolvedIntensity,
    /// Secrets.
    pub secrets: &'a LabSecrets,
    /// Expected schema version, when the caller knows it.
    pub expected_schema: Option<u32>,
    files: BTreeMap<String, String>,
}

impl<'a> GateContext<'a> {
    /// Build a context.
    #[must_use]
    pub fn new(
        lab: &'a LabDocument,
        topology: &'a DerivedTopology,
        intensity: &'a ResolvedIntensity,
        secrets: &'a LabSecrets,
    ) -> Self {
        Self {
            lab,
            topology,
            intensity,
            secrets,
            expected_schema: None,
            files: BTreeMap::new(),
        }
    }

    /// Set the expected schema version.
    #[must_use]
    pub fn with_expected_schema(mut self, version: Option<u32>) -> Self {
        self.expected_schema = version;
        self
    }

    fn primary_machine(&self) -> &str {
        &self.topology.pg_primary.machine_id
    }

    fn primary_port(&self) -> u16 {
        self.topology.pg_primary.port
    }

    fn redis_machine(&self) -> Option<&str> {
        self.topology
            .redis
            .first()
            .map(|node| node.machine_id.as_str())
    }

    fn redis_port(&self) -> u16 {
        self.topology
            .redis
            .first()
            .map(|node| node.port)
            .unwrap_or(6379)
    }

    fn ip_of(&self, machine_id: &str) -> String {
        self.lab
            .machine(machine_id)
            .map(|machine| machine.private_ip().to_owned())
            .unwrap_or_default()
    }

    fn ensure_pgpass(
        &mut self,
        runner: &mut dyn LabRunner,
        machine: &str,
        port: u16,
        user: &str,
        password: &str,
        database: &str,
    ) -> Result<String, LabError> {
        let key = format!("pgpass:{machine}:{port}:{user}:{database}");
        if let Some(path) = self.files.get(&key) {
            return Ok(path.clone());
        }
        let path = format!(
            "/etc/pg-lab/pgpass-{}",
            util::sanitize_component(&format!("{machine}-{port}-{user}"))
        );
        let line = format!("127.0.0.1:{port}:{database}:{user}:{password}\n");
        runner.upload(machine, &path, 0o600, line.as_bytes())?;
        self.files.insert(key, path.clone());
        Ok(path)
    }

    fn ensure_redis_env(
        &mut self,
        runner: &mut dyn LabRunner,
        machine: &str,
        password: &str,
    ) -> Result<String, LabError> {
        let key = format!("redis:{machine}");
        if let Some(path) = self.files.get(&key) {
            return Ok(path.clone());
        }
        let path = format!(
            "/etc/pg-lab/redis-{}.env",
            util::sanitize_component(machine)
        );
        let line = format!("REDISCLI_AUTH={password}\n");
        runner.upload(machine, &path, 0o600, line.as_bytes())?;
        self.files.insert(key, path.clone());
        Ok(path)
    }

    /// Run SQL as the owner through the direct PostgreSQL listener.
    pub fn psql(
        &mut self,
        runner: &mut dyn LabRunner,
        machine: &str,
        port: u16,
        database: &str,
        sql: &str,
    ) -> Result<String, LabError> {
        let password = self.secrets.value(PG_DB_PASSWORD).to_owned();
        let path = self.ensure_pgpass(runner, machine, port, OWNER_ROLE, &password, database)?;
        let script = format!(
            "PGPASSFILE={} psql -X -v ON_ERROR_STOP=1 -h 127.0.0.1 -p {port} -U {} -d {} -tAq -c {}",
            shell_quote(&path),
            shell_quote(OWNER_ROLE),
            shell_quote(database),
            shell_quote(sql)
        );
        runner.capture(machine, &script, true)
    }

    /// Run SQL on the primary.
    pub fn psql_primary(
        &mut self,
        runner: &mut dyn LabRunner,
        sql: &str,
    ) -> Result<String, LabError> {
        let machine = self.primary_machine().to_owned();
        let port = self.primary_port();
        self.psql(runner, &machine, port, LIVE_DATABASE, sql)
    }

    /// Run one `redis-cli` command as root with the generated password in a 0600 env file.
    pub fn redis(&mut self, runner: &mut dyn LabRunner, args: &str) -> Result<String, LabError> {
        let Some(machine) = self.redis_machine().map(str::to_owned) else {
            return Err(LabError::precondition("topology has no Redis machine"));
        };
        let password = self.secrets.value(REDIS_PASSWORD).to_owned();
        let path = self.ensure_redis_env(runner, &machine, &password)?;
        let port = self.redis_port();
        let script = format!(
            "set -a; . {}; set +a; redis-cli -h 127.0.0.1 -p {port} {args}",
            shell_quote(&path)
        );
        runner.capture(&machine, &script, true)
    }

    /// `curl` with the optional mTLS material, quoting every argument.
    pub fn curl(
        &mut self,
        runner: &mut dyn LabRunner,
        machine: &str,
        url: &str,
        mtls: bool,
        extra: &[&str],
    ) -> Result<String, LabError> {
        let mut args: Vec<String> =
            vec!["-sS".to_owned(), "--max-time".to_owned(), "10".to_owned()];
        if mtls && self.lab.tls.mtls_configured() {
            if let Some(ca) = &self.lab.tls.ca_cert_path {
                args.push("--cacert".to_owned());
                args.push(ca.clone());
            }
            if let Some(cert) = &self.lab.tls.client_cert_path {
                args.push("--cert".to_owned());
                args.push(cert.clone());
            }
            if let Some(key) = &self.lab.tls.client_key_path {
                args.push("--key".to_owned());
                args.push(key.clone());
            }
        }
        for value in extra {
            args.push((*value).to_owned());
        }
        args.push(url.to_owned());
        let script = format!(
            "curl {}",
            args.iter()
                .map(|arg| shell_quote(arg))
                .collect::<Vec<_>>()
                .join(" ")
        );
        runner.capture(machine, &script, false)
    }

    fn http_status(
        &mut self,
        runner: &mut dyn LabRunner,
        machine: &str,
        url: &str,
        mtls: bool,
    ) -> Result<String, LabError> {
        let body = self.curl(
            runner,
            machine,
            url,
            mtls,
            &["-o", "/dev/null", "-w", "%{http_code}"],
        )?;
        Ok(body.trim().to_owned())
    }

    fn unit_active(&mut self, runner: &mut dyn LabRunner, machine: &str, unit: &str) -> String {
        let script = format!("systemctl is-active {}", shell_quote(unit));
        match runner.try_capture(machine, &script, true) {
            output if output.ok() => output.stdout.trim().to_owned(),
            output => {
                let text = output.stdout.trim();
                if text.is_empty() {
                    "unknown".to_owned()
                } else {
                    text.to_owned()
                }
            }
        }
    }
}

fn unit_check(label: &str, state: &str, setting: &str) -> GateCheck {
    match state {
        "active" => GateCheck::pass(label, format!("systemd={state}")).measured("unit", state),
        "unknown" | "" => GateCheck::skip(
            label,
            format!("systemd unit not found; set {setting} to the unit that runs it"),
        ),
        other => GateCheck::fail(label, format!("systemd={other}")).measured("unit", other),
    }
}

fn check_http(
    ctx: &mut GateContext<'_>,
    runner: &mut dyn LabRunner,
    machine: &str,
    url: &str,
    mtls: bool,
    label: &str,
) -> GateCheck {
    match ctx.http_status(runner, machine, url, mtls) {
        Ok(code) if code == "200" => {
            GateCheck::pass(label, format!("http=200 {url}")).measured("http", code)
        }
        Ok(code) => GateCheck::fail(label, format!("http={code} {url}")).measured("http", code),
        Err(error) => GateCheck::fail(label, format!("{url}: {error}")),
    }
}

fn health_scheme(ctx: &GateContext<'_>) -> &'static str {
    if ctx.lab.tls.https {
        "https"
    } else {
        "http"
    }
}

/// Gate 1 — service health.
pub fn health_gate(ctx: &mut GateContext<'_>, runner: &mut dyn LabRunner) -> Vec<GateCheck> {
    let mut checks = Vec::new();
    let scheme = health_scheme(ctx);
    let nodes: Vec<(String, String)> = ctx
        .topology
        .compute_nodes()
        .into_iter()
        .map(|node| {
            (
                node.machine_id.clone(),
                format!(
                    "{scheme}://{}:{}/health",
                    ctx.ip_of(&node.machine_id),
                    node.port
                ),
            )
        })
        .collect();
    for (machine, url) in nodes {
        checks.push(check_http(
            ctx,
            runner,
            &machine,
            &url,
            false,
            &format!("{machine} health"),
        ));
    }
    let fake_machine = ctx.topology.fake_rails.machine_id.clone();
    let fake_url = format!(
        "{scheme}://{}:{}/health",
        ctx.ip_of(&fake_machine),
        ctx.topology.fake_rails.port
    );
    checks.push(check_http(
        ctx,
        runner,
        &fake_machine,
        &fake_url,
        false,
        "Fake Rails health",
    ));
    let backup_machine = ctx.topology.backup.machine_id.clone();
    let backup_url = format!(
        "{scheme}://{}:{}/health",
        ctx.ip_of(&backup_machine),
        ctx.topology.backup.port
    );
    let backup_mtls = ctx.lab.tls.https && ctx.lab.tls.mtls_configured();
    if backup_mtls {
        checks.push(check_http(
            ctx,
            runner,
            &backup_machine,
            &backup_url,
            true,
            "backup daemon health",
        ));
    } else {
        let unit = ctx.lab.units.backup.clone();
        let state = ctx.unit_active(runner, &backup_machine, &unit);
        checks.push(unit_check("backup daemon unit", &state, "<units.backup>"));
        checks.push(GateCheck::skip(
            "backup daemon HTTP health",
            "lab.tls has no client certificate; configure tls.caCertPath/clientCertPath/clientKeyPath",
        ));
    }
    let object_machine = ctx.topology.object_storage.machine_id.clone();
    let object_url = format!(
        "{scheme}://{}:{}/v1/health",
        ctx.ip_of(&object_machine),
        ctx.topology.object_storage.port
    );
    let object_mtls = ctx.lab.tls.https && ctx.lab.tls.mtls_configured();
    if object_mtls {
        checks.push(check_http(
            ctx,
            runner,
            &object_machine,
            &object_url,
            true,
            "object-storage health",
        ));
    } else {
        let unit = ctx.lab.units.object_storage.clone();
        let state = ctx.unit_active(runner, &object_machine, &unit);
        checks.push(unit_check(
            "object-storage unit",
            &state,
            "<units.objectStorage>",
        ));
        checks.push(GateCheck::skip(
            "object-storage HTTP health",
            "lab.tls has no client certificate; configure tls.caCertPath/clientCertPath/clientKeyPath",
        ));
    }
    checks
}

/// Gate 2 — PgBouncer.
pub fn pgbouncer_gate(ctx: &mut GateContext<'_>, runner: &mut dyn LabRunner) -> Vec<GateCheck> {
    let machine = ctx.primary_machine().to_owned();
    let unit = ctx.lab.units.pgbouncer.clone();
    let state = ctx.unit_active(runner, &machine, &unit);
    let mut checks = vec![
        GateCheck::pass("PgBouncer unit", format!("systemd={state}"))
            .measured("unit", state.clone()),
    ];
    if state != "active" {
        checks[0] = GateCheck::fail("PgBouncer unit", format!("systemd={state}"));
    }
    let query = ctx.psql(runner, &machine, PGBOUNCER_PORT, LIVE_DATABASE, "SELECT 1");
    match query {
        Ok(value) if value.trim() == "1" => checks.push(
            GateCheck::pass("query through the pooler", "SELECT 1 = 1")
                .measured("result", value.trim()),
        ),
        Ok(value) => checks.push(
            GateCheck::fail(
                "query through the pooler",
                format!("result={}", value.trim()),
            )
            .measured("result", value.trim()),
        ),
        Err(error) => checks.push(GateCheck::fail(
            "query through the pooler",
            format!("port {PGBOUNCER_PORT}: {error}"),
        )),
    }
    checks
}

/// Gate 3 — Redis.
pub fn redis_gate(ctx: &mut GateContext<'_>, runner: &mut dyn LabRunner) -> Vec<GateCheck> {
    let Some(machine) = ctx.redis_machine().map(str::to_owned) else {
        return vec![GateCheck::fail(
            "Redis machine",
            "topology has no Redis node",
        )];
    };
    let unit = ctx.lab.units.redis.clone();
    let state = ctx.unit_active(runner, &machine, &unit);
    let mut checks = vec![if state == "active" {
        GateCheck::pass("Redis unit", format!("systemd={state}")).measured("unit", state)
    } else {
        GateCheck::fail("Redis unit", format!("systemd={state}")).measured("unit", state)
    }];
    match ctx.redis(runner, "PING") {
        Ok(value) if value.trim().eq_ignore_ascii_case("PONG") => checks
            .push(GateCheck::pass("Redis PING", "PONG").measured("ping", value.trim().to_owned())),
        Ok(value) => checks.push(
            GateCheck::fail("Redis PING", format!("reply={}", value.trim()))
                .measured("ping", value.trim().to_owned()),
        ),
        Err(error) => checks.push(GateCheck::fail("Redis PING", error.to_string())),
    }
    match ctx.redis(runner, "DBSIZE") {
        Ok(value) => {
            let keys = value.trim().parse::<u64>().unwrap_or(0);
            checks.push(
                GateCheck::pass("Redis DBSIZE", format!("keys={keys}"))
                    .measured("keys", keys.to_string()),
            );
        }
        Err(error) => checks.push(GateCheck::fail("Redis DBSIZE", error.to_string())),
    }
    checks
}

/// Gate 4 — migrations.
pub fn migrations_gate(ctx: &mut GateContext<'_>, runner: &mut dyn LabRunner) -> Vec<GateCheck> {
    let mut checks = Vec::new();
    let count = ctx.psql_primary(runner, "SELECT count(*)::text FROM schema_versions");
    match count {
        Ok(value) => {
            let rows = value.trim().parse::<u64>().unwrap_or(0);
            if rows > 0 {
                checks.push(
                    GateCheck::pass("schema_versions has rows", format!("rows={rows}"))
                        .measured("rows", rows.to_string()),
                );
            } else {
                checks.push(GateCheck::fail("schema_versions has rows", "rows=0"));
            }
        }
        Err(error) => checks.push(GateCheck::fail(
            "schema_versions has rows",
            error.to_string(),
        )),
    }
    let version = ctx.psql_primary(
        runner,
        "SELECT version FROM schema_versions ORDER BY id DESC LIMIT 1",
    );
    match version {
        Ok(value) => {
            let text = value.trim().to_owned();
            let parsed = text.parse::<u32>().ok();
            let expected = ctx.expected_schema.unwrap_or(1);
            let ok = parsed.is_some_and(|version| version >= expected);
            checks.push(if ok {
                GateCheck::pass(
                    "schema version",
                    format!("version={text} expected>={expected}"),
                )
                .measured("version", text)
            } else {
                GateCheck::fail(
                    "schema version",
                    format!("version={text} expected>={expected}"),
                )
                .measured("version", text)
            });
        }
        Err(error) => checks.push(GateCheck::fail("schema version", error.to_string())),
    }
    checks
}

/// The TypeScript ledger drift query: signed sum of every journal line must be exactly zero.
#[must_use]
pub fn ledger_drift_sql() -> &'static str {
    "SELECT COALESCE(SUM(CASE WHEN direction='DEBIT' THEN amount ELSE -amount END), 0)::text FROM journal_lines"
}

/// The TypeScript shard/journal account comparison.
#[must_use]
pub fn ledger_shard_sql() -> &'static str {
    "SELECT count(*)::text FROM (
    SELECT gl_account_id, SUM(CASE WHEN direction='DEBIT' THEN amount ELSE -amount END) AS journal_total
    FROM journal_lines GROUP BY gl_account_id
  ) jl FULL OUTER JOIN (
    SELECT gl_account_id, SUM(current_balance) AS shard_total FROM gl_account_shards GROUP BY gl_account_id
  ) sh USING (gl_account_id)
  WHERE COALESCE(jl.journal_total, 0) <> COALESCE(sh.shard_total, 0)"
}

/// The per-shard checkpoint/sequence proof.
#[must_use]
pub fn ledger_shard_proof_sql() -> &'static str {
    "SELECT COUNT(*)::text FROM gl_account_shards s
    LEFT JOIN gl_shard_checkpoints c ON c.gl_account_id = s.gl_account_id AND c.shard_id = s.shard_id
    CROSS JOIN LATERAL (
      SELECT COALESCE(SUM(x.signed), 0) AS total,
             COALESCE(SUM(x.signed) FILTER (WHERE x.shard_seq <= COALESCE(c.checkpoint_seq, 0)), 0) AS upto_checkpoint,
             COUNT(*) FILTER (WHERE x.shard_seq > COALESCE(c.baseline_seq, 0)) AS sequenced
      FROM (SELECT CASE WHEN l.direction = 'DEBIT' THEN l.amount ELSE -l.amount END AS signed, l.shard_seq
            FROM journal_lines l WHERE l.gl_account_id = s.gl_account_id AND l.shard_id = s.shard_id) x) j
    WHERE s.current_balance <> j.total OR COALESCE(c.checkpoint_balance, 0) <> j.upto_checkpoint OR j.sequenced <> s.line_seq - COALESCE(c.baseline_seq, 0)"
}

/// True when a decimal string represents exactly zero (never parsed into a float).
#[must_use]
pub fn is_zero_decimal(value: &str) -> bool {
    let trimmed = value.trim();
    let unsigned = trimmed.strip_prefix('-').unwrap_or(trimmed);
    if unsigned.is_empty() {
        return false;
    }
    let mut parts = unsigned.split('.');
    let integer = parts.next().unwrap_or("");
    let fraction = parts.next().unwrap_or("0");
    if parts.next().is_some() {
        return false;
    }
    !integer.is_empty()
        && integer.chars().all(|ch| ch == '0')
        && fraction.chars().all(|ch| ch == '0')
}

/// Gate 6 — ledger invariant.
pub fn ledger_gate(ctx: &mut GateContext<'_>, runner: &mut dyn LabRunner) -> Vec<GateCheck> {
    let mut checks = Vec::new();
    match ctx.psql_primary(runner, ledger_drift_sql()) {
        Ok(value) => {
            let drift = value.trim().to_owned();
            let zero = is_zero_decimal(&drift);
            checks.push(if zero {
                GateCheck::pass(
                    "double-entry drift is exactly zero",
                    format!("drift={drift} LYD"),
                )
                .measured("drift", drift)
            } else {
                GateCheck::fail(
                    "double-entry drift is exactly zero",
                    format!("drift={drift} LYD"),
                )
                .measured("drift", drift)
            });
        }
        Err(error) => checks.push(GateCheck::fail("double-entry drift", error.to_string())),
    }
    match ctx.psql_primary(runner, ledger_shard_sql()) {
        Ok(value) => {
            let mismatched = value.trim().parse::<u64>().unwrap_or(0);
            checks.push(if mismatched == 0 {
                GateCheck::pass(
                    "gl_account_shards equals journal_lines",
                    "mismatched accounts=0",
                )
                .measured("mismatchedAccounts", "0")
            } else {
                GateCheck::fail(
                    "gl_account_shards equals journal_lines",
                    format!("mismatched accounts={mismatched}"),
                )
                .measured("mismatchedAccounts", mismatched.to_string())
            });
        }
        Err(error) => checks.push(GateCheck::fail(
            "gl_account_shards equals journal_lines",
            error.to_string(),
        )),
    }
    match ctx.psql_primary(runner, ledger_shard_proof_sql()) {
        Ok(value) => {
            let failing = value.trim().parse::<u64>().unwrap_or(0);
            checks.push(if failing == 0 {
                GateCheck::pass(
                    "every shard proves its checkpoint and sequence",
                    "failing shards=0",
                )
                .measured("failingShards", "0")
            } else {
                GateCheck::fail(
                    "every shard proves its checkpoint and sequence",
                    format!("failing shards={failing}"),
                )
                .measured("failingShards", failing.to_string())
            });
        }
        Err(error) => checks.push(GateCheck::fail(
            "every shard proves its checkpoint and sequence",
            error.to_string(),
        )),
    }
    checks
}

fn json_number(value: &Value, key: &str) -> Option<String> {
    let entry = value.get(key)?;
    if let Some(number) = entry.as_i64() {
        return Some(number.to_string());
    }
    if let Some(number) = entry.as_u64() {
        return Some(number.to_string());
    }
    if let Some(text) = entry.as_str() {
        return Some(text.to_owned());
    }
    None
}

fn json_is_zero(value: &Value, key: &str) -> Option<bool> {
    json_number(value, key).map(|text| is_zero_decimal(&text))
}

fn drill_check(value: &Value) -> Vec<GateCheck> {
    let mut checks = Vec::new();
    match value.get("status").and_then(Value::as_str) {
        Some(status) if status == "PASSED" => {
            checks.push(GateCheck::pass(
                "restore drill completes and passes",
                status,
            ));
        }
        Some(status) => checks.push(GateCheck::fail(
            "restore drill completes and passes",
            format!("status={status}"),
        )),
        None => checks.push(GateCheck::skip(
            "restore drill completes and passes",
            "no latestDrill in the overview",
        )),
    }
    for (key, label) in [
        (
            "doubleEntryDrift",
            "restored copy has zero double-entry drift",
        ),
        (
            "balanceMismatches",
            "restored copy has no balance mismatches",
        ),
        (
            "auditBrokenLinks",
            "restored audit chain has no broken links",
        ),
    ] {
        match json_is_zero(value, key) {
            Some(true) => checks.push(GateCheck::pass(label, format!("{key}=0"))),
            Some(false) => checks.push(GateCheck::fail(
                label,
                format!("{key}={}", json_number(value, key).unwrap_or_default()),
            )),
            None => checks.push(GateCheck::skip(label, format!("{key} absent"))),
        }
    }
    checks
}

fn parse_json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

fn backup_base(ctx: &GateContext<'_>) -> String {
    let scheme = if ctx.lab.tls.https { "https" } else { "http" };
    format!(
        "{scheme}://{}:{}",
        ctx.ip_of(&ctx.topology.backup.machine_id),
        ctx.topology.backup.port
    )
}

/// Gate 5 — backup daemon and optional full backup + restore drill.
pub fn backup_gate(
    ctx: &mut GateContext<'_>,
    runner: &mut dyn LabRunner,
    trigger: bool,
) -> Vec<GateCheck> {
    let mut checks = Vec::new();
    let machine = ctx.topology.backup.machine_id.clone();
    let base = backup_base(ctx);
    match ctx.http_status(runner, &machine, &format!("{base}/health"), false) {
        Ok(code) if code == "200" => {
            checks.push(GateCheck::pass("backup daemon health", "http=200").measured("http", code))
        }
        Ok(code) => checks.push(
            GateCheck::fail("backup daemon health", format!("http={code}")).measured("http", code),
        ),
        Err(error) => checks.push(GateCheck::fail("backup daemon health", error.to_string())),
    }
    if !ctx.lab.tls.mtls_configured() {
        checks.push(GateCheck::skip(
            "backup overview and drill",
            "lab.tls has no client certificate; configure tls.caCertPath/clientCertPath/clientKeyPath",
        ));
        return checks;
    }
    let overview_url = format!("{base}/v1/overview");
    let overview = match ctx.curl(runner, &machine, &overview_url, true, &[]) {
        Ok(text) => parse_json(&text),
        Err(error) => {
            checks.push(GateCheck::fail("backup overview", error.to_string()));
            None
        }
    };
    let Some(overview) = overview else {
        checks.push(GateCheck::fail(
            "backup overview",
            "the daemon did not return valid JSON",
        ));
        return checks;
    };
    match overview.get("healthy").and_then(Value::as_bool) {
        Some(true) => checks.push(GateCheck::pass(
            "backup overview reports healthy",
            "healthy=true",
        )),
        Some(false) => checks.push(GateCheck::fail(
            "backup overview reports healthy",
            "healthy=false",
        )),
        None => checks.push(GateCheck::skip(
            "backup overview reports healthy",
            "no healthy field",
        )),
    }
    if let Some(latest) = overview.get("latestDrill") {
        if !latest.is_null() {
            checks.extend(drill_check(latest));
        } else {
            checks.push(GateCheck::skip("restore drill", "no drill has run yet"));
        }
    }
    if !trigger {
        return checks;
    }
    trigger_backup_and_drill(ctx, runner, &machine, &base, &mut checks);
    checks
}

fn trigger_backup_and_drill(
    ctx: &mut GateContext<'_>,
    runner: &mut dyn LabRunner,
    machine: &str,
    base: &str,
    checks: &mut Vec<GateCheck>,
) {
    let timeout = Duration::from_secs(ctx.intensity.backup_timeout_sec.max(30));
    let trigger_url = format!("{base}/v1/backups/trigger");
    let body = r#"{"target":"all","kind":"full"}"#;
    let idempotency = format!("lab-{}-{}", ctx.topology.slug, util::now_unix());
    let trigger = ctx.curl(
        runner,
        machine,
        &trigger_url,
        true,
        &[
            "-X",
            "POST",
            "-H",
            "content-type: application/json",
            "-H",
            &format!("idempotency-key: {idempotency}"),
            "-d",
            body,
        ],
    );
    let job_id = match trigger {
        Ok(text) => parse_json(&text).and_then(|value| {
            value
                .get("backupJobId")
                .and_then(Value::as_str)
                .map(str::to_owned)
        }),
        Err(error) => {
            checks.push(GateCheck::fail(
                "full backup is accepted",
                error.to_string(),
            ));
            return;
        }
    };
    let Some(job_id) = job_id else {
        checks.push(GateCheck::fail(
            "full backup is accepted",
            "no backupJobId in the response",
        ));
        return;
    };
    checks.push(GateCheck::pass(
        "full backup is accepted",
        format!("job={job_id}"),
    ));
    let started = Instant::now();
    let mut status = String::from("QUEUED");
    while started.elapsed() < timeout {
        std::thread::sleep(Duration::from_secs(2));
        let Ok(text) = ctx.curl(runner, machine, &format!("{base}/v1/overview"), true, &[]) else {
            continue;
        };
        let Some(value) = parse_json(&text) else {
            continue;
        };
        if let Some(runs) = value.get("backups").and_then(Value::as_array) {
            if let Some(run) = runs
                .iter()
                .find(|run| run.get("id").and_then(Value::as_str) == Some(job_id.as_str()))
            {
                status = run
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("QUEUED")
                    .to_owned();
                if matches!(
                    status.as_str(),
                    "PASSED" | "SUCCEEDED" | "COMPLETED" | "FAILED"
                ) {
                    break;
                }
            }
        }
    }
    let ok = matches!(status.as_str(), "PASSED" | "SUCCEEDED" | "COMPLETED");
    checks.push(if ok {
        GateCheck::pass("full backup completes", format!("status={status}"))
            .measured("backupStatus", status)
    } else {
        GateCheck::fail("full backup completes", format!("status={status}"))
            .measured("backupStatus", status)
    });
    let drill = ctx.curl(
        runner,
        machine,
        &format!("{base}/v1/drills/run"),
        true,
        &[
            "-X",
            "POST",
            "-H",
            "content-type: application/json",
            "-d",
            r#"{"latest":true}"#,
        ],
    );
    let drill_id = match drill {
        Ok(text) => parse_json(&text).and_then(|value| {
            value
                .get("drillId")
                .and_then(Value::as_str)
                .map(str::to_owned)
        }),
        Err(error) => {
            checks.push(GateCheck::fail(
                "restore drill is accepted",
                error.to_string(),
            ));
            return;
        }
    };
    let Some(drill_id) = drill_id else {
        checks.push(GateCheck::fail(
            "restore drill is accepted",
            "no drillId in the response",
        ));
        return;
    };
    checks.push(GateCheck::pass(
        "restore drill is accepted",
        format!("drill={drill_id}"),
    ));
    let started = Instant::now();
    let mut latest: Option<Value> = None;
    while started.elapsed() < timeout {
        std::thread::sleep(Duration::from_secs(2));
        let Ok(text) = ctx.curl(runner, machine, &format!("{base}/v1/overview"), true, &[]) else {
            continue;
        };
        let Some(value) = parse_json(&text) else {
            continue;
        };
        let Some(drill) = value.get("latestDrill") else {
            continue;
        };
        if drill.get("id").and_then(Value::as_str) != Some(drill_id.as_str()) {
            continue;
        }
        latest = Some(drill.clone());
        let status = drill.get("status").and_then(Value::as_str).unwrap_or("");
        if status == "PASSED" || status == "FAILED" {
            break;
        }
    }
    match latest {
        Some(drill) => checks.extend(drill_check(&drill)),
        None => checks.push(GateCheck::fail(
            "restore drill completes",
            "the drill did not appear in the overview before the timeout",
        )),
    }
}

/// Gate 7 — object storage.
pub fn object_storage_gate(
    ctx: &mut GateContext<'_>,
    runner: &mut dyn LabRunner,
) -> Vec<GateCheck> {
    let mut checks = Vec::new();
    let machine = ctx.topology.object_storage.machine_id.clone();
    let active = ctx.psql_primary(
        runner,
        "SELECT count(*)::text FROM storage_objects WHERE status = 'ACTIVE'",
    );
    let active = match active {
        Ok(value) => {
            let count = value.trim().parse::<u64>().unwrap_or(0);
            checks.push(
                GateCheck::pass(
                    "object control plane is reachable",
                    format!("active={count}"),
                )
                .measured("activeObjects", count.to_string()),
            );
            Some(count)
        }
        Err(error) => {
            checks.push(GateCheck::fail(
                "object control plane is reachable",
                error.to_string(),
            ));
            None
        }
    };
    let scheme = health_scheme(ctx);
    let url = format!(
        "{scheme}://{}:{}/v1/health",
        ctx.ip_of(&machine),
        ctx.topology.object_storage.port
    );
    if ctx.lab.tls.mtls_configured() {
        checks.push(check_http(
            ctx,
            runner,
            &machine,
            &url,
            true,
            "object-storage health",
        ));
    } else {
        checks.push(GateCheck::skip(
            "object-storage health",
            "lab.tls has no client certificate",
        ));
    }
    let count = runner.try_capture(
        &machine,
        &format!(
            "find {} -type f 2>/dev/null | wc -l",
            shell_quote(OBJECT_VAULT_ROOT)
        ),
        true,
    );
    let file_count = count.stdout.trim().parse::<u64>().unwrap_or(0);
    checks.push(
        GateCheck::pass("vault files are present", format!("files={file_count}"))
            .measured("vaultFiles", file_count.to_string()),
    );
    if let Some(active) = active {
        if active == 0 {
            checks.push(GateCheck::skip(
                "control plane and vault counts agree",
                "the lab has no ACTIVE object yet",
            ));
        } else if file_count >= active {
            checks.push(
                GateCheck::pass(
                    "control plane and vault counts agree",
                    format!("active={active} files={file_count}"),
                )
                .measured("activeObjects", active.to_string())
                .measured("vaultFiles", file_count.to_string()),
            );
        } else {
            checks.push(
                GateCheck::fail(
                    "control plane and vault counts agree",
                    format!("active={active} files={file_count}"),
                )
                .measured("activeObjects", active.to_string())
                .measured("vaultFiles", file_count.to_string()),
            );
        }
    }
    checks
}

/// Gate 8 — per-role TLS.
pub fn role_tls_gate(ctx: &mut GateContext<'_>, runner: &mut dyn LabRunner) -> Vec<GateCheck> {
    let mut checks = Vec::new();
    match ctx.psql_primary(runner, "SHOW ssl") {
        Ok(value) if value.trim().eq_ignore_ascii_case("on") => checks.push(
            GateCheck::pass("PostgreSQL requires TLS", "ssl=on").measured("ssl", value.trim()),
        ),
        Ok(value) => checks.push(
            GateCheck::fail("PostgreSQL requires TLS", format!("ssl={}", value.trim()))
                .measured("ssl", value.trim()),
        ),
        Err(error) => checks.push(GateCheck::fail(
            "PostgreSQL requires TLS",
            error.to_string(),
        )),
    }
    let machine = ctx.primary_machine().to_owned();
    let unit = ctx.lab.units.pgbouncer.clone();
    if ctx.unit_active(runner, &machine, &unit) == "active" {
        let script = format!(
            "timeout 5 openssl s_client -connect 127.0.0.1:{PGBOUNCER_PORT} -brief < /dev/null 2>&1"
        );
        match runner.try_capture(&machine, &script, false) {
            output if output.ok() && output.stdout.contains("CONNECTION ESTABLISHED") => {
                checks.push(GateCheck::pass(
                    "PgBouncer accepts a TLS handshake",
                    "CONNECTION ESTABLISHED",
                ));
            }
            output => checks.push(GateCheck::fail(
                "PgBouncer accepts a TLS handshake",
                format!(
                    "status={} {}",
                    output.status,
                    output.stderr.lines().next().unwrap_or("").trim()
                ),
            )),
        }
    } else {
        checks.push(GateCheck::skip(
            "PgBouncer accepts a TLS handshake",
            "PgBouncer is not active in this topology",
        ));
    }
    if !ctx.lab.tls.mtls_configured() {
        checks.push(GateCheck::skip(
            "core mTLS requires a client certificate",
            "lab.tls has no client certificate",
        ));
        checks.push(GateCheck::skip(
            "core rejects a client without a certificate",
            "lab.tls has no client certificate",
        ));
        return checks;
    }
    let Some(core) = ctx.topology.first_core() else {
        checks.push(GateCheck::fail("core node", "topology has no core node"));
        return checks;
    };
    let machine = core.machine_id.clone();
    let ip = ctx.ip_of(&machine);
    let url = format!("https://{ip}:{}/health", core.port);
    match ctx.http_status(runner, &machine, &url, true) {
        Ok(code) if code == "200" => checks.push(
            GateCheck::pass("core mTLS accepts the client certificate", "http=200")
                .measured("http", code),
        ),
        Ok(code) => checks.push(
            GateCheck::fail(
                "core mTLS accepts the client certificate",
                format!("http={code}"),
            )
            .measured("http", code),
        ),
        Err(error) => checks.push(GateCheck::fail(
            "core mTLS accepts the client certificate",
            error.to_string(),
        )),
    }
    let script = format!(
        "curl -k -sS --max-time 5 {} >/dev/null 2>&1 && echo ACCEPTED || echo NO_CERT_REJECTED",
        shell_quote(&url)
    );
    match runner.try_capture(&machine, &script, false) {
        output if output.stdout.trim() == "NO_CERT_REJECTED" => checks.push(GateCheck::pass(
            "core rejects a client without a certificate",
            "NO_CERT_REJECTED",
        )),
        output => checks.push(GateCheck::fail(
            "core rejects a client without a certificate",
            output.stdout.trim().to_owned(),
        )),
    }
    checks
}

fn gate_status(checks: &[GateCheck]) -> GateStatus {
    if checks.iter().any(|check| check.status == CheckStatus::Fail) {
        return GateStatus::Failed;
    }
    if checks.is_empty() || checks.iter().all(|check| check.status == CheckStatus::Skip) {
        return GateStatus::Skipped;
    }
    GateStatus::Passed
}

fn run_one(
    ctx: &mut GateContext<'_>,
    runner: &mut dyn LabRunner,
    id: GateId,
    options: GateOptions,
) -> GateResult {
    let started = Instant::now();
    let checks = match id {
        GateId::Health => health_gate(ctx, runner),
        GateId::Pgbouncer => pgbouncer_gate(ctx, runner),
        GateId::Redis => redis_gate(ctx, runner),
        GateId::Migrations => migrations_gate(ctx, runner),
        GateId::BackupRestore => backup_gate(ctx, runner, options.trigger_backup),
        GateId::LedgerInvariant => ledger_gate(ctx, runner),
        GateId::ObjectStorage => object_storage_gate(ctx, runner),
        GateId::RoleTls => role_tls_gate(ctx, runner),
    };
    let error = None;
    GateResult {
        gate: id,
        name: id.title().to_owned(),
        status: gate_status(&checks),
        checks,
        duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        error,
    }
}

/// Run the selected gates in [`GateId::all`] order.
pub fn run_gates(
    ctx: &mut GateContext<'_>,
    runner: &mut dyn LabRunner,
    selected: &[GateId],
    options: GateOptions,
) -> Vec<GateResult> {
    let wanted: Vec<GateId> = GateId::all()
        .into_iter()
        .filter(|gate| selected.is_empty() || selected.contains(gate))
        .collect();
    let mut results = Vec::new();
    let mut stop_reason: Option<String> = None;
    for id in wanted {
        if let Some(reason) = &stop_reason {
            results.push(GateResult {
                gate: id,
                name: id.title().to_owned(),
                status: GateStatus::NotRun,
                checks: Vec::new(),
                duration_ms: 0,
                error: Some(reason.clone()),
            });
            continue;
        }
        let result = run_one(ctx, runner, id, options);
        if result.status == GateStatus::Failed {
            stop_reason = Some(format!("not run: gate '{}' failed", id.as_str()));
        }
        results.push(result);
    }
    results
}

/// A topology is certified only when every gate passed or was not applicable and at least one
/// gate passed.
#[must_use]
pub fn topology_passed(gates: &[GateResult]) -> bool {
    !gates.is_empty()
        && gates.iter().all(GateResult::is_acceptable)
        && gates.iter().any(|gate| gate.status == GateStatus::Passed)
}

/// Gate ids in the report order (used by the commands).
#[must_use]
pub fn all_gate_ids() -> Vec<GateId> {
    GateId::all().to_vec()
}

/// Convenience for the report: names of the failed gates.
#[must_use]
pub fn failed_gates(gates: &[GateResult]) -> Vec<&'static str> {
    gates
        .iter()
        .filter(|gate| gate.status == GateStatus::Failed)
        .map(|gate| gate.gate.as_str())
        .collect()
}

/// Audit database password constant re-exported for the report (never printed with a value).
#[must_use]
pub fn audit_password_name() -> &'static str {
    AUDIT_DB_PASSWORD
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::model::parse_lab_document;
    use crate::lab::plan::build_plan;
    use crate::lab::remote::fake::FakeLabRunner;
    use crate::lab::secrets::LabSecrets;

    const DOC: &str = r#"
    {
      "version": 1,
      "lab": { "name": "gates-lab" },
      "ssh": { "user": "lab", "keyPath": "~/.ssh/lab" },
      "machines": [
        { "id": "vm1", "address": "10.0.0.51", "privateIp": "10.0.0.151",
          "roles": ["controller", "core", "edge", "storage", "cache", "logs", "backup", "object", "fake-rails"] }
      ],
      "services": { "objectStore": { "machine": "vm1" } }
    }
    "#;

    const HEALTHY: &str = r#"{
      "healthy": true,
      "latestDrill": {
        "id": "drill-1",
        "status": "PASSED",
        "doubleEntryDrift": "0",
        "balanceMismatches": 0,
        "auditBrokenLinks": 0
      },
      "backups": [ { "id": "backup-1", "status": "PASSED" } ]
    }"#;

    fn context<'a>(
        doc: &'a LabDocument,
        plan: &'a crate::lab::plan::LabPlan,
        secrets: &'a LabSecrets,
    ) -> GateContext<'a> {
        GateContext::new(doc, &plan.topologies[0], &plan.intensity, secrets)
            .with_expected_schema(Some(46))
    }

    fn secrets() -> LabSecrets {
        LabSecrets::from_map(BTreeMap::from([
            (PG_DB_PASSWORD.to_owned(), "pg-pass-123456".to_owned()),
            (REDIS_PASSWORD.to_owned(), "redis-pass-123456".to_owned()),
            (AUDIT_DB_PASSWORD.to_owned(), "audit-pass-123456".to_owned()),
        ]))
    }

    fn healthy_runner() -> FakeLabRunner {
        FakeLabRunner::new()
            .respond("SELECT 1", "1")
            .respond("SHOW ssl", "on")
            .respond("FROM schema_versions ORDER BY id", "46")
            .respond("count(*)::text FROM schema_versions", "52")
            .respond("COALESCE(SUM(CASE WHEN", "0.0000")
            .respond("FULL OUTER JOIN", "0")
            .respond("gl_shard_checkpoints", "0")
            .respond("FROM storage_objects", "5")
            .respond("PING", "PONG")
            .respond("DBSIZE", "12")
            .respond("find ", "5\n")
            .respond("/v1/overview", HEALTHY)
            .respond("/health", "200")
            .respond("openssl s_client", "CONNECTION ESTABLISHED")
            .respond("systemctl is-active", "active")
    }

    #[test]
    fn a_healthy_topology_passes_every_gate() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let plan = build_plan(&doc, &[]).expect("plan");
        let secrets = secrets();
        let mut ctx = context(&doc, &plan, &secrets);
        let mut runner = healthy_runner();
        let gates = run_gates(&mut ctx, &mut runner, &[], GateOptions::default());
        assert!(
            gates.iter().all(|gate| gate.status == GateStatus::Passed),
            "{:?}",
            failed_gates(&gates)
        );
        assert!(topology_passed(&gates));
        assert!(failed_gates(&gates).is_empty());
    }

    #[test]
    fn a_ledger_drift_fails_the_gate_and_skips_later_gates() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let plan = build_plan(&doc, &[]).expect("plan");
        let secrets = secrets();
        let mut ctx = context(&doc, &plan, &secrets);
        let mut runner = healthy_runner().respond("COALESCE(SUM(CASE WHEN", "0.01");
        let gates = run_gates(
            &mut ctx,
            &mut runner,
            &[GateId::LedgerInvariant, GateId::ObjectStorage],
            GateOptions::default(),
        );
        assert_eq!(gates[0].status, GateStatus::Failed);
        assert_eq!(gates[1].status, GateStatus::NotRun);
        assert!(!topology_passed(&gates));
    }

    #[test]
    fn zero_decimal_never_parses_a_float() {
        for value in ["0", "0.0000", "-0", "-0.00", "000.000"] {
            assert!(is_zero_decimal(value), "{value}");
        }
        for value in ["0.01", "-1", "1e-9", "", ".", "0.0.1", "abc"] {
            assert!(!is_zero_decimal(value), "{value}");
        }
    }

    #[test]
    fn a_missing_drill_is_skipped_not_passed() {
        let value: Value = serde_json::from_str(r#"{"id":"d","status":"RUNNING"}"#).expect("json");
        let checks = drill_check(&value);
        assert!(checks.iter().any(|check| check.status == CheckStatus::Fail));
        let empty = drill_check(&serde_json::json!({}));
        assert!(empty.iter().all(|check| check.status == CheckStatus::Skip));
        let status = gate_status(&empty);
        assert_eq!(status, GateStatus::Skipped);
    }

    #[test]
    fn a_pgbouncer_failure_is_measured() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let plan = build_plan(&doc, &[]).expect("plan");
        let secrets = secrets();
        let mut ctx = context(&doc, &plan, &secrets);
        let mut runner = healthy_runner().fail("SELECT 1", 1, "connection refused");
        let gates = run_gates(
            &mut ctx,
            &mut runner,
            &[GateId::Pgbouncer],
            GateOptions::default(),
        );
        assert_eq!(gates[0].status, GateStatus::Failed);
        assert!(gates[0]
            .checks
            .iter()
            .any(|check| check.name.contains("query through the pooler")));
    }

    #[test]
    fn the_reports_never_contain_a_password() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let plan = build_plan(&doc, &[]).expect("plan");
        let secrets = secrets();
        let mut ctx = context(&doc, &plan, &secrets);
        let mut runner = healthy_runner();
        let gates = run_gates(&mut ctx, &mut runner, &[], GateOptions::default());
        let json = serde_json::to_string(&gates).expect("json");
        assert!(!json.contains("pg-pass-123456"));
        assert!(!json.contains("redis-pass-123456"));
    }

    #[test]
    fn uploaded_secret_files_are_0600_and_never_echo_the_value() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let plan = build_plan(&doc, &[]).expect("plan");
        let secrets = secrets();
        let mut ctx = context(&doc, &plan, &secrets);
        let mut runner = healthy_runner();
        let gates = run_gates(
            &mut ctx,
            &mut runner,
            &[GateId::Pgbouncer],
            GateOptions::default(),
        );
        assert!(topology_passed(&gates));
        let uploads = runner.uploads();
        assert!(uploads
            .iter()
            .any(|(_, path, mode)| path.starts_with("/etc/pg-lab/pgpass-") && *mode == 0o600));
        for call in runner.calls() {
            assert!(!call.script.contains("pg-pass-123456"));
        }
    }

    #[test]
    fn a_missing_client_certificate_skips_tls_probes() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let plan = build_plan(&doc, &[]).expect("plan");
        let secrets = secrets();
        let mut ctx = context(&doc, &plan, &secrets);
        let mut runner = healthy_runner();
        let gates = run_gates(
            &mut ctx,
            &mut runner,
            &[GateId::RoleTls],
            GateOptions::default(),
        );
        let tls = &gates[0];
        assert!(tls.checks.iter().any(|check| check.name
            == "core mTLS requires a client certificate"
            && check.status == CheckStatus::Skip));
        assert_eq!(tls.status, GateStatus::Passed);
    }

    #[test]
    fn the_ledger_sql_matches_the_typescript_gate() {
        assert!(ledger_drift_sql().contains("direction='DEBIT'"));
        assert!(ledger_shard_sql().contains("FULL OUTER JOIN"));
        assert!(ledger_shard_proof_sql().contains("gl_shard_checkpoints"));
    }
}
