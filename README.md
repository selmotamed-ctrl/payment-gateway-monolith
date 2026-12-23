# Payment Gateway Monorepo

A multi-rail payment gateway and payment-links platform written in Rust (`ntex` + `sqlx`) with Vue 3.6 Vapor portals. One private core service (`core-rs`) owns PostgreSQL 18, the encryption keys, the double-entry ledger and outbound gateway execution. Three mutually-authenticated edge BFFs (`admin-edge`, `merchant-edge`, `checkout-edge`) serve the admin, merchant and payer surfaces, and four Vue portals exercise them.

The only supported runtime database is PostgreSQL 18. Money is handled with `rust_decimal::Decimal` and `NUMERIC(18,4)`, never floating point. Edge services never receive `DATABASE_URL`, `KMS_MASTER_KEY` or another service's certificates. The current database schema is **v53** (`backend-rs/db/migrations`, 82 migrations, applied with `core-rs migrate deploy`). The **parallel Sandbox plane and Fake Rails emulator are mandatory in every deployment**; provider integrations carry explicit `provider_source`/`provider_environment` classification and **testing-server** Live emulator use requires a non-production deploy-signed Ed25519 attestation (production always refuses the testing-server designation). Fake Rails runs on a dedicated PostgreSQL 18 store (`FAKE_RAILS_STORE=postgres`; production refuses SQLite, embedded SQLite is dev/unit only), enforces generated manifest runtime contracts (all 20 manifests pass HTTP endpoint conformance), uses per-credential webhook signing secrets/persistent RSA keys, and provides a rebuilt EN/AR tester portal with revocable HttpOnly cookie sessions plus CSRF double-submit (browser stores only the display user and CSRF token, never the bearer token), multi-user roles and 26 unit tests plus mocked-API Playwright/local live-backend smoke (no automated live-stack portal journey yet).

## Design entrypoint

Read the canonical design before changing behavior:

- [`project-design/INDEX.md`](project-design/INDEX.md) — canonical entrypoint and part map.
- [`project-design/PROJECT_DESIGN.md`](project-design/PROJECT_DESIGN.md) — generated consolidated design.
- [`project-design/STATUS.md`](project-design/STATUS.md) — generated implementation status.
- [`project-design/TRACKER.md`](project-design/TRACKER.md) — append-only change, gap and verification log.
- [`project-design/appendices/`](project-design/appendices/) — generated schema, migration, API, environment and test inventories.

`project-design/parts/**` is the editable source of truth. `design/**` is historical/reference material only and is not current authority. [`design/README.md`](design/README.md) indexes the original blueprints by topic (`00-process` … `10-fixes`, plus `90-archive/` for superseded material) and tags each as ACTIVE, REFERENCE, FUTURE or ARCHIVE.

## Repository map

| Workspace | Role |
| :--- | :--- |
| `backend-rs/` | Rust/ntex platform (`core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`, `backup-daemon-rs`, `object-storage-daemon-rs`, `pgctl`, `wal-fetch`; 31 library crates including `pg-provider-policy`). |
| `admin-front/` | Vue 3.6 Vapor + `@pg/ui` + TSX admin portal. |
| `merchant-front/` | Vue 3.6 Vapor + `@pg/ui` + TSX merchant portal. |
| `checkout-front/` | Vue 3.6 Vapor + `@pg/ui` + TSX hosted payer checkout. |
| `fake-rails-front/` | Fake Payment Rails tester portal (mandatory emulator tier; rebuilt on `@pg/ui` with provider docs, credentials/personas, accounts, scenarios, webhooks, EN/AR and theme controls). |
| `provider-contracts/` | 20 versioned provider manifests + schema; `scripts/provider-contracts/build.ts` generates `docs/providers/**` manuals, OpenAPI 3.1 and AsyncAPI 3.0 (`--check` gate). |
| `tests/` | Playwright and Vitest suites, including mocked UI, exhaustive surface and live-stack journeys. |
| `companion-app/` | Offline Android Guide + Academy companion (Capacitor/Vue), generated content bundle and signed APK build. |
| `packages/ui/` | Shared 2026 Fintech Vapor design system (`@pg/ui`): tokens, primitives, table family, tests and the UI governance audit. |
| `uat-studio/` | The Part Wall UAT Studio — 42-screen tutorial wall, 40 read-only verifiers and a 3-action Data Lab on loopback SQLite (`bun test`, `bun run build`; non-production only). |
| `project-design/` | Canonical design, generated status, tracker and appendices. |
| `scripts/` | Local deployment, exhaustive-suite and storage-benchmark runners. |

