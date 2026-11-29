---
name: gortex-backup-daemon-rs-src-75-dirs
description: "Work in the backup-daemon-rs/src +75 dirs area — 8638 symbols across 302 files (83% cohesion)"
---

# backup-daemon-rs/src +75 dirs

8638 symbols | 302 files | 83% cohesion

## When to Use

Use this skill when working on files in:
- `backend-rs/bins/admin-edge/src/auth.rs`
- `backend-rs/bins/admin-edge/src/cron.rs`
- `backend-rs/bins/admin-edge/src/routes.rs`
- `backend-rs/bins/admin-edge/src/schema.rs`
- `backend-rs/bins/admin-edge/src/upload.rs`
- `backend-rs/bins/backup-daemon-rs/src/artifacts.rs`
- `backend-rs/bins/backup-daemon-rs/src/catalog.rs`
- `backend-rs/bins/backup-daemon-rs/src/command_runner.rs`
- `backend-rs/bins/backup-daemon-rs/src/config.rs`
- `backend-rs/bins/backup-daemon-rs/src/cron.rs`
- `backend-rs/bins/backup-daemon-rs/src/crypto.rs`
- `backend-rs/bins/backup-daemon-rs/src/drill.rs`
- `backend-rs/bins/backup-daemon-rs/src/engine.rs`
- `backend-rs/bins/backup-daemon-rs/src/engine/pg_native.rs`
- `backend-rs/bins/backup-daemon-rs/src/job_queue.rs`
- `backend-rs/bins/backup-daemon-rs/src/object_storage.rs`
- `backend-rs/bins/backup-daemon-rs/src/pg_tools.rs`
- `backend-rs/bins/backup-daemon-rs/src/scheduler.rs`
- `backend-rs/bins/backup-daemon-rs/src/server.rs`
- `backend-rs/bins/backup-daemon-rs/src/startup.rs`
- `backend-rs/bins/backup-daemon-rs/src/wal_archive.rs`
- `backend-rs/bins/backup-daemon-rs/src/wal_names.rs`
- `backend-rs/bins/backup-daemon-rs/tests/common/mod.rs`
- `backend-rs/bins/backup-daemon-rs/tests/cron_test.rs`
- `backend-rs/bins/backup-daemon-rs/tests/pg_native_engine_test.rs`
- `backend-rs/bins/backup-daemon-rs/tests/server_test.rs`
- `backend-rs/bins/checkout-edge/src/body.rs`
- `backend-rs/bins/checkout-edge/src/error.rs`
- `backend-rs/bins/checkout-edge/src/inbound.rs`
- `backend-rs/bins/checkout-edge/src/validation.rs`
- `backend-rs/bins/checkout-edge/tests/common/mod.rs`
- `backend-rs/bins/checkout-edge/tests/exhaustive_matrix.rs`
- `backend-rs/bins/core-rs/src/cli/admin.rs`
- `backend-rs/bins/core-rs/src/config.rs`
- `backend-rs/bins/core-rs/src/health.rs`
- `backend-rs/bins/core-rs/src/http.rs`
- `backend-rs/bins/core-rs/src/logging.rs`
- `backend-rs/bins/core-rs/src/migrate/deploy.rs`
- `backend-rs/bins/core-rs/src/migrate/lint.rs`
- `backend-rs/bins/core-rs/src/migrate/rehearse.rs`
- `backend-rs/bins/core-rs/src/migrate/schema_check.rs`
- `backend-rs/bins/core-rs/src/migrate/status.rs`
- `backend-rs/bins/core-rs/src/routes/admin_academy/catalog.rs`
- `backend-rs/bins/core-rs/src/routes/admin_academy/progress.rs`
- `backend-rs/bins/core-rs/src/routes/admin_academy/writes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_aml/view.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/applications.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/models.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/storage.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/writes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_ledger/finance.rs`
- `backend-rs/bins/core-rs/src/routes/admin_ledger/support.rs`
- `backend-rs/bins/core-rs/src/routes/admin_ledger/writes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_merchant360/stats.rs`
- `backend-rs/bins/core-rs/src/routes/admin_report_engine/autocomplete.rs`
- `backend-rs/bins/core-rs/src/routes/admin_report_engine/model.rs`
- `backend-rs/bins/core-rs/src/routes/admin_report_engine/writes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/writes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/aml.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/catalog.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/finance.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/merchants.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/ops.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/settings.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/users.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/inbound_writes.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/visible_rails.rs`
- `backend-rs/bins/core-rs/src/routes/merchant.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/account_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/commerce_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/onboarding_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/report_catalog.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs`
- `backend-rs/bins/core-rs/src/routes/mod.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs`
- `backend-rs/bins/core-rs/src/routes/search.rs`
- `backend-rs/bins/core-rs/src/seed/base.rs`
- `backend-rs/bins/core-rs/src/seed/blueprints.rs`
- `backend-rs/bins/core-rs/src/seed/chrome.rs`
- `backend-rs/bins/core-rs/src/seed/data.rs`
- `backend-rs/bins/core-rs/src/seed/fake_rails.rs`
- `backend-rs/bins/core-rs/src/state.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/builders.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/catalog.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/config.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/context.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/ledger_templates.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/runner.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/sync.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/timeline.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/writer.rs`
- `backend-rs/bins/core-rs/src/worker_runtime.rs`
- `backend-rs/bins/core-rs/src/worker_transports.rs`
- `backend-rs/bins/core-rs/src/workers.rs`
- `backend-rs/bins/fake-rails-rs/src/chaos.rs`
- `backend-rs/bins/fake-rails-rs/src/crypto.rs`
- `backend-rs/bins/fake-rails-rs/src/events.rs`
- `backend-rs/bins/fake-rails-rs/src/rails.rs`
- `backend-rs/bins/fake-rails-rs/src/webhook.rs`
- `backend-rs/bins/merchant-edge/src/app.rs`
- `backend-rs/bins/merchant-edge/src/config.rs`
- `backend-rs/bins/merchant-edge/src/contract.rs`
- `backend-rs/bins/merchant-edge/src/forward.rs`
- `backend-rs/bins/merchant-edge/src/limits.rs`
- `backend-rs/bins/merchant-edge/src/multipart.rs`
- `backend-rs/bins/merchant-edge/src/routes.rs`
- `backend-rs/bins/merchant-edge/src/upstream.rs`
- `backend-rs/bins/merchant-edge/src/validate.rs`
- `backend-rs/bins/pgctl/src/commands_ops.rs`
- `backend-rs/bins/pgctl/src/commands_release.rs`
- `backend-rs/bins/pgctl/src/pki/inventory.rs`
- `backend-rs/bins/pgctl/src/pki/revocation.rs`
- `backend-rs/bins/pgctl/src/pki/storage.rs`
- `backend-rs/bins/pgctl/src/pki/verify.rs`
- `backend-rs/bins/pgctl/src/release/manifest.rs`
- `backend-rs/bins/pgctl/src/release/sign.rs`
- `backend-rs/bins/pgctl/src/watch.rs`
- `backend-rs/bins/wal-fetch/src/fetch.rs`
- `backend-rs/crates/pg-compliance/src/context.rs`
- `backend-rs/crates/pg-compliance/src/gate.rs`
- `backend-rs/crates/pg-compliance/src/incidents.rs`
- `backend-rs/crates/pg-compliance/src/xml.rs`
- `backend-rs/crates/pg-crypto/src/canonical.rs`
- `backend-rs/crates/pg-crypto/tests/golden_canonical.rs`
- `backend-rs/crates/pg-crypto/tests/golden_fnv.rs`
- `backend-rs/crates/pg-crypto/tests/golden_vault.rs`
- `backend-rs/crates/pg-crypto/tests/golden_webhooks.rs`
- `backend-rs/crates/pg-db/src/list_query.rs`
- `backend-rs/crates/pg-db/src/meta.rs`
- `backend-rs/crates/pg-db/src/pool.rs`
- `backend-rs/crates/pg-db/src/replica.rs`
- `backend-rs/crates/pg-db/src/repo.rs`
- `backend-rs/crates/pg-db/src/sqlstate.rs`
- `backend-rs/crates/pg-db/src/uow.rs`
- `backend-rs/crates/pg-db/src/url.rs`
- `backend-rs/crates/pg-deploy-config/src/import_env.rs`
- `backend-rs/crates/pg-deploy-config/src/model.rs`
- `backend-rs/crates/pg-deploy-config/src/problem.rs`
- `backend-rs/crates/pg-deploy-plan/src/diff.rs`
- `backend-rs/crates/pg-deploy-plan/src/plan.rs`
- `backend-rs/crates/pg-deploy-plan/src/route.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/model.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/render.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/settings.rs`
- `backend-rs/crates/pg-deploy-plan/src/systemd.rs`
- `backend-rs/crates/pg-domain-academy/src/certificate.rs`
- `backend-rs/crates/pg-domain-academy/src/exam.rs`
- `backend-rs/crates/pg-domain-academy/src/lab.rs`
- `backend-rs/crates/pg-domain-academy/src/time.rs`
- `backend-rs/crates/pg-domain-auth/src/cookie.rs`
- `backend-rs/crates/pg-domain-auth/src/error.rs`
- `backend-rs/crates/pg-domain-auth/src/mfa.rs`
- `backend-rs/crates/pg-domain-auth/src/throttle.rs`
- `backend-rs/crates/pg-domain-comms/src/lib.rs`
- `backend-rs/crates/pg-domain-comms/src/sms.rs`
- `backend-rs/crates/pg-domain-comms/src/template.rs`
- `backend-rs/crates/pg-domain-comms/src/tipping_off.rs`
- `backend-rs/crates/pg-domain-flow/src/error.rs`
- `backend-rs/crates/pg-domain-flow/src/guards.rs`
- `backend-rs/crates/pg-domain-flow/src/phase.rs`
- `backend-rs/crates/pg-domain-flow/src/slots.rs`
- `backend-rs/crates/pg-domain-flow/src/status.rs`
- `backend-rs/crates/pg-domain-flow/src/transition.rs`
- `backend-rs/crates/pg-domain-flow/src/visible_rails.rs`
- `backend-rs/crates/pg-domain-gov/src/approval.rs`
- `backend-rs/crates/pg-domain-gov/src/states.rs`
- `backend-rs/crates/pg-domain-ledger/src/fold.rs`
- `backend-rs/crates/pg-domain-ledger/src/repair.rs`
- `backend-rs/crates/pg-domain-ledger/src/rounding.rs`
- `backend-rs/crates/pg-domain-ledger/src/shard.rs`
- `backend-rs/crates/pg-domain-ledger/src/template.rs`
- `backend-rs/crates/pg-domain-recon/src/context.rs`
- `backend-rs/crates/pg-domain-recon/src/date.rs`
- `backend-rs/crates/pg-domain-recon/src/statement.rs`
- `backend-rs/crates/pg-edge/src/error.rs`
- `backend-rs/crates/pg-edge/src/multipart.rs`
- `backend-rs/crates/pg-egress/src/body.rs`
- `backend-rs/crates/pg-egress/src/executor.rs`
- `backend-rs/crates/pg-egress/src/target.rs`
- `backend-rs/crates/pg-egress/src/token_cache.rs`
- `backend-rs/crates/pg-egress/src/webhook.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters/egress.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters/sinks.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters/slots.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters/store.rs`
- `backend-rs/crates/pg-flow-engine/src/clock.rs`
- `backend-rs/crates/pg-flow-engine/src/crypto_profile.rs`
- `backend-rs/crates/pg-flow-engine/src/engine.rs`
- `backend-rs/crates/pg-flow-engine/src/jsregex.rs`
- `backend-rs/crates/pg-flow-engine/src/materialize.rs`
- `backend-rs/crates/pg-flow-engine/src/ports.rs`
- `backend-rs/crates/pg-flow-engine/src/schema.rs`
- `backend-rs/crates/pg-flow-engine/src/step.rs`
- `backend-rs/crates/pg-flow-engine/src/transform.rs`
- `backend-rs/crates/pg-flow-engine/tests/adapters_egress.rs`
- `backend-rs/crates/pg-flow-engine/tests/adapters_support/mod.rs`
- `backend-rs/crates/pg-flow-engine/tests/support/mod.rs`
- `backend-rs/crates/pg-gov-exec/src/finance.rs`
- `backend-rs/crates/pg-guard/src/aml.rs`
- `backend-rs/crates/pg-guard/src/jsregex.rs`
- `backend-rs/crates/pg-guard/src/merchant_screening.rs`
- `backend-rs/crates/pg-guard/src/pipeline.rs`
- `backend-rs/crates/pg-guard/src/screening.rs`
- `backend-rs/crates/pg-guard/src/velocity.rs`
- `backend-rs/crates/pg-http/src/error.rs`
- `backend-rs/crates/pg-http/src/health.rs`
- `backend-rs/crates/pg-http/src/policy.rs`
- `backend-rs/crates/pg-http/src/rate_limit.rs`
- `backend-rs/crates/pg-http/src/rate_policy.rs`
- `backend-rs/crates/pg-http/src/request_id.rs`
- `backend-rs/crates/pg-http/src/security.rs`
- `backend-rs/crates/pg-http/src/validation.rs`
- `backend-rs/crates/pg-ledger/src/accounts.rs`
- `backend-rs/crates/pg-ledger/src/poster.rs`
- `backend-rs/crates/pg-ledger/src/reads.rs`
- `backend-rs/crates/pg-ledger/src/repair.rs`
- `backend-rs/crates/pg-objstore/src/blob_store.rs`
- `backend-rs/crates/pg-objstore/src/remote.rs`
- `backend-rs/crates/pg-objstore/src/sdk.rs`
- `backend-rs/crates/pg-objstore/tests/golden_pgos1.rs`
- `backend-rs/crates/pg-office/src/disposition.rs`
- `backend-rs/crates/pg-office/src/docx.rs`
- `backend-rs/crates/pg-office/src/names.rs`
- `backend-rs/crates/pg-office/src/xlsx.rs`
- `backend-rs/crates/pg-redis/src/auth_state.rs`
- `backend-rs/crates/pg-redis/src/endpoint.rs`
- `backend-rs/crates/pg-redis/src/invalidation.rs`
- `backend-rs/crates/pg-redis/src/keys.rs`
- `backend-rs/crates/pg-redis/src/realtime.rs`
- `backend-rs/crates/pg-redis/src/timestamp.rs`
- `backend-rs/crates/pg-redis/src/velocity.rs`
- `backend-rs/crates/pg-report-engine/src/assets.rs`
- `backend-rs/crates/pg-report-engine/src/authority.rs`
- `backend-rs/crates/pg-report-engine/src/compatibility.rs`
- `backend-rs/crates/pg-report-engine/src/decimal.rs`
- `backend-rs/crates/pg-report-engine/src/diagnostics.rs`
- `backend-rs/crates/pg-report-engine/src/executor.rs`
- `backend-rs/crates/pg-report-engine/src/inputs.rs`
- `backend-rs/crates/pg-report-engine/src/query.rs`
- `backend-rs/crates/pg-report-engine/src/runtime.rs`
- `backend-rs/crates/pg-report-engine/src/spec.rs`
- `backend-rs/crates/pg-report-engine/src/verifier.rs`
- `backend-rs/crates/pg-search/src/query.rs`
- `backend-rs/crates/pg-search/src/types.rs`
- `backend-rs/crates/pg-types/src/cursor.rs`
- `backend-rs/crates/pg-types/src/generated/enums.rs`
- `backend-rs/crates/pg-types/src/generated/meta.rs`
- `backend-rs/crates/pg-types/src/generated/models.rs`
- `backend-rs/crates/pg-types/src/js_number.rs`
- `backend-rs/crates/pg-types/src/money.rs`
- `backend-rs/crates/pg-types/tests/golden_dates.rs`
- `backend-rs/crates/pg-types/tests/golden_json_order.rs`
- `backend-rs/crates/pg-types/tests/golden_money.rs`
- `backend-rs/crates/pg-upstream/src/config.rs`
- `backend-rs/crates/pg-upstream/src/consistency.rs`
- `backend-rs/crates/pg-upstream/src/retry.rs`
- `backend-rs/crates/pg-workers/src/cases.rs`
- `backend-rs/crates/pg-workers/src/checkpoint.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/audit_chain_anchor.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/commission_netting.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/common.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/kyb_expiry.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/kyb_scan.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/mod.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/notify.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/periodic_screening.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/regulatory_payloads.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/regulatory_report.rs`
- `backend-rs/crates/pg-workers/src/cron.rs`
- `backend-rs/crates/pg-workers/src/expiry.rs`
- `backend-rs/crates/pg-workers/src/inbox.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/background_jobs.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/deadline.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/expiry_notice.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/merchant_webhook.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/mod.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/notification.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/outbox_notification.rs`
- `backend-rs/crates/pg-workers/src/monitor.rs`
- `backend-rs/crates/pg-workers/src/monitor_checks.rs`
- `backend-rs/crates/pg-workers/src/notices.rs`
- `backend-rs/crates/pg-workers/src/outbox.rs`
- `backend-rs/crates/pg-workers/src/platform_workers/gateway_health.rs`
- `backend-rs/crates/pg-workers/src/platform_workers/ledger.rs`
- `backend-rs/crates/pg-workers/src/platform_workers/mod.rs`
- `backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs`
- `backend-rs/crates/pg-workers/src/poll.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/consistency_audit.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/expiry_housekeeping.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/join_request_expiry.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/journal_partition.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/mod.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/retention.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/statement_schedule.rs`
- `backend-rs/crates/pg-workers/tests/db_workers.rs`
- `backend-rs/crates/pg-workers/tests/enum_bind.rs`
- `backend-rs/tools/allocator-bench/src/lib.rs`
- `core-back/engine/compliance/ReportingRuleEvaluator.ts`
- `core-back/engine/reconciliation/StatementIngestor.ts`

