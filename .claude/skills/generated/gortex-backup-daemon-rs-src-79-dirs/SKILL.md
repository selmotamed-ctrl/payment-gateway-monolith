---
name: gortex-backup-daemon-rs-src-79-dirs
description: "Work in the backup-daemon-rs/src +79 dirs area — 4592 symbols across 261 files (68% cohesion)"
---

# backup-daemon-rs/src +79 dirs

4592 symbols | 261 files | 68% cohesion

## When to Use

Use this skill when working on files in:
- `backend-rs/bins/admin-edge/src/auth.rs`
- `backend-rs/bins/admin-edge/src/client.rs`
- `backend-rs/bins/admin-edge/src/config.rs`
- `backend-rs/bins/admin-edge/src/contract.rs`
- `backend-rs/bins/admin-edge/src/contract_tests.rs`
- `backend-rs/bins/admin-edge/src/cron.rs`
- `backend-rs/bins/admin-edge/src/dispatch.rs`
- `backend-rs/bins/admin-edge/src/error.rs`
- `backend-rs/bins/admin-edge/src/http_tests.rs`
- `backend-rs/bins/admin-edge/src/main.rs`
- `backend-rs/bins/admin-edge/src/routes.rs`
- `backend-rs/bins/admin-edge/src/schema.rs`
- `backend-rs/bins/backup-daemon-rs/src/artifacts.rs`
- `backend-rs/bins/backup-daemon-rs/src/catalog.rs`
- `backend-rs/bins/backup-daemon-rs/src/command_runner.rs`
- `backend-rs/bins/backup-daemon-rs/src/config.rs`
- `backend-rs/bins/backup-daemon-rs/src/crypto.rs`
- `backend-rs/bins/backup-daemon-rs/src/drill.rs`
- `backend-rs/bins/backup-daemon-rs/src/engine.rs`
- `backend-rs/bins/backup-daemon-rs/src/engine/pg_native.rs`
- `backend-rs/bins/backup-daemon-rs/src/instance_lock.rs`
- `backend-rs/bins/backup-daemon-rs/src/job_queue.rs`
- `backend-rs/bins/backup-daemon-rs/src/logical_dump.rs`
- `backend-rs/bins/backup-daemon-rs/src/main.rs`
- `backend-rs/bins/backup-daemon-rs/src/object_storage.rs`
- `backend-rs/bins/backup-daemon-rs/src/pg_tools.rs`
- `backend-rs/bins/backup-daemon-rs/src/scheduler.rs`
- `backend-rs/bins/backup-daemon-rs/src/server.rs`
- `backend-rs/bins/backup-daemon-rs/src/startup.rs`
- `backend-rs/bins/backup-daemon-rs/src/util.rs`
- `backend-rs/bins/backup-daemon-rs/src/wal_archive.rs`
- `backend-rs/bins/backup-daemon-rs/src/wal_names.rs`
- `backend-rs/bins/backup-daemon-rs/tests/catalog_test.rs`
- `backend-rs/bins/backup-daemon-rs/tests/common/mod.rs`
- `backend-rs/bins/backup-daemon-rs/tests/config_test.rs`
- `backend-rs/bins/backup-daemon-rs/tests/crypto_envelope_test.rs`
- `backend-rs/bins/backup-daemon-rs/tests/job_queue_test.rs`
- `backend-rs/bins/backup-daemon-rs/tests/mtls_roles_test.rs`
- `backend-rs/bins/backup-daemon-rs/tests/pg_native_engine_test.rs`
- `backend-rs/bins/backup-daemon-rs/tests/restore_drill_test.rs`
- `backend-rs/bins/backup-daemon-rs/tests/scheduler_test.rs`
- `backend-rs/bins/backup-daemon-rs/tests/server_test.rs`
- `backend-rs/bins/backup-daemon-rs/tests/startup_test.rs`
- `backend-rs/bins/checkout-edge/src/core.rs`
- `backend-rs/bins/checkout-edge/src/error.rs`
- `backend-rs/bins/checkout-edge/src/monetary.rs`
- `backend-rs/bins/checkout-edge/tests/common/mod.rs`
- `backend-rs/bins/checkout-edge/tests/exhaustive_matrix.rs`
- `backend-rs/bins/core-rs/src/app.rs`
- `backend-rs/bins/core-rs/src/auth.rs`
- `backend-rs/bins/core-rs/src/cli/admin.rs`
- `backend-rs/bins/core-rs/src/config.rs`
- `backend-rs/bins/core-rs/src/health.rs`
- `backend-rs/bins/core-rs/src/http.rs`
- `backend-rs/bins/core-rs/src/logging.rs`
- `backend-rs/bins/core-rs/src/main.rs`
- `backend-rs/bins/core-rs/src/migrate/history.rs`
- `backend-rs/bins/core-rs/src/migrate/lint.rs`
- `backend-rs/bins/core-rs/src/migrate/status.rs`
- `backend-rs/bins/core-rs/src/routes/admin_academy/catalog.rs`
- `backend-rs/bins/core-rs/src/routes/admin_academy/progress.rs`
- `backend-rs/bins/core-rs/src/routes/admin_academy/writes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_aml.rs`
- `backend-rs/bins/core-rs/src/routes/admin_aml/list.rs`
- `backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs`
- `backend-rs/bins/core-rs/src/routes/admin_aml/view.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/transactions.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/gateways.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/platform.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/pricing.rs`
- `backend-rs/bins/core-rs/src/routes/admin_merchant360/lists.rs`
- `backend-rs/bins/core-rs/src/routes/admin_merchant360/support.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/approval_actions.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/support.rs`
- `backend-rs/bins/core-rs/src/routes/admin_report_engine/writes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/users.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/aml.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/catalog.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/settings.rs`
- `backend-rs/bins/core-rs/src/routes/auth.rs`
- `backend-rs/bins/core-rs/src/routes/checkout.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/inbound_writes.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/pay.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/service.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/tests.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/visible_rails.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/account_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/commerce_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/onboarding_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/report_catalog.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/tests.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs`
- `backend-rs/bins/core-rs/src/seed/blueprints.rs`
- `backend-rs/bins/core-rs/src/seed/data.rs`
- `backend-rs/bins/core-rs/src/seed/fake_rails.rs`
- `backend-rs/bins/core-rs/src/state.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/builders.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/context.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/dataset.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/generators/g01_admin.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/generators/g02_merchants.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/generators/g03_gateway.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/generators/g04_links_attempts.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/generators/g05_ledger.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/invariants.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/ledger.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/lifecycle.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/money.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/prng.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/timeline.rs`
- `backend-rs/bins/core-rs/src/worker_runtime.rs`
- `backend-rs/bins/core-rs/src/workers.rs`
- `backend-rs/bins/fake-rails-rs/src/accounts.rs`
- `backend-rs/bins/fake-rails-rs/src/config.rs`
- `backend-rs/bins/fake-rails-rs/src/crypto.rs`
- `backend-rs/bins/fake-rails-rs/src/main.rs`
- `backend-rs/bins/fake-rails-rs/src/rails.rs`
- `backend-rs/bins/fake-rails-rs/src/state.rs`
- `backend-rs/bins/fake-rails-rs/src/statements.rs`
- `backend-rs/bins/merchant-edge/src/config.rs`
- `backend-rs/bins/merchant-edge/src/error.rs`
- `backend-rs/bins/merchant-edge/src/forward.rs`
- `backend-rs/bins/merchant-edge/src/handlers.rs`
- `backend-rs/bins/merchant-edge/src/routes.rs`
- `backend-rs/bins/merchant-edge/src/upstream.rs`
- `backend-rs/bins/merchant-edge/tests/client_build.rs`
- `backend-rs/bins/merchant-edge/tests/common/mod.rs`
- `backend-rs/bins/merchant-edge/tests/inventory.rs`
- `backend-rs/bins/merchant-edge/tests/mtls_handshake.rs`
- `backend-rs/bins/object-storage-daemon-rs/src/main.rs`
- `backend-rs/bins/pgctl/src/commands_provision.rs`
- `backend-rs/bins/pgctl/src/pki/inventory.rs`
- `backend-rs/bins/pgctl/src/pki/storage.rs`
- `backend-rs/bins/pgctl/src/release/manifest.rs`
- `backend-rs/bins/pgctl/src/ssh/mod.rs`
- `backend-rs/crates/pg-compliance/src/context.rs`
- `backend-rs/crates/pg-compliance/src/xml.rs`
- `backend-rs/crates/pg-config/src/lib.rs`
- `backend-rs/crates/pg-db/src/leader.rs`
- `backend-rs/crates/pg-deploy-config/src/import_env.rs`
- `backend-rs/crates/pg-deploy-config/src/model.rs`
- `backend-rs/crates/pg-deploy-config/src/ports.rs`
- `backend-rs/crates/pg-deploy-plan/src/lib.rs`
- `backend-rs/crates/pg-deploy-plan/src/plan.rs`
- `backend-rs/crates/pg-deploy-plan/src/route.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/audit_log.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/clamav.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/mod.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/model.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/pgbouncer.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/postgres.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/redact.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/redis.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/settings.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/tests.rs`
- `backend-rs/crates/pg-deploy-plan/src/verify.rs`
- `backend-rs/crates/pg-domain-academy/src/exam.rs`
- `backend-rs/crates/pg-domain-academy/src/time.rs`
- `backend-rs/crates/pg-domain-auth/src/authorities.rs`
- `backend-rs/crates/pg-domain-auth/src/error.rs`
- `backend-rs/crates/pg-domain-auth/src/principal.rs`
- `backend-rs/crates/pg-domain-comms/src/tipping_off.rs`
- `backend-rs/crates/pg-domain-flow/src/error.rs`
- `backend-rs/crates/pg-domain-flow/src/lib.rs`
- `backend-rs/crates/pg-domain-flow/src/phase.rs`
- `backend-rs/crates/pg-domain-flow/src/slots.rs`
- `backend-rs/crates/pg-domain-flow/src/status.rs`
- `backend-rs/crates/pg-domain-flow/src/transition.rs`
- `backend-rs/crates/pg-domain-recon/src/context.rs`
- `backend-rs/crates/pg-edge/src/headers.rs`
- `backend-rs/crates/pg-edge/src/multipart.rs`
- `backend-rs/crates/pg-edge/src/session_cookie.rs`
- `backend-rs/crates/pg-egress/src/body.rs`
- `backend-rs/crates/pg-egress/src/credentials.rs`
- `backend-rs/crates/pg-egress/src/executor.rs`
- `backend-rs/crates/pg-egress/tests/executor.rs`
- `backend-rs/crates/pg-egress/tests/support/mod.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters/egress.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters/provider.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters/sinks.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters/slots.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters/store.rs`
- `backend-rs/crates/pg-flow-engine/src/compute.rs`
- `backend-rs/crates/pg-flow-engine/src/crypto_profile.rs`
- `backend-rs/crates/pg-flow-engine/src/engine.rs`
- `backend-rs/crates/pg-flow-engine/src/error.rs`
- `backend-rs/crates/pg-flow-engine/src/materialize.rs`
- `backend-rs/crates/pg-flow-engine/src/ports.rs`
- `backend-rs/crates/pg-flow-engine/src/schema.rs`
- `backend-rs/crates/pg-flow-engine/src/selector.rs`
- `backend-rs/crates/pg-flow-engine/src/step.rs`
- `backend-rs/crates/pg-flow-engine/src/transform.rs`
- `backend-rs/crates/pg-flow-engine/tests/adapters_db.rs`
- `backend-rs/crates/pg-flow-engine/tests/rails.rs`
- `backend-rs/crates/pg-flow-engine/tests/support/mod.rs`
- `backend-rs/crates/pg-gov-exec/src/commerce.rs`
- `backend-rs/crates/pg-gov-exec/src/common.rs`
- `backend-rs/crates/pg-gov-exec/src/support.rs`
- `backend-rs/crates/pg-guard/src/merchant_screening.rs`
- `backend-rs/crates/pg-guard/src/money.rs`
- `backend-rs/crates/pg-guard/src/pipeline.rs`
- `backend-rs/crates/pg-guard/src/screening.rs`
- `backend-rs/crates/pg-http/src/error.rs`
- `backend-rs/crates/pg-http/src/responder.rs`
- `backend-rs/crates/pg-ledger/src/poster.rs`
- `backend-rs/crates/pg-ledger/src/template.rs`
- `backend-rs/crates/pg-mtls/src/lib.rs`
- `backend-rs/crates/pg-objstore/src/blob_store.rs`
- `backend-rs/crates/pg-office/src/disposition.rs`
- `backend-rs/crates/pg-office/src/docx.rs`
- `backend-rs/crates/pg-office/src/error.rs`
- `backend-rs/crates/pg-office/src/xlsx.rs`
- `backend-rs/crates/pg-report-engine/src/executor.rs`
- `backend-rs/crates/pg-report-engine/src/preview.rs`
- `backend-rs/crates/pg-report-engine/src/sql.rs`
- `backend-rs/crates/pg-report-engine/src/time.rs`
- `backend-rs/crates/pg-report-engine/src/transform.rs`
- `backend-rs/crates/pg-report-engine/src/verifier.rs`
- `backend-rs/crates/pg-types/src/generated/meta.rs`
- `backend-rs/crates/pg-types/src/generated/models.rs`
- `backend-rs/crates/pg-types/src/ids.rs`
- `backend-rs/crates/pg-types/tests/golden_json_order.rs`
- `backend-rs/crates/pg-upstream/src/path.rs`
- `backend-rs/crates/pg-upstream/src/pool.rs`
- `backend-rs/crates/pg-workers/src/cases.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/commission_netting.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/common.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/kyb_scan.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/mod.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/notify.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/periodic_screening.rs`
- `backend-rs/crates/pg-workers/src/expiry.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/background_jobs.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/mod.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/notification.rs`
- `backend-rs/crates/pg-workers/src/monitor.rs`
- `backend-rs/crates/pg-workers/src/outbox.rs`
- `backend-rs/crates/pg-workers/src/platform_workers/gateway_health.rs`
- `backend-rs/crates/pg-workers/src/platform_workers/ledger.rs`
- `backend-rs/crates/pg-workers/src/platform_workers/mod.rs`
- `backend-rs/crates/pg-workers/src/poll.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/expiry_housekeeping.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/join_request_expiry.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/journal_partition.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/mod.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/retention.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/statement_schedule.rs`
- `backend-rs/crates/pg-workers/src/runtime.rs`
- `backend-rs/crates/pg-workers/tests/db_workers.rs`
- `backend-rs/tools/allocator-bench/benches/alloc.rs`
- `backend-rs/tools/allocator-bench/src/lib.rs`
- `backend-rs/tools/allocator-bench/src/main.rs`
- `companion-app/src/features/settings/SettingsPage.vue`
- `core-back/engine/workers/ExpirySweeperWorker.ts`
- `core-back/engine/workers/RefundInquiry.ts`
- `deploy/backup-daemon/src/catalogMirror.ts`
- `deploy/stress/probes.ts`