## Service topology

```text
Admin browser
  -> LAN nginx :8443 (admin vhost)
  -> admin-edge :4101
  -> mTLS 1.3 /internal/admin/* -> core-rs :4000

Merchant browser / merchant server
  -> public nginx :80/:443
  -> merchant-edge :4102
  -> mTLS 1.3 /internal/merchant/* -> core-rs

Payer browser
  -> public nginx :80/:443
  -> checkout-edge :4103
  -> mTLS 1.3 /internal/checkout/* -> core-rs

Gateway webhook
  -> checkout-edge /api/v1/inbound/:gateway/:env/:pathToken (raw body)
  -> mTLS 1.3 -> core-rs

core-rs
  -> PostgreSQL 18 primary and optional replicas
  -> Redis (optional cache/velocity, never authoritative for money)
  -> AUDIT_DATABASE_URL (optional dedicated append-only audit DB)
  -> LOG_DATABASE_URL (optional dedicated step/access log DB)
  -> external gateways (HTTPS, host allowlist, SSRF guard)
  -> pg-backup-daemon (:4090) over mTLS -> pg-native (default), WAL-G or Barman -> S3 and optional secondary vault

Admin portal :5101, Merchant portal :5102, Checkout portal :5103, Fake Rails portal :5104
Fake Rails backend :4104 (mandatory) + internal /control proxy :8445 when remote cores exist
Sandbox core :4005 (mandatory) -> payment_gateway_sandbox (separate process/database)
```

Default ports are schema defaults; every deployment can override them. `core-rs` is never published by a reverse proxy. Each internal namespace accepts exactly one client-certificate common name (`admin-back`, `merchant-back` or `checkout-back` preserved on the wire for compatibility).

## Prerequisites

- Rust toolchain (`backend-rs/rust-toolchain.toml`) and C build essentials (`pkg-config`, `libssl-dev`/`openssl`, `zstd`).
- Bun installed and on `PATH`.
- Node.js `^20.19.0` or `>=22.12.0` for the Vue/Vite toolchain.
- PostgreSQL 18 (the only supported runtime database).
- Redis (optional for runtime, required by the live cache/velocity test suites and benchmarks).
- OpenSSL (`pgctl pki` can generate local/operator mTLS certificates).
- Playwright Chromium for the UI suites (`bunx playwright install chromium`).
- JDK 21 and Android SDK 36 + build-tools 36 for `companion-app` APK builds.
- Linux or macOS. `scripts/deploy-localhost.sh` is written for an Arch Linux workstation; `pgctl` supports Debian-style `apt` and Arch-style `pacman` hosts.

The repository has no root package manifest. Install dependencies per workspace with `bun install`.

## Quick start

### 1. All-in-one local stack

`scripts/deploy-localhost.sh` is the fastest supported path. By default it provisions databases, generates mTLS certificates (`pgctl pki dev`), applies migrations (`core-rs migrate deploy`), seeds reference data, builds four portals, and launches the Rust backends under `pgctl local up`. The script creates/migrates the Live and Sandbox databases, runs `seed base` on both, and provisions emulated Sandbox providers with `seed sandbox-providers` against the Sandbox database only. On an attested non-production testing server, the explicit `core-rs seed testing-live-providers` (alias `testing-live-emulators`) can provision the same 20 emulator families into the Live database; `pgctl up` runs it in Stage 13b only with `SEED_TESTING_LIVE_EMULATORS=true` (or `--with-testing-live-emulator`) and then runs the synthetic seed in Stage 13c.

```bash
./scripts/deploy-localhost.sh
```

It serves:

| Surface | URL |
| :--- | :--- |
| Admin portal | `http://127.0.0.1:5101` |
| Merchant portal | `http://127.0.0.1:5102` |
| Checkout portal | `http://127.0.0.1:5103/pay/<linkKey>` |
| Fake Rails portal | `http://127.0.0.1:5104` |
| Core mTLS API | `https://127.0.0.1:4000` |

