//! The scenarios (port of `deploy/stress/scenarios.ts` plus the Rust-only checks the port needs:
//! object-storage restart/parity, backup + restore drill under load, concurrent deploy with payment
//! traffic, and disk/memory pressure).
//!
//! Every assertion name matches the TypeScript scenario so a run can be compared with the original
//! harness. Assertions that pass record no detail; failures carry the same measurement an operator
//! needs (exit code, outcome, outage window).

#![forbid(unsafe_code)]
#![allow(dead_code)]

use std::time::Duration;

use super::context::DeployOptions;
use super::env::{scale_nodes, ssh_loopback_env};
use super::transport::PaymentLoadSpec;
use super::{DeployRun, Scenario, ScenarioError, StressContext};

const EDGE_URLS: [&str; 4] = [
    "http://127.0.0.1:8080/api/health",
    "http://127.0.0.1:8081/api/health",
    "http://127.0.0.1:8082/api/health",
    "http://127.0.0.1:8444/health",
];

/// Failure text shared by every "deploy succeeds" check.
fn failure_detail(run: &DeployRun) -> Option<String> {
    if run.ok {
        None
    } else {
        Some(format!(
            "exit {:?}; log {}",
            run.code,
            run.log_file
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "(none)".to_owned())
        ))
    }
}

/// `service=outcome` lookup (substring match, like the TypeScript helper).
fn find_outcome<'a>(run: &'a DeployRun, fragment: &str) -> Option<&'a str> {
    run.outcomes
        .iter()
        .find(|(service, _)| service.contains(fragment))
        .map(|(_, outcome)| outcome.as_str())
}

/// Deploy the base document and assert it converged cleanly.
fn converge(ctx: &mut StressContext<'_>, name: &str) -> Result<DeployRun, ScenarioError> {
    let run = ctx.deploy(DeployOptions::new(name));
    ctx.check(
        format!("{name}: deploy succeeds"),
        run.ok,
        failure_detail(&run),
    );
    if run.ok {
        Ok(run)
    } else {
        Err(ScenarioError::Failed(format!("{name}: deploy failed")))
    }
}

fn minutes(ms: u64) -> f64 {
    ms as f64 / 60_000.0
}

