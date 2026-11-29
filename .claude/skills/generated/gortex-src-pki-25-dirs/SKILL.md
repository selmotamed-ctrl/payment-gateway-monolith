---
name: gortex-src-pki-25-dirs
description: "Work in the src/pki +25 dirs area — 785 symbols across 49 files (82% cohesion)"
---

# src/pki +25 dirs

785 symbols | 49 files | 82% cohesion

## When to Use

Use this skill when working on files in:
- `backend-rs/bins/admin-edge/src/client.rs`
- `backend-rs/bins/backup-daemon-rs/src/artifacts.rs`
- `backend-rs/bins/backup-daemon-rs/src/engine.rs`
- `backend-rs/bins/backup-daemon-rs/src/engine/pg_native.rs`
- `backend-rs/bins/backup-daemon-rs/tests/crypto_envelope_test.rs`
- `backend-rs/bins/checkout-edge/tests/core_internal_client.rs`
- `backend-rs/bins/core-rs/src/config.rs`
- `backend-rs/bins/core-rs/src/migrate/history.rs`
- `backend-rs/bins/core-rs/src/migrate/lint.rs`
- `backend-rs/bins/core-rs/src/migrate/mod.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/tests.rs`
- `backend-rs/bins/core-rs/src/routes/admin_report_engine/writes.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/academy.rs`
- `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant.rs`
- `backend-rs/bins/fake-rails-rs/src/statements.rs`
- `backend-rs/bins/merchant-edge/src/config.rs`
- `backend-rs/bins/merchant-edge/src/upstream.rs`
- `backend-rs/bins/merchant-edge/tests/client_build.rs`
- `backend-rs/bins/merchant-edge/tests/mtls_handshake.rs`
- `backend-rs/bins/pgctl/src/cli.rs`
- `backend-rs/bins/pgctl/src/commands.rs`
- `backend-rs/bins/pgctl/src/commands_ops.rs`
- `backend-rs/bins/pgctl/src/commands_provision.rs`
- `backend-rs/bins/pgctl/src/pki/catalog.rs`
- `backend-rs/bins/pgctl/src/pki/commands.rs`
- `backend-rs/bins/pgctl/src/pki/inventory.rs`
- `backend-rs/bins/pgctl/src/pki/issue.rs`
- `backend-rs/bins/pgctl/src/pki/revocation.rs`
- `backend-rs/bins/pgctl/src/pki/storage.rs`
- `backend-rs/bins/pgctl/src/pki/timeutil.rs`
- `backend-rs/bins/pgctl/src/pki/verify.rs`
- `backend-rs/bins/pgctl/src/release/build.rs`
- `backend-rs/bins/pgctl/src/release/manifest.rs`
- `backend-rs/bins/pgctl/src/release/mod.rs`
- `backend-rs/bins/pgctl/src/release/sign.rs`
- `backend-rs/bins/pgctl/src/ssh/local.rs`
- `backend-rs/bins/pgctl/src/state.rs`
- `backend-rs/bins/pgctl/src/util.rs`
- `backend-rs/bins/wal-fetch/src/fetch.rs`
- `backend-rs/crates/pg-db/src/pool.rs`
- `backend-rs/crates/pg-deploy-config/src/import_env.rs`
- `backend-rs/crates/pg-deploy-config/src/lib.rs`
- `backend-rs/crates/pg-deploy-config/src/model.rs`
- `backend-rs/crates/pg-deploy-plan/src/plan.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/mod.rs`
- `backend-rs/crates/pg-edge/src/multipart.rs`
- `backend-rs/crates/pg-egress/src/executor.rs`
- `backend-rs/crates/pg-workers/src/runtime.rs`

## Key Files