Random secrets are generated once into mode 0600 `.local/secrets.env` (or `LOCAL_SECRETS_FILE`). Frontends read `.env`; on a fresh clone run `cp .env.example .env` in `admin-front`, `merchant-front` and `checkout-front`.

### 1b. GitHub Codespaces (one command, no local install)

The repository ships a dev container (`.devcontainer/`) with PostgreSQL 18, Rust, Bun and Node. In a Codespace run:

```bash
./scripts/codespaces-start.sh           # profile merchant-demo (default); `start full` adds the admin portal
./scripts/codespaces-start.sh start core --detach  # background start (CI / non-interactive)
./scripts/codespaces-start.sh urls      # forwarded URLs
./scripts/codespaces-start.sh credentials
./scripts/codespaces-start.sh smoke     # real HTTP checks incl. a simulated Sandbox payment and mTLS
./scripts/codespaces-start.sh stop
```

It generates every secret and the mTLS certificates into git-ignored folders (`.local/codespaces/`, `.local/certs/`), migrates and seeds the databases via `core-rs`, creates development users and starts the Rust backends via `pgctl local up` plus the Vite preview portals.

### 2. Core service only

```bash
cd backend-rs
cargo run -p pgctl -- pki dev --dir ../.local/certs

export DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith
export KMS_MASTER_KEY="$(openssl rand -base64 32)"   # use a strong random value, at least 32 chars

cargo run -p core-rs -- migrate deploy
cargo run -p core-rs -- seed base        # reference data only; no provider blueprints
# Sandbox database (required for emulated providers):
# DATABASE_URL=$SANDBOX_DATABASE_URL cargo run -p core-rs -- seed sandbox-providers
# Attested non-production testing-server Live database only:
# DATABASE_URL=$LIVE_DATABASE_URL cargo run -p core-rs -- seed testing-live-providers
cargo run -p core-rs -- serve
```

Probe the private listener with a client certificate:

```bash
curl --cert .local/certs/admin-back-client.crt \
     --key .local/certs/admin-back-client.key \
     --cacert .local/certs/internal-ca.crt \
     https://127.0.0.1:4000/health
```

Use `PG_TEST_DATABASE_URL` or `DATABASE_URL` for tests; database-backed suites default to `postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test`. The local deploy script uses PostgreSQL `5432`, while the test harness defaults to `55432`. They are separate setups.

### 3. Edge services and portals

Each edge service (`admin-edge`, `merchant-edge`, `checkout-edge` in `backend-rs/bins/`) needs a core URL, its own mTLS client certificate, key and the internal CA. The frontends need their matching edge API base URL. See [`backend-rs/README.md`](backend-rs/README.md) and the portal READMEs:

- [`admin-front/README.md`](admin-front/README.md)
- [`merchant-front/README.md`](merchant-front/README.md)
- [`checkout-front/README.md`](checkout-front/README.md)

The deploy engine injects the admin UI flags (`ADMIN_SHOW_CHECKLISTS`, `ADMIN_SHOW_SNAPSHOT_EXPORT_CHECKLIST`, `ADMIN_SHOW_HELP_PANELS`) as runtime config.

## Command matrix

| Workspace | Install / Prepare | Start / develop | Test | Typecheck / build |
| :--- | :--- | :--- | :--- | :--- |
| `backend-rs` | `cargo fetch` | `cargo run -p core-rs -- serve` | `cargo test --workspace` | `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --release --workspace` |
| `admin-front` | `bun install` | `bun run dev`, `bun run preview` | `bun test` | `bun run build`, `bun run type-check` |
| `merchant-front` | `bun install` | `bun run dev`, `bun run preview` | `bun test` | `bun run build`, `bun run type-check` |
| `checkout-front` | `bun install` | `bun run dev`, `bun run preview` | n/a | `bun run build`, `bun run type-check` |
| `fake-rails-front` | `bun install` | `bun run dev`, `bun run preview` | n/a | `bun run build`, `bun run type-check` |
| `companion-app` | `bun install` | `bun run dev` | `bun test` | `bun run typecheck`, `bun run build`, `bun run apk` |
| `uat-studio` | `bun install` | `bun run dev` | `bun test` | `bun run build` |
| `tests` | `bun install` | n/a | `bun run test`, `bun run test:unit`, `bun run test:live` | n/a |

Core lifecycle commands (`cd backend-rs`):