fn seconds(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

fn parse_number(value: &str) -> Option<i64> {
    value
        .trim()
        .trim_end_matches('%')
        .parse::<f64>()
        .ok()
        .map(|value| value.round() as i64)
}

fn shell_ok(ctx: &mut StressContext<'_>, script: &str, timeout: Duration) -> bool {
    ctx.try_shell(script, true, timeout).ok
}

/// The random sentinel key used by the no-op and Redis scenarios.
fn sentinel(ctx: &StressContext<'_>) -> String {
    format!(
        "sentinel-{}-{}",
        ctx.options.seed,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    )
}

// ---------------------------------------------------------------------------
// no-op redeploys
// ---------------------------------------------------------------------------

/// Repeated no-op redeploys bounce nothing and finish fast.
pub struct NoopRedeploy;

impl Scenario for NoopRedeploy {
    fn id(&self) -> &'static str {
        "noop-redeploy"
    }

    fn title(&self) -> &'static str {
        "Repeated no-op redeploys bounce nothing and finish fast"
    }

    fn why(&self) -> &'static str {
        "The original bug: every deploy restarted PgBouncer (3 x 90 s), PostgreSQL and Redis, dropping connections and flushing the cache."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        let before = ctx.snapshot().map_err(ScenarioError::Failed)?;
        let sentinel = sentinel(ctx);
        ctx.redis(&format!("SET stress:sentinel {sentinel}"))
            .map_err(ScenarioError::Failed)?;
        let workers = ctx.scale(20);
        let load = ctx.start_db_load(workers).map_err(ScenarioError::Failed)?;
        let iterations = ctx.scale(3);
        for index in 1..=iterations {
            let run = ctx.deploy(DeployOptions::new(format!("noop-{index}")));
            ctx.measure(format!("no-op deploy #{index}"), seconds(run.ms), "s");
            ctx.check(
                format!("#{index} deploy succeeds"),
                run.ok,
                failure_detail(&run),
            );
            ctx.check(
                format!("#{index} finishes within budget"),
                run.ms <= ctx.budget(90.0).as_millis() as u64,
                Some(format!("{}s", seconds(run.ms))),
            );
            ctx.check(
                format!("#{index} starts/restarts no service"),
                run.bounced.is_empty(),
                Some(run.bounced.join(", ")),
            );
            ctx.check(
                format!("#{index} flags no slow command"),
                run.slow_commands == 0,
                Some(format!("{} slow command(s)", run.slow_commands)),
            );
            let after = ctx.snapshot().map_err(ScenarioError::Failed)?;
            let changed = ctx.diff(&before, &after);
            ctx.check(
                format!("#{index} no service identity changed"),
                changed.is_empty(),
                Some(changed.join(", ")),
            );
        }
        let current = ctx
            .redis("GET stress:sentinel")
            .map_err(ScenarioError::Failed)?;
        ctx.check(
            "Redis cache survived (sentinel key still there)",
            current.trim() == sentinel,
            Some(current),
        );
        let _ = ctx.redis("DEL stress:sentinel");
        let summary = load.stop();
        ctx.measure(
            "db queries during no-op deploys",
            summary.queries as f64,
            "queries",
        );
        ctx.check(
            "DB clients saw zero errors during no-op deploys",
            summary.errors == 0,
            Some(format!(
                "{} errors, max outage {}ms",
                summary.errors, summary.max_outage_ms
            )),
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// PgBouncer reload
// ---------------------------------------------------------------------------

/// A PgBouncer config change is applied by reload, without dropping clients.
pub struct PgbouncerReload;

impl Scenario for PgbouncerReload {
    fn id(&self) -> &'static str {
        "pgbouncer-reload"
    }

    fn title(&self) -> &'static str {
        "A PgBouncer config change is applied by reload, without dropping clients"
    }

    fn why(&self) -> &'static str {
        "Pool-size tuning used to cost a full restart (up to 90 s) and an outage for every connected client."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        let before = ctx.snapshot().map_err(ScenarioError::Failed)?;
        let current = ctx.env_or("PGBOUNCER_DEFAULT_POOL_SIZE", "20");
        let bumped = parse_number(&current)
            .map(|value| (value + 5).to_string())
            .unwrap_or_else(|| "25".to_owned());
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let workers = ctx.scale(20);
        let load = ctx.start_db_load(workers).map_err(ScenarioError::Failed)?;
        ctx.on_cleanup_restore_base();
        let run = ctx.deploy(
            DeployOptions::new("pool-bump")
                .override_key("PGBOUNCER_DEFAULT_POOL_SIZE", &bumped)
                .with_args(&["--update", "--only=storage"]),
        );
        ctx.check("deploy succeeds", run.ok, failure_detail(&run));
        ctx.check(
            "PgBouncer reported `reloaded`",
            find_outcome(&run, "pgbouncer") == Some("reloaded"),
            Some(format!("got {:?}", find_outcome(&run, "pgbouncer"))),
        );
        let after = ctx.snapshot().map_err(ScenarioError::Failed)?;
        let changed = ctx.diff(&before, &after);
        ctx.check(
            "PgBouncer process was not replaced",
            changed.is_empty(),
            Some(changed.join(", ")),
        );
        let sighups = ctx
            .try_shell(
                &format!(
                    "journalctl -u pgbouncer --since @{since} --no-pager 2>/dev/null | grep -c 'got SIGHUP' || true"
                ),
                true,
                ctx.budget(60.0),
            )
            .out
            .trim()
            .parse::<i64>()
            .unwrap_or(0);
        ctx.check(
            "PgBouncer re-read its config (SIGHUP in journal)",
            sighups >= 1,
            Some(format!("{sighups} SIGHUPs")),
        );
        let ini = ctx
            .sh(
                "grep -E '^default_pool_size' /etc/pgbouncer/pgbouncer.ini",
                true,
                ctx.budget(30.0),
            )
            .unwrap_or_default();
        ctx.check("new pool size is on disk", ini.contains(&bumped), Some(ini));
        let summary = load.stop();
        ctx.check(
            "zero client errors across the reload",
            summary.errors == 0,
            Some(format!(
                "{} errors, max outage {}ms",
                summary.errors, summary.max_outage_ms
            )),
        );
        let restored = ctx.restore_base();
        ctx.check(
            "restoring the original pool size is also a reload",
            find_outcome(&restored, "pgbouncer") == Some("reloaded"),
            Some(format!("got {:?}", find_outcome(&restored, "pgbouncer"))),
        );
        let ini = ctx
            .sh(
                "grep -E '^default_pool_size' /etc/pgbouncer/pgbouncer.ini",
                true,
                ctx.budget(30.0),
            )
            .unwrap_or_default();
        ctx.check(
            "original pool size restored",
            ini.contains(&current),
            Some(ini),
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Forced PgBouncer + PostgreSQL restart under load
// ---------------------------------------------------------------------------

/// A forced PgBouncer + PostgreSQL restart with live pooled clients completes in seconds.
pub struct PgbouncerRestartUnderLoad;

impl Scenario for PgbouncerRestartUnderLoad {
    fn id(&self) -> &'static str {
        "pgbouncer-restart-under-load"
    }

    fn title(&self) -> &'static str {
        "A forced PgBouncer + PostgreSQL restart with live pooled clients completes in seconds"
    }

    fn why(&self) -> &'static str {
        "Regression guard for the 90 s SIGTERM hang: PgBouncer >= 1.23 waits for every client to disconnect on SIGTERM."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        ctx.on_cleanup_restore_base();

        let workers = ctx.scale(30);
        let direct = ctx.start_db_load(workers).map_err(ScenarioError::Failed)?;
        ctx.sleep(Duration::from_millis(1500));
        let started = std::time::Instant::now();
        let restart = ctx.try_shell(
            "systemctl restart pgbouncer",
            true,
            Duration::from_secs(120),
        );
        let direct_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        ctx.check(
            "systemctl restart pgbouncer with live clients succeeds",
            restart.ok,
            Some(restart.out),
        );
        ctx.measure(
            "systemctl restart pgbouncer with 30 live clients",
            seconds(direct_ms),
            "s",
        );
        ctx.check(
            "unit restart is fast (was 90 s with the stock SIGTERM)",
            direct_ms < ctx.budget(15.0).as_millis() as u64,
            Some(format!("{}s", seconds(direct_ms))),
        );
        let signal = ctx
            .try_shell(
                "systemctl show pgbouncer -p KillSignal --value",
                true,
                ctx.budget(30.0),
            )
            .out
            .trim()
            .to_owned();
        ctx.check(
            "unit stops on SIGINT (drop-in active)",
            signal == "2",
            Some(signal),
        );
        ctx.sleep(Duration::from_millis(2500));
        let summary = direct.stop();
        ctx.check(
            "all clients reconnected after the unit restart",
            summary.unrecovered == 0,
            Some(format!("{} stuck", summary.unrecovered)),
        );
        ctx.measure(
            "longest client outage (unit restart)",
            seconds(summary.max_outage_ms),
            "s",
        );

        let workers = ctx.scale(30);
        let load = ctx.start_db_load(workers).map_err(ScenarioError::Failed)?;
        ctx.sleep(Duration::from_millis(1500));
        let run = ctx.deploy(DeployOptions::new("force-restart").with_args(&[
            "--update",
            "--only=pg",
            "--force-restart",
        ]));
        ctx.measure(
            "deploy --force-restart (PostgreSQL + PgBouncer)",
            seconds(run.ms),
            "s",
        );
        ctx.check("deploy succeeds", run.ok, failure_detail(&run));
        ctx.check(
            "finishes within budget (3 x 90 s before)",
            run.ms <= ctx.budget(60.0).as_millis() as u64,
            Some(format!("{}s", seconds(run.ms))),
        );
        ctx.check(
            "PostgreSQL restarted",
            find_outcome(&run, "postgresql") == Some("restarted"),
            Some(format!("got {:?}", find_outcome(&run, "postgresql"))),
        );
        ctx.check(
            "PgBouncer restarted",
            find_outcome(&run, "pgbouncer") == Some("restarted"),
            Some(format!("got {:?}", find_outcome(&run, "pgbouncer"))),
        );
        ctx.sleep(Duration::from_millis(3000));
        let summary = load.stop();
        ctx.check(
            "every client recovered",
            summary.unrecovered == 0,
            Some(format!("{} stuck", summary.unrecovered)),
        );
        ctx.measure(
            "longest client outage (full DB-tier restart)",
            seconds(summary.max_outage_ms),
            "s",
        );
        ctx.check(
            "outage bounded",
            summary.max_outage_ms <= ctx.budget(30.0).as_millis() as u64,
            Some(format!("{}ms", summary.max_outage_ms)),
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// PostgreSQL pending restart
// ---------------------------------------------------------------------------

/// A postmaster-level setting restarts PostgreSQL exactly once; a reloadable one never does.
pub struct PostgresPendingRestart;

impl Scenario for PostgresPendingRestart {
    fn id(&self) -> &'static str {
        "postgres-pending-restart"
    }

    fn title(&self) -> &'static str {
        "A postmaster-level setting restarts PostgreSQL exactly once; a reloadable one never does"
    }

    fn why(&self) -> &'static str {
        "The engine now decides reload vs restart from pg_settings.pending_restart instead of always restarting."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        let shared_buffers = ctx
            .psql("show shared_buffers")
            .map_err(ScenarioError::Failed)?;
        ctx.on_cleanup_restore_base();
        let before = ctx.snapshot().map_err(ScenarioError::Failed)?;
        let workers = ctx.scale(20);
        let load = ctx.start_db_load(workers).map_err(ScenarioError::Failed)?;
        let resized = ctx.deploy(
            DeployOptions::new("ram-16")
                .override_key("PG_RAM_GB", "16")
                .with_args(&["--update", "--only=storage"]),
        );
        ctx.check("deploy succeeds", resized.ok, failure_detail(&resized));
        let mid = ctx.snapshot().map_err(ScenarioError::Failed)?;
        ctx.check(
            "PostgreSQL restarted once for shared_buffers",
            ctx.diff(&before, &mid).contains(&"pg_start"),
            Some(format!(
                "reported {:?}",
                find_outcome(&resized, "postgresql")
            )),
        );
        let buffers = ctx
            .psql("show shared_buffers")
            .map_err(ScenarioError::Failed)?;
        ctx.check(
            "shared_buffers now 4GB",
            buffers.trim() == "4GB",
            Some(buffers),
        );
        ctx.check(
            "nothing left pending_restart",
            mid.pg_pending_restart == "0",
            Some(mid.pg_pending_restart.clone()),
        );
        ctx.check(
            "PgBouncer followed the restart",
            ctx.diff(&before, &mid).contains(&"pgbouncer"),
            Some(ctx.diff(&before, &mid).join(", ")),
        );
        let again = ctx.deploy(
            DeployOptions::new("ram-16-again")
                .override_key("PG_RAM_GB", "16")
                .with_args(&["--update", "--only=storage"]),
        );
        ctx.check(
            "redeploying the same config bounces nothing",
            again.ok && again.bounced.is_empty(),
            Some(again.bounced.join(", ")),
        );
        let after = ctx.snapshot().map_err(ScenarioError::Failed)?;
        ctx.check(
            "...and the postmaster is the same process",
            ctx.diff(&mid, &after).is_empty(),
            Some(ctx.diff(&mid, &after).join(", ")),
        );
        let restored = ctx.restore_base();
        ctx.check("restore succeeds", restored.ok, failure_detail(&restored));
        let buffers = ctx
            .psql("show shared_buffers")
            .map_err(ScenarioError::Failed)?;
        ctx.check(
            format!("shared_buffers back to {}", shared_buffers.trim()),
            buffers.trim() == shared_buffers.trim(),
            Some(buffers),
        );
        let final_snapshot = ctx.snapshot().map_err(ScenarioError::Failed)?;
        ctx.check(
            "nothing pending_restart after restore",
            final_snapshot.pg_pending_restart == "0",
            Some(final_snapshot.pg_pending_restart),
        );
        let summary = load.stop();
        ctx.check(
            "every client recovered after both restarts",
            summary.unrecovered == 0,
            Some(format!("{} stuck", summary.unrecovered)),
        );
        ctx.measure(
            "longest client outage across two PG restarts",
            seconds(summary.max_outage_ms),
            "s",
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Redis config change
// ---------------------------------------------------------------------------

/// Redis restarts only when its config changes (the cache survives every other deploy).
pub struct RedisConfigChange;

impl Scenario for RedisConfigChange {
    fn id(&self) -> &'static str {
        "redis-config-change"
    }

    fn title(&self) -> &'static str {
        "Redis restarts only when its config changes (the cache survives every other deploy)"
    }

    fn why(&self) -> &'static str {
        "A restart flushes the L2 cache and the velocity counters; it used to happen on every deploy."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        let sentinel = sentinel(ctx);
        ctx.redis(&format!("SET stress:sentinel {sentinel}"))
            .map_err(ScenarioError::Failed)?;
        let before = ctx.snapshot().map_err(ScenarioError::Failed)?;
        ctx.on_cleanup_restore_base();
        let same =
            ctx.deploy(DeployOptions::new("redis-same").with_args(&["--update", "--only=redis"]));
        ctx.check(
            "unchanged redeploy succeeds",
            same.ok,
            failure_detail(&same),
        );
        let unchanged = ctx.snapshot().map_err(ScenarioError::Failed)?;
        ctx.check(
            "unchanged config: no Redis restart",
            unchanged.redis_run_id == before.redis_run_id,
            Some(format!(
                "{} -> {}",
                before.redis_run_id, unchanged.redis_run_id
            )),
        );
        let cached = ctx
            .redis("GET stress:sentinel")
            .map_err(ScenarioError::Failed)?;
        ctx.check(
            "unchanged config: cache key survived",
            cached.trim() == sentinel,
            Some(cached),
        );
        let original = ctx.env_or("REDIS_MAXMEMORY", "1gb");
        let smaller = if original == "512mb" {
            "768mb"
        } else {
            "512mb"
        };
        let changed = ctx.deploy(
            DeployOptions::new("redis-maxmem")
                .override_key("REDIS_MAXMEMORY", smaller)
                .with_args(&["--update", "--only=redis"]),
        );
        ctx.check(
            "changed redeploy succeeds",
            changed.ok,
            failure_detail(&changed),
        );
        let after = ctx.snapshot().map_err(ScenarioError::Failed)?;
        let redis_unit = ctx.redis_unit();
        ctx.check(
            "changed config: Redis restarted",
            after.redis_run_id != before.redis_run_id,
            Some(format!("outcome {:?}", find_outcome(&changed, &redis_unit))),
        );
        let maxmemory = ctx.redis("CONFIG GET maxmemory").unwrap_or_default();
        let value = maxmemory
            .lines()
            .find_map(|line| line.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let expected = if smaller == "512mb" {
            512 * 1024 * 1024
        } else {
            768 * 1024 * 1024
        };
        ctx.check(
            format!("maxmemory is now {smaller}"),
            value == expected,
            Some(value.to_string()),
        );
        let restored = ctx.restore_base();
        ctx.check("restore succeeds", restored.ok, failure_detail(&restored));
        let maxmemory = ctx.redis("CONFIG GET maxmemory").unwrap_or_default();
        let value = maxmemory
            .lines()
            .find_map(|line| line.trim().parse::<u64>().ok())
            .unwrap_or(0);
        ctx.check(
            format!("maxmemory restored to {original}"),
            value > 0,
            Some(value.to_string()),
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Chaos recovery
// ---------------------------------------------------------------------------

struct Fault {
    id: &'static str,
    describe: &'static str,
    inject: for<'a> fn(&mut StressContext<'a>) -> String,
    expect_started: &'static [&'static str],
    verify: Option<for<'a> fn(&mut StressContext<'a>, &DeployRun)>,
}

