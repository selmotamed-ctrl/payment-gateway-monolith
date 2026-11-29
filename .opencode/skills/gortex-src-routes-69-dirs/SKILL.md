---
name: gortex-src-routes-69-dirs
description: "Work in the src/routes +69 dirs area — 9691 symbols across 283 files (81% cohesion)"
---

# src/routes +69 dirs

9691 symbols | 283 files | 81% cohesion

## When to Use

Use this skill when working on files in:
- `backend-rs/bins/admin-edge/src/contract.rs`
- `backend-rs/bins/admin-edge/src/dispatch.rs`
- `backend-rs/bins/admin-edge/src/error.rs`
- `backend-rs/bins/admin-edge/src/sandbox.rs`
- `backend-rs/bins/admin-edge/src/schema.rs`
- `backend-rs/bins/backup-daemon-rs/src/artifacts.rs`
- `backend-rs/bins/backup-daemon-rs/src/catalog.rs`
- `backend-rs/bins/backup-daemon-rs/src/drill.rs`
- `backend-rs/bins/backup-daemon-rs/src/engine/pg_native.rs`
- `backend-rs/bins/backup-daemon-rs/src/server.rs`
- `backend-rs/bins/backup-daemon-rs/src/util.rs`
- `backend-rs/bins/backup-daemon-rs/src/wal_names.rs`
- `backend-rs/bins/backup-daemon-rs/tests/common/mod.rs`
- `backend-rs/bins/checkout-edge/src/body.rs`
- `backend-rs/bins/checkout-edge/src/core.rs`
- `backend-rs/bins/checkout-edge/src/error.rs`
- `backend-rs/bins/checkout-edge/src/logging.rs`
- `backend-rs/bins/checkout-edge/src/service.rs`
- `backend-rs/bins/checkout-edge/src/validation.rs`
- `backend-rs/bins/checkout-edge/tests/common/mod.rs`
- `backend-rs/bins/core-rs/src/app.rs`
- `backend-rs/bins/core-rs/src/auth.rs`
- `backend-rs/bins/core-rs/src/cli/admin.rs`
- `backend-rs/bins/core-rs/src/cli/audit.rs`
- `backend-rs/bins/core-rs/src/cli/cases.rs`
- `backend-rs/bins/core-rs/src/config.rs`
- `backend-rs/bins/core-rs/src/health.rs`
- `backend-rs/bins/core-rs/src/http.rs`
- `backend-rs/bins/core-rs/src/migrate/rehearse.rs`
- `backend-rs/bins/core-rs/src/routes/admin_academy.rs`
- `backend-rs/bins/core-rs/src/routes/admin_academy/catalog.rs`
- `backend-rs/bins/core-rs/src/routes/admin_academy/progress.rs`
- `backend-rs/bins/core-rs/src/routes/admin_academy/writes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_aml.rs`
- `backend-rs/bins/core-rs/src/routes/admin_aml/list.rs`
- `backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs`
- `backend-rs/bins/core-rs/src/routes/admin_aml/view.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/applications.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/catalog.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/common.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/merchants.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/models.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/summaries.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/test_support.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/transactions.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/wallets.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/backup_client.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/backups.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/content.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/gateways.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/inbound.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/platform.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/storage.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/support.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/tests.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/writes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/credentials.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/gateways.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/inquiries.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/pricing.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/rails.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/route_health.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/tests.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/versions.rs`
- `backend-rs/bins/core-rs/src/routes/admin_ledger/audit.rs`
- `backend-rs/bins/core-rs/src/routes/admin_ledger/finance.rs`
- `backend-rs/bins/core-rs/src/routes/admin_ledger/journal.rs`
- `backend-rs/bins/core-rs/src/routes/admin_ledger/support.rs`
- `backend-rs/bins/core-rs/src/routes/admin_ledger/writes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_merchant360.rs`
- `backend-rs/bins/core-rs/src/routes/admin_merchant360/changes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_merchant360/db_tests.rs`
- `backend-rs/bins/core-rs/src/routes/admin_merchant360/lists.rs`
- `backend-rs/bins/core-rs/src/routes/admin_merchant360/merchant_exports.rs`
- `backend-rs/bins/core-rs/src/routes/admin_merchant360/stats.rs`
- `backend-rs/bins/core-rs/src/routes/admin_merchant360/support.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/approval_actions.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/approvals.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/attempts.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/disputes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/finance.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/incidents.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/onboarding.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/operator_cases.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/reconciliation.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/support.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/tests.rs`
- `backend-rs/bins/core-rs/src/routes/admin_report_engine.rs`
- `backend-rs/bins/core-rs/src/routes/admin_report_engine/autocomplete.rs`
- `backend-rs/bins/core-rs/src/routes/admin_report_engine/model.rs`
- `backend-rs/bins/core-rs/src/routes/admin_report_engine/tests.rs`
- `backend-rs/bins/core-rs/src/routes/admin_report_engine/writes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/dashboard.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/helpers.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/settings.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/storage.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/system.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/users.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/writes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/aml.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/catalog.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/finance.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/merchants.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/ops.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/settings.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/users.rs`
- `backend-rs/bins/core-rs/src/routes/auth.rs`
- `backend-rs/bins/core-rs/src/routes/checkout.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/academy.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/fake_rails.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/inbound_writes.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/pay.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/service.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/tests.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/visible_rails.rs`
- `backend-rs/bins/core-rs/src/routes/common.rs`
- `backend-rs/bins/core-rs/src/routes/health.rs`
- `backend-rs/bins/core-rs/src/routes/merchant.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/account.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/account_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/commerce.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/commerce_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/object_storage.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/onboarding_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/pos_stream.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/report_catalog.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/report_engine.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/wallets.rs`
- `backend-rs/bins/core-rs/src/routes/mod.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/control.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/merchant.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/support.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs`
- `backend-rs/bins/core-rs/src/routes/search.rs`
- `backend-rs/bins/core-rs/src/routes/search/providers.rs`
- `backend-rs/bins/core-rs/src/routes/write_support.rs`
- `backend-rs/bins/core-rs/src/seed/base.rs`
- `backend-rs/bins/core-rs/src/seed/blueprints.rs`
- `backend-rs/bins/core-rs/src/seed/chrome.rs`
- `backend-rs/bins/core-rs/src/seed/fake_rails.rs`
- `backend-rs/bins/core-rs/src/state.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/audit.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/builders.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/config.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/context.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/dataset.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/db_tests.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/generators/g01_admin.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/generators/g02_merchants.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/generators/g03_gateway.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/generators/g04_links_attempts.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/generators/g05_ledger.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/invariants.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/ledger_templates.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/runner.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/safety.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/sync.rs`
- `backend-rs/bins/core-rs/src/worker_runtime.rs`
- `backend-rs/bins/core-rs/src/worker_transports.rs`
- `backend-rs/bins/core-rs/tests/admin_ledger.rs`
- `backend-rs/bins/core-rs/tests/inventory_parity.rs`
- `backend-rs/bins/core-rs/tests/shell.rs`
- `backend-rs/bins/fake-rails-rs/src/chaos.rs`
- `backend-rs/bins/fake-rails-rs/src/crypto.rs`
- `backend-rs/bins/fake-rails-rs/src/db.rs`
- `backend-rs/bins/fake-rails-rs/src/events.rs`
- `backend-rs/bins/fake-rails-rs/src/rails.rs`
- `backend-rs/bins/fake-rails-rs/src/webhook.rs`
- `backend-rs/bins/merchant-edge/src/app.rs`
- `backend-rs/bins/merchant-edge/src/config.rs`
- `backend-rs/bins/merchant-edge/src/contract.rs`
- `backend-rs/bins/merchant-edge/src/http.rs`
- `backend-rs/bins/merchant-edge/src/limits.rs`
- `backend-rs/bins/merchant-edge/src/main.rs`
- `backend-rs/bins/merchant-edge/src/multipart.rs`
- `backend-rs/bins/merchant-edge/src/validate.rs`
- `backend-rs/bins/object-storage-daemon-rs/src/main.rs`
- `backend-rs/bins/pgctl/src/pki/verify.rs`
- `backend-rs/bins/pgctl/src/release/sign.rs`
- `backend-rs/crates/pg-crypto/src/canonical.rs`
- `backend-rs/crates/pg-crypto/src/redact.rs`
- `backend-rs/crates/pg-crypto/src/webhooks.rs`
- `backend-rs/crates/pg-crypto/tests/golden_canonical.rs`
- `backend-rs/crates/pg-crypto/tests/golden_webhooks.rs`
- `backend-rs/crates/pg-db/src/audit.rs`
- `backend-rs/crates/pg-db/src/list_query.rs`
- `backend-rs/crates/pg-db/src/uow.rs`
- `backend-rs/crates/pg-db/src/url.rs`
- `backend-rs/crates/pg-db/tests/live_pg.rs`
- `backend-rs/crates/pg-deploy-config/src/import_env.rs`
- `backend-rs/crates/pg-deploy-config/src/lib.rs`
- `backend-rs/crates/pg-deploy-config/src/model.rs`
- `backend-rs/crates/pg-domain-academy/src/lab.rs`
- `backend-rs/crates/pg-domain-auth/src/mfa.rs`
- `backend-rs/crates/pg-domain-auth/src/principal.rs`
- `backend-rs/crates/pg-domain-comms/src/template.rs`
- `backend-rs/crates/pg-domain-comms/src/tipping_off.rs`
- `backend-rs/crates/pg-domain-gov/src/error.rs`
- `backend-rs/crates/pg-domain-ledger/src/repair.rs`
- `backend-rs/crates/pg-domain-recon/src/date.rs`
- `backend-rs/crates/pg-egress/tests/support/mod.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters/sinks.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters/slots.rs`
- `backend-rs/crates/pg-flow-engine/src/adapters/store.rs`
- `backend-rs/crates/pg-flow-engine/src/compute.rs`
- `backend-rs/crates/pg-flow-engine/src/ports.rs`
- `backend-rs/crates/pg-flow-engine/src/selector.rs`
- `backend-rs/crates/pg-flow-engine/src/step.rs`
- `backend-rs/crates/pg-flow-engine/src/transform.rs`
- `backend-rs/crates/pg-flow-engine/tests/adapters_db.rs`
- `backend-rs/crates/pg-flow-engine/tests/adapters_support/mod.rs`
- `backend-rs/crates/pg-flow-engine/tests/step_executor.rs`
- `backend-rs/crates/pg-flow-engine/tests/support/mod.rs`
- `backend-rs/crates/pg-flow-engine/tests/transforms.rs`
- `backend-rs/crates/pg-gov-exec/src/commerce.rs`
- `backend-rs/crates/pg-gov-exec/src/common.rs`
- `backend-rs/crates/pg-gov-exec/src/finance.rs`
- `backend-rs/crates/pg-gov-exec/src/support.rs`
- `backend-rs/crates/pg-gov-exec/src/templates.rs`
- `backend-rs/crates/pg-guard/src/aml.rs`
- `backend-rs/crates/pg-guard/src/form.rs`
- `backend-rs/crates/pg-guard/src/merchant_screening.rs`
- `backend-rs/crates/pg-guard/src/pipeline.rs`
- `backend-rs/crates/pg-guard/src/screening.rs`
- `backend-rs/crates/pg-http/src/error.rs`
- `backend-rs/crates/pg-http/src/request_id.rs`
- `backend-rs/crates/pg-http/src/validation.rs`
- `backend-rs/crates/pg-ledger/src/repair.rs`
- `backend-rs/crates/pg-mtls/src/lib.rs`
- `backend-rs/crates/pg-objstore/src/blob_store.rs`
- `backend-rs/crates/pg-objstore/src/pgos1.rs`
- `backend-rs/crates/pg-objstore/src/remote.rs`
- `backend-rs/crates/pg-objstore/src/sdk.rs`
- `backend-rs/crates/pg-objstore/src/sniff.rs`
- `backend-rs/crates/pg-office/src/xlsx.rs`
- `backend-rs/crates/pg-redis/src/velocity.rs`
- `backend-rs/crates/pg-report-engine/src/decimal.rs`
- `backend-rs/crates/pg-report-engine/src/inputs.rs`
- `backend-rs/crates/pg-report-engine/src/limits.rs`
- `backend-rs/crates/pg-report-engine/src/pg_driver.rs`
- `backend-rs/crates/pg-report-engine/src/preview.rs`
- `backend-rs/crates/pg-report-engine/src/runtime.rs`
- `backend-rs/crates/pg-report-engine/src/spec.rs`
- `backend-rs/crates/pg-report-engine/src/spec_hash.rs`
- `backend-rs/crates/pg-report-engine/src/time.rs`
- `backend-rs/crates/pg-report-engine/src/transform.rs`
- `backend-rs/crates/pg-types/src/ids.rs`
- `backend-rs/crates/pg-types/src/json_order.rs`
- `backend-rs/crates/pg-types/src/money.rs`
- `backend-rs/crates/pg-types/tests/golden_money.rs`
- `backend-rs/crates/pg-upstream/src/error.rs`
- `backend-rs/crates/pg-workers/src/cases.rs`
- `backend-rs/crates/pg-workers/src/checkpoint.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/periodic_screening.rs`
- `backend-rs/crates/pg-workers/src/compliance_workers/regulatory_report.rs`
- `backend-rs/crates/pg-workers/src/cron.rs`
- `backend-rs/crates/pg-workers/src/db.rs`
- `backend-rs/crates/pg-workers/src/expiry.rs`
- `backend-rs/crates/pg-workers/src/health.rs`
- `backend-rs/crates/pg-workers/src/inbox.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/background_jobs.rs`
- `backend-rs/crates/pg-workers/src/lifecycle_workers/outbox_notification.rs`
- `backend-rs/crates/pg-workers/src/monitor.rs`
- `backend-rs/crates/pg-workers/src/outbox.rs`
- `backend-rs/crates/pg-workers/src/platform_workers/gateway_health.rs`
- `backend-rs/crates/pg-workers/src/platform_workers/ledger.rs`
- `backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs`
- `backend-rs/crates/pg-workers/src/poll.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/consistency_audit.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/journal_partition.rs`
- `backend-rs/crates/pg-workers/src/remaining_workers/retention.rs`
- `backend-rs/crates/pg-workers/tests/db_workers.rs`
- `backend-rs/crates/pg-workers/tests/remaining_workers.rs`
- `backend-rs/tools/allocator-bench/src/lib.rs`