```bash
cargo run -p core-rs -- migrate deploy     # apply committed migrations
cargo run -p core-rs -- migrate lint       # validate SQL migrations
cargo run -p core-rs -- routes check       # verify mounted routes vs routes-policy.json
cargo run -p core-rs -- seed base             # platform settings, GL accounts, templates, guides; NO blueprints
# Against the SANDBOX database only (refuses Live):
cargo run -p core-rs -- seed sandbox-providers # 20 emulated provider families (alias: seed fake-rails)
# Against an attested non-production testing-server LIVE database only:
cargo run -p core-rs -- seed testing-live-providers # 20 LIVE emulated families (alias: testing-live-emulators)
cargo run -p core-rs -- seed synthetic      # synthetic history (testing-server only, needs emulated baseline)

# Provider contracts / generated manuals + OpenAPI 3.1 + AsyncAPI 3.0:
bun scripts/provider-contracts/build.ts --check
cargo run -p core-rs -- admin create --email admin@example.com --phone +218911234567
cargo run -p core-rs -- admin dev-users
cargo run -p pgctl -- pki dev --dir ../.local/certs
```

`admin create` activates a seeded administrator (the baseline seed intentionally leaves passwords unset) using `ADMIN_PASSWORD` from the environment; `--password` on the command line is rejected. `admin dev-users` refuses production unless `--allow-production` or `DEV_USERS_ALLOW_PRODUCTION=true` is supplied. `seed synthetic` is the synthetic history seeder (verified signed testing-server attestation, matching DB plane with `allow_fake_rails=true` on Live, emulated provider baseline required; refuses a non-empty database without its own key and syncs Fake Rails over HTTP/internal-CA HTTPS with `x-pg-plane`). `seed sandbox-providers`/`seed fake-rails` refuses any non-SANDBOX database; `seed testing-live-providers`/`seed testing-live-emulators` refuses production, non-LIVE planes and unattested databases; both require `FAKE_RAILS_SEEDER_TOKEN`.

## Testing and benchmarks

Run the smallest relevant suite first. Database-backed suites require PostgreSQL 18; Redis-backed suites require Redis. Suites skip explicitly when the service is absent, so a green run does not prove every suite executed. Report skips explicitly.

```bash
# Full workspace gate
bun scripts/project-design/build.ts --check
bun scripts/project-design/check.ts
git diff --check
(cd backend-rs && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace)
(cd backend-rs && cargo run -p core-rs -- migrate lint && cargo run -p core-rs -- routes check)
(cd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256)
bun run ui:audit && bun run ui:icons:check && bun run ui:typecheck && bun run ui:test
(cd admin-front && bun run build)
(cd merchant-front && bun run build)
(cd checkout-front && bun run build)
(cd fake-rails-front && bun run build)
(cd companion-app && bun run content:check && bun run typecheck && bun test && bun run build)
(cd uat-studio && bun test && bun run build)

# Exhaustive runner (DB suites forced to one worker; skipped suites are reported)
./scripts/run-exhaustive-suite.sh
./scripts/run-exhaustive-suite.sh --deploy
E2E_LIVE=1 ./scripts/run-exhaustive-suite.sh

# Storage benchmarks (a database URL is required)
DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test \
  ./scripts/run-benchmarks.sh
BENCHMARK_FILTER=write-path ./scripts/run-benchmarks.sh

# Mocked UI, exhaustive UI and deployed-stack live smoke
(cd tests && bun run test)
(cd tests && bunx playwright test -c playwright.exhaustive.config.ts -g "cross-service lifecycle")
(cd tests && bun run test:live)
```

The exhaustive runner does not provision PostgreSQL, Redis, browsers or a live stack. The cross-service journeys require `E2E_LIVE=1` and a running stack; the link journey also requires `E2E_LINK_KEY`. See [`tests/README.md`](tests/README.md) for the full layer, provisioning and troubleshooting guide.

## Deploy summary