## Key Files

| File | Symbols |
|------|---------|
| `backend-rs/bins/admin-edge/src/auth.rs` | roles_of, authorization |
| `backend-rs/bins/admin-edge/src/client.rs` | method, headers, CoreRequest, retry, idempotency_key, ... |
| `backend-rs/bins/admin-edge/src/config.rs` | load |
| `backend-rs/bins/admin-edge/src/contract.rs` | gateway_flows_split_steps_by_phase_and_generate_tokens |
| `backend-rs/bins/admin-edge/src/contract_tests.rs` | every_mapper_only_emits_core_keys_and_required_fields, user_create_never_forwards_credentials |
| `backend-rs/bins/admin-edge/src/cron.rs` | rejects_invalid_syntax_and_ranges, analyze_cron, expression, accepts_daily_and_step_expressions |
| `backend-rs/bins/admin-edge/src/dispatch.rs` | query, scalar_query |
| `backend-rs/bins/admin-edge/src/error.rs` | envelope |
| `backend-rs/bins/admin-edge/src/http_tests.rs` | request, _timeout, node, send |
| `backend-rs/bins/admin-edge/src/main.rs` | load_config, serve |
| `backend-rs/bins/admin-edge/src/routes.rs` | map, map |
| `backend-rs/bins/admin-edge/src/schema.rs` | schema, Field, nullable, presence, name |
| `backend-rs/bins/backup-daemon-rs/src/artifacts.rs` | get_buffer, key |
| `backend-rs/bins/backup-daemon-rs/src/catalog.rs` | file_system, options, message, runs, max_runs, ... |
| `backend-rs/bins/backup-daemon-rs/src/command_runner.rs` | stderr, args, CommandError, command, arguments_reach_the_child_without_a_shell, ... |
| `backend-rs/bins/backup-daemon-rs/src/config.rs` | redis_url, full_cron, wal_streaming_enabled, redact_text, wal_client_cns, ... |
| `backend-rs/bins/backup-daemon-rs/src/crypto.rs` | key_hex, signature, hmac_key_from_hex, payload, payload, ... |
| `backend-rs/bins/backup-daemon-rs/src/drill.rs` | row, after_json, signing_payload, report_signature, balance_mismatches, ... |
| `backend-rs/bins/backup-daemon-rs/src/engine.rs` | config, target, repository, BackupEngine, overview_health, ... |
| `backend-rs/bins/backup-daemon-rs/src/engine/pg_native.rs` | cluster, prune_target, overview_health, new, age_cutoff_ms, ... |
| `backend-rs/bins/backup-daemon-rs/src/instance_lock.rs` | release |
| `backend-rs/bins/backup-daemon-rs/src/job_queue.rs` | drain, max_entries, queued_count, kind, max_queued, ... |
| `backend-rs/bins/backup-daemon-rs/src/logical_dump.rs` | write_manifest, started_at, ManifestInput, backup_id, skip_if_missing, ... |
| `backend-rs/bins/backup-daemon-rs/src/main.rs` | cli_clock, serve, catalog, trigger, target, ... |
| `backend-rs/bins/backup-daemon-rs/src/object_storage.rs` | manifest, parity_requires_an_exact_active_set, hash, id, object, ... |
| `backend-rs/bins/backup-daemon-rs/src/pg_tools.rs` | config, endpoint, config, base_backup_uses_the_pg18_incremental_flag_and_no_password_on_argv, config, ... |
| `backend-rs/bins/backup-daemon-rs/src/scheduler.rs` | run_backup, self, engine, run_queued, jobs, ... |
| `backend-rs/bins/backup-daemon-rs/src/server.rs` | drill_runner, issued_ids, fallback, ok_status, catalog, ... |
| `backend-rs/bins/backup-daemon-rs/src/startup.rs` | jobs, restore_job_state, catalog |
| `backend-rs/bins/backup-daemon-rs/src/util.rs` | write_file_atomic, path, stable_json, data, value, ... |
| `backend-rs/bins/backup-daemon-rs/src/wal_archive.rs` | pending_count |
| `backend-rs/bins/backup-daemon-rs/src/wal_names.rs` | an_idle_database_does_not_alarm, parse_wal_archive_status, current_wal_file, wal_segment_number, stdout, ... |
| `backend-rs/bins/backup-daemon-rs/tests/catalog_test.rs` | drills_are_listed_newest_first_with_a_latest_accessor, an_existing_local_catalog_is_not_overwritten_by_the_mirror, prunes_old_records_according_to_retention_limits, the_mirror_falls_back_to_the_next_tier_and_never_blocks_catalog_writes, default_policy, ... |
| `backend-rs/bins/backup-daemon-rs/tests/common/mod.rs` | id, options, make_drill_report, audit_rows, command, ... |
| `backend-rs/bins/backup-daemon-rs/tests/config_test.rs` | replication_and_audit_passwords_are_secrets, redacts_credentials_from_objects_and_free_text |
| `backend-rs/bins/backup-daemon-rs/tests/crypto_envelope_test.rs` | unsigned_manifest, a_missing_truncated_non_hex_or_wrong_key_signature_fails_closed, signed_manifests_verify_and_every_field_is_covered |
| `backend-rs/bins/backup-daemon-rs/tests/job_queue_test.rs` | kind, job, a_bounded_queue_refuses_new_work_with_queue_full, queue, idempotency_keys_deduplicate_within_a_scope_and_are_independent_across_scopes, ... |
| `backend-rs/bins/backup-daemon-rs/tests/mtls_roles_test.rs` | identity, cns, the_control_plane_matches_subject_cn_or_dns_san, the_control_plane_wins_when_a_certificate_is_in_both_lists, sans |
| `backend-rs/bins/backup-daemon-rs/tests/pg_native_engine_test.rs` | any_file_other_than_the_expected_three_is_an_extra_tablespace |
| `backend-rs/bins/backup-daemon-rs/tests/restore_drill_test.rs` | computes_the_documented_canonical_sha256_payload, verifies_rows_hashed_by_the_trigger_over_jsonb_text |
| `backend-rs/bins/backup-daemon-rs/tests/scheduler_test.rs` | scheduler_with, scheduler_state_reports_enabled_and_next_slots, F, drill, engine, ... |
| `backend-rs/bins/backup-daemon-rs/tests/server_test.rs` | engine, create_default_policy_with_now |
| `backend-rs/bins/backup-daemon-rs/tests/startup_test.rs` | a_queued_or_running_run_is_failed_and_its_key_is_dropped_so_the_retry_runs_fresh, a_drill_that_finished_keeps_its_idempotency_key, catalog_and_jobs, a_retry_after_a_crash_starts_a_fresh_job_but_a_finished_job_is_still_deduplicated |
| `backend-rs/bins/checkout-edge/src/core.rs` | call, build_request, consistency_header, lsn, headers, ... |
| `backend-rs/bins/checkout-edge/src/error.rs` | to_response, envelope |
| `backend-rs/bins/checkout-edge/src/monetary.rs` | payload, find_at, path, budget, depth |
| `backend-rs/bins/checkout-edge/tests/common/mod.rs` | node_url, record |
| `backend-rs/bins/checkout-edge/tests/exhaustive_matrix.rs` | every_forbidden_name_is_refused_in_every_case_variant, inbound_header_allow_list_keeps_only_the_signature_headers |
| `backend-rs/bins/core-rs/src/app.rs` | state, dispatch, request, payload |
| `backend-rs/bins/core-rs/src/auth.rs` | client_ip, string_arrays_ignore_non_strings, bearer_token, bearer_parsing_is_case_insensitive_and_trims, headers, ... |
| `backend-rs/bins/core-rs/src/cli/admin.rs` | password, parse_create_admin, validate_password, password, password_policy_matches_ts, ... |
| `backend-rs/bins/core-rs/src/config.rs` | drained_externally, queue_drain_gate_matches_the_ts_rule, background_jobs_enabled, worker_enabled, assert_background_job_queue_drainable |
| `backend-rs/bins/core-rs/src/health.rs` | now, threshold_ms, unavailable_queue_is_degraded_and_names_the_reason, state, enabled, ... |
| `backend-rs/bins/core-rs/src/http.rs` | request, response, response, meta, RequestMeta, ... |
| `backend-rs/bins/core-rs/src/logging.rs` | duration_ms, client_ip, channel_is_derived_from_the_path, path, short_id_is_six_base36_characters, ... |
| `backend-rs/bins/core-rs/src/main.rs` | serve, shutdown_signal, worker_count |
| `backend-rs/bins/core-rs/src/migrate/history.rs` | names, imported_history_is_complete_and_ordered |
| `backend-rs/bins/core-rs/src/migrate/lint.rs` | a_new_migration_is_not_silently_baselined, imported_history_has_no_unbaselined_findings |
| `backend-rs/bins/core-rs/src/migrate/status.rs` | name, finished_applied_rows_are_not_pending, conn, pending, failed, ... |
| `backend-rs/bins/core-rs/src/routes/admin_academy/catalog.rs` | eligibility_lists_foundation_lessons_and_labs, lessons, now, team_status_precedence_and_last_activity, Catalog, ... |
| `backend-rs/bins/core-rs/src/routes/admin_academy/progress.rs` | best_score, exam_id, malformed_entries_are_dropped_not_rendered, Badge, value, ... |
| `backend-rs/bins/core-rs/src/routes/admin_academy/writes.rs` | values, revoke_certificate, started_at, stored_json_round_trips_the_server_state, user_id, ... |
| `backend-rs/bins/core-rs/src/routes/admin_aml.rs` | shape, partial |
| `backend-rs/bins/core-rs/src/routes/admin_aml/list.rs` | merge_incident_search, incident_ids, search_columns, search, built |
| `backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs` | content_disposition_matches_the_ts_rfc5986_shape, fixture_dates_are_utc, route_table_resolves_static_and_dynamic_paths |
| `backend-rs/bins/core-rs/src/routes/admin_aml/view.rs` | maps, approval_state, case, outputs, redact_config_json, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/transactions.rs` | decimal_filters_accept_the_ts_grammar, matches_decimal_query, value |
| `backend-rs/bins/core-rs/src/routes/admin_extras/gateways.rs` | versions, pending_version |
| `backend-rs/bins/core-rs/src/routes/admin_extras/platform.rs` | value_json, key, redact_settings_row |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/pricing.rs` | velocity_list, state, _request |
| `backend-rs/bins/core-rs/src/routes/admin_merchant360/lists.rs` | column_maps_keep_enum_sorts_and_text_filters_apart |
| `backend-rs/bins/core-rs/src/routes/admin_merchant360/support.rs` | pool, query, dedicated_audit_database, event, allowed, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/approval_actions.rs` | updated_by, policy, put_backup_policy |
| `backend-rs/bins/core-rs/src/routes/admin_operations/support.rs` | decimal_query_text, value, decimal_filter_matches_the_ts_regex |
| `backend-rs/bins/core-rs/src/routes/admin_report_engine/writes.rs` | sensitive_input_keys_follow_the_ts_word_rules, key, redact_inputs, is_sensitive_input_key, inputs |
| `backend-rs/bins/core-rs/src/routes/admin_system.rs` | users_list_and_detail_never_expose_secrets |
| `backend-rs/bins/core-rs/src/routes/admin_system/users.rs` | public_progress_drops_server_state_and_expired_sessions |
| `backend-rs/bins/core-rs/src/routes/admin_writes/aml.rs` | value, parse_money, money_regex_rejects_overflow_and_extra_decimals |
| `backend-rs/bins/core-rs/src/routes/admin_writes/catalog.rs` | validate_flow_transforms, flows |
| `backend-rs/bins/core-rs/src/routes/admin_writes/settings.rs` | format_from_address, config |
| `backend-rs/bins/core-rs/src/routes/auth.rs` | request, has_request_id |
| `backend-rs/bins/core-rs/src/routes/checkout.rs` | split_ratio_json, rail_whitelist, application_rail_whitelist, merchant_id, description, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/inbound_writes.rs` | CallbackFailure, code, verifier, transient_failures_are_retried_and_verdicts_are_not, message, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs` | load_settlement_target, pool, outcome, pool, 0, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/pay.rs` | fallback_breakdown, rail_fields, min_fee, min, profile_fees, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/service.rs` | engine, attempt |
| `backend-rs/bins/core-rs/src/routes/checkout/tests.rs` | policies_cover_the_eight_new_routes_and_the_channel_health |
| `backend-rs/bins/core-rs/src/routes/checkout/visible_rails.rs` | link_rail_whitelist, now, application_rail_whitelist, catalog, effective_health, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/account_writes.rs` | request, merchant_actor, state, patch, user_id, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs` | build_admin_ui_authorities_map, authorities, merchant_user_info, user, user, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/commerce_writes.rs` | sandbox, application, sample_catalog, route, state, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/onboarding_writes.rs` | subject, screen_local, entries, subject_completeness_rules_match_the_handler, status, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/report_catalog.rs` | spec, state, platform_chrome, platform, entries, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs` | application_ids, binding, model, model_date_column, merchant_catalog, ... |
| `backend-rs/bins/core-rs/src/routes/sandbox/tests.rs` | mounts_every_sandbox_get_route_once_with_sandbox_metadata |
| `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs` | item, NewItem, source, insert_item, attempt_id, ... |
| `backend-rs/bins/core-rs/src/seed/blueprints.rs` | normalize_route_scope, route_scope_drops_only_empty_arrays, scope |
| `backend-rs/bins/core-rs/src/seed/data.rs` | the_contract_counts_are_the_typescript_ones |
| `backend-rs/bins/core-rs/src/seed/fake_rails.rs` | extra, allowed_hosts_for, from_env, value, allowed_hosts_are_deduplicated_and_keep_loopback, ... |
| `backend-rs/bins/core-rs/src/state.rs` | Leader, pools, log_sink, uptime_seconds, f, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/builders.rs` | account_type, context, ctx, system_accounts_are_created_once, account, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/context.rs` | Failed, Conflict, CredentialRef, AttemptKind, merchant_id, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/dataset.rs` | merchants, reporting_rules, payment_attempts, users, name, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/generators/g01_admin.rs` | generate_admin_and_staff, ctx |
| `backend-rs/bins/core-rs/src/synthetic_seed/generators/g02_merchants.rs` | ctx, CumulativeDay, days, cumulative, outcome, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/generators/g03_gateway.rs` | generate_route_health, url, unknowns, ctx, Bucket, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/generators/g04_links_attempts.rs` | Call, assigned_wallet_id, Failed, id, mode, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/generators/g05_ledger.rs` | checkpoints_are_gapless_and_balanced |
| `backend-rs/bins/core-rs/src/synthetic_seed/invariants.rs` | refs, external_ids |
| `backend-rs/bins/core-rs/src/synthetic_seed/ledger.rs` | is_merchant_scoped, as_str, is_gateway_scoped |
| `backend-rs/bins/core-rs/src/synthetic_seed/lifecycle.rs` | is_allowed_transition, invalid_path_step, table_covers_every_status, to, path, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/money.rs` | calc_type, CommissionProfileLike, flat_fee, commission, payer_surcharge, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/prng.rs` | weights, weighted_ignores_zero_weights, T, weighted |
| `backend-rs/bins/core-rs/src/synthetic_seed/timeline.rs` | year, ramadan_window |
| `backend-rs/bins/core-rs/src/worker_runtime.rs` | object_blob_store, state, monitor_checks, snapshot, is_running, ... |
| `backend-rs/bins/core-rs/src/workers.rs` | is_empty, all, len |
| `backend-rs/bins/fake-rails-rs/src/accounts.rs` | connection, account, roll_daily_spent |
| `backend-rs/bins/fake-rails-rs/src/config.rs` | weak_secret_detection_matches_ts, weak_secret_reason, value |
| `backend-rs/bins/fake-rails-rs/src/crypto.rs` | CanonicalizationMode, parse, mode, SortedValuesHash, TemplateString, ... |
| `backend-rs/bins/fake-rails-rs/src/main.rs` | serve, config |
| `backend-rs/bins/fake-rails-rs/src/rails.rs` | percent_decode, actual, match_path, value, percent_decoding_handles_utf8_and_plus, ... |
| `backend-rs/bins/fake-rails-rs/src/state.rs` | clone |
| `backend-rs/bins/fake-rails-rs/src/statements.rs` | statement_xlsx, lines, gateway_code |
| `backend-rs/bins/merchant-edge/src/config.rs` | fmt, sandbox, formatter, live, for_embedding |
| `backend-rs/bins/merchant-edge/src/error.rs` | core_envelope, payload, CoreEnvelope, auth_required |
| `backend-rs/bins/merchant-edge/src/forward.rs` | prepared, query, spec, scalar_query, app, ... |
| `backend-rs/bins/merchant-edge/src/handlers.rs` | req, prepared, app, now_ms, dispute_evidence |
| `backend-rs/bins/merchant-edge/src/routes.rs` | params_are_decoded_and_re_encoded |
| `backend-rs/bins/merchant-edge/src/upstream.rs` | new, clear, request, open_stream, config, ... |
| `backend-rs/bins/merchant-edge/tests/client_build.rs` | the_transport_reports_the_configured_sandbox_plane, paths, config, unreadable_mtls_material_is_a_startup_error, the_mtls_client_builds_after_installing_the_crypto_provider |
| `backend-rs/bins/merchant-edge/tests/common/mod.rs` | send, request |
| `backend-rs/bins/merchant-edge/tests/inventory.rs` | every_inventory_route_is_registered, the_inventory_has_the_documented_merchant_route_count, inventory, the_table_only_adds_the_documented_sandbox_wildcard |
| `backend-rs/bins/merchant-edge/tests/mtls_handshake.rs` | a_client_outside_the_internal_ca_fails_closed, the_edge_completes_a_tls13_mtls_call_with_the_expected_headers |
| `backend-rs/bins/object-storage-daemon-rs/src/main.rs` | worker_count, error, io_err, main, serve |
| `backend-rs/bins/pgctl/src/commands_provision.rs` | plan, exit_for |
| `backend-rs/bins/pgctl/src/pki/inventory.rs` | spec, spec_of, entry, status, entry_from_status |
| `backend-rs/bins/pgctl/src/pki/storage.rs` | external_storage_and_no_redis_are_reported |
| `backend-rs/bins/pgctl/src/release/manifest.rs` | binaries, version, sbom_for, commit |
| `backend-rs/bins/pgctl/src/ssh/mod.rs` | host, from_host |
| `backend-rs/crates/pg-compliance/src/context.rs` | recompute_counts |
| `backend-rs/crates/pg-compliance/src/xml.rs` | the_tokenizer_parses_attributes_text_and_cdata, facets, code_lists, index_paths, node, ... |
| `backend-rs/crates/pg-config/src/lib.rs` | load_default |
| `backend-rs/crates/pg-db/src/leader.rs` | database_url, pgbouncer_enabled, verify_session_safety_error, session_safety_refuses_the_transaction_pool, leader_url |
| `backend-rs/crates/pg-deploy-config/src/import_env.rs` | ssh_user, node, upsert_host, config, env_parser_handles_quotes_and_inline_comments, ... |
| `backend-rs/crates/pg-deploy-config/src/model.rs` | environment, new |
| `backend-rs/crates/pg-deploy-config/src/ports.rs` | every_documented_port_has_a_unique_name, backend_listeners_do_not_collide |
| `backend-rs/crates/pg-deploy-plan/src/lib.rs` | example |
| `backend-rs/crates/pg-deploy-plan/src/plan.rs` | replicas, host, single_host, names_starting_with, portal, ... |
| `backend-rs/crates/pg-deploy-plan/src/route.rs` | workers_document, plan, role, mixed_impl_plans_both_cores_and_pools, plan, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/audit_log.rs` | right, shared_cluster, shared, kind, topology, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/clamav.rs` | disabled_and_external_modes_plan_nothing, config, a_small_stream_limit_is_rejected, topology, config, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/mod.rs` | mode, config, plan, plan_all_storage, overrides, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/model.rs` | environment, ProvisionPlan, target, code, steps, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/pgbouncer.rs` | config, pgbouncer_plan_has_aliases_tls_and_login_checks, mode, disabled_pooler_is_a_no_op_with_a_note, plan_pgbouncer, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/postgres.rs` | topology, value, topology, findings, settings, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/redact.rs` | redact_text, value, redact_line, inline_credentials_are_masked, credential_named_fields_are_masked, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/redis.rs` | config, topology, sentinel_plan_has_three_instances_only_when_requested, settings, sentinel_targets, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/settings.rs` | from_config, primary, writer, audit, redis, ... |
| `backend-rs/crates/pg-deploy-plan/src/storage/tests.rs` | mode, plans, a_plan_with_an_inline_credential_is_redacted_on_output, redis_plan_is_tls_only_and_audit_is_append_only |
| `backend-rs/crates/pg-deploy-plan/src/verify.rs` | every_service_has_exactly_one_check |
| `backend-rs/crates/pg-domain-academy/src/exam.rs` | percent_rounds_half_up, is_correct, answer, question, Number, ... |
| `backend-rs/crates/pg-domain-academy/src/time.rs` | to_iso_string, days, days_from_civil, from_millis, as_millis, ... |
| `backend-rs/crates/pg-domain-auth/src/authorities.rs` | parse_authorities_accepts_arrays_and_enabled_maps, value, authorities, parse_authorities, build_ui_authorities_map |
| `backend-rs/crates/pg-domain-auth/src/error.rs` | to_envelope |
| `backend-rs/crates/pg-domain-auth/src/principal.rs` | as_merchant_principal |
| `backend-rs/crates/pg-domain-comms/src/tipping_off.rs` | redaction_drops_sensitive_keys_for_non_internal_classes, class, payload, sensitive_keys_match_the_ts_regex, redact_aml_payload, ... |
| `backend-rs/crates/pg-domain-flow/src/error.rs` | to_envelope, terminal_cannot_finalize, transition_error_message_matches_the_engine, from, invalid_transition, ... |
| `backend-rs/crates/pg-domain-flow/src/lib.rs` | successful_payment_then_refund_then_dispute |
| `backend-rs/crates/pg-domain-flow/src/phase.rs` | as_str, Verifying, Succeeded, ALL, CanonicalStepStatus, ... |
| `backend-rs/crates/pg-domain-flow/src/slots.rs` | Expired, link, can_commit, Pending, Committed, ... |
| `backend-rs/crates/pg-domain-flow/src/status.rs` | as_str, ALL, success_rate_sets_match_the_dashboard_rule, formatter, Failed, ... |
| `backend-rs/crates/pg-domain-flow/src/transition.rs` | effective_status_transition, Idempotent, same_status_is_idempotent_before_the_table, status, table_matches_the_engine_golden_vector, ... |
| `backend-rs/crates/pg-domain-recon/src/context.rs` | resolve, source, line, attempt |
| `backend-rs/crates/pg-edge/src/headers.rs` | content_length_is_recomputed, length, set_content_length, stripping_removes_framing_and_keeps_application_headers, headers |
| `backend-rs/crates/pg-edge/src/multipart.rs` | total_bytes |
| `backend-rs/crates/pg-edge/src/session_cookie.rs` | payload, audiences |
| `backend-rs/crates/pg-egress/src/body.rs` | body_kinds_describe_themselves, is_json_object, an_empty_body_has_no_bytes, is_none |
| `backend-rs/crates/pg-egress/src/credentials.rs` | timestamp_seconds, is_empty, first, signed_payload, body, ... |
| `backend-rs/crates/pg-egress/src/executor.rs` | money_uncertain, gateway_id, ca_pem, RotatedRefreshToken, persist, ... |
| `backend-rs/crates/pg-egress/tests/executor.rs` | rotation, persist |
| `backend-rs/crates/pg-egress/tests/support/mod.rs` | require_client_certificate, server_config, host, generate, client_credentials |
| `backend-rs/crates/pg-flow-engine/src/adapters/egress.rs` | credentials, resolver, body, request, send, ... |
| `backend-rs/crates/pg-flow-engine/src/adapters/provider.rs` | database_error, error |
| `backend-rs/crates/pg-flow-engine/src/adapters/sinks.rs` | kind, case_kinds_match_the_prisma_enum, case_kind, conn, open_on, ... |
| `backend-rs/crates/pg-flow-engine/src/adapters/slots.rs` | currency, link_id, conn, route_to_suspense, suspense_account_id, ... |
| `backend-rs/crates/pg-flow-engine/src/adapters/store.rs` | attempt_id, status, terminal_partition_matches_the_ts_guard, patch, is_terminal_status, ... |
| `backend-rs/crates/pg-flow-engine/src/compute.rs` | scale_to_int, factor, amount |
| `backend-rs/crates/pg-flow-engine/src/crypto_profile.rs` | profile_from_parts, profile, sign_payload, profile_parts_parse_the_stored_names, secret_key_ref, ... |
| `backend-rs/crates/pg-flow-engine/src/engine.rs` | attempt, on_state_conflict, transition, initiate_with_candidates, result, ... |
| `backend-rs/crates/pg-flow-engine/src/error.rs` | expected, details, code, fmt, engine_messages_match_the_ts_strings, ... |
| `backend-rs/crates/pg-flow-engine/src/materialize.rs` | value, attempt, to_status_rule, warning, flow_selection_follows_the_ts_precedence, ... |
| `backend-rs/crates/pg-flow-engine/src/ports.rs` | clear_substatus, otp_attempts, 0, attempt_id, attempt_id, ... |
| `backend-rs/crates/pg-flow-engine/src/schema.rs` | parse, CryptoSignature, ReadOnly, RouteMeta, Now, ... |
| `backend-rs/crates/pg-flow-engine/src/selector.rs` | substitute_path_parameters, parameters, target, validate_final_url, source, ... |
| `backend-rs/crates/pg-flow-engine/src/step.rs` | rule_matched, started, contains_xml_entity, started, allow_any_host, ... |
| `backend-rs/crates/pg-flow-engine/src/transform.rs` | store_as, TransformUsage, pipes, path |
| `backend-rs/crates/pg-flow-engine/tests/adapters_db.rs` | compare_and_set_status_writes_detect_a_stale_reader |
| `backend-rs/crates/pg-flow-engine/tests/rails.rs` | a_duplicate_verified_callback_settles_once, visible_rail_selection_skips_paused_and_open_breakers |
| `backend-rs/crates/pg-flow-engine/tests/support/mod.rs` | dec, _channel, accept, fields, logs, ... |
| `backend-rs/crates/pg-gov-exec/src/commerce.rs` | to_json, now |
| `backend-rs/crates/pg-gov-exec/src/common.rs` | subject_type, domain_checker_roles, domain_checker_table_matches_the_typescript |
| `backend-rs/crates/pg-gov-exec/src/support.rs` | row, row_opt_text, column |
| `backend-rs/crates/pg-guard/src/merchant_screening.rs` | merchant_id, persist_outcome, result, strongest_result_is_used_for_the_report, now, ... |
| `backend-rs/crates/pg-guard/src/money.rs` | value, round_money |
| `backend-rs/crates/pg-guard/src/pipeline.rs` | trigger_reason, merchant, hot_path_screening_fails_closed_without_a_local_list, find_link_id_by_key, request, ... |
| `backend-rs/crates/pg-guard/src/screening.rs` | PotentialMatch, ScreeningSubjectInput, identifier, matches, ScreeningMatch, ... |
| `backend-rs/crates/pg-http/src/error.rs` | to_envelope, to_json |
| `backend-rs/crates/pg-http/src/responder.rs` | req, _st, respond_to |
| `backend-rs/crates/pg-ledger/src/poster.rs` | PostResult, amount, options, idempotent, post_entry, ... |
| `backend-rs/crates/pg-ledger/src/template.rs` | to_unresolved_domain_template |
| `backend-rs/crates/pg-mtls/src/lib.rs` | server_config, server_key, f, ServerTls, server_cert, ... |
| `backend-rs/crates/pg-objstore/src/blob_store.rs` | bucket, rel_path, read_bytes |
| `backend-rs/crates/pg-office/src/disposition.rs` | file_name, kind, an_empty_or_symbol_only_name_falls_back, as_str, ascii, ... |
| `backend-rs/crates/pg-office/src/docx.rs` | validate |
| `backend-rs/crates/pg-office/src/error.rs` | DuplicateSectionKey, 0, column, UnknownTotalColumn, row, ... |
| `backend-rs/crates/pg-office/src/xlsx.rs` | a_missing_required_cell_is_rejected, is_numeric, key, column_types_keep_the_ts_wire_values, numeric_values, ... |
| `backend-rs/crates/pg-report-engine/src/executor.rs` | asset_bundle_id, host, row, actor, redact_pii_row, ... |
| `backend-rs/crates/pg-report-engine/src/preview.rs` | build_mock_execution, assets, collect_image_assets, request, urls |
| `backend-rs/crates/pg-report-engine/src/sql.rs` | to_json |
| `backend-rs/crates/pg-report-engine/src/time.rs` | now_epoch_ms |
| `backend-rs/crates/pg-report-engine/src/transform.rs` | contains_key, FlagMap, key |
| `backend-rs/crates/pg-report-engine/src/verifier.rs` | section_field_references, initial_field_registry, spec, section |
| `backend-rs/crates/pg-types/src/generated/meta.rs` | table_metadata_is_unique |
| `backend-rs/crates/pg-types/src/generated/models.rs` | RouteHealthProbe, id, reason, gatewayVersionId, routeId, ... |
| `backend-rs/crates/pg-types/src/ids.rs` | cuid, width, encode, host_fingerprint, value, ... |
| `backend-rs/crates/pg-types/tests/golden_json_order.rs` | key_order_matches_javascript |
| `backend-rs/crates/pg-upstream/src/path.rs` | 0, from, Integer, as_text, 0, ... |
| `backend-rs/crates/pg-upstream/src/pool.rs` | now_millis |
| `backend-rs/crates/pg-workers/src/cases.rs` | uuid_like, topic, value, outbox_parked_subject_key |
| `backend-rs/crates/pg-workers/src/compliance_workers/commission_netting.rs` | the_zoned_day_clock_uses_tripoli_midnight, run, tick_once, zoned_day_clock, finish_run, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/common.rs` | value, required_documents_follow_category_then_default_then_constant, required_documents_from_setting, business_category |
| `backend-rs/crates/pg-workers/src/compliance_workers/kyb_scan.rs` | bytes, scanner_engine, contains_active_content |
| `backend-rs/crates/pg-workers/src/compliance_workers/mod.rs` | cursor, ports, config, create_compliance_workers |
| `backend-rs/crates/pg-workers/src/compliance_workers/notify.rs` | cipher, load_merchant, id, conn, definition, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/periodic_screening.rs` | subjects_name_the_merchant_and_every_active_owner, owners, compact_names, tx, merchant_screening_subjects, ... |
| `backend-rs/crates/pg-workers/src/expiry.rs` | pool, config, InquiryPort, new, inquiry |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/background_jobs.rs` | duplicates, parse_refund_inquiry_payload, epoch_helpers_are_total, currency, delimiter, ... |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/mod.rs` | config, create_lifecycle_workers, ports |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/notification.rs` | payload, class, template, template, render_notification, ... |
| `backend-rs/crates/pg-workers/src/monitor.rs` | pool, config, kind, summary, clear, ... |
| `backend-rs/crates/pg-workers/src/outbox.rs` | idle_backoff_doubles_to_the_cap, name, consumer, previous_delay_ms, config, ... |
| `backend-rs/crates/pg-workers/src/platform_workers/gateway_health.rs` | credential_check, env, config, pool, probe, ... |
| `backend-rs/crates/pg-workers/src/platform_workers/ledger.rs` | scaled_at, config, config, shard_id, new, ... |
| `backend-rs/crates/pg-workers/src/platform_workers/mod.rs` | create_platform_workers, pool, config |
| `backend-rs/crates/pg-workers/src/poll.rs` | json_policy_helpers_ignore_bad_shapes, new, json_i64_array, pool, attempt, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/expiry_housekeeping.rs` | notice_cipher, new, pool, config |
| `backend-rs/crates/pg-workers/src/remaining_workers/join_request_expiry.rs` | pool, config, new, notice_cipher |
| `backend-rs/crates/pg-workers/src/remaining_workers/journal_partition.rs` | name, pool, pool, JournalPartitionWorker, config, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/mod.rs` | config, create_remaining_workers, pool |
| `backend-rs/crates/pg-workers/src/remaining_workers/retention.rs` | the_default_period_is_five_years |
| `backend-rs/crates/pg-workers/src/remaining_workers/statement_schedule.rs` | new, pool, config |
| `backend-rs/crates/pg-workers/src/runtime.rs` | interval, Worker, next_delay, singleton, name, ... |
| `backend-rs/crates/pg-workers/tests/db_workers.rs` | statements, test_pool, exec_cleanup, pool, outbox_relay_parks_a_poison_event_and_requeues_it, ... |
| `backend-rs/tools/allocator-bench/benches/alloc.rs` | c, c, json_documents, bench, c, ... |
| `backend-rs/tools/allocator-bench/src/lib.rs` | retain_events, count, peak_rss_kib |
| `backend-rs/tools/allocator-bench/src/main.rs` | mem |
| `companion-app/src/features/settings/SettingsPage.vue` | reminderEnabled.get |
| `core-back/engine/workers/ExpirySweeperWorker.ts` | InquiryPort |
| `core-back/engine/workers/RefundInquiry.ts` | RefundInquiryPort, RefundAdjustmentReader |
| `deploy/backup-daemon/src/catalogMirror.ts` | master, constructor, RepositoryCatalogMirror, repository, stagingDir, ... |
| `deploy/stress/probes.ts` | LoadHandle, LoadSummary |