## Key Files

| File | Symbols |
|------|---------|
| `backend-rs/bins/admin-edge/src/contract.rs` | checklist_of, value, js_number, flatten_authorities, value, ... |
| `backend-rs/bins/admin-edge/src/dispatch.rs` | config, exact, body, started, key, ... |
| `backend-rs/bins/admin-edge/src/error.rs` | issues, details, code, reference, validation_failed, ... |
| `backend-rs/bins/admin-edge/src/sandbox.rs` | body, reset_body, missing_merchant_id |
| `backend-rs/bins/admin-edge/src/schema.rs` | to_value |
| `backend-rs/bins/backup-daemon-rs/src/artifacts.rs` | error, prefix, from, StoreHealth, list, ... |
| `backend-rs/bins/backup-daemon-rs/src/catalog.rs` | catalog_json, download, upload |
| `backend-rs/bins/backup-daemon-rs/src/drill.rs` | deserialize_drift, deserializer, D |
| `backend-rs/bins/backup-daemon-rs/src/engine/pg_native.rs` | source, copy_directory, destination, parse_wal_ranges, manifest_json |
| `backend-rs/bins/backup-daemon-rs/src/server.rs` | max, payload, read_payload |
| `backend-rs/bins/backup-daemon-rs/src/util.rs` | error_message, error |
| `backend-rs/bins/backup-daemon-rs/src/wal_names.rs` | date, pg_recovery_timestamp, recovery_timestamps_use_a_numeric_offset |
| `backend-rs/bins/backup-daemon-rs/tests/common/mod.rs` | audit_output |
| `backend-rs/bins/checkout-edge/src/body.rs` | bytes, urlencoded_matches_querystring, parse_urlencoded |
| `backend-rs/bins/checkout-edge/src/core.rs` | paths, new, connect_timeout |
| `backend-rs/bins/checkout-edge/src/error.rs` | public_inbound_errors_never_leak_core_details |
| `backend-rs/bins/checkout-edge/src/logging.rs` | redact_secrets, secrets_are_masked_at_any_depth, value, value, redact_at, ... |
| `backend-rs/bins/checkout-edge/src/service.rs` | failure, decision, rate_limited_response |
| `backend-rs/bins/checkout-edge/src/validation.rs` | value, json_type_name |
| `backend-rs/bins/checkout-edge/tests/common/mod.rs` | json, json |
| `backend-rs/bins/core-rs/src/app.rs` | route, payload, request, state |
| `backend-rs/bins/core-rs/src/auth.rs` | request, require_channel_identity, mtls_required |
| `backend-rs/bins/core-rs/src/cli/admin.rs` | is_maker, admin_all_authorities, args, password, role_flags, ... |
| `backend-rs/bins/core-rs/src/cli/audit.rs` | pool, LegacyEvidence, pool, pool, CurrencyMismatch, ... |
| `backend-rs/bins/core-rs/src/cli/cases.rs` | pool, backfill, command, run, pool |
| `backend-rs/bins/core-rs/src/config.rs` | release_or_null, commit_or_null |
| `backend-rs/bins/core-rs/src/health.rs` | channel, config, channel_payload |
| `backend-rs/bins/core-rs/src/http.rs` | limit, content_type, path, oversize_is_413_only_for_the_report_engine_prefix, is_urlencoded_content_type, ... |
| `backend-rs/bins/core-rs/src/migrate/rehearse.rs` | human |
| `backend-rs/bins/core-rs/src/routes/admin_academy.rs` | badge, F, find_certificate, state, principal, ... |
| `backend-rs/bins/core-rs/src/routes/admin_academy/catalog.rs` | TeamUser, is_maker, id, role, email, ... |
| `backend-rs/bins/core-rs/src/routes/admin_academy/progress.rs` | object, value, value, public_json, json_number, ... |
| `backend-rs/bins/core-rs/src/routes/admin_academy/writes.rs` | badge, display_id, session_id, max_items, exam_id_param, ... |
| `backend-rs/bins/core-rs/src/routes/admin_aml.rs` | principal, principal, request, state, reporting_rules_impl, ... |
| `backend-rs/bins/core-rs/src/routes/admin_aml/list.rs` | id, source_rows, projection, key, fetch_total, ... |
| `backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs` | fixture, report_rule, evidence, rule, schema_template, ... |
| `backend-rs/bins/core-rs/src/routes/admin_aml/view.rs` | allowed, holder_type, pool, read_blob_bytes, read_internal_object, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce.rs` | access_tokens, payment_links, pos_terminals, request, state, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/applications.rs` | load_token_ips, from_row, rail_whitelist, merchant, application_id, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/catalog.rs` | query, pairs, _principal, pool, payment_links, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/common.rs` | allowed, query_raw, column, opt_naive, add_contains_any, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/merchants.rs` | suspension_notes, pool, display_name, ids, count_pending_approvals, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/models.rs` | ip_whitelist_enabled, from_row, updated_at, merchant_id, created_at, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/summaries.rs` | query_string, allowed, key, value, gl_account_id, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/test_support.rs` | pool, value, populate, text, key, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/transactions.rs` | list, pool, attempt_status, inquiry_eligibility_matches_the_ts_order, load_step_logs, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/wallets.rs` | currency, pool, merchant_wallet_balance, raw, pool, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras.rs` | kyb_content, state, request, request, request, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/backup_client.rs` | url, overview, is_configured, build_client, base_url, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/backups.rs` | _request, state, local_drills, sync_daemon_catalog, local_runs, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/content.rs` | state, error, state, column, row, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/gateways.rs` | request, state, principal, route, request, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/inbound.rs` | redacted_body_preview, detail, request, state, trimmed, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/platform.rs` | user_summary, value, state, users_summary_export, principal, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/storage.rs` | denial_reason, ip_address, holder_id, base64_decode_for_tests, row, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/support.rs` | after_json, write_audit, rows, from_end, path_segment, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/tests.rs` | every_route_is_in_the_inventory_and_the_dispatch_table, path, gateway, call, actor_id, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/writes.rs` | decrypt_object, value, issues, object_id, bucket, ... |
| `backend-rs/bins/core-rs/src/routes/admin_gateways.rs` | value, total, entries, value, value, ... |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/credentials.rs` | gateway_code, request, state, credential_detail, credential_set_view, ... |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/gateways.rs` | counts, sql, request, versions_for, state, ... |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/inquiries.rs` | now, request, due_in_past, request, inquiry_summary, ... |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/pricing.rs` | commission_row, id, velocity_history_body, request, entity_type, ... |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/rails.rs` | state, row, row, state, request, ... |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/route_health.rs` | canary_max_amount, min, effective_health, state, override_review_hours, ... |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/tests.rs` | inquiry, scheduled_by, attempt, widget, poll, ... |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/versions.rs` | version_detail, state, wizard_field_type, field_type, request |
| `backend-rs/bins/core-rs/src/routes/admin_ledger/audit.rs` | value, audit_summary_inner, request, state, request, ... |
| `backend-rs/bins/core-rs/src/routes/admin_ledger/finance.rs` | state, request, invariant_inner, _principal, state, ... |
| `backend-rs/bins/core-rs/src/routes/admin_ledger/journal.rs` | repair_plan_inner, request, value, state, state, ... |
| `backend-rs/bins/core-rs/src/routes/admin_ledger/support.rs` | respond, built, created_at, audit_actor, request, ... |
| `backend-rs/bins/core-rs/src/routes/admin_ledger/writes.rs` | reason, key, max, new, request, ... |
| `backend-rs/bins/core-rs/src/routes/admin_merchant360.rs` | merchant_stats, request, request, state, state, ... |
| `backend-rs/bins/core-rs/src/routes/admin_merchant360/changes.rs` | pending_changes, query_string, principal, detail_change_row, flags, ... |
| `backend-rs/bins/core-rs/src/routes/admin_merchant360/db_tests.rs` | fixture, pool, fixture, pool, cleanup, ... |
| `backend-rs/bins/core-rs/src/routes/admin_merchant360/lists.rs` | json_arrays_keep_the_stored_entries, pool, cashouts, _principal, id, ... |
| `backend-rs/bins/core-rs/src/routes/admin_merchant360/merchant_exports.rs` | principal, pool, id, pool, pool, ... |
| `backend-rs/bins/core-rs/src/routes/admin_merchant360/stats.rs` | merchant_id, currency, pool, stats, principal, ... |
| `backend-rs/bins/core-rs/src/routes/admin_merchant360/support.rs` | inquiry_eligibility, plan, merchant_id, can_sensitive, before, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/approval_actions.rs` | approval_id, rejecting, assert_adjustment_checker, optional_string, payload, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/approvals.rs` | _principal, pascal_case, list_handler, _principal, _payload, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/attempts.rs` | _payload, principal, principal, state, state, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/disputes.rs` | request, _payload, export_handler, export, result, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/finance.rs` | request, cashouts_export_handler, state, request, adjustments_export_handler, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/incidents.rs` | export, state, users, request, _payload, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/onboarding.rs` | result_response, join_summary_handler, request, _payload, kyb_export_handler, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/operator_cases.rs` | _payload, request, catalog_handler, summary_value, request, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/reconciliation.rs` | sources_handler, keys, request, run_detail_handler, request, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/support.rs` | reporting_currency, list_sql, pool, iso, request, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/tests.rs` | state, authorities, insert_user |
| `backend-rs/bins/core-rs/src/routes/admin_report_engine.rs` | state, load_chrome_registry |
| `backend-rs/bins/core-rs/src/routes/admin_report_engine/autocomplete.rs` | application_ids, value, parse, dependent_json_is_tolerant_and_typed, raw |
| `backend-rs/bins/core-rs/src/routes/admin_report_engine/model.rs` | base_chrome, from_row, path, spec_json, message, ... |
| `backend-rs/bins/core-rs/src/routes/admin_report_engine/tests.rs` | the_module_registers_every_policy_with_an_origin |
| `backend-rs/bins/core-rs/src/routes/admin_report_engine/writes.rs` | parse_override_body, payload, clear, body, merchant_reports_suspend, ... |
| `backend-rs/bins/core-rs/src/routes/admin_system.rs` | state, settings_list_masks_secrets_and_summary_counts_versions, max_communication_version |
| `backend-rs/bins/core-rs/src/routes/admin_system/dashboard.rs` | request, _payload, _principal, state, recent_activity_handler |
| `backend-rs/bins/core-rs/src/routes/admin_system/helpers.rs` | principal, require_authorities, required |
| `backend-rs/bins/core-rs/src/routes/admin_system/settings.rs` | as_object, value, _request, settings_summary, state |
| `backend-rs/bins/core-rs/src/routes/admin_system/storage.rs` | unavailable_health_matches_the_ts_fallback, _request, state, storage_health, summary |
| `backend-rs/bins/core-rs/src/routes/admin_system/system.rs` | jobs_outbox_summary, state, state, _request, ledger_automation_stats |
| `backend-rs/bins/core-rs/src/routes/admin_system/users.rs` | public_progress_fills_a_fresh_record_for_null, request, principal, options, state, ... |
| `backend-rs/bins/core-rs/src/routes/admin_system/writes.rs` | put_notification_template, code, message, body, error, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/aml.rs` | secret, name, key_id, map, format, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/catalog.rs` | before_json, run_crypto_signature_contract, override_route_health_inner, request, put_channels_inner, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/finance.rs` | request, parse_cashout_body, storage_unavailable, new, Patch, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/merchants.rs` | entity_id, assert_merchant_closable, subject_type, sets, queue_kyb_notification, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/ops.rs` | screening_owners, payload, decision_notes, row, state, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/settings.rs` | restore_preview_classifies_every_entry, items, put_settings, env_number, secret_extraction_sets_clears_and_keeps_on_mask, ... |
| `backend-rs/bins/core-rs/src/routes/admin_writes/users.rs` | state, state, payload, checklist, rate_class, ... |
| `backend-rs/bins/core-rs/src/routes/auth.rs` | principal, principal_json, state, principal, me |
| `backend-rs/bins/core-rs/src/routes/checkout.rs` | attempt_id_of, _principal, fake_account_not_found, template, request, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/academy.rs` | badge_for, facts, catalog_facts_match_the_committed_content, public_id, iso, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs` | account_id, parse, state, payload, raw, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/fake_rails.rs` | component_encoding_matches_encode_uri_component, account_holds, path, plain_and_chunked_responses_parse, encode_component, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/inbound_writes.rs` | state, raw_body, allowlist, request, payload, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs` | read_body, error, amount, state, ensure_link_usable, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/pay.rs` | value, value, build_checkout_support_config, raw, tiers_json, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/service.rs` | attempt_id, load_attempt |
| `backend-rs/bins/core-rs/src/routes/checkout/tests.rs` | key, sandbox, fixture, database_url, link, ... |
| `backend-rs/bins/core-rs/src/routes/checkout/visible_rails.rs` | value, now, maintenance_window_active, effective_cost, policy_parsing_clamps_and_defaults, ... |
| `backend-rs/bins/core-rs/src/routes/common.rs` | value, value, value, json_body, error, ... |
| `backend-rs/bins/core-rs/src/routes/health.rs` | state, root, request |
| `backend-rs/bins/core-rs/src/routes/merchant.rs` | platform_chrome_ids, row, rows_json, json_map, set_in_list, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/account.rs` | email, value, env_bool, merchant_id, state, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/account_writes.rs` | validate_webhook_url, load_endpoint, user_scope_within, principal, webhook_test_body, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs` | pool, row, state, password_reset, request, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/commerce.rs` | request, principal, state, request, link_not_found, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/commerce_writes.rs` | bind_attachment_lock, parse_instant, delete_dispute_attachment, pool, object_id, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/object_storage.rs` | holder_type, object_id, authorities, write_access_log, load_object, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/onboarding_writes.rs` | contact_email, MerchantOnboardingRow, request, national_id_hash_normalises_before_hashing, exact, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/pos_stream.rs` | an_empty_pos_event_frame_is_an_empty_list, poll_next, pool, sender, load_screen, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/report_catalog.rs` | transcript_filename, _payload, code, raw, source, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/report_engine.rs` | studio_needs_migration, wrong_kinds_and_invalid_json_are_invalid, value, chrome_view, chrome_compatibility, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs` | read_json_body, strict_body_rejects_unknown_keys, chrome_verification_diagnostics, optional_bool, studio_publish_inner, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/wallets.rs` | valid_month, list_wallet_statements, raw, export_wallet_statement, state, ... |
| `backend-rs/bins/core-rs/src/routes/mod.rs` | HandlerFuture |
| `backend-rs/bins/core-rs/src/routes/sandbox/control.rs` | transport_error, error |
| `backend-rs/bins/core-rs/src/routes/sandbox/merchant.rs` | state, principal_ref, wallet_counts, state, studio_tokens, ... |
| `backend-rs/bins/core-rs/src/routes/sandbox/support.rs` | request, required, payout_account_hash, merchant_id, value, ... |
| `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs` | seed_demo, request, value, state, payload, ... |
| `backend-rs/bins/core-rs/src/routes/search.rs` | json_type, request, state, principal, body, ... |
| `backend-rs/bins/core-rs/src/routes/search/providers.rs` | implemented, provider |
| `backend-rs/bins/core-rs/src/routes/write_support.rs` | connection, expires_at, subject_type, action, before_json, ... |
| `backend-rs/bins/core-rs/src/seed/base.rs` | pool, seed_gl_accounts, summary |
| `backend-rs/bins/core-rs/src/seed/blueprints.rs` | blueprint, environment, gateway, empty_array, auth, ... |
| `backend-rs/bins/core-rs/src/seed/chrome.rs` | reconcile_chrome_defaults, pool |
| `backend-rs/bins/core-rs/src/seed/fake_rails.rs` | CryptoRef, update_credential_secrets, derive_fake_rails_secret, CredentialEntry, value, ... |
| `backend-rs/bins/core-rs/src/state.rs` | url, connect_redis |
| `backend-rs/bins/core-rs/src/synthetic_seed/audit.rs` | context |
| `backend-rs/bins/core-rs/src/synthetic_seed/builders.rs` | wallet_index, context, at, ctx, wallet_account_is_owned_by_the_merchant, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/config.rs` | verbose, fmt, safety, as_str, volumes, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/context.rs` | build_context_is_deterministic, confirmation_channels, required_documents_setting, admin_users, config, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/dataset.rs` | value, from |
| `backend-rs/bins/core-rs/src/synthetic_seed/db_tests.rs` | ensure_fixture, pool, namespace, seed_key, options |
| `backend-rs/bins/core-rs/src/synthetic_seed/generators/g01_admin.rs` | context, staff_seats_and_rules_are_generated, existing_system_user_id_is_reused |
| `backend-rs/bins/core-rs/src/synthetic_seed/generators/g02_merchants.rs` | context |
| `backend-rs/bins/core-rs/src/synthetic_seed/generators/g03_gateway.rs` | fake_rails_hosts, context, fake_rails_base |
| `backend-rs/bins/core-rs/src/synthetic_seed/generators/g04_links_attempts.rs` | context, ctx, reference, gateway_code, generator_returns_early_without_references, ... |
| `backend-rs/bins/core-rs/src/synthetic_seed/generators/g05_ledger.rs` | generate_ledger, severity, sla_hours, ctx, context |
| `backend-rs/bins/core-rs/src/synthetic_seed/invariants.rs` | context |
| `backend-rs/bins/core-rs/src/synthetic_seed/ledger_templates.rs` | amount, amount, with_ownership, ownership |
| `backend-rs/bins/core-rs/src/synthetic_seed/runner.rs` | summary_serialises_the_required_fields |
| `backend-rs/bins/core-rs/src/synthetic_seed/safety.rs` | allowed_hosts_are_normalised, safety |
| `backend-rs/bins/core-rs/src/synthetic_seed/sync.rs` | build_read_models, ctx, HttpResponse, body, ok, ... |
| `backend-rs/bins/core-rs/src/worker_runtime.rs` | probe |
| `backend-rs/bins/core-rs/src/worker_transports.rs` | new, client, new |
| `backend-rs/bins/core-rs/tests/admin_ledger.rs` | state, insert_fixture |
| `backend-rs/bins/core-rs/tests/inventory_parity.rs` | every_mounted_route_is_in_the_typescript_inventory, inventory |
| `backend-rs/bins/core-rs/tests/shell.rs` | mtls_cn_table_and_guard |
| `backend-rs/bins/fake-rails-rs/src/chaos.rs` | output, flatten, value |
| `backend-rs/bins/fake-rails-rs/src/crypto.rs` | value, pairs, value, path, expand_template, ... |
| `backend-rs/bins/fake-rails-rs/src/db.rs` | params, sql_to_json, value, sql, value, ... |
| `backend-rs/bins/fake-rails-rs/src/events.rs` | Client |
| `backend-rs/bins/fake-rails-rs/src/rails.rs` | value, first_string |
| `backend-rs/bins/fake-rails-rs/src/webhook.rs` | url, body, http_post, headers, timeout |
| `backend-rs/bins/merchant-edge/src/app.rs` | params, json_content_type, parse_body, urlencoded_content_type, req, ... |
| `backend-rs/bins/merchant-edge/src/config.rs` | sandbox_pool_is_optional_and_never_falls_back |
| `backend-rs/bins/merchant-edge/src/contract.rs` | as_plain_object, normalize_credential_entries, body, value, value, ... |
| `backend-rs/bins/merchant-edge/src/http.rs` | raw, query_object, query_parsing_decodes_and_keeps_repeats |
| `backend-rs/bins/merchant-edge/src/limits.rs` | hit, rate_limit_headers, limit_headers_include_retry_after_only_when_refused |
| `backend-rs/bins/merchant-edge/src/main.rs` | commit |
| `backend-rs/bins/merchant-edge/src/multipart.rs` | parse, code, prefix, body, prefixed, ... |
| `backend-rs/bins/merchant-edge/src/validate.rs` | coerce_query_int, to_value, value |
| `backend-rs/bins/object-storage-daemon-rs/src/main.rs` | store, fsck |
| `backend-rs/bins/pgctl/src/pki/verify.rs` | state, kind, name, expires_in_days, not_after, ... |
| `backend-rs/bins/pgctl/src/release/sign.rs` | dir, keypair |
| `backend-rs/crates/pg-crypto/src/canonical.rs` | key, is_index, value, reorder_array_indices, map, ... |
| `backend-rs/crates/pg-crypto/src/redact.rs` | literal_secrets, value, redact_payload, redact_value, literal_secrets, ... |
| `backend-rs/crates/pg-crypto/src/webhooks.rs` | standard_webhook_secret |
| `backend-rs/crates/pg-crypto/tests/golden_canonical.rs` | integer_like_keys_are_enumerated_numerically_in_json |
| `backend-rs/crates/pg-crypto/tests/golden_webhooks.rs` | rotation_headers_carry_every_secret, signatures_match_typescript |
| `backend-rs/crates/pg-db/src/audit.rs` | records_are_v7_and_chain_fields_are_server_assigned, role, new, actor_id, action |
| `backend-rs/crates/pg-db/src/list_query.rs` | include_total, Bool, 0, key, take, ... |
| `backend-rs/crates/pg-db/src/uow.rs` | after, with_before_after, before |
| `backend-rs/crates/pg-db/src/url.rs` | Err |
| `backend-rs/crates/pg-db/tests/live_pg.rs` | list_query_cursor_walks_a_real_table_without_overlap, audit_append_returns_the_chain_position, sqlstate_mapping_against_the_server |
| `backend-rs/crates/pg-deploy-config/src/import_env.rs` | example_source, env, pairs |
| `backend-rs/crates/pg-deploy-config/src/lib.rs` | source, unknown_keys_and_syntax_errors_are_reported, load_toml_str, a_minimal_document_parses |
| `backend-rs/crates/pg-deploy-config/src/model.rs` | unknown_keys_are_rejected_at_every_level |
| `backend-rs/crates/pg-domain-academy/src/lab.rs` | from_json_value, value |
| `backend-rs/crates/pg-domain-auth/src/mfa.rs` | MfaPurpose, LoginMfa, PasswordReset, template_code, can_be_verified_by_phone, ... |
| `backend-rs/crates/pg-domain-auth/src/principal.rs` | Principal, session_jti, session_channel, user_id, role, ... |
| `backend-rs/crates/pg-domain-comms/src/template.rs` | js_string, js_string_semantics, value |
| `backend-rs/crates/pg-domain-comms/src/tipping_off.rs` | with_subject, subject_template |
| `backend-rs/crates/pg-domain-gov/src/error.rs` | details |
| `backend-rs/crates/pg-domain-ledger/src/repair.rs` | repair_kind_text_matches_the_database_enum |
| `backend-rs/crates/pg-domain-recon/src/date.rs` | invalid_values_are_rejected, format, date, raw, raw, ... |
| `backend-rs/crates/pg-egress/tests/support/mod.rs` | value, json, status |
| `backend-rs/crates/pg-flow-engine/src/adapters.rs` | value, json_object |
| `backend-rs/crates/pg-flow-engine/src/adapters/sinks.rs` | open, input |
| `backend-rs/crates/pg-flow-engine/src/adapters/slots.rs` | attempt, commit |
| `backend-rs/crates/pg-flow-engine/src/adapters/store.rs` | conn, conn, amount_binding_keeps_four_places, record, attempt_id, ... |
| `backend-rs/crates/pg-flow-engine/src/compute.rs` | moamalat, merchant_reference_pads_and_truncates, context, key, context, ... |
| `backend-rs/crates/pg-flow-engine/src/ports.rs` | context_map |
| `backend-rs/crates/pg-flow-engine/src/selector.rs` | value, segment, label, selector, select_owned, ... |
| `backend-rs/crates/pg-flow-engine/src/step.rs` | method, retry_policy, timeout_ms, log_request, side_effect, ... |
| `backend-rs/crates/pg-flow-engine/src/transform.rs` | to_string, sorted_object, value |
| `backend-rs/crates/pg-flow-engine/tests/adapters_db.rs` | pool, fixture_attempt, loads_the_pinned_attempt_projection, ledger_posts_join_the_callers_transaction_and_roll_back_with_it, cancel_is_a_single_conditional_transition, ... |
| `backend-rs/crates/pg-flow-engine/tests/adapters_support/mod.rs` | attempt, test_pool, dec, value, seed, ... |
| `backend-rs/crates/pg-flow-engine/tests/step_executor.rs` | unused |
| `backend-rs/crates/pg-flow-engine/tests/support/mod.rs` | sealed, next_entry, open, key_id |
| `backend-rs/crates/pg-flow-engine/tests/transforms.rs` | value, dec |
| `backend-rs/crates/pg-gov-exec/src/commerce.rs` | value, exact_integer |
| `backend-rs/crates/pg-gov-exec/src/common.rs` | audit_outbox_enabled, execute_approval_subject, new, operator_case_id, subject_id, ... |
| `backend-rs/crates/pg-gov-exec/src/finance.rs` | value, execute_adjustment, input, account_id, negative, ... |
| `backend-rs/crates/pg-gov-exec/src/support.rs` | payload, connection, event_key, fee_accrual, subject_id_of, ... |
| `backend-rs/crates/pg-gov-exec/src/templates.rs` | with_ownership_mode, gateway_fee_amount, TemplateInput, mode, variance_amount, ... |
| `backend-rs/crates/pg-guard/src/aml.rs` | param_strings, key, params |
| `backend-rs/crates/pg-guard/src/form.rs` | as_options, options, value, wallet_type_codes_accept_both_keys, wallet_type_codes |
| `backend-rs/crates/pg-guard/src/merchant_screening.rs` | now, owners, conn, trigger_reason_prefix, screening, ... |
| `backend-rs/crates/pg-guard/src/pipeline.rs` | attempt, link, value, conn, screening_fail_closed_from_setting, ... |
| `backend-rs/crates/pg-guard/src/screening.rs` | value, is_js_truthy |
| `backend-rs/crates/pg-http/src/error.rs` | mtls_uninspectable, code, mtls_unauthorized, malformed_json, daemon_json, ... |
| `backend-rs/crates/pg-http/src/request_id.rs` | generate |
| `backend-rs/crates/pg-http/src/validation.rs` | path, keys, expected, unrecognized_keys, issue_shape_includes_zod_extras, ... |
| `backend-rs/crates/pg-ledger/src/repair.rs` | status, value, money, shard_id, before, ... |
| `backend-rs/crates/pg-mtls/src/lib.rs` | ca_cert, channel_table_matches_contract, path, allowed_channel_cns, client_key, ... |
| `backend-rs/crates/pg-objstore/src/blob_store.rs` | data, purge_trash_older_than, BucketTier, value, rel_path, ... |
| `backend-rs/crates/pg-objstore/src/pgos1.rs` | chunk_count, ObjectCryptoMetadata, wrapped_dek, plaintext_size, dek_nonce, ... |
| `backend-rs/crates/pg-objstore/src/remote.rs` | client_key_path, new, base_url, timeout_ms, ca_cert_path, ... |
| `backend-rs/crates/pg-objstore/src/sdk.rs` | namespace, all, build_storage_key, DisputeEvidence, ReportStudioAssets, ... |
| `backend-rs/crates/pg-objstore/src/sniff.rs` | mime |
| `backend-rs/crates/pg-office/src/xlsx.rs` | boolean, value |
| `backend-rs/crates/pg-redis/src/velocity.rs` | message, member, unavailable_error_keeps_the_typescript_code_shape, arguments, new |
| `backend-rs/crates/pg-report-engine/src/decimal.rs` | text_of, value |
| `backend-rs/crates/pg-report-engine/src/inputs.rs` | now_epoch_ms, synthesize_default_inputs, spec |
| `backend-rs/crates/pg-report-engine/src/limits.rs` | the_global_caps_are_enforced |
| `backend-rs/crates/pg-report-engine/src/pg_driver.rs` | row, error, decode_cell, index, column, ... |
| `backend-rs/crates/pg-report-engine/src/preview.rs` | numeric_of, number_value, value, value |
| `backend-rs/crates/pg-report-engine/src/runtime.rs` | value, bind, literal, render_bind |
| `backend-rs/crates/pg-report-engine/src/spec.rs` | non_object_input_is_returned_unchanged, purpose, input, mime_type, RequiredAsset, ... |
| `backend-rs/crates/pg-report-engine/src/spec_hash.rs` | number, out, write_number |
| `backend-rs/crates/pg-report-engine/src/time.rs` | epoch_round_trips_through_iso, epoch_ms, iso_from_epoch_ms |
| `backend-rs/crates/pg-report-engine/src/transform.rs` | key, get_mut |
| `backend-rs/crates/pg-types/src/ids.rs` | new_v7, new_v4, v7_is_ordered |
| `backend-rs/crates/pg-types/src/json_order.rs` | non_canonical_indices_are_strings, js_object_order, js_object_order_string, value, value, ... |
| `backend-rs/crates/pg-types/src/money.rs` | money4_formats_four_places, serialize, f, decimal_js_trims_zeros_and_uses_exponent_bounds, to_decimal_js_string, ... |
| `backend-rs/crates/pg-types/tests/golden_money.rs` | decimal_vectors_match |
| `backend-rs/crates/pg-upstream/src/error.rs` | error, error_chain_text |
| `backend-rs/crates/pg-workers/src/cases.rs` | subject_key, default_sla_hours, input, conn, conn, ... |
| `backend-rs/crates/pg-workers/src/checkpoint.rs` | LedgerCheckpointWorker, flush_sweep_audit, min_lines, max_age_seconds, limit, ... |
| `backend-rs/crates/pg-workers/src/compliance_workers/periodic_screening.rs` | raw, parse_sweep |
| `backend-rs/crates/pg-workers/src/compliance_workers/regulatory_report.rs` | chunk_size, keyring, new, holidays_accept_both_shapes_and_ignore_garbage, parse_holidays, ... |
| `backend-rs/crates/pg-workers/src/cron.rs` | from, error |
| `backend-rs/crates/pg-workers/src/db.rs` | now_tz, Tx, pool, begin |
| `backend-rs/crates/pg-workers/src/expiry.rs` | point_of_no_return, settled_amount, terminate, conn, attempt, ... |
| `backend-rs/crates/pg-workers/src/health.rs` | name, interval_ms, set_interval |
| `backend-rs/crates/pg-workers/src/inbox.rs` | claim_events, now, tick_once |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/background_jobs.rs` | claim_due_jobs, available_at, enqueue_follow_up, now, payload |
| `backend-rs/crates/pg-workers/src/lifecycle_workers/outbox_notification.rs` | delivery_payload, notification, notification, fan_out_sms |
| `backend-rs/crates/pg-workers/src/monitor.rs` | pool, error, note, iso, raise, ... |
| `backend-rs/crates/pg-workers/src/outbox.rs` | requeue_parked, transition, AttemptTransition, topic, aggregate_type, ... |
| `backend-rs/crates/pg-workers/src/platform_workers/gateway_health.rs` | now, fallback, canary_maximum, value, flag, ... |
| `backend-rs/crates/pg-workers/src/platform_workers/ledger.rs` | with_dry_run, verify_pending_shards, scale_up, new_width, input, ... |
| `backend-rs/crates/pg-workers/src/platform_workers/object_storage.rs` | holder_type, now, release_lock, object_id, bytes, ... |
| `backend-rs/crates/pg-workers/src/poll.rs` | lock_due_attempts, substatus, reconcile_gateway_inquiries, status, attempt, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/consistency_audit.rs` | link_id, pool, the_default_is_report_only, message, singleton, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/journal_partition.rs` | tick_once, pool, months_ahead, error, raise_case, ... |
| `backend-rs/crates/pg-workers/src/remaining_workers/retention.rs` | new, config, default, pool |
| `backend-rs/crates/pg-workers/tests/db_workers.rs` | checkpoint_capture_advances_and_records_parity |
| `backend-rs/crates/pg-workers/tests/remaining_workers.rs` | current, statements, test_pool, join_request_expiry_expires_only_past_deadline_requests_with_one_audit_and_notice_each, cleanup_link_fixture, ... |
| `backend-rs/tools/allocator-bench/src/lib.rs` | seed, sample_event |

## Entry Points

- `backend-rs/bins/core-rs/src/routes/admin_gateways/versions.rs::version_detail`
- `backend-rs/crates/pg-workers/tests/remaining_workers.rs::expiry_housekeeping_expires_the_documented_rows_and_never_emergency_approvals`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/tests.rs::gateway_version_detail_projection_matches_the_wizard_contract`
- `backend-rs/bins/core-rs/src/routes/admin_writes/catalog.rs::clone_gateway_version_inner`
- `backend-rs/bins/core-rs/src/routes/admin_operations/approval_actions.rs::aml_release_pays_the_escrow_and_settles_the_attempt`

