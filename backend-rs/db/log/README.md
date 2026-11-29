# `db/log` — log-database migrations (P10-T02)

Reserved. The log database DDL (partitioned `http_access_logs`/`attempt_step_logs`, grants,
retention indexes) is currently rendered inline by
`deploy/provisioners/auditAndLogDbProvisioner.ts` (`LOG_DB_BASE`) and executed by the deploy
engine. DEV-071 records the temporary duplication.

P10-T02 will move it into numbered migrations run by the storage provisioner or `core-rs migrate`
with the same verification gate as the core history. Do not add SQL here before that decision.