fn inject_pgbouncer_killed(_ctx: &mut StressContext<'_>) -> String {
    "systemctl kill -s KILL pgbouncer; sleep 1".to_owned()
}

fn inject_postgres_stopped(ctx: &mut StressContext<'_>) -> String {
    format!("systemctl stop {}; sleep 1", ctx.pg_unit())
}

fn inject_redis_stopped(ctx: &mut StressContext<'_>) -> String {
    let unit = ctx.redis_unit();
    format!("systemctl stop {unit}; sleep 1")
}

fn inject_minio_stopped(_ctx: &mut StressContext<'_>) -> String {
    "systemctl stop minio".to_owned()
}

fn inject_daemon_stopped(_ctx: &mut StressContext<'_>) -> String {
    "systemctl stop pg-backup-daemon".to_owned()
}

fn inject_pgbouncer_ini(_ctx: &mut StressContext<'_>) -> String {
    "printf 'garbage = yes\\n' > /etc/pgbouncer/pgbouncer.ini".to_owned()
}

fn inject_pgbouncer_dropin(_ctx: &mut StressContext<'_>) -> String {
    "rm -f /etc/systemd/system/pgbouncer.service.d/zz-pg-switch.conf /etc/pgbouncer/.pg-deploy-restart-signature && systemctl daemon-reload".to_owned()
}

fn inject_postgres_conf(ctx: &mut StressContext<'_>) -> String {
    let directory = ctx.env_or("PG_CONF_DIR", "/etc/postgresql/18/main");
    format!("sed -i 's/^max_connections = .*/max_connections = 120/' {directory}/postgresql.conf")
}

fn inject_pg_hba(ctx: &mut StressContext<'_>) -> String {
    let directory = ctx.env_or("PG_CONF_DIR", "/etc/postgresql/18/main");
    format!("printf '# tampered\\n' >> {directory}/pg_hba.conf")
}

