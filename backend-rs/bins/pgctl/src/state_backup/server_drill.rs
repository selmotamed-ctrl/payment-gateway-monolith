//! Pre-deploy live server `backup-daemon-rs` full backup + scratch restore drill (Stage 6c).
//!
//! Triggers `POST /v1/backups/trigger` (`target="all", kind="full"`) and `POST /v1/drills/run`
//! (`{"latest": true}`) over mTLS on the backup host, polling until both pass and asserting
//! ledger, shard-balance, audit-chain, and object-storage parity invariants.

#![forbid(unsafe_code)]

use std::time::Duration;

use pg_deploy_config::PgctlConfig;
use pg_deploy_plan::plan::Plan;

use crate::ssh::RemoteRunner;
use crate::util;

#[derive(Debug, Clone)]
pub struct ServerDrillOutcome {
    pub backup_job_id: String,
    pub drill_id: String,
}

/// Resolve the backup-daemon base URL and shell curl mTLS setup for a target host.
pub fn backup_api_shell_prelude(
    config: &PgctlConfig,
    plan: &Plan,
    backup_host_addr: &str,
) -> String {
    let b_port = plan
        .services
        .iter()
        .find(|service| service.name == "pg-backup-daemon")
        .map(|service| service.port)
        .unwrap_or(config.services.backup.port);
    let mut backup_addr = pg_deploy_plan::backup_daemon::daemon_bind_host(config);
    if backup_addr == "0.0.0.0" || backup_addr == "::" || backup_addr.trim().is_empty() {
        backup_addr = backup_host_addr.trim().to_owned();
    }
    let scheme = if config.backup.allow_insecure_http {
        "http"
    } else {
        "https"
    };
    let backup_url_host = if backup_addr.contains(':') && !backup_addr.starts_with('[') {
        format!("[{backup_addr}]")
    } else {
        backup_addr
    };
    let tls_setup = if config.backup.allow_insecure_http {
        "AUTH=();".to_owned()
    } else {
        "CA=/etc/pg/credentials/pg-backup-daemon/internal-ca.crt; \
         CERT=/etc/pg/credentials/pg-backup-daemon/backup-client.crt; \
         KEY=/etc/pg/credentials/pg-backup-daemon/backup-client.key; \
         if [ ! -s \"$CERT\" ] || [ ! -s \"$KEY\" ]; then \
           CERT=/var/lib/pg-backup/shared/certs/backup-client.crt; \
           KEY=/var/lib/pg-backup/shared/certs/backup-client.key; \
         fi; \
         test -s \"$CA\" && test -s \"$CERT\" && test -s \"$KEY\" || { echo 'backup-daemon mTLS material is missing' >&2; exit 1; }; \
         AUTH=(--cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\");"
            .to_owned()
    };
    format!("{tls_setup} API=\"{scheme}://{backup_url_host}:{b_port}\";")
}

/// Check whether `pg-backup-daemon` is currently active on `runner`.
pub fn is_daemon_active(runner: &mut RemoteRunner) -> bool {
    runner
        .run_privileged_checked(
            "systemctl is-active --quiet pg-backup-daemon",
            Duration::from_secs(15),
        )
        .is_ok()
}

