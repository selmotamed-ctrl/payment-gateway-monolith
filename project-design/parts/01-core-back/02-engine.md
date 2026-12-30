---
id: core.engine
title: Core Engine
status: implemented
confidence: high
last_verified: 2026-12-30
verified_against: inbound-credential-binding-2026-12-30
code:
  - backend-rs/crates/pg-domain-flow/src/**
  - backend-rs/crates/pg-flow-engine/src/**
  - backend-rs/crates/pg-egress/src/**
  - backend-rs/crates/pg-flow-engine/src/policy.rs
  - backend-rs/crates/pg-flow-engine/src/step.rs
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/bins/core-rs/src/routes/checkout/service.rs
  - backend-rs/bins/core-rs/src/routes/checkout/inbound_writes.rs
  - backend-rs/bins/core-rs/src/routes/admin_writes/spec_importer.rs
  - backend-rs/crates/pg-spec-importer/src/**
  - backend-rs/crates/pg-guard/src/pipeline.rs
  - backend-rs/crates/pg-crypto/src/**
  - backend-rs/bins/core-rs/src/routes/checkout/**
  - backend-rs/bins/core-rs/src/mock_gateway.rs
  - backend-rs/crates/pg-gov-exec/src/gateway.rs
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#8-engine-contract-apiconsumer-registry-recursiveset-transforms--crypto-engine
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#82-the-six-method-universal-engine-contract-dynamicrailengine
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#84-the-closed-transform-library-transformpipe--pure-operations
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#9-the-13-state-attempt-lifecycle-machine-and-atomic-slot-reservation-invariant
  - design/90-archive/superseded-architecture/Dynamic-Payment-Gateway-Management-Design-v2.md#5-the-flow-engine
  - design/08-ai-onboarding/smart_ai_rail_and_voucher_onboarding_plan.md
tests:
  - backend-rs/crates/pg-flow-engine/tests/egress_policy.rs
  - backend-rs/crates/pg-flow-engine/tests/gateway_contract.rs
  - backend-rs/crates/pg-flow-engine/tests/rails.rs
  - backend-rs/crates/pg-flow-engine/tests/step_executor.rs
  - backend-rs/crates/pg-flow-engine/tests/adapters_db.rs
  - backend-rs/crates/pg-flow-engine/tests/adapters_egress.rs
  - backend-rs/crates/pg-flow-engine/tests/spec_materialize.rs
  - backend-rs/crates/pg-flow-engine/tests/golden_transforms.rs
  - backend-rs/crates/pg-guard/tests/resolver_contract.rs
  - backend-rs/bins/core-rs/tests/evolution_e2e.rs
  - backend-rs/bins/core-rs/tests/worker_remediation.rs
  - backend-rs/bins/core-rs/tests/shell.rs
gaps:
  - The flow executor supports both Sandbox provider sources (`EMULATED_FAKE_RAILS` pinned to scoped Fake Rails hosts via `evaluate_outbound_target` and `OFFICIAL_PROVIDER`/`SANDBOX` using the normal HTTPS/host allowlist) with fail-closed attempt provider identity, but live official-provider-sandbox E2E and attested testing-server Live certification remain BLOCKED_EXTERNAL (controlled fixtures and config/HTTP policy negative tests pass).
  - Provider contracts are manifest-derived in the Fake Rails runtime (`scripts/provider-contracts/runtime.ts` -> embedded Rust tables), but the core flow engine/seed still consume blueprint JSON/flow rows rather than loading provider manifests directly; the spec importer requires explicit classification and plane filtering. Seeded Sandbox webhook profiles resolve `CREDENTIAL.*` refs against Fake Rails-issued per-credential webhook secrets/RSA public keys, with signed timestamp headers aligned to the manifest.
  - The in-process mock gateway and its endpoints exist; a production `NATIVE_ADAPTER` path is not wired; the live engine always drives declarative HTTP flows. The simulator `INITIATE` outcome now maps to `AWAITING_CUSTOMER`; run-suite remains an offline mock rather than a live provider call.
  - Trusted success requires an `environment` fact; a declarative sync response that does not map it stays `UNKNOWN`. Required outputs/path references with a null value are rejected rather than treated as present.
  - Without a `CREDENTIAL_CHECK` flow, the credential probe is a base-URL/auth-recipe check, not a payment-capability proof.
  - A partial refund is verified by the governance finalizer, which closes the attempt to `REFUNDED` when the executed refunds reach the settled/charged amount; the engine itself compares one refund with the charged amount. Refund requests now send the state/amount/adjustment-derived idempotency suffix.
  - `crypto_profiles.tolerance_seconds` is persisted (schema 53, default 300 s); canonical gateway status interpretation treats Moamalat `ActionCode 09` as verifying and an unmatched 2xx `MOVES_MONEY` step as `UNKNOWN`.
  - Inbound async v2 is gated by the runtime-evaluated `async_inbound_v2` feature flag; the caller `x-pg-ack-mode` header cannot override a disabled flag.
---

# Core Engine

Core sends the attempt’s pinned gateway fee as four-decimal `x-pg-gateway-fee` metadata on emulated Fake Rails API calls only. The transport reserves the header against flow overrides and excludes it from token requests and official providers.

## 1. Purpose and scope

This part describes the universal rail engine of `core-rs`: the declarative gateway model, the attempt state machine, the phase/step executor, outbound authentication and SSRF policy, the closed transform and compute vocabularies, visible-rail selection, the spec importer, go-live gates and the mock gateway.

It covers the engine and its supporting primitives. Ledger posting is owned by `03-ledger.md`, workers by `05-workers.md`, storage by `06-storage-engine.md`. Where the engine calls those subsystems, this part describes the boundary.

## 2. Design intent (extracted and synthesized from ./design)

An operator describes a gateway declaratively:

1. authentication (`GatewayAuth`, credential sets);
2. customer fields (`RailField`);
3. HTTP steps for pre-initiate, initiate, submit, verify, cancel, refund, void, capture and settlement fetch (`Flow`, `FlowStep`, parameters/outputs);
4. how the result arrives (`ConfirmationChannel`);
5. status/error mapping (`StatusRule`, `ErrorMap`);
6. how money settles (`CredentialSet` ownership and the ledger).

The design's invariants:

- browser callbacks and return URLs are never trusted;
- timeout/reset/5xx/extraction failure on a `MOVES_MONEY` step becomes `UNKNOWN`, never a blind retry;
- trusted success requires status, reference, amount within tolerance, currency and environment;
- a slot is held through `UNKNOWN` and released only on terminal non-success;
- gateway configuration is immutable per version and pinned on the attempt;
- the transform library is closed and pure; no scripting;
- secrets are host-pinned and redacted;
- the engine never posts money; the ledger poster is the only posting path.

## 3. As-built architecture

### 3.1 Crate split and composition

The engine is split so the pure rules are testable without a database:

| Crate | Role |
| :--- | :--- |
| `pg-domain-flow` | Pure state machine (`PaymentStatus`, `ALLOWED_TRANSITIONS`, `finalize_guard`), `FlowPhase`, `ClientAction`, slot rules, visible-route selection, guards |
| `pg-flow-engine` | `RailEngine`, `StepExecutor`, transforms, compute registry, finalize seam, flow/materialization helpers, ports and adapters |
| `pg-egress` | `ApiConsumer` auth, body preparation, target validation/DNS pinning, token cache, outbound executor, webhook signing |
| `pg-spec-importer` | Integration spec decoder, semantic validator, simulator, transcript, materializer |
| `pg-crypto` | `Vault` v1, `VaultV2`, canonicalisation/signing, PAN redaction and PII blind indexes |
| `pg-domain-ledger` | Ledger scenario/template builders used by the engine's finalize seam |

`routes/checkout/service.rs` builds the long-lived ports once: `PgFlowStore`, `PgSlotStore`, `PgFlowProvider`, `PgEgressAdapter`, `PgLedgerAdapter`, `PgFinalizeUnit`, `PgVaultAdapter`, `PgTransitionSink`, `PgCaseSink`, `PgReportingEvaluator` and `PgRefundInquiryScheduler`. `CheckoutPorts::engine(attempt)` binds the egress/auth ports to the attempt's pinned gateway version and credential set and returns a per-attempt `RailEngine`. The worker runtime builds the same engine for inquiry, callback and refund follow-up.

### 3.2 Attempt state machine

The 14 statuses are:

```text
CREATED, INITIATING, AWAITING_CUSTOMER, AUTHORIZING, VERIFYING,
UNKNOWN, SUCCEEDED, FAILED, EXPIRED, CANCELLED, BLOCKED,
PARTIALLY_REFUNDED, REFUNDED, DISPUTED
```

`ALLOWED_TRANSITIONS` is explicit. Noteworthy edges:

- `CREATED → INITIATING | AWAITING_CUSTOMER | VERIFYING | BLOCKED | CANCELLED | EXPIRED | FAILED`
- `INITIATING → AWAITING_CUSTOMER | VERIFYING | FAILED | BLOCKED | CANCELLED | EXPIRED | UNKNOWN`
- `AWAITING_CUSTOMER → AUTHORIZING | AWAITING_CUSTOMER (retryable OTP) | VERIFYING | FAILED | CANCELLED | EXPIRED | BLOCKED | UNKNOWN`
- `AUTHORIZING/VERIFYING → VERIFYING | SUCCEEDED | FAILED | UNKNOWN | AWAITING_CUSTOMER`
- `UNKNOWN → VERIFYING | SUCCEEDED | FAILED | UNKNOWN`
- `SUCCEEDED → PARTIALLY_REFUNDED | REFUNDED | DISPUTED`
- `FAILED/EXPIRED → UNKNOWN | SUCCEEDED` (late success)

Every write is compare-and-set against the status the engine observed; a lost race is `409 ATTEMPT_STATE_CONFLICT`, and the public entry points return the persisted state. `finalize_guard` classifies `SUCCEEDED`, `PARTIALLY_REFUNDED`, `REFUNDED` and `DISPUTED` as idempotent, `CANCELLED`/`BLOCKED` as refused, and `FAILED`/`EXPIRED` as recoverable. A terminal transition publishes `attempt.transitioned` through `PgTransitionSink` and enqueues the outbox event; terminal attempts get `terminal_at` and lose `next_check_at`.

### 3.3 Engine methods

`RailEngine` (crate `pg-flow-engine`) exposes:

| Method | Behaviour |
| :--- | :--- |
| `initiate` / `initiate_with_candidates` | Normalises/validates the form, runs `PRE_INITIATE`, reserves the slot (unless the caller did), transitions to `INITIATING`, runs `INITIATE`, persists outputs, returns `AWAITING_CUSTOMER` or a terminal status |
| `advance_step` / `advance_step_with_input` | Runs one step of a phase and persists the cursor/sealed context/public outputs after every step, so a crash resumes at the next step |
| `confirm` | Atomic claim (`claim_authorizing`) allows one SUBMIT; payer input is only `otp`; runs `SUBMIT`; `UNKNOWN`, retryable OTP, `FAILED`, `VERIFYING` and trusted success are handled explicitly |
| `inquire` | Runs `VERIFY`; `FAILED`/`EXPIRED` are late-success candidates and are not forced back to `VERIFYING`; a conflicting trusted signal freezes as `UNKNOWN` (`CONFLICTING_TRUSTED_SIGNALS`) and opens a P1 case |
| `verify_callback` | Verifies the channel, dedupes, checks the callback environment, optionally inquires, verifies trusted facts or finalises |
| `refund` | Chooses `VOID` when there is no settled amount, otherwise `REFUND`; `UNKNOWN`/`FAILED` schedule reconciliation; posts no journal (the governance finalizer books it) |
| `cancel` | Atomic local cancel and slot release (`cancelAttemptAtomically`) |
| `cancel_at_gateway` | Runs the `CANCEL` flow phase (when defined), then the atomic local cancel |
| `capture` | Runs the `CAPTURE` phase for authorize-then-capture rails; a success finalises |
| `fetch_settlement` | Runs the read-only `SETTLEMENT_FETCH` phase and returns its public outputs |
| `resend_otp` | Re-runs `INITIATE` with `{resend:true}` without a new attempt or slot reservation |
| `after_finalize` | Publishes the transition, seals `trustedSuccessObserved`, opens the P2 late-success case and evaluates reporting rules |

`FlowPhase` has ten values: `PRE_INITIATE`, `INITIATE`, `SUBMIT`, `VERIFY`, `CANCEL`, `REFUND`, `VOID`, `CAPTURE`, `SETTLEMENT_FETCH`, `CREDENTIAL_CHECK`. The first nine are runtime phases; `CREDENTIAL_CHECK` is the separate probe path.

### 3.4 Finalize seam

`pg_flow_engine::finalize` owns the one-transaction success sequence:

1. `claim_finalize` (`FINALIZING` substatus) — exactly one writer;
2. `commit_slot` — advance counters or route an excess settlement to `SUSPENSE` with a refund draft and P1 case;
3. `post_confirmation` — the ledger confirmation, or the AML-held escrow;
4. the `SUCCEEDED` / `SUSPENSE_SETTLEMENT` status write.

Everything after the transaction (transition publish, context seal, late-success case, reporting evaluation) is `RailEngine::after_finalize`. The helper never begins, commits or rolls back a transaction; a caller-owned transaction means an error rolls back the whole unit. A terminal `SUCCEEDED` (or `SUSPENSE_SETTLEMENT`) write clears any stale `canonical_error` recorded while the attempt was unresolved (`AttemptPatch.clear_canonical_error`).

Commission is taken from the pinned `platformCommissionAmount`; there is no default rate (`COMMISSION_NOT_RESOLVED`). A merchant-direct confirmation with zero commission posts no journal and still settles.

### 3.5 Trusted success

`verify_trusted_success_facts` requires all five:

| Fact | Check |
| :--- | :--- |
| `status` | one of `SUCCESS`, `SUCCEEDED`, `PAID`, `CAPTURED`, `CONFIRMED`, `APPROVED` |
| `reference` | equal to `gatewayReference` or `reference` |
| `amount` | equal to `totalChargedAmount`, or within the pinned route tolerance |
| `currency` | equal to the attempt currency |
| `environment` | equal to the attempt environment |

Facts come only from the SUBMIT step response, a verified webhook or an inquiry. Payer `evidence` is never merged. A missing environment makes the result untrusted. A verified late success on `FAILED`/`EXPIRED` is accepted and opens a P2 `LATE_SUCCESS` case; an `AML_VOID` attempt is refused (`ATTEMPT_TERMINAL`) because its money was already returned.

### 3.6 Step executor

Six step types:

| Type | Behaviour |
| :--- | :--- |
| `HTTP` | Builds and sends the request, maps status rules, extracts outputs, retries only safe non-money steps |
| `COMPUTE` | Resolves a built-in compute operation, applies transforms |
| `RENDER` | Builds a declarative `ClientAction` payload |
| `WAIT` | Waits with a bounded timeout (max 24 h) |
| `ASSERT` | Evaluates assertions and fails on mismatch |
| `BRANCH` | Returns a `then`/`else` branch inside the stack |

Parameter places: `HEADERS`, `QUERY`, `PATH`, `BODY`, `FORM`, `MULTIPART`, `XML`.
Parameter sources: `GATEWAY_META`, `ROUTE_META`, `CREDENTIAL`, `ATTEMPT`, `CUSTOMER_FIELD`, `STATE`, `PREVIOUS_RESPONSE`, `URLS`, `CLIENT_CONTEXT`, `CONSTANT`, `NOW`, `RANDOM`, `COMPUTED`, `CRYPTO_SIGNATURE`.
Output stores: `STATE`, `PUBLIC`, `SETTLED_AMOUNT`, `PROVIDER_FEE`, `PROVIDER_REF`, `NETWORK_REF`.

HTTP behaviour:

- content type is selected by MIME (`json`, `x-www-form-urlencoded`, `multipart`, `xml`); the persisted enum is mapped to MIME before the body builder runs;
- a `FormData`/multipart body is passed through untouched and the boundary header is left to the client;
- URL templates support `{name}`/`{{name}}`, path parameters are encoded and may not contain `/`, `\`, CR, LF or NUL;
- headers reject CR/LF/NUL;
- query arrays support indices, brackets and repeats;
- XML placeholders are escaped;
- idempotency can inject a rendered key as a header or body field;
- `CRYPTO_SIGNATURE` resolves a crypto profile and signs the canonical payload;
- a `MOVES_MONEY` step never retries; safe steps retry on retryable status/errors up to `max_attempts`;
- an unmatched 2xx is `SUCCEEDED`; an unmatched non-2xx on a money step is `UNKNOWN`, otherwise `FAILED`;
- a missing required output on a money step is `UNKNOWN`;
- response cap 2 MiB, JSON depth 64, XML DTD/entity blocked, redirects not followed;
- PAN field names are wiped from customer fields and state after the step.

The production compute registry has three operations: `MOAMALAT_LIGHTBOX_PAYLOAD`, `NEOMPAY_QR_PAYLOAD`, `LOCAL_SETTLEMENT_RECONCILE`. A missing operation is `UNKNOWN_COMPUTE_OPERATION`. A `RENDER` returns one of five client actions: `SHOW_OTP_FORM`, `HTTP_REDIRECT`, `RENDER_EMBEDDED`, `SHOW_QR_OR_CODE`, `SHOW_PUSH_OR_TRANSFER`.

### 3.6a Audit remediation: egress policy, status contracts, inbound binding (2026-12-17)

- **Egress policy.** `pg-flow-engine/src/policy.rs` resolves every outbound step's destination through `pg_provider_policy::evaluate_outbound_target` using the attempt's pinned provider snapshot and execution plane. The previous Fake Rails URL-substring/host heuristics and injected `x-pg-environment`/credential headers were removed. A missing/unknown attempt provider identity (`None`) fails closed on the Sandbox/Live policy path rather than falling back to legacy behavior; emulated providers are pinned to the scoped Fake Rails allowlist, official sandbox providers to normal HTTPS/public egress, and every outbound credential/path is host-pinned.
- **Inbound correlation.** `checkout/inbound_writes.rs` resolves callbacks only inside the channel's gateway/pinned version/route/provider-classification binding, verifies the attempt's provider snapshot matches the gateway (when both exist), checks the attempt's pinned credential set belongs to the channel gateway/environment, resolves references against `reference`/`provider_reference`/`network_reference`/`gateway_reference` newest-first, and rejects unknown or ambiguous correlation. Routes carry a credential policy. Only the credential set pinned on the matched attempt supplies verification keys. After channel and attempt lookup, verification issues one credential query. Inquiry-only methods read gateway and environment only, while signed methods validate both in the same read that loads keys. Unsigned inquiry-only callbacks cannot establish success from the payload. A callback arriving after OTP success returns the persisted success without another posting. Channel allowlists evaluate both IPv4 and IPv6 client addresses.
- **Gateway response contracts.** Canonical provider status mapping now reads provider-specific fields (Moamalat `ActionCode 09` is `VERIFYING`, not terminal failure); an unmatched 2xx on a `MOVES_MONEY` step with no mapping becomes `UNKNOWN`; a required output/path whose resolved value is null is rejected (not treated as present); refund requests include the pinned amount, adjustment/state-derived idempotency key and `adjustmentId`; `pg-guard` resolver contract tests pin the visible-route/provider policy decisions.
- **Spec importer and simulator.** The admin AI importer and `pg-spec-importer` require explicit provider source/environment classification (or apply the legal plane context before materialisation), enforce plane filtering and classification immutability, map policy rejections to stable 400 error envelopes, and update golden fixture transcripts/vectors. The offline flow simulator reports `AWAITING_CUSTOMER` for INITIATE and uses the mock gateway (documented as offline).

### 3.6b UAT redesign fixes (2026-12-23)

- **Poll-race UNKNOWN.** `VERIFYING → UNKNOWN` is allowed on an ambiguous submit (`pg-domain-flow/src/transition.rs`, `verifying_can_become_unknown_on_ambiguous_submit`). When the SUBMIT step times out or returns a 2xx missing a required output while a concurrent poll has already moved the attempt to `VERIFYING`, `confirm` now records `UNKNOWN` (canonical error `MISSING_REQUIRED_OUTPUT: status, provider_reference` for the 504 shape) instead of returning a conflict (`pg-flow-engine/src/engine.rs`, `submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying`).
- **Held-attempt poll guard.** `PollWorker` excludes attempts whose substatus is `AML_HOLD`/`AML_VOID` (`POLL_CLAIM_SQL`; `held_attempts_are_not_claimed_by_poll_worker`) so an AML-held attempt keeps its `CREATED`/`AML_HOLD` fixture state until the case is resolved.
- **Initial OTP form.** Visible-rail OTP fields are excluded from the initial pay form and are not required on initiate; the OTP step accepts only the OTP input and displays the payment reference.
- **Fake Rails readiness probe.** `fake-rails-rs` answers `GET /rails/<gateway>` with a 200 health payload for the core base-URL probe; the deployment Nginx Fake Rails vhost proxies `location = /ready` to the Fake Rails backend `/ready` (and `/health`) so the readiness URL returns JSON rather than the SPA HTML (`pg-deploy-plan/src/nginx.rs`, `fake_rails_vhost_proxies_ready_and_health`).

### 3.7 Outbound auth, egress and SSRF

`ApiConsumerAuth` has ten methods: `NONE`, `API_KEY` (header/query/body), `PERMANENT_TOKEN`, `TOKEN_ENDPOINT`, `REFRESH_TOKEN`, `USERNAME_PASSWORD`, `BASIC`, `REQUEST_SIGNATURE` (HMAC-SHA256/512), `OAUTH2_CLIENT_CREDENTIALS`, `MUTUAL_TLS`.

The PostgreSQL egress adapter resolves the pinned `gateway_auth`/`gateway_environments` row. `gateway_auth.env` is `TEXT`, so it compares as `a.env = $2::text`; `gateway_environments.env` is the `GatewayEnvironmentType` enum, so it must be cast with `e.env = $2::text::"GatewayEnvironmentType"`. Casting the auth side to the enum made every live inquiry fail with `operator does not exist: text = "GatewayEnvironmentType"` (found on the 102.203.203.96 test deployment and fixed 2026-12-03).

A Fake Rails target is resolved through `pg-provider-policy` and the attempt's provider snapshot (not URL/host guesses). Only an integration classified `EMULATED_FAKE_RAILS`/`EMULATOR` uses the scoped Fake Rails relaxation (`ALLOW_FAKE_RAILS_HOSTS`, exact host in both `FAKE_RAILS_ALLOWED_HOSTS` and the version's `allowed_hosts`), which is the only case allowed plain HTTP (`FAKE_RAILS_ALLOW_INSECURE_HTTP`) and a private address. `OFFICIAL_PROVIDER`/`SANDBOX` integrations use normal HTTPS/public egress and target Fake Rails is rejected (`PROVIDER_POLICY_VIOLATION`); official production providers are forbidden on Sandbox. The executor compares `gateway_auth.env` as `TEXT` (`a.env = $2::text`) and the environment enum with an explicit enum cast (`e.env = $2::text::"GatewayEnvironmentType"`); a wrong cast previously made every live inquiry fail with `operator does not exist: text = "GatewayEnvironmentType"` (fixed 2026-12-03).

`pg-egress` enforces one validated destination per call:

1. URL syntax, length, no control characters, no backslash, no encoded separators, no `.`/`..` segments;
2. HTTPS only (explicit development opt-in may allow HTTP);
3. no credentials, no fragment, port 443 or an explicit allow-list;
4. a configured host allow-list must contain the host; an empty allow-list fails closed unless `ALLOW_EMPTY_OUTBOUND_HOST_ALLOWLIST=true`;
5. no local names or private/loopback/link-local literals;
6. the host resolves **once**, every address must be public, and the first address is pinned for the connection;
7. no proxy, no redirects, connect/read/total timeouts, a 2 MiB response cap and bounded JSON/XML.

Token auth is single-flight with a cache; a rotated refresh token is persisted through the caller's callback before the refresh resolves; a 401/403 on a safe pre-money step triggers one refresh and one retry, never on a money step. Mutual TLS uses credential-provided cert/key/CA. Secrets never appear in `Debug` or errors.

### 3.8 Crypto and transform library

`pg-crypto` provides AES-256-GCM Vault v1 (`keyId:iv:tag:ciphertext`, key id as AAD, HKDF per key or `KMS_KEYS_JSON`), Vault v2 (row/column-bound AAD, versioned keys, envelope-encrypted DEKs, dual-read and rewrap), the canonicalisation/signing algorithms (`HMAC_SHA256/512`, `RSA_SHA256`, `SHA256`) and the redaction/blind-index helpers used by the engine and logging.

The transform library is closed at **39 operations** (from `scale` and `MUL_INT` through `rsa_sha256_sign`). Validation enforces arity, integer positions, rounding modes, decimal divisors, timezones, phone styles, key encodings and non-empty secret references. `validate_for_store` forbids `to_number` on `SETTLED_AMOUNT`/`PROVIDER_FEE` so money never passes through a float. The spec importer's `SPEC_TRANSFORM_OPERATIONS` is the same list and a golden test asserts equality.

### 3.9 Visible rails and routing

The pure `pg-domain-flow::visible_rails` owns the status/health/canary slice:

- a route must be `ACTIVE`;
- `OPEN_BREAKER` is excluded; `DEGRADED` is admitted only to its canary cohort (`FNV-1a` over the UTF-16 canary key, default 5%);
- degraded routes are ordered first (so canary traffic keeps probing), then healthy routes by weight (descending, then route id);
- `min_healthy` (Rust-only) may admit degraded routes when fewer than N healthy routes survive and reports `degraded_shortfall`;
- exclusion reasons are `ROUTE_NOT_ACTIVE`, `ROUTE_NOT_HEALTHY`, `ROUTE_DEGRADED_CANARY_EXCLUDED`.

The full checkout resolver (`routes/checkout/visible_rails.rs`) implements the complete formula:

```text
visible =
  application rail whitelist ∩ link rail whitelist
  ∩ rail not blocked
  ∩ rail currency = link currency
  ∩ a live commission profile (merchant+application+rail → merchant+rail → platform+rail → platform+default)
  ∩ at least one route with a verified credential set (PLATFORM / MERCHANT_REQUIRED / MERCHANT_OR_PLATFORM)
  ∩ route ACTIVE and effective health (override expiry applied)
  ∩ amount within min/max
  ∩ daily cap not exceeded (business day in the gateway timezone, default Africa/Tripoli)
  ∩ outside maintenance windows
  ∩ merchant/application/risk-tier/channel scope
```

Routes are ranked by `EFFECTIVE_COST` (default; effective cost then priority), `STRICT_PRIORITY` (priority desc) or `WEIGHTED` (weight desc), with a deterministic tie-break. Exclusion reasons are returned to checkout.

### 3.10 Spec importer and materialisation

`pg-spec-importer` implements four verification layers:

1. **Schema/version:** `IntegrationSpec` decoder for spec `1.0` and `1.1` (spec 1.1 adds `trusted_success_statuses`, `client_action_mapping`, `ack_mode`), with diagnostics that keep the path/code/message an external AI can fix.
2. **Semantic/security guard:** closed vocabularies, URL templates, credential references, unsafe combinations, mobile/inquiry requirements, channel verification strength and PAN handling; explicit provider classification is required and filtered by execution plane (incompatible rows fail with stable 400 policy codes rather than 500s).
3. **Offline simulation:** the real step executor runs the spec's `test_vectors` against synthetic secrets and an in-memory transport; no gateway is contacted. INITIATE maps to `AWAITING_CUSTOMER`; run-suite remains offline.
4. **Collision check:** gateway/rail code and version count.

`build_repair_prompt` turns the diagnostics into an AI repair prompt; `build_transcript_kit` emits the Markdown/schema kit with the closed vocabularies. `materialize_spec` re-runs verification in core (double-check rule) and in one transaction creates/reuses the gateway, a `DRAFT` `GatewayVersion` with a SHA-256 snapshot, environments, auth, settings, crypto profiles, rails/fields, flows/steps/parameters/outputs, status rules, error maps, confirmation channels, a route and an optional credential set. It encrypts supplied secrets and never marks the version live.

### 3.11 Go-live gates and credential checks

`pg-gov-exec::gateway` evaluates the **twelve gates** against persisted evidence: `MAKER_CHECKER_APPROVAL`, `SANDBOX_SCENARIO_SUITE`, `AMOUNT_PIPELINE_CONTRACT`, `REFERENCE_FORMAT_CONTRACT`, `CRYPTO_SIGNATURE_CONTRACT`, `CHANNEL_VERIFICATION_STRENGTH`, `ROLLBACK_VERSION`, `ROUTE_LIMITS_AND_PREVIEWS`, `EVIDENCE_LEVEL`, `PCI_SCOPE_REVIEW`, `CANARY_TRAFFIC_PLAN`, `ALERTS_AND_RUNBOOKS`. Gate 2 requires all 15 mock scenarios. Activation and the previous-version `SUPERSEDED` write commit with the gate decision in the checker's transaction.

`CredentialCheckService` (admin route `POST /credential-sets/:id/verify`) resolves the pinned/live version, runs a declared `CREDENTIAL_CHECK` flow when present, otherwise probes the base URL with the auth recipe, and records `VERIFIED`/`FAILING` plus `last_verified_at`. It is also called by the gateway health worker (persist = false) and lazily on first use where configured.

### 3.12 Mock gateway and sandbox pinning

`bins/core-rs/src/mock_gateway.rs` is the in-process mock and the sandbox suite runner. It implements the six engine methods plus a loopback HTTP server with six endpoints, deterministic references (`MOCK-` + SHA-256 prefix), latency/error injection, request-signature verification and the 15 scenarios:

```text
HAPPY_PATH, WRONG_OTP_RETRY_SUCCESS, EXPIRED_OTP, INSUFFICIENT_FUNDS,
CUSTOMER_LIMIT_HIT, CANCEL, CONFIRM_5XX, CONFIRM_TIMEOUT,
MALFORMED_RESPONSE, DUPLICATE_WEBHOOK, OUT_OF_ORDER_WEBHOOK,
LATE_WEBHOOK_AFTER_EXPIRY, AMOUNT_MISMATCH, THREE_DECIMAL_ROUNDING,
CROSS_ENVIRONMENT_WEBHOOK
```

The mock is used by the admin dry-run/suite routes and tests, not by the live engine path. A production `NATIVE_ADAPTER` registration is not wired.

Sandbox plane pinning (F3, extended by provider policy 2026-12-17): the executor receives the attempt's `provider_source`/`provider_environment` snapshot alongside `sandbox_plane_pinned`.

- For `EMULATED_FAKE_RAILS` (or legacy unclassified `None`), a Sandbox-plane step must target a scoped Fake Rails host (`FAKE_RAILS_ALLOWED_HOSTS`/`fake_rails_hosts` ∩ version allow-list) or it fails with `SANDBOX_TARGET_NOT_FAKE_RAILS`.
- For `OFFICIAL_PROVIDER`, the Sandbox plane requires `provider_environment = SANDBOX` (`PROVIDER_ENVIRONMENT_MISMATCH`) and a non-Fake-Rails target; such integrations use the normal HTTPS/public-address host allowlist and egress policy (no Fake Rails private-address/plain-HTTP relaxation, no `x-pg-environment` injection). An official provider targeting Fake Rails is refused (`PROVIDER_POLICY_VIOLATION`) on every plane. Unknown provider sources are refused (`PROVIDER_SOURCE_FORBIDDEN`).
- A Sandbox flow can still never call an official production provider (`provider_environment=PRODUCTION`) and a Live flow cannot call Fake Rails without the attested testing-server policy.

### 3.13 Attempt projection and pinning

The `PgFlowStore` projects `payment_attempts` into an `Attempt`, deriving:

- `ownership_mode`: `INTERNAL` for a first-party gateway, `MERCHANT_DIRECT` for a merchant-direct settlement, otherwise `PLATFORM_CLEARING`;
- `gatewayId` from the pinned gateway version;
- mismatch tolerance from the pinned route;
- fee accrual from the pinned route;
- amounts as 4-decimal `Decimal` strings.

An attempt uses its pinned version, route, credential set and commission profile, never the latest live rows. The attempt's wallet was snapshotted in schema 45 so a later wallet change cannot change the currency of a refund/chargeback.

## 4. Contracts and invariants

The status of an INITIATE step describes that step alone. Initiation returns the transitioned attempt status, and a successful OTP resend preserves that status. With deferred finalization, the owner of a verified SUBMIT always receives a phase patch, even when empty. A duplicate receives no patch and cannot finalize another request's pending claim. A SUBMIT that returns `AWAITING_CUSTOMER` with `RETRYABLE_OTP` in either the canonical error or the seeded rule substatus follows the lockout policy and preserves the challenge until its limit. The rail tests cover these distinctions across OTP, redirect, widget, push and QR flows.

1. **Pinned configuration.** The engine reads the attempt's pinned rows.
2. **Single-winner confirm.** The atomic claim is the only way to run SUBMIT.
3. **Point of no return.** `UNKNOWN`/`VERIFYING` with the flag cannot be resubmitted.
4. **Five trusted facts.** Status, reference, amount within tolerance, currency, environment.
5. **Money steps never retry.** Enforced by the step executor and the egress executor.
6. **Slot invariant.** A single-use link never commits more than its `use_count`; excess goes to `SUSPENSE`.
7. **Atomic success.** Slot commit + ledger posting + `SUCCEEDED` share one transaction.
8. **No default commission.** A missing pinned commission is an error.
9. **Closed vocabularies.** 10 phases, 6 step types, 10 auth methods, 39 transforms, 3 compute operations, 5 client actions, 14 statuses.
10. **One validated destination per call.** DNS is resolved once and pinned; private hosts are refused unless the scoped Fake Rails policy applies.
11. **Secrets are host-pinned and redacted.** No decrypted secret is logged.

## 5. Data / API / config / deployment surface

### 5.1 Engine data model

`gateways`, `gateway_versions`, `gateway_version_evidence`, `gateway_environments`, `gateway_auth`, `gateway_settings`, `credential_sets`; `rails`, `rail_fields`, `rail_routes`; `flows`, `flow_steps`, `step_parameters`, `step_outputs`, `status_rules`, `error_maps`, `crypto_profiles`, `confirmation_channels`, `widget_definitions`, `redirect_definitions`, `poll_policies`; `payment_attempts`, `payment_attempt_details`, `attempt_step_logs`, `inbound_events`, `inbound_events_v2`; `commission_profiles`, `velocity_rules`, `operator_cases`, `journal_entries`, `journal_lines`.

### 5.2 Engine routes

- Admin: `GET /gateways/ai-transcript`, `POST /gateways/spec-verify`, `POST /gateways/spec-import`; `POST /gateway-versions/:vid/{dry-run,run-suite,submit-approval}`; `POST /credential-sets/:id/verify`; `GET /gateways/:id/wire-logs`; `PATCH /gateways/:id`.
- Merchant: `POST /credential-sets/:id/verify`.
- Checkout: `POST /pay/:linkKey/initiate`, `…/confirm`, `…/resend`, `…/cancel`, `…/capture`, `…/settlement-fetch`, `…/client-event`, `GET|POST /return/:attemptToken`, `POST /inbound/...`.
- Admin inquiry: `POST /attempts/:id/inquire`.
- Worker inquiry: `ExpirySweeper`, `Poll`, `REFUND_INQUIRY`.

### 5.3 Environment

`KMS_MASTER_KEY`, optional `KMS_KEYS_JSON`, `VAULT_V2_*`; per-step timeouts; `WORKER_*` for inquiry/poll/expiry; `FAKE_RAILS_ENABLED`, `FAKE_RAILS_ALLOWED_HOSTS`, `ALLOW_FAKE_RAILS_HOSTS`, `FAKE_RAILS_ALLOW_INSECURE_HTTP`; `ALLOW_PRIVATE_OUTBOUND_HOSTS`, `ALLOW_EMPTY_OUTBOUND_HOST_ALLOWLIST`; `EXECUTION_PLANE` for sandbox pinning.

## 6. Operational usage

### 6.1 Add a declarative gateway

1. Build the spec/transcript (admin AI import or the builder).
2. `POST /gateways/spec-verify` and inspect all four layers.
3. `POST /gateways/spec-import` in `CREATE_NEW` or `NEW_VERSION`.
4. Bind secrets; `POST /credential-sets/:id/verify`.
5. Run the sandbox suite; collect the twelve go-live evidence items.
6. Submit the version for approval; a different checker activates it.
7. Route attempts pin the new version.

### 6.2 Diagnose an attempt

- `GET /internal/admin/attempts/:id` for status/substatus/context.
- `POST /internal/admin/attempts/:id/inquire` to resolve `UNKNOWN`.
- `GET /internal/admin/gateways/:id/wire-logs` for the redacted gateway exchange.
- Inspect `attempt_step_logs` for the phase/step outcome.
- Check `operator_cases` for `CONFLICT`, `LATE_SUCCESS`, `SUSPENSE_SETTLEMENT` or `UNMATCHED_STATEMENT`.
- Check the journal entry and lines for the money outcome.

### 6.3 Re-run a sandbox scenario

`POST /gateway-versions/:vid/run-suite` runs the 15 deterministic scenarios and persists evidence for gate 2. The mock never contacts a partner.

### 6.4 Sandbox payment

`EXECUTION_PLANE=SANDBOX` + attempt provider snapshot: emulated providers are pinned to scoped Fake Rails hosts; official provider sandbox integrations use the normal HTTPS/host-allowlisted destination and are refused if they target Fake Rails. Official production providers, unclassified sources and provider mismatches fail closed before the request. The inbound build path reads the same snapshot (`attempt_provider_identity`).

## 7. Status and deviations

### Implemented

- 14-status compare-and-set state machine with late success and the finalize guard.
- Ten-phase vocabulary; runtime initiate/advance/confirm/inquire/callback/refund/cancel/capture/settlement-fetch/resend.
- Single-transaction finalize seam, slot commit/SUSPENSE and AML-held escrow.
- Trusted-success facts, retryable OTP, conflicting signals, UNKNOWN resolution and inquiry.
- Six step types, all parameter places/sources/output stores, idempotency and crypto signatures.
- Ten auth methods, token refresh, SSRF/DNS pinning, redirect/size/XML limits, egress policy evaluation through `pg-provider-policy` with fail-closed attempt provider identity.
- 39 transforms and 3 compute operations with monetary-store validation.
- Vault v1/v2, canonicalisation/signing and redaction.
- Full visible-rails formula, all three routing strategies, daily caps, maintenance windows and canary health.
- Four-layer spec importer with explicit provider classification/plane filtering, transcript/repair prompt, DRAFT materialisation and offline simulator.
- Twelve go-live gates, credential checks and the 15-scenario mock.
- Sandbox-plane provider policy: emulated Fake Rails pinning through `evaluate_outbound_target`, official-provider sandbox HTTPS path, fail-closed identity and rejection of production/Fake Rails mismatches; inbound correlation/credential-binding and IPv4/IPv6 allowlists; canonical gateway status interpretation and required-output null rejection.

### Partial

- **Native adapters.** The mock adapter and types exist; production does not register one; simulator/run-suite are offline.
- **Credential probe.** A base-URL/auth-recipe probe when the version has no `CREDENTIAL_CHECK` flow proves connectivity/auth, not payment capability.
- **Refund totality.** The engine prices one refund; the governance finalizer closes cumulative partial refunds.
- **Environment fact.** A sync flow must explicitly map `environment`.
- **Tolerance persistence.** `crypto_profiles.tolerance_seconds` is persisted on the profile (migration 82, schema 53, default 300 s, range 0–86400) and returned/forwarded through the admin API/wizard contract.
- **External certification.** Official-provider sandbox and attested testing-server Live E2E are BLOCKED_EXTERNAL (no external credentials/hosts); controlled fixtures and HTTP/config policy tests pass.

### Missing / deferred

- A production native-adapter registry/invocation path.
- A universal live partner certification harness (the 20-blueprint matrix is a repository test).
- Server-side PDF rendering for reports (separate part).

### Known risks

- A `MOVES_MONEY` step with a 2xx but a missing required output is `UNKNOWN`; resolution depends on inquiry/poll/operator.
- The commit-LSN map is per core process; an `x-pg-min-lsn` read on another node may not observe it.
- Private-host relaxations are deployment-wide; the Fake Rails policy should be scoped to the Sandbox plane and allow-list.

## 8. Verification and tests

- `crates/pg-flow-engine/tests/egress_policy.rs` (11) / `gateway_contract.rs` (12) — provider policy matrix, destination evaluation and gateway status/contract cases.
- `crates/pg-guard/tests/resolver_contract.rs` — visible-route/resolver contract checks against PostgreSQL.
- `crates/pg-domain-flow/src/transition.rs` (`verifying_can_become_unknown_on_ambiguous_submit`), `crates/pg-flow-engine/src/engine.rs` (`submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying`) and `crates/pg-workers/src/poll.rs` (`held_attempts_are_not_claimed_by_poll_worker`) — UAT redesign poll/UNKNOWN fixes.
- `crates/pg-flow-engine/tests/rails.rs` — state transitions, gates, finalize, visible routes and engine scenarios.
- `step_executor.rs` — step types, HTTP/compute/render, retry boundaries, idempotency, assertions, branches.
- `adapters_egress.rs` / `adapters_db.rs` — egress/auth/SSRF and the PostgreSQL adapters.
- `golden_transforms.rs` / `transforms.rs` — 39 operations and monetary-store rejection.
- `spec_materialize.rs` — four layers, explicit classification, repair prompt and atomic DRAFT materialisation.
- `bins/core-rs/tests/evolution_e2e.rs` — capture/settlement/cancel and Evolution surfaces.
- `bins/core-rs/src/routes/checkout/{service,inbound_writes}.rs` tests — inbound correlation/binding/allowlist and provider identity.
- `crates/pg-gov-exec/src/gateway.rs` tests pin the twelve gate ids and failure reasons.

Verified 2026-12-17 campaign closure: `pg-flow-engine` lib/tests and `pg-guard` (114 lib + resolver_contract), `egress_policy`, `gateway_contract` and core checkout 127 lib tests pass; integrated fresh-PG18 + Redis workspace suite is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored). Historical baseline 2026-12-02: 5,301 passed / 3 skipped / 0 failed.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §8 engine contract, §8.2 six methods, §8.4 transforms, §9 state machine/slot, §14 go-live gates.
- `design/90-archive/superseded-architecture/Dynamic-Payment-Gateway-Management-Design-v2.md` §5 flow engine, §9 confirmation.
- `design/08-ai-onboarding/smart_ai_rail_and_voucher_onboarding_plan.md`.
- `design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md` (emulator intent only; implementation is `fake-rails-rs`).

### Code paths

- `backend-rs/crates/pg-domain-flow/src/{status,transition,phase,slots,visible_rails,guards}.rs`
- `backend-rs/crates/pg-flow-engine/src/{engine,finalize,step,transform,compute,schema,ports}.rs` and `src/adapters/**`
- `backend-rs/crates/pg-egress/src/**`
- `backend-rs/crates/pg-spec-importer/src/**`
- `backend-rs/crates/pg-crypto/src/**`
- `backend-rs/bins/core-rs/src/routes/checkout/**`, `src/mock_gateway.rs`
- `backend-rs/crates/pg-gov-exec/src/gateway.rs`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-11-03: Initial canonical core engine part written against the TypeScript tree.
- 2026-12-17: Provider snapshot-aware Sandbox flow execution: emulated Fake Rails pinning alongside official provider sandbox APIs, explicit environment/source validation, Fake Rails-target refusal and policy error codes.
- 2026-12-17 (audit remediation): `pg-flow-engine/src/policy.rs` calls `evaluate_outbound_target` for every outbound step (URL/host heuristics and injected x-pg headers removed, fail-closed attempt provider identity); inbound correlation scoped to channel gateway/version/route/provider snapshot + credential-set binding + IPv4/IPv6 allowlists; canonical gateway status (Moamalat ActionCode 09 verifying, unmatched 2xx money step UNKNOWN), required-output/path null rejection, refund amount/adjustmentId/idempotency suffix; spec importer explicit classification/plane filtering/stable 400s and golden updates; simulator INITIATE -> AWAITING_CUSTOMER; `pg-guard` resolver contract. Residuals: external live official-sandbox/attested certification BLOCKED_EXTERNAL; no live multi-host deploy or automated live-stack browser journey recorded.
- 2026-12-02: Rewritten for the Rust crates: ten phases including capture/settlement-fetch/cancel, compare-and-set transitions, one-transaction finalize seam, pg-egress SSRF/token model, 39 transforms, full visible-rails formula, spec importer v1.0/1.1, twelve gates and sandbox pinning. Resolved the stale "no CAPTURE/CANCEL executor" claims.
- 2026-12-03: fixed the egress adapter's environment comparison; `gateway_auth.env` is `TEXT` and must not be cast to the `GatewayEnvironmentType` enum, while `gateway_environments.env` must. A live seeded poll inquiry had failed with `operator does not exist: text = "GatewayEnvironmentType"`.
- 2026-12-06: scoped Fake Rails recognition when a gateway version has no host list (`allowed_hosts: None`), so an HTTP Fake Rails test endpoint is not refused as an insecure live URL. The AML `STRUCTURING` window query's amount-band predicate was also corrected: `QueryBuilder::separated(" OR ")` produced `... >= OR $n OR ...` (a PostgreSQL syntax error on every payment with structuring rules), now one parenthesized band predicate per operand; guard server errors also log SQLSTATE/constraint and the checkout route logs the refusal.

## Campaign v2 (2026-12-08)

- Flow phases hold the provider's cached `Arc<Vec<FlowStep>>` (no deep clone per phase/step;
  cancel/resend load once); `render_context_template` resolves from the root maps without cloning
  them per placeholder; the AML window stats are shared by `Arc`.
- 2026-12-23 (UAT redesign / R8): poll-race `VERIFYING → UNKNOWN` fix, held-attempt poll exclusion, initial OTP fields, Fake Rails `/rails/<gateway>` health and `/ready` proxy; renamed resolver test to `resolver_contract.rs`.
- 2026-12-28 (retryable OTP cancellation): `handle_retryable_otp` clears `point_of_no_return` when returning a definitively rejected OTP attempt to `AWAITING_CUSTOMER` (under max attempts), so manual cancel and abandoned-window cancellation remain eligible; `claim_authorizing_on` re-sets `point_of_no_return = true` atomically on the next submission.