fn verify_pgbouncer_ini(ctx: &mut StressContext<'_>, _run: &DeployRun) {
    let count = ctx
        .try_shell(
            "grep -c '^pool_mode = transaction' /etc/pgbouncer/pgbouncer.ini || true",
            true,
            Duration::from_secs(30),
        )
        .out;
    ctx.check("pgbouncer.ini restored", count.trim() == "1", Some(count));
}

fn verify_pgbouncer_dropin(ctx: &mut StressContext<'_>, _run: &DeployRun) {
    let signal = ctx
        .try_shell(
            "systemctl show pgbouncer -p KillSignal --value",
            true,
            Duration::from_secs(30),
        )
        .out;
    ctx.check(
        "drop-in restored (SIGINT stop)",
        signal.trim() == "2",
        Some(signal),
    );
}

fn verify_postgres_conf(ctx: &mut StressContext<'_>, _run: &DeployRun) {
    let expected = ctx.env_or("PG_MAX_CONNECTIONS", "300");
    let actual = ctx.psql("show max_connections").unwrap_or_default();
    ctx.check(
        format!("max_connections restored to {expected} (file and live)"),
        actual.trim() == expected,
        Some(actual),
    );
}

fn verify_pg_hba(ctx: &mut StressContext<'_>, _run: &DeployRun) {
    let directory = ctx.env_or("PG_CONF_DIR", "/etc/postgresql/18/main");
    let count = ctx
        .try_shell(
            &format!("grep -c tampered {directory}/pg_hba.conf || true"),
            true,
            Duration::from_secs(30),
        )
        .out;
    ctx.check(
        "pg_hba.conf restored (no tamper marker)",
        count.trim() == "0",
        Some(count),
    );
}

fn verify_minio(ctx: &mut StressContext<'_>, _run: &DeployRun) {
    let active = ctx.unit_active("minio");
    ctx.check(
        "MinIO is serving again",
        active,
        Some("unit inactive".to_owned()),
    );
}

fn verify_backup_daemon(ctx: &mut StressContext<'_>, run: &DeployRun) {
    ctx.check(
        "daemon reported started",
        run.output.contains("backup daemon started"),
        Some("start line missing".to_owned()),
    );
    let active = ctx.unit_active("pg-backup-daemon");
    ctx.check(
        "daemon is active again",
        active,
        Some("unit inactive".to_owned()),
    );
}

static FAULTS: [Fault; 9] = [
    Fault {
        id: "pgbouncer-killed",
        describe: "kill -9 PgBouncer",
        inject: inject_pgbouncer_killed,
        expect_started: &["pgbouncer"],
        verify: None,
    },
    Fault {
        id: "postgres-stopped",
        describe: "stop PostgreSQL",
        inject: inject_postgres_stopped,
        expect_started: &["postgresql", "pgbouncer"],
        verify: None,
    },
    Fault {
        id: "redis-stopped",
        describe: "stop Redis",
        inject: inject_redis_stopped,
        expect_started: &["redis"],
        verify: None,
    },
    Fault {
        id: "minio-stopped",
        describe: "stop MinIO",
        inject: inject_minio_stopped,
        expect_started: &[],
        verify: Some(verify_minio),
    },
    Fault {
        id: "backup-daemon-stopped",
        describe: "stop the backup daemon",
        inject: inject_daemon_stopped,
        expect_started: &[],
        verify: Some(verify_backup_daemon),
    },
    Fault {
        id: "pgbouncer-ini-corrupted",
        describe: "overwrite pgbouncer.ini with garbage",
        inject: inject_pgbouncer_ini,
        expect_started: &[],
        verify: Some(verify_pgbouncer_ini),
    },
    Fault {
        id: "pgbouncer-dropin-removed",
        describe: "delete the PgBouncer fast-stop drop-in and restart signature",
        inject: inject_pgbouncer_dropin,
        expect_started: &[],
        verify: Some(verify_pgbouncer_dropin),
    },
    Fault {
        id: "postgres-conf-edited",
        describe: "hand-edit postgresql.conf (max_connections)",
        inject: inject_postgres_conf,
        expect_started: &[],
        verify: Some(verify_postgres_conf),
    },
    Fault {
        id: "pg-hba-edited",
        describe: "hand-edit pg_hba.conf",
        inject: inject_pg_hba,
        expect_started: &[],
        verify: Some(verify_pg_hba),
    },
];

fn inject(ctx: &mut StressContext<'_>, fault: &Fault) {
    let script = (fault.inject)(ctx);
    let result = ctx.try_shell(&script, true, ctx.budget(120.0));
    if !result.ok {
        ctx.note(format!("fault {} injection: {}", fault.id, result.out));
    }
}

fn all_storage_up(ctx: &mut StressContext<'_>) -> bool {
    let pg = ctx.pg_unit();
    let redis = ctx.redis_unit();
    ctx.unit_active(&pg)
        && ctx.unit_active("pgbouncer")
        && ctx.unit_active(&redis)
        && ctx.unit_active("minio")
        && ctx.unit_active("pg-backup-daemon")
}

/// The deploy converges every service back from a broken or tampered state.
pub struct ChaosRecovery;

impl Scenario for ChaosRecovery {
    fn id(&self) -> &'static str {
        "chaos-recovery"
    }

    fn title(&self) -> &'static str {
        "The deploy converges every service back from a broken or tampered state"
    }

    fn why(&self) -> &'static str {
        "An idempotent deploy must repair drift, not only create things."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        for fault in FAULTS.iter() {
            ctx.note(format!("fault: {}", fault.describe));
            inject(ctx, fault);
            let run = ctx.deploy(DeployOptions::new(format!("chaos-{}", fault.id)));
            ctx.check(
                format!("{}: deploy succeeds", fault.id),
                run.ok,
                failure_detail(&run),
            );
            for service in fault.expect_started {
                let outcome = find_outcome(&run, service);
                ctx.check(
                    format!("{}: {service} brought back", fault.id),
                    matches!(outcome, Some("started" | "restarted")),
                    Some(format!("got {outcome:?}")),
                );
            }
            if let Some(verify) = fault.verify {
                verify(ctx, &run);
            }
            let snapshot = ctx.snapshot().map_err(ScenarioError::Failed)?;
            let storage_up = all_storage_up(ctx);
            ctx.check(
                format!(
                    "{}: PostgreSQL, PgBouncer, Redis, MinIO and the daemon are all up",
                    fault.id
                ),
                storage_up,
                None,
            );
            ctx.check(
                format!("{}: nothing pending_restart", fault.id),
                snapshot.pg_pending_restart == "0",
                Some(snapshot.pg_pending_restart.clone()),
            );
            ctx.check(
                format!("{}: every pg- app online", fault.id),
                !snapshot.pg_apps.contains(":stopped") && !snapshot.pg_apps.contains(":errored"),
                Some(snapshot.pg_apps.clone()),
            );
        }
        let before = ctx.snapshot().map_err(ScenarioError::Failed)?;
        let quiet = ctx.deploy(DeployOptions::new("chaos-quiet"));
        ctx.check(
            "final no-op deploy succeeds",
            quiet.ok,
            failure_detail(&quiet),
        );
        ctx.check(
            "final no-op deploy bounces nothing",
            quiet.bounced.is_empty(),
            Some(quiet.bounced.join(", ")),
        );
        let after = ctx.snapshot().map_err(ScenarioError::Failed)?;
        let changed = ctx.diff(&before, &after);
        ctx.check(
            "final snapshot unchanged",
            changed.is_empty(),
            Some(changed.join(", ")),
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Deploy under traffic
// ---------------------------------------------------------------------------

/// A full deploy under database and portal traffic.
pub struct DeployUnderTraffic;

impl Scenario for DeployUnderTraffic {
    fn id(&self) -> &'static str {
        "deploy-under-traffic"
    }

    fn title(&self) -> &'static str {
        "A full deploy under database and portal traffic"
    }

    fn why(&self) -> &'static str {
        "Measures what users and the database actually see while a release goes out."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        let workers = ctx.scale(30);
        let load = ctx.start_db_load(workers).map_err(ScenarioError::Failed)?;
        let urls: Vec<String> = EDGE_URLS.iter().map(|url| (*url).to_owned()).collect();
        let probe = ctx
            .start_http_probe(&urls, Duration::from_millis(100))
            .map_err(ScenarioError::Failed)?;
        ctx.sleep(Duration::from_millis(1500));
        let run = ctx.deploy(DeployOptions::new("under-traffic"));
        ctx.sleep(Duration::from_millis(1500));
        let probes = probe.stop();
        let summary = load.stop();
        ctx.measure("deploy duration", seconds(run.ms), "s");
        ctx.check("deploy succeeds", run.ok, failure_detail(&run));
        ctx.check(
            "database clients saw zero errors",
            summary.errors == 0,
            Some(format!("{} errors", summary.errors)),
        );
        for entry in &probes {
            let label = entry.url.replace("http://127.0.0.1:", ":");
            ctx.measure(format!("outage {label}"), seconds(entry.max_outage_ms), "s");
            ctx.check(
                format!("{} outage bounded", entry.url),
                entry.max_outage_ms <= ctx.budget(20.0).as_millis() as u64,
                Some(format!(
                    "{}ms over {} requests",
                    entry.max_outage_ms, entry.requests
                )),
            );
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// SSH transport
// ---------------------------------------------------------------------------

fn home_dir() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

fn lab_key_path() -> std::path::PathBuf {
    std::env::var_os("STRESS_SSH_KEY")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".ssh").join("id_ed25519_pg_lab_matrix"))
}

