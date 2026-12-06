---
id: fake-rails.integration
title: Core Integration and Deployment
status: partial
confidence: high
last_verified: 2026-12-02
verified_against: system-finalization-f1-f5
code:
  - backend-rs/bins/core-rs/src/seed/**
  - backend-rs/crates/pg-egress/src/**
  - backend-rs/crates/pg-flow-engine/src/**
  - backend-rs/crates/pg-domain-flow/src/**
  - backend-rs/bins/fake-rails-rs/src/**
  - backend-rs/bins/core-rs/src/synthetic_seed/**
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/crates/pg-deploy-plan/src/**
  - backend-rs/bins/pgctl/src/**
  - checkout-front/src/utils/security/embedPolicy.ts
  - checkout-front/src/components/renderers/EmbeddedWidgetRenderer.tsx
  - scripts/deploy-localhost.sh
  - scripts/codespaces-smoke.ts
design_sources:
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#2-deployment-engine-integration-production-guardrails
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#2-3-scoped-ssrf-tls-allowlist-in-core-back-for-fake-rails
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md#7-core-back-pre-seeded-fake-gateway-blueprints-seedfakerails-ts
tests:
  - backend-rs/bins/core-rs/src/seed/**
  - backend-rs/bins/core-rs/src/synthetic_seed/**
  - backend-rs/crates/pg-flow-engine/tests/**
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/crates/pg-deploy-plan/tests/**
  - scripts/codespaces-smoke.ts
  - tests/e2e/exhaustive/full-platform-lifecycle-journeys.spec.ts
gaps:
  - Only 13 of the 20 fake descriptors have seeded core gateways.
  - Embedded widget loading is blocked by the deployed checkout CSP (`script-src 'self'`) and the seeded widget `cspAdditions` remain placeholder domains; only loopback HTTP is allowed by the renderer policy in development.
  - Statement channels exist, but no seeded flow performs `SETTLEMENT_FETCH` against the Fake Rails `/statement` route; reconciliation remains an uploaded file.
  - Inbound Fake Rails requests are not verified (see `fake-rails.protocol`); the scoped SSRF allowlist protects the outbound leg only.
  - The `x-pg-environment`, `x-pg-merchant-id` and `x-pg-credential-set-id` headers are added only when core targets a scoped Fake Rails host; a misconfigured public base URL loses the environment assertion.
  - The historical `ALLOW_FAKE_RAILS_HOSTS=true` boolean is not enforced by `pg-flow-engine`; only the Fake Rails host list and the gateway's `allowed_hosts` are checked, and the boolean name is parsed as a host list when the list variable is absent.
  - Only OTP-pull rails are proven to settle end to end (Sandbox Edfali smoke); redirect/QR/push/embedded rails need the tester actions or a hosted page and are not all covered by automated tests (GAP-080).
---

# Core Integration and Deployment

## 1. Purpose and scope

This part describes how `core-rs`, the synthetic seeder and `pgctl` connect to the Fake Rails tier:

- `core-rs seed fake-rails` rewrites gateway environments, widget definitions, webhook channel tokens and credential secrets.
- The scoped egress allowlist permits a private Fake Rails host without opening private-address SSRF generally; the Sandbox plane pins every outbound step to a Fake Rails host.
- The synthetic seeder requires Fake Rails and performs a handshake plus bulk sync.
- The deploy plan (`pg-deploy-config`/`pg-deploy-plan`) renders a Fake Rails role, systemd units, Nginx vhost, TLS material, firewall rules and optional seeding.
- The checkout frontend must be able to load the Fake Rails SDK scripts and message origins.

It does not document the emulator internals (`fake-rails.backend`), the rail protocol (`fake-rails.protocol`) or the tester portal (`fake-rails.chaos`).

## 2. Design intent (extracted and synthesized from ./design)

The integration is designed to make the platform work out of the box with the emulator:

1. Every seeded gateway environment gets a base URL of `${FAKE_RAILS_PUBLIC_BASE_URL}/rails/<gateway_code>` and an `allowed_hosts` entry for the fake host.
2. Moamalat and MPGS widget definitions load the emulator's SDK scripts.
3. Inbound-verify crypto secrets are derived from a shared seeder token, so signatures produced by the emulator verify with real cryptography and no bypassed checks.
4. `ALLOW_FAKE_RAILS_HOSTS` relaxes the private-IP guard only when the target host is in both `FAKE_RAILS_ALLOWED_HOSTS` and the gateway version's own `allowed_hosts`.
5. The deploy plan adds an optional `fake-rails` role with its own backend port, Nginx port, TLS mode, certificate SAN, firewall scope and systemd unit.
6. The synthetic seeder refuses to run unless it is a declared test server, Fake Rails is enabled, production is explicitly opted in, every gateway host is fake, and the handshake succeeds.
7. The seeder bulk-syncs historical transactions and step events so the tester portal shows the same history as the gateway.

## 3. As-built architecture

### 3.1 `core-rs seed fake-rails`

`backend-rs/bins/core-rs/src/seed/fake_rails.rs` replaces `seedFakeRails.ts`. It requires `FAKE_RAILS_SEEDER_TOKEN` and runs:

**Environments.** `update_environments` loads every gateway version/environment, preserves the existing base-url keys (or uses `api`), sets every key to `${FAKE_RAILS_PUBLIC_BASE_URL}/rails/${gateway.code}`, unions `allowed_hosts` with the fake host, extra `FAKE_RAILS_ALLOWED_HOSTS`, `127.0.0.1` and `localhost`, and sets `enabled=true`.

The base URL is also what the route-health base-URL probe GETs, so Fake Rails answers `GET /rails/<gateway>` (empty path) with a 200 health payload. Core must be allowed to reach it: `pg-deploy-plan::service_env` renders `FAKE_RAILS_ALLOWED_HOSTS` from the Fake Rails host list/base URL and, for a plain-HTTP test endpoint, `FAKE_RAILS_ALLOW_INSECURE_HTTP=true` (only when the core is a test server, the deployment is not production, or Fake Rails is explicitly allowed in production). The flow executor treats a host in `fake_rails_hosts` as a scoped Fake Rails target even when the pinned gateway version has no host list (`allowed_hosts: None` defers to the egress adapter); without that, a test deployment's HTTP Fake Rails URL was classified as a live endpoint and refused with `INSECURE_URL_BLOCKED`. Together these three changes are what let `edfali` and the other Fake Rails routes recover from `OPEN_BREAKER` and become visible to payers.

**Widgets.** `update_widgets` loads widget definitions through their route/gateway. For `moamalat` and `mpgs` it sets `script_urls = [<browser base>/sdk/...]`, `script_sri_hashes = []` and `allowed_origins = [<browser base>]`. `FAKE_RAILS_BROWSER_BASE_URL` (default `FAKE_RAILS_PUBLIC_BASE_URL`) is the browser-facing origin, so core can call the emulator on a private address while a payer's browser loads the SDK from a forwarded URL.

**Webhook channels.** `update_webhook_channels` scans `WEBHOOK` confirmation channels and assigns `pathToken = ${code}-webhook` to the first channel per gateway code. It does not change the channel's verification method, signature header, source-IP allowlist or crypto profile.

**Credential secrets.** `update_credential_secrets` derives:

```text
hex(HMAC-SHA256(seeder_token, "fake-rails:<gatewayCode>:<purpose>"))
```

where purpose is `webhook` when a matching crypto profile is `INBOUND_VERIFY`, otherwise `sign`. The value is sealed with the Vault under `credential-set` (`SEED_PLAINTEXT_SECRETS=true` writes a plain local entry), the entry is marked secret and the set `VERIFIED`.

**Demo credential manifest.** A freshly seeded `PLATFORM` credential set has no entries (real secrets are only written through the credential API), so the emulator would fail the first authenticated step with `API_KEY credential is missing`. When a `PLATFORM` set with `VERIFIED`/`UNTESTED` status is empty, the seeder creates `apiKey`, `token`, `username`, `password`, `secret`, `clientId`, `clientSecret` plus one entry per distinct crypto-profile `secretKeyRef`. The emulator never checks the values, so this is sufficient for the test tier. `MUTUAL_TLS` sets stay empty (the manifest cannot invent a client certificate); sets with entries are not rewritten except for crypto-profile secrets.

**Environment mode and plane.** `server.environment_mode` becomes `{mode:"TEST_SANDBOX"}` for the synthetic seeder's gate. An explicitly sandbox database is stamped `SANDBOX`; a Live development database is allowed to run Fake Rails only with `PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE=true`. The seeder prints environment/widget/channel/credential counts and never logs the token, ciphertext or derived values.

### 3.2 Seeded gateway count

`backend-rs/bins/core-rs/src/seed/data/blueprints.json` contains 7 blueprints and 13 gateway codes:

`edfali`, `sadad`, `moamalat`, `cbl_lypay`, `mypay`, `tlync`, `mobicash`, `onepay`, `yussor`, `sahara`, `mpgs`, `evo_pay`, `neompay`.

The fake descriptor catalogue has 20 rails. Seven descriptors have no core gateway blueprint:

- `dpay`
- `plutu`
- `masrefy`
- `hawelli`
- `gpay_libya`
- `numo_pay`
- `libyana`

The two historical URL-code mismatches (`cbl_lypay`/`ly_pay` and `evo_pay`/`evopay`) are resolved by the emulator accepting both codes, so the 13 seeded gateways can call their URLs. The remaining seven simply have no seeded core gateway.

### 3.3 Scoped SSRF and Sandbox pinning

`pg-flow-engine::StepExecutor` resolves the target host and calls `is_fake_rails_host(host)`: the normalized hostname must be in `StepExecutorOptions.fake_rails_hosts` **and** in the gateway version's `allowed_hosts`. The runtime builds `fake_rails_hosts` from `FAKE_RAILS_ALLOWED_HOSTS`; if that variable is unset it falls back to `ALLOW_FAKE_RAILS_HOSTS` and parses its value as a comma-separated host list (a parity defect: the historical name is a boolean). The flow executor does not consult the boolean gate; the merchant credential-test path (`merchant/account_writes.rs`) still requires `ALLOW_FAKE_RAILS_HOSTS=true`.

When it is a Fake Rails host:

- `require_https` is disabled and `allow_private_hosts` is enabled for that target only;
- `x-pg-environment` (`LIVE`/`SANDBOX`), `x-pg-merchant-id` and `x-pg-credential-set-id` are added from the attempt context;
- the emulator prefers `x-pg-environment` over the body `env`, so a Live attempt is stored and echoed as `LIVE` and the webhook uses the `/live` inbound path.

For every other host the general egress policy applies. `pg-egress` still rejects metadata addresses, redirects, userinfo, fragments, CRLF and path traversal; a plain-HTTP target must be the scoped Fake Rails host.

On the Sandbox plane `sandbox_plane_pinned=true`: any outbound HTTP step whose host is not a scoped Fake Rails host fails with `SANDBOX_TARGET_NOT_FAKE_RAILS`. This prevents a Sandbox attempt from calling a live bank.

The scoped tests cover the Sandbox refusal (`SANDBOX_TARGET_NOT_FAKE_RAILS`) and the scoped header injection in `pg-flow-engine/tests/step_executor.rs`; `pg-egress` covers metadata/redirect/userinfo/traversal refusals. The retired TypeScript `fake-rails-allowlist.test.ts` no longer exists.

### 3.4 Synthetic seeder integration

`src/synthetic_seed/safety.rs` enforces five gates:

1. `IS_TEST_SERVER=true`;
2. `FAKE_RAILS_ENABLED=true` and `FAKE_RAILS_PUBLIC_BASE_URL`;
3. production requires `FAKE_RAILS_ALLOW_IN_PRODUCTION=true`;
4. `FAKE_RAILS_ALLOWED_HOSTS` is non-empty, at least one gateway is seeded, and every gateway environment URL points at an allowed fake host (not an external/metadata address);
5. `POST /portal-api/internal/seeder-handshake` succeeds with the seeder token.

`src/synthetic_seed/sync.rs` posts transactions and step events to `/portal-api/internal/bulk-seed` with `x-fake-rails-seeder-token` (or signature). The emulator inserts batches in one transaction and broadcasts `seeder.bulk`. The gate still does not inspect `DATABASE_URL`/host names (the TypeScript gap is preserved).

### 3.5 Deployment plan

`pg-deploy-config` defines `services.fake_rails`:

| Key | Meaning |
| :--- | :--- |
| `enabled` / `impl` | Deploy the role (`rs`; `ts`/`both` are historical). |
| `port` / `nginx_port` | Backend (4104) and portal (8444) ports. |
| `replicas` / `workers` | Instances per host; worker list unused. |
| `allow_in_production` | Required even outside production because the emulator must never be exposed by a production deployment. |
| `public_host` / `remote_dir` / `ssl` / `ssl_mode` | Vhost identity, release path and TLS. |
| `public_base_url` | Rewritten into gateway base URLs. |
| `allowed_cidrs` / `allowed_hosts` | Firewall and SSRF/host-header contract. |
| `admin_user` / `admin_password` / `jwt_secret` / `seeder_token` / `control_token` | Tester/seeder/control credentials (secret references). |
| `ssh_*` / `private_ip` | Legacy single-host access/SAN fields. |

Validation refuses a disabled-but-required Fake Rails role when the Sandbox plane or the synthetic seeder is enabled, a production deploy without `allow_in_production`, an unsafe `remote_dir`, port collisions and a certbot vhost without `public_host`.

`pg-deploy-plan::plan_fake_rails` emits:

- `pg-fake-rails-back` (systemd, user `pgfakerails`, writable `/var/lib/pg-fake-rails`, port 4104);
- `pg-fake-rails-nginx` (Nginx vhost on 8444, proxy to the backend, static SPA root);
- PKI material for the Fake Rails host/domain and localhost;
- firewall rules for the backend port from local Nginx and the portal port from the management/LAN allowlist (core and the portals reach the emulator through its public base URL);
- optional blueprint seeding after the core migration/seed.

`pg-deploy-plan::systemd` gives the unit the internal CA plus the `FAKE_RAILS_JWT_SECRET` and `FAKE_RAILS_SEEDER_TOKEN` systemd credentials, the SQLite writable directory and no database URL; the tester password and control token are delivered through the deploy secret store/`pgctl local up` environment (`fake_rails_*` credential mappings).

The Nginx vhost proxies `/rails/`, `/portal-api/` (with a dedicated unbuffered SSE location), `/sdk/` and `/health` to the backend and serves the SPA for `/hosted/*`; `/control/*` is not exposed on the public vhost. A co-located core reaches it on loopback; with a remote Fake Rails host the deployment adds a separate internal-TLS `fake-rails-control` vhost (`nginx_port + 1`, `ssl_verify_client on`) that proxies only `/control/` and is source-restricted to the core hosts, and the core presents the `fake-rails-client` leaf. Its CSP is `script-src 'self'`; `frame-ancestors` lists the merchant/checkout public origins (plus loopback).

### 3.6 Embedded widget, CSP and SRI

The embedded flow is only fully usable in a development setup:

1. `checkout-front/src/utils/security/embedPolicy.ts` now treats a loopback HTTP origin (`http://127.0.0.1:*` / `http://localhost:*`) as a valid script/iframe origin, and SRI is optional for that loopback origin. A forwarded HTTPS Codespace origin is still not in the allow-list.
2. The deployed checkout Nginx vhost still sets `Content-Security-Policy ... script-src 'self' ...`; it does not include the Fake Rails origin. Loading the SDK from Fake Rails in a deployed vhost is therefore blocked even when the renderer would accept it.
3. The seeded widget `cspAdditions` remain placeholder domains (`frame-src https://*.moamalat.example.ly` / `https://*.mpgs.example.ly`); `core-rs seed fake-rails` does not rewrite them.
4. The seeder writes `script_sri_hashes = []`, so the renderer cannot apply an integrity hash (it does not require one for loopback).

The redirect flow is unaffected because it uses browser navigation to the hosted URL, subject to the checkout redirect allow-list.

### 3.7 Webhook and callback integration

- **Path fixed.** The emulator's default URL is `{CORE_INBOUND_BASE_URL}/{gateway}/{env}/{gateway}-webhook`, matching `POST /api/v1/inbound/:gateway/:env/:pathToken`.
- **Token rewritten.** `core-rs seed fake-rails` assigns `${code}-webhook` to the first webhook channel per gateway; blueprint tokens that differed are overwritten, so the default matches.
- **No fake-side verification.** The emulator signs outbound webhooks but never verifies core-originated requests (core verifies Fake Rails signatures/callbacks on the inbound leg).
- **Credential coverage.** Empty platform sets get the demo manifest; MUTUAL_TLS gateways remain unconfigured; a set with different key shapes is not rewritten except for crypto-profile secrets.
- **Crypto-profile profile.** The emulator has six explicit webhook profiles plus a generic HMAC fallback. `evo_pay`'s blueprint declares RSA-SHA256; the emulator uses the generic HMAC profile for `evo_pay` (a documented mismatch).
- **Statements.** Statement channel rows are seeded (`<code>-statement`), but no seeded flow performs `SETTLEMENT_FETCH`; `/statement` is not consumed automatically.

### 3.8 Local and Codespaces paths

- `scripts/deploy-localhost.sh` builds the Rust binaries, runs `core-rs seed base` + `core-rs seed fake-rails`, starts the stack via `pgctl local up --profile full`, and starts the four portal previews (Fake Rails tester on 5104). It generates local secrets (including Fake Rails/control tokens) in `.local/secrets.env`.
- `scripts/codespaces-start.sh` starts the same Rust stack through `pgctl`; `scripts/codespaces-smoke.ts` performs a real Edfali initiate → OTP confirm → merchant-visible `SUCCEEDED` flow on the Sandbox plane with a wrong-OTP negative control.
- The Codespaces browser origin for the Fake Rails SDK is not allow-listed by the checkout renderer unless it is loopback; OTP/redirect rails are unaffected.

## 4. Contracts and invariants

1. **The Fake Rails relaxation is two-listed.** The host must be in the resolved `fake_rails_hosts` list and in the gateway version's `allowed_hosts`; the historical `ALLOW_FAKE_RAILS_HOSTS=true` boolean is not required by the flow executor (and is parsed as a host list only when the list variable is absent).
2. **The fake host never becomes a general private-address exception.** Metadata and unrelated private ranges remain blocked.
3. **Derived secrets must match on both sides.** Both implementations hash `fake-rails:<gatewayCode>:<purpose>` with the seeder token.
4. **Seeded environments are enabled and point only at the fake base URL.** The pass overwrites every existing base-url key.
5. **The synthetic seeder cannot run against real gateways.** Gate 4 rejects any non-fake host.
6. **Deployment production mode requires an explicit opt-in at both config and process level.**
7. **A Sandbox attempt may only call a scoped Fake Rails host** (`SANDBOX_TARGET_NOT_FAKE_RAILS` otherwise).
8. **The Fake Rails host exposes only its portal/Nginx port.** The backend port stays loopback.

## 5. Data / API / config / deployment surface

- Core seeding: `backend-rs/bins/core-rs/src/seed/{fake_rails,blueprints}.rs` and `seed/data/blueprints.json`.
- Core URL validation: `crates/pg-egress/**`, `crates/pg-flow-engine/src/step.rs`, `crates/pg-domain-flow/src/phase.rs`.
- Core seeder gate/sync: `bins/core-rs/src/synthetic_seed/{safety,sync}.rs`.
- Deploy config/plan: `crates/pg-deploy-config/src/{model,validate}.rs`, `crates/pg-deploy-plan/src/{plan,systemd,nginx,firewall}.rs`, `bins/pgctl/src/**`.
- Checkout renderer: `checkout-front/src/utils/security/embedPolicy.ts`, `checkout-front/src/components/renderers/EmbeddedWidgetRenderer.tsx`.
- Local stack: `scripts/deploy-localhost.sh`, `scripts/codespaces-start.sh`, `scripts/codespaces-smoke.ts`.

## 6. Operational usage

```bash
# Seed the fake gateway catalog in core
cd backend-rs
FAKE_RAILS_PUBLIC_BASE_URL=http://127.0.0.1:8444 \
FAKE_RAILS_SEEDER_TOKEN='0123456789abcdef0123456789abcdef' \
FAKE_RAILS_ALLOWED_HOSTS=127.0.0.1,localhost \
cargo run -p core-rs -- seed fake-rails

# Run the scoped allowlist / egress tests
cargo test -p pg-flow-engine
cargo test -p pg-egress

# Print the desired-state plan (includes the fake-rails service and vhost)
cargo run -p pgctl -- plan --file pgctl.toml

# Plan the Nginx tier (fake-rails vhost)
cargo run -p pgctl -- provision plan --file pgctl.toml --target nginx
```

- If the seeded base URL is wrong, rerun `core-rs seed fake-rails`; it overwrites existing keys.
- If core cannot reach Fake Rails, check `ALLOW_FAKE_RAILS_HOSTS`, both host lists and the gateway environment's `allowed_hosts`.
- If the embedded widget does not load, inspect the checkout CSP, the renderer allow-list and `cspAdditions` before debugging the emulator.
- If the seeder blocks, read the gate name in the error; each gate has a stable `SEEDER_BLOCKED_*` prefix.

## 7. Status and deviations

### Implemented

- `core-rs seed fake-rails` updates environments, widget URLs, webhook tokens and credential secrets, and creates the demo credential manifest on empty platform sets.
- Fake Rails recognises `invoice_no`/`merchantRef` as reference keys and echoes `env`/`environment`, which core's trusted-success check requires.
- `scripts/codespaces-smoke.ts` performs a real Edfali OTP flow on the Sandbox plane, plus a wrong-OTP negative control.
- Deterministic HMAC secret derivation shared by both sides.
- Scoped SSRF allowlist with tests and Sandbox-plane pinning.
- Five synthetic-seeder safety gates and bulk sync.
- Deploy config validation, systemd/Nginx planning, PKI/firewall/portal ports and optional seeding.
- Local all-in-one script that seeds and starts the emulator.

### Partial

- Thirteen seeded core gateways versus twenty fake descriptors.
- Embedded widget blocked by the deployed checkout CSP/renderer origin policy.
- Webhook token/path are fixed but only for the first channel per gateway; inbound Fake Rails requests are unverified.
- Credential coverage: demo manifest on empty sets only; MUTUAL_TLS gateways unconfigured.
- Only OTP-pull rails are proven to settle end to end; several redirect/QR/push/embedded rails need tester/hosted actions (GAP-080).
- Statement channels are not connected to a fetch flow.

### Missing / deferred

- Core blueprints for the seven unseeded fake rails.
- Automatic reconciliation pull from `/rails/:gateway/statement`.
- SRI generation/propagation for fake SDK scripts.
- A deployment smoke test for every rail and the webhook leg (the OTP-pull confirm leg is covered).
- TLS trust verification of the Fake Rails certificate from core in the local script.

### Known risks

- **Security:** `ALLOW_FAKE_RAILS_HOSTS=true` plus a broad `FAKE_RAILS_ALLOWED_HOSTS` weakens SSRF protection for every gateway that also lists the host. Keep the list to the fake host only.
- **Deployment:** the example uses HTTP for the public base URL; enabling HTTPS requires certificate trust in core and a browser origin in the renderer allow-list.
- **Correctness:** the seeded `cspAdditions` are placeholders; an embedded widget in a deployed stack fails before the emulator is reached.

## 8. Verification and tests

- `backend-rs/bins/core-rs/src/seed/fake_rails.rs` in-file tests: secret derivation parity, base-URL/trailing-slash rules, allowed-host dedupe, environment mode/plane stamp, summary redaction.
- `src/synthetic_seed/safety.rs` tests and `synthetic_seed/db_tests.rs`: all five gates, handshake failure, timeline audit (DB-gated).
- `pg-flow-engine/tests/step_executor.rs`: scoped Fake Rails host detection, `SANDBOX_TARGET_NOT_FAKE_RAILS`, environment/merchant/credential headers, private-host relaxation only for Fake Rails.
- `pg-egress` tests: metadata/redirect/userinfo/traversal refusals and the pinned/allowlisted path.
- `pg-deploy-config`/`pg-deploy-plan` tests: Fake Rails enable/validation, credential environment keys, port collisions, systemd/writable path, Nginx frame-ancestors and firewall rules, sandbox dependency on `pg-fake-rails-back`.
- `tests/e2e/exhaustive/full-platform-lifecycle-journeys.spec.ts` (live only): portal/backend health and Fake Rails scenario guard.
- `scripts/codespaces-smoke.ts` (live stack): Edfali initiate → OTP → `SUCCEEDED` and wrong-OTP negative control.
- No unit test for the embedded widget loading under the checkout CSP; no automated statement-fetch test.

## 9. Source references

### Design sections

- `design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md` section 2, 2.3 and 2.4.
- `design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md` section 7.

### Code paths

- `backend-rs/bins/core-rs/src/seed/fake_rails.rs`, `seed/blueprints.rs`, `seed/data/blueprints.json`
- `backend-rs/crates/pg-flow-engine/src/step.rs`, `crates/pg-egress/src/**`
- `backend-rs/bins/core-rs/src/synthetic_seed/{safety,sync}.rs`
- `backend-rs/crates/pg-deploy-config/src/{model,validate}.rs`
- `backend-rs/crates/pg-deploy-plan/src/{plan,systemd,nginx,firewall}.rs`
- `backend-rs/bins/pgctl/src/**`
- `checkout-front/src/utils/security/embedPolicy.ts`, `checkout-front/src/components/renderers/EmbeddedWidgetRenderer.tsx`
- `scripts/deploy-localhost.sh`, `scripts/codespaces-start.sh`, `scripts/codespaces-smoke.ts`

### Generated appendices

- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-11-03: initial canonical part (TypeScript `seedFakeRails.ts` + `deploy/`).
- 2026-11-26: browser base URL, Live environment header, demo credential manifest, Codespaces smoke.
- 2026-12-02: rewritten for `core-rs seed fake-rails` and `pgctl` deployment; route-key and webhook-path gaps closed; Sandbox host pinning, embedded-widget CSP block and remaining gateway/statement gaps recorded.
- 2026-12-06: the core egress now receives the Fake Rails host allowlist and the HTTP opt-in from `pg-deploy-plan::service_env`; Fake Rails answers the base-URL probe with 200; and the flow executor recognises a `fake_rails_hosts` member when the gateway version has no host list. This is the route-recovery path on a plain-HTTP Fake Rails test deployment.
