//! Postgres advisory leader election.
//!
//! Port of `core-back/lib/storageEngine/leaderElection.ts`. A worker lock key is
//! `hashtextextended('pgw:worker:' || name, 0)`: the TS `PgAdvisoryLeaderElection` prefixes the
//! caller's `worker:<name>` key with its default `pgw` namespace, so TS and Rust contend on the
//! same lock while both run. The session endpoint must be a direct/session-pooled connection,
//! never PgBouncer's transaction pool (GAP-012).

#![forbid(unsafe_code)]

/// Namespace of the TS `PgAdvisoryLeaderElection` (`options.namespace ?? "pgw"`).
pub const LEADER_LOCK_NAMESPACE: &str = "pgw";
/// Prefix every worker lock key carries (namespace + the TS `worker:` leader key).
pub const LEADER_LOCK_PREFIX: &str = "pgw:worker:";

/// Singleton workers registered by `ProductionWorkerRuntime`.
pub const EXPECTED_SINGLETON_KEYS: &[&str] = &[
    "ExpirySweeperWorker",
    "InboundInboxWorker",
    "JoinRequestExpiryWorker",
    "KybExpiryWorker",
    "LedgerInvariantWorker",
    "PeriodicScreeningWorker",
    "RetentionWorker",
    "LedgerCheckpointWorker",
    "LedgerShardScalerWorker",
    "JournalPartitionWorker",
    "DeadlineWorker",
    "ExpiryHousekeepingWorker",
    "PlatformMonitorWorker",
    "CommissionNettingWorker",
    "RegulatoryReportWorker",
    "AuditChainAnchorWorker",
    "StatementScheduleWorker",
    "ConsistencyAuditWorker",
    "ObjectStorageMaintenanceWorker",
    "GatewayHealthWorker",
    "AmlMonitoringWorker",
];

/// The SQL key expression, copied verbatim.
#[must_use]
pub fn leader_lock_key(worker_name: &str) -> String {
    // Only used for documentation/tests; the real query computes it in PostgreSQL so hashing
    // matches TS exactly. Escape the quote so the helper cannot become an injection point.
    let escaped = worker_name.replace('\'', "''");
    format!("hashtextextended('{LEADER_LOCK_PREFIX}' || '{escaped}', 0)")
}

/// `pg_try_advisory_lock(hashtextextended('pgw:worker:'||$1,0))`.
#[must_use]
pub fn leader_lock_sql() -> &'static str {
    "SELECT pg_try_advisory_lock(hashtextextended('pgw:worker:' || $1, 0)) AS acquired"
}

/// Ownership re-check performed every tick: backend pid + the advisory row.
#[must_use]
pub fn leader_ownership_sql() -> &'static str {
    "SELECT EXISTS (
        SELECT 1
          FROM pg_locks l
         WHERE l.locktype = 'advisory'
           AND l.granted
           AND l.pid = pg_backend_pid()
           AND l.objsubid = 1
           AND (l.classid::bigint << 32 | l.objid::bigint)
               = hashtextextended('pgw:worker:' || $1, 0)
     ) AS owned"
}

/// `sameDatabaseEndpoint` from `core-back/lib/env/index.ts`: same host, port (default 5432) and
/// database path, ignoring credentials and query parameters.
#[must_use]
pub fn same_database_endpoint(left: &str, right: &str) -> bool {
    let (Ok(left), Ok(right)) = (url::Url::parse(left), url::Url::parse(right)) else {
        return false;
    };
    let port = |url: &url::Url| url.port().unwrap_or(5432);
    left.host_str().is_some()
        && left.host_str() == right.host_str()
        && port(&left) == port(&right)
        && left.path() == right.path()
}

/// Startup refusal when PgBouncer is on and the leader endpoint is missing or transaction-pooled.
#[must_use]
pub fn verify_session_safety_error(
    pgbouncer_enabled: bool,
    leader_url: Option<&str>,
    database_url: &str,
) -> Option<String> {
    if !pgbouncer_enabled {
        return None;
    }
    match leader_url {
        None => Some(
            "LEADER_ELECTION_DATABASE_URL is required when PGBOUNCER_ENABLED=true (use the session-pooled pgw_session alias)"
                .to_owned(),
        ),
        Some(url) if url.trim().is_empty() => Some(
            "LEADER_ELECTION_DATABASE_URL is empty; use the session-pooled pgw_session alias"
                .to_owned(),
        ),
        Some(url) if same_database_endpoint(url, database_url) => Some(
            "LEADER_ELECTION_DATABASE_URL must not be the transaction-pooled DATABASE_URL"
                .to_owned(),
        ),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_safety_refuses_the_transaction_pool() {
        assert!(verify_session_safety_error(true, None, "postgres://x").is_some());
        assert!(verify_session_safety_error(true, Some("postgres://x"), "postgres://x").is_some());
        assert!(verify_session_safety_error(
            true,
            Some("postgres://session"),
            "postgres://transaction"
        )
        .is_none());
        assert!(verify_session_safety_error(false, None, "postgres://x").is_none());
    }

    #[test]
    fn singleton_list_is_unique() {
        let mut sorted = EXPECTED_SINGLETON_KEYS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), EXPECTED_SINGLETON_KEYS.len());
    }

    #[test]
    fn lock_keys_use_the_ts_pgw_worker_namespace() {
        assert_eq!(LEADER_LOCK_NAMESPACE, "pgw");
        assert!(leader_lock_sql().contains("'pgw:worker:' || $1"));
        assert!(leader_ownership_sql().contains("'pgw:worker:' || $1"));
        assert_eq!(
            leader_lock_key("ExpirySweeperWorker"),
            "hashtextextended('pgw:worker:' || 'ExpirySweeperWorker', 0)"
        );
        // A quote in a name can never escape the literal.
        assert!(leader_lock_key("a'b").contains("'a''b'"));
    }

    #[test]
    fn same_endpoint_ignores_credentials_and_query() {
        assert!(same_database_endpoint(
            "postgresql://app:pw@127.0.0.1:6432/db?sslmode=no-verify",
            "postgres://other:secret@127.0.0.1:6432/db"
        ));
        assert!(same_database_endpoint(
            "postgresql://a@db/app",
            "postgresql://b@db:5432/app"
        ));
        assert!(!same_database_endpoint(
            "postgresql://a@db:6432/app",
            "postgresql://a@db:6433/app"
        ));
        assert!(!same_database_endpoint(
            "postgresql://a@db/app",
            "postgresql://a@db/other"
        ));
        assert!(!same_database_endpoint(
            "not-a-url",
            "postgresql://a@db/app"
        ));
    }
}