Production and multi-host deployment use `pgctl` in `backend-rs/bins/pgctl/` (modeled cleanly via `pgctl.toml`). Fake Rails and the Sandbox plane are mandatory (validation refuses `FAKE_RAILS_ENABLED=false`/`SANDBOX_ENABLED=false`); production Fake Rails is accepted with hardening (HTTPS/TLS, narrow tester allowlist, explicit strong secrets) and `FAKE_RAILS_ALLOW_IN_PRODUCTION` is deprecated/ignored. `TESTING_SERVER=true` + `ALLOW_OFFICIAL_SANDBOX_ON_LIVE` are non-production testing-server controls; production refuses both. The deploy Stage 13a runs `seed sandbox-providers` against the Sandbox database (all 20 emulator families, independent Vault-sealed credentials); Stage 13b runs `seed testing-live-providers` into Live only with explicit `SEED_TESTING_LIVE_EMULATORS=true` (or `--with-testing-live-emulator`) on an attested non-production testing server; Stage 13c runs the synthetic seed after Nginx/provider bootstrap. Production validation refuses both Live emulator bootstrap and synthetic seeding. The object vault and backups are physically/cryptographically plane-scoped with distinct Live/Sandbox client certificates and fail-closed per-plane KEK keyrings, and Fake Rails receives a persistent per-deployment webhook RSA key. **Truthful residuals:** official-provider sandbox and attested testing-server Live external certification are `BLOCKED_EXTERNAL` (no external credentials/hosts); no live multi-host fresh/update deploy, two-host vault restore drill or automated live-stack browser journey is recorded; upgrading a pre-schema-52 shared-vault layout requires the documented maintenance rebuild/copy; legacy `payment.authorized`/`payment.captured` outbox producers and XLSX statement parsing remain deferred.

```bash
cp backend-rs/pgctl.dev.toml.example pgctl.toml
chmod 600 pgctl.toml
$EDITOR pgctl.toml

cd backend-rs
cargo run -p pgctl -- config validate --file ../pgctl.toml
cargo run -p pgctl -- plan --file ../pgctl.toml
cargo run -p pgctl -- provision plan --file ../pgctl.toml --target postgres
cargo run -p pgctl -- provision apply --file ../pgctl.toml --target postgres --execute
cargo run -p pgctl -- deploy --config ../pgctl.toml --archive pg-release-<release_id>.tar.zst --execute
cargo run -p pgctl -- sandbox sync --tables currencies,gateways --execute \
  --live-url "$DATABASE_URL" --sandbox-url "$SANDBOX_DATABASE_URL"
```

`pgctl sandbox sync` is an upsert (never a `TRUNCATE … CASCADE`); it refuses PII/ledger tables,
requires the target database to be stamped `SANDBOX`, writes a `sandbox_sync_audits` row and bumps
`system_execution_plane.live_sync_revision` in the same transaction.

`pgctl` validates `pgctl.toml` against the typed schema before the first SSH connection, plans hosts, provisions or reuses the internal PKI, applies firewall rules, provisions PostgreSQL 18 primary/replicas/PgBouncer, Redis, audit and log databases, configures `backup-daemon-rs` (pg-native local repository, optional S3 mirror/WAL-G/Barman with the shared `wal-fetch` contract) and `object-storage-daemon-rs`, deploys `core-rs` and edge tiers via `SO_REUSEPORT` zero-downtime handoff, and verifies mTLS health.

See [`docs/developer/rust-release.md`](docs/developer/rust-release.md), [`project-design/parts/07-deploy/00-topology-and-config.md`](project-design/parts/07-deploy/00-topology-and-config.md), [`project-design/parts/01-core-back/09-backup-control.md`](project-design/parts/01-core-back/09-backup-control.md) and [`project-design/parts/07-deploy/06-backup-daemon.md`](project-design/parts/07-deploy/06-backup-daemon.md).

## Security invariants

