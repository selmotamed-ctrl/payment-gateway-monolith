---
id: fake-rails.protocol
title: Fake Rails Protocol Matrix
status: partial
confidence: high
last_verified: 2026-12-02
verified_against: system-finalization-f1-f5
code:
  - backend-rs/bins/fake-rails-rs/src/rails.rs
  - backend-rs/bins/fake-rails-rs/src/chaos.rs
  - backend-rs/bins/fake-rails-rs/src/money.rs
  - backend-rs/bins/fake-rails-rs/src/webhook.rs
  - backend-rs/bins/core-rs/src/seed/**
design_sources:
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#4-comprehensive-multi-rail-protocol-emulation-all-20-gateways-9-modes
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#4-1-complete-endpoint-protocol-map-in-fake-rails-back
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#4-2-interactive-browser-flows-redirect-embedded-mode-simulation
tests:
  - backend-rs/bins/fake-rails-rs/tests/http.rs
  - backend-rs/bins/fake-rails-rs/src/rails.rs
  - backend-rs/bins/fake-rails-rs/src/chaos.rs
gaps:
  - Inbound authorization, signatures, idempotency conflicts and source-IP rules are not enforced by the rail routes.
  - Only `INITIATE`, `SUBMIT`, `VERIFY` and `REFUND` are substantially emulated; `CREDENTIAL_CHECK`, `PRE_INITIATE`, `VOID`, `CAPTURE` and `SETTLEMENT_FETCH` have no rail protocol implementation.
  - `MANUAL` is in the core vocabulary but no descriptor uses it; `HYBRID` is a label over the generic async routes rather than a distinct protocol.
  - Statement routes exist for 22 gateway codes but no core flow fetches them automatically; reconciliation remains an uploaded file.
  - No test drives every one of the twenty rail routes over HTTP with the exact URL a seeded core gateway uses.
---

# Fake Rails Protocol Matrix

## 1. Purpose and scope

This part defines what the emulator actually speaks: the twenty rail descriptors, their aliases, collection modes, wire routes, amount handling, OTP generation, phase coverage and the places where the emulated protocol diverges from the gateway blueprints seeded into core.

It does not repeat the backend process model (`fake-rails.backend`), the tester UI (`fake-rails.chaos`) or the seeding/deployment wiring (`fake-rails.integration`).

## 2. Design intent (extracted and synthesized from ./design)

The historical design requires protocol-accurate emulation of all twenty gateways and all nine collection modes, including:

- the exact endpoint paths used by the seeded flow steps;
- content types: JSON, form-urlencoded, multipart/form-data and XML/SOAP;
- amount scales (integer dirhams for Moamalat, three-decimal strings for LYPay/NeomPay, two-decimal strings for most others);
- authentication shapes (Bearer, API key, Basic, OAuth token endpoint, mutual TLS, request signatures);
- inbound signature verification using the same canonicalisation recipes as the gateway;
- idempotency and duplicate-reference behaviour;
- hosted redirect/embedded widget flows with success, decline, cancel, tampered return and dropped-webhook variants;
- settlement statement endpoints for every gateway.

The intent is not merely to return success. It is to make core exercise its real URL compiler, transform pipeline, crypto profiles, status rules and reconciliation paths.

## 3. As-built architecture

### 3.1 Descriptor catalogue

`chaos.rs` defines `RAIL_DESCRIPTORS` with 20 entries. `resolve_rail(code)` matches the rail code, gateway code and every alias case-insensitively; `canonical_rail_code` returns the rail code.

| Rail code | Gateway code | Name | Collection modes | Aliases | OTP length |
| :--- | :--- | :--- | :--- | :--- | ---: |
| `edfali` | `edfali` | Edfali | `OTP_PULL` | `edfali` | 4 |
| `sadad` | `sadad` | Sadad | `OTP_PULL` | `sadad` | 6 |
| `mobicash` | `mobicash` | MobiCash | `OTP_PULL`, `QR_DISPLAY` | `mobicash` | 6 |
| `moamalat` | `moamalat` | Moamalat NPG | `EMBEDDED`, `REDIRECT` | `moamalat`, `moamalat_card` | 6 |
| `ly_pay` | `cbl_lypay` | CBL LYPay | `QR_DISPLAY`, `PUSH_APPROVAL` | `ly_pay`, `lypay`, `cbl_lypay` | 6 |
| `onepay` | `onepay` | OnePay | `QR_DISPLAY`, `PAY_CODE`, `OTP_PULL` | `onepay` | 6 |
| `tlync` | `tlync` | Tadawul T-LYNC | `REDIRECT` | `tlync` | 6 |
| `mypay` | `mypay` | MyPay | `REDIRECT` | `mypay` | 6 |
| `dpay` | `dpay` | DPay | `REDIRECT`, `OTP_PULL`, `EMBEDDED` | `dpay` | 6 |
| `plutu` | `plutu` | Plutu | `OTP_PULL`, `REDIRECT` | `plutu` | 6 |
| `yussor_pay` | `yussor` | Yussor Pay | `HYBRID`, `OTP_PULL`, `QR_DISPLAY`, `PAY_CODE` | `yussor_pay`, `yussor` | 6 |
| `sahara_pay` | `sahara` | Sahara Pay | `HYBRID`, `OTP_PULL`, `QR_DISPLAY`, `PAY_CODE` | `sahara_pay`, `sahara` | 6 |
| `masrefy_pay` | `masrefy` | Masrefy Pay | `HYBRID`, `OTP_PULL`, `QR_DISPLAY`, `PAY_CODE` | `masrefy_pay`, `masrefy` | 6 |
| `hawelli` | `hawelli` | Hawelli | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK` | `hawelli` | 6 |
| `gpay_libya` | `gpay_libya` | GPay Libya | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK` | `gpay_libya`, `gpay` | 6 |
| `numo_pay` | `numo_pay` | Numo Pay | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK` | `numo_pay`, `numo` | 6 |
| `libyana` | `libyana` | Libyana | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK` | `libyana` | 6 |
| `mpgs` | `mpgs` | MPGS (Visa/Mastercard) | `EMBEDDED`, `REDIRECT` | `mpgs` | 6 |
| `evopay` | `evo_pay` | Evo Pay | `QR_DISPLAY`, `PUSH_APPROVAL` | `evopay`, `evo_pay` | 6 |
| `neompay` | `neompay` | NeomPay | `HYBRID` | `neompay`, `neompay_wallet` | 6 |

The `default_otp` field is informational; expected OTPs always come from `derive_otp()` or a static account OTP.

### 3.2 Route definition model

`rails.rs` defines `RailRoute { gateway_codes, method, path, phase, handler }`; `RAIL_ROUTES` concatenates the OTP-pull, embedded, QR/push, redirect, NeomPay and statement route groups per gateway code. `create_rails_router` (the dispatcher) resolves the gateway, matches method and path segment-by-segment (`:param` accepted) and then:

1. resolves or creates a `fake_transactions` row;
2. normalizes the amount/customer and evaluates chaos;
3. binds/reserves a stateful account when the rail is in the account ledger;
4. records a redacted step event and broadcasts `rail.request`;
5. runs the handler and serializes the protocol response.

Two historical route-key mismatches are fixed: `cbl_lypay` and `evo_pay` routes accept both the seeded gateway code and the descriptor rail code, and `STATEMENT_CODE_SETS` includes both. A seeded `/rails/cbl_lypay/...` or `/rails/evo_pay/...` therefore resolves instead of answering `404 UNKNOWN_RAIL_ENDPOINT`.

### 3.3 Mode coverage

| Collection mode | Emulated? | Evidence |
| :--- | :--- | :--- |
| `OTP_PULL` | Yes (partial) | Edfali, Sadad, MobiCash, OnePay, DPay, Plutu, hybrid/push rails. |
| `REDIRECT` | Yes (partial) | T-LYNC, MyPay, DPay, Plutu, Moamalat/MPGS hosted redirect. |
| `EMBEDDED` | Yes (partial) | Moamalat/MPGS SDK + `/hosted/widget-frame`. |
| `PUSH_APPROVAL` | Yes (generic) | Push rails expose `/request`, `/confirm`, `/cancel`, `/status/:ref`. |
| `QR_DISPLAY` | Yes (generic) | `AsyncInitiate` returns `qr_code`/`qr_payload`. |
| `PAY_CODE` | Yes (generic) | OnePay `/paycode`; `pay_code` uses the derived OTP. |
| `DEEP_LINK` | Yes (generic) | Push rails return `deep_link` to the hosted page. |
| `HYBRID` | Label only | Advertised; routing is the generic async route set. |
| `MANUAL` | No | No descriptor uses it and no route implements it. |

### 3.4 Phase coverage

The emulator's `FailPhase` union is `INITIATE`, `SUBMIT`, `VERIFY`, `WEBHOOK`, `REFUND`. The core's declarative phase set is larger (it also has `CREDENTIAL_CHECK`, `PRE_INITIATE`, `CANCEL`, `VOID`, `CAPTURE`, `SETTLEMENT_FETCH`).

| Core phase | Fake coverage | Notes |
| :--- | :--- | :--- |
| `CREDENTIAL_CHECK` | Missing | No credential probe endpoint. |
| `PRE_INITIATE` | Missing | No pre-initiate route/validation. |
| `INITIATE` | Implemented | OTP, QR, push, redirect, token and payment creation. |
| `SUBMIT` | Implemented | OTP confirm, async confirm, wallet confirm; captures the account hold. |
| `VERIFY` | Implemented | Inquiry/status/enquiry/receipt/ledger export. |
| `CANCEL` | Partial | Push wallets have `/cancel`; hosted UI has a cancel action; no generic engine cancel route. |
| `REFUND` | Partial | Moamalat, MPGS, T-LYNC, DPay and NeomPay (credits the account ledger). |
| `VOID` | Missing | No void endpoint. |
| `CAPTURE` | Missing as a phase | Capture is the account effect of a successful `SUBMIT`, not a separate wire call. |
| `SETTLEMENT_FETCH` | Missing as a rail phase | A statement `GET` exists; no core flow consumes it. |

### 3.5 Per-gateway route map

| Gateway code(s) | Routes implemented in the emulator |
| :--- | :--- |
| `edfali` | `POST /verify`, `POST /confirm`, `GET /status/:ref`, `GET /statement` |
| `sadad` | `POST /verify`, `POST /confirm`, `GET /status/:ref`, `GET /statement` |
| `mobicash` | `POST /open`, `POST /confirm`, `POST /qr`, `GET /status/:ref`, `GET /statement` |
| `moamalat` | `POST /FilterTransactions`, `POST /refund`, `POST /confirm`, `GET /statement` |
| `ly_pay` / `cbl_lypay` | `POST /api/v1/auth/token`, `POST /api/v1/payments/funds-transfers`, `POST /api/v1/payments/funds-transfers/:uuid/confirm`, `GET /api/v1/payments/funds-transfers/enquiry`, `GET /statement` |
| `onepay` | `POST /qr`, `POST /paycode`, `POST /verify`, `POST /confirm`, `GET /status/:ref`, `GET /statement` |
| `tlync` | `POST /payment/create`, `POST /receipt/transaction`, `POST /refund`, `GET /statement` |
| `mypay` | `POST /auth/token`, `POST /payment/create`, `GET /statement` |
| `dpay` | `POST /sessions/open`, `POST /sessions/:id/verify`, `GET /sessions/:id`, `POST /refund`, `GET /statement` |
| `plutu` | `POST /edfali/verify`, `POST /edfali/confirm`, `POST /sadad/verify`, `POST /sadad/confirm`, `POST /tlync/create`, `GET /statement` |
| `yussor`, `sahara`, `masrefy` | `POST /initiate`, `POST /confirm`, `GET /status/:ref`, `GET /statement` |
| `hawelli`, `gpay_libya`, `numo_pay`, `libyana` | `POST /request`, `POST /confirm`, `POST /cancel`, `GET /status/:ref`, `GET /statement` |
| `mpgs` | `POST /session`, `GET /order/:id`, `POST /order/:id/refund`, `POST /order/:id/confirm`, `GET /statement` |
| `evopay` / `evo_pay` | `POST /Payment`, `GET /Payment/:id`, `GET /statement` |
| `neompay` | `POST /payments/requests`, `POST /payments/:id/confirm`, `GET /payments/by-reference/:ref`, `POST /payments/:id/refund`, `GET /ledger-export`, `GET /statement` |

The statement route is present for 22 gateway codes (`edfali`, `sadad`, `mobicash`, `moamalat`, `ly_pay`, `cbl_lypay`, `onepay`, `tlync`, `mypay`, `dpay`, `plutu`, `yussor`, `sahara`, `masrefy`, `hawelli`, `gpay_libya`, `numo_pay`, `libyana`, `mpgs`, `evopay`, `evo_pay`, `neompay`) and returns CSV or JSON from the last 1 000 transactions in the window. It is unauthenticated and offers no XLSX on this route.

### 3.6 Amount and customer handling

`money.rs` parses decimals into scaled integers and never uses floating point:

- `moamalat`: integer dirhams (`LYD × 1000`), wire string integer;
- `ly_pay`/`cbl_lypay`/`neompay`: four-decimal LYD, scale 1000;
- default: four-decimal LYD, scale 100.

References are extracted from a long recursive key list (`reference`, `merchant_reference`, `order_id`, `invoice_no`, `merchantRef`, `idempotency_key`, `x-request-id`, …), then generated as `FK-<timestamp>-<random>`. `mask_customer` masks cards for Moamalat/MPGS, wallets for NeomPay and phones otherwise. `derive_otp(seeder_token, rail_code, reference, length)` is deterministic; `extract_otp` accepts the common OTP key names.

### 3.7 Wire shapes

`successBase` returns our/provider/network reference, transaction id, amount, currency and process id. `successResponse` adds `status`, `success` and `ActionCode`; `failureBody` adds a stable error code and action code. The transaction environment is echoed as `env` and `environment` in success, awaiting and inquiry bodies, and is selected from the `x-pg-environment` header (preferred) or the body `env` field.

Handlers return protocol-shaped payloads:

- `otpInitiate`: `AWAITING_CUSTOMER`, `process_id`, OTP, expiry;
- `otpConfirm`: `PAID` or a retryable wrong-OTP failure;
- `asyncInitiate`: QR payload, deep link, push reference, pay code and expiry;
- `redirectInitiate`: hosted `redirect_url`, return/cancel URLs and expiry;
- `inquiry`: `PAID`, `FAILED` or `PENDING` with a nested `payment.status`;
- `refund`: `REFUNDED` or `NOT_REFUNDABLE`;
- `cancel`: `CANCELLED`;
- `tokenEndpoint`: fake Bearer token with gateway-dependent expiry.

### 3.8 Default webhook URL

`webhook.rs::default_url` now builds exactly:

```text
{CORE_INBOUND_BASE_URL}/{gateway_code}/{env.lowercase}/{gateway_code}-webhook
```

The old extra `/webhook/` segment is gone. The third segment is still hard-coded as `<gateway_code>-webhook`; `core-rs seed fake-rails` rewrites the first webhook confirmation channel per gateway to that token, so the default works after the seed pass. Per-transaction `webhook_url` (when supplied) wins and is allowlisted at accept and send time.

### 3.9 Missing inbound verification

The design says the emulator verifies gateway auth and crypto recipes. It does not:

- no rail route checks `Authorization`, `X-API-KEY`, `Basic`, `Secret-Key`, `X-Store-Token` or `X-Store-Id`;
- no rail route verifies HMAC/RSA/SecureHash/timestamp tolerance/canonical string;
- an existing reference is silently reused; no `422` duplicate-reference response exists;
- no source-IP allowlist is applied to rail routes (the service-wide peer CIDR is checked before routing).

Only outbound webhook signing implements the six explicit profiles plus a generic fallback.

### 3.10 Auto-approval

`autoApproveAsyncAfterSec` is implemented: `automation.rs::run_auto_approval_tick` reads the scenarios once, returns immediately when no rail has a positive delay, otherwise selects at most 200 `AWAITING_ACTION`/`INITIATED` rows with `is_seeded_historical = 0` every `FAKE_RAILS_AUTO_APPROVE_INTERVAL_MS` (partial index `idx_fake_tx_pending_created`), captures the account hold, moves the row to `PAID` with a status-guarded update, dispatches `payment.paid` with the scenario webhook behavior and lets the hold sweep release expired holds. Seeded historical rows are never auto-approved, and a capture failure leaves the row pending instead of marking it `PAID`. The TypeScript dead field is therefore closed. See `docs/reports/2026-12-05-fake-rails-auto-approval-cpu.md`.

### 3.11 Statement route and core fetch

`GET /rails/:gateway/statement` generates CSV/JSON for the tester. Core has a `SETTLEMENT_FETCH` flow phase (`pg-flow-engine`) and a staff inquiry route, but no seeded blueprint step uses it and no automated core flow calls `/statement`; reconciliation remains an uploaded statement. The fake statement endpoint is a tester convenience, not part of the automated lifecycle.

## 4. Contracts and invariants

1. **Alias resolution is case-insensitive.** `cbl_lypay`, `ly_pay` and `lypay` resolve to the same descriptor; likewise `evo_pay`/`evopay`.
2. **Route matching is exact after alias resolution.** The path segment count must match; `:param` matches one segment.
3. **A transaction reference is created once and reused.** Subsequent requests with the same reference do not create a second row.
4. **Amount normalisation is gateway-specific and text/integer only.** No floating-point money.
5. **OTP generation is deterministic per transaction.** The portal exposes the expected OTP; a static account OTP overrides it.
6. **Successful confirmation captures the account hold and generates a webhook**, except where a fault suppresses/delays it.
7. **Webhook signatures are derived from the seeder token.** The profile depends on the gateway code, with a generic fallback; targets are allowlisted at create and send time.
8. **Collection/phase coverage is explicitly narrower than the design** and is listed in 3.3/3.4.

## 5. Data / API / config / deployment surface

- Descriptors: `RAIL_DESCRIPTORS`, `resolve_rail`, `canonical_rail_code` in `chaos.rs`.
- Route arrays/handlers: `rails.rs` (`RAIL_ROUTES`, `handle_rails`, `Handler`).
- Amount/reference/masking: `money.rs` and `rails.rs`.
- Statements: `statements.rs`, `GET /statement`.
- Webhook URL/signing: `webhook.rs`.
- Core URL source: `backend-rs/bins/core-rs/src/seed/data/blueprints.json` and `seed/fake_rails.rs`.

## 6. Operational usage

```bash
# One rail directly
curl -X POST http://127.0.0.1:4104/rails/edfali/verify \
  -H 'content-type: application/json' \
  -d '{"reference":"R-1","amount":"10.00","phone":"0911234567"}'

# Complete the OTP
curl -X POST http://127.0.0.1:4104/rails/edfali/confirm \
  -H 'content-type: application/json' \
  -d '{"reference":"R-1","otp":"<otp>"}'
```

- A successful confirm also records a step event and queues the webhook; inspect it in the portal.
- For seeded gateways, verify the actual base URL in `gateway_environments.base_urls`; do not assume the descriptor rail code is the URL code (both are accepted now).
- `GET /portal-api/transactions/:id` shows the wire journal; `GET /portal-api/scenarios` shows the per-rail chaos config.

## 7. Status and deviations

### Implemented

- Twenty descriptors with aliases and collection-mode labels.
- Generic OTP, QR/push, redirect, embedded and wallet patterns.
- Moamalat/MPGS SDK scripts.
- Per-gateway statement endpoint (22 codes).
- Gateway-specific amount scales and deterministic OTP/references.
- Dual gateway/rail code resolution for `cbl_lypay` and `evo_pay`.
- Correct webhook URL shape and auto-approval.

### Partial

- Mode coverage: eight of nine labels; `HYBRID` is a label.
- Phase coverage: four phases plus refund; credential check, pre-initiate, void, capture and settlement fetch absent.
- Protocol shape: generic envelopes rather than gateway-specific XML/SOAP/exact partner payloads.
- Auth: outbound signing exists; inbound verification does not.
- Statements: route exists; no core fetch flow consumes it.

### Missing / deferred

- Inbound signature verification and idempotency-conflict handling.
- `CREDENTIAL_CHECK`, `PRE_INITIATE`, `VOID`, `CAPTURE` and `SETTLEMENT_FETCH` rail routes.
- XML/SOAP envelopes.
- Per-gateway error catalogues and status-rule parity.

### Known risks

- A rail request can claim any amount/reference/provider state without authentication; keep the emulator isolated.
- `SETTLEMENT_FETCH` exists in core but is not exercised by a seeded rail, so a regression there would not be caught by the fake rails tests.

## 8. Verification and tests

- `tests/http.rs`: Edfali/Sadad OTP initiate/confirm/inquiry (including `invoice_no`, `x-pg-environment` LIVE, wrong OTP, static account OTP, magic faults), redirect/embedded/push/wallet protocol shapes, unknown gateway/endpoint errors.
- `tests/http.rs` scenario tests: all twenty rails and presets, no per-route matrix for the exact seeded URLs.
- `src/rails.rs` unit tests: route matching, percent decoding, amount/reference extraction helpers, `cbl_lypay`/`evo_pay` aliases.
- `src/chaos.rs` unit tests: descriptor count/aliases, magic triggers, deterministic fate, outage.
- `src/webhook.rs` unit tests: target allowlist, duplicate/out-of-order/delay, signature profiles.
- No test asserts inbound auth (it is absent), duplicate-reference refusal, or statement parity for every gateway.

## 9. Source references

### Design sections

- `design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md` section 4, 4.1 and 4.2.
- `design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md` section 5 for chaos phase intent.

### Code paths

- `backend-rs/bins/fake-rails-rs/src/{rails,chaos,money,webhook,statements,accounts}.rs`
- `backend-rs/bins/core-rs/src/seed/fake_rails.rs`
- `backend-rs/bins/core-rs/src/seed/data/blueprints.json`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-11-03: initial canonical part (TypeScript emulator).
- 2026-11-13: v2 account effects on rail outcomes.
- 2026-12-02: rewritten for `fake-rails-rs`; fixed route-key and webhook-URL claims, documented auto-approval, Rust amount/OTP/reference paths, the 22 statement codes and the real test coverage.