## Key Files

| File | Symbols |
|------|---------|
| `backend-rs/bins/admin-edge/src/auth.rs` | Default, authorities, Clone, roles, Eq, ... |
| `backend-rs/bins/admin-edge/src/cron.rs` | Copy, min_gap_minutes, CronAnalysis |
| `backend-rs/bins/admin-edge/src/routes.rs` | JoinRequestKyb, Local, UploadRoute, Asset, Logout, ... |
| `backend-rs/bins/admin-edge/src/schema.rs` | min, Refinement, max, message, ObjectMode, ... |
| `backend-rs/bins/admin-edge/src/upload.rs` | filename, content_type, UploadFile, bytes |
| `backend-rs/bins/backup-daemon-rs/src/artifacts.rs` | prefix, bucket, ParsedBucket |
| `backend-rs/bins/backup-daemon-rs/src/catalog.rs` | Deserialize, Serialize |
| `backend-rs/bins/backup-daemon-rs/src/command_runner.rs` | args, timeout_ms, command, DryRunRecord, env_keys |
| `backend-rs/bins/backup-daemon-rs/src/config.rs` | ConfigErrors, 0 |
| `backend-rs/bins/backup-daemon-rs/src/cron.rs` | name, min, max, FieldBounds |
| `backend-rs/bins/backup-daemon-rs/src/crypto.rs` | target, auth_tag_hex, kdf, bytes, ArtifactRecord, ... |
| `backend-rs/bins/backup-daemon-rs/src/drill.rs` | DrillChecks, double_entry, balance_parity, verified_count, first_broken_seq_no, ... |
| `backend-rs/bins/backup-daemon-rs/src/engine.rs` | start_lsn, WalIngestOutcome, completed_at, key, host, ... |
| `backend-rs/bins/backup-daemon-rs/src/engine/pg_native.rs` | start_lsn, timeline, WalRange, end_lsn |
| `backend-rs/bins/backup-daemon-rs/src/job_queue.rs` | accepted_at, id, limit, expires_at_ms, IdempotencyEntry, ... |
| `backend-rs/bins/backup-daemon-rs/src/object_storage.rs` | sha256_hex, storage_key, byte_size, ObjectStorageManifest, objects, ... |
| `backend-rs/bins/backup-daemon-rs/src/pg_tools.rs` | destination, host, incremental_from, port, database, ... |
| `backend-rs/bins/backup-daemon-rs/src/scheduler.rs` | PartialOrd, next_full_at, Ord, next_drill_at, SchedulerState, ... |
| `backend-rs/bins/backup-daemon-rs/src/server.rs` | Wal, control_allowed, CallerRole, Control, Open, ... |
| `backend-rs/bins/backup-daemon-rs/src/startup.rs` | RestoredJobState, restored_keys, interrupted |
| `backend-rs/bins/backup-daemon-rs/src/wal_archive.rs` | last_archived_at, last_archived_wal, duplicates, last_error, received, ... |
| `backend-rs/bins/backup-daemon-rs/src/wal_names.rs` | seconds_since_last_archive, failed_count, current_lsn, lag_bytes, last_archived_wal, ... |
| `backend-rs/bins/backup-daemon-rs/tests/common/mod.rs` | timeout_ms, args, command, env_keys, RecordedCall, ... |
| `backend-rs/bins/backup-daemon-rs/tests/cron_test.rs` | supports_wildcards_steps_ranges_lists_and_range_steps |
| `backend-rs/bins/backup-daemon-rs/tests/pg_native_engine_test.rs` | unused_artifact_map |
| `backend-rs/bins/backup-daemon-rs/tests/server_test.rs` | overview_health |
| `backend-rs/bins/checkout-edge/src/body.rs` | Unsupported, EncodingRejection |
| `backend-rs/bins/checkout-edge/src/error.rs` | status, PublicInboundError, message, code |
| `backend-rs/bins/checkout-edge/src/inbound.rs` | InboundLimiterKeys, CoreInboundEnvironment, channel, Sandbox, Live, ... |
| `backend-rs/bins/checkout-edge/src/validation.rs` | env, gateway, InboundParams, path_token |
| `backend-rs/bins/checkout-edge/tests/common/mod.rs` | path, body, method, node, query, ... |
| `backend-rs/bins/checkout-edge/tests/exhaustive_matrix.rs` | inbound_environments_map_onto_the_canonical_pair |
| `backend-rs/bins/core-rs/src/cli/admin.rs` | password, password, checker_email, mfa_required, merchant_name, ... |
| `backend-rs/bins/core-rs/src/config.rs` | server_key, MtlsPaths, server_cert, ca_cert |
| `backend-rs/bins/core-rs/src/health.rs` | lost_count, release, threshold_ms, commit, msg, ... |
| `backend-rs/bins/core-rs/src/http.rs` | Raw, None, BodyLimit, 0, Json, ... |
| `backend-rs/bins/core-rs/src/logging.rs` | duration_ms, content_length, colour, client_ip, method, ... |
| `backend-rs/bins/core-rs/src/migrate/deploy.rs` | checksum, duration_ms, name, AppliedMigration, mode |
| `backend-rs/bins/core-rs/src/migrate/lint.rs` | LintBaseline, description, checked, baselined, migrations, ... |
| `backend-rs/bins/core-rs/src/migrate/rehearse.rs` | target, RehearseOptions, Schema, name, as_str, ... |
| `backend-rs/bins/core-rs/src/migrate/schema_check.rs` | SqlObject, kind, name, drift, expected, ... |
| `backend-rs/bins/core-rs/src/migrate/status.rs` | stored, missing_locally, pending, up_to_date, database, ... |
| `backend-rs/bins/core-rs/src/routes/admin_academy/catalog.rs` | lesson_ids, Module, id, id, module, ... |
| `backend-rs/bins/core-rs/src/routes/admin_academy/progress.rs` | at, v, started_at, v, ExamEntry, ... |
| `backend-rs/bins/core-rs/src/routes/admin_academy/writes.rs` | count, ServerState, lessons, OpenQuestion, ExamBank, ... |
| `backend-rs/bins/core-rs/src/routes/admin_aml/view.rs` | highest_score, RuleBrief, full_name_ar, ScreeningBrief, merchant_trade_name, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/applications.rs` | cidrs, ip_restricted, active, TokenStats, expired, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/models.rs` | id, PaymentLinkRow, created_at, expires_at, amount, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/storage.rs` | namespace, byte_size, id, StorageObjectRow, kek_key_version, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/writes.rs` | alert_lag_seconds, wal_retention_days, BackupPolicyBody, full_cron, checklist, ... |
| `backend-rs/bins/core-rs/src/routes/admin_ledger/finance.rs` | clearing, next_day_demand, obligations, CurrencyBalances, treasury, ... |
| `backend-rs/bins/core-rs/src/routes/admin_ledger/support.rs` | id, account_type, shards_behind, status, checkpoint_at, ... |
| `backend-rs/bins/core-rs/src/routes/admin_ledger/writes.rs` | reason, CheckpointBody, plan, the_repair_plan_serialisation_uses_strings_for_money_and_sequences, checklist |
| `backend-rs/bins/core-rs/src/routes/admin_merchant360/stats.rs` | gross_volume, CurrencyTotals, successful_count, currency, net_credited, ... |
| `backend-rs/bins/core-rs/src/routes/admin_report_engine/autocomplete.rs` | Dependent, source_key, required_authority, Provider, application_ids, ... |
| `backend-rs/bins/core-rs/src/routes/admin_report_engine/model.rs` | the_wire_status_uses_the_ts_invalid_name, compatibility, wire_status |
| `backend-rs/bins/core-rs/src/routes/admin_report_engine/writes.rs` | ChromeOverride, header_mode, footer_chrome_code, footer_mode, header_chrome_code |
| `backend-rs/bins/core-rs/src/routes/admin_system/writes.rs` | value, confidentiality_of, tipping_off_guard_refuses_an_aml_placeholder_in_a_public_template |
| `backend-rs/bins/core-rs/src/routes/admin_writes/aml.rs` | value, StorageObjectDb, aml_case_id, ReportInput, namespace, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/catalog.rs` | channels, evidence, override_max_expiry_days, override_default_expiry_days, route_alerts_configured, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/finance.rs` | mime_type, status, dispute_id, AdjustmentInput, amount, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/merchants.rs` | nationality, from, value, full_name, pep_declared, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/ops.rs` | trade_name, payout_bank_details_json, tax_id, status, payout_account_hash, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/settings.rs` | key, effective_from, a_en, from_name, value_json, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/users.rs` | is_checker, role, email, UserCreateBody, checklist, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs` | ConfirmBody, idempotency_key, otp |
| `backend-rs/bins/core-rs/src/routes/checkout/inbound_writes.rs` | credential_set_id, canonicalization_mode, entries_ciphertext, retry_later, output_encoding, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs` | load_redirect, Block, sub_mode, FakeOutcome, route_id, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/visible_rails.rs` | canary_percent, routes, remaining, within_cap, canary_max_amount, ... |
| `backend-rs/bins/core-rs/src/routes/merchant.rs` | kind, f, column, column, Fields, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/account_writes.rs` | application_id, name, WebhookCreateBody, password, description, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs` | sms_template_codes, version, name, client_secret, value, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/commerce_writes.rs` | env, merchant_id, rails, owner_merchant_id, owner_type, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/onboarding_writes.rs` | score, list_entry_ref, list_type, matched_name, list_name, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/report_catalog.rs` | scope, SnapColumn, chrome_type, merchant_id_column, BrokenChrome, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs` | SnapColumn, sensitivity, confidential_aml_only, model_name, natural_roles, ... |
| `backend-rs/bins/core-rs/src/routes/mod.rs` | method, path, ExportedPolicy, ts_origin |
| `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs` | matched, amount_mismatch, ParsedStatementRow, fee, duplicates, ... |
| `backend-rs/bins/core-rs/src/routes/search.rs` | query, SearchBody, role, Actor, authorities, ... |
| `backend-rs/bins/core-rs/src/seed/base.rs` | confidentiality_class, support_config, AdminUserSeed, rail_help_guides, subject, ... |
| `backend-rs/bins/core-rs/src/seed/blueprints.rs` | priority, retry_policy, refresh_config_json, rail_code, selector, ... |
| `backend-rs/bins/core-rs/src/seed/chrome.rs` | ChromeDefaultSubject, merchant_id, as_str, subject, reason, ... |
| `backend-rs/bins/core-rs/src/seed/data.rs` | source_digests, generated_by, files, gateway_version_number, SnapshotMeta |
| `backend-rs/bins/core-rs/src/seed/fake_rails.rs` | allowed_hosts, webhook_channels, widgets, base_url, credential_sets, ... |
| `backend-rs/bins/core-rs/src/state.rs` | at, ok, LeaderProbe |
| `backend-rs/bins/core-rs/src/synthetic_seed/builders.rs` | clearing, treasury, gateway_fee_expense, commission_receivable, platform_income, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/catalog.rs` | Bilingual, en, en, ar, ar, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/config.rs` | Hash, approval_requests, kyb_documents, merchants, join_requests, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/context.rs` | PendingSecret, RouteRef, NotificationTemplateRef, shard_count, channel_type, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/ledger_templates.rs` | amount, TemplateLine, account, direction |
| `backend-rs/bins/core-rs/src/synthetic_seed/runner.rs` | profiles_are_available_to_the_runner |
| `backend-rs/bins/core-rs/src/synthetic_seed/sync.rs` | success_count, RouteDailyVolume, day, failure_count, net, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/timeline.rs` | date, Timeline, DayBucket, month_index, months, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/writer.rs` | spec, table, collection, columns, WriteStep, ... |
| `backend-rs/bins/core-rs/src/worker_runtime.rs` | WorkerPlan, gateway_health, object_storage, journal_partition, background_job_max_age_ms, ... |
| `backend-rs/bins/core-rs/src/worker_transports.rs` | _EmailMessage |
| `backend-rs/bins/core-rs/src/workers.rs` | last_tick_at, leader, running, last_error, ticks, ... |
| `backend-rs/bins/fake-rails-rs/src/chaos.rs` | rate_limit_http_429, max, min, malformed_or_unmapped_200_body, socket_reset_mid_stream, ... |
| `backend-rs/bins/fake-rails-rs/src/crypto.rs` | raw_body, excluded_fields, timestamp, included_fields, template, ... |
| `backend-rs/bins/fake-rails-rs/src/events.rs` | at, payload, event_type, PortalEvent |
| `backend-rs/bins/fake-rails-rs/src/rails.rs` | RedirectInitiate, Cancel, AsyncConfirm, OtpConfirm, gateway_codes, ... |
| `backend-rs/bins/fake-rails-rs/src/webhook.rs` | delay_seconds, WebhookBehavior, corrupt_signature_chance_percent, out_of_order_pending_after_paid, duplicate_count |
| `backend-rs/bins/merchant-edge/src/app.rs` | Account, Ceiling, UndoBucket |
| `backend-rs/bins/merchant-edge/src/config.rs` | ConfigError, ca_cert, client_cert, MtlsPaths, issues, ... |
| `backend-rs/bins/merchant-edge/src/contract.rs` | bytes, original_name, EvidenceUpload |
| `backend-rs/bins/merchant-edge/src/forward.rs` | Literal, 0, 0, Param, PathSeg |
| `backend-rs/bins/merchant-edge/src/limits.rs` | Bucket, limit, allowed, retry_after_seconds, count, ... |
| `backend-rs/bins/merchant-edge/src/multipart.rs` | ParsedMultipart, UploadLimits, fields, max_file_bytes, field, ... |
| `backend-rs/bins/merchant-edge/src/routes.rs` | Public, Onboarding, Protected, Auth, RouteGroup, ... |
| `backend-rs/bins/merchant-edge/src/upstream.rs` | calls, FakeState, responses |
| `backend-rs/bins/merchant-edge/src/validate.rs` | new, min, default, min, IntRule, ... |
| `backend-rs/bins/pgctl/src/commands_ops.rs` | mode, Upload, Script, HostSteps, Action, ... |
| `backend-rs/bins/pgctl/src/commands_release.rs` | decision, decision_label |
| `backend-rs/bins/pgctl/src/pki/inventory.rs` | revoked, kind, cert_mode, fingerprint_sha256, not_before, ... |
| `backend-rs/bins/pgctl/src/pki/revocation.rs` | RevocationEntry, revoked_at, serial, name, revoked_at_unix, ... |
| `backend-rs/bins/pgctl/src/pki/storage.rs` | crl_file, managed, section, guidance, ca_chain_file, ... |
| `backend-rs/bins/pgctl/src/pki/verify.rs` | pki_dir, VerifyProblem, message, certificates, within_days, ... |
| `backend-rs/bins/pgctl/src/release/manifest.rs` | target, Manifest, built_at_unix, files, version, ... |
| `backend-rs/bins/pgctl/src/release/sign.rs` | sha256, signature_path, SignatureInfo, trusted_comment |
| `backend-rs/bins/pgctl/src/watch.rs` | WatchSample, p95_ms, reasons, worker_errors, max_error_bps, ... |
| `backend-rs/bins/wal-fetch/src/fetch.rs` | bytes, file, FetchOutcome, sha256, destination |
| `backend-rs/crates/pg-compliance/src/context.rs` | Aggregates, new, institution, transactions, requested_amount, ... |
| `backend-rs/crates/pg-compliance/src/gate.rs` | ReportNotApproved, schema_status, schema_status, format, ReportOutputFormat, ... |
| `backend-rs/crates/pg-compliance/src/incidents.rs` | TransitionPlan, severity, IncidentCategory, postmortem_summary, Sev2, ... |
| `backend-rs/crates/pg-compliance/src/xml.rs` | use_, ElementKind, target_namespace, name, min_occurs, ... |
| `backend-rs/crates/pg-crypto/src/canonical.rs` | RsaSha256, raw, Sha256, parse, CryptoAlgorithm, ... |
| `backend-rs/crates/pg-crypto/tests/golden_canonical.rs` | included_fields, mode, value_separator, fields, Case, ... |
| `backend-rs/crates/pg-crypto/tests/golden_fnv.rs` | fnv1a32_hex, value, id, utf16_code_units, File, ... |
| `backend-rs/crates/pg-crypto/tests/golden_vault.rs` | key_id, File, cases, payload, Case, ... |
| `backend-rs/crates/pg-crypto/tests/golden_webhooks.rs` | headers, body, File, webhook_id, secrets, ... |
| `backend-rs/crates/pg-db/src/list_query.rs` | KeysetField, path, direction |
| `backend-rs/crates/pg-db/src/meta.rs` | updated_at_column, tables, PrismaMeta, IdKind, model, ... |
| `backend-rs/crates/pg-db/src/pool.rs` | database, port, has_dedicated_leader, primary, host, ... |
| `backend-rs/crates/pg-db/src/replica.rs` | lag_ms, 0, ReplicaSnapshot, ReadConsistency, PgLsn, ... |
| `backend-rs/crates/pg-db/src/repo.rs` | queued, QueueCounts, oldest_created_at, read_background_job_queue, pool |
| `backend-rs/crates/pg-db/src/sqlstate.rs` | prisma_code, sqlstate, ClassifiedError, transient |
| `backend-rs/crates/pg-db/src/uow.rs` | timeout_ms, Isolation, max_wait_ms, isolation, isolation, ... |
| `backend-rs/crates/pg-db/src/url.rs` | acquire_timeout_ms, max_connections, idle_timeout_ms, PoolSettings, statement_cache |
| `backend-rs/crates/pg-deploy-config/src/import_env.rs` | ParsedNode, unmapped, ImportOutcome, ssh_port, ssh_host, ... |
| `backend-rs/crates/pg-deploy-config/src/model.rs` | Custom, default, name, Ts, default, ... |
| `backend-rs/crates/pg-deploy-config/src/problem.rs` | Severity, Error, Warning, as_str, f, ... |
| `backend-rs/crates/pg-deploy-plan/src/diff.rs` | Changed, replicas, name, ChangeKind, Nothing, ... |
| `backend-rs/crates/pg-deploy-plan/src/plan.rs` | path, host, systemd_unit, deploy_order, code, ... |
| `backend-rs/crates/pg-deploy-plan/src/route.rs` | generator, cores, CoreRoutes, urls, schema, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/model.rs` | expect, path, privileged, mode, path, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/render.rs` | config_dir, tls_dir, ReplicaDirs, settings, data_dir, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/settings.rs` | server_lifetime, app_group, SyncCommit, HaMode, ClamavOverrides, ... |
| `backend-rs/crates/pg-deploy-plan/src/systemd.rs` | id, path, Credential |
| `backend-rs/crates/pg-domain-academy/src/certificate.rs` | Superseded, InvalidDisplayId, an_inactive_holder_revokes_every_issuance, now, Valid, ... |
| `backend-rs/crates/pg-domain-academy/src/exam.rs` | score_percent, expired, critical, PartialCredit, passed, ... |
| `backend-rs/crates/pg-domain-academy/src/lab.rs` | OrderItem, Dr, from_json_slice, ChecklistItem, bytes, ... |
| `backend-rs/crates/pg-domain-academy/src/time.rs` | 0, day, month, year, hour, ... |
| `backend-rs/crates/pg-domain-auth/src/cookie.rs` | SessionCookieSpec, path, name |
| `backend-rs/crates/pg-domain-auth/src/error.rs` | code, AuthErrorEnvelope, message, details |
| `backend-rs/crates/pg-domain-auth/src/mfa.rs` | as_str, Email, masked, sms, Retry, ... |
| `backend-rs/crates/pg-domain-auth/src/throttle.rs` | decision, count, LoginPair, limit, LoginIp, ... |
| `backend-rs/crates/pg-domain-comms/src/lib.rs` | constants_match_the_ts_lists, mode, default_mode, sms_policy_matrix_reproduces_the_ts_ordering, AuthOnly, ... |
| `backend-rs/crates/pg-domain-comms/src/sms.rs` | notification_id, event_id, secret, recipient, SmsPayload, ... |
| `backend-rs/crates/pg-domain-comms/src/template.rs` | Merchant, is_internal, template_matches_channel_and_language, NotificationChannel, Internal, ... |
| `backend-rs/crates/pg-domain-comms/src/tipping_off.rs` | confidentiality, new, with_code, AmlCaseConfidential, subject_template, ... |
| `backend-rs/crates/pg-domain-flow/src/error.rs` | code, FlowErrorEnvelope, FlowErrorDetails, customer_fingerprint, constraint, ... |
| `backend-rs/crates/pg-domain-flow/src/guards.rs` | MerchantResolution, RouteResolution, SanctionsConfirmedMatch, AmlRules, stages_are_ordered_and_named, ... |
| `backend-rs/crates/pg-domain-flow/src/phase.rs` | ClientAction, RenderEmbedded, ShowPushOrTransfer, as_str, ShowQrOrCode, ... |
| `backend-rs/crates/pg-domain-flow/src/slots.rs` | GroupAlreadySucceeded, LinkFull, SlotUnavailable |
| `backend-rs/crates/pg-domain-flow/src/status.rs` | Problematic, Success, Excluded, SuccessRateClass |
| `backend-rs/crates/pg-domain-flow/src/transition.rs` | Idempotent, Allowed, Transition |
| `backend-rs/crates/pg-domain-flow/src/visible_rails.rs` | OpenBreaker, RouteDegradedCanaryExcluded, RouteHealth, Active, Draining, ... |
| `backend-rs/crates/pg-domain-gov/src/approval.rs` | ApprovalMode, ApprovalState, is_terminal, Draft, fmt, ... |
| `backend-rs/crates/pg-domain-gov/src/states.rs` | state, Lost, Withdrawn, is_open, outcome, ... |
| `backend-rs/crates/pg-domain-ledger/src/fold.rs` | gl_account_id, delta, line_count, ShardFold, shard_id |
| `backend-rs/crates/pg-domain-ledger/src/repair.rs` | ShardRepairKind, needs_repair, Rebaseline, before, ShardRepairPlan, ... |
| `backend-rs/crates/pg-domain-ledger/src/rounding.rs` | Rate, Commission, MoneyField, as_str, f, ... |
| `backend-rs/crates/pg-domain-ledger/src/shard.rs` | actual, ShardRouteError, shard_count, expected, account_type, ... |
| `backend-rs/crates/pg-domain-ledger/src/template.rs` | InternalConfirmation, parse, MerchantDirectConfirmation, AmlVoid, PlatformHeldFeeAccrual, ... |
| `backend-rs/crates/pg-domain-recon/src/context.rs` | credential_set_id, currency, currency, environment, AttemptContext, ... |
| `backend-rs/crates/pg-domain-recon/src/date.rs` | Token, Groups, Literal, 0, Segment, ... |
| `backend-rs/crates/pg-domain-recon/src/statement.rs` | MissingLocally, Fee, Reversal, row_type_detection_matches_the_ts_order, Duplicate, ... |
| `backend-rs/crates/pg-edge/src/error.rs` | message, EdgeErrorBody, code |
| `backend-rs/crates/pg-edge/src/multipart.rs` | name, max_total_bytes, filename, max_parts, max_part_bytes, ... |
| `backend-rs/crates/pg-egress/src/body.rs` | bytes, field, content_type, MultipartFile, filename, ... |
| `backend-rs/crates/pg-egress/src/executor.rs` | host, address, tls, ClientKey, now_ms, ... |
| `backend-rs/crates/pg-egress/src/target.rs` | SystemResolver |
| `backend-rs/crates/pg-egress/src/token_cache.rs` | entries, CacheInner |
| `backend-rs/crates/pg-egress/src/webhook.rs` | limit, EndpointLimit, the_endpoint_limit_is_five_per_application, limit, WebhookLimitError, ... |
| `backend-rs/crates/pg-flow-engine/src/adapters/egress.rs` | trust_roots_pem, default, allow_insecure_http, PgCredentialResolver, formatter, ... |
| `backend-rs/crates/pg-flow-engine/src/adapters/sinks.rs` | event |
| `backend-rs/crates/pg-flow-engine/src/adapters/slots.rs` | suspense_default_ownership, suspense_environment_live, suspense_case_priority, suspense_substatus, reservation_id_matches_the_ts_shape |
| `backend-rs/crates/pg-flow-engine/src/adapters/store.rs` | FromRow |
| `backend-rs/crates/pg-flow-engine/src/clock.rs` | max_exclusive, uuid, OsRng, SystemClock, int |
| `backend-rs/crates/pg-flow-engine/src/crypto_profile.rs` | fields, SigningPayload, timestamp, raw_body |
| `backend-rs/crates/pg-flow-engine/src/engine.rs` | released, TrustedSuccessResult, currency, Normal, reference, ... |
| `backend-rs/crates/pg-flow-engine/src/jsregex.rs` | root, starts_anchored, JsRegex |
| `backend-rs/crates/pg-flow-engine/src/materialize.rs` | transforms, mode, StoredCompute, place, timeout_ms, ... |
| `backend-rs/crates/pg-flow-engine/src/ports.rs` | data, MerchantDirect, merchant_id, fmt, EgressRequest, ... |
| `backend-rs/crates/pg-flow-engine/src/schema.rs` | may_retry, Xml, RetryPolicy, BranchStep, mode, ... |
| `backend-rs/crates/pg-flow-engine/src/step.rs` | request, as_str, send, Else, Then, ... |
| `backend-rs/crates/pg-flow-engine/src/transform.rs` | RoundMode, None, Nearest, Down, Up |
| `backend-rs/crates/pg-flow-engine/tests/adapters_egress.rs` | path, method, Recorded, body, adapter_config_defaults_are_fail_closed, ... |
| `backend-rs/crates/pg-flow-engine/tests/adapters_support/mod.rs` | flow_id, income_id, credential_set_id, application_id, link_id, ... |
| `backend-rs/crates/pg-flow-engine/tests/support/mod.rs` | requests, finalize_claims, scripts, cursors, attempts, ... |
| `backend-rs/crates/pg-gov-exec/src/finance.rs` | escrowed, commission, amount, merchant_amount, AmlHoldAmounts |
| `backend-rs/crates/pg-guard/src/aml.rs` | blocks, requires_case, rank, effective_action, parse, ... |
| `backend-rs/crates/pg-guard/src/jsregex.rs` | JsRegex, root, starts_anchored |
| `backend-rs/crates/pg-guard/src/merchant_screening.rs` | OnboardingOutcome, screening_unavailable, blocked, aml_case_id, ScreeningOutcome, ... |
| `backend-rs/crates/pg-guard/src/pipeline.rs` | infinite_use, mode, wallet_id, fee_bearer, rail_id, ... |
| `backend-rs/crates/pg-guard/src/screening.rs` | ScreeningListType, subject_id, Manual, names, registration_no, ... |
| `backend-rs/crates/pg-guard/src/velocity.rs` | count, amount, VelocityWindowStat, Flag, VelocityCounterRequest, ... |
| `backend-rs/crates/pg-http/src/error.rs` | code, details, reference, message, ErrorEnvelope |
| `backend-rs/crates/pg-http/src/health.rs` | last_error, QueueHealth, refresh_status, leader, worker_error_degrades, ... |
| `backend-rs/crates/pg-http/src/policy.rs` | Default, Public, Search, BackupJobs, NotRequired, ... |
| `backend-rs/crates/pg-http/src/rate_limit.rs` | reset_epoch_seconds, remaining, RateDecision, reset_epoch_seconds, Window, ... |
| `backend-rs/crates/pg-http/src/rate_policy.rs` | Account, RateKey, max, Ip, TokenHash, ... |
| `backend-rs/crates/pg-http/src/request_id.rs` | f, RequestId, 0, fmt |
| `backend-rs/crates/pg-http/src/security.rs` | SecurityHeaders |
| `backend-rs/crates/pg-http/src/validation.rs` | extra, issues, code, issues, ValidationError, ... |
| `backend-rs/crates/pg-ledger/src/accounts.rs` | env, credential_set_id, AccountCandidate, id, CacheEntry, ... |
| `backend-rs/crates/pg-ledger/src/poster.rs` | EntryRow, line_seq, created_at, ref_id, id, ... |
| `backend-rs/crates/pg-ledger/src/reads.rs` | conn, balance, cp_seq, account_ids, LiveRow, ... |
| `backend-rs/crates/pg-ledger/src/repair.rs` | RepairMode, shard_id, f, delta, plan_hash, ... |
| `backend-rs/crates/pg-objstore/src/blob_store.rs` | BlobHealthReport, error, mtime_ms, byte_size, mode, ... |
| `backend-rs/crates/pg-objstore/src/remote.rs` | ListResponse, PurgeResponse, items, purged_count |
| `backend-rs/crates/pg-objstore/src/sdk.rs` | GcCandidate, RegReportSchema, default_bucket, gc_eligible_at, active_locks, ... |
| `backend-rs/crates/pg-objstore/tests/golden_pgos1.rs` | stream_base64, frame_lengths, plaintext_base64, Case, metadata, ... |
| `backend-rs/crates/pg-office/src/disposition.rs` | DispositionKind, Attachment, Inline |
| `backend-rs/crates/pg-office/src/docx.rs` | DocxSection, DocxTable, title, rows, title, ... |
| `backend-rs/crates/pg-office/src/names.rs` | content_type, Xlsx, OfficeFormat, headers_and_content_types_are_the_ts_constants, Docx, ... |
| `backend-rs/crates/pg-office/src/xlsx.rs` | XlsxColumn, XlsxRow, column, function, as_str, ... |
| `backend-rs/crates/pg-redis/src/auth_state.rs` | window_ms, count, generation, lock_ms, expires_at_ms, ... |
| `backend-rs/crates/pg-redis/src/endpoint.rs` | url_wins_over_nodes, redis_url, missing_endpoint_is_an_error, blank_entries_are_skipped, MissingEndpoint, ... |
| `backend-rs/crates/pg-redis/src/invalidation.rs` | CredentialInvalidation, credential_set_id, reason, default_reason, envelope_uses_the_exact_json_field_names, ... |
| `backend-rs/crates/pg-redis/src/keys.rs` | Count, KeyError, AuthKeySuffix, InvalidTopic, Lock |
| `backend-rs/crates/pg-redis/src/realtime.rs` | merchant_id, RealtimeEnvelope, now, new, topic, ... |
| `backend-rs/crates/pg-redis/src/timestamp.rs` | iso_from_millis, now_has_the_javascript_shape, iso_now, millisecond_precision_and_z_suffix, millis |
| `backend-rs/crates/pg-redis/src/velocity.rs` | window_stats, count, VelocityUnavailableError, VelocityEvaluation, failure_decisions, ... |
| `backend-rs/crates/pg-report-engine/src/assets.rs` | get_asset_buffer, formatter, message, _relative_path, formatter, ... |
| `backend-rs/crates/pg-report-engine/src/authority.rs` | allowed_roles, name, inferred_natural_roles, target_key, overridden_at_iso, ... |
| `backend-rs/crates/pg-report-engine/src/compatibility.rs` | WrongSpecKind, status, as_str, InvalidSpecJson, reason_code, ... |
| `backend-rs/crates/pg-report-engine/src/decimal.rs` | target, CompareOutcome, expected, variance, out_of_tolerance |
| `backend-rs/crates/pg-report-engine/src/diagnostics.rs` | as_str, Error, Severity, Warning |
| `backend-rs/crates/pg-report-engine/src/executor.rs` | as_str, PreparedDataset, received, query, ExecutionMode, ... |
| `backend-rs/crates/pg-report-engine/src/inputs.rs` | fmt, formatter, message, issues, InputError, ... |
| `backend-rs/crates/pg-report-engine/src/query.rs` | scope_aliases, HavingCondition, value, sql, op, ... |
| `backend-rs/crates/pg-report-engine/src/runtime.rs` | parent_table, SeqScanNode, large_table, table, partitioned_parents, ... |
| `backend-rs/crates/pg-report-engine/src/spec.rs` | footer_chrome_code, CompareField, target_field, VectorDraw, header_chrome_code, ... |
| `backend-rs/crates/pg-report-engine/src/verifier.rs` | message, MerchantScopeViolation, CODE, VerificationOptions, published_chrome_codes |
| `backend-rs/crates/pg-search/src/query.rs` | Sha256Hex, TokenKind, as_str, types, SearchRequest, ... |
| `backend-rs/crates/pg-search/src/types.rs` | ProviderSpec, aliases, order, search_type |
| `backend-rs/crates/pg-types/src/cursor.rs` | values, CursorCodec |
| `backend-rs/crates/pg-types/src/generated/enums.rs` | Expired, error_classification_round_trips, Expired, TokenEndpoint, ProviderHeld, ... |
| `backend-rs/crates/pg-types/src/generated/meta.rs` | table, TableMeta, UuidV4, IdKind, UuidV7, ... |
| `backend-rs/crates/pg-types/src/generated/models.rs` | merchantId, updatedAt, enabled, lastError, reporterUserId, ... |
| `backend-rs/crates/pg-types/src/js_number.rs` | JsNumber, S, serializer, 0, serialize |
| `backend-rs/crates/pg-types/src/money.rs` | DecimalJs, f, fmt, 0, Empty, ... |
| `backend-rs/crates/pg-types/tests/golden_dates.rs` | Case, input, iso, kind, epoch_ms, ... |
| `backend-rs/crates/pg-types/tests/golden_json_order.rs` | File, cases, object_keys, Case, id, ... |
| `backend-rs/crates/pg-types/tests/golden_money.rs` | PrismaJson, cases, v, File |
| `backend-rs/crates/pg-upstream/src/config.rs` | Sandbox, Plane, as_str, Live |
| `backend-rs/crates/pg-upstream/src/consistency.rs` | lsn, ReadConsistency, min_lsn, consistency_exposes_its_lsn, Replica, ... |
| `backend-rs/crates/pg-upstream/src/retry.rs` | RetryPolicy, max_attempts, DEFAULT_MAX_ATTEMPTS |
| `backend-rs/crates/pg-workers/src/cases.rs` | title_key, subject_label, title_text, details_json, CaseMetadata, ... |
| `backend-rs/crates/pg-workers/src/checkpoint.rs` | CheckpointConfig, shard_id, reason, auto_repair_per_tick, total, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/audit_chain_anchor.rs` | anchor_table, the_defaults_match_the_typescript_worker, max_segments_per_tick, first_broken_id, AnchorRow, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/commission_netting.rs` | errors, CommissionNettingSummary, last_completed_date, WorkerState, over_ceiling, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/common.rs` | high_months, low_months, duplicate_aml_threshold, expiry_grace_days, revalidation_due_days, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/kyb_expiry.rs` | DueMerchant, revalidations_scheduled, KybExpiryConfig, expires_on, merchant_id, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/kyb_scan.rs` | KybScanConfig, 0, signature, the_defaults_match_the_typescript_worker, engine, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/mod.rs` | audit_chain_anchor, kyb_expiry, all_six_are_built_with_defaults_and_keep_the_order, regulatory_report, cursor_store, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/notify.rs` | contact_email, PlainAddressCipher, UserContact, email, id, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/periodic_screening.rs` | ListSweepState, BeneficialOwner, screened, score, result, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/regulatory_payloads.rs` | PeriodRange, start, end |
| `backend-rs/crates/pg-workers/src/compliance_workers/regulatory_report.rs` | errors, max_batch_lines, time_zone, RegulatoryReportConfig, v, ... |
| `backend-rs/crates/pg-workers/src/cron.rs` | seconds, LocalClock, minutes, date, weekday |
| `backend-rs/crates/pg-workers/src/expiry.rs` | ExpirySweeperConfig, default, status_constants_match_the_generated_enum, interval_ms, batch_size |
| `backend-rs/crates/pg-workers/src/inbox.rs` | PersistInboundEventResult, retryable, Retry, retryable, message, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/background_jobs.rs` | gateway_id, total_charged_amount, AdjustmentOutcome, id, supported, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/deadline.rs` | subject_type, failed, subject_id, EmergencyApproval, DeadlineSummary, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/expiry_notice.rs` | status, credentials, failed, reverified, ExpiryNoticeSummary, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/merchant_webhook.rs` | headers, secure, deadline_ms, port, status, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/mod.rs` | formatter, fmt, LifecycleWorkersConfig, _request, outbox_notification, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/notification.rs` | request, None, from_email, InApp, timeout_ms, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/outbox_notification.rs` | max_backoff_ms, new, base_backoff_ms, batch_size, pool, ... |
| `backend-rs/crates/pg-workers/src/monitor.rs` | MonitorCaseRaise, MonitorTickSummary, processed, title, failed_checks, ... |
| `backend-rs/crates/pg-workers/src/monitor_checks.rs` | sms_enabled, email_configured, lag_bytes, balance_mismatches, google_enabled, ... |
| `backend-rs/crates/pg-workers/src/notices.rs` | subject, channel, class, MerchantContact, contact_phone, ... |
| `backend-rs/crates/pg-workers/src/outbox.rs` | id, OutboxParkedEvent, failed_deliveries, unknown_topics, retention, ... |
| `backend-rs/crates/pg-workers/src/platform_workers/gateway_health.rs` | route_id, RouteHealthMode, status, status, method, ... |
| `backend-rs/crates/pg-workers/src/platform_workers/ledger.rs` | changed, consecutive, balance_guarded, interval_ms, last_scaled_at_ms, ... |
| `backend-rs/crates/pg-workers/src/platform_workers/mod.rs` | object_blob_store, ledger_shard_scaler, route_health_probe, object_dek_rewrapper, PlatformWorkersConfig, ... |
| `backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs` | gc_grace_hours, ObjectStorageWorkerConfig, sweep_allowed, holder_id, max_decrypt_bytes, ... |
| `backend-rs/crates/pg-workers/src/poll.rs` | max_duration_seconds, first_after_seconds, PollPolicy, stop_on_states, route_id, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/consistency_audit.rs` | link_ids, interval_ms, settle_ms, batch_size, ConsistencyAuditSummary, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/expiry_housekeeping.rs` | secret_scrub_after_minutes, mfa_retention_hours, invitations, HousekeepingCounts, mfa_challenges, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/join_request_expiry.rs` | decode_rows, interval_ms, max_batches_per_tick, JoinRequestExpiryConfig, id, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/journal_partition.rs` | PartitionInspection, case_sla_hours, created, months_ahead, monthly_partitions, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/mod.rs` | statement_schedule, fmt, join_request_expiry, RemainingWorkersConfig, journal_partition, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/retention.rs` | batch_size, interval_ms, max_batches_per_table, RetentionConfig, dry_run, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/statement_schedule.rs` | time_zone, grace_minutes, interval_ms, lookback_slots, source_ids, ... |
| `backend-rs/crates/pg-workers/tests/db_workers.rs` | health, configuration, HealthyVault |
| `backend-rs/crates/pg-workers/tests/enum_bind.rs` | generated_enum_binds_and_decodes |
| `backend-rs/tools/allocator-bench/src/lib.rs` | ref_id, env, ref_type, id, amount, ... |
| `core-back/engine/compliance/ReportingRuleEvaluator.ts` | ReportingPayloadCodec |
| `core-back/engine/reconciliation/StatementIngestor.ts` | XlsxParser |

## Entry Points

- `backend-rs/crates/pg-types/src/generated/models.rs::row_structs_implement_from_row`

## Connected Communities

- **backup-daemon-rs/src +79 dirs** (55 cross-edges)
- **src/routes +69 dirs** (24 cross-edges)
- **crates · push** (9 cross-edges)
- **pg-report-engine/src +1 dirs** (8 cross-edges)
- **pg-compliance/src · money4** (4 cross-edges)
- **pg-redis/src +2 dirs · parse** (4 cross-edges)
- **src/lifecycle_workers · build_communication_configurati…** (3 cross-edges)
- **pg-domain-comms/src · verify_notification_signature** (3 cross-edges)
- **routes/merchant +1 dirs · supported_version_gates** (2 cross-edges)
- **pg-compliance/src · build_from_definition** (2 cross-edges)
- **src/synthetic_seed +21 dirs** (2 cross-edges)
- **pg-redis/src +2 dirs · dedupe_evicts_the_oldest_insert…** (2 cross-edges)
- **pg-deploy-plan/src · service · diff** (2 cross-edges)
- **pg-domain-comms/src +2 dirs** (2 cross-edges)
- **routes/checkout +1 dirs · load_initiate_link** (2 cross-edges)
- **routes/admin_ledger +2 dirs** (1 cross-edges)
- **checkout-edge/tests +8 dirs** (1 cross-edges)
- **core-rs/src +1 dirs · send** (1 cross-edges)
- **src/pki +25 dirs** (1 cross-edges)
- **crates · apply_decision** (1 cross-edges)
- **pg-domain-comms/src · contains_aml_variable** (1 cross-edges)
- **src/seed +5 dirs** (1 cross-edges)
- **src/lifecycle_workers +1 dirs · deliver** (1 cross-edges)
- **pg-domain-comms/src · derive_notification_webhook_sec…** (1 cross-edges)
- **checkout-edge/tests +6 dirs** (1 cross-edges)
- **src/compliance_workers +8 dirs** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1558")
explore(operation:"context", task:"understand backup-daemon-rs/src +75 dirs", format:"gcx")
relations(operation:"usages", target:{symbol:"backend-rs/crates/pg-types/src/generated/models.rs::row_structs_implement_from_row"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
