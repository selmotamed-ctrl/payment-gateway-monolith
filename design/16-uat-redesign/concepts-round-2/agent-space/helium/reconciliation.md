# Step 0 Reconciliation — Live Rust Truth

**Date:** 2026-12-22 · **HEAD:** `135f1570` · **Deployed checkpoint:** `v0.1.0-e16019f1` (drift confirmed; `deploy/.pgctl-state/payment-gateway-local-test/checkpoints.json`). Only key names and non-secret ports were read from `deploy/deploy.local.env`.

## Counts (`backend-rs/` & `uat-studio/`)

| Metric | `1214/` | `helium/` | Live Truth | Citation |
| :--- | :---: | :---: | :--- | :--- |
| Categories | 47 | 61 | **16 domains / 60 caps** (no migration parity) | `system-index.json` |
| Crates / bins | — | 31 / 10 | **31 / 10** | `backend-rs/Cargo.toml:4-44` |
| `core-rs` routes | 672 | 672 | **672** (GET 352, POST 248, PUT 28, PATCH 30, DELETE 14) | `bins/core-rs/routes-policy.json` |
| Migrations | 83 | 84 | **83 dirs + `migration_lock.toml` = 84** | `backend-rs/db/migrations/` |
| Workers | 29/30 | 29 | **29 aliased** (`RetentionWorker` off) **+ `SandboxRefundRecoveryWorker`** | `worker_runtime.rs:125,281,1610,1635` |
| Case types | 66 | 17 | **67 API / 62 worker-emitted** (+5 `RECON_*`/`INBOUND`) | `operator_cases.rs`; `cases.rs` |
| Roles / subjects | 10/33 | 10/33 | **10 / 33** `ApprovalSubjectType` | `pg-domain-gov/src/subject.rs:22-33,119-162` |
| Authorities | — | 58/17/3+7 | **58 admin / 17 merchant / 3 v1 + 7 v2** | `pg-domain-auth/src/{admin_authorities.rs:78,authorities.rs:29-55}` |
| States / rails | 14/20 | 14/20 | **14 `PaymentStatus` / 20 families** | `status.rs:21-36`; `providers.json` |
| Parity files / checks | 6/63 | 6/63 | **6 `*_parity.rs` / 63 `kind:"PARITY"`** | `backend-rs/`; `uat-studio/catalog/` |
| Money scale | 18,4 | 18,4 | **`numeric(18,4)` / 3-dec `LYD` display** | `schema-snapshot.sql:2805`; `rounding.rs:28` |

## Limits & Data Lab Causes (Verified in Code)

- `XLSX_PARSER_UNAVAILABLE` (`admin_writes/finance.rs:68,1468`); manual `rewrap`/`av-scan` **implemented** (`admin_extras/writes.rs:1980,2002`).
- CBL schemas `PROVISIONAL` (`baseline_schemas.rs:451-520`), blocked by `REPORT_SCHEMA_NOT_CONFIRMED` (`gate.rs:166,244`).
- `SERVER_PDF` → `501 SERVER_PDF_NOT_CONFIGURED` (`admin_report_engine/writes.rs:2727`; `merchant/report_writes.rs:4920`).
- `run-suite` uses an offline mock (`admin_writes/catalog.rs:71,269`); `payment.authorized`/`captured` **DO** have direct producers in `pg-flow-engine/src/adapters/store.rs:1305` (contrary to `1214` `U-009` & `helium` audit).
- Sandbox dispute UI is `WON`-only (`merchant-front/src/pages/sandbox/payments/[id].tsx:81,198`); `velocity_rules` omits `name`/`code` (`schema-snapshot.sql:7684-7699`); no Admin AML Sandbox mirror (`routes/sandbox/`).
- `pg-uat-studio.service` omits repo/binaries, sets `ProtectHome=true`, lacks DB/Fake Rails env (`pgctl/src/service_uat.rs:58-126`); `dataControl.ts:142` omits `cli-seed-sandbox-providers`; `uat-studio/server/db.ts:31-34` hardcodes `localhost:5101-5104` vs `deploy/deploy.local.env` (`8080`, `8082/8085`, `8083/8086`, `8447`, `5299`, `8448`, `4000`, `4005`, `4090`, `4095`, `1025`, `1080`). Deltas require `summarize_wal=on` (`pg_native_engine_test.rs:470-499`).

## Prototype Cases

- **Case A:** OTP `408408`/`timeout_on_confirm` → `UNKNOWN` → `ATTEMPT_UNKNOWN` → late approval + `inquire` → `25.000 = 24.000 + 1.000 LYD` + idempotency (`chaos.rs:905,1232`; `confirm_writes.rs:91,1282-1365`; `poll.rs:8,46,667`; `template.rs:202,243`).
- **Case B:** AML isolation `403 AML_CONFIDENTIAL_ROLE_REQUIRED` & anti-tipping-off (`admin_aml.rs:356`; `admin_aml/tests.rs:674`; `support.rs:234`; `tipping_off.rs:156-181`).

## `NOT VERIFIED`

Sandbox lacks host loopback access: live ports, PG `summarize_wal`, DB row counts, Fake Rails `/ready` SPA response, and live `0/27` Data Lab failures on `:5299` are **`NOT VERIFIED`** in-session.