- PostgreSQL 18 is the only runtime database (`sqlx` + `core-rs migrate`). Do not reintroduce MySQL or MariaDB.
- Money uses `rust_decimal::Decimal` and `NUMERIC(18,4)`; never floating point.
- Sensitive actions use maker-checker; maker != checker is enforced server-side and by the database.
- Authorities are enforced by `core-rs`; edge and UI checks are advisory.
- Edge services never receive `DATABASE_URL`, `KMS_MASTER_KEY`, another host's client key or database drivers.
- `core-rs` is private and requires TLS 1.3 client certificates. Each internal namespace is bound to one edge certificate common name.
- Ledger, outbox and audit writes for critical paths are atomic.
- Secrets, ciphertext, AML-confidential data and master keys must never be logged.
- Provider integrations carry explicit immutable `provider_source`/`provider_environment` classification (`EMULATED_FAKE_RAILS`/`EMULATOR`, `OFFICIAL_PROVIDER`/`SANDBOX|PRODUCTION`), enforced by the shared `pg-provider-policy` matrix at config/DB/API/boot/flow/inbound.
- Outbound gateway calls are HTTPS-only with a host allowlist, DNS/SSRF guard, redirect blocking and response caps. The Fake Rails exception is exact-host, requires three simultaneous conditions, and applies only to emulated providers; official provider sandbox APIs use the normal HTTPS allowlist and never target Fake Rails.
- Deployment plane state is unconditional: `system_execution_plane` is owner-maintained and runtime roles are read-only; the old session/mTLS fence bypass and `PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE` escape are gone.
- Browser callbacks and return URLs are untrusted hints; webhooks are verified before money is posted.
- Keep English and Arabic catalogues in sync for user-facing text.
- All spreadsheet exports use the shared XLSX pipeline.
- Deploy-generated UI flags (`ADMIN_SHOW_CHECKLISTS`, `ADMIN_SHOW_SNAPSHOT_EXPORT_CHECKLIST`, `ADMIN_SHOW_HELP_PANELS`) are runtime-config controlled.

## Documentation workflow

Any change to behavior, APIs, schema or migrations, environment or configuration, deploy, UI routes, tests or invariants must update the affected `project-design/parts/**` file and `project-design/TRACKER.md` in the same change.

1. Edit the relevant `project-design/parts/**` file and keep its YAML frontmatter accurate (`status`, `last_verified`, `code`, `design_sources`, `tests`, `gaps`).
2. Add a dated entry to `project-design/TRACKER.md`.
3. Run `bun scripts/project-design/build.ts`.
4. Run `bun scripts/project-design/build.ts --check` and `git diff --check`.
5. Run the smallest relevant typecheck/test/build commands, then the full gate when practical.

Never hand-edit generated files: `project-design/PROJECT_DESIGN.md`, `project-design/STATUS.md`, `project-design/INDEX.md`, `project-design/appendices/*-catalog.md`, `*-matrix.md`, `*-inventory.md`, `project-design/appendices/code-surface-map.md`, or any `*/blueprint.md`. Edit the parts (or the generator) and regenerate. Unimplemented features belong under `project-design/parts/09-future-and-unimplemented/`.

## Further reading

- [`backend-rs/README.md`](backend-rs/README.md) — Rust workspace architecture, `core-rs`, edge BFFs, daemons and `pgctl`.
- [`tests/README.md`](tests/README.md) — test layers, PostgreSQL/Redis provisioning, skip behavior and live-stack instructions.
- [`docs/developer/rust-release.md`](docs/developer/rust-release.md) — reproducible release packaging, minisign signing and `pgctl` deployment.
- [`project-design/parts/00-platform/01-service-topology.md`](project-design/parts/00-platform/01-service-topology.md) — canonical topology and trust boundaries.
- [`project-design/parts/00-platform/02-security-and-mtls.md`](project-design/parts/00-platform/02-security-and-mtls.md) — security controls and known limitations.

## Shared UI (`@pg/ui`)

The four web portals share one 2026 Fintech Vapor design system in [`packages/ui`](packages/ui/CATALOG.md). It owns the tokens (`packages/ui/src/tokens/**`), the provider, all form controls, tables, alerts, toasts, dialogs/drawers, the metric strip and the icon registry. Each portal consumes it through the `@pg/ui` Vite/TS alias and imports `@pg/ui/tokens/index.css` once in `main.ts`; there are no per-portal shims or copied token stylesheets.

```bash
bun run ui:audit        # UI-01..UI-11 governance gate across the four portals
bun run ui:test         # @pg/ui unit tests
bun run ui:typecheck    # Vapor component typecheck
bun run ui:icons:check  # generated icon registry is current
```

The human/agent policy is in [`AGENTS.md`](AGENTS.md#ui--design-system-governance-strict--zero-exceptions).

## Provider documentation (`docs/providers`)

Generated provider manuals, OpenAPI 3.1 and AsyncAPI 3.0 live under `docs/providers/` (20 providers) and are bundled into the rebuilt Fake Rails tester portal. Never hand-edit them: edit `provider-contracts/<provider>/v1/manifest.json` and run `bun scripts/provider-contracts/build.ts`; gate with `--check`.
