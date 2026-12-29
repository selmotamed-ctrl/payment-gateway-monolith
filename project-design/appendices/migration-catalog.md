# Migration Catalog

<!-- GENERATED FILE. Edit backend-rs/db/migrations/** instead. Do not hand-edit this file. -->

| Migration | Lines | First comment |
| :--- | ---: | :--- |
| `20261103000000_postgres18_init` | 2839 | PostgreSQL 18 baseline. Replaces the legacy MySQL migration history. |
| `20261103120000_postgres18_storage_engine` | 115 | ============================================================================ |
| `20261103130000_cqrs_read_models` | 27 | CQRS read models maintained asynchronously by OutboxRelayWorker. |
| `20261103180000_storage_hardening` | 259 | ============================================================================ |
| `20261104090000_db_read_write_optimisation` | 97 | ============================================================================ |
| `20261104120000_mfa_challenges` | 51 | ============================================================================ |
| `20261105090000_append_only_ledger_guards` | 158 | ============================================================================ |
| `20261105130000_statement_unique_source_file_hash` | 33 | GAP-018: statement file hashes are unique per statement source, not globally. |
| `20261107090000_shard_sequenced_checkpoints` | 174 | ============================================================================ |
| `20261107120000_inbound_event_claims` | 22 | Lease-based claim for the inbound webhook inbox. |
| `20261107150000_shard_repairs` | 53 | ============================================================================ |
| `20261108090000_partition_truncate_guard` | 81 | Partitions created after 20261105090000_append_only_ledger_guards had no TRUNCATE guard. |
| `20261108100000_session_revocations` | 25 | Durable copy of the session revoke list. |
| `20261109110000_refund_inquiry_job_type` | 7 | AUTO-20: durable follow-up of refunds stuck in EXECUTING. |
| `20261109120000_outbox_dead_letter_worker_cursors` | 42 | ============================================================================ |
| `20261109130000_journal_partition_worker` | 64 | ============================================================================ |
| `20261109140000_expiry_housekeeping` | 30 | ============================================================================ |
| `20261109150000_deadline_stages` | 27 | ============================================================================ |
| `20261109160000_reconciliation_automation` | 17 | ============================================================================ |
| `20261109170000_kyb_scan_automation` | 33 | ============================================================================ |
| `20261109180000_audit_chain_anchors` | 42 | ============================================================================ |
| `20261109190000_regulatory_report_automation` | 47 | ============================================================================ |
| `20261109200000_merchant_webhooks` | 74 | ============================================================================ |
| `20261109210000_ledger_query_and_index_optimization` | 189 | ============================================================================ |
| `20261110090000_resilient_journal_partitions` | 87 | ============================================================================ |
| `20261110120000_dynamic_report_engine_sdk` | 147 | ============================================================================ |
| `20261110130000_report_engine_merchant_and_aml` | 42 | ============================================================================ |
| `20261110140000_declarative_regulatory_reporting` | 188 |  |
| `20261110150000_report_template_binding` | 4 |  |
| `20261110160000_incident_management` | 129 | Incident management (expanded): lifecycle, timeline, responders, actions, links and communications. |
| `20261110170000_docx_report_output` | 4 |  |
| `20261110180000_external_filing_adapters` | 47 |  |
| `20261110190000_merchant_report_engine` | 117 | ============================================================================ |
| `20261111090000_report_tenant_and_filing_integrity` | 92 | ============================================================================ |
| `20261111120000_report_engine_versioning` | 40 | Schema version 34: report/chrome compatibility provenance and default revocation. |
| `20261111130000_merchant_report_chrome` | 40 | Schema version 35: merchant-owned report headers and footers. |
| `20261112000000_v36_enterprise_object_storage_engine` | 311 | ============================================================================ |
| `20261112090000_journal_partition_storage_and_race` | 122 | ============================================================================ |
| `20261113090000_storage_engine_hardening` | 183 | Shared object & asset storage hardening (schema version 37). |
| `20261113120000_v38_sandbox_execution_plane` | 157 | v38: strict LIVE vs SANDBOX execution-plane separation. |
| `20261114090000_v39_sandbox_studio` | 17 | v39: Sandbox Studio parity fields. |
| `20261116090000_merchant_chrome_tenant_integrity` | 47 | ============================================================================ |
| `20261116120000_route_health_automation` | 156 | Route health automation, canary traffic and admin overrides (schema version 40). |
| `20261116130000_case_management_taxonomy` | 80 | Type-aware operator case management (schema version 41). |
| `20261116130000_schema_version_agreement` | 19 | ============================================================================ |
| `20261123100000_opaque_academy_certificates` | 80 | Opaque, revocable Academy certificates (schema version 42). |
| `20261124120000_append_only_case_and_storage_guards` | 83 | Schema version 43: close the remaining append-only gaps (GAP-075). |
| `20261124150000_currency_context_and_aggregates` | 69 | Schema version 44: explicit reconciliation context for settlement sweeps. |
| `20261124170000_attempt_wallet_snapshot` | 23 | Schema version 45: snapshot the settlement wallet on each attempt. |
| `20261126100000_communication_channels` | 124 | Schema v46: email-primary communication, encrypted platform-setting secrets, |
| `20261129160000_retention_role_and_purge` | 189 | S-DB-02: close the audit-log delete bypass with a definer-only retention purge. |
| `20261130120000_incident_array_not_null` | 14 | Prisma models `String[]` as a non-null list. The original incident migration created these |
| `20261130140000_db_integrity_hardening` | 202 | ============================================================================ |
| `20261201090000_evolution_database_v2` | 856 | ============================================================================ |
| `20261201090100_evolution_v2_concurrent_indexes` | 35 | pgw:no-transaction |
| `20261202090000_system_finalization_checkout_and_logs` | 16 | ============================================================================ |
| `20261202100000_gateway_wire_logs` | 30 | F3: Gateway HTTP wire logs (PII-redacted) + regulatory report correction lineage. |
| `20261203090000_system_finalization_runtime` | 46 | ============================================================================ |
| `20261203100000_finalization_followups` | 53 | pgw:no-transaction |
| `20261206150000_ledger_projection_shards_and_hot_indexes` | 94 | pgw:no-transaction |
| `20261207010000_r1_ledger_shards_trigger_hot_indexes` | 74 | pgw:no-transaction |
| `20261207020000_r2_route_daily_cov_idx` | 13 | pgw:no-transaction |
| `20261207030000_r3_aml_cov_indexes` | 15 | pgw:no-transaction |
| `20261207040000_r4_plane_fence_trigger_fastpath` | 40 | Round 4: Short-circuit enforce_execution_plane_env_fence() when env is unchanged |
| `20261207050000_r5_reporting_rules_subject_idx` | 8 | pgw:no-transaction |
| `20261207060000_r6_ledger_shard_widen_64_128` | 32 | Round 6: Widen GATEWAY_FEE_EXPENSE, GATEWAY_FEE_ACCRUAL, PROVIDER_FEE_EXPENSE, |
| `20261207070000_r8_partition_prune_and_dedup_indexes` | 77 | pgw:no-transaction |
| `20261207080000_r9_outbox_autovacuum_and_index` | 27 | pgw:no-transaction |
| `20261207120000_v2_r1_created_keyset_index` | 36 | pgw:no-transaction |
| `20261207121000_v2_r1_merchant_read_indexes` | 28 | pgw:no-transaction |
| `20261207122000_v2_r1_search_recency_indexes` | 33 | pgw:no-transaction |
| `20261207124000_v2_r2_grace_expiry_index` | 22 | pgw:no-transaction |
| `20261207125000_v2_r4_drop_unused_tz_index` | 16 | pgw:no-transaction |
| `20261209120000_approval_single_open_subject` | 71 | pgw:no-transaction |
| `20261210000000_access_roles_and_direct_authorities` | 198 | Access roles, additive/direct authority overrides and lossless backfill. |
| `20261210010000_schema_version_49` | 8 | Advance singleton schema_versions row to 49 for 20261210000000_access_roles_and_direct_authorities. |
| `20261211140000_merchant_runtime_default_privileges` | 8 | GAP-092: `pgw_merchant_rt` received SELECT/INSERT/UPDATE on the tables that existed at schema 48 |
| `20261216090000_gateway_suspension_and_health` | 129 | pgw:no-transaction |
| `20261217090000_provider_identity_and_plane_policy` | 572 | Provider identity, execution-plane hardening and provider policy enforcement (schema 51). |
| `20261217091000_provider_identity_indexes` | 13 | pgw:no-transaction |
| `20261217120000_object_storage_plane_isolation` | 379 | pgw:no-transaction |
| `20261217130000_crypto_profile_tolerance_seconds` | 26 | Persist the crypto-profile tolerance (schema 53). |
| `20261218100000_sandbox_refund_operations` | 77 | pgw:no-transaction |
| `20261226080000_outbox_aggregate_id_idx` | 11 | pgw:no-transaction |
| `20261226081000_partial_ledger_entry_id_unique` | 18 | pgw:no-transaction |
| `20261226090000_attempt_search_index_slim` | 25 | pgw:no-transaction |
| `20261226091000_drop_unused_attempt_indexes` | 20 | pgw:no-transaction |
| `20261226092000_plane_fence_update_fast_path` | 25 | Add an UPDATE fast path to enforce_execution_plane_env_fence() when env is unchanged. |
| `20261228110000_checkout_window_abandonment` | 7 | Per-document identifiers are random, contain no payer data, and live only with the attempt. |
| `20261229120000_financial_integrity_guards` | 197 | Financial integrity hardening: GL account lifecycle, wallet binding, reclassification |
| `20261229121000_financial_integrity_indexes` | 63 | pgw:no-transaction |