| File | Symbols |
|------|---------|
| `backend-rs/bins/admin-edge/src/client.rs` | config, builds_the_mtls_client_with_the_ring_provider, new |
| `backend-rs/bins/backup-daemon-rs/src/artifacts.rs` | parse_bucket_spec, value, bucket_specs_parse_both_forms |
| `backend-rs/bins/backup-daemon-rs/src/engine.rs` | RecoverResult, initialized_empty_dir, recovery_conf, replayed_lsn |
| `backend-rs/bins/backup-daemon-rs/src/engine/pg_native.rs` | recover_physical, request, source, recover, destination, ... |
| `backend-rs/bins/backup-daemon-rs/tests/crypto_envelope_test.rs` | the_envelope_has_the_documented_layout, compress, the_wrong_master_key_target_or_backup_id_cannot_open_it, seal_options, seal_one, ... |
| `backend-rs/bins/checkout-edge/tests/core_internal_client.rs` | reqwest_transport_builds_with_the_internal_client_certificate |
| `backend-rs/bins/core-rs/src/config.rs` | validate_files |
| `backend-rs/bins/core-rs/src/migrate/history.rs` | imported_bytes_match_the_typescript_tree, history, rejects_a_changed_manifest, rejects_a_missing_script_and_a_missing_directory |
| `backend-rs/bins/core-rs/src/migrate/lint.rs` | ok |
| `backend-rs/bins/core-rs/src/migrate/mod.rs` | new_scaffolds_a_lint_clean_migration, run_new, args |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/tests.rs` | response, read |
| `backend-rs/bins/core-rs/src/routes/admin_report_engine/writes.rs` | enum_message, options |
| `backend-rs/bins/core-rs/src/routes/checkout/academy.rs` | track_titles_match_the_ts_map_and_fall_back, track_title, track_id |
| `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs` | parts, fingerprint, fingerprint_drops_absent_and_empty_parts_and_joins_with_a_pipe |
| `backend-rs/bins/core-rs/src/routes/merchant.rs` | key, values, set_in_filter, map |
| `backend-rs/bins/fake-rails-rs/src/statements.rs` | lines, to_csv |
| `backend-rs/bins/merchant-edge/src/config.rs` | defaults_match_the_typescript_schema |
| `backend-rs/bins/merchant-edge/src/upstream.rs` | timeout_ms, build_client, paths |
| `backend-rs/bins/merchant-edge/tests/client_build.rs` | cert, ca, Pki, pki, dir, ... |
| `backend-rs/bins/merchant-edge/tests/mtls_handshake.rs` | pki |
| `backend-rs/bins/pgctl/src/cli.rs` | now, dir, within_days, Dev, Verify, ... |
| `backend-rs/bins/pgctl/src/commands.rs` | import_refuses_card_data_and_writes_nothing |
| `backend-rs/bins/pgctl/src/commands_ops.rs` | route_table_and_workers_commands_write_files, push_is_a_dry_run_and_names_the_edge_hosts |
| `backend-rs/bins/pgctl/src/commands_provision.rs` | the_out_flag_writes_the_same_plan |
| `backend-rs/bins/pgctl/src/pki/catalog.rs` | roles, leaf_days, config, name, config_with, ... |
| `backend-rs/bins/pgctl/src/pki/commands.rs` | args, leaf_days, args, paths, cli, ... |
| `backend-rs/bins/pgctl/src/pki/inventory.rs` | scan_leaf_specs, der, data, kind, data, ... |
| `backend-rs/bins/pgctl/src/pki/issue.rs` | ca_has_root_and_intermediate_and_secure_modes, ca_exists, PkiPaths, root_cert, intermediate_pem, ... |
| `backend-rs/bins/pgctl/src/pki/revocation.rs` | serial, selector, now, setup, added, ... |
| `backend-rs/bins/pgctl/src/pki/storage.rs` | client_name, request, host, is_empty, dir_override_changes_paths, ... |
| `backend-rs/bins/pgctl/src/pki/timeutil.rs` | epoch_and_known_dates_round_trip, ymd_from_unix, unix, timestamp, civil_from_days, ... |
| `backend-rs/bins/pgctl/src/pki/verify.rs` | inner, within_days, Problems, message, now, ... |
| `backend-rs/bins/pgctl/src/release/build.rs` | workers_target, commit, demo_config, options, build, ... |
| `backend-rs/bins/pgctl/src/release/manifest.rs` | sample_manifest, entry, manifest, file, path, ... |
| `backend-rs/bins/pgctl/src/release/mod.rs` | Sign, source, source, source, program, ... |
| `backend-rs/bins/pgctl/src/release/sign.rs` | verify_file, archive, signing_a_missing_archive_fails, sign_file, archive, ... |
| `backend-rs/bins/pgctl/src/ssh/local.rs` | max_bytes, remote, path, download, download_is_capped, ... |
| `backend-rs/bins/pgctl/src/state.rs` | default_path |
| `backend-rs/bins/pgctl/src/util.rs` | data, expand_tilde, json_has_a_trailing_newline, value, path, ... |
| `backend-rs/bins/wal-fetch/src/fetch.rs` | unsafe_names_are_refused_before_touching_the_filesystem, path, a_missing_destination_directory_is_an_io_error, UnsafeName, hex_lower, ... |
| `backend-rs/crates/pg-db/src/pool.rs` | display |
| `backend-rs/crates/pg-deploy-config/src/import_env.rs` | storage_nodes_and_pgbouncer_roles_merge_by_ssh_endpoint |
| `backend-rs/crates/pg-deploy-config/src/lib.rs` | message, load_toml_file, config, path, Serialize, ... |
| `backend-rs/crates/pg-deploy-config/src/model.rs` | sudo_password, peer_address, ssh_key, ssh_user, roles, ... |
| `backend-rs/crates/pg-deploy-plan/src/plan.rs` | role, host, name, address |
| `backend-rs/crates/pg-deploy-plan/src/storage/mod.rs` | hosts, notes, mode, schema, target, ... |
| `backend-rs/crates/pg-edge/src/multipart.rs` | is_file |
| `backend-rs/crates/pg-egress/src/executor.rs` | paths, from_paths |
| `backend-rs/crates/pg-workers/src/runtime.rs` | join |

## Entry Points

- `backend-rs/bins/pgctl/src/pki/commands.rs::cli_smoke_init_issue_inventory_verify_renew_revoke_dev`

## Connected Communities

- **backup-daemon-rs/src +79 dirs** (113 cross-edges)
- **src/routes +69 dirs** (66 cross-edges)
- **pgctl/src +11 dirs** (16 cross-edges)
- **src/lifecycle_workers +14 dirs** (11 cross-edges)
- **pgctl/src · TransportError** (7 cross-edges)
- **src/migrate +1 dirs** (6 cross-edges)
- **checkout-edge/src +11 dirs** (4 cross-edges)
- **src/migrate · contains** (4 cross-edges)
- **bins/backup-daemon-rs · backup_physical** (4 cross-edges)
- **src/migrate · get** (2 cross-edges)
- **checkout-edge/tests +8 dirs** (2 cross-edges)
- **src/pki** (2 cross-edges)
- **checkout-edge/tests +6 dirs** (2 cross-edges)
- **pgctl/src · sanitize_component** (2 cross-edges)
- **fake-rails-rs/src +3 dirs** (1 cross-edges)
- **bins/backup-daemon-rs · ingest_stream** (1 cross-edges)
- **bins/backup-daemon-rs · CryptoError** (1 cross-edges)
- **bins · aml** (1 cross-edges)
- **backup-daemon-rs/src +75 dirs** (1 cross-edges)
- **crates · error** (1 cross-edges)
- **wal-fetch/src** (1 cross-edges)
- **backup-daemon-rs/tests · tampering_fails_closed** (1 cross-edges)
- **bins/core-rs** (1 cross-edges)
- **pg-upstream/src +8 dirs** (1 cross-edges)
- **merchant-edge/src · from_env** (1 cross-edges)
- **pg-redis/src +2 dirs · parse** (1 cross-edges)
- **backup-daemon-rs/src +6 dirs** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1540")
explore(operation:"context", task:"understand src/pki +25 dirs", format:"gcx")
relations(operation:"usages", target:{symbol:"backend-rs/bins/pgctl/src/pki/commands.rs::cli_smoke_init_issue_inventory_verify_renew_revoke_dev"}, format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