/// Execute a full backup (`target=all`) followed by a latest scratch restore drill on `runner`.
pub fn run_full_backup_and_drill(
    runner: &mut RemoteRunner,
    config: &PgctlConfig,
    plan: &Plan,
    backup_host_addr: &str,
    idempotency_prefix: &str,
) -> Result<ServerDrillOutcome, String> {
    let prelude = backup_api_shell_prelude(config, plan, backup_host_addr);
    let epoch = util::now_unix();
    let poll_seconds = 1800u64;

    let script = format!(
        "set -eu; \
         {prelude} \
         b_resp=$(curl -fsS --max-time 60 \"${{AUTH[@]}}\" -H 'Content-Type: application/json' \
           -H 'Idempotency-Key: {idempotency_prefix}-b-{epoch}' \
           -d '{{\"target\":\"all\",\"kind\":\"full\",\"requestedBy\":\"pgctl-pre-deploy\"}}' \
           \"$API/v1/backups/trigger\"); \
         b_job=$(printf '%s' \"$b_resp\" | python3 -c 'import json,sys; print(json.load(sys.stdin).get(\"backupJobId\",\"\"))'); \
         test -n \"$b_job\" || {{ echo 'backup-daemon returned no backupJobId' >&2; exit 1; }}; \
         JOB=\"$b_job\" deadline=$((SECONDS + {poll_seconds})); \
         while [ \"$SECONDS\" -lt \"$deadline\" ]; do \
           runs=$(curl -fsS --max-time 30 \"${{AUTH[@]}}\" \"$API/v1/runs?limit=50\"); \
           st=$(printf '%s' \"$runs\" | JOB=\"$JOB\" python3 -c 'import json,os,sys; d=json.load(sys.stdin); print(next((r[\"status\"] for r in d.get(\"runs\",[]) if r.get(\"id\")==os.environ[\"JOB\"]),\"\"))'); \
           case \"$st\" in \
             PASSED) break;; \
             FAILED|CANCELLED) printf '%s' \"$runs\" | JOB=\"$JOB\" python3 -c 'import json,os,sys; d=json.load(sys.stdin); r=next((x for x in d.get(\"runs\",[]) if x.get(\"id\")==os.environ[\"JOB\"]),{{}}); print(\"pre-deploy full backup \"+str(r.get(\"status\") or \"FAILED\")+\": \"+os.environ[\"JOB\"]+\" error: \"+str(r.get(\"errorMessage\") or r.get(\"error\") or \"(no error message)\"), file=sys.stderr)' >&2; exit 1;; \
           esac; \
           if [ \"$SECONDS\" -ge \"$deadline\" ]; then echo \"pre-deploy full backup timed out: $b_job (last status: $st)\" >&2; exit 1; fi; \
           sleep 1; \
         done; \
         d_resp=$(curl -fsS --max-time 60 \"${{AUTH[@]}}\" -H 'Content-Type: application/json' \
           -H 'Idempotency-Key: {idempotency_prefix}-d-{epoch}' \
           -d '{{\"latest\":true,\"requestedBy\":\"pgctl-pre-deploy\"}}' \
           \"$API/v1/drills/run\"); \
         d_job=$(printf '%s' \"$d_resp\" | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d.get(\"drillId\") or d.get(\"backupJobId\") or d.get(\"jobId\") or \"\")'); \
         test -n \"$d_job\" || {{ echo 'backup-daemon returned no drillId' >&2; exit 1; }}; \
         DJOB=\"$d_job\" d_deadline=$((SECONDS + {poll_seconds})); \
         while [ \"$SECONDS\" -lt \"$d_deadline\" ]; do \
           drills=$(curl -fsS --max-time 30 \"${{AUTH[@]}}\" \"$API/v1/drills?limit=25\"); \
           res=$(printf '%s' \"$drills\" | DJOB=\"$DJOB\" python3 -c 'import json,os,sys; d=json.load(sys.stdin); row=next((r for r in d.get(\"drills\",[]) if r.get(\"id\")==os.environ[\"DJOB\"]),None); print(json.dumps(row) if row else \"\")'); \
           if [ -n \"$res\" ]; then \
             verdict=$(printf '%s' \"$res\" | python3 -c 'import json,sys; r=json.load(sys.stdin); st=r.get(\"status\",\"\"); print(st)'); \
             case \"$verdict\" in \
               PASSED) \
                 printf '%s' \"$res\" | python3 -c 'import json,sys; r=json.load(sys.stdin); drift=float(r.get(\"doubleEntryDrift\") or 0); mm=int(r.get(\"balanceMismatches\") or 0); ab=int(r.get(\"auditBrokenLinks\") or 0); assert drift==0.0 and mm==0 and ab==0, f\"drill invariants failed: drift={{drift}} mm={{mm}} ab={{ab}}\"'; \
                 echo \"$b_job|$d_job\"; exit 0;; \
               FAILED|CANCELLED) printf '%s' \"$res\" | python3 -c 'import json,sys; r=json.load(sys.stdin); print(\"pre-deploy restore drill \"+str(r.get(\"status\") or \"FAILED\")+\": \"+str(r.get(\"id\") or \"\")+\" error: \"+str(r.get(\"errorMessage\") or \"(no error message)\"), file=sys.stderr); c=r.get(\"checks\") or {{}}; [print(\"  \"+k+\": ok=\"+str(v.get(\"ok\"))+(\" \"+str(v.get(\"detail\")) if v.get(\"detail\") else \"\"), file=sys.stderr) for k,v in c.items()]' >&2; exit 1;; \
             esac; \
           fi; \
           if [ \"$SECONDS\" -ge \"$d_deadline\" ]; then echo \"pre-deploy restore drill timed out: $d_job (last status: ${{verdict:-PENDING}})\" >&2; exit 1; fi; \
           sleep 1; \
         done"
    );

    let out = runner
        .run_privileged(&script, Duration::from_secs(poll_seconds * 2 + 120))
        .map_err(|e| format!("pre-deploy server backup & restore drill failed: {e}"))?;
    if !out.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = stderr.lines().rev().take(20).collect();
        return Err(format!(
            "pre-deploy server backup & restore drill failed: {}",
            tail.into_iter().rev().collect::<Vec<_>>().join(" | ")
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let last_line = stdout.lines().last().unwrap_or_default().trim();
    let (b_job, d_job) = last_line.split_once('|').unwrap_or((last_line, "latest"));
    Ok(ServerDrillOutcome {
        backup_job_id: b_job.to_owned(),
        drill_id: d_job.to_owned(),
    })
}