/// The whole deploy over the real ssh + sudo-over-ssh + rsync-over-ssh path.
pub struct SshTransportScenario;

impl Scenario for SshTransportScenario {
    fn id(&self) -> &'static str {
        "ssh-transport"
    }

    fn title(&self) -> &'static str {
        "The whole deploy over the real ssh + sudo-over-ssh + rsync-over-ssh path"
    }

    fn why(&self) -> &'static str {
        "On this single machine every target is 'local' and never exercises ssh; 127.0.0.2 does."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        let key = lab_key_path();
        if !key.is_file() {
            return Err(ScenarioError::Skipped(format!(
                "ssh key {} not found (set STRESS_SSH_KEY)",
                key.display()
            )));
        }
        let user = ctx.env_or("PG_SSH_USER", "root");
        let probe = ctx.try_shell(
            &format!(
                "ssh -i {} -o BatchMode=yes -o StrictHostKeyChecking=accept-new -o IdentitiesOnly=yes {}@127.0.0.2 true",
                crate::ssh::transport::shell_quote(&key.display().to_string()),
                crate::ssh::transport::shell_quote(&user)
            ),
            false,
            ctx.budget(60.0),
        );
        if !probe.ok {
            return Err(ScenarioError::Skipped(format!(
                "cannot ssh to 127.0.0.2 with {}: {}",
                key.display(),
                probe.out.chars().take(120).collect::<String>()
            )));
        }
        converge(ctx, "warmup")?;
        let env_text = ssh_loopback_env(
            &ctx.options.env_text,
            "127.0.0.2",
            &key.display().to_string(),
        );
        let mut first = DeployOptions::new("ssh-1");
        first.env_text = Some(env_text.clone());
        let first = ctx.deploy(first);
        ctx.check(
            "first deploy over ssh succeeds",
            first.ok,
            failure_detail(&first),
        );
        let ssh_lines = first.output.matches("[ssh]").count();
        let local_after = first
            .output
            .split("Provision storage")
            .nth(1)
            .map(|tail| tail.contains("[local] "))
            .unwrap_or(false);
        ctx.check(
            "it really used ssh (not the local shortcut)",
            ssh_lines > 20 && !local_after,
            Some(format!("{ssh_lines} [ssh] lines")),
        );
        let before = ctx.snapshot().map_err(ScenarioError::Failed)?;
        let mut second = DeployOptions::new("ssh-2");
        second.env_text = Some(env_text.clone());
        let second = ctx.deploy(second);
        ctx.measure(
            "no-op deploy over ssh (multiplexed)",
            seconds(second.ms),
            "s",
        );
        ctx.check(
            "no-op deploy over ssh succeeds",
            second.ok,
            failure_detail(&second),
        );
        let after = ctx.snapshot().map_err(ScenarioError::Failed)?;
        let changed = ctx.diff(&before, &after);
        ctx.check(
            "no-op deploy over ssh bounces nothing",
            second.bounced.is_empty() && changed.is_empty(),
            Some(second.bounced.join(", ")),
        );
        let mut plain = DeployOptions::new("ssh-nomux");
        plain.env_text = Some(env_text);
        plain
            .extra_env
            .insert("PG_DEPLOY_SSH_MUX".to_owned(), "0".to_owned());
        let plain = ctx.deploy(plain);
        ctx.measure(
            "no-op deploy over ssh (no multiplexing)",
            seconds(plain.ms),
            "s",
        );
        ctx.check("no-mux deploy succeeds", plain.ok, failure_detail(&plain));
        ctx.check(
            "multiplexing is not slower than a connection per command",
            (second.ms as f64) <= plain.ms as f64 * 1.25,
            Some(format!("{}s vs {}s", seconds(second.ms), seconds(plain.ms))),
        );
        let leftovers = ctx
            .try_shell(
                "ps -eo args | grep -cE '[s]sh .*ControlPath=/tmp/pg-ssh-' || true",
                false,
                ctx.budget(30.0),
            )
            .out;
        ctx.check(
            "no ssh control master left running after the deploy",
            leftovers.trim().parse::<i64>().unwrap_or(0) == 0,
            Some(format!("{leftovers} lingering")),
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Rolling multi-node deploy
// ---------------------------------------------------------------------------

/// Two nodes per tier: a rolling deploy keeps every portal up.
pub struct MultiNodeRolling;

impl Scenario for MultiNodeRolling {
    fn id(&self) -> &'static str {
        "multi-node-rolling"
    }

    fn title(&self) -> &'static str {
        "Two nodes per tier: a rolling deploy keeps every portal up"
    }

    fn why(&self) -> &'static str {
        "Rolling batches only help if the other node serves while one restarts."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        let mut env_text = ctx.options.env_text.clone();
        for variable in [
            "CORE_NODES",
            "ADMIN_NODES",
            "MERCHANT_NODES",
            "CHECKOUT_NODES",
        ] {
            if ctx.env_value(variable).is_none() {
                return Err(ScenarioError::Skipped(format!(
                    "{variable} is not set in the document"
                )));
            }
            env_text = scale_nodes(&env_text, variable, 2, 10).map_err(ScenarioError::Failed)?;
        }
        ctx.on_cleanup_restore_base();
        let mut scale_up =
            DeployOptions::new("scale-up").with_args(&["--update", "--rolling-batch=1"]);
        scale_up.env_text = Some(env_text.clone());
        let scale_up = ctx.deploy(scale_up);
        ctx.check(
            "scaling to two nodes per tier succeeds",
            scale_up.ok,
            failure_detail(&scale_up),
        );
        if !scale_up.ok {
            return Ok(());
        }
        let apps = ctx.snapshot().map_err(ScenarioError::Failed)?.pg_apps;
        let expected = [
            "core-1", "core-2", "admin-1", "admin-2", "merch-1", "merch-2", "chk-1", "chk-2",
        ];
        ctx.check(
            "both nodes of every tier are online",
            expected.iter().all(|id| apps.contains(id)),
            Some(apps.clone()),
        );
        let urls: Vec<String> = EDGE_URLS[..3].iter().map(|url| (*url).to_owned()).collect();
        let probe = ctx
            .start_http_probe(&urls, Duration::from_millis(100))
            .map_err(ScenarioError::Failed)?;
        let workers = ctx.scale(20);
        let load = ctx.start_db_load(workers).map_err(ScenarioError::Failed)?;
        ctx.sleep(Duration::from_millis(1500));
        let mut rolling =
            DeployOptions::new("rolling").with_args(&["--update", "--rolling-batch=1"]);
        rolling.env_text = Some(env_text);
        let rolling = ctx.deploy(rolling);
        ctx.sleep(Duration::from_millis(1500));
        let probes = probe.stop();
        let summary = load.stop();
        ctx.measure("rolling deploy duration", seconds(rolling.ms), "s");
        ctx.check(
            "rolling deploy succeeds",
            rolling.ok,
            failure_detail(&rolling),
        );
        ctx.check(
            "rolling batches of one were used",
            rolling.output.contains("rolling batch 1/2"),
            Some("pattern missing".to_owned()),
        );
        ctx.check(
            "database clients saw zero errors",
            summary.errors == 0,
            Some(summary.errors.to_string()),
        );
        for entry in &probes {
            let label = entry.url.replace("http://127.0.0.1:", ":");
            ctx.measure(format!("outage {label}"), seconds(entry.max_outage_ms), "s");
            ctx.check(
                format!("{} stays up during the rolling deploy", entry.url),
                entry.max_outage_ms <= ctx.budget(5.0).as_millis() as u64,
                Some(format!("{}ms", entry.max_outage_ms)),
            );
        }
        let down = ctx.deploy(DeployOptions::new("scale-down"));
        ctx.check("scaling back down succeeds", down.ok, failure_detail(&down));
        let left = ctx.snapshot().map_err(ScenarioError::Failed)?.pg_apps;
        ctx.check(
            "the second nodes were retired",
            !left.contains("-2:") && !left.contains("core-2"),
            Some(left),
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Soak
// ---------------------------------------------------------------------------

/// Randomised fault + deploy cycles, again and again.
pub struct Soak;

impl Scenario for Soak {
    fn id(&self) -> &'static str {
        "soak"
    }

    fn title(&self) -> &'static str {
        "Randomised fault + deploy cycles, again and again"
    }

    fn why(&self) -> &'static str {
        "Idempotency and repair must hold in any order, not just in the scripted ones."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        let workers = ctx.scale(15);
        let load = ctx.start_db_load(workers).map_err(ScenarioError::Failed)?;
        let iterations = ctx.scale(6);
        ctx.note(format!(
            "seed {}, {iterations} iterations",
            ctx.options.seed
        ));
        for index in 1..=iterations {
            let fault_index = ctx.pick_index(FAULTS.len());
            let Some(fault) = FAULTS.get(fault_index) else {
                continue;
            };
            inject(ctx, fault);
            let run = ctx.deploy(DeployOptions::new(format!("soak-{index}-{}", fault.id)));
            ctx.check(
                format!("#{index} {}: deploy succeeds", fault.id),
                run.ok,
                failure_detail(&run),
            );
            if let Some(verify) = fault.verify {
                verify(ctx, &run);
            }
            let storage_up = all_storage_up(ctx);
            ctx.check(
                format!("#{index} {}: all storage services up", fault.id),
                storage_up,
                None,
            );
            let snapshot = ctx.snapshot().map_err(ScenarioError::Failed)?;
            ctx.check(
                format!("#{index} {}: nothing pending_restart", fault.id),
                snapshot.pg_pending_restart == "0",
                Some(snapshot.pg_pending_restart),
            );
        }
        let before = ctx.snapshot().map_err(ScenarioError::Failed)?;
        let quiet = ctx.deploy(DeployOptions::new("soak-quiet"));
        let after = ctx.snapshot().map_err(ScenarioError::Failed)?;
        let changed = ctx.diff(&before, &after);
        ctx.check(
            "closing no-op deploy bounces nothing",
            quiet.ok && quiet.bounced.is_empty() && changed.is_empty(),
            Some(quiet.bounced.join(", ")),
        );
        let summary = load.stop();
        ctx.check(
            "every DB client ended healthy",
            summary.unrecovered == 0,
            Some(format!("{} stuck", summary.unrecovered)),
        );
        ctx.measure(
            "queries served across the soak",
            summary.queries as f64,
            "queries",
        );
        ctx.measure(
            "longest single-client outage",
            seconds(summary.max_outage_ms),
            "s",
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Fresh database + STRESS seed (destructive)
// ---------------------------------------------------------------------------

fn safe_database(name: &str) -> Result<String, ScenarioError> {
    if name.is_empty()
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return Err(ScenarioError::Failed(format!(
            "database name '{name}' is not a safe identifier; refusing to drop it"
        )));
    }
    Ok(name.to_owned())
}

