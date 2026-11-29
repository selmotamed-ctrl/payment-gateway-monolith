---
name: gortex-routes-admin-commerce-12-dirs
description: "Work in the routes/admin_commerce +12 dirs area — 918 symbols across 51 files (84% cohesion)"
---

# routes/admin_commerce +12 dirs

918 symbols | 51 files | 84% cohesion

## When to Use

Use this skill when working on files in:
- `backend-rs/bins/core-rs/src/routes/admin_aml/list.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/applications.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/catalog.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/common.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/merchants.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/summaries.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/transactions.rs`
- `backend-rs/bins/core-rs/src/routes/admin_commerce/wallets.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/gateways.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/inbound.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/platform.rs`
- `backend-rs/bins/core-rs/src/routes/admin_extras/support.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/credentials.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/gateways.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/inquiries.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/rails.rs`
- `backend-rs/bins/core-rs/src/routes/admin_gateways/route_health.rs`
- `backend-rs/bins/core-rs/src/routes/admin_ledger/audit.rs`
- `backend-rs/bins/core-rs/src/routes/admin_ledger/journal.rs`
- `backend-rs/bins/core-rs/src/routes/admin_merchant360/changes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_merchant360/lists.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/approvals.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/attempts.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/disputes.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/finance.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/onboarding.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/operator_cases.rs`
- `backend-rs/bins/core-rs/src/routes/admin_operations/reconciliation.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/dashboard.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/helpers.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/settings.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/storage.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/system.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/users.rs`
- `backend-rs/bins/core-rs/src/routes/admin_system/writes.rs`
- `backend-rs/bins/core-rs/src/routes/merchant.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/account.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/commerce.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/wallets.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/admin.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/merchant.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/support.rs`
- `backend-rs/crates/pg-db/src/audit.rs`
- `backend-rs/crates/pg-db/src/error.rs`
- `backend-rs/crates/pg-db/src/leader_pg.rs`
- `backend-rs/crates/pg-db/src/list_query.rs`
- `backend-rs/crates/pg-db/src/meta.rs`
- `backend-rs/crates/pg-db/src/replica.rs`
- `backend-rs/crates/pg-db/src/uow.rs`
- `backend-rs/crates/pg-db/tests/live_pg.rs`

## Key Files

