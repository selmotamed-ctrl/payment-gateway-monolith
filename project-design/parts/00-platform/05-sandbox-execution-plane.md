---
id: platform.sandbox
title: Parallel Sandbox Execution Plane
status: implemented
confidence: high
last_verified: 2026-12-03
verified_against: system-finalization-2026-12-02
code:
  - backend-rs/bins/core-rs/src/state.rs
  - backend-rs/bins/core-rs/src/auth.rs
  - backend-rs/bins/core-rs/src/auth/sandbox_mirror.rs
  - admin-front/src/state/api/index.ts
  - merchant-front/src/state/api/index.ts
  - backend-rs/bins/core-rs/src/security/plane_fence.rs
  - backend-rs/bins/core-rs/src/routes/sandbox.rs
  - backend-rs/bins/core-rs/src/routes/sandbox/**
  - backend-rs/bins/core-rs/src/routes/checkout/**
  - backend-rs/bins/core-rs/src/routes/merchant/**
  - backend-rs/bins/core-rs/src/routes/admin_evolution.rs
  - backend-rs/crates/pg-config/src/sandbox_sync.rs
  - backend-rs/crates/pg-domain-auth/src/**
  - backend-rs/crates/pg-upstream/src/config.rs
  - backend-rs/crates/pg-deploy-config/src/model.rs
  - backend-rs/crates/pg-deploy-plan/src/plan.rs
  - backend-rs/bins/pgctl/src/sandbox_sync.rs
  - backend-rs/bins/merchant-edge/src/handlers.rs
  - backend-rs/bins/admin-edge/src/sandbox.rs
  - backend-rs/bins/checkout-edge/src/service.rs
  - backend-rs/bins/fake-rails-rs/src/accounts.rs
  - backend-rs/bins/fake-rails-rs/src/statements.rs
  - backend-rs/db/migrations/20261113120000_v38_sandbox_execution_plane
  - backend-rs/db/migrations/20261114090000_v39_sandbox_studio
  - checkout-front/src/features/sandbox/SandboxCheckoutInspector.tsx
  - merchant-front/src/pages/sandbox/**
  - admin-front/src/pages/sandbox/**
design_sources:
  - design/13-sandbox/parallel_sandbox_and_fake_rails_emulation_engine_plan.md
  - design/14-rust-port/06_features_and_dynamic_configuration.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - backend-rs/bins/core-rs/tests/**
  - backend-rs/bins/core-rs/src/auth/sandbox_mirror.rs
  - backend-rs/bins/core-rs/tests/migrate_pg.rs
  - backend-rs/crates/pg-guard/tests/**
  - backend-rs/bins/fake-rails-rs/tests/**
  - backend-rs/bins/merchant-edge/tests/**
  - backend-rs/bins/admin-edge/src/http_tests.rs
  - backend-rs/bins/checkout-edge/tests/sandbox_checkout_forward.rs
  - backend-rs/bins/pgctl/src/sandbox_sync.rs
  - backend-rs/crates/pg-deploy-plan/src/plan.rs
  - tests/unit/guide-content.test.ts
gaps:
  - A mirrored Sandbox user is not re-checked against the Live user row; a Live suspension or `sessionsInvalidBefore` reaches the Sandbox plane only through the session revocation flag and token expiry (TS parity).
  - The Admin `POST /internal/admin/sandbox/sync` route records the plan/audit and row counts; the real cross-database copy runs through `pgctl sandbox sync`, not from that HTTP route.
  - Live-to-sandbox sync is limited to the 12 allow-listed reference tables; merchant-created sandbox state and operator-customised non-reference data are not copied.
  - Fake Rails challenge counters (`attempt_count`, `resend_count`) remain implicit in the transaction row rather than a dedicated challenge table.
  - Sandbox role preview (signing in as another sandbox role from Admin) is not implemented.
  - A live two-database deployment has been recorded on a single host; a multi-host sandbox run is not.
---

# Parallel Sandbox Execution Plane

## 1. Purpose and scope

The Sandbox is a physically separate world, not a per-row flag:

- **Live:** the `core-rs` process with `EXECUTION_PLANE=LIVE` against `payment_gateway_prod`.
- **Sandbox:** a second `core-rs` process on `:4005` with `EXECUTION_PLANE=SANDBOX` against `payment_gateway_sandbox`, with every outbound rail routed to `fake-rails-rs`.

The separation is enforced in four layers: a separate database, a separate process, a database trigger fence, and edge route namespaces. A missing `WHERE env = 'LIVE'` can therefore never leak sandbox wallets, attempts or journal lines into Live reports, cash-outs or reconciliation.

This part owns the plane model, the fence, the sandbox control API, the edge routing, the Sandbox Studio UI, the Fake Rails v2 stateful accounts and the Evolution reference sync. Fake Rails protocol/chaos behaviour remains in `parts/06-fake-rails/**`; deploy topology remains in `parts/07-deploy/**`.

## 2. Non-negotiable rules

1. **Live and Sandbox never share operational tables.** `payment_gateway_prod` contains only LIVE rows; `payment_gateway_sandbox` contains only SANDBOX rows.
2. **The environment is the process plane, never a merchant status.** The process resolves `EXECUTION_PLANE` at boot; an invalid value aborts. There is no `resolveEnvironment(merchantStatus)` fallback.
3. **No implicit pending-merchant fallback.** A `PENDING`/`SUSPENDED`/`DRAFT` merchant, application or wallet is refused on both planes with `MERCHANT_NOT_ACTIVE`/`APPLICATION_NOT_ACTIVE`/`WALLET_NOT_ACTIVE`. A pending Live merchant trains on the Sandbox plane through an ACTIVE sandbox envelope.
4. **A sandbox link is `sbx_*`; a Live link is `pl_*`.** `checkout-edge` selects the pool from the prefix and never falls back to Live for a sandbox link.
5. **API tokens are plane-bound.** `pg_live_*` is refused on SANDBOX, `pg_test_*` on LIVE; core also checks the token row's `env` column.
6. **The checkout inspector only exists on `sbx_` links.** The front end requires `env === "SANDBOX"`/`sbx_`, `checkout-edge` refuses any other key with `SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`, and core mounts the sandbox routes only on the SANDBOX plane.
7. **The vault is shared, the control planes are not.** Live and Sandbox each have their own `storage_objects` table, so the destructive orphan-blob sweep is disabled when the planes share a vault (`OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED=false`), and the Sandbox plane skips it unconditionally.

## 3. Schema and fence

Migrations `20261113120000_v38_sandbox_execution_plane` (schema 38) and `20261114090000_v39_sandbox_studio` (schema 39) add:

- `payment_links.env` and `access_tokens.env` (`GatewayEnvironmentType`, default `LIVE`); `payment_attempts.env` already existed.
- `system_execution_plane` singleton (`id = 1`, `plane`, `allow_fake_rails`, `live_sync_revision`, `last_synced_from_live`, `updated_at`).
- `sandbox_sync_audits` (`sync_type`, merchant, actor, `blueprint_revision`, `summary_json`).
- `enforce_execution_plane_env_fence()` attached to `payment_links`, `payment_attempts` and `access_tokens`.
- `enforce_no_fake_rails_on_live_plane()` attached to `gateways` and `gateway_environments`.
- v39 Studio parity: nullable `wallets.name`, `payment_links.title` and `payment_links.description`.

A SANDBOX database always rejects LIVE rows. A LIVE database rejects SANDBOX rows in strict mode (`app.plane_fence_strict=true`), which the migration stores at database level. The test suite deliberately relaxes this in one throwaway database and re-enables it per transaction to prove both directions. `PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE=true` is the development-only escape hatch; `pgctl` sets it only outside production.

`security::plane_fence::assert_boot_fence` runs before any listener or worker: a process whose `EXECUTION_PLANE` differs from `system_execution_plane.plane` is refused in the production identity posture. The primary and every read replica are checked, so a sandbox process cannot read a Live standby.

## 4. Sandbox control API

`/internal/sandbox` is mounted on the Sandbox core only (67 routes: 37 GET + 30 writes), accepts `merchant-back` or `admin-back` mTLS identities, requires a session and applies `assert_control_access` (a merchant principal needs a merchant read grant for a read and `merchant:write` for any state change).

| Family | Behaviour |
| :--- | :--- |
| Merchant overview/wallet/payment (19 routes) | Creates the merchant sandbox envelope on first use (a no-op primary-key upsert, so the Studio's parallel first calls do not race); returns wallet/application/link/attempt/token counts and live balances; wallet top-up/credit/debit/set-exact posts a balanced `ADJUSTMENT` (`DR TREASURY / CR wallet` or reverse) and audits `WALLET_TOPUP`; wallet detail and paginated shard ledger; payment detail, real sandbox refund, dispute simulation/resolution; 1-100 seeded historical payments; merchant reset that deletes only that merchant's sandbox state while keeping the append-only journal. |
| Staff overview/merchants/audits (6 routes) | Sandbox overview, merchant portfolio/detail, scoped/global reset, sync audit history. |
| Fake Rails accounts/clearing (12 routes) | Merchant-scoped test accounts, shared presets cloned into merchant-owned copies, clearing pools/statement/settle, and the staff control center (chaos scenarios, transactions, webhook replay/fire, tester statements). |
| Studio resources | The sandbox resource lists (`wallets`, `applications`, `links`, `payments`, `tokens`) use the normal merchant router against the Sandbox database; the Studio's `/mirror/*` routes are Live-parity forwards to the same internal namespaces. |

On the Sandbox plane a Live-minted session is mirrored into the sandbox database on first use (`core-rs/src/auth/sandbox_mirror.rs`, port of `ensureSandboxMirrorUser`). It runs only on the Sandbox core and only after the signature, audience, expiry and revocation checks, so every written value comes from the signed claims:

- **First use:** creates the user row (`sandbox+<id>@sandbox.local`, `ACTIVE`, `is_maker = true`, `is_checker` for `SECURITY_ADMIN`/`FINANCE`/`MLRO`/`COMPLIANCE`, `mfa_required = false`; the `mfa` claim still drives the MFA guard) and, for a merchant session, an `ACTIVE`/`VERIFIED` `SANDBOX` merchant envelope. Both inserts are `ON CONFLICT DO NOTHING`, so the concurrent first calls of a page resolve the same row.
- **Refresh:** only from a token issued after the row's `updated_at`, only while the row is `ACTIVE`, and only when the role, merchant, authorities or app scopes differ. A stale token cannot downgrade a newer mirror, and a locally suspended mirror stays suspended.
- **Not mirrored:** claims with an unknown role, a malformed subject or merchant id, or no authorities. These keep the `SESSION_USER_MISSING` answer.

The Live core never writes a user row from a token.

## 5. Edge routing

- **`merchant-edge`:** `/api/v1/merchant/sandbox/*` -> `SANDBOX_CORE_BACK_URL(S)` through the sandbox proxy in `src/handlers.rs`. `/overview`, `/seed-demo`, `/seed-history`, `/reset`, `/wallets/:id/*`, `/payments/:id/*`, `/disputes/:id/resolve`, `/reconciliation/*`, `/fake-rails/*` and `/webhooks/test-ping` map to the sandbox control routes; the resource lists map to the sandbox core's `/internal/merchant/*`; `/mirror/*` raw-forwards to `/internal/merchant/*` for the Live-parity pages. The external API accepts `pg_live_*` and `pg_test_*` and selects the pool from the prefix.
- **`admin-edge`:** `/api/v1/admin/sandbox/*` -> sandbox core only (overview, merchant overview/reset, wallet balance, Fake Rails accounts/clearing/scenarios/transactions/webhooks/statements, sync audit, Evolution sandbox sync). `/mirror/*` raw-forwards to `/internal/admin/*` except the reconciliation summary/export, which maps to the core `/reconciliation/summary[/export]` routes.
- **`checkout-edge`:** `sbx_*` links and `SANDBOX` inbound environments -> sandbox core; `pl_*` and LIVE inbound -> Live core. The inspector routes (`sandbox-accounts`, `sandbox-inspector`, `sandbox-simulate`) refuse a non-`sbx_` key.
- **Portal 401 handling:** `admin-front` and `merchant-front` no longer treat a `401` from a `/v1/{admin,merchant}/sandbox/*` call as a lost session. The interceptor first asks the Live `auth/me` once (one shared check for concurrent failures). It signs the user out only on an explicit Live `401`; otherwise it shows a single "The Sandbox could not verify your session" warning (EN/AR catalogued).
- Each edge keeps one pool per plane; a Sandbox failure never fails over to Live (and the reverse). An unconfigured sandbox node answers `503 SANDBOX_NODE_UNAVAILABLE`. Sandbox calls add `x-execution-plane: SANDBOX` and `x-sandbox-proxy: <edge>`.

## 6. Sandbox Studio UI

- **`merchant-front`:** a separate "Sandbox Studio (Testing & Training)" sidebar section with `/sandbox/overview`, `/wallets`, `/wallets/:id`, `/applications`, `/links`, `/payments`, `/payments/:id`, `/accounts`, `/tokens`, each wrapped in the amber `SandboxBanner`. The environment badge follows the route (`SANDBOX` inside the Studio and its mirror, `LIVE` elsewhere). Wallet detail has balance controls, a simulated cash-out and the sandbox ledger; payment detail has refund, dispute simulation/resolution, inspector secrets and journal lines. A "Sandbox Live Mirror" reuses Live pages under `/sandbox/mirror/*`; the API interceptor rewrites Live paths and the router aliases Live navigation into the mirror.
- **`admin-front`:** `/sandbox/overview`, `/sandbox/merchants`, `/sandbox/merchants/:id` and `/sandbox/fake-rails` (accounts/clearing/chaos/transactions tabs), built with the shared ApiTable/filters/export/drawer system, plus a "Sandbox Live Mirror" for the Live pages. The Evolution `Sandbox Sync` panel shows the allow-list, dry-run plan, row counts and audit history.
- **`checkout-front`:** `SandboxCheckoutInspector` renders only when the summary is `env: "SANDBOX"` or the key starts with `sbx_`. It lists Fake Rails test accounts, auto-fills the rail form, reveals the OTP/hold/QR/deep-link/redirect data, offers the push/QR/webhook simulator, creates merchant test accounts, shows account movements and can freeze or drain a merchant-owned test account without leaving checkout.
- The Admin Guide context map's `Sandbox` screen covers the Studio and mirror routes.

## 7. Stateful Fake Rails v2

`fake-rails-rs` adds SQLite tables `fake_accounts`, `fake_account_holds`, `fake_account_movements`, `fake_merchant_clearing_pools` and `fake_clearing_entries`. Five default personas are seeded per rail (high balance, standard, low balance 5 LYD, daily-limit-exhausted, frozen), plus ad-hoc auto-enrolment with a 2,500 LYD default.

- INITIATE reserves atomically (`BEGIN IMMEDIATE`), checking status, available balance and daily limit.
- SUBMIT/APPROVE captures and credits the per-rail clearing pool; CANCEL/DECLINE/expiry releases.
- REFUND credits the customer and refuses a cumulative refund above the captured amount (`REFUND_EXCEEDS_CAPTURED_AMOUNT`).
- `fake_transactions.account_id`/`held_amount_lyd` link the rail transaction to the account.
- A daily business-date reset, hold expiry and statement inclusion are implemented; the clearing statement is CSV and the control plane (`/control/*`) is shared with the Sandbox core (`x-fake-rails-control-token` when configured), while the tester portal keeps its own JWT.

## 8. Evolution reference sync

Two surfaces exist and do different work:

- **Admin HTTP** `GET/POST /internal/admin/sandbox/sync`: the GET lists the allow-list/forbidden list and paginated `sandbox_sync_audits`; the POST validates the request with `plan_sandbox_sync`, rejects protected/PII/ledger tables with `SANDBOX_SYNC_FORBIDDEN_TABLE`, counts the selected tables and writes a `REFERENCE_SYNC` audit row. It does **not** copy rows.
- **`pgctl sandbox sync`**: the real cross-database command. It validates the source as LIVE and the target as SANDBOX, introspects both schemas, streams allow-listed rows with `COPY ... TO STDOUT` into a staging schema and merges with `INSERT ... ON CONFLICT (pk) DO UPDATE` (never `TRUNCATE ... CASCADE`), then writes `sandbox_sync_audits` and bumps `system_execution_plane.live_sync_revision` in one transaction. The allow-list is 12 reference tables (`currencies`, `config_definitions`, `worker_controls`, `feature_flags`, `retry_policies`, `sla_policies`, `case_types`, `aml_policies`, `jurisdictions`, `business_calendar`, `regulator_profiles`, `gateways`); PII, users, merchants, wallets, ledger, tokens, credential and audit tables are refused.

## 9. Deploy configuration

`pg-deploy-config::Sandbox` adds `enabled`, `db_name` (`payment_gateway_sandbox`, must differ from the Live database), `host` (defaults to the first core host) and `remote_dir` (`/var/www/pg-core-sandbox`, must differ from the Live release tree). The edge plans carry `sandbox_core_back_urls`.

The planner emits a second core service `pg-core-sandbox` (`:4005`, own release tree, sandbox `DATABASE_URL`/session leader URL, Fake Rails enabled, backups disabled) with its own firewall rule and certificate SAN; the metrics plan uses port `9601`. `pgctl provision` creates the database and the `pgw_sandbox` (transaction) and `pgw_sandbox_session` (session) PgBouncer aliases. Migrations and seeds run against the direct sandbox owner URL with `app.execution_plane=SANDBOX` (PgBouncer rejects custom startup options); the Fake Rails seeder stamps an existing database as SANDBOX only when `current_database()` equals `SANDBOX_DB_NAME`. The sandbox database and Fake Rails SQLite are deliberately not backup targets.

The Sandbox database is a second object-storage control plane while the vault is shared with Live. The deploy emits `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED=false` in both core environments, and the Sandbox plane skips the blob sweep; per-row GC, scrub, lock reconcile and trash retention remain enabled.

## 10. Verification

- Core: `auth/sandbox_mirror.rs` tests (claim validation, refresh rule, DB-backed first-use/concurrent/refresh/suspended/merchant-envelope cases, Live plane still `SESSION_USER_MISSING`), `sandboxPlane.test.ts` ports (plane resolution, token prefixes, boot fence, strict DB fence both directions, Fake Rails gateway fence), `phase1-mtls-and-schema`, `inventory_parity`, and the sandbox route tests in `bins/core-rs/src/routes/sandbox/**`.
- Fake Rails: `tests/http.rs` covers personas, reserve/capture/release/refund/over-reserve, auto-enrolment, merchant reset, clearing statement/pools, the control plane and the v2 inspector.
- Edges: `admin-edge/src/http_tests.rs` (LAN guard, sandbox proxy, reconciliation summary exception), `merchant-edge/tests/security_and_sandbox.rs`, `checkout-edge/tests/sandbox_checkout_forward.rs` and the route matrix.
- Deploy: `pg-deploy-plan` tests cover the second core, aliases, edge sandbox URLs, firewall/SAN and metrics ports; `pgctl sandbox_sync.rs` covers the staging merge/audit.
- Root unit: Guide context map, route-authority coverage and i18n catalogues include the sandbox screens/keys.

## 11. Gaps

See the frontmatter. The deployment now provisions/migrates/seeds the second core and database, the synthetic clearing statement is ingested through the reconciliation statement ingestor, and `pgctl sandbox sync` performs a real merge. Remaining: Live user-row re-checks for mirrored users, the HTTP sync route being audit/bookkeeping only, a dedicated Fake Rails challenge table, sandbox role preview, and multi-host evidence.

## Sandbox safeguard checklists (2026-11-23)

Sandbox merchant reset, demo/history seeding, Fake Rails account reset, scenario update, transaction action and global reset accept a checklist. Core allow-lists the keys per action and records them in `sandbox_sync_audits.summary_json`; the checklist is never forwarded to Fake Rails. Merchant reset requires `confirm: "RESET"` (the admin proxy forwards `confirm` and `checklist`). Sandbox audit rows use `actorId = principal.userId ?? null` and never the literal `"SYSTEM"` in the UUID column. The admin seed checklist is sent for demo/history seed; the detail and list pages both open the checklist modal.

## Change history

- 2026-12-08: the fresh single-host test deployment runs with `SANDBOX_ENABLED=true` (`pg-core-sandbox` on `:4005`, `payment_gateway_sandbox`, schema 48/73 migrations). The admin, merchant and checkout edges carry `SANDBOX_CORE_BACK_URLS`; the portals read `sandboxEnabled` from `runtime-config.js` and hide/refuse the Sandbox only when a deployment truly has none. The seeded demo workspace has one merchant, a 3,000.00 LYD wallet, one application, three `sbx_` links and 20 payments; the UAT run `run-test-server-20261208` probes all 15 services (Live and Sandbox cores, both daemons, all four APIs/portals, PostgreSQL, Redis and mail). The physical backup and latest restore drill (65,177 journal lines, 0.0000 drift, 614 restored objects) include the shared cluster; the Sandbox database remains a non-target logical dataset.
- 2026-11-13: v38 parallel plane, fence, sandbox control API and edge routing.
- 2026-11-16: sandbox control authorities and mirror refresh in the then-current implementation.
- 2026-11-23: safeguard checklists and reset confirmation.
- 2026-12-03: ported the Live→Sandbox session mirror (P8-T05) and made portal sandbox 401s verify the Live session before signing out.
- 2026-12-02: rewritten for the Rust `core-rs`/`sandbox` routes, `pgctl sandbox sync`, the Evolution sync route and the current gaps.