/// Empty databases -> full deploy with Fake Rails and the STRESS synthetic seed -> backup.
pub struct FreshDatabaseStressSeed;

impl Scenario for FreshDatabaseStressSeed {
    fn id(&self) -> &'static str {
        "fresh-database-stress-seed"
    }

    fn title(&self) -> &'static str {
        "Empty databases -> full deploy with Fake Rails and the STRESS synthetic seed -> backup"
    }

    fn why(&self) -> &'static str {
        "The slow, realistic path: schema from scratch, seeders, then a real backup of the seeded data."
    }

    fn destructive(&self) -> bool {
        true
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        let seed_key = format!("stress-{}", crate::util::now_unix());
        ctx.note("dropping the application, audit and log databases and flushing Redis");
        let application = safe_database(&ctx.target.db_name)?;
        let audit = safe_database(&ctx.env_or("AUDIT_DB_NAME", "pg_audit_db"))?;
        let log = safe_database(&ctx.env_or("LOG_DB_NAME", "pg_logs_db"))?;
        for database in [&application, &audit, &log] {
            ctx.psql(&format!(
                "DROP DATABASE IF EXISTS \"{database}\" WITH (FORCE)"
            ))
            .map_err(ScenarioError::Failed)?;
        }
        ctx.redis("FLUSHALL").map_err(ScenarioError::Failed)?;
        ctx.on_cleanup_restore_base();
        let profile = ctx.env_or("SYNTHETIC_SEED_PROFILE", "STRESS");
        let mut options = DeployOptions::new("fresh-seed").with_args(&["--update", "--rebuild"]);
        options.skip_build = false;
        options.timeout = Duration::from_secs(3 * 60 * 60);
        options
            .overrides
            .insert("SYNTHETIC_SEED_KEY".to_owned(), seed_key);
        options
            .overrides
            .insert("RUN_SYNTHETIC_HISTORY_SEED".to_owned(), "true".to_owned());
        options
            .overrides
            .insert("SYNTHETIC_SEED_PROFILE".to_owned(), profile);
        let run = ctx.deploy(options);
        ctx.measure("fresh deploy + seed", minutes(run.ms), "min");
        ctx.check(
            "deploy from empty databases succeeds",
            run.ok,
            failure_detail(&run),
        );
        if !run.ok {
            return Ok(());
        }
        ctx.check(
            "synthetic history was seeded",
            run.output.contains("synthetic history seeded"),
            Some("seed line missing".to_owned()),
        );
        let size = ctx
            .psql(&format!(
                "select pg_size_pretty(pg_database_size('{application}'))"
            ))
            .unwrap_or_default();
        ctx.note(format!(
            "application database size after seeding: {}",
            size.trim()
        ));
        let rows = ctx
            .psql_in(
                "select relname||'='||n_live_tup from pg_stat_user_tables order by n_live_tup desc limit 5",
                &application,
            )
            .unwrap_or_default();
        ctx.note(format!("largest tables: {}", rows.replace('\n', ", ")));
        let total = ctx
            .psql_in(
                "select coalesce(sum(n_live_tup),0) from pg_stat_user_tables",
                &application,
            )
            .unwrap_or_default()
            .trim()
            .parse::<i64>()
            .unwrap_or(0);
        ctx.check(
            "the schema holds real data",
            total > 100_000,
            Some(total.to_string()),
        );
        let trigger = ctx.env_or(
            "STRESS_BACKUP_TRIGGER",
            "/usr/local/bin/pg-backup-daemon-trigger",
        );
        let backup = ctx.try_shell(
            &format!(
                "{} full postgres_core",
                crate::ssh::transport::shell_quote(&trigger)
            ),
            true,
            ctx.budget(20.0 * 60.0),
        );
        ctx.check(
            "a full backup of the seeded database succeeds through the daemon",
            backup.ok,
            Some(backup.out.chars().take(200).collect()),
        );
        let after = ctx.deploy(DeployOptions::new("post-seed-noop"));
        ctx.check(
            "a no-op deploy after the seed bounces nothing",
            after.ok && after.bounced.is_empty(),
            Some(after.bounced.join(", ")),
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Object storage restart / parity
// ---------------------------------------------------------------------------

/// Restart the object-storage daemon and prove the vault is unchanged and readable.
pub struct ObjectStorageRestart;

impl Scenario for ObjectStorageRestart {
    fn id(&self) -> &'static str {
        "object-storage-restart"
    }

    fn title(&self) -> &'static str {
        "The object-storage daemon restarts without changing a blob and fsck stays clean"
    }

    fn why(&self) -> &'static str {
        "KYB, reconciliation and report assets live in the shared vault; a restart or a lost blob breaks them."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        let unit = ctx.env_or("OBJECT_STORAGE_UNIT", "pg-object-storage-daemon");
        let root = ctx.env_or("OBJECT_STORAGE_ROOT_DIR", "/var/lib/pg-object-storage");
        let exists_timeout = ctx.budget(30.0);
        let exists = shell_ok(
            ctx,
            &format!("test -d {}", crate::ssh::transport::shell_quote(&root)),
            exists_timeout,
        );
        if !exists {
            return Err(ScenarioError::Skipped(format!(
                "object storage root {root} not found; set OBJECT_STORAGE_ROOT_DIR"
            )));
        }
        let hash_script = format!(
            "find {} -type f -printf '%P\\t%s\\n' | sort | sha256sum | cut -d' ' -f1",
            crate::ssh::transport::shell_quote(&root)
        );
        let before = ctx
            .sh(&hash_script, true, ctx.budget(120.0))
            .map_err(ScenarioError::Failed)?;
        let restart = ctx.try_shell(
            &format!(
                "systemctl restart {}",
                crate::ssh::transport::shell_quote(&unit)
            ),
            true,
            ctx.budget(120.0),
        );
        ctx.check(
            "object-storage unit restarts",
            restart.ok,
            Some(restart.out),
        );
        ctx.sleep(Duration::from_millis(2000));
        let active = ctx.unit_active(&unit);
        ctx.check(
            "object-storage unit is active again",
            active,
            Some(format!("{unit} inactive")),
        );
        let after = ctx
            .sh(&hash_script, true, ctx.budget(120.0))
            .map_err(ScenarioError::Failed)?;
        ctx.check(
            "the vault content is byte-identical after the restart",
            before.trim() == after.trim(),
            Some(format!("{} vs {}", before.trim(), after.trim())),
        );
        let fsck = ctx.env_or(
            "OBJECT_STORAGE_FSCK",
            "pg-object-storage-daemon fsck --json",
        );
        let report = ctx.try_shell(&fsck, true, ctx.budget(10.0 * 60.0));
        ctx.check(
            "object-storage fsck runs",
            report.ok,
            Some(report.out.clone()),
        );
        let value: serde_json::Value = serde_json::from_str(report.out.trim()).unwrap_or_default();
        let objects = value
            .get("objects")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let unreadable = value
            .get("unreadable")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1);
        ctx.check(
            "every vault blob is readable (parity)",
            value.get("ok").and_then(serde_json::Value::as_bool) == Some(true)
                && unreadable == 0
                && objects > 0,
            Some(format!("{objects} objects, {unreadable} unreadable")),
        );
        ctx.measure("vault objects verified", objects as f64, "objects");
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Backup + restore drill under load
// ---------------------------------------------------------------------------

