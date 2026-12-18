---
id: deploy.codespaces
title: GitHub Codespaces and One-Command Local Launcher
status: partial
confidence: high
last_verified: 2026-12-17
verified_against: fake-rails-sandbox-audit-closure-2026-12-17
code:
  - .devcontainer/devcontainer.json
  - .devcontainer/docker-compose.yml
  - .devcontainer/Dockerfile
  - .devcontainer/post-create.sh
  - .gitattributes
  - scripts/codespaces-start.sh
  - scripts/codespaces-smoke.ts
  - scripts/deploy-localhost.sh
  - backend-rs/bins/pgctl/src/commands_local.rs
  - backend-rs/bins/pgctl/src/pki/commands.rs
  - backend-rs/bins/core-rs/src/migrate
  - backend-rs/bins/core-rs/src/seed
  - backend-rs/bins/core-rs/src/seed/sandbox_providers.rs
  - backend-rs/bins/core-rs/src/seed/data/emulator/**
  - backend-rs/bins/fake-rails-rs/migrations/postgres/0001_init.sql
  - backend-rs/bins/core-rs/src/cli/admin.rs
  - backend-rs/pgctl.dev.toml.example
  - .github/workflows/ci.yml
design_sources:
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md
  - design/14-rust-port/07_deploy_engine_v2.md
tests:
  - scripts/codespaces-smoke.ts
  - backend-rs/bins/pgctl/src/commands_local.rs
  - backend-rs/bins/core-rs/tests/**
  - .github/workflows/ci.yml
  - tests/unit/codespaces-workflow.test.ts
  - tests/unit/sandbox-provider-seed-wiring.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
gaps:
  - Both launchers create/migrate the Sandbox database and the dedicated Fake Rails PostgreSQL 18 database, configure KMS/attestation/Fake Rails provider credentials, seed `seed base` on both planes and run `seed sandbox-providers` (20 emulator families, independent control-API-issued credentials sealed in the Vault) against the Sandbox database only; retired `PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE`/`x-pg-environment` shortcuts are removed and a Live attested testing server needs real non-production scope.
  - "The dev container (image build, compose services, port forwarding) is statically validated in CI; it has not been exercised inside a real GitHub Codespace by the authors of this part (TRACKER GAP-079)."
  - "The 20 provider families are seeded into Sandbox by `seed sandbox-providers`, but only the Edfali/Sadad OTP-pull rails have a recorded end-to-end local smoke payment; other rails' full business journeys and a live-stack browser run are unrecorded (GAP-080/live certification BLOCKED_EXTERNAL)."
  - "The launcher supervises plain child processes through `pgctl local up`; it is not a production process manager and does not restart a crashed service."
  - "The default `merchant-demo` profile does not start the object-storage vault; object-storage operations there fail closed. The `full` profile starts it when the document enables it (TRACKER GAP-083 narrowed)."
  - "Docker is required for the devcontainer; the launcher itself only needs PostgreSQL 18, Rust, Bun and OpenSSL."
---

# GitHub Codespaces and One-Command Local Launcher

## 1. Purpose and scope

This part documents the **development / demonstration** environment that lets a contributor open the repository in GitHub Codespaces (or any Linux/macOS/WSL host with PostgreSQL 18, the Rust toolchain, Bun and OpenSSL) and start a working Rust stack with **one command**:

```bash
./scripts/codespaces-start.sh            # default profile: merchant-demo
```

It is not a deployment path. Nothing is published outside the machine; production and multi-host deployment remain `pgctl` (`deploy.topology`, `deploy.pipeline`). `scripts/deploy-localhost.sh` is the equivalent for a workstation (Rust binaries, `pgctl local up --profile full`, portal previews).

The launcher exists because Codespaces has no systemd, reaches every portal through *forwarded* URLs and cannot run the production systemd units. It builds the Rust binaries, runs the same `core-rs`/`pgctl` commands, and supervises `pgctl local up` instead of systemd.

## 2. Design intent

- **One clear command.** Idempotent: a second run reuses the database, secrets, certificates, releases and portal builds and only starts what is not running.
- **Nothing drops the database by default.** Seeds are individually guarded; the only destructive command is `reset-db --yes-delete-dev-database`.
- **No hard-coded secrets.** `KMS_MASTER_KEY`, `OBJECT_STORAGE_KEK_KEYRING`, the development password, the Fake Rails admin password/JWT/seed/control tokens are generated with `openssl rand` into `.local/codespaces/secrets.env` (0600, git-ignored). The password satisfies the `core-rs admin dev-users` policy.
- **Security posture unchanged.** mTLS (TLS 1.3, one client CN per namespace) stays enforced; core, the sandbox core, PostgreSQL and Redis are never forwarded; every service binds loopback; edges never receive `DATABASE_URL` or `KMS_MASTER_KEY`.

## 3. As-built architecture

### 3.1 Dev container (`.devcontainer/`)

| File | Role |
| :--- | :--- |
| `devcontainer.json` | Compose-based container, Node 22 + Rust 1.100.1 features, 4 CPU / 8 GB `hostRequirements`, `forwardPorts` 5101-5104 and 4102, `postCreateCommand`. |
| `docker-compose.yml` | `app` (workspace), `db` (`postgres:18`, named volume), `redis` (`redis:7`). `db` and `redis` publish no ports; trust auth is reachable only from `app` on the private network. |
| `Dockerfile` | `devcontainers/base:ubuntu-24.04` + `postgresql-client`, `redis-tools`, `openssl`, `curl`, `jq`, `unzip`, Bun (pinned, tested with 1.4.2; the launcher uses the host toolchain's Bun for portals). |
| `post-create.sh` | Waits for PostgreSQL, creates `payment_gateway_monolith`, `_test` and `_sandbox`, installs the JS workspaces with frozen lockfiles, builds `core-rs` + `pgctl`, migrates the **test** database, runs `pgctl pki dev`, copies portal `.env.example` files. It starts nothing and seeds nothing. |

The compose environment points `POSTGRES_TEST_DATABASE_URL`, `STORAGE_TEST_DATABASE_URL` and `EXHAUSTIVE_DATABASE_URL` at the isolated test database, so a Rust test run never touches the launcher's development database.

### 3.2 Launcher (`scripts/codespaces-start.sh`)

Commands: `start [core|merchant-demo|full] [--detach] [--rebuild]`, `stop`, `status`, `urls`, `credentials`, `logs <service>`, `smoke`, `reset-db --yes-delete-dev-database`.

`--detach` is what non-interactive callers (CI) use: `pgctl local up` is a foreground supervisor that only returns on Ctrl-C/SIGTERM, so the launcher starts it with `nohup`, records its pid in `.local/codespaces/pids/pgctl-local-up.pid`, waits up to `CODESPACES_READY_TIMEOUT` seconds (default 180) for core's mTLS `/health`, and returns. `stop` sends SIGTERM to that supervisor first (it stops its children), then runs `pgctl local down` for leftovers and stops the portals.

| Profile | Services |
| :--- | :--- |
| `core` | `core-rs` |
| `merchant-demo` (default) | `core-rs`, `core-sandbox`, `fake-rails-rs`, `merchant-edge`, `checkout-edge`, merchant/checkout/Fake Rails portals |
| `full` | `merchant-demo` + `admin-edge` + admin portal + the object-storage vault (and the backup daemon when `[services.backup].enabled` is true) |

Start sequence:

1. tool check, secrets (`init_secrets`), database names validated and created;
2. `cargo build -p core-rs -p pgctl -p admin-edge -p merchant-edge -p checkout-edge -p fake-rails-rs -p object-storage-daemon-rs` when a binary is missing or `--rebuild`;
3. PostgreSQL 18 readiness gate;
4. `pgctl pki dev --dir .local/certs` when the core leaf is missing;
5. `core-rs migrate deploy` on the Live and Sandbox databases (the Sandbox URL carries the plane option);
6. guarded `MTLS_REQUIRED=false core-rs seed base` on both databases, `MTLS_REQUIRED=false core-rs admin dev-users` with the development password (`DEV_MERCHANT_UNSCOPED=true` for the unrestricted demo merchant), and `MTLS_REQUIRED=false DATABASE_URL=$SANDBOX_DATABASE_URL EXECUTION_PLANE=SANDBOX core-rs seed sandbox-providers` against the Sandbox database; the one-shot CLIs must not require the service mTLS listener variables; the generated `KMS_KEYS_JSON` ring carries the `credential-set` key the base seeder encrypts with;
7. portal `bun install`/`bun run build` (only when `dist` is missing or `--rebuild`), then `vite preview` per portal with the proxy target;
8. `pgctl local up --profile <profile> --config .local/codespaces/pgctl.toml` with `PGCTL_SECRETS_FILE=.local/codespaces/secrets.env`; with `--detach` the supervisor runs in the background (log `.local/codespaces/logs/pgctl-local-up.log`) and the launcher returns once core answers its mTLS health endpoint.

**Ports** (schema defaults): core 4000, sandbox core 4005, admin-edge 4101, merchant-edge 4102, checkout-edge 4103, Fake Rails 4104, portals 5101-5104 (preview).

**Portals reach their edge through the Vite preview proxy.** Production builds call a relative `/api`; `vite preview` proxies it to the edge, so the browser only talks to the portal's forwarded origin: no CORS, no cross-origin cookies, and edge ports need no forwarding. Vite blocks unknown `Host` headers, so each portal is started with its forwarded host through the existing allowed-hosts hook.

**Forwarded URLs.** `https://${CODESPACE_NAME}-<port>.${GITHUB_CODESPACES_PORT_FORWARDING_DOMAIN}` inside Codespaces; `http://127.0.0.1:<port>` elsewhere.

### 3.3 `pgctl local up`

The launcher delegates supervision to `pgctl local up` (`commands_local.rs`):

- renders `/etc/pg`-style `config.env` for each planned Rust service into a private per-run state directory (`.local/pgctl` by default), resolving every `secret:<name>` through `pgctl secrets`;
- only starts services whose `impl = "rs"` and whose planned host is loopback;
- preflights the listeners and never kills an unknown process;
- starts in dependency order, waits for each listener (default 60 s), records pids and logs and supervises them; on Ctrl-C, SIGTERM or SIGHUP it stops every child in reverse order;
- trusts a pid file only when the process command line matches the recorded binary, so a recycled pid is cleaned without being signalled;
- a second `up` for a running profile reports the running services and exits 0.

`pgctl local status` prints the loopback listener table with the supervised pid state; `pgctl local smoke` fails on a down listener; `pgctl local down` stops everything it started.

### 3.4 Sandbox plane

Fake Rails runs on its dedicated PostgreSQL 18 database created/migrated by the launcher (`fake-rails-rs db migrate`) with provider-auth/control/KMS/attestation configuration; the emulator and Sandbox core keep separate credentials/pools. Fake Rails still plane-qualifies rows (`env`/`x-pg-environment`); the core sends the attempt plane on every Fake-Rails-targeted request and the emulator echoes it in success/inquiry bodies, so a Live attempt on an attested testing server would settle while production Live refuses emulated providers.

The `merchant-demo` and `full` profiles start a second `core-rs` (`EXECUTION_PLANE=SANDBOX`, port 4005) on `<DB_NAME>_sandbox`, migrated with `?options=-c app.execution_plane=SANDBOX` (otherwise the plane stamp says LIVE), and give the edges `SANDBOX_CORE_BACK_URL`. The Live core runs with the removed development-only plane escape (the fence is unconditional; the local Live core receives no Fake Rails environment, and emulated providers live in Sandbox). `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED` stays true only for the plane-scoped vault when `full`/object-storage is enabled; a plane-scoped sweep never touches another plane's namespace and Sandbox admin vault-maintenance routes are refused.

### 3.5 Fake Rails wiring

- The Sandbox core reaches the emulator at `http://127.0.0.1:4104`; the payer's browser uses the forwarded Fake Rails *portal* origin (`FAKE_RAILS_BROWSER_BASE_URL`), because hosted redirect pages live in the portal.
- `core-rs seed sandbox-providers` (alias `seed fake-rails`) provisions the 20 emulator provider families in the Sandbox database only: gateways/flows/routes/channels with explicit `EMULATED_FAKE_RAILS`/`EMULATOR` classification, base URLs/widgets pointed at Fake Rails, independent provider credentials issued through the Fake Rails control API, verified and sealed in the Vault. `seed base` seeds reference data without blueprints/credential sets. Both launchers target the Sandbox database for this step; KMS/attestation material is supplied to the seeder.
- `FAKE_RAILS_CONTROL_TOKEN` and provider credentials are generated/shared by the Sandbox core and `fake-rails-rs` (the control plane requires a token in production mode).

## 4. Contracts and invariants

- `scripts/deploy-localhost.sh` refuses `NODE_ENV=production` unless `LOCAL_TARGET=1`; the Codespaces launcher is development-only by construction (loopback, generated secrets).
- Before starting, every port in the chosen profile is checked; a foreign listener stops the run with a clear message instead of an `EADDRINUSE` crash after seeding.
- `--detach` only returns when `https://127.0.0.1:<core port>/health` answers 200 with the generated client certificate; a supervisor that exits early or a core that never becomes ready fails the command with the supervisor log path. A detached supervisor is recognised (and only then signalled) by both its pid file and a `pgctl local up` command line, so a recycled pid is never killed.
- A pid file is trusted only while the process runs in that service's workspace directory (or matches its binary), so a recycled pid is never signalled.
- Service logs live under `.local/codespaces/logs/`; pids under `.local/codespaces/pids/`.
- Changing key material after seeding is refused: `.local/codespaces/kms.fingerprint` records the key identity, and a database with data but no matching key stops the launcher with instructions to restore the secrets or reset.
- `reset-db --yes-delete-dev-database` refuses `*_test` databases (including the sandbox database) and removes the matching object-storage/Fake Rails state.
- `.gitattributes` forces LF for `*.sh`, `.devcontainer/**` and `project-design/**` so a Windows checkout does not break the scripts or the design generator.

## 5. Data / API / config / deployment surface

| Variable | Used by | Meaning |
| :--- | :--- | :--- |
| `DB_HOST`, `DB_PORT`, `DB_USER`, `DB_PASSWORD`, `DB_NAME` | launcher | PostgreSQL connection (compose: `db:5432`, trust auth). |
| `SANDBOX_DB_NAME` | launcher | Sandbox database (default `<DB_NAME>_sandbox`). |
| `CODESPACES_SECRETS_FILE` / `LOCAL_SECRETS_FILE` | launcher / deploy-localhost | Secret store override. |
| `PGCTL_CONFIG` | launcher | Generated `pgctl.toml` (default `.local/codespaces/pgctl.toml`, copied from `backend-rs/pgctl.dev.toml.example`). |
| `CODESPACES_READY_TIMEOUT` | launcher (`--detach`) | Seconds the detached start waits for core's mTLS `/health` before failing (default 180). |
| `PGCTL_SECRETS_FILE` | `pgctl local up` | Resolves `secret:<name>`; set to the launcher's `secrets.env`. |
| `PGCTL_LOCAL_BIN_DIR`, `PGCTL_LOCAL_STATE_DIR`, `PGCTL_LOCAL_READY_TIMEOUT_MS`, `PGCTL_LOCAL_STOP_TIMEOUT_MS` | `pgctl local` | Binary/state roots and timeouts. |
| `REDIS_URL` | core | Optional cache/velocity store (compose sets `redis://redis:6379`). |
| `FAKE_RAILS_BROWSER_BASE_URL` | `core-rs seed sandbox-providers` | Browser-reachable origin for SDK script URLs. |
| `DEV_MERCHANT_UNSCOPED` | `core-rs admin dev-users` | `true` leaves the dev merchant unrestricted (all applications). |

Forwarded ports (private by default): 5102 merchant portal, 5103 checkout, 5104 Fake Rails portal, 4102 merchant API (`pg_live_`/`pg_test_` tokens), 5101 admin portal (`full` only). Port visibility is set from the Ports tab, not `devcontainer.json`.

## 6. Operational usage

```bash
./scripts/codespaces-start.sh               # start (merchant-demo)
./scripts/codespaces-start.sh start full    # admin + every portal
./scripts/codespaces-start.sh start core --detach  # background start (CI, non-interactive)
./scripts/codespaces-start.sh smoke         # 17 real HTTP checks incl. mTLS and a Sandbox payment
./scripts/codespaces-start.sh credentials   # development logins
./scripts/codespaces-start.sh stop
./scripts/codespaces-start.sh reset-db --yes-delete-dev-database
```

The smoke test (`scripts/codespaces-smoke.ts`) checks edge/daemon health, the three portal listeners, the portal→edge proxy, mTLS refusal without a client certificate, unauthenticated and invalid-token refusal, merchant login, Sandbox demo data, a `sbx_` link, the payer page with the Edfali rail, a full OTP payment reaching `SUCCEEDED`, the merchant seeing it and a wrong OTP not completing.

Codespaces stop after inactivity: processes die, the PostgreSQL volume and `.local/` survive; run the start command again. Deleting the Codespace deletes both.

CI (`codespaces` job) validates shell syntax, parses `devcontainer.json` and the compose file, boots the `core` profile **detached** against a PostgreSQL 18 service, proves `core-rs` rejects a client without a certificate and accepts a generated client certificate, then starts it a second time and verifies the base seed marker is unchanged and core is still healthy (idempotence without reseeding). The stop step runs with `if: always()` so a failed check never leaves a supervisor behind.

## 7. Status and deviations

### Implemented

- Dev container, launcher with three profiles, `pgctl local up` supervision, Sandbox plane wiring, guarded seeds, generated secrets, mTLS probes, smoke test, CI job.
- Verified on Linux (Bun 1.4.4, PostgreSQL 18.6, before the `admin dev-users --unscoped` regression): fresh `merchant-demo`, 17/17 smoke checks, a Live Edfali payment through Fake Rails, a second start with no reseed/rebuild, KMS-fingerprint refusal and port-conflict refusal.
- `scripts/deploy-localhost.sh` performs the workstation equivalent with `pgctl local up --profile full`.

### Partial

- Not exercised inside a real Codespace (no Docker on the verifying host).
- Only OTP-pull rails settle; redirect/QR/embedded rails need tester actions or hit seeded-blueprint gaps.

### Missing / deferred

- A shared object-storage vault in the default `merchant-demo` profile (the `full` profile starts it; GAP-083).
- A crash-restart supervisor (the launcher is not systemd).
- Real Codespace port-visibility automation.

### Known risks

- `merchant-demo` has no object vault, so KYB uploads, dispute evidence and report asset bundles need `full` or the real deploy stack.
- The Fake Rails SDK has no SRI hash and the checkout embed policy only exempts loopback HTTP, so an embedded widget from a forwarded HTTPS Codespace origin is rejected; OTP-pull/redirect rails are unaffected.
- The generated `pgctl.toml` is a copy of `pgctl.dev.toml.example`; editing it changes only the local run, not the deployed document.
- The launcher builds Rust binaries with the host toolchain; a missing `cargo` fails before anything starts.

## 8. Verification and tests

```bash
bash -n scripts/codespaces-start.sh scripts/deploy-localhost.sh .devcontainer/post-create.sh
./scripts/codespaces-start.sh smoke
```

CI parses the devcontainer/compose files, boots the `core` profile detached, proves mTLS in both directions, checks the second start reuses the base seed and keeps core healthy, and stops the stack. `tests/unit/codespaces-workflow.test.ts` pins the CI contract (detached boot, both mTLS probes, seed-marker check, `if: always()` stop) and the launcher's `--detach`/supervisor-stop implementation. `tests/unit/sandbox-provider-seed-wiring.test.ts` and `tests/unit/ci-content-playwright-gates.test.ts` pin the Sandbox-only provider seed/Fake Rails database wiring in both launchers and CI content/Playwright gates. The launcher itself is covered by those checks and by `pgctl local` unit tests (profile parsing, env rendering, pid/binary matching, stop order). Integrated audit-closure verification (2026-12-17): root Vitest 62 files / 680 tests, `pgctl` 544, `pg-deploy-config` 118, `pg-deploy-plan` 284; workspace green; no live Codespace/live-stack browser run recorded.

## 9. Source references

### Design sections

- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md`.
- `design/14-rust-port/07_deploy_engine_v2.md` (local supervisor).

### Code paths

- `.devcontainer/{devcontainer.json,docker-compose.yml,Dockerfile,post-create.sh}`.
- `scripts/{codespaces-start.sh,codespaces-smoke.ts,deploy-localhost.sh}`.
- `backend-rs/bins/pgctl/src/commands_local.rs`, `bins/pgctl/src/pki/commands.rs`.
- `backend-rs/bins/core-rs/src/{migrate/**,seed/**,cli/admin.rs}`.
- `backend-rs/pgctl.dev.toml.example`.
- `.github/workflows/ci.yml`.

### Generated appendices

- `project-design/appendices/design-source-map.md`

## 10. Change history

- 2026-11-26: initial canonical part (Bun/PM2 launcher).
- 2026-12-02: rewritten for the Rust stack (`core-rs`, `pgctl pki dev`, `pgctl local up`); the launcher no longer starts Bun backends with `bun run`.
- 2026-12-05: added `--detach` and fixed the CI `codespaces` job. `pgctl local up` supervises in the foreground, so the job's bare `start core` blocked until the 30-minute job timeout and the mTLS/idempotence steps never ran. `--detach` starts the supervisor with `nohup`, waits for core's mTLS health endpoint, and `stop` terminates the supervisor before `pgctl local down`; the CI job now proves mTLS in both directions and checks the base seed marker before and after the second start.

- 2026-12-17 — Documentation updated for mandatory Fake Rails/Sandbox and provider policy; local launcher seeding/plane wiring identified as needing an update.
- 2026-12-17 (audit closure) — Launchers create/migrate the dedicated Fake Rails PostgreSQL 18 database, configure KMS/attestation/provider credentials and seed all 20 emulator families via Sandbox-only `seed sandbox-providers`; Live plane fence unconditional; plane-scoped vault sweep/Sandbox maintenance refusal; launcher wiring pinned by `sandbox-provider-seed-wiring` and `ci-content-playwright-gates` tests; no live Codespace/multi-host/attested deploy recorded (`BLOCKED_EXTERNAL`).
