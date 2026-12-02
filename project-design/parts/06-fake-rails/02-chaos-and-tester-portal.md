---
id: fake-rails.chaos
title: Fake Rails Chaos Engine and Tester Portal
status: partial
confidence: high
last_verified: 2026-12-02
verified_against: system-finalization-f1-f5
code:
  - backend-rs/bins/fake-rails-rs/src/**
  - fake-rails-front/src/**
  - packages/ui/src/**
design_sources:
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#5-probabilistic-chaos-failure-injection-engine
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#6-single-user-tester-portal-dashboard-architecture-fake-rails-front
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#5-3-embedded-sqlite-schema
tests:
  - backend-rs/bins/fake-rails-rs/tests/http.rs
  - backend-rs/bins/fake-rails-rs/src/chaos.rs
  - backend-rs/bins/fake-rails-rs/src/statements.rs
  - backend-rs/bins/fake-rails-rs/src/automation.rs
  - tests/e2e/exhaustive/exhaustive-fake-rails-surface.spec.ts
  - tests/e2e/exhaustive/full-platform-lifecycle-journeys.spec.ts
gaps:
  - The portal UI edits failure chance, latency, one primary failure mode and the webhook switches; per-phase weights and the full mode matrix are only reachable through the raw API.
  - The webhook dispatcher does not consult a transaction's pinned `WEBHOOK` failure fate; webhook anomalies are controlled separately.
  - The SSE hub has no replay/resume and no multi-instance fan-out; a reconnect loses events.
  - Statement generation is download-only; no server-side push into core reconciliation.
  - The exhaustive fake-rails Playwright suite mocks every portal API and only checks login geometry.
---

# Fake Rails Chaos Engine and Tester Portal

## 1. Purpose and scope

This part covers the deterministic and probabilistic failure engine, the SQLite state it owns, outbound webhook anomalies, settlement-statement generation, the tester portal API and the `fake-rails-front` SPA.

It does not cover the backend process model (`fake-rails.backend`), the route matrix (`fake-rails.protocol`) or the core seeding/deploy wiring (`fake-rails.integration`).

## 2. Design intent (extracted and synthesized from ./design)

The design requires a tester to answer four questions at any moment:

1. What did the gateway receive and return?
2. Is this rail healthy, flaky, delayed or completely down?
3. If it fails, how and in which phase does it fail?
4. Can the tester force a specific outcome, replay a webhook, forge a signature or generate an anomalous statement?

The intended failure controls are:

- a per-rail `overallFailureChancePercent` from 0 to 100;
- weighted phase choice across `INITIATE`, `SUBMIT`, `VERIFY`, `WEBHOOK`, `REFUND`;
- weighted failure modes (insufficient funds, customer ceiling, wrong OTP, HTTP 500, timeout/hang, socket reset, malformed 200 body, HTTP 429, amount mismatch, conflicting webhook vs inquiry);
- a latency range;
- async auto-approval after N seconds;
- webhook delay, duplicate count, out-of-order PENDING-after-PAID and corrupt-signature chance.

The intended portal has a live SSE feed, an OTP/action banner, a pending-action queue, a transaction/wire inspector, a chaos matrix, a statement generator and hosted redirect/widget pages.

## 3. As-built architecture

### 3.1 Scenario model

`chaos.rs` defines `Scenario`:

```rust
struct Scenario {
    rail_code: String,
    gateway_code: String,
    enabled: bool,
    overall_failure_chance_percent: f64,
    phase_breakdown: PhaseBreakdown, // initiate/submit/verify/webhook/refund weights
    failure_mode_weights: BTreeMap<FailureMode, f64>,
    latency_ms: LatencyRange,
    auto_approve_async_after_sec: Option<f64>,
    webhook_behavior: WebhookBehavior {
        delay_seconds, duplicate_count,
        out_of_order_pending_after_paid,
        corrupt_signature_chance_percent,
    },
}
```

The healthy baseline is `enabled=true`, 0 % failure, 40–250 ms latency, one webhook copy, no corruption. `default_scenario()` gives one configuration per descriptor; `ensure_default_scenarios` inserts them on first access. `FailureMode` has the ten design values; `FailPhase` has five (`INITIATE`, `SUBMIT`, `VERIFY`, `WEBHOOK`, `REFUND`).

### 3.2 Deterministic PRNG

`chaos.rs` implements mulberry32 with FNV-1a string hashing, `int`, `pick`, `chance(percent)` and `weighted(record)`; `tests/golden_prng.rs` pins the TypeScript draw stream. A scenario seed is `${rail_code}:${reference}` for transaction fate and `${transaction_id}:${phase}` for latency, so repeated runs with the same reference are reproducible.

### 3.3 Evaluation priority

`evaluate` applies this order:

1. **Magic input** in the current phase wins over everything.
2. **Disabled rail** → `HTTP_500_GATEWAY_FAULT` with `source=OUTAGE`; the fault layer maps it to HTTP 503.
3. **Pinned transaction fate** — `assigned_failure_mode` and `assigned_fail_phase` equal to the current phase.
4. **No failure.**

`assign_fate()` runs once when a new transaction row is created. It rolls `overall_failure_chance_percent`; on failure it samples a phase from `phase_breakdown` and a mode from `failure_mode_weights`, then persists both on `fake_transactions`.

### 3.4 Magic inputs

`detect_magic_trigger` flattens body values and raw text:

| Trigger | Failure mode | Phase |
| :--- | :--- | :--- |
| OTP `000000` or `0000` | `WRONG_OTP_RETRYABLE` | `SUBMIT` |
| OTP `999999` | `TERMINAL_DECLINE_INSUFFICIENT_FUNDS` | `SUBMIT` |
| OTP `500500` | `HTTP_500_GATEWAY_FAULT` | `SUBMIT` |
| OTP `408408` | `TIMEOUT_HANG_ABOVE_STEP_TTL` | `SUBMIT` |
| Phone ending `9901` | `TERMINAL_DECLINE_INSUFFICIENT_FUNDS` | `SUBMIT` |
| Phone ending `9902` | `LIMIT_EXCEEDED_CUSTOMER_CEILING` | `SUBMIT` |
| Phone ending `9905` | `HTTP_500_GATEWAY_FAULT` | `SUBMIT` |
| Phone ending `9906` | `TIMEOUT_HANG_ABOVE_STEP_TTL` | `SUBMIT` |
| Phone ending `9907` | `MALFORMED_OR_UNMAPPED_200_BODY` | `SUBMIT` |

OTP detection is exact per flattened value and also regex-scans the joined text; phone detection strips non-digits and checks the suffix.

### 3.5 Fault application

`rails.rs` splits faults into transport and business faults.

Transport faults (`apply_fault`):

- `TIMEOUT_HANG_ABOVE_STEP_TTL`: sleep `FAKE_RAILS_TIMEOUT_HANG_MS` (20 s default), then 504;
- `SOCKET_RESET_MID_STREAM`: terminate the accepted TCP connection (ntex `IoRef::terminate`, a transport abort/RST); no HTTP response; the in-process route tests see the 499 marker;
- `HTTP_500_GATEWAY_FAULT`: 503 for outage, 500 otherwise;
- `RATE_LIMIT_HTTP_429`: 429;
- `MALFORMED_OR_UNMAPPED_200_BODY`: 200 with `{ unexpected_schema: true, data: null, code: "??" }`.

Business faults (`finalize_fault`):

- `TERMINAL_DECLINE_INSUFFICIENT_FUNDS`: row `FAILED`, failure body;
- `LIMIT_EXCEEDED_CUSTOMER_CEILING`: row `FAILED`, limit body;
- `WRONG_OTP_RETRYABLE`: row `AWAITING_ACTION`, retryable response;
- `AMOUNT_ROUNDING_MISMATCH`: row `PAID`, settled amount +0.0500;
- `CONFLICTING_WEBHOOK_VS_INQUIRY`: row `PAID`, inquiry override `FAILED`, success webhook fired.

Latency is drawn from the scenario range and awaited before the handler.

### 3.6 Scenario persistence and API

`Scenario` rows live in `fake_rail_scenarios` keyed by canonical rail code. Portal endpoints in `portal.rs`:

| Method | Path | Behaviour |
| :--- | :--- | :--- |
| GET | `/portal-api/scenarios` | Descriptors + all scenarios |
| GET | `/portal-api/scenarios/:rail` | One scenario |
| PUT | `/portal-api/scenarios/:rail` | Merge a partial patch and persist |
| POST | `/portal-api/scenarios/preset/:rail/:preset` | Apply one preset |
| POST | `/portal-api/scenarios/global/:preset` | Apply to all rails |
| POST | `/portal-api/scenarios/reset` | Restore defaults |
| GET | `/portal-api/scenarios/:rail/audit` | Portal audit rows |

Presets are `healthy`, `flaky` (25 %), `timeout_on_confirm` (100 % submit timeout) and `outage` (`enabled=false`).

### 3.7 Outbound webhook anomalies

`webhook.rs` persists every delivery in `fake_webhook_deliveries` before scheduling it. It supports:

- `delaySeconds` before the first attempt;
- `duplicateCount` 1–5;
- `outOfOrderPendingAfterPaid`: after a paid event, queue a `transaction.pending` copy two seconds later;
- `corruptSignatureChancePercent`: sign with a tampered secret.

Signature profiles: `dpay` (timestamp.raw body, hex lower), `mypay` (raw body, hex lower), `ly_pay`/`cbl_lypay` (sorted key/value, hex upper), `plutu` (sorted values, hex upper), `moamalat` (sorted key/value, hex-decoded secret, `SecureHash`), `mpgs` (raw body, `X-Notification-Secret`) and a generic sorted-key/value HMAC-SHA256 fallback. `evo_pay` maps to the generic profile (its blueprint declares RSA, but the emulator's explicit profile set is HMAC).

Delivery semantics:

- timeout `FAKE_RAILS_WEBHOOK_TIMEOUT_MS`;
- `ok` → `SENT`; failures retry with 1 s/2 s/4 s backoff up to three attempts, then `FAILED`;
- queued deliveries resume on process start;
- `replay(deliveryId, tamper)` resets state and optionally forges signature-like headers;
- the dispatcher emits `webhook.queued`, `webhook.sent` and `webhook.failed` to SSE;
- hosts are allowlisted at create and send time and redirects are not followed (`allowed_webhook_hosts` = `CORE_INBOUND_BASE_URL` host + `FAKE_RAILS_WEBHOOK_ALLOWED_HOSTS`).

### 3.8 Statement generation

`statements.rs` + `POST /portal-api/statements/generate` implement the tester generator.

Inputs: `gatewayCode`, optional `from`/`to`, `format` (`csv`, `json`, `xlsx`) and anomalies:

- `feeVariancePercent` 0–100 with `feeVarianceAmount` added to matching rows;
- `omitOne`: drop the last line;
- `addUnrecorded`: append `UNRECORDED-<timestamp>`.

The generator filters paid/succeeded/refunded rows, writes a `fake_statements` row, broadcasts `statement.generated` and returns CSV, JSON or a dependency-free XLSX (ZIP/OOXML, numeric amount/fee cells). It does not push the file to core.

### 3.9 Tester portal API and hosted flow

| Router | Endpoints | Notes |
| :--- | :--- | :--- |
| `transactions` | list, stream, ticket, summary, detail, action, events | Actions `APPROVE`, `REJECT`, `APPROVE_MISMATCH`, `APPROVE_LATE`, `FORCE_OUTCOME`, `CANCEL`; audit rows; pending actions in summary. |
| `scenarios` | list/get/put/presets/reset/audit | Full config persisted. |
| `webhooks` | list, fire, replay, send-now, dispute | Fire accepts delay/duplicates/out-of-order/corruption. |
| `statements` | list, generate | CSV/JSON/XLSX. |
| `accounts` | list/create/get/patch/movements/holds/restore/reset | v2 test customers. |
| `checkout-helper` | read, simulate-action | Push/QR approve/decline/variance/duplicate/tampered. |
| `clearing` | pools, generate-statement, mark-included, settle | Tester clearing lifecycle. |
| `seederSync` | handshake, bulk seed | Shared seeder token or signature. |
| `hosted` | session read/action | Public hosted flow. |

Hosted actions are `APPROVE`, `APPROVE_TAMPERED`, `DROP_WEBHOOK`, `ABANDON`, `DECLINE`, `CANCEL`:

- `APPROVE` sets `PAID` and fires a webhook;
- `APPROVE_TAMPERED` sets `PAID`, fires a webhook and appends `status=failed&amount=0.01` to the redirect;
- `DROP_WEBHOOK` leaves the row awaiting action and fires nothing;
- `ABANDON` fires a paid webhook after 30 s while leaving the row awaiting action;
- `DECLINE` sets `FAILED`, fires a failure webhook and redirects to `cancel_url`;
- `CANCEL` sets `CANCELLED` and redirects to `cancel_url`.

The hosted router is public by design because the payer is not a tester; the session read returns a 15-minute transaction-bound action token and never the OTP/webhook URL.

### 3.10 SSE

`GET /portal-api/transactions/stream` is authenticated by a single-use 30 s ticket (`POST /transactions/stream-ticket`), never by the session token in the query. It emits `ready`, then `rail.request`, `webhook.queued`, `webhook.sent`, `webhook.failed`, `transaction.action`, `scenario.updated`, `scenario.reset`, `statement.generated`, `hosted.action`, `seeder.bulk`, `webhook.replayed` with 15 s ping comments. There is no per-client cursor and no multi-instance fan-out; `sseClients` is omitted from the summary (matching the TypeScript JSON drop).

### 3.11 Tester SPA

`fake-rails-front/src/router/index.ts` defines seven routes:

| Route | Page | Purpose |
| :--- | :--- | :--- |
| `/login` | `pages/login/index` | Single tester login |
| `/dashboard` | `pages/dashboard/index` | KPIs, live feed, pending actions |
| `/transactions` | `pages/transactions/index` | Filter, inspect, compose webhooks |
| `/chaos-matrix` | `pages/chaos-matrix/index` | Per-rail cards and global presets |
| `/statements` | `pages/statements/index` | Generate CSV/XLSX/JSON with anomalies |
| `/hosted/redirect/:sessionId` | `pages/hosted/redirect/[sessionId]` | Interactive hosted checkout |
| `/hosted/widget-frame` | `pages/hosted/widget-frame` | Moamalat/MPGS iframe content |

The guard redirects unauthenticated non-hosted routes to `/login`. Tokens remain in localStorage (`fake-rails-token`), a documented GAP-019 residual. The portal uses the shared `@pg/ui` design system (`PgProvider`, `PgApp`, `PgPage`, `PgCard`, `PgTable`, `PgButton`, `PgTextField`, `PgAutocomplete`, `PgCheckbox`, `PgAlert`, `PgStatusBadge`, `PgDialog`, `PgDrawer`) with System/Light/Dark themes; the i18n catalogue is a minimal English placeholder (`ar` is empty). `LiveTransactionFeed` opens the SSE stream with a fresh single-use ticket per reconnect. `WireInspectorDrawer` shows transaction fields, step events and webhook deliveries. `WebhookComposerModal` fires or disputes a webhook. `RailChaosCard` edits failure chance, latency, one primary failure mode, duplicates/out-of-order and corrupt signature; the phase/mode weight objects are preserved but not exposed as a matrix.

## 4. Contracts and invariants

1. **Scenario state is durable.** Every update survives a restart in SQLite.
2. **Failure fate is pinned per transaction.** A transaction assigned `SUBMIT` timeout will not fail at `INITIATE`.
3. **Magic inputs are phase-scoped.** A trigger is ignored when its phase differs from the route phase.
4. **Disabled means outage.** `enabled=false` always yields the 503 outage path.
5. **Webhook delivery is at-least-once with bounded retries.** Duplicates/tampering are deliberate test features.
6. **Hosted approval is a tester action, not a trusted payment signal.** Core must verify any resulting webhook/inquiry.
7. **Statement anomalies are deterministic for a given window.** `feeVariancePercent` uses the gateway/window seed.
8. **The portal never claims to be a real switch.** It is a test surface and must remain isolated.

## 5. Data / API / config / deployment surface

- Scenario fields/failure modes: `chaos.rs`.
- Magic triggers/fate/latency: `chaos.rs`.
- Persistent config: `fake_rail_scenarios` + portal routes.
- Webhook queue/profiles: `webhook.rs`.
- Statement generator: `statements.rs`, `portal.rs`.
- Portal routes: `portal.rs`; SPA routes/components: `fake-rails-front/src/**`.

## 6. Operational usage

```bash
# Global healthy reset
curl -X POST http://127.0.0.1:4104/portal-api/scenarios/global/healthy \
  -H "authorization: Bearer $TOKEN"

# Make Edfali time out on confirm
curl -X POST http://127.0.0.1:4104/portal-api/scenarios/preset/edfali/timeout_on_confirm \
  -H "authorization: Bearer $TOKEN"

# Fire three copies of a paid webhook
curl -X POST http://127.0.0.1:4104/portal-api/webhooks/$TX_ID/fire \
  -H "authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' \
  -d '{"event":"payment.paid","duplicateCount":3}'
```

- Use the transaction detail endpoint before replaying a webhook so the target URL/signature profile are known.
- Reset all scenarios after a chaos test; the default row persists otherwise.
- The hosted page is intentionally public; never expose the portal port outside the test network.

## 7. Status and deviations

### Implemented

- Ten failure modes, probability assignment, pinned fate, magic triggers and latency.
- SQLite-backed scenarios and four presets.
- Webhook delay, duplicates, out-of-order PENDING, corrupt signatures, replay/tamper/send-now/dispute and target allowlist.
- CSV/JSON/XLSX statements with fee variance, omission and unrecorded-line anomalies.
- Seven-route tester SPA with SSE feed, pending actions, wire inspector, accounts/checkout helper and hosted pages.
- Portal audit rows for transaction actions.
- Timer-driven async auto-approval and expired-hold sweep.

### Partial

- The UI exposes one primary failure mode; full phase/mode weights require the raw API.
- The webhook dispatcher does not consult the pinned `WEBHOOK` fate; webhook anomalies are separate.
- SSE has no replay/resume or multi-instance fan-out.
- Statement generation is download-only and not linked to core reconciliation.
- The tester token remains in localStorage.

### Missing / deferred

- Per-phase UI weight controls.
- Server-side statement push to core.
- A protocol-level per-gateway chaos matrix (the portal edits generic scenario config).
- SSE connection count/metrics.

### Known risks

- A tester can approve a transaction with no real payment; intentional for spoof testing, but never reachable from an untrusted network.
- `ABANDON` leaves the row in `AWAITING_ACTION` while a paid webhook is sent after 30 s, producing a deliberate conflict.
- Statement anomalies can look like real reconciliation breaks; keep the emulator isolated and reset scenarios/statements after tests.

## 8. Verification and tests

- `tests/http.rs` chaos/scenario tests: twenty-rail catalogue and presets, persisted scenario driving the next confirm, magic values/faults, transaction lifecycle actions, webhook duplicate/tamper/dispute, statement CSV/JSON/XLSX, hosted token flow and accounts/clearing/checkout-helper.
- `src/chaos.rs` unit tests (8): descriptor count/aliases, magic triggers, reproducible fate, zero-percent health, magic-over-pinned priority, outage, PRNG determinism.
- `src/statements.rs` (6): anomaly injection, empty windows, CSV/JSON/XLSX shapes.
- `src/automation.rs`: auto-approval timing and expired-hold sweep.
- `tests/e2e/exhaustive/exhaustive-fake-rails-surface.spec.ts`: 12 generated `/login` geometry checks with every API mocked; it does not exercise the dashboard, chaos matrix, transactions, statements or hosted pages.
- `tests/e2e/exhaustive/full-platform-lifecycle-journeys.spec.ts` (live only): portal/backend health and the Fake Rails scenario guard (200 when authenticated, 401 otherwise).

No test opens an SSE stream and asserts event delivery end to end.

## 9. Source references

### Design sections

- `design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md` sections 5, 5.1, 5.2, 5.3, 6 and 6.1.

### Code paths

- `backend-rs/bins/fake-rails-rs/src/{chaos,automation,webhook,statements,portal,events}.rs`
- `backend-rs/bins/fake-rails-rs/src/{accounts,rails}.rs`
- `fake-rails-front/src/router/index.ts`
- `fake-rails-front/src/pages/**`
- `fake-rails-front/src/components/{LiveTransactionFeed,WireInspectorDrawer,WebhookComposerModal,RailChaosCard}.tsx`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-11-03: initial canonical part (TypeScript emulator).
- 2026-11-09: light/dark themes and the System/Light/Dark menu.
- 2026-11-13: v2 tester account/checkout-helper surfaces.
- 2026-12-02: rewritten for `fake-rails-rs` and the `@pg/ui` SPA; auto-approval is now implemented; recorded the remaining UI/webhook/SSE gaps and the real Rust test paths.