| File | Symbols |
|------|---------|
| `backend-rs/bins/core-rs/src/routes/admin_aml/list.rs` | reports_columns, incident_search_keeps_existing_binds, build, spec, cases_spec, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/applications.rs` | columns, spec, whitelist_modes_follow_the_ts_branching |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/catalog.rs` | token_columns, filters_and_sorts_are_declared, payment_link_columns, pos_columns, token_spec, ... |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/common.rs` | appended_conditions_keep_placeholder_order |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/merchants.rs` | spec, can_sensitive, columns, filters_map_to_text_casts_and_sorts_to_the_enum |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/summaries.rs` | audit_spec, audit_columns, audit_list_defaults_are_ten_per_page_newest_first |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/transactions.rs` | list_spec, list_columns |
| `backend-rs/bins/core-rs/src/routes/admin_commerce/wallets.rs` | wallet_filters_use_the_enum_text_cast, columns, spec |
| `backend-rs/bins/core-rs/src/routes/admin_extras/gateways.rs` | rail_columns, rail_spec, route_spec, gateway_spec, gateway_columns, ... |
| `backend-rs/bins/core-rs/src/routes/admin_extras/inbound.rs` | spec, columns |
| `backend-rs/bins/core-rs/src/routes/admin_extras/platform.rs` | users_columns, users_spec |
| `backend-rs/bins/core-rs/src/routes/admin_extras/support.rs` | map, spec, build_page_from, columns |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/credentials.rs` | spec, columns |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/gateways.rs` | gateway_spec, gateway_columns |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/inquiries.rs` | spec, columns |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/rails.rs` | spec, columns |
| `backend-rs/bins/core-rs/src/routes/admin_gateways/route_health.rs` | spec, columns |
| `backend-rs/bins/core-rs/src/routes/admin_ledger/audit.rs` | audit_spec, audit_columns |
| `backend-rs/bins/core-rs/src/routes/admin_ledger/journal.rs` | journal_list_spec, journal_columns |
| `backend-rs/bins/core-rs/src/routes/admin_merchant360/changes.rs` | detail_changes_columns, detail_changes_spec, detail_changes_spec_only_pages_by_created_at |
| `backend-rs/bins/core-rs/src/routes/admin_merchant360/lists.rs` | support, default_page_sizes_match_the_ts_routes, audit_spec, cashouts_columns, adjustments_spec, ... |
| `backend-rs/bins/core-rs/src/routes/admin_operations/approvals.rs` | columns, spec |
| `backend-rs/bins/core-rs/src/routes/admin_operations/attempts.rs` | list_columns, support, list_columns_with_search, list_spec |
| `backend-rs/bins/core-rs/src/routes/admin_operations/disputes.rs` | spec, columns |
| `backend-rs/bins/core-rs/src/routes/admin_operations/finance.rs` | adjustment_columns, cashout_spec, cashout_columns, adjustment_spec |
| `backend-rs/bins/core-rs/src/routes/admin_operations/onboarding.rs` | kyb_columns, kyb_spec, join_columns, join_spec |
| `backend-rs/bins/core-rs/src/routes/admin_operations/operator_cases.rs` | columns, spec |
| `backend-rs/bins/core-rs/src/routes/admin_operations/reconciliation.rs` | source_columns, run_spec, source_spec, run_columns |
| `backend-rs/bins/core-rs/src/routes/admin_system.rs` | path, recent_activity_clamps_the_limit, state_or_skip, request, database_url, ... |
| `backend-rs/bins/core-rs/src/routes/admin_system/dashboard.rs` | ApprovalDomainAge, currency, state, request, state, ... |
| `backend-rs/bins/core-rs/src/routes/admin_system/helpers.rs` | extract_template_variables, enum_filters_reject_unknown_and_empty_lists, now, keys, raw, ... |
| `backend-rs/bins/core-rs/src/routes/admin_system/settings.rs` | checkout_support_history, email_secret, CheckoutSupportRow, email, env_has_any, ... |
| `backend-rs/bins/core-rs/src/routes/admin_system/storage.rs` | Text, row, allowed, state, object_sort_column, ... |
| `backend-rs/bins/core-rs/src/routes/admin_system/system.rs` | state, state, request, body, request, ... |
| `backend-rs/bins/core-rs/src/routes/admin_system/users.rs` | users_summary, list_users, _request, source_rows, scope_clause, ... |
| `backend-rs/bins/core-rs/src/routes/admin_system/writes.rs` | body, subject, confidentiality, TemplateUpdate, checklist, ... |
| `backend-rs/bins/core-rs/src/routes/merchant.rs` | Timestamptz, Uuid, TextArray, DateOnly, path, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/account.rs` | request, _payload, principal, list_pos_terminals, state, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/commerce.rs` | state, state, _payload, request, list_payments, ... |
| `backend-rs/bins/core-rs/src/routes/merchant/wallets.rs` | list_wallets, state, _payload, principal, request |
| `backend-rs/bins/core-rs/src/routes/sandbox/admin.rs` | state, request, state, load_merchants, load_audits, ... |
| `backend-rs/bins/core-rs/src/routes/sandbox/merchant.rs` | request, load_studio_applications, request, js_number, list_account_lines, ... |
| `backend-rs/bins/core-rs/src/routes/sandbox/support.rs` | built, bind_text, build_list, request, invalid_filter, ... |
| `backend-rs/crates/pg-db/src/audit.rs` | actor_id, client_ip, enqueue_audit_outbox, created_at, role, ... |
| `backend-rs/crates/pg-db/src/error.rs` | field, key, 0, Url, Sqlx, ... |
| `backend-rs/crates/pg-db/src/leader_pg.rs` | error_display_mentions_session_safety |
| `backend-rs/crates/pg-db/src/list_query.rs` | Decimal, BigInt, path, kind, column, ... |
| `backend-rs/crates/pg-db/src/meta.rs` | for_table, table |
| `backend-rs/crates/pg-db/src/replica.rs` | ReplicaRouter, replicas, consistency, round_robin, snapshots, ... |
| `backend-rs/crates/pg-db/src/uow.rs` | data, payload, connection, flush_outbox, connection, ... |
| `backend-rs/crates/pg-db/tests/live_pg.rs` | pool_or_skip, kind, url, pool_pins_utc_and_carries_the_application_name, unit_of_work_flushes_outbox_and_audit_atomically, ... |

## Connected Communities

- **src/routes +69 dirs** (136 cross-edges)
- **backup-daemon-rs/src +79 dirs** (89 cross-edges)
- **src/routes · get · finance** (40 cross-edges)
- **src/pki +25 dirs** (6 cross-edges)
- **routes/sandbox +1 dirs** (6 cross-edges)
- **crates · json** (5 cross-edges)
- **pg-workers/src +17 dirs** (4 cross-edges)
- **src/lifecycle_workers +14 dirs** (4 cross-edges)
- **src/routes · get · admin_aml · view** (3 cross-edges)
- **pg-db/src · two_failures_mark_unhealthy_and…** (3 cross-edges)
- **routes/admin_system · period_and_currency_follow_the_…** (3 cross-edges)
- **core-rs/src +3 dirs · from_values** (2 cross-edges)
- **routes/admin_system · success_rate_percent** (2 cross-edges)
- **merchant-edge/tests +4 dirs** (2 cross-edges)
- **routes/admin_system · approval_domain** (1 cross-edges)
- **checkout-edge/tests +6 dirs** (1 cross-edges)
- **checkout-edge/tests +8 dirs** (1 cross-edges)
- **routes/admin_writes +13 dirs** (1 cross-edges)
- **routes/admin_aml · request** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1539")
explore(operation:"context", task:"understand routes/admin_commerce +12 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