## Entry Points

- `backend-rs/bins/backup-daemon-rs/src/server.rs::handle`
- `backend-rs/bins/core-rs/src/routes/admin_academy/writes.rs::submit_exam`
- `backend-rs/crates/pg-workers/tests/db_workers.rs::outbox_relay_parks_a_poison_event_and_requeues_it`

## Connected Communities

- **src/routes +69 dirs** (441 cross-edges)
- **src/lifecycle_workers +14 dirs** (76 cross-edges)
- **src/pki +25 dirs** (69 cross-edges)
- **pg-report-engine/src +1 dirs** (68 cross-edges)
- **crates · push** (28 cross-edges)
- **backup-daemon-rs/src +75 dirs** (25 cross-edges)
- **src/synthetic_seed +3 dirs** (23 cross-edges)
- **pg-flow-engine/src · assert** (21 cross-edges)
- **crates/pg-workers · MonitorCheckResult** (20 cross-edges)
- **crates · json** (20 cross-edges)
- **checkout-edge/tests +6 dirs** (19 cross-edges)
- **merchant-edge/src +7 dirs** (19 cross-edges)
- **backup-daemon-rs/src +6 dirs** (15 cross-edges)
- **routes/checkout +2 dirs** (15 cross-edges)
- **src/synthetic_seed +21 dirs** (14 cross-edges)
- **pg-egress/src +2 dirs · apply_auth** (14 cross-edges)
- **crates · FlowStep** (14 cross-edges)
- **checkout-edge/src +11 dirs** (13 cross-edges)
- **src/lifecycle_workers · build_communication_configurati…** (13 cross-edges)
- **src/storage +1 dirs** (13 cross-edges)
- **pg-egress/src +10 dirs** (12 cross-edges)
- **src/migrate +1 dirs** (12 cross-edges)
- **pg-egress/src · put** (11 cross-edges)
- **routes/admin_commerce +12 dirs** (11 cross-edges)
- **bins · handler_with** (10 cross-edges)
- **pg-guard/src +2 dirs** (10 cross-edges)
- **crates · error** (9 cross-edges)
- **fake-rails-rs/src +3 dirs** (9 cross-edges)
- **merchant-edge/src · json** (9 cross-edges)
- **bins/backup-daemon-rs · backup_physical** (8 cross-edges)
- **bins/backup-daemon-rs · run** (8 cross-edges)
- **src/routes · get · finance** (8 cross-edges)
- **admin-edge/src · put** (8 cross-edges)
- **src/routes · get · admin_aml · tests** (8 cross-edges)
- **pg-guard/src · InternalWatchlistProvider** (7 cross-edges)
- **backup-daemon-rs/src · write** (7 cross-edges)
- **pg-report-engine/src +2 dirs** (7 cross-edges)
- **crates · apply_one** (7 cross-edges)
- **src/remaining_workers +4 dirs** (7 cross-edges)
- **src/routes · get · admin_aml · view** (7 cross-edges)
- **crates/pg-flow-engine · get** (7 cross-edges)
- **pg-guard/src · name_similarity** (6 cross-edges)
- **bins · aml** (6 cross-edges)
- **pg-flow-engine/src · compile_url** (6 cross-edges)
- **bins/backup-daemon-rs · CryptoError** (6 cross-edges)
- **routes/checkout +1 dirs · load_initiate_link** (6 cross-edges)
- **src/synthetic_seed · SyntheticSeedError** (6 cross-edges)
- **pg-flow-engine/src · assertions_use_loose_string_equ…** (6 cross-edges)
- **pg-guard/src · evaluate_aml_rules** (6 cross-edges)
- **pg-egress/src · EgressError** (5 cross-edges)
- **crates · resolve_visible_routes** (5 cross-edges)
- **routes/sandbox +1 dirs** (5 cross-edges)
- **src/compliance_workers +8 dirs** (5 cross-edges)
- **pg-upstream/src +8 dirs** (5 cross-edges)
- **backup-daemon-rs/src · from_env** (5 cross-edges)
- **pg-egress/src · prepare** (5 cross-edges)
- **src/seed · get** (4 cross-edges)
- **src/synthetic_seed · int** (4 cross-edges)
- **crates · AccountCache** (4 cross-edges)
- **merchant-edge/src · insert** (4 cross-edges)
- **src/compliance_workers · net_receivable_on** (4 cross-edges)
- **crates · FlowError** (4 cross-edges)
- **crates · gateway_error_codes_cover_polic…** (4 cross-edges)
- **src/storage · config** (4 cross-edges)
- **routes/merchant · row_text** (4 cross-edges)
- **pg-office/src · payments_sheet** (4 cross-edges)
- **bins/backup-daemon-rs · acquire_instance_lock** (3 cross-edges)
- **src/migrate · get** (3 cross-edges)
- **synthetic_seed/generators · roles_have_flat_authorities_and…** (3 cross-edges)
- **pg-egress/src +2 dirs · new** (3 cross-edges)
- **pg-domain-academy/src · parse_decimal** (3 cross-edges)
- **core-rs/src · registry_records_ticks_and_fail…** (3 cross-edges)
- **src/migrate · contains** (3 cross-edges)
- **checkout-edge/tests +8 dirs** (3 cross-edges)
- **routes/checkout · load_routes** (3 cross-edges)
- **pg-mtls/src** (3 cross-edges)
- **core-rs/src +3 dirs · from_values** (3 cross-edges)
- **pg-upstream/src +1 dirs · build_core_headers** (3 cross-edges)
- **backup-daemon-rs/src · validation** (3 cross-edges)
- **pgctl/src +11 dirs** (3 cross-edges)
- **pg-domain-auth/src · strings** (2 cross-edges)
- **bins/core-rs** (2 cross-edges)
- **routes/admin_aml · short_ref** (2 cross-edges)
- **allocator-bench/src** (2 cross-edges)
- **src/synthetic_seed · set** (2 cross-edges)
- **src/compliance_workers · sanctions_are_critical_and_ever…** (2 cross-edges)
- **pg-deploy-plan/src · verification_checks** (2 cross-edges)
- **crates · apply_shard_repair** (2 cross-edges)
- **bins/backup-daemon-rs · LocalRepoStore** (2 cross-edges)
- **pg-guard/src · references_look_like_the_ts_ref…** (2 cross-edges)
- **bins · synthetic** (2 cross-edges)
- **backup-daemon-rs/src · parse_cron_field** (2 cross-edges)
- **src/adapters +1 dirs** (2 cross-edges)
- **backup-daemon-rs/tests · store_manifest** (2 cross-edges)
- **pg-guard/src · sha256_hex** (2 cross-edges)
- **backup-daemon-rs/src · sign_manifest** (2 cross-edges)
- **crates · GovExecError** (2 cross-edges)
- **pg-report-engine/src · merchant_scope_rows_are_asserte…** (2 cross-edges)
- **pg-report-engine/src · placeholder_asset_data_url** (2 cross-edges)
- **pg-domain-flow/src · is_allowed** (2 cross-edges)
- **bins/backup-daemon-rs · ingest_stream** (2 cross-edges)
- **pg-guard/src · GuardInput** (2 cross-edges)
- **src/routes +14 dirs** (2 cross-edges)
- **src/routes · dynamic_detail_routes_dispatch_…** (2 cross-edges)
- **bins · json** (2 cross-edges)
- **routes/checkout · is_transient_sqlstate** (1 cross-edges)
- **pg-domain-flow/src · is_terminal** (1 cross-edges)
- **routes/merchant · build_screening_subject** (1 cross-edges)
- **src/lifecycle_workers +2 dirs** (1 cross-edges)
- **routes/checkout · at** (1 cross-edges)
- **pg-workers/src · WorkerOutcome** (1 cross-edges)
- **routes/admin_merchant360** (1 cross-edges)
- **backup-daemon-rs/src · is_archivable_wal_file** (1 cross-edges)
- **pg-guard/src · MerchantRow** (1 cross-edges)
- **pg-guard/src · merchant_posture** (1 cross-edges)
- **pg-guard/src · VelocityScopeType** (1 cross-edges)
- **backup-daemon-rs/src · make_backup_id** (1 cross-edges)
- **fake-rails-rs/src · build_xlsx** (1 cross-edges)
- **src/compliance_workers · tick_once** (1 cross-edges)
- **pg-domain-flow/src · success_rate** (1 cross-edges)
- **routes/admin_writes +13 dirs** (1 cross-edges)
- **pg-workers/src +17 dirs** (1 cross-edges)
- **pg-domain-gov/src · ApprovalSubjectType** (1 cross-edges)
- **src/migrate · matches** (1 cross-edges)
- **routes/checkout · empty_form_key_and_token_helper…** (1 cross-edges)
- **crates/pg-workers · inbound_results_require_the_cla…** (1 cross-edges)
- **src/synthetic_seed · PostingContext** (1 cross-edges)
- **pg-workers/src · attempt** (1 cross-edges)
- **src/cli** (1 cross-edges)
- **pg-compliance/src · parse_safe_xml** (1 cross-edges)
- **pg-guard/src · collect_aml_window_stats** (1 cross-edges)
- **pg-domain-auth/src +5 dirs** (1 cross-edges)
- **pg-redis/src +2 dirs · parse** (1 cross-edges)
- **src/migrate · new** (1 cross-edges)
- **crates · ConfirmationPosting** (1 cross-edges)
- **pg-flow-engine/src +3 dirs · profile** (1 cross-edges)
- **bins · parse_atom** (1 cross-edges)
- **core-rs/src · format_request_line** (1 cross-edges)
- **pgctl/src · TransportError** (1 cross-edges)
- **routes/merchant · is_js_space** (1 cross-edges)
- **core-rs/src · emit_request_line** (1 cross-edges)
- **checkout-edge/src · is_forbidden_monetary_field** (1 cross-edges)
- **backup-daemon-rs/src +3 dirs** (1 cross-edges)
- **pg-edge/src · is_hop_by_hop** (1 cross-edges)
- **pg-guard/src · Node** (1 cross-edges)
- **pg-report-engine/src · catalog · authority · query** (1 cross-edges)
- **backup-daemon-rs/src · run** (1 cross-edges)
- **src/compliance_workers · the_cursor_store_round_trips_in…** (1 cross-edges)
- **backup-daemon-rs/src · percent_decode** (1 cross-edges)
- **src/platform_workers · decide_shard_width** (1 cross-edges)
- **pg-http/src · valid_request_id** (1 cross-edges)
- **merchant-edge/src · match_route** (1 cross-edges)
- **routes/admin_ledger +2 dirs** (1 cross-edges)
- **pg-ledger/src +4 dirs** (1 cross-edges)
- **pg-guard/src · evaluate_rule** (1 cross-edges)
- **routes/checkout · RankedRoute** (1 cross-edges)
- **bins · handle_route** (1 cross-edges)
- **pg-compliance/src · build_from_definition** (1 cross-edges)
- **routes/checkout · resolve_commission_profile** (1 cross-edges)
- **routes/admin_extras · col_text** (1 cross-edges)
- **fake-rails-rs/src · push_u16** (1 cross-edges)
- **pg-report-engine/src · database_errors_are_classified** (1 cross-edges)
- **pg-egress/src · field** (1 cross-edges)
- **routes/sandbox · AttemptFacts** (1 cross-edges)
- **backup-daemon-rs/src · lsn_to_segment_name** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1477")
explore(operation:"context", task:"understand backup-daemon-rs/src +79 dirs", format:"gcx")
relations(operation:"usages", target:{symbol:"backend-rs/bins/backup-daemon-rs/src/server.rs::handle"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