## Connected Communities

- **backup-daemon-rs/src +79 dirs** (1121 cross-edges)
- **routes/admin_commerce +12 dirs** (157 cross-edges)
- **src/routes · get · admin_aml · view** (97 cross-edges)
- **routes/admin_operations · text** (74 cross-edges)
- **src/pki +25 dirs** (70 cross-edges)
- **src/routes · get · finance** (64 cross-edges)
- **src/synthetic_seed +21 dirs** (64 cross-edges)
- **crates · GovExecError** (55 cross-edges)
- **checkout-edge/tests +6 dirs** (53 cross-edges)
- **routes/admin_ledger +2 dirs** (45 cross-edges)
- **routes/admin_writes +13 dirs** (40 cross-edges)
- **pg-report-engine/src +1 dirs** (38 cross-edges)
- **routes/admin_extras · col_text** (36 cross-edges)
- **routes/checkout +2 dirs** (29 cross-edges)
- **src/lifecycle_workers +14 dirs** (28 cross-edges)
- **routes/sandbox +1 dirs** (26 cross-edges)
- **routes/admin_writes · at** (26 cross-edges)
- **routes/merchant · at · account_writes** (21 cross-edges)
- **routes/merchant · row_text** (20 cross-edges)
- **routes/merchant · required_string** (18 cross-edges)
- **backup-daemon-rs/src +75 dirs** (16 cross-edges)
- **src/routes +14 dirs** (16 cross-edges)
- **pg-objstore/src · Pgos1Error** (16 cross-edges)
- **crates/pg-workers · MonitorCheckResult** (14 cross-edges)
- **pg-crypto/src +2 dirs** (13 cross-edges)
- **merchant-edge/src +7 dirs** (13 cross-edges)
- **src/synthetic_seed +3 dirs** (13 cross-edges)
- **pg-redis/src +2 dirs · parse** (11 cross-edges)
- **src/routes · get · admin_aml · tests** (11 cross-edges)
- **crates · json** (11 cross-edges)
- **src/routes · load_link** (10 cross-edges)
- **pg-workers/src · attempt** (9 cross-edges)
- **crates/pg-flow-engine · get** (9 cross-edges)
- **checkout-edge/src +11 dirs** (9 cross-edges)
- **routes/checkout · at** (8 cross-edges)
- **src/synthetic_seed · SyntheticSeedError** (7 cross-edges)
- **routes/merchant · at_key** (7 cross-edges)
- **src/seed · classify_stored_chrome_spec** (6 cross-edges)
- **pg-domain-auth/src +5 dirs** (6 cross-edges)
- **merchant-edge/src · insert** (6 cross-edges)
- **pg-report-engine/src +2 dirs** (6 cross-edges)
- **pg-domain-auth/src +2 dirs** (6 cross-edges)
- **checkout-edge/tests +8 dirs** (5 cross-edges)
- **crates · apply_decision** (5 cross-edges)
- **fake-rails-rs/src +3 dirs** (5 cross-edges)
- **routes/admin_writes +1 dirs · case_type_for_subject** (5 cross-edges)
- **routes/merchant +1 dirs · record_failure** (5 cross-edges)
- **pg-report-engine/src · catalog · authority · query** (5 cross-edges)
- **src/lifecycle_workers · build_communication_configurati…** (5 cross-edges)
- **src/remaining_workers · retention_days_from_setting** (4 cross-edges)
- **routes/admin_writes +2 dirs · ConfidentialityTier** (4 cross-edges)
- **routes/admin_writes · notification_addresses_are_mask…** (4 cross-edges)
- **pg-search/src +2 dirs** (4 cross-edges)
- **bins/backup-daemon-rs · CryptoError** (4 cross-edges)
- **src/remaining_workers +4 dirs** (4 cross-edges)
- **routes/admin_system · iso** (4 cross-edges)
- **routes/merchant · transcript_markdown** (4 cross-edges)
- **routes/checkout · open_with** (4 cross-edges)
- **src/routes · decode_error** (4 cross-edges)
- **pg-mtls/src** (4 cross-edges)
- **routes/merchant · notification_addresses_are_mask…** (3 cross-edges)
- **routes/admin_writes · kyb_expiry_and_actionability_fo…** (3 cross-edges)
- **crates · FlowStep** (3 cross-edges)
- **pg-domain-recon/src · ReconError** (3 cross-edges)
- **pg-objstore/src · io_error** (3 cross-edges)
- **src/synthetic_seed · tripoli_day** (3 cross-edges)
- **bins · aml** (3 cross-edges)
- **src/seed · get** (3 cross-edges)
- **routes/merchant · build_screening_subject** (3 cross-edges)
- **pg-domain-ledger/src · dec · repair** (3 cross-edges)
- **src/synthetic_seed · dec** (3 cross-edges)
- **pg-db/src · sqlstate** (3 cross-edges)
- **routes/admin_writes · inquiry_eligibility** (3 cross-edges)
- **src/seed · the_system_account_seed_keys_ar…** (3 cross-edges)
- **crates · RoundingMode** (3 cross-edges)
- **crates · ConfirmationPosting** (3 cross-edges)
- **src/remaining_workers +19 dirs** (3 cross-edges)
- **routes/admin_writes +1 dirs · detect_upload_mime** (3 cross-edges)
- **routes/admin_writes · compute_four_eyes_decision** (3 cross-edges)
- **pg-compliance/src · postmortem_rules_follow_severit…** (3 cross-edges)
- **bins/backup-daemon-rs · LocalRepoStore** (2 cross-edges)
- **routes/merchant +1 dirs · spec_hash** (2 cross-edges)
- **routes/admin_writes · FieldInput** (2 cross-edges)
- **merchant-edge/src · parse_disposition** (2 cross-edges)
- **src/routes +1 dirs** (2 cross-edges)
- **pg-workers/src · should_auto_repair** (2 cross-edges)
- **routes/merchant · allowed_url** (2 cross-edges)
- **pg-domain-auth/src · MerchantPrincipal** (2 cross-edges)
- **routes/merchant · verify_credential_set** (2 cross-edges)
- **routes/merchant · report_chrome_dependency** (2 cross-edges)
- **pg-gov-exec/src · masking_never_reveals_the_addre…** (2 cross-edges)
- **backup-daemon-rs/src +6 dirs** (2 cross-edges)
- **routes/merchant · payout_account_hash · onboarding_writes** (2 cross-edges)
- **routes/admin_writes · severity_mapping_and_sla_match_…** (2 cross-edges)
- **pg-guard/src · evaluate_aml_rules** (2 cross-edges)
- **src/platform_workers · HolderType** (2 cross-edges)
- **crates · apply_shard_repair** (2 cross-edges)
- **routes/admin_aml · request** (2 cross-edges)
- **crates · StorageObjectStatus** (2 cross-edges)
- **routes/merchant +1 dirs · supported_version_gates** (2 cross-edges)
- **pg-guard/src · evaluate_rule** (2 cross-edges)
- **routes/admin_writes · failed** (2 cross-edges)
- **routes/admin_writes +1 dirs · IncidentStatus** (2 cross-edges)
- **admin-edge/src · put** (2 cross-edges)
- **backup-daemon-rs/src +3 dirs** (2 cross-edges)
- **src/adapters +1 dirs** (2 cross-edges)
- **routes/merchant · iban_swift_and_utf16_truncation** (2 cross-edges)
- **pg-report-engine/src · date_value** (2 cross-edges)
- **src/synthetic_seed · ids_are_namespaced_and_monotonic** (2 cross-edges)
- **routes/admin_writes · email_validation_and_masking_fo…** (2 cross-edges)
- **bins/checkout-edge · EdgeFailure** (2 cross-edges)
- **backup-daemon-rs/src · sign_manifest** (2 cross-edges)
- **src/lifecycle_workers +1 dirs · deliver** (2 cross-edges)
- **core-rs/src +3 dirs · from_values** (2 cross-edges)
- **routes/admin_writes · kyb_upload_gate_detects_type_an…** (2 cross-edges)
- **pg-guard/src · InternalWatchlistProvider** (2 cross-edges)
- **pg-crypto/src · looks_like_pan** (2 cross-edges)
- **merchant-edge/src · json** (2 cross-edges)
- **src/platform_workers · contains_active_content** (2 cross-edges)
- **routes/merchant · env_text** (2 cross-edges)
- **pg-objstore/src · validate_stage** (1 cross-edges)
- **src/remaining_workers · purge_table** (1 cross-edges)
- **pg-edge/src · MultipartError** (1 cross-edges)
- **src/seed +5 dirs** (1 cross-edges)
- **pg-workers/src · snapshot** (1 cross-edges)
- **routes/admin_writes · adjustment_money_validation_mat…** (1 cross-edges)
- **pg-compliance/src · responders_are_validated_and_ro…** (1 cross-edges)
- **routes/admin_merchant360 +1 dirs** (1 cross-edges)
- **routes/admin_writes · patch_fields_use_the_top_level_…** (1 cross-edges)
- **crates/pg-flow-engine · reserve_on** (1 cross-edges)
- **routes/merchant · phone_and_email_follow_the_ts_t…** (1 cross-edges)
- **routes/merchant · google_jwks** (1 cross-edges)
- **merchant-edge/src · from_env** (1 cross-edges)
- **routes/merchant · verify_password_or_dummy** (1 cross-edges)
- **checkout-edge/src · map_core_http_error** (1 cross-edges)
- **routes/merchant · base_url_of** (1 cross-edges)
- **pg-upstream/src +8 dirs** (1 cross-edges)
- **pg-report-engine/src · civil_arithmetic_handles_leap_y…** (1 cross-edges)
- **pg-flow-engine/src · compile_url** (1 cross-edges)
- **pg-workers/src · InboundEventRow** (1 cross-edges)
- **routes/merchant · should_send_sms** (1 cross-edges)
- **src/synthetic_seed · set** (1 cross-edges)
- **bins · handle_route** (1 cross-edges)
- **admin-edge/src +15 dirs** (1 cross-edges)
- **bins · parse_atom** (1 cross-edges)
- **routes/admin_report_engine · actor_allowed** (1 cross-edges)
- **src/synthetic_seed · int** (1 cross-edges)
- **routes/checkout · ipv4_to_u32** (1 cross-edges)
- **routes/merchant · scan_kyb_bytes** (1 cross-edges)
- **src/lifecycle_workers · masks_hide_the_useful_part_of_a…** (1 cross-edges)
- **routes/checkout · process_inbound** (1 cross-edges)
- **pg-domain-academy/src · identifier_validation_is_strict** (1 cross-edges)
- **pg-ledger/src · ShardVerification** (1 cross-edges)
- **checkout-edge/src · redact_headers** (1 cross-edges)
- **pg-flow-engine/src · Node** (1 cross-edges)
- **core-rs/tests · dispatch** (1 cross-edges)
- **routes/merchant · payout_owner_mismatch** (1 cross-edges)
- **pg-crypto/src · OutputEncoding** (1 cross-edges)
- **bins/backup-daemon-rs · backup_physical** (1 cross-edges)
- **src/lifecycle_workers · the_policy_reproduces_the_ts_or…** (1 cross-edges)
- **pg-egress/src · EgressError** (1 cross-edges)
- **pg-edge/src · assert_session_shape** (1 cross-edges)
- **routes/admin_writes · normalize_redirect_domain** (1 cross-edges)
- **core-rs/src +1 dirs · send** (1 cross-edges)
- **routes/admin_commerce** (1 cross-edges)
- **pg-egress/src +10 dirs** (1 cross-edges)
- **pg-crypto/src · is_sensitive_field_name** (1 cross-edges)
- **routes/admin_operations · CaseDef** (1 cross-edges)
- **pg-egress/src +2 dirs · apply_auth** (1 cross-edges)
- **routes/admin_writes · run_amount_pipeline_contract** (1 cross-edges)
- **routes/admin_merchant360** (1 cross-edges)
- **routes/merchant · base64url_round_trip_and_link_k…** (1 cross-edges)
- **pg-crypto/src · canonicalize** (1 cross-edges)
- **admin-edge/src +3 dirs** (1 cross-edges)
- **src/cli** (1 cross-edges)
- **pg-workers/src +17 dirs** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1774")
explore(operation:"context", task:"understand src/routes +69 dirs", format:"gcx")
relations(operation:"usages", target:{symbol:"backend-rs/bins/core-rs/src/routes/admin_gateways/versions.rs::version_detail"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