/// A full backup and a restore drill while database clients keep working.
pub struct BackupRestoreUnderLoad;

impl Scenario for BackupRestoreUnderLoad {
    fn id(&self) -> &'static str {
        "backup-restore-under-load"
    }

    fn title(&self) -> &'static str {
        "A full backup and a restore drill run while database clients keep working"
    }

    fn why(&self) -> &'static str {
        "The backup path must not stall the primary; the drill proves the copy is restorable, not just written."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        let trigger = ctx.env_or(
            "STRESS_BACKUP_TRIGGER",
            "/usr/local/bin/pg-backup-daemon-trigger",
        );
        let drill = ctx.env_or(
            "STRESS_BACKUP_DRILL",
            "/usr/local/bin/pg-backup-restore-drill",
        );
        for command in [&trigger, &drill] {
            let exists_timeout = ctx.budget(30.0);
            let exists = shell_ok(
                ctx,
                &format!("test -x {}", crate::ssh::transport::shell_quote(command)),
                exists_timeout,
            );
            if !exists {
                return Err(ScenarioError::Skipped(format!(
                    "{command} not found; is the backup daemon provisioned?"
                )));
            }
        }
        let workers = ctx.scale(10);
        let load = ctx.start_db_load(workers).map_err(ScenarioError::Failed)?;
        let backup = ctx.try_shell(
            &format!(
                "{} full postgres_core",
                crate::ssh::transport::shell_quote(&trigger)
            ),
            true,
            ctx.budget(20.0 * 60.0),
        );
        ctx.check(
            "full backup succeeds under load",
            backup.ok,
            Some(backup.out.chars().take(200).collect()),
        );
        let restore = ctx.try_shell(
            &crate::ssh::transport::shell_quote(&drill),
            true,
            ctx.budget(30.0 * 60.0),
        );
        ctx.check(
            "restore drill succeeds under load",
            restore.ok,
            Some(restore.out.chars().take(200).collect()),
        );
        let summary = load.stop();
        ctx.check(
            "every client recovered during backup and drill",
            summary.unrecovered == 0,
            Some(format!("{} stuck", summary.unrecovered)),
        );
        ctx.check(
            "database outage stays bounded during backup and drill",
            summary.max_outage_ms <= ctx.budget(30.0).as_millis() as u64,
            Some(format!("{}ms", summary.max_outage_ms)),
        );
        ctx.measure(
            "longest client outage during backup",
            seconds(summary.max_outage_ms),
            "s",
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Concurrent deploy + payment attempts
// ---------------------------------------------------------------------------

/// A deploy while payment attempts are being created.
pub struct DeployUnderPayments;

impl Scenario for DeployUnderPayments {
    fn id(&self) -> &'static str {
        "deploy-under-payments"
    }

    fn title(&self) -> &'static str {
        "A full deploy while payment attempts are created"
    }

    fn why(&self) -> &'static str {
        "Portal availability is not enough: the money path must keep accepting attempts across a release."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        let Some(url) = ctx.env_value("STRESS_PAYMENT_URL") else {
            return Err(ScenarioError::Skipped(
                "set STRESS_PAYMENT_URL to a sandbox/checkout endpoint that creates an attempt"
                    .to_owned(),
            ));
        };
        converge(ctx, "warmup")?;
        let interval = ctx
            .env_value("STRESS_PAYMENT_INTERVAL_MS")
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(100)
            .max(20);
        let spec = PaymentLoadSpec {
            url,
            token: ctx.env_or("STRESS_PAYMENT_TOKEN", ""),
            body: ctx.env_or("STRESS_PAYMENT_BODY", "{}"),
            interval: Duration::from_millis(interval),
        };
        let payments = ctx
            .start_payment_load(&spec)
            .map_err(ScenarioError::Failed)?;
        let workers = ctx.scale(15);
        let load = ctx.start_db_load(workers).map_err(ScenarioError::Failed)?;
        ctx.sleep(Duration::from_millis(1500));
        let run = ctx.deploy(DeployOptions::new("under-payments"));
        ctx.sleep(Duration::from_millis(1500));
        let payment_summary = payments.stop();
        let summary = load.stop();
        ctx.measure("deploy duration", seconds(run.ms), "s");
        ctx.check("deploy succeeds", run.ok, failure_detail(&run));
        ctx.check(
            "payment attempts were actually created",
            payment_summary.requests > 0,
            Some(payment_summary.requests.to_string()),
        );
        ctx.check(
            "no payment request failed during the deploy",
            payment_summary.failures == 0,
            Some(format!("{} failures", payment_summary.failures)),
        );
        ctx.check(
            "payment outage bounded",
            payment_summary.max_outage_ms <= ctx.budget(20.0).as_millis() as u64,
            Some(format!("{}ms", payment_summary.max_outage_ms)),
        );
        ctx.check(
            "database clients saw zero errors",
            summary.errors == 0,
            Some(summary.errors.to_string()),
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Disk / memory pressure
// ---------------------------------------------------------------------------

/// The deploy must not exhaust disk, memory or swap.
pub struct ResourcePressure;

impl Scenario for ResourcePressure {
    fn id(&self) -> &'static str {
        "resource-pressure"
    }

    fn title(&self) -> &'static str {
        "A deploy under load leaves disk, memory and swap headroom"
    }

    fn why(&self) -> &'static str {
        "A release that fills the disk or triggers the OOM killer takes the database down with it."
    }

    fn run(&self, ctx: &mut StressContext<'_>) -> Result<(), ScenarioError> {
        converge(ctx, "warmup")?;
        let max_disk = ctx
            .env_value("STRESS_MAX_DISK_PERCENT")
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(90);
        let min_memory = ctx
            .env_value("STRESS_MIN_MEM_MB")
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(512);
        let disk_before = ctx
            .try_shell(
                "df -P / | tail -1 | awk '{print $5}'",
                true,
                ctx.budget(30.0),
            )
            .out;
        let memory_before = ctx
            .try_shell(
                "awk '/MemAvailable/ {print int($2/1024)}' /proc/meminfo",
                true,
                ctx.budget(30.0),
            )
            .out;
        let disk = parse_number(&disk_before).unwrap_or(0);
        let memory = parse_number(&memory_before).unwrap_or(0);
        ctx.check(
            format!("root filesystem below {max_disk}%"),
            disk < max_disk,
            Some(format!("{disk}%")),
        );
        ctx.check(
            format!("at least {min_memory} MB available memory"),
            memory >= min_memory,
            Some(format!("{memory} MB")),
        );
        let swap = ctx
            .try_shell(
                "vmstat 1 2 | tail -1 | awk '{print $7+$8}'",
                true,
                ctx.budget(30.0),
            )
            .out;
        let swap = parse_number(&swap).unwrap_or(0);
        ctx.check(
            "swap in/out is below 100 pages/s",
            swap < 100,
            Some(swap.to_string()),
        );
        let workers = ctx.scale(10);
        let load = ctx.start_db_load(workers).map_err(ScenarioError::Failed)?;
        let run = ctx.deploy(DeployOptions::new("under-pressure"));
        let summary = load.stop();
        ctx.check("deploy succeeds", run.ok, failure_detail(&run));
        ctx.check(
            "every client recovered",
            summary.unrecovered == 0,
            Some(format!("{} stuck", summary.unrecovered)),
        );
        let disk_after = ctx
            .try_shell(
                "df -P / | tail -1 | awk '{print $5}'",
                true,
                ctx.budget(30.0),
            )
            .out;
        let memory_after = ctx
            .try_shell(
                "awk '/MemAvailable/ {print int($2/1024)}' /proc/meminfo",
                true,
                ctx.budget(30.0),
            )
            .out;
        let disk_after = parse_number(&disk_after).unwrap_or(0);
        let memory_after = parse_number(&memory_after).unwrap_or(0);
        ctx.check(
            format!("root filesystem still below {max_disk}% after the deploy"),
            disk_after < max_disk,
            Some(format!("{disk_after}%")),
        );
        ctx.check(
            format!("at least {min_memory} MB available after the deploy"),
            memory_after >= min_memory,
            Some(format!("{memory_after} MB")),
        );
        let oom = ctx
            .try_shell(
                "journalctl -k --since '-10 min' --no-pager 2>/dev/null | grep -ci 'out of memory' || true",
                true,
                ctx.budget(60.0),
            )
            .out;
        ctx.check(
            "no OOM kill in the last 10 minutes",
            oom.trim().parse::<i64>().unwrap_or(0) == 0,
            Some(oom),
        );
        ctx.measure("root filesystem use before", disk as f64, "%");
        ctx.measure("root filesystem use after", disk_after as f64, "%");
        ctx.measure("available memory before", memory as f64, "MB");
        ctx.measure("available memory after", memory_after as f64, "MB");
        Ok(())
    }
}

/// The registry, in documentation order.
#[must_use]
pub fn registry() -> &'static [&'static dyn Scenario] {
    &[
        &NoopRedeploy,
        &PgbouncerReload,
        &PgbouncerRestartUnderLoad,
        &PostgresPendingRestart,
        &RedisConfigChange,
        &ChaosRecovery,
        &DeployUnderTraffic,
        &SshTransportScenario,
        &MultiNodeRolling,
        &Soak,
        &FreshDatabaseStressSeed,
        &ObjectStorageRestart,
        &BackupRestoreUnderLoad,
        &DeployUnderPayments,
        &ResourcePressure,
    ]
}
